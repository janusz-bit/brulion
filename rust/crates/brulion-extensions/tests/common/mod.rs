//! The fake host of the engine's tests (`tst_extensions_engine.cpp`'s `FakeHost`) and helpers.
#![allow(dead_code)]

pub mod nb;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_extensions::{
    BlockQuery, Engine, Extension, Host, Limits, NotifySpec, Status, Variant, VariantMap, vmap,
    vtext,
};

pub struct FakeHost {
    pub pages_by_name: BTreeMap<String, String>,
    pub logs: Vec<String>,
    pub timers: Vec<(i64, String)>,
    pub lang: String,
    pub ui_lang: String,
    pub searched: Vec<String>,
    pub queried: Vec<String>,
    pub query_result: VariantMap,
    pub notified: Vec<(String, NotifySpec)>,
    pub notify_answer: String,
    pub last_replace: String,
    pub statuses: Vec<String>,
}

impl Default for FakeHost {
    fn default() -> Self {
        let item = vmap([
            ("page", vtext("Dom")),
            ("text", vtext("Zapłacić czynsz")),
            ("task", vtext(" ")),
            ("due", vtext("2026-11-13")),
        ]);
        let mut query_result = VariantMap::new();
        query_result.insert("total".into(), Variant::Int(1));
        query_result.insert("items".into(), Variant::List(vec![item]));
        FakeHost {
            pages_by_name: BTreeMap::new(),
            logs: Vec::new(),
            timers: Vec::new(),
            lang: "pl".into(),
            ui_lang: "en".into(),
            searched: Vec::new(),
            queried: Vec::new(),
            query_result,
            notified: Vec::new(),
            notify_answer: String::new(),
            last_replace: String::new(),
            statuses: Vec::new(),
        }
    }
}

impl Host for FakeHost {
    fn pages(&mut self, tag: &str) -> Vec<String> {
        self.pages_by_name
            .iter()
            .filter(|(_, content)| tag.is_empty() || content.contains(&format!("#{tag}")))
            .map(|(name, _)| name.clone())
            .collect()
    }

    fn read(&mut self, page: &str) -> Option<String> {
        self.pages_by_name.get(page).cloned()
    }

    fn page(&mut self, page: &str) -> VariantMap {
        if !self.pages_by_name.contains_key(page) {
            return VariantMap::new();
        }
        let mut map = VariantMap::new();
        map.insert("name".into(), vtext(page));
        map.insert("tags".into(), Variant::List(Vec::new()));
        map.insert("props".into(), Variant::Map(VariantMap::new()));
        map
    }

    fn blocks(&mut self, query: &BlockQuery) -> Vec<Variant> {
        let content = self
            .pages_by_name
            .get(&query.page)
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::new();
        for (i, text) in content.split('\n').enumerate() {
            if let Some(rest) = text.strip_prefix("- ") {
                out.push(vmap([
                    ("ref", vtext(format!("{}.md#L{}@0", query.page, i + 1))),
                    ("page", vtext(query.page.clone())),
                    ("text", vtext(rest)),
                    ("tags", Variant::List(Vec::new())),
                    ("props", Variant::Map(VariantMap::new())),
                    ("children", Variant::List(Vec::new())),
                ]));
            }
        }
        out
    }

    /// The lines of every page holding the query's text (as written), the query asked.
    fn search(&mut self, query: &str, limit: usize) -> Vec<Variant> {
        self.searched.push(query.to_string());
        let mut out = Vec::new();
        for (name, content) in &self.pages_by_name {
            if out.len() >= limit {
                break;
            }
            for (i, text) in content.split('\n').enumerate() {
                if text.contains(query) {
                    out.push(vmap([
                        ("page", vtext(name.clone())),
                        ("line", Variant::Int(i as i64 + 1)),
                        ("excerpt", vtext(text)),
                        ("ref", vtext(format!("{name}.md#L{}@0", i + 1))),
                    ]));
                }
            }
        }
        out
    }

    /// `query_result` for any query but "zła", which is none.
    fn query(&mut self, source: &str, limit: usize) -> Result<VariantMap, String> {
        self.queried.push(source.to_string());
        if source == "zła" {
            return Err("unknown filter".into());
        }
        let mut result = self.query_result.clone();
        result.insert("limit".into(), Variant::Int(limit as i64));
        Ok(result)
    }

    fn write(&mut self, _extension: &str, page: &str, content: &str) -> Result<(), String> {
        self.pages_by_name.insert(page.into(), content.into());
        Ok(())
    }

    fn append_to_journal(&mut self, _e: &str, date: &str, markdown: &str) -> Result<(), String> {
        let page = self.pages_by_name.entry(date.into()).or_default();
        if !page.is_empty() {
            page.push('\n');
        }
        page.push_str(markdown);
        Ok(())
    }

    fn replace_block(
        &mut self,
        _e: &str,
        reference: &str,
        text: &str,
        task: Option<&str>,
    ) -> Result<String, String> {
        if reference.ends_with("@stale") {
            return Err(format!("stale: {reference}"));
        }
        self.last_replace = format!("{text}|{}", task.unwrap_or("none"));
        Ok(format!("{reference}'"))
    }

    fn today(&mut self) -> String {
        "2026-11-11".into()
    }

    fn language(&mut self) -> String {
        self.lang.clone()
    }

    fn ui_language(&mut self) -> String {
        self.ui_lang.clone()
    }

    fn timer(&mut self, _e: &str, seconds: i64, label: &str) {
        self.timers.push((seconds, label.to_string()));
    }

    fn log(&mut self, extension: &str, message: &str) {
        self.logs.push(format!("{extension}: {message}"));
    }

    fn status(&mut self, extension: &str, text: &str) {
        self.statuses.push(format!("{extension}: {text}"));
    }

    /// What was asked, answered `notify_answer` ("" = shown).
    fn notify(&mut self, extension: &str, spec: &NotifySpec) -> Result<(), String> {
        self.notified.push((extension.to_string(), spec.clone()));
        if self.notify_answer.is_empty() {
            Ok(())
        } else {
            Err(self.notify_answer.clone())
        }
    }
}

/// The other tests' limits: the time limit is a wall clock, which a stalled CI runner can run out
/// in a call that takes a millisecond.
pub const ROOMY: Limits = Limits {
    timeout_ms: 5000,
    memory_bytes: 32 << 20,
};

/// The time limit of the tests of that limit (and of the other limits a script cannot catch).
pub const TIME_LIMITED: Limits = Limits {
    timeout_ms: 300,
    memory_bytes: 32 << 20,
};

pub struct Fixture {
    pub host: Rc<RefCell<FakeHost>>,
    pub engine: Engine,
}

pub fn fixture() -> Fixture {
    let host = Rc::new(RefCell::new(FakeHost::default()));
    let engine = Engine::new();
    engine
        .start(host.clone(), ROOMY)
        .expect("the engine starts");
    Fixture { host, engine }
}

/// An extension with (or without) the permission to write.
pub fn ext(id: &str, source: &str, write: bool) -> Extension {
    let e = Extension::new(id, source);
    if write { e.permissions(["write"]) } else { e }
}

pub fn load_ok(engine: &Engine, extension: &Extension) {
    let loaded = engine.load(extension);
    assert!(loaded.ok(), "{}", loaded.error);
}

pub fn run_ok(engine: &Engine, extension: &str, command: &str) -> brulion_extensions::CallResult {
    let r = engine.run_command(extension, command, &VariantMap::new());
    assert!(r.ok(), "{}", r.error);
    r
}

/// A map of the context a command gets.
pub fn ctx<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

pub fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or("")
}

pub fn assert_status(r: &brulion_extensions::CallResult, status: Status) {
    assert_eq!(r.status, status, "{}", r.error);
}

/// `QJsonDocument::fromVariant(v).toJson()` as far as the tests look at it: the text of a view
/// to search for words (strings are not escaped beyond `"`, `\\` and control characters).
pub fn json_text(v: &Variant) -> String {
    let mut out = String::new();
    write_json(v, &mut out);
    out
}

fn write_json(v: &Variant, out: &mut String) {
    match v {
        Variant::Null => out.push_str("null"),
        Variant::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Variant::Int(n) => out.push_str(&n.to_string()),
        Variant::Double(d) => out.push_str(&d.to_string()),
        Variant::String(s) => write_json_text(s, out),
        Variant::StringList(l) => {
            out.push('[');
            for (i, s) in l.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_text(s, out);
            }
            out.push(']');
        }
        Variant::List(l) => {
            out.push('[');
            for (i, item) in l.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Variant::Date(_) | Variant::DateTime(_) => write_json_text(&v.to_qstring(), out),
        Variant::Map(m) => {
            out.push('{');
            for (i, (k, item)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_text(k, out);
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

fn write_json_text(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `QCOMPARE` of doubles: equal to within what a rounding of the last digit moves.
pub fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

/// The `Variant` of a text list.
pub fn vlist<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Variant {
    Variant::List(items.into_iter().map(|s| vtext(s.as_ref())).collect())
}

/// A map from key–value pairs.
pub fn params<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}
