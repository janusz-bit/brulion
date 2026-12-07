//! Publishing (`commands_publish.cpp`, docs/CLI.md "Publishing", docs/UI.md "Publishing"):
//! the notebook's publishing targets on this device — GitHub Pages, a WebDAV folder, Nextcloud
//! with a public link, a folder — what they publish, the dry run, publishing and unpublishing,
//! over `brulion-publish`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use brulion_host::Clock;
use brulion_io::FileEntry;
use brulion_publish::{
    FileAction, ItemKind, PublishCredentials, PublishItem, PublishReport, PublishScope,
    PublishSelection, PublishStatus, PublishStore, PublishTarget, Publisher, SiteBuild, TargetKind,
    action_name, action_text, build_site, check_target, content_from_name, describe, error_text,
    files_to_read, github_token_file, item_kind_name, kind_from_name, kind_name, kind_text,
    local_time, new_target_id, read_secret, reason_name, reason_text, secret_file, select_files,
    site_input_for, status_to_json, target_to_json, warning_text, write_secret,
};
use brulion_qt::{IsoDateTime, clean_path};
use brulion_qtjson::{Object, Value};
use brulion_sync::{Post, Task};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::commands::common::{int, parts};
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_REFUSED, EXIT_UNAVAILABLE,
    EXIT_USAGE,
};

struct FixedNowClock {
    now: DateTime,
    started: Instant,
}

impl Clock for FixedNowClock {
    fn now_local(&self) -> DateTime {
        self.now
    }

    fn now_utc_ms(&self) -> i64 {
        TimeZone::system().to_timestamp(self.now).map_or_else(
            |_| jiff::Timestamp::now().as_millisecond(),
            |t| t.as_millisecond(),
        )
    }

    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

fn store_of(call: &mut Call<'_>) -> Option<PublishStore> {
    let state = call.ctx.state_dir();
    if state.is_empty() {
        call.set_error(
            EXIT_USAGE,
            "no_state",
            &tr!(
                "brulion::cli",
                "Publishing keeps its targets in the notebook's device state: run it without --no-history"
            ),
            Object::new(),
        );
        return None;
    }
    Some(PublishStore::new(&state))
}

/// A target by its id or name (any letter case).
fn find_target(
    call: &mut Call<'_>,
    store: &PublishStore,
    reference: &str,
) -> Option<PublishTarget> {
    let all = store.targets();
    let needle = to_lower(trimmed(reference));
    let mut found = Vec::new();
    for t in &all {
        if t.id == reference {
            return Some(t.clone());
        }
        if to_lower(&t.name) == needle {
            found.push(t.clone());
        }
    }
    if found.len() == 1 {
        return found.into_iter().next();
    }
    let names: Vec<Value> = all
        .iter()
        .map(|t| {
            let mut o = Object::new();
            o.insert("id", t.id.as_str());
            o.insert("name", t.name.as_str());
            Value::Object(o)
        })
        .collect();
    let mut details = Object::new();
    details.insert("targets", names);
    if found.len() > 1 {
        call.set_error(
            EXIT_CONFLICT,
            "ambiguous_target",
            &tr!(
                "brulion::cli",
                "Several targets are named %1: use the id",
                reference
            ),
            details,
        );
        return None;
    }
    call.set_error(
        EXIT_NOT_FOUND,
        "target_not_found",
        &tr!("brulion::cli", "No publishing target %1", reference),
        details,
    );
    None
}

fn secret_of(call: &Call<'_>, target: &PublishTarget, which: &str) -> String {
    let variable = match which {
        "share" => "BRULION_PUBLISH_SHARE_PASSWORD",
        "pages" => "BRULION_PUBLISH_PAGES_PASSWORD",
        _ => "BRULION_PUBLISH_PASSWORD",
    };
    if let Some(from_env) = call.ctx.env(variable).filter(|v| !v.is_empty()) {
        return from_env;
    }
    read_secret(&secret_file(&call.ctx.app_data_dir(), &target.id, which))
}

fn credentials_of(call: &Call<'_>, target: &PublishTarget) -> PublishCredentials {
    let token = call
        .ctx
        .env("BRULION_GITHUB_TOKEN")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| read_secret(&github_token_file(&call.ctx.app_data_dir())));
    let password = secret_of(call, target, "password");
    let share_password = secret_of(call, target, "share");
    PublishCredentials::new(token, password, share_password)
}

fn status_json(status: &PublishStatus) -> Object {
    let mut o = status_to_json(status);
    if !status.error_code.is_empty() {
        o.insert("message", error_text(&status.error_code, &status.error));
    }
    o
}

fn target_json(call: &Call<'_>, target: &PublishTarget) -> Object {
    let mut o = target_to_json(target);
    o.insert("kindText", kind_text(target.kind));
    o.insert("address", describe(target));
    if matches!(target.kind, TargetKind::WebDav | TargetKind::Nextcloud) {
        o.insert(
            "hasPassword",
            !secret_of(call, target, "password").is_empty(),
        );
    }
    if target.kind == TargetKind::Nextcloud && target.share_password {
        o.insert(
            "hasSharePassword",
            !secret_of(call, target, "share").is_empty(),
        );
    }
    if target.protect {
        o.insert(
            "hasPagesPassword",
            !secret_of(call, target, "pages").is_empty(),
        );
    }
    if target.last.is_valid() {
        o.insert("last", status_json(&target.last));
    }
    o.remove("scope");
    let items: Vec<Value> = target
        .scope
        .items
        .iter()
        .map(|i| {
            let mut item = Object::new();
            item.insert("kind", item_kind_name(i.kind));
            item.insert("value", i.value.as_str());
            Value::Object(item)
        })
        .collect();
    o.insert("items", items);
    o.insert("linkedPages", target.scope.linked_pages);
    o.insert("onlyMarked", target.scope.only_marked);
    o.insert("extensionPages", target.scope.extension_pages);
    o.insert("aiConversations", target.scope.ai_conversations);
    o
}

fn item_text(item: &PublishItem) -> String {
    match item.kind {
        ItemKind::Page => paths::page_title(&item.value).to_owned(),
        ItemKind::Folder => format!("{}/", item.value),
        ItemKind::Tag => format!("#{}", item.value),
        ItemKind::Notebook => tr!("brulion::cli", "the whole notebook"),
    }
}

fn format_status_time(at: &Option<IsoDateTime>) -> String {
    match at {
        Some(t) => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            t.year, t.month, t.day, t.hour, t.minute
        ),
        None => String::new(),
    }
}

/// `publish targets`.
pub(super) fn publish_targets(call: &mut Call<'_>) -> CommandResult {
    let Some(store) = store_of(call) else {
        return call.failed();
    };
    let mut list = Vec::new();
    let mut text = String::new();
    for t in store.targets() {
        list.push(Value::Object(target_json(call, &t)));
        let items: Vec<String> = t.scope.items.iter().map(item_text).collect();
        text.push_str(&format!(
            "{}  ({})\n  {}: {}\n",
            t.name,
            t.id,
            kind_text(t.kind),
            describe(&t)
        ));
        if !items.is_empty() {
            text.push_str(&format!("  {}\n", items.join(", ")));
        }
        if t.last.is_valid() {
            let stamp = format_status_time(&t.last.at);
            let status_line = if t.last.ok {
                tr!("brulion::cli", "published %1", stamp)
            } else {
                let err = error_text(&t.last.error_code, &t.last.error);
                tr!("brulion::cli", "failed %1: %2", stamp, err)
            };
            text.push_str("  ");
            text.push_str(&status_line);
            if !t.last.url.is_empty() {
                text.push_str(" · ");
                text.push_str(&t.last.url);
            }
            text.push('\n');
        }
    }
    if list.is_empty() {
        text = format!(
            "{}\n",
            tr!("brulion::cli", "No publishing targets yet: publish add …")
        );
    }
    let mut result = Object::new();
    result.insert("targets", list);
    call.ok(result, &text)
}

/// The fields of `add` / `set` given on the command line, into `target`.
fn apply_fields(call: &mut Call<'_>, target: &mut PublishTarget) {
    let take = |call: &Call<'_>, arg: &str, field: &mut String| {
        if call.args.contains_key(arg) {
            *field = trimmed(&call.str(arg)).to_owned();
        }
    };
    take(call, "repository", &mut target.repository);
    take(call, "branch", &mut target.branch);
    take(call, "folder", &mut target.folder);
    take(call, "url", &mut target.url);
    take(call, "server", &mut target.server);
    take(call, "username", &mut target.username);
    take(call, "siteUrl", &mut target.site_url);
    take(call, "title", &mut target.title);
    if call.args.contains_key("path") {
        let raw = trimmed(&call.str("path")).to_owned();
        let abs = call.ctx.absolute_file_path(&call.ctx.expand_home(&raw));
        target.path = clean_path(&abs.replace('\\', "/"));
    }
    if call.args.contains_key("content") {
        target.content = content_from_name(&call.str("content"));
    }
    if call.args.contains_key("share") {
        target.share = call.str("share") != "off";
    }
    if call.args.contains_key("sharePassword") {
        target.share_password = call.str("sharePassword") == "on";
    }
    if call.args.contains_key("protect") {
        target.protect = call.str("protect") == "on";
    }
    if call.args.contains_key("shareExpires") {
        let when = trimmed(&call.str("shareExpires")).to_owned();
        if when.is_empty() || when == "never" || when == "nigdy" {
            target.share_expires = None;
        } else if let Some(day) = call.date(&when) {
            target.share_expires = Some(day);
        }
    }
}

fn checked_or_fail(call: &Call<'_>, target: &PublishTarget) -> Option<CommandResult> {
    let problem = check_target(target);
    if !problem.is_empty() {
        let mut details = Object::new();
        details.insert("problem", problem.as_str());
        return Some(call.fail(EXIT_USAGE, "bad_target", &error_text(&problem, ""), details));
    }
    None
}

/// `publish add`.
pub(super) fn publish_add(call: &mut Call<'_>) -> CommandResult {
    let Some(mut store) = store_of(call) else {
        return call.failed();
    };
    let mut target = PublishTarget {
        id: new_target_id(),
        kind: kind_from_name(&call.str("kind")).unwrap_or(TargetKind::GitHubPages),
        name: trimmed(&call.str("name")).to_owned(),
        ..PublishTarget::default()
    };
    apply_fields(call, &mut target);
    if call.error.is_some() {
        return call.failed();
    }
    let needle = to_lower(&target.name);
    for other in store.targets() {
        if to_lower(&other.name) == needle {
            let mut details = Object::new();
            details.insert("id", other.id.as_str());
            return call.fail(
                EXIT_CONFLICT,
                "target_exists",
                &tr!(
                    "brulion::cli",
                    "A target named %1 exists already",
                    target.name
                ),
                details,
            );
        }
    }
    if let Some(bad) = checked_or_fail(call, &target) {
        return bad;
    }
    let shown = if call.dry_run() {
        target
    } else {
        if !store.save_target(&target) {
            return call.fail(
                EXIT_INTERNAL,
                "io_error",
                &tr!("brulion::cli", "The target could not be saved"),
                Object::new(),
            );
        }
        store.target(&target.id).unwrap_or(target)
    };
    let text = format!(
        "{}\n",
        tr!(
            "brulion::cli",
            "Added %1 (%2): %3",
            shown.name,
            shown.id,
            describe(&shown)
        )
    );
    call.ok(target_json(call, &shown), &text)
}

/// `publish set`.
pub(super) fn publish_set(call: &mut Call<'_>) -> CommandResult {
    let Some(mut store) = store_of(call) else {
        return call.failed();
    };
    let reference = call.str("target");
    let Some(mut target) = find_target(call, &store, &reference) else {
        return call.failed();
    };
    if call.has("name") {
        target.name = trimmed(&call.str("name")).to_owned();
    }
    apply_fields(call, &mut target);
    if call.error.is_some() {
        return call.failed();
    }
    if let Some(bad) = checked_or_fail(call, &target) {
        return bad;
    }
    let shown = if call.dry_run() {
        target
    } else {
        if !store.save_target(&target) {
            return call.fail(
                EXIT_INTERNAL,
                "io_error",
                &tr!("brulion::cli", "The target could not be saved"),
                Object::new(),
            );
        }
        store.target(&target.id).unwrap_or(target)
    };
    call.ok(target_json(call, &shown), "")
}

/// `publish remove`.
pub(super) fn publish_remove(call: &mut Call<'_>) -> CommandResult {
    let Some(mut store) = store_of(call) else {
        return call.failed();
    };
    let reference = call.str("target");
    let Some(target) = find_target(call, &store, &reference) else {
        return call.failed();
    };
    if !call.dry_run() {
        store.remove_target(&target.id);
        let app_data = call.ctx.app_data_dir();
        write_secret(&secret_file(&app_data, &target.id, "password"), "");
        write_secret(&secret_file(&app_data, &target.id, "share"), "");
        write_secret(&secret_file(&app_data, &target.id, "pages"), "");
    }
    let mut o = Object::new();
    o.insert("removed", target.id.as_str());
    o.insert("name", target.name.as_str());
    let text = format!(
        "{}\n",
        tr!(
            "brulion::cli",
            "Removed %1: what it published stays where it is (publish unpublish removes it)",
            target.name
        )
    );
    call.ok(o, &text)
}

/// `publish secret`.
pub(super) fn publish_secret(call: &mut Call<'_>) -> CommandResult {
    let Some(store) = store_of(call) else {
        return call.failed();
    };
    let reference = call.str("target");
    let Some(target) = find_target(call, &store, &reference) else {
        return call.failed();
    };
    if call.flag("share") && call.flag("pages") {
        return call.fail(
            EXIT_USAGE,
            "bad_argument",
            &tr!(
                "brulion::cli",
                "--share and --pages name different passwords: give one"
            ),
            Object::new(),
        );
    }
    let which = if call.flag("share") {
        "share"
    } else if call.flag("pages") {
        "pages"
    } else {
        "password"
    };
    let raw = call.text("password");
    let value = raw.trim_end_matches(['\n', '\r']);
    let file = secret_file(&call.ctx.app_data_dir(), &target.id, which);
    if !call.dry_run() && !write_secret(&file, value) {
        return call.fail(
            EXIT_INTERNAL,
            "io_error",
            &tr!("brulion::cli", "The secret could not be kept"),
            Object::new(),
        );
    }
    let mut o = Object::new();
    o.insert("target", target.id.as_str());
    o.insert("which", which);
    o.insert("set", !value.is_empty());
    let text = format!(
        "{}\n",
        if value.is_empty() {
            tr!("brulion::cli", "Forgot the secret of %1", target.name)
        } else {
            tr!("brulion::cli", "Kept the secret of %1", target.name)
        }
    );
    call.ok(o, &text)
}

/// The items named by `--page`, `--folder`, `--tag`, `--notebook`.
fn items_of(call: &mut Call<'_>) -> Vec<PublishItem> {
    let mut out = Vec::new();
    if call.has("page") {
        let reference = call.str("page");
        let Some(page) = call.page(&reference, true) else {
            return Vec::new();
        };
        out.push(PublishItem::new(ItemKind::Page, page.path));
    }
    if call.has("folder") {
        let raw = call.str("folder");
        let Some(folder) = call.vault_path(&raw) else {
            return Vec::new();
        };
        out.push(PublishItem::new(ItemKind::Folder, folder));
    }
    if call.has("tag") {
        out.push(PublishItem::new(ItemKind::Tag, call.str("tag")));
    }
    if call.flag("notebook") {
        out.push(PublishItem::new(ItemKind::Notebook, ""));
    }
    out
}

fn apply_options(call: &Call<'_>, scope: &mut PublishScope) {
    let on_off = |arg: &str, field: &mut bool| {
        if call.args.contains_key(arg) {
            *field = call.str(arg) == "on";
        }
    };
    on_off("linkedPages", &mut scope.linked_pages);
    on_off("onlyMarked", &mut scope.only_marked);
    on_off("extensionPages", &mut scope.extension_pages);
    on_off("aiConversations", &mut scope.ai_conversations);
}

fn publish_include_or_exclude(call: &mut Call<'_>, include: bool) -> CommandResult {
    let Some(mut store) = store_of(call) else {
        return call.failed();
    };
    let reference = call.str("target");
    let Some(mut target) = find_target(call, &store, &reference) else {
        return call.failed();
    };
    let items = items_of(call);
    if call.error.is_some() {
        return call.failed();
    }
    let mut changed = 0_i64;
    for item in items {
        if include {
            if target.scope.add(item) {
                changed += 1;
            }
        } else {
            let mut one = PublishScope::default();
            one.add(item.clone());
            let clean = one.items.into_iter().next().unwrap_or(item);
            let before = target.scope.items.len();
            target.scope.items.retain(|existing| existing != &clean);
            changed += int(before - target.scope.items.len());
        }
    }
    if include {
        apply_options(call, &mut target.scope);
    }
    if !call.dry_run() && !store.save_target(&target) {
        return call.fail(
            EXIT_INTERNAL,
            "io_error",
            &tr!("brulion::cli", "The target could not be saved"),
            Object::new(),
        );
    }
    let mut o = target_json(call, &target);
    o.insert("changed", changed);
    call.ok(o, "")
}

/// `publish include`.
pub(super) fn publish_include(call: &mut Call<'_>) -> CommandResult {
    publish_include_or_exclude(call, true)
}

/// `publish exclude`.
pub(super) fn publish_exclude(call: &mut Call<'_>) -> CommandResult {
    publish_include_or_exclude(call, false)
}

/// `QLocale::c().formattedDataSize(bytes, 1, QLocale::DataSizeTraditionalFormat)`.
fn human_size(bytes: i64) -> String {
    if bytes.unsigned_abs() < 1024 {
        return format!("{bytes} B");
    }
    const UNITS: [&str; 6] = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value.abs() >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

fn plan_json(report: &PublishReport, selection: &PublishSelection, site: &SiteBuild) -> Object {
    let files: Vec<Value> = report
        .plan
        .files
        .iter()
        .map(|f| {
            let mut o = Object::new();
            o.insert("path", f.path.as_str());
            o.insert("action", action_name(f.action));
            o.insert("size", f.size);
            if f.action == FileAction::Conflict {
                o.insert("deletion", f.deletion);
            }
            Value::Object(o)
        })
        .collect();
    let left_out: Vec<Value> = selection
        .left_out
        .iter()
        .map(|l| {
            let mut o = Object::new();
            o.insert("path", l.path.as_str());
            o.insert("reason", reason_name(l.reason));
            o.insert("reasonText", reason_text(l.reason));
            Value::Object(o)
        })
        .collect();
    let missing: Vec<Value> = selection
        .missing_items
        .iter()
        .map(|i| {
            let mut o = Object::new();
            o.insert("kind", item_kind_name(i.kind));
            o.insert("value", i.value.as_str());
            Value::Object(o)
        })
        .collect();
    let fragments: Vec<Value> = site
        .pages_with_fragments_removed
        .iter()
        .map(|p| Value::from(p.as_str()))
        .collect();
    let mut counts = Object::new();
    counts.insert("upload", int(report.plan.count(FileAction::Upload)));
    counts.insert("update", int(report.plan.count(FileAction::Update)));
    counts.insert("unchanged", int(report.plan.count(FileAction::Unchanged)));
    counts.insert("delete", int(report.plan.count(FileAction::Delete)));
    counts.insert("conflict", int(report.plan.count(FileAction::Conflict)));

    let mut o = Object::new();
    o.insert("files", files);
    o.insert("counts", counts);
    o.insert("remoteChecked", report.plan.remote_checked);
    o.insert("pages", int(site.pages));
    o.insert("attachments", int(site.attachments));
    o.insert("bytes", site.bytes);
    o.insert("leftOut", left_out);
    o.insert("missingItems", missing);
    o.insert("encryptedFragmentsRemoved", int(site.fragments_removed));
    o.insert("protected", site.protected_pages);
    o.insert("pagesWithFragmentsRemoved", fragments);
    o
}

fn plan_text(
    target: &PublishTarget,
    report: &PublishReport,
    selection: &PublishSelection,
    site: &SiteBuild,
    preview: bool,
) -> String {
    let mut out = if report.url.is_empty() {
        format!("{}\n", target.name)
    } else {
        format!("{} → {}\n", target.name, report.url)
    };
    if report.operation == "unpublish" {
        out.push_str(&tr!(
            "brulion::cli",
            "%1 removed, %2 kept (changed there since)",
            report.deleted,
            report.conflicts.len()
        ));
        out.push('\n');
        for f in &report.plan.files {
            let mark = if f.action == FileAction::Conflict {
                "! "
            } else {
                "- "
            };
            out.push_str(&format!("  {mark}{}\n", f.path));
        }
        return out;
    }
    let up = if preview {
        report.plan.count(FileAction::Upload)
    } else {
        report.uploaded
    };
    let changed = if preview {
        report.plan.count(FileAction::Update)
    } else {
        report.updated
    };
    let removed = if preview {
        report.plan.count(FileAction::Delete)
    } else {
        report.deleted
    };
    out.push_str(&tr!(
        "brulion::cli",
        "%1 page(s), %2 attachment(s), %3 · %4 new, %5 changed, %6 unchanged, %7 removed",
        site.pages,
        site.attachments,
        human_size(site.bytes),
        up,
        changed,
        report.plan.count(FileAction::Unchanged),
        removed
    ));
    out.push('\n');
    if !report.plan.remote_checked && preview {
        let err = error_text(&report.remote_error_code, &report.remote_error);
        out.push_str(&tr!(
            "brulion::cli",
            "The target was not checked (%1): the plan comes from the last publish.",
            err
        ));
        out.push('\n');
    }
    for f in &report.plan.files {
        if f.action == FileAction::Unchanged {
            continue;
        }
        let mark = match f.action {
            FileAction::Upload => "+",
            FileAction::Update => "~",
            FileAction::Delete => "-",
            FileAction::Conflict | FileAction::Unchanged => "!",
        };
        if f.action == FileAction::Conflict {
            out.push_str(&format!(
                "  {mark} {}  ({})\n",
                f.path,
                action_text(f.action, f.deletion)
            ));
        } else {
            out.push_str(&format!("  {mark} {}\n", f.path));
        }
    }
    if !selection.left_out.is_empty() {
        out.push_str(&tr!("brulion::cli", "Left out:"));
        out.push('\n');
        for l in &selection.left_out {
            out.push_str(&format!("  {}  ({})\n", l.path, reason_text(l.reason)));
        }
    }
    for (i, code) in report.warning_codes.iter().enumerate() {
        let detail = report.warning_details.get(i).map_or("", String::as_str);
        let note = warning_text(code, detail);
        out.push_str(&tr!("brulion::cli", "Note: %1", note));
        out.push('\n');
    }
    out
}

fn exit_for(code: &str) -> i32 {
    match code {
        "conflicts" | "not-fast-forward" => EXIT_CONFLICT,
        "not-found" | "nothing" => EXIT_NOT_FOUND,
        "network" | "timeout" | "auth" | "no-token" | "no-password" | "no-page-password"
        | "rate-limited" | "server" => EXIT_UNAVAILABLE,
        "no-push" | "forbidden" | "archived" => EXIT_REFUSED,
        _ => EXIT_INTERNAL,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Preview,
    Publish,
    Unpublish,
}

fn operate(call: &mut Call<'_>, mut operation: Operation) -> CommandResult {
    let Some(mut store) = store_of(call) else {
        return call.failed();
    };
    let reference = call.str("target");
    let Some(target) = find_target(call, &store, &reference) else {
        return call.failed();
    };
    let force = call.flag("force");
    if force && !call.ctx.globals.allow_destructive {
        return call.fail(
            EXIT_REFUSED,
            "destructive_refused",
            &tr!(
                "brulion::cli",
                "--force replaces files changed at the target: run it with --allow-destructive"
            ),
            Object::new(),
        );
    }
    if call.dry_run() && operation == Operation::Publish {
        operation = Operation::Preview;
    }
    let now = call.ctx.now().datetime;
    let pages_password = secret_of(call, &target, "pages");
    if operation != Operation::Unpublish && target.protect && pages_password.is_empty() {
        return call.fail(
            EXIT_UNAVAILABLE,
            "no_page_password",
            &error_text("no-page-password", ""),
            Object::new(),
        );
    }
    let notebook_name = paths::basename(call.ctx.vault_root()).to_owned();
    let (selection, mut input, unreadable) = {
        let Some((vault, index)) = parts(call) else {
            return call.failed();
        };
        let config = vault.config().clone();
        let selection = select_files(index, &config, &target.scope);
        let mut files = Vec::new();
        let mut unreadable = Vec::new();
        for path in files_to_read(&selection) {
            match vault.read_binary(&path) {
                Some(data) => files.push(FileEntry::new(path, data)),
                None => {
                    if path != ".brulion/config.json" {
                        unreadable.push(path);
                    }
                }
            }
        }
        let input = site_input_for(&target, files, &config, &notebook_name, Some(now));
        (selection, input, unreadable)
    };
    for p in &unreadable {
        let mut details = Object::new();
        details.insert("path", p.as_str());
        call.warn(
            "unreadable",
            &tr!("brulion::cli", "%1 could not be read and is left out", p),
            details,
        );
    }
    if operation != Operation::Unpublish && selection.pages.is_empty() {
        let mut details = Object::new();
        details.insert("leftOut", int(selection.left_out.len()));
        return call.fail(
            EXIT_NOT_FOUND,
            "nothing_to_publish",
            &error_text("nothing", ""),
            details,
        );
    }
    if input.protect {
        input.protection.password = pages_password;
    }
    let site = if operation == Operation::Unpublish {
        SiteBuild::default()
    } else {
        build_site(&input)
    };
    if !site.error_code.is_empty() {
        return call.fail(
            exit_for(&site.error_code),
            "publish_failed",
            &error_text(&site.error_code, ""),
            Object::new(),
        );
    }
    let manifest = store.manifest(&target.id);
    let queue: Rc<RefCell<VecDeque<Task>>> = Rc::new(RefCell::new(VecDeque::new()));
    let post_queue = Rc::clone(&queue);
    let post: Post = Rc::new(move |task| {
        post_queue.borrow_mut().push_back(task);
    });
    let clock: Arc<dyn Clock> = Arc::new(FixedNowClock {
        now,
        started: Instant::now(),
    });
    let publisher = Publisher::new(call.ctx.http_client(), post, clock);
    if call.ctx.globals.verbose {
        publisher.on_progress(|phase, done, total| {
            eprintln!("{phase} {done}/{total}");
        });
    }
    let report_cell: Rc<RefCell<Option<PublishReport>>> = Rc::new(RefCell::new(None));
    let slot = Rc::clone(&report_cell);
    let done = Box::new(move |r: PublishReport| {
        *slot.borrow_mut() = Some(r);
    });
    let credentials = credentials_of(call, &target);
    match operation {
        Operation::Preview => publisher.preview(&target, &site, &manifest, &credentials, done),
        Operation::Publish => {
            publisher.publish(&target, &site, &manifest, &credentials, force, done)
        }
        Operation::Unpublish => publisher.unpublish(&target, &manifest, &credentials, force, done),
    }
    loop {
        if report_cell.borrow().is_some() {
            break;
        }
        let mut progressed = false;
        loop {
            let next = queue.borrow_mut().pop_front();
            let Some(task) = next else {
                break;
            };
            progressed = true;
            task();
            if report_cell.borrow().is_some() {
                break;
            }
        }
        if report_cell.borrow().is_some() {
            break;
        }
        if call.ctx.step_http() {
            progressed = true;
        }
        if !progressed {
            break;
        }
    }
    let Some(report) = report_cell.borrow_mut().take() else {
        return call.fail(
            EXIT_UNAVAILABLE,
            "publish_failed",
            &error_text("network", ""),
            Object::new(),
        );
    };
    if operation != Operation::Preview {
        if report.manifest_changed {
            store.save_manifest(&target.id, &report.manifest);
        }
        let to_i32 = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
        let status = PublishStatus {
            at: Some(local_time(now)),
            operation: if operation == Operation::Unpublish {
                "unpublish"
            } else {
                "publish"
            }
            .to_owned(),
            ok: report.ok,
            url: report.url.clone(),
            pages: to_i32(site.pages),
            uploaded: to_i32(report.uploaded.saturating_add(report.updated)),
            deleted: to_i32(report.deleted),
            unchanged: to_i32(report.unchanged),
            conflicts: to_i32(report.conflicts.len()),
            commit: report.commit.clone(),
            error_code: report.error_code.clone(),
            error: report.error.clone(),
        };
        store.set_status(&target.id, &status);
    }
    for (i, code) in report.warning_codes.iter().enumerate() {
        let detail = report.warning_details.get(i).map_or("", String::as_str);
        call.warn(code, &warning_text(code, detail), Object::new());
    }
    if site.fragments_removed > 0 {
        call.warn(
            "encrypted_fragments_left_out",
            &tr!(
                "brulion::cli",
                "%1 encrypted fragment(s) were left out of the published pages",
                site.fragments_removed
            ),
            Object::new(),
        );
    }
    let mut o = plan_json(&report, &selection, &site);
    let mut target_obj = Object::new();
    target_obj.insert("id", target.id.as_str());
    target_obj.insert("name", target.name.as_str());
    target_obj.insert("kind", kind_name(target.kind));
    o.insert("target", target_obj);
    o.insert("operation", report.operation.as_str());
    o.insert("url", report.url.as_str());
    if !report.commit.is_empty() {
        o.insert("commit", report.commit.as_str());
        o.insert("commitUrl", report.commit_url.as_str());
    }
    if !report.remote_error_code.is_empty() {
        let mut remote_err = Object::new();
        remote_err.insert("code", report.remote_error_code.as_str());
        remote_err.insert(
            "message",
            error_text(&report.remote_error_code, &report.remote_error),
        );
        o.insert("remoteError", remote_err);
    }
    if operation != Operation::Preview {
        let mut done_obj = Object::new();
        done_obj.insert("uploaded", int(report.uploaded));
        done_obj.insert("updated", int(report.updated));
        done_obj.insert("deleted", int(report.deleted));
        done_obj.insert("unchanged", int(report.unchanged));
        o.insert("done", done_obj);
    }
    let failures: Vec<Value> = report
        .failures
        .iter()
        .map(|f| {
            let mut item = Object::new();
            item.insert("path", f.path.as_str());
            item.insert("code", f.code.as_str());
            item.insert("message", f.message.as_str());
            Value::Object(item)
        })
        .collect();
    if !failures.is_empty() {
        o.insert("failures", failures);
    }
    if !report.ok {
        o.insert("errorCode", report.error_code.as_str());
        let code = if report.error_code == "conflicts" {
            "conflicts"
        } else {
            "publish_failed"
        };
        return call.fail(
            exit_for(&report.error_code),
            code,
            &error_text(&report.error_code, &report.error),
            o,
        );
    }
    let text = plan_text(
        &target,
        &report,
        &selection,
        &site,
        operation == Operation::Preview,
    );
    call.ok(o, &text)
}

/// `publish preview`.
pub(super) fn publish_preview(call: &mut Call<'_>) -> CommandResult {
    operate(call, Operation::Preview)
}

/// `publish run`.
pub(super) fn publish_run(call: &mut Call<'_>) -> CommandResult {
    operate(call, Operation::Publish)
}

/// `publish unpublish`.
pub(super) fn publish_unpublish(call: &mut Call<'_>) -> CommandResult {
    operate(call, Operation::Unpublish)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_sizes_match_traditional_units() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 kB");
        assert_eq!(human_size(1536), "1.5 kB");
        assert_eq!(human_size(1024 * 1024), "1.0 MB");
    }

    #[test]
    fn exit_codes_for_publish_errors() {
        assert_eq!(exit_for("conflicts"), EXIT_CONFLICT);
        assert_eq!(exit_for("not-fast-forward"), EXIT_CONFLICT);
        assert_eq!(exit_for("nothing"), EXIT_NOT_FOUND);
        assert_eq!(exit_for("no-page-password"), EXIT_UNAVAILABLE);
        assert_eq!(exit_for("network"), EXIT_UNAVAILABLE);
        assert_eq!(exit_for("no-push"), EXIT_REFUSED);
        assert_eq!(exit_for("io"), EXIT_INTERNAL);
    }
}
