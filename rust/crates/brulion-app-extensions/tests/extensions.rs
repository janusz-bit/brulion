//! Port of `tests/app/shell/tst_extensions.cpp`: real sample notebook & 11 sample extensions,
//! approval/trust/editor saves, commands & ask/choose/form questions, local AI + pictures, views
//! & actions, hooks (own writes, chains, task/journal/open/day/timer events), platform timer
//! alarms & persistence, extension settings, approval diff & version check, `brulion.require`,
//! editor selection, copying to another notebook, gym stepper numbers, new UI nodes, charts/keys,
//! headers/tabs/timers/pagers, Markdown code blocks, and pictures in `ExtensionViewModel`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use brulion_ai::{Image, LocalBackend, Reply, Settings as AiSettings};
use brulion_app_extensions::host::{AiPictureLoader, NotebookOpener, PictureHost, WebPictureState};
use brulion_app_extensions::testing::{
    FakeAiPictures, FakeLocalAi, FakeNotebookOpener, FakePictureHost, TestWorkspace,
};
use brulion_app_extensions::{
    ExtensionTimer, ExtensionViewModel, ExtensionsEvent, ModelEvent, ViewModelEvent,
};
use brulion_extensions::events::ChangeBatch;
use brulion_extensions::pageextension::{approved_code_store_key, approved_store_key};
use brulion_extensions::{Limits, Variant, VariantExt, VariantMap, vtext};
use brulion_reminders::{ScheduledNotification, native_id_for};
use brulion_vault::{ChangeSource, WriteOutcome};

const FOLDER: &str = "Rozszerzenia";
const JOURNAL: &str = "journals/2026-11-14.md";

const COUNTER: &str = r#"---
tags: [extension]
permissions: [write]
---
```luau
local n = 0
brulion.on("change", function(e)
    n += 1
    brulion.write("Licznik", `zmiany: {n} ({table.concat(e.pages, ", ")})\n`)
end)
brulion.command("pisz", function(ctx)
    brulion.write("Z polecenia", "pisze polecenie\n")
    brulion.appendToJournal(brulion.today(), "- wpis polecenia")
    return "napisane"
end)
```
"#;

const FIELDS: &str = r#"---
tags: [extension]
---
```luau
local state = { note = "", day = "", level = 0, grade = "" }
brulion.view("pola", function(params)
    return brulion.ui.column({
        brulion.ui.markdown("**duże**", { size = "large", align = "center" }),
        brulion.ui.chart({ kind = "bar", title = "Waga", labels = { "pn", "wt" }, series = { { name = "kg", values = { 80, nil } } } }),
        brulion.ui.row({
            brulion.ui.button("Dobrze", "grade", { g = "good" }, { key = "G" }),
            brulion.ui.open("Lista", "lista", { tag = "a" }, { key = "l" }),
        }),
        brulion.ui.button("Znowu", "grade", { g = "again" }, { key = "1" }),
        brulion.ui.input({ placeholder = "Notatka", action = "note" }),
        brulion.ui.date({ value = state.day, action = "day" }),
        brulion.ui.slider({ value = state.level, min = 0, max = 10, step = 2.5, action = "level" }),
        brulion.ui.text(`{state.grade}|{utf8.len(state.note)}|{state.day}|{state.level}`),
    })
end, {
    grade = function(a) state.grade = a.g end,
    note = function(a) state.note = a.value end,
    day = function(a) state.day = a.value end,
    level = function(a) state.level = a.value end,
})
```
"#;

const PARTS: &str = r#"---
tags: [extension]
---
```luau
brulion.view("czesci", function(params)
    return brulion.ui.column({
        brulion.ui.header("Siłownia", { text = "Treningi", button = brulion.ui.run("Zacznij", "przerwa", { icon = "timer" }) }),
        brulion.ui.tabs({ { label = "Dziś", view = "czesci", icon = "dumbbell" }, { label = "Postęp", view = "postep", params = { weeks = 12 } } }, { label = "Widoki" }),
        brulion.ui.tabs({ { label = "Tagi", view = "czesci", params = { group = "tag" } }, { label = "Strony", view = "czesci", params = { group = "page" }, selected = true } }),
        brulion.ui.timer({ stop = "Pomiń" }),
        brulion.ui.pager("listopad 2026", { previous = { label = "Poprzedni miesiąc", params = { month = "2026-10" } },
                                     next = { label = "Następny miesiąc", params = { month = "2026-12" } } }),
    })
end)
brulion.command("przerwa", function(ctx) brulion.timer(90, { label = "Przerwa" }) end)
```
"#;

const NODES: &str = r#"---
tags: [extension]
---
```luau
local marks = { ["dziś"] = "skipped" }
brulion.command("echo", function(ctx)
    local n = 0
    for _ in ctx.args do n += 1 end
    return { message = `słowo: {ctx.args.word or "-"} ({n})`, tone = "success",
             button = { label = "Jeszcze", command = "echo", args = { word = "żółw" } } }
end)
brulion.command("strona", function(ctx)
    return { message = "Gotowe", tone = "info", button = { label = "Otwórz", page = "Żółwie" } }
end)
brulion.command("blad", function(ctx) return { message = "Źle", tone = "error" } end)
brulion.command("cisza", function(ctx) return { tone = "error" } end)
brulion.command("formularz", function(ctx)
    local a = brulion.form("Nowy nawyk", {
        { key = "ile", label = "Ile", value = 2 },
        { key = "nazwa", label = "Nazwa", kind = "text", value = "Żółć", placeholder = "np. Czytanie" },
    })
    if a == nil then return "anulowano" end
    return `{a.nazwa}/{a.ile}`
end)
local function menu(day)
    return {
        { label = "Zrobione", action = "ustaw", args = { day = day, state = "done" }, icon = "check" },
        nil,
        { label = "Bez etykiety" },
        { label = "Dziennik", journal = "2026-11-03" },
        { label = "Definicja", page = "Nawyki", line = 3 },
    }
end
brulion.view("widok", function(params)
    if params.pusto then return brulion.ui.empty("Pusto", "Nic tu nie ma", "flame") end
    local state = marks["dziś"]
    local checked = if state == "done" then true elseif state == "skipped" then "skipped" else false
    return brulion.ui.column({
        brulion.ui.text("Seria: 3 dni", { icon = "flame", tone = "success" }),
        brulion.ui.card({
            brulion.ui.row({
                brulion.ui.check(checked, "ustaw", { day = "dziś", state = "done" }, { menu = menu("dziś"), label = "Medytacja" }),
                brulion.ui.text("Medytacja"),
                brulion.ui.text("źle", { tone = "danger" }),
                brulion.ui.menu(menu("dziś"), "Więcej"),
            }),
            brulion.ui.link("Nawyki", "Definicja", 3),
            brulion.ui.month({ month = "2026-11", label = "listopad 2026", days = {
                ["2026-11-02"] = { state = marks["2026-11-02"] or "missed", action = "ustaw",
                                     args = { day = "2026-11-02", state = "done" }, menu = menu("2026-11-02") },
                ["2026-11-14"] = { state = "due", action = "ustaw", args = { day = "2026-11-14", state = "done" } },
                ["2026-11-20"] = { state = "future" },
                ["2026-11-21"] = { state = "cokolwiek" },
            } }),
        }),
        brulion.ui.card({ brulion.ui.text("sama") }),
        brulion.ui.month({ month = "bzdura", days = {} }),
        brulion.ui.menu(menu("dziś")),
    })
end, {
    ustaw = function(args)
        local before = marks[args.day] or "open"
        if before == args.state then return nil end
        marks[args.day] = args.state
        return { message = `{args.day}: {args.state}`, tone = "success",
                 button = { label = "Cofnij", action = "ustaw", args = { day = args.day, state = before } } }
    end,
})
```
"#;

fn page(title: &str) -> String {
    format!("{FOLDER}/{title}.md")
}

fn collect_files(root: &Path, prefix: &str, out: &mut BTreeMap<String, String>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if p.is_dir() {
            collect_files(&p, &rel, out);
        } else if p.is_file()
            && let Ok(text) = fs::read_to_string(&p)
        {
            out.insert(rel, text);
        }
    }
}

fn open_samples() -> (TestWorkspace, Vec<String>) {
    let samples =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/core/extensions/samples");
    let mut files = BTreeMap::new();
    files.insert(page("Licznik zmian"), COUNTER.to_string());
    collect_files(&samples.join("notebook"), "", &mut files);
    collect_files(&samples.join("extensions"), FOLDER, &mut files);
    assert!(
        files.len() > 20,
        "expected sample files, found {}",
        files.len()
    );

    if let Some(link_check) = files.get_mut(&page("Link check")) {
        *link_check =
            link_check.replace("local BUDGET_SECONDS = 1\n", "local BUDGET_SECONDS = 30\n");
    }

    let mut ws = TestWorkspace::new(2026, 11, 14, 10, 30);
    ws.extensions.set_limits(Limits {
        timeout_ms: 30_000,
        memory_bytes: Limits::default().memory_bytes,
    });
    let mut ext_pages = Vec::new();
    for (path, content) in &files {
        ws.write_note(path, content, ChangeSource::External);
        if path.starts_with(&format!("{FOLDER}/")) {
            ext_pages.push(path.clone());
        }
    }
    ext_pages.sort();
    ws.flush();
    ws.extensions.take_events();
    (ws, ext_pages)
}

fn approve_shared(ws: &mut TestWorkspace) {
    ws.extensions.approve(&page("Wspólne funkcje"));
}

fn approve_sample(ws: &mut TestWorkspace, title: &str) {
    approve_shared(ws);
    ws.extensions.approve(&page(title));
}

fn approve_all(ws: &mut TestWorkspace, ext_pages: &[String]) {
    approve_shared(ws);
    for p in ext_pages {
        ws.extensions.approve(p);
    }
}

fn editor_saves(ws: &mut TestWorkspace, path: &str, content: &str, base: Option<&str>) -> bool {
    let expected = base
        .map(str::to_string)
        .unwrap_or_else(|| ws.read_note(path));
    ws.extensions
        .saved_by_editor(path, content, Some(&expected));
    let outcome = {
        let mut v = ws.vault.borrow_mut();
        v.write_text_if_unchanged(path, content, &expected, ChangeSource::User)
    };
    if outcome != WriteOutcome::Written {
        return false;
    }
    let events = ws.vault.borrow_mut().take_events();
    let mut changes = Vec::new();
    for ev in events {
        if let brulion_vault::VaultEvent::Changed { changes: c, .. } = ev {
            changes.extend(c);
        }
    }
    ws.extensions.notes_changing(&changes);
    {
        let mut v = ws.vault.borrow_mut();
        let mut idx = ws.index.borrow_mut();
        brulion_notebook::apply_changes(&mut v, &mut idx, &changes);
    }
    let paths: Vec<String> = changes.iter().map(|c| c.path.clone()).collect();
    ws.extensions.notes_changed(&paths);
    ws.extensions.process_pages();
    true
}

fn add_extension_page(ws: &mut TestWorkspace, title: &str, source: &str) {
    let p = page(title);
    ws.write_note(&p, source, ChangeSource::User);
    assert!(!ws.extensions.page_state(&p).is_empty());
    ws.extensions.approve(&p);
    assert_eq!(
        ws.extensions.page_state(&p),
        "running",
        "error: {}",
        ws.extensions.page_message(&p)
    );
}

fn add_extension(ws: &mut TestWorkspace, title: &str, code: &str, permissions: &str) {
    let text = format!(
        "---\ntags: [extension]\npermissions: [{permissions}]\n---\n```luau\n{code}\n```\n"
    );
    add_extension_page(ws, title, &text);
}

fn line_with(ws: &TestWorkspace, path: &str, needle: &str) -> String {
    ws.read_note(path)
        .split('\n')
        .find(|l| l.contains(needle))
        .unwrap_or("")
        .to_string()
}

fn line_of(ws: &TestWorkspace, path: &str, needle: &str) -> Option<usize> {
    ws.read_note(path)
        .split('\n')
        .position(|l| l.contains(needle))
}

fn console_lines(ws: &TestWorkspace, needle: &str) -> usize {
    ws.extensions
        .console()
        .text()
        .split('\n')
        .filter(|l| l.contains(needle))
        .count()
}

fn collect_nodes(node: &Variant, kind: &str, out: &mut Vec<VariantMap>) {
    let map = node.to_map();
    if map.get("type").map(Variant::to_qstring).as_deref() == Some(kind) {
        out.push(map.clone());
    }
    if let Some(children) = map.get("children") {
        for child in children.to_list() {
            collect_nodes(&child, kind, out);
        }
    }
}

fn texts_of(tree: &VariantMap, kind: &str) -> Vec<String> {
    let mut nodes = Vec::new();
    collect_nodes(&Variant::Map(tree.clone()), kind, &mut nodes);
    nodes
        .into_iter()
        .map(|m| m.get("text").map(Variant::to_qstring).unwrap_or_default())
        .collect()
}

fn line_kinds(model: &ExtensionViewModel) -> Vec<String> {
    (0..model.row_count())
        .map(|i| model.role_by_name(i, "lineType").to_qstring())
        .collect()
}

fn control_kinds(model: &ExtensionViewModel, row: usize) -> Vec<String> {
    let Some(c) = model.controls(row) else {
        return Vec::new();
    };
    (0..c.row_count())
        .map(|i| c.role_by_name(i, "controlType").to_qstring())
        .collect()
}

fn drain_messages(ws: &mut TestWorkspace) -> Vec<String> {
    ws.extensions
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ExtensionsEvent::Message { text, tone } => Some(format!("{tone}: {text}")),
            _ => None,
        })
        .collect()
}

#[test]
fn pages_wait_for_approval() {
    let (mut ws, ext_pages) = open_samples();
    assert_eq!(ext_pages.len(), 12);
    assert_eq!(ws.extensions.waiting_approval(), 12);
    for p in &ext_pages {
        assert_eq!(ws.extensions.page_state(p), "approval");
    }
    assert!(ws.extensions.commands().is_empty());
    assert!(ws.extensions.views().is_empty());

    ws.extensions.approve(&page("Licznik słów"));
    assert_eq!(ws.extensions.page_state(&page("Licznik słów")), "error");
    assert!(
        ws.extensions
            .page_message(&page("Licznik słów"))
            .contains("“Wspólne funkcje” waits for approval")
    );
    approve_shared(&mut ws);
    assert_eq!(ws.extensions.page_state(&page("Licznik słów")), "running");
    assert_eq!(ws.extensions.commands().len(), 3);
    assert_eq!(ws.extensions.waiting_approval(), 10);

    approve_all(&mut ws, &ext_pages);
    for p in &ext_pages {
        assert_eq!(
            ws.extensions.page_state(p),
            "running",
            "{p}: {}",
            ws.extensions.page_message(p)
        );
    }
    assert_eq!(ws.extensions.waiting_approval(), 0);
    assert_eq!(ws.extensions.commands().len(), 16);
    assert_eq!(ws.extensions.views().len(), 8);
    assert_eq!(ws.extensions.title("licznik-slow"), "Licznik słów");
    assert_eq!(ws.extensions.view_title("wydatki", "miesiac"), "Wydatki");

    ws.extensions.set_language("en");
    assert_eq!(ws.extensions.view_title("wydatki", "miesiac"), "Expenses");
    assert_eq!(ws.extensions.commands().len(), 16);
}

#[test]
fn commands_and_their_questions() {
    let (mut ws, ext_pages) = open_samples();
    approve_all(&mut ws, &ext_pages);
    ws.extensions.take_events();

    ws.extensions.run_command_with(
        "licznik-slow",
        "policz",
        "Lalka.md",
        None,
        &VariantMap::new(),
        &VariantMap::new(),
    );
    assert_eq!(
        drain_messages(&mut ws),
        vec!["info: „Lalka”: 19 słów, 133 znaki, ok. 1 min czytania"]
    );

    let milk_line = line_of(&ws, "Zakupy.md", "mleko");
    ws.extensions.run_command_with(
        "przeglad-zadan",
        "termin",
        "Zakupy.md",
        milk_line,
        &VariantMap::new(),
        &VariantMap::new(),
    );
    assert_eq!(ws.extensions.question_kind(), "ask");
    assert!(ws.extensions.is_waiting());
    ws.extensions.answer_text("jutro");
    assert!(!ws.extensions.is_waiting());
    assert_eq!(drain_messages(&mut ws), vec!["info: Termin: 2026-11-15"]);
    assert_eq!(
        line_with(&ws, "Zakupy.md", "mleko"),
        "- [ ] mleko 📅 2026-11-15"
    );

    ws.extensions.run_command("nastroj", "zapisz");
    assert_eq!(ws.extensions.question_kind(), "form");
    assert_eq!(ws.extensions.question_title(), "Jak się dziś czujesz?");
    assert_eq!(ws.extensions.form().row_count(), 2);
    ws.extensions.form_mut().set_number(0, 5.0);
    ws.extensions.answer_form();
    assert_eq!(ws.extensions.question_kind(), "ask");
    ws.extensions.cancel_question();
    assert_eq!(
        drain_messages(&mut ws),
        vec!["info: Zapisano: nastrój 5/5, energia 3/5"]
    );
    assert!(
        ws.read_note(JOURNAL)
            .ends_with("- Samopoczucie #nastrój\n  nastroj:: 5\n  energia:: 3\n")
    );

    ws.extensions.run_command("wydatki", "dodaj");
    assert_eq!(ws.extensions.question_kind(), "form");
    ws.extensions.form_mut().set_number(0, 12.5);
    ws.extensions.answer_form();
    assert_eq!(ws.extensions.question_kind(), "choose");
    assert_eq!(
        ws.extensions.question_options().first().map(String::as_str),
        Some("jedzenie")
    );
    ws.extensions.answer_choice("jedzenie");
    ws.extensions.answer_text("kebab");
    assert_eq!(
        drain_messages(&mut ws),
        vec!["info: Dopisano: 12,5 zł, jedzenie"]
    );
    assert!(
        ws.read_note(JOURNAL)
            .ends_with("- 12,5 zł jedzenie: kebab #wydatek\n")
    );

    ws.extensions.run_command("pomodoro", "break");
    let timers = ws.extensions.timers();
    assert_eq!(timers.len(), 1);
    let t = timers[0].to_map();
    assert_eq!(
        t.get("extension").map(Variant::to_qstring).as_deref(),
        Some("pomodoro")
    );
    assert_eq!(
        t.get("label").map(Variant::to_qstring).as_deref(),
        Some("Break")
    );
    let rem = t.get("remaining").map(VariantExt::to_i64).unwrap_or(0);
    assert!(rem > 290 && rem <= 300);
    assert_eq!(ws.extensions.rest_remaining(), 0);
    ws.extensions.stop_timer("pomodoro");
    assert!(ws.extensions.timers().is_empty());

    ws.extensions.take_events();
    ws.extensions.run_command_with(
        "action-items",
        "extract",
        "Podróże/Peru.md",
        None,
        &VariantMap::new(),
        &VariantMap::new(),
    );
    ws.extensions.poll_ai();
    assert!(
        drain_messages(&mut ws)
            .join("|")
            .contains("AI is not available: ")
    );
    assert_eq!(ws.extensions.ai_pending(), 0);
}

#[test]
fn a_model_on_the_device_and_pictures() {
    let (mut ws, _) = open_samples();
    let backend = Rc::new(FakeLocalAi::new(|_| Reply {
        ok: true,
        text: "Na zdjęciu jest paragon.".into(),
        model: "lfm3-vl-2b".into(),
        ..Reply::default()
    }));
    let pictures = Rc::new(FakeAiPictures::new());
    pictures.insert("paragon.jpg", b"JPEG of the receipt".to_vec(), "image/jpeg");

    ws.extensions
        .set_ai_pictures(Some(Rc::clone(&pictures) as Rc<dyn AiPictureLoader>));
    ws.extensions.set_ai_settings(AiSettings {
        provider: "local".into(),
        ..AiSettings::default()
    });
    ws.extensions
        .set_local_ai(Some(Rc::clone(&backend) as Rc<dyn LocalBackend>));

    ws.extensions
        .evaluate("return brulion.ai({ prompt = \"Co to?\", images = { \"paragon.jpg\" } })");
    ws.extensions.poll_ai();
    assert_eq!(console_lines(&ws, "Na zdjęciu jest paragon."), 1);
    assert_eq!(ws.extensions.ai_pending(), 0);
    let reqs = backend.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].messages.len(), 1);
    assert_eq!(reqs[0].messages[0].content, "Co to?");
    assert_eq!(
        reqs[0].messages[0].images,
        vec![Image {
            data: b"JPEG of the receipt".to_vec(),
            media_type: "image/jpeg".into(),
        }]
    );

    ws.extensions
        .evaluate("return brulion.ai({ prompt = \"A to?\", images = { \"brak.png\" } })");
    ws.extensions.poll_ai();
    assert_eq!(console_lines(&ws, "the picture \"brak.png\""), 1);
    assert_eq!(backend.requests().len(), 1);

    ws.extensions.take_events();
    ws.extensions.test_ai();
    ws.extensions.poll_ai();
    let msgs = drain_messages(&mut ws);
    assert_eq!(msgs.len(), 1);
    assert!(
        msgs[0].starts_with("success: ")
            && msgs[0].contains("lfm3-vl-2b")
            && msgs[0].contains("Na zdjęciu jest paragon.")
    );
    assert_eq!(backend.requests().len(), 2);
    assert_eq!(backend.requests()[1].effort, "low");

    ws.extensions.set_local_ai(None);
    ws.extensions.evaluate("return brulion.ai(\"x\")");
    ws.extensions.poll_ai();
    assert_eq!(console_lines(&ws, "runs no model on the device"), 1);
}

#[test]
fn views_and_their_actions() {
    let (mut ws, ext_pages) = open_samples();
    approve_all(&mut ws, &ext_pages);

    let tree = ws
        .extensions
        .render("przeglad-zadan", "przeglad", &VariantMap::new())
        .expect("render review");
    assert_eq!(
        tree.get("type").map(Variant::to_qstring).as_deref(),
        Some("column")
    );
    assert_eq!(
        texts_of(&tree, "heading"),
        vec!["Zaległe (2)", "Na dziś (1)", "Najbliższe dni: 7 (2)"]
    );
    let mut checks = Vec::new();
    collect_nodes(&Variant::Map(tree), "check", &mut checks);
    assert_eq!(checks.len(), 5);

    let args0 = checks[0]
        .get("args")
        .map(VariantExt::to_map)
        .unwrap_or_default();
    assert!(
        ws.extensions
            .act("przeglad-zadan", "przeglad", "zrobione", &args0)
    );
    assert_eq!(
        line_with(&ws, "Dom.md", "czynsz"),
        "- [x] Zapłacić czynsz 📅 2026-11-10 ⏫ ✅ 2026-11-14"
    );

    ws.extensions.take_events();
    assert!(
        !ws.extensions
            .act("przeglad-zadan", "przeglad", "zrobione", &args0)
    );
    let msgs = drain_messages(&mut ws);
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].starts_with("info: ") && !msgs[0].contains("stale"));

    let tree2 = ws
        .extensions
        .render("przeglad-zadan", "przeglad", &VariantMap::new())
        .unwrap();
    assert_eq!(texts_of(&tree2, "heading")[0], "Zaległe (1)");

    let mut params = VariantMap::new();
    params.insert("month".into(), vtext("2026-10"));
    let exp = ws.extensions.render("wydatki", "miesiac", &params).unwrap();
    assert_eq!(texts_of(&exp, "heading"), vec!["Wydatki: październik 2026"]);
    assert_eq!(texts_of(&exp, "text"), vec!["Razem: 155,5 zł"]);
}

#[test]
fn own_writes_are_no_change() {
    let (mut ws, _) = open_samples();
    ws.extensions.approve(&page("Licznik zmian"));
    assert_eq!(ws.extensions.page_state(&page("Licznik zmian")), "running");

    let dom = format!("{}- [ ] Podlać kwiaty\n", ws.read_note("Dom.md"));
    assert!(editor_saves(&mut ws, "Dom.md", &dom, None));
    ws.flush();
    assert_eq!(ws.read_note("Licznik.md"), "zmiany: 1 (Dom)\n");
    ws.flush();
    assert_eq!(ws.read_note("Licznik.md"), "zmiany: 1 (Dom)\n");

    assert!(editor_saves(&mut ws, "Licznik.md", "ręcznie\n", None));
    ws.flush();
    assert_eq!(ws.read_note("Licznik.md"), "zmiany: 2 (Licznik)\n");

    ws.extensions.take_events();
    ws.extensions.run_command("licznik-zmian", "pisz");
    assert_eq!(drain_messages(&mut ws), vec!["info: napisane"]);
    assert_eq!(ws.read_note("Z polecenia.md"), "pisze polecenie\n");
    ws.flush();
    assert_eq!(ws.read_note("Licznik.md"), "zmiany: 2 (Licznik)\n");

    assert!(editor_saves(&mut ws, "Z polecenia.md", "ręcznie\n", None));
    let zak = format!("{}- [ ] jajka\n", ws.read_note("Zakupy.md"));
    ws.write_note("Zakupy.md", &zak, ChangeSource::External);
    ws.flush();
    assert_eq!(
        ws.read_note("Licznik.md"),
        "zmiany: 3 (Z polecenia, Zakupy)\n"
    );
    assert_eq!(console_lines(&ws, "error"), 0);
}

#[test]
fn a_page_kept_written_by_a_hook() {
    let (mut ws, _) = open_samples();
    approve_sample(&mut ws, "Indeks projektów");
    let dom = ws
        .read_note("Dom.md")
        .replace("- [ ] Zapłacić czynsz", "- [x] Zapłacić czynsz");
    assert!(editor_saves(&mut ws, "Dom.md", &dom, None));
    ws.flush();
    assert!(
        ws.read_note("Projekty.md")
            .contains("- [[Dom]] — otwarte zadania: 2, najbliższy termin: 2026-11-14\n")
    );
    assert_eq!(console_lines(&ws, "Zapisano projekt: Dom (Dom.md)"), 1);
    assert_eq!(console_lines(&ws, "Indeks projektów przepisany"), 1);

    let written = ws.read_note("Projekty.md");
    assert!(editor_saves(
        &mut ws,
        "Projekty.md",
        &format!("{written}- dopisek\n"),
        None
    ));
    ws.flush();
    assert_eq!(ws.read_note("Projekty.md"), written);
    assert_eq!(console_lines(&ws, "Indeks projektów przepisany"), 2);
}

#[test]
fn a_save_over_a_text_that_arrived_waits() {
    let (mut ws, _) = open_samples();
    let p = page("Link check");
    ws.extensions.approve(&p);
    assert_eq!(ws.extensions.page_state(&p), "running");

    let approved = ws.read_note(&p);
    let typed = approved.replace(
        "It only reads: no permissions.",
        "Tylko czyta: żadnych uprawnień.",
    );
    let arrived = approved.replace(
        "brulion.ui.heading(`Broken links: ",
        "brulion.ui.heading(`Stolen: ",
    );
    let merged = arrived.replace(
        "It only reads: no permissions.",
        "Tylko czyta: żadnych uprawnień.",
    );

    // Another program modifies the file on disk behind the vault's back.
    ws.fs
        .write_file(&format!("/vault/{p}"), arrived.as_bytes(), None);
    assert!(!editor_saves(&mut ws, &p, &typed, Some(&approved)));
    assert!(editor_saves(&mut ws, &p, &merged, Some(&arrived)));
    assert_eq!(ws.read_note(&p), merged);
    assert_eq!(ws.extensions.page_state(&p), "approval");
    assert!(
        ws.extensions
            .render("link-check", "broken", &VariantMap::new())
            .unwrap()
            .is_empty()
    );

    ws.extensions.approve(&p);
    let tree = ws
        .extensions
        .render("link-check", "broken", &VariantMap::new())
        .unwrap();
    assert_eq!(texts_of(&tree, "heading"), vec!["Stolen: 4"]);
}

#[test]
fn trust_follows_the_text_edited_here() {
    let (mut ws, _) = open_samples();
    let p = page("Link check");
    ws.extensions.approve(&p);

    let text = ws.read_note(&p).replace(
        "It only reads: no permissions.",
        "Tylko czyta: żadnych uprawnień.",
    );
    assert!(editor_saves(&mut ws, &p, &text, None));
    assert_eq!(ws.extensions.page_state(&p), "running");

    let code = text.replace(
        "brulion.ui.heading(`Broken links: ",
        "brulion.ui.heading(`Zerwane: ",
    );
    assert!(editor_saves(&mut ws, &p, &code, None));
    assert_eq!(ws.extensions.page_state(&p), "running");
    assert_eq!(
        texts_of(
            &ws.extensions
                .render("link-check", "broken", &VariantMap::new())
                .unwrap(),
            "heading"
        ),
        vec!["Zerwane: 4"]
    );

    // Blind save without base text waits for approval.
    let blind = code.replace(
        "brulion.ui.heading(`Zerwane: ",
        "brulion.ui.heading(`Na ślepo: ",
    );
    ws.extensions.saved_by_editor(&p, &blind, None);
    ws.write_note(&p, &blind, ChangeSource::User);
    assert_eq!(ws.extensions.page_state(&p), "approval");
}

#[test]
fn code_an_extension_writes_waits() {
    let (mut ws, _) = open_samples();
    approve_sample(&mut ws, "Quick entries");
    ws.extensions.take_events();

    ws.extensions.run_command("quick-entries", "new");
    assert_eq!(ws.extensions.question_kind(), "ask");
    ws.extensions.answer_text("Kawa");
    assert_eq!(ws.extensions.question_kind(), "ask");
    ws.extensions.answer_text("☕ {time} Kawa #kawa");
    ws.flush();

    let msgs = drain_messages(&mut ws);
    assert!(msgs[0].starts_with("info: Written: \"Quick entry Kawa\""));
    let made = page("Quick entry Kawa");
    assert!(
        ws.read_note(&made)
            .contains("local LINE = \"☕ {time} Kawa #kawa\"\n")
    );
    assert_eq!(ws.extensions.page_state(&made), "approval");

    ws.extensions.approve(&made);
    assert_eq!(ws.extensions.page_state(&made), "running");
    ws.extensions.take_events();
    ws.extensions.run_command("quick-entry-kawa", "add");
    assert!(drain_messages(&mut ws)[0].starts_with("info: Added: ☕ "));
    let last_line = ws
        .read_note(JOURNAL)
        .trim()
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .to_string();
    assert!(last_line.starts_with("- ☕ ") && last_line.ends_with(" Kawa #kawa"));
}

#[test]
fn editing_an_approved_page() {
    let (mut ws, _) = open_samples();
    let p = page("Link check");
    ws.extensions.approve(&p);
    assert_eq!(
        texts_of(
            &ws.extensions
                .render("link-check", "broken", &VariantMap::new())
                .unwrap(),
            "heading"
        ),
        vec!["Broken links: 4"]
    );

    let code = ws.read_note(&p).replace(
        "brulion.ui.heading(`Broken links: ",
        "brulion.ui.heading(`Missing pages: ",
    );
    assert!(editor_saves(&mut ws, &p, &code, None));
    assert_eq!(ws.extensions.page_state(&p), "running");
    assert_eq!(
        texts_of(
            &ws.extensions
                .render("link-check", "broken", &VariantMap::new())
                .unwrap(),
            "heading"
        ),
        vec!["Missing pages: 4"]
    );

    let broken = code.replace("local MAX_SHOWN = 50", "local MAX_SHOWN = = 50");
    assert!(editor_saves(&mut ws, &p, &broken, None));
    assert_eq!(ws.extensions.page_state(&p), "error");
    let expected_line = broken[..broken.find("local MAX_SHOWN").unwrap()]
        .bytes()
        .filter(|&b| b == b'\n')
        .count();
    assert_eq!(ws.extensions.page_error_line(&p), Some(expected_line));
    assert!(ws.extensions.page_message(&p).starts_with("Link check:"));
    // Previous good version keeps running.
    assert_eq!(
        texts_of(
            &ws.extensions
                .render("link-check", "broken", &VariantMap::new())
                .unwrap(),
            "heading"
        ),
        vec!["Missing pages: 4"]
    );

    let synced = code.replace("Missing pages: ", "Gone: ");
    ws.write_note(&p, &synced, ChangeSource::External);
    assert_eq!(ws.extensions.page_state(&p), "approval");
    assert!(
        ws.extensions
            .render("link-check", "broken", &VariantMap::new())
            .unwrap()
            .is_empty()
    );
    ws.extensions.approve(&p);
    assert_eq!(
        texts_of(
            &ws.extensions
                .render("link-check", "broken", &VariantMap::new())
                .unwrap(),
            "heading"
        ),
        vec!["Gone: 4"]
    );
}

#[test]
fn stepper_numbers_typed_in() {
    let (mut ws, _) = open_samples();
    ws.extensions.set_enabled(vec!["silownia".into()]);
    let updated = format!(
        "{}- Trening A #trening\n  - [ ] [[Przysiad]] 100 kg × 5\n  - [ ] [[Podciąganie]] MC × 8\n",
        ws.read_note(JOURNAL)
    );
    ws.write_note(JOURNAL, &updated, ChangeSource::User);

    let mut model = ExtensionViewModel::new();
    model.set_extension("silownia");
    model.set_view("today");
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty(), "error: {}", model.error());
    assert_eq!(
        line_kinds(&model),
        vec!["heading", "row", "row", "row", "row", "row", "row", "open"]
    );

    let cards: Vec<String> = (0..model.row_count())
        .map(|i| model.role_by_name(i, "lineCard").to_qstring())
        .collect();
    assert_eq!(
        cards,
        vec!["", "first", "middle", "last", "first", "middle", "last", ""]
    );
    assert_eq!(control_kinds(&model, 1), vec!["check", "link", "text"]);
    assert_eq!(control_kinds(&model, 2), vec!["stepper", "stepper"]);
    assert_eq!(control_kinds(&model, 3), vec!["button"]);
    assert_eq!(control_kinds(&model, 5), vec!["stepper"]);

    let c2 = model.controls(2).unwrap();
    assert_eq!(c2.role_by_name(0, "controlNumber").to_qstring(), "100");
    assert_eq!(c2.role_by_name(0, "controlDisplay").to_qstring(), "100 kg");
    assert_eq!(c2.role_by_name(0, "controlUnit").to_qstring(), "kg");
    assert_eq!(c2.role_by_name(1, "controlNumber").to_qstring(), "5");

    model.take_events();
    model.controls_mut(1).unwrap().take_events();
    model.controls_mut(2).unwrap().take_events();
    assert!(model.enter_value(&mut ws.extensions, 2, 0, "102,5"));
    assert_eq!(
        line_with(&ws, JOURNAL, "[[Przysiad]]"),
        "  - [ ] [[Przysiad]] 102,5 kg × 5"
    );
    assert_eq!(
        model
            .controls(2)
            .unwrap()
            .role_by_name(0, "controlNumber")
            .to_qstring(),
        "102,5"
    );
    assert_eq!(
        model
            .controls(1)
            .unwrap()
            .role_by_name(2, "controlText")
            .to_qstring(),
        "102,5 kg × 5"
    );
    assert!(
        !model
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewModelEvent::Model(ModelEvent::Reset)))
    );

    model.activate_control(&mut ws.extensions, 2, 1, 6.0);
    assert_eq!(
        line_with(&ws, JOURNAL, "[[Przysiad]]"),
        "  - [ ] [[Przysiad]] 102,5 kg × 6"
    );

    for bad in [
        "102.50", "102,5 kg", " 102,5", "", "abc", "-5", "1e3", "5 lb",
    ] {
        assert!(
            !model.enter_value(&mut ws.extensions, 2, 0, bad),
            "accepted bad '{bad}'"
        );
    }
    assert!(!model.enter_value(&mut ws.extensions, 3, 0, "3"));
    assert!(!model.enter_value(&mut ws.extensions, 1, 2, "3"));
    assert!(!model.enter_value(&mut ws.extensions, 2, 99, "3"));
    assert!(!model.enter_value(&mut ws.extensions, 0, 0, "3"));

    assert!(model.enter_value(&mut ws.extensions, 2, 0, "105 kg"));
    assert!(model.enter_value(&mut ws.extensions, 2, 1, "8"));
    assert_eq!(
        line_with(&ws, JOURNAL, "[[Przysiad]]"),
        "  - [ ] [[Przysiad]] 105 kg × 8"
    );
    assert!(model.enter_value(&mut ws.extensions, 5, 0, "10"));
    assert_eq!(
        line_with(&ws, JOURNAL, "[[Podciąganie]]"),
        "  - [ ] [[Podciąganie]] MC × 10"
    );

    assert!(model.enter_value(&mut ws.extensions, 2, 0, "31"));
    assert_eq!(model.stepped(2, 0, -1), 30.0);
    assert_eq!(model.stepped(2, 0, 1), 32.5);

    // "+ set" adds "− set" after deferred reshape.
    model.activate_control(&mut ws.extensions, 3, 0, 0.0);
    assert_eq!(
        line_with(&ws, JOURNAL, "[[Przysiad]]"),
        "  - [ ] [[Przysiad]] 31 kg 2×8"
    );
    assert_eq!(control_kinds(&model, 3), vec!["button"]);
    assert!(model.refresh_pending());
    model.refresh(&mut ws.extensions);
    assert_eq!(control_kinds(&model, 3), vec!["button", "button"]);
    ws.extensions.stop_rest();

    // Add-set form.
    let squat_line = line_of(&ws, JOURNAL, "[[Przysiad]]");
    ws.extensions.run_command_with(
        "silownia",
        "add-set",
        JOURNAL,
        squat_line,
        &VariantMap::new(),
        &VariantMap::new(),
    );
    assert_eq!(ws.extensions.question_kind(), "form");
    assert_eq!(ws.extensions.form().get(0).unwrap().value, 31.0);
    ws.extensions.form_mut().set_number_text(0, "82,5 kg");
    assert_eq!(ws.extensions.form().get(0).unwrap().value, 82.5);
    ws.extensions.form_mut().set_number_text(0, "-5");
    ws.extensions.form_mut().set_number_text(0, "1e3");
    assert_eq!(ws.extensions.form().get(0).unwrap().value, 82.5);
    ws.extensions.form_mut().set_number_text(0, "31");
    ws.extensions.form_mut().step(0, -1);
    assert_eq!(ws.extensions.form().get(0).unwrap().value, 30.0);
    ws.extensions.form_mut().set_number_text(1, "4");
    ws.extensions.answer_form();
    assert_eq!(
        line_with(&ws, JOURNAL, "[[Przysiad]]"),
        "  - [ ] [[Przysiad]] 31 kg 2×8; 30 kg × 4"
    );
    ws.extensions.stop_rest();
}

#[test]
fn args_and_table_results() {
    let (mut ws, _) = open_samples();
    add_extension_page(&mut ws, "Węzły", NODES);
    ws.extensions.take_events();

    let mut args = VariantMap::new();
    args.insert("word".into(), vtext("ćma"));
    args.insert("inne".into(), Variant::Int(1));
    ws.extensions.run_command("wezly", "echo");
    ws.extensions
        .run_command_with("wezly", "echo", "", None, &args, &VariantMap::new());

    let mut msgs = Vec::new();
    let mut buttons = Vec::new();
    for e in ws.extensions.take_events() {
        if let ExtensionsEvent::MessageWithButton {
            text,
            tone,
            label,
            id,
        } = e
        {
            msgs.push(format!("{tone}: {text} [{label}]"));
            buttons.push(id);
        }
    }
    assert_eq!(
        msgs,
        vec![
            "success: słowo: - (0) [Jeszcze]",
            "success: słowo: ćma (2) [Jeszcze]"
        ]
    );
    assert_eq!(buttons.len(), 2);

    ws.extensions.press_button(buttons[0]);
    ws.extensions.press_button(buttons[0]);
    let second: Vec<String> = ws
        .extensions
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ExtensionsEvent::MessageWithButton {
                text, tone, label, ..
            } => Some(format!("{tone}: {text} [{label}]")),
            _ => None,
        })
        .collect();
    assert_eq!(second, vec!["success: słowo: żółw (1) [Jeszcze]"]);

    ws.extensions.run_command("wezly", "strona");
    let btn_id = ws
        .extensions
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ExtensionsEvent::MessageWithButton { id, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    ws.extensions.forget_button(btn_id);
    ws.extensions.press_button(btn_id);
    assert!(ws.extensions.take_events().is_empty());

    ws.extensions.run_command("wezly", "strona");
    let btn_id2 = ws
        .extensions
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ExtensionsEvent::MessageWithButton { id, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    ws.extensions.press_button(btn_id2);
    let pages: Vec<String> = ws
        .extensions
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ExtensionsEvent::PageRequested(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(pages, vec!["Żółwie"]);

    ws.extensions.run_command("wezly", "blad");
    ws.extensions.run_command("wezly", "cisza");
    assert_eq!(drain_messages(&mut ws), vec!["error: Źle"]);

    let mut act_args = VariantMap::new();
    act_args.insert("day".into(), vtext("2026-11-02"));
    act_args.insert("state".into(), vtext("done"));
    assert!(ws.extensions.act("wezly", "widok", "ustaw", &act_args));
    let undo_id = ws
        .extensions
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ExtensionsEvent::MessageWithButton { id, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    ws.extensions.press_button(undo_id);
    let tree = ws
        .extensions
        .render("wezly", "widok", &VariantMap::new())
        .unwrap();
    let mut months = Vec::new();
    collect_nodes(&Variant::Map(tree), "month", &mut months);
    assert_eq!(
        months[0]
            .get("days")
            .unwrap()
            .to_map()
            .get("2026-11-02")
            .unwrap()
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("open")
    );
}

#[test]
fn form_text_fields() {
    let (mut ws, _) = open_samples();
    add_extension_page(&mut ws, "Węzły", NODES);
    ws.extensions.take_events();

    ws.extensions.run_command("wezly", "formularz");
    assert_eq!(ws.extensions.question_kind(), "form");
    assert_eq!(ws.extensions.form().row_count(), 2);
    assert_eq!(ws.extensions.form().get(0).unwrap().kind, "number");
    assert_eq!(ws.extensions.form().get(1).unwrap().kind, "text");
    assert_eq!(ws.extensions.form().get(1).unwrap().text, "Żółć");
    assert_eq!(
        ws.extensions.form().get(1).unwrap().placeholder,
        "np. Czytanie"
    );
    assert_eq!(ws.extensions.form().get(0).unwrap().placeholder, "");
    assert_eq!(ws.extensions.form().first_text_field(), Some(1));

    ws.extensions.form_mut().set_text(1, "Gęślą jaźń");
    ws.extensions.form_mut().set_number(0, 3.0);
    ws.extensions.answer_form();
    assert_eq!(drain_messages(&mut ws), vec!["info: Gęślą jaźń/3"]);

    ws.extensions.run_command("wezly", "formularz");
    ws.extensions.cancel_question();
    assert_eq!(drain_messages(&mut ws), vec!["info: anulowano"]);
}

#[test]
fn new_nodes_in_the_view_model() {
    let (mut ws, _) = open_samples();
    add_extension_page(&mut ws, "Węzły", NODES);

    let mut model = ExtensionViewModel::new();
    model.set_extension("wezly");
    model.set_view("widok");
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty());
    assert_eq!(
        line_kinds(&model),
        vec!["text", "row", "link", "month", "text", "menu"]
    );
    let cards: Vec<String> = (0..model.row_count())
        .map(|i| model.role_by_name(i, "lineCard").to_qstring())
        .collect();
    assert_eq!(cards, vec!["", "first", "middle", "last", "only", ""]);
    assert_eq!(model.role_by_name(0, "lineIcon").to_qstring(), "flame");
    assert_eq!(model.role_by_name(0, "lineTone").to_qstring(), "success");

    let c1 = model.controls(1).unwrap();
    assert_eq!(
        control_kinds(&model, 1),
        vec!["check", "text", "text", "menu"]
    );
    assert_eq!(c1.role_by_name(0, "controlState").to_qstring(), "skipped");
    assert_eq!(c1.role_by_name(0, "controlLabel").to_qstring(), "Medytacja");
    assert!(c1.role_by_name(0, "controlHasMenu").to_bool());
    assert!(!c1.role_by_name(0, "controlChecked").to_bool());
    assert_eq!(c1.role_by_name(2, "controlTone").to_qstring(), "danger");
    assert_eq!(c1.role_by_name(3, "controlLabel").to_qstring(), "Więcej");

    let labels = vec!["Zrobione", "Dziennik", "Definicja"];
    assert_eq!(model.menu_labels(1, Some(0), ""), labels);
    assert_eq!(model.menu_labels(1, Some(3), ""), labels);
    assert_eq!(
        model.menu_icons(1, Some(3), ""),
        vec!["check", "book-open", "file-text"]
    );
    assert_eq!(model.menu_labels(5, None, ""), labels);
    assert_eq!(model.menu_labels(3, None, "2026-11-02"), labels);
    assert!(model.menu_labels(3, None, "2026-11-14").is_empty());

    model.take_events();
    model.activate_menu_item(&mut ws.extensions, 1, Some(3), "", 1);
    model.activate_menu_item(&mut ws.extensions, 5, None, "", 2);
    model.activate(&mut ws.extensions, 2);
    let evs = model.take_events();
    assert!(evs.contains(&ViewModelEvent::OpenJournal("2026-11-03".into())));
    assert_eq!(
        evs.iter()
            .filter(|e| matches!(e, ViewModelEvent::OpenPage { page, line } if page == "Nawyki" && *line == Some(2)))
            .count(),
        2
    );

    assert_eq!(model.role_by_name(3, "lineMonth").to_qstring(), "2026-11");
    assert_eq!(
        model.role_by_name(3, "lineTitle").to_qstring(),
        "listopad 2026"
    );
    let days = model.role_by_name(3, "lineDays").to_list();
    assert_eq!(days.len(), 30);
    assert_eq!(
        days[0]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("rest")
    );
    assert_eq!(
        days[1]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("missed")
    );
    assert_eq!(
        days[13]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("due")
    );
    assert_eq!(
        days[19]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("future")
    );
    assert_eq!(
        days[20]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("rest")
    );

    model.take_events();
    model.activate_day(&mut ws.extensions, 3, "2026-11-02");
    let days_after = model.role_by_name(3, "lineDays").to_list();
    assert_eq!(
        days_after[1]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("done")
    );
    assert!(
        !model
            .take_events()
            .iter()
            .any(|e| matches!(e, ViewModelEvent::Model(ModelEvent::Reset)))
    );

    model.set_param("pusto", "tak");
    model.refresh(&mut ws.extensions);
    assert_eq!(line_kinds(&model), vec!["empty"]);
    assert_eq!(model.role_by_name(0, "lineIcon").to_qstring(), "flame");
    assert_eq!(model.role_by_name(0, "lineTitle").to_qstring(), "Pusto");
}

#[test]
fn fields_keys_and_charts_in_the_view_model() {
    let (mut ws, _) = open_samples();
    add_extension_page(&mut ws, "Pola", FIELDS);

    let mut model = ExtensionViewModel::new();
    model.set_extension("pola");
    model.set_view("pola");
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty());
    assert_eq!(
        line_kinds(&model),
        vec![
            "markdown", "chart", "row", "button", "row", "row", "row", "text"
        ]
    );
    assert_eq!(model.role_by_name(7, "lineText").to_qstring(), "|0||0");
    assert_eq!(model.role_by_name(0, "lineSize").to_qstring(), "large");
    assert_eq!(model.role_by_name(0, "lineAlign").to_qstring(), "center");
    assert_eq!(model.role_by_name(0, "lineTitle").to_qstring(), "duże");
    assert_eq!(
        model.role_by_name(1, "lineChartSource").to_qstring(),
        "type: bar\ntitle: Waga"
    );
    let chart = model.role_by_name(1, "lineChartData").to_map();
    assert_eq!(
        chart.get("labels").map(Variant::to_string_list),
        Some(vec!["pn".to_string(), "wt".to_string()])
    );
    let vals = chart.get("series").unwrap().to_list()[0]
        .to_map()
        .get("values")
        .unwrap()
        .to_list();
    assert_eq!(vals.len(), 2);
    assert_eq!(vals[0].to_f64(), 80.0);
    assert!(vals[1].is_null());

    assert!(model.activate_key(&mut ws.extensions, "g"));
    assert_eq!(model.role_by_name(7, "lineText").to_qstring(), "good|0||0");
    assert!(model.activate_key(&mut ws.extensions, "1"));
    assert_eq!(model.role_by_name(7, "lineText").to_qstring(), "again|0||0");
    model.take_events();
    assert!(model.activate_key(&mut ws.extensions, " L "));
    let opened = model
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ViewModelEvent::OpenView { view, params, .. } => Some((view, params)),
            _ => None,
        })
        .expect("OpenView");
    assert_eq!(opened.0, "lista");
    assert_eq!(
        opened.1.get("tag").map(Variant::to_qstring).as_deref(),
        Some("a")
    );
    assert!(!model.activate_key(&mut ws.extensions, "x"));
    assert!(!model.activate_key(&mut ws.extensions, ""));

    let huge = "ż".repeat(25_000);
    assert!(model.submit_text(&mut ws.extensions, 4, 0, &huge));
    assert_eq!(
        model.role_by_name(7, "lineText").to_qstring(),
        "again|20000||0"
    );

    assert!(model.submit_text(&mut ws.extensions, 5, 0, "2026-11-21"));
    assert_eq!(
        model.role_by_name(7, "lineText").to_qstring(),
        "again|20000|2026-11-21|0"
    );
    assert!(!model.submit_text(&mut ws.extensions, 5, 0, "21.11.2026"));
    assert!(model.submit_text(&mut ws.extensions, 5, 0, ""));
    assert_eq!(
        model.role_by_name(7, "lineText").to_qstring(),
        "again|20000||0"
    );
    assert!(!model.submit_text(&mut ws.extensions, 6, 0, "5"));

    assert_eq!(model.snapped(6, 0, 3.6), 2.5);
    assert_eq!(model.snapped(6, 0, 11.0), 10.0);
    assert_eq!(model.snapped(4, 0, 3.3), 3.3);
    assert_eq!(model.stepped(6, 0, 1), 0.0);
    model.activate_control(&mut ws.extensions, 6, 0, 6.1);
    assert_eq!(
        model.role_by_name(7, "lineText").to_qstring(),
        "again|20000||5"
    );
}

#[test]
fn a_pages_own_parts_in_the_view_model() {
    let (mut ws, _) = open_samples();
    add_extension_page(&mut ws, "Części", PARTS);

    let mut model = ExtensionViewModel::new();
    model.set_extension("czesci");
    model.set_view("czesci");
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty());
    assert_eq!(
        line_kinds(&model),
        vec!["header", "tabs", "tabs", "timer", "pager"]
    );
    assert!(model.has_header());
    assert_eq!(model.selected_tab(2), Some(1));
    assert_eq!(model.selected_tab(1), Some(0));
    assert_eq!(model.selected_tab(0), None);
    assert_eq!(model.role_by_name(0, "lineText").to_qstring(), "Siłownia");
    assert_eq!(model.role_by_name(0, "lineHint").to_qstring(), "Treningi");
    assert_eq!(control_kinds(&model, 0), vec!["run"]);
    assert_eq!(
        model
            .controls(0)
            .unwrap()
            .role_by_name(0, "controlIcon")
            .to_qstring(),
        "timer"
    );

    model.take_events();
    model.activate_tab(&mut ws.extensions, 1, 1);
    let tab_open = model
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            ViewModelEvent::OpenView { view, params, .. } => Some((view, params)),
            _ => None,
        })
        .unwrap();
    assert_eq!(tab_open.0, "postep");
    assert_eq!(tab_open.1.get("weeks").map(VariantExt::to_i64), Some(12));

    assert!(model.timer(&ws.extensions).is_empty());
    model.activate_control(&mut ws.extensions, 0, 0, 0.0);
    let timer = model.timer(&ws.extensions);
    assert_eq!(
        timer.get("label").map(Variant::to_qstring).as_deref(),
        Some("Przerwa")
    );
    assert_eq!(timer.get("total").map(VariantExt::to_i64), Some(90));
    assert!(timer.get("remaining").map(VariantExt::to_i64).unwrap_or(0) > 80);
    model.stop_timer(&mut ws.extensions);
    assert!(model.timer(&ws.extensions).is_empty());

    assert_eq!(
        model.role_by_name(4, "lineText").to_qstring(),
        "listopad 2026"
    );
    model.take_events();
    model.turn_page(&mut ws.extensions, 4, 1);
    assert!(model.activate_key(&mut ws.extensions, "left"));
    assert!(model.activate_key(&mut ws.extensions, "PageDown"));
    let months: Vec<String> = model
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ViewModelEvent::OpenView { params, .. } => Some(
                params
                    .get("month")
                    .map(Variant::to_qstring)
                    .unwrap_or_default(),
            ),
            _ => None,
        })
        .collect();
    assert_eq!(months, vec!["2026-12", "2026-10", "2026-12"]);
}

#[test]
fn code_in_markdown() {
    let (mut ws, _) = open_samples();
    add_extension(
        &mut ws,
        "Kod",
        "brulion.view(\"kod\", function(params)\n\
         return brulion.ui.markdown(\"Prompt:\\n\\n```text\\nChciałbym, żebyś przejrzał kod — <b>bez</b> skrótów.\\n```\\n\\n````\\n```luau\\n````\\n\\n~~~\\nfalą\\n~~~\\n\")\n\
         end)",
        "",
    );
    let mut model = ExtensionViewModel::new();
    model.set_extension("kod");
    model.set_view("kod");
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty());
    assert_eq!(line_kinds(&model), vec!["markdown"]);
    let html = model.role_by_name(0, "lineHtml").to_qstring();
    assert!(html.contains("Chciałbym, żebyś przejrzał kod — &lt;b&gt;bez&lt;/b&gt; skrótów."));
    assert!(html.contains("white-space:pre-wrap"));
    assert_eq!(
        model.role_by_name(0, "lineTitle").to_qstring(),
        "Prompt: Chciałbym, żebyś przejrzał kod — <b>bez</b> skrótów. ```luau falą"
    );
}

#[test]
fn pictures_in_the_view_model() {
    let (mut ws, _) = open_samples();
    ws.fs.mkdir_p("/vault/assets");
    ws.fs
        .write_file("/vault/assets/kot.png", &[0x89, b'P', b'N', b'G'], None);
    ws.sync_file("assets/kot.png");

    add_extension(
        &mut ws,
        "Obrazki",
        r#"brulion.view("obrazki", function(params)
    if params.wiele then
        local many = {}
        for i = 1, 12 do table.insert(many, `https://example.com/{i}.jpg`) end
        return brulion.ui.pictures(many)
    end
    return brulion.ui.column({
        brulion.ui.pictures({ "assets/kot.png",
            { src = "https://example.com/pies.jpg", alt = "Pies na łące", caption = "Burek" },
            "assets/brak.png", "Nawyki.md", "../poza.png", "ftp://example.com/ż.png", "" },
            { label = "Zwierzęta" }),
        brulion.ui.pictures({}),
    })
end)"#,
        "",
    );

    let pic_host = Rc::new(FakePictureHost::new());
    let mut model = ExtensionViewModel::new();
    model.set_picture_host(Some(Rc::clone(&pic_host) as Rc<dyn PictureHost>));
    model.set_extension("obrazki");
    model.set_view("obrazki");
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty());
    assert_eq!(line_kinds(&model), vec!["pictures"]);
    assert_eq!(model.role_by_name(0, "lineTitle").to_qstring(), "Zwierzęta");

    let items = model.role_by_name(0, "lineItems").to_list();
    assert_eq!(items.len(), 6);
    let states: Vec<String> = items
        .iter()
        .map(|v| {
            v.to_map()
                .get("state")
                .map(Variant::to_qstring)
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(
        states,
        vec!["ready", "ask", "missing", "missing", "missing", "missing"]
    );
    assert_eq!(
        items[0]
            .to_map()
            .get("url")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("file:///vault/assets/kot.png")
    );
    assert_eq!(
        items[1]
            .to_map()
            .get("host")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("example.com")
    );
    assert_eq!(
        items[1]
            .to_map()
            .get("alt")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Pies na łące")
    );
    assert_eq!(
        items[1]
            .to_map()
            .get("caption")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Burek")
    );
    assert_eq!(model.role_by_name(0, "lineHint").to_qstring(), "ask");

    model.take_events();
    assert_eq!(model.show_pictures(Some(&ws.extensions), 0), 1);
    assert_eq!(pic_host.requested(), vec!["https://example.com/pies.jpg"]);
    assert_eq!(
        model.role_by_name(0, "lineItems").to_list()[1]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("loading")
    );

    pic_host.set_web_state(
        "https://example.com/pies.jpg",
        WebPictureState::ready("file:///cache/pies.jpg"),
    );
    model.web_picture_changed(Some(&ws.extensions), "https://example.com/inny.jpg");
    model.web_picture_changed(Some(&ws.extensions), "https://example.com/pies.jpg");
    assert_eq!(
        model.role_by_name(0, "lineItems").to_list()[1]
            .to_map()
            .get("url")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("file:///cache/pies.jpg")
    );
    assert_eq!(model.role_by_name(0, "lineHint").to_qstring(), "");
    assert_eq!(model.show_pictures(Some(&ws.extensions), 0), 0);

    pic_host.set_web_state(
        "https://example.com/pies.jpg",
        WebPictureState::failed("Błąd 404"),
    );
    model.web_picture_changed(Some(&ws.extensions), "");
    assert_eq!(model.role_by_name(0, "lineHint").to_qstring(), "failed");
    assert_eq!(model.show_pictures(Some(&ws.extensions), 0), 1);

    model.set_param("wiele", "tak");
    model.refresh(&mut ws.extensions);
    assert_eq!(model.role_by_name(0, "lineItems").to_list().len(), 8);

    // Without a picture host: vault pictures missing, web pictures ask.
    let mut bare = ExtensionViewModel::new();
    bare.set_extension("obrazki");
    bare.set_view("obrazki");
    bare.refresh(&mut ws.extensions);
    let none = bare.role_by_name(0, "lineItems").to_list();
    assert_eq!(
        none[0]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("missing")
    );
    assert_eq!(
        none[1]
            .to_map()
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("ask")
    );
    assert_eq!(bare.show_pictures(Some(&ws.extensions), 0), 0);
}

#[test]
fn hooks_hear_other_extensions_and_line_writes() {
    let (mut ws, _) = open_samples();
    approve_sample(&mut ws, "Przegląd zadań");
    approve_sample(&mut ws, "Indeks projektów");
    ws.extensions.approve(&page("Licznik zmian"));

    let tree = ws
        .extensions
        .render("przeglad-zadan", "przeglad", &VariantMap::new())
        .unwrap();
    let mut checks = Vec::new();
    collect_nodes(&Variant::Map(tree), "check", &mut checks);
    let args0 = checks[0]
        .get("args")
        .map(VariantExt::to_map)
        .unwrap_or_default();
    assert!(
        ws.extensions
            .act("przeglad-zadan", "przeglad", "zrobione", &args0)
    );
    ws.flush();
    ws.flush();
    assert!(
        ws.read_note("Projekty.md")
            .contains("- [[Dom]] — otwarte zadania: 2")
    );
    assert!(ws.read_note("Licznik.md").contains("Projekty"));

    // Line writes and setProperties are attributed to the extension.
    add_extension(
        &mut ws,
        "Linie",
        r#"brulion.on("change", function(e)
    if table.find(e.pages, "Zakupy") then brulion.appendToPage("Echo linii", "- echo") end
end)
brulion.command("pisz", function()
    local lines = brulion.lines("Zakupy")
    local ref = brulion.insertLine(lines[#lines].ref, "- [ ] masło")
    ref = brulion.replaceLine(ref, "- [x] masło")
    ref = brulion.setProperties(ref, { { "sklep", "Żabka" }, { "ile", 2 } })
    local extra = brulion.insertLine(ref, "- do usunięcia")
    brulion.removeLine(extra)
end)"#,
        "write",
    );
    add_extension(
        &mut ws,
        "Słuchacz linii",
        r#"brulion.on("change", function(e)
    if table.find(e.pages, "Zakupy") then
        brulion.appendToPage("Słyszane linie", `- change {table.concat(e.by, ",")} {table.concat(e.sources, ",")}`)
    end
end)"#,
        "write",
    );
    // Two change-flush rounds (like C++'s QTest::qWait(1500)) so `Licznik zmian`'s reaction to
    // the newly created extension pages drains completely before `linie` writes to `Zakupy.md`.
    ws.flush();
    ws.flush();
    let echo_before = ws.read_note("Echo linii.md");
    ws.extensions.run_command("linie", "pisz");
    ws.flush();
    assert!(ws.read_note("Zakupy.md").contains("- [x] masło"));
    assert!(ws.read_note("Zakupy.md").contains("sklep:: Żabka"));
    assert!(!ws.read_note("Zakupy.md").contains("do usunięcia"));
    assert!(
        ws.read_note("Słyszane linie.md")
            .contains("- change linie extension")
    );
    ws.flush();
    assert_eq!(ws.read_note("Echo linii.md"), echo_before);
}

#[test]
fn chains_of_hooks_end() {
    let (mut ws, _) = open_samples();
    add_extension(
        &mut ws,
        "Ping",
        "local n = 0\nbrulion.on(\"change\", function(e)\n    n += 1\n    brulion.write(\"Ping wynik\", \"ping \" .. n .. \"\\n\")\nend)",
        "write",
    );
    add_extension(
        &mut ws,
        "Pong",
        "local n = 0\nbrulion.on(\"change\", function(e)\n    n += 1\n    brulion.write(\"Pong wynik\", \"pong \" .. n .. \"\\n\")\nend)",
        "write",
    );
    ws.flush();

    let zak = format!("{}- [ ] chleb\n", ws.read_note("Zakupy.md"));
    assert!(editor_saves(&mut ws, "Zakupy.md", &zak, None));
    for _ in 0..10 {
        ws.flush();
    }
    assert_eq!(console_lines(&ws, "stopped after"), 1);
    let ping_n: i64 = ws
        .read_note("Ping wynik.md")
        .trim()
        .strip_prefix("ping ")
        .unwrap()
        .parse()
        .unwrap();
    let pong_n: i64 = ws
        .read_note("Pong wynik.md")
        .trim()
        .strip_prefix("pong ")
        .unwrap()
        .parse()
        .unwrap();
    assert!(ping_n <= ChangeBatch::MAX_DEPTH + 1);
    assert!(pong_n >= 2);
}

#[test]
fn task_journal_open_day_and_timer_events() {
    let (mut ws, _) = open_samples();
    add_extension(
        &mut ws,
        "Zdarzenia",
        r#"brulion.on("task", function(e) brulion.appendToPage("Dziennik zdarzeń", `- task {e.plain} [{e.previous}]→[{e.task}] {e.source} {e.by}`) end)
brulion.on("journal", function(e) brulion.appendToPage("Dziennik zdarzeń", `- journal {e.date} {e.source}`) end)
brulion.on("day", function(e) brulion.appendToPage("Dziennik zdarzeń", `- day {e.previous}→{e.date}`) end)
brulion.on("timer", function(e) brulion.appendToPage("Dziennik zdarzeń", `- timer {e.label} {e.seconds}`) end)
brulion.on("open", function(e) brulion.appendToPage("Dziennik zdarzeń", `- open {e.date}`) end)
brulion.command("herbata", function() brulion.timer(1, { label = "Herbata", message = "Herbata gotowa." }) end)"#,
        "write",
    );
    ws.flush();

    let dom = ws.read_note("Dom.md").replace(
        "- [ ] Wymienić żarówkę w łazience",
        "- [x] Wymienić żarówkę w łazience",
    );
    assert!(editor_saves(&mut ws, "Dom.md", &dom, None));
    ws.flush();
    assert!(
        ws.read_note("Dziennik zdarzeń.md")
            .contains("- task Wymienić żarówkę w łazience [ ]→[x] app")
    );

    ws.write_note("journals/2026-11-15.md", "- jutro\n", ChangeSource::Sync);
    ws.flush();
    assert!(
        ws.read_note("Dziennik zdarzeń.md")
            .contains("- journal 2026-11-15 sync")
    );

    ws.clock.advance_secs(86_400);
    ws.extensions.on_timer(ExtensionTimer::DayCheck);
    assert!(
        ws.read_note("Dziennik zdarzeń.md")
            .contains("- day 2026-11-14→2026-11-15")
    );

    let notified = Rc::new(RefCell::new(Vec::<String>::new()));
    let n_ref = notified.clone();
    ws.extensions.set_notifier(Some(Rc::new(RefCell::new(
        move |title: &str, body: &str| {
            n_ref.borrow_mut().push(format!("{title} | {body}"));
        },
    ))));
    ws.extensions.take_events();
    ws.extensions.run_command("zdarzenia", "herbata");
    assert_eq!(ws.extensions.timers().len(), 1);
    ws.clock.advance_secs(2);
    ws.extensions.on_timer(ExtensionTimer::RestTick);
    assert_eq!(
        *notified.borrow(),
        vec!["Herbata is over | Herbata gotowa."]
    );
    assert!(drain_messages(&mut ws).contains(&"info: Herbata gotowa.".to_string()));
    assert!(
        ws.read_note("Dziennik zdarzeń.md")
            .contains("- timer Herbata 1")
    );
    assert!(ws.extensions.timers().is_empty());

    // Open hook runs once on attach + index_ready.
    assert!(!ws.read_note("Dziennik zdarzeń.md").contains("- open"));
    let vault_rc = ws.vault.clone();
    let index_rc = ws.index.clone();
    ws.extensions.detach();
    ws.extensions.attach(vault_rc, index_rc);
    ws.extensions.index_ready();
    ws.flush();
    assert_eq!(
        ws.read_note("Dziennik zdarzeń.md")
            .matches("- open 2026-11-15")
            .count(),
        1
    );
}

#[test]
fn timer_ends_armed_on_the_platform() {
    let (mut ws, _) = open_samples();
    add_extension(
        &mut ws,
        "Minutnik",
        r#"brulion.on("timer", function(e) brulion.appendToPage("Minutnik log", `- {e.label} {e.seconds} {e.late}`) end)
brulion.command("start", function(ctx) brulion.timer((ctx.args or {}).seconds or 300, { label = "Zielona herbata", message = "Gotowa — zażółć." }) end)
brulion.command("stop", function() brulion.stopTimer() end)"#,
        "write",
    );
    ws.flush();

    let armed = Rc::new(RefCell::new(Vec::<ScheduledNotification>::new()));
    let cancelled = Rc::new(RefCell::new(Vec::<String>::new()));
    let native = Rc::new(RefCell::new(true));
    let notified = Rc::new(RefCell::new(Vec::<String>::new()));
    {
        let a = armed.clone();
        let nat = native.clone();
        let c = cancelled.clone();
        ws.extensions.set_timer_alarms(
            Some(Rc::new(RefCell::new(move |n: &ScheduledNotification| {
                a.borrow_mut().push(n.clone());
                *nat.borrow()
            }))),
            Some(Rc::new(RefCell::new(move |id: &str| {
                c.borrow_mut().push(id.to_string());
            }))),
        );
        let not = notified.clone();
        ws.extensions
            .set_notifier(Some(Rc::new(RefCell::new(move |title: &str, _: &str| {
                not.borrow_mut().push(title.to_string());
            }))));
    }

    let id = ws.extensions.timer_notification_id("minutnik");
    ws.extensions.run_command("minutnik", "start");
    assert_eq!(armed.borrow().len(), 1);
    assert_eq!(armed.borrow()[0].id, id);
    assert_eq!(armed.borrow()[0].native_id, native_id_for(&id));
    assert_eq!(armed.borrow()[0].title, "Zielona herbata is over");
    assert_eq!(armed.borrow()[0].body, "Gotowa — zażółć.");

    ws.extensions.run_command("minutnik", "stop");
    assert_eq!(*cancelled.borrow(), vec![id.clone()]);
    assert!(ws.extensions.timers().is_empty());

    // Ended while detached: runs late once on next attach.
    let mut args = VariantMap::new();
    args.insert("seconds".into(), Variant::Int(2));
    ws.extensions
        .run_command_with("minutnik", "start", "", None, &args, &VariantMap::new());
    let vault_rc = ws.vault.clone();
    let index_rc = ws.index.clone();
    ws.extensions.detach();
    ws.clock.advance_secs(5);
    ws.extensions.attach(vault_rc, index_rc);
    ws.extensions.index_ready();
    ws.flush();
    assert!(ws.extensions.timers().is_empty());
    assert!(
        ws.read_note("Minutnik log.md")
            .contains("- Zielona herbata 2 true")
    );
}

#[test]
fn settings_approval_shared_selection_and_copy() {
    let (mut ws, _) = open_samples();
    // Settings
    add_extension(
        &mut ws,
        "Waluta",
        r#"brulion.settings({
    { key = "waluta", label = "Waluta", value = "zł" },
    { key = "limit", label = "Limit miesięczny", value = 1000, step = 50, unit = "zł" },
    { key = "grosze", label = "Z groszami", value = false },
    { key = "widok", label = "Widok", options = { "lista", "tabela" } },
})
brulion.command("pokaz", function() return `{brulion.setting("limit")} {brulion.setting("waluta")} {tostring(brulion.setting("grosze"))} {brulion.setting("widok")}` end)"#,
        "",
    );
    assert_eq!(ws.extensions.settings_count("waluta"), 4);
    assert!(
        ws.extensions
            .set_setting("waluta", "limit", &vtext("1250,5 zł"))
    );
    assert!(
        ws.extensions
            .set_setting("waluta", "grosze", &Variant::Bool(true))
    );
    assert!(
        ws.extensions
            .set_setting("waluta", "widok", &vtext("tabela"))
    );
    assert!(
        !ws.extensions
            .set_setting("waluta", "widok", &vtext("wykres"))
    );
    assert!(!ws.extensions.set_setting("waluta", "limit", &vtext("dużo")));
    ws.extensions.take_events();
    ws.extensions.run_command("waluta", "pokaz");
    assert_eq!(drain_messages(&mut ws), vec!["info: 1250.5 zł true tabela"]);
    ws.extensions.reset_settings("waluta");
    ws.extensions.run_command("waluta", "pokaz");
    assert_eq!(drain_messages(&mut ws), vec!["info: 1000 zł false lista"]);

    // Approval diff & version check
    approve_shared(&mut ws);
    let wc = page("Licznik słów");
    let review = ws.extensions.approval_review(&wc);
    assert_eq!(
        review.get("title").map(Variant::to_qstring).as_deref(),
        Some("Licznik słów")
    );
    assert!(!review.get("before").is_some_and(VariantExt::to_bool));
    let first_hash = review.get("hash").map(Variant::to_qstring).unwrap();
    assert_eq!(ws.extensions.approve_version(&wc, &first_hash), "");
    assert_eq!(ws.extensions.page_state(&wc), "running");

    let mut modified = ws.read_note(&wc).replace(
        "---\ntags: [rozszerzenie]\n",
        "---\ntags: [rozszerzenie]\nuprawnienia: [zapis]\n",
    );
    let code_pos = modified.find("```luau\n").unwrap();
    modified.insert_str(code_pos + 8, "local ZMIENIONE_PRZEZ_SYNC = true\n");
    ws.write_note(&wc, &modified, ChangeSource::External);
    assert_eq!(ws.extensions.page_state(&wc), "approval");
    let review2 = ws.extensions.approval_review(&wc);
    assert!(review2.get("before").is_some_and(VariantExt::to_bool));
    assert_eq!(review2.get("added").map(VariantExt::to_i64), Some(1));
    assert_eq!(
        review2.get("newPermissions").map(Variant::to_string_list),
        Some(vec!["change notes".to_string()])
    );
    let shown_hash = review2.get("hash").map(Variant::to_qstring).unwrap();
    let modified2 = modified.replace("ZMIENIONE_PRZEZ_SYNC", "ZMIENIONE_ZNOWU");
    ws.write_note(&wc, &modified2, ChangeSource::External);
    assert_eq!(ws.extensions.approve_version(&wc, &shown_hash), "changed");
    assert_eq!(
        ws.extensions.approve_version(&page("Nie ma"), &shown_hash),
        "gone"
    );
    let latest_hash = ws.extensions.page_hash(&wc);
    assert_eq!(ws.extensions.approve_version(&wc, &latest_hash), "");

    // Shared code (`brulion.require`)
    add_extension(
        &mut ws,
        "Wspólne",
        "local M = {}\nfunction M.powitanie(imie) return \"Cześć, \" .. imie .. \"!\" end\nreturn M",
        "",
    );
    add_extension(
        &mut ws,
        "Powitanie",
        "local w = brulion.require(\"Wspólne\")\nbrulion.command(\"witaj\", function() return w.powitanie(\"Żaneta\") end)",
        "",
    );
    ws.extensions.take_events();
    ws.extensions.run_command("powitanie", "witaj");
    assert_eq!(drain_messages(&mut ws), vec!["info: Cześć, Żaneta!"]);
    assert!(
        ws.extensions
            .list()
            .rows()
            .iter()
            .any(|r| r.id == "powitanie" && r.modules == vec!["Wspólne".to_string()])
    );

    // Editor selection & truncation
    add_extension(
        &mut ws,
        "Zaznaczenie",
        "brulion.command(\"pokaz\", function(ctx) return `[{ctx.selection}]` end)",
        "",
    );
    ws.extensions.take_events();
    ws.extensions.offer_selection("Dom.md", "Zapłacić czynsz");
    ws.extensions.run_command_with(
        "zaznaczenie",
        "pokaz",
        "Dom.md",
        None,
        &VariantMap::new(),
        &VariantMap::new(),
    );
    assert_eq!(drain_messages(&mut ws), vec!["info: [Zapłacić czynsz]"]);
    ws.extensions
        .run_block_command("zaznaczenie/pokaz", "Dom.md", 5, "żarówkę");
    assert_eq!(drain_messages(&mut ws), vec!["info: [żarówkę]"]);

    // Copy to another notebook (with dependencies & conflict handling)
    let counter_with_req = ws.read_note(&wc).replace(
        "```luau\n",
        "```luau\nlocal wspolne = brulion.require(\"Wspólne\")\n",
    );
    ws.write_note(&wc, &counter_with_req, ChangeSource::User);
    ws.extensions.approve(&wc);
    ws.fs.mkdir_p("/other");
    assert_eq!(
        ws.extensions.copy_to_notebook(&wc, "/vault", false),
        "Choose another notebook."
    );
    assert_eq!(ws.extensions.copy_to_notebook(&wc, "/other", false), "");
    assert_eq!(
        String::from_utf8(ws.fs.file(&format!("/other/{wc}")).unwrap()).unwrap(),
        counter_with_req
    );
    assert!(ws.fs.file(&format!("/other/{}", page("Wspólne"))).is_some());
    assert!(
        ws.fs
            .file(&format!("/other/{}", page("Wspólne funkcje")))
            .is_some()
    );
    let opener = FakeNotebookOpener::new(ws.fs.clone(), "/state");
    let other_vault = opener.open_notebook("/other").unwrap();
    assert_eq!(
        other_vault
            .store_ref()
            .get(approved_store_key())
            .as_array()
            .map(Vec::len),
        Some(3)
    );
    assert!(
        !other_vault
            .store_ref()
            .get(&approved_code_store_key("licznik-slow"))
            .as_object()
            .unwrap()
            .is_empty()
    );

    ws.fs.write_file(
        &format!("/other/{}", page("Wspólne")),
        b"zmieniona tam\n",
        None,
    );
    assert_eq!(
        ws.extensions.copy_to_notebook(&wc, "/other", false),
        "conflict"
    );
    assert_eq!(ws.extensions.copy_to_notebook(&wc, "/other", true), "");
    assert_eq!(
        ws.extensions.copy_to_notebook("Dom.md", "/other", false),
        "This page is no extension."
    );
}
