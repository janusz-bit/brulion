//! Canonical gym exercise catalog and Polish instruction data checks (execution tests live in
//! `brulion-wasm-plugins/tests/silownia_wasm.rs`).

use std::collections::BTreeSet;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::{VariantExt, resolved_data};

const ID: &str = "silownia";

/// Polish instructions (`exercise-instructions-pl.json`): every exercise with English instructions
/// has them in Polish too, step for step, written in Polish (diacritics), metric units only, none
/// left empty.
#[test]
fn polish_instructions_match_the_english() {
    // (Files, read when asked for: resolved_data() is what brulion.data() gives.)
    let data = builtin_extension(ID).data;
    let polish = resolved_data(&data["instructions-pl"]).to_map();
    let english = resolved_data(&data["instructions"]).to_map();
    let catalog = resolved_data(&data["exercises"]).to_map();
    let ids: BTreeSet<String> = catalog
        .get("exercises")
        .map(|e| e.to_list())
        .unwrap_or_default()
        .iter()
        .map(|e| e.get("id").to_qstring())
        .collect();
    // Every exercise with English instructions has them in Polish too.
    for key in english.keys() {
        assert!(polish.contains_key(key), "{key}");
    }
    // Metric units only: no inches, feet, pounds, miles or yards.
    let imperial = regex::Regex::new(
        r"[0-9](?-u:\s)*(?:cal[ei]?|stóp|stopy|funt(?:y|ów)?|mil[ei]?|jard(?:y|ów)?)(?-u:\b)",
    )
    .unwrap();
    let diacritics = regex::Regex::new("[ąćęłńóśźż]").unwrap();
    let mut with_diacritics = 0;
    for (id, value) in &polish {
        assert!(ids.contains(id), "{id}");
        let steps = value.to_list();
        assert!(english.contains_key(id), "{id}");
        assert_ne!(steps.len(), 0, "{id}");
        let original = english[id].to_list();
        assert_eq!(steps.len(), original.len(), "{id}");
        for (step, orig) in steps.iter().zip(&original) {
            let text = step.to_qstring();
            assert!(
                text.chars().count() >= 5 && text == text.trim(),
                "{id}: {text}"
            );
            assert_ne!(text, orig.to_qstring(), "{id}");
            assert!(!imperial.is_match(&text), "{id}: {text}");
        }
        if diacritics.is_match(&steps[0].to_qstring()) {
            with_diacritics += 1;
        }
    }
    assert!(with_diacritics >= polish.len() * 9 / 10);
}
