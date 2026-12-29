//! Bounded stderr draining for ACP agent subprocesses and GUI share hosts (`brulion-cli acp serve`).

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// The longest stderr line (in bytes, before decoding) handed on; the rest of a longer line is
/// read and dropped.
pub(super) const STDERR_LINE_CAP: usize = 64 * 1024;

/// Reads an agent's stderr to EOF, handing each line to `on_line` without its `\n` / `\r\n`.
///
/// Never stops early, whatever the agent writes: bytes that are not UTF-8 are decoded lossily
/// (U+FFFD), a line longer than [`STDERR_LINE_CAP`] is cut there, and once `on_line` returns
/// `false` (its receiver is gone) further lines are read and dropped. A reader that stops early
/// leaves the pipe full, and the agent then blocks for ever in `write(2)`.
pub(super) fn drain_stderr_lines<R: Read, F: FnMut(String) -> bool>(reader: R, mut on_line: F) {
    let mut reader = BufReader::new(reader);
    let mut line: Vec<u8> = Vec::new();
    let mut wanted = true;
    let mut cut = false;
    loop {
        let (used, ended) = {
            let buf = match reader.fill_buf() {
                Ok(buf) => buf,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if buf.is_empty() {
                break;
            }
            let (chunk, used, ended) = match buf.iter().position(|&b| b == b'\n') {
                Some(i) => (&buf[..i], i + 1, true),
                None => (buf, buf.len(), false),
            };
            if wanted {
                let room = STDERR_LINE_CAP.saturating_sub(line.len());
                cut |= chunk.len() > room;
                line.extend_from_slice(&chunk[..chunk.len().min(room)]);
            }
            (used, ended)
        };
        reader.consume(used);
        if ended {
            if wanted {
                // The `\r` of a cut line was dropped with its tail; a kept one is its own.
                if !cut && line.last() == Some(&b'\r') {
                    line.pop();
                }
                wanted = on_line(String::from_utf8_lossy(&line).into_owned());
            }
            line.clear();
            cut = false;
        }
    }
    if wanted && !line.is_empty() {
        on_line(String::from_utf8_lossy(&line).into_owned());
    }
}

/// How many of the share host's last stderr lines are kept for an error message.
pub(super) const SHARE_STDERR_TAIL_LINES: usize = 16;

/// The longest share host stderr line kept in the tail (in bytes; cut at a char boundary).
pub(super) const SHARE_STDERR_TAIL_LINE_BYTES: usize = 1024;

/// How long an exit's error message waits for the drainer to read the pipe to its end.
const SHARE_STDERR_SETTLE: Duration = Duration::from_millis(500);

/// The most characters of the share host's stderr shown in an error message (its end).
pub(super) const SHARE_STDERR_DETAIL_CHARS: usize = 240;

/// The `brulion-cli acp serve` share host's stderr, drained for as long as the process runs.
///
/// A thread reads the pipe to EOF with [`drain_stderr_lines`] from the moment the process starts,
/// so the share host never blocks in `write(2)` on a full pipe, and keeps only its last
/// [`SHARE_STDERR_TAIL_LINES`] lines (each at most [`SHARE_STDERR_TAIL_LINE_BYTES`]) for the error
/// message of an unexpected exit. Dropping it detaches the thread, which ends at EOF once the
/// process (and anything that inherited the pipe) is gone.
pub(super) struct ShareHostStderr {
    tail: Arc<Mutex<VecDeque<String>>>,
    drainer: Option<thread::JoinHandle<()>>,
}

impl ShareHostStderr {
    /// Starts draining `child`'s piped stderr (none when it is not piped).
    pub(super) fn start(child: &mut Child) -> Self {
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let drainer = child.stderr.take().and_then(|pipe| {
            let tail = Arc::clone(&tail);
            thread::Builder::new()
                .name("acp-share-stderr".to_owned())
                .spawn(move || {
                    drain_stderr_lines(pipe, |line| {
                        push_share_stderr_line(&tail, line);
                        true
                    })
                })
                .ok()
        });
        Self { tail, drainer }
    }

    /// The tail's lines as they are now.
    pub(super) fn lines(&self) -> Vec<String> {
        self.tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// The stderr detail for an exited share host: waits (at most [`SHARE_STDERR_SETTLE`]) for
    /// the drainer to reach EOF so the last lines are not lost to a race, then returns the end of
    /// the tail's non-empty lines, at most [`SHARE_STDERR_DETAIL_CHARS`] characters.
    pub(super) fn detail_after_exit(&mut self) -> String {
        if let Some(drainer) = self.drainer.take() {
            let deadline = Instant::now() + SHARE_STDERR_SETTLE;
            while !drainer.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if drainer.is_finished() {
                let _ = drainer.join();
            }
        }
        let lines = self.lines();
        let text = lines
            .iter()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        tail_chars(&text, SHARE_STDERR_DETAIL_CHARS)
    }
}

pub(super) fn push_share_stderr_line(tail: &Mutex<VecDeque<String>>, mut line: String) {
    if line.len() > SHARE_STDERR_TAIL_LINE_BYTES {
        let mut end = SHARE_STDERR_TAIL_LINE_BYTES;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        line.truncate(end);
        line.push('…');
    }
    let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
    if tail.len() == SHARE_STDERR_TAIL_LINES {
        tail.pop_front();
    }
    tail.push_back(line);
}

/// The last `max_chars` characters of `text`, with a leading `…` when some were dropped.
pub(super) fn tail_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let kept: String = text.chars().skip(count - max_chars).collect();
    format!("…{kept}")
}

/// The share host's error message for an exit: `what ({exit})`, with its stderr's end if any.
pub(super) fn share_host_exit_error(
    what: &str,
    exit: std::process::ExitStatus,
    detail: &str,
) -> String {
    if detail.is_empty() {
        format!("{what} ({exit})")
    } else {
        format!("{what} ({exit}): {detail}")
    }
}
