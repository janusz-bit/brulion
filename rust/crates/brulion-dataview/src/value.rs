//! The values of Dataview expressions (value.h / value.cpp): null, booleans, numbers, strings,
//! dates, durations, links, lists, objects and functions (lambdas), their limits, and reading
//! values from text (`key:: value` fields, frontmatter strings, durations, dates).

use std::any::Any;
use std::fmt;
use std::rc::Rc;

use brulion_util::strings::utf16_len;
use brulion_util::unicode;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use crate::context::{Context, EvalError};
use crate::eval::Function;
use crate::msg::Msg;

/// Values in one value, itself included (value.h `MaxValueItems`).
pub const MAX_VALUE_ITEMS: i64 = 1_000_000;
/// Characters (UTF-16 code units) of text in one value (`MaxTextLength`).
pub const MAX_TEXT_LENGTH: i64 = 10_000_000;
/// The deepest a list, object or lambda may nest (`MaxValueDepth`).
pub const MAX_VALUE_DEPTH: i32 = 64;

// ---- texts ------------------------------------------------------------------------------------------

/// A string value: shared, with its length in UTF-16 code units (Qt's `QString::size()`, what the
/// limits and `length()` count) known in O(1).
#[derive(Clone)]
pub struct Text(Rc<(String, usize)>);

impl Text {
    pub fn new(s: impl Into<String>) -> Self {
        let s = s.into();
        let units = utf16_len(&s);
        Text(Rc::new((s, units)))
    }
    /// The length in UTF-16 code units.
    pub fn units(&self) -> usize {
        self.0.1
    }
    pub fn as_str(&self) -> &str {
        &self.0.0
    }
}

impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0.0
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

// ---- dates and durations ---------------------------------------------------------------------------

/// A length of time: months (months and years) and milliseconds (weeks and shorter units).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Duration {
    pub months: i64,
    pub ms: i64,
}

/// Where a date is: a wall-clock time not yet placed in the time zone (as written, from a note or
/// a query) or an instant (made by arithmetic or from milliseconds since the epoch). The C++'s
/// local `QDateTime` resolves a wall-clock time when it is made (a time in a gap moves forward, a
/// time in an overlap is the earlier); here that happens when the date is read, with the zone of
/// the run (`Options::time_zone`), which gives the same result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateAt {
    Civil(DateTime),
    /// Milliseconds since the epoch.
    Instant(i64),
}

/// A date with or without a time of day (local wall-clock time, never converted through UTC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateValue {
    pub at: DateAt,
    pub has_time: bool,
}

impl DateValue {
    pub fn civil(at: DateTime, has_time: bool) -> Self {
        DateValue {
            at: DateAt::Civil(at),
            has_time,
        }
    }
    /// A day (00:00, no time).
    pub fn day(date: Date) -> Self {
        DateValue::civil(date.to_datetime(Time::midnight()), false)
    }
    /// An instant; None beyond the dates the time zone database covers.
    pub fn instant(ms: i64, has_time: bool) -> Option<Self> {
        jiff::Timestamp::from_millisecond(ms).ok()?;
        Some(DateValue {
            at: DateAt::Instant(ms),
            has_time,
        })
    }
    /// The wall-clock time in `tz`.
    pub fn civil_in(&self, tz: &TimeZone) -> DateTime {
        match self.at {
            DateAt::Civil(dt) => civil_of(instant_of(dt, tz), tz).unwrap_or(dt),
            DateAt::Instant(ms) => civil_of(ms, tz).unwrap_or_default(),
        }
    }
    /// The instant in `tz` (milliseconds since the epoch).
    pub fn ms_in(&self, tz: &TimeZone) -> i64 {
        match self.at {
            DateAt::Civil(dt) => instant_of(dt, tz),
            DateAt::Instant(ms) => ms,
        }
    }
    pub fn date_in(&self, tz: &TimeZone) -> Date {
        self.civil_in(tz).date()
    }
}

/// The instant of a wall-clock time in `tz` as a local `QDateTime` resolves it (a gap: the time
/// read with the offset before it, so later; an overlap: the earlier).
pub fn instant_of(dt: DateTime, tz: &TimeZone) -> i64 {
    match tz.to_ambiguous_timestamp(dt).compatible() {
        Ok(ts) => ts.as_millisecond(),
        Err(_) => TimeZone::UTC
            .to_ambiguous_timestamp(dt)
            .compatible()
            .map(|ts| ts.as_millisecond())
            .unwrap_or(0),
    }
}

/// The wall-clock time of an instant in `tz`.
pub fn civil_of(ms: i64, tz: &TimeZone) -> Option<DateTime> {
    let ts = jiff::Timestamp::from_millisecond(ms).ok()?;
    Some(tz.to_datetime(ts))
}

// ---- links -----------------------------------------------------------------------------------------

/// A link to a page (or a part of it).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkValue {
    /// The vault path of the file when it exists (resolved), else the target as written.
    pub path: String,
    /// `|display`, "" for none.
    pub display: String,
    /// Heading, or `^id` of a block; "" for the whole page.
    pub subpath: String,
    pub embed: bool,
    pub resolved: bool,
}

// ---- extents ---------------------------------------------------------------------------------------

/// How much a value holds (`Extent`), for the limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    pub depth: i32,
    pub items: i64,
    pub chars: i64,
}

impl Default for Extent {
    fn default() -> Self {
        Extent {
            depth: 0,
            items: 1,
            chars: 0,
        }
    }
}

impl Extent {
    /// What a list, object or lambda holds before its parts.
    pub const SHELL: Extent = Extent {
        depth: 1,
        items: 1,
        chars: 0,
    };

    /// `part` as one of the parts of this list, object or lambda.
    pub fn add(&mut self, part: Extent) {
        self.depth = self.depth.max(part.depth + 1);
        self.items += part.items;
        self.chars += part.chars;
    }
}

/// The error of a value past the limits (`Value::check`).
pub fn check(e: Extent) -> Result<(), EvalError> {
    if e.depth > MAX_VALUE_DEPTH {
        return Err(EvalError::Msg(Msg::ValueTooDeep(MAX_VALUE_DEPTH)));
    }
    if e.items > MAX_VALUE_ITEMS || e.chars > MAX_TEXT_LENGTH {
        return Err(too_large());
    }
    Ok(())
}

/// The error of a value past MaxValueItems or MaxTextLength.
pub fn too_large() -> EvalError {
    EvalError::Msg(Msg::ValueTooLarge(MAX_VALUE_ITEMS, MAX_TEXT_LENGTH))
}

/// `checkSize`: an error when a value would hold more than the limits.
pub fn check_size(items: i64, chars: i64) -> Result<(), EvalError> {
    if items > MAX_VALUE_ITEMS || chars > MAX_TEXT_LENGTH {
        return Err(too_large());
    }
    Ok(())
}

/// The values a builder keeps while it works (`Kept`): counted as the parts of one value.
#[derive(Debug)]
pub struct Kept(Extent);

impl Default for Kept {
    fn default() -> Self {
        Kept(Extent::SHELL)
    }
}

impl Kept {
    pub fn add(&mut self, value: &Value) -> Result<(), EvalError> {
        self.0.add(value.extent());
        check_size(self.0.items, self.0.chars)
    }
}

// ---- objects ---------------------------------------------------------------------------------------

/// An object's fields, looked up by name. Page, file and task objects compute their fields when
/// asked (objects.rs) with the run's [`Context`]; a map object holds them.
pub trait Object: Any {
    /// The field `key` (a canonical key), or None.
    fn field(&self, key: &str, ctx: &mut Context<'_>) -> Result<Option<Value>, EvalError>;
    /// The field names, in the order they are shown.
    fn keys(&self, ctx: &mut Context<'_>) -> Result<Vec<String>, EvalError>;
    /// What it holds: page, file and task objects count as one value.
    fn extent(&self) -> Extent {
        Extent::SHELL
    }
    fn as_any(&self) -> &dyn Any;
}

#[derive(Debug)]
/// A map of fields (`MapObject`: `Value::map`, frontmatter objects, `object()`).
pub struct MapObject {
    fields: Vec<(String, Value)>,
    extent: Extent,
}

/// What an object holding `fields` holds (their names count as text).
pub fn fields_extent(fields: &[(String, Value)]) -> Extent {
    let mut e = Extent::SHELL;
    for (key, value) in fields {
        e.add(value.extent());
        e.chars += utf16_len(key) as i64;
    }
    e
}

impl MapObject {
    pub fn new(fields: Vec<(String, Value)>) -> Self {
        let extent = fields_extent(&fields);
        MapObject { fields, extent }
    }
    pub fn fields(&self) -> &[(String, Value)] {
        &self.fields
    }
}

impl Object for MapObject {
    fn field(&self, key: &str, _: &mut Context<'_>) -> Result<Option<Value>, EvalError> {
        Ok(self
            .fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone()))
    }
    fn keys(&self, _: &mut Context<'_>) -> Result<Vec<String>, EvalError> {
        Ok(self.fields.iter().map(|(k, _)| k.clone()).collect())
    }
    fn extent(&self) -> Extent {
        self.extent
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A list's items with what they hold.
#[derive(Debug)]
pub struct ListNode {
    pub items: Vec<Value>,
    pub extent: Extent,
}

// ---- values ----------------------------------------------------------------------------------------

/// The kinds of values, in the order of `Value::Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Null,
    Boolean,
    Number,
    String,
    Date,
    Duration,
    Link,
    List,
    Object,
    Function,
}

/// A value of an expression.
#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Null,
    Boolean(bool),
    Number(f64),
    String(Text),
    Date(DateValue),
    Duration(Duration),
    Link(Rc<LinkValue>),
    List(Rc<ListNode>),
    Object(Rc<dyn Object>),
    Function(Rc<Function>),
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Null => f.write_str("null"),
            Value::Boolean(b) => write!(f, "{b}"),
            Value::Number(n) => write!(f, "{n}"),
            Value::String(s) => write!(f, "{s:?}"),
            Value::Date(d) => write!(f, "{d:?}"),
            Value::Duration(d) => write!(f, "{d:?}"),
            Value::Link(l) => write!(f, "{l:?}"),
            Value::List(l) => f.debug_list().entries(l.items.iter()).finish(),
            Value::Object(_) => f.write_str("<object>"),
            Value::Function(_) => f.write_str("<function>"),
        }
    }
}

impl Value {
    pub fn boolean(b: bool) -> Value {
        Value::Boolean(b)
    }
    pub fn number(n: f64) -> Value {
        Value::Number(n)
    }
    pub fn string(s: impl Into<String>) -> Value {
        Value::String(Text::new(s))
    }
    pub fn date(d: DateValue) -> Value {
        Value::Date(d)
    }
    pub fn day(d: Date) -> Value {
        Value::Date(DateValue::day(d))
    }
    pub fn duration(d: Duration) -> Value {
        Value::Duration(d)
    }
    pub fn link(l: LinkValue) -> Value {
        Value::Link(Rc::new(l))
    }
    /// A list: an error past the limits.
    pub fn list(items: Vec<Value>) -> Result<Value, EvalError> {
        let mut e = Extent::SHELL;
        for item in &items {
            e.add(item.extent());
        }
        check(e)?;
        Ok(Value::List(Rc::new(ListNode { items, extent: e })))
    }
    /// An object: an error past the limits.
    pub fn object(o: Rc<dyn Object>) -> Result<Value, EvalError> {
        check(o.extent())?;
        Ok(Value::Object(o))
    }
    /// A map object (keys canonical, shown in the order given).
    pub fn map(fields: Vec<(String, Value)>) -> Result<Value, EvalError> {
        Value::object(Rc::new(MapObject::new(fields)))
    }
    /// A lambda.
    pub fn function(f: Rc<Function>) -> Result<Value, EvalError> {
        check(Extent {
            depth: f.depth,
            items: 1,
            chars: 0,
        })?;
        Ok(Value::Function(f))
    }

    pub fn kind(&self) -> Type {
        match self {
            Value::Null => Type::Null,
            Value::Boolean(_) => Type::Boolean,
            Value::Number(_) => Type::Number,
            Value::String(_) => Type::String,
            Value::Date(_) => Type::Date,
            Value::Duration(_) => Type::Duration,
            Value::Link(_) => Type::Link,
            Value::List(_) => Type::List,
            Value::Object(_) => Type::Object,
            Value::Function(_) => Type::Function,
        }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(l) => Some(&l.items),
            _ => None,
        }
    }
    pub fn as_link(&self) -> Option<&LinkValue> {
        match self {
            Value::Link(l) => Some(l),
            _ => None,
        }
    }

    /// Dataview's truthiness: null, false, 0, NaN, "", an empty list or object are false.
    pub fn truthy(&self, ctx: &mut Context<'_>) -> Result<bool, EvalError> {
        Ok(match self {
            Value::Null => false,
            Value::Boolean(b) => *b,
            Value::Number(n) => *n != 0.0 && !n.is_nan(),
            Value::String(s) => !s.is_empty(),
            Value::List(l) => !l.items.is_empty(),
            Value::Object(o) => !o.keys(ctx)?.is_empty(),
            Value::Duration(d) => d.months != 0 || d.ms != 0,
            Value::Date(_) | Value::Link(_) | Value::Function(_) => true,
        })
    }

    /// Dataview's `typeof()` names.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Boolean(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Date(_) => "date",
            Value::Duration(_) => "duration",
            Value::Link(_) => "link",
            Value::List(_) => "array",
            Value::Object(_) => "object",
            Value::Function(_) => "function",
        }
    }

    /// What the value holds.
    pub fn extent(&self) -> Extent {
        match self {
            Value::String(s) => Extent {
                depth: 0,
                items: 1,
                chars: s.units() as i64,
            },
            Value::Link(l) => Extent {
                depth: 0,
                items: 1,
                chars: (utf16_len(&l.path) + utf16_len(&l.display) + utf16_len(&l.subpath)) as i64,
            },
            Value::Object(o) => o.extent(),
            Value::List(l) => l.extent,
            Value::Function(f) => Extent {
                depth: f.depth,
                items: 1,
                chars: 0,
            },
            _ => Extent {
                depth: 0,
                items: 1,
                chars: 0,
            },
        }
    }
}

// ---- keys ------------------------------------------------------------------------------------------

/// A canonical field key: lower-case, trimmed, blanks as '-', Markdown emphasis (`*`, `_`, `~`,
/// `` ` ``) removed ("Due Date" -> "due-date", "**Status**" -> "status").
pub fn canonical_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut blank = false;
    for c in key.trim().chars() {
        if matches!(c, '*' | '_' | '~' | '`') {
            continue;
        }
        if unicode::is_space(c) {
            blank = true;
            continue;
        }
        if blank && !out.is_empty() {
            out.push('-');
        }
        blank = false;
        out.push(c);
    }
    unicode::to_lower(&out)
}

// ---- parsing values from text ----------------------------------------------------------------------

/// PCRE's `\s` without Unicode properties (QRegularExpression's default).
pub(crate) fn pcre_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// Milliseconds per unit word (lower-case, diacritics folded), months as -1, years as -12.
fn unit_ms(word: &str) -> Option<i64> {
    let s: i64 = 1000;
    let m = 60 * s;
    let h = 60 * m;
    let d = 24 * h;
    let w = 7 * d;
    Some(match brulion_text::fold_key(word).as_str() {
        "ms" | "msec" | "msecs" | "millisecond" | "milliseconds" => 1,
        "s" | "sec" | "secs" | "second" | "seconds" | "sekunda" | "sekundy" | "sekund" => s,
        "m" | "min" | "mins" | "minute" | "minutes" | "minuta" | "minuty" | "minut" => m,
        "h" | "hr" | "hrs" | "hour" | "hours" | "godz" | "godzina" | "godziny" | "godzin" => h,
        "d" | "day" | "days" | "dzien" | "dni" => d,
        "w" | "wk" | "wks" | "week" | "weeks" | "tydzien" | "tygodnie" | "tygodni" | "tyg" => w,
        "mo" | "month" | "months" | "miesiac" | "miesiace" | "miesiecy" | "mies" => -1,
        "y" | "yr" | "yrs" | "year" | "years" | "rok" | "lata" | "lat" => -12,
        _ => return None,
    })
}

/// A duration from text: "3 days", "1h 30m", "2 weeks", "1 year", "45 minut"; None otherwise.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let s = text.trim();
    if s.is_empty() || utf16_len(s) > 200 {
        return None;
    }
    let b = s.as_bytes();
    let mut out = Duration::default();
    let mut at = 0;
    let mut any = false;
    // \G[\s,]*(?:and\s+|i\s+)?(\d+(?:[.,]\d+)?)\s*(\p{L}+)
    while at < s.len() {
        let mut i = at;
        while i < b.len() && (pcre_space(b[i] as char) || b[i] == b',') {
            i += 1;
        }
        for word in ["and", "i"] {
            if s[i..].starts_with(word) {
                let mut j = i + word.len();
                if j < b.len() && pcre_space(b[j] as char) {
                    while j < b.len() && pcre_space(b[j] as char) {
                        j += 1;
                    }
                    i = j;
                    break;
                }
            }
        }
        let num_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == num_start {
            break;
        }
        if i + 1 < b.len() && (b[i] == b'.' || b[i] == b',') && b[i + 1].is_ascii_digit() {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
        }
        let number = &s[num_start..i];
        while i < b.len() && pcre_space(b[i] as char) {
            i += 1;
        }
        let unit_start = i;
        for c in s[i..].chars() {
            if !unicode::is_letter(c) {
                break;
            }
            i += c.len_utf8();
        }
        if i == unit_start {
            break;
        }
        let unit = unit_ms(&s[unit_start..i])?;
        let n = brulion_qt::to_double(&number.replace(',', ".")).unwrap_or(0.0);
        if n > 1e9 {
            return None;
        }
        let months = unit < 0;
        let total = if months { &mut out.months } else { &mut out.ms };
        let add = (n * (if months { -unit } else { unit }) as f64).round() as i64;
        *total = total.checked_add(add)?;
        at = i;
        any = true;
    }
    while at < s.len() {
        let c = s[at..].chars().next().unwrap_or(' ');
        if !(unicode::is_space(c) || c == ',') {
            break;
        }
        at += c.len_utf8();
    }
    if !any || at != s.len() {
        return None;
    }
    Some(out)
}

fn ascii_digits(s: &str, n: usize) -> Option<i32> {
    if s.len() != n || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// A date from text: ISO "2026-10-15", "2026-10-15T09:30[:ss]", "2026-10-15 09:30", "2026-10"
/// (the 1st); None otherwise.
pub fn parse_date(text: &str) -> Option<DateValue> {
    let s = text.trim();
    let units = utf16_len(s);
    if !(7..=40).contains(&units) || !s.chars().next().is_some_and(unicode::is_digit) {
        return None;
    }
    if let Some(spec) = brulion_dates::parse_date_spec(s) {
        let time = spec.time.unwrap_or(Time::midnight());
        return Some(DateValue::civil(
            spec.date.to_datetime(time),
            spec.time.is_some(),
        ));
    }
    // ^(\d{4}-\d{2}-\d{2})[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.\d+)?)?(?:Z|[+-]\d{2}:?\d{2})?$
    if let Some(dt) = full_date_time(s) {
        return dt;
    }
    // ^(\d{4})-(\d{2})$
    if s.len() == 7 && s.as_bytes()[4] == b'-' {
        let (y, m) = (ascii_digits(&s[..4], 4)?, ascii_digits(&s[5..], 2)?);
        if y != 0 && (1..=12).contains(&m) {
            let d = Date::new(y as i16, m as i8, 1).ok()?;
            return Some(DateValue::day(d));
        }
    }
    None
}

/// The `full` pattern of parse_date: Some(result) when the pattern matches.
fn full_date_time(s: &str) -> Option<Option<DateValue>> {
    let b = s.as_bytes();
    if b.len() < 16 || !s.is_char_boundary(10) || !matches!(b[10], b'T' | b' ') {
        return None;
    }
    let digits = |from: usize, n: usize| -> Option<i32> {
        let part = s.get(from..from + n)?;
        ascii_digits(part, n)
    };
    let day = s.get(..10)?;
    if !(day.as_bytes()[4] == b'-' && day.as_bytes()[7] == b'-') {
        return None;
    }
    digits(0, 4)?;
    digits(5, 2)?;
    digits(8, 2)?;
    let hour = digits(11, 2)?;
    if b[13] != b':' {
        return None;
    }
    let minute = digits(14, 2)?;
    let mut i = 16;
    let mut second = 0;
    if i < b.len() && b[i] == b':' {
        second = digits(i + 1, 2)?;
        i += 3;
        if i < b.len() && b[i] == b'.' {
            let start = i + 1;
            i = start;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == start {
                return None;
            }
        }
    }
    if i < b.len() {
        if b[i] == b'Z' {
            i += 1;
        } else if b[i] == b'+' || b[i] == b'-' {
            digits(i + 1, 2)?;
            i += 3;
            if i < b.len() && b[i] == b':' {
                i += 1;
            }
            digits(i, 2)?;
            i += 2;
        } else {
            return None;
        }
    }
    if i != b.len() {
        return None;
    }
    let date = brulion_dates::parse_iso_date(day);
    let valid = (0..24).contains(&hour) && (0..60).contains(&minute) && (0..60).contains(&second);
    Some(match (date, valid) {
        (Some(d), true) => {
            let t = Time::new(hour as i8, minute as i8, second as i8, 0).ok()?;
            Some(DateValue::civil(d.to_datetime(t), true))
        }
        _ => None,
    })
}

/// Turns a link target into a LinkValue (`LinkResolver`): target, display, subpath, embed.
pub type LinkResolver<'r> = dyn FnMut(&str, &str, &str, bool) -> LinkValue + 'r;

/// A `[[target#sub|display]]` (or `![[…]]`) link written alone; None otherwise.
pub fn parse_link_text(text: &str, resolve: &mut LinkResolver<'_>) -> Option<Value> {
    let mut s = text.trim();
    let mut embed = false;
    if let Some(rest) = s.strip_prefix('!') {
        embed = true;
        s = rest;
    }
    if !s.starts_with("[[") || !s.ends_with("]]") || utf16_len(s) < 5 {
        return None;
    }
    let inner = &s[2..s.len() - 2];
    if inner.contains("[[") || inner.contains("]]") || inner.contains('\n') {
        return None;
    }
    let mut target = inner;
    let mut display = String::new();
    if let Some(bar) = inner.find('|') {
        target = &inner[..bar];
        display = inner[bar + 1..].trim().to_owned();
    }
    let mut subpath = String::new();
    if let Some(hash) = target.find('#') {
        subpath = target[hash + 1..].trim().to_owned();
        target = &target[..hash];
    }
    Some(Value::link(resolve(
        target.trim(),
        &display,
        &subpath,
        embed,
    )))
}

/// `^-?\d+(?:\.\d+)?$` (ASCII digits).
fn is_plain_number(s: &str) -> bool {
    let t = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match t.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (t, None),
    };
    !int.is_empty()
        && int.bytes().all(|b| b.is_ascii_digit())
        && frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
}

/// What a `key:: value` value or a frontmatter string means to Dataview: a link, a date, a
/// number, a boolean, a duration, a list of links (or of tags for `tags`), else the trimmed text.
pub fn parse_field_value(
    key: &str,
    raw: &str,
    resolve: &mut LinkResolver<'_>,
) -> Result<Value, EvalError> {
    let s = raw.trim();
    let k = canonical_key(key);
    if matches!(k.as_str(), "tags" | "tag" | "aliases" | "alias") {
        let tags = k.starts_with("tag");
        let names = brulion_markdown::properties::names_from(
            &brulion_markdown::value::Value::String(s.to_owned()),
            tags,
        );
        let items = names
            .into_iter()
            .map(|name| Value::string(if tags { format!("#{name}") } else { name }))
            .collect();
        return Value::list(items);
    }
    if s.is_empty() {
        return Ok(Value::Null);
    }
    if let Some(link) = parse_link_text(s, resolve) {
        return Ok(link);
    }
    if let Some(date) = parse_date(s) {
        return Ok(Value::Date(date));
    }
    if is_plain_number(s) {
        return Ok(Value::Number(brulion_qt::to_double(s).unwrap_or(0.0)));
    }
    if brulion_qt::eq_ignoring_case(s, "true") {
        return Ok(Value::Boolean(true));
    }
    if brulion_qt::eq_ignoring_case(s, "false") {
        return Ok(Value::Boolean(false));
    }
    if s.chars().next().is_some_and(unicode::is_digit)
        && let Some(dur) = parse_duration(s)
    {
        return Ok(Value::Duration(dur));
    }
    if s.contains(',') && s.contains("[[") {
        let mut links = Vec::new();
        for part in brulion_markdown::properties::split_top_level_commas(s) {
            match parse_link_text(&part, resolve) {
                Some(link) => links.push(link),
                None => return Ok(Value::string(s)),
            }
        }
        if links.len() > 1 {
            return Value::list(links);
        }
    }
    Ok(Value::string(s))
}
