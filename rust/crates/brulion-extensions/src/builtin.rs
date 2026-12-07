//! The extensions that come with Brulion (`builtin.h`, `src/core/extensions/builtin/`): trusted
//! code, written only with the public API (docs/EXTENSIONS.md). Their sources and data are built
//! into the program (`include_str!`), read as text only when one is loaded.
//!
//! * `silownia` — the gym (docs/SYNTAX.md §5 "Gym"): `silownia.luau` + `exercises.json`
//!   (`brulion.data("exercises")`).
//! * `asystent` — the AI assistant (docs/EXTENSIONS.md "AI"): `asystent.luau`, `brulion.ai` about
//!   the page on screen.
//! * `nawyki` — the habits (docs/SYNTAX.md §5 "Habits"): the month view, checks written into daily
//!   notes, and the commands `brulion-cli habit …` runs.
//! * `fiszki` — the flashcards (docs/SYNTAX.md "Flashcards"): cards of the Obsidian Spaced
//!   Repetition plugin and of Logseq, FSRS-6, the decks, review and statistics views, and the
//!   commands `brulion-cli card …` runs.

use crate::engine::{DataValue, Extension};
use crate::pageextension::extension_id;

/// A built-in extension with its titles.
#[derive(Debug, Clone)]
pub struct BuiltinExtension {
    pub extension: Extension,
    /// "Gym".
    pub title_en: &'static str,
    /// "Siłownia".
    pub title_pl: &'static str,
}

fn embedded(name: &'static str, text: &'static str) -> DataValue {
    DataValue::Embedded { name, text }
}

/// The built-in extensions, in the C++'s order: the gym, the assistant, the habits, the flashcards.
pub fn builtin_extensions() -> Vec<BuiltinExtension> {
    let mut gym = Extension {
        id: "silownia".into(),
        embedded_source: Some(include_str!(
            "../../../../src/core/extensions/builtin/silownia.luau"
        )),
        permissions: vec!["write".into()],
        ..Extension::default()
    };
    // The catalog (scripts/gym-catalog.py): the exercises, and their instructions by id —
    // brulion.data("instructions", id) gives one exercise's (English; free-exercise-db's), and
    // brulion.data("instructions-pl", id) its Polish translation, written for the common ones
    // only. Parsed when the gym first asks for them, not with the app.
    gym.data.insert(
        "exercises".into(),
        embedded(
            "exercises.json",
            include_str!("../../../../src/core/extensions/builtin/exercises.json"),
        ),
    );
    gym.data.insert(
        "instructions".into(),
        embedded(
            "exercise-instructions.json",
            include_str!("../../../../src/core/extensions/builtin/exercise-instructions.json"),
        ),
    );
    gym.data.insert(
        "instructions-pl".into(),
        embedded(
            "exercise-instructions-pl.json",
            include_str!("../../../../src/core/extensions/builtin/exercise-instructions-pl.json"),
        ),
    );
    // (`app`: its tools for the app itself — settings, a theme, a button, a command —, offered
    // only where the app runs it and the model is on the network: ctx.appTools.)
    let mut assistant = Extension {
        id: "asystent".into(),
        embedded_source: Some(include_str!(
            "../../../../src/core/extensions/builtin/asystent.luau"
        )),
        permissions: vec!["ai".into(), "app".into(), "write".into()],
        ..Extension::default()
    };
    // The extensions' reference (docs/EXTENSIONS.md): the model reads it to write one.
    assistant.data.insert(
        "reference".into(),
        embedded(
            "EXTENSIONS.md",
            include_str!("../../../../docs/EXTENSIONS.md"),
        ),
    );
    let habits = Extension {
        id: "nawyki".into(),
        embedded_source: Some(include_str!(
            "../../../../src/core/extensions/builtin/nawyki.luau"
        )),
        permissions: vec!["write".into()],
        ..Extension::default()
    };
    let cards = Extension {
        id: "fiszki".into(),
        embedded_source: Some(include_str!(
            "../../../../src/core/extensions/builtin/fiszki.luau"
        )),
        permissions: vec!["write".into()],
        ..Extension::default()
    };
    vec![
        BuiltinExtension {
            extension: gym,
            title_en: "Gym",
            title_pl: "Siłownia",
        },
        BuiltinExtension {
            extension: assistant,
            title_en: "AI assistant",
            title_pl: "Asystent AI",
        },
        BuiltinExtension {
            extension: habits,
            title_en: "Habits",
            title_pl: "Nawyki",
        },
        BuiltinExtension {
            extension: cards,
            title_en: "Flashcards",
            title_pl: "Fiszki",
        },
    ]
}

/// One of them by id, or an empty extension (id "") when there is none.
pub fn builtin_extension(id: &str) -> Extension {
    builtin_extensions()
        .into_iter()
        .find(|b| b.extension.id == id)
        .map(|b| b.extension)
        .unwrap_or_default()
}

/// The built-in extension an extension page with id `page_id` overrides: the one whose id or
/// folded title it is ("silownia", "gym" → "silownia"), else "".
pub fn builtin_for(page_id: &str) -> String {
    for b in builtin_extensions() {
        if b.extension.id == page_id
            || extension_id(b.title_en) == page_id
            || extension_id(b.title_pl) == page_id
        {
            return b.extension.id;
        }
    }
    String::new()
}
