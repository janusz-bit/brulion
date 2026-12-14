//! Port of `tst_codeprojects.cpp` tests for `t3.json` config, config watching/polling,
//! script merging, `CodeScriptsModel`, project list/pins/order/icons/defaults/storage, scratch
//! projects, and thread file drops.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_projects::testing::{FakeLauncher, FakeProjectsFs};
use brulion_app_projects::{
    CodeProjects, CodeProjectsEvent, CodeScriptsModel, Launcher, MAX_CONFIG_BYTES, MAX_SCRIPTS,
    ProjectsFs, SCRATCH_ID, Script, file_url_from_local_path, merge_scripts, parse_config,
    preview_url_of,
};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Exit, Output};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};

fn make_projects() -> (CodeProjects, Arc<FakeProjectsFs>, Rc<FixedClock>) {
    let fs = Arc::new(FakeProjectsFs::new());
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 7).at(10, 0, 0, 0),
        1_796_637_600_000,
    ));
    let spawner = Rc::new(FakeSpawner::new(|_| Output {
        exit: Exit::Code(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    }));
    let launcher = Rc::new(FakeLauncher::new());
    let projects = CodeProjects::new(
        fs.clone(),
        clock.clone(),
        spawner,
        Some(launcher as Rc<dyn Launcher>),
    );
    (projects, fs, clock)
}

#[test]
fn parse_config_rows() {
    let fs = FakeProjectsFs::new();
    let folder = "/tmp/projekt";
    fs.mkdir(folder);

    type Row<'a> = (&'a str, &'a [u8], &'a str, &'a [&'a str], &'a str, usize);
    let too_large = vec![b' '; MAX_CONFIG_BYTES + 1];
    let rows: &[Row<'_>] = &[
        (
            "T3 Code's example",
            r#"{"$schema":"https:\/\/t3.codes\/schema\/t3.json","iconPath":"logo.png","defaultThreadEnvMode":"worktree","worktreeSubmodules":"top-level","scripts":[{"name":"Setup","command":"pnpm install","icon":"configure","runOnWorktreeCreate":true,"async":false},{"name":"Dev","command":"pnpm dev","icon":"play","previewUrl":"http:\/\/localhost:3000"},{"name":"Testy — kalkulator","command":"ctest -R kalk","icon":"test"}]}"#.as_bytes(),
            "",
            &["Setup", "Dev", "Testy — kalkulator"],
            "worktree",
            1, // logo.png is missing
        ),
        ("empty object", b"{}", "", &[], "", 0),
        ("not JSON", b"{scripts: [}", "not valid JSON", &[], "", 0),
        ("an array", b"[1,2]", "not a JSON object", &[], "", 0),
        ("empty file", b"", "not valid JSON", &[], "", 0),
        ("too large", &too_large, "larger than", &[], "", 0),
        (
            "wrong types",
            br#"{"defaultThreadEnvMode":"cloud","iconPath":7,"scripts":[7, "x", {"name":1,"command":"a"}, {"name":"b"}, {"name":"  ","command":"c"}, {"name":"Ok","command":"make","icon":"rocket","runOnWorktreeCreate":"yes","async":"false"}]}"#,
            "",
            &["Ok"],
            "",
            7,
        ),
        (
            "scripts not a list",
            br#"{"scripts":{"name":"a","command":"b"}}"#,
            "",
            &[],
            "",
            1,
        ),
        (
            "same name twice, letter case aside",
            br#"{"scripts":[{"name":"Test","command":"a"},{"name":"test","command":"b"}]}"#,
            "",
            &["Test"],
            "",
            1,
        ),
        (
            "control characters in a name",
            "{\"scripts\":[{\"name\":\"Zbuduj\\n\\u001b[31m\\u200e ąę\",\"command\":\"make\"}]}"
                .as_bytes(),
            "",
            &["Zbuduj [31m ąę"],
            "",
            0,
        ),
        (
            "local mode",
            br#"{"defaultThreadEnvMode":"local"}"#,
            "",
            &[],
            "local",
            0,
        ),
    ];

    for &(label, json, error, names, mode, warnings) in rows {
        let c = parse_config(json, folder, &fs);
        assert!(c.found, "{label}");
        if error.is_empty() {
            assert!(c.error.is_empty(), "{label}: unexpected error {}", c.error);
        } else {
            assert!(
                c.error.contains(error),
                "{label}: expected error containing {error:?}, got {:?}",
                c.error
            );
        }
        let read: Vec<&str> = c.scripts.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(read, names, "{label}");
        assert_eq!(c.default_thread_env_mode, mode, "{label}");
        assert_eq!(
            c.warnings.len(),
            warnings,
            "{label}: warnings = {:?}",
            c.warnings
        );
    }
}

#[test]
fn parse_config_fields_and_limits() {
    let fs = FakeProjectsFs::new();
    let folder = "/tmp/pola";
    fs.write("/tmp/pola/assets/logo.png", b"png");
    let c = parse_config(
        br#"{"iconPath":"assets/../assets/logo.png","scripts":[
            {"name":"Setup","command":"pnpm install\n  && pnpm build","icon":"configure","runOnWorktreeCreate":true,"async":false},
            {"name":"Watch","command":"pnpm watch","runOnWorktreeCreate":true},
            {"name":"Lint","command":"eslint .","icon":"lint","async":false}]}"#,
        folder,
        &fs,
    );
    assert_eq!(c.icon_path, "/tmp/pola/assets/logo.png");
    assert_eq!(c.scripts.len(), 3);
    assert_eq!(c.scripts[0].command, "pnpm install\n  && pnpm build");
    assert_eq!(c.scripts[0].icon, "configure");
    assert!(c.scripts[0].on_worktree && c.scripts[0].wait);
    assert!(c.scripts[1].on_worktree && !c.scripts[1].wait);
    assert_eq!(c.scripts[1].icon, "play");
    assert!(!c.scripts[2].on_worktree && !c.scripts[2].wait);

    // At most 50 scripts kept.
    let mut many = Vec::new();
    for i in 0..60 {
        let mut o = Object::new();
        o.insert("name", format!("Skrypt {i}"));
        o.insert("command", format!("echo {i}"));
        many.push(Value::Object(o));
    }
    let mut root = Object::new();
    root.insert("scripts", Value::Array(many));
    let big = parse_config(
        to_json(&Value::Object(root), JsonFormat::Compact).as_bytes(),
        folder,
        &fs,
    );
    assert_eq!(big.scripts.len(), MAX_SCRIPTS);
    assert_eq!(big.warnings.len(), 1);

    // A command longer than 4000 characters is omitted.
    let long_cmd = "x".repeat(4001);
    let long_json = format!(r#"{{"scripts":[{{"name":"a","command":"{long_cmd}"}}]}}"#);
    assert!(
        parse_config(long_json.as_bytes(), folder, &fs)
            .scripts
            .is_empty()
    );
}

#[test]
fn parse_config_settle_and_preview() {
    let fs = FakeProjectsFs::new();
    let json = r#"{"scripts":[
        {"name":"Dev","command":"pnpm dev","previewUrl":"http://localhost:3000","autoOpenPreview":true,"stopOnSettle":true},
        {"name":"Sprzątanie","command":"cargo clean","icon":"build","runOnSettle":true},
        {"name":"Zły","command":"x","previewUrl":"javascript:alert(1)","autoOpenPreview":true},
        {"name":"Plik","command":"y","previewUrl":"file:///etc/passwd"},
        {"name":"Tekst","command":"z","stopOnSettle":"tak","runOnSettle":1,"previewUrl":"https://żółw.example/ścieżka"}
    ]}"#;
    let c = parse_config(json.as_bytes(), "/tmp/osiadanie", &fs);
    assert_eq!(c.scripts.len(), 5);
    assert!(c.scripts[0].stop_on_settle && !c.scripts[0].run_on_settle);
    assert_eq!(c.scripts[0].preview_url, "http://localhost:3000");
    assert!(c.scripts[0].auto_open_preview);
    assert!(c.scripts[1].run_on_settle && !c.scripts[1].stop_on_settle);
    assert!(c.scripts[1].preview_url.is_empty() && !c.scripts[1].auto_open_preview);
    assert!(c.scripts[2].preview_url.is_empty() && !c.scripts[2].auto_open_preview);
    assert!(c.scripts[3].preview_url.is_empty());
    assert!(!c.scripts[4].stop_on_settle && !c.scripts[4].run_on_settle);
    assert!(c.scripts[4].preview_url.starts_with("https://"));
    assert_eq!(c.warnings.len(), 2);
}

#[test]
fn preview_url_of_rows() {
    let rows = [
        ("http://localhost:5173/", "http://localhost:5173/"),
        ("  https://example.com/a?b=1  ", "https://example.com/a?b=1"),
        ("HTTP://127.0.0.1:8080", "http://127.0.0.1:8080"),
        ("http://", ""),
        ("http:///empty-host", ""),
        ("localhost:3000", ""),
        ("javascript:alert(1)", ""),
        ("file:///etc/passwd", ""),
        ("data:text/html,<script>alert(1)</script>", ""),
        ("tauri://localhost", ""),
        ("asset://localhost/secret", ""),
        ("http://127.0.0.1:3000/\r\n", ""),
        ("http://127.0.0.1:3000/\nfoo", ""),
        ("http://127.0.0.1:3000\0", ""),
        ("http://127.0.0.1:3000/\t", ""),
        ("http://tauri.localhost/", ""),
        ("https://ipc.localhost/rpc", ""),
        ("http://asset.localhost/vault/note.md", ""),
        ("", ""),
    ];
    for (input, expected) in rows {
        assert_eq!(preview_url_of(input), expected, "input = {input:?}");
    }
}

#[test]
fn icon_path_rows() {
    let fs = FakeProjectsFs::new();
    let folder = "/tmp/ikony";
    fs.write("/tmp/ikony/ikona.svg", b"<svg/>");
    fs.write("/tmp/ikony/docs/logo żółw.png", b"png");
    fs.write("/tmp/ikony/README.md", b"# x");
    fs.mkdir("/tmp/ikony/docs.png");
    fs.write("/tmp/poza.png", b"png");
    fs.add_symlink("/tmp/ikony/link.png", "/tmp/poza.png");

    let rows = [
        ("ikona.svg", true),
        ("docs/logo żółw.png", true),
        ("/etc/passwd.png", false),
        ("../poza.png", false),
        ("brak.png", false),
        ("README.md", false),
        ("docs.png", false),
        ("link.png", false),
    ];
    for (icon, kept) in rows {
        let mut o = Object::new();
        o.insert("iconPath", icon);
        let c = parse_config(
            to_json(&Value::Object(o), JsonFormat::Compact).as_bytes(),
            folder,
            &fs,
        );
        assert_eq!(!c.icon_path.is_empty(), kept, "icon = {icon:?}");
        assert_eq!(c.warnings.len(), usize::from(!kept), "icon = {icon:?}");
        if kept {
            assert!(c.icon_path.starts_with("/tmp/ikony/"));
        }
    }
}

#[test]
fn drop_on_thread() {
    let (projects, _fs, _clock) = make_projects();
    let thread = "AI/2026-11-28 Rabat.md";
    let root = "/tmp/sklep";
    let picture = "/tmp/żółw.png";
    let file_url = file_url_from_local_path("/tmp/sklep/src/a.cpp");
    let pic_url = file_url_from_local_path(picture);

    projects.drop_on_thread(
        thread,
        root,
        &[&file_url, &pic_url, "https://example.com/x.png"],
    );
    let events = projects.take_events();
    assert_eq!(
        events,
        vec![CodeProjectsEvent::ThreadDropped {
            path: thread.to_owned()
        }]
    );
    assert!(projects.has_thread_drop(thread));
    assert_eq!(projects.take_drop_pictures(thread), vec![pic_url]);
    assert!(projects.take_drop_pictures(thread).is_empty());
    assert_eq!(projects.take_drop_text(thread), "@src/a.cpp");
    assert!(!projects.has_thread_drop(thread));
    assert!(projects.take_drop_text(thread).is_empty());

    // Non-local URLs or empty thread path are ignored.
    projects.drop_on_thread(thread, "/x", &["https://example.com/a"]);
    projects.drop_on_thread("", root, &[&file_url]);
    assert!(projects.take_events().is_empty());
    assert!(!projects.has_thread_drop(thread));
}

#[test]
fn scratch_project() {
    let (projects, fs, _clock) = make_projects();
    projects.set_scratch_root("/tmp/brudnopis");
    assert!(projects.contains(SCRATCH_ID));
    assert!(CodeProjects::is_scratch(SCRATCH_ID));
    assert_eq!(projects.folder_of(SCRATCH_ID), "/tmp/brudnopis");
    assert!(!projects.name_of(SCRATCH_ID).is_empty());
    assert_eq!(projects.new_thread_env(SCRATCH_ID), "worktree");
    let list = projects.list();
    assert_eq!(list.last().unwrap().id, SCRATCH_ID);
    assert!(list.last().unwrap().scratch);
    assert_eq!(projects.count(), 0);

    // A real folder named "scratch" gets a distinct project id.
    fs.mkdir("/tmp/x/scratch");
    let named = projects.add("/tmp/x/scratch");
    assert!(!named.is_empty() && named != SCRATCH_ID);
    assert!(!CodeProjects::is_scratch(&named));

    // Creating scratch folders: date + slug, incrementing -2, and fallback -thread.
    assert!(projects.create_worktree(SCRATCH_ID, "Szkic żółwia!", ""));
    projects.poll();
    let ev1 = projects.take_events();
    let first = match ev1.last().unwrap() {
        CodeProjectsEvent::WorktreeCreated {
            project,
            folder,
            branch,
            error,
        } => {
            assert_eq!(project, SCRATCH_ID);
            assert!(branch.is_empty());
            assert!(error.is_empty());
            folder.clone()
        }
        other => panic!("unexpected event: {other:?}"),
    };
    assert!(fs.is_dir(&first));
    assert_eq!(first, "/tmp/brudnopis/2026-12-07-szkic-zolwia");

    assert!(projects.create_worktree(SCRATCH_ID, "Szkic żółwia!", ""));
    projects.poll();
    let ev2 = projects.take_events();
    match ev2.last().unwrap() {
        CodeProjectsEvent::WorktreeCreated { folder, .. } => {
            assert!(folder.ends_with("-szkic-zolwia-2"));
        }
        other => panic!("unexpected event: {other:?}"),
    }

    assert!(projects.create_worktree(SCRATCH_ID, "!!!", ""));
    projects.poll();
    let ev3 = projects.take_events();
    match ev3.last().unwrap() {
        CodeProjectsEvent::WorktreeCreated { folder, .. } => {
            assert!(folder.ends_with("-thread"));
            assert!(fs.is_dir(folder));
        }
        other => panic!("unexpected event: {other:?}"),
    }
}

#[test]
fn config_in_project_and_watcher() {
    let (projects, fs, _clock) = make_projects();
    let folder = "/tmp/Kalkulator";
    fs.write(
        "/tmp/Kalkulator/t3.json",
        br#"{"defaultThreadEnvMode":"worktree","scripts":[
            {"name":"Setup","command":"npm ci","icon":"configure","runOnWorktreeCreate":true,"async":false},
            {"name":"Testy","command":"npm test","icon":"test"}]}"#,
    );
    let kept = Rc::new(RefCell::new(Vec::<u8>::new()));
    {
        let k1 = Rc::clone(&kept);
        let k2 = Rc::clone(&kept);
        projects.set_storage(
            move || k1.borrow().clone(),
            move |b| *k2.borrow_mut() = b.to_vec(),
        );
    }
    let id = projects.add(folder);
    assert!(!id.is_empty());
    let scripts = projects.scripts(&id);
    assert_eq!(scripts.len(), 2);
    assert_eq!(scripts[0].source, "t3json");
    assert_eq!(scripts[0].icon_name, "sliders-horizontal");
    assert_eq!(projects.setup_scripts(&id).len(), 1);
    assert!(projects.project(&id).unwrap().config);
    assert_eq!(projects.new_thread_env(&id), "worktree");

    // Device script overrides file script case-insensitively; duplicates and blank commands dropped.
    projects.set_scripts(
        &id,
        &[
            Script {
                name: "testy".to_owned(),
                command: "npm test -- --watch=false".to_owned(),
                ..Script::default()
            },
            Script {
                name: "Dev".to_owned(),
                command: "npm run dev".to_owned(),
                ..Script::default()
            },
            Script {
                name: "Dev".to_owned(),
                command: "drugi".to_owned(),
                ..Script::default()
            },
            Script {
                command: "   ".to_owned(),
                ..Script::default()
            },
        ],
    );
    let scripts = projects.scripts(&id);
    assert_eq!(scripts.len(), 3);
    assert_eq!(scripts[0].command, "npm test -- --watch=false");
    assert!(scripts[0].overrides);
    assert_eq!(scripts[0].source, "device");
    assert_eq!(scripts[1].name, "Dev");
    assert_eq!(scripts[2].name, "Setup");

    // Storage holds only device scripts, never t3.json scripts.
    let kept_text = String::from_utf8(kept.borrow().clone()).unwrap();
    assert!(kept_text.contains("npm run dev") && !kept_text.contains("npm ci"));

    // File updated -> watcher + debounce timer reloads it.
    let _ = projects.take_events();
    fs.write(
        "/tmp/Kalkulator/t3.json",
        br#"{"scripts":[{"name":"Lint","command":"eslint .","icon":"lint"}]}"#,
    );
    projects.config_changed("/tmp/Kalkulator/t3.json");
    assert!(projects.config_timer_active());
    projects.fire_config_timer();
    let scripts = projects.scripts(&id);
    assert_eq!(
        scripts.iter().find(|s| s.name == "Lint").unwrap().icon_name,
        "list-checks"
    );
    assert!(scripts.iter().all(|s| s.name != "Setup"));
    assert_eq!(projects.new_thread_env(&id), "local");
    assert!(projects.take_events().contains(&CodeProjectsEvent::Changed));

    // Broken JSON -> error reported, scripts cleared.
    fs.write("/tmp/Kalkulator/t3.json", b"{ zepsuty");
    projects.config_changed("/tmp/Kalkulator/t3.json");
    projects.fire_config_timer();
    assert!(!projects.project(&id).unwrap().config_error.is_empty());
    assert!(projects.scripts(&id).iter().all(|s| s.name != "Lint"));

    // File removed -> error cleared, config false.
    assert!(fs.remove_file("/tmp/Kalkulator/t3.json"));
    projects.config_changed("/tmp/Kalkulator");
    projects.fire_config_timer();
    assert!(projects.project(&id).unwrap().config_error.is_empty());
    assert!(!projects.project(&id).unwrap().config);

    // Recreated -> read again, never overwritten by Brulion.
    let content = br#"{"scripts":[{"name":"Nowy","command":"echo"}]}"#;
    fs.write("/tmp/Kalkulator/t3.json", content);
    projects.config_changed("/tmp/Kalkulator");
    projects.fire_config_timer();
    assert!(projects.scripts(&id).iter().any(|s| s.name == "Nowy"));
    assert_eq!(fs.read("/tmp/Kalkulator/t3.json").unwrap(), content);
}

#[test]
fn config_polled_without_watcher() {
    let (projects, fs, _clock) = make_projects();
    let folder = "/tmp/bez obserwatora";
    fs.write(
        "/tmp/bez obserwatora/t3.json",
        br#"{"scripts":[{"name":"Dev","command":"x"}]}"#,
    );
    projects.set_file_watching(false);
    let id = projects.add(folder);
    assert_eq!(projects.scripts(&id).len(), 1);
    assert_eq!(projects.watched_config_paths(), 0);
    assert!(projects.config_poll_active());

    // Unchanged stamp does not re-read.
    let reads = projects.config_reads();
    projects.poll_configs();
    assert!(!projects.config_timer_active());
    assert_eq!(projects.config_reads(), reads);

    // Changed file detected by polling.
    fs.write(
        "/tmp/bez obserwatora/t3.json",
        br#"{"scripts":[{"name":"Dev","command":"x"},{"name":"Testy","command":"y"}]}"#,
    );
    projects.poll_configs();
    assert!(projects.config_timer_active());
    projects.fire_config_timer();
    assert_eq!(projects.scripts(&id).len(), 2);

    // Removed file detected by polling.
    assert!(fs.remove_file("/tmp/bez obserwatora/t3.json"));
    projects.poll_configs();
    projects.fire_config_timer();
    assert_eq!(projects.scripts(&id).len(), 0);

    // Recreated file detected by polling.
    fs.write(
        "/tmp/bez obserwatora/t3.json",
        br#"{"scripts":[{"name":"Nowy","command":"z"}]}"#,
    );
    projects.poll_configs();
    projects.fire_config_timer();
    assert_eq!(projects.scripts(&id).len(), 1);
}

#[test]
fn merge_and_script_ids() {
    let device = vec![Script {
        name: "Testy".to_owned(),
        command: "a".to_owned(),
        icon: "test".to_owned(),
        ..Script::default()
    }];
    let file = vec![
        Script {
            name: "TESTY".to_owned(),
            command: "b".to_owned(),
            icon: "play".to_owned(),
            ..Script::default()
        },
        Script {
            name: "Build".to_owned(),
            command: "c".to_owned(),
            icon: "build".to_owned(),
            on_worktree: true,
            wait: true,
            ..Script::default()
        },
    ];
    let merged = merge_scripts(&device, &file);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].1, "override");
    assert_eq!(merged[1].0.name, "Build");
    assert_eq!(merged[1].1, "t3json");

    let (projects, fs, _clock) = make_projects();
    fs.mkdir("/tmp/ids");
    let id = projects.add("/tmp/ids");
    projects.set_scripts(
        &id,
        &[
            Script {
                name: "Zbuduj żółwia".to_owned(),
                command: "a".to_owned(),
                ..Script::default()
            },
            Script {
                name: "zbuduj Żółwia!".to_owned(),
                command: "b".to_owned(),
                ..Script::default()
            },
        ],
    );
    let scripts = projects.scripts(&id);
    assert_eq!(scripts[0].id, "zbuduj-zolwia");
    assert_eq!(scripts[1].id, "zbuduj-zolwia-2");

    // Unknown icon -> "play"; wait needs on_worktree.
    projects.set_scripts(
        &id,
        &[Script {
            name: "x".to_owned(),
            command: "y".to_owned(),
            icon: "rakieta".to_owned(),
            wait: true,
            shortcut: "Ctrl+Alt+Y".to_owned(),
            ..Script::default()
        }],
    );
    let s = &projects.scripts(&id)[0];
    assert_eq!(s.icon, "play");
    assert!(!s.wait);
    assert_eq!(s.shortcut, "Ctrl+Alt+Y");

    // Settle and preview options cleaned.
    projects.set_scripts(
        &id,
        &[
            Script {
                name: "Dev".to_owned(),
                command: "pnpm dev".to_owned(),
                stop_on_settle: true,
                preview_url: "http://localhost:3000".to_owned(),
                auto_open_preview: true,
                ..Script::default()
            },
            Script {
                name: "Czyść".to_owned(),
                command: "cargo clean".to_owned(),
                run_on_settle: true,
                preview_url: "ftp://x".to_owned(),
                auto_open_preview: true,
                ..Script::default()
            },
        ],
    );
    let scripts = projects.scripts(&id);
    assert!(scripts[0].stop_on_settle && !scripts[0].run_on_settle);
    assert_eq!(scripts[0].preview_url, "http://localhost:3000");
    assert!(scripts[0].auto_open_preview);
    assert!(scripts[1].run_on_settle && !scripts[1].stop_on_settle);
    assert!(scripts[1].preview_url.is_empty() && !scripts[1].auto_open_preview);

    // Cap at MAX_SCRIPTS.
    let many: Vec<Script> = (0..70)
        .map(|i| Script {
            name: format!("s{i}"),
            command: "echo".to_owned(),
            ..Script::default()
        })
        .collect();
    projects.set_scripts(&id, &many);
    assert_eq!(projects.scripts(&id).len(), MAX_SCRIPTS);
}

#[test]
fn scripts_model_editing_and_overrides() {
    let (projects, fs, _clock) = make_projects();
    let folder = "/tmp/edytor";
    let t3_bytes = br#"{"scripts":[
        {"name":"Setup","command":"npm ci","icon":"configure","runOnWorktreeCreate":true,"async":false},
        {"name":"Lint","command":"eslint .","icon":"lint"}]}"#;
    fs.write("/tmp/edytor/t3.json", t3_bytes);
    let id = projects.add(folder);
    projects.set_scripts(
        &id,
        &[Script {
            name: "Dev".to_owned(),
            command: "npm run dev".to_owned(),
            ..Script::default()
        }],
    );

    let mut m = CodeScriptsModel::new();
    m.set_projects(Some(projects.clone()));
    m.set_project(&id);
    assert_eq!(m.count(), 3);
    assert_eq!(m.row(0).unwrap().script.name, "Dev");
    assert_eq!(m.row(1).unwrap().source(), "t3json");
    assert_eq!(m.row(1).unwrap().icon_name(), "sliders-horizontal");
    assert!(m.row(1).unwrap().script.wait);
    assert!(!m.dirty());
    assert!(!m.remove(1)); // t3.json row cannot be deleted
    assert!(!m.can_move(1, -1));

    // Editing a file row promotes it into a device override at the end of the device section.
    m.set_text(2, "command", "eslint --fix .");
    assert!(m.dirty());
    assert_eq!(m.row(1).unwrap().script.name, "Lint");
    assert_eq!(m.row(1).unwrap().source(), "device");
    assert!(m.row(1).unwrap().overrides);
    assert_eq!(m.row(2).unwrap().script.name, "Setup");

    m.set_flag(2, "wait", false);
    assert_eq!(m.row(2).unwrap().source(), "device");
    assert!(!m.row(2).unwrap().script.wait);
    assert!(m.row(2).unwrap().script.on_worktree);

    // Adding a new row, moving it to the top, checking duplicate name detection.
    assert_eq!(m.add(), Some(3));
    m.set_text(3, "name", "  Zbuduj   żółwia ");
    m.set_text(3, "command", "make żółw");
    m.set_text(3, "icon", "build");
    m.set_text(3, "shortcut", "Ctrl+Alt+Ż");
    assert_eq!(m.row(3).unwrap().script.name, "Zbuduj żółwia");
    assert!(m.move_row(3, -3));
    assert_eq!(m.row(0).unwrap().script.name, "Zbuduj żółwia");
    assert!(!m.can_move(0, -1) && m.can_move(0, 1));
    m.set_text(1, "name", "zbuduj ŻÓŁWIA");
    assert!(m.name_taken(1) && m.name_taken(0));
    m.set_text(1, "name", "Dev");
    assert!(!m.name_taken(1));

    // Waiting requires runOnWorktreeCreate.
    m.set_flag(0, "wait", true);
    assert!(!m.row(0).unwrap().script.wait);
    m.save();
    assert!(!m.dirty());

    let scripts = projects.scripts(&id);
    assert_eq!(scripts.len(), 4);
    assert_eq!(scripts[0].name, "Zbuduj żółwia");
    assert_eq!(scripts[0].icon, "build");
    assert_eq!(scripts[0].shortcut, "Ctrl+Alt+Ż");
    assert_eq!(scripts[2].command, "eslint --fix .");
    assert!(scripts[3].overrides);

    // Removing the Lint override brings back the t3.json Lint row.
    assert!(m.remove(2));
    assert_eq!(m.count(), 4);
    assert_eq!(m.row(3).unwrap().script.name, "Lint");
    assert_eq!(m.row(3).unwrap().source(), "t3json");
    m.save();
    let scripts = projects.scripts(&id);
    let lint = scripts.iter().find(|s| s.name == "Lint").unwrap();
    assert_eq!(lint.command, "eslint .");
    assert_eq!(lint.source, "t3json");

    // Settling and preview options edited and persisted; invalid previewUrl dropped on save.
    m.set_flag(0, "stopOnSettle", true);
    m.set_flag(0, "runOnSettle", true);
    m.set_text(0, "previewUrl", "  http://localhost:5173  ");
    m.set_flag(0, "autoOpenPreview", true);
    m.set_flag(0, "nieznane", true);
    assert!(m.row(0).unwrap().script.stop_on_settle);
    assert!(m.row(0).unwrap().script.run_on_settle);
    assert!(m.row(0).unwrap().script.auto_open_preview);
    assert_eq!(
        m.row(0).unwrap().script.preview_url,
        "http://localhost:5173"
    );
    m.set_flag(0, "runOnSettle", false);
    m.save();
    let first = &projects.scripts(&id)[0];
    assert!(first.stop_on_settle && !first.run_on_settle);
    assert_eq!(first.preview_url, "http://localhost:5173");
    assert!(first.auto_open_preview);

    m.set_text(0, "previewUrl", "localhost");
    m.save();
    let first = &projects.scripts(&id)[0];
    assert!(first.preview_url.is_empty() && !first.auto_open_preview);
    // t3.json was never modified.
    assert_eq!(fs.read("/tmp/edytor/t3.json").unwrap(), t3_bytes);
}

#[test]
fn projects_list_pins_order_icons_defaults_and_storage() {
    let kept = Rc::new(RefCell::new(Vec::<u8>::new()));
    let (projects, fs, _clock) = make_projects();
    {
        let k1 = Rc::clone(&kept);
        let k2 = Rc::clone(&kept);
        projects.set_storage(
            move || k1.borrow().clone(),
            move |b| *k2.borrow_mut() = b.to_vec(),
        );
    }
    let mut ids = Vec::new();
    for (i, name) in ["Ala", "Bolek", "Celina", "Darek"].iter().enumerate() {
        let folder = format!("/tmp/{}-{name}", i + 1);
        fs.mkdir(&folder);
        ids.push(projects.add(&folder));
    }
    let order = |p: &CodeProjects| -> Vec<String> {
        p.list()
            .into_iter()
            .filter(|r| !r.scratch)
            .map(|r| r.name.split_once('-').unwrap().1.to_owned())
            .collect()
    };
    assert_eq!(order(&projects), vec!["Ala", "Bolek", "Celina", "Darek"]);

    // Pinned projects sort first.
    projects.set_pinned(&ids[2], true);
    assert_eq!(order(&projects), vec!["Celina", "Ala", "Bolek", "Darek"]);

    // Moves stay clamped within pinned / unpinned sections.
    projects.move_project(&ids[3], 0);
    assert_eq!(order(&projects), vec!["Celina", "Darek", "Ala", "Bolek"]);
    projects.move_project(&ids[2], 3);
    assert_eq!(order(&projects), vec!["Celina", "Darek", "Ala", "Bolek"]);
    projects.move_project(&ids[0], 3);
    assert_eq!(order(&projects), vec!["Celina", "Darek", "Bolek", "Ala"]);
    projects.set_pinned(&ids[2], false);
    assert_eq!(order(&projects), vec!["Celina", "Darek", "Bolek", "Ala"]);

    // Single-grapheme icons.
    projects.set_icon(&ids[0], " 🦊 lis");
    assert_eq!(projects.project(&ids[0]).unwrap().icon, "🦊");
    projects.set_icon(&ids[1], "👩‍💻x");
    assert_eq!(projects.project(&ids[1]).unwrap().icon, "👩‍💻");
    projects.set_icon(&ids[2], "\u{001b}ż");
    assert_eq!(projects.project(&ids[2]).unwrap().icon, "");
    projects.set_icon(&ids[3], "Ż");
    assert_eq!(projects.project(&ids[3]).unwrap().icon, "Ż");

    // Defaults for new threads.
    projects.set_defaults(&ids[0], "acp:codex", "worktree");
    projects.set_defaults(&ids[1], "", "chmura");
    assert_eq!(projects.project(&ids[0]).unwrap().agent, "acp:codex");
    assert_eq!(projects.new_thread_env(&ids[0]), "worktree");
    assert_eq!(projects.new_thread_env(&ids[1]), "local");
    projects.set_new_thread_env_default("worktree");
    assert_eq!(projects.new_thread_env(&ids[1]), "worktree");
    projects.set_defaults(&ids[1], "", "local");
    assert_eq!(projects.new_thread_env(&ids[1]), "local");

    // Device settings.
    projects.set_branch_prefix("ala/");
    projects.set_branch_prefix("zła nazwa");
    assert_eq!(projects.branch_prefix(), "ala/");
    projects.set_deleted_worktrees("delete");
    projects.set_thread_sort("created");
    projects.set_deleted_worktrees("cokolwiek");
    assert_eq!(projects.deleted_worktrees(), "ask");
    projects.set_deleted_worktrees("keep");

    // Reload into a fresh instance from persisted JSON.
    let (again, _fs2, _clock2) = make_projects();
    {
        let k1 = Rc::clone(&kept);
        again.set_storage(move || k1.borrow().clone(), |_| {});
    }
    let list = again.list();
    assert_eq!(list[0].name.split_once('-').unwrap().1, "Celina");
    assert_eq!(list[3].icon, "🦊");
    assert_eq!(again.branch_prefix(), "ala/");
    assert_eq!(again.deleted_worktrees(), "keep");
    assert_eq!(again.thread_sort(), "created");
    assert_eq!(again.new_thread_env_default(), "worktree");
    let id = list[3].id.clone();
    assert_eq!(again.project(&id).unwrap().agent, "acp:codex");
    let wt = again.worktree_for(&id, "Napraw błąd").unwrap();
    assert!(wt.branch.starts_with("ala/napraw-blad"));
    assert_eq!(again.project_of_folder(&wt.folder), id);
    assert_eq!(
        again.project_of_folder(&format!("{}/", again.folder_of(&id))),
        id
    );
    assert!(again.project_of_folder("/tmp").is_empty());

    // Broken stored JSON falls back to defaults.
    again.set_storage(
        || {
            r#"{"projects":[{"id":"a","path":"/a","pinned":"tak","icon":7,"env":"chmura","scripts":[{"name":"x"},{"command":"y","icon":"zły"}]}],"branchPrefix":"a b","deletedWorktrees":3,"threadSort":"losowo"}"#.as_bytes().to_vec()
        },
        |_| {},
    );
    assert_eq!(again.count(), 1);
    assert_eq!(again.branch_prefix(), "brulion/");
    assert_eq!(again.deleted_worktrees(), "ask");
    assert_eq!(again.thread_sort(), "activity");
    assert!(!again.project("a").unwrap().pinned);
    assert_eq!(again.scripts("a").len(), 1);
    assert_eq!(again.scripts("a")[0].icon, "play");
}
