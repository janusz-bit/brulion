//! The built-in catalog: Polish and German translations of `tr!` texts, compiled into the binary.
//!
//! Qt's `.ts` catalogs (R12) left with Qt, so a text that should be translated in the pure-Rust
//! app gets its row here: the exact context, text and disambiguation of its `tr!` (a row that
//! differs by one byte is never found) and its Polish and German translations, with the same
//! `%1` … `%99` and `%n` markers as the English text. [`catalog_translator`] makes a
//! [`Translator`] of one language's rows for [`crate::set_translator`].
//!
//! `tests/catalog.rs` checks every row: both translations present, different from the English
//! text, the same markers, no row twice, and every row's text found in a `tr!` of the sources it
//! covers (and every `tr!` of those sources found in the catalog).

use std::sync::Arc;

use crate::Translator;

/// One text of the catalog: the key of its `tr!` and its translations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogEntry {
    /// The `tr!`'s context, as written in the source.
    pub context: &'static str,
    /// The English text, as written in the source.
    pub text: &'static str,
    /// The `tr!`'s disambiguation; "" for none.
    pub disambiguation: &'static str,
    /// The Polish translation.
    pub pl: &'static str,
    /// The German translation.
    pub de: &'static str,
}

/// A language the catalog translates into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CatalogLanguage {
    Polish,
    German,
}

impl CatalogLanguage {
    /// Every language of the catalog.
    pub const ALL: [CatalogLanguage; 2] = [CatalogLanguage::Polish, CatalogLanguage::German];

    /// The language of a tag such as `pl`, `pl-PL`, `de_DE.UTF-8` or `DE` (its primary subtag,
    /// case ignored); `None` for English and every language without a catalog.
    pub fn from_tag(tag: &str) -> Option<CatalogLanguage> {
        let primary = tag
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or_default()
            .trim();
        if primary.eq_ignore_ascii_case("pl") {
            Some(CatalogLanguage::Polish)
        } else if primary.eq_ignore_ascii_case("de") {
            Some(CatalogLanguage::German)
        } else {
            None
        }
    }

    /// The language's primary subtag: `pl` or `de`.
    pub fn code(self) -> &'static str {
        match self {
            CatalogLanguage::Polish => "pl",
            CatalogLanguage::German => "de",
        }
    }

    /// `entry`'s translation into this language.
    pub fn of(self, entry: &CatalogEntry) -> &'static str {
        match self {
            CatalogLanguage::Polish => entry.pl,
            CatalogLanguage::German => entry.de,
        }
    }
}

/// The translation of (context, text, disambiguation) into `language`, if the catalog has it.
pub fn catalog_text(
    language: CatalogLanguage,
    context: &str,
    text: &str,
    disambiguation: &str,
) -> Option<&'static str> {
    CATALOG
        .iter()
        .find(|e| e.context == context && e.text == text && e.disambiguation == disambiguation)
        .map(|e| language.of(e))
}

/// A translator answering from the catalog in the language of `tag` (see
/// [`CatalogLanguage::from_tag`]); `None` for English and every language without a catalog, which
/// [`crate::set_translator`] takes as "keep the English texts".
pub fn catalog_translator(tag: &str) -> Option<Arc<Translator>> {
    let language = CatalogLanguage::from_tag(tag)?;
    Some(Arc::new(
        move |context: &str, text: &str, disambiguation: &str| {
            catalog_text(language, context, text, disambiguation).map(str::to_owned)
        },
    ))
}

/// Every row of the catalog.
pub static CATALOG: &[CatalogEntry] = &[
    // brulion-cloudimport/src/todoist.rs — Todoist's token import.
    CatalogEntry {
        context: "CloudMessages",
        text: "Enter the Todoist API token first.",
        disambiguation: "",
        pl: "Najpierw wpisz token API Todoist.",
        de: "Gib zuerst das API-Token von Todoist ein.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "%1 sent an answer Brulion does not understand.",
        disambiguation: "",
        pl: "Brulion nie rozumie odpowiedzi, którą przysłał serwis %1.",
        de: "%1 hat eine Antwort gesendet, die Brulion nicht versteht.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's archived projects could not be downloaded: their completed tasks were left out.",
        disambiguation: "",
        pl: "Nie udało się pobrać zarchiwizowanych projektów z Todoist: ich ukończone zadania zostały pominięte.",
        de: "Die archivierten Projekte aus Todoist ließen sich nicht herunterladen: Deren erledigte Aufgaben wurden ausgelassen.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's completed tasks",
        disambiguation: "",
        pl: "Ukończone zadania z Todoist",
        de: "Erledigte Aufgaben aus Todoist",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's completed tasks could not be downloaded: only the active tasks were imported.",
        disambiguation: "",
        pl: "Nie udało się pobrać ukończonych zadań z Todoist: zaimportowano tylko aktywne zadania.",
        de: "Die erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Nur die aktiven Aufgaben wurden importiert.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's older completed tasks could not be downloaded: only the newer ones were imported.",
        disambiguation: "",
        pl: "Nie udało się pobrać starszych ukończonych zadań z Todoist: zaimportowano tylko nowsze.",
        de: "Die älteren erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Nur die neueren wurden importiert.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's older completed tasks were left out: together they are too large to import at once.",
        disambiguation: "",
        pl: "Pominięto starsze ukończone zadania z Todoist: razem są zbyt duże, by zaimportować je naraz.",
        de: "Die älteren erledigten Aufgaben aus Todoist wurden ausgelassen: Zusammen sind sie zu groß, um sie auf einmal zu importieren.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Todoist's comments of completed tasks",
        disambiguation: "",
        pl: "Komentarze do ukończonych zadań z Todoist",
        de: "Kommentare zu erledigten Aufgaben aus Todoist",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Some of Todoist's comments of completed tasks could not be downloaded: the ones downloaded before were kept.",
        disambiguation: "",
        pl: "Nie udało się pobrać części komentarzy do ukończonych zadań z Todoist: wcześniej pobrane zostały zachowane.",
        de: "Einige Kommentare zu erledigten Aufgaben aus Todoist ließen sich nicht herunterladen: Die zuvor heruntergeladenen wurden behalten.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Some of Todoist's comments of completed tasks were left out: together they are too large to import at once.",
        disambiguation: "",
        pl: "Pominięto część komentarzy do ukończonych zadań z Todoist: razem są zbyt duże, by zaimportować je naraz.",
        de: "Einige Kommentare zu erledigten Aufgaben aus Todoist wurden ausgelassen: Zusammen sind sie zu groß, um sie auf einmal zu importieren.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Files stored outside Todoist were linked, not downloaded.",
        disambiguation: "",
        pl: "Pliki przechowywane poza Todoist wstawiono jako linki, bez pobierania.",
        de: "Dateien außerhalb von Todoist wurden verlinkt, nicht heruntergeladen.",
    },
    CatalogEntry {
        context: "CloudMessages",
        text: "Some files of comments could not be downloaded.",
        disambiguation: "",
        pl: "Nie udało się pobrać niektórych plików z komentarzy.",
        de: "Einige Dateien aus Kommentaren ließen sich nicht herunterladen.",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags() {
        let rows: &[(&str, Option<CatalogLanguage>)] = &[
            ("pl", Some(CatalogLanguage::Polish)),
            ("PL", Some(CatalogLanguage::Polish)),
            ("pl-PL", Some(CatalogLanguage::Polish)),
            ("pl_PL.UTF-8", Some(CatalogLanguage::Polish)),
            ("de", Some(CatalogLanguage::German)),
            ("de-AT", Some(CatalogLanguage::German)),
            ("de_DE@euro", Some(CatalogLanguage::German)),
            ("en", None),
            ("en-US", None),
            ("", None),
            ("plx", None),
            ("ąę", None),
        ];
        for &(tag, want) in rows {
            assert_eq!(CatalogLanguage::from_tag(tag), want, "{tag:?}");
        }
        for language in CatalogLanguage::ALL {
            assert_eq!(CatalogLanguage::from_tag(language.code()), Some(language));
        }
    }

    #[test]
    fn english_and_unknown_languages_have_no_translator() {
        assert!(catalog_translator("en").is_none());
        assert!(catalog_translator("fr-FR").is_none());
        assert!(catalog_translator("pl").is_some());
        assert!(catalog_translator("de").is_some());
    }

    #[test]
    fn a_key_must_match_exactly() {
        let translate = catalog_translator("pl").expect("Polish");
        assert_eq!(
            translate("CloudMessages", "Todoist's completed tasks", "").as_deref(),
            Some("Ukończone zadania z Todoist")
        );
        // Another context, another disambiguation, a changed text: not found.
        assert_eq!(translate("Cloud", "Todoist's completed tasks", ""), None);
        assert_eq!(
            translate("CloudMessages", "Todoist's completed tasks", "label"),
            None
        );
        assert_eq!(
            translate("CloudMessages", "Todoist's completed tasks.", ""),
            None
        );
    }
}
