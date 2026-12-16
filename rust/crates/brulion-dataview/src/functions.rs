//! The built-in functions of Dataview expressions (functions.cpp): Dataview's own names and
//! behaviour; the ones that would run regular expressions or read other files are left out.

use std::rc::Rc;

use brulion_dates::qt_format::{self, QtLocale};
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode;
use jiff::civil::{Date, Time};

use crate::ast::{Expr, ExprKind};
use crate::context::{Context, EvalError};
use crate::eval::*;
use crate::run::to_plain_text;
use crate::value::*;

/// A built-in function's body.
pub type BuiltinFn = fn(&[Value], &mut Context<'_>) -> Result<Value, EvalError>;

/// A built-in function: its arity and its body.
#[derive(Debug, Clone, Copy)]
pub struct Builtin {
    pub min_args: i32,
    /// -1: any number
    pub max_args: i32,
    pub call: BuiltinFn,
}

type R = Result<Value, EvalError>;

/// The first `n` UTF-16 units of `s` (`QString::left`).
pub(crate) fn left16(s: &str, n: usize) -> &str {
    &s[..cut_length(s, n)]
}

/// `QString::mid(from, len)` in UTF-16 units, as its UTF-8 shows it: a half of a surrogate pair
/// at either end is dropped (Qt keeps it, `toUtf8()` drops it).
pub(crate) fn mid16(s: &str, from: usize, len: usize) -> &str {
    let mut a = cut_length(s, from);
    if utf16_len(&s[..a]) < from
        && let Some(c) = s[a..].chars().next()
    {
        a += c.len_utf8();
    }
    let b = cut_length(s, from.saturating_add(len)).max(a);
    &s[a..b]
}

/// `QString::number(v).rightJustified(width, '0')`.
pub(crate) fn pad(v: i64, width: usize) -> String {
    let s = v.to_string();
    let n = s.chars().count();
    if n >= width {
        s
    } else {
        format!("{}{}", "0".repeat(width - n), s)
    }
}

/// The values a function of "a list or many values" works on.
fn spread(a: &[Value]) -> &[Value] {
    match a {
        [Value::List(l)] => &l.items,
        _ => a,
    }
}

fn int_arg(v: Option<&Value>, fallback: i32) -> i32 {
    match v {
        Some(Value::Number(n)) if !n.is_nan() => n.clamp(-1e9, 1e9) as i32,
        _ => fallback,
    }
}

fn call_predicate(f: &Value, item: &Value, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
    let Value::Function(f) = f else {
        return Ok(false);
    };
    call_function(f, std::slice::from_ref(item), ctx)?.truthy(ctx)
}

fn contains_impl(
    hay: &Value,
    needle: &Value,
    cs: bool,
    ctx: &mut Context<'_>,
) -> Result<bool, EvalError> {
    ctx.step(1)?;
    let contains = |h: &str, n: &str| {
        if cs {
            h.contains(n)
        } else {
            brulion_qt::contains_ignoring_case(h, n)
        }
    };
    Ok(match hay {
        Value::String(s) => {
            ctx.step_text(s.units())?;
            needle.as_str().is_some_and(|n| contains(s, n))
        }
        Value::List(l) => {
            for item in &l.items {
                if contains_impl(item, needle, cs, ctx)? {
                    return Ok(true);
                }
            }
            false
        }
        Value::Object(o) => match needle {
            Value::String(n) => o.field(&canonical_key(n), ctx)?.is_some(),
            _ => false,
        },
        Value::Link(l) => match needle {
            Value::Link(_) => equals(hay, needle, ctx)?,
            Value::String(n) => contains(&l.path, n),
            _ => false,
        },
        _ => equals(hay, needle, ctx)?,
    })
}

/// Luxon's format tokens for dateformat().
fn format_luxon(d: &DateValue, fmt: &str, ctx: &Context<'_>) -> String {
    let at = d.civil_in(ctx.tz());
    let day = at.date();
    let iso = day.iso_week_date();
    let chars: Vec<char> = fmt.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' {
            match chars[i + 1..].iter().position(|&c| c == '\'') {
                Some(p) => {
                    out.extend(&chars[i + 1..i + 1 + p]);
                    i = i + 2 + p;
                }
                None => {
                    out.extend(&chars[i + 1..]);
                    i = chars.len();
                }
            }
            continue;
        }
        if !((ch as u32) <= 0xFFFF && unicode::is_letter(ch)) {
            out.push(ch);
            i += 1;
            continue;
        }
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == ch {
            n += 1;
        }
        let month = i64::from(day.month());
        let dow = i64::from(day.weekday().to_monday_one_offset());
        match ch {
            'y' => {
                out += &if n == 2 {
                    pad(i64::from(day.year()) % 100, 2)
                } else {
                    pad(i64::from(day.year()), n)
                }
            }
            'M' | 'L' => {
                out += &if n >= 4 {
                    qt_format::month_name(QtLocale::C, month, true).to_owned()
                } else if n == 3 {
                    qt_format::month_name(QtLocale::C, month, false).to_owned()
                } else {
                    pad(month, n)
                }
            }
            'd' => out += &pad(i64::from(day.day()), n),
            'E' | 'c' => {
                out += &if n >= 4 {
                    qt_format::day_name(QtLocale::C, dow, true).to_owned()
                } else if n == 3 {
                    qt_format::day_name(QtLocale::C, dow, false).to_owned()
                } else {
                    dow.to_string()
                }
            }
            'H' => out += &pad(i64::from(at.hour()), n),
            'h' => {
                let h = i64::from(at.hour()) % 12;
                out += &pad(if h == 0 { 12 } else { h }, n);
            }
            'm' => out += &pad(i64::from(at.minute()), n),
            's' => out += &pad(i64::from(at.second()), n),
            'S' => out += &pad(i64::from(at.millisecond()), 3),
            'a' => out += if at.hour() < 12 { "AM" } else { "PM" },
            'W' => out += &pad(i64::from(iso.week()), n),
            'k' => out += &pad(i64::from(iso.year()), n),
            'q' => out += &((month - 1) / 3 + 1).to_string(),
            'o' => out += &pad(i64::from(day.day_of_year()), n),
            _ => out.extend(std::iter::repeat_n(ch, n)),
        }
        i += n;
    }
    out
}

/// A field of a Qt format string read strictly (`QLocale::toDateTime` with time fields): the
/// fields of [`parse_with_format`]'s converted format.
#[derive(Debug, Clone, PartialEq)]
enum QtField {
    Lit(String),
    Year4,
    Year2,
    Month(usize),
    Day(usize),
    Hour24(usize),
    Hour12(usize),
    Minute(usize),
    Second(usize),
    AmPm,
}

/// `s` after `prefix`, letter case aside ([`brulion_qt::starts_with_ignoring_case`]): the
/// matched letters' own bytes are skipped, which can differ in length from the prefix's ("\u{17F}ep"
/// matches "Sep" in four bytes).
fn strip_prefix_ignoring_case<'s>(s: &'s str, prefix: &str) -> Option<&'s str> {
    if !brulion_qt::starts_with_ignoring_case(s, prefix) {
        return None;
    }
    let len = s
        .char_indices()
        .nth(prefix.chars().count())
        .map_or(s.len(), |(i, _)| i);
    Some(&s[len..])
}

/// date(text, format) with a time: the converted Qt format read field by field, numbers of one
/// or two digits (exactly two for a doubled letter), names of months, AM/PM in any case.
fn parse_date_time(text: &str, fields: &[QtField]) -> Option<(Date, Time)> {
    let (mut y, mut mo, mut d) = (1900i32, 1i32, 1i32);
    let (mut h, mut mi, mut s) = (0i32, 0i32, 0i32);
    let mut pm: Option<bool> = None;
    let mut h12 = false;
    let mut rest = text;
    let num = |rest: &mut &str, min: usize, max: usize| -> Option<i32> {
        let n = rest
            .bytes()
            .take(max)
            .take_while(u8::is_ascii_digit)
            .count();
        if n < min {
            return None;
        }
        let v = rest[..n].parse().ok()?;
        *rest = &rest[n..];
        Some(v)
    };
    for f in fields {
        match f {
            QtField::Lit(l) => rest = rest.strip_prefix(l.as_str())?,
            QtField::Year4 => y = num(&mut rest, 4, 4)?,
            QtField::Year2 => y = 1900 + num(&mut rest, 2, 2)?,
            QtField::Month(n) if *n >= 3 => {
                let long = *n == 4;
                let (m, after) = (1..=12).find_map(|m| {
                    let name = qt_format::month_name(QtLocale::C, m, long);
                    strip_prefix_ignoring_case(rest, name).map(|after| (m as i32, after))
                })?;
                mo = m;
                rest = after;
            }
            QtField::Month(n) => mo = num(&mut rest, *n, 2)?,
            QtField::Day(n) => d = num(&mut rest, *n, 2)?,
            QtField::Hour24(n) => h = num(&mut rest, *n, 2)?,
            QtField::Hour12(n) => {
                h = num(&mut rest, *n, 2)?;
                h12 = true;
            }
            QtField::Minute(n) => mi = num(&mut rest, *n, 2)?,
            QtField::Second(n) => s = num(&mut rest, *n, 2)?,
            QtField::AmPm => {
                let (is_pm, after) = strip_prefix_ignoring_case(rest, "AM")
                    .map(|after| (false, after))
                    .or_else(|| {
                        strip_prefix_ignoring_case(rest, "PM").map(|after| (true, after))
                    })?;
                pm = Some(is_pm);
                rest = after;
            }
        }
    }
    if !rest.is_empty() {
        return None;
    }
    if h12 || pm.is_some() {
        if !(1..=12).contains(&h) && h12 {
            return None;
        }
        h %= 12;
        if pm == Some(true) {
            h += 12;
        }
    }
    let date = Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(mo).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()?;
    let time = Time::new(
        i8::try_from(h).ok()?,
        i8::try_from(mi).ok()?,
        i8::try_from(s).ok()?,
        0,
    )
    .ok()?;
    Some((date, time))
}

/// date(text, format): Luxon tokens turned into a Qt format.
fn parse_with_format(text: &str, fmt: &str) -> Option<DateValue> {
    let chars: Vec<char> = fmt.chars().collect();
    let mut qt = String::new();
    let mut fields = Vec::new();
    let mut has_time = false;
    let lit = |s: &str, fields: &mut Vec<QtField>| match fields.last_mut() {
        Some(QtField::Lit(l)) => l.push_str(s),
        _ => fields.push(QtField::Lit(s.to_owned())),
    };
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == ch {
            n += 1;
        }
        let k = n.min(2);
        match ch {
            'y' => {
                qt += if n == 2 { "yy" } else { "yyyy" };
                fields.push(if n == 2 {
                    QtField::Year2
                } else {
                    QtField::Year4
                });
            }
            'M' | 'L' => {
                qt += &"M".repeat(n.min(4));
                fields.push(QtField::Month(n.min(4)));
            }
            'd' => {
                qt += &"d".repeat(k);
                fields.push(QtField::Day(k));
            }
            'H' | 'h' | 'm' | 's' => {
                qt += &ch.to_string().repeat(k);
                has_time = true;
                fields.push(match ch {
                    'H' => QtField::Hour24(k),
                    'h' => QtField::Hour12(k),
                    'm' => QtField::Minute(k),
                    _ => QtField::Second(k),
                });
            }
            'a' => {
                qt += "AP";
                fields.push(QtField::AmPm);
            }
            '\'' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&c| c == '\'')
                    .map(|p| p + i + 1);
                let stop = end.map_or(chars.len(), |e| e + 1);
                let quoted: String = chars[i..stop].iter().collect();
                qt += &quoted;
                let inner: String = chars[i + 1..end.unwrap_or(chars.len())].iter().collect();
                lit(&inner, &mut fields);
                n = stop - i;
            }
            _ => {
                if (ch as u32) <= 0xFFFF && unicode::is_letter(ch) {
                    return None;
                }
                let s: String = std::iter::repeat_n(ch, n).collect();
                qt += &s;
                lit(&s, &mut fields);
            }
        }
        i += n;
    }
    if !has_time && !qt.contains("AP") {
        let date = qt_format::parse_date(text, &qt, QtLocale::C, 1900)?;
        return Some(DateValue::day(date));
    }
    let (date, time) = parse_date_time(text, &fields)?;
    if has_time {
        Some(DateValue::civil(date.to_datetime(time), true))
    } else {
        Some(DateValue::day(date))
    }
}

fn date_or_null(d: Option<DateValue>) -> Value {
    d.map_or(Value::Null, Value::Date)
}

fn to_date(v: &Value, ctx: &mut Context<'_>) -> R {
    match v {
        Value::Date(_) => Ok(v.clone()),
        Value::String(s) => {
            ctx.step_text(s.units())?;
            let t = s.trim();
            if let Some(d) = date_word(&unicode::to_lower(t), ctx.options()) {
                return Ok(Value::Date(d));
            }
            Ok(date_or_null(parse_date(t)))
        }
        Value::Link(l) => {
            let file = field_of(v, "file", ctx)?;
            let day = field_of(&file, "day", ctx)?;
            if let Value::Date(_) = day {
                return Ok(day);
            }
            Ok(date_or_null(parse_date(paths::page_title(&l.path))))
        }
        Value::Number(ms) => {
            if ms.is_nan() || ms.abs() >= 9_223_372_036_854_775_808.0 {
                return Ok(Value::Null);
            }
            Ok(date_or_null(DateValue::instant(*ms as i64, true)))
        }
        _ => Ok(Value::Null),
    }
}

// ---- constructors ----------------------------------------------------------------------------------

fn f_object(a: &[Value], ctx: &mut Context<'_>) -> R {
    let mut fields = Vec::new();
    let mut i = 0;
    while i + 1 < a.len() {
        let key = canonical_key(&to_text(&a[i], ctx, 0)?);
        ctx.step_text(utf16_len(&key))?;
        fields.push((key, a[i + 1].clone()));
        i += 2;
    }
    Value::map(fields)
}

fn f_list(a: &[Value], ctx: &mut Context<'_>) -> R {
    ctx.list(a.to_vec())
}

fn f_date(a: &[Value], ctx: &mut Context<'_>) -> R {
    if a.len() < 2 {
        return to_date(&a[0], ctx);
    }
    let (Value::String(text), Value::String(fmt)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    ctx.step_text(text.units())?;
    Ok(date_or_null(parse_with_format(text, fmt)))
}

fn f_dur(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(match &a[0] {
        v @ Value::Duration(_) => v.clone(),
        Value::String(s) => parse_duration(s).map_or(Value::Null, Value::Duration),
        _ => Value::Null,
    })
}

/// `-?\d+(?:\.\d+)?`: the first number in a text.
fn first_number(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let start = b.iter().position(u8::is_ascii_digit)?;
    let from = if start > 0 && b[start - 1] == b'-' {
        start - 1
    } else {
        start
    };
    let mut end = start;
    while end < b.len() && b[end].is_ascii_digit() {
        end += 1;
    }
    if end + 1 < b.len() && b[end] == b'.' && b[end + 1].is_ascii_digit() {
        end += 1;
        while end < b.len() && b[end].is_ascii_digit() {
            end += 1;
        }
    }
    Some(&s[from..end])
}

fn f_number(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        v @ Value::Number(_) => Ok(v.clone()),
        Value::String(s) => {
            ctx.step_text(s.units())?;
            Ok(first_number(s).map_or(Value::Null, |n| {
                Value::Number(brulion_qt::to_double(n).unwrap_or(0.0))
            }))
        }
        _ => Ok(Value::Null),
    }
}

fn f_string(a: &[Value], ctx: &mut Context<'_>) -> R {
    let t = to_text(&a[0], ctx, 0)?;
    ctx.text(t)
}

fn make_link(a: &[Value], ctx: &mut Context<'_>, embed: bool) -> R {
    let mut l = match &a[0] {
        Value::Link(l) => (**l).clone(),
        Value::String(target) => {
            ctx.step_text(target.units())?;
            let from = ctx.options().current_path.clone();
            match target.find('#') {
                Some(h) => ctx.resolve_link(&target[..h], "", &target[h + 1..], false, &from),
                None => ctx.resolve_link(target, "", "", false, &from),
            }
        }
        _ => return Ok(Value::Null),
    };
    if let Some(Value::String(d)) = a.get(1) {
        l.display = d.as_str().to_owned();
    }
    l.embed = embed;
    Ok(Value::link(l))
}

fn f_link(a: &[Value], ctx: &mut Context<'_>) -> R {
    make_link(a, ctx, false)
}

fn f_embed(a: &[Value], ctx: &mut Context<'_>) -> R {
    let embed = match a.get(1) {
        None => true,
        Some(v) => v.truthy(ctx)?,
    };
    make_link(&a[..1], ctx, embed)
}

fn f_elink(a: &[Value], ctx: &mut Context<'_>) -> R {
    let url = to_text(&a[0], ctx, 0)?.trim().to_owned();
    if url.is_empty() || url.contains(' ') || url.contains(')') {
        return Ok(Value::Null);
    }
    let display = match a.get(1) {
        Some(d) => to_text(d, ctx, 0)?,
        None => url.clone(),
    };
    let display: String = display.chars().filter(|&c| c != '[' && c != ']').collect();
    ctx.text(format!("[{display}]({url})"))
}

fn f_typeof(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(Value::string(a[0].type_name()))
}

// ---- numbers ---------------------------------------------------------------------------------------

fn f_round(a: &[Value], _: &mut Context<'_>) -> R {
    let Value::Number(x) = a[0] else {
        return Ok(Value::Null);
    };
    let digits = if a.len() > 1 {
        int_arg(a.get(1), 0).clamp(0, 15)
    } else {
        0
    };
    let p = 10f64.powi(digits);
    Ok(Value::Number((x * p).round() / p))
}

fn num_fn(a: &[Value], f: fn(f64) -> f64) -> R {
    Ok(match a[0] {
        Value::Number(n) => Value::Number(f(n)),
        _ => Value::Null,
    })
}

fn f_trunc(a: &[Value], _: &mut Context<'_>) -> R {
    num_fn(a, f64::trunc)
}
fn f_floor(a: &[Value], _: &mut Context<'_>) -> R {
    num_fn(a, f64::floor)
}
fn f_ceil(a: &[Value], _: &mut Context<'_>) -> R {
    num_fn(a, f64::ceil)
}

fn extreme(a: &[Value], ctx: &mut Context<'_>, sign: i32) -> R {
    let mut best = Value::Null;
    for v in spread(a) {
        ctx.step(1)?;
        if !v.is_null() && (best.is_null() || sign * compare(v, &best, ctx)? as i32 > 0) {
            best = v.clone();
        }
    }
    Ok(best)
}

fn f_min(a: &[Value], ctx: &mut Context<'_>) -> R {
    extreme(a, ctx, -1)
}
fn f_max(a: &[Value], ctx: &mut Context<'_>) -> R {
    extreme(a, ctx, 1)
}

/// The values combined as the expression `a op b` does; null for an operator reduce() does not know.
fn fold(items: &[Value], op: &str, ctx: &mut Context<'_>) -> R {
    let name = match op {
        "&" => "and",
        "|" => "or",
        "+" | "-" | "*" | "/" => op,
        _ => return Ok(Value::Null),
    };
    let mut acc = items[0].clone();
    for item in &items[1..] {
        let mut lhs = Expr::new(ExprKind::Literal);
        lhs.value = acc;
        let mut rhs = Expr::new(ExprKind::Literal);
        rhs.value = item.clone();
        let mut bin = Expr::new(ExprKind::Binary);
        bin.name = name.to_owned();
        bin.args = vec![Rc::new(lhs), Rc::new(rhs)];
        acc = evaluate(&bin, ctx, &Value::Null, &Vec::new())?;
    }
    Ok(acc)
}

fn f_sum(a: &[Value], ctx: &mut Context<'_>) -> R {
    let items = spread(a);
    if items.is_empty() {
        Ok(Value::Number(0.0))
    } else {
        fold(items, "+", ctx)
    }
}

fn f_product(a: &[Value], ctx: &mut Context<'_>) -> R {
    let items = spread(a);
    if items.is_empty() {
        Ok(Value::Number(1.0))
    } else {
        fold(items, "*", ctx)
    }
}

fn f_average(a: &[Value], ctx: &mut Context<'_>) -> R {
    let items = spread(a);
    if items.is_empty() {
        return Ok(Value::Null);
    }
    Ok(match fold(items, "+", ctx)? {
        Value::Number(t) => Value::Number(t / items.len() as f64),
        _ => Value::Null,
    })
}

fn by_key(a: &[Value], ctx: &mut Context<'_>, sign: i32) -> R {
    let (Value::List(list), Value::Function(f)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let mut best = Value::Null;
    let mut best_key = Value::Null;
    let mut any = false;
    for v in &list.items {
        let key = call_function(f, std::slice::from_ref(v), ctx)?;
        if !any || sign * compare(&key, &best_key, ctx)? as i32 > 0 {
            best = v.clone();
            best_key = key;
            any = true;
        }
    }
    Ok(best)
}

fn f_minby(a: &[Value], ctx: &mut Context<'_>) -> R {
    by_key(a, ctx, -1)
}
fn f_maxby(a: &[Value], ctx: &mut Context<'_>) -> R {
    by_key(a, ctx, 1)
}

fn f_reduce(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        return Ok(Value::Null);
    };
    if list.items.is_empty() {
        return Ok(Value::Null);
    }
    match &a[1] {
        Value::String(op) => fold(&list.items, op.trim(), ctx),
        Value::Function(f) => {
            let mut acc = list.items[0].clone();
            for item in &list.items[1..] {
                acc = call_function(f, &[acc, item.clone()], ctx)?;
            }
            Ok(acc)
        }
        _ => Ok(Value::Null),
    }
}

// ---- lists and objects -----------------------------------------------------------------------------

fn f_contains(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(contains_impl(&a[0], &a[1], true, ctx)?))
}

fn f_icontains(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(contains_impl(&a[0], &a[1], false, ctx)?))
}

fn f_econtains(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        return f_contains(a, ctx);
    };
    ctx.step(list.items.len() as i64)?;
    for v in &list.items {
        if equals(v, &a[1], ctx)? {
            return Ok(Value::Boolean(true));
        }
    }
    Ok(Value::Boolean(false))
}

fn f_containsword(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(word) = &a[1] else {
        return Ok(Value::Boolean(false));
    };
    let word = unicode::to_lower(word);
    let one = |v: &Value, ctx: &mut Context<'_>| -> Result<bool, EvalError> {
        let Value::String(s) = v else {
            return Ok(false);
        };
        ctx.step_text(s.units())?;
        Ok(brulion_text::index_of_whole_word(&unicode::to_lower(s), &word, 0, true).is_some())
    };
    if let Value::List(list) = &a[0] {
        for v in &list.items {
            ctx.step(1)?;
            if one(v, ctx)? {
                return Ok(Value::Boolean(true));
            }
        }
        return Ok(Value::Boolean(false));
    }
    Ok(Value::Boolean(one(&a[0], ctx)?))
}

fn f_extract(a: &[Value], ctx: &mut Context<'_>) -> R {
    let mut fields = Vec::new();
    for k in &a[1..] {
        let key = canonical_key(&to_text(k, ctx, 0)?);
        ctx.step_text(utf16_len(&key))?;
        let v = field_of(&a[0], &key, ctx)?;
        fields.push((key, v));
    }
    Value::map(fields)
}

fn f_sort(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        return Ok(a[0].clone());
    };
    let mut items = list.items.clone();
    ctx.step(items.len() as i64)?;
    match a.get(1) {
        Some(Value::Function(f)) if f.params.len() >= 2 => {
            try_sort_by(&mut items, |x, y| {
                Ok(
                    matches!(call_function(f, &[x.clone(), y.clone()], ctx)?, Value::Number(n) if n < 0.0),
                )
            })?;
        }
        Some(Value::Function(f)) => {
            let mut keyed = Vec::new();
            let mut kept = Kept::default();
            for v in &items {
                let key = call_function(f, std::slice::from_ref(v), ctx)?;
                kept.add(&key)?;
                keyed.push((key, v.clone()));
            }
            try_sort_by(&mut keyed, |x, y| Ok(compare(&x.0, &y.0, ctx)?.is_lt()))?;
            items = keyed.into_iter().map(|(_, v)| v).collect();
        }
        _ => try_sort_by(&mut items, |x, y| Ok(compare(x, y, ctx)?.is_lt()))?,
    }
    ctx.list(items)
}

/// `std::ranges::reverse` of a `QString` as its UTF-8 shows it: the UTF-16 units reversed, so a
/// character outside the BMP becomes two lone surrogates, which `toUtf8()` drops.
pub(crate) fn reverse_text(s: &str) -> String {
    s.chars().rev().filter(|&c| (c as u32) <= 0xFFFF).collect()
}

fn f_reverse(a: &[Value], ctx: &mut Context<'_>) -> R {
    match &a[0] {
        Value::String(s) => ctx.text(reverse_text(s)),
        Value::List(list) => {
            let mut items = list.items.clone();
            items.reverse();
            ctx.list(items)
        }
        v => Ok(v.clone()),
    }
}

fn f_unique(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        return Ok(a[0].clone());
    };
    let mut out: Vec<Value> = Vec::new();
    for v in &list.items {
        ctx.step(out.len() as i64 + 1)?;
        let mut seen = false;
        for o in &out {
            if equals(o, v, ctx)? {
                seen = true;
                break;
            }
        }
        if !seen {
            out.push(v.clone());
        }
    }
    ctx.list(out)
}

fn flatten(
    items: &[Value],
    depth: i32,
    out: &mut Vec<Value>,
    ctx: &mut Context<'_>,
) -> Result<(), EvalError> {
    for v in items {
        ctx.step(1)?;
        match v {
            Value::List(l) if depth > 0 => flatten(&l.items, depth - 1, out, ctx)?,
            v => out.push(v.clone()),
        }
    }
    Ok(())
}

fn f_flat(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        return Ok(a[0].clone());
    };
    let depth = if a.len() > 1 {
        int_arg(a.get(1), 1).clamp(0, 64)
    } else {
        1
    };
    let mut out = Vec::new();
    flatten(&list.items, depth, &mut out, ctx)?;
    ctx.list(out)
}

fn f_slice(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        return Ok(Value::Null);
    };
    let size = list.items.len() as i32;
    let at = |i: i32| (if i < 0 { size + i } else { i }).clamp(0, size);
    let from = if a.len() > 1 {
        at(int_arg(a.get(1), 0))
    } else {
        0
    };
    let to = if a.len() > 2 {
        at(int_arg(a.get(2), size))
    } else {
        size
    };
    let items = if from < to {
        list.items[from as usize..to as usize].to_vec()
    } else {
        Vec::new()
    };
    ctx.list(items)
}

fn f_filter(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::List(list), Value::Function(_)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let mut out = Vec::new();
    for v in &list.items {
        if call_predicate(&a[1], v, ctx)? {
            out.push(v.clone());
        }
    }
    ctx.list(out)
}

fn f_map(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::List(list), Value::Function(f)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    let mut out = Vec::new();
    let mut kept = Kept::default();
    for v in &list.items {
        let r = call_function(f, std::slice::from_ref(v), ctx)?;
        kept.add(&r)?;
        out.push(r);
    }
    ctx.list(out)
}

fn passing(a: &[Value], ctx: &mut Context<'_>) -> Result<(usize, usize), EvalError> {
    let predicate =
        a.len() == 2 && matches!(a[1], Value::Function(_)) && matches!(a[0], Value::List(_));
    let items: &[Value] = if predicate {
        a[0].as_list().unwrap_or(&[])
    } else {
        spread(a)
    };
    let mut hits = 0;
    for v in items {
        ctx.step(1)?;
        let pass = if predicate {
            call_predicate(&a[1], v, ctx)?
        } else {
            v.truthy(ctx)?
        };
        if pass {
            hits += 1;
        }
    }
    Ok((hits, items.len()))
}

fn f_any(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(passing(a, ctx)?.0 > 0))
}
fn f_all(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (hits, total) = passing(a, ctx)?;
    Ok(Value::Boolean(hits == total))
}
fn f_none(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Boolean(passing(a, ctx)?.0 == 0))
}

fn f_nonnull(a: &[Value], ctx: &mut Context<'_>) -> R {
    let all = spread(a);
    ctx.step(all.len() as i64)?;
    let out = all.iter().filter(|v| !v.is_null()).cloned().collect();
    ctx.list(out)
}

fn f_firstvalue(a: &[Value], ctx: &mut Context<'_>) -> R {
    for v in spread(a) {
        ctx.step(1)?;
        if !v.is_null() {
            return Ok(v.clone());
        }
    }
    Ok(Value::Null)
}

fn f_join(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::List(list) = &a[0] else {
        let t = to_text(&a[0], ctx, 0)?;
        return ctx.text(t);
    };
    let sep = match a.get(1) {
        Some(s) => to_text(s, ctx, 0)?,
        None => ", ".to_owned(),
    };
    let sep_units = utf16_len(&sep) as i64;
    let mut parts = Vec::new();
    let mut length: i64 = 0;
    for v in &list.items {
        ctx.step(1)?;
        let part = to_text(v, ctx, 0)?;
        length += utf16_len(&part) as i64 + sep_units;
        check_size(1, length)?;
        parts.push(part);
    }
    ctx.text(parts.join(&sep))
}

fn f_length(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(Value::Number(match &a[0] {
        Value::List(l) => l.items.len() as f64,
        Value::String(s) => s.units() as f64,
        Value::Object(o) => o.keys(ctx)?.len() as f64,
        _ => 0.0,
    }))
}

fn default_of(v: &Value, d: &Value, swizzle: bool, ctx: &mut Context<'_>) -> R {
    if swizzle && let Value::List(list) = v {
        let out = list
            .items
            .iter()
            .map(|i| if i.is_null() { d.clone() } else { i.clone() })
            .collect();
        return ctx.list(out);
    }
    Ok(if v.is_null() { d.clone() } else { v.clone() })
}

fn f_default(a: &[Value], ctx: &mut Context<'_>) -> R {
    default_of(&a[0], &a[1], true, ctx)
}
fn f_ldefault(a: &[Value], ctx: &mut Context<'_>) -> R {
    default_of(&a[0], &a[1], false, ctx)
}
fn f_choice(a: &[Value], ctx: &mut Context<'_>) -> R {
    Ok(if a[0].truthy(ctx)? {
        a[1].clone()
    } else {
        a[2].clone()
    })
}

// ---- strings ---------------------------------------------------------------------------------------

fn convert_strings(v: &Value, convert: fn(&str) -> String, ctx: &mut Context<'_>) -> R {
    match v {
        Value::String(s) => ctx.text(convert(s)),
        Value::List(list) => {
            let mut out = Vec::new();
            for item in &list.items {
                out.push(convert_strings(item, convert, ctx)?);
            }
            ctx.list(out)
        }
        v => Ok(v.clone()),
    }
}

fn f_lower(a: &[Value], ctx: &mut Context<'_>) -> R {
    convert_strings(&a[0], unicode::to_lower, ctx)
}
fn f_upper(a: &[Value], ctx: &mut Context<'_>) -> R {
    convert_strings(&a[0], unicode::to_upper, ctx)
}

fn f_startswith(a: &[Value], ctx: &mut Context<'_>) -> R {
    if a[0].is_null() {
        return Ok(Value::Boolean(false));
    }
    let (x, y) = (to_text(&a[0], ctx, 0)?, to_text(&a[1], ctx, 0)?);
    Ok(Value::Boolean(x.starts_with(&y)))
}

fn f_endswith(a: &[Value], ctx: &mut Context<'_>) -> R {
    if a[0].is_null() {
        return Ok(Value::Boolean(false));
    }
    let (x, y) = (to_text(&a[0], ctx, 0)?, to_text(&a[1], ctx, 0)?);
    Ok(Value::Boolean(x.ends_with(&y)))
}

fn f_replace(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(a[0].clone());
    };
    let from = to_text(&a[1], ctx, 0)?;
    if from.is_empty() {
        return Ok(a[0].clone());
    }
    let to = to_text(&a[2], ctx, 0)?;
    if s.units() / utf16_len(&from) * utf16_len(&to).max(1) > 1_000_000 {
        return Ok(a[0].clone());
    }
    ctx.text(s.replace(&from, &to))
}

fn f_split(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Null);
    };
    let sep = to_text(&a[1], ctx, 0)?;
    let items = if sep.is_empty() {
        s.units()
    } else {
        s.matches(sep.as_str()).count() + 1
    };
    check_size(items as i64, s.units() as i64)?;
    ctx.step_text(s.units())?;
    let mut out: Vec<Value> = if sep.is_empty() {
        s.chars().map(|c| Value::string(c.to_string())).collect()
    } else {
        s.split(sep.as_str()).map(Value::string).collect()
    };
    if a.len() > 2 {
        let n = out.len();
        out.truncate((int_arg(a.get(2), n as i32).max(0) as usize).min(n));
    }
    ctx.list(out)
}

fn f_substring(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(Value::Null);
    };
    let size = s.units() as i32;
    let mut from = int_arg(a.get(1), 0).clamp(0, size);
    let mut to = if a.len() > 2 {
        int_arg(a.get(2), size).clamp(0, size)
    } else {
        size
    };
    if from > to {
        std::mem::swap(&mut from, &mut to);
    }
    ctx.text(mid16(s, from as usize, (to - from) as usize).to_owned())
}

fn pad_text(a: &[Value], ctx: &mut Context<'_>, left: bool) -> R {
    let s = to_text(&a[0], ctx, 0)?;
    let width = int_arg(a.get(1), 0).clamp(0, 10000) as usize;
    let with = match a.get(2) {
        Some(w) => to_text(w, ctx, 0)?,
        None => " ".to_owned(),
    };
    let size = utf16_len(&s);
    if with.is_empty() || size >= width {
        return ctx.text(s);
    }
    let missing = width - size;
    let repeated = with.repeat(missing / utf16_len(&with) + 1);
    let fill = left16(&repeated, missing);
    ctx.text(if left {
        format!("{fill}{s}")
    } else {
        format!("{s}{fill}")
    })
}

fn f_padleft(a: &[Value], ctx: &mut Context<'_>) -> R {
    pad_text(a, ctx, true)
}
fn f_padright(a: &[Value], ctx: &mut Context<'_>) -> R {
    pad_text(a, ctx, false)
}

fn f_truncate(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::String(s) = &a[0] else {
        return Ok(a[0].clone());
    };
    let width = int_arg(a.get(1), s.units() as i32).max(0) as usize;
    if s.units() <= width {
        return Ok(a[0].clone());
    }
    let suffix = match a.get(2) {
        Some(x) => to_text(x, ctx, 0)?,
        None => "...".to_owned(),
    };
    let keep = width.saturating_sub(utf16_len(&suffix));
    ctx.text(format!("{}{suffix}", left16(s, keep)))
}

// ---- dates, links, display -------------------------------------------------------------------------

fn f_meta(a: &[Value], _: &mut Context<'_>) -> R {
    let Value::Link(l) = &a[0] else {
        return Ok(Value::Null);
    };
    let kind = if l.subpath.is_empty() {
        "file"
    } else if l.subpath.starts_with('^') {
        "block"
    } else {
        "header"
    };
    let opt = |s: &str| {
        if s.is_empty() {
            Value::Null
        } else {
            Value::string(s)
        }
    };
    Value::map(vec![
        ("display".to_owned(), opt(&l.display)),
        ("embed".to_owned(), Value::Boolean(l.embed)),
        ("path".to_owned(), Value::string(l.path.clone())),
        ("subpath".to_owned(), opt(&l.subpath)),
        ("type".to_owned(), Value::string(kind)),
    ])
}

fn f_dateformat(a: &[Value], ctx: &mut Context<'_>) -> R {
    let (Value::Date(d), Value::String(fmt)) = (&a[0], &a[1]) else {
        return Ok(Value::Null);
    };
    Ok(Value::string(format_luxon(d, left16(fmt, 200), ctx)))
}

fn f_striptime(a: &[Value], ctx: &mut Context<'_>) -> R {
    let Value::Date(d) = &a[0] else {
        return Ok(Value::Null);
    };
    Ok(Value::day(d.date_in(ctx.tz())))
}

fn f_localtime(a: &[Value], _: &mut Context<'_>) -> R {
    Ok(if matches!(a[0], Value::Date(_)) {
        a[0].clone()
    } else {
        Value::Null
    })
}

fn f_display(a: &[Value], ctx: &mut Context<'_>) -> R {
    ctx.step(a[0].extent().items)?;
    let t = to_plain_text(&a[0], ctx)?;
    ctx.text(t)
}

const fn b(min_args: i32, max_args: i32, call: BuiltinFn) -> Builtin {
    Builtin {
        min_args,
        max_args,
        call,
    }
}

fn dataview_builtin(name: &str) -> Option<Builtin> {
    Some(match name {
        "object" => b(0, -1, f_object),
        "list" | "array" => b(0, -1, f_list),
        "date" => b(1, 2, f_date),
        "dur" => b(1, 1, f_dur),
        "number" => b(1, 1, f_number),
        "string" => b(1, 1, f_string),
        "link" => b(1, 2, f_link),
        "embed" => b(1, 2, f_embed),
        "elink" => b(1, 2, f_elink),
        "typeof" => b(1, 1, f_typeof),
        "round" => b(1, 2, f_round),
        "trunc" => b(1, 1, f_trunc),
        "floor" => b(1, 1, f_floor),
        "ceil" => b(1, 1, f_ceil),
        "min" => b(1, -1, f_min),
        "max" => b(1, -1, f_max),
        "sum" => b(1, -1, f_sum),
        "product" => b(1, -1, f_product),
        "average" => b(1, -1, f_average),
        "minby" => b(2, 2, f_minby),
        "maxby" => b(2, 2, f_maxby),
        "reduce" => b(2, 2, f_reduce),
        "contains" => b(2, 2, f_contains),
        "icontains" => b(2, 2, f_icontains),
        "econtains" => b(2, 2, f_econtains),
        "containsword" => b(2, 2, f_containsword),
        "extract" => b(1, -1, f_extract),
        "sort" => b(1, 2, f_sort),
        "reverse" => b(1, 1, f_reverse),
        "unique" => b(1, 1, f_unique),
        "flat" => b(1, 2, f_flat),
        "slice" => b(1, 3, f_slice),
        "filter" => b(2, 2, f_filter),
        "map" => b(2, 2, f_map),
        "any" => b(1, -1, f_any),
        "all" => b(1, -1, f_all),
        "none" => b(1, -1, f_none),
        "nonnull" => b(0, -1, f_nonnull),
        "firstvalue" => b(1, -1, f_firstvalue),
        "join" => b(1, 2, f_join),
        "length" => b(1, 1, f_length),
        "default" => b(2, 2, f_default),
        "ldefault" => b(2, 2, f_ldefault),
        "choice" => b(3, 3, f_choice),
        "lower" => b(1, 1, f_lower),
        "upper" => b(1, 1, f_upper),
        "startswith" => b(2, 2, f_startswith),
        "endswith" => b(2, 2, f_endswith),
        "replace" => b(3, 3, f_replace),
        "split" => b(2, 3, f_split),
        "substring" => b(2, 3, f_substring),
        "padleft" => b(2, 3, f_padleft),
        "padright" => b(2, 3, f_padright),
        "truncate" => b(2, 3, f_truncate),
        "meta" => b(1, 1, f_meta),
        "dateformat" => b(2, 2, f_dateformat),
        "striptime" => b(1, 1, f_striptime),
        "localtime" => b(1, 1, f_localtime),
        "display" => b(1, 1, f_display),
        _ => return None,
    })
}

/// The built-in `name`, or None ("b:" names are Bases' own).
pub fn find_builtin(name: &str) -> Option<Builtin> {
    if name.starts_with("b:") {
        return crate::bases::find_bases_builtin(name);
    }
    dataview_builtin(&unicode::to_lower(name))
}

/// A Dataview function Brulion does not provide (regular expressions, csv).
pub fn is_unsupported_function(name: &str) -> bool {
    matches!(
        unicode::to_lower(name).as_str(),
        "regextest" | "regexmatch" | "regexreplace" | "csv"
    )
}
