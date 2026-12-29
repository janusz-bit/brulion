//! Daily notes and quick capture: journal read/path/append, capture; weekly and monthly notes:
//! week read/path/append, month read/path/append (`commands_journal.cpp`).

use brulion_dates::{clock_time, format_human, iso_date};
use brulion_markdown::parse_note;
use brulion_notebook::periodicnotes::{PeriodicNoteFile, periodic_note};
use brulion_notebook::{
    CaptureKind, Current, DayNote, append_block, block_from_text, block_json, build_capture_line,
    capture_kind_name, day_note, dialect_config,
};
use brulion_periodic::{Period, iso_week, parse_period_phrase, period_end, period_name};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::commands::common::{appended_line, creating_journal};
use crate::context::Call;
use crate::notes::{is_file_on_disk, line_ref};
use crate::types::{CommandResult, EXIT_PARSE, EXIT_USAGE};

/// The daily note of a date phrase: `{date, path, exists, encrypted?}`.
struct Day {
    date: Date,
    path: String,
    exists: bool,
    /// `path` is the day's encrypted page.
    encrypted: bool,
}

fn day(call: &mut Call<'_>, phrase: &str) -> Option<Day> {
    let date = call.date(phrase)?;
    let nb = call.nb()?;
    let vault = nb.vault();
    let note = day_note(vault, date);
    let encrypted = matches!(note, DayNote::Encrypted(_));
    let path = note.to_open().to_owned();
    let exists = is_file_on_disk(vault, &path);
    Some(Day {
        date,
        path,
        exists,
        encrypted,
    })
}

fn day_json(d: &Day) -> Object {
    let mut o = Object::new();
    o.insert("date", iso_date(d.date));
    o.insert("path", d.path.as_str());
    o.insert("exists", d.exists);
    if d.encrypted {
        o.insert("encrypted", true);
    }
    o
}

/// `o` plus the `{hash, content}` of the note at `path` ("" for one not created yet): its text,
/// or nothing with an `io_error` recorded for a note that is there and cannot be read.
fn insert_content(call: &mut Call<'_>, o: &mut Object, path: &str, exists: bool) -> Option<String> {
    let current = if exists {
        call.read_note(path)?
    } else {
        Current::default()
    };
    o.insert("hash", current.hash.as_str());
    o.insert("content", current.text.as_str());
    Some(current.text)
}

/// Append `block` to the note at `path` (a missing daily, weekly or monthly note is created from
/// its template): the write JSON plus `{line, ref}`; a dry run shows the template too. A note that
/// is there and cannot be read is an `io_error` (`Call::edit`), never an empty one written over.
fn append_to(call: &mut Call<'_>, path: &str, block: &str) -> Option<Object> {
    let options = creating_journal(call, path);
    let mut line: i64 = -1;
    let written = call.edit(path, options, &mut |current, _exists, _diag| {
        let next = append_block(current, block);
        line = appended_line(&next, block);
        Some(next)
    })?;
    let mut o = call.write_json(&written);
    o.insert("line", line);
    o.insert("ref", line_ref(path, &written.after, line));
    Some(o)
}

/// `append_to` the daily note of `date`, plus `{date}`.
fn append_to_journal(call: &mut Call<'_>, date: Date, block: &str) -> Option<Object> {
    let path = day_note(call.nb()?.vault(), date).to_open().to_owned();
    let mut o = append_to(call, &path, block)?;
    o.insert("date", iso_date(date));
    Some(o)
}

/// `journal read`.
pub(super) fn journal_read(call: &mut Call<'_>) -> CommandResult {
    let phrase = call.str("date");
    let Some(d) = day(call, &phrase) else {
        return call.failed();
    };
    let mut o = day_json(&d);
    let Some(text) = insert_content(call, &mut o, &d.path, d.exists) else {
        return call.failed();
    };
    if d.exists && call.flag("blocks") {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let dialect = dialect_config(nb.vault().config());
        let note = parse_note(&d.path, &text, &dialect, &TimeZone::system());
        let mut blocks = Vec::new();
        for b in &note.blocks {
            let mut bo = block_json(b);
            bo.insert(
                "ref",
                line_ref(&d.path, &text, i64::try_from(b.line).unwrap_or(-1)),
            );
            blocks.push(Value::Object(bo));
        }
        o.insert("blocks", blocks);
    }
    call.ok(o, &text)
}

/// `journal path`.
pub(super) fn journal_path(call: &mut Call<'_>) -> CommandResult {
    let phrase = call.str("date");
    match day(call, &phrase) {
        Some(d) => call.ok(day_json(&d), &d.path),
        None => call.failed(),
    }
}

fn text_required_to_append() -> (&'static str, String) {
    (
        "text_required",
        tr!(
            "brulion::cli",
            "Nothing to append: give the text (or --stdin)"
        ),
    )
}

/// `journal append`.
pub(super) fn journal_append(call: &mut Call<'_>) -> CommandResult {
    let text = call.text("text");
    let block = block_from_text(&text);
    if block.is_empty() {
        let (code, message) = text_required_to_append();
        return call.fail(EXIT_USAGE, code, &message, Object::new());
    }
    let phrase = call.str("date");
    let Some(date) = call.date(&phrase) else {
        return call.failed();
    };
    match append_to_journal(call, date, &block) {
        Some(o) => call.ok(o, ""),
        None => call.failed(),
    }
}

/// `capture`.
pub(super) fn capture(call: &mut Call<'_>) -> CommandResult {
    if call.nb().is_none() {
        return call.failed();
    }
    let input = call.text("text");
    let now = call.ctx.now();
    let locale = call.ctx.locale();
    let line = build_capture_line(&input, Some(&now), call.ctx.week_start(), locale);
    if line.kind == CaptureKind::Empty {
        return call.fail(
            EXIT_USAGE,
            "text_required",
            &tr!(
                "brulion::cli",
                "Nothing to capture: give the text (or --stdin)"
            ),
            Object::new(),
        );
    }
    let Some(mut o) = append_to_journal(call, now.date(), &line.block) else {
        return call.failed();
    };
    let written = line.block.split('\n').next().unwrap_or("").to_owned();
    o.insert("kind", capture_kind_name(line.kind));
    o.insert("text", line.text.as_str());
    o.insert("written", written.as_str());
    if let Some(when) = &line.when {
        let mut w = Object::new();
        w.insert("date", iso_date(when.date));
        w.insert("time", when.time.map(clock_time).unwrap_or_default());
        w.insert("human", format_human(when, locale, Some(now.date())));
        o.insert("when", w);
    }
    let path = o.value("path").to_qstring();
    call.ok(o, &format!("{written}  →  {path}"))
}

// ---- Weekly and monthly notes ------------------------------------------------------------------

/// The note of a period phrase ("ten tydzień", "2026-W45", "listopad", "next month"; "" = the
/// current one): `{period, start, end, path, exists, encrypted?}`.
struct PeriodNote {
    period: Period,
    start: Date,
    path: String,
    exists: bool,
    /// `path` is the period's encrypted page.
    encrypted: bool,
}

fn period_note(call: &mut Call<'_>, period: Period, phrase: &str) -> Option<PeriodNote> {
    let now = call.ctx.now();
    let week_start = call.ctx.week_start();
    let locale = call.ctx.locale();
    let nb = call.nb()?;
    let vault = nb.vault();
    let settings = vault.config().periodic();
    let start = parse_period_phrase(period, phrase, &now, week_start, locale, Some(&settings));
    let Some(start) = start else {
        let week = period == Period::Week;
        let given = phrase
            .trim_matches(brulion_util::unicode::is_space)
            .to_owned();
        let examples: Vec<Value> = if week {
            [
                "ten tydzień",
                "next week",
                "2026-W45",
                "tydzień 45",
                "2026-11-03",
            ]
        } else {
            [
                "ten miesiąc",
                "last month",
                "2026-11",
                "listopad 2026",
                "2026-11-03",
            ]
        }
        .iter()
        .map(|e| Value::from(*e))
        .collect();
        let mut details = Object::new();
        details.insert("phrase", given.as_str());
        details.insert("examples", examples);
        let (code, message) = if week {
            (
                "week_not_understood",
                tr!("brulion::cli", "Not a week: %1", given),
            )
        } else {
            (
                "month_not_understood",
                tr!("brulion::cli", "Not a month: %1", given),
            )
        };
        call.set_error(EXIT_PARSE, code, &message, details);
        return None;
    };
    let note = periodic_note(vault, period, start);
    let encrypted = matches!(note, PeriodicNoteFile::Encrypted(_));
    let path = note.to_open().to_owned();
    let exists = is_file_on_disk(vault, &path);
    Some(PeriodNote {
        period,
        start,
        path,
        exists,
        encrypted,
    })
}

fn period_json(n: &PeriodNote) -> Object {
    let mut o = Object::new();
    o.insert("period", period_name(n.period));
    o.insert("start", iso_date(n.start));
    o.insert(
        "end",
        period_end(n.period, n.start)
            .map(iso_date)
            .unwrap_or_default(),
    );
    o.insert("path", n.path.as_str());
    o.insert("exists", n.exists);
    if n.encrypted {
        o.insert("encrypted", true);
    }
    if n.period == Period::Week {
        let w = iso_week(n.start);
        o.insert("week", w.week);
        o.insert("weekYear", w.year);
    }
    o
}

fn period_read(call: &mut Call<'_>, period: Period) -> CommandResult {
    let phrase = call.str("when");
    let Some(n) = period_note(call, period, &phrase) else {
        return call.failed();
    };
    let mut o = period_json(&n);
    let Some(text) = insert_content(call, &mut o, &n.path, n.exists) else {
        return call.failed();
    };
    call.ok(o, &text)
}

fn period_path(call: &mut Call<'_>, period: Period) -> CommandResult {
    let phrase = call.str("when");
    match period_note(call, period, &phrase) {
        Some(n) => call.ok(period_json(&n), &n.path),
        None => call.failed(),
    }
}

fn period_append(call: &mut Call<'_>, period: Period) -> CommandResult {
    let text = call.text("text");
    let block = block_from_text(&text);
    if block.is_empty() {
        let (code, message) = text_required_to_append();
        return call.fail(EXIT_USAGE, code, &message, Object::new());
    }
    let phrase = call.str("when");
    let Some(n) = period_note(call, period, &phrase) else {
        return call.failed();
    };
    let Some(mut o) = append_to(call, &n.path, &block) else {
        return call.failed();
    };
    let info = period_json(&n);
    for key in ["period", "start", "end", "week", "weekYear"] {
        if let Some(value) = info.get(key) {
            o.insert(key, value.clone());
        }
    }
    call.ok(o, "")
}

/// `week read`.
pub(super) fn week_read(call: &mut Call<'_>) -> CommandResult {
    period_read(call, Period::Week)
}

/// `week path`.
pub(super) fn week_path(call: &mut Call<'_>) -> CommandResult {
    period_path(call, Period::Week)
}

/// `week append`.
pub(super) fn week_append(call: &mut Call<'_>) -> CommandResult {
    period_append(call, Period::Week)
}

/// `month read`.
pub(super) fn month_read(call: &mut Call<'_>) -> CommandResult {
    period_read(call, Period::Month)
}

/// `month path`.
pub(super) fn month_path(call: &mut Call<'_>) -> CommandResult {
    period_path(call, Period::Month)
}

/// `month append`.
pub(super) fn month_append(call: &mut Call<'_>) -> CommandResult {
    period_append(call, Period::Month)
}
