//! Keeps the state in one file: a blob in Azure, or a file for development.
//!
//! The file is all Hammer remembers. A change is written here first and acted on afterwards, and it is written only
//! if nobody else changed the file in between: two instances can run side by side.

use std::{path::PathBuf, sync::Arc, time::Duration};

use reqwest::{Response, StatusCode, header};
use tokio::sync::{Mutex, watch};
use url::Url;

use crate::{deadline::Deadline, state::State, tokens::Credential};

const API_VERSION: &str = "2023-11-03";
/// So often a change is made again on top of what another instance wrote.
const ATTEMPTS: usize = 5;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the file was changed by another instance")]
    Conflict,
    #[error("the file is not readable: {0}")]
    Unreadable(String),
    /// It was there when this instance read it last. An empty state in its place would unban everybody and forget
    /// what was stopped.
    #[error("the file is gone")]
    Missing,
    /// The storage got the request, or not.
    #[error("no answer from the storage: {0}")]
    NoAnswer(String),
    /// The file was written, or not, and it could not be read to find out.
    #[error("it is unclear whether the file was written: {0}")]
    Unclear(String),
    /// The change was given up before it was written: its time was over.
    #[error("the change was not written in time")]
    Late,
    #[error("{0}")]
    Other(String),
}

pub enum Store {
    Blob {
        url: Url,
        credential: Box<Credential>,
        http: reqwest::Client,
    },
    /// Files have no ETag: one developer runs one server.
    File(PathBuf),
}

enum Read {
    /// Still the version asked about.
    Same,
    Nothing,
    Content {
        body: Vec<u8>,
        etag: Option<String>,
    },
}

fn other(error: impl std::fmt::Display) -> StoreError {
    StoreError::Other(error.to_string())
}

fn etag_of(response: &Response) -> Option<String> {
    let etag = response.headers().get(header::ETAG)?;
    etag.to_str().ok().map(str::to_owned)
}

impl Store {
    async fn read(&self, known: Option<&str>) -> Result<Read, StoreError> {
        let (url, credential, http) = match self {
            Self::Blob {
                url,
                credential,
                http,
            } => (url, credential, http),
            Self::File(path) => {
                return match tokio::fs::read(path).await {
                    Ok(body) => Ok(Read::Content { body, etag: None }),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Read::Nothing),
                    Err(error) => Err(other(error)),
                };
            }
        };
        let mut request = http.get(url.clone());
        if let Some(etag) = known {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        let response = send(request, credential).await?;
        match response.status() {
            StatusCode::NOT_MODIFIED => Ok(Read::Same),
            // a missing container is a mistake in the setup, not an empty list
            StatusCode::NOT_FOUND if code_of(&response) == "BlobNotFound" => Ok(Read::Nothing),
            status if status.is_success() => {
                let etag = etag_of(&response);
                let body = response
                    .bytes()
                    .await
                    .map_err(|error| other(error.without_url()))?;
                Ok(Read::Content {
                    body: body.into(),
                    etag,
                })
            }
            _ => Err(refusal(&response)),
        }
    }

    /// Writes the file if it still is the version with this ETag, or if there still is none.
    async fn write(
        &self,
        body: Vec<u8>,
        known: Option<&str>,
    ) -> Result<Option<String>, StoreError> {
        let (url, credential, http) = match self {
            Self::Blob {
                url,
                credential,
                http,
            } => (url, credential, http),
            Self::File(path) => {
                // a server that ends while it writes must not leave half a file
                let draft = path.with_extension("new");
                tokio::fs::write(&draft, body).await.map_err(other)?;
                tokio::fs::rename(&draft, path).await.map_err(other)?;
                return Ok(None);
            }
        };
        let condition = match known {
            Some(etag) => (header::IF_MATCH, etag),
            None => (header::IF_NONE_MATCH, "*"),
        };
        let request = http
            .put(url.clone())
            .header("x-ms-blob-type", "BlockBlob")
            .header(header::CONTENT_TYPE, "application/json")
            .header(condition.0, condition.1)
            .body(body);
        let response = match send(request, credential).await {
            Err(StoreError::NoAnswer(why)) => return Err(StoreError::Unclear(why)),
            sent => sent?,
        };
        match response.status() {
            StatusCode::PRECONDITION_FAILED | StatusCode::CONFLICT => Err(StoreError::Conflict),
            status if status.is_success() => match etag_of(&response) {
                Some(etag) => Ok(Some(etag)),
                None => Err(StoreError::Other("the storage sent no ETag".into())),
            },
            // the storage may have written before it failed
            status if status.is_server_error() => {
                Err(StoreError::Unclear(refusal(&response).to_string()))
            }
            _ => Err(refusal(&response)),
        }
    }
}

async fn send(
    request: reqwest::RequestBuilder,
    credential: &Credential,
) -> Result<Response, StoreError> {
    let token = credential.token().await.map_err(other)?;
    let request = request
        .header("x-ms-version", API_VERSION)
        .bearer_auth(token);
    let sent = request.send().await;
    sent.map_err(|error| StoreError::NoAnswer(error.without_url().to_string()))
}

fn code_of(response: &Response) -> &str {
    let code = response.headers().get("x-ms-error-code");
    code.and_then(|code| code.to_str().ok()).unwrap_or_default()
}

fn refusal(response: &Response) -> StoreError {
    let (status, code) = (response.status(), code_of(response));
    StoreError::Other(format!("the storage answered {status} {code}"))
}

/// What is known about the file.
#[derive(Default)]
struct Held {
    /// Whether `etag` is the one of the state this instance knows.
    is_read: bool,
    etag: Option<String>,
    /// Whether the file was there when this instance read or wrote it last.
    exists: bool,
}

pub struct Keeper {
    store: Store,
    /// Locked during a change, so that one follows the other.
    held: Mutex<Held>,
    /// Nothing until the file was read once.
    state: watch::Sender<Option<Arc<State>>>,
}

impl Keeper {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            held: Mutex::default(),
            state: watch::Sender::new(None),
        }
    }

    /// Tells about every new state.
    pub fn subscribe(&self) -> watch::Receiver<Option<Arc<State>>> {
        self.state.subscribe()
    }

    /// The state as this instance knows it. `refresh` gets what another instance changed.
    pub async fn current(&self) -> Result<Arc<State>, StoreError> {
        let known = self.known();
        match known {
            Some(state) => Ok(state),
            None => self.refresh().await,
        }
    }

    /// The state as it was read last, without asking; nothing before the first read.
    pub fn known(&self) -> Option<Arc<State>> {
        self.state.borrow().clone()
    }

    pub async fn refresh(&self) -> Result<Arc<State>, StoreError> {
        let mut held = self.held.lock().await;
        self.read(&mut held).await
    }

    async fn read(&self, held: &mut Held) -> Result<Arc<State>, StoreError> {
        let known = self.state.borrow().clone();
        let etag = held.etag.as_deref().filter(|_| held.is_read);
        let (state, etag, exists) = match self.store.read(etag).await? {
            Read::Same => {
                return known.ok_or_else(|| StoreError::Other("the storage sent nothing".into()));
            }
            Read::Nothing if held.exists => return Err(StoreError::Missing),
            Read::Nothing => (State::default(), None, false),
            Read::Content { body, etag } => {
                let state: State = serde_json::from_slice(&body)
                    .map_err(|error| StoreError::Unreadable(error.to_string()))?;
                if !state.is_known() {
                    return Err(StoreError::Unreadable(
                        "it is of a version this Hammer does not read".into(),
                    ));
                }
                (state.upgraded(), etag, true)
            }
        };
        if known.is_none() && exists {
            let (bans, stopped) = (state.bans.len(), state.stopped.len());
            tracing::info!(bans, stopped, "the state was read");
        } else if known.is_none() {
            tracing::info!("there is no file with a state yet: Hammer begins with an empty one");
        }
        *held = Held {
            is_read: true,
            etag,
            exists,
        };
        Ok(self.publish(state))
    }

    /// Wakes whoever waits for a change only if there is one.
    fn publish(&self, state: State) -> Arc<State> {
        self.state.send_if_modified(|known| {
            let is_new = known.as_deref() != Some(&state);
            if is_new {
                *known = Some(Arc::new(state));
            }
            is_new
        });
        self.state.borrow().clone().expect("it was just set")
    }

    /// Changes the state and returns once the change is in the file. `act` runs again when another instance was
    /// faster; when it fails, nothing is written.
    pub async fn change<T, E>(&self, act: impl FnMut(&mut State) -> Result<T, E>) -> Result<T, E>
    where
        E: From<StoreError>,
    {
        self.change_by(None, act).await
    }

    /// Like `change`, for a call somebody waits for: a write that has not begun by the deadline is not begun. The
    /// storage may be slow, or many calls may wait for one another, and none of them is to take effect long after
    /// its caller was told that it failed. A write that has begun is brought to its end.
    pub async fn change_by<T, E>(
        &self,
        deadline: Option<Deadline>,
        mut act: impl FnMut(&mut State) -> Result<T, E>,
    ) -> Result<T, E>
    where
        E: From<StoreError>,
    {
        let mut held = self.held.lock().await;
        // what a write was to bring about whose answer did not come, and why not
        let mut unclear: Option<(State, T, String)> = None;
        // what the change did when it was written without an answer, and the file is not as that write left it
        let mut first: Option<T> = None;
        let mut attempt = 1;
        loop {
            // What another instance wrote matters even if nothing is to change: a wish can look as if it was fulfilled.
            // Without news this costs one short request.
            let known = match (self.read(&mut held).await, unclear.take()) {
                // the write got through after all
                (Ok(known), Some((wanted, result, _))) if *known == wanted => return Ok(result),
                (Ok(known), Some((_, result, _))) => {
                    first.get_or_insert(result);
                    known
                }
                (Ok(known), None) => known,
                (Err(_), Some((.., why))) => return Err(StoreError::Unclear(why).into()),
                (Err(error), None) => return Err(error.into()),
            };
            let mut state = State::clone(&known);
            let result = act(&mut state)?;
            // what the change added may need a later version of the file
            let state = state.upgraded();
            if state == *known {
                // Nothing is left to do. After a write without an answer that is so when the write got through
                // and another instance wrote after it. Then the first run tells what this change did, not the
                // one that found it done; the caller and the log have to learn it.
                return Ok(first.unwrap_or(result));
            }
            if deadline.is_some_and(Deadline::is_over) {
                return Err(StoreError::Late.into());
            }
            let body = serde_json::to_vec(&state).map_err(other)?;
            // if the answer gets lost, the file may be written or not: it is read again before the next change
            let etag = held.etag.take();
            held.is_read = false;
            match self.store.write(body, etag.as_deref()).await {
                Ok(etag) => {
                    *held = Held {
                        is_read: true,
                        etag,
                        exists: true,
                    };
                    self.publish(state);
                    return Ok(result);
                }
                Err(StoreError::Conflict) if attempt < ATTEMPTS => {}
                // The next read tells whether the file is as it was to be. If not, the change is made again: every
                // change can be made twice.
                Err(StoreError::Unclear(why)) if attempt < ATTEMPTS => {
                    unclear = Some((state, result, why));
                }
                Err(error) => return Err(error.into()),
            }
            attempt += 1;
        }
    }
}

/// Waits, and ends early once `key` gives something else than it did for `before`.
pub async fn sleep_unless<K: PartialEq>(
    changes: &mut watch::Receiver<Option<Arc<State>>>,
    wait: Duration,
    before: Option<&State>,
    key: impl Fn(&State) -> K,
) {
    let before = before.map(&key);
    let is_new = changes.wait_for(|state| state.as_deref().map(&key) != before);
    let _ = tokio::time::timeout(wait, is_new).await;
}
