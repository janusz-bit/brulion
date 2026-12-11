//! Integration tests verifying the UTF-16 code-unit JSON-RPC text-position contract across
//! `brulion-app-shell` (`editor.command` `splitBlock`, `editor.inputRule`, `spell.check`,
//! `encryption.encryptInline`, `encryption.status`, `templates.insert`, and `vim.feed`).

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorInputRuleResult, EditorStateResult, EncryptionEncryptInlineResult,
    EncryptionStatusResult, PlatformKind, ShellConfig, SpellCheckResult, TemplatesInsertResult,
    UiLanguage, VimFeedResult,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn make_shell(files: &[(&str, &str)]) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    for (rel, content) in files {
        let full = format!("/vault/{rel}");
        if let Some((parent, _)) = full.rsplit_once('/') {
            fs.mkdir_p(parent);
        }
        fs.write_file(&full, content.as_bytes(), None);
    }
    let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_900_400_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Web,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    );
    (shell, fs)
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(val)
        .unwrap_or_else(|e| panic!("failed to decode response for {method}: {e}"))
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Simulates JavaScript `str.slice(from, to)` over UTF-16 code units.
fn js_slice(s: &str, from: usize, to: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let clamped_from = from.min(units.len());
    let clamped_to = to.clamp(clamped_from, units.len());
    String::from_utf16(&units[clamped_from..clamped_to])
        .expect("UTF-16 slice must land on valid code-point boundaries")
}

/// Simulates JavaScript `str.slice(0, from) + replacement + str.slice(to)`.
fn js_replace_slice(s: &str, from: usize, to: usize, replacement: &str) -> String {
    let total = utf16_len(s);
    format!(
        "{}{}{}",
        js_slice(s, 0, from),
        replacement,
        js_slice(s, to, total)
    )
}

#[test]
fn split_block_repro_polish_journal_sequence_preserves_every_character() {
    let initial_line = "Wszystko działa lokalnie w WebAssembly bez wysyłania danych na serwer";
    let (mut shell, _) = make_shell(&[("journals/2026-12-10.md", &format!("- {initial_line}\n"))]);

    let opened: EditorStateResult = rpc(
        &mut shell,
        "editor.open",
        json!({ "pageId": "journals/2026-12-10.md" }),
    );
    assert_eq!(opened.blocks.len(), 1);
    let b0 = opened.blocks[0].id.clone();

    // 1. End + Enter on Polish line
    let s1: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "splitBlock", "blockId": b0, "offset": utf16_len(initial_line) }
        }),
    );
    assert_eq!(s1.blocks.len(), 2);
    assert_eq!(s1.blocks[0].text, initial_line);
    assert_eq!(s1.blocks[1].text, "");
    let b1 = s1.blocks[1].id.clone();

    // 2. Type "Zażółć gęślą jaźń — test", Enter
    let line2 = "Zażółć gęślą jaźń — test";
    let _: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "updateBlock", "blockId": b1, "text": line2 }
        }),
    );
    let s2: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "splitBlock", "blockId": b1, "offset": utf16_len(line2) }
        }),
    );
    assert_eq!(s2.blocks.len(), 3);
    assert_eq!(s2.blocks[1].text, line2);
    assert_eq!(s2.blocks[2].text, "");
    let b2 = s2.blocks[2].id.clone();

    // 3. Tab, type "drugi blok ąę", Enter
    let _: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "indentBlock", "blockId": b2 }
        }),
    );
    let line3 = "drugi blok ąę";
    let _: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "updateBlock", "blockId": b2, "text": line3 }
        }),
    );
    let s3: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "splitBlock", "blockId": b2, "offset": utf16_len(line3) }
        }),
    );
    let b3 = s3.blocks[3].id.clone();

    // 4. Type "trzeci"
    let final_state: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "journals/2026-12-10.md",
            "command": { "type": "updateBlock", "blockId": b3, "text": "trzeci" }
        }),
    );
    let texts: Vec<(&str, u32)> = final_state
        .blocks
        .iter()
        .map(|b| (b.text.as_str(), b.indent))
        .collect();
    assert_eq!(
        texts,
        vec![(initial_line, 0), (line2, 0), (line3, 1), ("trzeci", 1),]
    );
}

#[test]
fn split_block_middle_and_em_dash_in_polish_pangram() {
    let text = "Zażółć gęślą jaźń — test";

    // Split in the middle: after "Zażółć gęślą "
    {
        let (mut shell, _) = make_shell(&[("Note.md", &format!("- {text}\n"))]);
        let opened: EditorStateResult =
            rpc(&mut shell, "editor.open", json!({ "pageId": "Note.md" }));
        let split_at = utf16_len("Zażółć gęślą ");
        let res: EditorStateResult = rpc(
            &mut shell,
            "editor.command",
            json!({
                "pageId": "Note.md",
                "command": { "type": "splitBlock", "blockId": opened.blocks[0].id, "offset": split_at }
            }),
        );
        assert_eq!(res.blocks.len(), 2);
        assert_eq!(res.blocks[0].text, "Zażółć gęślą ");
        assert_eq!(res.blocks[1].text, "jaźń — test");
    }

    // Split right after "— " (3-byte UTF-8 / 1-UTF-16 em dash before the split point)
    {
        let (mut shell, _) = make_shell(&[("Note.md", &format!("- {text}\n"))]);
        let opened: EditorStateResult =
            rpc(&mut shell, "editor.open", json!({ "pageId": "Note.md" }));
        let split_at = utf16_len("Zażółć gęślą jaźń — ");
        let res: EditorStateResult = rpc(
            &mut shell,
            "editor.command",
            json!({
                "pageId": "Note.md",
                "command": { "type": "splitBlock", "blockId": opened.blocks[0].id, "offset": split_at }
            }),
        );
        assert_eq!(res.blocks.len(), 2);
        assert_eq!(res.blocks[0].text, "Zażółć gęślą jaźń — ");
        assert_eq!(res.blocks[1].text, "test");
    }

    // Split right before the em dash '—'
    {
        let (mut shell, _) = make_shell(&[("Note.md", &format!("- {text}\n"))]);
        let opened: EditorStateResult =
            rpc(&mut shell, "editor.open", json!({ "pageId": "Note.md" }));
        let split_at = utf16_len("Zażółć gęślą jaźń ");
        let res: EditorStateResult = rpc(
            &mut shell,
            "editor.command",
            json!({
                "pageId": "Note.md",
                "command": { "type": "splitBlock", "blockId": opened.blocks[0].id, "offset": split_at }
            }),
        );
        assert_eq!(res.blocks.len(), 2);
        assert_eq!(res.blocks[0].text, "Zażółć gęślą jaźń ");
        assert_eq!(res.blocks[1].text, "— test");
    }

    // Split at the very end
    {
        let (mut shell, _) = make_shell(&[("Note.md", &format!("- {text}\n"))]);
        let opened: EditorStateResult =
            rpc(&mut shell, "editor.open", json!({ "pageId": "Note.md" }));
        let res: EditorStateResult = rpc(
            &mut shell,
            "editor.command",
            json!({
                "pageId": "Note.md",
                "command": { "type": "splitBlock", "blockId": opened.blocks[0].id, "offset": utf16_len(text) }
            }),
        );
        assert_eq!(res.blocks.len(), 2);
        assert_eq!(res.blocks[0].text, text);
        assert_eq!(res.blocks[1].text, "");
    }
}

#[test]
fn split_block_handles_emoji_surrogate_pair_mid_surrogate_and_out_of_range() {
    // "a😀b" -> UTF-16 positions: 0='a', 1..3='😀', 3='b', 4=end
    let cases = [
        (1usize, "a", "😀b"),
        (2usize, "a", "😀b"), // mid-surrogate snaps safely to start of '😀'
        (3usize, "a😀", "b"),
        (4usize, "a😀b", ""),
        (999usize, "a😀b", ""), // out-of-range clamps safely to end
    ];

    for (offset, expected_first, expected_second) in cases {
        let (mut shell, _) = make_shell(&[("Emoji.md", "- a😀b\n")]);
        let opened: EditorStateResult =
            rpc(&mut shell, "editor.open", json!({ "pageId": "Emoji.md" }));
        let res: EditorStateResult = rpc(
            &mut shell,
            "editor.command",
            json!({
                "pageId": "Emoji.md",
                "command": { "type": "splitBlock", "blockId": opened.blocks[0].id, "offset": offset }
            }),
        );
        assert_eq!(res.blocks.len(), 2, "offset={offset}");
        assert_eq!(res.blocks[0].text, expected_first, "offset={offset}");
        assert_eq!(res.blocks[1].text, expected_second, "offset={offset}");
    }
}

#[test]
fn split_block_task_block_uses_utf16_offset_after_task_marker() {
    let (mut shell, _) = make_shell(&[("Tasks.md", "- [ ] zadanie ąę\n")]);
    let opened: EditorStateResult = rpc(&mut shell, "editor.open", json!({ "pageId": "Tasks.md" }));
    assert_eq!(opened.blocks.len(), 1);
    assert_eq!(opened.blocks[0].is_task, Some(true));
    assert_eq!(opened.blocks[0].text, "zadanie ąę");

    let offset_after_a_ogonek = utf16_len("zadanie ą");
    assert_eq!(offset_after_a_ogonek, 9);

    let res: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Tasks.md",
            "command": {
                "type": "splitBlock",
                "blockId": opened.blocks[0].id,
                "offset": offset_after_a_ogonek
            }
        }),
    );
    assert_eq!(res.blocks.len(), 2);
    assert_eq!(res.blocks[0].is_task, Some(true));
    assert_eq!(res.blocks[0].text, "zadanie ą");
    assert_eq!(res.blocks[1].is_task, Some(true));
    assert_eq!(res.blocks[1].text, "ę");
    assert_eq!(res.source, "- [ ] zadanie ą\n- [ ] ę\n");
}

#[test]
fn editor_input_rule_converts_cursor_and_span_to_utf16_after_polish_and_emoji() {
    let (mut shell, _) = make_shell(&[]);

    // Polish diacritics before "->"
    let text = "Żółw ->";
    let hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({
            "text": text,
            "cursor": utf16_len(text),
            "typed": 1,
            "sourceMode": false
        }),
    );
    assert!(hit.matched);
    assert_eq!(hit.from, utf16_len("Żółw "));
    assert_eq!(hit.to, utf16_len(text));
    assert_eq!(hit.replace, "→");
    assert_eq!(
        js_replace_slice(text, hit.from, hit.to, &hit.replace),
        "Żółw →"
    );

    // Emoji surrogate pair before "->"
    let emoji_text = "a😀 ->";
    let emoji_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({
            "text": emoji_text,
            "cursor": utf16_len(emoji_text),
            "typed": 1,
            "sourceMode": false
        }),
    );
    assert!(emoji_hit.matched);
    assert_eq!(emoji_hit.from, 4);
    assert_eq!(emoji_hit.to, 6);
    assert_eq!(
        js_replace_slice(emoji_text, emoji_hit.from, emoji_hit.to, &emoji_hit.replace),
        "a😀 →"
    );

    // Source mode code-span protection after Polish text
    let protected_text = "Żółć `->";
    let protected: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({
            "text": protected_text,
            "cursor": utf16_len(protected_text),
            "typed": 1,
            "sourceMode": true
        }),
    );
    assert!(!protected.matched);

    // Mid-surrogate and out-of-range cursors never panic
    let mid_surrogate: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({
            "text": "a😀->",
            "cursor": 2,
            "typed": 1,
            "sourceMode": false
        }),
    );
    assert!(!mid_surrogate.matched);

    let out_of_range: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({
            "text": text,
            "cursor": 999,
            "typed": 1,
            "sourceMode": false
        }),
    );
    assert!(out_of_range.matched);
    assert_eq!(
        js_replace_slice(
            text,
            out_of_range.from,
            out_of_range.to,
            &out_of_range.replace
        ),
        "Żółw →"
    );
}

#[test]
fn spell_check_returns_utf16_ranges_after_polish_and_emoji() {
    let dict_dir = std::env::temp_dir().join(format!(
        "brulion-app-shell-utf16-spell-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dict_dir);
    std::fs::create_dir_all(&dict_dir).expect("create temp Hunspell dictionary dir");
    std::fs::write(
        dict_dir.join("pl_PL.aff"),
        "SET UTF-8\nTRY aąbcćdeęfghijklłmnńoópqrsśtuvwxyzźż\n",
    )
    .expect("write pl_PL.aff");
    std::fs::write(dict_dir.join("pl_PL.dic"), "2\nzażółć\nbłąd\n").expect("write pl_PL.dic");

    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dict_dir.clone());

    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let dt = jiff::civil::date(2026, 12, 10).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_796_900_400_000));
    let mut shell = AppShell::new(
        Arc::new(fs),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some("/vault".to_string()),
            spell_dictionary_dirs: vec![dict_dir.to_string_lossy().into_owned()],
            ..ShellConfig::default()
        },
    );

    let single = "zażółć bląd";
    let res: SpellCheckResult = rpc(
        &mut shell,
        "spell.check",
        json!({ "text": single, "languages": ["pl"] }),
    );
    assert_eq!(res.marks.len(), 1);
    let mark = &res.marks[0];
    assert_eq!(mark.word, "bląd");
    assert_eq!(mark.from, utf16_len("zażółć "));
    assert_eq!(mark.to, utf16_len(single));
    assert_eq!(js_slice(single, mark.from, mark.to), "bląd");

    let multi = "zażółć\n😀 bląd";
    let multi_res: SpellCheckResult = rpc(
        &mut shell,
        "spell.check",
        json!({ "text": multi, "languages": ["pl"] }),
    );
    assert_eq!(multi_res.marks.len(), 1);
    let multi_mark = &multi_res.marks[0];
    assert_eq!(multi_mark.word, "bląd");
    assert_eq!(multi_mark.from, utf16_len("zażółć\n😀 "));
    assert_eq!(multi_mark.to, utf16_len(multi));
    assert_eq!(js_slice(multi, multi_mark.from, multi_mark.to), "bląd");
}

#[test]
fn inline_encryption_uses_utf16_start_and_end_for_polish_and_emoji() {
    let original = "Zażółć 😀 tajne hasło koniec\n";
    let (mut shell, _) = make_shell(&[("Sekret.md", original)]);

    let start = utf16_len("Zażółć 😀 ");
    let end = start + utf16_len("tajne hasło");

    let enc: EncryptionEncryptInlineResult = rpc(
        &mut shell,
        "encryption.encryptInline",
        json!({
            "pageId": "Sekret.md",
            "text": "tajne hasło",
            "password": "haslo-testowe",
            "hint": "klucz",
            "hidden": true,
            "start": start,
            "end": end
        }),
    );
    assert!(enc.ok);
    let expected_content = format!("Zażółć 😀 {} koniec\n", enc.fragment);
    assert_eq!(enc.page.content, expected_content);

    let status: EncryptionStatusResult = rpc(
        &mut shell,
        "encryption.status",
        json!({ "pageId": "Sekret.md" }),
    );
    assert_eq!(status.inline_spans.len(), 1);
    let span = &status.inline_spans[0];
    assert_eq!(span.start, start);
    assert_eq!(span.end, start + utf16_len(&enc.fragment));
    assert_eq!(
        js_slice(&enc.page.content, span.start, span.end),
        enc.fragment
    );
}

#[test]
fn templates_insert_returns_utf16_cursor_offset_after_polish_and_emoji() {
    let (mut shell, _) = make_shell(&[("Templates/Notatka.md", "# Zażółć 😀\n\n{{cursor}}treść")]);

    let res: TemplatesInsertResult = rpc(
        &mut shell,
        "templates.insert",
        json!({ "templatePath": "Templates/Notatka.md", "title": "Test" }),
    );
    assert_eq!(res.expanded, "# Zażółć 😀\n\ntreść");
    let expected_cursor = utf16_len("# Zażółć 😀\n\n");
    assert_eq!(res.cursor_offset, Some(expected_cursor));
    assert_eq!(
        js_slice(&res.expanded, 0, res.cursor_offset.unwrap()),
        "# Zażółć 😀\n\n"
    );
}

#[test]
fn vim_feed_keeps_single_utf16_conversion_with_polish_and_emoji() {
    let (mut shell, _) = make_shell(&[]);

    // Moving right with 'l' from start of "Zaż😀x" advances in UTF-16 code units without double conversion.
    let step1: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": "Zaż😀x",
            "line": 0,
            "column": 2,
            "mode": "normal",
            "key": "l"
        }),
    );
    assert_eq!(step1.line, 0);
    assert_eq!(step1.column, 3); // 'Z'=0, 'a'=1, 'ż'=2, '😀'=3..5

    let step2: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": "Zaż😀x",
            "line": 0,
            "column": 3,
            "mode": "normal",
            "key": "l"
        }),
    );
    assert_eq!(step2.column, 5); // past 2-unit surrogate pair onto 'x'

    // Mid-surrogate column (4, inside '😀') snaps safely to start of '😀' (column 3), then 'l' moves to 'x' (5).
    let mid: VimFeedResult = rpc(
        &mut shell,
        "vim.feed",
        json!({
            "text": "Zaż😀x",
            "line": 0,
            "column": 4,
            "mode": "normal",
            "key": "l"
        }),
    );
    assert_eq!(mid.column, 5);
}
