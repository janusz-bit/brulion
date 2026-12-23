//! Wave 9 editor power features & drawing services for [`crate::AppShell`]:
//! - Natural-language date/time/reminder phrase parsing (`dates.parse` via `brulion-dates`)
//! - Stateful modal Vim editing (`vim.feed`, `vim.reset` via `brulion-vim`)
//! - Threaded note comments persisted under `.brulion/comments/` (`comments.*` via `brulion-comments`)
//! - Live custom theme pages (`themes.list`, `themes.apply` via `brulion-extensions::themepage`)
//! - Persistent interactive SVG drawings & Excalidraw import (`drawing.*` via `brulion-drawing`)

use std::collections::HashMap;
use std::fmt;

use brulion_comments::{Comment, CommentStore, comment_file};
use brulion_dates::{Now, Weekday, clock_time, format_human, iso_date, parse_natural_date};
use brulion_drawing::drawingfile::{DrawingFile, FileFormat, read_drawing_file};
use brulion_drawing::excalidraw::arrowhead_name;
use brulion_drawing::geom::Rect;
use brulion_drawing::model::{
    Arrowhead, Background, Drawing, Element, ElementType, PaperTheme, ReadError, StrokeStyle, Tool,
    normalize_stroke,
};
use brulion_drawing::palette::FALLBACK_INK;
use brulion_drawing::stroke::{StrokePoint, outline_options, outline_to_svg_path, stroke_outline};
use brulion_drawing::svgwrite::{SvgOptions, picture_rect, safe_color, to_svg};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::themepage::{
    ThemeIssue, ThemeIssueKind, is_theme_page, parse_theme_page, theme_description,
};
use brulion_index::VaultIndex;
use brulion_markdown::{ParsedNote, is_encrypted_note_path, parse_note};
use brulion_notebook::dialect_config;
use brulion_qtjson::Value as QtJsonValue;
use brulion_util::paths;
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
const MAX_DRAWING_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DRAWING_ELEMENTS: usize = 5_000;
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

/// Read an `.svg` drawing (from `assets/`) or an Excalidraw file (`.excalidraw` /
/// `.excalidraw.md`) into an editable [`DrawingSceneDto`].
pub fn read_drawing_scene(
    vault: &mut Vault,
    params: &DrawingReadParams,
) -> Result<DrawingSceneDto, RpcError> {
    let path = validate_readable_drawing_path(&params.path)?;
    let (bytes, parsed) = read_drawing_at(vault, &path)?
        .ok_or_else(|| RpcError::not_found(format!("Drawing not found: {path}")))?;
    Ok(drawing_to_scene_dto(
        path,
        &parsed.drawing,
        Some(drawing_bytes_hash(&bytes)),
    ))
}

fn drawing_bytes_hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn check_expected_hash(
    target_path: &str,
    expected_hash: Option<&str>,
    known: Option<&[u8]>,
) -> Result<(), RpcError> {
    let Some(raw_expected) = expected_hash else {
        return Ok(());
    };
    let expected = raw_expected.trim();
    if expected.is_empty() {
        return if known.is_some() {
            Err(RpcError::new(
                "conflict",
                format!(
                    "Nothing was written, {target_path} already exists — save under another name to keep both"
                ),
            ))
        } else {
            Ok(())
        };
    }
    match known {
        Some(bytes) if drawing_bytes_hash(bytes).eq_ignore_ascii_case(expected) => Ok(()),
        Some(_) => Err(RpcError::new(
            "conflict",
            format!(
                "Nothing was written, {target_path} changed since it was opened — save under another name to keep both"
            ),
        )),
        None => Err(RpcError::new(
            "conflict",
            format!(
                "Nothing was written, {target_path} was removed since it was opened — save under another name to keep your work"
            ),
        )),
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

/// The SVG file of `drawing`; one too large to be opened again is refused before it is written.
fn drawing_svg(drawing: &Drawing) -> Result<Vec<u8>, RpcError> {
    let svg = to_svg(drawing, &SvgOptions::default());
    if svg.len() as u64 > MAX_DRAWING_BYTES {
        return Err(RpcError::new(
            "drawing_too_large",
            format!(
                "Nothing was written: the drawing would take over {MAX_DRAWING_BYTES} bytes and could not be opened again"
            ),
        ));
    }
    Ok(svg)
}

/// The error of a write that did not happen: the vault names none for a file that kept changing.
fn not_written(vault: &Vault, path: &str, outcome: WriteOutcome) -> RpcError {
    RpcError::io(if outcome == WriteOutcome::Changed {
        format!("{path} was not written: another program keeps changing it")
    } else {
        vault.error_string().to_string()
    })
}

/// Save an interactive [`DrawingSaveParams`] scene to `assets/<name>.svg` using
/// `brulion_drawing::svgwrite::to_svg` (embedding the Excalidraw scene for lossless round-trip),
/// optionally inserting `![[assets/<name>.svg]]` into `insert_into_page_id`. A file already there
/// that cannot be read as a drawing is left as it is (`drawing_unreadable`). When `expected_hash`
/// is given, a target whose bytes differ (or that already exists when empty) is left as it is
/// (`conflict`). The embed note is written with `write_text_if_unchanged` (`conflict` if changed).
pub fn save_drawing_scene(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &DrawingSaveParams,
    now_ms: i64,
) -> Result<(DrawingSaveResult, Option<String>), RpcError> {
    if params.elements.len() > MAX_DRAWING_ELEMENTS {
        return Err(RpcError::invalid_params(format!(
            "Too many drawing elements (max {MAX_DRAWING_ELEMENTS})"
        )));
    }
    let target_path =
        resolve_asset_svg_target(params.path.as_deref(), params.name.as_deref(), now_ms)?;

    // The note the drawing is embedded into is read first: one that is missing, encrypted, not
    // UTF-8 or unreadable refuses the call before any `.svg` is written (a note that is not
    // UTF-8 would be saved with U+FFFD in place of its letters).
    let embed = match params.insert_into_page_id.as_deref() {
        Some(raw_page_id) if !raw_page_id.trim().is_empty() => {
            let page_id = normalize_vault_note_path(raw_page_id)?;
            if is_encrypted_note_path(&page_id) {
                return Err(RpcError::invalid_params(
                    "Cannot automatically append drawing link into an encrypted .mdenc note",
                ));
            }
            let existing = read_utf8_for_edit(vault, &page_id)?
                .ok_or_else(|| RpcError::not_found(format!("Page not found: {page_id}")))?;
            Some((page_id, existing))
        }
        _ => None,
    };

    // Written only over what was read; when `expected_hash` is set, a file that changed from it
    // refuses with `conflict` instead of overwriting the other program's change.
    let mut tries = 0;
    let (drawing, svg_bytes) = loop {
        let (known, existing) = drawing_to_replace(vault, &target_path)?.unzip();
        check_expected_hash(
            &target_path,
            params.expected_hash.as_deref(),
            known.as_deref(),
        )?;
        let drawing = scene_dto_to_drawing(params, now_ms, existing.as_ref().map(|f| &f.drawing));
        let svg = drawing_svg(&drawing)?;
        tries += 1;
        match vault.write_binary_if_unchanged(
            &target_path,
            &svg,
            known.as_deref(),
            ChangeSource::User,
        ) {
            WriteOutcome::Written => break (drawing, svg),
            WriteOutcome::Changed
                if params.expected_hash.is_none() && tries < DRAWING_WRITE_TRIES => {}
            WriteOutcome::Changed if params.expected_hash.is_some() => {
                let (now_bytes, _) = drawing_to_replace(vault, &target_path)?.unzip();
                check_expected_hash(
                    &target_path,
                    params.expected_hash.as_deref(),
                    now_bytes.as_deref(),
                )?;
                if tries >= DRAWING_WRITE_TRIES {
                    return Err(not_written(vault, &target_path, WriteOutcome::Changed));
                }
            }
            outcome => return Err(not_written(vault, &target_path, outcome)),
        }
    };

    let saved_hash = drawing_bytes_hash(&svg_bytes);
    let mut inserted_page: Option<String> = None;
    if let Some((page_id, existing)) = embed {
        let embed_line = format!("![[{target_path}]]");
        if !existing.contains(&embed_line) {
            // In the note's own line ending (that of its first line break).
            let eol = match existing.find('\n') {
                Some(i) if i > 0 && existing.as_bytes()[i - 1] == b'\r' => "\r\n",
                _ => "\n",
            };
            let trimmed_end = existing.trim_end_matches(['\n', '\r']);
            let updated = if trimmed_end.is_empty() {
                format!("- {embed_line}{eol}")
            } else {
                format!("{trimmed_end}{eol}- {embed_line}{eol}")
            };
            match vault.write_text_if_unchanged(&page_id, &updated, &existing, ChangeSource::User) {
                WriteOutcome::Written => inserted_page = Some(page_id),
                WriteOutcome::Changed => {
                    sync_vault_events(vault, index);
                    let current = vault.read_text(&page_id).unwrap_or_default();
                    return Err(RpcError::page_conflict(
                        &page_id,
                        current,
                        format!(
                            "The drawing was saved to {target_path}, but {page_id} changed meanwhile so its link was not added"
                        ),
                    ));
                }
                WriteOutcome::Failed => {
                    sync_vault_events(vault, index);
                    return Err(RpcError::io(vault.error_string().to_string()));
                }
            }
        }
    }

    sync_vault_events(vault, index);
    Ok((
        DrawingSaveResult {
            path: target_path,
            size_bytes: svg_bytes.len() as u64,
            element_count: drawing.strokes.len(),
            hash: Some(saved_hash),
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
    let (_, parsed) = read_drawing_at(vault, &source_path)?
        .ok_or_else(|| RpcError::not_found(format!("Excalidraw file not found: {source_path}")))?;
    if !matches!(
        parsed.format,
        FileFormat::Excalidraw | FileFormat::ExcalidrawMarkdown
    ) {
        return Err(RpcError::invalid_params(format!(
            "'{source_path}' is not a valid Excalidraw file"
        )));
    }

    let default_name = drawing_display_name(&source_path);
    let requested_name = params
        .target_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_name);
    let wanted = resolve_asset_svg_target(None, Some(requested_name), now_ms)?;
    let svg_bytes = drawing_svg(&parsed.drawing)?;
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

fn drawing_to_scene_dto(path: String, drawing: &Drawing, hash: Option<String>) -> DrawingSceneDto {
    let pic = picture_rect(drawing);
    let width = pic.w.max(DEFAULT_DRAWING_WIDTH);
    let height = pic.h.max(DEFAULT_DRAWING_HEIGHT);
    let dark_backing = drawing.theme == PaperTheme::Dark;

    let elements = drawing
        .strokes
        .iter()
        .enumerate()
        .filter_map(|(idx, el)| element_to_dto(el, idx))
        .collect();

    let paper_pattern = drawing
        .app_state
        .get("brulionPaperPattern")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| match drawing.background {
            Background::Plain => None,
            Background::Lines => Some("ruled".to_string()),
            Background::Grid => Some("grid".to_string()),
        });
    let paper_spacing = drawing
        .app_state
        .get("brulionPaperSpacing")
        .filter(|v| v.is_double())
        .map(|v| v.to_double());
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
        hash,
    }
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
            let outline = stroke_outline(
                &el.points,
                &outline_options(stroke_width, el.simulate_pressure, true),
            );
            let d = outline_to_svg_path(&outline, 0.0, 0.0);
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
                svg_path: (!d.is_empty()).then_some(d),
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
            roundness,
        }),
    }
}

fn scene_dto_to_drawing(
    params: &DrawingSaveParams,
    now_ms: i64,
    existing: Option<&Drawing>,
) -> Drawing {
    let background = match params.paper_pattern.as_deref() {
        Some("ruled" | "lines") => Background::Lines,
        Some("grid" | "dots" | "isometric") => Background::Grid,
        _ => Background::Plain,
    };
    let mut drawing = Drawing {
        theme: if params.dark_backing {
            PaperTheme::Dark
        } else {
            PaperTheme::Auto
        },
        background,
        app_state: existing.map(|d| d.app_state.clone()).unwrap_or_default(),
        files: existing.map(|d| d.files.clone()).unwrap_or_default(),
        foreign: existing.map(|d| d.foreign.clone()).unwrap_or_default(),
        scene: existing.map(|d| d.scene.clone()).unwrap_or_default(),
        ..Drawing::default()
    };

    if let Some(pat) = params.paper_pattern.as_deref().filter(|s| !s.is_empty()) {
        drawing
            .app_state
            .insert("brulionPaperPattern".to_string(), QtJsonValue::from(pat));
    }
    if let Some(spacing) = params.paper_spacing.filter(|v| v.is_finite() && *v > 0.0) {
        drawing.app_state.insert(
            "brulionPaperSpacing".to_string(),
            QtJsonValue::from(spacing),
        );
    }
    if let Some(bp) = params.backdrop_path.as_deref().filter(|s| !s.is_empty()) {
        drawing
            .app_state
            .insert("brulionBackdropPath".to_string(), QtJsonValue::from(bp));
    }
    if let Some(page) = params.backdrop_page.filter(|p| *p >= 1) {
        drawing.app_state.insert(
            "brulionBackdropPage".to_string(),
            QtJsonValue::from(f64::from(page)),
        );
    }
    if let Some(op) = params.backdrop_opacity.filter(|v| v.is_finite()) {
        drawing.app_state.insert(
            "brulionBackdropOpacity".to_string(),
            QtJsonValue::from(op.clamp(0.05, 1.0)),
        );
    }

    let existing_by_id: HashMap<&str, &Element> = existing
        .map(|d| {
            d.strokes
                .iter()
                .filter(|el| !el.id.is_empty())
                .map(|el| (el.id.as_str(), el))
                .collect()
        })
        .unwrap_or_default();

    for (idx, dto) in params.elements.iter().enumerate() {
        let id = if dto.id.trim().is_empty() {
            format!("el-{idx}")
        } else {
            dto.id.trim().to_string()
        };
        let prev_el = existing_by_id.get(id.as_str()).copied();
        let color = safe_color(&dto.stroke_color, FALLBACK_INK);
        let fill = dto
            .fill_color
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("transparent"))
            .map(|c| safe_color(c, "transparent"))
            .unwrap_or_else(|| "transparent".to_string());
        let width = if dto.stroke_width.is_finite() {
            dto.stroke_width.clamp(0.5, 48.0)
        } else {
            2.0
        };
        let x = finite_or(dto.x, 0.0);
        let y = finite_or(dto.y, 0.0);
        let w = finite_or(dto.width, 0.0);
        let h = finite_or(dto.height, 0.0);
        let opacity = dto.opacity.map(|o| o.clamp(5, 100)).unwrap_or(100);
        let stroke_style = match dto.stroke_dash.as_deref() {
            Some("dashed") => StrokeStyle::Dashed,
            Some("dotted") => StrokeStyle::Dotted,
            _ => StrokeStyle::Solid,
        };
        let angle = dto.rotation.filter(|a| a.is_finite()).unwrap_or(0.0);
        let group_ids: Vec<String> = if !dto.group_ids.is_empty() {
            dto.group_ids
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        } else if let Some(single) = dto
            .group_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Some(prev) = prev_el
                && prev.group_ids.first().map(String::as_str) == Some(single)
            {
                prev.group_ids.clone()
            } else {
                vec![single.to_string()]
            }
        } else {
            Vec::new()
        };

        let mut el = prev_el.cloned().unwrap_or_default();
        el.id = id;
        el.color = color;
        el.fill = fill;
        el.width = width;
        el.opacity = opacity;
        el.stroke_style = stroke_style;
        el.angle = angle;
        el.group_ids = group_ids;
        if let Some(r) = dto.roundness {
            el.roundness = r.clamp(0, 3);
        }
        if el.seed == 0 {
            el.seed = (idx as i32) + 1;
        }
        el.updated = now_ms;

        match dto.kind {
            DrawingElementKind::Freedraw => {
                el.r#type = ElementType::Freedraw;
                let is_hi = dto.highlighter.unwrap_or(false);
                el.tool = if is_hi { Tool::Highlighter } else { Tool::Pen };
                let has_real_pressure = dto
                    .points
                    .iter()
                    .any(|p| p.pressure.is_some_and(|v| (v - 0.5).abs() > 0.01));
                el.simulate_pressure = !has_real_pressure;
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
                el.r#box = Rect::new(x, y, w.abs().max(1.0), h.abs().max(1.0));
            }
            DrawingElementKind::Diamond => {
                el.r#type = ElementType::Diamond;
                el.r#box = Rect::new(x, y, w.abs().max(1.0), h.abs().max(1.0));
            }
            DrawingElementKind::Ellipse => {
                el.r#type = ElementType::Ellipse;
                el.r#box = Rect::new(x, y, w.abs().max(1.0), h.abs().max(1.0));
            }
            DrawingElementKind::Line => {
                el.r#type = ElementType::Line;
                el.start_arrowhead =
                    parse_arrowhead_name(dto.start_arrowhead.as_deref()).unwrap_or(Arrowhead::None);
                el.end_arrowhead =
                    parse_arrowhead_name(dto.end_arrowhead.as_deref()).unwrap_or(Arrowhead::None);
                el.points = linear_points(dto, x, y, w, h);
                normalize_stroke(&mut el);
            }
            DrawingElementKind::Arrow => {
                el.r#type = ElementType::Arrow;
                let parsed_start = parse_arrowhead_name(dto.start_arrowhead.as_deref());
                let parsed_end = parse_arrowhead_name(dto.end_arrowhead.as_deref());
                if parsed_start.is_some() || parsed_end.is_some() {
                    el.start_arrowhead = parsed_start.unwrap_or(Arrowhead::None);
                    el.end_arrowhead = parsed_end.unwrap_or(Arrowhead::None);
                } else if el.start_arrowhead == Arrowhead::None
                    && el.end_arrowhead == Arrowhead::None
                {
                    el.end_arrowhead = Arrowhead::Arrow;
                }
                el.points = linear_points(dto, x, y, w, h);
                normalize_stroke(&mut el);
            }
            DrawingElementKind::Text => {
                let text = dto.text.clone().unwrap_or_default();
                el.r#type = ElementType::Text;
                el.text = text.clone();
                el.original_text = text;
                if let Some(fs) = dto.font_size.filter(|v| v.is_finite() && *v > 0.0) {
                    el.font_size = fs.clamp(6.0, 256.0);
                } else if let Some(prev) = prev_el
                    && prev.font_size.is_finite()
                    && prev.font_size > 0.0
                {
                    el.font_size = prev.font_size;
                } else {
                    el.font_size = (width * 6.0).clamp(16.0, 48.0);
                }
                el.r#box = Rect::new(x, y, w.abs().max(40.0), h.abs().max(28.0));
            }
            DrawingElementKind::Image => {
                el.r#type = ElementType::Image;
                if let Some(fid) = dto
                    .file_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    el.file_id = fid.to_string();
                }
                el.r#box = Rect::new(x, y, w.abs().max(1.0), h.abs().max(1.0));
            }
        }

        drawing.strokes.push(el);
    }

    drawing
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

fn resolve_asset_svg_target(
    explicit_path: Option<&str>,
    name: Option<&str>,
    now_ms: i64,
) -> Result<String, RpcError> {
    if let Some(raw_path) = explicit_path.map(str::trim).filter(|s| !s.is_empty()) {
        reject_unsafe_path_chars(raw_path)?;
        let norm = paths::normalize(raw_path);
        if !norm.starts_with("assets/") || !ends_with_ci(&norm, ".svg") {
            return Err(RpcError::invalid_params(format!(
                "Drawing save path must stay inside assets/ and end with .svg: {raw_path}"
            )));
        }
        let stem = strip_drawing_suffix(norm.strip_prefix("assets/").unwrap_or(""));
        if stem.is_empty() {
            return Err(RpcError::invalid_params("Drawing filename cannot be empty"));
        }
        return Ok(norm);
    }

    let raw_name = name.map(str::trim).unwrap_or("");
    let stripped = strip_drawing_suffix(raw_name);
    let slug = sanitize_drawing_filename(stripped);
    let final_stem = if slug.is_empty() {
        format!("drawing-{}", now_ms.max(0))
    } else {
        slug
    };
    Ok(format!("assets/{final_stem}.svg"))
}

fn strip_drawing_suffix(raw: &str) -> &str {
    for suffix in [".excalidraw.md", ".excalidraw", ".svg"] {
        if raw.len() >= suffix.len()
            && raw.is_char_boundary(raw.len() - suffix.len())
            && raw[raw.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
        {
            return &raw[..raw.len() - suffix.len()];
        }
    }
    raw
}

fn sanitize_drawing_filename(raw: &str) -> String {
    let composed = brulion_util::unicode::nfc(raw);
    let mut out = String::with_capacity(composed.len());
    let mut prev_dash = false;
    for ch in composed.chars() {
        if ch.is_alphanumeric() || ch == '_' || ch == '-' {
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

    use brulion_vault::{MemFs, SystemClock, VaultFs};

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
        };
        let (saved_opaque, _) = save_drawing_scene(&mut vault, &mut index, &params_opaque, 1_000)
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
        };
        let (saved_half, _) = save_drawing_scene(&mut vault, &mut index, &params_half, 2_000)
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
            },
            3_000,
            None,
        );
        assert_eq!(clamped_drawing.strokes[0].opacity, 5);
        let dto = element_to_dto(&clamped_drawing.strokes[0], 0).expect("element dto");
        assert_eq!(dto.opacity, Some(5));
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
        }
    }

    #[test]
    fn a_save_does_not_write_over_an_unreadable_file_that_arrived_meanwhile() {
        const CUT_OFF: &[u8] = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- pay";
        let (fs, mut vault, mut index) = vault_written_to_meanwhile(CUT_OFF);
        let error = save_drawing_scene(&mut vault, &mut index, &turtle(), 1_000)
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
        let theirs = scene_dto_to_drawing(&turtle(), 1, None);
        let (disk, count) = (fs.clone(), std::sync::Mutex::new(0));
        vault.set_before_rename_hook(Some(Arc::new(move |path: &str| {
            let mut n = count.lock().expect("count");
            *n += 1;
            let mut drawing = theirs.clone();
            drawing.strokes[0].id = format!("ich-{n}");
            let bytes = to_svg(&drawing, &SvgOptions::default());
            assert!(disk.write_file(&format!("/vault/{path}"), &bytes, None));
        })));
        let saved = save_drawing_scene(&mut vault, &mut index, &turtle(), 1_000);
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

    #[test]
    fn sanitize_drawing_filename_preserves_polish_nfc_and_nfd() {
        // Precomposed (NFC) and decomposed (NFD, as on macOS) forms must both produce NFC output.
        let nfc_turtle = "Żółw";
        let nfd_turtle = "Z\u{0307}o\u{0301}łw";
        assert_eq!(sanitize_drawing_filename(nfc_turtle), "Żółw");
        assert_eq!(sanitize_drawing_filename(nfd_turtle), "Żółw");
        assert_eq!(
            resolve_asset_svg_target(None, Some(nfd_turtle), 1_000).expect("nfd target"),
            "assets/Żółw.svg"
        );
        assert_eq!(
            resolve_asset_svg_target(None, Some("Z\u{0307}o\u{0301}łw.svg"), 1_000)
                .expect("nfd with ext"),
            "assets/Żółw.svg"
        );

        let nfc_pangram = "zażółć gęślą jaźń";
        let nfd_pangram =
            "zaz\u{0307}o\u{0301}łc\u{0301} ge\u{0328}s\u{0301}la\u{0328} jaz\u{0301}n\u{0301}";
        assert_eq!(sanitize_drawing_filename(nfc_pangram), "zażółć-gęślą-jaźń");
        assert_eq!(sanitize_drawing_filename(nfd_pangram), "zażółć-gęślą-jaźń");

        let nfc_upper = "ĄĆĘŁŃÓŚŹŻ";
        let nfd_upper = "A\u{0328}C\u{0301}E\u{0328}ŁN\u{0301}O\u{0301}S\u{0301}Z\u{0301}Z\u{0307}";
        assert_eq!(sanitize_drawing_filename(nfc_upper), "ĄĆĘŁŃÓŚŹŻ");
        assert_eq!(sanitize_drawing_filename(nfd_upper), "ĄĆĘŁŃÓŚŹŻ");
    }

    #[test]
    fn save_drawing_refuses_when_file_changed_externally_and_preserves_bytes() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        // Initial save as a brand-new drawing (`expected_hash: Some("")`).
        let mut first = turtle();
        first.expected_hash = Some(String::new());
        let (saved1, _) =
            save_drawing_scene(&mut vault, &mut index, &first, 1_000).expect("initial save");
        let hash1 = saved1.hash.expect("save hash");
        assert_eq!(hash1.len(), 64);

        // Reading returns the exact same hash.
        let opened = read_drawing_scene(
            &mut vault,
            &DrawingReadParams {
                path: saved1.path.clone(),
            },
        )
        .expect("read drawing");
        assert_eq!(opened.hash.as_deref(), Some(hash1.as_str()));

        // Another program edits the drawing externally.
        let mut external_params = turtle();
        external_params.elements = vec![make_rect_dto("z-drugiego-urzadzenia", None)];
        let external_drawing = scene_dto_to_drawing(&external_params, 2_000, None);
        let external_bytes = to_svg(&external_drawing, &SvgOptions::default());
        assert!(fs.write_file("/vault/assets/Żółw.svg", &external_bytes, None));

        // Saving from the stale board fails with `conflict` and preserves external bytes verbatim.
        let mut mine = turtle();
        mine.elements = vec![make_rect_dto("moje-kreski", None)];
        mine.expected_hash = opened.hash.clone();
        let err = save_drawing_scene(&mut vault, &mut index, &mine, 3_000)
            .expect_err("stale save must fail with conflict");
        assert_eq!(err.code, "conflict", "{err:?}");
        assert!(err.conflict.is_none(), "{err:?}");
        assert_eq!(
            fs.file("/vault/assets/Żółw.svg").as_deref(),
            Some(external_bytes.as_slice())
        );

        // Saving under another name succeeds and leaves both versions intact.
        let mut copy = mine.clone();
        copy.path = Some("assets/Żółw kopia.svg".into());
        copy.expected_hash = Some(String::new());
        let (saved_copy, _) =
            save_drawing_scene(&mut vault, &mut index, &copy, 4_000).expect("save as copy");
        assert_eq!(saved_copy.path, "assets/Żółw kopia.svg");
        assert_eq!(
            fs.file("/vault/assets/Żółw.svg").as_deref(),
            Some(external_bytes.as_slice())
        );
        let copy_scene = read_drawing_scene(
            &mut vault,
            &DrawingReadParams {
                path: saved_copy.path,
            },
        )
        .expect("read copy");
        assert_eq!(copy_scene.elements[0].id, "moje-kreski");
    }

    #[test]
    fn save_drawing_refuses_when_file_removed_or_already_exists_for_new() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        let mut initial = turtle();
        initial.expected_hash = Some(String::new());
        let (saved, _) =
            save_drawing_scene(&mut vault, &mut index, &initial, 1_000).expect("initial save");
        let orig_bytes = fs.file("/vault/assets/Żółw.svg").expect("saved bytes");
        let hash = saved.hash.expect("hash");

        // Saving as "new" (`expected_hash: Some("")`) must refuse to overwrite an existing file.
        let mut overwrite = turtle();
        overwrite.elements = vec![make_rect_dto("nadpisane", None)];
        overwrite.expected_hash = Some(String::new());
        let err = save_drawing_scene(&mut vault, &mut index, &overwrite, 2_000)
            .expect_err("must not overwrite existing file when expecting absent");
        assert_eq!(err.code, "conflict", "{err:?}");
        assert_eq!(
            fs.file("/vault/assets/Żółw.svg").as_deref(),
            Some(orig_bytes.as_slice())
        );

        // Removing the file externally makes saving with the old hash fail with `conflict`.
        assert!(fs.remove_file("/vault/assets/Żółw.svg"));
        let mut stale = turtle();
        stale.expected_hash = Some(hash);
        let err = save_drawing_scene(&mut vault, &mut index, &stale, 3_000)
            .expect_err("must fail with conflict when file was removed");
        assert_eq!(err.code, "conflict", "{err:?}");
        assert!(fs.file("/vault/assets/Żółw.svg").is_none());
    }

    #[test]
    fn save_drawing_concurrent_change_returns_conflict_and_preserves_bytes() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        let mut initial = turtle();
        initial.expected_hash = Some(String::new());
        let (saved, _) =
            save_drawing_scene(&mut vault, &mut index, &initial, 1_000).expect("initial save");
        let opened_hash = saved.hash.expect("hash");

        // Simulate another program writing right before the rename lands.
        let mut other_params = turtle();
        other_params.elements = vec![make_rect_dto("wyscig", None)];
        let other_bytes = to_svg(
            &scene_dto_to_drawing(&other_params, 2_000, None),
            &SvgOptions::default(),
        );
        let disk = fs.clone();
        let bytes_for_hook = other_bytes.clone();
        let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fired_hook = fired.clone();
        vault.set_before_rename_hook(Some(Arc::new(move |path: &str| {
            if path == "assets/Żółw.svg"
                && !fired_hook.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                assert!(disk.write_file("/vault/assets/Żółw.svg", &bytes_for_hook, None));
            }
        })));

        let mut mine = turtle();
        mine.elements = vec![make_rect_dto("moje", None)];
        mine.expected_hash = Some(opened_hash);
        let err = save_drawing_scene(&mut vault, &mut index, &mine, 3_000)
            .expect_err("concurrent change must return conflict");
        assert_eq!(err.code, "conflict", "{err:?}");
        assert_eq!(
            fs.file("/vault/assets/Żółw.svg").as_deref(),
            Some(other_bytes.as_slice())
        );
    }

    #[test]
    fn save_drawing_succeeds_with_matching_hash_and_updates_hash() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        let mut p1 = turtle();
        p1.expected_hash = Some(String::new());
        let (s1, _) = save_drawing_scene(&mut vault, &mut index, &p1, 1_000).expect("save 1");
        let h1 = s1.hash.expect("hash 1");

        let mut p2 = turtle();
        p2.elements = vec![make_rect_dto("druga", None)];
        p2.expected_hash = Some(h1.clone());
        let (s2, _) = save_drawing_scene(&mut vault, &mut index, &p2, 2_000).expect("save 2");
        let h2 = s2.hash.expect("hash 2");
        assert_ne!(h1, h2);

        let loaded = read_drawing_scene(
            &mut vault,
            &DrawingReadParams {
                path: "assets/Żółw.svg".into(),
            },
        )
        .expect("read 2");
        assert_eq!(loaded.hash.as_deref(), Some(h2.as_str()));
        assert_eq!(loaded.elements[0].id, "druga");
    }

    #[test]
    fn save_drawing_embed_page_uses_if_unchanged_and_preserves_external_edit() {
        const NOTE_PATH: &str = "Ogród.md";
        const INITIAL_NOTE: &[u8] = b"- pierwsza linia\n";
        const EXTERNAL_NOTE: &[u8] = b"- zmienione przez inny program\n";

        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/vault/assets");
        assert!(fs.write_file("/vault/Ogród.md", INITIAL_NOTE, None));
        let mut vault = Vault::new("/vault", "", fs.clone(), Arc::new(SystemClock));
        vault.open().expect("open vault");
        let mut index = VaultIndex::new(dialect_config(vault.config()));

        // Modify the embed page right before the drawing SVG rename completes — i.e. after
        // `save_drawing_scene` read the note and before it writes the embed link back.
        let disk = fs.clone();
        let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let fired_hook = fired.clone();
        vault.set_before_rename_hook(Some(Arc::new(move |path: &str| {
            if path == "assets/Żółw.svg"
                && !fired_hook.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                assert!(disk.write_file("/vault/Ogród.md", EXTERNAL_NOTE, None));
            }
        })));

        let mut params = turtle();
        params.insert_into_page_id = Some(NOTE_PATH.into());
        params.expected_hash = Some(String::new());
        let err = save_drawing_scene(&mut vault, &mut index, &params, 1_000)
            .expect_err("embed page conflict must be reported");
        assert_eq!(err.code, "conflict", "{err:?}");
        let conflict = err.conflict.expect("page conflict payload");
        assert_eq!(conflict.page_id, NOTE_PATH);
        assert_eq!(
            conflict.current_content,
            String::from_utf8_lossy(EXTERNAL_NOTE)
        );
        // External note bytes must remain completely untouched, and the drawing SVG is saved.
        assert_eq!(fs.file("/vault/Ogród.md").as_deref(), Some(EXTERNAL_NOTE));
        assert!(fs.file("/vault/assets/Żółw.svg").is_some());
    }
}
