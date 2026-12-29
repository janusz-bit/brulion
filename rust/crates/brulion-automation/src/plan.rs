//! What a brulion:// address does in a notebook (`plan.h`, docs/UI.md "Automation"): [`plan`]
//! resolves a [`Request`] against the notebook — the page a name, path, alias or date names, the
//! daily note, the template, the task line — into a [`Plan`] without writing anything;
//! [`execute`] carries out a plan's write through a [`Writer`]: the app's Workspace (the open
//! notebook) or a headless [`Notebook`] (brulion-cli `uri run`, Android's background run, a
//! notebook other than the open one).
//!
//! Error codes ([`Plan::error`], [`Outcome::error`]; docs/UI.md "Automation" lists them for
//! callers): unknown_parameter, missing_parameter, missing_text, missing_title, page_not_found,
//! not_a_page, heading_not_found, block_not_found, exists, template_not_found,
//! date_not_understood, recurrence_not_understood, bad_priority, bad_args, unknown_view,
//! not_utf8, conflict, failed — and from elsewhere: the address's own (`uri`), the policy's
//! (`policy`), unknown_notebook / ambiguous_notebook ([`match_notebook`]), no_notebook,
//! not_approved (an extension's command), cancelled (the user's "Cancel"), busy.

use brulion_dates::{Date, DateSpec, Now, UiLocale, Weekday, iso_date, parse_iso_date};
use brulion_index::VaultIndex;
use brulion_markdown::types::{NoteMode, VaultPath};
use brulion_markdown::{is_encrypted_note_path, journal_date_from_path};
use brulion_notebook::pages::destination_folder;
use brulion_notebook::{
    CaptureKind, DayNote, Edit, Notebook, WriteOptions, WriteResult, WriteStatus, block_from_text,
    build_capture_line, day_note, dialect_config, encrypted_note_stem, encrypted_page_at,
    new_journal_text, new_page_path, new_page_text, planned_page, resolve_encrypted_page_link,
    template_text, without_md_extension,
};
use brulion_qtjson::{Object, Value, parse};
use brulion_text::{detect_eol, fold_key};
use brulion_util::paths;
use brulion_vault::Vault;

use crate::chatlink::clean_prompt;
use crate::edits::{InsertSpec, Place, TaskSpec, build_task, day_of, insert_block};
use crate::policy::{Access, access_of};
use crate::qt::{left, trimmed};
use crate::uri::{Action, Request, action_name};

const PAGE_KEYS: [&str; 3] = ["page", "file", "path"];
const WHERE_KEYS: [&str; 5] = ["date", "daily", "heading", "block", "open"];

/// The views an address may open (docs/UI.md "Navigation"), with the parameters each may take.
static VIEWS: [(&str, &[&str]); 15] = [
    ("journals", &["date"]),
    ("calendar", &["date", "mode"]),
    ("tasks", &["query"]),
    ("habits", &[]),
    ("graph", &[]),
    ("search", &["query", "folder"]),
    ("allPages", &["folder"]),
    ("tags", &[]),
    ("sync", &["tab"]),
    ("importExport", &["tab"]),
    ("trash", &[]),
    ("cleanup", &[]),
    ("settings", &["section"]),
    ("logs", &[]),
    ("chat", &[]),
];

/// The clock and the language dates are read in.
#[derive(Debug, Clone)]
pub struct Context {
    pub now: Now,
    pub locale: UiLocale,
}

/// A request worked out for one notebook.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    pub action: Action,
    pub access: Access,
    /// "" when it can be carried out.
    pub error: String,
    /// What the error is about (a parameter, a name), English.
    pub detail: String,

    /// What to show (Open; after a write with `open`): {view: "page", path, heading?, blockId?,
    /// line?} | {view: "journal", date} | {view: "search", query} | {view: <a view>, …} |
    /// {view: "capture"} (the quick capture dialog).
    pub route: Object,

    // ---- Write ----
    /// The note written.
    pub path: VaultPath,
    /// It is there now (else it is created, from `initial_text`).
    pub exists: bool,
    /// It is a day's encrypted page. [`execute`] refuses it (`note_encrypted`); the app writes
    /// [`planned`]'s text itself while the page is unlocked there.
    pub encrypted: bool,
    /// A missing note's first text: a daily note's template, a new page's text.
    pub initial_text: String,
    /// Action new: a page that must not exist yet.
    pub new_page: bool,
    /// `path` is a daily note (created from the journal template when missing).
    pub journal: bool,
    /// Its day.
    pub day: Option<Date>,
    /// The block added (new: none — the page is `initial_text`).
    pub insert: InsertSpec,
    /// What is written: "note", "task", "reminder", "alarm", "due", "page".
    pub kind: String,
    /// A reminder the block has.
    pub reminder: Option<DateSpec>,
    /// Show the note after writing (`open=yes`; new pages by default).
    pub open: bool,

    // ---- Run ----
    /// The extension's id.
    pub extension: String,
    /// Its command.
    pub command: String,
    /// ctx.args.
    pub args: Object,
    /// ctx's page (`page`), "" none.
    pub page: VaultPath,
}

impl Plan {
    /// It can be carried out.
    pub fn ok(&self) -> bool {
        self.error.is_empty()
    }
}

fn object(pairs: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (k, v) in pairs {
        o.insert(k, v);
    }
    o
}

fn s(text: &str) -> Value {
    Value::from(text)
}

/// A yes/no parameter: "1", "yes", "true", "on", "tak" (and "" when the key is given bare) are
/// yes.
fn yes(request: &Request, key: &str, fallback: bool) -> bool {
    if !request.has(&[key]) {
        return fallback;
    }
    let v = brulion_util::unicode::to_lower(trimmed(&request.value(&[key])));
    if matches!(v.as_str(), "" | "1" | "yes" | "true" | "on" | "tak") {
        return true;
    }
    if matches!(v.as_str(), "0" | "no" | "false" | "off" | "nie") {
        return false;
    }
    fallback
}

/// A page reference split like a wiki link: "Dom#Zakupy" → ("Dom", heading "Zakupy"),
/// "Dom#^abc" → ("Dom", block "abc").
#[derive(Debug, Default)]
struct PageRef {
    name: String,
    heading: String,
    block_id: String,
}

fn split_ref(raw: &str) -> PageRef {
    let t = trimmed(raw);
    let mut out = PageRef::default();
    match t.find('#') {
        Some(hash) if hash > 0 => {
            out.name = trimmed(&t[..hash]).to_owned();
            let fragment = trimmed(&t[hash + 1..]);
            if let Some(id) = fragment.strip_prefix('^') {
                out.block_id = trimmed(id).to_owned();
            } else {
                out.heading = fragment.to_owned();
            }
        }
        _ => out.name = t.to_owned(),
    }
    out
}

#[derive(Debug, Default)]
struct Resolved {
    path: VaultPath,
    exists: bool,
    /// The page of `day`, encrypted.
    encrypted: bool,
    day: Option<Date>,
    error: String,
    detail: String,
}

/// `QFileInfo(vault.absolutePath(path)).isFile()`: a file is there, also through a link (what a
/// new page must not be created over).
fn file_there(vault: &Vault, path: &str) -> bool {
    vault
        .fs()
        .metadata(&vault.absolute_path(path))
        .is_some_and(|m| m.is_file())
}

/// A file of the notebook at `path` on disk, listed by the vault or not. Never a link to a file
/// or a file in a linked folder the vault does not follow (`Vault::reaches`): those are not the
/// notebook's pages.
fn file_on_disk(vault: &Vault, path: &str) -> bool {
    vault.reaches(path) && file_there(vault, path)
}

fn week_start_of(vault: &Vault) -> Weekday {
    dialect_config(vault.config()).week_starts_on
}

fn day_in(vault: &Vault, path: &str) -> Option<Date> {
    if let Some(stem) = encrypted_note_stem(path) {
        return journal_date_from_path(&format!("{stem}.md"), &dialect_config(vault.config()));
    }
    journal_date_from_path(path, &dialect_config(vault.config()))
}

fn journal_of(vault: &mut Vault, day: Date) -> Resolved {
    let note = day_note(vault, day);
    let encrypted = matches!(note, DayNote::Encrypted(_));
    let path = note.to_open().to_owned();
    let exists = encrypted || vault.exists(&path) || file_on_disk(vault, &path);
    let error = if path.is_empty() { "failed" } else { "" };
    Resolved {
        path,
        exists,
        encrypted,
        day: Some(day),
        error: error.to_owned(),
        detail: String::new(),
    }
}

fn not_a_page(detail: &str) -> Resolved {
    Resolved {
        error: "not_a_page".into(),
        detail: detail.to_owned(),
        ..Resolved::default()
    }
}

/// The page `name` names, as brulion-cli reads a reference: a path (with or without ".md", any
/// letter case), "today" or an ISO date, a page name or an alias as [[links]] read it, else a day
/// a date phrase names. `may_be_new`: a name nothing has is the path a new page of that name
/// gets.
fn resolve_page(
    raw_name: &str,
    vault: &mut Vault,
    index: &VaultIndex,
    context: &Context,
    may_be_new: bool,
) -> Resolved {
    let mut name = trimmed(raw_name);
    while let Some(rest) = name.strip_prefix('/') {
        name = rest;
    }
    if name.is_empty() {
        return Resolved {
            error: "missing_parameter".into(),
            detail: "page".into(),
            ..Resolved::default()
        };
    }
    // 1. A path of a file.
    let path = paths::normalize(name);
    if path.is_empty() || path.starts_with("../") || path == ".." {
        return not_a_page(left(name, 200));
    }
    // Never a file the notebook hides (.trash/, .brulion/, .obsidian/, .git/ …).
    if paths::is_ignored(&path) {
        return not_a_page(left(name, 200));
    }
    let mut candidates = vec![path.clone()];
    if !paths::is_markdown(&path) {
        candidates.push(format!("{path}.md"));
    }
    for c in &candidates {
        let spelled = vault.existing_case(c);
        if let Some(st) = vault.stat(&spelled)
            && !st.is_dir
        {
            if is_encrypted_note_path(&spelled) {
                let day = day_in(vault, &spelled);
                return Resolved {
                    path: spelled,
                    exists: true,
                    encrypted: true,
                    day,
                    ..Resolved::default()
                };
            }
            if !paths::is_markdown(&spelled) {
                return Resolved {
                    error: "not_a_page".into(),
                    detail: spelled,
                    ..Resolved::default()
                };
            }
            let day = day_in(vault, &spelled);
            return Resolved {
                path: spelled,
                exists: true,
                day,
                ..Resolved::default()
            };
        }
    }
    for c in &candidates {
        if paths::is_markdown(c) && file_on_disk(vault, c) {
            // Just arrived on disk (the vault has not listed it yet).
            let day = day_in(vault, c);
            return Resolved {
                path: c.clone(),
                exists: true,
                day,
                ..Resolved::default()
            };
        }
    }
    let week_start = week_start_of(vault);
    // 2. A day named unmistakably.
    if !name.contains('/') {
        if let Some(iso) = parse_iso_date(name) {
            return journal_of(vault, iso);
        }
        if brulion_qt::eq_ignoring_case(name, "today") {
            return journal_of(vault, context.now.date());
        }
    }
    // 3. A page name or an alias, as links read it.
    if let Some(linked) = index.resolve_link(&without_md_extension(name), "")
        && paths::is_markdown(&linked)
    {
        let day = day_in(vault, &linked);
        return Resolved {
            path: linked.to_string(),
            exists: true,
            day,
            ..Resolved::default()
        };
    }
    // 3b. An encrypted note of that name or path.
    if let Some(encrypted) = resolve_encrypted_page_link(vault, name, "") {
        let day = day_in(vault, &encrypted);
        return Resolved {
            path: encrypted,
            exists: true,
            encrypted: true,
            day,
            ..Resolved::default()
        };
    }
    // 4. A day a phrase names ("wczoraj", "w piątek").
    if !name.contains('/')
        && let Some(day) = day_of(name, &context.now, week_start, context.locale)
    {
        return journal_of(vault, day);
    }
    if may_be_new {
        let path = new_page_path(vault, name);
        if path.is_empty() || paths::is_ignored(&path) {
            return not_a_page(left(name, 200));
        }
        // The name of a day in the notebook's own form ("24.12.2026"), or its path.
        if let Some(day) = day_in(vault, &path) {
            return journal_of(vault, day);
        }
        if let Some(encrypted) = encrypted_page_at(vault, &path) {
            let day = day_in(vault, &encrypted);
            return Resolved {
                path: encrypted,
                exists: true,
                encrypted: true,
                day,
                ..Resolved::default()
            };
        }
        return Resolved {
            path,
            ..Resolved::default()
        };
    }
    Resolved {
        error: "page_not_found".into(),
        detail: left(name, 200).to_owned(),
        ..Resolved::default()
    }
}

/// A template named by `name`: a page of the templates folder (its name or a path inside it),
/// else any page the name resolves to inside it.
fn template_named(raw_name: &str, vault: &mut Vault, index: &VaultIndex) -> Option<VaultPath> {
    let name = without_md_extension(trimmed(raw_name));
    if name.is_empty() {
        return None;
    }
    let folder = paths::normalize(&vault.config().templates_folder);
    let key = fold_key(&name);
    let mut by_title: Option<VaultPath> = None;
    for f in vault.markdown_files() {
        let inside = folder.is_empty() || f.path.starts_with(&format!("{folder}/"));
        if !inside {
            continue;
        }
        let relative = paths::strip_markdown_extension(if folder.is_empty() {
            f.path.as_str()
        } else {
            &f.path[folder.len() + 1..]
        });
        if fold_key(relative) == key {
            return Some(f.path);
        }
        if by_title.is_none() && fold_key(paths::page_title(&f.path)) == key {
            by_title = Some(f.path.clone());
        }
    }
    if by_title.is_some() {
        return by_title;
    }
    index
        .resolve_link(&name, "")
        .filter(|linked| {
            paths::is_markdown(linked)
                && (folder.is_empty() || linked.starts_with(&format!("{folder}/")))
        })
        .map(|linked| linked.to_string())
}

fn failed(mut plan: Plan, error: &str, detail: &str) -> Plan {
    plan.error = error.to_owned();
    plan.detail = detail.to_owned();
    plan
}

/// Where append, prepend and task write: a page, a day, today's note; its heading or block.
fn target(
    mut plan: Plan,
    request: &Request,
    vault: &mut Vault,
    index: &VaultIndex,
    context: &Context,
) -> Plan {
    let page_value = request.value(&PAGE_KEYS);
    let date_value = request.value(&["date"]);
    if !trimmed(&page_value).is_empty() && !trimmed(&date_value).is_empty() {
        return failed(plan, "unknown_parameter", "page and date");
    }
    let (where_, page_ref) = if !trimmed(&page_value).is_empty() {
        let page_ref = split_ref(&page_value);
        let resolved = resolve_page(
            &page_ref.name,
            vault,
            index,
            context,
            yes(request, "create", false),
        );
        (resolved, page_ref)
    } else if !trimmed(&date_value).is_empty() {
        let Some(day) = day_of(
            &date_value,
            &context.now,
            week_start_of(vault),
            context.locale,
        ) else {
            return failed(plan, "date_not_understood", "date");
        };
        (journal_of(vault, day), PageRef::default())
    } else {
        (journal_of(vault, context.now.date()), PageRef::default())
    };
    if !where_.error.is_empty() {
        return failed(plan, &where_.error, &where_.detail);
    }
    plan.path = where_.path;
    plan.exists = where_.exists;
    plan.encrypted = where_.encrypted;
    plan.journal = where_.day.is_some();
    plan.day = where_.day;
    if !plan.exists
        && let Some(day) = where_.day
    {
        plan.initial_text = new_journal_text(vault, day, &context.now, context.locale);
    }
    let heading = request.value(&["heading"]);
    let block = request.value(&["block"]);
    if (!heading.is_empty() || !block.is_empty())
        && (!page_ref.heading.is_empty() || !page_ref.block_id.is_empty())
    {
        return failed(plan, "unknown_parameter", "heading or block given twice");
    }
    plan.insert.heading = if heading.is_empty() {
        page_ref.heading
    } else {
        heading
    };
    plan.insert.block_id = if block.is_empty() {
        page_ref.block_id
    } else {
        block
    };
    if !trimmed(&plan.insert.heading).is_empty() && !trimmed(&plan.insert.block_id).is_empty() {
        return failed(plan, "unknown_parameter", "heading and block");
    }
    plan.open = yes(request, "open", false);
    plan
}

fn page_route(path: &str, day: Option<Date>) -> Object {
    if let Some(day) = day {
        return object(vec![
            ("view", s("journal")),
            ("date", s(&iso_date(day))),
            ("path", s(path)),
        ]);
    }
    object(vec![("view", s("page")), ("path", s(path))])
}

fn strings(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|k| (*k).to_owned()).collect()
}

/// The view `name` names (also "journal", "home", "pages"), case aside.
fn view_named(raw_name: &str) -> Option<(&'static str, &'static [&'static str])> {
    let name = trimmed(raw_name);
    let eq = |other: &str| brulion_qt::eq_ignoring_case(name, other);
    let name = if eq("journal") || eq("home") {
        "journals"
    } else if eq("pages") || eq("all-pages") {
        "allPages"
    } else if eq("import") || eq("export") {
        "importExport"
    } else {
        name
    };
    VIEWS
        .iter()
        .find(|(view, _)| brulion_qt::eq_ignoring_case(name, view))
        .copied()
}

/// The parameters each action reads (beside the common ones: `uri`), for the unknown_parameter
/// check and the documentation.
pub fn known_parameters(action: Action) -> Vec<String> {
    let mut page_where = strings(&PAGE_KEYS);
    page_where.extend(strings(&WHERE_KEYS));
    match action {
        Action::Open => {
            let mut keys = strings(&PAGE_KEYS);
            keys.extend(strings(&["heading", "block", "line"]));
            keys
        }
        Action::Daily => strings(&["date"]),
        Action::New => strings(&[
            "title", "name", "page", "folder", "template", "text", "content", "mode", "open",
        ]),
        Action::Append | Action::Prepend => {
            page_where.extend(strings(&["text", "content", "create"]));
            page_where
        }
        Action::Task => {
            page_where.extend(strings(&[
                "text",
                "content",
                "due",
                "scheduled",
                "start",
                "remind",
                "alarm",
                "every",
                "priority",
                "parse",
                "create",
            ]));
            page_where
        }
        Action::Capture => strings(&["text", "open"]),
        Action::Search => strings(&["query", "q", "text"]),
        Action::View => {
            let mut keys = strings(&["name", "view"]);
            for (_, view_keys) in VIEWS.iter() {
                for k in view_keys.iter() {
                    if !keys.iter().any(|x| x.as_str() == *k) {
                        keys.push((*k).to_owned());
                    }
                }
            }
            keys
        }
        Action::Run => strings(&["extension", "command", "args", "page"]),
        Action::Pair => strings(&["url", "address", "code"]),
        Action::Chat => strings(&["prompt", "partner", "page"]),
    }
}

/// Work out `request` in the notebook of `vault` and `index` (complete) at `context`. Never
/// writes.
pub fn plan(request: &Request, vault: &mut Vault, index: &VaultIndex, context: &Context) -> Plan {
    let mut out = Plan {
        action: request.action,
        access: access_of(request),
        ..Plan::default()
    };
    let unknown = request.unknown_keys(&known_parameters(request.action));
    if !unknown.is_empty() {
        return failed(out, "unknown_parameter", left(&unknown.join(", "), 200));
    }
    let week_start = week_start_of(vault);
    let text = request.value(&["text", "content"]);

    match request.action {
        Action::Open => {
            let page_ref = split_ref(&request.value(&PAGE_KEYS));
            if page_ref.name.is_empty() {
                return failed(out, "missing_parameter", "page");
            }
            let page = resolve_page(&page_ref.name, vault, index, context, false);
            if !page.error.is_empty() {
                return failed(out, &page.error, &page.detail);
            }
            out.path = page.path.clone();
            out.exists = page.exists;
            out.route = page_route(&page.path, page.day);
            if page.day.is_some() && !page.exists {
                return out; // a day without a note: its empty day
            }
            let mut heading = request.value(&["heading"]);
            let mut block = request.value(&["block"]);
            if heading.is_empty() {
                heading = page_ref.heading;
            }
            if block.is_empty() {
                block = page_ref.block_id;
            }
            if !trimmed(&heading).is_empty()
                || !trimmed(&block).is_empty()
                || request.has(&["line"])
            {
                out.route = object(vec![("view", s("page")), ("path", s(&page.path))]);
            }
            if !trimmed(&heading).is_empty() {
                out.route.insert("heading", s(trimmed(&heading)));
            }
            if !trimmed(&block).is_empty() {
                let mut id = trimmed(&block);
                if id.starts_with("((") && id.ends_with("))") {
                    id = id.get(2..id.len() - 2).unwrap_or(id);
                }
                if let Some(rest) = id.strip_prefix('^') {
                    id = rest;
                }
                out.route.insert("blockId", s(trimmed(id)));
            }
            if request.has(&["line"]) {
                match brulion_qt::string_to_i32(trimmed(&request.value(&["line"]))) {
                    Some(line) if line >= 1 => {
                        out.route.insert("line", Value::from(line - 1));
                    }
                    _ => return failed(out, "missing_parameter", "line (a number from 1)"),
                }
            }
            out
        }
        Action::Daily => {
            let date = request.value(&["date"]);
            let day = if trimmed(&date).is_empty() {
                Some(context.now.date())
            } else {
                day_of(&date, &context.now, week_start, context.locale)
            };
            let Some(day) = day else {
                return failed(out, "date_not_understood", "date");
            };
            let journal = journal_of(vault, day);
            out.path = journal.path;
            out.exists = journal.exists;
            out.journal = true;
            out.day = Some(day);
            out.route = object(vec![("view", s("journal")), ("date", s(&iso_date(day)))]);
            out
        }
        Action::Search => {
            let query = request.value(&["query", "q", "text"]);
            out.route = object(vec![("view", s("search")), ("query", s(trimmed(&query)))]);
            out
        }
        Action::Pair => {
            // Only the dialog, filled in: the user pairs (a link never adds a computer by
            // itself).
            let url = request.value(&["url", "address"]);
            let url = trimmed(&url);
            if url.is_empty() {
                return failed(out, "missing_parameter", "url");
            }
            let code = request.value(&["code"]);
            out.route = object(vec![
                ("view", s("settings")),
                ("section", s("ai")),
                ("pairUrl", s(left(url, 2000))),
                ("pairCode", s(left(trimmed(&code), 64))),
            ]);
            out
        }
        Action::Chat => {
            // A new conversation's draft: the prompt in the field, never sent (the user presses
            // Send), without what nobody sees — and the view says so.
            let prompt = clean_prompt(&request.value(&["prompt"]), crate::MAX_PROMPT_LENGTH);
            out.route = object(vec![
                ("view", s("chat")),
                ("new", Value::from(true)),
                ("fromLink", Value::from(true)),
            ]);
            if !prompt.text.is_empty() {
                out.route.insert("draft", s(&prompt.text));
            }
            if prompt.hidden > 0 {
                out.route.insert(
                    "hidden",
                    Value::from(i64::try_from(prompt.hidden).unwrap_or(0)),
                );
            }
            if prompt.capped {
                out.route.insert("capped", Value::from(true));
            }
            // Who answers: the app keeps it only when that partner is set up on the device.
            let partner = clean_prompt(&request.value(&["partner"]), 200).text;
            if !partner.is_empty() {
                out.route.insert("partner", s(&partner));
            }
            // The page it is about, when the notebook has it.
            let name = clean_prompt(&request.value(&["page"]), 500).text;
            if !name.is_empty() {
                let page = resolve_page(&split_ref(&name).name, vault, index, context, false);
                if page.error.is_empty() && page.exists {
                    let title = encrypted_note_stem(&page.path)
                        .map_or_else(|| paths::page_title(&page.path), paths::basename);
                    out.route.insert("page", s(title));
                } else {
                    out.route.insert("pageMissing", s(&name));
                }
            }
            out
        }
        Action::View => {
            let name = request.value(&["name", "view"]);
            if trimmed(&name).is_empty() {
                return failed(out, "missing_parameter", "name");
            }
            let Some((view_name, view_keys)) = view_named(&name) else {
                return failed(out, "unknown_view", left(trimmed(&name), 64));
            };
            out.route = object(vec![("view", s(view_name))]);
            for (key, value) in &request.params {
                if key == "name" || key == "view" {
                    continue;
                }
                if !view_keys.contains(&key.as_str()) {
                    return failed(out, "unknown_parameter", key);
                }
                let mut v = trimmed(value).to_owned();
                if key == "date" {
                    let Some(day) = day_of(&v, &context.now, week_start, context.locale) else {
                        return failed(out, "date_not_understood", "date");
                    };
                    v = iso_date(day);
                }
                // allPages and search take the folder as `path` / `folder` (docs/UI.md
                // "Navigation").
                let route_key = if key == "folder" && view_name == "allPages" {
                    "path"
                } else {
                    key.as_str()
                };
                out.route.insert(route_key, Value::from(v));
            }
            out
        }
        Action::Capture => {
            if trimmed(&text).is_empty() {
                out.route = object(vec![("view", s("capture"))]);
                return out;
            }
            let line = build_capture_line(&text, Some(&context.now), week_start, context.locale);
            if line.kind == CaptureKind::Empty {
                return failed(out, "missing_text", "text");
            }
            // Today's note.
            let mut where_ = target(out, &Request::default(), vault, index, context);
            if !where_.ok() {
                return where_;
            }
            where_.insert.block = line.block;
            let kind = match line.kind {
                CaptureKind::Reminder => "reminder",
                CaptureKind::Due => "due",
                _ => "note",
            };
            where_.kind = kind.to_owned();
            if line.kind == CaptureKind::Reminder {
                where_.reminder = line.when;
            }
            where_.open = yes(request, "open", false);
            where_
        }
        Action::Append | Action::Prepend => {
            if trimmed(&text).is_empty() {
                return failed(out, "missing_text", "text");
            }
            let mut where_ = target(out, request, vault, index, context);
            if !where_.ok() {
                return where_;
            }
            where_.insert.block = block_from_text(&text);
            where_.insert.place = if request.action == Action::Prepend {
                Place::Start
            } else {
                Place::End
            };
            where_.kind = "note".into();
            where_
        }
        Action::Task => {
            let mut spec = TaskSpec {
                text: text.clone(),
                due: request.value(&["due"]),
                scheduled: request.value(&["scheduled"]),
                start: request.value(&["start"]),
                remind: request.value(&["remind"]),
                every: request.value(&["every"]),
                priority: request.value(&["priority"]),
                parse_text: yes(request, "parse", true),
                ..TaskSpec::default()
            };
            // alarm=yes makes the reminder an alarm; alarm=<a date> is the alarm itself.
            if request.has(&["alarm"]) {
                let alarm = trimmed(&request.value(&["alarm"])).to_owned();
                let lower = brulion_util::unicode::to_lower(&alarm);
                let flag = matches!(lower.as_str(), "" | "1" | "yes" | "true" | "on" | "tak");
                if flag {
                    spec.alarm = true;
                } else if !matches!(lower.as_str(), "0" | "no" | "false" | "off" | "nie") {
                    if !trimmed(&spec.remind).is_empty() {
                        return failed(out, "unknown_parameter", "remind and alarm");
                    }
                    spec.remind = alarm;
                    spec.alarm = true;
                }
            }
            let default_time = vault.config().default_reminder_time;
            let task = build_task(
                &spec,
                &context.now,
                week_start,
                context.locale,
                default_time,
            );
            if !task.error.is_empty() {
                return failed(out, &task.error, &task.detail);
            }
            let mut where_ = target(out, request, vault, index, context);
            if !where_.ok() {
                return where_;
            }
            where_.insert.block = task.block;
            let kind = if task.reminder.is_some() {
                if task.alarm { "alarm" } else { "reminder" }
            } else if task.due.is_some() {
                "due"
            } else {
                "task"
            };
            where_.kind = kind.to_owned();
            where_.reminder = task.reminder;
            where_
        }
        Action::New => plan_new(request, out, &text, vault, index, context),
        Action::Run => {
            out.extension = trimmed(&request.value(&["extension"])).to_owned();
            out.command = trimmed(&request.value(&["command"])).to_owned();
            // "silownia/rekord" in one parameter.
            if out.command.is_empty() && out.extension.contains('/') {
                let (extension, command) = out.extension.split_once('/').unwrap_or_default();
                out.command = command.to_owned();
                out.extension = extension.to_owned();
            } else if out.extension.is_empty() && out.command.contains('/') {
                let (extension, command) = out.command.split_once('/').unwrap_or_default();
                out.extension = extension.to_owned();
                out.command = command.to_owned();
            }
            if out.extension.is_empty() {
                return failed(out, "missing_parameter", "extension");
            }
            if out.command.is_empty() {
                return failed(out, "missing_parameter", "command");
            }
            let args = request.value(&["args"]);
            let args = trimmed(&args);
            if !args.is_empty() {
                match parse(args.as_bytes()) {
                    Ok(Value::Object(o)) => out.args = o,
                    _ => return failed(out, "bad_args", "args must be a JSON object"),
                }
            }
            let page = request.value(&["page"]);
            if !trimmed(&page).is_empty() {
                let resolved = resolve_page(&split_ref(&page).name, vault, index, context, false);
                if !resolved.error.is_empty() {
                    return failed(out, &resolved.error, &resolved.detail);
                }
                out.page = resolved.path;
            }
            out
        }
    }
}

/// `brulion://new`: a page that must not exist yet, from a template and a text.
fn plan_new(
    request: &Request,
    mut out: Plan,
    text: &str,
    vault: &mut Vault,
    index: &VaultIndex,
    context: &Context,
) -> Plan {
    let title_value = request.value(&["title", "name", "page"]);
    let title = without_md_extension(trimmed(&title_value));
    if title.is_empty() {
        return failed(out, "missing_title", "title");
    }
    // A folder the address makes is named as a new folder is (docs/SYNTAX.md §1 "Folders").
    let folder_value = destination_folder(vault, trimmed(&request.value(&["folder"])));
    // (An empty `folder=` is the notebook's root, as the C++'s non-null empty string.)
    let folder = request.has(&["folder"]).then_some(folder_value.as_str());
    let planned = planned_page(vault, &title, folder);
    if planned.path.is_empty() {
        return failed(out, "not_a_page", left(&title, 200));
    }
    out.path = planned.path.clone();
    if planned.existing || vault.exists(&out.path) || file_there(vault, &out.path) {
        out.exists = true;
        out.route = page_route(&out.path, None);
        let path = out.path.clone();
        return failed(out, "exists", &path);
    }
    let mut content = String::new();
    let template = request.value(&["template"]);
    if !trimmed(&template).is_empty() {
        let Some(tpl) = template_named(&template, vault, index) else {
            return failed(out, "template_not_found", left(trimmed(&template), 200));
        };
        content = template_text(
            vault,
            &tpl,
            context.now.datetime,
            paths::page_title(&out.path),
            context.locale,
        );
    }
    if !trimmed(text).is_empty() {
        if trimmed(&content).is_empty() {
            content = text.to_owned();
        } else {
            let eol = detect_eol(&content).as_str();
            let base = content.trim_end_matches(['\n', '\r']);
            content = format!("{base}{eol}{eol}{}", text.replace('\n', eol));
        }
        if !content.ends_with('\n') {
            let eol = detect_eol(&content).as_str();
            content.push_str(eol);
        }
    }
    let mut mode: Option<NoteMode> = None;
    let m = brulion_util::unicode::to_lower(trimmed(&request.value(&["mode"])));
    if !m.is_empty() {
        match m.as_str() {
            "outline" | "konspekt" => mode = Some(NoteMode::Outline),
            "document" | "dokument" => mode = Some(NoteMode::Document),
            _ => return failed(out, "unknown_parameter", "mode (outline or document)"),
        }
    }
    out.initial_text = new_page_text(vault, &out.path, mode, &content);
    out.new_page = true;
    out.kind = "page".into();
    out.open = yes(request, "open", true);
    out.route = page_route(&out.path, None);
    out
}

/// What [`planned`] works out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedText {
    /// The text the note ends up with.
    pub text: String,
    /// The block's first line in it (0-based); `None` when unknown.
    pub line: Option<usize>,
}

/// The text `plan` would leave in its note, given the note's `current` text (`exists` false: a
/// missing note) — what [`execute`] writes, for a preview; the error code when it cannot.
pub fn planned(plan: &Plan, current: &str, exists: bool) -> Result<PlannedText, String> {
    if plan.new_page {
        if exists {
            return Err("exists".into());
        }
        return Ok(PlannedText {
            text: plan.initial_text.clone(),
            line: Some(0),
        });
    }
    let base = if exists { current } else { &plan.initial_text };
    let inserted = insert_block(base, &plan.insert);
    if !inserted.ok {
        return Err(inserted.error);
    }
    Ok(PlannedText {
        text: inserted.content,
        line: inserted.line,
    })
}

/// The result of a request, as callers get it (brulion-cli's JSON, Android's result broadcast,
/// the x-callback parameters).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outcome {
    pub ok: bool,
    /// `action_name()`.
    pub action: String,
    /// A code ("" when ok).
    pub error: String,
    /// English, for logs and callers.
    pub message: String,
    /// The note opened or written.
    pub path: VaultPath,
    /// The written block's line (0-based).
    pub line: Option<usize>,
    pub created: bool,
    /// What was written.
    pub block: String,
    /// [`Plan::kind`].
    pub kind: String,
    /// A reminder written (Android arms it at once).
    pub reminder: Option<DateSpec>,
    pub alarm: bool,
    /// What the app shows.
    pub route: Object,
    /// The request's id.
    pub id: String,
}

impl Outcome {
    /// {ok, action, error?, message?, path?, line? (1-based), created?, block?, kind?, reminder?
    /// ("YYYY-MM-DD HH:mm"), alarm?, route?, id?}
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("ok", Value::from(self.ok));
        o.insert("action", s(&self.action));
        let mut put = |key: &str, value: &str| {
            if !value.is_empty() {
                o.insert(key, s(value));
            }
        };
        put("error", &self.error);
        put("message", &self.message);
        put("path", &self.path);
        if let Some(line) = self.line {
            o.insert("line", Value::from(i64::try_from(line + 1).unwrap_or(0)));
        }
        if self.created {
            o.insert("created", Value::from(true));
        }
        let mut put = |key: &str, value: &str| {
            if !value.is_empty() {
                o.insert(key, s(value));
            }
        };
        put("block", &self.block);
        put("kind", &self.kind);
        if let Some(reminder) = &self.reminder {
            o.insert("reminder", s(&reminder.to_string()));
        }
        if self.alarm {
            o.insert("alarm", Value::from(true));
        }
        if !self.route.is_empty() {
            o.insert("route", Value::Object(self.route.clone()));
        }
        if !self.id.is_empty() {
            o.insert("id", s(&self.id));
        }
        o
    }

    /// The x-success / x-error parameters: path, line (1-based), id — errorCode and errorMessage
    /// for an error.
    pub fn callback_params(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if !self.ok {
            out.push(("errorCode".to_owned(), self.error.clone()));
            out.push(("errorMessage".to_owned(), self.message.clone()));
        }
        if !self.path.is_empty() {
            out.push(("path".to_owned(), self.path.clone()));
        }
        if let Some(line) = self.line {
            out.push(("line".to_owned(), (line + 1).to_string()));
        }
        if !self.id.is_empty() {
            out.push(("id".to_owned(), self.id.clone()));
        }
        out
    }
}

/// An outcome that is only an error.
pub fn failure(error: &str, message: &str, action: Action) -> Outcome {
    Outcome {
        action: action_name(action).to_owned(),
        error: error.to_owned(),
        message: message.to_owned(),
        ..Outcome::default()
    }
}

/// What [`execute`] writes through.
pub trait Writer {
    /// Apply `edit` to `path` as [`Notebook::edit`] does (compare-and-swap, History).
    fn edit(&mut self, path: &str, edit: Edit<'_>, options: &WriteOptions) -> WriteResult;
}

/// A headless notebook as the [`Writer`] (brulion-cli, Android's background run).
#[derive(Debug)]
pub struct NotebookWriter<'a> {
    notebook: &'a mut Notebook,
}

impl<'a> NotebookWriter<'a> {
    pub fn new(notebook: &'a mut Notebook) -> Self {
        Self { notebook }
    }
}

impl Writer for NotebookWriter<'_> {
    fn edit(&mut self, path: &str, edit: Edit<'_>, options: &WriteOptions) -> WriteResult {
        self.notebook.edit(path, edit, options)
    }
}

/// Carry out `plan`'s write ([`Access::Write`]); an Open plan's outcome is its route, a Run
/// plan's an error (the app runs commands). A failed plan is its error.
pub fn execute(plan: &Plan, writer: &mut dyn Writer, request_id: &str) -> Outcome {
    let mut out = Outcome {
        action: action_name(plan.action).to_owned(),
        id: request_id.to_owned(),
        path: plan.path.clone(),
        route: plan.route.clone(),
        ..Outcome::default()
    };
    if !plan.ok() {
        out.error = plan.error.clone();
        out.message = plan.detail.clone();
        return out;
    }
    if plan.access == Access::Open {
        out.ok = true;
        return out;
    }
    if plan.access == Access::Run {
        out.error = "needs_app".into();
        out.message = "extension commands run in the app".into();
        return out;
    }
    if plan.encrypted {
        out.error = "note_encrypted".into();
        out.message = plan.path.clone();
        return out;
    }
    let options = WriteOptions {
        may_create: plan.new_page || plan.journal || !plan.exists,
        initial_text: if plan.new_page {
            String::new()
        } else {
            plan.initial_text.clone()
        },
        ..WriteOptions::default()
    };
    let mut line: Option<usize> = None;
    let mut why = String::new();
    let written = {
        let mut edit = |current: &str, exists: bool| -> Option<String> {
            why.clear();
            match planned(plan, current, exists) {
                Ok(p) => {
                    line = p.line;
                    Some(p.text)
                }
                Err(code) => {
                    why = code;
                    None
                }
            }
        };
        writer.edit(&plan.path, &mut edit, &options)
    };
    match written.status {
        WriteStatus::Written | WriteStatus::Unchanged | WriteStatus::DryRun => {
            out.ok = true;
            out.created = written.created;
            out.line = line;
            out.block = if plan.new_page {
                String::new()
            } else {
                plan.insert.block.clone()
            };
            out.kind = plan.kind.clone();
            out.reminder = plan.reminder;
            out.alarm = plan.kind == "alarm";
            if !plan.new_page
                && let Some(line) = line
            {
                out.route = object(vec![
                    ("view", s("page")),
                    ("path", s(&plan.path)),
                    ("line", Value::from(i64::try_from(line).unwrap_or(0))),
                ]);
            }
            return out;
        }
        WriteStatus::Refused => {
            out.error = if why.is_empty() { "failed".into() } else { why };
        }
        WriteStatus::NotFound => out.error = "page_not_found".into(),
        WriteStatus::HashMismatch | WriteStatus::Conflict => out.error = "conflict".into(),
        WriteStatus::Encoding => out.error = "not_utf8".into(),
        WriteStatus::Failed => out.error = "failed".into(),
    }
    out.message = if written.error.is_empty() {
        plan.path.clone()
    } else {
        written.error
    };
    out
}

/// A notebook the device knows (the open one, the recent ones).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownNotebook {
    /// Absolute folder.
    pub root: String,
    /// What it is called (its folder's name unless it has another).
    pub name: String,
}

/// [`match_notebook`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotebookMatch {
    /// Into the list; `None` with `error`.
    pub index: Option<usize>,
    /// "unknown_notebook", "ambiguous_notebook".
    pub error: String,
    /// The candidates of an ambiguous name.
    pub names: Vec<String>,
}

/// `QDir::isAbsolutePath`.
fn is_absolute_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with(":/") {
        return true;
    }
    cfg!(windows) && {
        let b = path.as_bytes();
        b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\')
    }
}

/// `QDir::homePath()`.
fn home_path() -> String {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map(|h| brulion_qt::clean_path(&h))
        .unwrap_or_else(|_| "/".to_owned())
}

/// The notebook `wanted` names among `known`: an absolute folder (as given, then ignoring letter
/// case), else a name — the notebook's name or its folder's, case and diacritics aside.
pub fn match_notebook(raw_wanted: &str, known: &[KnownNotebook]) -> NotebookMatch {
    let mut out = NotebookMatch::default();
    let wanted = trimmed(raw_wanted);
    if wanted.is_empty() || known.is_empty() {
        out.error = "unknown_notebook".into();
        return out;
    }
    if is_absolute_path(wanted) || wanted.starts_with('~') {
        let path = brulion_qt::clean_path(&if let Some(rest) = wanted.strip_prefix('~') {
            format!("{}{rest}", home_path())
        } else {
            wanted.to_owned()
        });
        for case_sensitive in [true, false] {
            let hits: Vec<usize> = known
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    let root = brulion_qt::clean_path(&n.root);
                    if case_sensitive {
                        root == path
                    } else {
                        brulion_qt::eq_ignoring_case(&root, &path)
                    }
                })
                .map(|(i, _)| i)
                .collect();
            if hits.len() == 1 {
                out.index = Some(hits[0]);
                return out;
            }
        }
        out.error = "unknown_notebook".into();
        return out;
    }
    let key = fold_key(wanted);
    let hits: Vec<usize> = known
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            fold_key(&n.name) == key || fold_key(n.root.rsplit('/').next().unwrap_or("")) == key
        })
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        1 => out.index = Some(hits[0]),
        0 => out.error = "unknown_notebook".into(),
        _ => {
            out.error = "ambiguous_notebook".into();
            out.names = hits.iter().map(|&i| known[i].root.clone()).collect();
        }
    }
    out
}
