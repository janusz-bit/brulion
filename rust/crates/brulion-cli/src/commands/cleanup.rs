//! The clean-up: `cleanup list`, `cleanup trash <path>` (docs/CLI.md; docs/UI.md "Cleaning up").
//! What is offered is the core's decision (`brulion_notebook::scan_cleanup`), as in the app.

use brulion_extensions::pageextension::{is_extension_page, is_page_extension};
use brulion_notebook::{AllLocked, CleanupHost, CleanupScan, load_favorites, scan_cleanup};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::paths;

use crate::commands::common::int;
use crate::commands::pages::delete_path;
use crate::context::Call;
use crate::types::{CommandResult, EXIT_CONFLICT, EXIT_NOT_FOUND};

fn bytes(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// What the clean-up offers at this moment; encrypted notes are locked here.
fn scan(call: &mut Call<'_>) -> Option<CleanupScan> {
    let nb = call.nb()?;
    nb.vault().rescan();
    let favorites = load_favorites(nb.vault());
    let (vault, index) = nb.vault_and_index();
    Some(scan_cleanup(
        vault,
        index,
        &mut CleanupHost {
            favorites: &favorites,
            is_extension: &|note| is_extension_page(note) || is_page_extension(note),
            secrets: &mut AllLocked,
        },
    ))
}

/// What kept files off the list: `unread`, `lockedNotes`, `withheld` and `uncertain`, as in the
/// app's `cleanup.scan`.
fn insert_unread(o: &mut Object, scan: &CleanupScan) {
    let unread: Vec<Value> = scan
        .unread
        .iter()
        .map(|file| {
            let mut entry = Object::new();
            entry.insert("path", file.path.as_str());
            entry.insert("reason", file.reason.name());
            entry.insert("namesUnknown", file.names_unknown);
            Value::Object(entry)
        })
        .collect();
    o.insert("unread", unread);
    o.insert("lockedNotes", int(scan.locked_notes));
    o.insert("withheld", int(scan.withheld.len()));
    o.insert("uncertain", scan.is_uncertain());
}

fn warn_unread(call: &mut Call<'_>, scan: &CleanupScan) {
    for file in &scan.unread {
        let mut details = Object::new();
        details.insert("path", file.path.as_str());
        details.insert("reason", file.reason.name());
        details.insert("namesUnknown", file.names_unknown);
        let path = if file.path.is_empty() {
            "."
        } else {
            &file.path
        };
        let message = if file.names_unknown {
            tr!(
                "brulion::cli",
                "Cannot read all of %1 (%2): files listed here may be used there",
                path,
                file.reason.name()
            )
        } else {
            tr!(
                "brulion::cli",
                "Cannot read %1 (%2): what its text names is not listed",
                path,
                file.reason.name()
            )
        };
        call.warn("unread_file", &message, details);
    }
    if scan.locked_notes > 0 {
        let mut details = Object::new();
        details.insert("lockedNotes", int(scan.locked_notes));
        call.warn(
            "locked_notes",
            &tr!(
                "brulion::cli",
                "Notes with locked encrypted text: %1. Files listed here may be used there; the app reads them while they are unlocked",
                scan.locked_notes
            ),
            details,
        );
    }
}

/// `cleanup list`.
pub(super) fn cleanup_list(call: &mut Call<'_>) -> CommandResult {
    let Some(scan) = scan(call) else {
        return call.failed();
    };
    let mut items = Vec::new();
    let mut text = String::new();
    let mut total: u64 = 0;
    for item in &scan.items {
        let mut o = Object::new();
        o.insert("path", item.file.path.as_str());
        o.insert(
            "kind",
            if item.file.attachment {
                "attachment"
            } else {
                "orphanPage"
            },
        );
        o.insert("sizeBytes", bytes(item.size_bytes));
        if !item.file.attachment {
            o.insert("openTasks", int(item.file.open_tasks));
            o.insert("reminders", int(item.file.reminders));
        }
        items.push(Value::Object(o));
        total = total.saturating_add(item.size_bytes);
        text.push_str(&item.file.path);
        text.push('\n');
    }
    if items.is_empty() {
        text = if scan.withheld.is_empty() {
            tr!("brulion::cli", "Nothing to clean up")
        } else {
            tr!(
                "brulion::cli",
                "Nothing is listed: some files could not be read (see the warnings)"
            )
        };
        text.push('\n');
    }
    warn_unread(call, &scan);
    let mut o = Object::new();
    o.insert("items", items);
    o.insert("totalBytes", bytes(total));
    insert_unread(&mut o, &scan);
    call.ok(o, &text)
}

/// `cleanup trash <path>`: like `file delete`, but only what `cleanup list` would list now.
pub(super) fn cleanup_trash(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("path");
    let Some(path) = call.exact_vault_path(&raw) else {
        return call.failed();
    };
    // Before the scan: nothing of ours writes between the look and the move.
    if !call.dry_run() && !call.lock() {
        return call.failed();
    }
    let Some(scan) = scan(call) else {
        return call.failed();
    };
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let spelled = nb.vault().existing_case(&path);
    let there = !paths::is_ignored(&spelled) && nb.vault().exists(&spelled);
    let mut details = Object::new();
    details.insert("path", spelled.as_str());
    if !there {
        return call.fail(
            EXIT_NOT_FOUND,
            "file_not_found",
            &tr!("brulion::cli", "No file %1", path),
            details,
        );
    }
    if scan.items.iter().any(|item| item.file.path == spelled) {
        warn_unread(call, &scan); // (it may be used where nothing can be read)
        return delete_path(call, &spelled);
    }
    insert_unread(&mut details, &scan);
    let (code, message) = if scan.withheld.contains(&spelled) {
        (
            "may_be_used",
            tr!(
                "brulion::cli",
                "%1 stays: a file that may use it cannot be read (see `cleanup list`)",
                spelled
            ),
        )
    } else {
        (
            "in_use",
            tr!(
                "brulion::cli",
                "%1 stays: something uses it, or it is never cleaned up",
                spelled
            ),
        )
    };
    call.fail(EXIT_CONFLICT, code, &message, details)
}
