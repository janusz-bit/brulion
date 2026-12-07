//! `WorkspaceAppExtensions` (`src/app/shell/workspaceapp.cpp`): the `brulion.app` UI slots,
//! view replacements, route hooks, live code loading/unloading, and live console evaluation.

use std::collections::HashMap;
use std::sync::OnceLock;

use brulion_extensions::appapi::{
    InputRule, TagStyle, ViewReplacement, contribution_table, input_rule_table, replaceable_views,
    replaced_route, tag_style_table, theme_layer_table, variant_to_json, view_replacement_table,
};
use brulion_extensions::pageextension::{error_line, permissions_from};
use brulion_extensions::{CallResult, Engine, Status, ThemeInfo, Variant, VariantMap, vmap, vtext};
use brulion_qtjson::{JsonFormat, Value as JsonValue, to_json};
use brulion_tr::tr;
use regex::Regex;

/// Console environment id (`kConsoleId`).
pub const CONSOLE_ID: &str = "*console*";
/// Debounce delay for `"route"` hooks (`150ms`).
pub const ROUTE_HOOK_DELAY_MS: u64 = 150;

/// Metadata for a live extension loaded by an external client (e.g. AI agent over remote control).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveEntry {
    pub source: String,
    pub permissions: Vec<String>,
    pub title: String,
    pub who: String,
    pub error: String,
    pub error_line: Option<usize>,
}

/// Events emitted by [`WorkspaceAppExtensions`].
#[derive(Debug, Clone, PartialEq)]
pub enum AppExtensionsEvent {
    ScheduleAppChanged,
    AppRevisionChanged,
    ViewReplacementsChanged,
    StartRouteTimer(u64),
    RunRouteHooks(VariantMap),
    LiveChanged,
    CommandsChanged,
    Changed,
    BumpRevision,
    ConsoleAppend {
        kind: String,
        text: String,
        source: String,
    },
}

fn live_id_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9_-]{0,63}$").expect("valid live id regex"))
}

fn who_short(who: &str) -> &str {
    // Matches C++ `who.mid(5)` (dropping e.g. "live:" prefix; safe on UTF-8 boundaries).
    let mut chars = who.chars();
    for _ in 0..5 {
        if chars.next().is_none() {
            return "";
        }
    }
    chars.as_str()
}

/// Pure UI-free controller for `WorkspaceExtensions`'s `brulion.app` surface (`workspaceapp.cpp`).
#[derive(Debug, Default)]
pub struct WorkspaceAppExtensions {
    app_change_pending: bool,
    app_revision: i64,
    shown_replacements: Vec<VariantMap>,
    last_route: VariantMap,
    route_event: VariantMap,
    live: HashMap<String, LiveEntry>,
    events: Vec<AppExtensionsEvent>,
}

impl WorkspaceAppExtensions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn app_revision(&self) -> i64 {
        self.app_revision
    }

    pub fn shown_replacements(&self) -> &[VariantMap] {
        &self.shown_replacements
    }

    pub fn live_entries(&self) -> &HashMap<String, LiveEntry> {
        &self.live
    }

    pub fn live_entries_mut(&mut self) -> &mut HashMap<String, LiveEntry> {
        &mut self.live
    }

    pub fn take_events(&mut self) -> Vec<AppExtensionsEvent> {
        std::mem::take(&mut self.events)
    }

    /// Coalesce app changes to the next event-loop turn (`scheduleAppChanged`).
    pub fn schedule_app_changed(&mut self) {
        if self.app_change_pending {
            return;
        }
        self.app_change_pending = true;
        self.events.push(AppExtensionsEvent::ScheduleAppChanged);
    }

    /// Fire the deferred `schedule_app_changed` callback.
    pub fn fire_app_changed(&mut self, engine: Option<&Engine>) {
        self.app_change_pending = false;
        self.app_revision += 1;
        self.events.push(AppExtensionsEvent::AppRevisionChanged);
        self.follow_view_replacements(engine);
    }

    /// Recompute active built-in view replacements and notify if they changed.
    pub fn follow_view_replacements(&mut self, engine: Option<&Engine>) {
        let mut shown = Vec::new();
        if let Some(engine) = engine {
            for builtin in replaceable_views() {
                if let Some(r) = engine.view_replacement(builtin) {
                    shown.push(view_replacement_table(&r));
                }
            }
        }
        if shown == self.shown_replacements {
            return;
        }
        self.shown_replacements = shown;
        self.events
            .push(AppExtensionsEvent::ViewReplacementsChanged);
    }

    /// Apply any active view replacement to `route`.
    pub fn shown_route(&self, engine: Option<&Engine>, route: &VariantMap) -> VariantMap {
        let view = route
            .get("view")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let replacement: Option<ViewReplacement> = engine.and_then(|e| e.view_replacement(&view));
        match replacement {
            Some(r) => replaced_route(route, &r),
            None => route.clone(),
        }
    }

    /// Contributions for `slot`, enriched with every QML/frontend key (`title`, `key`, `live`,
    /// `tooltip` fallback, and empty defaults for optional fields).
    pub fn contributions(
        &self,
        engine: Option<&Engine>,
        slot: &str,
        title_of: &dyn Fn(&str) -> String,
    ) -> Vec<VariantMap> {
        let Some(engine) = engine else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for c in engine.contributions(slot) {
            let mut row = contribution_table(&c);
            for key in [
                "icon", "tooltip", "tone", "command", "view", "page", "run", "insert",
            ] {
                row.entry(key.to_owned())
                    .or_insert_with(|| Variant::String(String::new()));
            }
            row.entry("params".to_owned())
                .or_insert_with(|| Variant::Map(VariantMap::new()));
            row.insert("title".to_owned(), vtext(title_of(&c.extension)));
            row.insert("key".to_owned(), vtext(format!("{}/{}", c.extension, c.id)));
            row.insert(
                "live".to_owned(),
                Variant::Bool(self.live.contains_key(&c.extension)),
            );
            let empty_tooltip = row
                .get("tooltip")
                .map(Variant::to_qstring)
                .unwrap_or_default()
                .is_empty();
            if empty_tooltip {
                row.insert("tooltip".to_owned(), vtext(&c.label));
            }
            out.push(row);
        }
        out
    }

    /// One contribution matching `slot`, `extension`, and `id`.
    pub fn contribution(
        &self,
        engine: Option<&Engine>,
        slot: &str,
        extension: &str,
        id: &str,
        title_of: &dyn Fn(&str) -> String,
    ) -> VariantMap {
        for row in self.contributions(engine, slot, title_of) {
            if row.get("extension").map(Variant::to_qstring).as_deref() == Some(extension)
                && row.get("id").map(Variant::to_qstring).as_deref() == Some(id)
            {
                return row;
            }
        }
        VariantMap::new()
    }

    /// Stable compact JSON key representing `contributions(slot)`.
    pub fn contributions_key(
        &self,
        engine: Option<&Engine>,
        slot: &str,
        title_of: &dyn Fn(&str) -> String,
    ) -> String {
        let rows: Vec<JsonValue> = self
            .contributions(engine, slot, title_of)
            .into_iter()
            .map(|row| variant_to_json(&Variant::Map(row)))
            .collect();
        to_json(&JsonValue::Array(rows), JsonFormat::Compact)
    }

    pub fn themes(&self, engine: Option<&Engine>) -> Vec<ThemeInfo> {
        engine.map(Engine::themes).unwrap_or_default()
    }

    pub fn input_rules(&self, engine: Option<&Engine>) -> Vec<InputRule> {
        engine.map(Engine::input_rules).unwrap_or_default()
    }

    pub fn tag_styles(&self, engine: Option<&Engine>) -> Vec<TagStyle> {
        engine.map(Engine::tag_styles).unwrap_or_default()
    }

    /// Record a route transition and start/restart the 150 ms `"route"` hook debounce.
    pub fn route_changed(&mut self, route: &VariantMap, note_page_of: &dyn Fn(&str) -> Variant) {
        let view = route
            .get("view")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if view.is_empty() {
            return;
        }
        let mut event = VariantMap::new();
        event.insert("view".to_owned(), vtext(&view));
        event.insert(
            "previous".to_owned(),
            vtext(
                self.last_route
                    .get("view")
                    .map(Variant::to_qstring)
                    .unwrap_or_default(),
            ),
        );
        let path = route
            .get("path")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if !path.is_empty() {
            event.insert("path".to_owned(), vtext(&path));
            event.insert("page".to_owned(), note_page_of(&path));
        }
        let date = route
            .get("date")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if !date.is_empty() {
            event.insert("date".to_owned(), vtext(date));
        }
        if view == "extension" {
            event.insert(
                "extension".to_owned(),
                vtext(
                    route
                        .get("extension")
                        .map(Variant::to_qstring)
                        .unwrap_or_default(),
                ),
            );
            event.insert(
                "name".to_owned(),
                vtext(
                    route
                        .get("name")
                        .map(Variant::to_qstring)
                        .unwrap_or_default(),
                ),
            );
        }
        self.last_route = route.clone();
        self.route_event = event;
        self.events
            .push(AppExtensionsEvent::StartRouteTimer(ROUTE_HOOK_DELAY_MS));
    }

    /// Fire the debounced route hook timer, emitting `RunRouteHooks` if any `"route"` hooks exist.
    pub fn fire_route_timer(&mut self, engine: Option<&Engine>) -> Option<VariantMap> {
        let engine = engine?;
        if engine.hooks("route").is_empty() || self.route_event.is_empty() {
            return None;
        }
        let event = std::mem::take(&mut self.route_event);
        self.events
            .push(AppExtensionsEvent::RunRouteHooks(event.clone()));
        Some(event)
    }

    /// Load or replace a live extension (`loadLive`). `reconcile` reloads the engine from
    /// `self.live` and writes any load error back onto the live entry.
    #[allow(clippy::too_many_arguments)]
    pub fn load_live(
        &mut self,
        id: &str,
        source: &str,
        permissions: &[String],
        title: &str,
        who: &str,
        has_open_notebook: bool,
        mut reconcile: impl FnMut(&mut HashMap<String, LiveEntry>, &str),
        engine_snapshot: impl FnOnce() -> Option<EngineSnapshot>,
    ) -> VariantMap {
        if !live_id_regex().is_match(id) {
            return map_of([
                ("ok", Variant::Bool(false)),
                (
                    "error",
                    vtext(
                        "an id is lower-case letters, digits, - and _ (at most 64), as a page's id",
                    ),
                ),
            ]);
        }
        if !has_open_notebook {
            return map_of([
                ("ok", Variant::Bool(false)),
                ("error", vtext("no notebook is open")),
            ]);
        }
        let mut unknown = Vec::new();
        let canonical = permissions_from(permissions, Some(&mut unknown));
        if !unknown.is_empty() {
            return map_of([
                ("ok", Variant::Bool(false)),
                (
                    "error",
                    vtext(format!("unknown permission: {}", unknown.join(", "))),
                ),
            ]);
        }
        let previous = self.live.get(id).cloned();
        let replaced = previous.is_some();
        self.live.insert(
            id.to_owned(),
            LiveEntry {
                source: source.to_owned(),
                permissions: canonical.clone(),
                title: title.trim().to_owned(),
                who: who.to_owned(),
                error: String::new(),
                error_line: None,
            },
        );
        reconcile(&mut self.live, id);
        let entry = self.live.get(id).cloned().unwrap_or_default();
        let name = if entry.title.is_empty() {
            id.to_owned()
        } else {
            entry.title.clone()
        };
        let mut out = VariantMap::new();
        out.insert("ok".to_owned(), Variant::Bool(entry.error.is_empty()));
        out.insert("id".to_owned(), vtext(id));
        out.insert("replaced".to_owned(), Variant::Bool(replaced));
        if !entry.error.is_empty() {
            out.insert("error".to_owned(), vtext(&entry.error));
            if let Some(line) = entry.error_line {
                out.insert("line".to_owned(), Variant::Int((line + 1) as i64));
            }
            if let Some(prev) = previous {
                self.live.insert(id.to_owned(), prev);
            } else {
                self.live.remove(id);
            }
            reconcile(&mut self.live, id);
            self.events.push(AppExtensionsEvent::ConsoleAppend {
                kind: "error".to_owned(),
                text: tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "%1 sent live code that failed: %2",
                    who_short(who),
                    &entry.error
                ),
                source: name,
            });
            self.events.push(AppExtensionsEvent::LiveChanged);
            return out;
        }
        let mut commands = Vec::new();
        let mut views = Vec::new();
        let mut hooks = Vec::new();
        let mut contributions = Vec::new();
        if let Some(snap) = engine_snapshot() {
            for c in snap.commands {
                if c.extension == id {
                    commands.push(vmap([("name", vtext(c.name)), ("label", vtext(c.label))]));
                }
            }
            for v in snap.views {
                if v.extension == id {
                    views.push(vmap([
                        ("name", vtext(v.name)),
                        ("label", vtext(v.label)),
                        ("panel", vtext(v.panel)),
                    ]));
                }
            }
            for h in snap.hooks {
                if h.extension == id {
                    hooks.push(h.event);
                }
            }
            for c in snap.contributions {
                if c.extension == id {
                    contributions.push(Variant::Map(contribution_table(&c)));
                }
            }
            for t in snap.themes {
                if t.extension == id {
                    out.insert(
                        "theme".to_owned(),
                        Variant::Map(theme_layer_table(&t.layer)),
                    );
                }
            }
            let rules: Vec<Variant> = snap
                .input_rules
                .iter()
                .filter(|r| r.extension == id)
                .map(|r| Variant::Map(input_rule_table(r)))
                .collect();
            let styles: Vec<Variant> = snap
                .tag_styles
                .iter()
                .filter(|s| s.extension == id)
                .map(|s| Variant::Map(tag_style_table(s)))
                .collect();
            if !rules.is_empty() {
                out.insert("inputRules".to_owned(), Variant::List(rules));
            }
            if !styles.is_empty() {
                out.insert("tagStyles".to_owned(), Variant::List(styles));
            }
            let replacements: Vec<Variant> = snap
                .view_replacements
                .iter()
                .filter(|r| r.extension == id)
                .map(|r| Variant::Map(view_replacement_table(r)))
                .collect();
            if !replacements.is_empty() {
                out.insert("replacedViews".to_owned(), Variant::List(replacements));
            }
        }
        out.insert("commands".to_owned(), Variant::List(commands));
        out.insert("views".to_owned(), Variant::List(views));
        out.insert("hooks".to_owned(), Variant::StringList(hooks));
        out.insert("contributions".to_owned(), Variant::List(contributions));
        out.insert("permissions".to_owned(), Variant::StringList(canonical));
        let msg = if replaced {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 loaded new live code.",
                who_short(who)
            )
        } else {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 loaded live code.",
                who_short(who)
            )
        };
        self.events.push(AppExtensionsEvent::ConsoleAppend {
            kind: "info".to_owned(),
            text: msg,
            source: name,
        });
        log::info!(target: "brulion.app", "extensions: live code {id} from {who}");
        self.events.push(AppExtensionsEvent::LiveChanged);
        out
    }

    /// Unload a live extension (`unloadLive`).
    pub fn unload_live(
        &mut self,
        id: &str,
        mut reconcile: impl FnMut(&mut HashMap<String, LiveEntry>),
    ) -> bool {
        let Some(entry) = self.live.remove(id) else {
            return false;
        };
        let name = if entry.title.is_empty() {
            id.to_owned()
        } else {
            entry.title
        };
        reconcile(&mut self.live);
        self.events.push(AppExtensionsEvent::ConsoleAppend {
            kind: "info".to_owned(),
            text: tr!(
                "brulion::shell::WorkspaceExtensions",
                "Live code taken out."
            ),
            source: name,
        });
        self.events.push(AppExtensionsEvent::LiveChanged);
        true
    }

    /// Sorted list of loaded live extensions (`liveExtensions`).
    pub fn live_extensions(&self) -> Vec<VariantMap> {
        let mut ids: Vec<&String> = self.live.keys().collect();
        ids.sort();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            let l = &self.live[id];
            let mut row = VariantMap::new();
            row.insert("id".to_owned(), vtext(id));
            row.insert(
                "title".to_owned(),
                vtext(if l.title.is_empty() { id } else { &l.title }),
            );
            row.insert("who".to_owned(), vtext(&l.who));
            row.insert(
                "permissions".to_owned(),
                Variant::StringList(l.permissions.clone()),
            );
            row.insert(
                "state".to_owned(),
                vtext(if l.error.is_empty() {
                    "running"
                } else {
                    "error"
                }),
            );
            if !l.error.is_empty() {
                row.insert("error".to_owned(), vtext(&l.error));
                if let Some(line) = l.error_line {
                    row.insert("line".to_owned(), Variant::Int((line + 1) as i64));
                }
            }
            out.push(row);
        }
        out
    }

    pub fn live_owner(&self, extension: &str) -> String {
        self.live
            .get(extension)
            .map(|e| e.who.clone())
            .unwrap_or_default()
    }

    /// Evaluate Luau `code` in `extension` (or the console environment when empty), returning
    /// `{ok, printed, value?, error?, traceback?, line?}` (`evaluateFor`).
    pub fn evaluate_for(
        &mut self,
        engine: Option<&Engine>,
        code: &str,
        extension: &str,
        title_of: &dyn Fn(&str) -> String,
        mut run_eval: impl FnMut(&Engine, &str, &str) -> (CallResult, Vec<String>),
    ) -> VariantMap {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return map_of([("ok", Variant::Bool(false)), ("error", vtext("no code"))]);
        }
        let Some(engine) = engine else {
            return map_of([
                ("ok", Variant::Bool(false)),
                ("error", vtext("no notebook is open")),
            ]);
        };
        let env = if extension.is_empty() {
            CONSOLE_ID
        } else {
            extension
        };
        if !engine.is_loaded(env) {
            return map_of([
                ("ok", Variant::Bool(false)),
                ("error", vtext(format!("no extension “{extension}” runs"))),
            ]);
        }
        if engine.is_running() {
            return map_of([
                ("ok", Variant::Bool(false)),
                ("error", vtext("an extension's call runs: try again")),
            ]);
        }
        let source = if extension.is_empty() {
            tr!("brulion::shell::WorkspaceExtensions", "live")
        } else {
            title_of(extension)
        };
        self.events.push(AppExtensionsEvent::ConsoleAppend {
            kind: "input".to_owned(),
            text: trimmed.to_owned(),
            source,
        });
        let (mut r, printed) = run_eval(engine, env, code);
        if r.status == Status::Suspended {
            engine.cancel_call(r.call);
            r = CallResult {
                status: Status::Error,
                value: Variant::Null,
                error: "live:1: the code waits for a question or a model; a live evaluation cannot (run a command that does instead)".to_owned(),
                call: 0,
            };
        }
        let mut out = VariantMap::new();
        out.insert("ok".to_owned(), Variant::Bool(r.ok()));
        out.insert("printed".to_owned(), Variant::StringList(printed));
        if r.ok() {
            if !r.value.is_null() {
                out.insert("value".to_owned(), r.value.clone());
            }
            self.events.push(AppExtensionsEvent::ConsoleAppend {
                kind: "result".to_owned(),
                text: if r.value.is_null() {
                    String::new()
                } else {
                    r.value.to_qstring()
                },
                source: String::new(),
            });
        } else {
            let message = if r.error.is_empty() {
                if r.status == Status::Timeout {
                    "the code took too long".to_owned()
                } else {
                    "the code failed".to_owned()
                }
            } else {
                r.error.clone()
            };
            let first_line = message.split('\n').next().unwrap_or("").to_owned();
            out.insert("error".to_owned(), vtext(&first_line));
            if message.contains('\n') {
                out.insert("traceback".to_owned(), vtext(&message));
            }
            if let Some(line) = error_line("live", &message) {
                out.insert("line".to_owned(), Variant::Int((line + 1) as i64));
            }
            self.events.push(AppExtensionsEvent::ConsoleAppend {
                kind: "error".to_owned(),
                text: first_line,
                source: String::new(),
            });
        }
        self.events.push(AppExtensionsEvent::CommandsChanged);
        self.events.push(AppExtensionsEvent::Changed);
        self.events.push(AppExtensionsEvent::BumpRevision);
        out
    }
}

/// Snapshot of registered items from an [`Engine`] for reporting what a live extension added.
#[derive(Debug, Default)]
pub struct EngineSnapshot {
    pub commands: Vec<brulion_extensions::CommandInfo>,
    pub views: Vec<brulion_extensions::ViewInfo>,
    pub hooks: Vec<brulion_extensions::HookInfo>,
    pub contributions: Vec<brulion_extensions::appapi::Contribution>,
    pub themes: Vec<ThemeInfo>,
    pub input_rules: Vec<InputRule>,
    pub tag_styles: Vec<TagStyle>,
    pub view_replacements: Vec<ViewReplacement>,
}

impl EngineSnapshot {
    pub fn from_engine(engine: &Engine) -> Self {
        Self {
            commands: engine.commands(),
            views: engine.views(),
            hooks: engine.hooks(""),
            contributions: engine.contributions(""),
            themes: engine.themes(),
            input_rules: engine.input_rules(),
            tag_styles: engine.tag_styles(),
            view_replacements: engine.view_replacements(),
        }
    }
}

fn map_of<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}
