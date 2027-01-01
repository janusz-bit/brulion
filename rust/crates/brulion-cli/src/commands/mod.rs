//! The commands' handlers. [`handler_for`] gives every registered command (all 200 of 200) its
//! real Rust handler: the commands that need no notebook (`version`, `help`, `schema`,
//! `completion`, `init`, `date parse`, `calc`), those over the notebook (pages, folders, journals,
//! capture, the index commands, tasks, reminders, comments, trash, conflicts, templates, config,
//! flashcards, habits, gym, extensions, WASM plugins, `uri …`, `clip …`, `calc page`,
//! `block link`, `history`, `import`, `publish`, `calendar`, and `app`), and the remote MCP / ACP
//! server and management commands (`mcp …`, `acp …`) backed by `brulion-cli-serve`.

mod app;
mod calendar;
mod cards;
mod cleanup;
pub(crate) mod clip;
mod clip_archive;
mod comments;
pub(crate) mod common;
mod config;
mod conflicts;
mod extensions;
mod gym;
mod habits;
mod import;
mod index;
mod journal;
mod meta;
mod pages;
mod plugin;
mod plugin_scaffolds;
mod publish;
mod rich_blocks;
mod semantic;
pub mod serve;
mod serve_runtime;
pub(crate) mod serve_sync;
mod serve_tls;
mod tasks;
mod templates;
mod tools;
mod trash;
mod uri;
pub(crate) mod wasm;

use brulion_qtjson::Object;
use brulion_tr::tr;

use crate::context::{Call, Handler};
use crate::types::{CommandResult, EXIT_INTERNAL};

/// The handler of the command `id`, or `None` if `id` is unknown.
pub fn find_handler(id: &str) -> Option<Handler> {
    Some(match id {
        "version" => meta::version,
        "help" => meta::help,
        "schema" => meta::schema,
        "completion" => meta::completion,
        "mcp" => meta::mcp,
        "init" => meta::init,
        "date.parse" => tools::date_parse,
        "calc" => tools::calc_eval,
        "calc.page" => tools::calc_page,
        "block.link" => tools::block_link,
        "history.list" => tools::history_list,
        "history.show" => tools::history_show,
        "history.restore" => tools::history_restore,
        "comment.list" => comments::comment_list,
        "comment.add" => comments::comment_add,
        "comment.resolve" => comments::comment_resolve,
        "comment.delete" => comments::comment_delete,
        "trash.list" => trash::trash_list,
        "trash.restore" => trash::trash_restore,
        "trash.empty" => trash::trash_empty,
        "cleanup.list" => cleanup::cleanup_list,
        "cleanup.trash" => cleanup::cleanup_trash,
        "conflict.list" => conflicts::conflict_list,
        "conflict.resolve" => conflicts::conflict_resolve,
        "template.list" => templates::template_list,
        "template.apply" => templates::template_apply,
        "config.get" => config::config_get,
        "config.set" => config::config_set,
        "card.list" => cards::card_list,
        "card.due" => cards::card_due,
        "card.show" => cards::card_show,
        "card.review" => cards::card_review,
        "card.grade" => cards::card_grade,
        "card.notes" => cards::card_notes,
        "card.review-note" => cards::card_review_note,
        "card.stats" => cards::card_stats,
        "card.fit" => cards::card_fit,
        "habit.list" => habits::habit_list,
        "habit.set" => habits::habit_set,
        "habit.tick" => habits::habit_tick,
        "habit.skip" => habits::habit_skip,
        "gym.volume" => gym::gym_volume,
        "gym.weights" => gym::gym_weights,
        "gym.weigh" => gym::gym_weigh,
        "gym.exercises" => gym::gym_exercises,
        "gym.exercise" => gym::gym_exercise,
        "extension.docs" => extensions::extension_docs,
        "extension.list" => extensions::extension_list,
        "extension.show" => extensions::extension_show,
        "extension.check" => extensions::extension_check,
        "extension.run" => extensions::extension_run,
        "extension.eval" => extensions::extension_eval,
        "extension.write" => extensions::extension_write,
        "extension.diff" => extensions::extension_diff,
        "extension.settings" => extensions::extension_settings,
        "extension.copy" => extensions::extension_copy,
        "extension.toggle" => extensions::extension_toggle,
        "wasm.list" => wasm::wasm_list,
        "wasm.pack" => wasm::wasm_pack,
        "wasm.check" => wasm::wasm_check,
        "wasm.run" => wasm::wasm_run,
        "wasm.toggle" => wasm::wasm_toggle,
        "wasm.inspect" => wasm::wasm_inspect,
        "wasm.docs" => wasm::wasm_docs,
        "wasm.profile" => wasm::wasm_profile,
        "wasm.toolset" => wasm::wasm_toolset,
        "wasm.seams" => wasm::wasm_seams,
        "wasm.presets" => wasm::wasm_presets,
        "plugin.new" => plugin::plugin_new,
        "plugin.check" => plugin::plugin_check,
        "plugin.test" => plugin::plugin_test,
        "plugin.apply" => plugin::plugin_apply,
        "plugin.export" => plugin::plugin_export,
        "plugin.inspect" => plugin::plugin_inspect,
        "plugin.docs" => plugin::plugin_docs,
        "uri.build" => uri::uri_build,
        "uri.parse" => uri::uri_parse,
        "uri.run" => uri::uri_run,
        "uri.open" => uri::uri_open,
        "clip.save" => clip::clip_save,
        "clip.archive" => clip_archive::clip_archive,
        "clip.host" => clip::clip_host_command,
        "clip.install" => clip::clip_install,
        "clip.uninstall" => clip::clip_uninstall,
        "clip.status" => clip::clip_status,
        "clip.manifest" => clip::clip_manifest,
        "journal.read" => journal::journal_read,
        "journal.path" => journal::journal_path,
        "journal.append" => journal::journal_append,
        "capture" => journal::capture,
        "week.read" => journal::week_read,
        "week.path" => journal::week_path,
        "week.append" => journal::week_append,
        "month.read" => journal::month_read,
        "month.path" => journal::month_path,
        "month.append" => journal::month_append,
        "info" => index::info,
        "query" => index::query,
        "base" => index::base,
        "search" => index::search,
        "tags" => index::tags,
        "tag" => index::tag,
        "backlinks" => index::backlinks,
        "links" => index::links,
        "unlinked" => index::unlinked,
        "calendar" => index::calendar,
        "task.list" => tasks::task_list,
        "task.add" => tasks::task_add,
        "task.set" => tasks::task_set,
        "task.start" => tasks::task_start,
        "task.stop" => tasks::task_stop,
        "task.time" => tasks::task_time,
        "task.depend" => tasks::task_depend,
        "task.done" => tasks::task_done,
        "task.doing" => tasks::task_doing,
        "task.todo" => tasks::task_todo,
        "task.cancel" => tasks::task_cancel,
        "task.defer" => tasks::task_defer,
        "remind.add" => tasks::remind_add,
        "remind.list" => tasks::remind_list,
        "remind.snooze" => tasks::remind_snooze,
        "page.list" => pages::page_list,
        "page.read" => pages::page_read,
        "page.create" => pages::page_create,
        "page.append" => pages::page_append,
        "page.write" => pages::page_write,
        "page.rename" => pages::page_rename,
        "page.move" => pages::page_move,
        "page.delete" => pages::page_delete,
        "file.delete" => pages::file_delete,
        "folder.list" => pages::folder_list,
        "folder.create" => pages::folder_create,
        "folder.move" => pages::folder_move,
        "folder.rename" => pages::folder_rename,
        "folder.delete" => pages::folder_delete,
        "import" => import::import_command,
        "import.formats" => import::import_formats,
        "export" => import::export_command,
        "export.formats" => import::export_formats,
        "publish.targets" => publish::publish_targets,
        "publish.add" => publish::publish_add,
        "publish.set" => publish::publish_set,
        "publish.include" => publish::publish_include,
        "publish.exclude" => publish::publish_exclude,
        "publish.secret" => publish::publish_secret,
        "publish.remove" => publish::publish_remove,
        "publish.preview" => publish::publish_preview,
        "publish.run" => publish::publish_run,
        "publish.unpublish" => publish::publish_unpublish,
        "calendar.list" => calendar::calendar_list,
        "calendar.events" => calendar::calendar_events,
        "calendar.add" => calendar::calendar_add,
        "calendar.edit" => calendar::calendar_edit,
        "calendar.delete" => calendar::calendar_delete,
        "calendar.answer" => calendar::calendar_answer,
        "app.open" => app::app_open,
        "app.today" => app::app_today,
        "app.capture" => app::app_capture,
        "app.state" => app::app_state,
        "app.navigate" => app::app_navigate,
        "app.commands" => app::app_commands,
        "app.command" => app::app_command,
        "app.screenshot" => app::app_screenshot,
        "app.find" => app::app_find,
        "app.click" => app::app_click,
        "app.long-press" => app::app_long_press,
        "app.double-click" => app::app_double_click,
        "app.drag" => app::app_drag,
        "app.scroll" => app::app_scroll,
        "app.type" => app::app_type,
        "app.paste" => app::app_paste,
        "app.key" => app::app_key,
        "app.wait" => app::app_wait,
        "app.quit" => app::app_quit,
        "app.eval" => app::app_eval,
        "app.extensions" => app::app_extensions,
        "app.load" => app::app_load,
        "app.unload" => app::app_unload,
        "app.reload" => app::app_reload,
        "app.console" => app::app_console,
        "app.settings" => app::app_settings,
        "app.set" => app::app_set,
        "app.theme" => app::app_theme,
        "app.contributions" => app::app_contributions,
        "app.inspect" => app::app_inspect,
        "app.set-property" => app::app_set_property,
        "app.events" => app::app_events,
        "app.changes" => app::app_changes,
        "app.revert" => app::app_revert,
        "app.chat.list" => app::app_chat_list,
        "app.chat.read" => app::app_chat_read,
        "app.chat.start" => app::app_chat_start,
        "app.chat.send" => app::app_chat_send,
        "app.chat.option" => app::app_chat_option,
        "app.chat.resume" => app::app_chat_resume,
        "app.chat.wait" => app::app_chat_wait,
        "app.chat.stop" => app::app_chat_stop,
        "app.chat.live" => app::app_chat_live,
        "app.chat.answer" => app::app_chat_answer,
        "app.chat.partners" => app::app_chat_partners,
        "app.chat.schedule.list" => app::app_chat_schedules,
        "app.chat.schedule.add" => app::app_chat_schedule_add,
        "app.chat.schedule.set" => app::app_chat_schedule_set,
        "app.chat.schedule.remove" => app::app_chat_schedule_remove,
        "app.chat.schedule.run" => app::app_chat_schedule_run,
        "app.chat.request-secret" => app::app_chat_request_secret,
        "app.chat.notify" => app::app_chat_notify,
        "app.hooks.serve" => app::app_hooks_serve,
        "mcp.serve" => serve::mcp_serve_command,
        "mcp.password" => serve::mcp_password,
        "mcp.clients" => serve::mcp_clients,
        "mcp.revoke" => serve::mcp_revoke,
        "acp.serve" => serve::acp_serve_command,
        "acp.pair" => serve::acp_pair_cmd,
        "acp.clients" => serve::acp_clients_cmd,
        "acp.revoke" => serve::acp_revoke_cmd,
        "acp.grant" => serve::acp_grant_cmd,
        "acp.agent" => serve::acp_agent_command,
        "acp.usage" => serve::acp_usage_cmd,
        _ => return None,
    })
}

/// The handler of the command `id`.
pub fn handler_for(id: &str) -> Handler {
    find_handler(id).unwrap_or(not_ported)
}

/// What a command whose module is not ported yet answers.
fn not_ported(call: &mut Call<'_>) -> CommandResult {
    let name = call.cmd.name();
    let mut details = Object::new();
    details.insert("command", call.cmd.def.id);
    call.fail(
        EXIT_INTERNAL,
        "not_ported",
        &tr!(
            "brulion::cli",
            "%1 is not available in this build of brulion-cli yet",
            name
        ),
        details,
    )
}
