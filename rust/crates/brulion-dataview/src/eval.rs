//! Evaluating expressions (eval.cpp): names, fields, operators, lambdas; Dataview's ordering and
//! equality (value.cpp); values as text.

use std::any::Any;
use std::cmp::Ordering;
use std::rc::Rc;

use brulion_util::strings::{utf16_cmp, utf16_len};
use jiff::ToSpan;
use jiff::civil::{Date, DateTime};

use crate::ast::{Expr, ExprKind, ExprPtr};
use crate::context::{Context, EvalError, Options};
use crate::functions::find_builtin;
use crate::msg::{Msg, Unit, amount};
use crate::value::*;

/// Names and their values, the latest last: lambda parameters, FLATTEN and GROUP BY names.
pub type Bound = Vec<(String, Value)>;

fn latest<'b>(names: &'b Bound, name: &str) -> Option<&'b Value> {
    names.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v)
}

/// A row seen as an object: FLATTEN / GROUP BY names first (the latest wins), then the base.
#[derive(Debug)]
pub struct RowObject {
    extra: Bound,
    base: Value,
    extent: Extent,
}

impl RowObject {
    pub fn extra(&self, name: &str) -> Option<&Value> {
        latest(&self.extra, name)
    }
}

impl Object for RowObject {
    fn field(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        if let Some(v) = self.extra(key) {
            return Ok(Some(v.clone()));
        }
        if let Value::Object(o) = &self.base {
            return o.field(key, ctx);
        }
        Ok(None)
    }
    fn keys(&self, ctx: &mut Context<'_>) -> Result<Vec<String>, EvalError> {
        let mut out = match &self.base {
            Value::Object(o) => o.keys(ctx)?,
            _ => Vec::new(),
        };
        for (k, _) in &self.extra {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
        Ok(out)
    }
    fn extent(&self) -> Extent {
        self.extent
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A row while the query runs (`RowData`).
#[derive(Debug, Clone, Default)]
pub struct RowData {
    pub path: String,
    pub block: Option<usize>,
    pub base: Value,
    pub extra: Bound,
    pub group: bool,
    pub key: Value,
    pub rows: Vec<RowData>,
}

/// The row as an object: its `extra` names first, then the base object.
pub fn row_object(row: &RowData) -> Result<Value, EvalError> {
    let mut extent = fields_extent(&row.extra);
    extent.add(row.base.extent());
    Value::object(Rc::new(RowObject {
        extra: row.extra.clone(),
        base: row.base.clone(),
        extent,
    }))
}

/// A lambda: parameters, body and the names it was written among.
#[derive(Debug)]
pub struct Function {
    pub params: Vec<String>,
    pub body: ExprPtr,
    pub row: Value,
    pub bound: Bound,
    pub depth: i32,
}

impl Function {
    pub fn new(params: Vec<String>, body: ExprPtr, row: Value, bound: Bound) -> Self {
        let mut e = fields_extent(&bound);
        e.add(row.extent());
        Function {
            params,
            body,
            row,
            bound,
            depth: e.depth,
        }
    }
}

fn is_name_chain(e: &Expr) -> bool {
    match e.kind {
        ExprKind::Variable => true,
        ExprKind::Field => e.args.first().is_some_and(|a| is_name_chain(a)),
        _ => false,
    }
}

fn chain_name(e: &Expr) -> String {
    if e.kind == ExprKind::Variable {
        return e.name.clone();
    }
    format!("{}.{}", chain_name(&e.args[0]), e.name)
}

/// `std::llround` as the C++ runs it on x86-64: NaN and values past i64 give i64::MIN.
pub fn llround(x: f64) -> i64 {
    if !x.is_finite() || x >= 9.223_372_036_854_775_807e18 || x < -9.223_372_036_854_775_808e18 {
        return i64::MIN;
    }
    x.round() as i64
}

/// a + sign × b, wrapping as the C++'s unsigned arithmetic does.
fn sum(a: Duration, b: Duration, sign: i64) -> Duration {
    let part =
        |x: i64, y: i64| (x as u64).wrapping_add((sign as u64).wrapping_mul(y as u64)) as i64;
    Duration {
        months: part(a.months, b.months),
        ms: part(a.ms, b.ms),
    }
}

/// `QDate::addMonths`: the day kept, or the month's last.
fn add_months(d: Date, months: i32) -> Option<Date> {
    if months == 0 {
        return Some(d);
    }
    d.checked_add(i64::from(months).months()).ok()
}

/// The date `dur` after `d` (`d.at.addMonths(int(months)).addMSecs(ms)`); None past the dates
/// jiff knows (the C++ goes on to years Qt can still hold).
pub fn shifted(d: &DateValue, dur: Duration, ctx: &Context<'_>) -> Option<DateValue> {
    let tz = ctx.tz();
    let has_time = d.has_time || dur.ms % 86_400_000 != 0;
    let months = dur.months as i32;
    let mut at = d.at;
    if months != 0 {
        let civil = d.civil_in(tz);
        let date = add_months(civil.date(), months)?;
        at = DateAt::Civil(DateTime::from_parts(date, civil.time()));
    }
    if dur.ms != 0 {
        let base = DateValue { at, has_time }.ms_in(tz);
        let ms = base.checked_add(dur.ms)?;
        return DateValue::instant(ms, has_time);
    }
    if let DateAt::Civil(dt) = at {
        // (Past jiff's years as an instant: none.)
        jiff::Timestamp::from_millisecond(instant_of(dt, tz)).ok()?;
    }
    Some(DateValue { at, has_time })
}

fn date_or_null(d: Option<DateValue>) -> Value {
    d.map_or(Value::Null, Value::Date)
}

fn arithmetic(op: &str, a: &Value, b: &Value, ctx: &mut Context<'_>) -> Result<Value, EvalError> {
    use Value as V;
    if a.is_null() || b.is_null() {
        return Ok(V::Null);
    }
    match op {
        "+" => match (a, b) {
            (V::Number(x), V::Number(y)) => Ok(V::Number(x + y)),
            (V::String(_), _) | (_, V::String(_)) => {
                let left = to_text(a, ctx, 0)?;
                let right = to_text(b, ctx, 0)?;
                check_size(1, (utf16_len(&left) + utf16_len(&right)) as i64)?;
                ctx.text(left + &right)
            }
            (V::Date(d), V::Duration(u)) | (V::Duration(u), V::Date(d)) => {
                Ok(date_or_null(shifted(d, *u, ctx)))
            }
            (V::Duration(x), V::Duration(y)) => Ok(V::Duration(sum(*x, *y, 1))),
            (V::List(x), V::List(y)) => {
                check_size(
                    x.extent.items + y.extent.items,
                    x.extent.chars + y.extent.chars,
                )?;
                let mut items = x.items.clone();
                items.extend(y.items.iter().cloned());
                ctx.list(items)
            }
            _ => Ok(V::Null),
        },
        "-" => match (a, b) {
            (V::Number(x), V::Number(y)) => Ok(V::Number(x - y)),
            (V::Date(d), V::Duration(u)) => Ok(date_or_null(shifted(
                d,
                sum(Duration::default(), *u, -1),
                ctx,
            ))),
            (V::Date(x), V::Date(y)) => {
                let tz = ctx.tz();
                Ok(V::Duration(Duration {
                    months: 0,
                    ms: x.ms_in(tz).wrapping_sub(y.ms_in(tz)),
                }))
            }
            (V::Duration(x), V::Duration(y)) => Ok(V::Duration(sum(*x, *y, -1))),
            _ => Ok(V::Null),
        },
        "*" => {
            let scale = |d: &Duration, n: f64| {
                V::Duration(Duration {
                    months: llround(d.months as f64 * n),
                    ms: llround(d.ms as f64 * n),
                })
            };
            Ok(match (a, b) {
                (V::Number(x), V::Number(y)) => V::Number(x * y),
                (V::Duration(d), V::Number(n)) | (V::Number(n), V::Duration(d)) => scale(d, *n),
                _ => V::Null,
            })
        }
        "/" => Ok(match (a, b) {
            (V::Number(x), V::Number(y)) => {
                if *y == 0.0 {
                    V::Null
                } else {
                    V::Number(x / y)
                }
            }
            (V::Duration(d), V::Number(n)) if *n != 0.0 => V::Duration(Duration {
                months: llround(d.months as f64 / n),
                ms: llround(d.ms as f64 / n),
            }),
            _ => V::Null,
        }),
        "%" => Ok(match (a, b) {
            (V::Number(x), V::Number(y)) if *y != 0.0 => V::Number(x % y),
            _ => V::Null,
        }),
        _ => Ok(V::Null),
    }
}

fn is_comparison(op: &str) -> bool {
    matches!(op, "=" | "!=" | "<" | "<=" | ">" | ">=")
}

fn comparison(op: &str, a: &Value, b: &Value, ctx: &mut Context<'_>) -> Result<Value, EvalError> {
    if op == "=" {
        return Ok(Value::Boolean(equals(a, b, ctx)?));
    }
    if op == "!=" {
        return Ok(Value::Boolean(!equals(a, b, ctx)?));
    }
    let c = compare(a, b, ctx)?;
    Ok(Value::Boolean(match op {
        "<" => c.is_lt(),
        "<=" => c.is_le(),
        ">" => c.is_gt(),
        _ => c.is_ge(),
    }))
}

/// `a op b` as Dataview evaluates it: + - * / % and the comparisons.
pub fn apply_operator(
    op: &str,
    a: &Value,
    b: &Value,
    ctx: &mut Context<'_>,
) -> Result<Value, EvalError> {
    if is_comparison(op) {
        return comparison(op, a, b, ctx);
    }
    arithmetic(op, a, b, ctx)
}

fn date_field(d: &DateValue, key: &str, ctx: &Context<'_>) -> Value {
    let tz = ctx.tz();
    let at = d.civil_in(tz);
    let day = at.date();
    let n = |v: i64| Value::Number(v as f64);
    match key {
        "year" => n(i64::from(day.year())),
        "month" => n(i64::from(day.month())),
        "day" => n(i64::from(day.day())),
        "hour" => n(i64::from(at.hour())),
        "minute" => n(i64::from(at.minute())),
        "second" => n(i64::from(at.second())),
        "millisecond" => n(i64::from(at.millisecond())),
        "weekday" => n(i64::from(day.weekday().to_monday_one_offset())),
        "week" | "weeknumber" => n(i64::from(day.iso_week_date().week())),
        "weekyear" => n(i64::from(day.iso_week_date().year())),
        "quarter" => n(i64::from((day.month() - 1) / 3 + 1)),
        "ordinal" => n(i64::from(day.day_of_year())),
        "ts" => n(d.ms_in(tz)),
        _ => Value::Null,
    }
}

fn duration_field(d: &Duration, key: &str) -> Value {
    let days = d.months as f64 * 30.0 + d.ms as f64 / 86_400_000.0;
    Value::Number(match key {
        "years" => d.months as f64 / 12.0 + d.ms as f64 / (365.0 * 86_400_000.0),
        "months" => d.months as f64 + d.ms as f64 / (30.0 * 86_400_000.0),
        "weeks" => days / 7.0,
        "days" => days,
        "hours" => days * 24.0,
        "minutes" => days * 1440.0,
        "seconds" => days * 86400.0,
        "milliseconds" => days * 86_400_000.0,
        _ => return Value::Null,
    })
}

/// A field of a value: an object's field, a link's page field, a date's or duration's part, a
/// list's elements' fields (flattened one level). Null when missing.
pub fn field_of(value: &Value, key: &str, ctx: &mut Context<'_>) -> Result<Value, EvalError> {
    ctx.step(1)?;
    match value {
        Value::Object(o) => Ok(o.field(key, ctx)?.unwrap_or_default()),
        Value::Link(l) => {
            if l.resolved {
                let page = ctx.page(&l.path)?;
                if let Value::Object(o) = &page
                    && let Some(v) = o.field(key, ctx)?
                {
                    return Ok(v);
                }
            }
            Ok(match key {
                "path" => Value::string(l.path.clone()),
                "display" if !l.display.is_empty() => Value::string(l.display.clone()),
                "subpath" if !l.subpath.is_empty() => Value::string(l.subpath.clone()),
                "embed" => Value::Boolean(l.embed),
                _ => Value::Null,
            })
        }
        Value::List(list) => {
            let mut out: Vec<Value> = Vec::new();
            for item in &list.items {
                let v = field_of(item, key, ctx)?;
                if let Value::List(inner) = &v {
                    check_size((out.len() + inner.items.len()) as i64, 0)?;
                    out.extend(inner.items.iter().cloned());
                } else {
                    out.push(v);
                }
            }
            ctx.list(out)
        }
        Value::Date(d) => Ok(date_field(d, key, ctx)),
        Value::Duration(d) => Ok(duration_field(d, key)),
        _ => Ok(Value::Null),
    }
}

/// Call a function value with arguments.
pub fn call_function(
    f: &Function,
    args: &[Value],
    ctx: &mut Context<'_>,
) -> Result<Value, EvalError> {
    let levels = f.body.depth;
    ctx.enter_call(levels)?;
    let mut bound = f.bound.clone();
    for (i, p) in f.params.iter().enumerate() {
        bound.push((p.clone(), args.get(i).cloned().unwrap_or_default()));
    }
    let r = evaluate(&f.body, ctx, &f.row, &bound);
    ctx.leave_call(levels);
    r
}

/// Evaluate `e` for a row object (`row`; null outside rows) with `bound` names in scope.
pub fn evaluate(
    e: &Expr,
    ctx: &mut Context<'_>,
    row: &Value,
    bound: &Bound,
) -> Result<Value, EvalError> {
    ctx.step(1)?;
    match e.kind {
        ExprKind::Literal => Ok(e.value.clone()),
        ExprKind::DateWord => Ok(date_or_null(date_word(&e.name, ctx.options()))),
        ExprKind::Link => {
            let display = e.value.as_str().unwrap_or("").to_owned();
            let from = ctx.options().current_path.clone();
            Ok(Value::link(ctx.resolve_link(
                &e.name,
                &display,
                &e.raw,
                !e.params.is_empty(),
                &from,
            )))
        }
        ExprKind::Variable => {
            if let Some(v) = latest(bound, &e.name) {
                return Ok(v.clone());
            }
            if e.name == "this" {
                return ctx.this_page();
            }
            if e.name == "row" {
                return Ok(row.clone());
            }
            field_of(row, &e.name, ctx)
        }
        ExprKind::Field => {
            if is_name_chain(e)
                && let Value::Object(o) = row
                && let Some(r) = o.as_any().downcast_ref::<RowObject>()
                && let Some(v) = r.extra(&chain_name(e))
            {
                return Ok(v.clone());
            }
            let base = evaluate(&e.args[0], ctx, row, bound)?;
            field_of(&base, &e.name, ctx)
        }
        ExprKind::Index => {
            let base = evaluate(&e.args[0], ctx, row, bound)?;
            let index = evaluate(&e.args[1], ctx, row, bound)?;
            if let Value::String(s) = &index {
                ctx.step_text(s.units())?;
                return field_of(&base, &canonical_key(s), ctx);
            }
            if let (Value::Number(n), Value::List(list)) = (&index, &base) {
                let n = *n;
                if n >= 0.0 && n < list.items.len() as f64 && n == n.floor() {
                    return Ok(list.items[n as usize].clone());
                }
            }
            Ok(Value::Null)
        }
        ExprKind::Unary => {
            let v = evaluate(&e.args[0], ctx, row, bound)?;
            if e.name == "!" {
                return Ok(Value::Boolean(!v.truthy(ctx)?));
            }
            Ok(match v {
                Value::Number(n) => Value::Number(-n),
                Value::Duration(d) => Value::Duration(sum(Duration::default(), d, -1)),
                _ => Value::Null,
            })
        }
        ExprKind::Binary => {
            if e.name == "and" {
                if !evaluate(&e.args[0], ctx, row, bound)?.truthy(ctx)? {
                    return Ok(Value::Boolean(false));
                }
                return Ok(Value::Boolean(
                    evaluate(&e.args[1], ctx, row, bound)?.truthy(ctx)?,
                ));
            }
            if e.name == "or" {
                if evaluate(&e.args[0], ctx, row, bound)?.truthy(ctx)? {
                    return Ok(Value::Boolean(true));
                }
                return Ok(Value::Boolean(
                    evaluate(&e.args[1], ctx, row, bound)?.truthy(ctx)?,
                ));
            }
            let a = evaluate(&e.args[0], ctx, row, bound)?;
            let b = evaluate(&e.args[1], ctx, row, bound)?;
            if is_comparison(&e.name) {
                return comparison(&e.name, &a, &b, ctx);
            }
            arithmetic(&e.name, &a, &b, ctx)
        }
        ExprKind::Call => {
            let mut args = Vec::with_capacity(e.args.len());
            for x in &e.args {
                args.push(evaluate(x, ctx, row, bound)?);
            }
            if let Some(b) = find_builtin(&e.name) {
                return (b.call)(&args, ctx);
            }
            let f = field_of(row, &e.name, ctx)?;
            if let Value::Function(f) = &f {
                return call_function(f, &args, ctx);
            }
            Err(EvalError::Msg(Msg::NotAFunction(e.name.clone())))
        }
        ExprKind::List => {
            let mut items = Vec::with_capacity(e.args.len());
            for x in &e.args {
                items.push(evaluate(x, ctx, row, bound)?);
            }
            ctx.list(items)
        }
        ExprKind::Lambda => Value::function(Rc::new(Function::new(
            e.params.clone(),
            e.args[0].clone(),
            row.clone(),
            bound.clone(),
        ))),
    }
}

// ---- ordering and equality --------------------------------------------------------------------------

fn type_rank(v: &Value) -> i32 {
    match v {
        Value::Null => 0,
        Value::Boolean(_) => 1,
        Value::Number(_) => 2,
        Value::Duration(_) => 3,
        Value::Date(_) => 4,
        Value::String(_) => 5,
        Value::Link(_) => 6,
        Value::List(_) => 7,
        Value::Object(_) => 8,
        Value::Function(_) => 9,
    }
}

fn approx_ms(d: &Duration) -> f64 {
    d.months as f64 * 30.0 * 86_400_000.0 + d.ms as f64
}

/// Strings by `text::compareNames`, then by UTF-16 code units.
pub fn compare_strings(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    match brulion_text::compare_names(a, b) {
        Ordering::Equal => utf16_cmp(a, b),
        c => c,
    }
}

fn cmp_f64(x: f64, y: f64) -> Ordering {
    if x < y {
        Ordering::Less
    } else if y < x {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// Dataview's ordering: values of different types by type (null first), numbers, durations,
/// dates by value, strings by name order, links by path, lists element by element.
pub fn compare(a: &Value, b: &Value, ctx: &mut Context<'_>) -> Result<Ordering, EvalError> {
    let (ra, rb) = (type_rank(a), type_rank(b));
    if ra != rb {
        return Ok(ra.cmp(&rb));
    }
    Ok(match (a, b) {
        (Value::Boolean(x), Value::Boolean(y)) => x.cmp(y),
        (Value::Number(x), Value::Number(y)) => {
            if x.is_nan() || y.is_nan() {
                x.is_nan().cmp(&y.is_nan())
            } else {
                cmp_f64(*x, *y)
            }
        }
        (Value::String(x), Value::String(y)) => compare_strings(x, y),
        (Value::Date(x), Value::Date(y)) => {
            let tz = ctx.tz();
            x.ms_in(tz).cmp(&y.ms_in(tz))
        }
        (Value::Duration(x), Value::Duration(y)) => cmp_f64(approx_ms(x), approx_ms(y)),
        (Value::Link(x), Value::Link(y)) => match compare_strings(&x.path, &y.path) {
            Ordering::Equal => compare_strings(&x.subpath, &y.subpath),
            c => c,
        },
        (Value::List(x), Value::List(y)) => {
            if Rc::ptr_eq(x, y) {
                return Ok(Ordering::Equal);
            }
            for (p, q) in x.items.iter().zip(y.items.iter()) {
                let c = compare(p, q, ctx)?;
                if c != Ordering::Equal {
                    return Ok(c);
                }
            }
            x.items.len().cmp(&y.items.len())
        }
        (Value::Object(x), Value::Object(y)) => {
            if std::ptr::addr_eq(Rc::as_ptr(x), Rc::as_ptr(y)) {
                return Ok(Ordering::Equal);
            }
            let kx = x.keys(ctx)?;
            let ky = y.keys(ctx)?;
            for (p, q) in kx.iter().zip(ky.iter()) {
                let c = compare_strings(p, q);
                if c != Ordering::Equal {
                    return Ok(c);
                }
                let vx = x.field(p, ctx)?.unwrap_or_default();
                let vy = y.field(q, ctx)?.unwrap_or_default();
                let c = compare(&vx, &vy, ctx)?;
                if c != Ordering::Equal {
                    return Ok(c);
                }
            }
            kx.len().cmp(&ky.len())
        }
        (Value::Function(x), Value::Function(y)) => Rc::as_ptr(x).cmp(&Rc::as_ptr(y)),
        _ => Ordering::Equal,
    })
}

/// Equality as Dataview's `=`.
pub fn equals(a: &Value, b: &Value, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
    if type_rank(a) != type_rank(b) {
        return Ok(false);
    }
    Ok(match (a, b) {
        (Value::String(x), Value::String(y)) => x.as_str() == y.as_str(),
        (Value::Link(x), Value::Link(y)) => x.path == y.path && x.subpath == y.subpath,
        (Value::Duration(x), Value::Duration(y)) => x == y,
        _ => compare(a, b, ctx)? == Ordering::Equal,
    })
}

/// A stable sort by a "less" that can fail (a lambda's comparator may be no order at all: a merge
/// sort, which never panics on one). The first error stops it.
pub fn try_sort_by<T: Clone>(
    items: &mut Vec<T>,
    mut less: impl FnMut(&T, &T) -> Result<bool, EvalError>,
) -> Result<(), EvalError> {
    let n = items.len();
    let mut width = 1;
    while width < n {
        let mut out: Vec<T> = Vec::with_capacity(n);
        let mut start = 0;
        while start < n {
            let mid = (start + width).min(n);
            let end = (start + 2 * width).min(n);
            let (mut i, mut j) = (start, mid);
            while i < mid && j < end {
                if less(&items[j], &items[i])? {
                    out.push(items[j].clone());
                    j += 1;
                } else {
                    out.push(items[i].clone());
                    i += 1;
                }
            }
            out.extend_from_slice(&items[i..mid]);
            out.extend_from_slice(&items[j..end]);
            start = end;
        }
        *items = out;
        width *= 2;
    }
    Ok(())
}

// ---- text --------------------------------------------------------------------------------------------

/// A number as Dataview shows it: whole numbers without a fraction, else 12 significant digits.
pub fn format_number(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 {
            "Infinity".to_owned()
        } else {
            "-Infinity".to_owned()
        };
    }
    if n == n.floor() && n.abs() < 1e15 {
        return (n as i64).to_string();
    }
    brulion_qt::number_g(n, 12)
}

fn ymd(d: Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

/// A date ISO ("2026-10-15", "2026-10-15 09:30", with seconds when it has some).
pub fn format_date(d: &DateValue, ctx: &Context<'_>) -> String {
    let at = d.civil_in(ctx.tz());
    if !d.has_time {
        return ymd(at.date());
    }
    if at.second() != 0 {
        format!(
            "{} {:02}:{:02}:{:02}",
            ymd(at.date()),
            at.hour(),
            at.minute(),
            at.second()
        )
    } else {
        format!("{} {:02}:{:02}", ymd(at.date()), at.hour(), at.minute())
    }
}

/// A duration in words ("3 day(s), 2 hour(s)" without a catalog).
pub fn format_duration(d: Duration, ctx: &Context<'_>) -> String {
    let tr = ctx.tr();
    if d.months == 0 && d.ms == 0 {
        return amount(&*tr, Unit::Seconds, 0);
    }
    let months = d.months.unsigned_abs();
    let ms = d.ms.unsigned_abs();
    let mut parts = Vec::new();
    let mut add = |n: u64, unit: Unit| {
        if n != 0 {
            parts.push(amount(&*tr, unit, n as i32));
        }
    };
    add(months / 12, Unit::Years);
    add(months % 12, Unit::Months);
    add(ms / 86_400_000, Unit::Days);
    add(ms / 3_600_000 % 24, Unit::Hours);
    add(ms / 60_000 % 60, Unit::Minutes);
    add(ms / 1000 % 60, Unit::Seconds);
    if parts.is_empty() {
        parts.push(amount(&*tr, Unit::Milliseconds, (ms % 1000) as i32));
    }
    let negative = d.months < 0 || (d.months == 0 && d.ms < 0);
    format!("{}{}", if negative { "-" } else { "" }, parts.join(", "))
}

/// Text of a value for concatenation and `string()`.
pub fn to_text(value: &Value, ctx: &mut Context<'_>, depth: i32) -> Result<String, EvalError> {
    if depth >= MAX_VALUE_DEPTH && matches!(value, Value::List(_) | Value::Object(_)) {
        return Ok("…".to_owned());
    }
    Ok(match value {
        Value::Null => "null".to_owned(),
        Value::Boolean(b) => b.to_string(),
        Value::Number(n) => format_number(*n),
        Value::String(s) => s.as_str().to_owned(),
        Value::Date(d) => format_date(d, ctx),
        Value::Duration(d) => format_duration(*d, ctx),
        Value::Link(l) => {
            let mut target = if l.resolved {
                ctx.link_target(&l.path)
            } else {
                l.path.clone()
            };
            if !l.subpath.is_empty() {
                target.push('#');
                target.push_str(&l.subpath);
            }
            let display = if l.display.is_empty() {
                String::new()
            } else {
                format!("|{}", l.display)
            };
            format!("[[{target}{display}]]")
        }
        Value::List(list) => {
            let mut parts = Vec::new();
            let mut length: i64 = 0;
            for v in &list.items {
                ctx.step(1)?;
                let part = to_text(v, ctx, depth + 1)?;
                length += utf16_len(&part) as i64 + 2;
                check_size(1, length)?;
                parts.push(part);
            }
            ctx.step(length / crate::context::CHARS_PER_STEP)?;
            parts.join(", ")
        }
        Value::Object(o) => {
            let mut parts = Vec::new();
            let mut length: i64 = 0;
            for k in o.keys(ctx)? {
                ctx.step(1)?;
                let v = o.field(&k, ctx)?.unwrap_or_default();
                let part = format!("{k}: {}", to_text(&v, ctx, depth + 1)?);
                length += utf16_len(&part) as i64 + 2;
                check_size(1, length)?;
                parts.push(part);
            }
            ctx.step(length / crate::context::CHARS_PER_STEP)?;
            format!("{{ {} }}", parts.join(", "))
        }
        Value::Function(_) => "<function>".to_owned(),
    })
}

// ---- date words --------------------------------------------------------------------------------------

/// Date words of date(…).
pub fn is_date_word(word: &str) -> bool {
    matches!(
        word,
        "today" | "now" | "tomorrow" | "yesterday" | "sow" | "eow" | "som" | "eom" | "soy" | "eoy"
    )
}

pub fn date_word(word: &str, options: &Options) -> Option<DateValue> {
    let today = options.now.date();
    let day = |d: Date| DateValue::day(d);
    Some(match word {
        "now" => DateValue::civil(options.now, true),
        "today" => day(today),
        "tomorrow" => day(today.tomorrow().ok()?),
        "yesterday" => day(today.yesterday().ok()?),
        "sow" => day(brulion_dates::start_of_week(today, options.week_start)?),
        "eow" => day(brulion_dates::end_of_week(today, options.week_start)?),
        "som" => day(brulion_dates::start_of_month(today)),
        "eom" => day(brulion_dates::end_of_month(today)),
        "soy" => day(Date::new(today.year(), 1, 1).ok()?),
        "eoy" => day(Date::new(today.year(), 12, 31).ok()?),
        _ => return None,
    })
}
