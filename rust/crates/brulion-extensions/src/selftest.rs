//! Hostile extensions against the engine where it runs (`selftest.h`, docs/EXTENSIONS.md "Sandbox
//! and limits"): scripts that loop for ever, backtrack, eat memory, recurse, nest requires, ask
//! with megabytes or look for a way out — each must end as the limits say, in time, and leave
//! the engine working.
//!
//! Nothing of a notebook is touched: the engine runs over a host of its own with no notes.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use crate::engine::{Engine, Extension, Limits, Status};
use crate::host::{Host, ModuleSource, Variant, VariantExt, VariantMap, vmap, vtext};
use crate::text::QuestionLimits;
use brulion_util::strings::utf16_len;

/// A host without notes: what a hostile script may reach of the app, and nothing to harm.
#[derive(Default)]
struct EmptyHost {
    last_timer_label: String,
}

impl Host for EmptyHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }
    fn page(&mut self, _page: &str) -> VariantMap {
        VariantMap::new()
    }
    fn blocks(&mut self, _query: &crate::host::BlockQuery) -> Vec<Variant> {
        Vec::new()
    }
    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }
    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, String> {
        let mut map = VariantMap::new();
        map.insert("total".into(), Variant::Int(0));
        map.insert("items".into(), Variant::List(Vec::new()));
        Ok(map)
    }
    fn write(&mut self, _e: &str, _page: &str, _content: &str) -> Result<(), String> {
        Err("nothing is written here".into())
    }
    fn append_to_journal(&mut self, _e: &str, _date: &str, _markdown: &str) -> Result<(), String> {
        Err("nothing is written here".into())
    }
    fn replace_block(
        &mut self,
        _e: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, String> {
        Err("nothing is written here".into())
    }
    fn today(&mut self) -> String {
        "2026-11-20".into()
    }
    fn language(&mut self) -> String {
        "pl".into()
    }
    fn ui_language(&mut self) -> String {
        "pl".into()
    }
    fn timer(&mut self, _e: &str, _seconds: i64, label: &str) {
        self.last_timer_label = label.to_string();
    }
    fn log(&mut self, _e: &str, _message: &str) {}
    /// Two pages that require each other, and one that never ends.
    fn module(&mut self, _requester: &str, name: &str) -> ModuleSource {
        let mut m = ModuleSource {
            id: name.into(),
            title: name.into(),
            path: format!("{name}.md"),
            ..ModuleSource::default()
        };
        match name {
            "Pętla" => m.source = "while true do end\nreturn {}".into(),
            "Ping" => m.source = "return brulion.require(\"Pong\")".into(),
            "Pong" => m.source = "return brulion.require(\"Ping\")".into(),
            _ => m.error = format!("no page named “{name}”"),
        }
        m
    }
}

struct Check {
    name: &'static str,
    /// A command's body.
    code: &'static str,
    expected: Status,
    /// In the error or the value (as text).
    contains: Option<&'static str>,
}

const fn check(name: &'static str, code: &'static str, expected: Status) -> Check {
    Check {
        name,
        code,
        expected,
        contains: None,
    }
}

fn checks() -> Vec<Check> {
    vec![
        check("a loop for ever", "while true do end", Status::Timeout),
        check(
            "a loop in pcall, retried",
            "while true do pcall(function() while true do end end) end",
            Status::Timeout,
        ),
        check(
            "a loop in an error handler",
            "xpcall(function() error('x') end, function() while true do end end)",
            Status::Timeout,
        ),
        check(
            "a loop in a coroutine",
            "local co = coroutine.wrap(function() while true do end end) co()",
            Status::Timeout,
        ),
        check(
            "a loop in a sort's comparator",
            "local t = {3, 2, 1} table.sort(t, function(a, b) while true do end end)",
            Status::Timeout,
        ),
        check(
            "pattern backtracking",
            "return string.find(string.rep('a', 60), 'a-a-a-a-a-a-a-a-a-a-a-b')",
            Status::Timeout,
        ),
        check(
            "a plain search for ever",
            "local s = string.rep('a', 2000000) local p = string.rep('a', 20000) .. 'b' while true do string.find(s, p, 1, true) end",
            Status::Timeout,
        ),
        check(
            "a string that doubles",
            "local s = 'x' while true do s = s .. s end",
            Status::OutOfMemory,
        ),
        check(
            "a table that grows",
            "local t = {} local i = 0 while true do i += 1 t[i] = {i, i, i} end",
            Status::OutOfMemory,
        ),
        check(
            "memory in pcall",
            "while true do pcall(function() local s = 'x' while true do s = s .. s end end) end",
            Status::OutOfMemory,
        ),
        check(
            "endless recursion",
            "local function f(n) return 1 + f(n + 1) end return f(1)",
            Status::StackOverflow,
        ),
        check(
            "a module that never ends",
            "return brulion.require('Pętla')",
            Status::Timeout,
        ),
        Check {
            contains: Some("a cycle"),
            ..check(
                "modules in a cycle",
                "return brulion.require('Ping')",
                Status::Error,
            )
        },
        check(
            "a megabyte of question",
            "return brulion.ask('Tytuł\\n' .. string.rep('ż', 1000000))",
            Status::Suspended,
        ),
        Check {
            contains: Some("at most 500 options"),
            ..check(
                "thousands of options",
                "local o = {} for i = 1, 5000 do o[i] = tostring(i) end return brulion.choose('Które?', o)",
                Status::Error,
            )
        },
        Check {
            contains: Some("at most 50 fields"),
            ..check(
                "a form of thousands of fields",
                "local f = {} for i = 1, 5000 do f[i] = { key = 'k' .. i, value = i } end return brulion.form('F', f)",
                Status::Error,
            )
        },
        check(
            "a timer's long label",
            "brulion.timer(60, string.rep('ą', 100000)) return 'ok'",
            Status::Ok,
        ),
        Check {
            contains: Some("true"),
            ..check(
                "no way out",
                "return tostring(loadstring == nil and load == nil and require == nil and io == nil and os.execute == nil and string.dump == nil and os.getenv == nil and os.remove == nil)",
                Status::Ok,
            )
        },
        Check {
            contains: Some("readonly"),
            ..check(
                "the library is read-only",
                "string.rep = nil",
                Status::Error,
            )
        },
        Check {
            contains: Some("readonly"),
            ..check(
                "brulion is read-only",
                "brulion.write = function() end",
                Status::Error,
            )
        },
    ]
}

/// What one hostile script did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfTestCheck {
    pub name: String,
    pub ok: bool,
    /// The status name it ended with.
    pub got: String,
    pub ms: i64,
    pub detail: String,
}

/// The report of [`hostile_self_test`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfTestReport {
    /// All ended as they must.
    pub ok: bool,
    /// "Luau 0.748"; empty when the engine did not start.
    pub engine: String,
    pub limit_ms: i64,
    pub failed: usize,
    pub memory: i64,
    pub checks: Vec<SelfTestCheck>,
    /// Why the engine did not start.
    pub error: String,
}

fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or("")
}

/// Runs every hostile script in a fresh engine (a time limit of `limit_ms` a call, 16 MB) and
/// reports each one's outcome.
pub fn hostile_self_test(limit_ms: i64) -> SelfTestReport {
    let host = Rc::new(RefCell::new(EmptyHost::default()));
    let engine = Engine::new();
    let memory: i64 = 16 << 20; // the heap every case gets
    let mut report = SelfTestReport {
        ok: false,
        engine: String::new(),
        limit_ms,
        failed: 0,
        memory: 0,
        checks: Vec::new(),
        error: String::new(),
    };
    if let Err(e) = engine.start(
        host.clone(),
        Limits {
            timeout_ms: limit_ms,
            memory_bytes: memory,
        },
    ) {
        report.error = e;
        return report;
    }
    for c in checks() {
        // A memory case must end by the memory limit: it gets twenty times the time, so a slow or
        // loaded machine never ends it by the clock first; a memory limit that does not hold
        // still shows, as a timeout.
        engine.set_limits(Limits {
            timeout_ms: if c.expected == Status::OutOfMemory {
                limit_ms * 20
            } else {
                limit_ms
            },
            memory_bytes: memory,
        });
        let x = Extension::new(
            "hostile",
            format!("brulion.command(\"run\", function(ctx)\n{}\nend)\n", c.code),
        )
        .named("Wrogie");
        let mut ok = true;
        let mut detail = String::new();
        let mut r = engine.load(&x);
        if !r.ok() {
            ok = false;
            detail = format!("did not load: {}", r.error);
        }
        let clock = Instant::now();
        if ok {
            r = engine.run_command(&x.id, "run", &VariantMap::new());
        }
        let ms = clock.elapsed().as_millis() as i64;
        let text = if r.status == Status::Ok {
            r.value.to_qstring()
        } else {
            r.error.clone()
        };
        if ok && r.status != c.expected {
            ok = false;
            detail = format!(
                "{} instead of {}: {}",
                r.status.name(),
                c.expected.name(),
                first_line(&text)
            );
        }
        if let Some(needle) = c.contains {
            if ok && !text.contains(needle) {
                ok = false;
                detail = format!("no “{needle}” in: {}", first_line(&text));
            }
        }
        if ok && r.status == Status::Suspended {
            // What a dialog gets of it: cut to what it shows.
            let shown = utf16_len(&r.value.get("prompt").to_qstring());
            if shown > QuestionLimits::TITLE + QuestionLimits::TEXT + 3 {
                ok = false;
                detail = format!("the question shows {shown} characters");
            }
            engine.cancel_call(r.call);
        }
        if ok
            && c.name == "a timer's long label"
            && utf16_len(&host.borrow().last_timer_label) > QuestionLimits::TIMER_LABEL
        {
            ok = false;
            detail = format!(
                "the label is {} characters",
                utf16_len(&host.borrow().last_timer_label)
            );
        }
        // In time: a limit that holds holds within a few of its periods, whatever the platform.
        if ok && ms > limit_ms * 20 + 2000 {
            ok = false;
            detail = format!("it took {ms} ms");
        }
        // And the engine works afterwards.
        if ok {
            let after = engine.evaluate(&x.id, "1 + 1", "after");
            if !after.ok() || after.value.to_i64() != 2 {
                ok = false;
                detail = format!("the engine is broken afterwards: {}", after.error);
            }
        }
        if !ok {
            report.failed += 1;
        }
        report.checks.push(SelfTestCheck {
            name: c.name.to_string(),
            ok,
            got: r.status.name().to_string(),
            ms,
            detail,
        });
    }
    report.ok = report.failed == 0;
    report.engine = Engine::version();
    report.memory = engine.memory_used();
    report
}

/// The report as a map (what the browser build publishes).
pub fn report_map(report: &SelfTestReport) -> Variant {
    vmap([
        ("ok", Variant::Bool(report.ok)),
        ("engine", vtext(report.engine.clone())),
        ("limitMs", Variant::Int(report.limit_ms)),
        ("failed", Variant::Int(report.failed as i64)),
        ("memory", Variant::Int(report.memory)),
        (
            "checks",
            Variant::List(
                report
                    .checks
                    .iter()
                    .map(|c| {
                        vmap([
                            ("name", vtext(c.name.clone())),
                            ("ok", Variant::Bool(c.ok)),
                            ("got", vtext(c.got.clone())),
                            ("ms", Variant::Int(c.ms)),
                            ("detail", vtext(c.detail.clone())),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}
