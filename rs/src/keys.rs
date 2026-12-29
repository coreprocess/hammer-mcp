//! The keys Microsoft Entra ID signs its tokens with.

use std::{
    collections::HashMap,
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

use jsonwebtoken::{Algorithm, DecodingKey, decode_header};
use reqwest::Client;
use serde::{Deserialize, de::DeserializeOwned};
use tokio::{
    sync::{Mutex, OwnedMutexGuard},
    time::Instant,
};

/// Signing keys are good for a day; Entra announces new ones earlier than it uses them.
const KEYS_VALID: Duration = Duration::from_secs(24 * 60 * 60);
/// A token with an unknown key makes the keys be fetched again, but not more often than this.
const FETCH_PAUSE: Duration = Duration::from_secs(10);
/// So long a fetch may take: whoever names an unknown key waits for it. Shorter than the pause, so that a fetch is
/// over before the next one may begin.
const FETCH_TAKES: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("{0}")]
    Refused(&'static str),
    /// Nothing can be said about the token.
    #[error("signing keys could not be fetched")]
    NoKeys,
}

#[derive(Deserialize)]
struct Metadata {
    jwks_uri: String,
}

#[derive(Deserialize)]
struct KeySet {
    keys: Vec<Jwk>,
}

#[derive(Deserialize)]
struct Jwk {
    kid: Option<String>,
    kty: String,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Default)]
struct Known {
    by_id: HashMap<String, DecodingKey>,
    fetched: Option<Instant>,
    tried: Option<Instant>,
}

#[derive(Debug, thiserror::Error)]
enum FetchError {
    #[error("{0}")]
    Request(reqwest::Error),
    #[error("Microsoft Entra ID took too long")]
    TooLong,
}

impl From<reqwest::Error> for FetchError {
    fn from(error: reqwest::Error) -> Self {
        // the address is of the configuration and says nothing new
        Self::Request(error.without_url())
    }
}

struct Fetcher {
    metadata_url: String,
    http: Client,
    /// Never held while something is awaited: whoever has a token with a known key does not wait for anybody.
    known: RwLock<Known>,
    /// Held while keys are fetched, so whoever needs them waits for that fetch.
    fetching: Arc<Mutex<()>>,
}

pub struct SigningKeys(Arc<Fetcher>);

impl SigningKeys {
    /// `metadata_url` is the tenant's `openid-configuration`.
    pub fn new(metadata_url: String, http: Client) -> Self {
        Self(Arc::new(Fetcher {
            metadata_url,
            http,
            known: RwLock::default(),
            fetching: Arc::default(),
        }))
    }

    /// The key an RS256 token names. The caller still has to check the token with it.
    pub async fn key_of(&self, token: &str) -> Result<DecodingKey, KeyError> {
        let header = decode_header(token).map_err(|_| KeyError::Refused("invalid token"))?;
        if header.alg != Algorithm::RS256 {
            return Err(KeyError::Refused("invalid token algorithm"));
        }
        let id = header
            .kid
            .ok_or(KeyError::Refused("token without key ID"))?;
        self.key(&id)
            .await?
            .ok_or(KeyError::Refused("unknown signing key"))
    }

    async fn key(&self, id: &str) -> Result<Option<DecodingKey>, KeyError> {
        let keys = &self.0;
        let (known, is_fresh) = keys.look(id);
        if let Some(key) = known {
            // a key that was good yesterday is good while Entra is asked again, and while it cannot be reached
            if !is_fresh && keys.takes_turn() {
                let turn = Arc::clone(&keys.fetching).lock_owned();
                tokio::spawn(Arc::clone(keys).fetch_and_keep(turn));
            }
            return Ok(Some(key));
        }
        // Anybody can send a token that names an unknown key. So only one fetch runs at a time, it is short, and
        // after it there is a pause.
        let turn = Arc::clone(&keys.fetching).lock_owned().await;
        // the fetch that was waited for may have brought the key
        let (known, _) = keys.look(id);
        if known.is_some() {
            return Ok(known);
        }
        if keys.takes_turn() {
            // The fetch runs in a task of its own and the caller only waits for it. Otherwise a caller who hangs
            // up would end the fetch, and the pause after it would keep everybody out who needs the keys.
            let fetch = Arc::clone(keys).fetch_and_keep(std::future::ready(turn));
            if let Err(error) = tokio::spawn(fetch).await {
                tracing::error!(%error, "the fetch of the signing keys did not come to an end");
            }
        } else {
            drop(turn);
        }
        let (known, _) = keys.look(id);
        if known.is_none() && !keys.has_fetched() {
            return Err(KeyError::NoKeys);
        }
        Ok(known)
    }
}

impl Fetcher {
    fn look(&self, id: &str) -> (Option<DecodingKey>, bool) {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        let is_fresh = known.fetched.is_some_and(|at| at.elapsed() < KEYS_VALID);
        (known.by_id.get(id).cloned(), is_fresh)
    }

    fn has_fetched(&self) -> bool {
        let known = self.known.read().unwrap_or_else(PoisonError::into_inner);
        known.fetched.is_some()
    }

    /// Whether the caller is the one to fetch now: nobody did so in the last moments.
    fn takes_turn(&self) -> bool {
        let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
        if known.tried.is_some_and(|at| at.elapsed() < FETCH_PAUSE) {
            return false;
        }
        known.tried = Some(Instant::now());
        true
    }

    /// Fetches the keys once it is its turn, and holds `fetching` until it is over.
    async fn fetch_and_keep(self: Arc<Self>, turn: impl Future<Output = OwnedMutexGuard<()>>) {
        let _turn = turn.await;
        let fetched = tokio::time::timeout(FETCH_TAKES, self.fetch()).await;
        let fetched = fetched.unwrap_or(Err(FetchError::TooLong));
        match fetched {
            Ok(by_id) => {
                let mut known = self.known.write().unwrap_or_else(PoisonError::into_inner);
                known.by_id = by_id;
                known.fetched = Some(Instant::now());
            }
            Err(error) => tracing::warn!(%error, "signing keys not fetched"),
        }
    }

    async fn fetch(&self) -> Result<HashMap<String, DecodingKey>, FetchError> {
        let metadata: Metadata = self.get(&self.metadata_url).await?;
        let set: KeySet = self.get(&metadata.jwks_uri).await?;
        let keys = set.keys.into_iter().filter_map(|key| {
            let (id, n, e) = (key.kid?, key.n?, key.e?);
            let decoding = DecodingKey::from_rsa_components(&n, &e).ok()?;
            (key.kty == "RSA").then_some((id, decoding))
        });
        Ok(keys.collect())
    }
    async fn get<T: DeserializeOwned>(&self, url: &str) -> reqwest::Result<T> {
        let response = self.http.get(url).send().await?;
        response.error_for_status()?.json().await
    }
}

#[cfg(test)]
mod tests {
    use axum::{Json, Router, routing::get};
    use serde_json::json;

    use super::*;

    /// An Entra ID that never answers.
    async fn silent() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let address = listener.local_addr().expect("an address");
        let wait = get(|| tokio::time::sleep(Duration::from_secs(60)));
        let app = Router::new().route("/metadata", wait);
        tokio::spawn(axum::serve(listener, app).into_future());
        format!("http://{address}/metadata")
    }

    #[tokio::test]
    async fn a_known_key_does_not_wait_for_entra() {
        let keys = SigningKeys::new(silent().await, Client::new());
        {
            let mut known = keys.0.known.write().expect("no panic");
            let key = DecodingKey::from_rsa_components("AQAB", "AQAB").expect("a key");
            known.by_id.insert("known".into(), key);
            known.fetched = Some(Instant::now());
        }
        // somebody names a key nobody knows, and Entra is asked
        let asking = {
            let keys = SigningKeys(Arc::clone(&keys.0));
            tokio::spawn(async move { keys.key("unknown").await })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        let quick = Duration::from_millis(500);
        let known = tokio::time::timeout(quick, keys.key("known")).await;
        assert!(matches!(known, Ok(Ok(Some(_)))));
        assert!(!asking.is_finished());
        // the next unknown one waits for that fetch and causes none of its own
        assert!(!keys.0.takes_turn());
        asking.abort();
    }

    /// An Entra ID that answers after a moment, with one key.
    async fn slow() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let address = listener.local_addr().expect("an address");
        let keys_at = format!("http://{address}/keys");
        let metadata = get(move || async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            Json(json!({"jwks_uri": keys_at}))
        });
        let key = json!({"kid": "k1", "kty": "RSA", "n": "AQAB", "e": "AQAB"});
        let keys = get(move || async move { Json(json!({"keys": [key]})) });
        let app = Router::new()
            .route("/metadata", metadata)
            .route("/keys", keys);
        tokio::spawn(axum::serve(listener, app).into_future());
        format!("http://{address}/metadata")
    }

    #[tokio::test]
    async fn a_caller_who_hangs_up_does_not_take_the_fetch_along() {
        let keys = SigningKeys::new(slow().await, Client::new());
        // somebody sends a token with a key nobody knows and hangs up at once
        let impatient = Duration::from_millis(50);
        let left = tokio::time::timeout(impatient, keys.key("anything")).await;
        assert!(left.is_err());
        // whoever comes next, within the pause, waits for that fetch and gets the key
        let honest = keys.key("k1").await;
        assert!(matches!(honest, Ok(Some(_))));
        assert!(!keys.0.takes_turn());
    }

    #[tokio::test]
    async fn without_keys_nothing_is_said_about_a_token() {
        let keys = SigningKeys::new("http://127.0.0.1:1/metadata".into(), Client::new());
        assert_eq!(keys.key("any").await.err(), Some(KeyError::NoKeys));
        // Entra is not asked again at once
        assert!(!keys.0.takes_turn());
    }
}
