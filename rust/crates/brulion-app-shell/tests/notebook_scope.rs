//! Every RPC method is either about the open notebook or about the app: a window whose notebook is
//! not the open one is refused the former (`src-tauri/src/notebook_windows.rs`).

use std::collections::BTreeSet;

use brulion_app_shell::{RPC_METHODS, is_about_open_notebook, is_same_notebook};

/// Answered to every window. A new entry reads and writes nothing of a notebook but one the call
/// names itself, by its folder.
const ABOUT_THE_APP: &[&str] = &[
    "lock.status",
    "lock.unlock",
    "lock.lock",
    "lock.activity",
    "vault.open",
    "vault.create",
    "vault.delete",
    "vault.openDocs",
];

/// Refused to a window whose notebook is not the open one.
#[rustfmt::skip]
const ABOUT_THE_NOTEBOOK: &[(&str, &[&str])] = &[
    ("app", &["bootstrap"]),
    ("theme", &["getCssVariables", "setAppearance", "resetLook"]),
    ("vault", &["close", "status", "getConfig", "setConfig"]),
    ("tree", &["list"]),
    ("folder", &["create", "rename", "move", "delete"]),
    ("journal", &["list", "dayPage", "dayContext", "capture"]),
    ("page", &["read", "write", "append", "unappend", "create", "followLink", "rename", "move", "delete", "backlinks", "outline", "richBlocks", "toggleFavorite", "setProperty", "deleteProperty", "qr", "merge", "extract", "createUnique", "random", "linkMention", "saveAttachment"]),
    ("editor", &["open", "blocks", "command", "blockRefs", "headings", "inputRule", "pasteHtml"]),
    ("tasks", &["list", "toggle", "add", "update", "timeSummary", "savedQueries", "saveQuery", "deleteQuery"]),
    ("calendar", &["range"]),
    ("search", &["query", "savedList", "save", "delete"]),
    ("tags", &["list", "rename", "blocks"]),
    ("graph", &["data", "saveConfig"]),
    ("commands", &["list", "run"]),
    ("tabs", &["state", "open", "close", "select", "pin"]),
    ("sync", &["status", "trigger"]),
    ("agents", &["list", "send", "fork", "rename", "delete", "recordTurn", "presets.list", "presets.save", "presets.delete"]),
    ("settings", &["get", "set"]),
    ("extensions", &["list", "toggle", "runCommand", "getSource", "saveSource", "restoreBuiltIn", "approvalReview", "approveVersion", "getSettings", "setSetting", "resetSettings", "contributions", "activateContribution", "answerQuestion", "sandboxRenderView", "sandboxEvalConsole"]),
    ("macros", &["list", "save", "delete", "expand"]),
    ("backups", &["list", "create", "restore", "saveConfig", "delete", "runScheduled", "restoreFromFile"]),
    ("io", &["formats", "exportPlan", "analyzeCsv", "importFiles", "exportPage"]),
    ("projects", &["list"]),
    ("flashcards", &["due", "review", "undo", "stats", "getSettings", "saveSettings", "fitFsrs", "saveOcclusion"]),
    ("habits", &["summary", "toggle", "create", "update", "delete", "log"]),
    ("gym", &["summary", "logSet", "startPlan", "toggleExercise", "logWeight", "exercises"]),
    ("canvas", &["read", "save", "list"]),
    ("conflicts", &["list", "resolve"]),
    ("replace", &["preview", "apply", "undo"]),
    ("attachments", &["list"]),
    ("lock", &["configure"]),
    ("encryption", &["status", "unlockNote", "lockNote", "encryptNote", "decryptNotePermanently", "encryptInline", "decryptInline"]),
    ("notifications", &["list", "markAllRead"]),
    ("trash", &["list", "restore", "deletePermanent", "empty"]),
    ("history", &["list", "read", "restore"]),
    ("cleanup", &["scan", "trash"]),
    ("periodic", &["list", "open"]),
    ("templates", &["list", "createPage", "saveFromPage", "insert"]),
    ("stats", &["summary"]),
    ("dates", &["parse"]),
    ("vim", &["feed", "reset"]),
    ("comments", &["list", "add", "resolve", "delete"]),
    ("themes", &["list", "apply"]),
    ("drawing", &["list", "read", "save", "importExcalidraw"]),
    ("bases", &["list", "evaluate", "save", "saveCells"]),
    ("properties", &["list", "manage"]),
    ("bookmarks", &["list", "save"]),
    ("snippets", &["list", "save", "toggle", "delete"]),
    ("hotkeys", &["list", "set", "resetAll"]),
    ("workspaces", &["list", "save"]),
    ("format", &["convert"]),
    ("qr", &["encode", "receive"]),
    ("spell", &["check", "checkBatch", "suggest", "addWord", "ignoreWord", "getConfig", "setConfig"]),
    ("writing", &["presets", "diff", "request", "finish"]),
    ("table", &["mutate", "exportCsv"]),
    ("pages", &["listMeta", "bulkAction"]),
    ("layout", &["get", "set", "reset"]),
    ("media", &["modelsStatus", "modelAction"]),
    ("widgets", &["snapshot", "applyInbox"]),
    ("reminders", &["snooze", "dismissMissed"]),
    ("runtime", &["inspect"]),
    ("plugin", &["docs.list", "docs.read"]),
    ("plugins", &["profile.get", "profile.setDeviceOverride", "toolsets.set"]),
];

#[test]
fn every_method_is_about_the_notebook_or_the_app() {
    let mut decided = BTreeSet::new();
    for method in ABOUT_THE_APP {
        assert!(!is_about_open_notebook(method), "{method} is about the app");
        assert!(decided.insert((*method).to_owned()), "{method} is twice");
    }
    for (namespace, names) in ABOUT_THE_NOTEBOOK {
        for name in *names {
            let method = format!("{namespace}.{name}");
            assert!(
                is_about_open_notebook(&method),
                "{method} is about the notebook"
            );
            assert!(decided.insert(method.clone()), "{method} is twice");
        }
    }
    let table: BTreeSet<String> = RPC_METHODS.iter().map(|m| (*m).to_owned()).collect();
    let undecided: Vec<&String> = table.difference(&decided).collect();
    assert!(
        undecided.is_empty(),
        "say whether these methods are about the open notebook: {undecided:?}"
    );
    let gone: Vec<&String> = decided.difference(&table).collect();
    assert!(gone.is_empty(), "no method of the table: {gone:?}");
}

#[test]
fn a_method_nobody_decided_on_is_about_the_notebook() {
    assert!(is_about_open_notebook("page.nowaMetoda"));
    assert!(is_about_open_notebook(""));
}

#[test]
fn a_notebook_is_named_by_its_folder() {
    assert!(is_same_notebook(
        "/dom/Żółty notatnik",
        "/dom/Żółty notatnik/"
    ));
    assert!(!is_same_notebook("/dom/Żółty notatnik", "/dom/Żółty"));
    assert!(!is_same_notebook("/dom/Notatnik", "/dom/Notatnik/Praca"));
}
