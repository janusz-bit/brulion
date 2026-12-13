//! Declarative `brulion.ui.*` builders producing JSON AST trees compatible with
//! `brulion_extensions::viewtree::parse_view`.

use serde_json::{Map, Value, json};

pub fn column(children: Vec<Value>) -> Value {
    json!({ "type": "column", "children": children })
}

pub fn row(children: Vec<Value>) -> Value {
    json!({ "type": "row", "children": children })
}

pub fn card(children: Vec<Value>) -> Value {
    json!({ "type": "card", "children": children })
}

pub fn grid(columns: usize, children: Vec<Value>) -> Value {
    json!({ "type": "grid", "columns": columns, "children": children })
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
    json!({ "type": "stats", "items": items })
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
        m.insert("menu".into(), json!(items));
    }
    Value::Object(m)
}

pub fn menu(items: Vec<Value>, label: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("menu"));
    m.insert("items".into(), json!(items));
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
    json!({ "type": "table", "columns": columns, "rows": rows })
}

pub fn chart(kind: &str, title: &str, labels: Vec<String>, series: Vec<Value>) -> Value {
    json!({
        "type": "chart",
        "kind": kind,
        "title": title,
        "labels": labels,
        "series": series,
    })
}

pub fn tabs(items: Vec<Value>, selected: Option<&str>, label: Option<&str>) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("tabs"));
    m.insert("items".into(), json!(items));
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
    json!({ "type": "pictures", "items": items })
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
}
