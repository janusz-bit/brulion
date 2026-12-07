//! Port of `tests/app/shell/tst_habits.cpp`: the built-in `nawyki` extension through
//! `WorkspaceExtensions` + `ExtensionViewModel` (cards in notebook order, month navigation,
//! ticking today/past/skipped/undo/in-place external updates, add-habit form with validation,
//! and switching off).

use brulion_app_extensions::testing::TestWorkspace;
use brulion_app_extensions::{ExtensionViewModel, ExtensionsEvent, ModelEvent, ViewModelEvent};
use brulion_extensions::{Variant, VariantExt};
use brulion_vault::ChangeSource;

const TODAY: &str = "journals/2026-11-04.md";

fn open_habits() -> TestWorkspace {
    let mut ws = TestWorkspace::new(2026, 11, 4, 10, 30);
    let files = [
        (
            "Nawyki.md",
            "- Medytacja\n  habit:: codziennie\n- Bieganie\n  habit:: pn, śr, pt\n- Czytanie\n  habit:: 3 razy w tygodniu\n- Coś\n  habit:: kiedy mi się zachce\n",
        ),
        ("Zzz/Inne.md", "- medytacja\n  habit:: co 2 dni\n"),
        (
            "journals/2026-11-02.md",
            "- [x] Medytacja #nawyk\n- [x] Bieganie #nawyk\n- [x] Czytanie #nawyk\n",
        ),
        (
            "journals/2026-11-03.md",
            "- [x] Medytacja #nawyk\n- [x] Czytanie #nawyk\n",
        ),
        (
            TODAY,
            "- [ ] Medytacja #nawyk\n- [-] Bieganie #nawyk\n- notatka\n",
        ),
    ];
    for (path, content) in files {
        ws.write_note(path, content, ChangeSource::External);
    }
    ws.extensions.set_language("pl");
    ws.extensions.set_enabled(vec!["nawyki".into()]);
    ws.flush();
    ws.extensions.take_events();
    ws
}

fn draw(ws: &mut TestWorkspace, model: &mut ExtensionViewModel, month: &str) {
    model.set_extension("nawyki");
    model.set_view("month");
    model.set_param_key("month");
    model.set_param_value(month);
    model.refresh(&mut ws.extensions);
    assert!(
        model.error().is_empty(),
        "unexpected view error: {}",
        model.error()
    );
}

fn row_of_habit(model: &ExtensionViewModel, name: &str) -> Option<usize> {
    for i in 0..model.row_count() {
        let Some(c) = model.controls(i) else { continue };
        if c.row_count() > 1 && c.role_by_name(0, "controlLabel").to_qstring() == name {
            return Some(i);
        }
    }
    None
}

fn day_state(model: &ExtensionViewModel, row: usize, date: &str) -> String {
    for d in model.role_by_name(row, "lineDays").to_list() {
        let m = d.to_map();
        if m.get("date").map(Variant::to_qstring).as_deref() == Some(date) {
            return m.get("state").map(Variant::to_qstring).unwrap_or_default();
        }
    }
    String::new()
}

fn texts_of_type(model: &ExtensionViewModel, kind: &str) -> Vec<String> {
    (0..model.row_count())
        .filter(|&i| model.role_by_name(i, "lineType").to_qstring() == kind)
        .map(|i| model.role_by_name(i, "lineText").to_qstring())
        .collect()
}

fn drain_toasts(ws: &mut TestWorkspace) -> (Vec<String>, Vec<i64>) {
    let mut msgs = Vec::new();
    let mut buttons = Vec::new();
    for e in ws.extensions.take_events() {
        match e {
            ExtensionsEvent::Message { text, tone } => msgs.push(format!("{tone}: {text}")),
            ExtensionsEvent::MessageWithButton {
                text,
                tone,
                label,
                id,
            } => {
                msgs.push(format!("{tone}: {text} [{label}]"));
                buttons.push(id);
            }
            _ => {}
        }
    }
    (msgs, buttons)
}

#[test]
fn cards_in_the_notebooks_order() {
    let mut ws = open_habits();
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "");

    assert_eq!(model.role_by_name(0, "lineType").to_qstring(), "text");
    assert!(model.role_by_name(0, "lineMuted").to_bool());
    let summary = model.role_by_name(0, "lineText").to_qstring();
    assert!(
        summary.contains('0') && summary.contains('2'),
        "summary: {summary}"
    );

    let med = row_of_habit(&model, "Medytacja").expect("Medytacja row");
    let run = row_of_habit(&model, "Bieganie").expect("Bieganie row");
    let read = row_of_habit(&model, "Czytanie").expect("Czytanie row");
    assert!(med > 0 && run > med && read > run);

    for row in [med, run, read] {
        assert_eq!(model.role_by_name(row, "lineCard").to_qstring(), "first");
        assert_eq!(model.role_by_name(row + 1, "lineType").to_qstring(), "text");
        assert_eq!(
            model.role_by_name(row + 1, "lineIcon").to_qstring(),
            "flame"
        );
        assert_eq!(
            model.role_by_name(row + 2, "lineType").to_qstring(),
            "month"
        );
        assert_eq!(model.role_by_name(row + 2, "lineCard").to_qstring(), "last");
        assert_eq!(
            model.role_by_name(row + 2, "lineMonth").to_qstring(),
            "2026-11"
        );
    }

    let controls = model.controls(med).expect("Medytacja controls");
    let kinds: Vec<String> = (0..controls.row_count())
        .map(|i| controls.role_by_name(i, "controlType").to_qstring())
        .collect();
    assert_eq!(kinds, vec!["check", "text", "text", "menu"]);
    assert_eq!(
        controls.role_by_name(0, "controlState").to_qstring(),
        "open"
    );
    assert!(controls.role_by_name(0, "controlHasMenu").to_bool());
    assert_eq!(
        controls.role_by_name(1, "controlText").to_qstring(),
        "Medytacja"
    );
    assert_eq!(
        controls.role_by_name(2, "controlText").to_qstring(),
        "codziennie"
    );
    assert_eq!(model.menu_labels(med, Some(3), "").len(), 5);
    assert_eq!(model.menu_labels(med, Some(0), "").len(), 5);

    let run_controls = model.controls(run).expect("Bieganie controls");
    assert_eq!(
        run_controls.role_by_name(0, "controlState").to_qstring(),
        "skipped"
    );

    let streak = model.role_by_name(med + 1, "lineText").to_qstring();
    assert!(
        streak.contains('2') && streak.contains("100%"),
        "streak: {streak}"
    );
    let read_streak = model.role_by_name(read + 1, "lineText").to_qstring();
    assert!(
        read_streak.contains("2 z 3") || read_streak.contains("2 of 3"),
        "read streak: {read_streak}"
    );

    let grid = med + 2;
    let days = model.role_by_name(grid, "lineDays").to_list();
    assert_eq!(days.len(), 30);
    assert_eq!(day_state(&model, grid, "2026-11-02"), "done");
    assert_eq!(day_state(&model, grid, "2026-11-04"), "due");
    assert_eq!(day_state(&model, grid, "2026-11-05"), "future");
    assert_eq!(day_state(&model, grid, "2026-11-01"), "outside");
    let future = days[4].to_map();
    assert!(!future.get("tappable").is_some_and(VariantExt::to_bool));
    let today_cell = days[3].to_map();
    assert!(today_cell.get("tappable").is_some_and(VariantExt::to_bool));
    assert!(today_cell.get("menu").is_some_and(VariantExt::to_bool));

    assert_eq!(texts_of_type(&model, "link").len(), 2);
    model.take_events();
    for i in 0..model.row_count() {
        if model.role_by_name(i, "lineType").to_qstring() == "link" {
            model.activate(&mut ws.extensions, i);
        }
    }
    let pages: Vec<(String, Option<usize>)> = model
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ViewModelEvent::OpenPage { page, line } => Some((page, line)),
            _ => None,
        })
        .collect();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0], ("Nawyki.md".to_string(), Some(6)));
    assert_eq!(pages[1], ("Zzz/Inne.md".to_string(), Some(0)));

    let dangers: Vec<String> = (0..model.row_count())
        .filter(|&i| model.role_by_name(i, "lineTone").to_qstring() == "danger")
        .map(|i| model.role_by_name(i, "lineText").to_qstring())
        .collect();
    assert_eq!(dangers.len(), 2);

    let icons = model.menu_icons(med, Some(3), "");
    for (i, icon) in icons.iter().enumerate() {
        if icon == "book-open" {
            model.activate_menu_item(&mut ws.extensions, med, Some(3), "", i);
        }
    }
    let journals: Vec<String> = model
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ViewModelEvent::OpenJournal(d) => Some(d),
            _ => None,
        })
        .collect();
    assert_eq!(journals, vec!["2026-11-04"]);
}

#[test]
fn another_month() {
    let mut ws = open_habits();
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "2026-10");
    let med = row_of_habit(&model, "Medytacja").expect("Medytacja");
    assert_eq!(
        model.role_by_name(med + 2, "lineMonth").to_qstring(),
        "2026-10"
    );
    assert_eq!(model.role_by_name(med + 2, "lineDays").to_list().len(), 31);
    assert_eq!(day_state(&model, med + 2, "2026-10-31"), "outside");

    model.set_param_value("2027-01");
    model.refresh(&mut ws.extensions);
    let med2 = row_of_habit(&model, "Medytacja").expect("Medytacja");
    assert_eq!(model.role_by_name(med2 + 2, "lineDays").to_list().len(), 31);
    assert_eq!(day_state(&model, med2 + 2, "2027-01-01"), "future");

    model.set_param_value("bzdura");
    model.refresh(&mut ws.extensions);
    let med3 = row_of_habit(&model, "Medytacja").expect("Medytacja");
    assert_eq!(
        model.role_by_name(med3 + 2, "lineMonth").to_qstring(),
        "2026-11"
    );
}

#[test]
fn ticked_through_the_view() {
    let mut ws = open_habits();
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "");
    model.take_events();

    let med = row_of_habit(&model, "Medytacja").expect("Medytacja");
    model.activate_control(&mut ws.extensions, med, 0, 0.0);
    assert!(
        ws.read_note(TODAY)
            .starts_with("- [x] Medytacja #nawyk ✅ 2026-11-04\n"),
        "today was: {}",
        ws.read_note(TODAY)
    );
    assert_eq!(
        model
            .controls(med)
            .unwrap()
            .role_by_name(0, "controlState")
            .to_qstring(),
        "done"
    );
    assert_eq!(day_state(&model, med + 2, "2026-11-04"), "done");

    let (msgs, buttons) = drain_toasts(&mut ws);
    assert_eq!(msgs.len(), 1);
    assert!(
        msgs[0].starts_with("success: ") && msgs[0].ends_with("[Cofnij]"),
        "msg: {}",
        msgs[0]
    );

    ws.extensions.press_button(*buttons.last().unwrap());
    model.refresh(&mut ws.extensions);
    assert_eq!(
        model
            .controls(med)
            .unwrap()
            .role_by_name(0, "controlState")
            .to_qstring(),
        "open"
    );
    assert!(ws.read_note(TODAY).starts_with("- [ ] Medytacja #nawyk\n"));

    model.activate_control(&mut ws.extensions, med, 0, 0.0);
    model.activate_control(&mut ws.extensions, med, 0, 0.0);
    assert!(ws.read_note(TODAY).starts_with("- [ ] Medytacja #nawyk\n"));
    assert_eq!(
        model
            .controls(med)
            .unwrap()
            .role_by_name(0, "controlState")
            .to_qstring(),
        "open"
    );

    model.activate_day(&mut ws.extensions, med + 2, "2026-11-01");
    assert!(
        ws.read_note("journals/2026-11-01.md")
            .contains("- [x] Medytacja #nawyk")
    );
    assert_eq!(day_state(&model, med + 2, "2026-11-01"), "done");

    assert_eq!(model.menu_labels(med + 2, None, "2026-11-03").len(), 5);
    model.activate_menu_item(&mut ws.extensions, med + 2, None, "2026-11-03", 1);
    assert!(
        ws.read_note("journals/2026-11-03.md")
            .starts_with("- [-] Medytacja #nawyk ❌ 2026-11-04\n")
    );
    assert_eq!(day_state(&model, med + 2, "2026-11-03"), "skipped");

    let before = ws.read_note("journals/2026-11-05.md");
    model.activate_day(&mut ws.extensions, med + 2, "2026-11-05");
    assert_eq!(ws.read_note("journals/2026-11-05.md"), before);

    // External journal edit redraws in place with zero resets.
    model.take_events();
    ws.write_note(
        TODAY,
        "- [x] Medytacja #nawyk\n- [-] Bieganie #nawyk\n- notatka\n",
        ChangeSource::External,
    );
    model.refresh(&mut ws.extensions);
    assert_eq!(
        model
            .controls(med)
            .unwrap()
            .role_by_name(0, "controlState")
            .to_qstring(),
        "done"
    );
    let resets = model
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ViewModelEvent::Model(ModelEvent::Reset)))
        .count();
    assert_eq!(resets, 0);

    // Page habit links to its page.
    ws.write_note(
        "Joga.md",
        "habit:: codziennie\n\nRozciąganie.\n",
        ChangeSource::External,
    );
    model.refresh(&mut ws.extensions);
    let yoga = row_of_habit(&model, "Joga").expect("Joga row");
    model.activate_control(&mut ws.extensions, yoga, 0, 0.0);
    assert!(
        ws.read_note(TODAY)
            .contains("- [x] [[Joga]] #nawyk ✅ 2026-11-04\n")
    );
}

#[test]
fn add_habit_form() {
    let mut ws = open_habits();
    ws.extensions.run_command("nawyki", "add");
    assert_eq!(ws.extensions.question_kind(), "form");
    assert_eq!(ws.extensions.form().row_count(), 2);
    assert_eq!(ws.extensions.form().get(0).unwrap().kind, "text");
    assert_eq!(ws.extensions.form().get(1).unwrap().kind, "text");
    assert!(!ws.extensions.form().get(1).unwrap().placeholder.is_empty());
    assert_eq!(ws.extensions.form().first_text_field(), Some(0));

    ws.extensions.form_mut().set_text(0, "Rozciąganie");
    ws.extensions.form_mut().set_text(1, "co drugi wtorek");
    let serial = ws.extensions.question_serial();
    ws.extensions.answer_form();
    assert_eq!(ws.extensions.question_kind(), "form");
    assert!(ws.extensions.question_serial() > serial);
    assert!(ws.extensions.question_title().contains('\n'));
    assert_eq!(ws.extensions.form().get(0).unwrap().text, "Rozciąganie");
    assert_eq!(ws.extensions.form().get(1).unwrap().text, "co drugi wtorek");

    ws.extensions.form_mut().set_text(0, "MEDYTACJA");
    ws.extensions.form_mut().set_text(1, "");
    let serial = ws.extensions.question_serial();
    ws.extensions.answer_form();
    assert!(ws.extensions.question_serial() > serial);

    ws.extensions.take_events();
    ws.extensions.form_mut().set_text(0, "Rozciąganie");
    ws.extensions.answer_form();
    assert!(ws.extensions.question_kind().is_empty());
    assert!(
        ws.read_note("Nawyki.md")
            .ends_with("- Rozciąganie\n  habit:: codziennie\n")
    );

    let (msgs, buttons) = drain_toasts(&mut ws);
    assert_eq!(msgs.len(), 1);
    assert!(msgs[0].starts_with("success: ") && msgs[0].contains("Nawyki"));

    ws.extensions.press_button(*buttons.last().unwrap());
    let requested: Vec<String> = ws
        .extensions
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ExtensionsEvent::PageRequested(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(requested, vec!["Nawyki"]);

    let page = ws.read_note("Nawyki.md");
    ws.extensions.run_command("nawyki", "add");
    ws.extensions.cancel_question();
    assert_eq!(ws.read_note("Nawyki.md"), page);
}

#[test]
fn switched_off() {
    let mut ws = open_habits();
    let mut model = ExtensionViewModel::new();
    draw(&mut ws, &mut model, "");
    assert!(model.row_count() > 0);
    assert!(ws.extensions.habits_enabled());

    ws.extensions.set_enabled(Vec::new());
    assert!(!ws.extensions.habits_enabled());
    model.refresh(&mut ws.extensions);
    assert_eq!(model.row_count(), 0);
    assert!(model.error().is_empty());
}
