//! Integration tests for `mstodoimport`, `tokenimport`, and `importcsv`
//! (ported from `tests/app/io/tst_appio_mstodo.cpp` and `tests/app/io/tst_appio_cloudimport.cpp`).

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_app_io::host::{IoSettingsHost, WorkspaceHost};
use brulion_app_io::importcontroller::{ImportController, ImportState};
use brulion_app_io::importcsv::CsvOptionValue;
use brulion_app_io::mstodoimport::{
    MsService, MsTodoEvent, MsTodoImport, MsTodoState, hand_over_download,
};
use brulion_app_io::testing::{
    FakeHttp, FakeSettings, FakeTransport, FakeWorkspace, FixedClock, ManualLoop,
};
use brulion_app_io::tokenimport::{
    ImportAttachments, ImportAttachmentsEvent, TokenImport, TokenImportEvent, TokenImportState,
    TokenService,
};
use brulion_host::{Clock, Header, Http, HttpResponse};
use brulion_io::files::InputFile;
use brulion_sync::http::TransportResponse;
use jiff::civil::DateTime;

const CLIENT_ID: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
const ACCESS_TOKEN: &str = "ms-secret-token-xyz-98765";

const BOOKS_CSV: &str = "Tytuł;Autor;Rok;Okładka\n\
Pan Tadeusz;Adam Mickiewicz;1834;okladka.jpg (https://dl.example.com/a/okladka.jpg)\n\
Lalka;Bolesław Prus;1890;\n";

fn fixed_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        DateTime::constant(2026, 10, 27, 9, 0, 0, 0),
        1_793_091_600_000,
    ))
}

fn json_http(status: u16, body: &str) -> HttpResponse {
    HttpResponse {
        status,
        headers: vec![Header::new("content-type", "application/json")],
        body: body.as_bytes().to_vec(),
    }
}

fn pump_mstodo(
    m: &mut MsTodoImport,
    http: &FakeHttp,
    transport: &FakeTransport,
    loop_: &ManualLoop,
) {
    for _ in 0..32 {
        m.pump();
        let h = http.run_pending();
        let t = transport.run_pending();
        let l = loop_.run_all();
        m.pump();
        let timers = m.take_timers();
        let had_timers = !timers.is_empty();
        for timer in timers {
            m.timer_fired(timer.source, timer.ticket);
        }
        if h == 0 && t == 0 && l == 0 && !had_timers {
            break;
        }
    }
}

#[test]
fn mstodo_remembered_settings_and_validation() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let http = Rc::new(FakeHttp::new(|_| Ok(json_http(500, "{}"))));
    let transport = FakeTransport::new(|_| TransportResponse::with_status(500, b"{}"));
    let cloud = transport.cloud_host(&loop_, &clock);

    let mut settings = FakeSettings::default();
    {
        let mut m = MsTodoImport::new(
            Rc::clone(&http) as Rc<dyn Http>,
            cloud.clone(),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        m.load_settings(&settings);
        assert!(m.client_id().is_empty());
        assert_eq!(m.authority(), "consumers");
        m.set_client_id(&format!(" {CLIENT_ID} "), Some(&mut settings));
        m.set_authority("organizations", Some(&mut settings));
    }
    assert_eq!(settings.ms_todo_client_id(), CLIENT_ID);
    assert_eq!(settings.ms_todo_authority(), "organizations");

    let mut again = MsTodoImport::new(
        Rc::clone(&http) as Rc<dyn Http>,
        cloud.clone(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    again.load_settings(&settings);
    assert_eq!(again.client_id(), CLIENT_ID);
    assert_eq!(again.authority(), "organizations");

    // Validation refuses invalid inputs without sending any HTTP request
    let cases = [
        ("", "consumers", true, false),
        ("moja-aplikacja", "consumers", true, false),
        (CLIENT_ID, "https://zła/", false, true),
    ];
    for (cid, auth, cid_bad, auth_bad) in cases {
        let mut m = MsTodoImport::new(
            Rc::clone(&http) as Rc<dyn Http>,
            cloud.clone(),
            Arc::clone(&clock) as Arc<dyn Clock>,
        );
        m.set_client_id(cid, None);
        m.set_authority(auth, None);
        assert!(m.client_id_error().is_empty()); // hidden before first try
        m.sign_in();
        assert!(m.show_errors());
        assert_eq!(!m.client_id_error().is_empty(), cid_bad);
        assert_eq!(!m.authority_error().is_empty(), auth_bad);
        assert_eq!(m.state(), MsTodoState::Idle);
    }
    assert!(http.sent().is_empty());
}

#[test]
fn mstodo_sign_in_download_handover_and_failures() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let poll_script = Arc::new(Mutex::new(VecDeque::from(["authorization_pending"])));
    let graph_status = Arc::new(Mutex::new(200u16));
    let poll_ref = Arc::clone(&poll_script);
    let status_ref = Arc::clone(&graph_status);

    let http = Rc::new(FakeHttp::new(move |req| {
        if req.url.contains("/oauth2/v2.0/devicecode") {
            return Ok(json_http(
                200,
                r#"{"device_code":"dev-1","user_code":"F7GH2K9QX","verification_uri":"https://microsoft.com/devicelogin","expires_in":900,"interval":1}"#,
            ));
        }
        if req.url.contains("/oauth2/v2.0/token") {
            if let Some(err) = poll_ref.lock().unwrap().pop_front() {
                return Ok(json_http(400, &format!(r#"{{"error":"{err}"}}"#)));
            }
            return Ok(json_http(
                200,
                &format!(r#"{{"access_token":"{ACCESS_TOKEN}","token_type":"Bearer"}}"#),
            ));
        }
        let st = *status_ref.lock().unwrap();
        if st != 200 {
            return Ok(json_http(st, r#"{"error":{"code":"Forbidden"}}"#));
        }
        if req.url.ends_with("/v1.0/me/todo/lists") {
            return Ok(json_http(
                200,
                r#"{"value":[{"id":"l1","displayName":"Zadania","wellknownListName":"defaultList"},{"id":"l2","displayName":"Zakupy ąę","wellknownListName":"none"}]}"#,
            ));
        }
        if req.url.contains("/attachments/a1") {
            return Ok(json_http(
                200,
                r#"{"id":"a1","name":"notatka.txt","contentType":"text/plain","size":4,"contentBytes":"dGVzdA=="}"#,
            ));
        }
        if req.url.contains("/attachments") {
            return Ok(json_http(
                200,
                r#"{"value":[{"id":"a1","name":"notatka.txt","size":4}]}"#,
            ));
        }
        if req.url.contains("/v1.0/me/todo/lists/l1/tasks") {
            return Ok(json_http(
                200,
                r#"{"value":[{"id":"t1","title":"Zadzwonić do pani Józefy","importance":"high","status":"notStarted","hasAttachments":true,"checklistItems":[],"linkedResources":[]}]}"#,
            ));
        }
        if req.url.contains("/v1.0/me/todo/lists/l2/tasks") {
            return Ok(json_http(
                200,
                r#"{"value":[{"id":"t2","title":"Mleko","status":"notStarted","checklistItems":[],"linkedResources":[]}]}"#,
            ));
        }
        Ok(json_http(404, "{}"))
    }));

    let transport = FakeTransport::new(|_| TransportResponse::with_status(404, b"{}"));
    let cloud = transport.cloud_host(&loop_, &clock);

    let mut ws = FakeWorkspace::new("Notatnik");
    let mut importer = ImportController::new();
    let mut m = MsTodoImport::new(
        Rc::clone(&http) as Rc<dyn Http>,
        cloud.clone(),
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    m.set_time_unit_ms(1);
    m.set_client_id(CLIENT_ID, None);
    m.sign_in();
    assert_eq!(m.state(), MsTodoState::Starting);
    assert!(m.busy());

    // Deliver devicecode response -> Waiting state with user code
    http.run_pending();
    m.pump();
    assert_eq!(m.state(), MsTodoState::Waiting);
    assert_eq!(m.user_code(), "F7GH2K9QX");
    assert_eq!(m.verification_url(), "https://microsoft.com/devicelogin");
    assert_eq!(m.verification_text(), "microsoft.com/devicelogin");
    assert_eq!(m.seconds_left(), 900);
    m.tick_countdown();
    assert_eq!(m.seconds_left(), 899);
    assert!(m.copy_code());

    // Drive through polling + Graph download
    pump_mstodo(&mut m, &http, &transport, &loop_);
    let downloaded = m
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            MsTodoEvent::Downloaded(dl) => Some(dl),
            _ => None,
        })
        .expect("downloaded event");
    assert_eq!(m.state(), MsTodoState::Idle);
    assert!(m.user_code().is_empty());

    hand_over_download(downloaded, &mut importer, Some(&ws));
    assert_eq!(importer.state(), ImportState::Ready);
    assert_eq!(importer.effective_id(), "mstodo");
    assert_eq!(importer.source_name(), "Microsoft To Do");
    assert_eq!(importer.target_folder(), "Import/Microsoft To Do");
    assert_eq!(importer.preview().unwrap().pages, 2);
    assert_eq!(importer.preview().unwrap().attachments, 1);

    importer.start_import(Some(&mut ws));
    importer.write_to_completion(&mut ws);
    assert_eq!(importer.state(), ImportState::Done);
    let page = ws.read_text("Import/Microsoft To Do/Zadania.md").unwrap();
    assert!(page.contains("- [ ] Zadzwonić do pani Józefy ⏫"));
    assert!(ws.exists("Import/Microsoft To Do/Zakupy ąę.md"));
    assert!(ws.exists("assets/Microsoft To Do/notatka.txt"));
    // Token never written to any file in the notebook
    for path in ws.files() {
        let bytes = ws.read_binary(&path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains(ACCESS_TOKEN));
    }

    // Declined sign-in -> Error ("declined")
    poll_script
        .lock()
        .unwrap()
        .push_back("authorization_declined");
    m.sign_in();
    pump_mstodo(&mut m, &http, &transport, &loop_);
    assert_eq!(m.state(), MsTodoState::Error);
    assert_eq!(m.error_code(), "declined");

    // 403 from Graph -> Error ("forbidden", mentions Tasks.Read)
    *graph_status.lock().unwrap() = 403;
    m.sign_in();
    pump_mstodo(&mut m, &http, &transport, &loop_);
    assert_eq!(m.state(), MsTodoState::Error);
    assert_eq!(m.error_code(), "forbidden");
    assert!(m.error_text().contains("Tasks.Read"));

    // Picking a file in ImportController cancels an active sign-in
    *graph_status.lock().unwrap() = 200;
    poll_script
        .lock()
        .unwrap()
        .push_back("authorization_pending");
    m.sign_in();
    http.run_pending();
    m.pump();
    assert_eq!(m.state(), MsTodoState::Waiting);
    m.on_importer_state_changed(ImportState::Reading);
    assert_eq!(m.state(), MsTodoState::Idle);
    assert!(m.user_code().is_empty());
}

#[test]
fn onenote_sign_in_choose_and_import() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let http = Rc::new(FakeHttp::new(|req| {
        if req.url.contains("/oauth2/v2.0/devicecode") {
            return Ok(json_http(
                200,
                r#"{"device_code":"dev-on","user_code":"ONENOTE1","verification_uri":"https://microsoft.com/devicelogin","expires_in":900,"interval":1}"#,
            ));
        }
        if req.url.contains("/oauth2/v2.0/token") {
            return Ok(json_http(
                200,
                &format!(r#"{{"access_token":"{ACCESS_TOKEN}","token_type":"Bearer"}}"#),
            ));
        }
        Ok(json_http(404, "{}"))
    }));

    let mut answers: HashMap<&str, &str> = HashMap::new();
    answers.insert(
        "/v1.0/me/onenote/notebooks",
        r#"{"value":[{"id":"nb1","displayName":"Studia"},{"id":"nb2","displayName":"Prywatne"}]}"#,
    );
    answers.insert(
        "/v1.0/me/onenote/notebooks/nb1/sections",
        r#"{"value":[{"id":"s1","displayName":"Fizyka"}]}"#,
    );
    answers.insert(
        "/v1.0/me/onenote/notebooks/nb1/sectionGroups",
        r#"{"value":[]}"#,
    );
    answers.insert(
        "/v1.0/me/onenote/sections/s1/pages",
        r#"{"value":[{"id":"p1","title":"Wykład 1: kinematyka","level":0,"order":0}]}"#,
    );
    answers.insert(
        "/v1.0/me/onenote/pages/p1/content",
        "<html><body><p data-tag=\"to-do\">Powtórzyć wzory</p><p>v = s / t</p></body></html>",
    );

    let transport = FakeTransport::new(move |req| {
        let path = req
            .url
            .strip_prefix("https://graph.microsoft.com")
            .unwrap_or(&req.url)
            .split('?')
            .next()
            .unwrap_or("");
        if let Some(body) = answers.get(path) {
            TransportResponse::with_status(200, body.as_bytes())
        } else {
            TransportResponse::with_status(404, b"{}")
        }
    });
    let cloud = transport.cloud_host(&loop_, &clock);

    let mut ws = FakeWorkspace::new("OneNote");
    let mut importer = ImportController::new();
    let mut m = MsTodoImport::new(
        Rc::clone(&http) as Rc<dyn Http>,
        cloud,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    m.set_time_unit_ms(1);
    m.set_service(MsService::OneNote);
    m.set_client_id(CLIENT_ID, None);
    m.sign_in();
    pump_mstodo(&mut m, &http, &transport, &loop_);

    assert_eq!(m.state(), MsTodoState::Choosing);
    assert_eq!(m.notebooks().len(), 2);
    assert_eq!(m.checked_notebooks(), 2);
    m.set_notebook_checked("nb2", false);
    assert_eq!(m.checked_notebooks(), 1);
    let _ = m.take_events();

    m.download_notebooks();
    pump_mstodo(&mut m, &http, &transport, &loop_);
    let dl = m
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            MsTodoEvent::Downloaded(dl) => Some(dl),
            _ => None,
        })
        .expect("OneNote download");
    hand_over_download(dl, &mut importer, Some(&ws));
    assert_eq!(importer.state(), ImportState::Ready);
    assert_eq!(importer.effective_id(), "onenote");
    importer.start_import(Some(&mut ws));
    importer.write_to_completion(&mut ws);
    assert_eq!(importer.state(), ImportState::Done);
    let page = ws
        .read_text("Import/OneNote/Studia/Fizyka/Wykład 1 kinematyka.md")
        .unwrap();
    assert!(page.contains("- [ ] Powtórzyć wzory"));
}

#[test]
fn csv_mapping_and_attachments_download() {
    let mut ws = FakeWorkspace::new("CSV");
    let mut c = ImportController::new();
    c.set_input(
        vec![InputFile::new("Książki.csv", BOOKS_CSV.as_bytes().to_vec())],
        "Książki.csv",
        Vec::new(),
        Some(&ws),
    );
    assert_eq!(c.state(), ImportState::Ready);
    assert_eq!(c.effective_id(), "csv");
    assert!(c.csv_mapping().available);
    assert_eq!(c.csv_mapping().attachments, 1);
    let file = c.csv_mapping().file.as_ref().unwrap();
    assert_eq!(file.title_column, "Tytuł");
    assert_eq!(file.separator, ";");
    assert_eq!(file.columns.len(), 4);
    assert_eq!(file.columns[2].type_text, "Number");
    assert!(file.columns[0].is_title);
    assert_eq!(c.csv_title_choices().len(), 5);
    assert_eq!(c.preview().unwrap().pages, 2);

    // Rename column + force text + title template
    c.set_csv_column("Rok", "Rok wydania", "text", Some(&ws));
    c.set_csv_option(
        "titleTemplate",
        CsvOptionValue::Text("{{Autor}} – {{Tytuł}}".to_owned()),
        Some(&ws),
    );
    assert!(c.csv_mapping().customized);
    let updated = c.csv_mapping().file.as_ref().unwrap();
    assert!(updated.sample_page.contains("Rok wydania: \"1834\""));
    assert_eq!(updated.titles[0], "Adam Mickiewicz – Pan Tadeusz");

    // Table mode & reset
    c.set_csv_option("mode", CsvOptionValue::Text("table".to_owned()), Some(&ws));
    assert_eq!(c.preview().unwrap().pages, 1);
    c.reset_csv_mapping(Some(&ws));
    assert!(c.csv_options().is_empty());
    assert_eq!(c.preview().unwrap().pages, 2);

    // Download remote CSV attachment without Authorization header
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let transport = FakeTransport::new(|req| {
        if req.url == "https://dl.example.com/a/okladka.jpg" {
            TransportResponse::with_status(200, b"JPEG")
        } else {
            TransportResponse::with_status(404, b"")
        }
    });
    let mut att = ImportAttachments::new(transport.cloud_host(&loop_, &clock));
    let pending = c.pending_attachments();
    assert_eq!(pending.len(), 1);
    att.download(&pending);
    transport.run_pending();
    loop_.run_all();
    att.poll();
    let (dl_files, dl_warnings) = att
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ImportAttachmentsEvent::Downloaded { files, warnings } => Some((files, warnings)),
            _ => None,
        })
        .expect("attachments downloaded");
    assert_eq!(dl_files.len(), 1);
    assert!(transport.sent()[0].header("Authorization").is_empty());

    c.add_input_files(&dl_files, &dl_warnings, Some(&ws));
    assert_eq!(c.csv_mapping().downloaded_attachments, 1);
    assert!(c.pending_attachments().is_empty());

    c.start_import(Some(&mut ws));
    c.write_to_completion(&mut ws);
    assert_eq!(c.state(), ImportState::Done);
    let page = ws.read_text("Import/CSV/Pan Tadeusz.md").unwrap();
    assert!(page.contains("![[assets/CSV/okladka.jpg]]"));
    assert!(ws.exists("assets/CSV/okladka.jpg"));
}

#[test]
fn token_import_todoist_airtable_and_failures() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();

    // Todoist happy path
    {
        let transport = FakeTransport::new(|req| {
            if req.url == "https://api.todoist.com/api/v1/sync" {
                let body = r#"{"sync_token":"x","projects":[{"id":"p","name":"Dom"}],"items":[{"id":"i","project_id":"p","content":"Wynieść śmieci","due":{"date":"2026-11-21","string":"every saturday","is_recurring":true}}]}"#;
                TransportResponse::with_status(200, body.as_bytes())
            } else {
                TransportResponse::with_status(404, b"")
            }
        });
        let mut ws = FakeWorkspace::new("Todoist");
        let mut importer = ImportController::new();
        let mut t = TokenImport::new(transport.cloud_host(&loop_, &clock));
        t.set_time_unit_ms(1);
        t.set_service(TokenService::Todoist);
        let secret_token = "0123456789abcdef0123456789abcdef01234567";
        t.set_token(secret_token);
        t.connect_service();
        assert_eq!(t.state(), TokenImportState::Downloading);
        transport.run_pending();
        loop_.run_all();
        t.poll();
        assert!(t.token().is_empty()); // forgotten after download
        let dl = t
            .take_events()
            .into_iter()
            .find_map(|e| match e {
                TokenImportEvent::Downloaded(d) => Some(d),
                _ => None,
            })
            .expect("todoist download");
        hand_over_download(dl, &mut importer, Some(&ws));
        assert_eq!(importer.effective_id(), "todoist");
        importer.start_import(Some(&mut ws));
        importer.write_to_completion(&mut ws);
        assert_eq!(
            ws.read_text("Import/Todoist/Dom.md").as_deref(),
            Some(
                "---\nsource: Todoist\n---\n- [ ] Wynieść śmieci 📅 2026-11-21 🔁 every week on Saturday\n"
            )
        );
        for p in ws.files() {
            assert!(!ws.read_text(&p).unwrap_or_default().contains(secret_token));
        }
    }

    // Airtable base/table selection & download
    {
        let transport = FakeTransport::new(|req| {
            if req.url == "https://api.airtable.com/v0/meta/bases" {
                TransportResponse::with_status(200, br#"{"bases":[{"id":"appA","name":"Biuro"}]}"#)
            } else if req.url == "https://api.airtable.com/v0/meta/bases/appA/tables" {
                let body = r#"{"tables":[{"id":"tbl1","name":"Klienci","primaryFieldId":"f1","fields":[{"id":"f1","name":"Firma","type":"singleLineText"},{"id":"f2","name":"Aktywny","type":"checkbox"}]},{"id":"tbl2","name":"Inne","primaryFieldId":"f9","fields":[]}]}"#;
                TransportResponse::with_status(200, body.as_bytes())
            } else if req.url == "https://api.airtable.com/v0/appA/tbl1?pageSize=100" {
                let body = r#"{"records":[{"id":"r1","fields":{"Firma":"Żabka sp. z o.o.","Aktywny":true}}]}"#;
                TransportResponse::with_status(200, body.as_bytes())
            } else {
                TransportResponse::with_status(404, b"{}")
            }
        });
        let mut ws = FakeWorkspace::new("Airtable");
        let mut importer = ImportController::new();
        let mut t = TokenImport::new(transport.cloud_host(&loop_, &clock));
        t.set_time_unit_ms(1);
        t.set_service(TokenService::Airtable);
        t.set_token("patABC.secret");
        t.connect_service();
        for _ in 0..8 {
            transport.run_pending();
            loop_.run_all();
            t.poll();
        }
        assert_eq!(t.state(), TokenImportState::Choosing);
        assert_eq!(t.base_id(), "appA"); // single base auto-selected
        assert_eq!(t.tables().len(), 2);
        assert_eq!(t.checked_tables(), 2);
        t.set_table_checked("tbl2", false);
        assert_eq!(t.checked_tables(), 1);
        let _ = t.take_events();

        t.download();
        for _ in 0..8 {
            transport.run_pending();
            loop_.run_all();
            t.poll();
        }
        assert!(transport.sent().iter().all(|r| !r.url.contains("tbl2")));
        let dl = t
            .take_events()
            .into_iter()
            .find_map(|e| match e {
                TokenImportEvent::Downloaded(d) => Some(d),
                _ => None,
            })
            .expect("airtable download");
        hand_over_download(dl, &mut importer, Some(&ws));
        assert_eq!(importer.effective_id(), "airtable");
        importer.start_import(Some(&mut ws));
        importer.write_to_completion(&mut ws);
        let page = ws.read_text("Import/Airtable/Żabka sp. z o.o.md").unwrap();
        assert!(page.contains("Aktywny: true"));
    }

    // Missing token & 401 failure (token never leaked)
    {
        let transport = FakeTransport::new(|_| TransportResponse::with_status(401, b"{}"));
        let mut t = TokenImport::new(transport.cloud_host(&loop_, &clock));
        t.connect_service();
        assert_eq!(t.error_code(), "no-token");
        t.set_token("zly-tajny-token");
        t.connect_service();
        transport.run_pending();
        loop_.run_all();
        t.poll();
        assert_eq!(t.state(), TokenImportState::Error);
        assert_eq!(t.error_code(), "unauthorized");
        assert!(!t.error_text().contains("zly-tajny-token"));
    }
}

/// The Sync API's answer of an account that joined on 2026-09-01: at the fixed clock
/// (2026-10-27T09:00:00Z) its completed tasks are one window of 12 weeks or less.
const TODOIST_SYNC_JOINED: &str = r#"{"sync_token":"x","user":{"email":"ola@example.com","joined_at":"2026-09-01T00:00:00Z"},"projects":[{"id":"p","name":"Dom"}],"items":[{"id":"i","project_id":"p","content":"Wynieść śmieci","due":{"date":"2026-11-21","string":"every saturday","is_recurring":true}}]}"#;
const TODOIST_DONE_URL: &str = "https://api.todoist.com/api/v1/tasks/completed/by_completion_date?since=2026-09-01T00:00:00Z&until=2026-10-27T09:00:01Z&limit=200";

/// Runs a Todoist token import against `transport` to its hand-over and writes the pages.
fn todoist_import(
    transport: &Rc<FakeTransport>,
    loop_: &ManualLoop,
    clock: &Arc<FixedClock>,
) -> (FakeWorkspace, Vec<String>) {
    let mut ws = FakeWorkspace::new("Todoist");
    let mut importer = ImportController::new();
    let mut t = TokenImport::new(transport.cloud_host(loop_, clock));
    t.set_time_unit_ms(1);
    t.set_service(TokenService::Todoist);
    t.set_token("todoist-secret-token-0123456789");
    t.connect_service();
    let mut downloaded = None;
    for _ in 0..64 {
        if downloaded.is_some() {
            break;
        }
        transport.run_pending();
        loop_.run_all();
        t.poll();
        for e in t.take_events() {
            if let TokenImportEvent::Downloaded(d) = e {
                downloaded = Some(d);
            }
        }
    }
    assert_eq!(t.state(), TokenImportState::Idle, "{}", t.error_text());
    let dl = downloaded.expect("todoist download");
    let warnings = dl.warnings.clone();
    hand_over_download(dl, &mut importer, Some(&ws));
    assert_eq!(importer.effective_id(), "todoist");
    importer.start_import(Some(&mut ws));
    importer.write_to_completion(&mut ws);
    assert_eq!(importer.state(), ImportState::Done);
    (ws, warnings)
}

#[test]
fn token_import_todoist_completed_tasks_become_done_tasks_with_dates() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let transport = FakeTransport::new(|req| {
        let body: &str = if req.url == "https://api.todoist.com/api/v1/sync" {
            TODOIST_SYNC_JOINED
        } else if req.url == "https://api.todoist.com/api/v1/projects/archived?limit=200" {
            r#"{"results":[{"id":"arch","name":"Przeprowadzka","is_archived":true}],"next_cursor":null}"#
        } else if req.url == TODOIST_DONE_URL {
            r#"{"items":[{"id":"d1","project_id":"p","content":"Umyć okna — ąćęłńóśźż","completed_at":"2026-10-20T12:00:00.000000Z"}],"next_cursor":"strona.2"}"#
        } else if req.url == format!("{TODOIST_DONE_URL}&cursor=strona.2") {
            r#"{"items":[{"id":"d2","project_id":"arch","content":"Spakować książki","completed_at":"2026-09-15T12:30:00Z"}]}"#
        } else {
            return TransportResponse::with_status(404, b"");
        };
        TransportResponse::with_status(200, body.as_bytes())
    });
    let (ws, warnings) = todoist_import(&transport, &loop_, &clock);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        ws.read_text("Import/Todoist/Dom.md").as_deref(),
        Some(
            "---\nsource: Todoist\n---\n- [ ] Wynieść śmieci 📅 2026-11-21 🔁 every week on Saturday\n- [x] Umyć okna — ąćęłńóśźż ✅ 2026-10-20\n"
        )
    );
    // The completed task of an archived project gets that project's page.
    assert_eq!(
        ws.read_text("Import/Todoist/Przeprowadzka.md").as_deref(),
        Some("---\nsource: Todoist\n---\n- [x] Spakować książki ✅ 2026-09-15\n")
    );
    for p in ws.files() {
        let text = ws.read_text(&p).unwrap_or_default();
        assert!(!text.contains("todoist-secret-token"));
        assert!(!text.contains("ola@example.com"));
    }
    assert!(
        transport
            .sent()
            .iter()
            .all(|r| r.header("Authorization") == "Bearer todoist-secret-token-0123456789")
    );
}

#[test]
fn token_import_todoist_completed_endpoint_failure_is_a_warning() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let transport = FakeTransport::new(|req| {
        if req.url == "https://api.todoist.com/api/v1/sync" {
            TransportResponse::with_status(200, TODOIST_SYNC_JOINED.as_bytes())
        } else if req.url.contains("/projects/archived") {
            TransportResponse::with_status(200, br#"{"results":[]}"#)
        } else {
            TransportResponse::with_status(500, b"Internal Server Error")
        }
    });
    let (ws, warnings) = todoist_import(&transport, &loop_, &clock);
    assert_eq!(
        ws.read_text("Import/Todoist/Dom.md").as_deref(),
        Some(
            "---\nsource: Todoist\n---\n- [ ] Wynieść śmieci 📅 2026-11-21 🔁 every week on Saturday\n"
        )
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("completed tasks could not be downloaded"),
        "{warnings:?}"
    );
    let sent: Vec<String> = transport.sent().iter().map(|r| r.url.clone()).collect();
    assert!(sent.iter().any(|u| u == TODOIST_DONE_URL), "{sent:?}");
}

#[test]
fn token_import_todoist_completed_task_comments_are_written_under_the_task() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let comments = "https://api.todoist.com/api/v1/comments?task_id=d1&limit=200";
    let transport = FakeTransport::new(move |req| {
        let body: &str = if req.url == "https://api.todoist.com/api/v1/sync" {
            // The active task's comment comes with the Sync API.
            r#"{"sync_token":"x","user":{"joined_at":"2026-09-01T00:00:00Z"},"projects":[{"id":"p","name":"Dom"}],"items":[{"id":"i","project_id":"p","content":"Wynieść śmieci"}],"notes":[{"id":"n1","item_id":"i","content":"Worki w szafce"}]}"#
        } else if req.url == "https://api.todoist.com/api/v1/projects/archived?limit=200" {
            r#"{"results":[]}"#
        } else if req.url == TODOIST_DONE_URL {
            r#"{"items":[{"id":"d1","project_id":"p","content":"Umyć okna","completed_at":"2026-10-20T12:00:00Z","note_count":2},{"id":"d2","project_id":"p","content":"Podlać kwiaty","completed_at":"2026-10-19T12:00:00Z","note_count":0}]}"#
        } else if req.url == comments {
            r#"{"results":[{"id":"k1","item_id":"d1","content":"Szyby lśnią — ąćęłńóśźż","posted_at":"2026-10-20T12:05:00Z"},{"id":"n1","item_id":"i","content":"Worki w szafce"}],"next_cursor":"kom.2"}"#
        } else if req.url == format!("{comments}&cursor=kom.2") {
            r#"{"results":[{"id":"k2","content":"Żaluzje też","posted_at":"2026-10-20T12:06:00Z"}],"next_cursor":null}"#
        } else {
            return TransportResponse::with_status(404, b"");
        };
        TransportResponse::with_status(200, body.as_bytes())
    });
    let (ws, warnings) = todoist_import(&transport, &loop_, &clock);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        ws.read_text("Import/Todoist/Dom.md").as_deref(),
        Some(
            "---\nsource: Todoist\n---\n- [ ] Wynieść śmieci\n  - Worki w szafce\n- [x] Umyć okna ✅ 2026-10-20\n  - Szyby lśnią — ąćęłńóśźż\n  - Żaluzje też\n- [x] Podlać kwiaty ✅ 2026-10-19\n"
        )
    );
    let sent: Vec<String> = transport.sent().iter().map(|r| r.url.clone()).collect();
    assert!(!sent.iter().any(|u| u.contains("task_id=d2")), "{sent:?}");
    assert!(!sent.iter().any(|u| u.contains("task_id=i")), "{sent:?}");
}

#[test]
fn token_import_todoist_completed_task_comment_failure_is_a_warning() {
    let clock = fixed_clock();
    let loop_ = ManualLoop::new();
    let transport = FakeTransport::new(|req| {
        if req.url == "https://api.todoist.com/api/v1/sync" {
            TransportResponse::with_status(200, TODOIST_SYNC_JOINED.as_bytes())
        } else if req.url.contains("/projects/archived") {
            TransportResponse::with_status(200, br#"{"results":[]}"#)
        } else if req.url == TODOIST_DONE_URL {
            TransportResponse::with_status(
                200,
                r#"{"items":[{"id":"d1","project_id":"p","content":"Umyć okna — ąćęłńóśźż","completed_at":"2026-10-20T12:00:00Z","note_count":1}]}"#.as_bytes(),
            )
        } else {
            TransportResponse::with_status(503, b"Service Unavailable")
        }
    });
    let (ws, warnings) = todoist_import(&transport, &loop_, &clock);
    assert_eq!(
        ws.read_text("Import/Todoist/Dom.md").as_deref(),
        Some(
            "---\nsource: Todoist\n---\n- [ ] Wynieść śmieci 📅 2026-11-21 🔁 every week on Saturday\n- [x] Umyć okna — ąćęłńóśźż ✅ 2026-10-20\n"
        )
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("comments of completed tasks could not be downloaded"),
        "{warnings:?}"
    );
}
