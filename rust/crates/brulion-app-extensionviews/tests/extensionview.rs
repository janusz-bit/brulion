//! Port of `tests/app/extensionviews/tst_atrament_extensionview.cpp` (all 18 test functions and
//! every `_data()` row), exercising the real Polish Luau extension view (`kSource`) through
//! `brulion-extensions::Engine`, `ExtensionViewState`, and `ExtensionPageController`.

use brulion_app_extensionviews::charts::{heat_cell_style, table_column_widths};
use brulion_app_extensionviews::look::{
    ExtensionPageLook, button_ink, day_ink, slider_look, switch_look, tabs_look,
};
use brulion_app_extensionviews::parts::{
    ClickOrigin, FocusTarget, Keystroke, PART_LINE, PART_SUBMIT, SmallAction, is_styled_button,
    line_width, part_named,
};
use brulion_app_extensionviews::{
    AriaRole, Color, ExtensionPageController, ExtensionViewSource, ExtensionViewState,
    ModelRequest, Point, Rect, UpdateKind, ViewEvent,
};
use brulion_extensions::viewtree::{CardPart, DayState, LineContent};
use brulion_extensions::{Variant, VariantMap, vtext};

/// Exact Luau extension view from `tests/app/extensionviews/tst_atrament_extensionview.cpp`.
const VIEW_LUAU: &str = r#"
local said = ""
local weight, level, walked = 80, 5, false
brulion.view("v", function(params)
    return brulion.ui.column({
        brulion.ui.heading("Dziś"),
        brulion.ui.text("Seria 5 dni", { icon = "flame", tone = "success" }),
        brulion.ui.stats({ { label = "Serie", value = 3 }, { label = "Kg", value = 82.5, tone = "accent" } }),
        brulion.ui.card({
            brulion.ui.row({
                brulion.ui.check(false, "tick", { what = "check" }, { label = "Medytacja", menu = { { label = "Pomiń", action = "tick", args = { what = "menu" } } } }),
                brulion.ui.text("Medytacja"),
                brulion.ui.link("Siad", "Przysiad"),
                brulion.ui.button("Dobrze", "tick", { what = "good" }, { key = "g", hint = "4 d" }),
                brulion.ui.button("Zwykły", "tick", { what = "plain" }),
            }),
            brulion.ui.divider(),
            brulion.ui.progress(3, 4, "3 z 4"),
        }),
        brulion.ui.open("Lista", "lista", { tag = "a" }, { icon = "list" }),
        brulion.ui.run("Zacznij", "start"),
        brulion.ui.menu({ { label = "Strona", page = "Siad" } }, "Więcej"),
        brulion.ui.text(`said: {said}`),
        brulion.ui.markdown("**Następne:** [[Książki]]\n\n- jeden\n- dwa", { size = "large" }),
        brulion.ui.empty("Pusto", "Nic tu nie ma.", "inbox"),
        brulion.ui.button("Usuń", "tick", { what = "danger" }, { tone = "danger" }),
        brulion.ui.row({
            brulion.ui.input({ placeholder = "Co?", label = "Notatka", action = "field", args = { what = "note" } }),
            brulion.ui.stepper({ value = weight, step = 2.5, unit = "kg", action = "weigh" }),
            brulion.ui.select({ options = { { label = "Słońce", value = "sun" }, "Deszcz" }, value = "sun", label = "Pogoda", action = "field", args = { what = "weather" } }),
            brulion.ui.slider({ value = level, min = 0, max = 10, step = 2.5, label = "Poziom", action = "level" }),
            brulion.ui.date({ value = "2026-11-21", label = "Dzień", action = "field", args = { what = "day" } }),
            brulion.ui.toggle(walked, "walk", nil, { label = "Spacer" }),
            brulion.ui.select({ options = {}, label = "Pusto", action = "field" }),
        }),
        brulion.ui.table({ "Ćwiczenie", "Seria", "kg" }, { { "Siad", "5×5", "100" } }),
        brulion.ui.chart({ kind = "bar", title = "Ciężar", labels = { "pn", "wt" }, series = { { name = "kg", values = { 80, 82.5 } } } }),
        brulion.ui.heatmap({ columns = { "1", "2", "3" }, label = "Objętość", rows = { { label = "Nogi", values = { 0, 5, 10 }, note = "10" } } }),
        brulion.ui.month({ month = "2026-11", label = "Listopad", days = {
            ["2026-11-03"] = { state = "done", action = "field", args = { what = "day3" }, menu = { { label = "Dziennik", journal = "2026-11-03" } } },
            ["2026-11-04"] = { state = "missed" },
        } }),
        brulion.ui.pictures({ { src = "assets/kot.png", alt = "Kot", caption = "Mruczek" }, "https:" .. "//example.org/pies.png" }, { label = "Zwierzęta" }),
        brulion.ui.header("Siłownia", { text = "Treningi w dzienniku, każdy dzień od nowa", button = brulion.ui.run("Odpocznij", "rest") }),
        brulion.ui.tabs({ { label = "Ten", view = "v", icon = "dumbbell" }, { label = "Lista", view = "lista", params = { a = 1 } } }, { label = "Widoki" }),
        brulion.ui.timer({ stop = "Pomiń" }),
        brulion.ui.pager("listopad 2026", { previous = { label = "Poprzedni miesiąc", params = { month = "2026-10" } },
            next = { label = "Następny miesiąc", params = { month = "2026-12" } }, reset = { label = "Ten miesiąc", params = {} } }),
    })
end, {
    tick = function(a) said = a.what end,
    field = function(a) said = `{a.what}={a.value}` end,
    weigh = function(a) weight = a.value; said = `weight={a.value}` end,
    level = function(a) level = a.value; said = `level={a.value}` end,
    walk = function(a) walked = a.value; said = `walk={a.value}` end,
})
brulion.command("start", function() said = "start" end)
brulion.command("rest", function() brulion.timer(60, { label = "Przerwa" }) end)
"#;

const HEADING_LINE: usize = 0;
const ROW_LINE: usize = 3;
const DIVIDER_LINE: usize = 4;
const PROGRESS_LINE: usize = 5;
const OPEN_LINE: usize = 6;
const RUN_LINE: usize = 7;
const MENU_LINE: usize = 8;
const SAID_LINE: usize = 9;
const MARKDOWN_LINE: usize = 10;
const DANGER_LINE: usize = 12;
const FIELDS_LINE: usize = 13;
const CHART_LINE: usize = 16;
const HEAT_ROW_LINE: usize = 18;
const MONTH_LINE: usize = 19;
const PICTURES_LINE: usize = 20;
const HEADER_LINE: usize = 21;
const TABS_LINE: usize = 22;
const TIMER_LINE: usize = 23;
const PAGER_LINE: usize = 24;

const NOTE_CTRL: usize = 0;
const WEIGHT_CTRL: usize = 1;
const WEATHER_CTRL: usize = 2;
const LEVEL_CTRL: usize = 3;
const DAY_CTRL: usize = 4;
const WALK_CTRL: usize = 5;

fn setup() -> (ExtensionViewState, ExtensionPageController) {
    let mut model = ExtensionViewState::from_luau("widok", VIEW_LUAU, "v", "2026-11-30")
        .expect("Luau extension loads");
    assert!(model.error().is_empty(), "error: {}", model.error());
    model.add_local_picture("assets/kot.png");
    model.refresh();

    let mut view = ExtensionPageController::new();
    let mut look_map = VariantMap::new();
    look_map.insert("label".into(), vtext("Widok"));
    look_map.insert("card".into(), vtext("#f0f0ff"));
    look_map.insert("today".into(), vtext("2026-11-30"));
    look_map.insert("weekStart".into(), Variant::Int(1));
    look_map.insert(
        "weekdays".into(),
        Variant::StringList(vec![
            "pn".into(),
            "wt".into(),
            "śr".into(),
            "cz".into(),
            "pt".into(),
            "so".into(),
            "nd".into(),
        ]),
    );
    view.set_look(ExtensionPageLook::from_map(&look_map));
    settle(&mut view, &mut model, 720.0);
    let _ = view.take_events();
    (model, view)
}

fn settle(view: &mut ExtensionPageController, model: &mut ExtensionViewState, width: f32) {
    loop {
        view.flush_deferred(model);
        view.sync_frame(Some(model), width, 1.0);
        if view.pending_deferred_count() == 0 {
            break;
        }
    }
    for row in 0..model.row_count() {
        let y = (row as f32) * 40.0;
        view.parts_mut()
            .record(row, PART_LINE, Rect::new(16.0, y, width - 32.0, 32.0), true);
        if let Some(line) = model.typed_line(row) {
            match &line.content {
                LineContent::Row(r) => {
                    for i in 0..r.controls.len() {
                        view.parts_mut().record(
                            row,
                            i as i32,
                            Rect::new(20.0 + (i as f32) * 80.0, y, 72.0, 32.0),
                            false,
                        );
                    }
                }
                LineContent::HeatmapRow(h) => {
                    for col in 0..h.cells.len() {
                        view.parts_mut().record(
                            row,
                            col as i32,
                            Rect::new(200.0 + (col as f32) * 25.0, y, 22.0, 22.0),
                            false,
                        );
                    }
                }
                LineContent::Pager(_) => {
                    for c in 0..3 {
                        view.parts_mut().record(
                            row,
                            c,
                            Rect::new(20.0 + (c as f32) * 80.0, y, 32.0, 32.0),
                            false,
                        );
                    }
                }
                _ => {
                    view.parts_mut()
                        .record(row, 0, Rect::new(20.0, y, 120.0, 32.0), false);
                }
            }
        }
    }
}

fn said(model: &ExtensionViewState) -> &str {
    model.line_text(SAID_LINE).unwrap_or("")
}

#[test]
fn every_line_is_drawn() {
    let (mut model, mut view) = setup();
    assert_eq!(model.row_count(), PAGER_LINE + 1);
    assert_eq!(view.drawn_rows(), model.row_count());

    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::List, "Widok").is_some());
    assert_eq!(
        snap.find_aria(AriaRole::Heading, "Dziś")
            .and_then(|n| n.row),
        Some(HEADING_LINE)
    );
    assert!(snap.find_aria(AriaRole::ListItem, "Seria 5 dni").is_some());
    assert!(snap.find_aria(AriaRole::Text, "Kg: 82.5").is_some());

    let check = snap
        .find_aria(AriaRole::CheckBox, "Medytacja: not done")
        .expect("check box");
    assert_eq!(check.description, "Right-click or press and hold for more");
    assert!(snap.find_aria(AriaRole::Link, "Przysiad").is_some());

    let good = snap
        .find_aria(AriaRole::Button, "Dobrze, 4 d")
        .expect("styled button");
    assert_eq!(good.description, "Shortcut: G");
    assert!(snap.find_aria(AriaRole::ProgressBar, "3 z 4").is_some());
    assert!(snap.find_aria(AriaRole::Button, "Lista").is_some());
    assert!(snap.find_aria(AriaRole::Button, "Zacznij").is_some());
    assert!(snap.find_aria(AriaRole::Button, "Więcej").is_some());
    assert!(snap.find_aria(AriaRole::Heading, "Pusto").is_some());
    assert!(snap.find_aria(AriaRole::Button, "Usuń").is_some());

    let danger_ink = snap
        .button_inks
        .get(&(DANGER_LINE, 0))
        .expect("danger button ink");
    assert_eq!(danger_ink.tint, view.look().danger_bg);

    view.tap(DANGER_LINE, -1, 0.0, &mut model);
    assert_eq!(said(&model), "said: danger");
    assert_eq!(model.last_update(), Some(UpdateKind::InPlace));
}

#[test]
fn controls_in_their_qml_twins_colours() {
    let (mut model, mut view) = setup();
    let mut dark_map = VariantMap::new();
    dark_map.insert("segment".into(), vtext("#3e3e43"));
    dark_map.insert("segmentBorder".into(), vtext("#7a7a84"));
    dark_map.insert("segmentTrack".into(), vtext("transparent"));
    dark_map.insert("sunken".into(), vtext("#141417"));
    dark_map.insert("card".into(), vtext("#1c1c20"));
    dark_map.insert("link".into(), vtext("#86b7ff"));
    dark_map.insert("accent".into(), vtext("#ff7a66"));
    dark_map.insert("background".into(), vtext("#000001"));
    dark_map.insert("switchKnob".into(), vtext("#fffffe"));
    dark_map.insert("switchOff".into(), vtext("#5a5a64"));
    dark_map.insert("dark".into(), Variant::Bool(true));
    view.set_look(ExtensionPageLook::from_map(&dark_map));
    settle(&mut view, &mut model, 720.0);

    let snap = view.snapshot(Some(&model), None);
    let tabs = snap.tabs_looks[&TABS_LINE];
    assert_eq!(tabs, tabs_look(view.look()));
    assert_eq!(tabs.raised, Color::rgb(0x3e3e43));
    assert_eq!(tabs.raised_border, Color::rgb(0x7a7a84));
    assert_eq!(tabs.band, Color::rgb(0x141417));
    assert!(tabs.band_border.is_transparent());

    let sl = snap.slider_looks[&(FIELDS_LINE, LEVEL_CTRL)];
    assert_eq!(sl, slider_look(view.look()));
    assert_eq!(sl.knob, Color::rgb(0x1c1c20));
    assert_eq!(sl.fill, Color::rgb(0x86b7ff));
    assert_eq!(sl.rail, Color::rgb(0x5a5a64));

    assert_eq!(
        snap.switch_looks[&(FIELDS_LINE, WALK_CTRL)],
        switch_look(view.look(), false)
    );
    assert_eq!(
        snap.switch_looks[&(FIELDS_LINE, WALK_CTRL)].knob,
        Color::rgb(0xfffffe)
    );

    view.tap(FIELDS_LINE, WALK_CTRL as i32, 1.0, &mut model);
    assert_eq!(said(&model), "said: walk=true");
    settle(&mut view, &mut model, 720.0);
    let snap_on = view.snapshot(Some(&model), None);
    assert_eq!(
        snap_on.switch_looks[&(FIELDS_LINE, WALK_CTRL)].knob,
        Color::rgb(0x000001)
    );

    view.tap(FIELDS_LINE, WALK_CTRL as i32, 0.0, &mut model);
    assert_eq!(said(&model), "said: walk=false");
}

#[test]
fn the_model_gone_midway() {
    let (_model, mut view) = setup();
    view.sync_frame(None, 720.0, 1.0);
    assert_eq!(view.drawn_rows(), 0);
    let snap = view.snapshot(None, None);
    assert_eq!(snap.rows, 0);
    assert!(!view.key_down(&Keystroke::plain("g"), None));
}

#[test]
fn markdown_as_a_note_shows_it() {
    let (model, mut view) = setup();
    let snap = view.snapshot(Some(&model), None);
    let link = snap
        .find_aria_containing(AriaRole::Link, "Książki")
        .expect("wiki link in markdown");
    assert_eq!(link.row, Some(MARKDOWN_LINE));

    let md_links = &snap.markdown_links[&MARKDOWN_LINE];
    assert_eq!(md_links.len(), 1);
    view.click_markdown_link(&md_links[0].href);
    let events = view.take_events();
    assert_eq!(events.len(), 1);
    match &events[0] {
        ViewEvent::OpenLink { url } => assert!(url.contains("Ksi"), "url={url}"),
        other => panic!("expected OpenLink, got {other:?}"),
    }

    let blocks = model.markdown_at(MARKDOWN_LINE).expect("markdown blocks");
    assert_eq!(blocks.len(), 3);
    assert!(blocks[1].html.starts_with('•'));
    assert!(snap.find_aria_containing(AriaRole::Text, "jeden").is_some());
}

#[test]
fn parts_by_name() {
    let rows = [
        ("the line", "line", PART_LINE),
        ("a control", "control3", 3),
        ("the first", "control0", 0),
        ("no number", "controlx", PART_LINE),
        ("below 0", "control-1", PART_LINE),
        ("another word", "box", PART_LINE),
        ("a field's button", "submit2", PART_SUBMIT + 2),
        ("a button of no number", "submit", PART_LINE),
    ];
    for (label, name, expected) in rows {
        assert_eq!(part_named(name), expected, "row: {label}");
    }
}

#[test]
fn a_cards_lines_are_one_card() {
    let (model, mut view) = setup();
    let snap = view.snapshot(Some(&model), None);
    assert_eq!(snap.cards[ROW_LINE], CardPart::First);
    assert_eq!(snap.cards[DIVIDER_LINE], CardPart::Middle);
    assert_eq!(snap.cards[PROGRESS_LINE], CardPart::Last);
    let in_card_count = snap.cards.iter().filter(|&&c| c != CardPart::None).count();
    assert_eq!(in_card_count, 3);
}

#[test]
fn taps_go_to_the_model() {
    let (mut model, mut view) = setup();
    view.tap(ROW_LINE, 3, 0.0, &mut model);
    assert_eq!(said(&model), "said: good");

    view.tap(ROW_LINE, 0, 0.0, &mut model);
    assert_eq!(said(&model), "said: check");

    view.tap(RUN_LINE, -1, 0.0, &mut model);
    assert_eq!(said(&model), "said: start");

    view.tap(ROW_LINE, 2, 0.0, &mut model);
    view.tap(OPEN_LINE, -1, 0.0, &mut model);
    let reqs = model.take_requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(
        reqs[0],
        ModelRequest::Page {
            page: "Siad".into(),
            line: -1
        }
    );
    match &reqs[1] {
        ModelRequest::View { view: v, params } => {
            assert_eq!(v, "lista");
            assert_eq!(params.get("tag"), Some(&vtext("a")));
        }
        other => panic!("expected View request, got {other:?}"),
    }

    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::ListItem, "said: start").is_some());
}

#[test]
fn keys_tap_their_buttons() {
    let (mut model, mut view) = setup();
    assert!(view.key_down(&Keystroke::plain("g"), Some(&mut model)));
    assert_eq!(said(&model), "said: good");
    assert!(!view.key_down(&Keystroke::plain("x"), Some(&mut model)));
    assert_eq!(said(&model), "said: good");
}

#[test]
fn tab_goes_through_the_controls() {
    let (mut model, mut view) = setup();
    assert!(!view.keyboard_focus_visible());

    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(ROW_LINE, 0)));
    assert!(view.keyboard_focus_visible());

    assert!(view.key_down(&Keystroke::plain("space"), Some(&mut model)));
    assert_eq!(said(&model), "said: check");

    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(ROW_LINE, 3)));
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    assert_eq!(said(&model), "said: good");

    assert!(view.key_down(&Keystroke::parse("shift-tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(ROW_LINE, 2)));

    for _ in 0..4 {
        assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    }
    assert_eq!(view.focused(), Some(FocusTarget::new(RUN_LINE, 0)));

    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(MENU_LINE, 0)));
    let _ = view.take_events();
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    let dots = view.part_bounds(MENU_LINE, 0).expect("menu bounds");
    let menu_ev = view
        .take_events()
        .into_iter()
        .find(|e| matches!(e, ViewEvent::Menu { .. }))
        .expect("menu event");
    assert_eq!(
        menu_ev,
        ViewEvent::Menu {
            row: MENU_LINE,
            control: -1,
            date: String::new(),
            at: Point::new(dots.left(), dots.bottom()),
        }
    );

    // Pointer press clears the keyboard focus ring until Tab again.
    view.pointer_down();
    view.set_focus(Some(FocusTarget::new(ROW_LINE, 0)), false);
    view.pointer_up(Some(&model));
    assert!(!view.keyboard_focus_visible());

    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(ROW_LINE, 2)));
    assert!(view.keyboard_focus_visible());
}

#[test]
fn the_keyboards_menu_and_the_plain_button() {
    let (mut model, mut view) = setup();
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    let _ = view.take_events();
    assert!(view.key_down(&Keystroke::parse("shift-f10"), Some(&mut model)));
    let box_bounds = view.part_bounds(ROW_LINE, 0).expect("check bounds");
    let menu = view
        .take_events()
        .into_iter()
        .find(|e| matches!(e, ViewEvent::Menu { .. }))
        .expect("check menu event");
    assert_eq!(
        menu,
        ViewEvent::Menu {
            row: ROW_LINE,
            control: 0,
            date: String::new(),
            at: Point::new(box_bounds.left(), box_bounds.bottom()),
        }
    );

    // Control 4 ("Zwykły") has no look of its own -> small button, control 3 ("Dobrze") is styled.
    let LineContent::Row(r) = &model.typed_line(ROW_LINE).unwrap().content else {
        panic!("expected Row");
    };
    let brulion_extensions::viewtree::Control::Button(styled) = &r.controls[3] else {
        panic!("expected Button");
    };
    let brulion_extensions::viewtree::Control::Button(plain) = &r.controls[4] else {
        panic!("expected Button");
    };
    assert!(is_styled_button(&styled.look));
    assert!(!is_styled_button(&plain.look));
    let _ = button_ink(view.look(), &styled.look);

    view.tap(ROW_LINE, 4, 0.0, &mut model);
    assert_eq!(said(&model), "said: plain");
}

#[test]
fn fields_take_what_is_typed_or_chosen() {
    let (mut model, mut view) = setup();

    // Text field: Polish diacritics, Enter submits and empties the field.
    view.set_focus(Some(FocusTarget::new(FIELDS_LINE, NOTE_CTRL as i32)), false);
    settle(&mut view, &mut model, 720.0);
    view.type_in_field(FIELDS_LINE, NOTE_CTRL, "Zażółć", false);
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: note=Zażółć");
    assert_eq!(view.field_text(FIELDS_LINE, NOTE_CTRL), "");
    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::TextInput, "Notatka").is_some());

    // Submit button submits too.
    view.type_in_field(FIELDS_LINE, NOTE_CTRL, "Łąka", false);
    assert!(snap.find_aria(AriaRole::Button, "Add").is_some());
    view.click_small_button(
        FIELDS_LINE,
        NOTE_CTRL as i32 + PART_SUBMIT,
        SmallAction::Submit,
        ClickOrigin::Pointer(Point::new(10.0, 10.0)),
        &mut model,
    );
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: note=Łąka");

    // Stepper: + steps from 80 to 82.5; typing "90,5" + Enter writes 90.5.
    view.step_field(FIELDS_LINE, WEIGHT_CTRL, 1);
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=82.5");

    view.set_focus(
        Some(FocusTarget::new(FIELDS_LINE, WEIGHT_CTRL as i32)),
        false,
    );
    settle(&mut view, &mut model, 720.0);
    view.type_in_field(FIELDS_LINE, WEIGHT_CTRL, "90,5", true);
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=90.5");

    // Up/Down step onto the 2.5 grid; Less steps down.
    assert!(view.key_down(&Keystroke::plain("up"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=92.5");

    assert!(view.key_down(&Keystroke::plain("down"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=90");

    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::Button, "Less: 90 kg").is_some());
    view.step_field(FIELDS_LINE, WEIGHT_CTRL, -1);
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=87.5");

    // Typed text is applied first, then stepped from it.
    view.type_in_field(FIELDS_LINE, WEIGHT_CTRL, "50", true);
    view.step_field(FIELDS_LINE, WEIGHT_CTRL, 1);
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=52.5");

    // Typed and left (focus moves elsewhere): typed value is written.
    view.type_in_field(FIELDS_LINE, WEIGHT_CTRL, "60", true);
    view.set_focus(Some(FocusTarget::new(FIELDS_LINE, NOTE_CTRL as i32)), false);
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=60");

    // Empty text field's Enter gives nothing.
    assert_eq!(view.field_text(FIELDS_LINE, NOTE_CTRL), "");
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=60");

    // Select and date ask the host.
    let _ = view.take_events();
    view.click_small_button(
        FIELDS_LINE,
        WEATHER_CTRL as i32,
        SmallAction::Menu,
        ClickOrigin::Pointer(Point::new(50.0, 60.0)),
        &mut model,
    );
    let events = view.take_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        events[0],
        ViewEvent::Menu {
            row: FIELDS_LINE,
            control: 2,
            ..
        }
    ));
    assert_eq!(
        model.menu_labels(FIELDS_LINE, WEATHER_CTRL as i32, ""),
        vec!["Słońce", "Deszcz"]
    );
    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::Button, "Pogoda: Słońce").is_some());

    // Empty select is disabled and unfocusable.
    let empty_sel = snap
        .find_aria(AriaRole::Button, "Pusto: Choose…")
        .expect("empty select");
    assert!(empty_sel.disabled && !empty_sel.focusable);
    view.click_small_button(
        FIELDS_LINE,
        6,
        SmallAction::None,
        ClickOrigin::Pointer(Point::new(10.0, 10.0)),
        &mut model,
    );
    assert!(view.take_events().is_empty());

    // Date opens calendar picker.
    view.click_small_button(
        FIELDS_LINE,
        DAY_CTRL as i32,
        SmallAction::Date,
        ClickOrigin::Pointer(Point::new(50.0, 60.0)),
        &mut model,
    );
    assert_eq!(
        view.take_events(),
        vec![ViewEvent::OpenDatePicker {
            row: FIELDS_LINE,
            control: DAY_CTRL,
            date: "2026-11-21".into(),
        }]
    );

    // Toggle switches state.
    view.tap(FIELDS_LINE, WALK_CTRL as i32, 1.0, &mut model);
    assert_eq!(said(&model), "said: walk=true");
    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::Switch, "Spacer").is_some());

    // Slider dragged: action fires only after pointer release, snapped onto step grid.
    view.pointer_down();
    view.slide_to(FIELDS_LINE, LEVEL_CTRL, 8.1, true);
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: walk=true"); // not yet committed while held
    view.pointer_up(Some(&model));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: level=7.5");
}

#[test]
fn the_keyboard_in_fields_and_page_parts() {
    let (mut model, mut view) = setup();

    // Typing "gęś" in a text field does not trigger button shortcut "g".
    view.set_focus(Some(FocusTarget::new(FIELDS_LINE, NOTE_CTRL as i32)), false);
    settle(&mut view, &mut model, 720.0);
    assert!(!view.key_down(&Keystroke::plain("g"), Some(&mut model)));
    view.type_in_field(FIELDS_LINE, NOTE_CTRL, "gęś", false);
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: note=gęś");

    // Tab moves to submit0, then to stepper.
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(
        view.focused(),
        Some(FocusTarget::new(FIELDS_LINE, part_named("submit0")))
    );
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(
        view.focused(),
        Some(FocusTarget::new(FIELDS_LINE, WEIGHT_CTRL as i32))
    );
    settle(&mut view, &mut model, 720.0);
    view.type_in_field(FIELDS_LINE, WEIGHT_CTRL, "7", true);
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: weight=7");

    // Tab past select to slider; Right arrow commits immediately onto 2.5 grid.
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(
        view.focused(),
        Some(FocusTarget::new(FIELDS_LINE, LEVEL_CTRL as i32))
    );
    assert!(view.key_down(&Keystroke::plain("right"), Some(&mut model)));
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: level=7.5");

    // Screen reader hears Polish decimal comma and label once (not duplicated as a Text node).
    let snap = view.snapshot(Some(&model), None);
    let slider = snap.find_aria(AriaRole::Slider, "Poziom").expect("slider");
    assert_eq!(slider.value, "7,5");
    assert!(snap.find_aria(AriaRole::Text, "Poziom").is_none());

    // Accessibility increment steps slider to 10.
    view.slide_to(FIELDS_LINE, LEVEL_CTRL, 10.0, true);
    settle(&mut view, &mut model, 720.0);
    assert_eq!(said(&model), "said: level=10");

    // Tab from Walk through Pictures -> Header -> Enter starts timer -> Tabs -> Timer -> Space stops timer.
    view.set_focus(Some(FocusTarget::new(FIELDS_LINE, WALK_CTRL as i32)), false);
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(PICTURES_LINE, 0)));
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(HEADER_LINE, 0)));
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    assert!(model.timer().remaining > 0);
    settle(&mut view, &mut model, 720.0);

    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(TABS_LINE, 0)));
    assert!(view.key_down(&Keystroke::parse("tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(TIMER_LINE, 0)));
    assert!(view.key_down(&Keystroke::plain("space"), Some(&mut model)));
    assert_eq!(model.timer().remaining, 0);
}

#[test]
fn tables_charts_heat_maps_and_months() {
    let (mut model, mut view) = setup();
    let snap = view.snapshot(Some(&model), None);

    assert!(
        snap.find_aria(AriaRole::ColumnHeader, "Ćwiczenie")
            .is_some()
    );
    assert!(snap.find_aria(AriaRole::Cell, "5×5").is_some());
    assert_eq!(table_column_widths(424.0, 3), vec![84.0, 148.0, 84.0]);

    let chart = snap.find_aria(AriaRole::Image, "Bar chart").expect("chart");
    assert!(chart.description.contains("Ciężar"));
    assert!(snap.chart_heights[&CHART_LINE] > 100.0);

    assert!(snap.find_aria(AriaRole::Row, "Nogi: 10").is_some());
    assert!(snap.find_aria(AriaRole::Cell, "10").is_some());

    // Heat cell hover / leave / tap-lock / tap-unlock tooltip cycle.
    let hot = view.part_bounds(HEAT_ROW_LINE, 2).expect("heat cell 2");
    let _ = view.take_events();
    view.hover_heat(HEAT_ROW_LINE, 2, true, Some(&model));
    assert!(view.take_events().contains(&ViewEvent::Tooltip {
        text: "10".into(),
        bounds: Some(hot),
    }));
    view.hover_heat(HEAT_ROW_LINE, 2, false, Some(&model));
    assert!(view.take_events().contains(&ViewEvent::Tooltip {
        text: String::new(),
        bounds: None,
    }));
    view.tap_heat(HEAT_ROW_LINE, 2, Some(&model));
    assert!(view.take_events().contains(&ViewEvent::Tooltip {
        text: "10".into(),
        bounds: Some(hot),
    }));
    view.hover_heat(HEAT_ROW_LINE, 2, false, Some(&model));
    assert!(view.take_events().is_empty()); // tapped stays
    view.tap_heat(HEAT_ROW_LINE, 2, Some(&model));
    assert!(view.take_events().contains(&ViewEvent::Tooltip {
        text: String::new(),
        bounds: None,
    }));

    let cell_style = heat_cell_style(4, true, 25.0, view.look());
    assert_eq!(cell_style.border, Some(view.look().fg));

    // Month: November 2026 has 6 weeks from Monday.
    assert!(snap.find_aria(AriaRole::Table, "Listopad").is_some());
    assert_eq!(snap.month_week_counts[&MONTH_LINE], 6);
    assert!(
        snap.find_aria(AriaRole::Button, "2026-11-03: done")
            .is_some()
    );
    assert!(
        snap.find_aria(AriaRole::Cell, "2026-11-04: missed")
            .is_some()
    );
    assert_eq!(
        snap.day_inks[&(MONTH_LINE, "2026-11-03".into())].0,
        day_ink(view.look(), DayState::Done, false)
    );
    assert_eq!(snap.day_inks[&(MONTH_LINE, "2026-11-30".into())].1, 2.0); // today ring

    // Tapping day runs action; right-clicking asks menu.
    view.click_day(MONTH_LINE, "2026-11-03", &mut model);
    assert_eq!(said(&model), "said: day3=nil");
    let _ = view.take_events();
    view.context_menu_day(MONTH_LINE, "2026-11-03", Point::new(40.0, 50.0), &model);
    assert_eq!(
        view.take_events(),
        vec![ViewEvent::Menu {
            row: MONTH_LINE,
            control: -1,
            date: "2026-11-03".into(),
            at: Point::new(40.0, 50.0),
        }]
    );
    assert_eq!(
        model.menu_labels(MONTH_LINE, -1, "2026-11-03"),
        vec!["Dziennik"]
    );
}

#[test]
fn pictures_in_their_boxes() {
    let (mut model, mut view) = setup();
    let shown = model
        .pictures_shown_at(PICTURES_LINE)
        .expect("pictures shown");
    assert_eq!(shown[0].state, "ready");

    let snap = view.snapshot(Some(&model), None);
    let kot = snap.find_aria(AriaRole::Image, "Kot").expect("kot");
    assert!(kot.description.is_empty());

    let (w, _h) = snap.picture_widths[&PICTURES_LINE];
    let lw = line_width(720.0, view.look(), false);
    assert!(w < lw / 2.0);
    assert!(w > lw / 2.0 - 20.0);

    let dog = snap.find_aria(AriaRole::Image, "pies.png").expect("dog");
    assert_eq!(dog.description, "Picture from example.org");
    assert!(
        snap.find_aria(AriaRole::Button, "Show the pictures")
            .is_some()
    );

    view.click_small_button(
        PICTURES_LINE,
        0,
        SmallAction::Pictures,
        ClickOrigin::Pointer(Point::new(10.0, 10.0)),
        &mut model,
    );
    assert_eq!(model.loaded_web_urls(), &["https://example.org/pies.png"]);
    settle(&mut view, &mut model, 720.0);
    assert!(
        view.take_events()
            .contains(&ViewEvent::SpinnerTickInterval(Some(33)))
    );

    let snap_after = view.snapshot(Some(&model), None);
    assert!(
        snap_after
            .find_aria(AriaRole::Button, "Show the pictures")
            .is_none()
    );
    let loading = snap_after
        .find_aria(AriaRole::Image, "pies.png")
        .expect("loading dog");
    assert_eq!(loading.description, "Loading");
}

#[test]
fn a_pages_own_parts() {
    let (mut model, mut view) = setup();
    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::Heading, "Siłownia").is_some());
    assert!(!snap.timer_visible[&TIMER_LINE].0);

    view.tap(HEADER_LINE, 0, 0.0, &mut model);
    assert!(model.timer().remaining > 0);
    let snap_running = view.snapshot(Some(&model), None);
    assert!(snap_running.timer_visible[&TIMER_LINE].0);
    assert!(
        snap_running
            .find_aria(AriaRole::Text, "Przerwa: 1:00 left")
            .is_some()
    );

    view.click_small_button(
        TIMER_LINE,
        0,
        SmallAction::StopTimer,
        ClickOrigin::Pointer(Point::new(10.0, 10.0)),
        &mut model,
    );
    assert_eq!(model.timer().remaining, 0);

    // On touch screens, header button becomes icon-only (square).
    let mut touch_look = view.look().clone();
    touch_look.touch = true;
    touch_look.control_height = 44.0;
    view.set_look(touch_look);
    settle(&mut view, &mut model, 300.0);
    let snap_touch = view.snapshot(Some(&model), None);
    let (shown, icon, icon_only) = &snap_touch.header_buttons[&HEADER_LINE];
    assert!(shown.is_empty());
    assert_eq!(icon, "play");
    assert!(*icon_only);

    // Tabs: selected tab and activating another tab.
    assert!(snap_touch.find_aria(AriaRole::TabList, "Widoki").is_some());
    assert!(snap_touch.find_aria(AriaRole::Tab, "Lista").is_some());
    assert!(
        snap_touch
            .find_aria(AriaRole::Tab, "Ten")
            .expect("Ten tab")
            .selected
    );
    view.click_tab(TABS_LINE, 1, &mut model);
    let reqs = model.take_requests();
    assert_eq!(reqs.len(), 1);
    match &reqs[0] {
        ModelRequest::View { view: v, .. } => assert_eq!(v, "lista"),
        other => panic!("expected View request, got {other:?}"),
    }
}

#[test]
fn a_periods_pager() {
    let (mut model, mut view) = setup();
    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::Heading, "listopad 2026").is_some());
    assert!(
        snap.find_aria(AriaRole::Button, "Poprzedni miesiąc")
            .is_some()
    );

    view.click_small_button(
        PAGER_LINE,
        0,
        SmallAction::Turn,
        ClickOrigin::Pointer(Point::new(10.0, 10.0)),
        &mut model,
    );
    assert_eq!(model.requests().len(), 1);
    assert_eq!(
        model.requests().last(),
        Some(&ModelRequest::View {
            view: "v".into(),
            params: VariantMap::from([("month".into(), vtext("2026-10"))]),
        })
    );

    view.click_small_button(
        PAGER_LINE,
        2,
        SmallAction::Turn,
        ClickOrigin::Pointer(Point::new(10.0, 10.0)),
        &mut model,
    );
    assert_eq!(
        model.requests().last(),
        Some(&ModelRequest::View {
            view: "v".into(),
            params: VariantMap::new(),
        })
    );

    // Keyboard pager shortcuts: left and pagedown.
    assert!(view.key_down(&Keystroke::plain("left"), Some(&mut model)));
    assert_eq!(
        model.requests().last(),
        Some(&ModelRequest::View {
            view: "v".into(),
            params: VariantMap::from([("month".into(), vtext("2026-10"))]),
        })
    );
    assert!(view.key_down(&Keystroke::plain("pagedown"), Some(&mut model)));
    assert_eq!(
        model.requests().last(),
        Some(&ModelRequest::View {
            view: "v".into(),
            params: VariantMap::from([("month".into(), vtext("2026-12"))]),
        })
    );
    assert_eq!(model.requests().len(), 4);

    // Shift+Tab lands on reset (control 2), then Shift+Tab on next (control 1), Enter turns page.
    assert!(view.key_down(&Keystroke::parse("shift-tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(PAGER_LINE, 2)));
    assert!(view.key_down(&Keystroke::parse("shift-tab"), Some(&mut model)));
    assert_eq!(view.focused(), Some(FocusTarget::new(PAGER_LINE, 1)));
    assert!(view.key_down(&Keystroke::plain("enter"), Some(&mut model)));
    assert_eq!(
        model.requests().last(),
        Some(&ModelRequest::View {
            view: "v".into(),
            params: VariantMap::from([("month".into(), vtext("2026-12"))]),
        })
    );
}

#[test]
fn embedded_as_tall_as_its_lines() {
    let (mut model, mut view) = setup();
    let mut look = view.look().clone();
    look.embedded = true;
    look.inset = 0.0;
    view.set_look(look);
    settle(&mut view, &mut model, 720.0);
    let _ = view.take_events();

    assert_eq!(line_width(720.0, view.look(), false), 720.0);
    view.tell_height(1240.0);
    assert_eq!(
        view.take_events(),
        vec![ViewEvent::ContentHeightChanged(1240.0)]
    );
    // Changes below 0.5 px are ignored.
    view.tell_height(1240.2);
    assert!(view.take_events().is_empty());

    let snap = view.snapshot(Some(&model), None);
    assert!(snap.find_aria(AriaRole::List, "Widok").is_some());
    assert!(view.key_down(&Keystroke::plain("g"), Some(&mut model)));
    assert_eq!(said(&model), "said: good");
}

#[test]
fn menus_are_asked_of_the_host() {
    let (mut model, mut view) = setup();
    let _ = view.take_events();

    view.ask_menu(MENU_LINE, -1, "", Point::new(680.0, 200.0), &model);
    assert_eq!(
        view.take_events(),
        vec![ViewEvent::Menu {
            row: MENU_LINE,
            control: -1,
            date: String::new(),
            at: Point::new(680.0, 200.0),
        }]
    );
    assert_eq!(model.menu_labels(MENU_LINE, -1, ""), vec!["Strona"]);

    view.ask_menu(ROW_LINE, 0, "", Point::new(28.0, 130.0), &model);
    assert_eq!(
        view.take_events(),
        vec![ViewEvent::Menu {
            row: ROW_LINE,
            control: 0,
            date: String::new(),
            at: Point::new(28.0, 130.0),
        }]
    );
    assert_eq!(said(&model), "said: ");

    model.activate_menu_item(ROW_LINE, 0, "", 0);
    assert_eq!(said(&model), "said: menu");
}
