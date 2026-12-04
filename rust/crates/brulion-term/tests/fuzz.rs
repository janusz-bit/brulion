//! The terminal emulator under garbage (ported from tests/core/term/tst_term_fuzz.cpp): 10 MB of
//! random bytes, and 10 MB of random escape sequences (CSI with random parameters and finals, DEC
//! private modes, OSC strings, UTF-8 and broken UTF-8, wide characters and combining marks), fed in
//! random chunks with random resizes in between, from a fixed seed. Nothing may panic or hang, and
//! the screen must stay consistent: every row as wide as the screen, the cursor on the screen, no
//! orphaned wide halves. (BRULION_TERM_FUZZ_BYTES sets another size.) Plus property tests of the
//! same invariants, shrunk to a minimal input when they fail.

use std::time::Instant;

use brulion_term::{Terminal, attr};
use proptest::prelude::*;

fn fuzz_bytes() -> usize {
    std::env::var("BRULION_TERM_FUZZ_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10 * 1024 * 1024)
}

/// SplitMix64: a fixed, portable sequence.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0 … n - 1.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// from … to - 1.
    fn range(&mut self, from: u64, to: u64) -> u64 {
        from + self.below(to - from)
    }
}

fn check_invariants(t: &Terminal) -> Result<(), String> {
    let s = t.screen();
    let fail = |what: &str| Err(what.to_owned());
    if s.columns() < 1 || s.rows() < 1 {
        return fail("an empty screen");
    }
    if s.cursor_row() >= s.rows() || s.cursor_column() >= s.columns() {
        return fail("the cursor off the screen");
    }
    if !(s.scroll_top() < s.scroll_bottom() + 1 && s.scroll_bottom() < s.rows()) {
        return fail("a scroll region off the screen");
    }
    if s.history_size() > s.scrollback_limit() {
        return fail("a scrollback over its limit");
    }
    for row in 0..s.rows() {
        let line = s.line(row);
        if line.cells.len() != s.columns() {
            return fail("a row not as wide as the screen");
        }
        for (column, cell) in line.cells.iter().enumerate() {
            if cell.is_wide()
                && !(column + 1 < s.columns() && line.cells[column + 1].is_wide_tail())
            {
                return fail("a wide head without its tail");
            }
            if cell.is_wide_tail() && !(column > 0 && line.cells[column - 1].is_wide()) {
                return fail("a wide tail without its head");
            }
            if cell.attrs & attr::CLUSTER != 0 {
                match line.clusters.get(&column) {
                    None => return fail("a cluster flag without its cluster"),
                    Some(c) if c.encode_utf16().count() > 32 => {
                        return fail("a cluster over 32 units");
                    }
                    _ => {}
                }
            }
        }
        for &column in line.clusters.keys() {
            if column >= s.columns() || line.cells[column].attrs & attr::CLUSTER == 0 {
                return fail("a cluster without its cell");
            }
        }
    }
    Ok(())
}

/// A random sequence-shaped chunk.
fn sequence(random: &mut Random) -> Vec<u8> {
    const FINALS: &[u8] = b"@ABCDEFGHIJKLMPSTXZ`abcdefghlmnqrstu";
    const ESC_FINALS: &[u8] = b"78DEHMcZ=>\\NO";
    const MODES: &[u32] = &[
        1, 5, 6, 7, 9, 12, 25, 47, 1000, 1002, 1003, 1004, 1006, 1047, 1048, 1049, 2004, 2026,
    ];
    const TEXTS: &[&[u8]] = &[
        b"za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87",
        b"\xe4\xb8\xad\xe6\x96\x87",
        b"\xf0\x9f\x98\x80",
        b"e\xcc\x81",
        b"\xe2\x80\x8d",
        b"\xef\xb8\x8f",
        b"\xc5",
        b"\xff\xfe",
        b"\xed\xa0\x80",
        b"\r\n",
        b"\t",
        b"\x08",
        b"\x0e",
        b"\x0f",
        b"\x1b(0",
        b"\x1b(B",
        b"\x1b#8",
    ];
    let mut out = Vec::new();
    match random.below(9) {
        0 => {
            // CSI with parameters
            out.extend_from_slice(b"\x1b[");
            let prefix = random.below(6) as usize;
            if prefix < 4 {
                out.push(b"?><="[prefix]);
            }
            let count = random.below(6);
            for i in 0..count {
                if i > 0 {
                    out.push(if random.below(5) == 0 { b':' } else { b';' });
                }
                if random.below(4) != 0 {
                    let bound = if random.below(2) == 0 { 10 } else { 100_000 };
                    out.extend_from_slice(random.below(bound).to_string().as_bytes());
                }
            }
            if random.below(8) == 0 {
                out.push(b" !$"[random.below(3) as usize]);
            }
            out.push(FINALS[random.below(FINALS.len() as u64) as usize]);
        }
        1 => {
            // DEC private modes
            let mode = MODES[random.below(MODES.len() as u64) as usize];
            let on = if random.below(2) == 1 { 'h' } else { 'l' };
            out.extend_from_slice(format!("\x1b[?{mode}{on}").as_bytes());
        }
        2 => {
            // ESC sequences
            out.push(0x1b);
            out.push(ESC_FINALS[random.below(ESC_FINALS.len() as u64) as usize]);
        }
        3 => {
            // OSC
            const HEADS: &[&str] = &[
                "0;",
                "2;",
                "7;file:///tmp/",
                "8;;https://example.com/",
                "8;;",
                "52;c;",
                "10;?",
                "11;?",
                "4;1;",
                "",
            ];
            out.extend_from_slice(b"\x1b]");
            out.extend_from_slice(HEADS[random.below(HEADS.len() as u64) as usize].as_bytes());
            for _ in 0..random.below(40) {
                out.push(random.range(0x20, 0x100) as u8);
            }
            out.extend_from_slice(if random.below(3) == 0 {
                b"\x1b\\"
            } else {
                b"\x07"
            });
        }
        4 => {
            // SGR
            let kind = if random.below(2) == 1 { "5;" } else { "2;1;2;" };
            out.extend_from_slice(
                format!("\x1b[{};38;{kind}{}m", random.below(110), random.below(300)).as_bytes(),
            );
        }
        5 | 6 => out.extend_from_slice(TEXTS[random.below(TEXTS.len() as u64) as usize]),
        7 => {
            // DCS, APC
            out.extend_from_slice(if random.below(2) == 1 {
                b"\x1bP+q"
            } else {
                b"\x1b_G"
            });
            for _ in 0..random.below(30) {
                out.push(random.range(0x20, 0x7f) as u8);
            }
            out.extend_from_slice(b"\x1b\\");
        }
        _ => {
            // printable text
            for _ in 0..random.range(1, 120) {
                out.push(random.range(0x20, 0x7f) as u8);
            }
        }
    }
    out
}

/// Feeds `data` in random chunks with a resize now and then; checks the invariants as it goes.
fn feed_in_chunks(t: &mut Terminal, data: &[u8], random: &mut Random) {
    let mut at = 0;
    let mut chunks = 0;
    while at < data.len() {
        let n = (data.len() - at).min(random.range(1, 8192) as usize);
        t.feed(&data[at..at + n]);
        at += n;
        chunks += 1;
        if chunks % 64 == 0 {
            t.resize(random.range(1, 200) as i32, random.range(1, 80) as i32);
            check_invariants(t).unwrap();
        }
        if chunks % 512 == 0 {
            t.screen_mut().clear_dirty();
        }
        // (The events of a garbage stream are dropped, as a host would write them away.)
        let _ = t.take_events();
    }
    check_invariants(t).unwrap();
}

#[test]
fn random_bytes() {
    let mut random = Random(20261125);
    let data: Vec<u8> = (0..fuzz_bytes()).map(|_| random.below(256) as u8).collect();
    let mut t = Terminal::new(80, 24, 1000);
    let timer = Instant::now();
    feed_in_chunks(&mut t, &data, &mut random);
    eprintln!(
        "{} bytes of random bytes in {} ms",
        data.len(),
        timer.elapsed().as_millis()
    );
}

#[test]
fn random_sequences() {
    let mut random = Random(42);
    let mut data = Vec::with_capacity(fuzz_bytes() + 1024);
    while data.len() < fuzz_bytes() {
        data.extend(sequence(&mut random));
    }
    let mut t = Terminal::new(120, 40, 2000);
    let timer = Instant::now();
    feed_in_chunks(&mut t, &data, &mut random);
    eprintln!(
        "{} bytes of random sequences in {} ms",
        data.len(),
        timer.elapsed().as_millis()
    );
    // Still a working terminal afterwards.
    t.feed("\x1bc\x1b[?1049l\x1b[H\x1b[2Jzażółć gęślą jaźń".as_bytes());
    assert_eq!(t.screen().line(0).trimmed_text(), "zażółć gęślą jaźń");
}

#[test]
fn flood_of_lines() {
    // `yes | head -100000`: the scrollback keeps its limit, the screen its last lines.
    let mut t = Terminal::new(80, 24, 5000);
    let data = "y\r\n".repeat(100_000);
    let timer = Instant::now();
    t.feed(data.as_bytes());
    eprintln!("100000 lines in {} ms", timer.elapsed().as_millis());
    assert_eq!(t.screen().history_size(), 5000);
    assert_eq!(t.screen().line(22).trimmed_text(), "y");
    assert_eq!(t.screen().line(23).trimmed_text(), "");
    check_invariants(&t).unwrap();
}

/// Pieces of what programs send, for the property tests.
fn piece() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..16),
        prop::sample::select(vec![
            b"\x1b[".to_vec(),
            b"\x1b]".to_vec(),
            b"\x1b[?1049h".to_vec(),
            b"\x1b[?1049l".to_vec(),
            b"\x1b[?2027h".to_vec(),
            b"\x1b[2;3r".to_vec(),
            b"\x1b[?6h".to_vec(),
            b"\x1b[4h".to_vec(),
            b"\x1b[3@".to_vec(),
            b"\x1b[2P".to_vec(),
            b"\x1b[L".to_vec(),
            b"\x1b[M".to_vec(),
            b"\x1b[5b".to_vec(),
            b"\x1b7".to_vec(),
            b"\x1b8".to_vec(),
            "中文".as_bytes().to_vec(),
            "😀".as_bytes().to_vec(),
            "e\u{301}".as_bytes().to_vec(),
            "\u{1F468}\u{200D}\u{1F469}".as_bytes().to_vec(),
            "\u{1F1F5}\u{1F1F1}".as_bytes().to_vec(),
            "zażółć".as_bytes().to_vec(),
            b"\r\n".to_vec(),
            b"\x1b]8;;https://x.pl\x07".to_vec(),
            b"\x1b#8".to_vec(),
        ]),
    ]
}

proptest! {
    #[test]
    fn any_stream_keeps_the_screen_whole(
        size in (1i32..30, 1i32..12),
        steps in prop::collection::vec((prop::collection::vec(piece(), 1..8), prop::option::of((1i32..40, 1i32..15))), 1..20),
    ) {
        let mut t = Terminal::new(size.0, size.1, 50);
        for (pieces, resize) in steps {
            t.feed(&pieces.concat());
            if let Some((columns, rows)) = resize {
                t.resize(columns, rows);
            }
            let _ = t.take_events();
            prop_assert!(check_invariants(&t).is_ok(), "{:?}", check_invariants(&t));
            // The text a view copies, searches and links: valid UTF-8 by construction, never a
            // panic.
            for line in -(t.screen().history_size() as isize)..t.screen().rows() as isize {
                let l = brulion_term::logical_line(t.screen(), line, true);
                prop_assert_eq!(l.cells.len(), l.text.len());
                let _ = brulion_term::find_links(&l.text);
            }
        }
    }

    #[test]
    fn a_split_feed_is_one_feed(data in prop::collection::vec(piece(), 0..30), at in any::<prop::sample::Index>()) {
        let data = data.concat();
        let at = at.index(data.len() + 1);
        let mut whole = Terminal::new(20, 6, 20);
        whole.feed(&data);
        let mut split = Terminal::new(20, 6, 20);
        split.feed(&data[..at]);
        split.feed(&data[at..]);
        prop_assert_eq!(whole.screen().text(), split.screen().text());
        prop_assert_eq!(whole.screen().cursor_row(), split.screen().cursor_row());
        prop_assert_eq!(whole.screen().cursor_column(), split.screen().cursor_column());
        prop_assert_eq!(whole.take_events(), split.take_events());
    }
}
