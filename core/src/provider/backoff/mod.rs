//! One connection's in-memory Retry-After state. A new credential may verify
//! even while the old account waits. Once verified, it shares that account's
//! outstanding waits. Repeated edits while unverified can each start a new
//! identity request. Returning to a previous endpoint or feed starts over.
//! No credential history, cross-connection or disk state. Admission cannot
//! recall bytes already released to the transport.

use chrono::{DateTime, Utc};
use reqwest::{StatusCode, header::HeaderMap};
use std::{
    collections::BTreeMap,
    error::Error,
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

use super::{
    adapter,
    connection::Connection,
    github,
    provider_config::{ConfigSource, ProviderConfigValueType},
    remote_api::public_base,
    remote_error::{ApiError, Delay},
};
use crate::model::{IdentityEvidence, Source};

#[derive(Debug)]
pub(crate) struct Receipt {
    pub(crate) wall: DateTime<Utc>,
    received: Instant,
    delay: Option<Delay>,
}

impl Receipt {
    pub(crate) fn headers(
        issued: Option<&Issued>,
        status: StatusCode,
        headers: &HeaderMap,
    ) -> Self {
        let received = Instant::now();
        let wall = Utc::now();
        let delay = Delay::read(headers, wall);
        if let (Some(issued), Some(delay)) = (issued, delay) {
            issued.observe(
                received,
                delay,
                ApiError::status_without_body(status, headers, wall),
            );
        }
        Self {
            wall,
            received,
            delay,
        }
    }

    pub(crate) fn query(&self, issued: Option<&Issued>, answer: &super::remote_error::QueryAnswer) {
        if let (Some(issued), Some(delay)) = (issued, self.delay)
            && let Some(cause) = answer.rate_limit()
        {
            issued.observe(self.received, delay, cause);
        }
    }
}

tokio::task_local! {
    static CURRENT: Issued;
}

/// Captured under the host lock. The initial account stays fixed for every
/// send, retry and redirect of the check. Its runtime gets a new attribution
/// only when the check has been accepted.
#[derive(Clone, Default)]
pub(crate) struct Issued {
    shared: Arc<Mutex<State>>,
    generation: u64,
    address: u64,
    credential: u64,
    account: Option<String>,
    observed: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    retired: bool,
    generation: u64,
    address: u64,
    credential: u64,
    account: Option<String>,
    waits: BTreeMap<Option<String>, Wait>,
}

struct Wait {
    received: Instant,
    delay: Delay,
    // Only header evidence or a pathless, messageless rate-limit code.
    cause: ApiError,
}

impl Wait {
    fn remaining(&self, now: Instant) -> Option<Duration> {
        match self.delay {
            Delay::Unbounded => None,
            Delay::Seconds(seconds) => Some(
                Duration::from_secs(seconds)
                    .saturating_sub(now.saturating_duration_since(self.received)),
            ),
        }
    }
}

impl State {
    fn prune(&mut self, now: Instant) {
        self.waits
            .retain(|_, wait| wait.remaining(now) != Some(Duration::ZERO));
    }

    fn extend(&mut self, account: Option<String>, wait: Wait) {
        let now = Instant::now();
        self.prune(now);
        let remaining = wait.remaining(now);
        if remaining == Some(Duration::ZERO) {
            return;
        }
        if let Some(old) = self.waits.get(&account) {
            match (old.remaining(now), remaining) {
                (None, _) => return,
                (Some(a), Some(b)) if a >= b => return,
                _ => {}
            }
        }
        self.waits.insert(account, wait);
    }
}

impl Issued {
    pub(crate) fn current() -> Option<Self> {
        CURRENT.try_with(Clone::clone).ok()
    }

    pub(crate) async fn scope<T>(&self, work: impl Future<Output = T>) -> T {
        CURRENT.scope(self.clone(), work).await
    }

    pub(crate) fn retire(&self) {
        let mut state = self.shared.lock().unwrap();
        state.retired = true;
        state.waits.clear();
        state.account = None;
    }

    pub(crate) fn superseded(&self) -> bool {
        let state = self.shared.lock().unwrap();
        state.retired || self.generation != state.generation
    }

    pub(crate) fn replace(&self, old: &Connection, new: &Connection) -> Self {
        if old.instance().is_some() && old.instance() != new.instance() {
            self.retire();
            return Self::default();
        }
        let mut address_changed = false;
        let mut credential_changed = false;
        for &key in adapter(new.source()).config_requirements() {
            if key.account && key.value_type() == ProviderConfigValueType::Url {
                // Match the request builder, including GitHub's derived API base.
                // Cache fingerprints instead reject addresses with query or fragment.
                let base = |connection: &Connection| {
                    let url = connection.values().effective(key)?;
                    if *connection.source() == Source::Github {
                        public_base(github::api::api_base(&url)?.as_str()).ok()
                    } else {
                        public_base(&url).ok()
                    }
                };
                address_changed |= base(old) != base(new);
            } else if key.account || *new.source() == Source::Calendar {
                credential_changed |=
                    old.values().get_stored(key.name) != new.values().get_stored(key.name);
            }
        }
        let mut state = self.shared.lock().unwrap();
        state.generation += 1;
        state.prune(Instant::now());
        if address_changed {
            state.address += 1;
            state.waits.clear();
        }
        if address_changed || credential_changed {
            state.credential += 1;
            state.account = None;
            state.waits.remove(&None);
        }
        Self {
            shared: self.shared.clone(),
            generation: state.generation,
            address: state.address,
            credential: state.credential,
            account: state.account.clone(),
            observed: Arc::default(),
        }
    }

    pub(crate) fn verified(&self, identity: &IdentityEvidence) -> Self {
        let mut runtime = Self {
            observed: Arc::default(),
            ..self.clone()
        };
        if let IdentityEvidence::Verified(identity) = identity {
            let mut state = self.shared.lock().unwrap();
            if !state.retired && self.generation == state.generation {
                runtime.account = Some(identity.id.clone());
                state.account = runtime.account.clone();
                if let Some(wait) = state.waits.remove(&None) {
                    state.extend(runtime.account.clone(), wait);
                }
            }
        }
        runtime
    }

    pub(crate) fn observed(&self) -> bool {
        self.observed.load(Ordering::Relaxed)
    }

    pub(crate) fn waiting(&self) -> bool {
        let mut state = self.shared.lock().unwrap();
        state.prune(Instant::now());
        state.waits.contains_key(&self.account)
    }

    pub(crate) fn admit(&self) -> Result<(), Refusal> {
        let mut state = self.shared.lock().unwrap();
        if state.retired || self.generation != state.generation {
            return Err(Refusal::Superseded);
        }
        state.prune(Instant::now());
        if let Some(wait) = state.waits.get(&self.account) {
            self.observed.store(true, Ordering::Relaxed);
            return Err(Refusal::Waiting(wait.cause.clone()));
        }
        Ok(())
    }

    /// The immutable handle is also the ticket for an already admitted send.
    /// Even a superseded generation can receive a reply for its original account.
    fn observe(&self, received: Instant, delay: Delay, cause: ApiError) {
        if delay == Delay::Seconds(0) || !cause.is_busy() {
            return;
        }
        self.observed.store(true, Ordering::Relaxed);
        let mut state = self.shared.lock().unwrap();
        if state.retired || state.address != self.address {
            return;
        }
        let account = match &self.account {
            Some(id) => Some(id.clone()),
            None if state.credential == self.credential => state.account.clone(),
            None => return,
        };
        state.extend(
            account,
            Wait {
                received,
                delay,
                cause,
            },
        );
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Refusal {
    Waiting(ApiError),
    Superseded,
}

impl Refusal {
    pub(crate) fn into_error(self) -> ApiError {
        match self {
            Self::Waiting(cause) => cause.previous_limit(),
            // The shared adapter API has no cancellation variant. The host
            // discards this generation and its diagnostics check the ticket.
            Self::Superseded => ApiError::Unreachable,
        }
    }

    pub(crate) fn from_transport(error: &reqwest::Error) -> Option<Self> {
        let mut source = error.source();
        while let Some(cause) = source {
            if let Some(refusal) = cause.downcast_ref::<Self>() {
                return Some(refusal.clone());
            }
            source = cause.source();
        }
        None
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Waiting(_) => "Request not sent. The server asked Activity Log to wait.",
            Self::Superseded => "Request not sent. The connection check was superseded.",
        })
    }
}

impl Error for Refusal {}

#[cfg(test)]
pub(crate) mod tests;
