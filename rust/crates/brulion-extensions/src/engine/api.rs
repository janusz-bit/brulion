//! The `brulion` API (`engine.cpp`'s `api*` functions): each is a Rust function that checks its
//! arguments, asks the host and gives its results — or its error as the first value, which the
//! prelude's wrapper raises at the script's line.

use std::rc::Rc;

use brulion_dates::{
    NameForm, RecurrenceRule, add_days, add_months, day_of_week, days_to, format_recurrence,
    iso_date, language_code, make_date, month_name, parse_recurrence, parse_weekday_list,
    ui_locale_for, ui_locale_or, ui_locales, weekday_name,
};
use mlua::{Function, Lua, MultiValue, Table, Value};

use super::{DataValue, Handler, Hook, MacroEntry, Shared, resolved_data};
use crate::blockedit::plain_words;
use crate::convert::{as_number, lua_text, push_variant, to_variant, type_name};
use crate::host::{
    BlockQuery, Host, InsertAt, NotifySpec, PageQuery, TimerSpec, Variant, VariantExt, VariantMap,
    vmap, vtext,
};
use crate::text::{QuestionLimits, count_from, cut_text, left, parse_day, question_text, tag_name};

/// What a function of the API gives: its results, or why it failed.
pub(crate) type ApiResult = Result<Vec<Value>, String>;

/// A function of the API.
pub(crate) type ApiFn = fn(&Rc<Shared>, &Ctx<'_>, &[Value]) -> ApiResult;

/// Whose call asks, and the VM it runs in.
pub(crate) struct Ctx<'a> {
    pub ext: &'a str,
    pub lua: &'a Lua,
}

impl Shared {
    /// A function of the API as a script sees it: `f`, wrapped so that its error is raised at
    /// the script's line; `results` of its values are returned (0, 1 or 2).
    pub(crate) fn api_function(
        self: &Rc<Self>,
        extension: &str,
        _name: &str,
        results: u8,
        f: ApiFn,
    ) -> mlua::Result<Function> {
        let raw = self.raw_function(extension, f)?;
        self.prelude
            .wrap
            .call::<Function>((raw, i64::from(results)))
    }

    /// The raw function: the error (nil: none) first, then the results.
    fn raw_function(self: &Rc<Self>, extension: &str, f: ApiFn) -> mlua::Result<Function> {
        let weak = Rc::downgrade(self);
        let ext = extension.to_string();
        self.lua.create_function(move |lua, args: MultiValue| {
            let Some(sh) = weak.upgrade() else {
                return Ok(MultiValue::new());
            };
            let args = args.into_vec();
            // Host-side allocations (arguments, results, messages) must not fail half-way.
            let previous = lua.set_memory_limit(0).unwrap_or(0);
            let ctx = Ctx { ext: &ext, lua };
            let values = match f(&sh, &ctx, &args) {
                Ok(vals) => {
                    let mut out = Vec::with_capacity(vals.len() + 1);
                    out.push(Value::Nil);
                    out.extend(vals);
                    out
                }
                Err(message) => match lua.create_string(&message) {
                    Ok(s) => vec![Value::String(s)],
                    Err(_) => Vec::new(),
                },
            };
            let _ = lua.set_memory_limit(previous);
            Ok(MultiValue::from_vec(values))
        })
    }

    pub(crate) fn host(&self) -> Rc<std::cell::RefCell<dyn Host>> {
        self.host.clone()
    }

    pub(crate) fn has_permission(&self, extension: &str, permission: &str) -> bool {
        self.st
            .borrow()
            .loaded
            .get(extension)
            .is_some_and(|l| l.permissions.iter().any(|p| p == permission))
    }

    pub(crate) fn no_writes(&self) -> bool {
        self.st.borrow().no_writes
    }

    pub(crate) fn loading(&self) -> bool {
        self.st.borrow().loading
    }

    /// While recording: a read that any note may change.
    fn note_read_all(&self) {
        if let Some(reads) = self.st.borrow_mut().reads.as_mut() {
            reads.everything = true;
        }
    }

    /// While recording: a note read by its name.
    fn note_read(&self, page: &str) {
        if self.st.borrow().reads.is_none() {
            return;
        }
        // By its file: a change names the file (a link's name, an alias or a day all read the
        // same).
        let host = self.host();
        let path = host
            .borrow_mut()
            .page(page)
            .get("path")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let mut st = self.st.borrow_mut();
        if let Some(reads) = st.reads.as_mut() {
            if path.is_empty() {
                reads
                    .names
                    .insert(brulion_qt::simplified(&brulion_text::fold_key(page)));
            } else {
                reads.paths.insert(path);
            }
        }
    }

    pub(crate) fn may_write(&self, extension: &str, function: &str) -> Result<(), String> {
        if self.no_writes() {
            return Err(format!(
                "{function}: a macro or a template variable cannot change notes"
            ));
        }
        if self.has_permission(extension, "write") {
            Ok(())
        } else {
            Err(format!("{function}: permission denied: write"))
        }
    }

    /// Inside a macro's or a template variable's call they only read: no setting set or
    /// declared, no timer started or stopped.
    pub(crate) fn may_change(&self, function: &str) -> Result<(), String> {
        if self.no_writes() {
            Err(format!(
                "{function}: a macro or a template variable cannot change settings or timers"
            ))
        } else {
            Ok(())
        }
    }
}

// ---- argument helpers ----------------------------------------------------------------------------

fn arg_type(args: &[Value], i: usize) -> &'static str {
    type_name(args.get(i))
}

pub(crate) fn is_none(args: &[Value], i: usize) -> bool {
    matches!(args.get(i), None | Some(Value::Nil))
}

pub(crate) fn is_table(args: &[Value], i: usize) -> bool {
    matches!(args.get(i), Some(Value::Table(_)))
}

pub(crate) fn arg_string(args: &[Value], i: usize, function: &str) -> Result<String, String> {
    match args.get(i) {
        Some(Value::String(s)) => Ok(lua_text(s)),
        _ => Err(format!(
            "{function}: argument {} must be a string, not {}",
            i + 1,
            arg_type(args, i)
        )),
    }
}

pub(crate) fn arg_opt_string(args: &[Value], i: usize, function: &str) -> Result<String, String> {
    if is_none(args, i) {
        Ok(String::new())
    } else {
        arg_string(args, i, function)
    }
}

pub(crate) fn arg_number(args: &[Value], i: usize, function: &str) -> Result<f64, String> {
    match args.get(i).and_then(as_number) {
        Some(n) => Ok(n),
        None => Err(format!(
            "{function}: argument {} must be a number, not {}",
            i + 1,
            arg_type(args, i)
        )),
    }
}

pub(crate) fn arg_value(args: &[Value], i: usize, function: &str) -> Result<Variant, String> {
    match args.get(i) {
        None => Ok(Variant::Null),
        Some(v) => to_variant(v, 0).map_err(|e| format!("{function}: {e}")),
    }
}

pub(crate) fn one(v: Value) -> ApiResult {
    Ok(vec![v])
}

pub(crate) fn none() -> ApiResult {
    Ok(Vec::new())
}

pub(crate) fn text_value(lua: &Lua, s: &str) -> ApiResult {
    lua.create_string(s)
        .map(|s| vec![Value::String(s)])
        .map_err(|e| e.to_string())
}

pub(crate) fn variant_value(lua: &Lua, v: &Variant) -> ApiResult {
    push_variant(lua, v, 0)
        .map(|v| vec![v])
        .map_err(|e| e.to_string())
}

fn strings_value(lua: &Lua, list: &[String]) -> ApiResult {
    variant_value(lua, &Variant::StringList(list.to_vec()))
}

/// A property filter as a script writes it: "habit" or { "habit", "nawyk" } (keys in any case).
fn props_from(value: &Variant) -> Option<Vec<String>> {
    let items: Vec<Variant> = match value {
        Variant::Null => return Some(Vec::new()),
        Variant::String(_) => vec![value.clone()],
        Variant::List(list) => list.clone(),
        _ => return None,
    };
    let mut out: Vec<String> = Vec::new();
    for item in &items {
        let Variant::String(s) = item else {
            return None;
        };
        let key = s.trim().to_lowercase();
        if !key.is_empty() && !out.contains(&key) {
            out.push(key);
        }
    }
    Some(out)
}

fn simplified(s: &str) -> String {
    brulion_qt::simplified(s)
}

// ---- registration -----------------------------------------------------------------------------------

/// Installs the API's functions into `brulion`.
pub(crate) fn install(sh: &Rc<Shared>, extension: &str, brulion: &Table) -> mlua::Result<()> {
    let table: &[(&str, u8, ApiFn)] = &[
        ("command", 0, command),
        ("view", 0, view),
        ("pages", 1, pages),
        ("read", 1, read),
        ("page", 1, page),
        ("blocks", 1, blocks),
        ("search", 1, search),
        ("query", 1, query),
        ("checkExtension", 1, check_extension),
        ("write", 1, write),
        ("appendToJournal", 0, append_to_journal),
        ("replaceBlock", 1, replace_block),
        ("today", 1, today),
        ("daysBetween", 1, days_between),
        ("sorted", 1, sorted),
        ("fold", 1, fold),
        ("formatNumber", 1, format_number),
        ("lang", 1, lang),
        ("uiLang", 1, ui_lang),
        ("log", 0, log),
        ("status", 0, status),
        ("timer", 0, timer),
        ("data", 1, data),
        ("on", 0, on),
        ("attachments", 1, attachments),
        ("links", 1, links),
        ("revision", 1, revision),
        ("now", 1, now),
        ("addDays", 1, add_days_fn),
        ("addMonths", 1, add_months_fn),
        ("weekday", 1, weekday),
        ("weekStart", 1, week_start),
        ("weekdayName", 1, weekday_name_fn),
        ("monthName", 1, month_name_fn),
        ("lower", 1, lower),
        ("plain", 1, plain),
        ("parseRecurrence", 1, parse_recurrence_fn),
        ("parseWeekdays", 1, parse_weekdays),
        ("formatRecurrence", 1, format_recurrence_fn),
        ("appendToPage", 0, append_to_page),
        ("insertBlock", 1, insert_block),
        ("removeBlock", 0, remove_block),
        ("setTask", 1, set_task),
        ("setProperty", 1, set_property),
        ("setProperties", 1, set_properties),
        ("toUtc", 1, to_utc),
        ("fromUtc", 1, from_utc),
        ("lines", 1, lines),
        ("replaceLine", 1, replace_line),
        ("insertLine", 1, insert_line),
        ("removeLine", 0, remove_line),
        ("macro", 0, macro_fn),
        ("variable", 0, variable_fn),
        ("settings", 1, super::settings::settings),
        ("setting", 1, super::settings::setting),
        ("setSetting", 0, super::settings::set_setting),
        ("stopTimer", 0, stop_timer),
        ("notify", 2, notify),
        ("aiModel", 1, ai_model),
    ];
    for (name, results, f) in table {
        brulion.raw_set(*name, sh.api_function(extension, name, *results, *f)?)?;
    }
    // brulion.ask / choose / form / ai: the call waits for the host's answer in a yield.
    for (name, f) in [
        ("ask", ask as ApiFn),
        ("choose", choose as ApiFn),
        ("form", form as ApiFn),
    ] {
        let raw = sh.raw_function(extension, f)?;
        let wrapped = sh
            .prelude
            .question
            .call::<Function>((raw, format!("brulion.{name}")))?;
        brulion.raw_set(name, wrapped)?;
    }
    let raw_ai = sh.raw_function(extension, ai)?;
    brulion.raw_set("ai", sh.prelude.ai.call::<Function>(raw_ai)?)?;
    install_require(sh, extension, brulion)?;
    // brulion.app: the app as extensions see and change it (appapi.h).
    let app = sh.lua.create_table()?;
    crate::engine::app::install(sh, extension, &app)?;
    app.set_readonly(true);
    brulion.raw_set("app", app)?;
    Ok(())
}

pub(crate) fn print(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let mut parts: Vec<String> = Vec::new();
    for v in a {
        // No tostring: a __tostring metamethod would run script code here.
        parts.push(match v {
            Value::String(s) => lua_text(s),
            Value::Integer(i) => i.to_string(),
            Value::Number(n) => lua_number(*n),
            Value::Boolean(b) => if *b { "true" } else { "false" }.to_string(),
            Value::Nil => "nil".to_string(),
            other => type_name(Some(other)).to_string(),
        });
    }
    let message = parts.join("\t");
    sh.host().borrow_mut().log(c.ext, left(&message, 4000));
    none()
}

/// A number as Lua prints it ("%.14g").
fn lua_number(n: f64) -> String {
    if n.is_nan() {
        return "nan".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "inf" } else { "-inf" }.into();
    }
    brulion_qt::number_g(n, 14)
}

// ---- commands, views and hooks --------------------------------------------------------------------------

fn raw_text(table: &Table, key: &str) -> Option<String> {
    match table.raw_get::<Value>(key) {
        Ok(Value::String(s)) => Some(lua_text(&s)),
        _ => None,
    }
}

fn command(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.command")?;
    let Some(Value::Function(func)) = a.get(1) else {
        return Err("brulion.command: argument 2 must be a function".into());
    };
    let (mut label, mut shortcut) = (String::new(), String::new());
    let (mut needs_block, mut palette, mut chat) = (false, true, false);
    if let Some(Value::Table(meta)) = a.get(2) {
        label = raw_text(meta, "label").unwrap_or_default();
        needs_block = truthy(&meta.raw_get::<Value>("block").unwrap_or(Value::Nil));
        chat = truthy(&meta.raw_get::<Value>("chat").unwrap_or(Value::Nil));
        // (A chat partner answers in the chat: the palette offers it only when told to.)
        palette = match meta.raw_get::<Value>("palette") {
            Ok(Value::Boolean(b)) => b,
            _ => !chat,
        };
        if let Some(key) = raw_text(meta, "key") {
            shortcut = left(key.trim(), 64).to_string();
        }
    }
    let handler = Handler {
        extension: c.ext.to_string(),
        func: func.clone(),
        actions: None,
        label,
        needs_block,
        icon: String::new(),
        palette,
        panel: String::new(),
        key: shortcut,
        chat,
    };
    sh.st
        .borrow_mut()
        .commands
        .insert(format!("{}/{name}", c.ext), handler);
    none()
}

fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Boolean(false))
}

fn view(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.view")?;
    let Some(Value::Function(func)) = a.get(1) else {
        return Err("brulion.view: argument 2 must be a function".into());
    };
    if !is_none(a, 2) && !is_table(a, 2) {
        return Err("brulion.view: argument 3 must be a table of actions".into());
    }
    if !is_none(a, 3) && !is_table(a, 3) {
        return Err("brulion.view: argument 4 must be a table ({label = …, icon = …})".into());
    }
    let (mut label, mut icon, mut panel) = (String::new(), String::new(), String::new());
    if let Some(Value::Table(meta)) = a.get(3) {
        if let Some(l) = raw_text(meta, "label") {
            label = left(&l, 200).to_string();
        }
        if let Some(i) = raw_text(meta, "icon") {
            icon = left(&i, 64).to_string();
        }
        // panel = true (beside pages and days), "page" or "journal": a section of the side panel.
        match meta.raw_get::<Value>("panel") {
            Ok(Value::Boolean(true)) => panel = "all".into(),
            Ok(Value::String(s)) => {
                let place = lua_text(&s);
                if !["page", "journal", "all", "sidebar"].contains(&place.as_str()) {
                    return Err(
                        "brulion.view: panel is true, \"page\", \"journal\" or \"sidebar\"".into(),
                    );
                }
                panel = place;
            }
            _ => {}
        }
    }
    let mut actions = None;
    if let Some(Value::Table(given)) = a.get(2) {
        // A copy: changing the table later does not add actions behind the host's back.
        let copy = c.lua.create_table().map_err(|e| e.to_string())?;
        for (k, v) in given.pairs::<Value, Value>().flatten() {
            if matches!(k, Value::String(_)) && matches!(v, Value::Function(_)) {
                copy.raw_set(k, v).map_err(|e| e.to_string())?;
            }
        }
        actions = Some(copy);
    }
    let handler = Handler {
        extension: c.ext.to_string(),
        func: func.clone(),
        actions,
        label,
        needs_block: false,
        icon,
        palette: true,
        panel,
        key: String::new(),
        chat: false,
    };
    sh.st
        .borrow_mut()
        .views
        .insert(format!("{}/{name}", c.ext), handler);
    none()
}

fn on(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let event = arg_string(a, 0, "brulion.on")?;
    let events = super::Engine::hook_events();
    if !events.contains(&event.as_str()) {
        return Err(format!(
            "brulion.on: unknown event \"{event}\" ({})",
            events.join(", ")
        ));
    }
    let Some(Value::Function(func)) = a.get(1) else {
        return Err("brulion.on: argument 2 must be a function".into());
    };
    let mut st = sh.st.borrow_mut();
    if st.hooks.len() >= 256 {
        return Err("brulion.on: too many hooks".into());
    }
    let id = st.next_hook;
    st.next_hook += 1;
    st.hooks.insert(
        id,
        Hook {
            extension: c.ext.to_string(),
            event,
            func: func.clone(),
        },
    );
    none()
}

// ---- reading ---------------------------------------------------------------------------------------

fn pages(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    // brulion.pages("project") would silently list every page: the filter is a table, its tag a
    // text.
    let mut query = PageQuery::default();
    if is_table(a, 0) {
        let value = arg_value(a, 0, "brulion.pages")?;
        let tag = value.get("tag");
        if !matches!(tag, Variant::Null) && !tag.is_text() {
            return Err("brulion.pages: tag must be a text".into());
        }
        query.tag = tag_name(&tag.to_qstring());
        query.props = props_from(&value.get("prop"))
            .ok_or("brulion.pages: prop must be a text or a list of texts")?;
        let paths = value.get("paths");
        if !matches!(paths, Variant::Null | Variant::Bool(_)) {
            return Err("brulion.pages: paths must be true or false".into());
        }
        query.paths = paths.to_bool();
    } else if !is_none(a, 0) {
        return Err(format!(
            "brulion.pages: argument 1 must be a table ({{ tag = … }}), not {}",
            arg_type(a, 0)
        ));
    }
    sh.note_read_all();
    let host = sh.host();
    let list = if query.props.is_empty() && !query.paths {
        host.borrow_mut().pages(&query.tag)
    } else {
        host.borrow_mut().find_pages(&query)
    };
    strings_value(c.lua, &list)
}

fn read(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.read")?;
    sh.note_read(&name);
    let content = sh.host().borrow_mut().read(&name);
    match content {
        Some(text) => text_value(c.lua, &text),
        None => one(Value::Nil),
    }
}

fn page(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.page")?;
    sh.note_read(&name);
    let page = sh.host().borrow_mut().page(&name);
    if page.is_empty() {
        one(Value::Nil)
    } else {
        variant_value(c.lua, &Variant::Map(page))
    }
}

fn blocks(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    if !is_table(a, 0) {
        return Err("brulion.blocks: argument 1 must be a query table".into());
    }
    let value = arg_value(a, 0, "brulion.blocks")?;
    let mut query = BlockQuery {
        page: value.get("page").to_qstring(),
        tag: tag_name(&value.get("tag").to_qstring()).to_lowercase(),
        journal_only: value.get("journal").to_bool(),
        from: value.get("from").to_qstring().trim().to_string(),
        to: value.get("to").to_qstring().trim().to_string(),
        props: Vec::new(),
    };
    query.props = props_from(&value.get("prop"))
        .ok_or("brulion.blocks: prop must be a text or a list of texts")?;
    if query.page.is_empty() && query.tag.is_empty() && query.props.is_empty() {
        return Err("brulion.blocks: the query needs a page, a tag or a prop".into());
    }
    // A day that is none ("2026-11-31", "yesterday") must not read as "no limit": the script would
    // get the blocks of every day and never know.
    for day in [&query.from, &query.to] {
        if !day.is_empty() && parse_day(day).is_none() {
            return Err(format!("brulion.blocks: invalid date: {day}"));
        }
    }
    if query.page.is_empty() {
        sh.note_read_all();
    } else {
        sh.note_read(&query.page);
    }
    let blocks = sh.host().borrow_mut().blocks(&query);
    variant_value(c.lua, &Variant::List(blocks))
}

fn search(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let text = arg_string(a, 0, "brulion.search")?;
    let limit = if is_none(a, 1) {
        20.0
    } else {
        arg_number(a, 1, "brulion.search")?
    };
    sh.note_read_all();
    let hits = sh
        .host()
        .borrow_mut()
        .search(&text, count_from(limit, 1, 200, 20) as usize);
    variant_value(c.lua, &Variant::List(hits))
}

fn query(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let source = arg_string(a, 0, "brulion.query")?;
    let limit = if is_none(a, 1) {
        50.0
    } else {
        arg_number(a, 1, "brulion.query")?
    };
    let offset = if is_none(a, 2) {
        0.0
    } else {
        arg_number(a, 2, "brulion.query")?
    };
    sh.note_read_all();
    let first = count_from(offset, 0, 1_000_000, 0) as usize;
    let count = count_from(limit, 1, 1000, 50) as usize;
    let host = sh.host();
    let result = if first > 0 {
        host.borrow_mut().query_page(&source, count, first)
    } else {
        host.borrow_mut().query(&source, count)
    };
    match result {
        Ok(map) => variant_value(c.lua, &Variant::Map(map)),
        Err(error) => Err(format!("brulion.query: {error}")),
    }
}

fn check_extension(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.checkExtension")?;
    let content = arg_string(a, 1, "brulion.checkExtension")?;
    if name.trim().is_empty() {
        return Err("brulion.checkExtension: the page's name is empty".into());
    }
    let report = sh
        .host()
        .borrow_mut()
        .check_extension(name.trim(), &content);
    variant_value(c.lua, &Variant::Map(report))
}

fn attachments(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    sh.note_read_all();
    let files = sh.host().borrow_mut().attachments();
    strings_value(c.lua, &files)
}

fn links(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    sh.note_read_all();
    let items: Vec<Variant> = sh
        .host()
        .borrow_mut()
        .links()
        .into_iter()
        .map(|edge| {
            vmap([
                ("source", vtext(edge.source)),
                ("target", vtext(edge.target)),
                ("count", Variant::Int(edge.count as i64)),
            ])
        })
        .collect();
    variant_value(c.lua, &Variant::List(items))
}

fn revision(sh: &Rc<Shared>, _c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    sh.note_read_all();
    let revision = sh.host().borrow_mut().revision();
    one(Value::Number(revision as f64))
}

fn lines(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.lines")?;
    sh.note_read(&name);
    match sh.host().borrow_mut().lines(&name) {
        Some(lines) => variant_value(c.lua, &Variant::List(lines)),
        None => one(Value::Nil),
    }
}

fn ai_model(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    if !sh.has_permission(c.ext, "ai") {
        return Err(
            "brulion.aiModel: permission denied: ai (the page needs `uprawnienia:: ai`)".into(),
        );
    }
    let model = sh.host().borrow_mut().ai_model();
    if model.is_empty() {
        one(Value::Nil)
    } else {
        variant_value(c.lua, &Variant::Map(model))
    }
}

// ---- writing -----------------------------------------------------------------------------------------

fn write(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.write")?;
    let content = arg_string(a, 1, "brulion.write")?;
    sh.may_write(c.ext, "brulion.write")?;
    sh.host()
        .borrow_mut()
        .write(c.ext, &name, &content)
        .map_err(|e| format!("brulion.write: {e}"))?;
    one(Value::Boolean(true))
}

fn append_to_journal(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let date = arg_string(a, 0, "brulion.appendToJournal")?;
    let markdown = arg_string(a, 1, "brulion.appendToJournal")?;
    if parse_day(&date).is_none() {
        return Err(format!("brulion.appendToJournal: invalid date: {date}"));
    }
    sh.may_write(c.ext, "brulion.appendToJournal")?;
    sh.host()
        .borrow_mut()
        .append_to_journal(c.ext, &date, &markdown)
        .map_err(|e| format!("brulion.appendToJournal: {e}"))?;
    none()
}

fn replace_block(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.replaceBlock")?;
    let text = arg_string(a, 1, "brulion.replaceBlock")?;
    let task = arg_opt_string(a, 2, "brulion.replaceBlock")?;
    if text.contains('\n') || text.contains('\r') {
        return Err("brulion.replaceBlock: the text must be one line".into());
    }
    if !is_none(a, 2) && brulion_util::strings::utf16_len(&task) != 1 {
        return Err("brulion.replaceBlock: the task status must be one character".into());
    }
    sh.may_write(c.ext, "brulion.replaceBlock")?;
    let status = if is_none(a, 2) {
        None
    } else {
        Some(task.as_str())
    };
    let new_ref = sh
        .host()
        .borrow_mut()
        .replace_block(c.ext, &reference, &text, status)
        .map_err(|e| format!("brulion.replaceBlock: {e}"))?;
    text_value(c.lua, &new_ref)
}

fn append_to_page(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let page = arg_string(a, 0, "brulion.appendToPage")?;
    let markdown = arg_string(a, 1, "brulion.appendToPage")?;
    if page.trim().is_empty() {
        return Err("brulion.appendToPage: the page's name is empty".into());
    }
    sh.may_write(c.ext, "brulion.appendToPage")?;
    sh.host()
        .borrow_mut()
        .append_to_page(c.ext, page.trim(), &markdown)
        .map_err(|e| format!("brulion.appendToPage: {e}"))?;
    none()
}

fn insert_block(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.insertBlock")?;
    let markdown = arg_string(a, 1, "brulion.insertBlock")?;
    let place = arg_opt_string(a, 2, "brulion.insertBlock")?;
    let at = match place.as_str() {
        "before" => InsertAt::Before,
        "child" => InsertAt::Child,
        "" | "after" => InsertAt::After,
        _ => {
            return Err(
                "brulion.insertBlock: argument 3 is \"after\", \"before\" or \"child\"".into(),
            );
        }
    };
    if markdown.trim().is_empty() {
        return Err("brulion.insertBlock: nothing to insert".into());
    }
    sh.may_write(c.ext, "brulion.insertBlock")?;
    let new_ref = sh
        .host()
        .borrow_mut()
        .insert_block(c.ext, &reference, &markdown, at)
        .map_err(|e| format!("brulion.insertBlock: {e}"))?;
    text_value(c.lua, &new_ref)
}

fn remove_block(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.removeBlock")?;
    sh.may_write(c.ext, "brulion.removeBlock")?;
    sh.host()
        .borrow_mut()
        .remove_block(c.ext, &reference)
        .map_err(|e| format!("brulion.removeBlock: {e}"))?;
    none()
}

fn set_task(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.setTask")?;
    let status = arg_string(a, 1, "brulion.setTask")?;
    if brulion_util::strings::utf16_len(&status) != 1 {
        return Err("brulion.setTask: the task status must be one character".into());
    }
    sh.may_write(c.ext, "brulion.setTask")?;
    let new_ref = sh
        .host()
        .borrow_mut()
        .set_task(c.ext, &reference, &status)
        .map_err(|e| format!("brulion.setTask: {e}"))?;
    text_value(c.lua, &new_ref)
}

fn set_property(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.setProperty")?;
    let key = arg_string(a, 1, "brulion.setProperty")?;
    let value = match a.get(2) {
        Some(v @ (Value::Integer(_) | Value::Number(_))) => {
            crate::convert::number_to_variant(as_number(v).unwrap_or(0.0)).to_qstring()
        }
        _ => arg_opt_string(a, 2, "brulion.setProperty")?,
    };
    if value.contains('\n') || value.contains('\r') {
        return Err("brulion.setProperty: the value must be one line".into());
    }
    sh.may_write(c.ext, "brulion.setProperty")?;
    let new_ref = sh
        .host()
        .borrow_mut()
        .set_property(c.ext, &reference, key.trim(), &value)
        .map_err(|e| format!("brulion.setProperty: {e}"))?;
    text_value(c.lua, &new_ref)
}

fn set_properties(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    const PAIRS: &str = "brulion.setProperties: argument 2 must be a list of { key, value } pairs";
    let reference = arg_string(a, 0, "brulion.setProperties")?;
    if !is_table(a, 1) {
        return Err(PAIRS.into());
    }
    let value = arg_value(a, 1, "brulion.setProperties")?;
    let mut props: Vec<(String, String)> = Vec::new();
    for v in value.to_list() {
        let pair = v.to_list();
        if pair.is_empty() || pair.len() > 2 || !pair[0].is_text() {
            return Err(PAIRS.into());
        }
        let mut text = String::new();
        if pair.len() == 2 {
            let x = &pair[1];
            match x {
                Variant::Int(_) | Variant::Double(_) => {
                    text = crate::convert::number_to_variant(x.to_f64()).to_qstring();
                }
                Variant::String(s) => text = s.clone(),
                Variant::Null => {}
                _ => return Err("brulion.setProperties: a value must be a text or a number".into()),
            }
        }
        if text.contains('\n') || text.contains('\r') {
            return Err("brulion.setProperties: the value must be one line".into());
        }
        props.push((pair[0].to_qstring().trim().to_string(), text));
    }
    if props.len() > 64 {
        return Err("brulion.setProperties: at most 64 properties at once".into());
    }
    sh.may_write(c.ext, "brulion.setProperties")?;
    let new_ref = if props.is_empty() {
        reference
    } else {
        sh.host()
            .borrow_mut()
            .set_properties(c.ext, &reference, &props)
            .map_err(|e| format!("brulion.setProperties: {e}"))?
    };
    text_value(c.lua, &new_ref)
}

fn replace_line(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.replaceLine")?;
    let text = arg_string(a, 1, "brulion.replaceLine")?;
    if text.contains('\n') || text.contains('\r') {
        return Err("brulion.replaceLine: the text must be one line".into());
    }
    sh.may_write(c.ext, "brulion.replaceLine")?;
    let new_ref = sh
        .host()
        .borrow_mut()
        .replace_line(c.ext, &reference, &text)
        .map_err(|e| format!("brulion.replaceLine: {e}"))?;
    text_value(c.lua, &new_ref)
}

fn insert_line(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.insertLine")?;
    let text = arg_string(a, 1, "brulion.insertLine")?;
    let place = arg_opt_string(a, 2, "brulion.insertLine")?;
    if !place.is_empty() && place != "after" && place != "before" {
        return Err("brulion.insertLine: argument 3 is \"after\" or \"before\"".into());
    }
    sh.may_write(c.ext, "brulion.insertLine")?;
    let new_ref = sh
        .host()
        .borrow_mut()
        .insert_lines(c.ext, &reference, &text, place == "before")
        .map_err(|e| format!("brulion.insertLine: {e}"))?;
    text_value(c.lua, &new_ref)
}

fn remove_line(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let reference = arg_string(a, 0, "brulion.removeLine")?;
    sh.may_write(c.ext, "brulion.removeLine")?;
    sh.host()
        .borrow_mut()
        .remove_line(c.ext, &reference)
        .map_err(|e| format!("brulion.removeLine: {e}"))?;
    none()
}

// ---- the device ---------------------------------------------------------------------------------------

fn today(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let today = sh.host().borrow_mut().today();
    text_value(c.lua, &today)
}

fn now(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let now = sh.host().borrow_mut().now();
    text_value(c.lua, &now)
}

fn week_start(sh: &Rc<Shared>, _c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let day = sh.host().borrow_mut().week_start();
    one(Value::Number(if (1..=7).contains(&day) {
        day as f64
    } else {
        1.0
    }))
}

fn lang(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let language = sh.host().borrow_mut().language();
    text_value(c.lua, &language)
}

fn ui_lang(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let language = sh.host().borrow_mut().ui_language();
    text_value(c.lua, &language)
}

fn log(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let message = arg_string(a, 0, "brulion.log")?;
    sh.host().borrow_mut().log(c.ext, left(&message, 4000));
    none()
}

fn status(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let text = arg_opt_string(a, 0, "brulion.status")?;
    sh.host()
        .borrow_mut()
        .status(c.ext, left(&simplified(&text), 300));
    none()
}

fn timer(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let seconds = arg_number(a, 0, "brulion.timer")?;
    let mut spec = TimerSpec::default();
    if is_table(a, 1) {
        // brulion.timer(seconds, { label = …, message = … })
        let options = arg_value(a, 1, "brulion.timer")?;
        for key in ["label", "message"] {
            let v = options.get(key);
            if !matches!(v, Variant::Null) && !v.is_text() {
                return Err(format!("brulion.timer: {key} must be a text"));
            }
        }
        spec.label = options.get("label").to_qstring();
        spec.message = options.get("message").to_qstring();
    } else {
        spec.label = arg_opt_string(a, 1, "brulion.timer")?;
    }
    if !seconds.is_finite() || !(1.0..=86400.0).contains(&seconds) {
        return Err("brulion.timer: seconds must be between 1 and 86400".into());
    }
    sh.may_change("brulion.timer")?;
    spec.seconds = seconds.round() as i64;
    // What a notification and a banner show: one line each, of a length they have room for.
    spec.label = cut_text(&simplified(&spec.label), QuestionLimits::TIMER_LABEL);
    spec.message = cut_text(&simplified(&spec.message), QuestionLimits::TIMER_MESSAGE);
    sh.host().borrow_mut().start_timer(c.ext, &spec);
    none()
}

fn stop_timer(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    sh.may_change("brulion.stopTimer")?;
    sh.host().borrow_mut().stop_timer(c.ext);
    none()
}

fn notify(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    // brulion.notify(text) or brulion.notify(text, { title = …, page = … }): true, or false and
    // why not. Only arguments of the wrong kind raise; a notification that is not shown is an
    // answer.
    let mut spec = NotifySpec {
        text: arg_string(a, 0, "brulion.notify")?,
        ..NotifySpec::default()
    };
    if !is_none(a, 1) {
        if !is_table(a, 1) {
            return Err(format!(
                "brulion.notify: argument 2 must be a table, not {}",
                arg_type(a, 1)
            ));
        }
        let options = arg_value(a, 1, "brulion.notify")?;
        for key in ["title", "page"] {
            let v = options.get(key);
            if !matches!(v, Variant::Null) && !v.is_text() {
                return Err(format!("brulion.notify: {key} must be a text"));
            }
        }
        spec.title = options.get("title").to_qstring();
        spec.page = options.get("page").to_qstring();
    }
    let why: Option<String> = if sh.no_writes() {
        Some("not from a macro or a template variable".into())
    } else if sh.loading() {
        Some("not while the extension loads".into())
    } else {
        spec.text = cut_text(spec.text.trim(), QuestionLimits::NOTIFY_TEXT);
        spec.title = cut_text(&simplified(&spec.title), QuestionLimits::NOTIFY_TITLE);
        spec.page = spec.page.trim().to_string();
        if spec.text.is_empty() {
            Some("empty".into())
        } else {
            sh.host().borrow_mut().notify(c.ext, &spec).err()
        }
    };
    match why {
        None => one(Value::Boolean(true)),
        Some(why) => {
            let mut out = vec![Value::Boolean(false)];
            out.extend(text_value(c.lua, &why)?);
            Ok(out)
        }
    }
}

// ---- helpers ---------------------------------------------------------------------------------------------

fn days_between(_sh: &Rc<Shared>, _c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let x = arg_string(a, 0, "brulion.daysBetween")?;
    let y = arg_string(a, 1, "brulion.daysBetween")?;
    match (parse_day(&x), parse_day(&y)) {
        (Some(from), Some(to)) => one(Value::Number(days_to(from, to) as f64)),
        _ => Err(format!("brulion.daysBetween: invalid date: {x} / {y}")),
    }
}

fn sorted(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let Some(Value::Table(table)) = a.first() else {
        return Err("brulion.sorted: argument 1 must be a list of strings".into());
    };
    let n = table.raw_len();
    if n > 100_000 {
        return Err("brulion.sorted: at most 100000 strings".into());
    }
    let mut list: Vec<String> = Vec::with_capacity(n);
    for i in 1..=n {
        match table.raw_get::<Value>(i) {
            Ok(Value::String(s)) => list.push(lua_text(&s)),
            _ => return Err(format!("brulion.sorted: item {i} is not a string")),
        }
    }
    list.sort_by(|x, y| brulion_text::compare_names(x, y));
    strings_value(c.lua, &list)
}

fn fold(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let s = arg_string(a, 0, "brulion.fold")?;
    text_value(c.lua, &simplified(&brulion_text::fold_key(&s)))
}

fn format_number_text(value: f64, decimals: i64, comma: bool) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "—".into()
        } else if value > 0.0 {
            "∞".into()
        } else {
            "−∞".into()
        };
    }
    let decimals = decimals.clamp(0, 10) as usize;
    let mut s = brulion_qt::number_f(value, decimals);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    if comma {
        s = s.replace('.', ",");
    }
    s
}

fn format_number(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let value = arg_number(a, 0, "brulion.formatNumber")?;
    let decimals = if is_none(a, 1) {
        2.0
    } else {
        arg_number(a, 1, "brulion.formatNumber")?
    };
    let language = sh.host().borrow_mut().language();
    let comma = brulion_dates::decimal_comma(ui_locale_or(&language));
    text_value(
        c.lua,
        &format_number_text(value, count_from(decimals, 0, 10, 2), comma),
    )
}

fn add_days_impl(c: &Ctx<'_>, a: &[Value], months: bool) -> ApiResult {
    let function = if months {
        "brulion.addMonths"
    } else {
        "brulion.addDays"
    };
    let date = arg_string(a, 0, function)?;
    let n = arg_number(a, 1, function)?;
    let Some(day) = parse_day(&date) else {
        return Err(format!("{function}: invalid date: {date}"));
    };
    if !n.is_finite() || n != n.floor() || n.abs() > if months { 120_000.0 } else { 3_660_000.0 } {
        return Err(format!("{function}: the count must be a whole number"));
    }
    let result = if months {
        add_months(day, n as i64)
    } else {
        add_days(day, n as i64)
    };
    match result {
        Some(r) if (1..=9999).contains(&r.year()) => text_value(c.lua, &iso_date(r)),
        _ => Err(format!("{function}: the date is out of range")),
    }
}

fn add_days_fn(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    add_days_impl(c, a, false)
}

fn add_months_fn(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    add_days_impl(c, a, true)
}

fn weekday(_sh: &Rc<Shared>, _c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let date = arg_string(a, 0, "brulion.weekday")?;
    match parse_day(&date) {
        Some(day) => one(Value::Number(f64::from(day_of_week(day)))),
        None => Err(format!("brulion.weekday: invalid date: {date}")),
    }
}

fn name_impl(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value], month: bool) -> ApiResult {
    let function = if month {
        "brulion.monthName"
    } else {
        "brulion.weekdayName"
    };
    let n = arg_number(a, 0, function)?;
    let form = arg_opt_string(a, 1, function)?;
    let high = if month { 12.0 } else { 7.0 };
    if n != n.floor() || n < 1.0 || n > high {
        return Err(format!(
            "{function}: argument 1 must be a whole number from 1 to {}",
            high as i64
        ));
    }
    let name_form = match form.as_str() {
        "short" => NameForm::Short,
        "of" => NameForm::Genitive,
        "" | "full" => NameForm::Nominative,
        _ => {
            return Err(format!(
                "{function}: the form is \"full\", \"short\" or \"of\""
            ));
        }
    };
    let language = sh.host().borrow_mut().ui_language();
    let locale = ui_locale_or(&language);
    let name = if month {
        month_name(n as i64, locale, name_form)
    } else {
        weekday_name(n as i64, locale, name_form)
    };
    text_value(c.lua, name)
}

fn weekday_name_fn(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    name_impl(sh, c, a, false)
}

fn month_name_fn(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    name_impl(sh, c, a, true)
}

fn lower(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let s = arg_string(a, 0, "brulion.lower")?;
    text_value(
        c.lua,
        &brulion_util::unicode::case_fold(&brulion_util::unicode::nfc(&s)),
    )
}

fn plain(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let s = arg_string(a, 0, "brulion.plain")?;
    text_value(c.lua, &plain_words(&s))
}

fn frequency_name(freq: brulion_dates::Freq) -> &'static str {
    match freq {
        brulion_dates::Freq::Day => "day",
        brulion_dates::Freq::Week => "week",
        brulion_dates::Freq::Month => "month",
        brulion_dates::Freq::Year => "year",
    }
}

/// A rule as a script sees it.
pub(crate) fn rule_map(rule: &RecurrenceRule) -> Variant {
    let mut map = VariantMap::new();
    map.insert("every".into(), vtext(frequency_name(rule.freq)));
    map.insert("interval".into(), Variant::Int(rule.interval));
    if !rule.weekdays.is_empty() {
        map.insert(
            "weekdays".into(),
            Variant::List(rule.weekdays.iter().map(|d| Variant::Int(*d)).collect()),
        );
    }
    if let Some(day) = rule.month_day {
        map.insert("monthDay".into(), Variant::Int(day));
    }
    if rule.last_day_of_month {
        map.insert("lastDay".into(), Variant::Bool(true));
    }
    if rule.weekdays_only {
        map.insert("workdays".into(), Variant::Bool(true));
    }
    if rule.when_done {
        map.insert("whenDone".into(), Variant::Bool(true));
    }
    Variant::Map(map)
}

/// `QVariant::toInt(&ok)`.
fn to_int(v: &Variant) -> Option<i64> {
    match v {
        Variant::Bool(b) => Some(i64::from(*b)),
        Variant::Int(n) => Some(*n),
        Variant::Double(d) if d.is_finite() => Some(d.round() as i64),
        Variant::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// A rule as `rule_map` gives it (or a script builds it); an error message when it is none.
fn rule_from(map: &VariantMap) -> Result<RecurrenceRule, String> {
    let mut rule = RecurrenceRule::default();
    let every = map
        .get("every")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    rule.freq = match every.as_str() {
        "day" => brulion_dates::Freq::Day,
        "week" => brulion_dates::Freq::Week,
        "month" => brulion_dates::Freq::Month,
        "year" => brulion_dates::Freq::Year,
        _ => return Err("every must be \"day\", \"week\", \"month\" or \"year\"".into()),
    };
    let interval = map.get("interval").cloned().unwrap_or(Variant::Int(1));
    match to_int(&interval) {
        Some(n) if (1..=999).contains(&n) => rule.interval = n,
        _ => return Err("interval must be a whole number from 1 to 999".into()),
    }
    for d in map
        .get("weekdays")
        .map(VariantExt::to_list)
        .unwrap_or_default()
    {
        match to_int(&d) {
            Some(day) if (1..=7).contains(&day) => {
                if !rule.weekdays.contains(&day) {
                    rule.weekdays.push(day);
                }
            }
            _ => return Err("weekdays are numbers from 1 (Monday) to 7 (Sunday)".into()),
        }
    }
    rule.weekdays.sort_unstable();
    if let Some(day) = map.get("monthDay") {
        match to_int(day) {
            Some(d) if (1..=31).contains(&d) => rule.month_day = Some(d),
            _ => return Err("monthDay must be a day from 1 to 31".into()),
        }
    }
    rule.last_day_of_month = map.get("lastDay").is_some_and(VariantExt::to_bool);
    rule.weekdays_only = map.get("workdays").is_some_and(VariantExt::to_bool);
    rule.when_done = map.get("whenDone").is_some_and(VariantExt::to_bool);
    Ok(rule)
}

fn parse_recurrence_fn(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let s = arg_string(a, 0, "brulion.parseRecurrence")?;
    match parse_recurrence(&s) {
        Some(rule) => variant_value(c.lua, &rule_map(&rule)),
        None => one(Value::Nil),
    }
}

fn parse_weekdays(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let s = arg_string(a, 0, "brulion.parseWeekdays")?;
    let days = parse_weekday_list(&s);
    if days.is_empty() {
        return one(Value::Nil);
    }
    variant_value(
        c.lua,
        &Variant::List(days.into_iter().map(Variant::Int).collect()),
    )
}

fn format_recurrence_fn(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    if !is_table(a, 0) {
        return Err(
            "brulion.formatRecurrence: argument 1 must be a rule ({ every = \"week\", … })".into(),
        );
    }
    let value = arg_value(a, 0, "brulion.formatRecurrence")?;
    let mut language = arg_opt_string(a, 1, "brulion.formatRecurrence")?;
    let rule = rule_from(&value.to_map()).map_err(|e| format!("brulion.formatRecurrence: {e}"))?;
    if language.is_empty() {
        language = sh.host().borrow_mut().ui_language();
    } else if ui_locale_for(&language).is_none() {
        let codes: Vec<String> = ui_locales()
            .iter()
            .map(|l| format!("\"{}\"", language_code(*l)))
            .collect();
        return Err(format!(
            "brulion.formatRecurrence: the language is one of the app's: {}",
            codes.join(", ")
        ));
    }
    text_value(c.lua, &format_recurrence(&rule, ui_locale_or(&language)))
}

/// "H:mm" or "H:mm:ss" (Qt's formats): the time as seconds of the day.
fn parse_hms(s: &str) -> Option<(i8, i8, i8)> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let num = |p: &str, max_len: usize| -> Option<i8> {
        if p.is_empty() || p.len() > max_len || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse::<i8>().ok()
    };
    let hour = num(parts[0], 2)?;
    let minute = if parts[1].len() == 2 {
        num(parts[1], 2)?
    } else {
        return None;
    };
    let second = if parts.len() == 3 {
        if parts[2].len() == 2 {
            num(parts[2], 2)?
        } else {
            return None;
        }
    } else {
        0
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

fn to_utc(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let original = arg_string(a, 0, "brulion.toUtc")?;
    let t = original.trim();
    let head: String = t.chars().take(10).collect();
    let rest: Vec<char> = t.chars().collect();
    let date = parse_day(&head);
    let mut time = Some((0i8, 0i8, 0i8));
    if rest.len() > 10 {
        let tail: String = rest[11.min(rest.len())..].iter().collect();
        time = parse_hms(tail.trim());
    }
    let separator_ok = rest.len() <= 10 || rest[10] == ' ' || rest[10] == 'T';
    let (Some(date), Some((h, m, s)), true) = (date, time, separator_ok) else {
        return Err(format!("brulion.toUtc: not a date and time: {original}"));
    };
    let local = date.at(h, m, s, 0);
    let timestamp = jiff::tz::TimeZone::system()
        .to_timestamp(local)
        .map_err(|_| format!("brulion.toUtc: not a date and time: {original}"))?;
    let utc = jiff::tz::TimeZone::UTC.to_datetime(timestamp);
    text_value(
        c.lua,
        &format!(
            "{}T{:02}:{:02}:{:02}.000Z",
            iso_date(utc.date()),
            utc.hour(),
            utc.minute(),
            utc.second()
        ),
    )
}

fn from_utc(_sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    use brulion_qt::IsoZone;
    let text = arg_string(a, 0, "brulion.fromUtc")?;
    let Some(at) = brulion_qt::date_time_from_iso(text.trim()) else {
        return one(Value::Nil);
    };
    // Only a time with its zone ("Z", "+01:00") is a moment: anything else is nil.
    let offset = match at.zone {
        IsoZone::Local => return one(Value::Nil),
        IsoZone::Utc => 0,
        IsoZone::Offset(s) => s,
    };
    let Some(date) = make_date(i64::from(at.year), i64::from(at.month), i64::from(at.day)) else {
        return one(Value::Nil);
    };
    let civil = date.at(at.hour as i8, at.minute as i8, at.second as i8, 0);
    let Ok(offset) = jiff::tz::Offset::from_seconds(offset) else {
        return one(Value::Nil);
    };
    let Ok(timestamp) = jiff::tz::TimeZone::fixed(offset).to_timestamp(civil) else {
        return one(Value::Nil);
    };
    let local = jiff::tz::TimeZone::system().to_datetime(timestamp);
    text_value(
        c.lua,
        &format!(
            "{} {:02}:{:02}",
            iso_date(local.date()),
            local.hour(),
            local.minute()
        ),
    )
}

// ---- data ----------------------------------------------------------------------------------------------------

fn data(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let name = arg_string(a, 0, "brulion.data")?;
    let key = if is_none(a, 1) {
        None
    } else {
        Some(arg_string(a, 1, "brulion.data")?)
    };
    let stored = sh
        .st
        .borrow()
        .loaded
        .get(c.ext)
        .and_then(|l| l.data.get(&name).cloned());
    let mut value = match stored {
        None => Variant::Null,
        // A file: read and parsed when first asked for, kept until drop_data().
        Some(
            file @ (DataValue::File(_)
            | DataValue::Embedded { .. }
            | DataValue::EmbeddedCompressed { .. }),
        ) => {
            let key = match &file {
                DataValue::File(path) => path.clone(),
                DataValue::Embedded { name, .. } | DataValue::EmbeddedCompressed { name, .. } => {
                    format!("embedded:{name}")
                }
                DataValue::Value(_) => String::new(),
            };
            let held = sh.st.borrow().data_files.get(&key).cloned();
            match held {
                Some(v) => v,
                None => {
                    let v = resolved_data(&file);
                    sh.st.borrow_mut().data_files.insert(key, v.clone());
                    v
                }
            }
        }
        Some(DataValue::Value(v)) => v,
    };
    // brulion.data(name, key): one entry of a record (the gym's instructions of one exercise),
    // without crossing the whole record into the script.
    if let Some(key) = key {
        value = value.get(&key);
    }
    variant_value(c.lua, &value)
}

// ---- questions --------------------------------------------------------------------------------------------------

fn cannot_wait(sh: &Rc<Shared>, c: &Ctx<'_>, function: &str) -> Result<(), String> {
    if c.lua.current_thread().to_pointer() != sh.timing.running.get() {
        return Err(format!(
            "{function}: cannot wait for an answer here (inside a coroutine or a library callback)"
        ));
    }
    Ok(())
}

fn ask_with(sh: &Rc<Shared>, c: &Ctx<'_>, kind: &str, question: VariantMap) -> ApiResult {
    cannot_wait(sh, c, &format!("brulion.{kind}"))?;
    let value = push_variant(c.lua, &Variant::Map(question), 0).map_err(|e| e.to_string())?;
    sh.st.borrow_mut().asking = Some(kind.to_string());
    Ok(vec![value])
}

fn ask(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let prompt = arg_string(a, 0, "brulion.ask")?;
    let mut q = VariantMap::new();
    q.insert("kind".into(), vtext("ask"));
    q.insert("prompt".into(), vtext(question_text(&prompt)));
    ask_with(sh, c, "ask", q)
}

fn choose(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    const FN: &str = "brulion.choose";
    let prompt = arg_string(a, 0, FN)?;
    let mut q = VariantMap::new();
    q.insert("kind".into(), vtext("choose"));
    q.insert("prompt".into(), vtext(question_text(&prompt)));
    let options = arg_value(a, 1, FN)?;
    let empty_table = matches!(&options, Variant::Map(m) if m.is_empty()) && is_table(a, 1);
    if !matches!(options, Variant::List(_)) && !empty_table {
        return Err(format!("{FN}: argument 2 must be a list of strings"));
    }
    let list = options.to_list();
    // A list a dialog can show, of options a tap can give back as they are (never cut).
    if list.len() > QuestionLimits::OPTIONS {
        return Err(format!("{FN}: at most {} options", QuestionLimits::OPTIONS));
    }
    let mut texts: Vec<String> = Vec::new();
    for (i, item) in list.iter().enumerate() {
        if !matches!(
            item,
            Variant::String(_) | Variant::Int(_) | Variant::Double(_)
        ) {
            return Err(format!("{FN}: option {} is not a string", i + 1));
        }
        let text = item.to_qstring();
        if brulion_util::strings::utf16_len(&text) > QuestionLimits::OPTION {
            return Err(format!(
                "{FN}: option {} is longer than {} characters",
                i + 1,
                QuestionLimits::OPTION
            ));
        }
        texts.push(text);
    }
    q.insert("options".into(), Variant::StringList(texts));
    ask_with(sh, c, "choose", q)
}

fn form(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    const FN: &str = "brulion.form";
    let title = arg_string(a, 0, FN)?;
    let fields = arg_value(a, 1, FN)?;
    let empty_table = matches!(&fields, Variant::Map(m) if m.is_empty()) && is_table(a, 1);
    if !matches!(fields, Variant::List(_)) && !empty_table {
        return Err(format!("{FN}: argument 2 must be a list of fields"));
    }
    let list = fields.to_list();
    if list.len() > QuestionLimits::FIELDS {
        return Err(format!("{FN}: at most {} fields", QuestionLimits::FIELDS));
    }
    // What the dialog shows of each field, cut to the room it has.
    let mut shown: Vec<Variant> = Vec::new();
    for f in &list {
        let mut field = f.to_map();
        for (key, max) in [
            ("label", QuestionLimits::LABEL),
            ("unit", 20),
            ("placeholder", QuestionLimits::LABEL),
        ] {
            if let Some(v) = field.get(key).cloned() {
                field.insert(
                    key.into(),
                    vtext(cut_text(&simplified(&v.to_qstring()), max)),
                );
            }
        }
        if let Some(Variant::String(s)) = field.get("value").cloned() {
            field.insert("value".into(), vtext(cut_text(&s, QuestionLimits::VALUE)));
        }
        shown.push(Variant::Map(field));
    }
    let mut q = VariantMap::new();
    q.insert("kind".into(), vtext("form"));
    q.insert("title".into(), vtext(question_text(&title)));
    q.insert("fields".into(), Variant::List(shown));
    ask_with(sh, c, "form", q)
}

fn ai(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    if !sh.has_permission(c.ext, "ai") {
        return Err("brulion.ai: permission denied: ai (the page needs `uprawnienia:: ai`)".into());
    }
    let request = match a.first() {
        Some(Value::String(s)) => vmap([("prompt", vtext(lua_text(s)))]),
        Some(Value::Table(_)) => {
            let request = arg_value(a, 0, "brulion.ai")?;
            if !matches!(request, Variant::Map(_)) {
                return Err(
                    "brulion.ai: the request must be a text or a table {prompt = …}".into(),
                );
            }
            request
        }
        _ => return Err("brulion.ai: argument 1 must be a text or a table {prompt = …}".into()),
    };
    cannot_wait(sh, c, "brulion.ai")?;
    let question = vmap([("kind", vtext("ai")), ("request", request)]);
    let value = push_variant(c.lua, &question, 0).map_err(|e| e.to_string())?;
    sh.st.borrow_mut().asking = Some("ai".into());
    Ok(vec![value])
}

// ---- macros and template variables ---------------------------------------------------------------------------------

/// Macros (and, apart, variables) of one extension.
const MAX_CONTRIBUTIONS: usize = 256;

fn contribution(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value], variable: bool) -> ApiResult {
    let function = if variable {
        "brulion.variable"
    } else {
        "brulion.macro"
    };
    let name = arg_string(a, 0, function)?;
    if !brulion_markdown::is_macro_name(&name) {
        return Err(format!(
            "{function}: the name \"{}\" is not one (letters, digits, -, _ and ., at most 64, the first a letter or a digit)",
            left(&name, 80)
        ));
    }
    let Some(Value::Function(func)) = a.get(1) else {
        return Err(format!("{function}: argument 2 must be a function"));
    };
    if !is_none(a, 2) && !is_table(a, 2) {
        return Err(format!(
            "{function}: argument 3 must be a table ({{ description = …, args = … }})"
        ));
    }
    let mut entry = MacroEntry {
        extension: c.ext.to_string(),
        func: func.clone(),
        description: String::new(),
        arguments: Vec::new(),
        example: String::new(),
    };
    if let Some(Value::Table(meta)) = a.get(2) {
        if let Some(d) = raw_text(meta, "description") {
            entry.description = left(&simplified(&d), 300).to_string();
        }
        if let Some(e) = raw_text(meta, "example") {
            entry.example = left(&simplified(&e), 200).to_string();
        }
        // args = "exercise" or { "habit", "days" }: the arguments' names, for the suggestions.
        match meta.raw_get::<Value>("args") {
            Ok(Value::String(s)) => entry
                .arguments
                .push(left(&simplified(&lua_text(&s)), 40).to_string()),
            Ok(Value::Table(list)) => {
                for i in 1..=list.raw_len().min(8) {
                    if let Ok(Value::String(s)) = list.raw_get::<Value>(i) {
                        entry
                            .arguments
                            .push(left(&simplified(&lua_text(&s)), 40).to_string());
                    }
                }
            }
            _ => {}
        }
    }
    let key = format!("{}/{name}", c.ext);
    let mut st = sh.st.borrow_mut();
    let map = if variable {
        &mut st.variables
    } else {
        &mut st.macros
    };
    if !map.contains_key(&key) {
        let own = map.values().filter(|m| m.extension == c.ext).count();
        if own >= MAX_CONTRIBUTIONS {
            return Err(format!(
                "{function}: at most {MAX_CONTRIBUTIONS} per extension"
            ));
        }
    }
    map.insert(key, entry);
    none()
}

fn macro_fn(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    contribution(sh, c, a, false)
}

fn variable_fn(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    contribution(sh, c, a, true)
}

// ---- shared code (brulion.require) -----------------------------------------------------------------------------------------

/// What `brulion.require`'s raw function gives back when it cannot: nil and the message (the
/// wrapper raises it at the script's line).
fn require_failed(lua: &Lua, message: &str) -> mlua::Result<MultiValue> {
    Ok(MultiValue::from_vec(vec![
        Value::Nil,
        Value::String(lua.create_string(format!("brulion.require: {message}"))?),
    ]))
}

fn install_require(sh: &Rc<Shared>, extension: &str, brulion: &Table) -> mlua::Result<()> {
    let weak = Rc::downgrade(sh);
    let ext = extension.to_string();
    let raw = sh.lua.create_function(move |lua, args: MultiValue| {
        let Some(sh) = weak.upgrade() else {
            return Ok(MultiValue::new());
        };
        let previous = lua.set_memory_limit(0).unwrap_or(0);
        let out = require_impl(&sh, lua, &ext, &args.into_vec());
        let _ = lua.set_memory_limit(previous);
        out
    })?;
    let weak = Rc::downgrade(sh);
    let ext = extension.to_string();
    let done = sh.lua.create_function(move |lua, args: MultiValue| {
        let Some(sh) = weak.upgrade() else {
            return Ok(());
        };
        let previous = lua.set_memory_limit(0).unwrap_or(0);
        require_done(&sh, &ext, &args.into_vec());
        let _ = lua.set_memory_limit(previous);
        Ok(())
    })?;
    let wrapped = sh.prelude.require.call::<Function>((raw, done))?;
    brulion.raw_set("require", wrapped)
}

fn require_impl(
    sh: &Rc<Shared>,
    lua: &Lua,
    extension: &str,
    a: &[Value],
) -> mlua::Result<MultiValue> {
    let Some(Value::String(name)) = a.first() else {
        return require_failed(
            lua,
            &format!("argument 1 must be a page's name, not {}", arg_type(a, 0)),
        );
    };
    let name = lua_text(name).trim().to_string();
    if !sh.st.borrow().loaded.contains_key(extension) || name.is_empty() {
        return require_failed(lua, "the page's name is empty");
    }
    let module = sh.host().borrow_mut().module(extension, &name);
    // A macro that requires a page read it (its extension loads again when it changes, too).
    if !module.path.is_empty()
        && let Some(reads) = sh.st.borrow_mut().reads.as_mut()
    {
        reads.paths.insert(module.path.clone());
    }
    if !module.error.is_empty() {
        return require_failed(lua, &module.error);
    }
    let (known, requiring, depth) = {
        let st = sh.st.borrow();
        let loaded = &st.loaded[extension];
        (
            loaded.module_values.get(&module.path).cloned(),
            loaded.requiring.clone(),
            loaded.requiring.len(),
        )
    };
    if let Some(value) = known {
        return Ok(MultiValue::from_vec(vec![Value::Boolean(true), value]));
    }
    if requiring.contains(&module.path) {
        let mut chain: Vec<String> = requiring
            .iter()
            .map(|p| brulion_util::paths::page_title(p).to_string())
            .collect();
        chain.push(module.title.clone());
        return require_failed(lua, &format!("a cycle: {}", chain.join(" → ")));
    }
    if depth >= QuestionLimits::REQUIRE_DEPTH {
        return require_failed(
            lua,
            &format!(
                "modules nested more than {} deep",
                QuestionLimits::REQUIRE_DEPTH
            ),
        );
    }
    // Its own globals, the requester's `brulion` and print: its code does what the requester may.
    let requester_env = sh.st.borrow().loaded[extension].env.clone();
    let env = lua.create_table()?;
    let meta = lua.create_table()?;
    meta.raw_set("__index", lua.globals())?;
    meta.raw_set("__metatable", "locked")?;
    meta.set_readonly(true);
    env.set_metatable(Some(meta))?;
    let brulion: Value = requester_env.raw_get("brulion")?;
    env.raw_set("b", brulion.clone())?;
    env.raw_set("brulion", brulion)?;
    let print: Value = requester_env.raw_get("print")?;
    env.raw_set("print", print)?;
    env.raw_set("_G", env.clone())?;
    // Leave safeenv false so Luau 0.748 resolves `_G` in this module's environment and does not
    // bypass base.luau's `pcall` / `xpcall` OOM wrappers with FASTPCALL.
    let chunk = lua
        .load(module.source.as_bytes())
        .set_name(format!("={}", module.title))
        .set_environment(env)
        .set_mode(mlua::chunk::ChunkMode::Text)
        .into_function();
    let func = match chunk {
        Ok(f) => f,
        Err(e) => {
            // (The module's own line: "Wspólne:3: …")
            return Ok(MultiValue::from_vec(vec![
                Value::Nil,
                Value::String(lua.create_string(super::error_message(&e))?),
            ]));
        }
    };
    if let Some(l) = sh.st.borrow_mut().loaded.get_mut(extension) {
        l.requiring.push(module.path.clone());
    }
    Ok(MultiValue::from_vec(vec![
        Value::Boolean(false),
        Value::Function(func),
        Value::String(lua.create_string(&module.path)?),
    ]))
}

fn require_done(sh: &Rc<Shared>, extension: &str, a: &[Value]) {
    let Some(Value::String(path)) = a.first() else {
        return;
    };
    let path = lua_text(path);
    let mut st = sh.st.borrow_mut();
    let Some(loaded) = st.loaded.get_mut(extension) else {
        return;
    };
    loaded.requiring.retain(|p| *p != path);
    if !loaded.modules.contains(&path) {
        loaded.modules.push(path.clone()); // (a module that failed too: fixing its page loads this again)
    }
    if !a.get(1).is_some_and(truthy) {
        return;
    }
    let value = match a.get(2) {
        None | Some(Value::Nil) => Value::Boolean(true),
        Some(v) => v.clone(),
    };
    loaded.module_values.insert(path, value);
}
