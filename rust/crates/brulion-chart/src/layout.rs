//! A chart laid out as a `brulion_diagram::Scene` (C++ `layout.cpp`): bars, lines or a pie with
//! axes, grid, labels and a legend. Every size is bounded: the width is clamped, labels are cut to
//! the room they have (elided with "…"), labels that do not fit are thinned out, values are finite
//! and within `limits::MAX_MAGNITUDE` (`data` made the rest gaps; `drawn` makes them gaps for
//! any other `Data` too). The arithmetic is the C++'s, operation for operation, but for the axis
//! of values a few ULPs apart (see `nice_ticks`).

use std::f64::consts::PI;

use brulion_calc::{CalcLocale, NumberFormatOptions, format_number};
use brulion_diagram::{
    Align, Item, ItemKind, Metrics, Paint, PathOp, PointF, RectF, Role, Scene, SizeF, series_role,
    slice_role,
};
use brulion_util::strings::utf16_len;

use crate::{Data, LayoutOptions, Series, Spec, Type, cut_at, limits, type_name};

const MARGIN: f64 = 8.0;

fn role(r: Role) -> Paint {
    Paint::role(r)
}

/// `std::clamp(v, lo, hi)`.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

fn number(v: f64, locale: CalcLocale) -> String {
    format_number(v, locale, NumberFormatOptions::default())
}

/// The first `n` UTF-16 units of `text` for measuring: a cut inside a surrogate pair keeps
/// U+FFFD in the half's place (see the crate's "Differences").
fn probe(text: &str, n: usize) -> String {
    let kept = cut_at(text, n);
    if utf16_len(kept) < n {
        format!("{kept}\u{fffd}")
    } else {
        format!("{kept}…")
    }
}

/// Measures with the options' metrics.
struct Measure<'a> {
    metrics: &'a Metrics,
    font_size: f64,
}

impl<'a> Measure<'a> {
    fn new(m: &'a Metrics) -> Self {
        let font_size = if !(m.font_size > 0.0) || m.font_size > 200.0 {
            13.0
        } else {
            m.font_size
        };
        Self {
            metrics: m,
            font_size,
        }
    }

    fn width(&self, text: &str, px: f64, bold: bool) -> f64 {
        if text.is_empty() {
            0.0
        } else {
            (self.metrics.measure)(text, px, bold).width
        }
    }

    fn fs(&self) -> f64 {
        self.font_size
    }

    fn line_height(&self, px: f64) -> f64 {
        (px * 1.3).ceil()
    }

    /// `text` cut with "…" to `max_width` (by halving: a label of any length costs a few
    /// measurements).
    fn elide(&self, text: &str, px: f64, bold: bool, max_width: f64) -> String {
        if max_width <= 0.0 {
            return String::new();
        }
        if self.width(text, px, bold) <= max_width {
            return text.to_owned();
        }
        let (mut lo, mut hi) = (0usize, utf16_len(text));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if self.width(&probe(text, mid), px, bold) <= max_width {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let kept = cut_at(text, lo);
        if kept.is_empty() {
            String::new()
        } else {
            format!("{}…", kept.trim())
        }
    }
}

fn text_item(rect: RectF, text: String, px: f64, bold: bool, color: Paint, align: Align) -> Item {
    Item {
        kind: ItemKind::Text,
        rect,
        lines: vec![text],
        align,
        font_size: px,
        line_height: rect.height,
        bold,
        color,
        ..Item::default()
    }
}

fn path_item(path: Vec<PathOp>, fill: Paint, stroke: Paint, width: f64) -> Item {
    Item {
        kind: ItemKind::Path,
        path,
        fill,
        stroke,
        stroke_width: width,
        ..Item::default()
    }
}

fn rect_path(r: RectF) -> Vec<PathOp> {
    vec![
        PathOp::move_to(r.top_left()),
        PathOp::line_to(r.top_right()),
        PathOp::line_to(r.bottom_right()),
        PathOp::line_to(r.bottom_left()),
        PathOp::close(),
    ]
}

fn line_path(a: PointF, b: PointF) -> Vec<PathOp> {
    vec![PathOp::move_to(a), PathOp::line_to(b)]
}

/// An arc from angle `a0` to `a1` (radians, y down) as cubics (no Move).
fn append_arc(path: &mut Vec<PathOp>, c: PointF, r: f64, a0: f64, a1: f64) {
    let span = a1 - a0;
    let n = 1.max((span.abs() / (PI / 2.0) - 1e-9).ceil() as i32);
    let step = span / f64::from(n);
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    for i in 0..n {
        let t0 = a0 + f64::from(i) * step;
        let t1 = t0 + step;
        let p0 = PointF::new(c.x + r * t0.cos(), c.y + r * t0.sin());
        let p1 = PointF::new(c.x + r * t1.cos(), c.y + r * t1.sin());
        let c1 = p0 + PointF::new(-r * t0.sin() * k, r * t0.cos() * k);
        let c2 = p1 - PointF::new(-r * t1.sin() * k, r * t1.cos() * k);
        path.push(PathOp::cubic_to(c1, c2, p1));
    }
}

fn circle_path(c: PointF, r: f64) -> Vec<PathOp> {
    let mut p = vec![PathOp::move_to(PointF::new(c.x + r, c.y))];
    append_arc(&mut p, c, r, 0.0, 2.0 * PI);
    p.push(PathOp::close());
    p
}

/// Whether `v` is drawn: a finite number within `limits::MAX_MAGNITUDE`, as `data` keeps them (the
/// rest are gaps). Beyond it the axis' range overflowed (`f64::MAX`: "NaN" and "∞" ticks) and a
/// pie's total did (slices of NaN).
fn drawn(v: f64) -> bool {
    v.is_finite() && v.abs() <= limits::MAX_MAGNITUDE
}

/// "Nice" axis ticks over the finite values of `data` (and zero when `from_zero`): steps of 1,
/// 2 or 5 × 10^k, about five of them. A range under 10^-12 of its values' magnitude (values a few
/// ULPs apart near ±1e15) is widened as a single value is: its step would be below the values'
/// ULP, `lo` and `hi` would round to one number and every point would land at ±inf or NaN.
struct Ticks {
    lo: f64,
    hi: f64,
    step: f64,
}

fn nice_ticks(data: &Data, from_zero: bool) -> Ticks {
    let (mut lo, mut hi) = if from_zero {
        (0.0, 0.0)
    } else {
        (f64::INFINITY, f64::NEG_INFINITY)
    };
    for s in &data.series {
        for &v in &s.values {
            if drawn(v) {
                // std::min / std::max: the first unless the second is smaller / larger.
                if v < lo {
                    lo = v;
                }
                if hi < v {
                    hi = v;
                }
            }
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        lo = 0.0;
        hi = 0.0;
    }
    if !(hi - lo > max(lo.abs(), hi.abs()) * 1e-12) {
        let pad = if lo == 0.0 && hi == 0.0 {
            1.0
        } else {
            max(lo.abs(), hi.abs()) * 0.1
        };
        lo -= pad;
        hi += pad;
    }
    let rough = (hi - lo) / 5.0;
    let mag = 10f64.powf(rough.log10().floor());
    let norm = rough / mag;
    let step = (if norm < 1.5 {
        1.0
    } else if norm < 3.0 {
        2.0
    } else if norm < 7.0 {
        5.0
    } else {
        10.0
    }) * mag;
    let step = if step > 0.0 && step.is_finite() {
        step
    } else {
        1.0
    };
    let lo = (lo / step).floor() * step;
    let mut hi = (hi / step).ceil() * step;
    if !(hi > lo) {
        hi = lo + step;
    }
    Ticks { lo, hi, step }
}

/// A legend row of the series' names with their colour, flowing in `width`. Returns its height.
fn add_legend(
    items: &mut Vec<Item>,
    m: &Measure<'_>,
    series: &[Series],
    top: f64,
    width: f64,
    bars: bool,
) -> f64 {
    let px = m.fs() * 0.9;
    let lh = m.line_height(px);
    let swatch = (px * 0.8).round();
    let (mut x, mut y) = (MARGIN, top);
    for (i, s) in series.iter().enumerate() {
        let label = if s.name.is_empty() { "—" } else { &s.name };
        let name = m.elide(label, px, false, width / 3.0);
        let w = swatch + 6.0 + m.width(&name, px, false) + 16.0;
        if x > MARGIN && x + w > width - MARGIN {
            x = MARGIN;
            y += lh;
        }
        let sw = RectF::new(x, y + (lh - swatch) / 2.0, swatch, swatch);
        if bars {
            items.push(path_item(
                rect_path(sw),
                role(slice_role(i as i32)),
                role(series_role(i as i32)),
                1.0,
            ));
        } else {
            items.push(path_item(
                line_path(
                    PointF::new(sw.left(), sw.center().y),
                    PointF::new(sw.right(), sw.center().y),
                ),
                Paint::default(),
                role(series_role(i as i32)),
                2.5,
            ));
        }
        items.push(text_item(
            RectF::new(x + swatch + 6.0, y, w - swatch - 6.0, lh),
            name,
            px,
            false,
            role(Role::LegendText),
            Align::Left,
        ));
        x += w;
    }
    y + lh - top
}

/// Bars and lines: a value axis on the left, the labels under the plot.
fn layout_axes(
    scene: &mut Scene,
    spec: &Spec,
    data: &Data,
    m: &Measure<'_>,
    width: f64,
    mut top: f64,
    locale: CalcLocale,
) {
    let n = data.labels.len();
    let series_count = data.series.len();
    let bars = spec.chart_type == Type::Bar;
    let items = &mut scene.items;
    if series_count > 1 {
        top += add_legend(items, m, &data.series, top, width, bars) + 6.0;
    }
    let ticks = nice_ticks(data, bars); // bars from zero
    let tick_count = (((ticks.hi - ticks.lo) / ticks.step).round() as i64 as i32).clamp(1, 20);
    let small = m.fs() * 0.85;
    let lh = m.line_height(small);
    let mut tick_labels = Vec::new();
    let mut label_width: f64 = 0.0;
    for i in 0..=tick_count {
        let v = ticks.lo + (ticks.hi - ticks.lo) * f64::from(i) / f64::from(tick_count);
        let text = number(if v.abs() < ticks.step * 1e-9 { 0.0 } else { v }, locale);
        label_width = max(label_width, m.width(&text, small, false));
        tick_labels.push(text);
    }
    label_width = min(label_width, width / 3.0);
    let plot_left = MARGIN + label_width + 6.0;
    let plot_right = width - MARGIN;
    let plot_top = top + lh / 2.0;
    let plot_height = clamp(width * 0.42, 140.0, 360.0);
    let plot_bottom = plot_top + plot_height;
    let plot_width = max(1.0, plot_right - plot_left);
    let y_of = |v: f64| plot_bottom - (v - ticks.lo) / (ticks.hi - ticks.lo) * plot_height;

    // Grid and the value labels.
    for i in 0..=tick_count {
        let y = (plot_bottom - plot_height * f64::from(i) / f64::from(tick_count)).round() + 0.5;
        items.push(path_item(
            line_path(PointF::new(plot_left, y), PointF::new(plot_right, y)),
            Paint::default(),
            role(Role::Grid),
            1.0,
        ));
        items.push(text_item(
            RectF::new(MARGIN, y - lh / 2.0, label_width, lh),
            m.elide(&tick_labels[i as usize], small, false, label_width),
            small,
            false,
            role(Role::ClusterText),
            Align::Right,
        ));
    }
    // The labels under the plot, thinned out to what fits.
    let slot = plot_width / n.max(1) as f64;
    let mut widest: f64 = 0.0;
    for l in &data.labels {
        widest = max(widest, min(m.width(l, small, false), m.fs() * 12.0));
    }
    let every = 1.max(((widest + 8.0) / max(slot, 0.5)).ceil() as i32) as usize;
    for i in (0..n).step_by(every) {
        let room = slot * every as f64 - 6.0;
        let cx = plot_left + slot * (i as f64 + 0.5);
        items.push(text_item(
            RectF::new(cx - room / 2.0, plot_bottom + 4.0, room, lh),
            m.elide(&data.labels[i], small, false, room),
            small,
            false,
            role(Role::ClusterText),
            Align::HCenter,
        ));
    }
    // The data.
    let base = y_of(clamp(0.0, ticks.lo, ticks.hi)).round() + 0.5;
    if bars {
        let group = slot * 0.76;
        let bar = group / series_count as f64;
        for (s, series) in data.series.iter().enumerate() {
            for (i, &v) in series.values.iter().enumerate().take(n) {
                if !drawn(v) {
                    continue;
                }
                let x = plot_left + slot * i as f64 + (slot - group) / 2.0 + bar * s as f64;
                let y = y_of(v);
                let mut r = RectF::new(x, min(y, base), bar, (base - y).abs());
                if bar > 3.0 {
                    // QRectF::adjust(0.5, 0, -0.5, 0)
                    r.x += 0.5;
                    r.width += -0.5 - 0.5;
                }
                items.push(path_item(
                    rect_path(r),
                    role(slice_role(s as i32)),
                    if bar > 2.0 {
                        role(series_role(s as i32))
                    } else {
                        Paint::default()
                    },
                    1.0,
                ));
            }
        }
    } else {
        let markers = n <= 60;
        for (s, series) in data.series.iter().enumerate() {
            let values = &series.values;
            let finite =
                |i: isize| i >= 0 && (i as usize) < values.len() && drawn(values[i as usize]);
            let mut path = Vec::new();
            let mut points = Vec::new();
            for (i, &v) in values.iter().enumerate().take(n) {
                if !finite(i as isize) {
                    continue;
                }
                // A point after a gap starts a new line; one alone has a marker even among many.
                let p = PointF::new(plot_left + slot * (i as f64 + 0.5), y_of(v));
                let joined = finite(i as isize - 1);
                path.push(if joined {
                    PathOp::line_to(p)
                } else {
                    PathOp::move_to(p)
                });
                if markers || (!joined && !finite(i as isize + 1)) {
                    points.push(p);
                }
            }
            let color = role(series_role(s as i32));
            if !path.is_empty() {
                items.push(path_item(path, Paint::default(), color.clone(), 2.25));
            }
            for p in points {
                items.push(path_item(
                    circle_path(p, 3.25),
                    color.clone(),
                    role(Role::Background),
                    1.25,
                ));
            }
        }
    }
    // The zero line (or the bottom) over the bars.
    items.push(path_item(
        line_path(PointF::new(plot_left, base), PointF::new(plot_right, base)),
        Paint::default(),
        role(Role::Line),
        1.0,
    ));
    scene.size = SizeF::new(width, (plot_bottom + 4.0 + lh + MARGIN).ceil());
}

/// `std::max(a, b)`: `a` unless `b` is larger.
fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// `std::min(a, b)`: `a` unless `b` is smaller.
fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

fn layout_pie(
    scene: &mut Scene,
    data: &Data,
    m: &Measure<'_>,
    width: f64,
    top: f64,
    locale: CalcLocale,
) {
    let values = &data.series[0].values;
    let mut shown = Vec::new();
    let mut total = 0.0;
    for (i, &v) in values.iter().enumerate().take(data.labels.len()) {
        if v > 0.0 && drawn(v) {
            shown.push(i);
            total += v;
        }
    }
    if shown.is_empty() || !(total > 0.0) {
        return;
    }
    let px = m.fs() * 0.9;
    let lh = m.line_height(px);
    let beside = width >= 440.0;
    let radius = if beside {
        clamp(width * 0.2, 60.0, 150.0)
    } else {
        clamp(width / 2.0 - MARGIN * 2.0, 40.0, 140.0)
    };
    let c = PointF::new(
        if beside {
            MARGIN + radius + 4.0
        } else {
            width / 2.0
        },
        top + radius + 4.0,
    );
    let mut a = -PI / 2.0;
    let mut labels = Vec::new();
    for (k, &i) in shown.iter().enumerate() {
        let share = values[i] / total;
        let span = share * 2.0 * PI;
        let p = if shown.len() == 1 {
            circle_path(c, radius)
        } else {
            let mut p = vec![
                PathOp::move_to(c),
                PathOp::line_to(c + PointF::new(radius * a.cos(), radius * a.sin())),
            ];
            append_arc(&mut p, c, radius, a, a + span);
            p.push(PathOp::close());
            p
        };
        scene.items.push(path_item(
            p,
            role(slice_role(k as i32)),
            role(Role::SliceStroke),
            1.5,
        ));
        if span >= 14.0 * PI / 180.0 {
            let mid = a + span / 2.0;
            let at = if shown.len() == 1 {
                c
            } else {
                c + PointF::new(radius * 0.66 * mid.cos(), radius * 0.66 * mid.sin())
            };
            // Whole percents, tenths below 10 %.
            let scale = if share >= 0.0995 { 100.0 } else { 1000.0 };
            let text = number((share * scale).round() / (scale / 100.0), locale) + "%";
            let w = m.width(&text, px, true) + 4.0;
            labels.push(text_item(
                RectF::new(at.x - w / 2.0, at.y - lh / 2.0, w, lh),
                text,
                px,
                true,
                role(Role::SliceText),
                Align::HCenter,
            ));
        }
        a += span;
    }
    scene.items.extend(labels);
    // The legend: beside the pie, or under it.
    let swatch = (px * 0.8).round();
    let lx = if beside { c.x + radius + 24.0 } else { MARGIN };
    let room = width - MARGIN - lx - swatch - 6.0;
    let legend_height = shown.len() as f64 * (lh + 2.0);
    let mut y = if beside {
        max(top, c.y - legend_height / 2.0)
    } else {
        c.y + radius + 12.0
    };
    for (k, &i) in shown.iter().enumerate() {
        let v = values[i];
        let suffix = format!(
            " — {} ({}%)",
            number(v, locale),
            number((v / total * 1000.0).round() / 10.0, locale)
        );
        let suffix_width = m.width(&suffix, px, false);
        let text = m.elide(
            &data.labels[i],
            px,
            false,
            max(room - suffix_width, room / 3.0),
        ) + &suffix;
        scene.items.push(path_item(
            rect_path(RectF::new(lx, y + (lh - swatch) / 2.0, swatch, swatch)),
            role(slice_role(k as i32)),
            Paint::default(),
            0.0,
        ));
        scene.items.push(text_item(
            RectF::new(lx + swatch + 6.0, y, room, lh),
            m.elide(&text, px, false, room),
            px,
            false,
            role(Role::LegendText),
            Align::Left,
        ));
        y += lh + 2.0;
    }
    let bottom = max(c.y + radius + 4.0, y);
    scene.size = SizeF::new(width, (bottom + MARGIN).ceil());
}

/// The chart drawn into a scene `options.width` wide (its height follows). Colours are roles:
/// series s fills with `slice_role(s)` and strokes with `series_role(s)`.
pub fn layout_chart(spec: &Spec, data: &Data, options: &LayoutOptions<'_>) -> Scene {
    let mut scene = Scene::default();
    let m = Measure::new(&options.metrics);
    let width = clamp(
        if options.width.is_finite() {
            options.width
        } else {
            640.0
        },
        limits::MIN_WIDTH,
        limits::MAX_WIDTH,
    );
    scene.title = if spec.title.is_empty() {
        type_name(spec.chart_type, options.tr)
    } else {
        spec.title.clone()
    };
    let mut top = MARGIN;
    if !spec.title.is_empty() {
        let px = m.fs() * 1.1;
        let lh = m.line_height(px);
        scene.items.push(text_item(
            RectF::new(MARGIN, top, width - 2.0 * MARGIN, lh),
            m.elide(&spec.title, px, true, width - 2.0 * MARGIN),
            px,
            true,
            role(Role::Title),
            Align::HCenter,
        ));
        top += lh + 6.0;
    }
    // The title's height, kept when there is nothing to draw.
    scene.size = SizeF::new(width, top + MARGIN);
    if data.series.is_empty() || data.labels.is_empty() {
        return scene;
    }
    if spec.chart_type == Type::Pie {
        layout_pie(&mut scene, data, &m, width, top, options.locale);
    } else {
        layout_axes(&mut scene, spec, data, &m, width, top, options.locale);
    }
    scene
}
