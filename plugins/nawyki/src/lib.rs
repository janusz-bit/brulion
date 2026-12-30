//! Brulion built-in Habits plugin (`nawyki`), ported from `nawyki.luau` to Rust WebAssembly.

#![deny(unsafe_code)]

mod commands;
mod dates;
mod edit;
mod i18n;
mod model;
mod notebook;
mod schedule;
mod syntax;
mod views;

use std::rc::Rc;

use brulion_plugin_sdk::brulion::ApiResult;
use brulion_plugin_sdk::prelude::*;

use crate::i18n::ui as ui_strings;
use crate::notebook::{Habits, LowerCache, NotebookCache, scan_habits, scan_marks};

#[derive(Default)]
struct NawykiPlugin {
    habits: Option<Rc<Habits>>,
    cache: Option<NotebookCache>,
    lower: LowerCache,
}

/// The habits of the notebook as it is now, `cached` while nothing in it changed.
fn current_habits(
    cached: &mut Option<Rc<Habits>>,
    lower: &mut LowerCache,
) -> ApiResult<Rc<Habits>> {
    let rev = brulion::revision()?;
    if let Some(habits) = cached.as_ref().filter(|h| h.revision == rev) {
        return Ok(Rc::clone(habits));
    }
    let habits = Rc::new(scan_habits(lower, rev)?);
    *cached = Some(Rc::clone(&habits));
    Ok(habits)
}

impl NawykiPlugin {
    fn ensure_cache(&mut self) -> ApiResult<()> {
        let defined = current_habits(&mut self.habits, &mut self.lower)?;
        let fresh = self
            .cache
            .as_ref()
            .is_some_and(|c| c.revision == defined.revision);
        if !fresh {
            let (marks, undefined) = scan_marks(&mut self.lower, &defined)?;
            self.cache = Some(NotebookCache {
                defined,
                marks,
                undefined,
            });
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
                { "name": "stats", "palette": false },
                { "name": "update", "palette": false },
                { "name": "delete", "palette": false },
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
            ("action", "month" | "dzien", "set") => {
                let habits = current_habits(&mut self.habits, &mut self.lower)?;
                views::action_set(&mut self.lower, &habits, &req.params)
            }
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
                let habits = current_habits(&mut self.habits, &mut self.lower)?;
                commands::cmd_set(&mut self.lower, &habits, &req.params)
            }
            ("command", "schedule", _) => commands::cmd_schedule(&req.params),
            ("command", "stats", _) => commands::cmd_stats(&req.params),
            ("command", "tick", _) => {
                let habits = current_habits(&mut self.habits, &mut self.lower)?;
                commands::cmd_tick(&mut self.lower, &habits)
            }
            ("command", "add", _) => {
                let cached = &mut self.habits;
                commands::cmd_add(&mut self.lower, &req.params, |lower| {
                    current_habits(cached, lower)
                })
            }
            ("command", "update", _) => {
                let cached = &mut self.habits;
                commands::cmd_update(&mut self.lower, &req.params, |lower| {
                    current_habits(cached, lower)
                })
            }
            ("command", "delete", _) => {
                let cached = &mut self.habits;
                commands::cmd_delete(&mut self.lower, &req.params, |lower| {
                    current_habits(cached, lower)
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
