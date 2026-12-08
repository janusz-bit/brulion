//! Declarative Brulion views (`decks`, `review`, `stats`, `notes`) and view actions.

use std::collections::HashSet;

use brulion_plugin_sdk::{Map, Value, brulion, json, ui};

use crate::fsrs::review;
use crate::i18n::{
    UiStrings, days_text, due_text, fmt_d, fmt_ddd, fmt_dddd, fmt_ds, fmt_s, fold, interval_text,
    is_lua_space, month_of, now_minutes, percent, plural_form, trim, ui,
};
use crate::parser::{Card, NoteRow};
use crate::settings::{Settings, number_param, settings_of};
use crate::storage::{
    Step, Store, counts_of, decks_with_counts, grade_card, in_deck, next_card, next_note,
    note_body, note_counts, note_queue, note_review, queue_of, resolve_card_ref, stats_of,
    undo_steps, write_note_state, write_state,
};

const GRADE_TONES: [&str; 4] = ["danger", "warning", "success", "info"];

#[derive(Debug, Clone)]
struct UndoCard {
    steps: Vec<Step>,
    id: String,
}

#[derive(Debug, Default)]
pub struct Session {
    key: String,
    day: i64,
    done: i64,
    revealed: Option<String>,
    typed: Option<String>,
    last: Option<String>,
    undo: Vec<UndoCard>,
    total: i64,
}

impl Session {
    pub fn new() -> Self {
        Self {
            day: -1,
            ..Self::default()
        }
    }

    fn ensure(&mut self, key: String, now: i64) {
        let day = now.div_euclid(1440);
        if self.key != key || self.day != day {
            *self = Self {
                key,
                day,
                ..Self::default()
            };
        }
    }
}

#[derive(Debug, Clone)]
struct UndoNote {
    steps: Vec<Step>,
}

#[derive(Debug, Default)]
pub struct NoteSession {
    day: i64,
    done: i64,
    total: i64,
    skipped: HashSet<String>,
    skips: i64,
    undo: Vec<UndoNote>,
}

impl NoteSession {
    pub fn new() -> Self {
        Self {
            day: -1,
            ..Self::default()
        }
    }

    fn ensure(&mut self, today: i64) {
        if self.day != today {
            *self = Self {
                day: today,
                ..Self::default()
            };
        }
    }
}

fn opt_group_params(group: Option<&str>) -> Value {
    match group {
        Some(g) => json!({ "group": g }),
        None => json!({}),
    }
}

fn deck_title(deck: &str) -> String {
    let i = ui();
    if deck.is_empty() || deck == "all" {
        return i.all_cards.to_string();
    }
    if let Some(colon) = deck.find(':') {
        let kind = &deck[..colon];
        let value = &deck[colon + 1..];
        if kind == "tag" {
            return format!("#{value}");
        }
        if kind == "folder" && value.is_empty() {
            return i.root.to_string();
        }
        return value.to_string();
    }
    deck.to_string()
}

fn deck_label(deck: &str) -> String {
    let i = ui();
    if deck.is_empty() || deck == "all" {
        return i.all_cards.to_string();
    }
    if let Some(v) = deck.strip_prefix("tag:") {
        return format!("#{v}");
    }
    if let Some(v) = deck.strip_prefix("page:") {
        return v.to_string();
    }
    if let Some(v) = deck.strip_prefix("folder:") {
        return if v.is_empty() {
            i.top_folder.to_string()
        } else {
            v.to_string()
        };
    }
    deck.to_string()
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for ch in s.chars() {
        if ch.is_ascii() && is_lua_space(ch as u8) {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

fn answer_words(text: &str) -> String {
    let plain = brulion::plain(text).unwrap_or_else(|_| text.to_string());
    let collapsed = collapse_ws(&plain);
    fold(trim(&collapsed))
}

fn expected_answer(c: &Card) -> String {
    if c.kind != "cloze" {
        return c.answer.clone();
    }
    let mut words = Vec::new();
    let mut at = 0usize;
    while let Some(rel) = c.answer[at..].find("==") {
        let start = at + rel + 2;
        let Some(end_rel) = c.answer[start..].find("==") else {
            break;
        };
        words.push(&c.answer[start..start + end_rel]);
        at = start + end_rel + 2;
    }
    if words.is_empty() {
        c.answer.clone()
    } else {
        words.join(" ")
    }
}

fn typed_node(i: &UiStrings, typed: &str, answer: &str) -> Value {
    let aw_typed = answer_words(typed);
    let right = !aw_typed.is_empty() && aw_typed == answer_words(answer);
    ui::styled_text(
        fmt_s(i.typed, trim(typed)),
        false,
        Some(if right { "check" } else { "x" }),
        Some(if right { "success" } else { "danger" }),
    )
}

fn stat_item(label: &str, value: Value, tone: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("label".into(), json!(label));
    m.insert("value".into(), value);
    if let Some(t) = tone {
        m.insert("tone".into(), json!(t));
    }
    Value::Object(m)
}

pub fn wrap_page(
    tab: &str,
    view: Value,
    store: &mut Store,
    params: &Map<String, Value>,
) -> Result<Value, String> {
    if params.get("shown").and_then(Value::as_str) != Some("page") {
        return Ok(view);
    }
    let i = ui();
    let st = settings_of(params);
    let now = now_minutes()?;
    let cards = store.cards.collect(&st)?;
    let n = counts_of(&mut store.log, &st, cards, "", now)?;
    let to_study = n.due + n.new;
    let deck = params.get("deck").and_then(Value::as_str).unwrap_or("");
    let group = match params.get("group").and_then(Value::as_str) {
        Some("page") => "page",
        Some("folder") => "folder",
        _ => "tag",
    };

    let header_text = if to_study > 0 {
        fmt_d(plural_form(to_study, i.to_study_now), to_study)
    } else {
        i.page_summary.to_string()
    };
    let header_btn = if tab == "review" {
        None
    } else {
        Some(ui::open(
            i.study,
            "review",
            json!({ "deck": if tab == "stats" { deck } else { "" }, "group": group }),
            Some(json!({ "icon": "play", "primary": true })),
        ))
    };

    let mut nodes = vec![
        ui::header(i.title, Some(&header_text), header_btn),
        ui::tabs(
            vec![
                json!({ "label": i.tab_decks, "view": "decks", "params": { "group": group }, "icon": "layers" }),
                json!({ "label": i.tab_review, "view": "review", "params": { "deck": deck, "group": group }, "icon": "play" }),
                json!({ "label": i.tab_stats, "view": "stats", "params": { "deck": deck, "group": group }, "icon": "chart-column" }),
            ],
            Some(if tab == "notes" { "decks" } else { tab }),
            Some(i.page_tabs),
        ),
    ];

    if tab == "decks" {
        nodes.push(ui::tabs(
            vec![
                json!({ "label": i.group_tags, "view": "decks", "params": { "group": "tag" }, "icon": "tags", "selected": group == "tag" }),
                json!({ "label": i.group_pages, "view": "decks", "params": { "group": "page" }, "icon": "file-text", "selected": group == "page" }),
                json!({ "label": i.group_folders, "view": "decks", "params": { "group": "folder" }, "icon": "folder", "selected": group == "folder" }),
            ],
            None,
            Some(i.decks_by),
        ));
    } else if !deck.is_empty() {
        nodes.push(ui::row(vec![
            ui::styled_text(deck_label(deck), false, Some("layers"), None),
            ui::open(i.all_cards, tab, json!({ "group": group }), None),
        ]));
    }
    nodes.push(view);
    Ok(ui::column(nodes))
}

pub fn decks_view(store: &mut Store, params: &Map<String, Value>) -> Result<Value, String> {
    let group = match params.get("group").and_then(Value::as_str) {
        Some("page") => "page",
        Some("folder") => "folder",
        _ => "tag",
    };
    let st = settings_of(params);
    let now = now_minutes()?;
    let today = now.div_euclid(1440);
    let cards = store.cards.collect(&st)?;
    let note_rows = store.notes.collect(&st)?;
    let i = ui();

    if cards.is_empty() && note_rows.is_empty() {
        return Ok(ui::empty(i.no_cards, i.no_cards_text, Some("layers")));
    }
    if cards.is_empty() {
        let n = note_counts(note_rows, today);
        return Ok(ui::column(vec![
            ui::card(vec![
                ui::row(vec![ui::open(
                    i.notes_title,
                    "notes",
                    json!({ "group": group }),
                    Some(json!({ "primary": true, "icon": "file-text", "key": "enter" })),
                )]),
                ui::styled_text(
                    fmt_ddd(i.deck_counts, n.due, n.new, n.total),
                    n.due == 0,
                    Some("file-text"),
                    if n.due > 0 { Some("accent") } else { None },
                ),
            ]),
            ui::muted_text(i.no_cards_text),
        ]));
    }

    let all = counts_of(&mut store.log, &st, cards, "", now)?;
    let month = month_of(today);
    let mut reviewed = 0i64;
    for e in store.log.entries(&[month])? {
        if e.at.div_euclid(1440) == today {
            reviewed += 1;
        }
    }

    let mut nodes = vec![
        ui::stats(vec![
            stat_item(
                i.due,
                json!(all.due),
                if all.due > 0 { Some("accent") } else { None },
            ),
            stat_item(
                i.new,
                json!(all.new),
                if all.new > 0 { Some("success") } else { None },
            ),
            stat_item(i.learning, json!(all.learning), None),
            stat_item(i.reviewed_today, json!(reviewed), None),
        ]),
        ui::row(vec![
            ui::open(
                i.study_all,
                "review",
                json!({ "deck": "", "group": group }),
                Some(json!({ "primary": true, "icon": "play", "key": "enter" })),
            ),
            ui::open(
                i.statistics,
                "stats",
                json!({ "deck": "", "group": group }),
                Some(json!({ "icon": "chart-column" })),
            ),
        ]),
    ];

    if !note_rows.is_empty() {
        let n = note_counts(note_rows, today);
        nodes.push(ui::card(vec![
            ui::row(vec![ui::open(
                i.notes_title,
                "notes",
                json!({ "group": group }),
                Some(json!({ "icon": "file-text" })),
            )]),
            ui::styled_text(
                fmt_ddd(i.deck_counts, n.due, n.new, n.total),
                n.due == 0,
                Some("file-text"),
                if n.due > 0 { Some("accent") } else { None },
            ),
        ]));
    }

    nodes.push(ui::heading(match group {
        "page" => i.by_page,
        "folder" => i.by_folder,
        _ => i.by_tag,
    }));

    for d in decks_with_counts(&mut store.log, &st, cards, group, i.root, now)? {
        let n = d.counts;
        let title = format!("{}{}", "    ".repeat(d.depth), d.title);
        let mut items = vec![
            json!({ "label": i.study, "view": "review", "params": { "deck": d.deck, "group": group }, "icon": "play" }),
            json!({ "label": i.study_ahead, "view": "review", "params": { "deck": d.deck, "ahead": 1, "group": group }, "icon": "fast-forward" }),
            json!({ "label": i.statistics, "view": "stats", "params": { "deck": d.deck, "group": group }, "icon": "chart-column" }),
        ];
        if group == "page" {
            items.push(json!({ "label": i.open_page, "page": d.title }));
        }
        nodes.push(ui::card(vec![
            ui::row(vec![
                ui::open(
                    title,
                    "review",
                    json!({ "deck": d.deck, "group": group }),
                    None,
                ),
                ui::menu(items, Some(i.more)),
            ]),
            ui::styled_text(
                fmt_ddd(i.deck_counts, n.due, n.new, n.total),
                n.due == 0,
                Some("layers"),
                if n.due > 0 { Some("accent") } else { None },
            ),
        ]));
    }
    Ok(ui::column(nodes))
}

pub fn review_view(
    store: &mut Store,
    session: &mut Session,
    params: &Map<String, Value>,
) -> Result<Value, String> {
    let st = settings_of(params);
    let now = now_minutes()?;
    let deck = params.get("deck").and_then(Value::as_str).unwrap_or("");
    let group = params.get("group").and_then(Value::as_str);
    let ahead = number_param(params, "ahead");
    let more = number_param(params, "more");
    let cards = store.cards.collect(&st)?;
    session.ensure(format!("{deck}|{ahead}|{more}|{}", st.parse_key), now);
    let q = queue_of(&mut store.log, &st, cards, deck, now, ahead, more)?;
    let left = (q.review.len() + q.learning.len() + q.new.len()) as i64;
    session.total = session.total.max(session.done + left);
    let i = ui();
    let mut nodes = Vec::new();

    let Some(c) = next_card(cards, &q, session.last.as_deref()) else {
        let mut next_due: Option<i64> = None;
        let mut any = false;
        let mut new_waiting = 0i64;
        for c in cards {
            if in_deck(c, deck) {
                any = true;
                if c.memory.state == 0 {
                    new_waiting += 1;
                } else {
                    next_due = Some(next_due.map_or(c.memory.due, |cur| cur.min(c.memory.due)));
                }
            }
        }
        let when = match next_due {
            Some(d) => due_text(2, d, now),
            None => i.no_next.to_string(),
        };
        if !any {
            nodes.push(ui::empty(i.none_in_deck, i.no_cards_text, Some("layers")));
        } else {
            let txt = if session.done > 0 {
                fmt_ds(i.done_text, session.done, &when)
            } else {
                fmt_s(i.done_nothing, &when)
            };
            nodes.push(ui::empty(i.done_title, txt, Some("circle-check")));
        }
        let mut row = Vec::new();
        if !session.undo.is_empty() {
            row.push(ui::button(
                i.undo,
                "undo",
                json!({ "deck": deck }),
                Some(json!({ "key": "u", "icon": "undo-2" })),
            ));
        }
        let mut ahead_params = Map::new();
        ahead_params.insert("deck".into(), json!(deck));
        ahead_params.insert("ahead".into(), json!(ahead + 1));
        ahead_params.insert("more".into(), json!(more));
        if let Some(g) = group {
            ahead_params.insert("group".into(), json!(g));
        }
        row.push(ui::open(
            i.study_ahead,
            "review",
            Value::Object(ahead_params),
            Some(json!({ "icon": "fast-forward" })),
        ));
        if new_waiting > q.new.len() as i64 {
            let extra = (new_waiting - q.new.len() as i64).min(10);
            let mut more_params = Map::new();
            more_params.insert("deck".into(), json!(deck));
            more_params.insert("ahead".into(), json!(ahead));
            more_params.insert("more".into(), json!(more + extra));
            if let Some(g) = group {
                more_params.insert("group".into(), json!(g));
            }
            row.push(ui::open(
                fmt_d(i.more_new, extra),
                "review",
                Value::Object(more_params),
                Some(json!({ "icon": "plus" })),
            ));
        }
        nodes.push(ui::row(row));
        nodes.push(ui::open(
            i.back_to_decks,
            "decks",
            opt_group_params(group),
            None,
        ));
        return Ok(ui::column(nodes));
    };

    nodes.push(ui::progress(json!({
        "value": session.done,
        "max": session.total.max(1),
        "label": fmt_dddd(
            i.session,
            session.done,
            q.review.len() as i64,
            q.new.len() as i64,
            (q.learning.len() + q.soon.len()) as i64,
        ),
    })));

    let revealed = session.revealed.as_deref() == Some(&*c.id);
    let mut face = vec![
        ui::styled_text(
            &c.context,
            true,
            Some(if c.logseq { "list" } else { "file-text" }),
            None,
        ),
        ui::markdown(&c.question, Some(json!({ "size": "large" }))),
    ];
    if revealed {
        face.push(ui::divider());
        face.push(ui::markdown(&c.answer, None));
        if let Some(ref typed) = session.typed {
            face.push(typed_node(i, typed, &expected_answer(c)));
        }
    }
    nodes.push(ui::card(face));

    let state_ref = resolve_card_ref(c)?;
    let args = json!({
        "id": &*c.id,
        "ref": state_ref,
        "text": c.state_text,
        "deck": deck,
    });

    if !revealed {
        let typing = st.type_answer || (st.clozes_as_inputs && c.kind == "cloze");
        if typing {
            nodes.push(ui::input(json!({
                "placeholder": i.type_hint,
                "action": "typed",
                "args": args,
                "submit": i.check,
            })));
        }
        nodes.push(ui::row(vec![ui::button(
            i.show_answer,
            "reveal",
            args.clone(),
            Some(json!({ "key": "space", "primary": !typing, "icon": "eye" })),
        )]));
    } else {
        let mut row = Vec::with_capacity(4);
        for g in 1..=4i32 {
            let after = review(&st, &c.memory, g, now, &c.id);
            let minutes = after.due - now;
            let mut a = args.as_object().cloned().unwrap_or_default();
            a.insert("grade".into(), json!(g));
            row.push(ui::button(
                i.grades[(g - 1) as usize],
                "grade",
                Value::Object(a),
                Some(json!({
                    "key": g.to_string(),
                    "tone": GRADE_TONES[(g - 1) as usize],
                    "hint": interval_text(minutes),
                })),
            ));
        }
        nodes.push(ui::row(row));
    }

    let mut tools = Vec::new();
    if !session.undo.is_empty() {
        tools.push(ui::button(
            i.undo,
            "undo",
            json!({ "deck": deck }),
            Some(json!({ "key": "u", "icon": "undo-2" })),
        ));
    }
    tools.push(ui::link(&c.page, Some(i.edit), Some(c.line as i64)));
    let state_label = if c.memory.state != 0 {
        format!(
            "{} · {}",
            i.state_names[c.memory.state as usize],
            due_text(c.memory.state, c.memory.due, now)
        )
    } else {
        i.state_names[0].to_string()
    };
    tools.push(ui::muted_text(state_label));
    tools.push(ui::menu(
        vec![
            json!({ "label": i.reset, "action": "reset", "args": args, "icon": "rotate-ccw" }),
            json!({ "label": i.open_page, "page": &*c.page, "line": c.line }),
            json!({ "label": i.back_to_decks, "view": "decks", "params": opt_group_params(group) }),
        ],
        Some(i.more),
    ));
    nodes.push(ui::row(tools));
    Ok(ui::column(nodes))
}

fn card_for(
    store: &mut Store,
    st: &Settings,
    args: &Map<String, Value>,
) -> Result<Option<Card>, String> {
    store.cards.collect(st)?;
    let id = args.get("id").and_then(Value::as_str).unwrap_or("");
    let r#ref = args.get("ref").and_then(Value::as_str).unwrap_or("");
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    let Some(c) = store.cards.card_by_id(id) else {
        return Ok(None);
    };
    let actual_ref = resolve_card_ref(c)?;
    if actual_ref != r#ref || c.state_text != text {
        return Ok(None);
    }
    let mut cloned = (**c).clone();
    cloned.state_ref = actual_ref;
    Ok(Some(cloned))
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

pub fn review_action(
    store: &mut Store,
    session: &mut Session,
    action: &str,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    match action {
        "reveal" => {
            session.revealed = args.get("id").and_then(Value::as_str).map(str::to_string);
            session.typed = None;
            Ok(Value::Null)
        }
        "typed" => {
            session.revealed = args.get("id").and_then(Value::as_str).map(str::to_string);
            session.typed = args
                .get("value")
                .and_then(Value::as_str)
                .map(|s| truncate_utf8_bytes(s, 2000));
            Ok(Value::Null)
        }
        "grade" => {
            let st = settings_of(args);
            let g = args
                .get("grade")
                .and_then(crate::fsrs::value_to_f64)
                .map(|x| x.floor() as i32)
                .unwrap_or(0);
            if !(1..=4).contains(&g) {
                return Ok(Value::Null);
            }
            let Some(c) = card_for(store, &st, args)? else {
                session.revealed = None;
                session.typed = None;
                return Ok(json!({ "message": ui().changed, "tone": "warning" }));
            };
            let now = now_minutes()?;
            match grade_card(&st, &c, g, now) {
                Ok((_after, steps)) => {
                    session.undo.push(UndoCard {
                        steps,
                        id: c.id.to_string(),
                    });
                    while session.undo.len() > 50 {
                        session.undo.remove(0);
                    }
                    session.done += 1;
                    session.last = Some(c.id.to_string());
                    session.revealed = None;
                    session.typed = None;
                    Ok(Value::Null)
                }
                Err(err) => {
                    let _ = brulion::log(&err);
                    Ok(json!({ "message": fmt_s(ui().not_saved, &err), "tone": "error" }))
                }
            }
        }
        "undo" => {
            let Some(last) = session.undo.pop() else {
                return Ok(json!({ "message": ui().nothing_to_undo }));
            };
            if let Err(err) = undo_steps(&last.steps) {
                let _ = brulion::log(&err);
                return Ok(json!({ "message": fmt_s(ui().not_saved, &err), "tone": "error" }));
            }
            session.done = (session.done - 1).max(0);
            session.last = None;
            session.revealed = Some(last.id);
            Ok(json!({ "message": ui().undone }))
        }
        "reset" => {
            let st = settings_of(args);
            let Some(c) = card_for(store, &st, args)? else {
                return Ok(json!({ "message": ui().changed, "tone": "warning" }));
            };
            let now = now_minutes()?;
            match write_state(&c, None, 3, now) {
                Ok(steps) => {
                    session.undo.push(UndoCard {
                        steps,
                        id: c.id.to_string(),
                    });
                    session.revealed = None;
                    session.typed = None;
                    Ok(json!({ "message": ui().reset_done, "tone": "success" }))
                }
                Err(err) => Ok(json!({ "message": fmt_s(ui().not_saved, &err), "tone": "error" })),
            }
        }
        _ => Err(format!("unknown review action: {action}")),
    }
}

pub fn stats_view(store: &mut Store, params: &Map<String, Value>) -> Result<Value, String> {
    let st = settings_of(params);
    let now = now_minutes()?;
    let deck = params.get("deck").and_then(Value::as_str).unwrap_or("");
    let group = params.get("group").and_then(Value::as_str);
    let cards = store.cards.collect(&st)?;
    let i = ui();
    let x = stats_of(&mut store.log, &st, cards, deck, now)?;

    let retention_val = match x.retention {
        Some(r) => json!(percent(r)),
        None => json!("—"),
    };
    let retention_tone = match x.retention {
        Some(r) if r >= st.retention - 0.05 => Some("success"),
        _ => None,
    };

    let mut nodes = vec![
        ui::heading(fmt_s(i.deck_of, &deck_title(deck))),
        ui::stats(vec![
            stat_item(
                i.due,
                json!(x.due),
                if x.due > 0 { Some("accent") } else { None },
            ),
            stat_item(i.reviewed_today, json!(x.reviewed_today), None),
            stat_item(i.retention, retention_val, retention_tone),
            stat_item(i.total, json!(x.total), None),
        ]),
        ui::stats(vec![
            stat_item(i.new, json!(x.new), None),
            stat_item(i.learning, json!(x.learning), None),
            stat_item(i.young, json!(x.young), None),
            stat_item(i.mature, json!(x.mature), None),
        ]),
    ];

    if x.reviews > 0 {
        let mut labels = Vec::with_capacity(x.per_day.len());
        let mut correct = Vec::with_capacity(x.per_day.len());
        let mut again = Vec::with_capacity(x.per_day.len());
        for d in &x.per_day {
            labels.push(format!("{}.{}", &d.date[8..10], &d.date[5..7]));
            correct.push(d.correct);
            again.push(d.again);
        }
        nodes.push(ui::chart(
            "bar",
            i.reviews_per_day,
            labels,
            vec![
                json!({ "name": i.correct, "values": correct }),
                json!({ "name": i.forgotten, "values": again }),
            ],
        ));
    } else {
        nodes.push(ui::muted_text(format!(
            "{} — {}",
            i.no_reviews, i.no_reviews_text
        )));
    }

    let mut flabels = Vec::with_capacity(x.forecast.len());
    let mut fvalues = Vec::with_capacity(x.forecast.len());
    for d in &x.forecast {
        flabels.push(format!("{}.{}", &d.date[8..10], &d.date[5..7]));
        fvalues.push(d.count);
    }
    nodes.push(ui::chart(
        "bar",
        i.forecast,
        flabels,
        vec![json!({ "name": i.cards, "values": fvalues })],
    ));

    let mut study_params = Map::new();
    study_params.insert("deck".into(), json!(deck));
    if let Some(g) = group {
        study_params.insert("group".into(), json!(g));
    }
    nodes.push(ui::row(vec![
        ui::open(
            i.study,
            "review",
            Value::Object(study_params),
            Some(json!({ "primary": true, "icon": "play" })),
        ),
        ui::open(
            i.back_to_decks,
            "decks",
            opt_group_params(group),
            Some(json!({ "icon": "layers" })),
        ),
    ]));
    Ok(ui::column(nodes))
}

fn note_grade_tone(g: i32) -> &'static str {
    match g {
        2 => "warning",
        3 => "success",
        4 => "info",
        _ => "info",
    }
}

pub fn notes_view(
    store: &mut Store,
    session: &mut NoteSession,
    params: &Map<String, Value>,
) -> Result<Value, String> {
    let st = settings_of(params);
    let now = now_minutes()?;
    let today = now.div_euclid(1440);
    let rows = store.notes.collect(&st)?;
    session.ensure(today);
    let q = note_queue(rows, today, Some(&session.skipped));
    let i = ui();
    let group = params.get("group").and_then(Value::as_str);

    let step_idx = session.done + session.skips;
    let chosen: Option<NoteRow> = next_note(&st, &q.due, today, step_idx)
        .or_else(|| next_note(&st, &q.new, today, step_idx))
        .cloned();
    session.total = session
        .total
        .max(session.done + (q.due.len() + q.new.len()) as i64);

    let mut nodes = Vec::new();
    let Some(r) = chosen else {
        if rows.is_empty() {
            nodes.push(ui::empty(
                i.no_notes,
                fmt_s(i.no_notes_text, &st.review_tags[0]),
                Some("file-text"),
            ));
        } else {
            let txt = if session.done > 0 {
                fmt_ds(i.done_text, session.done, i.no_next)
            } else {
                i.no_next.to_string()
            };
            nodes.push(ui::empty(i.notes_done_title, txt, Some("circle-check")));
        }
        let mut tools = Vec::new();
        if !session.undo.is_empty() {
            tools.push(ui::button(
                i.undo,
                "undo",
                json!({}),
                Some(json!({ "key": "u", "icon": "undo-2" })),
            ));
        }
        if session.skips > 0 {
            tools.push(ui::button(
                i.show_skipped,
                "unskip",
                json!({}),
                Some(json!({ "icon": "rotate-ccw" })),
            ));
        }
        if !tools.is_empty() {
            nodes.push(ui::row(tools));
        }
        nodes.push(ui::open(
            i.back_to_decks,
            "decks",
            opt_group_params(group),
            None,
        ));
        return Ok(ui::column(nodes));
    };

    nodes.push(ui::progress(json!({
        "value": session.done,
        "max": session.total.max(1),
        "label": fmt_ddd(i.note_session, session.done, q.due.len() as i64, q.new.len() as i64),
    })));

    let mut face = vec![ui::styled_text(&r.name, true, Some("file-text"), None)];
    let (chunks, cut) = note_body(&r.path)?;
    for chunk in chunks {
        face.push(ui::markdown(chunk, None));
    }
    if cut {
        face.push(ui::muted_text(i.note_cut));
    }
    nodes.push(ui::card(face));

    let args = json!({ "path": r.path, "sig": r.sig });
    let mut buttons = Vec::with_capacity(3);
    for g in 2..=4i32 {
        let after = note_review(&st, &r, g, today, &q.histogram);
        let mut a = args.as_object().cloned().unwrap_or_default();
        a.insert("grade".into(), json!(g));
        buttons.push(ui::button(
            i.grades[(g - 1) as usize],
            "grade",
            Value::Object(a),
            Some(json!({
                "key": (g - 1).to_string(),
                "tone": note_grade_tone(g),
                "hint": days_text(today, after.due),
            })),
        ));
    }
    nodes.push(ui::row(buttons));

    let mut tools = vec![ui::button(
        i.skip,
        "skip",
        args,
        Some(json!({ "key": "s", "icon": "skip-forward" })),
    )];
    if !session.undo.is_empty() {
        tools.push(ui::button(
            i.undo,
            "undo",
            json!({}),
            Some(json!({ "key": "u", "icon": "undo-2" })),
        ));
    }
    tools.push(ui::link(&r.name, Some(i.edit), Some(1)));
    let label = match r.state {
        Some(ref stt) => format!(
            "{} · {}",
            i.state_names[2],
            due_text(2, stt.due * 1440, now)
        ),
        None => i.note_new.to_string(),
    };
    tools.push(ui::muted_text(label));
    tools.push(ui::menu(
        vec![
            json!({ "label": i.open_note, "page": r.name }),
            json!({ "label": i.back_to_decks, "view": "decks", "params": opt_group_params(group) }),
        ],
        Some(i.more),
    ));
    nodes.push(ui::row(tools));
    Ok(ui::column(nodes))
}

pub fn notes_action(
    store: &mut Store,
    session: &mut NoteSession,
    action: &str,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let today = now_minutes()?.div_euclid(1440);
    match action {
        "grade" => {
            let st = settings_of(args);
            let g = args
                .get("grade")
                .and_then(crate::fsrs::value_to_f64)
                .map(|x| x.floor() as i32)
                .unwrap_or(0);
            if !(2..=4).contains(&g) {
                return Ok(Value::Null);
            }
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let sig = args.get("sig").and_then(Value::as_str).unwrap_or("");
            let rows = store.notes.collect(&st)?;
            let found = rows.iter().rfind(|r| r.path == path);
            let Some(r) = found.filter(|r| r.sig == sig) else {
                return Ok(json!({ "message": ui().note_changed, "tone": "warning" }));
            };
            let q = note_queue(rows, today, None);
            let next_state = note_review(&st, r, g, today, &q.histogram);
            match write_note_state(&r.path, &next_state) {
                Ok(steps) => {
                    session.ensure(today);
                    session.undo.push(UndoNote { steps });
                    while session.undo.len() > 50 {
                        session.undo.remove(0);
                    }
                    session.done += 1;
                    Ok(Value::Null)
                }
                Err(err) => {
                    let _ = brulion::log(&err);
                    Ok(json!({ "message": fmt_s(ui().not_saved, &err), "tone": "error" }))
                }
            }
        }
        "skip" => {
            session.ensure(today);
            if let Some(path) = args.get("path").and_then(Value::as_str) {
                session.skipped.insert(path.to_string());
            }
            session.skips += 1;
            Ok(Value::Null)
        }
        "unskip" => {
            session.ensure(today);
            session.skipped.clear();
            session.skips = 0;
            Ok(Value::Null)
        }
        "undo" => {
            session.ensure(today);
            let Some(last) = session.undo.pop() else {
                return Ok(json!({ "message": ui().nothing_to_undo }));
            };
            if let Err(err) = undo_steps(&last.steps) {
                let _ = brulion::log(&err);
                return Ok(json!({ "message": fmt_s(ui().not_saved, &err), "tone": "error" }));
            }
            session.done = (session.done - 1).max(0);
            Ok(json!({ "message": ui().undone }))
        }
        _ => Err(format!("unknown notes action: {action}")),
    }
}
