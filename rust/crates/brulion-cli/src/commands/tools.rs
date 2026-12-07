//! Tools that need no notebook: `date parse` and `calc` (`commands_tools.cpp`). `calc page`,
//! `block link` and `history …` need the notebook and wait for its port.

use brulion_calc::{CalcLineResult, Scope, evaluate_calc};
use brulion_dates::{clock_time, format_human, iso_date, parse_natural_date, strip_natural_date};
use brulion_qtjson::{Object, Value};
use brulion_text_offsets::utf16_offset;
use brulion_tr::tr;
use jiff::civil::DateTime;

use crate::context::Call;
use crate::types::{CommandResult, EXIT_PARSE, EXIT_USAGE};

fn calc_line_json(r: &CalcLineResult, line_offset: i64) -> Value {
    let mut o = Object::new();
    o.insert("line", r.line as i64 + line_offset);
    o.insert("input", r.input.as_str());
    o.insert("value", r.value.as_str());
    if r.has_error() {
        o.insert("error", r.error.as_str());
    }
    if !r.assigned.is_empty() {
        o.insert("assigned", r.assigned.as_str());
    }
    if !r.label.is_empty() {
        o.insert("label", r.label.as_str());
    }
    if let Some(numeric) = r.numeric {
        o.insert("numeric", numeric);
    }
    Value::Object(o)
}

/// A calculation's non-empty lines appended to `lines` (JSON) and `text`; true when one has an
/// error.
fn append_calc_lines(
    results: &[CalcLineResult],
    line_offset: i64,
    lines: &mut Vec<Value>,
    text: &mut String,
) -> bool {
    let mut errors = false;
    for r in results {
        if r.input.trim().is_empty() {
            continue;
        }
        lines.push(calc_line_json(r, line_offset));
        errors = errors || r.has_error();
        text.push_str(&r.input);
        text.push_str("  =  ");
        if r.has_error() {
            text.push_str(&tr!("brulion::cli", "error: %1", r.error));
        } else {
            text.push_str(&r.value);
        }
        text.push('\n');
    }
    errors
}

/// `date parse <phrase>`: understands a date phrase as Brulion does.
pub fn date_parse(call: &mut Call<'_>) -> CommandResult {
    let phrase = call.str("phrase");
    let now = call.ctx.now();
    let locale = call.ctx.locale();
    let Some(found) = parse_natural_date(&phrase, &now, call.ctx.week_start(), locale) else {
        let mut details = Object::new();
        details.insert("found", false);
        details.insert("phrase", phrase.as_str());
        return call.fail(
            EXIT_PARSE,
            "date_not_understood",
            &tr!("brulion::cli", "No date in: %1", phrase),
            details,
        );
    };
    let spec = found.spec;
    let date = iso_date(spec.date);
    let time = spec.time.map(clock_time).unwrap_or_default();
    // The positions the C++ gives are UTF-16 units (R5: Rust's are bytes; converted here, where
    // they leave the program).
    let start = utf16_offset(&phrase, found.start);
    let end = utf16_offset(&phrase, found.end());
    let matched_text = phrase.get(found.range()).unwrap_or_default();
    let mut matched = Object::new();
    matched.insert("start", start as i64);
    matched.insert("length", (end - start) as i64);
    matched.insert("text", matched_text);
    let past = match spec.time {
        Some(t) => DateTime::from_parts(spec.date, t) < now.datetime,
        None => spec.date < now.date(),
    };
    let mut o = Object::new();
    o.insert("found", true);
    o.insert("date", date.as_str());
    o.insert("time", time.as_str());
    o.insert("spec", spec.to_string());
    o.insert(
        "iso",
        if spec.time.is_some() {
            format!("{date}T{time}")
        } else {
            date.clone()
        },
    );
    o.insert("human", format_human(&spec, locale, Some(now.date())));
    o.insert("past", past);
    o.insert("matched", matched);
    o.insert(
        "rest",
        strip_natural_date(&phrase, &found).trim().to_owned(),
    );
    call.ok(o, &spec.to_string())
}

/// `calc <expression>`: Brulion's calculator.
pub fn calc_eval(call: &mut Call<'_>) -> CommandResult {
    let source = call.text("expression");
    if source.trim().is_empty() {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!("brulion::cli", "What to calculate?"),
            Object::new(),
        );
    }
    let mut scope = Scope::default();
    let mut lines: Vec<Value> = Vec::new();
    let mut text = String::new();
    let results = evaluate_calc(&source, &mut scope, call.ctx.locale());
    let errors = append_calc_lines(&results, 0, &mut lines, &mut text);
    let last = lines
        .last()
        .map(|l| l.get("value").clone())
        .unwrap_or(Value::Null);
    let mut o = Object::new();
    o.insert("lines", lines);
    o.insert("value", last);
    if errors {
        return call.fail(
            EXIT_PARSE,
            "calc_error",
            &tr!("brulion::cli", "The calculation has errors"),
            o,
        );
    }
    call.ok(o, &text)
}
