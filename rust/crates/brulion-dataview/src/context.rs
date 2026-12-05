//! What every evaluation of one run shares (eval_p.h's `Context`): the index, the options, the
//! steps taken, the objects made so far.

use std::collections::HashMap;
use std::rc::Rc;

use brulion_index::VaultIndex;
use brulion_index::indexcache::FileStat;
use brulion_util::paths;
use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::msg::{English, Msg, Translate};
use crate::objects;
use crate::value::{LinkValue, Value};

/// Why an evaluation stopped (eval_p.h's `EvalError`; the C++'s empty message is `Costly`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalError {
    /// Out of steps (or past MaxGroupings): the message of a query too costly.
    Costly,
    Msg(Msg),
}

impl EvalError {
    /// The message it shows.
    pub fn msg(&self) -> Msg {
        match self {
            EvalError::Costly => Msg::TooCostly,
            EvalError::Msg(m) => m.clone(),
        }
    }
}

/// A file's size and modification time for `file.size`, `file.mtime`, `file.ctime`.
pub type StatFn = dyn Fn(&str) -> Option<FileStat>;

/// Extra context for a run (dataview.h's `Options`).
#[derive(Clone)]
pub struct Options {
    /// The page holding the query: `this`, [[]] and relative links.
    pub current_path: String,
    /// `date(now)`, `date(today)` and friends (local wall-clock time). The host passes the
    /// clock's time (R7: the C++ reads it when `now` is invalid).
    pub now: DateTime,
    /// `date(sow)` / `date(eow)`.
    pub week_start: Weekday,
    /// The time zone local wall-clock times are in (the C++ uses the system's).
    pub time_zone: TimeZone,
    /// A file's size and modification time; without it the size of the indexed text, no times.
    pub stat: Option<Rc<StatFn>>,
    /// Rows returned without LIMIT.
    pub default_limit: i32,
    /// Steps an evaluation may take before it stops with an error.
    pub max_steps: i64,
    /// Texts for the user (durations in words, messages).
    pub translate: Rc<dyn Translate>,
    /// Bases' `random()`: a number in [0, 1) (R7: the host's generator).
    pub random: Option<Rc<dyn Fn() -> f64>>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            current_path: String::new(),
            now: DateTime::default(),
            week_start: Weekday::Monday,
            time_zone: TimeZone::UTC,
            stat: None,
            default_limit: crate::DEFAULT_ROW_LIMIT,
            max_steps: 20_000_000,
            translate: Rc::new(English),
            random: None,
        }
    }
}

/// Characters of text per step (`Context::CharsPerStep`).
pub const CHARS_PER_STEP: i64 = 64;
/// The deepest lambda bodies may nest in one another (`MaxCallDepth`).
const MAX_CALL_DEPTH: i32 = 64;

/// What every evaluation of one run shares.
pub struct Context<'a> {
    index: &'a VaultIndex,
    options: Options,
    steps: i64,
    call_depth: i32,
    pages: HashMap<String, Value>,
    items: HashMap<(String, usize), Value>,
    files: HashMap<String, Value>,
    tag_display: Option<HashMap<String, String>>,
}

impl<'a> Context<'a> {
    pub fn new(index: &'a VaultIndex, options: Options) -> Self {
        Context {
            index,
            options,
            steps: 0,
            call_depth: 0,
            pages: HashMap::new(),
            items: HashMap::new(),
            files: HashMap::new(),
            tag_display: None,
        }
    }

    pub fn index(&self) -> &'a VaultIndex {
        self.index
    }
    pub fn options(&self) -> &Options {
        &self.options
    }
    pub fn tz(&self) -> &TimeZone {
        &self.options.time_zone
    }
    pub fn tr(&self) -> Rc<dyn Translate> {
        self.options.translate.clone()
    }

    /// One step of work (or `n`); an error past Options::max_steps.
    pub fn step(&mut self, n: i64) -> Result<(), EvalError> {
        self.steps += n;
        if self.steps > self.options.max_steps {
            return Err(EvalError::Costly);
        }
        Ok(())
    }
    /// Characters of text copied, built or read.
    pub fn step_text(&mut self, chars: usize) -> Result<(), EvalError> {
        self.step(chars as i64 / CHARS_PER_STEP)
    }
    /// A list an expression builds, paid for in steps.
    pub fn list(&mut self, items: Vec<Value>) -> Result<Value, EvalError> {
        self.step(items.len() as i64)?;
        Value::list(items)
    }
    /// A text an expression builds, paid for in steps.
    pub fn text(&mut self, s: String) -> Result<Value, EvalError> {
        let v = crate::value::Text::new(s);
        self.step_text(v.units())?;
        Ok(Value::String(v))
    }
    /// Starts a call of a lambda whose body is `levels` deep; [`Context::leave_call`] ends it.
    pub fn enter_call(&mut self, levels: i32) -> Result<(), EvalError> {
        if self.call_depth + levels > MAX_CALL_DEPTH {
            return Err(EvalError::Msg(Msg::TooDeep));
        }
        self.call_depth += levels;
        Ok(())
    }
    pub fn leave_call(&mut self, levels: i32) {
        self.call_depth -= levels;
    }

    /// The page object of a note (made once per run); null for a path that is no note.
    pub fn page(&mut self, path: &str) -> Result<Value, EvalError> {
        if let Some(v) = self.pages.get(path) {
            return Ok(v.clone());
        }
        let v = match self.index.shared_note(path) {
            Some(note) => objects::page_object(path, note)?,
            None => Value::Null,
        };
        self.pages.insert(path.to_owned(), v.clone());
        Ok(v)
    }

    /// `this`: the query's page.
    pub fn this_page(&mut self) -> Result<Value, EvalError> {
        if self.options.current_path.is_empty() {
            return Ok(Value::Null);
        }
        let path = self.options.current_path.clone();
        if self.index.note(&path).is_some() {
            self.page(&path)
        } else {
            self.file_row(&path)
        }
    }

    /// A link written in a note of `from` (or in the query: the query's page).
    pub fn resolve_link(
        &self,
        target: &str,
        display: &str,
        subpath: &str,
        embed: bool,
        from: &str,
    ) -> LinkValue {
        let mut v = LinkValue {
            display: display.to_owned(),
            subpath: subpath.to_owned(),
            embed,
            ..LinkValue::default()
        };
        let t = target.trim();
        if t.is_empty() {
            v.path = from.to_owned();
            v.resolved = !from.is_empty() && self.index.contains(from);
            return v;
        }
        match self.index.resolve_link(t, from) {
            Some(resolved) => {
                v.path = resolved.to_string();
                v.resolved = true;
            }
            None => v.path = t.to_owned(),
        }
        v
    }

    /// The shortest [[target]] of a page.
    pub fn link_target(&self, path: &str) -> String {
        self.index
            .link_target(path, "")
            .unwrap_or_else(|| paths::strip_markdown_extension(path).to_owned())
    }

    /// A tag's spelling as first written in the vault ("Praca" for #praca).
    pub fn tag_display(&mut self, tag: &str) -> String {
        let spelling = |t: &brulion_index::TagCount| {
            if t.display.is_empty() {
                t.tag.clone()
            } else {
                t.display.clone()
            }
        };
        if self.tag_display.is_none() {
            let mut map = HashMap::new();
            for t in self.index.tags().iter() {
                map.insert(t.tag.clone(), spelling(t));
            }
            self.tag_display = Some(map);
        }
        let map = self.tag_display.as_mut().expect("made above");
        if let Some(d) = map.get(tag) {
            return d.clone();
        }
        let prefix = format!("{tag}/");
        let mut display = tag.to_owned();
        let parts = tag.matches('/').count() + 1;
        for t in self.index.tags().iter() {
            if t.tag.starts_with(&prefix) {
                display = spelling(t)
                    .split('/')
                    .take(parts)
                    .collect::<Vec<_>>()
                    .join("/");
                break;
            }
        }
        map.insert(tag.to_owned(), display.clone());
        display
    }

    /// The object of block `block` of `path` (a list item or task); null for none.
    pub fn item(&mut self, path: &str, block: usize) -> Result<Value, EvalError> {
        let key = (path.to_owned(), block);
        if let Some(v) = self.items.get(&key) {
            return Ok(v.clone());
        }
        let v = match self.index.shared_note(path) {
            Some(note) if block < note.blocks.len() => objects::item_object(path, note, block)?,
            _ => Value::Null,
        };
        self.items.insert(key, v.clone());
        Ok(v)
    }

    /// The row of any file (Bases): a note's page object, else an object holding `file`.
    pub fn file_row(&mut self, path: &str) -> Result<Value, EvalError> {
        if self.index.note(path).is_some() {
            return self.page(path);
        }
        if let Some(v) = self.files.get(path) {
            return Ok(v.clone());
        }
        let file = objects::attachment_object(path)?;
        let v = Value::map(vec![("file".to_owned(), file)])?;
        self.files.insert(path.to_owned(), v.clone());
        Ok(v)
    }

    /// The task objects of a note's blocks.
    pub fn tasks_of(&mut self, path: &str) -> Result<Vec<Value>, EvalError> {
        self.items_of(path, |b| b.task.is_some())
    }
    /// The list items of a note (tasks included).
    pub fn lists_of(&mut self, path: &str) -> Result<Vec<Value>, EvalError> {
        self.items_of(path, |b| b.kind == brulion_markdown::BlockKind::ListItem)
    }
    fn items_of(
        &mut self,
        path: &str,
        keep: impl Fn(&brulion_markdown::Block) -> bool,
    ) -> Result<Vec<Value>, EvalError> {
        let mut out = Vec::new();
        if let Some(note) = self.index.shared_note(path) {
            for (i, b) in note.blocks.iter().enumerate() {
                if keep(b) {
                    out.push(self.item(path, i)?);
                }
            }
        }
        Ok(out)
    }
}

impl std::fmt::Debug for Options {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Options")
            .field("current_path", &self.current_path)
            .field("now", &self.now)
            .field("week_start", &self.week_start)
            .field("default_limit", &self.default_limit)
            .field("max_steps", &self.max_steps)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("options", &self.options)
            .field("steps", &self.steps)
            .finish_non_exhaustive()
    }
}
