//! The terminal's text as the user reads it (ported from tests/core/term/tst_term_text.cpp): rows
//! joined where the text wrapped and mapped back to cells (wide characters, combining marks, the
//! scrollback), searching the scrollback (case, wrapped matches, the limit, Polish text), "Clear"
//! keeping the prompt's row, and links without OSC 8 — URLs with their punctuation and brackets,
//! file paths as compilers, test runners, grep, git and Python print them, words that are no
//! paths, and resolving paths against the working directory, the home folder and a diff's a/ and
//! b/. Positions in the text are bytes (the C++ test's UTF-16 ones converted).

use std::path::Path;
use std::time::Instant;

use brulion_term::{
    CellPos, LinkKind, Screen, Terminal, TextLink, find_links, find_text, link_at, logical_line,
    resolve_path,
};

fn rows_of(s: &Screen) -> Vec<String> {
    let mut out: Vec<String> = (0..s.rows()).map(|r| s.line(r).trimmed_text()).collect();
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

fn link_text<'a>(text: &'a str, link: &TextLink) -> &'a str {
    &text[link.start..link.start + link.length]
}

#[test]
fn logical_lines() {
    let mut t = Terminal::new(10, 5, 100);
    t.feed(b"abcdefghijKLM\r\nshort\r\n");
    let s = t.screen();
    // Row 0 wrapped into row 1: one line of text, from either row.
    for row in [0, 1] {
        let l = logical_line(s, row, false);
        assert_eq!(l.first, 0);
        assert_eq!(l.last, 1);
        assert_eq!(l.text, "abcdefghijKLM");
        assert!(l.cells.is_empty());
    }
    let l = logical_line(s, 2, false);
    assert_eq!(l.first, 2);
    assert_eq!(l.last, 2);
    assert_eq!(l.text, "short");
}

#[test]
fn logical_line_maps_cells() {
    let mut t = Terminal::new(20, 4, 100);
    // A wide character (2 cells), a combining mark joined to its letter, a character beyond the BMP.
    t.feed("a中e\u{301}😀z".as_bytes());
    let l = logical_line(t.screen(), 0, true);
    assert_eq!(l.text, "a中e\u{301}😀z");
    assert_eq!(l.cells.len(), l.text.len());
    // Bytes: a 0, 中 1-3, e 4, the mark 5-6, 😀 7-10, z 11.
    assert_eq!(l.cells[0], CellPos::new(0, 0));
    assert_eq!(l.cells[1], CellPos::new(0, 1)); // 中 at 1-2
    assert_eq!(l.cells[3], CellPos::new(0, 1));
    assert_eq!(l.widths[1], 2);
    assert_eq!(l.cells[4], CellPos::new(0, 3)); // e
    assert_eq!(l.cells[5], CellPos::new(0, 3)); // its combining mark: the same cell
    assert_eq!(l.cells[7], CellPos::new(0, 4)); // 😀 (four bytes, two cells)
    assert_eq!(l.cells[10], CellPos::new(0, 4));
    assert_eq!(l.cells[11], CellPos::new(0, 6)); // z
    assert_eq!(l.end_of(1), CellPos::new(0, 3));
    // Back from cells: the right half of 中 is 中, a blank after the text none.
    assert_eq!(l.index_at(CellPos::new(0, 2)), Some(1));
    assert_eq!(l.index_at(CellPos::new(0, 3)), Some(4));
    assert_eq!(l.index_at(CellPos::new(0, 6)), Some(11));
    assert_eq!(l.index_at(CellPos::new(0, 5)), Some(7)); // 😀's right half: its first byte
    assert_eq!(l.index_at(CellPos::new(0, 10)), None);
    assert_eq!(l.index_at(CellPos::new(1, 0)), None);
}

#[test]
fn logical_line_out_of_range() {
    let t = Terminal::new(10, 3, 100);
    let below = logical_line(t.screen(), 7, true);
    assert!(below.text.is_empty());
    assert_eq!(below.first, 7);
    let above = logical_line(t.screen(), -1, true);
    assert!(above.text.is_empty());
}

#[test]
fn find_in_scrollback() {
    let mut t = Terminal::new(40, 4, 1000);
    for i in 0..30 {
        t.feed(
            format!(
                "line {i}{}\r\n",
                if i % 10 == 0 { " error here" } else { "" }
            )
            .as_bytes(),
        );
    }
    let s = t.screen();
    assert!(s.history_size() > 20);
    let found = find_text(s, "error", false, 100);
    assert_eq!(found.len(), 3);
    // Oldest first; each in the line that holds it.
    for (i, r) in found.iter().enumerate() {
        assert_eq!(r.start.line, r.end.line);
        assert_eq!(
            s.line_at(r.start.line).trimmed_text(),
            format!("line {} error here", i * 10)
        );
        assert_eq!(r.start.column, format!("line {} ", i * 10).len());
        assert_eq!(r.end.column - r.start.column, 5);
        if i > 0 {
            assert!(found[i - 1].start.line < r.start.line);
        }
    }
    assert!(found[0].start.line < 0);
}

#[test]
fn find_case_and_polish() {
    for (name, needle, case_sensitive, count) in [
        ("insensitive", "zażółć", false, 2),
        ("insensitive upper", "ZAŻÓŁĆ", false, 2),
        ("sensitive", "Zażółć", true, 1),
        ("sensitive none", "ZAŻÓŁĆ", true, 0),
        ("diacritics matter", "zazolc", false, 0),
        ("across a space", "gęślą jaźń", false, 2),
    ] {
        let mut t = Terminal::new(40, 6, 100);
        t.feed("Zażółć gęślą jaźń\r\nzażółć GĘŚLĄ JAŹŃ\r\n".as_bytes());
        assert_eq!(
            find_text(t.screen(), needle, case_sensitive, 100).len(),
            count,
            "{name}"
        );
    }
}

#[test]
fn find_across_wrapped_rows() {
    let mut t = Terminal::new(10, 4, 100);
    t.feed(b"0123456789abcdef\r\n");
    let found = find_text(t.screen(), "89ab", true, 10);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].start, CellPos::new(0, 8));
    assert_eq!(found[0].end, CellPos::new(1, 2));
    // Two lines of text are never one match.
    t.feed(b"end\r\nstart\r\n");
    assert_eq!(find_text(t.screen(), "endstart", true, 10).len(), 0);
}

#[test]
fn find_limit_and_empty() {
    let mut t = Terminal::new(80, 4, 100);
    t.feed(b"aaaaaaaaaa\r\n");
    assert_eq!(find_text(t.screen(), "a", true, 3).len(), 3);
    // Not overlapping.
    assert_eq!(find_text(t.screen(), "aa", true, 100).len(), 5);
    assert_eq!(find_text(t.screen(), "", true, 100).len(), 0);
    assert_eq!(find_text(t.screen(), "a", true, 0).len(), 0);
}

#[test]
fn clear_keeps_prompt_row() {
    let mut t = Terminal::new(20, 5, 100);
    for i in 0..8 {
        t.feed(format!("out {i}\r\n").as_bytes());
    }
    t.feed(b"$ ls -l");
    assert!(t.screen().history_size() > 0);
    let column = t.screen().cursor_column();
    t.screen_mut().clear_dirty();
    t.screen_mut().clear_keeping_cursor_line();
    let s = t.screen();
    assert_eq!(s.history_size(), 0);
    assert_eq!(rows_of(s), ["$ ls -l"]);
    assert_eq!(s.cursor_row(), 0);
    assert_eq!(s.cursor_column(), column);
    assert!(s.is_row_dirty(0) && s.is_row_dirty(4));
    // Typing goes on where it was.
    t.feed(b"a\r\nnext");
    assert_eq!(rows_of(t.screen()), ["$ ls -la", "next"]);
    // At the top already: only the scrollback and the rows under the cursor.
    t.feed(b"\x1b[H");
    t.screen_mut().clear_keeping_cursor_line();
    assert_eq!(rows_of(t.screen()), ["$ ls -la"]);
}

#[test]
fn clear_on_alternate_screen() {
    let mut t = Terminal::new(20, 4, 100);
    for _ in 0..8 {
        t.feed(b"history\r\n");
    }
    t.feed(b"\x1b[?1049h\x1b[Hfull screen");
    t.screen_mut().clear_keeping_cursor_line();
    // The program's screen stays; the main screen's scrollback is gone once back.
    assert_eq!(rows_of(t.screen()), ["full screen"]);
    t.feed(b"\x1b[?1049l");
    assert_eq!(t.screen().history_size(), 0);
}

/// (name, text, matched, kind, target, line, column)
type LinkRow = (
    &'static str,
    &'static str,
    &'static str,
    LinkKind,
    &'static str,
    u32,
    u32,
);

const LINKS: &[LinkRow] = &[
    (
        "https",
        "see https://example.com/a?b=1&c=ż#x now",
        "https://example.com/a?b=1&c=ż#x",
        LinkKind::Url,
        "https://example.com/a?b=1&c=ż#x",
        0,
        0,
    ),
    (
        "http upper",
        "HTTP://example.com",
        "HTTP://example.com",
        LinkKind::Url,
        "HTTP://example.com",
        0,
        0,
    ),
    (
        "file url",
        "open file:///home/me/x.txt",
        "file:///home/me/x.txt",
        LinkKind::Url,
        "file:///home/me/x.txt",
        0,
        0,
    ),
    (
        "in angle brackets",
        "<https://example.com/x>",
        "https://example.com/x",
        LinkKind::Url,
        "https://example.com/x",
        0,
        0,
    ),
    (
        "gcc",
        "src/main.cpp:12:5: error: expected ';'",
        "src/main.cpp:12:5",
        LinkKind::Path,
        "src/main.cpp",
        12,
        5,
    ),
    (
        "grep -n",
        "src/a.h:7:#include <x>",
        "src/a.h:7",
        LinkKind::Path,
        "src/a.h",
        7,
        0,
    ),
    (
        "rust arrow",
        "  --> src/main.rs:10:5",
        "src/main.rs:10:5",
        LinkKind::Path,
        "src/main.rs",
        10,
        5,
    ),
    (
        "typescript",
        "src/app.ts(10,5): error TS2322",
        "src/app.ts(10,5)",
        LinkKind::Path,
        "src/app.ts",
        10,
        5,
    ),
    (
        "msvc spaced",
        "x.cpp(3, 14): warning",
        "x.cpp(3, 14)",
        LinkKind::Path,
        "x.cpp",
        3,
        14,
    ),
    (
        "paren line",
        "main.c(42) : error",
        "main.c(42)",
        LinkKind::Path,
        "main.c",
        42,
        0,
    ),
    (
        "python",
        "  File \"tools/run.py\", line 12, in main",
        "tools/run.py\", line 12",
        LinkKind::Path,
        "tools/run.py",
        12,
        0,
    ),
    (
        "absolute",
        "wrote /tmp/out.log",
        "/tmp/out.log",
        LinkKind::Path,
        "/tmp/out.log",
        0,
        0,
    ),
    (
        "home",
        "cat ~/notes/todo.md",
        "~/notes/todo.md",
        LinkKind::Path,
        "~/notes/todo.md",
        0,
        0,
    ),
    (
        "dot slash",
        "run ./build/app now",
        "./build/app",
        LinkKind::Path,
        "./build/app",
        0,
        0,
    ),
    (
        "parent",
        "../lib/x.js:3",
        "../lib/x.js:3",
        LinkKind::Path,
        "../lib/x.js",
        3,
        0,
    ),
    (
        "sentence end",
        "See README.md.",
        "README.md",
        LinkKind::Path,
        "README.md",
        0,
        0,
    ),
    (
        "quoted",
        "'docs/CODE.md'",
        "docs/CODE.md",
        LinkKind::Path,
        "docs/CODE.md",
        0,
        0,
    ),
    (
        "polish name",
        "notatki/zażółć.md:2",
        "notatki/zażółć.md:2",
        LinkKind::Path,
        "notatki/zażółć.md",
        2,
        0,
    ),
    (
        "diff name",
        "+++ b/src/x.h",
        "b/src/x.h",
        LinkKind::Path,
        "b/src/x.h",
        0,
        0,
    ),
    (
        "scoped package",
        "node_modules/@types/node/index.d.ts",
        "node_modules/@types/node/index.d.ts",
        LinkKind::Path,
        "node_modules/@types/node/index.d.ts",
        0,
        0,
    ),
    (
        "colon not a line",
        "x.py:abc",
        "x.py",
        LinkKind::Path,
        "x.py",
        0,
        0,
    ),
    ("line zero", "x.py:0", "x.py", LinkKind::Path, "x.py", 0, 0),
];

#[test]
fn links() {
    for &(name, text, matched, kind, target, line, column) in LINKS {
        let found = find_links(text);
        assert!(!found.is_empty(), "{name}");
        let link = &found[0];
        assert_eq!(link_text(text, link), matched, "{name}");
        assert_eq!(link.kind, kind, "{name}");
        assert_eq!(link.target, target, "{name}");
        assert_eq!(link.line, line, "{name}");
        assert_eq!(link.column, column, "{name}");
    }
}

#[test]
fn url_punctuation() {
    for (name, text, url) in [
        (
            "full stop",
            "Go to https://example.com.",
            "https://example.com",
        ),
        ("comma", "https://a.pl/x, then", "https://a.pl/x"),
        ("question", "Is it https://a.pl/x?", "https://a.pl/x"),
        ("in parentheses", "(see https://a.pl/x)", "https://a.pl/x"),
        (
            "own parentheses",
            "https://en.wikipedia.org/wiki/Rust_(language)",
            "https://en.wikipedia.org/wiki/Rust_(language)",
        ),
        ("markdown", "[x](https://a.pl/y)", "https://a.pl/y"),
        ("quotes", "\"https://a.pl/q\"", "https://a.pl/q"),
        ("backtick", "`https://a.pl/q`", "https://a.pl/q"),
        ("bracketed", "[https://a.pl/q]", "https://a.pl/q"),
    ] {
        let found = find_links(text);
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].kind, LinkKind::Url, "{name}");
        assert_eq!(found[0].target, url, "{name}");
    }
}

#[test]
fn no_links() {
    for (name, text) in [
        ("words", "zażółć gęślą jaźń and more"),
        ("version", "version 3.14.2 and 1.5"),
        ("scheme only", "https:// nothing"),
        ("slashes", "a // b / c ... ."),
        ("home alone", "cd ~/ and ~"),
        ("mid-word scheme", "xhttps://a.pl"),
        ("empty", ""),
        ("long extension", "name.verylongextension1"),
    ] {
        let found = find_links(text);
        assert!(
            found.is_empty(),
            "{name}: {:?}",
            found.first().map(|l| link_text(text, l))
        );
    }
}

#[test]
fn link_at_index() {
    let text = "a.cpp:1 and https://x.pl";
    let links = find_links(text);
    assert_eq!(links.len(), 2);
    assert_eq!(link_at(&links, 0), Some(0));
    assert_eq!(link_at(&links, 6), Some(0));
    assert_eq!(link_at(&links, 7), None);
    assert_eq!(link_at(&links, 12), Some(1));
    assert_eq!(link_at(&links, text.len()), None);
}

#[test]
fn resolve_paths() {
    let root = std::env::temp_dir().join(format!("brulion-term-resolve-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let touch = |p: &Path| {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    };
    touch(&root.join("project/src/main.cpp"));
    touch(&root.join("home/notatki/zażółć.md"));
    std::fs::create_dir_all(root.join("project/folder")).unwrap();
    let root = root.to_str().unwrap().to_owned();
    let project = format!("{root}/project");
    let home = format!("{root}/home");
    let is_file = |p: &str| Path::new(p).is_file();
    let resolve = |path: &str, wd: &str, home: &str| resolve_path(path, wd, home, &is_file);
    let main = format!("{project}/src/main.cpp");
    assert_eq!(resolve("src/main.cpp", &project, &home), main);
    assert_eq!(resolve("./src/../src/main.cpp", &project, &home), main);
    assert_eq!(resolve(&main, "", &home), main);
    assert_eq!(
        resolve("~/notatki/zażółć.md", &project, &home),
        format!("{home}/notatki/zażółć.md")
    );
    assert_eq!(resolve("a/src/main.cpp", &project, &home), main);
    assert_eq!(resolve("b/src/main.cpp", &project, &home), main);
    // Nothing there, a folder, no working directory, a URL.
    assert_eq!(resolve("src/other.cpp", &project, &home), "");
    assert_eq!(resolve("folder", &project, &home), "");
    assert_eq!(resolve("src/main.cpp", "", &home), "");
    assert_eq!(resolve("src/main.cpp", "relative/dir", &home), "");
    assert_eq!(resolve("~/notatki/zażółć.md", &project, ""), "");
    assert_eq!(resolve("file:///etc/passwd", &project, &home), "");
    assert_eq!(resolve("", &project, &home), "");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hostile_line_stays_cheap() {
    // A line of 1000 columns full of path-like and URL-like noise: found in one pass, bounded.
    let text = "a/b. https://(((( x.y:9:".repeat(200);
    let timer = Instant::now();
    let found = find_links(&text);
    assert!(!found.is_empty());
    assert!(found.len() <= text.len());
    assert!(
        timer.elapsed().as_millis() < 2000 * 10,
        "find_links took too long"
    );
    for link in &found {
        assert!(link.length > 0 && link.start + link.length <= text.len());
    }
}
