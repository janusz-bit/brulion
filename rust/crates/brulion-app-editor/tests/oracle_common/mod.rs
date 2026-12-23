//! Where the recorded answers of the retired C++ are not the right ones, for the differential
//! tests: edits that gave blocks an indentation with which the note read back as another outline
//! than the one shown. Everything else is compared byte for byte.
#![allow(dead_code)] // (each test uses its part)

use brulion_markdown::BlockDocument;

/// Recorded answers that are wrong for one reason.
pub struct WrongOutline {
    /// What became of the outline in the C++.
    pub why: &'static str,
    /// The scripts, each with the step it differs at (its later steps go on from there).
    pub at: &'static [(usize, usize)],
}

/// What a note reads as: how deep each block is, and its text.
pub fn outline(text: &str) -> Vec<(usize, String)> {
    let doc = BlockDocument::new(text);
    (0..doc.count())
        .map(|i| (doc.at(i).depth, doc.at(i).body.clone()))
        .collect()
}

/// Whether the difference at `step` of `script` is a listed one, and one of the outline: other
/// bytes for the same outline are never right.
pub fn is_wrong_outline(
    known: &[WrongOutline],
    script: usize,
    step: usize,
    cpp: &str,
    rust: &str,
) -> bool {
    known.iter().any(|w| w.at.contains(&(script, step))) && outline(cpp) != outline(rust)
}

/// Every listed difference was met.
pub fn assert_all_met(known: &[WrongOutline], met: &[(usize, usize)]) {
    for w in known {
        for at in w.at {
            assert!(met.contains(at), "{at:?} no longer differs ({})", w.why);
        }
    }
}
