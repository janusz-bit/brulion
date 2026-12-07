//! The project search's model — the port of `CodeSearch` (`src/app/codefiles/codesearch.cpp`,
//! docs/CODE-FILES.md "Project search"): the pattern searched for in a folder's files, results
//! grouped by file — a "file" row (path, matches) before its "match" rows (line, html).
//!
//! Engines, the first there is: ripgrep (`rg --json …`), `git grep` in a work tree (the
//! environment rules of docs/CODE-GIT.md "Security"), Brulion's own search of the folder's index
//! ([`crate::index::FileIndexCache`]: files up to 4 MiB, not binary ones) in the host's
//! background. Programs run with argument lists, no shell, standard input closed, at most 30 s
//! and 32 MiB of output. At most `max_matches` matches (2 000; `truncated`), 200 a file.
//! `start` again or `cancel` stops what runs. The pattern is literal unless `regex`.
//!
//! # Differences from the C++
//!
//! * The host's [`Spawner`](brulion_host::Spawner) reports a process when it ends: ripgrep's
//!   matches are added from its whole output then, not as they come (the 30 s and 32 MiB limits,
//!   and the cut at `max_matches`, are the same).
//! * The cache's `updated` signal is [`CodeSearch::cache_updated`]; the search of an index still
//!   being built waits for it.

use brulion_codefiles::{
    SearchMatch, SearchOptions, git_grep_arguments, looks_binary, parse_git_grep,
    parse_ripgrep_line, pattern_error, ripgrep_arguments, search_expression, search_text,
};
use brulion_host::Command;
use brulion_tr::tr;
use brulion_util::colors::{color_hex, parse_color};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::host::CodeFs;
use crate::index::FileIndexCache;
use crate::runtime::{
    Background, GitOptions, ModelEvent, RunResult, RunSpec, Runner, git_command, on_background,
};

const TIMEOUT_MS: u64 = 30_000;
const MAX_OUTPUT: usize = 32 * 1024 * 1024;

static NEXT_TAG: AtomicU64 = AtomicU64::new(1);

fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push(' '),
            c if (c as u32) >= 0x20 => out.push(c),
            _ => {}
        }
    }
}

/// The StyledText of a match's text with its ranges behind `mark` (pure; leading blanks are not
/// shown: the ranges move with the text).
pub fn match_html(m: &SearchMatch, mark: &str) -> String {
    let mut skip = m
        .text
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    if let Some(&(first, _)) = m.ranges.first() {
        skip = skip.min(first);
    }
    let text = m.text.get(skip..).unwrap_or("");
    let mut out = String::with_capacity(text.len() + m.ranges.len() * 40);
    let mut at = 0usize;
    for &(from, to) in &m.ranges {
        let a = from.saturating_sub(skip).clamp(at, text.len());
        let b = to.saturating_sub(skip).clamp(a, text.len());
        escape_into(&mut out, text.get(at..a).unwrap_or(""));
        if b > a {
            out.push_str("<b><font color=\"");
            out.push_str(mark);
            out.push_str("\">");
            escape_into(&mut out, text.get(a..b).unwrap_or(""));
            out.push_str("</font></b>");
        }
        at = b;
    }
    escape_into(&mut out, text.get(at..).unwrap_or(""));
    out
}

/// What a search tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchEvent {
    FolderChanged,
    OptionsChanged,
    StateChanged,
    Model(ModelEvent),
}

/// One row of the model: `kind` "file" or "match".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchRow {
    pub file: bool,
    pub path: String,
    pub line: i32,
    pub html: String,
    /// A file row's matches.
    pub count: usize,
}

impl SearchRow {
    pub fn kind(&self) -> &'static str {
        if self.file { "file" } else { "match" }
    }

    /// The file's name.
    pub fn name(&self) -> &str {
        &self.path[self.path.rfind('/').map_or(0, |i| i + 1)..]
    }

    /// The folder it is in ("" at the top).
    pub fn folder(&self) -> &str {
        self.path.rfind('/').map_or("", |i| &self.path[..i])
    }
}

struct Inner {
    fs: Arc<dyn CodeFs>,
    background: Rc<dyn Background>,
    runner: Rc<Runner>,
    cache: Rc<FileIndexCache>,
    folder: String,
    options: SearchOptions,
    mark_colour: String,
    rows: Vec<SearchRow>,
    files: HashMap<String, usize>,
    match_count: usize,
    running: bool,
    truncated: bool,
    done: bool,
    error: String,
    engine: String,
    generation: u64,
    rg: String,
    rg_chosen: bool,
    rg_found: String,
    git_program: String,
    processes_available: bool,
    tag: String,
    cancel: Option<Arc<AtomicBool>>,
    /// The generation of an own search waiting for its folder's index.
    waiting: Option<u64>,
    events: Vec<SearchEvent>,
}

type Shared = Rc<RefCell<Inner>>;

impl Inner {
    fn emit(&mut self, e: SearchEvent) {
        self.events.push(e);
    }

    fn reset(&mut self) {
        self.rows.clear();
        self.files.clear();
        self.emit(SearchEvent::Model(ModelEvent::Reset));
        self.match_count = 0;
        self.truncated = false;
        self.error.clear();
    }

    fn cancel(&mut self, runner: &Runner) {
        self.generation += 1;
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Relaxed);
        }
        runner.stop(&self.tag);
        self.waiting = None;
        if self.running {
            self.running = false;
            self.emit(SearchEvent::StateChanged);
        }
    }

    fn add(&mut self, matches: &[SearchMatch]) {
        if matches.is_empty() {
            return;
        }
        let mark = self.mark_colour.clone();
        let mut added: Vec<SearchRow> = Vec::new();
        let mut counts: Vec<(String, usize)> = Vec::new();
        let mut last_path = self.rows.last().map(|r| r.path.clone()).unwrap_or_default();
        for m in matches {
            if self.match_count >= self.options.max_matches {
                self.truncated = true;
                break;
            }
            if m.path != last_path || !self.files.contains_key(&m.path) {
                if !self.files.contains_key(&m.path) {
                    self.files
                        .insert(m.path.clone(), self.rows.len() + added.len());
                    added.push(SearchRow {
                        file: true,
                        path: m.path.clone(),
                        line: 0,
                        html: String::new(),
                        count: 0,
                    });
                }
                last_path = m.path.clone();
            }
            added.push(SearchRow {
                file: false,
                path: m.path.clone(),
                line: m.line,
                html: match_html(m, &mark),
                count: 0,
            });
            match counts.iter_mut().find(|(p, _)| *p == m.path) {
                Some((_, n)) => *n += 1,
                None => counts.push((m.path.clone(), 1)),
            }
            self.match_count += 1;
        }
        if !added.is_empty() {
            let first = self.rows.len();
            let last = first + added.len() - 1;
            self.rows.extend(added);
            self.emit(SearchEvent::Model(ModelEvent::Inserted { first, last }));
        }
        for (path, count) in counts {
            let Some(&row) = self.files.get(&path) else {
                continue;
            };
            self.rows[row].count += count;
            self.emit(SearchEvent::Model(ModelEvent::Changed {
                first: row,
                last: row,
                roles: vec!["matches"],
            }));
        }
        self.emit(SearchEvent::StateChanged);
    }

    fn finish(&mut self, error: &str) {
        self.running = false;
        self.done = true;
        self.error = error.to_string();
        self.emit(SearchEvent::StateChanged);
    }
}

/// The project search.
pub struct CodeSearch {
    shared: Shared,
}

impl std::fmt::Debug for CodeSearch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let i = self.shared.borrow();
        f.debug_struct("CodeSearch")
            .field("pattern", &i.options.pattern)
            .field("rows", &i.rows.len())
            .finish()
    }
}

fn clean_folder(folder: &str) -> String {
    if folder.is_empty() {
        String::new()
    } else {
        brulion_qt::clean_path(folder)
    }
}

fn git_options() -> GitOptions {
    GitOptions {
        read_only: true,
        ..GitOptions::default()
    }
}

fn run_ripgrep(shared: &Shared) {
    let (runner, command, spec, generation) = {
        let mut i = shared.borrow_mut();
        i.engine = "rg".to_string();
        let mut command = Command::new(i.rg.clone());
        command.args = ripgrep_arguments(&i.options);
        command.working_dir = i.folder.clone();
        command.env.push(("RIPGREP_CONFIG_PATH".to_string(), None));
        let spec = RunSpec {
            timeout_ms: TIMEOUT_MS,
            max_output: MAX_OUTPUT,
            tag: i.tag.clone(),
            name: "rg".to_string(),
        };
        (Rc::clone(&i.runner), command, spec, i.generation)
    };
    let weak: Weak<RefCell<Inner>> = Rc::downgrade(shared);
    runner.run(command, &spec, move |r: RunResult| {
        let Some(shared) = weak.upgrade() else {
            return;
        };
        if shared.borrow().generation != generation {
            return;
        }
        if r.failed_to_start {
            // (rg went away: git grep then.)
            shared.borrow_mut().rg.clear();
            run_git_grep(&shared);
            return;
        }
        let mut matches: Vec<SearchMatch> = Vec::new();
        for line in r.out.split(|&b| b == b'\n') {
            if let Some(m) = parse_ripgrep_line(line) {
                matches.push(m);
            }
        }
        let mut i = shared.borrow_mut();
        if r.timed_out || r.output_cut {
            i.truncated = true;
        }
        i.add(&matches);
        // Exit code 1: nothing found; 2: an error (some files unreadable — the matches stand).
        let error = if !r.failure.is_empty() {
            if i.truncated {
                String::new()
            } else {
                tr!("brulion::codefiles::CodeSearch", "The search stopped.")
            }
        } else if r.exit_code >= 2 && i.match_count == 0 {
            r.err.trim().lines().next().unwrap_or("").to_string()
        } else {
            String::new()
        };
        i.finish(&error);
    });
}

fn run_git_grep(shared: &Shared) {
    let (runner, git, available, folder, generation, options) = {
        let mut i = shared.borrow_mut();
        i.engine = "git".to_string();
        (
            Rc::clone(&i.runner),
            i.git_program.clone(),
            i.processes_available,
            i.folder.clone(),
            i.generation,
            i.options.clone(),
        )
    };
    if git.is_empty() || !available {
        run_own(shared);
        return;
    }
    let command = git_command(&git, &folder, &git_grep_arguments(&options), &git_options());
    let spec = RunSpec {
        timeout_ms: TIMEOUT_MS,
        max_output: MAX_OUTPUT,
        name: "git".to_string(),
        ..RunSpec::default()
    };
    let weak: Weak<RefCell<Inner>> = Rc::downgrade(shared);
    runner.run(command, &spec, move |r: RunResult| {
        let Some(shared) = weak.upgrade() else {
            return;
        };
        if shared.borrow().generation != generation {
            return;
        }
        // Exit code 1 with nothing on standard error: nothing found.
        if r.failure.is_empty() && r.exit_code == 1 && r.err.trim().is_empty() {
            shared.borrow_mut().finish("");
            return;
        }
        if r.ok() || r.output_cut {
            let matches = parse_git_grep(&r.out, &options, options.max_matches + 1);
            let mut i = shared.borrow_mut();
            i.add(&matches);
            if r.output_cut {
                i.truncated = true;
            }
            i.finish("");
            return;
        }
        // No work tree (or git missing): Brulion's own search.
        run_own(&shared);
    });
}

fn run_own(shared: &Shared) {
    let (cache, generation, folder) = {
        let mut i = shared.borrow_mut();
        i.engine = "brulion".to_string();
        i.emit(SearchEvent::StateChanged);
        (Rc::clone(&i.cache), i.generation, i.folder.clone())
    };
    let Some(index) = cache.index(&folder) else {
        // (Its index is being built: the search starts once it is there.)
        shared.borrow_mut().waiting = Some(generation);
        return;
    };
    let (fs, background, options, cancel) = {
        let mut i = shared.borrow_mut();
        let flag = Arc::new(AtomicBool::new(false));
        i.cancel = Some(Arc::clone(&flag));
        (
            Arc::clone(&i.fs),
            Rc::clone(&i.background),
            i.options.clone(),
            flag,
        )
    };
    let weak: Weak<RefCell<Inner>> = Rc::downgrade(shared);
    on_background(
        background.as_ref(),
        move || {
            let mut out: Vec<SearchMatch> = Vec::new();
            let expression = search_expression(&options);
            for path in index.files() {
                if cancel.load(Ordering::Relaxed) || out.len() > options.max_matches {
                    break;
                }
                let Some(bytes) = fs.read_small(&format!("{folder}/{path}"), options.max_file_size)
                else {
                    continue;
                };
                if looks_binary(&bytes) {
                    continue;
                }
                let room = (options.max_matches + 1).saturating_sub(out.len());
                out.extend(search_text(
                    &path,
                    &brulion_qt::from_utf8(&bytes),
                    &expression,
                    options.max_per_file.min(room),
                ));
            }
            out
        },
        move |matches| {
            let Some(shared) = weak.upgrade() else {
                return;
            };
            let mut i = shared.borrow_mut();
            if i.generation != generation {
                return;
            }
            i.add(&matches);
            i.finish("");
        },
    );
}

impl CodeSearch {
    /// `rg_program` ("" none: that engine is skipped), `git_program` ("" none);
    /// `processes_available` false (WebAssembly) runs only Brulion's own search.
    pub fn new(
        fs: Arc<dyn CodeFs>,
        background: Rc<dyn Background>,
        runner: Rc<Runner>,
        cache: Rc<FileIndexCache>,
        rg_program: &str,
        git_program: &str,
        processes_available: bool,
    ) -> Self {
        let tag = format!("codesearch-{}", NEXT_TAG.fetch_add(1, Ordering::Relaxed));
        Self {
            shared: Rc::new(RefCell::new(Inner {
                fs,
                background,
                runner,
                cache,
                folder: String::new(),
                options: SearchOptions::default(),
                mark_colour: "#ffd84d".to_string(),
                rows: Vec::new(),
                files: HashMap::new(),
                match_count: 0,
                running: false,
                truncated: false,
                done: false,
                error: String::new(),
                engine: String::new(),
                generation: 0,
                rg: String::new(),
                rg_chosen: false,
                rg_found: rg_program.to_string(),
                git_program: git_program.to_string(),
                processes_available,
                tag,
                cancel: None,
                waiting: None,
                events: Vec::new(),
            })),
        }
    }

    pub fn take_events(&self) -> Vec<SearchEvent> {
        std::mem::take(&mut self.shared.borrow_mut().events)
    }

    pub fn folder(&self) -> String {
        self.shared.borrow().folder.clone()
    }

    pub fn set_folder(&self, folder: &str) {
        let clean = clean_folder(folder);
        {
            let mut i = self.shared.borrow_mut();
            if clean == i.folder {
                return;
            }
            i.folder = clean;
            i.emit(SearchEvent::FolderChanged);
        }
        self.clear();
    }

    fn set_option(&self, change: impl FnOnce(&mut SearchOptions) -> bool) {
        let mut i = self.shared.borrow_mut();
        if change(&mut i.options) {
            i.emit(SearchEvent::OptionsChanged);
        }
    }

    pub fn set_case_sensitive(&self, on: bool) {
        self.set_option(|o| std::mem::replace(&mut o.case_sensitive, on) != on);
    }

    pub fn set_whole_word(&self, on: bool) {
        self.set_option(|o| std::mem::replace(&mut o.whole_word, on) != on);
    }

    pub fn set_regex(&self, on: bool) {
        self.set_option(|o| std::mem::replace(&mut o.regex, on) != on);
    }

    pub fn set_max_matches(&self, n: i32) {
        let n = n.clamp(1, 100_000) as usize;
        self.set_option(|o| std::mem::replace(&mut o.max_matches, n) != n);
    }

    /// The colour behind the matched text in the rows' html.
    pub fn set_mark_color(&self, colour: &str) {
        let hex = parse_color(colour).map_or_else(|| colour.to_string(), |c| color_hex(&c));
        let mut i = self.shared.borrow_mut();
        if hex == i.mark_colour {
            return;
        }
        i.mark_colour = hex;
        i.emit(SearchEvent::OptionsChanged);
    }

    pub fn set_ripgrep_program(&self, program: &str) {
        let mut i = self.shared.borrow_mut();
        i.rg = program.to_string();
        i.rg_chosen = true;
    }

    pub fn set_git_program(&self, program: &str) {
        self.shared.borrow_mut().git_program = program.to_string();
    }

    pub fn options(&self) -> SearchOptions {
        self.shared.borrow().options.clone()
    }

    /// The pattern of the last `start` ("" none).
    pub fn pattern(&self) -> String {
        self.shared.borrow().options.pattern.clone()
    }

    pub fn running(&self) -> bool {
        self.shared.borrow().running
    }

    pub fn match_count(&self) -> usize {
        self.shared.borrow().match_count
    }

    pub fn file_count(&self) -> usize {
        self.shared.borrow().files.len()
    }

    pub fn truncated(&self) -> bool {
        self.shared.borrow().truncated
    }

    /// Why nothing was found ("" none): an invalid pattern, a program that failed.
    pub fn error(&self) -> String {
        self.shared.borrow().error.clone()
    }

    /// "rg", "git", "brulion" ("" before a search).
    pub fn engine(&self) -> String {
        self.shared.borrow().engine.clone()
    }

    /// The search finished at least once (nothing found is a result).
    pub fn done(&self) -> bool {
        self.shared.borrow().done
    }

    pub fn rows(&self) -> Vec<SearchRow> {
        self.shared.borrow().rows.clone()
    }

    pub fn row_count(&self) -> usize {
        self.shared.borrow().rows.len()
    }

    /// Search for `pattern` (what runs stops; "" clears).
    pub fn start(&self, pattern: &str) {
        self.cancel();
        let (empty, bad, rg_run) = {
            let mut i = self.shared.borrow_mut();
            i.reset();
            i.options.pattern = pattern.to_string();
            i.done = false;
            i.engine.clear();
            if pattern.is_empty() || i.folder.is_empty() {
                i.emit(SearchEvent::StateChanged);
                (true, String::new(), false)
            } else {
                let error = pattern_error(&i.options);
                if !error.is_empty() {
                    (false, error, false)
                } else {
                    i.running = true;
                    i.emit(SearchEvent::StateChanged);
                    if !i.rg_chosen {
                        i.rg_chosen = true;
                        if i.rg.is_empty() {
                            i.rg = i.rg_found.clone();
                        }
                    }
                    (
                        false,
                        String::new(),
                        !i.rg.is_empty() && i.processes_available,
                    )
                }
            }
        };
        if empty {
            return;
        }
        if !bad.is_empty() {
            self.shared.borrow_mut().finish(&tr!(
                "brulion::codefiles::CodeSearch",
                "This is no regular expression: %1",
                bad
            ));
            return;
        }
        if rg_run {
            run_ripgrep(&self.shared);
        } else {
            run_git_grep(&self.shared);
        }
    }

    pub fn cancel(&self) {
        let runner = Rc::clone(&self.shared.borrow().runner);
        self.shared.borrow_mut().cancel(&runner);
    }

    pub fn clear(&self) {
        self.cancel();
        let mut i = self.shared.borrow_mut();
        i.reset();
        i.options.pattern.clear();
        i.done = false;
        i.engine.clear();
        i.emit(SearchEvent::StateChanged);
    }

    /// The row's path ("" out of range).
    pub fn path_at(&self, row: i32) -> String {
        if row < 0 {
            return String::new();
        }
        self.shared
            .borrow()
            .rows
            .get(row as usize)
            .map(|r| r.path.clone())
            .unwrap_or_default()
    }

    /// The row's line (0 out of range).
    pub fn line_at(&self, row: i32) -> i32 {
        if row < 0 {
            return 0;
        }
        self.shared
            .borrow()
            .rows
            .get(row as usize)
            .map_or(0, |r| r.line)
    }

    /// The next row that is a match after `row` (`step` 1) or before it (-1); -1 none.
    pub fn next_match(&self, row: i32, step: i32) -> i32 {
        let step = if step < 0 { -1 } else { 1 };
        let i = self.shared.borrow();
        let mut r = row + step;
        while r >= 0 && (r as usize) < i.rows.len() {
            if !i.rows[r as usize].file {
                return r;
            }
            r += step;
        }
        -1
    }

    /// The cache said `folder` was updated: an own search waiting for its index goes on.
    pub fn cache_updated(&self, folder: &str) {
        let go = {
            let i = self.shared.borrow();
            match i.waiting {
                Some(g) if folder == i.folder => {
                    if g != i.generation {
                        Some(false)
                    } else {
                        Some(true)
                    }
                }
                _ => None,
            }
        };
        match go {
            Some(true) => {
                let have = {
                    let cache = Rc::clone(&self.shared.borrow().cache);
                    let folder = self.shared.borrow().folder.clone();
                    cache.index(&folder).is_some()
                };
                if have {
                    self.shared.borrow_mut().waiting = None;
                    run_own(&self.shared);
                }
            }
            Some(false) => self.shared.borrow_mut().waiting = None,
            None => {}
        }
    }
}
