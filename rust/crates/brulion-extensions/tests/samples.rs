//! Ten extensions (and the page of code they share) as people write them
//! (`tests/core/extensions/samples/extensions`, read in place: pages of a notebook, Polish and
//! English, each with its prose and several ```luau blocks) at work on a notebook of their own
//! (`samples/notebook`): a vault, its index, the `NotebookHost` and one engine with all of them
//! loaded, as the app runs them (`tst_extensions_samples.cpp`). The test plays the user (answers to
//! `brulion.ask` / `brulion.choose` / `brulion.form`, taps in views, saves in the editor) and the
//! model (`brulion.ai`):
//!
//! * Licznik słów — read-only commands, a block command, a table of every page
//! * Przegląd zadań — a view of tasks with checkboxes, buttons and a stepper; stale lines
//! * Nastrój — a form into the journal, block properties, a chart with gaps
//! * Wydatki — amounts with a decimal comma, months through view params, both languages
//! * Indeks projektów — hooks ("change", "save") that keep a page written
//! * Pomodoro — the timer, a block command, the journal
//! * Quick entries — an extension that writes extensions (`brulion.checkExtension`, `brulion.write`)
//! * Fiszki proste — a review that moves through view params and `brulion.replaceBlock`
//! * Link check — every page read in one call, the search, a time budget
//! * Action items — `brulion.ai` with a tool, questions inside the conversation
//!
//! Every view's tree is held to what docs/EXTENSIONS.md "Views" says a node is (`check_node`), so a
//! sample that draws nothing in the app fails here.

// The rows of the tables are `Vec`s: their element types come from the annotation.
#![allow(clippy::useless_vec, clippy::type_complexity, dead_code)]

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use brulion_extensions::notebookhost::Options;
use brulion_extensions::pageextension::{PageExtension, is_extension_page, read_page_extension};
use brulion_extensions::{
    CallResult, Status, Variant, VariantExt, VariantMap, ViewInfo, vmap, vtext,
};
use common::nb::Nb;
use common::params;
use jiff::civil::date;

const FOLDER: &str = "Rozszerzenia"; // where the extension pages are in the test's notebook
const JOURNAL: &str = "journals/2026-11-14.md"; // today's note
const LINK_CHECK_BUDGET: &str = "local BUDGET_SECONDS = 1\n"; // in "Link check.md"
const ROOMY_LINK_CHECK_BUDGET: &str = "local BUDGET_SECONDS = 60\n";

fn samples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/data/extensions/samples")
}

/// The files under `dir`, relative to it, with their text.
fn files_under(dir: &Path) -> Vec<(String, String)> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let relative = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((relative, text));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn t(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

fn at(list: &[Variant], i: usize) -> Variant {
    list.get(i).cloned().unwrap_or(Variant::Null)
}

fn strs<S: AsRef<str>>(items: &[S]) -> Vec<String> {
    items.iter().map(|s| s.as_ref().to_string()).collect()
}

fn is_text(v: &Variant) -> bool {
    matches!(v, Variant::String(_))
}

fn is_number(v: &Variant) -> bool {
    matches!(v, Variant::Int(_) | Variant::Double(_))
}

fn is_record(v: &Variant) -> bool {
    matches!(v, Variant::Map(_))
}

/// A list from a script: a sequence, or the empty table (which crosses as an empty record).
fn is_list(v: &Variant) -> bool {
    matches!(v, Variant::List(_) | Variant::StringList(_))
        || (is_record(v) && v.to_map().is_empty())
}

/// Every node of a view's tree in document order, the controls of rows too.
fn collect_nodes(node: &Variant, out: &mut Vec<Variant>) {
    let map = node.to_map();
    if map.is_empty() {
        return;
    }
    out.push(node.clone());
    for child in node.get("children").to_list() {
        collect_nodes(&child, out);
    }
}

fn nodes_of(tree: &Variant, kind: &str) -> Vec<Variant> {
    let mut all = Vec::new();
    collect_nodes(tree, &mut all);
    all.into_iter()
        .filter(|n| kind.is_empty() || t(n, "type") == kind)
        .collect()
}

/// What the nodes of `kind` say: a heading's or a paragraph's text, a button's or a link's label.
fn texts_of(tree: &Variant, kind: &str) -> Vec<String> {
    nodes_of(tree, kind)
        .iter()
        .map(|node| match kind {
            "link" => {
                let label = t(node, "label");
                if label.is_empty() {
                    t(node, "page")
                } else {
                    label
                }
            }
            "button" | "open" | "run" => t(node, "label"),
            "empty" => t(node, "title"),
            _ => t(node, "text"),
        })
        .collect()
}

/// A chart series' values as the app reads them: a value per label, `None` for a gap (a table with
/// nil in it crosses as a record with the positions as keys).
fn series_values(chart: &Variant, series: usize) -> Vec<Option<f64>> {
    let labels = chart.get("labels").to_list().len();
    let values = at(&chart.get("series").to_list(), series).get("values");
    let mut out: Vec<Option<f64>> = Vec::new();
    if matches!(values, Variant::List(_)) {
        out = values
            .to_list()
            .iter()
            .map(|v| if v.is_null() { None } else { Some(v.to_f64()) })
            .collect();
    } else {
        let map = values.to_map();
        for i in 1..=labels {
            out.push(map.get(&i.to_string()).map(|v| v.to_f64()));
        }
    }
    while out.len() < labels {
        out.push(None);
    }
    out
}

/// Is the tree what docs/EXTENSIONS.md "Views" describes? The problems found, with their place.
fn check_node(
    value: &Variant,
    view: &ViewInfo,
    views: &[String],
    commands: &[String],
    in_row: bool,
    place: &str,
    problems: &mut Vec<String>,
) {
    if !is_record(value) || value.to_map().is_empty() {
        problems.push(format!("{place}: not a node"));
        return;
    }
    let node = value;
    let kind = t(node, "type");
    let here = format!("{place}/{kind}");
    let text = |key: &str, problems: &mut Vec<String>| {
        if !is_text(&node.get(key)) {
            problems.push(format!("{here}: {key} is no text"));
        }
    };
    let children = |row: bool, problems: &mut Vec<String>| {
        let list = node.get("children");
        if !is_list(&list) {
            problems.push(format!("{here}: children is no list (a nil among them?)"));
            return;
        }
        let items = list.to_list();
        if row && items.len() > 24 {
            problems.push(format!("{here}: more than 24 controls"));
        }
        for (i, item) in items.iter().enumerate() {
            check_node(
                item,
                view,
                views,
                commands,
                row,
                &format!("{here}[{}]", i + 1),
                problems,
            );
        }
    };
    let action = |problems: &mut Vec<String>| {
        let name = t(node, "action");
        if !view.actions.contains(&name) {
            problems.push(format!("{here}: the view has no action \"{name}\""));
        }
        let args = node.get("args");
        if !args.is_null() && !is_record(&args) {
            problems.push(format!("{here}: args is no record"));
        }
    };
    if in_row
        && !["check", "stepper", "text", "link", "button", "open", "run"].contains(&kind.as_str())
    {
        problems.push(format!("{here}: not a control of a row"));
        return;
    }
    match kind.as_str() {
        "column" => children(false, problems),
        "row" => children(true, problems),
        "heading" | "text" => text("text", problems),
        "link" => {
            text("page", problems);
            if t(node, "page").trim().is_empty() {
                problems.push(format!("{here}: no page"));
            }
        }
        "button" => {
            text("label", problems);
            action(problems);
        }
        "check" | "stepper" => {
            if !in_row {
                problems.push(format!("{here}: only inside a row"));
            }
            if kind == "stepper" && !is_number(&node.get("value")) {
                problems.push(format!("{here}: value is no number"));
            }
            action(problems);
        }
        "table" => {
            let columns = node.get("columns").to_list();
            if columns.is_empty() || !is_list(&node.get("rows")) {
                problems.push(format!("{here}: columns or rows is no list"));
            }
            for column in &columns {
                if !is_text(column) {
                    problems.push(format!("{here}: a column's heading is no text"));
                }
            }
            for (r, row) in node.get("rows").to_list().iter().enumerate() {
                let cells = row.to_list();
                if !matches!(row, Variant::List(_)) || cells.len() != columns.len() {
                    problems.push(format!("{here}: row {} has not a cell per column", r + 1));
                }
                for cell in &cells {
                    if !is_text(cell) && !is_number(cell) {
                        problems.push(format!("{here}: row {} has a cell that is no text", r + 1));
                    }
                }
            }
        }
        "chart" => {
            let labels = node.get("labels").to_list();
            let series = node.get("series").to_list();
            let chart_kind = t(node, "kind");
            if labels.is_empty() || series.is_empty() {
                problems.push(format!("{here}: no labels or no series"));
            }
            if !chart_kind.is_empty() && chart_kind != "line" && chart_kind != "bar" {
                problems.push(format!("{here}: kind {chart_kind}"));
            }
            for (s, one) in series.iter().enumerate() {
                if !is_text(&one.get("name")) {
                    problems.push(format!("{here}: series {} has no name", s + 1));
                }
                let values = one.get("values");
                if matches!(values, Variant::List(_)) {
                    if values.to_list().len() > labels.len() {
                        problems.push(format!(
                            "{here}: series {} has more values than labels",
                            s + 1
                        ));
                    }
                } else {
                    // gaps: the positions as keys
                    for (key, v) in values.to_map() {
                        let position = key.parse::<usize>().ok();
                        if position.is_none_or(|p| p < 1 || p > labels.len()) || !is_number(&v) {
                            problems
                                .push(format!("{here}: series {} has the value \"{key}\"", s + 1));
                        }
                    }
                }
            }
        }
        "empty" => {
            text("title", problems);
            text("text", problems);
        }
        "open" => {
            text("label", problems);
            let target = t(node, "view");
            if !target.is_empty() && !views.contains(&target) {
                problems.push(format!("{here}: no view \"{target}\""));
            }
            let params = node.get("params");
            if !params.is_null() && !is_record(&params) {
                problems.push(format!("{here}: params is no record"));
            }
        }
        "run" => {
            text("label", problems);
            if !commands.contains(&t(node, "command")) {
                problems.push(format!("{here}: no command \"{}\"", t(node, "command")));
            }
        }
        _ => problems.push(format!("{here}: an unknown node")),
    }
}

/// What a model would answer to anything: a turn that calls every tool the request offers (its
/// arguments made from the tool's schema) until the conversation has their results, then a text.
fn any_model(request: &VariantMap) -> Variant {
    let request = Variant::Map(request.clone());
    let tools = request.get("tools").to_list();
    let answered = request
        .get("messages")
        .to_list()
        .iter()
        .any(|m| m.to_map().contains_key("results"));
    let mut reply = params([
        ("model", vtext("test-model")),
        ("inputTokens", Variant::Int(12)),
        ("outputTokens", Variant::Int(7)),
        ("raw", vtext("[]")),
    ]);
    if tools.is_empty() || answered {
        reply.insert("text".into(), vtext("Nic więcej do zrobienia."));
        reply.insert("stopReason".into(), vtext("end_turn"));
        return Variant::Map(reply);
    }
    let mut calls: Vec<Variant> = Vec::new();
    for tool in &tools {
        let mut input = VariantMap::new();
        for key in tool.get("input").get("properties").to_map().keys() {
            input.insert(
                key.clone(),
                vtext(if key == "due" {
                    "2026-11-20"
                } else {
                    "Kupić mleko"
                }),
            );
        }
        calls.push(vmap([
            ("id", vtext(format!("call-{}", calls.len() + 1))),
            ("name", tool.get("name")),
            ("input", Variant::Map(input)),
        ]));
    }
    reply.insert("text".into(), vtext(""));
    reply.insert("stopReason".into(), vtext("tool_use"));
    reply.insert("toolCalls".into(), Variant::List(calls));
    Variant::Map(reply)
}

struct Timer {
    extension: String,
    seconds: i64,
    label: String,
    message: String,
}

struct HookRun {
    extension: String,
    event: String,
    result: CallResult,
}

/// What a call came to, with every question it asked on the way (AI requests: kind "ai").
struct Outcome {
    result: CallResult,
    questions: Vec<Variant>,
}

impl Outcome {
    fn message(&self) -> String {
        self.result.value.to_qstring()
    }
}

type Model<'a> = Option<&'a dyn Fn(&VariantMap) -> Variant>;

struct Samples {
    nb: Nb,
    /// The extension pages, by id.
    pages: RefCell<BTreeMap<String, PageExtension>>,
    /// print / brulion.log, "extension: text".
    printed: Rc<RefCell<Vec<String>>>,
    timers: Rc<RefCell<Vec<Timer>>>,
    /// The paths extensions wrote, in order.
    written: Rc<RefCell<Vec<String>>>,
    /// Every hook the test fired, with its result.
    hooks: RefCell<Vec<HookRun>>,
    /// Of the last `view` call.
    view_problems: RefCell<Vec<String>>,
}

/// A fresh notebook — the sample notes and the extension pages — and an engine with every
/// extension page loaded. The time limit is a wall clock a stalled CI runner can run out in a
/// call that takes a millisecond: roomy here, as none of these tests is about it.
fn open(language: &str) -> Samples {
    open_with(language, &[])
}

fn open_with(language: &str, extra_notes: &[(&str, &str)]) -> Samples {
    let (s, errors) = try_open(language, extra_notes);
    assert!(errors.is_empty(), "{errors}");
    s
}

fn try_open(language: &str, extra_notes: &[(&str, &str)]) -> (Samples, String) {
    let mut files: BTreeMap<String, String> = extra_notes
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect();
    for (file, text) in files_under(&samples_dir().join("notebook")) {
        files.insert(file, text);
    }
    for (file, text) in files_under(&samples_dir().join("extensions")) {
        files.insert(format!("{FOLDER}/{file}"), text);
    }
    // Link check's scan stops after a second of os.clock(), a wall clock as well: one a stalled
    // runner can run out on these 28 pages too. Its tests of that budget set their own.
    let link_check = files
        .get_mut(&format!("{FOLDER}/Link check.md"))
        .expect("the Link check page");
    assert!(
        link_check.contains(LINK_CHECK_BUDGET),
        "Link check: no {LINK_CHECK_BUDGET}"
    );
    *link_check = link_check.replace(LINK_CHECK_BUDGET, ROOMY_LINK_CHECK_BUDGET);
    let list: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let nb = Nb::open(
        &list,
        Options {
            now: Some(Rc::new(|| date(2026, 11, 14).at(10, 30, 0, 0))),
            language: language.into(),
            ui_language: language.into(),
            update_index: true,
            ..Options::default()
        },
    );
    let printed: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let timers: Rc<RefCell<Vec<Timer>>> = Rc::new(RefCell::new(Vec::new()));
    let written: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let mut host = nb.host.borrow_mut();
        let sink = printed.clone();
        host.on_log = Some(Box::new(move |extension, text| {
            sink.borrow_mut().push(format!("{extension}: {text}"));
        }));
        let sink = timers.clone();
        host.on_extension_timer = Some(Box::new(move |extension, spec| {
            sink.borrow_mut().push(Timer {
                extension: extension.to_string(),
                seconds: spec.seconds,
                label: spec.label.clone(),
                message: spec.message.clone(),
            });
        }));
        let sink = written.clone();
        host.on_written = Some(Box::new(move |_extension, path| {
            sink.borrow_mut().push(path.to_string());
        }));
    }
    let samples = Samples {
        nb,
        pages: RefCell::new(BTreeMap::new()),
        printed,
        timers,
        written,
        hooks: RefCell::new(Vec::new()),
        view_problems: RefCell::new(Vec::new()),
    };
    let mut pages: Vec<String> = Vec::new();
    samples.nb.index.borrow().for_each_note(|path, note| {
        if is_extension_page(note) {
            pages.push(path.to_string());
        }
    });
    pages.sort();
    let mut errors: Vec<String> = Vec::new();
    for path in &pages {
        let r = samples.load_page(path);
        if !r.ok() {
            errors.push(format!("{path}: {}", r.error));
        }
    }
    (samples, errors.join("\n"))
}

impl Samples {
    fn disk(&self, path: &str) -> String {
        let text = self.nb.on_disk(path);
        if text == "<missing>" {
            String::new()
        } else {
            text
        }
    }

    /// The 0-based line of `path` that holds `needle`, `None` when none does.
    fn line_of(&self, path: &str, needle: &str) -> Option<usize> {
        self.disk(path).split('\n').position(|l| l.contains(needle))
    }

    /// The line of `path` that holds `needle`, "" when none does.
    fn line_with(&self, path: &str, needle: &str) -> String {
        self.line_of(path, needle)
            .map(|i| self.nb.line_of(path, i))
            .unwrap_or_default()
    }

    /// Loads (or loads again) the extension page at `path` as the app does once it is approved.
    fn load_page(&self, path: &str) -> CallResult {
        let page = {
            let index = self.nb.index.borrow();
            let Some(note) = index.note(path) else {
                return fail(&format!("{path} is no extension page"));
            };
            if !is_extension_page(note) {
                return fail(&format!("{path} is no extension page"));
            }
            let content = index.content(path).unwrap_or_else(|| "".into());
            read_page_extension(path, note, &content)
        };
        if !page.problems.is_empty() {
            return fail(&format!("{path}: {}", page.problems.join("; ")));
        }
        let extension = page.extension();
        self.pages.borrow_mut().insert(page.id.clone(), page);
        self.nb.engine.load(&extension)
    }

    /// Answers what a call waits for until it ends: the questions with `answers` in order (a text
    /// for `brulion.ask` and `brulion.choose`, a map for `brulion.form`, null to cancel; none
    /// left: cancelled), `brulion.ai` with `model` (none: the provider's error).
    fn drive(&self, mut r: CallResult, mut answers: Vec<Variant>, model: Model) -> Outcome {
        let mut questions: Vec<Variant> = Vec::new();
        let mut turns = 0;
        while r.status == Status::Suspended && turns < 200 {
            let question = r.value.clone();
            questions.push(question.clone());
            let kind = t(&question, "kind");
            let answer = if kind == "ai" {
                match model {
                    Some(m) => m(&question.get("request").to_map()),
                    None => vmap([("error", vtext("no API key is set (Settings → AI)"))]),
                }
            } else if !answers.is_empty() {
                answers.remove(0)
            } else if kind == "ask" {
                vtext("") // cancelled
            } else {
                Variant::Null
            };
            r = self.nb.engine.resume_call(r.call, &answer);
            turns += 1;
        }
        Outcome {
            result: r,
            questions,
        }
    }

    /// A command from the palette: `page` is the page on screen ("" = none), `line` the caret's
    /// line there (a command with `block = true`; -1: none).
    fn command_with(
        &self,
        extension: &str,
        name: &str,
        page: &str,
        line: i64,
        answers: Vec<Variant>,
        model: Model,
    ) -> Outcome {
        let path = if page.is_empty() {
            String::new()
        } else {
            self.nb.host.borrow().path_of(page)
        };
        let mut ctx = params([
            (
                "page",
                vtext(if path.is_empty() {
                    String::new()
                } else {
                    brulion_util::paths::page_title(&path).to_string()
                }),
            ),
            ("selection", vtext("")),
        ]);
        if !path.is_empty() && line >= 0 {
            let block = self.nb.host.borrow().block_at(&path, line as usize);
            if !block.is_empty() {
                ctx.insert("block".into(), Variant::Map(block));
            }
        }
        let r = self.nb.engine.run_command(extension, name, &ctx);
        self.drive(r, answers, model)
    }

    fn command(&self, extension: &str, name: &str) -> Outcome {
        self.command_with(extension, name, "", -1, Vec::new(), None)
    }

    fn command_on(&self, extension: &str, name: &str, page: &str, line: Option<usize>) -> Outcome {
        self.command_with(
            extension,
            name,
            page,
            line.map_or(-1, |l| l as i64),
            Vec::new(),
            None,
        )
    }

    fn command_answered(&self, extension: &str, name: &str, answers: Vec<Variant>) -> Outcome {
        self.command_with(extension, name, "", -1, answers, None)
    }

    /// A view drawn, as the app draws it: a view never waits, and its tree is checked against the
    /// documentation (`view_problems`).
    fn view_with(&self, extension: &str, name: &str, params: &VariantMap) -> CallResult {
        self.view_problems.borrow_mut().clear();
        let r = self.nb.engine.render(extension, name, params);
        if r.status == Status::Suspended {
            self.nb.engine.cancel_call(r.call);
            return fail("the view waits for a question or for AI");
        }
        if !r.ok() {
            return r;
        }
        let mut views: Vec<String> = Vec::new();
        let mut commands: Vec<String> = Vec::new();
        let mut info: Option<ViewInfo> = None;
        for v in self.nb.engine.views() {
            if v.extension != extension {
                continue;
            }
            views.push(v.name.clone());
            if v.name == name {
                info = Some(v);
            }
        }
        for c in self.nb.engine.commands() {
            if c.extension == extension {
                commands.push(c.name);
            }
        }
        let info = info.unwrap_or(ViewInfo {
            extension: extension.into(),
            name: name.into(),
            actions: Vec::new(),
            label: String::new(),
            icon: String::new(),
            panel: String::new(),
        });
        check_node(
            &r.value,
            &info,
            &views,
            &commands,
            false,
            name,
            &mut self.view_problems.borrow_mut(),
        );
        r
    }

    fn view(&self, extension: &str, name: &str) -> CallResult {
        self.view_with(extension, name, &VariantMap::new())
    }

    fn assert_view_ok(&self, r: &CallResult) {
        assert!(r.ok(), "{}", r.error);
        assert!(
            self.view_problems.borrow().is_empty(),
            "{}",
            self.view_problems.borrow().join("; ")
        );
    }

    fn act(&self, extension: &str, name: &str, action: &str, args: &VariantMap) -> Outcome {
        let r = self.nb.engine.act(extension, name, action, args);
        self.drive(r, Vec::new(), None)
    }

    /// Taps the control `node` of a drawn view (a button, a checkbox; a stepper with its new value).
    fn tap(&self, extension: &str, name: &str, node: &Variant, value: f64) -> Outcome {
        let mut args = node.get("args").to_map();
        if t(node, "type") == "stepper" {
            args.insert("value".into(), Variant::Double(value));
        }
        self.act(extension, name, &t(node, "action"), &args)
    }

    fn tap0(&self, extension: &str, name: &str, node: &Variant) -> Outcome {
        self.tap(extension, name, node, 0.0)
    }

    fn fire(&self, event: &str, arg: &VariantMap) {
        for h in self.nb.engine.hooks(event) {
            let r = self.nb.engine.run_hook(h.id, arg);
            let out = self.drive(r, Vec::new(), Some(&any_model));
            self.hooks.borrow_mut().push(HookRun {
                extension: h.extension,
                event: event.to_string(),
                result: out.result,
            });
        }
    }

    /// The user's editor saves `path`: the file, the index, then the hooks as the app runs them —
    /// "save" for the page and "change" with the pages changed. What extensions write in their
    /// hooks does not come back as another "change".
    fn user_saves(&self, path: &str, content: &str) {
        self.nb.write_outside(path, content);
        let title = brulion_util::paths::page_title(path).to_string();
        self.fire(
            "save",
            &params([("page", vtext(&title)), ("path", vtext(path))]),
        );
        self.fire(
            "change",
            &params([("pages", Variant::StringList(vec![title]))]),
        );
    }

    /// Notes change behind the app (a sync): the file and the index, "change" hooks only.
    fn sync_brings(&self, path: &str, content: &str) {
        assert!(self.nb.vault.borrow_mut().write_text(
            path,
            content,
            brulion_vault::ChangeSource::External
        ));
        self.nb.index.borrow_mut().update(path, content);
        let title = brulion_util::paths::page_title(path).to_string();
        self.fire(
            "change",
            &params([("pages", Variant::StringList(vec![title]))]),
        );
    }
}

fn fail(error: &str) -> CallResult {
    CallResult {
        status: Status::Error,
        value: Variant::Null,
        error: error.into(),
        call: 0,
    }
}

/// The first control of `tree` of `kind` whose label (or action) is `what`.
fn control(tree: &Variant, kind: &str, what: &str) -> Variant {
    nodes_of(tree, kind)
        .into_iter()
        .find(|n| t(n, "label") == what || t(n, "action") == what)
        .unwrap_or(Variant::Null)
}

/// The rows of the view (`brulion.ui.row`) that have a text or a link saying `what`.
fn rows_with(tree: &Variant, what: &str) -> Vec<Variant> {
    nodes_of(tree, "row")
        .into_iter()
        .filter(|row| {
            texts_of(row, "text").join("\n").contains(what)
                || texts_of(row, "link").iter().any(|l| l == what)
        })
        .collect()
}

fn gaps(values: &[Option<i64>]) -> Vec<Option<f64>> {
    values.iter().map(|v| v.map(|n| n as f64)).collect()
}

// ---- all of them -----------------------------------------------------------------------------

#[test]
fn they_load_as_pages() {
    // The page's properties, in Polish or English, give its id and permissions; its ```luau blocks
    // register what the palette offers.
    // (id, title, permissions, commands, views, actions, hooks)
    let none: Vec<&str> = Vec::new();
    let write = vec!["write"];
    let rows: Vec<(
        &str,
        &str,
        Vec<&str>,
        Vec<&str>,
        Vec<&str>,
        Vec<&str>,
        Vec<&str>,
    )> = vec![
        (
            "licznik-slow",
            "Licznik słów",
            none.clone(),
            vec!["policz", "policz-blok", "ranking"],
            vec!["statystyki"],
            none.clone(),
            none.clone(),
        ),
        (
            "przeglad-zadan",
            "Przegląd zadań",
            write.clone(),
            vec!["na-dzis", "termin"],
            vec!["przeglad"],
            vec!["horyzont", "przesun", "zrobione"],
            none.clone(),
        ),
        (
            "nastroj",
            "Nastrój",
            write.clone(),
            vec!["zapisz"],
            vec!["wykres"],
            none.clone(),
            none.clone(),
        ),
        (
            "wydatki",
            "Wydatki",
            write.clone(),
            vec!["dodaj"],
            vec!["miesiac"],
            none.clone(),
            none.clone(),
        ),
        (
            "indeks-projektow",
            "Indeks projektów",
            write.clone(),
            vec!["odswiez"],
            none.clone(),
            none.clone(),
            vec!["change", "save"],
        ),
        (
            "pomodoro",
            "Pomodoro",
            write.clone(),
            vec!["break", "start", "start-here"],
            vec!["today"],
            none.clone(),
            vec!["timer"],
        ),
        (
            "quick-entries",
            "Quick entries",
            write.clone(),
            vec!["new"],
            vec!["list"],
            none.clone(),
            none.clone(),
        ),
        (
            "fiszki-proste",
            "Fiszki proste",
            write.clone(),
            vec!["dodaj"],
            vec!["powtorka"],
            vec!["ocen"],
            none.clone(),
        ),
        (
            "link-check",
            "Link check",
            none.clone(),
            vec!["report"],
            vec!["broken"],
            none.clone(),
            none.clone(),
        ),
        (
            "action-items",
            "Action items",
            vec!["ai", "write"],
            vec!["extract"],
            none.clone(),
            none.clone(),
            none.clone(),
        ),
        // The code the others share (brulion.require): an extension with nothing of its own to offer.
        (
            "wspolne-funkcje",
            "Wspólne funkcje",
            none.clone(),
            none.clone(),
            none.clone(),
            none.clone(),
            none.clone(),
        ),
    ];
    let s = open("pl");
    for (id, title, permissions, commands, views, actions, hooks) in rows {
        let pages = s.pages.borrow();
        let page = pages
            .get(id)
            .unwrap_or_else(|| panic!("{id}: {:?}", pages.keys().collect::<Vec<_>>()));
        assert_eq!(page.title, title, "{id}");
        assert_eq!(page.path, format!("{FOLDER}/{title}.md"), "{id}");
        assert_eq!(page.permissions, permissions, "{id}");
        assert!(!page.description.is_empty(), "{id}");
        assert!(page.blocks >= 2, "{id}"); // prose between the blocks: literate code
        assert!(s.nb.engine.is_loaded(id), "{id}");
        let mut found_commands: Vec<String> = Vec::new();
        let mut found_views: Vec<String> = Vec::new();
        let mut found_actions: Vec<String> = Vec::new();
        for c in s.nb.engine.commands() {
            if c.extension != id {
                continue;
            }
            assert_ne!(c.label, c.name, "{}", c.name); // the palette shows a label
            found_commands.push(c.name);
        }
        for v in s.nb.engine.views() {
            if v.extension != id {
                continue;
            }
            assert!(!v.label.is_empty() && !v.icon.is_empty(), "{}", v.name);
            found_views.push(v.name);
            found_actions.extend(v.actions);
        }
        let mut found_hooks: Vec<String> =
            s.nb.engine
                .hooks("")
                .into_iter()
                .filter(|h| h.extension == id)
                .map(|h| h.event)
                .collect();
        found_hooks.sort();
        assert_eq!(found_commands, commands, "{id}");
        assert_eq!(found_views, views, "{id}");
        assert_eq!(found_actions, actions, "{id}");
        assert_eq!(found_hooks, hooks, "{id}");
        assert!(
            s.printed.borrow().is_empty(),
            "{}",
            s.printed.borrow().join("\n")
        ); // loading is silent
        assert!(
            s.written.borrow().is_empty(),
            "{}",
            s.written.borrow().join("\n")
        ); // and writes nothing
    }
}

// Whatever the palette offers runs to its end with a user who answers every question, in a Polish
// and in an English app: every command (on a page; with a task under the caret), every view and
// every control it shows, every hook.
#[test]
fn everything_runs_in_both_languages() {
    for language in ["pl", "en"] {
        let s = open(language);
        let (mut commands, mut views, mut taps) = (0, 0, 0);
        for c in s.nb.engine.commands() {
            let line = if c.needs_block {
                s.line_of("Dom.md", "Zapłacić czynsz")
            } else {
                None
            };
            // The answers a user may give: a text; the first option; a form as shown, a step up.
            let mut ctx = params([("page", vtext("Dom")), ("selection", vtext(""))]);
            if let Some(line) = line {
                ctx.insert(
                    "block".into(),
                    Variant::Map(s.nb.host.borrow().block_at("Dom.md", line)),
                );
            }
            let mut r = s.nb.engine.run_command(&c.extension, &c.name, &ctx);
            let mut turns = 0;
            while r.status == Status::Suspended && turns < 60 {
                let question = r.value.clone();
                let kind = t(&question, "kind");
                let answer = match kind.as_str() {
                    "ai" => any_model(&question.get("request").to_map()),
                    "ask" => vtext("Kawa i ciastko"),
                    "choose" => vtext(
                        question
                            .get("options")
                            .to_string_list()
                            .first()
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    "form" => {
                        let mut values = VariantMap::new();
                        for f in question.get("fields").to_list() {
                            let step = if f.to_map().contains_key("step") {
                                f.get("step").to_f64()
                            } else {
                                1.0
                            };
                            values.insert(
                                t(&f, "key"),
                                Variant::Double(f.get("value").to_f64() + step),
                            );
                        }
                        Variant::Map(values)
                    }
                    _ => Variant::Null,
                };
                r = s.nb.engine.resume_call(r.call, &answer);
                turns += 1;
            }
            assert!(r.ok(), "{}/{}: {}", c.extension, c.name, r.error);
            commands += 1;
        }
        // A view as the app shows it: drawn, then one tap on each kind of control it has (an
        // action by its name), drawn again after each tap — a control of the tree before may be
        // stale. "" when all of it worked.
        let mut exercise = |v: &ViewInfo, view_params: &VariantMap| -> String {
            let mut r = s.view_with(&v.extension, &v.name, view_params);
            let mut tapped: Vec<String> = Vec::new();
            loop {
                if !r.ok() {
                    return r.error;
                }
                if !s.view_problems.borrow().is_empty() {
                    return s.view_problems.borrow().join("; ");
                }
                let node = nodes_of(&r.value, "").into_iter().find(|candidate| {
                    let action = t(candidate, "action");
                    !action.is_empty() && !tapped.contains(&action)
                });
                let Some(node) = node else {
                    return String::new();
                };
                let action = t(&node, "action");
                tapped.push(action.clone());
                let out = s.tap(
                    &v.extension,
                    &v.name,
                    &node,
                    node.get("value").to_f64() + 1.0,
                );
                if !out.result.ok() {
                    return format!("{action}: {}", out.result.error);
                }
                taps += 1;
                r = s.view_with(&v.extension, &v.name, view_params);
            }
        };
        for v in s.nb.engine.views() {
            let mut failure = exercise(&v, &VariantMap::new());
            assert!(failure.is_empty(), "{}/{}: {failure}", v.extension, v.name);
            // And where its brulion.ui.open nodes lead: this view (or another) with their params.
            let r = s.view(&v.extension, &v.name);
            for node in nodes_of(&r.value, "open") {
                let target = t(&node, "view");
                let opened =
                    s.nb.engine
                        .views()
                        .into_iter()
                        .find(|other| other.extension == v.extension && other.name == target)
                        .unwrap_or_else(|| v.clone());
                failure = exercise(&opened, &node.get("params").to_map());
                assert!(
                    failure.is_empty(),
                    "{}/{} opened: {failure}",
                    v.extension,
                    opened.name
                );
            }
            views += 1;
        }
        s.user_saves(
            "Dom.md",
            &format!("{}- [ ] Podlać kwiaty\n", s.disk("Dom.md")),
        );
        for h in s.hooks.borrow().iter() {
            assert!(
                h.result.ok(),
                "{}, {}: {}",
                h.extension,
                h.event,
                h.result.error
            );
        }
        assert_eq!(commands, 15, "{language}");
        assert_eq!(views, 8, "{language}");
        assert_eq!(taps, 4, "{language}"); // three actions of the task review, a card's grade behind "Pokaż odpowiedź"
        assert_eq!(s.hooks.borrow().len(), 2, "{language}");
    }
}

// ---- Licznik słów: only reads ------------------------------------------------------------------

#[test]
fn word_count() {
    let s = open("pl");
    let id = "licznik-slow";
    // A page: its text without the properties, Polish letters counted as characters, the message
    // in Polish plural forms.
    let mut out = s.command_on(id, "policz", "Lalka", None);
    assert!(out.result.ok(), "{}", out.result.error);
    let lalka = s.disk("Lalka.md");
    let body = lalka.splitn(3, "---\n").nth(2).unwrap_or("");
    assert_eq!(body.chars().count(), 133);
    assert_eq!(
        out.message(),
        "„Lalka”: 19 słów, 133 znaki, ok. 1 min czytania"
    );
    // No page on screen (the journal's stream, a view).
    assert_eq!(s.command(id, "policz").message(), "Otwórz najpierw stronę.");

    // The block under the caret, alone and with what is under it.
    out = s.command_on(
        id,
        "policz-blok",
        "Dom",
        s.line_of("Dom.md", "Żółw je sałatę"),
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        out.message(),
        "Blok: 6 słów, 33 znaki, ok. 1 min czytania; z podpunktami: 13 słów"
    );
    out = s.command_on(
        id,
        "policz-blok",
        "Dom",
        s.line_of("Dom.md", "szczegół pierwszy"),
    );
    assert_eq!(
        out.message(),
        "Blok: 2 słowa, 17 znaków, ok. 1 min czytania"
    );
    // The caret on a line that is no block (the frontmatter's closing line).
    assert_eq!(
        s.command_on(id, "policz-blok", "Dom", Some(3)).message(),
        "Ustaw kursor w bloku."
    );

    // The ranking: ten lines in the console, the longest page first; the message counts all.
    s.printed.borrow_mut().clear();
    out = s.command(id, "ranking");
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(s.printed.borrow().len(), 10);
    let line =
        regex::Regex::new(r"^licznik-slow: (\d+)\. (.+): (\d+) (słowo|słowa|słów)$").unwrap();
    let mut previous = i64::MAX;
    for (i, printed) in s.printed.borrow().iter().enumerate() {
        let m = line
            .captures(printed)
            .unwrap_or_else(|| panic!("{printed}"));
        assert_eq!(m[1].parse::<usize>().unwrap(), i + 1);
        let words: i64 = m[3].parse().unwrap();
        assert!(words <= previous);
        previous = words;
    }
    // (The words of every page are counted, these extensions' own pages too: whatever the sum.)
    let summary = regex::Regex::new(
        r"^28 stron, razem \d+ (słowo|słowa|słów)\. Ranking jest w konsoli Luau\.$",
    )
    .unwrap();
    assert!(summary.is_match(&out.message()), "{}", out.message());

    // The view: the same ranking as a table of four columns, a link to the longest page.
    let r = s.view(id, "statystyki");
    s.assert_view_ok(&r);
    let table = at(&nodes_of(&r.value, "table"), 0);
    assert_eq!(
        table.get("columns").to_string_list(),
        vec!["Nr", "Strona", "Słowa", "Znaki"]
    );
    let rows = table.get("rows").to_list();
    assert_eq!(rows.len(), 15);
    assert_eq!(rows[0].to_string_list()[0], "1.");
    assert_eq!(
        texts_of(&r.value, "link"),
        vec![rows[0].to_string_list()[1].clone()]
    );
    assert_eq!(t(&at(&nodes_of(&r.value, "run"), 0), "command"), "ranking");

    // It has no permission: its `brulion` cannot write, whatever the code.
    let denied =
        s.nb.engine
            .evaluate(id, "brulion.write(\"Lalka\", \"\")", "proba");
    assert_eq!(denied.status, Status::Error);
    assert!(
        denied
            .error
            .contains("brulion.write: permission denied: write"),
        "{}",
        denied.error
    );
    assert!(s.written.borrow().is_empty());
}

// ---- Przegląd zadań: a view that changes tasks -------------------------------------------------

#[test]
fn task_review() {
    let s = open("pl");
    let (id, name) = ("przeglad-zadan", "przeglad");
    let mut r = s.view(id, name);
    s.assert_view_ok(&r);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Zaległe (2)", "Na dziś (1)", "Najbliższe dni: 7 (2)"]
    );
    // The overdue ones oldest first, each a row: checkbox, text without its dates, date, page.
    let rows = nodes_of(&r.value, "row");
    assert_eq!(rows.len(), 6);
    assert_eq!(
        texts_of(&rows[0], "text"),
        vec!["Zapłacić czynsz ⏫", "2026-11-10"]
    );
    assert_eq!(texts_of(&rows[0], "link"), vec!["Dom"]);
    assert_eq!(
        texts_of(&rows[1], "text"),
        vec!["Odpisać na maile", "2026-11-12"]
    );
    assert_eq!(texts_of(&rows[2], "text")[0], "Wymienić żarówkę w łazience");
    assert_eq!(texts_of(&rows[3], "text")[0], "Pomalować pokój");
    assert_eq!(texts_of(&rows[4], "text")[0], "Raport kwartalny 🔼");

    // The checkbox: the task is done in its note, with today's date.
    let mut out = s.tap0(id, name, &control(&rows[0], "check", "zrobione"));
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        s.line_with("Dom.md", "czynsz"),
        "- [x] Zapłacić czynsz 📅 2026-11-10 ⏫ ✅ 2026-11-14"
    );
    // "+7 dni": a week from today, the rest of the line as it was.
    out = s.tap0(id, name, &control(&rows[1], "button", "+7 dni"));
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Nowy termin: 2026-11-21");
    assert_eq!(
        s.line_with("Praca.md", "maile"),
        "- [ ] Odpisać na maile 📅 2026-11-21"
    );
    r = s.view(id, name);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Na dziś (1)", "Najbliższe dni: 7 (3)"]
    );

    // A line that changed since the view was drawn (the editor, a sync): the tap is refused,
    // nothing is overwritten.
    let stale_check = control(
        &at(&rows_with(&r.value, "Wymienić żarówkę"), 0),
        "check",
        "zrobione",
    );
    assert!(!stale_check.to_map().is_empty());
    let dom = s
        .disk("Dom.md")
        .replace("Wymienić żarówkę w łazience", "Wymienić żarówkę w kuchni");
    s.user_saves("Dom.md", &dom);
    out = s.tap0(id, name, &stale_check);
    assert_eq!(out.result.status, Status::Error);
    assert!(
        out.result.error.contains("brulion.replaceBlock: stale:"),
        "{}",
        out.result.error
    );
    assert!(
        out.result.error.starts_with("Przegląd zadań:"),
        "{}",
        out.result.error
    );
    assert_eq!(s.disk("Dom.md"), dom);

    // The stepper keeps how far ahead the view looks (a variable of the script), within 1 … 60.
    let stepper = at(&nodes_of(&r.value, "stepper"), 0);
    assert_eq!(stepper.get("value").to_i64(), 7);
    assert!(s.tap(id, name, &stepper, 3.0).result.ok());
    r = s.view(id, name);
    assert_eq!(texts_of(&r.value, "heading"), vec!["Na dziś (1)"]);
    assert_eq!(
        at(&nodes_of(&r.value, "stepper"), 0).get("value").to_i64(),
        3
    );
    assert!(s.tap(id, name, &stepper, 100.0).result.ok());
    r = s.view(id, name);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Na dziś (1)", "Najbliższe dni: 60 (4)"]
    );
    assert!(
        s.view_problems.borrow().is_empty(),
        "{}",
        s.view_problems.borrow().join("; ")
    );
}

#[test]
fn overdue_tasks_moved_to_today() {
    let s = open("pl");
    let id = "przeglad-zadan";
    // "Zostaw" (and a closed dialog) changes nothing.
    let mut out = s.command_answered(id, "na-dzis", vec![vtext("Zostaw")]);
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(out.result.value.is_null());
    assert_eq!(out.questions.len(), 1);
    assert_eq!(
        t(&out.questions[0], "prompt"),
        "Przesunąć zaległe zadania (2) na dziś?"
    );
    assert!(s.written.borrow().is_empty());
    out = s.command_answered(id, "na-dzis", vec![Variant::Null]);
    assert!(out.result.ok() && s.written.borrow().is_empty());

    // "Przesuń": every overdue task is due today, the other fields of its line untouched.
    out = s.command_answered(id, "na-dzis", vec![vtext("Przesuń")]);
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Przesunięte na dziś: 2");
    assert_eq!(
        s.line_with("Dom.md", "czynsz"),
        "- [ ] Zapłacić czynsz 📅 2026-11-14 ⏫"
    );
    assert_eq!(
        s.line_with("Praca.md", "maile"),
        "- [ ] Odpisać na maile 📅 2026-11-14"
    );
    assert_eq!(*s.written.borrow(), vec!["Dom.md", "Praca.md"]);
    // Nothing is overdue now.
    assert_eq!(
        s.command(id, "na-dzis").message(),
        "Nie ma zaległych zadań."
    );
}

#[test]
fn due_date_of_the_task_under_the_caret() {
    // (name, page, needle, answer ("" = cancelled), the message, the line then)
    let rows = [
        (
            "tomorrow",
            "Zakupy",
            "mleko",
            "Jutro",
            "Termin: 2026-11-15",
            "- [ ] mleko 📅 2026-11-15",
        ),
        (
            "today, with diacritics",
            "Zakupy",
            "mleko",
            "dziś",
            "Termin: 2026-11-14",
            "- [ ] mleko 📅 2026-11-14",
        ),
        (
            "days",
            "Zakupy",
            "chleb",
            "+3",
            "Termin: 2026-11-17",
            "- [ ] chleb żytni 📅 2026-11-17",
        ),
        (
            "a date replaces the date",
            "Dom",
            "czynsz",
            "2026-12-24",
            "Termin: 2026-12-24",
            "- [ ] Zapłacić czynsz 📅 2026-12-24 ⏫",
        ),
        (
            "over the year's end",
            "Dom",
            "czynsz",
            "60",
            "Termin: 2027-01-13",
            "- [ ] Zapłacić czynsz 📅 2027-01-13 ⏫",
        ),
        (
            "no such day",
            "Dom",
            "czynsz",
            "2026-02-30",
            "Nie rozumiem terminu „2026-02-30”.",
            "- [ ] Zapłacić czynsz 📅 2026-11-10 ⏫",
        ),
        (
            "words",
            "Dom",
            "czynsz",
            "kiedyś",
            "Nie rozumiem terminu „kiedyś”.",
            "- [ ] Zapłacić czynsz 📅 2026-11-10 ⏫",
        ),
        (
            "cancelled",
            "Dom",
            "czynsz",
            "",
            "",
            "- [ ] Zapłacić czynsz 📅 2026-11-10 ⏫",
        ),
        (
            "not a task",
            "Dom",
            "Żółw je sałatę",
            "jutro",
            "Ustaw kursor w zadaniu.",
            "- Żółw je sałatę w ogrodzie #pomysł",
        ),
    ];
    for (name, page, needle, answer, message, line) in rows {
        let s = open("pl");
        let path = format!("{page}.md");
        let out = s.command_with(
            "przeglad-zadan",
            "termin",
            page,
            s.line_of(&path, needle).map_or(-1, |l| l as i64),
            vec![vtext(answer)],
            None,
        );
        assert!(out.result.ok(), "{name}: {}", out.result.error);
        assert_eq!(out.message(), message, "{name}");
        assert_eq!(s.line_with(&path, needle), line, "{name}");
    }
}

// ---- Nastrój: a form, properties, a chart with gaps --------------------------------------------

#[test]
fn mood() {
    let s = open("pl");
    let id = "nastroj";
    let mut r = s.view(id, "wykres");
    s.assert_view_ok(&r);
    assert_eq!(
        texts_of(&r.value, "text"),
        vec!["Ostatnie 14 dni: nastrój 3,5, energia 3,5 (dni z wpisem: 6)."]
    );
    // Two weeks of days; a day without an entry is a gap; of two entries of a day the last counts.
    let mut chart = at(&nodes_of(&r.value, "chart"), 0);
    let labels = chart.get("labels").to_string_list();
    assert_eq!(labels.len(), 14);
    assert_eq!(labels[0], "11-01");
    assert_eq!(labels[13], "11-14");
    assert_eq!(
        series_values(&chart, 0),
        gaps(&[
            None,
            None,
            Some(2),
            None,
            Some(3),
            None,
            None,
            Some(5),
            None,
            Some(4),
            None,
            Some(4),
            Some(3),
            None
        ])
    );
    assert_eq!(
        series_values(&chart, 1),
        gaps(&[
            None,
            None,
            Some(2),
            None,
            Some(4),
            None,
            None,
            Some(4),
            None,
            Some(3),
            None,
            Some(5),
            Some(3),
            None
        ])
    );
    // Averages by weekday, Monday first, numbers as a Polish notebook writes them.
    let rows = at(&nodes_of(&r.value, "table"), 0).get("rows").to_list();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].to_string_list(), vec!["2", "wtorek", "3", "2,5"]);
    assert_eq!(
        rows[1].to_string_list(),
        vec!["2", "czwartek", "3,5", "4,5"]
    );
    assert_eq!(rows[2].to_string_list(), vec!["1", "piątek", "3", "3"]);
    assert_eq!(rows[3].to_string_list(), vec!["1", "niedziela", "5", "4"]);

    // The command: the form's numbers are rounded into 1 … 5 and written as the block's
    // properties, the note in its text.
    let before = s.disk(JOURNAL);
    let mut out = s.command_answered(
        id,
        "zapisz",
        vec![
            vmap([
                ("nastroj", Variant::Double(4.4)),
                ("energia", Variant::Int(9)),
            ]),
            vtext("po bieganiu"),
        ],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Zapisano: nastrój 4/5, energia 5/5");
    assert_eq!(out.questions.len(), 2);
    assert_eq!(t(&out.questions[0], "kind"), "form");
    assert_eq!(out.questions[0].get("fields").to_list().len(), 2);
    assert_eq!(
        s.disk(JOURNAL),
        format!("{before}- Samopoczucie: po bieganiu #nastrój\n  nastroj:: 4\n  energia:: 5\n")
    );
    // The view reads it back from the note.
    r = s.view(id, "wykres");
    chart = at(&nodes_of(&r.value, "chart"), 0);
    assert_eq!(series_values(&chart, 0).last(), Some(&Some(4.0)));
    assert_eq!(series_values(&chart, 1).last(), Some(&Some(5.0)));
    assert!(texts_of(&r.value, "text")[0].contains("(dni z wpisem: 7)"));

    // Without a note (the question cancelled); and the form cancelled: nothing at all.
    out = s.command_answered(
        id,
        "zapisz",
        vec![vmap([
            ("nastroj", Variant::Int(1)),
            ("energia", Variant::Int(2)),
        ])],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(
        s.disk(JOURNAL)
            .ends_with("- Samopoczucie #nastrój\n  nastroj:: 1\n  energia:: 2\n")
    );
    let after = s.disk(JOURNAL);
    out = s.command_answered(id, "zapisz", vec![Variant::Null]);
    assert!(out.result.ok() && out.result.value.is_null());
    assert_eq!(s.disk(JOURNAL), after);
}

// ---- Wydatki: numbers, months, two languages --------------------------------------------------

#[test]
fn expenses() {
    let s = open("pl");
    let (id, name) = ("wydatki", "miesiac");
    let mut r = s.view(id, name);
    s.assert_view_ok(&r);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Wydatki: listopad 2026"]
    );
    // "12,50", "1 250", "8.90", either tag; a line without an amount is no expense.
    assert_eq!(texts_of(&r.value, "text"), vec!["Razem: 1361,4 zł"]);
    let mut rows = at(&nodes_of(&r.value, "table"), 0).get("rows").to_list();
    assert_eq!(rows.len(), 4);
    assert_eq!(
        rows[0].to_string_list(),
        vec!["92%", "mieszkanie", "1250 zł", "1"]
    );
    assert_eq!(
        rows[1].to_string_list(),
        vec!["5%", "jedzenie", "66,4 zł", "3"]
    );
    assert_eq!(
        rows[2].to_string_list(),
        vec!["2%", "Transport", "30 zł", "1"]
    );
    assert_eq!(
        rows[3].to_string_list(),
        vec!["1%", "książki", "15 zł", "1"]
    );
    let chart = at(&nodes_of(&r.value, "chart"), 0);
    assert_eq!(t(&chart, "kind"), "bar");
    assert_eq!(
        chart.get("labels").to_string_list(),
        vec![
            "2026-06", "2026-07", "2026-08", "2026-09", "2026-10", "2026-11"
        ]
    );
    let totals = series_values(&chart, 0);
    assert_eq!(totals[..4], [Some(0.0), Some(0.0), Some(0.0), Some(0.0)]);
    assert!((totals[4].unwrap_or(0.0) - 155.5).abs() < 1e-9);
    assert!((totals[5].unwrap_or(0.0) - 1361.4).abs() < 1e-9);

    // The arrows are brulion.ui.open nodes of this view with another month.
    let arrows = nodes_of(&r.value, "open");
    assert_eq!(arrows.len(), 2);
    assert_eq!(t(&arrows[0], "label"), "← październik 2026");
    assert_eq!(t(&arrows[0], "view"), "");
    assert_eq!(
        arrows[0].get("params").to_map(),
        params([("month", vtext("2026-10"))])
    );
    assert_eq!(t(&arrows[1], "label"), "grudzień 2026 →");
    r = s.view_with(id, name, &arrows[0].get("params").to_map());
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Wydatki: październik 2026"]
    );
    assert_eq!(texts_of(&r.value, "text"), vec!["Razem: 155,5 zł"]);
    rows = at(&nodes_of(&r.value, "table"), 0).get("rows").to_list();
    assert_eq!(
        rows[0].to_string_list(),
        vec!["77%", "transport", "120 zł", "1"]
    );
    assert_eq!(
        t(&at(&nodes_of(&r.value, "open"), 0), "label"),
        "← wrzesień 2026"
    );
    // January's neighbours are in other years; a month without expenses says so.
    r = s.view_with(id, name, &params([("month", vtext("2026-01"))]));
    assert_eq!(
        texts_of(&r.value, "open"),
        vec!["← grudzień 2025", "luty 2026 →"]
    );
    assert_eq!(texts_of(&r.value, "empty"), vec!["Brak wydatków"]);
    assert!(
        s.view_problems.borrow().is_empty(),
        "{}",
        s.view_problems.borrow().join("; ")
    );
    // Params come from a route: anything that is no month means this month.
    let not_months = vec![
        vtext("listopad"),
        Variant::Int(7),
        vtext("2026-13-01"),
        vtext("2026-13"),
        vtext("2026-00"),
        vtext("0000-01"),
        Variant::Map(VariantMap::new()),
    ];
    for bad in not_months {
        r = s.view_with(id, name, &params([("month", bad)]));
        assert!(r.ok(), "{}", r.error);
        assert_eq!(
            texts_of(&r.value, "heading"),
            vec!["Wydatki: listopad 2026"]
        );
    }

    // Adding: the amount from the form, a category of the last months (the most used first), a
    // note; written as the notebook writes numbers.
    let before = s.disk(JOURNAL);
    let mut out = s.command_answered(
        id,
        "dodaj",
        vec![
            vmap([("amount", Variant::Double(12.5))]),
            vtext("jedzenie"),
            vtext("kebab"),
        ],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Dopisano: 12,5 zł, jedzenie");
    assert_eq!(
        t(&at(&out.questions[0].get("fields").to_list(), 0), "unit"),
        "zł"
    );
    assert_eq!(
        out.questions[1].get("options").to_string_list(),
        vec!["jedzenie", "transport", "książki", "mieszkanie", "Inna…"]
    );
    assert_eq!(
        s.disk(JOURNAL),
        format!("{before}- 12,5 zł jedzenie: kebab #wydatek\n")
    );
    r = s.view(id, name);
    assert_eq!(texts_of(&r.value, "text"), vec!["Razem: 1373,9 zł"]);
    // A new category (a colon would end it: it is taken out), no note.
    out = s.command_answered(
        id,
        "dodaj",
        vec![
            vmap([("amount", Variant::Int(40))]),
            vtext("Inna…"),
            vtext("zdrowie: leki"),
        ],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(
        s.disk(JOURNAL).ends_with("- 40 zł zdrowie leki #wydatek\n"),
        "{}",
        s.disk(JOURNAL)
    );
    // Nothing for an amount of zero or a closed dialog.
    let after = s.disk(JOURNAL);
    assert_eq!(
        s.command_answered(id, "dodaj", vec![vmap([("amount", Variant::Int(0))])])
            .message(),
        "Kwota musi być większa od zera."
    );
    assert!(
        s.command_answered(id, "dodaj", vec![Variant::Null])
            .result
            .value
            .is_null()
    );
    assert!(
        s.command_answered(
            id,
            "dodaj",
            vec![vmap([("amount", Variant::Int(5))]), Variant::Null]
        )
        .result
        .value
        .is_null()
    );
    assert_eq!(s.disk(JOURNAL), after);
}

#[test]
fn expenses_in_english() {
    // The same page in an English app and notebook: its labels, the decimal point, the English tag
    // for what it writes; the currency is still the page's own property.
    let s = open("en");
    let id = "wydatki";
    for c in s.nb.engine.commands() {
        if c.extension == id {
            assert_eq!(c.label, "Expenses: add");
        }
    }
    let r = s.view(id, "miesiac");
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Expenses: November 2026"]
    );
    assert_eq!(texts_of(&r.value, "text"), vec!["Total: 1361.4 zł"]);
    assert_eq!(
        texts_of(&r.value, "open"),
        vec!["← October 2026", "December 2026 →"]
    );
    assert_eq!(
        at(&nodes_of(&r.value, "table"), 0)
            .get("columns")
            .to_string_list(),
        vec!["Share", "Category", "Amount", "Entries"]
    );
    let out = s.command_answered(
        id,
        "dodaj",
        vec![
            vmap([("amount", Variant::Double(12.5))]),
            vtext("jedzenie"),
            vtext("kebab"),
        ],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Added: 12.5 zł, jedzenie");
    assert!(
        s.disk(JOURNAL)
            .ends_with("- 12.5 zł jedzenie: kebab #expense\n"),
        "{}",
        s.disk(JOURNAL)
    );
}

// ---- Indeks projektów: hooks that keep a page written ----------------------------------------

#[test]
fn project_index() {
    let s = open("pl");
    let (id, page) = ("indeks-projektow", "Projekty.md");
    assert_eq!(s.nb.on_disk(page), "<missing>");
    // The command writes the page: projects by status, their open tasks, the nearest due date.
    let mut out = s.command(id, "odswiez");
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Strona „Projekty” przepisana, projektów: 4");
    let head = "---\ntags: [spis]\n---\nTę stronę pisze rozszerzenie [[Indeks projektów]]: zmiany wpisane tutaj zostaną zastąpione.\n";
    assert_eq!(
        s.disk(page),
        format!(
            "{head}\n## Aktywny\n\n- [[Dom]] — otwarte zadania: 3, najbliższy termin: 2026-11-10\n- [[Praca]] — otwarte zadania: 3, najbliższy termin: 2026-11-12\n\n## Wstrzymany\n\n- [[Ogród]] — bez otwartych zadań\n\n## Bez statusu\n\n- [[Peru]] — otwarte zadania: 2, najbliższy termin: 2026-12-01\n"
        )
    );
    // Again: nothing differs, nothing is written (nothing for a sync to send).
    out = s.command(id, "odswiez");
    assert_eq!(
        out.message(),
        "Strona „Projekty” jest aktualna, projektów: 4"
    );
    assert_eq!(*s.written.borrow(), vec![page]);

    // The editor saves a project with a task done: "save" notes it in the console, "change"
    // writes the page again.
    s.printed.borrow_mut().clear();
    let dom = s.disk("Dom.md").replace(
        "- [ ] Zapłacić czynsz 📅 2026-11-10 ⏫",
        "- [x] Zapłacić czynsz 📅 2026-11-10 ⏫ ✅ 2026-11-14",
    );
    s.user_saves("Dom.md", &dom);
    {
        let hooks = s.hooks.borrow();
        assert_eq!(hooks.len(), 2);
        assert_eq!(hooks[0].event, "save");
        assert!(hooks[0].result.ok(), "{}", hooks[0].result.error);
        assert_eq!(hooks[1].event, "change");
        assert!(hooks[1].result.ok(), "{}", hooks[1].result.error);
        assert_eq!(
            hooks[1].result.value.to_qstring(),
            "Indeks projektów przepisany (4)"
        );
    }
    assert_eq!(
        *s.printed.borrow(),
        vec!["indeks-projektow: Zapisano projekt: Dom (Dom.md)"]
    );
    assert!(
        s.disk(page)
            .contains("- [[Dom]] — otwarte zadania: 2, najbliższy termin: 2026-11-14\n"),
        "{}",
        s.disk(page)
    );
    assert_eq!(*s.written.borrow(), vec![page, page]);

    // A page that is no project: "save" is silent, "change" finds nothing to write.
    s.printed.borrow_mut().clear();
    s.hooks.borrow_mut().clear();
    s.user_saves(
        "Zakupy.md",
        &format!("{}- [ ] jajka\n", s.disk("Zakupy.md")),
    );
    assert!(s.printed.borrow().is_empty());
    {
        let hooks = s.hooks.borrow();
        assert_eq!(hooks.len(), 2);
        assert!(hooks[1].result.ok() && hooks[1].result.value.is_null());
    }
    assert_eq!(s.written.borrow().len(), 2);

    // A sync brings projects with other statuses: the known ones in their order (whatever the
    // case), then the others, the pages without a status last.
    s.hooks.borrow_mut().clear();
    s.sync_brings(
        "Remont.md",
        "---\ntags: [projekt]\nstatus: Zakończony\n---\n- [x] Gotowe ✅ 2026-10-01\n",
    );
    s.sync_brings(
        "Żagle.md",
        "---\ntags: [projekt]\nstatus: w planach\n---\n- [ ] Kurs \"na patent\"\n",
    );
    for h in s.hooks.borrow().iter() {
        assert!(h.result.ok(), "{}", h.result.error);
    }
    let text = s.disk(page);
    let headings: Vec<&str> = text.split('\n').filter(|l| l.starts_with("## ")).collect();
    assert_eq!(
        headings,
        vec![
            "## Aktywny",
            "## Wstrzymany",
            "## Zakończony",
            "## W planach",
            "## Bez statusu"
        ]
    );
    assert!(
        text.contains("## Zakończony\n\n- [[Remont]] — bez otwartych zadań\n"),
        "{text}"
    );
    assert!(
        text.contains("## W planach\n\n- [[Żagle]] — otwarte zadania: 1\n"),
        "{text}"
    );

    // Somebody edits the page itself: the next change puts it back.
    s.hooks.borrow_mut().clear();
    s.user_saves(page, &format!("{text}- dopisek\n"));
    assert_eq!(s.disk(page), text);
    // And a project that is deleted leaves it.
    assert!(
        s.nb.vault
            .borrow_mut()
            .remove("Remont.md", brulion_vault::ChangeSource::User)
    );
    s.nb.index.borrow_mut().remove("Remont.md");
    s.fire(
        "change",
        &params([("pages", Variant::StringList(vec!["Remont".into()]))]),
    );
    assert!(!s.disk(page).contains("Remont"), "{}", s.disk(page));
}

// ---- Pomodoro: the timer and the journal -----------------------------------------------------

#[test]
fn pomodoro() {
    let s = open("pl");
    let id = "pomodoro";
    let mut r = s.view(id, "today");
    s.assert_view_ok(&r);
    assert_eq!(texts_of(&r.value, "heading"), vec!["Pomodoro: 1 today"]);
    assert_eq!(
        texts_of(&r.value, "text"),
        vec![
            "Focused for 25 min.",
            "09:05",
            "Raport kwartalny ([[Praca]])"
        ]
    );
    let mut chart = at(&nodes_of(&r.value, "chart"), 0);
    assert_eq!(chart.get("labels").to_string_list()[0], "11-08");
    assert_eq!(
        series_values(&chart, 0),
        gaps(&[
            Some(0),
            Some(0),
            Some(0),
            Some(0),
            Some(2),
            Some(3),
            Some(1)
        ])
    );

    // "Start": the session's name (tags and extra spaces gone) in today's note with the time and
    // the page on screen, and the app's timer for 25 minutes.
    let logged =
        regex::Regex::new(r"^- 🍅 \d\d:\d\d Raport kwartalny \(\[\[Praca\]\]\) #pomodoro$")
            .unwrap();
    let last_line = |s: &Samples| {
        s.disk(JOURNAL)
            .trim()
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .to_string()
    };
    let mut out = s.command_with(
        id,
        "start",
        "Praca",
        -1,
        vec![vtext("  Raport   kwartalny #praca ")],
        None,
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Focus for 25 minutes: Raport kwartalny");
    let mut last = last_line(&s);
    assert!(logged.is_match(&last), "{last}");
    assert_eq!(s.timers.borrow().len(), 1);
    assert_eq!(s.timers.borrow()[0].extension, id);
    assert_eq!(s.timers.borrow()[0].seconds, 25 * 60);
    assert_eq!(s.timers.borrow()[0].label, "Raport kwartalny");
    // On the line under the caret: a task without its dates.
    out = s.command_on(
        id,
        "start-here",
        "Dom",
        s.line_of("Dom.md", "Pomalować pokój"),
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Focus for 25 minutes: Pomalować pokój");
    last = last_line(&s);
    assert!(
        last.ends_with(" Pomalować pokój ([[Dom]]) #pomodoro"),
        "{last}"
    );
    assert_eq!(s.timers.borrow().len(), 2);
    // A break only runs the timer; a cancelled question does nothing.
    let journal = s.disk(JOURNAL);
    assert_eq!(s.command(id, "break").message(), "A break of 5 minutes");
    assert_eq!(s.timers.borrow().len(), 3);
    assert_eq!(s.timers.borrow()[2].seconds, 5 * 60);
    assert!(
        s.command_on(id, "start", "Praca", None)
            .result
            .value
            .is_null()
    );
    assert_eq!(s.timers.borrow().len(), 3);
    assert_eq!(s.disk(JOURNAL), journal);
    // A timer of its own, with its own words: a break's end says so, not "the next set".
    assert_eq!(
        s.timers.borrow()[0].message,
        "The session is over: take a break."
    );
    assert_eq!(
        s.timers.borrow()[2].message,
        "The break is over: back to work."
    );
    // Its end (the app runs the extension's "timer" hooks): the session's end in the journal; a
    // break's end writes nothing.
    s.fire(
        "timer",
        &params([
            ("label", vtext("Raport kwartalny")),
            ("seconds", Variant::Int(1500)),
        ]),
    );
    let end_line = last_line(&s);
    assert!(
        end_line.contains('✓') && end_line.ends_with(" Raport kwartalny #pomodoro-end"),
        "{end_line}"
    );
    let ended = s.disk(JOURNAL);
    s.fire(
        "timer",
        &params([("label", vtext("Break")), ("seconds", Variant::Int(300))]),
    );
    assert_eq!(s.disk(JOURNAL), ended);
    // The length of a session is a setting of the device.
    {
        use brulion_extensions::Host;
        assert!(
            s.nb.host
                .borrow_mut()
                .set_setting(id, "focus", &Variant::Int(50))
                .is_ok()
        );
    }
    assert_eq!(
        s.command_with(id, "start", "Praca", -1, vec![vtext("Długie")], None)
            .message(),
        "Focus for 50 minutes: Długie"
    );
    assert_eq!(s.timers.borrow().last().map(|x| x.seconds), Some(50 * 60));
    {
        use brulion_extensions::Host;
        assert!(
            s.nb.host
                .borrow_mut()
                .set_setting(id, "focus", &Variant::Null)
                .is_ok()
        );
    }
    s.sync_brings(JOURNAL, &journal); // (as before the session above)

    r = s.view(id, "today");
    assert_eq!(texts_of(&r.value, "heading"), vec!["Pomodoro: 3 today"]);
    assert_eq!(texts_of(&r.value, "text")[0], "Focused for 1 h 15 min.");
    chart = at(&nodes_of(&r.value, "chart"), 0);
    assert_eq!(series_values(&chart, 0).last(), Some(&Some(3.0)));
    assert_eq!(texts_of(&r.value, "run"), vec!["Start", "Break"]);
}

// ---- Quick entries: an extension that writes extensions ---------------------------------------

#[test]
fn quick_entries() {
    let s = open("pl");
    let id = "quick-entries";
    let title = "Quick entry Kawa mała";
    let path = format!("{FOLDER}/Quick entry Kawa mała.md");
    // The name becomes a title (what a file name cannot hold is taken out); the line is data.
    let line = "☕ {time} Kawa \"mała\" \\ #kawa";
    let mut out = s.command_answered(id, "new", vec![vtext(" Kawa / mała "), vtext(line)]);
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        out.message(),
        "Written: \"Quick entry Kawa mała\" with the command \"Quick entry: Kawa mała\". Approve it on its page."
    );
    assert_eq!(*s.written.borrow(), vec![path.clone()]);
    // What it wrote is an extension page that asks to write, and loads once approved …
    let text = s.disk(&path);
    assert!(
        text.starts_with("---\ntags: [extension]\npermissions: [write]\n"),
        "{text}"
    );
    let loaded = s.load_page(&path);
    assert!(loaded.ok(), "{}", loaded.error);
    let made = s.pages.borrow()["quick-entry-kawa-mala"].clone();
    assert_eq!(made.title, title);
    assert_eq!(made.permissions, vec!["write"]);
    // … and its command adds the line, the time in it, quotes and backslash as typed.
    out = s.command(&made.id, "add");
    assert!(out.result.ok(), "{}", out.result.error);
    let added = regex::Regex::new(r#"^- ☕ \d\d:\d\d Kawa "mała" \\ #kawa$"#).unwrap();
    let last = s
        .disk(JOURNAL)
        .trim()
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .to_string();
    assert!(added.is_match(&last), "{last}");
    assert!(out.message().starts_with("Added: ☕ "));
    assert_eq!(*s.written.borrow(), vec![path.clone(), JOURNAL.to_string()]);
    s.written.borrow_mut().clear();

    // The view lists it by its name.
    let r = s.view(id, "list");
    s.assert_view_ok(&r);
    assert_eq!(texts_of(&r.value, "link"), vec!["Kawa mała"]);
    assert_eq!(t(&at(&nodes_of(&r.value, "link"), 0), "page"), title);

    // The same name again: asked first; "Keep" leaves the page, "Replace" writes that page.
    out = s.command_answered(
        id,
        "new",
        vec![vtext("Kawa mała"), vtext("herbata"), vtext("Keep")],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.questions.len(), 3);
    assert_eq!(s.disk(&path), text);
    out = s.command_answered(
        id,
        "new",
        vec![vtext("Kawa mała"), vtext("herbata"), vtext("Replace")],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(
        s.disk(&path).contains("local LINE = \"herbata\"\n"),
        "{}",
        s.disk(&path)
    );
    assert_eq!(*s.written.borrow(), vec![path.clone()]);
    let quick_pages =
        s.nb.vault
            .borrow()
            .files()
            .iter()
            .filter(|f| f.path.starts_with(&format!("{FOLDER}/")) && f.path.contains("Quick entry"))
            .count();
    assert_eq!(quick_pages, 1);

    // Nothing for a closed dialog; a line that is not one line is refused.
    assert!(s.command(id, "new").result.value.is_null());
    assert!(
        s.command_answered(id, "new", vec![vtext("Bieg")])
            .result
            .value
            .is_null()
    );
    assert_eq!(
        s.command_answered(id, "new", vec![vtext("Bieg"), vtext("pierwszy\ndrugi")])
            .message(),
        "The line must be one line of text."
    );
    assert_eq!(s.written.borrow().len(), 1);
}

#[test]
fn quick_entry_line_is_never_code() {
    // Text that looks like code — a quote that would end the string, a call, a fence — stays the
    // text of the line in the page the extension generates.
    let s = open("pl");
    let id = "quick-entries";
    let hostile = "\"; brulion.write(\"Dom\", \"\") -- ``` ]] \\\" {time}";
    let mut out = s.command_answered(id, "new", vec![vtext("Zły"), vtext(hostile)]);
    assert!(out.result.ok(), "{}", out.result.error);
    let path = format!("{FOLDER}/Quick entry Zły.md");
    assert_eq!(*s.written.borrow(), vec![path.clone()]);
    let loaded = s.load_page(&path);
    assert!(loaded.ok(), "{}", loaded.error);
    let dom = s.disk("Dom.md");
    out = s.command("quick-entry-zly", "add");
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(s.disk("Dom.md"), dom);
    let last = s
        .disk(JOURNAL)
        .trim()
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .to_string();
    let time = regex::Regex::new(r"\d\d:\d\d$").unwrap();
    assert!(
        last.starts_with("- \"; brulion.write(\"Dom\", \"\") -- ``` ]] \\\" ")
            && time.is_match(&last),
        "{last}"
    );
}

// ---- Fiszki: a review through view params -----------------------------------------------------

#[test]
fn flashcards() {
    let s = open("pl");
    let (id, name, page) = ("fiszki-proste", "powtorka", "Geografia.md");
    let mut r = s.view(id, name);
    s.assert_view_ok(&r);
    // Four cards (a line that only mentions the tag is none), three to repeat: the new one first,
    // then the longest overdue. Only the question shows.
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Fiszki: 3 do powtórki", "Stolica Peru"]
    );
    assert_eq!(
        texts_of(&r.value, "text"),
        vec!["Wszystkich: 4, opanowanych: 0.", "Ze strony"]
    );
    assert!(nodes_of(&r.value, "button").is_empty());
    let show = at(&nodes_of(&r.value, "open"), 0);
    assert_eq!(t(&show, "label"), "Pokaż odpowiedź");
    // "Pokaż odpowiedź" opens the same view with the card's ref: the answer and the grades.
    let mut view_params = show.get("params").to_map();
    r = s.view_with(id, name, &view_params);
    assert!(
        s.view_problems.borrow().is_empty(),
        "{}",
        s.view_problems.borrow().join("; ")
    );
    assert_eq!(texts_of(&r.value, "text")[1], "Lima");
    assert_eq!(
        texts_of(&r.value, "button"),
        vec!["Jeszcze raz", "Umiem", "Łatwe"]
    );

    // "Umiem" on a new card: again in two days, written at the end of its line.
    let mut out = s.tap0(id, name, &control(&r.value, "button", "Umiem"));
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "Następna powtórka: 2026-11-16");
    assert_eq!(
        s.line_with(page, "Peru"),
        "- Stolica Peru >> Lima #fiszka (powtórka 2026-11-16, co 2 dni)"
    );
    // The view drawn again with the same params: the next card, its answer hidden.
    r = s.view_with(id, name, &view_params);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Fiszki: 2 do powtórki", "Stolica Polski"]
    );
    assert!(nodes_of(&r.value, "button").is_empty());
    // "Łatwe" triples the interval (2 → 6), "Jeszcze raz" goes back to a day.
    view_params = at(&nodes_of(&r.value, "open"), 0).get("params").to_map();
    r = s.view_with(id, name, &view_params);
    out = s.tap0(id, name, &control(&r.value, "button", "Łatwe"));
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        s.line_with(page, "Warszawa"),
        "- Stolica Polski >> Warszawa #fiszka (powtórka 2026-11-20, co 6 dni)"
    );
    r = s.view_with(id, name, &view_params);
    assert_eq!(texts_of(&r.value, "heading")[1], "Najwyższy szczyt Polski");
    r = s.view_with(
        id,
        name,
        &at(&nodes_of(&r.value, "open"), 0).get("params").to_map(),
    );
    out = s.tap0(id, name, &control(&r.value, "button", "Jeszcze raz"));
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        s.line_with(page, "Rysy"),
        "- Najwyższy szczyt Polski >> Rysy #fiszka (powtórka 2026-11-15, co 1 dni)"
    );
    // Nothing is left for today; the other lines of the page never changed.
    r = s.view(id, name);
    assert!(
        s.view_problems.borrow().is_empty(),
        "{}",
        s.view_problems.borrow().join("; ")
    );
    assert_eq!(texts_of(&r.value, "heading"), vec!["Fiszki: 0 do powtórki"]);
    assert_eq!(texts_of(&r.value, "empty"), vec!["Na dziś wszystko"]);
    assert_eq!(
        s.line_with(page, "Wisła"),
        "- Najdłuższa rzeka Polski >> Wisła #fiszka (powtórka 2026-11-20, co 8 dni)"
    );
    assert_eq!(
        s.line_with(page, "wzmianka"),
        "- To nie jest fiszka, tylko wzmianka o tagu #fiszka"
    );

    // A grade tapped twice (the view not drawn in between): the second tap is stale.
    out = s.command_answered(id, "dodaj", vec![vtext(" Stolica Czech "), vtext("Praga")]);
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(
        s.disk(JOURNAL)
            .ends_with("- Stolica Czech >> Praga #fiszka\n")
    );
    r = s.view(id, name);
    assert_eq!(
        texts_of(&r.value, "heading"),
        vec!["Fiszki: 1 do powtórki", "Stolica Czech"]
    );
    r = s.view_with(
        id,
        name,
        &at(&nodes_of(&r.value, "open"), 0).get("params").to_map(),
    );
    let good = control(&r.value, "button", "Umiem");
    assert!(s.tap0(id, name, &good).result.ok());
    out = s.tap0(id, name, &good);
    assert_eq!(out.result.status, Status::Error);
    assert!(out.result.error.contains("stale:"), "{}", out.result.error);
    assert!(
        s.disk(JOURNAL)
            .ends_with("- Stolica Czech >> Praga #fiszka (powtórka 2026-11-16, co 2 dni)\n")
    );
    // An unknown grade is the extension's own error, without a line number.
    out = s.act(
        id,
        name,
        "ocen",
        &params([
            ("ref", good.get("args").get("ref")),
            ("text", vtext("x")),
            ("grade", vtext("super")),
        ]),
    );
    assert_eq!(out.result.status, Status::Error);
    assert!(
        out.result.error.starts_with("Nieznana ocena: super"),
        "{}",
        out.result.error
    );
}

// ---- Link check: every page in one call -------------------------------------------------------

#[test]
fn link_check() {
    let s = open("pl");
    let id = "link-check";
    let mut r = s.view(id, "broken");
    s.assert_view_ok(&r);
    // Aliases and headings name their page; code, files and dates are no broken links; the
    // targets in alphabetical order (Ż last), each with the pages that link to it.
    assert_eq!(texts_of(&r.value, "heading"), vec!["Broken links: 4"]);
    let rows = nodes_of(&r.value, "row");
    assert_eq!(rows.len(), 4);
    let links = |row: usize, n: usize| -> Vec<String> {
        texts_of(&rows[row], "link").into_iter().take(n).collect()
    };
    assert_eq!(links(0, 2), vec!["Lima", "Peru"]);
    assert_eq!(links(1, 2), vec!["Projekty", "Indeks projektów"]);
    assert_eq!(links(2, 2), vec!["Solaris", "Książki"]);
    assert_eq!(links(3, 2), vec!["Żółw", "Ogród"]);
    let counted = regex::Regex::new(r"^\d+ links on 28 pages\.$").unwrap();
    assert!(
        counted.is_match(&texts_of(&r.value, "text")[0]),
        "{}",
        texts_of(&r.value, "text").join("|")
    );

    // The command prints them all.
    s.printed.borrow_mut().clear();
    let out = s.command(id, "report");
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        out.message(),
        "4 broken links on 28 pages; the list is in the Luau console"
    );
    assert_eq!(
        *s.printed.borrow(),
        vec![
            "link-check: [[Lima]] ← Peru",
            "link-check: [[Projekty]] ← Indeks projektów",
            "link-check: [[Solaris]] ← Książki",
            "link-check: [[Żółw]] ← Ogród"
        ]
    );

    // The page appears (a sync); it links to a missing one twice, in other letters. And the sync
    // was a change for the other extensions too: the project index wrote its page, so the link to
    // "Projekty" leads somewhere now.
    s.sync_brings(
        "Solaris.md",
        "Stanisław Lem, 1961. Zobacz też [[żółw]] i [[ŻÓŁW|tego żółwia]].\n",
    );
    r = s.view(id, "broken");
    assert_eq!(texts_of(&r.value, "heading"), vec!["Broken links: 2"]);
    let after = nodes_of(&r.value, "row");
    assert_eq!(after.len(), 2);
    assert_eq!(
        texts_of(&after[0], "link")
            .into_iter()
            .take(2)
            .collect::<Vec<_>>(),
        vec!["Lima", "Peru"]
    );
    assert_eq!(
        texts_of(&after[1], "link")
            .into_iter()
            .take(3)
            .collect::<Vec<_>>(),
        vec!["Żółw", "Ogród", "Solaris"]
    );
    assert!(
        s.view_problems.borrow().is_empty(),
        "{}",
        s.view_problems.borrow().join("; ")
    );
}

#[test]
fn link_check_stops_in_time() {
    // The scan has a budget of its own: with none left it reports how far it got instead of
    // running into the engine's time limit. (The user edits the page's code; the editor's save
    // loads it again.)
    let s = open("pl");
    let path = format!("{FOLDER}/Link check.md");
    let code = s.disk(&path);
    assert!(code.contains(ROOMY_LINK_CHECK_BUDGET)); // (the sample's 1 s: open())
    let code = code.replace(ROOMY_LINK_CHECK_BUDGET, "local BUDGET_SECONDS = -1\n");
    s.user_saves(&path, &code);
    let loaded = s.load_page(&path);
    assert!(loaded.ok(), "{}", loaded.error);
    let r = s.view("link-check", "broken");
    s.assert_view_ok(&r);
    assert_eq!(texts_of(&r.value, "heading"), vec!["Broken links: 0"]);
    // (29 pages: the save was a change, and the project index wrote its page.)
    assert_eq!(
        texts_of(&r.value, "text"),
        vec!["Checked 0 of 29 pages: the notebook is too big for one pass."]
    );
    assert_eq!(
        s.command("link-check", "report").message(),
        "0 broken links on the first 0 of 29 pages"
    );
}

// ---- Action items: a model with a tool --------------------------------------------------------

#[test]
fn action_items() {
    let s = open("pl");
    let id = "action-items";
    let requests: RefCell<Vec<VariantMap>> = RefCell::new(Vec::new());
    // The model proposes two tasks (one with a list marker, a line break and a date that is none),
    // sends an empty one and calls a tool that does not exist; then it sums up.
    let model = |request: &VariantMap| -> Variant {
        requests.borrow_mut().push(request.clone());
        let turn = requests.borrow().len();
        let mut reply = params([
            ("model", vtext("test-model")),
            ("raw", vtext(format!("[{{\"turn\":{turn}}}]"))),
        ]);
        if turn > 1 {
            reply.insert("text".into(), vtext("Dwie rzeczy do zrobienia."));
            return Variant::Map(reply);
        }
        reply.insert("text".into(), vtext(""));
        reply.insert(
            "toolCalls".into(),
            Variant::List(vec![
                vmap([
                    ("id", vtext("c1")),
                    ("name", vtext("add_task")),
                    (
                        "input",
                        vmap([
                            ("text", vtext("Kupić bilety do Limy")),
                            ("due", vtext("2026-12-01")),
                        ]),
                    ),
                ]),
                vmap([
                    ("id", vtext("c2")),
                    ("name", vtext("add_task")),
                    (
                        "input",
                        vmap([
                            ("text", vtext("- [ ] Zaszczepić się\n  przed wyjazdem")),
                            ("due", vtext("wkrótce")),
                        ]),
                    ),
                ]),
                vmap([
                    ("id", vtext("c3")),
                    ("name", vtext("add_task")),
                    ("input", vmap([("text", vtext("   "))])),
                ]),
                vmap([
                    ("id", vtext("c4")),
                    ("name", vtext("delete_everything")),
                    ("input", Variant::Map(VariantMap::new())),
                ]),
            ]),
        );
        Variant::Map(reply)
    };
    let before = s.disk(JOURNAL);
    let mut out = s.command_with(
        id,
        "extract",
        "Peru",
        -1,
        vec![vtext("Add"), vtext("Add")],
        Some(&model),
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(out.message(), "2 tasks added to today's note");
    // Each proposal was shown as it would be written and waited for its yes.
    let kinds: Vec<String> = out.questions.iter().map(|q| t(q, "kind")).collect();
    let prompts: Vec<String> = out
        .questions
        .iter()
        .filter(|q| t(q, "kind") == "choose")
        .map(|q| t(q, "prompt"))
        .collect();
    assert_eq!(kinds, vec!["ai", "choose", "choose", "ai"]);
    assert_eq!(
        prompts,
        vec![
            "Add this task?\nKupić bilety do Limy 📅 2026-12-01",
            "Add this task?\nZaszczepić się przed wyjazdem"
        ]
    );
    assert_eq!(
        s.disk(JOURNAL),
        format!(
            "{before}- Action items of [[Peru]]\n  - [ ] Kupić bilety do Limy 📅 2026-12-01\n  - [ ] Zaszczepić się przed wyjazdem\n"
        )
    );
    // The first request: the note, the tool; the second: the model's turn verbatim and a result
    // for every call, the refused ones as errors.
    {
        let seen = requests.borrow();
        assert_eq!(seen.len(), 2);
        let first_request = Variant::Map(seen[0].clone());
        assert_eq!(first_request.get("tools").to_list().len(), 1);
        assert_eq!(first_request.get("maxTokens").to_i64(), 2000);
        let first = first_request.get("messages").to_list();
        assert_eq!(first.len(), 1);
        assert!(
            t(&first[0], "content")
                .starts_with("Today is 2026-11-14. The note \"Peru\":\n\n---\ntags: [projekt]")
        );
        let second = Variant::Map(seen[1].clone()).get("messages").to_list();
        assert_eq!(second.len(), 3);
        assert_eq!(
            second[1],
            vmap([
                ("role", vtext("assistant")),
                ("raw", vtext("[{\"turn\":1}]"))
            ])
        );
        let results = second[2].get("results").to_list();
        assert_eq!(results.len(), 4);
        assert_eq!(
            results[0],
            vmap([
                ("id", vtext("c1")),
                ("content", vtext("Added.")),
                ("isError", Variant::Bool(false))
            ])
        );
        assert_eq!(t(&results[1], "content"), "Added.");
        assert_eq!(
            results[2],
            vmap([
                ("id", vtext("c3")),
                ("content", vtext("A task needs a text of one line.")),
                ("isError", Variant::Bool(true))
            ])
        );
        assert_eq!(
            results[3],
            vmap([
                ("id", vtext("c4")),
                ("content", vtext("No such tool.")),
                ("isError", Variant::Bool(true))
            ])
        );
    }

    // "Add all" accepts the rest without asking; "Skip" (or a closed dialog) adds nothing.
    requests.borrow_mut().clear();
    out = s.command_with(
        id,
        "extract",
        "Peru",
        -1,
        vec![vtext("Add all")],
        Some(&model),
    );
    assert_eq!(out.message(), "2 tasks added to today's note");
    assert_eq!(out.questions.len(), 3);
    requests.borrow_mut().clear();
    let journal = s.disk(JOURNAL);
    out = s.command_with(
        id,
        "extract",
        "Peru",
        -1,
        vec![vtext("Skip"), Variant::Null],
        Some(&model),
    );
    assert_eq!(out.message(), "No task added.");
    assert_eq!(
        t(
            &at(
                &at(
                    &Variant::Map(requests.borrow()[1].clone())
                        .get("messages")
                        .to_list(),
                    2
                )
                .get("results")
                .to_list(),
                0
            ),
            "content"
        ),
        "The user skipped it."
    );
    assert_eq!(s.disk(JOURNAL), journal);
    requests.borrow_mut().clear();
    out = s.command_with(
        id,
        "extract",
        "Peru",
        -1,
        vec![vtext("Skip"), vtext("Add")],
        Some(&model),
    );
    assert_eq!(out.message(), "1 task added to today's note");

    // A model that calls no tool: its words are the message. One that fails: the provider's error
    // without the script's line. One that never stops calling: four turns, then the end.
    let unchanged = s.disk(JOURNAL);
    let silent = |_: &VariantMap| -> Variant {
        vmap([
            ("text", vtext("Nie ma tu nic do zrobienia.")),
            ("raw", vtext("[]")),
        ])
    };
    out = s.command_with(id, "extract", "Peru", -1, Vec::new(), Some(&silent));
    assert_eq!(out.message(), "Nie ma tu nic do zrobienia.");
    out = s.command_on(id, "extract", "Peru", None);
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(
        out.message(),
        "AI is not available: no API key is set (Settings → AI)"
    );
    let turns = std::cell::Cell::new(0);
    let endless = |_: &VariantMap| -> Variant {
        turns.set(turns.get() + 1);
        vmap([
            ("text", vtext("")),
            ("raw", vtext("[]")),
            (
                "toolCalls",
                Variant::List(vec![vmap([
                    ("id", vtext("c")),
                    ("name", vtext("nothing")),
                    ("input", Variant::Map(VariantMap::new())),
                ])]),
            ),
        ])
    };
    out = s.command_with(id, "extract", "Peru", -1, Vec::new(), Some(&endless));
    assert!(out.result.ok(), "{}", out.result.error);
    assert_eq!(turns.get(), 4);
    assert_eq!(out.message(), "No action items found.");
    // No note on screen, an empty one.
    assert_eq!(s.command(id, "extract").message(), "Open a note first.");
    s.sync_brings("Pusta.md", "\n \n");
    assert_eq!(
        s.command_on(id, "extract", "Pusta", None).message(),
        "This note is empty."
    );
    assert_eq!(s.disk(JOURNAL), unchanged);
}

// ---- at scale, and on notes from anywhere -----------------------------------------------------

#[test]
fn a_big_notebook() {
    // Two thousand pages and a year of daily notes: every view still draws and the commands that
    // read all of it still end, with what the documentation calls for — a quick render —
    // reported in the test's output.
    let mut notes: Vec<(String, String)> = Vec::new();
    for i in 1..=2000 {
        let mut text = String::new();
        if i % 50 == 0 {
            text.push_str(&format!(
                "---\ntags: [projekt]\nstatus: {}\n---\n",
                if i % 100 == 0 {
                    "aktywny"
                } else {
                    "wstrzymany"
                }
            ));
        }
        text.push_str(&format!(
            "# Strona {i}\n\nZażółć gęślą jaźń: akapit strony {i} z linkiem do [[Strona {}]]",
            i % 2000 + 1
        ));
        if i % 10 == 0 {
            text.push_str(&format!(" i do [[Brak {i}]]"));
        }
        text.push_str(&format!(
            ".\n\n- [ ] Zadanie {i} 📅 2026-{:02}-{:02}\n",
            1 + i % 12,
            1 + i % 28
        ));
        if i % 4 == 0 {
            text.push_str(&format!("- Pytanie {i} >> Odpowiedź {i} #fiszka\n"));
        }
        notes.push((format!("Duże/Strona {i}.md"), text));
    }
    let mut day = date(2025, 11, 15);
    while day < date(2026, 11, 14) {
        let n = i64::from(day.day_of_year());
        notes.push((
            format!("journals/{day}.md"),
            format!(
                "- Samopoczucie #nastrój\n  nastroj:: {}\n  energia:: {}\n- {},50 zł {}: wpis #wydatek\n- 🍅 10:00 Praca #pomodoro\n",
                1 + n % 5,
                1 + n % 4,
                10 + n % 90,
                if n % 3 == 0 { "jedzenie" } else { "transport" }
            ),
        ));
        day = day.checked_add(jiff::Span::new().days(1)).unwrap();
    }
    let list: Vec<(&str, &str)> = notes
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let clock = std::time::Instant::now();
    let s = open_with("pl", &list);
    let mut pages = 0;
    s.nb.index.borrow().for_each_note(|_, _| pages += 1);
    let mut report = vec![format!(
        "{pages} pages, opened in {} ms",
        clock.elapsed().as_millis()
    )];
    for v in s.nb.engine.views() {
        let clock = std::time::Instant::now();
        let r = s.view(&v.extension, &v.name);
        let ms = clock.elapsed().as_millis();
        assert!(r.ok(), "{}/{}: {}", v.extension, v.name, r.error);
        assert!(
            s.view_problems.borrow().is_empty(),
            "{}: {}",
            v.extension,
            s.view_problems.borrow().join("; ")
        );
        report.push(format!(
            "view {}/{}: {ms} ms, {} nodes",
            v.extension,
            v.name,
            nodes_of(&r.value, "").len()
        ));
    }
    for (extension, name) in [
        ("licznik-slow", "ranking"),
        ("indeks-projektow", "odswiez"),
        ("link-check", "report"),
    ] {
        let clock = std::time::Instant::now();
        let out = s.command(extension, name);
        assert!(out.result.ok(), "{extension}/{name}: {}", out.result.error);
        report.push(format!(
            "command {extension}/{name}: {} ms — {}",
            clock.elapsed().as_millis(),
            out.message()
        ));
    }
    report.push(format!(
        "memory in use: {} MB",
        s.nb.engine.memory_used() / (1 << 20)
    ));
    eprintln!("{}", report.join("\n    "));
    // The index page lists the forty projects of the big folder and the four of the sample.
    assert_eq!(s.disk("Projekty.md").matches("\n- [[").count(), 44);
}

#[test]
fn notes_from_anywhere() {
    // Notes come from imports and syncs: lines of tens of thousands of characters, numbers that
    // are none, dates that are no day. Every view still draws, in the usual time, and what is no
    // entry is left out.
    let digits = "7".repeat(20000);
    let expenses = format!(
        "- {digits} zł jedzenie: za dużo cyfr #wydatek\n- 9{} zł jedzenie #wydatek\n- ,5 zł x #wydatek\n- 5 #wydatek\n- 7 zł #wydatek\n- Samopoczucie #nastrój\n  nastroj:: 1e308\n  energia:: -1e308\n- Samopoczucie #nastrój\n  nastroj:: nan\n  energia:: inf\n- 🍅 25:99 {} #pomodoro\n",
        "9".repeat(250),
        "x".repeat(50000)
    );
    let hostile = format!(
        "- {} >> b #fiszka\n- a >> b >> c #fiszka (powtórka 9999-99-99, co 99999999999999999999 dni)\n- >> #fiszka\n- >> x #fiszka\n- x >> #fiszka\n{}\n[[a|b|c#d]] [[ ]] [[|x]] [[#y]] [[a]]]] [[[[zagnieżdżony]]]]\n- [ ] {} 📅 2026-11-01\n- [ ] 📅 2026-11-02\n",
        "a".repeat(60000),
        "[".repeat(30000),
        "z".repeat(100000)
    );
    let s = open_with(
        "pl",
        &[
            ("journals/2026-11-09.md", expenses.as_str()),
            ("Wrogie.md", hostile.as_str()),
        ],
    );
    let mut trees: BTreeMap<String, Variant> = BTreeMap::new();
    for v in s.nb.engine.views() {
        // "In the usual time": within the app's limit of the work itself (a wall clock here: five
        // times the C++'s bound).
        let work = std::time::Instant::now();
        let r = s.view(&v.extension, &v.name);
        assert!(r.ok(), "{}/{}: {}", v.extension, v.name, r.error);
        assert!(
            work.elapsed().as_millis() < 5 * 2000,
            "{}/{}: {} ms",
            v.extension,
            v.name,
            work.elapsed().as_millis()
        );
        assert!(
            s.view_problems.borrow().is_empty(),
            "{}: {}",
            v.extension,
            s.view_problems.borrow().join("; ")
        );
        trees.insert(v.extension.clone(), r.value);
    }
    // Expenses: thousands of digits are no amount (nor is infinity), a line without one is none;
    // "7 zł" alone is an expense without a category.
    assert_eq!(
        texts_of(&trees["wydatki"], "text"),
        vec!["Razem: 1368,4 zł"]
    );
    let expense_rows: Vec<String> = at(&nodes_of(&trees["wydatki"], "table"), 0)
        .get("rows")
        .to_list()
        .iter()
        .map(|row| row.to_string_list().join("|"))
        .collect();
    assert!(
        expense_rows.contains(&"1%|inne|7 zł|1".to_string()),
        "{}",
        expense_rows.join("\n")
    );
    // Mood: 1e308 is a number (clamped to the scale), "nan" and "inf" are not.
    let chart = at(&nodes_of(&trees["nastroj"], "chart"), 0);
    assert_eq!(series_values(&chart, 0).get(8), Some(&Some(5.0)));
    assert_eq!(series_values(&chart, 1).get(8), Some(&Some(1.0)));
    // Cards: a line of 60 000 characters is none, an interval of twenty digits is ten years.
    assert_eq!(
        texts_of(&trees["fiszki-proste"], "text")[0],
        "Wszystkich: 5, opanowanych: 1."
    );
    assert_eq!(
        texts_of(&trees["fiszki-proste"], "heading")[0],
        "Fiszki: 3 do powtórki"
    );
    // Links: brackets by the thousand are no link; an alias with more bars, empty targets.
    assert_eq!(
        texts_of(&trees["link-check"], "heading"),
        vec!["Broken links: 6"]
    );
    let rows = nodes_of(&trees["link-check"], "row");
    assert_eq!(
        texts_of(&at(&rows, 0), "link")
            .into_iter()
            .take(2)
            .collect::<Vec<_>>(),
        vec!["a", "Wrogie"]
    );
    assert_eq!(
        texts_of(&at(&rows, 4), "link")
            .into_iter()
            .take(2)
            .collect::<Vec<_>>(),
        vec!["zagnieżdżony", "Wrogie"]
    );
    // Tasks: a task of 100 000 characters and one that is only a date are rows like any other, and
    // can be ticked.
    let task_rows = nodes_of(&trees["przeglad-zadan"], "row");
    assert_eq!(
        texts_of(&at(&task_rows, 0), "text")[0].chars().count(),
        100000
    );
    assert_eq!(texts_of(&at(&task_rows, 1), "text"), vec!["", "2026-11-02"]);
    let out = s.tap0(
        "przeglad-zadan",
        "przeglad",
        &control(&at(&task_rows, 1), "check", "zrobione"),
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(
        s.disk("Wrogie.md")
            .ends_with("- [x] 📅 2026-11-02 ✅ 2026-11-14\n")
    );
    // The session with a time that is none still counts for its day.
    assert_eq!(
        series_values(&at(&nodes_of(&trees["pomodoro"], "chart"), 0), 0),
        gaps(&[
            Some(0),
            Some(1),
            Some(0),
            Some(0),
            Some(2),
            Some(3),
            Some(1)
        ])
    );
}

// ---- the walls the samples met, gone ----------------------------------------------------------

impl Samples {
    /// The hooks of every other extension hear what `writer` wrote since `since` (`written`), as
    /// the app gives them a burst's changes (extensions/events.h): its own hooks never do.
    fn others_hear(&self, writer: &str, since: usize) {
        let mut batch = brulion_extensions::events::ChangeBatch::default();
        for path in self.written.borrow().iter().skip(since) {
            batch.add(brulion_extensions::events::NoteChange {
                path: path.clone(),
                page: brulion_util::paths::page_title(path).to_string(),
                origin: brulion_extensions::events::Origin::Extension,
                by: writer.to_string(),
                depth: 1,
                ..Default::default()
            });
        }
        for h in self.nb.engine.hooks("change") {
            let e = batch.change_event(&h.extension);
            if e.is_empty() {
                continue;
            }
            let r = self.nb.engine.run_hook(h.id, &e);
            let out = self.drive(r, Vec::new(), Some(&any_model));
            self.hooks.borrow_mut().push(HookRun {
                extension: h.extension,
                event: "change".into(),
                result: out.result,
            });
        }
    }
}

#[test]
fn a_tick_in_one_view_reaches_another_page() {
    // The review ticks a task off in its view; the project index hears that write and rewrites
    // its page — the index's own write never comes back to it.
    let s = open("pl");
    assert!(s.command("indeks-projektow", "odswiez").result.ok());
    assert!(
        s.disk("Projekty.md")
            .contains("- [[Dom]] — otwarte zadania: 3"),
        "{}",
        s.disk("Projekty.md")
    );
    let r = s.view("przeglad-zadan", "przeglad");
    assert!(r.ok(), "{}", r.error);
    let tick = nodes_of(&r.value, "check")
        .into_iter()
        .rfind(|node| t(&node.get("args"), "text").contains("czynsz"))
        .unwrap_or(Variant::Null);
    assert!(!tick.to_map().is_empty());
    let since = s.written.borrow().len();
    assert!(s.tap0("przeglad-zadan", "przeglad", &tick).result.ok());
    assert_eq!(s.written.borrow()[since..], ["Dom.md".to_string()]);
    s.others_hear("przeglad-zadan", since);
    assert!(
        s.disk("Projekty.md")
            .contains("- [[Dom]] — otwarte zadania: 2"),
        "{}",
        s.disk("Projekty.md")
    );
    // The index wrote its page: the others hear that one, the index itself never does.
    let index_wrote = s.written.borrow().len() - 1;
    assert_eq!(s.written.borrow()[index_wrote], "Projekty.md");
    let hooks_before = s.hooks.borrow().len();
    s.others_hear("indeks-projektow", index_wrote);
    for h in s.hooks.borrow().iter().skip(hooks_before) {
        assert_ne!(h.extension, "indeks-projektow");
    }
}

#[test]
fn two_pages_of_one_name() {
    // A second "Dom", a project in another folder: two lines in the index, each linked by its
    // path; the link check reads both and names each source by its path.
    let s = open("pl");
    s.sync_brings(
        "Archiwum/Dom.md",
        "---\ntags: [projekt]\nstatus: zakończony\n---\n# Dom\n\n- [ ] Oddać klucze [[Nigdzie]]\n",
    );
    assert!(s.command("indeks-projektow", "odswiez").result.ok());
    let index = s.disk("Projekty.md");
    assert!(
        index.contains("- [[Dom.md]] — otwarte zadania: 3"),
        "{index}"
    );
    assert!(
        index.contains("- [[Archiwum/Dom.md]] — otwarte zadania: 1"),
        "{index}"
    );
    let r = s.view("link-check", "broken");
    assert!(r.ok(), "{}", r.error);
    let found = nodes_of(&r.value, "row").iter().any(|row| {
        texts_of(row, "link")
            .into_iter()
            .take(2)
            .collect::<Vec<_>>()
            == vec!["Nigdzie".to_string(), "Archiwum/Dom.md".to_string()]
    });
    assert!(found, "{}", texts_of(&r.value, "link").join(", "));
}

#[test]
fn code_shared_by_many() {
    // Seven extensions use "Wspólne funkcje": each its own copy, required once.
    let s = open("pl");
    let shared_page = format!("{FOLDER}/Wspólne funkcje.md");
    let users: Vec<String> =
        s.nb.engine
            .extensions()
            .into_iter()
            .filter(|id| s.nb.engine.modules_of(id) == vec![shared_page.clone()])
            .collect();
    assert_eq!(
        users,
        vec![
            "fiszki-proste",
            "indeks-projektow",
            "licznik-slow",
            "pomodoro",
            "przeglad-zadan",
            "quick-entries",
            "wydatki"
        ]
    );
    // A change of the shared page reaches its users once they load again (the app does it).
    let shared = s
        .disk(&shared_page)
        .replace("return `{n} {word}`", "return `{n} {word}!`");
    s.user_saves(&shared_page, &shared);
    assert!(s.load_page(&format!("{FOLDER}/Licznik słów.md")).ok());
    let counted = s
        .command_on("licznik-slow", "policz", "Dom", None)
        .message();
    assert!(counted.contains('!'), "{counted}");
}

#[test]
fn expenses_in_the_currency_of_the_device() {
    // The page's property is the notebook's currency; a device's setting wins over it.
    use brulion_extensions::Host;
    let s = open("pl");
    let id = "wydatki";
    assert_eq!(t(&at(&s.nb.engine.settings_of(id), 0), "placeholder"), "zł");
    assert!(
        s.nb.host
            .borrow_mut()
            .set_setting(id, "waluta", &vtext("€"))
            .is_ok()
    );
    let out = s.command_answered(
        id,
        "dodaj",
        vec![
            vmap([("amount", Variant::Int(4))]),
            vtext("jedzenie"),
            vtext("kawa"),
        ],
    );
    assert!(out.result.ok(), "{}", out.result.error);
    assert!(
        s.disk(JOURNAL).ends_with("- 4 € jedzenie: kawa #wydatek\n"),
        "{}",
        s.disk(JOURNAL)
    );
}
