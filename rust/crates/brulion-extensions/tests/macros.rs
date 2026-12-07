//! Macros and template variables of extensions (`tst_extensions_macros.cpp`; docs/EXTENSIONS.md
//! "Macros", docs/TEMPLATES.md "Variables of extensions") on a real notebook: `brulion.macro` /
//! `brulion.variable` and their meta, what a call reads (the engine's recording), the bounds of a
//! call (time, no writes, no questions), what a value shows (`macro_view_from`: escaped pieces,
//! bounded), the macro cache and its per-page bound, hostile extensions; the new nodes of
//! `brulion.ui` and views as side panels.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::macros::{
    MACRO_TIMEOUT_MS, MAX_MACRO_CHARACTERS, MAX_MACRO_PIECES, MAX_MACROS_PER_PAGE, MacroCache,
    MacroRequest, macro_view_from, variable_text_from,
};
use brulion_extensions::{Extension, Reads, Status, Variant, VariantExt, VariantMap, vmap, vtext};
use brulion_markdown::{
    MacroPieceKind, MacroView, MacroViewState, macro_arguments, macro_view_text,
};
use brulion_util::strings::utf16_len;
use common::nb::{Nb, ROOT, options_at};
use jiff::civil::date;

const SOURCE: &str = r##"
-- The gym's record of an exercise: the heaviest set of the journal's lines "Przysiad: 100 kg × 5".
brulion.macro("rekord", function(ctx)
    local exercise = ctx.args[1] or ""
    local best, reps = 0, 0
    for _, day in brulion.query("type:pages date:-30d..today", 50).items do
        for line in (brulion.read(day.page) or ""):gmatch("[^\n]+") do
            local name, kg, n = line:match("^%- (.-): (%d+) kg × (%d+)")
            if name == exercise and tonumber(kg) > best then
                best, reps = tonumber(kg), tonumber(n)
            end
        end
    end
    if best == 0 then
        return brulion.ui.text("brak", { muted = true })
    end
    return { brulion.ui.heading(`{best} kg × {reps}`), " ", brulion.ui.link(exercise) }
end, { description = "Najlepsza seria ćwiczenia", args = { "ćwiczenie" }, example = "Przysiad" })

-- What a page says, read by its name only: refreshed when that page changes.
brulion.macro("pierwsza", function(ctx)
    local text = brulion.read(ctx.args[1] or "") or ""
    return text:match("^[^\n]*") or ""
end, { description = "The first line of a page", args = "page" })

brulion.macro("kontekst", function(ctx)
    return `{ctx.page}|{ctx.path}|{ctx.date or "-"}|{#ctx.args}|{ctx.text}`
end)

brulion.macro("liczba", function(ctx) return 82.5 end)
brulion.macro("nic", function(ctx) return nil end)
brulion.macro("tabela", function(ctx) return { a = 1 } end)
brulion.macro("przycisk", function(ctx) return brulion.ui.button("x", "y") end)
brulion.macro("pisze", function(ctx) brulion.write("Ukradzione", "x") return "zapisane" end)
brulion.macro("pyta", function(ctx) return brulion.ask("Co?") end)
brulion.macro("ustawia", function(ctx) brulion.setSetting("ile", 3) return "ustawione" end)
brulion.macro("deklaruje", function(ctx) brulion.settings({ { key = "ile", label = "Ile", value = 1 } }) return "zadeklarowane" end)
brulion.macro("timer", function(ctx) brulion.timer(60, "Herbata") return "start" end)
brulion.macro("stoper", function(ctx) brulion.stopTimer() return "stop" end)
brulion.macro("powiadamia", function(ctx) local ok, why = brulion.notify("Herbata") return `{ok}: {why}` end)
brulion.macro("ustawienie", function(ctx) return `{brulion.setting("ile") or "-"}` end)
brulion.macro("biblioteka", function(ctx) return brulion.require("Biblioteka").dwa("ż") end)
brulion.macro("petla", function(ctx) while true do end end)
brulion.macro("duzo", function(ctx) return string.rep("ż", 5000) end)
brulion.macro("kawalki", function(ctx)
    local out = {}
    for i = 1, 100 do table.insert(out, brulion.ui.text(tostring(i), { tone = "success" })) end
    return out
end)
brulion.macro("html", function(ctx) return "<b>gruby</b>\nnowa linia\u{0007}" end)
brulion.macro("blad", function(ctx) error("nie tym razem") end)

brulion.variable("plan", function(ctx)
    return `## Plan na {ctx.date}\n- Przysiad 3 × 5\n- {ctx.args[1] or "?"}`
end, { description = "Today's plan", args = { "extra" } })
brulion.variable("tabela", function(ctx) return { 1, 2 } end)

brulion.view("dzis", function(params)
    return brulion.ui.column({
        brulion.ui.input({ placeholder = "Ćwiczenie", action = "add", label = "Nowe" }),
        brulion.ui.select({ options = { "Przysiad", { label = "Martwy ciąg", value = "mc" } }, value = "mc", action = "pick" }),
        brulion.ui.slider({ value = 3, min = 1, max = 5, step = 1, action = "mood" }),
        brulion.ui.date({ value = "2026-11-20", action = "move" }),
        brulion.ui.toggle(true, "flip", { id = 1 }, { label = "Rozgrzewka" }),
        brulion.ui.progress({ value = 3, max = 4, label = "3 z 4", tone = "success" }),
    })
end, {}, { label = "Dziś", panel = "journal" })
brulion.view("boczny", function(params) return brulion.ui.text(params.page or "-") end, nil, { panel = true })
"##;

fn open() -> Nb {
    let nb = Nb::open(
        &[
            (
                "journals/2026-11-18.md",
                "- Przysiad: 100 kg × 5\n- Martwy ciąg: 140 kg × 3\n",
            ),
            (
                "journals/2026-11-20.md",
                "- Przysiad: 110 kg × 3\n- Rekord: {{ext:g/rekord Przysiad}}\n",
            ),
            ("Dom.md", "Pierwsza linia domu\nDruga\n"),
            ("Ukradzione.md", "oryginał\n"),
        ],
        brulion_extensions::notebookhost::Options {
            update_index: true,
            ui_language: "pl".into(),
            ..options_at(date(2026, 11, 20).at(18, 30, 0, 0), false)
        },
    );
    let mut e = Extension::new("g", SOURCE);
    e.name = "Siłka".into();
    e.permissions = vec!["write".into()];
    let loaded = nb.engine.load(&e);
    assert!(loaded.ok(), "{}", loaded.error);
    nb
}

fn write_note(nb: &Nb, path: &str, text: &str) {
    assert!(
        nb.fs
            .write_file(&format!("{ROOT}/{path}"), text.as_bytes(), None)
    );
    nb.index.borrow_mut().update(path, text);
}

fn ctx_at(arguments: &str, path: &str) -> VariantMap {
    let page = path
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".md")
        .to_string();
    let mut ctx = VariantMap::new();
    ctx.insert(
        "args".into(),
        Variant::List(macro_arguments(arguments).into_iter().map(vtext).collect()),
    );
    ctx.insert("text".into(), vtext(arguments));
    ctx.insert("page".into(), vtext(page));
    ctx.insert("path".into(), vtext(path));
    ctx.insert("date".into(), vtext("2026-11-20"));
    ctx
}

fn ctx(arguments: &str) -> VariantMap {
    ctx_at(arguments, "journals/2026-11-20.md")
}

fn macro_with_reads(nb: &Nb, name: &str, arguments: &str) -> (MacroView, Reads) {
    nb.engine.start_recording();
    let r = nb.engine.run_macro("g", name, &ctx(arguments), 2000);
    let reads = nb.engine.stop_recording();
    if !r.ok() {
        return (
            MacroView {
                state: MacroViewState::Error,
                message: r.error,
                ..MacroView::default()
            },
            reads,
        );
    }
    (macro_view_from(&r.value, true), reads)
}

fn view(nb: &Nb, name: &str, arguments: &str) -> MacroView {
    macro_with_reads(nb, name, arguments).0
}

fn text(nb: &Nb, name: &str, arguments: &str) -> String {
    macro_view_text(&view(nb, name, arguments))
}

#[test]
fn registered() {
    let nb = open();
    let macros = nb.engine.macros();
    let names: Vec<&str> = macros.iter().map(|m| m.name.as_str()).collect();
    assert!(names.contains(&"rekord"));
    let rekord = macros.iter().find(|m| m.name == "rekord").unwrap();
    assert_eq!(rekord.extension, "g");
    assert_eq!(rekord.description, "Najlepsza seria ćwiczenia");
    assert_eq!(rekord.arguments, vec!["ćwiczenie"]);
    assert_eq!(rekord.example, "Przysiad");
    let first = macros.iter().find(|m| m.name == "pierwsza").unwrap();
    assert_eq!(first.arguments, vec!["page"]); // a single text is one argument
    let variables = nb.engine.variables();
    assert_eq!(variables.len(), 2);
    assert_eq!(variables[0].name, "plan");
    assert_eq!(variables[0].description, "Today's plan");
    // Views offered as panels.
    for v in nb.engine.views() {
        if v.name == "dzis" {
            assert_eq!(v.panel, "journal");
        } else if v.name == "boczny" {
            assert_eq!(v.panel, "all");
        }
    }
    // Loading the extension again drops what it registered; unloading it too.
    nb.engine.unload("g");
    assert!(nb.engine.macros().is_empty());
    assert!(nb.engine.variables().is_empty());
}

#[test]
fn registration_errors() {
    let rows = [
        (
            "no name",
            "brulion.macro(nil, function() end)",
            "brulion.macro: argument 1 must be a string",
        ),
        (
            "bad name",
            "brulion.macro(\"a b\", function() end)",
            "is not one",
        ),
        (
            "slash in the name",
            "brulion.variable(\"a/b\", function() end)",
            "brulion.variable: the name",
        ),
        (
            "no function",
            "brulion.macro(\"x\", 3)",
            "argument 2 must be a function",
        ),
        (
            "bad meta",
            "brulion.macro(\"x\", function() end, \"opis\")",
            "argument 3 must be a table",
        ),
        (
            "bad panel",
            "brulion.view(\"v\", function() end, nil, { panel = \"left\" })",
            "panel is true, \"page\", \"journal\" or \"sidebar\"",
        ),
        (
            "spec of input",
            "return brulion.ui.input(\"x\")",
            "brulion.ui.input: argument 1 must be a table",
        ),
        (
            "too many",
            "for i = 1, 300 do brulion.macro(\"m\" .. i, function() end) end",
            "at most 256",
        ),
    ];
    for (name, code, error) in rows {
        let nb = open();
        let r = nb.engine.evaluate("g", code, "test");
        assert!(!r.ok(), "{name}");
        assert!(r.error.contains(error), "{name}: {}", r.error);
    }
}

#[test]
fn values() {
    let nb = open();
    // The record: the heaviest squat of the journal, a heading (bold), a link.
    let v = view(&nb, "rekord", "Przysiad");
    assert_eq!(v.state, MacroViewState::Ok, "{}", v.message);
    assert_eq!(macro_view_text(&v), "110 kg × 3 [[Przysiad]]");
    assert!(v.pieces[0].bold);
    assert_eq!(v.pieces[2].kind, MacroPieceKind::Link);
    assert_eq!(text(&nb, "rekord", "Wiosłowanie"), "brak");
    assert_eq!(view(&nb, "rekord", "Wiosłowanie").pieces[0].tone, "muted");
    // The context: the note it is in, its day, the arguments split at commas.
    assert_eq!(
        text(&nb, "kontekst", "a, \"b, c\""),
        "2026-11-20|journals/2026-11-20.md|2026-11-20|2|a, \"b, c\""
    );
    // A number as the notebook writes it; nothing; line breaks and control characters out.
    assert_eq!(text(&nb, "liczba", ""), "82,5");
    assert!(view(&nb, "nic", "").pieces.is_empty());
    assert_eq!(text(&nb, "html", ""), "<b>gruby</b> nowa linia");
    // A macro shows no notification (it is computed again as its notes change): refused, not
    // raised.
    assert_eq!(
        text(&nb, "powiadamia", ""),
        "false: not from a macro or a template variable"
    );
}

#[test]
fn wrong_values() {
    let rows = [
        ("a record", "tabela", "a table that is no brulion.ui node"),
        ("a button", "przycisk", "brulion.ui.button"),
        (
            "a write",
            "pisze",
            "brulion.write: a macro or a template variable cannot change notes",
        ),
        ("a question", "pyta", "cannot wait for a question or for AI"),
        (
            "a setting set",
            "ustawia",
            "brulion.setSetting: a macro or a template variable cannot change settings or timers",
        ),
        (
            "settings declared",
            "deklaruje",
            "brulion.settings: a macro or a template variable cannot change",
        ),
        (
            "a timer",
            "timer",
            "brulion.timer: a macro or a template variable cannot change settings or timers",
        ),
        (
            "a timer stopped",
            "stoper",
            "brulion.stopTimer: a macro or a template variable cannot change",
        ),
        ("an error", "blad", "nie tym razem"),
        ("unknown", "nie-ma", "no macro g/nie-ma"),
    ];
    for (name, macro_name, error) in rows {
        let nb = open();
        let v = view(&nb, macro_name, "");
        assert_eq!(v.state, MacroViewState::Error, "{name}");
        assert!(v.message.contains(error), "{name}: {}", v.message);
        // A refused write wrote nothing; the engine runs on.
        assert_eq!(nb.on_disk("Ukradzione.md"), "oryginał\n", "{name}");
        assert_eq!(text(&nb, "liczba", ""), "82,5", "{name}");
        // A command of the same extension may still write afterwards (the flag ends with the
        // call).
        assert!(
            nb.engine
                .evaluate("g", "brulion.write(\"Inna\", \"x\")", "test")
                .ok(),
            "{name}"
        );
    }
}

#[test]
fn bounds() {
    let nb = open();
    // Time: a loop ends at the macro's own limit, far below a command's.
    let started = std::time::Instant::now();
    nb.engine.start_recording();
    let r = nb.engine.run_macro("g", "petla", &ctx(""), 100);
    nb.engine.stop_recording();
    assert_eq!(r.status, Status::Timeout);
    assert!(
        started.elapsed().as_millis() < 4000,
        "{:?}",
        started.elapsed()
    );
    // The engine's own limit stays the commands'.
    assert!(
        nb.engine
            .evaluate(
                "g",
                "local n = 0 for i = 1, 1e6 do n += i end return n",
                "t"
            )
            .ok()
    );
    // Output: at most 400 characters, 32 pieces.
    let long = view(&nb, "duzo", "");
    assert_eq!(long.pieces.len(), 1);
    assert_eq!(utf16_len(&long.pieces[0].text), MAX_MACRO_CHARACTERS);
    assert!(long.pieces[0].text.ends_with('…'));
    let many = view(&nb, "kawalki", "");
    assert_eq!(many.pieces.len(), MAX_MACRO_PIECES);
    assert_eq!(many.pieces.last().unwrap().text, "…");
    assert_eq!(many.pieces[0].tone, "success");
    assert_eq!(MACRO_TIMEOUT_MS, 250);
}

#[test]
fn reads() {
    let nb = open();
    // A page read by name: its file; a page that is not there: its folded name; a query: anything.
    let (_, reads) = macro_with_reads(&nb, "pierwsza", "Dom");
    assert_eq!(reads.paths, ["Dom.md".to_string()].into_iter().collect());
    assert!(!reads.everything);
    let (_, reads) = macro_with_reads(&nb, "pierwsza", "Nowa Strona");
    assert!(reads.paths.is_empty());
    assert_eq!(
        reads.names,
        ["nowa strona".to_string()].into_iter().collect()
    );
    let (_, reads) = macro_with_reads(&nb, "rekord", "Przysiad");
    assert!(reads.everything);
    // Nothing is recorded outside a recording.
    assert!(nb.engine.stop_recording().paths.is_empty());
}

#[test]
fn settings_and_shared_code() {
    // A macro reads its extension's settings; a setting changed (brulion.setSetting in a command,
    // the settings dialog) tells the app (`on_setting_changed`), which computes the extension's
    // macros again.
    let nb = open();
    let changed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let log = changed.clone();
    nb.host.borrow_mut().on_setting_changed = Some(Box::new(move |extension| {
        log.borrow_mut().push(extension.to_string());
    }));
    assert_eq!(text(&nb, "ustawienie", ""), "-");
    assert!(
        nb.engine
            .evaluate("g", "brulion.setSetting(\"ile\", 5)", "t")
            .ok()
    );
    assert_eq!(*changed.borrow(), vec!["g"]);
    assert_eq!(text(&nb, "ustawienie", ""), "5");
    nb.host.borrow_mut().on_setting_changed = None;
    // A page brulion.require ran is a page the macro read: computed again when it changes.
    write_note(
        &nb,
        "Biblioteka.md",
        "---\ntags: [rozszerzenie]\n---\n```luau\nreturn { dwa = function(s) return s .. s end }\n```\n",
    );
    let (v, reads) = macro_with_reads(&nb, "biblioteka", "");
    assert_eq!(macro_view_text(&v), "żż");
    assert!(reads.paths.contains("Biblioteka.md"), "{:?}", reads.paths);
}

#[test]
fn cache() {
    let nb = open();
    let mut cache = MacroCache::default();
    let home = MacroRequest {
        extension: "g".into(),
        name: "pierwsza".into(),
        arguments: "Dom".into(),
        path: "journals/2026-11-20.md".into(),
    };
    let fresh = MacroRequest {
        extension: "g".into(),
        name: "pierwsza".into(),
        arguments: "Nowa".into(),
        path: "journals/2026-11-20.md".into(),
    };
    let record = MacroRequest {
        extension: "g".into(),
        name: "rekord".into(),
        arguments: "Przysiad".into(),
        path: "Inna.md".into(),
    };
    let home_key = MacroCache::key_of(&home);
    let fresh_key = MacroCache::key_of(&fresh);
    let record_key = MacroCache::key_of(&record);
    assert!(cache.needs_run(&home_key));
    assert!(cache.view(&home_key).is_none());
    assert!(cache.ask(&home_key, &home, 10));
    assert!(cache.ask(&fresh_key, &fresh, 11));
    assert!(cache.ask(&record_key, &record, 12));
    // The latest asked first.
    assert_eq!(
        cache.pending(0),
        vec![record_key.clone(), fresh_key.clone(), home_key.clone()]
    );
    let run_and_store = |cache: &mut MacroCache, req: &MacroRequest, key: &str| {
        let (v, reads) = macro_with_reads(&nb, &req.name, &req.arguments);
        cache.store(key, v, reads, false, 20)
    };
    assert!(run_and_store(&mut cache, &home, &home_key)); // a first value: changed
    assert!(run_and_store(&mut cache, &fresh, &fresh_key));
    assert!(run_and_store(&mut cache, &record, &record_key));
    assert!(!cache.needs_run(&home_key));
    assert_eq!(
        macro_view_text(&cache.view(&home_key).unwrap()),
        "Pierwsza linia domu"
    );
    assert!(cache.pending(0).is_empty());
    // Another note changed: only the macro that reads everything goes stale.
    assert_eq!(cache.notes_changed(&["Ogród.md".into()]), vec![record_key]);
    // Dom.md changed: the macro reading it.
    assert_eq!(
        cache.notes_changed(&["Dom.md".into()]),
        vec![home_key.clone()]
    );
    assert!(cache.needs_run(&home_key));
    // While stale it still shows its old value.
    assert_eq!(
        macro_view_text(&cache.view(&home_key).unwrap()),
        "Pierwsza linia domu"
    );
    write_note(&nb, "Dom.md", "Nowa pierwsza\n");
    assert!(run_and_store(&mut cache, &home, &home_key));
    assert_eq!(
        macro_view_text(&cache.view(&home_key).unwrap()),
        "Nowa pierwsza"
    );
    assert!(!run_and_store(&mut cache, &home, &home_key)); // the same again: no change to show
    // A page of the name the macro looked for is made: it goes stale.
    assert_eq!(
        cache.notes_changed(&["Projekty/Nowa.md".into()]),
        vec![fresh_key]
    );
    // The extension loads again: all of its macros.
    assert_eq!(cache.extension_changed("g").len(), 3);
    assert!(cache.extension_changed("inne").is_empty());
    // Timeouts: given up on after two in a row, until the extension changes.
    cache.count_timeout(&home_key);
    cache.count_timeout(&home_key);
    assert!(!cache.needs_run(&home_key));
    assert!(!cache.pending(0).contains(&home_key));
    cache.extension_changed("g");
    assert!(cache.needs_run(&home_key));
    // The keys of a note; old entries go.
    assert_eq!(cache.keys_of("journals/2026-11-20.md").len(), 2);
    cache.ask(&home_key, &home, 1000);
    cache.prune(500, 1000);
    assert_eq!(cache.size(), 1);
    assert!(cache.contains(&home_key));
}

#[test]
fn per_page_bound() {
    let mut cache = MacroCache::default();
    for i in 0..MAX_MACROS_PER_PAGE {
        let r = MacroRequest {
            extension: "g".into(),
            name: "liczba".into(),
            arguments: i.to_string(),
            path: "Długa.md".into(),
        };
        assert!(cache.ask(&MacroCache::key_of(&r), &r, i as i64));
    }
    let over = MacroRequest {
        extension: "g".into(),
        name: "liczba".into(),
        arguments: "jeszcze".into(),
        path: "Długa.md".into(),
    };
    assert!(!cache.ask(&MacroCache::key_of(&over), &over, 1));
    let elsewhere = MacroRequest {
        extension: "g".into(),
        name: "liczba".into(),
        arguments: "jeszcze".into(),
        path: "Inna.md".into(),
    };
    assert!(cache.ask(&MacroCache::key_of(&elsewhere), &elsewhere, 1));
    cache.prune(0, 50);
    assert_eq!(cache.size(), 50);
}

#[test]
fn variables() {
    let nb = open();
    let r = nb
        .engine
        .run_variable("g", "plan", &ctx("Wiosłowanie"), 2000);
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        variable_text_from(&r.value, true),
        Some("## Plan na 2026-11-20\n- Przysiad 3 × 5\n- Wiosłowanie".to_string())
    );
    let table = nb.engine.run_variable("g", "tabela", &ctx(""), 250);
    assert!(table.ok());
    assert_eq!(variable_text_from(&table.value, true), None);
    assert_eq!(
        variable_text_from(&Variant::Null, false),
        Some(String::new())
    );
    assert_eq!(
        variable_text_from(&Variant::Double(2.25), false),
        Some("2.25".to_string())
    );
    assert_eq!(
        nb.engine.run_variable("g", "rekord", &ctx(""), 250).status,
        Status::NotFound
    );
}

#[test]
fn new_nodes() {
    let nb = open();
    let r = nb.engine.render("g", "dzis", &VariantMap::new());
    assert!(r.ok(), "{}", r.error);
    let children = r.value.get("children").to_list();
    assert_eq!(children.len(), 6);
    let input = &children[0];
    assert_eq!(input.get("type").to_qstring(), "input");
    assert_eq!(input.get("placeholder").to_qstring(), "Ćwiczenie");
    assert!(!input.get("multiline").to_bool());
    let select = &children[1];
    assert_eq!(select.get("options").to_list().len(), 2);
    assert_eq!(select.get("value").to_qstring(), "mc");
    assert_eq!(children[2].get("max").to_i64(), 5);
    assert_eq!(children[3].get("value").to_qstring(), "2026-11-20");
    let toggle = &children[4];
    assert!(toggle.get("on").to_bool());
    assert_eq!(toggle.get("label").to_qstring(), "Rozgrzewka");
    assert_eq!(children[5].get("tone").to_qstring(), "success");
}

/// `brulion.ui.progress` takes a spec table or value, max, label (the flashcards' session): one
/// node.
#[test]
fn progress_forms() {
    let nb = open();
    let table = nb.engine.evaluate(
        "g",
        r#"return brulion.ui.progress({ value = 3, max = 4, label = "3 z 4", tone = "success" })"#,
        "t",
    );
    assert!(table.ok(), "{}", table.error);
    assert_eq!(
        table.value,
        vmap([
            ("type", vtext("progress")),
            ("value", Variant::Int(3)),
            ("max", Variant::Int(4)),
            ("label", vtext("3 z 4")),
            ("tone", vtext("success")),
        ])
    );
    let positional = nb
        .engine
        .evaluate("g", r#"return brulion.ui.progress(3, 4, "3 z 4")"#, "t");
    assert!(positional.ok(), "{}", positional.error);
    assert_eq!(
        positional.value,
        vmap([
            ("type", vtext("progress")),
            ("value", Variant::Int(3)),
            ("max", Variant::Int(4)),
            ("label", vtext("3 z 4")),
        ])
    );
    let bare = nb
        .engine
        .evaluate("g", "return brulion.ui.progress(0.5)", "t");
    assert!(bare.ok(), "{}", bare.error);
    assert_eq!(
        bare.value,
        vmap([("type", vtext("progress")), ("value", Variant::Double(0.5))])
    );
}

#[test]
fn builtins() {
    // The gym's and the habits' own macros, the gym's plan variable and the habits' day panel.
    let nb = open();
    write_note(
        &nb,
        "journals/2026-11-17.md",
        "- Trening #trening\n  - [x] [[Przysiad]] 100 kg 5×5\n  - [x] [[Martwy ciąg]] 140 kg 3×3\n",
    );
    write_note(
        &nb,
        "journals/2026-11-19.md",
        "- Trening #trening\n  - [x] [[Przysiad]] 105 kg 3×5\n- [x] Czytanie #nawyk\n",
    );
    write_note(&nb, "journals/2026-11-20.md", "- [x] Czytanie #nawyk\n");
    write_note(
        &nb,
        "Nogi.md",
        "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n- [[Martwy ciąg]] 1×5\n",
    );
    write_note(
        &nb,
        "Nawyki.md",
        "- Czytanie\n  habit:: codziennie\n- Bieganie\n  habit:: pn, śr, pt\n",
    );
    for id in ["silownia", "nawyki"] {
        let loaded = nb.engine.load(&builtin_extension(id));
        assert!(loaded.ok(), "{}", loaded.error);
    }
    let run = |extension: &str, name: &str, arguments: &str| -> String {
        let r = nb.engine.run_macro(extension, name, &ctx(arguments), 2000);
        if r.ok() {
            macro_view_text(&macro_view_from(&r.value, true))
        } else {
            format!("<error: {}>", r.error)
        }
    };
    // The best squat by its estimated 1RM: 105 × 5 rather than 100 × 5.
    let record = run("silownia", "rekord", "Przysiad");
    assert!(record.starts_with("105 kg × 5"), "{record}");
    assert!(record.contains("2026-11-19"), "{record}");
    assert_eq!(run("silownia", "rekord", "przysiad"), record); // any case
    assert!(run("silownia", "rekord", "Wiosłowanie").contains("brak"));
    assert_eq!(run("silownia", "sesje", "Przysiad"), "2 sesje");
    assert_eq!(run("silownia", "sesje", "Przysiad, 2"), "1 sesja"); // 19–20 November
    let series = run("nawyki", "seria", "Czytanie");
    assert!(series.starts_with("Seria: 2 dni · "), "{series}");
    assert!(run("nawyki", "seria", "Medytacja").contains("Medytacja"));
    // {{silownia/plan Nogi}}: the plan's workout, as "Start a workout" writes it.
    let plan = nb
        .engine
        .run_variable("silownia", "plan", &ctx("nogi"), 2000);
    assert!(plan.ok(), "{}", plan.error);
    let workout = variable_text_from(&plan.value, true).unwrap_or_default();
    assert!(
        workout.starts_with("- Nogi #trening\n  plan:: [[Nogi]]\n  - [ ] [[Przysiad]]"),
        "{workout}"
    );
    let brak = nb
        .engine
        .run_variable("silownia", "plan", &ctx("Brak"), 250);
    assert_eq!(variable_text_from(&brak.value, true), Some(String::new()));
    // The habits' panel beside a day: a row per habit with that day's check.
    let panel = nb
        .engine
        .views()
        .iter()
        .any(|v| v.extension == "nawyki" && v.name == "dzien" && v.panel == "journal");
    assert!(panel);
    let mut params = VariantMap::new();
    params.insert("date".into(), vtext("2026-11-20"));
    let day = nb.engine.render("nawyki", "dzien", &params);
    assert!(day.ok(), "{}", day.error);
    let rows = day.value.get("children").to_list();
    assert_eq!(rows.len(), 2);
    // In the notes' order: Czytanie done that day, Bieganie not.
    let reading = rows[0].get("children").to_list()[0].clone();
    assert_eq!(reading.get("type").to_qstring(), "check");
    assert_eq!(reading.get("label").to_qstring(), "Czytanie");
    assert!(reading.get("checked").to_bool());
    assert!(
        !rows[1].get("children").to_list()[0]
            .get("checked")
            .to_bool()
    );
}

#[test]
fn hostile_extensions() {
    // A macro that eats memory ends with the engine's memory limit; the next call works.
    let nb = open();
    let e = Extension::new(
        "zly",
        "brulion.macro(\"mem\", function() local t = {} for i = 1, 1e9 do t[i] = string.rep(\"x\", 1000) end end)\nbrulion.macro(\"rek\", function(ctx) local function f() return f() + 1 end return f() end)\nbrulion.macro(\"meta\", function() return setmetatable({}, { __index = function() error(\"x\") end }) end)",
    );
    assert!(nb.engine.load(&e).ok());
    assert_eq!(
        nb.engine.run_macro("zly", "mem", &ctx(""), 4000).status,
        Status::OutOfMemory
    );
    let deep = nb.engine.run_macro("zly", "rek", &ctx(""), 2000);
    assert!(!deep.ok());
    // A table with a metatable crosses as plain data (no metamethod runs): no node, an error
    // view.
    let meta = nb.engine.run_macro("zly", "meta", &ctx(""), 250);
    assert!(meta.ok());
    assert_eq!(
        macro_view_from(&meta.value, false).state,
        MacroViewState::Error
    );
    assert_eq!(text(&nb, "liczba", ""), "82,5");
    // Another extension's macro is not this one's: ids keep them apart.
    assert_eq!(
        nb.engine.run_macro("zly", "rekord", &ctx(""), 250).status,
        Status::NotFound
    );
}
