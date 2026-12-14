//! The built-in catalog against itself and against the sources it covers: every row translated
//! into Polish and German with the English text's markers, and every `tr!` of a covered source
//! found in the catalog under its exact context, text and disambiguation (and no row left over
//! from a text the sources no longer have).

use std::collections::{BTreeMap, HashSet};

use brulion_tr::{CATALOG, CatalogEntry, CatalogLanguage, catalog_text, catalog_translator};

/// Sources whose every `tr!` the catalog translates: (name, contents).
const COVERED: &[(&str, &str)] = &[(
    "brulion-cloudimport/src/todoist.rs",
    include_str!("../../brulion-cloudimport/src/todoist.rs"),
)];

const POLISH_LETTERS: &str = "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ";
const GERMAN_LETTERS: &str = "äöüßÄÖÜ";

/// A `tr!` of a source: (context, text, disambiguation).
type Key = (String, String, String);

/// Reads a Rust string literal at the start of `s` (after whitespace): its value and the rest.
fn literal(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    let mut chars = s.strip_prefix('"')?.char_indices();
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &s[i + 2..])),
            '\\' => match chars.next()?.1 {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                // A line continuation: the newline and the next line's leading whitespace go.
                '\n' => {
                    let rest = chars.as_str();
                    let skipped = rest.len() - rest.trim_start().len();
                    for _ in 0..rest[..skipped].chars().count() {
                        chars.next();
                    }
                }
                other => panic!("unexpected escape \\{other} in a tr! literal"),
            },
            c => out.push(c),
        }
    }
    None
}

/// Every `tr!(context, text[, disambiguation = …])` of `source`.
fn tr_keys(source: &str) -> Vec<Key> {
    let mut keys = Vec::new();
    for (at, _) in source.match_indices("tr!(") {
        let Some((context, rest)) = literal(&source[at + 4..]) else {
            continue; // not a call with literals (a doc comment's `tr!(context, text)`)
        };
        let rest = rest
            .trim_start()
            .strip_prefix(',')
            .expect("a comma after the context");
        let (text, rest) = literal(rest).expect("the text after the context");
        let disambiguation = rest
            .trim_start()
            .strip_prefix(',')
            .map(str::trim_start)
            .and_then(|r| r.strip_prefix("disambiguation"))
            .and_then(|r| r.trim_start().strip_prefix('='))
            .and_then(literal)
            .map(|(d, _)| d)
            .unwrap_or_default();
        keys.push((context, text, disambiguation));
    }
    keys
}

/// The `%1` … `%99` and `%n` markers of `text`, counted.
fn markers(text: &str) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    let bytes = text.as_bytes();
    for (at, _) in text.match_indices('%') {
        let after = &bytes[at + 1..];
        let digits = after
            .iter()
            .take(2)
            .take_while(|b| b.is_ascii_digit())
            .count();
        let marker = if digits > 0 {
            Some(text[at..at + 1 + digits].to_owned())
        } else if after.first() == Some(&b'n') {
            Some("%n".to_owned())
        } else {
            None
        };
        if let Some(marker) = marker {
            *found.entry(marker).or_default() += 1;
        }
    }
    found
}

fn entry_of(key: &Key) -> Option<&'static CatalogEntry> {
    CATALOG
        .iter()
        .find(|e| e.context == key.0 && e.text == key.1 && e.disambiguation == key.2)
}

#[test]
fn literals_and_keys_are_read_as_the_macro_reads_them() {
    let source = r#"
        tr!("CloudMessages", "Plain %1.", core.service());
        tr!(
            "CloudMessages",
            "Two \"quoted\" \
             lines"
        );
        tr!("brulion::ui", "Normal", disambiguation = "text width");
        //! `tr!(context, text)` in a doc comment is no call.
    "#;
    assert_eq!(
        tr_keys(source),
        vec![
            ("CloudMessages".into(), "Plain %1.".into(), String::new()),
            (
                "CloudMessages".into(),
                "Two \"quoted\" lines".into(),
                String::new()
            ),
            ("brulion::ui".into(), "Normal".into(), "text width".into()),
        ]
    );
    assert_eq!(
        markers("%1 i %2, %1 — 100% z %n"),
        BTreeMap::from([("%1".into(), 2), ("%2".into(), 1), ("%n".into(), 1)])
    );
}

#[test]
fn every_tr_of_the_covered_sources_is_in_the_catalog() {
    for (name, source) in COVERED {
        let keys = tr_keys(source);
        assert!(!keys.is_empty(), "{name} has no tr!");
        let missing: Vec<&Key> = keys.iter().filter(|k| entry_of(k).is_none()).collect();
        assert!(
            missing.is_empty(),
            "{name}: not in the catalog: {missing:#?}"
        );
    }
}

#[test]
fn every_row_of_the_catalog_is_a_tr_of_a_covered_source() {
    let keys: HashSet<Key> = COVERED.iter().flat_map(|(_, s)| tr_keys(s)).collect();
    for e in CATALOG {
        let key = (e.context.into(), e.text.into(), e.disambiguation.into());
        assert!(
            keys.contains(&key),
            "no covered source has this tr! (was its English text changed?): {e:#?}"
        );
    }
}

#[test]
fn no_row_twice() {
    let mut seen = HashSet::new();
    for e in CATALOG {
        assert!(
            seen.insert((e.context, e.text, e.disambiguation)),
            "twice in the catalog: {e:#?}"
        );
    }
}

#[test]
fn every_row_is_translated_with_the_english_markers() {
    for e in CATALOG {
        for language in CatalogLanguage::ALL {
            let translated = language.of(e);
            let code = language.code();
            assert!(
                !translated.trim().is_empty(),
                "{code}: empty for {:?}",
                e.text
            );
            assert_ne!(translated, e.text, "{code}: still English");
            assert_eq!(translated, translated.trim(), "{code}: {translated:?}");
            assert_eq!(
                markers(translated),
                markers(e.text),
                "{code}: other markers than {:?} in {translated:?}",
                e.text
            );
            // A sentence stays a sentence.
            assert_eq!(
                translated.ends_with('.'),
                e.text.ends_with('.'),
                "{code}: {translated:?}"
            );
        }
    }
}

/// The Todoist warnings about completed tasks and their comments: each one translated, in its
/// language's letters, and given by `tr!` once the catalog's translator is set.
#[test]
fn todoist_completed_task_and_comment_warnings_are_polish_and_german() {
    let (_, todoist) = COVERED[0];
    let warnings: Vec<Key> = tr_keys(todoist)
        .into_iter()
        .filter(|(context, text, _)| {
            context == "CloudMessages"
                && text.ends_with('.')
                && (text.contains("completed tasks") || text.contains("comments"))
        })
        .collect();
    // Archived projects, completed tasks ×3, comments of completed tasks ×2, files of comments.
    assert_eq!(warnings.len(), 7, "{warnings:#?}");
    for (context, text, disambiguation) in &warnings {
        let pl = catalog_text(CatalogLanguage::Polish, context, text, disambiguation)
            .unwrap_or_else(|| panic!("no Polish for {text:?}"));
        let de = catalog_text(CatalogLanguage::German, context, text, disambiguation)
            .unwrap_or_else(|| panic!("no German for {text:?}"));
        assert_ne!(pl, text);
        assert_ne!(de, text);
        assert!(pl.contains(|c| POLISH_LETTERS.contains(c)), "{pl:?}");
        assert!(de.contains(|c| GERMAN_LETTERS.contains(c)), "{de:?}");
        assert!(
            pl.contains("Todoist") || !text.contains("Todoist"),
            "{pl:?}"
        );
        assert!(
            de.contains("Todoist") || !text.contains("Todoist"),
            "{de:?}"
        );
    }
}

#[test]
fn the_catalog_translator_answers_tr() {
    // The only test of this binary that sets the global translator.
    brulion_tr::set_translator(catalog_translator("pl-PL"));
    assert_eq!(
        brulion_tr::tr!(
            "CloudMessages",
            "%1 sent an answer Brulion does not understand.",
            "Todoist"
        ),
        "Brulion nie rozumie odpowiedzi, którą przysłał serwis Todoist."
    );
    assert_eq!(
        brulion_tr::tr!("CloudMessages", "Todoist's comments of completed tasks"),
        "Komentarze do ukończonych zadań z Todoist"
    );
    brulion_tr::set_translator(catalog_translator("de_DE.UTF-8"));
    assert_eq!(
        brulion_tr::tr!(
            "CloudMessages",
            "%1 sent an answer Brulion does not understand.",
            "Todoist"
        ),
        "Todoist hat eine Antwort gesendet, die Brulion nicht versteht."
    );
    assert_eq!(
        brulion_tr::tr!(
            "CloudMessages",
            "Todoist's older completed tasks were left out: together they are too large to import at once."
        ),
        "Die älteren erledigten Aufgaben aus Todoist wurden ausgelassen: Zusammen sind sie zu groß, um sie auf einmal zu importieren."
    );
    // A text the catalog does not have stays English.
    assert_eq!(
        brulion_tr::tr!("CloudMessages", "Not in the catalog"),
        "Not in the catalog"
    );
    brulion_tr::set_translator(catalog_translator("en"));
    assert_eq!(
        brulion_tr::tr!("CloudMessages", "Todoist's completed tasks"),
        "Todoist's completed tasks"
    );
}
