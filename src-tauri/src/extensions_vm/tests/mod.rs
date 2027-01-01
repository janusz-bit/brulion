//! Unit & integration tests for the sandboxed Luau/WASM Extensions VM.

mod policy_and_approval;
mod questions;
mod reactions_events;
mod reactions_limits;
mod reactions_support;
mod sandbox_and_builtins;
mod wasm_and_app_api;

use std::fs;
use std::path::Path;

use brulion_app_shell::UiLanguage;
use brulion_app_shell::ext_registry::builtin_extension_title;
use serde_json::{Value as JsonValue, json};

use super::EnabledMap;
use super::dto::{ExtNodeDto, ExtVmListDto, ExtensionRuntimeDto};
use super::policy::{EXT_APPROVALS_REL, parse_approvals, source_fingerprint};
use super::session::VmSession;
use super::worker::list_without_vault;

/// As `brulion-app-shell` reads the file: an entry that is not understood approves nothing and
/// does not take the others with it.
#[test]
fn an_approval_that_is_not_understood_leaves_the_others() {
    let raw = json!({ "approvals": {
        "Wtyczki/Żółw.md": { "hash": "abc", "source": "x", "approvedAtMs": "wczoraj" },
        "Wtyczki/Duży.md": { "hash": "def", "source": "" },
        "Wtyczki/Zły.md": { "hash": 5, "source": "x" },
        "Wtyczki/Zły kod.md": { "hash": "abc", "source": 5 },
        "Wtyczki/Bez kodu.md": { "hash": "abc" },
        "Wtyczki/Pusty.md": { "hash": "", "source": "x" },
        "Wtyczki/Inny.md": "abc",
    } });
    let approved = parse_approvals(raw.to_string().as_bytes());
    assert_eq!(
        approved.into_iter().collect::<Vec<_>>(),
        [
            // Its code had no room in the file (`MAX_APPROVED_SOURCES` in the shell).
            ("Wtyczki/Duży.md".to_owned(), "def".to_owned()),
            ("Wtyczki/Żółw.md".to_owned(), "abc".to_owned()),
        ]
    );
    assert!(parse_approvals(b"{ \"approvals\": {").is_empty());
}

/// The list of extensions names the built-ins as the rest of the interface does
/// (`brulion-app-shell`'s `builtin_extension_title`), and the German flashcards are
/// "Lernkarten" in their description too.
#[test]
fn builtin_names_come_from_the_shell_registry() {
    for (locale, lang) in [
        ("pl", UiLanguage::Pl),
        ("en", UiLanguage::En),
        ("de", UiLanguage::De),
    ] {
        let list = list_without_vault(locale, &EnabledMap::new());
        for id in ["silownia", "asystent", "nawyki", "fiszki"] {
            let ext = list
                .extensions
                .iter()
                .find(|e| e.id == id)
                .unwrap_or_else(|| panic!("{id} ({locale})"));
            assert_eq!(
                ext.name,
                builtin_extension_title(id, lang),
                "{id} ({locale})"
            );
            assert!(!ext.description.trim().is_empty(), "{id} ({locale})");
            assert!(
                !format!("{} {}", ext.name, ext.description).contains("Karteikarte"),
                "{id} ({locale}): {} — {}",
                ext.name,
                ext.description
            );
        }
    }
    let german = list_without_vault("de", &EnabledMap::new());
    let cards = german
        .extensions
        .iter()
        .find(|e| e.id == "fiszki")
        .expect("fiszki");
    assert_eq!(cards.name, "Lernkarten");
    assert!(
        cards.description.contains("Lernkarten"),
        "{}",
        cards.description
    );
}

/// Records the approval `extensions.approveVersion` writes for the file as it is now.
pub(crate) fn approve(root: &Path, rel: &str) {
    let text = fs::read_to_string(root.join(rel)).expect("read file to approve");
    let file = root.join(EXT_APPROVALS_REL);
    let mut doc: JsonValue = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| json!({ "approvals": {} }));
    doc["approvals"][rel] = json!({
        "hash": source_fingerprint(&text),
        "source": text,
        "permissions": [],
        "approvedAtMs": 0,
    });
    fs::create_dir_all(file.parent().expect("approvals folder")).expect("create .brulion");
    fs::write(
        &file,
        serde_json::to_vec_pretty(&doc).expect("encode approvals"),
    )
    .expect("write approvals");
}

pub(super) fn switches(entries: &[(&str, bool)]) -> EnabledMap {
    entries
        .iter()
        .map(|(id, on)| ((*id).to_owned(), *on))
        .collect()
}

pub(super) fn listed<'a>(list: &'a ExtVmListDto, id: &str) -> &'a ExtensionRuntimeDto {
    list.extensions
        .iter()
        .find(|e| e.id == id)
        .unwrap_or_else(|| panic!("{id} is not listed: {:?}", list.extensions))
}

pub(super) fn is_loaded(session: &VmSession, id: &str) -> bool {
    session.wasm_engine.is_loaded(id)
}

pub(crate) fn wasm_fixture_bytes(file: &str) -> Vec<u8> {
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../rust/crates/brulion-wasm-plugins/tests/fixtures")
        .join(file);
    fs::read(&wasm_path).unwrap_or_else(|e| panic!("read WASM fixture {file}: {e}"))
}

pub(crate) fn wasm_note(file: &str, title: &str, permissions: &[&str], overrides: &str) -> String {
    let wasm_bytes = wasm_fixture_bytes(file);
    brulion_wasm_plugins::pack_wasm_plugin_note(
        &wasm_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: title.into(),
            description: format!("WASM fixture {file}"),
            permissions: permissions.iter().map(|s| (*s).to_owned()).collect(),
            overrides: overrides.into(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack wasm plugin note")
}

pub(super) fn hello_wasm_note() -> String {
    wasm_note("example_hello.wasm", "Hello", &["write"], "")
}

pub(super) fn find_button_by_action<'a>(
    node: &'a ExtNodeDto,
    target: &str,
) -> Option<&'a JsonValue> {
    match node {
        ExtNodeDto::Button {
            action_id, payload, ..
        } if action_id == target => Some(payload),
        ExtNodeDto::Stack { children }
        | ExtNodeDto::Card { children }
        | ExtNodeDto::Row { children, .. }
        | ExtNodeDto::Grid { children, .. } => {
            for child in children {
                if let Some(found) = find_button_by_action(child, target) {
                    return Some(found);
                }
            }
            None
        }
        ExtNodeDto::Header { button, .. } => button
            .as_deref()
            .and_then(|b| find_button_by_action(b, target)),
        _ => None,
    }
}
