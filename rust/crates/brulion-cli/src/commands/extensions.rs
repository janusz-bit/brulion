//! Extensions (`commands_extensions.cpp`, docs/CLI.md "Extensions", docs/EXTENSIONS.md): what an
//! AI agent needs to write one — the reference (`extension docs`), the extensions there are
//! (`list`, `show`), the code tried in a sandbox without approval and without writing (`check`,
//! `run`, `eval`: a fresh engine over a dry-run [`NotebookHost`], writes reported as diffs), the
//! page written (`write`), approval diff (`diff`), device settings (`settings`), and copying to
//! another notebook (`copy`). Nothing here approves code: the app runs a page's new code only
//! after the user approves it on that device.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use brulion_extensions::builtin::{
    BuiltinExtension, builtin_extension, builtin_extensions, builtin_for,
};
use brulion_extensions::pageextension::{
    DiffKind, PageExtension, approved_store_key, code_diff, extension_id, extension_page_text,
    is_extension_page, off_store_key, permissions_from, read_page_extension,
};
use brulion_extensions::share::{approved_code, copy_extension, required_names};
use brulion_extensions::{Variant, resolved_data};
use brulion_markdown::{is_encrypted_note_path, parse_note};
use brulion_notebook::{Current, WriteOptions, device_state_path, dialect_config, planned_page};
use brulion_qt::{clean_path, eq_ignoring_case};
use brulion_qtjson::{Object, Value};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::to_lower;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};

use crate::commands::common::{fail_with, int, problem_error, variant_array_json};
use crate::context::Call;
use crate::notes::{trimmed, unreadable_error};
use crate::types::{
    CliError, CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_USAGE,
};

// ---- the reference --------------------------------------------------------------------------------

/// `docs/EXTENSIONS.md`, bundled with the built-in assistant extension.
fn reference() -> String {
    let assistant = builtin_extension("asystent");
    assistant
        .data
        .get("reference")
        .map(|d| resolved_data(d).to_qstring())
        .unwrap_or_default()
}

struct DocHeading {
    line: usize,
    level: usize,
    text: String,
}

fn doc_headings(lines: &[&str]) -> Vec<DocHeading> {
    let mut out = Vec::new();
    let mut fence = String::new(); // open code block's fence ("```", "````", "~~~"); "" = none
    for (i, &l) in lines.iter().enumerate() {
        let first = l.chars().next();
        let run = match first {
            Some(c @ ('`' | '~')) => l.chars().take_while(|&ch| ch == c).count(),
            _ => 0,
        };
        if run >= 3
            && let Some(c) = first
        {
            let rest = &l[run..];
            // A fence (CommonMark): no backtick after a backtick run ("```` ```luau ````" is prose).
            if fence.is_empty() && !(c == '`' && rest.contains('`')) {
                fence = l[..run].to_owned();
                continue;
            }
            if !fence.is_empty()
                && fence.starts_with(c)
                && run >= fence.len()
                && trimmed(rest).is_empty()
            {
                fence.clear();
                continue;
            }
        }
        if !fence.is_empty() || !l.starts_with('#') {
            continue;
        }
        let level = l.bytes().take_while(|&b| b == b'#').count();
        if level > 6 || level >= l.len() || l.as_bytes()[level] != b' ' {
            continue;
        }
        out.push(DocHeading {
            line: i,
            level,
            text: trimmed(&l[level + 1..]).to_owned(),
        });
    }
    out
}

pub(crate) fn extension_docs(call: &mut Call<'_>) -> CommandResult {
    let doc = reference();
    if doc.is_empty() {
        return call.fail(
            EXIT_INTERNAL,
            "no_reference",
            &tr!(
                "brulion::cli",
                "The extension reference is missing from this build"
            ),
            Object::new(),
        );
    }
    let lines: Vec<&str> = doc.split('\n').collect();
    let all = doc_headings(&lines);
    let sections: Vec<Value> = all
        .iter()
        .filter(|h| (2..=3).contains(&h.level))
        .map(|h| Value::from(h.text.as_str()))
        .collect();
    let wanted = fold_key(trimmed(&call.str("section")));
    if wanted.is_empty() {
        let mut o = Object::new();
        o.insert("sections", sections);
        o.insert("text", doc.as_str());
        return call.ok(o, &doc);
    }
    let mut parts: Vec<String> = Vec::new();
    let mut found: Vec<Value> = Vec::new();
    let mut k = 0;
    while k < all.len() {
        let h = &all[k];
        if h.level < 2 || !fold_key(&h.text).contains(&wanted) {
            k += 1;
            continue;
        }
        let mut end = lines.len();
        for next in &all[k + 1..] {
            if next.level <= h.level {
                end = next.line;
                break;
            }
        }
        parts.push(trimmed(&lines[h.line..end].join("\n")).to_owned());
        found.push(Value::from(h.text.as_str()));
        // Its subsections are in it already.
        while k + 1 < all.len() && all[k + 1].line < end {
            k += 1;
        }
        k += 1;
    }
    if parts.is_empty() {
        let mut details = Object::new();
        details.insert("sections", sections);
        return call.fail(
            EXIT_NOT_FOUND,
            "section_not_found",
            &tr!(
                "brulion::cli",
                "No section of the extension reference is called %1",
                call.str("section")
            ),
            details,
        );
    }
    let text = format!("{}\n", parts.join("\n\n"));
    let mut o = Object::new();
    o.insert("sections", found);
    o.insert("text", text.as_str());
    call.ok(o, &text)
}

// ---- the extensions of the notebook ---------------------------------------------------------------

#[derive(Default)]
struct Trust {
    approved: HashSet<String>,
    off: HashSet<String>,
}

/// What the app approved and switched off on this device plus `.brulion/config.json`'s disabled list.
fn trust(call: &mut Call<'_>) -> Trust {
    let mut t = Trust::default();
    let Some(nb) = call.nb() else {
        return t;
    };
    let (_, disabled_cfg) = crate::commands::config::read_extension_toggles(nb.vault());
    for id in disabled_cfg {
        t.off.insert(id);
    }
    let store = nb.vault().store_ref();
    if !store.is_persistent() {
        return t;
    }
    if let Some(items) = store.get(approved_store_key()).as_array() {
        for h in items {
            t.approved.insert(h.to_qstring());
        }
    }
    if let Some(items) = store.get(off_store_key()).as_array() {
        for id in items {
            t.off.insert(id.to_qstring());
        }
    }
    t
}

/// An extension: a page of the notebook or a built-in one.
#[derive(Clone, Default)]
struct Target {
    is_page: bool,
    page: PageExtension,
    content: String,
    builtin: String,
    run_id: String,
    state: String,
    file_hash: String,
    exists: bool,
}

fn builtin_info(id: &str) -> Option<BuiltinExtension> {
    builtin_extensions()
        .into_iter()
        .find(|b| b.extension.id == id)
}

fn page_target(path: &str, note: &brulion_markdown::ParsedNote, content: &str) -> Target {
    let page = read_page_extension(path, note, content);
    let builtin = builtin_for(if page.overrides.is_empty() {
        &page.id
    } else {
        &page.overrides
    });
    let run_id = if builtin.is_empty() {
        page.id.clone()
    } else {
        builtin.clone()
    };
    Target {
        is_page: true,
        page,
        content: content.to_owned(),
        builtin,
        run_id,
        state: String::new(),
        file_hash: String::new(),
        exists: true,
    }
}

/// Every extension page, by path, with its state on this device (as Settings → Extensions shows
/// it; a built-in switched off in the app's settings is not known here).
fn extension_pages(call: &mut Call<'_>) -> Vec<Target> {
    let mut out = Vec::new();
    let found = {
        let Some(nb) = call.nb() else {
            return out;
        };
        let mut paths_found = Vec::new();
        nb.index().for_each_note(|path, note| {
            if is_extension_page(note) {
                paths_found.push(path.to_owned());
            }
        });
        paths_found.sort_by(|a, b| utf16_cmp(a, b));
        paths_found
    };
    let t = trust(call);
    let Some(nb) = call.nb() else {
        return out;
    };
    let mut taken = HashSet::new();
    for path in found {
        let Some(note) = nb.index().note(&path).cloned() else {
            continue;
        };
        let content = nb.index().content(&path);
        let mut target = page_target(&path, &note, content.as_deref().unwrap_or(""));
        target.file_hash = nb.read(&path).hash;
        if target.page.blocks == 0 {
            target.state = "problem".into();
        } else if taken.contains(&target.run_id) {
            target.state = "duplicate".into();
        } else if t.off.contains(&target.run_id) {
            target.state = "off".into();
        } else {
            target.state = if t.approved.contains(&target.page.hash) {
                "approved".into()
            } else {
                "approval".into()
            };
        }
        if target.page.blocks > 0 {
            taken.insert(target.run_id.clone());
        }
        out.push(target);
    }
    out
}

/// The extension `name` names: a page by its id, title or path (the one that runs when several
/// share an id), else a built-in by its id or title; `None` + `call.error`.
fn find_extension(call: &mut Call<'_>, name: &str, builtins: bool) -> Option<Target> {
    let raw = trimmed(name);
    if raw.is_empty() {
        call.set_error(
            EXIT_USAGE,
            "name_required",
            &tr!(
                "brulion::cli",
                "Which extension? (extension list shows them)"
            ),
            Object::new(),
        );
        return None;
    }
    let id = extension_id(raw);
    let folded = fold_key(raw);
    let pages = extension_pages(call);
    if call.error.is_some() {
        return None;
    }
    for t in pages {
        if t.page.id == id
            || fold_key(&t.page.title) == folded
            || eq_ignoring_case(&t.page.path, raw)
            || eq_ignoring_case(paths::strip_markdown_extension(&t.page.path), raw)
        {
            return Some(t);
        }
    }
    if builtins {
        for b in builtin_extensions() {
            if b.extension.id == id
                || extension_id(b.title_en) == id
                || extension_id(b.title_pl) == id
            {
                return Some(Target {
                    is_page: false,
                    builtin: b.extension.id.clone(),
                    run_id: b.extension.id,
                    state: "builtin".into(),
                    exists: true,
                    ..Target::default()
                });
            }
        }
    }
    // A page of that name that is no extension says so.
    let warnings = call.warnings.clone();
    let page_ref = call.page(raw, false);
    call.error = None;
    call.warnings = warnings;
    if let Some(r) = page_ref
        && r.exists
    {
        // One that cannot be read may be an extension or not: it is an `io_error`.
        call.read_note(&r.path)?;
        let mut details = Object::new();
        details.insert("path", r.path.as_str());
        call.set_error(
            EXIT_NOT_FOUND,
            "not_an_extension",
            &tr!(
                "brulion::cli",
                "%1 is no extension page: tag it #extension (extension write makes one)",
                r.path
            ),
            details,
        );
    } else {
        let mut details = Object::new();
        details.insert("name", raw);
        call.set_error(
            EXIT_NOT_FOUND,
            "extension_not_found",
            &tr!(
                "brulion::cli",
                "No extension %1 (extension list shows them)",
                raw
            ),
            details,
        );
    }
    None
}

fn string_array(items: &[String]) -> Vec<Value> {
    items.iter().map(|s| Value::from(s.as_str())).collect()
}

fn target_json(t: &Target) -> Object {
    if !t.is_page {
        let b = builtin_info(&t.builtin);
        let mut o = Object::new();
        o.insert("id", t.builtin.as_str());
        o.insert("builtin", true);
        o.insert("title", b.as_ref().map_or("", |info| info.title_en));
        o.insert("titlePl", b.as_ref().map_or("", |info| info.title_pl));
        o.insert(
            "permissions",
            b.as_ref()
                .map(|info| string_array(&info.extension.permissions))
                .unwrap_or_default(),
        );
        o.insert("state", t.state.as_str());
        return o;
    }
    let mut o = Object::new();
    o.insert("id", t.page.id.as_str());
    o.insert("title", t.page.title.as_str());
    o.insert("permissions", string_array(&t.page.permissions));
    o.insert("description", t.page.description.as_str());
    o.insert("blocks", int(t.page.blocks));
    o.insert("problems", string_array(&t.page.problems));
    o.insert("codeHash", t.page.hash.as_str());
    if t.exists {
        o.insert("path", t.page.path.as_str());
        o.insert("hash", t.file_hash.as_str());
    }
    if !t.state.is_empty() {
        o.insert("state", t.state.as_str());
    }
    if !t.builtin.is_empty() {
        o.insert("overrides", t.builtin.as_str());
    }
    if let Some(first) = t.page.first_line {
        o.insert("firstCodeLine", int(first + 1));
    }
    o
}

fn title_of(t: &Target) -> &str {
    if t.is_page { &t.page.title } else { &t.builtin }
}

pub(crate) fn extension_list(call: &mut Call<'_>) -> CommandResult {
    let pages = extension_pages(call);
    if call.error.is_some() {
        return call.failed();
    }
    let mut list = Vec::new();
    let mut text = String::new();
    let mut overridden_by: HashMap<String, String> = HashMap::new();
    for t in &pages {
        list.push(Value::Object(target_json(t)));
        text.push_str(&format!("{}  {}  {}\n", t.page.id, t.state, t.page.path));
        if !t.builtin.is_empty()
            && t.state != "duplicate"
            && !overridden_by.contains_key(&t.builtin)
        {
            overridden_by.insert(t.builtin.clone(), t.page.path.clone());
        }
    }
    let disabled_cfg = call
        .nb()
        .map(|nb| crate::commands::config::read_extension_toggles(nb.vault()).1)
        .unwrap_or_default();
    let mut builtins = Vec::new();
    for b in builtin_extensions() {
        let enabled = !disabled_cfg.contains(&b.extension.id);
        let mut o = Object::new();
        o.insert("id", b.extension.id.as_str());
        o.insert("title", b.title_en);
        o.insert("titlePl", b.title_pl);
        o.insert("enabled", enabled);
        o.insert("permissions", string_array(&b.extension.permissions));
        if let Some(by) = overridden_by.get(&b.extension.id) {
            o.insert("overriddenBy", by.as_str());
        }
        builtins.push(Value::Object(o));
        text.push_str(&format!(
            "{}  builtin{}\n",
            b.extension.id,
            if enabled { "" } else { "  off" }
        ));
    }
    let mut out = Object::new();
    out.insert("pages", list);
    out.insert("builtins", builtins);
    call.ok(out, &text)
}

pub(crate) fn extension_show(call: &mut Call<'_>) -> CommandResult {
    let name = call.str("name");
    let Some(t) = find_extension(call, &name, true) else {
        return call.failed();
    };
    let mut o = target_json(&t);
    if t.is_page {
        o.insert("code", t.page.code.as_str());
        o.insert("content", t.content.as_str());
        return call.ok(o, &t.content);
    }
    let b = builtin_extension(&t.builtin);
    o.insert("runtime", "wasm");
    o.insert("permissions", string_array(&b.permissions));
    let data_keys: Vec<Value> = b.data.keys().map(|k| Value::from(k.as_str())).collect();
    o.insert("data", data_keys);
    let message = tr!(
        "brulion::cli",
        "Built-in extension \"%1\" is a compiled WASM plugin with no embedded Luau source; use `brulion-cli wasm check/run %1`",
        &t.builtin
    );
    call.fail(EXIT_USAGE, "builtin_no_luau_source", &message, o)
}

// ---- the sandbox ------------------------------------------------------------------------------------

/// The check of a legacy Luau extension page: Luau execution was removed in Plugin Kernel Stage 2.
fn check_json(call: &mut Call<'_>, t: &Target) -> (Object, bool) {
    let mut o = target_json(t);
    if call.nb().is_none() {
        return (o, false);
    }
    o.insert("loaded", false);
    let mut err = Object::new();
    err.insert("status", "luau_removed");
    err.insert(
        "message",
        "Luau scripting was removed in Plugin Kernel Stage 2; use `brulion-cli wasm check` for WebAssembly plugins",
    );
    o.insert("error", err);
    (o, false)
}

/// A page text being checked (not saved): the page `name` would be, at `path`.
fn unsaved_target(call: &mut Call<'_>, path: &str, content: &str) -> Option<Target> {
    let time_zone = call.ctx.now().time_zone;
    let dialect = {
        let nb = call.nb()?;
        dialect_config(nb.vault().config())
    };
    let note = parse_note(path, content, &dialect, &time_zone);
    if !is_extension_page(&note) {
        call.set_error(
            EXIT_USAGE,
            "not_an_extension_page",
            &tr!(
                "brulion::cli",
                "The text is no extension page: it needs the tag in its properties (tags: [extension])"
            ),
            Object::new(),
        );
        return None;
    }
    let mut t = page_target(path, &note, content);
    t.exists = false;
    Some(t)
}

/// The folder new extension pages go to, in the notebook's language (as the app's New extension).
fn extension_folder(call: &Call<'_>) -> &'static str {
    if call.ctx.language() == "pl" {
        "Rozszerzenia"
    } else {
        "Extensions"
    }
}

pub(crate) fn extension_check(call: &mut Call<'_>) -> CommandResult {
    let name = call.str("name");
    let t = if call.args.contains_key("content") || call.ctx.globals.stdin_text {
        let content = call.text("content");
        let mut path = find_extension(call, &name, false)
            .map(|e| e.page.path)
            .unwrap_or_default();
        call.error = None;
        if path.is_empty() {
            let folder = extension_folder(call);
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            path = planned_page(nb.vault(), &name, Some(folder)).path;
            if path.is_empty() {
                return call.fail(
                    EXIT_USAGE,
                    "name_required",
                    &tr!("brulion::cli", "Which extension? Give its title"),
                    Object::new(),
                );
            }
        }
        unsaved_target(call, &path, &content)
    } else {
        find_extension(call, &name, true)
    };
    let Some(t) = t else {
        return call.failed();
    };
    let (o, loaded) = check_json(call, &t);
    if call.error.is_some() {
        return call.failed();
    }
    for p in &t.page.problems {
        call.warn("extension_problem", p, Object::new());
    }
    if !loaded {
        return call.fail(
            EXIT_PARSE,
            "extension_error",
            &tr!(
                "brulion::cli",
                "The extension does not load: %1",
                o.value("error").get("message").to_qstring()
            ),
            o,
        );
    }
    let text = tr!(
        "brulion::cli",
        "%1 loads: %2 commands, %3 views, %4 hooks\n",
        title_of(&t),
        o.value("commands").as_array().map_or(0, Vec::len),
        o.value("views").as_array().map_or(0, Vec::len),
        o.value("hooks").as_array().map_or(0, Vec::len)
    );
    call.ok(o, &text)
}

// ---- running ------------------------------------------------------------------------------------------

pub(crate) fn extension_run(call: &mut Call<'_>) -> CommandResult {
    let _ = call.str("name");
    call.fail(
        EXIT_USAGE,
        "luau_removed",
        &tr!(
            "brulion::cli",
            "Luau scripting was removed in Plugin Kernel Stage 2; use `brulion-cli wasm run` for WebAssembly plugins"
        ),
        Object::new(),
    )
}

pub(crate) fn extension_eval(call: &mut Call<'_>) -> CommandResult {
    let _ = call.text("code");
    call.fail(
        EXIT_USAGE,
        "luau_removed",
        &tr!(
            "brulion::cli",
            "Luau scripting was removed in Plugin Kernel Stage 2; use WebAssembly plugins with `brulion-cli wasm`"
        ),
        Object::new(),
    )
}

// ---- writing ------------------------------------------------------------------------------------------

fn words_of(list: &str) -> Vec<String> {
    let cleaned: String = list.chars().filter(|&c| c != '[' && c != ']').collect();
    cleaned
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

pub(crate) fn extension_write(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let name = trimmed(&call.str("name")).to_owned();
    let has_content = call.args.contains_key("content") || call.ctx.globals.stdin_text;
    let has_code = call.args.contains_key("code");
    if has_content == has_code {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!(
                "brulion::cli",
                "Give either the whole page (--content, --stdin) or its code (--code)"
            ),
            Object::new(),
        );
    }
    // The page: an extension page of that name, else a new one (in Extensions/ unless the name has
    // a folder or --folder says otherwise). A page of that name that is no extension is refused.
    let existing = find_extension(call, &name, false);
    let lookup = call.error.take();
    if existing.is_none()
        && let Some(err) = lookup
    {
        if err.code == "not_an_extension" {
            return fail_with(
                CliError::new(EXIT_CONFLICT, &err.code, err.message).with_details(err.details),
            );
        }
        if err.code != "extension_not_found" {
            return fail_with(err);
        }
    }
    let path = if let Some(ex) = &existing {
        if trimmed(&call.str("expectHash")).is_empty() {
            let mut details = Object::new();
            details.insert("path", ex.page.path.as_str());
            return call.fail(
                EXIT_CONFLICT,
                "hash_required",
                &tr!(
                    "brulion::cli",
                    "%1 exists: replacing it needs --expect-hash with its hash (extension show)",
                    ex.page.path
                ),
                details,
            );
        }
        ex.page.path.clone()
    } else {
        let mut folder = trimmed(&call.str("folder")).to_owned();
        if folder.is_empty() && !name.contains('/') {
            folder = extension_folder(call).to_owned();
        }
        if folder == "." {
            folder.clear();
        }
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        // A folder the command makes is named as `folder create` names it (docs/SYNTAX.md §1).
        let folder = brulion_notebook::pages::destination_folder(nb.vault(), &folder);
        let planned = planned_page(nb.vault(), &name, Some(folder.as_str()));
        if planned.path.is_empty() {
            return fail_with(problem_error(&planned.problem));
        }
        if planned.existing && is_encrypted_note_path(&planned.path) {
            let _ = call.is_encrypted(&planned.path);
            return call.failed();
        }
        let current = if planned.existing {
            nb.read(&planned.path)
        } else {
            Current::default()
        };
        // A page there that cannot be read is no page to write an extension over.
        if let Some(reason) = &current.read_error {
            return CommandResult::failure(unreadable_error(&planned.path, reason));
        }
        if current.exists {
            let mut details = Object::new();
            details.insert("path", planned.path.as_str());
            return call.fail(
                EXIT_CONFLICT,
                "not_an_extension",
                &tr!(
                    "brulion::cli",
                    "%1 is no extension page: tag it #extension (extension write makes one)",
                    planned.path
                ),
                details,
            );
        }
        planned.path
    };
    let content = if has_content {
        call.text("content")
    } else {
        // From the code: the description and permissions of the page it replaces unless given.
        let mut description = call.str("description");
        let mut permissions = words_of(&call.str("permissions"));
        if let Some(ex) = &existing {
            if !call.args.contains_key("description") {
                description = ex.page.description.clone();
            }
            if !call.args.contains_key("permissions") {
                permissions = ex.page.permissions.clone();
            }
        }
        let mut unknown = Vec::new();
        let _ = permissions_from(&permissions, Some(&mut unknown));
        if !unknown.is_empty() {
            return call.fail(
                EXIT_USAGE,
                "unknown_permission",
                &tr!(
                    "brulion::cli",
                    "Unknown permission %1: write, ai",
                    unknown.join(", ")
                ),
                Object::new(),
            );
        }
        let text = extension_page_text(
            &call.ctx.language(),
            &description,
            &permissions,
            &call.str("code"),
        );
        if existing.is_some() {
            call.warn(
                "page_replaced",
                &tr!(
                    "brulion::cli",
                    "The whole page is written anew: give --content to keep its text"
                ),
                Object::new(),
            );
        }
        text
    };
    let Some(target) = unsaved_target(call, &path, &content) else {
        return call.failed();
    };
    let (check, loaded) = check_json(call, &target);
    if call.error.is_some() {
        return call.failed();
    }
    if !loaded && !call.flag("force") {
        return call.fail(
            EXIT_PARSE,
            "extension_error",
            &tr!(
                "brulion::cli",
                "Not written: the extension does not load: %1 (--force writes it anyway)",
                check.value("error").get("message").to_qstring()
            ),
            check,
        );
    }
    for p in &target.page.problems {
        call.warn("extension_problem", p, Object::new());
    }
    let options = WriteOptions {
        expect_hash: to_lower(trimmed(&call.str("expectHash"))),
        may_create: existing.is_none(),
        ..WriteOptions::default()
    };
    let Some(written) = call.edit(&path, options, &mut |_, _, _| Some(content.clone())) else {
        return call.failed();
    };
    let mut o = call.write_json(&written);
    o.insert("id", target.page.id.as_str());
    o.insert("title", target.page.title.as_str());
    o.insert("check", check);
    let approved = trust(call).approved.contains(&target.page.hash);
    o.insert("approved", approved);
    if !approved && !call.dry_run() {
        call.warn(
            "needs_approval",
            &tr!(
                "brulion::cli",
                "The app runs this code once the user approves it on that device: Settings → Extensions, or Run on the page's state line"
            ),
            Object::new(),
        );
    }
    call.ok(o, &format!("{}\n", written.path))
}

// ---- approval, settings, sharing ------------------------------------------------------------------

/// The code of an extension page against the version approved on this device (what the app's
/// "Read and run" shows): `lines` `[{kind, text, line, count}]`, `added`, `removed`.
pub(crate) fn extension_diff(call: &mut Call<'_>) -> CommandResult {
    let name = call.str("name");
    let Some(t) = find_extension(call, &name, false) else {
        return call.failed();
    };
    let before = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let store = nb.vault().store_ref();
        approved_code(store.is_persistent().then_some(store), &t.run_id)
    };
    let kept = before.contains_key("code");
    let old = before
        .get("code")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let mut lines = Vec::new();
    let mut text = Vec::new();
    let mut added = 0i64;
    let mut removed = 0i64;
    for l in code_diff(if kept { &old } else { "" }, &t.page.code, 3) {
        let kind = match l.kind {
            DiffKind::Same => "same",
            DiffKind::Added => "added",
            DiffKind::Removed => "removed",
            DiffKind::Skipped => "skipped",
        };
        let mut lo = Object::new();
        lo.insert("kind", kind);
        lo.insert("text", l.text.as_str());
        lo.insert("line", int(l.line));
        lo.insert("count", int(l.count));
        lines.push(Value::Object(lo));
        match l.kind {
            DiffKind::Same => text.push(format!("  {}", l.text)),
            DiffKind::Added => {
                text.push(format!("+ {}", l.text));
                added += 1;
            }
            DiffKind::Removed => {
                text.push(format!("- {}", l.text));
                removed += 1;
            }
            DiffKind::Skipped => {
                text.push(tr!("brulion::cli", "… unchanged lines: %1", l.count));
            }
        }
    }
    let mut o = target_json(&t);
    o.insert("approvedBefore", !before.is_empty());
    o.insert(
        "approvedHash",
        before
            .get("hash")
            .map(Variant::to_qstring)
            .unwrap_or_default(),
    );
    o.insert(
        "approvedPermissions",
        variant_array_json(before.get("permissions").unwrap_or(&Variant::Null)),
    );
    o.insert("approved", trust(call).approved.contains(&t.page.hash));
    o.insert("added", added);
    o.insert("removed", removed);
    o.insert("lines", lines);
    if before.is_empty() {
        call.warn(
            "never_approved",
            &tr!(
                "brulion::cli",
                "Nothing of this extension was approved on this device: all of its code is new"
            ),
            Object::new(),
        );
    } else if !kept {
        call.warn(
            "approved_code_not_kept",
            &tr!(
                "brulion::cli",
                "The approved version was too long to keep: all of the code is shown"
            ),
            Object::new(),
        );
    }
    call.ok(o, &format!("{}\n", text.join("\n")))
}

/// The settings of a legacy Luau extension (removed in Plugin Kernel Stage 2).
pub(crate) fn extension_settings(call: &mut Call<'_>) -> CommandResult {
    let _ = call.str("name");
    call.fail(
        EXIT_USAGE,
        "luau_removed",
        &tr!(
            "brulion::cli",
            "Luau scripting was removed in Plugin Kernel Stage 2; use WebAssembly plugins with `brulion-cli wasm`"
        ),
        Object::new(),
    )
}

/// An extension page — with the pages its code requires — copied into another notebook at the same
/// path (`share`). Nothing is approved there: that notebook's app asks as for any code.
pub(crate) fn extension_copy(call: &mut Call<'_>) -> CommandResult {
    let name = call.str("name");
    let Some(t) = find_extension(call, &name, false) else {
        return call.failed();
    };
    if !t.is_page {
        return call.fail(
            EXIT_USAGE,
            "not_a_page",
            &tr!(
                "brulion::cli",
                "A built-in extension is in every notebook: extension write its page"
            ),
            Object::new(),
        );
    }
    let raw_to = trimmed(&call.str("to")).to_owned();
    let to = clean_path(&call.ctx.absolute_file_path(&raw_to));
    if raw_to.is_empty() || !Path::new(&to).is_dir() {
        return call.fail(
            EXIT_USAGE,
            "no_notebook",
            &tr!("brulion::cli", "--to is the folder of another notebook"),
            Object::new(),
        );
    }
    let same = call
        .nb()
        .is_some_and(|nb| clean_path(nb.vault().root_path()) == to);
    if same {
        return call.fail(
            EXIT_USAGE,
            "same_notebook",
            &tr!("brulion::cli", "--to is this notebook: choose another"),
            Object::new(),
        );
    }
    if call.dry_run() {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        // What would be copied, without opening the other notebook for writing.
        let mut would = vec![t.page.path.clone()];
        for req in required_names(&t.page.code) {
            if let Some(p) = nb.index().resolve_link(&req, &t.page.path) {
                would.push(p.to_string());
            }
        }
        let mut o = Object::new();
        o.insert("wouldCopy", string_array(&would));
        o.insert("to", to.as_str());
        return call.ok(o, &format!("{}\n", would.join("\n")));
    }
    let app_data_dir = call.ctx.app_data_dir();
    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let state_dir = device_state_path(fs.as_ref(), &app_data_dir, &to);
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut target = Vault::new(&to, &state_dir, fs, clock);
    if let Err(error) = target.open() {
        let msg = if error.is_empty() {
            tr!("brulion::cli", "The notebook %1 cannot be opened", to)
        } else {
            error
        };
        return call.fail(EXIT_INTERNAL, "open_failed", &msg, Object::new());
    }
    let replace = call.flag("replace");
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let rep = copy_extension(nb.index(), &t.page.path, &mut target, replace);
    if !rep.error.is_empty() {
        return call.fail(EXIT_INTERNAL, "copy_failed", &rep.error, Object::new());
    }
    let mut o = Object::new();
    o.insert("to", to.as_str());
    o.insert("written", string_array(&rep.written));
    o.insert("unchanged", string_array(&rep.unchanged));
    o.insert("conflicts", string_array(&rep.conflicts));
    if !rep.conflicts.is_empty() {
        return call.fail(
            EXIT_CONFLICT,
            "conflict",
            &tr!(
                "brulion::cli",
                "A page there has other text: %1 (--replace writes over it; its text stays in that notebook's history)",
                rep.conflicts.join(", ")
            ),
            o,
        );
    }
    if !rep.written.is_empty() {
        call.warn(
            "needs_approval",
            &tr!(
                "brulion::cli",
                "The app runs the copy once the user approves it on each device of that notebook"
            ),
            Object::new(),
        );
    }
    let text = if rep.written.is_empty() {
        String::new()
    } else {
        format!("{}\n", rep.written.join("\n"))
    };
    call.ok(o, &text)
}

/// `extension toggle <id> --enable|--disable` — enables or disables a built-in extension,
/// Luau extension page, or WASM plugin note in `.brulion/config.json`.
pub(crate) fn extension_toggle(call: &mut Call<'_>) -> CommandResult {
    let raw_id = trimmed(&call.str("id")).to_owned();
    let enable = call.flag("enable");
    let disable = call.flag("disable");
    if enable == disable {
        return call.fail(
            EXIT_USAGE,
            "invalid_arguments",
            &tr!(
                "brulion::cli",
                "Specify exactly one of --enable or --disable"
            ),
            Object::new(),
        );
    }
    if raw_id.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "name_required",
            &tr!(
                "brulion::cli",
                "Which extension? (extension list shows them)"
            ),
            Object::new(),
        );
    }

    let canonical = crate::commands::config::canonical_builtin_alias(&raw_id).to_owned();
    let (resolved_id, is_builtin) = if let Some(target) = find_extension(call, &canonical, true) {
        (target.run_id, !target.is_page)
    } else {
        // Also allow toggling special-folder WASM plugin notes by id/title/path.
        let prev_err = call.error.take();
        let wasm_match = call.nb().and_then(|nb| {
            let idx = nb.index();
            let wanted_norm = paths::normalize(&canonical);
            let wanted_fold = fold_key(&canonical);
            let wanted_id = extension_id(&canonical);
            for shared in idx.paths().iter() {
                let path = shared.as_ref();
                let Some(note) = idx.note(path) else {
                    continue;
                };
                let content_arc = idx.content(path);
                let content = content_arc.as_deref().unwrap_or("");
                if !brulion_wasm_plugins::is_wasm_plugin_page(path, note, content) {
                    continue;
                }
                let page = brulion_wasm_plugins::read_wasm_plugin_page(path, note, content);
                if path.eq_ignore_ascii_case(&wanted_norm)
                    || page.id == wanted_id
                    || fold_key(&page.title) == wanted_fold
                {
                    return Some(page.id);
                }
            }
            None
        });
        if let Some(id) = wasm_match {
            (id, false)
        } else {
            call.error = prev_err;
            return call.failed();
        }
    };

    crate::commands::config::apply_extension_toggle(call, &resolved_id, enable, is_builtin)
}
