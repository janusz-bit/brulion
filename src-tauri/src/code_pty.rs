//! Persistent interactive PTY terminal sessions for Code mode (Milestone 10A).
//!
//! Built on `brulion-term` (xterm/VT100 parser, screen, alternate screen, scrollback search,
//! key encoder, link detection) and `brulion-app-terminal::shell` (cross-platform shell launch
//! helpers) with zero `unsafe` code (`#![forbid(unsafe_code)]`).
//!
//! On Unix desktops (Linux/macOS), sessions spawn inside a real OS pseudo-terminal (`pty.openpty()`
//! and `TIOCSWINSZ` resize support via a minimal in-process Python 3 PTY bridge) so interactive
//! TUIs (`vim`, `less`, `htop`, `git log`, REPLs, colorized CLIs) receive a true TTY. When Python 3
//! is unavailable or on Windows/Android, sessions degrade cleanly to piped interactive shells.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, TryLockError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use brulion_app_terminal::shell::{is_appimage_variable, shell_kind, shell_launch};
use brulion_term::keys::{encode_key, encode_paste, key as term_key, modifier as term_mod};
use brulion_term::links::{LinkKind, find_links};
use brulion_term::screentext::find_text;
use brulion_term::{
    Color, ColorKind, CursorShape, Event as TermEvent, InputModes, Line, Screen, Terminal, attr,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::code_mode::{CodeModeRuntime, CodeOkDto};
use crate::paths::{normalize_root_str, strip_windows_verbatim_prefix};

pub const EVENT_TERMINAL_OUTPUT: &str = "brulion://terminal-output";

const DEFAULT_PTY_COLS: u16 = 100;
const DEFAULT_PTY_ROWS: u16 = 28;
const MAX_PTY_COLS: u16 = 300;
const MAX_PTY_ROWS: u16 = 120;
const MIN_PTY_COLS: u16 = 20;
const MIN_PTY_ROWS: u16 = 5;
const PTY_SCROLLBACK_LIMIT: i32 = 5_000;
const MAX_CONCURRENT_SESSIONS: usize = 16;
const MAX_SNAPSHOT_HISTORY_LINES: usize = 200;

/// In-band control escape prefix intercepted exclusively by our Python PTY bridge to call
/// `fcntl.ioctl(master_fd, termios.TIOCSWINSZ, ...)` and deliver `SIGWINCH`.
const RESIZE_SENTINEL_PREFIX: &str = "\x1b]9999;brulion-resize;";
const RESIZE_SENTINEL_SUFFIX: &str = "\x07";

#[cfg(unix)]
const UNIX_PTY_BRIDGE_PY: &str = r#"
import fcntl, os, pty, select, signal, struct, subprocess, sys, termios

rows = int(sys.argv[1])
cols = int(sys.argv[2])
prog = sys.argv[3]
args = sys.argv[4:]

master, slave = pty.openpty()
def set_size(fd, r, c):
    try:
        fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", r, c, 0, 0))
    except OSError:
        pass

def setup_ctty():
    # `start_new_session=True` already invoked `os.setsid()`; fd 0 is the dup2'd slave PTY.
    try:
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)
    except OSError:
        pass

set_size(slave, rows, cols)
proc = subprocess.Popen(
    [prog] + args,
    stdin=slave,
    stdout=slave,
    stderr=slave,
    start_new_session=True,
    preexec_fn=setup_ctty,
    close_fds=True,
)
os.close(slave)

def hangup_child_group():
    if proc.poll() is None:
        try:
            os.killpg(proc.pid, signal.SIGHUP)
        except OSError:
            pass

stop_requested = False

def on_term_signal(_signum, _frame):
    global stop_requested
    stop_requested = True
    hangup_child_group()

for _sig in (signal.SIGTERM, signal.SIGHUP):
    try:
        signal.signal(_sig, on_term_signal)
    except (OSError, ValueError):
        pass

in_fd = sys.stdin.fileno()
out_fd = sys.stdout.fileno()
os.set_blocking(master, False)
os.set_blocking(in_fd, False)

def write_all(fd, data):
    view = memoryview(data)
    written = 0
    total = len(view)
    while written < total:
        try:
            n = os.write(fd, view[written:])
            if n <= 0:
                return False
            written += n
        except BlockingIOError:
            if fd == master and proc.poll() is not None:
                return False
            try:
                _, wready, _ = select.select([], [fd], [], 0.1)
                if not wready and fd == master and proc.poll() is not None:
                    return False
            except (OSError, ValueError):
                return False
        except InterruptedError:
            continue
        except OSError:
            return False
    return True

PREFIX = b"\x1b]9999;brulion-resize;"
buf = b""
stdin_open = True

def handle_stdin(chunk):
    global buf
    buf += chunk
    while True:
        idx = buf.find(PREFIX)
        if idx < 0:
            # Keep possible partial prefix at end of buffer
            keep = 0
            for k in range(1, min(len(PREFIX), len(buf)) + 1):
                if PREFIX.startswith(buf[-k:]):
                    keep = k
            send = buf[:-keep] if keep else buf
            buf = buf[-keep:] if keep else b""
            if send:
                write_all(master, send)
            return
        if idx > 0:
            write_all(master, buf[:idx])
            buf = buf[idx:]
        bel = buf.find(b"\x07", len(PREFIX))
        if bel < 0:
            return
        payload = buf[len(PREFIX):bel].decode("ascii", "ignore")
        buf = buf[bel + 1:]
        parts = payload.split(";")
        if len(parts) == 2:
            try:
                r = max(5, min(120, int(parts[0])))
                c = max(20, min(300, int(parts[1])))
                set_size(master, r, c)
                try:
                    os.killpg(proc.pid, signal.SIGWINCH)
                except OSError:
                    pass
            except ValueError:
                pass

try:
    while not stop_requested:
        rlist = [master] + ([in_fd] if stdin_open else [])
        try:
            ready, _, _ = select.select(rlist, [], [], 0.1)
        except InterruptedError:
            continue
        except (OSError, ValueError):
            break
        if master in ready:
            try:
                data = os.read(master, 8192)
                if not data:
                    break
                if not write_all(out_fd, data):
                    break
            except BlockingIOError:
                pass
            except OSError:
                break
        if stdin_open and in_fd in ready:
            try:
                chunk = os.read(in_fd, 4096)
                if not chunk:
                    stdin_open = False
                    hangup_child_group()
                    break
                else:
                    handle_stdin(chunk)
            except BlockingIOError:
                pass
            except OSError:
                stdin_open = False
                hangup_child_group()
                break
        if proc.poll() is not None:
            # Drain remaining master bytes
            for _ in range(16):
                try:
                    data = os.read(master, 8192)
                    if not data:
                        break
                    write_all(out_fd, data)
                except BlockingIOError:
                    break
                except OSError:
                    break
            break
finally:
    hangup_child_group()
    try:
        os.close(master)
    except OSError:
        pass
try:
    rc = proc.wait(timeout=1.0)
except subprocess.TimeoutExpired:
    try:
        os.killpg(proc.pid, signal.SIGTERM)
    except OSError:
        pass
    try:
        rc = proc.wait(timeout=0.5)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except OSError:
            pass
        rc = proc.wait()
# A signal death comes back as -sig: report it the way shells do (128 + sig), not `rc & 0xff`.
sys.exit(128 - rc if rc < 0 else rc)
"#;

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySessionInfoDto {
    pub session_id: String,
    pub project_id: String,
    pub title: String,
    pub cwd: String,
    pub shell: String,
    pub cols: u16,
    pub rows: u16,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub uses_pty: bool,
    pub alt_screen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySpanDto {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dim: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverse: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strike: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyLinkDto {
    pub kind: String,
    pub text: String,
    pub target: String,
    pub start_col: usize,
    pub end_col: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyRowDto {
    pub index: isize,
    pub text: String,
    pub spans: Vec<PtySpanDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<PtyLinkDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyScreenSnapshotDto {
    pub session_id: String,
    pub project_id: String,
    pub title: String,
    pub cwd: String,
    pub cols: u16,
    pub rows: u16,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub uses_pty: bool,
    pub alt_screen: bool,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub cursor_visible: bool,
    pub cursor_shape: String,
    pub history_size: usize,
    pub history_rows: Vec<PtyRowDto>,
    pub screen_rows: Vec<PtyRowDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySearchHitDto {
    pub line: isize,
    pub start_col: usize,
    pub end_col: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtySearchResultDto {
    pub session_id: String,
    pub query: String,
    pub total: usize,
    pub hits: Vec<PtySearchHitDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PtyKeyModifiersDto {
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub meta: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

// ---------------------------------------------------------------------------
// ANSI color & screen snapshot encoding
// ---------------------------------------------------------------------------

fn encode_term_color(color: Color) -> Option<String> {
    match color.kind() {
        ColorKind::Default => None,
        ColorKind::Indexed => Some(format!("ansi-{}", color.index())),
        ColorKind::Rgb => {
            let v = color.rgb_value();
            let r = (v >> 16) & 0xff;
            let g = (v >> 8) & 0xff;
            let b = v & 0xff;
            Some(format!("rgb:{r},{g},{b}"))
        }
    }
}

fn cursor_shape_name(shape: CursorShape) -> &'static str {
    match shape {
        CursorShape::Block => "block",
        CursorShape::Underline => "underline",
        CursorShape::Bar => "bar",
    }
}

fn encode_line_dto(line: &Line, index: isize, columns: usize) -> PtyRowDto {
    let mut spans: Vec<PtySpanDto> = Vec::new();
    let mut plain = String::new();
    let max_col = line.cells.len().min(columns);

    // Trim trailing plain blanks to keep IPC payloads compact
    let mut effective_len = max_col;
    while effective_len > 0 && line.cells[effective_len - 1].is_plain_blank() {
        effective_len -= 1;
    }

    for col in 0..effective_len {
        let cell = line.cells[col];
        if cell.is_wide_tail() {
            continue;
        }
        let ch_text = line.cell_text(col);
        if ch_text.is_empty() {
            continue;
        }
        plain.push_str(&ch_text);

        let fg = encode_term_color(cell.fg);
        let bg = encode_term_color(cell.bg);
        let bold = (cell.attrs & attr::BOLD) != 0;
        let dim = (cell.attrs & attr::DIM) != 0;
        let italic = (cell.attrs & attr::ITALIC) != 0;
        let underline = (cell.attrs & (attr::UNDERLINE | attr::DOUBLE_UNDERLINE)) != 0;
        let inverse = (cell.attrs & attr::INVERSE) != 0;
        let strike = (cell.attrs & attr::STRIKETHROUGH) != 0;

        let can_merge = spans.last().is_some_and(|prev| {
            prev.fg == fg
                && prev.bg == bg
                && prev.bold == bold
                && prev.dim == dim
                && prev.italic == italic
                && prev.underline == underline
                && prev.inverse == inverse
                && prev.strike == strike
        });

        if can_merge && let Some(last) = spans.last_mut() {
            last.text.push_str(&ch_text);
        } else {
            spans.push(PtySpanDto {
                text: ch_text,
                fg,
                bg,
                bold,
                dim,
                italic,
                underline,
                inverse,
                strike,
            });
        }
    }

    let links: Vec<PtyLinkDto> =
        if plain.contains("://") || plain.contains('/') || plain.contains(':') {
            find_links(&plain)
                .into_iter()
                .take(8)
                .map(|lnk| {
                    let end_byte = lnk.start.saturating_add(lnk.length).min(plain.len());
                    let start_col = plain[..lnk.start.min(plain.len())].chars().count();
                    let end_col = plain[..end_byte].chars().count();
                    let raw_text = plain
                        .get(lnk.start..end_byte)
                        .unwrap_or(&lnk.target)
                        .to_owned();
                    PtyLinkDto {
                        kind: match lnk.kind {
                            LinkKind::Url => "url".to_owned(),
                            LinkKind::Path => "file".to_owned(),
                        },
                        text: raw_text,
                        target: lnk.target,
                        start_col,
                        end_col,
                        line: (lnk.line > 0).then_some(lnk.line),
                        column: (lnk.column > 0).then_some(lnk.column),
                    }
                })
                .collect()
        } else {
            Vec::new()
        };

    PtyRowDto {
        index,
        text: plain,
        spans,
        links,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn snapshot_screen(
    session_id: &str,
    project_id: &str,
    fallback_title: &str,
    fallback_cwd: &str,
    uses_pty: bool,
    running: bool,
    exit_code: Option<i32>,
    term: &Terminal,
) -> PtyScreenSnapshotDto {
    let screen: &Screen = term.screen();
    let cols = screen.columns() as u16;
    let rows = screen.rows() as u16;
    let history_size = screen.history_size();

    let history_take = history_size.min(MAX_SNAPSHOT_HISTORY_LINES);
    let mut history_rows = Vec::with_capacity(history_take);
    let hist_start = history_size.saturating_sub(history_take);
    for h_idx in hist_start..history_size {
        let neg_index = -(history_size as isize) + (h_idx as isize);
        let line = screen.history_line(h_idx);
        history_rows.push(encode_line_dto(line, neg_index, screen.columns()));
    }

    let mut screen_rows = Vec::with_capacity(screen.rows());
    for r in 0..screen.rows() {
        screen_rows.push(encode_line_dto(
            screen.line(r),
            r as isize,
            screen.columns(),
        ));
    }

    let title = if term.title().is_empty() {
        fallback_title.to_owned()
    } else {
        term.title().to_owned()
    };
    let cwd = if term.working_directory().is_empty() {
        fallback_cwd.to_owned()
    } else {
        term.working_directory().to_owned()
    };

    PtyScreenSnapshotDto {
        session_id: session_id.to_owned(),
        project_id: project_id.to_owned(),
        title,
        cwd,
        cols,
        rows,
        running,
        exit_code,
        uses_pty,
        alt_screen: screen.alternate_screen(),
        cursor_row: screen.cursor_row(),
        cursor_col: screen.cursor_column(),
        cursor_visible: screen.cursor_visible(),
        cursor_shape: cursor_shape_name(screen.cursor_shape()).to_owned(),
        history_size,
        history_rows,
        screen_rows,
    }
}

/// Maps a DOM `KeyboardEvent.key` string into a `brulion_term::keys::key` code so xterm key
/// encoding (application cursor keys, Ctrl+C, Alt+key, Shift+Tab, arrows, function keys) matches
/// native terminal semantics.
pub fn dom_key_to_term_key(key_name: &str) -> i32 {
    match key_name {
        "Escape" => term_key::ESCAPE,
        "Tab" => term_key::TAB,
        "Backspace" => term_key::BACKSPACE,
        "Enter" => term_key::RETURN,
        "Insert" => term_key::INSERT,
        "Delete" => term_key::DELETE,
        "Home" => term_key::HOME,
        "End" => term_key::END,
        "ArrowLeft" => term_key::LEFT,
        "ArrowUp" => term_key::UP,
        "ArrowRight" => term_key::RIGHT,
        "ArrowDown" => term_key::DOWN,
        "PageUp" => term_key::PAGE_UP,
        "PageDown" => term_key::PAGE_DOWN,
        " " => term_key::SPACE,
        k if k.starts_with('F') && k.len() <= 3 => {
            if let Ok(n) = k[1..].parse::<i32>()
                && (1..=12).contains(&n)
            {
                return term_key::F1 + (n - 1);
            }
            0
        }
        k if k.len() == 1 => {
            let b = k.as_bytes()[0];
            if b.is_ascii_alphabetic() {
                i32::from(b.to_ascii_uppercase())
            } else {
                i32::from(b)
            }
        }
        _ => 0,
    }
}

pub fn modifiers_to_term_mask(mods: Option<&PtyKeyModifiersDto>) -> u32 {
    let Some(m) = mods else {
        return term_mod::NONE;
    };
    let mut mask = term_mod::NONE;
    if m.shift {
        mask |= term_mod::SHIFT;
    }
    if m.ctrl {
        mask |= term_mod::CONTROL;
    }
    if m.alt {
        mask |= term_mod::ALT;
    }
    if m.meta {
        mask |= term_mod::META;
    }
    mask
}

/// Returns `true` when `ctrl && alt && !meta` carries a single printable AltGr-produced character
/// (Polish diacritics `ąęćłńóśźż`, German/European symbols `€{}[]@\~|`, etc.) that must be sent
/// literally rather than mangled into raw Ctrl/Alt C0 control codes.
fn is_altgr_printable_char(ch: char) -> bool {
    if ch.is_control() {
        return false;
    }
    !ch.is_ascii()
        || matches!(
            ch,
            '@' | '{' | '}' | '[' | ']' | '\\' | '|' | '~' | '`' | '^' | '#' | '$' | '<' | '>'
        )
}

/// Translates terminal carriage returns (`\r`, emitted by `encode_key(Enter)` and `encode_paste`)
/// into platform line endings for piped sessions that have no kernel PTY line discipline (`ICRNL`).
fn normalize_pipe_input_newlines(bytes: Vec<u8>) -> Vec<u8> {
    if !bytes.contains(&b'\r') {
        return bytes;
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if bytes.get(i + 1) == Some(&b'\n') {
                i += 1;
            }
            #[cfg(windows)]
            out.extend_from_slice(b"\r\n");
            #[cfg(not(windows))]
            out.push(b'\n');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    out
}

/// Encodes a DOM keyboard event (`key_name`, optional `data`, `modifiers`) into terminal bytes,
/// preserving multi-byte UTF-8 characters (`chars().count() == 1`) and AltGr compositions.
pub fn encode_dom_key_input(
    kname: &str,
    data: Option<&str>,
    modifiers: Option<&PtyKeyModifiersDto>,
    modes: &InputModes,
) -> Vec<u8> {
    let text = data.unwrap_or(if kname.chars().count() == 1 {
        kname
    } else {
        ""
    });
    if let Some(m) = modifiers
        && m.ctrl
        && m.alt
        && !m.meta
        && text.chars().count() == 1
        && let Some(ch) = text.chars().next()
        && is_altgr_printable_char(ch)
    {
        return text.as_bytes().to_vec();
    }
    let code = dom_key_to_term_key(kname);
    let mask = modifiers_to_term_mask(modifiers);
    let encoded = encode_key(code, mask, text, modes);
    if encoded.is_empty() && !text.is_empty() {
        text.as_bytes().to_vec()
    } else {
        encoded
    }
}

// ---------------------------------------------------------------------------
// Session Runtime
// ---------------------------------------------------------------------------

/// The exit code a terminal reports for `status`: the process's own code, or on Unix `128 + sig`
/// for a signal death (as shells report it); `None` when there is neither, never an invented `0`.
fn exit_status_to_code(status: ExitStatus) -> Option<i32> {
    if let Some(code) = status.code() {
        return Some(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return Some(128 + sig);
        }
    }
    None
}

struct PtySessionHandle {
    session_id: String,
    project_id: String,
    title: String,
    cwd: String,
    shell: String,
    uses_pty: bool,
    running: Arc<AtomicBool>,
    /// True once the OS child has exited (or its wait status can no longer be retrieved).
    child_exited: AtomicBool,
    /// True once `terminate()` explicitly ended the session.
    terminated: AtomicBool,
    /// Number of active output reader threads (`stdout`, and `stderr` in pipe mode) that have not
    /// yet drained their pipe to EOF into `terminal`. `running` stays `true` until this reaches 0
    /// (unless `terminated` is set), preventing callers from observing `running == false` before
    /// trailing output bytes are visible.
    pending_readers: AtomicUsize,
    exit_code: Arc<Mutex<Option<i32>>>,
    terminal: Arc<Mutex<Terminal>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    /// The user's input (keys, pastes, command lines) on its way to `stdin`, in the order
    /// `send_input` was called; `None` once the session is terminated.
    input: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    child: Arc<Mutex<Option<Child>>>,
}

/// Writes `bytes` to the session's stdin, all of them under one lock (nothing else is written in
/// between).
fn write_stdin(stdin: &Mutex<Option<ChildStdin>>, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(());
    }
    let mut guard = stdin.lock().unwrap_or_else(|e| e.into_inner());
    let Some(stdin) = guard.as_mut() else {
        return Err("Terminal session stdin is closed".to_owned());
    };
    stdin
        .write_all(bytes)
        .and_then(|_| stdin.flush())
        .map_err(|e| format!("Failed writing to terminal session: {e}"))
}

/// The session's input writer: one thread that writes what it is given in the order it was given.
/// `code_pty_input` only queues (so a shell that reads nothing never blocks the window's thread,
/// where that command runs), and the writes cannot overtake one another. It ends when the sender is
/// dropped (the session terminated) or a write fails (the shell is gone).
fn spawn_input_writer(stdin: Arc<Mutex<Option<ChildStdin>>>) -> mpsc::Sender<Vec<u8>> {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        for bytes in rx {
            if write_stdin(&stdin, &bytes).is_err() {
                break;
            }
        }
    });
    tx
}

impl PtySessionHandle {
    /// Transitions `running` to `false` once the session is either explicitly terminated or both
    /// the OS child has exited and every output reader thread has drained its pipe to EOF.
    ///
    /// Both `child_exited` and `pending_readers` use `Ordering::SeqCst` so whichever side finishes
    /// second is guaranteed to observe the other's update and clear `running`.
    fn sync_running(&self) {
        if self.terminated.load(Ordering::SeqCst)
            || (self.child_exited.load(Ordering::SeqCst)
                && self.pending_readers.load(Ordering::SeqCst) == 0)
        {
            self.running.store(false, Ordering::SeqCst);
        }
    }

    /// Marks one output reader thread (`stdout` or `stderr`) as drained to EOF and updates
    /// `running` if the child has already exited.
    fn finish_reader(&self) {
        let prev = self
            .pending_readers
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_sub(1))
            })
            .unwrap_or(0);
        debug_assert!(
            prev > 0,
            "finish_reader called more times than active output readers"
        );
        if prev <= 1 {
            self.sync_running();
        }
    }

    /// Records that the child ended with `status` (the first record wins).
    fn record_exit(&self, status: ExitStatus) {
        let mut ec = self.exit_code.lock().unwrap_or_else(|e| e.into_inner());
        if ec.is_none() {
            *ec = exit_status_to_code(status);
        }
        drop(ec);
        self.child_exited.store(true, Ordering::SeqCst);
        self.sync_running();
    }

    /// Reaps the child if it has exited, without blocking. Returns `true` once there is no child
    /// left to wait for (reaped now or before, or taken by `terminate`).
    fn poll_exit(&self) -> bool {
        let mut guard = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let Some(child) = guard.as_mut() else {
            return true;
        };
        match child.try_wait() {
            Ok(Some(status)) => {
                // Record exit_code and child_exited BEFORE releasing `self.child` so a concurrent
                // `poll_exit()` observing `None` (e.g. the stdout reader thread right before
                // dropping `flush_tx`) is guaranteed to see the recorded exit status. Lock order
                // is strictly `self.child` -> `self.exit_code`.
                *guard = None;
                self.record_exit(status);
                true
            }
            Ok(None) => false,
            Err(_) => {
                // The status can no longer be had (nothing to report); stop waiting for it.
                *guard = None;
                self.child_exited.store(true, Ordering::SeqCst);
                self.sync_running();
                true
            }
        }
    }

    fn info(&self) -> PtySessionInfoDto {
        self.poll_exit();
        let running = self.running.load(Ordering::SeqCst);
        let term = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        let screen = term.screen();
        let title = if term.title().is_empty() {
            self.title.clone()
        } else {
            term.title().to_owned()
        };
        let cwd = if term.working_directory().is_empty() {
            self.cwd.clone()
        } else {
            term.working_directory().to_owned()
        };
        let exit_code = if running {
            None
        } else {
            *self.exit_code.lock().unwrap_or_else(|e| e.into_inner())
        };
        PtySessionInfoDto {
            session_id: self.session_id.clone(),
            project_id: self.project_id.clone(),
            title,
            cwd,
            shell: self.shell.clone(),
            cols: screen.columns() as u16,
            rows: screen.rows() as u16,
            running,
            exit_code,
            uses_pty: self.uses_pty,
            alt_screen: screen.alternate_screen(),
        }
    }

    fn snapshot(&self) -> PtyScreenSnapshotDto {
        self.poll_exit();
        let running = self.running.load(Ordering::SeqCst);
        let term = self.terminal.lock().unwrap_or_else(|e| e.into_inner());
        let exit = if running {
            None
        } else {
            *self.exit_code.lock().unwrap_or_else(|e| e.into_inner())
        };
        snapshot_screen(
            &self.session_id,
            &self.project_id,
            &self.title,
            &self.cwd,
            self.uses_pty,
            running,
            exit,
            &term,
        )
    }

    fn write_bytes(&self, bytes: &[u8]) -> Result<(), String> {
        write_stdin(&self.stdin, bytes)
    }

    /// Queues the user's input behind what was queued before it (see `spawn_input_writer`).
    fn queue_input(&self, bytes: Vec<u8>) -> Result<(), String> {
        if bytes.is_empty() {
            return Ok(());
        }
        let guard = self.input.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .and_then(|tx| tx.send(bytes).ok())
            .ok_or_else(|| "Terminal session stdin is closed".to_owned())
    }

    fn terminate(&self) {
        self.terminated.store(true, Ordering::SeqCst);
        self.running.store(false, Ordering::SeqCst);
        // The input writer ends with its sender (after the write it may be in).
        self.input.lock().unwrap_or_else(|e| e.into_inner()).take();
        // Drop stdin first so UNIX_PTY_BRIDGE_PY observes EOF and sends SIGHUP to the child
        // process group before we fall back to SIGKILL. (Not when the input writer is stuck in a
        // write the shell does not read: the kill below ends that write, and with it the lock.)
        match self.stdin.try_lock() {
            Ok(mut stdin_guard) => *stdin_guard = None,
            Err(TryLockError::Poisoned(poisoned)) => *poisoned.into_inner() = None,
            Err(TryLockError::WouldBlock) => {}
        }
        // Take the child handle out of the mutex BEFORE waiting/killing so we never hold
        // `self.child` across blocking waits or sleeps.
        let taken_child = self.child.lock().ok().and_then(|mut g| g.take());
        if let Some(mut child) = taken_child {
            let mut status = None;
            for _ in 0..15 {
                match child.try_wait() {
                    Ok(Some(s)) => {
                        status = Some(s);
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
            if status.is_none() {
                let _ = child.kill();
                status = child.wait().ok();
            }
            if let Some(status) = status {
                self.record_exit(status);
            }
        }
    }
}

pub struct PtyTerminalRuntime {
    next_id: AtomicU64,
    sessions: Arc<Mutex<HashMap<String, Arc<PtySessionHandle>>>>,
}

impl Default for PtyTerminalRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl PtyTerminalRuntime {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn default_shell() -> String {
        #[cfg(unix)]
        {
            std::env::var("SHELL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "/bin/sh".to_owned())
        }
        #[cfg(windows)]
        {
            std::env::var("COMSPEC")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "powershell.exe".to_owned())
        }
    }

    fn probe_python3() -> Option<&'static str> {
        #[cfg(unix)]
        {
            for candidate in ["python3", "/usr/bin/python3"] {
                if Command::new(candidate)
                    .arg("--version")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    return Some(candidate);
                }
            }
            None
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_session(
        &self,
        project_id: &str,
        cwd: &Path,
        shell_override: Option<&str>,
        initial_command: Option<&str>,
        cols: Option<u16>,
        rows: Option<u16>,
        title_override: Option<&str>,
        on_update: Option<Arc<dyn Fn(PtyScreenSnapshotDto) + Send + Sync>>,
    ) -> Result<PtySessionInfoDto, String> {
        self.spawn_session_inner(
            project_id,
            cwd,
            shell_override,
            initial_command,
            cols,
            rows,
            title_override,
            on_update,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_session_inner(
        &self,
        project_id: &str,
        cwd: &Path,
        shell_override: Option<&str>,
        initial_command: Option<&str>,
        cols: Option<u16>,
        rows: Option<u16>,
        title_override: Option<&str>,
        on_update: Option<Arc<dyn Fn(PtyScreenSnapshotDto) + Send + Sync>>,
        allow_pty: bool,
    ) -> Result<PtySessionInfoDto, String> {
        let _ = allow_pty;
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if guard.len() >= MAX_CONCURRENT_SESSIONS {
                guard.retain(|_, h| h.running.load(Ordering::SeqCst));
            }
            if guard.len() >= MAX_CONCURRENT_SESSIONS {
                return Err(format!(
                    "Maximum number of concurrent terminal sessions ({MAX_CONCURRENT_SESSIONS}) reached"
                ));
            }
        }

        let cols = cols
            .unwrap_or(DEFAULT_PTY_COLS)
            .clamp(MIN_PTY_COLS, MAX_PTY_COLS);
        let rows = rows
            .unwrap_or(DEFAULT_PTY_ROWS)
            .clamp(MIN_PTY_ROWS, MAX_PTY_ROWS);

        let shell = shell_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(Self::default_shell);

        let cmd_str = initial_command.map(str::trim).unwrap_or("");
        let kind = shell_kind(&shell);
        let launch = shell_launch(kind, cmd_str);

        let filtered_env: Vec<(String, String)> = std::env::vars()
            .filter(|(k, v)| !is_appimage_variable(&format!("{k}={v}")))
            .collect();

        let cwd = strip_windows_verbatim_prefix(cwd.to_path_buf());
        let (mut child, uses_pty) = {
            #[cfg(unix)]
            if allow_pty && let Some(py) = Self::probe_python3() {
                let mut cmd = Command::new(py);
                cmd.arg("-u")
                    .arg("-c")
                    .arg(UNIX_PTY_BRIDGE_PY)
                    .arg(rows.to_string())
                    .arg(cols.to_string())
                    .arg(&shell);
                for arg in &launch.arguments {
                    cmd.arg(arg);
                }
                cmd.current_dir(&cwd)
                    .env_clear()
                    .envs(filtered_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                    .env("TERM", "xterm-256color")
                    .env("COLORTERM", "truecolor")
                    .env("CLICOLOR", "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                match cmd.spawn() {
                    Ok(c) => (c, true),
                    Err(_) => {
                        let c = Self::spawn_pipe_fallback(
                            &shell,
                            &launch.arguments,
                            &launch.native_arguments,
                            &cwd,
                            &filtered_env,
                        )?;
                        (c, false)
                    }
                }
            } else {
                let c = Self::spawn_pipe_fallback(
                    &shell,
                    &launch.arguments,
                    &launch.native_arguments,
                    &cwd,
                    &filtered_env,
                )?;
                (c, false)
            }
            #[cfg(not(unix))]
            {
                let c = Self::spawn_pipe_fallback(
                    &shell,
                    &launch.arguments,
                    &launch.native_arguments,
                    &cwd,
                    &filtered_env,
                )?;
                (c, false)
            }
        };

        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let seq = self.next_id.fetch_add(1, Ordering::SeqCst);
        let session_id = format!("pty-{seq}");
        let fallback_title = title_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if !cmd_str.is_empty() {
                    cmd_str.chars().take(32).collect()
                } else {
                    shell
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or("shell")
                        .to_owned()
                }
            });
        let cwd_str = normalize_root_str(&cwd.to_string_lossy());

        let mut term = Terminal::new(i32::from(cols), i32::from(rows), PTY_SCROLLBACK_LIMIT);
        if !uses_pty {
            term.screen_mut().set_new_line_mode(true);
        }

        let stdin = Arc::new(Mutex::new(stdin));
        let input = spawn_input_writer(Arc::clone(&stdin));
        let pending_readers = usize::from(stdout.is_some()) + usize::from(stderr.is_some());
        let handle = Arc::new(PtySessionHandle {
            session_id: session_id.clone(),
            project_id: project_id.to_owned(),
            title: fallback_title,
            cwd: cwd_str,
            shell,
            uses_pty,
            running: Arc::new(AtomicBool::new(true)),
            child_exited: AtomicBool::new(false),
            terminated: AtomicBool::new(false),
            pending_readers: AtomicUsize::new(pending_readers),
            exit_code: Arc::new(Mutex::new(None)),
            terminal: Arc::new(Mutex::new(term)),
            stdin,
            input: Mutex::new(Some(input)),
            child: Arc::new(Mutex::new(Some(child))),
        });

        let info = handle.info();
        {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(session_id.clone(), Arc::clone(&handle));
        }

        // Share one coalescing flush sender across stdout and stderr so the final snapshot fires
        // only after BOTH pipes have drained to EOF AND the child has been reaped.
        let shared_flush_tx = (pending_readers > 0)
            .then_some(on_update)
            .flatten()
            .map(|emit| {
                let (tx, rx) = mpsc::sync_channel::<()>(1);
                let h_flush = Arc::clone(&handle);
                thread::spawn(move || {
                    const COALESCE_WINDOW: Duration = Duration::from_millis(24);
                    let mut last_emit = Instant::now() - COALESCE_WINDOW;
                    let mut dirty = false;
                    loop {
                        if !dirty {
                            match rx.recv() {
                                Ok(()) => {
                                    if last_emit.elapsed() >= COALESCE_WINDOW {
                                        emit(h_flush.snapshot());
                                        last_emit = Instant::now();
                                    } else {
                                        dirty = true;
                                    }
                                }
                                Err(_) => break,
                            }
                        } else {
                            let wait = COALESCE_WINDOW.saturating_sub(last_emit.elapsed());
                            match rx.recv_timeout(wait) {
                                Ok(()) => {
                                    if last_emit.elapsed() >= COALESCE_WINDOW {
                                        emit(h_flush.snapshot());
                                        last_emit = Instant::now();
                                        dirty = false;
                                    }
                                }
                                Err(mpsc::RecvTimeoutError::Timeout) => {
                                    emit(h_flush.snapshot());
                                    last_emit = Instant::now();
                                    dirty = false;
                                }
                                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                            }
                        }
                    }
                    // Always emit a final snapshot when all readers and child exit finish so exit
                    // state and trailing stdout/stderr bytes are never stranded.
                    emit(h_flush.snapshot());
                });
                tx
            });

        // Spawn reader threads for stdout and stderr (in PTY mode stderr is merged into PTY master)
        if let Some(mut out_stream) = stdout {
            let h = Arc::clone(&handle);
            let flush_tx = shared_flush_tx.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = out_stream.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let reply_bytes: Vec<Vec<u8>> = {
                        let mut term = h.terminal.lock().unwrap_or_else(|e| e.into_inner());
                        term.feed(&buf[..n]);
                        term.take_events()
                            .into_iter()
                            .filter_map(|ev| match ev {
                                TermEvent::Reply(r) => Some(r),
                                _ => None,
                            })
                            .collect()
                    };
                    for reply in reply_bytes {
                        let _ = h.write_bytes(&reply);
                    }
                    if let Some(ref tx) = flush_tx {
                        let _ = tx.try_send(());
                    }
                }
                h.finish_reader();
                // stdout's EOF is not the child's exit (it may have closed stdout and go on):
                // reap it without holding `h.child` across a sleep (so `terminate()` can always
                // take it at once), quickly at first, then less often, until it really exits or
                // `terminate()` takes it. Until then it stays running with no exit code.
                let mut delay = Duration::from_millis(10);
                while !h.poll_exit() {
                    thread::sleep(delay);
                    delay = (delay * 2).min(Duration::from_millis(100));
                }
                drop(flush_tx);
            });
        }

        if let Some(mut err_stream) = stderr {
            let h = Arc::clone(&handle);
            let flush_tx = shared_flush_tx.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = err_stream.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    {
                        let mut term = h.terminal.lock().unwrap_or_else(|e| e.into_inner());
                        term.feed(&buf[..n]);
                    }
                    if let Some(ref tx) = flush_tx {
                        let _ = tx.try_send(());
                    }
                }
                h.finish_reader();
                drop(flush_tx);
            });
        }

        drop(shared_flush_tx);
        Ok(info)
    }

    fn spawn_pipe_fallback(
        shell: &str,
        args: &[String],
        native_arguments: &str,
        cwd: &Path,
        filtered_env: &[(String, String)],
    ) -> Result<Child, String> {
        let mut cmd = Command::new(shell);
        // Strip interactive `-i`/`-l` flags for pipe fallback where no TTY is attached
        for arg in args {
            if arg != "-i" && arg != "-l" {
                cmd.arg(arg);
            }
        }
        #[cfg(windows)]
        if !native_arguments.is_empty() {
            use std::os::windows::process::CommandExt;
            cmd.raw_arg(native_arguments);
        }
        #[cfg(not(windows))]
        let _ = native_arguments;
        cmd.current_dir(cwd)
            .env_clear()
            .envs(filtered_env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .env("TERM", "xterm-256color")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed spawning shell '{shell}': {e}"))
    }

    pub fn send_input(
        &self,
        session_id: &str,
        data: Option<&str>,
        key_name: Option<&str>,
        modifiers: Option<&PtyKeyModifiersDto>,
        is_paste: bool,
    ) -> Result<(), String> {
        let handle = self.get_session(session_id)?;
        let bytes = if let Some(kname) = key_name.filter(|s| !s.is_empty()) {
            let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
            let modes = *term.modes();
            encode_dom_key_input(kname, data, modifiers, &modes)
        } else if let Some(raw) = data {
            if is_paste {
                let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
                encode_paste(raw, term.modes().bracketed_paste)
            } else {
                raw.as_bytes().to_vec()
            }
        } else {
            Vec::new()
        };

        let bytes = if handle.uses_pty {
            bytes
        } else {
            normalize_pipe_input_newlines(bytes)
        };

        handle.queue_input(bytes)
    }

    pub fn resize_session(
        &self,
        session_id: &str,
        cols: u16,
        rows: u16,
    ) -> Result<PtyScreenSnapshotDto, String> {
        let handle = self.get_session(session_id)?;
        let cols = cols.clamp(MIN_PTY_COLS, MAX_PTY_COLS);
        let rows = rows.clamp(MIN_PTY_ROWS, MAX_PTY_ROWS);
        {
            let mut term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
            term.resize(i32::from(cols), i32::from(rows));
        }
        if handle.uses_pty && handle.running.load(Ordering::SeqCst) {
            let control = format!("{RESIZE_SENTINEL_PREFIX}{rows};{cols}{RESIZE_SENTINEL_SUFFIX}");
            let _ = handle.write_bytes(control.as_bytes());
        }
        Ok(handle.snapshot())
    }

    pub fn snapshot(&self, session_id: &str) -> Result<PtyScreenSnapshotDto, String> {
        let handle = self.get_session(session_id)?;
        Ok(handle.snapshot())
    }

    pub fn search(
        &self,
        session_id: &str,
        query: &str,
        case_sensitive: bool,
    ) -> Result<PtySearchResultDto, String> {
        let handle = self.get_session(session_id)?;
        let term = handle.terminal.lock().unwrap_or_else(|e| e.into_inner());
        let screen = term.screen();
        let ranges = find_text(screen, query, case_sensitive, 200);
        let hits: Vec<PtySearchHitDto> = ranges
            .into_iter()
            .map(|r| {
                let snippet = screen.line_text(r.start.line);
                PtySearchHitDto {
                    line: r.start.line,
                    start_col: r.start.column,
                    end_col: r.end.column,
                    snippet,
                }
            })
            .collect();
        Ok(PtySearchResultDto {
            session_id: session_id.to_owned(),
            query: query.to_owned(),
            total: hits.len(),
            hits,
        })
    }

    pub fn close_session(&self, session_id: &str) -> bool {
        let removed = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove(session_id)
        };
        if let Some(handle) = removed {
            handle.terminate();
            true
        } else {
            false
        }
    }

    pub fn list_sessions(&self, project_id: Option<&str>) -> Vec<PtySessionInfoDto> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let mut items: Vec<PtySessionInfoDto> = guard
            .values()
            .filter(|s| project_id.is_none_or(|pid| s.project_id == pid))
            .map(|s| s.info())
            .collect();
        items.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        items
    }

    fn get_session(&self, session_id: &str) -> Result<Arc<PtySessionHandle>, String> {
        let guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(session_id)
            .cloned()
            .ok_or_else(|| format!("ENOENT: terminal session not found: {session_id}"))
    }
}

impl Drop for PtyTerminalRuntime {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.sessions.lock() {
            for (_, handle) in guard.drain() {
                handle.terminate();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tauri IPC Commands (7 commands)
// ---------------------------------------------------------------------------

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn code_pty_spawn<R: Runtime>(
    app: AppHandle<R>,
    project_id: String,
    shell: Option<String>,
    command: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
    title: Option<String>,
) -> Result<PtySessionInfoDto, String> {
    let code_state = app.state::<CodeModeRuntime>().state_arc();
    let root = {
        let guard = code_state.lock().unwrap_or_else(|e| e.into_inner());
        guard.resolve_project_root(&project_id)?
    };
    let app_clone = app.clone();
    let emitter: Arc<dyn Fn(PtyScreenSnapshotDto) + Send + Sync> = Arc::new(move |snap| {
        let _ = app_clone.emit(EVENT_TERMINAL_OUTPUT, snap);
    });
    let runtime = app.state::<PtyTerminalRuntime>();
    runtime.spawn_session(
        &project_id,
        &root,
        shell.as_deref(),
        command.as_deref(),
        cols,
        rows,
        title.as_deref(),
        Some(emitter),
    )
}

/// Not `async`: Tauri runs a synchronous command on the window's thread, one at a time in the order
/// the calls arrive, where `async` ones raced on the runtime's threads and a burst of keys reached
/// the shell out of order ("git status" as "igt status"). It only queues the bytes for the
/// session's input writer, so it never waits for the shell.
#[tauri::command]
pub fn code_pty_input<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    data: Option<String>,
    key_name: Option<String>,
    modifiers: Option<PtyKeyModifiersDto>,
    is_paste: Option<bool>,
) -> Result<CodeOkDto, String> {
    let runtime = app.state::<PtyTerminalRuntime>();
    runtime.send_input(
        &session_id,
        data.as_deref(),
        key_name.as_deref(),
        modifiers.as_ref(),
        is_paste.unwrap_or(false),
    )?;
    Ok(CodeOkDto { ok: true })
}

#[tauri::command]
pub async fn code_pty_resize<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> Result<PtyScreenSnapshotDto, String> {
    let runtime = app.state::<PtyTerminalRuntime>();
    runtime.resize_session(&session_id, cols, rows)
}

#[tauri::command]
pub async fn code_pty_snapshot<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<PtyScreenSnapshotDto, String> {
    let runtime = app.state::<PtyTerminalRuntime>();
    runtime.snapshot(&session_id)
}

#[tauri::command]
pub async fn code_pty_search<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
    query: String,
    case_sensitive: Option<bool>,
) -> Result<PtySearchResultDto, String> {
    let runtime = app.state::<PtyTerminalRuntime>();
    runtime.search(&session_id, &query, case_sensitive.unwrap_or(false))
}

#[tauri::command]
pub async fn code_pty_close<R: Runtime>(
    app: AppHandle<R>,
    session_id: String,
) -> Result<CodeOkDto, String> {
    let runtime = app.state::<PtyTerminalRuntime>();
    Ok(CodeOkDto {
        ok: runtime.close_session(&session_id),
    })
}

#[tauri::command]
pub async fn code_pty_list<R: Runtime>(
    app: AppHandle<R>,
    project_id: Option<String>,
) -> Result<Vec<PtySessionInfoDto>, String> {
    let runtime = app.state::<PtyTerminalRuntime>();
    Ok(runtime.list_sessions(project_id.as_deref()))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pty_session_spawns_runs_command_searches_and_closes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = rt
            .spawn_session(
                "proj-test",
                dir.path(),
                None,
                Some("printf '\\033[32mBRULION_PTY_HELLO\\033[0m\\n'"),
                Some(80),
                Some(24),
                Some("Test PTY"),
                None,
            )
            .expect("spawn pty session");
        assert_eq!(info.project_id, "proj-test");
        assert_eq!(info.cols, 80);

        // Wait briefly for command output
        let mut found_text = false;
        for _ in 0..40 {
            let snap = rt.snapshot(&info.session_id).expect("snapshot");
            if snap
                .screen_rows
                .iter()
                .chain(snap.history_rows.iter())
                .any(|r| r.text.contains("BRULION_PTY_HELLO"))
            {
                found_text = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(
            found_text,
            "expected PTY output to contain BRULION_PTY_HELLO"
        );

        let search = rt
            .search(&info.session_id, "BRULION_PTY", false)
            .expect("search");
        assert!(search.total >= 1);

        let resized = rt
            .resize_session(&info.session_id, 120, 32)
            .expect("resize");
        assert_eq!(resized.cols, 120);
        assert_eq!(resized.rows, 32);

        assert!(rt.close_session(&info.session_id));
        assert!(rt.list_sessions(Some("proj-test")).is_empty());
    }

    #[test]
    fn dom_key_mapping_encodes_ctrl_c_and_arrows() {
        let term = Terminal::new(80, 24, 100);
        let ctrl = PtyKeyModifiersDto {
            shift: false,
            ctrl: true,
            alt: false,
            meta: false,
        };
        let bytes = encode_key(
            dom_key_to_term_key("c"),
            modifiers_to_term_mask(Some(&ctrl)),
            "c",
            term.modes(),
        );
        assert_eq!(bytes, vec![0x03]);

        let up = encode_key(
            dom_key_to_term_key("ArrowUp"),
            modifiers_to_term_mask(None),
            "",
            term.modes(),
        );
        assert_eq!(up, b"\x1b[A");
    }

    #[test]
    fn pty_trailing_edge_flush_emits_prompt_within_rate_limit_window() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let emitted: Arc<Mutex<Vec<PtyScreenSnapshotDto>>> = Arc::new(Mutex::new(Vec::new()));
        let emitted_cb = Arc::clone(&emitted);
        let cb: Arc<dyn Fn(PtyScreenSnapshotDto) + Send + Sync> = Arc::new(move |snap| {
            emitted_cb
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(snap);
        });

        // Print first burst, wait 5ms (inside 24ms rate-limit window), print second burst, then
        // stay alive for 400ms so the test verifies the trailing-edge flush fires while running.
        let info = rt
            .spawn_session(
                "proj-flush",
                dir.path(),
                Some("/bin/sh"),
                Some(
                    "printf 'FIRST_CHUNK\\n'; sleep 0.005; printf 'TRAILING_PROMPT_OK'; sleep 0.4",
                ),
                Some(80),
                Some(24),
                Some("Flush Test"),
                Some(cb),
            )
            .expect("spawn pty session");

        let mut saw_trailing_while_running = false;
        for _ in 0..30 {
            let guard = emitted.lock().unwrap_or_else(|e| e.into_inner());
            if guard.iter().any(|snap| {
                snap.running
                    && snap
                        .screen_rows
                        .iter()
                        .chain(snap.history_rows.iter())
                        .any(|r| r.text.contains("TRAILING_PROMPT_OK"))
            }) {
                saw_trailing_while_running = true;
                break;
            }
            drop(guard);
            thread::sleep(Duration::from_millis(15));
        }
        assert!(
            saw_trailing_while_running,
            "expected trailing-edge flush to emit TRAILING_PROMPT_OK while session is still running"
        );
        assert!(rt.close_session(&info.session_id));
    }

    #[cfg(unix)]
    #[test]
    fn unix_pty_bridge_sets_controlling_terminal() {
        if PtyTerminalRuntime::probe_python3().is_none() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = rt
            .spawn_session(
                "proj-ctty",
                dir.path(),
                Some("/bin/sh"),
                Some("if (exec </dev/tty) 2>/dev/null; then echo CTTY_ATTACHED_OK; else echo NO_CTTY; fi"),
                Some(80),
                Some(24),
                Some("CTTY Test"),
                None,
            )
            .expect("spawn unix pty");
        assert!(info.uses_pty);

        let mut saw_ctty = false;
        for _ in 0..40 {
            let snap = rt.snapshot(&info.session_id).expect("snapshot");
            if snap
                .screen_rows
                .iter()
                .chain(snap.history_rows.iter())
                .any(|r| r.text.contains("CTTY_ATTACHED_OK"))
            {
                saw_ctty = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(
            saw_ctty,
            "expected spawned Unix PTY shell to have a real controlling terminal (/dev/tty)"
        );
        assert!(rt.close_session(&info.session_id));
    }

    #[test]
    fn utf8_and_altgr_polish_german_keys_are_preserved_without_mangling() {
        let term = Terminal::new(80, 24, 100);
        let modes = term.modes();

        // Plain multi-byte UTF-8 key (no `data` override) must not be dropped.
        for ch in ["ą", "ę", "ć", "ł", "ń", "ó", "ś", "ź", "ż", "€", "ß", "ü"] {
            let bytes = encode_dom_key_input(ch, None, None, modes);
            assert_eq!(
                bytes,
                ch.as_bytes(),
                "expected multi-byte key {ch:?} to pass through as UTF-8"
            );
        }

        // AltGr on Windows/Linux sets `ctrl: true, alt: true` alongside the composed char.
        let altgr = PtyKeyModifiersDto {
            shift: false,
            ctrl: true,
            alt: true,
            meta: false,
        };
        for ch in [
            "ą", "ę", "ć", "ł", "ń", "ó", "ś", "ź", "ż", "{", "}", "[", "]", "@", "€", "~", "\\",
            "|",
        ] {
            let bytes = encode_dom_key_input(ch, None, Some(&altgr), modes);
            assert_eq!(
                bytes,
                ch.as_bytes(),
                "AltGr character {ch:?} must not be mangled into Ctrl control codes"
            );
        }

        // Plain Ctrl+C still produces ETX (0x03).
        let ctrl = PtyKeyModifiersDto {
            shift: false,
            ctrl: true,
            alt: false,
            meta: false,
        };
        assert_eq!(
            encode_dom_key_input("c", None, Some(&ctrl), modes),
            vec![0x03]
        );
    }

    #[test]
    fn exited_pty_sessions_are_pruned_before_hitting_session_cap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let cwd = dir.path().to_path_buf();

        // Spawn more than MAX_CONCURRENT_SESSIONS short-lived sessions without closing them.
        for i in 0..(MAX_CONCURRENT_SESSIONS + 3) {
            let info = rt
                .spawn_session(
                    "proj-prune",
                    &cwd,
                    Some("/bin/sh"),
                    Some("true"),
                    Some(80),
                    Some(24),
                    Some(&format!("short-{i}")),
                    None,
                )
                .unwrap_or_else(|e| panic!("spawn #{i} failed: {e}"));
            // Wait for it to exit so it becomes eligible for pruning.
            for _ in 0..60 {
                if !rt.snapshot(&info.session_id).is_ok_and(|s| s.running) {
                    break;
                }
                thread::sleep(Duration::from_millis(15));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn terminate_does_not_stall_when_child_closes_stdout_early() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        // Close stdout and stderr immediately, signal readiness via sentinel file, then stay alive.
        let info = rt
            .spawn_session(
                "proj-stall",
                dir.path(),
                Some("/bin/sh"),
                Some("exec 1>&- 2>&-; printf ok > closed.txt; sleep 5"),
                Some(80),
                Some(24),
                Some("Stall Test"),
                None,
            )
            .expect("spawn session");
        assert_eq!(wait_for_file(&dir.path().join("closed.txt"), "ok"), "ok");
        let started = Instant::now();
        assert!(rt.close_session(&info.session_id));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "terminate stalled for {:?}",
            started.elapsed()
        );
    }

    /// Polls `file` until it holds `want` (or a few seconds pass); returns what it holds.
    fn wait_for_file(file: &std::path::Path, want: &str) -> String {
        let mut got = String::new();
        for _ in 0..200 {
            got = std::fs::read_to_string(file).unwrap_or_default();
            if got == want {
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        got
    }

    #[cfg(unix)]
    #[test]
    fn keys_sent_one_at_a_time_reach_the_shell_in_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = rt
            .spawn_session(
                "proj-order",
                dir.path(),
                Some("/bin/sh"),
                Some("IFS= read -r line; printf '%s' \"$line\" > typed.txt; sleep 2"),
                Some(80),
                Some(24),
                Some("Order Test"),
                None,
            )
            .expect("spawn session");
        let text = "git status -- Zażółć gęślą jaźń, 0-9!";
        for ch in text.chars() {
            rt.send_input(&info.session_id, Some(&ch.to_string()), None, None, false)
                .expect("send key");
        }
        rt.send_input(&info.session_id, None, Some("Enter"), None, false)
            .expect("send Enter");
        let got = wait_for_file(&dir.path().join("typed.txt"), text);
        assert_eq!(got, text);
        assert!(rt.close_session(&info.session_id));
    }

    #[cfg(unix)]
    #[test]
    fn input_never_waits_for_a_shell_that_reads_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = rt
            .spawn_session(
                "proj-full",
                dir.path(),
                Some("/bin/sh"),
                // (Raw mode: the terminal keeps all input for a reader instead of dropping a
                // line's excess, so its buffer fills, then the bridge's, then the pipe's.)
                Some("stty raw -echo 2>/dev/null; sleep 4"),
                Some(80),
                Some(24),
                Some("Full Pipe Test"),
                None,
            )
            .expect("spawn session");
        // Far more than a pipe and a terminal's input buffer hold: written directly, this blocked
        // the caller (the window's thread, for `code_pty_input`) until the shell went away.
        let paste = "ą".repeat(512 * 1024);
        let started = Instant::now();
        rt.send_input(&info.session_id, Some(&paste), None, None, true)
            .expect("queue paste");
        rt.send_input(&info.session_id, Some("x"), None, None, false)
            .expect("queue key");
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "send_input waited {:?} for the shell",
            started.elapsed()
        );
        // Closing does not wait for the writer stuck behind the shell either.
        let closing = Instant::now();
        assert!(rt.close_session(&info.session_id));
        assert!(
            closing.elapsed() < Duration::from_secs(2),
            "close waited {:?}",
            closing.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn pipe_fallback_delivers_enter_and_paste_newlines_with_polish_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = rt
            .spawn_session_inner(
                "proj-pipe-enter",
                dir.path(),
                Some("/bin/sh"),
                Some(
                    "IFS= read -r l1; IFS= read -r l2; IFS= read -r l3; printf '%s|%s|%s' \"$l1\" \"$l2\" \"$l3\" > piped.txt; sleep 2",
                ),
                Some(80),
                Some(24),
                Some("Pipe Fallback Test"),
                None,
                false,
            )
            .expect("spawn pipe session");
        assert!(!info.uses_pty, "test must exercise pipe-fallback mode");

        let line1 = "git status -- Zażółć gęślą jaźń, 0-9!";
        for ch in line1.chars() {
            rt.send_input(&info.session_id, Some(&ch.to_string()), None, None, false)
                .expect("send key");
        }
        rt.send_input(&info.session_id, None, Some("Enter"), None, false)
            .expect("send Enter");
        // Multi-line paste goes through brulion-term::encode_paste (which converts LF/CRLF to CR).
        rt.send_input(
            &info.session_id,
            Some("Pierwsza łąka\r\nDruga żółć\n"),
            None,
            None,
            true,
        )
        .expect("send multi-line paste");

        let want = format!("{line1}|Pierwsza łąka|Druga żółć");
        let got = wait_for_file(&dir.path().join("piped.txt"), &want);
        assert_eq!(got, want);
        assert!(rt.close_session(&info.session_id));
    }

    /// The session's info as `code_pty_list` reports it (polls the child's exit).
    fn session_info(rt: &PtyTerminalRuntime, id: &str) -> PtySessionInfoDto {
        rt.get_session(id).expect("session").info()
    }

    /// Polls the session's info until it reports `running == false` (or `limit` passes).
    fn wait_until_exited(rt: &PtyTerminalRuntime, id: &str, limit: Duration) -> PtySessionInfoDto {
        let started = Instant::now();
        loop {
            let info = session_info(rt, id);
            if !info.running || started.elapsed() >= limit {
                return info;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn spawn_command(
        rt: &PtyTerminalRuntime,
        dir: &std::path::Path,
        command: &str,
        allow_pty: bool,
    ) -> PtySessionInfoDto {
        rt.spawn_session_inner(
            "proj-exit",
            dir,
            Some("/bin/sh"),
            Some(command),
            Some(80),
            Some(24),
            Some("Exit Status Test"),
            None,
            allow_pty,
        )
        .expect("spawn session")
    }

    #[cfg(unix)]
    #[test]
    fn exit_status_to_code_maps_codes_and_signals_never_inventing_zero() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::ExitStatus;
        // wait(2) status words: exit code in bits 8..15, signal number in bits 0..6.
        assert_eq!(exit_status_to_code(ExitStatus::from_raw(0)), Some(0));
        assert_eq!(exit_status_to_code(ExitStatus::from_raw(7 << 8)), Some(7));
        assert_eq!(
            exit_status_to_code(ExitStatus::from_raw(255 << 8)),
            Some(255)
        );
        assert_eq!(exit_status_to_code(ExitStatus::from_raw(9)), Some(137));
        assert_eq!(exit_status_to_code(ExitStatus::from_raw(15)), Some(143));
        assert_eq!(exit_status_to_code(ExitStatus::from_raw(2)), Some(130));
        // Stopped (not exited, not killed): no code at all, never `0`.
        assert_eq!(exit_status_to_code(ExitStatus::from_raw(0x137f)), None);
    }

    #[cfg(unix)]
    #[test]
    fn pty_bridge_reports_signal_death_as_128_plus_signal() {
        if PtyTerminalRuntime::probe_python3().is_none() {
            return;
        }
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        for (command, want) in [("kill -9 $$", 137), ("kill -TERM $$", 143)] {
            let info = spawn_command(&rt, dir.path(), command, true);
            assert!(info.uses_pty, "test must exercise the PTY bridge");
            let done = wait_until_exited(&rt, &info.session_id, Duration::from_secs(10));
            assert!(!done.running, "`{command}` still running");
            assert_eq!(done.exit_code, Some(want), "`{command}`");
            assert!(rt.close_session(&info.session_id));
        }
    }

    #[cfg(unix)]
    #[test]
    fn pipe_fallback_reports_signal_death_as_128_plus_signal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = spawn_command(&rt, dir.path(), "kill -9 $$", false);
        assert!(!info.uses_pty, "test must exercise pipe-fallback mode");
        let done = wait_until_exited(&rt, &info.session_id, Duration::from_secs(10));
        assert!(!done.running);
        assert_eq!(done.exit_code, Some(137));
        assert!(rt.close_session(&info.session_id));
    }

    #[cfg(unix)]
    #[test]
    fn child_that_closes_stdout_early_stays_running_until_it_really_exits() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        // Close stdout and stderr, signal via file, then block on stdin until released so there
        // is no wall-clock race between child exit and liveness verification.
        let info = spawn_command(
            &rt,
            dir.path(),
            "exec >&- 2>&-; printf ready > ready.txt; IFS= read -r _; exit 42",
            false,
        );
        assert!(!info.uses_pty, "test must exercise pipe-fallback mode");
        assert_eq!(
            wait_for_file(&dir.path().join("ready.txt"), "ready"),
            "ready"
        );
        // Across multiple reader-thread poll_exit() backoff cycles after stdout EOF, the live
        // child must remain running with no invented exit code.
        for _ in 0..10 {
            let mid = session_info(&rt, &info.session_id);
            assert!(mid.running, "reported exited while the child still runs");
            assert_eq!(
                mid.exit_code, None,
                "invented an exit code for a live child"
            );
            thread::sleep(Duration::from_millis(25));
        }
        // Deterministically unblock the shell so it exits with status 42.
        rt.send_input(&info.session_id, None, Some("Enter"), None, false)
            .expect("release waiting shell");
        let done = wait_until_exited(&rt, &info.session_id, Duration::from_secs(10));
        assert!(!done.running, "never noticed the child exit");
        assert_eq!(done.exit_code, Some(42));
        let closing = Instant::now();
        assert!(rt.close_session(&info.session_id));
        assert!(closing.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn closing_a_live_session_with_closed_stdout_reaps_it_without_stalling() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let info = spawn_command(
            &rt,
            dir.path(),
            "exec >&- 2>&-; printf ready > ready.txt; exec sleep 30",
            false,
        );
        assert_eq!(
            wait_for_file(&dir.path().join("ready.txt"), "ready"),
            "ready"
        );
        let handle = rt.get_session(&info.session_id).expect("session");
        assert!(handle.info().running);
        let closing = Instant::now();
        assert!(rt.close_session(&info.session_id));
        assert!(closing.elapsed() < Duration::from_secs(2), "close stalled");
        assert!(!handle.info().running);
        assert!(
            handle
                .child
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none(),
            "child left unreaped"
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_zero_and_zero_exits_are_reported_with_polish_output_intact() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();
        let text = "Zażółć gęślą jaźń — ąćęłńóśźż";
        for allow_pty in [true, false] {
            let info = spawn_command(
                &rt,
                dir.path(),
                &format!("printf '%s\\n' '{text}'; exit 7"),
                allow_pty,
            );
            let done = wait_until_exited(&rt, &info.session_id, Duration::from_secs(10));
            assert!(!done.running);
            assert_eq!(done.exit_code, Some(7), "uses_pty={}", info.uses_pty);
            let snap = rt.snapshot(&info.session_id).expect("snapshot");
            assert!(
                snap.screen_rows
                    .iter()
                    .chain(snap.history_rows.iter())
                    .any(|r| r.text.contains(text)),
                "Polish output lost (uses_pty={})",
                info.uses_pty
            );
            assert!(rt.close_session(&info.session_id));

            let info = spawn_command(&rt, dir.path(), "exit 0", allow_pty);
            let done = wait_until_exited(&rt, &info.session_id, Duration::from_secs(10));
            assert!(!done.running);
            assert_eq!(done.exit_code, Some(0), "uses_pty={}", info.uses_pty);
            assert!(rt.close_session(&info.session_id));
        }
    }

    #[test]
    fn normalize_pipe_input_newlines_translates_cr_and_crlf_without_doubling() {
        #[cfg(windows)]
        let nl: &[u8] = b"\r\n";
        #[cfg(not(windows))]
        let nl: &[u8] = b"\n";

        assert_eq!(normalize_pipe_input_newlines(Vec::new()), Vec::<u8>::new());
        assert_eq!(
            normalize_pipe_input_newlines("zażółć".as_bytes().to_vec()),
            "zażółć".as_bytes()
        );
        assert_eq!(normalize_pipe_input_newlines(b"\r".to_vec()), nl);
        assert_eq!(normalize_pipe_input_newlines(b"\r\n".to_vec()), nl);
        assert_eq!(
            normalize_pipe_input_newlines(b"\x1b\r".to_vec()),
            [b"\x1b".as_slice(), nl].concat()
        );
        assert_eq!(
            normalize_pipe_input_newlines("ą\rć\r\nę\n".as_bytes().to_vec()),
            ["ą".as_bytes(), nl, "ć".as_bytes(), nl, "ę\n".as_bytes(),].concat()
        );
    }

    #[cfg(unix)]
    #[test]
    fn exit_is_not_reported_before_stdout_and_stderr_readers_drain() {
        let dir = tempfile::tempdir().expect("tempdir");
        let stdout_msg = "Zażółć gęślą jaźń — stdout";
        let stderr_msg = "Ćma źrebię łąka — stderr";

        let mut child = Command::new("/bin/sh")
            .args([
                "-c",
                &format!(
                    "printf '%s\\n' '{stdout_msg}'; printf '%s\\n' '{stderr_msg}' >&2; exit 7"
                ),
            ])
            .current_dir(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn shell");

        let stdin = Arc::new(Mutex::new(child.stdin.take()));
        let mut out_stream = child.stdout.take().expect("stdout pipe");
        let mut err_stream = child.stderr.take().expect("stderr pipe");

        let mut term = Terminal::new(80, 24, PTY_SCROLLBACK_LIMIT);
        term.screen_mut().set_new_line_mode(true);
        let handle = PtySessionHandle {
            session_id: "pty-drain-order".to_owned(),
            project_id: "proj-drain".to_owned(),
            title: "Drain Order".to_owned(),
            cwd: dir.path().to_string_lossy().to_string(),
            shell: "/bin/sh".to_owned(),
            uses_pty: false,
            running: Arc::new(AtomicBool::new(true)),
            child_exited: AtomicBool::new(false),
            terminated: AtomicBool::new(false),
            pending_readers: AtomicUsize::new(2),
            exit_code: Arc::new(Mutex::new(None)),
            terminal: Arc::new(Mutex::new(term)),
            stdin,
            input: Mutex::new(None),
            child: Arc::new(Mutex::new(Some(child))),
        };

        // Wait until the OS child process has definitively exited and been reaped BEFORE either
        // reader drains its pipe (reproducing the release-mode / Nix sandbox race deterministically).
        let deadline = Instant::now() + Duration::from_secs(5);
        while !handle.poll_exit() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for shell child to exit"
            );
            thread::sleep(Duration::from_millis(5));
        }

        // Neither `info()` nor `snapshot()` may report `running == false` or leak `exit_code`
        // while stdout/stderr bytes are still unread.
        let mid_info = handle.info();
        assert!(
            mid_info.running,
            "info() reported running == false before stdout/stderr readers drained"
        );
        assert_eq!(mid_info.exit_code, None);
        let mid_snap = handle.snapshot();
        assert!(
            mid_snap.running,
            "snapshot() reported running == false before stdout/stderr readers drained"
        );
        assert_eq!(mid_snap.exit_code, None);

        // Drain stdout alone: stderr is still pending, so the session must still report running.
        let mut out_bytes = Vec::new();
        out_stream.read_to_end(&mut out_bytes).expect("read stdout");
        handle
            .terminal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .feed(&out_bytes);
        handle.finish_reader();

        let after_stdout = handle.info();
        assert!(
            after_stdout.running,
            "info() reported running == false while stderr reader was still pending"
        );
        assert_eq!(after_stdout.exit_code, None);

        // Drain stderr: now all readers reached EOF and the child exited, so exit status and both
        // Polish output lines must immediately be visible.
        let mut err_bytes = Vec::new();
        err_stream.read_to_end(&mut err_bytes).expect("read stderr");
        handle
            .terminal
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .feed(&err_bytes);
        handle.finish_reader();

        let done_info = handle.info();
        assert!(!done_info.running);
        assert_eq!(done_info.exit_code, Some(7));

        let done_snap = handle.snapshot();
        assert!(!done_snap.running);
        assert_eq!(done_snap.exit_code, Some(7));
        let all_lines: Vec<String> = done_snap
            .screen_rows
            .iter()
            .chain(done_snap.history_rows.iter())
            .map(|r| r.text.clone())
            .collect();
        assert!(
            all_lines.iter().any(|line| line.contains(stdout_msg)),
            "stdout Polish output missing after drain: {all_lines:?}"
        );
        assert!(
            all_lines.iter().any(|line| line.contains(stderr_msg)),
            "stderr Polish output missing after drain: {all_lines:?}"
        );

        // Explicit `terminate()` must still mark `running == false` immediately even if readers
        // are still pending (e.g. a grandchild holding stdout/stderr open).
        let mut live_child = Command::new("/bin/sh")
            .args(["-c", "sleep 30"])
            .current_dir(dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sleeping shell");
        let live_stdin = Arc::new(Mutex::new(live_child.stdin.take()));
        let _held_stdout = live_child.stdout.take();
        let _held_stderr = live_child.stderr.take();
        let live_handle = PtySessionHandle {
            session_id: "pty-terminate-pending".to_owned(),
            project_id: "proj-drain".to_owned(),
            title: "Terminate Pending".to_owned(),
            cwd: dir.path().to_string_lossy().to_string(),
            shell: "/bin/sh".to_owned(),
            uses_pty: false,
            running: Arc::new(AtomicBool::new(true)),
            child_exited: AtomicBool::new(false),
            terminated: AtomicBool::new(false),
            pending_readers: AtomicUsize::new(2),
            exit_code: Arc::new(Mutex::new(None)),
            terminal: Arc::new(Mutex::new(Terminal::new(80, 24, PTY_SCROLLBACK_LIMIT))),
            stdin: live_stdin,
            input: Mutex::new(None),
            child: Arc::new(Mutex::new(Some(live_child))),
        };
        let started = Instant::now();
        live_handle.terminate();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "terminate stalled with pending readers"
        );
        assert!(!live_handle.info().running);
    }

    #[cfg(unix)]
    #[test]
    fn rapid_pipe_exits_preserve_stdout_stderr_and_final_callback_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rt = PtyTerminalRuntime::new();

        for iter in 0..15 {
            let stdout_msg = format!("Zażółć gęślą jaźń — stdout #{iter}");
            let stderr_msg = format!("Ćma źrebię łąka — stderr #{iter}");
            let final_snap: Arc<Mutex<Option<PtyScreenSnapshotDto>>> = Arc::new(Mutex::new(None));
            let final_snap_cb = Arc::clone(&final_snap);
            let cb: Arc<dyn Fn(PtyScreenSnapshotDto) + Send + Sync> = Arc::new(move |snap| {
                if !snap.running {
                    *final_snap_cb.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
                }
            });

            let info = rt
                .spawn_session_inner(
                    "proj-rapid-drain",
                    dir.path(),
                    Some("/bin/sh"),
                    Some(&format!(
                        "printf '%s\\n' '{stdout_msg}'; printf '%s\\n' '{stderr_msg}' >&2; exit 7"
                    )),
                    Some(80),
                    Some(24),
                    Some("Rapid Drain"),
                    Some(cb),
                    false,
                )
                .expect("spawn pipe session");
            assert!(!info.uses_pty);

            let done = wait_until_exited(&rt, &info.session_id, Duration::from_secs(10));
            assert!(!done.running, "iter {iter}: still running");
            assert_eq!(done.exit_code, Some(7), "iter {iter}: wrong exit code");

            // Immediately upon observing `running == false`, both stdout and stderr must already
            // be present in `snapshot()` with zero extra sleep.
            let snap = rt.snapshot(&info.session_id).expect("snapshot");
            let has_both = |s: &PtyScreenSnapshotDto| {
                let mut saw_out = false;
                let mut saw_err = false;
                for row in s.screen_rows.iter().chain(s.history_rows.iter()) {
                    if row.text.contains(&stdout_msg) {
                        saw_out = true;
                    }
                    if row.text.contains(&stderr_msg) {
                        saw_err = true;
                    }
                }
                (saw_out, saw_err)
            };
            assert_eq!(
                has_both(&snap),
                (true, true),
                "iter {iter}: snapshot missing stdout/stderr immediately after exit"
            );

            // The coalescer thread must also emit a final `running == false` snapshot carrying
            // the exit code and both stdout and stderr lines.
            let cb_deadline = Instant::now() + Duration::from_secs(5);
            let delivered = loop {
                if let Some(s) = final_snap.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                    break s;
                }
                assert!(
                    Instant::now() < cb_deadline,
                    "iter {iter}: final on_update exit snapshot never arrived"
                );
                thread::sleep(Duration::from_millis(10));
            };
            assert!(!delivered.running);
            assert_eq!(delivered.exit_code, Some(7));
            assert_eq!(
                has_both(&delivered),
                (true, true),
                "iter {iter}: final callback snapshot missing stdout/stderr"
            );

            assert!(rt.close_session(&info.session_id));
        }
    }
}
