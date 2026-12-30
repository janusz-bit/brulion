//! Core page read/write/append/create/link/outline/property operations, journals, and quick capture.

use brulion_dates::{
    Now, UiLocale, Weekday, clock_time, iso_date, parse_iso_date, parse_natural_date, weekday_of,
};
use brulion_index::VaultIndex;
use brulion_index::resolve::{TargetForm, clean_target, is_page_target};
use brulion_markdown::{is_encrypted_note_path, journal_date_from_path};
use brulion_notebook::{
    CaptureKind, append_block, build_capture_line, capture_kind_name, create_page, day_note,
    dialect_config, encrypted_note_stem, encrypted_page_at, new_page_path, parse_item_ref,
    rename_page, resolve as resolve_item_ref, resolve_encrypted_page_link,
};
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault};
use serde_json::Value as JsonValue;

use crate::editor::PageEditorSession;
use crate::editor_extras::opens_as_drawing;
use crate::methods::rpc_method;
use crate::planning::build_journal_list;
use crate::protocol::{
    JournalCaptureParams, JournalDayContextParams, JournalDayPageParams, JournalDayPageResult,
    JournalListParams, PageAppendParams, PageAppendResult, PageAppendSeparator, PageAppendUndo,
    PageCreateParams, PageDeletePropertyParams, PageDetail, PageFollowLinkParams,
    PageFollowLinkResult, PageIdParams, PageOutlineResult, PagePropertiesResult,
    PageRichBlocksResult, PageSetPropertyParams, PageToggleFavoriteResult, PageUnappendResult,
    PageWriteParams, QuickCaptureResult, ResolvedOpenRef, RpcError, ShellEvent, UiLanguage,
    VaultChangeReason,
};
use crate::rich_blocks::{RichBlocksContext, compute_page_rich_blocks};
use crate::security::{note_display_title, read_encrypted_note_hint};
use crate::study::habit_of_page;
use crate::unwritten::on_disk;
use crate::vault_ops::{
    build_backlinks, build_locked_encrypted_page_detail, build_page_detail,
    build_tree_with_options, build_unlocked_encrypted_page_detail, check_property_base,
    check_set_property, delete_property_in_content, resolve_create_folder, save_favorite,
    set_property_in_content,
};

use super::*;

/// Where a ref that names a day and no place in it leads: today is the top of the journal, any
/// other day is shown as its page — what the day starts with when it has no note yet
/// (`crate::unwritten`).
pub(super) fn day_without_place(
    index: &VaultIndex,
    path: String,
    date_iso: String,
    is_today: bool,
) -> ResolvedOpenRef {
    let (view, title) = if is_today {
        ("journal", date_iso.clone())
    } else {
        let title = index
            .note(&path)
            .map(|n| n.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| note_display_title(&path));
        ("page", title)
    };
    ResolvedOpenRef {
        view: view.to_string(),
        path,
        title,
        date: Some(date_iso),
        line: None,
        block_id: None,
        heading: None,
    }
}

/// The text of the note at `path` for an edit that writes it back; a file that is not UTF-8 or
/// cannot be read is refused ([`crate::unwritten::read_utf8_for_edit`]).
pub(super) fn read_utf8_for_edit(vault: &mut Vault, path: &str) -> Result<String, RpcError> {
    crate::unwritten::read_utf8_for_edit(vault, path)?
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {path}")))
}

pub(super) fn normalize_page_id(raw: &str) -> Result<String, RpcError> {
    let norm = paths::normalize(raw.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("pageId cannot be empty"));
    }
    Ok(norm)
}

impl AppShell {
    /// Quick-captures `text` into today's journal (turning a future/today natural date into a
    /// `📅` due task or `⏰` reminder via [`build_capture_line`]), updates the index and any open
    /// editor session, and emits [`ShellEvent::VaultChanged`].
    pub fn quick_capture(&mut self, text: &str) -> Result<QuickCaptureResult, RpcError> {
        if self.is_in_docs_vault() {
            return Err(RpcError::new(
                "refused",
                "Cannot capture into the documentation notebook",
            ));
        }
        // (Called by the host, too, and not only as a request, which locks what is over first.)
        self.expire_secrets();
        let ctx = self.planning_context();
        let today = ctx.now_local.date();
        let now = Now::new(ctx.now_local, ctx.tz.clone());
        let locale = ctx.language.to_dates_locale();

        let (result, vault_path, warning) = {
            let mut notes = self.open_notes()?;
            let week_start = weekday_of(i32::from(notes.vault.config().week_starts_on))
                .unwrap_or(Weekday::Monday);
            let capture = build_capture_line(text, Some(&now), week_start, locale);
            if capture.kind == CaptureKind::Empty {
                return Err(RpcError::invalid_params("capture requires non-empty text"));
            }
            let day = notes.change_day(today, &ctx, |_, existing| {
                // The 0-based line the block starts on.
                let line = if existing.trim().is_empty() {
                    0
                } else {
                    existing.trim_end_matches(['\r', '\n']).lines().count()
                };
                Ok((append_block(existing, &capture.block), line))
            })?;
            let (date_str, time_str, when_str) = match capture.when {
                Some(spec) => (
                    iso_date(spec.date),
                    spec.time.map(clock_time).unwrap_or_default(),
                    spec.to_string(),
                ),
                None => (iso_date(today), String::new(), String::new()),
            };
            let res = QuickCaptureResult {
                kind: capture_kind_name(capture.kind).to_string(),
                text: capture.text,
                date: date_str,
                time: time_str,
                when: when_str,
                line: day.made,
                path: day.path,
            };
            (res, notes.vault.root_path().to_string(), notes.warning)
        };

        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Journal,
        });
        self.warn(warning);
        Ok(result)
    }

    /// Resolves a CLI/IPC `open` reference (`ref`, default `"today"`, plus optional `line`,
    /// `block_id`, `heading`) against the currently open vault.
    pub fn resolve_open_ref(
        &mut self,
        raw_ref: &str,
        line: Option<i64>,
        block_id: Option<&str>,
        heading: Option<&str>,
    ) -> Result<ResolvedOpenRef, RpcError> {
        let now_local = self.clock.now_local();
        let today = now_local.date();
        let now = Now::new(now_local, self.time_zone.clone());
        let locale = match self.settings.language {
            UiLanguage::Pl => UiLocale::Polish,
            UiLanguage::En => UiLocale::English,
            UiLanguage::De => UiLocale::German,
        };
        let tz = self.time_zone.clone();

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let trimmed_ref = raw_ref.trim();
        let effective = if trimmed_ref.is_empty() {
            "today"
        } else {
            trimmed_ref
        };
        let item = parse_item_ref(effective).ok_or_else(|| {
            RpcError::invalid_params(format!("Not a valid reference: {effective}"))
        })?;

        let explicit_block = block_id
            .map(|b| b.trim().trim_start_matches('^').to_string())
            .filter(|b| !b.is_empty());
        let explicit_heading = heading
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty());

        // Block-only ref: `^id` or `((id))` anywhere in the vault.
        if item.page.is_empty() {
            let lookup_id = explicit_block.as_deref().unwrap_or(item.block_id.as_str());
            let block = open
                .index
                .block_by_id(lookup_id)
                .ok_or_else(|| RpcError::not_found(format!("No block with id {lookup_id}")))?;
            let path = block.path.to_string();
            let title = open
                .index
                .note(&path)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| paths::page_title(&path).to_string());
            let resolved_line = line.or_else(|| {
                open.index
                    .note(&path)
                    .and_then(|n| n.blocks.get(block.block))
                    .and_then(|b| i64::try_from(b.line).ok())
            });
            return Ok(ResolvedOpenRef {
                view: "page".to_string(),
                path,
                title,
                date: None,
                line: resolved_line,
                block_id: Some(lookup_id.to_string()),
                heading: explicit_heading,
            });
        }

        let has_place = line.is_some()
            || explicit_block.is_some()
            || explicit_heading.is_some()
            || item.has_line()
            || item.has_block();

        let page_name = item.page.trim();
        let dialect = dialect_config(open.vault.config());
        let resolve_place_for = |path: &str, vault: &mut Vault| -> (Option<i64>, Option<String>) {
            let final_block = explicit_block
                .clone()
                .or_else(|| item.has_block().then(|| item.block_id.clone()));
            let final_line = line.or_else(|| {
                if item.has_line() {
                    let content = vault.read_text(path).unwrap_or_default();
                    let resolved = resolve_item_ref(&content, &item, &dialect, &tz);
                    resolved
                        .line
                        .or(item.line)
                        .and_then(|l| i64::try_from(l).ok())
                } else {
                    None
                }
            });
            (final_line, final_block)
        };

        // 1. `"today"` or exact ISO date (`YYYY-MM-DD`).
        let direct_day = if page_name.eq_ignore_ascii_case("today") {
            Some(today)
        } else {
            parse_iso_date(page_name)
        };
        if let Some(day) = direct_day {
            let jpath = day_note(&mut open.vault, day).to_open().to_owned();
            let date_iso = iso_date(day);
            if has_place {
                let (final_line, final_block) = resolve_place_for(&jpath, &mut open.vault);
                let title = open
                    .index
                    .note(&jpath)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| date_iso.clone());
                return Ok(ResolvedOpenRef {
                    view: "page".to_string(),
                    path: jpath,
                    title,
                    date: Some(date_iso),
                    line: final_line,
                    block_id: final_block,
                    heading: explicit_heading,
                });
            }
            return Ok(day_without_place(
                &open.index,
                jpath,
                date_iso,
                day == today,
            ));
        }

        // 2. Existing page via VaultIndex link resolution (exact path, with/without `.md`,
        //    basename, path suffix, frontmatter aliases), exact case-insensitive note title, or
        //    direct vault `.base` / `.canvas` / attachment file lookup.
        let (file_lookup_name, inline_pdf_page) = page_name
            .rsplit_once('#')
            .and_then(|(before, frag)| {
                let lower = frag.trim().to_ascii_lowercase();
                let rest = lower.strip_prefix("page=")?;
                (!rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| (before.trim(), format!("page={rest}")))
            })
            .map_or((page_name, None), |(before, page)| (before, Some(page)));

        let found_path = open
            .index
            .resolve_link(file_lookup_name, "")
            .map(|p| p.to_string())
            .or_else(|| {
                let target_lower = file_lookup_name.to_lowercase();
                let mut matched: Option<String> = None;
                open.index.for_each_note(|p, note| {
                    if matched.is_none() && note.title.to_lowercase() == target_lower {
                        matched = Some(p.to_string());
                    }
                });
                matched
            })
            .or_else(|| {
                let raw_file = file_lookup_name
                    .split('#')
                    .next()
                    .unwrap_or(file_lookup_name)
                    .trim();
                let norm = paths::normalize(raw_file);
                let norm_lower = norm.to_ascii_lowercase();
                if norm_lower.is_empty() || norm_lower.ends_with(".md") || !norm_lower.contains('.')
                {
                    return None;
                }
                let files = open.vault.files();
                if let Some(exact) = files
                    .iter()
                    .find(|f| paths::normalize(&f.path).to_ascii_lowercase() == norm_lower)
                {
                    return Some(exact.path.clone());
                }
                let suffix = format!("/{norm_lower}");
                files
                    .iter()
                    .find(|f| {
                        let p_lower = paths::normalize(&f.path).to_ascii_lowercase();
                        p_lower.ends_with(&suffix)
                            || (!norm_lower.contains('/')
                                && paths::basename(&f.path).to_ascii_lowercase() == norm_lower)
                    })
                    .map(|f| f.path.clone())
            });
        if let Some(path) = found_path {
            let path_lower = path.to_ascii_lowercase();
            let title = open
                .index
                .note(&path)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| {
                    let base = paths::basename(&path);
                    if path_lower.ends_with(".base") && base.len() > 5 {
                        base[..base.len() - 5].to_string()
                    } else if path_lower.ends_with(".canvas") && base.len() > 7 {
                        base[..base.len() - 7].to_string()
                    } else {
                        paths::page_title(&path).to_string()
                    }
                });
            let is_drawing = (path_lower.ends_with(".svg")
                || path_lower.ends_with(".excalidraw")
                || path_lower.ends_with(".excalidraw.md"))
                && opens_as_drawing(&mut open.vault, &path);
            let view = if path_lower.ends_with(".pdf") {
                "pdf"
            } else if is_drawing {
                "drawing"
            } else if paths::is_markdown(&path)
                || is_encrypted_note_path(&path)
                || path_lower.ends_with(".base")
                || path_lower.ends_with(".canvas")
            {
                "page"
            } else {
                "attachments"
            };
            let resolved_heading = if path_lower.ends_with(".pdf") {
                explicit_heading.or(inline_pdf_page)
            } else {
                explicit_heading
            };
            let journal_day = journal_date_from_path(&path, &dialect);
            let (final_line, final_block) = resolve_place_for(&path, &mut open.vault);
            return Ok(ResolvedOpenRef {
                view: view.to_string(),
                path,
                title,
                date: journal_day.map(iso_date),
                line: final_line,
                block_id: final_block,
                heading: resolved_heading,
            });
        }

        // 3. Natural-language date phrase covering the entire ref (e.g. "tomorrow", "jutro").
        let week_start =
            weekday_of(i32::from(open.vault.config().week_starts_on)).unwrap_or(Weekday::Monday);
        if let Some(found) = parse_natural_date(page_name, &now, week_start, locale) {
            let before = page_name.get(..found.start).unwrap_or("x");
            let after = page_name.get(found.end()..).unwrap_or("x");
            if before.trim().is_empty() && after.trim().is_empty() {
                let day = found.spec.date;
                let jpath = day_note(&mut open.vault, day).to_open().to_owned();
                let date_iso = iso_date(day);
                if has_place {
                    let (final_line, final_block) = resolve_place_for(&jpath, &mut open.vault);
                    return Ok(ResolvedOpenRef {
                        view: "page".to_string(),
                        path: jpath,
                        title: date_iso.clone(),
                        date: Some(date_iso),
                        line: final_line,
                        block_id: final_block,
                        heading: explicit_heading,
                    });
                }
                return Ok(day_without_place(
                    &open.index,
                    jpath,
                    date_iso,
                    day == today,
                ));
            }
        }

        Err(RpcError::not_found(format!(
            "No page matching `{page_name}`"
        )))
    }

    /// `journal.dayPage`: where the note of a day is, or will be. Never writes: a day without a
    /// note opens as what it starts with (`page.read`), and its first change makes the file.
    pub(super) fn journal_day_page(
        &mut self,
        params: &JournalDayPageParams,
    ) -> Result<JournalDayPageResult, RpcError> {
        let raw = params.date.trim();
        let day = parse_iso_date(raw)
            .ok_or_else(|| RpcError::invalid_params(format!("Not a date (YYYY-MM-DD): {raw}")))?;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let page_id = day_note(&mut open.vault, day).to_open().to_owned();
        if page_id.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "No journal page for {raw}"
            )));
        }
        let exists = open.vault.exists(&page_id) || on_disk(&open.vault, &page_id);
        Ok(JournalDayPageResult {
            date: iso_date(day),
            page_id,
            exists,
        })
    }

    pub(super) fn page_read(&mut self, raw_page_id: &str) -> Result<PageDetail, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let ctx = self.view_context();
        if is_encrypted_note_path(&norm) {
            if let Some((decrypted, hint)) = self.resolve_unlocked_encrypted_note(&norm)? {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let session = self
                    .sessions
                    .entry(norm.clone())
                    .or_insert_with(|| PageEditorSession::from_source(&decrypted));
                session.sync_from_source(&decrypted);
                return Ok(build_unlocked_encrypted_page_detail(
                    &mut open.vault,
                    session,
                    &norm,
                    &decrypted,
                    &hint,
                    &open.favorites,
                    &ctx,
                ));
            }
            // (A note whose time was over a moment ago keeps its session for the last saves.)
            if self.security.note_to_save(&norm).is_none() {
                self.sessions.remove(&norm);
            }
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let raw = open
                .vault
                .read_text(&norm)
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
            let hint = read_encrypted_note_hint(&raw);
            return Ok(build_locked_encrypted_page_detail(
                &mut open.vault,
                &norm,
                &hint,
                &open.favorites,
                &ctx,
            ));
        }

        // A journal day without a note reads as what it starts with (`crate::unwritten`).
        let (now, locale) = self.now_and_locale();
        self.prime_unwritten_path(&norm);
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let note = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&note.text));
        session.sync_from_source(&note.text);
        let mut detail = build_page_detail(
            &mut open.vault,
            &open.index,
            session,
            &norm,
            &note.text,
            &open.favorites,
            &ctx,
        );
        detail.unwritten = note.unwritten.then_some(true);
        Ok(detail)
    }

    /// The note's text as a write would replace it: the decrypted text of an unlocked encrypted
    /// note, the file's text, or what a journal day (week, month) without a note starts with —
    /// and whether it is only that. A file that is there and cannot be read is an error, never
    /// an empty note.
    pub(super) fn page_text_for_write(&mut self, norm: &str) -> Result<(String, bool), RpcError> {
        if is_encrypted_note_path(norm) {
            return Ok((self.encrypted_text_to_change(norm)?, false));
        }
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        // Strict: a file that is not UTF-8 would be written back with U+FFFD in its letters.
        let note = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, norm, &now, locale)?;
        Ok((note.text, note.unwritten))
    }

    pub(super) fn page_append(
        &mut self,
        params: &PageAppendParams,
    ) -> Result<PageAppendResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if params.text.trim().is_empty() {
            return Err(RpcError::invalid_params(
                "page.append requires non-empty text",
            ));
        }
        let blank_line = params.separator == PageAppendSeparator::BlankLine;
        let is_written = |vault: &mut Vault| vault.read_binary(&norm).is_some();
        if is_encrypted_note_path(&norm) || is_written(self.open_notes()?.vault) {
            // No save of what was typed in the note: a locked one takes nothing, not even in the
            // moment left for those. (Nor does a plain one come back that a sync encrypts now.)
            let mut notes = self.open_notes()?;
            let vault_path = notes.vault.root_path().to_string();
            let changed = notes.change_note(&norm, |_, text| {
                let made = crate::page_append::append_text(text, &params.text, blank_line);
                Ok((made.content.clone(), made))
            })?;
            let warning = notes.warning;
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            self.warn(warning);
            let page = self.page_read(&norm)?;
            return Ok(PageAppendResult {
                undo: PageAppendUndo {
                    page_id: norm,
                    appended: changed.made.appended,
                    replaced: changed.made.replaced,
                    delete_if_restored_to: None,
                },
                created: false,
                page,
            });
        }
        let (current, unwritten) = self.page_text_for_write(&norm)?;
        let appended = crate::page_append::append_text(&current, &params.text, blank_line);
        let page = self.page_write(&PageWriteParams {
            page_id: norm.clone(),
            content: appended.content,
            title: None,
            base_content: Some(current.clone()),
            vault_path: None,
        })?;
        Ok(PageAppendResult {
            undo: PageAppendUndo {
                page_id: page.id.clone(),
                appended: appended.appended,
                replaced: appended.replaced,
                delete_if_restored_to: unwritten.then_some(current),
            },
            created: unwritten,
            page,
        })
    }

    pub(super) fn page_unappend(
        &mut self,
        undo: &PageAppendUndo,
    ) -> Result<PageUnappendResult, RpcError> {
        let norm = normalize_page_id(&undo.page_id)?;
        let (current, unwritten) = self.page_text_for_write(&norm)?;
        let restored = (!unwritten)
            .then(|| crate::page_append::remove_appended(&current, &undo.appended, &undo.replaced))
            .flatten()
            .ok_or_else(|| {
                RpcError::page_conflict(
                    norm.clone(),
                    current.clone(),
                    "The appended text was changed or removed since; nothing was undone",
                )
            })?;
        if undo
            .delete_if_restored_to
            .as_deref()
            .is_some_and(|start| crate::page_append::same_note_text(start, &restored))
        {
            let deleted = self.page_delete(&norm)?;
            return Ok(PageUnappendResult {
                page_id: deleted.page_id,
                deleted: true,
                page: None,
            });
        }
        let page = self.page_write(&PageWriteParams {
            page_id: norm,
            content: restored,
            title: None,
            base_content: Some(current),
            vault_path: None,
        })?;
        Ok(PageUnappendResult {
            page_id: page.id.clone(),
            deleted: false,
            page: Some(page),
        })
    }

    pub(super) fn page_write(&mut self, params: &PageWriteParams) -> Result<PageDetail, RpcError> {
        let mut norm = normalize_page_id(&params.page_id)?;
        let ctx = self.view_context();

        self.require_notebook(params.vault_path.as_deref())?;
        if let Some(base) = params.base_content.as_deref() {
            let (current, _) = self.page_text_for_write(&norm)?;
            if !crate::page_append::same_note_text(base, &current) {
                return Err(RpcError::page_conflict(
                    norm,
                    current,
                    "The note changed since it was read; nothing was written",
                ));
            }
        }

        if is_encrypted_note_path(&norm) {
            let exists = self
                .open
                .as_mut()
                .ok_or_else(RpcError::vault_not_open)?
                .vault
                .exists(&norm);
            if !exists {
                return Err(RpcError::not_found(format!("Page not found: {norm}")));
            }
            if params.base_content.is_none() {
                self.refuse_whole_text_when_locked(&norm)?;
                // (With a base it was read above: a save writes over what was read only.)
                self.encrypted_text_to_change(&norm)?;
            }
            let hint = self.encrypt_and_write_unlocked_note(&norm, &params.content)?;
            let mut retarget: Option<(String, String, String)> = None;
            if let Some(new_title) = params.title.as_deref().map(str::trim)
                && !new_title.is_empty()
                && new_title != note_display_title(&norm)
            {
                let reloc = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let r = rename_page(
                        &mut open.vault,
                        Some(&open.index),
                        &norm,
                        new_title,
                        false,
                        ChangeSource::User,
                        None,
                    );
                    if !r.path.is_empty() && r.path != norm {
                        reconcile_habits_after_relocation(
                            self.fs.as_ref(),
                            open,
                            &norm,
                            &r.path,
                            Some(params.content.as_str()),
                            self.settings.language,
                        );
                    }
                    r
                };
                if !reloc.path.is_empty() && reloc.path != norm {
                    let old_path = norm;
                    norm = reloc.path;
                    self.migrate_relocated_page(&old_path, &norm, &reloc.rewritten)?;
                    retarget = Some((old_path, norm.clone(), new_title.to_string()));
                }
            }
            let (vault_path, detail) = {
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let session = self
                    .sessions
                    .entry(norm.clone())
                    .or_insert_with(|| PageEditorSession::from_source(&params.content));
                session.sync_from_source(&params.content);
                let detail = if self.security.unlocked_note(&norm).is_some() {
                    build_unlocked_encrypted_page_detail(
                        &mut open.vault,
                        session,
                        &norm,
                        &params.content,
                        &hint,
                        &open.favorites,
                        &ctx,
                    )
                } else {
                    // Saved after the time was over: the note is locked.
                    build_locked_encrypted_page_detail(
                        &mut open.vault,
                        &norm,
                        &hint,
                        &open.favorites,
                        &ctx,
                    )
                };
                (open.vault.root_path().to_string(), detail)
            };
            if let Some((old_path, new_path, title)) = retarget {
                self.retarget_tabs(&old_path, &new_path, &title);
            }
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
            return Ok(detail);
        }

        let (now, locale) = self.now_and_locale();
        let (vault_path, is_journal, detail, retarget) = {
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            let dialect = dialect_config(open.vault.config());
            let is_journal = journal_date_from_path(&norm, &dialect).is_some();
            // The file there is replaced whole, but never one that is not UTF-8 (the text the
            // client has is `page.read`'s lossy one, U+FFFD in place of its letters) or one that
            // cannot be read. With a `baseContent` it was read strictly above.
            if params.base_content.is_none() {
                crate::unwritten::read_utf8_for_edit(&mut open.vault, &norm)?;
            }
            // A journal day without a note is written by this, its first change.
            if !open.vault.exists(&norm)
                && self
                    .unwritten
                    .read_or_start(&mut open.vault, &norm, &now, locale)
                    .is_none()
            {
                return Err(crate::unwritten::no_note_at(&mut open.vault, &norm));
            }
            open.vault.set_history_reason("edit");
            let wrote = open
                .vault
                .write_text(&norm, &params.content, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();

            let mut retarget: Option<(String, String, String)> = None;
            if let Some(new_title) = params.title.as_deref().map(str::trim)
                && !new_title.is_empty()
                && new_title != paths::page_title(&norm)
            {
                let fs = self.fs.as_ref();
                let habit = habit_of_page(fs, &mut open.vault, &open.index, &norm);
                let reloc = rename_page(
                    &mut open.vault,
                    Some(&open.index),
                    &norm,
                    new_title,
                    false,
                    ChangeSource::User,
                    None,
                );
                if !reloc.path.is_empty() && reloc.path != norm {
                    open.sync_notes_gone(self.fs.as_ref(), std::slice::from_ref(&norm));
                    let old_path = norm;
                    norm = reloc.path;
                    migrate_relocated_page_state(
                        open,
                        &mut self.sessions,
                        &mut self.security,
                        &self.time_zone,
                        &old_path,
                        &norm,
                        &reloc.rewritten,
                    );
                    let title = paths::page_title(&norm);
                    rename_habit_with_page(fs, open, habit, title, self.settings.language);
                    retarget = Some((old_path, norm.clone(), new_title.to_string()));
                }
            }

            let content = open
                .vault
                .read_text(&norm)
                .unwrap_or_else(|| params.content.clone());
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let detail = build_page_detail(
                &mut open.vault,
                &open.index,
                session,
                &norm,
                &content,
                &open.favorites,
                &ctx,
            );
            (
                open.vault.root_path().to_string(),
                is_journal,
                detail,
                retarget,
            )
        };

        if let Some((old_path, new_path, title)) = retarget {
            self.retarget_tabs(&old_path, &new_path, &title);
        }
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: if is_journal {
                VaultChangeReason::Journal
            } else {
                VaultChangeReason::Pages
            },
        });
        Ok(detail)
    }

    pub(super) fn page_create(
        &mut self,
        params: &PageCreateParams,
    ) -> Result<PageDetail, RpcError> {
        let ctx = self.view_context();
        let default_mode = params.mode.unwrap_or(self.settings.default_note_mode);
        let fallback_title = match self.settings.language {
            UiLanguage::Pl => "Nowa strona",
            UiLanguage::En => "Untitled",
            UiLanguage::De => "Neue Seite",
        };
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(fallback_title);

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let folder = resolve_create_folder(params.folder_id.as_deref(), open.vault.config());
        let created = create_page(
            &mut open.vault,
            title,
            folder.as_deref(),
            Some(default_mode.into()),
            "",
            ChangeSource::User,
        );
        if created.path.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "Cannot create page '{title}': {}",
                if created.problem.detail.is_empty() {
                    created.problem.name
                } else {
                    created.problem.detail
                }
            )));
        }
        open.sync_events();
        if created.existing && is_encrypted_note_path(&created.path) {
            let mut detail = self.page_read(&created.path)?;
            detail.existing = Some(true);
            return Ok(detail);
        }
        let content = open.vault.read_text(&created.path).unwrap_or_default();
        let session = self
            .sessions
            .entry(created.path.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        let mut detail = build_page_detail(
            &mut open.vault,
            &open.index,
            session,
            &created.path,
            &content,
            &open.favorites,
            &ctx,
        );
        detail.existing = created.existing.then_some(true);
        let vault_path = open.vault.root_path().to_string();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(detail)
    }

    /// `page.followLink`: the note a clicked `[[target]]` opens (docs/SYNTAX.md §2) — the one
    /// the link resolves to (vault path, path relative to `from_page_id`, base name, alias),
    /// otherwise a new empty page where an unresolved link points: in `newPagesFolder`
    /// ("Projekty/Dom" keeps its folders). A link to a day without a note opens that day and
    /// makes nothing: the day's note is written by the first change there, as any new day's
    /// (`crate::unwritten`). A missing attachment (`[[scan.pdf]]`) is never made a page.
    pub(super) fn page_follow_link(
        &mut self,
        params: &PageFollowLinkParams,
    ) -> Result<PageFollowLinkResult, RpcError> {
        let target = clean_target(&params.target, TargetForm::Raw);
        if target.trim().is_empty() {
            return Err(RpcError::invalid_params("Link target cannot be empty"));
        }
        let from = match params
            .from_page_id
            .as_deref()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
        {
            Some(raw) => normalize_page_id(raw)?,
            None => String::new(),
        };
        let in_docs = self.is_in_docs_vault();
        let default_mode = self.settings.default_note_mode;
        let note_title = |index: &VaultIndex, path: &str| {
            index
                .note(path)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| {
                    encrypted_note_stem(path)
                        .map(|stem| paths::basename(stem).to_owned())
                        .unwrap_or_else(|| note_display_title(path))
                })
        };

        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if let Some(hit) = open.index.resolve_link(&target, &from) {
            if !paths::is_markdown(&hit) && !is_encrypted_note_path(&hit) {
                return Err(RpcError::not_found(format!("Not a note: {hit}")));
            }
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &hit),
                page_id: hit.to_string(),
                created: false,
            });
        }
        if !is_page_target(&target, TargetForm::Parsed) {
            return Err(RpcError::not_found(format!(
                "Attachment not found: {target}"
            )));
        }
        if let Some(enc) = resolve_encrypted_page_link(&mut open.vault, &target, &from) {
            open.sync_events();
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &enc),
                page_id: enc,
                created: false,
            });
        }
        let wanted = new_page_path(&open.vault, &target);
        if wanted.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "Not a page name: {target}"
            )));
        }
        if open.vault.exists(&wanted) {
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &wanted),
                page_id: wanted,
                created: false,
            });
        }
        let dialect = dialect_config(open.vault.config());
        if let Some(day) = journal_date_from_path(&wanted, &dialect) {
            // A day: where its note is (also under another name the journal folder accepts) or
            // will be. Looking at a day makes no file.
            let path = day_note(&mut open.vault, day).to_open().to_owned();
            if path.is_empty() {
                return Err(RpcError::invalid_params(format!(
                    "No journal page for {}",
                    iso_date(day)
                )));
            }
            if is_encrypted_note_path(&path) {
                open.sync_events();
            }
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &path),
                page_id: path,
                created: false,
            });
        }
        if let Some(enc) = encrypted_page_at(&mut open.vault, &wanted) {
            open.sync_events();
            return Ok(PageFollowLinkResult {
                title: note_title(&open.index, &enc),
                page_id: enc,
                created: false,
            });
        }
        if in_docs {
            return Err(RpcError::new(
                "refused",
                "Cannot create pages in the documentation notebook",
            ));
        }
        // The path is final (folders spelled as the vault spells them): created from the root.
        let made = create_page(
            &mut open.vault,
            paths::strip_markdown_extension(&wanted),
            Some(""),
            Some(default_mode.into()),
            "",
            ChangeSource::User,
        );
        if made.path.is_empty() {
            return Err(RpcError::invalid_params(format!(
                "Cannot create page '{target}': {}",
                if made.problem.detail.is_empty() {
                    made.problem.name
                } else {
                    made.problem.detail
                }
            )));
        }
        let (path, created) = (made.path, !made.existing);
        open.sync_events();
        let title = note_title(&open.index, &path);
        let vault_path = open.vault.root_path().to_string();
        if created {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(PageFollowLinkResult {
            page_id: path,
            title,
            created,
        })
    }

    pub(super) fn page_backlinks(
        &mut self,
        raw_page_id: &str,
    ) -> Result<crate::protocol::PageBacklinksResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let ctx = self.view_context();
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        // A journal day without a note has its links too: what already names it.
        if !open.vault.exists(&norm)
            && self
                .unwritten
                .start_text(&mut open.vault, &norm, &now, locale)
                .is_none()
        {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        }
        Ok(build_backlinks(
            &mut open.vault,
            &open.index,
            &mut self.sessions,
            &norm,
            &ctx,
        ))
    }

    pub(super) fn page_outline(
        &mut self,
        raw_page_id: &str,
    ) -> Result<PageOutlineResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        if is_encrypted_note_path(&norm) {
            let Some((decrypted, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(PageOutlineResult { items: Vec::new() });
            };
            let session = self
                .sessions
                .entry(norm)
                .or_insert_with(|| PageEditorSession::from_source(&decrypted));
            session.sync_from_source(&decrypted);
            return Ok(PageOutlineResult {
                items: session.outline_headings(),
            });
        }
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        let session = self
            .sessions
            .entry(norm)
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        Ok(PageOutlineResult {
            items: session.outline_headings(),
        })
    }

    pub(super) fn page_rich_blocks(
        &mut self,
        raw_page_id: &str,
    ) -> Result<PageRichBlocksResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let ctx = RichBlocksContext {
            now: self.clock.now_local(),
            tz: self.time_zone.clone(),
            language: self.settings.language,
            dark: self.settings.dark,
            new_look: self.settings.new_look,
            accent: self.settings.accent,
        };
        if is_encrypted_note_path(&norm) {
            let Some((decrypted, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(PageRichBlocksResult {
                    page_id: norm,
                    ..PageRichBlocksResult::default()
                });
            };
            let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
            return Ok(compute_page_rich_blocks(
                &mut open.vault,
                &open.index,
                &norm,
                &decrypted,
                &ctx,
            ));
        }
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        Ok(compute_page_rich_blocks(
            &mut open.vault,
            &open.index,
            &norm,
            &content,
            &ctx,
        ))
    }

    pub(super) fn page_toggle_favorite(
        &mut self,
        raw_page_id: &str,
    ) -> Result<PageToggleFavoriteResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        if !open.vault.exists(&norm) {
            return Err(RpcError::not_found(format!("Page not found: {norm}")));
        }
        let favorite = if open.favorites.remove(&norm) {
            false
        } else {
            open.favorites.insert(norm.clone());
            true
        };
        save_favorite(&mut open.vault, &norm, favorite);
        let vault_path = open.vault.root_path().to_string();
        self.emit(ShellEvent::VaultChanged {
            vault_path,
            reason: VaultChangeReason::Pages,
        });
        Ok(PageToggleFavoriteResult {
            page_id: norm,
            favorite,
        })
    }

    pub(super) fn page_set_property(
        &mut self,
        params: &PageSetPropertyParams,
    ) -> Result<PagePropertiesResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if is_encrypted_note_path(&norm) {
            let content = self.encrypted_text_to_change(&norm)?;
            check_set_property(&norm, &content, params)?;
            let (updated, properties) = set_property_in_content(
                &content,
                &params.key,
                &params.value,
                params.value_type.as_deref(),
            )?;
            if updated != content {
                let _ = self.encrypt_and_write_unlocked_note(&norm, &updated)?;
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                let vault_path = self.require_vault()?.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            return Ok(self.encrypted_note_properties(&norm, properties));
        }

        // A journal day without a note: the property is its first change.
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
            .text;
        check_set_property(&norm, &content, params)?;
        let (updated, properties) = set_property_in_content(
            &content,
            &params.key,
            &params.value,
            params.value_type.as_deref(),
        )?;
        if updated != content {
            if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            if let Some(session) = self.sessions.get_mut(&norm) {
                session.sync_from_source(&updated);
            }
            let vault_path = open.vault.root_path().to_string();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(PagePropertiesResult {
            properties,
            locked: false,
        })
    }

    pub(super) fn page_delete_property(
        &mut self,
        params: &PageDeletePropertyParams,
    ) -> Result<PagePropertiesResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        if is_encrypted_note_path(&norm) {
            let content = self.encrypted_text_to_change(&norm)?;
            check_property_base(
                &norm,
                &content,
                &params.key,
                params.base_value.as_deref(),
                None,
            )?;
            let (updated, properties) = delete_property_in_content(&content, &params.key)?;
            if updated != content {
                let _ = self.encrypt_and_write_unlocked_note(&norm, &updated)?;
                if let Some(session) = self.sessions.get_mut(&norm) {
                    session.sync_from_source(&updated);
                }
                let vault_path = self.require_vault()?.vault.root_path().to_string();
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
            }
            return Ok(self.encrypted_note_properties(&norm, properties));
        }

        // A journal day without a note: the property is its first change.
        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
            .text;
        check_property_base(
            &norm,
            &content,
            &params.key,
            params.base_value.as_deref(),
            None,
        )?;
        let (updated, properties) = delete_property_in_content(&content, &params.key)?;
        if updated != content {
            if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
            if let Some(session) = self.sessions.get_mut(&norm) {
                session.sync_from_source(&updated);
            }
            let vault_path = open.vault.root_path().to_string();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Pages,
            });
        }
        Ok(PagePropertiesResult {
            properties,
            locked: false,
        })
    }

    pub(super) fn dispatch_pages(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "tree.list" => {
                let ctx = self.view_context();
                let show_all_file_types = self.settings.show_all_file_types;
                let open = self.require_vault()?;
                reply::<rpc_method::TreeList>(
                    method,
                    build_tree_with_options(
                        &open.vault,
                        &open.index,
                        &open.favorites,
                        &ctx,
                        show_all_file_types,
                    ),
                )
            }
            "journal.list" => {
                let p: JournalListParams =
                    parse_optional_params::<rpc_method::JournalList>(method, params)?;
                let ctx = self.planning_context();
                self.prime_unwritten_today(ctx.now_local.date());
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::JournalList>(
                    method,
                    build_journal_list(
                        &mut open.vault,
                        &open.index,
                        &mut self.sessions,
                        &mut self.unwritten,
                        &p,
                        &ctx,
                    )?,
                )
            }
            "journal.dayPage" => {
                let p: JournalDayPageParams =
                    parse_params::<rpc_method::JournalDayPage>(method, params)?;
                reply::<rpc_method::JournalDayPage>(method, self.journal_day_page(&p)?)
            }
            "page.read" => {
                let p: PageIdParams = parse_params::<rpc_method::PageRead>(method, params)?;
                reply::<rpc_method::PageRead>(method, self.page_read(&p.page_id)?)
            }
            "page.write" => {
                let p: PageWriteParams = parse_params::<rpc_method::PageWrite>(method, params)?;
                reply::<rpc_method::PageWrite>(method, self.page_write(&p)?)
            }
            "page.append" => {
                let p: PageAppendParams = parse_params::<rpc_method::PageAppend>(method, params)?;
                reply::<rpc_method::PageAppend>(method, self.page_append(&p)?)
            }
            "page.unappend" => {
                let p: PageAppendUndo = parse_params::<rpc_method::PageUnappend>(method, params)?;
                reply::<rpc_method::PageUnappend>(method, self.page_unappend(&p)?)
            }
            "page.create" => {
                let p: PageCreateParams =
                    parse_optional_params::<rpc_method::PageCreate>(method, params)?;
                reply::<rpc_method::PageCreate>(method, self.page_create(&p)?)
            }
            "page.followLink" => {
                let p: PageFollowLinkParams =
                    parse_params::<rpc_method::PageFollowLink>(method, params)?;
                reply::<rpc_method::PageFollowLink>(method, self.page_follow_link(&p)?)
            }
            "page.backlinks" => {
                let p: PageIdParams = parse_params::<rpc_method::PageBacklinks>(method, params)?;
                reply::<rpc_method::PageBacklinks>(method, self.page_backlinks(&p.page_id)?)
            }
            "page.outline" => {
                let p: PageIdParams = parse_params::<rpc_method::PageOutline>(method, params)?;
                reply::<rpc_method::PageOutline>(method, self.page_outline(&p.page_id)?)
            }
            "page.richBlocks" => {
                let p: PageIdParams = parse_params::<rpc_method::PageRichBlocks>(method, params)?;
                reply::<rpc_method::PageRichBlocks>(method, self.page_rich_blocks(&p.page_id)?)
            }
            "page.toggleFavorite" => {
                let p: PageIdParams =
                    parse_params::<rpc_method::PageToggleFavorite>(method, params)?;
                reply::<rpc_method::PageToggleFavorite>(
                    method,
                    self.page_toggle_favorite(&p.page_id)?,
                )
            }
            "page.setProperty" => {
                let p: PageSetPropertyParams =
                    parse_params::<rpc_method::PageSetProperty>(method, params)?;
                reply::<rpc_method::PageSetProperty>(method, self.page_set_property(&p)?)
            }
            "page.deleteProperty" => {
                let p: PageDeletePropertyParams =
                    parse_params::<rpc_method::PageDeleteProperty>(method, params)?;
                reply::<rpc_method::PageDeleteProperty>(method, self.page_delete_property(&p)?)
            }
            "journal.capture" => {
                // What the quick capture window, the tray and the palette take down: a date
                // phrase in the line makes it a task with a reminder or a due date.
                let p: JournalCaptureParams =
                    parse_params::<rpc_method::JournalCapture>(method, params)?;
                let result = self.quick_capture(&p.text)?;
                reply::<rpc_method::JournalCapture>(method, result)
            }
            "journal.dayContext" => {
                let p: JournalDayContextParams =
                    parse_optional_params::<rpc_method::JournalDayContext>(method, params)?;
                let now_local = self.clock.now_local();
                let language = self.settings.language;
                let include_missed = self.settings.reminders_enabled && self.settings.notify_missed;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::JournalDayContext>(
                    method,
                    crate::editor_views_m6b::build_journal_day_context_with_options(
                        &mut open.vault,
                        &open.index,
                        p.date.as_deref(),
                        now_local,
                        language,
                        include_missed,
                    ),
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
