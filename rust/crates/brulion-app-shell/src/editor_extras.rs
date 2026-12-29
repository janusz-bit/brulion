//! Wave 9 editor power features & drawing services for [`crate::AppShell`]:
//! - Natural-language date/time/reminder phrase parsing (`dates.parse` via `brulion-dates`)
//! - Stateful modal Vim editing (`vim.feed`, `vim.reset` via `brulion-vim`)
//! - Threaded note comments persisted under `.brulion/comments/` (`comments.*` via `brulion-comments`)
//! - Live custom theme pages (`themes.list`, `themes.apply` via `brulion-extensions::themepage`)
//! - Persistent interactive SVG drawings & Excalidraw import (`drawing.*` via `brulion-drawing`)

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::io::Read as _;

use brulion_comments::{Comment, CommentStore, comment_file};
use brulion_dates::{Now, Weekday, clock_time, format_human, iso_date, parse_natural_date};
use brulion_drawing::backdrop::backdrop_index;
use brulion_drawing::drawingfile::{
    DrawingFile, FileFormat, new_drawing_file, read_drawing_file, reads_back, write_copy,
    write_into_file,
};
use brulion_drawing::edit::{random_edit_stamp, stamp};
use brulion_drawing::excalidraw::{arrowhead_name, element_from_json};
use brulion_drawing::excalidrawmd::{
    EMBEDDED_FILE_KEY, PICTURE_HEAD_BYTES, embedded_file_entry, embedded_files, picture_mime,
    plugin_text_id,
};
use brulion_drawing::geom::Rect;
use brulion_drawing::model::{
    Arrowhead, Background, Drawing, Element, ElementType, PaperTheme, ReadError, StrokeStyle, Tool,
    normalize_stroke,
};
use brulion_drawing::palette::FALLBACK_INK;
use brulion_drawing::stroke::{StrokePoint, outline_options, outline_to_svg_path, stroke_outline};
use brulion_drawing::svgcost::is_drawn_in_time;
use brulion_drawing::svgwrite::{picture_rect, safe_color, safe_data_url};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::themepage::{
    ThemeIssue, ThemeIssueKind, is_theme_page, parse_theme_page, theme_description,
};
use brulion_index::VaultIndex;
use brulion_markdown::{ParsedNote, is_encrypted_note_path, parse_note};
use brulion_notebook::dialect_config;
use brulion_qtjson::Value as QtJsonValue;
use brulion_text::fnv1a64_hex;
use brulion_util::paths;
use brulion_util::unicode::{is_mark, nfc};
use brulion_vault::{ChangeSource, Vault, WriteOutcome};
use brulion_vim::{
    Buffer, Change, Engine, Key, Message, Mode, Position, Register, SelectionShape, Shared,
    TextBuffer, key as vim_key, keys_from_notation, modifier as vim_mod,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::protocol::{
    CommentItemDto, CommentListResult, CommentThreadDto, CommentsAddParams, CommentsDeleteParams,
    CommentsResolveParams, DatesParseParams, DatesParseResult, DrawingElementDto,
    DrawingElementKind, DrawingImportExcalidrawParams, DrawingImportExcalidrawResult,
    DrawingListResult, DrawingPointDto, DrawingReadParams, DrawingSaveParams, DrawingSaveResult,
    DrawingSceneDto, DrawingSummaryDto, RpcError, ThemePageDto, ThemesListResult, UiLanguage,
    VimFeedParams, VimFeedResult, VimPositionDto, VimResetParams, VimResetResult,
};
use crate::theme::theme_layer_css_variables;
use crate::unwritten::{on_disk, read_utf8_for_edit};
use crate::utf16::{byte_to_utf16_offset, utf16_to_byte_offset};
use crate::vault_ops::sync_vault_events;

const DEFAULT_DRAWING_WIDTH: f64 = 960.0;
const DEFAULT_DRAWING_HEIGHT: f64 = 600.0;
/// The paper of a drawing that says none, as the board shows it.
const DEFAULT_PAPER_PATTERN: &str = "blank";
const DEFAULT_PAPER_SPACING: f64 = 24.0;
const MAX_DRAWING_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DRAWING_ELEMENTS: usize = 5_000;
/// How much [`DrawingBases`] keeps in memory: several of the largest drawings.
const MAX_DRAWING_BASES_BYTES: usize = 4 * MAX_DRAWING_BYTES as usize;
/// How often a write looks again at a file another program keeps changing.
const DRAWING_WRITE_TRIES: usize = 5;

// ---- Natural-Language Date Parser (`dates.parse`) -----------------------------------------------

/// Parse a natural-language date/time phrase in Polish, English, or German anchored at `now`.
pub fn parse_date_phrase(
    params: &DatesParseParams,
    now_local: DateTime,
    time_zone: &TimeZone,
    default_language: UiLanguage,
) -> DatesParseResult {
    let trimmed = params.phrase.trim();
    if trimmed.is_empty() {
        return DatesParseResult {
            matched: false,
            iso_date: None,
            time: None,
            label: String::new(),
            markdown_token: String::new(),
            reminder_token: String::new(),
            alarm_token: String::new(),
        };
    }

    let locale = params.locale.unwrap_or(default_language).to_dates_locale();
    let now = Now::new(now_local, time_zone.clone());
    let Some(found) = parse_natural_date(trimmed, &now, Weekday::Monday, locale) else {
        return DatesParseResult {
            matched: false,
            iso_date: None,
            time: None,
            label: String::new(),
            markdown_token: String::new(),
            reminder_token: String::new(),
            alarm_token: String::new(),
        };
    };

    let iso = iso_date(found.spec.date);
    let time = found.spec.time.map(clock_time);
    let label = format_human(&found.spec, locale, Some(now.date()));
    let markdown_token = format!("[[{iso}]]");
    let reminder_token = match &time {
        Some(t) => format!("⏰ {iso} {t}"),
        None => format!("⏰ {iso}"),
    };
    let alarm_token = match &time {
        Some(t) => format!("⏰! {iso} {t}"),
        None => format!("⏰! {iso} 09:00"),
    };

    DatesParseResult {
        matched: true,
        iso_date: Some(iso),
        time,
        label,
        markdown_token,
        reminder_token,
        alarm_token,
    }
}

// ---- Stateful Vim Mode Session (`vim.feed`, `vim.reset`) ----------------------------------------

/// `Send`-safe snapshot of `brulion_vim::Shared` state (registers, search, change, history)
/// excluding the non-`Send` clipboard callbacks so [`crate::AppShell`] remains `Send` for Tauri.
#[derive(Debug, Default)]
struct VimSharedSnapshot {
    registers: HashMap<char, Register>,
    unnamed: Register,
    last_search: String,
    last_search_forward: bool,
    last_substitute: String,
    last_replacement: String,
    last_inserted: String,
    last_macro: Option<char>,
    last_command: String,
    search_history: Vec<String>,
    command_history: Vec<String>,
    last_find: Option<char>,
    last_find_char: String,
    last_change: Change,
}

impl VimSharedSnapshot {
    fn to_shared(&self) -> Shared {
        let mut shared = Shared::new();
        shared.last_search = self.last_search.clone();
        shared.last_search_forward = self.last_search_forward;
        shared.last_substitute = self.last_substitute.clone();
        shared.last_replacement = self.last_replacement.clone();
        shared.last_inserted = self.last_inserted.clone();
        shared.last_macro = self.last_macro;
        shared.last_command = self.last_command.clone();
        shared.search_history = self.search_history.clone();
        shared.command_history = self.command_history.clone();
        shared.last_find = self.last_find;
        shared.last_find_char = self.last_find_char.clone();
        shared.last_change = self.last_change.clone();

        for ch in tracked_register_names() {
            if let Some(reg) = self.registers.get(&ch)
                && !reg.is_empty()
            {
                shared.yanked(Some(ch), reg);
            }
        }
        if !self.unnamed.is_empty() {
            let mut matched_source: Option<char> = None;
            for ch in ['0', '1', '-'] {
                if self.registers.get(&ch) == Some(&self.unnamed) {
                    matched_source = Some(ch);
                    break;
                }
            }
            if matched_source.is_none() {
                for ch in 'a'..='z' {
                    if self.registers.get(&ch) == Some(&self.unnamed) {
                        matched_source = Some(ch);
                        break;
                    }
                }
            }
            if let Some(source) = matched_source {
                shared.yanked(Some(source), &self.unnamed);
            } else {
                shared.yanked(None, &self.unnamed);
            }
        }
        shared
    }

    fn capture(&mut self, shared: &Shared) {
        self.last_search = shared.last_search.clone();
        self.last_search_forward = shared.last_search_forward;
        self.last_substitute = shared.last_substitute.clone();
        self.last_replacement = shared.last_replacement.clone();
        self.last_inserted = shared.last_inserted.clone();
        self.last_macro = shared.last_macro;
        self.last_command = shared.last_command.clone();
        self.search_history = shared.search_history.clone();
        self.command_history = shared.command_history.clone();
        self.last_find = shared.last_find;
        self.last_find_char = shared.last_find_char.clone();
        self.last_change = shared.last_change.clone();

        self.registers.clear();
        for ch in tracked_register_names() {
            let reg = shared.get(Some(ch));
            if !reg.is_empty() {
                self.registers.insert(ch, reg);
            }
        }
        self.unnamed = shared.get(None);
    }
}

fn tracked_register_names() -> Vec<char> {
    let mut names = Vec::with_capacity(40);
    names.extend('a'..='z');
    names.extend('0'..='9');
    names.push('-');
    names.push('+');
    names.push('*');
    names
}

/// Stateful per-shell Vim editing session powered by [`brulion_vim::Engine`] and [`TextBuffer`].
pub struct VimSession {
    engine: Engine,
    buffer: TextBuffer,
    shared: VimSharedSnapshot,
    /// A key was pressed in an encrypted note since the text was last forgotten.
    holds_encrypted_text: bool,
}

impl Default for VimSession {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for VimSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VimSession")
            .field("mode", &self.engine.mode())
            .field("command_line_active", &self.engine.command_line_active())
            .finish_non_exhaustive()
    }
}

impl VimSession {
    pub fn new() -> Self {
        Self {
            engine: Engine::new(),
            buffer: TextBuffer::new(""),
            shared: VimSharedSnapshot::default(),
            holds_encrypted_text: false,
        }
    }

    /// An encrypted note was locked: when a key was pressed in one, nothing of the text edited so
    /// far stays, in a register, a search or an undo. A register does not say where it is from, so
    /// what came from other notes goes too; the mode stays, as somebody may be typing in one.
    pub fn forget_text(&mut self) {
        if !std::mem::take(&mut self.holds_encrypted_text) {
            return;
        }
        self.engine.forget_text(&mut self.buffer);
        self.buffer.forget();
        self.shared = VimSharedSnapshot::default();
    }

    /// Reset Vim engine back to Normal (or requested Insert) mode.
    pub fn reset(&mut self, params: &VimResetParams) -> VimResetResult {
        self.engine.reset(&mut self.buffer);
        self.engine.clear_message();
        if let Some(mode) = params.mode.as_deref()
            && mode.eq_ignore_ascii_case("insert")
        {
            let mut shared = self.shared.to_shared();
            self.engine.start_insert(&mut self.buffer, &mut shared);
            self.shared.capture(&shared);
        }
        VimResetResult {
            mode: vim_mode_name(self.engine.mode()).to_string(),
        }
    }

    /// Feed a keystroke into the stateful `brulion_vim::Engine` over `TextBuffer`.
    pub fn feed(&mut self, params: &VimFeedParams) -> VimFeedResult {
        self.holds_encrypted_text |= params.page_id.as_deref().is_none_or(is_encrypted_note_path);
        let mut shared = self.shared.to_shared();

        if self.buffer.text() != params.text {
            self.buffer.set_text(&params.text);
        }

        let target_line = params.line.min(self.buffer.line_count().saturating_sub(1));
        let line_text = self.buffer.line(target_line);
        let byte_col = utf16_to_byte_offset(&line_text, params.column);
        let desired_pos = Position::new(target_line, byte_col);
        if self.buffer.cursor() != desired_pos && !self.engine.mode().is_visual() {
            self.buffer.set_cursor(desired_pos);
        }

        if let Some(requested_mode) = params.mode.as_deref() {
            if requested_mode.eq_ignore_ascii_case("insert") && self.engine.mode() != Mode::Insert {
                self.engine.start_insert(&mut self.buffer, &mut shared);
            } else if requested_mode.eq_ignore_ascii_case("normal")
                && self.engine.mode() != Mode::Normal
                && !self.engine.command_line_active()
            {
                self.engine.reset(&mut self.buffer);
                self.buffer.set_cursor(desired_pos);
            }
        }

        self.engine.clear_message();
        let key = dom_key_to_vim_key(
            &params.key,
            params.ctrl.unwrap_or(false),
            params.alt.unwrap_or(false),
            params.shift.unwrap_or(false),
        );
        let handled = self.engine.feed(&mut self.buffer, &mut shared, &key);
        self.shared.capture(&shared);

        let cur = self.buffer.cursor();
        let cur_line_text = self.buffer.line(cur.line);
        let out_col = byte_to_utf16_offset(&cur_line_text, cur.column);

        let (selection_start, selection_end) = if self.buffer.selection_shape()
            != SelectionShape::None
            && self.engine.mode().is_visual()
        {
            let anchor = self.buffer.selection_anchor();
            let (first, second) = if anchor <= cur {
                (anchor, cur)
            } else {
                (cur, anchor)
            };
            let start_line_text = self.buffer.line(first.line);
            let end_line_text = self.buffer.line(second.line);
            let start_col = byte_to_utf16_offset(&start_line_text, first.column);
            let end_col = byte_to_utf16_offset(&end_line_text, second.column);
            (
                Some(VimPositionDto {
                    line: first.line,
                    column: start_col,
                }),
                Some(VimPositionDto {
                    line: second.line,
                    column: end_col,
                }),
            )
        } else {
            (None, None)
        };

        let command_buffer = if self.engine.command_line_active() {
            self.engine.command_line()
        } else {
            self.engine.pending()
        };
        let status_text = format_vim_status(&self.engine, &command_buffer);
        let message = format_vim_message(&self.engine);

        VimFeedResult {
            text: self.buffer.text(),
            line: cur.line,
            column: out_col,
            mode: vim_mode_name(self.engine.mode()).to_string(),
            selection_start,
            selection_end,
            status_text,
            command_buffer,
            handled,
            message,
        }
    }
}

fn vim_mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "normal",
        Mode::Insert => "insert",
        Mode::Replace => "replace",
        Mode::Visual => "visual",
        Mode::VisualLine => "visualLine",
        Mode::VisualBlock => "visualBlock",
    }
}

fn format_vim_status(engine: &Engine, command_buffer: &str) -> String {
    if engine.command_line_active() {
        return engine.command_line();
    }
    match engine.mode() {
        Mode::Normal => {
            if command_buffer.is_empty() {
                "NORMAL".to_string()
            } else {
                format!("NORMAL ({command_buffer})")
            }
        }
        Mode::Insert => "-- INSERT --".to_string(),
        Mode::Replace => "-- REPLACE --".to_string(),
        Mode::Visual => "-- VISUAL --".to_string(),
        Mode::VisualLine => "-- VISUAL LINE --".to_string(),
        Mode::VisualBlock => "-- VISUAL BLOCK --".to_string(),
    }
}

fn format_vim_message(engine: &Engine) -> Option<String> {
    let arg = engine.message_arg();
    let msg = match engine.message() {
        Message::None => return None,
        Message::PatternNotFound => format!("Pattern not found: {arg}"),
        Message::SearchHitBottom => "Search hit BOTTOM, continuing at TOP".to_string(),
        Message::SearchHitTop => "Search hit TOP, continuing at BOTTOM".to_string(),
        Message::Substituted => format!(
            "{} substitution(s) on {} line(s)",
            engine.message_count(),
            engine.message_count2()
        ),
        Message::NotAnEditorCommand => format!("Not an editor command: {arg}"),
        Message::NothingToUndo => "Already at oldest change".to_string(),
        Message::NothingToRedo => "Already at newest change".to_string(),
        Message::RegisterEmpty => format!("Register \"{arg} is empty"),
        Message::MarkNotSet => format!("Mark '{arg}' not set"),
        Message::InvalidRange => "Invalid range".to_string(),
        Message::NotSaved => "Not saved".to_string(),
        Message::Saved => "Saved".to_string(),
        Message::Unsupported => format!("Unsupported command: {arg}"),
        Message::ReadOnly => "Buffer is read-only".to_string(),
        Message::MacroStopped => "Macro stopped".to_string(),
        Message::InvalidPattern => format!("Invalid pattern: {arg}"),
    };
    Some(msg)
}

fn dom_key_to_vim_key(raw: &str, ctrl: bool, alt: bool, shift: bool) -> Key {
    let mut mods = vim_mod::NONE;
    if ctrl {
        mods |= vim_mod::CONTROL;
    }
    if alt {
        mods |= vim_mod::ALT;
    }
    if shift {
        mods |= vim_mod::SHIFT;
    }

    match raw {
        "Escape" | "Esc" | "<Esc>" => return Key::special(vim_key::ESCAPE, mods),
        "Enter" | "Return" | "<CR>" => return Key::special(vim_key::RETURN, mods),
        "Backspace" | "<BS>" => return Key::special(vim_key::BACKSPACE, mods),
        "Delete" | "<Del>" => return Key::special(vim_key::DELETE, mods),
        "Tab" | "<Tab>" => {
            return if shift {
                Key::special(vim_key::BACKTAB, mods)
            } else {
                Key::special(vim_key::TAB, mods)
            };
        }
        "ArrowLeft" | "Left" | "<Left>" => return Key::special(vim_key::LEFT, mods),
        "ArrowRight" | "Right" | "<Right>" => return Key::special(vim_key::RIGHT, mods),
        "ArrowUp" | "Up" | "<Up>" => return Key::special(vim_key::UP, mods),
        "ArrowDown" | "Down" | "<Down>" => return Key::special(vim_key::DOWN, mods),
        "Home" | "<Home>" => return Key::special(vim_key::HOME, mods),
        "End" | "<End>" => return Key::special(vim_key::END, mods),
        "PageUp" | "<PageUp>" => return Key::special(vim_key::PAGE_UP, mods),
        "PageDown" | "<PageDown>" => return Key::special(vim_key::PAGE_DOWN, mods),
        "Insert" | "<Insert>" => return Key::special(vim_key::INSERT, mods),
        _ => {}
    }

    if raw.starts_with('<')
        && raw.ends_with('>')
        && let Some(parsed) = keys_from_notation(raw).into_iter().next()
    {
        return parsed;
    }

    let mut chars = raw.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if ctrl && c == '[' {
            return Key::special(vim_key::BRACKET_LEFT, mods);
        }
        if ctrl && !alt && c.is_ascii_alphabetic() {
            let letter = c.to_ascii_uppercase() as u8 - b'A';
            let mut k = Key::special(vim_key::A + i32::from(letter), mods);
            k.text = char::from(letter + 1).to_string();
            return k;
        }
        if alt && !ctrl && c.is_ascii_alphabetic() {
            let letter = c.to_ascii_uppercase() as u8 - b'A';
            return Key::special(vim_key::A + i32::from(letter), mods);
        }
        let mut k = Key::from_text(raw);
        if shift {
            k.modifiers |= vim_mod::SHIFT;
        }
        return k;
    }

    Key::from_text(raw)
}

// ---- Note Comments (`comments.list`, `comments.add`, `comments.resolve`, `comments.delete`) -----

/// List all threaded comments for `page_id` from `.brulion/comments/`.
pub fn list_page_comments(
    vault: &mut Vault,
    page_id: &str,
    tz: &TimeZone,
) -> Result<CommentListResult, RpcError> {
    let norm = normalize_vault_note_path(page_id)?;
    let threads = {
        let mut store = CommentStore::new(&mut *vault, tz.clone());
        store.threads(&norm)
    };
    let mut quotes: HashMap<String, Option<String>> = HashMap::new();
    for thread in &threads {
        quotes.insert(
            thread.first.id.clone(),
            read_comment_quote(vault, &thread.first.id),
        );
        for reply in &thread.replies {
            quotes.insert(reply.id.clone(), read_comment_quote(vault, &reply.id));
        }
    }

    let open_count = threads.iter().filter(|t| !t.first.resolved).count();
    let dto_threads = threads
        .into_iter()
        .map(|thread| {
            let resolved = thread.first.resolved;
            let root_quote = quotes.get(&thread.first.id).cloned().flatten();
            let root = comment_to_dto(thread.first, root_quote);
            let replies = thread
                .replies
                .into_iter()
                .map(|r| {
                    let q = quotes.get(&r.id).cloned().flatten();
                    comment_to_dto(r, q)
                })
                .collect();
            CommentThreadDto {
                root,
                replies,
                resolved,
            }
        })
        .collect();

    Ok(CommentListResult {
        page_id: norm,
        open_count,
        threads: dto_threads,
    })
}

/// Add a root comment or reply to `page_id` — on the page or on one of its blocks
/// (`params.block_id`) — via `brulion_comments::CommentStore`, in a single write of its file.
pub fn add_page_comment(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &CommentsAddParams,
    now_local: DateTime,
    tz: &TimeZone,
) -> Result<CommentListResult, RpcError> {
    let norm = normalize_vault_note_path(&params.page_id)?;
    let body = params.body.trim();
    if body.is_empty() {
        return Err(RpcError::invalid_params("Comment body cannot be empty"));
    }
    let author = params
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Brulion");
    let reply_to = params.parent_id.as_deref().map(str::trim).unwrap_or("");
    let block = comment_block_id(params.block_id.as_deref())?;
    let quote = params
        .quote
        .as_deref()
        .map(sanitize_single_line)
        .filter(|s| !s.is_empty());
    let extra: Vec<(&str, &str)> = quote.iter().map(|q| ("quote", q.as_str())).collect();

    // One write: the file names its block and carries its quote from the start, so neither the
    // notebook's history nor a sync running meanwhile ever holds the comment without them.
    {
        let mut store = CommentStore::new(&mut *vault, tz.clone());
        store
            .add_with_extra(&norm, block, author, body, reply_to, now_local, &extra)
            .ok_or_else(|| RpcError::io("Failed to persist comment file"))?;
    }

    sync_vault_events(vault, index);
    list_page_comments(vault, &norm, tz)
}

/// Mark a comment thread resolved or open again via `CommentStore::set_resolved`.
pub fn resolve_page_comment(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &CommentsResolveParams,
    tz: &TimeZone,
) -> Result<CommentListResult, RpcError> {
    let norm = normalize_vault_note_path(&params.page_id)?;
    let comment_id = validate_comment_id(&params.comment_id)?;
    let ok = {
        let mut store = CommentStore::new(&mut *vault, tz.clone());
        store.set_resolved(comment_id, params.resolved)
    };
    if !ok {
        return Err(RpcError::not_found(format!(
            "Comment not found: {comment_id}"
        )));
    }
    sync_vault_events(vault, index);
    list_page_comments(vault, &norm, tz)
}

/// Delete a comment file (moving it to vault trash) via `CommentStore::remove`.
pub fn delete_page_comment(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &CommentsDeleteParams,
    tz: &TimeZone,
) -> Result<CommentListResult, RpcError> {
    let norm = normalize_vault_note_path(&params.page_id)?;
    let comment_id = validate_comment_id(&params.comment_id)?;
    let ok = {
        let mut store = CommentStore::new(&mut *vault, tz.clone());
        store.remove(comment_id)
    };
    if !ok {
        return Err(RpcError::not_found(format!(
            "Comment not found: {comment_id}"
        )));
    }
    sync_vault_events(vault, index);
    list_page_comments(vault, &norm, tz)
}

/// Update stored comment `note:` paths when a page is renamed.
pub fn follow_comment_rename(vault: &mut Vault, old_path: &str, new_path: &str, tz: &TimeZone) {
    let mut store = CommentStore::new(vault, tz.clone());
    let _ = store.follow_rename(old_path, new_path);
}

fn comment_to_dto(comment: Comment, quote: Option<String>) -> CommentItemDto {
    let created_at = comment
        .created
        .map(|dt| {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                dt.year(),
                dt.month(),
                dt.day(),
                dt.hour(),
                dt.minute(),
                dt.second()
            )
        })
        .unwrap_or_default();
    CommentItemDto {
        id: comment.id,
        page_id: comment.note,
        block_id: (!comment.block.is_empty()).then_some(comment.block),
        author: if comment.author.is_empty() {
            "Brulion".to_string()
        } else {
            comment.author
        },
        body: comment.text.trim().to_string(),
        created_at,
        parent_id: (!comment.reply_to.is_empty()).then_some(comment.reply_to),
        quote,
        resolved: comment.resolved,
    }
}

fn read_comment_quote(vault: &mut Vault, comment_id: &str) -> Option<String> {
    let raw = vault.read_text(&comment_file(comment_id))?;
    extract_frontmatter_quote(&raw)
}

fn extract_frontmatter_quote(text: &str) -> Option<String> {
    if !text.starts_with("---\n") && !text.starts_with("---\r\n") {
        return None;
    }
    let start = text.find('\n')? + 1;
    let mut at = start;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        let line = text[at..end].trim();
        if line == "---" {
            return None;
        }
        if let Some((key, val)) = line.split_once(':')
            && key.trim().eq_ignore_ascii_case("quote")
        {
            let v = val.trim();
            let unquoted = if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
                v[1..v.len() - 1]
                    .replace("\\\"", "\"")
                    .replace("\\\\", "\\")
            } else if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
                v[1..v.len() - 1].to_string()
            } else {
                v.to_string()
            };
            let cleaned = unquoted.trim().to_string();
            return (!cleaned.is_empty()).then_some(cleaned);
        }
        at = end + 1;
    }
    None
}

/// The block a comment names, as its file writes it: the `^id` without the caret, "" for the
/// page itself (no id, or a blank one). What is no block id is refused — it would be written
/// into the file's frontmatter.
fn comment_block_id(raw: Option<&str>) -> Result<&str, RpcError> {
    let Some(given) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok("");
    };
    let id = given.strip_prefix('^').unwrap_or(given);
    if !brulion_markdown::is_valid_block_id(id) {
        return Err(RpcError::invalid_params(format!(
            "Invalid blockId: {given}"
        )));
    }
    Ok(id)
}

fn validate_comment_id(raw: &str) -> Result<&str, RpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err(RpcError::invalid_params(format!(
            "Invalid commentId: {raw}"
        )));
    }
    Ok(trimmed)
}

fn sanitize_single_line(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ").trim().to_string()
}

// ---- Custom Theme Pages (`themes.list`, `themes.apply`) -----------------------------------------

/// Scan vault Markdown pages for `theme::` / `#theme` / `#motyw` theme pages using
/// `brulion_extensions::themepage`.
pub fn list_theme_pages(
    vault: &mut Vault,
    index: &VaultIndex,
    active_theme_path: Option<&str>,
    dark: bool,
    tz: &TimeZone,
) -> ThemesListResult {
    let mut md_files = vault.markdown_files();
    md_files.sort_by(|a, b| a.path.cmp(&b.path));
    let dialect = dialect_config(vault.config());

    let mut pages = Vec::new();
    for stat in md_files {
        let path = &stat.path;
        if is_encrypted_note_path(path)
            || path.starts_with(".trash/")
            || path.starts_with(".brulion/")
        {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };
        let parsed_note_owned: Option<ParsedNote> = if index.note(path).is_some() {
            None
        } else {
            Some(parse_note(path, &content, &dialect, tz))
        };
        let Some(note) = index.note(path).or(parsed_note_owned.as_ref()) else {
            continue;
        };
        let custom_theme_prop = theme_property_name(note);
        let is_theme = is_theme_page(note) || custom_theme_prop.is_some();
        if !is_theme {
            continue;
        }

        let theme_page = parse_theme_page(&content, None);
        let name = custom_theme_prop
            .filter(|s| !s.is_empty())
            .or_else(|| (!note.title.trim().is_empty()).then(|| note.title.trim().to_string()))
            .unwrap_or_else(|| paths::page_title(path).to_string());
        let desc = theme_description(note);
        let description = (!desc.is_empty()).then_some(desc);
        let issues = theme_page.issues.iter().map(format_theme_issue).collect();
        let css_variables = theme_layer_css_variables(&theme_page.layer, dark);

        pages.push(ThemePageDto {
            path: path.clone(),
            page_id: path.clone(),
            name,
            description,
            token_count: theme_page.token_count(),
            issues,
            css_variables,
        });
    }

    ThemesListResult {
        active_theme_path: active_theme_path.map(ToOwned::to_owned),
        pages,
    }
}

/// Load and parse a specific custom theme page into its [`ThemeLayer`] and token count.
pub fn load_theme_page_layer(
    vault: &mut Vault,
    theme_path: &str,
) -> Result<(String, ThemeLayer, usize), RpcError> {
    let norm = normalize_vault_note_path(theme_path)?;
    if is_encrypted_note_path(&norm) {
        return Err(RpcError::invalid_params(
            "Encrypted notes cannot be applied as theme pages",
        ));
    }
    let content = vault
        .read_text(&norm)
        .ok_or_else(|| RpcError::not_found(format!("Theme page not found: {norm}")))?;
    let parsed = parse_theme_page(&content, None);
    let count = parsed.token_count();
    Ok((norm, parsed.layer, count))
}

fn theme_property_name(note: &ParsedNote) -> Option<String> {
    for map in [&note.properties, &note.frontmatter] {
        for (key, value) in map {
            if key.eq_ignore_ascii_case("theme") || key.eq_ignore_ascii_case("motyw") {
                return Some(value.to_qstring().trim().to_string());
            }
        }
    }
    None
}

fn format_theme_issue(issue: &ThemeIssue) -> String {
    let line_no = issue.line + 1;
    match issue.kind {
        ThemeIssueKind::Syntax => format!("Line {line_no}: invalid syntax ({})", issue.value),
        ThemeIssueKind::UnknownToken => {
            if issue.detail.is_empty() {
                format!("Line {line_no}: unknown token '{}'", issue.token)
            } else {
                format!(
                    "Line {line_no}: unknown token '{}' (did you mean '{}'?)",
                    issue.token, issue.detail
                )
            }
        }
        ThemeIssueKind::BadColor => format!(
            "Line {line_no}: invalid color for '{}' ({})",
            issue.token, issue.value
        ),
        ThemeIssueKind::BadNumber => format!(
            "Line {line_no}: invalid number for '{}' ({}; expected {})",
            issue.token, issue.value, issue.detail
        ),
        ThemeIssueKind::BadFont => format!(
            "Line {line_no}: invalid font for '{}' ({})",
            issue.token, issue.value
        ),
        ThemeIssueKind::MissingFont => {
            format!("Line {line_no}: font '{}' is not installed", issue.value)
        }
        ThemeIssueKind::ModeInMode => format!(
            "Line {line_no}: nested mode '{}' inside '{}'",
            issue.token, issue.detail
        ),
        ThemeIssueKind::ModeValue => format!(
            "Line {line_no}: mode header '{}' must not have a value",
            issue.token
        ),
        ThemeIssueKind::TooMany => {
            format!("Line {line_no}: token limit ({}) exceeded", issue.detail)
        }
    }
}

// ---- Persistent Interactive SVG Drawings & Excalidraw Import (`drawing.*`) ----------------------

/// List `.svg` drawing files under `assets/` plus `*.excalidraw` and `*.excalidraw.md` files in
/// the vault.
pub fn list_drawings(vault: &mut Vault) -> DrawingListResult {
    let mut files = vault.files();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut drawings = Vec::new();
    for stat in files {
        let path = &stat.path;
        if path.starts_with(".trash/") || path.starts_with(".brulion/") {
            continue;
        }
        let is_asset_svg = path.starts_with("assets/") && ends_with_ci(path, ".svg");
        let is_excalidraw =
            ends_with_ci(path, ".excalidraw") || ends_with_ci(path, ".excalidraw.md");
        if !is_asset_svg && !is_excalidraw {
            continue;
        }
        let size_bytes = u64::try_from(stat.size).unwrap_or(0);
        if size_bytes > MAX_DRAWING_BYTES {
            continue;
        }
        let element_count = vault
            .read_binary(path)
            .and_then(|bytes| read_drawing_file(&bytes).ok())
            .map_or(0, |df| df.drawing.strokes.len());

        let name = drawing_display_name(path);
        drawings.push(DrawingSummaryDto {
            path: path.clone(),
            name,
            is_excalidraw,
            element_count,
            size_bytes,
        });
    }

    DrawingListResult { drawings }
}

/// The files last answered with a `hash`, by that hash, the newest last. A scene does not carry all
/// a drawing holds (pictures, frames, bindings, how a shape is hatched, the note around the scene of
/// a plugin file): a save to where the file it was made from is not — another name, or a file
/// deleted since — takes the rest from here.
pub(crate) struct DrawingBases {
    files: VecDeque<DrawingVersion>,
    /// How many bytes all may take.
    limit: usize,
}

/// Where a drawing's file is: its notebook's folder, and its path there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DrawingPlace {
    notebook: String,
    path: String,
}

impl DrawingPlace {
    fn new(vault: &Vault, path: &str) -> Self {
        Self {
            notebook: vault.root_path().to_owned(),
            path: path.to_owned(),
        }
    }
}

struct DrawingVersion {
    hash: String,
    /// A copy has the same hash, but other pictures beside it and other elements erased on its way.
    place: DrawingPlace,
    bytes: Vec<u8>,
    /// The elements erased on the way to this version, by id: the hash of the last one that has it.
    /// An undo after a save brings them back, and the board does not know all they held.
    erased: HashMap<String, String>,
}

impl DrawingVersion {
    fn size(&self) -> usize {
        let erased = self.erased.iter().map(|(id, hash)| id.len() + hash.len());
        self.bytes.len() + erased.sum::<usize>()
    }
}

impl Default for DrawingBases {
    fn default() -> Self {
        Self {
            files: VecDeque::new(),
            limit: MAX_DRAWING_BASES_BYTES,
        }
    }
}

/// An element of a scene that the file does not have any more, as it was before it was erased.
struct Returned<'a> {
    element: Element,
    /// Its picture's data.
    picture: Option<QtJsonValue>,
    /// The version of a plugin file it was last in, which has only a link to that picture.
    linked_in: Option<&'a DrawingVersion>,
}

/// The version token of a drawing at `place` with `bytes`: its content hash together with the
/// place it was read or saved at, so two files with the same bytes get distinct tokens and a save
/// under a third name knows which of them it was made from.
fn drawing_version_hash(place: &DrawingPlace, bytes: &[u8]) -> String {
    let mut place_key = Vec::with_capacity(place.notebook.len() + place.path.len() + 1);
    place_key.extend_from_slice(place.notebook.as_bytes());
    place_key.push(0);
    place_key.extend_from_slice(nfc(&place.path).as_bytes());
    format!("{}-{}", fnv1a64_hex(bytes), fnv1a64_hex(&place_key))
}

/// Whether `bytes` on disk match the version `expected` (either `<content>-<place>` or a bare
/// content hash).
fn expected_hash_matches_bytes(expected: &str, bytes: &[u8]) -> bool {
    let content = expected.split_once('-').map_or(expected, |(c, _)| c);
    fnv1a64_hex(bytes) == content
}

impl DrawingBases {
    /// Keeps the file at `place` and answers its version token; the oldest files go when all take
    /// over the limit.
    fn keep(
        &mut self,
        place: DrawingPlace,
        bytes: Vec<u8>,
        mut erased: HashMap<String, String>,
    ) -> String {
        let hash = drawing_version_hash(&place, &bytes);
        let same = |v: &DrawingVersion| {
            v.hash == hash
                && v.place.notebook == place.notebook
                && nfc(&v.place.path) == nfc(&place.path)
        };
        if let Some(at) = self.files.iter().position(same)
            && let Some(known) = self.files.remove(at)
        {
            for (id, version) in known.erased {
                erased.entry(id).or_insert(version);
            }
        }
        self.files.push_back(DrawingVersion {
            hash: hash.clone(),
            place,
            bytes,
            erased,
        });
        let mut total: usize = self.files.iter().map(DrawingVersion::size).sum();
        while total > self.limit {
            let Some(oldest) = self.files.pop_front() else {
                break;
            };
            total -= oldest.size();
        }
        hash
    }

    /// The version with this `hash` in `place`'s notebook. Because each `(place, bytes)` pair gets
    /// its own token, saving under a third name resolves the exact source file it came from rather
    /// than another copy read last.
    fn version(&self, place: &DrawingPlace, hash: &str) -> Option<&DrawingVersion> {
        self.files
            .iter()
            .rev()
            .find(|v| v.hash == hash && v.place.notebook == place.notebook)
    }

    /// What `drawing`, made from the file `from` (version `from_hash`) for `place`, does not have
    /// any more ([`DrawingVersion::erased`]).
    fn erased(
        &self,
        place: &DrawingPlace,
        from_hash: Option<&str>,
        from: &(Vec<u8>, DrawingFile),
        drawing: &Drawing,
    ) -> HashMap<String, String> {
        let Some(hash) = from_hash else {
            return HashMap::new();
        };
        let Some(version) = self.version(place, hash) else {
            return HashMap::new();
        };
        let there: HashSet<&str> = drawing.strokes.iter().map(|s| s.id.as_str()).collect();
        let mut erased = version.erased.clone();
        for s in from.1.drawing.strokes.iter().filter(|s| !s.id.is_empty()) {
            erased.insert(s.id.clone(), hash.to_owned());
        }
        erased
            .retain(|id, hash| !there.contains(id.as_str()) && self.version(place, hash).is_some());
        erased
    }

    /// The elements of `scene`, on its way to `place`, that the file `from` (version `from_hash`)
    /// it was made from does not have any more, as they were before they were erased: from the last
    /// version that had them, or the deleted ones a plugin file keeps.
    fn put_back(
        &self,
        place: &DrawingPlace,
        from_hash: Option<&str>,
        (_, file): &(Vec<u8>, DrawingFile),
        scene: &[DrawingElementDto],
    ) -> Vec<Returned<'_>> {
        let there: HashSet<&str> = file.drawing.strokes.iter().map(|s| s.id.as_str()).collect();
        let version = from_hash.and_then(|hash| self.version(place, hash));
        let mut read: HashMap<&str, Option<DrawingFile>> = HashMap::new();
        let mut kept = |id: &str| {
            let hash = version?.erased.get(id)?;
            let last = self.version(place, hash)?;
            let file = read
                .entry(hash)
                .or_insert_with(|| read_drawing_file(&last.bytes).ok())
                .as_ref()?;
            let element = file.drawing.strokes.iter().find(|s| s.id == id)?;
            let picture = file.drawing.files.get(&element.file_id);
            let linked = picture.is_none() && !element.file_id.is_empty();
            Some(Returned {
                element: element.clone(),
                picture: picture.cloned(),
                linked_in: (linked && file.markdown.is_some()).then_some(last),
            })
        };
        let deleted = |id: &str| {
            let deleted = &file.markdown.as_ref()?.tombstones;
            let element = deleted.iter().find(|v| v.get("id").to_qstring() == id)?;
            Some(Returned {
                element: element_from_json(element.as_object()?)?,
                picture: None,
                linked_in: None,
            })
        };
        let mut back = Vec::new();
        for dto in scene {
            let ids = ids_in_file(&dto.id);
            if !ids.iter().any(|id| there.contains(id.as_ref())) {
                let mut ids = ids.iter();
                back.extend(ids.find_map(|id| kept(id).or_else(|| deleted(id))));
            }
        }
        back
    }

    /// The file that had this `hash` ([`Self::version`]), and what it holds.
    fn file(&self, place: &DrawingPlace, hash: &str) -> Result<(Vec<u8>, DrawingFile), RpcError> {
        self.version(place, hash)
            .and_then(|v| Some((v.bytes.clone(), read_drawing_file(&v.bytes).ok()?)))
            .ok_or_else(|| {
                RpcError::new(
                    "drawing_base_unknown",
                    "Nothing was written: the version the drawing was made from is not known any more, and what a scene does not carry would be lost: its pictures and frames, the notes and links of an Excalidraw note. Without `expectedHash` it is saved without them",
                )
            })
    }
}

/// Read an `.svg` drawing (from `assets/`) or an Excalidraw file (`.excalidraw` /
/// `.excalidraw.md`) into an editable [`DrawingSceneDto`].
pub(crate) fn read_drawing_scene(
    vault: &mut Vault,
    index: &VaultIndex,
    bases: &mut DrawingBases,
    params: &DrawingReadParams,
) -> Result<DrawingSceneDto, RpcError> {
    let path = validate_readable_drawing_path(&params.path)?;
    let (bytes, mut parsed) = read_drawing_at(vault, &path)?
        .ok_or_else(|| RpcError::not_found(format!("Drawing not found: {path}")))?;
    if parsed.format == FileFormat::ExcalidrawMarkdown {
        // (One that does not fit has a frame on the board, and the rest is shown.)
        let files = [(path.as_str(), &bytes[..])];
        take_linked_pictures(vault, index, &files, &mut parsed.drawing, 0);
    }
    let hash = bases.keep(DrawingPlace::new(vault, &path), bytes, HashMap::new());
    Ok(drawing_to_scene_dto(path, &parsed.drawing, hash))
}

/// Whether a page tab at `path` shows the drawing board. A damaged file does too: the board says
/// why it cannot show it, the viewer would show a broken picture.
pub(crate) fn opens_as_drawing(vault: &mut Vault, path: &str) -> bool {
    match validate_readable_drawing_path(path).and_then(|path| read_drawing_at(vault, &path)) {
        Ok(found) => found.is_some(),
        Err(err) => matches!(err.code.as_str(), "drawing_damaged" | "io_error"),
    }
}

/// The drawing file at `path` and its bytes; `None` when there is no such file. The error's code
/// says why one that is there is not read: `io_error`, `drawing_too_large`, `not_a_drawing` (a
/// picture or a note without a scene) or `drawing_damaged`.
fn read_drawing_at(
    vault: &mut Vault,
    path: &str,
) -> Result<Option<(Vec<u8>, DrawingFile)>, RpcError> {
    let too_large = || {
        RpcError::new(
            "drawing_too_large",
            format!("The drawing file is over {MAX_DRAWING_BYTES} bytes: {path}"),
        )
    };
    if vault
        .stat(path)
        .is_some_and(|s| u64::try_from(s.size).unwrap_or(0) > MAX_DRAWING_BYTES)
    {
        return Err(too_large());
    }
    let Some(bytes) = vault.read_binary(path) else {
        // (Not `vault.exists`: its list may still name a file deleted a moment ago.)
        return if on_disk(vault, path) {
            Err(RpcError::io(vault.error_string().to_string()))
        } else {
            Ok(None)
        };
    };
    if bytes.len() as u64 > MAX_DRAWING_BYTES {
        return Err(too_large());
    }
    let file = read_drawing_file(&bytes).map_err(|err| {
        // A file cut off before its scene has none either.
        let whole = if ends_with_ci(path, ".svg") {
            bytes.windows(5).any(|w| w.eq_ignore_ascii_case(b"</svg"))
        } else {
            ends_with_ci(path, ".md")
        };
        if err == ReadError::NoScene && whole {
            RpcError::new(
                "not_a_drawing",
                format!("The file holds no drawing: {path}"),
            )
        } else {
            RpcError::new(
                "drawing_damaged",
                format!("The drawing file is damaged or cut off: {path}"),
            )
        }
    })?;
    Ok(Some((bytes, file)))
}

/// The drawing a write to `path` replaces and its bytes, `None` when there is none yet. A file that
/// cannot be read as one is never written over: `drawing_unreadable`.
fn drawing_to_replace(
    vault: &mut Vault,
    path: &str,
) -> Result<Option<(Vec<u8>, DrawingFile)>, RpcError> {
    read_drawing_at(vault, path).map_err(|err| {
        RpcError::new(
            "drawing_unreadable",
            format!(
                "Nothing was written, {path} is not replaced: {}",
                err.message
            ),
        )
    })
}

/// The format of a drawing at `path`, by its name.
fn drawing_format(path: &str) -> FileFormat {
    if ends_with_ci(path, ".excalidraw.md") {
        FileFormat::ExcalidrawMarkdown
    } else if ends_with_ci(path, ".excalidraw") {
        FileFormat::Excalidraw
    } else {
        FileFormat::Svg
    }
}

/// The pictures of `drawing` that the plugin files it comes from (`made_from`: each one's path and
/// bytes) have in files of their own ("## Embedded Files"), put into it: a file of another format has
/// no place for the links. One that is no picture, or not in the notebook, stays the empty frame it
/// is in the plugin file. Answers whether all fitted: one too large for the room left is left out.
fn take_linked_pictures(
    vault: &mut Vault,
    index: &VaultIndex,
    made_from: &[(&str, &[u8])],
    drawing: &mut Drawing,
    now_ms: i64,
) -> bool {
    let shown: HashSet<String> = drawing
        .strokes
        .iter()
        .map(|s| s.file_id.clone())
        .chain(drawing.foreign.iter().map(|v| v.get("fileId").to_qstring()))
        .collect();
    let mut room = MAX_DRAWING_BYTES;
    let mut all_fitted = true;
    let links = made_from
        .iter()
        .flat_map(|&(path, bytes)| embedded_files(bytes).into_iter().map(move |l| (path, l)));
    for (path, linked) in links {
        if !shown.contains(&linked.file_id) || drawing.files.contains_key(&linked.file_id) {
            continue;
        }
        let Some(picture) = index.resolve_link(&linked.link, path) else {
            continue;
        };
        // Only a picture takes room, and nothing else is read whole.
        if !starts_as_picture(vault, &picture) {
            continue;
        }
        // (Of all together: many links can name one large picture.)
        let size = vault.stat(&picture).map_or(0, |s| s.size);
        let Some(left) = room.checked_sub(u64::try_from(size).unwrap_or(0)) else {
            all_fitted = false;
            continue;
        };
        room = left;
        let data = vault.read_binary(&picture);
        let entry = data.and_then(|data| embedded_file_entry(&linked.file_id, &data));
        if let Some(mut entry) = entry {
            // (Not one that is only shown: it is the drawing's own from now on.)
            entry.remove(EMBEDDED_FILE_KEY);
            entry.insert("created", now_ms);
            drawing.files.insert(linked.file_id, entry);
        }
    }
    all_fitted
}

/// Whether the file at `path` starts as a picture that a drawing can show.
fn starts_as_picture(vault: &mut Vault, path: &str) -> bool {
    let mut head = Vec::with_capacity(PICTURE_HEAD_BYTES);
    vault.open_for_reading(path).is_some_and(|file| {
        let read = file.take(PICTURE_HEAD_BYTES as u64).read_to_end(&mut head);
        read.is_ok() && picture_mime(&head).is_some()
    })
}

fn drawing_too_large() -> RpcError {
    RpcError::new(
        "drawing_too_large",
        format!(
            "Nothing was written: the drawing would take over {MAX_DRAWING_BYTES} bytes and could not be opened again"
        ),
    )
}

/// Whether the file of a drawing at `path` is `made_from` with what changed in it: the two are
/// Excalidraw files of one kind. (One that is there, `in_place`, goes on in the form it has,
/// whatever Excalidraw suffix its name got.)
fn goes_on(path: &str, made_from: &DrawingFile, in_place: bool) -> bool {
    let format = drawing_format(path);
    format != FileFormat::Svg
        && (made_from.format == format || (in_place && made_from.format != FileFormat::Svg))
}

/// The file of `drawing` at `path`. An Excalidraw file made from one of its kind (`made_from`;
/// `in_place`: the one at `path`) keeps all of it that did not change. One too large to be opened
/// again is refused before it is written.
fn drawing_file(
    path: &str,
    drawing: &Drawing,
    made_from: Option<&(Vec<u8>, DrawingFile)>,
    in_place: bool,
    now_ms: i64,
) -> Result<Vec<u8>, RpcError> {
    let format = drawing_format(path);
    if format == FileFormat::Svg && !reads_back(&DrawingFile::default(), drawing, now_ms) {
        return Err(drawing_too_large());
    }
    let kept = made_from.filter(|(_, file)| goes_on(path, file, in_place));
    let bytes = match kept {
        Some((_, file)) if in_place && !file.writable => {
            return Err(RpcError::new(
                "drawing_read_only",
                format!(
                    "Nothing was written: {path} is in the oldest form of the Excalidraw plugin, which is only read. The drawing can be saved under another name"
                ),
            ));
        }
        Some((bytes, file)) => {
            let written = if in_place {
                write_into_file(bytes, file, drawing, now_ms)
            } else {
                write_copy(bytes, file, drawing, now_ms)
            };
            written.ok_or_else(|| {
                RpcError::new(
                    "drawing_unreadable",
                    format!("Nothing was written: what {path} holds could not be kept"),
                )
            })?
        }
        None => new_drawing_file(format, drawing),
    };
    // (A compressed scene may be over the limits of its reader in a small file.)
    if bytes.len() as u64 > MAX_DRAWING_BYTES || read_drawing_file(&bytes).is_err() {
        return Err(drawing_too_large());
    }
    Ok(bytes)
}

/// The error of a write that did not happen: the vault names none for a file that kept changing.
pub(crate) fn not_written(vault: &Vault, path: &str, outcome: WriteOutcome) -> RpcError {
    RpcError::io(if outcome == WriteOutcome::Changed {
        format!("{path} was not written: another program keeps changing it")
    } else {
        vault.error_string().to_string()
    })
}

/// Whether a save may replace what is at `path` now (`there`: its bytes): not a file that arrived
/// or changed since the caller read it (`only_new`, `expected_hash`).
fn check_drawing_base(
    vault: &mut Vault,
    path: &str,
    there: Option<&[u8]>,
    params: &DrawingSaveParams,
) -> Result<(), RpcError> {
    // Taken also in other letter case: the two are one file on macOS and Windows.
    if params.only_new && vault.free_path(path, false) != path {
        // By a file the list still names and another program deleted a moment ago? The disk knows.
        let listed = vault.absolute_path(&vault.existing_case(path));
        vault.on_watcher_event(&listed, false);
        vault.process_pending_events();
    }
    if params.only_new && vault.free_path(path, false) != path {
        return Err(RpcError::new(
            "exists",
            format!("Nothing was written: there is a file named {path} already"),
        ));
    }
    match (&params.expected_hash, there) {
        (Some(expected), Some(bytes)) if !expected_hash_matches_bytes(expected, bytes) => {
            Err(RpcError::new(
                "conflict",
                format!("{path} changed since it was read; nothing was written"),
            ))
        }
        _ => Ok(()),
    }
}

/// `text` with the drawing at `path` embedded as its last bullet, in the note's own line ending
/// (that of its first line break); `None` when it is embedded already.
fn with_drawing_embed(text: &str, path: &str) -> Option<String> {
    let embed = format!("![[{path}]]");
    if nfc(text).contains(&embed) {
        return None;
    }
    let eol = match text.find('\n') {
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    };
    let kept = text.trim_end_matches(['\n', '\r']);
    Some(if kept.is_empty() {
        format!("- {embed}{eol}")
    } else {
        format!("{kept}{eol}- {embed}{eol}")
    })
}

/// Embeds the drawing at `path` into the note `page_id`; answers whether the note was changed.
/// Written only over the text just read: what another program added meanwhile stays.
fn embed_drawing_into_note(vault: &mut Vault, page_id: &str, path: &str) -> Result<bool, RpcError> {
    let mut tries = 0;
    loop {
        let text = read_utf8_for_edit(vault, page_id)?
            .ok_or_else(|| RpcError::not_found(format!("Page not found: {page_id}")))?;
        let Some(updated) = with_drawing_embed(&text, path) else {
            return Ok(false);
        };
        tries += 1;
        match vault.write_text_if_unchanged(page_id, &updated, &text, ChangeSource::User) {
            WriteOutcome::Written => return Ok(true),
            WriteOutcome::Changed if tries < DRAWING_WRITE_TRIES => {}
            outcome => return Err(not_written(vault, page_id, outcome)),
        }
    }
}

/// Save an interactive [`DrawingSaveParams`] scene in the format its path or name ends with
/// ([`resolve_drawing_target`]): an SVG with the Excalidraw scene in it, a `.excalidraw` or a
/// `.excalidraw.md` file; optionally inserting `![[<path>]]` into `insert_into_page_id`. A file
/// already there that cannot be read as a drawing is left as it is (`drawing_unreadable`), and so is
/// one that is not what the caller expects there ([`check_drawing_base`]).
pub(crate) fn save_drawing_scene(
    vault: &mut Vault,
    index: &mut VaultIndex,
    bases: &mut DrawingBases,
    params: &DrawingSaveParams,
    now_ms: i64,
) -> Result<(DrawingSaveResult, Option<String>), RpcError> {
    if params.elements.len() > MAX_DRAWING_ELEMENTS {
        return Err(RpcError::invalid_params(format!(
            "Too many drawing elements (max {MAX_DRAWING_ELEMENTS})"
        )));
    }
    let target_path =
        resolve_drawing_target(params.path.as_deref(), params.name.as_deref(), now_ms)?;
    let target_path = in_folder_there(vault, target_path);

    // The note the drawing is embedded into is read first: one that is missing, encrypted, not
    // UTF-8 or unreadable refuses the call before any drawing is written (a note that is not
    // UTF-8 would be saved with U+FFFD in place of its letters).
    let embed = match params.insert_into_page_id.as_deref() {
        Some(raw_page_id) if !raw_page_id.trim().is_empty() => {
            let page_id = normalize_vault_note_path(raw_page_id)?;
            if is_encrypted_note_path(&page_id) {
                return Err(RpcError::invalid_params(
                    "Cannot automatically append drawing link into an encrypted .mdenc note",
                ));
            }
            read_utf8_for_edit(vault, &page_id)?
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {page_id}")))?;
            Some(page_id)
        }
        _ => None,
    };

    // Written only over what was read; a file that changed since is looked at again.
    let place = DrawingPlace::new(vault, &target_path);
    let mut tries = 0;
    let (drawing, bytes, erased) = loop {
        let there = drawing_to_replace(vault, &target_path)?;
        let known = there.as_ref().map(|(bytes, _)| &bytes[..]);
        check_drawing_base(vault, &target_path, known, params)?;
        let base = match (&there, &params.expected_hash) {
            (None, Some(hash)) => Some(bases.file(&place, hash)?),
            _ => None,
        };
        let from_hash = match (&there, &params.expected_hash) {
            (Some((bytes, _)), _) => Some(drawing_version_hash(&place, bytes)),
            (None, Some(hash)) => Some(hash.clone()),
            (None, None) => None,
        };
        let made_from = there.as_ref().or(base.as_ref());
        let mut before = made_from.map(|(_, file)| file.drawing.clone());
        let mut back = Vec::new();
        // The versions whose links lead to pictures of the drawing.
        let mut linked_in: Vec<&DrawingVersion> = match (&base, &params.expected_hash) {
            (Some((_, file)), Some(hash)) if file.markdown.is_some() => {
                bases.version(&place, hash).into_iter().collect()
            }
            _ => Vec::new(),
        };
        for returned in made_from
            .map(|from| bases.put_back(&place, from_hash.as_deref(), from, &params.elements))
            .unwrap_or_default()
        {
            if let (Some(before), Some(picture)) = (&mut before, returned.picture)
                && !before.files.contains_key(&returned.element.file_id)
            {
                before
                    .files
                    .insert(returned.element.file_id.as_str(), picture);
            }
            if let Some(version) = returned.linked_in
                && !linked_in.iter().any(|v| std::ptr::eq(*v, version))
            {
                linked_in.push(version);
            }
            back.push(returned.element);
        }
        let mut drawing = scene_dto_to_drawing(params, now_ms, before, back);
        let links_stay = made_from.is_some_and(|(_, file)| {
            file.markdown.is_some() && goes_on(&target_path, file, there.is_some())
        });
        if !links_stay {
            let files: Vec<_> = linked_in
                .iter()
                .map(|v| (v.place.path.as_str(), &v.bytes[..]))
                .collect();
            if !take_linked_pictures(vault, index, &files, &mut drawing, now_ms) {
                return Err(drawing_too_large());
            }
        }
        let bytes = drawing_file(&target_path, &drawing, made_from, there.is_some(), now_ms)?;
        let erased =
            made_from.map(|from| bases.erased(&place, from_hash.as_deref(), from, &drawing));
        tries += 1;
        match vault.write_binary_if_unchanged(&target_path, &bytes, known, ChangeSource::User) {
            WriteOutcome::Written => break (drawing, bytes, erased.unwrap_or_default()),
            WriteOutcome::Changed if tries < DRAWING_WRITE_TRIES => {}
            outcome => return Err(not_written(vault, &target_path, outcome)),
        }
    };

    // The drawing is on the disk by now, so a note that cannot take it is told in the answer: an
    // error would say that nothing was saved.
    let mut inserted_page = None;
    let mut insert_error = None;
    if let Some(page_id) = embed {
        match embed_drawing_into_note(vault, &page_id, &target_path) {
            Ok(true) => inserted_page = Some(page_id),
            Ok(false) => {}
            Err(error) => insert_error = Some(error.message),
        }
    }

    sync_vault_events(vault, index);
    let size_bytes = bytes.len() as u64;
    let hash = bases.keep(place, bytes, erased);
    Ok((
        DrawingSaveResult {
            path: target_path,
            size_bytes,
            element_count: drawing.strokes.len(),
            hash,
            insert_error,
        },
        inserted_page,
    ))
}

/// Import an Obsidian `*.excalidraw.md` or `.excalidraw` file into a native Brulion `.svg`
/// drawing inside `assets/`. It never replaces a file: a name that is taken, also in other letter
/// case, gets a number ("plan 2.svg"), and the answer's `path` says where the drawing went.
pub fn import_excalidraw_drawing(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &DrawingImportExcalidrawParams,
    now_ms: i64,
) -> Result<DrawingImportExcalidrawResult, RpcError> {
    let source_path = validate_excalidraw_source_path(&params.source_path)?;
    let (bytes, mut parsed) = read_drawing_at(vault, &source_path)?
        .ok_or_else(|| RpcError::not_found(format!("Excalidraw file not found: {source_path}")))?;
    if !matches!(
        parsed.format,
        FileFormat::Excalidraw | FileFormat::ExcalidrawMarkdown
    ) {
        return Err(RpcError::invalid_params(format!(
            "'{source_path}' is not a valid Excalidraw file"
        )));
    }

    if parsed.format == FileFormat::ExcalidrawMarkdown {
        let files = [(source_path.as_str(), &bytes[..])];
        if !take_linked_pictures(vault, index, &files, &mut parsed.drawing, now_ms) {
            return Err(drawing_too_large());
        }
    }

    let default_name = drawing_display_name(&source_path);
    let requested_name = params
        .target_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_name);
    let wanted = asset_drawing_path(requested_name, ".svg", now_ms);
    let svg_bytes = drawing_file(&wanted, &parsed.drawing, None, false, now_ms)?;
    let mut tries = 0;
    let target_path = loop {
        let free = vault.free_path(&wanted, false);
        tries += 1;
        match vault.write_binary_if_unchanged(&free, &svg_bytes, None, ChangeSource::User) {
            WriteOutcome::Written => break free,
            WriteOutcome::Changed if tries < DRAWING_WRITE_TRIES => {}
            outcome => return Err(not_written(vault, &free, outcome)),
        }
    };

    sync_vault_events(vault, index);
    Ok(DrawingImportExcalidrawResult {
        path: target_path,
        element_count: parsed.drawing.strokes.len(),
    })
}

fn drawing_to_scene_dto(path: String, drawing: &Drawing, hash: String) -> DrawingSceneDto {
    let pic = picture_rect(drawing);
    let width = pic.w.max(DEFAULT_DRAWING_WIDTH);
    let height = pic.h.max(DEFAULT_DRAWING_HEIGHT);
    let dark_backing = drawing.theme == PaperTheme::Dark;

    let elements = drawing
        .strokes
        .iter()
        .enumerate()
        .filter_map(|(idx, el)| {
            let mut dto = element_to_dto(el, idx)?;
            dto.svg_path = freedraw_path(el, dto.stroke_width);
            Some(dto)
        })
        .collect();

    let paper_pattern = paper_pattern(drawing);
    let paper_spacing = paper_spacing(drawing);
    let backdrop_path = drawing
        .app_state
        .get("brulionBackdropPath")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let backdrop_page = drawing
        .app_state
        .get("brulionBackdropPage")
        .filter(|v| v.is_double())
        .map(|v| v.to_double())
        .and_then(|n| if n >= 1.0 { Some(n as u32) } else { None });
    let backdrop_opacity = drawing
        .app_state
        .get("brulionBackdropOpacity")
        .filter(|v| v.is_double())
        .map(|v| v.to_double());

    DrawingSceneDto {
        path,
        width,
        height,
        dark_backing,
        elements,
        paper_pattern,
        paper_spacing,
        backdrop_path,
        backdrop_page,
        backdrop_opacity,
        pictures: pictures_shown(drawing),
        on_slide: backdrop_index(drawing).is_some(),
        hash,
    }
}

/// The pictures of the drawing's elements that can be shown, by `file_id`. (Nothing but a picture's
/// data: an address in a note's drawing would be asked for as soon as it is looked at. And no SVG of
/// a few lines that is millions of shapes: the window would stand still with it.)
fn pictures_shown(drawing: &Drawing) -> BTreeMap<String, String> {
    // Each once: thousands of elements can show one large picture.
    let shown: HashSet<&str> = drawing.strokes.iter().map(|s| s.file_id.as_str()).collect();
    shown
        .into_iter()
        .map(|id| (id.to_owned(), safe_data_url(&drawing.files, id)))
        .filter(|(_, url)| !url.is_empty() && is_drawn_in_time(url))
        .collect()
}

fn paper_pattern(drawing: &Drawing) -> Option<String> {
    drawing
        .app_state
        .get("brulionPaperPattern")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| match drawing.background {
            Background::Plain => None,
            Background::Lines => Some("ruled".to_string()),
            Background::Grid => Some("grid".to_string()),
        })
}

fn paper_spacing(drawing: &Drawing) -> Option<f64> {
    drawing
        .app_state
        .get("brulionPaperSpacing")
        .filter(|v| v.is_double())
        .map(|v| v.to_double())
}

fn parse_arrowhead_name(raw: Option<&str>) -> Option<Arrowhead> {
    let s = raw?.trim().to_ascii_lowercase();
    let head = match s.as_str() {
        "" | "none" | "null" => Arrowhead::None,
        "arrow" => Arrowhead::Arrow,
        "triangle" => Arrowhead::Triangle,
        "triangle_outline" | "triangleoutline" => Arrowhead::TriangleOutline,
        "bar" => Arrowhead::Bar,
        "dot" => Arrowhead::Dot,
        "circle" => Arrowhead::Circle,
        "circle_outline" | "circleoutline" => Arrowhead::CircleOutline,
        "diamond" => Arrowhead::Diamond,
        "diamond_outline" | "diamondoutline" => Arrowhead::DiamondOutline,
        _ => Arrowhead::Other,
    };
    Some(head)
}

fn arrowhead_to_option(head: Arrowhead) -> Option<String> {
    let name = arrowhead_name(head);
    (!name.is_empty()).then(|| name.to_string())
}

/// The outline a freehand stroke is shown with.
fn freedraw_path(el: &Element, stroke_width: f64) -> Option<String> {
    if el.r#type != ElementType::Freedraw {
        return None;
    }
    let outline = stroke_outline(
        &el.points,
        &outline_options(stroke_width, el.simulate_pressure, true),
    );
    Some(outline_to_svg_path(&outline, 0.0, 0.0)).filter(|d| !d.is_empty())
}

fn element_to_dto(el: &Element, idx: usize) -> Option<DrawingElementDto> {
    let id = if el.id.is_empty() {
        format!("el-{idx}")
    } else {
        el.id.clone()
    };
    let stroke_color = safe_color(&el.color, FALLBACK_INK);
    let fill_color = (!el.fill.is_empty() && !el.fill.eq_ignore_ascii_case("transparent"))
        .then(|| safe_color(&el.fill, ""))
        .filter(|s| !s.is_empty());
    let stroke_width = if el.width.is_finite() && el.width > 0.0 {
        el.width
    } else {
        2.0
    };
    let opacity = (el.opacity != 100).then_some(el.opacity.clamp(5, 100));
    let stroke_dash = match el.stroke_style {
        StrokeStyle::Solid => None,
        StrokeStyle::Dashed => Some("dashed".to_string()),
        StrokeStyle::Dotted => Some("dotted".to_string()),
    };
    let rotation = (el.angle.is_finite() && el.angle.abs() > 1e-4).then_some(el.angle);
    let group_id = el.group_ids.first().cloned();
    let group_ids = el.group_ids.clone();
    let highlighter = (el.tool == Tool::Highlighter).then_some(true);
    let locked = el.locked.then_some(true);
    let roundness = (el.roundness != 0).then_some(el.roundness);

    match el.r#type {
        ElementType::Freedraw => {
            let points: Vec<DrawingPointDto> = el
                .points
                .iter()
                .map(|p| DrawingPointDto {
                    x: p.x,
                    y: p.y,
                    pressure: Some(p.pressure),
                })
                .collect();
            let (min_x, min_y, max_x, max_y) = points_bounds(&el.points);
            Some(DrawingElementDto {
                id,
                kind: DrawingElementKind::Freedraw,
                x: min_x,
                y: min_y,
                width: (max_x - min_x).max(0.0),
                height: (max_y - min_y).max(0.0),
                points,
                stroke_color,
                fill_color,
                stroke_width,
                text: None,
                svg_path: None,
                opacity,
                stroke_dash,
                rotation,
                group_id,
                group_ids,
                highlighter,
                font_size: None,
                start_arrowhead: None,
                end_arrowhead: None,
                file_id: None,
                flip_x: None,
                flip_y: None,
                locked,
                roundness,
            })
        }
        ElementType::Rectangle | ElementType::Diamond => Some(DrawingElementDto {
            id,
            kind: if el.r#type == ElementType::Diamond {
                DrawingElementKind::Diamond
            } else {
                DrawingElementKind::Rect
            },
            x: el.r#box.x,
            y: el.r#box.y,
            width: el.r#box.w.abs(),
            height: el.r#box.h.abs(),
            points: Vec::new(),
            stroke_color,
            fill_color,
            stroke_width,
            text: None,
            svg_path: None,
            opacity,
            stroke_dash,
            rotation,
            group_id,
            group_ids,
            highlighter: None,
            font_size: None,
            start_arrowhead: None,
            end_arrowhead: None,
            file_id: None,
            flip_x: None,
            flip_y: None,
            locked,
            roundness,
        }),
        ElementType::Ellipse => Some(DrawingElementDto {
            id,
            kind: DrawingElementKind::Ellipse,
            x: el.r#box.x,
            y: el.r#box.y,
            width: el.r#box.w.abs(),
            height: el.r#box.h.abs(),
            points: Vec::new(),
            stroke_color,
            fill_color,
            stroke_width,
            text: None,
            svg_path: None,
            opacity,
            stroke_dash,
            rotation,
            group_id,
            group_ids,
            highlighter: None,
            font_size: None,
            start_arrowhead: None,
            end_arrowhead: None,
            file_id: None,
            flip_x: None,
            flip_y: None,
            locked,
            roundness,
        }),
        ElementType::Line | ElementType::Arrow => {
            let points: Vec<DrawingPointDto> = el
                .points
                .iter()
                .map(|p| DrawingPointDto {
                    x: p.x,
                    y: p.y,
                    pressure: Some(p.pressure),
                })
                .collect();
            let first = el.points.first().copied().unwrap_or(StrokePoint {
                x: el.r#box.x,
                y: el.r#box.y,
                pressure: 0.5,
            });
            let last = el.points.last().copied().unwrap_or(StrokePoint {
                x: el.r#box.x + el.r#box.w,
                y: el.r#box.y + el.r#box.h,
                pressure: 0.5,
            });
            let kind = if el.r#type == ElementType::Arrow
                || el.end_arrowhead != Arrowhead::None
                || el.start_arrowhead != Arrowhead::None
            {
                DrawingElementKind::Arrow
            } else {
                DrawingElementKind::Line
            };
            Some(DrawingElementDto {
                id,
                kind,
                x: first.x,
                y: first.y,
                width: last.x - first.x,
                height: last.y - first.y,
                points,
                stroke_color,
                fill_color,
                stroke_width,
                text: None,
                svg_path: None,
                opacity,
                stroke_dash,
                rotation,
                group_id,
                group_ids,
                highlighter: None,
                font_size: None,
                start_arrowhead: arrowhead_to_option(el.start_arrowhead),
                end_arrowhead: arrowhead_to_option(el.end_arrowhead),
                file_id: None,
                flip_x: None,
                flip_y: None,
                locked,
                roundness,
            })
        }
        ElementType::Text => Some(DrawingElementDto {
            id,
            kind: DrawingElementKind::Text,
            x: el.r#box.x,
            y: el.r#box.y,
            width: el.r#box.w.abs().max(24.0),
            height: el.r#box.h.abs().max(24.0),
            points: Vec::new(),
            stroke_color,
            fill_color,
            stroke_width,
            text: Some(el.text.clone()),
            svg_path: None,
            opacity,
            stroke_dash,
            rotation,
            group_id,
            group_ids,
            highlighter: None,
            font_size: (el.font_size.is_finite() && el.font_size > 0.0).then_some(el.font_size),
            start_arrowhead: None,
            end_arrowhead: None,
            file_id: None,
            flip_x: None,
            flip_y: None,
            locked,
            roundness,
        }),
        ElementType::Image => Some(DrawingElementDto {
            id,
            kind: DrawingElementKind::Image,
            x: el.r#box.x,
            y: el.r#box.y,
            width: el.r#box.w.abs(),
            height: el.r#box.h.abs(),
            points: Vec::new(),
            stroke_color,
            fill_color,
            stroke_width,
            text: None,
            svg_path: None,
            opacity,
            stroke_dash,
            rotation,
            group_id,
            group_ids,
            highlighter: None,
            font_size: None,
            start_arrowhead: None,
            end_arrowhead: None,
            file_id: (!el.file_id.is_empty()).then(|| el.file_id.clone()),
            flip_x: el.flip_x.then_some(true),
            flip_y: el.flip_y.then_some(true),
            locked,
            roundness,
        }),
    }
}

/// The ids an element of the board may have in a file: its own, or the longer one a plugin file
/// gave a text with a short id.
fn ids_in_file(id: &str) -> [Cow<'_, str>; 2] {
    let id = id.trim();
    [Cow::Borrowed(id), plugin_text_id(id)]
}

/// The drawing of a scene. `made_from` is the one the scene was read from: what the scene does not
/// carry stays as it is there, and so does every element it did not change. `back`: elements drawn
/// again that `made_from` does not have any more, as they were.
fn scene_dto_to_drawing(
    params: &DrawingSaveParams,
    now_ms: i64,
    made_from: Option<Drawing>,
    back: Vec<Element>,
) -> Drawing {
    // The board always says a paper: one the file has, or leaves to the board's default, is no
    // change and is not written into the file.
    let same_pattern = made_from.as_ref().is_some_and(|d| {
        let of = |pattern: Option<&str>| {
            pattern
                .filter(|p| !p.is_empty())
                .unwrap_or(DEFAULT_PAPER_PATTERN)
                .to_owned()
        };
        of(paper_pattern(d).as_deref()) == of(params.paper_pattern.as_deref())
    });
    let same_spacing = made_from.as_ref().is_some_and(|d| {
        paper_spacing(d).unwrap_or(DEFAULT_PAPER_SPACING)
            == params.paper_spacing.unwrap_or(DEFAULT_PAPER_SPACING)
    });
    let mut drawing = made_from.unwrap_or_default();
    if !same_pattern {
        drawing.background = match params.paper_pattern.as_deref() {
            Some("ruled" | "lines") => Background::Lines,
            Some("grid" | "dots" | "isometric") => Background::Grid,
            _ => Background::Plain,
        };
    }
    if params.dark_backing != (drawing.theme == PaperTheme::Dark) {
        drawing.theme = if params.dark_backing {
            PaperTheme::Dark
        } else {
            PaperTheme::Auto
        };
    }
    // What the scene leaves out it does not have, such as a backdrop taken off.
    let mut set = |key: &str, value: Option<QtJsonValue>| match value {
        Some(value) => {
            drawing.app_state.insert(key.to_string(), value);
        }
        None => {
            drawing.app_state.remove(key);
        }
    };
    let text = |value: &Option<String>| {
        value
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(QtJsonValue::from)
    };
    if !same_pattern {
        set("brulionPaperPattern", text(&params.paper_pattern));
    }
    if !same_spacing {
        set(
            "brulionPaperSpacing",
            params
                .paper_spacing
                .filter(|v| v.is_finite() && *v > 0.0)
                .map(QtJsonValue::from),
        );
    }
    set("brulionBackdropPath", text(&params.backdrop_path));
    set(
        "brulionBackdropPage",
        params
            .backdrop_page
            .filter(|page| *page >= 1)
            .map(|page| QtJsonValue::from(f64::from(page))),
    );
    set(
        "brulionBackdropOpacity",
        params
            .backdrop_opacity
            .filter(|v| v.is_finite())
            .map(|v| QtJsonValue::from(v.clamp(0.05, 1.0))),
    );

    let returned = drawing.strokes.len();
    drawing.strokes.extend(back);
    // (A damaged scene can have more elements with one id.)
    let mut before: HashMap<String, VecDeque<(usize, DrawingElementDto, Element)>> = HashMap::new();
    for (idx, el) in std::mem::take(&mut drawing.strokes).into_iter().enumerate() {
        if let Some(was) = element_to_dto(&el, idx) {
            let those = before.entry(was.id.clone()).or_default();
            those.push_back((idx, was, el));
        }
    }
    let mut changed = HashSet::new();
    let mut again = Vec::new();
    for (idx, dto) in params.elements.iter().enumerate() {
        let id = if dto.id.trim().is_empty() {
            format!("el-{idx}")
        } else {
            dto.id.trim().to_string()
        };
        let there = ids_in_file(&id).iter().find_map(|id| {
            let those = before.get_mut(id.as_ref()).filter(|t| !t.is_empty())?;
            if those.len() == 1 {
                return those.pop_front();
            }
            // Those with one id are told apart by what did not change, or by their kind.
            let same = |(_, was, prev): &_| with_changes(prev, was, dto) == *prev;
            let alike = |(_, was, _): &(_, DrawingElementDto, _)| was.kind == dto.kind;
            let at = those.iter().position(same);
            let at = at.or_else(|| those.iter().position(alike));
            those.remove(at.unwrap_or(0))
        });
        drawing.strokes.push(match there {
            Some((at, was, prev)) => {
                let mut el = with_changes(&prev, &was, dto);
                if at >= returned {
                    again.push(idx);
                }
                if at >= returned || el != prev {
                    changed.insert(idx);
                    if el.id.is_empty() {
                        el.id = id;
                    }
                }
                el
            }
            None => new_element(id, dto, idx, now_ms),
        });
    }
    changed.extend(bind_again(&mut drawing.strokes, &again));
    let edit = random_edit_stamp(now_ms);
    for idx in changed {
        stamp(&mut drawing.strokes[idx], &edit);
    }
    drawing
}

/// A shape written while an arrow or a label of it was erased does not name that element any more:
/// each of those drawn `again` is named by what it is bound to once more, or it would not move along
/// with it in Excalidraw. Answers the shapes that changed.
fn bind_again(strokes: &mut [Element], again: &[usize]) -> Vec<usize> {
    let mut changed = Vec::new();
    if again.is_empty() {
        return changed;
    }
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (at, el) in strokes
        .iter()
        .enumerate()
        .filter(|(_, el)| !el.id.is_empty())
    {
        by_id.entry(el.id.clone()).or_insert(at);
    }
    for &at in again {
        let el = &strokes[at];
        let id = el.id.clone();
        for shape in [&el.start_bound, &el.end_bound, &el.container_id]
            .map(|to| by_id.get(to).copied())
            .into_iter()
            .flatten()
        {
            let bound = &mut strokes[shape].bound_ids;
            if !bound.contains(&id) {
                bound.push(id.clone());
                changed.push(shape);
            }
        }
    }
    changed
}

/// An element drawn since.
fn new_element(id: String, dto: &DrawingElementDto, idx: usize, now_ms: i64) -> Element {
    let mut el = element_of(dto);
    if el.r#type == ElementType::Arrow && !has_arrowhead(&el) {
        el.end_arrowhead = Arrowhead::Arrow;
    }
    el.id = id;
    el.seed = (idx as i32) + 1;
    el.updated = now_ms;
    el
}

/// `prev` with what `dto` says otherwise than `was`, which reading `prev` gave. The rest stays as
/// it is: a scene has no word for all of it, or a rounder one.
fn with_changes(prev: &Element, was: &DrawingElementDto, dto: &DrawingElementDto) -> Element {
    let mut el = prev.clone();
    let (old, new) = (element_of(was), element_of(dto));
    macro_rules! take {
        ($($($field:ident).+),+ $(,)?) => {
            $(if new.$($field).+ != old.$($field).+ {
                el.$($field).+ = new.$($field).+;
            })+
        };
    }
    // What the board does not say of an element it drew is as the save before made it.
    if dto.kind != DrawingElementKind::Arrow || has_arrowhead(&new) {
        take!(start_arrowhead, end_arrowhead);
    }
    if !dto.group_ids.is_empty() || dto.group_id != was.group_id {
        take!(group_ids);
    }
    if dto.roundness.is_some() {
        take!(roundness);
    }
    if font_size_of(dto).is_some() {
        take!(font_size);
    }
    if !new.file_id.is_empty() {
        take!(file_id);
    }
    take!(
        r#type,
        color,
        fill,
        width,
        opacity,
        stroke_style,
        angle,
        tool,
        r#box.x,
        r#box.y,
        r#box.w,
        r#box.h,
        text,
        original_text,
    );
    // (Whoever sends the points as they were may leave their pressures out.)
    if new.points != old.points {
        take!(points, simulate_pressure);
    }
    el
}

fn has_arrowhead(el: &Element) -> bool {
    el.start_arrowhead != Arrowhead::None || el.end_arrowhead != Arrowhead::None
}

fn font_size_of(dto: &DrawingElementDto) -> Option<f64> {
    dto.font_size.filter(|v| v.is_finite() && *v > 0.0)
}

/// What `dto` says, within the limits of a drawing.
fn element_of(dto: &DrawingElementDto) -> Element {
    // Numbers come through JSON: the last digits are not a change.
    let exact = |v: f64| (v * 1e6).round() / 1e6;
    let hundredths = |v: f64| (v * 100.0).round() / 100.0;
    let x = finite_or(dto.x, 0.0);
    let y = finite_or(dto.y, 0.0);
    let w = finite_or(dto.width, 0.0);
    let h = finite_or(dto.height, 0.0);
    let boxed = |min_w: f64, min_h: f64| {
        Rect::new(
            hundredths(x),
            hundredths(y),
            hundredths(w.abs().max(min_w)),
            hundredths(h.abs().max(min_h)),
        )
    };
    let fill = dto
        .fill_color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("transparent"))
        .map(|c| safe_color(c, "transparent"))
        .unwrap_or_else(|| "transparent".to_string());
    let trimmed = |groups: &mut dyn Iterator<Item = &String>| -> Vec<String> {
        groups
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    // A pen's stroke is drawn about six times as thick as its width says (`outline_options`).
    let thinnest = match dto.kind {
        DrawingElementKind::Freedraw => 0.05,
        _ => 0.5,
    };
    let mut el = Element {
        color: safe_color(&dto.stroke_color, FALLBACK_INK),
        fill,
        width: exact(finite_or(dto.stroke_width, 2.0).clamp(thinnest, 48.0)),
        opacity: dto.opacity.unwrap_or(100).clamp(5, 100),
        stroke_style: match dto.stroke_dash.as_deref() {
            Some("dashed") => StrokeStyle::Dashed,
            Some("dotted") => StrokeStyle::Dotted,
            _ => StrokeStyle::Solid,
        },
        angle: exact(finite_or(dto.rotation.unwrap_or(0.0), 0.0)),
        group_ids: if dto.group_ids.is_empty() {
            trimmed(&mut dto.group_id.iter())
        } else {
            trimmed(&mut dto.group_ids.iter())
        },
        roundness: dto.roundness.unwrap_or(0).clamp(0, 3),
        locked: dto.locked.unwrap_or(false),
        ..Element::default()
    };
    match dto.kind {
        DrawingElementKind::Freedraw => {
            el.r#type = ElementType::Freedraw;
            if dto.highlighter.unwrap_or(false) {
                el.tool = Tool::Highlighter;
            }
            // Excalidraw makes up the pressure of a stroke that has none, and draws it thick and thin.
            el.simulate_pressure = dto.points.iter().all(|p| p.pressure.is_none());
            el.points = dto
                .points
                .iter()
                .filter(|p| p.x.is_finite() && p.y.is_finite())
                .map(|p| StrokePoint {
                    x: p.x,
                    y: p.y,
                    pressure: p.pressure.filter(|v| v.is_finite()).unwrap_or(0.5),
                })
                .collect();
            if el.points.is_empty() {
                el.points.push(StrokePoint {
                    x,
                    y,
                    pressure: 0.5,
                });
            }
            normalize_stroke(&mut el);
        }
        DrawingElementKind::Rect => {
            el.r#type = ElementType::Rectangle;
            el.r#box = boxed(1.0, 1.0);
        }
        DrawingElementKind::Diamond => {
            el.r#type = ElementType::Diamond;
            el.r#box = boxed(1.0, 1.0);
        }
        DrawingElementKind::Ellipse => {
            el.r#type = ElementType::Ellipse;
            el.r#box = boxed(1.0, 1.0);
        }
        DrawingElementKind::Line | DrawingElementKind::Arrow => {
            el.r#type = if dto.kind == DrawingElementKind::Line {
                ElementType::Line
            } else {
                ElementType::Arrow
            };
            el.start_arrowhead =
                parse_arrowhead_name(dto.start_arrowhead.as_deref()).unwrap_or(Arrowhead::None);
            el.end_arrowhead =
                parse_arrowhead_name(dto.end_arrowhead.as_deref()).unwrap_or(Arrowhead::None);
            el.points = linear_points(dto, x, y, w, h);
            normalize_stroke(&mut el);
        }
        DrawingElementKind::Text => {
            el.r#type = ElementType::Text;
            el.text = dto.text.clone().unwrap_or_default();
            el.original_text = el.text.clone();
            el.font_size = font_size_of(dto).map_or((el.width * 6.0).clamp(16.0, 48.0), |v| {
                exact(v.clamp(6.0, 256.0))
            });
            el.r#box = boxed(40.0, 28.0);
        }
        DrawingElementKind::Image => {
            el.r#type = ElementType::Image;
            el.file_id = dto
                .file_id
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_string();
            el.flip_x = dto.flip_x.unwrap_or(false);
            el.flip_y = dto.flip_y.unwrap_or(false);
            el.r#box = boxed(1.0, 1.0);
        }
    }
    el
}

fn linear_points(dto: &DrawingElementDto, x: f64, y: f64, w: f64, h: f64) -> Vec<StrokePoint> {
    if dto.points.len() >= 2 {
        dto.points
            .iter()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .map(|p| StrokePoint {
                x: p.x,
                y: p.y,
                pressure: 0.5,
            })
            .collect()
    } else {
        vec![
            StrokePoint {
                x,
                y,
                pressure: 0.5,
            },
            StrokePoint {
                x: x + w,
                y: y + h,
                pressure: 0.5,
            },
        ]
    }
}

fn points_bounds(points: &[StrokePoint]) -> (f64, f64, f64, f64) {
    let mut iter = points.iter().filter(|p| p.x.is_finite() && p.y.is_finite());
    let Some(first) = iter.next() else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (first.x, first.y, first.x, first.y);
    for p in iter {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    (min_x, min_y, max_x, max_y)
}

fn finite_or(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

// ---- Path Safety Validation ---------------------------------------------------------------------

fn reject_unsafe_path_chars(raw: &str) -> Result<(), RpcError> {
    let trimmed = raw.trim();
    let has_drive_prefix = trimmed.len() >= 2
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':';
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || has_drive_prefix
    {
        return Err(RpcError::invalid_params(format!("Invalid path: {raw}")));
    }
    if trimmed.split('/').any(|seg| seg == "." || seg == "..") {
        return Err(RpcError::invalid_params(format!(
            "Path traversal is not allowed: {raw}"
        )));
    }
    Ok(())
}

fn normalize_vault_note_path(raw: &str) -> Result<String, RpcError> {
    reject_unsafe_path_chars(raw)?;
    let norm = paths::normalize(raw.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("pageId cannot be empty"));
    }
    Ok(norm)
}

fn validate_readable_drawing_path(raw: &str) -> Result<String, RpcError> {
    reject_unsafe_path_chars(raw)?;
    let norm = paths::normalize(raw.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("Drawing path cannot be empty"));
    }
    let is_asset_svg = norm.starts_with("assets/") && ends_with_ci(&norm, ".svg");
    let is_excalidraw = ends_with_ci(&norm, ".excalidraw") || ends_with_ci(&norm, ".excalidraw.md");
    if !is_asset_svg && !is_excalidraw {
        return Err(RpcError::invalid_params(format!(
            "Drawing path must be an .svg inside assets/ or an Excalidraw file: {raw}"
        )));
    }
    Ok(norm)
}

fn validate_excalidraw_source_path(raw: &str) -> Result<String, RpcError> {
    reject_unsafe_path_chars(raw)?;
    let norm = paths::normalize(raw.trim());
    if !ends_with_ci(&norm, ".excalidraw") && !ends_with_ci(&norm, ".excalidraw.md") {
        return Err(RpcError::invalid_params(format!(
            "Source path must be a .excalidraw or .excalidraw.md file: {raw}"
        )));
    }
    Ok(norm)
}

/// Where a drawing is saved: an `.svg` or a new drawing by its `name` inside `assets/`, a
/// `.excalidraw` or `.excalidraw.md` file in any folder of the notebook that is not hidden.
fn resolve_drawing_target(
    explicit_path: Option<&str>,
    name: Option<&str>,
    now_ms: i64,
) -> Result<String, RpcError> {
    let Some(raw_path) = explicit_path.map(str::trim).filter(|s| !s.is_empty()) else {
        let name = name.map(str::trim).unwrap_or("");
        let suffix = drawing_suffix(name).unwrap_or(".svg");
        return Ok(asset_drawing_path(name, suffix, now_ms));
    };
    let misplaced = || {
        RpcError::new(
            "drawing_misplaced",
            format!(
                "Nothing was written: a drawing is saved in the notebook, as an .svg inside assets/, or as an .excalidraw or .excalidraw.md in a folder that is not hidden: {raw_path}"
            ),
        )
    };
    reject_unsafe_path_chars(raw_path).map_err(|_| misplaced())?;
    let norm = paths::normalize(raw_path);
    let allowed = match drawing_suffix(&norm) {
        None => false,
        Some(".svg") => norm.starts_with("assets/"),
        Some(_) => !norm.split('/').any(|folder| folder.starts_with('.')),
    };
    if !allowed || strip_drawing_suffix(paths::basename(&norm)).is_empty() {
        return Err(misplaced());
    }
    Ok(norm)
}

/// `path` in the folder that is there, also when that is spelled in other letter case: the two would
/// be one folder on Windows and macOS. (An SVG is opened from `assets/` only, spelled so.)
fn in_folder_there(vault: &Vault, path: String) -> String {
    let folder = vault.existing_case(paths::dirname(&path));
    let there = paths::join(&folder, paths::basename(&path));
    if drawing_format(&path) == FileFormat::Svg && !there.starts_with("assets/") {
        return path;
    }
    there
}

/// The file of a drawing called `name` in `assets/`, ending with `suffix`.
fn asset_drawing_path(name: &str, suffix: &str, now_ms: i64) -> String {
    let slug = sanitize_drawing_filename(strip_drawing_suffix(name));
    if slug.is_empty() {
        format!("assets/drawing-{}{suffix}", now_ms.max(0))
    } else {
        format!("assets/{slug}{suffix}")
    }
}

/// What a drawing's name ends with, in small letters.
fn drawing_suffix(raw: &str) -> Option<&'static str> {
    [".excalidraw.md", ".excalidraw", ".svg"]
        .into_iter()
        .find(|suffix| ends_with_ci(raw, suffix))
}

fn strip_drawing_suffix(raw: &str) -> &str {
    &raw[..raw.len() - drawing_suffix(raw).map_or(0, str::len)]
}

fn sanitize_drawing_filename(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    let mut in_letter = false;
    // Composed, as every path of the vault; a mark without a composed form stays with its letter.
    for ch in nfc(raw).chars() {
        in_letter = ch.is_alphanumeric() || (in_letter && is_mark(ch));
        if in_letter || ch == '_' || ch == '-' {
            out.push(ch);
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '.') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn drawing_display_name(path: &str) -> String {
    let base = paths::basename(path);
    let stripped = strip_drawing_suffix(base);
    if stripped.is_empty() {
        base.to_string()
    } else {
        stripped.to_string()
    }
}

fn ends_with_ci(text: &str, suffix: &str) -> bool {
    text.len() >= suffix.len()
        && text.is_char_boundary(text.len() - suffix.len())
        && text[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use brulion_drawing::svgwrite::{SvgOptions, to_svg};
    use brulion_vault::{MemFs, SystemClock};

    fn make_rect_dto(id: &str, opacity: Option<i32>) -> DrawingElementDto {
        DrawingElementDto {
            id: id.into(),
            kind: DrawingElementKind::Rect,
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 40.0,
            points: Vec::new(),
            stroke_color: "#ff7a66".into(),
            fill_color: None,
            stroke_width: 2.0,
            text: None,
            svg_path: None,
            opacity,
            stroke_dash: None,
            rotation: None,
            group_id: None,
            group_ids: Vec::new(),
            highlighter: None,
            font_size: None,
            start_arrowhead: None,
            end_arrowhead: None,
            file_id: None,
            flip_x: None,
            flip_y: None,
            locked: None,
            roundness: None,
        }
    }

    fn make_freedraw_dto(id: &str, opacity: Option<i32>) -> DrawingElementDto {
        DrawingElementDto {
            id: id.into(),
            kind: DrawingElementKind::Freedraw,
            x: 10.0,
            y: 10.0,
            width: 60.0,
            height: 20.0,
            points: vec![
                DrawingPointDto {
                    x: 10.0,
                    y: 10.0,
                    pressure: Some(0.5),
                },
                DrawingPointDto {
                    x: 40.0,
                    y: 20.0,
                    pressure: Some(0.5),
                },
                DrawingPointDto {
                    x: 70.0,
                    y: 30.0,
                    pressure: Some(0.5),
                },
            ],
            stroke_color: "#4dabf7".into(),
            fill_color: None,
            stroke_width: 3.0,
            text: None,
            svg_path: None,
            opacity,
            stroke_dash: None,
            rotation: None,
            group_id: None,
            group_ids: Vec::new(),
            highlighter: None,
            font_size: None,
            start_arrowhead: None,
            end_arrowhead: None,
            file_id: None,
            flip_x: None,
            flip_y: None,
            locked: None,
            roundness: None,
        }
    }

    #[test]
    fn drawing_opacity_contract_round_trips_and_writes_expected_svg() {
        let fs = Arc::new(MemFs::new());
        let clock = Arc::new(SystemClock);
        fs.mkdir_p("/vault");
        let mut vault = Vault::new("/vault", "", fs.clone(), clock);
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        // 1. Canonical 100% opacity writes no opacity="0.05" (nor opacity="1") and loads cleanly.
        let params_opaque = DrawingSaveParams {
            path: Some("assets/opaque.svg".into()),
            name: None,
            width: 400.0,
            height: 300.0,
            dark_backing: false,
            elements: vec![
                make_rect_dto("rect-100", Some(100)),
                make_freedraw_dto("pen-100", Some(100)),
                make_rect_dto("rect-none", None),
            ],
            insert_into_page_id: None,
            paper_pattern: None,
            paper_spacing: None,
            backdrop_path: None,
            backdrop_page: None,
            backdrop_opacity: None,
            expected_hash: None,
            only_new: false,
            vault_path: None,
        };
        let (saved_opaque, _) = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &params_opaque,
            1_000,
        )
        .expect("save opaque drawing");
        let svg_opaque = String::from_utf8(
            vault
                .read_binary(&saved_opaque.path)
                .expect("opaque svg bytes"),
        )
        .expect("utf8 svg");
        assert!(
            !svg_opaque.contains("opacity=\"0.05\""),
            "100% opacity must never produce 0.05: {svg_opaque}"
        );
        assert!(
            !svg_opaque.contains("fill-opacity=\"0.05\""),
            "100% opacity freedraw must never produce 0.05: {svg_opaque}"
        );
        assert!(
            !svg_opaque.contains(" opacity=\"0."),
            "100% opacity elements should omit fractional opacity attributes: {svg_opaque}"
        );
        let loaded_opaque = read_drawing_scene(
            &mut vault,
            &index,
            &mut DrawingBases::default(),
            &DrawingReadParams {
                path: saved_opaque.path,
            },
        )
        .expect("read opaque drawing");
        assert_eq!(loaded_opaque.elements.len(), 3);
        for el in &loaded_opaque.elements {
            assert_eq!(
                el.opacity, None,
                "canonical 100% opacity loads as None (implicit 100): {:?}",
                el
            );
        }

        // 2. Canonical 50% opacity emits opacity="0.5" / fill-opacity="0.5" and round-trips to Some(50).
        let params_half = DrawingSaveParams {
            path: Some("assets/half.svg".into()),
            name: None,
            width: 400.0,
            height: 300.0,
            dark_backing: false,
            elements: vec![
                make_rect_dto("rect-50", Some(50)),
                make_freedraw_dto("pen-50", Some(50)),
            ],
            insert_into_page_id: None,
            paper_pattern: None,
            paper_spacing: None,
            backdrop_path: None,
            backdrop_page: None,
            backdrop_opacity: None,
            expected_hash: None,
            only_new: false,
            vault_path: None,
        };
        let (saved_half, _) = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &params_half,
            2_000,
        )
        .expect("save half-opacity drawing");
        let svg_half =
            String::from_utf8(vault.read_binary(&saved_half.path).expect("half svg bytes"))
                .expect("utf8 svg");
        assert!(
            svg_half.contains("opacity=\"0.5\""),
            "rect with opacity 50 should write opacity=\"0.5\": {svg_half}"
        );
        assert!(
            svg_half.contains("fill-opacity=\"0.5\""),
            "freedraw with opacity 50 should write fill-opacity=\"0.5\": {svg_half}"
        );
        let loaded_half = read_drawing_scene(
            &mut vault,
            &index,
            &mut DrawingBases::default(),
            &DrawingReadParams {
                path: saved_half.path,
            },
        )
        .expect("read half-opacity drawing");
        assert_eq!(loaded_half.elements.len(), 2);
        assert_eq!(loaded_half.elements[0].opacity, Some(50));
        assert_eq!(loaded_half.elements[1].opacity, Some(50));

        // 3. Out-of-range low integer values stay clamped to canonical 5..=100 floor.
        let clamped_drawing = scene_dto_to_drawing(
            &DrawingSaveParams {
                path: None,
                name: Some("clamped".into()),
                width: 200.0,
                height: 200.0,
                dark_backing: false,
                elements: vec![make_rect_dto("rect-1", Some(1))],
                insert_into_page_id: None,
                paper_pattern: None,
                paper_spacing: None,
                backdrop_path: None,
                backdrop_page: None,
                backdrop_opacity: None,
                expected_hash: None,
                only_new: false,
                vault_path: None,
            },
            3_000,
            None,
            Vec::new(),
        );
        assert_eq!(clamped_drawing.strokes[0].opacity, 5);
        let dto = element_to_dto(&clamped_drawing.strokes[0], 0).expect("element dto");
        assert_eq!(dto.opacity, Some(5));
    }

    #[test]
    fn the_versions_drawings_were_made_from_are_kept_up_to_a_limit() {
        let drawing_of = |id: &str| {
            let mut params = turtle();
            params.elements[0].id = id.into();
            to_svg(
                &scene_dto_to_drawing(&params, 1, None, Vec::new()),
                &SvgOptions::default(),
            )
        };
        let files = ["raz", "dwa", "trzy"].map(drawing_of);
        let mut bases = DrawingBases {
            limit: files[0].len() + files[2].len(),
            ..DrawingBases::default()
        };
        let place = DrawingPlace {
            notebook: "/vault".into(),
            path: "assets/Żółw.svg".into(),
        };
        let mut keep = |file: &Vec<u8>| bases.keep(place.clone(), file.clone(), HashMap::new());
        let [first, second, again] = [&files[0], &files[1], &files[0]].map(&mut keep);
        assert_eq!(again, first);
        let third = keep(&files[2]);
        // The one read longest ago went.
        let gone = bases.file(&place, &second).expect_err("gone");
        assert_eq!(gone.code, "drawing_base_unknown", "{gone:?}");
        for (hash, id) in [(first, "raz"), (third, "trzy")] {
            let (_, file) = bases.file(&place, &hash).expect(id);
            assert_eq!(file.drawing.strokes[0].id, id);
        }
    }

    /// A notebook with an Excalidraw file, where another program writes `bytes` to
    /// `assets/Żółw.svg` just before the notebook's next write of it reaches the disk.
    fn vault_written_to_meanwhile(bytes: &'static [u8]) -> (Arc<MemFs>, Vault, VaultIndex) {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        assert!(fs.write_file(
            "/vault/Żółw.excalidraw",
            br#"{"type":"excalidraw","version":2,"elements":[],"appState":{},"files":{}}"#,
            None
        ));
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let index = VaultIndex::new(dialect_config(vault.config()));
        let disk = fs.clone();
        vault.set_before_rename_hook(Some(Arc::new(move |path: &str| {
            if path == "assets/Żółw.svg" && disk.file("/vault/assets/Żółw.svg").is_none() {
                assert!(disk.write_file("/vault/assets/Żółw.svg", bytes, None));
            }
        })));
        (fs, vault, index)
    }

    fn turtle() -> DrawingSaveParams {
        DrawingSaveParams {
            path: Some("assets/Żółw.svg".into()),
            name: None,
            width: 200.0,
            height: 200.0,
            dark_backing: false,
            elements: vec![make_rect_dto("moja", None)],
            insert_into_page_id: None,
            paper_pattern: None,
            paper_spacing: None,
            backdrop_path: None,
            backdrop_page: None,
            backdrop_opacity: None,
            expected_hash: None,
            only_new: false,
            vault_path: None,
        }
    }

    #[test]
    fn a_save_does_not_write_over_an_unreadable_file_that_arrived_meanwhile() {
        const CUT_OFF: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- pay";
        let (fs, mut vault, mut index) = vault_written_to_meanwhile(CUT_OFF);
        let error = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &turtle(),
            1_000,
        )
        .expect_err("the file is there now");
        assert_eq!(error.code, "drawing_unreadable", "{error:?}");
        assert_eq!(fs.file("/vault/assets/Żółw.svg").as_deref(), Some(CUT_OFF));
    }

    #[test]
    fn an_import_takes_the_next_name_when_its_own_arrived_meanwhile() {
        const THEIRS: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>";
        let (fs, mut vault, mut index) = vault_written_to_meanwhile(THEIRS);
        let made = import_excalidraw_drawing(
            &mut vault,
            &mut index,
            &DrawingImportExcalidrawParams {
                source_path: "Żółw.excalidraw".into(),
                target_name: None,
            },
            1_000,
        )
        .expect("imported");
        assert_eq!(made.path, "assets/Żółw 2.svg");
        assert_eq!(fs.file("/vault/assets/Żółw.svg").as_deref(), Some(THEIRS));
        assert!(fs.file("/vault/assets/Żółw 2.svg").is_some());
    }

    #[test]
    fn a_file_that_never_rests_is_an_error_with_its_reason() {
        let (fs, mut vault, mut index) = vault_written_to_meanwhile(b"");
        let theirs = scene_dto_to_drawing(&turtle(), 1, None, Vec::new());
        let (disk, count) = (fs.clone(), std::sync::Mutex::new(0));
        vault.set_before_rename_hook(Some(Arc::new(move |path: &str| {
            let mut n = count.lock().expect("count");
            *n += 1;
            let mut drawing = theirs.clone();
            drawing.strokes[0].id = format!("ich-{n}");
            let bytes = to_svg(&drawing, &SvgOptions::default());
            assert!(disk.write_file(&format!("/vault/{path}"), &bytes, None));
        })));
        let saved = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &turtle(),
            1_000,
        );
        let imported = import_excalidraw_drawing(
            &mut vault,
            &mut index,
            &DrawingImportExcalidrawParams {
                source_path: "Żółw.excalidraw".into(),
                target_name: None,
            },
            1_000,
        );
        for error in [saved.expect_err("save"), imported.expect_err("import")] {
            assert_eq!(error.code, "io_error", "{error:?}");
            assert!(error.message.contains("keeps changing it"), "{error:?}");
        }
        let there = fs.file("/vault/assets/Żółw.svg").expect("theirs");
        let there = read_drawing_file(&there).expect("whole").drawing;
        assert!(there.strokes[0].id.starts_with("ich-"));
    }

    /// A notebook with `assets/Żółw.svg` and the note `Ogród.md`; `meanwhile` is what another
    /// program does right before a write of the notebook reaches the disk.
    fn vault_with_note(
        note: &str,
        meanwhile: impl Fn(&MemFs, &str) + Send + Sync + 'static,
    ) -> (Arc<MemFs>, Vault, VaultIndex) {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        let there = to_svg(
            &scene_dto_to_drawing(&turtle(), 1, None, Vec::new()),
            &SvgOptions::default(),
        );
        assert!(fs.write_file("/vault/assets/Żółw.svg", &there, None));
        assert!(fs.write_file("/vault/Ogród.md", note.as_bytes(), None));
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let index = VaultIndex::new(dialect_config(vault.config()));
        let disk = fs.clone();
        vault.set_before_rename_hook(Some(Arc::new(move |path: &str| meanwhile(&disk, path))));
        (fs, vault, index)
    }

    #[test]
    fn a_drawing_changed_while_it_is_saved_is_a_conflict() {
        let theirs = to_svg(&Drawing::default(), &SvgOptions::default());
        let bytes = theirs.clone();
        let (fs, mut vault, mut index) = vault_with_note("", move |disk, path| {
            assert!(disk.write_file(&format!("/vault/{path}"), &bytes, None));
        });
        let path = "assets/Żółw.svg".to_owned();
        let read = read_drawing_scene(
            &mut vault,
            &index,
            &mut DrawingBases::default(),
            &DrawingReadParams { path },
        )
        .expect("read");
        let mut mine = turtle();
        mine.elements.push(make_rect_dto("nowa", None));
        mine.expected_hash = Some(read.hash);
        let error = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &mine,
            1_000,
        )
        .expect_err("refused");
        assert_eq!(error.code, "conflict", "{error:?}");
        assert_eq!(fs.file("/vault/assets/Żółw.svg"), Some(theirs));
    }

    #[test]
    fn a_note_changed_while_the_drawing_is_put_into_it_keeps_what_was_added() {
        const BEFORE: &str = "\u{feff}- Zażółć\r\n";
        const SINCE: &str = "\u{feff}- Zażółć\r\n- gęślą z tabletu\r\n\r\n";
        let (fs, mut vault, mut index) = vault_with_note(BEFORE, |disk, path| {
            let note = format!("/vault/{path}");
            if path == "Ogród.md" && disk.file(&note).as_deref() == Some(BEFORE.as_bytes()) {
                assert!(disk.write_file(&note, SINCE.as_bytes(), None));
            }
        });
        let mut params = turtle();
        params.insert_into_page_id = Some("Ogród.md".into());
        let (saved, inserted) = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &params,
            1_000,
        )
        .expect("saved");
        assert_eq!(saved.insert_error, None);
        assert_eq!(inserted.as_deref(), Some("Ogród.md"));
        assert_eq!(
            fs.file("/vault/Ogród.md")
                .map(|b| String::from_utf8(b).expect("UTF-8")),
            Some("\u{feff}- Zażółć\r\n- gęślą z tabletu\r\n- ![[assets/Żółw.svg]]\r\n".to_owned())
        );
    }

    #[test]
    fn a_note_that_cannot_take_the_drawing_is_told_beside_the_saved_drawing() {
        let count = std::sync::Mutex::new(0);
        let (fs, mut vault, mut index) = vault_with_note("- ich\n", move |disk, path| {
            let mut n = count.lock().expect("count");
            if path == "Ogród.md" && *n < DRAWING_WRITE_TRIES {
                *n += 1;
                let text = format!("- ich {n}\n");
                assert!(disk.write_file("/vault/Ogród.md", text.as_bytes(), None));
            }
        });
        let mut params = turtle();
        params.elements.push(make_rect_dto("nowa", None));
        params.insert_into_page_id = Some("Ogród.md".into());
        let (saved, inserted) = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &params,
            1_000,
        )
        .expect("saved");
        let why = saved.insert_error.expect("told");
        assert!(
            why.contains("Ogród.md") && why.contains("keeps changing it"),
            "{why}"
        );
        assert_eq!(inserted, None);
        let note = fs.file("/vault/Ogród.md").expect("note");
        assert_eq!(note, format!("- ich {DRAWING_WRITE_TRIES}\n").as_bytes());
        // Its hash is that of the drawing on the disk: pressing Save again is no conflict.
        params.expected_hash = Some(saved.hash);
        let (again, inserted) = save_drawing_scene(
            &mut vault,
            &mut index,
            &mut DrawingBases::default(),
            &params,
            2_000,
        )
        .expect("saved again");
        assert_eq!(again.insert_error, None);
        assert_eq!(inserted.as_deref(), Some("Ogród.md"));
    }
}
