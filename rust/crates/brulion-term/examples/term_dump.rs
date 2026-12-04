//! Runs cases through the terminal for scripts/term-differential.py (the differential test against
//! the C++ terminal, docs/RUST.md R6). Each line of stdin is a case: `columns rows scrollback` and
//! then steps, `f:<hex bytes>` (a feed) or `r:<columns>x<rows>` (a resize); each case's output is
//! its whole state, in the same words as the C++ runner prints it, ended by a line "end".

use std::fmt::Write as _;
use std::io::{BufRead, Write};

use brulion_term::{Event, Line, Screen, Terminal};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn from_hex(h: &str) -> Vec<u8> {
    (0..h.len() / 2)
        .filter_map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok())
        .collect()
}

fn line(out: &mut String, tag: &str, l: &Line) {
    let _ = write!(out, "{tag} w{} n{}", u8::from(l.wrapped), l.cells.len());
    for c in &l.cells {
        let _ = write!(
            out,
            " {:x}:{:x}:{:x}:{:x}:{}",
            c.ch as u32,
            c.fg.raw(),
            c.bg.raw(),
            c.attrs,
            c.link
        );
    }
    let mut clusters: Vec<_> = l.clusters.iter().collect();
    clusters.sort();
    for (k, v) in clusters {
        let _ = write!(out, " c{k}={}", hex(v.as_bytes()));
    }
    out.push('\n');
}

fn dump(t: &Terminal, events: &[Event]) -> String {
    let s: &Screen = t.screen();
    let mut out = String::new();
    let _ = writeln!(
        out,
        "size {}x{} cursor {},{} wrap{} vis{} shape{:?} blink{} aw{} alt{} om{} im{} lnm{} rv{} region {}-{} gc{}",
        s.columns(),
        s.rows(),
        s.cursor_row(),
        s.cursor_column(),
        u8::from(s.pending_wrap()),
        u8::from(s.cursor_visible()),
        s.cursor_shape(),
        u8::from(s.cursor_blinking()),
        u8::from(s.auto_wrap()),
        u8::from(s.alternate_screen()),
        u8::from(s.origin_mode()),
        u8::from(s.insert_mode()),
        u8::from(s.new_line_mode()),
        u8::from(s.reverse_video()),
        s.scroll_top(),
        s.scroll_bottom(),
        u8::from(s.grapheme_clusters())
    );
    let m = t.modes();
    let _ = writeln!(
        out,
        "modes ck{} kp{} bp{} fe{} mt{:?} sgr{} so{}",
        u8::from(m.application_cursor_keys),
        u8::from(m.application_keypad),
        u8::from(m.bracketed_paste),
        u8::from(m.focus_events),
        m.mouse_tracking,
        u8::from(m.mouse_sgr),
        u8::from(m.synchronized_output)
    );
    let pen = s.pen();
    let _ = writeln!(
        out,
        "pen {:x}:{:x}:{:x}:{}",
        pen.fg.raw(),
        pen.bg.raw(),
        pen.attrs,
        pen.link
    );
    let _ = writeln!(out, "title {}", hex(t.title().as_bytes()));
    let _ = writeln!(out, "cwd {}", hex(t.working_directory().as_bytes()));
    let mut replies = Vec::new();
    let (mut bells, mut titles, mut cwds) = (0, 0, 0);
    for e in events {
        match e {
            Event::Reply(r) => replies.extend_from_slice(r),
            Event::Bell => bells += 1,
            Event::TitleChanged(_) => titles += 1,
            Event::WorkingDirectoryChanged(_) => cwds += 1,
            Event::ModesChanged => {}
        }
    }
    let _ = writeln!(
        out,
        "replies {} bells {bells} titles {titles} cwds {cwds}",
        hex(&replies)
    );
    for id in 1..=4096u16 {
        let uri = s.hyperlink(id);
        if uri.is_empty() {
            break;
        }
        let _ = writeln!(out, "link {id} {}", hex(uri.as_bytes()));
    }
    let _ = writeln!(out, "history {}", s.history_size());
    for i in 0..s.history_size() {
        line(&mut out, "h", s.history_line(i));
    }
    for r in 0..s.rows() {
        line(&mut out, "r", s.line(r));
    }
    out
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::BufWriter::new(std::io::stdout());
    for case in stdin.lock().lines() {
        let case = case.expect("stdin");
        let mut words = case.split(' ');
        let mut number = || {
            words
                .next()
                .and_then(|w| w.parse::<i32>().ok())
                .unwrap_or(1)
        };
        let (columns, rows, scrollback) = (number(), number(), number());
        let mut t = Terminal::new(columns, rows, scrollback);
        let mut events = Vec::new();
        for step in case.split(' ').skip(3) {
            if let Some(h) = step.strip_prefix("f:") {
                t.feed(&from_hex(h));
            } else if let Some(size) = step.strip_prefix("r:") {
                let (c, r) = size.split_once('x').unwrap_or(("1", "1"));
                t.resize(c.parse().unwrap_or(1), r.parse().unwrap_or(1));
            }
            events.extend(t.take_events());
        }
        let _ = writeln!(out, "{}end", dump(&t, &events));
    }
}
