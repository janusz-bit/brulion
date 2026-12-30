//! Brulion's built-in Flashcards (FSRS-6) plugin compiled to WebAssembly.
//!
//! Supports Obsidian Spaced Repetition cards (`::`, `:::`, `?`, `??`, clozes `==...==`, `**...**`,
//! `{{...}}`, Anki `{{c1::...}}`, custom cloze patterns), picture occlusion cards
//! (`%%occlusion …%%` masks over a picture), Logseq `#card` blocks, whole-note reviews (`#review` /
//! SM-2 with load balancing) and the recall fork's `tracked_files.json` state.

#![deny(unsafe_code)]

mod commands;
mod fsrs;
mod i18n;
mod notegraph;
mod occlusion;
mod parser;
mod settings;
mod storage;
mod tracked;
mod views;

use brulion_plugin_sdk::prelude::*;

use crate::settings::args_of;
use crate::storage::Store;
use crate::views::{
    NoteSession, Session, decks_view, notes_action, notes_view, review_action, review_view,
    stats_view, wrap_page,
};

struct FiszkiPlugin {
    store: Store,
    session: Session,
    note_session: NoteSession,
}

impl Default for FiszkiPlugin {
    fn default() -> Self {
        Self {
            store: Store::new(),
            session: Session::new(),
            note_session: NoteSession::new(),
        }
    }
}

impl Plugin for FiszkiPlugin {
    fn manifest(&mut self) -> Value {
        let i = i18n::ui();
        json!({
            "id": "fiszki",
            "name": i.title,
            "description": i.page_summary,
            "permissions": ["write"],
            "views": [
                {
                    "name": "decks",
                    "icon": "layers",
                    "actions": []
                },
                {
                    "name": "review",
                    "icon": "layers",
                    "actions": ["reveal", "typed", "grade", "undo", "reset"]
                },
                {
                    "name": "stats",
                    "icon": "chart-column",
                    "actions": []
                },
                {
                    "name": "notes",
                    "icon": "file-text",
                    "actions": ["grade", "skip", "unskip", "undo"]
                }
            ],
            "commands": [
                { "name": "count", "palette": false },
                { "name": "list", "palette": false },
                { "name": "due", "palette": false },
                { "name": "show", "palette": false },
                { "name": "grade", "palette": false },
                { "name": "undo", "palette": false },
                { "name": "notes", "palette": false },
                { "name": "review-note", "palette": false },
                { "name": "schedule-note", "palette": false },
                { "name": "stats", "palette": false },
                { "name": "schedule", "palette": false },
                { "name": "occlusion", "palette": false }
            ]
        })
    }

    fn call(&mut self, req: CallRequest) -> Result<Value, String> {
        let params_obj = req.params.as_object().cloned().unwrap_or_default();
        match (req.kind.as_str(), req.name.as_str(), req.action.as_str()) {
            ("view", "decks", _) => {
                let v = decks_view(&mut self.store, &params_obj)?;
                wrap_page("decks", v, &mut self.store, &params_obj)
            }
            ("view", "review", _) => {
                let v = review_view(&mut self.store, &mut self.session, &params_obj)?;
                wrap_page("review", v, &mut self.store, &params_obj)
            }
            ("view", "stats", _) => {
                let v = stats_view(&mut self.store, &params_obj)?;
                wrap_page("stats", v, &mut self.store, &params_obj)
            }
            ("view", "notes", _) => {
                let v = notes_view(&mut self.store, &mut self.note_session, &params_obj)?;
                wrap_page("notes", v, &mut self.store, &params_obj)
            }
            ("action", "review", action) => {
                review_action(&mut self.store, &mut self.session, action, &params_obj)
            }
            ("action", "notes", action) => {
                notes_action(&mut self.store, &mut self.note_session, action, &params_obj)
            }
            ("command", "count", _) => commands::cmd_count(&mut self.store, &args_of(&req.params)),
            ("command", "list", _) => commands::cmd_list(&mut self.store, &args_of(&req.params)),
            ("command", "due", _) => commands::cmd_due(&mut self.store, &args_of(&req.params)),
            ("command", "show", _) => commands::cmd_show(&mut self.store, &args_of(&req.params)),
            ("command", "grade", _) => commands::cmd_grade(&mut self.store, &args_of(&req.params)),
            ("command", "undo", _) => commands::cmd_undo(&args_of(&req.params)),
            ("command", "notes", _) => commands::cmd_notes(&mut self.store, &args_of(&req.params)),
            ("command", "review-note", _) => {
                commands::cmd_review_note(&mut self.store, &args_of(&req.params))
            }
            ("command", "schedule-note", _) => commands::cmd_schedule_note(&args_of(&req.params)),
            ("command", "stats", _) => commands::cmd_stats(&mut self.store, &args_of(&req.params)),
            ("command", "schedule", _) => commands::cmd_schedule(&args_of(&req.params)),
            ("command", "occlusion", _) => commands::cmd_occlusion(&args_of(&req.params)),
            _ => Err(format!(
                "unknown call: {}/{}/{}",
                req.kind, req.name, req.action
            )),
        }
    }
}

brulion_plugin_sdk::export_plugin!(FiszkiPlugin);
