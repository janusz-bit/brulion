//! Pie charts: `pie [showData] [title …]`, `title …`, `"Label" : 42.5` (docs/SYNTAX.md §11
//! "Mermaid diagrams").

use crate::common::{
    TextBlock, append_arc, clean_label, ellipse_path, excerpt, layout_text, make_error, path_item,
    rounded_rect_path, statements, text_item,
};
use crate::{
    Align, Dash, Error, ErrorCode, Item, Metrics, Paint, PathOp, PointF, RectF, Role, Scene, SizeF,
    limits, qt, slice_role,
};
use regex::Regex;
use std::f64::consts::PI;
use std::sync::LazyLock;

/// A slice: its label, value and line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PieSlice {
    pub label: String,
    pub value: f64,
    pub line: i32,
}

/// A pie chart.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct PieChart {
    pub title: String,
    pub show_data: bool,
    /// Values above zero only, in the order written.
    pub slices: Vec<PieSlice>,
}

/// A header or `title`/`showData` statement's rest after `word`.
fn take_word(s: &mut &str, word: &str) -> bool {
    let Some(rest) = s.strip_prefix(word) else {
        return false;
    };
    if let Some(next) = rest.chars().next()
        && !qt::is_space(next)
        && next != ':'
    {
        return false;
    }
    *s = rest.trim();
    true
}

/// The values divided by the largest (their sum stays finite whatever they are) and their sum.
fn scaled_values(chart: &PieChart) -> (Vec<f64>, f64) {
    let largest = chart.slices.iter().fold(0.0f64, |m, s| m.max(s.value));
    let values: Vec<f64> = chart
        .slices
        .iter()
        .map(|s| {
            if largest > 0.0 {
                s.value / largest
            } else {
                0.0
            }
        })
        .collect();
    let total = values.iter().sum();
    (values, total)
}

pub(crate) fn parse_pie(source: &str) -> Result<PieChart, Error> {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"^"([^"]*)"[\t\n\x0B\x0C\r ]*:[\t\n\x0B\x0C\r ]*([^\t\n\x0B\x0C\r ;]+)[\t\n\x0B\x0C\r ]*;?$"#)
            .expect("valid pattern")
    });
    let mut chart = PieChart::default();
    let st = statements(source, false, Some(&mut chart.title));
    let Some(first) = st.first() else {
        return Err(make_error(ErrorCode::Empty, 0, ""));
    };
    let mut head = first.text.as_str();
    if !take_word(&mut head, "pie") {
        return Err(make_error(ErrorCode::UnknownType, first.line, ""));
    }
    chart.show_data = take_word(&mut head, "showData");
    if take_word(&mut head, "title") {
        chart.title = clean_label(head);
    } else if !head.is_empty() {
        return Err(make_error(ErrorCode::Syntax, first.line, excerpt(head)));
    }
    let mut any = false;
    for statement in &st[1..] {
        let mut s = statement.text.as_str();
        if take_word(&mut s, "title") {
            let s = s.strip_prefix(':').unwrap_or(s);
            chart.title = clean_label(s);
            continue;
        }
        if s == "showData" {
            chart.show_data = true;
            continue;
        }
        if s.starts_with("accTitle") || s.starts_with("accDescr") {
            continue;
        }
        let Some(m) = ENTRY.captures(s) else {
            return Err(make_error(ErrorCode::Syntax, statement.line, excerpt(s)));
        };
        let Some(v) = brulion_qt::to_double(&m[2]).filter(|v| v.is_finite()) else {
            return Err(make_error(
                ErrorCode::InvalidValue,
                statement.line,
                excerpt(&m[2]),
            ));
        };
        any = true;
        if v <= 0.0 {
            continue;
        }
        if chart.slices.len() >= limits::MAX_SLICES {
            return Err(make_error(ErrorCode::TooLarge, statement.line, "slices"));
        }
        chart.slices.push(PieSlice {
            label: clean_label(&m[1]),
            value: v,
            line: statement.line,
        });
    }
    if chart.slices.is_empty() {
        return Err(make_error(
            ErrorCode::NoData,
            if any { 0 } else { first.line },
            "",
        ));
    }
    Ok(chart)
}

/// Each slice's angle in degrees (they add up to 360).
pub(crate) fn pie_angles(chart: &PieChart) -> Vec<f64> {
    let (values, total) = scaled_values(chart);
    values
        .iter()
        .map(|v| if total > 0.0 { v / total * 360.0 } else { 0.0 })
        .collect()
}

pub(crate) fn draw_pie(chart: &PieChart, m: &Metrics) -> Scene {
    const MARGIN: f64 = 8.0;
    let mut scene = Scene {
        title: chart.title.clone(),
        ..Scene::default()
    };
    let fs = m.font_size;
    let r = fs * 9.0;
    let mut top = MARGIN;
    let mut title = TextBlock::default();
    if !chart.title.is_empty() {
        title = layout_text(m, &chart.title, fs * 1.15, true, fs * 30.0);
        top += title.size.height + 10.0;
    }
    let c = PointF::new(MARGIN + r, top + r);
    let angles = pie_angles(chart);
    let (values, total) = scaled_values(chart);
    let share = |i: usize| values[i] / total * 100.0;
    // Slices clockwise from the top.
    let mut a = -PI / 2.0;
    let mut labels: Vec<Item> = Vec::new();
    for (i, &angle) in angles.iter().enumerate() {
        let span = angle * PI / 180.0;
        let p = if chart.slices.len() == 1 {
            ellipse_path(c, r, r)
        } else {
            let mut p = vec![
                PathOp::move_to(c),
                PathOp::line_to(c + PointF::new(r * a.cos(), r * a.sin())),
            ];
            append_arc(&mut p, c, r, r, a, a + span);
            p.push(PathOp::close());
            p
        };
        scene.items.push(path_item(
            p,
            Paint::role(slice_role(i as i32)),
            Paint::role(Role::SliceStroke),
            1.5,
            Dash::Solid,
        ));
        // The share on the slice when it has room for it.
        if angle >= 14.0 {
            let mid = a + span / 2.0;
            let pct = share(i);
            let text = if pct >= 9.95 {
                format!("{}%", pct.round() as i64)
            } else {
                format!("{}%", brulion_qt::number_f(pct, 1))
            };
            let t = layout_text(m, &text, fs * 0.9, true, 0.0);
            let at = if chart.slices.len() == 1 {
                c
            } else {
                c + PointF::new(r * 0.68 * mid.cos(), r * 0.68 * mid.sin())
            };
            labels.push(text_item(
                &t,
                RectF::from_point_size(
                    at - PointF::new(t.size.width / 2.0, t.size.height / 2.0),
                    t.size,
                ),
                Paint::role(Role::SliceText),
                Align::HCenter,
            ));
        }
        a += span;
    }
    scene.items.extend(labels);
    // The legend right of the pie.
    let lx = MARGIN + 2.0 * r + fs * 2.0;
    let swatch = fs * 0.95;
    let mut rows = Vec::new();
    let mut legend_w: f64 = 0.0;
    let mut legend_h = 0.0;
    for (i, s) in chart.slices.iter().enumerate() {
        let pct = share(i);
        let mut text = s.label.clone();
        if chart.show_data {
            text.push_str(&format!(" [{}]", brulion_qt::number_g(s.value, 12)));
        }
        text.push_str(&format!(
            " ({}%)",
            brulion_qt::number_f(pct, if pct >= 9.95 { 0 } else { 1 })
        ));
        let row = layout_text(m, &text, fs, false, fs * 22.0);
        legend_w = legend_w.max(row.size.width);
        legend_h += row.size.height + fs * 0.45;
        rows.push(row);
    }
    let mut y = c.y - legend_h / 2.0;
    for (i, t) in rows.iter().enumerate() {
        let sy = y + (t.line_height - swatch) / 2.0;
        scene.items.push(path_item(
            rounded_rect_path(&RectF::new(lx, sy, swatch, swatch), 2.0),
            Paint::role(slice_role(i as i32)),
            Paint::default(),
            0.0,
            Dash::Solid,
        ));
        scene.items.push(text_item(
            t,
            RectF::new(lx + swatch + fs * 0.5, y, t.size.width, t.size.height),
            Paint::role(Role::LegendText),
            Align::Left,
        ));
        y += t.size.height + fs * 0.45;
    }
    let width = (lx + swatch + fs * 0.5 + legend_w + MARGIN).max(title.size.width + 2.0 * MARGIN);
    let height = (top + 2.0 * r).max(c.y + legend_h / 2.0) + MARGIN;
    if !chart.title.is_empty() {
        scene.items.insert(
            0,
            text_item(
                &title,
                RectF::new(0.0, MARGIN, width, title.size.height),
                Paint::role(Role::Title),
                Align::HCenter,
            ),
        );
    }
    scene.size = SizeF::new(width, height);
    scene
}
