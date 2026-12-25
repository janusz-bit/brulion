//! Android home-screen widgets bridge backed by the pure-Rust `brulion-app-widgets` crate.
//!
//! Produces byte-exact v1 snapshot JSON for Android `WidgetSnapshot.kt` / `WidgetStore.kt`
//! (`TasksWidget`, `CalendarWidget`, `NotesWidget`) and drains queued quick-add actions
//! (`WidgetInbox.kt`) and checked-off tasks (`DoneQueue.kt`) into the open vault.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use brulion_app_widgets::{
    CAPTURE_DAYS, IndexPlanningHost, PageRef, SNAPSHOT_VERSION, SnapshotOptions, WidgetAction,
    build_snapshot, capture_days, empty_snapshot, locked_snapshot, snapshot_task_text,
    snapshot_to_json_compact, widget_action_block, widget_action_failed_message, widget_actions,
    widget_actions_added_message,
};
use brulion_dates::{Now, UiLocale};
use brulion_index::VaultIndex;
use brulion_markdown::{TaskStatus, VaultConfig, parse_note, set_task_status};
use brulion_notebook::{DayNote, append_block, day_note};
use brulion_qtjson::{Value, parse as parse_qtjson};
use brulion_vault::util::decode_utf8;
use brulion_vault::{ChangeSource, Vault, WriteOutcome};
use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;

use crate::open_notes::OpenNotes;
use crate::planning::PlanningContext;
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

/// A task to check off in one note: where the widget's snapshot had it and its text there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct DoneTask<'a> {
    line: usize,
    /// Empty when unknown (a bare `path:line` key): then whatever open task is on `line`.
    title: &'a str,
}

/// What a [`DoneTask`] turned out to be in the note as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoneTarget {
    /// The open task on this line (0-based).
    Open(usize),
    /// Nothing to do: the task is completed or cancelled already.
    Closed,
    /// No such task in the note.
    Missing,
}

/// Finds each of `wanted` in the note, which may have changed since the snapshot. A task is the
/// open one on its line when the text agrees; otherwise the nearest open one with that text that
/// no other entry stands for. An entry never falls back to a task with another text.
fn locate_done_tasks(path: &str, text: &str, wanted: &[DoneTask<'_>]) -> Vec<DoneTarget> {
    struct Found {
        line: usize,
        text: String,
        open: bool,
    }
    let tasks: Vec<Found> = parse_note(path, text, &VaultConfig::default(), &TimeZone::UTC)
        .tasks
        .iter()
        .map(|t| Found {
            line: t.line,
            text: snapshot_task_text(&t.text),
            open: !matches!(t.status, TaskStatus::Done | TaskStatus::Cancelled),
        })
        .collect();
    // The tasks each entry may stand for.
    let candidates: Vec<Vec<&Found>> = wanted
        .iter()
        .map(|w| {
            let names = title_forms(w.title);
            tasks
                .iter()
                .filter(|t| {
                    if names.is_empty() {
                        t.line == w.line
                    } else {
                        names.contains(&t.text)
                    }
                })
                .collect()
        })
        .collect();
    let on_its_line = |w: &DoneTask<'_>, candidates: &[&Found]| {
        candidates.iter().any(|t| t.open && t.line == w.line)
    };
    // Entries whose line still holds their task come first: one that has to search takes none
    // of those tasks.
    let mut taken: HashSet<usize> = wanted
        .iter()
        .zip(&candidates)
        .filter(|(w, candidates)| on_its_line(w, candidates))
        .map(|(w, _)| w.line)
        .collect();
    wanted
        .iter()
        .zip(&candidates)
        .map(|(w, candidates)| {
            if on_its_line(w, candidates) {
                return DoneTarget::Open(w.line);
            }
            let nearest = candidates
                .iter()
                .filter(|t| t.open && !taken.contains(&t.line))
                .min_by_key(|t| t.line.abs_diff(w.line));
            if let Some(task) = nearest {
                taken.insert(task.line);
                DoneTarget::Open(task.line)
            } else if candidates.iter().any(|t| !t.open) {
                DoneTarget::Closed
            } else {
                DoneTarget::Missing
            }
        })
        .collect()
}

/// The texts a task titled `title` in the widget may have in the note: the title itself, and —
/// for a task quick-added over the home screen, which the widget shows as it was typed
/// (`QuickAdd.optimisticTask`) — what is left of it once its Markdown and dates are read.
fn title_forms(title: &str) -> Vec<String> {
    let title = title.trim();
    if title.is_empty() {
        return Vec::new();
    }
    let typed = format!("- [ ] {title}\n");
    let mut forms = vec![title.to_owned()];
    if let Some(task) = parse_note("", &typed, &VaultConfig::default(), &TimeZone::UTC)
        .tasks
        .first()
    {
        forms.push(snapshot_task_text(&task.text));
    }
    forms
}

/// Checks the tasks `wanted` of the note at `path` off, in one write; the second value is how
/// many were completed. Every entry is told apart: `true` when it is settled.
fn check_off_tasks(
    vault: &mut Vault,
    index: &mut VaultIndex,
    now: DateTime,
    path: &str,
    wanted: &[DoneTask<'_>],
) -> (Vec<bool>, usize) {
    let Ok(Some(before)) = read_for_edit(vault, path) else {
        return (vec![false; wanted.len()], 0);
    };
    let targets = locate_done_tasks(path, &before, wanted);
    // From the last line up: completing a recurring task inserts its next occurrence above it.
    let lines: BTreeSet<usize> = targets
        .iter()
        .filter_map(|t| match t {
            DoneTarget::Open(line) => Some(*line),
            _ => None,
        })
        .collect();
    let mut after = before.clone();
    let mut completed = HashSet::new();
    for &line in lines.iter().rev() {
        let next = set_task_status(&after, line, TaskStatus::Done, now.date());
        if next != after {
            after = next;
            completed.insert(line);
        }
    }
    if !completed.is_empty() && !write_note(vault, index, path, &after, &before) {
        completed.clear();
    }
    let settled = targets
        .iter()
        .map(|t| match t {
            DoneTarget::Open(line) => completed.contains(line),
            DoneTarget::Closed => true,
            DoneTarget::Missing => false,
        })
        .collect();
    (settled, completed.len())
}

/// The day an entry was taken down on (`added`: "YYYY-MM-DDTHH:mm"). Another program wrote it: `None`
/// when it holds no day.
fn day_added(action: &WidgetAction) -> Option<Date> {
    action.added.split(['T', ' ']).next()?.parse().ok()
}

/// Drains queued quick-add actions (`WidgetInbox.kt`) and checked-off tasks (`DoneQueue.kt`)
/// into the open vault, reindexing every modified file. The device keeps every entry queued until
/// it is named in `applied_ids`. An entry goes into today's page, or into that of the day it was taken
/// down on when that one is encrypted.
pub fn apply_widget_inbox(
    notes: &mut OpenNotes<'_>,
    ctx: &PlanningContext,
    params: &WidgetsApplyInboxParams,
) -> Result<WidgetsApplyInboxResult, RpcError> {
    let now = ctx.now_local;
    if let Some(wanted) = params.vault.as_deref()
        && wanted.trim_end_matches('/') != notes.vault.root_path().trim_end_matches('/')
    {
        return Err(RpcError::invalid_params(
            "The widget entries belong to another notebook than the open one",
        ));
    }
    let mut applied = 0usize;
    let mut failed = 0usize;
    let mut done_toggled = 0usize;
    let mut modified_paths: Vec<String> = Vec::new();
    let mut applied_ids: Vec<String> = Vec::new();
    let mut failed_ids: Vec<String> = Vec::new();
    let mut first_failed_text: Option<String> = None;
    let mut locked_messages: Vec<String> = Vec::new();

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
            let mut by_day: BTreeMap<Date, Vec<(&WidgetAction, String)>> = BTreeMap::new();
            let mut fail = |action: &WidgetAction| {
                failed += 1;
                failed_ids.push(action.id.clone());
                first_failed_text.get_or_insert_with(|| action.text.clone());
            };
            // An entry of a day whose page is encrypted waits for that page, also after midnight: the
            // next day's may be a plain one. Every other entry is for today.
            let today = now.date();
            let mut is_encrypted = HashMap::new();
            for action in &actions {
                let block = widget_action_block(action);
                if block.is_empty() {
                    fail(action);
                    continue;
                }
                let waits_for = day_added(action).filter(|&day| {
                    day != today
                        && *is_encrypted.entry(day).or_insert_with(|| {
                            matches!(day_note(notes.vault, day), DayNote::Encrypted(_))
                        })
                });
                let day = waits_for.unwrap_or(today);
                by_day.entry(day).or_default().push((action, block));
            }
            for (day, entries) in by_day {
                let saved = notes.change_day(day, ctx, |_, existing| {
                    let text = entries
                        .iter()
                        .fold(existing.to_owned(), |text, (_, block)| {
                            append_block(&text, block)
                        });
                    Ok((text, ()))
                });
                match saved {
                    Ok(page) => {
                        modified_paths.push(page.path);
                        applied += entries.len();
                        applied_ids.extend(entries.iter().map(|(action, _)| action.id.clone()));
                    }
                    // The day did not take its entries (its page is encrypted and locked, cannot
                    // be read as UTF-8 or written): they are all reported back.
                    Err(error) => {
                        entries.iter().for_each(|(action, _)| fail(action));
                        if error.code == "note_locked" {
                            locked_messages.push(error.message);
                        }
                    }
                }
            }
        }
    }

    // 2. Check tasks off (`DoneQueue.kt`), note by note. An entry given twice counts once.
    let mut done: BTreeMap<&str, Vec<(DoneTask<'_>, Vec<&str>)>> = BTreeMap::new();
    let items = params
        .done_items
        .iter()
        .map(|i| (i.id.as_str(), i.path.as_str(), i.line, i.title.trim()));
    let keys = params.done_keys.iter().filter_map(|key| {
        let (path, line) = key.trim().rsplit_once(':')?;
        Some((key.as_str(), path, line.parse().ok()?, ""))
    });
    for (id, path, line, title) in items.chain(keys) {
        let task = DoneTask { line, title };
        let of_note = done.entry(path).or_default();
        match of_note.iter_mut().find(|(t, _)| *t == task) {
            Some((_, ids)) if ids.contains(&id) => {}
            Some((_, ids)) => ids.push(id),
            None => of_note.push((task, vec![id])),
        }
    }
    for (path, entries) in done {
        let wanted: Vec<DoneTask<'_>> = entries.iter().map(|(task, _)| *task).collect();
        let (settled, completed) = check_off_tasks(notes.vault, notes.index, now, path, &wanted);
        done_toggled += completed;
        if completed > 0 && !modified_paths.iter().any(|p| p == path) {
            modified_paths.push(path.to_owned());
        }
        for ((_, ids), settled) in entries.iter().zip(settled) {
            let ids = ids.iter().map(|id| (*id).to_owned());
            if settled {
                applied_ids.extend(ids);
            } else {
                failed += 1;
                failed_ids.extend(ids);
            }
        }
    }

    let locked_message = (!locked_messages.is_empty()).then(|| locked_messages.join(" "));
    let message = if applied > 0 {
        widget_actions_added_message(applied as i32)
    } else if let Some(message) = &locked_message {
        message.clone()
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
        applied_ids,
        failed_ids,
        locked_message,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_vault::MemFs;
    use jiff::civil::date;

    use super::*;
    use crate::open_notes::tests::with_notes;
    use crate::protocol::WidgetDoneItem;

    #[test]
    fn widget_snapshot_and_inbox_roundtrip_via_brulion_app_widgets() {
        let fs = Arc::new(MemFs::new());
        let mut vault = Vault::new("/vault", "test", fs, Arc::new(brulion_vault::SystemClock));
        vault.open().expect("open vault");
        let journal_rel = day_note(&mut vault, date(2026, 12, 10))
            .to_open()
            .to_owned();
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
        let inbox = apply_at(
            &mut vault,
            &mut index,
            now,
            UiLanguage::En,
            &WidgetsApplyInboxParams {
                actions_json: r#"[{"id":"a1","kind":"task","text":"Call dentist","date":"2026-12-10","time":"14:00","alarm":true}]"#.into(),
                done_keys: vec![format!("{journal_rel}:0")],
                ..Default::default()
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

    fn apply_at(
        vault: &mut Vault,
        index: &mut VaultIndex,
        now_local: DateTime,
        language: UiLanguage,
        params: &WidgetsApplyInboxParams,
    ) -> Result<WidgetsApplyInboxResult, RpcError> {
        let ctx = PlanningContext {
            now_local,
            tz: TimeZone::UTC,
            language,
            waiting_agents_count: 0,
        };
        with_notes(vault, index, language, |notes| {
            apply_widget_inbox(notes, &ctx, params)
        })
    }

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
        apply_at(
            vault,
            &mut index,
            date(2026, 12, 10).at(9, 30, 0, 0),
            UiLanguage::Pl,
            &WidgetsApplyInboxParams {
                actions_json: actions_json.into(),
                done_keys: done_keys.to_vec(),
                ..Default::default()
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
        let journal = day_note(&mut vault, date(2026, 12, 10))
            .to_open()
            .to_owned();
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
        let journal = day_note(&mut vault, date(2026, 12, 10))
            .to_open()
            .to_owned();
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
        let journal = day_note(&mut vault, date(2026, 12, 10))
            .to_open()
            .to_owned();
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

    fn done(id: &str, path: &str, line: usize, title: &str) -> WidgetDoneItem {
        WidgetDoneItem {
            id: id.into(),
            path: path.into(),
            line,
            title: title.into(),
        }
    }

    fn check_off(vault: &mut Vault, items: &[WidgetDoneItem]) -> WidgetsApplyInboxResult {
        let mut index = VaultIndex::new(brulion_markdown::VaultConfig::default());
        apply_at(
            vault,
            &mut index,
            date(2026, 12, 10).at(9, 30, 0, 0),
            UiLanguage::Pl,
            &WidgetsApplyInboxParams {
                done_items: items.to_vec(),
                ..Default::default()
            },
        )
        .expect("apply inbox")
    }

    #[test]
    fn task_moved_by_lines_inserted_above_is_the_only_one_checked_off() {
        let mut vault = mem_vault();
        let mut index = VaultIndex::new(brulion_markdown::VaultConfig::default());
        let seen =
            "# Zakupy\n- [ ] Kupić żółty ser ąę 📅 2026-12-10\n- [ ] Oddać książki 📅 2026-12-10\n";
        assert!(vault.write_text("Dom.md", seen, ChangeSource::User));
        index.update("Dom.md", seen);
        let line = snapshot_line(&mut vault, &mut index, "żółty ser") as usize;
        // A sync puts two lines above: the snapshot's line is now a neighbour's.
        let synced = "# Zakupy\n- [ ] Zadzwonić do Łucji\n- [ ] Śledzie\n- [ ] Kupić żółty ser ąę 📅 2026-12-10\n- [ ] Oddać książki 📅 2026-12-10\n";
        assert!(vault.write_text("Dom.md", synced, ChangeSource::User));

        let result = check_off(
            &mut vault,
            &[done("d1", "Dom.md", line, "Kupić żółty ser ąę")],
        );

        assert_eq!(
            vault.read_text("Dom.md").expect("note"),
            "# Zakupy\n- [ ] Zadzwonić do Łucji\n- [ ] Śledzie\n- [x] Kupić żółty ser ąę 📅 2026-12-10 ✅ 2026-12-10\n- [ ] Oddać książki 📅 2026-12-10\n"
        );
        assert_eq!((result.done_toggled, result.failed), (1, 0));
        assert_eq!(result.applied_ids, ["d1"]);
        assert!(result.failed_ids.is_empty());
    }

    #[test]
    fn task_no_longer_in_the_note_fails_without_touching_its_neighbour() {
        let mut vault = mem_vault();
        let body = "- [ ] Oddać książki\n- [ ] Śledzie\n";
        assert!(vault.write_text("Dom.md", body, ChangeSource::User));

        let result = check_off(
            &mut vault,
            &[
                done("gone", "Dom.md", 0, "Kupić żółty ser ąę"),
                done("no-note", "Usunięta.md", 0, "Kupić żółty ser ąę"),
                done("ok", "Dom.md", 1, "Śledzie"),
            ],
        );

        assert_eq!(
            vault.read_text("Dom.md").expect("note"),
            "- [ ] Oddać książki\n- [x] Śledzie ✅ 2026-12-10\n"
        );
        assert_eq!((result.done_toggled, result.failed), (1, 2));
        assert_eq!(result.applied_ids, ["ok"]);
        assert_eq!(result.failed_ids, ["gone", "no-note"]);
    }

    #[test]
    fn task_already_closed_is_settled_without_a_change() {
        let mut vault = mem_vault();
        let body = "- [ ] Oddać książki\n- [x] Kupić żółty ser ąę ✅ 2026-12-09\n";
        assert!(vault.write_text("Dom.md", body, ChangeSource::User));

        let result = check_off(&mut vault, &[done("d1", "Dom.md", 0, "Kupić żółty ser ąę")]);

        assert_eq!(vault.read_text("Dom.md").expect("note"), body);
        assert_eq!((result.done_toggled, result.failed), (0, 0));
        assert_eq!(result.applied_ids, ["d1"]);
        assert!(result.modified_paths.is_empty());
    }

    #[test]
    fn two_tasks_with_one_text_are_both_checked_off_after_a_shift() {
        let mut vault = mem_vault();
        let body = "- [ ] Nowe\n- [ ] Woda\n- [ ] Śmieci 🔁 every week 📅 2026-12-10\n- [ ] Woda\n- [ ] Woda\n";
        assert!(vault.write_text("Dom.md", body, ChangeSource::User));

        // Queued at lines 0, 1 and 2; one line was inserted above. The same entry given twice
        // must not take the third "Woda" or complete the next "Śmieci".
        let result = check_off(
            &mut vault,
            &[
                done("a", "Dom.md", 0, "Woda"),
                done("b", "Dom.md", 1, "Śmieci"),
                done("c", "Dom.md", 2, "Woda"),
                done("b", "Dom.md", 1, "Śmieci"),
            ],
        );

        assert_eq!(
            vault.read_text("Dom.md").expect("note"),
            "- [ ] Nowe\n- [x] Woda ✅ 2026-12-10\n\
             - [ ] Śmieci 🔁 every week 📅 2026-12-17\n\
             - [x] Śmieci 🔁 every week 📅 2026-12-10 ✅ 2026-12-10\n\
             - [x] Woda ✅ 2026-12-10\n- [ ] Woda\n"
        );
        assert_eq!((result.done_toggled, result.failed), (3, 0));
    }

    /// A task quick-added over the home screen is in the widget with the text as it was typed
    /// (`QuickAdd.optimisticTask`), not as the index reads it.
    #[test]
    fn task_is_found_by_the_text_typed_in_quick_add() {
        let mut vault = mem_vault();
        let body = "- [ ] Inne\n- [ ] Kupić **żółty** [[Ser]] 📅 2026-12-10\n";
        assert!(vault.write_text("Dom.md", body, ChangeSource::User));

        let result = check_off(
            &mut vault,
            &[done(
                "d1",
                "Dom.md",
                0,
                "Kupić **żółty** [[Ser]] 📅 2026-12-10",
            )],
        );

        assert_eq!(
            vault.read_text("Dom.md").expect("note"),
            "- [ ] Inne\n- [x] Kupić **żółty** [[Ser]] 📅 2026-12-10 ✅ 2026-12-10\n"
        );
        assert_eq!(result.applied_ids, ["d1"]);
    }

    #[test]
    fn every_saved_entry_is_named_in_applied_ids() {
        let mut vault = mem_vault();
        let result = apply(
            &mut vault,
            r#"[{"id":"a1","kind":"task","text":"Zadzwonić do Zośki"},{"id":"a2","kind":"note","text":"  "}]"#,
            &[],
        );
        assert_eq!(result.applied_ids, ["a1"]);
        assert_eq!(result.failed_ids, ["a2"]);
    }

    #[test]
    fn entries_of_another_notebook_are_refused() {
        let mut vault = mem_vault();
        let mut index = VaultIndex::new(brulion_markdown::VaultConfig::default());
        let now = date(2026, 12, 10).at(9, 30, 0, 0);
        let journal = day_note(&mut vault, now.date()).to_open().to_owned();
        let mut params = WidgetsApplyInboxParams {
            actions_json: QUICK_ADD.into(),
            vault: Some("/inny-notatnik".into()),
            ..Default::default()
        };

        let refused = apply_at(&mut vault, &mut index, now, UiLanguage::Pl, &params);

        assert!(refused.is_err(), "{refused:?}");
        assert!(vault.read_binary(&journal).is_none());
        params.vault = Some("/vault".into());
        let applied = apply_at(&mut vault, &mut index, now, UiLanguage::Pl, &params);
        assert_eq!(
            applied.expect("the open notebook").applied_ids,
            ["a1", "a2"]
        );
    }
}
