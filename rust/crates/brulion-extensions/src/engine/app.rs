//! `brulion.app` (`engine.cpp`'s "brulion.app" section; docs/EXTENSIONS.md "The app
//! (`brulion.app`)"): the app as extensions see and change it. The generic operations go to
//! `Host::app`; the theme, the UI items, the input rules, the tag styles and the replaced views
//! are kept here, in [`AppState`], for the app to read (`Engine::themes()`,
//! `Engine::contributions()` …) — each change is counted in `Engine::app_revision()` and told to
//! the host (`Host::app_changed`).

use std::rc::Rc;

use mlua::{Table, Value};

use super::api::{
    ApiFn, ApiResult, Ctx, arg_opt_string, arg_string, arg_value, is_none, none, one, variant_value,
};
use super::{Shared, State};
use crate::appapi::{
    Contribution, InputRule, MAX_INPUT_RULES, MAX_INPUT_RULES_PER_EXTENSION, MAX_TAG_STYLES,
    MAX_TAG_STYLES_PER_EXTENSION, MAX_VIEW_REPLACEMENTS, TagStyle, ThemeLayer, ViewReplacement,
    app_operations, contribution_from, contribution_limits, contribution_slots, contribution_table,
    input_rule_from, input_rule_table, is_app_change, is_contribution_slot, tag_style_from,
    tag_style_key, tag_style_table, theme_layer_from, view_replacement_from,
    view_replacement_table,
};
use crate::host::{Variant, VariantExt, VariantMap, vtext};
use crate::text::{QuestionLimits, cut_text};

/// One extension's overrides of the theme (`brulion.app.theme`), in the order the extensions set
/// them.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeInfo {
    pub extension: String,
    pub layer: ThemeLayer,
}

/// What the extensions declared for the app, in the order they declared it.
#[derive(Default)]
pub(crate) struct AppState {
    pub contributions: Vec<Contribution>,
    pub themes: Vec<ThemeInfo>,
    pub input_rules: Vec<InputRule>,
    pub tag_styles: Vec<TagStyle>,
    pub view_replacements: Vec<ViewReplacement>,
    /// Counts the changes of the five lists.
    pub revision: i64,
}

impl AppState {
    /// Whether any extension declared anything.
    pub(crate) fn has_state(&self) -> bool {
        !(self.contributions.is_empty()
            && self.themes.is_empty()
            && self.input_rules.is_empty()
            && self.tag_styles.is_empty()
            && self.view_replacements.is_empty())
    }

    /// Drops everything `extension` declared; whether it declared anything.
    pub(crate) fn drop_extension(&mut self, extension: &str) -> bool {
        let before = self.contributions.len()
            + self.themes.len()
            + self.input_rules.len()
            + self.tag_styles.len()
            + self.view_replacements.len();
        self.contributions.retain(|c| c.extension != extension);
        self.themes.retain(|t| t.extension != extension);
        self.input_rules.retain(|r| r.extension != extension);
        self.tag_styles.retain(|t| t.extension != extension);
        self.view_replacements.retain(|r| r.extension != extension);
        let after = self.contributions.len()
            + self.themes.len()
            + self.input_rules.len()
            + self.tag_styles.len()
            + self.view_replacements.len();
        if before == after {
            return false;
        }
        self.revision += 1;
        true
    }

    /// The items of `slot` ("" = every slot) by their `order`, then in the order contributed.
    pub(crate) fn contributions_in(&self, slot: &str) -> Vec<Contribution> {
        let mut out: Vec<Contribution> = self
            .contributions
            .iter()
            .filter(|c| slot.is_empty() || c.slot == slot)
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            a.order
                .partial_cmp(&b.order)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        out
    }
}

/// Installs the functions of `brulion.app` for `extension` into `app`.
pub(crate) fn install(sh: &Rc<Shared>, extension: &str, app: &Table) -> mlua::Result<()> {
    let generic: &[(&str, ApiFn)] = &[
        ("state", op_state),
        ("commands", op_commands),
        ("settings", op_settings),
        ("get", op_get),
        ("set", op_set),
        ("navigate", op_navigate),
        ("open", op_open),
        ("back", op_back),
        ("run", op_run),
        ("toast", op_toast),
    ];
    debug_assert!(generic.iter().all(|(n, _)| app_operations().contains(n)));
    for (name, f) in generic {
        app.raw_set(*name, sh.api_function(extension, name, 1, *f)?)?;
    }
    let own: &[(&str, u8, ApiFn)] = &[
        ("theme", 0, theme),
        ("contribute", 0, contribute),
        ("remove", 1, remove),
        ("contributions", 1, contributions),
        ("inputRule", 0, input_rule),
        ("inputRules", 1, input_rules),
        ("tagStyle", 0, tag_style),
        ("tagStyles", 1, tag_styles),
        ("replaceView", 0, replace_view),
        ("replacedViews", 1, replaced_views),
    ];
    for (name, results, f) in own {
        app.raw_set(*name, sh.api_function(extension, name, *results, *f)?)?;
    }
    Ok(())
}

impl Shared {
    /// Whether `extension` may change the app now, else why not.
    fn may_change_app(
        &self,
        extension: &str,
        function: &str,
        not_while_loading: bool,
    ) -> Result<(), String> {
        if self.no_writes() {
            return Err(format!(
                "{function}: a macro or a template variable cannot change the app"
            ));
        }
        if !self.has_permission(extension, "app") {
            return Err(format!(
                "{function}: permission denied: app (the page needs `permissions: [app]`)"
            ));
        }
        if not_while_loading && self.loading() {
            return Err(format!(
                "{function} cannot run while the extension loads: call it from a command, an action or a hook"
            ));
        }
        Ok(())
    }

    /// A change was made: counted, and told to the host (after the state is released).
    fn app_changed(&self, extension: &str) {
        self.st.borrow_mut().app.revision += 1;
        self.host.borrow_mut().app_changed(extension);
    }
}

fn is_table_at(a: &[Value], i: usize) -> bool {
    matches!(a.get(i), Some(Value::Table(_)))
}

fn is_string_or_table(a: &[Value], i: usize) -> bool {
    matches!(a.get(i), Some(Value::String(_) | Value::Table(_)))
}

// ---- the generic operations ----------------------------------------------------------------------

fn op_state(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "state")
}
fn op_commands(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "commands")
}
fn op_settings(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "settings")
}
fn op_get(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "get")
}
fn op_set(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "set")
}
fn op_navigate(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "navigate")
}
fn op_open(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "open")
}
fn op_back(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "back")
}
fn op_run(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "run")
}
fn op_toast(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    operation(sh, c, a, "toast")
}

/// The options table of `open` / `toast` (argument 2), checked to hold only `allowed` keys.
fn options_of(
    a: &[Value],
    function: &str,
    shape: &str,
    allowed: &[&str],
    names: &str,
) -> Result<Option<VariantMap>, String> {
    if is_none(a, 1) {
        return Ok(None);
    }
    if !is_table_at(a, 1) {
        return Err(format!("{function}: argument 2 is a table ({shape})"));
    }
    let options = arg_value(a, 1, function)?.to_map();
    for key in options.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{function}: no option “{key}” ({names})"));
        }
    }
    Ok(Some(options))
}

fn operation(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value], operation: &str) -> ApiResult {
    let function = format!("brulion.app.{operation}");
    let mut args = VariantMap::new();
    match operation {
        "get" | "set" => {
            let key = arg_string(a, 0, &function)?;
            args.insert("key".into(), vtext(key));
            if operation == "set" {
                if a.len() < 2 {
                    return Err(format!("{function}: argument 2 is the setting's new value"));
                }
                args.insert("value".into(), arg_value(a, 1, &function)?);
            }
        }
        "navigate" => {
            if !is_string_or_table(a, 0) {
                return Err(format!(
                    "{function}: argument 1 is a view's name (\"calendar\") or a route table ({{ view = \"page\", page = … }})"
                ));
            }
            args.insert("route".into(), arg_value(a, 0, &function)?);
        }
        "open" => {
            let page = arg_string(a, 0, &function)?;
            if page.trim().is_empty() {
                return Err(format!("{function}: the page's name is empty"));
            }
            args.insert("page".into(), vtext(page.trim()));
            if let Some(o) = options_of(
                a,
                &function,
                "{ line = 12, side = true }",
                &["line", "side"],
                "line, side",
            )? {
                if let Some(value) = o.get("line") {
                    let line = match value {
                        Variant::Bool(_) | Variant::Int(_) | Variant::Double(_) => value.to_i64(),
                        _ => 0,
                    };
                    if line < 1 {
                        return Err(format!(
                            "{function}: “line” is a line of the page, counted from 1"
                        ));
                    }
                    args.insert("line".into(), Variant::Int(line));
                }
                if let Some(value) = o.get("side") {
                    args.insert("side".into(), Variant::Bool(value.to_bool()));
                }
            }
        }
        "run" => {
            let id = arg_string(a, 0, &function)?;
            args.insert("id".into(), vtext(id.trim()));
        }
        "toast" => {
            let text = arg_string(a, 0, &function)?;
            if text.trim().is_empty() {
                return Err(format!("{function}: the text is empty"));
            }
            args.insert(
                "text".into(),
                vtext(cut_text(
                    &brulion_qt::simplified(&text),
                    QuestionLimits::TIMER_MESSAGE,
                )),
            );
            if let Some(o) = options_of(
                a,
                &function,
                "{ tone = \"success\", button = … }",
                &["tone", "button"],
                "tone, button",
            )? {
                let tone = o.get("tone").map(Variant::to_qstring).unwrap_or_default();
                if !tone.is_empty()
                    && !["success", "danger", "warning", "info", "accent"].contains(&tone.as_str())
                {
                    return Err(format!(
                        "{function}: “tone” is success, danger, warning, info or accent"
                    ));
                }
                if !tone.is_empty() {
                    args.insert("tone".into(), vtext(tone));
                }
                if let Some(button) = o.get("button") {
                    let button = button.to_map();
                    let label = brulion_qt::simplified(
                        &button
                            .get("label")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    );
                    let command = button
                        .get("command")
                        .map(Variant::to_qstring)
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if label.is_empty() || command.is_empty() || button.len() != 2 {
                        return Err(format!(
                            "{function}: a button is {{ label = …, command = … }} (one of the extension's commands)"
                        ));
                    }
                    let mut b = VariantMap::new();
                    b.insert(
                        "label".into(),
                        vtext(cut_text(&label, QuestionLimits::LABEL)),
                    );
                    b.insert("command".into(), vtext(command));
                    args.insert("button".into(), Variant::Map(b));
                }
            }
        }
        _ => {}
    }
    if is_app_change(operation) {
        sh.may_change_app(c.ext, &function, true)?;
    }
    let value = sh
        .host
        .borrow_mut()
        .app(c.ext, operation, &args)
        .map_err(|error| format!("{function}: {error}"))?;
    variant_value(c.lua, &value)
}

// ---- the declarations ----------------------------------------------------------------------------------

fn theme(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    sh.may_change_app(c.ext, "brulion.app.theme", false)?;
    let mut layer = ThemeLayer::default();
    if !is_none(a, 0) {
        if !is_table_at(a, 0) {
            return Err("brulion.app.theme: argument 1 is a table of tokens ({ accent = \"#3a7\", dark = { … } }) or nil".into());
        }
        let table = arg_value(a, 0, "brulion.app.theme")?;
        layer = theme_layer_from(&table.to_map())
            .map_err(|error| format!("brulion.app.theme: {error}"))?;
    }
    {
        let mut st = sh.st.borrow_mut();
        let at = st.app.themes.iter().rposition(|t| t.extension == c.ext);
        if let Some(at) = at {
            if st.app.themes[at].layer == layer {
                return none();
            }
            st.app.themes.remove(at);
        } else if layer.is_empty() {
            return none();
        }
        if !layer.is_empty() {
            // set last: it wins
            st.app.themes.push(ThemeInfo {
                extension: c.ext.to_string(),
                layer,
            });
        }
    }
    sh.app_changed(c.ext);
    none()
}

fn contribute(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let slot = arg_string(a, 0, "brulion.app.contribute")?;
    sh.may_change_app(c.ext, "brulion.app.contribute", false)?;
    if !is_table_at(a, 1) {
        return Err(
            "brulion.app.contribute: argument 2 is the item ({ id = …, label = …, command = … })"
                .into(),
        );
    }
    let table = arg_value(a, 1, "brulion.app.contribute")?;
    let mut item = contribution_from(&slot, &table.to_map())
        .map_err(|error| format!("brulion.app.contribute: {error}"))?;
    item.extension = c.ext.to_string();
    let changed = {
        let mut st = sh.st.borrow_mut();
        let loading = st.loading;
        if !item.command.is_empty()
            && !st
                .commands
                .contains_key(&format!("{}/{}", c.ext, item.command))
            && !loading
        {
            return Err(format!(
                "brulion.app.contribute: the extension has no command “{}”",
                item.command
            ));
        }
        if !item.view.is_empty()
            && !st.views.contains_key(&format!("{}/{}", c.ext, item.view))
            && !loading
        {
            return Err(format!(
                "brulion.app.contribute: the extension has no view “{}”",
                item.view
            ));
        }
        let (mut own, mut all) = (0usize, 0usize);
        let mut replaced = None;
        for existing in st.app.contributions.iter_mut() {
            if existing.slot != slot {
                continue;
            }
            if existing.extension == c.ext && existing.id == item.id {
                replaced = Some(*existing != item);
                if *existing != item {
                    *existing = item.clone(); // the same id: replaced in its place
                }
                break;
            }
            all += 1;
            if existing.extension == c.ext {
                own += 1;
            }
        }
        match replaced {
            Some(changed) => changed,
            None => {
                let limits = contribution_limits(&slot);
                if own >= limits.per_extension {
                    return Err(format!(
                        "brulion.app.contribute: at most {} items of one extension in “{slot}”",
                        limits.per_extension
                    ));
                }
                if all >= limits.all {
                    return Err(format!(
                        "brulion.app.contribute: “{slot}” is full ({} items of all extensions)",
                        limits.all
                    ));
                }
                st.app.contributions.push(item);
                true
            }
        }
    };
    if changed {
        sh.app_changed(c.ext);
    }
    none()
}

fn remove(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let slot = arg_string(a, 0, "brulion.app.remove")?;
    let id = arg_opt_string(a, 1, "brulion.app.remove")?;
    if ["inputRule", "tagStyle", "replaceView"].contains(&slot.as_str()) {
        sh.may_change_app(c.ext, "brulion.app.remove", false)?;
        return remove_declaration(sh, c.ext, &slot, &id);
    }
    if !is_contribution_slot(&slot) {
        return Err(format!(
            "brulion.app.remove: unknown slot “{slot}” ({}, or inputRule, tagStyle, replaceView)",
            contribution_slots().join(", ")
        ));
    }
    sh.may_change_app(c.ext, "brulion.app.remove", false)?;
    let removed = {
        let mut st = sh.st.borrow_mut();
        let before = st.app.contributions.len();
        st.app.contributions.retain(|item| {
            !(item.extension == c.ext && item.slot == slot && (id.is_empty() || item.id == id))
        });
        before - st.app.contributions.len()
    };
    if removed > 0 {
        sh.app_changed(c.ext);
    }
    one(Value::Boolean(removed > 0))
}

fn remove_declaration(sh: &Rc<Shared>, extension: &str, kind: &str, key: &str) -> ApiResult {
    let removed = {
        let mut st = sh.st.borrow_mut();
        match kind {
            "inputRule" => {
                let wanted = brulion_util::unicode::nfc(key).into_owned();
                let before = st.app.input_rules.len();
                st.app.input_rules.retain(|r| {
                    !(r.extension == extension && (key.is_empty() || r.match_text == wanted))
                });
                before - st.app.input_rules.len()
            }
            "tagStyle" => {
                let folded = tag_style_key(key);
                let before = st.app.tag_styles.len();
                st.app.tag_styles.retain(|t| {
                    !(t.extension == extension
                        && (key.is_empty() || tag_style_key(&t.tag) == folded))
                });
                before - st.app.tag_styles.len()
            }
            _ => {
                let before = st.app.view_replacements.len();
                st.app.view_replacements.retain(|r| {
                    !(r.extension == extension && (key.is_empty() || r.builtin == key))
                });
                before - st.app.view_replacements.len()
            }
        }
    };
    if removed > 0 {
        sh.app_changed(extension);
    }
    one(Value::Boolean(removed > 0))
}

fn contributions(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    let slot = arg_opt_string(a, 0, "brulion.app.contributions")?;
    if !slot.is_empty() && !is_contribution_slot(&slot) {
        return Err(format!(
            "brulion.app.contributions: unknown slot “{slot}” ({})",
            contribution_slots().join(", ")
        ));
    }
    let items = sh.st.borrow().app.contributions_in(&slot);
    let list = items
        .iter()
        .map(|item| Variant::Map(contribution_table(item)))
        .collect();
    variant_value(c.lua, &Variant::List(list))
}

fn input_rule(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    sh.may_change_app(c.ext, "brulion.app.inputRule", false)?;
    if !is_table_at(a, 0) {
        return Err(
            "brulion.app.inputRule: argument 1 is the rule ({ match = \"->\", replace = \"→\" })"
                .into(),
        );
    }
    let table = arg_value(a, 0, "brulion.app.inputRule")?;
    let mut rule = input_rule_from(&table.to_map())
        .map_err(|error| format!("brulion.app.inputRule: {error}"))?;
    rule.extension = c.ext.to_string();
    let changed = {
        let mut st = sh.st.borrow_mut();
        let mut own = 0usize;
        let mut replaced = None;
        for existing in st.app.input_rules.iter_mut() {
            if existing.extension != c.ext {
                continue;
            }
            if existing.match_text == rule.match_text {
                replaced = Some(*existing != rule);
                if *existing != rule {
                    *existing = rule.clone(); // the same text typed: replaced in its place
                }
                break;
            }
            own += 1;
        }
        match replaced {
            Some(changed) => changed,
            None => {
                if own >= MAX_INPUT_RULES_PER_EXTENSION {
                    return Err(format!(
                        "brulion.app.inputRule: at most {MAX_INPUT_RULES_PER_EXTENSION} rules of one extension"
                    ));
                }
                if st.app.input_rules.len() >= MAX_INPUT_RULES {
                    return Err(format!(
                        "brulion.app.inputRule: at most {MAX_INPUT_RULES} rules of all extensions"
                    ));
                }
                st.app.input_rules.push(rule);
                true
            }
        }
    };
    if changed {
        sh.app_changed(c.ext);
    }
    none()
}

fn input_rules(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let list = sh
        .st
        .borrow()
        .app
        .input_rules
        .iter()
        .map(|r| Variant::Map(input_rule_table(r)))
        .collect();
    variant_value(c.lua, &Variant::List(list))
}

fn tag_style(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    sh.may_change_app(c.ext, "brulion.app.tagStyle", false)?;
    if !is_table_at(a, 0) {
        return Err(
            "brulion.app.tagStyle: argument 1 is the style ({ tag = \"pilne\", tint = \"danger\" })"
                .into(),
        );
    }
    let table = arg_value(a, 0, "brulion.app.tagStyle")?;
    let mut style = tag_style_from(&table.to_map())
        .map_err(|error| format!("brulion.app.tagStyle: {error}"))?;
    style.extension = c.ext.to_string();
    let key = tag_style_key(&style.tag);
    {
        let mut st = sh.st.borrow_mut();
        let mut at: Option<usize> = None;
        let mut own = 0usize;
        for (i, existing) in st.app.tag_styles.iter().enumerate() {
            if existing.extension != c.ext {
                continue;
            }
            if tag_style_key(&existing.tag) == key {
                at = Some(i);
            } else {
                own += 1;
            }
        }
        if let Some(at) = at {
            if st.app.tag_styles[at] == style {
                return none();
            }
            st.app.tag_styles.remove(at); // declared again: last, so it wins the tag
        } else if own >= MAX_TAG_STYLES_PER_EXTENSION {
            return Err(format!(
                "brulion.app.tagStyle: at most {MAX_TAG_STYLES_PER_EXTENSION} styles of one extension"
            ));
        } else if st.app.tag_styles.len() >= MAX_TAG_STYLES {
            return Err(format!(
                "brulion.app.tagStyle: at most {MAX_TAG_STYLES} styles of all extensions"
            ));
        }
        st.app.tag_styles.push(style);
    }
    sh.app_changed(c.ext);
    none()
}

fn tag_styles(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let list = sh
        .st
        .borrow()
        .app
        .tag_styles
        .iter()
        .map(|s| Variant::Map(tag_style_table(s)))
        .collect();
    variant_value(c.lua, &Variant::List(list))
}

fn replace_view(sh: &Rc<Shared>, c: &Ctx<'_>, a: &[Value]) -> ApiResult {
    sh.may_change_app(c.ext, "brulion.app.replaceView", false)?;
    let builtin = arg_string(a, 0, "brulion.app.replaceView")?;
    let view = arg_string(a, 1, "brulion.app.replaceView")?;
    let mut params = VariantMap::new();
    if !is_none(a, 2) {
        if !is_table_at(a, 2) {
            return Err(
                "brulion.app.replaceView: argument 3 is the view's params (a table)".into(),
            );
        }
        params = arg_value(a, 2, "brulion.app.replaceView")?.to_map();
    }
    let mut replacement = view_replacement_from(&builtin, &view, &params)
        .map_err(|error| format!("brulion.app.replaceView: {error}"))?;
    replacement.extension = c.ext.to_string();
    {
        let mut st = sh.st.borrow_mut();
        // At the top level the view may come later in the file; once loaded it must be there.
        if !st.views.contains_key(&format!("{}/{view}", c.ext)) && !st.loading {
            return Err(format!(
                "brulion.app.replaceView: the extension has no view “{view}”"
            ));
        }
        let at = st
            .app
            .view_replacements
            .iter()
            .position(|r| r.extension == c.ext && r.builtin == builtin);
        if let Some(at) = at {
            if st.app.view_replacements[at] == replacement {
                return none();
            }
            st.app.view_replacements.remove(at); // declared again: last, so it wins the view
        } else if st.app.view_replacements.len() >= MAX_VIEW_REPLACEMENTS {
            return Err(format!(
                "brulion.app.replaceView: at most {MAX_VIEW_REPLACEMENTS} views replaced by all extensions"
            ));
        }
        st.app.view_replacements.push(replacement);
    }
    sh.app_changed(c.ext);
    none()
}

fn replaced_views(sh: &Rc<Shared>, c: &Ctx<'_>, _a: &[Value]) -> ApiResult {
    let list = sh
        .st
        .borrow()
        .app
        .view_replacements
        .iter()
        .map(|r| Variant::Map(view_replacement_table(r)))
        .collect();
    variant_value(c.lua, &Variant::List(list))
}

impl State {
    /// What the app shows for the built-in view `builtin`: the last replacement declared for it
    /// whose extension has its view.
    pub(crate) fn view_replacement(&self, builtin: &str) -> Option<ViewReplacement> {
        self.app
            .view_replacements
            .iter()
            .rev()
            .find(|r| {
                r.builtin == builtin
                    && self
                        .views
                        .contains_key(&format!("{}/{}", r.extension, r.view))
            })
            .cloned()
    }
}
