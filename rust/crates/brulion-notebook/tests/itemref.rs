//! `tst_notebook_itemref`: "Dom.md#L12@3f9a01bc", "Dom.md#^abc123", "^abc123" and "((abc123))" are
//! formatted and parsed; malformed ones are refused; `resolve` finds a line again after lines
//! were inserted above it, refuses one whose text changed and prefers the nearest of identical
//! lines.

use brulion_markdown::VaultConfig;
use brulion_notebook::{
    ItemRef, ResolvedStatus, format_block_ref, format_line_ref, format_ref, line_hash,
    looks_like_item_ref, parse_item_ref, resolve,
};
use jiff::tz::TimeZone;

fn resolve_in(content: &str, r: &ItemRef) -> brulion_notebook::ResolvedLine {
    resolve(content, r, &VaultConfig::default(), &TimeZone::UTC)
}

fn line_ref(page: &str, line: usize, hash: &str) -> ItemRef {
    ItemRef {
        page: page.into(),
        line: Some(line),
        line_hash: hash.into(),
        block_id: String::new(),
    }
}

fn block(page: &str, id: &str) -> ItemRef {
    ItemRef {
        page: page.into(),
        line: None,
        line_hash: String::new(),
        block_id: id.into(),
    }
}

#[test]
fn parse() {
    let long = "a".repeat(10000);
    // (name, text, valid, page, line (0-based), hash, block id)
    type Row<'a> = (
        &'a str,
        &'a str,
        bool,
        &'a str,
        Option<usize>,
        &'a str,
        &'a str,
    );
    let rows: Vec<Row> = vec![
        (
            "line and hash",
            "Projekty/Dom.md#L12@3f9a01bc",
            true,
            "Projekty/Dom.md",
            Some(11),
            "3f9a01bc",
            "",
        ),
        ("line only", "Dom.md#L1", true, "Dom.md", Some(0), "", ""),
        (
            "Polish path",
            "Zwierzęta/Żółw.md#L3@00ff00aa",
            true,
            "Zwierzęta/Żółw.md",
            Some(2),
            "00ff00aa",
            "",
        ),
        (
            "page block",
            "Dom.md#^abc123",
            true,
            "Dom.md",
            None,
            "",
            "abc123",
        ),
        ("page name block", "Dom#^abc", true, "Dom", None, "", "abc"),
        ("caret id", "^abc123", true, "", None, "", "abc123"),
        ("block ref", "((abc123))", true, "", None, "", "abc123"),
        (
            "logseq uuid",
            "((6512bd43-d9ca-4f7a-8c2e-1a2b3c4d5e6f))",
            true,
            "",
            None,
            "",
            "6512bd43-d9ca-4f7a-8c2e-1a2b3c4d5e6f",
        ),
        (
            "plain page",
            "Projekty/Dom",
            true,
            "Projekty/Dom",
            None,
            "",
            "",
        ),
        (
            "hash in a name",
            "C# notatki",
            true,
            "C# notatki",
            None,
            "",
            "",
        ),
        (
            "spaces trimmed",
            "  Dom.md#L2  ",
            true,
            "Dom.md",
            Some(1),
            "",
            "",
        ),
        ("no line number", "Dom.md#L", false, "", None, "", ""),
        ("line zero", "Dom.md#L0", false, "", None, "", ""),
        ("negative line", "Dom.md#L-1", false, "", None, "", ""),
        ("plus sign", "Dom.md#L+1", false, "", None, "", ""),
        ("bad hash", "Dom.md#L1@zz", false, "", None, "", ""),
        (
            "upper-case hash",
            "Dom.md#L1@3F9A01BC",
            false,
            "",
            None,
            "",
            "",
        ),
        ("no page", "#L4", false, "", None, "", ""),
        ("bad id", "^ab c", false, "", None, "", ""),
        ("empty ref", "(())", false, "", None, "", ""),
        ("NUL", "Dom.md\0#L1", false, "", None, "", ""),
        ("too long", long.as_str(), false, "", None, "", ""),
        ("empty", "   ", false, "", None, "", ""),
    ];
    for (name, text, valid, page, line, hash, block_id) in rows {
        let r = parse_item_ref(text);
        assert_eq!(r.is_some(), valid, "{name}");
        let Some(r) = r else { continue };
        assert_eq!(r.page, page, "{name}");
        assert_eq!(r.line, line, "{name}");
        assert_eq!(r.line_hash, hash, "{name}");
        assert_eq!(r.block_id, block_id, "{name}");
        // Round trip through the formatter (blocks without a page as "^id").
        assert_eq!(parse_item_ref(&format_ref(&r)), Some(r), "{name}");
    }
}

#[test]
fn format() {
    assert_eq!(
        line_hash("- [ ] Kupić mleko"),
        line_hash("- [ ] Kupić mleko")
    );
    assert_eq!(line_hash("a").len(), 8);
    assert_ne!(line_hash("a"), line_hash("b"));
    assert_eq!(
        format_line_ref("Dom.md", 0, "x"),
        format!("Dom.md#L1@{}", line_hash("x"))
    );
    assert_eq!(format_block_ref("Dom.md", "abc"), "Dom.md#^abc");
    assert_eq!(format_block_ref("", "abc"), "^abc");
    assert!(looks_like_item_ref("Dom.md#L3"));
    assert!(looks_like_item_ref("((x1))"));
    assert!(!looks_like_item_ref("C# notatki"));
    assert!(!looks_like_item_ref("Dom"));
}

#[test]
fn resolve_lines() {
    let content = "- [ ] a\n- [ ] b\n- [ ] c\n";
    let r = line_ref("x.md", 1, &line_hash("- [ ] b"));
    // Unchanged.
    let found = resolve_in(content, &r);
    assert_eq!(found.status, ResolvedStatus::Ok);
    assert_eq!(found.line, Some(1));
    // Two lines inserted above: moved.
    let found = resolve_in(&format!("# Nowe\n\n{content}"), &r);
    assert_eq!(found.status, ResolvedStatus::Moved);
    assert_eq!(found.line, Some(3));
    // The text changed: stale.
    let found = resolve_in("- [ ] a\n- [x] b ✅ 2026-10-14\n- [ ] c\n", &r);
    assert_eq!(found.status, ResolvedStatus::Stale);
    // Gone with the note shorter: stale too.
    assert_eq!(resolve_in("- [ ] a\n", &r).status, ResolvedStatus::Stale);
    // Identical lines: the nearest wins.
    let dup = line_ref("x.md", 3, &line_hash("- [ ] zakupy"));
    let found = resolve_in("- [ ] zakupy\nx\nx\ny\n- [ ] zakupy\n", &dup);
    assert_eq!(found.status, ResolvedStatus::Moved);
    assert_eq!(found.line, Some(4));
    // Far away (beyond 50 lines): stale, never a guess.
    let far = format!("{}- [ ] daleko\n", "- wiersz\n".repeat(80));
    assert_eq!(
        resolve_in(&far, &line_ref("x.md", 0, &line_hash("- [ ] daleko"))).status,
        ResolvedStatus::Stale
    );
    // CRLF: the line text is without its terminator.
    assert_eq!(
        resolve_in("- a\r\n- [ ] b\r\n", &r).status,
        ResolvedStatus::Ok
    );
    // Without a hash: the line as it is; out of range: not found.
    assert_eq!(
        resolve_in(content, &line_ref("x.md", 2, "")).status,
        ResolvedStatus::Ok
    );
    assert_eq!(
        resolve_in(content, &line_ref("x.md", 3, "")).status,
        ResolvedStatus::NotFound
    );
}

#[test]
fn resolve_blocks() {
    let content =
        "- a\n- b ^abc123\n  - dziecko\n- c\n  id:: 6512bd43-d9ca-4f7a-8c2e-1a2b3c4d5e6f\n";
    let found = resolve_in(content, &block("", "abc123"));
    assert_eq!(found.status, ResolvedStatus::Ok);
    assert_eq!(found.line, Some(1));
    let found = resolve_in(content, &block("", "6512bd43-d9ca-4f7a-8c2e-1a2b3c4d5e6f"));
    assert_eq!(found.line, Some(3));
    assert_eq!(
        resolve_in(content, &block("", "brak")).status,
        ResolvedStatus::NotFound
    );
}
