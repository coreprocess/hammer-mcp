//! Access tokens for the storage and for the Azure Resource Manager, without any secret.
//!
//! Hammer acts as the managed identity of its tenant. A container app asks the endpoint Azure gives it; a pod in a
//! cluster shows the token Kubernetes gave it to Microsoft Entra ID (workload identity).

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, de::DeserializeOwned};
use tokio::sync::Mutex;

const ASSERTION_TYPE: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
const RENEW_BEFORE_END: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct TokenError(String);

/// How Hammer proves that it is the managed identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Identity {
    /// The endpoint of a container app.
    Managed {
        endpoint: String,
        /// What the endpoint asks for, so that only the container itself can use it.
        header: String,
        client_id: String,
    },
    /// The token of a service account in a cluster.
    Workload {
        token_file: PathBuf,
        /// Where Microsoft Entra ID is, without a slash at the end.
        authority: String,
        tenant_id: String,
        client_id: String,
    },
}

#[derive(Clone)]
struct Token {
    secret: String,
    ends_at: SystemTime,
}

/// Access to one service, whose token is kept until shortly before its end.
pub struct Credential {
    identity: Identity,
    /// What the token is for, such as `https://storage.azure.com`.
    resource: String,
    http: reqwest::Client,
    /// Held while a token is fetched, so that many callers cause one request.
    token: Mutex<Option<Token>>,
}

impl Credential {
    /// `resource` has no slash at the end.
    pub fn new(identity: Identity, resource: &str, http: reqwest::Client) -> Self {
        Self {
            identity,
            resource: resource.to_owned(),
            http,
            token: Mutex::default(),
        }
    }

    pub async fn token(&self) -> Result<String, TokenError> {
        let mut kept = self.token.lock().await;
        let now = SystemTime::now();
        if let Some(token) = kept
            .as_ref()
            .filter(|token| token.ends_at > now + RENEW_BEFORE_END)
        {
            return Ok(token.secret.clone());
        }
        match self.issue().await {
            Ok(token) => Ok(kept.insert(token).secret.clone()),
            Err(error) => match kept.as_ref().filter(|token| token.ends_at > now) {
                Some(token) => {
                    tracing::warn!(%error, "a token was not renewed; the current one still works");
                    Ok(token.secret.clone())
                }
                None => Err(error),
            },
        }
    }

    async fn issue(&self) -> Result<Token, TokenError> {
        match &self.identity {
            Identity::Managed {
                endpoint,
                header,
                client_id,
            } => self.of_endpoint(endpoint, header, client_id).await,
            Identity::Workload {
                token_file,
                authority,
                tenant_id,
                client_id,
            } => {
                // Kubernetes renews the file, so it is read each time
                let vouching = tokio::fs::read_to_string(token_file)
                    .await
                    .map_err(|error| {
                        TokenError(format!(
                            "the token of the service account is not readable: {error}"
                        ))
                    })?;
                let url = format!("{authority}/{tenant_id}/oauth2/v2.0/token");
                self.exchange(&url, client_id, vouching.trim()).await
            }
        }
    }

    /// Asks the endpoint a container has for its managed identities.
    async fn of_endpoint(
        &self,
        endpoint: &str,
        header: &str,
        client_id: &str,
    ) -> Result<Token, TokenError> {
        #[derive(Deserialize)]
        struct Granted {
            access_token: String,
            /// Seconds since 1970, as a text.
            expires_on: String,
        }
        let resource = format!("{}/", self.resource);
        let request = self
            .http
            .get(endpoint)
            .query(&[
                ("api-version", "2019-08-01"),
                ("resource", &resource),
                ("client_id", client_id),
            ])
            .header("X-IDENTITY-HEADER", header);
        let granted: Granted = send(request, "the managed identity").await?;
        let ends_at = granted
            .expires_on
            .parse()
            .map_err(|_| TokenError("the managed identity sent a token without an end".into()))?;
        Ok(Token {
            secret: granted.access_token,
            ends_at: UNIX_EPOCH + Duration::from_secs(ends_at),
        })
    }

    /// Shows Microsoft Entra ID a token that vouches for the identity and gets one of the identity for it.
    async fn exchange(
        &self,
        url: &str,
        client_id: &str,
        vouching: &str,
    ) -> Result<Token, TokenError> {
        #[derive(Deserialize)]
        struct Granted {
            access_token: String,
            expires_in: u64,
        }
        let asked_at = SystemTime::now();
        let scope = format!("{}/.default", self.resource);
        let request = self.http.post(url).form(&[
            ("grant_type", "client_credentials"),
            ("client_id", client_id),
            ("scope", &scope),
            ("client_assertion_type", ASSERTION_TYPE),
            ("client_assertion", vouching),
        ]);
        let granted: Granted = send(request, "Microsoft Entra ID").await?;
        Ok(Token {
            secret: granted.access_token,
            ends_at: asked_at + Duration::from_secs(granted.expires_in),
        })
    }
}

async fn send<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    whom: &str,
) -> Result<T, TokenError> {
    let unreachable =
        |error: reqwest::Error| TokenError(format!("cannot reach {whom}: {}", error.without_url()));
    let response = request.send().await.map_err(unreachable)?;
    let status = response.status();
    let body = response.bytes().await.map_err(unreachable)?;
    if !status.is_success() {
        #[derive(Deserialize)]
        struct Refused {
            #[serde(default)]
            error_description: String,
        }
        let why = serde_json::from_slice::<Refused>(&body)
            // the lines after the first one are trace IDs
            .map(|refused| {
                let first = refused.error_description.lines().next();
                first.unwrap_or_default().to_owned()
            })
            .unwrap_or_default();
        return Err(TokenError(format!("{whom} answered {status}: {why}")));
    }
    // the error's text could quote the body, which holds the token
    serde_json::from_slice(&body).map_err(|_| TokenError(format!("{whom} sent no token")))
}
