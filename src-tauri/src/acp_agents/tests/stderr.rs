use std::collections::VecDeque;
use std::io::{self, Read};
#[cfg(unix)]
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
#[cfg(unix)]
use std::sync::{Arc, mpsc};
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(unix)]
use crate::acp_agents::stderr::{
    SHARE_STDERR_DETAIL_CHARS, ShareHostStderr, share_host_exit_error,
};
use crate::acp_agents::stderr::{
    SHARE_STDERR_TAIL_LINE_BYTES, SHARE_STDERR_TAIL_LINES, STDERR_LINE_CAP, drain_stderr_lines,
    push_share_stderr_line, tail_chars,
};

fn drained_lines(input: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    drain_stderr_lines(input, |line| {
        lines.push(line);
        true
    });
    lines
}

/// Starts `sh -c script` the way the share host is started (stderr piped) and drains it.
#[cfg(unix)]
fn spawn_share_like(script: &str) -> (Child, ShareHostStderr) {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sh");
    let stderr = ShareHostStderr::start(&mut child);
    (child, stderr)
}

/// Waits for `child` to exit; kills it and fails when it is still running at `timeout`
/// (a share host blocked in `write(2)` on a full stderr pipe never exits).
#[cfg(unix)]
fn wait_exit(child: &mut Child, timeout: Duration) -> std::process::ExitStatus {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(exit) = child.try_wait().expect("try_wait") {
            return exit;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the child was still running after {timeout:?}: blocked writing stderr?");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// 256 KiB of stderr lines, invalid UTF-8, then the Polish diagnostic as the last line.
#[cfg(unix)]
const SHARE_BIG_STDERR_SCRIPT: &str = "yes 'acp serve: verbose log line, padding padding padding' \
         | head -c 262144 >&2; printf '\\377\\376 broken bytes\\n' >&2; \
         printf 'Zażółć gęślą jaźń — błąd serwera\\n' >&2";

#[cfg(unix)]
#[test]
fn share_host_stderr_over_64k_does_not_block_and_keeps_polish_diagnostic() {
    let (mut child, mut stderr) = spawn_share_like(&format!("{SHARE_BIG_STDERR_SCRIPT}; exit 3"));
    let exit = wait_exit(&mut child, Duration::from_secs(10));
    assert_eq!(exit.code(), Some(3));
    let detail = stderr.detail_after_exit();
    assert!(
        detail.ends_with("Zażółć gęślą jaźń — błąd serwera"),
        "detail: {detail:?}"
    );
    assert!(
        detail.contains("\u{fffd}\u{fffd} broken bytes"),
        "detail: {detail:?}"
    );
    assert!(detail.chars().count() <= SHARE_STDERR_DETAIL_CHARS + 1);
    let message = share_host_exit_error("brulion-cli acp serve exited", exit, &detail);
    assert!(message.starts_with("brulion-cli acp serve exited ("));
    assert!(message.ends_with("Zażółć gęślą jaźń — błąd serwera"));
}

#[cfg(unix)]
#[test]
fn share_host_stderr_keeps_draining_a_running_host_with_bounded_tail() {
    let (mut child, stderr) = spawn_share_like(&format!(
        "{SHARE_BIG_STDERR_SCRIPT}; echo 'still serving' >&2; exec sleep 30"
    ));
    let deadline = Instant::now() + Duration::from_secs(10);
    let lines = loop {
        let lines = stderr.lines();
        if lines.last().is_some_and(|l| l == "still serving") {
            break lines;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the running host's stderr was not drained: {lines:?}");
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "host should still run"
    );
    assert!(lines.len() <= SHARE_STDERR_TAIL_LINES);
    assert!(
        lines
            .iter()
            .all(|l| l.len() <= SHARE_STDERR_TAIL_LINE_BYTES + '…'.len_utf8())
    );
    assert!(
        lines
            .iter()
            .any(|l| l == "Zażółć gęślą jaźń — błąd serwera")
    );
    let _ = child.kill();
    let _ = child.wait();
    drop(stderr);
}

#[cfg(unix)]
#[test]
fn share_host_stderr_invalid_utf8_keeps_polish_diagnostic() {
    let (mut child, mut stderr) = spawn_share_like(
        "printf '\\377\\376 x\\n' >&2; printf 'Zażółć gęślą jaźń — błąd serwera\\n' >&2; exit 1",
    );
    let exit = wait_exit(&mut child, Duration::from_secs(10));
    assert_eq!(exit.code(), Some(1));
    assert_eq!(
        stderr.detail_after_exit(),
        "\u{fffd}\u{fffd} x\nZażółć gęślą jaźń — błąd serwera"
    );
}

#[cfg(unix)]
#[test]
fn share_host_stderr_empty_gives_no_detail() {
    let (mut child, mut stderr) = spawn_share_like("exit 1");
    let exit = wait_exit(&mut child, Duration::from_secs(10));
    assert_eq!(stderr.detail_after_exit(), "");
    assert_eq!(
        share_host_exit_error("brulion-cli acp serve exited immediately", exit, ""),
        format!("brulion-cli acp serve exited immediately ({exit})")
    );
}

#[cfg(unix)]
#[test]
fn share_host_stderr_huge_line_without_newline_does_not_block() {
    let (mut child, mut stderr) =
        spawn_share_like("head -c 300000 /dev/zero | tr '\\000' a >&2; exit 2");
    let exit = wait_exit(&mut child, Duration::from_secs(10));
    assert_eq!(exit.code(), Some(2));
    let detail = stderr.detail_after_exit();
    assert_eq!(detail.chars().count(), SHARE_STDERR_DETAIL_CHARS + 1);
    assert!(
        detail.starts_with('…') && detail.ends_with("aaa…"),
        "{detail:?}"
    );
}

#[cfg(unix)]
#[test]
fn share_host_stderr_immediate_exit_reports_its_diagnostic_line() {
    let (mut child, mut stderr) = spawn_share_like("echo 'błąd: port 8790 zajęty' >&2; exit 1");
    let exit = wait_exit(&mut child, Duration::from_secs(10));
    let message = share_host_exit_error(
        "brulion-cli acp serve exited immediately",
        exit,
        &stderr.detail_after_exit(),
    );
    assert_eq!(
        message,
        format!("brulion-cli acp serve exited immediately ({exit}): błąd: port 8790 zajęty")
    );
}

#[test]
fn share_host_stderr_tail_keeps_last_lines_and_cuts_at_char_boundary() {
    let tail = Mutex::new(VecDeque::new());
    for i in 0..(SHARE_STDERR_TAIL_LINES + 5) {
        push_share_stderr_line(&tail, format!("linia {i}"));
    }
    let mut long = "x".to_owned();
    long.push_str(&"ż".repeat(SHARE_STDERR_TAIL_LINE_BYTES));
    push_share_stderr_line(&tail, long);
    let tail = tail.into_inner().unwrap();
    assert_eq!(tail.len(), SHARE_STDERR_TAIL_LINES);
    assert_eq!(tail[0], "linia 6");
    let last = tail.back().unwrap();
    assert!(last.ends_with('…'));
    assert!(last.len() <= SHARE_STDERR_TAIL_LINE_BYTES + '…'.len_utf8());
    assert_eq!(tail_chars("zażółć", 3), "…ółć");
    assert_eq!(tail_chars("zażółć", 6), "zażółć");
}

#[test]
fn drain_stderr_lines_keeps_reading_after_invalid_utf8() {
    let mut input = b"ok\n\xff\xfe bad\nafter\n".to_vec();
    input.extend_from_slice(b"za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\r\n");
    assert_eq!(
        drained_lines(&input),
        vec!["ok", "\u{fffd}\u{fffd} bad", "after", "zażółć"]
    );
}

#[test]
fn drain_stderr_lines_strips_crlf_and_keeps_unterminated_tail() {
    assert_eq!(
        drained_lines(b"a\r\n\x80b\r\ntail"),
        vec!["a", "\u{fffd}b", "tail"]
    );
}

#[test]
fn drain_stderr_lines_mixes_polish_utf8_and_cp1250_bytes() {
    let mut input = "zażółć gęślą jaźń ąćęłńóśźż\n".as_bytes().to_vec();
    input.extend_from_slice(b"\xb1\xe6\xea\xb3\xf1\xf3\x9c\x9f\xbf\n");
    input.extend_from_slice("ĄĆĘŁŃÓŚŹŻ\n".as_bytes());
    let lines = drained_lines(&input);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "zażółć gęślą jaźń ąćęłńóśźż");
    // Lossy decoding: the stray bytes become U+FFFD (`\xf3\x9c\x9f\xbf` happens to be one
    // valid four-byte sequence), and the line around them survives.
    let cp1250 = b"\xb1\xe6\xea\xb3\xf1\xf3\x9c\x9f\xbf";
    assert_eq!(lines[1], String::from_utf8_lossy(cp1250));
    assert!(lines[1].starts_with('\u{fffd}') && lines[1].contains('\u{dc7ff}'));
    assert_eq!(lines[2], "ĄĆĘŁŃÓŚŹŻ");
}

#[test]
fn drain_stderr_lines_caps_overlong_line_and_reads_on() {
    let mut input = vec![b'a'; 200 * 1024];
    input.extend_from_slice(b"\nafter\n");
    let lines = drained_lines(&input);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].len(), STDERR_LINE_CAP);
    assert!(lines[0].bytes().all(|b| b == b'a'));
    assert_eq!(lines[1], "after");
}

#[test]
fn drain_stderr_lines_empty_input_yields_nothing() {
    assert!(drained_lines(b"").is_empty());
    assert_eq!(drained_lines(b"\n\r\n"), vec!["", ""]);
}

#[test]
fn drain_stderr_lines_retries_interrupted_reads() {
    struct Flaky<'a> {
        data: &'a [u8],
        interrupt_next: bool,
    }
    impl Read for Flaky<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.interrupt_next = !self.interrupt_next;
            if !self.interrupt_next {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            let n = buf.len().min(3).min(self.data.len());
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data = &self.data[n..];
            Ok(n)
        }
    }
    let mut data = "łódź\n".as_bytes().to_vec();
    data.extend_from_slice(b"\xffx\nend");
    let mut lines = Vec::new();
    drain_stderr_lines(
        Flaky {
            data: &data,
            interrupt_next: true,
        },
        |line| {
            lines.push(line);
            true
        },
    );
    assert_eq!(lines, vec!["łódź", "\u{fffd}x", "end"]);
}

#[test]
fn drain_stderr_lines_stops_on_real_read_error() {
    struct Broken(bool);
    impl Read for Broken {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if std::mem::replace(&mut self.0, true) {
                return Err(io::Error::other("pipe gone"));
            }
            buf[..4].copy_from_slice(b"x\nyz");
            Ok(4)
        }
    }
    let mut lines = Vec::new();
    drain_stderr_lines(Broken(false), |line| {
        lines.push(line);
        true
    });
    // The unterminated tail read before the error is still handed on.
    assert_eq!(lines, vec!["x", "yz"]);
}

#[test]
fn drain_stderr_lines_reads_to_eof_after_consumer_stops() {
    let mut input = b"first\n".to_vec();
    input.extend(std::iter::repeat_n(b'x', 200 * 1024));
    input.extend_from_slice(b"\nsecond\n");
    let mut cursor = io::Cursor::new(input);
    let mut seen = Vec::new();
    drain_stderr_lines(&mut cursor, |line| {
        seen.push(line);
        false
    });
    assert_eq!(seen, vec!["first"]);
    assert_eq!(cursor.position(), cursor.get_ref().len() as u64);
}

/// Runs `script` under `sh` with its stderr drained by [`drain_stderr_lines`] (whose
/// callback answers `keep`), and returns its stdout once it exits — or `None` when it is
/// still running after five seconds (blocked writing to a full stderr pipe).
#[cfg(unix)]
fn run_with_drained_stderr(
    script: &str,
    keep: impl FnMut(String) -> bool + Send + 'static,
) -> Option<String> {
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sh");
    let stderr = child.stderr.take().unwrap();
    let drain = thread::spawn(move || drain_stderr_lines(stderr, keep));
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = drain.join();
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    };
    drain.join().unwrap();
    assert!(status.success(), "sh exited with {status}");
    let mut out = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    Some(out)
}

#[cfg(unix)]
#[test]
fn drain_stderr_lines_child_does_not_block_after_invalid_utf8() {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&lines);
    let out = run_with_drained_stderr(
        r#"printf '\377\n' >&2; head -c 200000 /dev/zero | tr '\0' x >&2; printf '\nlast\n' >&2; echo done"#,
        move |line| {
            sink.lock().unwrap().push(line);
            true
        },
    );
    assert_eq!(
        out.as_deref(),
        Some("done\n"),
        "the agent blocked writing to its stderr"
    );
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "\u{fffd}");
    assert_eq!(lines[1].len(), STDERR_LINE_CAP);
    assert_eq!(lines[2], "last");
}

#[cfg(unix)]
#[test]
fn drain_stderr_lines_child_does_not_block_after_receiver_closes() {
    let (tx, rx) = mpsc::channel::<String>();
    drop(rx);
    let out = run_with_drained_stderr(
        r#"echo first >&2; head -c 200000 /dev/zero | tr '\0' '\n' >&2; echo last >&2; echo done"#,
        move |line| tx.send(line).is_ok(),
    );
    assert_eq!(
        out.as_deref(),
        Some("done\n"),
        "the agent blocked writing to its stderr"
    );
}
