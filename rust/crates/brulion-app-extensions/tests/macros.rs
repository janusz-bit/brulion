//! Port of `tests/app/shell/tst_macros.cpp`: macros, template variables, clipboard/export macro
//! substitution, embedded `view` blocks, controls (`input`, `select`, `date`, `toggle`, `slider`,
//! `progress`), live/stale view states, panels, embeddable views, and macro suggestions.

use brulion_app_extensions::testing::TestWorkspace;
use brulion_app_extensions::{ExportFile, ExtensionTimer, ExtensionViewModel, ExtensionsEvent};
use brulion_extensions::{Variant, VariantExt, VariantMap, vtext};
use brulion_markdown::{MacroSpan, MacroView, MacroViewState, macro_view_text};
use brulion_vault::ChangeSource;

const PAGE: &str = "Rozszerzenia/Pomiary.md";
const JOURNAL: &str = "journals/2026-11-20.md";

const EXTENSION: &str = r#"---
tags: [rozszerzenie]
uprawnienia: [zapis]
---
```luau
local got = {}
brulion.macro("waga", function(ctx)
    local text = brulion.read("Waga") or ""
    local last = text:match("(%d+[,.]?%d*) kg%s*$") or "?"
    return { brulion.ui.heading(last .. " kg"), " ", brulion.ui.link("Waga") }
end, { description = "Ostatni pomiar wagi", example = "" })
brulion.macro("zadania", function(ctx)
    return brulion.ui.text(`{brulion.query("type:tasks status:open", 1).total} otwartych`, { tone = "danger" })
end, { description = "Otwarte zadania" })
brulion.macro("petla", function(ctx) while true do end end)
brulion.macro("echo", function(ctx) return `{ctx.page}|{ctx.date or "-"}|{table.concat(ctx.args, ";")}` end)
brulion.settings({ { key = "jednostka", label = "Jednostka", options = { "kg", "lb" } } })
brulion.macro("jednostka", function(ctx) return brulion.setting("jednostka") end)
brulion.variable("dzien", function(ctx) return `- Pomiar z {ctx.date}\n- {ctx.page}` end)
brulion.view("kontrolki", function(params)
    return brulion.ui.column({
        brulion.ui.text(`{params.page or "-"} {params.date or "-"} {params.kolor or "-"}`),
        brulion.ui.input({ placeholder = "Pomiar", action = "zapisz", label = "Waga", submit = "Zapisz" }),
        brulion.ui.row({
            brulion.ui.select({ options = { "mały", { label = "Duży", value = "d" } }, value = "d", action = "wybierz" }),
            brulion.ui.date({ value = "2026-11-21", action = "dzien" }),
            brulion.ui.toggle(true, "wlacz", { id = 7 }, { label = "Włączone" }),
        }),
        brulion.ui.slider({ value = 3, min = 1, max = 5, step = 0.5, unit = "pkt", action = "ocena" }),
        brulion.ui.progress({ value = 3, max = 4, label = "3 z 4", tone = "success" }),
        brulion.ui.text(table.concat(got, "|")),
    })
end, {
    zapisz = function(args) table.insert(got, "zapisz=" .. args.value) end,
    wybierz = function(args) table.insert(got, "wybierz=" .. args.value) end,
    dzien = function(args) table.insert(got, "dzien=" .. args.value) end,
    wlacz = function(args) table.insert(got, `wlacz={args.value}/{args.id}`) end,
    ocena = function(args) table.insert(got, "ocena=" .. args.value) end,
}, { label = "Kontrolki", icon = "sliders-horizontal", panel = "journal" })
brulion.view("bok", function(params) return brulion.ui.text(params.path or "-") end, nil, { panel = true })
brulion.view("lewy", function(params) return brulion.ui.text("po lewej") end, nil, { panel = "sidebar" })
```
"#;

fn open_macros() -> TestWorkspace {
    let mut ws = TestWorkspace::new(2026, 11, 20, 18, 30);
    ws.write_note(PAGE, EXTENSION, ChangeSource::External);
    ws.write_note(
        "Waga.md",
        "- 2026-11-18: 82,5 kg\n- 2026-11-19: 82 kg\n",
        ChangeSource::External,
    );
    ws.write_note(
        JOURNAL,
        "- Waga: {{ext:pomiary/waga}}\n- [ ] Zadanie\n",
        ChangeSource::External,
    );
    ws.write_note(
        "Zadania.md",
        "- [ ] Pierwsze\n- [x] Zrobione\n",
        ChangeSource::External,
    );
    ws.flush();
    ws.extensions.take_events();
    ws
}

fn span(name: &str, arguments: &str, ext: &str) -> MacroSpan {
    MacroSpan {
        extension: ext.into(),
        name: name.into(),
        arguments: arguments.into(),
        ..MacroSpan::default()
    }
}

fn settled(ws: &mut TestWorkspace, macro_span: &MacroSpan, path: &str) -> MacroView {
    let mut view = ws.extensions.macro_view(macro_span, path);
    for _ in 0..8 {
        if view.state != MacroViewState::Pending {
            break;
        }
        ws.extensions.on_timer(ExtensionTimer::MacroRun);
        ws.extensions.on_timer(ExtensionTimer::MacrosChanged);
        view = ws.extensions.macro_view(macro_span, path);
    }
    view
}

#[test]
fn placeholder_until_approved() {
    let mut ws = open_macros();
    assert_eq!(ws.extensions.page_state(PAGE), "approval");
    assert_eq!(
        ws.extensions
            .macro_view(&span("waga", "", "pomiary"), JOURNAL)
            .state,
        MacroViewState::Unapproved
    );
    let info = ws.extensions.macro_extension("pomiary");
    assert_eq!(
        info.get("state").map(Variant::to_qstring).as_deref(),
        Some("approval")
    );
    assert_eq!(
        info.get("path").map(Variant::to_qstring).as_deref(),
        Some(PAGE)
    );
    assert_eq!(
        ws.extensions
            .macro_view(&span("x", "", "nikt"), JOURNAL)
            .state,
        MacroViewState::Unknown
    );
    assert_eq!(
        ws.extensions
            .macro_extension("nikt")
            .get("state")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("unknown")
    );
    assert_eq!(
        ws.extensions
            .macro_view(&span("rekord", "Przysiad", "silownia"), JOURNAL)
            .state,
        MacroViewState::Off
    );

    ws.extensions.take_events();
    ws.extensions.approve(PAGE);
    assert_eq!(ws.extensions.page_state(PAGE), "running");
    ws.extensions.on_timer(ExtensionTimer::MacrosChanged);
    let saw_changed = ws
        .extensions
        .take_events()
        .iter()
        .any(|e| matches!(e, ExtensionsEvent::MacrosChanged));
    assert!(saw_changed);

    let first = ws
        .extensions
        .macro_view(&span("waga", "", "pomiary"), JOURNAL);
    assert_eq!(first.state, MacroViewState::Pending);
    let view = settled(&mut ws, &span("waga", "", "pomiary"), JOURNAL);
    assert_eq!(macro_view_text(&view), "82 kg [[Waga]]");
    assert_eq!(
        ws.extensions
            .macro_view(&span("nie-ma", "", "pomiary"), JOURNAL)
            .state,
        MacroViewState::Unknown
    );

    ws.extensions.set_page_on(PAGE, false);
    assert_eq!(
        ws.extensions
            .macro_view(&span("waga", "", "pomiary"), JOURNAL)
            .state,
        MacroViewState::Off
    );
}

#[test]
fn computed_again_when_what_it_read_changes() {
    let mut ws = open_macros();
    ws.extensions.approve(PAGE);
    assert_eq!(
        macro_view_text(&settled(&mut ws, &span("waga", "", "pomiary"), JOURNAL)),
        "82 kg [[Waga]]"
    );
    assert_eq!(
        macro_view_text(&settled(&mut ws, &span("zadania", "", "pomiary"), JOURNAL)),
        "2 otwartych"
    );

    ws.extensions.take_events();
    ws.write_note(
        "Zadania.md",
        "- [x] Pierwsze\n- [x] Zrobione\n",
        ChangeSource::External,
    );
    ws.extensions.on_timer(ExtensionTimer::MacroRun);
    ws.extensions.on_timer(ExtensionTimer::MacrosChanged);
    assert_eq!(
        macro_view_text(
            &ws.extensions
                .macro_view(&span("zadania", "", "pomiary"), JOURNAL)
        ),
        "1 otwartych"
    );
    assert_eq!(
        macro_view_text(
            &ws.extensions
                .macro_view(&span("waga", "", "pomiary"), JOURNAL)
        ),
        "82 kg [[Waga]]"
    );
    assert!(
        ws.extensions
            .take_events()
            .iter()
            .any(|e| matches!(e, ExtensionsEvent::MacrosChanged))
    );

    ws.write_note("Waga.md", "- 2026-11-20: 81,5 kg\n", ChangeSource::External);
    // Stale old value shown before MacroRun fires.
    assert_eq!(
        macro_view_text(
            &ws.extensions
                .macro_view(&span("waga", "", "pomiary"), JOURNAL)
        ),
        "82 kg [[Waga]]"
    );
    ws.extensions.on_timer(ExtensionTimer::MacroRun);
    assert_eq!(
        macro_view_text(
            &ws.extensions
                .macro_view(&span("waga", "", "pomiary"), JOURNAL)
        ),
        "81,5 kg [[Waga]]"
    );

    assert_eq!(
        macro_view_text(&settled(
            &mut ws,
            &span("echo", "a, \"b, c\"", "pomiary"),
            JOURNAL
        )),
        "2026-11-20|2026-11-20|a;b, c"
    );
    assert_eq!(
        macro_view_text(&settled(&mut ws, &span("echo", "", "pomiary"), "Waga.md")),
        "Waga|-|"
    );
}

#[test]
fn computed_again_when_a_setting_changes() {
    let mut ws = open_macros();
    ws.extensions.approve(PAGE);
    assert_eq!(
        macro_view_text(&settled(
            &mut ws,
            &span("jednostka", "", "pomiary"),
            JOURNAL
        )),
        "kg"
    );
    assert!(
        ws.extensions
            .set_setting("pomiary", "jednostka", &vtext("lb"))
    );
    ws.extensions.on_timer(ExtensionTimer::MacroRun);
    assert_eq!(
        macro_view_text(
            &ws.extensions
                .macro_view(&span("jednostka", "", "pomiary"), JOURNAL)
        ),
        "lb"
    );
    ws.extensions.reset_settings("pomiary");
    ws.extensions.on_timer(ExtensionTimer::MacroRun);
    assert_eq!(
        macro_view_text(
            &ws.extensions
                .macro_view(&span("jednostka", "", "pomiary"), JOURNAL)
        ),
        "kg"
    );
}

#[test]
fn a_loop_is_given_up_on() {
    let mut ws = open_macros();
    ws.extensions.approve(PAGE);
    let view = settled(&mut ws, &span("petla", "", "pomiary"), JOURNAL);
    assert_eq!(view.state, MacroViewState::Error);
    assert!(view.message.contains("250"), "message: {}", view.message);
    assert_eq!(
        ws.extensions
            .console()
            .text()
            .matches("{{ext:pomiary/petla}}")
            .count(),
        1
    );

    ws.write_note("Zadania.md", "- [ ] x\n", ChangeSource::External);
    ws.extensions.on_timer(ExtensionTimer::MacroRun);
    ws.write_note("Zadania.md", "- [ ] y\n", ChangeSource::External);
    ws.extensions.on_timer(ExtensionTimer::MacroRun);
    assert_eq!(
        ws.extensions
            .macro_view(&span("petla", "", "pomiary"), JOURNAL)
            .state,
        MacroViewState::Error
    );
    assert_eq!(
        macro_view_text(&settled(&mut ws, &span("zadania", "", "pomiary"), JOURNAL)),
        "2 otwartych"
    );
}

#[test]
fn template_variables_and_exports() {
    let mut ws = open_macros();
    ws.extensions.approve(PAGE);
    ws.extensions.take_events();

    let mut context = VariantMap::new();
    context.insert("page".into(), vtext("2026-11-21"));
    context.insert("path".into(), vtext("journals/2026-11-21.md"));
    context.insert("date".into(), vtext("2026-11-21"));
    context.insert("template".into(), vtext("templates/journal.md"));
    assert_eq!(
        ws.extensions
            .template_variable("pomiary", "dzien", "", &context),
        Some("- Pomiar z 2026-11-21\n- 2026-11-21".to_string())
    );
    assert_eq!(
        ws.extensions
            .template_variable("pomiary", "brak", "", &context),
        None
    );
    assert_eq!(
        ws.extensions
            .template_variable("nikt", "dzien", "", &context),
        None
    );
    let any_msg = ws
        .extensions
        .take_events()
        .iter()
        .any(|e| matches!(e, ExtensionsEvent::Message { .. }));
    assert!(!any_msg);

    let files = vec![
        ExportFile {
            path: JOURNAL.into(),
            data: ws.read_note(JOURNAL).into_bytes(),
        },
        ExportFile {
            path: "Waga.md".into(),
            data: ws.read_note("Waga.md").into_bytes(),
        },
    ];
    let texts = ws.extensions.macro_texts(&files);
    assert_eq!(texts.len(), 1);
    assert_eq!(
        texts
            .get(JOURNAL)
            .and_then(|m| m.get("{{ext:pomiary/waga}}"))
            .map(String::as_str),
        Some("**82 kg** [[Waga]]")
    );
}

#[test]
fn copied_blocks_show_values() {
    let cases = [
        (
            "- Waga: {{ext:pomiary/waga}}\n",
            "- Waga: {{ext:pomiary/waga}}\n",
            "- Waga: **82 kg** [[Waga]]\n",
        ),
        (
            "- {{ext:pomiary/echo a, \"b, c\"}} — żółw\r\n",
            "- {{ext:pomiary/echo a, \"b, c\"}} — żółw\r\n",
            "- 2026-11-20\\|2026-11-20\\|a;b, c — żółw\r\n",
        ),
        (
            "- `{{ext:pomiary/waga}}` %%{{ext:pomiary/waga}}%%\n```\n{{ext:pomiary/waga}}\n```\n",
            "- `{{ext:pomiary/waga}}` %%{{ext:pomiary/waga}}%%\n```\n{{ext:pomiary/waga}}\n```\n",
            "- `{{ext:pomiary/waga}}` %%{{ext:pomiary/waga}}%%\n```\n{{ext:pomiary/waga}}\n```\n",
        ),
        (
            "{{ext:pomiary/nie-ma}} {{ext:nikt/x}}",
            "{{ext:pomiary/nie-ma}} {{ext:nikt/x}}",
            "{{ext:pomiary/nie-ma}} {{ext:nikt/x}}",
        ),
        (
            "{{ext:pomiary/petla}}",
            "{{ext:pomiary/petla}}",
            "{{ext:pomiary/petla}}",
        ),
        (
            "- zwykły tekst {{nie makro}}",
            "- zwykły tekst {{nie makro}}",
            "- zwykły tekst {{nie makro}}",
        ),
    ];
    for (copied, before, after) in cases {
        let mut ws = open_macros();
        assert_eq!(ws.extensions.with_macro_texts(copied, JOURNAL), before);
        ws.extensions.approve(PAGE);
        assert_eq!(ws.extensions.with_macro_texts(copied, JOURNAL), after);
    }
}

#[test]
fn view_block_and_controls() {
    let mut ws = open_macros();
    ws.extensions.approve(PAGE);
    let mut model = ExtensionViewModel::new();
    model.set_source("# a comment\npomiary/kontrolki\nkolor: zielony\n");
    assert_eq!(model.extension(), "pomiary");
    assert_eq!(model.view(), "kontrolki");
    assert_eq!(
        model
            .params()
            .get("kolor")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("zielony")
    );
    assert!(model.source_problem().is_empty());

    model.set_note_path(JOURNAL);
    model.refresh(&mut ws.extensions);
    assert!(model.error().is_empty(), "error: {}", model.error());
    assert_eq!(
        model.role_by_name(0, "lineText").to_qstring(),
        "2026-11-20 2026-11-20 zielony"
    );

    let kinds: Vec<String> = (0..model.row_count())
        .map(|i| model.role_by_name(i, "lineType").to_qstring())
        .collect();
    let bare: Vec<bool> = (0..model.row_count())
        .map(|i| model.role_by_name(i, "lineBare").to_bool())
        .collect();
    assert_eq!(kinds, vec!["text", "row", "row", "row", "row", "text"]);
    assert_eq!(bare, vec![false, true, false, true, true, false]);

    let c1 = model.controls(1).unwrap();
    assert_eq!(c1.role_by_name(0, "controlType").to_qstring(), "input");
    assert_eq!(
        c1.role_by_name(0, "controlPlaceholder").to_qstring(),
        "Pomiar"
    );
    assert_eq!(c1.role_by_name(0, "controlSubmit").to_qstring(), "Zapisz");

    let c2 = model.controls(2).unwrap();
    assert_eq!(c2.role_by_name(0, "controlText").to_qstring(), "Duży");
    assert!(c2.role_by_name(0, "controlHasMenu").to_bool());
    assert_eq!(c2.role_by_name(1, "controlText").to_qstring(), "2026-11-21");
    assert!(c2.role_by_name(2, "controlChecked").to_bool());

    let c3 = model.controls(3).unwrap();
    assert_eq!(c3.role_by_name(0, "controlMax").to_f64(), 5.0);
    assert_eq!(c3.role_by_name(0, "controlStep").to_f64(), 0.5);

    let c4 = model.controls(4).unwrap();
    assert_eq!(c4.role_by_name(0, "controlMax").to_f64(), 4.0);
    assert_eq!(c4.role_by_name(0, "controlTone").to_qstring(), "success");

    assert!(model.submit_text(&mut ws.extensions, 1, 0, "81,5 kg — żółw"));
    assert_eq!(model.menu_labels(2, Some(0), ""), vec!["mały", "Duży"]);
    assert_eq!(model.menu_icons(2, Some(0), ""), vec!["", "check"]);
    model.activate_menu_item(&mut ws.extensions, 2, Some(0), "", 0);
    assert!(model.submit_text(&mut ws.extensions, 2, 1, "2026-12-01"));
    assert!(model.submit_text(&mut ws.extensions, 2, 1, ""));
    assert!(!model.submit_text(&mut ws.extensions, 2, 1, "2026-02-30"));
    assert!(!model.submit_text(&mut ws.extensions, 2, 2, "tekst"));
    model.activate_control(&mut ws.extensions, 2, 2, 0.0);
    assert_eq!(model.snapped(3, 0, 3.7), 3.5);
    assert_eq!(model.snapped(3, 0, 99.0), 5.0);
    assert_eq!(model.snapped(3, 0, -4.0), 1.0);
    let snapped = model.snapped(3, 0, 4.2);
    model.activate_control(&mut ws.extensions, 3, 0, snapped);
    model.refresh(&mut ws.extensions);
    assert_eq!(
        model.role_by_name(5, "lineText").to_qstring(),
        "zapisz=81,5 kg — żółw|wybierz=mały|dzien=2026-12-01|dzien=|wlacz=false/7|ocena=4"
    );
    assert_eq!(model.format_number(Some(&ws.extensions), 3.5), "3,5");
}

#[test]
fn not_live_and_extension_states() {
    let mut ws = open_macros();
    let mut model = ExtensionViewModel::new();
    model.set_source("pomiary/bok");
    model.set_note_path(JOURNAL);
    model.refresh(&mut ws.extensions);
    assert_eq!(model.row_count(), 0);
    assert_eq!(model.extension_state(), "approval");

    model.set_live(false);
    ws.extensions.approve(PAGE);
    model.refresh(&mut ws.extensions);
    assert_eq!(model.row_count(), 0);
    assert!(model.stale());

    model.set_live(true);
    model.refresh(&mut ws.extensions);
    assert_eq!(model.row_count(), 1);
    assert_eq!(model.extension_state(), "");
    assert_eq!(model.role_by_name(0, "lineText").to_qstring(), JOURNAL);

    let mut broken = ExtensionViewModel::new();
    broken.set_source("bez ukośnika");
    assert!(broken.source_problem().contains("<extension>/<view>"));
    assert_eq!(broken.extension(), "");
}

#[test]
fn panels_and_embeddable_views() {
    let mut ws = open_macros();
    assert!(ws.extensions.panels("journal").is_empty());
    ws.extensions.approve(PAGE);

    let journal: Vec<String> = ws
        .extensions
        .panels("journal")
        .into_iter()
        .map(|v| {
            let m = v.to_map();
            format!(
                "{}:{}",
                m.get("view").map(Variant::to_qstring).unwrap_or_default(),
                m.get("title").map(Variant::to_qstring).unwrap_or_default()
            )
        })
        .collect();
    let page: Vec<String> = ws
        .extensions
        .panels("page")
        .into_iter()
        .map(|v| {
            v.to_map()
                .get("view")
                .map(Variant::to_qstring)
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(journal, vec!["kontrolki:Kontrolki", "bok:Pomiary"]);
    assert_eq!(page, vec!["bok"]);

    let left: Vec<String> = ws
        .extensions
        .panels("sidebar")
        .into_iter()
        .map(|v| {
            v.to_map()
                .get("view")
                .map(Variant::to_qstring)
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(left, vec!["lewy"]);

    let sources: Vec<String> = ws
        .extensions
        .embeddable_views()
        .into_iter()
        .map(|v| {
            v.to_map()
                .get("source")
                .map(Variant::to_qstring)
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(sources, vec!["pomiary/kontrolki"]);

    assert_eq!(ws.extensions.macro_suggestions("", 20).len(), 5);
    let found = ws.extensions.macro_suggestions("wag", 20);
    assert_eq!(found.len(), 1);
    let first = found[0].to_map();
    assert_eq!(
        first.get("title").map(Variant::to_qstring).as_deref(),
        Some("pomiary/waga")
    );
    assert_eq!(
        first.get("insertText").map(Variant::to_qstring).as_deref(),
        Some("ext:pomiary/waga")
    );
    assert!(
        first
            .get("subtitle")
            .map(Variant::to_qstring)
            .unwrap_or_default()
            .starts_with("Ostatni pomiar wagi")
    );
    assert_eq!(ws.extensions.macro_suggestions("otwarte", 20).len(), 1);
}
