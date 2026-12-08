//! App-level tools (`app_settings`, `change_setting`, `app_commands`, `run_app_command`,
//! `set_theme`, `add_button`, `notify_user`) offered when `ctx.appTools` is enabled for a
//! network model.

use brulion_plugin_sdk::prelude::*;

use crate::chat::{DECLINED, Session, app_changed, note_changed};
use crate::excerpt::{has_words, page_name, preview, squashed, whole};
use crate::i18n::{Locale, field_str, fold, parse_number, val_to_str};
use crate::tools::{check_report, confirm, is_extension_page};

fn value_text(v: &Value) -> String {
    match v {
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(val_to_str).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::String(s) => format!("\"{s}\""),
        other => val_to_str(other),
    }
}

fn setting_line(s: &Value) -> String {
    let key = field_str(s, "key");
    let val = s.get("value").unwrap_or(&Value::Null);
    let label = field_str(s, "label");
    let group = field_str(s, "group");
    let kind = field_str(s, "kind");
    let scope_note = if field_str(s, "scope") == "notebook" {
        ", the notebook's: every device of it"
    } else {
        ""
    };
    let mut line = format!(
        "{key} = {} — {label} ({group}, {kind}{scope_note})",
        value_text(val)
    );
    if let Some(opts) = s.get("options").and_then(Value::as_array)
        && !opts.is_empty()
    {
        let items: Vec<String> = opts.iter().map(val_to_str).collect();
        line.push_str("; one of: ");
        line.push_str(&items.join(", "));
    }
    if kind == "number"
        && let Some(min_v) = s.get("min")
        && !min_v.is_null()
    {
        let max_v = s.get("max").unwrap_or(&Value::Null);
        line.push_str(&format!("; {} … {}", val_to_str(min_v), val_to_str(max_v)));
    }
    line
}

fn setting_value(s: &Value, given: &Value) -> Option<Value> {
    let kind = field_str(s, "kind");
    match kind.as_str() {
        "toggle" => {
            if let Some(b) = given.as_bool() {
                return Some(Value::Bool(b));
            }
            let word = fold(val_to_str(given).trim());
            match word.as_str() {
                "true" | "on" | "yes" | "tak" | "1" => Some(Value::Bool(true)),
                "false" | "off" | "no" | "nie" | "0" => Some(Value::Bool(false)),
                _ => None,
            }
        }
        "number" => {
            let n = parse_number(given)?;
            if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
                Some(json!(n as i64))
            } else {
                Some(json!(n))
            }
        }
        "list" => {
            if given.is_array() {
                return Some(given.clone());
            }
            let items: Vec<Value> = val_to_str(given)
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| Value::String(p.to_string()))
                .collect();
            Some(Value::Array(items))
        }
        "choice" => {
            if let Some(opts) = s.get("options").and_then(Value::as_array) {
                let wanted = fold(val_to_str(given).trim());
                for o in opts {
                    let os = val_to_str(o);
                    if fold(&os) == wanted {
                        return Some(Value::String(os));
                    }
                }
                return None;
            }
            Some(Value::String(val_to_str(given).trim().to_string()))
        }
        _ => Some(Value::String(val_to_str(given).trim().to_string())),
    }
}

fn theme_lines(tokens: &Map<String, Value>, indent: &str, out: &mut Vec<String>) {
    let mut names: Vec<&String> = tokens
        .keys()
        .filter(|k| k.as_str() != "light" && k.as_str() != "dark")
        .collect();
    names.sort();
    for name in names {
        let v = &tokens[name];
        let mut text = val_to_str(v);
        if v.is_string() && (text.chars().any(|c| c.is_ascii_whitespace()) || text.contains("//")) {
            text = format!("\"{}\"", text.replace('"', ""));
        }
        out.push(format!("{indent}{name}: {text}"));
    }
}

fn theme_page_text(theme_tag: &str, about: &str, tokens: &Map<String, Value>) -> String {
    let mut lines = vec![
        "---".to_string(),
        format!("tags: [{theme_tag}]"),
        "---".to_string(),
        String::new(),
        about.to_string(),
        String::new(),
        "```theme".to_string(),
    ];
    theme_lines(tokens, "", &mut lines);
    for mode in ["light", "dark"] {
        if let Some(sub) = tokens.get(mode).and_then(Value::as_object)
            && !sub.is_empty()
        {
            lines.push(format!("{mode}:"));
            theme_lines(sub, "  ", &mut lines);
        }
    }
    lines.push("```".to_string());
    format!("{}\n", lines.join("\n"))
}

fn is_theme_page(page: &str) -> bool {
    let Some(info) = brulion::page(page).ok().flatten() else {
        return false;
    };
    info.get("tags")
        .and_then(Value::as_array)
        .is_some_and(|tags| {
            tags.iter()
                .any(|t| matches!(t.as_str(), Some("theme" | "motyw")))
        })
}

fn app_list(res: brulion::ApiResult<Value>) -> Result<Vec<Value>, String> {
    match res {
        Ok(Value::Array(items)) => Ok(items),
        Ok(_) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn is_button_place(place: &str) -> bool {
    matches!(
        place,
        "toolbar" | "sidebar" | "statusbar" | "pageMenu" | "tabMenu" | "bottomNav"
    )
}

/// Formats a string as a Lua/Luau double-quoted literal (matching `string.format("%q", s)`).
fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\{}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn run_app_tool(
    session: &mut Session,
    loc: &Locale,
    name: &str,
    input: &Value,
) -> Result<(String, bool), String> {
    match name {
        "app_settings" => {
            let _ = brulion::status(loc.ta.settings);
            let words_raw = field_str(input, "words");
            let words = words_raw.trim();
            let settings = match app_list(brulion::app::settings()) {
                Ok(list) => list,
                Err(why) => return Ok((why, true)),
            };
            let mut lines = Vec::new();
            for s in &settings {
                let haystack = format!(
                    "{} {} {}",
                    field_str(s, "key"),
                    field_str(s, "label"),
                    field_str(s, "group")
                );
                if words.is_empty() || has_words(&haystack, words) {
                    lines.push(setting_line(s));
                }
            }
            if lines.is_empty() {
                return Ok((
                    format!(
                        "No setting matches \"{words}\": call app_settings without words for all of them."
                    ),
                    false,
                ));
            }
            Ok((lines.join("\n"), false))
        }
        "change_setting" => {
            let key_raw = field_str(input, "key");
            let key = key_raw.trim();
            let settings = match app_list(brulion::app::settings()) {
                Ok(list) => list,
                Err(why) => return Ok((why, true)),
            };
            let Some(setting) = settings.iter().find(|s| field_str(s, "key") == key) else {
                return Ok((
                    format!("No setting \"{key}\": app_settings lists them."),
                    true,
                ));
            };
            let given = input.get("value").unwrap_or(&Value::Null);
            let Some(value) = setting_value(setting, given) else {
                return Ok((
                    format!(
                        "Not changed: {} is no value of {}",
                        value_text(given),
                        setting_line(setting)
                    ),
                    true,
                ));
            };
            if field_str(setting, "kind") == "number"
                && let Some(min_v) = setting.get("min").and_then(parse_number)
                && let Some(max_v) = setting.get("max").and_then(parse_number)
                && let Some(val_num) = parse_number(&value)
                && (val_num < min_v || val_num > max_v)
            {
                return Ok((
                    format!(
                        "Not changed: {} is outside {}",
                        val_to_str(&value),
                        setting_line(setting)
                    ),
                    true,
                ));
            }
            let cur_val = setting.get("value").unwrap_or(&Value::Null);
            if value_text(&value) == value_text(cur_val) {
                return Ok((
                    format!(
                        "Not changed: {key} is {} already. Tell the user it is so.",
                        value_text(&value)
                    ),
                    false,
                ));
            }
            let label = field_str(setting, "label");
            let what =
                loc.ta
                    .format_change_setting(&label, &value_text(cur_val), &value_text(&value));
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::app::set(key, value.clone()) {
                return Ok((format!("Not changed: {err}"), true));
            }
            let vt = value_text(&value);
            app_changed(session, format!("{key} → {vt}"));
            Ok((format!("Changed {key} ({label}) to {vt}."), false))
        }
        "app_commands" => {
            let _ = brulion::status(loc.ta.commands);
            let words_raw = field_str(input, "words");
            let words = words_raw.trim();
            let commands = match app_list(brulion::app::commands()) {
                Ok(list) => list,
                Err(why) => return Ok((why, true)),
            };
            let mut lines = Vec::new();
            for c in &commands {
                if lines.len() >= 40 {
                    break;
                }
                let id = field_str(c, "id");
                let enabled = c.get("enabled").and_then(Value::as_bool) != Some(false);
                let title = field_str(c, "title");
                let subtitle = field_str(c, "subtitle");
                let shortcut = field_str(c, "shortcut");
                if enabled
                    && !id.starts_with("ext.asystent.")
                    && has_words(&format!("{id} {title} {subtitle}"), words)
                {
                    let mut line = format!("{id} — {title}");
                    if !subtitle.is_empty() {
                        line.push_str(&format!(" ({subtitle})"));
                    }
                    if !shortcut.is_empty() {
                        line.push_str(&format!(" [{shortcut}]"));
                    }
                    lines.push(line);
                }
            }
            if lines.is_empty() {
                return Ok((
                    format!("No command of the app matches \"{words}\": try other words."),
                    false,
                ));
            }
            Ok((lines.join("\n"), false))
        }
        "run_app_command" => {
            let id_raw = field_str(input, "id");
            let id = id_raw.trim();
            let commands = match app_list(brulion::app::commands()) {
                Ok(list) => list,
                Err(why) => return Ok((why, true)),
            };
            let command = commands.iter().find(|c| field_str(c, "id") == id);
            let Some(command) = command else {
                return Ok((
                    format!("No command \"{id}\": app_commands lists them."),
                    true,
                ));
            };
            if id.starts_with("ext.asystent.") {
                return Ok((
                    format!("No command \"{id}\": app_commands lists them."),
                    true,
                ));
            }
            let title = field_str(command, "title");
            if command.get("enabled").and_then(Value::as_bool) == Some(false) {
                return Ok((format!("The command \"{title}\" cannot run now."), true));
            }
            if !confirm(session, &loc.ta.format_run_command(&title), loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::app::run(id) {
                return Ok((err, true));
            }
            app_changed(session, title.clone());
            Ok((
                format!("The command \"{title}\" runs once this answer is written."),
                false,
            ))
        }
        "set_theme" => {
            let title_raw = field_str(input, "name");
            let title = title_raw.trim();
            if title.is_empty() {
                return Ok(("A theme's name is needed.".into(), true));
            }
            let mut tokens = Map::new();
            if let Some(obj) = input.get("tokens").and_then(Value::as_object) {
                for (k, v) in obj {
                    tokens.insert(k.clone(), v.clone());
                }
            }
            for mode in ["light", "dark"] {
                if let Some(obj) = input.get(mode).and_then(Value::as_object)
                    && !obj.is_empty()
                {
                    tokens.insert(mode.into(), Value::Object(obj.clone()));
                }
            }
            if tokens.is_empty() {
                return Ok((
                    "No tokens given: give the colours, radii or fonts to set (tokens, light, dark).".into(),
                    true,
                ));
            }
            let check_res = brulion::app::theme(Some(Value::Object(tokens.clone())));
            let _ = brulion::app::theme(None);
            if let Err(err) = check_res {
                let clean = err
                    .split_once("brulion.app.theme: ")
                    .map_or(err.as_str(), |(_, rest)| rest);
                return Ok((
                    format!("Not written: {clean}. Fix the tokens and call it again."),
                    true,
                ));
            }
            let page = if title.contains('/') {
                title.to_string()
            } else {
                format!("{}{title}", loc.wa.theme_folder)
            };
            let before = brulion::read(&page).ok().flatten();
            if before.is_some() && !is_theme_page(&page) {
                return Ok((
                    format!("[[{page}]] is a page that is no theme: choose another name."),
                    true,
                ));
            }
            let about_raw = field_str(input, "description");
            let about = if about_raw.trim().is_empty() {
                loc.wa.theme_about
            } else {
                about_raw.trim()
            };
            let content = theme_page_text(loc.wa.theme_tag, about, &tokens);
            let what = if before.is_none() {
                loc.ta.format_create_theme(title, &preview(&content, loc.t))
            } else {
                loc.ta
                    .format_replace_theme(title, &preview(&content, loc.t))
            };
            if !confirm(session, &what, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::write(&page, &content) {
                return Ok((err, true));
            }
            note_changed(session, &page);
            let path = format!("{}.md", page.strip_suffix(".md").unwrap_or(&page));
            if let Err(why) = brulion::app::set("themePage", json!(path)) {
                return Ok((
                    format!(
                        "Wrote the theme page [[{page}]], but it could not be picked ({why}): tell the user to pick it in Settings → Appearance → Themes."
                    ),
                    false,
                ));
            }
            session.app.push(format!("themePage → {path}"));
            Ok((
                format!(
                    "Wrote the theme [[{page}]] and picked it for this notebook (Settings → Appearance → Themes lists it)."
                ),
                false,
            ))
        }
        "add_button" => {
            let label_sq = squashed(&field_str(input, "label"));
            let place_raw = field_str(input, "place");
            let place = if place_raw.trim().is_empty() {
                "toolbar"
            } else {
                place_raw.trim()
            };
            let icon_raw = field_str(input, "icon");
            let icon = if icon_raw.trim().is_empty() {
                "star"
            } else {
                icon_raw.trim()
            };
            let command_raw = field_str(input, "command");
            let command = command_raw.trim();
            let page_raw = field_str(input, "page");
            let page = page_raw.trim();

            if label_sq.is_empty() {
                return Ok(("A button's label is needed.".into(), true));
            }
            if !is_button_place(place) {
                return Ok((
                    format!(
                        "No place \"{place}\": toolbar, sidebar, statusbar, pageMenu, tabMenu or bottomNav."
                    ),
                    true,
                ));
            }
            if command.is_empty() == page.is_empty() {
                return Ok((
                    "Give either the command it runs (an id from app_commands) or the page it opens.".into(),
                    true,
                ));
            }
            if !command.is_empty() {
                let commands = match app_list(brulion::app::commands()) {
                    Ok(list) => list,
                    Err(why) => return Ok((why, true)),
                };
                if !commands.iter().any(|c| field_str(c, "id") == command) {
                    return Ok((
                        format!("No command \"{command}\": app_commands lists them."),
                        true,
                    ));
                }
            }
            let label = whole(&label_sq, 100);
            let what_arg = if !command.is_empty() {
                format!("run = {}", lua_quote(command))
            } else {
                format!("page = {}", lua_quote(page))
            };
            let code = format!(
                "brulion.app.contribute({}, {{ id = \"button\", label = {}, icon = {}, {} }})",
                lua_quote(place),
                lua_quote(label),
                lua_quote(icon),
                what_arg
            );
            let about = loc.wa.format_button_about(label);
            let desc = about.replace(['\r', '\n'], " ");
            let content = [
                "---",
                "tags: [extension]",
                "permissions: [app]",
                &format!("description: {desc}"),
                "---",
                "",
                &about,
                "",
                "```luau",
                &code,
                "```",
                "",
            ]
            .join("\n");

            let safe_label: String = label
                .chars()
                .map(|c| {
                    if matches!(c, '/' | '\\' | '#' | '[' | ']' | '|' | '^' | ':') {
                        ' '
                    } else {
                        c
                    }
                })
                .collect();
            let ext_page = format!(
                "{}{}{safe_label}",
                loc.wa.button_folder, loc.wa.button_prefix
            );
            let before = brulion::read(&ext_page).ok().flatten();
            if before.is_some() && !is_extension_page(&ext_page) {
                return Ok((
                    format!(
                        "[[{ext_page}]] is a page that is no extension: give the button another label."
                    ),
                    true,
                ));
            }
            let checked = brulion::check_extension(&ext_page, &content)?;
            let (report, failed) = check_report(&checked);
            if failed {
                return Ok((format!("Not written. {report}"), true));
            }
            let prompt = loc
                .ta
                .format_create_button(label, &ext_page, &preview(&content, loc.t));
            if !confirm(session, &prompt, loc.t)? {
                return Ok((DECLINED.into(), true));
            }
            if let Err(err) = brulion::write(&ext_page, &content) {
                return Ok((err, true));
            }
            note_changed(session, &ext_page);
            Ok((
                format!(
                    "Wrote the extension [[{ext_page}]] with the button. It shows once the user presses Run on its page (or in Settings → Extensions): tell them."
                ),
                false,
            ))
        }
        "notify_user" => {
            let text_raw = field_str(input, "text");
            let text = text_raw.trim();
            if text.is_empty() {
                return Ok(("A notification's text is needed.".into(), true));
            }
            let _ = brulion::status(loc.ta.notifying);
            let title_raw = field_str(input, "title");
            let title = if title_raw.trim().is_empty() {
                None
            } else {
                Some(title_raw.trim())
            };
            let page_norm = page_name(&field_str(input, "page"));
            let page = if page_norm.is_empty() {
                None
            } else {
                Some(page_norm.as_str())
            };
            let (shown, why) = brulion::notify(text, title, page)?;
            if !shown {
                return Ok((format!("Not notified: {why}."), false));
            }
            Ok(("Notified.".into(), false))
        }
        _ => Ok((format!("No tool named \"{name}\"."), true)),
    }
}
