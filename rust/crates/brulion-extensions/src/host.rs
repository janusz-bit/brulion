//! What an extension may ask of Brulion (`host.h`): the `brulion` API's functions that need the
//! notebook or the device. The app implements [`Host`] over its workspace, the tests over a fake;
//! the engine calls it, always on its own thread and inside an extension's call. A write returns
//! an error message (`Err`) that the extension sees as a script error.
//!
//! A block (`blocks()`, the commands' `ctx.block`) is a [`Variant`] map:
//!
//! * `ref` — "Dziennik/2026-11-11.md#L3@1a2b3c4d", an item reference; stale after a change
//! * `page` — the page's name (its title); `date` "2026-11-11" for a daily note, else absent
//! * `text` — the first line without indentation, marker, checkbox and properties
//! * `task` — " ", "x", "-", "/"… (the status character) or absent
//! * `tags` — lower-cased, without "#"; `props` — `{key: value}` (keys lower-cased); `children`

use std::collections::BTreeMap;

/// The `QVariant` of the C++ API: null, bool, integer, double, text, lists and maps (ordered by
/// key, as `QVariantMap` is).
pub type Variant = brulion_markdown::Value;
/// A `QVariantMap`.
pub type VariantMap = BTreeMap<String, Variant>;

/// A text value.
pub fn vtext(s: impl Into<String>) -> Variant {
    Variant::String(s.into())
}

/// A map value from key–value pairs.
pub fn vmap<K: Into<String>>(pairs: impl IntoIterator<Item = (K, Variant)>) -> Variant {
    Variant::Map(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

/// `QVariant`'s conversions the engine and the tests use.
pub trait VariantExt {
    /// `QVariant::toLongLong()`.
    fn to_i64(&self) -> i64;
    /// `QVariant::toDouble()`.
    fn to_f64(&self) -> f64;
    /// `QVariant::toBool()`.
    fn to_bool(&self) -> bool;
    /// `QVariant::toList()` (a list or a string list; anything else is empty).
    fn to_list(&self) -> Vec<Variant>;
    /// `QVariant::toMap()` (a map; anything else is empty).
    fn to_map(&self) -> VariantMap;
    /// The item of a map by key, null when it is none (`toMap().value(key)`).
    fn get(&self, key: &str) -> Variant;
    /// Whether this is a text.
    fn is_text(&self) -> bool;
    /// Whether this is a number (integer or double).
    fn is_number(&self) -> bool;
}

impl VariantExt for Variant {
    fn to_i64(&self) -> i64 {
        match self {
            Variant::Bool(b) => i64::from(*b),
            Variant::Int(n) => *n,
            Variant::Double(d) => {
                if d.is_finite() {
                    d.round() as i64
                } else {
                    0
                }
            }
            Variant::String(s) => s.trim().parse::<i64>().unwrap_or(0),
            _ => 0,
        }
    }

    fn to_f64(&self) -> f64 {
        match self {
            Variant::Bool(b) => f64::from(u8::from(*b)),
            Variant::Int(n) => *n as f64,
            Variant::Double(d) => *d,
            Variant::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
            _ => 0.0,
        }
    }

    fn to_bool(&self) -> bool {
        match self {
            Variant::Bool(b) => *b,
            Variant::Int(n) => *n != 0,
            Variant::Double(d) => *d != 0.0,
            Variant::String(s) => !(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false")),
            _ => false,
        }
    }

    fn to_list(&self) -> Vec<Variant> {
        match self {
            Variant::List(items) => items.clone(),
            Variant::StringList(items) => items.iter().cloned().map(Variant::String).collect(),
            _ => Vec::new(),
        }
    }

    fn to_map(&self) -> VariantMap {
        match self {
            Variant::Map(map) => map.clone(),
            _ => VariantMap::new(),
        }
    }

    fn get(&self, key: &str) -> Variant {
        match self {
            Variant::Map(map) => map.get(key).cloned().unwrap_or(Variant::Null),
            _ => Variant::Null,
        }
    }

    fn is_text(&self) -> bool {
        matches!(self, Variant::String(_))
    }

    fn is_number(&self) -> bool {
        matches!(self, Variant::Int(_) | Variant::Double(_))
    }
}

/// `brulion.blocks`'s query.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockQuery {
    /// Non-empty: that page's top-level blocks (each with its subtree).
    pub page: String,
    /// Non-empty: every block carrying the tag (each with its subtree).
    pub tag: String,
    /// Only blocks of daily notes.
    pub journal_only: bool,
    /// ISO dates, inclusive, for daily notes ("" = open).
    pub from: String,
    pub to: String,
    /// Non-empty: every block with one of these properties (lower-case keys) among its own — with
    /// `tag` the blocks that have both; with `page` only that page's (then at any depth).
    pub props: Vec<String>,
}

/// `brulion.pages`: the pages whose own tags have `tag` ("" = any) and, when `props` is not
/// empty, whose page properties (frontmatter or leading `key:: value` lines) have one of these
/// keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageQuery {
    pub tag: String,
    pub props: Vec<String>,
    /// Their paths in the notebook ("Projekty/Dom.md"), sorted, instead of their names: two pages
    /// of one name in different folders are two paths (every function that takes a page takes
    /// one).
    pub paths: bool,
}

/// A resolved note-to-note link from the notebook index (`brulion.links`): `count` links from
/// `source` to `target`, both vault-relative POSIX paths (UTF-8, NFC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLink {
    pub source: String,
    pub target: String,
    pub count: usize,
}

/// `brulion.require`: the code of an extension page another extension uses (docs/EXTENSIONS.md
/// "Shared code"), or why there is none (`error`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleSource {
    /// The page's extension id ("wspolne-funkcje").
    pub id: String,
    /// As errors name it ("Wspólne funkcje").
    pub title: String,
    /// The page in the notebook.
    pub path: String,
    /// Its code with the page's line numbers.
    pub source: String,
    /// `PageExtension::hash`: what was approved.
    pub hash: String,
    /// "" or why it cannot be used ("waits for approval on this device").
    pub error: String,
}

/// `brulion.timer`: an extension's own timer (one per extension: a new one replaces it).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimerSpec {
    /// 1 … 86 400.
    pub seconds: i64,
    /// What it times ("Herbata"), at most 100 characters; "" = the app's word.
    pub label: String,
    /// What its end says ("Herbata gotowa."), at most 300 characters; "" = the app's.
    pub message: String,
}

/// `brulion.notify`: a notification an extension shows the user (the app cleans and limits it
/// further).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotifySpec {
    /// What it is about, one line of at most 80 characters; "" = none given.
    pub title: String,
    /// What it says, trimmed, never empty; at most 1000 characters.
    pub text: String,
    /// "" or the page a tap on it opens, as a link names it.
    pub page: String,
}

/// Where `brulion.insertBlock` puts new lines (`blockedit.h` `Placement`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertAt {
    Before,
    After,
    Child,
}

/// The error message of a refused call ("stale: …", "permission denied").
pub type HostError = String;

/// What an extension may ask of Brulion. Every function is called on the engine's thread, inside
/// an extension's call.
pub trait Host {
    // ---- Reading ---------------------------------------------------------------------------------
    /// Page names, sorted; tag "" = every page.
    fn pages(&mut self, tag: &str) -> Vec<String>;
    fn read(&mut self, page: &str) -> Option<String>;
    /// `{name, tags, props}` of an existing page, else an empty map.
    fn page(&mut self, page: &str) -> VariantMap;
    fn blocks(&mut self, query: &BlockQuery) -> Vec<Variant>;
    /// Full-text search over every note, the best first, at most `limit`: `{page, date?, excerpt,
    /// line? (1-based; none for a match in the title), ref?, text?, task?}`.
    fn search(&mut self, query: &str, limit: usize) -> Vec<Variant>;
    /// A query of the query language (docs/SYNTAX.md §10): `{total, items}`, at most `limit`
    /// items. `Err`: why `source` is no query.
    fn query(&mut self, source: &str, limit: usize) -> Result<VariantMap, HostError>;
    /// [`Host::query`] from item `offset` on (0 = the first): `total` counts them all. The
    /// default asks `query` for `offset + limit` items and drops the first.
    fn query_page(
        &mut self,
        source: &str,
        limit: usize,
        offset: usize,
    ) -> Result<VariantMap, HostError> {
        let mut result = self.query(source, limit + offset)?;
        if offset > 0
            && let Some(Variant::List(items)) = result.get_mut("items")
        {
            let rest: Vec<Variant> = items.iter().skip(offset).take(limit).cloned().collect();
            *items = rest;
        }
        Ok(result)
    }
    /// `pages` with a property filter; the default knows tags only.
    fn find_pages(&mut self, query: &PageQuery) -> Vec<String> {
        if query.props.is_empty() {
            self.pages(&query.tag)
        } else {
            Vec::new()
        }
    }
    /// The notebook's files that are no notes (pictures, PDFs …): paths in the notebook, sorted.
    fn attachments(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// Every resolved note-to-note link in the notebook index, deduplicated per `(source, target)`
    /// pair with its link `count` and sorted deterministically by `(source, target)`.
    fn links(&mut self) -> Vec<NoteLink> {
        Vec::new()
    }
    /// A number that changes whenever the notes change: a script may keep what it computed until
    /// it differs.
    fn revision(&mut self) -> i64 {
        0
    }
    /// `brulion.checkExtension`: `content` loaded as the extension page `page` would be, in a
    /// sandbox of its own. A host without a notebook cannot: the default says so.
    fn check_extension(&mut self, page: &str, content: &str) -> VariantMap {
        let _ = (page, content);
        let mut out = VariantMap::new();
        out.insert("ok".into(), Variant::Bool(false));
        out.insert("error".into(), vtext("extensions cannot be checked here"));
        out
    }
    /// `brulion.require`: the extension page `name` (a page name as in a link) whose code
    /// `requester` runs in an environment of its own, with the requester's `brulion`.
    fn module(&mut self, requester: &str, name: &str) -> ModuleSource {
        let _ = requester;
        ModuleSource {
            error: format!("no extension page named “{name}”"),
            ..ModuleSource::default()
        }
    }

    // ---- An extension's own settings -------------------------------------------------------------
    /// Its values on this device, by key — booleans, numbers, texts. The default keeps nothing.
    fn settings(&mut self, extension: &str) -> VariantMap {
        let _ = extension;
        VariantMap::new()
    }
    /// Stores `value` (a null removes the key).
    fn set_setting(
        &mut self,
        extension: &str,
        key: &str,
        value: &Variant,
    ) -> Result<(), HostError> {
        let _ = (extension, key, value);
        Err("settings are not kept here".into())
    }

    // ---- Writing (permission "write"; the engine checks it before calling) ------------------------
    fn write(&mut self, extension: &str, page: &str, content: &str) -> Result<(), HostError>;
    fn append_to_journal(
        &mut self,
        extension: &str,
        date: &str,
        markdown: &str,
    ) -> Result<(), HostError>;
    /// Replaces the first line's text (and the checkbox's status when `task` is set) of the block
    /// `reference` names; refused ("stale: …") when the block changed since it was read. `Ok`:
    /// the block's reference after the change.
    fn replace_block(
        &mut self,
        extension: &str,
        reference: &str,
        text: &str,
        task: Option<&str>,
    ) -> Result<String, HostError>;
    /// Appends `markdown` as the last block of the page (made where new pages go when missing).
    fn append_to_page(
        &mut self,
        extension: &str,
        page: &str,
        markdown: &str,
    ) -> Result<(), HostError> {
        let _ = (extension, page, markdown);
        Err("not available here".into())
    }
    /// Inserts `markdown` before, after or under the block `reference` names; `Ok`: the first
    /// new line's reference.
    fn insert_block(
        &mut self,
        extension: &str,
        reference: &str,
        markdown: &str,
        at: InsertAt,
    ) -> Result<String, HostError> {
        let _ = (extension, reference, markdown, at);
        Err("not available here".into())
    }
    /// Removes the block `reference` names with its children.
    fn remove_block(&mut self, extension: &str, reference: &str) -> Result<(), HostError> {
        let _ = (extension, reference);
        Err("not available here".into())
    }
    /// Sets the checkbox of the block `reference` names to `status` (one character).
    fn set_task(
        &mut self,
        extension: &str,
        reference: &str,
        status: &str,
    ) -> Result<String, HostError> {
        let _ = (extension, reference, status);
        Err("not available here".into())
    }
    /// Sets (an empty value: removes) the property `key` of the block `reference` names.
    fn set_property(
        &mut self,
        extension: &str,
        reference: &str,
        key: &str,
        value: &str,
    ) -> Result<String, HostError> {
        let _ = (extension, reference, key, value);
        Err("not available here".into())
    }
    /// Sets several properties of the block at once — in one write — in their order (an empty
    /// value removes). The default sets them one by one.
    fn set_properties(
        &mut self,
        extension: &str,
        reference: &str,
        props: &[(String, String)],
    ) -> Result<String, HostError> {
        let mut current = reference.to_string();
        for (key, value) in props {
            current = self.set_property(extension, &current, key, value)?;
        }
        Ok(current)
    }

    // ---- Lines as written ------------------------------------------------------------------------
    /// The page's lines as written, without their line endings: `{text, ref}` each. `None` for a
    /// page that does not exist.
    fn lines(&mut self, page: &str) -> Option<Vec<Variant>> {
        let _ = page;
        None
    }
    /// Replaces the whole line `reference` names by `text` (one line), its line ending kept.
    fn replace_line(
        &mut self,
        extension: &str,
        reference: &str,
        text: &str,
    ) -> Result<String, HostError> {
        let _ = (extension, reference, text);
        Err("not available here".into())
    }
    /// Inserts the lines of `text` as written before or after the line `reference` names.
    fn insert_lines(
        &mut self,
        extension: &str,
        reference: &str,
        text: &str,
        before: bool,
    ) -> Result<String, HostError> {
        let _ = (extension, reference, text, before);
        Err("not available here".into())
    }
    /// Removes the line `reference` names (only that line).
    fn remove_line(&mut self, extension: &str, reference: &str) -> Result<(), HostError> {
        let _ = (extension, reference);
        Err("not available here".into())
    }

    // ---- The device ------------------------------------------------------------------------------
    /// "2026-11-11", local wall-clock date.
    fn today(&mut self) -> String;
    /// "2026-11-11 14:05", local wall-clock time; the default: today at midnight.
    fn now(&mut self) -> String {
        format!("{} 00:00", self.today())
    }
    /// The host's local timezone for `toUtc`/`fromUtc`; defaults to the system timezone.
    fn time_zone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::system()
    }
    /// The notebook's first day of the week, 1 = Monday … 7 = Sunday.
    fn week_start(&mut self) -> i64 {
        1
    }
    /// The notebook's language for written text: "pl" | "en".
    fn language(&mut self) -> String;
    /// The app's interface language: "pl" | "en".
    fn ui_language(&mut self) -> String;
    fn timer(&mut self, extension: &str, seconds: i64, label: &str);
    /// `brulion.timer` with what its end says; the default is [`Host::timer`].
    fn start_timer(&mut self, extension: &str, spec: &TimerSpec) {
        self.timer(extension, spec.seconds, &spec.label);
    }
    /// `brulion.stopTimer`: the extension's timer ends without a word.
    fn stop_timer(&mut self, extension: &str) {
        let _ = extension;
    }
    /// `brulion.notify`: shows `spec` to the user — `Ok` when it was shown, else why not, in a
    /// few English words ("turned off", "too many: at most 10 an hour"). A host without the app
    /// shows none.
    fn notify(&mut self, extension: &str, spec: &NotifySpec) -> Result<(), String> {
        let _ = (extension, spec);
        Err("not available here".into())
    }
    fn log(&mut self, extension: &str, message: &str);
    /// `brulion.status`: what the running call does now ("" = nothing to say). A host that shows
    /// nothing ignores it.
    fn status(&mut self, extension: &str, text: &str) {
        let _ = (extension, text);
    }

    /// `brulion.aiModel`: the model that answers `brulion.ai` on this device, or an empty map
    /// where none is set up. Nothing secret: no key, no address.
    fn ai_model(&mut self) -> VariantMap {
        VariantMap::new()
    }

    // ---- The app (brulion.app) -------------------------------------------------------------------
    /// One of the app operations with its arguments, asked by `extension`: its value, or `Err`
    /// (an unknown setting, a route that is none …). A host without the app says it is not
    /// there.
    fn app(
        &mut self,
        extension: &str,
        operation: &str,
        args: &VariantMap,
    ) -> Result<Variant, HostError> {
        let _ = (extension, args);
        Err(format!(
            "the app is not running here ({operation} needs Brulion's window)"
        ))
    }
    /// The theme's overrides or the UI items of `extension` changed: `Engine::themes()` and
    /// `Engine::contributions()` have them now. Called after the change, inside the call.
    fn app_changed(&mut self, extension: &str) {
        let _ = extension;
    }
}
