//! The differential test against the C++ module: every session of `qt_oracle.txt.gz` (written by
//! `oracle/generate.py` from what `oracle/oracle.cpp` answered: generated notebooks, queries,
//! Dataview and Bases expressions — some mutated — inline queries and CALENDAR tests, run in
//! Europe/Warsaw) is run here and its dump must equal the C++'s byte for byte.
//!
//! BRULION_DATAVIEW_ORACLE_VERBOSE=1 prints every differing item, not only the first ones.

use std::io::Read;
use std::rc::Rc;

use brulion_dataview::run::{to_markdown, to_plain_text};
use brulion_dataview::*;
use brulion_index::indexcache::FileStat;
use brulion_index::{VaultConfig, VaultIndex};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn zone() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("zone")
}

fn eval_message(e: &EvalError) -> String {
    match e {
        EvalError::Costly => String::new(),
        EvalError::Msg(m) => m.english(),
    }
}

fn dump_value(v: &Value, ctx: &mut Context<'_>, depth: i32) -> String {
    if depth > 70 {
        return "…".to_owned();
    }
    match v {
        Value::Null => "N".to_owned(),
        Value::Boolean(b) => (if *b { "T" } else { "F" }).to_owned(),
        Value::Number(n) => format!("n{}", brulion_qt::number_g(*n, 17)),
        Value::String(s) => format!("s\"{}\"", s.as_str()),
        Value::Date(d) => {
            let at = d.civil_in(ctx.tz());
            format!(
                "d{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}/{}{}",
                at.year(),
                at.month(),
                at.day(),
                at.hour(),
                at.minute(),
                at.second(),
                at.millisecond(),
                d.ms_in(ctx.tz()),
                if d.has_time { "t" } else { "" }
            )
        }
        Value::Duration(d) => format!("u{}/{}", d.months, d.ms),
        Value::Link(l) => format!(
            "l[{}|{}#{}{}{}]",
            l.path,
            l.display,
            l.subpath,
            if l.embed { "!" } else { "" },
            if l.resolved { "+" } else { "-" }
        ),
        Value::List(l) => {
            let parts: Vec<String> = l
                .items
                .iter()
                .map(|i| dump_value(i, ctx, depth + 1))
                .collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(o) => {
            let r = brulion_dataview::bases::bases_type_name(v, ctx)
                .and_then(|t| Ok((t, o.keys(ctx)?)));
            match r {
                Ok((t, keys)) => format!("o{{{t}:{}}}", keys.join(",")),
                Err(e) => format!("o!{}", eval_message(&e)),
            }
        }
        Value::Function(_) => "fn".to_owned(),
    }
}

fn dump_result(r: Result<QueryResult, Msg>) -> String {
    let res = match r {
        Err(e) => return format!("ERR {}", e.english()),
        Ok(r) => r,
    };
    let kind = match res.kind {
        QueryType::List => 0,
        QueryType::Table => 1,
        QueryType::Task => 2,
        QueryType::Calendar => 3,
    };
    let mut out = vec![
        format!("T{kind} F{} #{}", res.date_field, res.total),
        format!("H{}", res.headers.join(&F.to_string())),
    ];
    let row = |row: &Row| {
        let mut s = format!("R{}{F}{}{F}", row.path, row.block.map_or(-1, |b| b as i64));
        match &row.task {
            Some(t) => s += &format!("{}{F}{}", t.line, t.text),
            None => s.push(F),
        }
        s += &format!(
            "{F}{}{F}{}",
            row.date.map_or_else(String::new, |d| d.to_string()),
            row.cells.join(&F.to_string())
        );
        s
    };
    for r in &res.rows {
        out.push(row(r));
    }
    for g in &res.groups {
        out.push(format!("G{}{F}{}", g.key, g.label));
        for r in &g.rows {
            out.push(row(r));
        }
    }
    out.join("\n")
}

fn options(f: &[&str], at: usize) -> Options {
    let now: DateTime = f[at + 1].parse().expect("now");
    Options {
        current_path: f[at].to_owned(),
        now,
        max_steps: f[at + 2].parse().expect("steps"),
        time_zone: zone(),
        stat: Some(Rc::new(|path: &str| {
            if path.starts_with('x') {
                return None;
            }
            let bytes = path.len() as i64;
            Some(FileStat {
                size: bytes * 13,
                mtime_ms: 1_761_440_400_000 + bytes * 1_800_000,
            })
        })),
        ..Options::default()
    }
}

fn session(script: &str) -> String {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.set_time_zone(zone());
    let mut out = Vec::new();
    for record in script.split(R) {
        let f: Vec<&str> = record.split(F).collect();
        match f[0] {
            "N" => index.update(f[1], f[2]),
            "Q" => {
                let mut o = options(&f, 1);
                o.default_limit = f[4].parse().expect("limit");
                out.push(match parse_query(f[5]) {
                    Err(e) => format!("PERR {}", e.english()),
                    Ok(q) => dump_result(run_query(&q, &index, &o)),
                });
            }
            "E" => {
                let syntax = if f[1] == "B" {
                    Syntax::Bases
                } else {
                    Syntax::Dataview
                };
                let o = options(&f, 2);
                let expr = match parse_expression(f[6], syntax) {
                    Err(e) => {
                        out.push(format!("PERR {}", e.english()));
                        continue;
                    }
                    Ok(e) => e,
                };
                let mut s = format!("P{}{F}{}\n", expr.property(), expr.formulas().join(","));
                let mut e = Evaluator::new(&index, o);
                let row = e.file(f[5]);
                match e.evaluate(&expr, &row, &Vec::new()) {
                    Err(m) => {
                        s += &format!(
                            "ERR {}{}",
                            m.english(),
                            if e.exhausted() { " X" } else { "" }
                        )
                    }
                    Ok(value) => {
                        let guarded = |r: Result<String, EvalError>| {
                            r.unwrap_or_else(|e| format!("THROW {}", eval_message(&e)))
                        };
                        let ctx = e.context();
                        s += &format!("V {}", dump_value(&value, ctx, 0));
                        s += &format!("\nM {}", guarded(to_markdown(&value, ctx)));
                        s += &format!("\nP {}", guarded(to_plain_text(&value, ctx)));
                    }
                }
                out.push(s);
            }
            "I" => out.push(match evaluate_inline(f[4], &index, &options(&f, 1)) {
                None => "none".to_owned(),
                Some(v) => {
                    let kind = match v.kind {
                        InlineKind::Value => 0,
                        InlineKind::Null => 1,
                        InlineKind::Error => 2,
                    };
                    format!("{kind}{F}{}{F}{}", v.markdown, v.text)
                }
            }),
            "C" => out.push((if is_calendar_query(f[1]) { "1" } else { "0" }).to_owned()),
            _ => {}
        }
    }
    out.join(&R.to_string())
}

#[test]
fn matches_the_cpp_module() {
    // (BRULION_DATAVIEW_ORACLE_FILE: another fixture, e.g. of other seeds.)
    let bytes = match std::env::var_os("BRULION_DATAVIEW_ORACLE_FILE") {
        Some(path) => std::fs::read(path).expect("fixture file"),
        None => include_bytes!("qt_oracle.txt.gz").to_vec(),
    };
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..])
        .read_to_string(&mut text)
        .expect("fixture");
    let verbose = std::env::var_os("BRULION_DATAVIEW_ORACLE_VERBOSE").is_some();
    let (mut items, mut differing, mut shown) = (0, 0, 0);
    for (n, line) in text.lines().enumerate() {
        let (input, answer) = line.split_once('\t').expect("tab");
        let script = String::from_utf8(unhex(input)).expect("utf-8");
        let expected = String::from_utf8(unhex(answer)).expect("utf-8");
        let got = session(&script);
        let asked: Vec<&str> = script
            .split(R)
            .filter(|r| !r.starts_with("N\u{1f}"))
            .collect();
        let (e, g): (Vec<&str>, Vec<&str>) = (expected.split(R).collect(), got.split(R).collect());
        assert_eq!(e.len(), g.len(), "session {n}: items");
        for (i, (x, y)) in e.iter().zip(g.iter()).enumerate() {
            items += 1;
            if x != y {
                differing += 1;
                if verbose || shown < 8 {
                    shown += 1;
                    eprintln!(
                        "session {n} item {i}: {:?}\n  C++:  {x:?}\n  Rust: {y:?}",
                        asked.get(i)
                    );
                }
            }
        }
    }
    eprintln!("{items} items, {differing} differing");
    assert_eq!(differing, 0);
}
