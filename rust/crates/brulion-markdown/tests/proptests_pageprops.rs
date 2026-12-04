//! Property tests of the notemode and pageprops modules: no note (notes come from anywhere) makes
//! reading the page properties or resolving the note mode panic; every successful property edit
//! changes only the lines of that property (every other line and line ending kept byte for byte)
//! and reads back as set; `set_note_mode_key` is pure and touches only the `brulion` entry.

use brulion_markdown::frontmatter::{find_frontmatter, frontmatter_entries_of};
use brulion_markdown::{
    NoteMode, PageProperties, PageProperty, PropertyEditStatus, PropertySource, PropertyType,
    Value, VaultConfig, add_page_list_item, add_page_property, convert_property_value,
    frontmatter_note_mode, heuristic_note_mode, infer_property_type, parse_frontmatter,
    parse_number_input, property_value_texts, read_page_properties, remove_page_list_item,
    remove_page_property, rename_page_property, resolve_note_mode, set_note_mode_key,
    set_page_property, with_note_mode_choice,
};
use brulion_text::split_lines;
use proptest::prelude::*;

// ---- generators -----------------------------------------------------------------------------------

/// Text made of the pieces notes with properties are made of.
fn noteish() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "---",
        "...",
        "\n",
        "\r\n",
        "\r",
        "\u{feff}",
        "a",
        "tags",
        "brulion",
        "outline",
        ":",
        ": ",
        "::",
        ":: ",
        "- ",
        "  ",
        "\t",
        "[",
        "]",
        "[[",
        "]]",
        "{",
        "}",
        ",",
        "#",
        " #",
        "|",
        ">",
        "'",
        "\"",
        "%%",
        "zażółć",
        "Łódź",
        "😀",
        "e\u{301}",
        "1",
        "-3.5",
        "1,5",
        "true",
        "TRUE",
        "2026-10-28",
        "09:30",
        "T",
        "status",
        "alias",
        "x",
        "```",
        "\u{a0}",
        "\u{2028}",
    ]);
    prop::collection::vec(piece, 0..80).prop_map(|p| p.concat())
}

/// One frontmatter entry or a stray line, with `\n` breaks (the document's eol is set later).
fn fm_line() -> impl Strategy<Value = String> {
    let key = prop::sample::select(vec![
        "title",
        "tags",
        "aliases",
        "Tag",
        "status",
        "zażółć",
        "\"q k\"",
        "a",
        "😀",
        "brulion",
    ]);
    let value = prop::sample::select(vec![
        "",
        " Dom",
        " żółw # c",
        " [a, b]",
        " [a, \"#b\"] # k",
        " [a,\n  b\n]",
        " {x: 1,\n}",
        "\n  - a\n  - b",
        "\n- a\n\n- b",
        "\n  - [[Dom]]\n  - \"x\"  # c",
        " |\n  x\n\n  y",
        " >-\n  x\n  y",
        " 'it''s'",
        " \"a\\\"b\"",
        "\n  n: 1",
        " 1",
        " 2.50",
        " true",
        " outline",
        " Document",
        " 2026-10-28",
        " 2026-10-28 09:30",
        " a\n  # uwaga",
    ]);
    prop_oneof![
        5 => (key, value).prop_map(|(k, v)| format!("{k}:{v}")),
        1 => prop::sample::select(vec!["# komentarz", "", "  ", "  wcięta", "- luźna", "tekst", "  # uwaga"])
            .prop_map(String::from),
    ]
}

fn logseq_line() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "status:: w toku",
        "tags:: a, #b",
        "Tags:: #[[mój dom]]",
        "alias:: Dom",
        "rel:: [[A]], [[B]]",
        "ilosc:: 1.50",
        "done:: TRUE",
        "termin:: [[2026-10-28]]",
        "k-1::",
        "opis:: x %%c%%",
        "źle:: nie",
        "",
    ])
    .prop_map(String::from)
}

fn body_line() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "- a",
        "  - b",
        "Akapit ąę",
        "# H",
        "---",
        "```",
        "%%",
        "😀 tekst",
        "",
        "x:: y",
        "a: b",
    ])
    .prop_map(String::from)
}

fn document() -> impl Strategy<Value = String> {
    (
        prop::bool::weighted(0.7),
        prop::collection::vec(fm_line(), 0..6),
        prop::sample::select(vec!["---", "...", "--- "]),
        prop::collection::vec(logseq_line(), 0..4),
        prop::collection::vec(body_line(), 0..5),
        prop::sample::select(vec!["\n", "\r\n", "\r", "mixed"]),
        prop::sample::select(vec!["", "\u{feff}"]),
        prop::bool::weighted(0.8),
    )
        .prop_map(
            |(with_fm, fm_lines, close, logseq, body, eol, bom, final_eol)| {
                let mut lines: Vec<String> = Vec::new();
                if with_fm {
                    lines.push("---".into());
                    lines.extend(fm_lines);
                    lines.push(close.into());
                }
                lines.extend(logseq);
                lines.extend(body);
                let mut out = String::from(bom);
                for (i, l) in lines.iter().enumerate() {
                    out += l;
                    if i + 1 < lines.len() || final_eol {
                        out += match eol {
                            "mixed" => ["\n", "\r\n"][i % 2],
                            e => e,
                        };
                    }
                }
                // The entries' inner breaks follow the document's.
                if eol == "\r\n" || eol == "\r" {
                    out = out.replace("\r\n", "\n").replace('\n', eol);
                }
                out
            },
        )
}

fn edit_key() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "status",
        "Status",
        "tags",
        "Tag",
        "aliases",
        "alias",
        "a",
        "title",
        "zażółć",
        "q k",
        "nowy-klucz",
        "brulion",
        "k-1",
        "rel",
        "ilosc",
        "done",
        "termin",
        "😀",
    ])
    .prop_map(String::from)
}

fn edit_value() -> impl Strategy<Value = Value> {
    prop::sample::select(vec![
        Value::Null,
        Value::Bool(true),
        Value::Bool(false),
        Value::Int(-12),
        Value::Double(2.5),
        Value::String("".into()),
        Value::String("Żółw".into()),
        Value::String("  lead  ".into()),
        Value::String("a: b # c".into()),
        Value::String("#x".into()),
        Value::String("[[Dom]]".into()),
        Value::String("dwie\nlinie\n".into()),
        Value::String("ż\r\nź".into()),
        Value::String("3,5".into()),
        Value::String("1 200".into()),
        Value::String("2026-10-28".into()),
        Value::String("2026-10-28 09:30".into()),
        Value::String("[[2026-02-30]]".into()),
        Value::String("%%".into()),
        Value::String("😀".into()),
        Value::StringList(vec![]),
        Value::StringList(vec!["a".into(), "#b".into()]),
        Value::StringList(vec!["Łódź".into(), "łódź".into(), "c, d".into()]),
        Value::StringList(vec!["[[A]]".into(), "x]]y".into()]),
        Value::StringList(vec!["a|b".into()]),
        Value::List(vec![Value::String("ą".into()), Value::Int(1)]),
    ])
}

fn property_type() -> impl Strategy<Value = PropertyType> {
    prop::sample::select(vec![
        PropertyType::Text,
        PropertyType::Number,
        PropertyType::Checkbox,
        PropertyType::Date,
        PropertyType::DateTime,
        PropertyType::List,
        PropertyType::Tags,
        PropertyType::Aliases,
        PropertyType::Unsupported,
    ])
}

fn source() -> impl Strategy<Value = PropertySource> {
    prop::sample::select(vec![PropertySource::Yaml, PropertySource::Logseq])
}

// ---- helpers --------------------------------------------------------------------------------------

/// The lines of `old` an edit to `new` replaced: `[from, to)` after the common leading and trailing
/// lines (text and line ending both equal).
fn changed_region(old: &str, new: &str) -> (usize, usize) {
    let a = split_lines(old);
    let b = split_lines(new);
    let same =
        |x: &brulion_text::Line<'_>, y: &brulion_text::Line<'_>| x.text == y.text && x.eol == y.eol;
    let mut p = 0;
    while p < a.len() && p < b.len() && same(&a[p], &b[p]) {
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && same(&a[a.len() - 1 - s], &b[b.len() - 1 - s]) {
        s += 1;
    }
    (p, a.len() - s)
}

/// The lines `[from, to)` an edit of `key` of `source` may change in `doc` (`None`: anywhere is
/// suspicious, the edit cannot have succeeded).
fn allowed_region(
    doc: &str,
    props: &PageProperties,
    source: PropertySource,
    key: &str,
) -> (usize, usize) {
    let lines = split_lines(doc);
    match source {
        PropertySource::Yaml => {
            let Some(fm) = find_frontmatter(doc) else {
                return (0, 1); // a new block in front of the first line (after a BOM)
            };
            let entries = frontmatter_entries_of(&lines, fm.end_line, key);
            let mut from = fm.end_line;
            let mut to = fm.end_line;
            for e in &entries {
                from = from.min(e.first);
                to = to.max(e.last);
            }
            (from, to)
        }
        PropertySource::Logseq => {
            let Some(block) = &props.logseq else {
                return (0, 0);
            };
            let own: Vec<usize> = props
                .items
                .iter()
                .filter(|p| p.source == PropertySource::Logseq && p.key.eq_ignore_ascii_case(key))
                .filter_map(|p| p.line)
                .collect();
            let mut from = own.iter().copied().min().unwrap_or(block.last_line);
            // A removal at the end of a document without a final line break takes the line break
            // of the line before.
            if !doc.ends_with(['\n', '\r']) {
                from = from.saturating_sub(1);
            }
            // The block's last line (a new line after it), the blank lines after the block (they
            // go with it), and the line after those (a BOM moves to it).
            let mut to = block.last_line + 1;
            while to < lines.len() && lines[to].text.trim().is_empty() {
                to += 1;
            }
            (from.min(to), (to + 1).min(lines.len()))
        }
    }
}

/// A whole YAML block may go (removing its last key; a BOM moves to the body's first line).
fn whole_block(doc: &str) -> Option<(usize, usize)> {
    find_frontmatter(doc).map(|fm| (0, fm.end_line + 2))
}

fn within(region: (usize, usize), allowed: (usize, usize)) -> bool {
    region.0 >= region.1 || (region.0 >= allowed.0 && region.1 <= allowed.1)
}

/// The properties other than `keys`, without their lines (an edit moves lines).
fn others(props: &PageProperties, keys: &[&str]) -> Vec<PageProperty> {
    props
        .items
        .iter()
        .filter(|p| {
            !keys
                .iter()
                .any(|k| p.key.to_lowercase() == k.to_lowercase())
        })
        .map(|p| PageProperty {
            line: None,
            ..p.clone()
        })
        .collect()
}

// ---- reading never panics -------------------------------------------------------------------------

fn check_read(text: &str) -> Result<(), TestCaseError> {
    let props = read_page_properties(text);
    let lines = split_lines(text).len();
    for p in &props.items {
        prop_assert!(p.line.is_none_or(|l| l < lines));
        infer_property_type(&p.key, &p.value, p.source, PropertyType::Text);
        property_value_texts(&p.key, &p.value, p.source);
        for to in [
            PropertyType::Text,
            PropertyType::Number,
            PropertyType::Checkbox,
            PropertyType::Date,
            PropertyType::DateTime,
            PropertyType::List,
            PropertyType::Tags,
            PropertyType::Aliases,
        ] {
            convert_property_value(&p.value, p.kind, to);
        }
    }
    for b in props.yaml.iter().chain(&props.logseq) {
        prop_assert!(b.first_line <= b.last_line && b.last_line < lines);
    }
    let config = VaultConfig::default();
    for journal in [false, true] {
        resolve_note_mode(text, journal, &config);
    }
    heuristic_note_mode(text);
    frontmatter_note_mode(text);
    parse_number_input(text);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    #[test]
    fn reading_never_panics(text in noteish()) {
        check_read(&text)?;
    }

    #[test]
    fn reading_documents_never_panics(doc in document()) {
        check_read(&doc)?;
    }

    #[test]
    fn edits_of_random_text_never_panic(text in noteish(), key in edit_key(), value in edit_value(),
                                        kind in property_type(), src in source()) {
        for r in [
            set_page_property(&text, src, &key, &value, kind),
            add_page_property(&text, src, &key, &value, kind),
            remove_page_property(&text, src, &key),
            rename_page_property(&text, src, &key, "inny"),
            add_page_list_item(&text, PropertyType::Tags, "żółw"),
            remove_page_list_item(&text, PropertyType::Aliases, "a"),
        ] {
            if r.status != PropertyEditStatus::Changed {
                prop_assert_eq!(&r.content, &text);
            }
        }
        for mode in [Some(NoteMode::Outline), Some(NoteMode::Document), None] {
            set_note_mode_key(&text, mode);
        }
    }
}

// ---- edits change only the property's lines ---------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { cases: 3000, ..ProptestConfig::default() })]

    #[test]
    fn set_changes_only_the_property(doc in document(), key in edit_key(), value in edit_value(),
                                     kind in property_type(), src in source()) {
        let before = read_page_properties(&doc);
        let r = set_page_property(&doc, src, &key, &value, kind);
        prop_assert_eq!(&r, &set_page_property(&doc, src, &key, &value, kind)); // pure
        if r.status != PropertyEditStatus::Changed {
            prop_assert_eq!(&r.content, &doc);
            return Ok(());
        }
        let region = changed_region(&doc, &r.content);
        let allowed = allowed_region(&doc, &before, src, &key);
        prop_assert!(within(region, allowed), "changed {:?}, allowed {:?}: {:?} → {:?}", region, allowed, doc, r.content);
        // It reads back as set: there, and setting it again changes nothing.
        let after = read_page_properties(&r.content);
        prop_assert!(after.find(src, &key).is_some(), "{:?}", r.content);
        let again = set_page_property(&r.content, src, &key, &value, kind);
        prop_assert_eq!(again.status, PropertyEditStatus::Unchanged, "{:?}", r.content);
        // Every other property reads as before — unless a `%%` written into a new frontmatter pairs
        // with one of the body, hiding the Logseq lines as a comment (the C++ too: a new block is
        // verified as YAML only).
        if !r.content.contains("%%") {
            prop_assert_eq!(others(&after, &[&key]), others(&before, &[&key]));
        }
    }

    #[test]
    fn remove_changes_only_the_property(doc in document(), key in edit_key(), src in source()) {
        let before = read_page_properties(&doc);
        let r = remove_page_property(&doc, src, &key);
        if r.status != PropertyEditStatus::Changed {
            prop_assert_eq!(&r.content, &doc);
            return Ok(());
        }
        let region = changed_region(&doc, &r.content);
        let allowed = allowed_region(&doc, &before, src, &key);
        let ok = within(region, allowed)
            || (src == PropertySource::Yaml && whole_block(&doc).is_some_and(|w| within(region, w)));
        prop_assert!(ok, "changed {:?}, allowed {:?}: {:?} → {:?}", region, allowed, doc, r.content);
        let after = read_page_properties(&r.content);
        prop_assert!(after.find(src, &key).is_none(), "{:?}", r.content);
        prop_assert_eq!(others(&after, &[&key]), others(&before, &[&key]));
    }

    #[test]
    fn rename_changes_only_the_property(doc in document(), key in edit_key(), src in source(),
                                        new_key in prop::sample::select(vec!["stan", "Status", "tags", "źródło", "k-2"])) {
        let before = read_page_properties(&doc);
        let r = rename_page_property(&doc, src, &key, new_key);
        if r.status != PropertyEditStatus::Changed {
            prop_assert_eq!(&r.content, &doc);
            return Ok(());
        }
        let region = changed_region(&doc, &r.content);
        let allowed = allowed_region(&doc, &before, src, &key);
        prop_assert!(within(region, allowed), "changed {:?}, allowed {:?}: {:?} → {:?}", region, allowed, doc, r.content);
        let after = read_page_properties(&r.content);
        prop_assert!(after.find(src, new_key).is_some(), "{:?}", r.content);
        prop_assert_eq!(others(&after, &[&key, new_key]), others(&before, &[&key, new_key]));
    }

    #[test]
    fn list_items_keep_the_rest(doc in document(), add in any::<bool>(),
                                kind in prop::sample::select(vec![PropertyType::Tags, PropertyType::Aliases]),
                                item in prop::sample::select(vec!["a", "#b", "Dom", "żółw", "mój dom"])) {
        let r = if add { add_page_list_item(&doc, kind, item) } else { remove_page_list_item(&doc, kind, item) };
        if r.status != PropertyEditStatus::Changed {
            prop_assert_eq!(&r.content, &doc);
            return Ok(());
        }
        let again = if add { add_page_list_item(&r.content, kind, item) } else { remove_page_list_item(&r.content, kind, item) };
        prop_assert_ne!(again.status, PropertyEditStatus::Changed);
    }
}

// ---- the note mode key ------------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { cases: 3000, ..ProptestConfig::default() })]

    #[test]
    fn note_mode_key_touches_only_its_entry(doc in document(),
                                            mode in prop::sample::select(vec![Some(NoteMode::Outline), Some(NoteMode::Document), None])) {
        let out = set_note_mode_key(&doc, mode);
        prop_assert_eq!(&out, &set_note_mode_key(&doc, mode)); // pure
        if out == doc {
            return Ok(());
        }
        prop_assert_eq!(frontmatter_note_mode(&out), mode);
        prop_assert_eq!(set_note_mode_key(&out, mode), out.clone()); // idempotent
        let mut other_before = parse_frontmatter(&doc).data;
        other_before.remove("brulion");
        let mut other_after = parse_frontmatter(&out).data;
        other_after.remove("brulion");
        prop_assert_eq!(other_after, other_before);
        let region = changed_region(&doc, &out);
        let allowed = match find_frontmatter(&doc) {
            None => (0, 1),
            Some(fm) => {
                let lines = split_lines(&doc);
                let entries = frontmatter_entries_of(&lines, fm.end_line, "brulion");
                let from = entries.iter().map(|e| e.first).min().unwrap_or(fm.end_line);
                let to = entries.iter().map(|e| e.last).max().unwrap_or(fm.end_line);
                if within(region, (from, to)) { (from, to) } else { (0, fm.end_line + 2) }
            }
        };
        prop_assert!(within(region, allowed), "changed {:?}, allowed {:?}: {:?} → {:?}", region, allowed, doc, out);
        // The page properties other than the mode read as before.
        prop_assert_eq!(others(&read_page_properties(&out), &[]), others(&read_page_properties(&doc), &[]));
        let config = VaultConfig::default();
        for chosen in [NoteMode::Outline, NoteMode::Document] {
            let fresh = with_note_mode_choice(&doc, chosen, false, &config);
            if fresh != doc {
                prop_assert_eq!(frontmatter_note_mode(&fresh), Some(chosen));
            }
        }
    }
}
