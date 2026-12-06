//! Extensions shared between notebooks (`share.h`, docs/EXTENSIONS.md "Sharing between
//! notebooks"): an extension page is copied into another notebook at the same path — with the
//! extension pages its code requires (`brulion.require` with a page's name written out), so that
//! it runs there as here. The copy is a page of that notebook from then on: synced, edited and
//! versioned with it. Settings → Extensions → "Copy to another notebook" (the app approves the
//! copy there for this device: the user chose to run that code) and `brulion-cli extension copy`
//! (which approves nothing).
//!
//! Approvals of this device in a notebook's device state (`pageextension`'s keys) are written by
//! [`approve_in_store`]: the hash, and the code for the next approval's diff.

use std::sync::LazyLock;

use brulion_index::VaultIndex;
use brulion_qtjson::{Object, Value as Json};
use brulion_vault::{ChangeSource, LocalStore, Vault};

use crate::builtin::builtin_for;
use crate::host::{Variant, VariantMap};
use crate::pageextension::{
    PageExtension, approved_code_store_key, approved_store_key, is_extension_page,
    read_page_extension,
};

/// How many approvals a notebook's device state keeps (the newest).
pub const MAX_APPROVALS: usize = 300;

// brulion.require("…"), brulion.require('…'), brulion.require "…" (or the old b.require) — a name
// written out, on one line.
static REQUIRE_CALL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"\b(?:brulion|b)\s*\.\s*require\s*\(?\s*(?:"([^"\n]+)"|'([^'\n]+)')"#)
        .expect("the require pattern is valid")
});

/// The pages `code` requires with a literal name: `brulion.require("Wspólne")` and
/// `brulion.require 'Wspólne'` (a name computed at run time is not found), each once, in order.
pub fn required_names(code: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in REQUIRE_CALL.captures_iter(code) {
        let name = m
            .get(1)
            .or_else(|| m.get(2))
            .map(|g| g.as_str().trim().to_string())
            .unwrap_or_default();
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// What [`copy_extension`] did.
#[derive(Debug, Clone, Default)]
pub struct CopyReport {
    /// Why nothing was copied ("" = it was).
    pub error: String,
    /// Paths written in the target notebook.
    pub written: Vec<String>,
    /// Already there with the same text.
    pub unchanged: Vec<String>,
    /// There with another text and not replaced.
    pub conflicts: Vec<String>,
    /// The extension pages copied (written or unchanged), the first one first.
    pub pages: Vec<PageExtension>,
}

/// Copies the extension page `path` of `index` and the extension pages its code requires (their
/// requirements too) into `target` at the same paths. `replace`: a page there with other text is
/// written over (its old text stays in the target's history), else it is a conflict.
pub fn copy_extension(
    index: &VaultIndex,
    path: &str,
    target: &mut Vault,
    replace: bool,
) -> CopyReport {
    let mut report = CopyReport::default();
    // The page and, breadth first, the extension pages its code requires (each once: a cycle of
    // requires is copied as it is).
    let mut queue: std::collections::VecDeque<String> =
        std::collections::VecDeque::from([brulion_util::paths::normalize(path)]);
    let mut seen: Vec<String> = Vec::new();
    while let Some(current) = queue.pop_front() {
        if seen.contains(&current) {
            continue;
        }
        seen.push(current.clone());
        let Some(note) = index.note(&current).filter(|n| is_extension_page(n)) else {
            if seen.len() == 1 {
                report.error = format!(
                    "“{}” is no extension page",
                    brulion_util::paths::page_title(&current)
                );
                return report;
            }
            continue; // (a required page that is no extension: brulion.require says so where it runs)
        };
        let content = index
            .content(&current)
            .map(|c| c.to_string())
            .unwrap_or_default();
        let page = read_page_extension(&current, note, &content);
        for name in required_names(&page.code) {
            if let Some(required) = index.resolve_link(&name, &current) {
                if brulion_util::paths::is_markdown(&required) {
                    queue.push_back(required.to_string());
                }
            }
        }
        let there = if target.exists(&current) {
            target.read_text(&current)
        } else {
            None
        };
        if there.as_deref() == Some(content.as_str()) {
            report.unchanged.push(current);
            report.pages.push(page);
            continue;
        }
        if there.is_some() && !replace {
            report.conflicts.push(current);
            continue;
        }
        if !target.write_text(&current, &content, ChangeSource::User) {
            report.error = target.error_string().to_string();
            return report;
        }
        report.written.push(current);
        report.pages.push(page);
    }
    report
}

/// The engine's id of an extension page: its own, or the built-in's it overrides.
pub fn run_id_of(page: &PageExtension) -> String {
    let builtin = builtin_for(if page.overrides.is_empty() {
        &page.id
    } else {
        &page.overrides
    });
    if builtin.is_empty() {
        page.id.clone()
    } else {
        builtin
    }
}

fn json_strings(list: &[String]) -> Json {
    Json::Array(list.iter().map(|s| Json::from(s.as_str())).collect())
}

/// Records in `store` (a notebook's device state) that this device approved `page`: its hash
/// among the approved ones (the newest 300 kept) and its code as approved.
pub fn approve_in_store(store: Option<&mut LocalStore>, page: &PageExtension) {
    let Some(store) = store else { return };
    if page.hash.is_empty() {
        return;
    }
    let mut approved: Vec<String> = Vec::new();
    if let Json::Array(items) = store.get(approved_store_key()) {
        for v in &items {
            let hash = v.as_str().unwrap_or("");
            if hash.len() == 64 && hash != page.hash && !approved.iter().any(|a| a == hash) {
                approved.push(hash.to_string());
            }
        }
    }
    approved.push(page.hash.clone());
    while approved.len() > MAX_APPROVALS {
        approved.remove(0);
    }
    store.set(approved_store_key(), json_strings(&approved));
    let mut code = Object::new();
    code.insert("hash", page.hash.as_str());
    code.insert("permissions", json_strings(&page.permissions));
    code.insert("title", page.title.as_str());
    // (Code too long to keep keeps its hash: the next approval shows all of the new code.)
    if page.code.len() <= crate::pageextension::MAX_APPROVED_CODE * 2
        && brulion_util::strings::utf16_len(&page.code) <= crate::pageextension::MAX_APPROVED_CODE
    {
        code.insert("code", page.code.as_str());
    }
    store.set(
        &approved_code_store_key(&run_id_of(page)),
        Json::Object(code),
    );
}

/// The code `store` keeps as last approved for the extension `id`: `{hash, code, permissions,
/// title}`, or an empty map.
pub fn approved_code(store: Option<&LocalStore>, id: &str) -> VariantMap {
    let Some(store) = store else {
        return VariantMap::new();
    };
    let Json::Object(object) = store.get(&approved_code_store_key(id)) else {
        return VariantMap::new();
    };
    if object.value("hash").as_str().is_none_or(|h| h.len() != 64) {
        return VariantMap::new();
    }
    match crate::engine::json_to_variant(&Json::Object(object)) {
        Variant::Map(m) => m,
        _ => VariantMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::required_names;

    #[test]
    fn required_names_are_the_literal_ones() {
        let code = "local a = brulion.require(\"Wspólne\")\nlocal b = b.require 'Inne'\nbrulion.require(name)\nbrulion.require(\"Wspólne\")\n";
        assert_eq!(required_names(code), vec!["Wspólne", "Inne"]);
    }
}
