//! `tests/core/markdown/tst_markdown_taskdeps.cpp`: `parse` (🆔 / ⛔ read into a parsed task).
//! The file's other functions (validIds, generate, setId, dependencies, progress) are in
//! `taskdeps.rs`.

use brulion_markdown::{VaultConfig, parse_note};
use jiff::tz::TimeZone;

#[test]
fn parse() {
    let rows: &[(&str, &str, &str, &[&str], &str)] = &[
        (
            "obsidian order",
            "- [ ] Zadzwonić do Łukasza 🆔 abc123 ⛔ def456 ⏫ 📅 2026-11-05",
            "abc123",
            &["def456"],
            "Zadzwonić do Łukasza",
        ),
        (
            "comma list with blanks",
            "- [ ] a ⛔ x1, y_2 ,z-3",
            "",
            &["x1", "y_2", "z-3"],
            "a",
        ),
        (
            "two tokens, duplicates once",
            "- [ ] a ⛔ x ⛔ y,x",
            "",
            &["x", "y"],
            "a",
        ),
        ("first id wins", "- [ ] a 🆔 one 🆔 two", "one", &[], "a"),
        ("variation selector", "- [ ] a ⛔️ x", "", &["x"], "a"),
        (
            "odd characters end the id",
            "- [ ] a 🆔 zadanie-ąę",
            "zadanie-",
            &[],
            "aąę",
        ),
        ("no id after the emoji", "- [ ] a ⛔ ,x", "", &[], "a ⛔ ,x"),
        ("in code", "- [ ] a `🆔 abc`", "", &[], "a `🆔 abc`"),
        ("logseq", "- TODO zadanie 🆔 L1", "L1", &[], "zadanie"),
        ("case kept", "- [ ] a 🆔 AbC ⛔ aBc", "AbC", &["aBc"], "a"),
    ];
    for &(name, line, id, depends_on, text) in rows {
        let note = parse_note("a.md", line, &VaultConfig::default(), &TimeZone::UTC);
        assert_eq!(note.tasks.len(), 1, "{name}");
        assert_eq!(note.tasks[0].id, id, "{name}");
        assert_eq!(note.tasks[0].depends_on, depends_on, "{name}");
        assert_eq!(note.tasks[0].text, text, "{name}");
    }
}
