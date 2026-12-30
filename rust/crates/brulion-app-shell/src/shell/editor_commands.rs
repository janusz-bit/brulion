//! Block editor sessions, command runner, Vim lock guards, spell-checking, writing tools, tables, and comments.

use std::sync::Arc;

use brulion_markdown::{
    is_encrypted_note_path, journal_date_from_path, resolve_note_mode, set_note_mode_key,
};
use brulion_notebook::dialect_config;
use brulion_vault::ChangeSource;
use serde_json::Value as JsonValue;

use crate::editor::PageEditorSession;
use crate::editor_extras::{
    add_page_comment, delete_page_comment, list_page_comments, parse_date_phrase,
    resolve_page_comment,
};
use crate::ext_registry::{
    extension_disabled_error, is_extension_enabled_for_vault, required_extension_for_command,
};
use crate::methods::rpc_method;
use crate::obsidian_features::{create_unique_note_path, pick_random_page};
use crate::open_notes::WRITE_ATTEMPTS;
use crate::protocol::{
    AppearanceParams, CommandRunResult, CommandsListParams, CommandsRunParams, CommentsAddParams,
    CommentsDeleteParams, CommentsResolveParams, DatesParseParams, DestinationKind,
    EditorBlocksParams, EditorCommand, EditorCommandParams, EditorHeadingsParams,
    EditorInputRuleParams, EditorOpenParams, EditorPasteHtmlParams, EditorStateResult,
    FolderCreateParams, NavigateTarget, NoteMode, PageCreateParams, PageIdParams, PageRandomParams,
    PageWriteParams, RpcError, ShellEvent, SpellCheckBatchParams, SpellCheckParams,
    SpellSetConfigParams, SpellSuggestParams, SpellWordParams, TableExportCsvParams,
    TableMutateParams, TableMutateResult, TabsOpenParams, UiLanguage, VaultChangeReason,
    VimFeedParams, VimResetParams, WritingDiffParams, WritingRunParams,
};
use crate::views::build_commands_list;

use super::*;

impl AppShell {
    /// Reads the open notebook's personal dictionary (`.brulion/dictionary.txt`) again, after
    /// something other than `spell.*` replaced it in place (a restored backup); a refresh of the
    /// whole notebook (`open_vault` after a sync or an external change) reads it anyway. Returns
    /// whether its words changed.
    pub fn reload_spell_dictionary(&mut self) -> bool {
        match self.open.as_mut() {
            Some(open) => self.spell.reload_dictionary(&mut open.vault),
            None => false,
        }
    }

    /// Explicit user spell-check toggle persisted by host adapters (`None` = auto default).
    pub fn spell_explicit_enabled(&self) -> Option<bool> {
        self.spell.explicit_enabled()
    }

    /// Explicit user spell-check languages persisted by host adapters (`None` = UI default).
    pub fn spell_explicit_languages(&self) -> Option<Vec<String>> {
        self.spell.explicit_languages()
    }

    /// Restore persisted explicit spell preferences (e.g. from a browser WASM snapshot).
    pub fn restore_spell_preferences(
        &mut self,
        enabled: Option<bool>,
        languages: Option<Vec<String>>,
    ) {
        self.spell.restore_preferences(enabled, languages);
    }

    /// `spell.suggest` for a host that computes the corrections without holding the shell
    /// (Hunspell's search takes 150 ms or more a word, and every other request would wait):
    /// checks and parses the request like [`Self::handle_rpc`] and returns either the answer or a
    /// [`crate::SpellSuggestJob`] to run anywhere, whose corrections go to
    /// [`Self::finish_spell_suggest`].
    pub fn plan_spell_suggest(
        &mut self,
        params: JsonValue,
    ) -> Result<crate::SpellSuggestPlan, RpcError> {
        const METHOD: &str = "spell.suggest";
        self.expire_secrets();
        self.check_rpc_allowed(METHOD)?;
        let p: SpellSuggestParams = parse_params::<rpc_method::SpellSuggest>(METHOD, params)?;
        if self.open.is_none() {
            return Err(RpcError::vault_not_open());
        }
        self.spell.plan_suggest(&p)
    }

    /// The answer of a `spell.suggest` planned by [`Self::plan_spell_suggest`], with the
    /// corrections its job computed (remembered for the word unless the spelling setup changed
    /// meanwhile). Refused when the app was locked or the notebook closed while the job ran.
    pub fn finish_spell_suggest(
        &mut self,
        job: crate::SpellSuggestJob,
        suggestions: Vec<String>,
    ) -> Result<JsonValue, RpcError> {
        const METHOD: &str = "spell.suggest";
        self.expire_secrets();
        self.check_rpc_allowed(METHOD)?;
        if self.open.is_none() {
            return Err(RpcError::vault_not_open());
        }
        reply::<rpc_method::SpellSuggest>(METHOD, self.spell.finish_suggest(job, suggestions))
    }

    pub(super) fn editor_open(
        &mut self,
        params: &EditorOpenParams,
    ) -> Result<EditorStateResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let today = self.clock.now_local().date();
        let language = self.settings.language;

        if is_encrypted_note_path(&norm) {
            let Some((mut content, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(EditorStateResult {
                    page_id: norm,
                    mode: NoteMode::Document,
                    blocks: Vec::new(),
                    source: String::new(),
                    draft_kept_as: None,
                    focus: None,
                    locked: true,
                    changes: Vec::new(),
                });
            };
            let dialect = dialect_config(self.require_vault()?.vault.config());
            let current_mode: NoteMode = resolve_note_mode(&content, false, &dialect).mode.into();
            let mut effective_mode = current_mode;
            if let Some(target_mode) = params.mode
                && target_mode != current_mode
            {
                let updated = set_note_mode_key(&content, Some(target_mode.into()));
                if updated != content {
                    let _ = self.encrypt_and_write_unlocked_note(&norm, &updated)?;
                    content = updated;
                }
                effective_mode = target_mode;
            }
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let blocks = session.to_editor_blocks(None, today, language);
            return Ok(EditorStateResult {
                page_id: norm,
                mode: effective_mode,
                blocks,
                source: content,
                draft_kept_as: None,
                focus: None,
                locked: false,
                changes: Vec::new(),
            });
        }

        let (now, locale) = self.now_and_locale();
        self.prime_unwritten_path(&norm);
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let dialect = dialect_config(open.vault.config());
        let is_journal = journal_date_from_path(&norm, &dialect).is_some();

        // A journal day without a note opens as what it starts with (`crate::unwritten`).
        let mut content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;

        let current_mode: NoteMode = resolve_note_mode(&content, is_journal, &dialect)
            .mode
            .into();
        let mut effective_mode = current_mode;
        if let Some(target_mode) = params.mode
            && target_mode != current_mode
        {
            let mut updated = set_note_mode_key(&content, Some(target_mode.into()));
            if updated != content {
                // The switch writes the note: read it again strictly, as `content` is decoded
                // lossily (for looking only) and a file that is not UTF-8 must not be written.
                let strict = self
                    .unwritten
                    .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
                    .text;
                updated = set_note_mode_key(&strict, Some(target_mode.into()));
                if !open.vault.write_text(&norm, &updated, ChangeSource::User) {
                    return Err(RpcError::io(open.vault.error_string().to_string()));
                }
                open.sync_events();
                content = updated;
            }
            effective_mode = target_mode;
        }

        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        let blocks = session.to_editor_blocks(open.index.note(&norm), today, language);

        Ok(EditorStateResult {
            page_id: norm,
            mode: effective_mode,
            blocks,
            source: content,
            draft_kept_as: None,
            focus: None,
            locked: false,
            changes: Vec::new(),
        })
    }

    pub(super) fn editor_blocks(
        &mut self,
        raw_page_id: &str,
    ) -> Result<EditorStateResult, RpcError> {
        let norm = normalize_page_id(raw_page_id)?;
        let today = self.clock.now_local().date();
        let language = self.settings.language;

        if is_encrypted_note_path(&norm) {
            let Some((content, _)) = self.resolve_unlocked_encrypted_note(&norm)? else {
                return Ok(EditorStateResult {
                    page_id: norm,
                    mode: NoteMode::Document,
                    blocks: Vec::new(),
                    source: String::new(),
                    draft_kept_as: None,
                    focus: None,
                    locked: true,
                    changes: Vec::new(),
                });
            };
            let dialect = dialect_config(self.require_vault()?.vault.config());
            let mode: NoteMode = resolve_note_mode(&content, false, &dialect).mode.into();
            let session = self
                .sessions
                .entry(norm.clone())
                .or_insert_with(|| PageEditorSession::from_source(&content));
            session.sync_from_source(&content);
            let blocks = session.to_editor_blocks(None, today, language);
            return Ok(EditorStateResult {
                page_id: norm,
                mode,
                blocks,
                source: content,
                draft_kept_as: None,
                focus: None,
                locked: false,
                changes: Vec::new(),
            });
        }

        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let content = self
            .unwritten
            .read_or_start(&mut open.vault, &norm, &now, locale)
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?
            .text;
        let dialect = dialect_config(open.vault.config());
        let is_journal = journal_date_from_path(&norm, &dialect).is_some();
        let mode: NoteMode = resolve_note_mode(&content, is_journal, &dialect)
            .mode
            .into();
        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&content));
        session.sync_from_source(&content);
        let blocks = session.to_editor_blocks(open.index.note(&norm), today, language);

        Ok(EditorStateResult {
            page_id: norm,
            mode,
            blocks,
            source: content,
            draft_kept_as: None,
            focus: None,
            locked: false,
            changes: Vec::new(),
        })
    }

    pub(super) fn editor_command(
        &mut self,
        params: &EditorCommandParams,
    ) -> Result<EditorStateResult, RpcError> {
        let norm = normalize_page_id(&params.page_id)?;
        let today = self.clock.now_local().date();
        let language = self.settings.language;

        if is_encrypted_note_path(&norm) {
            let replaces_all = matches!(params.command, EditorCommand::ReplaceSource { .. });
            let dialect = dialect_config(self.require_vault()?.vault.config());
            let mut attempts = 0;
            // The session as it was before the last attempt.
            let mut before;
            let outcome = loop {
                attempts += 1;
                let existing = self.encrypted_text_to_change(&norm)?;
                if replaces_all {
                    self.refuse_whole_text_when_locked(&norm)?;
                }
                let current_mode: NoteMode =
                    resolve_note_mode(&existing, false, &dialect).mode.into();
                let session = self
                    .sessions
                    .entry(norm.clone())
                    .or_insert_with(|| PageEditorSession::from_source(&existing));
                session.sync_from_source(&existing);
                before = session.clone();
                let outcome = session.apply_command(&params.command, current_mode, today)?;
                if !outcome.source_changed {
                    break outcome;
                }
                let Err(err) = self.encrypt_and_write_unlocked_note(&norm, &outcome.source) else {
                    let vault_path = self.require_vault()?.vault.root_path().to_string();
                    self.emit(ShellEvent::VaultChanged {
                        vault_path,
                        reason: VaultChangeReason::Pages,
                    });
                    break outcome;
                };
                // (As below. A note that got locked meanwhile has no session any more.)
                if let Some(session) = self.sessions.get_mut(&norm) {
                    *session = before;
                }
                // A sync wrote the note between the read and the write: the command is for the
                // note as it is now, unless it brings a whole text made of the old one.
                if err.conflict.is_none() || replaces_all || attempts >= WRITE_ATTEMPTS {
                    return Err(err);
                }
            };
            let new_mode: NoteMode = resolve_note_mode(&outcome.source, false, &dialect)
                .mode
                .into();
            // (Saved after the time was over: the note is locked, and no answer holds its text.)
            let locked = self.security.unlocked_note(&norm).is_none();
            let (blocks, source, changes) = if locked {
                Default::default()
            } else {
                let session = self.sessions.get(&norm);
                let blocks = session.map(|s| s.to_editor_blocks(None, today, language));
                let changes = session.map(|s| s.changes_since(&before));
                (
                    blocks.unwrap_or_default(),
                    outcome.source,
                    changes.unwrap_or_default(),
                )
            };
            return Ok(EditorStateResult {
                page_id: norm,
                mode: new_mode,
                blocks,
                draft_kept_as: outcome.draft_kept_as,
                focus: outcome.focus,
                source,
                locked,
                changes,
            });
        }

        let (now, locale) = self.now_and_locale();
        let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
        let dialect = dialect_config(open.vault.config());
        let is_journal = journal_date_from_path(&norm, &dialect).is_some();

        // A journal day without a note is edited from what it starts with, and the first
        // change writes its file (`crate::unwritten`). Strict: a file that is not UTF-8 or cannot
        // be read is refused, never written back with U+FFFD in its letters or taken for empty.
        let existing = self
            .unwritten
            .read_utf8_or_start(&mut open.vault, &norm, &now, locale)?
            .text;

        let current_mode: NoteMode = resolve_note_mode(&existing, is_journal, &dialect)
            .mode
            .into();
        let session = self
            .sessions
            .entry(norm.clone())
            .or_insert_with(|| PageEditorSession::from_source(&existing));
        session.sync_from_source(&existing);

        // A change that cannot be written is none: the blocks keep their ids, and the undo its steps.
        let before = session.clone();
        let outcome = session.apply_command(&params.command, current_mode, today)?;
        if outcome.source_changed {
            open.vault.set_history_reason("edit");
            let wrote = open
                .vault
                .write_text(&norm, &outcome.source, ChangeSource::User);
            open.vault.set_history_reason("");
            if !wrote {
                *session = before;
                return Err(RpcError::io(open.vault.error_string().to_string()));
            }
            open.sync_events();
        }

        let new_mode: NoteMode = resolve_note_mode(&outcome.source, is_journal, &dialect)
            .mode
            .into();
        let blocks = session.to_editor_blocks(open.index.note(&norm), today, language);
        let changes = session.changes_since(&before);
        let vault_path = open.vault.root_path().to_string();

        if outcome.source_changed {
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: if is_journal {
                    VaultChangeReason::Journal
                } else {
                    VaultChangeReason::Pages
                },
            });
        }

        Ok(EditorStateResult {
            page_id: norm,
            mode: new_mode,
            blocks,
            draft_kept_as: outcome.draft_kept_as,
            focus: outcome.focus,
            source: outcome.source,
            locked: false,
            changes,
        })
    }

    pub(super) fn run_command(
        &mut self,
        params: &CommandsRunParams,
    ) -> Result<CommandRunResult, RpcError> {
        let id = params.command_id.trim();
        if let Some(ext_id) = required_extension_for_command(id, self.platform) {
            let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
            if !is_extension_enabled_for_vault(&self.extension_enabled, vault_root, ext_id, None) {
                return Err(extension_disabled_error(ext_id, self.settings.language));
            }
        }
        self.recent_command_ids.retain(|existing| existing != id);
        self.recent_command_ids.insert(0, id.to_string());
        self.recent_command_ids.truncate(8);

        let nav_dest = match id {
            "go-journal" => Some(DestinationKind::Journal),
            "go-tasks" => Some(DestinationKind::Tasks),
            "go-calendar" => Some(DestinationKind::Calendar),
            "go-flashcards" => Some(DestinationKind::Flashcards),
            "go-habits" => Some(DestinationKind::Habits),
            "go-gym" => Some(DestinationKind::Gym),
            "go-canvas" => Some(DestinationKind::Canvas),
            "go-bases" => Some(DestinationKind::Bases),
            "go-web-viewer" => Some(DestinationKind::WebViewer),
            "go-all-pages" => Some(DestinationKind::AllPages),
            "go-tags" => Some(DestinationKind::Tags),
            "go-graph" => Some(DestinationKind::Graph),
            "go-search" => Some(DestinationKind::Search),
            "go-attachments" => Some(DestinationKind::Attachments),
            "go-agents" => Some(DestinationKind::Agents),
            "go-projects" => Some(DestinationKind::Projects),
            "go-extensions" => Some(DestinationKind::Extensions),
            "go-settings" => Some(DestinationKind::Settings),
            _ => None,
        };
        if let Some(dest) = nav_dest {
            let target = NavigateTarget::destination(dest);
            self.emit(ShellEvent::Navigate {
                target: target.clone(),
            });
            return Ok(CommandRunResult {
                ok: true,
                message: None,
                navigate: Some(target),
            });
        }

        match id {
            "new-page" => {
                let created = self.page_create(&PageCreateParams {
                    title: params.argument.clone(),
                    folder_id: None,
                    mode: None,
                })?;
                let target = NavigateTarget::page(created.id);
                self.emit(ShellEvent::Navigate {
                    target: target.clone(),
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: Some(target),
                })
            }
            "new-folder" => {
                if let Some(name) = params
                    .argument
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let created = self.folder_create(&FolderCreateParams {
                        name: name.to_string(),
                        parent_folder_id: None,
                    })?;
                    Ok(CommandRunResult {
                        ok: true,
                        message: Some(created.path),
                        navigate: None,
                    })
                } else {
                    Ok(CommandRunResult {
                        ok: true,
                        message: None,
                        navigate: None,
                    })
                }
            }
            "new-tab" => {
                let target = NavigateTarget::destination(DestinationKind::AllPages);
                let _ = self.tabs_open(TabsOpenParams {
                    target: target.clone(),
                    title: None,
                    activate: Some(true),
                    replace: None,
                });
                self.emit(ShellEvent::Navigate {
                    target: target.clone(),
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: Some(target),
                })
            }
            "move-page" => Ok(CommandRunResult {
                ok: true,
                message: None,
                navigate: None,
            }),
            "unique-note" => {
                let now = self.clock.now_local();
                let fs = Arc::clone(&self.fs);
                let (created_path, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let path = create_unique_note_path(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        now,
                        params.argument.as_deref(),
                        None,
                        None,
                    )?;
                    (path, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                let target = NavigateTarget::page(created_path);
                self.emit(ShellEvent::Navigate {
                    target: target.clone(),
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: Some(target),
                })
            }
            "random-note" => {
                self.id_counter = self.id_counter.wrapping_add(1);
                let seed = self
                    .clock
                    .monotonic_ms()
                    .wrapping_add(self.id_counter.wrapping_mul(2_654_435_761));
                let picked = {
                    let open = self.require_vault()?;
                    pick_random_page(&open.index, &PageRandomParams::default(), seed)
                };
                if let Some(pid) = picked.page_id {
                    let target = NavigateTarget::page(pid);
                    self.emit(ShellEvent::Navigate {
                        target: target.clone(),
                    });
                    Ok(CommandRunResult {
                        ok: true,
                        message: None,
                        navigate: Some(target),
                    })
                } else {
                    Ok(CommandRunResult {
                        ok: false,
                        message: Some("No pages found".to_string()),
                        navigate: None,
                    })
                }
            }
            "toggle-theme" => {
                let next_dark = !self.settings.dark;
                let _ = self.set_appearance(&AppearanceParams {
                    dark: Some(next_dark),
                    ..AppearanceParams::default()
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: None,
                })
            }
            "toggle-outline-style" => {
                let next_style = match self.settings.outline_style {
                    crate::protocol::OutlineStyle::Dots => crate::protocol::OutlineStyle::Lines,
                    crate::protocol::OutlineStyle::Lines => crate::protocol::OutlineStyle::Dots,
                };
                let _ = self.set_appearance(&AppearanceParams {
                    outline_style: Some(next_style),
                    ..AppearanceParams::default()
                });
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: None,
                })
            }
            "toggle-focus" => Ok(CommandRunResult {
                ok: true,
                message: Some(
                    match self.settings.language {
                        UiLanguage::Pl => "Przełączono tryb skupienia",
                        UiLanguage::En => "Toggled focus mode",
                        UiLanguage::De => "Fokusmodus umgeschaltet",
                    }
                    .to_string(),
                ),
                navigate: None,
            }),
            "sync-now" => {
                let _ = self.trigger_sync();
                Ok(CommandRunResult {
                    ok: true,
                    message: None,
                    navigate: None,
                })
            }
            "backup-now" => {
                let res = self.backups_create()?;
                Ok(CommandRunResult {
                    ok: res.created,
                    message: Some(res.message),
                    navigate: None,
                })
            }
            "switch-vault" => Ok(CommandRunResult {
                ok: true,
                message: None,
                navigate: None,
            }),
            // The documentation is another notebook, and no command leaves the open one: a host
            // with windows has them save what is typed in it before a `vault` method does.
            "open-docs" => Err(RpcError::new(
                "refused",
                "The documentation is a notebook of its own: open it with vault.openDocs",
            )),
            _ => Err(RpcError::not_found(format!("Unknown command: {id}"))),
        }
    }

    /// Clears Vim text state after a lock, including any active Ex/search command line that
    /// `brulion_vim::Engine::forget_text` leaves behind.
    pub(super) fn forget_vim_text(&mut self) {
        self.vim_session.forget_text();
        if self.vim_holds_encrypted_text && self.vim_command_line_active {
            self.vim_session.reset(&VimResetParams { mode: None });
            self.vim_command_line_active = false;
        }
        self.vim_holds_encrypted_text = false;
    }

    /// Whether a key brought Vim the text of an encrypted note that is locked: a window sends the
    /// text it still shows, and that key may be what finds the time over (`notes_just_locked`). No
    /// later lock would take the text out again.
    pub(super) fn is_key_of_locked_note(
        &self,
        params: &VimFeedParams,
        notes_just_locked: bool,
    ) -> bool {
        match params.page_id.as_deref() {
            Some(page) => {
                is_encrypted_note_path(page)
                    && normalize_page_id(page)
                        .is_ok_and(|norm| self.security.unlocked_note(&norm).is_none())
            }
            // Nothing says whose text it is. Later ones may be somebody typing in another note.
            None => notes_just_locked,
        }
    }

    pub(super) fn dispatch_editor_commands(
        &mut self,
        method: &str,
        params: JsonValue,
        notes_just_locked: bool,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "editor.open" => {
                let p: EditorOpenParams = parse_params::<rpc_method::EditorOpen>(method, params)?;
                reply::<rpc_method::EditorOpen>(method, self.editor_open(&p)?)
            }
            "editor.blocks" => {
                let p: PageIdParams = parse_params::<rpc_method::EditorBlocks>(method, params)?;
                reply::<rpc_method::EditorBlocks>(method, self.editor_blocks(&p.page_id)?)
            }
            "editor.command" => {
                let p: EditorCommandParams =
                    parse_params::<rpc_method::EditorCommand>(method, params)?;
                reply::<rpc_method::EditorCommand>(method, self.editor_command(&p)?)
            }
            "commands.list" => {
                let p: CommandsListParams =
                    parse_optional_params::<rpc_method::CommandsList>(method, params)?;
                let vault_root = self.open.as_ref().map(|o| o.vault.root_path());
                reply::<rpc_method::CommandsList>(
                    method,
                    build_commands_list(
                        &self.settings,
                        p.query.as_deref(),
                        &self.recent_command_ids,
                        self.is_in_docs_vault(),
                        &self.extension_enabled,
                        vault_root,
                        self.platform,
                    ),
                )
            }
            "commands.run" => {
                let p: CommandsRunParams = parse_params::<rpc_method::CommandsRun>(method, params)?;
                reply::<rpc_method::CommandsRun>(method, self.run_command(&p)?)
            }
            "dates.parse" => {
                let p: DatesParseParams = parse_params::<rpc_method::DatesParse>(method, params)?;
                reply::<rpc_method::DatesParse>(
                    method,
                    parse_date_phrase(
                        &p,
                        self.clock.now_local(),
                        &self.time_zone,
                        self.settings.language,
                    ),
                )
            }
            "vim.feed" => {
                let p: VimFeedParams = parse_params::<rpc_method::VimFeed>(method, params)?;
                let answer = self.vim_session.feed(&p);
                self.vim_holds_encrypted_text |=
                    p.page_id.as_deref().is_none_or(is_encrypted_note_path);
                self.vim_command_line_active = !answer.command_buffer.is_empty()
                    && answer.status_text == answer.command_buffer;
                if self.is_key_of_locked_note(&p, notes_just_locked) {
                    self.forget_vim_text();
                    if !answer.command_buffer.is_empty() && answer.mode == "normal" {
                        self.vim_session.reset(&VimResetParams { mode: None });
                        self.vim_command_line_active = false;
                    }
                }
                reply::<rpc_method::VimFeed>(method, answer)
            }
            "vim.reset" => {
                let p: VimResetParams =
                    parse_optional_params::<rpc_method::VimReset>(method, params)?;
                self.vim_command_line_active = false;
                reply::<rpc_method::VimReset>(method, self.vim_session.reset(&p))
            }
            "comments.list" => {
                let p: PageIdParams = parse_params::<rpc_method::CommentsList>(method, params)?;
                let tz = self.time_zone.clone();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::CommentsList>(
                    method,
                    list_page_comments(&mut open.vault, &p.page_id, &tz)?,
                )
            }
            "comments.add" => {
                let p: CommentsAddParams = parse_params::<rpc_method::CommentsAdd>(method, params)?;
                let now_local = self.clock.now_local();
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res =
                        add_page_comment(&mut open.vault, &mut open.index, &p, now_local, &tz)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::CommentsAdd>(method, result)
            }
            "comments.resolve" => {
                let p: CommentsResolveParams =
                    parse_params::<rpc_method::CommentsResolve>(method, params)?;
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = resolve_page_comment(&mut open.vault, &mut open.index, &p, &tz)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::CommentsResolve>(method, result)
            }
            "comments.delete" => {
                let p: CommentsDeleteParams =
                    parse_params::<rpc_method::CommentsDelete>(method, params)?;
                let tz = self.time_zone.clone();
                let (result, vault_path) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = delete_page_comment(&mut open.vault, &mut open.index, &p, &tz)?;
                    (res, open.vault.root_path().to_string())
                };
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Pages,
                });
                reply::<rpc_method::CommentsDelete>(method, result)
            }
            "spell.check" => {
                let p: SpellCheckParams = parse_params::<rpc_method::SpellCheck>(method, params)?;
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SpellCheck>(method, self.spell.check_text(&p, &open.index))
            }
            "spell.checkBatch" => {
                let p: SpellCheckBatchParams =
                    parse_params::<rpc_method::SpellCheckBatch>(method, params)?;
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::SpellCheckBatch>(
                    method,
                    self.spell.check_batch(&p, &open.index)?,
                )
            }
            "spell.suggest" => match self.plan_spell_suggest(params)? {
                crate::SpellSuggestPlan::Ready(result) => {
                    reply::<rpc_method::SpellSuggest>(method, result)
                }
                crate::SpellSuggestPlan::Compute(job) => {
                    let suggestions = job.run();
                    self.finish_spell_suggest(job, suggestions)
                }
            },
            "spell.addWord" => {
                let p: SpellWordParams = parse_params::<rpc_method::SpellAddWord>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let res = self.spell.add_word(&mut open.vault, &p.word)?;
                self.bump_state_revision();
                reply::<rpc_method::SpellAddWord>(method, res)
            }
            "spell.ignoreWord" => {
                let p: SpellWordParams =
                    parse_params::<rpc_method::SpellIgnoreWord>(method, params)?;
                let res = self.spell.ignore_word(&p.word)?;
                self.bump_state_revision();
                reply::<rpc_method::SpellIgnoreWord>(method, res)
            }
            "spell.getConfig" => {
                reply::<rpc_method::SpellGetConfig>(method, self.spell.config_snapshot())
            }
            "spell.setConfig" => {
                let p: SpellSetConfigParams =
                    parse_optional_params::<rpc_method::SpellSetConfig>(method, params)?;
                let vault = self.open.as_mut().map(|o| &mut o.vault);
                let res = self.spell.set_config(&p, vault)?;
                self.bump_state_revision();
                reply::<rpc_method::SpellSetConfig>(method, res)
            }
            "writing.presets" => reply::<rpc_method::WritingPresets>(
                method,
                crate::spell_writing::get_writing_presets(),
            ),
            "writing.diff" => {
                let p: WritingDiffParams = parse_params::<rpc_method::WritingDiff>(method, params)?;
                reply::<rpc_method::WritingDiff>(
                    method,
                    crate::spell_writing::compute_writing_diff(&p),
                )
            }
            "writing.request" => {
                let p: WritingRunParams =
                    parse_params::<rpc_method::WritingRequest>(method, params)?;
                reply::<rpc_method::WritingRequest>(
                    method,
                    crate::spell_writing::writing_request(&p),
                )
            }
            "writing.finish" => {
                let p: WritingRunParams =
                    parse_params::<rpc_method::WritingFinish>(method, params)?;
                reply::<rpc_method::WritingFinish>(method, crate::spell_writing::writing_finish(&p))
            }
            "editor.blockRefs" => {
                let p: EditorBlocksParams =
                    parse_optional_params::<rpc_method::EditorBlockRefs>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::EditorBlockRefs>(
                    method,
                    crate::spell_writing::list_vault_block_refs(&mut open.vault, &open.index, &p),
                )
            }
            "editor.headings" => {
                let p: EditorHeadingsParams =
                    parse_optional_params::<rpc_method::EditorHeadings>(method, params)?;
                let open = self.open.as_ref().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::EditorHeadings>(
                    method,
                    crate::spell_writing::list_vault_headings(&open.vault, &open.index, &p),
                )
            }
            "editor.inputRule" => {
                let p: EditorInputRuleParams =
                    parse_params::<rpc_method::EditorInputRule>(method, params)?;
                let ext_rules = self
                    .current_extension_overlay(self.settings.dark)
                    .input_rules;
                reply::<rpc_method::EditorInputRule>(
                    method,
                    crate::spell_writing::evaluate_input_rule_with_extensions(&p, &ext_rules),
                )
            }
            "editor.pasteHtml" => {
                let p: EditorPasteHtmlParams =
                    parse_params::<rpc_method::EditorPasteHtml>(method, params)?;
                reply::<rpc_method::EditorPasteHtml>(method, crate::html_paste::paste_html(&p))
            }
            "table.mutate" => {
                let p: TableMutateParams = parse_params::<rpc_method::TableMutate>(method, params)?;
                let locale = self.settings.language.to_dates_locale();
                let today = Some(self.clock.now_local().date());
                let norm = normalize_page_id(&p.page_id)?;
                let (current_content, _) = self.page_text_for_write(&norm)?;
                let edit = crate::editor_views_m6b::mutate_markdown_table_with_options(
                    &current_content,
                    p.table_index,
                    &p.op,
                    locale,
                    today,
                )
                .map_err(|err| match err.code.as_str() {
                    "conflict" => {
                        RpcError::page_conflict(&p.page_id, &current_content, err.message)
                    }
                    _ => err,
                })?;
                let page = self.page_write(&PageWriteParams {
                    page_id: p.page_id.clone(),
                    content: edit.content,
                    title: None,
                    base_content: Some(current_content.clone()),
                    vault_path: None,
                })?;
                let rich_blocks = self.page_rich_blocks(&p.page_id)?;
                reply::<rpc_method::TableMutate>(
                    method,
                    TableMutateResult {
                        page,
                        rich_blocks,
                        draft_kept_beside: edit.draft_kept_beside,
                    },
                )
            }
            "table.exportCsv" => {
                let p: TableExportCsvParams =
                    parse_params::<rpc_method::TableExportCsv>(method, params)?;
                let locale = self.settings.language.to_dates_locale();
                let sep = p
                    .separator
                    .as_deref()
                    .and_then(|s| s.chars().next())
                    .unwrap_or(',');
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let content = open
                    .vault
                    .read_text(&p.page_id)
                    .ok_or_else(|| RpcError::not_found(format!("Page not found: {}", p.page_id)))?;
                reply::<rpc_method::TableExportCsv>(
                    method,
                    crate::editor_views_m6b::export_markdown_table_csv(
                        &content,
                        p.table_index,
                        locale,
                        sep,
                    )?,
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
