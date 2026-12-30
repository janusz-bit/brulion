//! Brulion built-in Gym Log plugin (`silownia`) compiled to WebAssembly.
//!
//! Faithfully ports `rust/crates/brulion-extensions/builtin/silownia.luau`: workouts written in
//! daily notes as plain Markdown, plans as pages with auto-progression, exercise catalog, weekly
//! muscle volume, PR / 1RM progress charts, body weight log with Hacker's Diet trend, rest timer,
//! inline macros, and template variables.

#![deny(unsafe_code)]

mod catalog;
mod commands;
mod edit;
mod i18n;
mod media;
mod parser;
mod rpc;
mod util;
mod views;
mod weight;
mod workout;

use brulion_plugin_sdk::prelude::*;

use crate::catalog::Catalog;
use crate::i18n::{Interface, Written, interface, written};
use crate::util::decimal_comma;
use crate::weight::WeightCache;
use crate::workout::SessionsCache;

pub struct Env {
    pub lang: String,
    pub ui_lang: String,
    pub w: &'static Written,
    pub t: &'static Interface,
    pub unit: String,
    pub comma: bool,
}

impl Env {
    fn load() -> Result<Self, String> {
        let lang = brulion::lang()?;
        let ui_lang = brulion::ui_lang()?;
        let unit = if brulion::setting("unit")?.as_str() == Some("lb") {
            "lb".to_string()
        } else {
            "kg".to_string()
        };
        let comma = decimal_comma(&lang);
        let w = written(&lang);
        let t = interface(&ui_lang);
        Ok(Self {
            lang,
            ui_lang,
            w,
            t,
            unit,
            comma,
        })
    }
}

pub struct CatalogState {
    pub query: String,
    pub muscle: String,
    pub equipment: String,
    pub category: String,
    pub limit: usize,
}

impl Default for CatalogState {
    fn default() -> Self {
        Self {
            query: String::new(),
            muscle: String::new(),
            equipment: String::new(),
            category: String::new(),
            limit: 30,
        }
    }
}

pub struct SilowniaPlugin {
    pub catalog: Option<Catalog>,
    pub sessions: SessionsCache,
    pub weights: WeightCache,
    pub volume_weeks: usize,
    pub weight_range: String,
    pub catalog_state: CatalogState,
    pub month_cache_lang: String,
    pub month_cache: [Option<String>; 12],
}

impl Default for SilowniaPlugin {
    fn default() -> Self {
        Self {
            catalog: None,
            sessions: SessionsCache::default(),
            weights: WeightCache::default(),
            volume_weeks: 12,
            weight_range: "90".to_string(),
            catalog_state: CatalogState::default(),
            month_cache_lang: String::new(),
            month_cache: Default::default(),
        }
    }
}

pub fn loaded_catalog(slot: &mut Option<Catalog>) -> Result<&Catalog, String> {
    match slot {
        Some(cat) => Ok(cat),
        None => {
            let loaded = Catalog::load()?;
            Ok(slot.insert(loaded))
        }
    }
}

impl SilowniaPlugin {
    pub fn catalog(&mut self) -> Result<&Catalog, String> {
        loaded_catalog(&mut self.catalog)
    }
}

impl Plugin for SilowniaPlugin {
    fn manifest(&mut self) -> Value {
        let ui_lang = brulion::ui_lang().unwrap_or_else(|_| "en".into());
        let t = interface(&ui_lang);
        let catalog_actions = json!([
            "search",
            "filter",
            "clear",
            "more",
            "addToToday",
            "createPage"
        ]);
        json!({
            "id": "silownia",
            "name": t.page_title,
            "description": t.page_summary,
            "permissions": ["write"],
            "settings": [
                {
                    "key": "rest",
                    "kind": "number",
                    "label": t.rest_setting,
                    "description": t.rest_setting_note,
                    "value": 120,
                    "step": 15,
                    "unit": "s",
                },
                {
                    "key": "unit",
                    "kind": "choice",
                    "label": t.unit_setting,
                    "description": t.unit_setting_note,
                    "options": ["kg", "lb"],
                    "value": "kg",
                }
            ],
            "commands": [
                { "name": "start", "label": t.start },
                { "name": "tidy", "label": t.tidy, "block": true },
                { "name": "add-set", "label": t.add_set, "block": true },
                { "name": "from-catalog", "label": t.new_exercise },
                { "name": "weight", "label": t.log_weight },
                { "name": "catalog-search", "palette": false },
                { "name": "volume-report", "palette": false },
                { "name": "weights", "palette": false },
                { "name": "summary", "palette": false },
                { "name": "log-set", "palette": false },
                { "name": "start-plan", "palette": false },
                { "name": "toggle-exercise", "palette": false },
                { "name": "exercises", "palette": false },
            ],
            "macros": [
                {
                    "name": "rekord",
                    "description": t.macro_record,
                    "args": [t.macro_exercise],
                    "example": t.macro_example,
                },
                {
                    "name": "sesje",
                    "description": t.macro_sessions,
                    "args": [t.macro_exercise, t.macro_days],
                    "example": format!("{}, 30", t.macro_example),
                },
                {
                    "name": "waga",
                    "description": t.macro_weight,
                    "args": [],
                    "example": "",
                }
            ],
            "variables": [
                {
                    "name": "plan",
                    "description": t.variable_plan,
                    "args": [t.variable_plan_arg],
                }
            ],
            "views": [
                {
                    "name": "progress",
                    "actions": [],
                },
                {
                    "name": "today",
                    "actions": ["toggle", "weight", "reps", "addSet", "removeSet"],
                },
                {
                    "name": "volume",
                    "label": t.volume_view,
                    "icon": "chart-column",
                    "actions": ["weeks"],
                },
                {
                    "name": "weight",
                    "label": t.weight_view,
                    "icon": "weight",
                    "actions": ["add", "remove", "range"],
                },
                {
                    "name": "catalog",
                    "label": t.catalog_view,
                    "icon": "search",
                    "actions": catalog_actions,
                },
                {
                    "name": "exercise",
                    "actions": catalog_actions,
                }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        let env = Env::load()?;
        match req.kind.as_str() {
            "command" => commands::handle_command(self, &env, &req.name, &req.params),
            "view" => views::handle_view(self, &env, &req.name, &req.params),
            "action" => views::handle_action(self, &env, &req.name, &req.action, &req.params),
            "macro" => commands::handle_macro(self, &env, &req.name, &req.params),
            "variable" => commands::handle_variable(self, &env, &req.name, &req.params),
            _ => Err(format!(
                "unknown call: {}/{}/{}",
                req.kind, req.name, req.action
            )),
        }
    }
}

brulion_plugin_sdk::export_plugin!(SilowniaPlugin);
