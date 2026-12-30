//! Wave B delegation tests for `flashcards.*` RPCs running through `fiszki.wasm` (and approved
//! `overrides: fiszki` user WASM plugin pages).

#![forbid(unsafe_code)]

use std::sync::Arc;

use brulion_app_shell::{
    AppShell, FlashcardReviewResult, FlashcardsDueResult, FlashcardsSaveOcclusionResult,
    FlashcardsStatsResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{MemFs, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::json;

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn push_uleb128(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

fn encode_i64(out: &mut Vec<u8>, mut value: i64) {
    out.push(0x42); // i64.const
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        let done = (value == 0 && (byte & 0x40) == 0) || (value == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        out.push(byte);
        if done {
            break;
        }
    }
}

fn push_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    push_uleb128(out, payload.len() as u32);
    out.extend_from_slice(payload);
}

fn push_name(out: &mut Vec<u8>, s: &str) {
    push_uleb128(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

/// Builds a minimal valid WASM ABI v1 module that returns fixed JSON for `brulion_manifest`
/// and `brulion_call` (no WASI, no imports, zero unsafe).
fn build_static_override_wasm(manifest_json: &str, call_reply_json: &str) -> Vec<u8> {
    let manifest_offset: u32 = 0;
    let manifest_bytes = manifest_json.as_bytes();
    let call_offset: u32 = 4096;
    let call_bytes = call_reply_json.as_bytes();
    let pack = |ptr: u32, len: u32| -> i64 { ((u64::from(ptr) << 32) | u64::from(len)) as i64 };
    let manifest_packed = pack(manifest_offset, manifest_bytes.len() as u32);
    let call_packed = pack(call_offset, call_bytes.len() as u32);

    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

    // Type section (id=1)
    let mut types = Vec::new();
    push_uleb128(&mut types, 5);
    types.extend_from_slice(&[0x60, 0, 1, 0x7f]); // 0: () -> i32
    types.extend_from_slice(&[0x60, 1, 0x7f, 1, 0x7f]); // 1: (i32) -> i32
    types.extend_from_slice(&[0x60, 2, 0x7f, 0x7f, 0]); // 2: (i32, i32) -> ()
    types.extend_from_slice(&[0x60, 0, 1, 0x7e]); // 3: () -> i64
    types.extend_from_slice(&[0x60, 2, 0x7f, 0x7f, 1, 0x7e]); // 4: (i32, i32) -> i64
    push_section(&mut wasm, 1, &types);

    // Function section (id=3)
    push_section(&mut wasm, 3, &[5, 0, 1, 2, 3, 4]);

    // Memory section (id=5): min 2 pages (128 KiB)
    push_section(&mut wasm, 5, &[1, 0x00, 2]);

    // Global section (id=6): mutable bump pointer starting at 16384
    let mut globals = vec![1, 0x7f, 0x01, 0x41];
    let mut s = 16384_i64;
    loop {
        let mut byte = (s & 0x7f) as u8;
        s >>= 7;
        let done = (s == 0 && (byte & 0x40) == 0) || (s == -1 && (byte & 0x40) != 0);
        if !done {
            byte |= 0x80;
        }
        globals.push(byte);
        if done {
            break;
        }
    }
    globals.push(0x0b);
    push_section(&mut wasm, 6, &globals);

    // Export section (id=7)
    let mut exports = Vec::new();
    let export_defs: &[(&str, u8, u32)] = &[
        ("memory", 2, 0),
        ("brulion_abi_version", 0, 0),
        ("brulion_alloc", 0, 1),
        ("brulion_dealloc", 0, 2),
        ("brulion_manifest", 0, 3),
        ("brulion_call", 0, 4),
    ];
    push_uleb128(&mut exports, export_defs.len() as u32);
    for &(name, kind, idx) in export_defs {
        push_name(&mut exports, name);
        exports.push(kind);
        push_uleb128(&mut exports, idx);
    }
    push_section(&mut wasm, 7, &exports);

    // Code section (id=10)
    let mut bodies = Vec::new();
    bodies.push(vec![0, 0x41, 0x01, 0x0b]); // abi_version() -> 1
    bodies.push(vec![
        0, 0x23, 0x00, 0x23, 0x00, 0x20, 0x00, 0x6a, 0x24, 0x00, 0x0b,
    ]); // alloc(len)
    bodies.push(vec![0, 0x0b]); // dealloc(ptr, len)
    let mut b3 = vec![0];
    encode_i64(&mut b3, manifest_packed);
    b3.push(0x0b);
    bodies.push(b3);
    let mut b4 = vec![0];
    encode_i64(&mut b4, call_packed);
    b4.push(0x0b);
    bodies.push(b4);

    let mut code = Vec::new();
    push_uleb128(&mut code, bodies.len() as u32);
    for body in bodies {
        push_uleb128(&mut code, body.len() as u32);
        code.extend_from_slice(&body);
    }
    push_section(&mut wasm, 10, &code);

    // Data section (id=11)
    let mut data = Vec::new();
    push_uleb128(&mut data, 2);
    for (offset, bytes) in [(manifest_offset, manifest_bytes), (call_offset, call_bytes)] {
        data.push(0x00);
        data.push(0x41);
        push_uleb128(&mut data, offset);
        data.push(0x0b);
        push_uleb128(&mut data, bytes.len() as u32);
        data.extend_from_slice(bytes);
    }
    push_section(&mut wasm, 11, &data);

    wasm
}

fn override_plugin_note(manifest_json: &str, call_reply_json: &str) -> String {
    let wasm = build_static_override_wasm(manifest_json, call_reply_json);
    let b64 = encode_base64(&wasm);
    format!(
        "---\ntags: [plugin, wasm]\noverrides: fiszki\npermissions: [write]\n---\n\n# Własne fiszki\n\n```wasm\n{b64}\n```\n"
    )
}

fn open_shell(files: &[(&str, &str)], lang: UiLanguage) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    let clock = FixedClock::new(date(2026, 12, 14).at(12, 0, 0, 0), 1_797_246_000_000);
    let config = ShellConfig {
        platform: PlatformKind::Linux,
        language: lang,
        time_zone: TimeZone::UTC,
        ..ShellConfig::default()
    };
    let mut shell = AppShell::new(Arc::new(fs.clone()), Arc::new(clock), config);
    shell
        .handle_rpc(
            "vault.create",
            json!({ "name": "Zeszyt", "path": "/vault" }),
        )
        .expect("vault.create");
    for &(rel, text) in files {
        let abs = format!("/vault/{rel}");
        if let Some((parent, _)) = abs.rsplit_once('/') {
            fs.mkdir_p(parent);
        }
        assert!(fs.write_file(&abs, text.as_bytes(), None), "{abs}");
    }
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.open");
    (shell, fs)
}

fn read_vault(fs: &MemFs, rel: &str) -> String {
    let bytes = fs
        .read(&format!("/vault/{rel}"), 16 * 1024 * 1024)
        .unwrap()
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn approved_override_changes_due_and_stats_while_unapproved_and_tampered_are_ignored() {
    let manifest = json!({
        "id": "fiszki",
        "name": "Własne Fiszki",
        "permissions": ["write"],
        "views": [],
        "commands": [
            { "name": "due", "palette": false },
            { "name": "stats", "palette": false }
        ]
    })
    .to_string();
    let override_reply = json!({
        "ok": true,
        "value": {
            "cards": [
                {
                    "id": "ovr12345",
                    "question": "Pytanie z wtyczki ąćęłńóśźż",
                    "answer": "Odpowiedź z wtyczki",
                    "path": "Nauka/Test.md",
                    "decks": ["fiszki/wlasne"],
                    "folder": "Nauka",
                    "memory": { "state": "review", "reps": 7, "interval": 14 },
                    "intervalPreviews": [0, 1, 14, 30]
                }
            ],
            "decks": [
                { "deck": "tag:fiszki/wlasne", "title": "wlasne", "depth": 0, "due": 1, "new": 0, "total": 1 }
            ],
            "dueCount": 1,
            "reviewedToday": 9,
            "occlusionImages": [],
            "total": 42,
            "new": 5,
            "learning": 3,
            "young": 20,
            "mature": 14,
            "due": 4,
            "retention30dPct": 93.5,
            "totalReviews30d": 120,
            "streakDays": 11,
            "dailyReviews": [],
            "forecast": []
        }
    })
    .to_string();
    let note = override_plugin_note(&manifest, &override_reply);

    // 1. Unapproved override must be ignored: built-in fiszki.wasm returns the real note card.
    let (mut shell, fs) = open_shell(
        &[
            ("Nauka/Slowka.md", "#fiszki\n\nżółw::turtle\n"),
            ("Plugins/CustomFiszki.md", &note),
        ],
        UiLanguage::Pl,
    );
    let due_unapproved: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due_unapproved.cards.len(), 1);
    assert_eq!(due_unapproved.cards[0].front, "żółw");

    // 2. Approved override changes both flashcards.due and flashcards.stats.
    let review = shell
        .handle_rpc(
            "extensions.approvalReview",
            json!({
                "id": "wasm:Plugins/CustomFiszki.md",
                "path": "Plugins/CustomFiszki.md"
            }),
        )
        .expect("extensions.approvalReview");
    let review_hash = review["hash"]
        .as_str()
        .expect("approvalReview must return hash");
    let approved = shell
        .handle_rpc(
            "extensions.approveVersion",
            json!({
                "id": "wasm:Plugins/CustomFiszki.md",
                "path": "Plugins/CustomFiszki.md",
                "expectedHash": review_hash,
                "enable": true
            }),
        )
        .expect("extensions.approveVersion");
    assert_eq!(approved["outcome"], "ok", "approval failed: {approved}");

    let due_override: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due_override.reviewed_today, 9);
    assert_eq!(due_override.cards.len(), 1);
    assert_eq!(due_override.cards[0].id, "ovr12345");
    assert_eq!(due_override.cards[0].front, "Pytanie z wtyczki ąćęłńóśźż");

    let stats_override: FlashcardsStatsResult =
        serde_json::from_value(shell.handle_rpc("flashcards.stats", json!({})).unwrap()).unwrap();
    assert_eq!(stats_override.total_cards, 42);
    assert_eq!(stats_override.review_count, 34);
    assert_eq!(stats_override.reviewed_today, 9);
    assert_eq!(stats_override.streak_days, 11);

    // 3. Tampered override (content modified after approval) must be ignored.
    let tampered = format!("{note}\n<!-- tampered -->\n");
    fs.write_file("/vault/Plugins/CustomFiszki.md", tampered.as_bytes(), None);
    shell
        .handle_rpc("vault.open", json!({ "path": "/vault" }))
        .expect("vault.reopen");
    let due_tampered: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due_tampered.cards.len(), 1);
    assert_eq!(due_tampered.cards[0].front, "żółw");
}

#[test]
fn disabled_fiszki_module_refuses_all_flashcards_rpcs() {
    let (mut shell, _fs) = open_shell(&[("Slowka.md", "#fiszki\n\nkot::cat\n")], UiLanguage::Pl);
    shell
        .handle_rpc(
            "extensions.toggle",
            json!({ "id": "fiszki", "enabled": false }),
        )
        .expect("disable fiszki");

    for (method, params) in [
        ("flashcards.due", json!({})),
        ("flashcards.review", json!({ "cardId": "x", "rating": 3 })),
        ("flashcards.undo", json!({ "steps": [] })),
        ("flashcards.stats", json!({})),
        ("flashcards.getSettings", json!({})),
        ("flashcards.saveSettings", json!({ "newPerDay": 5 })),
        ("flashcards.fitFsrs", json!({})),
        (
            "flashcards.saveOcclusion",
            json!({ "pageId": "Slowka.md", "image": "a.png", "imageLine": 0, "masks": [] }),
        ),
    ] {
        let err = shell
            .handle_rpc(method, params)
            .expect_err(&format!("{method} must be refused when fiszki disabled"));
        assert!(
            !err.message.is_empty(),
            "{method} returned empty error message"
        );
    }
}

#[test]
fn review_writes_sr_comment_and_review_log_matching_fiszki_wasm_with_polish_crlf_and_bom() {
    let initial = "\u{feff}---\r\ntags: [fiszki/polski]\r\n---\r\nżółw::turtle\r\nćma::moth <!--SR:!2026-12-20,6,260-->\r\n";
    let (mut shell, fs) = open_shell(&[("Nauka/Zwierzęta.md", initial)], UiLanguage::Pl);

    let due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due.cards.len(), 1);
    let card = &due.cards[0];
    // fiszki.wasm emits 8-hex-char fnv1a32 IDs (no legacy `fc-` prefix).
    assert_eq!(card.id.len(), 8, "expected fnv1a32 id, got {}", card.id);
    assert!(
        card.id.chars().all(|c| c.is_ascii_hexdigit()),
        "id must be hex: {}",
        card.id
    );
    assert_eq!(card.front, "żółw");

    let reviewed: FlashcardReviewResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.review",
                json!({ "cardId": card.id, "rating": 4 }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(reviewed.next_interval_days >= 1);
    assert!(
        !reviewed.undo_steps.is_empty(),
        "flashcards.review must return undoSteps"
    );

    let after = read_vault(&fs, "Nauka/Zwierzęta.md");
    assert!(after.starts_with('\u{feff}'), "BOM preserved");
    assert!(
        after.contains("<!--SR:!fsrs,"),
        "expected inline SR FSRS comment written by fiszki.wasm, got:\n{after}"
    );
    assert!(
        after.contains("ćma::moth <!--SR:!2026-12-20,6,260-->"),
        "unreviewed card must stay intact"
    );
    assert!(after.contains("\r\n"), "CRLF preserved");

    let log = read_vault(&fs, "Fiszki/Powtórki 2026-12.md");
    assert!(log.contains(&format!("<!--{}-->", card.id)), "{log}");
    assert!(log.contains("łatwe"), "{log}");
    assert!(log.contains("żółw"), "{log}");

    // Undo through the public RPC restores the exact original bytes and clears the due drop.
    let undo_val = shell
        .handle_rpc("flashcards.undo", json!({ "steps": reviewed.undo_steps }))
        .expect("flashcards.undo");
    assert_eq!(undo_val["undone"], true);
    assert!(undo_val["stepsUndone"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(
        read_vault(&fs, "Nauka/Zwierzęta.md"),
        initial,
        "flashcards.undo must restore note byte-for-byte including BOM, CRLF, and Polish diacritics"
    );
    let due_after_undo: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due_after_undo.cards.len(), 1);
    assert_eq!(due_after_undo.reviewed_today, 0);
}

#[test]
fn due_honors_new_per_day_limit_and_save_occlusion_uses_0based_image_line() {
    let cards_note = [
        "#fiszki",
        "",
        "raz::one",
        "dwa::two",
        "trzy::three",
        "cztery::four",
        "pięć::five",
        "",
    ]
    .join("\n");
    let occl_note = "#fiszki\r\n\r\n![[Płuca.png]]\r\n";
    let (mut shell, fs) = open_shell(
        &[("Liczby.md", &cards_note), ("Anatomia.md", occl_note)],
        UiLanguage::Pl,
    );

    shell
        .handle_rpc(
            "flashcards.saveSettings",
            json!({ "newPerDay": 2, "desiredRetention": 85 }),
        )
        .expect("saveSettings");
    let due: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert_eq!(due.cards.len(), 2, "newPerDay=2 must cap new cards");

    shell
        .handle_rpc("flashcards.saveSettings", json!({ "newPerDay": 0 }))
        .expect("saveSettings 0");
    let due_zero: FlashcardsDueResult =
        serde_json::from_value(shell.handle_rpc("flashcards.due", json!({})).unwrap()).unwrap();
    assert!(due_zero.cards.is_empty(), "newPerDay=0 returns 0 new cards");

    let saved: FlashcardsSaveOcclusionResult = serde_json::from_value(
        shell
            .handle_rpc(
                "flashcards.saveOcclusion",
                json!({
                    "pageId": "Anatomia.md",
                    "image": "Płuca.png",
                    "imageLine": 2,
                    "masks": [
                        {
                            "group": 1,
                            "x": 1000,
                            "y": 2000,
                            "width": 3000,
                            "height": 1500,
                            "label": "Żółć — wątroba",
                            "hint": "ąćęłńóśźż"
                        }
                    ]
                }),
            )
            .unwrap(),
    )
    .unwrap();
    assert!(saved.changed);
    assert_eq!(saved.image_line, 2);
    assert_eq!(saved.masks, 1);
    assert_eq!(
        read_vault(&fs, "Anatomia.md"),
        "#fiszki\r\n\r\n![[Płuca.png]]\r\n%%occlusion 1 10 20 30 15;;Żółć — wątroba;;ąćęłńóśźż%%\r\n"
    );

    // Stale imageLine is rejected without modifying the note.
    let before = read_vault(&fs, "Anatomia.md");
    assert!(
        shell
            .handle_rpc(
                "flashcards.saveOcclusion",
                json!({
                    "pageId": "Anatomia.md",
                    "image": "Płuca.png",
                    "imageLine": 0,
                    "masks": []
                }),
            )
            .is_err()
    );
    assert_eq!(read_vault(&fs, "Anatomia.md"), before);
}
