//! Android home-screen widgets bridge backed by the pure-Rust `brulion-app-widgets` crate.
//!
//! Produces byte-exact v1 snapshot JSON for Android `WidgetSnapshot.kt` / `WidgetStore.kt`
//! (`TasksWidget`, `CalendarWidget`, `NotesWidget`) and drains queued quick-add actions
//! (`WidgetInbox.kt`) and checked-off task keys (`DoneQueue.kt`) into the open vault.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use brulion_app_widgets::{
    CAPTURE_DAYS, IndexPlanningHost, PageRef, SNAPSHOT_VERSION, SnapshotOptions, build_snapshot,
    capture_days, empty_snapshot, locked_snapshot, snapshot_to_json_compact, widget_action_block,
    widget_action_failed_message, widget_actions, widget_actions_added_message,
};
use brulion_dates::{Now, UiLocale};
use brulion_index::VaultIndex;
use brulion_markdown::{TaskStatus, VaultConfig, parse_note, set_task_status};
use brulion_notebook::journals::{append_block, journal_file_for, new_journal_text};
use brulion_qtjson::{Value, parse as parse_qtjson};
use brulion_vault::util::decode_utf8;
use brulion_vault::{ChangeSource, Vault, WriteOutcome};
use jiff::civil::{DateTime, Weekday};
use jiff::tz::TimeZone;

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

/// The text of the note at `path` for an edit: `Ok(None)` when nothing is there, `Err` when what
/// is there cannot be read or is not UTF-8 — such a file is never to be written.
/// [`Vault::read_text`] tells neither apart: it decodes lossily (a Windows-1250 note would be
/// written back with U+FFFD) and gives `None` for an unreadable file as for a missing one.
fn read_for_edit(vault: &mut Vault, path: &str) -> Result<Option<String>, ()> {
    let Some(bytes) = vault.read_binary(path) else {
        return match vault.fs().metadata(&vault.absolute_path(path)) {
            None => Ok(None),
            Some(_) => Err(()),
        };
    };
    match std::str::from_utf8(&bytes) {
        Ok(_) => Ok(Some(decode_utf8(&bytes))),
        Err(_) => Err(()),
    }
}

/// Writes `after` over `before` (or creates the note), unless the file changed meanwhile.
fn write_note(
    vault: &mut Vault,
    index: &mut VaultIndex,
    path: &str,
    after: &str,
    before: &str,
) -> bool {
    let written = vault.write_text_if_unchanged(path, after, before, ChangeSource::User)
        == WriteOutcome::Written;
    if written {
        index.update(path, after);
    }
    written
}

/// Whether an open task starts on `line` (0-based) of the note.
fn is_open_task(path: &str, text: &str, line: usize) -> bool {
    parse_note(path, text, &VaultConfig::default(), &TimeZone::UTC)
        .tasks
        .iter()
        .any(|t| t.line == line && !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled))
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
            // Whether the journal took the entries: not when it cannot be read as UTF-8 or
            // written. They are then all reported back.
            let mut saved = false;
            if let Ok(existing) = read_for_edit(vault, &journal_path) {
                let before =
                    existing.unwrap_or_else(|| new_journal_text(vault, today, &now_ctx, locale));
                let mut current = before.clone();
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
                    current = append_block(&current, &block);
                    applied += 1;
                }
                saved = applied == 0 || write_note(vault, index, &journal_path, &current, &before);
            }
            if !saved {
                applied = 0;
                failed = actions.len();
                failed_ids = actions.iter().map(|a| a.id.clone()).collect();
                first_failed_text = actions.first().map(|a| a.text.clone());
            } else if applied > 0 {
                modified_paths.push(journal_path);
            }
        }
    }

    // 2. Apply checked-off tasks from `DoneQueue.kt` (`path:line`, the line 0-based as in the
    // snapshot). A key given twice counts once, and a note's lines go from the last one up:
    // completing a recurring task inserts its next occurrence above it.
    let mut done = BTreeMap::new();
    for raw_key in &params.done_keys {
        let Some((path, line)) = raw_key.trim().rsplit_once(':') else {
            continue;
        };
        let Ok(line) = line.parse::<usize>() else {
            continue;
        };
        if !path.is_empty() {
            done.insert((path, Reverse(line)), raw_key);
        }
    }
    for ((path, Reverse(line)), raw_key) in done {
        let text = match read_for_edit(vault, path) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(()) => {
                failed += 1;
                failed_ids.push(raw_key.clone());
                continue;
            }
        };
        if !is_open_task(path, &text, line) {
            continue;
        }
        let next = set_task_status(&text, line, TaskStatus::Done, now.date());
        if next == text {
            continue;
        }
        if write_note(vault, index, path, &next, &text) {
            done_toggled += 1;
            if !modified_paths.iter().any(|p| p == path) {
                modified_paths.push(path.to_owned());
            }
        } else {
            failed += 1;
            failed_ids.push(raw_key.clone());
        }
    }

    let message = if applied > 0 {
        widget_actions_added_message(applied as i32)
    } else if let Some(failed_text) = first_failed_text {
        widget_action_failed_message(&failed_text)
    } else if done_toggled > 0 && failed == 0 {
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
                done_keys: vec![format!("{journal_rel}:0")],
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

    /// "- [ ] Żółw ąćęłńóśźż" and a second line, in Windows-1250 (not UTF-8).
    const CP1250_JOURNAL: &[u8] =
        b"- [ ] \xAF\xF3\xB3w \xB9\xE6\xEA\xB3\xF1\xF3\x9C\x9F\xBF\r\n- notatka\r\n";

    const QUICK_ADD: &str = r#"[
        {"id":"a1","kind":"task","text":"Zadzwonić do Zośki","date":"2026-12-10"},
        {"id":"a2","kind":"note","text":"Żółta notatka"}
    ]"#;

    fn mem_vault() -> Vault {
        let mut vault = Vault::new(
            "/vault",
            "test",
            Arc::new(MemFs::new()),
            Arc::new(brulion_vault::SystemClock),
        );
        vault.open().expect("open vault");
        vault
    }

    fn apply(
        vault: &mut Vault,
        actions_json: &str,
        done_keys: &[String],
    ) -> WidgetsApplyInboxResult {
        let mut index = VaultIndex::new(brulion_markdown::VaultConfig::default());
        apply_widget_inbox(
            vault,
            &mut index,
            date(2026, 12, 10).at(9, 30, 0, 0),
            UiLanguage::Pl,
            &WidgetsApplyInboxParams {
                actions_json: actions_json.into(),
                done_keys: done_keys.to_vec(),
            },
        )
        .expect("apply inbox")
    }

    /// The `line` the widget snapshot publishes for the open task whose text contains `text`.
    fn snapshot_line(vault: &mut Vault, index: &mut VaultIndex, text: &str) -> u64 {
        let snap = build_widget_snapshot(
            Some(vault),
            Some(index),
            "Test",
            &HashSet::new(),
            false,
            &AppSettingsSnapshot::default(),
            date(2026, 12, 10).at(9, 30, 0, 0),
            &WidgetsSnapshotParams::default(),
        );
        let json: serde_json::Value = serde_json::from_str(&snap.snapshot_json).expect("snapshot");
        json["tasks"]
            .as_array()
            .expect("tasks")
            .iter()
            .find(|t| t["text"].as_str().is_some_and(|s| s.contains(text)))
            .and_then(|t| t["line"].as_u64())
            .unwrap_or_else(|| panic!("no task {text} in {}", snap.snapshot_json))
    }

    #[test]
    fn non_utf8_journal_is_left_alone_and_every_entry_reported_failed() {
        let mut vault = mem_vault();
        let journal = journal_file_for(&mut vault, date(2026, 12, 10));
        assert!(vault.write_binary(&journal, CP1250_JOURNAL, ChangeSource::User));

        let result = apply(&mut vault, QUICK_ADD, &[]);

        assert_eq!(
            vault.read_binary(&journal).expect("journal"),
            CP1250_JOURNAL,
            "the CP1250 journal must stay byte-identical"
        );
        assert_eq!(result.applied, 0);
        assert_eq!(result.failed, 2);
        assert_eq!(result.failed_ids, ["a1", "a2"]);
        assert!(
            result.message.contains("Zadzwonić do Zośki"),
            "{}",
            result.message
        );
        assert!(result.modified_paths.is_empty());
    }

    #[test]
    fn done_key_on_a_non_utf8_note_is_reported_failed_without_writing() {
        let mut vault = mem_vault();
        assert!(vault.write_binary("Notatki/Żółw.md", CP1250_JOURNAL, ChangeSource::User));
        let key = "Notatki/Żółw.md:0".to_owned();

        let result = apply(&mut vault, "[]", std::slice::from_ref(&key));

        assert_eq!(
            vault.read_binary("Notatki/Żółw.md").expect("note"),
            CP1250_JOURNAL
        );
        assert_eq!(result.done_toggled, 0);
        assert_eq!(result.failed, 1);
        assert_eq!(result.failed_ids, [key]);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_journal_is_not_replaced_by_the_template() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::path::PathBuf;

        /// Restores the file's permissions and removes the folders, also after a failed assert.
        struct Notebook {
            scratch: PathBuf,
            journal: PathBuf,
        }
        impl Drop for Notebook {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.journal, fs::Permissions::from_mode(0o644));
                let _ = fs::remove_dir_all(&self.scratch);
            }
        }

        let scratch =
            std::env::temp_dir().join(format!("brulion-widget-unreadable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        fs::create_dir_all(scratch.join("notes")).expect("folder");
        let scratch = fs::canonicalize(&scratch).expect("canonical folder");
        let root = scratch.join("notes");
        let mut vault = Vault::new(
            root.to_str().expect("UTF-8 path"),
            scratch.join("data").to_str().expect("UTF-8 path"),
            Arc::new(brulion_vault::StdFs::new()),
            Arc::new(brulion_vault::SystemClock),
        );
        vault.open().expect("open vault");
        let journal = journal_file_for(&mut vault, date(2026, 12, 10));
        let body = "- [ ] Ważne zadanie żółw\n";
        assert!(vault.write_text(&journal, body, ChangeSource::User));
        let guard = Notebook {
            journal: root.join(&journal),
            scratch,
        };
        // 0o000: nothing allowed. 0o200: unreadable yet writable, so a write would succeed.
        for mode in [0o000, 0o200] {
            fs::set_permissions(&guard.journal, fs::Permissions::from_mode(mode)).expect("chmod");
            if fs::read(&guard.journal).is_ok() {
                return; // root reads anything: nothing to check
            }

            let result = apply(&mut vault, QUICK_ADD, &[]);

            fs::set_permissions(&guard.journal, fs::Permissions::from_mode(0o644)).expect("chmod");
            assert_eq!(
                fs::read(&guard.journal).expect("journal"),
                body.as_bytes(),
                "mode {mode:o}"
            );
            assert_eq!(result.applied, 0, "mode {mode:o}");
            assert_eq!(result.failed, 2, "mode {mode:o}");
            assert_eq!(result.failed_ids, ["a1", "a2"], "mode {mode:o}");
        }
    }

    #[test]
    fn snapshot_line_of_the_second_task_checks_off_only_that_task() {
        let mut vault = mem_vault();
        let body = "---\ntyp: lista\n---\n- [ ] Pierwsze zadanie ąę 📅 2026-12-10\n- [ ] Drugie zadanie żółw 📅 2026-12-10\n";
        assert!(vault.write_text("Notatki/Żółw.md", body, ChangeSource::User));
        let mut index = VaultIndex::new(brulion_markdown::VaultConfig::default());
        index.update("Notatki/Żółw.md", body);
        let line = snapshot_line(&mut vault, &mut index, "Drugie zadanie");

        let result = apply(&mut vault, "[]", &[format!("Notatki/Żółw.md:{line}")]);

        assert_eq!(result.done_toggled, 1);
        assert_eq!(
            vault.read_text("Notatki/Żółw.md").expect("note"),
            "---\ntyp: lista\n---\n- [ ] Pierwsze zadanie ąę 📅 2026-12-10\n- [x] Drugie zadanie żółw 📅 2026-12-10 ✅ 2026-12-10\n"
        );
    }

    #[test]
    fn crlf_and_bom_survive_quick_add_and_check_off() {
        let mut vault = mem_vault();
        let journal = journal_file_for(&mut vault, date(2026, 12, 10));
        assert!(vault.write_binary(
            &journal,
            "\u{feff}- [ ] Żółw\r\n- koniec\r\n".as_bytes(),
            ChangeSource::User
        ));

        let result = apply(
            &mut vault,
            r#"[{"id":"n","kind":"note","text":"Gęś"}]"#,
            &[format!("{journal}:0")],
        );

        assert_eq!((result.applied, result.done_toggled), (1, 1));
        assert_eq!(
            String::from_utf8(vault.read_binary(&journal).expect("journal")).expect("UTF-8"),
            "\u{feff}- [x] Żółw ✅ 2026-12-10\r\n- koniec\r\n- Gęś\r\n"
        );
    }

    #[test]
    fn checking_off_recurring_tasks_keeps_their_next_occurrence() {
        let mut vault = mem_vault();
        assert!(vault.write_text(
            "Dom.md",
            "- [ ] Śmieci 🔁 every week 📅 2026-12-10\n- [ ] Kwiaty 🔁 every week 📅 2026-12-10\n",
            ChangeSource::User
        ));

        // The same key twice must not complete the next occurrence as well.
        let keys = ["Dom.md:0", "Dom.md:1", "Dom.md:0"].map(str::to_owned);
        let result = apply(&mut vault, "[]", &keys);

        assert_eq!(result.done_toggled, 2);
        assert_eq!(
            vault.read_text("Dom.md").expect("note"),
            "- [ ] Śmieci 🔁 every week 📅 2026-12-17\n\
             - [x] Śmieci 🔁 every week 📅 2026-12-10 ✅ 2026-12-10\n\
             - [ ] Kwiaty 🔁 every week 📅 2026-12-17\n\
             - [x] Kwiaty 🔁 every week 📅 2026-12-10 ✅ 2026-12-10\n"
        );
    }
}
