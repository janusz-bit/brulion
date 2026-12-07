//! The commands' handlers. [`handler_for`] gives a command its handler: what is ported (the
//! commands that need no notebook: `version`, `help`, `schema`, `completion`, `init`,
//! `date parse`, `calc`; those over the notebook: pages, folders, journals, capture, the index
//! commands, tasks, reminders, comments, `card fit`, `calc page`, `block link`, `history`) and,
//! for every other command, one that answers `not_ported`.
//!
//! What waits for other ports (docs/RUST.md, Phase 6): `calendar list|events|add|edit|delete|
//! answer` (`brulion-caldav`), `card list|due|…|stats`, `habit …`, `gym …` (the built-in Luau
//! extensions: `brulion-extensions`), `uri parse` / `build` (`brulion-automation`), the commands
//! that drive the running app (`ipc`'s remote control), `mcp serve`, `acp …` (the HTTPS servers),
//! `clip …` (`brulion-clipper`), `publish`, `extension …` and `import` (`brulion-io`).

mod cards;
mod comments;
mod common;
mod index;
mod journal;
mod meta;
mod pages;
mod tasks;
mod tools;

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
        "card.fit" => cards::card_fit,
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
