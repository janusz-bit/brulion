//! Conversion helpers (`Variant` <-> `serde_json::Value`, `viewtree` -> `ExtNodeDto`, and
//! localized built-in extension/view labels).

use std::time::Instant;

use brulion_app_shell::UiLanguage;
use brulion_app_shell::ext_registry::builtin_extension_title;
use brulion_extensions::viewtree::{
    self, CardPart, ChartKind, CheckState, Control, Line, LineContent, MenuItem, Target, TextSize,
    check_state_name, day_state_name, tone_name,
};
use brulion_extensions::{CallResult, Variant, VariantExt, VariantMap, ViewInfo};
use serde_json::Value as JsonValue;

use super::MAX_OUTPUT_BYTES;
use super::dto::{
    ExtChartSeriesDto, ExtHeatCellDto, ExtHeatmapRowDto, ExtMenuItemDto, ExtMenuTargetDto,
    ExtMonthDayDto, ExtNodeDto, ExtPagerStepDto, ExtPictureDto, ExtQuestionFieldDto,
    ExtSelectOptionDto, ExtStatDto, ExtTabItemDto,
};

// ---------------------------------------------------------------------------
// Conversion helpers (`Variant` <-> `serde_json::Value` & `viewtree` -> `ExtNodeDto`)
// ---------------------------------------------------------------------------

pub(super) fn normalize_locale(raw: Option<&str>) -> String {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some(s) if s.starts_with("pl") => "pl".to_owned(),
        Some(s) if s.starts_with("de") => "de".to_owned(),
        Some(s) if s.starts_with("en") => "en".to_owned(),
        _ => "pl".to_owned(),
    }
}

pub(super) fn elapsed_ms_since(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn variant_to_serde_json(value: &Variant) -> JsonValue {
    match value {
        Variant::Null => JsonValue::Null,
        Variant::Bool(b) => JsonValue::Bool(*b),
        Variant::Int(n) => JsonValue::Number((*n).into()),
        Variant::Double(d) => {
            serde_json::Number::from_f64(*d).map_or(JsonValue::Null, JsonValue::Number)
        }
        Variant::String(s) => JsonValue::String(s.clone()),
        Variant::StringList(items) => {
            JsonValue::Array(items.iter().map(|s| JsonValue::String(s.clone())).collect())
        }
        Variant::List(items) => JsonValue::Array(items.iter().map(variant_to_serde_json).collect()),
        Variant::Map(map) => {
            let mut obj = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                obj.insert(k.clone(), variant_to_serde_json(v));
            }
            JsonValue::Object(obj)
        }
        Variant::Date(_) | Variant::DateTime(_) => JsonValue::String(value.to_qstring()),
    }
}

pub(super) fn variant_map_to_serde_json(map: &VariantMap) -> JsonValue {
    let mut obj = serde_json::Map::with_capacity(map.len());
    for (k, v) in map {
        obj.insert(k.clone(), variant_to_serde_json(v));
    }
    JsonValue::Object(obj)
}

pub(super) fn serde_json_to_variant(value: &JsonValue) -> Variant {
    match value {
        JsonValue::Null => Variant::Null,
        JsonValue::Bool(b) => Variant::Bool(*b),
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Variant::Int(i)
            } else if let Some(u) = n.as_u64() {
                i64::try_from(u).map_or_else(|_| Variant::Double(u as f64), Variant::Int)
            } else {
                Variant::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        JsonValue::String(s) => Variant::String(s.clone()),
        JsonValue::Array(items) => Variant::List(items.iter().map(serde_json_to_variant).collect()),
        JsonValue::Object(map) => {
            let mut out = VariantMap::new();
            for (k, v) in map {
                out.insert(k.clone(), serde_json_to_variant(v));
            }
            Variant::Map(out)
        }
    }
}

pub(super) fn json_object_into_variant_map(value: Option<&JsonValue>, out: &mut VariantMap) {
    if let Some(JsonValue::Object(map)) = value {
        for (k, v) in map {
            out.insert(k.clone(), serde_json_to_variant(v));
        }
    }
}

pub(super) fn truncate_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

pub(super) fn format_variant_output(value: &Variant) -> String {
    let raw = match value {
        Variant::Null => "nil".to_owned(),
        Variant::Bool(b) => {
            if *b {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        Variant::Int(n) => n.to_string(),
        Variant::Double(_) | Variant::Date(_) | Variant::DateTime(_) => value.to_qstring(),
        Variant::String(s) => s.clone(),
        Variant::StringList(_) | Variant::List(_) | Variant::Map(_) => {
            let json = variant_to_serde_json(value);
            serde_json::to_string_pretty(&json).unwrap_or_else(|_| json.to_string())
        }
    };
    truncate_utf8(&raw, MAX_OUTPUT_BYTES)
}

pub(super) fn convert_menu_item(item: &MenuItem) -> ExtMenuItemDto {
    let target = match &item.target {
        Target::Action(action) => ExtMenuTargetDto::Action {
            action_id: action.name.clone(),
            payload: variant_map_to_serde_json(&action.args),
        },
        Target::View(open) => ExtMenuTargetDto::View {
            view_id: open.view.clone(),
            params: variant_map_to_serde_json(&open.params),
        },
        Target::Command(cmd) => ExtMenuTargetDto::Command {
            command_id: cmd.command.clone(),
        },
        Target::Page(page) => ExtMenuTargetDto::Page {
            page: page.page.clone(),
            line: page.line,
        },
        Target::Journal(journal) => ExtMenuTargetDto::Journal {
            date: journal.date.clone(),
        },
    };
    ExtMenuItemDto {
        label: item.label.clone(),
        icon: viewtree::menu_icon(item),
        target,
    }
}

pub(super) fn convert_control(control: &Control) -> ExtNodeDto {
    match control {
        Control::Check(c) => ExtNodeDto::Checkbox {
            label: c.label.clone(),
            checked: c.state == CheckState::Done,
            state: check_state_name(c.state).to_owned(),
            action_id: c.action.name.clone(),
            payload: variant_map_to_serde_json(&c.action.args),
            menu: c.menu.iter().map(convert_menu_item).collect(),
        },
        Control::Stepper(s) => ExtNodeDto::Stepper {
            value: s.value,
            step: s.step,
            unit: s.unit.clone(),
            action_id: s.action.name.clone(),
            payload: variant_map_to_serde_json(&s.action.args),
        },
        Control::Text(t) => ExtNodeDto::Text {
            text: t.text.clone(),
            icon: t.icon.clone(),
            tone: tone_name(t.tone).to_owned(),
            muted: t.muted,
        },
        Control::Link(l) => ExtNodeDto::Link {
            label: if l.label.is_empty() {
                l.target.page.clone()
            } else {
                l.label.clone()
            },
            page: l.target.page.clone(),
            line: l.target.line,
        },
        Control::Button(b) => ExtNodeDto::Button {
            label: b.label.clone(),
            action_id: b.action.name.clone(),
            payload: variant_map_to_serde_json(&b.action.args),
            primary: b.look.primary,
            tone: tone_name(b.look.tone).to_owned(),
            icon: b.look.icon.clone(),
            hint: b.look.hint.clone(),
            key: b.look.key.clone(),
        },
        Control::Open(o) => ExtNodeDto::OpenView {
            label: o.label.clone(),
            view_id: o.target.view.clone(),
            params: variant_map_to_serde_json(&o.target.params),
            primary: o.look.primary,
            tone: tone_name(o.look.tone).to_owned(),
            icon: o.look.icon.clone(),
            styled: o.styled,
        },
        Control::Run(r) => ExtNodeDto::RunCommand {
            label: r.label.clone(),
            command_id: r.target.command.clone(),
            icon: r.icon.clone(),
        },
        Control::MenuButton(m) => ExtNodeDto::Menu {
            label: m.label.clone(),
            items: m.items.iter().map(convert_menu_item).collect(),
        },
        Control::Input(i) => ExtNodeDto::Input {
            label: i.label.clone(),
            value: i.value.clone(),
            placeholder: i.placeholder.clone(),
            submit: i.submit.clone(),
            multiline: i.multiline,
            keep: i.keep,
            action_id: i.action.name.clone(),
            payload: variant_map_to_serde_json(&i.action.args),
        },
        Control::Select(s) => ExtNodeDto::Select {
            label: s.label.clone(),
            selected: s.selected,
            options: s
                .options
                .iter()
                .map(|o| ExtSelectOptionDto {
                    label: o.label.clone(),
                    value: variant_to_serde_json(&o.value),
                })
                .collect(),
            action_id: s.action.name.clone(),
            payload: variant_map_to_serde_json(&s.action.args),
        },
        Control::Slider(s) => ExtNodeDto::Slider {
            label: s.label.clone(),
            value: s.value,
            min: s.min,
            max: s.max,
            step: s.step,
            unit: s.unit.clone(),
            action_id: s.action.name.clone(),
            payload: variant_map_to_serde_json(&s.action.args),
        },
        Control::DateField(d) => ExtNodeDto::Date {
            label: d.label.clone(),
            value: d.value.clone(),
            action_id: d.action.name.clone(),
            payload: variant_map_to_serde_json(&d.action.args),
        },
        Control::Toggle(t) => ExtNodeDto::Toggle {
            label: t.label.clone(),
            on: t.on,
            action_id: t.action.name.clone(),
            payload: variant_map_to_serde_json(&t.action.args),
        },
        Control::Progress(p) => ExtNodeDto::Progress {
            label: p.label.clone(),
            value: p.value,
            max: p.max,
            tone: tone_name(p.tone).to_owned(),
        },
    }
}

pub(super) fn convert_lines_slice(lines: &[&LineContent]) -> Vec<ExtNodeDto> {
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < lines.len() {
        match lines[idx] {
            LineContent::TableHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::TableRow(row) = lines[idx]
                {
                    rows.push(row.cells.clone());
                    idx += 1;
                }
                out.push(ExtNodeDto::Table {
                    columns: head.cells.clone(),
                    rows,
                });
            }
            LineContent::TableRow(row) => {
                out.push(ExtNodeDto::Table {
                    columns: Vec::new(),
                    rows: vec![row.cells.clone()],
                });
                idx += 1;
            }
            LineContent::HeatmapHead(head) => {
                let mut rows = Vec::new();
                idx += 1;
                while idx < lines.len()
                    && let LineContent::HeatmapRow(row) = lines[idx]
                {
                    rows.push(ExtHeatmapRowDto {
                        label: row.label.clone(),
                        note: row.note.clone(),
                        cells: row
                            .cells
                            .iter()
                            .map(|c| ExtHeatCellDto {
                                level: c.level,
                                text: c.text.clone(),
                            })
                            .collect(),
                    });
                    idx += 1;
                }
                out.push(ExtNodeDto::Heatmap {
                    label: head.label.clone(),
                    columns: head.columns.clone(),
                    rows,
                    notes: head.notes,
                });
            }
            LineContent::HeatmapRow(row) => {
                out.push(ExtNodeDto::Heatmap {
                    label: String::new(),
                    columns: Vec::new(),
                    rows: vec![ExtHeatmapRowDto {
                        label: row.label.clone(),
                        note: row.note.clone(),
                        cells: row
                            .cells
                            .iter()
                            .map(|c| ExtHeatCellDto {
                                level: c.level,
                                text: c.text.clone(),
                            })
                            .collect(),
                    }],
                    notes: row.notes,
                });
                idx += 1;
            }
            other => {
                out.push(convert_single_line(other));
                idx += 1;
            }
        }
    }
    out
}

pub(super) fn convert_single_line(content: &LineContent) -> ExtNodeDto {
    match content {
        LineContent::Heading(h) => ExtNodeDto::Heading {
            text: h.text.clone(),
            level: 2,
        },
        LineContent::Text(t) => ExtNodeDto::Text {
            text: t.text.clone(),
            icon: t.icon.clone(),
            tone: tone_name(t.tone).to_owned(),
            muted: t.muted,
        },
        LineContent::Empty(e) => ExtNodeDto::Empty {
            title: e.title.clone(),
            text: e.text.clone(),
            icon: e.icon.clone(),
        },
        LineContent::Markdown(m) => ExtNodeDto::Markdown {
            text: m.text.clone(),
            size: match m.size {
                TextSize::Normal => "normal".to_owned(),
                TextSize::Large => "large".to_owned(),
                TextSize::Small => "small".to_owned(),
            },
            center: m.center,
            muted: m.muted,
        },
        LineContent::Stats(s) => ExtNodeDto::Stats {
            items: s
                .items
                .iter()
                .map(|st| ExtStatDto {
                    label: st.label.clone(),
                    value: st.value.clone(),
                    tone: tone_name(st.tone).to_owned(),
                })
                .collect(),
        },
        LineContent::Divider(_) => ExtNodeDto::Divider,
        LineContent::Link(l) => ExtNodeDto::Link {
            label: if l.label.is_empty() {
                l.target.page.clone()
            } else {
                l.label.clone()
            },
            page: l.target.page.clone(),
            line: l.target.line,
        },
        LineContent::Button(b) => ExtNodeDto::Button {
            label: b.label.clone(),
            action_id: b.action.name.clone(),
            payload: variant_map_to_serde_json(&b.action.args),
            primary: b.look.primary,
            tone: tone_name(b.look.tone).to_owned(),
            icon: b.look.icon.clone(),
            hint: b.look.hint.clone(),
            key: b.look.key.clone(),
        },
        LineContent::Open(o) => ExtNodeDto::OpenView {
            label: o.label.clone(),
            view_id: o.target.view.clone(),
            params: variant_map_to_serde_json(&o.target.params),
            primary: o.look.primary,
            tone: tone_name(o.look.tone).to_owned(),
            icon: o.look.icon.clone(),
            styled: o.styled,
        },
        LineContent::Run(r) => ExtNodeDto::RunCommand {
            label: r.label.clone(),
            command_id: r.target.command.clone(),
            icon: r.icon.clone(),
        },
        LineContent::MenuButton(m) => ExtNodeDto::Menu {
            label: m.label.clone(),
            items: m.items.iter().map(convert_menu_item).collect(),
        },
        LineContent::Row(r) => ExtNodeDto::Row {
            children: r.controls.iter().map(convert_control).collect(),
            bare: r.bare,
        },
        LineContent::Month(m) => ExtNodeDto::Month {
            month: m.month.clone(),
            label: m.label.clone(),
            days: m
                .days
                .iter()
                .map(|d| ExtMonthDayDto {
                    date: d.date.clone(),
                    day: d.day,
                    state: day_state_name(d.state).to_owned(),
                    action_id: d.action.as_ref().map(|a| a.name.clone()),
                    payload: d
                        .action
                        .as_ref()
                        .map(|a| variant_map_to_serde_json(&a.args)),
                    menu: d.menu.iter().map(convert_menu_item).collect(),
                })
                .collect(),
        },
        LineContent::Chart(c) => ExtNodeDto::Chart {
            kind: match c.kind {
                ChartKind::Line => "line".to_owned(),
                ChartKind::Bar => "bar".to_owned(),
            },
            title: c.title.clone(),
            labels: c.labels.clone(),
            series: c
                .series
                .iter()
                .map(|s| ExtChartSeriesDto {
                    name: s.name.clone(),
                    values: s.values.clone(),
                })
                .collect(),
        },
        LineContent::Pictures(p) => ExtNodeDto::Pictures {
            label: p.label.clone(),
            items: p
                .items
                .iter()
                .map(|pic| ExtPictureDto {
                    src: pic.src.clone(),
                    alt: pic.alt.clone(),
                    caption: pic.caption.clone(),
                    web: pic.web,
                    host: pic.host.clone(),
                })
                .collect(),
        },
        LineContent::Header(h) => ExtNodeDto::Header {
            title: h.title.clone(),
            text: h.text.clone(),
            button: h.button.as_ref().map(|b| Box::new(convert_control(b))),
        },
        LineContent::Tabs(t) => ExtNodeDto::Tabs {
            label: t.label.clone(),
            selected: t.selected.clone(),
            items: t
                .items
                .iter()
                .map(|item| ExtTabItemDto {
                    label: item.label.clone(),
                    icon: item.icon.clone(),
                    view_id: item.target.view.clone(),
                    params: variant_map_to_serde_json(&item.target.params),
                    selected: item.selected,
                })
                .collect(),
        },
        LineContent::Timer(t) => ExtNodeDto::Timer {
            stop_label: t.stop.clone(),
        },
        LineContent::Pager(p) => ExtNodeDto::Pager {
            title: p.title.clone(),
            previous: p.previous.as_ref().map(|s| {
                Box::new(ExtPagerStepDto {
                    label: s.label.clone(),
                    view_id: s.target.view.clone(),
                    params: variant_map_to_serde_json(&s.target.params),
                })
            }),
            next: p.next.as_ref().map(|s| {
                Box::new(ExtPagerStepDto {
                    label: s.label.clone(),
                    view_id: s.target.view.clone(),
                    params: variant_map_to_serde_json(&s.target.params),
                })
            }),
            reset: p.reset.as_ref().map(|s| {
                Box::new(ExtPagerStepDto {
                    label: s.label.clone(),
                    view_id: s.target.view.clone(),
                    params: variant_map_to_serde_json(&s.target.params),
                })
            }),
        },
        LineContent::BuiltinSlot(b) => ExtNodeDto::BuiltinSlot {
            slot: b.slot.clone(),
            fallback: b.fallback.clone(),
        },
        LineContent::TableHead(_)
        | LineContent::TableRow(_)
        | LineContent::HeatmapHead(_)
        | LineContent::HeatmapRow(_) => ExtNodeDto::Divider,
    }
}

/// Converts a parsed `viewtree::Line` list into a nested `ExtNodeDto::Stack`, reconstructing
/// `Card`, `Table`, and `Heatmap` groupings cleanly.
pub(super) fn view_lines_to_ast(lines: &[Line]) -> ExtNodeDto {
    let mut children: Vec<ExtNodeDto> = Vec::new();
    let mut plain_run: Vec<&LineContent> = Vec::new();
    let mut card_run: Vec<&LineContent> = Vec::new();

    let flush_plain = |run: &mut Vec<&LineContent>, out: &mut Vec<ExtNodeDto>| {
        if !run.is_empty() {
            out.extend(convert_lines_slice(run));
            run.clear();
        }
    };
    let flush_card = |run: &mut Vec<&LineContent>, out: &mut Vec<ExtNodeDto>| {
        if !run.is_empty() {
            out.push(ExtNodeDto::Card {
                children: convert_lines_slice(run),
            });
            run.clear();
        }
    };

    for line in lines {
        match line.card {
            CardPart::None => {
                flush_card(&mut card_run, &mut children);
                plain_run.push(&line.content);
            }
            CardPart::Only => {
                flush_plain(&mut plain_run, &mut children);
                flush_card(&mut card_run, &mut children);
                let content_ref = &line.content;
                let inner = convert_lines_slice(std::slice::from_ref(&content_ref));
                children.push(ExtNodeDto::Card { children: inner });
            }
            CardPart::First => {
                flush_plain(&mut plain_run, &mut children);
                flush_card(&mut card_run, &mut children);
                card_run.push(&line.content);
            }
            CardPart::Middle => {
                flush_plain(&mut plain_run, &mut children);
                card_run.push(&line.content);
            }
            CardPart::Last => {
                flush_plain(&mut plain_run, &mut children);
                card_run.push(&line.content);
                flush_card(&mut card_run, &mut children);
            }
        }
    }
    flush_plain(&mut plain_run, &mut children);
    flush_card(&mut card_run, &mut children);

    ExtNodeDto::Stack { children }
}

pub(super) fn extract_view_title(root: &ExtNodeDto, fallback: &str) -> String {
    if let ExtNodeDto::Stack { children } = root {
        for child in children {
            match child {
                ExtNodeDto::Header { title, .. } if !title.trim().is_empty() => {
                    return title.clone();
                }
                ExtNodeDto::Heading { text, .. } if !text.trim().is_empty() => {
                    return text.clone();
                }
                _ => {}
            }
        }
    }
    fallback.to_owned()
}

// ---------------------------------------------------------------------------
// Localized labels for built-in extensions and views
// ---------------------------------------------------------------------------

/// A built-in extension's name in the interface's language, from the one table of the built-in
/// titles (`brulion-app-shell`'s `builtin_extension_title`): the list of extensions says what the
/// sidebar, the settings and the extension's own page say.
pub(super) fn builtin_name(id: &str, locale: &str) -> String {
    let lang = match locale {
        "pl" => UiLanguage::Pl,
        "de" => UiLanguage::De,
        _ => UiLanguage::En,
    };
    builtin_extension_title(id, lang)
}

pub(super) fn builtin_description(id: &str, locale: &str) -> String {
    match (id, locale) {
        ("silownia", "pl") => {
            "Dziennik siłowni, plany treningowe, progresja, objętość, waga i katalog 879 ćwiczeń."
                .to_owned()
        }
        ("silownia", "de") => {
            "Trainingslogbuch, Pläne, Fortschritt, Volumen, Körpergewicht und 879 Übungen."
                .to_owned()
        }
        ("silownia", _) => {
            "Gym workout log, training plans, progress charts, weekly volume, body weight, and 879 exercises."
                .to_owned()
        }
        ("nawyki", "pl") => {
            "Śledzenie nawyków w dzienniku, widok miesiąca i serie dni.".to_owned()
        }
        ("nawyki", "de") => {
            "Gewohnheitstracker im Tagebuch, Monatsansicht und Serien.".to_owned()
        }
        ("nawyki", _) => {
            "Daily habit tracking in journal notes, monthly grid, and streaks.".to_owned()
        }
        ("fiszki", "pl") => {
            "Powtórki rozłożone w czasie FSRS-6 dla fiszek i notatek z notesu.".to_owned()
        }
        ("fiszki", "de") => {
            "FSRS-6 Lernkarten-Wiederholung aus Notizbuch-Seiten.".to_owned()
        }
        ("fiszki", _) => {
            "FSRS-6 spaced-repetition flashcards and note reviews extracted from your vault."
                .to_owned()
        }
        ("asystent", "pl") => {
            "Wbudowany asystent AI notesu z narzędziami do czytania i pisania notatek.".to_owned()
        }
        ("asystent", "de") => {
            "Integrierter KI-Assistent mit Lese- und Schreibwerkzeugen für das Notizbuch.".to_owned()
        }
        ("asystent", _) => {
            "Built-in notebook AI assistant with tools for reading and editing notes.".to_owned()
        }
        _ => String::new(),
    }
}

pub(super) fn localized_view_title(ext_id: &str, view: &ViewInfo, locale: &str) -> String {
    if !view.label.trim().is_empty() {
        return view.label.clone();
    }
    match (ext_id, view.name.as_str(), locale) {
        ("silownia", "today", "pl") => "Dziś".to_owned(),
        ("silownia", "today", "de") => "Heute".to_owned(),
        ("silownia", "today", _) => "Today".to_owned(),
        ("silownia", "progress", "pl") => "Postęp".to_owned(),
        ("silownia", "progress", "de") => "Fortschritt".to_owned(),
        ("silownia", "progress", _) => "Progress".to_owned(),
        ("silownia", "volume", "pl") => "Objętość".to_owned(),
        ("silownia", "volume", "de") => "Volumen".to_owned(),
        ("silownia", "volume", _) => "Volume".to_owned(),
        ("silownia", "weight", "pl") => "Waga".to_owned(),
        ("silownia", "weight", "de") => "Gewicht".to_owned(),
        ("silownia", "weight", _) => "Weight".to_owned(),
        ("silownia", "catalog", "pl") => "Katalog ćwiczeń".to_owned(),
        ("silownia", "catalog", "de") => "Übungskatalog".to_owned(),
        ("silownia", "catalog", _) => "Exercise Catalog".to_owned(),
        ("silownia", "exercise", "pl") => "Ćwiczenie".to_owned(),
        ("silownia", "exercise", "de") => "Übung".to_owned(),
        ("silownia", "exercise", _) => "Exercise".to_owned(),
        ("nawyki", "month", "pl") => "Miesiąc".to_owned(),
        ("nawyki", "month", "de") => "Monat".to_owned(),
        ("nawyki", "month", _) => "Month".to_owned(),
        ("nawyki", "dzien", "pl") => "Dziś".to_owned(),
        ("nawyki", "dzien", "de") => "Heute".to_owned(),
        ("nawyki", "dzien", _) => "Today".to_owned(),
        ("fiszki", "decks", "pl") => "Talie".to_owned(),
        ("fiszki", "decks", "de") => "Stapel".to_owned(),
        ("fiszki", "decks", _) => "Decks".to_owned(),
        ("fiszki", "review", "pl") => "Powtórka".to_owned(),
        ("fiszki", "review", "de") => "Lernen".to_owned(),
        ("fiszki", "review", _) => "Review".to_owned(),
        ("fiszki", "stats", "pl") => "Statystyki".to_owned(),
        ("fiszki", "stats", "de") => "Statistik".to_owned(),
        ("fiszki", "stats", _) => "Statistics".to_owned(),
        ("fiszki", "notes", "pl") => "Notatki".to_owned(),
        ("fiszki", "notes", "de") => "Notizen".to_owned(),
        ("fiszki", "notes", _) => "Notes".to_owned(),
        _ => view.name.clone(),
    }
}

pub(super) fn view_sort_priority(ext_id: &str, view_name: &str) -> usize {
    match (ext_id, view_name) {
        ("silownia", "today") => 0,
        ("silownia", "progress") => 1,
        ("silownia", "volume") => 2,
        ("silownia", "weight") => 3,
        ("silownia", "catalog") => 4,
        ("silownia", "exercise") => 5,
        ("nawyki", "month") => 0,
        ("nawyki", "dzien") => 1,
        ("fiszki", "decks") => 0,
        ("fiszki", "review") => 1,
        ("fiszki", "stats") => 2,
        ("fiszki", "notes") => 3,
        _ => 100,
    }
}

pub(super) fn resolve_view_id(
    ext_id: &str,
    requested: Option<&str>,
    views: &[ViewInfo],
) -> Option<String> {
    if let Some(req) = requested.map(str::trim).filter(|s| !s.is_empty())
        && views.iter().any(|v| v.extension == ext_id && v.name == req)
    {
        return Some(req.to_owned());
    }
    let mut matching: Vec<&ViewInfo> = views.iter().filter(|v| v.extension == ext_id).collect();
    matching.sort_by(|a, b| {
        view_sort_priority(ext_id, &a.name)
            .cmp(&view_sort_priority(ext_id, &b.name))
            .then_with(|| a.name.cmp(&b.name))
    });
    matching.first().map(|v| v.name.clone())
}

pub(super) fn variant_as_f64(value: &Variant) -> Option<f64> {
    match value {
        Variant::Int(n) => Some(*n as f64),
        Variant::Double(d) if d.is_finite() => Some(*d),
        Variant::String(s) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        _ => None,
    }
}

pub(super) fn parse_question_field(item: &Variant, idx: usize) -> ExtQuestionFieldDto {
    let field = item.to_map();
    let key = field
        .get("key")
        .map(Variant::to_qstring)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("field_{idx}"));
    let label = field
        .get("label")
        .map(Variant::to_qstring)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| key.clone());
    let raw_val = field.get("value");
    let explicit_kind = field
        .get("kind")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let kind = if !explicit_kind.is_empty() {
        explicit_kind
    } else if matches!(raw_val, Some(Variant::Int(_) | Variant::Double(_)))
        || field.contains_key("step")
        || field.contains_key("min")
        || field.contains_key("max")
    {
        "number".to_owned()
    } else {
        "text".to_owned()
    };
    let placeholder = field
        .get("placeholder")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let unit = field
        .get("unit")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let value = raw_val
        .filter(|v| !v.is_null())
        .map(Variant::to_qstring)
        .unwrap_or_default();
    let number_value = if kind == "number" {
        raw_val.and_then(variant_as_f64).unwrap_or(0.0)
    } else {
        0.0
    };
    let text_value = if kind == "number" {
        String::new()
    } else {
        value.clone()
    };
    let options = field
        .get("options")
        .map(VariantExt::to_list)
        .unwrap_or_default()
        .iter()
        .map(Variant::to_qstring)
        .collect();
    let min = field.get("min").and_then(variant_as_f64);
    let max = field.get("max").and_then(variant_as_f64);
    let step = field.get("step").and_then(variant_as_f64);

    ExtQuestionFieldDto {
        key,
        label,
        kind,
        placeholder,
        unit,
        text_value,
        number_value,
        value,
        options,
        min,
        max,
        step,
    }
}

pub(super) struct ActionFeedback {
    pub(super) toast: Option<String>,
    pub(super) toast_tone: Option<String>,
    pub(super) open_page: Option<String>,
}

pub(super) fn extract_action_feedback(result: &CallResult) -> ActionFeedback {
    if result.ok() {
        match &result.value {
            Variant::String(s) if !s.trim().is_empty() => {
                return ActionFeedback {
                    toast: Some(s.clone()),
                    toast_tone: Some("neutral".to_owned()),
                    open_page: None,
                };
            }
            Variant::Map(map) => {
                let message = map
                    .get("message")
                    .map(Variant::to_qstring)
                    .filter(|s| !s.trim().is_empty());
                let tone = map
                    .get("tone")
                    .map(Variant::to_qstring)
                    .filter(|s| !s.trim().is_empty());
                let open_page = map
                    .get("button")
                    .map(VariantExt::to_map)
                    .and_then(|btn| btn.get("page").map(Variant::to_qstring))
                    .filter(|s| !s.trim().is_empty());
                if message.is_some() || open_page.is_some() {
                    return ActionFeedback {
                        toast: message,
                        toast_tone: tone,
                        open_page,
                    };
                }
            }
            _ => {}
        }
    }
    // `brulion.notify` delivers independently via OS notifications, Notification Center, and
    // `brulion://extension-notify`, so we never fall back to `notices.first()` as a fake toast.
    ActionFeedback {
        toast: None,
        toast_tone: None,
        open_page: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions_vm::dto::ExtViewResultDto;

    #[test]
    fn builtin_slot_converts_and_serializes_with_polish_utf8_and_optional_fallback() {
        let lines = vec![
            Line {
                content: LineContent::BuiltinSlot(viewtree::BuiltinSlot {
                    slot: "page.footer".into(),
                    fallback: "Stopka ąćęłńóśźż".into(),
                }),
                card: CardPart::None,
            },
            Line {
                content: LineContent::BuiltinSlot(viewtree::BuiltinSlot {
                    slot: "page.header".into(),
                    fallback: String::new(),
                }),
                card: CardPart::None,
            },
        ];
        let ast = view_lines_to_ast(&lines);
        let json = serde_json::to_value(&ast).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "type": "stack",
                "children": [
                    {
                        "type": "builtinSlot",
                        "slot": "page.footer",
                        "fallback": "Stopka ąćęłńóśźż"
                    },
                    {
                        "type": "builtinSlot",
                        "slot": "page.header"
                    }
                ]
            })
        );

        let view = ExtViewResultDto {
            extension_id: "demo".into(),
            view_id: "wrap".into(),
            title: "Demo".into(),
            generation: 4,
            root: ast,
            logs: Vec::new(),
            elapsed_ms: 1,
            timer: None,
            error: None,
        };
        let view_json = serde_json::to_value(&view).unwrap();
        assert_eq!(view_json["generation"], 4);
    }
}
