//! The typed tree of a view (`tst_extensions_viewtree.cpp`, docs/EXTENSIONS.md "Views drawn by
//! Atrament"): views written with `brulion.ui` as extensions write them, rendered by the engine,
//! parsed into lines and controls of their own kinds — what both drawers read.

mod common;

use brulion_extensions::viewtree::{self as vt, Control, Line, LineContent, Target};
use brulion_extensions::{Engine, Extension, Limits, Variant, VariantMap, vmap, vtext};
use common::{FakeHost, ROOMY};
use std::cell::RefCell;
use std::rc::Rc;

struct Fixture {
    engine: Engine,
}

fn fixture() -> Fixture {
    let host = Rc::new(RefCell::new(FakeHost::default()));
    let engine = Engine::new();
    engine
        .start(
            host,
            Limits {
                timeout_ms: ROOMY.timeout_ms,
                memory_bytes: 32 << 20,
            },
        )
        .expect("the engine starts");
    Fixture { engine }
}

impl Fixture {
    /// The lines of a view whose render function returns `expression` (Luau, `params` in scope).
    fn view(&self, expression: &str) -> Vec<Line> {
        self.view_with(expression, &VariantMap::new())
    }

    fn view_with(&self, expression: &str, params: &VariantMap) -> Vec<Line> {
        let source =
            format!("brulion.view(\"v\", function(params)\n    return {expression}\nend, {{}})\n");
        let loaded = self.engine.load(&Extension::new("t", source));
        assert!(loaded.ok(), "{}", loaded.error);
        let r = self.engine.render("t", "v", params);
        assert!(r.ok(), "{}", r.error);
        vt::parse_view(&match r.value {
            Variant::Map(m) => m,
            _ => VariantMap::new(),
        })
    }
}

fn kinds(lines: &[Line]) -> Vec<&'static str> {
    lines
        .iter()
        .map(|l| vt::line_kind_name(&l.content))
        .collect()
}

fn row_kinds(row: &vt::Row) -> Vec<&'static str> {
    row.controls.iter().map(vt::control_kind_name).collect()
}

macro_rules! as_line {
    ($line:expr, $variant:ident) => {
        match &$line.content {
            LineContent::$variant(x) => x,
            other => panic!("line of kind {}", vt::line_kind_name(other)),
        }
    };
}

macro_rules! as_control {
    ($control:expr, $variant:ident) => {
        match &$control {
            Control::$variant(x) => x,
            other => panic!("control of kind {}", vt::control_kind_name(other)),
        }
    };
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

fn args(pairs: &[(&str, Variant)]) -> VariantMap {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

#[test]
fn columns_and_cards_are_lines() {
    // A column's children one under another, a column in a column going on as the outer one; a
    // card's lines stay lines, each with its part of the card; a nil is left out.
    let f = fixture();
    let lines = f.view(
        r#"brulion.ui.column({
            brulion.ui.heading("Dziś"),
            brulion.ui.column({ brulion.ui.text("pierwsza"), brulion.ui.text("druga", true) }),
            brulion.ui.card({ brulion.ui.text("góra"), brulion.ui.divider(), brulion.ui.text("środek"), brulion.ui.text("dół") }),
            brulion.ui.card({ brulion.ui.text("sama") }),
            nil,
        })"#,
    );
    assert_eq!(
        kinds(&lines),
        vec![
            "heading", "text", "text", "text", "divider", "text", "text", "text"
        ]
    );
    assert_eq!(as_line!(lines[0], Heading).text, "Dziś");
    assert!(!as_line!(lines[1], Text).muted);
    assert!(as_line!(lines[2], Text).muted);
    let parts: Vec<vt::CardPart> = lines.iter().map(|l| l.card).collect();
    assert_eq!(
        parts,
        vec![
            vt::CardPart::None,
            vt::CardPart::None,
            vt::CardPart::None,
            vt::CardPart::First,
            vt::CardPart::Middle,
            vt::CardPart::Middle,
            vt::CardPart::Last,
            vt::CardPart::Only
        ]
    );
}

#[test]
fn words_with_their_looks() {
    let f = fixture();
    let lines = f.view(
        r#"{
            brulion.ui.text("Seria 5 dni", { icon = "flame", tone = "success" }),
            brulion.ui.text("nieznany ton", { tone = "purple" }),
            brulion.ui.empty("Nic", "Nie ma zadań.", "inbox"),
            brulion.ui.markdown("**Zażółć**", { size = "large", align = "center", muted = true }),
            brulion.ui.markdown("zwykły", { size = "huge" }),
        }"#,
    );
    assert_eq!(
        kinds(&lines),
        vec!["text", "text", "empty", "markdown", "markdown"]
    );
    let text = as_line!(lines[0], Text);
    assert_eq!(text.icon, "flame");
    assert_eq!(text.tone, vt::Tone::Success);
    assert_eq!(as_line!(lines[1], Text).tone, vt::Tone::None);
    let empty = as_line!(lines[2], Empty);
    assert_eq!(empty.title, "Nic");
    assert_eq!(empty.text, "Nie ma zadań.");
    assert_eq!(empty.icon, "inbox");
    let md = as_line!(lines[3], Markdown);
    assert_eq!(md.text, "**Zażółć**");
    assert_eq!(md.size, vt::TextSize::Large);
    assert!(md.center);
    assert!(md.muted);
    assert_eq!(as_line!(lines[4], Markdown).size, vt::TextSize::Normal);
}

#[test]
fn buttons_and_their_targets() {
    let f = fixture();
    let lines = f.view(
        r#"{
            brulion.ui.button("Ocena", "grade", { card = 3 }, { key = " Space ", primary = true, tone = "danger", hint = "4 d", icon = "play" }),
            brulion.ui.button("Bez akcji"),
            brulion.ui.open("Lista", "lista", { tag = "książki" }),
            brulion.ui.open("Wróć", "", {}, { icon = "arrow-left", key = "escape" }),
            brulion.ui.run("Zacznij", "start", { icon = "plus" }),
            brulion.ui.link("Przysiad", "Siad", 12),
            brulion.ui.link("Bez linii"),
        }"#,
    );
    assert_eq!(
        kinds(&lines),
        vec!["button", "button", "open", "open", "run", "link", "link"]
    );
    let button = as_line!(lines[0], Button);
    assert_eq!(button.label, "Ocena");
    assert_eq!(button.action.name, "grade");
    assert_eq!(button.action.args, args(&[("card", Variant::Int(3))]));
    assert_eq!(button.look.key, "space");
    assert!(button.look.primary);
    assert_eq!(button.look.tone, vt::Tone::Danger);
    assert_eq!(button.look.hint, "4 d");
    assert_eq!(button.look.icon, "play");
    assert_eq!(vt::key_of_line(&lines[0].content), "space");
    assert!(vt::target_of_line(&lines[0].content).is_some());
    // A button whose action has no name is drawn and does nothing.
    assert!(vt::target_of_line(&lines[1].content).is_none());

    let open = as_line!(lines[2], Open);
    assert_eq!(open.target.view, "lista");
    assert_eq!(open.target.params, args(&[("tag", vtext("książki"))]));
    assert!(!open.styled);
    let back = as_line!(lines[3], Open);
    assert!(back.styled);
    assert_eq!(back.target.view, "");
    assert_eq!(back.look.key, "escape");
    assert_eq!(as_line!(lines[4], Run).icon, "plus"); // (its own icon)
    match vt::target_of_line(&lines[4].content) {
        Some(Target::Command(c)) => assert_eq!(c.command, "start"),
        other => panic!("{other:?}"),
    }

    // A link's line is counted from 1 where it is written, from 0 where it is opened.
    let link = as_line!(lines[5], Link);
    assert_eq!(link.target.page, "Przysiad");
    assert_eq!(link.label, "Siad");
    assert_eq!(link.target.line, 11);
    assert_eq!(as_line!(lines[6], Link).target.line, -1);
}

#[test]
fn menus_keep_items_with_a_target() {
    // An item is a view's action, another view, a page at its line or a day's journal — the
    // first of them it names; one without a label or a target is left out.
    let f = fixture();
    let lines = f.view(
        r#"brulion.ui.menu({
            { label = "Usuń", action = "remove", args = { id = 7 }, icon = "trash" },
            { label = "Inny widok", view = "lista", params = { a = "b" } },
            { label = "Strona", page = "Zadania", line = 5 },
            { label = "Dzień", journal = "2026-11-03" },
            { label = "Zły dzień", journal = "2026-13-40" },
            { label = "Nic" },
            { action = "bez etykiety" },
            { label = "Akcja wygrywa", action = "first", page = "Druga" },
        }, "Więcej")"#,
    );
    assert_eq!(kinds(&lines), vec!["menu"]);
    let menu = as_line!(lines[0], MenuButton);
    assert_eq!(menu.label, "Więcej");
    let labels: Vec<&str> = menu.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["Usuń", "Inny widok", "Strona", "Dzień", "Akcja wygrywa"]
    );
    let icons: Vec<String> = menu.items.iter().map(vt::menu_icon).collect();
    assert_eq!(icons, strings(&["trash", "", "file-text", "book-open", ""]));
    match &menu.items[0].target {
        Target::Action(a) => assert_eq!(a.args, args(&[("id", Variant::Int(7))])),
        other => panic!("{other:?}"),
    }
    match &menu.items[1].target {
        Target::View(v) => assert_eq!(v.params, args(&[("a", vtext("b"))])),
        other => panic!("{other:?}"),
    }
    match &menu.items[2].target {
        Target::Page(p) => assert_eq!(p.line, 4),
        other => panic!("{other:?}"),
    }
    match &menu.items[3].target {
        Target::Journal(j) => assert_eq!(j.date, "2026-11-03"),
        other => panic!("{other:?}"),
    }
    match &menu.items[4].target {
        Target::Action(a) => assert_eq!(a.name, "first"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_rows_controls() {
    let f = fixture();
    let lines = f.view(
        r#"brulion.ui.row({
            brulion.ui.check("skipped", "set", { ref = "a" }, { label = "Czytanie", menu = { { label = "Otwórz", page = "A" } } }),
            brulion.ui.check(true, "set"),
            brulion.ui.check(false, "set"),
            brulion.ui.stepper({ value = 82.5, step = 0, unit = "kg", action = "weight", args = { set = 1 } }),
            brulion.ui.text("× 5"),
            brulion.ui.heading("nie w rzędzie"),
            brulion.ui.row({ brulion.ui.link("Siad") }),
            brulion.ui.column({ brulion.ui.run("Start", "start") }),
            brulion.ui.menu({ { label = "A", action = "a" } }),
        })"#,
    );
    assert_eq!(kinds(&lines), vec!["row"]);
    let row = as_line!(lines[0], Row);
    assert!(!row.bare);
    // A heading is no control; a row or a column inside gives its children to the row.
    assert_eq!(
        row_kinds(row),
        vec![
            "check", "check", "check", "stepper", "text", "link", "run", "menu"
        ]
    );
    let skipped = as_control!(row.controls[0], Check);
    assert_eq!(skipped.state, vt::CheckState::Skipped);
    assert_eq!(skipped.label, "Czytanie");
    assert_eq!(skipped.action.args, args(&[("ref", vtext("a"))]));
    assert_eq!(skipped.menu.len(), 1);
    assert_eq!(vt::menu_of(&row.controls[0]).len(), 1);
    assert_eq!(
        as_control!(row.controls[1], Check).state,
        vt::CheckState::Done
    );
    assert_eq!(
        as_control!(row.controls[2], Check).state,
        vt::CheckState::Open
    );
    let stepper = as_control!(row.controls[3], Stepper);
    assert_eq!(stepper.value, 82.5);
    assert_eq!(stepper.step, 1.0); // a step of 0 is 1
    assert_eq!(stepper.unit, "kg");
    assert_eq!(vt::shown_text(&row.controls[4]), "× 5");
    assert_eq!(vt::shown_text(&row.controls[5]), "Siad");
}

#[test]
fn a_row_holds_at_most_its_controls() {
    let f = fixture();
    let lines = f.view(
        r#"(function()
            local controls = {}
            for i = 1, 40 do table.insert(controls, brulion.ui.text(tostring(i))) end
            return brulion.ui.row(controls)
        end)()"#,
    );
    assert_eq!(as_line!(lines[0], Row).controls.len(), vt::MAX_CONTROLS);
}

#[test]
fn fields_on_lines_of_their_own() {
    // An input, a select, a slider, a date, a toggle or a progress bar alone: a row of one without
    // a card.
    let f = fixture();
    let lines = f.view(
        r#"{
            brulion.ui.input({ value = "x", placeholder = "Co?", label = "Notatka", action = "note", multiline = true, submit = "Zapisz", keep = true }),
            brulion.ui.select({ options = { { label = "Słońce", value = "sun" }, "Deszcz", { value = 3 } }, value = "Deszcz", label = "Pogoda", action = "weather", args = { day = 1 } }),
            brulion.ui.slider({ value = 12, min = 2, max = 1, step = -1, unit = "°", label = "Ciepło", action = "level" }),
            brulion.ui.date({ value = "2026-11-21", label = "Dzień", action = "day" }),
            brulion.ui.toggle(true, "walked", nil, { label = "Spacer" }),
            brulion.ui.progress(12, 10, "12 z 10"),
            brulion.ui.progress({ value = -3, max = 0, label = "nic", tone = "warning" }),
        }"#,
    );
    assert_eq!(kinds(&lines), vec!["row"; 7]);
    let mut controls: Vec<&str> = Vec::new();
    for l in &lines {
        let row = as_line!(l, Row);
        assert!(row.bare);
        controls.extend(row_kinds(row));
    }
    assert_eq!(
        controls,
        vec![
            "input", "select", "slider", "date", "toggle", "progress", "progress"
        ]
    );
    let input = as_control!(as_line!(lines[0], Row).controls[0], Input);
    assert_eq!(input.value, "x");
    assert_eq!(input.placeholder, "Co?");
    assert_eq!(input.submit, "Zapisz");
    assert!(input.multiline);
    assert!(input.keep);

    let select_control = &as_line!(lines[1], Row).controls[0];
    let select = as_control!(select_control, Select);
    assert_eq!(select.options.len(), 3);
    assert_eq!(select.options[2].label, "3"); // a value without a label shows the value
    assert_eq!(select.selected, 1);
    assert_eq!(vt::shown_text(select_control), "Deszcz");
    // Its options are its menu: each gives the action its value, the chosen one ticked.
    let options = vt::menu_of(select_control);
    assert_eq!(options.len(), 3);
    match &options[0].target {
        Target::Action(a) => assert_eq!(
            a.args,
            args(&[("day", Variant::Int(1)), ("value", vtext("sun"))])
        ),
        other => panic!("{other:?}"),
    }
    assert_eq!(options[1].icon, "check");

    // A slider's max is never below its min, its step never 0 or less.
    let slider = as_control!(as_line!(lines[2], Row).controls[0], Slider);
    assert_eq!(slider.min, 2.0);
    assert_eq!(slider.max, 2.0);
    assert_eq!(slider.step, 1.0);
    assert_eq!(slider.value, 12.0);
    assert_eq!(vt::snapped(slider, 12.0), 2.0);

    assert_eq!(
        as_control!(as_line!(lines[3], Row).controls[0], DateField).value,
        "2026-11-21"
    );
    assert!(as_control!(as_line!(lines[4], Row).controls[0], Toggle).on);
    // A progress bar's value within 0 … its max, its max 1 when it has none above 0.
    let full = as_control!(as_line!(lines[5], Row).controls[0], Progress);
    assert_eq!(full.value, 10.0);
    assert_eq!(full.max, 10.0);
    let none = as_control!(as_line!(lines[6], Row).controls[0], Progress);
    assert_eq!(none.value, 0.0);
    assert_eq!(none.max, 1.0);
    assert_eq!(none.tone, vt::Tone::Warning);
}

#[test]
fn snapped_onto_the_grid() {
    // (min, max, step, value, expected)
    let rows: [(&str, f64, f64, f64, f64, f64); 7] = [
        ("on the grid", 0.0, 10.0, 1.0, 3.0, 3.0),
        ("nearest step", 0.0, 10.0, 2.5, 3.6, 2.5),
        ("from the min", 1.0, 5.0, 2.0, 2.2, 3.0),
        ("below the min", 1.0, 5.0, 1.0, -4.0, 1.0),
        ("above the max", 1.0, 5.0, 1.0, 9.0, 5.0),
        ("the last step beyond the max", 0.0, 5.0, 2.0, 4.9, 4.0),
        ("not a number", 2.0, 5.0, 1.0, f64::NAN, 2.0),
    ];
    for (name, min, max, step, value, expected) in rows {
        let slider = vt::Slider {
            value: 0.0,
            min,
            max,
            step,
            unit: String::new(),
            label: String::new(),
            action: vt::ViewAction::default(),
        };
        assert_eq!(vt::snapped(&slider, value), expected, "{name}");
    }
}

#[test]
fn a_months_days() {
    let f = fixture();
    let lines = f.view(
        r#"{
            brulion.ui.month({ month = "2026-02", label = "Luty", days = {
                ["2026-02-03"] = { state = "done", action = "toggle", args = { d = 3 }, menu = { { label = "Dziennik", journal = "2026-02-03" } } },
                ["2026-02-04"] = { state = "weird" },
                ["2026-02-05"] = { state = "skipped" },
            } }),
            brulion.ui.month({ month = "luty" }),
        }"#,
    );
    assert_eq!(kinds(&lines), vec!["month"]); // a month that names no month is left out
    let month = as_line!(lines[0], Month);
    assert_eq!(month.month, "2026-02");
    assert_eq!(month.label, "Luty");
    assert_eq!(month.days.len(), 28);
    assert_eq!(month.days[0].date, "2026-02-01");
    assert_eq!(month.days[0].state, vt::DayState::Rest);
    let third = &month.days[2];
    assert_eq!(third.state, vt::DayState::Done);
    let action = third.action.as_ref().expect("an action");
    assert_eq!(action.args, args(&[("d", Variant::Int(3))]));
    assert_eq!(third.menu.len(), 1);
    assert_eq!(month.days[3].state, vt::DayState::Rest); // a state no one knows
    assert!(month.days[3].action.is_none());
    assert_eq!(month.days[4].state, vt::DayState::Skipped);
}

#[test]
fn charts_and_tables() {
    let f = fixture();
    let lines = f.view(
        r#"{
            brulion.ui.chart({ kind = "bar", title = "Ciężar", labels = { "pn", "wt", "śr" }, series = { { name = "kg", values = { 80, nil, 82.5 } } } }),
            brulion.ui.chart({ labels = { "a", "b" }, series = { { name = "x", values = { 1 } } } }),
            brulion.ui.table({ "Ćwiczenie", "Seria", "kg" }, { { "Siad", 5, 100 }, { "Martwy", nil, 140 } }),
        }"#,
    );
    assert_eq!(
        kinds(&lines),
        vec!["chart", "chart", "tableHead", "tableRow", "tableRow"]
    );
    let bar = as_line!(lines[0], Chart);
    assert_eq!(bar.kind, vt::ChartKind::Bar);
    assert_eq!(bar.title, "Ciężar");
    assert_eq!(bar.labels, strings(&["pn", "wt", "śr"]));
    assert_eq!(bar.series.len(), 1);
    assert_eq!(bar.series[0].values, vec![Some(80.0), None, Some(82.5)]);
    // A series shorter than the labels has gaps after its values.
    let line = as_line!(lines[1], Chart);
    assert_eq!(line.kind, vt::ChartKind::Line);
    assert_eq!(line.series[0].values, vec![Some(1.0), None]);
    assert_eq!(
        as_line!(lines[2], TableHead).cells,
        strings(&["Ćwiczenie", "Seria", "kg"])
    );
    assert_eq!(
        as_line!(lines[3], TableRow).cells,
        strings(&["Siad", "5", "100"])
    );
    assert_eq!(
        as_line!(lines[4], TableRow).cells,
        strings(&["Martwy", "", "140"])
    );
}

#[test]
fn a_heatmaps_levels() {
    // Each cell a level 0 … 4 against its row's largest value (or the map's: scale "all"), its
    // text its own or its number; a row's note keeps every line's column.
    let f = fixture();
    let row_scale = f.view(
        r#"brulion.ui.heatmap({ columns = { "1", "2", "3", "4" }, label = "Objętość", rows = {
            { label = "Nogi", values = { 0, 25, 50, 100 }, note = "100" },
            { label = "Plecy", values = { 2, nil, 1, 0 }, texts = { "dwa" } },
        } })"#,
    );
    assert_eq!(
        kinds(&row_scale),
        vec!["heatmapHead", "heatmapRow", "heatmapRow"]
    );
    let head = as_line!(row_scale[0], HeatmapHead);
    assert_eq!(head.columns.len(), 4);
    assert_eq!(head.label, "Objętość");
    assert!(head.notes);
    let levels = |r: &vt::HeatmapRow| -> Vec<i64> { r.cells.iter().map(|c| c.level).collect() };
    let legs = as_line!(row_scale[1], HeatmapRow);
    assert_eq!(levels(legs), vec![0, 1, 2, 4]);
    assert_eq!(legs.note, "100");
    assert!(legs.notes);
    assert_eq!(legs.cells[2].text, "50");
    assert_eq!(legs.cells[0].text, "");
    let back = as_line!(row_scale[2], HeatmapRow);
    assert_eq!(levels(back), vec![4, 0, 2, 0]);
    assert_eq!(back.cells[0].text, "dwa");

    let all_scale = f.view(
        r#"brulion.ui.heatmap({ columns = { "1", "2" }, scale = "all", rows = {
            { label = "a", values = { 100, 50 } }, { label = "b", values = { 10, 1 } },
        } })"#,
    );
    assert_eq!(levels(as_line!(all_scale[2], HeatmapRow)), vec![1, 1]);
    assert!(!as_line!(all_scale[0], HeatmapHead).notes);
    // A heat map without columns is left out.
    assert!(
        f.view(
            "brulion.ui.heatmap({ columns = {}, rows = { { label = \"a\", values = { 1 } } } })"
        )
        .is_empty()
    );
}

#[test]
fn pictures_and_stats() {
    let f = fixture();
    let web = "{ src = \" https://example.org/a.png \", alt = \"Pies\", caption = \"Burek\" }";
    let lines = f.view(&format!(
        "{{ brulion.ui.pictures({{ \"assets/kot.jpg\", {web}, {{ alt = \"bez źródła\" }} }}, {{ label = \"Zwierzęta\" }}),
            brulion.ui.pictures({{}}),
            brulion.ui.stats({{ {{ label = \"Zrobione\", value = 3, tone = \"success\" }}, {{ label = \"Średnio\", value = 2.346 }}, {{}}, {{ value = \"dużo\" }} }}),
            brulion.ui.stats({{}}),
        }}"
    ));
    assert_eq!(kinds(&lines), vec!["pictures", "stats"]);
    let pictures = as_line!(lines[0], Pictures);
    assert_eq!(pictures.label, "Zwierzęta");
    assert_eq!(pictures.items.len(), 2);
    assert_eq!(pictures.items[0].src, "assets/kot.jpg");
    assert!(!pictures.items[0].web);
    assert_eq!(pictures.items[1].src, "https://example.org/a.png");
    assert!(pictures.items[1].web);
    assert_eq!(pictures.items[1].host, "example.org");
    assert_eq!(pictures.items[1].alt, "Pies");
    assert_eq!(pictures.items[1].caption, "Burek");
    let stats = as_line!(lines[1], Stats);
    assert_eq!(stats.items.len(), 3);
    assert_eq!(stats.items[0].value, "3");
    assert_eq!(stats.items[0].tone, vt::Tone::Success);
    assert_eq!(stats.items[1].value, "2.35"); // a number with at most two decimals
    assert_eq!(stats.items[2].label, "");
    assert_eq!(stats.items[2].value, "dużo");
}

#[test]
fn a_pages_own_parts() {
    // A header with its line and button (only a button, a run or an open), tabs of the extension's
    // views (none without a label or a view), the extension's timer.
    let f = fixture();
    let lines = f.view(
        r#"{
            brulion.ui.header("Siłownia", { text = "Treningi w dzienniku", button = brulion.ui.run("Zacznij trening", "start") }),
            brulion.ui.header("Bez przycisku", { button = brulion.ui.text("nie przycisk") }),
            brulion.ui.tabs({
                { label = "Dziś", view = "today", icon = "dumbbell" },
                { label = "Postęp", view = "progress", params = { weeks = 12 }, selected = true },
                { label = "Bez widoku" },
                { view = "bez-etykiety" },
            }, { selected = "progress", label = "Widoki siłowni" }),
            brulion.ui.tabs({}),
            brulion.ui.timer({ stop = "Pomiń" }),
            brulion.ui.timer(),
            brulion.ui.pager("listopad 2026", {
                previous = { label = "Poprzedni miesiąc", params = { month = "2026-10" } },
                next = { label = "Następny miesiąc", params = { month = "2026-12" } },
                reset = { label = "Ten miesiąc", params = {} },
            }),
            brulion.ui.pager("sam tytuł", { previous = { label = "bez params" } }),
        }"#,
    );
    assert_eq!(
        kinds(&lines),
        vec![
            "header", "header", "tabs", "timer", "timer", "pager", "pager"
        ]
    );
    let pager = as_line!(lines[5], Pager);
    assert_eq!(pager.title, "listopad 2026");
    let (previous, next, reset) = (
        pager.previous.as_ref().expect("previous"),
        pager.next.as_ref().expect("next"),
        pager.reset.as_ref().expect("reset"),
    );
    assert_eq!(previous.label, "Poprzedni miesiąc");
    assert_eq!(next.target.params, args(&[("month", vtext("2026-12"))]));
    assert_eq!(reset.target.params, VariantMap::new());
    assert!(as_line!(lines[6], Pager).previous.is_none()); // (a way without params is none)
    let header = as_line!(lines[0], Header);
    assert_eq!(header.title, "Siłownia");
    assert_eq!(header.text, "Treningi w dzienniku");
    assert_eq!(
        vt::control_kind_name(header.button.as_ref().expect("a button")),
        "run"
    );
    assert!(as_line!(lines[1], Header).button.is_none());
    let tabs = as_line!(lines[2], Tabs);
    assert_eq!(tabs.items.len(), 2);
    assert_eq!(tabs.items[0].label, "Dziś");
    assert_eq!(tabs.items[0].icon, "dumbbell");
    assert_eq!(tabs.items[1].target.view, "progress");
    assert_eq!(
        tabs.items[1].target.params,
        args(&[("weeks", Variant::Int(12))])
    );
    assert!(!tabs.items[0].selected);
    assert!(tabs.items[1].selected); // (raised whatever view it opens)
    assert_eq!(tabs.selected, "progress");
    assert_eq!(tabs.label, "Widoki siłowni");
    assert_eq!(as_line!(lines[3], Timer).stop, "Pomiń");
    assert_eq!(as_line!(lines[4], Timer).stop, "");
}

#[test]
fn at_most_its_lines() {
    let f = fixture();
    let lines = f.view(
        r#"(function()
            local lines = {}
            for i = 1, 2500 do table.insert(lines, brulion.ui.text(tostring(i))) end
            return brulion.ui.column(lines)
        end)()"#,
    );
    assert_eq!(lines.len(), vt::MAX_LINES);
}

#[test]
fn unknown_and_broken_nodes_are_left_out() {
    assert!(vt::parse_view(&VariantMap::new()).is_empty());
    assert!(vt::parse_view(&args(&[("type", vtext("sparkles"))])).is_empty());
    let node = args(&[
        ("type", vtext("column")),
        (
            "children",
            Variant::List(vec![
                vmap([("type", vtext("sparkles"))]),
                vtext("just text"),
                vmap([("type", vtext("heading")), ("text", vtext("Został"))]),
            ]),
        ),
    ]);
    assert_eq!(kinds(&vt::parse_view(&node)), vec!["heading"]);
    // Columns nested deeper than any view needs end the walk there.
    let mut deep = vmap([("type", vtext("heading")), ("text", vtext("dno"))]);
    for _ in 0..vt::MAX_DEPTH + 5 {
        deep = vmap([
            ("type", vtext("column")),
            ("children", Variant::List(vec![deep])),
        ]);
    }
    let Variant::Map(deep) = deep else {
        unreachable!()
    };
    assert!(vt::parse_view(&deep).is_empty());
}

#[test]
fn numbers() {
    let rows: [(f64, bool, &str); 6] = [
        (82.0, true, "82"),
        (82.5, true, "82,5"),
        (82.5, false, "82.5"),
        (2.346, false, "2.35"),
        (-0.001, false, "0"),
        (f64::INFINITY, false, ""),
    ];
    for (value, comma, shown) in rows {
        assert_eq!(vt::format_number(value, comma), shown, "{value}");
    }
}

#[test]
fn typed_numbers() {
    // What a stepper's field (and a form's) takes as a number. (None: not a number to write.)
    let nine_hundred = "9".repeat(400);
    let rows: Vec<(&str, &str, &str, Option<f64>)> = vec![
        ("comma", "82,5", "kg", Some(82.5)),
        ("point", "82.5", "kg", Some(82.5)),
        ("whole", "100", "kg", Some(100.0)),
        ("zero", "0", "", Some(0.0)),
        ("spaces around", "  12\t", "", Some(12.0)),
        ("thousands space", "1 000", "", Some(1000.0)),
        ("no whole part", ",5", "kg", Some(0.5)),
        ("separator last", "100.", "kg", Some(100.0)),
        ("with its unit", "82,5 kg", "kg", Some(82.5)),
        ("unit, no space, capitals", "82,5KG", "kg", Some(82.5)),
        ("empty", "", "kg", None),
        ("only spaces", "   ", "", None),
        ("the unit alone", "kg", "kg", None),
        ("another unit", "8 lb", "kg", None),
        ("a unit where none is shown", "8 kg", "", None),
        ("a word", "dużo", "", None),
        ("minus", "-5", "kg", None),
        ("plus", "+5", "kg", None),
        ("exponent", "1e3", "", None),
        ("inf", "inf", "", None),
        ("nan", "nan", "", None),
        ("two separators", "1,2.5", "", None),
        ("a separator alone", ",", "", None),
        ("fullwidth digit", "５", "", None),
        ("Arabic-Indic digit", "٣", "", None),
        ("too large", nine_hundred.as_str(), "", None),
    ];
    for (name, text, unit, value) in rows {
        assert_eq!(vt::parse_number(text, unit), value, "{name}");
    }
}

#[test]
fn steps_onto_the_grid() {
    // (name, value, step, direction, expected)
    let rows: [(&str, f64, f64, i32, f64); 14] = [
        ("on the grid, up", 30.0, 2.5, 1, 32.5),
        ("on the grid, down", 30.0, 2.5, -1, 27.5),
        ("typed between, up", 31.0, 2.5, 1, 32.5),
        (
            "typed between, down: the grid value below",
            31.0,
            2.5,
            -1,
            30.0,
        ),
        ("just under a grid value, down", 32.4, 2.5, -1, 30.0),
        ("lb", 102.5, 5.0, -1, 100.0),
        ("never below 0", 0.0, 2.5, -1, 0.0),
        ("from a fraction to 0", 1.0, 2.5, -1, 0.0),
        ("binary fractions on the grid", 0.3, 0.1, 1, 0.4),
        ("binary fractions, down", 0.3, 0.1, -1, 0.2),
        ("reps", 8.0, 1.0, 1, 9.0),
        ("step 0 is 1", 7.0, 0.0, 1, 8.0),
        ("negative step is 1", 7.0, -2.0, -1, 6.0),
        ("NaN value is 0", f64::NAN, 1.0, 1, 1.0),
    ];
    for (name, value, step, direction, expected) in rows {
        let stepped = vt::step_number(value, step, direction);
        assert!((stepped - expected).abs() < 1e-9, "{name}: {stepped:.17}");
    }
}

#[test]
fn grid_containers_preserve_children_and_pack_controls() {
    let grid_node = |cols: i64, children: Vec<Variant>| -> VariantMap {
        args(&[
            ("type", vtext("grid")),
            ("columns", Variant::Int(cols)),
            ("children", Variant::List(children)),
        ])
    };
    let text_child = |s: &str| Variant::Map(args(&[("type", vtext("text")), ("text", vtext(s))]));
    let heading_child =
        |s: &str| Variant::Map(args(&[("type", vtext("heading")), ("text", vtext(s))]));
    let card_child = |children: Vec<Variant>| {
        Variant::Map(args(&[
            ("type", vtext("card")),
            ("children", Variant::List(children)),
        ]))
    };

    // 1. Multi-column grid of controls packs into bare rows of `columns` width.
    let lines = vt::parse_view(&grid_node(
        2,
        vec![text_child("A"), text_child("B"), text_child("C")],
    ));
    assert_eq!(kinds(&lines), vec!["row", "row"]);
    let r0 = as_line!(lines[0], Row);
    assert!(r0.bare);
    assert_eq!(row_kinds(r0), vec!["text", "text"]);
    assert_eq!(as_control!(r0.controls[0], Text).text, "A");
    assert_eq!(as_control!(r0.controls[1], Text).text, "B");
    let r1 = as_line!(lines[1], Row);
    assert!(r1.bare);
    assert_eq!(row_kinds(r1), vec!["text"]);
    assert_eq!(as_control!(r1.controls[0], Text).text, "C");

    // 2. Single-column grid behaves like a column without dropping children.
    let single = vt::parse_view(&grid_node(
        1,
        vec![heading_child("Top"), card_child(vec![text_child("Inside")])],
    ));
    assert_eq!(kinds(&single), vec!["heading", "text"]);
    assert_eq!(single[1].card, vt::CardPart::Only);

    // 3. Mixed block + control children in a multi-column grid never drop anything.
    let mixed = vt::parse_view(&grid_node(
        2,
        vec![
            text_child("One"),
            card_child(vec![text_child("Card")]),
            text_child("Two"),
            text_child("Three"),
        ],
    ));
    assert_eq!(kinds(&mixed), vec!["row", "text", "row"]);
    assert_eq!(as_line!(mixed[0], Row).controls.len(), 1);
    assert_eq!(mixed[1].card, vt::CardPart::Only);
    assert_eq!(as_line!(mixed[2], Row).controls.len(), 2);

    // 4. Grid inside a row contributes its children to the row.
    let row_with_grid = args(&[
        ("type", vtext("row")),
        (
            "children",
            Variant::List(vec![Variant::Map(grid_node(
                2,
                vec![text_child("X"), text_child("Y")],
            ))]),
        ),
    ]);
    let in_row = vt::parse_view(&row_with_grid);
    assert_eq!(kinds(&in_row), vec!["row"]);
    assert_eq!(row_kinds(as_line!(in_row[0], Row)), vec!["text", "text"]);
}
