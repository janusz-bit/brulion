//! tst_sync_cardmerge: flashcards reviewed on two devices — merge3 of a deck note where both
//! sides changed only cards' scheduling state merges by itself, line by line, the same card
//! keeping the later review; anything else is still a conflict.

#![allow(clippy::useless_vec)]

mod common;

use brulion_sync::*;

/// An FSRS segment reviewed at `last` (UTC), due at `due`.
fn fsrs(due: &str, last: &str, reps: i32) -> String {
    format!("fsrs,{due}T08:00:00.000Z,3,3.17,5.28,2,{reps},0,0,{last}T08:00:00.000Z")
}

fn comment(segments: &[&str]) -> String {
    format!("<!--SR:!{}-->", segments.join("!"))
}

#[test]
fn key() {
    let rows = [
        (
            "Stolica Peru::Lima <!--SR:!2026-11-20,3,250-->",
            "Stolica Peru::Lima",
        ),
        ("- A::B <!--SR:!2026-11-20,3,250--> ^abc", "- A::B ^abc"),
        ("<!--SR:!2026-11-20,3,250-->", ""),
        ("  card-repeats:: 4", "  card-repeats::"),
        ("  id:: 64a1", "  id:: 64a1"),
        (
            "A::B <!--SR:!2026-11-20,3,250",
            "A::B <!--SR:!2026-11-20,3,250",
        ),
        ("Zażółć gęślą jaźń", "Zażółć gęślą jaźń"),
    ];
    for (line, key) in rows {
        assert_eq!(card_state_key(line), key, "{line}");
    }
}

#[test]
fn different_cards() {
    let a = fsrs("2026-11-23", "2026-11-20", 2);
    let base = "#fiszki\n\npies::dog\nkot::cat\nkoń::horse\n";
    let local = format!(
        "#fiszki\n\npies::dog {}\nkot::cat\nkoń::horse\n",
        comment(&[&a])
    );
    let remote = format!(
        "#fiszki\n\npies::dog\nkot::cat {}\nkoń::horse\n",
        comment(&["2026-11-25,4,250"])
    );
    let r = merge3(base, &local, &remote);
    assert!(r.clean);
    assert_eq!(
        r.text,
        format!(
            "#fiszki\n\npies::dog {}\nkot::cat {}\nkoń::horse\n",
            comment(&[&a]),
            comment(&["2026-11-25,4,250"])
        )
    );
}

#[test]
fn same_card() {
    let early = fsrs("2026-11-23", "2026-11-19", 2);
    let late = fsrs("2026-11-30", "2026-11-20", 2);
    let equal = fsrs("2026-11-23", "2026-11-20", 3);
    let rows: [(&str, &str, &str, &str); 5] = [
        ("remote later", &early, &late, &late),
        ("local later", &late, &early, &late),
        ("SM-2 later", &late, "2026-11-25,4,250", "2026-11-25,4,250"),
        ("FSRS later", "2026-11-25,10,250", &late, &late),
        ("equal: the local side", &equal, &late, &equal),
    ];
    let base = "A\n\nżółw::turtle <!--SR:!2026-11-18,3,250-->\n\nZ\n";
    let note = |s: &str| format!("A\n\nżółw::turtle {}\n\nZ\n", comment(&[s]));
    for (name, local, remote, expected) in rows {
        let r = merge3(base, &note(local), &note(remote));
        assert!(r.clean, "{name}");
        assert_eq!(r.text, note(expected), "{name}");
    }
}

#[test]
fn siblings() {
    let base = "==Rysy== w ==Tatrach== <!--SR:!2000-01-01,1,250!2000-01-01,1,250-->\n";
    let a = fsrs("2026-11-23", "2026-11-20", 2);
    let b = fsrs("2026-11-24", "2026-11-20", 2);
    let r = merge3(
        base,
        &format!(
            "==Rysy== w ==Tatrach== {}\n",
            comment(&[&a, "2000-01-01,1,250"])
        ),
        &format!(
            "==Rysy== w ==Tatrach== {}\n",
            comment(&["2000-01-01,1,250", &b])
        ),
    );
    assert!(r.clean);
    assert_eq!(
        r.text,
        format!("==Rysy== w ==Tatrach== {}\n", comment(&[&a, &b]))
    );
}

#[test]
fn first_review_on_both() {
    let base = "Pytanie\n?\nOdpowiedź\n";
    let early = comment(&[&fsrs("2026-11-21", "2026-11-19", 2)]);
    let late = comment(&[&fsrs("2026-11-22", "2026-11-20", 2)]);
    let r = merge3(
        base,
        &format!("Pytanie\n?\nOdpowiedź {late}\n"),
        &format!("Pytanie\n?\nOdpowiedź {early}\n"),
    );
    assert!(r.clean);
    assert_eq!(r.text, format!("Pytanie\n?\nOdpowiedź {late}\n"));
    let r = merge3(
        base,
        &format!("{base}{early}\n"),
        &format!("{base}{late}\n"),
    );
    assert!(r.clean);
    assert_eq!(r.text, format!("{base}{late}\n"));
}

#[test]
fn logseq() {
    let props = |interval: &str, reviewed: &str| {
        format!(
            "- Co znaczy „brulion”? #card\n  card-last-interval:: {interval}\n  card-repeats:: 2\n  card-last-reviewed:: {reviewed}\n  - zeszyt\n"
        )
    };
    let base = props("4", "2026-11-10T08:00:00.000Z");
    let r = merge3(
        &base,
        &props("9", "2026-11-20T08:00:00.000Z"),
        &props("11", "2026-11-19T08:00:00.000Z"),
    );
    assert!(r.clean);
    assert_eq!(r.text, props("9", "2026-11-20T08:00:00.000Z"));
    let r = merge3(
        &base,
        &props("9", "2026-11-18T08:00:00.000Z"),
        &props("11", "2026-11-19T08:00:00.000Z"),
    );
    assert!(r.clean);
    assert_eq!(r.text, props("11", "2026-11-19T08:00:00.000Z"));
    let fresh = "- Pytanie #card\n  - Odpowiedź\n";
    let added = |reviewed: &str| {
        format!(
            "- Pytanie #card\n  card-repeats:: 1\n  card-last-reviewed:: {reviewed}\n  - Odpowiedź\n"
        )
    };
    let r = merge3(
        fresh,
        &added("2026-11-20T09:00:00.000Z"),
        &added("2026-11-20T10:00:00.000Z"),
    );
    assert!(r.clean);
    assert_eq!(r.text, added("2026-11-20T10:00:00.000Z"));
}

#[test]
fn not_card_state() {
    assert!(!merge3("A::B\n", "A::Bb\n", "A::B <!--SR:!2026-11-25,4,250-->\n").clean);
    assert!(!merge3("x\ny\n", "x1\ny\n", "x2\ny\n").clean);
    assert_eq!(
        merge_card_state(
            &v!["  card-repeats:: 1"],
            &v!["  card-repeats:: 2"],
            &v!["  card-repeats:: 3"],
            CardSide::Unknown
        ),
        None
    );
    let r = merge3("a\n", "a\nb\n", "a\nc\n");
    assert!(r.clean);
    assert_eq!(r.text, "a\nb\nc\n");
    assert_eq!(
        merge_card_state(
            &v!["A <!--SR:!x"],
            &v!["A <!--SR:!y"],
            &v!["A <!--SR:!z"],
            CardSide::Unknown
        ),
        None
    );
}
