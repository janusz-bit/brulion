//! The port of `tests/core/uilayout/tst_uilayout.cpp`: calls read into places, groups and hidden
//! items; comments and blank lines; what does not read left out with a warning naming its line —
//! unknown places and items, duplicates, a sixth bottom button, tabs neither on nor off, malformed
//! calls —; printed back and read again the same; the block of a note; the items a place shows.

use brulion_uilayout::*;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn reads_places() {
    let l = parse(
        "// Mój układ\n#rail(journals, tasks, |, calendar)\n\n  #panel( favorites , recent, -pages )\n\
         #bottom(journals, tasks, search)\n",
    );
    assert!(l.warnings.is_empty(), "{}", l.warnings.join(" | "));
    assert_eq!(l.places.len(), 3);
    assert!(l.place("rail").is_some());
    assert_eq!(
        l.place("rail").unwrap().items,
        strings(&["journals", "tasks", "|", "calendar"])
    );
    assert_eq!(
        l.place("panel").unwrap().items,
        strings(&["favorites", "recent", "-pages"])
    );
    assert_eq!(l.place("more"), None);
    assert_eq!(
        shown(&l, "rail", &[]),
        strings(&["journals", "tasks", "calendar"])
    );
    assert_eq!(shown(&l, "panel", &[]), strings(&["favorites", "recent"]));
    assert_eq!(shown(&l, "more", &strings(&["a"])), strings(&["a"]));
}

#[test]
fn warnings() {
    let rows = [
        (
            "unknown place",
            "#sufit(a)\n#rail(tasks)",
            "tasks",
            "line 1: no place “sufit”",
        ),
        (
            "unknown item",
            "#rail(tasks, żółw)",
            "tasks",
            "line 1: “żółw” is no item of rail",
        ),
        (
            "twice",
            "#rail(tasks, tasks)",
            "tasks",
            "line 1: “tasks” is in rail twice",
        ),
        (
            "hidden and shown",
            "#rail(tasks, -tasks)",
            "tasks",
            "line 1: “tasks” is in rail twice",
        ),
        (
            "second rail",
            "#rail(tasks)\n#rail(search)",
            "tasks",
            "line 2: a second rail",
        ),
        (
            "no call",
            "rail(tasks)\n#rail(search)",
            "search",
            "line 1: no call",
        ),
        (
            "unclosed",
            "#rail(tasks, search\n#rail(graph)",
            "graph",
            "line 1: no call",
        ),
        (
            "empty item",
            "#rail(tasks, , search)",
            "tasks,search",
            "line 1: an empty item",
        ),
    ];
    for (name, text, rail, warning) in rows {
        let l = parse(text);
        assert_eq!(l.warnings, vec![warning.to_owned()], "{name}");
        assert_eq!(shown(&l, "rail", &[]).join(","), rail, "{name}");
    }
}

#[test]
fn trimming_is_qt_s() {
    // QString::trimmed() and str::trim() take the same white space: a no-break space, an
    // ideographic space and a vertical tab around a call and its items.
    let l = parse("\u{a0}\u{3000}#rail(\u{a0}tasks\x0b, search\u{2003})\x0b\r");
    assert!(l.warnings.is_empty(), "{:?}", l.warnings);
    assert_eq!(shown(&l, "rail", &[]), strings(&["tasks", "search"]));
}

#[test]
fn bottom() {
    let mut l = parse("#bottom(journals, tasks, search, calendar, graph, tags)\n#tabs(off)");
    assert_eq!(shown(&l, "bottom", &[]).len(), MAX_BOTTOM);
    assert!(!shown(&l, "bottom", &[]).contains(&"tags".to_owned()));
    assert_eq!(
        l.warnings,
        strings(&[
            "line 1: more than 5 bottom buttons: “tags” left out",
            "line 2: “off” is no item of tabs"
        ])
    );
    // (A group in the bottom bar is no button.)
    l = parse("#bottom(journals, |, tasks)");
    assert_eq!(shown(&l, "bottom", &[]), strings(&["journals", "tasks"]));
    // (Nor is a hidden one: five buttons beside them all fit.)
    l = parse("#bottom(journals, |, tasks, -tags, search, calendar, graph)");
    assert!(l.warnings.is_empty(), "{}", l.warnings.join(" | "));
    assert_eq!(shown(&l, "bottom", &[]).len(), MAX_BOTTOM);
}

#[test]
fn printed_and_read_again() {
    let l = parse("#rail(journals,tasks,|,calendar)\n#panel(-pages, recent)");
    let text = print(&l);
    assert_eq!(
        text,
        "#rail(journals, tasks, |, calendar)\n#panel(-pages, recent)\n"
    );
    assert_eq!(parse(&text).places, l.places);
    assert_eq!(print(&Layout::default()), "");
}

#[test]
fn block_of_a_note() {
    let note = "---\nbrulion: settings\n---\n# Ustawienia\n\n```brulion-layout\n#rail(tasks)\n#tabs(off)\n```\n\n\
                ```brulion-layout\n#rail(search)\n```\n";
    assert_eq!(block_of(note), "#rail(tasks)\n#tabs(off)\n");
    assert_eq!(block_of("```\n#rail(tasks)\n```\n"), "");
    assert_eq!(block_of("```brulion-layout\n#rail(tasks)\n"), ""); // (never closed)
    assert_eq!(
        block_of("~~~brulion-layout\r\n#rail(tasks)\r\n~~~\r\n"),
        "#rail(tasks)\n"
    );
}

#[test]
fn vocabulary() {
    let v = default_vocabulary();
    assert!(v["rail"].contains(&"journals".to_owned()));
    assert!(v["panel"].contains(&"favorites".to_owned()));
    assert!(v["bottom"].contains(&"graph".to_owned()));
    assert_eq!(v["tabs"], strings(&["bar"])); // (the tab bar: `#tabs(-bar)` hides it)
    assert!(v["more"].contains(&"qrCode".to_owned()) && v["more"].contains(&"trash".to_owned()));
    // Another vocabulary: its places only.
    let other = Vocabulary::from([("a".to_owned(), strings(&["x", "y"]))]);
    let l = parse_with("#a(x, y)\n#rail(tasks)", &other);
    assert_eq!(shown(&l, "a", &[]), strings(&["x", "y"]));
    assert_eq!(l.warnings, strings(&["line 2: no place “rail”"]));
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn printed_layouts_read_back(text in "(#(rail|panel|bottom|more|tabs|x)\\((([a-zA-Z|-]{0,10}), ?){0,6}[a-zA-Z|-]{0,10}\\)\n){0,6}") {
            let l = parse(&text);
            prop_assert_eq!(parse(&print(&l)).places, l.places);
        }

        #[test]
        fn any_text_never_panics(text in "\\PC{0,120}") {
            let l = parse(&text);
            for p in &l.places {
                prop_assert!(default_vocabulary().contains_key(&p.name));
            }
            let _ = block_of(&text);
        }
    }
}
