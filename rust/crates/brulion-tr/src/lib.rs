//! Interface texts in Rust (docs/RUST.md R12): the `tr!` macro marks a text for translation and
//! translates it at run time.
//!
//! ```
//! use brulion_tr::tr;
//! let title = tr!("brulion::sync", "Sync");
//! let moved = tr!("brulion::sync", "Moved %1 to %2", "Dom.md", "Archiwum");
//! # assert_eq!(moved, "Moved Dom.md to Archiwum");
//! ```
//!
//! Qt's `.ts` catalogs (R12) left with Qt; the texts translated in the pure-Rust app have rows in
//! the built-in [`CATALOG`] (Polish and German, keyed by the exact context, text and
//! disambiguation), and [`catalog_translator`] gives the host a translator of one language for
//! [`set_translator`]. Without a translator (tests, a tool, a host that sets none) a text stays
//! English, and so does a text the catalog does not have.
//!
//! The context and the text are string literals (the script reads them from the source); the
//! context names where a translator sees the text, as `tr()`'s class does in C++ —
//! `"brulion::<module>"` by convention. `%1` … `%99` are replaced with the arguments after the
//! text, in order: `%1` by the first, `%2` by the second (a marker without an argument stays).

#![forbid(unsafe_code)]

mod catalog;

pub use catalog::{CATALOG, CatalogEntry, CatalogLanguage, catalog_text, catalog_translator};

use std::fmt::Display;
use std::sync::{Arc, RwLock};

/// Translates (context, text, disambiguation) into the interface's language; `None` keeps the
/// English text.
pub type Translator = dyn Fn(&str, &str, &str) -> Option<String> + Send + Sync;

static TRANSLATOR: RwLock<Option<Arc<Translator>>> = RwLock::new(None);

/// Sets the translator every `tr!` asks from now on (the host's: the bridge sets Qt's at start-up);
/// `None` removes it.
pub fn set_translator(translator: Option<Arc<Translator>>) {
    let mut slot = TRANSLATOR
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *slot = translator;
}

/// `text` translated in `context` (`disambiguation` tells two meanings of one text apart; "" for
/// none): the translator's answer, else the text itself.
pub fn translate(context: &str, text: &str, disambiguation: &str) -> String {
    let translator = TRANSLATOR
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    translator
        .and_then(|translate| translate(context, text, disambiguation))
        .unwrap_or_else(|| text.to_owned())
}

/// `text` with its markers `%1` … `%99` replaced by `args` (`%1` by the first). A marker whose
/// number has no argument, and a `%` not followed by a digit, stay as they are. The longest number
/// wins, as in Qt: `%10` is the tenth argument when there are ten, else `%1` followed by `0`.
pub fn arg(text: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let digits = after.bytes().take(2).take_while(u8::is_ascii_digit).count();
        // The longest marker with an argument: two digits, then one.
        let marker = (1..=digits).rev().find_map(|len| {
            let number: usize = after[..len].parse().ok()?;
            let value = args.get(number.checked_sub(1)?)?;
            Some((len, value))
        });
        match marker {
            Some((len, value)) => {
                out.push_str(&value.to_string());
                rest = &after[len..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Marks a text for translation and translates it: `tr!(context, text)`,
/// `tr!(context, text, args…)` for `%1` …, and `tr!(context, text, disambiguation = "…", args…)`.
/// The context and the text are string literals (`scripts/rust-tr.py` reads them).
#[macro_export]
macro_rules! tr {
    ($context:literal, $text:literal, disambiguation = $disambiguation:literal $(, $arg:expr)* $(,)?) => {
        $crate::arg(
            &$crate::translate($context, $text, $disambiguation),
            &[$(&$arg as &dyn ::core::fmt::Display),*],
        )
    };
    ($context:literal, $text:literal $(,)?) => {
        $crate::translate($context, $text, "")
    };
    ($context:literal, $text:literal $(, $arg:expr)+ $(,)?) => {
        $crate::arg(
            &$crate::translate($context, $text, ""),
            &[$(&$arg as &dyn ::core::fmt::Display),+],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // The translator is global: the tests that set one take turns.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn polish(context: &str, text: &str, disambiguation: &str) -> Option<String> {
        match (context, text, disambiguation) {
            ("brulion::sync", "Sync", "") => Some("Synchronizacja".into()),
            ("brulion::sync", "Moved %1 to %2", "") => Some("Przeniesiono %1 do „%2”".into()),
            ("brulion::ui", "Normal", "text width") => Some("Normalna".into()),
            ("brulion::ui", "Normal", "") => Some("Zwykły".into()),
            _ => None,
        }
    }

    #[test]
    fn without_a_translator_the_text_stays() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        set_translator(None);
        assert_eq!(tr!("brulion::sync", "Sync"), "Sync");
        assert_eq!(
            tr!("brulion::sync", "Moved %1 to %2", "Dom.md", "Archiwum"),
            "Moved Dom.md to Archiwum"
        );
    }

    #[test]
    fn translated_with_arguments_and_disambiguation() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        set_translator(Some(Arc::new(polish)));
        assert_eq!(tr!("brulion::sync", "Sync"), "Synchronizacja");
        assert_eq!(
            tr!("brulion::sync", "Moved %1 to %2", "Żółw.md", "Łąka"),
            "Przeniesiono Żółw.md do „Łąka”"
        );
        assert_eq!(
            tr!("brulion::ui", "Normal", disambiguation = "text width"),
            "Normalna"
        );
        assert_eq!(tr!("brulion::ui", "Normal"), "Zwykły");
        // Unknown to the translator: English.
        assert_eq!(tr!("brulion::ui", "Unknown"), "Unknown");
        set_translator(None);
        assert_eq!(tr!("brulion::sync", "Sync"), "Sync");
    }

    #[test]
    fn markers() {
        let rows: &[(&str, &[&dyn Display], &str)] = &[
            ("", &[], ""),
            ("%1", &[&"ą"], "ą"),
            ("%1 i %1", &[&"ż"], "ż i ż"),
            ("%2 przed %1", &[&"a", &"b"], "b przed a"),
            ("%3", &[&"a"], "%3"),     // no third argument
            ("100%", &[&"x"], "100%"), // % at the end
            ("%x %", &[&1], "%x %"),   // not a marker
            ("%0", &[&1], "%0"),       // %0 is no marker
            ("%10", &[&"a"], "a0"),    // one argument: %1 then 0
            ("%%1", &[&"ś"], "%ś"),    // a % before a marker
            ("%1%2", &[&1, &2.5], "12.5"),
            ("😀%1😀", &[&"ń"], "😀ń😀"),
        ];
        for &(text, args, want) in rows {
            assert_eq!(arg(text, args), want, "{text:?}");
        }
        let ten: Vec<String> = (1..=10).map(|n| format!("<{n}>")).collect();
        let ten: Vec<&dyn Display> = ten.iter().map(|s| s as &dyn Display).collect();
        assert_eq!(arg("%10 %1 %9", &ten), "<10> <1> <9>");
        assert_eq!(arg("%100", &ten), "<10>0");
    }
}
