//! Sync conflict commands: `conflict list` and `conflict resolve <id> --choice local|remote|both|merged`.
//! Matches `brulion-app-shell/src/workspace_tools.rs` and `conflict_host.rs`.

use brulion_comments::{Comment, parse_comment, serialize_comment};
use brulion_markdown::{join_versions, merge_note_versions, parse_frontmatter};
use brulion_qtjson::{Object, Value, parse as parse_qt_json};
use brulion_sync::conflicts::parse_brulion_conflict;
use brulion_sync::diff::{DIFF_BUDGET, diff_comm};
use brulion_sync::merge::{MergeHunk, merge_json3, merge3};
use brulion_sync::syncengine::is_sync_text_path;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::config::{
    COMMENTS_FOLDER, VAULT_CONFIG_PATH, is_chat_data_file, is_comment_path,
};
use brulion_vault::{ChangeSource, FileStat, Vault};

use crate::commands::common::int;
use crate::commands::pages::iso_of;
use crate::context::Call;
use crate::notes::trimmed;
use crate::output::unified_diff;
use crate::types::{CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_USAGE};

const MAX_PREVIEW_CHARS: usize = 500;

#[derive(Debug, Clone)]
struct ConflictDescriptor {
    conflict_path: String,
    original_path: String,
    stamped_time: Option<String>,
}

fn is_comment_file_path(path: &str) -> bool {
    path != COMMENTS_FOLDER && is_comment_path(path)
}

fn conflict_candidate_files(vault: &mut Vault) -> Vec<FileStat> {
    let mut files = vault.files();
    files.extend(
        vault
            .notebook_data_files()
            .into_iter()
            .filter(|f| !f.is_dir && is_comment_file_path(&f.path)),
    );
    files.extend(vault.settings_conflict_files());
    files.extend(vault.chat_data_files().into_iter().filter(|f| !f.is_dir));
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

fn parse_conflict_copy(path: &str) -> Option<ConflictDescriptor> {
    if let Some(sc) = paths::parse_syncthing_conflict(path) {
        return Some(ConflictDescriptor {
            conflict_path: path.to_owned(),
            original_path: sc.original,
            stamped_time: Some(sc.time),
        });
    }
    if let Some(bc) = parse_brulion_conflict(path) {
        return Some(ConflictDescriptor {
            conflict_path: path.to_owned(),
            original_path: bc.original,
            stamped_time: Some(bc.time),
        });
    }

    let base = paths::basename(path);
    let lower = base.to_ascii_lowercase();
    let dir = paths::dirname(path);

    for marker in [".sync-conflict-", ".conflict-"] {
        if let Some(at) = lower.rfind(marker) {
            let head = &base[..at];
            let tail = &base[at + marker.len()..];
            if head.is_empty() {
                continue;
            }
            let ext = tail.rfind('.').map_or("", |dot| &tail[dot..]);
            return Some(ConflictDescriptor {
                conflict_path: path.to_owned(),
                original_path: paths::join(dir, &format!("{head}{ext}")),
                stamped_time: None,
            });
        }
    }

    if let Some(at) = lower.rfind(".conflict.") {
        let head = &base[..at];
        let tail = &base[at + ".conflict.".len()..];
        if !head.is_empty() && !tail.is_empty() {
            let ext = match tail.rfind('.') {
                Some(dot) => tail[dot..].to_owned(),
                None => format!(".{tail}"),
            };
            return Some(ConflictDescriptor {
                conflict_path: path.to_owned(),
                original_path: paths::join(dir, &format!("{head}{ext}")),
                stamped_time: None,
            });
        }
    }

    None
}

fn count_conflicts(vault: &mut Vault) -> usize {
    conflict_candidate_files(vault)
        .iter()
        .filter(|f| parse_conflict_copy(&f.path).is_some())
        .count()
}

fn find_base_snapshot(vault: &Vault, original_path: &str, conflict_mtime: i64) -> Option<String> {
    let history = vault.history()?;
    let entries = history.list(original_path);
    let candidate = entries
        .iter()
        .find(|entry| conflict_mtime <= 0 || entry.time_ms <= conflict_mtime)
        .or_else(|| entries.last())?;
    history.read(&candidate.id)
}

fn truncate_preview(text: &str) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(MAX_PREVIEW_CHARS).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn strings_array(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| Value::from(s.as_str())).collect())
}

fn build_hunks_json(base: Option<&str>, local: &str, remote: &str) -> Vec<Value> {
    if let Some(base_text) = base {
        let merged = merge3(base_text, local, remote);
        if merged
            .hunks
            .iter()
            .any(|h| matches!(h, MergeHunk::Conflict { .. }))
        {
            return merged
                .hunks
                .into_iter()
                .map(|hunk| {
                    let mut o = Object::new();
                    match hunk {
                        MergeHunk::Ok(lines) => {
                            o.insert("kind", "ok");
                            o.insert("lines", strings_array(&lines));
                        }
                        MergeHunk::Conflict {
                            base,
                            local,
                            remote,
                        } => {
                            o.insert("kind", "conflict");
                            o.insert("base", strings_array(&base));
                            o.insert("local", strings_array(&local));
                            o.insert("remote", strings_array(&remote));
                        }
                    }
                    Value::Object(o)
                })
                .collect();
        }
    }

    let local_lines: Vec<String> = local.lines().map(String::from).collect();
    let remote_lines: Vec<String> = remote.lines().map(String::from).collect();
    let parts = diff_comm(&local_lines, &remote_lines, DIFF_BUDGET);
    let mut out = Vec::new();
    for part in parts {
        if part.common {
            if !part.common_lines.is_empty() {
                let mut o = Object::new();
                o.insert("kind", "ok");
                o.insert("lines", strings_array(&part.common_lines));
                out.push(Value::Object(o));
            }
        } else if !part.a.is_empty() || !part.b.is_empty() {
            let mut o = Object::new();
            o.insert("kind", "conflict");
            o.insert("local", strings_array(&part.a));
            o.insert("remote", strings_array(&part.b));
            out.push(Value::Object(o));
        }
    }
    out
}

fn conflict_kind(desc: &ConflictDescriptor) -> &'static str {
    if is_comment_file_path(&desc.original_path) {
        "comment"
    } else if desc.original_path == VAULT_CONFIG_PATH {
        "config"
    } else if is_sync_text_path(&desc.conflict_path) {
        "text"
    } else {
        "binary"
    }
}

/// A file two versions of which are never put together as text, line by line or one after the
/// other: a drawing, a canvas, an agents' thread (the app's Sync center merges those by what is
/// in them).
fn is_one_document(path: &str, local: &str, remote: &str) -> bool {
    let name = path.to_ascii_lowercase();
    [".svg", ".canvas", ".excalidraw", ".excalidraw.md"]
        .iter()
        .any(|ext| name.ends_with(ext))
        || is_chat_data_file(path)
        || [local, remote].iter().any(|text| {
            parse_frontmatter(text)
                .data
                .contains_key("excalidraw-plugin")
        })
}

/// Both texts of a file in one, when no 3-way merge gave one: a note under one frontmatter with
/// the properties of both, any other text one after the other.
fn keep_both(path: &str, local: &str, remote: &str) -> String {
    if paths::is_markdown(path) {
        merge_note_versions(local, remote)
    } else {
        join_versions(local, remote)
    }
}

fn merge_comment_field(base: Option<&str>, local: &str, remote: &str) -> String {
    if local == remote {
        return local.to_owned();
    }
    if let Some(b) = base {
        if local == b {
            return remote.to_owned();
        }
        if remote == b {
            return local.to_owned();
        }
    }
    if !local.is_empty() {
        local.to_owned()
    } else {
        remote.to_owned()
    }
}

fn merge_comment_body(base: Option<&str>, local: &str, remote: &str) -> String {
    let lt = local.trim();
    let rt = remote.trim();
    if lt == rt {
        return local.to_owned();
    }
    if lt.is_empty() {
        return remote.to_owned();
    }
    if rt.is_empty() {
        return local.to_owned();
    }
    if let Some(b) = base {
        let bt = b.trim();
        if lt == bt {
            return remote.to_owned();
        }
        if rt == bt {
            return local.to_owned();
        }
        let merged = merge3(b, local, remote);
        if merged.clean {
            return merged.text;
        }
    }
    join_versions(
        local.trim_end_matches(['\r', '\n']),
        remote.trim_end_matches(['\r', '\n']),
    )
}

fn merge_comment_versions(
    original_path: &str,
    base: Option<&str>,
    local: &str,
    remote: &str,
) -> String {
    let comment_id = paths::strip_markdown_extension(paths::basename(original_path));
    match (
        parse_comment(comment_id, local),
        parse_comment(comment_id, remote),
    ) {
        (Some(lc), Some(rc)) => {
            let eff_base = base.filter(|b| b.trim() != local.trim() && b.trim() != remote.trim());
            let base_parsed = eff_base.and_then(|b| parse_comment(comment_id, b));
            let bref = base_parsed.as_ref();
            let (created, created_offset) =
                if (lc.created, lc.created_offset) == (rc.created, rc.created_offset) {
                    (lc.created, lc.created_offset)
                } else if let Some(b) = bref {
                    if (lc.created, lc.created_offset) == (b.created, b.created_offset) {
                        (rc.created, rc.created_offset)
                    } else {
                        (lc.created, lc.created_offset)
                    }
                } else if lc.created.is_some() {
                    (lc.created, lc.created_offset)
                } else {
                    (rc.created, rc.created_offset)
                };
            let resolved = if lc.resolved == rc.resolved {
                lc.resolved
            } else if let Some(b) = bref {
                if lc.resolved == b.resolved {
                    rc.resolved
                } else {
                    lc.resolved
                }
            } else {
                lc.resolved || rc.resolved
            };
            let merged = Comment {
                id: comment_id.to_owned(),
                note: merge_comment_field(bref.map(|b| b.note.as_str()), &lc.note, &rc.note),
                block: merge_comment_field(bref.map(|b| b.block.as_str()), &lc.block, &rc.block),
                author: merge_comment_field(
                    bref.map(|b| b.author.as_str()),
                    &lc.author,
                    &rc.author,
                ),
                created,
                created_offset,
                reply_to: merge_comment_field(
                    bref.map(|b| b.reply_to.as_str()),
                    &lc.reply_to,
                    &rc.reply_to,
                ),
                resolved,
                text: merge_comment_body(bref.map(|b| b.text.as_str()), &lc.text, &rc.text),
            };
            serialize_comment(&merged, local)
        }
        (Some(mut lc), None) => {
            if !remote.trim().is_empty() && remote.trim() != lc.text.trim() {
                lc.text = join_versions(
                    lc.text.trim_end_matches(['\r', '\n']),
                    remote.trim_end_matches(['\r', '\n']),
                );
            }
            serialize_comment(&lc, local)
        }
        (None, Some(mut rc)) => {
            if !local.trim().is_empty() && local.trim() != rc.text.trim() {
                rc.text = join_versions(
                    local.trim_end_matches(['\r', '\n']),
                    rc.text.trim_end_matches(['\r', '\n']),
                );
            }
            serialize_comment(&rc, remote)
        }
        (None, None) => join_versions(local, remote),
    }
}

fn write_unthrottled(vault: &mut Vault, write: impl FnOnce(&mut Vault) -> bool) -> bool {
    let history = vault.history().cloned();
    let policy = history.as_ref().map(|h| {
        let p = h.policy();
        let mut immediate = p;
        immediate.throttle_seconds = 0;
        h.set_policy(immediate);
        p
    });
    let ok = write(vault);
    if let (Some(h), Some(policy)) = (history, policy) {
        h.set_policy(policy);
    }
    ok
}

fn is_valid_json_object(text: &str) -> bool {
    let stripped = text.strip_prefix('\u{feff}').unwrap_or(text);
    matches!(parse_qt_json(stripped.as_bytes()), Ok(Value::Object(_)))
}

/// `conflict list [--content]`.
pub(super) fn conflict_list(call: &mut Call<'_>) -> CommandResult {
    let include_content = call.flag("content");
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let files = conflict_candidate_files(vault);

    let mut out = Vec::new();
    let mut text = String::new();

    for stat in files {
        let Some(desc) = parse_conflict_copy(&stat.path) else {
            continue;
        };
        let kind = conflict_kind(&desc);
        let original_exists = vault.exists(&desc.original_path);
        let local_mtime = vault.stat(&desc.original_path).map_or(0, |s| s.mtime);
        let local_modified = iso_of(local_mtime);
        let remote_modified = if stat.mtime > 0 {
            iso_of(stat.mtime)
        } else {
            desc.stamped_time.clone().unwrap_or_default()
        };

        let mut o = Object::new();
        o.insert("id", desc.conflict_path.as_str());
        o.insert("path", desc.original_path.as_str());
        o.insert("originalExists", original_exists);
        o.insert("kind", kind);
        o.insert("localModified", local_modified.as_str());
        o.insert("remoteModified", remote_modified.as_str());

        if kind != "binary" {
            let local_text = vault.read_text(&desc.original_path).unwrap_or_default();
            let remote_text = vault.read_text(&desc.conflict_path).unwrap_or_default();
            let base = find_base_snapshot(vault, &desc.original_path, stat.mtime);
            o.insert("localPreview", truncate_preview(&local_text));
            o.insert("remotePreview", truncate_preview(&remote_text));
            o.insert("hasBase", base.is_some());
            o.insert(
                "hunks",
                build_hunks_json(base.as_deref(), &local_text, &remote_text),
            );
            if include_content {
                o.insert("localContent", local_text.as_str());
                o.insert("remoteContent", remote_text.as_str());
                if let Some(base_text) = &base {
                    o.insert("baseContent", base_text.as_str());
                }
            }
        }

        text.push_str(&format!(
            "{}  (original: {})\n",
            desc.conflict_path, desc.original_path
        ));
        out.push(Value::Object(o));
    }

    if out.is_empty() {
        text = format!("{}\n", tr!("brulion::cli", "No conflicts"));
    }

    let mut res = Object::new();
    res.insert("total", int(out.len()));
    res.insert("conflicts", out);
    call.ok(res, &text)
}

/// `conflict resolve <id> --choice local|remote|both|merged [--content T | --stdin]`.
pub(super) fn conflict_resolve(call: &mut Call<'_>) -> CommandResult {
    let raw_id = trimmed(&call.str("id")).to_owned();
    if raw_id.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "id_required",
            &tr!("brulion::cli", "Which conflict? (conflict list shows them)"),
            Object::new(),
        );
    }
    let choice = call.str("choice");
    let has_content = call.has("content") || call.ctx.globals.stdin_text;
    let merged_input = if has_content {
        Some(call.text("content"))
    } else {
        None
    };
    if choice == "merged" && merged_input.is_none() {
        return call.fail(
            EXIT_USAGE,
            "content_required",
            &tr!(
                "brulion::cli",
                "--choice merged requires --content or --stdin"
            ),
            Object::new(),
        );
    }

    let dry = call.dry_run();
    let want_diff = call.ctx.globals.diff;
    let norm_id = paths::normalize(&raw_id);

    let (desc, conflict_mtime) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let found = conflict_candidate_files(nb.vault())
            .into_iter()
            .find_map(|stat| {
                let d = parse_conflict_copy(&stat.path)?;
                if d.conflict_path == raw_id || d.conflict_path == norm_id {
                    Some((d, stat.mtime))
                } else {
                    None
                }
            });
        match found {
            Some(pair) => pair,
            None => {
                let mut details = Object::new();
                details.insert("id", raw_id.as_str());
                return call.fail(
                    EXIT_NOT_FOUND,
                    "conflict_not_found",
                    &tr!("brulion::cli", "No conflict %1", raw_id),
                    details,
                );
            }
        }
    };

    let kind = conflict_kind(&desc);
    if kind == "binary" {
        if choice == "both" || choice == "merged" {
            return call.fail(
                EXIT_USAGE,
                "binary_conflict",
                &tr!(
                    "brulion::cli",
                    "A binary file cannot be merged as text: choose --choice local or --choice remote"
                ),
                Object::new(),
            );
        }
        if dry {
            let remaining = {
                let Some(nb) = call.nb() else {
                    return call.failed();
                };
                count_conflicts(nb.vault()).saturating_sub(1)
            };
            let mut o = Object::new();
            o.insert("id", desc.conflict_path.as_str());
            o.insert("path", desc.original_path.as_str());
            o.insert("choice", choice.as_str());
            o.insert("resolved", true);
            o.insert("dryRun", true);
            o.insert("trashCopy", desc.conflict_path.as_str());
            o.insert("changed", choice == "remote");
            o.insert("remaining", int(remaining));
            return call.ok(o, &format!("{}\n", desc.original_path));
        }
        if !call.lock() {
            return call.failed();
        }
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let changed = if choice == "remote" {
            let Some(bytes) = vault.read_binary(&desc.conflict_path) else {
                return call.fail(
                    EXIT_INTERNAL,
                    "read_failed",
                    &tr!("brulion::cli", "Could not read %1", desc.conflict_path),
                    Object::new(),
                );
            };
            let same = vault.read_binary(&desc.original_path).as_deref() == Some(bytes.as_slice());
            if !same
                && !write_unthrottled(vault, |v| {
                    v.write_binary(&desc.original_path, &bytes, ChangeSource::User)
                })
            {
                return call.fail(
                    EXIT_INTERNAL,
                    "write_failed",
                    &tr!("brulion::cli", "Could not write %1", desc.original_path),
                    Object::new(),
                );
            }
            !same
        } else {
            false
        };
        if !vault.remove(&desc.conflict_path, ChangeSource::User) {
            return call.fail(
                EXIT_INTERNAL,
                "remove_failed",
                &tr!(
                    "brulion::cli",
                    "Could not move conflict copy %1 to trash",
                    desc.conflict_path
                ),
                Object::new(),
            );
        }
        let remaining = count_conflicts(vault);
        let mut o = Object::new();
        o.insert("id", desc.conflict_path.as_str());
        o.insert("path", desc.original_path.as_str());
        o.insert("choice", choice.as_str());
        o.insert("resolved", true);
        o.insert("trashCopy", desc.conflict_path.as_str());
        o.insert("changed", changed);
        o.insert("remaining", int(remaining));
        return call.ok(o, &format!("{}\n", desc.original_path));
    }

    // Textual conflict (Markdown note, shared comment, or .brulion/config.json).
    // A version that is not UTF-8 reads with U+FFFD in place of its letters: it is never written
    // back like that — taken over byte for byte (`--choice remote`) or not joined with the other.
    let (local_foreign, remote_foreign) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let mut foreign = |path: &str| {
            vault
                .read_binary(path)
                .filter(|bytes| std::str::from_utf8(bytes).is_err())
        };
        (
            foreign(&desc.original_path).is_some(),
            foreign(&desc.conflict_path),
        )
    };
    if choice == "both" && (local_foreign || remote_foreign.is_some()) {
        return call.fail(
            EXIT_CONFLICT,
            "not_utf8",
            &tr!(
                "brulion::cli",
                "One of the two versions is not UTF-8 text and cannot be joined with the other: choose --choice local or --choice remote"
            ),
            Object::new(),
        );
    }
    let (local_text, remote_text, base) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let local = vault.read_text(&desc.original_path).unwrap_or_default();
        let Some(remote) = vault.read_text(&desc.conflict_path) else {
            return call.fail(
                EXIT_INTERNAL,
                "read_failed",
                &tr!("brulion::cli", "Could not read %1", desc.conflict_path),
                Object::new(),
            );
        };
        let base = find_base_snapshot(vault, &desc.original_path, conflict_mtime);
        (local, remote, base)
    };

    let target_text: Option<String> = match choice.as_str() {
        "local" => None,
        "remote" => Some(remote_text.clone()),
        "merged" => {
            let text = merged_input.unwrap_or_default();
            if kind == "config" && !is_valid_json_object(&text) {
                return call.fail(
                    EXIT_USAGE,
                    "invalid_json",
                    &tr!(
                        "brulion::cli",
                        "Merged content for .brulion/config.json must be a valid JSON object"
                    ),
                    Object::new(),
                );
            }
            Some(text)
        }
        "both" => match kind {
            "comment" => Some(merge_comment_versions(
                &desc.original_path,
                base.as_deref(),
                &local_text,
                &remote_text,
            )),
            "config" => {
                let base_str = base.as_deref().unwrap_or("{}");
                let Some(merged) = merge_json3(base_str, &local_text, &remote_text) else {
                    return call.fail(
                        EXIT_CONFLICT,
                        "cannot_merge_auto",
                        &tr!(
                            "brulion::cli",
                            "Both config versions changed the same key to different values: choose local, remote, or merged"
                        ),
                        Object::new(),
                    );
                };
                Some(merged)
            }
            _ => {
                if local_text == remote_text {
                    None
                } else if is_one_document(&desc.original_path, &local_text, &remote_text) {
                    return call.fail(
                        EXIT_CONFLICT,
                        "cannot_merge_auto",
                        &tr!(
                            "brulion::cli",
                            "Two versions of %1 cannot stand in one file: choose local or remote, or merge them in the app's Sync center",
                            desc.original_path
                        ),
                        Object::new(),
                    );
                } else {
                    let clean = base
                        .as_deref()
                        .map(|b| merge3(b, &local_text, &remote_text))
                        .filter(|m| m.clean);
                    Some(clean.map_or_else(
                        || keep_both(&desc.original_path, &local_text, &remote_text),
                        |m| m.text,
                    ))
                }
            }
        },
        _ => {
            return call.fail(
                EXIT_USAGE,
                "bad_choice",
                &tr!("brulion::cli", "Unknown choice: %1", choice),
                Object::new(),
            );
        }
    };

    let after_text = target_text.as_deref().unwrap_or(&local_text);
    let raw = remote_foreign.filter(|_| choice == "remote");
    let changed = raw.is_some() || after_text != local_text;
    let diff = unified_diff(&local_text, after_text, &desc.original_path, "");

    if dry {
        let remaining = {
            let Some(nb) = call.nb() else {
                return call.failed();
            };
            count_conflicts(nb.vault()).saturating_sub(1)
        };
        let mut o = Object::new();
        o.insert("id", desc.conflict_path.as_str());
        o.insert("path", desc.original_path.as_str());
        o.insert("choice", choice.as_str());
        o.insert("resolved", true);
        o.insert("dryRun", true);
        o.insert("trashCopy", desc.conflict_path.as_str());
        o.insert("changed", changed);
        o.insert("diff", diff.as_str());
        o.insert("remaining", int(remaining));
        return call.ok(o, &format!("{}\n", desc.original_path));
    }

    if !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    if changed
        && !write_unthrottled(vault, |v| match &raw {
            Some(bytes) => v.write_binary(&desc.original_path, bytes, ChangeSource::User),
            None => v.write_text(&desc.original_path, after_text, ChangeSource::User),
        })
    {
        return call.fail(
            EXIT_INTERNAL,
            "write_failed",
            &tr!("brulion::cli", "Could not write %1", desc.original_path),
            Object::new(),
        );
    }
    if !vault.remove(&desc.conflict_path, ChangeSource::User) {
        return call.fail(
            EXIT_INTERNAL,
            "remove_failed",
            &tr!(
                "brulion::cli",
                "Could not move conflict copy %1 to trash",
                desc.conflict_path
            ),
            Object::new(),
        );
    }
    let remaining = count_conflicts(vault);

    let mut o = Object::new();
    o.insert("id", desc.conflict_path.as_str());
    o.insert("path", desc.original_path.as_str());
    o.insert("choice", choice.as_str());
    o.insert("resolved", true);
    o.insert("trashCopy", desc.conflict_path.as_str());
    o.insert("changed", changed);
    o.insert("remaining", int(remaining));
    if want_diff {
        o.insert("diff", diff.as_str());
    }
    call.ok(o, &format!("{}\n", desc.original_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_syncthing_and_brulion_conflict_names_with_polish_chars() {
        let sc = parse_conflict_copy("Projekty/Żółw.sync-conflict-20261014-103000-ABCDEFG.md")
            .expect("syncthing conflict");
        assert_eq!(sc.original_path, "Projekty/Żółw.md");

        let bc = parse_conflict_copy("Projekty/Żółw.conflict-Telefon-20261014-103000.md")
            .expect("brulion conflict");
        assert_eq!(bc.original_path, "Projekty/Żółw.md");

        assert!(parse_conflict_copy("Projekty/Żółw.md").is_none());
    }

    #[test]
    fn keep_both_joins_texts_and_a_drawing_a_canvas_or_a_thread_is_one_document() {
        let remote = "---\na: 1\n---\nZdalna\n";
        assert_eq!(
            keep_both("Żółw.md", "Lokalna\n", remote),
            "---\na: 1\n---\nLokalna\n\n---\n\nZdalna\n"
        );
        assert_eq!(
            keep_both("lista.txt", "Lokalna\n", remote),
            "Lokalna\n\n---\n\n---\na: 1\n---\nZdalna\n",
            "a text file has no frontmatter"
        );
        assert!(!is_one_document("Żółw.md", "Lokalna\n", remote));
        assert!(!is_one_document("lista.txt", "Lokalna\n", remote));
        for path in [
            "Tablica.canvas",
            "Szkic.SVG",
            "Szkic.excalidraw.md",
            ".brulion/chats/t1.json",
        ] {
            assert!(is_one_document(path, "{}", "{ }"), "{path}");
        }
        let drawing = "---\nexcalidraw-plugin: parsed\n---\n";
        assert!(is_one_document("Szkic.md", drawing, "tekst\n"));
        assert!(is_one_document("Szkic.md", "tekst\n", drawing));
    }
}
