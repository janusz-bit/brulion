//! The interface's layout as text — the port of the C++ core module `uilayout`
//! (`src/core/uilayout`; docs/NOTEBOOK-SETTINGS.md "The layout language"): calls in the style of
//! Typst, one a place, the items in order, `|` a group's end, `-id` an item hidden.
//!
//! ```text
//! #rail(journals, tasks, |, calendar)
//! #panel(favorites, recent, -pages)
//! #bottom(journals, tasks, search, calendar, allPages)
//! ```
//!
//! Pure: no evaluation — the places are a fixed set, the arguments names. What does not read is
//! left out with a warning; the rest applies.
//!
//! # Where it matches Qt on purpose
//!
//! * `QString::trimmed()` is `str::trim()`: Qt's `QChar::isSpace()` (the separators Zs, Zl, Zp,
//!   `\t`…`\r`, U+0085) is the same set as Unicode's White_Space that Rust trims.
//! * The patterns had no `\s`, `\d` or `\w`, so `regex`'s and PCRE2's readings agree; lines are
//!   split at `\n` before matching, so PCRE2's `$` before a final newline never arises.

#![forbid(unsafe_code)]

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// One place's items as written: names, "|" for a group's end, "-name" for one hidden.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Place {
    pub name: String,
    pub items: Vec<String>,
}

/// A layout read from text.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Layout {
    /// The places written, in order (each once: a second one of a name is left out).
    pub places: Vec<Place>,
    /// What was left out and why (English, one a problem, with its line number).
    pub warnings: Vec<String>,
}

impl Layout {
    /// The place `name` (`None`: not written — the app's own layout there).
    pub fn place(&self, name: &str) -> Option<&Place> {
        self.places.iter().find(|p| p.name == name)
    }
}

/// What each place may hold: its items' names (a place not in it is unknown).
pub type Vocabulary = HashMap<String, Vec<String>>;

/// The most buttons the bottom bar holds.
pub const MAX_BOTTOM: usize = 5;

/// The places and their items: rail, panel, tabs, more, bottom (at most [`MAX_BOTTOM`] items).
pub fn default_vocabulary() -> &'static Vocabulary {
    // (The app's own ids: the icon bar's entries, the pages panel's sections, the bottom bar's
    // views.)
    static VOCABULARY: LazyLock<Vocabulary> = LazyLock::new(|| {
        let place = |name: &str, items: &[&str]| {
            (
                name.to_owned(),
                items.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>(),
            )
        };
        Vocabulary::from([
            place(
                "rail",
                &[
                    "journals",
                    "calendar",
                    "tasks",
                    "habits",
                    "gym",
                    "flashcards",
                    "allPages",
                    "tags",
                    "graph",
                    "search",
                ],
            ),
            place("panel", &["pages", "favorites", "recent"]),
            place("tabs", &["bar"]),
            // (The top bar's "More" menu: its entries hidden or shown — their order is the app's.)
            place(
                "more",
                &[
                    "favorite",
                    "rename",
                    "move",
                    "history",
                    "find",
                    "replace",
                    "newTab",
                    "newWindow",
                    "splitView",
                    "sidePanel",
                    "otherApp",
                    "reveal",
                    "qrCode",
                    "pictureText",
                    "addProperty",
                    "ignoreTasks",
                    "noteMode",
                    "noteOptions",
                    "notifications",
                    "importNotes",
                    "trash",
                ],
            ),
            place(
                "bottom",
                &[
                    "journals",
                    "calendar",
                    "search",
                    "tasks",
                    "habits",
                    "gym",
                    "flashcards",
                    "allPages",
                    "tags",
                    "graph",
                ],
            ),
        ])
    });
    &VOCABULARY
}

/// The buttons among `items` (no groups, no hidden ones).
fn buttons_of(items: &[String]) -> usize {
    items
        .iter()
        .filter(|i| *i != "|" && !i.starts_with('-'))
        .count()
}

/// A button more than a place holds (the bottom bar's [`MAX_BOTTOM`]): why `item` is left out.
fn overflow_of(place_name: &str, items: &[String], item: &str) -> Option<String> {
    if place_name != "bottom" || item.starts_with('-') || buttons_of(items) < MAX_BOTTOM {
        return None;
    }
    Some(format!(
        "more than {MAX_BOTTOM} bottom buttons: “{item}” left out"
    ))
}

/// Why `item` cannot come next in the place `place_name` (`items` its items so far; `known` its
/// names); `None` when it can.
fn problem_of(place_name: &str, known: &[String], items: &[String], item: &str) -> Option<String> {
    if item.is_empty() {
        return Some("an empty item".to_owned());
    }
    if item == "|" {
        return None;
    }
    let name = item.strip_prefix('-').unwrap_or(item);
    if !known.iter().any(|k| k == name) {
        return Some(format!("“{name}” is no item of {place_name}"));
    }
    let hidden = format!("-{name}");
    if items.iter().any(|i| i == name || *i == hidden) {
        return Some(format!("“{name}” is in {place_name} twice"));
    }
    overflow_of(place_name, items, item)
}

/// One call's place read from its arguments, its problems added to `warnings` ("line N: …").
fn read_call(
    name: &str,
    arguments: &str,
    known: &[String],
    line: usize,
    warnings: &mut Vec<String>,
) -> Place {
    let mut place = Place {
        name: name.to_owned(),
        items: Vec::new(),
    };
    for raw in arguments.split(',') {
        let item = raw.trim();
        match problem_of(name, known, &place.items, item) {
            None => place.items.push(item.to_owned()),
            Some(why) => warnings.push(format!("line {line}: {why}")),
        }
    }
    place
}

/// `text` read with the default vocabulary's places and items (see [`parse_with`]).
pub fn parse(text: &str) -> Layout {
    parse_with(text, default_vocabulary())
}

/// `text` read with `vocabulary`'s places and items. Lines that are no call (blank, `//`
/// comments, anything else: a warning) are skipped; an unknown place, an unknown item, an item
/// written twice, a sixth bottom button are left out with a warning.
pub fn parse_with(text: &str, vocabulary: &Vocabulary) -> Layout {
    static CALL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^#([A-Za-z][A-Za-z0-9]*)\((.*)\)$").expect("valid pattern"));
    let mut out = Layout::default();
    for (i, raw) in text.split('\n').enumerate() {
        let line = raw.trim();
        let number = i + 1;
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let Some(m) = CALL.captures(line) else {
            out.warnings.push(format!("line {number}: no call"));
            continue;
        };
        let name = &m[1];
        match vocabulary.get(name) {
            None => out
                .warnings
                .push(format!("line {number}: no place “{name}”")),
            Some(_) if out.place(name).is_some() => {
                out.warnings.push(format!("line {number}: a second {name}"));
            }
            Some(known) => {
                let place = read_call(name, &m[2], known, number, &mut out.warnings);
                out.places.push(place);
            }
        }
    }
    out
}

/// The text of `layout` (one call a line, items joined by ", "): `parse(print(l))` gives `l`'s
/// places.
pub fn print(layout: &Layout) -> String {
    layout
        .places
        .iter()
        .map(|p| format!("#{}({})\n", p.name, p.items.join(", ")))
        .collect()
}

/// The text of the first ```` ```brulion-layout ```` block of a note ("" none, or never closed).
pub fn block_of(note: &str) -> String {
    static OPEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[ \t]*(```|~~~)[ \t]*brulion-layout[ \t]*$").expect("valid pattern")
    });
    let note = note.replace('\r', "");
    let lines: Vec<&str> = note.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let Some(m) = OPEN.captures(line) else {
            continue;
        };
        let fence = &m[1];
        let mut body = String::new();
        for next in &lines[i + 1..] {
            if next.trim() == fence {
                return body;
            }
            body.push_str(next);
            body.push('\n');
        }
        return String::new(); // (never closed)
    }
    String::new()
}

/// The items of `place` shown, in order, without groups and hidden ones; `fallback` when the
/// layout does not write the place.
pub fn shown(layout: &Layout, place: &str, fallback: &[String]) -> Vec<String> {
    match layout.place(place) {
        None => fallback.to_vec(),
        Some(p) => p
            .items
            .iter()
            .filter(|i| *i != "|" && !i.starts_with('-'))
            .cloned()
            .collect(),
    }
}
