//! Trash management commands: `trash list`, `trash restore <name>`, `trash empty`.

use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::{ChangeSource, FileStat, Vault};

use crate::commands::common::int;
use crate::commands::pages::iso_of;
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

const TRASH_PREFIX: &str = ".trash/";

fn trash_item_json(vault: &Vault, stat: &FileStat) -> Object {
    let info = vault.trash_info(&stat.path);
    let rel_name = stat.path.strip_prefix(TRASH_PREFIX).unwrap_or(&stat.path);
    let mut o = Object::new();
    o.insert("path", stat.path.as_str());
    o.insert("name", rel_name);
    o.insert("original", info.original.as_str());
    o.insert("size", stat.size);
    o.insert("modified", iso_of(stat.mtime));
    if let Some(deleted_ms) = info.deleted_at_ms {
        let stamp = iso_of(deleted_ms);
        if !stamp.is_empty() {
            o.insert("deletedAt", stamp);
        }
    }
    o
}

/// Validates a trash lookup argument against traversal and control chars.
fn validate_trash_arg(raw: &str) -> Result<String, (&'static str, String)> {
    let clean = trimmed(raw);
    if clean.is_empty() {
        return Err(("name_required", tr!("brulion::cli", "Which trashed item?")));
    }
    if clean.contains('\0')
        || clean.contains('\\')
        || clean.starts_with('/')
        || clean.split('/').any(|seg| seg == "..")
    {
        return Err((
            "invalid_path",
            tr!("brulion::cli", "Invalid trash path: %1", clean),
        ));
    }
    Ok(paths::normalize(clean))
}

/// Resolves a user-supplied trash identifier against the items currently in `.trash/`.
fn resolve_trash_item(
    vault: &Vault,
    normalized: &str,
) -> Result<String, (i32, &'static str, String, Object)> {
    let items = vault.trash();
    let lower = to_lower(normalized);

    // 1. Exact `.trash/...` path match (exact or case-insensitive).
    if let Some(found) = items.iter().find(|s| s.path == normalized) {
        return Ok(found.path.clone());
    }
    if let Some(found) = items.iter().find(|s| to_lower(&s.path) == lower) {
        return Ok(found.path.clone());
    }

    // 2. Relative name inside `.trash/` (without `.trash/` prefix).
    let prefixed = format!("{TRASH_PREFIX}{normalized}");
    let prefixed_lower = to_lower(&prefixed);
    if let Some(found) = items
        .iter()
        .find(|s| s.path == prefixed || to_lower(&s.path) == prefixed_lower)
    {
        return Ok(found.path.clone());
    }

    // 3. Original path match (with or without `.md`).
    let stripped = paths::strip_markdown_extension(normalized);
    let stripped_lower = to_lower(stripped);
    let matches: Vec<&FileStat> = items
        .iter()
        .filter(|s| {
            let orig = vault.trash_info(&s.path).original;
            to_lower(&orig) == lower
                || to_lower(paths::strip_markdown_extension(&orig)) == stripped_lower
        })
        .collect();

    match matches.as_slice() {
        [single] => Ok(single.path.clone()),
        [] => {
            let mut details = Object::new();
            details.insert("name", normalized);
            Err((
                EXIT_NOT_FOUND,
                "trash_item_not_found",
                tr!("brulion::cli", "No trashed item matching %1", normalized),
                details,
            ))
        }
        many => {
            let mut details = Object::new();
            details.insert("name", normalized);
            let candidates: Vec<Value> = many
                .iter()
                .map(|s| Value::Object(trash_item_json(vault, s)))
                .collect();
            details.insert("candidates", candidates);
            Err((
                EXIT_CONFLICT,
                "ambiguous_trash_item",
                tr!(
                    "brulion::cli",
                    "Several trashed items match %1: name the full .trash/ path",
                    normalized
                ),
                details,
            ))
        }
    }
}

/// `trash list [--limit N]`.
pub(super) fn trash_list(call: &mut Call<'_>) -> CommandResult {
    let limit = call.integer("limit", 0);
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let all = vault.trash();
    let total = all.len();

    let mut out = Vec::new();
    let mut text = String::new();
    for stat in &all {
        if limit > 0 && i64::try_from(out.len()).unwrap_or(0) >= i64::from(limit) {
            break;
        }
        let obj = trash_item_json(vault, stat);
        let name = obj.value("name").to_qstring();
        let original = obj.value("original").to_qstring();
        text.push_str(&format!("{name}  (<- {original})\n"));
        out.push(Value::Object(obj));
    }
    if out.is_empty() {
        text = format!("{}\n", tr!("brulion::cli", "Trash is empty"));
    }
    let mut res = Object::new();
    res.insert("total", int(total));
    res.insert("items", out);
    call.ok(res, &text)
}

/// `trash restore <name>`.
pub(super) fn trash_restore(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("name");
    let normalized = match validate_trash_arg(&raw) {
        Ok(p) => p,
        Err((code, msg)) => return call.fail(EXIT_USAGE, code, &msg, Object::new()),
    };
    let dry = call.dry_run();
    let matched = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        match resolve_trash_item(nb.vault(), &normalized) {
            Ok(path) => path,
            Err((exit, code, msg, details)) => return call.fail(exit, code, &msg, details),
        }
    };

    if dry {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let info = vault.trash_info(&matched);
        let target_exists = !info.original.is_empty() && vault.exists(&info.original);
        let mut o = Object::new();
        o.insert("trashPath", matched.as_str());
        o.insert("original", info.original.as_str());
        o.insert("restored", false);
        o.insert("targetExists", target_exists);
        o.insert("dryRun", true);
        return call.ok(o, &format!("{}\n", info.original));
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let info = vault.trash_info(&matched);
    let restored = vault.restore(&matched, ChangeSource::User);
    if restored.is_empty() {
        let err = vault.error_string().to_owned();
        let msg = if err.is_empty() {
            tr!("brulion::cli", "Could not restore %1 from trash", matched)
        } else {
            err
        };
        let mut details = Object::new();
        details.insert("trashPath", matched.as_str());
        return call.fail(EXIT_INTERNAL, "restore_failed", &msg, details);
    }

    let mut o = Object::new();
    o.insert("trashPath", matched.as_str());
    o.insert("original", info.original.as_str());
    o.insert("restoredPath", restored.as_str());
    o.insert("restored", true);
    call.ok(o, &format!("{restored}\n"))
}

/// `trash empty` (`destructive: true`).
pub(super) fn trash_empty(call: &mut Call<'_>) -> CommandResult {
    let dry = call.dry_run();
    let items = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        nb.vault().trash()
    };
    let count = items.len();
    let bytes: i64 = items.iter().map(|s| s.size.max(0)).sum();
    let files: Vec<Value> = items.iter().map(|s| Value::from(s.path.as_str())).collect();

    if dry {
        let mut o = Object::new();
        o.insert("emptied", false);
        o.insert("dryRun", true);
        o.insert("count", int(count));
        o.insert("bytes", bytes);
        o.insert("files", files);
        return call.ok(
            o,
            &tr!("brulion::cli", "Would delete %1 trashed item(s)\n", count),
        );
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    if !vault.empty_trash() {
        let err = vault.error_string().to_owned();
        let msg = if err.is_empty() {
            tr!("brulion::cli", "Could not empty the trash")
        } else {
            err
        };
        return call.fail(EXIT_INTERNAL, "empty_trash_failed", &msg, Object::new());
    }

    let mut o = Object::new();
    o.insert("emptied", true);
    o.insert("count", int(count));
    o.insert("bytes", bytes);
    o.insert("files", files);
    call.ok(
        o,
        &tr!("brulion::cli", "Emptied trash (%1 item(s))\n", count),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_traversal_trash_paths() {
        assert_eq!(validate_trash_arg("   ").unwrap_err().0, "name_required");
        assert_eq!(
            validate_trash_arg("../secret.md").unwrap_err().0,
            "invalid_path"
        );
        assert_eq!(
            validate_trash_arg("/etc/passwd").unwrap_err().0,
            "invalid_path"
        );
        assert_eq!(validate_trash_arg("a\\b.md").unwrap_err().0, "invalid_path");
        assert_eq!(
            validate_trash_arg(".trash/Żółw.md").unwrap(),
            ".trash/Żółw.md"
        );
    }
}
