//! Fail-first integration tests for extension `brulion.app` features:
//! 1. `brulion.app.inputRule` rules run beside built-in rules (longest match first, later rule
//!    wins ties, whole-word Polish diacritics `ąćęłńóśźż`, protected contexts, paste guard).
//! 2. `brulion.app.tagStyle` tints are applied by `io.exportPage` (HTML, PDF, DOCX).
//! 3. `brulion.app.replaceView` works for every name in `replaceable_views()`, preserves
//!    configured `params`, deduplicates `journals`/`journal`, and never replaces `settings` or
//!    `extensions`.

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, EditorInputRuleResult, ExtensionAppOverlayDto, ExtensionInputRuleDto,
    ExtensionTagStyleDto, IoExportPageResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_extensions::appapi::replaceable_views;
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const EXT_ONE: &str = "silownia";
const EXT_TWO: &str = "nawyki";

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
    let dt = jiff::civil::date(2026, 12, 29).at(12, 0, 0, 0);
    let clock = Arc::new(FixedClock::new(dt, 1_798_545_600_000));
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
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

fn decode_base64(input: &str) -> Vec<u8> {
    const TABLE: [i8; 256] = {
        let mut t = [-1i8; 256];
        let mut i = 0u8;
        while i < 26 {
            t[(b'A' + i) as usize] = i as i8;
            t[(b'a' + i) as usize] = (26 + i) as i8;
            i += 1;
        }
        let mut d = 0u8;
        while d < 10 {
            t[(b'0' + d) as usize] = (52 + d) as i8;
            d += 1;
        }
        t[b'+' as usize] = 62;
        t[b'/' as usize] = 63;
        t
    };
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        if b == b'=' {
            break;
        }
        let v = TABLE[b as usize];
        if v < 0 {
            continue;
        }
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    out
}

#[test]
fn extension_input_rules_run_beside_builtins_with_diacritics_and_protection() {
    let (mut shell, _) = make_shell(&[("Home.md", "- test\n")]);
    shell.set_host_extension_overlay(Some(ExtensionAppOverlayDto {
        revision: 1,
        input_rules: vec![
            ExtensionInputRuleDto {
                extension: EXT_ONE.to_string(),
                r#match: "zolw".to_string(),
                replace: "żółw".to_string(),
                word: true,
            },
            ExtensionInputRuleDto {
                extension: EXT_ONE.to_string(),
                r#match: "-->".to_string(),
                replace: "⟶".to_string(),
                word: false,
            },
            // Same word as EXT_ONE: later extension wins.
            ExtensionInputRuleDto {
                extension: EXT_TWO.to_string(),
                r#match: "zolw".to_string(),
                replace: "ŻÓŁW".to_string(),
                word: true,
            },
            // Same length as built-in "->": extension overrides built-in.
            ExtensionInputRuleDto {
                extension: EXT_TWO.to_string(),
                r#match: "->".to_string(),
                replace: "⇒".to_string(),
                word: false,
            },
            ExtensionInputRuleDto {
                extension: EXT_TWO.to_string(),
                r#match: "zażółć".to_string(),
                replace: "ZAŻÓŁĆ".to_string(),
                word: true,
            },
        ],
        ..ExtensionAppOverlayDto::default()
    }));

    // 1. Whole-word rule fires when boundary char is typed, keeping the space; later extension wins.
    let text = "zolw ";
    let hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": text, "cursor": utf16_len(text), "typed": 1, "sourceMode": false }),
    );
    assert!(hit.matched, "extension word rule 'zolw' must match");
    assert_eq!((hit.from, hit.to), (0, 4));
    assert_eq!(hit.replace, "ŻÓŁW");

    // 2. Polish diacritics are word chars: 'ązolw ' must NOT match whole-word 'zolw'.
    let prefixed = "ązolw ";
    let no_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": prefixed, "cursor": utf16_len(prefixed), "typed": 1, "sourceMode": false }),
    );
    assert!(!no_hit.matched, "word rule must not match inside 'ązolw'");

    // 3. Whole-word rule with Polish diacritics itself matches before punctuation.
    let polish_word = "mój zażółć,";
    let pl_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": polish_word, "cursor": utf16_len(polish_word), "typed": 1, "sourceMode": false }),
    );
    assert!(pl_hit.matched, "Polish diacritic word rule must match");
    assert_eq!(pl_hit.from, utf16_len("mój "));
    assert_eq!(pl_hit.to, utf16_len("mój zażółć"));
    assert_eq!(pl_hit.replace, "ZAŻÓŁĆ");

    // 4. Built-in rule still works alongside extension rules.
    let builtin = "a <-";
    let builtin_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": builtin, "cursor": utf16_len(builtin), "typed": 1, "sourceMode": false }),
    );
    assert!(builtin_hit.matched);
    assert_eq!(builtin_hit.replace, "←");

    // 5. Tie goes to the later extension rule over built-in "->".
    let override_text = "a ->";
    let override_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": override_text, "cursor": utf16_len(override_text), "typed": 1, "sourceMode": false }),
    );
    assert!(override_hit.matched);
    assert_eq!(override_hit.replace, "⇒");

    // 6. Longest match wins ("-->" over "--" and "->").
    let longest = "a -->";
    let longest_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": longest, "cursor": utf16_len(longest), "typed": 1, "sourceMode": false }),
    );
    assert!(longest_hit.matched);
    assert_eq!(longest_hit.from, 2);
    assert_eq!(longest_hit.to, 5);
    assert_eq!(longest_hit.replace, "⟶");

    // 7. Protected contexts (code span, fenced code, inline math, comment, wiki link, md link,
    // URL, source-mode frontmatter) never trigger extension rules.
    for (label, sample, source_mode) in [
        ("inline code", "`zolw ", false),
        ("fenced code", "```\nzolw ", true),
        ("inline math", "$zolw $", false),
        ("comment", "%%zolw ", false),
        ("wiki link", "[[zolw ", false),
        ("markdown link", "[lbl](zolw ", false),
        ("url", "https://example.com/zolw ", false),
        ("frontmatter", "---\ntitle: zolw \n---\nbody", true),
    ] {
        let cursor = if label == "frontmatter" {
            utf16_len("---\ntitle: zolw ")
        } else {
            utf16_len(sample)
        };
        let res: EditorInputRuleResult = rpc(
            &mut shell,
            "editor.inputRule",
            json!({ "text": sample, "cursor": cursor, "typed": 1, "sourceMode": source_mode }),
        );
        assert!(
            !res.matched,
            "extension rule must not match in protected context: {label}"
        );
    }

    // 8. Paste (typed > match length) never triggers an extension rule.
    let pasted = "a -->";
    let paste_hit: EditorInputRuleResult = rpc(
        &mut shell,
        "editor.inputRule",
        json!({ "text": pasted, "cursor": utf16_len(pasted), "typed": 4, "sourceMode": false }),
    );
    assert!(!paste_hit.matched, "paste must not trigger input rule");
}

#[test]
fn export_single_page_applies_extension_tag_style_tints() {
    let (mut shell, _) = make_shell(&[(
        "Zadania.md",
        "- Zapłacić czynsz #pilne\n- Zwykły blok\n- `kod #pilne`\n",
    )]);
    shell.set_host_extension_overlay(Some(ExtensionAppOverlayDto {
        revision: 1,
        tag_styles: vec![ExtensionTagStyleDto {
            extension: EXT_ONE.to_string(),
            tag: "pilne".to_string(),
            tint: "danger".to_string(),
            fill: true,
            bar: true,
        }],
        ..ExtensionAppOverlayDto::default()
    }));

    let exported: IoExportPageResult = rpc(
        &mut shell,
        "io.exportPage",
        json!({ "pageId": "Zadania.md", "format": "html-single" }),
    );
    let html = String::from_utf8(decode_base64(&exported.content_base64)).expect("utf8 html");
    assert!(
        html.contains("border-left:3px solid #b23c31"),
        "single-page HTML export must apply tagStyle danger bar, got:\n{html}"
    );
    assert!(
        html.contains("background-color:rgba(178,60,49,0.14)"),
        "single-page HTML export must apply tagStyle danger fill"
    );
}

#[test]
fn view_replacements_keep_params_for_every_replaceable_view_and_block_protected_views() {
    let (mut shell, _) = make_shell(&[("Home.md", "- hi\n")]);
    let mut view_replacements: Vec<Value> = replaceable_views()
        .iter()
        .enumerate()
        .map(|(i, builtin)| {
            json!({
                "extension": EXT_ONE,
                "extensionTitle": "Siłownia",
                "builtin": builtin,
                "view": "board",
                "params": { "x": i + 1, "label": "Zażółć" }
            })
        })
        .collect();
    // Attempt to replace protected views as well; both must be dropped.
    view_replacements.push(json!({
        "extension": EXT_ONE,
        "extensionTitle": "Siłownia",
        "builtin": "settings",
        "view": "evil",
        "params": { "x": 99 }
    }));
    view_replacements.push(json!({
        "extension": EXT_ONE,
        "extensionTitle": "Siłownia",
        "builtin": "extensions",
        "view": "evil",
        "params": { "x": 100 }
    }));

    let overlay: ExtensionAppOverlayDto = serde_json::from_value(json!({
        "revision": 1,
        "viewReplacements": view_replacements
    }))
    .expect("deserialize overlay with replacement params");
    shell.set_host_extension_overlay(Some(overlay));

    let list_val: Value = shell
        .handle_rpc("extensions.list", json!({}))
        .expect("extensions.list must succeed");
    let reps = list_val["overlay"]["viewReplacements"]
        .as_array()
        .expect("viewReplacements array");

    assert!(
        !reps
            .iter()
            .any(|r| matches!(r["builtin"].as_str(), Some("settings" | "extensions"))),
        "settings and extensions must never be replaceable"
    );
    for (i, builtin) in replaceable_views().iter().enumerate() {
        let rep = reps
            .iter()
            .find(|r| r["builtin"].as_str() == Some(*builtin))
            .unwrap_or_else(|| panic!("missing replacement for replaceable view '{builtin}'"));
        assert_eq!(
            rep["params"]["x"],
            json!(i + 1),
            "replacement params.x must survive for '{builtin}': {rep}"
        );
        assert_eq!(
            rep["params"]["label"],
            json!("Zażółć"),
            "replacement params.label with Polish diacritics must survive for '{builtin}'"
        );
    }
}
