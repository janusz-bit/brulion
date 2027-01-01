//! Host-call dispatcher for Brulion WASM plugins: maps JSON ABI operations (`"read"`, `"blocks"`,
//! `"query"`, `"replaceBlock"`, `"ask"`, `"ai"`, `"app.set"`, ...) directly onto
//! `brulion_extensions::Host`, date/text helpers, settings, bundled data, and `brulion.app`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use brulion_dates::{
    Freq, NameForm, RecurrenceRule, add_days, add_months, day_of_week, days_to, decimal_comma,
    format_recurrence, iso_date, language_code, make_date, month_name, parse_recurrence,
    parse_weekday_list, ui_locale_for, ui_locale_or, ui_locales, weekday_name,
};
use brulion_extensions::appapi::{
    Contribution, InputRule, MAX_INPUT_RULES, MAX_INPUT_RULES_PER_EXTENSION, MAX_TAG_STYLES,
    MAX_TAG_STYLES_PER_EXTENSION, MAX_VIEW_REPLACEMENT_PARAMS, MAX_VIEW_REPLACEMENTS, TagStyle,
    ThemeLayer, ViewReplacement, app_operations, contribution_from, contribution_limits,
    contribution_slots, contribution_table, input_rule_from, input_rule_table,
    is_contribution_slot, is_decorator_slot, is_protected_slot, tag_style_from, tag_style_key,
    tag_style_table, theme_layer_from, view_replacement_from, view_replacement_table,
};
use brulion_extensions::blockedit::plain_words;
use brulion_extensions::text::{count_from, cut_text, parse_day, question_text, tag_name};
use brulion_extensions::{
    BlockQuery, DataValue, Host, InsertAt, NotifySpec, PageQuery, QuestionLimits, Reads, ThemeInfo,
    TimerSpec, Variant, VariantExt, VariantMap, resolved_data, vmap, vtext,
};
use brulion_qt::IsoZone;
use serde_json::{Value as JsonValue, json};

use crate::abi::{
    AppTimerRecord, PluginEffect, PluginEffectKind, json_to_variant, json_to_variant_map,
    variant_map_to_json, variant_to_json,
};

/// Outcome of a single `host_call` from a WASM plugin.
#[derive(Debug)]
pub(crate) enum HostOutcome {
    /// Completed synchronously with a JSON result value.
    Ok(JsonValue),
    /// Refused or failed synchronously with an error string.
    Err(String),
    /// Must suspend the plugin invocation until the host answers (`ask`/`choose`/`form`/`ai`).
    Suspend { kind: String, question: Variant },
}

/// Declarative slot decorator registered by a plugin (`app.decorate` or ABI v2 manifest).
#[derive(Debug, Clone, PartialEq)]
pub struct AppDecorator {
    pub extension: String,
    pub id: String,
    pub slot: String,
    pub cardinality: String,
    pub priority: i32,
    pub order: Option<i32>,
    pub entry_key: String,
    pub view: String,
    pub params: JsonValue,
}

/// Snapshot of one plugin's registrations inside [`AppState`] for atomic staging/rollback.
#[derive(Debug, Clone, Default)]
pub(crate) struct PluginAppSnapshot {
    pub themes: Vec<ThemeInfo>,
    pub contributions: Vec<Contribution>,
    pub decorators: Vec<AppDecorator>,
    pub input_rules: Vec<InputRule>,
    pub tag_styles: Vec<TagStyle>,
    pub view_replacements: Vec<ViewReplacement>,
    pub timers: Vec<AppTimerRecord>,
}

/// App-level registrations made by WASM plugins (`brulion.app.*` & active timers).
#[derive(Debug, Default)]
pub(crate) struct AppState {
    pub themes: Vec<ThemeInfo>,
    pub contributions: Vec<Contribution>,
    pub decorators: Vec<AppDecorator>,
    pub input_rules: Vec<InputRule>,
    pub tag_styles: Vec<TagStyle>,
    pub view_replacements: Vec<ViewReplacement>,
    pub timers: Vec<AppTimerRecord>,
    pub revision: i64,
}

impl AppState {
    pub fn has_state(&self) -> bool {
        !self.themes.is_empty()
            || !self.contributions.is_empty()
            || !self.decorators.is_empty()
            || !self.input_rules.is_empty()
            || !self.tag_styles.is_empty()
            || !self.view_replacements.is_empty()
            || !self.timers.is_empty()
    }

    pub fn snapshot_plugin(&self, plugin_id: &str) -> PluginAppSnapshot {
        PluginAppSnapshot {
            themes: self
                .themes
                .iter()
                .filter(|t| t.extension == plugin_id)
                .cloned()
                .collect(),
            contributions: self
                .contributions
                .iter()
                .filter(|c| c.extension == plugin_id)
                .cloned()
                .collect(),
            decorators: self
                .decorators
                .iter()
                .filter(|d| d.extension == plugin_id)
                .cloned()
                .collect(),
            input_rules: self
                .input_rules
                .iter()
                .filter(|r| r.extension == plugin_id)
                .cloned()
                .collect(),
            tag_styles: self
                .tag_styles
                .iter()
                .filter(|s| s.extension == plugin_id)
                .cloned()
                .collect(),
            view_replacements: self
                .view_replacements
                .iter()
                .filter(|r| r.extension == plugin_id)
                .cloned()
                .collect(),
            timers: self
                .timers
                .iter()
                .filter(|t| t.extension == plugin_id)
                .cloned()
                .collect(),
        }
    }

    pub fn replace_plugin_from(&mut self, plugin_id: &str, snap: PluginAppSnapshot) -> bool {
        let had = self.drop_plugin_inner(plugin_id);
        let added = !snap.themes.is_empty()
            || !snap.contributions.is_empty()
            || !snap.decorators.is_empty()
            || !snap.input_rules.is_empty()
            || !snap.tag_styles.is_empty()
            || !snap.view_replacements.is_empty()
            || !snap.timers.is_empty();
        self.themes.extend(snap.themes);
        self.contributions.extend(snap.contributions);
        self.decorators.extend(snap.decorators);
        self.input_rules.extend(snap.input_rules);
        self.tag_styles.extend(snap.tag_styles);
        self.view_replacements.extend(snap.view_replacements);
        self.timers.extend(snap.timers);
        if had || added {
            self.revision += 1;
            true
        } else {
            false
        }
    }

    fn drop_plugin_inner(&mut self, plugin_id: &str) -> bool {
        let before = self.themes.len()
            + self.contributions.len()
            + self.decorators.len()
            + self.input_rules.len()
            + self.tag_styles.len()
            + self.view_replacements.len()
            + self.timers.len();
        self.themes.retain(|t| t.extension != plugin_id);
        self.contributions.retain(|c| c.extension != plugin_id);
        self.decorators.retain(|d| d.extension != plugin_id);
        self.input_rules.retain(|r| r.extension != plugin_id);
        self.tag_styles.retain(|s| s.extension != plugin_id);
        self.view_replacements.retain(|r| r.extension != plugin_id);
        self.timers.retain(|t| t.extension != plugin_id);
        let after = self.themes.len()
            + self.contributions.len()
            + self.decorators.len()
            + self.input_rules.len()
            + self.tag_styles.len()
            + self.view_replacements.len()
            + self.timers.len();
        after != before
    }

    pub fn drop_plugin(&mut self, plugin_id: &str) -> bool {
        if self.drop_plugin_inner(plugin_id) {
            self.revision += 1;
            true
        } else {
            false
        }
    }

    pub fn effects_for(&self, plugin_id: &str, generation: u64) -> Vec<PluginEffect> {
        let mut out = Vec::new();
        for t in &self.themes {
            if t.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::Theme,
                    key: "theme".to_string(),
                });
            }
        }
        for c in &self.contributions {
            if c.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::Contribution,
                    key: format!("{}:{}", c.slot, c.id),
                });
            }
        }
        for d in &self.decorators {
            if d.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::Decorator,
                    key: format!("{}:{}", d.slot, d.id),
                });
            }
        }
        for r in &self.view_replacements {
            if r.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::ReplaceView,
                    key: r.builtin.clone(),
                });
            }
        }
        for r in &self.input_rules {
            if r.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::InputRule,
                    key: r.match_text.clone(),
                });
            }
        }
        for s in &self.tag_styles {
            if s.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::TagStyle,
                    key: s.tag.clone(),
                });
            }
        }
        for t in &self.timers {
            if t.extension == plugin_id {
                out.push(PluginEffect {
                    plugin_id: plugin_id.to_string(),
                    generation,
                    kind: PluginEffectKind::Timer,
                    key: t.label.clone(),
                });
            }
        }
        out
    }

    pub fn contributions_in(&self, slot: &str) -> Vec<Contribution> {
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

    pub fn decorators_in(&self, slot: &str) -> Vec<AppDecorator> {
        let mut out: Vec<AppDecorator> = self
            .decorators
            .iter()
            .filter(|d| slot.is_empty() || d.slot == slot)
            .cloned()
            .collect();
        out.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.extension.cmp(&b.extension))
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }
}

/// Mutable runtime context passed into `dispatch_host_call`.
pub(crate) struct DispatchCtx<'a> {
    pub plugin_id: &'a str,
    pub permissions: &'a [String],
    pub data: &'a BTreeMap<String, DataValue>,
    pub data_cache: &'a mut HashMap<String, Variant>,
    pub settings_decl: &'a [Variant],
    pub host: &'a Rc<RefCell<dyn Host>>,
    pub no_writes: bool,
    pub loading: bool,
    pub reads: &'a mut Option<Reads>,
    pub app: &'a mut AppState,
    pub known_views: &'a [String],
}

impl DispatchCtx<'_> {
    fn has_permission(&self, perm: &str) -> bool {
        self.permissions.iter().any(|p| p == perm)
    }

    fn require_write(&self, op: &str) -> Result<(), String> {
        if self.no_writes {
            return Err(format!(
                "brulion.{op}: a macro or template variable cannot write"
            ));
        }
        if !self.has_permission("write") {
            return Err(format!(
                "brulion.{op}: permission denied: write (needs `permissions: [write]`)"
            ));
        }
        Ok(())
    }

    fn require_app(&self, op: &str, not_while_loading: bool) -> Result<(), String> {
        if self.no_writes {
            return Err(format!(
                "brulion.app.{op}: a macro or template variable cannot change the app"
            ));
        }
        if !self.has_permission("app") {
            return Err(format!(
                "brulion.app.{op}: permission denied: app (needs `permissions: [app]`)"
            ));
        }
        if not_while_loading && self.loading {
            return Err(format!(
                "brulion.app.{op} cannot run while the plugin loads"
            ));
        }
        Ok(())
    }

    fn record_everything(&mut self) {
        if let Some(reads) = self.reads.as_mut() {
            reads.everything = true;
        }
    }

    fn record_page(&mut self, name: &str, path: Option<&str>) {
        if let Some(reads) = self.reads.as_mut() {
            if let Some(p) = path
                && !p.is_empty()
            {
                reads.paths.insert(p.to_string());
            } else {
                reads.names.insert(brulion_text::fold_key(name));
            }
        }
    }
}

fn req_str<'a>(args: &'a JsonValue, key: &str, op: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(JsonValue::as_str)
        .ok_or_else(|| format!("brulion.{op}: missing string field `{key}`"))
}

fn opt_str<'a>(args: &'a JsonValue, key: &str) -> Option<&'a str> {
    args.get(key).and_then(JsonValue::as_str)
}

fn opt_f64(args: &JsonValue, key: &str) -> Option<f64> {
    args.get(key).and_then(JsonValue::as_f64)
}

/// Dispatches a single `host_call(op, args)` from a guest WASM plugin.
pub(crate) fn dispatch_host_call(
    ctx: &mut DispatchCtx<'_>,
    op: &str,
    args: &JsonValue,
) -> HostOutcome {
    if let Some(app_op) = op.strip_prefix("app.") {
        return dispatch_app_call(ctx, app_op, args);
    }

    match op {
        // ---- Reading --------------------------------------------------------------------------
        "pages" => {
            ctx.record_everything();
            let mut query = PageQuery::default();
            if let Some(obj) = args.as_object() {
                if let Some(tag) = obj.get("tag").and_then(JsonValue::as_str) {
                    query.tag = tag_name(tag);
                }
                if let Some(prop) = obj.get("prop") {
                    match prop {
                        JsonValue::String(s) => {
                            let k = s.trim().to_ascii_lowercase();
                            if !k.is_empty() {
                                query.props.push(k);
                            }
                        }
                        JsonValue::Array(arr) => {
                            for item in arr {
                                if let Some(s) = item.as_str() {
                                    let k = s.trim().to_ascii_lowercase();
                                    if !k.is_empty() && !query.props.contains(&k) {
                                        query.props.push(k);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(paths) = obj.get("paths").and_then(JsonValue::as_bool) {
                    query.paths = paths;
                }
            }
            let pages = if query.props.is_empty() && !query.paths {
                ctx.host.borrow_mut().pages(&query.tag)
            } else {
                ctx.host.borrow_mut().find_pages(&query)
            };
            HostOutcome::Ok(json!(pages))
        }
        "page" => {
            let name = match req_str(args, "name", "page") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let map = ctx.host.borrow_mut().page(name);
            if map.is_empty() {
                ctx.record_page(name, None);
                HostOutcome::Ok(JsonValue::Null)
            } else {
                let path = map.get("path").map(Variant::to_qstring);
                ctx.record_page(name, path.as_deref());
                HostOutcome::Ok(variant_map_to_json(&map))
            }
        }
        "read" => {
            let name = match req_str(args, "name", "read") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let content = ctx.host.borrow_mut().read(name);
            let page_info = if content.is_some() {
                ctx.host
                    .borrow_mut()
                    .page(name)
                    .get("path")
                    .map(Variant::to_qstring)
            } else {
                None
            };
            ctx.record_page(name, page_info.as_deref());
            match content {
                Some(s) => HostOutcome::Ok(JsonValue::String(s)),
                None => HostOutcome::Ok(JsonValue::Null),
            }
        }
        "blocks" => {
            let mut query = BlockQuery::default();
            if let Some(obj) = args.as_object() {
                if let Some(p) = obj.get("page").and_then(JsonValue::as_str) {
                    query.page = p.to_string();
                }
                if let Some(t) = obj.get("tag").and_then(JsonValue::as_str) {
                    query.tag = tag_name(t);
                }
                if let Some(j) = obj.get("journal").and_then(JsonValue::as_bool) {
                    query.journal_only = j;
                }
                if let Some(from) = obj.get("from").and_then(JsonValue::as_str)
                    && !from.is_empty()
                {
                    if parse_day(from).is_none() {
                        return HostOutcome::Err(format!("brulion.blocks: invalid date: {from}"));
                    }
                    query.from = from.to_string();
                    query.journal_only = true;
                }
                if let Some(to) = obj.get("to").and_then(JsonValue::as_str)
                    && !to.is_empty()
                {
                    if parse_day(to).is_none() {
                        return HostOutcome::Err(format!("brulion.blocks: invalid date: {to}"));
                    }
                    query.to = to.to_string();
                    query.journal_only = true;
                }
                if let Some(prop) = obj.get("prop") {
                    match prop {
                        JsonValue::String(s) => {
                            let k = s.trim().to_ascii_lowercase();
                            if !k.is_empty() {
                                query.props.push(k);
                            }
                        }
                        JsonValue::Array(arr) => {
                            for item in arr {
                                if let Some(s) = item.as_str() {
                                    let k = s.trim().to_ascii_lowercase();
                                    if !k.is_empty() && !query.props.contains(&k) {
                                        query.props.push(k);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            if query.page.is_empty() {
                ctx.record_everything();
            } else {
                let path = ctx
                    .host
                    .borrow_mut()
                    .page(&query.page)
                    .get("path")
                    .map(Variant::to_qstring);
                ctx.record_page(&query.page, path.as_deref());
            }
            let items = ctx.host.borrow_mut().blocks(&query);
            HostOutcome::Ok(JsonValue::Array(
                items.iter().map(variant_to_json).collect(),
            ))
        }
        "search" => {
            ctx.record_everything();
            let text = match req_str(args, "text", "search") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let limit = opt_f64(args, "limit")
                .map(|n| count_from(n, 1, 200, 20) as usize)
                .unwrap_or(20);
            let hits = ctx.host.borrow_mut().search(text, limit);
            HostOutcome::Ok(JsonValue::Array(hits.iter().map(variant_to_json).collect()))
        }
        "query" => {
            ctx.record_everything();
            let source = match req_str(args, "source", "query") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let limit = opt_f64(args, "limit")
                .map(|n| count_from(n, 1, 1000, 50) as usize)
                .unwrap_or(50);
            let offset = opt_f64(args, "offset")
                .map(|n| count_from(n, 0, 1_000_000, 0) as usize)
                .unwrap_or(0);
            match ctx.host.borrow_mut().query_page(source, limit, offset) {
                Ok(map) => HostOutcome::Ok(variant_map_to_json(&map)),
                Err(e) => HostOutcome::Err(format!("brulion.query: {e}")),
            }
        }
        "lines" => {
            let name = match req_str(args, "name", "lines") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let lines = ctx.host.borrow_mut().lines(name);
            let path = if lines.is_some() {
                ctx.host
                    .borrow_mut()
                    .page(name)
                    .get("path")
                    .map(Variant::to_qstring)
            } else {
                None
            };
            ctx.record_page(name, path.as_deref());
            match lines {
                Some(items) => HostOutcome::Ok(JsonValue::Array(
                    items.iter().map(variant_to_json).collect(),
                )),
                None => HostOutcome::Ok(JsonValue::Null),
            }
        }
        "attachments" => {
            ctx.record_everything();
            let files = ctx.host.borrow_mut().attachments();
            HostOutcome::Ok(json!(files))
        }
        "links" => {
            ctx.record_everything();
            let items: Vec<JsonValue> = ctx
                .host
                .borrow_mut()
                .links()
                .into_iter()
                .map(|edge| {
                    json!({
                        "source": edge.source,
                        "target": edge.target,
                        "count": edge.count,
                    })
                })
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        "revision" => {
            ctx.record_everything();
            let rev = ctx.host.borrow_mut().revision();
            HostOutcome::Ok(json!(rev))
        }
        "checkExtension" => {
            let name = match req_str(args, "name", "checkExtension") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let text = match req_str(args, "text", "checkExtension") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let report = ctx.host.borrow_mut().check_extension(name, text);
            HostOutcome::Ok(variant_map_to_json(&report))
        }
        "data" => {
            let name = match req_str(args, "name", "data") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let key = opt_str(args, "key");
            let Some(stored) = ctx.data.get(name) else {
                return HostOutcome::Ok(JsonValue::Null);
            };
            let cache_key = format!("{}/{name}", ctx.plugin_id);
            let val = if let Some(cached) = ctx.data_cache.get(&cache_key) {
                cached.clone()
            } else {
                let parsed = resolved_data(stored);
                ctx.data_cache.insert(cache_key, parsed.clone());
                parsed
            };
            let out = if let Some(k) = key {
                match &val {
                    Variant::Map(map) => map.get(k).cloned().unwrap_or(Variant::Null),
                    _ => Variant::Null,
                }
            } else {
                val
            };
            HostOutcome::Ok(variant_to_json(&out))
        }

        // ---- Writing --------------------------------------------------------------------------
        "write" => {
            if let Err(e) = ctx.require_write("write") {
                return HostOutcome::Err(e);
            }
            let name = match req_str(args, "name", "write") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let content = match req_str(args, "content", "write") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx.host.borrow_mut().write(ctx.plugin_id, name, content) {
                Ok(()) => HostOutcome::Ok(JsonValue::Bool(true)),
                Err(e) => HostOutcome::Err(format!("brulion.write: {e}")),
            }
        }
        "appendToJournal" => {
            if let Err(e) = ctx.require_write("appendToJournal") {
                return HostOutcome::Err(e);
            }
            let date = match req_str(args, "date", "appendToJournal") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let markdown = match req_str(args, "markdown", "appendToJournal") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx
                .host
                .borrow_mut()
                .append_to_journal(ctx.plugin_id, date, markdown)
            {
                Ok(()) => HostOutcome::Ok(JsonValue::Null),
                Err(e) => HostOutcome::Err(format!("brulion.appendToJournal: {e}")),
            }
        }
        "appendToPage" => {
            if let Err(e) = ctx.require_write("appendToPage") {
                return HostOutcome::Err(e);
            }
            let name = match req_str(args, "name", "appendToPage") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let markdown = match req_str(args, "markdown", "appendToPage") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx
                .host
                .borrow_mut()
                .append_to_page(ctx.plugin_id, name, markdown)
            {
                Ok(()) => HostOutcome::Ok(JsonValue::Null),
                Err(e) => HostOutcome::Err(format!("brulion.appendToPage: {e}")),
            }
        }
        "replaceBlock" => {
            if let Err(e) = ctx.require_write("replaceBlock") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "replaceBlock") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let text = match req_str(args, "text", "replaceBlock") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let task = opt_str(args, "task");
            match ctx
                .host
                .borrow_mut()
                .replace_block(ctx.plugin_id, reference, text, task)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.replaceBlock: {e}")),
            }
        }
        "insertBlock" => {
            if let Err(e) = ctx.require_write("insertBlock") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "insertBlock") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let markdown = match req_str(args, "markdown", "insertBlock") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let at = match opt_str(args, "where").unwrap_or("after") {
                "before" => InsertAt::Before,
                "after" | "" => InsertAt::After,
                "child" => InsertAt::Child,
                other => {
                    return HostOutcome::Err(format!(
                        "brulion.insertBlock: unknown placement \"{other}\" (expected \"before\", \"after\", or \"child\")"
                    ));
                }
            };
            match ctx
                .host
                .borrow_mut()
                .insert_block(ctx.plugin_id, reference, markdown, at)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.insertBlock: {e}")),
            }
        }
        "removeBlock" => {
            if let Err(e) = ctx.require_write("removeBlock") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "removeBlock") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx.host.borrow_mut().remove_block(ctx.plugin_id, reference) {
                Ok(()) => HostOutcome::Ok(JsonValue::Null),
                Err(e) => HostOutcome::Err(format!("brulion.removeBlock: {e}")),
            }
        }
        "setTask" => {
            if let Err(e) = ctx.require_write("setTask") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "setTask") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let status = match req_str(args, "status", "setTask") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx
                .host
                .borrow_mut()
                .set_task(ctx.plugin_id, reference, status)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.setTask: {e}")),
            }
        }
        "setProperty" => {
            if let Err(e) = ctx.require_write("setProperty") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "setProperty") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let key = match req_str(args, "key", "setProperty") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let value = match args.get("value") {
                None | Some(JsonValue::Null) => String::new(),
                Some(JsonValue::String(s)) => s.clone(),
                Some(JsonValue::Number(n)) => n.to_string(),
                Some(JsonValue::Bool(b)) => b.to_string(),
                _ => {
                    return HostOutcome::Err(
                        "brulion.setProperty: value must be text, number, or null".into(),
                    );
                }
            };
            match ctx
                .host
                .borrow_mut()
                .set_property(ctx.plugin_id, reference, key, &value)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.setProperty: {e}")),
            }
        }
        "setProperties" => {
            if let Err(e) = ctx.require_write("setProperties") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "setProperties") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let Some(arr) = args.get("props").and_then(JsonValue::as_array) else {
                return HostOutcome::Err("brulion.setProperties: missing `props` array".into());
            };
            if arr.len() > 64 {
                return HostOutcome::Err("brulion.setProperties: at most 64 properties".into());
            }
            let mut pairs = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(pair) = item.as_array() else {
                    return HostOutcome::Err(
                        "brulion.setProperties: each entry must be [key, value]".into(),
                    );
                };
                let Some(k) = pair.first().and_then(JsonValue::as_str) else {
                    return HostOutcome::Err("brulion.setProperties: key must be a string".into());
                };
                let v = match pair.get(1) {
                    None | Some(JsonValue::Null) => String::new(),
                    Some(JsonValue::String(s)) => s.clone(),
                    Some(JsonValue::Number(n)) => n.to_string(),
                    Some(JsonValue::Bool(b)) => b.to_string(),
                    _ => {
                        return HostOutcome::Err(
                            "brulion.setProperties: value must be text, number, or null".into(),
                        );
                    }
                };
                pairs.push((k.to_string(), v));
            }
            match ctx
                .host
                .borrow_mut()
                .set_properties(ctx.plugin_id, reference, &pairs)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.setProperties: {e}")),
            }
        }
        "replaceLine" => {
            if let Err(e) = ctx.require_write("replaceLine") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "replaceLine") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let text = match req_str(args, "text", "replaceLine") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx
                .host
                .borrow_mut()
                .replace_line(ctx.plugin_id, reference, text)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.replaceLine: {e}")),
            }
        }
        "insertLine" => {
            if let Err(e) = ctx.require_write("insertLine") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "insertLine") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let text = match req_str(args, "text", "insertLine") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let before = match opt_str(args, "where").unwrap_or("after") {
                "before" => true,
                "after" | "" => false,
                other => {
                    return HostOutcome::Err(format!(
                        "brulion.insertLine: unknown placement \"{other}\""
                    ));
                }
            };
            match ctx
                .host
                .borrow_mut()
                .insert_lines(ctx.plugin_id, reference, text, before)
            {
                Ok(new_ref) => HostOutcome::Ok(JsonValue::String(new_ref)),
                Err(e) => HostOutcome::Err(format!("brulion.insertLine: {e}")),
            }
        }
        "removeLine" => {
            if let Err(e) = ctx.require_write("removeLine") {
                return HostOutcome::Err(e);
            }
            let reference = match req_str(args, "ref", "removeLine") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match ctx.host.borrow_mut().remove_line(ctx.plugin_id, reference) {
                Ok(()) => HostOutcome::Ok(JsonValue::Null),
                Err(e) => HostOutcome::Err(format!("brulion.removeLine: {e}")),
            }
        }

        // ---- Helpers / Dates / Text -----------------------------------------------------------
        "today" => HostOutcome::Ok(JsonValue::String(ctx.host.borrow_mut().today())),
        "now" => HostOutcome::Ok(JsonValue::String(ctx.host.borrow_mut().now())),
        "weekStart" => HostOutcome::Ok(json!(ctx.host.borrow_mut().week_start())),
        "lang" => HostOutcome::Ok(JsonValue::String(ctx.host.borrow_mut().language())),
        "uiLang" => HostOutcome::Ok(JsonValue::String(ctx.host.borrow_mut().ui_language())),
        "daysBetween" => {
            let a = match req_str(args, "a", "daysBetween") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let b = match req_str(args, "b", "daysBetween") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match (parse_day(a), parse_day(b)) {
                (Some(from), Some(to)) => HostOutcome::Ok(json!(days_to(from, to))),
                _ => HostOutcome::Err(format!("brulion.daysBetween: invalid date: {a} / {b}")),
            }
        }
        "addDays" => add_days_op(args, false),
        "addMonths" => add_days_op(args, true),
        "weekday" => {
            let date = match req_str(args, "date", "weekday") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match parse_day(date) {
                Some(day) => HostOutcome::Ok(json!(day_of_week(day))),
                None => HostOutcome::Err(format!("brulion.weekday: invalid date: {date}")),
            }
        }
        "weekdayName" => name_op(ctx, args, false),
        "monthName" => name_op(ctx, args, true),
        "sorted" => {
            let Some(arr) = args.get("list").and_then(JsonValue::as_array) else {
                return HostOutcome::Err("brulion.sorted: missing `list` array".into());
            };
            if arr.len() > 100_000 {
                return HostOutcome::Err("brulion.sorted: at most 100000 strings".into());
            }
            let mut list = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return HostOutcome::Err("brulion.sorted: items must be strings".into());
                };
                list.push(s.to_string());
            }
            list.sort_by(|x, y| brulion_text::compare_names(x, y));
            HostOutcome::Ok(json!(list))
        }
        "fold" => {
            let text = match req_str(args, "text", "fold") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            HostOutcome::Ok(JsonValue::String(brulion_qt::simplified(
                &brulion_text::fold_key(text),
            )))
        }
        "lower" => {
            let text = match req_str(args, "text", "lower") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            HostOutcome::Ok(JsonValue::String(brulion_util::unicode::case_fold(
                &brulion_util::unicode::nfc(text),
            )))
        }
        "plain" => {
            let text = match req_str(args, "text", "plain") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            HostOutcome::Ok(JsonValue::String(plain_words(text)))
        }
        "formatNumber" => {
            let value = match opt_f64(args, "value") {
                Some(n) => n,
                None => return HostOutcome::Ok(JsonValue::String("—".into())),
            };
            let decimals = opt_f64(args, "decimals").unwrap_or(2.0);
            let language = ctx.host.borrow_mut().language();
            let comma = decimal_comma(ui_locale_or(&language));
            HostOutcome::Ok(JsonValue::String(format_number_text(
                value,
                count_from(decimals, 0, 10, 2),
                comma,
            )))
        }
        "parseRecurrence" => {
            let text = match req_str(args, "text", "parseRecurrence") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            match parse_recurrence(text) {
                Some(rule) => HostOutcome::Ok(variant_to_json(&rule_to_variant(&rule))),
                None => HostOutcome::Ok(JsonValue::Null),
            }
        }
        "parseWeekdays" => {
            let text = match req_str(args, "text", "parseWeekdays") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let days = parse_weekday_list(text);
            if days.is_empty() {
                HostOutcome::Ok(JsonValue::Null)
            } else {
                HostOutcome::Ok(json!(days))
            }
        }
        "formatRecurrence" => {
            let Some(rule_val) = args.get("rule") else {
                return HostOutcome::Err("brulion.formatRecurrence: missing `rule`".into());
            };
            let rule_map = match json_to_variant_map(rule_val) {
                Ok(m) => m,
                Err(e) => return HostOutcome::Err(format!("brulion.formatRecurrence: {e}")),
            };
            let rule = match rule_from_map(&rule_map) {
                Ok(r) => r,
                Err(e) => return HostOutcome::Err(format!("brulion.formatRecurrence: {e}")),
            };
            let mut language = opt_str(args, "lang").unwrap_or("").to_string();
            if language.is_empty() {
                language = ctx.host.borrow_mut().ui_language();
            } else if ui_locale_for(&language).is_none() {
                let codes: Vec<String> = ui_locales()
                    .iter()
                    .map(|l| format!("\"{}\"", language_code(*l)))
                    .collect();
                return HostOutcome::Err(format!(
                    "brulion.formatRecurrence: unknown language (expected {})",
                    codes.join(", ")
                ));
            }
            HostOutcome::Ok(JsonValue::String(format_recurrence(
                &rule,
                ui_locale_or(&language),
            )))
        }
        "toUtc" => to_utc_op(args, &ctx.host.borrow().time_zone()),
        "fromUtc" => from_utc_op(args, &ctx.host.borrow().time_zone()),
        "log" => {
            let text = opt_str(args, "text").unwrap_or("");
            let cut = cut_text(text, 4000);
            ctx.host.borrow_mut().log(ctx.plugin_id, &cut);
            HostOutcome::Ok(JsonValue::Null)
        }
        "status" => {
            let text = opt_str(args, "text").unwrap_or("");
            let clean = cut_text(&brulion_qt::simplified(text), 300);
            ctx.host.borrow_mut().status(ctx.plugin_id, &clean);
            HostOutcome::Ok(JsonValue::Null)
        }
        "timer" | "timer.set" => {
            if ctx.no_writes {
                return HostOutcome::Err("brulion.timer: cannot run in a macro or variable".into());
            }
            let seconds = match opt_f64(args, "seconds") {
                Some(n) if n.is_finite() => n.round() as i64,
                _ => return HostOutcome::Err("brulion.timer: missing `seconds`".into()),
            };
            if !(1..=86_400).contains(&seconds) {
                return HostOutcome::Err(
                    "brulion.timer: seconds must be between 1 and 86400".into(),
                );
            }
            let label = cut_text(
                opt_str(args, "label").unwrap_or(""),
                QuestionLimits::TIMER_LABEL,
            );
            let message = cut_text(
                opt_str(args, "message").unwrap_or(""),
                QuestionLimits::TIMER_MESSAGE,
            );
            let spec = TimerSpec {
                seconds,
                label: label.clone(),
                message: message.clone(),
            };
            ctx.host.borrow_mut().start_timer(ctx.plugin_id, &spec);
            ctx.app.timers.retain(|t| t.extension != ctx.plugin_id);
            ctx.app.timers.push(AppTimerRecord {
                extension: ctx.plugin_id.to_string(),
                seconds,
                label,
                message,
            });
            ctx.app.revision += 1;
            HostOutcome::Ok(JsonValue::Null)
        }
        "stopTimer" | "timer.clear" => {
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.stopTimer: cannot run in a macro or variable".into(),
                );
            }
            ctx.host.borrow_mut().stop_timer(ctx.plugin_id);
            let before = ctx.app.timers.len();
            ctx.app.timers.retain(|t| t.extension != ctx.plugin_id);
            if ctx.app.timers.len() != before {
                ctx.app.revision += 1;
            }
            HostOutcome::Ok(JsonValue::Null)
        }
        "timer.list" => {
            let items: Vec<JsonValue> = ctx
                .app
                .timers
                .iter()
                .filter(|t| t.extension == ctx.plugin_id)
                .map(|t| {
                    json!({
                        "extension": t.extension,
                        "seconds": t.seconds,
                        "label": t.label,
                        "message": t.message,
                    })
                })
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        "notify" => {
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.notify: cannot run in a macro or variable".into(),
                );
            }
            let text = opt_str(args, "text").unwrap_or("").trim();
            if text.is_empty() {
                return HostOutcome::Ok(json!({ "shown": false, "reason": "empty" }));
            }
            let spec = NotifySpec {
                title: cut_text(
                    &brulion_qt::simplified(opt_str(args, "title").unwrap_or("")),
                    QuestionLimits::NOTIFY_TITLE,
                ),
                text: cut_text(text, QuestionLimits::NOTIFY_TEXT),
                page: opt_str(args, "page").unwrap_or("").trim().to_string(),
            };
            match ctx.host.borrow_mut().notify(ctx.plugin_id, &spec) {
                Ok(()) => HostOutcome::Ok(json!({ "shown": true })),
                Err(reason) => HostOutcome::Ok(json!({ "shown": false, "reason": reason })),
            }
        }
        "setting" => {
            let key = match req_str(args, "key", "setting") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let values = effective_settings(ctx.host, ctx.plugin_id, ctx.settings_decl);
            let val = values.get(key).cloned().unwrap_or(Variant::Null);
            HostOutcome::Ok(variant_to_json(&val))
        }
        "settings" => {
            let values = effective_settings(ctx.host, ctx.plugin_id, ctx.settings_decl);
            HostOutcome::Ok(variant_map_to_json(&values))
        }
        "setSetting" => {
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.setSetting: cannot run in a macro or variable".into(),
                );
            }
            let key = match req_str(args, "key", "setSetting") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            if !is_setting_key(key) {
                return HostOutcome::Err(
                    "brulion.setSetting: a key is letters, digits, - and _ (at most 64)".into(),
                );
            }
            let raw_val = args.get("value").unwrap_or(&JsonValue::Null);
            let val = match validate_setting_json_value(raw_val) {
                Ok(v) => v,
                Err(e) => return HostOutcome::Err(format!("brulion.setSetting: {e}")),
            };
            if let Err(e) = validate_declared_setting(ctx.settings_decl, key, &val) {
                return HostOutcome::Err(format!("brulion.setSetting: {e}"));
            }
            match ctx.host.borrow_mut().set_setting(ctx.plugin_id, key, &val) {
                Ok(()) => HostOutcome::Ok(JsonValue::Null),
                Err(e) => HostOutcome::Err(format!("brulion.setSetting: {e}")),
            }
        }
        "aiModel" => {
            if !ctx.has_permission("ai") {
                return HostOutcome::Err(
                    "brulion.aiModel: permission denied: ai (needs `permissions: [ai]`)".into(),
                );
            }
            let map = ctx.host.borrow_mut().ai_model();
            if map.is_empty() {
                HostOutcome::Ok(JsonValue::Null)
            } else {
                HostOutcome::Ok(variant_map_to_json(&map))
            }
        }

        // ---- Suspending calls (ask / choose / form / ai) --------------------------------------
        "ask" => {
            if ctx.loading {
                return HostOutcome::Err(
                    "brulion.ask: a plugin cannot ask a question while loading".into(),
                );
            }
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.ask: a macro or template variable cannot wait for an answer".into(),
                );
            }
            let prompt = match req_str(args, "prompt", "ask") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let question = vmap([
                ("kind", vtext("ask")),
                ("prompt", vtext(question_text(prompt))),
            ]);
            HostOutcome::Suspend {
                kind: "ask".into(),
                question,
            }
        }
        "choose" => {
            if ctx.loading {
                return HostOutcome::Err(
                    "brulion.choose: a plugin cannot ask a question while loading".into(),
                );
            }
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.choose: a macro or template variable cannot wait for an answer".into(),
                );
            }
            let prompt = match req_str(args, "prompt", "choose") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let Some(opts_arr) = args.get("options").and_then(JsonValue::as_array) else {
                return HostOutcome::Err("brulion.choose: missing `options` array".into());
            };
            if opts_arr.len() > QuestionLimits::OPTIONS {
                return HostOutcome::Err(format!(
                    "brulion.choose: at most {} options",
                    QuestionLimits::OPTIONS
                ));
            }
            let mut options = Vec::with_capacity(opts_arr.len());
            for item in opts_arr {
                let Some(s) = item.as_str() else {
                    return HostOutcome::Err("brulion.choose: options must be strings".into());
                };
                options.push(cut_text(s, QuestionLimits::OPTION));
            }
            let question = vmap([
                ("kind", vtext("choose")),
                ("prompt", vtext(question_text(prompt))),
                ("options", Variant::StringList(options)),
            ]);
            HostOutcome::Suspend {
                kind: "choose".into(),
                question,
            }
        }
        "form" => {
            if ctx.loading {
                return HostOutcome::Err(
                    "brulion.form: a plugin cannot ask a question while loading".into(),
                );
            }
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.form: a macro or template variable cannot wait for an answer".into(),
                );
            }
            let title = match req_str(args, "title", "form") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let Some(fields_arr) = args.get("fields").and_then(JsonValue::as_array) else {
                return HostOutcome::Err("brulion.form: missing `fields` array".into());
            };
            if fields_arr.len() > QuestionLimits::FIELDS {
                return HostOutcome::Err(format!(
                    "brulion.form: at most {} fields",
                    QuestionLimits::FIELDS
                ));
            }
            let mut fields = Vec::with_capacity(fields_arr.len());
            for f in fields_arr {
                match json_to_variant(f) {
                    Ok(v) => fields.push(v),
                    Err(e) => return HostOutcome::Err(format!("brulion.form: {e}")),
                }
            }
            let question = vmap([
                ("kind", vtext("form")),
                ("title", vtext(cut_text(title, QuestionLimits::TITLE))),
                ("fields", Variant::List(fields)),
            ]);
            HostOutcome::Suspend {
                kind: "form".into(),
                question,
            }
        }
        "ai" => {
            if ctx.loading {
                return HostOutcome::Err("brulion.ai: cannot ask AI while loading".into());
            }
            if ctx.no_writes {
                return HostOutcome::Err(
                    "brulion.ai: a macro or template variable cannot wait for AI".into(),
                );
            }
            if !ctx.has_permission("ai") {
                return HostOutcome::Err(
                    "brulion.ai: permission denied: ai (needs `permissions: [ai]`)".into(),
                );
            }
            let request = match json_to_variant(args) {
                Ok(v) => v,
                Err(e) => return HostOutcome::Err(format!("brulion.ai: {e}")),
            };
            let question = vmap([("kind", vtext("ai")), ("request", request)]);
            HostOutcome::Suspend {
                kind: "ai".into(),
                question,
            }
        }
        _ => HostOutcome::Err(format!("unknown host operation: {op}")),
    }
}

fn dispatch_app_call(ctx: &mut DispatchCtx<'_>, op: &str, args: &JsonValue) -> HostOutcome {
    if app_operations().contains(&op) {
        let mutating = matches!(op, "set" | "navigate" | "open" | "back" | "run" | "toast");
        if mutating && let Err(e) = ctx.require_app(op, true) {
            return HostOutcome::Err(e);
        }
        let arg_map = match validate_app_operation_args(op, args) {
            Ok(m) => m,
            Err(e) => return HostOutcome::Err(format!("brulion.app.{op}: {e}")),
        };
        return match ctx.host.borrow_mut().app(ctx.plugin_id, op, &arg_map) {
            Ok(v) => HostOutcome::Ok(variant_to_json(&v)),
            Err(e) => HostOutcome::Err(format!("brulion.app.{op}: {e}")),
        };
    }

    match op {
        "theme" => {
            if let Err(e) = ctx.require_app("theme", false) {
                return HostOutcome::Err(e);
            }
            let tokens = args.get("tokens").unwrap_or(args);
            if tokens.is_null() {
                let before = ctx.app.themes.len();
                ctx.app.themes.retain(|t| t.extension != ctx.plugin_id);
                if ctx.app.themes.len() != before {
                    ctx.app.revision += 1;
                    ctx.host.borrow_mut().app_changed(ctx.plugin_id);
                }
                return HostOutcome::Ok(JsonValue::Null);
            }
            let map = match json_to_variant_map(tokens) {
                Ok(m) => m,
                Err(e) => return HostOutcome::Err(format!("brulion.app.theme: {e}")),
            };
            let layer: ThemeLayer = match theme_layer_from(&map) {
                Ok(l) => l,
                Err(e) => return HostOutcome::Err(format!("brulion.app.theme: {e}")),
            };
            ctx.app.themes.retain(|t| t.extension != ctx.plugin_id);
            ctx.app.themes.push(ThemeInfo {
                extension: ctx.plugin_id.to_string(),
                layer,
            });
            ctx.app.revision += 1;
            ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            HostOutcome::Ok(JsonValue::Null)
        }
        "contribute" => {
            if let Err(e) = ctx.require_app("contribute", false) {
                return HostOutcome::Err(e);
            }
            let slot = match req_str(args, "slot", "app.contribute") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            if !is_contribution_slot(slot) {
                return HostOutcome::Err(format!(
                    "brulion.app.contribute: unknown slot \"{slot}\""
                ));
            }
            let item_val = args.get("item").unwrap_or(&JsonValue::Null);
            let item_map = match json_to_variant_map(item_val) {
                Ok(m) => m,
                Err(e) => return HostOutcome::Err(format!("brulion.app.contribute: {e}")),
            };
            let mut item = match contribution_from(slot, &item_map) {
                Ok(c) => c,
                Err(e) => return HostOutcome::Err(format!("brulion.app.contribute: {e}")),
            };
            item.extension = ctx.plugin_id.to_string();
            let limits = contribution_limits(slot);
            let replacing =
                ctx.app.contributions.iter().any(|c| {
                    c.extension == item.extension && c.slot == item.slot && c.id == item.id
                });
            if !replacing {
                let own = ctx
                    .app
                    .contributions
                    .iter()
                    .filter(|c| c.extension == item.extension && c.slot == item.slot)
                    .count();
                if own >= limits.per_extension {
                    return HostOutcome::Err(format!(
                        "brulion.app.contribute: at most {} items per plugin in \"{slot}\"",
                        limits.per_extension
                    ));
                }
                let total = ctx
                    .app
                    .contributions
                    .iter()
                    .filter(|c| c.slot == item.slot)
                    .count();
                if total >= limits.all {
                    return HostOutcome::Err(format!(
                        "brulion.app.contribute: at most {} items in \"{slot}\"",
                        limits.all
                    ));
                }
            }
            ctx.app.contributions.retain(|c| {
                !(c.extension == item.extension && c.slot == item.slot && c.id == item.id)
            });
            ctx.app.contributions.push(item);
            ctx.app.revision += 1;
            ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            HostOutcome::Ok(JsonValue::Null)
        }
        "remove" => {
            if let Err(e) = ctx.require_app("remove", false) {
                return HostOutcome::Err(e);
            }
            let slot = match req_str(args, "slot", "app.remove") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            let id = match args.get("id") {
                None | Some(JsonValue::Null) => "",
                Some(JsonValue::String(s)) => s.as_str(),
                Some(_) => {
                    return HostOutcome::Err("brulion.app.remove: `id` must be a string".into());
                }
            };
            let removed = match slot {
                "inputRule" => {
                    let wanted = brulion_util::unicode::nfc(id).into_owned();
                    let before = ctx.app.input_rules.len();
                    ctx.app.input_rules.retain(|r| {
                        !(r.extension == ctx.plugin_id && (id.is_empty() || r.match_text == wanted))
                    });
                    ctx.app.input_rules.len() != before
                }
                "tagStyle" => {
                    let folded = tag_style_key(id);
                    let before = ctx.app.tag_styles.len();
                    ctx.app.tag_styles.retain(|t| {
                        !(t.extension == ctx.plugin_id
                            && (id.is_empty() || tag_style_key(&t.tag) == folded))
                    });
                    ctx.app.tag_styles.len() != before
                }
                "replaceView" => {
                    let before = ctx.app.view_replacements.len();
                    ctx.app.view_replacements.retain(|r| {
                        !(r.extension == ctx.plugin_id && (id.is_empty() || r.builtin == id))
                    });
                    ctx.app.view_replacements.len() != before
                }
                "decorate" => {
                    let before = ctx.app.decorators.len();
                    ctx.app.decorators.retain(|d| {
                        !(d.extension == ctx.plugin_id && (id.is_empty() || d.id == id))
                    });
                    ctx.app.decorators.len() != before
                }
                _ if is_contribution_slot(slot) => {
                    let before = ctx.app.contributions.len();
                    ctx.app.contributions.retain(|c| {
                        !(c.extension == ctx.plugin_id
                            && c.slot == slot
                            && (id.is_empty() || c.id == id))
                    });
                    ctx.app.contributions.len() != before
                }
                _ => {
                    return HostOutcome::Err(format!(
                        "brulion.app.remove: unknown slot \"{slot}\" ({}, or inputRule, tagStyle, replaceView, decorate)",
                        contribution_slots().join(", ")
                    ));
                }
            };
            if removed {
                ctx.app.revision += 1;
                ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            }
            HostOutcome::Ok(JsonValue::Bool(removed))
        }
        "contributions" => {
            let slot = opt_str(args, "slot").unwrap_or("");
            let items: Vec<JsonValue> = ctx
                .app
                .contributions_in(slot)
                .iter()
                .map(|c| variant_map_to_json(&contribution_table(c)))
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        "inputRule" => {
            if let Err(e) = ctx.require_app("inputRule", false) {
                return HostOutcome::Err(e);
            }
            let map = match json_to_variant_map(args) {
                Ok(m) => m,
                Err(e) => return HostOutcome::Err(format!("brulion.app.inputRule: {e}")),
            };
            let mut rule = match input_rule_from(&map) {
                Ok(r) => r,
                Err(e) => return HostOutcome::Err(format!("brulion.app.inputRule: {e}")),
            };
            rule.extension = ctx.plugin_id.to_string();
            let mut own = 0usize;
            let mut replaced = None;
            for existing in &mut ctx.app.input_rules {
                if existing.extension != ctx.plugin_id {
                    continue;
                }
                if existing.match_text == rule.match_text {
                    replaced = Some(*existing != rule);
                    if *existing != rule {
                        *existing = rule.clone();
                    }
                    break;
                }
                own += 1;
            }
            let changed = match replaced {
                Some(changed) => changed,
                None => {
                    if own >= MAX_INPUT_RULES_PER_EXTENSION {
                        return HostOutcome::Err(format!(
                            "brulion.app.inputRule: at most {MAX_INPUT_RULES_PER_EXTENSION} rules per plugin"
                        ));
                    }
                    if ctx.app.input_rules.len() >= MAX_INPUT_RULES {
                        return HostOutcome::Err(format!(
                            "brulion.app.inputRule: at most {MAX_INPUT_RULES} rules of all plugins"
                        ));
                    }
                    ctx.app.input_rules.push(rule);
                    true
                }
            };
            if changed {
                ctx.app.revision += 1;
                ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            }
            HostOutcome::Ok(JsonValue::Null)
        }
        "inputRules" => {
            let items: Vec<JsonValue> = ctx
                .app
                .input_rules
                .iter()
                .map(|r| variant_map_to_json(&input_rule_table(r)))
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        "tagStyle" => {
            if let Err(e) = ctx.require_app("tagStyle", false) {
                return HostOutcome::Err(e);
            }
            let map = match json_to_variant_map(args) {
                Ok(m) => m,
                Err(e) => return HostOutcome::Err(format!("brulion.app.tagStyle: {e}")),
            };
            let mut style = match tag_style_from(&map) {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(format!("brulion.app.tagStyle: {e}")),
            };
            style.extension = ctx.plugin_id.to_string();
            let key = tag_style_key(&style.tag);
            let mut at = None;
            let mut own = 0usize;
            for (i, existing) in ctx.app.tag_styles.iter().enumerate() {
                if existing.extension != ctx.plugin_id {
                    continue;
                }
                if tag_style_key(&existing.tag) == key {
                    at = Some(i);
                } else {
                    own += 1;
                }
            }
            if let Some(idx) = at {
                if ctx.app.tag_styles[idx] == style {
                    return HostOutcome::Ok(JsonValue::Null);
                }
                ctx.app.tag_styles.remove(idx);
            } else if own >= MAX_TAG_STYLES_PER_EXTENSION {
                return HostOutcome::Err(format!(
                    "brulion.app.tagStyle: at most {MAX_TAG_STYLES_PER_EXTENSION} styles per plugin"
                ));
            } else if ctx.app.tag_styles.len() >= MAX_TAG_STYLES {
                return HostOutcome::Err(format!(
                    "brulion.app.tagStyle: at most {MAX_TAG_STYLES} styles of all plugins"
                ));
            }
            ctx.app.tag_styles.push(style);
            ctx.app.revision += 1;
            ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            HostOutcome::Ok(JsonValue::Null)
        }
        "tagStyles" => {
            let items: Vec<JsonValue> = ctx
                .app
                .tag_styles
                .iter()
                .map(|s| variant_map_to_json(&tag_style_table(s)))
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        "replaceView" => {
            if let Err(e) = ctx.require_app("replaceView", false) {
                return HostOutcome::Err(e);
            }
            let builtin = match req_str(args, "builtin", "app.replaceView") {
                Ok(s) => s,
                Err(e) => return HostOutcome::Err(e),
            };
            if matches!(builtin, "settings" | "extensions") {
                return HostOutcome::Err(format!(
                    "brulion.app.replaceView: protected view \"{builtin}\" cannot be replaced"
                ));
            }
            let view_val = args.get("view").unwrap_or(&JsonValue::Null);
            if view_val.is_null() {
                let before = ctx.app.view_replacements.len();
                ctx.app
                    .view_replacements
                    .retain(|r| !(r.extension == ctx.plugin_id && r.builtin == builtin));
                if ctx.app.view_replacements.len() != before {
                    ctx.app.revision += 1;
                    ctx.host.borrow_mut().app_changed(ctx.plugin_id);
                }
                return HostOutcome::Ok(JsonValue::Null);
            }
            let view_name = match view_val.as_str() {
                Some(s) => s,
                None => {
                    return HostOutcome::Err(
                        "brulion.app.replaceView: `view` must be a string".into(),
                    );
                }
            };
            let params_map = match args.get("params") {
                Some(p) if !p.is_null() => match json_to_variant_map(p) {
                    Ok(m) => m,
                    Err(e) => return HostOutcome::Err(format!("brulion.app.replaceView: {e}")),
                },
                _ => VariantMap::new(),
            };
            let mut replacement = match view_replacement_from(builtin, view_name, &params_map) {
                Ok(r) => r,
                Err(e) => return HostOutcome::Err(format!("brulion.app.replaceView: {e}")),
            };
            if !ctx.loading && !ctx.known_views.iter().any(|v| v == view_name) {
                return HostOutcome::Err(format!(
                    "brulion.app.replaceView: the plugin has no view \"{view_name}\""
                ));
            }
            replacement.extension = ctx.plugin_id.to_string();
            let existing_at = ctx.app.view_replacements.iter().position(|r| {
                r.extension == replacement.extension && r.builtin == replacement.builtin
            });
            if let Some(idx) = existing_at {
                if ctx.app.view_replacements[idx] == replacement {
                    return HostOutcome::Ok(JsonValue::Null);
                }
                ctx.app.view_replacements.remove(idx);
            } else if ctx.app.view_replacements.len() >= MAX_VIEW_REPLACEMENTS {
                return HostOutcome::Err(format!(
                    "brulion.app.replaceView: at most {MAX_VIEW_REPLACEMENTS} views replaced by all plugins"
                ));
            }
            ctx.app.view_replacements.push(replacement);
            ctx.app.revision += 1;
            ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            HostOutcome::Ok(JsonValue::Null)
        }
        "replacedViews" => {
            let items: Vec<JsonValue> = ctx
                .app
                .view_replacements
                .iter()
                .map(|r| variant_map_to_json(&view_replacement_table(r)))
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        "decorate" => {
            if let Err(e) = ctx.require_app("decorate", false) {
                return HostOutcome::Err(e);
            }
            let id = match req_str(args, "id", "app.decorate") {
                Ok(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => return HostOutcome::Err("brulion.app.decorate: missing `id`".into()),
            };
            let slot = match req_str(args, "slot", "app.decorate") {
                Ok(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => return HostOutcome::Err("brulion.app.decorate: missing `slot`".into()),
            };
            if is_protected_slot(&slot) {
                return HostOutcome::Err(format!(
                    "brulion.app.decorate: cannot decorate protected slot \"{slot}\""
                ));
            }
            if !is_decorator_slot(&slot) {
                return HostOutcome::Err(format!(
                    "brulion.app.decorate: unknown decorator slot \"{slot}\""
                ));
            }
            let view = match req_str(args, "view", "app.decorate") {
                Ok(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => return HostOutcome::Err("brulion.app.decorate: missing `view`".into()),
            };
            if !ctx.loading && !ctx.known_views.iter().any(|v| v == &view) {
                return HostOutcome::Err(format!(
                    "brulion.app.decorate: the plugin has no view \"{view}\""
                ));
            }
            let cardinality = opt_str(args, "cardinality").unwrap_or("wrap").trim();
            if !matches!(cardinality, "wrap" | "single" | "list" | "keyed" | "chain") {
                return HostOutcome::Err(format!(
                    "brulion.app.decorate: unknown cardinality \"{cardinality}\""
                ));
            }
            let entry_key = opt_str(args, "entryKey")
                .or_else(|| opt_str(args, "key"))
                .unwrap_or("")
                .trim()
                .to_string();
            if cardinality == "keyed" && entry_key.is_empty() {
                return HostOutcome::Err(
                    "brulion.app.decorate: keyed decorator requires non-empty `entryKey`".into(),
                );
            }
            let priority = args
                .get("priority")
                .and_then(JsonValue::as_i64)
                .unwrap_or(0)
                .clamp(-10_000, 10_000) as i32;
            let order = args
                .get("order")
                .and_then(JsonValue::as_i64)
                .map(|n| n.clamp(-10_000, 10_000) as i32);
            let params = match args.get("params") {
                None | Some(JsonValue::Null) => JsonValue::Null,
                Some(JsonValue::Object(map)) => {
                    let val = JsonValue::Object(map.clone());
                    if val.to_string().len() > MAX_VIEW_REPLACEMENT_PARAMS {
                        return HostOutcome::Err(format!(
                            "brulion.app.decorate: `params` is at most {MAX_VIEW_REPLACEMENT_PARAMS} bytes as JSON"
                        ));
                    }
                    val
                }
                Some(_) => {
                    return HostOutcome::Err(
                        "brulion.app.decorate: `params` must be a JSON object".into(),
                    );
                }
            };
            const MAX_DECORATORS_PER_EXT: usize = 32;
            const MAX_DECORATORS_TOTAL: usize = 128;
            let dec = AppDecorator {
                extension: ctx.plugin_id.to_string(),
                id,
                slot,
                cardinality: cardinality.to_string(),
                priority,
                order,
                entry_key,
                view,
                params,
            };
            let existing = ctx
                .app
                .decorators
                .iter()
                .position(|d| d.extension == dec.extension && d.id == dec.id);
            if let Some(idx) = existing {
                if ctx.app.decorators[idx] == dec {
                    return HostOutcome::Ok(JsonValue::Null);
                }
                ctx.app.decorators[idx] = dec;
            } else {
                let per_ext = ctx
                    .app
                    .decorators
                    .iter()
                    .filter(|d| d.extension == dec.extension)
                    .count();
                if per_ext >= MAX_DECORATORS_PER_EXT {
                    return HostOutcome::Err(format!(
                        "brulion.app.decorate: at most {MAX_DECORATORS_PER_EXT} decorators per plugin"
                    ));
                }
                if ctx.app.decorators.len() >= MAX_DECORATORS_TOTAL {
                    return HostOutcome::Err(format!(
                        "brulion.app.decorate: at most {MAX_DECORATORS_TOTAL} decorators total"
                    ));
                }
                ctx.app.decorators.push(dec);
            }
            ctx.app.revision += 1;
            ctx.host.borrow_mut().app_changed(ctx.plugin_id);
            HostOutcome::Ok(JsonValue::Null)
        }
        "decorators" => {
            let slot = opt_str(args, "slot").unwrap_or("");
            let items: Vec<JsonValue> = ctx
                .app
                .decorators_in(slot)
                .into_iter()
                .map(|d| {
                    let mut obj = serde_json::Map::new();
                    obj.insert("extension".into(), json!(d.extension));
                    obj.insert("id".into(), json!(d.id));
                    obj.insert("slot".into(), json!(d.slot));
                    obj.insert("cardinality".into(), json!(d.cardinality));
                    obj.insert("priority".into(), json!(d.priority));
                    if let Some(order) = d.order {
                        obj.insert("order".into(), json!(order));
                    }
                    if !d.entry_key.is_empty() {
                        obj.insert("entryKey".into(), json!(d.entry_key));
                    }
                    obj.insert("view".into(), json!(d.view));
                    if !d.params.is_null() {
                        obj.insert("params".into(), d.params);
                    }
                    JsonValue::Object(obj)
                })
                .collect();
            HostOutcome::Ok(JsonValue::Array(items))
        }
        _ => HostOutcome::Err(format!("unknown brulion.app operation: {op}")),
    }
}

pub(crate) fn effective_settings(
    host: &Rc<RefCell<dyn Host>>,
    plugin_id: &str,
    settings_decl: &[Variant],
) -> VariantMap {
    let mut stored = host.borrow_mut().settings(plugin_id);
    for decl in settings_decl {
        let key = decl.get("key").to_qstring();
        if key.is_empty() {
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(e) = stored.entry(key) {
            let default = decl.get("value");
            if !default.is_null() {
                e.insert(default);
            }
        }
    }
    stored
}

fn format_number_text(value: f64, decimals: i64, comma: bool) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "—".into()
        } else if value > 0.0 {
            "∞".into()
        } else {
            "−∞".into()
        };
    }
    let decimals = decimals.clamp(0, 10) as usize;
    let mut s = brulion_qt::number_f(value, decimals);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    if comma {
        s = s.replace('.', ",");
    }
    s
}

fn add_days_op(args: &JsonValue, months: bool) -> HostOutcome {
    let op = if months { "addMonths" } else { "addDays" };
    let date = match req_str(args, "date", op) {
        Ok(s) => s,
        Err(e) => return HostOutcome::Err(e),
    };
    let Some(n) = opt_f64(args, "n") else {
        return HostOutcome::Err(format!("brulion.{op}: missing number `n`"));
    };
    let Some(day) = parse_day(date) else {
        return HostOutcome::Err(format!("brulion.{op}: invalid date: {date}"));
    };
    let limit = if months { 120_000.0 } else { 3_660_000.0 };
    if !n.is_finite() || n != n.floor() || n.abs() > limit {
        return HostOutcome::Err(format!("brulion.{op}: `n` must be a whole number"));
    }
    let result = if months {
        add_months(day, n as i64)
    } else {
        add_days(day, n as i64)
    };
    match result {
        Some(r) if (1..=9999).contains(&r.year()) => {
            HostOutcome::Ok(JsonValue::String(iso_date(r)))
        }
        _ => HostOutcome::Err(format!("brulion.{op}: date out of range")),
    }
}

fn name_op(ctx: &DispatchCtx<'_>, args: &JsonValue, month: bool) -> HostOutcome {
    let op = if month { "monthName" } else { "weekdayName" };
    let Some(n) = opt_f64(args, "n") else {
        return HostOutcome::Err(format!("brulion.{op}: missing number `n`"));
    };
    let high = if month { 12.0 } else { 7.0 };
    if n != n.floor() || n < 1.0 || n > high {
        return HostOutcome::Err(format!(
            "brulion.{op}: `n` must be a whole number from 1 to {}",
            high as i64
        ));
    }
    let form = match opt_str(args, "form").unwrap_or("") {
        "short" => NameForm::Short,
        "of" => NameForm::Genitive,
        "" | "full" => NameForm::Nominative,
        _ => {
            return HostOutcome::Err(format!(
                "brulion.{op}: form must be \"full\", \"short\", or \"of\""
            ));
        }
    };
    let lang = ctx.host.borrow_mut().ui_language();
    let locale = ui_locale_or(&lang);
    let name = if month {
        month_name(n as i64, locale, form)
    } else {
        weekday_name(n as i64, locale, form)
    };
    HostOutcome::Ok(JsonValue::String(name.to_string()))
}

fn rule_to_variant(rule: &RecurrenceRule) -> Variant {
    let freq = match rule.freq {
        Freq::Day => "day",
        Freq::Week => "week",
        Freq::Month => "month",
        Freq::Year => "year",
    };
    let mut map = VariantMap::new();
    map.insert("every".into(), vtext(freq));
    map.insert("interval".into(), Variant::Int(rule.interval));
    if !rule.weekdays.is_empty() {
        map.insert(
            "weekdays".into(),
            Variant::List(rule.weekdays.iter().map(|d| Variant::Int(*d)).collect()),
        );
    }
    if let Some(day) = rule.month_day {
        map.insert("monthDay".into(), Variant::Int(day));
    }
    if rule.last_day_of_month {
        map.insert("lastDay".into(), Variant::Bool(true));
    }
    if rule.weekdays_only {
        map.insert("workdays".into(), Variant::Bool(true));
    }
    if rule.when_done {
        map.insert("whenDone".into(), Variant::Bool(true));
    }
    Variant::Map(map)
}

fn rule_from_map(map: &VariantMap) -> Result<RecurrenceRule, String> {
    let mut rule = RecurrenceRule::default();
    let every = map
        .get("every")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    rule.freq = match every.as_str() {
        "day" => Freq::Day,
        "week" => Freq::Week,
        "month" => Freq::Month,
        "year" => Freq::Year,
        _ => return Err("every must be \"day\", \"week\", \"month\" or \"year\"".into()),
    };
    let interval = map.get("interval").map(VariantExt::to_i64).unwrap_or(1);
    if !(1..=999).contains(&interval) {
        return Err("interval must be a whole number from 1 to 999".into());
    }
    rule.interval = interval;
    for d in map
        .get("weekdays")
        .map(VariantExt::to_list)
        .unwrap_or_default()
    {
        let day = d.to_i64();
        if !(1..=7).contains(&day) {
            return Err("weekdays must be numbers from 1 to 7".into());
        }
        if !rule.weekdays.contains(&day) {
            rule.weekdays.push(day);
        }
    }
    rule.weekdays.sort_unstable();
    if let Some(day) = map.get("monthDay")
        && !day.is_null()
    {
        let d = day.to_i64();
        if !(1..=31).contains(&d) {
            return Err("monthDay must be from 1 to 31".into());
        }
        rule.month_day = Some(d);
    }
    rule.last_day_of_month = map.get("lastDay").is_some_and(VariantExt::to_bool);
    rule.weekdays_only = map.get("workdays").is_some_and(VariantExt::to_bool);
    rule.when_done = map.get("whenDone").is_some_and(VariantExt::to_bool);
    Ok(rule)
}

fn parse_hms(s: &str) -> Option<(i8, i8, i8)> {
    let parts: Vec<&str> = s.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let num = |p: &str, max_len: usize| -> Option<i8> {
        if p.is_empty() || p.len() > max_len || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        p.parse::<i8>().ok()
    };
    let hour = num(parts[0], 2)?;
    let minute = if parts[1].len() == 2 {
        num(parts[1], 2)?
    } else {
        return None;
    };
    let second = if parts.len() == 3 {
        if parts[2].len() == 2 {
            num(parts[2], 2)?
        } else {
            return None;
        }
    } else {
        0
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

fn to_utc_op(args: &JsonValue, time_zone: &jiff::tz::TimeZone) -> HostOutcome {
    let original = match req_str(args, "datetime", "toUtc") {
        Ok(s) => s,
        Err(e) => return HostOutcome::Err(e),
    };
    let t = original.trim();
    let head: String = t.chars().take(10).collect();
    let rest: Vec<char> = t.chars().collect();
    let date = parse_day(&head);
    let mut time = Some((0i8, 0i8, 0i8));
    if rest.len() > 10 {
        let tail: String = rest[11.min(rest.len())..].iter().collect();
        time = parse_hms(tail.trim());
    }
    let separator_ok = rest.len() <= 10 || rest[10] == ' ' || rest[10] == 'T';
    let (Some(date), Some((h, m, s)), true) = (date, time, separator_ok) else {
        return HostOutcome::Err(format!("brulion.toUtc: not a date and time: {original}"));
    };
    let local = date.at(h, m, s, 0);
    let Ok(timestamp) = time_zone.to_timestamp(local) else {
        return HostOutcome::Err(format!("brulion.toUtc: not a date and time: {original}"));
    };
    let utc = jiff::tz::TimeZone::UTC.to_datetime(timestamp);
    HostOutcome::Ok(JsonValue::String(format!(
        "{}T{:02}:{:02}:{:02}.000Z",
        iso_date(utc.date()),
        utc.hour(),
        utc.minute(),
        utc.second()
    )))
}

fn from_utc_op(args: &JsonValue, time_zone: &jiff::tz::TimeZone) -> HostOutcome {
    let text = match req_str(args, "iso", "fromUtc") {
        Ok(s) => s,
        Err(e) => return HostOutcome::Err(e),
    };
    let Some(at) = brulion_qt::date_time_from_iso(text.trim()) else {
        return HostOutcome::Ok(JsonValue::Null);
    };
    let offset = match at.zone {
        IsoZone::Local => return HostOutcome::Ok(JsonValue::Null),
        IsoZone::Utc => 0,
        IsoZone::Offset(s) => s,
    };
    let Some(date) = make_date(i64::from(at.year), i64::from(at.month), i64::from(at.day)) else {
        return HostOutcome::Ok(JsonValue::Null);
    };
    let civil = date.at(at.hour as i8, at.minute as i8, at.second as i8, 0);
    let Ok(offset) = jiff::tz::Offset::from_seconds(offset) else {
        return HostOutcome::Ok(JsonValue::Null);
    };
    let Ok(ts) = offset.to_timestamp(civil) else {
        return HostOutcome::Ok(JsonValue::Null);
    };
    let local = time_zone.to_datetime(ts);
    HostOutcome::Ok(JsonValue::String(format!(
        "{} {:02}:{:02}",
        iso_date(local.date()),
        local.hour(),
        local.minute()
    )))
}

fn is_setting_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn validate_setting_json_value(raw: &JsonValue) -> Result<Variant, String> {
    match raw {
        JsonValue::Null => Ok(Variant::Null),
        JsonValue::Bool(b) => Ok(Variant::Bool(*b)),
        JsonValue::String(s) => {
            if brulion_util::strings::utf16_len(s) > QuestionLimits::SETTING_TEXT {
                return Err(format!(
                    "a text of at most {} characters",
                    QuestionLimits::SETTING_TEXT
                ));
            }
            Ok(Variant::String(s.clone()))
        }
        JsonValue::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Variant::Int(i))
            } else if let Some(u) = n.as_u64() {
                if let Ok(i) = i64::try_from(u) {
                    Ok(Variant::Int(i))
                } else {
                    let f = u as f64;
                    if !f.is_finite() {
                        return Err("the number must be finite".into());
                    }
                    Ok(Variant::Double(f))
                }
            } else if let Some(f) = n.as_f64() {
                if !f.is_finite() {
                    return Err("the number must be finite".into());
                }
                Ok(Variant::Double(f))
            } else {
                Err("the number must be finite".into())
            }
        }
        JsonValue::Array(_) | JsonValue::Object(_) => {
            Err("a setting is a text, a number, true / false, or null".into())
        }
    }
}

fn declared_setting_kind(field: &VariantMap) -> String {
    let explicit = field
        .get("kind")
        .map(Variant::to_qstring)
        .unwrap_or_default();
    if !explicit.is_empty() {
        return explicit;
    }
    let initial = field.get("value").cloned().unwrap_or(Variant::Null);
    if field.contains_key("options") {
        "choice".into()
    } else if matches!(initial, Variant::Bool(_)) {
        "toggle".into()
    } else if initial.is_number()
        || (matches!(initial, Variant::Null)
            && (field.contains_key("min") || field.contains_key("max")))
    {
        "number".into()
    } else {
        "text".into()
    }
}

fn validate_declared_setting(
    settings_decl: &[Variant],
    key: &str,
    value: &Variant,
) -> Result<(), String> {
    if matches!(value, Variant::Null) {
        return Ok(());
    }
    for decl in settings_decl {
        let field = decl.to_map();
        if field.get("key").map(Variant::to_qstring).as_deref() != Some(key) {
            continue;
        }
        let kind = declared_setting_kind(&field);
        match kind.as_str() {
            "button" | "heading" => {
                return Err(format!("\"{key}\" is a {kind}: it has no value"));
            }
            "number" => {
                if !value.is_number() || !value.to_f64().is_finite() {
                    return Err(format!("\"{key}\" must be a finite number"));
                }
                let n = value.to_f64();
                if field
                    .get("min")
                    .is_some_and(|m| m.is_number() && n < m.to_f64())
                    || field
                        .get("max")
                        .is_some_and(|m| m.is_number() && n > m.to_f64())
                {
                    return Err(format!("\"{key}\" is out of range"));
                }
            }
            "toggle" => {
                if !matches!(value, Variant::Bool(_)) {
                    return Err(format!("\"{key}\" must be true or false"));
                }
            }
            "choice" => {
                let options = field
                    .get("options")
                    .map(Variant::to_string_list)
                    .unwrap_or_default();
                if !value.is_text() || !options.contains(&value.to_qstring()) {
                    return Err(format!("\"{key}\" must be one of its options"));
                }
            }
            _ => {
                if !value.is_text()
                    || brulion_util::strings::utf16_len(&value.to_qstring())
                        > QuestionLimits::SETTING_TEXT
                {
                    return Err(format!("\"{key}\" must be a text"));
                }
            }
        }
    }
    Ok(())
}

fn validate_app_operation_args(op: &str, args: &JsonValue) -> Result<VariantMap, String> {
    let mut out = VariantMap::new();
    match op {
        "get" => {
            let key = args
                .get("key")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "missing string field `key`".to_string())?;
            out.insert("key".into(), vtext(key));
            Ok(out)
        }
        "set" => {
            let key = args
                .get("key")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "missing string field `key`".to_string())?;
            let value = args
                .get("value")
                .ok_or_else(|| "missing field `value`".to_string())?;
            out.insert("key".into(), vtext(key));
            out.insert("value".into(), json_to_variant(value)?);
            Ok(out)
        }
        "navigate" => {
            let route = args
                .get("route")
                .ok_or_else(|| "missing field `route` (string or route object)".to_string())?;
            if !matches!(route, JsonValue::String(_) | JsonValue::Object(_)) {
                return Err("`route` must be a view name string or a route object".into());
            }
            out.insert("route".into(), json_to_variant(route)?);
            Ok(out)
        }
        "open" => {
            let page = args
                .get("page")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "missing string field `page`".to_string())?;
            let trimmed = page.trim();
            if trimmed.is_empty() {
                return Err("the page's name is empty".into());
            }
            out.insert("page".into(), vtext(trimmed));
            if let Some(line_val) = args.get("line")
                && !line_val.is_null()
            {
                let line = line_val
                    .as_i64()
                    .or_else(|| {
                        line_val
                            .as_f64()
                            .filter(|f| f.is_finite() && *f == f.floor())
                            .map(|f| f as i64)
                    })
                    .unwrap_or(0);
                if line < 1 {
                    return Err("`line` is a line of the page, counted from 1".into());
                }
                out.insert("line".into(), Variant::Int(line));
            }
            if let Some(side_val) = args.get("side")
                && !side_val.is_null()
            {
                let side = side_val
                    .as_bool()
                    .ok_or_else(|| "`side` must be a boolean".to_string())?;
                out.insert("side".into(), Variant::Bool(side));
            }
            Ok(out)
        }
        "run" => {
            let id = args
                .get("id")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "missing string field `id`".to_string())?;
            out.insert("id".into(), vtext(id.trim()));
            Ok(out)
        }
        "toast" => {
            let text = args
                .get("text")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "missing string field `text`".to_string())?;
            if text.trim().is_empty() {
                return Err("the text is empty".into());
            }
            out.insert(
                "text".into(),
                vtext(cut_text(
                    &brulion_qt::simplified(text),
                    QuestionLimits::TIMER_MESSAGE,
                )),
            );
            if let Some(tone_val) = args.get("tone")
                && !tone_val.is_null()
            {
                let tone = tone_val
                    .as_str()
                    .ok_or_else(|| "`tone` must be a string".to_string())?;
                if !tone.is_empty() {
                    if !["success", "danger", "warning", "info", "accent"].contains(&tone) {
                        return Err(
                            "`tone` must be success, danger, warning, info, or accent".into()
                        );
                    }
                    out.insert("tone".into(), vtext(tone));
                }
            }
            if let Some(btn_val) = args.get("button")
                && !btn_val.is_null()
            {
                let Some(btn) = btn_val.as_object() else {
                    return Err("`button` must be an object { label, command }".into());
                };
                let label = brulion_qt::simplified(
                    btn.get("label").and_then(JsonValue::as_str).unwrap_or(""),
                );
                let command = btn
                    .get("command")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if label.is_empty() || command.is_empty() || btn.len() != 2 {
                    return Err(
                        "a button is { label, command } (one of the plugin's commands)".into(),
                    );
                }
                let mut b = VariantMap::new();
                b.insert(
                    "label".into(),
                    vtext(cut_text(&label, QuestionLimits::LABEL)),
                );
                b.insert("command".into(), vtext(command));
                out.insert("button".into(), Variant::Map(b));
            }
            Ok(out)
        }
        _ => json_to_variant_map(args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_extensions::host::HostError;

    #[derive(Default)]
    struct StubHost {
        stopped_timers: usize,
        saved_settings: Vec<(String, Variant)>,
        app_calls: Vec<(String, VariantMap)>,
        ai_model_map: VariantMap,
    }

    impl Host for StubHost {
        fn pages(&mut self, _tag: &str) -> Vec<String> {
            Vec::new()
        }
        fn read(&mut self, _page: &str) -> Option<String> {
            None
        }
        fn page(&mut self, _page: &str) -> VariantMap {
            VariantMap::new()
        }
        fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
            Vec::new()
        }
        fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
            Vec::new()
        }
        fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
            Err("unused".into())
        }
        fn write(&mut self, _ext: &str, _page: &str, _content: &str) -> Result<(), HostError> {
            Ok(())
        }
        fn append_to_journal(
            &mut self,
            _ext: &str,
            _date: &str,
            _markdown: &str,
        ) -> Result<(), HostError> {
            Ok(())
        }
        fn replace_block(
            &mut self,
            _ext: &str,
            _reference: &str,
            _text: &str,
            _task: Option<&str>,
        ) -> Result<String, HostError> {
            Ok(String::new())
        }
        fn today(&mut self) -> String {
            "2026-11-13".into()
        }
        fn language(&mut self) -> String {
            "en".into()
        }
        fn ui_language(&mut self) -> String {
            "en".into()
        }
        fn timer(&mut self, _ext: &str, _seconds: i64, _label: &str) {}
        fn stop_timer(&mut self, _ext: &str) {
            self.stopped_timers += 1;
        }
        fn log(&mut self, _ext: &str, _message: &str) {}
        fn set_setting(&mut self, _ext: &str, key: &str, value: &Variant) -> Result<(), HostError> {
            self.saved_settings.push((key.to_string(), value.clone()));
            Ok(())
        }
        fn ai_model(&mut self) -> VariantMap {
            self.ai_model_map.clone()
        }
        fn app(
            &mut self,
            _ext: &str,
            operation: &str,
            args: &VariantMap,
        ) -> Result<Variant, HostError> {
            self.app_calls.push((operation.to_string(), args.clone()));
            Ok(Variant::Null)
        }
    }

    fn make_host(stub: StubHost) -> (Rc<RefCell<StubHost>>, Rc<RefCell<dyn Host>>) {
        let concrete = Rc::new(RefCell::new(stub));
        let dyn_host: Rc<RefCell<dyn Host>> = concrete.clone();
        (concrete, dyn_host)
    }

    #[test]
    fn ai_model_enforces_ai_permission() {
        let mut stub = StubHost::default();
        stub.ai_model_map.insert("name".into(), vtext("local-llm"));
        let (_, host) = make_host(stub);
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();

        let no_perms: Vec<String> = Vec::new();
        let mut ctx = DispatchCtx {
            plugin_id: "p",
            permissions: &no_perms,
            data: &data,
            data_cache: &mut cache,
            settings_decl: &[],
            host: &host,
            no_writes: false,
            loading: false,
            reads: &mut reads,
            app: &mut app,
            known_views: &[],
        };
        match dispatch_host_call(&mut ctx, "aiModel", &json!({})) {
            HostOutcome::Err(msg) => assert!(msg.contains("permission denied: ai"), "{msg}"),
            other => panic!("expected permission error, got {other:?}"),
        }

        let ai_perms = vec!["ai".to_string()];
        ctx.permissions = &ai_perms;
        match dispatch_host_call(&mut ctx, "aiModel", &json!({})) {
            HostOutcome::Ok(val) => assert_eq!(val["name"], "local-llm"),
            other => panic!("expected aiModel result, got {other:?}"),
        }
    }

    #[test]
    fn stop_timer_blocked_in_macro_and_allowed_otherwise() {
        let (stub, host) = make_host(StubHost::default());
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();
        let mut ctx = DispatchCtx {
            plugin_id: "p",
            permissions: &[],
            data: &data,
            data_cache: &mut cache,
            settings_decl: &[],
            host: &host,
            no_writes: true,
            loading: false,
            reads: &mut reads,
            app: &mut app,
            known_views: &[],
        };
        match dispatch_host_call(&mut ctx, "stopTimer", &json!({})) {
            HostOutcome::Err(msg) => assert!(msg.contains("macro"), "{msg}"),
            other => panic!("expected macro block, got {other:?}"),
        }
        assert_eq!(stub.borrow().stopped_timers, 0);

        ctx.no_writes = false;
        assert!(matches!(
            dispatch_host_call(&mut ctx, "stopTimer", &json!({})),
            HostOutcome::Ok(_)
        ));
        assert_eq!(stub.borrow().stopped_timers, 1);
    }

    #[test]
    fn input_rules_enforce_caps_and_remove() {
        let (_, host) = make_host(StubHost::default());
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();
        let perms = vec!["app".to_string()];

        // Fill per-plugin cap (64) across 4 plugins -> global cap (256).
        for p_idx in 0..4 {
            let pid = format!("p{p_idx}");
            let mut ctx = DispatchCtx {
                plugin_id: &pid,
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &[],
            };
            for i in 0..MAX_INPUT_RULES_PER_EXTENSION {
                let res = dispatch_host_call(
                    &mut ctx,
                    "app.inputRule",
                    &json!({ "match": format!("m{i}"), "replace": format!("r{i}") }),
                );
                assert!(matches!(res, HostOutcome::Ok(_)), "{res:?}");
            }
            // 65th rule for same plugin rejected.
            let over = dispatch_host_call(
                &mut ctx,
                "app.inputRule",
                &json!({ "match": "overflow", "replace": "x" }),
            );
            assert!(
                matches!(over, HostOutcome::Err(_)),
                "expected per-plugin cap"
            );
            // Updating an existing rule at the cap still succeeds.
            let upd = dispatch_host_call(
                &mut ctx,
                "app.inputRule",
                &json!({ "match": "m0", "replace": "updated" }),
            );
            assert!(matches!(upd, HostOutcome::Ok(_)), "{upd:?}");
        }
        assert_eq!(app.input_rules.len(), MAX_INPUT_RULES);

        // 5th plugin hits global cap (256).
        {
            let mut ctx = DispatchCtx {
                plugin_id: "p_extra",
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &[],
            };
            let over = dispatch_host_call(
                &mut ctx,
                "app.inputRule",
                &json!({ "match": "extra", "replace": "x" }),
            );
            assert!(matches!(over, HostOutcome::Err(_)), "expected global cap");
        }

        // app.remove("inputRule", id) removes a single rule; empty id removes all for that plugin.
        {
            let mut ctx = DispatchCtx {
                plugin_id: "p0",
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &[],
            };
            let r1 = dispatch_host_call(
                &mut ctx,
                "app.remove",
                &json!({ "slot": "inputRule", "id": "m0" }),
            );
            assert!(matches!(r1, HostOutcome::Ok(JsonValue::Bool(true))));
            assert_eq!(ctx.app.input_rules.len(), MAX_INPUT_RULES - 1);

            let r_all = dispatch_host_call(&mut ctx, "app.remove", &json!({ "slot": "inputRule" }));
            assert!(matches!(r_all, HostOutcome::Ok(JsonValue::Bool(true))));
            assert_eq!(
                ctx.app.input_rules.len(),
                MAX_INPUT_RULES - MAX_INPUT_RULES_PER_EXTENSION
            );
        }
    }

    #[test]
    fn tag_styles_enforce_caps_case_folding_and_remove() {
        let (_, host) = make_host(StubHost::default());
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();
        let perms = vec!["app".to_string()];

        for p_idx in 0..4 {
            let pid = format!("p{p_idx}");
            let mut ctx = DispatchCtx {
                plugin_id: &pid,
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &[],
            };
            for i in 0..MAX_TAG_STYLES_PER_EXTENSION {
                let res = dispatch_host_call(
                    &mut ctx,
                    "app.tagStyle",
                    &json!({ "tag": format!("tag{i}"), "tint": "danger" }),
                );
                assert!(matches!(res, HostOutcome::Ok(_)), "{res:?}");
            }
            // Case-insensitive update replaces existing tag instead of hitting cap.
            let upd = dispatch_host_call(
                &mut ctx,
                "app.tagStyle",
                &json!({ "tag": "#TAG0", "tint": "info" }),
            );
            assert!(matches!(upd, HostOutcome::Ok(_)), "{upd:?}");
            let over = dispatch_host_call(
                &mut ctx,
                "app.tagStyle",
                &json!({ "tag": "overflow", "tint": "danger" }),
            );
            assert!(matches!(over, HostOutcome::Err(_)));
        }
        assert_eq!(app.tag_styles.len(), MAX_TAG_STYLES);

        // Global cap blocks a 5th plugin.
        {
            let mut ctx = DispatchCtx {
                plugin_id: "p_extra",
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &[],
            };
            assert!(matches!(
                dispatch_host_call(
                    &mut ctx,
                    "app.tagStyle",
                    &json!({ "tag": "extra", "tint": "info" }),
                ),
                HostOutcome::Err(_)
            ));
        }

        // Remove by case-folded tag name, then remove all for p0.
        {
            let mut ctx = DispatchCtx {
                plugin_id: "p0",
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &[],
            };
            let removed = dispatch_host_call(
                &mut ctx,
                "app.remove",
                &json!({ "slot": "tagStyle", "id": "tag0" }),
            );
            assert!(matches!(removed, HostOutcome::Ok(JsonValue::Bool(true))));
            let removed_all = dispatch_host_call(
                &mut ctx,
                "app.remove",
                &json!({ "slot": "tagStyle", "id": "" }),
            );
            assert!(matches!(
                removed_all,
                HostOutcome::Ok(JsonValue::Bool(true))
            ));
            assert_eq!(
                app.tag_styles.len(),
                MAX_TAG_STYLES - MAX_TAG_STYLES_PER_EXTENSION
            );
        }
    }

    #[test]
    fn replace_view_guards_protected_unknown_views_cap_and_remove() {
        let (_, host) = make_host(StubHost::default());
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();
        let perms = vec!["app".to_string()];
        let views = vec!["board".to_string()];

        {
            let mut ctx = DispatchCtx {
                plugin_id: "kanban",
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &views,
            };

            // Protected views must never be replaced.
            for protected in ["settings", "extensions"] {
                let res = dispatch_host_call(
                    &mut ctx,
                    "app.replaceView",
                    &json!({ "builtin": protected, "view": "board" }),
                );
                match res {
                    HostOutcome::Err(msg) => assert!(msg.contains("protected"), "{msg}"),
                    other => panic!("expected protected view error, got {other:?}"),
                }
            }

            // Unknown guest view rejected when loaded.
            let missing = dispatch_host_call(
                &mut ctx,
                "app.replaceView",
                &json!({ "builtin": "tasks", "view": "nonexistent" }),
            );
            match missing {
                HostOutcome::Err(msg) => assert!(msg.contains("no view"), "{msg}"),
                other => panic!("expected missing view error, got {other:?}"),
            }

            // Valid replacement succeeds and can be removed via app.remove("replaceView", ...).
            let ok = dispatch_host_call(
                &mut ctx,
                "app.replaceView",
                &json!({ "builtin": "tasks", "view": "board" }),
            );
            assert!(matches!(ok, HostOutcome::Ok(_)));
            assert_eq!(ctx.app.view_replacements.len(), 1);

            let rm = dispatch_host_call(
                &mut ctx,
                "app.remove",
                &json!({ "slot": "replaceView", "id": "tasks" }),
            );
            assert!(matches!(rm, HostOutcome::Ok(JsonValue::Bool(true))));
            assert!(ctx.app.view_replacements.is_empty());
        }

        // Enforce global MAX_VIEW_REPLACEMENTS (64) cap across plugins.
        let builtins = [
            "journals", "tasks", "calendar", "habits", "graph", "allPages", "tags", "search",
        ];
        for p_idx in 0..8 {
            let pid = format!("p{p_idx}");
            let mut ctx = DispatchCtx {
                plugin_id: &pid,
                permissions: &perms,
                data: &data,
                data_cache: &mut cache,
                settings_decl: &[],
                host: &host,
                no_writes: false,
                loading: false,
                reads: &mut reads,
                app: &mut app,
                known_views: &views,
            };
            for b in builtins {
                let res = dispatch_host_call(
                    &mut ctx,
                    "app.replaceView",
                    &json!({ "builtin": b, "view": "board" }),
                );
                assert!(matches!(res, HostOutcome::Ok(_)), "{res:?}");
            }
        }
        assert_eq!(app.view_replacements.len(), MAX_VIEW_REPLACEMENTS);

        let mut ctx_over = DispatchCtx {
            plugin_id: "p_over",
            permissions: &perms,
            data: &data,
            data_cache: &mut cache,
            settings_decl: &[],
            host: &host,
            no_writes: false,
            loading: false,
            reads: &mut reads,
            app: &mut app,
            known_views: &views,
        };
        assert!(matches!(
            dispatch_host_call(
                &mut ctx_over,
                "app.replaceView",
                &json!({ "builtin": "tasks", "view": "board" }),
            ),
            HostOutcome::Err(_)
        ));
    }

    #[test]
    fn set_setting_validates_keys_values_and_schema() {
        let (stub, host) = make_host(StubHost::default());
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();
        let decl = vec![
            json_to_variant(&json!({
                "key": "rest",
                "kind": "number",
                "min": 10,
                "max": 600,
                "value": 120
            }))
            .unwrap(),
            json_to_variant(&json!({
                "key": "unit",
                "kind": "choice",
                "options": ["kg", "lb"],
                "value": "kg"
            }))
            .unwrap(),
            json_to_variant(&json!({
                "key": "act",
                "kind": "button",
                "command": "go"
            }))
            .unwrap(),
        ];

        let mut ctx = DispatchCtx {
            plugin_id: "p",
            permissions: &[],
            data: &data,
            data_cache: &mut cache,
            settings_decl: &decl,
            host: &host,
            no_writes: false,
            loading: false,
            reads: &mut reads,
            app: &mut app,
            known_views: &[],
        };

        // Invalid keys rejected.
        for bad_key in ["", "bad key", "a/b", &"x".repeat(65)] {
            assert!(matches!(
                dispatch_host_call(
                    &mut ctx,
                    "setSetting",
                    &json!({ "key": bad_key, "value": 1 })
                ),
                HostOutcome::Err(_)
            ));
        }
        // Non-scalar values rejected.
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "k", "value": [1, 2] })
            ),
            HostOutcome::Err(_)
        ));
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "k", "value": { "a": 1 } })
            ),
            HostOutcome::Err(_)
        ));
        // Overlong string rejected.
        let huge = "a".repeat(QuestionLimits::SETTING_TEXT + 1);
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "k", "value": huge })
            ),
            HostOutcome::Err(_)
        ));
        // Declared constraints enforced.
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "rest", "value": 5 })
            ),
            HostOutcome::Err(_)
        ));
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "unit", "value": "stone" })
            ),
            HostOutcome::Err(_)
        ));
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "act", "value": "x" })
            ),
            HostOutcome::Err(_)
        ));
        // Non-finite numbers rejected at validator level.
        assert!(validate_declared_setting(&decl, "rest", &Variant::Double(f64::NAN)).is_err());
        assert!(validate_declared_setting(&decl, "rest", &Variant::Double(f64::INFINITY)).is_err());

        // Valid updates and null reset succeed.
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "rest", "value": 90 })
            ),
            HostOutcome::Ok(_)
        ));
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "unit", "value": "lb" })
            ),
            HostOutcome::Ok(_)
        ));
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "setSetting",
                &json!({ "key": "rest", "value": null })
            ),
            HostOutcome::Ok(_)
        ));
        assert_eq!(stub.borrow().saved_settings.len(), 3);
    }

    #[test]
    fn app_operations_enforce_matching_abi_fields() {
        let (stub, host) = make_host(StubHost::default());
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = None;
        let mut app = AppState::default();
        let perms = vec!["app".to_string()];
        let mut ctx = DispatchCtx {
            plugin_id: "p",
            permissions: &perms,
            data: &data,
            data_cache: &mut cache,
            settings_decl: &[],
            host: &host,
            no_writes: false,
            loading: false,
            reads: &mut reads,
            app: &mut app,
            known_views: &[],
        };

        // Old mismatched payloads are rejected cleanly.
        assert!(matches!(
            dispatch_host_call(&mut ctx, "app.run", &json!({ "command": "go.calendar" })),
            HostOutcome::Err(_)
        ));
        assert!(matches!(
            dispatch_host_call(&mut ctx, "app.toast", &json!({ "message": "Hi" })),
            HostOutcome::Err(_)
        ));
        assert!(matches!(
            dispatch_host_call(&mut ctx, "app.navigate", &json!({ "view": "calendar" })),
            HostOutcome::Err(_)
        ));

        // Canonical payloads succeed and forward exact keys.
        assert!(matches!(
            dispatch_host_call(&mut ctx, "app.navigate", &json!({ "route": "calendar" })),
            HostOutcome::Ok(_)
        ));
        assert!(matches!(
            dispatch_host_call(&mut ctx, "app.run", &json!({ "id": "go.calendar" })),
            HostOutcome::Ok(_)
        ));
        assert!(matches!(
            dispatch_host_call(
                &mut ctx,
                "app.toast",
                &json!({ "text": "Saved", "tone": "success" }),
            ),
            HostOutcome::Ok(_)
        ));

        let calls = &stub.borrow().app_calls;
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[0].0, "navigate");
        assert_eq!(calls[0].1.get("route"), Some(&vtext("calendar")));
        assert_eq!(calls[1].0, "run");
        assert_eq!(calls[1].1.get("id"), Some(&vtext("go.calendar")));
        assert_eq!(calls[2].0, "toast");
        assert_eq!(calls[2].1.get("text"), Some(&vtext("Saved")));
        assert_eq!(calls[2].1.get("tone"), Some(&vtext("success")));
    }

    #[test]
    fn links_returns_resolved_polish_paths_dedup_order_and_empty_vault() {
        use std::sync::Arc;

        use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
        use brulion_index::VaultIndex;
        use brulion_notebook::dialect_config;
        use brulion_vault::{MemFs, Vault, VaultClock};
        use jiff::tz::TimeZone;

        #[derive(Debug)]
        struct TestClock;
        impl VaultClock for TestClock {
            fn now_ms(&self) -> i64 {
                1_794_600_000_000
            }
            fn time_zone(&self) -> TimeZone {
                TimeZone::UTC
            }
        }

        let make_nb_host = |files: &[(&str, &str)]| -> Rc<RefCell<dyn Host>> {
            let fs = MemFs::new();
            assert!(fs.mkdir_p("/vault"));
            for &(path, content) in files {
                assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
            }
            let mut vault = Vault::new("/vault", "/state", Arc::new(fs), Arc::new(TestClock));
            vault.open().expect("open mem vault");
            let cfg = dialect_config(vault.config());
            let mut index = VaultIndex::new(cfg);
            for &(path, content) in files {
                index.update(path, content);
            }
            Rc::new(RefCell::new(NotebookHost::new(
                Rc::new(RefCell::new(vault)),
                Rc::new(RefCell::new(index)),
                HostOptions::default(),
            )))
        };

        // Empty vault returns `[]` and marks `reads.everything = true`.
        let empty_host = make_nb_host(&[]);
        let data = BTreeMap::new();
        let mut cache = HashMap::new();
        let mut reads = Some(Reads::default());
        let mut app = AppState::default();
        let mut ctx = DispatchCtx {
            plugin_id: "fiszki",
            permissions: &[],
            data: &data,
            data_cache: &mut cache,
            settings_decl: &[],
            host: &empty_host,
            no_writes: false,
            loading: false,
            reads: &mut reads,
            app: &mut app,
            known_views: &[],
        };
        match dispatch_host_call(&mut ctx, "links", &json!({})) {
            HostOutcome::Ok(val) => assert_eq!(val, json!([])),
            other => panic!("expected empty links array, got {other:?}"),
        }
        assert!(reads.as_ref().is_some_and(|r| r.everything));

        // Vault with Polish paths, duplicates, embeds, Markdown links, attachments, and missing links.
        let nb_host = make_nb_host(&[
            (
                "Żółć/Śniadanie.md",
                "[[Kuchnia/Kawa]], [[Kawa|mała]], ![[Kawa#Parzenie]] i [tu](../Kuchnia/Kawa.md)\n\
                 ![[zdjęcie.png]] [[Nieistniejąca]] [[#Sekcja]] `[[Kawa]]`\n",
            ),
            ("Kuchnia/Kawa.md", "Do [[Żółć/Śniadanie]]\n"),
            ("Ala.md", "[[Żółć/Śniadanie]] i [[Kawa]]\n"),
            ("assets/zdjęcie.png", "png"),
        ]);
        let mut reads2 = Some(Reads::default());
        let mut ctx2 = DispatchCtx {
            plugin_id: "fiszki",
            permissions: &[],
            data: &data,
            data_cache: &mut cache,
            settings_decl: &[],
            host: &nb_host,
            no_writes: false,
            loading: false,
            reads: &mut reads2,
            app: &mut app,
            known_views: &[],
        };
        match dispatch_host_call(&mut ctx2, "links", &json!({})) {
            HostOutcome::Ok(val) => assert_eq!(
                val,
                json!([
                    { "source": "Ala.md", "target": "Kuchnia/Kawa.md", "count": 1 },
                    { "source": "Ala.md", "target": "Żółć/Śniadanie.md", "count": 1 },
                    { "source": "Kuchnia/Kawa.md", "target": "Żółć/Śniadanie.md", "count": 1 },
                    { "source": "Żółć/Śniadanie.md", "target": "Kuchnia/Kawa.md", "count": 4 }
                ])
            ),
            other => panic!("expected resolved links array, got {other:?}"),
        }
        assert!(reads2.as_ref().is_some_and(|r| r.everything));
    }
}
