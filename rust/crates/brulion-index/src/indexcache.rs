//! The index cache (`indexcache.h`, docs/PERFORMANCE.md L2): a notebook's parsed notes and its
//! full-text index kept on the device (`<device state folder>/index-cache.bin`), so opening the
//! notebook again parses only what changed.
//!
//! This module holds the file's format — the note records, the header with the file's
//! [`Identity`], the directory and the footer — read by [`Reader`] and written by [`Writer`] from
//! an owned, immutable [`SnapshotData`]. The search section's body is the full-text index's own
//! codec (`search.rs`); here it is bytes: [`SearchSection`] writes it, [`Reader::search_body`]
//! hands it back.
//!
//! The format is the C++'s, byte for byte (R8: both read what either writes until the facade
//! switches):
//!
//! ```text
//! (little-endian; varint = unsigned LEB128, zigzag for signed values; str = varint
//!  (UTF-8 byte length + 1) << 1 | utf16, then the bytes; 0 = null)
//!   header    "BRULIDX1" | u32 0x01020304 | varint format | varint parser | varint search
//!             | str qt | str app | str parse fingerprint | str vault id | u64 fnv1a64(header so far)
//!   records   per note: body | u64 fnv1a64(body)
//!   search    optional: body | u64 fnv1a64(body)
//!   directory varint count | count × {str path, varint size, zigzag mtime, u64 content key,
//!             varint body offset, varint body length (0: no record)} | u64 fnv1a64(directory)
//!   footer    48 bytes: u64 directory offset | u64 directory length | u64 search offset
//!             | u64 search length (0: none) | u32 notes | u32 flags | "BRULEND1"
//! ```
//!
//! A record holds what the parse cannot recompute cheaply; title, children, headings, tasks,
//! reminders, block ids and the journal date are derived again on decoding, as `parseNote` derives
//! them. Every record is checked against the text it is decoded for: a line past the text's last
//! line, an offset past its end or a parent after its child refuse the record (the note is parsed
//! instead), so a record written for another text of the same size and content key (a collision,
//! or one forged by a sync peer) can mislabel only that note, never point outside it. Corrupt
//! input never panics nor allocates more than the file holds.
//!
//! # Where it matches Qt on purpose
//!
//! * Positions are written in UTF-16 code units, as the C++'s `QString` counts them: a link's
//!   `from`/`to`, a block's raw slice (`from`, `to`) and its text's place in the raw lines. They
//!   are converted from and to byte offsets (R5) here, at the format's edge.
//! * Strings are UTF-8, and an empty one is written in the C++ parser's form: null (0) for the
//!   fields its parser leaves null when empty (block ids, languages, texts, link displays,
//!   headings and block ids, reminder recurrences and texts, a property's empty value), an empty
//!   string for the others (a link's target — `[[#^id]]` —, a task's text unless its block's text
//!   is empty too, list items, keys). So a record of a parse is the C++'s byte for byte (4000
//!   generated notes, the frozen corpus, 150 whole files). The UTF-16 form (strings with lone
//!   surrogates) is read, lone surrogates becoming U+FFFD; `QString::fromUtf8`'s dropped leading
//!   byte order mark is matched (`brulion_qt::from_utf8`).
//! * `QVariantMap` keys are written in `QString` order (UTF-16 code units, `utf16_cmp`), not in
//!   the `BTreeMap`'s byte order.
//! * Dates are Julian day numbers (`QDate::toJulianDay`), times milliseconds since midnight.
//! * [`content_key`] is FNV-1a 64 over the text's UTF-16 code units, little-endian.
//!
//! # Differences
//!
//! * Rust has one empty string where the C++ has two (null and empty): a record that is no
//!   parse's (a mutated or hand-made one) decodes to the same note, but encoded again it writes
//!   each empty string in the parser's form.
//! * Decoding refuses ([`Refusal::Unrepresentable`]) what the C++ reads but Rust cannot hold: a
//!   position inside a surrogate pair (the C++ would cut the pair in two), a date beyond `jiff`'s
//!   years −9999…9999, an invalid date in a date spec or an optional date, an invalid `QTime`
//!   (tag 2), a negative heading level. No parse writes one; the note is parsed instead.
//! * A raw slice of length 0 is a text of its own here (`SharedText::slice` of an empty range).
//! * A `QDate`/`QDateTime` frontmatter value ([`Value::Date`], [`Value::DateTime`]) makes no
//!   record, as any type the format cannot hold.
//! * [`decode_note`] takes the text as an `Arc<str>`: the decoded blocks' slices share it, as
//!   `parse_note_shared`'s do.
//! * [`Identity::current`] takes the full-text index's format and the Qt and app version strings
//!   as arguments (no globals); [`Reader::open`] returns the reason as an `Err`.
//! * The stepped [`Writer`] asks `out_of_time` instead of reading a clock (R7); the search
//!   section comes through the [`SearchSection`] trait (the full-text index's codec).

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_dates::{Date, DateSpec, Time};
use brulion_markdown::{
    Block, BlockKind, Heading, Link, LinkKind, ParsedNote, Priority, Reminder, SharedText, Task,
    TaskStatus, Value, VaultConfig,
};
use brulion_text::fnv1a64;
use brulion_text_offsets::OffsetMap;
use brulion_util::strings::utf16_cmp;
use jiff::civil::DateTime;

/// Bump when the encoding changes (also when Block, Task, Reminder or Link gain a field).
pub const FORMAT_VERSION: u32 = 2;

const HEADER_MAGIC: &[u8; 8] = b"BRULIDX1";
const FOOTER_MAGIC: &[u8; 8] = b"BRULEND1";
const BYTE_ORDER_MARK: u32 = 0x0102_0304;
const FOOTER_SIZE: usize = 48;
const MAX_VARIANT_DEPTH: usize = 32;

/// `VaultIndex::contentKey`: FNV-1a 64 over the text's UTF-16 code units, each little-endian
/// (low byte, then high byte) — what the cache's records and the search documents are validated
/// with.
pub fn content_key(text: &str) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    if text.is_ascii() {
        for &b in text.as_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(PRIME);
            h = h.wrapping_mul(PRIME); // the high byte, 0
        }
        return h;
    }
    for u in text.encode_utf16() {
        h ^= u64::from(u & 0xff);
        h = h.wrapping_mul(PRIME);
        h ^= u64::from(u >> 8);
        h = h.wrapping_mul(PRIME);
    }
    h
}

/// `VaultIndex::parseFingerprint`: the config fields parsing depends on (journals folder, journal
/// file format, default reminder time as `HH:mm:ss.zzz`) as one string.
pub fn parse_fingerprint(config: &VaultConfig) -> String {
    let t = config.default_reminder_time;
    format!(
        "{}\u{1f}{}\u{1f}{:02}:{:02}:{:02}.{:03}",
        config.journals_folder,
        config.journal_file_format,
        t.hour(),
        t.minute(),
        t.second(),
        t.subsec_nanosecond() / 1_000_000
    )
}

// ---- writing ------------------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Out {
    b: Vec<u8>,
}

impl Out {
    fn u8(&mut self, v: u8) {
        self.b.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn varint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.b.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.b.push(v as u8);
    }
    fn zigzag(&mut self, v: i64) {
        self.varint(((v as u64) << 1) ^ ((v >> 63) as u64));
    }
    fn boolean(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    /// A string (`None`: the C++'s null `QString`).
    fn str(&mut self, s: Option<&str>) {
        match s {
            None => self.varint(0),
            Some(s) => {
                self.varint(((s.len() as u64) << 1) + 1);
                self.b.extend_from_slice(s.as_bytes());
            }
        }
    }
    /// A string the C++ keeps null when empty.
    fn str_null(&mut self, s: &str) {
        self.str(if s.is_empty() { None } else { Some(s) });
    }
    /// A string the C++ keeps as written (never null).
    fn text(&mut self, s: &str) {
        self.str(Some(s));
    }
}

// ---- reading (bounds-checked, sticky failure) ----------------------------------------------------

struct In<'a> {
    data: &'a [u8],
    p: usize,
    failed: bool,
    /// The failure is a value the C++ reads but Rust cannot hold ([`Refusal::Unrepresentable`]).
    unrepresentable: bool,
}

impl<'a> In<'a> {
    fn new(data: &'a [u8]) -> Self {
        In {
            data,
            p: 0,
            failed: false,
            unrepresentable: false,
        }
    }
    /// The refusal of a record this reader failed on (or is about to).
    fn refusal(&self) -> Refusal {
        if self.unrepresentable {
            Refusal::Unrepresentable
        } else {
            Refusal::Malformed
        }
    }
    /// Fail on a value the C++ would read (an invalid date or time, a date beyond jiff's years).
    fn cannot_hold(&mut self) {
        if !self.failed {
            self.unrepresentable = true;
        }
        self.fail();
    }
    fn at_end(&self) -> bool {
        self.p == self.data.len()
    }
    fn remaining(&self) -> usize {
        if self.failed {
            0
        } else {
            self.data.len() - self.p
        }
    }
    fn fail(&mut self) {
        self.failed = true;
        self.p = self.data.len();
    }
    fn u8(&mut self) -> u8 {
        if self.failed || self.p >= self.data.len() {
            self.fail();
            return 0;
        }
        let v = self.data[self.p];
        self.p += 1;
        v
    }
    fn u32(&mut self) -> u32 {
        let mut v = 0u32;
        for i in 0..4 {
            v |= u32::from(self.u8()) << (8 * i);
        }
        v
    }
    fn u64(&mut self) -> u64 {
        let mut v = 0u64;
        for i in 0..8 {
            v |= u64::from(self.u8()) << (8 * i);
        }
        v
    }
    fn varint(&mut self) -> u64 {
        let mut v = 0u64;
        let mut shift = 0;
        while shift < 64 {
            let b = self.u8();
            if self.failed {
                return 0;
            }
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return v;
            }
            shift += 7;
        }
        self.fail(); // longer than 10 bytes
        0
    }
    fn zigzag(&mut self) -> i64 {
        let v = self.varint();
        ((v >> 1) as i64) ^ -((v & 1) as i64)
    }
    /// A count of elements of at least `min_bytes` bytes each: never more than the rest holds.
    fn count(&mut self, min_bytes: usize) -> usize {
        let n = self.varint();
        if self.failed || n > (self.remaining() / min_bytes.max(1)) as u64 {
            self.fail();
            return 0;
        }
        n as usize
    }
    fn small(&mut self, max: u64) -> u64 {
        let v = self.varint();
        if v > max {
            self.fail();
            return 0;
        }
        v
    }
    fn int_value(&mut self) -> i64 {
        let v = self.zigzag();
        if v < i64::from(i32::MIN) || v > i64::from(i32::MAX) {
            self.fail();
            return 0;
        }
        v
    }
    /// A non-negative `int` (lines, depths, offsets): a negative one fails.
    fn index(&mut self) -> usize {
        let v = self.int_value();
        if v < 0 {
            self.fail();
            return 0;
        }
        v as usize
    }
    fn boolean(&mut self) -> bool {
        let v = self.u8();
        if v > 1 {
            self.fail();
        }
        v == 1
    }
    /// A string; `None` for null (and on failure).
    fn str(&mut self) -> Option<String> {
        let tag = self.varint();
        if self.failed || tag == 0 {
            return None;
        }
        let bytes = (tag - 1) >> 1;
        let utf16 = (tag - 1) & 1 != 0;
        if bytes > self.remaining() as u64 || (utf16 && !bytes.is_multiple_of(2)) {
            self.fail();
            return None;
        }
        let raw = &self.data[self.p..self.p + bytes as usize];
        self.p += bytes as usize;
        if !utf16 {
            return Some(from_utf8_qt(raw));
        }
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
    fn string(&mut self) -> String {
        self.str().unwrap_or_default()
    }
    fn take(&mut self, n: usize) -> &'a [u8] {
        if n > self.remaining() {
            self.fail();
            return &[];
        }
        let v = &self.data[self.p..self.p + n];
        self.p += n;
        v
    }
}

/// `QString::fromUtf8`: a leading byte order mark dropped, one U+FFFD per bad byte.
fn from_utf8_qt(bytes: &[u8]) -> String {
    brulion_qt::from_utf8(bytes)
}

// ---- values -------------------------------------------------------------------------------------

const V_INVALID: u8 = 0;
const V_BOOL: u8 = 1;
const V_LONG_LONG: u8 = 2;
const V_DOUBLE: u8 = 3;
const V_STRING: u8 = 4;
const V_STRING_LIST: u8 = 5;
const V_LIST: u8 = 6;
const V_MAP: u8 = 7;

fn write_strings(o: &mut Out, l: &[String]) {
    o.varint(l.len() as u64);
    for s in l {
        o.text(s);
    }
}

fn read_strings(i: &mut In) -> Vec<String> {
    let n = i.count(1);
    let mut l = Vec::with_capacity(n);
    for _ in 0..n {
        if i.failed {
            break;
        }
        l.push(i.string());
    }
    l
}

/// The keys of a map in `QMap` order (UTF-16 code units).
fn qt_ordered<V>(m: &BTreeMap<String, V>) -> Vec<(&String, &V)> {
    let mut items: Vec<(&String, &V)> = m.iter().collect();
    if items.iter().any(|(k, _)| !k.is_ascii()) {
        items.sort_by(|a, b| utf16_cmp(a.0, b.0));
    }
    items
}

/// False when a value (or something in it) has a type the format cannot hold.
fn write_map(o: &mut Out, m: &BTreeMap<String, Value>, depth: usize) -> bool {
    o.varint(m.len() as u64);
    for (key, value) in qt_ordered(m) {
        o.text(key);
        if !write_variant(o, value, depth + 1) {
            return false;
        }
    }
    true
}

fn read_map(i: &mut In, depth: usize) -> BTreeMap<String, Value> {
    let n = i.count(2);
    let mut m = BTreeMap::new();
    for _ in 0..n {
        if i.failed {
            break;
        }
        let key = i.string();
        let value = read_variant(i, depth + 1);
        m.insert(key, value);
    }
    m
}

fn write_variant(o: &mut Out, v: &Value, depth: usize) -> bool {
    if depth > MAX_VARIANT_DEPTH {
        return false;
    }
    match v {
        Value::Null => o.u8(V_INVALID),
        Value::Bool(b) => {
            o.u8(V_BOOL);
            o.boolean(*b);
        }
        Value::Int(n) => {
            o.u8(V_LONG_LONG);
            o.zigzag(*n);
        }
        Value::Double(d) => {
            o.u8(V_DOUBLE);
            o.u64(d.to_bits());
        }
        Value::String(s) => {
            o.u8(V_STRING);
            // (An empty property value, `pusty::`, is a null QString in the C++.)
            o.str_null(s);
        }
        Value::StringList(l) => {
            o.u8(V_STRING_LIST);
            write_strings(o, l);
        }
        Value::List(l) => {
            o.u8(V_LIST);
            o.varint(l.len() as u64);
            return l.iter().all(|e| write_variant(o, e, depth + 1));
        }
        Value::Map(m) => {
            o.u8(V_MAP);
            return write_map(o, m, depth);
        }
        Value::Date(_) | Value::DateTime(_) => return false,
    }
    true
}

fn read_variant(i: &mut In, depth: usize) -> Value {
    if depth > MAX_VARIANT_DEPTH {
        i.fail();
        return Value::Null;
    }
    match i.u8() {
        V_INVALID => Value::Null,
        V_BOOL => Value::Bool(i.boolean()),
        V_LONG_LONG => Value::Int(i.zigzag()),
        V_DOUBLE => Value::Double(f64::from_bits(i.u64())),
        // (A null QString in a QVariant reads as an empty string here.)
        V_STRING => Value::String(i.string()),
        V_STRING_LIST => Value::StringList(read_strings(i)),
        V_LIST => {
            let n = i.count(1);
            let mut l = Vec::with_capacity(n);
            for _ in 0..n {
                if i.failed {
                    break;
                }
                l.push(read_variant(i, depth + 1));
            }
            Value::List(l)
        }
        V_MAP => Value::Map(read_map(i, depth)),
        _ => {
            i.fail();
            Value::Null
        }
    }
}

// ---- dates ----------------------------------------------------------------------------------------

/// `QDate::toJulianDay` (proleptic Gregorian; jiff's year 0 is `QDate`'s year −1).
fn julian_day(d: Date) -> i64 {
    let y = i64::from(d.year());
    let m = i64::from(d.month());
    let day = i64::from(d.day());
    // Howard Hinnant's days_from_civil, then the Julian day of 1970-01-01.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + 2_440_588
}

/// `QDate::fromJulianDay`; `None` outside jiff's range.
fn from_julian_day(jd: i64) -> Option<Date> {
    let z = jd.checked_sub(2_440_588)?.checked_add(719_468)?;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    let y = i16::try_from(y).ok()?;
    Date::new(y, m as i8, d as i8).ok()
}

fn write_date(o: &mut Out, d: Date) {
    o.boolean(true);
    o.zigzag(julian_day(d));
}

/// `QDate`'s range of Julian days (`QDate::minJd()`, `maxJd()`).
const QDATE_JD: std::ops::RangeInclusive<i64> = -784_350_574_879..=784_354_017_364;

/// A date; `None` for an invalid (null) one. Fails on a date jiff cannot hold.
fn read_date(i: &mut In) -> Option<Date> {
    if !i.boolean() {
        return None;
    }
    let jd = i.zigzag();
    let d = from_julian_day(jd);
    if d.is_none() {
        if QDATE_JD.contains(&jd) {
            i.cannot_hold(); // a valid QDate beyond jiff's years
        } else {
            i.fail();
        }
    }
    d
}

fn time_ms(t: Time) -> u64 {
    (u64::from(t.hour() as u8) * 3600
        + u64::from(t.minute() as u8) * 60
        + u64::from(t.second() as u8))
        * 1000
        + u64::from(t.subsec_nanosecond() as u32 / 1_000_000)
}

fn write_time(o: &mut Out, t: Option<Time>) {
    match t {
        None => o.u8(0),
        Some(t) => {
            o.u8(1);
            o.varint(time_ms(t));
        }
    }
}

/// A time: `Ok(None)` absent, `Ok(Some)` a time; fails (and gives `None`) on an invalid `QTime`
/// (tag 2), which no parse makes.
fn read_time(i: &mut In) -> Option<Time> {
    match i.u8() {
        0 => None,
        1 => {
            let ms = i.varint();
            if ms >= 24 * 3600 * 1000 {
                i.fail();
                return None;
            }
            let secs = ms / 1000;
            Time::new(
                (secs / 3600) as i8,
                ((secs / 60) % 60) as i8,
                (secs % 60) as i8,
                ((ms % 1000) * 1_000_000) as i32,
            )
            .ok()
        }
        2 => {
            i.cannot_hold(); // an invalid QTime: no parse makes one
            None
        }
        _ => {
            i.fail();
            None
        }
    }
}

fn write_spec(o: &mut Out, s: &DateSpec) {
    write_date(o, s.date);
    write_time(o, s.time);
}

fn read_spec(i: &mut In) -> Option<DateSpec> {
    let date = read_date(i);
    let time = read_time(i);
    match date {
        Some(date) => Some(DateSpec { date, time }),
        None => {
            // An invalid date in a spec: the parser never writes one.
            i.cannot_hold();
            None
        }
    }
}

fn write_opt_spec(o: &mut Out, s: &Option<DateSpec>) {
    o.boolean(s.is_some());
    if let Some(s) = s {
        write_spec(o, s);
    }
}

fn read_opt_spec(i: &mut In) -> Option<DateSpec> {
    if !i.boolean() {
        return None;
    }
    read_spec(i)
}

fn write_opt_date(o: &mut Out, d: &Option<Date>) {
    o.boolean(d.is_some());
    if let Some(d) = d {
        write_date(o, *d);
    }
}

fn read_opt_date(i: &mut In) -> Option<Date> {
    if !i.boolean() {
        return None;
    }
    let d = read_date(i);
    if d.is_none() {
        i.cannot_hold(); // an optional invalid date: never written
    }
    d
}

// ---- tasks ----------------------------------------------------------------------------------------

fn status_number(s: TaskStatus) -> u64 {
    match s {
        TaskStatus::Todo => 0,
        TaskStatus::Doing => 1,
        TaskStatus::Done => 2,
        TaskStatus::Cancelled => 3,
        TaskStatus::Deferred => 4,
    }
}

fn status_of(n: u64) -> TaskStatus {
    match n {
        1 => TaskStatus::Doing,
        2 => TaskStatus::Done,
        3 => TaskStatus::Cancelled,
        4 => TaskStatus::Deferred,
        _ => TaskStatus::Todo,
    }
}

fn priority_number(p: Priority) -> u64 {
    match p {
        Priority::None => 0,
        Priority::Lowest => 1,
        Priority::Low => 2,
        Priority::Medium => 3,
        Priority::High => 4,
        Priority::Highest => 5,
    }
}

fn priority_of(n: u64) -> Priority {
    match n {
        1 => Priority::Lowest,
        2 => Priority::Low,
        3 => Priority::Medium,
        4 => Priority::High,
        5 => Priority::Highest,
        _ => Priority::None,
    }
}

fn kind_number(k: BlockKind) -> u64 {
    match k {
        BlockKind::ListItem => 0,
        BlockKind::Paragraph => 1,
        BlockKind::Heading => 2,
        BlockKind::Code => 3,
        BlockKind::Table => 4,
        BlockKind::Quote => 5,
        BlockKind::Callout => 6,
        BlockKind::Rule => 7,
        BlockKind::Html => 8,
        BlockKind::Frontmatter => 9,
    }
}

fn kind_of(n: u64) -> BlockKind {
    match n {
        0 => BlockKind::ListItem,
        2 => BlockKind::Heading,
        3 => BlockKind::Code,
        4 => BlockKind::Table,
        5 => BlockKind::Quote,
        6 => BlockKind::Callout,
        7 => BlockKind::Rule,
        8 => BlockKind::Html,
        9 => BlockKind::Frontmatter,
        _ => BlockKind::Paragraph,
    }
}

fn link_kind_number(k: LinkKind) -> u64 {
    match k {
        LinkKind::Wiki => 0,
        LinkKind::Embed => 1,
        LinkKind::BlockRef => 2,
        LinkKind::BlockEmbed => 3,
        LinkKind::Markdown => 4,
        LinkKind::Url => 5,
    }
}

fn link_kind_of(n: u64) -> LinkKind {
    match n {
        1 => LinkKind::Embed,
        2 => LinkKind::BlockRef,
        3 => LinkKind::BlockEmbed,
        4 => LinkKind::Markdown,
        5 => LinkKind::Url,
        _ => LinkKind::Wiki,
    }
}

/// `block_text_empty`: the C++ parser gives a task without words the block's text — null when
/// that is empty too — or its cleaned first line, an empty string.
fn write_task(o: &mut Out, t: &Task, block_text_empty: bool) {
    o.varint(status_number(t.status));
    o.str_null(&t.marker);
    if t.text.is_empty() && block_text_empty {
        o.str(None);
    } else {
        o.text(&t.text);
    }
    o.zigzag(t.line as i64);
    write_opt_spec(o, &t.due);
    write_opt_spec(o, &t.scheduled);
    write_opt_spec(o, &t.start);
    write_opt_date(o, &t.created);
    write_opt_date(o, &t.done_date);
    write_opt_date(o, &t.cancelled_date);
    o.str_null(&t.recurrence);
    o.varint(priority_number(t.priority));
    o.str_null(&t.id);
    write_strings(o, &t.depends_on);
    o.zigzag(t.clocked_seconds);
    // A running clock's start as written: local wall-clock date and time, never an instant.
    o.boolean(t.clock_start.is_some());
    if let Some(c) = t.clock_start {
        write_date(o, c.date());
        write_time(o, Some(c.time()));
    }
}

fn read_task(i: &mut In) -> Task {
    let status = status_of(i.small(4));
    let marker = i.string();
    let text = i.string();
    let line = i.index();
    let due = read_opt_spec(i);
    let scheduled = read_opt_spec(i);
    let start = read_opt_spec(i);
    let created = read_opt_date(i);
    let done_date = read_opt_date(i);
    let cancelled_date = read_opt_date(i);
    let recurrence = i.string();
    let priority = priority_of(i.small(5));
    let id = i.string();
    let depends_on = read_strings(i);
    let clocked_seconds = i.zigzag();
    let mut clock_start: Option<DateTime> = None;
    if i.boolean() {
        let date = read_date(i);
        let time = read_time(i);
        match (date, time) {
            (Some(d), Some(t)) => clock_start = Some(d.to_datetime(t)),
            _ => i.fail(),
        }
    }
    Task {
        status,
        marker,
        text,
        line,
        due,
        scheduled,
        start,
        created,
        done_date,
        cancelled_date,
        recurrence,
        priority,
        id,
        depends_on,
        clocked_seconds,
        clock_start,
    }
}

// ---- notes ----------------------------------------------------------------------------------------

/// UTF-16 positions of one buffer (byte offsets of ASCII text are its units).
struct Units<'a> {
    text: &'a str,
    map: Option<OffsetMap>,
}

impl<'a> Units<'a> {
    fn new(text: &'a str) -> Self {
        Units {
            text,
            map: if text.is_ascii() {
                None
            } else {
                Some(OffsetMap::new(text))
            },
        }
    }
    fn len(&self) -> usize {
        self.map
            .as_ref()
            .map_or(self.text.len(), OffsetMap::utf16_len)
    }
    /// The UTF-16 offset of a byte offset.
    fn units(&self, byte: usize) -> usize {
        self.map.as_ref().map_or(byte, |m| m.utf16(byte))
    }
    /// The byte offset of a UTF-16 offset; `None` inside a surrogate pair or past the end.
    fn byte(&self, units: usize) -> Option<usize> {
        if units > self.len() {
            return None;
        }
        match &self.map {
            None => Some(units),
            Some(m) => {
                let b = m.utf8(units);
                (m.utf16(b) == units).then_some(b)
            }
        }
    }
}

fn same_buffer(buf: &Arc<str>, content: &str) -> bool {
    std::ptr::eq(buf.as_ptr(), content.as_ptr()) && buf.len() == content.len() || **buf == *content
}

/// The body of a note's record: `None` when the note holds a value the format cannot carry (a
/// frontmatter date, nesting deeper than 32). `content` is the text `note` was parsed from.
pub fn encode_note(note: &ParsedNote, content: &str) -> Option<Vec<u8>> {
    let mut o = Out::default();
    if !write_map(&mut o, &note.frontmatter, 0) || !write_map(&mut o, &note.properties, 0) {
        return None;
    }
    write_strings(&mut o, &note.aliases);
    write_strings(&mut o, &note.tags);
    let units = Units::new(content);
    // Buffers other than the content (texts of their own never need positions; a raw slice of
    // another buffer is converted in that buffer, as the C++ writes its positions).
    #[expect(
        clippy::disallowed_types,
        reason = "pointer-keyed UTF-16 offset cache per raw slice buffer; lookup-only and never iterated"
    )]
    let mut others: std::collections::HashMap<*const u8, Units> = std::collections::HashMap::new();
    o.varint(note.blocks.len() as u64);
    for b in &note.blocks {
        o.str_null(&b.id);
        o.varint(kind_number(b.kind));
        o.zigzag(b.line as i64);
        o.zigzag(b.end_line as i64);
        o.zigzag(b.own_end_line as i64);
        o.zigzag(b.depth as i64);
        // The raw lines: 0 = a slice (from, to), 1 = a string of their own.
        let raw_in_content = b.raw.is_slice() && same_buffer(b.raw.buffer(), content);
        let (raw_from, raw_to) = if b.raw.is_slice() {
            let u = if raw_in_content {
                &units
            } else {
                others
                    .entry(b.raw.buffer().as_ptr())
                    .or_insert_with(|| Units::new(b.raw.buffer()))
            };
            (u.units(b.raw.from()), u.units(b.raw.to()))
        } else {
            (0, 0)
        };
        if b.raw.is_slice() {
            o.u8(0);
            o.varint(raw_from as u64);
            o.varint(raw_to as u64);
        } else {
            o.u8(1);
            o.str_null(&b.raw);
        }
        write_text(&mut o, b, raw_in_content, raw_from, raw_to, content, &units);
        o.zigzag(b.heading_level as i64);
        o.str_null(&b.lang);
        // The YAML frontmatter block shares the page's properties.
        let page_properties = b.kind == BlockKind::Frontmatter
            && !b.properties.is_empty()
            && b.properties == note.properties;
        o.boolean(page_properties);
        if !page_properties && !write_map(&mut o, &b.properties, 0) {
            return None;
        }
        o.boolean(b.task.is_some());
        if let Some(t) = &b.task {
            write_task(&mut o, t, b.text.is_empty());
        }
        o.varint(b.reminders.len() as u64);
        for r in &b.reminders {
            write_spec(&mut o, &r.at);
            o.boolean(r.alarm);
            o.str_null(&r.recurrence);
            let block_text = r.text == *b.text && (r.text.is_empty() == b.text.is_empty());
            o.boolean(block_text);
            if !block_text {
                o.str_null(&r.text);
            }
            o.zigzag(r.line as i64);
        }
        write_strings(&mut o, &b.tags);
        o.zigzag(b.parent.map_or(-1, |p| p as i64));
    }
    o.varint(note.links.len() as u64);
    for l in &note.links {
        o.varint(link_kind_number(l.kind));
        o.text(&l.target); // (`[[#^id]]`: an empty target, not a null one)
        o.str_null(&l.display);
        o.str_null(&l.heading);
        o.str_null(&l.block_id);
        o.zigzag(l.line as i64);
        o.zigzag(units.units(l.from) as i64);
        o.zigzag(units.units(l.to) as i64);
    }
    Some(o.b)
}

/// A block's text: 0 = its own string, 1 = found in the note's text at the block's raw lines
/// (UTF-16 offset from the raw's start, length in UTF-16 units).
fn write_text(
    o: &mut Out,
    b: &Block,
    raw_in_content: bool,
    raw_from_units: usize,
    raw_to_units: usize,
    content: &str,
    units: &Units,
) {
    let text = &b.text;
    if !text.is_empty() && b.raw.is_slice() && raw_to_units <= units.len() {
        let within = text.is_slice()
            && raw_in_content
            && same_buffer(text.buffer(), content)
            && text.from() >= b.raw.from()
            && text.to() <= b.raw.to();
        let at_units: Option<usize> = if within {
            Some(units.units(text.from()) - raw_from_units)
        } else {
            // The C++ looks in the content at the raw's UTF-16 range.
            match (units.byte(raw_from_units), units.byte(raw_to_units)) {
                (Some(rf), Some(rt)) if rf <= rt => content[rf..rt]
                    .find(text.as_str())
                    .map(|at| units.units(rf + at) - raw_from_units),
                _ => None,
            }
        };
        if let Some(at) = at_units {
            o.u8(1);
            o.varint(at as u64);
            o.varint(brulion_util::strings::utf16_len(text) as u64);
            return;
        }
    }
    o.u8(0);
    o.str_null(text);
}

/// The index of the last line of `content` as the parser counts lines ("\n", "\r\n" and a lone
/// "\r" end one).
fn last_line_index(content: &str) -> usize {
    let bytes = content.as_bytes();
    let lf = bytes.iter().filter(|&&b| b == b'\n').count();
    let cr = bytes.iter().filter(|&&b| b == b'\r').count();
    let mut ends = lf + cr;
    if cr > 0 {
        ends -= bytes.windows(2).filter(|w| w == b"\r\n").count();
    }
    ends.min(i32::MAX as usize)
}

/// Why [`decode_note_checked`] refused a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Malformed, or not fitting the text (the C++ refuses it too).
    Malformed,
    /// A value the C++ reads but Rust cannot hold: a position inside a surrogate pair, a date
    /// beyond jiff's years, an invalid date or time, a negative heading level. No parse writes
    /// one; the note is parsed instead.
    Unrepresentable,
}

/// The note of a record body for `content` (the text the record was written for, which the
/// caller checked by size and content key): exactly what `parse_note(path, content, config)`
/// returns; `None` when the body is malformed or does not fit the text.
pub fn decode_note(
    body: &[u8],
    path: &str,
    content: &Arc<str>,
    config: &VaultConfig,
) -> Option<ParsedNote> {
    decode_note_checked(body, path, content, config).ok()
}

/// [`decode_note`] with the reason of a refusal.
pub fn decode_note_checked(
    body: &[u8],
    path: &str,
    content: &Arc<str>,
    config: &VaultConfig,
) -> Result<ParsedNote, Refusal> {
    let mut i = In::new(body);
    let last_line = last_line_index(content);
    let bad_line = |line: usize| line > last_line;
    let units = Units::new(content);
    let mut note = ParsedNote {
        path: path.to_owned(),
        title: brulion_util::paths::page_title(path).to_owned(),
        ..ParsedNote::default()
    };
    note.frontmatter = read_map(&mut i, 0);
    note.properties = read_map(&mut i, 0);
    note.aliases = read_strings(&mut i);
    note.tags = read_strings(&mut i);
    let block_count = i.count(10);
    note.blocks.reserve(block_count);
    for index in 0..block_count {
        if i.failed {
            break;
        }
        let mut b = Block {
            id: i.string(),
            kind: kind_of(i.small(9)),
            ..Block::default()
        };
        let line = i.int_value();
        let end_line = i.int_value();
        let own_end_line = i.int_value();
        let depth = i.int_value();
        if line < 0
            || end_line < line
            || own_end_line < line
            || depth < 0
            || bad_line(end_line as usize)
            || bad_line(own_end_line as usize)
        {
            i.fail();
        }
        b.line = line.max(0) as usize;
        b.end_line = end_line.max(0) as usize;
        b.own_end_line = own_end_line.max(0) as usize;
        b.depth = depth.max(0) as usize;
        let (raw_from_units, raw_slice);
        match i.u8() {
            0 => {
                let from = i.varint();
                let to = i.varint();
                if from > to || to > units.len() as u64 {
                    return Err(i.refusal());
                }
                let bf = units.byte(from as usize).ok_or(Refusal::Unrepresentable)?;
                let bt = units.byte(to as usize).ok_or(Refusal::Unrepresentable)?;
                b.raw = SharedText::slice(content, bf, bt);
                raw_from_units = from as usize;
                raw_slice = Some((bf, bt, (to - from) as usize));
            }
            1 => {
                b.raw = SharedText::own(i.string());
                raw_from_units = 0;
                raw_slice = None;
            }
            _ => return Err(i.refusal()),
        }
        match i.u8() {
            0 => b.text = SharedText::own(i.string()),
            1 => {
                let at = i.varint();
                let length = i.varint();
                let (_, _, raw_units) = raw_slice.ok_or(i.refusal())?;
                if length == 0 || at > raw_units as u64 || length > raw_units as u64 - at {
                    return Err(i.refusal());
                }
                let from = units
                    .byte(raw_from_units + at as usize)
                    .ok_or(Refusal::Unrepresentable)?;
                let to = units
                    .byte(raw_from_units + (at + length) as usize)
                    .ok_or(Refusal::Unrepresentable)?;
                b.text = SharedText::slice(content, from, to);
            }
            _ => return Err(i.refusal()),
        }
        b.heading_level = match usize::try_from(i.int_value()) {
            Ok(level) => level,
            Err(_) => {
                i.cannot_hold(); // a negative heading level
                0
            }
        };
        b.lang = i.string();
        b.properties = if i.boolean() {
            note.properties.clone()
        } else {
            read_map(&mut i, 0)
        };
        if i.boolean() {
            let t = read_task(&mut i);
            if bad_line(t.line) {
                return Err(i.refusal());
            }
            b.task = Some(Arc::new(t));
        }
        let reminders = i.count(5);
        b.reminders.reserve(reminders);
        for _ in 0..reminders {
            if i.failed {
                break;
            }
            let at = read_spec(&mut i);
            let alarm = i.boolean();
            let recurrence = i.string();
            let text = if i.boolean() {
                b.text.as_str().to_owned()
            } else {
                i.string()
            };
            let line = i.index();
            if bad_line(line) {
                return Err(i.refusal());
            }
            let Some(at) = at else {
                return Err(i.refusal());
            };
            b.reminders.push(Reminder {
                at,
                alarm,
                recurrence,
                text,
                line,
            });
        }
        b.tags = read_strings(&mut i);
        let parent = i.int_value();
        if parent < -1 || parent >= index as i64 {
            return Err(i.refusal()); // parents precede their children
        }
        b.parent = (parent >= 0).then_some(parent as usize);
        if b.kind == BlockKind::Heading && b.parent.is_none() && b.heading_level > 0 {
            note.headings.push(Heading {
                level: b.heading_level,
                text: b.text.as_str().to_owned(),
                line: b.line,
            });
        }
        if let Some(t) = &b.task {
            note.tasks.push(Arc::clone(t));
        }
        note.reminders.extend(b.reminders.iter().cloned());
        if !b.id.is_empty() {
            note.block_ids.entry(b.id.clone()).or_insert(index);
        }
        if let Some(p) = b.parent {
            note.blocks[p].children.push(index);
        }
        note.blocks.push(b);
    }
    let link_count = i.count(8);
    note.links.reserve(link_count);
    for _ in 0..link_count {
        if i.failed {
            break;
        }
        let kind = link_kind_of(i.small(5));
        let target = i.string();
        let display = i.string();
        let heading = i.string();
        let block_id = i.string();
        let line = i.int_value();
        let from = i.int_value();
        let to = i.int_value();
        if line < 0 || bad_line(line as usize) || from < 0 || from > to || to as usize > units.len()
        {
            return Err(i.refusal());
        }
        note.links.push(Link {
            kind,
            target,
            display,
            heading,
            block_id,
            line: line as usize,
            from: units.byte(from as usize).ok_or(Refusal::Unrepresentable)?,
            to: units.byte(to as usize).ok_or(Refusal::Unrepresentable)?,
        });
    }
    if i.failed || !i.at_end() {
        if i.unrepresentable {
            return Err(Refusal::Unrepresentable);
        }
        return Err(i.refusal());
    }
    note.journal_date = brulion_markdown::journal_date_from_path(path, config);
    Ok(note)
}

// ---- Identity, the header -------------------------------------------------------------------------

/// What a cache file must have been written with to be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub format: u32,
    /// `markdown::ParserVersion`.
    pub parser: u32,
    /// `SearchIndex::FormatVersion`.
    pub search: u32,
    /// `qVersion()`: the Unicode tables of folding, case and NFC.
    pub qt: String,
    /// The app's version.
    pub app: String,
    /// [`parse_fingerprint`] of the config.
    pub parse: String,
    pub vault_id: String,
}

impl Identity {
    /// The identity of this build for `config` and the vault `vault_id`: `search` is the
    /// full-text index's format version, `qt` and `app` the versions the host reports.
    pub fn current(
        config: &VaultConfig,
        vault_id: &str,
        search: u32,
        qt: &str,
        app: &str,
    ) -> Identity {
        Identity {
            format: FORMAT_VERSION,
            parser: brulion_markdown::PARSER_VERSION as u32,
            search,
            qt: qt.to_owned(),
            app: app.to_owned(),
            parse: parse_fingerprint(config),
            vault_id: vault_id.to_owned(),
        }
    }
}

fn encode_header(id: &Identity) -> Vec<u8> {
    let mut o = Out::default();
    o.b.extend_from_slice(HEADER_MAGIC);
    o.u32(BYTE_ORDER_MARK);
    o.varint(u64::from(id.format));
    o.varint(u64::from(id.parser));
    o.varint(u64::from(id.search));
    o.text(&id.qt);
    o.text(&id.app);
    o.text(&id.parse);
    o.text(&id.vault_id);
    let sum = fnv1a64(&o.b);
    o.u64(sum);
    o.b
}

/// The `length` bytes at `offset` of `file` (in bounds: [`Reader::open`] checked them) when the
/// fnv1a64 checksum after them matches.
fn checked_section(file: &[u8], offset: usize, length: usize) -> Option<&[u8]> {
    let end = offset.checked_add(length)?;
    let body = file.get(offset..end)?;
    let sum = file.get(end..end.checked_add(8)?)?;
    (u64::from_le_bytes(sum.try_into().ok()?) == fnv1a64(body)).then_some(body)
}

// ---- Reader ---------------------------------------------------------------------------------------

/// A note in a cache file's directory.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Record {
    pub path: String,
    /// Bytes of the file when it was indexed.
    pub file_size: i64,
    /// Milliseconds since the epoch (diagnostics only).
    pub mtime: i64,
    /// [`content_key`] of its text.
    pub content_key: u64,
    /// Of the record's body in the file.
    pub offset: i64,
    /// 0: no record (a value the format cannot hold: parsed on load).
    pub length: i64,
}

/// An opened cache file (immutable: any thread may decode from it).
#[derive(Debug)]
#[expect(
    clippy::disallowed_types,
    reason = "O(1) path lookup table in immutable binary cache reader; only queried via .get(path) and .len(), never iterated"
)]
pub struct Reader {
    file: Vec<u8>,
    records: std::collections::HashMap<String, Record>,
    search_offset: usize,
    search_length: usize,
}

impl Reader {
    /// Validates the magic, the byte order, the `expected` identity, the checksums of header and
    /// directory and every offset; the reason (the C++'s text) when the file is unusable.
    pub fn open(file: Vec<u8>, expected: &Identity) -> Result<Arc<Reader>, String> {
        let size = file.len();
        if size < 12 + FOOTER_SIZE {
            return Err("too short".into());
        }
        let mut header = In::new(&file);
        if header.take(8) != HEADER_MAGIC {
            return Err("not an index cache".into());
        }
        if header.u32() != BYTE_ORDER_MARK {
            return Err("byte order".into());
        }
        let format = header.varint() as u32;
        if header.failed || format != expected.format {
            return Err(format!("format {format} (expected {})", expected.format));
        }
        let parser = header.varint() as u32;
        let search = header.varint() as u32;
        let qt = header.string();
        let app = header.string();
        let parse = header.string();
        let vault_id = header.string();
        let header_end = size - header.remaining();
        let header_sum = header.u64();
        if header.failed || header_sum != fnv1a64(&file[..header_end]) {
            return Err("header checksum".into());
        }
        if parser != expected.parser {
            return Err(format!(
                "parser version {parser} (expected {})",
                expected.parser
            ));
        }
        if search != expected.search {
            return Err(format!(
                "search format {search} (expected {})",
                expected.search
            ));
        }
        if qt != expected.qt || app != expected.app {
            return Err(format!("written by Qt {qt} / Brulion {app}"));
        }
        if parse != expected.parse {
            return Err("another notebook configuration".into());
        }
        if vault_id != expected.vault_id {
            return Err("another notebook".into());
        }
        let records_start = (header_end + 8) as u64;

        let mut footer = In::new(&file[size - FOOTER_SIZE..]);
        let dir_offset = footer.u64();
        let dir_length = footer.u64();
        let search_offset = footer.u64();
        let search_length = footer.u64();
        let note_count = footer.u32();
        footer.u32(); // flags (none yet)
        if footer.take(8) != FOOTER_MAGIC {
            return Err("footer".into());
        }
        let data_end = (size - FOOTER_SIZE) as u64;
        if dir_offset < records_start
            || dir_length > data_end
            || dir_offset > data_end - dir_length
            || data_end - dir_offset - dir_length != 8
        {
            return Err("directory bounds".into());
        }
        let Some(dir_bytes) = checked_section(&file, dir_offset as usize, dir_length as usize)
        else {
            return Err("directory checksum".into());
        };
        let records_end = if search_length > 0 {
            search_offset
        } else {
            dir_offset
        };
        if search_length > 0
            && (search_offset < records_start
                || search_length > dir_offset
                || search_offset > dir_offset - search_length
                || dir_offset - search_offset - search_length != 8)
        {
            return Err("search bounds".into());
        }

        let mut dir = In::new(dir_bytes);
        let count = dir.count(12);
        if dir.failed || count as u64 != u64::from(note_count) {
            return Err("directory".into());
        }
        #[expect(
            clippy::disallowed_types,
            reason = "O(1) path lookup table in immutable binary cache reader; only queried via .get(path) and .len(), never iterated"
        )]
        let mut records: std::collections::HashMap<String, Record> =
            std::collections::HashMap::with_capacity(count);
        let mut spans: Vec<(u64, u64)> = Vec::with_capacity(count);
        for _ in 0..count {
            let path = dir.str();
            let file_size = dir.varint() as i64;
            let mtime = dir.zigzag();
            let content_key = dir.u64();
            let offset = dir.varint();
            let length = dir.varint();
            let path = match path {
                Some(p) if !dir.failed && !p.is_empty() && file_size >= 0 => p,
                _ => return Err("directory entry".into()),
            };
            if length > 0 {
                // The body and its checksum inside the records.
                if offset < records_start
                    || length > records_end
                    || offset > records_end - length
                    || records_end - offset - length < 8
                {
                    return Err("record bounds".into());
                }
                spans.push((offset, offset + length + 8));
            }
            if records.contains_key(&path) {
                return Err("duplicate path".into());
            }
            records.insert(
                path.clone(),
                Record {
                    path,
                    file_size,
                    mtime,
                    content_key,
                    offset: offset as i64,
                    length: length as i64,
                },
            );
        }
        if !dir.at_end() {
            return Err("directory".into());
        }
        spans.sort_unstable();
        if spans.windows(2).any(|w| w[1].0 < w[0].1) {
            return Err("overlapping records".into());
        }
        Ok(Arc::new(Reader {
            file,
            records,
            search_offset: search_offset as usize,
            search_length: search_length as usize,
        }))
    }

    /// The record of `path`.
    pub fn find(&self, path: &str) -> Option<&Record> {
        self.records.get(path)
    }

    pub fn note_count(&self) -> usize {
        self.records.len()
    }

    /// The note of `record` for `content` (the file's text, whose content key and size the caller
    /// checked): exactly what `parse_note(path, content, config)` returns; `None` when the
    /// record's checksum or structure fails (the caller parses). Any thread.
    pub fn decode_note(
        &self,
        record: &Record,
        path: &str,
        content: &Arc<str>,
        config: &VaultConfig,
    ) -> Option<ParsedNote> {
        if record.length <= 0 || record.offset < 0 || record.path != path {
            return None;
        }
        let body = checked_section(&self.file, record.offset as usize, record.length as usize)?;
        decode_note(body, path, content, config)
    }

    pub fn has_search(&self) -> bool {
        self.search_length > 0
    }

    /// The search section's body (its checksum verified), for the full-text index's decoder;
    /// `None` when there is none or its checksum fails.
    pub fn search_body(&self) -> Option<&[u8]> {
        if self.search_length == 0 {
            return None;
        }
        checked_section(&self.file, self.search_offset, self.search_length)
    }
}

// ---- snapshots and the Writer ---------------------------------------------------------------------

/// The size and modification time of a file as the vault knows them (`Vault::stat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileStat {
    pub size: i64,
    /// Milliseconds since the epoch.
    pub mtime_ms: i64,
}

/// A note of a snapshot: the index's record of it (its parse and text, shared) and its file stat.
#[derive(Debug, Clone)]
pub struct SnapshotNote {
    pub path: String,
    /// The note's text as indexed (`None` with `note`: the index had no record — never in
    /// practice).
    pub content: Option<Arc<str>>,
    pub note: Option<Arc<ParsedNote>>,
    /// `None`: not in the vault's listing — no record (the note is parsed on load).
    pub stat: Option<FileStat>,
    /// [`content_key`] of `content` (0 without a record).
    pub content_key: u64,
}

/// The search section's body, written in steps by the full-text index's codec: `state` is the
/// encoder's own place (`None` before the first step), kept by the [`Writer`] between its steps.
pub trait SearchSection: Send + Sync + std::fmt::Debug {
    /// Append to `body` until `out_of_time()` says so; true when the body is whole.
    fn encode_step(
        &self,
        state: &mut Option<Box<dyn std::any::Any + Send>>,
        body: &mut Vec<u8>,
        out_of_time: &mut dyn FnMut() -> bool,
    ) -> bool;
}

/// A search section already encoded (written in one step).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedSearch(pub Vec<u8>);

impl SearchSection for EncodedSearch {
    fn encode_step(
        &self,
        _state: &mut Option<Box<dyn std::any::Any + Send>>,
        body: &mut Vec<u8>,
        _out_of_time: &mut dyn FnMut() -> bool,
    ) -> bool {
        body.extend_from_slice(&self.0);
        true
    }
}

/// What a cache file holds (`Snapshot::Data`): owned and immutable, so a [`Writer`] encodes it on
/// any thread whatever the index does meanwhile. Notes in path order (`VaultIndex::paths()`).
#[derive(Debug, Clone)]
pub struct SnapshotData {
    pub identity: Identity,
    pub notes: Vec<SnapshotNote>,
    /// The full-text index (`None`: built elsewhere — no search section).
    pub search: Option<Arc<dyn SearchSection>>,
    /// No document was pending when it was taken.
    pub search_complete: bool,
}

impl SnapshotData {
    pub fn note_count(&self) -> usize {
        self.notes.len()
    }
    pub fn has_search(&self) -> bool {
        self.search.is_some()
    }
    pub fn search_complete(&self) -> bool {
        self.search.is_some() && self.search_complete
    }
}

/// [`Writer::step`]'s answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriterState {
    /// Call `step` again.
    More,
    /// `out` holds the whole file.
    Done,
}

/// Encodes a snapshot (a whole file) in slices — on a worker thread at once, or between frames
/// on the owner's thread; writes nothing itself.
pub struct Writer {
    snapshot: Arc<SnapshotData>,
    started: bool,
    next: usize,
    directory: Out,
    written: usize,
    search_offset: u64,
    search_length: u64,
    search_done: bool,
    search_body: Vec<u8>,
    search_state: Option<Box<dyn std::any::Any + Send>>,
    done: bool,
}

impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer")
            .field("next", &self.next)
            .field("written", &self.written)
            .field("done", &self.done)
            .finish()
    }
}

impl Writer {
    pub fn new(snapshot: Arc<SnapshotData>) -> Self {
        Writer {
            snapshot,
            started: false,
            next: 0,
            directory: Out::default(),
            written: 0,
            search_offset: 0,
            search_length: 0,
            search_done: false,
            search_body: Vec::new(),
            search_state: None,
            done: false,
        }
    }

    /// Notes written so far.
    pub fn notes_written(&self) -> usize {
        self.written
    }

    pub fn has_search(&self) -> bool {
        self.snapshot.search.is_some()
    }

    /// Appends work to `out` (the same buffer on every call) until `out_of_time()` says so (at
    /// least one note); once Done, Done again without touching `out`.
    pub fn step(
        &mut self,
        out_of_time: &mut dyn FnMut() -> bool,
        out: &mut Vec<u8>,
    ) -> WriterState {
        if self.done {
            return WriterState::Done;
        }
        let s = Arc::clone(&self.snapshot);
        if !self.started {
            self.started = true;
            out.clear();
            out.extend_from_slice(&encode_header(&s.identity));
            self.directory.varint(s.notes.len() as u64);
        }
        while self.next < s.notes.len() {
            let n = &s.notes[self.next];
            self.next += 1;
            // Without the file's size the record could never be used: the note is parsed on load.
            let body = match (&n.note, &n.content, &n.stat) {
                (Some(note), Some(content), Some(_)) => encode_note(note, content),
                _ => None,
            };
            let dir = &mut self.directory;
            dir.text(&n.path);
            dir.varint(n.stat.map_or(0, |st| st.size.max(0)) as u64);
            dir.zigzag(n.stat.map_or(0, |st| st.mtime_ms));
            dir.u64(if n.note.is_some() { n.content_key } else { 0 });
            match body {
                Some(body) => {
                    dir.varint(out.len() as u64);
                    dir.varint(body.len() as u64);
                    out.extend_from_slice(&body);
                    out.extend_from_slice(&fnv1a64(&body).to_le_bytes());
                    self.written += 1;
                }
                None => {
                    dir.varint(0); // parsed on load
                    dir.varint(0);
                }
            }
            if out_of_time() {
                return WriterState::More;
            }
        }
        if let Some(search) = &s.search
            && !self.search_done
        {
            if !search.encode_step(&mut self.search_state, &mut self.search_body, out_of_time) {
                return WriterState::More;
            }
            self.search_state = None;
            self.search_done = true;
            self.search_offset = out.len() as u64;
            self.search_length = self.search_body.len() as u64;
            out.extend_from_slice(&self.search_body);
            out.extend_from_slice(&fnv1a64(&self.search_body).to_le_bytes());
            self.search_body = Vec::new();
            if out_of_time() {
                return WriterState::More;
            }
        }
        let with_search = s.search.is_some();
        let dir_offset = out.len() as u64;
        let dir = std::mem::take(&mut self.directory.b);
        out.extend_from_slice(&dir);
        out.extend_from_slice(&fnv1a64(&dir).to_le_bytes());
        out.extend_from_slice(&dir_offset.to_le_bytes());
        out.extend_from_slice(&(dir.len() as u64).to_le_bytes());
        out.extend_from_slice(&(if with_search { self.search_offset } else { 0 }).to_le_bytes());
        out.extend_from_slice(&(if with_search { self.search_length } else { 0 }).to_le_bytes());
        out.extend_from_slice(&(s.notes.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(FOOTER_MAGIC);
        self.done = true;
        WriterState::Done
    }
}

/// The whole file of a snapshot at once (any thread).
pub fn encode(snapshot: Arc<SnapshotData>) -> Vec<u8> {
    let mut writer = Writer::new(snapshot);
    let mut out = Vec::new();
    while writer.step(&mut || false, &mut out) == WriterState::More {}
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn julian_days_are_qdates() {
        // (date, QDate::toJulianDay)
        let rows: [((i16, i8, i8), i64); 7] = [
            ((1970, 1, 1), 2_440_588),
            ((2000, 1, 1), 2_451_545),
            ((2026, 10, 29), 2_461_343),
            ((1582, 10, 15), 2_299_161),
            ((1, 1, 1), 1_721_426),
            ((-4713, 11, 24), 0), // QDate(-4714, 11, 24): its year −4714 is jiff's −4713
            ((9999, 12, 31), 5_373_484),
        ];
        for ((y, m, d), jd) in rows {
            let date = Date::new(y, m, d).expect("date");
            assert_eq!(julian_day(date), jd, "{date}");
            assert_eq!(from_julian_day(jd), Some(date), "{jd}");
        }
        assert_eq!(from_julian_day(QDATE_JD.end() + 1), None);
        assert_eq!(from_julian_day(i64::MIN), None);
        assert_eq!(from_julian_day(i64::MAX), None);
    }

    #[test]
    fn strings_null_and_utf16() {
        let mut o = Out::default();
        o.str(None);
        o.text("");
        o.text("żółw");
        // The UTF-16 form, with a lone surrogate (U+FFFD here).
        let units: [u16; 3] = [0x61, 0xd800, 0x62];
        o.varint((((units.len() as u64 * 2) << 1) | 1) + 1);
        for u in units {
            o.b.extend_from_slice(&u.to_le_bytes());
        }
        let mut i = In::new(&o.b);
        assert_eq!(i.str(), None);
        assert_eq!(i.str().as_deref(), Some(""));
        assert_eq!(i.str().as_deref(), Some("żółw"));
        assert_eq!(i.str().as_deref(), Some("a\u{fffd}b"));
        assert!(i.at_end() && !i.failed);
        // An odd UTF-16 byte count, a length past the end.
        assert_eq!(In::new(&[4, 0]).str(), None);
        let mut past = In::new(&[21, b'a']);
        assert_eq!(past.str(), None);
        assert!(past.failed);
    }

    #[test]
    fn varints_and_counts() {
        let values = [0u64, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX];
        let signed = [0i64, -1, 1, i64::MIN, i64::MAX];
        let mut o = Out::default();
        for v in values {
            o.varint(v);
        }
        for v in signed {
            o.zigzag(v);
        }
        let mut i = In::new(&o.b);
        for v in values {
            assert_eq!(i.varint(), v);
        }
        for v in signed {
            assert_eq!(i.zigzag(), v);
        }
        assert!(i.at_end());
        // Eleven bytes: too long.
        let mut long = In::new(&[0xff; 11]);
        long.varint();
        assert!(long.failed);
        // A count larger than the rest can hold.
        let mut count = In::new(&[5, 1, 2]);
        assert_eq!(count.count(1), 0);
        assert!(count.failed);
    }
}
