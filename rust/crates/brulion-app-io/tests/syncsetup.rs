//! Integration tests for Nextcloud & Syncthing setup and sync views
//! (`tst_appio_syncsetup.cpp` + `tst_appio_syncviews.cpp`).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use brulion_app_io::testing::{FakeSettings, FakeTransport, FakeWorkspace, ManualLoop};
use brulion_app_io::{
    IoLists, NextcloudSetup, NextcloudSetupEvent, SyncRunDetails, SyncRunEvent, SyncRunInfo,
    SyncthingSetup, WorkspaceHost, describe_connection_error, is_unencrypted_url, merge_stignore,
    nextcloud_security_url, same_nextcloud_account, stignore_state, validate_server_folder,
    validate_server_url, validate_user_name,
};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::davxml::{DavResource, write_multistatus};
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::request::NowMs;
use brulion_sync::synchistory::{SyncOutcome, SyncRunRecord};
use brulion_sync::syncthing::stignore_template;
use brulion_sync::synctypes::{
    SyncFileError, SyncPhase, SyncPhaseTime, SyncRequestTime, SyncStats, SyncTrigger,
};
use brulion_sync::url::{basic_auth, encode_path};

/// Minimal in-memory WebDAV responder for `NextcloudSetup` connection tests.
struct FakeWebDav {
    root_prefix: String,
    expected_auth: String,
    dirs: RefCell<HashSet<String>>,
    network_error: RefCell<Option<String>>,
}

impl FakeWebDav {
    fn new(user: &str, password: &str) -> Rc<Self> {
        Self::with_root(&format!("/remote.php/dav/files/{user}"), user, password)
    }

    fn with_root(root_prefix: &str, user: &str, password: &str) -> Rc<Self> {
        let mut dirs = HashSet::new();
        dirs.insert(String::new());
        Rc::new(Self {
            root_prefix: root_prefix.trim_end_matches('/').to_owned(),
            expected_auth: basic_auth(user, password),
            dirs: RefCell::new(dirs),
            network_error: RefCell::new(None),
        })
    }

    fn mkdir(&self, rel: &str) {
        let mut cur = String::new();
        for seg in rel.split('/').filter(|s| !s.is_empty()) {
            if !cur.is_empty() {
                cur.push('/');
            }
            cur.push_str(seg);
            self.dirs.borrow_mut().insert(cur.clone());
        }
    }

    fn is_dir(&self, rel: &str) -> bool {
        let norm = rel.trim_matches('/');
        self.dirs.borrow().contains(norm)
    }

    fn set_network_error(&self, err: Option<&str>) {
        *self.network_error.borrow_mut() = err.map(str::to_owned);
    }

    fn handle(&self, req: &TransportRequest) -> TransportResponse {
        if let Some(err) = self.network_error.borrow().clone() {
            return TransportResponse {
                network_error: err,
                ..TransportResponse::default()
            };
        }
        if req.header("authorization") != self.expected_auth {
            return TransportResponse::with_status(401, b"Unauthorized");
        }
        let u = Url::parse(&req.url, ParsingMode::Tolerant);
        let path = u.path_pretty();
        let trimmed = path.trim_end_matches('/');
        let rel = if trimmed == self.root_prefix {
            String::new()
        } else if let Some(rest) = trimmed.strip_prefix(&format!("{}/", self.root_prefix)) {
            rest.to_owned()
        } else {
            return TransportResponse::with_status(404, b"Not Found");
        };

        match req.method.as_str() {
            "PROPFIND" => {
                if !self.dirs.borrow().contains(&rel) {
                    return TransportResponse::with_status(404, b"Not Found");
                }
                let href = if rel.is_empty() {
                    format!("{}/", self.root_prefix)
                } else {
                    format!("{}/{}/", self.root_prefix, encode_path(&rel))
                };
                let body = write_multistatus(&[DavResource {
                    href,
                    is_collection: true,
                    etag: "etag-root".to_owned(),
                    ..DavResource::default()
                }]);
                TransportResponse::with_headers(
                    207,
                    &body,
                    &[("content-type", "application/xml; charset=utf-8")],
                )
            }
            "MKCOL" => {
                if self.dirs.borrow().contains(&rel) {
                    return TransportResponse::with_status(405, b"Method Not Allowed");
                }
                let parent = rel.rsplit_once('/').map_or("", |(p, _)| p);
                if !self.dirs.borrow().contains(parent) {
                    return TransportResponse::with_status(409, b"Conflict");
                }
                self.dirs.borrow_mut().insert(rel);
                TransportResponse::with_status(201, b"Created")
            }
            _ => TransportResponse::with_status(405, b"Method Not Allowed"),
        }
    }

    fn transport(self: &Rc<Self>) -> Rc<FakeTransport> {
        let srv = Rc::clone(self);
        FakeTransport::new(move |req| srv.handle(req))
    }
}

fn fixed_now() -> NowMs {
    Rc::new(|| 1_791_979_200_000)
}

fn fill_form(form: &mut NextcloudSetup, password: &str) {
    form.set_enabled(true);
    form.set_url("https://chmura.example.pl");
    form.set_user("jan");
    form.set_password(password);
    form.set_folder("Notatki");
}

fn pump_all(loop_handle: &ManualLoop, transport: &FakeTransport, form: &mut NextcloudSetup) {
    for _ in 0..32 {
        let a = transport.run_pending();
        let b = loop_handle.run_all();
        form.poll();
        if a == 0 && b == 0 {
            break;
        }
    }
}

// ---- Validation --------------------------------------------------------------------------------

#[test]
fn server_url_validation_and_unencrypted() {
    let cases = [
        ("https://chmura.example.pl", true, false),
        ("chmura.example.pl", true, false),
        ("https://example.pl/nextcloud/", true, false),
        (
            "https://chmura.example.pl/index.php/apps/files/",
            true,
            false,
        ),
        ("https://chmura.zażółć.pl", true, false),
        ("https://chmura.example.pl:8443", true, false),
        ("http://chmura.example.pl", true, true),
        ("http://192.168.1.20", true, false),
        ("http://localhost:8080", true, false),
        ("http://nas.local", true, false),
        ("  ", false, false),
        ("https://chmura example.pl", false, false),
        ("ftp://chmura.example.pl", false, false),
        ("https://", false, false),
    ];
    for (url, ok, unencrypted) in cases {
        assert_eq!(
            validate_server_url(url).is_empty(),
            ok,
            "validate_server_url({url:?})"
        );
        assert_eq!(
            is_unencrypted_url(url),
            unencrypted,
            "is_unencrypted_url({url:?})"
        );
    }
}

#[test]
fn user_and_folder_validation() {
    assert!(validate_user_name("jan.kowalski@example.pl").is_empty());
    assert!(validate_user_name("Łucja").is_empty());
    assert!(!validate_user_name(" ").is_empty());
    assert!(!validate_user_name("jan/x").is_empty());
    assert!(validate_server_folder("Notatki").is_empty());
    assert!(validate_server_folder("Dokumenty/Notatki źródłowe").is_empty());
    assert!(!validate_server_folder("").is_empty());
    assert!(!validate_server_folder("/").is_empty());
    assert!(!validate_server_folder("a/../b").is_empty());
    assert!(!validate_server_folder("a:b").is_empty());
}

#[test]
fn security_url_derivation() {
    assert_eq!(
        nextcloud_security_url("chmura.example.pl/"),
        "https://chmura.example.pl/index.php/settings/user/security"
    );
    assert_eq!(
        nextcloud_security_url("https://example.pl/nextcloud/remote.php/dav/files/jan/X"),
        "https://example.pl/nextcloud/index.php/settings/user/security"
    );
    assert_eq!(nextcloud_security_url(""), "");
}

#[test]
fn describe_connection_errors() {
    let cases = [
        (WebDavErrorCode::Auth, "HTTP 401", false, "auth"),
        (WebDavErrorCode::Forbidden, "HTTP 403", false, "forbidden"),
        (
            WebDavErrorCode::Network,
            "PROPFIND x failed: SSL handshake failed: The certificate has expired",
            false,
            "tls",
        ),
        (
            WebDavErrorCode::Network,
            "PROPFIND x failed: Host chmura.example.pl not found",
            false,
            "dns",
        ),
        (
            WebDavErrorCode::Network,
            "PROPFIND x failed: Connection refused",
            false,
            "refused",
        ),
        (
            WebDavErrorCode::Network,
            "PROPFIND x failed: Network unreachable",
            false,
            "network",
        ),
        (
            WebDavErrorCode::Network,
            "PROPFIND x failed: Unknown error",
            true,
            "cors",
        ),
        (WebDavErrorCode::Timeout, "timed out", false, "timeout"),
        (
            WebDavErrorCode::Parse,
            "not a multistatus",
            false,
            "not-webdav",
        ),
        (
            WebDavErrorCode::InsufficientStorage,
            "HTTP 507",
            false,
            "insufficient-storage",
        ),
        (WebDavErrorCode::Server, "HTTP 503", false, "server"),
    ];
    for (code, message, browser, expected) in cases {
        let err = WebDavError {
            code,
            status: 0,
            message: message.to_owned(),
            url: String::new(),
        };
        let res = describe_connection_error(&err, browser, "chmura.example.pl");
        assert_eq!(res.code, expected);
        assert!(!res.ok);
        assert!(!res.title.is_empty());
        assert!(!res.message.is_empty());
        assert_eq!(res.details, message);
        if matches!(expected, "auth" | "tls" | "cors") {
            assert!(!res.hint.is_empty(), "expected hint for {expected}");
        }
        if matches!(expected, "tls" | "dns") {
            assert!(
                res.message.contains("chmura.example.pl"),
                "expected host in message for {expected}: {}",
                res.message
            );
        }
    }
}

// ---- Drafts and saving -------------------------------------------------------------------------

#[test]
fn drafts_and_save_nextcloud() {
    let mut settings = FakeSettings::default();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(None, loop_handle.post(), fixed_now());
    form.reload(Some(&settings));

    assert_eq!(form.folder(), "Notatki");
    assert!(!form.enabled());
    assert!(!form.dirty(Some(&settings)));
    assert!(!form.configured(Some(&settings)));
    let opts = form.interval_options();
    assert_eq!(opts.len(), 6);
    assert_eq!(form.interval(), 15);
    assert_eq!(form.interval_text(), opts[1].text);
    form.set_interval(0);
    assert_eq!(form.interval_text(), opts[5].text);
    form.set_interval(7);
    assert_eq!(form.interval(), 7);
    assert_eq!(form.interval_text(), "Every 7 minute(s)");
    form.set_interval(15);
    assert!(!form.dirty(Some(&settings)));
    assert!(form.url_error().is_empty());

    form.set_enabled(true);
    form.set_url("chmura.example.pl");
    assert!(form.dirty(Some(&settings)));
    assert!(!form.valid(Some(&settings)));
    assert!(!form.save(&mut settings));
    assert!(form.show_errors());
    assert!(!form.user_error().is_empty());
    assert!(!form.password_error(Some(&settings)).is_empty());
    assert!(form.url_error().is_empty());
    assert!(!settings.nextcloud_enabled);

    form.set_user(" Łucja ");
    form.set_password("abcde-fghij-klmno-pqrst-uvwxy");
    form.set_interval(60);
    form.set_device_name("Telefon Łucji");
    assert_eq!(
        form.dav_url(),
        "https://chmura.example.pl/remote.php/dav/files/%C5%81ucja/Notatki"
    );
    let _ = form.take_events();
    assert!(form.save(&mut settings));
    assert!(form.take_events().contains(&NextcloudSetupEvent::Saved));
    assert!(settings.nextcloud_enabled);
    assert_eq!(settings.nextcloud_server, "chmura.example.pl");
    assert_eq!(settings.nextcloud_user, "Łucja");
    assert_eq!(settings.nextcloud_folder, "Notatki");
    assert_eq!(settings.nextcloud_interval_minutes, 60);
    assert_eq!(settings.nextcloud_password, "abcde-fghij-klmno-pqrst-uvwxy");
    assert_eq!(settings.nextcloud_device_name, "Telefon Łucji");
    assert!(form.password().is_empty());
    assert!(form.has_stored_password(Some(&settings)));
    assert!(form.configured(Some(&settings)));
    assert!(!form.dirty(Some(&settings)));
    assert!(form.valid(Some(&settings)));
    assert!(form.stored_password_applies(Some(&settings)));

    // Same account equivalence vs changed server/scheme/user.
    form.set_url("https://chmura.example.pl/");
    assert!(form.stored_password_applies(Some(&settings)));
    form.set_url("https://chmura.example.pl.evil.example");
    assert!(!form.stored_password_applies(Some(&settings)));
    assert!(!form.valid(Some(&settings)));
    assert!(!form.save(&mut settings));
    assert!(!form.password_error(Some(&settings)).is_empty());
    assert_eq!(settings.nextcloud_server, "chmura.example.pl");
    form.set_url("http://chmura.example.pl");
    assert!(!form.stored_password_applies(Some(&settings)));
    form.set_url("chmura.example.pl");
    form.set_user("Jan");
    assert!(!form.stored_password_applies(Some(&settings)));
    form.reload(Some(&settings));
    assert!(form.stored_password_applies(Some(&settings)));

    // Second form reads saved values.
    settings.nextcloud_folder = "Dokumenty/Brulion".to_owned();
    let mut again = NextcloudSetup::new(None, loop_handle.post(), fixed_now());
    again.reload(Some(&settings));
    assert_eq!(again.folder(), "Dokumenty/Brulion");
    assert_eq!(again.user(), "Łucja");
    assert!(again.password().is_empty());

    // Edits dropped on reload; switching off works with an incomplete form.
    again.set_url("https://inny.example.pl");
    again.reload(Some(&settings));
    assert_eq!(again.url(), "chmura.example.pl");
    again.set_enabled(false);
    again.set_user("");
    assert!(again.save(&mut settings));
    assert!(!settings.nextcloud_enabled);

    // Disconnecting forgets password and disables all notebooks, keeping server URL.
    again.disconnect_account(&mut settings);
    assert!(settings.nextcloud_password.is_empty());
    assert_eq!(settings.nextcloud_server, "chmura.example.pl");
    assert!(!again.configured(Some(&settings)));
    assert!(settings.disable_everywhere_calls.contains(&false));
}

#[test]
fn folder_of_another_notebook_refused() {
    let mut settings = FakeSettings {
        nextcloud_server: "https://chmura.example.pl".to_owned(),
        nextcloud_user: "jan".to_owned(),
        nextcloud_password: "hasło-źdźbło".to_owned(),
        ..FakeSettings::default()
    };
    settings
        .folder_users
        .insert("Notatki".to_owned(), "/vaults/Domowy 1".to_owned());

    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(None, loop_handle.post(), fixed_now());
    form.reload(Some(&settings));
    form.set_enabled(true);

    for taken in ["Notatki", "/notatki/", "Notatki/Praca"] {
        form.set_folder(taken);
        assert!(
            form.folder_error(Some(&settings)).contains("Domowy 1"),
            "expected conflict for {taken}"
        );
        assert!(!form.valid(Some(&settings)));
        assert!(!form.save(&mut settings));
        assert!(!settings.nextcloud_enabled);
    }

    // Switched off: any folder can be saved.
    form.set_enabled(false);
    assert!(form.folder_error(Some(&settings)).is_empty());
    assert!(form.save(&mut settings));

    // Another folder can sync.
    form.set_enabled(true);
    form.set_folder("Praca");
    assert!(form.folder_error(Some(&settings)).is_empty());
    assert!(form.save(&mut settings));
    assert!(settings.nextcloud_enabled);

    // Once the other notebook stops syncing, "Notatki" is free again.
    settings.folder_users.clear();
    form.set_folder("Notatki");
    assert!(form.folder_error(Some(&settings)).is_empty());
    assert!(form.save(&mut settings));
}

#[test]
fn password_that_cannot_be_stored_or_deleted() {
    let mut settings = FakeSettings {
        fail_password_write: true,
        ..FakeSettings::default()
    };
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(None, loop_handle.post(), fixed_now());
    form.reload(Some(&settings));
    fill_form(&mut form, "hasło-źdźbło");
    let _ = form.take_events();

    assert!(!form.save(&mut settings));
    let events = form.take_events();
    assert!(events.contains(&NextcloudSetupEvent::ErrorOccurred(
        "The app password could not be saved.".to_owned()
    )));
    assert!(!events.contains(&NextcloudSetupEvent::Saved));
    assert!(!settings.nextcloud_enabled);
    assert!(settings.nextcloud_server.is_empty());
    assert_eq!(form.password(), "hasło-źdźbło");
    assert!(form.dirty(Some(&settings)));

    form.disconnect_account(&mut settings);
    let events = form.take_events();
    assert!(events.contains(&NextcloudSetupEvent::ErrorOccurred(
        "The saved app password could not be deleted.".to_owned()
    )));

    // Once storage succeeds, save works with no error.
    settings.fail_password_write = false;
    fill_form(&mut form, "hasło-źdźbło");
    let _ = form.take_events();
    assert!(form.save(&mut settings));
    let events = form.take_events();
    assert!(events.contains(&NextcloudSetupEvent::Saved));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, NextcloudSetupEvent::ErrorOccurred(_)))
    );
    assert_eq!(settings.nextcloud_password, "hasło-źdźbło");
    assert!(settings.nextcloud_enabled);
}

#[test]
fn another_account_disables_other_notebooks() {
    let mut settings = FakeSettings {
        nextcloud_enabled: true,
        nextcloud_server: "https://chmura.example.pl".to_owned(),
        nextcloud_user: "jan".to_owned(),
        nextcloud_folder: "Notatki".to_owned(),
        nextcloud_password: "hasło-źdźbło".to_owned(),
        ..FakeSettings::default()
    };
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(None, loop_handle.post(), fixed_now());
    form.reload(Some(&settings));

    // Same account, different interval: other notebooks untouched.
    form.set_interval(60);
    assert!(form.save(&mut settings));
    assert!(settings.disable_everywhere_calls.is_empty());

    // Switching to another server disables other notebooks (`except_current = true`).
    form.set_url("https://praca.example.pl");
    form.set_password("inne-hasło");
    assert!(form.save(&mut settings));
    assert_eq!(settings.disable_everywhere_calls, vec![true]);
    assert!(settings.nextcloud_enabled);
}

#[test]
fn stored_password_not_sent_to_another_server() {
    let mut settings = FakeSettings {
        nextcloud_server: "https://chmura.example.pl".to_owned(),
        nextcloud_user: "jan".to_owned(),
        nextcloud_password: "hasło-źdźbło".to_owned(),
        ..FakeSettings::default()
    };
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    server.mkdir("Notatki");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    form.reload(Some(&settings));
    form.set_enabled(true);
    form.set_url("https://inna-chmura.example.pl");

    form.test_connection(Some(&settings));
    assert_eq!(form.test_result().map(|r| r.code.as_str()), Some("invalid"));
    form.create_folder(Some(&settings));
    pump_all(&loop_handle, &transport, &mut form);
    assert!(transport.sent().is_empty());

    // Saving the other server while switched off forgets the old account's password.
    form.set_enabled(false);
    assert!(form.save(&mut settings));
    assert!(settings.nextcloud_password.is_empty());
}

#[test]
fn unencrypted_warning_and_same_account() {
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(None, loop_handle.post(), fixed_now());
    form.set_url("http://chmura.example.pl");
    assert!(!form.url_warning().is_empty());
    form.set_url("https://chmura.example.pl");
    assert!(form.url_warning().is_empty());
    assert_eq!(
        form.security_url(),
        "https://chmura.example.pl/index.php/settings/user/security"
    );

    assert!(same_nextcloud_account(
        "chmura.example.pl",
        "jan",
        "https://CHMURA.EXAMPLE.PL:443/",
        "jan"
    ));
    assert!(!same_nextcloud_account(
        "https://chmura.example.pl",
        "jan",
        "http://chmura.example.pl",
        "jan"
    ));
}

// ---- Async WebDAV connection tests -------------------------------------------------------------

#[test]
fn webdav_connected() {
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    server.mkdir("Notatki");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    fill_form(&mut form, "hasło-źdźbło");
    form.test_connection(None);
    assert!(form.testing());
    pump_all(&loop_handle, &transport, &mut form);
    assert!(!form.testing());
    let res = form.test_result().expect("test result");
    assert!(res.ok, "details: {}", res.details);
    assert_eq!(res.code, "ok");
    assert!(res.message.contains("Notatki"));
}

#[test]
fn webdav_wrong_password() {
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    server.mkdir("Notatki");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    fill_form(&mut form, "złe hasło");
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    let res = form.test_result().expect("test result");
    assert!(!res.ok);
    assert_eq!(res.code, "auth");
    assert_eq!(
        res.security_url,
        "https://chmura.example.pl/index.php/settings/user/security"
    );
    assert!(res.hint.contains("Security"));
}

#[test]
fn webdav_missing_folder_created() {
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    fill_form(&mut form, "hasło-źdźbło");
    form.set_folder("Notatki/Brulion źródła");
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    let res = form.test_result().expect("no-folder result");
    assert_eq!(res.code, "no-folder");
    assert!(res.can_create_folder);

    form.create_folder(None);
    assert!(form.testing());
    pump_all(&loop_handle, &transport, &mut form);
    assert!(!form.testing());
    let created = form.test_result().expect("created result");
    assert_eq!(created.code, "created");
    assert!(created.ok);
    assert!(server.is_dir("Notatki/Brulion źródła"));

    // Subsequent test succeeds.
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    assert_eq!(form.test_result().map(|r| r.code.as_str()), Some("ok"));
}

#[test]
fn webdav_missing_account() {
    let server = FakeWebDav::with_root("/remote.php/dav/files/janek", "jan", "hasło-źdźbło");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    fill_form(&mut form, "hasło-źdźbło");
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    let res = form.test_result().expect("no-user result");
    assert_eq!(res.code, "no-user");
    assert!(res.message.contains("jan"));
    assert!(!res.can_create_folder);
}

#[test]
fn webdav_network_tls_and_browser_cors() {
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    server.set_network_error(Some(
        "SSL handshake failed: The issuer certificate of a locally looked up certificate could not be found",
    ));
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    fill_form(&mut form, "hasło-źdźbło");
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    assert_eq!(form.test_result().map(|r| r.code.as_str()), Some("tls"));

    form.set_browser(true);
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    let res = form.test_result().expect("cors result");
    assert_eq!(res.code, "cors");
    assert!(res.hint.contains("services.brulion-web"));
}

#[test]
fn browser_cors_hint_references_wasm_docs() {
    let retired_doc = concat!("docs/", "WEB", ".md");

    let err = WebDavError {
        code: WebDavErrorCode::Network,
        status: 0,
        message: "Błąd połączenia z chmurą żółć".to_owned(),
        url: String::new(),
    };
    let direct = describe_connection_error(&err, true, "https://chmura.zażółć.pl");
    assert!(!direct.ok);
    assert_eq!(direct.code, "cors");
    assert_eq!(direct.details, "Błąd połączenia z chmurą żółć");
    assert!(
        direct.hint.contains("docs/WASM.md"),
        "expected browser CORS hint to point to docs/WASM.md: {}",
        direct.hint
    );
    assert!(
        !direct.hint.contains(retired_doc),
        "browser CORS hint must not point to retired browser doc: {}",
        direct.hint
    );

    let server = FakeWebDav::new("Łucja", "hasło-źdźbło");
    server.set_network_error(Some("Połączenie odrzucone przez przeglądarkę"));
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    form.set_enabled(true);
    form.set_url("https://chmura.zażółć.pl");
    form.set_user("Łucja");
    form.set_password("hasło-źdźbło");
    form.set_folder("Notatki źródłowe");
    form.set_browser(true);
    form.test_connection(None);
    pump_all(&loop_handle, &transport, &mut form);
    let via_setup = form.test_result().expect("browser cors result");
    assert_eq!(via_setup.code, "cors");
    assert!(
        via_setup.hint.contains("docs/WASM.md"),
        "expected NextcloudSetup CORS hint to point to docs/WASM.md: {}",
        via_setup.hint
    );
    assert!(
        !via_setup.hint.contains(retired_doc),
        "NextcloudSetup CORS hint must not point to retired browser doc: {}",
        via_setup.hint
    );
}

#[test]
fn webdav_invalid_form_is_not_sent() {
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    form.set_url("https://chmura.example.pl");
    form.test_connection(None);
    assert_eq!(form.test_result().map(|r| r.code.as_str()), Some("invalid"));
    assert!(transport.sent().is_empty());
    assert!(!form.testing());
}

#[test]
fn webdav_stale_test_ignored() {
    let server = FakeWebDav::new("jan", "hasło-źdźbło");
    server.mkdir("Notatki");
    let transport = server.transport();
    let loop_handle = ManualLoop::new();
    let mut form = NextcloudSetup::new(
        Some(Rc::clone(&transport) as Rc<dyn HttpTransport>),
        loop_handle.post(),
        fixed_now(),
    );
    fill_form(&mut form, "hasło-źdźbło");
    form.test_connection(None);
    assert!(form.testing());
    // User edits/clears before the in-flight response arrives.
    form.clear_test_result();
    pump_all(&loop_handle, &transport, &mut form);
    assert!(!form.testing());
    assert!(form.test_result().is_none());
}

// ---- Syncthing ---------------------------------------------------------------------------------

#[test]
fn stignore_helpers() {
    let recommended = stignore_template();
    assert_eq!(stignore_state("", false, &recommended), "missing");
    assert_eq!(stignore_state(&recommended, true, &recommended), "current");
    assert_eq!(merge_stignore("", &recommended), recommended);
    assert_eq!(merge_stignore(&recommended, &recommended), recommended);

    let own = "// moje reguły\n!/ważne\n/Prywatne zdjęcia\n(?d).DS_Store\n";
    assert_eq!(stignore_state(own, true, &recommended), "outdated");
    let merged = merge_stignore(own, &recommended);
    assert!(merged.starts_with(own.trim()));
    assert!(merged.contains("/.trash\n"));
    assert_eq!(merged.matches("(?d).DS_Store").count(), 1);
    assert_eq!(stignore_state(&merged, true, &recommended), "current");

    let crlf = "/Prywatne\r\n";
    let merged_crlf = merge_stignore(crlf, &recommended);
    assert!(merged_crlf.contains("/.trash\r\n"));
    // No bare '\n' without preceding '\r'.
    let has_bare_lf = merged_crlf
        .as_bytes()
        .windows(2)
        .any(|w| w[0] != b'\r' && w[1] == b'\n');
    assert!(!has_bare_lf, "bare LF found in CRLF merge: {merged_crlf:?}");
}

#[test]
fn syncthing_setup_flow() {
    let mut ws = FakeWorkspace::new("Notatnik Syncthing");
    ws.vault_root = "/vaults/Notatnik Syncthing".to_owned();
    let mut settings = FakeSettings::default();
    let mut st = SyncthingSetup::new();
    st.reload(Some(&settings));
    st.refresh_stignore(Some(&ws));

    assert_eq!(st.stignore_state(), "missing");
    assert_eq!(SyncthingSetup::default_url(), "http://127.0.0.1:8384");
    assert!(SyncthingSetup::stignore_path(Some(&ws)).ends_with(".stignore"));
    assert!(st.write_stignore(&mut ws));
    assert_eq!(st.stignore_state(), "current");
    assert_eq!(
        ws.read_text(".stignore").as_deref(),
        Some(stignore_template().as_str())
    );

    // User's own file: rules kept, missing ones appended.
    ws.put_text(".stignore", "/Prywatne\n");
    st.refresh_stignore(Some(&ws));
    assert_eq!(st.stignore_state(), "outdated");
    assert!(st.write_stignore(&mut ws));
    assert_eq!(st.stignore_state(), "current");
    assert!(
        ws.read_text(".stignore")
            .unwrap_or_default()
            .starts_with("/Prywatne\n")
    );

    // REST settings validation & save / clear.
    st.set_api_key("  klucz-źródłowy ");
    st.set_url("nie adres");
    assert!(!st.url_error().is_empty());
    assert!(!st.save(&mut settings));
    st.set_url("http://127.0.0.1:8385");
    assert!(st.dirty(Some(&settings)));
    assert!(st.save(&mut settings));
    assert_eq!(settings.syncthing_api_key, "klucz-źródłowy");
    assert_eq!(settings.syncthing_url, "http://127.0.0.1:8385");
    assert!(!st.dirty(Some(&settings)));

    // Clearing the key removes it.
    st.reload(Some(&settings));
    st.set_api_key("");
    assert!(st.save(&mut settings));
    assert!(settings.syncthing_api_key.is_empty());

    // Closed workspace.
    ws.open = false;
    st.refresh_stignore(Some(&ws));
    assert_eq!(st.stignore_state(), "unavailable");
    assert!(!st.write_stignore(&mut ws));
}

// ---- Sync views (`tst_appio_syncviews.cpp`) ----------------------------------------------------

#[test]
fn io_lists_count_where_and_column() {
    let rows = vec![
        BTreeMap::from([
            ("path".to_owned(), "Dziennik/2026-10-15.md".to_owned()),
            ("action".to_owned(), "delete-local".to_owned()),
        ]),
        BTreeMap::from([
            ("path".to_owned(), "Zakupy.md".to_owned()),
            ("action".to_owned(), "delete-remote".to_owned()),
        ]),
        BTreeMap::from([
            ("path".to_owned(), "Żółw.md".to_owned()),
            ("action".to_owned(), "delete-local".to_owned()),
        ]),
        BTreeMap::from([("action".to_owned(), "delete-remote".to_owned())]),
        BTreeMap::new(),
    ];
    assert_eq!(IoLists::count_where(&rows, "action", "delete-local"), 2);
    assert_eq!(IoLists::count_where(&rows, "action", "delete-remote"), 2);
    assert_eq!(IoLists::count_where(&rows, "action", "other"), 0);
    assert_eq!(IoLists::count_where(&[], "action", "delete-local"), 0);
    assert_eq!(
        IoLists::column(&rows, "path"),
        vec![
            "Dziennik/2026-10-15.md".to_owned(),
            "Zakupy.md".to_owned(),
            "Żółw.md".to_owned(),
            String::new(),
            String::new(),
        ]
    );
    assert!(IoLists::column(&[], "path").is_empty());
}

#[test]
fn io_lists_folder_items() {
    let folders = vec![
        "Projekty".to_owned(),
        "Projekty/Źródła".to_owned(),
        "Dom/Ogród".to_owned(),
        "Archiwum".to_owned(),
    ];
    let all = IoLists::folder_items("", &folders, 100);
    assert_eq!(all.len(), 4);
    assert_eq!(all[1].title, "Źródła");
    assert_eq!(all[1].subtitle, "Projekty");
    assert_eq!(all[1].icon, "folder");
    assert_eq!(all[1].path, "Projekty/Źródła");
    assert_eq!(all[0].title, "Projekty");
    assert_eq!(all[0].subtitle, "");

    let zrodla = IoLists::folder_items("zrodla", &folders, 100);
    assert!(!zrodla.is_empty());
    assert_eq!(zrodla[0].path, "Projekty/Źródła");
    assert_eq!(IoLists::folder_items("", &folders, 2).len(), 2);
    assert!(IoLists::folder_items("qqqqq", &folders, 100).is_empty());
    assert!(IoLists::folder_items("a", &[], 100).is_empty());
}

#[test]
fn sync_run_info_unknown_and_known() {
    let mut ws = FakeWorkspace::new("Sync History");
    let mut info = SyncRunInfo::new();
    assert!(info.details().is_none());

    info.set_number(42, Some(&ws));
    assert_eq!(info.take_events(), vec![SyncRunEvent::NumberChanged]);
    assert!(info.details().is_none());
    assert!(info.stats().is_none());
    assert!(info.counts().is_none());
    assert!(info.phases().is_empty());
    assert!(info.errors().is_empty());
    assert!(info.conflicts().is_empty());
    assert!(info.slowest().is_empty());

    // Populate a known run record and refresh.
    let record = SyncRunRecord {
        number: 42,
        trigger: SyncTrigger::Manual,
        duration_ms: 350,
        outcome: SyncOutcome::Ok,
        uploaded: 3,
        downloaded: 1,
        phases: vec![SyncPhaseTime {
            phase: SyncPhase::Transfer,
            start_ms: 100,
            duration_ms: 200,
            items: 4,
            bytes: 1024,
        }],
        stats: SyncStats {
            requests: 5,
            slowest: vec![SyncRequestTime {
                method: "PUT".to_owned(),
                path: "Notatka.md".to_owned(),
                status: 201,
                ms: 120,
                bytes: 512,
            }],
            ..SyncStats::default()
        },
        errors: vec![SyncFileError {
            path: "Plik.md".to_owned(),
            message: "locked".to_owned(),
            code: "locked".to_owned(),
            status: 423,
        }],
        conflict_paths: vec!["Konflikt.md".to_owned()],
        ..SyncRunRecord::default()
    };
    ws.sync_runs
        .insert(42, SyncRunDetails::from_record(&record));

    info.refresh(Some(&ws));
    assert_eq!(info.take_events(), vec![SyncRunEvent::DetailsChanged]);
    let details = info.details().expect("loaded run");
    assert!(details.is_ok());
    assert_eq!(details.trigger, "manual");
    assert_eq!(info.counts().map(|c| c.uploaded), Some(3));
    assert_eq!(info.stats().map(|s| s.requests), Some(5));
    assert_eq!(info.phases().len(), 1);
    assert_eq!(info.errors().len(), 1);
    assert_eq!(info.conflicts(), &["Konflikt.md".to_owned()]);
    assert_eq!(info.slowest().len(), 1);
    assert_eq!(info.slowest()[0].method, "PUT");

    info.set_number(0, Some(&ws));
    assert!(info.details().is_none());
}
