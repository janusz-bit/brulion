//! Ergonomic wrappers for Brulion's `brulion.*` and `brulion.app.*` APIs.

use serde_json::{Map, Value, json};

use crate::ffi::call_host;
use crate::object;

pub type ApiResult<T> = Result<T, String>;

fn str_result(v: Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn opt_str_result(v: Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn str_vec(v: Value) -> Vec<String> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

// ---- Reading ----------------------------------------------------------------------------------

pub fn pages(filter: Option<Value>) -> ApiResult<Vec<String>> {
    let args = filter.unwrap_or_else(|| json!({}));
    Ok(str_vec(call_host("pages", &args)?))
}

pub fn page(name: &str) -> ApiResult<Option<Value>> {
    let v = call_host("page", &json!({ "name": name }))?;
    Ok(if v.is_null() { None } else { Some(v) })
}

pub fn read(name: &str) -> ApiResult<Option<String>> {
    Ok(opt_str_result(call_host("read", &json!({ "name": name }))?))
}

pub fn blocks(query: Value) -> ApiResult<Vec<Value>> {
    match call_host("blocks", &query)? {
        Value::Array(arr) => Ok(arr),
        _ => Ok(Vec::new()),
    }
}

pub fn search(text: &str, limit: Option<usize>) -> ApiResult<Vec<Value>> {
    let mut args = Map::new();
    args.insert("text".into(), json!(text));
    if let Some(l) = limit {
        args.insert("limit".into(), json!(l));
    }
    match call_host("search", &Value::Object(args))? {
        Value::Array(arr) => Ok(arr),
        _ => Ok(Vec::new()),
    }
}

pub fn query(source: &str, limit: Option<usize>, offset: Option<usize>) -> ApiResult<Value> {
    let mut args = Map::new();
    args.insert("source".into(), json!(source));
    if let Some(l) = limit {
        args.insert("limit".into(), json!(l));
    }
    if let Some(o) = offset {
        args.insert("offset".into(), json!(o));
    }
    call_host("query", &Value::Object(args))
}

pub fn lines(name: &str) -> ApiResult<Option<Vec<Value>>> {
    match call_host("lines", &json!({ "name": name }))? {
        Value::Null => Ok(None),
        Value::Array(arr) => Ok(Some(arr)),
        _ => Ok(Some(Vec::new())),
    }
}

/// A resolved note-to-note link returned by [`links`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct NoteLink {
    pub source: String,
    pub target: String,
    pub count: usize,
}

pub fn attachments() -> ApiResult<Vec<String>> {
    Ok(str_vec(call_host("attachments", &json!({}))?))
}

pub fn links() -> ApiResult<Vec<NoteLink>> {
    let v = call_host("links", &json!({}))?;
    serde_json::from_value(v).map_err(|e| format!("decode links: {e}"))
}

pub fn revision() -> ApiResult<i64> {
    Ok(call_host("revision", &json!({}))?.as_i64().unwrap_or(0))
}

pub fn check_extension(name: &str, text: &str) -> ApiResult<Value> {
    call_host("checkExtension", &json!({ "name": name, "text": text }))
}

pub fn data(name: &str) -> ApiResult<Value> {
    call_host("data", &json!({ "name": name }))
}

pub fn data_key(name: &str, key: &str) -> ApiResult<Value> {
    call_host("data", &json!({ "name": name, "key": key }))
}

// ---- Writing ----------------------------------------------------------------------------------

pub fn write(name: &str, content: &str) -> ApiResult<bool> {
    Ok(
        call_host("write", &json!({ "name": name, "content": content }))?
            .as_bool()
            .unwrap_or(true),
    )
}

pub fn append_to_journal(date: &str, markdown: &str) -> ApiResult<()> {
    call_host(
        "appendToJournal",
        &json!({ "date": date, "markdown": markdown }),
    )?;
    Ok(())
}

pub fn append_to_page(name: &str, markdown: &str) -> ApiResult<()> {
    call_host(
        "appendToPage",
        &json!({ "name": name, "markdown": markdown }),
    )?;
    Ok(())
}

pub fn replace_block(reference: &str, text: &str, task: Option<&str>) -> ApiResult<String> {
    let mut args = Map::new();
    args.insert("ref".into(), json!(reference));
    args.insert("text".into(), json!(text));
    if let Some(t) = task {
        args.insert("task".into(), json!(t));
    }
    Ok(str_result(call_host("replaceBlock", &Value::Object(args))?))
}

pub fn insert_block(reference: &str, markdown: &str, placement: Option<&str>) -> ApiResult<String> {
    let mut args = Map::new();
    args.insert("ref".into(), json!(reference));
    args.insert("markdown".into(), json!(markdown));
    if let Some(w) = placement {
        args.insert("where".into(), json!(w));
    }
    Ok(str_result(call_host("insertBlock", &Value::Object(args))?))
}

pub fn remove_block(reference: &str) -> ApiResult<()> {
    call_host("removeBlock", &json!({ "ref": reference }))?;
    Ok(())
}

pub fn set_task(reference: &str, status: &str) -> ApiResult<String> {
    Ok(str_result(call_host(
        "setTask",
        &json!({ "ref": reference, "status": status }),
    )?))
}

pub fn set_property(reference: &str, key: &str, value: Option<&str>) -> ApiResult<String> {
    Ok(str_result(call_host(
        "setProperty",
        &json!({ "ref": reference, "key": key, "value": value }),
    )?))
}

pub fn set_properties(reference: &str, props: &[(&str, Option<&str>)]) -> ApiResult<String> {
    let props = props.iter().map(|(k, v)| json!([k, v])).collect();
    Ok(str_result(call_host(
        "setProperties",
        &object([("ref", reference.into()), ("props", Value::Array(props))]),
    )?))
}

pub fn replace_line(reference: &str, text: &str) -> ApiResult<String> {
    Ok(str_result(call_host(
        "replaceLine",
        &json!({ "ref": reference, "text": text }),
    )?))
}

pub fn insert_line(reference: &str, text: &str, placement: Option<&str>) -> ApiResult<String> {
    let mut args = Map::new();
    args.insert("ref".into(), json!(reference));
    args.insert("text".into(), json!(text));
    if let Some(w) = placement {
        args.insert("where".into(), json!(w));
    }
    Ok(str_result(call_host("insertLine", &Value::Object(args))?))
}

pub fn remove_line(reference: &str) -> ApiResult<()> {
    call_host("removeLine", &json!({ "ref": reference }))?;
    Ok(())
}

// ---- Helpers / Dates / Text -------------------------------------------------------------------

pub fn today() -> ApiResult<String> {
    Ok(str_result(call_host("today", &json!({}))?))
}

pub fn now() -> ApiResult<String> {
    Ok(str_result(call_host("now", &json!({}))?))
}

pub fn days_between(a: &str, b: &str) -> ApiResult<i64> {
    Ok(call_host("daysBetween", &json!({ "a": a, "b": b }))?
        .as_i64()
        .unwrap_or(0))
}

pub fn add_days(date: &str, n: i64) -> ApiResult<String> {
    Ok(str_result(call_host(
        "addDays",
        &json!({ "date": date, "n": n }),
    )?))
}

pub fn add_months(date: &str, n: i64) -> ApiResult<String> {
    Ok(str_result(call_host(
        "addMonths",
        &json!({ "date": date, "n": n }),
    )?))
}

pub fn weekday(date: &str) -> ApiResult<i64> {
    Ok(call_host("weekday", &json!({ "date": date }))?
        .as_i64()
        .unwrap_or(1))
}

pub fn week_start() -> ApiResult<i64> {
    Ok(call_host("weekStart", &json!({}))?.as_i64().unwrap_or(1))
}

pub fn weekday_name(n: i64, form: Option<&str>) -> ApiResult<String> {
    Ok(str_result(call_host(
        "weekdayName",
        &json!({ "n": n, "form": form.unwrap_or("full") }),
    )?))
}

pub fn month_name(n: i64, form: Option<&str>) -> ApiResult<String> {
    Ok(str_result(call_host(
        "monthName",
        &json!({ "n": n, "form": form.unwrap_or("full") }),
    )?))
}

pub fn sorted(list: &[String]) -> ApiResult<Vec<String>> {
    Ok(str_vec(call_host("sorted", &json!({ "list": list }))?))
}

pub fn fold(text: &str) -> ApiResult<String> {
    Ok(str_result(call_host("fold", &json!({ "text": text }))?))
}

pub fn lower(text: &str) -> ApiResult<String> {
    Ok(str_result(call_host("lower", &json!({ "text": text }))?))
}

pub fn plain(text: &str) -> ApiResult<String> {
    Ok(str_result(call_host("plain", &json!({ "text": text }))?))
}

pub fn format_number(value: f64, decimals: Option<i64>) -> ApiResult<String> {
    let mut args = Map::new();
    args.insert("value".into(), json!(value));
    if let Some(d) = decimals {
        args.insert("decimals".into(), json!(d));
    }
    Ok(str_result(call_host("formatNumber", &Value::Object(args))?))
}

pub fn parse_recurrence(text: &str) -> ApiResult<Option<Value>> {
    let v = call_host("parseRecurrence", &json!({ "text": text }))?;
    Ok(if v.is_null() { None } else { Some(v) })
}

pub fn parse_weekdays(text: &str) -> ApiResult<Option<Vec<i64>>> {
    let v = call_host("parseWeekdays", &json!({ "text": text }))?;
    if v.is_null() {
        Ok(None)
    } else {
        Ok(Some(
            v.as_array()
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default(),
        ))
    }
}

pub fn format_recurrence(rule: &Value, lang: Option<&str>) -> ApiResult<String> {
    let mut args = Map::new();
    args.insert("rule".into(), rule.clone());
    if let Some(l) = lang {
        args.insert("lang".into(), json!(l));
    }
    Ok(str_result(call_host(
        "formatRecurrence",
        &Value::Object(args),
    )?))
}

pub fn to_utc(datetime: &str) -> ApiResult<String> {
    Ok(str_result(call_host(
        "toUtc",
        &json!({ "datetime": datetime }),
    )?))
}

pub fn from_utc(iso: &str) -> ApiResult<Option<String>> {
    Ok(opt_str_result(call_host(
        "fromUtc",
        &json!({ "iso": iso }),
    )?))
}

pub fn lang() -> ApiResult<String> {
    Ok(str_result(call_host("lang", &json!({}))?))
}

pub fn ui_lang() -> ApiResult<String> {
    Ok(str_result(call_host("uiLang", &json!({}))?))
}

pub fn log(text: &str) -> ApiResult<()> {
    call_host("log", &json!({ "text": text }))?;
    Ok(())
}

pub fn status(text: &str) -> ApiResult<()> {
    call_host("status", &json!({ "text": text }))?;
    Ok(())
}

pub fn timer(seconds: i64, label: &str, message: &str) -> ApiResult<()> {
    call_host(
        "timer",
        &json!({ "seconds": seconds, "label": label, "message": message }),
    )?;
    Ok(())
}

pub fn stop_timer() -> ApiResult<()> {
    call_host("stopTimer", &json!({}))?;
    Ok(())
}

pub fn timer_set(seconds: i64, label: &str, message: &str) -> ApiResult<()> {
    timer(seconds, label, message)
}

pub fn timer_clear() -> ApiResult<()> {
    stop_timer()
}

pub fn timer_list() -> ApiResult<Value> {
    call_host("timer.list", &json!({}))
}

pub fn notify(text: &str, title: Option<&str>, page: Option<&str>) -> ApiResult<(bool, String)> {
    let v = call_host(
        "notify",
        &json!({ "text": text, "title": title.unwrap_or(""), "page": page.unwrap_or("") }),
    )?;
    let shown = v.get("shown").and_then(Value::as_bool).unwrap_or(false);
    let reason = v
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok((shown, reason))
}

pub fn setting(key: &str) -> ApiResult<Value> {
    call_host("setting", &json!({ "key": key }))
}

pub fn settings() -> ApiResult<Value> {
    call_host("settings", &json!({}))
}

pub fn set_setting(key: &str, value: Value) -> ApiResult<()> {
    call_host(
        "setSetting",
        &object([("key", key.into()), ("value", value)]),
    )?;
    Ok(())
}

pub fn ai_model() -> ApiResult<Option<Value>> {
    let v = call_host("aiModel", &json!({}))?;
    Ok(if v.is_null() { None } else { Some(v) })
}

// ---- Suspending calls (ask / choose / form / ai) ----------------------------------------------

pub fn ask(prompt: &str) -> ApiResult<String> {
    let v = call_host("ask", &json!({ "prompt": prompt }))?;
    Ok(v.as_str().unwrap_or("").to_string())
}

pub fn choose(prompt: &str, options: &[String]) -> ApiResult<Option<String>> {
    let v = call_host("choose", &json!({ "prompt": prompt, "options": options }))?;
    Ok(v.as_str().map(str::to_string))
}

pub fn form(title: &str, fields: Value) -> ApiResult<Option<Value>> {
    let args = object([("title", title.into()), ("fields", fields)]);
    let v = call_host("form", &args)?;
    Ok(if v.is_null() { None } else { Some(v) })
}

pub fn ai(request: Value) -> ApiResult<(String, Value)> {
    let reply = call_host("ai", &request)?;
    if let Some(err) = reply.get("error").and_then(Value::as_str) {
        return Err(format!("brulion.ai: {err}"));
    }
    let text = reply
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Ok((text, reply))
}

// ---- App scripting (`brulion.app.*`) ----------------------------------------------------------

pub mod app {
    use serde_json::{Map, Value, json};

    use crate::brulion::ApiResult;
    use crate::ffi::call_host;
    use crate::object;

    pub(crate) fn navigate_args(route: Value) -> Value {
        object([("route", route)])
    }

    pub(crate) fn open_args(page: &str, line: Option<i64>) -> Value {
        let mut args = Map::new();
        args.insert("page".into(), json!(page));
        if let Some(l) = line {
            args.insert("line".into(), json!(l));
        }
        Value::Object(args)
    }

    pub(crate) fn run_args(command: &str) -> Value {
        json!({ "id": command })
    }

    pub(crate) fn toast_args(message: &str, tone: Option<&str>) -> Value {
        let mut args = Map::new();
        args.insert("text".into(), json!(message));
        if let Some(t) = tone {
            args.insert("tone".into(), json!(t));
        }
        Value::Object(args)
    }

    pub fn state() -> ApiResult<Value> {
        call_host("app.state", &json!({}))
    }

    pub fn commands() -> ApiResult<Value> {
        call_host("app.commands", &json!({}))
    }

    pub fn settings() -> ApiResult<Value> {
        call_host("app.settings", &json!({}))
    }

    pub fn get(key: &str) -> ApiResult<Value> {
        call_host("app.get", &json!({ "key": key }))
    }

    pub fn set(key: &str, value: Value) -> ApiResult<Value> {
        call_host("app.set", &object([("key", key.into()), ("value", value)]))
    }

    pub fn navigate(route: Value) -> ApiResult<Value> {
        call_host("app.navigate", &navigate_args(route))
    }

    pub fn open(page: &str, line: Option<i64>) -> ApiResult<Value> {
        call_host("app.open", &open_args(page, line))
    }

    pub fn back() -> ApiResult<Value> {
        call_host("app.back", &json!({}))
    }

    pub fn run(command: &str) -> ApiResult<Value> {
        call_host("app.run", &run_args(command))
    }

    pub fn toast(message: &str, tone: Option<&str>) -> ApiResult<Value> {
        call_host("app.toast", &toast_args(message, tone))
    }

    pub fn theme(tokens: Option<Value>) -> ApiResult<()> {
        call_host("app.theme", &object([("tokens", tokens.into())]))?;
        Ok(())
    }

    pub fn contribute(slot: &str, item: Value) -> ApiResult<()> {
        let args = object([("slot", slot.into()), ("item", item)]);
        call_host("app.contribute", &args)?;
        Ok(())
    }

    pub fn remove(slot: &str, id: &str) -> ApiResult<bool> {
        Ok(call_host("app.remove", &json!({ "slot": slot, "id": id }))?
            .as_bool()
            .unwrap_or(false))
    }

    pub fn decorate(
        id: &str,
        slot: &str,
        view: &str,
        cardinality: &str,
        priority: i32,
    ) -> ApiResult<()> {
        call_host(
            "app.decorate",
            &json!({
                "id": id,
                "slot": slot,
                "view": view,
                "cardinality": cardinality,
                "priority": priority,
            }),
        )?;
        Ok(())
    }

    pub fn decorators(slot: Option<&str>) -> ApiResult<Value> {
        match slot {
            Some(s) => call_host("app.decorators", &json!({ "slot": s })),
            None => call_host("app.decorators", &json!({})),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn app_abi_payloads_match_host_contract() {
            assert_eq!(
                navigate_args(json!("calendar")),
                json!({ "route": "calendar" })
            );
            assert_eq!(
                navigate_args(json!({ "view": "page", "page": "Home" })),
                json!({ "route": { "view": "page", "page": "Home" } })
            );
            assert_eq!(run_args("go.calendar"), json!({ "id": "go.calendar" }));
            assert_eq!(toast_args("Saved", None), json!({ "text": "Saved" }));
            assert_eq!(
                toast_args("Saved", Some("success")),
                json!({ "text": "Saved", "tone": "success" })
            );
            assert_eq!(open_args("Home", None), json!({ "page": "Home" }));
            assert_eq!(
                open_args("Home", Some(12)),
                json!({ "page": "Home", "line": 12 })
            );
            assert_eq!(
                open_args("Żółć/Łąka.md", Some(0)),
                json!({ "page": "Żółć/Łąka.md", "line": 0 })
            );
            assert_eq!(
                toast_args("Zapisano ąćęłńóśźż", Some("warning")),
                json!({ "text": "Zapisano ąćęłńóśźż", "tone": "warning" })
            );
        }

        #[test]
        fn app_host_calls_return_error_on_native_target() {
            assert!(state().is_err());
            assert!(commands().is_err());
            assert!(settings().is_err());
            assert!(get("theme").is_err());
            assert!(set("theme", json!("dark")).is_err());
            assert!(navigate(json!("tasks")).is_err());
            assert!(open("Żółć.md", Some(1)).is_err());
            assert!(back().is_err());
            assert!(run("go.tasks").is_err());
            assert!(toast("Cześć", None).is_err());
            assert!(theme(None).is_err());
            assert!(contribute("sidebar", json!({})).is_err());
            assert!(remove("sidebar", "id-1").is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_link_serde_roundtrip_preserves_utf8_paths() {
        let raw = json!([
            {
                "source": "Żółć/Śniadanie.md",
                "target": "Kuchnia/Kawa.md",
                "count": 3
            }
        ]);
        let decoded: Vec<NoteLink> =
            serde_json::from_value(raw.clone()).expect("decode NoteLink list");
        assert_eq!(
            decoded,
            vec![NoteLink {
                source: "Żółć/Śniadanie.md".into(),
                target: "Kuchnia/Kawa.md".into(),
                count: 3,
            }]
        );
        assert_eq!(serde_json::to_value(&decoded).unwrap(), raw);
    }

    #[test]
    fn note_link_rejects_malformed_json_payloads() {
        let missing_count = json!({ "source": "a.md", "target": "b.md" });
        assert!(serde_json::from_value::<NoteLink>(missing_count).is_err());

        let negative_count = json!({ "source": "a.md", "target": "b.md", "count": -1 });
        assert!(serde_json::from_value::<NoteLink>(negative_count).is_err());
    }

    #[test]
    fn response_decoders_handle_polish_strings_nulls_and_mixed_arrays() {
        assert_eq!(str_result(json!("Zażółć gęślą jaźń")), "Zażółć gęślą jaźń");
        assert_eq!(str_result(json!(null)), "");
        assert_eq!(str_result(json!(42)), "");
        assert_eq!(str_result(json!({ "text": "x" })), "");

        assert_eq!(
            opt_str_result(json!("ĄĆĘŁŃÓŚŹŻ")),
            Some("ĄĆĘŁŃÓŚŹŻ".to_string())
        );
        assert_eq!(opt_str_result(json!("")), Some(String::new()));
        assert_eq!(opt_str_result(json!(null)), None);
        assert_eq!(opt_str_result(json!(true)), None);

        assert_eq!(
            str_vec(json!(["Żółć.md", 123, null, "Łąka.md", { "nested": true }])),
            vec!["Żółć.md".to_string(), "Łąka.md".to_string()]
        );
        assert!(str_vec(json!([])).is_empty());
        assert!(str_vec(json!("not-an-array")).is_empty());
    }

    #[test]
    fn native_host_wrappers_propagate_unavailable_host_error() {
        assert!(pages(None).is_err());
        assert!(page("Żółć").is_err());
        assert!(read("Żółć").is_err());
        assert!(blocks(json!({})).is_err());
        assert!(search("gęślą", Some(10)).is_err());
        assert!(query("LIST", Some(5), Some(0)).is_err());
        assert!(lines("Żółć").is_err());
        assert!(attachments().is_err());
        assert!(links().is_err());
        assert!(revision().is_err());
        assert!(write("Żółć", "treść").is_err());
        assert!(today().is_err());
        assert!(now().is_err());
        assert!(days_between("2026-12-01", "2026-12-19").is_err());
        assert!(add_days("2026-12-19", 7).is_err());
        assert!(format_number(12.345, Some(2)).is_err());
        assert!(notify("Przypomnienie", Some("Tytuł"), None).is_err());
        assert!(ask("Pytanie?").is_err());
        assert!(choose("Wybierz", &["Tak".into(), "Nie".into()]).is_err());
        assert!(form("Formularz", json!([])).is_err());
        assert!(ai(json!({ "prompt": "Cześć" })).is_err());
    }
}
