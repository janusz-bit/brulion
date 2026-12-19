//! Reading the notebook through its index: info, query (a view too), base, search, tags, tag,
//! backlinks, links, unlinked, calendar (`commands_index.cpp`).

use std::collections::HashMap;
use std::rc::Rc;

use brulion_attachments::{
    ATTACHMENT_SCOPES, AttachmentSearch, Kind, Manifest, Page, SCOPE_JOURNALS, SCOPE_PAGES,
    decode_manifest, decode_record, kind_name, manifest_file_name, parse_search_filters,
    record_file_name,
};
use brulion_dates::{Now, Weekday, add_days, clock_time, days_to, iso_date};
use brulion_index::indexcache::FileStat as StatEntry;
use brulion_index::query::{
    Query, QueryFilter, QueryFilterKind, QueryOptions, QueryType, QueryView, parse_query,
};
use brulion_index::run_query;
use brulion_markdown::{BlockKind, TaskStatus};
use brulion_notebook::{
    ViewRequest, calendar_item_json, calendar_kind_name, dialect_config, link_kind_name,
    new_page_path, query_result_json, run_view, search_hit_json, vault_config_json, view_text,
};
use brulion_qt::{simplified, string_to_i32};
use brulion_qtjson::{Object, Value};
use brulion_reminders::{CalendarKind, calendar_items};
use brulion_text::fold_key;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::{nfc, to_lower};
use brulion_vault::{ScanState, StdFs, Vault};
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::commands::common::{add_refs, backlinks_json, int, message_text, note_text, parts};
use crate::context::Call;
use crate::notes::{line_ref, trimmed};
use crate::types::{CommandResult, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_USAGE};

fn scan_state_name(state: ScanState) -> &'static str {
    match state {
        ScanState::Ok => "ok",
        ScanState::RootMissing => "rootMissing",
        ScanState::StorageChanged => "storageChanged",
        ScanState::Unreadable => "unreadable",
    }
}

fn strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

/// `info`.
pub(super) fn info(call: &mut Call<'_>) -> CommandResult {
    let source = call.ctx.vault_source().to_owned();
    let state_dir = call.ctx.state_dir();
    let language = call.ctx.language();
    let current = call.ctx.settings_value("vaults/current");
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let (vault, index) = nb.vault_and_index();
    let journals = index.journals().len();
    let open_tasks = index
        .tasks()
        .iter()
        .filter(|t| matches!(t.task.status, TaskStatus::Todo | TaskStatus::Doing))
        .count();
    let scan = vault.scan_status().clone();
    let mut scan_json = Object::new();
    scan_json.insert("state", scan_state_name(scan.state));
    scan_json.insert("message", scan.message.as_str());
    if !scan.unreadable_folders.is_empty() {
        scan_json.insert("unreadableFolders", strings(&scan.unreadable_folders));
    }
    let fs = StdFs::new();
    let app_notebook = !current.is_empty()
        && Vault::id_for_path(&fs, &current) == Vault::id_for_path(&fs, vault.root_path());
    let mut vault_json = Object::new();
    vault_json.insert("path", vault.root_path());
    vault_json.insert("name", paths::basename(vault.root_path()));
    vault_json.insert("id", vault.id());
    vault_json.insert("source", source.as_str());
    let mut counts = Object::new();
    counts.insert("pages", int(index.paths().len()) - int(journals));
    counts.insert("journals", int(journals));
    counts.insert("attachments", int(index.attachments().len()));
    counts.insert("openTasks", int(open_tasks));
    counts.insert("tags", int(index.tags().len()));
    let config = vault_config_json(vault.config());
    let config_warnings = strings(vault.config_warnings());
    let from_obsidian = strings(vault.config_adopted_from_obsidian());
    let scan_ok = scan.is_ok();
    let stats = nb.index_stats();
    let mut index_json = Object::new();
    index_json.insert("notes", int(stats.total.saturating_sub(stats.attachments)));
    index_json.insert("attachments", int(stats.attachments));
    index_json.insert("fromCache", int(stats.from_cache));
    index_json.insert("parsed", int(stats.parsed));
    index_json.insert("workers", int(stats.workers));
    index_json.insert("ms", stats.elapsed_ms);
    index_json.insert("cache", stats.cache.as_str());
    let gui_running = crate::commands::app::is_app_running(call.ctx);
    let mut gui = Object::new();
    gui.insert("running", gui_running);
    gui.insert("sameNotebook", app_notebook);
    let mut o = Object::new();
    o.insert("version", env!("CARGO_PKG_VERSION"));
    o.insert("vault", vault_json);
    o.insert("stateDir", state_dir.as_str());
    o.insert("language", language.as_str());
    o.insert("config", config);
    o.insert("configWarnings", config_warnings);
    o.insert("configFromObsidian", from_obsidian);
    o.insert("counts", counts);
    o.insert("scan", scan_json);
    o.insert("index", index_json);
    o.insert("gui", gui);
    if !scan_ok {
        call.warn(
            "scan_incomplete",
            &tr!(
                "brulion::cli",
                "Not every folder of the notebook could be read: %1",
                scan.message
            ),
            Object::new(),
        );
    }
    call.ok(o, "")
}

/// What a view is run with: the clock, the week, the page showing it, the files' sizes and times.
fn view_request(
    vault: &mut Vault,
    now: &Now,
    week_start: Weekday,
    current_path: &str,
    month: Option<Date>,
) -> ViewRequest {
    let mut request = ViewRequest::new(now.datetime, TimeZone::system());
    request.current_path = current_path.to_owned();
    request.week_start = week_start;
    request.new_pages_folder = vault.config().new_pages_folder.clone();
    let stats: HashMap<String, StatEntry> = vault
        .files()
        .into_iter()
        .map(|f| {
            (
                f.path,
                StatEntry {
                    size: f.size,
                    mtime_ms: f.mtime,
                },
            )
        })
        .collect();
    request.stat = Some(Rc::new(move |p: &str| stats.get(p).copied()));
    request.month = month;
    request
}

/// The month an argument names; none (the current month) when it is not a date.
fn month_arg(call: &mut Call<'_>) -> Option<Date> {
    if call.has("month") {
        let phrase = call.str("month");
        call.date(&phrase)
    } else {
        None
    }
}

/// `base`: an Obsidian base, a .base file or the first ```base block of a page
/// (docs/SYNTAX.md §10).
pub(super) fn base(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let reference = call.str("ref");
    let (path, yaml) = if brulion_qt::ends_with_ignoring_case(&reference, ".base") {
        let Some(path) = call.vault_path(&reference) else {
            return call.failed();
        };
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        match nb.vault().read_text(&path) {
            Some(yaml) => (path, yaml),
            None => {
                return call.fail(
                    EXIT_NOT_FOUND,
                    "not_found",
                    &tr!("brulion::cli", "No such base: %1", reference),
                    Object::new(),
                );
            }
        }
    } else {
        let Some(page) = call.page(&reference, true) else {
            return call.failed();
        };
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let found = nb.index().note(&page.path).and_then(|note| {
            note.blocks
                .iter()
                .find(|b| b.kind == BlockKind::Code && b.lang == "base")
                .map(|b| b.raw.to_string())
        });
        let Some(raw) = found else {
            return call.fail(
                EXIT_NOT_FOUND,
                "not_found",
                &tr!(
                    "brulion::cli",
                    "The page has no ```base block: %1",
                    reference
                ),
                Object::new(),
            );
        };
        // The block's own lines without its fences.
        let mut lines: Vec<&str> = raw.split('\n').collect();
        if !lines.is_empty() {
            lines.remove(0);
        }
        if lines.last().is_some_and(|l| trimmed(l).starts_with("```")) {
            lines.pop();
        }
        (page.path, lines.join("\n"))
    };
    let month = month_arg(call);
    let now = call.ctx.now();
    let week_start = call.ctx.week_start();
    let view_arg = call.has("view").then(|| call.str("view"));
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let mut request = view_request(vault, &now, week_start, &path, month);
    if let Some(view) = &view_arg {
        match string_to_i32(view) {
            Some(n) if n >= 1 => request.view = usize::try_from(n - 1).unwrap_or(0),
            _ => request.view_name = view.clone(),
        }
    }
    let view = run_view(index, "base", &yaml, &request, None);
    if !view.value("ok").to_bool() {
        let mut details = Object::new();
        details.insert("path", path.as_str());
        return call.fail(
            EXIT_PARSE,
            "base_error",
            &view.value("error").to_qstring(),
            details,
        );
    }
    // A view the base does not have: an embed shows the first one in the app, but a command must
    // not answer with another view's rows as if they were the ones asked for.
    if let Some(asked) = view_arg.as_deref().filter(|a| !a.trim().is_empty()) {
        let names: Vec<String> = view
            .value("views")
            .as_array()
            .map(|views| views.iter().map(|v| v.get("name").to_qstring()).collect())
            .unwrap_or_default();
        let found = match string_to_i32(asked) {
            Some(n) if n >= 1 => usize::try_from(n).is_ok_and(|n| n <= names.len()),
            _ => names
                .iter()
                .any(|name| brulion_qt::eq_ignoring_case(name, asked.trim())),
        };
        if !found {
            let mut details = Object::new();
            details.insert("path", path.as_str());
            details.insert("view", asked);
            details.insert("views", strings(&names));
            return call.fail(
                EXIT_NOT_FOUND,
                "view_not_found",
                &tr!("brulion::cli", "The base has no view %1", asked),
                details,
            );
        }
    }
    let text = view_text(&view);
    let problems: Vec<String> = view
        .value("problems")
        .as_array()
        .map(|p| p.iter().map(Value::to_qstring).collect())
        .unwrap_or_default();
    for problem in problems {
        call.warn("base_problem", &problem, Object::new());
    }
    call.ok(view, &text)
}

/// The lines of a query result for people: `[status] text  ref`.
fn query_text(result: &Object) -> String {
    let mut text = String::new();
    let items = result.value("items");
    for item in items.as_array().map(Vec::as_slice).unwrap_or_default() {
        let Some(o) = item.as_object() else {
            continue;
        };
        let mut line = simplified(&o.value("text").to_qstring());
        if o.contains_key("task") {
            line = format!("[{}] {line}", o.value("task").get("status").to_qstring());
        }
        if o.contains_key("reminder") {
            line = format!("{}  {line}", o.value("reminder").get("at").to_qstring());
        }
        let target = if o.contains_key("ref") {
            o.value("ref").to_qstring()
        } else {
            o.value("path").to_qstring()
        };
        text.push_str(&format!("{line}  {target}\n"));
    }
    text
}

/// `query`.
pub(super) fn query(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let source = call.str("query");
    let parsed = match parse_query(&source) {
        Ok(q) => q,
        Err(message) => {
            let mut details = Object::new();
            details.insert("query", source.as_str());
            return call.fail(EXIT_PARSE, "query_error", &message_text(&message), details);
        }
    };
    let now = call.ctx.now();
    let mut options = QueryOptions {
        now: Some(now.datetime.time()),
        ..QueryOptions::default()
    };
    if call.has("page") {
        let reference = call.str("page");
        let Some(page) = call.page(&reference, false) else {
            return call.failed();
        };
        options.current_path = page.path;
    }
    let month = month_arg(call);
    let week_start = call.ctx.week_start();
    let today = call.ctx.today();
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    if parsed.view != QueryView::None {
        // A view (docs/SYNTAX.md §10 "Views"): its columns and cells, as the app's block shows them.
        let request = view_request(vault, &now, week_start, &options.current_path, month);
        let view = run_view(index, "query", &source, &request, None);
        if !view.value("ok").to_bool() {
            let mut details = Object::new();
            details.insert("query", source.as_str());
            return call.fail(
                EXIT_PARSE,
                "query_error",
                &view.value("error").to_qstring(),
                details,
            );
        }
        let text = view_text(&view);
        return call.ok(view, &text);
    }
    let found = run_query(&parsed, index, today, week_start, &options);
    let mut result = query_result_json(index, &found);
    add_refs(vault, index, &mut result);
    let text = query_text(&result);
    call.ok(result, &text)
}

/// The text of the notebook's PDFs, documents and pictures as the app read it on this device
/// (docs/UI.md "Searching attachments": <app cache>/attachment-text — the notebook's manifest and
/// the records it names), searched read only: the command line reads no PDF and recognizes no
/// text itself.
fn attachment_hits(
    cache: &str,
    vault: &mut Vault,
    text: &str,
    limit: usize,
    kinds: u8,
    out: &mut String,
) -> Vec<Value> {
    let mut hits = Vec::new();
    if cache.is_empty() {
        return hits;
    }
    let dir = format!("{cache}/attachment-text");
    let Ok(bytes) = std::fs::read(format!("{dir}/{}", manifest_file_name(vault.id()))) else {
        return hits;
    };
    let Some(manifest): Option<Manifest> = decode_manifest(&bytes) else {
        return hits;
    };
    let mut search = AttachmentSearch::new();
    let mut records: HashMap<String, brulion_attachments::Record> = HashMap::new();
    for (path, entry) in &manifest {
        // A file changed since the app read it is not searched by its old text.
        let Some(st) = vault.stat(path) else {
            continue;
        };
        if st.size != entry.size || st.mtime != entry.mtime {
            continue;
        }
        let Ok(bytes) = std::fs::read(format!("{dir}/{}", record_file_name(&entry.hash))) else {
            continue;
        };
        let Some(record) = decode_record(&bytes) else {
            continue;
        };
        search.set(AttachmentSearch::prepare(path, &record));
        records.insert(path.clone(), record);
    }
    let page_text = |path: &str, page: usize| -> Option<Page> {
        let record = records.get(path)?;
        if page < 1 || page > record.pages.len() {
            return None;
        }
        Some(record.pages[page - 1].clone())
    };
    for hit in search.search(text, limit, kinds, Some(&page_text)) {
        let pdf = hit.kind == Kind::Pdf;
        let mut o = Object::new();
        o.insert("path", hit.path.as_str());
        o.insert("kind", kind_name(hit.kind));
        o.insert("page", int(hit.page));
        o.insert("pageCount", hit.page_count);
        o.insert("matchedPages", int(hit.matched_pages));
        o.insert("ocr", hit.ocr);
        o.insert("excerpt", hit.excerpt.as_str());
        o.insert("find", hit.find.as_str());
        hits.push(Value::Object(o));
        out.push_str(&hit.path);
        if pdf {
            out.push_str(&format!("#page={}", hit.page));
        }
        out.push_str(&format!("  {}\n", simplified(&hit.excerpt)));
    }
    hits
}

/// `search`.
pub(super) fn search(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let query = trimmed(&call.str("text")).to_owned();
    if query.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!("brulion::cli", "Search for what?"),
            Object::new(),
        );
    }
    // The search field's filters (in:pdf, w:dziennik …): their words are not searched.
    let filters = parse_search_filters(&query);
    let text = if filters.filtered {
        filters.text.clone()
    } else {
        query.clone()
    };
    if text.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!("brulion::cli", "Search for what?"),
            Object::new(),
        );
    }
    let limit = usize::try_from(call.integer("limit", 20).clamp(1, 500)).unwrap_or(20);
    let semantic = call.flag("semantic");
    let with_attachments = call.flag("attachments");
    let read_only = call.ctx.globals.read_only;
    let dry_run = call.dry_run();
    let now = call.ctx.now().datetime;
    let cache = call.ctx.app_cache_dir();
    let mut hits: Vec<Value> = Vec::new();
    let mut out = String::new();
    let mut meaning = Object::new();
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    if filters.scopes & (SCOPE_PAGES | SCOPE_JOURNALS) != 0 {
        if semantic {
            let req = crate::commands::semantic::SemanticSearchRequest {
                text: &text,
                scopes: filters.scopes,
                limit,
                read_only,
                dry_run,
                now,
            };
            let outcome = crate::commands::semantic::run_semantic_search(vault, index, &req);
            hits = outcome.hits;
            out = outcome.text;
            meaning = outcome.metadata;
        } else {
            // Only some notes may come (in:journals, in:pages): the filter drops hits of the best
            // `want`, so more are asked for until the list is full or every hit was looked at.
            let some =
                filters.scopes & (SCOPE_PAGES | SCOPE_JOURNALS) != (SCOPE_PAGES | SCOPE_JOURNALS);
            let mut want = if some {
                std::cmp::min(1000, limit * 4)
            } else {
                limit
            };
            let dialect = dialect_config(vault.config());
            loop {
                let found = index.search(&text, want);
                hits.clear();
                out.clear();
                let mut listed = 0;
                for hit in &found {
                    let journal = index
                        .note(&hit.path)
                        .is_some_and(|n| n.journal_date.is_some());
                    let scope = if journal { SCOPE_JOURNALS } else { SCOPE_PAGES };
                    if filters.scopes & scope == 0 {
                        continue;
                    }
                    if listed >= limit {
                        break;
                    }
                    listed += 1;
                    let mut o = search_hit_json(hit, &dialect);
                    if let Some(line) = hit.line {
                        let content = note_text(vault, index, &hit.path);
                        o.insert("ref", line_ref(&hit.path, &content, int(line)));
                    }
                    hits.push(Value::Object(o));
                    out.push_str(&hit.path);
                    if let Some(line) = hit.line {
                        out.push_str(&format!(":{}", line + 1));
                    }
                    out.push_str(&format!("  {}\n", simplified(&hit.excerpt)));
                }
                // (Fewer than asked for: the index has no more.)
                if !some || listed >= limit || found.len() < want {
                    break;
                }
                want = want.saturating_mul(4);
            }
        }
    }
    let mut result = Object::new();
    result.insert("query", query.as_str());
    result.insert("hits", hits);
    if !meaning.is_empty() {
        result.insert("semantic", meaning);
    }
    // Attachments when asked for (--attachments) or named by a filter (in:pdf).
    let kinds = filters.scopes & ATTACHMENT_SCOPES;
    if kinds != 0 && (with_attachments || (filters.filtered && kinds == filters.scopes)) {
        let found = attachment_hits(&cache, vault, &text, limit, kinds, &mut out);
        result.insert("attachments", found);
    }
    call.ok(result, &out)
}

/// `tags`.
pub(super) fn tags(call: &mut Call<'_>) -> CommandResult {
    let mut prefix = trimmed(&call.str("prefix")).to_owned();
    if prefix.starts_with('#') {
        prefix.remove(0);
    }
    let Some((_, index)) = parts(call) else {
        return call.failed();
    };
    let key = fold_key(&prefix);
    let mut out = Vec::new();
    let mut text = String::new();
    for t in index.tags().iter() {
        if !key.is_empty() && !fold_key(&t.tag).starts_with(&key) {
            continue;
        }
        let page = index.resolve_tag(&t.tag);
        let display = if t.display.is_empty() {
            t.tag.as_str()
        } else {
            t.display.as_str()
        };
        let mut o = Object::new();
        o.insert("tag", t.tag.as_str());
        o.insert("display", display);
        o.insert("count", int(t.count));
        o.insert("page", page.as_deref().unwrap_or(""));
        out.push(Value::Object(o));
        text.push_str(&format!("#{display}  {}\n", t.count));
    }
    let mut result = Object::new();
    result.insert("tags", out);
    call.ok(result, &text)
}

/// `tag`.
pub(super) fn tag(call: &mut Call<'_>) -> CommandResult {
    let mut name = trimmed(&call.str("name")).to_owned();
    if name.starts_with('#') {
        name.remove(0);
    }
    if name.starts_with("[[") && name.ends_with("]]") && name.len() >= 4 {
        name = trimmed(&name[2..name.len() - 2]).to_owned();
    }
    if name.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "name_required",
            &tr!("brulion::cli", "Which tag?"),
            Object::new(),
        );
    }
    let key = to_lower(&nfc(&name));
    let now = call.ctx.now();
    let today = call.ctx.today();
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let mut display = name.clone();
    let mut count = 0;
    let mut sub_tags: Vec<String> = Vec::new();
    let sub_prefix = format!("{key}/");
    for t in index.tags().iter() {
        if t.tag == key {
            count = t.count;
            if !t.display.is_empty() {
                display = t.display.clone();
            }
        } else if t.tag.starts_with(&sub_prefix) {
            sub_tags.push(t.tag.clone());
        }
    }
    // The blocks carrying it (with sub-tags, as the query language's tag: does).
    let q = Query {
        kind: QueryType::Blocks,
        explicit_type: true,
        filters: vec![QueryFilter {
            kind: QueryFilterKind::Tag,
            values: vec![key.clone()],
            ..QueryFilter::default()
        }],
        ..Query::default()
    };
    let options = QueryOptions {
        now: Some(now.datetime.time()),
        ..QueryOptions::default()
    };
    let found = run_query(&q, index, today, Weekday::Monday, &options);
    let mut blocks = query_result_json(index, &found);
    add_refs(vault, index, &mut blocks);
    let page = index.resolve_tag(&key);
    let mut o = Object::new();
    o.insert("tag", key.as_str());
    o.insert("display", display.as_str());
    o.insert("count", int(count));
    o.insert("page", page.as_deref().unwrap_or(""));
    o.insert("pageExists", page.is_some());
    o.insert("subTags", strings(&sub_tags));
    o.insert("total", blocks.value("total").clone());
    o.insert("items", blocks.value("items").clone());
    if page.is_none() {
        // Where a click on it creates it.
        o.insert("newPage", new_page_path(vault, &display));
    }
    let mut text = String::new();
    for item in blocks
        .value("items")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        text.push_str(&format!(
            "{}  {}\n",
            simplified(&item.get("text").to_qstring()),
            item.get("ref").to_qstring()
        ));
    }
    call.ok(o, &text)
}

/// `backlinks`.
pub(super) fn backlinks(call: &mut Call<'_>) -> CommandResult {
    let reference = call.str("ref");
    let Some(page) = call.page(&reference, false) else {
        return call.failed();
    };
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let items = backlinks_json(vault, index, &page.path);
    let mut text = String::new();
    for item in &items {
        let marker = if item.get("kind").to_qstring() == "tag" {
            "#  "
        } else {
            "[[ "
        };
        text.push_str(&format!(
            "{marker}{}  {}\n",
            item.get("text").to_qstring(),
            item.get("path").to_qstring()
        ));
    }
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("exists", page.exists);
    o.insert("items", items);
    call.ok(o, &text)
}

/// `links`.
pub(super) fn links(call: &mut Call<'_>) -> CommandResult {
    let reference = call.str("ref");
    let Some(page) = call.page(&reference, true) else {
        return call.failed();
    };
    let Some((_, index)) = parts(call) else {
        return call.failed();
    };
    let mut out = Vec::new();
    let mut text = String::new();
    for l in index.outgoing_links(&page.path) {
        let resolved = l.target.as_deref().unwrap_or("");
        let mut o = Object::new();
        o.insert("kind", link_kind_name(l.link.kind));
        o.insert("target", l.link.target.as_str());
        o.insert("line", int(l.link.line));
        o.insert("resolved", resolved);
        o.insert("exists", !resolved.is_empty());
        if !l.link.display.is_empty() {
            o.insert("display", l.link.display.as_str());
        }
        if !l.link.heading.is_empty() {
            o.insert("heading", l.link.heading.as_str());
        }
        if !l.link.block_id.is_empty() {
            o.insert("blockId", l.link.block_id.as_str());
        }
        out.push(Value::Object(o));
        let shown = if resolved.is_empty() {
            tr!("brulion::cli", "(missing)")
        } else {
            resolved.to_owned()
        };
        text.push_str(&format!("{}  →  {shown}\n", l.link.target));
    }
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("links", out);
    call.ok(o, &text)
}

/// `unlinked`.
pub(super) fn unlinked(call: &mut Call<'_>) -> CommandResult {
    let reference = call.str("ref");
    let Some(page) = call.page(&reference, true) else {
        return call.failed();
    };
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let mut out = Vec::new();
    let mut text = String::new();
    for u in index.unlinked_references(&page.path) {
        let content = note_text(vault, index, &u.path);
        let mut o = Object::new();
        o.insert("path", &*u.path);
        o.insert("title", paths::page_title(&u.path));
        o.insert("line", int(u.line));
        o.insert("excerpt", u.excerpt.as_str());
        o.insert("ref", line_ref(&u.path, &content, int(u.line)));
        out.push(Value::Object(o));
        text.push_str(&format!("{}:{}  {}\n", u.path, u.line + 1, u.excerpt));
    }
    let mut o = Object::new();
    o.insert("path", page.path.as_str());
    o.insert("items", out);
    call.ok(o, &text)
}

/// `calendar`.
pub(super) fn calendar(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let phrase = call.str("from");
    let Some(from) = call.date(&phrase) else {
        return call.failed();
    };
    let to = if call.has("to") {
        let phrase = call.str("to");
        call.date(&phrase)
    } else {
        add_days(from, 6)
    };
    let Some(to) = to else {
        return call.failed();
    };
    if to < from || days_to(from, to) > 400 {
        return call.fail(
            EXIT_USAGE,
            "bad_range",
            &tr!(
                "brulion::cli",
                "--to must follow --from, at most 400 days later"
            ),
            Object::new(),
        );
    }
    let Some((vault, index)) = parts(call) else {
        return call.failed();
    };
    let mut out = Vec::new();
    let mut text = String::new();
    for item in calendar_items(index, from, to) {
        let mut o = calendar_item_json(&item);
        if item.kind != CalendarKind::Journal {
            let content = note_text(vault, index, &item.path);
            o.insert("ref", line_ref(&item.path, &content, int(item.line)));
        }
        out.push(Value::Object(o));
        let time = item
            .time
            .map(|t| format!(" {}", clock_time(t)))
            .unwrap_or_default();
        text.push_str(&format!(
            "{}{time}  {}  {}\n",
            iso_date(item.date),
            calendar_kind_name(item.kind),
            item.title
        ));
    }
    let mut result = Object::new();
    result.insert("from", iso_date(from));
    result.insert("to", iso_date(to));
    result.insert("items", out);
    call.ok(result, &text)
}
