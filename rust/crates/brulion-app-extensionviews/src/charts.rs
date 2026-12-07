//! Tables, charts, heat maps, and month calendars (`extensioncharts.cpp`).

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_calc::CalcLocale;
use brulion_chart::{
    Data as ChartData, LayoutOptions, Series as ChartSeries, Spec as ChartSpec, Type as ChartType,
    describe_chart, layout_chart, type_name,
};
use brulion_dates::{day_of_week, parse_iso_date};
use brulion_diagram::{Metrics, Scene, approximate_metrics};
use brulion_extensions::viewtree::{
    Chart as ViewChart, ChartKind, Day, DayState, HeatmapRow, Month,
};
use brulion_tr::tr;

use crate::color::Color;
use crate::look::ExtensionPageLook;

/// Horizontal gap between table/heatmap columns (`kColumnGap`).
pub const COLUMN_GAP: f32 = 8.0;
/// Default max length passed to `brulion_chart::describe_chart` (C++ `chart/chart.h`).
pub const CHART_DESCRIPTION_MAX_LEN: usize = 2000;

// ---- Tables -------------------------------------------------------------------------------------

/// Column pixel widths for a table line (`ExtensionPageView::tableLine`): column 1 gets 37% of
/// remaining width after `3 * COLUMN_GAP`, all other columns get 21%.
pub fn table_column_widths(line_width: f32, cell_count: usize) -> Vec<f32> {
    let room = (line_width - 3.0 * COLUMN_GAP).max(0.0);
    (0..cell_count)
        .map(|i| {
            let share = if i == 1 { 0.37 } else { 0.21 };
            (room * share).floor()
        })
        .collect()
}

/// Whether table column `index` is right-aligned (columns 2 and onwards).
pub const fn table_column_right_aligned(index: usize) -> bool {
    index >= 2
}

// ---- Charts -------------------------------------------------------------------------------------

/// Converts an extension view `Chart` node into `brulion_chart::{Spec, Data}`
/// (`ExtensionPageView::chartOf`).
pub fn chart_from_view(c: &ViewChart) -> (ChartSpec, ChartData) {
    let spec = ChartSpec {
        chart_type: if c.kind == ChartKind::Bar {
            ChartType::Bar
        } else {
            ChartType::Line
        },
        title: c.title.clone(),
        ..ChartSpec::default()
    };
    let data = ChartData {
        labels: c.labels.clone(),
        series: c
            .series
            .iter()
            .map(|s| ChartSeries {
                name: s.name.clone(),
                values: s.values.iter().map(|v| v.unwrap_or(f64::NAN)).collect(),
            })
            .collect(),
        labels_name: String::new(),
    };
    (spec, data)
}

/// Infers `CalcLocale` from the view model's number formatting (`extensioncharts.cpp:142-143`).
pub fn chart_locale(format_number: &dyn Fn(f64) -> String) -> CalcLocale {
    if format_number(0.5).contains(',') {
        CalcLocale::Polish
    } else {
        CalcLocale::English
    }
}

fn translate_chart(source: &'static str) -> String {
    brulion_tr::translate("ChartMessages", source, "")
}

/// Screen-reader name of a chart (`chart::typeName`).
pub fn chart_aria_label(spec: &ChartSpec) -> String {
    type_name(spec.chart_type, &translate_chart)
}

/// Screen-reader description of a chart (`chart::describeChart`).
pub fn chart_aria_description(spec: &ChartSpec, data: &ChartData, locale: CalcLocale) -> String {
    describe_chart(
        spec,
        data,
        locale,
        CHART_DESCRIPTION_MAX_LEN,
        &translate_chart,
    )
}

fn f64_eq_with_nan(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a == b
}

fn chart_data_same(a: &ChartData, b: &ChartData) -> bool {
    a.labels == b.labels
        && a.labels_name == b.labels_name
        && a.series.len() == b.series.len()
        && a.series.iter().zip(&b.series).all(|(x, y)| {
            x.name == y.name
                && x.values.len() == y.values.len()
                && x.values
                    .iter()
                    .zip(&y.values)
                    .all(|(xv, yv)| f64_eq_with_nan(*xv, *yv))
        })
}

/// Cached chart scenes for one row, keyed by rounded layout width (`ExtensionPageView::ChartScenes`).
#[derive(Debug, Clone, Default)]
struct ChartEntry {
    spec: ChartSpec,
    data: ChartData,
    by_width: BTreeMap<i32, Arc<Scene>>,
}

/// Layout parameters for one chart render (`ExtensionPageView::ChartLayout`).
#[derive(Debug)]
pub struct ChartLayoutRequest {
    pub width: f32,
    pub line_width: f32,
    pub font_size: f32,
    pub locale: CalcLocale,
    pub metrics: Option<Metrics>,
}

impl Default for ChartLayoutRequest {
    fn default() -> Self {
        Self {
            width: 0.0,
            line_width: 0.0,
            font_size: 12.0,
            locale: CalcLocale::Polish,
            metrics: None,
        }
    }
}

/// Per-row cache of laid-out chart scenes (`ExtensionPageView::m_charts`).
#[derive(Debug, Clone, Default)]
pub struct ChartCache {
    entries: BTreeMap<usize, ChartEntry>,
}

impl ChartCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Returns a cached scene for `row` at `request.width` (falling back to `request.line_width`,
    /// then `640`), laying it out with `request.metrics` (or `approximate_metrics(font_size)`) on
    /// miss and retaining up to 5 widths per row (`ExtensionPageView::chartScene`).
    pub fn scene_for(
        &mut self,
        row: usize,
        chart: &ViewChart,
        request: ChartLayoutRequest,
    ) -> Arc<Scene> {
        let (spec, data) = chart_from_view(chart);
        let entry = self.entries.entry(row).or_default();
        if entry.spec.chart_type != spec.chart_type
            || entry.spec.title != spec.title
            || !chart_data_same(&entry.data, &data)
        {
            *entry = ChartEntry {
                spec,
                data,
                by_width: BTreeMap::new(),
            };
        }
        let target = if request.width > 0.0 {
            request.width
        } else if request.line_width > 0.0 {
            request.line_width
        } else {
            640.0
        };
        let key = target.round() as i32;
        if let Some(scene) = entry.by_width.get(&key) {
            return Arc::clone(scene);
        }
        let options = LayoutOptions {
            width: f64::from(key),
            metrics: request
                .metrics
                .unwrap_or_else(|| approximate_metrics(f64::from(request.font_size))),
            locale: request.locale,
            tr: &translate_chart,
        };
        let scene = Arc::new(layout_chart(&entry.spec, &entry.data, &options));
        if entry.by_width.len() > 4 {
            entry.by_width.clear();
        }
        entry.by_width.insert(key, Arc::clone(&scene));
        scene
    }
}

// ---- Heat maps ----------------------------------------------------------------------------------

/// Column geometry for a heat map (`ExtensionPageView::HeatColumns`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeatColumns {
    pub label: f32,
    pub note: f32,
    pub step: f32,
}

impl Default for HeatColumns {
    fn default() -> Self {
        Self {
            label: 0.0,
            note: 0.0,
            step: 25.0,
        }
    }
}

/// Computes label, note, and cell step widths for a heat map (`ExtensionPageView::heatColumns`).
pub fn heat_columns(line_width: f32, columns: usize, notes: bool, touch: bool) -> HeatColumns {
    let label = (line_width * if touch { 0.36 } else { 0.30 })
        .round()
        .min(168.0);
    let note = if notes {
        (line_width * 0.18).round().min(88.0)
    } else {
        0.0
    };
    let note_space = if notes { note + COLUMN_GAP } else { 0.0 };
    let grid = (line_width - label - COLUMN_GAP - note_space).max(0.0);
    let cell: f32 = if touch { 26.0 } else { 22.0 };
    let cols = columns.max(1) as f32;
    let step = (grid / cols).floor().clamp(5.0, cell + 3.0);
    HeatColumns { label, note, step }
}

/// Which column headers are visible (counted back from the last column, which is always named)
/// (`extensioncharts.cpp:185-193`).
pub fn heat_header_named(columns: usize, step: f32) -> Vec<bool> {
    if columns == 0 {
        return Vec::new();
    }
    let every = ((34.0 / step.max(1.0)).ceil() as usize).max(1);
    let last = columns - 1;
    (0..columns)
        .map(|i| (last - i).is_multiple_of(every))
        .collect()
}

/// Visual styling of one heat cell (`extensioncharts.cpp:261-280`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeatCellStyle {
    pub size: f32,
    pub radius: f32,
    pub fill: Color,
    pub border: Option<Color>,
}

/// Resolves fill, border, size, and corner radius of one heat cell.
pub fn heat_cell_style(
    level: i64,
    tipped: bool,
    step: f32,
    look: &ExtensionPageLook,
) -> HeatCellStyle {
    const SHARES: [f32; 5] = [0.0, 0.22, 0.45, 0.7, 1.0];
    let size = (step - 3.0).max(0.0);
    let radius = (size / 4.0).min(4.0);
    let empty = level <= 0;
    let fill = if empty {
        look.sunken
    } else {
        look.accent.faded_by(SHARES[level.clamp(0, 4) as usize])
    };
    let border = if empty || tipped {
        Some(if tipped { look.fg } else { look.card_border })
    } else {
        None
    };
    HeatCellStyle {
        size,
        radius,
        fill,
        border,
    }
}

/// Screen-reader label for a heat map row (`label` or `label: note`).
pub fn heat_row_aria_label(r: &HeatmapRow) -> String {
    if r.note.is_empty() {
        r.label.clone()
    } else {
        format!("{}: {}", r.label, r.note)
    }
}

/// Hover/tap tooltip state machine for heat map cells (`m_heatHovered`, `m_heatTapped`, `m_heatTold`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeatTipState {
    hovered: Option<(usize, usize)>,
    tapped: Option<(usize, usize)>,
    told: Option<(usize, usize)>,
}

impl HeatTipState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Currently active tooltip cell: hovered wins over tapped (`ExtensionPageView::heatTip`).
    pub fn active(&self) -> Option<(usize, usize)> {
        self.hovered.or(self.tapped)
    }

    /// Updates hover state for `(row, column)`. Returns `Some(new_active)` iff the reported
    /// tooltip cell changed.
    pub fn hover(&mut self, row: usize, column: usize, on: bool) -> Option<Option<(usize, usize)>> {
        let cell = (row, column);
        if on {
            self.hovered = Some(cell);
        } else if self.hovered == Some(cell) {
            self.hovered = None;
        }
        self.poll_change()
    }

    /// Toggles tapped tooltip lock for `(row, column)`. Returns `Some(new_active)` iff the
    /// reported tooltip cell changed.
    pub fn tap(&mut self, row: usize, column: usize) -> Option<Option<(usize, usize)>> {
        let cell = (row, column);
        self.tapped = if self.tapped == Some(cell) {
            None
        } else {
            Some(cell)
        };
        self.poll_change()
    }

    fn poll_change(&mut self) -> Option<Option<(usize, usize)>> {
        let tip = self.active();
        if tip == self.told {
            return None;
        }
        self.told = tip;
        Some(tip)
    }
}

// ---- Months -------------------------------------------------------------------------------------

/// Screen-reader state words for a month day cell (`extensioncharts.cpp` `kDayWords`).
pub fn day_state_words(state: DayState) -> String {
    match state {
        DayState::Rest => tr!("ShellExtensionView", "nothing due"),
        DayState::Outside => tr!("ShellExtensionView", "before the start"),
        DayState::Future => tr!("ShellExtensionView", "future"),
        DayState::Due => tr!("ShellExtensionView", "due"),
        DayState::Done => tr!("ShellExtensionView", "done"),
        DayState::Skipped => tr!("ShellExtensionView", "skipped"),
        DayState::Missed => tr!("ShellExtensionView", "missed"),
    }
}

/// Screen-reader name for a month day cell (`"2026-11-03: done"`).
pub fn day_aria_label(d: &Day) -> String {
    format!("{}: {}", d.date, day_state_words(d.state))
}

/// Accent ring stroke width around a month day cell (`2.0` for today, `1.0` for due, `0.0` else).
pub const fn day_ring_width(state: DayState, today: bool) -> f32 {
    if today {
        2.0
    } else if matches!(state, DayState::Due) {
        1.0
    } else {
        0.0
    }
}

/// Computed calendar layout for a `Month` line (`ExtensionPageView::lineOf(Month)`).
#[derive(Debug, Clone, PartialEq)]
pub struct MonthGrid {
    pub side: f32,
    pub gap: f32,
    pub offset: usize,
    /// Rows of up to 7 slots; each slot is `None` (leading blank) or `Some(index into Month::days)`.
    pub weeks: Vec<Vec<Option<usize>>>,
    pub aria_label: String,
}

/// Lays out a month's days into weekday-aligned rows starting at `look.week_start`.
pub fn month_grid(m: &Month, look: &ExtensionPageLook) -> MonthGrid {
    let side = if look.touch { 34.0 } else { 26.0 };
    let gap = 4.0;
    let first = parse_iso_date(&format!("{}-01", m.month)).map_or(1, day_of_week);
    let week_start = look.week_start.clamp(1, 7);
    let offset = ((first - week_start + 7) % 7) as usize;

    let mut weeks = Vec::new();
    let mut week = Vec::with_capacity(7);
    let mut slot = 0usize;
    while slot < offset {
        week.push(None);
        slot += 1;
    }
    for idx in 0..m.days.len() {
        week.push(Some(idx));
        slot += 1;
        if slot.is_multiple_of(7) {
            weeks.push(week);
            week = Vec::with_capacity(7);
        }
    }
    if !slot.is_multiple_of(7) {
        weeks.push(week);
    }
    let aria_label = if m.label.is_empty() {
        m.month.clone()
    } else {
        m.label.clone()
    };
    MonthGrid {
        side,
        gap,
        offset,
        weeks,
        aria_label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn november_2026_starts_sunday_and_has_six_weeks_from_monday() {
        let mut days = Vec::new();
        for d in 1..=30 {
            days.push(Day {
                date: format!("2026-11-{d:02}"),
                day: d,
                state: DayState::Rest,
                action: None,
                menu: Vec::new(),
            });
        }
        let m = Month {
            month: "2026-11".into(),
            label: "Listopad".into(),
            days,
        };
        let look = ExtensionPageLook {
            week_start: 1,
            ..ExtensionPageLook::default()
        };
        let grid = month_grid(&m, &look);
        assert_eq!(grid.aria_label, "Listopad");
        assert_eq!(grid.offset, 6); // Sunday is the 7th slot from Monday
        assert_eq!(grid.weeks.len(), 6);
        assert_eq!(grid.weeks[0][6], Some(0)); // Nov 1
        assert_eq!(grid.weeks[1][0], Some(1)); // Nov 2
        assert_eq!(grid.weeks[5][0], Some(29)); // Nov 30
    }

    #[test]
    fn heat_tip_hover_overrides_tap_and_tap_toggles() {
        let mut tip = HeatTipState::new();
        assert_eq!(tip.hover(1, 2, true), Some(Some((1, 2))));
        assert_eq!(tip.hover(1, 2, true), None); // no duplicate
        assert_eq!(tip.hover(1, 2, false), Some(None));
        assert_eq!(tip.tap(1, 2), Some(Some((1, 2))));
        assert_eq!(tip.hover(1, 2, false), None); // tapped stays
        assert_eq!(tip.tap(1, 2), Some(None)); // second tap clears
    }

    #[test]
    fn table_columns_and_heat_headers() {
        let widths = table_column_widths(424.0, 3);
        // room = 400 -> [84, 148, 84]
        assert_eq!(widths, vec![84.0, 148.0, 84.0]);
        assert!(!table_column_right_aligned(0));
        assert!(!table_column_right_aligned(1));
        assert!(table_column_right_aligned(2));

        let named = heat_header_named(5, 17.0);
        // every = ceil(34 / 17) = 2 -> last (4), 2, 0 named
        assert_eq!(named, vec![true, false, true, false, true]);
    }
}
