//! Port of `tests/core/markdown/tst_markdown_notemode.cpp`: note modes — names, the `brulion`
//! frontmatter key, the content heuristic, resolution order and the pure key edit (byte
//! preservation, round trips, malformed frontmatter). Carries every function: names, parseName,
//! frontmatterKey, heuristic, heuristicLargeNote, resolve, resolveSanitisesConfig (as a type-level
//! note: Rust's `NoteMode` has no invalid values), setKey, roundTrip, malformedFrontmatterIsSafe,
//! flowValueClosingAtColumnZero, indentedRootMapping, neverASecondKey,
//! nonMappingFrontmatterIsLeftAlone, choiceForNewNote.

use jiff::tz::TimeZone;

use brulion_markdown::{
    BlockKind, NOTE_MODE_KEY, NoteMode, NoteModeSource, ResolvedNoteMode, Value, VariantMap,
    VaultConfig, find_frontmatter, frontmatter_note_mode, heuristic_note_mode, note_mode_name,
    parse_frontmatter, parse_note, parse_note_mode, resolve_note_mode, set_note_mode_key,
    with_note_mode_choice,
};

const OUTLINE: Option<NoteMode> = Some(NoteMode::Outline);
const DOCUMENT: Option<NoteMode> = Some(NoteMode::Document);
const NONE: Option<NoteMode> = None;

/// A Logseq page: page properties, bullets with children, properties, markers, block refs.
const LOGSEQ_PAGE: &str = "title:: Remont mieszkania\n\
tags:: projekt, dom\n\
\n\
- Plan prac na jesień\n  collapsed:: true\n\t- Łazienka: płytki, fugi\n\t- Kuchnia\n\
- TODO Kupić farbę\n  SCHEDULED: <2026-10-20 Tue>\n\
- Notatka ((64f1a2b3-0000-4000-8000-000000000001))\n";

/// An Obsidian note: frontmatter, headings, paragraphs, a short task list, a callout, a table.
const OBSIDIAN_NOTE: &str = "---\ntags: [projekt]\naliases: [Remont]\n---\n# Remont mieszkania\n\n\
Plan prac na jesień. Zaczynamy od łazienki, potem kuchnia.\n\n## Zadania\n\n\
- [ ] Kupić płytki 📅 2026-10-20\n- [ ] Zamówić hydraulika\n\n\
> [!tip] Pamiętaj\n> Zmierzyć ściany przed zakupem.\n\n\
| Pokój | Koszt |\n|---|---|\n| Łazienka | 5000 |\n";

fn repeated(line: &str, n: usize) -> String {
    (0..n)
        .map(|i| line.replace("%1", &(i + 1).to_string()))
        .collect()
}

fn crlf(s: &str) -> String {
    s.replace('\n', "\r\n")
}

/// Resolution step 3 computed from parse_note exactly as the spec words it.
fn spec_heuristic(content: &str) -> Option<NoteMode> {
    let note = parse_note(
        "Strona.md",
        content,
        &VaultConfig::default(),
        &TimeZone::UTC,
    );
    let mut blocks = 0;
    let mut lists = 0;
    for b in &note.blocks {
        if b.parent.is_some() || b.kind == BlockKind::Frontmatter {
            continue;
        }
        blocks += 1;
        if b.kind == BlockKind::ListItem {
            lists += 1;
        }
    }
    if blocks < 2 {
        return None;
    }
    let share = f64::from(lists) / f64::from(blocks);
    if share >= 0.7 {
        Some(NoteMode::Outline)
    } else if share <= 0.3 {
        Some(NoteMode::Document)
    } else {
        None
    }
}

/// The note without its frontmatter block (and without a BOM).
fn body_of(content: &str) -> &str {
    if let Some(fm) = find_frontmatter(content) {
        return &content[fm.body_start..];
    }
    content.strip_prefix('\u{feff}').unwrap_or(content)
}

/// The frontmatter mapping without the mode key.
fn other_keys(content: &str) -> VariantMap {
    let mut data = parse_frontmatter(content).data;
    data.remove("brulion");
    data
}

fn config(journal_mode: NoteMode, page_mode: NoteMode) -> VaultConfig {
    VaultConfig {
        journal_mode,
        page_mode,
        ..VaultConfig::default()
    }
}

#[test]
fn names() {
    assert_eq!(NOTE_MODE_KEY, "brulion");
    assert_eq!(note_mode_name(NoteMode::Outline), "outline");
    assert_eq!(note_mode_name(NoteMode::Document), "document");
    for m in [NoteMode::Outline, NoteMode::Document] {
        assert_eq!(parse_note_mode(note_mode_name(m)), Some(m));
    }
    // The VaultConfig defaults of the spec.
    let config = VaultConfig::default();
    assert_eq!(config.journal_mode, NoteMode::Outline);
    assert_eq!(config.page_mode, NoteMode::Document);
}

#[test]
fn parse_name() {
    let rows = [
        ("outline", "outline", OUTLINE),
        ("document", "document", DOCUMENT),
        ("upper case", "OUTLINE", OUTLINE),
        ("capitalised", "Document", DOCUMENT),
        ("spaces", "  document\t", DOCUMENT),
        ("empty", "", NONE),
        ("blank", "   ", NONE),
        ("plural", "outlines", NONE),
        ("prefix", "doc", NONE),
        ("polish dokument", "dokument", NONE),
        ("polish konspekt", "konspekt", NONE),
        ("inner space", "out line", NONE),
        ("kanban", "board", NONE),
    ];
    for (row, name, expected) in rows {
        assert_eq!(parse_note_mode(name), expected, "row {row}");
    }
}

#[test]
fn frontmatter_key() {
    let rows = [
        ("no frontmatter", "# Tytuł\n\nTreść\n", NONE),
        ("empty", "", NONE),
        ("other keys", "---\ntitle: Dom\n---\n", NONE),
        ("document", "---\nbrulion: document\n---\nTreść\n", DOCUMENT),
        (
            "outline",
            "---\ntitle: Łódź\nbrulion: outline\n---\n",
            OUTLINE,
        ),
        ("double quoted", "---\nbrulion: \"outline\"\n---\n", OUTLINE),
        ("single quoted", "---\nbrulion: 'document'\n---\n", DOCUMENT),
        (
            "upper case value",
            "---\nbrulion: DOCUMENT\n---\n",
            DOCUMENT,
        ),
        (
            "comment after value",
            "---\nbrulion: outline # wybrane ręcznie\n---\n",
            OUTLINE,
        ),
        ("quoted key", "---\n\"brulion\": document\n---\n", DOCUMENT),
        ("crlf", "---\r\nbrulion: outline\r\n---\r\n- a\r\n", OUTLINE),
        ("bom", "\u{feff}---\nbrulion: document\n---\n", DOCUMENT),
        ("dots close", "---\nbrulion: outline\n...\n", OUTLINE),
        ("unknown value", "---\nbrulion: kanban\n---\n", NONE),
        ("polish value", "---\nbrulion: dokument\n---\n", NONE),
        ("bool value", "---\nbrulion: true\n---\n", NONE),
        ("number value", "---\nbrulion: 1\n---\n", NONE),
        ("null value", "---\nbrulion:\n---\n", NONE),
        ("list value", "---\nbrulion: [document]\n---\n", NONE),
        ("map value", "---\nbrulion:\n  mode: document\n---\n", NONE),
        ("key case matters", "---\nBrulion: document\n---\n", NONE),
        ("nested key", "---\nmeta:\n  brulion: document\n---\n", NONE),
        (
            "duplicate: last wins",
            "---\nbrulion: document\nbrulion: outline\n---\n",
            OUTLINE,
        ),
        ("in the body", "# Tytuł\n\nbrulion: document\n", NONE),
        ("unclosed", "---\nbrulion: document\n", NONE),
        ("not at the start", "\n---\nbrulion: document\n---\n", NONE),
        ("logseq property", "brulion:: document\n\n- a\n", NONE),
    ];
    for (row, content, expected) in rows {
        assert_eq!(frontmatter_note_mode(content), expected, "row {row}");
    }
}

#[test]
fn heuristic() {
    let rows: Vec<(&str, String, Option<NoteMode>)> = vec![
        ("empty", "".into(), NONE),
        ("blank lines", "\n\n  \n\t\n".into(), NONE),
        ("frontmatter only", "---\ntitle: x\n---\n".into(), NONE),
        ("one paragraph", "Zażółć gęślą jaźń.\n".into(), NONE),
        (
            "one item with children",
            "- a\n  - b\n  - c\n  - d\n".into(),
            NONE,
        ),
        ("two items", "- a\n- b\n".into(), OUTLINE),
        (
            "two paragraphs",
            "Pierwszy akapit.\n\nDrugi akapit.\n".into(),
            DOCUMENT,
        ),
        ("logseq page", LOGSEQ_PAGE.into(), OUTLINE),
        ("logseq crlf", crlf(LOGSEQ_PAGE), OUTLINE),
        ("logseq bom", format!("\u{feff}{LOGSEQ_PAGE}"), OUTLINE),
        ("obsidian note", OBSIDIAN_NOTE.into(), DOCUMENT),
        ("obsidian crlf", crlf(OBSIDIAN_NOTE), DOCUMENT),
        (
            "exactly 70 %",
            repeated("- punkt %1\n", 7) + &repeated("\nAkapit %1\n", 3),
            OUTLINE,
        ),
        ("two of three", "- a\n- b\n\nAkapit\n".into(), NONE),
        (
            "exactly 30 %",
            repeated("- punkt %1\n", 3) + &repeated("\nAkapit %1\n", 7),
            DOCUMENT,
        ),
        ("one of three", "- a\n\nAkapit\n\nDrugi\n".into(), NONE),
        (
            "half: heading is not a list",
            "# Nagłówek\n- punkt\n".into(),
            NONE,
        ),
        (
            "headings are not lists",
            "# A\n## B\n### C\n- x\n".into(),
            DOCUMENT,
        ),
        (
            "children are not counted",
            "- a\n  - b\n  - c\n  - d\n  - e\n\nAkapit\n".into(),
            NONE,
        ),
        (
            "numbered, tasks, markers",
            "1. a\n2. b\n- [ ] c\n* d\n+ e\n".into(),
            OUTLINE,
        ),
        (
            "code table quote rule html",
            "```\nkod\n```\n\n| a |\n|---|\n| 1 |\n\n> cytat\n\n---\n\n<div>x</div>\n".into(),
            DOCUMENT,
        ),
        (
            "calc and query blocks",
            "```calc\n2 + 2\n```\n\n```query\ntype:tasks\n```\n".into(),
            DOCUMENT,
        ),
        (
            "lists inside a callout",
            "> [!note] Notatka\n> - jeden\n> - dwa\n\nAkapit\n".into(),
            DOCUMENT,
        ),
        (
            "page properties excluded",
            "alias:: Dom\ntags:: x\n\n- a\n- b\n".into(),
            OUTLINE,
        ),
        (
            "page properties and one block",
            "alias:: Dom\n\nAkapit\n".into(),
            NONE,
        ),
        (
            "frontmatter excluded",
            "---\na: 1\nb: 2\n---\n- a\n".into(),
            NONE,
        ),
        (
            "frontmatter and two items",
            "---\na: 1\n---\n- a\n- b\n".into(),
            OUTLINE,
        ),
        (
            "obsidian shopping list",
            "# Lista zakupów\n\n- mleko\n- chleb\n- masło\n- jajka\n- ser\n".into(),
            OUTLINE,
        ),
        (
            "journal-like obsidian day",
            "## Rano\n\nKawa i plan dnia.\n\n## Wieczór\n\n- spacer\n".into(),
            DOCUMENT,
        ),
    ];
    for (row, content, expected) in rows {
        assert_eq!(heuristic_note_mode(&content), expected, "row {row}");
        // The spec's wording, via parse_note.
        assert_eq!(spec_heuristic(&content), expected, "row {row} (spec)");
    }
}

#[test]
fn heuristic_large_note() {
    let big = repeated("- punkt %1 z ąćęłńóśźż\n  - dziecko\n", 20000);
    assert_eq!(heuristic_note_mode(&big), OUTLINE);
    assert_eq!(
        resolve_note_mode(&big, false, &VaultConfig::default()).mode,
        NoteMode::Outline
    );
}

#[test]
fn resolve() {
    use NoteMode::{Document as D, Outline as O};
    use NoteModeSource::{
        Frontmatter as FM, Heuristic as HE, JournalDefault as JD, PageDefault as PD,
    };
    let doc_key = "---\nbrulion: document\n---\n";
    let out_key = "---\nbrulion: outline\n---\n";
    let rows: Vec<(
        &str,
        String,
        bool,
        NoteMode,
        NoteMode,
        NoteMode,
        NoteModeSource,
    )> = vec![
        (
            "key beats journal default",
            format!("{doc_key}- a\n- b\n"),
            true,
            O,
            D,
            D,
            FM,
        ),
        (
            "key beats heuristic",
            format!("{out_key}# H\n\nAkapit\n\nDrugi\n"),
            false,
            O,
            D,
            O,
            FM,
        ),
        ("key beats page default", out_key.into(), false, O, D, O, FM),
        (
            "bom crlf key",
            "\u{feff}---\r\nbrulion: OUTLINE\r\n---\r\nTekst\r\n".into(),
            false,
            O,
            D,
            O,
            FM,
        ),
        (
            "invalid key, journal",
            "---\nbrulion: kanban\n---\n# H\n\nAkapit\n".into(),
            true,
            O,
            D,
            O,
            JD,
        ),
        (
            "invalid key, heuristic",
            "---\nbrulion: 42\n---\n- a\n- b\n".into(),
            false,
            O,
            D,
            O,
            HE,
        ),
        (
            "journal default",
            "- rano\n- wieczór\n".into(),
            true,
            O,
            D,
            O,
            JD,
        ),
        (
            "journal configured as document",
            "- rano\n".into(),
            true,
            D,
            D,
            D,
            JD,
        ),
        (
            "journal ignores heuristic",
            OBSIDIAN_NOTE.into(),
            true,
            O,
            D,
            O,
            JD,
        ),
        ("empty journal", "".into(), true, O, O, O, JD),
        ("logseq page", LOGSEQ_PAGE.into(), false, O, D, O, HE),
        ("obsidian page", OBSIDIAN_NOTE.into(), false, O, D, D, HE),
        (
            "heuristic beats page default",
            OBSIDIAN_NOTE.into(),
            false,
            O,
            O,
            D,
            HE,
        ),
        ("empty page", "".into(), false, O, D, D, PD),
        ("empty page, outline default", "".into(), false, D, O, O, PD),
        (
            "single block",
            "- jedyny punkt\n".into(),
            false,
            O,
            D,
            D,
            PD,
        ),
        ("mixed", "# Nagłówek\n- punkt\n".into(), false, O, O, O, PD),
        (
            "frontmatter only",
            "---\ntitle: Żółw\n---\n".into(),
            false,
            O,
            D,
            D,
            PD,
        ),
    ];
    for (row, content, journal, journal_mode, page_mode, mode, source) in rows {
        let r = resolve_note_mode(&content, journal, &config(journal_mode, page_mode));
        assert_eq!(r.mode, mode, "row {row}");
        assert_eq!(r.source, source, "row {row}");
        assert_eq!(r.is_explicit(), source == FM, "row {row}");
        assert_eq!(r, ResolvedNoteMode { mode, source }, "row {row}");
    }
}

/// `resolveSanitisesConfig`: the C++ maps out-of-range `NoteMode` values of the config to the
/// defaults. A Rust `NoteMode` cannot hold such a value; the defaults themselves are checked.
#[test]
fn resolve_sanitises_config() {
    let config = VaultConfig::default();
    assert_eq!(resolve_note_mode("", true, &config).mode, NoteMode::Outline);
    assert_eq!(
        resolve_note_mode("", false, &config).mode,
        NoteMode::Document
    );
}

fn set_key_rows() -> Vec<(&'static str, String, Option<NoteMode>, String)> {
    let r = |name: &'static str, content: &str, mode: Option<NoteMode>, expected: &str| {
        (name, content.to_string(), mode, expected.to_string())
    };
    vec![
        // A note without frontmatter gets one.
        r(
            "no frontmatter",
            "# Tytuł\n\nZażółć gęślą jaźń.\n",
            DOCUMENT,
            "---\nbrulion: document\n---\n# Tytuł\n\nZażółć gęślą jaźń.\n",
        ),
        r("empty note", "", OUTLINE, "---\nbrulion: outline\n---\n"),
        r(
            "crlf note",
            "- a\r\n- b\r\n",
            DOCUMENT,
            "---\r\nbrulion: document\r\n---\r\n- a\r\n- b\r\n",
        ),
        r(
            "lone cr note",
            "a\rb",
            OUTLINE,
            "---\rbrulion: outline\r---\ra\rb",
        ),
        r(
            "bom note",
            "\u{feff}Treść",
            DOCUMENT,
            "\u{feff}---\nbrulion: document\n---\nTreść",
        ),
        r(
            "no final newline",
            "x",
            DOCUMENT,
            "---\nbrulion: document\n---\nx",
        ),
        r(
            "unclosed dashes",
            "---\nżółw\n",
            DOCUMENT,
            "---\nbrulion: document\n---\n---\nżółw\n",
        ),
        r(
            "logseq page properties",
            "title:: Dom\n\n- a\n",
            OUTLINE,
            "---\nbrulion: outline\n---\ntitle:: Dom\n\n- a\n",
        ),
        // Frontmatter without the key: a new last entry, everything else untouched.
        r(
            "append",
            "---\ntitle: Dom\ntags: [a, b]\n---\nBody\n",
            OUTLINE,
            "---\ntitle: Dom\ntags: [a, b]\nbrulion: outline\n---\nBody\n",
        ),
        r(
            "comments and formatting kept",
            "---\n# komentarz\ntitle:   \"Łódź\"   # tytuł\n\nlista:\n  - x\n  -   y\n---\n# H\n",
            DOCUMENT,
            "---\n# komentarz\ntitle:   \"Łódź\"   # tytuł\n\nlista:\n  - x\n  -   y\nbrulion: document\n---\n# H\n",
        ),
        r(
            "crlf append",
            "---\r\ntitle: Ćma\r\n---\r\n",
            OUTLINE,
            "---\r\ntitle: Ćma\r\nbrulion: outline\r\n---\r\n",
        ),
        r(
            "mixed line endings",
            "---\ntitle: a\r\n---\nx\n",
            DOCUMENT,
            "---\ntitle: a\r\nbrulion: document\r\n---\nx\n",
        ),
        r(
            "dots and trailing spaces",
            "--- \na: 1\n... \nBody",
            DOCUMENT,
            "--- \na: 1\nbrulion: document\n... \nBody",
        ),
        r(
            "frontmatter at the end",
            "---\na: 1\n---",
            OUTLINE,
            "---\na: 1\nbrulion: outline\n---",
        ),
        r(
            "empty frontmatter",
            "---\n---\nBody",
            DOCUMENT,
            "---\nbrulion: document\n---\nBody",
        ),
        r(
            "bom frontmatter",
            "\u{feff}---\ntags: x\n---\n",
            OUTLINE,
            "\u{feff}---\ntags: x\nbrulion: outline\n---\n",
        ),
        r(
            "other spelling is another key",
            "---\nBrulion: outline\n---\n",
            DOCUMENT,
            "---\nBrulion: outline\nbrulion: document\n---\n",
        ),
        r(
            "nested key untouched",
            "---\nmeta:\n  brulion: outline\n---\n",
            DOCUMENT,
            "---\nmeta:\n  brulion: outline\nbrulion: document\n---\n",
        ),
        r(
            "block scalar untouched",
            "---\nopis: |\n  brulion: outline\n---\n",
            OUTLINE,
            "---\nopis: |\n  brulion: outline\nbrulion: outline\n---\n",
        ),
        // An existing entry is replaced in place.
        r(
            "replace in place",
            "---\nbrulion: outline\ntitle: x\n---\n- a\n",
            DOCUMENT,
            "---\nbrulion: document\ntitle: x\n---\n- a\n",
        ),
        r(
            "replace with comment",
            "---\na: 1\nbrulion: outline # stare\nb: 2\n---\n",
            DOCUMENT,
            "---\na: 1\nbrulion: document\nb: 2\n---\n",
        ),
        r(
            "replace invalid value",
            "---\nbrulion: kanban\n---\n",
            OUTLINE,
            "---\nbrulion: outline\n---\n",
        ),
        r(
            "replace null",
            "---\nbrulion:\n---\n",
            DOCUMENT,
            "---\nbrulion: document\n---\n",
        ),
        r(
            "replace quoted key",
            "---\n\"brulion\": outline\n---\n",
            DOCUMENT,
            "---\nbrulion: document\n---\n",
        ),
        r(
            "replace spaced key",
            "---\nbrulion : outline\n---\n",
            DOCUMENT,
            "---\nbrulion: document\n---\n",
        ),
        r(
            "duplicates dropped",
            "---\nbrulion: outline\na: 1\nbrulion: kanban\n---\n",
            DOCUMENT,
            "---\nbrulion: document\na: 1\n---\n",
        ),
        r(
            "nested entry",
            "---\nbrulion:\n  mode: outline\n  extra: [1, 2]\ntitle: T\n---\n",
            DOCUMENT,
            "---\nbrulion: document\ntitle: T\n---\n",
        ),
        r(
            "sequence entry",
            "---\nbrulion:\n- a\n- b\ntitle: T\n---\n",
            OUTLINE,
            "---\nbrulion: outline\ntitle: T\n---\n",
        ),
        r(
            "blank lines in entry",
            "---\nbrulion:\n  a: 1\n\n  b: 2\n\nc: 3\n---\n",
            DOCUMENT,
            "---\nbrulion: document\n\nc: 3\n---\n",
        ),
        r(
            "crlf replace",
            "---\r\nbrulion: outline\r\n---\r\nTreść\r\n",
            DOCUMENT,
            "---\r\nbrulion: document\r\n---\r\nTreść\r\n",
        ),
        // Already that mode: unchanged (comment, quotes and case kept).
        r(
            "same value",
            "---\nbrulion: Document   # wybrane\n---\nx\n",
            DOCUMENT,
            "---\nbrulion: Document   # wybrane\n---\nx\n",
        ),
        r(
            "same quoted value",
            "---\nbrulion: \"outline\"\n---\n",
            OUTLINE,
            "---\nbrulion: \"outline\"\n---\n",
        ),
        // Removing.
        r("remove: no frontmatter", "# a\n", NONE, "# a\n"),
        r("remove: empty", "", NONE, ""),
        r(
            "remove: no key",
            "---\ntitle: x\n---\nBody\n",
            NONE,
            "---\ntitle: x\n---\nBody\n",
        ),
        r(
            "remove: only the key",
            "---\nbrulion: outline\n---\nBody\n",
            NONE,
            "Body\n",
        ),
        r(
            "remove: key and blank lines",
            "---\n\nbrulion: document\n \n---\n# H\n",
            NONE,
            "# H\n",
        ),
        r(
            "remove: bom kept",
            "\u{feff}---\nbrulion: outline\n---\nŻ",
            NONE,
            "\u{feff}Ż",
        ),
        r("remove: no body", "---\nbrulion: document\n---", NONE, ""),
        r(
            "remove: comment kept",
            "---\n# komentarz\nbrulion: outline\n---\nx",
            NONE,
            "---\n# komentarz\n---\nx",
        ),
        r(
            "remove: among others",
            "---\ntitle: Łąka\nbrulion: document\ntags: [a]\n---\nx\n",
            NONE,
            "---\ntitle: Łąka\ntags: [a]\n---\nx\n",
        ),
        r(
            "remove: duplicates",
            "---\nbrulion: a\nx: 1\nbrulion: outline\n---\n",
            NONE,
            "---\nx: 1\n---\n",
        ),
        r(
            "remove: crlf",
            "---\r\nbrulion: outline\r\ntitle: T\r\n---\r\nB\r\n",
            NONE,
            "---\r\ntitle: T\r\n---\r\nB\r\n",
        ),
        r(
            "remove: nested entry",
            "---\nbrulion:\n  mode: x\na: 1\n---\n",
            NONE,
            "---\na: 1\n---\n",
        ),
        r(
            "remove: invalid value",
            "---\nbrulion: kanban\nb: 1\n---\n",
            NONE,
            "---\nb: 1\n---\n",
        ),
        r(
            "remove: other spelling kept",
            "---\nBrulion: outline\n---\n",
            NONE,
            "---\nBrulion: outline\n---\n",
        ),
        // The body would become frontmatter if the emptied block went: keep an empty block.
        r(
            "remove: body starts with dashes block",
            "---\nbrulion: outline\n---\n---\ntitle: x\n---\nbody\n",
            NONE,
            "---\n---\n---\ntitle: x\n---\nbody\n",
        ),
        r(
            "remove: body starts with unclosed dashes",
            "---\nbrulion: outline\n---\n---\nżółw\n",
            NONE,
            "---\nżółw\n",
        ),
    ]
}

#[test]
fn set_key() {
    for (row, content, mode, expected) in set_key_rows() {
        let out = set_note_mode_key(&content, mode);
        assert_eq!(out, expected, "row {row}");
        assert_eq!(frontmatter_note_mode(&out), mode, "row {row}");
        assert_eq!(body_of(&out), body_of(&content), "row {row}");
        assert_eq!(other_keys(&out), other_keys(&content), "row {row}");
        assert_eq!(set_note_mode_key(&out, mode), out, "row {row}: idempotent");
    }
}

#[test]
fn round_trip() {
    let mut rows: Vec<(String, String, String)> = Vec::new();
    let same: Vec<String> = vec![
        "".into(),
        "Zażółć gęślą jaźń".into(),
        "# Tytuł\r\n\r\n- a\r\n".into(),
        "\u{feff}- a\n".into(),
        "a\rb\r".into(),
        "---\ntitle: Dom\n---\nBody".into(),
        "---\r\ntags: [a, b]\r\n# c\r\n---\r\n".into(),
        "\u{feff}--- \na: 1\n...\n".into(),
        "---\nopis: >\n  zażółć\n  gęślą\n---\n".into(),
        "---\ntitle: a\r\n---\nx\n".into(),
        "title:: Logseq\n\n- a\n".into(),
        "---\nunclosed\n".into(),
        LOGSEQ_PAGE.into(),
        OBSIDIAN_NOTE.into(),
        crlf(OBSIDIAN_NOTE),
    ];
    for (i, s) in same.into_iter().enumerate() {
        rows.push((format!("unchanged {}", i + 1), s.clone(), s));
    }
    // Exceptions: an existing key is gone afterwards, an empty block goes with it.
    rows.push((
        "key".into(),
        "---\nbrulion: outline\ntitle: x\n---\n- a\n".into(),
        "---\ntitle: x\n---\n- a\n".into(),
    ));
    rows.push((
        "empty frontmatter".into(),
        "---\n---\nBody\n".into(),
        "Body\n".into(),
    ));
    for (row, content, restored) in rows {
        for m in [NoteMode::Outline, NoteMode::Document] {
            let other = if m == NoteMode::Outline {
                NoteMode::Document
            } else {
                NoteMode::Outline
            };
            let set = set_note_mode_key(&content, Some(m));
            assert_eq!(frontmatter_note_mode(&set), Some(m), "row {row}");
            assert_eq!(
                resolve_note_mode(&set, true, &VaultConfig::default()).mode,
                m,
                "row {row}"
            );
            assert_eq!(body_of(&set), body_of(&content), "row {row}");
            assert_eq!(other_keys(&set), other_keys(&content), "row {row}");
            assert_eq!(set_note_mode_key(&set, Some(m)), set, "row {row}");
            // Toggling back and forth ends where a single choice would.
            assert_eq!(
                set_note_mode_key(&set_note_mode_key(&content, Some(other)), Some(m)),
                set,
                "row {row}"
            );
            assert_eq!(set_note_mode_key(&set, None), restored, "row {row}");
            assert_eq!(
                set_note_mode_key(&set_note_mode_key(&set, Some(other)), None),
                restored,
                "row {row}"
            );
        }
    }
}

#[test]
fn malformed_frontmatter_is_safe() {
    let rows = [
        // A flow mapping spanning lines: its second line looks like a top-level key.
        (
            "flow mapping",
            "---\nmeta: {a: 1,\nbrulion: x}\ntitle: T\n---\nTreść\n",
        ),
        ("flow sequence", "---\ntags: [a,\nbrulion: b]\n---\nTreść\n"),
        ("root sequence", "---\n- a\n- b\n---\nTreść\n"),
        ("plain text", "---\nto nie jest yaml\n---\nTreść\n"),
        (
            "unterminated quote",
            "---\ntitle: \"Łódź\nbrulion: outline\n---\nTreść\n",
        ),
        ("tabs", "---\n\tbrulion: outline\nx:\t1\n---\n"),
        ("only dashes", "---\n---\n---\n"),
    ];
    // Whatever the YAML, an edit either succeeds without touching anything else or leaves the
    // note unchanged.
    for (row, content) in rows {
        for mode in [OUTLINE, DOCUMENT, NONE] {
            let out = set_note_mode_key(content, mode);
            if out == content {
                continue;
            }
            assert_eq!(frontmatter_note_mode(&out), mode, "row {row}");
            assert_eq!(body_of(&out), body_of(content), "row {row}");
            assert_eq!(other_keys(&out), other_keys(content), "row {row}");
        }
    }
}

#[test]
fn flow_value_closing_at_column_zero() {
    // A flow collection may close at the key's indentation: the bracket belongs to the entry.
    let src = "---\nbrulion: {tryb: outline,\n}\ntitle: Żółw\n---\nTreść\n";
    let data = parse_frontmatter(src).data;
    let Some(Value::Map(m)) = data.get("brulion") else {
        panic!("brulion is no map: {data:?}");
    };
    assert_eq!(m.get("tryb"), Some(&Value::String("outline".into())));
    assert_eq!(
        set_note_mode_key(src, DOCUMENT),
        "---\nbrulion: document\ntitle: Żółw\n---\nTreść\n"
    );
    assert_eq!(
        set_note_mode_key(src, NONE),
        "---\ntitle: Żółw\n---\nTreść\n"
    );
}

#[test]
fn indented_root_mapping() {
    // The key the parser reads from an indented mapping is not on a column-0 line: the note
    // stays unchanged.
    let src = "---\n  brulion: outline\n  title: x\n---\nTreść\n";
    assert_eq!(frontmatter_note_mode(src), OUTLINE);
    assert_eq!(set_note_mode_key(src, DOCUMENT), src);
    assert_eq!(set_note_mode_key(src, OUTLINE), src);
    assert_eq!(set_note_mode_key(src, NONE), src);
}

#[test]
fn never_a_second_key() {
    let rows = [
        (
            "indented root",
            "---\n  brulion: outline\n  title: x\n---\nTreść\n",
        ),
        ("tab indented key", "---\n\tbrulion: outline\nx:\t1\n---\n"),
        (
            "crlf, indented",
            "---\r\n   brulion: document\r\n   tags: [a]\r\n---\r\n",
        ),
        (
            "existing key",
            "---\nbrulion: outline\ntitle: Łódź\n---\n- a\n",
        ),
        (
            "duplicates",
            "---\nbrulion: outline\na: 1\nbrulion: kanban\n---\n",
        ),
    ];
    // Whatever the frontmatter, an edit leaves at most one line naming the key.
    for (row, content) in rows {
        for m in [NoteMode::Outline, NoteMode::Document] {
            let out = set_note_mode_key(content, Some(m));
            let fm = find_frontmatter(&out).unwrap_or_else(|| panic!("row {row}: no frontmatter"));
            let key_lines = fm
                .yaml
                .split('\n')
                .filter(|l| l.trim().starts_with("brulion"))
                .count();
            assert!(key_lines <= 1, "row {row}: {out}");
            if out != content {
                assert_eq!(frontmatter_note_mode(&out), Some(m), "row {row}");
                assert_eq!(body_of(&out), body_of(content), "row {row}");
                assert_eq!(other_keys(&out), other_keys(content), "row {row}");
            }
        }
    }
}

#[test]
fn non_mapping_frontmatter_is_left_alone() {
    let rows = [
        (
            "rule at the top",
            "---\n\nWstęp do notatki — zażółć gęślą jaźń.\n\n---\n\nDalej zwykły tekst.\n",
        ),
        ("rule at the top, crlf", "---\r\nWstęp\r\n---\r\nTreść\r\n"),
        ("plain text", "---\nto nie jest yaml\n---\nTreść\n"),
        ("plain text and comment", "---\n# komentarz\nżółw\n---\n"),
        ("root sequence", "---\n- a\n- b\n---\nTreść\n"),
        ("root scalar", "---\n\"tylko napis\"\n---\nTreść\n"),
        ("root flow mapping", "---\n{}\n---\nTreść\n"),
        ("root flow sequence", "---\n[a, b]\n---\nTreść\n"),
        ("code fence at the top", "---\n```\nkod\n```\n---\n"),
    ];
    for (row, content) in rows {
        assert!(find_frontmatter(content).is_some(), "row {row}");
        for mode in [OUTLINE, DOCUMENT, NONE] {
            assert_eq!(set_note_mode_key(content, mode), content, "row {row}");
        }
    }
    // An empty block or one with only comments is a mapping without keys: the key goes in.
    assert_eq!(
        set_note_mode_key("---\n# tylko komentarz\n\n---\nTreść\n", OUTLINE),
        "---\n# tylko komentarz\n\nbrulion: outline\n---\nTreść\n"
    );
    assert_eq!(
        set_note_mode_key("---\n\n---\n", DOCUMENT),
        "---\n\nbrulion: document\n---\n"
    );
}

#[test]
fn choice_for_new_note() {
    use NoteMode::{Document as D, Outline as O};
    let rows: [(&str, &str, bool, NoteMode, NoteMode, &str); 10] = [
        ("default document chosen", "", false, D, D, ""),
        (
            "outline chosen",
            "",
            false,
            D,
            O,
            "---\nbrulion: outline\n---\n",
        ),
        ("outline is the default", "", false, O, O, ""),
        (
            "document against outline default",
            "# Żółw\n",
            false,
            O,
            D,
            "---\nbrulion: document\n---\n# Żółw\n",
        ),
        ("template decides", "- a\n- b\n", false, D, O, "- a\n- b\n"),
        (
            "template overruled",
            "- a\n- b\n",
            false,
            D,
            D,
            "---\nbrulion: document\n---\n- a\n- b\n",
        ),
        ("journal outline", "## Plan\n", true, D, O, "## Plan\n"),
        (
            "journal document",
            "## Plan\n",
            true,
            D,
            D,
            "---\nbrulion: document\n---\n## Plan\n",
        ),
        (
            "template key replaced",
            "---\nbrulion: outline\ntags: dziennik\n---\n",
            false,
            D,
            D,
            "---\nbrulion: document\ntags: dziennik\n---\n",
        ),
        (
            "template key kept",
            "---\nbrulion: outline\n---\n",
            false,
            D,
            O,
            "---\nbrulion: outline\n---\n",
        ),
    ];
    for (row, content, journal, page_mode, chosen, expected) in rows {
        let config = VaultConfig {
            page_mode,
            ..VaultConfig::default()
        };
        let out = with_note_mode_choice(content, chosen, journal, &config);
        assert_eq!(out, expected, "row {row}");
        assert_eq!(
            resolve_note_mode(&out, journal, &config).mode,
            chosen,
            "row {row}"
        );
    }
}
