//! Android home-screen widgets bridge backed by the pure-Rust `brulion-app-widgets` crate.
//!
//! Produces byte-exact v1 snapshot JSON for Android `WidgetSnapshot.kt` / `WidgetStore.kt`
//! (`TasksWidget`, `CalendarWidget`, `NotesWidget`) and drains queued quick-add actions
//! (`WidgetInbox.kt`) and checked-off task keys (`DoneQueue.kt`) into the open vault.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use brulion_app_widgets::{
    CAPTURE_DAYS, IndexPlanningHost, PageRef, SNAPSHOT_VERSION, SnapshotOptions, build_snapshot,
    capture_days, empty_snapshot, locked_snapshot, snapshot_to_json_compact, widget_action_block,
    widget_action_failed_message, widget_actions, widget_actions_added_message,
};
use brulion_dates::{Now, UiLocale};
use brulion_index::VaultIndex;
use brulion_notebook::journals::{journal_file_for, new_journal_text};
use brulion_qtjson::{Value, parse as parse_qtjson};
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::{DateTime, Weekday};

use crate::protocol::{
    AppSettingsSnapshot, RpcError, UiLanguage, WidgetsApplyInboxParams, WidgetsApplyInboxResult,
    WidgetsSnapshotParams, WidgetsSnapshotResult,
};

fn locale_code(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

fn ui_locale(lang: UiLanguage) -> UiLocale {
    match lang {
        UiLanguage::Pl => UiLocale::Polish,
        UiLanguage::En => UiLocale::English,
        UiLanguage::De => UiLocale::German,
    }
}

fn weekday_from_iso(iso: u8) -> Weekday {
    match iso {
        2 => Weekday::Tuesday,
        3 => Weekday::Wednesday,
        4 => Weekday::Thursday,
        5 => Weekday::Friday,
        6 => Weekday::Saturday,
        7 => Weekday::Sunday,
        _ => Weekday::Monday,
    }
}

fn built_stamp(now: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
    )
}

pub fn normalize_android_share_mode(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "newnote" | "new_note" | "new-note" | "newpage" | "new_page" | "new-page" => {
            "newNote".into()
        }
        _ => "journal".into(),
    }
}

pub fn normalize_android_bg_minutes(minutes: i32) -> i32 {
    const ALLOWED: [i32; 5] = [15, 30, 60, 180, 360];
    ALLOWED
        .iter()
        .copied()
        .min_by_key(|&candidate| (candidate - minutes).abs())
        .unwrap_or(30)
}

fn page_title_for(index: &VaultIndex, path: &str) -> String {
    if let Some(note) = index.note(path)
        && !note.title.is_empty()
    {
        return note.title.clone();
    }
    path.rsplit('/')
        .next()
        .unwrap_or(path)
        .trim_end_matches(".md")
        .trim_end_matches(".mdenc")
        .to_owned()
}

/// Builds a v1 home-screen widget snapshot using `brulion-app-widgets`.
///
/// Uses `std::mem::replace` to lend `index` to `IndexPlanningHost` safely with zero copying
/// and restores it unconditionally before returning.
#[allow(clippy::too_many_arguments)]
pub fn build_widget_snapshot(
    vault: Option<&mut Vault>,
    index: Option<&mut VaultIndex>,
    vault_name: &str,
    favorites: &HashSet<String>,
    is_locked: bool,
    settings: &AppSettingsSnapshot,
    now: DateTime,
    params: &WidgetsSnapshotParams,
) -> WidgetsSnapshotResult {
    let effective_locked = is_locked || params.locked.unwrap_or(false);
    let stamp = built_stamp(now);
    let lang = locale_code(settings.language);
    let locale = ui_locale(settings.language);

    let (Some(vault), Some(index_ref)) = (vault, index) else {
        let base = empty_snapshot(now, lang);
        let obj = if effective_locked {
            locked_snapshot(&base)
        } else {
            base
        };
        let snapshot_json = snapshot_to_json_compact(&obj);
        return WidgetsSnapshotResult {
            snapshot_json,
            version: SNAPSHOT_VERSION,
            built_at: stamp,
            locked: effective_locked,
            task_count: 0,
            overdue_count: 0,
            today_count: 0,
            calendar_day_count: 0,
            favorites_count: 0,
            recent_count: 0,
        };
    };

    let files = vault.files();
    let mut note_files: Vec<_> = files
        .into_iter()
        .filter(|f| !f.is_dir && (f.path.ends_with(".md") || f.path.ends_with(".mdenc")))
        .collect();

    let fav_refs: Vec<PageRef> = note_files
        .iter()
        .filter(|f| favorites.contains(&f.path))
        .map(|f| PageRef {
            path: f.path.clone(),
            title: page_title_for(index_ref, &f.path),
        })
        .collect();

    note_files.sort_by_key(|a| std::cmp::Reverse(a.mtime));
    let recent_refs: Vec<PageRef> = note_files
        .into_iter()
        .take(10)
        .map(|f| PageRef {
            path: f.path.clone(),
            title: page_title_for(index_ref, &f.path),
        })
        .collect();

    let now_ctx = Now::floating(now);
    let mut options = SnapshotOptions::new(now);
    options.locale = lang.to_owned();
    options.week_start = weekday_from_iso(vault.config().week_starts_on);
    options.vault_id = vault.root_path().to_owned();
    options.vault_name = vault_name.to_owned();
    options.vault_root = vault.root_path().to_owned();
    options.favorites = fav_refs;
    options.recent = recent_refs;
    options.capture_days = capture_days(vault, now.date(), CAPTURE_DAYS, &now_ctx, locale);
    options.reminders = settings.reminders_enabled;

    let owned_index = std::mem::replace(
        index_ref,
        VaultIndex::new(brulion_markdown::VaultConfig::default()),
    );
    let shared_index = Rc::new(RefCell::new(owned_index));
    let host = Rc::new(IndexPlanningHost::new(Rc::clone(&shared_index), now));
    let raw_snapshot = build_snapshot(host, &options);
    // Restore the borrowed VaultIndex cleanly before returning.
    if let Ok(cell) = Rc::try_unwrap(shared_index) {
        *index_ref = cell.into_inner();
    }

    let snapshot_obj = if effective_locked {
        locked_snapshot(&raw_snapshot)
    } else {
        raw_snapshot
    };

    let task_count = snapshot_obj.value("tasks").as_array().map_or(0, Vec::len);
    let counts = snapshot_obj.value("taskCounts").as_object();
    let overdue_count = counts.map_or(0, |c| c.value("overdue").to_int_or(0));
    let today_count = counts.map_or(0, |c| c.value("today").to_int_or(0));
    let calendar_day_count = snapshot_obj
        .value("calendar")
        .as_object()
        .and_then(|c| c.value("days").as_object())
        .map_or(0, |d| d.len());
    let notes_obj = snapshot_obj.value("notes").as_object();
    let favorites_count = notes_obj
        .and_then(|n| n.value("favorites").as_array())
        .map_or(0, Vec::len);
    let recent_count = notes_obj
        .and_then(|n| n.value("recent").as_array())
        .map_or(0, Vec::len);
    let snapshot_json = snapshot_to_json_compact(&snapshot_obj);

    WidgetsSnapshotResult {
        snapshot_json,
        version: SNAPSHOT_VERSION,
        built_at: stamp,
        locked: effective_locked,
        task_count,
        overdue_count,
        today_count,
        calendar_day_count,
        favorites_count,
        recent_count,
    }
}

/// Drains queued quick-add actions (`WidgetInbox.kt`) and checked-off tasks (`DoneQueue.kt`)
/// into the open vault, reindexing every modified file.
pub fn apply_widget_inbox(
    vault: &mut Vault,
    index: &mut VaultIndex,
    now: DateTime,
    language: UiLanguage,
    params: &WidgetsApplyInboxParams,
) -> Result<WidgetsApplyInboxResult, RpcError> {
    let mut applied = 0usize;
    let mut failed = 0usize;
    let mut done_toggled = 0usize;
    let mut modified_paths: Vec<String> = Vec::new();
    let mut failed_ids: Vec<String> = Vec::new();
    let mut first_failed_text: Option<String> = None;

    // 1. Apply queued quick-add entries (`WidgetInbox.kt` JSON array).
    let trimmed = params.actions_json.trim();
    if !trimmed.is_empty() {
        let parsed = parse_qtjson(trimmed.as_bytes()).map_err(|e| {
            RpcError::invalid_params(format!("Invalid widget actions JSON: {}", e.error_string()))
        })?;
        let arr: &[Value] = match &parsed {
            Value::Array(items) => items.as_slice(),
            Value::Object(obj) => obj
                .value("actions")
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(&[]),
            _ => &[],
        };
        let actions = widget_actions(arr);
        if !actions.is_empty() {
            let today = now.date();
            let now_ctx = Now::floating(now);
            let locale = ui_locale(language);
            let journal_path = journal_file_for(vault, today);
            let mut current = vault
                .read_text(&journal_path)
                .unwrap_or_else(|| new_journal_text(vault, today, &now_ctx, locale));
            let mut appended_any = false;
            for action in &actions {
                let block = widget_action_block(action);
                if block.is_empty() {
                    failed += 1;
                    failed_ids.push(action.id.clone());
                    if first_failed_text.is_none() {
                        first_failed_text = Some(action.text.clone());
                    }
                    continue;
                }
                if !current.is_empty() && !current.ends_with('\n') {
                    current.push('\n');
                }
                current.push_str(&block);
                current.push('\n');
                applied += 1;
                appended_any = true;
            }
            if appended_any {
                if vault.write_text(&journal_path, &current, ChangeSource::User) {
                    index.update(&journal_path, &current);
                    modified_paths.push(journal_path);
                } else {
                    failed += applied;
                    applied = 0;
                    for action in &actions {
                        if !failed_ids.contains(&action.id) {
                            failed_ids.push(action.id.clone());
                        }
                    }
                    first_failed_text = actions.first().map(|a| a.text.clone());
                }
            }
        }
    }

    // 2. Apply checked-off tasks from `DoneQueue.kt` (`path:line`).
    for raw_key in &params.done_keys {
        let key = raw_key.trim();
        let Some((path, line_str)) = key.rsplit_once(':') else {
            continue;
        };
        let Ok(line_no) = line_str.parse::<usize>() else {
            continue;
        };
        if path.is_empty() {
            continue;
        }
        let Some(text) = vault.read_text(path) else {
            continue;
        };
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let idx = line_no.saturating_sub(1);
        if idx >= lines.len() {
            continue;
        }
        let original = lines[idx].clone();
        let updated = mark_task_line_done(&original);
        if updated != original {
            lines[idx] = updated;
            let mut next = lines.join("\n");
            if text.ends_with('\n') {
                next.push('\n');
            }
            if vault.write_text(path, &next, ChangeSource::User) {
                index.update(path, &next);
                done_toggled += 1;
                if !modified_paths.iter().any(|p| p == path) {
                    modified_paths.push(path.to_owned());
                }
            }
        }
    }

    let message = if applied > 0 {
        widget_actions_added_message(applied as i32)
    } else if let Some(failed_text) = first_failed_text {
        widget_action_failed_message(&failed_text)
    } else if done_toggled > 0 {
        format!("{done_toggled} task(s) completed from widget.")
    } else {
        String::new()
    };

    Ok(WidgetsApplyInboxResult {
        applied,
        failed,
        done_toggled,
        message,
        modified_paths,
        failed_ids,
    })
}

fn mark_task_line_done(line: &str) -> String {
    for open_marker in ["- [ ] ", "- [/] ", "- [>] ", "- [?] ", "* [ ] "] {
        if let Some(pos) = line.find(open_marker) {
            let mut out = String::with_capacity(line.len());
            out.push_str(&line[..pos]);
            if open_marker.starts_with('*') {
                out.push_str("* [x] ");
            } else {
                out.push_str("- [x] ");
            }
            out.push_str(&line[pos + open_marker.len()..]);
            return out;
        }
    }
    line.to_owned()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_vault::MemFs;
    use jiff::civil::date;

    use super::*;

    #[test]
    fn widget_snapshot_and_inbox_roundtrip_via_brulion_app_widgets() {
        let fs = Arc::new(MemFs::new());
        let mut vault = Vault::new("/vault", "test", fs, Arc::new(brulion_vault::SystemClock));
        vault.open().expect("open vault");
        let journal_rel = journal_file_for(&mut vault, date(2026, 12, 10));
        let initial_body = "- [ ] Buy milk 📅 2026-12-10\n- Plain note\n";
        assert!(vault.write_text(&journal_rel, initial_body, ChangeSource::User));
        let mut index = VaultIndex::new(brulion_markdown::VaultConfig::default());
        index.update(&journal_rel, initial_body);

        let now = date(2026, 12, 10).at(9, 30, 0, 0);
        let settings = AppSettingsSnapshot::default();
        let favs = HashSet::from([journal_rel.clone()]);

        let snap = build_widget_snapshot(
            Some(&mut vault),
            Some(&mut index),
            "Test Vault",
            &favs,
            false,
            &settings,
            now,
            &WidgetsSnapshotParams::default(),
        );
        assert_eq!(snap.version, 1);
        assert!(!snap.locked);
        assert!(snap.task_count >= 1);
        assert!(snap.snapshot_json.contains("Buy milk"));
        assert!(snap.snapshot_json.contains("\"capture\""));

        // Locked snapshot scrubs private tasks/notes.
        let locked = build_widget_snapshot(
            Some(&mut vault),
            Some(&mut index),
            "Test Vault",
            &favs,
            true,
            &settings,
            now,
            &WidgetsSnapshotParams::default(),
        );
        assert!(locked.locked);
        assert_eq!(locked.task_count, 0);
        assert!(!locked.snapshot_json.contains("Buy milk"));

        // Apply inbox quick-add + done toggle.
        let inbox = apply_widget_inbox(
            &mut vault,
            &mut index,
            now,
            UiLanguage::En,
            &WidgetsApplyInboxParams {
                actions_json: r#"[{"id":"a1","kind":"task","text":"Call dentist","date":"2026-12-10","time":"14:00","alarm":true}]"#.into(),
                done_keys: vec![format!("{journal_rel}:1")],
            },
        )
        .expect("apply inbox");
        assert_eq!(inbox.applied, 1);
        assert_eq!(inbox.done_toggled, 1);
        let updated = vault.read_text(&journal_rel).expect("read journal");
        assert!(updated.contains("- [x] Buy milk"));
        assert!(updated.contains("Call dentist"));
        assert!(updated.contains("⏰! 2026-12-10 14:00"));
    }
}
