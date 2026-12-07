//! Port of the UI-free tests from `tests/app/shell/tst_scripting.cpp`: device & notebook setting
//! registry and validation, `brulion.app.*` operations, deferred actions & toast action cleanup,
//! theme override layering, UI slot contributions & activation, built-in view replacement, 0.29
//! slot contexts, live code shadowing & fallback, live change attribution & revert, and client
//! evaluation (`evaluate_for`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_extensions::host::Clock;
use brulion_app_extensions::testing::{FakeScriptingHost, TestWorkspace};
use brulion_app_extensions::{
    AppScripting, ExtensionTimer, ExtensionsEvent, ScriptingEvent, ScriptingHost,
    notebook_setting_specs, setting_specs,
};
use brulion_extensions::appapi::theme_layer_from;
use brulion_extensions::{Variant, VariantExt, VariantMap, vtext};
use brulion_notebook::vault_config_json;
use brulion_vault::ChangeSource;

const PAGE: &str = "Rozszerzenia/Wygląd.md";
const EXTENSION: &str = r##"---
tags: [rozszerzenie]
uprawnienia: [aplikacja, zapis]
---
```luau
brulion.app.theme({ accent = "#1f8a80", light = { bg = "#f4ecd8" } })
brulion.view("tydzien", function(params) return brulion.ui.text("Tydzień") end)
brulion.command("zwarty", function(ctx)
    brulion.app.set("density", "compact")
    brulion.app.navigate("calendar")
    brulion.app.toast("Zwarty układ", { tone = "success", button = { label = "Cofnij", command = "luzny" } })
    return brulion.app.get("density")
end)
brulion.command("luzny", function(ctx) brulion.app.set("density", "comfortable") end)
brulion.command("strona", function(ctx) brulion.appendToJournal(brulion.today(), "- ze strony " .. ctx.page) end)
brulion.app.contribute("toolbar", { id = "tydzien", label = "Tydzień", icon = "calendar", view = "tydzien" })
brulion.app.contribute("pageMenu", { id = "strona", label = "Zapisz w dzienniku", command = "strona" })
brulion.app.contribute("sidebar", { id = "kal", label = "Kalendarz", run = "go.calendar" })
brulion.on("route", function(e)
    brulion.app.contribute("statusbar", { id = "widok", label = "Widok: " .. e.view .. " po " .. e.previous })
end)
```
"##;

const REPLACING: &str = "Rozszerzenia/Tablica.md";
const REPLACING_PAGE: &str = r#"---
tags: [rozszerzenie]
uprawnienia: [aplikacja]
---
```luau
brulion.view("tablica", function(params) return brulion.ui.text("Zadania: " .. (params.query or "")) end)
brulion.app.replaceView("tasks", "tablica", { kolumny = 3 })
```
"#;

struct ScriptingFixture {
    ws: TestWorkspace,
    scripting: Rc<RefCell<AppScripting>>,
    host: Rc<RefCell<FakeScriptingHost>>,
}

impl ScriptingFixture {
    fn open(with_extension: bool) -> Self {
        let mut ws = TestWorkspace::new(2026, 11, 21, 10, 0);
        ws.write_note("Dom.md", "# Dom\n- zadanie\n", ChangeSource::External);
        if with_extension {
            ws.write_note(PAGE, EXTENSION, ChangeSource::External);
        }
        let clock_dyn: Rc<dyn Clock> = Rc::clone(&ws.clock) as Rc<dyn Clock>;
        let scripting = Rc::new(RefCell::new(AppScripting::new(clock_dyn)));
        let host = Rc::new(RefCell::new(FakeScriptingHost::new()));
        ws.connect_scripting(scripting.clone(), host.clone());
        ws.flush();

        if with_extension {
            assert!(!ws.extensions.page_state(PAGE).is_empty());
            ws.extensions.approve(PAGE);
            assert_eq!(ws.extensions.page_state(PAGE), "running");
            ws.flush();
            let themes = ws.extensions.themes();
            scripting
                .borrow_mut()
                .set_extension_themes(&mut *host.borrow_mut(), themes);
        }

        Self {
            ws,
            scripting,
            host,
        }
    }

    fn sync_themes(&mut self) {
        self.ws.flush();
        let themes = self.ws.extensions.themes();
        self.scripting
            .borrow_mut()
            .set_extension_themes(&mut *self.host.borrow_mut(), themes);
    }

    fn flush_deferred(&mut self) -> Vec<ScriptingEvent> {
        let mut sc = self.scripting.borrow_mut();
        let mut h = self.host.borrow_mut();
        sc.flush_deferred(&mut *h);
        sc.take_events()
    }

    fn first_label(&self, slot: &str) -> String {
        self.ws
            .extensions
            .contributions(slot)
            .first()
            .map(|v| {
                v.to_map()
                    .get("label")
                    .map(Variant::to_qstring)
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }
}

#[test]
fn every_setting_is_valid_and_safe() {
    let f = ScriptingFixture::open(false);
    let mut keys = HashSet::new();
    let host = f.host.borrow();
    for spec in setting_specs() {
        assert!(keys.insert(spec.key.as_str()), "duplicate key {}", spec.key);
        assert!(
            host.device.contains_key(&spec.key),
            "missing fake host default for {}",
            spec.key
        );
    }
    for secret in [
        "aiProvider",
        "aiBaseUrl",
        "nextcloudUrl",
        "followsOutsideLinks",
        "remoteControl",
        "language",
    ] {
        assert!(!keys.contains(secret));
    }

    let rows = f.scripting.borrow().settings(&*host);
    assert_eq!(
        rows.len(),
        setting_specs().len() + notebook_setting_specs().len()
    );
    assert_eq!(
        rows.first()
            .unwrap()
            .to_map()
            .get("key")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("theme")
    );
    assert_eq!(
        rows.first()
            .unwrap()
            .to_map()
            .get("scope")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("device")
    );

    let cfg = host.vault_config().expect("vault open");
    let config_json = vault_config_json(&cfg);
    for spec in notebook_setting_specs() {
        assert!(
            keys.insert(spec.key.as_str()),
            "duplicate notebook key {}",
            spec.key
        );
        assert!(spec.notebook);
        match spec.property.split_once('.') {
            None => assert!(
                config_json.contains_key(&spec.property),
                "missing {}",
                spec.property
            ),
            Some((head, rest)) => assert!(
                !config_json.value(head).get(rest).is_undefined(),
                "missing {head}.{rest}"
            ),
        }
    }
    assert_eq!(
        rows.last()
            .unwrap()
            .to_map()
            .get("scope")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("notebook")
    );
}

#[test]
fn notebook_settings_are_checked() {
    let cases: &[(&str, Variant, &str)] = &[
        ("journalsFolder", vtext("Dziennik/Codzienny"), ""),
        ("newPagesFolder", vtext(""), ""),
        ("journalsFolder", vtext("../poza"), "path in the notebook"),
        ("templatesFolder", vtext(".git"), "path in the notebook"),
        ("journalsFolder", Variant::Int(3), "path in the notebook"),
        ("journalFileFormat", vtext("dd.MM.yyyy"), ""),
        ("journalFileFormat", vtext("yyyy"), "cannot be"),
        ("defaultReminderTime", vtext("8:30"), ""),
        ("defaultReminderTime", vtext("25:00"), "cannot be"),
        ("weekStartsOn", vtext("sunday"), ""),
        ("weekStartsOn", vtext("niedziela"), "one of monday"),
        ("journalMode", vtext("document"), ""),
        ("flashcards.clozeBold", Variant::Bool(true), ""),
        ("flashcards.clozeBold", vtext("tak"), "true or false"),
        ("flashcards.singleLineSeparator", vtext(" :: "), ""),
        ("flashcards.tags", vtext("fiszki, słówka"), ""),
        ("themePage", vtext("Dom.md"), "theme page"),
        ("themePage", vtext(""), ""),
        ("journalFolder", vtext("x"), "did you mean “journalsFolder”"),
    ];
    for (key, value, expected_err) in cases {
        let f = ScriptingFixture::open(false);
        let res = f.scripting.borrow_mut().set_setting(
            &mut *f.host.borrow_mut(),
            "test",
            None,
            key,
            value,
        );
        if expected_err.is_empty() {
            assert!(res.is_ok(), "key {key} failed unexpectedly: {res:?}");
            if *key != "defaultReminderTime" {
                let got = f
                    .scripting
                    .borrow()
                    .setting(&*f.host.borrow(), key)
                    .expect("read back");
                assert_eq!(&got, value, "read back mismatch for {key}");
            }
        } else {
            let Err(err) = res else {
                panic!("key {key} should fail");
            };
            assert!(
                err.contains(expected_err),
                "key {key}: expected '{expected_err}' in '{err}'"
            );
        }
    }
}

#[test]
fn notebook_settings_change_the_notebook() {
    let mut f = ScriptingFixture::open(false);
    assert_eq!(
        f.scripting
            .borrow()
            .setting(&*f.host.borrow(), "journalsFolder")
            .unwrap()
            .to_qstring(),
        "journals"
    );
    assert_eq!(
        f.scripting
            .borrow()
            .setting(&*f.host.borrow(), "weekStartsOn")
            .unwrap()
            .to_qstring(),
        "monday"
    );
    assert!(
        f.scripting
            .borrow()
            .setting(&*f.host.borrow(), "flashcards.clozeHighlights")
            .unwrap()
            .to_bool()
    );

    let r = f.ws.extensions.evaluate_for(
        "brulion.app.set(\"journalsFolder\", \"Dziennik\")\n\
         brulion.app.set(\"weekStartsOn\", \"sunday\")\n\
         brulion.app.set(\"flashcards.tags\", \"fiszki, słówka\")\n\
         local n = 0\n\
         for _, s in brulion.app.settings() do if s.scope == \"notebook\" then n += 1 end end\n\
         return `{brulion.app.get(\"journalsFolder\")} {n}`",
        "",
    );
    assert!(
        r.get("ok").is_some_and(VariantExt::to_bool),
        "eval failed: {r:?}"
    );
    assert_eq!(
        r.get("value").map(Variant::to_qstring).as_deref(),
        Some(format!("Dziennik {}", notebook_setting_specs().len()).as_str())
    );

    let cfg = f.host.borrow().vault_config().unwrap();
    assert_eq!(cfg.journals_folder, "Dziennik");
    assert_eq!(cfg.week_starts_on, 7);
    assert_eq!(cfg.flashcards.tags.join(", "), "fiszki, słówka");

    let json_bytes =
        f.ws.fs
            .file("/vault/.brulion/config.json")
            .expect("config.json saved");
    let json = String::from_utf8_lossy(&json_bytes);
    assert!(json.contains("\"journalsFolder\": \"Dziennik\""));
    assert!(json.contains("\"weekStartsOn\": 0"));

    // Live client change undone with revert.
    f.scripting
        .borrow_mut()
        .set_setting(
            &mut *f.host.borrow_mut(),
            "live:Claude Code",
            None,
            "pageMode",
            &vtext("outline"),
        )
        .expect("set pageMode");
    assert_eq!(
        f.scripting
            .borrow()
            .setting(&*f.host.borrow(), "pageMode")
            .unwrap()
            .to_qstring(),
        "outline"
    );
    assert_eq!(
        f.scripting
            .borrow_mut()
            .revert(&mut *f.host.borrow_mut(), "Claude Code"),
        1
    );
    assert_eq!(
        f.scripting
            .borrow()
            .setting(&*f.host.borrow(), "pageMode")
            .unwrap()
            .to_qstring(),
        "document"
    );

    assert!(
        f.scripting
            .borrow_mut()
            .set_setting(
                &mut *f.host.borrow_mut(),
                "test",
                None,
                "journalFileFormat",
                &vtext("MM")
            )
            .is_err()
    );
    assert_eq!(
        f.host.borrow().vault_config().unwrap().journal_file_format,
        "yyyy-MM-dd"
    );
}

#[test]
fn device_settings_are_checked() {
    let cases: &[(&str, Variant, &str)] = &[
        ("density", vtext("compact"), ""),
        ("density", vtext("tiny"), "one of comfortable, compact"),
        ("vim", Variant::Bool(true), ""),
        ("vim", vtext("true"), "true or false"),
        ("editorFontSize", Variant::Int(18), ""),
        ("editorFontSize", Variant::Int(99), "from 12 to 28"),
        ("editorFontSize", Variant::Double(17.5), "whole number"),
        ("editorWidth", Variant::Int(300), "0 (the full width)"),
        ("fontScale", Variant::Double(1.2), ""),
        ("customAccent", vtext("#1F8A80"), ""),
        ("customAccent", vtext("teal"), "#rrggbb"),
        ("sidebarHidden", Variant::List(vec![vtext("graph")]), ""),
        ("sidebarHidden", Variant::List(vec![vtext("żółw")]), "holds"),
        (
            "bottomNav",
            Variant::List(vec![vtext("journals")]),
            "exactly 5",
        ),
        ("uiFont", vtext("Inter"), ""),
        ("uiFont", vtext("a\nb"), "one line"),
        ("densty", vtext("compact"), "did you mean “density”"),
    ];
    for (key, value, expected_err) in cases {
        let f = ScriptingFixture::open(false);
        let res = f.scripting.borrow_mut().set_setting(
            &mut *f.host.borrow_mut(),
            "test",
            None,
            key,
            value,
        );
        if expected_err.is_empty() {
            assert!(res.is_ok(), "key {key} failed: {res:?}");
        } else {
            let Err(err) = res else {
                panic!("key {key} should fail");
            };
            assert!(
                err.contains(expected_err),
                "key {key}: expected '{expected_err}' in '{err}'"
            );
        }
    }
}

#[test]
fn settings_change_the_app() {
    let f = ScriptingFixture::open(false);
    f.scripting
        .borrow_mut()
        .set_setting(
            &mut *f.host.borrow_mut(),
            "test",
            None,
            "density",
            &vtext("compact"),
        )
        .unwrap();
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "compact"
    );
    f.scripting
        .borrow_mut()
        .set_setting(
            &mut *f.host.borrow_mut(),
            "test",
            None,
            "statusBar",
            &Variant::Bool(false),
        )
        .unwrap();
    assert!(!f.host.borrow().device_setting("statusBar").to_bool());
    assert_eq!(
        f.scripting
            .borrow()
            .setting(&*f.host.borrow(), "density")
            .unwrap()
            .to_qstring(),
        "compact"
    );
    assert!(f.scripting.borrow().changes().is_empty());
}

#[test]
fn live_changes_are_undone() {
    let f = ScriptingFixture::open(false);
    {
        let mut sc = f.scripting.borrow_mut();
        let mut h = f.host.borrow_mut();
        sc.set_setting(
            &mut *h,
            "live:Claude Code",
            None,
            "density",
            &vtext("compact"),
        )
        .unwrap();
        sc.set_setting(
            &mut *h,
            "live:Claude Code",
            None,
            "editorFontSize",
            &Variant::Int(20),
        )
        .unwrap();
        sc.set_setting(&mut *h, "live:Codex", None, "vim", &Variant::Bool(true))
            .unwrap();
        let mut theme_map = VariantMap::new();
        theme_map.insert("accent".into(), vtext("#123456"));
        let layer = theme_layer_from(&theme_map).unwrap();
        sc.set_live_theme(&mut *h, "live:Claude Code", layer);
    }
    assert_eq!(
        f.host
            .borrow()
            .theme_overrides
            .get("accent")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("#123456")
    );
    let live_events = f
        .scripting
        .borrow_mut()
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ScriptingEvent::LiveChanged))
        .count();
    assert!(live_events >= 4);
    assert_eq!(f.scripting.borrow().changes().len(), 4);

    let clients = f.scripting.borrow().live_clients();
    assert_eq!(clients.len(), 2);
    assert_eq!(
        clients[0]
            .to_map()
            .get("name")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Claude Code")
    );
    assert_eq!(
        clients[0].to_map().get("changes").map(VariantExt::to_i64),
        Some(3)
    );

    assert_eq!(
        f.scripting
            .borrow_mut()
            .revert(&mut *f.host.borrow_mut(), "Claude Code"),
        3
    );
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "comfortable"
    );
    assert_eq!(
        f.host.borrow().device_setting("editorFontSize").to_i64(),
        16
    );
    assert!(f.host.borrow().theme_overrides.is_empty());
    assert!(f.host.borrow().device_setting("vim").to_bool());

    assert_eq!(
        f.scripting
            .borrow_mut()
            .revert(&mut *f.host.borrow_mut(), ""),
        1
    );
    assert!(!f.host.borrow().device_setting("vim").to_bool());
    assert!(f.scripting.borrow().live_clients().is_empty());
}

#[test]
fn an_extension_changes_the_app() {
    let mut f = ScriptingFixture::open(true);
    assert_eq!(
        f.host
            .borrow()
            .theme_overrides
            .get("accent")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("#1f8a80")
    );
    assert_eq!(
        f.host
            .borrow()
            .theme_overrides
            .get("bg")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("#f4ecd8")
    );
    let theme_report = f.scripting.borrow().theme();
    assert!(
        !theme_report
            .get("dark")
            .unwrap()
            .to_map()
            .contains_key("bg")
    );
    assert_eq!(theme_report.get("extensions").unwrap().to_list().len(), 1);

    let ext_id = f.ws.extensions.page_extension(PAGE);
    f.ws.extensions.run_command(&ext_id, "zwarty");
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "compact"
    );

    let events = f.flush_deferred();
    let navigated = events.iter().find_map(|e| match e {
        ScriptingEvent::Navigate(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(
        navigated
            .unwrap()
            .get("view")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("calendar")
    );

    let (toast_text, toast_btn, toast_id) = events
        .iter()
        .find_map(|e| match e {
            ScriptingEvent::Toast {
                text,
                button_label,
                button_id,
                ..
            } => Some((text.clone(), button_label.clone(), *button_id)),
            _ => None,
        })
        .expect("toast event");
    assert_eq!(toast_text, "Zwarty układ");
    assert_eq!(toast_btn, "Cofnij");
    assert_eq!(f.scripting.borrow().pending_toast_button_count(), 1);

    // Wrong toast id leaves button waiting; right id fires once and cleans up.
    assert!(
        f.scripting
            .borrow_mut()
            .on_toast_action(toast_id + 1000)
            .is_none()
    );
    assert_eq!(f.scripting.borrow().pending_toast_button_count(), 1);
    let (cmd_ext, cmd_name) = f
        .scripting
        .borrow_mut()
        .on_toast_action(toast_id)
        .expect("toast action");
    f.ws.extensions.run_command(&cmd_ext, &cmd_name);
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "comfortable"
    );
    assert_eq!(f.scripting.borrow().pending_toast_button_count(), 0);

    // Dismissed toast cleans up its pending button.
    f.ws.extensions.run_command(&ext_id, "zwarty");
    let events2 = f.flush_deferred();
    let gone_id = events2
        .iter()
        .find_map(|e| match e {
            ScriptingEvent::Toast { button_id, .. } => Some(*button_id),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "compact"
    );
    assert_eq!(f.scripting.borrow().pending_toast_button_count(), 1);
    assert!(f.scripting.borrow_mut().on_toast_removed(gone_id));
    assert_eq!(f.scripting.borrow().pending_toast_button_count(), 0);
    assert!(f.scripting.borrow_mut().on_toast_action(gone_id).is_none());
}

#[test]
fn items_show_and_run() {
    let mut f = ScriptingFixture::open(true);
    let id = f.ws.extensions.page_extension(PAGE);
    let toolbar = f.ws.extensions.contributions("toolbar");
    assert_eq!(toolbar.len(), 1);
    let button = toolbar[0].to_map();
    for key in [
        "extension",
        "title",
        "slot",
        "id",
        "label",
        "icon",
        "tooltip",
        "tone",
        "command",
        "view",
        "params",
        "page",
        "run",
        "insert",
        "key",
        "live",
    ] {
        assert!(button.contains_key(key), "missing key {key}");
    }
    assert_eq!(
        button.get("label").map(Variant::to_qstring).as_deref(),
        Some("Tydzień")
    );
    assert_eq!(
        button.get("tooltip").map(Variant::to_qstring).as_deref(),
        Some("Tydzień")
    );
    assert_eq!(
        button.get("key").map(Variant::to_qstring).as_deref(),
        Some(format!("{id}/tydzien").as_str())
    );

    f.scripting.borrow_mut().take_events();
    assert!(f.scripting.borrow_mut().activate(
        &*f.host.borrow(),
        &mut f.ws.extensions,
        "toolbar",
        &id,
        "tydzien",
        "",
        None,
        &VariantMap::new(),
    ));
    let nav = f
        .scripting
        .borrow_mut()
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ScriptingEvent::Navigate(r) => Some(r),
            _ => None,
        })
        .expect("navigate to extension view");
    assert_eq!(
        nav.get("view").map(Variant::to_qstring).as_deref(),
        Some("extension")
    );
    assert_eq!(
        nav.get("name").map(Variant::to_qstring).as_deref(),
        Some("tydzien")
    );

    assert!(f.scripting.borrow_mut().activate(
        &*f.host.borrow(),
        &mut f.ws.extensions,
        "sidebar",
        &id,
        "kal",
        "",
        None,
        &VariantMap::new(),
    ));
    let ran = f
        .scripting
        .borrow_mut()
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ScriptingEvent::RunCommand(cmd) => Some(cmd),
            _ => None,
        });
    assert_eq!(ran.as_deref(), Some("go.calendar"));

    assert!(f.scripting.borrow_mut().activate(
        &*f.host.borrow(),
        &mut f.ws.extensions,
        "pageMenu",
        &id,
        "strona",
        "Dom.md",
        None,
        &VariantMap::new(),
    ));
    assert!(
        f.ws.read_note("journals/2026-11-21.md")
            .contains("ze strony Dom")
    );
    assert!(!f.scripting.borrow_mut().activate(
        &*f.host.borrow(),
        &mut f.ws.extensions,
        "toolbar",
        &id,
        "nie-ma",
        "",
        None,
        &VariantMap::new(),
    ));

    // Route hooks update status bar contribution.
    let mut cal = VariantMap::new();
    cal.insert("view".into(), vtext("calendar"));
    f.ws.extensions.route_changed(&cal);
    f.ws.extensions.on_timer(ExtensionTimer::RouteHooks);
    let mut tasks = VariantMap::new();
    tasks.insert("view".into(), vtext("tasks"));
    f.ws.extensions.route_changed(&tasks);
    f.ws.extensions.on_timer(ExtensionTimer::RouteHooks);
    assert_eq!(f.first_label("statusbar"), "Widok: tasks po calendar");

    f.ws.extensions.set_page_on(PAGE, false);
    f.sync_themes();
    assert!(f.ws.extensions.contributions("toolbar").is_empty());
    assert!(f.host.borrow().theme_overrides.is_empty());
}

#[test]
fn built_in_views_replaced() {
    let mut f = ScriptingFixture::open(false);
    let mut tasks = VariantMap::new();
    tasks.insert("view".into(), vtext("tasks"));
    tasks.insert("query".into(), vtext("#pilne"));
    assert_eq!(f.ws.extensions.shown_route(&tasks), tasks);

    f.ws.write_note(REPLACING, REPLACING_PAGE, ChangeSource::External);
    assert!(!f.ws.extensions.page_state(REPLACING).is_empty());
    f.ws.extensions.take_events();
    f.ws.extensions.approve(REPLACING);
    f.ws.flush();
    assert_eq!(f.ws.extensions.page_state(REPLACING), "running");
    assert!(
        f.ws.extensions
            .take_events()
            .iter()
            .any(|e| matches!(e, ExtensionsEvent::ViewReplacementsChanged))
    );

    let shown = f.ws.extensions.shown_route(&tasks);
    assert_eq!(
        shown.get("view").map(Variant::to_qstring).as_deref(),
        Some("extension")
    );
    assert_eq!(
        shown.get("extension").map(Variant::to_qstring).as_deref(),
        Some(f.ws.extensions.page_extension(REPLACING).as_str())
    );
    assert_eq!(
        shown.get("name").map(Variant::to_qstring).as_deref(),
        Some("tablica")
    );
    assert_eq!(
        shown.get("replaces").map(Variant::to_qstring).as_deref(),
        Some("tasks")
    );
    assert_eq!(
        shown.get("query").map(Variant::to_qstring).as_deref(),
        Some("#pilne")
    );
    assert_eq!(shown.get("kolumny").map(VariantExt::to_i64), Some(3));

    let mut builtin = tasks.clone();
    builtin.insert("builtin".into(), Variant::Bool(true));
    assert_eq!(f.ws.extensions.shown_route(&builtin), builtin);

    let mut calendar = VariantMap::new();
    calendar.insert("view".into(), vtext("calendar"));
    assert_eq!(f.ws.extensions.shown_route(&calendar), calendar);

    f.ws.extensions.take_events();
    f.ws.extensions.set_page_on(REPLACING, false);
    f.ws.flush();
    assert!(
        f.ws.extensions
            .take_events()
            .iter()
            .any(|e| matches!(e, ExtensionsEvent::ViewReplacementsChanged))
    );
    assert_eq!(f.ws.extensions.shown_route(&tasks), tasks);
}

#[test]
fn new_slots_give_their_context() {
    let mut f = ScriptingFixture::open(false);
    let loaded = f.ws.extensions.load_live(
        "sloty",
        r#"brulion.command("opisz", function(ctx)
    local s = ctx.shared
    local files = if s and s.files then tostring(#s.files) else "-"
    return `page={ctx.page} folder={ctx.folder or "-"} path={ctx.path or "-"} `
        .. `block={if ctx.block then ctx.block.text else "-"} sel={ctx.selection} `
        .. `shared={if s then s.text else "-"} in={if s then tostring(s.incoming) else "-"} `
        .. `title={if s then s.title else "-"} files={files}`
end)
brulion.app.contribute("tabMenu", { id = "t", label = "Karta", command = "opisz" })
brulion.app.contribute("folderMenu", { id = "f", label = "Folder", command = "opisz" })
brulion.app.contribute("bottomNav", { id = "n", label = "Opis", icon = "info", command = "opisz" })
brulion.app.contribute("keyboardToolbar", { id = "k", label = "Opis", icon = "info", command = "opisz" })
brulion.app.contribute("share", { id = "s", label = "Opisz", command = "opisz" })
"#,
        &["app".into()],
        "Sloty",
        "live:test",
    );
    assert!(
        loaded.get("ok").is_some_and(VariantExt::to_bool),
        "loaded: {loaded:?}"
    );

    fn said(
        f: &mut ScriptingFixture,
        slot: &str,
        item: &str,
        path: &str,
        line: Option<usize>,
        ctx: VariantMap,
    ) -> String {
        f.ws.extensions.take_events();
        let ok = f.scripting.borrow_mut().activate(
            &*f.host.borrow(),
            &mut f.ws.extensions,
            slot,
            "sloty",
            item,
            path,
            line,
            &ctx,
        );
        if !ok {
            return "(gone)".into();
        }
        f.ws.extensions
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                ExtensionsEvent::Message { text, .. } => Some(text),
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| "(silent)".into())
    }

    assert_eq!(
        said(&mut f, "tabMenu", "t", "Dom.md", None, VariantMap::new()),
        "page=Dom folder=- path=- block=- sel= shared=- in=- title=- files=-"
    );
    let mut folder_ctx = VariantMap::new();
    folder_ctx.insert("path".into(), vtext("Projekty/Łódź"));
    folder_ctx.insert("folder".into(), vtext("Projekty/Łódź"));
    assert_eq!(
        said(&mut f, "folderMenu", "f", "", None, folder_ctx),
        "page= folder=Projekty/Łódź path=Projekty/Łódź block=- sel= shared=- in=- title=- files=-"
    );
    let mut page_ctx = VariantMap::new();
    page_ctx.insert("path".into(), vtext("Dom.md"));
    assert_eq!(
        said(&mut f, "folderMenu", "f", "Dom.md", None, page_ctx),
        "page=Dom folder=- path=Dom.md block=- sel= shared=- in=- title=- files=-"
    );
    let mut foreign_ctx = VariantMap::new();
    foreign_ctx.insert("path".into(), vtext("A"));
    foreign_ctx.insert("shared".into(), vtext("x"));
    assert_eq!(
        said(&mut f, "folderMenu", "f", "", None, foreign_ctx),
        "page= folder=- path=A block=- sel= shared=- in=- title=- files=-"
    );
    let mut sel_ctx = VariantMap::new();
    sel_ctx.insert("selection".into(), vtext("zada"));
    assert_eq!(
        said(
            &mut f,
            "keyboardToolbar",
            "k",
            "Dom.md",
            Some(1),
            sel_ctx.clone()
        ),
        "page=Dom folder=- path=- block=zadanie sel=zada shared=- in=- title=- files=-"
    );
    assert_eq!(
        said(&mut f, "bottomNav", "n", "Dom.md", Some(1), sel_ctx),
        "page=Dom folder=- path=- block=- sel= shared=- in=- title=- files=-"
    );

    // Incoming share with Polish title and edited text.
    let mut incoming = VariantMap::new();
    incoming.insert("incoming".into(), Variant::Bool(true));
    incoming.insert("title".into(), vtext("Żurek"));
    incoming.insert("text".into(), vtext("Przepis na żurek"));
    incoming.insert("files".into(), Variant::List(Vec::new()));
    f.host.borrow_mut().shared = Some(incoming);
    let mut edit_ctx = VariantMap::new();
    edit_ctx.insert("text".into(), vtext("Przepis na żurek, poprawiony"));
    assert_eq!(
        said(&mut f, "share", "s", "", None, edit_ctx),
        "page= folder=- path=- block=- sel= shared=Przepis na żurek, poprawiony in=true title=Żurek files=0"
    );
    f.host.borrow_mut().shared = None;

    // Outgoing page share.
    assert_eq!(
        said(&mut f, "share", "s", "Dom.md", None, VariantMap::new()),
        "page=Dom folder=- path=- block=- sel= shared=# Dom\n- zadanie\n in=false title=Dom files=-"
    );

    assert!(f.ws.extensions.unload_live("sloty"));
    assert_eq!(
        said(&mut f, "share", "s", "", None, VariantMap::new()),
        "(gone)"
    );
}

#[test]
fn live_code_shadows_a_page() {
    let mut f = ScriptingFixture::open(true);
    let id = f.ws.extensions.page_extension(PAGE);
    f.ws.extensions.take_events();

    let loaded = f.ws.extensions.load_live(
        &id,
        "brulion.command(\"zwarty\", function() return \"na żywo\" end)\n\
         brulion.app.contribute(\"toolbar\", { id = \"na-zywo\", label = \"Na żywo\", icon = \"radio\", command = \"zwarty\" })\n",
        &["app".into()],
        "Wygląd na żywo",
        "live:Claude Code",
    );
    assert!(loaded.get("ok").is_some_and(VariantExt::to_bool));
    assert_eq!(loaded.get("commands").unwrap().to_list().len(), 1);
    assert_eq!(loaded.get("contributions").unwrap().to_list().len(), 1);
    assert!(
        f.ws.extensions
            .take_events()
            .iter()
            .any(|e| matches!(e, ExtensionsEvent::LiveChanged))
    );
    assert_eq!(f.ws.extensions.page_state(PAGE), "live");
    assert_eq!(f.ws.extensions.live_owner(&id), "live:Claude Code");
    f.sync_themes();

    let toolbar = f.ws.extensions.contributions("toolbar");
    assert_eq!(toolbar.len(), 1);
    assert_eq!(
        toolbar[0]
            .to_map()
            .get("label")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Na żywo")
    );
    assert!(
        toolbar[0]
            .to_map()
            .get("live")
            .is_some_and(VariantExt::to_bool)
    );
    assert!(f.host.borrow().theme_overrides.is_empty());

    // Broken replacement rejected with line 3; previous keeps running.
    let broken = f.ws.extensions.load_live(
        &id,
        "local x = 1\n\nerror(\"zepsute\")",
        &[],
        "Wygląd na żywo",
        "live:Claude Code",
    );
    assert!(!broken.get("ok").is_some_and(VariantExt::to_bool));
    assert!(
        broken
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default()
            .contains("zepsute")
    );
    assert_eq!(broken.get("line").map(VariantExt::to_i64), Some(3));
    assert_eq!(f.ws.extensions.contributions("toolbar").len(), 1);
    assert_eq!(f.ws.extensions.live_extensions().len(), 1);

    // Unknown permission & bad id rejected.
    assert!(
        !f.ws
            .extensions
            .load_live(&id, "x = 1", &["siec".into()], "", "live:x")
            .get("ok")
            .is_some_and(VariantExt::to_bool)
    );
    assert!(
        !f.ws
            .extensions
            .load_live("../etc", "x = 1", &[], "", "live:x")
            .get("ok")
            .is_some_and(VariantExt::to_bool)
    );

    assert!(f.ws.extensions.unload_live(&id));
    assert!(!f.ws.extensions.unload_live(&id));
    f.sync_themes();
    assert_eq!(f.ws.extensions.page_state(PAGE), "running");
    assert_eq!(f.first_label("toolbar"), "Tydzień");
    assert_eq!(
        f.host
            .borrow()
            .theme_overrides
            .get("accent")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("#1f8a80")
    );
}

#[test]
fn live_codes_changes_are_the_clients() {
    let mut f = ScriptingFixture::open(false);
    let loaded = f.ws.extensions.load_live(
        "pomocnik",
        "brulion.command(\"zwarty\", function() brulion.app.set(\"density\", \"compact\") end)",
        &["app".into()],
        "",
        "live:Claude Code",
    );
    assert!(loaded.get("ok").is_some_and(VariantExt::to_bool));
    f.ws.extensions.run_command("pomocnik", "zwarty");
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "compact"
    );

    let changes = f.scripting.borrow().changes();
    assert_eq!(changes.len(), 1);
    assert_eq!(
        changes[0]
            .to_map()
            .get("who")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Claude Code")
    );
    assert_eq!(
        f.scripting
            .borrow_mut()
            .revert(&mut *f.host.borrow_mut(), ""),
        1
    );
    assert_eq!(
        f.host.borrow().device_setting("density").to_qstring(),
        "comfortable"
    );
}

#[test]
fn evaluations_for_a_client() {
    let mut f = ScriptingFixture::open(false);
    let r =
        f.ws.extensions
            .evaluate_for("print(\"zażółć\")\nreturn brulion.app.state().view", "");
    assert!(r.get("ok").is_some_and(VariantExt::to_bool), "r: {r:?}");
    assert_eq!(
        r.get("value").map(Variant::to_qstring).as_deref(),
        Some("journals")
    );
    assert_eq!(
        r.get("printed").map(Variant::to_string_list),
        Some(vec!["zażółć".to_string()])
    );

    assert!(
        f.ws.extensions
            .evaluate_for("licznik = 41", "")
            .get("ok")
            .is_some_and(VariantExt::to_bool)
    );
    assert_eq!(
        f.ws.extensions
            .evaluate_for("return licznik + 1", "")
            .get("value")
            .map(VariantExt::to_i64),
        Some(42)
    );

    let err = f.ws.extensions.evaluate_for("\nerror(\"nie\")", "");
    assert!(!err.get("ok").is_some_and(VariantExt::to_bool));
    assert_eq!(err.get("line").map(VariantExt::to_i64), Some(2));

    let asked =
        f.ws.extensions
            .evaluate_for("return brulion.ask(\"Imię?\")", "");
    assert!(!asked.get("ok").is_some_and(VariantExt::to_bool));
    assert!(!f.ws.extensions.is_waiting());
    assert!(
        !f.ws
            .extensions
            .evaluate_for("x", "nie-ma")
            .get("ok")
            .is_some_and(VariantExt::to_bool)
    );
}
