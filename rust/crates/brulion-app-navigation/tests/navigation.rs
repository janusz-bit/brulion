//! UI-free route, RouteHistory, and folder_chain tests ported from
//! `tests/app/shell/tst_navigation.cpp`.

use brulion_app_navigation::{
    Route, RouteHistory, Value, folder_chain, normalize_route, route_page, route_string,
    route_view, same_route,
};

fn route_from(pairs: &[(&str, Value)]) -> Route {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

#[test]
fn normalize_route_rows() {
    let rows: &[(&str, Route, Route)] = &[
        ("unknown view", route_view("nope"), Route::new()),
        (
            "no view",
            route_from(&[("path", Value::from("a.md"))]),
            Route::new(),
        ),
        ("home alias", route_view("home"), route_view("journals")),
        ("page without path", route_view("page"), Route::new()),
        (
            "empty values dropped",
            route_from(&[
                ("view", Value::from("page")),
                ("path", Value::from("Żółw.md")),
                ("blockId", Value::from("")),
            ]),
            route_page("Żółw.md"),
        ),
        (
            "line as int",
            route_from(&[
                ("view", Value::from("page")),
                ("path", Value::from("a.md")),
                ("line", Value::Double(4.0)),
            ]),
            route_from(&[
                ("view", Value::from("page")),
                ("path", Value::from("a.md")),
                ("line", Value::Int(4)),
            ]),
        ),
        (
            "negative line dropped",
            route_from(&[
                ("view", Value::from("page")),
                ("path", Value::from("a.md")),
                ("line", Value::Int(-1)),
            ]),
            route_page("a.md"),
        ),
        (
            "journal date",
            route_from(&[
                ("view", Value::from("journal")),
                ("date", Value::from("2026-10-14")),
            ]),
            route_from(&[
                ("view", Value::from("journal")),
                ("date", Value::from("2026-10-14")),
            ]),
        ),
        (
            "journal bad date",
            route_from(&[
                ("view", Value::from("journal")),
                ("date", Value::from("14.10.2026")),
            ]),
            Route::new(),
        ),
        ("tag without tag", route_view("tag"), route_view("tags")),
        (
            "extra keys kept",
            route_from(&[
                ("view", Value::from("settings")),
                ("section", Value::from("editor")),
            ]),
            route_from(&[
                ("view", Value::from("settings")),
                ("section", Value::from("editor")),
            ]),
        ),
        (
            "canvas page redirected to canvas view",
            route_from(&[
                ("view", Value::from("page")),
                ("path", Value::from("Plan/Tablica.canvas")),
                ("heading", Value::from("Sekcja")),
                ("blockId", Value::from("abc")),
            ]),
            route_from(&[
                ("view", Value::from("canvas")),
                ("path", Value::from("Plan/Tablica.canvas")),
            ]),
        ),
        (
            "canvas page kept as file when asFile is true",
            route_from(&[
                ("view", Value::from("page")),
                ("path", Value::from("Plan/Tablica.canvas")),
                ("asFile", Value::Bool(true)),
            ]),
            route_page("Plan/Tablica.canvas"),
        ),
        ("history without path", route_view("history"), Route::new()),
        ("drawing without path", route_view("drawing"), Route::new()),
        ("canvas without path", route_view("canvas"), Route::new()),
    ];

    for (name, input, expected) in rows {
        assert_eq!(normalize_route(input), *expected, "row: {name}");
    }
}

#[test]
fn same_route_equality() {
    assert!(same_route(&route_page("a.md"), &route_page("a.md")));
    assert!(!same_route(&route_page("a.md"), &route_page("b.md")));

    // QML passes numbers as double; C++ as int.
    let mut a = route_page("a.md");
    let mut b = route_page("a.md");
    a.insert("line".to_owned(), Value::Int(3));
    b.insert("line".to_owned(), Value::Double(3.0));
    assert!(same_route(&a, &b));

    b.insert("line".to_owned(), Value::Int(4));
    assert!(!same_route(&a, &b));
}

#[test]
fn history_back_forward() {
    let mut h = RouteHistory::default();
    assert_eq!(h.current(), &route_view("journals"));
    assert!(!h.can_go_back());
    assert!(h.navigate(&route_page("a.md")));
    assert!(h.navigate(&route_page("b.md")));
    assert!(!h.navigate(&route_page("b.md"))); // same route: no new entry
    assert!(!h.navigate(&route_view("bogus")));
    assert_eq!(h.back_depth(), 2);

    assert!(h.back());
    assert_eq!(h.current(), &route_page("a.md"));
    assert!(h.can_go_forward());

    assert!(h.back());
    assert_eq!(h.current(), &route_view("journals"));
    assert!(!h.back());

    assert!(h.forward());
    assert!(h.forward());
    assert_eq!(h.current(), &route_page("b.md"));
    assert!(!h.forward());

    // Navigating after going back drops the forward entries.
    assert!(h.back());
    assert!(h.navigate(&route_view("tasks")));
    assert!(!h.can_go_forward());
    assert_eq!(h.back_depth(), 2);
}

#[test]
fn history_replace_and_reset() {
    let mut h = RouteHistory::default();
    h.navigate(&route_page("a.md"));
    let mut with_line = route_page("a.md");
    with_line.insert("line".to_owned(), Value::Int(7));
    assert!(h.replace(&with_line));
    assert_eq!(h.current().get("line"), Some(&Value::Int(7)));
    assert_eq!(h.back_depth(), 1);
    assert!(!h.replace(&route_view("x")));

    h.reset();
    assert_eq!(h.current(), &route_view("journals"));
    assert_eq!(h.back_depth(), 0);
}

#[test]
fn history_depth_is_bounded() {
    let mut h = RouteHistory::default();
    for i in 0..(RouteHistory::MAX_DEPTH + 30) {
        h.navigate(&route_page(format!("p{i}.md")));
    }
    assert_eq!(h.back_depth(), RouteHistory::MAX_DEPTH);
}

#[test]
fn history_remove_if() {
    let mut h = RouteHistory::default();
    h.navigate(&route_page("a.md"));
    h.navigate(&route_page("gone.md"));
    h.navigate(&route_page("a.md"));
    h.navigate(&route_page("gone.md"));

    let changed = h.remove_if(|r| route_string(r, "path") == "gone.md");
    assert!(changed);
    // The previous page became current; the duplicates "a.md, a.md" collapsed.
    assert_eq!(h.current(), &route_page("a.md"));
    assert_eq!(h.back_depth(), 1);
    assert!(h.back());
    assert_eq!(h.current(), &route_view("journals"));

    // Nothing left: home.
    let mut single = RouteHistory::default();
    single.navigate(&route_page("gone.md"));
    single.back();
    single.forward();
    assert!(single.remove_if(|r| route_string(r, "path") == "gone.md"));
    assert_eq!(single.current(), &route_view("journals"));
    assert_eq!(single.back_depth(), 0);
    assert!(!single.remove_if(|_| false));
}

#[test]
fn folder_chain_rows() {
    let rows: &[(&str, &str, &[&str])] = &[
        ("none", "", &[]),
        ("one", "Projekty", &["Projekty"]),
        (
            "three",
            "Firma/Łódź/Zażółć",
            &["Firma", "Firma/Łódź", "Firma/Łódź/Zażółć"],
        ),
        ("empty part", "a//b", &["a", "a/", "a//b"]),
        ("trailing slash", "a/", &["a", "a/"]),
    ];
    for &(name, folder, expected) in rows {
        let want: Vec<String> = expected.iter().map(|&s| s.to_owned()).collect();
        assert_eq!(folder_chain(folder), want, "row: {name}");
    }
}
