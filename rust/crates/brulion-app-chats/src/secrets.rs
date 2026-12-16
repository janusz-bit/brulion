//! Secrets an AI agent asks the user for (`src/app/shell/chatsecrets.{h,cpp}`).
//!
//! A secret never enters the conversation page, the event log, or the agent's transcript:
//! by default it is written to a 0600 file via [`brulion_secretdrop::SecretDrop`] and deleted
//! when the turn ends or after 15 minutes (whichever comes first). When `inline_value` is set,
//! the value is returned directly and held in the log's redaction registry until the turn ends.
//!
//! Pure state machine: timers and filesystem access are lent through `now_ms` and [`SecretFs`];
//! signals become [`SecretEvent`]s drained via [`ChatSecrets::take_events`].

use std::collections::HashMap;

use brulion_log::SecretRegistry;
use brulion_qt::{left, simplified};
use brulion_qtjson::{Object, Value};
use brulion_qurl::{ParsingMode, Url};
use brulion_secretdrop::{MAX_LIFETIME_MS, SecretDrop, SecretFs, sweep};
use brulion_tr::tr;
use brulion_util::unicode::to_lower;

use crate::host::NotebookHost;
use crate::lineage::is_conversation_path;

/// Default time the app waits for the user to answer a secret request (5 minutes).
pub const DEFAULT_WAIT_MS: i64 = 5 * 60 * 1000;
/// Maximum time the app waits for the user to answer a secret request (10 minutes).
pub const MAX_WAIT_MS: i64 = 10 * 60 * 1000;
/// Minimum wait time (1 second).
pub const MIN_WAIT_MS: i64 = 1000;
/// Longest label kept (in UTF-16 units).
pub const MAX_LABEL_CHARS: usize = 80;
/// Longest reason kept (in UTF-16 units).
pub const MAX_REASON_CHARS: usize = 400;
/// Longest placeholder kept (in UTF-16 units).
pub const MAX_PLACEHOLDER_CHARS: usize = 80;
/// Longest agent name kept (in UTF-16 units).
pub const MAX_AGENT_CHARS: usize = 64;
/// Longest sign-in/setup URL accepted (in UTF-16 units).
pub const MAX_URL_CHARS: usize = 500;

const BAD_PARAMS: &str = "bad_params";
const NOT_FOUND: &str = "not_found";
const BUSY: &str = "busy";
const REFUSED: &str = "refused";
const TIMEOUT: &str = "timeout";
const FAILED: &str = "failed";

/// Request from an AI agent asking the user for a secret in a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRequest {
    /// Vault path of the conversation (`"AI/..."`).
    pub path: String,
    /// Short label shown on the card (`"GitHub token"`, `"the router's PIN"`).
    pub label: String,
    /// Why the agent needs it.
    pub reason: String,
    /// Placeholder text inside the secret input field.
    pub placeholder: String,
    /// Optional `http`/`https` URL of a sign-in or setup page.
    pub url: String,
    /// Name of the requesting agent (`""` -> `"An AI agent"`).
    pub agent: String,
    /// How long to wait before timing out (clamped to [`MIN_WAIT_MS`]..=[`MAX_WAIT_MS`]).
    pub wait_ms: i64,
    /// When true, deliver the secret value directly instead of via a 0600 file.
    pub inline_value: bool,
}

impl Default for SecretRequest {
    fn default() -> Self {
        Self {
            path: String::new(),
            label: String::new(),
            reason: String::new(),
            placeholder: String::new(),
            url: String::new(),
            agent: String::new(),
            wait_ms: DEFAULT_WAIT_MS,
            inline_value: false,
        }
    }
}

/// UI card payload for a pending secret request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SecretCard {
    pub agent: String,
    pub label: String,
    pub reason: String,
    pub placeholder: String,
    pub url: String,
    pub host: String,
    pub inline: bool,
}

/// Completion outcome of a [`SecretRequest`].
#[derive(Debug, Clone, PartialEq)]
pub enum SecretReply {
    /// Secret was handed over (JSON payload matching the remote-control response).
    Ok(Object),
    /// Request failed, timed out, or was refused/cancelled.
    Err {
        code: String,
        message: String,
        details: Object,
    },
}

/// Events emitted by [`ChatSecrets`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq)]
pub enum SecretEvent {
    /// Pending secret cards changed (revision bumped).
    Changed,
    /// A new secret request appeared for `path` with summary `question`.
    Asked { path: String, question: String },
    /// A user-facing toast/status message (e.g. when writing the secret file fails).
    Message { text: String, kind: String },
    /// A pending request completed (replaces the C++ `Reply` callbacks).
    Resolved { id: u64, reply: SecretReply },
    /// A handed-over secret's 15-minute lifetime expired and its file was deleted (`owner`: the
    /// drop's key for the conversation, `path`: the file, `""` for an inline value).
    Expired { owner: String, path: String },
}

#[derive(Debug)]
struct Pending {
    id: u64,
    request: SecretRequest,
    deadline_ms: i64,
}

fn one_line(text: &str, max: usize) -> String {
    left(&simplified(text), max).to_owned()
}

fn bounded_lines(text: &str, max: usize) -> String {
    left(text.trim(), max).to_owned()
}

fn make_details(pairs: &[(&str, &str)]) -> Object {
    let mut o = Object::new();
    for &(k, v) in pairs {
        o.insert(k, v);
    }
    o
}

/// Controller managing pending secret requests and 0600 secret-drop files per conversation.
#[derive(Debug)]
pub struct ChatSecrets<F: SecretFs> {
    drop: SecretDrop<F>,
    pending: HashMap<String, Pending>,
    /// lower(path) -> drop owner key (follows renames so files are discarded with their chat).
    /// Each conversation gets an owner key of its own ([`Self::new_owner`]), never its bare path:
    /// a new conversation under a renamed one's old name must not share the renamed one's files.
    handed: HashMap<String, String>,
    serial: u64,
    next_id: u64,
    next_owner: u64,
    events: Vec<SecretEvent>,
}

impl<F: SecretFs> ChatSecrets<F> {
    /// Creates a new controller rooted at `base`, sweeping any stale run folders left by crashes.
    pub fn new(mut fs: F, base: &str) -> Self {
        let _ = sweep(&mut fs, base);
        Self {
            drop: SecretDrop::new(fs, base),
            pending: HashMap::new(),
            handed: HashMap::new(),
            serial: 0,
            next_id: 1,
            next_owner: 1,
            events: Vec::new(),
        }
    }

    /// Creates a controller with a custom [`SecretRegistry`] (useful for isolated tests).
    pub fn with_registry(mut fs: F, base: &str, registry: &'static SecretRegistry) -> Self {
        let _ = sweep(&mut fs, base);
        Self {
            drop: SecretDrop::with_registry(fs, base, registry),
            pending: HashMap::new(),
            handed: HashMap::new(),
            serial: 0,
            next_id: 1,
            next_owner: 1,
            events: Vec::new(),
        }
    }

    /// Borrows the underlying [`SecretFs`].
    pub fn fs(&self) -> &F {
        self.drop.fs()
    }

    /// Mutably borrows the underlying [`SecretFs`].
    pub fn fs_mut(&mut self) -> &mut F {
        self.drop.fs_mut()
    }

    /// Current change serial (for UI invalidation).
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// Drains pending events in order.
    pub fn take_events(&mut self) -> Vec<SecretEvent> {
        std::mem::take(&mut self.events)
    }

    /// Drains only the replies to the requests `wanted` picks (in order), leaving every other
    /// event (cards, questions, toasts, expiries, other callers' replies) for [`Self::take_events`].
    pub fn take_replies(&mut self, mut wanted: impl FnMut(u64) -> bool) -> Vec<(u64, SecretReply)> {
        let mut replies = Vec::new();
        let mut kept = Vec::with_capacity(self.events.len());
        for event in std::mem::take(&mut self.events) {
            match event {
                SecretEvent::Resolved { id, reply } if wanted(id) => replies.push((id, reply)),
                other => kept.push(other),
            }
        }
        self.events = kept;
        replies
    }

    /// Starts a secret request.
    ///
    /// Returns `Ok(request_id)` if queued for the user (completion arrives later via
    /// [`SecretEvent::Resolved`]), or `Err(SecretReply::Err { .. })` immediately on validation
    /// or busy errors.
    pub fn ask(
        &mut self,
        request: SecretRequest,
        host: &dyn NotebookHost,
    ) -> Result<u64, SecretReply> {
        let mut r = request;
        r.label = one_line(&r.label, MAX_LABEL_CHARS);
        r.reason = bounded_lines(&r.reason, MAX_REASON_CHARS);
        r.placeholder = one_line(&r.placeholder, MAX_PLACEHOLDER_CHARS);
        r.agent = one_line(&r.agent, MAX_AGENT_CHARS);
        r.url = r.url.trim().to_owned();

        if r.label.is_empty() {
            return Err(SecretReply::Err {
                code: BAD_PARAMS.to_owned(),
                message: "Say what you ask for (label): \"GitHub token\", \"the router's PIN\""
                    .to_owned(),
                details: make_details(&[("param", "label")]),
            });
        }
        if !r.url.is_empty() {
            let url = Url::parse(&r.url, ParsingMode::Strict);
            let url_len = brulion_util::strings::utf16_len(&r.url);
            if url_len > MAX_URL_CHARS
                || !url.is_valid()
                || (url.scheme() != "https" && url.scheme() != "http")
                || url.host().is_empty()
                || url.has_user_info()
            {
                return Err(SecretReply::Err {
                    code: BAD_PARAMS.to_owned(),
                    message: "url is the address of a sign-in or setup page: http or https"
                        .to_owned(),
                    details: make_details(&[("param", "url")]),
                });
            }
            r.url = url.to_encoded();
        }
        if r.path.is_empty() || !host.exists(&r.path) || !is_conversation_path(&r.path) {
            return Err(SecretReply::Err {
                code: NOT_FOUND.to_owned(),
                message: "No such conversation".to_owned(),
                details: make_details(&[("param", "path")]),
            });
        }

        let key = to_lower(&r.path);
        if let Some(existing) = self.pending.get(&key) {
            return Err(SecretReply::Err {
                code: BUSY.to_owned(),
                message:
                    "The user is already asked for a secret in this conversation: wait for that answer"
                        .to_owned(),
                details: make_details(&[("label", &existing.request.label)]),
            });
        }

        r.wait_ms = r.wait_ms.clamp(MIN_WAIT_MS, MAX_WAIT_MS);
        let wait_ms = r.wait_ms;
        let now = host.monotonic_ms() as i64;
        let id = self.next_id;
        self.next_id += 1;
        let path = r.path.clone();
        self.pending.insert(
            key,
            Pending {
                id,
                request: r,
                deadline_ms: now.saturating_add(wait_ms),
            },
        );
        self.serial = self.serial.wrapping_add(1);
        let question = self.question_text(&path);
        self.events.push(SecretEvent::Changed);
        self.events.push(SecretEvent::Asked { path, question });
        Ok(id)
    }

    /// Whether `path` has a pending secret request.
    pub fn pending(&self, path: &str) -> bool {
        !path.is_empty() && self.pending.contains_key(&to_lower(path))
    }

    /// Pending request id for `path`, if any.
    pub fn pending_id(&self, path: &str) -> Option<u64> {
        if path.is_empty() {
            return None;
        }
        self.pending.get(&to_lower(path)).map(|p| p.id)
    }

    /// Card details for the pending secret request of `path`.
    pub fn card(&self, path: &str) -> Option<SecretCard> {
        if path.is_empty() {
            return None;
        }
        let p = self.pending.get(&to_lower(path))?;
        let r = &p.request;
        let agent = if r.agent.is_empty() {
            tr!("brulion::shell::ChatSecrets", "An AI agent")
        } else {
            r.agent.clone()
        };
        let host = if r.url.is_empty() {
            String::new()
        } else {
            Url::parse(&r.url, ParsingMode::Tolerant).host()
        };
        Some(SecretCard {
            agent,
            label: r.label.clone(),
            reason: r.reason.clone(),
            placeholder: r.placeholder.clone(),
            url: r.url.clone(),
            host,
            inline: r.inline_value,
        })
    }

    /// One-line question text for a pending secret request (used in notifications & remote live view).
    pub fn question_text(&self, path: &str) -> String {
        if path.is_empty() {
            return String::new();
        }
        let Some(p) = self.pending.get(&to_lower(path)) else {
            return String::new();
        };
        let agent = if p.request.agent.is_empty() {
            tr!("brulion::shell::ChatSecrets", "An AI agent")
        } else {
            p.request.agent.clone()
        };
        tr!(
            "brulion::shell::ChatSecrets",
            "%1 asks for a secret: %2",
            agent,
            p.request.label
        )
    }

    /// Hands the user's `value` to the agent waiting on `path`. Returns true on success.
    pub fn send(&mut self, path: &str, value: &str, now_ms: i64) -> bool {
        if path.is_empty() || value.is_empty() {
            return false;
        }
        let key = to_lower(path);
        let Some(inline_value) = self.pending.get(&key).map(|p| p.request.inline_value) else {
            return false;
        };
        let owner = match self.handed.get(&key) {
            Some(owner) => owner.clone(),
            None => self.new_owner(&key),
        };
        let mut result = Object::new();
        result.insert("expiresInMs", Value::Integer(MAX_LIFETIME_MS));

        if inline_value {
            self.drop.hold(&owner, value, MAX_LIFETIME_MS, now_ms);
            result.insert("delivery", "value");
            result.insert("value", value);
            result.insert(
                "note",
                "The user's secret itself: use it only where it is needed, never repeat it in the chat, a note or a file.",
            );
        } else {
            match self.drop.write(&owner, value, MAX_LIFETIME_MS, now_ms) {
                Ok(file) => {
                    result.insert("delivery", "file");
                    result.insert("file", file.as_str());
                    let note = format!(
                        "The secret is in that file, which only this user can read. Read it only inside the command \
                         that uses it — --token \"$(cat '{file}')\", -H \"Authorization: Bearer $(cat '{file}')\" — and never \
                         print it, echo it or write it into a note, a file or the chat. The file is deleted when this \
                         turn ends, or in 15 minutes."
                    );
                    result.insert("note", note);
                }
                Err(error) => {
                    self.events.push(SecretEvent::Message {
                        text: tr!(
                            "brulion::shell::ChatSecrets",
                            "The secret could not be handed over: %1",
                            error
                        ),
                        kind: "error".to_owned(),
                    });
                    self.finish(
                        &key,
                        FAILED,
                        &format!("The app could not hand the secret over: {error}"),
                        Object::new(),
                    );
                    return false;
                }
            }
        }

        self.handed.insert(key.clone(), owner);
        if let Some(p) = self.pending.remove(&key) {
            self.serial = self.serial.wrapping_add(1);
            self.events.push(SecretEvent::Changed);
            self.events.push(SecretEvent::Resolved {
                id: p.id,
                reply: SecretReply::Ok(result),
            });
        }
        true
    }

    /// Cancels a pending secret request (user clicked Cancel).
    pub fn cancel(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        self.finish(
            &to_lower(path),
            REFUSED,
            "The user did not give it (they cancelled): go on without it, or ask them in words what to do",
            make_details(&[("reason", "cancelled")]),
        );
    }

    /// Drops a pending request whose calling client disconnected without waiting.
    pub fn drop_client(&mut self, request_id: u64) {
        let key = self
            .pending
            .iter()
            .find(|(_, p)| p.id == request_id)
            .map(|(k, _)| k.clone());
        if let Some(k) = key {
            self.pending.remove(&k);
            self.serial = self.serial.wrapping_add(1);
            self.events.push(SecretEvent::Changed);
        }
    }

    /// Called when a conversation's turn finishes or is stopped (or the conversation is deleted).
    pub fn turn_ended(&mut self, path: &str, stopped: bool) {
        if path.is_empty() {
            return;
        }
        let key = to_lower(path);
        if self.pending.contains_key(&key) {
            let (msg, reason) = if stopped {
                (
                    "The user stopped the turn: the secret was not given",
                    "stopped",
                )
            } else {
                (
                    "The conversation's turn ended: the secret was not given",
                    "ended",
                )
            };
            self.finish(&key, REFUSED, msg, make_details(&[("reason", reason)]));
        }
        if let Some(owner) = self.handed.remove(&key) {
            let _ = self.drop.discard(&owner);
        }
    }

    /// Cancels all pending requests and discards all active secret files (notebook closed).
    pub fn reset(&mut self) {
        let keys: Vec<String> = self.pending.keys().cloned().collect();
        for key in keys {
            self.finish(
                &key,
                REFUSED,
                "The notebook was closed",
                make_details(&[("reason", "closed")]),
            );
        }
        self.drop.discard_all();
        self.handed.clear();
    }

    /// Follows a conversation rename so pending cards and handed-over files stay attached.
    pub fn on_renamed(&mut self, from: &str, to: &str) {
        let key = to_lower(from);
        if let Some(mut p) = self.pending.remove(&key) {
            p.request.path = to.to_owned();
            self.pending.insert(to_lower(to), p);
            self.serial = self.serial.wrapping_add(1);
            self.events.push(SecretEvent::Changed);
        }
        if let Some(owner) = self.handed.remove(&key) {
            self.handed.insert(to_lower(to), owner);
        }
    }

    /// Drives timeouts on pending requests and expiry on handed-over secrets at monotonic `now_ms`.
    pub fn tick(&mut self, now_ms: i64) {
        let timed_out: Vec<String> = self
            .pending
            .iter()
            .filter(|(_, p)| now_ms >= p.deadline_ms)
            .map(|(k, _)| k.clone())
            .collect();
        for key in timed_out {
            self.finish(
                &key,
                TIMEOUT,
                "The user did not give it in time: ask again only if it is still needed",
                Object::new(),
            );
        }

        self.drop.tick(now_ms);
        for (owner, file) in self.drop.take_expired() {
            if !self.drop.holds(&owner) {
                self.handed.retain(|_, v| v != &owner);
            }
            self.events.push(SecretEvent::Expired { owner, path: file });
        }
    }

    /// Earliest monotonic timestamp (ms) when [`Self::tick`] needs to run next.
    pub fn next_timer_ms(&self) -> Option<i64> {
        let pending_min = self.pending.values().map(|p| p.deadline_ms).min();
        let drop_min = self.drop.next_deadline();
        match (pending_min, drop_min) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    /// Files currently held on disk for `path` (useful for tests and diagnostics).
    pub fn active_files(&self, path: &str) -> Vec<String> {
        self.handed
            .get(&to_lower(path))
            .map(|owner| self.drop.files(owner))
            .unwrap_or_default()
    }

    /// Whether any secret (file or inline value) is currently active for `path`.
    pub fn holds_secret(&self, path: &str) -> bool {
        self.handed
            .get(&to_lower(path))
            .is_some_and(|owner| self.drop.holds(owner))
    }

    /// A drop owner key no other conversation has had in this run (`key` plus a serial number
    /// after the last `#`, so two keys never meet).
    fn new_owner(&mut self, key: &str) -> String {
        let n = self.next_owner;
        self.next_owner += 1;
        format!("{key}#{n}")
    }

    fn finish(&mut self, key: &str, code: &str, message: &str, details: Object) {
        let Some(p) = self.pending.remove(key) else {
            return;
        };
        self.serial = self.serial.wrapping_add(1);
        self.events.push(SecretEvent::Changed);
        self.events.push(SecretEvent::Resolved {
            id: p.id,
            reply: SecretReply::Err {
                code: code.to_owned(),
                message: message.to_owned(),
                details,
            },
        });
    }
}
