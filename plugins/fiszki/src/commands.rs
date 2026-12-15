//! Commands exposed by the flashcards plugin (`palette = false`, matching `brulion-cli card`
//! and the app's badge): `count`, `list`, `show`, `grade`, `notes`, `review-note`,
//! `schedule-note`, `stats`, `schedule`.

use std::collections::HashMap;

use brulion_plugin_sdk::{Map, Value, brulion, json};

use crate::fsrs::{
    Memory, fnv1a32, fuzz_range, js_round, mulberry32, osr_schedule, review, value_to_f64,
};
use crate::i18n::{
    STATE_KEYS, WRITTEN_EN, date_of, days_text, fmt_s, fmt_ss, fold, interval_text, minutes_of,
    now_minutes, stamp_of, ui,
};
use crate::occlusion::{Mask, with_masks};
use crate::parser::{Card, Line, NoteRow, split_content_lines, to_iso};
use crate::settings::{Settings, at_of, grade_of, number_param, settings_of};
use crate::storage::{
    Store, counts_of, grade_card, in_deck, note_counts, note_queue, note_review, queue_of,
    resolve_card_ref, resolve_state_ref, stats_of, tracked_item_of, write_note_state,
};
use crate::tracked::{Review as TrackedReview, utc_ms_of_iso};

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
    let n = |k: &str| {
        v.get(k)
            .and_then(value_to_f64)
            .map(|x| x.max(0.0).round() as u32)
    };
    let t = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Some(Mask {
        group: n("group")?,
        x: n("x")?,
        y: n("y")?,
        width: n("width")?,
        height: n("height")?,
        label: t("label"),
        hint: t("hint"),
    })
}

/// `card occlusion`: replaces the masks of the picture on line `line` (1-based) of `page` with
/// `masks` (objects of `group`, `x`, `y`, `width`, `height` in hundredths of a per cent, `label`,
/// `hint`), the rest of the note byte for byte (`docs/SYNTAX.md` §15 "Picture occlusion cards").
pub fn cmd_occlusion(args: &Map<String, Value>) -> Result<Value, String> {
    let page = str_or_display(args.get("page"));
    let image = str_or_display(args.get("image"));
    let line = args
        .get("line")
        .and_then(value_to_f64)
        .map_or(0, |x| x.max(0.0).floor() as usize);
    let masks: Option<Vec<Mask>> = args
        .get("masks")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(mask_of_json).collect())
        .unwrap_or(Some(Vec::new()));
    let (Some(masks), true) = (masks, line > 0) else {
        return Ok(json!({"error": "bad_argument", "message": "masks, line"}));
    };
    let Some(text) = brulion::read(&page)? else {
        return Ok(json!({"error": "page_not_found", "message": page}));
    };
    let next = match with_masks(&text, line - 1, &image, &masks) {
        Ok(t) => t,
        Err(e) => return Ok(json!({"error": "stale", "message": e})),
    };
    let changed = next != text;
    if changed {
        brulion::write(&page, &next)?;
    }
    Ok(json!({"page": page, "line": line, "masks": masks.len(), "changed": changed}))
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

pub fn cmd_show(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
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
            "message": fmt_s(ui().no_such_card, &raw_id),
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
                "interval": interval_text(after.due - now),
            }),
        );
    }
    o.insert("next".into(), Value::Object(next));
    Ok(Value::Object(o))
}

pub fn cmd_grade(store: &mut Store, args: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(args);
    let Some(g) = grade_of(args.get("grade")) else {
        return Ok(json!({
            "error": "bad_argument",
            "message": ui().bad_grade,
        }));
    };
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
            "message": fmt_s(ui().no_such_card, &raw_id),
        }));
    };
    let now = at_of(args)?;
    let before = c.memory.clone();
    // The recall fork's item of the card, found in the note as it is before the grade.
    let tracked_item = match st.tracked.as_deref() {
        Some(store) => {
            let text = brulion::read(&c.page)?.unwrap_or_default();
            tracked_item_of(store, &c, &split_content_lines(&text))
        }
        None => None,
    };
    let (after, _steps) = grade_card(&st, &c, g, now)?;
    let mut out = json!({
        "id": &*c.id,
        "grade": WRITTEN_EN.grades[(g - 1) as usize],
        "before": memory_json(&st, &before, now),
        "after": memory_json(&st, &after, now),
        "interval": interval_text(after.due - now),
        "question": c.question,
        "page": &*c.page,
        "path": &*c.path,
        "line": c.line,
    });
    if let (Some(store), Some(item)) = (st.tracked.as_deref(), tracked_item) {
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
        if let Some(o) = out.as_object_mut() {
            o.insert("trackedFiles".into(), json!(store.reviewed(item, &review)));
        }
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
    out.insert("reviews".into(), json!(x.reviews));
    out.insert("perDay".into(), Value::Array(per_day));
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
