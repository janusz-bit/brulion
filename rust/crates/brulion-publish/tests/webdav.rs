//! Port of `tests/core/publish/tst_publish_webdav.cpp` (all 5 test functions): WebDAV publish
//! lifecycle (preview, first publish with `If-None-Match: *`, unchanged, incremental update +
//! deletion + empty folder pruning, external conflict + force replace, race 412 preserving foreign
//! content + partial manifest, unpublish preserving foreign files), servers without ETags on PUT,
//! auth refusals + offline/auth preview fallback, Nextcloud WebDAV + OCS Share API lifecycle
//! (create/keep/update password & expiry/recreate deleted link/turn share off/unpublish), and
//! Nextcloud refusals (password policy, missing account password, missing share password warning);
//! plus direct `OcsShareClient` unit tests.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_publish::{
    ItemKind, OcsError, OcsShareClient, PublishCredentials, PublishItem, PublishManifest,
    PublishReport, PublishTarget, Publisher, Share, TargetKind, error_text, share_path,
};
use brulion_sync::http::{HttpTransport, TransportResponse};
use jiff::civil::date;

use common::fakenextcloud::FakeNextcloud;
use common::fakeserver::{FakeOptions, FakeWebDavServer, status};
use common::{EventLoop, Notebook, fixed_clock, run_publisher, scope_of, write_blog};

fn make_notebook() -> Notebook {
    let mut nb = Notebook::new();
    write_blog(&mut nb);
    nb.write("Zażółć gęślą jaźń.md", "Pchnąć w tę łódź jeża.\n");
    nb
}

fn dav_target(server: &FakeWebDavServer) -> PublishTarget {
    PublishTarget {
        id: "t0000000000d1".to_owned(),
        name: "Mój serwer".to_owned(),
        kind: TargetKind::WebDav,
        url: server.url("www/strona"),
        username: server.options.username.clone(),
        site_url: "https://strona.example.pl/".to_owned(),
        scope: scope_of(&[
            (ItemKind::Folder, "Blog"),
            (ItemKind::Page, "Zażółć gęślą jaźń.md"),
        ]),
        ..PublishTarget::default()
    }
}

fn cloud_target(cloud: &FakeNextcloud) -> PublishTarget {
    PublishTarget {
        id: "t0000000000n1".to_owned(),
        name: "Chmura".to_owned(),
        kind: TargetKind::Nextcloud,
        server: cloud.server().to_owned(),
        username: cloud.dav.options.username.clone(),
        folder: "Publiczne/Przepisy babci".to_owned(),
        share: true,
        scope: scope_of(&[(ItemKind::Folder, "Blog")]),
        ..PublishTarget::default()
    }
}

fn publish_with(
    event_loop: &Rc<EventLoop>,
    transport: Rc<dyn HttpTransport>,
    nb: &Notebook,
    t: &PublishTarget,
    m: &PublishManifest,
    c: &PublishCredentials,
    force: bool,
) -> PublishReport {
    let publisher = Publisher::with_transport(
        None,
        Some(transport),
        event_loop.post(),
        fixed_clock(2026, 11, 20, 18, 30),
    );
    let site = nb.site(t);
    run_publisher(event_loop, |done| {
        publisher.publish(t, &site, m, c, force, done);
    })
}

#[test]
fn webdav() {
    let event_loop = EventLoop::new();
    let mut nb = make_notebook();
    let server = FakeWebDavServer::new(&event_loop);
    let t = dav_target(&server);
    let c = PublishCredentials::new("", &server.options.password, "");
    let empty = PublishManifest::default();

    // The dry run of a folder that does not exist yet: everything new, nothing written.
    {
        let publisher = Publisher::with_transport(
            None,
            Some(server.as_transport()),
            event_loop.post(),
            fixed_clock(2026, 11, 20, 18, 30),
        );
        let site = nb.site(&t);
        let r = run_publisher(&event_loop, |done| {
            publisher.preview(&t, &site, &empty, &c, done);
        });
        assert!(r.ok, "{}", r.error_code);
        assert!(r.plan.remote_checked);
        assert_eq!(r.uploaded, site.files.len());
        assert_eq!(r.url, "https://strona.example.pl/");
        assert!(server.requests("PUT").is_empty());
        assert!(server.requests("MKCOL").is_empty());
    }

    let mut r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &empty,
        &c,
        false,
    );
    assert!(r.ok, "{} {}", r.error_code, r.error);
    let site = nb.site(&t);
    assert_eq!(r.uploaded, site.files.len());
    assert!(server.text("www/strona/Zażółć gęślą jaźń.html").is_some());
    assert_eq!(
        server.bytes("www/strona/assets/kot.png").expect("kot.png"),
        nb.files["assets/kot.png"]
    );
    assert!(server.text("www/strona/.nojekyll").is_none()); // GitHub's only
    // New files only where nothing is (If-None-Match: *).
    for put in server.requests("PUT") {
        assert_eq!(put.header("if-none-match"), "*");
    }
    assert_eq!(
        r.manifest.files["index.html"].remote,
        server.etag("www/strona/index.html")
    );
    let mut manifest = r.manifest;

    // Unchanged: nothing sent.
    server.clear_log();
    r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    assert_eq!(r.uploaded + r.updated + r.deleted, 0);
    assert!(server.requests("PUT").is_empty());
    manifest = r.manifest;

    // A page changed and one removed: two PUTs with If-Match, a DELETE, the emptied folder gone.
    nb.write("Zażółć gęślą jaźń.md", "Nowa treść.\n");
    nb.write("Blog/Archiwum/Stary wpis.md", "Stary.\n");
    r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    manifest = r.manifest;
    assert!(server.is_dir("www/strona/Blog/Archiwum"));

    nb.remove("Blog/Archiwum/Stary wpis.md");
    server.clear_log();
    r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    assert_eq!(r.deleted, 1);
    assert!(!server.is_dir("www/strona/Blog/Archiwum"));
    assert!(server.is_dir("www/strona/Blog"));
    for put in server.requests("PUT") {
        assert!(!put.header("if-match").is_empty());
    }
    manifest = r.manifest;

    // Someone changes a published file on the server: a conflict, nothing replaced.
    server.put_text("www/strona/style.css", "body{color:red}");
    nb.write("Zażółć gęślą jaźń.md", "Jeszcze nowsza.\n");
    server.clear_log();
    r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert_eq!(r.error_code, "conflicts");
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].path, "style.css");
    assert!(server.requests("PUT").is_empty());

    // "Replace them": the version seen is the one replaced (If-Match), nothing else.
    r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        true,
    );
    assert!(r.ok);
    assert_ne!(
        server.text("www/strona/style.css").expect("style.css"),
        "body{color:red}"
    );
    manifest = r.manifest;

    // A file that changes between the listing and the upload: the server's 412, never overwritten.
    nb.write("Zażółć gęślą jaźń.md", "Wyścig.\n");
    let raced = Rc::new(Cell::new(false));
    let raced_hook = Rc::clone(&raced);
    let server_hook = Rc::clone(&server);
    server.add_hook(Rc::new(move |request, path| {
        if request.method == "PUT" && path.ends_with("/Zażółć gęślą jaźń.html") && !raced_hook.get()
        {
            raced_hook.set(true);
            server_hook.put_text("www/strona/Zażółć gęślą jaźń.html", "<p>cudza</p>");
        }
        None
    }));
    r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(raced.get());
    assert!(!r.ok);
    assert_eq!(r.error_code, "conflicts");
    assert_eq!(
        server
            .text("www/strona/Zażółć gęślą jaźń.html")
            .expect("foreign html"),
        "<p>cudza</p>"
    );
    assert!(r.manifest_changed); // what did go up is recorded
    server.clear_hooks();

    // Unpublish: every file we put there goes, the folder's own stay.
    server.put_text("www/strona/.htaccess", "Options -Indexes");
    let publisher = Publisher::with_transport(
        None,
        Some(server.as_transport()),
        event_loop.post(),
        fixed_clock(2026, 11, 20, 18, 30),
    );
    let last = r.manifest;
    r = run_publisher(&event_loop, |done| {
        publisher.unpublish(&t, &last, &c, false, done);
    });
    assert!(r.ok || r.error_code == "conflicts", "{}", r.error_code);
    assert!(server.text("www/strona/index.html").is_none());
    assert!(server.text("www/strona/.htaccess").is_some());
    assert!(!server.is_dir("www/strona/assets"));
}

#[test]
fn server_without_etags_on_put() {
    let event_loop = EventLoop::new();
    let nb = make_notebook();
    let options = FakeOptions {
        put_etag: false,
        ..FakeOptions::default()
    };
    let server = FakeWebDavServer::with_options(&event_loop, options);
    let t = dav_target(&server);
    let c = PublishCredentials::new("", &server.options.password, "");

    let r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &PublishManifest::default(),
        &c,
        false,
    );
    assert!(r.ok);
    // The listing after the uploads gave the ETags: the next publish sees its own files.
    assert_eq!(
        r.manifest.files["index.html"].remote,
        server.etag("www/strona/index.html")
    );
    server.clear_log();
    let r2 = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &r.manifest,
        &c,
        false,
    );
    assert!(r2.ok, "{}", r2.error_code);
    assert_eq!(r2.uploaded + r2.updated, 0);
    assert!(r2.conflicts.is_empty());
}

#[test]
fn refused() {
    let event_loop = EventLoop::new();
    let nb = make_notebook();
    let server = FakeWebDavServer::new(&event_loop);
    let t = dav_target(&server);
    let empty = PublishManifest::default();

    let r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &empty,
        &PublishCredentials::new("", "złe hasło", ""),
        false,
    );
    assert_eq!(r.error_code, "auth");
    assert!(server.requests("PUT").is_empty());

    // The dry run shows the local plan and says why the server was not checked.
    let publisher = Publisher::with_transport(
        None,
        Some(server.as_transport()),
        event_loop.post(),
        fixed_clock(2026, 11, 20, 18, 30),
    );
    let site = nb.site(&t);
    let wrong = PublishCredentials::new("", "złe", "");
    let preview = run_publisher(&event_loop, |done| {
        publisher.preview(&t, &site, &empty, &wrong, done);
    });
    assert!(preview.ok);
    assert!(!preview.plan.remote_checked);
    assert_eq!(preview.remote_error_code, "auth");
    assert_eq!(preview.uploaded, site.files.len());
}

#[test]
fn nextcloud() {
    let event_loop = EventLoop::new();
    let nb = make_notebook();
    let cloud = FakeNextcloud::new(&event_loop);
    let mut t = cloud_target(&cloud);
    t.share_password = true;
    t.share_expires = Some(date(2026, 12, 31));
    let mut c = PublishCredentials::new("", &cloud.dav.options.password, "Pieczątka-123");

    let mut r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &PublishManifest::default(),
        &c,
        false,
    );
    assert!(r.ok, "{} {}", r.error_code, r.error);
    assert!(
        cloud
            .dav
            .text("Publiczne/Przepisy babci/index.html")
            .is_some()
    );
    assert_eq!(cloud.shares.borrow().len(), 1);
    let (id, share) = {
        let shares = cloud.shares.borrow();
        let (k, v) = shares.iter().next().expect("one share");
        (k.clone(), v.clone())
    };
    assert_eq!(share.path, "/Publiczne/Przepisy babci");
    assert_eq!(share.share_type, 3);
    assert_eq!(share.password, "Pieczątka-123");
    assert_eq!(share.expires, Some(date(2026, 12, 31)));
    assert_eq!(
        r.url,
        format!("https://chmura.example.pl/s/{}", share.token)
    );
    assert_eq!(r.manifest.share_id, id);
    assert_eq!(r.manifest.share_url, r.url);
    assert!(!r.manifest.share_password_hash.is_empty());
    assert!(!r.manifest.share_password_hash.contains("Pieczątka"));
    let mut manifest = r.manifest;

    // Again: the same link, nothing changed on it.
    cloud.clear_ocs_log();
    r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    assert_eq!(cloud.shares.borrow().len(), 1);
    assert_eq!(cloud.ocs_count("POST"), 0);
    assert_eq!(cloud.ocs_count("PUT"), 0);
    assert_eq!(r.url, manifest.share_url);
    manifest = r.manifest;

    // A new password and no expiry: the link changed in place.
    c.share_password = "Nowe-hasło-456".to_owned();
    t.share_expires = None;
    r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    {
        let shares = cloud.shares.borrow();
        assert_eq!(shares[&id].password, "Nowe-hasło-456");
        assert!(shares[&id].expires.is_none());
    }
    assert_eq!(cloud.ocs_count("PUT"), 2);
    manifest = r.manifest;

    // The link removed on the server meanwhile: made again.
    cloud.shares.borrow_mut().clear();
    r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    assert_eq!(cloud.shares.borrow().len(), 1);
    assert_ne!(r.manifest.share_id, id);
    manifest = r.manifest;

    // No public link any more: removed, the files stay.
    t.share = false;
    r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    assert!(cloud.shares.borrow().is_empty());
    assert!(r.manifest.share_id.is_empty());
    assert!(
        cloud
            .dav
            .text("Publiczne/Przepisy babci/index.html")
            .is_some()
    );
    manifest = r.manifest;

    // Back on, then unpublished: the link and the files go.
    t.share = true;
    r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &manifest,
        &c,
        false,
    );
    assert!(r.ok);
    assert_eq!(cloud.shares.borrow().len(), 1);
    let publisher = Publisher::with_transport(
        None,
        Some(cloud.as_transport()),
        event_loop.post(),
        fixed_clock(2026, 11, 20, 18, 30),
    );
    let gone = run_publisher(&event_loop, |done| {
        publisher.unpublish(&t, &r.manifest, &c, false, done);
    });
    assert!(gone.ok, "{}", gone.error_code);
    assert!(cloud.shares.borrow().is_empty());
    assert!(
        cloud
            .dav
            .text("Publiczne/Przepisy babci/index.html")
            .is_none()
    );
    assert!(gone.manifest.is_empty());
}

#[test]
fn nextcloud_refusals() {
    let event_loop = EventLoop::new();
    let nb = make_notebook();
    let cloud = FakeNextcloud::new(&event_loop);
    cloud.min_password_length.set(10);
    let mut t = cloud_target(&cloud);
    t.share_password = true;
    let empty = PublishManifest::default();

    // A password the server's policy refuses: the files are up, the link is not; its words told.
    let r = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &empty,
        &PublishCredentials::new("", &cloud.dav.options.password, "krótkie"),
        false,
    );
    assert!(!r.ok);
    assert_eq!(r.error_code, "share");
    assert!(r.error.contains("at least 10 characters"));
    assert!(r.manifest_changed);
    assert!(
        cloud
            .dav
            .text("Publiczne/Przepisy babci/index.html")
            .is_some()
    );
    assert!(cloud.shares.borrow().is_empty());
    assert!(error_text(&r.error_code, &r.error).contains("at least 10 characters"));
    let published = r.manifest;

    // No password for the account: refused before anything is sent.
    cloud.dav.clear_log();
    let r2 = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &empty,
        &PublishCredentials::default(),
        false,
    );
    assert_eq!(r2.error_code, "no-password");
    assert_eq!(cloud.dav.log_size(), 0);

    // A link with a password but none on this device: the files go up, no link without it.
    let r3 = publish_with(
        &event_loop,
        cloud.as_transport(),
        &nb,
        &t,
        &published,
        &PublishCredentials::new("", &cloud.dav.options.password, ""),
        false,
    );
    assert!(r3.ok, "{}", r3.error_code);
    assert!(r3.warning_codes.iter().any(|w| w == "no-share-password"));
    assert!(cloud.shares.borrow().is_empty());
}

#[test]
fn ocs_client_direct() {
    assert_eq!(share_path("Publiczne/Przepisy"), "/Publiczne/Przepisy");
    assert_eq!(share_path("/Publiczne/Przepisy/"), "/Publiczne/Przepisy");
    assert_eq!(share_path("  /  "), "/");

    assert_eq!(
        OcsError {
            status: 0,
            timed_out: true,
            ..OcsError::default()
        }
        .code(),
        "timeout"
    );
    assert_eq!(
        OcsError {
            status: 0,
            timed_out: false,
            ..OcsError::default()
        }
        .code(),
        "network"
    );
    assert_eq!(
        OcsError {
            status: 401,
            ..OcsError::default()
        }
        .code(),
        "auth"
    );
    assert_eq!(
        OcsError {
            status: 403,
            ocs_status: 997,
            ..OcsError::default()
        }
        .code(),
        "forbidden"
    );
    assert_eq!(
        OcsError {
            status: 403,
            ocs_status: 403,
            ..OcsError::default()
        }
        .code(),
        "share"
    );
    assert_eq!(
        OcsError {
            status: 404,
            ..OcsError::default()
        }
        .code(),
        "not-found"
    );
    assert_eq!(
        OcsError {
            status: 503,
            ..OcsError::default()
        }
        .code(),
        "server"
    );
    assert_eq!(
        OcsError {
            status: 200,
            ocs_status: 0,
            ..OcsError::default()
        }
        .code(),
        "parse"
    );

    let event_loop = EventLoop::new();
    let cloud = FakeNextcloud::new(&event_loop);
    cloud.dav.mkdir("Publiczne/Test");
    let client = OcsShareClient::new(
        cloud.server(),
        &cloud.dav.options.username,
        &cloud.dav.options.password,
        cloud.as_transport(),
    );
    assert_eq!(client.server_url(), "https://chmura.example.pl");

    type ShareSlot = Rc<RefCell<Option<(Option<OcsError>, Share)>>>;
    type OptShareSlot = Rc<RefCell<Option<(Option<OcsError>, Option<Share>)>>>;

    // Create, find, get, update, remove.
    let created: ShareSlot = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&created);
    client.create(
        "/Publiczne/Test",
        "tajne-haslo",
        Some(date(2027, 1, 15)),
        Box::new(move |err, s| *slot.borrow_mut() = Some((err, s))),
    );
    assert!(event_loop.run_until(|| created.borrow().is_some()));
    let (err, share) = created.borrow_mut().take().expect("created");
    assert!(err.is_none());
    assert!(share.has_password);
    assert_eq!(share.expires, Some(date(2027, 1, 15)));

    let found: OptShareSlot = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&found);
    client.find(
        "/Publiczne/Test",
        Box::new(move |err, s| *slot.borrow_mut() = Some((err, s))),
    );
    assert!(event_loop.run_until(|| found.borrow().is_some()));
    let (err, got) = found.borrow_mut().take().expect("found");
    assert!(err.is_none());
    assert_eq!(got.expect("share").id, share.id);

    let by_id: OptShareSlot = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&by_id);
    client.get(
        &share.id,
        Box::new(move |err, s| *slot.borrow_mut() = Some((err, s))),
    );
    assert!(event_loop.run_until(|| by_id.borrow().is_some()));
    let (err, got) = by_id.borrow_mut().take().expect("by_id");
    assert!(err.is_none());
    assert_eq!(got.expect("share").url, share.url);

    // Dropping a client suppresses any late answer.
    let called = Rc::new(Cell::new(false));
    let flag = Rc::clone(&called);
    let ephemeral = OcsShareClient::new(
        cloud.server(),
        &cloud.dav.options.username,
        &cloud.dav.options.password,
        cloud.as_transport(),
    );
    ephemeral.find("/Publiczne/Test", Box::new(move |_, _| flag.set(true)));
    drop(ephemeral);
    event_loop.run_all();
    assert!(!called.get());
}

/// A publish of a site with a Polish page where the server refuses the third PUT (and any retry of
/// it) with `answer`; checks the manifest against the server and that the next publish sends only
/// what is not there yet. The report and the refused file's path.
fn third_put_refused(answer: impl Fn() -> TransportResponse + 'static) -> (PublishReport, String) {
    let event_loop = EventLoop::new();
    let mut nb = make_notebook();
    nb.write("żółw.md", "zażółć gęślą jaźń\n");
    let server = FakeWebDavServer::new(&event_loop);
    let mut t = dav_target(&server);
    t.scope.add(PublishItem::new(ItemKind::Page, "żółw.md"));
    assert!(nb.site(&t).file("żółw.html").is_some());
    let c = PublishCredentials::new("", &server.options.password, "");
    let puts = Rc::new(Cell::new(0));
    let refused: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    {
        let puts = Rc::clone(&puts);
        let refused = Rc::clone(&refused);
        server.add_hook(Rc::new(move |request, path| {
            if request.method != "PUT" {
                return None;
            }
            puts.set(puts.get() + 1);
            if puts.get() == 3 {
                *refused.borrow_mut() = path.to_owned();
            }
            // That file is refused every time (a client may retry it, e.g. after a 409's MKCOL).
            (*refused.borrow() == path).then(&answer)
        }));
    }
    let r = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &PublishManifest::default(),
        &c,
        false,
    );
    assert!(puts.get() >= 3);
    let prefix = format!("{}/www/strona/", server.options.root);
    let refused = refused
        .borrow()
        .strip_prefix(&prefix)
        .expect("below the site folder")
        .to_owned();

    // Only what the server holds is recorded, with the server's own ETags.
    let site = nb.site(&t);
    assert!(r.manifest_changed, "what did go up is recorded");
    assert!(!r.manifest.files.contains_key(&refused), "{refused}");
    assert!(server.text(&format!("www/strona/{refused}")).is_none());
    for f in &site.files {
        let on_server = server.bytes(&format!("www/strona/{}", f.path));
        match r.manifest.files.get(&f.path) {
            Some(m) => {
                assert_eq!(on_server.as_deref(), Some(&f.data[..]), "{}", f.path);
                assert_eq!(m.remote, server.etag(&format!("www/strona/{}", f.path)));
                assert_eq!(m.sha256, f.sha256);
            }
            None => assert!(on_server.is_none(), "{} written but not recorded", f.path),
        }
    }
    let missing = site.files.len() - r.manifest.files.len();
    assert!(missing >= 1);

    // The next publish sends only what is not there yet and finds no conflicts.
    server.clear_hooks();
    server.clear_log();
    let again = publish_with(
        &event_loop,
        server.as_transport(),
        &nb,
        &t,
        &r.manifest,
        &c,
        false,
    );
    assert!(
        again.ok,
        "{} {} {:?}",
        again.error_code, again.error, again.conflicts
    );
    assert_eq!(again.uploaded + again.updated, missing);
    assert_eq!(server.requests("PUT").len(), missing);
    assert_eq!(again.manifest.files.len(), site.files.len());
    assert!(
        server
            .text("www/strona/żółw.html")
            .expect("żółw.html")
            .contains("zażółć gęślą jaźń")
    );
    (r, refused)
}

#[test]
fn third_put_insufficient_storage() {
    let (r, refused) = third_put_refused(|| status(507));
    assert!(!r.ok);
    assert_eq!(r.manifest.files.len(), r.plan.files.len() - 1);
    assert_eq!(r.error_code, "files-failed");
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].path, refused);
    assert_eq!(r.failures[0].code, "no-space");
    assert!(r.conflicts.is_empty());
    assert_eq!(r.uploaded, r.manifest.files.len());
}

#[test]
fn third_put_conflict_409() {
    let (r, refused) = third_put_refused(|| status(409));
    assert!(!r.ok);
    assert_eq!(r.manifest.files.len(), r.plan.files.len() - 1);
    assert_eq!(r.error_code, "files-failed");
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].path, refused);
    assert_eq!(r.failures[0].code, "refused");
}

#[test]
fn third_put_precondition_failed_412() {
    let (r, refused) = third_put_refused(|| status(412));
    assert!(!r.ok);
    assert_eq!(r.error_code, "conflicts");
    assert!(r.failures.is_empty());
    assert_eq!(r.conflicts.len(), 1);
    assert_eq!(r.conflicts[0].path, refused);
}

#[test]
fn third_put_server_error_500() {
    let (r, refused) = third_put_refused(|| status(500));
    assert!(!r.ok);
    assert_eq!(r.manifest.files.len(), r.plan.files.len() - 1);
    assert_eq!(r.error_code, "files-failed");
    assert_eq!(r.failures.len(), 1);
    assert_eq!(r.failures[0].path, refused);
    assert_eq!(r.failures[0].code, "server");
}

#[test]
fn third_put_auth_lost_401() {
    // A fatal answer stops the publish; what went up before it is still recorded.
    let (r, refused) = third_put_refused(|| status(401));
    assert!(!r.ok);
    assert_eq!(r.error_code, "auth");
    assert!(r.manifest_changed);
    assert!(!r.manifest.files.is_empty());
    assert!(!r.manifest.files.contains_key(&refused));
    assert_eq!(r.uploaded, r.manifest.files.len());
}
