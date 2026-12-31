//! `acp serve --nextcloud`: the notebook kept in sync with Nextcloud (docs/CLI.md "AI agents for
//! other devices", "Sync").
//!
//! [`NextcloudSyncRunner`] is [`HostSync`](brulion_cli_serve::hostsync::HostSync)'s
//! [`SyncRunner`]: each run is one `brulion-sync` pass ([`SyncEngine`] over a [`WebDavClient`])
//! on a thread of its own — R7: the engine and its event loop live on that thread, the server's
//! loop never waits for the network — and its [`SyncOutcomeReport`] goes back over a channel that
//! the server's loop drains ([`SyncHook::poll`](brulion_cli_serve::acp::host::SyncHook::poll)).
//! The HTTP transport is [`UreqTransport`]: `ureq` over rustls with ring (no OpenSSL), the
//! system's root certificates (webpki-roots when it has none), redirects followed only to the
//! same server (the Authorization header never leaves it).
//!
//! The app password goes into the Basic Authorization header and nowhere else: never into a URL,
//! a log line, the report or `info`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use brulion_cli_serve::hostsync::{SyncOutcomeReport, SyncRunner};
use brulion_qt::{IsoDateTime, IsoZone};
use brulion_sync::http::{
    HttpTransport, TransportRequest, TransportResponse, body_limit, is_same_server, timeout_text,
};
use brulion_sync::remote::{Callback, Post, Remote, SyncTime, Task};
use brulion_sync::request::NowMs;
use brulion_sync::syncengine::SyncEngine;
use brulion_sync::synctypes::{SyncReport, SyncRunOptions, SyncTrigger};
use brulion_sync::webdavclient::WebDavClient;
use brulion_vault::{LocalStore, StdFs, SystemClock, Vault, VaultClock, VaultEvent, VaultFs};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};

/// Redirects followed per request (to the same server only).
const MAX_REDIRECTS: usize = 5;

/// What one sync pass needs (no secret is ever printed: see [`std::fmt::Debug`]).
#[derive(Clone)]
pub(crate) struct NextcloudPass {
    /// The notebook's folder.
    pub vault_root: String,
    /// The WebDAV folder (`HostSync::dav_url`).
    pub dav_url: String,
    pub user: String,
    pub password: String,
    /// Device name in conflict copies.
    pub device: String,
    /// The sync bookkeeping's file (`""`: kept in memory only, every run is a first sync).
    pub store_path: String,
}

impl std::fmt::Debug for NextcloudPass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NextcloudPass")
            .field("vault_root", &self.vault_root)
            .field("dav_url", &self.dav_url)
            .field("user", &self.user)
            .field("device", &self.device)
            .field("store_path", &self.store_path)
            .finish_non_exhaustive()
    }
}

/// [`SyncRunner`] running each pass on a thread of its own; reports go to `results`.
pub(crate) struct NextcloudSyncRunner {
    pass: Arc<NextcloudPass>,
    results: Sender<SyncOutcomeReport>,
    cancel: Arc<AtomicBool>,
    runs: u64,
}

impl NextcloudSyncRunner {
    pub(crate) fn new(pass: NextcloudPass, results: Sender<SyncOutcomeReport>) -> Self {
        Self {
            pass: Arc::new(pass),
            results,
            cancel: Arc::new(AtomicBool::new(false)),
            runs: 0,
        }
    }
}

impl SyncRunner for NextcloudSyncRunner {
    fn start_sync(&mut self) {
        self.cancel = Arc::new(AtomicBool::new(false));
        let trigger = if self.runs == 0 {
            SyncTrigger::Start
        } else {
            SyncTrigger::Timer
        };
        self.runs += 1;
        let (pass, cancel, results) = (
            Arc::clone(&self.pass),
            Arc::clone(&self.cancel),
            self.results.clone(),
        );
        let spawned = thread::Builder::new()
            .name("nextcloud-sync".to_owned())
            .spawn(move || {
                let report = catch_unwind(AssertUnwindSafe(|| {
                    run_nextcloud_pass(&pass, trigger, &cancel)
                }))
                .unwrap_or_else(|_| failed("internal", "The sync run stopped unexpectedly"));
                let _ = results.send(report);
            });
        if let Err(err) = spawned {
            let _ = self.results.send(failed(
                "internal",
                &format!("Cannot start the sync run: {err}"),
            ));
        }
    }

    fn cancel(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

fn failed(code: &str, message: &str) -> SyncOutcomeReport {
    SyncOutcomeReport {
        failed: true,
        failure_code: code.to_owned(),
        failure_message: message.to_owned(),
        ..SyncOutcomeReport::default()
    }
}

/// The engine's single-threaded event loop (the pass's thread runs it until the report).
#[derive(Default)]
struct PassLoop {
    queue: RefCell<VecDeque<Task>>,
}

impl PassLoop {
    fn post(self: &Rc<Self>) -> Post {
        let me = Rc::clone(self);
        Rc::new(move |task| me.queue.borrow_mut().push_back(task))
    }

    /// Runs posted tasks until `done`; false when the queue ran dry first.
    fn run_until(&self, mut done: impl FnMut() -> bool) -> bool {
        loop {
            if done() {
                return true;
            }
            let next = self.queue.borrow_mut().pop_front();
            match next {
                Some(task) => task(),
                None => return done(),
            }
        }
    }
}

fn sync_time_now() -> SyncTime {
    let ts = Timestamp::now();
    let local = TimeZone::system().to_datetime(ts);
    SyncTime {
        local: IsoDateTime {
            year: i32::from(local.year()),
            month: u8::try_from(local.month()).unwrap_or(1),
            day: u8::try_from(local.day()).unwrap_or(1),
            hour: u8::try_from(local.hour()).unwrap_or(0),
            minute: u8::try_from(local.minute()).unwrap_or(0),
            second: u8::try_from(local.second()).unwrap_or(0),
            msec: u16::try_from(local.millisecond()).unwrap_or(0),
            zone: IsoZone::Local,
        },
        ms: ts.as_millisecond(),
    }
}

/// One full two-way pass of `brulion-sync` (three-way merges, conflict copies, the mass-deletion
/// guard: deletions it holds back are never confirmed here) over the real network.
pub(crate) fn run_nextcloud_pass(
    pass: &NextcloudPass,
    trigger: SyncTrigger,
    cancel: &AtomicBool,
) -> SyncOutcomeReport {
    let transport: Rc<dyn HttpTransport> = Rc::new(UreqTransport::new());
    run_pass_over(pass, trigger, cancel, transport)
}

fn run_pass_over(
    pass: &NextcloudPass,
    trigger: SyncTrigger,
    cancel: &AtomicBool,
    transport: Rc<dyn HttpTransport>,
) -> SyncOutcomeReport {
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&pass.vault_root, "", Arc::clone(&fs), clock);
    if let Err(err) = vault.open() {
        return failed("vault", &format!("Cannot open the notebook: {err}"));
    }
    let vault = Rc::new(RefCell::new(vault));
    let store = Rc::new(RefCell::new(LocalStore::new(
        Arc::clone(&fs),
        &pass.store_path,
    )));

    let lp = Rc::new(PassLoop::default());
    let started = Instant::now();
    let monotonic: NowMs =
        Rc::new(move || i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX));
    let dav = Rc::new(WebDavClient::new(
        &pass.dav_url,
        &pass.user,
        &pass.password,
        Some(transport),
        lp.post(),
        Rc::clone(&monotonic),
    ));
    let remote: Rc<dyn Remote> = Rc::<WebDavClient>::clone(&dav);
    let engine = SyncEngine::new(
        &vault,
        &remote,
        &store,
        &pass.device,
        lp.post(),
        Rc::new(sync_time_now),
        monotonic,
    );
    dav.on_exchange(engine.exchange_sink());

    let slot: Rc<RefCell<Option<SyncReport>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    engine.sync(
        SyncRunOptions {
            trigger,
            ..SyncRunOptions::default()
        },
        Some(Box::new(move |report| {
            *sink.borrow_mut() = Some(report.clone());
        })),
    );
    let mut cancelled = false;
    lp.run_until(|| {
        if !cancelled && cancel.load(Ordering::Acquire) {
            cancelled = true;
            engine.cancel();
        }
        slot.borrow().is_some()
    });
    for event in vault.borrow_mut().take_events() {
        if let VaultEvent::Changed { changes, .. } = event {
            engine.on_vault_changed(&changes);
        }
    }
    store.borrow_mut().flush();

    match slot.borrow_mut().take() {
        Some(report) => SyncOutcomeReport::from(&report),
        None => failed("internal", "The sync run ended without a report"),
    }
}

// ---- The HTTP(S) transport ----------------------------------------------------------------------

/// [`HttpTransport`] over `ureq` (blocking: the pass's thread waits for each answer; `done` runs
/// inside `send`, which the WebDAV client tolerates).
pub(crate) struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub(crate) fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(root_certs())
            .unversioned_rustls_crypto_provider(Arc::new(ring_provider()))
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(0)
            .allow_non_standard_methods(true)
            .user_agent(format!("Brulion/{} brulion-cli", env!("CARGO_PKG_VERSION")))
            .build();
        Self {
            agent: config.new_agent(),
        }
    }

    /// One request and its answer (redirects to the same server followed), blocking.
    pub(crate) fn execute(&self, request: &TransportRequest) -> TransportResponse {
        let method = request.method.as_str();
        let mut url = request.url.clone();
        for hop in 0..=MAX_REDIRECTS {
            let mut response = match self.send_once(request, &url) {
                Ok(r) => r,
                Err(ureq::Error::Timeout(_)) => {
                    return TransportResponse {
                        timed_out: true,
                        network_error: timeout_text(method, &request.url, request.timeout_ms),
                        ..TransportResponse::default()
                    };
                }
                Err(err) => {
                    return TransportResponse {
                        network_error: err.to_string(),
                        ..TransportResponse::default()
                    };
                }
            };
            let status = i32::from(response.status().as_u16());
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && hop < MAX_REDIRECTS
                && let Some(next) = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|location| resolve_location(&url, location))
                && is_same_server(&url, &next)
            {
                url = next;
                continue;
            }

            let protocol = match response.version() {
                ureq::http::Version::HTTP_2 => "h2",
                ureq::http::Version::HTTP_11 => "http/1.1",
                ureq::http::Version::HTTP_10 => "http/1.0",
                _ => "",
            }
            .to_owned();
            let mut headers = std::collections::HashMap::new();
            for (name, value) in response.headers() {
                if let Ok(value) = value.to_str() {
                    headers
                        .entry(name.as_str().to_ascii_lowercase())
                        .and_modify(|v: &mut String| {
                            v.push_str(", ");
                            v.push_str(value);
                        })
                        .or_insert_with(|| value.to_owned());
                }
            }
            let limit = u64::try_from(body_limit(request.max_body_bytes)).unwrap_or(u64::MAX);
            let body = if method.eq_ignore_ascii_case("HEAD") {
                Vec::new()
            } else {
                match response.body_mut().with_config().limit(limit).read_to_vec() {
                    Ok(body) => body,
                    Err(ureq::Error::BodyExceedsLimit(_)) => {
                        return TransportResponse::oversized(
                            method,
                            &request.url,
                            request.max_body_bytes,
                        );
                    }
                    Err(ureq::Error::Timeout(_)) => {
                        return TransportResponse {
                            timed_out: true,
                            network_error: timeout_text(method, &request.url, request.timeout_ms),
                            ..TransportResponse::default()
                        };
                    }
                    Err(err) => {
                        return TransportResponse {
                            network_error: err.to_string(),
                            ..TransportResponse::default()
                        };
                    }
                }
            };
            return TransportResponse {
                status,
                headers,
                body,
                protocol,
                ..TransportResponse::default()
            };
        }
        TransportResponse {
            network_error: format!("Too many redirects ({MAX_REDIRECTS})"),
            ..TransportResponse::default()
        }
    }

    fn send_once(
        &self,
        request: &TransportRequest,
        url: &str,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        let mut builder = ureq::http::Request::builder()
            .method(request.method.as_str())
            .uri(url);
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        let wants_body = !request.body.is_empty()
            || ["PUT", "POST", "PATCH"]
                .iter()
                .any(|m| request.method.eq_ignore_ascii_case(m));
        let timeout = u64::try_from(request.timeout_ms)
            .ok()
            .filter(|ms| *ms > 0)
            .map(Duration::from_millis);
        let idle = request.timeout_while_idle;
        if wants_body {
            let built = builder
                .body(request.body.clone())
                .map_err(ureq::Error::from)?;
            self.run(built, timeout, idle)
        } else {
            let built = builder.body(()).map_err(ureq::Error::from)?;
            self.run(built, timeout, idle)
        }
    }

    fn run<S: ureq::AsSendBody>(
        &self,
        request: ureq::http::Request<S>,
        timeout: Option<Duration>,
        idle: bool,
    ) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        use ureq::RequestExt;
        let config = request.with_agent(&self.agent).configure();
        let config = if idle {
            // The limit counts the time without data: each phase gets it whole.
            config
                .timeout_connect(timeout)
                .timeout_send_request(timeout)
                .timeout_send_body(timeout)
                .timeout_recv_response(timeout)
                .timeout_recv_body(timeout)
        } else {
            config.timeout_global(timeout)
        };
        config.run()
    }
}

impl HttpTransport for UreqTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        if request.abort.as_ref().is_some_and(|a| a.aborted()) {
            done(TransportResponse {
                network_error: "Stopped".to_owned(),
                ..TransportResponse::default()
            });
            return;
        }
        done(self.execute(&request));
    }
}

/// rustls over ring: pure Rust and assembly with no CMake or OpenSSL to build (aws-lc-rs, rustls'
/// default, needs both), so `nix build .#brulion-cli` and every platform build as they are. ring
/// has no post-quantum key exchange, hence rustls' deprecation note; X25519 and the NIST curves
/// are what Nextcloud servers offer.
#[allow(deprecated)]
pub(crate) fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// A `Location` header against the URL it answered: absolute, or a path on the same origin.
fn resolve_location(current: &str, location: &str) -> Option<String> {
    let location = location.trim();
    let lower = location.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(location.to_owned());
    }
    if location.starts_with('/') && !location.starts_with("//") {
        let scheme_end = current.find("://")? + 3;
        let origin_end = current[scheme_end..]
            .find('/')
            .map_or(current.len(), |i| scheme_end + i);
        return Some(format!("{}{location}", &current[..origin_end]));
    }
    None
}

/// The system's root certificates (`SSL_CERT_FILE`/`SSL_CERT_DIR` honoured), webpki-roots' when
/// the system has none. Loaded once.
pub(crate) fn root_certs() -> RootCerts {
    static ROOTS: OnceLock<RootCerts> = OnceLock::new();
    ROOTS
        .get_or_init(|| {
            let native = rustls_native_certs::load_native_certs();
            let certs: Vec<Certificate<'static>> = native
                .certs
                .iter()
                .map(|der| Certificate::from_der(der.as_ref()).to_owned())
                .collect();
            if certs.is_empty() {
                RootCerts::WebPki
            } else {
                RootCerts::Specific(Arc::new(certs))
            }
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_resolve_against_the_answering_url() {
        let at = "https://chmura.example.pl:8443/remote.php/dav/files/jan/Notatki/a.md";
        assert_eq!(
            resolve_location(at, "/remote.php/dav/files/jan/Notatki/b.md").as_deref(),
            Some("https://chmura.example.pl:8443/remote.php/dav/files/jan/Notatki/b.md")
        );
        assert_eq!(
            resolve_location(at, "HTTPS://inna.example.pl/x").as_deref(),
            Some("HTTPS://inna.example.pl/x")
        );
        assert_eq!(resolve_location(at, "//evil.example/x"), None);
        assert_eq!(resolve_location(at, "relative/zażółć"), None);
        assert_eq!(
            resolve_location("http://127.0.0.1:8081", "/remote.php").as_deref(),
            Some("http://127.0.0.1:8081/remote.php")
        );
    }

    #[test]
    fn the_pass_never_prints_the_password() {
        let pass = NextcloudPass {
            vault_root: "/srv/Notatki zażółć".to_owned(),
            dav_url: "https://chmura.example.pl/remote.php/dav/files/jan/Notatki".to_owned(),
            user: "jan".to_owned(),
            password: "tajne-hasło-123".to_owned(),
            device: "serwer".to_owned(),
            store_path: String::new(),
        };
        let shown = format!("{pass:?}");
        assert!(!shown.contains("tajne"), "{shown}");
        assert!(shown.contains("Notatki zażółć"), "{shown}");
    }

    #[test]
    fn a_missing_notebook_fails_the_run_with_a_code() {
        let pass = NextcloudPass {
            vault_root: "/nonexistent/brulion-zażółć/nowhere".to_owned(),
            dav_url: "http://127.0.0.1:9/remote.php/dav/files/jan/Notatki".to_owned(),
            user: "jan".to_owned(),
            password: "pw".to_owned(),
            device: "serwer".to_owned(),
            store_path: String::new(),
        };
        let report = run_nextcloud_pass(&pass, SyncTrigger::Start, &AtomicBool::new(false));
        assert!(report.failed, "{report:?}");
        assert!(!report.failure_code.is_empty(), "{report:?}");
        assert!(!report.failure_message.contains("pw\""), "{report:?}");
    }
}
