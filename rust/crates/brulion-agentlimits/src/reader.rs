//! `reader.h`: `LimitsReader` — the subscription limits of agents' accounts read over the host's
//! HTTP ([`crate::limits`]), at most every [`LimitsReader::REFRESH_MS`] per account: an account
//! is a provider and its sign-in file, so two agents of one account (Claude Code with two
//! models) share one reading. [`LimitsReader::refresh`] reads them when the last reading that
//! reached the provider is older than that (a reading without a request — no sign-in file, an
//! expired token — is tried again at once: it costs nothing), `refresh(force)` at once unless
//! one is on its way. The sign-in file is read for each request; its token lives only in that
//! request (and is registered with the event log's redaction while it is on its way), never kept
//! in the reader, never logged.
//!
//! The Qt signal `changed(key)` is [`LimitsReader::take_changed`]: the keys of the accounts whose
//! limits or busy state changed since the last call. The answer arrives through the host's
//! callback on its main thread (R7: the reader's state is that thread's, an `Rc`); a reader dropped with a request on its way ignores it.

use std::cell::{RefCell, RefMut};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_host::{Clock, Http, HttpResult};
use brulion_log::ScopedSecret;

use crate::limits::{
    Credentials, Failure, Limits, Provider, failure_code, read_credentials, usage_from_result,
    usage_request,
};

/// The event log's category of the C++ module (`lcApp`).
const LOG_TARGET: &str = "brulion.app";

/// An account whose limits are read: its provider and sign-in file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Account {
    pub provider: Provider,
    pub file: String,
}

impl Account {
    pub fn new(provider: Provider, file: impl Into<String>) -> Self {
        Self {
            provider,
            file: file.into(),
        }
    }

    /// "claude:/home/ola/.claude/.credentials.json".
    pub fn key(&self) -> String {
        format!("{}:{}", self.provider.name(), self.file)
    }

    pub fn valid(&self) -> bool {
        self.provider != Provider::None && !self.file.is_empty()
    }
}

/// How a sign-in file is read (default: [`read_credentials`]) — tests.
pub type CredentialsReader = Box<dyn Fn(Provider, &str) -> Credentials>;

#[derive(Debug, Default)]
struct Entry {
    limits: Limits,
    /// UTC ms of the last request that went out.
    requested_at_ms: Option<i64>,
    busy: bool,
}

#[derive(Debug, Default)]
struct State {
    entries: HashMap<String, Entry>,
    changed: Vec<String>,
}

impl State {
    fn store(&mut self, key: &str, limits: Limits) {
        let entry = self.entries.entry(key.to_owned()).or_default();
        entry.limits = limits;
        entry.busy = false;
        self.changed.push(key.to_owned());
    }
}

/// The limits of agents' accounts, read at most every five minutes each.
pub struct LimitsReader {
    state: Rc<RefCell<State>>,
    clock: Arc<dyn Clock>,
    read: CredentialsReader,
}

impl std::fmt::Debug for LimitsReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LimitsReader").finish_non_exhaustive()
    }
}

impl LimitsReader {
    /// The shortest time between two requests for one account (but a forced refresh).
    pub const REFRESH_MS: i64 = 5 * 60 * 1000;

    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            state: Rc::new(RefCell::new(State::default())),
            clock,
            read: Box::new(read_credentials),
        }
    }

    /// How a sign-in file is read (default: [`read_credentials`]) — tests.
    pub fn set_credentials_reader(
        &mut self,
        read: impl Fn(Provider, &str) -> Credentials + 'static,
    ) {
        self.read = Box::new(read);
    }

    /// The state, for one short step: never held across a call into the host, whose callbacks
    /// come later (and not inside `send`), so no borrow is ever taken twice.
    fn lock(&self) -> RefMut<'_, State> {
        self.state.borrow_mut()
    }

    /// The last limits of `account` (`checked_at_ms` `None`: never read).
    pub fn limits(&self, account: &Account) -> Limits {
        match self.lock().entries.get(&account.key()) {
            Some(entry) => entry.limits.clone(),
            None => Limits {
                provider: account.provider,
                ..Limits::default()
            },
        }
    }

    /// A request for it is on its way.
    pub fn busy(&self, account: &Account) -> bool {
        self.lock()
            .entries
            .get(&account.key())
            .is_some_and(|entry| entry.busy)
    }

    /// The keys of the accounts whose `limits()` or `busy()` changed since the last call (the
    /// `changed` signal).
    pub fn take_changed(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().changed)
    }

    /// Reads them when they are older than [`Self::REFRESH_MS`] (or never reached the provider);
    /// `force`: now (a manual refresh) unless a request is on its way. True when a reading
    /// started.
    pub fn refresh(&self, http: &dyn Http, account: &Account, force: bool) -> bool {
        if !account.valid() {
            return false;
        }
        let key = account.key();
        let now_ms = self.clock.now_utc_ms();
        {
            let mut guard = self.lock();
            let entry = guard.entries.entry(key.clone()).or_default();
            if entry.busy {
                return false;
            }
            if !force
                && entry
                    .requested_at_ms
                    .is_some_and(|at| now_ms - at < Self::REFRESH_MS)
            {
                return false;
            }
        }

        // The sign-in, read now: a token is never kept beyond this request.
        let credentials = (self.read)(account.provider, &account.file);
        let expired = credentials.expires_at_ms.is_some_and(|at| at <= now_ms);
        if !credentials.ok() || expired {
            let failure = if credentials.ok() {
                Failure::Expired
            } else if credentials.failure == Failure::None {
                Failure::NoCredentials
            } else {
                credentials.failure
            };
            log::info!(
                target: LOG_TARGET,
                "{} limits not read: {}",
                account.provider.name(),
                failure_code(failure)
            );
            let mut guard = self.lock();
            if let Some(entry) = guard.entries.get_mut(&key) {
                entry.requested_at_ms = None; // (nothing went out: tried again the next time)
            }
            guard.store(
                &key,
                Limits {
                    provider: account.provider,
                    checked_at_ms: Some(now_ms),
                    failure,
                    ..Limits::default()
                },
            );
            return false;
        }
        {
            let mut guard = self.lock();
            let state = &mut *guard;
            let entry = state.entries.entry(key.clone()).or_default();
            entry.busy = true;
            entry.requested_at_ms = Some(now_ms);
            state.changed.push(key.clone());
        }
        let request = usage_request(account.provider, &credentials);
        // (The token in the log's redaction while the request is on its way.)
        let secret = ScopedSecret::new(credentials.token.clone());
        let provider = account.provider;
        let state = Rc::downgrade(&self.state);
        let clock = Arc::clone(&self.clock);
        http.send(
            request,
            Box::new(move |result: HttpResult| {
                let _secret = secret;
                finish(&state, clock.as_ref(), &key, provider, &result);
            }),
        );
        true
    }
}

/// The answer of a request: stored, unless the reader is gone.
fn finish(
    state: &Weak<RefCell<State>>,
    clock: &dyn Clock,
    key: &str,
    provider: Provider,
    result: &HttpResult,
) {
    let Some(state) = state.upgrade() else {
        return;
    };
    let read = usage_from_result(provider, result, Some(clock.now_utc_ms()));
    if read.ok() {
        log::info!(
            target: LOG_TARGET,
            "{} limits read: {} windows",
            provider.name(),
            read.windows.len()
        );
    } else {
        log::info!(
            target: LOG_TARGET,
            "{} limits not read: {} (HTTP {})",
            provider.name(),
            failure_code(read.failure),
            read.status
        );
    }
    state.borrow_mut().store(key, read);
}
