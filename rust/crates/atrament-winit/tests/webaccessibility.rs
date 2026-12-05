//! tst_atrament_web's accessibility cases (`ariaRoles`, `snapshotDescribesTheTree`,
//! `nodeIdsRoundTrip`), ported for the web host's `webaccessibility`: ARIA roles, the rows the
//! page's hidden DOM mirrors (and the C++'s snapshot text of them), a click from a screen reader
//! coming back, node ids as the DOM keeps them; plus the elements' attributes and places.

use std::path::Path;

use atrament_base::Size;
use atrament_text::FontCollection;
use atrament_ui::testplatform::TestPlatform;
use atrament_ui::textinput::{TextInput, TextInputOptions};
use atrament_ui::*;
use atrament_winit::webaccessibility::*;

#[test]
fn aria_roles() {
    assert_eq!(aria_role(Role::Button), "button");
    assert_eq!(aria_role(Role::CheckBox), "checkbox");
    assert_eq!(aria_role(Role::Switch), "switch");
    assert_eq!(aria_role(Role::Heading), "heading");
    assert_eq!(aria_role(Role::TextInput), "textbox");
    assert_eq!(aria_role(Role::TabList), "tablist");
    assert_eq!(aria_role(Role::Slider), "slider");
    assert_eq!(aria_role(Role::ColumnHeader), "columnheader");
    assert_eq!(aria_role(Role::Image), "img");
    assert_eq!(aria_role(Role::Window), "application");
    // Static text is the text itself; a node without a role of its own has none.
    assert_eq!(aria_role(Role::Text), "");
    assert_eq!(aria_role(Role::None), "");
}

struct Panel {
    field: Entity<TextInput>,
    done: bool,
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex_col()
            .p(10.0)
            .text_size(16.0)
            .child(
                div()
                    .role(Role::Heading)
                    .aria_level(2)
                    .child("Zakupy\tna jutro"),
            )
            .child(
                div()
                    .role(Role::ProgressBar)
                    .aria_label("Postęp\nsynchronizacji")
                    .aria_value("40\\100")
                    .range_value(40.5, 0.0, 100.0, 1.0)
                    .h(4.0),
            )
            .child(
                div()
                    .id("save")
                    .h(30.0)
                    .on_click(|_, _, _| {})
                    .child("Zapisz"),
            )
            .child(
                div()
                    .id("done")
                    .h(30.0)
                    .checked(self.done)
                    .on_click(cx.listener(|p: &mut Panel, _: &ClickEvent, _, cx| {
                        p.done = !p.done;
                        cx.notify();
                    }))
                    .child("Zrobione"),
            )
            .child(div().w(200.0).h(40.0).child(self.field.clone()))
    }
}

fn fonts() -> FontCollection {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut f = FontCollection::new();
    f.add_font_file(dir.join("ui/BrulionInter-Regular.ttf"));
    f
}

/// One snapshot line's fields (escapes undone), as the page's script splits them.
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\t' => out.push(String::new()),
            '\\' => {
                let e = chars.next().unwrap_or('\\');
                out.last_mut().unwrap().push(match e {
                    't' => '\t',
                    'n' => '\n',
                    e => e,
                });
            }
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

fn rows_of(snapshot: &str) -> Vec<Vec<String>> {
    snapshot.lines().map(fields).collect()
}

fn row_of<'a>(rows: &'a [Vec<String>], role: &str, name: &str) -> Option<&'a Vec<String>> {
    rows.iter()
        .find(|r| r.len() == 14 && r[2] == role && r[12] == name)
}

#[test]
fn snapshot_describes_the_tree() {
    let platform = TestPlatform::new();
    let mut app = App::new(platform.clone(), fonts());
    let panel = app.new_entity(|cx| Panel {
        field: cx.new_entity(|cx| {
            TextInput::new(
                cx,
                TextInputOptions {
                    placeholder: "Tytuł".into(),
                    label: "Tytuł".into(),
                    ..TextInputOptions::default()
                },
            )
        }),
        done: true,
    });
    let tw = platform.open_window(
        &mut app,
        Size {
            width: 300.0,
            height: 200.0,
        },
        1.0,
        panel.view(),
    );
    app.update_window(tw.id, |w, _| w.set_accessibility_enabled(true));
    tw.settle(&mut app);
    let snapshot = |app: &mut App| {
        app.update_window(tw.id, |w, _| dom_snapshot(w.accessibility_tree()))
            .unwrap()
    };
    let rows = rows_of(&snapshot(&mut app));
    let count = app
        .update_window(tw.id, |w, _| w.accessibility_tree().len())
        .unwrap();
    assert_eq!(rows.len(), count);
    // The root first, with no parent; every other node's parent is a row before it.
    assert_eq!(rows[0][1], "");
    for i in 1..rows.len() {
        assert!(rows[..i].iter().any(|r| r[0] == rows[i][1]), "row {i}");
    }
    let heading = row_of(&rows, "heading", "Zakupy\tna jutro").expect("a tab in a name survives");
    assert_eq!(heading[8], "2");
    let save = row_of(&rows, "button", "Zapisz").expect("the button");
    let done = row_of(&rows, "checkbox", "Zrobione").expect("the checkbox");
    assert!(done[3].contains('C'), "checked");
    // Bounds in window px.
    assert!(save[6] != "0" && save[7] == "30", "{save:?}");
    let field = row_of(&rows, "textbox", "Tytuł").expect("the field");
    assert!(field[3].contains('t'), "editable");
    assert!(field[3].contains('f'), "focusable");
    assert_eq!(field[13], "", "its text: none yet");
    let progress =
        row_of(&rows, "progressbar", "Postęp\nsynchronizacji").expect("a newline survives");
    assert_eq!(progress[13], "40\\100", "and a backslash");
    assert!(progress[3].contains('r'));
    assert_eq!(
        (
            progress[9].as_str(),
            progress[10].as_str(),
            progress[11].as_str()
        ),
        ("40.5", "0", "100")
    );

    // A field's text in its row.
    panel.update(&mut app, |p, cx| {
        p.field.update(cx, |t, cx| t.set_text("Mleko\tchleb", cx));
    });
    tw.settle(&mut app);
    let typed = rows_of(&snapshot(&mut app));
    assert_eq!(
        row_of(&typed, "textbox", "Tytuł").unwrap()[13],
        "Mleko\tchleb"
    );

    // A click from the screen reader reaches the checkbox: unchecked in the next snapshot.
    let id = node_id_from_dom(&done[0]).expect("an id");
    let clicked = app
        .update_window(tw.id, |w, cx| {
            w.perform_accessibility_action(
                id,
                &AccessibilityActionRequest::new(AccessibilityAction::Click),
                cx,
            )
        })
        .unwrap();
    assert!(clicked);
    tw.settle(&mut app);
    let after = rows_of(&snapshot(&mut app));
    let undone = row_of(&after, "checkbox", "Zrobione").expect("still there");
    assert_eq!(undone[0], done[0], "the same node");
    assert!(!undone[3].contains('C'));

    // The rows' places: inside their parents' elements.
    let rows = app
        .update_window(tw.id, |w, _| dom_rows(w.accessibility_tree()))
        .unwrap();
    for (i, r) in rows.iter().enumerate() {
        let (ox, oy) = relative_origin(&rows, i);
        if r.parent.is_empty() {
            assert_eq!((ox, oy), (0.0, 0.0));
        } else {
            let p = rows[..i].iter().find(|p| p.id == r.parent).unwrap();
            assert_eq!((ox, oy), (p.x, p.y));
        }
    }
    // The attributes the page sets.
    let attrs = |role: &str, name: &str| {
        let r = rows
            .iter()
            .find(|r| r.role == role && r.name == name)
            .unwrap();
        aria_attributes(r)
            .into_iter()
            .filter_map(|(k, v)| v.map(|v| (k, v)))
            .collect::<Vec<_>>()
    };
    let check = attrs("checkbox", "Zrobione");
    assert!(check.contains(&("aria-checked", "false".into())));
    assert!(check.contains(&("aria-label", "Zrobione".into())));
    let field = attrs("textbox", "Tytuł");
    assert!(field.contains(&("data-value", "Mleko\tchleb".into())));
    assert!(field.contains(&("tabindex", "-1".into())));
    assert!(!field.iter().any(|(k, _)| *k == "aria-readonly"));
    let progress = attrs("progressbar", "Postęp\nsynchronizacji");
    assert!(progress.contains(&("aria-valuenow", "40.5".into())));
    assert!(progress.contains(&("aria-valuetext", "40\\100".into())));
    let text = rows
        .iter()
        .find(|r| r.role.is_empty() && r.name == "Zapisz");
    if let Some(t) = text {
        assert!(
            aria_attributes(t)
                .iter()
                .all(|(k, v)| *k != "aria-label" || v.is_none()),
            "static text is its own text"
        );
    }

    // A screen reader's focus on the field's element focuses the field (it takes text then).
    let field_id = rows
        .iter()
        .find(|r| r.role == "textbox")
        .and_then(|r| node_id_from_dom(&r.id))
        .unwrap();
    let focused = app
        .update_window(tw.id, |w, cx| {
            w.perform_accessibility_action(
                field_id,
                &AccessibilityActionRequest::new(AccessibilityAction::Focus),
                cx,
            )
        })
        .unwrap();
    tw.settle(&mut app);
    assert!(focused, "the focus action taken");
    let takes_text = app
        .update_window(tw.id, |w, _| w.input_handler().is_some())
        .unwrap();
    assert!(takes_text, "the field focused");
    let rows = app
        .update_window(tw.id, |w, _| dom_rows(w.accessibility_tree()))
        .unwrap();
    assert!(rows.iter().any(|r| r.role == "textbox" && r.has('F')));

    // With accessibility off there is nothing.
    app.update_window(tw.id, |w, _| w.set_accessibility_enabled(false));
    tw.settle(&mut app);
    assert_eq!(snapshot(&mut app), "");
}

#[test]
fn node_ids_round_trip() {
    for id in [1u64, 0xdead_beef_cafe_1234, u64::MAX] {
        assert_eq!(node_id_from_dom(&dom_node_id(id)), Some(id));
    }
    assert_eq!(dom_node_id(0xabc), "abc");
    for bad in [
        "",
        "xyz",
        "0",
        "10000000000000000",
        "1g",
        "\u{131}",
        "a\u{661}",
        "-1",
        "+1",
        " 1",
    ] {
        assert_eq!(node_id_from_dom(bad), None, "{bad:?}");
    }
}
