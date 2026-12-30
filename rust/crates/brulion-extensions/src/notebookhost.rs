//! The [`Host`] of extensions over a notebook (`notebookhost.h`): a [`Vault`] and its
//! [`VaultIndex`] (the app's workspace, the command line's notebook, tests). Reads come from the
//! index (blocks with their task status, tags, properties and children, never parsed again by the
//! script), writes go to the vault with content-preserving edits ([`crate::blockedit`],
//! `brulion_notebook`'s journals and pages).
//!
//! A block's reference is an `ItemRef` line reference ("Dziennik/2026-11-11.md#L3@1a2b3c4d");
//! `replace_block` resolves it against the file as it is now: the same line, or the same text
//! moved by up to 50 lines, else "stale" and nothing is written. A reference is taken only as a
//! block had it — a note the index knows, a line and its hash: a script may pass any text, and no
//! text makes the host read or write another file of the notebook's folder (.git/config, an
//! attachment).
//!
//! A dry run ([`Options::dry_run`]: `brulion-cli extension check / run / eval`) writes nothing:
//! every write is applied to the page's text as it would be — the same edits — and kept in
//! [`NotebookHost::dry_writes`]; `read` and later writes of the same run see those texts, the index
//! (blocks, search, query) the notebook as it is.
//!
//! Single-threaded (the vault's and the index's thread): the vault and the index are shared as
//! `Rc<RefCell<…>>`, borrowed only inside a call.

use std::cell::RefCell;
use std::collections::HashSet;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use brulion_dates::{Date, Now, ui_locale_or};
use brulion_index::query::{QueryOptions, parse_query};
use brulion_index::resolve::{NameTable, TargetForm};
use brulion_index::{ParsedNote, ReplacedNote, VaultIndex, run_query};
use brulion_markdown::types::{Block, BlockKind, LinkKind};
use brulion_markdown::{
    VaultConfig as DialectConfig, is_encrypted_note_path, parse_note, set_task_status, status_char,
    status_from_checkbox,
};
use brulion_notebook::{
    EncryptedDay, ResolvedStatus, append_block, create_planned_page, day_note, dialect_config,
    ensure_journal, format_line_ref, new_journal_text, new_page_text, parse_item_ref, planned_page,
    resolve, resolve_encrypted_page_link, vault_config_json,
};
use brulion_text::{compare_names, fold_key, split_lines};
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::nfc;
use brulion_vault::{ChangeSource, Vault, WriteOutcome};
use jiff::civil::DateTime;

use crate::appapi::{
    app_operations, notebook_setting, notebook_setting_rows, notebook_setting_value,
    variant_map_to_object,
};
use crate::blockedit::{
    Placement, block_line_text, insert_block_lines, insert_lines_at, plain_words,
    remove_block_lines, remove_line_at, replace_block_text, replace_line_text, set_block_property,
    task_character,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::engine::Limits;
use crate::engine::json_to_variant;
use crate::host::{
    BlockQuery, Host, HostError, InsertAt, ModuleSource, NoteLink, NotifySpec, PageQuery,
    TimerSpec, Variant, VariantExt, VariantMap, vtext,
};
use crate::pageextension::{is_extension_page, page_tags, read_page_extension};
use crate::reactions::as_indexed;
use crate::text::parse_day;
use crate::typecheck::TypeChecker;

/// What an extension's settings may take in the device state, as compact JSON.
pub const MAX_SETTINGS_BYTES: usize = 64 * 1024;

/// How often a line is added again to a page that was written meanwhile.
const MAX_APPEND_TRIES: usize = 10;

/// The key of an extension's settings in the notebook's device state (`LocalStore`): a JSON
/// object.
pub fn settings_store_key(extension: &str) -> String {
    format!("extensions/settings/{extension}")
}

/// `brulion.require`'s gate: the page's path, the code's hash (`PageExtension::hash`), and the
/// exact page text loaded by [`NotebookHost::module`]; "" when the page may run.
pub type ModuleAllowedFn = Rc<dyn Fn(&str, &str, &str) -> String>;

/// How a host is set up.
#[derive(Clone)]
pub struct Options {
    /// Local wall-clock time; unset: the system's.
    pub now: Option<Rc<dyn Fn() -> DateTime>>,
    /// Written text ("pl" | "en").
    pub language: String,
    pub ui_language: String,
    /// Update the index right after each write (a caller whose index does not follow the vault's
    /// changes by itself: tests, the command line).
    pub update_index: bool,
    /// `blocks` returns at most this many (each with its subtree).
    pub max_blocks: usize,
    /// Write nothing: [`NotebookHost::dry_writes`] has what would have been written.
    pub dry_run: bool,
    /// `brulion.require`: whether this device lets the extension page `path` with the code `hash`
    /// and loaded page text `content` run — "" when it does, else why not ("waits for approval on
    /// this device"). Unset: every extension page may (a sandbox: `brulion-cli extension …`,
    /// `brulion.checkExtension`).
    pub module_allowed: Option<ModuleAllowedFn>,
    /// Luau's type checker for `brulion.checkExtension` (none: nothing is checked).
    pub type_checker: Option<Rc<dyn TypeChecker>>,
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("language", &self.language)
            .field("ui_language", &self.ui_language)
            .field("update_index", &self.update_index)
            .field("max_blocks", &self.max_blocks)
            .field("dry_run", &self.dry_run)
            .finish_non_exhaustive()
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            now: None,
            language: "pl".into(),
            ui_language: "en".into(),
            update_index: false,
            max_blocks: 20000,
            dry_run: false,
            module_allowed: None,
            type_checker: None,
        }
    }
}

/// A page a dry run would have written: its text before (`existed` false: a new page) and after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DryWrite {
    pub path: String,
    pub before: String,
    pub after: String,
    pub existed: bool,
}

/// `brulion.timer` without its message.
pub type TimerFn = Box<dyn FnMut(&str, i64, &str)>;
/// `brulion.timer` with its message, `brulion.stopTimer` (a spec with 0 seconds).
pub type ExtensionTimerFn = Box<dyn FnMut(&str, &TimerSpec)>;
/// `brulion.notify`: `Ok` when shown, else why not.
pub type NotifyFn = Box<dyn FnMut(&str, &NotifySpec) -> Result<(), String>>;
/// `brulion.log`, `print`, `brulion.status` and what follows a write (the extension, the text or
/// the path).
pub type TextFn = Box<dyn FnMut(&str, &str)>;
/// The extension whose settings or app items changed.
pub type ExtensionFn = Box<dyn FnMut(&str)>;
/// `brulion.app`'s operations: the extension, the operation and its arguments.
pub type AppFn = Box<dyn FnMut(&str, &str, &VariantMap) -> Result<Variant, String>>;
/// `brulion.aiModel`.
pub type AiModelFn = Box<dyn FnMut() -> VariantMap>;
/// Whether an extension may write a page that grows by so many bytes.
pub type MayWriteFn = Box<dyn FnMut(&str, usize) -> Result<(), String>>;
/// What somebody else made of a page: its path, the note as the index held it and as it is.
pub type OutsideChangeFn = Box<dyn FnMut(&str, Option<ReplacedNote>, Option<ReplacedNote>)>;

/// What a call of an extension knows of the pages it read, so that `write` puts no old text over a
/// new one. Whoever makes the calls clears it for each ([`NotebookHost::seen`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenPages {
    /// Pages somebody changed, or took away, since the call read them, though the index has them as
    /// they are now: refused until they are read again.
    pub read_again: HashSet<String>,
    /// What the call was told when it wanted to add to a day whose page is encrypted.
    pub encrypted_day: Option<String>,
    /// The page each name (folded) led to when it was read.
    names: HashMap<String, String>,
    /// The names (folded) that led to none when they were read, and how many of `before` there were
    /// then: what those say of the name is over, what comes after them is not.
    nowhere: HashMap<String, usize>,
    /// Where the names led before others changed them during the call: a title or an alias may lead
    /// to another page by now, or to none, however the script came by the text it has.
    before: Vec<NamesBefore>,
}

/// The names of the pages as they were ([`VaultIndex::names_now`]).
#[derive(Debug, Clone)]
struct NamesBefore(Arc<NameTable>);

impl PartialEq for NamesBefore {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for NamesBefore {}

impl NamesBefore {
    /// The note `page` led to, as [`NotebookHost::path_of`] finds it: its own path first.
    fn led(&self, page: &str) -> Option<String> {
        let name = page.trim();
        for path in [page, name] {
            let note = self.0.note_path(paths::strip_markdown_extension(path));
            if paths::is_markdown(path) && note.is_some_and(|note| *note == *path) {
                return Some(path.to_owned());
            }
        }
        let led = self.0.resolve(name, "", TargetForm::Raw)?;
        paths::is_markdown(&led).then(|| led.to_string())
    }
}

impl SeenPages {
    /// Others changed notes since `before` was taken; `now`: the names after that.
    pub fn others_changed_names(&mut self, before: Arc<NameTable>, now: &Arc<NameTable>) {
        if !Arc::ptr_eq(&before, now) {
            self.before.push(NamesBefore(before));
        }
    }

    /// The page `page` led to when the extension knew it last, unless that is `path`, where it leads
    /// now ("": nowhere). What the extension wants to write there was meant for the other one.
    fn led_elsewhere(&self, page: &str, path: &str) -> Option<String> {
        if let Some(read) = self.names.get(&Self::key(page, path)) {
            return (read != path).then(|| read.clone());
        }
        let nowhere = self.nowhere.get(&fold_key(page.trim()));
        self.before
            .iter()
            .skip(nowhere.copied().unwrap_or_default())
            .filter_map(|names| names.led(page))
            .find(|led| led != path)
    }

    /// What `names` files `page` under, which leads to `path`: a path written out is itself (two
    /// files may differ in letter case alone, or by a space before the folder's name).
    fn key(page: &str, path: &str) -> String {
        if page == path {
            page.to_owned()
        } else {
            fold_key(page.trim())
        }
    }
}

/// The notebook as an extension's host.
pub struct NotebookHost {
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    options: Options,
    dry_writes: Vec<DryWrite>,
    /// A dry run's new pages by the name `brulion.write` was given (folded).
    dry_pages: HashMap<String, String>,
    /// A dry run's settings by extension.
    dry_settings: HashMap<String, VariantMap>,
    /// A dry run's changes of the app.
    dry_app: Vec<Variant>,
    /// Writes made (`revision`: the index may follow them later).
    writes: i64,
    pub on_timer: Option<TimerFn>,
    /// Unset: `on_timer`.
    pub on_extension_timer: Option<ExtensionTimerFn>,
    /// Unset: "not available here".
    pub on_notify: Option<NotifyFn>,
    pub on_log: Option<TextFn>,
    pub on_status: Option<TextFn>,
    /// What the call that runs knows of the notebook's pages.
    pub seen: Rc<RefCell<SeenPages>>,
    /// Asked before every write (never in a dry run); its error is the script's, and nothing is
    /// written.
    pub on_may_write: Option<MayWriteFn>,
    /// Called before [`Self::on_written`] when the write made the page (told where
    /// [`Self::on_may_write`] is asked).
    pub on_made: Option<TextFn>,
    /// Called after every write the host made (the path written).
    pub on_written: Option<TextFn>,
    /// Called before [`Self::on_written`] when the page held another text than the index right
    /// before the write: a change of somebody else that the index had yet to follow. Only while
    /// the index follows the writes ([`Options::update_index`]) and keeps what it replaces
    /// ([`VaultIndex::record_replaced`]).
    pub on_outside_change: Option<OutsideChangeFn>,
    /// Called after `brulion.setSetting` stored (or removed) a value (never in a dry run).
    pub on_setting_changed: Option<ExtensionFn>,
    /// `brulion.app`'s operations: the app answers them. Unset: a dry run answers the ones that
    /// read with a state of no app and notes the ones that change it ([`NotebookHost::dry_app`]);
    /// a host that is no dry run says the app is not there.
    pub on_app: Option<AppFn>,
    /// The theme or the UI items of an extension changed.
    pub on_app_changed: Option<ExtensionFn>,
    /// `brulion.aiModel`; unset: `{}`.
    pub on_ai_model: Option<AiModelFn>,
}

impl std::fmt::Debug for NotebookHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotebookHost")
            .field("options", &self.options)
            .field("dry_writes", &self.dry_writes)
            .field("writes", &self.writes)
            .finish_non_exhaustive()
    }
}

// ---- blocks as maps --------------------------------------------------------------------------------

fn property_text(value: &Variant) -> String {
    match value {
        Variant::StringList(_) | Variant::List(_) => value.to_string_list().join(", "),
        other => other.to_qstring(),
    }
}

fn properties_map(properties: &brulion_markdown::types::Properties) -> Variant {
    Variant::Map(
        properties
            .iter()
            .map(|(k, v)| (k.clone(), vtext(property_text(v))))
            .collect(),
    )
}

fn raw_line(content: &str, line: usize) -> String {
    split_lines(content)
        .get(line)
        .map(|l| l.text.to_string())
        .unwrap_or_default()
}

fn day_text(date: Date) -> String {
    brulion_dates::iso_date(date)
}

/// The block at `index` of `note` as a block map (see `host.rs`); `depth` 64 leaves out its
/// subtree.
fn block_map(
    path: &str,
    note: &ParsedNote,
    lines: &[brulion_text::Line<'_>],
    index: usize,
    depth: usize,
) -> VariantMap {
    let block = &note.blocks[index];
    let line = lines.get(block.line).map(|l| l.text).unwrap_or("");
    let mut map = VariantMap::new();
    map.insert("ref".into(), vtext(format_line_ref(path, block.line, line)));
    map.insert("page".into(), vtext(&note.title));
    map.insert("path".into(), vtext(path));
    map.insert("line".into(), Variant::Int(block.line as i64 + 1));
    map.insert("text".into(), vtext(block_line_text(line)));
    map.insert("tags".into(), Variant::StringList(block.tags.clone()));
    map.insert("props".into(), properties_map(&block.properties));
    // What the block says: its text without task fields (dates, priority, ids), tags and with
    // links as their labels.
    let plain_source: &str = match &block.task {
        Some(task) => &task.text,
        None => &block.text,
    };
    map.insert("plain".into(), vtext(plain_words(plain_source)));
    if let Some(date) = note.journal_date {
        map.insert("date".into(), vtext(day_text(date)));
    }
    if let Some(task) = &block.task {
        let status = task_character(line).unwrap_or_else(|| status_char(task.status).to_string());
        map.insert("task".into(), vtext(status));
    }
    let mut children = Vec::new();
    if depth < 64 {
        for &child in &block.children {
            children.push(Variant::Map(block_map(path, note, lines, child, depth + 1)));
        }
    }
    map.insert("children".into(), Variant::List(children));
    map
}

fn same_minute_text(date: Date, hour: i8, minute: i8) -> String {
    format!("{} {hour:02}:{minute:02}", day_text(date))
}

impl NotebookHost {
    pub fn new(
        vault: Rc<RefCell<Vault>>,
        index: Rc<RefCell<VaultIndex>>,
        options: Options,
    ) -> Self {
        NotebookHost {
            vault,
            index,
            options,
            dry_writes: Vec::new(),
            dry_pages: HashMap::new(),
            dry_settings: HashMap::new(),
            dry_app: Vec::new(),
            writes: 0,
            on_timer: None,
            on_extension_timer: None,
            on_notify: None,
            on_log: None,
            on_status: None,
            on_made: None,
            on_written: None,
            on_outside_change: None,
            on_may_write: None,
            seen: Rc::default(),
            on_setting_changed: None,
            on_app: None,
            on_app_changed: None,
            on_ai_model: None,
        }
    }

    pub fn set_languages(&mut self, language: &str, ui_language: &str) {
        self.options.language = language.to_string();
        self.options.ui_language = ui_language.to_string();
    }

    /// The pages a dry run would have written, in the order first written.
    pub fn dry_writes(&self) -> &[DryWrite] {
        &self.dry_writes
    }

    /// What a dry run's calls asked of the app that would change it, in order: `{extension,
    /// operation, …args}` (`brulion.app.navigate`, `brulion.app.set` …).
    pub fn dry_app(&self) -> &[Variant] {
        &self.dry_app
    }

    fn clock(&self) -> DateTime {
        match &self.options.now {
            Some(now) => now(),
            None => jiff::tz::TimeZone::system().to_datetime(jiff::Timestamp::now()),
        }
    }

    fn dialect(&self) -> DialectConfig {
        dialect_config(self.vault.borrow().config())
    }

    /// The note a page name (`[[link]]` target) or the path of a note names, or "".
    pub fn path_of(&self, page: &str) -> String {
        let name = page.trim();
        if name.is_empty() {
            return String::new();
        }
        {
            let index = self.index.borrow();
            // A note's own path, first: a `#` in a folder's name is no heading of a link there.
            // As given before it is trimmed: a folder's name may begin with a space.
            for path in [page, name] {
                if paths::is_markdown(path) && index.note(path).is_some() {
                    return path.to_string();
                }
            }
            if let Some(path) = index.resolve_link(name, "")
                && paths::is_markdown(&path)
                && index.note(&path).is_some()
            {
                return path.to_string();
            }
        }
        self.dry_pages
            .get(&fold_key(name))
            .cloned()
            .unwrap_or_default()
    }

    /// The block at `line` (0-based) of `path` as a block map, or an empty map.
    pub fn block_at(&self, path: &str, line: usize) -> VariantMap {
        let index = self.index.borrow();
        let Some(note) = index.note(path) else {
            return VariantMap::new();
        };
        let Some(found) = note.blocks.iter().rposition(|b| b.line == line) else {
            return VariantMap::new();
        };
        let content = index.content(path).unwrap_or_else(|| "".into());
        block_map(path, note, &split_lines(&content), found, 0)
    }

    fn dry_write_index(&self, path: &str) -> Option<usize> {
        self.dry_writes.iter().position(|w| w.path == path)
    }

    /// The text of `path` as the writes see it (a dry run's own text first); `None`: unreadable.
    fn current_text(&self, path: &str) -> Option<String> {
        if let Some(at) = self.dry_write_index(path) {
            return Some(self.dry_writes[at].after.clone());
        }
        self.vault.borrow_mut().read_text(path)
    }

    fn write_file(&mut self, extension: &str, path: &str, content: &str) -> Result<(), HostError> {
        if is_encrypted_note_path(path) {
            return Err(format!(
                "the page is encrypted ({path}): nothing was written"
            ));
        }
        self.writes += 1;
        if self.options.dry_run {
            if let Some(at) = self.dry_write_index(path) {
                self.dry_writes[at].after = content.to_string();
            } else {
                let (before, existed) = {
                    let mut vault = self.vault.borrow_mut();
                    let before = vault.read_text(path);
                    let existed = before.is_some() && vault.exists(path);
                    (before.unwrap_or_default(), existed)
                };
                self.dry_writes.push(DryWrite {
                    path: path.to_string(),
                    before,
                    after: content.to_string(),
                    existed,
                });
            }
            if let Some(f) = self.on_written.as_mut() {
                f(extension, path);
            }
            return Ok(());
        }
        let before;
        {
            let mut vault = self.vault.borrow_mut();
            before = if self.on_may_write.is_some() || self.tells_outside_changes() {
                vault.read_text(path)
            } else {
                None
            };
            if let Some(may) = self.on_may_write.as_mut() {
                let held = before.as_deref().map_or(0, str::len);
                may(extension, content.len().saturating_sub(held))?;
            }
            if !vault.write_text(path, content, ChangeSource::User) {
                return Err(vault.error_string().to_string());
            }
        }
        self.wrote(extension, path, before.as_deref(), content);
        Ok(())
    }

    /// The page at `path` was written: it held `before` (`None`: there was no file), and holds
    /// `content` now.
    fn wrote(&mut self, extension: &str, path: &str, before: Option<&str>, content: &str) {
        if self.options.update_index {
            // (A line added to what somebody else wrote: what the extension read before is old, and
            // the index, which is new from here on, would not tell.)
            if self.index.borrow().content(path).as_deref() != before {
                self.seen.borrow_mut().read_again.insert(path.to_owned());
            }
            self.follow_outside_change(path, before);
            self.index.borrow_mut().update(path, content);
        }
        if before.is_none()
            && self.on_may_write.is_some()
            && let Some(f) = self.on_made.as_mut()
        {
            f(extension, path);
        }
        if let Some(f) = self.on_written.as_mut() {
            f(extension, path);
        }
    }

    /// Refuses a write to `path` when `page` meant another page as far as the extension knows
    /// ([`SeenPages::led_elsewhere`]).
    fn leads_where_it_did(&self, page: &str, path: &str) -> Result<(), HostError> {
        match self.seen.borrow().led_elsewhere(page, path) {
            Some(led) if !self.options.dry_run => {
                Err(format!("stale: the page is not where it was read ({led})"))
            }
            _ => Ok(()),
        }
    }

    /// Whether `extension` may write a page that grows by `grown` bytes ([`Self::on_may_write`]).
    fn may_write(&mut self, extension: &str, grown: usize) -> Result<(), HostError> {
        match self.on_may_write.as_mut() {
            Some(may) if !self.options.dry_run => may(extension, grown),
            _ => Ok(()),
        }
    }

    /// Replaces the whole text of the page at `path`, which the extension knows as the index holds
    /// it: when somebody else wrote it since, nothing is written, and it can be read again.
    fn replace_page(
        &mut self,
        extension: &str,
        path: &str,
        content: &str,
    ) -> Result<(), HostError> {
        let stale = || format!("stale: the page changed since it was read ({path})");
        if self.seen.borrow().read_again.contains(path) {
            return Err(stale());
        }
        let held = if self.options.update_index && !self.options.dry_run {
            self.index.borrow().content(path)
        } else {
            None
        };
        let Some(held) = held else {
            return self.write_file(extension, path, content);
        };
        self.may_write(extension, content.len().saturating_sub(held.len()))?;
        if self.write_if_unchanged(extension, path, &held, content)? {
            return Ok(());
        }
        let there = self.vault.borrow_mut().read_text(path);
        if self.tells_outside_changes() {
            self.follow_outside_change(path, there.as_deref());
        } else {
            let mut index = self.index.borrow_mut();
            let names = index.names_now();
            match there {
                Some(text) => index.update(path, &text),
                None => index.remove(path),
            }
            let mut seen = self.seen.borrow_mut();
            seen.others_changed_names(names, &index.names_now());
        }
        // (Trying again with the old text is no better.)
        self.seen.borrow_mut().read_again.insert(path.to_owned());
        Err(stale())
    }

    fn tells_outside_changes(&self) -> bool {
        self.options.update_index
            && self.on_outside_change.is_some()
            && self.index.borrow().records_replaced()
    }

    /// What somebody else wrote into the page since the index read it is a step of its own, not a
    /// part of the extension's write over it.
    fn follow_outside_change(&mut self, path: &str, before: Option<&str>) {
        if !self.tells_outside_changes() {
            return;
        }
        let (held, there) = {
            let mut index = self.index.borrow_mut();
            let held = as_indexed(&index, path);
            if held.as_ref().map(|note| &*note.content) == before {
                return;
            }
            let names = index.names_now();
            match before {
                Some(text) => index.update(path, text),
                None => index.remove(path),
            }
            let mut seen = self.seen.borrow_mut();
            seen.others_changed_names(names, &index.names_now());
            (held, as_indexed(&index, path))
        };
        if let Some(f) = self.on_outside_change.as_mut() {
            f(path, held, there);
        }
    }

    /// Writes `edited`, made of the text `content` of the page at `path`. `false`, and nothing
    /// written: the page holds another text by now — the user went on typing, a sync brought one —,
    /// and an edit of the old one would take that back.
    fn write_if_unchanged(
        &mut self,
        extension: &str,
        path: &str,
        content: &str,
        edited: &str,
    ) -> Result<bool, HostError> {
        if self.options.dry_run {
            return self.write_file(extension, path, edited).map(|()| true);
        }
        {
            let mut vault = self.vault.borrow_mut();
            // (Read as text its letters are gone, and this would write that down.)
            let bytes = vault.read_binary(path);
            if bytes.is_some_and(|bytes| std::str::from_utf8(&bytes).is_err()) {
                return Err(format!("the file is not valid UTF-8 text ({path})"));
            }
            match vault.replace_text_if_unchanged(path, edited, content, ChangeSource::User) {
                WriteOutcome::Written => {}
                WriteOutcome::Changed => return Ok(false),
                WriteOutcome::Failed => return Err(vault.error_string().to_string()),
            }
        }
        self.writes += 1;
        self.wrote(extension, path, Some(content), edited);
        Ok(true)
    }

    /// [`Self::write_if_unchanged`] of an edit of one place: when the page changed meanwhile the
    /// place may be another, and the extension has to look again.
    fn write_edited(
        &mut self,
        extension: &str,
        path: &str,
        content: &str,
        edited: &str,
    ) -> Result<(), HostError> {
        self.may_write(extension, edited.len().saturating_sub(content.len()))?;
        if self.write_if_unchanged(extension, path, content, edited)? {
            Ok(())
        } else {
            Err(format!("stale: the page changed meanwhile ({path})"))
        }
    }

    /// Adds `markdown` at the end of the page at `path`, whatever is written to it meanwhile.
    /// `asked`: [`Self::on_may_write`] allowed it already.
    fn append(
        &mut self,
        extension: &str,
        path: &str,
        markdown: &str,
        asked: bool,
    ) -> Result<(), HostError> {
        if !asked {
            self.may_write(extension, markdown.len())?;
        }
        for _ in 0..MAX_APPEND_TRIES {
            let content = match self.current_text(path) {
                Some(c) => c,
                None => return Err(self.vault.borrow().error_string().to_string()),
            };
            let edited = append_block(&content, markdown);
            if self.write_if_unchanged(extension, path, &content, &edited)? {
                return Ok(());
            }
        }
        Err(format!("the page is being written all the time ({path})"))
    }

    /// The note and line a block reference names as the file is now (a dry run's text first):
    /// the path, the text and the 0-based line, or the error ("not a block reference: …",
    /// "stale: …").
    fn resolve_ref(&self, reference: &str) -> Result<(String, String, usize), HostError> {
        // A block's ref as blocks(), search() and query() give it: a note's path, a line and the
        // hash of that line's text. A script can write any text as a ref, so nothing else is
        // taken: a ref without the hash would overwrite a line nobody read, and a path that is no
        // note of the notebook would reach the other files of its folder (.git/config,
        // .brulion/config.json, the attachments) — an extension allowed to change notes changes
        // notes.
        let not_a_block = || format!("not a block reference: {reference}");
        let item = parse_item_ref(reference).ok_or_else(not_a_block)?;
        if !item.has_line() || item.line_hash.is_empty() {
            return Err(not_a_block());
        }
        let path = paths::normalize(&item.page);
        if !paths::is_markdown(&path) || paths::is_ignored(&path) {
            return Err(not_a_block());
        }
        let gone = || format!("stale: the page is gone ({reference})");
        if self.index.borrow().note(&path).is_none() && self.dry_write_index(&path).is_none() {
            return Err(gone());
        }
        let content = self.current_text(&path).ok_or_else(gone)?;
        let config = self.dialect();
        let resolved = {
            let index = self.index.borrow();
            resolve(&content, &item, &config, index.time_zone())
        };
        match (resolved.status, resolved.line) {
            (ResolvedStatus::Ok | ResolvedStatus::Moved, Some(line)) => Ok((path, content, line)),
            _ => Err(format!(
                "stale: the block changed since it was read ({reference})"
            )),
        }
    }

    /// The block whose first line is `line` in `content` parsed as the note at `path`.
    fn block_of_line(&self, path: &str, content: &str, line: usize) -> Option<Block> {
        let config = self.dialect();
        let zone = self.index.borrow().time_zone().clone();
        let note = parse_note(path, content, &config, &zone);
        note.blocks
            .into_iter()
            .find(|b| b.line == line && b.kind != BlockKind::Frontmatter)
    }

    fn stale_block(reference: &str) -> HostError {
        format!("stale: the block changed since it was read ({reference})")
    }
}

impl Host for NotebookHost {
    fn pages(&mut self, tag: &str) -> Vec<String> {
        let wanted = nfc(tag).to_lowercase();
        let mut out: Vec<String> = Vec::new();
        self.index.borrow().for_each_note(|_, note| {
            // (note.tags has every tag of the page, its blocks' too: the cheap test first.)
            if wanted.is_empty()
                || (note.tags.contains(&wanted) && page_tags(note).contains(&wanted))
            {
                out.push(note.title.clone());
            }
        });
        out.sort_by(|a, b| compare_names(a, b));
        out.dedup();
        out
    }

    fn read(&mut self, page: &str) -> Option<String> {
        let path = self.path_of(page);
        if path.is_empty() {
            // (From here on the extension knows that it is gone.)
            let mut seen = self.seen.borrow_mut();
            let (name, known) = (fold_key(page.trim()), seen.before.len());
            seen.names.remove(&name);
            seen.nowhere.insert(name, known);
            return None;
        }
        if let Some(at) = self.dry_write_index(&path) {
            return Some(self.dry_writes[at].after.clone());
        }
        {
            let mut seen = self.seen.borrow_mut();
            seen.read_again.remove(&path);
            let key = SeenPages::key(page, &path);
            seen.names.insert(key, path.clone());
        }
        Some(
            self.index
                .borrow()
                .content(&path)
                .map(|c| c.to_string())
                .unwrap_or_default(),
        )
    }

    fn page(&mut self, page: &str) -> VariantMap {
        let path = self.path_of(page);
        if path.is_empty() {
            return VariantMap::new();
        }
        let index = self.index.borrow();
        let Some(note) = index.note(&path) else {
            return VariantMap::new();
        };
        let mut map = VariantMap::new();
        map.insert("name".into(), vtext(&note.title));
        map.insert("path".into(), vtext(&path));
        map.insert("tags".into(), Variant::StringList(page_tags(note)));
        map.insert("props".into(), properties_map(&note.properties));
        if let Some(date) = note.journal_date {
            map.insert("date".into(), vtext(day_text(date)));
        }
        map
    }

    fn blocks(&mut self, query: &BlockQuery) -> Vec<Variant> {
        let mut out: Vec<Variant> = Vec::new();
        let tag = nfc(&query.tag).to_lowercase();
        let mut props: Vec<String> = Vec::new();
        for key in &query.props {
            let k = key.trim().to_lowercase();
            if !k.is_empty() && !props.contains(&k) {
                props.push(k);
            }
        }
        // A block that carries the tag itself and has one of the properties (each when asked for).
        let matches = |block: &Block| -> bool {
            if !tag.is_empty() && !block.tags.contains(&tag) {
                return false;
            }
            if props.is_empty() {
                return true;
            }
            if block.kind == BlockKind::Frontmatter || block.properties.is_empty() {
                return false;
            }
            props.iter().any(|k| block.properties.contains_key(k))
        };
        let filtered = !tag.is_empty() || !props.is_empty();
        let max = self.options.max_blocks;
        if !query.page.is_empty() {
            let path = self.path_of(&query.page);
            if path.is_empty() {
                return out;
            }
            let index = self.index.borrow();
            let Some(note) = index.note(&path) else {
                return out;
            };
            let content = index.content(&path).unwrap_or_else(|| "".into());
            let lines = split_lines(&content);
            for (i, block) in note.blocks.iter().enumerate() {
                if out.len() >= max {
                    break;
                }
                let take = if filtered {
                    matches(block)
                } else {
                    block.parent.is_none()
                };
                if take {
                    out.push(Variant::Map(block_map(&path, note, &lines, i, 0)));
                }
            }
            return out;
        }
        let from = parse_day(&query.from);
        let to = parse_day(&query.to);
        struct Hit {
            date: Option<Date>,
            path: std::sync::Arc<str>,
            block: usize,
        }
        let index = self.index.borrow();
        let mut hits: Vec<Hit> = Vec::new();
        index.for_each_note(|path, note| {
            if !tag.is_empty() && !note.tags.contains(&tag) {
                return;
            }
            let journal = note.journal_date.is_some();
            if (query.journal_only || from.is_some() || to.is_some()) && !journal {
                return;
            }
            if let Some(day) = note.journal_date
                && (from.is_some_and(|f| day < f) || to.is_some_and(|t| day > t))
            {
                return;
            }
            let shared: std::sync::Arc<str> = path.into();
            for (i, block) in note.blocks.iter().enumerate() {
                if matches(block) {
                    hits.push(Hit {
                        date: note.journal_date,
                        path: shared.clone(),
                        block: i,
                    });
                }
            }
        });
        hits.sort_by(|a, b| {
            a.date
                .cmp(&b.date)
                .then_with(|| utf16_cmp(&a.path, &b.path))
                .then_with(|| a.block.cmp(&b.block))
        });
        // The lines of a note are split once for all its hits (they are sorted by note).
        let mut at = 0;
        while at < hits.len() && out.len() < max {
            let path = hits[at].path.clone();
            let Some(note) = index.note(&path) else {
                while at < hits.len() && hits[at].path == path {
                    at += 1;
                }
                continue;
            };
            let content = index.content(&path).unwrap_or_else(|| "".into());
            let lines = split_lines(&content);
            while at < hits.len() && hits[at].path == path && out.len() < max {
                out.push(Variant::Map(block_map(
                    &path,
                    note,
                    &lines,
                    hits[at].block,
                    0,
                )));
                at += 1;
            }
        }
        out
    }

    fn find_pages(&mut self, query: &PageQuery) -> Vec<String> {
        let wanted = nfc(&query.tag).to_lowercase();
        let props: Vec<String> = query
            .props
            .iter()
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect();
        let mut out: Vec<String> = Vec::new();
        self.index.borrow().for_each_note(|path, note| {
            if !wanted.is_empty()
                && !(note.tags.contains(&wanted) && page_tags(note).contains(&wanted))
            {
                return;
            }
            if !props.is_empty() && !props.iter().any(|k| note.properties.contains_key(k)) {
                return;
            }
            // (A path is one page: two pages of one name in different folders are two paths.)
            out.push(if query.paths {
                path.to_string()
            } else {
                note.title.clone()
            });
        });
        out.sort_by(|a, b| compare_names(a, b));
        out.dedup();
        out
    }

    fn attachments(&mut self) -> Vec<String> {
        let mut out: Vec<String> = self
            .index
            .borrow()
            .attachments()
            .iter()
            .filter(|p| !paths::is_ignored(p))
            .map(|p| p.to_string())
            .collect();
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    fn links(&mut self) -> Vec<NoteLink> {
        let index = self.index.borrow();
        let paths = index.paths();
        let mut out = Vec::new();
        for source in paths.iter() {
            if !paths::is_markdown(source) || paths::is_ignored(source) {
                continue;
            }
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for resolved in index.outgoing_links(source) {
                let Some(target) = resolved.target else {
                    continue;
                };
                if !paths::is_markdown(&target)
                    || paths::is_ignored(&target)
                    || index.note(&target).is_none()
                {
                    continue;
                }
                match resolved.link.kind {
                    LinkKind::Wiki | LinkKind::Embed | LinkKind::Markdown => {
                        // Same-page heading/block anchors (`[[#Heading]]`, `[[#^id]]`, `[x](#h)`)
                        // resolve to `source` with an empty target and are not note-to-note links.
                        if resolved.link.target.trim().is_empty() {
                            continue;
                        }
                    }
                    LinkKind::BlockRef | LinkKind::BlockEmbed => {
                        // Cross-note `((id))` references link to the note owning that block;
                        // same-note `((id))` stays intra-note.
                        if *target == **source {
                            continue;
                        }
                    }
                    LinkKind::Url => continue,
                }
                *counts.entry(target.to_string()).or_insert(0) += 1;
            }
            for (target, count) in counts {
                out.push(NoteLink {
                    source: source.to_string(),
                    target,
                    count,
                });
            }
        }
        out.sort_by(|a, b| {
            utf16_cmp(&a.source, &b.source).then_with(|| utf16_cmp(&a.target, &b.target))
        });
        out
    }

    fn revision(&mut self) -> i64 {
        self.index.borrow().version() + (self.writes << 32)
    }

    fn search(&mut self, query: &str, limit: usize) -> Vec<Variant> {
        let index = self.index.borrow();
        let hits = index.search(query, limit.clamp(1, 200));
        let mut out = Vec::new();
        for hit in hits {
            let Some(note) = index.note(&hit.path) else {
                continue;
            };
            let mut item = VariantMap::new();
            item.insert("page".into(), vtext(&note.title));
            item.insert("excerpt".into(), vtext(&hit.excerpt));
            if let Some(date) = note.journal_date {
                item.insert("date".into(), vtext(day_text(date)));
            }
            if let Some(line) = hit.line {
                item.insert("line".into(), Variant::Int(line as i64 + 1));
                // The block holding that line: the last one starting at it or above.
                let mut holding: Option<usize> = None;
                for (i, block) in note.blocks.iter().enumerate() {
                    if block.line <= line
                        && holding.is_none_or(|h| block.line >= note.blocks[h].line)
                    {
                        holding = Some(i);
                    }
                }
                if let Some(holding) = holding {
                    let content = index.content(&hit.path).unwrap_or_else(|| "".into());
                    let block = block_map(&hit.path, note, &split_lines(&content), holding, 64);
                    for key in ["ref", "text", "task"] {
                        if let Some(value) = block.get(key) {
                            item.insert(key.into(), value.clone());
                        }
                    }
                }
            }
            out.push(Variant::Map(item));
        }
        out
    }

    fn query(&mut self, source: &str, limit: usize) -> Result<VariantMap, HostError> {
        self.query_page(source, limit, 0)
    }

    fn query_page(
        &mut self,
        source: &str,
        limit: usize,
        offset: usize,
    ) -> Result<VariantMap, HostError> {
        let mut query = parse_query(source).map_err(|message| message.english())?;
        let limit = limit.clamp(1, 1000);
        // A smaller `limit:` of the query itself ends the items there, the pages after it too.
        let last = match query.limit {
            Some(own) => own.min(offset + limit),
            None => offset + limit,
        };
        query.limit = Some(last);
        let clock = self.clock();
        let options = QueryOptions {
            now: Some(clock.time()),
            default_limit: last,
            ..QueryOptions::default()
        };
        let index = self.index.borrow();
        let result = run_query(
            &query,
            &index,
            clock.date(),
            index.config().week_starts_on,
            &options,
        );
        let mut items: Vec<Variant> = Vec::new();
        let mut lines_of = String::new();
        let mut content: std::sync::Arc<str> = "".into();
        for item in result.items.iter().skip(offset) {
            let Some(note) = index.note(&item.path) else {
                continue;
            };
            let Some(block_index) = item.block.filter(|&b| b < note.blocks.len()) else {
                let mut page = VariantMap::new();
                page.insert("page".into(), vtext(&note.title));
                if let Some(date) = note.journal_date {
                    page.insert("date".into(), vtext(day_text(date)));
                }
                items.push(Variant::Map(page));
                continue;
            };
            if lines_of != *item.path {
                lines_of = item.path.to_string();
                content = index.content(&item.path).unwrap_or_else(|| "".into());
            }
            let lines = split_lines(&content);
            // (Depth 64: the block without its subtree.)
            let mut block = block_map(&item.path, note, &lines, block_index, 64);
            // As docs/EXTENSIONS.md "Blocks" says: children, path and line are brulion.blocks' and
            // ctx.block's.
            block.remove("children");
            block.remove("path");
            block.remove("line");
            if let Some(task) = &item.task {
                if let Some(due) = &task.due {
                    block.insert("due".into(), vtext(due.to_string()));
                }
                if let Some(scheduled) = &task.scheduled {
                    block.insert("scheduled".into(), vtext(scheduled.to_string()));
                }
                if let Some(start) = &task.start {
                    block.insert("start".into(), vtext(start.to_string()));
                }
            }
            if let Some(reminder) = &item.reminder {
                block.insert("reminder".into(), vtext(reminder.at.to_string()));
            }
            items.push(Variant::Map(block));
        }
        let mut out = VariantMap::new();
        out.insert("total".into(), Variant::Int(result.total as i64));
        out.insert("items".into(), Variant::List(items));
        Ok(out)
    }

    /// Through `sandbox::check_extension_page`: the page `page` is (or would be, a new one where
    /// new pages go) loaded from `content` in an engine of its own — 1 s for its top-level code,
    /// 32 MB.
    fn check_extension(&mut self, page: &str, content: &str) -> VariantMap {
        let mut path = self.path_of(page);
        if path.is_empty() {
            path = planned_page(&mut self.vault.borrow_mut(), page, None).path;
        }
        if path.is_empty() {
            let mut out = VariantMap::new();
            out.insert("ok".into(), Variant::Bool(false));
            out.insert("error".into(), vtext("no page name"));
            return out;
        }
        let mut options = self.options.clone();
        options.update_index = false;
        let when = self.clock();
        options.now = Some(Rc::new(move || when));
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::sandbox::check_extension_page(
                self.vault.clone(),
                self.index.clone(),
                &path,
                content,
                &options,
                Limits {
                    timeout_ms: 1000,
                    memory_bytes: 32 << 20,
                },
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (&path, content, options);
            let mut out = VariantMap::new();
            out.insert("ok".into(), Variant::Bool(false));
            out.insert(
                "error".into(),
                vtext("Luau checkExtension is not available in browser WebAssembly"),
            );
            out
        }
    }

    fn write(&mut self, extension: &str, page: &str, content: &str) -> Result<(), HostError> {
        let cannot = || format!("cannot create the page \"{page}\"");
        let encrypted_err =
            |enc: &str| format!("the page \"{page}\" is encrypted ({enc}): nothing was written");
        let mut path = self.path_of(page);
        self.leads_where_it_did(page, &path)?;
        if path.is_empty() {
            if is_encrypted_note_path(page.trim()) {
                return Err(encrypted_err(page.trim()));
            }
            if let Some(enc) = resolve_encrypted_page_link(&mut self.vault.borrow_mut(), page, "") {
                return Err(encrypted_err(&enc));
            }
            let planned = planned_page(&mut self.vault.borrow_mut(), page, None);
            if planned.path.is_empty() {
                return Err(cannot());
            }
            if planned.existing && is_encrypted_note_path(&planned.path) {
                return Err(encrypted_err(&planned.path));
            }
            if self.options.dry_run {
                if !planned.existing {
                    self.writes += 1;
                    let after = new_page_text(&self.vault.borrow(), &planned.path, None, content);
                    self.dry_writes.push(DryWrite {
                        path: planned.path.clone(),
                        before: String::new(),
                        after,
                        existed: false,
                    });
                    self.dry_pages
                        .insert(fold_key(page.trim()), planned.path.clone());
                    if let Some(f) = self.on_written.as_mut() {
                        f(extension, &planned.path);
                    }
                    return Ok(());
                }
                path = planned.path;
            } else if planned.existing {
                path = planned.path;
            } else {
                self.may_write(extension, content.len())?;
                let created = create_planned_page(
                    &mut self.vault.borrow_mut(),
                    planned,
                    None,
                    content,
                    ChangeSource::User,
                );
                if created.path.is_empty() {
                    return Err(cannot());
                }
                if created.existing && is_encrypted_note_path(&created.path) {
                    return Err(encrypted_err(&created.path));
                }
                if !created.existing {
                    self.writes += 1;
                    if self.options.update_index {
                        let text = self
                            .vault
                            .borrow_mut()
                            .read_text(&created.path)
                            .unwrap_or_default();
                        self.index.borrow_mut().update(&created.path, &text);
                    }
                    if let Some(f) = self.on_made.as_mut() {
                        f(extension, &created.path);
                    }
                    if let Some(f) = self.on_written.as_mut() {
                        f(extension, &created.path);
                    }
                    return Ok(());
                }
                path = created.path;
            }
        }
        if is_encrypted_note_path(&path) {
            return Err(encrypted_err(&path));
        }
        self.replace_page(extension, &path, content)
    }

    fn append_to_journal(
        &mut self,
        extension: &str,
        date: &str,
        markdown: &str,
    ) -> Result<(), HostError> {
        let cannot = || format!("cannot open the daily note of {date}");
        // No host has the key to a note the user opened in the app.
        let seen = Rc::clone(&self.seen);
        let encrypted = |e: EncryptedDay| {
            let refusal = format!(
                "the daily note of {date} is encrypted ({}): nothing was written",
                e.path
            );
            seen.borrow_mut().encrypted_day = Some(refusal.clone());
            refusal
        };
        let day = parse_day(date).ok_or_else(cannot)?;
        let locale = ui_locale_or(&self.options.language);
        let clock = self.clock();
        if self.options.dry_run {
            let path = day_note(&mut self.vault.borrow_mut(), day)
                .to_write()
                .map_err(encrypted)?;
            if path.is_empty() {
                return Err(cannot());
            }
            let mut content = self.current_text(&path);
            let existing =
                self.dry_write_index(&path).is_some() || self.vault.borrow_mut().exists(&path);
            if content.is_none() || !existing {
                content = Some(new_journal_text(
                    &mut self.vault.borrow_mut(),
                    day,
                    &Now::floating(clock),
                    locale,
                ));
            }
            let content = content.unwrap_or_default();
            return self.write_file(extension, &path, &append_block(&content, markdown));
        }
        // (Asked before the day's file is made, for what its template brings too: no empty day is
        // left behind by a line that may not be written.)
        let mut asked = false;
        if self.on_may_write.is_some() {
            let grown = {
                let mut vault = self.vault.borrow_mut();
                let path = day_note(&mut vault, day).to_write().map_err(encrypted)?;
                (!path.is_empty() && !vault.exists(&path)).then(|| {
                    let made = new_journal_text(&mut vault, day, &Now::floating(clock), locale);
                    made.len() + markdown.len()
                })
            };
            if let (Some(grown), Some(may)) = (grown, self.on_may_write.as_mut()) {
                may(extension, grown)?;
                asked = true;
            }
        }
        let journal = ensure_journal(
            &mut self.vault.borrow_mut(),
            day,
            &Now::floating(clock),
            locale,
            ChangeSource::User,
        )
        .map_err(encrypted)?;
        if journal.path.is_empty() {
            return Err(if journal.error.is_empty() {
                cannot()
            } else {
                journal.error
            });
        }
        if journal.created {
            let text = match self.current_text(&journal.path) {
                Some(text) => text,
                None => return Err(self.vault.borrow().error_string().to_string()),
            };
            self.writes += 1;
            self.wrote(extension, &journal.path, None, &text);
        }
        self.append(extension, &journal.path, markdown, asked)
    }

    fn replace_block(
        &mut self,
        extension: &str,
        reference: &str,
        text: &str,
        task: Option<&str>,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let edited = replace_block_text(&content, line, text, task, self.clock().date())
            .ok_or_else(|| format!("cannot replace the line of {reference}"))?;
        if edited != content {
            self.write_edited(extension, &path, &content, &edited)?;
        }
        Ok(format_line_ref(&path, line, &raw_line(&edited, line)))
    }

    fn append_to_page(
        &mut self,
        extension: &str,
        page: &str,
        markdown: &str,
    ) -> Result<(), HostError> {
        if markdown.trim().is_empty() {
            return Err("nothing to append".into());
        }
        let path = self.path_of(page);
        if path.is_empty() {
            return self.write(extension, page, &append_block("", markdown));
        }
        if is_encrypted_note_path(&path) {
            return Err(format!(
                "the page \"{page}\" is encrypted ({path}): nothing was written"
            ));
        }
        self.leads_where_it_did(page, &path)?;
        self.append(extension, &path, markdown, false)
    }

    fn insert_block(
        &mut self,
        extension: &str,
        reference: &str,
        markdown: &str,
        at: InsertAt,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let block = self
            .block_of_line(&path, &content, line)
            .ok_or_else(|| Self::stale_block(reference))?;
        // As a child: indented as the block's first child is, beyond the block's own indentation.
        let mut child_indent = String::new();
        let lines = split_lines(&content);
        if at == InsertAt::Child && block.end_line > block.own_end_line {
            let config = self.dialect();
            let zone = self.index.borrow().time_zone().clone();
            let note = parse_note(&path, &content, &config, &zone);
            for b in &note.blocks {
                if b.line > block.own_end_line
                    && b.line <= block.end_line
                    && b.parent.is_some_and(|p| note.blocks[p].line == line)
                    && b.line < lines.len()
                {
                    let own = lines[line].text;
                    let child = lines[b.line].text;
                    let a = own.len() - own.trim_start_matches([' ', '\t']).len();
                    let c = child.len() - child.trim_start_matches([' ', '\t']).len();
                    if c > a {
                        child_indent = child[a..c].to_string();
                    }
                    break;
                }
            }
        }
        let placement = match at {
            InsertAt::Before => Placement::Before,
            InsertAt::Child => Placement::Child,
            InsertAt::After => Placement::After,
        };
        let (edited, first) = insert_block_lines(
            &content,
            line,
            block.end_line,
            markdown,
            placement,
            &child_indent,
        )
        .ok_or_else(|| "nothing to insert".to_string())?;
        self.write_edited(extension, &path, &content, &edited)?;
        Ok(format_line_ref(&path, first, &raw_line(&edited, first)))
    }

    fn remove_block(&mut self, extension: &str, reference: &str) -> Result<(), HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let block = self
            .block_of_line(&path, &content, line)
            .ok_or_else(|| Self::stale_block(reference))?;
        let edited = remove_block_lines(&content, line, block.end_line)
            .ok_or_else(|| format!("cannot remove the block of {reference}"))?;
        self.write_edited(extension, &path, &content, &edited)
    }

    fn set_task(
        &mut self,
        extension: &str,
        reference: &str,
        status: &str,
    ) -> Result<String, HostError> {
        let (path, content, mut line) = self.resolve_ref(reference)?;
        let wanted = status_from_checkbox(status.chars().next().unwrap_or(' '));
        let current = task_character(&raw_line(&content, line));
        let mut edited = content.clone();
        let differs = match &current {
            None => true,
            Some(c) => status_from_checkbox(c.chars().next().unwrap_or(' ')) != wanted,
        };
        if differs {
            edited = set_task_status(&content, line, wanted, self.clock().date());
        }
        if edited != content {
            self.write_edited(extension, &path, &content, &edited)?;
        }
        // Completing a recurring task puts its next occurrence above it: the task set is lower now.
        let added = split_lines(&edited).len() as i64 - split_lines(&content).len() as i64;
        if added > 0 {
            for i in line..=line + added as usize {
                let c = task_character(&raw_line(&edited, i));
                if c.is_some_and(|c| {
                    status_from_checkbox(c.chars().next().unwrap_or(' ')) == wanted
                }) {
                    line = i;
                    break;
                }
            }
        }
        Ok(format_line_ref(&path, line, &raw_line(&edited, line)))
    }

    fn set_property(
        &mut self,
        extension: &str,
        reference: &str,
        key: &str,
        value: &str,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let block = self
            .block_of_line(&path, &content, line)
            .ok_or_else(|| Self::stale_block(reference))?;
        let edited = set_block_property(&content, line, block.own_end_line, key, value)
            .ok_or_else(|| format!("cannot set the property \"{key}\""))?;
        if edited != content {
            self.write_edited(extension, &path, &content, &edited)?;
        }
        Ok(format_line_ref(&path, line, &raw_line(&edited, line)))
    }

    fn set_properties(
        &mut self,
        extension: &str,
        reference: &str,
        props: &[(String, String)],
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let mut edited = content.clone();
        for (key, value) in props {
            // The block again after each property: a line added moves the end of its own lines.
            let block = self
                .block_of_line(&path, &edited, line)
                .ok_or_else(|| Self::stale_block(reference))?;
            edited = set_block_property(&edited, line, block.own_end_line, key, value)
                .ok_or_else(|| format!("cannot set the property \"{key}\""))?;
        }
        if edited != content {
            self.write_edited(extension, &path, &content, &edited)?;
        }
        Ok(format_line_ref(&path, line, &raw_line(&edited, line)))
    }

    fn lines(&mut self, page: &str) -> Option<Vec<Variant>> {
        let path = self.path_of(page);
        if path.is_empty() {
            return None;
        }
        let content = self.read(page)?;
        let mut split = split_lines(&content);
        // A note ending with a line break has no line after it.
        if split.len() > 1
            && split
                .last()
                .is_some_and(|l| l.text.is_empty() && l.eol.as_str().is_empty())
        {
            split.pop();
        }
        let mut out = Vec::with_capacity(split.len());
        for (i, line) in split.iter().enumerate() {
            let mut text = line.text;
            if i == 0 {
                text = text.strip_prefix('\u{FEFF}').unwrap_or(text); // the file's BOM, no character of the line
            }
            let mut map = VariantMap::new();
            map.insert("text".into(), vtext(text));
            map.insert("ref".into(), vtext(format_line_ref(&path, i, line.text)));
            out.push(Variant::Map(map));
        }
        Some(out)
    }

    fn replace_line(
        &mut self,
        extension: &str,
        reference: &str,
        text: &str,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let edited = replace_line_text(&content, line, text)
            .ok_or_else(|| format!("cannot replace the line of {reference}"))?;
        if edited != content {
            self.write_edited(extension, &path, &content, &edited)?;
        }
        Ok(format_line_ref(&path, line, &raw_line(&edited, line)))
    }

    fn insert_lines(
        &mut self,
        extension: &str,
        reference: &str,
        text: &str,
        before: bool,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let (edited, first) = insert_lines_at(&content, line, text, before)
            .ok_or_else(|| format!("cannot insert at the line of {reference}"))?;
        self.write_edited(extension, &path, &content, &edited)?;
        Ok(format_line_ref(&path, first, &raw_line(&edited, first)))
    }

    fn remove_line(&mut self, extension: &str, reference: &str) -> Result<(), HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let edited = remove_line_at(&content, line)
            .ok_or_else(|| format!("cannot remove the line of {reference}"))?;
        self.write_edited(extension, &path, &content, &edited)
    }

    fn today(&mut self) -> String {
        day_text(self.clock().date())
    }

    fn now(&mut self) -> String {
        let clock = self.clock();
        same_minute_text(clock.date(), clock.hour(), clock.minute())
    }

    fn time_zone(&self) -> jiff::tz::TimeZone {
        self.index.borrow().time_zone().clone()
    }

    fn week_start(&mut self) -> i64 {
        i64::from(
            self.index
                .borrow()
                .config()
                .week_starts_on
                .to_monday_one_offset(),
        )
    }

    fn language(&mut self) -> String {
        self.options.language.clone()
    }

    fn ui_language(&mut self) -> String {
        self.options.ui_language.clone()
    }

    fn timer(&mut self, extension: &str, seconds: i64, label: &str) {
        if let Some(f) = self.on_timer.as_mut() {
            f(extension, seconds, label);
        }
    }

    fn start_timer(&mut self, extension: &str, spec: &TimerSpec) {
        if let Some(f) = self.on_extension_timer.as_mut() {
            f(extension, spec);
        } else {
            self.timer(extension, spec.seconds, &spec.label);
        }
    }

    fn stop_timer(&mut self, extension: &str) {
        if let Some(f) = self.on_extension_timer.as_mut() {
            f(extension, &TimerSpec::default());
        }
    }

    fn notify(&mut self, extension: &str, spec: &NotifySpec) -> Result<(), String> {
        match self.on_notify.as_mut() {
            Some(f) => f(extension, spec),
            None => Err("not available here".into()),
        }
    }

    /// The extension page `name` as `brulion.require` takes it ([`Options::module_allowed`]
    /// decides whether).
    fn module(&mut self, requester: &str, name: &str) -> ModuleSource {
        let mut out = ModuleSource::default();
        let path = self.path_of(name);
        if path.is_empty() {
            out.error = format!("no page named “{name}”");
            return out;
        }
        // A page the dry run wrote is read as it wrote it (an extension writing its library first).
        let content = self.current_text(&path);
        let dry = self.dry_write_index(&path).is_some();
        let config = self.dialect();
        let note: ParsedNote = {
            let index = self.index.borrow();
            // Only reuse the cached parsed note when it still matches the exact text just loaded.
            let indexed = if !dry
                && content.is_some()
                && index.content(&path).as_deref() == content.as_deref()
            {
                index.note(&path).cloned()
            } else {
                None
            };
            indexed.unwrap_or_else(|| {
                parse_note(
                    &path,
                    content.as_deref().unwrap_or(""),
                    &config,
                    index.time_zone(),
                )
            })
        };
        if content.is_none() || !is_extension_page(&note) {
            let title = if note.title.is_empty() {
                name
            } else {
                note.title.as_str()
            };
            out.error = format!("“{title}” is no extension page (tags: [extension])");
            return out;
        }
        let content = content.unwrap_or_default();
        let page = read_page_extension(&path, &note, &content);
        if page.blocks == 0 {
            out.error = format!("“{}” has no ```luau block", page.title);
            return out;
        }
        if page.id == requester {
            out.error = format!("“{}” is the extension's own page", page.title);
            return out;
        }
        if let Some(allowed) = &self.options.module_allowed {
            let why = allowed(&path, &page.hash, &content);
            if !why.is_empty() {
                out.error = format!("“{}” {why}", page.title);
                return out;
            }
        }
        out.id = page.id;
        out.title = page.title;
        out.path = path;
        out.source = page.source;
        out.hash = page.hash;
        out
    }

    /// The extension's settings on this device: the notebook's device state (`LocalStore`
    /// `extensions/settings/<id>`, [`settings_store_key`]); a dry run keeps its changes to itself.
    fn settings(&mut self, extension: &str) -> VariantMap {
        if let Some(dry) = self.dry_settings.get(extension) {
            return dry.clone();
        }
        let value = self
            .vault
            .borrow_mut()
            .store()
            .get(&settings_store_key(extension));
        json_to_variant(&brulion_qtjson::Value::Object(value.to_object())).to_map()
    }

    fn set_setting(
        &mut self,
        extension: &str,
        key: &str,
        value: &Variant,
    ) -> Result<(), HostError> {
        let mut values = self.settings(extension);
        if value.is_null() {
            values.remove(key);
        } else {
            values.insert(key.to_string(), value.clone());
        }
        let object = variant_map_to_object(&values);
        let size = brulion_qtjson::to_json(
            &brulion_qtjson::Value::Object(object.clone()),
            brulion_qtjson::JsonFormat::Compact,
        )
        .len();
        if size > MAX_SETTINGS_BYTES {
            return Err(format!(
                "the extension's settings are full ({} KB)",
                MAX_SETTINGS_BYTES / 1024
            ));
        }
        if self.options.dry_run {
            self.dry_settings.insert(extension.to_string(), values);
            return Ok(());
        }
        let stored = if values.is_empty() {
            brulion_qtjson::Value::Undefined
        } else {
            brulion_qtjson::Value::Object(object)
        };
        self.vault
            .borrow_mut()
            .store()
            .set(&settings_store_key(extension), stored);
        if let Some(f) = self.on_setting_changed.as_mut() {
            f(extension);
        }
        Ok(())
    }

    fn log(&mut self, extension: &str, message: &str) {
        if let Some(f) = self.on_log.as_mut() {
            f(extension, message);
        }
    }

    fn status(&mut self, extension: &str, text: &str) {
        if let Some(f) = self.on_status.as_mut() {
            f(extension, text);
        }
    }

    fn ai_model(&mut self) -> VariantMap {
        match self.on_ai_model.as_mut() {
            Some(f) => f(),
            None => VariantMap::new(),
        }
    }

    fn app(
        &mut self,
        extension: &str,
        operation: &str,
        args: &VariantMap,
    ) -> Result<Variant, HostError> {
        debug_assert!(app_operations().contains(&operation));
        if let Some(f) = self.on_app.as_mut() {
            return f(extension, operation, args);
        }
        if !self.options.dry_run {
            return Err(format!(
                "the app is not running here ({operation} needs Brulion's window)"
            ));
        }
        // A dry run: no app, but an extension tried out on the command line sees one that shows
        // nothing, and what it would change is noted.
        let config = |this: &Self| -> VariantMap {
            let object = vault_config_json(this.vault.borrow().config());
            json_to_variant(&brulion_qtjson::Value::Object(object)).to_map()
        };
        match operation {
            "state" => {
                let mut state = VariantMap::new();
                state.insert("view".into(), vtext(""));
                state.insert("route".into(), Variant::Map(VariantMap::new()));
                state.insert("platform".into(), vtext("cli"));
                state.insert("touch".into(), Variant::Bool(false));
                state.insert("narrow".into(), Variant::Bool(false));
                state.insert("dark".into(), Variant::Bool(false));
                state.insert("width".into(), Variant::Int(0));
                state.insert("height".into(), Variant::Int(0));
                state.insert("sidePanel".into(), Variant::Bool(false));
                state.insert("language".into(), vtext(&self.options.ui_language));
                state.insert("version".into(), vtext(""));
                return Ok(Variant::Map(state));
            }
            // The notebook's own settings are there without the app (.brulion/config.json); a
            // device's are not.
            "commands" => return Ok(Variant::List(Vec::new())),
            "settings" => return Ok(Variant::List(notebook_setting_rows(&config(self)))),
            "get" => {
                let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                return match notebook_setting(&key) {
                    Some(setting) => Ok(notebook_setting_value(setting, &config(self))),
                    None => Err(format!(
                        "no setting “{key}” here: brulion-cli runs extensions without the app, so only the notebook's own settings are there (brulion.app.settings())"
                    )),
                };
            }
            _ => {}
        }
        let mut asked = args.clone();
        asked.insert("extension".into(), vtext(extension));
        asked.insert("operation".into(), vtext(operation));
        if self.dry_app.len() < 1000 {
            self.dry_app.push(Variant::Map(asked));
        }
        Ok(Variant::Null)
    }

    fn app_changed(&mut self, extension: &str) {
        if let Some(f) = self.on_app_changed.as_mut() {
            f(extension);
        }
    }
}
