//! An extension's settings (`brulion.settings`, `brulion.setting`, `brulion.setSetting`;
//! docs/EXTENSIONS.md "Settings"): declared once with a kind, a label and a default, kept by the
//! host per device, read with the default where the stored value does not fit.

use std::rc::Rc;

use mlua::Value;

use super::Shared;
use super::api::{ApiResult, Ctx, arg_string, arg_value, is_none, is_table};
use crate::convert::type_name;
use crate::host::{Variant, VariantExt, VariantMap};
use crate::text::{QuestionLimits, cut_text};

fn is_setting_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn is_icon_name(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether `value` is one a declared setting can hold.
fn fits_setting(field: &VariantMap, value: &Variant) -> bool {
    let kind = field
        .get("kind")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if kind == "button" || kind == "heading" {
        return false; // (no value: a button runs a command, a heading titles the settings below it)
    }
    if kind == "number" {
        if !value.is_number() || !value.to_f64().is_finite() {
            return false;
        }
        let number = value.to_f64();
        return field.get("min").is_none_or(|m| number >= m.to_f64())
            && field.get("max").is_none_or(|m| number <= m.to_f64());
    }
    if kind == "toggle" {
        return matches!(value, Variant::Bool(_));
    }
    if kind == "choice" {
        return value.is_text()
            && field
                .get("options")
                .map(Variant::to_string_list)
                .unwrap_or_default()
                .contains(&value.to_qstring());
    }
    value.is_text()
        && brulion_util::strings::utf16_len(&value.to_qstring()) <= QuestionLimits::SETTING_TEXT
}

/// What a declared setting holds, for an error: "a number from 1 to 10", "one of its options".
fn setting_wants(field: &VariantMap) -> String {
    let kind = field
        .get("kind")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if kind == "number" {
        if !field.contains_key("min") && !field.contains_key("max") {
            return "a number".into();
        }
        let bound = |name: &str, none: &str| {
            field
                .get(name)
                .map_or_else(|| none.to_string(), |v| brulion_qt::number_g(v.to_f64(), 6))
        };
        return format!(
            "a number from {} to {}",
            bound("min", "−∞"),
            bound("max", "∞")
        );
    }
    match kind.as_str() {
        "toggle" => "true or false".into(),
        "choice" => "one of its options".into(),
        _ => "a text".into(),
    }
}

fn text_of(map: &VariantMap, key: &str) -> String {
    map.get(key).map(Variant::to_qstring).unwrap_or_default()
}

/// A setting as `brulion.settings` declares it, checked and normalized.
fn setting_field(value: &Variant, index: usize) -> Result<VariantMap, String> {
    let Variant::Map(map) = value else {
        return Err(format!(
            "setting {index} must be a table {{ key = …, label = …, value = … }}"
        ));
    };
    let key = text_of(map, "key");
    if !map.get("key").is_some_and(Variant::is_text) || !is_setting_key(&key) {
        return Err(format!(
            "setting {index} needs a key of letters, digits, - and _ (at most 64)"
        ));
    }
    let initial = map.get("value").cloned().unwrap_or(Variant::Null);
    let valid = !matches!(initial, Variant::Null);
    let mut kind = text_of(map, "kind");
    if kind.is_empty() {
        kind = if map.contains_key("options") {
            "choice"
        } else if matches!(initial, Variant::Bool(_)) {
            "toggle"
        } else if initial.is_number()
            || (!valid && (map.contains_key("min") || map.contains_key("max")))
        {
            "number"
        } else {
            "text"
        }
        .into();
    }
    if !["number", "text", "toggle", "choice", "button", "heading"].contains(&kind.as_str()) {
        return Err(format!(
            "the setting \"{key}\": kind is \"number\", \"text\", \"toggle\", \"choice\", \"button\" or \"heading\""
        ));
    }
    let mut field = VariantMap::new();
    field.insert("key".into(), Variant::String(key.clone()));
    field.insert("kind".into(), Variant::String(kind.clone()));
    let label = brulion_qt::simplified(&text_of(map, "label"));
    field.insert(
        "label".into(),
        Variant::String(cut_text(
            if label.is_empty() { &key } else { &label },
            QuestionLimits::LABEL,
        )),
    );
    field.insert(
        "description".into(),
        Variant::String(cut_text(
            &brulion_qt::simplified(&text_of(map, "description")),
            300,
        )),
    );
    let flag = |name: &str| -> (bool, bool) {
        let v = map.get(name);
        (
            v.is_some_and(VariantExt::to_bool),
            v.is_none_or(|v| matches!(v, Variant::Null | Variant::Bool(_))),
        )
    };
    match kind.as_str() {
        "heading" => {
            // (A title over the settings that follow it: nothing else.)
        }
        "button" => {
            // A button that runs one of the extension's commands (checked once its top level has
            // run: the command may come further down).
            let command = map.get("command");
            if !command.is_some_and(Variant::is_text) || text_of(map, "command").is_empty() {
                return Err(format!(
                    "the setting \"{key}\": a button needs the name of one of the extension's commands (command = …)"
                ));
            }
            field.insert("command".into(), Variant::String(text_of(map, "command")));
            field.insert(
                "button".into(),
                Variant::String(cut_text(
                    &brulion_qt::simplified(&text_of(map, "button")),
                    60,
                )),
            );
            let icon = text_of(map, "icon");
            if !icon.is_empty() && !is_icon_name(&icon) {
                return Err(format!(
                    "the setting \"{key}\": icon names one of the app's icons (\"play\", \"trash-2\")"
                ));
            }
            field.insert("icon".into(), Variant::String(icon));
            let tone = text_of(map, "tone");
            if !tone.is_empty() && tone != "accent" && tone != "danger" {
                return Err(format!(
                    "the setting \"{key}\": tone is \"accent\" or \"danger\""
                ));
            }
            field.insert("tone".into(), Variant::String(tone));
        }
        "number" => {
            if valid && !initial.is_number() {
                return Err(format!("the setting \"{key}\": its value must be a number"));
            }
            let mut step = map.get("step").map_or(1.0, VariantExt::to_f64);
            if !step.is_finite() || step <= 0.0 {
                step = 1.0;
            }
            for bound in ["min", "max"] {
                let Some(v) = map.get(bound) else { continue };
                if matches!(v, Variant::Null) {
                    continue;
                }
                if !v.is_number() || !v.to_f64().is_finite() {
                    return Err(format!("the setting \"{key}\": {bound} must be a number"));
                }
                field.insert(bound.into(), Variant::Double(v.to_f64()));
            }
            if let (Some(lo), Some(hi)) = (field.get("min"), field.get("max")) {
                if lo.to_f64() > hi.to_f64() {
                    return Err(format!("the setting \"{key}\": min is more than max"));
                }
            }
            let start = if valid {
                initial.clone()
            } else if let Some(min) = field.get("min") {
                Variant::Double(min.to_f64())
            } else {
                Variant::Int(0)
            };
            field.insert("value".into(), start.clone());
            if !fits_setting(&field, &start) {
                return Err(format!(
                    "the setting \"{key}\": its value must be between min and max"
                ));
            }
            field.insert("step".into(), Variant::Double(step));
            field.insert(
                "unit".into(),
                Variant::String(cut_text(&brulion_qt::simplified(&text_of(map, "unit")), 20)),
            );
        }
        "toggle" => {
            if valid && !matches!(initial, Variant::Bool(_)) {
                return Err(format!(
                    "the setting \"{key}\": its value must be true or false"
                ));
            }
            field.insert("value".into(), Variant::Bool(initial.to_bool()));
        }
        "choice" => {
            let mut options: Vec<String> = Vec::new();
            for o in map
                .get("options")
                .map(VariantExt::to_list)
                .unwrap_or_default()
            {
                if !o.is_text()
                    || brulion_util::strings::utf16_len(&o.to_qstring()) > QuestionLimits::LABEL
                {
                    return Err(format!(
                        "the setting \"{key}\": its options are texts of at most {} characters",
                        QuestionLimits::LABEL
                    ));
                }
                if !options.contains(&o.to_qstring()) {
                    options.push(o.to_qstring());
                }
            }
            if options.is_empty() || options.len() > 50 {
                return Err(format!("the setting \"{key}\" needs 1 to 50 options"));
            }
            if valid && !options.contains(&initial.to_qstring()) {
                return Err(format!(
                    "the setting \"{key}\": its value must be one of its options"
                ));
            }
            let start = if valid {
                initial.to_qstring()
            } else {
                options[0].clone()
            };
            field.insert("options".into(), Variant::StringList(options));
            field.insert("value".into(), Variant::String(start));
        }
        _ => {
            if valid && !initial.is_text() {
                return Err(format!("the setting \"{key}\": its value must be a text"));
            }
            field.insert(
                "value".into(),
                Variant::String(cut_text(
                    &initial.to_qstring(),
                    QuestionLimits::SETTING_TEXT,
                )),
            );
            field.insert(
                "placeholder".into(),
                Variant::String(cut_text(
                    &brulion_qt::simplified(&text_of(map, "placeholder")),
                    QuestionLimits::LABEL,
                )),
            );
            let (multiline, multiline_ok) = flag("multiline");
            let (secret, secret_ok) = flag("secret");
            if !multiline_ok || !secret_ok {
                return Err(format!(
                    "the setting \"{key}\": multiline and secret are true or false"
                ));
            }
            if multiline && secret {
                return Err(format!(
                    "the setting \"{key}\": a secret is one line (not multiline)"
                ));
            }
            field.insert("multiline".into(), Variant::Bool(multiline));
            field.insert("secret".into(), Variant::Bool(secret));
        }
    }
    Ok(field)
}

impl Shared {
    /// The extension's settings as `brulion.setting` reads them.
    pub(crate) fn setting_values(&self, extension: &str) -> VariantMap {
        let host = self.host.clone();
        let mut values = host.borrow_mut().settings(extension);
        let fields: Vec<Variant> = self
            .st
            .borrow()
            .loaded
            .get(extension)
            .map(|l| l.settings.clone())
            .unwrap_or_default();
        for f in fields {
            let field = f.to_map();
            let key = text_of(&field, "key");
            let kind = text_of(&field, "kind");
            if kind == "button" || kind == "heading" {
                continue; // (no value of its own)
            }
            let current = values.get(&key).cloned().unwrap_or(Variant::Null);
            if !fits_setting(&field, &current) {
                values.insert(key, field.get("value").cloned().unwrap_or(Variant::Null));
            }
        }
        values
    }
}

pub(crate) fn settings(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    if !sh.st.borrow().loaded.contains_key(c.ext) {
        return Err("brulion.settings: no such extension".into());
    }
    if !is_none(a, 0) {
        sh.may_change("brulion.settings")?;
        if !is_table(a, 0) {
            return Err("brulion.settings: argument 1 must be a list of settings".into());
        }
        let value = arg_value(a, 0, "brulion.settings")?;
        if !matches!(value, Variant::List(_)) && !matches!(&value, Variant::Map(m) if m.is_empty())
        {
            return Err("brulion.settings: argument 1 must be a list of settings".into());
        }
        let list = value.to_list();
        if list.len() > QuestionLimits::SETTINGS {
            return Err(format!(
                "brulion.settings: at most {} settings",
                QuestionLimits::SETTINGS
            ));
        }
        let mut fields: Vec<Variant> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        for (i, item) in list.iter().enumerate() {
            let field = setting_field(item, i + 1).map_err(|e| format!("brulion.settings: {e}"))?;
            let key = text_of(&field, "key");
            if keys.contains(&key) {
                return Err(format!(
                    "brulion.settings: the key \"{key}\" is there twice"
                ));
            }
            keys.push(key.clone());
            let command = text_of(&field, "command");
            if !command.is_empty()
                && !sh.st.borrow().loading
                && !sh
                    .st
                    .borrow()
                    .commands
                    .contains_key(&format!("{}/{command}", c.ext))
            {
                return Err(format!(
                    "brulion.settings: the button \"{key}\" runs \"{command}\", which is no command of this extension"
                ));
            }
            fields.push(Variant::Map(field));
        }
        if let Some(l) = sh.st.borrow_mut().loaded.get_mut(c.ext) {
            l.settings = fields;
        }
    }
    let values = sh.setting_values(c.ext);
    let v = crate::convert::push_map(c.lua, &values).map_err(|e| e.to_string())?;
    Ok(vec![v])
}

pub(crate) fn setting(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let key = arg_string(a, 0, "brulion.setting")?;
    let value = sh
        .setting_values(c.ext)
        .get(&key)
        .cloned()
        .unwrap_or(Variant::Null);
    let v = crate::convert::push_variant(c.lua, &value, 0).map_err(|e| e.to_string())?;
    Ok(vec![v])
}

pub(crate) fn set_setting(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let key = arg_string(a, 0, "brulion.setSetting")?;
    if !is_setting_key(&key) {
        return Err("brulion.setSetting: a key is letters, digits, - and _ (at most 64)".into());
    }
    sh.may_change("brulion.setSetting")?;
    match a.get(1) {
        None
        | Some(
            Value::Nil
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::Number(_)
            | Value::String(_),
        ) => {}
        Some(other) => {
            return Err(format!(
                "brulion.setSetting: a setting is a text, a number or true / false, not {}",
                type_name(Some(other))
            ));
        }
    }
    let value = arg_value(a, 1, "brulion.setSetting")?;
    if let Variant::String(s) = &value {
        if brulion_util::strings::utf16_len(s) > QuestionLimits::SETTING_TEXT {
            return Err(format!(
                "brulion.setSetting: a text of at most {} characters",
                QuestionLimits::SETTING_TEXT
            ));
        }
    }
    if let Variant::Double(d) = &value {
        if !d.is_finite() {
            return Err("brulion.setSetting: the number is none".into());
        }
    }
    let fields: Vec<Variant> = sh
        .st
        .borrow()
        .loaded
        .get(c.ext)
        .map(|l| l.settings.clone())
        .unwrap_or_default();
    for f in fields {
        let field = f.to_map();
        if text_of(&field, "key") != key
            || matches!(value, Variant::Null)
            || fits_setting(&field, &value)
        {
            continue;
        }
        let kind = text_of(&field, "kind");
        if kind == "button" || kind == "heading" {
            return Err(format!(
                "brulion.setSetting: \"{key}\" is a {kind}: it has no value"
            ));
        }
        return Err(format!(
            "brulion.setSetting: \"{key}\" is {}",
            setting_wants(&field)
        ));
    }
    sh.host()
        .borrow_mut()
        .set_setting(c.ext, &key, &value)
        .map_err(|e| format!("brulion.setSetting: {e}"))?;
    Ok(Vec::new())
}
