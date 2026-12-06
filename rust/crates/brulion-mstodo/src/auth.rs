//! `deviceauth.h`, `deviceauth.cpp`: the OAuth 2.0 device-code sign-in at the Microsoft identity
//! platform (v2 endpoint) for the To Do download: the user's own app registration (a public
//! client: no secret, "Allow public client flows" on), delegated permission Tasks.Read, no
//! refresh token.
//!
//! [`DeviceCodeLogin`] is a state machine the host drives (R7): it queues the requests it wants
//! sent ([`DeviceCodeLogin::pump`] sends them over the host's [`Http`]), asks for one timer at a
//! time ([`DeviceCodeLogin::take_timer`], answered by [`DeviceCodeLogin::timer_fired`]) and gives
//! what the C++ emits as signals as [`LoginEvent`]s ([`DeviceCodeLogin::take_events`]).

use std::sync::Arc;

use brulion_host::{Clock, Header, Http, HttpRequest, HttpResult};
use brulion_log::redact;
use brulion_qt::{left, percent_encoded, string_to_i32, to_percent_encoding};
use brulion_qtjson::{Value, parse};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::unicode::to_lower;

use crate::wire::{Timer, Wire};

/// The authority for personal Microsoft accounts (outlook.com, hotmail.com, live.com) — what an
/// app registered for "Personal Microsoft accounts only" needs.
pub const DEFAULT_AUTHORITY: &str = "consumers";
/// What the sign-in asks for: reading the user's To Do lists and tasks.
pub const SCOPE: &str = "Tasks.Read";
/// The OneNote import's (cloudimport module): reading the user's notebooks.
pub const NOTES_SCOPE: &str = "Notes.Read";
/// The Microsoft identity platform.
pub const LOGIN_HOST: &str = "login.microsoftonline.com";

/// `8-4-4-4-12` hexadecimal digits.
fn is_guid(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, &c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// The client id as sent: trimmed, braces removed, lower case.
pub fn normalized_client_id(client_id: &str) -> String {
    let mut id = client_id.trim();
    if id.starts_with('{') && id.ends_with('}') {
        id = id[1..id.len() - 1].trim();
    }
    to_lower(id)
}

/// Error text for an Application (client) ID ("" when usable): a GUID such as
/// "3f2504e0-4f89-41d3-9a0c-0305e82c3301" (braces and surrounding spaces are tolerated).
pub fn validate_client_id(client_id: &str) -> String {
    let id = normalized_client_id(client_id);
    if id.is_empty() {
        return tr!(
            "MsTodoMessages",
            "Enter the Application (client) ID of your app registration."
        );
    }
    if !is_guid(&id) {
        return tr!(
            "MsTodoMessages",
            "An Application (client) ID looks like 3f2504e0-4f89-41d3-9a0c-0305e82c3301 \
             (32 hexadecimal digits with dashes)."
        );
    }
    String::new()
}

/// The authority as sent: trimmed, lower case; [`DEFAULT_AUTHORITY`] when empty.
pub fn normalized_authority(authority: &str) -> String {
    let a = to_lower(authority.trim());
    if a.is_empty() {
        DEFAULT_AUTHORITY.to_owned()
    } else {
        a
    }
}

/// A tenant domain: `^(?=.{4,253}$)([a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$`.
fn is_domain(a: &str) -> bool {
    if !(4..=253).contains(&a.chars().count()) {
        return false;
    }
    let labels: Vec<&str> = a.split('.').collect();
    let Some((tld, names)) = labels.split_last() else {
        return false;
    };
    if names.is_empty()
        || !(2..=63).contains(&tld.len())
        || !tld.bytes().all(|c| c.is_ascii_lowercase())
    {
        return false;
    }
    names.iter().all(|label| {
        let b = label.as_bytes();
        let alnum = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
        (1..=63).contains(&b.len())
            && alnum(b[0])
            && alnum(b[b.len() - 1])
            && b.iter().all(|&c| alnum(c) || c == b'-')
    })
}

/// Error text for an authority ("" when usable): "consumers", "organizations", "common", a tenant
/// id (GUID) or a tenant domain ("contoso.onmicrosoft.com").
pub fn validate_authority(authority: &str) -> String {
    let a = normalized_authority(authority);
    if a == "consumers" || a == "organizations" || a == "common" || is_guid(&a) || is_domain(&a) {
        return String::new();
    }
    tr!(
        "MsTodoMessages",
        "Use consumers (personal Microsoft accounts), organizations (work or school \
         accounts), common (both), or your directory's tenant ID or domain."
    )
}

/// A failure explained for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthError {
    /// "invalid-client-id", "invalid-authority", "network", "server", "declined", "expired",
    /// "bad-code", "public-client-disabled", "unknown-client", "wrong-account-type", "consent",
    /// "cancelled".
    pub code: String,
    /// Translated; what happened and what to do.
    pub message: String,
}

fn error(code: &str, message: String) -> AuthError {
    AuthError {
        code: code.to_owned(),
        message,
    }
}

/// The first AADSTS number in `codes` or `description`, 0 when none.
fn aadsts_code(description: &str, codes: &[i32]) -> i32 {
    if let Some(&first) = codes.first() {
        return first;
    }
    let mut rest = description;
    while let Some(at) = rest.find("AADSTS") {
        let after = &rest[at + "AADSTS".len()..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            return string_to_i32(&after[..digits]).unwrap_or(0);
        }
        rest = after;
    }
    0
}

/// An error answer of the identity platform explained: `error` ("authorization_declined",
/// "invalid_client", …), `description` (its error_description, with "AADSTS7000218: …") and the
/// AADSTS numbers of `codes`. `scope`: what was asked for (the consent message names it).
pub fn describe_auth_error(
    error_name: &str,
    description: &str,
    codes: &[i32],
    scope: &str,
) -> AuthError {
    let aadsts = aadsts_code(description, codes);
    let tail = if aadsts != 0 {
        format!(" (AADSTS{aadsts})")
    } else {
        String::new()
    };
    if aadsts == 7000218 || aadsts == 7000215 {
        return error(
            "public-client-disabled",
            tr!(
                "MsTodoMessages",
                "The app registration does not allow this sign-in. In the Microsoft Entra admin \
                 center open the app → Authentication and turn on “Allow public client flows”."
            ) + &tail,
        );
    }
    if aadsts == 700016 || aadsts == 90002 {
        return error(
            "unknown-client",
            tr!(
                "MsTodoMessages",
                "Microsoft does not know this Application (client) ID here. Check the ID; an \
                 app registered for personal accounts needs the authority “consumers”."
            ) + &tail,
        );
    }
    if matches!(aadsts, 50059 | 9002331 | 50020 | 500200 | 700054) {
        return error(
            "wrong-account-type",
            tr!(
                "MsTodoMessages",
                "The app registration does not accept this kind of account. For a personal \
                 account set the authority to “consumers” and register the app for personal \
                 accounts; for a work account use “organizations” or your tenant."
            ) + &tail,
        );
    }
    if matches!(aadsts, 65001 | 90094 | 90008)
        || error_name == "consent_required"
        || error_name == "interaction_required"
    {
        let message = if scope == NOTES_SCOPE {
            tr!(
                "MsTodoMessages",
                "Permission to read your notebooks was not granted. Add the \
                 delegated permission Notes.Read to the app registration; at \
                 work an administrator may have to approve it."
            )
        } else {
            tr!(
                "MsTodoMessages",
                "Permission to read your tasks was not granted. Add the \
                 delegated permission Tasks.Read to the app registration; at \
                 work an administrator may have to approve it."
            )
        };
        return error("consent", message + &tail);
    }
    if error_name == "authorization_declined" || error_name == "access_denied" {
        return error(
            "declined",
            tr!(
                "MsTodoMessages",
                "The sign-in was declined. Nothing was imported."
            ),
        );
    }
    if error_name == "expired_token" || error_name == "code_expired" {
        return error(
            "expired",
            tr!(
                "MsTodoMessages",
                "The code expired before the sign-in finished. Sign in again."
            ),
        );
    }
    if error_name == "bad_verification_code" {
        return error(
            "bad-code",
            tr!(
                "MsTodoMessages",
                "Microsoft did not accept the sign-in code. Sign in again."
            ),
        );
    }
    // Something else: the first sentence of Microsoft's own explanation (never a token).
    let first_line = description.split('\n').next().unwrap_or_default();
    let mut detail = redact(left(first_line.trim(), 300));
    if detail.is_empty() {
        detail = error_name.to_owned();
    }
    error(
        "server",
        if detail.is_empty() {
            tr!("MsTodoMessages", "Microsoft refused the sign-in.")
        } else {
            tr!(
                "MsTodoMessages",
                "Microsoft refused the sign-in: %1",
                detail
            )
        },
    )
}

/// The address the user opens: Microsoft's own, else the well-known one.
fn verification_url(value: &str) -> String {
    let url = Url::new(value.trim());
    let host = to_lower(&url.host());
    let microsoft = host == "microsoft.com"
        || host.ends_with(".microsoft.com")
        || host == "live.com"
        || host.ends_with(".live.com")
        || host.ends_with(".microsoftonline.com");
    if url.is_valid() && url.scheme() == "https" && microsoft && !url.has_user_info() {
        return url.to_encoded();
    }
    "https://microsoft.com/devicelogin".to_owned()
}

/// Form encoding of the fields (application/x-www-form-urlencoded).
fn form(fields: &[(&str, &str)]) -> Vec<u8> {
    fields
        .iter()
        .map(|(key, value)| format!("{}={}", percent_encoded(key), percent_encoded(value)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

/// The numbers of an answer's `error_codes`.
fn error_codes(o: &Value) -> Vec<i32> {
    o.get("error_codes")
        .items()
        .iter()
        .map(Value::to_int)
        .collect()
}

/// The answer's body as an object (an empty one for anything else).
fn object_of(body: &[u8]) -> Value {
    match parse(body) {
        Ok(value) if value.is_object() => value,
        _ => Value::Object(brulion_qtjson::Object::new()),
    }
}

/// What a sign-in tells the host (the C++'s signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginEvent {
    /// Show `user_code` and `verification_uri` (https://microsoft.com/devicelogin): the user opens
    /// the address on any device and types the code there within `expires_in_seconds`.
    CodeReady {
        user_code: String,
        verification_uri: String,
        expires_in_seconds: i32,
    },
    /// The access token (about an hour); never stored by this type.
    SignedIn {
        access_token: String,
    },
    Failed {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Code,
    Poll,
}

/// One sign-in: asks for a device code, shows it ([`LoginEvent::CodeReady`]), polls the token
/// endpoint until the user has signed in at the verification address ([`LoginEvent::SignedIn`])
/// or the code expires, the user declines, or something fails ([`LoginEvent::Failed`]). Each run
/// ends in exactly one of those two — none after [`Self::cancel`].
pub struct DeviceCodeLogin {
    clock: Arc<dyn Clock>,
    wire: Wire,
    time_unit_ms: i64,
    timeout_ms: u32,
    scope: String,
    client_id: String,
    authority: String,
    device_code: String,
    /// When the code was issued (the clock's monotonic ms) and how long it lives.
    started_ms: u64,
    expires_ms: i64,
    interval: i32,
    network_errors: i32,
    active: bool,
    next_tag: u64,
    in_flight: Option<(u64, Step)>,
    requests: Vec<(u64, HttpRequest)>,
    /// The timer to give the host, and the ticket of the one that counts.
    timer: Option<Timer>,
    ticket: u64,
    /// The last ticket given: tickets are never used twice, so a timer of an earlier sign-in
    /// the host did not stop finds nothing.
    last_ticket: u64,
    events: Vec<LoginEvent>,
}

impl std::fmt::Debug for DeviceCodeLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceCodeLogin")
            .field("active", &self.active)
            .field("interval", &self.interval)
            .finish_non_exhaustive()
    }
}

impl DeviceCodeLogin {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            wire: Wire::default(),
            time_unit_ms: 1000,
            timeout_ms: 30_000,
            scope: SCOPE.to_owned(),
            client_id: String::new(),
            authority: String::new(),
            device_code: String::new(),
            started_ms: 0,
            expires_ms: 0,
            interval: 5,
            network_errors: 0,
            active: false,
            next_tag: 0,
            in_flight: None,
            requests: Vec::new(),
            timer: None,
            ticket: 0,
            last_ticket: 0,
            events: Vec::new(),
        }
    }

    /// Length of one "second" of the server's interval / expiry in ms (default 1000; tests).
    pub fn set_time_unit_ms(&mut self, ms: i64) {
        self.time_unit_ms = ms.max(1);
    }

    /// Request time limit in ms (default 30 s).
    pub fn set_timeout_ms(&mut self, ms: u32) {
        self.timeout_ms = ms;
    }

    /// The delegated permission asked for (default [`SCOPE`], "Tasks.Read"; OneNote:
    /// [`NOTES_SCOPE`]).
    pub fn set_scope(&mut self, scope: &str) {
        self.scope = scope.to_owned();
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Current polling interval in seconds (the server's, +5 for every slow_down).
    pub fn interval_seconds(&self) -> i32 {
        self.interval
    }

    /// Start a sign-in (cancels a running one). Invalid input fails at once (an event).
    pub fn start(&mut self, client_id: &str, authority: &str) {
        self.cancel();
        let problem = validate_client_id(client_id);
        if !problem.is_empty() {
            self.events.push(LoginEvent::Failed {
                code: "invalid-client-id".to_owned(),
                message: problem,
            });
            return;
        }
        let problem = validate_authority(authority);
        if !problem.is_empty() {
            self.events.push(LoginEvent::Failed {
                code: "invalid-authority".to_owned(),
                message: problem,
            });
            return;
        }
        self.client_id = normalized_client_id(client_id);
        self.authority = normalized_authority(authority);
        self.active = true;
        self.network_errors = 0;
        self.request_code();
    }

    /// Stop polling; no event follows.
    pub fn cancel(&mut self) {
        self.in_flight = None;
        self.requests.clear();
        self.timer = None;
        self.ticket = 0;
        self.active = false;
        self.device_code.clear();
    }

    /// What happened since the last call (the signals).
    pub fn take_events(&mut self) -> Vec<LoginEvent> {
        std::mem::take(&mut self.events)
    }

    /// The timer to start (once): when it has run, [`Self::timer_fired`] with its ticket.
    pub fn take_timer(&mut self) -> Option<Timer> {
        self.timer.take()
    }

    /// Takes the answers that came, then sends the requests queued over `http`. The host calls it
    /// after `start`, after every callback of `http` it ran and after a timer fired.
    pub fn pump(&mut self, http: &dyn Http) {
        for (tag, result) in self.wire.take() {
            self.handle_response(tag, result);
        }
        for (tag, request) in std::mem::take(&mut self.requests) {
            self.wire.send(http, tag, request);
        }
    }

    /// The requests queued (a host with another transport sends them itself and answers with
    /// [`Self::handle_response`] under the tag).
    pub fn take_requests(&mut self) -> Vec<(u64, HttpRequest)> {
        std::mem::take(&mut self.requests)
    }

    fn fail(&mut self, e: AuthError) {
        self.cancel();
        self.events.push(LoginEvent::Failed {
            code: e.code,
            message: e.message,
        });
    }

    fn endpoint(&self, path: &str) -> String {
        format!(
            "https://{LOGIN_HOST}/{}/oauth2/v2.0/{path}",
            to_percent_encoding(self.authority.as_bytes(), b".-", b"")
        )
    }

    fn send(&mut self, url: String, body: Vec<u8>, step: Step) {
        let mut request = HttpRequest::new("POST", url);
        request.headers = vec![
            Header::new("Content-Type", "application/x-www-form-urlencoded"),
            Header::new("Accept", "application/json"),
        ];
        request.body = body;
        request.timeout_ms = self.timeout_ms;
        self.next_tag += 1;
        self.in_flight = Some((self.next_tag, step));
        self.requests.push((self.next_tag, request));
    }

    fn request_code(&mut self) {
        let body = form(&[("client_id", &self.client_id), ("scope", &self.scope)]);
        self.send(self.endpoint("devicecode"), body, Step::Code);
    }

    fn schedule_poll(&mut self) {
        self.last_ticket += 1;
        self.ticket = self.last_ticket;
        self.timer = Some(Timer {
            ticket: self.ticket,
            after_ms: i64::from(self.interval) * self.time_unit_ms,
        });
    }

    /// The polling timer ran out: ask the token endpoint — or end it, when the code has expired.
    pub fn timer_fired(&mut self, ticket: u64) {
        if !self.active || ticket == 0 || ticket != self.ticket {
            return;
        }
        self.ticket = 0;
        let elapsed = self.clock.monotonic_ms().saturating_sub(self.started_ms);
        if i64::try_from(elapsed).unwrap_or(i64::MAX) >= self.expires_ms {
            self.fail(describe_auth_error(
                "expired_token",
                "",
                &[],
                &self.scope.clone(),
            ));
            return;
        }
        let body = form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", &self.client_id),
            ("device_code", &self.device_code),
        ]);
        self.send(self.endpoint("token"), body, Step::Poll);
    }

    /// The answer to the request queued under `tag` (the host's `http` gave it, or
    /// [`Self::pump`] took it from the inbox). An answer of a sign-in that was cancelled meanwhile
    /// is ignored.
    pub fn handle_response(&mut self, tag: u64, result: HttpResult) {
        if !self.active {
            return;
        }
        let Some((expected, step)) = self.in_flight else {
            return;
        };
        if expected != tag {
            return;
        }
        self.in_flight = None;
        match step {
            Step::Code => self.code_answer(result),
            Step::Poll => self.poll_answer(result),
        }
    }

    fn network_error(&self) -> AuthError {
        error(
            "network",
            tr!(
                "MsTodoMessages",
                "Microsoft's sign-in page cannot be reached. Check the internet connection."
            ),
        )
    }

    fn misunderstood(&self) -> AuthError {
        error(
            "server",
            tr!(
                "MsTodoMessages",
                "Microsoft sent an answer Brulion does not understand."
            ),
        )
    }

    fn code_answer(&mut self, result: HttpResult) {
        let Ok(response) = result else {
            let e = self.network_error();
            self.fail(e);
            return;
        };
        let o = object_of(&response.body);
        if response.status != 200 {
            let e = describe_auth_error(
                &o.get("error").to_qstring(),
                &o.get("error_description").to_qstring(),
                &error_codes(&o),
                &self.scope,
            );
            self.fail(e);
            return;
        }
        let user_code = o.get("user_code").to_qstring().trim().to_owned();
        self.device_code = o.get("device_code").to_qstring();
        if user_code.is_empty() || self.device_code.is_empty() {
            let e = self.misunderstood();
            self.fail(e);
            return;
        }
        let expires_in = o.get("expires_in").to_int_or(900).clamp(60, 3600);
        self.interval = o.get("interval").to_int_or(5).clamp(1, 60);
        self.expires_ms = i64::from(expires_in) * self.time_unit_ms;
        self.started_ms = self.clock.monotonic_ms();
        self.events.push(LoginEvent::CodeReady {
            user_code,
            verification_uri: verification_url(&o.get("verification_uri").to_qstring()),
            expires_in_seconds: expires_in,
        });
        self.schedule_poll();
    }

    fn poll_answer(&mut self, result: HttpResult) {
        let response = match result {
            Ok(response) if response.status != 0 && response.status < 500 => response,
            _ => {
                // A dropped connection while the user signs in on another device: try again a
                // few times.
                self.network_errors += 1;
                if self.network_errors > 3 {
                    let e = self.network_error();
                    self.fail(e);
                } else {
                    self.schedule_poll();
                }
                return;
            }
        };
        self.network_errors = 0;
        let o = object_of(&response.body);
        if response.status == 200 {
            let token = o.get("access_token").to_qstring();
            if token.is_empty() {
                let e = self.misunderstood();
                self.fail(e);
                return;
            }
            self.cancel();
            self.events.push(LoginEvent::SignedIn {
                access_token: token,
            });
            return;
        }
        let error_name = o.get("error").to_qstring();
        if error_name == "authorization_pending" {
            self.schedule_poll();
            return;
        }
        if error_name == "slow_down" {
            self.interval = (self.interval + 5).min(60);
            self.schedule_poll();
            return;
        }
        let e = describe_auth_error(
            &error_name,
            &o.get("error_description").to_qstring(),
            &error_codes(&o),
            &self.scope,
        );
        self.fail(e);
    }
}
