//! Who sends a request, and what the sign-in allows.
//!
//! People and applications are told apart only to name them. What a caller may do depends on the roles of the token
//! alone, and it is the same for both.

use axum::http::{HeaderMap, StatusCode, header};
use jsonwebtoken::{Algorithm, Validation, decode};
use serde::Deserialize;

use crate::{
    config::{Entra, SignIn},
    error::{ApiError, ApiResult},
    keys::{KeyError, SigningKeys},
    state::{Caller, CallerKind, one_line},
};

/// Names come from tokens and end up in tables and in answers to agents.
const MAX_NAME: usize = 100;

/// What a token says.
#[derive(Debug, Clone, Deserialize)]
struct Claims {
    oid: String,
    tid: String,
    #[serde(default)]
    sub: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    roles: Vec<String>,
    /// What an app may do for its person: only in access tokens that speak for one.
    #[serde(default)]
    scp: Option<String>,
    /// An optional claim the app registration asks for: 0 for members of the organisation, 1 for guests.
    #[serde(default)]
    acct: Option<u8>,
    /// The client ID of the application that got the token.
    #[serde(default)]
    azp: Option<String>,
}

/// What a sign-in allows. Whoever has one of them may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    pub ban: bool,
    pub stop: bool,
    /// Opening and ending alerts.
    pub alert: bool,
    /// Reading and changing the list of the people who are told by SMS.
    pub recipients: bool,
}

impl Rights {
    const fn has_any(self) -> bool {
        self.ban || self.stop || self.alert || self.recipients
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    Read,
    Ban,
    Stop,
    Alert,
    Recipients,
}

/// A caller whose token was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identified {
    pub caller: Caller,
    pub rights: Rights,
    /// The roles that give the rights, for messages. A Hammer without alerts has no roles for them.
    role_ban: String,
    role_stop: String,
    role_alert: String,
    role_recipients: String,
}

impl Identified {
    pub fn require(&self, right: Right) -> ApiResult<()> {
        let missing = match right {
            Right::Ban if !self.rights.ban => &self.role_ban,
            Right::Stop if !self.rights.stop => &self.role_stop,
            Right::Alert if !self.rights.alert => &self.role_alert,
            Right::Recipients if !self.rights.recipients => &self.role_recipients,
            _ => return Ok(()),
        };
        Err(ApiError::forbidden(format!(
            "Your sign-in lacks the role {missing}."
        )))
    }
}

pub struct Verifier {
    entra: Entra,
    keys: SigningKeys,
}

pub enum Authenticator {
    Entra(Box<Verifier>),
    Open,
}

impl Authenticator {
    pub fn new(sign_in: &SignIn, http: reqwest::Client) -> Self {
        let SignIn::Entra(entra) = sign_in else {
            return Self::Open;
        };
        let entra: &Entra = entra;
        let Entra {
            authority,
            tenant_id,
            ..
        } = entra;
        let metadata = format!("{authority}/{tenant_id}/v2.0/.well-known/openid-configuration");
        Self::Entra(Box::new(Verifier {
            entra: entra.clone(),
            keys: SigningKeys::new(metadata, http),
        }))
    }

    pub async fn identify(&self, headers: &HeaderMap) -> ApiResult<Identified> {
        match self {
            Self::Entra(verifier) => {
                let token =
                    bearer(headers).ok_or_else(|| ApiError::unauthenticated("Sign in first."))?;
                let claims = verifier.verify(token).await?;
                claims.identify(&verifier.entra)
            }
            Self::Open => Ok(Identified {
                caller: Caller {
                    id: "dev".into(),
                    name: "Developer".into(),
                    kind: CallerKind::Person,
                },
                rights: Rights {
                    ban: true,
                    stop: true,
                    alert: true,
                    recipients: true,
                },
                role_ban: String::new(),
                role_stop: String::new(),
                role_alert: String::new(),
                role_recipients: String::new(),
            }),
        }
    }
}

impl Authenticator {
    /// The object ID of the application that sends the request. It needs no role: who may do what with it is
    /// decided by whoever asks.
    pub async fn application(&self, headers: &HeaderMap) -> ApiResult<String> {
        let Self::Entra(verifier) = self else {
            return Err(ApiError::forbidden("Nobody signs in here."));
        };
        let token = bearer(headers).ok_or_else(|| ApiError::unauthenticated("Send a token."))?;
        let claims = verifier.verify(token).await?;
        if claims.scp.is_some() || claims.sub != claims.oid {
            return Err(ApiError::forbidden("This is for applications."));
        }
        Ok(claims.oid)
    }
}

impl Verifier {
    async fn verify(&self, token: &str) -> ApiResult<Claims> {
        let key = self.keys.key_of(token).await.map_err(|error| match error {
            KeyError::Refused(why) => ApiError::unauthenticated(why),
            KeyError::NoKeys => ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "Microsoft Entra ID cannot be reached to check the sign-in.",
            ),
        })?;
        let Entra {
            authority,
            tenant_id,
            audience,
            ..
        } = &self.entra;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_nbf = true;
        validation.set_audience(&[audience]);
        validation.set_issuer(&[format!("{authority}/{tenant_id}/v2.0")]);
        validation.set_required_spec_claims(&["exp", "aud", "iss"]);
        let claims = decode::<Claims>(token, &key, &validation)
            .map_err(|error| ApiError::unauthenticated(error.to_string()))?
            .claims;
        if claims.tid != *tenant_id {
            return Err(ApiError::unauthenticated(
                "The sign-in belongs to another tenant.",
            ));
        }
        Ok(claims)
    }
}

impl Claims {
    fn has(&self, role: &str) -> bool {
        self.roles.iter().any(|name| name == role)
    }

    /// Whom an access token speaks for. One without `scp` belongs to an application itself, or is no access token:
    /// only for applications `sub` is the object ID.
    fn identify(self, entra: &Entra) -> ApiResult<Identified> {
        let no_access_token =
            || ApiError::unauthenticated("This is no access token for this Hammer.");
        let kind = match &self.scp {
            None if self.sub != self.oid => return Err(no_access_token()),
            None => CallerKind::Application,
            Some(scopes) if !scopes.split(' ').any(|scope| scope == entra.scope) => {
                return Err(no_access_token());
            }
            // any application the scope was granted to can get a token for a person; the operator may name them
            Some(_) if !entra.allows_client(self.azp.as_deref()) => {
                return Err(ApiError::forbidden(
                    "The application you signed in through may not be used with this Hammer.",
                ));
            }
            Some(_) => match self.acct {
                Some(0) => CallerKind::Person,
                Some(_) => return Err(ApiError::forbidden("Guests cannot use Hammer.")),
                None => {
                    return Err(ApiError::forbidden(
                        "The sign-in does not say whether you belong to the organisation. The app registration of \
                         this Hammer needs the optional claim 'acct'.",
                    ));
                }
            },
        };
        let has = |role: &Option<String>| role.as_deref().is_some_and(|role| self.has(role));
        let rights = Rights {
            ban: self.has(&entra.role_ban),
            stop: self.has(&entra.role_stop),
            alert: has(&entra.role_alert),
            recipients: has(&entra.role_recipients),
        };
        if !rights.has_any() {
            return Err(ApiError::forbidden(
                "Your sign-in has no role at this Hammer.",
            ));
        }
        let name = match kind {
            CallerKind::Person => self
                .name
                .as_deref()
                .and_then(|name| one_line(name, MAX_NAME)),
            CallerKind::Application => entra.application_names.get(&self.oid).cloned(),
        };
        let name = name.filter(|name| !name.is_empty());
        Ok(Identified {
            caller: Caller {
                name: name.unwrap_or_else(|| self.oid.clone()),
                id: self.oid,
                kind,
            },
            rights,
            role_ban: entra.role_ban.clone(),
            role_stop: entra.role_stop.clone(),
            role_alert: entra.role_alert.clone().unwrap_or_default(),
            role_recipients: entra.role_recipients.clone().unwrap_or_default(),
        })
    }
}

/// The token of an `Authorization: Bearer …` header.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim())
        .filter(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn entra() -> Entra {
        Entra {
            authority: "https://login.example.com".into(),
            tenant_id: "tenant".into(),
            audience: "hammer".into(),
            scope: "access".into(),
            role_ban: "Hammer.Ban".into(),
            role_stop: "Hammer.Stop".into(),
            role_alert: None,
            role_recipients: None,
            application_names: BTreeMap::from([("bot".to_owned(), "Orchestrator".to_owned())]),
            allowed_clients: Vec::new(),
        }
    }

    fn person() -> Claims {
        Claims {
            oid: "ada".into(),
            tid: "tenant".into(),
            sub: "ada-here".into(),
            name: Some("Ada\nExample".into()),
            roles: vec!["Hammer.Ban".into(), "Hammer.Stop".into()],
            scp: Some("access".into()),
            acct: Some(0),
            azp: Some("console".into()),
        }
    }

    fn application() -> Claims {
        Claims {
            oid: "bot".into(),
            sub: "bot".into(),
            name: None,
            scp: None,
            acct: None,
            ..person()
        }
    }

    /// A Hammer that tells people by SMS has two more roles.
    fn entra_with_alerts() -> Entra {
        Entra {
            role_alert: Some("Hammer.Alert".into()),
            role_recipients: Some("Hammer.Recipients".into()),
            ..entra()
        }
    }

    const NOTHING: Rights = Rights {
        ban: false,
        stop: false,
        alert: false,
        recipients: false,
    };

    fn status(claims: Claims) -> u16 {
        let refused = claims.identify(&entra()).expect_err("it is refused");
        refused.status.as_u16()
    }

    #[test]
    fn people_and_applications_have_the_same_rights() {
        let all = Rights {
            ban: true,
            stop: true,
            ..NOTHING
        };
        let ada = person().identify(&entra()).expect("a caller");
        assert_eq!((ada.caller.kind, ada.rights), (CallerKind::Person, all));
        assert_eq!(
            (ada.caller.id.as_str(), ada.caller.name.as_str()),
            ("ada", "Ada Example")
        );
        let bot = application().identify(&entra()).expect("a caller");
        assert_eq!(
            (bot.caller.kind, bot.rights),
            (CallerKind::Application, all)
        );
        assert_eq!(bot.caller.name, "Orchestrator");
        // nobody names itself: an application the operator did not name is known by its ID
        let unnamed = Claims {
            oid: "other".into(),
            sub: "other".into(),
            name: Some("Ada".into()),
            ..application()
        };
        assert_eq!(
            unnamed.identify(&entra()).expect("a caller").caller.name,
            "other"
        );
    }

    #[test]
    fn a_role_allows_its_half() {
        for claims in [person(), application()] {
            let only_ban = Claims {
                roles: vec!["Hammer.Ban".into(), "Other".into()],
                ..claims
            };
            let identified = only_ban.identify(&entra()).expect("a caller");
            assert_eq!(
                identified.rights,
                Rights {
                    ban: true,
                    ..NOTHING
                }
            );
            assert!(identified.require(Right::Read).is_ok());
            assert!(identified.require(Right::Ban).is_ok());
            let refused = identified.require(Right::Stop).expect_err("it is refused");
            assert_eq!(refused.status, StatusCode::FORBIDDEN);
            assert!(refused.message.contains("Hammer.Stop"));
        }
    }

    #[test]
    fn the_roles_for_alerts_count_only_where_there_are_alerts() {
        for claims in [person(), application()] {
            let with = |role: &str| Claims {
                roles: vec![role.into()],
                ..claims.clone()
            };
            // one of them is enough to come in and to read
            let alerting = with("Hammer.Alert").identify(&entra_with_alerts());
            let alerting = alerting.expect("a caller");
            let only_alert = Rights {
                alert: true,
                ..NOTHING
            };
            assert_eq!(alerting.rights, only_alert);
            assert!(
                alerting.require(Right::Read).is_ok() && alerting.require(Right::Alert).is_ok()
            );
            for (right, role) in [
                (Right::Recipients, "Hammer.Recipients"),
                (Right::Ban, "Hammer.Ban"),
                (Right::Stop, "Hammer.Stop"),
            ] {
                let refused = alerting.require(right).expect_err("it is refused");
                assert!(refused.message.contains(role), "{role}");
            }
            let keeping = with("Hammer.Recipients").identify(&entra_with_alerts());
            let keeping = keeping.expect("a caller");
            let only_recipients = Rights {
                recipients: true,
                ..NOTHING
            };
            assert_eq!(keeping.rights, only_recipients);
            assert!(keeping.require(Right::Alert).is_err());
            // a Hammer without alerts knows neither role: nothing changes there
            for role in ["Hammer.Alert", "Hammer.Recipients"] {
                let refused = with(role).identify(&entra()).expect_err("it is refused");
                assert_eq!(refused.status, StatusCode::FORBIDDEN, "{role}");
            }
        }
    }

    #[test]
    fn others_do_not_pass() {
        let refused = [
            (
                "guest",
                403,
                Claims {
                    acct: Some(1),
                    ..person()
                },
            ),
            (
                "unknown kind of account",
                403,
                Claims {
                    acct: None,
                    ..person()
                },
            ),
            (
                "no role",
                403,
                Claims {
                    roles: vec![],
                    ..person()
                },
            ),
            (
                "another role",
                403,
                Claims {
                    roles: vec!["Hammer.Admin".into()],
                    ..person()
                },
            ),
            (
                "another scope",
                401,
                Claims {
                    scp: Some("other".into()),
                    ..person()
                },
            ),
            (
                "an ID token",
                401,
                Claims {
                    scp: None,
                    ..person()
                },
            ),
            (
                "an application without a role",
                403,
                Claims {
                    roles: vec![],
                    ..application()
                },
            ),
        ];
        for (who, expected, claims) in refused {
            assert_eq!(status(claims), expected, "{who}");
        }
    }

    #[test]
    fn people_sign_in_through_the_applications_the_operator_names() {
        let entra = Entra {
            allowed_clients: vec!["console".into()],
            ..entra()
        };
        assert!(person().identify(&entra).is_ok());
        for azp in [Some("other".to_owned()), None] {
            let through_other = Claims { azp, ..person() };
            let refused = through_other.identify(&entra).expect_err("it is refused");
            assert_eq!(refused.status, StatusCode::FORBIDDEN);
        }
        // an application speaks for itself: its role is what the operator gave it
        assert!(application().identify(&entra).is_ok());
    }

    #[test]
    fn only_bearer_tokens_are_read() {
        let read = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::AUTHORIZATION, value.parse().expect("a header"));
            bearer(&headers).map(str::to_owned)
        };
        assert_eq!(read("bearer abc"), Some("abc".to_owned()));
        assert_eq!(read("Basic abc"), None);
        assert_eq!(read("Bearer "), None);
    }
}
