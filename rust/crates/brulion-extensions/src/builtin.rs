//! The extensions that come with Brulion (`builtin/`): trusted
//! code, written only with the public API (docs/EXTENSIONS.md). Their sources and data are
//! compressed at build time (`build.rs`, raw DEFLATE) into `.rodata` and inflated lazily only when
//! loaded or read.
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

use std::sync::OnceLock;

use crate::engine::{DataValue, Extension, inflate_deflate};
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

const BUILTIN_META: &[(&str, &str, &str, &str)] = &[
    ("silownia", "Gym", "Siłownia", "Training"),
    ("asystent", "AI assistant", "Asystent AI", "KI-Assistent"),
    ("nawyki", "Habits", "Nawyki", "Gewohnheiten"),
    ("fiszki", "Flashcards", "Fiszki", "Lernkarten"),
];

fn embedded_compressed(name: &'static str, deflate: &'static [u8]) -> DataValue {
    DataValue::EmbeddedCompressed { name, deflate }
}

fn inflate_cached(slot: &'static OnceLock<String>, deflate: &'static [u8]) -> &'static str {
    slot.get_or_init(|| {
        let bytes = inflate_deflate(deflate);
        String::from_utf8(bytes).expect("built-in extension source is valid UTF-8")
    })
    .as_str()
}

fn build_gym() -> Extension {
    static SRC: OnceLock<String> = OnceLock::new();
    let mut gym = Extension {
        id: "silownia".into(),
        embedded_source: Some(inflate_cached(
            &SRC,
            include_bytes!(concat!(env!("OUT_DIR"), "/silownia.luau.deflate")),
        )),
        permissions: vec!["write".into()],
        ..Extension::default()
    };
    // The catalog (scripts/gym-catalog.py): the exercises, and their instructions by id —
    // brulion.data("instructions", id) gives one exercise's (English; free-exercise-db's), and
    // brulion.data("instructions-pl", id) its Polish translation, written for the common ones
    // only. Inflated and parsed when the gym first asks for them, not with the app.
    gym.data.insert(
        "exercises".into(),
        embedded_compressed(
            "exercises.json",
            include_bytes!(concat!(env!("OUT_DIR"), "/exercises.json.deflate")),
        ),
    );
    gym.data.insert(
        "instructions".into(),
        embedded_compressed(
            "exercise-instructions.json",
            include_bytes!(concat!(
                env!("OUT_DIR"),
                "/exercise-instructions.json.deflate"
            )),
        ),
    );
    gym.data.insert(
        "instructions-pl".into(),
        embedded_compressed(
            "exercise-instructions-pl.json",
            include_bytes!(concat!(
                env!("OUT_DIR"),
                "/exercise-instructions-pl.json.deflate"
            )),
        ),
    );
    gym
}

fn build_assistant() -> Extension {
    static SRC: OnceLock<String> = OnceLock::new();
    // (`app`: its tools for the app itself — settings, a theme, a button, a command —, offered
    // only where the app runs it and the model is on the network: ctx.appTools.)
    let mut assistant = Extension {
        id: "asystent".into(),
        embedded_source: Some(inflate_cached(
            &SRC,
            include_bytes!(concat!(env!("OUT_DIR"), "/asystent.luau.deflate")),
        )),
        permissions: vec!["ai".into(), "app".into(), "write".into()],
        ..Extension::default()
    };
    // The extensions' reference (docs/EXTENSIONS.md): the model reads it to write one.
    assistant.data.insert(
        "reference".into(),
        embedded_compressed(
            "EXTENSIONS.md",
            include_bytes!(concat!(env!("OUT_DIR"), "/EXTENSIONS.md.deflate")),
        ),
    );
    assistant
}

fn build_habits() -> Extension {
    static SRC: OnceLock<String> = OnceLock::new();
    Extension {
        id: "nawyki".into(),
        embedded_source: Some(inflate_cached(
            &SRC,
            include_bytes!(concat!(env!("OUT_DIR"), "/nawyki.luau.deflate")),
        )),
        permissions: vec!["write".into()],
        ..Extension::default()
    }
}

fn build_cards() -> Extension {
    static SRC: OnceLock<String> = OnceLock::new();
    Extension {
        id: "fiszki".into(),
        embedded_source: Some(inflate_cached(
            &SRC,
            include_bytes!(concat!(env!("OUT_DIR"), "/fiszki.luau.deflate")),
        )),
        permissions: vec!["write".into()],
        ..Extension::default()
    }
}

/// The built-in extensions, in the C++'s order: the gym, the assistant, the habits, the flashcards.
pub fn builtin_extensions() -> Vec<BuiltinExtension> {
    vec![
        BuiltinExtension {
            extension: build_gym(),
            title_en: "Gym",
            title_pl: "Siłownia",
        },
        BuiltinExtension {
            extension: build_assistant(),
            title_en: "AI assistant",
            title_pl: "Asystent AI",
        },
        BuiltinExtension {
            extension: build_habits(),
            title_en: "Habits",
            title_pl: "Nawyki",
        },
        BuiltinExtension {
            extension: build_cards(),
            title_en: "Flashcards",
            title_pl: "Fiszki",
        },
    ]
}

/// One of them by id, or an empty extension (id "") when there is none.
pub fn builtin_extension(id: &str) -> Extension {
    match id {
        "silownia" => build_gym(),
        "asystent" => build_assistant(),
        "nawyki" => build_habits(),
        "fiszki" => build_cards(),
        _ => Extension::default(),
    }
}

/// The built-in extension an extension page with id `page_id` overrides: the one whose id or
/// folded title it is ("silownia", "gym", "training" → "silownia"), else "".
pub fn builtin_for(page_id: &str) -> String {
    if page_id.is_empty() {
        return String::new();
    }
    let folded = extension_id(page_id);
    for &(id, title_en, title_pl, title_de) in BUILTIN_META {
        if id == page_id
            || extension_id(title_en) == page_id
            || extension_id(title_pl) == page_id
            || extension_id(title_de) == page_id
            || id == folded
            || extension_id(title_en) == folded
            || extension_id(title_pl) == folded
            || extension_id(title_de) == folded
        {
            return id.to_string();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_for_recognizes_english_polish_and_german_shadow_titles() {
        for (input, expected) in [
            ("silownia", "silownia"),
            ("gym", "silownia"),
            ("Gym", "silownia"),
            ("Siłownia", "silownia"),
            ("training", "silownia"),
            ("Training", "silownia"),
            ("asystent", "asystent"),
            ("ai-assistant", "asystent"),
            ("asystent-ai", "asystent"),
            ("ki-assistent", "asystent"),
            ("KI-Assistent", "asystent"),
            ("nawyki", "nawyki"),
            ("habits", "nawyki"),
            ("gewohnheiten", "nawyki"),
            ("Gewohnheiten", "nawyki"),
            ("fiszki", "fiszki"),
            ("flashcards", "fiszki"),
            ("lernkarten", "fiszki"),
            ("Lernkarten", "fiszki"),
            ("licznik-slow", ""),
            ("", ""),
        ] {
            assert_eq!(builtin_for(input), expected, "input={input:?}");
        }
    }
}
