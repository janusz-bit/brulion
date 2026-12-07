//! The commands' handlers. [`handler_for`] gives a command its handler: what is ported (the
//! commands that need no notebook: `version`, `help`, `schema`, `completion`, `init`,
//! `date parse`, `calc`; those over the notebook: pages, folders, journals, capture, the index
//! commands, tasks, reminders, comments, flashcards, habits, gym, extensions, `uri …`, `clip …`,
//! `calc page`, `block link`, `history`) and, for every other command, one that answers
//! `not_ported`.
//!
//! What waits for other ports (docs/RUST.md, Phase 6): `calendar list|events|add|edit|delete|
//! answer` (`brulion-caldav`), the commands that drive the running app (`app …`, `brulion-ipc`),
//! `mcp serve` / `acp …` (the HTTPS servers), `publish` (`brulion-publish`), and `import`
//! (`brulion-io` full merge).

mod cards;
pub(crate) mod clip;
mod comments;
mod common;
mod extensions;
mod gym;
mod habits;
mod index;
mod journal;
mod meta;
mod pages;
mod tasks;
mod tools;
mod uri;

use brulion_qtjson::Object;
use brulion_tr::tr;

use crate::context::{Call, Handler};
use crate::types::{CommandResult, EXIT_INTERNAL};

/// The handler of the command `id`.
pub fn handler_for(id: &str) -> Handler {
    match id {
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
        "uri.build" => uri::uri_build,
        "uri.parse" => uri::uri_parse,
        "uri.run" => uri::uri_run,
        "uri.open" => uri::uri_open,
        "clip.save" => clip::clip_save,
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
        _ => not_ported,
    }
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
