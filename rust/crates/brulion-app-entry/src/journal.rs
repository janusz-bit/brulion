//! Journal look labels, text-column metrics, and localized date heading formatting
//! (`src/app/entry/appentry.cpp`: `journalLook`, `journalMetrics`, `hookJournal`).

use brulion_dates::{long_date, parse_iso_date, ui_locale_or};
use brulion_tr::tr;

/// Localized journal UI labels and touch flag (`JournalView::Look`, context `ContentJournalDay`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalLook {
    pub touch: bool,
    pub today_word: String,
    pub yesterday_word: String,
    pub open_as_page: String,
    pub prompt_today_tap: String,
    pub prompt_today_click: String,
    pub prompt_day_tap: String,
    pub prompt_day_click: String,
    pub read_only_today: String,
    pub read_only_day: String,
}

impl JournalLook {
    /// Active prompt for today's empty journal day (tap on touch devices, click on desktop).
    pub fn prompt_today(&self) -> &str {
        if self.touch {
            &self.prompt_today_tap
        } else {
            &self.prompt_today_click
        }
    }

    /// Active prompt for another empty journal day (tap on touch devices, click on desktop).
    pub fn prompt_day(&self) -> &str {
        if self.touch {
            &self.prompt_day_tap
        } else {
            &self.prompt_day_click
        }
    }
}

/// Builds the localized [`JournalLook`] using the exact `ContentJournalDay` translation context
/// and source strings from `appentry.cpp:journalLook`.
pub fn journal_look(touch: bool) -> JournalLook {
    JournalLook {
        touch,
        today_word: tr!("ContentJournalDay", "Today"),
        yesterday_word: tr!("ContentJournalDay", "Yesterday"),
        open_as_page: tr!("ContentJournalDay", "Open as page"),
        prompt_today_tap: tr!(
            "ContentJournalDay",
            "What's on today? Tap to start writing."
        ),
        prompt_today_click: tr!(
            "ContentJournalDay",
            "What's on today? Click to start writing."
        ),
        prompt_day_tap: tr!(
            "ContentJournalDay",
            "Nothing written on this day. Tap to start writing."
        ),
        prompt_day_click: tr!(
            "ContentJournalDay",
            "Nothing written on this day. Click to start writing."
        ),
        read_only_today: tr!("ContentJournalDay", "Nothing written today yet."),
        read_only_day: tr!("ContentJournalDay", "Nothing written on this day."),
    }
}

/// Page layout metrics configured for the journal view (`appentry.cpp:journalMetrics` and
/// `editor/atrament/pageview.h:PageMetrics`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JournalPageMetrics {
    pub content_x: f32,
    pub content_width: f32,
    pub gutter: f32,
    pub measure: f32,
    pub padding: f32,
    pub compact_padding: f32,
    pub compact_below: f32,
    pub touch: bool,
}

/// Computed text column left edge and width (`pageview.h:TextColumn`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextColumn {
    pub x: f32,
    pub width: f32,
}

/// Default journal metrics (`Theme.measure = 680`, `Theme.space8 = 32`, `Theme.space3 = 12`,
/// `Theme.compactBreakpoint = 600`, `gutter = 16`).
pub fn journal_metrics(touch: bool) -> JournalPageMetrics {
    JournalPageMetrics {
        content_x: 0.0,
        content_width: 0.0,
        gutter: 16.0,
        measure: 680.0,
        padding: 32.0,
        compact_padding: 12.0,
        compact_below: 600.0,
        touch,
    }
}

/// Computes the journal text column for a viewport `view_width` pixels wide
/// (`pageview.cpp:textColumn`): centred at `measure`, with `padding` (or `compact_padding` below
/// `compact_below` px) from the edges, and never narrower than 120 px.
pub fn text_column(view_width: f32, m: JournalPageMetrics) -> TextColumn {
    if m.measure <= 0.0 {
        return TextColumn {
            x: m.content_x,
            width: m.content_width,
        };
    }
    let pad = if view_width < m.compact_below {
        m.compact_padding
    } else {
        m.padding
    };
    let x = pad.max((view_width - m.measure) / 2.0);
    let width = 120.0_f32.max(m.measure.min(view_width - 2.0 * pad));
    TextColumn { x, width }
}

/// Formats an ISO journal date (`"yyyy-MM-dd"`) as a long localized heading in `locale`
/// (`appentry.cpp:hookJournal` `formatDate`). Returns `None` if `iso_date` is invalid.
pub fn format_journal_date(iso_date: &str, locale: &str) -> Option<String> {
    let date = parse_iso_date(iso_date)?;
    Some(long_date(date, ui_locale_or(locale)))
}
