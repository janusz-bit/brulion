//! Texts for the user that the C++ writes with `IoMessages::tr(text, nullptr, n)`, a plural
//! (`%n row(s) …`).
//!
//! The translator of `brulion-tr` has no number to choose a plural form by, so a plural is the
//! English source text with `%n` replaced by the number (a known difference: the catalogs' plural
//! forms need the host's translator, part of the bridge). The texts are no `tr!` calls, so the
//! catalogs keep the C++'s entries.

use brulion_tr::translate;

/// The context of the module's texts.
pub const CONTEXT: &str = "IoMessages";

/// `text` (a source text with `%n`) for `n` items: translated when the host's translator knows
/// the source text as it is, `%n` replaced by `n`.
pub fn plural(text: &str, n: i64) -> String {
    translate(CONTEXT, text, "").replace("%n", &n.to_string())
}
