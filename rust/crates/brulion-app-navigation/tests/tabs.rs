//! All 20 test functions and `_data` rows ported from `tests/app/shell/tst_tabs.cpp`.

use brulion_app_navigation::{
    Route, RouteHistory, TabSet, Value, route_page, route_string, route_view,
};

fn path_of(tabs: &TabSet, id: i32) -> String {
    route_string(&tabs.route(id), "path")
}

/// The bar as the paths (or views) of its tabs, e.g. `"journals|Zakupy.md|Łódź.md"`.
fn bar_text(tabs: &TabSet) -> String {
    tabs.bar()
        .into_iter()
        .map(|id| {
            let r = tabs.route(id);
            if r.contains_key("path") {
                route_string(&r, "path")
            } else {
                route_string(&r, "view")
            }
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn route_from(pairs: &[(&str, Value)]) -> Route {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

#[test]
fn starts_with_one_tab_at_home() {
    let tabs = TabSet::default();
    assert_eq!(tabs.bar().len(), 1);
    assert_eq!(tabs.active(), tabs.main_tab());
    assert_eq!(tabs.split_tab(), 0);
    assert_eq!(route_string(&tabs.route(tabs.active()), "view"), "journals");
    assert!(tabs.windows().is_empty());

    // An invalid home falls back to the journals.
    let other = TabSet::new(route_view("nonsense"));
    assert_eq!(route_string(other.home(), "view"), "journals");

    let tasks = TabSet::new(route_view("tasks"));
    assert_eq!(route_string(&tasks.route(tasks.active()), "view"), "tasks");
}

#[test]
fn open_selects_and_inserts_after_the_focused_tab() {
    let mut tabs = TabSet::default();
    let first = tabs.active();
    let a = tabs.open(&route_page("Zażółć gęślą jaźń.md"), true);
    assert!(a > 0);
    assert_eq!(tabs.active(), a);
    assert_eq!(tabs.main_tab(), a);
    let b = tabs.open(&route_page("Łódź.md"), true);
    assert_eq!(bar_text(&tabs), "journals|Zażółć gęślą jaźń.md|Łódź.md");

    // In the background: placed after the focused tab, nothing else changes.
    assert!(tabs.select(first));
    let c = tabs.open(&route_page("Ćma.md"), false);
    assert_eq!(tabs.active(), first);
    assert_eq!(
        bar_text(&tabs),
        "journals|Ćma.md|Zażółć gęślą jaźń.md|Łódź.md"
    );
    assert_eq!(tabs.index_of(c), Some(1));
    assert_eq!(tabs.index_of(b), Some(3));
    assert_eq!(tabs.index_of(12345), None);

    // A new tab has no history of its own: nothing to go back to.
    assert!(!tabs.history(a).unwrap().can_go_back());

    // An invalid route opens the home route.
    let d = tabs.open(&route_page(""), true);
    assert_eq!(route_string(&tabs.route(d), "view"), "journals");
}

#[test]
fn each_tab_has_its_own_history() {
    let mut tabs = TabSet::default();
    let first = tabs.active();
    assert!(tabs.navigate(0, &route_page("Ogród.md")));
    assert!(tabs.navigate(0, &route_page("Śliwki.md")));
    let second = tabs.open(&route_view("tasks"), true);
    assert!(tabs.navigate(0, &route_view("calendar")));
    assert!(tabs.back(0));
    assert_eq!(route_string(&tabs.route(second), "view"), "tasks");
    assert!(!tabs.back(second)); // its first route

    // The first tab's history is untouched.
    assert_eq!(path_of(&tabs, first), "Śliwki.md");
    assert!(tabs.back(first));
    assert_eq!(path_of(&tabs, first), "Ogród.md");
    assert!(tabs.forward(first));
    assert_eq!(path_of(&tabs, first), "Śliwki.md");
    assert_eq!(tabs.active(), second); // navigating another tab by id selects nothing

    assert!(tabs.go_home(first));
    assert_eq!(route_string(&tabs.route(first), "view"), "journals");
    assert!(!tabs.go_home(first)); // already there
    assert!(!tabs.navigate(999, &route_page("x.md")));
    assert!(!tabs.back(999));
    assert!(!tabs.forward(999));
    assert!(!tabs.replace(999, &route_page("x.md")));
    assert!(tabs.history(999).is_none());
}

#[test]
fn view_state_follows_the_route() {
    let mut tabs = TabSet::default();
    assert!(tabs.navigate(0, &route_page("Długa strona.md")));
    let state = route_from(&[("row", Value::Int(12)), ("offset", Value::Double(30.5))]);
    assert!(tabs.set_view_state(0, state.clone()));
    assert!(!tabs.set_view_state(0, state.clone())); // the same
    assert_eq!(tabs.tab(tabs.active()).unwrap().view_state, state);

    // Replacing the route's parameters keeps view state.
    let scrolled = route_from(&[
        ("view", Value::from("page")),
        ("path", Value::from("Długa strona.md")),
        ("line", Value::Int(3)),
    ]);
    assert!(tabs.replace(0, &scrolled));
    assert!(!tabs.replace(0, &scrolled));
    assert_eq!(tabs.tab(tabs.active()).unwrap().view_state, state);

    // Another route clears view state.
    assert!(tabs.navigate(0, &route_page("Inna.md")));
    assert!(tabs.tab(tabs.active()).unwrap().view_state.is_empty());
    assert!(tabs.set_view_state(0, state.clone()));
    assert!(tabs.back(0));
    assert!(tabs.tab(tabs.active()).unwrap().view_state.is_empty());
    assert!(tabs.set_view_state(0, state.clone()));
    assert!(tabs.forward(0));
    assert!(tabs.tab(tabs.active()).unwrap().view_state.is_empty());
    assert!(!tabs.set_view_state(999, state));
}

#[test]
fn select_index_and_neighbours() {
    let rows: &[(&str, isize, isize, usize)] = &[
        ("next", 0, 1, 1),
        ("previous wraps to the last", 0, -1, 3),
        ("next wraps to the first", 3, 1, 0),
        ("same", 2, 0, 2),
        ("far", 1, 9, 2),
        ("far back", 1, -9, 0),
    ];
    for &(name, selected, step, expected) in rows {
        let mut tabs = TabSet::default();
        for p in ["A.md", "B.md", "C.md"] {
            tabs.open(&route_page(p), true);
        }
        assert!(
            tabs.select_index(selected) || tabs.active() == tabs.bar()[selected as usize],
            "row: {name}"
        );
        assert_eq!(tabs.neighbour(step), tabs.bar()[expected], "row: {name}");
    }
}

#[test]
fn select_index_past_the_end_is_the_last() {
    let mut tabs = TabSet::default();
    tabs.open(&route_page("A.md"), true);
    tabs.open(&route_page("B.md"), true);
    assert!(tabs.select_index(0));
    assert!(tabs.select_index(-1));
    assert_eq!(tabs.active(), *tabs.bar().last().unwrap());
    assert!(tabs.select_index(0));
    assert!(tabs.select_index(8)); // Ctrl+9 with three tabs
    assert_eq!(tabs.active(), *tabs.bar().last().unwrap());
    assert!(!tabs.select(4242));
    assert!(!tabs.select(tabs.active())); // nothing changes
}

#[test]
fn close_rows() {
    let rows: &[(&str, isize, usize, &str, &str)] = &[
        (
            "the shown one: its next neighbour",
            1,
            1,
            "journals|B.md|C.md",
            "B.md",
        ),
        (
            "the last shown: the previous one",
            3,
            3,
            "journals|A.md|B.md",
            "B.md",
        ),
        (
            "another one: the shown stays",
            1,
            3,
            "journals|A.md|B.md",
            "A.md",
        ),
        ("the first shown", 0, 0, "A.md|B.md|C.md", "A.md"),
    ];
    for &(name, shown, closed, expected_bar, expected_main) in rows {
        let mut tabs = TabSet::default();
        for p in ["A.md", "B.md", "C.md"] {
            tabs.open(&route_page(p), true);
        }
        tabs.select_index(shown);
        let id = tabs.bar()[closed];
        assert!(tabs.close(id), "row: {name}");
        assert_eq!(bar_text(&tabs), expected_bar, "row: {name}");
        assert_eq!(
            path_of(&tabs, tabs.main_tab()),
            expected_main,
            "row: {name}"
        );
        assert_eq!(tabs.active(), tabs.main_tab(), "row: {name}");
        assert!(!tabs.close(777), "row: {name}");
    }
}

#[test]
fn closing_the_last_tab_opens_home() {
    let mut tabs = TabSet::default();
    tabs.navigate(0, &route_page("Jedyna.md"));
    let only = tabs.active();
    assert!(tabs.close(only));
    assert_eq!(tabs.bar().len(), 1);
    assert_ne!(tabs.active(), only);
    assert_eq!(route_string(&tabs.route(tabs.active()), "view"), "journals");
    assert!(!tabs.history(0).unwrap().can_go_back());
}

#[test]
fn close_others() {
    let mut tabs = TabSet::default();
    let a = tabs.open(&route_page("A.md"), true);
    tabs.open(&route_page("B.md"), true);
    tabs.split(a);
    assert!(tabs.close_others(a));
    assert_eq!(bar_text(&tabs), "A.md");
    assert_eq!(tabs.split_tab(), 0);
    assert_eq!(tabs.active(), a);
    assert!(!tabs.close_others(a)); // nothing left to close
    assert!(!tabs.close_others(31337));

    // A window stays (and keeps the focus it has).
    let w = tabs.open_window(&route_page("Okno.md"));
    tabs.open(&route_page("C.md"), false);
    assert!(tabs.close_others(a));
    assert_eq!(tabs.windows(), vec![w]);
    assert_eq!(tabs.active(), w);
}

#[test]
fn move_rows() {
    let rows: &[(&str, usize, usize, bool, &str)] = &[
        ("forward", 0, 2, true, "A.md|B.md|journals"),
        ("backward", 2, 0, true, "B.md|journals|A.md"),
        ("same place", 1, 1, false, "journals|A.md|B.md"),
        ("past the end", 0, 3, false, "journals|A.md|B.md"),
    ];
    for &(name, from, to, moved, expected) in rows {
        let mut tabs = TabSet::default();
        tabs.open(&route_page("A.md"), true);
        let b = tabs.open(&route_page("B.md"), true);
        assert_eq!(tabs.move_tab(from, to), moved, "row: {name}");
        assert_eq!(bar_text(&tabs), expected, "row: {name}");
        assert_eq!(tabs.active(), b, "row: {name}"); // moving never selects
    }
}

#[test]
fn split_pane() {
    let mut tabs = TabSet::default();
    assert!(tabs.navigate(0, &route_page("Lewa.md")));
    let left = tabs.active();

    // Split view: a copy of the focused tab, beside it, focused.
    assert!(tabs.split(0));
    let right = tabs.split_tab();
    assert!(right != 0 && right != left);
    assert_eq!(tabs.main_tab(), left);
    assert!(tabs.split_focused());
    assert_eq!(tabs.active(), right);
    assert_eq!(path_of(&tabs, right), "Lewa.md");
    assert_eq!(bar_text(&tabs), "Lewa.md|Lewa.md");

    // Navigation goes to the focused pane.
    assert!(tabs.navigate(0, &route_page("Prawa.md")));
    assert_eq!(path_of(&tabs, right), "Prawa.md");
    assert_eq!(path_of(&tabs, left), "Lewa.md");
    assert!(tabs.focus_pane(false));
    assert_eq!(tabs.active(), left);
    assert!(!tabs.focus_pane(false));
    assert_eq!(tabs.focused_bar_tab(), left);

    // A tab chosen in the bar replaces the focused pane's.
    let third = tabs.open(&route_page("Trzecia.md"), true);
    assert_eq!(tabs.main_tab(), third);
    assert_eq!(tabs.split_tab(), right);

    // Choosing the split pane's tab focuses that pane.
    assert!(tabs.select(right));
    assert!(tabs.split_focused());
    assert_eq!(tabs.main_tab(), third);

    // The main pane's tab cannot go to the split pane.
    assert!(!tabs.split(third));
    assert!(!tabs.split(424242));

    // Another bar tab into the split pane.
    assert!(tabs.split(left));
    assert_eq!(tabs.split_tab(), left);
    assert!(!tabs.split(left)); // already there and focused

    assert!(tabs.close_split());
    assert_eq!(tabs.split_tab(), 0);
    assert!(!tabs.split_focused());
    assert_eq!(tabs.active(), third);
    assert!(!tabs.close_split());
    assert!(!tabs.focus_pane(true)); // no split pane
}

#[test]
fn closing_tabs_of_the_split_panes() {
    let mut tabs = TabSet::default();
    tabs.navigate(0, &route_page("A.md"));
    let a = tabs.active();
    assert!(tabs.split(0));
    let b = tabs.split_tab();

    // Closing the split pane's tab closes the split.
    assert!(tabs.close(b));
    assert_eq!(tabs.split_tab(), 0);
    assert_eq!(tabs.active(), a);

    // Closing the main pane's tab when the split one is the only other: it takes the width.
    assert!(tabs.split(0));
    let c = tabs.split_tab();
    assert!(tabs.focus_pane(false));
    assert!(tabs.close(a));
    assert_eq!(tabs.main_tab(), c);
    assert_eq!(tabs.split_tab(), 0);
    assert_eq!(tabs.active(), c);

    // With more tabs the main pane gets its neighbour, never the split pane's tab; the focused
    // split pane stays focused.
    let d = tabs.open(&route_page("D.md"), true);
    let e = tabs.open(&route_page("E.md"), true);
    assert!(tabs.select(c));
    assert!(tabs.split(d));
    assert_eq!(bar_text(&tabs), "A.md|D.md|E.md");
    assert!(tabs.close(c));
    assert_eq!(tabs.main_tab(), e);
    assert_eq!(tabs.split_tab(), d);
    assert_eq!(tabs.active(), d);
}

#[test]
fn windows() {
    let mut tabs = TabSet::default();
    let main = tabs.active();
    let w = tabs.open_window(&route_page("W oknie.md"));
    assert!(w > 0);
    assert_eq!(tabs.windows(), vec![w]);
    assert_eq!(tabs.bar(), vec![main]);
    assert_eq!(tabs.active(), w);
    assert_eq!(tabs.index_of(w), None);

    // Navigation goes to the window while it has the focus; the main window stays.
    assert!(tabs.navigate(0, &route_page("Dalej.md")));
    assert_eq!(path_of(&tabs, w), "Dalej.md");
    assert_eq!(tabs.focused_bar_tab(), main);
    assert!(tabs.focus_main_window());
    assert!(!tabs.focus_main_window());
    assert_eq!(tabs.active(), main);
    assert!(tabs.select(w));
    assert_eq!(tabs.active(), w);

    // Back into the bar: after the focused tab, shown and active.
    assert!(tabs.attach(w));
    assert_eq!(tabs.bar(), vec![main, w]);
    assert!(tabs.windows().is_empty());
    assert_eq!(tabs.main_tab(), w);
    assert!(!tabs.attach(w));

    // Into a window again: the main pane gets its neighbour.
    assert!(tabs.detach(w));
    assert_eq!(tabs.main_tab(), main);
    assert_eq!(tabs.active(), w);
    assert!(!tabs.detach(w));

    // Closing the window: the main window's tab is active again.
    assert!(tabs.close(w));
    assert!(tabs.windows().is_empty());
    assert_eq!(tabs.active(), main);

    // The only bar tab into a window: a fresh tab at home stays in the bar.
    assert!(tabs.navigate(0, &route_page("Sama.md")));
    assert!(tabs.detach(main));
    assert_eq!(tabs.bar().len(), 1);
    assert_ne!(tabs.bar()[0], main);
    assert_eq!(
        route_string(&tabs.route(tabs.main_tab()), "view"),
        "journals"
    );
    assert_eq!(tabs.active(), main);
}

#[test]
fn at_most_max_tabs() {
    let mut tabs = TabSet::default();
    for i in 1..TabSet::MAX_TABS {
        assert!(tabs.open(&route_page(format!("Strona {i}.md")), false) > 0);
    }
    assert_eq!(tabs.len(), TabSet::MAX_TABS);
    assert_eq!(tabs.open(&route_page("Za dużo.md"), true), 0);
    assert_eq!(tabs.open_window(&route_page("Za dużo.md")), 0);
    assert!(!tabs.split(0));
    assert_eq!(tabs.len(), TabSet::MAX_TABS);
}

#[test]
fn renames_and_removals() {
    let mut tabs = TabSet::default();
    tabs.navigate(0, &route_page("Stara.md"));
    tabs.navigate(0, &route_page("Inna.md"));
    let first = tabs.active();
    let second = tabs.open(&route_page("Stara.md"), true);
    let window = tabs.open_window(&route_page("Stara.md"));

    tabs.transform(|r| {
        if route_string(r, "path") == "Stara.md" {
            r.insert("path".to_owned(), Value::from("Nowa.md"));
        }
    });
    assert_eq!(path_of(&tabs, second), "Nowa.md");
    assert_eq!(path_of(&tabs, window), "Nowa.md");
    assert_eq!(
        route_string(
            tabs.history(first).unwrap().back_routes().last().unwrap(),
            "path"
        ),
        "Nowa.md"
    );

    tabs.set_view_state(second, route_from(&[("row", Value::Int(4))]));
    let (changed, history_only) = tabs.remove_if(|r| route_string(r, "path") == "Nowa.md");
    assert_eq!(changed, vec![second, window]);
    assert_eq!(history_only, vec![first]);
    assert!(tabs.tab(second).unwrap().view_state.is_empty());
    assert_eq!(route_string(&tabs.route(second), "view"), "journals");
    assert_eq!(tabs.history(first).unwrap().back_routes().len(), 1);
    assert_eq!(
        route_string(&tabs.history(first).unwrap().back_routes()[0], "view"),
        "journals"
    );
}

#[test]
fn save_and_restore() {
    let mut tabs = TabSet::default();
    tabs.navigate(0, &route_page("Zażółć.md"));
    tabs.navigate(0, &route_page("Gęślą.md"));
    tabs.back(0);
    tabs.set_view_state(
        0,
        route_from(&[("row", Value::Int(7)), ("offset", Value::Int(12))]),
    );
    let second = tabs.open(&route_page("Jaźń.md"), true);
    tabs.navigate(second, &route_view("tasks"));
    tabs.focus_pane(false);
    let first = tabs.bar()[0];
    tabs.split(first);
    tabs.open_window(&route_page("Okno.md"));
    tabs.focus_main_window();

    let mut back = TabSet::default();
    assert!(back.restore(&tabs.save()));
    // Windowed tabs come back as tabs of the bar, after the others.
    assert_eq!(bar_text(&back), "Zażółć.md|tasks|Okno.md");
    assert!(back.windows().is_empty());
    let restored = back.bar()[0];
    assert_eq!(back.history(restored).unwrap().forward_routes().len(), 1);
    assert_eq!(
        route_string(&back.history(restored).unwrap().forward_routes()[0], "path"),
        "Gęślą.md"
    );
    assert_eq!(
        route_string(&back.history(restored).unwrap().back_routes()[0], "view"),
        "journals"
    );
    assert_eq!(
        back.tab(restored).unwrap().view_state.get("row"),
        Some(&Value::Int(7))
    );
    assert_eq!(back.main_tab(), back.bar()[1]);
    assert_eq!(back.split_tab(), restored);
    assert!(back.split_focused());
    assert_eq!(back.active(), restored);
    assert!(back.history(back.bar()[1]).unwrap().can_go_back());

    // Saved again: identical bytes.
    let mut again = TabSet::default();
    assert!(again.restore(&back.save()));
    assert_eq!(again.save(), back.save());
}

#[test]
fn saved_histories_are_trimmed() {
    let mut tabs = TabSet::default();
    for i in 0..60 {
        tabs.navigate(0, &route_page(format!("Strona {i}.md")));
    }
    for _ in 0..30 {
        tabs.back(0);
    }
    let mut back = TabSet::default();
    assert!(back.restore(&tabs.save()));
    let h = back.history(0).unwrap();
    assert_eq!(h.back_depth(), TabSet::SAVED_DEPTH);
    assert_eq!(h.forward_depth(), TabSet::SAVED_DEPTH);
    assert_eq!(route_string(h.current(), "path"), "Strona 29.md");
    assert_eq!(
        route_string(h.back_routes().last().unwrap(), "path"),
        "Strona 28.md"
    );
    assert_eq!(
        route_string(h.forward_routes().last().unwrap(), "path"),
        "Strona 30.md"
    );
}

#[test]
fn restore_malformed() {
    type RestoreRow<'a> = (&'a str, &'a [u8], bool, &'a str, Option<usize>);
    let rows: &[RestoreRow<'_>] = &[
        ("empty", b"", false, "journals", None),
        ("not JSON", b"{tabs: [", false, "journals", None),
        ("an array", b"[1, 2]", false, "journals", None),
        ("no tabs", br#"{"main": 0}"#, false, "journals", None),
        (
            "tabs not an array",
            br#"{"tabs": "x"}"#,
            false,
            "journals",
            None,
        ),
        (
            "only invalid tabs",
            br#"{"tabs": [1, "a", {"current": {"view": "nonsense"}}, {"current": 5}, {}]}"#,
            false,
            "journals",
            None,
        ),
        (
            "invalid ones dropped",
            "{\"tabs\": [{\"current\": {\"view\": \"page\"}}, {\"current\": {\"view\": \"page\", \"path\": \"Łąka.md\"}}], \"main\": 1}".as_bytes(),
            true,
            "Łąka.md",
            None,
        ),
        (
            "main out of range",
            br#"{"tabs": [{"current": {"view": "tasks"}}, {"current": {"view": "calendar"}}], "main": 9, "split": -4}"#,
            true,
            "tasks|calendar",
            None,
        ),
        (
            "main of the wrong type",
            br#"{"tabs": [{"current": {"view": "tasks"}}, {"current": {"view": "calendar"}}], "main": "1", "split": 1}"#,
            true,
            "tasks|calendar",
            Some(1),
        ),
        (
            "split the same as main",
            br#"{"tabs": [{"current": {"view": "tasks"}}, {"current": {"view": "calendar"}}], "main": 1, "split": 1}"#,
            true,
            "tasks|calendar",
            None,
        ),
        (
            "split of a dropped tab",
            br#"{"tabs": [{"current": {"view": "tasks"}}, {"current": {}}], "split": 1}"#,
            true,
            "tasks",
            None,
        ),
        (
            "bad histories and view state",
            br#"{"tabs": [{"back": [3, {"view": "nonsense"}, {"view": "tasks"}], "current": {"view": "tasks"}, "forward": {"x": 1}, "view": [1]}]}"#,
            true,
            "tasks",
            None,
        ),
    ];

    for &(name, json, ok, expected_bar, split_index) in rows {
        let mut tabs = TabSet::default();
        tabs.navigate(0, &route_page("Przed.md"));
        tabs.open(&route_page("Też przed.md"), true);
        assert_eq!(tabs.restore(json), ok, "row: {name}");
        assert_eq!(bar_text(&tabs), expected_bar, "row: {name}");
        let expected_split = split_index.map_or(0, |i| tabs.bar()[i]);
        assert_eq!(tabs.split_tab(), expected_split, "row: {name}");
        assert!(tabs.contains(tabs.active()), "row: {name}");
        assert!(tabs.contains(tabs.main_tab()), "row: {name}");
        assert_ne!(tabs.split_tab(), tabs.main_tab(), "row: {name}");
        assert!(
            tabs.tab(tabs.active()).unwrap().view_state.is_empty() || ok,
            "row: {name}"
        );
        if name == "bad histories and view state" {
            assert!(!tabs.history(0).unwrap().can_go_back());
            assert!(!tabs.history(0).unwrap().can_go_forward());
            assert!(tabs.tab(tabs.active()).unwrap().view_state.is_empty());
        }
    }
}

#[test]
fn restore_keeps_at_most_max_tabs() {
    let entries: Vec<String> = (0..(TabSet::MAX_TABS + 20))
        .map(|i| format!(r#"{{"current":{{"view":"page","path":"S{i}.md"}}}}"#))
        .collect();
    let json = format!(r#"{{"tabs":[{}]}}"#, entries.join(","));
    let mut tabs = TabSet::default();
    assert!(tabs.restore(json.as_bytes()));
    assert_eq!(tabs.len(), TabSet::MAX_TABS);
}

#[test]
fn route_history_restore() {
    let mut h = RouteHistory::default();
    assert!(!h.restore(&[], &route_page(""), &[]));
    assert_eq!(route_string(h.current(), "view"), "journals"); // unchanged

    // Duplicates next to each other and next to current collapse, invalid go.
    assert!(h.restore(
        &[
            route_view("tasks"),
            route_view("tasks"),
            route_view("nonsense"),
            route_page("Ą.md"),
            route_page("Ą.md"),
        ],
        &route_page("Ą.md"),
        &[route_view("calendar"), route_page("Ą.md")],
    ));
    assert_eq!(h.back_depth(), 1);
    assert_eq!(h.forward_depth(), 1);
    assert!(h.back());
    assert_eq!(route_string(h.current(), "view"), "tasks");
    assert!(h.forward());
    assert!(h.forward());
    assert_eq!(route_string(h.current(), "view"), "calendar");

    // At most MAX_DEPTH on a side.
    let long: Vec<Route> = (0..(RouteHistory::MAX_DEPTH + 10))
        .map(|i| route_page(format!("P{i}.md")))
        .collect();
    assert!(h.restore(&long, &route_view("tasks"), &[]));
    assert_eq!(h.back_depth(), RouteHistory::MAX_DEPTH);
    assert_eq!(
        route_string(h.back_routes().last().unwrap(), "path"),
        format!("P{}.md", RouteHistory::MAX_DEPTH + 9)
    );
}
