//! Commands exposed by the flashcards plugin (`palette = false`, matching `brulion-cli card`
//! and the app's badge): `count`, `list`, `due`, `show`, `grade`, `undo`, `notes`,
//! `review-note`, `schedule-note`, `stats`, `schedule`, `occlusion`.

use std::collections::HashMap;

use brulion_plugin_sdk::{Map, Value, brulion, json};

use crate::fsrs::{
    Memory, fnv1a32, fuzz_range, js_round, mulberry32, osr_schedule, review, value_to_f64,
};
use crate::i18n::{
    STATE_KEYS, UI_DE, UI_EN, UI_PL, UiStrings, WRITTEN_EN, date_of, days_text, fmt_d, fmt_s,
    fmt_ss, fold, minutes_of, month_of, now_minutes, plural_form, stamp_of, ui,
};
use crate::occlusion::{Mask, with_masks};
use crate::parser::{Card, Line, NoteRow, split_content_lines, to_iso};
use crate::settings::{
    Settings, at_of, flag_setting, grade_of, language_of, number_param, settings_of,
};
use crate::storage::{
    NoteImage, SdkUndoHost, Step, Store, UndoHost, compute_log_stats, counts_of,
    decks_with_counts_opt, grade_card, in_deck, note_counts, note_queue, note_review, queue_of,
    queue_of_opt, remaining_after_grade, resolve_card_ref, resolve_state_ref, stats_of,
    tracked_item_of, undo_steps_with_host, write_note_state,
};
use crate::tracked::{Review as TrackedReview, utc_ms_of_iso};

const MAX_UNDO_STEPS: usize = 256;
const MAX_PROPS_PER_STEP: usize = 64;
const MAX_LINE_INDEX: f64 = 10_000_000.0;

fn ui_for(args: &Map<String, Value>) -> &'static UiStrings {
    match language_of(args) {
        Some("pl") => &UI_PL,
        Some("de") => &UI_DE,
        Some("en") => &UI_EN,
        _ => ui(),
    }
}

fn interval_text_for(minutes: i64, strings: &UiStrings) -> String {
    let u = &strings.units;
    let mins = minutes as f64;
    if mins < 60.0 {
        let n = (mins + 0.5).floor().max(1.0) as i64;
        return fmt_d(plural_form(n, u.minutes), n);
    }
    if mins < 1440.0 {
        let n = (mins / 60.0 + 0.5).floor() as i64;
        return fmt_d(plural_form(n, u.hours), n);
    }
    let days = (mins / 1440.0 + 0.5).floor() as i64;
    if days < 31 {
        return fmt_d(plural_form(days, u.days), days);
    }
    if days < 365 {
        let months = (days as f64 / 30.0 * 10.0 + 0.5).floor() / 10.0;
        let shown = brulion::format_number(months, Some(1)).unwrap_or_else(|_| format!("{months}"));
        let form_n = if months == months.floor() {
            months as i64
        } else {
            5
        };
        return fmt_s(plural_form(form_n, u.months), &shown);
    }
    let years = (days as f64 / 365.0 * 10.0 + 0.5).floor() / 10.0;
    let shown = brulion::format_number(years, Some(1)).unwrap_or_else(|_| format!("{years}"));
    let form_n = if years == years.floor() {
        years as i64
    } else {
        2
    };
    fmt_s(plural_form(form_n, u.years), &shown)
}

fn round4(x: f64) -> f64 {
    (x * 10000.0 + 0.5).floor() / 10000.0
}

fn memory_json(st: &Settings, m: &Memory, now: i64) -> Value {
    let mut o = Map::new();
    o.insert("state".into(), json!(STATE_KEYS[m.state as usize]));
    o.insert("reps".into(), json!(m.reps));
    o.insert("lapses".into(), json!(m.lapses));
    if m.state != 0 {
        o.insert("due".into(), json!(stamp_of(m.due)));
        o.insert("interval".into(), json!(m.ivl));
        o.insert("stability".into(), json!(round4(m.s)));
        o.insert("difficulty".into(), json!(round4(m.d)));
        if let Some(last) = m.last {
            o.insert("lastReview".into(), json!(stamp_of(last)));
            let elapsed = (now - last).div_euclid(1440).max(0) as f64;
            let r = st.weights.retrievability(elapsed, m.s);
            o.insert("retrievability".into(), json!(round4(r)));
        }
        o.insert("step".into(), json!(m.step));
    }
    Value::Object(o)
}

fn card_json(st: &Settings, c: &Card, state_ref: &str, now: i64) -> Map<String, Value> {
    let mut o = Map::new();
    o.insert("id".into(), json!(&*c.id));
    o.insert("kind".into(), json!(c.kind));
    o.insert("sibling".into(), json!(c.sibling));
    o.insert("siblings".into(), json!(c.siblings));
    o.insert("page".into(), json!(&*c.page));
    o.insert("path".into(), json!(&*c.path));
    o.insert("line".into(), json!(c.line));
    o.insert("decks".into(), json!(&*c.decks));
    o.insert("folder".into(), json!(&*c.folder));
    o.insert("question".into(), json!(c.question));
    o.insert("answer".into(), json!(c.answer));
    o.insert("context".into(), json!(&*c.context));
    o.insert("ref".into(), json!(state_ref));
    o.insert("memory".into(), memory_json(st, &c.memory, now));
    if let Some(occ) = c.occlusion.as_deref() {
        o.insert(
            "occlusion".into(),
            json!({
                "image": occ.image,
                "imageLine": occ.image_line,
                "group": occ.group,
                "caption": occ.caption,
                "masks": occ.masks.iter().map(mask_json).collect::<Vec<_>>(),
            }),
        );
    }
    o
}

fn interval_previews_of(
    st: &Settings,
    c: &Card,
    now: i64,
    strings: &UiStrings,
) -> ([i64; 4], [i64; 4], [String; 4], Value) {
    let mut days = [0i64; 4];
    let mut mins = [0i64; 4];
    let mut texts: [String; 4] = Default::default();
    let mut next = Map::new();
    for g in 1..=4i32 {
        let after = review(st, &c.memory, g, now, &c.id);
        let minutes = (after.due - now).max(0);
        let ivl_days = after.ivl.max(0);
        let label = interval_text_for(minutes, strings);
        let idx = (g - 1) as usize;
        days[idx] = ivl_days;
        mins[idx] = minutes;
        texts[idx] = label.clone();
        next.insert(
            WRITTEN_EN.grades[idx].to_string(),
            json!({
                "due": stamp_of(after.due),
                "minutes": minutes,
                "days": ivl_days,
                "interval": label,
            }),
        );
    }
    (days, mins, texts, Value::Object(next))
}

fn note_image_json(img: &NoteImage) -> Value {
    json!({
        "page": img.page,
        "path": img.path,
        "image": img.image,
        "imageLine": img.image_line,
        "masks": img.masks.iter().map(mask_json).collect::<Vec<_>>(),
    })
}

fn mask_json(m: &Mask) -> Value {
    json!({
        "group": m.group,
        "x": m.x,
        "y": m.y,
        "width": m.width,
        "height": m.height,
        "label": m.label,
        "hint": m.hint,
    })
}

fn mask_of_json(v: &Value) -> Option<Mask> {
    if !v.is_object() {
        return None;
    }
    let n = |k: &str| {
        let x = v.get(k).and_then(value_to_f64)?;
        if !x.is_finite() || x < 0.0 || x > (u32::MAX as f64) {
            return None;
        }
        Some(x.round() as u32)
    };
    let t = |k: &str| match v.get(k) {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    Some(Mask {
        group: n("group")?,
        x: n("x")?,
        y: n("y")?,
        width: n("width")?,
        height: n("height")?,
        label: t("label")?,
        hint: t("hint")?,
    })
}

fn parse_nonneg_int(
    args: &Map<String, Value>,
    key: &str,
    min: f64,
) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let Some(x) = value_to_f64(v) else {
                return Err(format!("{key} must be an integer"));
            };
            if !x.is_finite() || x != x.floor() || x < min || x > MAX_LINE_INDEX {
                return Err(format!("{key} out of range"));
            }
            Ok(Some(x as usize))
        }
    }
}

/// Resolves either 1-based `line` (legacy CLI) or 0-based `imageLine` (`flashcards.saveOcclusion`)
/// to a 0-based line index, explicitly rejecting conflicting values when both are given.
fn resolve_occlusion_line(args: &Map<String, Value>) -> Result<usize, String> {
    let line_1 = parse_nonneg_int(args, "line", 1.0)?;
    let image_line_0 = parse_nonneg_int(args, "imageLine", 0.0)?;
    match (line_1, image_line_0) {
        (Some(l), Some(il)) => {
            if l - 1 != il {
                return Err("line (1-based) and imageLine (0-based) conflict".to_string());
            }
            Ok(il)
        }
        (Some(l), None) => Ok(l - 1),
        (None, Some(il)) => Ok(il),
        (None, None) => Err("masks, line or imageLine".to_string()),
    }
}

fn parse_occlusion_masks(args: &Map<String, Value>) -> Result<Vec<Mask>, String> {
    match args.get("masks") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(mask_of_json)
            .collect::<Option<Vec<Mask>>>()
            .ok_or_else(|| "invalid mask entry".to_string()),
        Some(_) => Err("masks must be an array".to_string()),
    }
}

/// `card occlusion`: replaces the masks of the picture on `line` (1-based) or `imageLine`
/// (0-based) of `page` with `masks` (objects of `group`, `x`, `y`, `width`, `height` in hundredths
/// of a per cent, `label`, `hint`), the rest of the note byte for byte
/// (`docs/SYNTAX.md` §15 "Picture occlusion cards").
pub fn cmd_occlusion(args: &Map<String, Value>) -> Result<Value, String> {
    let page = str_or_display(args.get("page"));
    let image = str_or_display(args.get("image"));
    if page.is_empty() || page.contains('\0') {
        return Ok(json!({"error": "bad_argument", "message": "page"}));
    }
    let image_line = match resolve_occlusion_line(args) {
        Ok(il) => il,
        Err(msg) => return Ok(json!({"error": "bad_argument", "message": msg})),
    };
    let masks = match parse_occlusion_masks(args) {
        Ok(m) => m,
        Err(msg) => return Ok(json!({"error": "bad_argument", "message": msg})),
    };
    let Some(text) = brulion::read(&page)? else {
        return Ok(json!({"error": "page_not_found", "message": page}));
    };
    let next = match with_masks(&text, image_line, &image, &masks) {
        Ok(t) => t,
        Err(e) => return Ok(json!({"error": "stale", "message": e})),
    };
    let changed = next != text;
    if changed {
        brulion::write(&page, &next)?;
    }
    Ok(json!({
        "page": page,
        "line": image_line + 1,
        "imageLine": image_line,
        "masks": masks.len(),
        "changed": changed,
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UndoEntry {
    File(Step),
    Tracked(String),
}

fn is_mdenc_path(s: &str) -> bool {
    s.trim().to_ascii_lowercase().ends_with(".mdenc")
}

fn has_parent_traversal(path: &str) -> bool {
    path.split(['/', '\\']).any(|seg| seg == "..")
}

fn is_safe_write_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !path.contains(':')
        && !has_parent_traversal(path)
        && !is_mdenc_path(path)
}

fn is_safe_ref(reference: &str) -> bool {
    if reference.is_empty()
        || reference.contains('\0')
        || reference.starts_with('/')
        || reference.starts_with('\\')
    {
        return false;
    }
    if has_parent_traversal(reference) || is_mdenc_path(reference) {
        return false;
    }
    if let Some((prefix, _)) = reference.split_once(':')
        && (has_parent_traversal(prefix) || is_mdenc_path(prefix))
    {
        return false;
    }
    true
}

fn step_to_json(step: &Step) -> Value {
    match step {
        Step::Line { r#ref, text } => json!({
            "kind": "line",
            "ref": r#ref,
            "text": text,
        }),
        Step::Remove { r#ref } => json!({
            "kind": "remove",
            "ref": r#ref,
        }),
        Step::Props { r#ref, props } => json!({
            "kind": "props",
            "ref": r#ref,
            "props": props,
        }),
        Step::Write { r#ref, text } => json!({
            "kind": "write",
            "ref": r#ref,
            "text": text,
        }),
    }
}

fn decode_undo_entry(v: &Value) -> Result<UndoEntry, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "undo step must be an object".to_string())?;
    let kind = obj
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| "undo step missing kind".to_string())?;
    match kind {
        "line" => {
            let r = obj
                .get("ref")
                .and_then(Value::as_str)
                .ok_or_else(|| "line step missing ref".to_string())?;
            if !is_safe_ref(r) {
                return Err("line step has invalid ref".to_string());
            }
            let text = obj
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "line step missing text".to_string())?;
            if text.contains('\0') {
                return Err("line step text contains NUL".to_string());
            }
            Ok(UndoEntry::File(Step::Line {
                r#ref: r.to_string(),
                text: text.to_string(),
            }))
        }
        "remove" => {
            let r = obj
                .get("ref")
                .and_then(Value::as_str)
                .ok_or_else(|| "remove step missing ref".to_string())?;
            if !is_safe_ref(r) {
                return Err("remove step has invalid ref".to_string());
            }
            Ok(UndoEntry::File(Step::Remove {
                r#ref: r.to_string(),
            }))
        }
        "props" => {
            let r = obj
                .get("ref")
                .and_then(Value::as_str)
                .ok_or_else(|| "props step missing ref".to_string())?;
            if !is_safe_ref(r) {
                return Err("props step has invalid ref".to_string());
            }
            let arr = obj
                .get("props")
                .and_then(Value::as_array)
                .ok_or_else(|| "props step missing props array".to_string())?;
            if arr.len() > MAX_PROPS_PER_STEP {
                return Err("props step exceeds maximum properties".to_string());
            }
            let mut props = Vec::with_capacity(arr.len());
            for pair in arr {
                let items = pair
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or_else(|| "props entry must be a [key, value] pair".to_string())?;
                let k = items[0]
                    .as_str()
                    .filter(|s| !s.is_empty() && !s.contains(['\0', '\r', '\n']))
                    .ok_or_else(|| {
                        "props key must be a non-empty single-line string".to_string()
                    })?;
                let val = items[1]
                    .as_str()
                    .filter(|s| !s.contains('\0'))
                    .ok_or_else(|| "props value must be a string".to_string())?;
                props.push((k.to_string(), val.to_string()));
            }
            Ok(UndoEntry::File(Step::Props {
                r#ref: r.to_string(),
                props,
            }))
        }
        "write" => {
            let r = obj
                .get("ref")
                .and_then(Value::as_str)
                .ok_or_else(|| "write step missing ref".to_string())?;
            if !is_safe_write_path(r) {
                return Err("write step has invalid path".to_string());
            }
            let text = obj
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "write step missing text".to_string())?;
            if text.contains('\0') {
                return Err("write step text contains NUL".to_string());
            }
            Ok(UndoEntry::File(Step::Write {
                r#ref: r.to_string(),
                text: text.to_string(),
            }))
        }
        "tracked" => {
            let tracked = obj
                .get("trackedFiles")
                .and_then(Value::as_str)
                .ok_or_else(|| "tracked step missing trackedFiles string".to_string())?;
            if tracked.contains('\0') {
                return Err("trackedFiles contains NUL".to_string());
            }
            Ok(UndoEntry::Tracked(tracked.to_string()))
        }
        _ => Err(format!("unknown undo step kind: {kind}")),
    }
}

fn decode_undo_entries(args: &Map<String, Value>) -> Result<(Vec<Step>, Option<String>), String> {
    let arr = args
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| "steps must be an array".to_string())?;
    if arr.len() > MAX_UNDO_STEPS {
        return Err(format!("steps exceeds maximum length ({MAX_UNDO_STEPS})"));
    }
    let mut file_steps = Vec::with_capacity(arr.len());
    let mut tracked_files: Option<String> = None;
    for item in arr {
        match decode_undo_entry(item)? {
            UndoEntry::File(s) => file_steps.push(s),
            UndoEntry::Tracked(t) => tracked_files = Some(t),
        }
    }
    Ok((file_steps, tracked_files))
}

fn classify_write_error(err: &str) -> &'static str {
    let low = err.to_ascii_lowercase();
    if low.contains("encrypted") || low.contains(".mdenc") {
        "encrypted"
    } else if low.contains("permission denied")
        || low.contains("read-only")
        || low.contains("readonly")
    {
        "read_only"
    } else {
        "write_failed"
    }
}

fn execute_undo_with_host(host: &mut impl UndoHost, args: &Map<String, Value>) -> Value {
    let (file_steps, tracked_files) = match decode_undo_entries(args) {
        Ok(parsed) => parsed,
        Err(msg) => {
            return json!({
                "undone": false,
                "error": "bad_argument",
                "message": msg,
            });
        }
    };
    if file_steps.is_empty() && tracked_files.is_none() {
        return json!({ "undone": false });
    }
    if let Err(err) = undo_steps_with_host(host, &file_steps) {
        return json!({
            "undone": false,
            "error": classify_write_error(&err),
            "message": err,
        });
    }
    let mut out = Map::new();
    out.insert("undone".into(), json!(true));
    out.insert(
        "stepsUndone".into(),
        json!(file_steps.len() + usize::from(tracked_files.is_some())),
    );
    if let Some(tf) = tracked_files {
        out.insert("trackedFiles".into(), json!(tf));
    }
    Value::Object(out)
}

/// Stateless undo command: accepts serialized `steps` returned by `grade`, validates every entry
/// strictly before mutating anything, reverses file/log steps via `storage::undo_steps`, and
/// returns `{ undone, stepsUndone?, trackedFiles? }`.
pub fn cmd_undo(args: &Map<String, Value>) -> Result<Value, String> {
    Ok(execute_undo_with_host(&mut SdkUndoHost, args))
}

fn note_json(st: &Settings, r: &NoteRow, today: i64, histogram: &HashMap<i64, i64>) -> Value {
    let mut o = Map::new();
    o.insert("page".into(), json!(r.name));
    o.insert("path".into(), json!(r.path));
    match r.state {
        None => {
            o.insert("status".into(), json!("new"));
        }
        Some(ref s) => {
            o.insert(
                "status".into(),
                json!(if s.due <= today { "due" } else { "scheduled" }),
            );
            o.insert("due".into(), json!(date_of(s.due)));
            o.insert("interval".into(), json!(s.interval));
            o.insert("ease".into(), json!(s.ease));
        }
    }
    let mut next_of = Map::new();
    for g in 2..=4i32 {
        let after = note_review(st, r, g, today, histogram);
        next_of.insert(
            WRITTEN_EN.grades[(g - 1) as usize].to_string(),
            json!({
                "due": date_of(after.due),
                "interval": after.interval,
                "ease": after.ease,
                "text": days_text(today, after.due),
            }),
        );
    }
    o.insert("next".into(), Value::Object(next_of));
    Value::Object(o)
}

fn str_or_display(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

pub fn cmd_count(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let now = at_of(args)?;
    let deck = args.get("deck").and_then(Value::as_str).unwrap_or("");
    let cards = store.cards.collect(&st)?;
    let n = counts_of(&mut store.log, &st, cards, deck, now)?;
    let note_rows = store.notes.collect(&st)?;
    let notes = note_counts(note_rows, now.div_euclid(1440));
    Ok(json!({
        "due": n.due,
        "new": n.new,
        "learning": n.learning,
        "total": n.total,
        "review": n.review,
        "notesDue": notes.due,
        "notesNew": notes.new,
        "notesTotal": notes.total,
    }))
}

pub fn cmd_list(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let now = at_of(args)?;
    let deck = args.get("deck").and_then(Value::as_str).unwrap_or("");
    let cards = store.cards.collect(&st)?;
    let limit = args
        .get("limit")
        .and_then(value_to_f64)
        .unwrap_or(1000.0)
        .floor()
        .clamp(1.0, 10000.0) as usize;
    let due_only = match args.get("due") {
        Some(Value::Bool(true)) => true,
        Some(Value::String(s)) if s == "true" => true,
        _ => false,
    };
    let mut out = Vec::new();
    let mut lines_cache: HashMap<String, Vec<Line>> = HashMap::new();
    if due_only {
        let q = queue_of(
            &mut store.log,
            &st,
            cards,
            deck,
            now,
            number_param(args, "ahead"),
            number_param(args, "more"),
        )?;
        for &idx in q.learning.iter().chain(q.review.iter()).chain(q.new.iter()) {
            if out.len() < limit {
                let c = &cards[idx];
                let sref = resolve_state_ref(c, &mut lines_cache)?;
                out.push(Value::Object(card_json(&st, c, &sref, now)));
            }
        }
    } else {
        for c in cards {
            if in_deck(c, deck) && out.len() < limit {
                let sref = resolve_state_ref(c, &mut lines_cache)?;
                out.push(Value::Object(card_json(&st, c, &sref, now)));
            }
        }
    }
    let counts = counts_of(&mut store.log, &st, cards, deck, now)?;
    Ok(json!({
        "cards": out,
        "counts": counts.to_json(),
        "now": stamp_of(now),
    }))
}

/// Rich structured due/deck summary for RPC hosts: hierarchical `decks`, queued `cards` with
/// `intervalPreviews` (days/minutes/text matching `views.rs`), `reviewedToday`,
/// `occlusionImages` (capped at `MAX_OCCLUSION_IMAGES = 1000`), and optional `uncapped`/`allNew`.
pub fn cmd_due(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let strings = ui_for(args);
    let now = at_of(args)?;
    let today = now.div_euclid(1440);
    let deck = args.get("deck").and_then(Value::as_str).unwrap_or("");
    let group = match args.get("group").and_then(Value::as_str) {
        Some("page") => "page",
        Some("folder") => "folder",
        _ => "tag",
    };
    let uncapped = flag_setting(args, "uncapped", false) || flag_setting(args, "allNew", false);
    let limit = args
        .get("limit")
        .and_then(value_to_f64)
        .unwrap_or(1000.0)
        .floor()
        .clamp(1.0, 10000.0) as usize;
    store.cards.collect(&st)?;
    let cards = store.cards.cards_slice();
    let images = store.cards.images();
    let q = queue_of_opt(
        &mut store.log,
        &st,
        cards,
        deck,
        now,
        number_param(args, "ahead"),
        number_param(args, "more"),
        uncapped,
    )?;
    let due_count = q.learning.len() + q.review.len() + q.new.len();
    let mut out = Vec::with_capacity(due_count.min(limit));
    let mut lines_cache: HashMap<String, Vec<Line>> = HashMap::new();
    for &idx in q.learning.iter().chain(q.review.iter()).chain(q.new.iter()) {
        if out.len() >= limit {
            break;
        }
        let c = &cards[idx];
        let sref = resolve_state_ref(c, &mut lines_cache)?;
        let mut o = card_json(&st, c, &sref, now);
        let (preview_days, preview_mins, preview_texts, next) =
            interval_previews_of(&st, c, now, strings);
        o.insert("intervalPreviews".into(), json!(preview_days));
        o.insert("intervalPreviewsMinutes".into(), json!(preview_mins));
        o.insert("intervalPreviewsText".into(), json!(preview_texts));
        o.insert("next".into(), next);
        out.push(Value::Object(o));
    }
    let decks: Vec<Value> = decks_with_counts_opt(
        &mut store.log,
        &st,
        cards,
        group,
        strings.root,
        now,
        uncapped,
    )?
    .into_iter()
    .map(|d| {
        json!({
            "deck": d.deck,
            "title": d.title,
            "depth": d.depth,
            "due": d.counts.due,
            "new": d.counts.new,
            "total": d.counts.total,
        })
    })
    .collect();
    let counts = counts_of(&mut store.log, &st, cards, deck, now)?;
    let month = month_of(today);
    let reviewed_today = compute_log_stats(store.log.entries(&[month])?, today).reviewed_today;
    let occlusion_images: Vec<Value> = images.iter().map(note_image_json).collect();
    Ok(json!({
        "cards": out,
        "decks": decks,
        "counts": counts.to_json(),
        "dueCount": due_count,
        "reviewedToday": reviewed_today,
        "occlusionImages": occlusion_images,
        "uncapped": uncapped,
        "now": stamp_of(now),
    }))
}

pub fn cmd_show(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let strings = ui_for(args);
    store.cards.collect(&st)?;
    let id = str_or_display(args.get("id"));
    let Some(c) = store.cards.card_by_id(&id).cloned() else {
        let raw_id = args
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Null => "nil".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "nil".to_string());
        return Ok(json!({
            "error": "card_not_found",
            "message": fmt_s(strings.no_such_card, &raw_id),
        }));
    };
    let now = at_of(args)?;
    let sref = resolve_card_ref(&c)?;
    let mut o = card_json(&st, &c, &sref, now);
    let mut next = Map::new();
    for g in 1..=4i32 {
        let after = review(&st, &c.memory, g, now, &c.id);
        next.insert(
            WRITTEN_EN.grades[(g - 1) as usize].to_string(),
            json!({
                "due": stamp_of(after.due),
                "interval": interval_text_for(after.due - now, strings),
            }),
        );
    }
    o.insert("next".into(), Value::Object(next));
    Ok(Value::Object(o))
}

pub fn cmd_grade(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let strings = ui_for(args);
    let Some(g) = grade_of(args.get("grade")) else {
        return Ok(json!({
            "error": "bad_argument",
            "message": strings.bad_grade,
        }));
    };
    let deck = args.get("deck").and_then(Value::as_str).unwrap_or("");
    let uncapped = flag_setting(args, "uncapped", false) || flag_setting(args, "allNew", false);
    store.cards.collect(&st)?;
    let cards = store.cards.cards_slice();
    let id = str_or_display(args.get("id"));
    let Some(c) = store.cards.card_by_id(&id).cloned() else {
        let raw_id = args
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Null => "nil".to_string(),
                other => other.to_string(),
            })
            .unwrap_or_else(|| "nil".to_string());
        return Ok(json!({
            "error": "card_not_found",
            "message": fmt_s(strings.no_such_card, &raw_id),
        }));
    };
    let now = at_of(args)?;
    let today = now.div_euclid(1440);
    let new_today_before = store.log.new_today(today)?;
    let before = c.memory.clone();
    // The recall fork's item of the card, found in the note as it is before the grade.
    let prior_tracked = args.get("trackedFiles").and_then(Value::as_str);
    let tracked_item = match st.tracked.as_deref() {
        Some(store) => {
            let text = brulion::read(&c.page)?.unwrap_or_default();
            tracked_item_of(store, &c, &split_content_lines(&text))
        }
        None => None,
    };
    let (after, steps) = grade_card(&st, &c, g, now)?;
    let remaining = remaining_after_grade(
        &st,
        cards,
        deck,
        &c.id,
        &before,
        &after,
        now,
        new_today_before,
        uncapped,
    );
    let next_interval_days = after.ivl.max(0);
    let next_interval_minutes = (after.due - now).max(0);
    let mut serialized_steps: Vec<Value> = steps.iter().map(step_to_json).collect();
    let mut out = json!({
        "id": &*c.id,
        "grade": WRITTEN_EN.grades[(g - 1) as usize],
        "before": memory_json(&st, &before, now),
        "after": memory_json(&st, &after, now),
        "interval": interval_text_for(after.due - now, strings),
        "nextIntervalDays": next_interval_days,
        "nextIntervalMinutes": next_interval_minutes,
        "remaining": remaining,
        "question": c.question,
        "page": &*c.page,
        "path": &*c.path,
        "line": c.line,
    });
    if let (Some(tracked_store), Some(item)) = (st.tracked.as_deref(), tracked_item) {
        let now_ms = utc_ms_of_iso(&to_iso(now)?).unwrap_or(0);
        let due_ms = utc_ms_of_iso(&to_iso(after.due)?).unwrap_or(now_ms);
        let review = TrackedReview {
            grade: g as u8,
            stability: after.s,
            difficulty: after.d,
            state: after.state.clamp(1, 3) as u8,
            was_review: before.state == 2,
            interval_days: after.ivl.max(0) as u32,
            elapsed_days: before
                .last
                .map_or(0, |last| (now - last).div_euclid(1440).max(0))
                as u32,
            now_ms,
            due_ms,
            sm2_ease: 130.0 + (10.0 - after.d.clamp(1.0, 10.0)) / 9.0 * 170.0,
        };
        let updated = tracked_store.reviewed(item, &review);
        if let Some(prior) = prior_tracked
            && updated != prior
        {
            serialized_steps.push(json!({
                "kind": "tracked",
                "trackedFiles": prior,
            }));
        }
        if let Some(o) = out.as_object_mut() {
            o.insert("trackedFiles".into(), json!(updated));
        }
    }
    if let Some(o) = out.as_object_mut() {
        o.insert("steps".into(), Value::Array(serialized_steps));
    }
    Ok(out)
}

pub fn cmd_notes(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let today = at_of(args)?.div_euclid(1440);
    let rows = store.weighed_notes(&st)?;
    let q = note_queue(rows, today, None);
    let limit = args
        .get("limit")
        .and_then(value_to_f64)
        .unwrap_or(1000.0)
        .floor()
        .clamp(1.0, 10000.0) as usize;
    let due_only = match args.get("due") {
        Some(Value::Bool(true)) => true,
        Some(Value::String(s)) if s == "true" => true,
        _ => false,
    };
    let mut out = Vec::new();
    if due_only {
        for r in q.due.iter().chain(q.new.iter()) {
            if out.len() < limit {
                out.push(note_json(&st, r, today, &q.histogram));
            }
        }
    } else {
        for r in rows {
            if out.len() < limit {
                out.push(note_json(&st, r, today, &q.histogram));
            }
        }
    }
    Ok(json!({
        "notes": out,
        "counts": {
            "due": q.due.len(),
            "new": q.new.len(),
            "scheduled": q.scheduled,
            "total": rows.len(),
        },
        "today": date_of(today),
        "tags": st.review_tags,
    }))
}

pub fn cmd_review_note(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let Some(g) = grade_of(args.get("grade")).filter(|&g| g >= 2) else {
        return Ok(json!({
            "error": "bad_argument",
            "message": ui().bad_note_grade,
        }));
    };
    let word = str_or_display(args.get("page"));
    let today = at_of(args)?.div_euclid(1440);
    let rows = store.weighed_notes(&st)?;
    let word_md = format!("{word}.md");
    let word_folded = fold(&word);
    let found = rows
        .iter()
        .find(|r| r.path == word || r.path == word_md || fold(&r.name) == word_folded);

    let Some(r) = found else {
        if brulion::page(&word)?.is_some() {
            return Ok(json!({
                "error": "not_review_note",
                "message": fmt_ss(ui().not_review_note, &word, &st.review_tags[0]),
            }));
        }
        return Ok(json!({
            "error": "note_not_found",
            "message": fmt_s(ui().no_such_note, &word),
        }));
    };

    let q = note_queue(rows, today, None);
    let before = note_json(&st, r, today, &q.histogram);
    let after = note_review(&st, r, g, today, &q.histogram);
    write_note_state(&r.path, &after)?;
    Ok(json!({
        "page": r.name,
        "path": r.path,
        "grade": WRITTEN_EN.grades[(g - 1) as usize],
        "before": before,
        "after": {
            "due": date_of(after.due),
            "interval": after.interval,
            "ease": after.ease,
        },
        "interval": days_text(today, after.due),
    }))
}

pub fn cmd_schedule_note(args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let Some(g) = grade_of(args.get("grade")).filter(|&g| g >= 2) else {
        return Ok(json!({
            "error": "bad_argument",
            "message": ui().bad_note_grade,
        }));
    };
    let histogram = args.get("histogram").and_then(Value::as_object).map(|obj| {
        let mut h = HashMap::new();
        for (k, v) in obj {
            if let (Ok(kn), Some(vn)) = (k.trim().parse::<i64>(), value_to_f64(v)) {
                h.insert(kn, vn.floor() as i64);
            }
        }
        h
    });
    let interval0 = args.get("interval").and_then(value_to_f64).unwrap_or(1.0);
    let ease0 = args
        .get("ease")
        .and_then(value_to_f64)
        .unwrap_or(st.base_ease as f64);
    let late = args.get("late").and_then(value_to_f64).unwrap_or(0.0);
    let (interval, ease) = osr_schedule(&st, g, interval0, ease0, late, histogram.as_ref());
    Ok(json!({
        "interval": interval,
        "ease": ease,
        "text": days_text(0, js_round(interval)),
    }))
}

pub fn cmd_stats(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let now = at_of(args)?;
    let deck = args.get("deck").and_then(Value::as_str).unwrap_or("");
    let cards = store.cards.collect(&st)?;
    let x = stats_of(&mut store.log, &st, cards, deck, now)?;
    let per_day: Vec<Value> = x
        .per_day
        .into_iter()
        .map(|d| json!({ "date": d.date, "correct": d.correct, "again": d.again }))
        .collect();
    let daily_reviews: Vec<Value> = x
        .daily_reviews
        .into_iter()
        .map(|d| {
            json!({
                "date": d.date,
                "again": d.again,
                "hard": d.hard,
                "good": d.good,
                "easy": d.easy,
            })
        })
        .collect();
    let forecast: Vec<Value> = x
        .forecast
        .into_iter()
        .map(|d| json!({ "date": d.date, "count": d.count }))
        .collect();

    let mut out = Map::new();
    out.insert("deck".into(), json!(deck));
    out.insert("total".into(), json!(x.total));
    out.insert("new".into(), json!(x.new));
    out.insert("learning".into(), json!(x.learning));
    out.insert("young".into(), json!(x.young));
    out.insert("mature".into(), json!(x.mature));
    out.insert("due".into(), json!(x.due));
    out.insert("reviewedToday".into(), json!(x.reviewed_today));
    if let Some(r) = x.retention {
        out.insert("retention".into(), json!(r));
    }
    out.insert("retention30dPct".into(), json!(x.retention_30d_pct));
    out.insert("totalReviews30d".into(), json!(x.total_reviews_30d));
    out.insert("streakDays".into(), json!(x.streak_days));
    out.insert("reviews".into(), json!(x.reviews));
    out.insert("perDay".into(), Value::Array(per_day));
    out.insert("dailyReviews".into(), Value::Array(daily_reviews));
    out.insert("forecast".into(), Value::Array(forecast));
    Ok(Value::Object(out))
}

pub fn cmd_schedule(args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    if let Some(sm2) = args.get("sm2").and_then(Value::as_array) {
        let ease = sm2.first().and_then(value_to_f64).unwrap_or(2.5);
        let interval = sm2.get(1).and_then(value_to_f64).unwrap_or(1.0);
        let (s, d) = st.weights.memory_from_sm2(ease, interval);
        return Ok(json!({ "stability": s, "difficulty": d }));
    }
    if let Some(draw_seed) = args.get("draw").and_then(Value::as_str) {
        let h = fnv1a32(draw_seed);
        return Ok(json!({ "draw": mulberry32(h), "hash": h }));
    }
    if let Some(days) = args.get("fuzzRange").and_then(value_to_f64) {
        let (lo, hi) = fuzz_range(&st, days);
        return Ok(json!({ "low": lo, "high": hi }));
    }

    let mut m = Memory::default();
    let seed = match args.get("seed") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => "card".to_string(),
        Some(other) => other.to_string(),
    };
    let mut now = args
        .get("start")
        .and_then(Value::as_str)
        .and_then(minutes_of)
        .map(Ok)
        .unwrap_or_else(now_minutes)?;

    let at_list = args.get("at").and_then(Value::as_array);
    let grades = args
        .get("grades")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut out = Vec::with_capacity(grades.len());
    for (k, word) in grades.iter().enumerate() {
        let Some(g) = grade_of(Some(word)) else {
            return Ok(json!({
                "error": "bad_argument",
                "message": ui().bad_grade,
            }));
        };
        let mut at = at_list
            .and_then(|list| list.get(k))
            .and_then(Value::as_str)
            .and_then(minutes_of);
        if at.is_none() && k > 0 {
            at = Some(m.due);
        }
        now = at.unwrap_or(now);
        m = review(&st, &m, g, now, &seed);
        out.push(json!({
            "state": STATE_KEYS[m.state as usize],
            "stability": m.s,
            "difficulty": m.d,
            "interval": m.ivl,
            "step": m.step,
            "due": stamp_of(m.due),
            "minutes": m.due - now,
            "reps": m.reps,
            "lapses": m.lapses,
            "r": st.weights.retrievability(m.ivl as f64, m.s),
        }));
    }
    Ok(json!({ "steps": out }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[derive(Default)]
    struct MockHost {
        ops: Vec<String>,
        err: Option<String>,
    }

    impl UndoHost for MockHost {
        fn replace_line(&mut self, reference: &str, text: &str) -> Result<(), String> {
            if let Some(e) = self.err.clone() {
                return Err(e);
            }
            self.ops.push(format!("line:{reference}:{text}"));
            Ok(())
        }
        fn remove_line(&mut self, reference: &str) -> Result<(), String> {
            if let Some(e) = self.err.clone() {
                return Err(e);
            }
            self.ops.push(format!("remove:{reference}"));
            Ok(())
        }
        fn set_properties(
            &mut self,
            reference: &str,
            props: &[(String, String)],
        ) -> Result<(), String> {
            if let Some(e) = self.err.clone() {
                return Err(e);
            }
            self.ops.push(format!("props:{reference}:{}", props.len()));
            Ok(())
        }
        fn write(&mut self, path: &str, text: &str) -> Result<(), String> {
            if let Some(e) = self.err.clone() {
                return Err(e);
            }
            self.ops.push(format!("write:{path}:{text}"));
            Ok(())
        }
    }

    #[test]
    fn resolve_occlusion_line_handles_1based_0based_matching_and_conflicts() {
        // Legacy 1-based line -> 0-based index
        assert_eq!(resolve_occlusion_line(&map(json!({ "line": 4 }))), Ok(3));
        // New 0-based imageLine -> 0-based index
        assert_eq!(
            resolve_occlusion_line(&map(json!({ "imageLine": 0 }))),
            Ok(0)
        );
        assert_eq!(
            resolve_occlusion_line(&map(json!({ "imageLine": 3 }))),
            Ok(3)
        );
        // Both provided and agreeing
        assert_eq!(
            resolve_occlusion_line(&map(json!({ "line": 4, "imageLine": 3 }))),
            Ok(3)
        );
        // Both provided and conflicting -> explicit error
        let err = resolve_occlusion_line(&map(json!({ "line": 4, "imageLine": 4 }))).unwrap_err();
        assert!(err.contains("conflict"), "unexpected error: {err}");
        // Bad values
        for bad in [
            json!({}),
            json!({ "line": 0 }),
            json!({ "line": -1 }),
            json!({ "line": 1.5 }),
            json!({ "line": "abc" }),
            json!({ "imageLine": -1 }),
            json!({ "imageLine": 2.5 }),
            json!({ "imageLine": "x" }),
        ] {
            assert!(
                resolve_occlusion_line(&map(bad.clone())).is_err(),
                "expected error for {bad}"
            );
        }
    }

    #[test]
    fn parse_occlusion_masks_preserves_polish_and_rejects_malformed() {
        let valid = map(json!({
            "masks": [
                {
                    "group": 1,
                    "x": 1000,
                    "y": 2000,
                    "width": 3000,
                    "height": 1500,
                    "label": "Żółć — wątroba",
                    "hint": "ąćęłńóśźż"
                }
            ]
        }));
        let masks = parse_occlusion_masks(&valid).unwrap();
        assert_eq!(masks.len(), 1);
        assert_eq!(masks[0].label, "Żółć — wątroba");
        assert_eq!(masks[0].hint, "ąćęłńóśźż");

        for bad in [
            json!({ "masks": "not-an-array" }),
            json!({ "masks": [123] }),
            json!({ "masks": [{ "group": 1, "x": -5, "y": 0, "width": 10, "height": 10 }] }),
            json!({ "masks": [{ "group": 1, "x": 0, "y": 0, "width": 10, "height": 10, "label": 42 }] }),
        ] {
            assert!(
                parse_occlusion_masks(&map(bad.clone())).is_err(),
                "expected error for {bad}"
            );
        }
    }

    #[test]
    fn undo_round_trip_restores_polish_line_log_props_write_and_tracked_files() {
        let prior_tracked = r#"{"items":[{"id":1,"nextReview":123}]}"#;
        let steps = vec![
            step_to_json(&Step::Line {
                r#ref: "Nauka/Słówka.md:3".to_string(),
                text: "ąćęłńóśźż::diacritics".to_string(),
            }),
            step_to_json(&Step::Props {
                r#ref: "block-42".to_string(),
                props: vec![
                    ("card-repeats".to_string(), "1".to_string()),
                    ("card-last-interval".to_string(), "".to_string()),
                ],
            }),
            step_to_json(&Step::Write {
                r#ref: "Fiszki/Powtórki 2026-12.md".to_string(),
                text: "line1\r\nline2\r\n".to_string(),
            }),
            step_to_json(&Step::Remove {
                r#ref: "Fiszki/Powtórki 2026-12.md:4".to_string(),
            }),
            json!({
                "kind": "tracked",
                "trackedFiles": prior_tracked,
            }),
        ];

        let mut host = MockHost::default();
        let res = execute_undo_with_host(&mut host, &map(json!({ "steps": steps })));
        assert_eq!(res["undone"], json!(true));
        assert_eq!(res["stepsUndone"], json!(5));
        assert_eq!(res["trackedFiles"], json!(prior_tracked));
        assert_eq!(
            host.ops,
            vec![
                "remove:Fiszki/Powtórki 2026-12.md:4",
                "write:Fiszki/Powtórki 2026-12.md:line1\r\nline2\r\n",
                "props:block-42:2",
                "line:Nauka/Słówka.md:3:ąćęłńóśźż::diacritics",
            ]
        );
    }

    #[test]
    fn undo_validates_strictly_before_mutating_and_classifies_host_errors() {
        let mut host = MockHost::default();
        // Empty array is a clean no-op.
        assert_eq!(
            execute_undo_with_host(&mut host, &map(json!({ "steps": [] }))),
            json!({ "undone": false })
        );
        assert!(host.ops.is_empty());

        // Malformed step at index 1 must reject before step 0 runs.
        let bad_cases = vec![
            json!({ "steps": "oops" }),
            json!({}),
            json!({ "steps": [{ "kind": "line", "ref": "a.md:1", "text": "ok" }, { "kind": "bogus" }] }),
            json!({ "steps": [{ "kind": "write", "ref": "../escape.md", "text": "x" }] }),
            json!({ "steps": [{ "kind": "write", "ref": "/abs.md", "text": "x" }] }),
            json!({ "steps": [{ "kind": "write", "ref": "secret.mdenc", "text": "x" }] }),
            json!({ "steps": [{ "kind": "write", "ref": "file:scheme.md", "text": "x" }] }),
            json!({ "steps": [{ "kind": "line", "ref": "secret.MDENC:2", "text": "x" }] }),
            json!({ "steps": [{ "kind": "remove", "ref": "" }] }),
            json!({ "steps": [{ "kind": "remove", "ref": "a\0b" }] }),
            json!({ "steps": [{ "kind": "props", "ref": "b1", "props": [["", "v"]] }] }),
            json!({ "steps": [{ "kind": "props", "ref": "b1", "props": [["k", 1]] }] }),
            json!({ "steps": [{ "kind": "tracked", "trackedFiles": 123 }] }),
        ];
        for case in bad_cases {
            let mut h = MockHost::default();
            let res = execute_undo_with_host(&mut h, &map(case.clone()));
            assert_eq!(res["undone"], json!(false), "expected false for {case}");
            assert_eq!(res["error"], json!("bad_argument"), "case: {case}");
            assert!(h.ops.is_empty(), "host mutated on invalid case: {case}");
        }

        // Oversized steps array rejected.
        let too_many: Vec<Value> = (0..=MAX_UNDO_STEPS)
            .map(|i| json!({ "kind": "remove", "ref": format!("n.md:{i}") }))
            .collect();
        let res = execute_undo_with_host(&mut host, &map(json!({ "steps": too_many })));
        assert_eq!(res["undone"], json!(false));
        assert_eq!(res["error"], json!("bad_argument"));

        // Encrypted host error classified honestly.
        let mut enc_host = MockHost {
            ops: Vec::new(),
            err: Some("refusing write to encrypted .mdenc note".to_string()),
        };
        let res = execute_undo_with_host(
            &mut enc_host,
            &map(json!({ "steps": [{ "kind": "line", "ref": "n.md:1", "text": "x" }] })),
        );
        assert_eq!(res["undone"], json!(false));
        assert_eq!(res["error"], json!("encrypted"));
    }

    #[test]
    fn interval_previews_match_review_math_and_respect_language_arg() {
        let st = settings_of(&Map::new());
        let now = minutes_of("2026-12-30 10:00").unwrap();
        let card = Card {
            id: Rc::from("abc12345"),
            base_id: Rc::from("abc12345"),
            key_hash: 0,
            kind: "basic",
            sibling: 1,
            siblings: 1,
            question: "żółw".to_string(),
            answer: "turtle".to_string(),
            context: Rc::from("Zwierzęta"),
            page: Rc::from("Zwierzęta"),
            path: Rc::from("Zwierzęta.md"),
            line: 1,
            last_line: 1,
            decks: Rc::new(vec!["fiszki".to_string()]),
            folder_deck: false,
            folder: Rc::from(""),
            memory: Memory::default(),
            state_ref: String::new(),
            state_text: String::new(),
            state_line: 1,
            state_own: false,
            segments: Vec::new(),
            logseq: false,
            block_ref: None,
            props: None,
            occlusion: None,
        };
        let (days, mins, texts_pl, next_pl) =
            interval_previews_of(&st, &card, now, ui_for(&map(json!({ "language": "pl" }))));
        let (_, _, texts_en, _) =
            interval_previews_of(&st, &card, now, ui_for(&map(json!({ "language": "en" }))));
        let (_, _, texts_de, _) =
            interval_previews_of(&st, &card, now, ui_for(&map(json!({ "language": "de" }))));

        for g in 1..=4i32 {
            let after = review(&st, &card.memory, g, now, &card.id);
            let idx = (g - 1) as usize;
            assert_eq!(days[idx], after.ivl.max(0));
            assert_eq!(mins[idx], (after.due - now).max(0));
            assert_eq!(
                next_pl[WRITTEN_EN.grades[idx]]["interval"],
                json!(texts_pl[idx])
            );
        }
        // Easy graduates to review (> 0 days); Again/Hard/Good stay in learning steps (0 days, minutes).
        assert_eq!(days[0], 0);
        assert!(mins[0] >= 1);
        assert!(days[3] >= 1);
        assert!(texts_pl[3].contains("dn") || texts_pl[3].contains("dzień"));
        assert!(texts_en[3].contains("day"));
        assert!(texts_de[3].contains("Tg."));

        let img_json = note_image_json(&NoteImage {
            page: "Anatomia".to_string(),
            path: "Nauka/Anatomia.md".to_string(),
            image: "Obrazy/Płuca.png".to_string(),
            image_line: 5,
            masks: Vec::new(),
        });
        assert_eq!(img_json["imageLine"], json!(5));
        assert_eq!(img_json["image"], json!("Obrazy/Płuca.png"));
    }
}
