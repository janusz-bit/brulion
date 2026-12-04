//! The margin's ticks of a block (`src/app/editor/blockmargin.h`; DESIGN.md "The margin",
//! docs/UI.md "The margin"): what a block's state asks of you, as the live rule beside the text
//! shows it — the role `marginTicks` of BlockListModel. A pure function of the block's text,
//! today and the page's language: it reads the block with core's own token parser
//! (`find_tokens` over the text with its inline code masked, as the InlineRenderer's chips do), so
//! a tick and its chip always agree.
//!
//! * `overdue`: an open task (todo, doing) whose due date (📅, a Logseq `DEADLINE:`) is before
//!   today — the label "−1 d", a click opens the due date's menu (its `date:` link);
//! * `reminder`: a reminder or an alarm (⏰, ⏰!, `(@…)`) on a block that is no done or cancelled
//!   task — also one whose time has passed; a recurring one (🔁 in the block) shows its next
//!   occurrence from today on. The label "17:30" today, "jutro 17:30", "pn 16:00" within the week,
//!   else the chip's date; a click opens the reminder's dialog (its `reminder:` link);
//! * `agent`, `conflict`: kinds of the API without a source yet.
//!
//! # Where it matches Qt on purpose
//!
//! * A tick's `link` names its token's range in UTF-16 units of the rendered text, as the
//!   InlineRenderer's hrefs do (the C++'s link and its chip's are the same string).
//! * The texts are the C++'s English sources through a [`Translate`] function, `%n` and `%1`
//!   filled in after it as `QCoreApplication::translate` and `QString::arg` do.
//!
//! # Differences
//!
//! * `today` is an `Option` (the C++'s invalid `QDate`); a `DateSpec` is always valid.
//! * `marginTicksVariant` is not needed (a [`MarginTick`] is the value); [`margin_tick_names`]
//!   takes the ticks themselves.
//! * The translator is a parameter (the C++ reads the application's).

use brulion_dates::{
    Date, DateSpec, NameForm, RecurrenceRule, UiLocale, add_years, clock_time, day_of_week,
    days_to, format_human, occurrences_between, weekday_name,
};
use brulion_markdown::{
    BlockEntry, BlockKind, TaskStatus, TokenKind, find_tokens, is_open_status, mask_inline_code,
    recurrence_prefix,
};
use brulion_util::strings::utf16_len;

use crate::blocktext::{BlockShape, BlockView};

/// What a tick says; most urgent first (the order of a block's ticks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MarginTickKind {
    /// An open task past its due date.
    Overdue,
    /// A sync conflict in the block (no source yet).
    Conflict,
    /// An agent changed the block since you last saw it (no source yet).
    Agent,
    #[default]
    /// A reminder or an alarm not done.
    Reminder,
}

/// One tick of the margin (the C++'s `MarginTick`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MarginTick {
    /// What the tick says.
    pub kind: MarginTickKind,
    /// The desktop's meta label beside the tick ("17:30", "−1 d").
    pub label: String,
    /// What the tick says to a screen reader and a long press.
    pub description: String,
    /// What a click opens: a link of the block's rendered text ("date:FROM-TO" the overdue task's
    /// due date, "reminder:FROM-TO"; UTF-16 ranges as the html role's links name them); "" none.
    pub link: String,
    /// A reminder tick of an alarm (⏰!).
    pub alarm: bool,
}

/// A translator: the English source text (context `brulion::editor::BlockMargin`) and, for a
/// plural, its number → the text in the UI's language, its `%n` and `%1` still in it.
pub type Translate<'a> = &'a dyn Fn(&'static str, Option<i64>) -> String;

/// No translation: the English source (what the C++ shows without a translator).
pub fn english(source: &'static str, _n: Option<i64>) -> String {
    source.to_owned()
}

/// `QCoreApplication::translate(…, n)`: the translation with every `%n` replaced by `n`.
fn tr(translate: Translate<'_>, source: &'static str, n: Option<i64>) -> String {
    let text = translate(source, n);
    match n {
        Some(n) => text.replace("%n", &n.to_string()),
        None => text,
    }
}

/// "overdue", "conflict", "agent", "reminder".
pub fn margin_tick_kind_name(kind: MarginTickKind) -> &'static str {
    match kind {
        MarginTickKind::Overdue => "overdue",
        MarginTickKind::Conflict => "conflict",
        MarginTickKind::Agent => "agent",
        MarginTickKind::Reminder => "reminder",
    }
}

/// The views whose text the renderer shows (their chips): the margin reads the same blocks.
fn textual(view: BlockView) -> bool {
    matches!(
        view,
        BlockView::Text | BlockView::Heading | BlockView::Quote | BlockView::Callout
    )
}

/// When a reminder rings next: its own date, or for a recurring block (🔁) the first occurrence
/// from today on.
fn next_of(at: DateSpec, rule: Option<&RecurrenceRule>, today: Option<Date>) -> DateSpec {
    let (Some(rule), Some(today)) = (rule, today) else {
        return at;
    };
    if at.date >= today {
        return at;
    }
    let Some(until) = add_years(today, 10) else {
        return at;
    };
    occurrences_between(rule, &at, today, until, 1)
        .first()
        .copied()
        .unwrap_or(at)
}

/// A reminder's label in the margin for `at`, relative to `today` ("17:30", "jutro 17:30",
/// "pn 16:00", "pt 23 paź 09:00").
pub fn margin_reminder_label(at: &DateSpec, today: Option<Date>, locale: UiLocale) -> String {
    let time = at.time.map(clock_time).unwrap_or_default();
    let days = today.map_or(-1, |t| days_to(t, at.date));
    if days == 0 && at.time.is_some() {
        return time; // today: the time is enough
    }
    if (2..=6).contains(&days) {
        // Within the week: its weekday ("pn 16:00").
        let weekday = weekday_name(i64::from(day_of_week(at.date)), locale, NameForm::Short);
        return if at.time.is_some() {
            format!("{weekday} {time}")
        } else {
            weekday.to_owned()
        };
    }
    format_human(at, locale, today) // "jutro 17:30", "wczoraj", "pt 23 paź 09:00"
}

/// The ticks of block `entry` (shown as `shape`), most urgent first; none for blocks whose text
/// is not rendered as text (code, tables, queries, the properties, …). `today` `None`: no overdue
/// tick and absolute dates.
pub fn margin_ticks_of(
    entry: &BlockEntry,
    shape: &BlockShape,
    today: Option<Date>,
    locale: UiLocale,
    translate: Translate<'_>,
) -> Vec<MarginTick> {
    if !textual(shape.view) {
        return Vec::new();
    }
    // The text the renderer gets: a list item's "# heading" from its edit offset, every other
    // block's whole body. The links name ranges of it.
    let offset = if shape.view == BlockView::Heading && entry.kind != BlockKind::Heading {
        shape.edit_offset
    } else {
        0
    };
    let text = entry.body.get(offset.min(entry.body.len())..).unwrap_or("");
    let masked = mask_inline_code(text);
    let tokens = find_tokens(&masked);
    if tokens.is_empty() {
        return Vec::new();
    }
    let range = |scheme: &str, from: usize, to: usize| {
        format!(
            "{scheme}{}-{}",
            utf16_len(&text[..from]),
            utf16_len(&text[..to])
        )
    };
    let open = shape.task.is_some_and(is_open_status);
    let closed = matches!(shape.task, Some(TaskStatus::Done | TaskStatus::Cancelled));
    let rule = tokens
        .iter()
        .filter(|t| t.kind == TokenKind::Recurrence)
        .find_map(|t| recurrence_prefix(&masked, t).map(|(rule, _)| rule));

    let mut out = Vec::new();
    // Overdue: the first due date before today of an open task (the renderer's crimson chip).
    if open && let Some(today) = today {
        let overdue = tokens.iter().find(|t| {
            let due = t.kind == TokenKind::Due
                || (t.kind == TokenKind::Planning && t.field == TokenKind::Due);
            due && t.date.is_some_and(|d| d < today)
        });
        if let Some(t) = overdue
            && let Some(spec) = t.spec()
        {
            let days = days_to(spec.date, today);
            out.push(MarginTick {
                kind: MarginTickKind::Overdue,
                label: brulion_qt::arg(&tr(translate, "−%1 d", None), &[days.to_string().as_str()]),
                description: brulion_qt::arg(
                    &tr(translate, "Overdue by %n day(s), due %1", Some(days)),
                    &[format_human(&spec, locale, Some(today)).as_str()],
                ),
                link: range("date:", t.from, t.to),
                alarm: false,
            });
        }
    }
    // A reminder: the next one to ring (the earliest from today on), else the latest one past.
    if !closed {
        let when = |s: &DateSpec| (s.date, s.time.unwrap_or(jiff::civil::Time::midnight()));
        let upcoming = |s: &DateSpec| today.is_none_or(|t| s.date >= t);
        let mut chosen: Option<(DateSpec, usize)> = None;
        for (i, t) in tokens.iter().enumerate() {
            if t.kind != TokenKind::Reminder && t.kind != TokenKind::ReminderCompat {
                continue;
            }
            let Some(spec) = t.spec() else { continue };
            let at = next_of(spec, rule.as_ref(), today);
            let better = match &chosen {
                None => true,
                Some((best, _)) => {
                    if upcoming(&at) != upcoming(best) {
                        upcoming(&at)
                    } else if upcoming(&at) {
                        when(&at) < when(best)
                    } else {
                        when(best) < when(&at)
                    }
                }
            };
            if better {
                chosen = Some((at, i));
            }
        }
        if let Some((at, i)) = chosen {
            let t = &tokens[i];
            let human = format_human(&at, locale, today);
            let source = if t.alarm { "Alarm %1" } else { "Reminder %1" };
            out.push(MarginTick {
                kind: MarginTickKind::Reminder,
                label: margin_reminder_label(&at, today, locale),
                description: brulion_qt::arg(&tr(translate, source, None), &[&human]),
                link: range("reminder:", t.from, t.to),
                alarm: t.alarm,
            });
        }
    }
    out
}

/// What the ticks say together (a long press names them, the accessible name of the drawn tick):
/// their descriptions joined with "; ", the most urgent first.
pub fn margin_tick_names(ticks: &[MarginTick]) -> String {
    ticks
        .iter()
        .map(|t| t.description.as_str())
        .filter(|d| !d.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}
