//! Parity table between the Habits view (`brulion-app-shell` `study.rs`) and the built-in
//! `nawyki.wasm` plugin (`brulion-cli habit set` / `list` and the extension views) over the same
//! notebooks, with CRLF (`\r\n`) and Polish names (`ąćęłńóśźż`).

mod habit_harness;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_shell::{AppShell, HabitScheduleKind, PlatformKind, ShellConfig, UiLanguage};
use brulion_extensions::notebookhost::{DryWrite, NotebookHost, Options as HostOptions};
use brulion_extensions::{Host, Variant, VariantExt, VariantMap, vtext};
use brulion_host::testing::FixedClock;
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::{MemFs, Vault};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, builtin_wasm_plugin};
use habit_harness::{STORE, TODAY, TestVaultClock, find_habit, id_of, put, reopen, rpc, summary};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::json;

/// A standalone in-memory vault driven by `nawyki.wasm` (either live `dry_run: false` or CLI
/// `dry_run: true`, applying `dry_writes` back into the MemFs the same way `brulion-cli` does).
struct PluginVault {
    fs: MemFs,
    today: Date,
    lang: String,
    dry_run: bool,
}

impl PluginVault {
    fn new(files: &[(&str, &str)], today: Date, lang: &str, dry_run: bool) -> Self {
        let fs = MemFs::new();
        assert!(fs.mkdir_p("/vault/journals"));
        for &(path, content) in files {
            put(&fs, path, content);
        }
        Self {
            fs,
            today,
            lang: lang.to_string(),
            dry_run,
        }
    }

    fn read(&self, path: &str) -> Option<String> {
        let bytes = self.fs.file(&format!("/vault/{path}"))?;
        Some(String::from_utf8(bytes).unwrap())
    }

    fn run_command(&mut self, command: &str, args: VariantMap) -> (Variant, Vec<DryWrite>) {
        let mut vault = Vault::new(
            "/vault",
            "/state",
            Arc::new(self.fs.clone()),
            Arc::new(TestVaultClock),
        );
        vault.open().expect("open mem vault");
        let cfg = dialect_config(vault.config());
        let mut index = VaultIndex::new(cfg);
        for stat in vault.markdown_files() {
            if let Some(content) = vault.read_text(&stat.path) {
                index.update(&stat.path, &content);
            }
        }
        vault.take_events();

        let vault = Rc::new(RefCell::new(vault));
        let index = Rc::new(RefCell::new(index));
        let now = self.today.at(12, 0, 0, 0);
        let options = HostOptions {
            now: Some(Rc::new(move || now)),
            language: self.lang.clone(),
            ui_language: self.lang.clone(),
            update_index: !self.dry_run,
            dry_run: self.dry_run,
            ..HostOptions::default()
        };
        let mut raw_host = NotebookHost::new(Rc::clone(&vault), index, options);
        if !self.dry_run {
            let cfg_vault = Rc::clone(&vault);
            raw_host.on_app = Some(Box::new(move |_, operation, args| {
                if operation == "get" {
                    let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                    let cfg = cfg_vault.borrow();
                    let c = cfg.config();
                    return match key.as_str() {
                        "journalsFolder" => Ok(vtext(&c.journals_folder)),
                        "journalFileFormat" => Ok(vtext(&c.journal_file_format)),
                        "journalTemplate" => Ok(vtext(&c.journal_template)),
                        _ => Ok(Variant::Null),
                    };
                }
                Ok(Variant::Null)
            }));
        }
        let host = Rc::new(RefCell::new(raw_host));
        let engine = WasmEngine::new();
        engine
            .start(
                Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                WasmLimits::default(),
            )
            .expect("start wasm engine");
        let plugin = builtin_wasm_plugin("nawyki").expect("built-in nawyki.wasm embedded");
        let loaded = engine.load(&plugin);
        assert!(loaded.ok(), "failed to load nawyki.wasm: {loaded:?}");

        let mut ctx = VariantMap::new();
        ctx.insert("page".into(), vtext(""));
        ctx.insert("selection".into(), vtext(""));
        ctx.insert("args".into(), Variant::Map(args));

        let res = engine.run_command("nawyki", command, &ctx);
        assert!(res.ok(), "nawyki {command} failed: {}", res.error);
        let writes = host.borrow().dry_writes().to_vec();
        if self.dry_run {
            for w in &writes {
                put(&self.fs, &w.path, &w.after);
            }
        }
        (res.value, writes)
    }

    fn set(&mut self, name: &str, state: &str, date: &str) -> (Variant, Vec<DryWrite>) {
        let mut args = VariantMap::new();
        args.insert("name".into(), vtext(name));
        args.insert("state".into(), vtext(state));
        args.insert("date".into(), vtext(date));
        self.run_command("set", args)
    }

    fn list(&mut self, days: i64) -> Variant {
        let mut args = VariantMap::new();
        args.insert("days".into(), Variant::Int(days));
        self.run_command("list", args).0
    }
}

/// A standalone `AppShell` vault on `today` for byte-for-byte comparison with [`PluginVault`].
struct ViewVault {
    shell: AppShell,
    fs: MemFs,
}

impl ViewVault {
    fn new(files: &[(&str, &str)], today: Date, lang: UiLanguage) -> Self {
        let fs = MemFs::new();
        let clock = Arc::new(FixedClock::new(today.at(12, 0, 0, 0), 1_797_530_400_000));
        let mut shell = AppShell::new(
            Arc::new(fs.clone()),
            clock,
            ShellConfig {
                platform: PlatformKind::Linux,
                language: lang,
                time_zone: TimeZone::UTC,
                ..ShellConfig::default()
            },
        );
        rpc(
            &mut shell,
            "vault.create",
            json!({ "name": "Zeszyt", "path": "/vault" }),
        );
        for &(path, content) in files {
            put(&fs, path, content);
        }
        reopen(&mut shell);
        Self { shell, fs }
    }

    fn read(&self, path: &str) -> Option<String> {
        let bytes = self.fs.file(&format!("/vault/{path}"))?;
        Some(String::from_utf8(bytes).unwrap())
    }

    fn log(&mut self, name: &str, date: &str, state: &str) {
        let id = id_of(&mut self.shell, name);
        rpc(
            &mut self.shell,
            "habits.log",
            json!({ "habitId": id, "date": date, "state": state }),
        );
    }

    fn days_by_name(&mut self) -> BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> {
        summary(&mut self.shell)
            .habits
            .into_iter()
            .filter(|h| h.schedule_kind != HabitScheduleKind::Invalid)
            .map(|h| {
                (
                    h.name,
                    (
                        h.completed_dates.into_iter().collect(),
                        h.skipped_dates.into_iter().collect(),
                    ),
                )
            })
            .collect()
    }
}

fn plugin_days_by_name(list: &Variant) -> BTreeMap<String, (BTreeSet<String>, BTreeSet<String>)> {
    let mut out = BTreeMap::new();
    for h in list.get("habits").to_list() {
        if !h.get("valid").to_bool() {
            continue;
        }
        let name = h.get("name").to_qstring();
        let mut done = BTreeSet::new();
        let mut skipped = BTreeSet::new();
        for d in h.get("days").to_list() {
            let date = d.get("date").to_qstring();
            match d.get("state").to_qstring().as_str() {
                "done" => {
                    done.insert(date);
                }
                "skipped" => {
                    skipped.insert(date);
                }
                _ => {}
            }
        }
        out.insert(name, (done, skipped));
    }
    out
}

/// Point 1: A day created from a journal template that lists the habit ticks the template's own
/// line (no second line added); one listing another habit inserts right after it; an unclosed
/// code fence in the template creates no note. Tested with CRLF and Polish names in both live and
/// CLI dry-run modes.
#[test]
fn point_1_template_day_writes_exact_same_bytes_as_view() {
    let settings = json!({
        "journalsFolder": "Dziennik/Dni",
        "journalFileFormat": "yyyy_MM_dd",
        "journalTemplate": "Szablony/Dzień.md",
    })
    .to_string();
    let habits_md =
        "- Ćwiczenia żółć\r\n  habit:: codziennie\r\n- Bieg\r\n  habit:: codziennie\r\n";

    struct Row<'a> {
        label: &'a str,
        template: &'a str,
        day: &'a str,
        expect_refused: bool,
    }

    let rows = [
        Row {
            label: "template lists the habit itself (CRLF + Polish)",
            template: "# Dzień {{date}}\r\n\r\n- [ ] Ćwiczenia żółć #nawyk\r\n- [ ] Bieg #nawyk\r\n- \r\n",
            day: "2026-12-22",
            expect_refused: false,
        },
        Row {
            label: "template lists another habit before prose and empty bullet (CRLF)",
            template: "- [ ] Bieg #nawyk\r\n\r\n## Wpis\r\n- \r\n",
            day: "2026-12-21",
            expect_refused: false,
        },
        Row {
            label: "template has plain heading and empty bullet (CRLF)",
            template: "# Dzień {{date}}\r\n\r\n- \r\n",
            day: "2026-12-20",
            expect_refused: false,
        },
        Row {
            label: "template ends with unclosed fenced code block (CRLF)",
            template: "```\r\n",
            day: "2026-12-22",
            expect_refused: true,
        },
    ];

    for row in rows {
        let files = [
            (".brulion/config.json", settings.as_str()),
            ("Szablony/Dzień.md", row.template),
            ("Nawyki.md", habits_md),
        ];
        let note_path = format!("Dziennik/Dni/{}.md", row.day.replace('-', "_"));

        let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
        view.log("Ćwiczenia żółć", row.day, "done");
        let view_bytes = view.read(&note_path);

        for dry_run in [true, false] {
            let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
            let (res, writes) = plugin.set("Ćwiczenia żółć", "done", row.day);
            if row.expect_refused {
                assert_eq!(
                    res.get("error").to_qstring(),
                    "bad_name",
                    "{} (dry_run={dry_run}): expected refusal, got {res:?}",
                    row.label
                );
                assert!(
                    writes.is_empty(),
                    "{} (dry_run={dry_run}): expected no writes",
                    row.label
                );
                assert_eq!(
                    plugin.read(&note_path),
                    None,
                    "{} (dry_run={dry_run}): must not create note",
                    row.label
                );
                assert_eq!(view_bytes, None, "{}: view must not create note", row.label);
            } else {
                assert_eq!(
                    res.get("error").to_qstring(),
                    "",
                    "{} (dry_run={dry_run}): unexpected error {res:?}",
                    row.label
                );
                if dry_run {
                    assert_eq!(
                        writes.len(),
                        1,
                        "{} (dry_run): CLI expects a single write",
                        row.label
                    );
                }
                assert_eq!(
                    plugin.read(&note_path),
                    view_bytes,
                    "{} (dry_run={dry_run}): bytes differ from view",
                    row.label
                );
                assert_eq!(
                    plugin_days_by_name(&plugin.list(10)),
                    view.days_by_name(),
                    "{} (dry_run={dry_run}): read-back days differ from view",
                    row.label
                );
            }
        }
    }
}

/// Point 2: Setting a day to `"skipped"` sets EVERY done check on that day to `[-]` (leaving open
/// checks alone when a done check exists, and updating across multiple lines / notes of one day)
/// so no second done check still wins.
#[test]
fn point_2_skipped_clears_every_done_check_matching_view() {
    let habits_md = "- Ćwiczenia żółć\r\n  habit:: codziennie\r\n";

    struct Row<'a> {
        label: &'a str,
        note_a: &'a str,
        note_b: Option<&'a str>,
    }

    let rows = [
        Row {
            label: "open check before done check in one CRLF note",
            note_a: "- [ ] Ćwiczenia żółć #nawyk\r\n- [x] Ćwiczenia żółć #nawyk ✅ 2026-12-21\r\n- wpis\r\n",
            note_b: None,
        },
        Row {
            label: "done check before skipped check in one CRLF note",
            note_a: "- [x] Ćwiczenia żółć #nawyk\r\n- [-] Ćwiczenia żółć #nawyk\r\n",
            note_b: None,
        },
        Row {
            label: "open check in note A and done check in note B",
            note_a: "- [ ] Ćwiczenia żółć #nawyk\n",
            note_b: Some("- [x] Ćwiczenia żółć #nawyk ✅ 2026-12-21\r\n- b\r\n"),
        },
        Row {
            label: "done+skipped in note A and Logseq DONE in note B",
            note_a: "- [x] Ćwiczenia żółć #nawyk\r\n- [-] Ćwiczenia żółć #nawyk\r\n",
            note_b: Some("- DONE Ćwiczenia żółć #habit\r\n"),
        },
    ];

    for row in rows {
        let mut files = vec![
            ("Nawyki.md", habits_md),
            ("journals/2026-12-22.md", row.note_a),
        ];
        if let Some(b) = row.note_b {
            files.push(("journals/2026_12_22.md", b));
        }

        let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
        view.log("Ćwiczenia żółć", "2026-12-22", "skipped");

        for dry_run in [true, false] {
            let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
            let (res, _) = plugin.set("Ćwiczenia żółć", "skipped", "2026-12-22");
            assert_eq!(
                res.get("error").to_qstring(),
                "",
                "{} (dry_run={dry_run}): {res:?}",
                row.label
            );
            assert_eq!(
                plugin.read("journals/2026-12-22.md"),
                view.read("journals/2026-12-22.md"),
                "{} (dry_run={dry_run}): note A bytes differ",
                row.label
            );
            if row.note_b.is_some() {
                assert_eq!(
                    plugin.read("journals/2026_12_22.md"),
                    view.read("journals/2026_12_22.md"),
                    "{} (dry_run={dry_run}): note B bytes differ",
                    row.label
                );
            }
            assert_eq!(
                plugin_days_by_name(&plugin.list(10)),
                view.days_by_name(),
                "{} (dry_run={dry_run}): days differ (done check must not still win)",
                row.label
            );
        }
    }
}

/// Point 3: Appending a check into a daily note that ends in an unclosed fenced code block
/// (backticks or tildes) or an unclosed HTML comment (`<!--`) writes nothing, matching the view.
/// A closed fence or closed comment still accepts the new check identically to the view.
#[test]
fn point_3_unclosed_code_block_or_comment_is_not_written_into() {
    let habits_md = "- Ćwiczenia żółć\r\n  habit:: codziennie\r\n";

    for (label, content, should_write) in [
        (
            "unclosed backtick fence (CRLF)",
            "# Dzień\r\n\r\n```js\r\nlet a = 1;\r\n",
            false,
        ),
        ("unclosed tilde fence (CRLF)", "~~~\r\nkod żółć\r\n", false),
        (
            "unclosed html comment (CRLF)",
            "<!-- otwarty komentarz żółć\r\n",
            false,
        ),
        (
            "closed backtick fence (CRLF)",
            "# Dzień\r\n\r\n```js\r\nlet a = 1;\r\n```\r\n",
            true,
        ),
        ("closed html comment (CRLF)", "<!-- zamknięty -->\r\n", true),
    ] {
        let files = [
            ("Nawyki.md", habits_md),
            ("journals/2026-12-22.md", content),
        ];
        let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
        view.log("Ćwiczenia żółć", "2026-12-22", "done");

        for dry_run in [true, false] {
            let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
            let (res, writes) = plugin.set("Ćwiczenia żółć", "done", "2026-12-22");
            if should_write {
                assert_eq!(
                    res.get("error").to_qstring(),
                    "",
                    "{label} (dry_run={dry_run}): {res:?}"
                );
                assert_eq!(
                    plugin.read("journals/2026-12-22.md"),
                    view.read("journals/2026-12-22.md"),
                    "{label} (dry_run={dry_run}): bytes differ"
                );
            } else {
                assert_eq!(
                    res.get("error").to_qstring(),
                    "bad_name",
                    "{label} (dry_run={dry_run}): expected refusal, got {res:?}"
                );
                assert!(writes.is_empty(), "{label} (dry_run={dry_run}): no writes");
                assert_eq!(
                    plugin.read("journals/2026-12-22.md").as_deref(),
                    Some(content),
                    "{label} (dry_run={dry_run}): note must stay byte-for-byte unchanged"
                );
                assert_eq!(
                    view.read("journals/2026-12-22.md").as_deref(),
                    Some(content),
                    "{label}: view must keep note unchanged"
                );
            }
        }
    }
}

/// Point 4: A habit name containing a task signifier (`Leki ⏫`, `Joga 🔼`, `Bieg 🔁 every day`,
/// `Pigułka 📅 2026-12-23`, `[#A] Ważne`, `Joga %%ukryte%%`, `Siłownia 🆔 abc`) or a page title
/// that cannot round-trip as a `[[link]]` (`C#`, `A [x]`, `Joga | rano`, `Joga.md`, `Leki ⏫`) is
/// refused without writing a corrupt check line into the daily note — matching the view.
#[test]
fn point_4_unroundtrippable_task_sign_or_page_title_is_not_written() {
    let day_content = "- Zażółć gęślą jaźń\r\n";

    // Block habits with task signifiers / comments.
    for name in [
        "Leki ⏫",
        "Joga 🔼",
        "Bieg 🔁 every day",
        "Pigułka 📅 2026-12-23",
        "Pigułka ✅ 2026-12-01",
        "[#A] Ważne",
        "Joga %%ukryte%%",
        "Bieg ⏳ 2026-12-22",
        "Siłownia 🆔 abc",
    ] {
        let def = format!("- {name}\r\n  habit:: codziennie\r\n");
        let files = [
            ("Nawyki.md", def.as_str()),
            ("journals/2026-12-22.md", day_content),
        ];

        let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
        let view_name = summary(&mut view.shell).habits[0].name.clone();
        view.log(&view_name, "2026-12-22", "done");
        assert_eq!(
            view.read("journals/2026-12-22.md").as_deref(),
            Some(day_content),
            "view must not write unroundtrippable block habit {name:?}"
        );

        for dry_run in [true, false] {
            let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
            let (res, writes) = plugin.set(name, "done", "2026-12-22");
            assert_eq!(
                res.get("error").to_qstring(),
                "bad_name",
                "{name:?} (dry_run={dry_run}): expected bad_name refusal, got {res:?}"
            );
            assert!(writes.is_empty(), "{name:?} (dry_run={dry_run}): no writes");
            assert_eq!(
                plugin.read("journals/2026-12-22.md").as_deref(),
                Some(day_content),
                "{name:?} (dry_run={dry_run}): daily note must stay unchanged"
            );
        }
    }

    // Page habits whose title cannot round-trip as `[[title]]`.
    for title in ["Leki ⏫", "C#", "A [x]", "Joga | rano", "Joga.md"] {
        let page_path = format!("{title}.md");
        let files = [
            (page_path.as_str(), "habit:: codziennie\r\n"),
            ("journals/2026-12-22.md", day_content),
        ];

        let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
        let view_name = summary(&mut view.shell).habits[0].name.clone();
        view.log(&view_name, "2026-12-22", "done");
        assert_eq!(
            view.read("journals/2026-12-22.md").as_deref(),
            Some(day_content),
            "view must not write unroundtrippable page habit {title:?}"
        );

        for dry_run in [true, false] {
            let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
            let (res, writes) = plugin.set(title, "done", "2026-12-22");
            assert_eq!(
                res.get("error").to_qstring(),
                "bad_name",
                "page {title:?} (dry_run={dry_run}): expected bad_name refusal, got {res:?}"
            );
            assert!(
                writes.is_empty(),
                "page {title:?} (dry_run={dry_run}): no writes"
            );
            assert_eq!(
                plugin.read("journals/2026-12-22.md").as_deref(),
                Some(day_content),
                "page {title:?} (dry_run={dry_run}): daily note must stay unchanged"
            );
        }
    }
}

/// Point 6: Two habits that differ by tags only (`Leki #rano` / `Leki #wieczór`,
/// `Ćwiczenia #źródło` / `Ćwiczenia #łąka`, and `Bieg #sport` / `Bieg`) are distinct habits, NOT
/// duplicates; checks belong to the habit with matching tags (else the first of that plain name);
/// and `set` writes and clears the exact same bytes as the Habits view.
#[test]
fn point_6_habits_differing_only_by_tags_match_view() {
    let habits_md = concat!(
        "- Leki #rano\r\n  habit:: codziennie\r\n",
        "- Leki #wieczór\r\n  habit:: codziennie\r\n",
        "- Ćwiczenia #źródło\r\n  habit:: codziennie\r\n",
        "- Ćwiczenia #łąka\r\n  habit:: codziennie\r\n",
        "- Bieg #sport\r\n  habit:: codziennie\r\n",
        "- Bieg\r\n  habit:: codziennie\r\n",
        "- Medytacja #rano\r\n  habit:: codziennie\r\n",
    );
    let yesterday = concat!(
        "- [x] Leki #wieczór #nawyk\r\n",
        "- [x] Ćwiczenia #łąka #nawyk\r\n",
        "- [x] Bieg #nawyk\r\n",
        "- [x] Medytacja #nawyk\r\n",
    );
    let files = [
        ("Nawyki.md", habits_md),
        ("journals/2026-12-21.md", yesterday),
    ];

    let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
    let view_before = view.days_by_name();

    for dry_run in [true, false] {
        let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
        let listed = plugin.list(10);
        let plugin_habits = listed.get("habits").to_list();
        assert_eq!(
            plugin_habits.len(),
            7,
            "dry_run={dry_run}: expected all 7 habits without duplicates: {plugin_habits:?}"
        );
        for h in &plugin_habits {
            assert!(
                h.get("valid").to_bool(),
                "dry_run={dry_run}: habit {:?} unexpectedly invalid/duplicate: {h:?}",
                h.get("name").to_qstring()
            );
        }
        assert_eq!(
            plugin_days_by_name(&listed),
            view_before,
            "dry_run={dry_run}: read-back days before writes differ from view"
        );
    }

    // Now perform the same sequence of writes on 2026-12-22 in both the view and the plugin.
    view.log("Leki #wieczór", "2026-12-22", "done");
    view.log("Leki #rano", "2026-12-22", "done");
    view.log("Leki #wieczór", "2026-12-22", "clear");
    view.log("Ćwiczenia #źródło", "2026-12-22", "done");
    let view_today = view.read("journals/2026-12-22.md");
    let view_after = view.days_by_name();

    for dry_run in [true, false] {
        let mut plugin = PluginVault::new(&files, TODAY, "pl", dry_run);
        for (name, state) in [
            ("Leki #wieczór", "done"),
            ("Leki #rano", "done"),
            ("Leki #wieczór", "open"),
            ("Ćwiczenia #źródło", "done"),
        ] {
            let (res, _) = plugin.set(name, state, "2026-12-22");
            assert_eq!(
                res.get("error").to_qstring(),
                "",
                "set {name} {state} (dry_run={dry_run}): {res:?}"
            );
        }
        assert_eq!(
            plugin.read("journals/2026-12-22.md"),
            view_today,
            "dry_run={dry_run}: written bytes differ from view"
        );
        assert_eq!(
            plugin_days_by_name(&plugin.list(10)),
            view_after,
            "dry_run={dry_run}: read-back days after writes differ from view"
        );
    }
}

/// True duplicates (same plain name AND same non-check tags) are still reported as duplicates.
#[test]
fn point_6_identical_name_and_tags_still_reported_as_duplicate() {
    let files = [(
        "Nawyki.md",
        "- Leki #rano\r\n  habit:: codziennie\r\n- leki #RANO\r\n  habit:: co 2 dni\r\n",
    )];
    let mut plugin = PluginVault::new(&files, TODAY, "pl", false);
    let listed = plugin.list(7);
    let habits = listed.get("habits").to_list();
    assert_eq!(habits.len(), 2);
    assert!(habits[0].get("valid").to_bool());
    assert_eq!(habits[1].get("problem").to_qstring(), "duplicate");
}

/// Point 5 & sync-conflict copies: document and verify the current WASM Host ABI boundary honestly.
/// `NotebookHost` jails plugins to indexed Markdown notes and does not expose `.brulion/habits.json`
/// or unindexed `*.sync-conflict-*.md` copies, whereas the Habits view reads both.
#[test]
fn point_5_and_conflict_copies_host_abi_boundary() {
    let store = json!({
        "habits": [{
            "id": "hab-1",
            "name": "Ćwiczenia żółć",
            "targetPerWeek": 7,
            "scheduleKind": "daily",
            "weekdays": [],
            "kind": "boolean",
            "targetValue": null,
            "unit": null,
            "completedDates": ["2026-12-19"],
            "skippedDates": [],
            "valuesByDate": {},
        }]
    })
    .to_string();
    let files = [
        ("Nawyki.md", "- Ćwiczenia żółć\r\n  habit:: codziennie\r\n"),
        (STORE, store.as_str()),
        (
            "journals/2026-12-20.sync-conflict-20261220-120000-ABCDEFG.md",
            "- [x] Ćwiczenia żółć #nawyk\r\n",
        ),
        ("journals/2026-12-21.md", "- [x] Ćwiczenia żółć #nawyk\r\n"),
    ];

    let mut view = ViewVault::new(&files, TODAY, UiLanguage::Pl);
    let view_habit = find_habit(&summary(&mut view.shell), "Ćwiczenia żółć").clone();
    assert_eq!(
        view_habit.completed_dates,
        vec!["2026-12-19", "2026-12-20", "2026-12-21"]
    );

    let mut plugin = PluginVault::new(&files, TODAY, "pl", true);
    let listed = plugin.list(10);
    let days = plugin_days_by_name(&listed);
    // Indexed daily note check is read cleanly; .brulion/habits.json & conflict copies are outside
    // the sandboxed WASM Host ABI (documented honestly in docs/SYNTAX.md).
    assert_eq!(
        days["Ćwiczenia żółć"].0,
        BTreeSet::from(["2026-12-21".to_string()])
    );
}
