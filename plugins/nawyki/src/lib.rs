//! Brulion built-in Habits plugin (`nawyki`), ported from `nawyki.luau` to Rust WebAssembly.

#![deny(unsafe_code)]

mod commands;
mod dates;
mod i18n;
mod model;
mod notebook;
mod schedule;
mod views;

use brulion_plugin_sdk::brulion::ApiResult;
use brulion_plugin_sdk::prelude::*;

use crate::i18n::ui as ui_strings;
use crate::notebook::{LowerCache, NotebookCache, scan_notebook};

#[derive(Default)]
struct NawykiPlugin {
    cache: Option<NotebookCache>,
    lower: LowerCache,
}

impl NawykiPlugin {
    fn ensure_cache(&mut self) -> ApiResult<()> {
        let rev = brulion::revision()?;
        let fresh = self.cache.as_ref().is_some_and(|c| c.revision == rev);
        if !fresh {
            self.cache = Some(scan_notebook(&mut self.lower, rev)?);
        }
        Ok(())
    }

    fn notebook(&mut self) -> ApiResult<&NotebookCache> {
        self.ensure_cache()?;
        Ok(self.cache.as_ref().expect("cache populated"))
    }
}

impl Plugin for NawykiPlugin {
    fn manifest(&mut self) -> Value {
        let t = ui_strings();
        json!({
            "id": "nawyki",
            "name": t.title,
            "description": t.page_summary,
            "permissions": ["write"],
            "commands": [
                { "name": "list", "palette": false },
                { "name": "set", "palette": false },
                { "name": "schedule", "palette": false },
                { "name": "tick", "label": t.tick_label },
                { "name": "add", "label": t.add_label }
            ],
            "views": [
                {
                    "name": "month",
                    "icon": "flame",
                    "actions": ["set"]
                },
                {
                    "name": "dzien",
                    "label": t.panel_today,
                    "icon": "flame",
                    "panel": "journal",
                    "actions": ["set"]
                }
            ],
            "macros": [
                {
                    "name": "seria",
                    "description": t.macro_streak,
                    "args": [t.macro_habit],
                    "example": t.macro_example
                }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
            ("view", "month", _) => {
                let nb = self.notebook()?;
                views::month_view(nb, &req.params)
            }
            ("view", "dzien", _) => {
                let nb = self.notebook()?;
                views::day_panel(nb, &req.params)
            }
            ("action", "month" | "dzien", "set") => views::action_set(&mut self.lower, &req.params),
            ("macro", "seria", _) => {
                self.ensure_cache()?;
                let nb = self.cache.as_ref().expect("cache populated");
                views::macro_seria(&mut self.lower, nb, &req.params)
            }
            ("command", "list", _) => {
                let nb = self.notebook()?;
                commands::cmd_list(nb, &req.params)
            }
            ("command", "set", _) => {
                self.ensure_cache()?;
                let nb = self.cache.as_ref().expect("cache populated");
                commands::cmd_set(&mut self.lower, nb, &req.params)
            }
            ("command", "schedule", _) => commands::cmd_schedule(&req.params),
            ("command", "tick", _) => {
                self.ensure_cache()?;
                let nb = self.cache.as_ref().expect("cache populated");
                commands::cmd_tick(&mut self.lower, nb)
            }
            ("command", "add", _) => {
                let cache = &mut self.cache;
                let lower = &mut self.lower;
                commands::cmd_add(lower, |low| {
                    let rev = brulion::revision()?;
                    let fresh = cache.as_ref().is_some_and(|c| c.revision == rev);
                    if !fresh {
                        *cache = Some(scan_notebook(low, rev)?);
                    }
                    Ok(cache.as_ref().expect("cache populated").clone())
                })
            }
            _ => Err(format!(
                "unknown call: {}/{}/{}",
                req.kind, req.name, req.action
            )),
        }
    }
}

brulion_plugin_sdk::export_plugin!(NawykiPlugin);
