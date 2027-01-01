//! Declarative `brulion.ui.*` builders producing JSON AST trees compatible with
//! `brulion_extensions::viewtree::parse_view`.

use serde_json::{Map, Value, json};

use crate::object;

fn container(kind: &str, children: Vec<Value>) -> Value {
    object([("type", kind.into()), ("children", Value::Array(children))])
}

pub fn column(children: Vec<Value>) -> Value {
    container("column", children)
}

pub fn row(children: Vec<Value>) -> Value {
    container("row", children)
}

pub fn card(children: Vec<Value>) -> Value {
    container("card", children)
}

pub fn grid(columns: usize, children: Vec<Value>) -> Value {
    object([
        ("type", "grid".into()),
        ("columns", columns.into()),
        ("children", Value::Array(children)),
    ])
}

pub fn heading(text: impl AsRef<str>) -> Value {
    json!({ "type": "heading", "text": text.as_ref() })
}

pub fn header(title: impl AsRef<str>, text: Option<&str>, button: Option<Value>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("header"));
    m.insert("title".into(), json!(title.as_ref()));
    if let Some(t) = text {
        m.insert("text".into(), json!(t));
    }
    if let Some(b) = button {
        m.insert("button".into(), b);
    }
    Value::Object(m)
}

pub fn text(text: impl AsRef<str>) -> Value {
    json!({ "type": "text", "text": text.as_ref(), "muted": false })
}

pub fn muted_text(text: impl AsRef<str>) -> Value {
    json!({ "type": "text", "text": text.as_ref(), "muted": true })
}

pub fn styled_text(
    text: impl AsRef<str>,
    muted: bool,
    icon: Option<&str>,
    tone: Option<&str>,
) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("text"));
    m.insert("text".into(), json!(text.as_ref()));
    m.insert("muted".into(), json!(muted));
    if let Some(i) = icon {
        m.insert("icon".into(), json!(i));
    }
    if let Some(t) = tone {
        m.insert("tone".into(), json!(t));
    }
    Value::Object(m)
}

pub fn link(page: impl AsRef<str>, label: Option<&str>, line: Option<i64>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("link"));
    m.insert("page".into(), json!(page.as_ref()));
    if let Some(l) = label {
        m.insert("label".into(), json!(l));
    }
    if let Some(ln) = line {
        m.insert("line".into(), json!(ln));
    }
    Value::Object(m)
}

pub fn button(
    label: impl AsRef<str>,
    action: impl AsRef<str>,
    args: Value,
    options: Option<Value>,
) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("button"));
    m.insert("label".into(), json!(label.as_ref()));
    m.insert("action".into(), json!(action.as_ref()));
    m.insert("args".into(), args);
    if let Some(Value::Object(opts)) = options {
        for (k, v) in opts {
            m.insert(k, v);
        }
    }
    Value::Object(m)
}

pub fn open(
    label: impl AsRef<str>,
    view: impl AsRef<str>,
    params: Value,
    options: Option<Value>,
) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("open"));
    m.insert("label".into(), json!(label.as_ref()));
    m.insert("view".into(), json!(view.as_ref()));
    m.insert("params".into(), params);
    if let Some(Value::Object(opts)) = options {
        for (k, v) in opts {
            m.insert(k, v);
        }
        m.insert("button".into(), json!(true));
    }
    Value::Object(m)
}

pub fn run(label: impl AsRef<str>, command: impl AsRef<str>, icon: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("run"));
    m.insert("label".into(), json!(label.as_ref()));
    m.insert("command".into(), json!(command.as_ref()));
    if let Some(i) = icon {
        m.insert("icon".into(), json!(i));
    }
    Value::Object(m)
}

pub fn markdown(text: impl AsRef<str>, options: Option<Value>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("markdown"));
    m.insert("text".into(), json!(text.as_ref()));
    if let Some(Value::Object(opts)) = options {
        for (k, v) in opts {
            m.insert(k, v);
        }
    }
    Value::Object(m)
}

pub fn stats(items: Vec<Value>) -> Value {
    object([("type", "stats".into()), ("items", Value::Array(items))])
}

pub fn divider() -> Value {
    json!({ "type": "divider" })
}

pub fn empty(title: impl AsRef<str>, text: impl AsRef<str>, icon: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("empty"));
    m.insert("title".into(), json!(title.as_ref()));
    m.insert("text".into(), json!(text.as_ref()));
    if let Some(i) = icon {
        m.insert("icon".into(), json!(i));
    }
    Value::Object(m)
}

pub fn check(
    state: &str,
    action: impl AsRef<str>,
    args: Value,
    label: Option<&str>,
    menu: Option<Vec<Value>>,
) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("check"));
    m.insert("checked".into(), json!(state == "done"));
    m.insert("state".into(), json!(state));
    m.insert("action".into(), json!(action.as_ref()));
    m.insert("args".into(), args);
    if let Some(l) = label {
        m.insert("label".into(), json!(l));
    }
    if let Some(items) = menu {
        m.insert("menu".into(), Value::Array(items));
    }
    Value::Object(m)
}

pub fn menu(items: Vec<Value>, label: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("menu"));
    m.insert("items".into(), Value::Array(items));
    if let Some(l) = label {
        m.insert("label".into(), json!(l));
    }
    Value::Object(m)
}

pub fn month(month_iso: impl AsRef<str>, days: Value, label: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("month"));
    m.insert("month".into(), json!(month_iso.as_ref()));
    m.insert("days".into(), days);
    if let Some(l) = label {
        m.insert("label".into(), json!(l));
    }
    Value::Object(m)
}

pub fn table(columns: Vec<String>, rows: Vec<Vec<Value>>) -> Value {
    let rows = rows.into_iter().map(Value::Array).collect();
    object([
        ("type", "table".into()),
        ("columns", columns.into()),
        ("rows", Value::Array(rows)),
    ])
}

pub fn chart(kind: &str, title: &str, labels: Vec<String>, series: Vec<Value>) -> Value {
    object([
        ("type", "chart".into()),
        ("kind", kind.into()),
        ("title", title.into()),
        ("labels", labels.into()),
        ("series", Value::Array(series)),
    ])
}

pub fn tabs(items: Vec<Value>, selected: Option<&str>, label: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("tabs"));
    m.insert("items".into(), Value::Array(items));
    if let Some(s) = selected {
        m.insert("selected".into(), json!(s));
    }
    if let Some(l) = label {
        m.insert("label".into(), json!(l));
    }
    Value::Object(m)
}

pub fn timer_banner(stop_label: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("timer"));
    if let Some(s) = stop_label {
        m.insert("stop".into(), json!(s));
    }
    Value::Object(m)
}

pub fn pager(
    title: impl AsRef<str>,
    previous: Option<Value>,
    next: Option<Value>,
    reset: Option<Value>,
) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("pager"));
    m.insert("title".into(), json!(title.as_ref()));
    if let Some(p) = previous {
        m.insert("previous".into(), p);
    }
    if let Some(n) = next {
        m.insert("next".into(), n);
    }
    if let Some(r) = reset {
        m.insert("reset".into(), r);
    }
    Value::Object(m)
}

pub fn stepper(spec: Value) -> Value {
    merge_type("stepper", spec)
}

pub fn input(spec: Value) -> Value {
    merge_type("input", spec)
}

pub fn select(spec: Value) -> Value {
    merge_type("select", spec)
}

pub fn slider(spec: Value) -> Value {
    merge_type("slider", spec)
}

pub fn date(spec: Value) -> Value {
    merge_type("date", spec)
}

pub fn toggle(spec: Value) -> Value {
    merge_type("toggle", spec)
}

pub fn progress(spec: Value) -> Value {
    merge_type("progress", spec)
}

pub fn heatmap(spec: Value) -> Value {
    merge_type("heatmap", spec)
}

pub fn pictures(items: Vec<Value>) -> Value {
    object([("type", "pictures".into()), ("items", Value::Array(items))])
}

/// Declarative `<BuiltIn />` placeholder rendered inside a `wrap` slot decorator.
pub fn builtin_slot(slot: impl AsRef<str>, fallback: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("builtinSlot"));
    m.insert("slot".into(), json!(slot.as_ref()));
    if let Some(f) = fallback {
        m.insert("fallback".into(), json!(f));
    }
    Value::Object(m)
}

fn merge_type(kind: &str, spec: Value) -> Value {
    let mut m = match spec {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    m.insert("type".into(), json!(kind));
    Value::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_emits_expected_node_shape() {
        let g = grid(2, vec![text("A"), text("B")]);
        assert_eq!(g["type"], "grid");
        assert_eq!(g["columns"], 2);
        assert_eq!(g["children"].as_array().map(Vec::len), Some(2));
    }

    /// A tree is built from its leaves up: a builder that copied what it is given would copy the
    /// whole tree again at every level.
    #[test]
    fn builders_move_what_they_are_given() {
        type Build = fn(Value) -> Value;
        let builders: [(Build, &str); 18] = [
            (|v| column(vec![v]), "/children/0"),
            (|v| row(vec![v]), "/children/0"),
            (|v| card(vec![v]), "/children/0"),
            (|v| grid(2, vec![v]), "/children/0"),
            (|v| header("Nawyki", None, Some(v)), "/button"),
            (|v| button("Dodaj", "add", v, None), "/args"),
            (|v| open("Otwórz", "month", v, None), "/params"),
            (|v| stats(vec![v]), "/items/0"),
            (|v| check("open", "set", v, None, None), "/args"),
            (
                |v| check("open", "set", json!({}), None, Some(vec![v])),
                "/menu/0",
            ),
            (|v| menu(vec![v], None), "/items/0"),
            (|v| month("2026-12", v, None), "/days"),
            (
                |v| table(vec!["Ćwiczenie".into()], vec![vec![v]]),
                "/rows/0/0",
            ),
            (|v| chart("bar", "Postęp", vec![], vec![v]), "/series/0"),
            (|v| tabs(vec![v], None, None), "/items/0"),
            (|v| pager("Grudzień", Some(v), None, None), "/previous"),
            (|v| pictures(vec![v]), "/items/0"),
            (progress, ""),
        ];
        for (build, place) in builders {
            let given = json!({ "label": "Zażółć gęślą jaźń" });
            let text = given["label"].as_str().map(str::as_ptr);
            let node = build(given);
            let moved = node.pointer(place).expect(place);
            assert_eq!(moved["label"], "Zażółć gęślą jaźń", "{node}");
            assert_eq!(moved["label"].as_str().map(str::as_ptr), text, "{node}");
        }
    }

    #[test]
    fn layout_and_text_builders_preserve_polish_utf8_and_optional_fields() {
        let tree = column(vec![
            header(
                "Zażółć gęślą jaźń",
                Some("Podtytuł ąćęłńóśźż"),
                Some(divider()),
            ),
            header("Bez opcji", None, None),
            row(vec![card(vec![
                heading("Nagłówek ĄĆĘŁŃÓŚŹŻ"),
                text("Zwykły tekst"),
                muted_text("Wyciszony"),
                styled_text("Ostrzeżenie", false, Some("alert"), Some("danger")),
                styled_text("Bez opcji", true, None, None),
            ])]),
            link("Notatki/Żółć.md", Some("Otwórz Żółć"), Some(42)),
            link("Dom.md", None, None),
            empty("Pusto", "Brak wpisów w łące", Some("inbox")),
            empty("Pusto 2", "Opis", None),
        ]);

        // Full JSON string round-trip must preserve Polish diacritics and special characters.
        let serialized = serde_json::to_string(&tree).expect("serialize UI tree");
        let reparsed: Value = serde_json::from_str(&serialized).expect("reparse UI tree");
        assert_eq!(reparsed, tree);

        let children = reparsed["children"].as_array().unwrap();
        assert_eq!(children[0]["type"], "header");
        assert_eq!(children[0]["title"], "Zażółć gęślą jaźń");
        assert_eq!(children[0]["text"], "Podtytuł ąćęłńóśźż");
        assert_eq!(children[0]["button"]["type"], "divider");

        assert!(children[1].get("text").is_none());
        assert!(children[1].get("button").is_none());

        let card_children = children[2]["children"][0]["children"].as_array().unwrap();
        assert_eq!(
            card_children[0],
            json!({ "type": "heading", "text": "Nagłówek ĄĆĘŁŃÓŚŹŻ" })
        );
        assert_eq!(card_children[1]["muted"], false);
        assert_eq!(card_children[2]["muted"], true);
        assert_eq!(card_children[3]["icon"], "alert");
        assert_eq!(card_children[3]["tone"], "danger");
        assert!(card_children[4].get("icon").is_none());
        assert!(card_children[4].get("tone").is_none());

        assert_eq!(children[3]["page"], "Notatki/Żółć.md");
        assert_eq!(children[3]["label"], "Otwórz Żółć");
        assert_eq!(children[3]["line"], 42);
        assert!(children[4].get("label").is_none());
        assert!(children[4].get("line").is_none());

        assert_eq!(children[5]["icon"], "inbox");
        assert!(children[6].get("icon").is_none());
    }

    #[test]
    fn interactive_builders_merge_options_and_handle_non_object_options_gracefully() {
        let btn = button(
            "Zapisz żółć",
            "save",
            json!({ "id": 7 }),
            Some(json!({ "primary": true, "icon": "check" })),
        );
        assert_eq!(btn["type"], "button");
        assert_eq!(btn["label"], "Zapisz żółć");
        assert_eq!(btn["action"], "save");
        assert_eq!(btn["args"], json!({ "id": 7 }));
        assert_eq!(btn["primary"], true);
        assert_eq!(btn["icon"], "check");

        // Non-object options are ignored without panicking.
        let btn_non_obj = button("OK", "ok", json!(null), Some(json!("ignored")));
        assert_eq!(btn_non_obj["type"], "button");
        assert!(btn_non_obj.get("primary").is_none());

        // `open` adds `"button": true` only when `options` is an object.
        let open_link = open("Kalendarz", "calendar", json!({}), None);
        assert!(open_link.get("button").is_none());
        let open_btn = open(
            "Otwórz ćwiczenie",
            "detail",
            json!({ "name": "Przysiad" }),
            Some(json!({ "tone": "accent" })),
        );
        assert_eq!(open_btn["button"], true);
        assert_eq!(open_btn["tone"], "accent");

        let run_node = run("Uruchom", "nawyki:add", Some("play"));
        assert_eq!(run_node["command"], "nawyki:add");
        assert_eq!(run_node["icon"], "play");
        assert!(run("Bez ikony", "cmd", None).get("icon").is_none());

        let md = markdown("**Gęślą jaźń**", Some(json!({ "compact": true })));
        assert_eq!(md["type"], "markdown");
        assert_eq!(md["text"], "**Gęślą jaźń**");
        assert_eq!(md["compact"], true);
    }

    #[test]
    fn check_data_and_form_builders_enforce_type_and_expected_shapes() {
        let done_chk = check(
            "done",
            "toggle",
            json!({ "day": "2026-12-19" }),
            Some("Zrobione"),
            Some(vec![json!({ "label": "Pomiń", "action": "skip" })]),
        );
        assert_eq!(done_chk["checked"], true);
        assert_eq!(done_chk["state"], "done");
        assert_eq!(done_chk["label"], "Zrobione");
        assert_eq!(done_chk["menu"].as_array().map(Vec::len), Some(1));

        let todo_chk = check("todo", "toggle", json!({}), None, None);
        assert_eq!(todo_chk["checked"], false);
        assert!(todo_chk.get("label").is_none());
        assert!(todo_chk.get("menu").is_none());

        assert_eq!(
            menu(vec![json!({"a": 1})], Some("Więcej"))["label"],
            "Więcej"
        );
        assert!(menu(vec![], None).get("label").is_none());

        let m = month("2026-12", json!({ "19": "done" }), Some("Grudzień"));
        assert_eq!(m["type"], "month");
        assert_eq!(m["month"], "2026-12");
        assert_eq!(m["label"], "Grudzień");

        let tbl = table(
            vec!["Ćwiczenie".into(), "Ciężar".into()],
            vec![vec![json!("Martwy ciąg"), json!(120)]],
        );
        assert_eq!(tbl["type"], "table");
        assert_eq!(tbl["columns"][0], "Ćwiczenie");
        assert_eq!(tbl["rows"][0][1], 120);

        let ch = chart(
            "bar",
            "Postęp ąćę",
            vec!["Pn".into(), "Wt".into()],
            vec![json!({ "name": "Seria", "values": [10, 12] })],
        );
        assert_eq!(ch["kind"], "bar");
        assert_eq!(ch["title"], "Postęp ąćę");

        let t = tabs(
            vec![json!({ "id": "a", "label": "Dziś" })],
            Some("a"),
            Some("Zakładki"),
        );
        assert_eq!(t["selected"], "a");
        assert_eq!(t["label"], "Zakładki");
        assert!(tabs(vec![], None, None).get("selected").is_none());

        assert_eq!(timer_banner(Some("Zatrzymaj"))["stop"], "Zatrzymaj");
        assert!(timer_banner(None).get("stop").is_none());

        let pg = pager(
            "Grudzień 2026",
            Some(json!("prev")),
            Some(json!("next")),
            Some(json!("today")),
        );
        assert_eq!(pg["title"], "Grudzień 2026");
        assert_eq!(pg["previous"], "prev");
        assert_eq!(pg["next"], "next");
        assert_eq!(pg["reset"], "today");
        assert!(pager("Solo", None, None, None).get("previous").is_none());

        assert_eq!(
            stats(vec![json!({ "label": "Seria", "value": 5 })])["type"],
            "stats"
        );
        assert_eq!(
            pictures(vec![json!({ "src": "a.png" })])["type"],
            "pictures"
        );

        // `merge_type` builders always overwrite `"type"` and accept non-object specs safely.
        assert_eq!(
            stepper(json!({ "type": "wrong", "value": 3 }))["type"],
            "stepper"
        );
        assert_eq!(stepper(json!({ "type": "wrong", "value": 3 }))["value"], 3);
        assert_eq!(input(json!(null)), json!({ "type": "input" }));
        assert_eq!(select(json!(["bad"])), json!({ "type": "select" }));
        assert_eq!(slider(json!({ "min": 0, "max": 10 }))["type"], "slider");
        assert_eq!(date(json!({ "value": "2026-12-19" }))["type"], "date");
        assert_eq!(toggle(json!({ "checked": true }))["type"], "toggle");
        assert_eq!(progress(json!({ "value": 0.75 }))["type"], "progress");
        assert_eq!(heatmap(json!({ "days": [] }))["type"], "heatmap");
    }

    #[test]
    fn builtin_slot_emits_expected_shape_and_preserves_utf8() {
        let plain = builtin_slot("page.footer", None);
        assert_eq!(
            plain,
            json!({ "type": "builtinSlot", "slot": "page.footer" })
        );
        assert!(plain.get("fallback").is_none());

        let with_fb = builtin_slot("page.footer", Some("Domyślna stopka ąćęłńóśźż"));
        assert_eq!(
            with_fb,
            json!({
                "type": "builtinSlot",
                "slot": "page.footer",
                "fallback": "Domyślna stopka ąćęłńóśźż"
            })
        );

        let wrapped = column(vec![
            card(vec![text("Dekorator ĄĆĘŁŃÓŚŹŻ")]),
            builtin_slot("agents.toolCard", Some("Karta narzędzia żółć")),
        ]);
        let roundtrip: Value =
            serde_json::from_str(&serde_json::to_string(&wrapped).expect("serialize"))
                .expect("deserialize");
        assert_eq!(roundtrip, wrapped);
        assert_eq!(roundtrip["children"][1]["type"], "builtinSlot");
        assert_eq!(roundtrip["children"][1]["slot"], "agents.toolCard");
        assert_eq!(roundtrip["children"][1]["fallback"], "Karta narzędzia żółć");
    }
}
