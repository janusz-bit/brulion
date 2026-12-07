//! All 4 test functions and `_data` rows ported from `tests/app/shell/tst_viewtraits.cpp`
//! (ViewTraits + folderChoices).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_navigation::{
    ComponentId, FolderChoice, FolderChoiceTexts, Route, Value, ViewObject, ViewProperty,
    ViewTraits, ViewTraitsEvent, folder_choices, route_string,
};

#[derive(Default)]
struct FakeView {
    props: HashMap<String, ViewProperty>,
    state: Option<Route>,
    supports_restore: bool,
    restored: Option<Route>,
    ended: usize,
    stepped: usize,
    focused: usize,
    clear_step_back_on_step: bool,
}

impl FakeView {
    fn set(&mut self, name: &str, value: ViewProperty) {
        self.props.insert(name.to_owned(), value);
    }
}

impl ViewObject for FakeView {
    fn read_property(&self, name: &str) -> ViewProperty {
        self.props.get(name).cloned().unwrap_or(ViewProperty::None)
    }

    fn view_state(&self) -> Option<Route> {
        self.state.clone()
    }

    fn restore_view_state(&mut self, state: &Route) -> bool {
        if !self.supports_restore {
            return false;
        }
        self.restored = Some(state.clone());
        true
    }

    fn end_editing(&mut self) {
        self.ended += 1;
    }

    fn step_back(&mut self) {
        self.stepped += 1;
        if self.clear_step_back_on_step {
            self.set("canStepBack", ViewProperty::Bool(false));
        }
    }

    fn take_focus(&mut self) {
        self.focused += 1;
    }
}

fn route_from(pairs: &[(&str, Value)]) -> Route {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn folder_labels(rows: &[FolderChoice]) -> Vec<String> {
    rows.iter()
        .map(|r| {
            if r.create {
                format!("+{}", r.folder)
            } else {
                r.folder.clone()
            }
        })
        .collect()
}

#[test]
fn full_view() {
    let view = Rc::new(RefCell::new(FakeView {
        supports_restore: true,
        clear_step_back_on_step: true,
        state: Some(route_from(&[
            ("contentY", Value::Int(120)),
            ("row", Value::Int(3)),
        ])),
        ..FakeView::default()
    }));
    {
        let mut v = view.borrow_mut();
        v.set(
            "title",
            ViewProperty::String("Zażółć gęślą jaźń".to_owned()),
        );
        v.set("sidePanel", ViewProperty::Component(ComponentId(1)));
        v.set("topBar", ViewProperty::None);
        v.set("editing", ViewProperty::Bool(false));
        v.set("toolbarDocked", ViewProperty::Bool(true));
        v.set("replacesBottomNav", ViewProperty::Bool(true));
        v.set("noteMode", ViewProperty::String("outline".to_owned()));
        v.set("pictureRoute", ViewProperty::Bool(false));
        v.set("pictureAsText", ViewProperty::Bool(true));
        v.set("pdfRoute", ViewProperty::Bool(false));
        v.set("fileRoute", ViewProperty::Bool(false));
        v.set("sourceMode", ViewProperty::Bool(false));
        v.set("edgeSwipe", ViewProperty::Bool(true));
        v.set("canStepBack", ViewProperty::Bool(true));
        v.set("statusText", ViewProperty::String("123 słowa".to_owned()));
        v.set(
            "statusPosition",
            ViewProperty::String("Blok 3 z 12".to_owned()),
        );
    }

    let mut traits = ViewTraits::new();
    let weak: std::rc::Weak<RefCell<dyn ViewObject>> = Rc::downgrade(&view) as _;
    traits.set_view(Some(weak));

    assert_eq!(traits.title(), "Zażółć gęślą jaźń");
    assert_eq!(traits.side_panel(), Some(ComponentId(1)));
    assert_eq!(traits.top_bar(), None);
    assert_eq!(traits.note_mode(), "outline");
    assert!(!traits.editing());
    assert!(traits.toolbar_docked());
    assert!(traits.replaces_bottom_nav());
    assert!(traits.picture_as_text());
    assert!(traits.edge_swipe());
    assert_eq!(traits.status_text(), "123 słowa");
    assert_eq!(traits.status_position(), "Blok 3 z 12");
    assert_eq!(
        traits
            .take_events()
            .into_iter()
            .filter(|&e| e == ViewTraitsEvent::TraitsChanged)
            .count(),
        1
    );

    view.borrow_mut().set("editing", ViewProperty::Bool(true));
    traits.refresh();
    assert!(traits.editing());
    assert_eq!(traits.take_events(), vec![ViewTraitsEvent::TraitsChanged]);

    view.borrow_mut()
        .set("topBar", ViewProperty::Component(ComponentId(2)));
    traits.refresh();
    assert_eq!(traits.top_bar(), Some(ComponentId(2)));
    assert_eq!(traits.take_events(), vec![ViewTraitsEvent::TraitsChanged]);

    view.borrow_mut().set("topBar", ViewProperty::None);
    traits.refresh();
    assert_eq!(traits.top_bar(), None);
    traits.take_events();

    view.borrow_mut()
        .set("title", ViewProperty::String("Łódź".to_owned()));
    view.borrow_mut()
        .set("noteMode", ViewProperty::String("document".to_owned()));
    view.borrow_mut().set(
        "statusText",
        ViewProperty::String("Zaznaczenie: 2 słowa".to_owned()),
    );
    traits.refresh();
    assert_eq!(traits.title(), "Łódź");
    assert_eq!(traits.note_mode(), "document");
    assert_eq!(traits.status_text(), "Zaznaczenie: 2 słowa");
    traits.take_events();

    // Same value again: no TraitsChanged.
    view.borrow_mut().set("editing", ViewProperty::Bool(true));
    traits.refresh();
    assert!(traits.take_events().is_empty());

    let state = traits.view_state();
    assert_eq!(state.get("contentY"), Some(&Value::Int(120)));
    assert_eq!(state.get("row"), Some(&Value::Int(3)));

    traits.restore_view_state(route_from(&[("contentY", Value::Int(40))]));
    assert_eq!(
        view.borrow()
            .restored
            .as_ref()
            .and_then(|m| m.get("contentY")),
        Some(&Value::Int(40))
    );

    // Handed over once: nothing pending for the next call.
    view.borrow_mut().restored = None;
    traits.apply_pending_state();
    assert!(view.borrow().restored.is_none());

    // Empty state: nothing handed over.
    traits.restore_view_state(Route::new());
    assert!(view.borrow().restored.is_none());

    traits.end_editing();
    assert_eq!(view.borrow().ended, 1);

    // step_back() runs and refreshes can_step_back().
    assert!(traits.can_step_back());
    traits.step_back();
    assert_eq!(view.borrow().stepped, 1);
    assert!(!traits.can_step_back());

    traits.take_focus();
    assert_eq!(view.borrow().focused, 1);
}

#[test]
fn untyped_view() {
    let view = Rc::new(RefCell::new(FakeView {
        supports_restore: true,
        state: Some(route_from(&[("page", Value::from("Gęś.md"))])),
        ..FakeView::default()
    }));
    {
        let mut v = view.borrow_mut();
        v.set("title", ViewProperty::Other); // int 7
        v.set("editing", ViewProperty::String("true".to_owned())); // string "true" != bool true
        v.set("noteMode", ViewProperty::Other);
        v.set("statusText", ViewProperty::Other);
    }

    let mut traits = ViewTraits::new();
    let weak: std::rc::Weak<RefCell<dyn ViewObject>> = Rc::downgrade(&view) as _;
    traits.set_view(Some(weak));

    assert_eq!(traits.title(), "");
    assert!(!traits.editing());
    assert_eq!(traits.note_mode(), "");
    assert_eq!(traits.status_text(), "");
    assert_eq!(traits.side_panel(), None);
    assert_eq!(traits.top_bar(), None);
    assert_eq!(route_string(&traits.view_state(), "page"), "Gęś.md");

    traits.restore_view_state(route_from(&[("row", Value::Int(2))]));
    assert_eq!(
        view.borrow().restored.as_ref().and_then(|m| m.get("row")),
        Some(&Value::Int(2))
    );
    traits.end_editing();
}

#[test]
fn pending_and_gone() {
    let mut traits = ViewTraits::new();
    assert!(traits.view_state().is_empty());
    traits.restore_view_state(route_from(&[("row", Value::Int(5))])); // kept for the view to come
    traits.end_editing();
    traits.step_back();
    assert!(!traits.can_step_back());

    let bare = Rc::new(RefCell::new(FakeView::default()));
    let bare_weak: std::rc::Weak<RefCell<dyn ViewObject>> = Rc::downgrade(&bare) as _;
    traits.set_view(Some(bare_weak));
    assert_eq!(traits.title(), "");
    assert!(!traits.toolbar_docked());
    assert!(!traits.can_step_back());
    traits.step_back();

    // Bare view takes no state: dropped.
    traits.restore_view_state(route_from(&[("row", Value::Int(6))]));

    let view = Rc::new(RefCell::new(FakeView {
        supports_restore: true,
        ..FakeView::default()
    }));
    view.borrow_mut()
        .set("title", ViewProperty::String("Dziennik".to_owned()));
    let view_weak: std::rc::Weak<RefCell<dyn ViewObject>> = Rc::downgrade(&view) as _;
    traits.set_view(Some(view_weak));
    traits.apply_pending_state();
    assert!(view.borrow().restored.is_none());

    traits.restore_view_state(route_from(&[("row", Value::Int(8))]));
    assert_eq!(
        view.borrow().restored.as_ref().and_then(|m| m.get("row")),
        Some(&Value::Int(8))
    );

    traits.take_events();
    drop(view);
    traits.on_view_destroyed();
    let events = traits.take_events();
    assert!(events.contains(&ViewTraitsEvent::ViewChanged));
    assert!(!traits.has_view());
    assert_eq!(traits.title(), "");
}

#[test]
fn folder_choices_rows() {
    let all: Vec<String> = ["Archiwum", "Projekty", "Projekty/Łódź", "Projekty/Zażółć"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let texts = FolderChoiceTexts {
        root_name: "Notebook root".to_owned(),
        new_folder: "New folder “%1”".to_owned(),
        create_subtitle: "Create it".to_owned(),
    };

    type FolderRow<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        bool,
        &'a [&'a str],
        &'a [&'a str],
    );
    let rows: &[FolderRow<'_>] = &[
        (
            "all",
            "",
            "",
            "Projekty",
            true,
            &[
                "",
                "Archiwum",
                "Projekty",
                "Projekty/Łódź",
                "Projekty/Zażółć",
            ],
            &["Projekty"],
        ),
        (
            "pick: nothing disabled",
            "",
            "",
            "Projekty",
            false,
            &[
                "",
                "Archiwum",
                "Projekty",
                "Projekty/Łódź",
                "Projekty/Zażółć",
            ],
            &[],
        ),
        (
            "a folder moved: not into itself",
            "",
            "Projekty",
            "",
            true,
            &["", "Archiwum"],
            &[""],
        ),
        (
            "lodz",
            "lodz",
            "",
            "",
            true,
            &["Projekty/Łódź", "+lodz"],
            &[],
        ),
        ("root", "notebook", "", "", true, &["", "+notebook"], &[""]),
        (
            "existing, other case",
            " ARCHIWUM ",
            "",
            "",
            true,
            &["Archiwum"],
            &[],
        ),
        (
            "new nested",
            "/Nowy/Dział/",
            "",
            "",
            false,
            &["+Nowy/Dział"],
            &[],
        ),
    ];

    for &(name, query, own, current, moving, expected_rows, expected_disabled) in rows {
        let out = folder_choices(&all, query, own, current, moving, &texts);
        let want_rows: Vec<String> = expected_rows.iter().map(|&s| s.to_owned()).collect();
        assert_eq!(folder_labels(&out), want_rows, "row: {name}");

        let off: Vec<String> = out
            .iter()
            .filter(|r| r.disabled)
            .map(|r| r.folder.clone())
            .collect();
        let want_off: Vec<String> = expected_disabled.iter().map(|&s| s.to_owned()).collect();
        assert_eq!(off, want_off, "row: {name}");

        for r in &out {
            if r.create {
                assert_eq!(r.title, format!("New folder “{}”", r.folder), "row: {name}");
                assert_eq!(r.icon, "folder-plus", "row: {name}");
            } else if r.folder == "Projekty/Łódź" {
                assert_eq!(r.title, "Łódź", "row: {name}");
                assert_eq!(r.subtitle, "Projekty", "row: {name}");
            }
        }
    }
}
