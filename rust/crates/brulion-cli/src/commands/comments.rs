//! A shared notebook's comments (docs/SYNTAX.md "Comments"): `comment list`, `comment add`,
//! `comment resolve`, `comment delete` — over `brulion_comments::CommentStore`, one file each
//! under `.brulion/comments`; mutating commands take the device's write lock and honor `--dry-run`.

use brulion_comments::{
    Comment, CommentStore, comment_file, is_conflict_copy_id, parse_comment, serialize_comment,
};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::context::Call;
use crate::notes::trimmed;
use crate::output::unified_diff;
use crate::types::{CommandResult, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

/// `QDateTime::toString("yyyy-MM-ddTHH:mm:ss")`; "" for a comment without a time.
fn stamp(time: Option<DateTime>) -> String {
    time.map_or_else(String::new, |t| {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            t.year(),
            t.month(),
            t.day(),
            t.hour(),
            t.minute(),
            t.second()
        )
    })
}

/// `QDateTime::toString("yyyy-MM-dd HH:mm")`; "" for a comment without a time.
fn minute_stamp(time: Option<DateTime>) -> String {
    time.map_or_else(String::new, |t| {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            t.year(),
            t.month(),
            t.day(),
            t.hour(),
            t.minute()
        )
    })
}

/// Validates a comment id (single file stem inside `.brulion/comments/`, no traversal or dotfile).
fn validate_comment_id(raw: &str) -> Result<String, (&'static str, String)> {
    let id = trimmed(raw);
    let id = id.strip_suffix(".md").unwrap_or(id);
    if id.is_empty() {
        return Err(("id_required", tr!("brulion::cli", "Specify a comment id")));
    }
    if id.starts_with('.')
        || id.contains('/')
        || id.contains('\\')
        || id.contains('\0')
        || id.contains("..")
        || id.chars().any(char::is_control)
    {
        return Err((
            "invalid_id",
            tr!("brulion::cli", "Invalid comment id: %1", raw),
        ));
    }
    Ok(id.to_owned())
}

/// The comment as the command line prints it.
fn comment_json(c: &Comment) -> Object {
    let mut o = Object::new();
    o.insert("id", c.id.as_str());
    o.insert("page", c.note.as_str());
    o.insert("author", c.author.as_str());
    o.insert("created", stamp(c.created));
    o.insert("text", trimmed(&c.text));
    o.insert("resolved", c.resolved);
    if !c.block.is_empty() {
        o.insert("block", c.block.as_str());
    }
    if !c.reply_to.is_empty() {
        o.insert("replyTo", c.reply_to.as_str());
    }
    o
}

/// "Ania (2026-11-29 10:12): Czy parter zostaje?" — an answer indented.
fn comment_line(c: &Comment, answer: bool) -> String {
    format!(
        "{}{} ({}): {}",
        if answer { "    " } else { "" },
        c.author,
        minute_stamp(c.created),
        trimmed(&c.text).replace('\n', " ")
    )
}

/// `comment list <page>`: the page's comments as threads.
pub(super) fn comment_list(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("page");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let mut store = CommentStore::new(nb.vault(), TimeZone::system());
    let mut threads: Vec<Value> = Vec::new();
    let mut text = String::new();
    for t in store.threads(&page.path) {
        let mut replies: Vec<Value> = Vec::new();
        text.push_str(&comment_line(&t.first, false));
        if t.first.resolved {
            text.push_str(" ✔");
        }
        text.push('\n');
        for r in &t.replies {
            replies.push(Value::Object(comment_json(r)));
            text.push_str(&comment_line(r, true));
            text.push('\n');
        }
        let mut o = comment_json(&t.first);
        o.insert("replies", replies);
        threads.push(Value::Object(o));
    }
    if threads.is_empty() {
        text = format!("{}\n", tr!("brulion::cli", "No comments on %1", page.path));
    }
    let mut o = Object::new();
    o.insert("page", page.path.as_str());
    o.insert("threads", threads);
    call.ok(o, &text)
}

/// `comment add <page> <text> --author …`: a new comment (or an answer).
pub(super) fn comment_add(call: &mut Call<'_>) -> CommandResult {
    let raw = call.str("page");
    let Some(page) = call.page(&raw, true) else {
        return call.failed();
    };
    let said = trimmed(&call.text("text")).to_owned();
    let author = trimmed(&call.str("author")).to_owned();
    if said.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "empty_text",
            &tr!("brulion::cli", "Write the comment's text."),
            Object::new(),
        );
    }
    if author.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "no_author",
            &tr!("brulion::cli", "Name the comment's author with --author."),
            Object::new(),
        );
    }
    let block = call.str("block");
    let reply_to = call.str("replyTo");
    let created = call.ctx.now().datetime;
    if call.dry_run() {
        let c = Comment {
            note: page.path.clone(),
            block,
            author,
            created: Some(created),
            reply_to,
            text: format!("{said}\n"),
            ..Comment::default()
        };
        let mut o = Object::new();
        o.insert("comment", comment_json(&c));
        o.insert("dryRun", true);
        return call.ok(o, &format!("{}\n", comment_line(&c, false)));
    }
    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let mut store = CommentStore::new(nb.vault(), TimeZone::system());
    let made = store.add(&page.path, &block, &author, &said, &reply_to, created);
    let Some(made) = made else {
        return call.fail(
            EXIT_INTERNAL,
            "write_failed",
            &tr!("brulion::cli", "The comment could not be written."),
            Object::new(),
        );
    };
    let mut o = Object::new();
    o.insert("comment", comment_json(&made));
    call.ok(o, &format!("{}\n", comment_line(&made, false)))
}

/// `comment resolve <id> [--reopen]`: marks a comment resolved (or reopens it with `--reopen`).
pub(super) fn comment_resolve(call: &mut Call<'_>) -> CommandResult {
    let raw_id = call.str("id");
    let id = match validate_comment_id(&raw_id) {
        Ok(id) => id,
        Err((code, msg)) => return call.fail(EXIT_USAGE, code, &msg, Object::new()),
    };
    if is_conflict_copy_id(&id) {
        let mut details = Object::new();
        details.insert("id", id.as_str());
        return call.fail(
            EXIT_NOT_FOUND,
            "comment_not_found",
            &tr!("brulion::cli", "No comment %1", id),
            details,
        );
    }
    let target_resolved = !call.flag("reopen");
    let dry = call.dry_run();
    let want_diff = call.ctx.globals.diff;
    let file = comment_file(&id);

    let (existing, raw_before) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let Some(raw) = nb.vault().read_text(&file) else {
            let mut details = Object::new();
            details.insert("id", id.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "comment_not_found",
                &tr!("brulion::cli", "No comment %1", id),
                details,
            );
        };
        let Some(parsed) = parse_comment(&id, &raw) else {
            let mut details = Object::new();
            details.insert("id", id.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "comment_not_found",
                &tr!("brulion::cli", "No comment %1", id),
                details,
            );
        };
        (parsed, raw)
    };

    let changed = existing.resolved != target_resolved;
    let mut updated = existing;
    updated.resolved = target_resolved;
    let after = if changed {
        serialize_comment(&updated, &raw_before)
    } else {
        raw_before.clone()
    };
    let diff = unified_diff(&raw_before, &after, &file, "");
    let label = if target_resolved {
        tr!("brulion::cli", "Resolved %1\n", id)
    } else {
        tr!("brulion::cli", "Reopened %1\n", id)
    };

    if dry {
        let mut o = Object::new();
        o.insert("comment", comment_json(&updated));
        o.insert("path", file.as_str());
        o.insert("changed", changed);
        o.insert("dryRun", true);
        o.insert("diff", diff.as_str());
        return call.ok(o, &label);
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let mut store = CommentStore::new(nb.vault(), TimeZone::system());
    if !store.set_resolved(&id, target_resolved) {
        return call.fail(
            EXIT_INTERNAL,
            "write_failed",
            &tr!("brulion::cli", "The comment could not be updated."),
            Object::new(),
        );
    }

    let mut o = Object::new();
    o.insert("comment", comment_json(&updated));
    o.insert("path", file.as_str());
    o.insert("changed", changed);
    if want_diff {
        o.insert("diff", diff.as_str());
    }
    call.ok(o, &label)
}

/// `comment delete <id>` (`destructive: true`): moves `.brulion/comments/<id>.md` to `.trash/`.
pub(super) fn comment_delete(call: &mut Call<'_>) -> CommandResult {
    let raw_id = call.str("id");
    let id = match validate_comment_id(&raw_id) {
        Ok(id) => id,
        Err((code, msg)) => return call.fail(EXIT_USAGE, code, &msg, Object::new()),
    };
    let dry = call.dry_run();
    let want_diff = call.ctx.globals.diff;
    let file = comment_file(&id);

    let (raw_before, parsed) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        if !vault.exists(&file) {
            let mut details = Object::new();
            details.insert("id", id.as_str());
            return call.fail(
                EXIT_NOT_FOUND,
                "comment_not_found",
                &tr!("brulion::cli", "No comment %1", id),
                details,
            );
        }
        let raw = vault.read_text(&file).unwrap_or_default();
        let parsed = parse_comment(&id, &raw);
        (raw, parsed)
    };

    let diff = unified_diff(&raw_before, "", &file, "/dev/null");

    if dry {
        let mut o = Object::new();
        o.insert("id", id.as_str());
        o.insert("path", file.as_str());
        o.insert("deleted", true);
        o.insert("dryRun", true);
        o.insert("diff", diff.as_str());
        if let Some(c) = &parsed {
            o.insert("comment", comment_json(c));
        }
        return call.ok(o, &tr!("brulion::cli", "Would delete comment %1\n", id));
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let mut store = CommentStore::new(nb.vault(), TimeZone::system());
    if !store.remove(&id) {
        return call.fail(
            EXIT_INTERNAL,
            "delete_failed",
            &tr!("brulion::cli", "The comment could not be deleted."),
            Object::new(),
        );
    }

    let mut o = Object::new();
    o.insert("id", id.as_str());
    o.insert("path", file.as_str());
    o.insert("deleted", true);
    if let Some(c) = &parsed {
        o.insert("comment", comment_json(c));
    }
    if want_diff {
        o.insert("diff", diff.as_str());
    }
    call.ok(o, &tr!("brulion::cli", "Deleted comment %1\n", id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn comment() -> Comment {
        Comment {
            id: "20261129-101200-ania-k3f9".to_owned(),
            note: "Projekty/Dom.md".to_owned(),
            block: "k3f9ab".to_owned(),
            author: "Ania Żółwińska".to_owned(),
            created: Some(date(2026, 11, 29).at(10, 12, 7, 0)),
            text: "  Czy **parter**\nzostaje?\n\n".to_owned(),
            ..Comment::default()
        }
    }

    #[test]
    fn a_comment_as_json() {
        let c = comment();
        let o = comment_json(&c);
        assert_eq!(o.value("created").to_qstring(), "2026-11-29T10:12:07");
        assert_eq!(o.value("text").to_qstring(), "Czy **parter**\nzostaje?");
        assert_eq!(o.value("block").to_qstring(), "k3f9ab");
        assert!(!o.contains_key("replyTo"));
        assert!(!o.value("resolved").to_bool());
        let reply = Comment {
            reply_to: "x".to_owned(),
            block: String::new(),
            created: None,
            ..c
        };
        let o = comment_json(&reply);
        assert!(!o.contains_key("block"));
        assert_eq!(o.value("replyTo").to_qstring(), "x");
        assert_eq!(o.value("created").to_qstring(), "");
    }

    #[test]
    fn a_comment_as_json_byte_for_byte() {
        use brulion_qtjson::{JsonFormat, to_json};
        let c = comment();
        assert_eq!(
            to_json(&Value::Object(comment_json(&c)), JsonFormat::Compact),
            "{\"author\":\"Ania Żółwińska\",\"block\":\"k3f9ab\",\"created\":\"2026-11-29T10:12:07\",\
             \"id\":\"20261129-101200-ania-k3f9\",\"page\":\"Projekty/Dom.md\",\"resolved\":false,\
             \"text\":\"Czy **parter**\\nzostaje?\"}"
        );
        let reply = Comment {
            reply_to: "20261129-101200-ania-k3f9".to_owned(),
            block: String::new(),
            resolved: true,
            text: "Tak.\n".to_owned(),
            ..c
        };
        assert_eq!(
            to_json(&Value::Object(comment_json(&reply)), JsonFormat::Compact),
            "{\"author\":\"Ania Żółwińska\",\"created\":\"2026-11-29T10:12:07\",\
             \"id\":\"20261129-101200-ania-k3f9\",\"page\":\"Projekty/Dom.md\",\
             \"replyTo\":\"20261129-101200-ania-k3f9\",\"resolved\":true,\"text\":\"Tak.\"}"
        );
    }

    #[test]
    fn a_comment_as_a_line() {
        let c = comment();
        assert_eq!(
            comment_line(&c, false),
            "Ania Żółwińska (2026-11-29 10:12): Czy **parter** zostaje?"
        );
        assert_eq!(
            comment_line(&c, true),
            "    Ania Żółwińska (2026-11-29 10:12): Czy **parter** zostaje?"
        );
    }

    #[test]
    fn validates_comment_ids_safely() {
        assert_eq!(
            validate_comment_id("20261129-101200-ania-k3f9").unwrap(),
            "20261129-101200-ania-k3f9"
        );
        assert_eq!(
            validate_comment_id("20261129-101200-ania-k3f9.md").unwrap(),
            "20261129-101200-ania-k3f9"
        );
        assert_eq!(validate_comment_id("").unwrap_err().0, "id_required");
        assert_eq!(
            validate_comment_id("../secret").unwrap_err().0,
            "invalid_id"
        );
        assert_eq!(validate_comment_id(".hidden").unwrap_err().0, "invalid_id");
        assert_eq!(validate_comment_id("a/b").unwrap_err().0, "invalid_id");
    }
}
