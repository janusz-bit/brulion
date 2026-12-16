//! Extended pure-Rust Mermaid renderer supporting Obsidian's broader diagram family
//! (`classDiagram`, `stateDiagram` / `stateDiagram-v2`, `erDiagram`, `mindmap`, `gantt`,
//! `timeline`, `gitGraph`, `journey`, `quadrantChart`, `xychart-beta`, `kanban`) on top of
//! [`crate::render`], without breaking any `qt_oracle` expectations for `render()`.

use std::collections::{BTreeMap, HashMap};

use crate::{
    Align, Dash, DiagramResult, Item, ItemKind, Kind, Metrics, Paint, PathOp, PointF, RectF, Role,
    Scene, SizeF, common, limits, render, series_role,
};

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Words a flowchart statement may start with: as a node id they would be read as the keyword
/// (`click --> B` drops the edge, `subgraph --> B` opens a block), so they get a suffix.
const FLOW_KEYWORDS: [&str; 15] = [
    "end",
    "subgraph",
    "direction",
    "classDef",
    "class",
    "style",
    "linkStyle",
    "click",
    "href",
    "callback",
    "title",
    "accTitle",
    "accDescr",
    "graph",
    "flowchart",
];

fn safe_id(raw: &str, fallback: usize) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut replaced = false;
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('_');
            replaced = true;
        }
    }
    if out.is_empty() {
        return format!("n_{fallback}");
    }
    let starts_with_digit = out.chars().next().is_some_and(|c| c.is_ascii_digit());
    let reserved = FLOW_KEYWORDS.iter().any(|k| k.eq_ignore_ascii_case(&out));
    if replaced || starts_with_digit || reserved {
        let hash = fnv1a64(raw.as_bytes());
        if starts_with_digit {
            out = format!("n_{out}_{hash:016x}");
        } else {
            out = format!("{out}_{hash:016x}");
        }
    }
    out
}

/// `direction LR` and the like: a state or class named `direction` is not one.
fn is_direction_statement(line: &str) -> bool {
    line.strip_prefix("direction ")
        .is_some_and(|d| matches!(d.trim(), "TB" | "TD" | "BT" | "LR" | "RL"))
}

fn escape_flow_label(s: &str) -> String {
    s.replace('"', "#quot;").replace(['\r', '\n'], "<br/>")
}

fn rounded_rect_path(r: RectF, radius: f64) -> Vec<PathOp> {
    let rx = radius.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
    if rx <= 0.1 {
        return vec![
            PathOp::move_to(r.top_left()),
            PathOp::line_to(r.top_right()),
            PathOp::line_to(r.bottom_right()),
            PathOp::line_to(r.bottom_left()),
            PathOp::close(),
        ];
    }
    let k = rx * 0.552_284_75;
    let x0 = r.left();
    let y0 = r.top();
    let x1 = r.right();
    let y1 = r.bottom();
    vec![
        PathOp::move_to(PointF::new(x0 + rx, y0)),
        PathOp::line_to(PointF::new(x1 - rx, y0)),
        PathOp::cubic_to(
            PointF::new(x1 - rx + k, y0),
            PointF::new(x1, y0 + rx - k),
            PointF::new(x1, y0 + rx),
        ),
        PathOp::line_to(PointF::new(x1, y1 - rx)),
        PathOp::cubic_to(
            PointF::new(x1, y1 - rx + k),
            PointF::new(x1 - rx + k, y1),
            PointF::new(x1 - rx, y1),
        ),
        PathOp::line_to(PointF::new(x0 + rx, y1)),
        PathOp::cubic_to(
            PointF::new(x0 + rx - k, y1),
            PointF::new(x0, y1 - rx + k),
            PointF::new(x0, y1 - rx),
        ),
        PathOp::line_to(PointF::new(x0, y0 + rx)),
        PathOp::cubic_to(
            PointF::new(x0, y0 + rx - k),
            PointF::new(x0 + rx - k, y0),
            PointF::new(x0 + rx, y0),
        ),
        PathOp::close(),
    ]
}

fn circle_path(center: PointF, r: f64) -> Vec<PathOp> {
    let k = r * 0.552_284_75;
    let cx = center.x;
    let cy = center.y;
    vec![
        PathOp::move_to(PointF::new(cx, cy - r)),
        PathOp::cubic_to(
            PointF::new(cx + k, cy - r),
            PointF::new(cx + r, cy - k),
            PointF::new(cx + r, cy),
        ),
        PathOp::cubic_to(
            PointF::new(cx + r, cy + k),
            PointF::new(cx + k, cy + r),
            PointF::new(cx, cy + r),
        ),
        PathOp::cubic_to(
            PointF::new(cx - k, cy + r),
            PointF::new(cx - r, cy + k),
            PointF::new(cx - r, cy),
        ),
        PathOp::cubic_to(
            PointF::new(cx - r, cy - k),
            PointF::new(cx - k, cy - r),
            PointF::new(cx, cy - r),
        ),
        PathOp::close(),
    ]
}

fn push_rect(
    items: &mut Vec<Item>,
    rect: RectF,
    radius: f64,
    fill: Role,
    stroke: Role,
    stroke_width: f64,
) {
    items.push(Item {
        kind: ItemKind::Path,
        path: rounded_rect_path(rect, radius),
        fill: Paint::role(fill),
        stroke: Paint::role(stroke),
        stroke_width,
        ..Item::default()
    });
}

fn push_line(
    items: &mut Vec<Item>,
    a: PointF,
    b: PointF,
    stroke: Role,
    stroke_width: f64,
    dash: Dash,
) {
    items.push(Item {
        kind: ItemKind::Path,
        path: vec![PathOp::move_to(a), PathOp::line_to(b)],
        fill: Paint::role(Role::None),
        stroke: Paint::role(stroke),
        stroke_width,
        dash,
        ..Item::default()
    });
}

fn push_text(
    items: &mut Vec<Item>,
    rect: RectF,
    lines: Vec<String>,
    align: Align,
    font_size: f64,
    bold: bool,
    color: Role,
) {
    let lines = lines
        .iter()
        .flat_map(|l| l.split('\n'))
        .map(common::cap_length)
        .collect();
    items.push(Item {
        kind: ItemKind::Text,
        rect,
        lines,
        align,
        font_size,
        line_height: font_size * 1.3,
        bold,
        color: Paint::role(color),
        background: Paint::role(Role::None),
        ..Item::default()
    });
}

fn add_title_if_any(items: &mut Vec<Item>, title: &str, width: f64, font_size: f64) -> f64 {
    if title.is_empty() {
        return 16.0;
    }
    let ts = font_size * 1.25;
    // A front-matter title may hold line breaks (`<br>`): one line each.
    let lines: Vec<String> = title
        .split('\n')
        .take(limits::MAX_LABEL_LINES)
        .map(str::to_owned)
        .collect();
    let height = ts * 1.5 + (lines.len() - 1) as f64 * ts * 1.3;
    push_text(
        items,
        RectF::new(16.0, 12.0, (width - 32.0).max(80.0), height),
        lines,
        Align::HCenter,
        ts,
        true,
        Role::Title,
    );
    12.0 + height + 14.0
}

fn ok_scene(type_name: &str, scene: Scene) -> DiagramResult {
    DiagramResult {
        kind: Kind::Extended,
        type_name: type_name.to_owned(),
        scene,
        error: None,
    }
}

/// Draws `flow`, a flowchart generated from another type, titled `title` (already a label's text:
/// set on the chart, never written into the generated source, where a `---` or an entity in it
/// would be read again).
fn render_lowered(type_name: &str, flow: &str, title: &str, metrics: &Metrics) -> DiagramResult {
    let mut res = DiagramResult {
        kind: Kind::Extended,
        type_name: type_name.to_owned(),
        ..DiagramResult::default()
    };
    let drawn = crate::flowchart::parse_flowchart(flow).and_then(|mut chart| {
        chart.title = title.to_owned();
        let laid = crate::flowchart::layout_flowchart(&chart, metrics)?;
        Ok(crate::flowchart::draw_flowchart(&chart, &laid, metrics))
    });
    match drawn {
        Ok(scene) => res.scene = scene,
        Err(e) => res.error = Some(e),
    }
    res
}

/// A drawn scene beyond any screen, or with a coordinate that is no number, is reported as too
/// large and not drawn (as [`render`] does for its own types).
fn bounded(mut res: DiagramResult) -> DiagramResult {
    if res.error.is_some() {
        return res;
    }
    let size_ok = res.scene.size.width <= limits::MAX_SCENE_EXTENT
        && res.scene.size.height <= limits::MAX_SCENE_EXTENT;
    let finite = res.scene.items.iter().all(|it| {
        let r = it.rect;
        [r.x, r.y, r.width, r.height]
            .into_iter()
            .chain(
                it.path
                    .iter()
                    .flat_map(|op| [op.p.x, op.p.y, op.c1.x, op.c1.y, op.c2.x, op.c2.y]),
            )
            .all(f64::is_finite)
    });
    if !(size_ok && finite) {
        res.scene = Scene::default();
        res.error = Some(common::make_error(crate::ErrorCode::TooLarge, 0, "size"));
    }
    res
}

/// Render a `classDiagram` by lowering classes, members, and UML relations into a clean layered
/// flowchart.
fn render_class_diagram(
    type_name: &str,
    lines: &[String],
    title: &str,
    metrics: &Metrics,
) -> DiagramResult {
    let mut classes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut edges: Vec<(String, String, String, bool)> = Vec::new();
    let mut current_class: Option<String> = None;

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") || is_direction_statement(line) {
            continue;
        }
        if let Some(cls) = current_class.clone() {
            if line == "}" {
                current_class = None;
            } else {
                classes.entry(cls).or_default().push(line.to_owned());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("class ") {
            let open = rest.ends_with('{');
            let name = rest.trim_end_matches('{').trim();
            let name = name.split_whitespace().next().unwrap_or(name);
            if !name.is_empty() {
                classes.entry(name.to_owned()).or_default();
                if open {
                    current_class = Some(name.to_owned());
                }
            }
            continue;
        }
        // Relation syntax: `A <|-- B : label`, `A --> B`, `A ..> B`, etc.
        let rel_ops = [
            "<|--", "--|>", "<|..", "..|>", "*--", "--*", "o--", "--o", "-->", "<--", "..>", "<..",
            "--", "..",
        ];
        let mut matched_rel = false;
        for op in rel_ops {
            if let Some((left_part, right_part)) = line.split_once(op) {
                let lhs = left_part
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_matches('"');
                let (rhs_raw, label) = right_part
                    .split_once(':')
                    .map_or((right_part, ""), |(r, l)| (r, l.trim()));
                let rhs = rhs_raw
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim_matches('"');
                if !lhs.is_empty() && !rhs.is_empty() {
                    classes.entry(lhs.to_owned()).or_default();
                    classes.entry(rhs.to_owned()).or_default();
                    let dashed = op.contains("..");
                    edges.push((lhs.to_owned(), rhs.to_owned(), label.to_owned(), dashed));
                    matched_rel = true;
                    break;
                }
            }
        }
        if !matched_rel && let Some((cls, member)) = line.split_once(':') {
            let cname = cls.trim();
            let m = member.trim();
            if !cname.is_empty() && !m.is_empty() && !cname.contains(' ') {
                classes
                    .entry(cname.to_owned())
                    .or_default()
                    .push(m.to_owned());
            }
        }
    }

    let mut flow = String::new();
    flow.push_str("flowchart TD\n");
    let mut node_ids: HashMap<&str, String> = HashMap::with_capacity(classes.len());
    for (idx, (name, members)) in classes.iter().enumerate() {
        let id = safe_id(name, idx);
        node_ids.insert(name.as_str(), id.clone());
        let mut text = format!("<b>{}</b>", escape_flow_label(name));
        for m in members.iter().take(12) {
            text.push_str("<br/>");
            text.push_str(&escape_flow_label(m));
        }
        flow.push_str(&format!("  {id}[\"{text}\"]\n"));
    }
    for (idx, (a, b, label, dashed)) in edges.iter().enumerate() {
        let ia = node_ids
            .get(a.as_str())
            .cloned()
            .unwrap_or_else(|| safe_id(a, idx));
        let ib = node_ids
            .get(b.as_str())
            .cloned()
            .unwrap_or_else(|| safe_id(b, idx + 1000));
        let arrow = if *dashed { "-.->" } else { "-->" };
        if label.is_empty() {
            flow.push_str(&format!("  {ia} {arrow} {ib}\n"));
        } else {
            flow.push_str(&format!(
                "  {ia} {arrow}|\"{}\"| {ib}\n",
                escape_flow_label(label)
            ));
        }
    }
    render_lowered(type_name, &flow, title, metrics)
}

/// Render `stateDiagram` / `stateDiagram-v2` via layered flowchart lowering.
fn render_state_diagram(
    type_name: &str,
    lines: &[String],
    title: &str,
    metrics: &Metrics,
) -> DiagramResult {
    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    let mut edges: Vec<(String, String, String)> = Vec::new();
    let mut star_count = 0usize;

    let mut map_state = |raw: &str, is_source: bool| -> String {
        let t = raw.trim();
        if t == "[*]" {
            star_count += 1;
            if is_source {
                format!("__start_{star_count}")
            } else {
                format!("__end_{star_count}")
            }
        } else {
            t.to_owned()
        }
    };

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("%%")
            || is_direction_statement(line)
            || line.starts_with("note ")
            || line == "end note"
            || line == "}"
            || line.ends_with('{')
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix("state ")
            && let Some((desc, alias)) = rest.split_once(" as ")
        {
            let id = alias.trim().to_owned();
            let clean_desc = desc.trim().trim_matches('"').to_owned();
            if !id.is_empty() {
                labels.insert(id, clean_desc);
            }
            continue;
        }
        if let Some((lhs, rhs_all)) = line.split_once("-->") {
            let (rhs, label) = rhs_all
                .split_once(':')
                .map_or((rhs_all, ""), |(r, l)| (r, l.trim()));
            let from = map_state(lhs, true);
            let to = map_state(rhs, false);
            if !from.is_empty() && !to.is_empty() {
                edges.push((from, to, label.to_owned()));
            }
            continue;
        }
        if let Some((st, desc)) = line.split_once(':') {
            let id = st.trim();
            let d = desc.trim();
            if !id.is_empty() && !d.is_empty() && !id.contains(' ') {
                labels.insert(id.to_owned(), format!("{id}: {d}"));
            }
        }
    }

    let mut flow = String::new();
    flow.push_str("flowchart TD\n");
    let mut emitted: HashMap<String, String> = HashMap::new();
    let mut seq = 0usize;
    let mut emit_node = |raw_id: &str, flow: &mut String| -> String {
        if let Some(existing) = emitted.get(raw_id) {
            return existing.clone();
        }
        seq += 1;
        let id = safe_id(raw_id, seq);
        if raw_id.starts_with("__start_") {
            flow.push_str(&format!("  {id}((\"●\"))\n"));
        } else if raw_id.starts_with("__end_") {
            flow.push_str(&format!("  {id}((\"◉\"))\n"));
        } else {
            let lbl = labels.get(raw_id).map_or(raw_id, String::as_str);
            flow.push_str(&format!("  {id}(\"{}\")\n", escape_flow_label(lbl)));
        }
        emitted.insert(raw_id.to_owned(), id.clone());
        id
    };
    for k in labels.keys() {
        emit_node(k, &mut flow);
    }
    for (from, to, lbl) in &edges {
        let a = emit_node(from, &mut flow);
        let b = emit_node(to, &mut flow);
        if lbl.is_empty() {
            flow.push_str(&format!("  {a} --> {b}\n"));
        } else {
            flow.push_str(&format!("  {a} -->|\"{}\"| {b}\n", escape_flow_label(lbl)));
        }
    }
    render_lowered(type_name, &flow, title, metrics)
}

/// Render `erDiagram` entities, attributes, and cardinality relations via flowchart LR.
fn render_er_diagram(lines: &[String], title: &str, metrics: &Metrics) -> DiagramResult {
    let mut entities: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rels: Vec<(String, String, String)> = Vec::new();
    let mut active_entity: Option<String> = None;

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(ent) = active_entity.clone() {
            if line == "}" {
                active_entity = None;
            } else {
                entities.entry(ent).or_default().push(line.to_owned());
            }
            continue;
        }
        if let Some(name) = line.strip_suffix('{') {
            let ent = name.trim().trim_matches('"');
            if !ent.is_empty() {
                entities.entry(ent.to_owned()).or_default();
                active_entity = Some(ent.to_owned());
            }
            continue;
        }
        // `A ||--o{ B : places`
        if let Some((left_part, label_part)) = line.split_once(':') {
            let tokens: Vec<&str> = left_part.split_whitespace().collect();
            if tokens.len() >= 3 {
                let lhs = tokens[0].trim_matches('"');
                let card = tokens[1];
                let rhs = tokens[2].trim_matches('"');
                let label = label_part.trim().trim_matches('"');
                entities.entry(lhs.to_owned()).or_default();
                entities.entry(rhs.to_owned()).or_default();
                let edge_lbl = if label.is_empty() {
                    card.to_owned()
                } else {
                    format!("{label} ({card})")
                };
                rels.push((lhs.to_owned(), rhs.to_owned(), edge_lbl));
            }
        }
    }

    let mut flow = String::new();
    flow.push_str("flowchart LR\n");
    let mut node_ids: HashMap<&str, String> = HashMap::with_capacity(entities.len());
    for (idx, (name, attrs)) in entities.iter().enumerate() {
        let id = safe_id(name, idx);
        node_ids.insert(name.as_str(), id.clone());
        let mut lbl = escape_flow_label(name);
        for a in attrs.iter().take(10) {
            lbl.push_str("<br/>");
            lbl.push_str(&escape_flow_label(a));
        }
        flow.push_str(&format!("  {id}[\"{lbl}\"]\n"));
    }
    for (idx, (a, b, lbl)) in rels.iter().enumerate() {
        let ia = node_ids
            .get(a.as_str())
            .cloned()
            .unwrap_or_else(|| safe_id(a, idx));
        let ib = node_ids
            .get(b.as_str())
            .cloned()
            .unwrap_or_else(|| safe_id(b, idx + 1000));
        flow.push_str(&format!(
            "  {ia} ---|\"{}\"| {ib}\n",
            escape_flow_label(lbl)
        ));
    }
    render_lowered("erDiagram", &flow, title, metrics)
}

/// The text of a mindmap node as Mermaid shows it: `id[Square]`, `id(Rounded)`, `id((Circle))`,
/// `id))Bang((`, `id)Cloud(`, `id{{Hexagon}}` → what is inside the brackets (a `"quoted"` or
/// `` "`markdown`" `` text unquoted), plain text as it is; a trailing `:::class` is dropped.
fn mindmap_label(text: &str) -> &str {
    const SHAPES: [(&str, &str); 6] = [
        ("((", "))"),
        ("))", "(("),
        ("{{", "}}"),
        ("(", ")"),
        (")", "("),
        ("[", "]"),
    ];
    let text = text.split_once(":::").map_or(text, |(t, _)| t).trim();
    let mut best: Option<(usize, &str)> = None;
    for (open, close) in SHAPES {
        let Some(at) = text.find(open) else {
            continue;
        };
        let start = at + open.len();
        if !text.ends_with(close) || start > text.len() - close.len() {
            continue;
        }
        // The earliest opener wins; at the same place, the longer one (listed first).
        if best.is_none_or(|(b, _)| at < b) {
            best = Some((at, &text[start..text.len() - close.len()]));
        }
    }
    let inner = best.map_or(text, |(_, inner)| inner).trim();
    let unquoted = inner
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(inner);
    unquoted
        .strip_prefix('`')
        .and_then(|t| t.strip_suffix('`'))
        .unwrap_or(unquoted)
        .trim()
}

/// Render `mindmap` indentation trees via flowchart LR.
fn render_mindmap(raw_source: &str, title: &str, metrics: &Metrics) -> DiagramResult {
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut nodes: Vec<(String, String)> = Vec::new();
    let mut edges: Vec<(String, String)> = Vec::new();
    let mut started = false;

    for raw in raw_source.lines().take(limits::MAX_NODES) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        if !started {
            if trimmed.starts_with("mindmap") {
                started = true;
            }
            continue;
        }
        let indent = raw
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        // `::icon(…)` decorates the node above it.
        if trimmed.starts_with("::icon(") {
            continue;
        }
        let clean = mindmap_label(trimmed);
        if clean.is_empty() {
            continue;
        }
        let id = format!("mm_{}", nodes.len() + 1);
        nodes.push((id.clone(), clean.to_owned()));
        while let Some((top_indent, _)) = stack.last() {
            if *top_indent >= indent {
                stack.pop();
            } else {
                break;
            }
        }
        if let Some((_, parent_id)) = stack.last() {
            edges.push((parent_id.clone(), id.clone()));
        }
        stack.push((indent, id));
    }

    let mut flow = String::new();
    flow.push_str("flowchart LR\n");
    for (idx, (id, lbl)) in nodes.iter().enumerate() {
        if idx == 0 {
            flow.push_str(&format!("  {id}((\"{}\"))\n", escape_flow_label(lbl)));
        } else {
            flow.push_str(&format!("  {id}(\"{}\")\n", escape_flow_label(lbl)));
        }
    }
    for (a, b) in &edges {
        flow.push_str(&format!("  {a} --- {b}\n"));
    }
    render_lowered("mindmap", &flow, title, metrics)
}

/// Render native `gantt` chart bars grouped by section.
fn render_gantt(lines: &[String], fm_title: &str, metrics: &Metrics) -> DiagramResult {
    let mut title = fm_title.to_owned();
    let mut current_section = String::new();
    let mut tasks: Vec<(String, String, String, usize)> = Vec::new();
    let mut section_idx = 0usize;

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("%%")
            || line.starts_with("dateFormat ")
            || line.starts_with("axisFormat ")
            || line.starts_with("excludes ")
            || line.starts_with("todayMarker ")
        {
            continue;
        }
        if let Some(t) = line.strip_prefix("title ") {
            title = t.trim().to_owned();
            continue;
        }
        if let Some(sec) = line.strip_prefix("section ") {
            current_section = sec.trim().to_owned();
            section_idx += 1;
            continue;
        }
        if let Some((label, meta)) = line.split_once(':') {
            tasks.push((
                current_section.clone(),
                label.trim().to_owned(),
                meta.trim().to_owned(),
                section_idx,
            ));
        }
    }

    let fs = metrics.font_size;
    let label_col = 200.0;
    let bar_area = 440.0;
    let pad = 20.0;
    let width = pad + label_col + bar_area + pad;
    let mut items = Vec::new();
    let mut y = add_title_if_any(&mut items, &title, width, fs);
    let row_h = 30.0;
    let total = tasks.len().max(1);
    let step_w = (bar_area * 0.65) / (total as f64);
    let bar_w = (bar_area * 0.35).max(80.0);

    let mut last_sec = String::new();
    for (idx, (sec, name, meta, sidx)) in tasks.iter().enumerate() {
        if !sec.is_empty() && *sec != last_sec {
            last_sec = sec.clone();
            push_rect(
                &mut items,
                RectF::new(pad, y, width - 2.0 * pad, 24.0),
                4.0,
                Role::ClusterFill,
                Role::ClusterStroke,
                1.0,
            );
            push_text(
                &mut items,
                RectF::new(pad + 8.0, y, width - 2.0 * pad - 16.0, 24.0),
                vec![sec.clone()],
                Align::Left,
                fs * 0.9,
                true,
                Role::ClusterText,
            );
            y += 28.0;
        }
        push_line(
            &mut items,
            PointF::new(pad, y + row_h),
            PointF::new(width - pad, y + row_h),
            Role::Grid,
            0.75,
            Dash::Solid,
        );
        push_text(
            &mut items,
            RectF::new(pad + 4.0, y, label_col - 12.0, row_h),
            vec![name.clone()],
            Align::Left,
            fs * 0.92,
            false,
            Role::NodeText,
        );
        let bx = pad + label_col + (idx as f64) * step_w;
        let clamped_w = bar_w.min((pad + label_col + bar_area) - bx).max(40.0);
        let bar_rect = RectF::new(bx, y + 5.0, clamped_w, row_h - 10.0);
        let role = series_role(*sidx as i32);
        push_rect(&mut items, bar_rect, 4.0, role, Role::NodeStroke, 1.0);
        if !meta.is_empty() {
            let short_meta = meta.split(',').next_back().unwrap_or(meta).trim();
            push_text(
                &mut items,
                RectF::new(bx + 6.0, y + 5.0, clamped_w - 12.0, row_h - 10.0),
                vec![short_meta.to_owned()],
                Align::HCenter,
                fs * 0.78,
                false,
                Role::SliceText,
            );
        }
        y += row_h + 2.0;
    }

    ok_scene(
        "gantt",
        Scene {
            size: SizeF::new(width, (y + pad).max(100.0)),
            items,
            title,
        },
    )
}

/// Render native `timeline` milestones & events.
fn render_timeline(lines: &[String], fm_title: &str, metrics: &Metrics) -> DiagramResult {
    let mut title = fm_title.to_owned();
    let mut cols: Vec<(String, Vec<String>)> = Vec::new();

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(t) = line.strip_prefix("title ") {
            title = t.trim().to_owned();
            continue;
        }
        if let Some(sec) = line.strip_prefix("section ") {
            cols.push((sec.trim().to_owned(), Vec::new()));
            continue;
        }
        if let Some(ev) = line.strip_prefix(':') {
            if let Some((_, events)) = cols.last_mut() {
                events.push(ev.trim().to_owned());
            }
            continue;
        }
        let parts: Vec<&str> = line
            .split(':')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if let Some((head, rest)) = parts.split_first() {
            cols.push((
                (*head).to_owned(),
                rest.iter().map(|s| (*s).to_owned()).collect(),
            ));
        }
    }

    let fs = metrics.font_size;
    let col_w = 156.0;
    let gap = 16.0;
    let pad = 20.0;
    let count = cols.len().max(1);
    let width = (pad * 2.0 + count as f64 * col_w + (count - 1) as f64 * gap).max(320.0);
    let mut items = Vec::new();
    let top_y = add_title_if_any(&mut items, &title, width, fs);
    let spine_y = top_y + 24.0;
    push_line(
        &mut items,
        PointF::new(pad, spine_y),
        PointF::new(width - pad, spine_y),
        Role::Line,
        2.0,
        Dash::Solid,
    );

    let mut max_y = spine_y + 40.0;
    for (idx, (period, events)) in cols.iter().enumerate() {
        let x = pad + idx as f64 * (col_w + gap);
        let header = RectF::new(x, top_y, col_w, 34.0);
        push_rect(
            &mut items,
            header,
            6.0,
            series_role(idx as i32),
            Role::NodeStroke,
            1.2,
        );
        push_text(
            &mut items,
            header,
            vec![period.clone()],
            Align::HCenter,
            fs * 0.92,
            true,
            Role::SliceText,
        );
        let mut cy = top_y + 46.0;
        for ev in events.iter().take(10) {
            let card = RectF::new(x, cy, col_w, 34.0);
            push_rect(&mut items, card, 5.0, Role::NodeFill, Role::NodeStroke, 1.0);
            push_text(
                &mut items,
                RectF::new(x + 6.0, cy, col_w - 12.0, 34.0),
                vec![ev.clone()],
                Align::HCenter,
                fs * 0.85,
                false,
                Role::NodeText,
            );
            cy += 42.0;
        }
        max_y = max_y.max(cy);
    }

    ok_scene(
        "timeline",
        Scene {
            size: SizeF::new(width, max_y + pad),
            items,
            title,
        },
    )
}

/// Render native `gitGraph` commit tracks and branches.
fn render_git_graph(lines: &[String], fm_title: &str, metrics: &Metrics) -> DiagramResult {
    let mut branches: Vec<String> = vec!["main".to_owned()];
    let mut current = 0usize;
    let mut commits: Vec<(usize, String, Option<usize>)> = Vec::new();

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("branch ") {
            let name = rest
                .split_whitespace()
                .next()
                .unwrap_or("branch")
                .to_owned();
            if let Some(idx) = branches.iter().position(|b| b == &name) {
                current = idx;
            } else {
                branches.push(name);
                current = branches.len() - 1;
            }
        } else if let Some(rest) = line
            .strip_prefix("checkout ")
            .or_else(|| line.strip_prefix("switch "))
        {
            let name = rest.split_whitespace().next().unwrap_or("main");
            if let Some(idx) = branches.iter().position(|b| b == name) {
                current = idx;
            }
        } else if let Some(rest) = line.strip_prefix("merge ") {
            let src_name = rest.split_whitespace().next().unwrap_or("");
            let src_idx = branches.iter().position(|b| b == src_name);
            commits.push((current, format!("merge {src_name}"), src_idx));
        } else if line.starts_with("commit") {
            let label = line
                .split("id:")
                .nth(1)
                .map(|s| {
                    s.trim()
                        .trim_matches('"')
                        .split('"')
                        .next()
                        .unwrap_or("")
                        .to_owned()
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("c{}", commits.len() + 1));
            commits.push((current, label, None));
        }
    }

    let fs = metrics.font_size;
    let pad = 24.0;
    let label_col = 110.0;
    let step_x = 76.0;
    let row_h = 44.0;
    let width = (pad * 2.0 + label_col + (commits.len().max(1) as f64) * step_x + 40.0).max(340.0);
    let mut items = Vec::new();
    let top_y = add_title_if_any(&mut items, fm_title, width, fs);

    for (bi, bname) in branches.iter().enumerate() {
        let y = top_y + bi as f64 * row_h + 18.0;
        let role = series_role(bi as i32);
        push_rect(
            &mut items,
            RectF::new(pad, y - 12.0, label_col - 14.0, 24.0),
            12.0,
            role,
            Role::NodeStroke,
            1.0,
        );
        push_text(
            &mut items,
            RectF::new(pad + 6.0, y - 12.0, label_col - 26.0, 24.0),
            vec![bname.clone()],
            Align::HCenter,
            fs * 0.82,
            true,
            Role::SliceText,
        );
        push_line(
            &mut items,
            PointF::new(pad + label_col, y),
            PointF::new(width - pad, y),
            role,
            2.2,
            Dash::Solid,
        );
    }

    let mut last_on_branch: HashMap<usize, PointF> = HashMap::new();
    for (ci, (bi, label, merged_from)) in commits.iter().enumerate() {
        let cx = pad + label_col + 24.0 + ci as f64 * step_x;
        let cy = top_y + *bi as f64 * row_h + 18.0;
        let pt = PointF::new(cx, cy);
        if let Some(src_b) = merged_from
            && let Some(prev) = last_on_branch.get(src_b)
        {
            push_line(
                &mut items,
                *prev,
                pt,
                series_role(*src_b as i32),
                1.8,
                Dash::Dashed,
            );
        }
        items.push(Item {
            kind: ItemKind::Path,
            path: circle_path(pt, 7.5),
            fill: Paint::role(series_role(*bi as i32)),
            stroke: Paint::role(Role::NodeStroke),
            stroke_width: 1.5,
            ..Item::default()
        });
        push_text(
            &mut items,
            RectF::new(cx - 34.0, cy + 10.0, 68.0, 18.0),
            vec![label.clone()],
            Align::HCenter,
            fs * 0.75,
            false,
            Role::NodeText,
        );
        last_on_branch.insert(*bi, pt);
    }

    let height = top_y + (branches.len().max(1) as f64) * row_h + pad + 16.0;
    ok_scene(
        "gitGraph",
        Scene {
            size: SizeF::new(width, height),
            items,
            title: fm_title.to_owned(),
        },
    )
}

/// Render native `journey` user-experience steps with satisfaction score bars (1–5).
fn render_journey(lines: &[String], fm_title: &str, metrics: &Metrics) -> DiagramResult {
    let mut title = fm_title.to_owned();
    let mut steps: Vec<(String, String, u8, String)> = Vec::new();
    let mut section = String::new();
    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(t) = line.strip_prefix("title ") {
            title = t.trim().to_owned();
        } else if let Some(s) = line.strip_prefix("section ") {
            section = s.trim().to_owned();
        } else {
            let parts: Vec<&str> = line.split(':').map(str::trim).collect();
            if parts.len() >= 2 {
                let score = parts[1].parse::<u8>().unwrap_or(3).clamp(1, 5);
                let actors = parts.get(2).copied().unwrap_or("").to_owned();
                steps.push((section.clone(), parts[0].to_owned(), score, actors));
            }
        }
    }

    let fs = metrics.font_size;
    let card_w = 148.0;
    let gap = 14.0;
    let pad = 20.0;
    let width = (pad * 2.0 + steps.len().max(1) as f64 * (card_w + gap)).max(340.0);
    let mut items = Vec::new();
    let top_y = add_title_if_any(&mut items, &title, width, fs);
    let track_h = 120.0;

    for (idx, (sec, label, score, actors)) in steps.iter().enumerate() {
        let x = pad + idx as f64 * (card_w + gap);
        let y_score = top_y + track_h - (f64::from(*score) / 5.0) * (track_h - 36.0);
        let card = RectF::new(x, y_score, card_w, 54.0);
        push_rect(
            &mut items,
            card,
            6.0,
            Role::NodeFill,
            series_role(idx as i32),
            1.6,
        );
        let mut text_lines = vec![format!("{label} ({score}/5)")];
        if !sec.is_empty() {
            text_lines.push(sec.clone());
        } else if !actors.is_empty() {
            text_lines.push(actors.clone());
        }
        push_text(
            &mut items,
            RectF::new(x + 6.0, y_score + 4.0, card_w - 12.0, 46.0),
            text_lines,
            Align::HCenter,
            fs * 0.82,
            false,
            Role::NodeText,
        );
    }

    ok_scene(
        "journey",
        Scene {
            size: SizeF::new(width, top_y + track_h + 76.0),
            items,
            title,
        },
    )
}

/// Render native `quadrantChart` (4 quadrants + labeled XY points in `[0, 1] x [0, 1]`).
fn render_quadrant(lines: &[String], fm_title: &str, metrics: &Metrics) -> DiagramResult {
    let mut title = fm_title.to_owned();
    let mut x_axis = String::new();
    let mut y_axis = String::new();
    let mut quads = [String::new(), String::new(), String::new(), String::new()];
    let mut points: Vec<(String, f64, f64)> = Vec::new();

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(t) = line.strip_prefix("title ") {
            title = t.trim().to_owned();
        } else if let Some(x) = line.strip_prefix("x-axis ") {
            x_axis = x.trim().to_owned();
        } else if let Some(y) = line.strip_prefix("y-axis ") {
            y_axis = y.trim().to_owned();
        } else if let Some(q) = line.strip_prefix("quadrant-1 ") {
            quads[0] = q.trim().to_owned();
        } else if let Some(q) = line.strip_prefix("quadrant-2 ") {
            quads[1] = q.trim().to_owned();
        } else if let Some(q) = line.strip_prefix("quadrant-3 ") {
            quads[2] = q.trim().to_owned();
        } else if let Some(q) = line.strip_prefix("quadrant-4 ") {
            quads[3] = q.trim().to_owned();
        } else if let Some((name, coords)) = line.split_once(':') {
            let clean = coords.trim().trim_matches(|c| c == '[' || c == ']');
            if let Some((xs, ys)) = clean.split_once(',')
                && let (Ok(x), Ok(y)) = (xs.trim().parse::<f64>(), ys.trim().parse::<f64>())
                && x.is_finite()
                && y.is_finite()
            {
                points.push((name.trim().to_owned(), x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
            }
        }
    }

    let fs = metrics.font_size;
    let width = 520.0;
    let mut items = Vec::new();
    let top_y = add_title_if_any(&mut items, &title, width, fs);
    let box_r = RectF::new(56.0, top_y, 420.0, 320.0);
    let hw = box_r.width / 2.0;
    let hh = box_r.height / 2.0;
    push_rect(
        &mut items,
        box_r,
        6.0,
        Role::ClusterFill,
        Role::NodeStroke,
        1.4,
    );
    push_line(
        &mut items,
        PointF::new(box_r.left() + hw, box_r.top()),
        PointF::new(box_r.left() + hw, box_r.bottom()),
        Role::Grid,
        1.2,
        Dash::Dashed,
    );
    push_line(
        &mut items,
        PointF::new(box_r.left(), box_r.top() + hh),
        PointF::new(box_r.right(), box_r.top() + hh),
        Role::Grid,
        1.2,
        Dash::Dashed,
    );
    let q_rects = [
        RectF::new(box_r.left() + hw + 8.0, box_r.top() + 6.0, hw - 16.0, 22.0),
        RectF::new(box_r.left() + 8.0, box_r.top() + 6.0, hw - 16.0, 22.0),
        RectF::new(box_r.left() + 8.0, box_r.top() + hh + 6.0, hw - 16.0, 22.0),
        RectF::new(
            box_r.left() + hw + 8.0,
            box_r.top() + hh + 6.0,
            hw - 16.0,
            22.0,
        ),
    ];
    for (q, qr) in quads.iter().zip(q_rects) {
        if !q.is_empty() {
            push_text(
                &mut items,
                qr,
                vec![q.clone()],
                Align::HCenter,
                fs * 0.8,
                true,
                Role::ClusterText,
            );
        }
    }
    for (idx, (label, px, py)) in points.iter().enumerate() {
        let cx = box_r.left() + px * box_r.width;
        let cy = box_r.bottom() - py * box_r.height;
        items.push(Item {
            kind: ItemKind::Path,
            path: circle_path(PointF::new(cx, cy), 6.0),
            fill: Paint::role(series_role(idx as i32)),
            stroke: Paint::role(Role::NodeStroke),
            stroke_width: 1.2,
            ..Item::default()
        });
        push_text(
            &mut items,
            RectF::new(cx - 50.0, cy + 8.0, 100.0, 18.0),
            vec![label.clone()],
            Align::HCenter,
            fs * 0.78,
            false,
            Role::NodeText,
        );
    }
    if !x_axis.is_empty() {
        push_text(
            &mut items,
            RectF::new(box_r.left(), box_r.bottom() + 8.0, box_r.width, 20.0),
            vec![x_axis],
            Align::HCenter,
            fs * 0.82,
            false,
            Role::LegendText,
        );
    }
    if !y_axis.is_empty() {
        push_text(
            &mut items,
            RectF::new(4.0, box_r.top() + hh - 10.0, 48.0, 20.0),
            vec![y_axis],
            Align::HCenter,
            fs * 0.75,
            false,
            Role::LegendText,
        );
    }
    ok_scene(
        "quadrantChart",
        Scene {
            size: SizeF::new(width, box_r.bottom() + 36.0),
            items,
            title,
        },
    )
}

/// Render native `xychart-beta` bar & line series.
fn render_xychart(
    type_name: &str,
    lines: &[String],
    fm_title: &str,
    metrics: &Metrics,
) -> DiagramResult {
    let mut title = fm_title.to_owned();
    let mut x_labels: Vec<String> = Vec::new();
    let mut bars: Vec<Vec<f64>> = Vec::new();
    let mut line_series: Vec<Vec<f64>> = Vec::new();

    let parse_nums = |raw: &str| -> Vec<f64> {
        let inner = raw
            .split_once('[')
            .and_then(|(_, r)| r.rsplit_once(']').map(|(m, _)| m))
            .unwrap_or("");
        inner
            .split(',')
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect()
    };

    for raw in lines.iter().skip(1).take(limits::MAX_STATEMENTS) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if let Some(t) = line.strip_prefix("title ") {
            title = t.trim().trim_matches('"').to_owned();
        } else if line.starts_with("x-axis ")
            && let Some((_, rest)) = line.split_once('[')
            && let Some((inner, _)) = rest.rsplit_once(']')
        {
            x_labels = inner
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_owned())
                .filter(|s| !s.is_empty())
                .collect();
        } else if line.starts_with("bar ") {
            bars.push(parse_nums(line));
        } else if line.starts_with("line ") {
            line_series.push(parse_nums(line));
        }
    }

    let max_val = bars
        .iter()
        .chain(line_series.iter())
        .flatten()
        .copied()
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let count = x_labels
        .len()
        .max(bars.iter().map(Vec::len).max().unwrap_or(0))
        .max(line_series.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);

    let fs = metrics.font_size;
    let width = 540.0;
    let mut items = Vec::new();
    let top_y = add_title_if_any(&mut items, &title, width, fs);
    let plot = RectF::new(48.0, top_y, 464.0, 220.0);
    push_rect(&mut items, plot, 4.0, Role::ClusterFill, Role::Grid, 1.0);

    let slot_w = plot.width / count as f64;
    for (si, series) in bars.iter().enumerate() {
        let role = series_role(si as i32);
        for (i, &v) in series.iter().enumerate() {
            let h = ((v.max(0.0) / max_val) * (plot.height - 16.0)).max(2.0);
            let bw = (slot_w * 0.56).clamp(10.0, 44.0);
            let bx = plot.left() + i as f64 * slot_w + (slot_w - bw) / 2.0;
            let by = plot.bottom() - h;
            push_rect(
                &mut items,
                RectF::new(bx, by, bw, h),
                3.0,
                role,
                Role::NodeStroke,
                1.0,
            );
        }
    }
    for (si, series) in line_series.iter().enumerate() {
        let role = series_role((bars.len() + si) as i32);
        let mut pts = Vec::new();
        for (i, &v) in series.iter().enumerate() {
            let px = plot.left() + (i as f64 + 0.5) * slot_w;
            let py = plot.bottom() - (v.max(0.0) / max_val) * (plot.height - 16.0);
            pts.push(PointF::new(px, py));
        }
        for pair in pts.windows(2) {
            push_line(&mut items, pair[0], pair[1], role, 2.2, Dash::Solid);
        }
        for p in pts {
            items.push(Item {
                kind: ItemKind::Path,
                path: circle_path(p, 4.0),
                fill: Paint::role(role),
                stroke: Paint::role(Role::NodeStroke),
                stroke_width: 1.0,
                ..Item::default()
            });
        }
    }
    for (i, lbl) in x_labels.iter().enumerate() {
        push_text(
            &mut items,
            RectF::new(
                plot.left() + i as f64 * slot_w,
                plot.bottom() + 6.0,
                slot_w,
                20.0,
            ),
            vec![lbl.clone()],
            Align::HCenter,
            fs * 0.8,
            false,
            Role::LegendText,
        );
    }

    ok_scene(
        type_name,
        Scene {
            size: SizeF::new(width, plot.bottom() + 36.0),
            items,
            title,
        },
    )
}

/// Render native `kanban` board columns & cards.
fn render_kanban(raw_source: &str, fm_title: &str, metrics: &Metrics) -> DiagramResult {
    let mut columns: Vec<(String, Vec<String>)> = Vec::new();
    let mut started = false;
    let mut col_indent: Option<usize> = None;

    for raw in raw_source.lines().take(limits::MAX_NODES) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        if !started {
            if trimmed.starts_with("kanban") {
                started = true;
            }
            continue;
        }
        let indent = raw
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let clean = trimmed
            .split_once('[')
            .and_then(|(_, r)| r.rsplit_once(']').map(|(m, _)| m))
            .unwrap_or(trimmed)
            .trim();
        if clean.is_empty() {
            continue;
        }
        let base_indent = *col_indent.get_or_insert(indent);
        if indent <= base_indent || columns.is_empty() {
            columns.push((clean.to_owned(), Vec::new()));
        } else if let Some((_, cards)) = columns.last_mut() {
            cards.push(clean.to_owned());
        }
    }

    let fs = metrics.font_size;
    let col_w = 172.0;
    let gap = 14.0;
    let pad = 18.0;
    let count = columns.len().max(1);
    let width = (pad * 2.0 + count as f64 * col_w + (count - 1) as f64 * gap).max(320.0);
    let mut items = Vec::new();
    let top_y = add_title_if_any(&mut items, fm_title, width, fs);
    let max_cards = columns.iter().map(|(_, c)| c.len()).max().unwrap_or(0);
    let col_h = (52.0 + max_cards as f64 * 46.0 + 16.0).max(110.0);

    for (idx, (col_name, cards)) in columns.iter().enumerate() {
        let x = pad + idx as f64 * (col_w + gap);
        push_rect(
            &mut items,
            RectF::new(x, top_y, col_w, col_h),
            8.0,
            Role::ClusterFill,
            Role::ClusterStroke,
            1.2,
        );
        push_text(
            &mut items,
            RectF::new(x + 8.0, top_y + 8.0, col_w - 16.0, 26.0),
            vec![col_name.clone()],
            Align::HCenter,
            fs * 0.95,
            true,
            Role::ClusterText,
        );
        for (ci, card) in cards.iter().enumerate() {
            let cy = top_y + 42.0 + ci as f64 * 46.0;
            push_rect(
                &mut items,
                RectF::new(x + 10.0, cy, col_w - 20.0, 38.0),
                6.0,
                Role::NodeFill,
                series_role(idx as i32),
                1.2,
            );
            push_text(
                &mut items,
                RectF::new(x + 16.0, cy + 4.0, col_w - 32.0, 30.0),
                vec![card.clone()],
                Align::Left,
                fs * 0.84,
                false,
                Role::NodeText,
            );
        }
    }

    ok_scene(
        "kanban",
        Scene {
            size: SizeF::new(width, top_y + col_h + pad),
            items,
            title: fm_title.to_owned(),
        },
    )
}

/// Extended Mermaid renderer supporting flowchart/sequence/pie (delegating to [`render`]) plus
/// `classDiagram`, `stateDiagram`/`stateDiagram-v2`, `erDiagram`, `mindmap`, `gantt`, `timeline`,
/// `gitGraph`, `journey`, `quadrantChart`, `xychart-beta`, and `kanban`.
pub fn render_extended(source: &str, metrics: &Metrics) -> DiagramResult {
    let base = render(source, metrics);
    if base.kind != Kind::Unsupported {
        return base;
    }

    let mut fm_title = String::new();
    let stmts = common::statements(source, false, Some(&mut fm_title));
    let lines: Vec<String> = stmts.into_iter().map(|s| s.text).collect();
    if lines.is_empty() {
        return base;
    }

    let res = match base.type_name.as_str() {
        "classDiagram" | "classDiagram-v2" => {
            render_class_diagram(&base.type_name, &lines, &fm_title, metrics)
        }
        "stateDiagram" | "stateDiagram-v2" => {
            render_state_diagram(&base.type_name, &lines, &fm_title, metrics)
        }
        "erDiagram" => render_er_diagram(&lines, &fm_title, metrics),
        "mindmap" => render_mindmap(source, &fm_title, metrics),
        "gantt" => render_gantt(&lines, &fm_title, metrics),
        "timeline" => render_timeline(&lines, &fm_title, metrics),
        "gitGraph" => render_git_graph(&lines, &fm_title, metrics),
        "journey" => render_journey(&lines, &fm_title, metrics),
        "quadrantChart" => render_quadrant(&lines, &fm_title, metrics),
        "xychart-beta" | "xychart" => render_xychart(&base.type_name, &lines, &fm_title, metrics),
        "kanban" => render_kanban(source, &fm_title, metrics),
        _ => return base,
    };
    bounded(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{approximate_metrics, light_palette, svg};

    #[test]
    fn renders_all_extended_obsidian_mermaid_types() {
        let metrics = approximate_metrics(14.0);
        let pal = light_palette();
        let cases = [
            (
                "classDiagram",
                "classDiagram\n  class Note {\n    +title: string\n  }\n  Note <|-- DailyNote : extends",
            ),
            (
                "stateDiagram-v2",
                "stateDiagram-v2\n  [*] --> Draft\n  Draft --> Published : review",
            ),
            (
                "erDiagram",
                "erDiagram\n  VAULT ||--o{ NOTE : contains\n  NOTE {\n    string path PK\n  }",
            ),
            (
                "mindmap",
                "mindmap\n  root((Brulion))\n    Obsidian\n      Canvas\n      Bases",
            ),
            (
                "gantt",
                "gantt\n  title Plan\n  section Faza 1\n  Import :a1, 2026-12-01, 5d\n  Canvas :after a1, 3d",
            ),
            (
                "timeline",
                "timeline\n  title Historia\n  2025 : Bases : Web Viewer\n  2026 : CLI",
            ),
            (
                "gitGraph",
                "gitGraph\n  commit id: \"init\"\n  branch feat\n  commit id: \"obsidian\"\n  checkout main\n  merge feat",
            ),
            (
                "journey",
                "journey\n  title Migracja\n  section Import\n  Wczytaj vault: 5: User",
            ),
            (
                "quadrantChart",
                "quadrantChart\n  title Priorytety\n  x-axis Mały --> Duży\n  y-axis Niski --> Wysoki\n  quadrant-1 Teraz\n  Import: [0.8, 0.9]",
            ),
            (
                "xychart-beta",
                "xychart-beta\n  title Postęp\n  x-axis [W1, W2, W3]\n  bar [10, 25, 40]\n  line [12, 28, 45]",
            ),
            (
                "kanban",
                "kanban\n  Do zrobienia\n    Import\n  Gotowe\n    Canvas",
            ),
        ];
        for (expected, src) in cases {
            let res = render_extended(src, &metrics);
            assert!(res.ok(), "{expected} failed: {:?}", res.error);
            assert_eq!(res.type_name, expected);
            let out = svg::to_svg(&res.scene, &pal, None, &svg::SvgOptions::default());
            assert!(out.contains("<svg"), "{expected} missing svg");
        }
    }

    #[test]
    fn safe_id_avoids_non_ascii_and_digit_collisions() {
        let lodz = safe_id("Łódź", 0);
        let zolc = safe_id("Żółć", 0);
        let pl = safe_id("Ąćęłńóśźż", 0);
        let dot_i = safe_id("İstanbul", 0);
        let sharp_s = safe_id("Straße", 0);
        assert_ne!(lodz, zolc);
        assert_ne!(lodz, pl);
        assert_ne!(dot_i, sharp_s);
        // Same input produces identical ID regardless of fallback index (non-empty).
        assert_eq!(safe_id("1Class", 0), safe_id("1Class", 1000));
        assert_eq!(safe_id("Łódź", 0), safe_id("Łódź", 999));
        assert_ne!(safe_id("1Class", 0), safe_id("n_1Class", 0));
    }

    #[test]
    fn class_and_er_diagrams_preserve_polish_and_digit_leading_nodes() {
        let metrics = approximate_metrics(14.0);
        let pal = light_palette();

        let class_src = "classDiagram\n  class Łódź {\n    +nazwa: string\n  }\n  class Żółć {\n    +kod: int\n  }\n  Łódź --> Żółć : łączy";
        let res = render_extended(class_src, &metrics);
        assert!(res.ok(), "classDiagram Polish failed: {:?}", res.error);
        let out = svg::to_svg(&res.scene, &pal, None, &svg::SvgOptions::default());
        assert!(out.contains("Łódź"));
        assert!(out.contains("Żółć"));
        assert!(out.contains("łączy"));

        let digit_class_src = "classDiagram\n  class 1Model {\n    +id: int\n  }\n  class 2View {\n    +title: string\n  }\n  1Model --> 2View : renders";
        let res = render_extended(digit_class_src, &metrics);
        assert!(res.ok(), "classDiagram digit failed: {:?}", res.error);
        let out = svg::to_svg(&res.scene, &pal, None, &svg::SvgOptions::default());
        // Must have exactly one label for 1Model and one for 2View (edges reuse node IDs, not orphan duplicates).
        assert_eq!(out.matches("1Model").count(), 1, "svg: {out}");
        assert_eq!(out.matches("2View").count(), 1, "svg: {out}");

        let er_src = "erDiagram\n  ŁÓDŹ ||--o{ ŻÓŁĆ : zawiera\n  1_USER ||--o{ 2_ORDER : places\n  1_USER {\n    int id PK\n  }";
        let res = render_extended(er_src, &metrics);
        assert!(res.ok(), "erDiagram failed: {:?}", res.error);
        let out = svg::to_svg(&res.scene, &pal, None, &svg::SvgOptions::default());
        assert!(out.contains("ŁÓDŹ"));
        assert!(out.contains("ŻÓŁĆ"));
        assert_eq!(out.matches("1_USER").count(), 1, "svg: {out}");
        assert_eq!(out.matches("2_ORDER").count(), 1, "svg: {out}");
    }
}
