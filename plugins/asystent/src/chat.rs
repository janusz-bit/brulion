//! Multi-turn agentic `chat` command loop: manages conversation state, suspend/resume
//! calls to `brulion::ai` and `brulion::choose`, duplicate call suppression, idle loop
//! termination, and unmade-claim nudging.

use std::collections::{HashMap, HashSet};

use brulion_plugin_sdk::prelude::*;

use crate::excerpt::{call_key, change_key, claims_unmade, cut, cut_paged, excerpt, page_text};
use crate::i18n::{
    MAX_IDLE, MAX_PAGE, MAX_ROUNDS, current_locale, field_str, fold, parse_number, today_line,
};
use crate::tools::{is_changing_tool, is_reading_tool, run_tool, serving};

pub const DECLINED: &str = "The user declined this change.";
pub const REPEATED: &str = "The same call as before, with the same input: its result is above. Answer with what you have found, or try something else.";
pub const MADE: &str = "This change was made already, by the same call above (%s). Do not make it again: tell the user what you did.";
pub const MADE_LINE: &str = "This line was changed already, by your call above (%s): it reads \"%s\" now. Do not change it again: tell the user what you did.";
const NOT_YET: &str = "\n\n(Nothing is changed yet: no tool made a change for this question. If the user asked for one, make it now with its tool; otherwise answer without saying that you changed anything.)";

pub struct Made {
    pub page: String,
    pub result: String,
}

pub struct TaskChanged {
    pub page: String,
    pub text: String,
    pub words: String,
}

pub struct LineChanged {
    pub result: String,
    pub asked: String,
}

pub struct Session {
    pub all: bool,
    pub changed: Vec<String>,
    pub conversation: String,
    pub calls: HashSet<String>,
    pub writes: usize,
    pub last_page: String,
    pub made: HashMap<String, Made>,
    pub tasks: Vec<TaskChanged>,
    pub asked: String,
    pub lines: HashMap<String, LineChanged>,
    pub again: bool,
    pub declined: bool,
    pub already: bool,
    pub nudged: bool,
    pub refused: HashSet<String>,
    pub app_tools: bool,
    pub app: Vec<String>,
}

pub fn note_changed(session: &mut Session, page: &str) {
    session.writes += 1;
    session.last_page = page.to_string();
    let link = format!("[[{page}]]");
    if !session.changed.contains(&link) {
        session.changed.push(link);
    }
}

pub fn app_changed(session: &mut Session, what: String) {
    session.writes += 1;
    session.app.push(what);
}

pub fn run_chat(reference_cache: &mut Option<String>, ctx: &Value) -> Result<Value, String> {
    let loc = current_locale();
    let Some(history) = ctx.get("messages").and_then(Value::as_array) else {
        return Ok(json!(loc.t.chat_only));
    };
    if history.is_empty() {
        return Ok(json!(loc.t.chat_only));
    }

    let page = field_str(ctx, "page");
    let (text, was_cut) = page_text(&page, MAX_PAGE);
    let omitted = ctx
        .get("omitted")
        .and_then(parse_number)
        .map(|n| n as i64)
        .unwrap_or(0);

    let today = today_line(loc.w)?;
    let mut messages: Vec<Value> = Vec::with_capacity(history.len() + 4);
    for (i, m) in history.iter().enumerate() {
        let mut content = field_str(m, "content");
        if i == 0 {
            let mut prefix = today.clone();
            if omitted > 0 {
                prefix.push_str(&loc.w.format_omitted(omitted));
            }
            if !text.is_empty() {
                prefix.push_str(&loc.w.format_about(&page, &text));
            }
            content = format!("{prefix}{content}");
        }
        let role = if field_str(m, "role") == "assistant" {
            "assistant"
        } else {
            "user"
        };
        let mut msg = Map::new();
        msg.insert("role".into(), json!(role));
        msg.insert("content".into(), json!(content));
        if role == "user"
            && let Some(imgs) = m.get("images").and_then(Value::as_array)
            && !imgs.is_empty()
        {
            msg.insert("images".into(), Value::Array(imgs.clone()));
        }
        messages.push(Value::Object(msg));
    }

    let asked = history
        .last()
        .map(|m| fold(&field_str(m, "content")))
        .unwrap_or_default();

    let mut session = Session {
        all: false,
        changed: Vec::new(),
        conversation: field_str(ctx, "conversation"),
        calls: HashSet::new(),
        writes: 0,
        last_page: String::new(),
        made: HashMap::new(),
        tasks: Vec::new(),
        asked,
        lines: HashMap::new(),
        again: false,
        declined: false,
        already: false,
        nudged: false,
        refused: HashSet::new(),
        app_tools: ctx.get("appTools").and_then(Value::as_bool) == Some(true),
        app: Vec::new(),
    };

    let served = serving(session.app_tools, &loc);
    let mut answer: Option<String> = None;
    let mut idle = 0usize;

    for round in 1..=MAX_ROUNDS {
        let _ = brulion::status("");
        let (said, reply) = brulion::ai(json!({
            "system": served.system,
            "messages": messages,
            "tools": served.tools,
            "maxTokens": 8000,
            "thoughts": true
        }))?;

        let mut assistant_msg = Map::new();
        assistant_msg.insert("role".into(), json!("assistant"));
        if let Some(raw) = reply.get("raw")
            && !raw.is_null()
        {
            assistant_msg.insert("raw".into(), raw.clone());
        }
        messages.push(Value::Object(assistant_msg));

        let tool_calls = reply
            .get("toolCalls")
            .and_then(Value::as_array)
            .filter(|arr| !arr.is_empty());

        let Some(tool_calls) = tool_calls else {
            if round < MAX_ROUNDS && claims_unmade(&session, history, &said) {
                session.nudged = true;
                messages.pop();
                if let Some(last) = messages.last_mut() {
                    if let Some(last_res) = last
                        .get_mut("results")
                        .and_then(Value::as_array_mut)
                        .and_then(|arr| arr.last_mut())
                    {
                        let prev = field_str(last_res, "content");
                        last_res["content"] = json!(format!("{prev}{NOT_YET}"));
                    } else {
                        let prev = field_str(last, "content");
                        last["content"] = json!(format!("{prev}{NOT_YET}"));
                    }
                }
                continue;
            }
            answer = Some(said);
            break;
        };

        let mut results: Vec<Value> = Vec::with_capacity(tool_calls.len());
        let mut repeats = 0usize;
        let empty_input = json!({});

        for call in tool_calls {
            let name = field_str(call, "name");
            let input = call.get("input").unwrap_or(&empty_input);
            let key = call_key(&name, input);
            let change = if is_changing_tool(&name) {
                Some(change_key(&name, input))
            } else {
                None
            };

            let (result, failed) = if is_reading_tool(&name) && session.calls.contains(&key) {
                repeats += 1;
                (REPEATED.to_string(), false)
            } else if let Some(ref ck) = change
                && let Some(prev) = session.made.get(ck)
            {
                repeats += 1;
                (MADE.replace("%s", &prev.result), false)
            } else {
                session.calls.insert(key.clone());
                session.again = false;
                let writes_before = session.writes;
                let (res, err) = run_tool(&mut session, reference_cache, &loc, &name, input)?;
                if res == DECLINED {
                    session.declined = true;
                }
                if session.again {
                    repeats += 1;
                } else if let Some(ref ck) = change
                    && err
                    && (res.starts_with("Not changed:") || res.starts_with("Not added:"))
                {
                    if session.refused.contains(ck) {
                        repeats += 1;
                    }
                    session.refused.insert(ck.clone());
                }
                if session.writes > writes_before {
                    session.calls.clear();
                    session.calls.insert(key);
                    if let Some(ck) = change {
                        let info = brulion::page(&session.last_page).ok().flatten();
                        let page = match info {
                            Some(ref m) => fold(&field_str(m, "name")),
                            None => fold(&session.last_page),
                        };
                        session.made.retain(|_, was| was.page != page);
                        session.made.insert(
                            ck,
                            Made {
                                page,
                                result: res.clone(),
                            },
                        );
                    }
                }
                (res, err)
            };

            let limit = if name == "extension_reference" {
                served.reference_limit
            } else {
                served.result_limit
            };
            let content = if served.paged {
                cut_paged(&result, limit, &name, input)
            } else if name == "read_page" && !failed && result.len() > limit {
                excerpt(&result, limit, &session.asked)
            } else {
                cut(&result, limit)
            };

            let mut item = Map::new();
            if let Some(id) = call.get("id") {
                item.insert("id".into(), id.clone());
            }
            item.insert("content".into(), json!(content));
            item.insert("isError".into(), json!(failed));
            results.push(Value::Object(item));
        }

        idle = if session.writes > 0 && repeats > 0 && repeats == results.len() {
            idle + 1
        } else {
            0
        };
        if idle >= MAX_IDLE {
            answer = Some(loc.w.done.to_string());
            break;
        }

        if round >= MAX_ROUNDS / 2
            && let Some(last) = results.last_mut()
        {
            let prev = field_str(last, "content");
            last["content"] = json!(format!(
                "{prev}\n\n(Step {round} of {MAX_ROUNDS}: answer soon with what you have found.)"
            ));
        }

        messages.push(json!({ "role": "user", "results": results }));
    }

    let _ = brulion::status("");
    let said = match answer {
        None => loc.w.format_too_long(MAX_ROUNDS),
        Some(a) => a.trim().to_string(),
    };
    let mut parts = vec![if said.is_empty() {
        "…".to_string()
    } else {
        said
    }];
    if !session.changed.is_empty() {
        parts.push(loc.w.format_changed(&session.changed.join(", ")));
    }
    if !session.app.is_empty() {
        parts.push(loc.wa.format_changed(&session.app.join(", ")));
    }
    if was_cut && history.len() == 1 {
        parts.push(loc.w.format_cut(&page, MAX_PAGE));
    }

    Ok(json!(parts.join("\n\n")))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh session, as `run_chat` starts one.
    pub(crate) fn session() -> Session {
        Session {
            all: false,
            changed: Vec::new(),
            conversation: String::new(),
            calls: HashSet::new(),
            writes: 0,
            last_page: String::new(),
            made: HashMap::new(),
            tasks: Vec::new(),
            asked: String::new(),
            lines: HashMap::new(),
            again: false,
            declined: false,
            already: false,
            nudged: false,
            refused: HashSet::new(),
            app_tools: false,
            app: Vec::new(),
        }
    }

    #[test]
    fn note_changed_counts_every_write_and_links_each_page_once() {
        let mut s = session();
        note_changed(&mut s, "Zakupy");
        note_changed(&mut s, "Gęślą jaźń 🦀");
        note_changed(&mut s, "Zakupy");
        assert_eq!(s.writes, 3);
        assert_eq!(s.last_page, "Zakupy");
        assert_eq!(s.changed, ["[[Zakupy]]", "[[Gęślą jaźń 🦀]]"]);
        // Only the exact link is the same page.
        note_changed(&mut s, "zakupy");
        assert_eq!(s.changed.len(), 3);
        assert!(s.app.is_empty());
    }

    #[test]
    fn app_changed_counts_writes_and_keeps_every_change() {
        let mut s = session();
        app_changed(&mut s, "motyw „Nocny”".into());
        app_changed(&mut s, "motyw „Nocny”".into());
        assert_eq!(s.writes, 2);
        assert_eq!(s.app, ["motyw „Nocny”", "motyw „Nocny”"]);
        assert!(s.changed.is_empty());
        assert!(s.last_page.is_empty());
    }

    #[test]
    fn notices_have_the_placeholders_they_are_filled_with() {
        assert_eq!(MADE.matches("%s").count(), 1);
        assert_eq!(MADE_LINE.matches("%s").count(), 2);
        assert_eq!(REPEATED.matches("%s").count(), 0);
        assert_eq!(
            MADE.replace("%s", "Dopisano do [[Zakupy]]."),
            "This change was made already, by the same call above (Dopisano do [[Zakupy]].). Do not make it again: tell the user what you did."
        );
        assert!(NOT_YET.starts_with("\n\n"));
    }

    #[test]
    fn chat_without_messages_points_to_the_chat() {
        // Natively the host is absent, so the locale falls back to English.
        let only = json!(crate::i18n::INTERFACE_EN.chat_only);
        let mut cache = None;
        for ctx in [
            json!({}),
            json!({ "messages": null }),
            json!({ "messages": "cześć" }),
            json!({ "messages": { "role": "user" } }),
            json!({ "messages": [] }),
            json!([]),
            json!("zażółć"),
        ] {
            assert_eq!(run_chat(&mut cache, &ctx), Ok(only.clone()), "{ctx}");
        }
        assert!(cache.is_none());
    }

    #[test]
    fn chat_with_messages_needs_the_host() {
        // A real history reaches the host (today's date) before any model call: natively that
        // is an error, never a panic or a made-up answer.
        let ctx = json!({ "messages": [{ "role": "user", "content": "Co mam dziś zrobić? 🦀" }],
                          "omitted": "1e300", "page": "" });
        let got = run_chat(&mut None, &ctx);
        assert!(got.is_err(), "{got:?}");
    }
}
