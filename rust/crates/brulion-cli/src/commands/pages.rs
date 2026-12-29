//! Commands on pages and folders: page list/read/create/append/write/rename/move/delete, folder
//! list/create/move/rename/delete, file delete (`commands_pages.cpp`).

use brulion_dates::iso_date;
use brulion_markdown::{
    is_encrypted_note_path, note_mode_name, parse_note, parse_note_mode, resolve_note_mode,
};
use brulion_notebook::{
    PathProblem, PathProblemKind, RelocationImpact, ResolvedStatus, WriteOptions, append_block,
    block_from_text, block_json, create_folder, create_page, delete_path as notebook_delete,
    dialect_config, folder_info, folder_paths, format_block_ref, hidden_typed_segment, move_path,
    new_page_text, next_free_page_path, planned_folder, planned_page, relocation_impact,
    rename_folder, rename_page, renamed_path, resolve,
};
use brulion_qtjson::{Object, Value};
use brulion_text::compare_names;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::to_lower;
use brulion_vault::fs::local_time;
use brulion_vault::{ChangeSource, FileStat, Vault};
use jiff::tz::TimeZone;

use crate::commands::common::{
    appended_line, backlinks_json, creating_journal, insert_under, int, parts, problem_error,
    variant_json,
};
use crate::context::Call;
use crate::notes::{line_ref, trimmed};
use crate::output::unified_diff;
use crate::types::{CommandResult, EXIT_NOT_FOUND, EXIT_USAGE};

/// "yyyy-MM-dd HH:mm" of a modification time in ms since the epoch, "" for none.
pub(super) fn iso_of(mtime: i64) -> String {
    if mtime <= 0 {
        return String::new();
    }
    match local_time(mtime, &TimeZone::system()) {
        Some(dt) => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            dt.year(),
            dt.month(),
            dt.day(),
            dt.hour(),
            dt.minute()
        ),
        None => String::new(),
    }
}

/// What a relocation does.
enum Run {
    Move(String),
    RenamePage(String),
    RenameFolder(String),
}

fn strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

fn relocation_json(
    from: &str,
    impact: &RelocationImpact,
    moved: Option<&brulion_notebook::Relocation>,
) -> Object {
    let mut o = Object::new();
    o.insert("from", from);
    o.insert(
        "path",
        moved.map_or(impact.path.as_str(), |m| m.path.as_str()),
    );
    o.insert("links", int(impact.links));
    o.insert("tags", int(impact.tags));
    o.insert("queries", int(impact.queries));
    o.insert("notes", int(impact.notes));
    o.insert("settings", strings(&impact.specials));
    let Some(moved) = moved else {
        // The dry run: every note that would be rewritten, as a diff (a moved one from its old
        // path to its new one).
        let mut changes = Vec::new();
        let mut diff = String::new();
        for r in &impact.rewrites {
            let new_path = if r.new_path == r.path {
                ""
            } else {
                r.new_path.as_str()
            };
            let d = unified_diff(&r.before, &r.after, &r.path, new_path);
            if d.is_empty() {
                continue;
            }
            let mut change = Object::new();
            change.insert("path", r.path.as_str());
            change.insert("newPath", r.new_path.as_str());
            change.insert("diff", d.as_str());
            changes.push(Value::Object(change));
            diff.push_str(&d);
        }
        o.insert("dryRun", true);
        o.insert("changes", changes);
        o.insert("diff", diff);
        if !impact.not_utf8.is_empty() {
            o.insert("notUtf8", strings(&impact.not_utf8));
        }
        return o;
    };
    o.insert("rewritten", strings(&moved.rewritten));
    if !moved.not_utf8.is_empty() {
        o.insert("notUtf8", strings(&moved.not_utf8));
    }
    let mut rebased = Vec::new();
    for r in &moved.rebased {
        let mut setting = Object::new();
        setting.insert("setting", r.key.as_str());
        setting.insert("value", r.value.as_str());
        rebased.push(Value::Object(setting));
    }
    o.insert("rebased", rebased);
    if !moved.config_error.is_empty() {
        o.insert("configError", moved.config_error.as_str());
    }
    o
}

/// The warning of a relocation that leaves notes as they are: `paths` name a moved file but are
/// not UTF-8, so rewriting their links would lose bytes (docs/CLI.md "Writing safely").
fn warn_not_utf8(call: &mut Call<'_>, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let mut details = Object::new();
    details.insert("paths", strings(paths));
    call.warn(
        "not_utf8",
        &tr!(
            "brulion::cli",
            "Not UTF-8, so left as they are (their links and tags are not rewritten): %1",
            paths.join(", ")
        ),
        details,
    );
}

/// Move or rename `from` to `to` (a relocation the core plans), dry-run aware.
fn relocate(call: &mut Call<'_>, from: &str, to: &str, run: &Run) -> CommandResult {
    // Every linking note known: the index is read first.
    if parts(call).is_none() || !call.lock() {
        return call.failed();
    }
    let dry = call.dry_run();
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let impact = relocation_impact(vault, Some(&*index), from, to);
    if !impact.ok {
        return CommandResult::failure(problem_error(&impact.problem));
    }
    if dry {
        warn_not_utf8(call, &impact.not_utf8);
        return call.ok(relocation_json(from, &impact, None), "");
    }
    let moved = match run {
        Run::Move(folder) => {
            move_path(vault, Some(&*index), from, folder, ChangeSource::User, None)
        }
        Run::RenamePage(title) => rename_page(
            vault,
            Some(&*index),
            from,
            title,
            false,
            ChangeSource::User,
            None,
        ),
        Run::RenameFolder(name) => rename_folder(
            vault,
            Some(&*index),
            from,
            name,
            false,
            ChangeSource::User,
            None,
        ),
    };
    if moved.path.is_empty() {
        return CommandResult::failure(problem_error(&moved.problem));
    }
    if !moved.config_error.is_empty() {
        call.warn(
            "settings_not_saved",
            &tr!(
                "brulion::cli",
                "The notebook settings could not be updated: %1",
                moved.config_error
            ),
            Object::new(),
        );
    }
    warn_not_utf8(call, &moved.not_utf8);
    call.ok(relocation_json(from, &impact, Some(&moved)), "")
}

/// A folder argument that must be an existing folder ("." or "/" = the notebook root when
/// allowed).
fn existing_folder(call: &mut Call<'_>, raw: &str, root_allowed: bool) -> Option<String> {
    let t = trimmed(raw);
    if root_allowed && (t == "." || t == "/" || t.is_empty()) {
        return Some(String::new());
    }
    let path = call.vault_path(t)?;
    let vault = call.nb()?.vault();
    let spelled = vault.existing_case(&path);
    let st = vault.stat(&spelled);
    let mut details = Object::new();
    details.insert("path", path.as_str());
    match st {
        None => {
            call.set_error(
                EXIT_NOT_FOUND,
                "folder_not_found",
                &tr!("brulion::cli", "No folder %1", path),
                details,
            );
            None
        }
        Some(st) if !st.is_dir => {
            call.set_error(
                EXIT_USAGE,
                "not_a_folder",
                &tr!("brulion::cli", "%1 is a file, not a folder", path),
                details,
            );
            None
        }
        Some(_) => Some(spelled),
    }
}

/// A folder argument saying where something goes: "." or "/" is the notebook root, an empty path
/// that is not null (a null folder is the notebook's folder for new pages).
pub(super) fn destination_folder(call: &mut Call<'_>, arg: &str) -> Option<String> {
    let raw = call.str(arg);
    let raw = trimmed(&raw);
    if raw == "." || raw == "/" {
        return Some(String::new());
    }
    let path = call.vault_path(raw)?;
    // A folder the command makes is named as `folder create` names it (docs/SYNTAX.md §1).
    let vault = call.nb()?.vault();
    Some(brulion_notebook::pages::destination_folder(vault, &path))
}

/// Move `from` into the folder argument `arg`.
fn move_into(call: &mut Call<'_>, from: &str, arg: &str) -> CommandResult {
    let Some(folder) = destination_folder(call, arg) else {
        return call.failed();
    };
    let name = paths::basename(from);
    let to = if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    };
    relocate(call, from, &to, &Run::Move(folder))
}

fn folder_json(vault: &mut Vault, path: &str) -> Object {
    let info = folder_info(vault, path);
    let mut specials = Vec::new();
    for s in &info.specials {
        let mut o = Object::new();
        o.insert("special", s.special.as_str());
        o.insert("setting", s.key.as_str());
        o.insert("path", s.path.as_str());
        specials.push(Value::Object(o));
    }
    let mut o = Object::new();
    o.insert("path", path);
    o.insert("name", paths::basename(path));
    o.insert("pages", int(info.pages));
    o.insert("attachments", int(info.attachments));
    o.insert("folders", int(info.folders));
    o.insert("specials", specials);
    o
}

// ---- page -------------------------------------------------------------------------------------

/// `page list`.
pub(super) fn page_list(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    // "folder/" of --folder: only the pages below it.
    let mut prefix = String::new();
    if call.has("folder") {
        let raw = call.str("folder");
        let Some(f) = existing_folder(call, &raw, true) else {
            return call.failed();
        };
        prefix = if f.is_empty() { f } else { format!("{f}/") };
    }
    let sort = if call.has("sort") {
        call.str("sort")
    } else {
        "title".to_owned()
    };
    let limit = call.integer("limit", 0);
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let dialect = dialect_config(vault.config());
    let mut files: Vec<FileStat> = vault
        .markdown_files()
        .into_iter()
        .filter(|f| prefix.is_empty() || f.path.starts_with(&prefix))
        .collect();
    files.sort_by(|a, b| match sort.as_str() {
        "modified" => b.mtime.cmp(&a.mtime),
        "path" => compare_names(&a.path, &b.path),
        _ => compare_names(paths::page_title(&a.path), paths::page_title(&b.path))
            .then_with(|| utf16_cmp(&a.path, &b.path)),
    });
    let mut out = Vec::new();
    let mut text = String::new();
    for f in &files {
        if limit > 0 && i64::try_from(out.len()).unwrap_or(0) >= i64::from(limit) {
            break;
        }
        let journal = brulion_markdown::journal_date_from_path(&f.path, &dialect);
        let kind = if paths::is_conflict_copy(&f.path) {
            "conflict"
        } else if journal.is_some() {
            "journal"
        } else {
            "page"
        };
        let mut o = Object::new();
        o.insert("path", f.path.as_str());
        o.insert("title", paths::page_title(&f.path));
        o.insert("folder", paths::dirname(&f.path));
        o.insert("kind", kind);
        o.insert("journal", journal.map(iso_date).unwrap_or_default());
        o.insert("size", f.size);
        o.insert("modified", iso_of(f.mtime));
        out.push(Value::Object(o));
        text.push_str(&f.path);
        text.push('\n');
    }
    let mut result = Object::new();
    result.insert("total", int(files.len()));
    result.insert("pages", out);
    call.ok(result, &text)
}

/// `page read`.
pub(super) fn page_read(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    let want_blocks = call.flag("blocks");
    let want_backlinks = call.flag("backlinks");
    let want_rich_blocks = call.flag("richBlocks");
    let now_dt = call.ctx.now().datetime;
    let locale = call.ctx.locale();
    let zone = TimeZone::system();
    let mut warnings: Vec<(&str, String)> = Vec::new();
    let Some(current) = call.read_note(&page.path) else {
        return call.failed();
    };
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let dialect = dialect_config(nb.vault().config());
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("title", paths::page_title(&page.path));
    o.insert("exists", current.exists);
    o.insert("journal", page.journal.map(iso_date).unwrap_or_default());
    if !current.exists {
        if page.journal.is_none() {
            let mut details = Object::new();
            details.insert("path", page.path.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "page_not_found",
                &tr!("brulion::cli", "No page %1", page.path),
                details,
            );
        }
        o.insert("content", "");
        o.insert("hash", "");
        return call.ok(o, "");
    }
    let note = parse_note(&page.path, &current.text, &dialect, &zone);
    o.insert("hash", current.hash.as_str());
    o.insert("size", int(current.bytes.len()));
    if let Some(st) = nb.vault().stat(&page.path) {
        o.insert("modified", iso_of(st.mtime));
    }
    let mode = resolve_note_mode(&current.text, note.journal_date.is_some(), &dialect).mode;
    o.insert("mode", note_mode_name(mode));
    o.insert("content", current.text.as_str());
    let mut frontmatter = Object::new();
    for (key, value) in &note.frontmatter {
        frontmatter.insert(key.as_str(), variant_json(value));
    }
    o.insert("frontmatter", frontmatter);
    o.insert("tags", strings(&note.tags));
    o.insert("aliases", strings(&note.aliases));
    if !current.valid_utf8 {
        warnings.push((
            "invalid_utf8",
            tr!(
                "brulion::cli",
                "The page is not valid UTF-8: it cannot be changed from the command line"
            ),
        ));
    }
    if let Some(item) = &page.item {
        let line = resolve(&current.text, item, &dialect, &zone);
        let status = match line.status {
            ResolvedStatus::Ok => "ok",
            ResolvedStatus::Moved => "moved",
            ResolvedStatus::Stale => "stale",
            ResolvedStatus::NotFound => "notFound",
        };
        let line_number = line.line.map_or(-1, |l| i64::try_from(l).unwrap_or(-1));
        let mut focus = Object::new();
        focus.insert("status", status);
        focus.insert("line", line_number);
        if line_number >= 0 {
            focus.insert("ref", line_ref(&page.path, &current.text, line_number));
        }
        o.insert("focus", focus);
    }
    if want_blocks {
        let mut blocks = Vec::new();
        for b in &note.blocks {
            let mut bo = block_json(b);
            let reference = if b.id.is_empty() {
                line_ref(
                    &page.path,
                    &current.text,
                    i64::try_from(b.line).unwrap_or(-1),
                )
            } else {
                format_block_ref(&page.path, &b.id)
            };
            bo.insert("ref", reference);
            blocks.push(Value::Object(bo));
        }
        o.insert("blocks", blocks);
    }
    if want_backlinks {
        let (vault, index) = nb.vault_and_index();
        o.insert("backlinks", backlinks_json(vault, index, &page.path));
    }
    if want_rich_blocks {
        let (vault, index) = nb.vault_and_index();
        let req = crate::commands::rich_blocks::RichBlocksRequest {
            page_id: &page.path,
            content: &current.text,
            note: &note,
            locale,
            now: now_dt,
            tz: &zone,
        };
        let rb = crate::commands::rich_blocks::compute_rich_blocks_json(vault, index, &req);
        o.insert("richBlocks", rb);
    }
    for (code, message) in warnings {
        call.warn(code, &message, Object::new());
    }
    call.ok(o, &current.text)
}

/// `page create`.
pub(super) fn page_create(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let title = call.str("title");
    // None: the notebook's folder for new pages.
    let mut folder: Option<String> = None;
    if call.has("folder") {
        let Some(f) = destination_folder(call, "folder") else {
            return call.failed();
        };
        folder = Some(f);
    }
    let mode = if call.has("mode") {
        parse_note_mode(&call.str("mode"))
    } else {
        None
    };
    let content = call.text("content");
    let dry = call.dry_run();
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let planned = planned_page(nb.vault(), &title, folder.as_deref());
    if planned.path.is_empty() {
        return CommandResult::failure(problem_error(&planned.problem));
    }
    if planned.existing {
        let message = if is_encrypted_note_path(&planned.path) {
            tr!(
                "brulion::cli",
                "%1 is the encrypted page %2",
                planned.wanted,
                planned.path
            )
        } else {
            tr!(
                "brulion::cli",
                "%1 is the page %2 (names that differ only in letter case are one page)",
                planned.wanted,
                planned.path
            )
        };
        call.warn("existing_page", &message, Object::new());
        let mut o = Object::new();
        o.insert("path", planned.path.as_str());
        o.insert("created", false);
        o.insert("existing", true);
        return call.ok(o, "");
    }
    if dry {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        // The page the run would make (create_page): its folders as the notebook spells them,
        // and " 2", " 3", … when the name is taken (skipping encrypted siblings too).
        let wanted = vault.existing_case(&planned.path);
        let path = next_free_page_path(vault, &planned.path);
        let text = new_page_text(vault, &path, mode, &content);
        let mut o = Object::new();
        o.insert("path", path.as_str());
        o.insert("created", false);
        o.insert("dryRun", true);
        o.insert("diff", unified_diff("", &text, &path, ""));
        if path != wanted {
            let message = tr!(
                "brulion::cli",
                "%1 exists: the new page is %2",
                wanted,
                path
            );
            call.warn("name_taken", &message, Object::new());
        }
        return call.ok(o, "");
    }
    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    // Where the page goes when its name is free: its folders as the notebook spells them (a
    // folder typed in another letter case takes no name).
    let wanted = nb.vault().existing_case(&planned.path);
    let page = create_page(
        nb.vault(),
        &title,
        folder.as_deref(),
        mode,
        &content,
        ChangeSource::User,
    );
    if page.path.is_empty() {
        return CommandResult::failure(problem_error(&page.problem));
    }
    if page.existing && is_encrypted_note_path(&page.path) {
        let message = tr!(
            "brulion::cli",
            "%1 is the encrypted page %2",
            page.wanted,
            page.path
        );
        call.warn("existing_page", &message, Object::new());
        let mut o = Object::new();
        o.insert("path", page.path.as_str());
        o.insert("created", false);
        o.insert("existing", true);
        return call.ok(o, "");
    }
    let hash = nb.read(&page.path).hash;
    if page.path != wanted {
        let message = tr!(
            "brulion::cli",
            "%1 exists: the new page is %2",
            wanted,
            page.path
        );
        call.warn("name_taken", &message, Object::new());
    }
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("created", !page.existing);
    o.insert("existing", page.existing);
    o.insert("hash", hash);
    call.ok(o, "")
}

/// `page append`.
pub(super) fn page_append(call: &mut Call<'_>) -> CommandResult {
    let text = call.text("text");
    let block = block_from_text(&text);
    if block.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!(
                "brulion::cli",
                "Nothing to append: give the text (or --stdin)"
            ),
            Object::new(),
        );
    }
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, false) else {
        return call.failed();
    };
    if !page.exists && page.journal.is_none() {
        let mut details = Object::new();
        details.insert("path", page.path.as_str());
        return call.fail(
            EXIT_NOT_FOUND,
            "page_not_found",
            &tr!(
                "brulion::cli",
                "No page %1 (page create makes one)",
                page.path
            ),
            details,
        );
    }
    let under = call.str("under");
    let mut inserted: i64 = -1;
    let options = creating_journal(call, &page.path);
    let written = call.edit(&page.path, options, &mut |current, _exists, diag| {
        if trimmed(&under).is_empty() {
            let next = append_block(current, &block);
            inserted = appended_line(&next, &block);
            return Some(next);
        }
        match insert_under(current, &under, &block) {
            Ok((next, line)) => {
                inserted = line;
                Some(next)
            }
            Err(error) => {
                diag.error = Some(error);
                None
            }
        }
    });
    let Some(written) = written else {
        return call.failed();
    };
    let mut o = call.write_json(&written);
    o.insert("line", inserted);
    o.insert("ref", line_ref(&page.path, &written.after, inserted));
    call.ok(o, "")
}

/// `page write`.
pub(super) fn page_write(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    // An empty --content (or MCP content: "") is a text too: the page becomes empty.
    if !call.args.contains_key("content") && !call.ctx.globals.stdin_text {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!(
                "brulion::cli",
                "Give the new text with --content or --stdin"
            ),
            Object::new(),
        );
    }
    let content = call.text("content");
    let options = WriteOptions {
        expect_hash: to_lower(trimmed(&call.str("expectHash"))),
        ..WriteOptions::default()
    };
    let written = call.edit(&page.path, options, &mut |_current, _exists, _diag| {
        Some(content.clone())
    });
    match written {
        Some(written) => {
            let o = call.write_json(&written);
            call.ok(o, "")
        }
        None => call.failed(),
    }
}

/// `page rename`.
pub(super) fn page_rename(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    let title = call.str("title");
    let to = renamed_path(&page.path, &title, false, false);
    if to.is_empty() {
        return CommandResult::failure(problem_error(&PathProblem {
            kind: PathProblemKind::NoName,
            name: String::new(),
            detail: String::new(),
        }));
    }
    relocate(call, &page.path, &to, &Run::RenamePage(title))
}

/// `page move`.
pub(super) fn page_move(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    move_into(call, &page.path, "folder")
}

/// What would go to the trash, or the move to it.
pub(super) fn delete_path(call: &mut Call<'_>, path: &str) -> CommandResult {
    if call.dry_run() {
        // What would go to the trash: the files (a folder: everything in it), a page as a diff.
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let st = nb.vault().stat(path);
        let folder = st.is_some_and(|s| s.is_dir);
        let below = format!("{path}/");
        let files: Vec<Value> = nb
            .vault()
            .files()
            .iter()
            .filter(|f| f.path == path || (folder && f.path.starts_with(&below)))
            .map(|f| Value::from(f.path.as_str()))
            .collect();
        let mut o = Object::new();
        o.insert("path", path);
        o.insert("folder", folder);
        o.insert("files", files);
        o.insert("dryRun", true);
        if !folder && paths::is_markdown(path) {
            let before = nb.read(path).text;
            o.insert("diff", unified_diff(&before, "", path, "/dev/null"));
        }
        return call.ok(o, "");
    }
    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let deleted = notebook_delete(nb.vault(), path, ChangeSource::User);
    if deleted.trash_path.is_empty() {
        return CommandResult::failure(problem_error(&deleted.problem));
    }
    let mut o = Object::new();
    o.insert("path", path);
    o.insert("trashPath", deleted.trash_path.as_str());
    o.insert("folder", deleted.folder);
    call.ok(o, "")
}

/// `page delete`.
pub(super) fn page_delete(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("ref");
    match call.page(&raw, true) {
        Some(page) => delete_path(call, &page.path),
        None => call.failed(),
    }
}

// ---- folder -----------------------------------------------------------------------------------

/// `folder list`.
pub(super) fn folder_list(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let mut folders = match call.nb() {
        Some(nb) => folder_paths(nb.vault()),
        None => return call.failed(),
    };
    if call.has("folder") {
        let raw = call.str("folder");
        let Some(parent) = existing_folder(call, &raw, true) else {
            return call.failed();
        };
        let prefix = if parent.is_empty() {
            parent
        } else {
            format!("{parent}/")
        };
        folders.retain(|f| f.starts_with(&prefix) && !f[prefix.len()..].contains('/'));
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let out: Vec<Value> = folders
        .iter()
        .map(|f| Value::Object(folder_json(nb.vault(), f)))
        .collect();
    let mut o = Object::new();
    o.insert("folders", out);
    call.ok(o, &folders.join("\n"))
}

/// `folder create`.
pub(super) fn folder_create(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let raw = call.str("path");
    let Some(path) = call.vault_path(&raw) else {
        return call.failed();
    };
    if call.dry_run() {
        // The run's checks and the folder it makes: its name sanitised, spelled as the notebook
        // spells the folders it is in.
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let planned = planned_folder(nb.vault(), &path);
        if planned.path.is_empty() {
            return CommandResult::failure(problem_error(&planned.problem));
        }
        let mut o = Object::new();
        o.insert("path", planned.path.as_str());
        o.insert("dryRun", true);
        return call.ok(o, "");
    }
    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let spelled = vault.existing_case(&path);
    let existed = vault.stat(&spelled).is_some();
    let folder = create_folder(vault, &path);
    if folder.path.is_empty() {
        return CommandResult::failure(problem_error(&folder.problem));
    }
    let mut o = Object::new();
    o.insert("path", folder.path.as_str());
    o.insert("created", !existed);
    call.ok(o, "")
}

/// `folder move`.
pub(super) fn folder_move(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("path");
    match existing_folder(call, &raw, false) {
        Some(from) => move_into(call, &from, "target"),
        None => call.failed(),
    }
}

/// `folder rename`.
pub(super) fn folder_rename(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("path");
    let Some(from) = existing_folder(call, &raw, false) else {
        return call.failed();
    };
    let name = call.str("name");
    let hidden = hidden_typed_segment(&name, true, false);
    if !hidden.is_empty() {
        return CommandResult::failure(problem_error(&PathProblem {
            kind: PathProblemKind::HiddenFolder,
            name: hidden,
            detail: String::new(),
        }));
    }
    let to = renamed_path(&from, &name, true, false);
    if to.is_empty() {
        return CommandResult::failure(problem_error(&PathProblem {
            kind: PathProblemKind::NoName,
            name: String::new(),
            detail: String::new(),
        }));
    }
    relocate(call, &from, &to, &Run::RenameFolder(name))
}

/// `file delete`: any file of the notebook, an attachment too (`page delete` takes pages only).
/// Hidden places (.trash/, where deleting is for good, .git/ …) are no files of the notebook.
pub(super) fn file_delete(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("path");
    let Some(path) = call.vault_path(&raw) else {
        return call.failed();
    };
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let spelled = vault.existing_case(&path);
    let st = if paths::is_ignored(&spelled) {
        None
    } else {
        vault.stat(&spelled)
    };
    let mut details = Object::new();
    details.insert("path", path.as_str());
    match st {
        None => call.fail(
            EXIT_NOT_FOUND,
            "file_not_found",
            &tr!("brulion::cli", "No file %1", path),
            details,
        ),
        Some(st) if st.is_dir => call.fail(
            EXIT_USAGE,
            "not_a_file",
            &tr!("brulion::cli", "%1 is a folder, not a file", path),
            details,
        ),
        Some(_) => delete_path(call, &spelled),
    }
}

/// `folder delete`.
pub(super) fn folder_delete(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("path");
    match existing_folder(call, &raw, false) {
        Some(path) => delete_path(call, &path),
        None => call.failed(),
    }
}
