//! Integration tests for `publishcontroller` (ported from `tests/app/io/tst_appio_publish.cpp`).

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_io::host::{PlatformKind, local_file_url};
use brulion_app_io::publishcontroller::{
    PublishController, PublishEvent, PublishRoute, PublishState, PublishTargetFields,
};
use brulion_app_io::testing::{FakeHttp, FakeWorkspace, FixedClock, ManualLoop, TempDir};
use brulion_host::{Clock, Http, HttpError};
use brulion_publish::{
    PublishStore, error_text, github_token_file, read_secret, secret_file, write_secret,
};
use jiff::civil::DateTime;

fn fixed_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 20, 18, 30, 0, 0),
        1_795_199_400_000,
    ))
}

fn blog_workspace(state_dir: &str, app_data_dir: &str) -> FakeWorkspace {
    let mut ws = FakeWorkspace::new("Mój brulion");
    ws.state_dir = state_dir.to_owned();
    ws.app_data_dir = app_data_dir.to_owned();
    ws.now_local = DateTime::constant(2026, 11, 20, 18, 30, 0, 0);
    ws.put_text(
        "Blog/Pierwszy wpis.md",
        "# Pierwszy\nZażółć gęślą jaźń, [[Drugi wpis]] i [[Szkic]].\n![[kot.png]]\n",
    );
    ws.put_text("Blog/Drugi wpis.md", "Drugi.\n");
    ws.put_text("Blog/Szkic.md", "---\npublish: false\n---\nNie.\n");
    ws.put_binary("assets/kot.png", b"\x89PNG kot");
    ws.put_text("Przepisy/Bigos.md", "Bigos #przepisy\n");
    ws
}

fn github_fields(name: &str) -> PublishTargetFields {
    PublishTargetFields {
        name: name.to_owned(),
        kind: "github".to_owned(),
        repository: "jan/strona".to_owned(),
        branch: "gh-pages".to_owned(),
        content: "site".to_owned(),
        ..PublishTargetFields::default()
    }
}

fn drive_publish(c: &mut PublishController, ws: &FakeWorkspace, loop_: &ManualLoop) {
    for _ in 0..32 {
        while c.step(ws) {}
        let n = loop_.run_all();
        let p = c.poll(ws);
        if n == 0 && !p && !c.busy() {
            break;
        }
    }
}

#[test]
fn targets_and_secrets() {
    let tmp = TempDir::new("publish-targets");
    let state_dir = tmp.file_path("state");
    let app_data = tmp.file_path("appdata");
    let ws = blog_workspace(&state_dir, &app_data);
    let loop_ = ManualLoop::new();
    let clock = fixed_clock();

    let mut c = PublishController::new(
        PlatformKind::Desktop,
        loop_.post(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    c.set_app_data_dir(&app_data);
    c.reload(&ws);
    assert!(c.targets().is_empty());
    assert!(c.current().is_empty());
    assert!(c.folder_targets());
    assert_eq!(c.kinds().len(), 4);

    // Invalid repository rejected
    let mut bad = github_fields("Strona");
    bad.repository = "jan".to_owned();
    assert!(!c.check_fields(&bad, &ws).is_empty());
    assert!(c.save_target(&bad, "", "", "", &ws).is_empty());

    // Pasted GitHub URL understood
    let mut pasted = github_fields("Strona");
    pasted.repository = "https://github.com/jan/strona".to_owned();
    assert!(c.check_fields(&pasted, &ws).is_empty());
    let id = c.save_target(&pasted, "", "", "", &ws);
    assert!(!id.is_empty());
    assert_eq!(c.current(), id);
    assert_eq!(c.targets().len(), 1);
    assert_eq!(c.current_target().unwrap().address, "jan/strona · gh-pages");
    assert!(c.current_target().unwrap().needs_token);

    // Duplicate name rejected (case-insensitive)
    assert!(!c.check_fields(&github_fields("strona"), &ws).is_empty());

    // Nextcloud with passwords: owner-only files, never in targets.json
    let mut cloud = PublishTargetFields {
        name: "Chmura".to_owned(),
        kind: "nextcloud".to_owned(),
        server: "chmura.example.pl".to_owned(),
        username: "jan".to_owned(),
        folder: "Publiczne/Strona".to_owned(),
        share: true,
        share_password: true,
        share_expires: "2026-13-40".to_owned(),
        ..PublishTargetFields::default()
    };
    assert!(!c.check_fields(&cloud, &ws).is_empty()); // bad date
    cloud.share_expires = "2026-12-31".to_owned();
    let cloud_id = c.save_target(&cloud, "hasło-aplikacji", "Pieczątka-123", "", &ws);
    assert!(!cloud_id.is_empty());
    let form = c.target_fields(&cloud_id, &ws);
    assert!(form.has_password);
    assert!(form.has_share_password);
    assert_eq!(form.share_expires, "2026-12-31");
    assert_eq!(
        read_secret(&secret_file(&app_data, &cloud_id, "share")),
        "Pieczątka-123"
    );
    let json = fs::read_to_string(format!("{state_dir}/publish/targets.json")).unwrap();
    assert!(!json.contains("Pieczątka"));
    assert!(!json.contains("hasło"));

    // Saving again without passwords keeps them; remove_target forgets them
    cloud.id = cloud_id.clone();
    assert_eq!(c.save_target(&cloud, "", "", "", &ws), cloud_id);
    assert!(c.target_fields(&cloud_id, &ws).has_password);
    c.remove_target(&cloud_id, &ws);
    assert_eq!(c.targets().len(), 1);
    assert!(read_secret(&secret_file(&app_data, &cloud_id, "password")).is_empty());

    // Second controller sees persisted targets
    let mut other = PublishController::new(PlatformKind::Desktop, loop_.post(), clock);
    other.set_app_data_dir(&app_data);
    other.reload(&ws);
    assert_eq!(other.targets().len(), 1);
}

#[test]
fn folder_route_preview_publish_conflict_and_unpublish() {
    let tmp = TempDir::new("publish-folder");
    let state_dir = tmp.file_path("state");
    let app_data = tmp.file_path("appdata");
    let www = tmp.file_path("www łąka");
    let mut ws = blog_workspace(&state_dir, &app_data);
    let loop_ = ManualLoop::new();
    let clock = fixed_clock();

    let mut c = PublishController::new(PlatformKind::Desktop, loop_.post(), clock);
    c.set_app_data_dir(&app_data);
    c.set_read_chunk(1);
    c.reload(&ws);

    // No target yet -> route item waits
    assert!(c.add_from_route(
        &PublishRoute {
            add: "page".to_owned(),
            path: "Przepisy/Bigos.md".to_owned(),
            ..PublishRoute::default()
        },
        &ws
    ));

    // file:// URL decoded to local path
    let fields = PublishTargetFields {
        name: "Katalog".to_owned(),
        kind: "folder".to_owned(),
        path: local_file_url(&www),
        ..PublishTargetFields::default()
    };
    let id = c.save_target(&fields, "", "", "", &ws);
    assert!(!id.is_empty());
    assert_eq!(PublishStore::new(&state_dir).target(&id).unwrap().path, www);

    // Preview with nothing chosen yet fails cleanly
    c.preview(&ws);
    assert_eq!(c.state(), PublishState::Error);
    c.dismiss();

    // Add pending route item -> dry run lists file and writes nothing
    c.add_pending(&ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Previewed);
    assert_eq!(c.current_target().unwrap().item_count, 1);
    assert!(c.plan().unwrap().remote_checked);
    assert!(!Path::new(&www).exists());

    // Publish -> writes site & records manifest
    let _ = c.take_events();
    c.publish(false, &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Published);
    assert!(c.take_events().iter().any(|e| matches!(
        e,
        PublishEvent::Finished { tone, .. } if tone == "success"
    )));
    assert!(Path::new(&format!("{www}/Przepisy/Bigos.html")).exists());
    assert!(c.current_target().unwrap().published);
    assert!(!PublishStore::new(&state_dir).manifest(&id).files.is_empty());
    assert!(c.copy_url());

    // With a target, add_from_route adds directly; empty route does nothing
    c.dismiss();
    assert!(!c.add_from_route(
        &PublishRoute {
            add: "folder".to_owned(),
            folder: "Blog".to_owned(),
            ..PublishRoute::default()
        },
        &ws
    ));
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Previewed);
    assert_eq!(c.current_target().unwrap().item_count, 2);
    assert!(
        c.plan()
            .unwrap()
            .left_out
            .iter()
            .any(|l| l.path == "Blog/Szkic.md")
    );
    assert!(!c.add_from_route(&PublishRoute::default(), &ws));

    // Tag picker fuzzy ranking
    let tags = c.tag_rows("prz", &ws);
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].path, "przepisy");

    // Publish blog + verify unchanged preview
    c.publish(false, &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Published);
    c.dismiss();
    c.preview(&ws);
    drive_publish(&mut c, &ws, &loop_);
    assert!(!c.plan().unwrap().has_changes);

    // Remote modification causes Conflicts; publish(true) replaces
    fs::write(format!("{www}/style.css"), b"body{}").unwrap();
    ws.put_text("Blog/Drugi wpis.md", "Drugi, nowy.\n");
    c.publish(false, &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Conflicts);
    assert!(
        c.plan()
            .unwrap()
            .conflicts
            .iter()
            .any(|f| f.path == "style.css")
    );
    c.publish(true, &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Published);
    assert_ne!(fs::read(format!("{www}/style.css")).unwrap(), b"body{}");

    // Options, content, unpublish, remove_item
    c.set_option("linkedPages", true, &ws);
    assert!(c.current_target().unwrap().linked_pages);
    c.set_content("document", &ws);
    assert_eq!(c.current_target().unwrap().content, "document");
    c.set_content("site", &ws);

    c.unpublish(false, &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Unpublished);
    assert!(!Path::new(&format!("{www}/index.html")).exists());
    assert!(!c.current_target().unwrap().published);

    c.remove_item(0, &ws);
    assert_eq!(c.current_target().unwrap().item_count, 1);
}

#[test]
fn protected_pages_and_offline_github_preview() {
    let tmp = TempDir::new("publish-protect");
    let state_dir = tmp.file_path("state");
    let app_data = tmp.file_path("appdata");
    let www = tmp.file_path("www chroniona");
    let ws = blog_workspace(&state_dir, &app_data);
    let loop_ = ManualLoop::new();
    let clock = fixed_clock();

    let mut c = PublishController::new(
        PlatformKind::Desktop,
        loop_.post(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    c.set_app_data_dir(&app_data);
    c.set_protect_iterations(1000);
    c.reload(&ws);

    let mut fields = PublishTargetFields {
        name: "Rodzina".to_owned(),
        kind: "folder".to_owned(),
        path: www.clone(),
        protect: Some(true),
        pages_password_given: Some(false),
        ..PublishTargetFields::default()
    };
    assert!(!c.check_fields(&fields, &ws).is_empty());
    fields.pages_password_given = Some(true);
    assert!(c.check_fields(&fields, &ws).is_empty());

    let id = c.save_target(&fields, "", "", "Źdźbło łąki", &ws);
    assert!(!id.is_empty());
    assert_eq!(c.target_fields(&id, &ws).protect, Some(true));
    assert!(c.target_fields(&id, &ws).has_pages_password);
    assert!(!c.current_target().unwrap().needs_pages_password);

    // Existing saved password satisfies check_fields even when form password field is blank
    fields.id = id.clone();
    fields.pages_password_given = Some(false);
    assert!(c.check_fields(&fields, &ws).is_empty());

    let json = fs::read_to_string(format!("{state_dir}/publish/targets.json")).unwrap();
    assert!(json.contains("protectSalt"));
    assert!(!json.contains("Źdźbło"));

    c.add_item("folder", "Blog", &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Previewed);
    assert!(c.plan().unwrap().protected_pages);

    c.publish(false, &ws);
    drive_publish(&mut c, &ws, &loop_);
    assert_eq!(c.state(), PublishState::Published);
    let lock = fs::read_to_string(format!("{www}/index.html")).unwrap();
    assert!(lock.contains("brulion-sealed"));
    assert!(!lock.contains("Zażółć"));
    assert!(!lock.contains("Pierwszy"));
    assert!(!Path::new(&format!("{www}/Blog")).exists());

    // Forgetting pages password marks needs_pages_password and stops publish
    c.dismiss();
    fields.forget_pages_password = true;
    assert_eq!(c.save_target(&fields, "", "", "", &ws), id);
    assert!(c.current_target().unwrap().needs_pages_password);
    c.publish(false, &ws);
    assert_eq!(c.state(), PublishState::Error);
    assert_eq!(c.error_text(), error_text("no-page-password", ""));

    // Turning protection off deletes the pages secret
    fields.forget_pages_password = false;
    assert!(write_secret(
        &secret_file(&app_data, &id, "pages"),
        "jeszcze jedno"
    ));
    fields.protect = Some(false);
    assert_eq!(c.save_target(&fields, "", "", "", &ws), id);
    assert!(!c.current_target().unwrap().needs_pages_password);
    assert!(read_secret(&secret_file(&app_data, &id, "pages")).is_empty());

    // Offline GitHub preview falls back to manifest with remote_checked = false
    let http = Rc::new(FakeHttp::new(|_| {
        Err(HttpError::Network("offline".to_owned()))
    }));
    assert!(write_secret(&github_token_file(&app_data), "ghp_test"));
    let mut gh_ctrl = PublishController::new(PlatformKind::Desktop, loop_.post(), clock);
    gh_ctrl.set_app_data_dir(&app_data);
    gh_ctrl.set_http(Some(Rc::clone(&http) as Rc<dyn Http>));
    gh_ctrl.reload(&ws);
    let gh_id = gh_ctrl.save_target(&github_fields("Blog GH"), "", "", "", &ws);
    assert!(!gh_id.is_empty());
    gh_ctrl.add_item("folder", "Blog", &ws);
    for _ in 0..16 {
        while gh_ctrl.step(&ws) {}
        http.run_pending();
        loop_.run_all();
        gh_ctrl.poll(&ws);
    }
    assert_eq!(gh_ctrl.state(), PublishState::Previewed);
    let plan = gh_ctrl.plan().unwrap();
    assert!(!plan.remote_checked);
    assert!(!plan.remote_text.is_empty());
}
