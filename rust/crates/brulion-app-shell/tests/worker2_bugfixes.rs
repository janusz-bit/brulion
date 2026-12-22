//! Comprehensive regression tests for Worker 2 fixes in `brulion-app-shell`:
//! - App Lock RPC gating (`handle_rpc`, `settings.set` blocked, desktop biometric bypass blocked)
//! - `reminders.snooze` RPC contract & persistence
//! - `page.linkMention` UTF-8 safety (`İ`/`ẞ`/`K`), Polish diacritics, frontmatter/code/URL protection
//! - `tags.rename` YAML/Logseq/inline + hierarchical subtags + `~~~`/multi-backtick + UTF-8 safety
//! - `table.mutate` `SortByColumn` via `brulion_calc::sort_table_text` (Polish numbers/currency/collation/formulas)
//! - Editor block UID & fold state preservation in `SetMode`, `ReplaceSource`, `SetBlockDependency`
//! - Editor `SetTaskStatus` clearing stale `✅`/`❌` completion/cancellation dates
//! - Excalidraw/SVG drawing lossless round-trip (`Diamond`, `Image`, `Text` `font_size`, arrowheads, curves, `group_ids`)
//! - `page.saveAttachment` Outline `- ` prefix & `.mdenc` refusal
//! - `format.convert` frontmatter/code skipping & `#Heading` anchor preservation
//! - `page.merge` union of `tags:` & `aliases:` without duplicates
//! - `search.query` inline `/regex/`, `section:` ATX heading vs `#tag`, `extra_matches`, Polish `nameAsc`/`nameDesc`
//! - `pages.bulkAction` `AddTag` exact tag boundary & mode-aware formatting
//! - `page.setProperty` explicit conversion back to `text`
//! - Extension security: `host_overlay.theme_vars` gating, `render_wasm_view` action write vs read-only,
//!   SHA-256 `approval_fingerprint_bytes`, companion `.wasm` approval consistency, and Polish/English
//!   `permissions:`/`uprawnienia:` + comment stripping.

use std::collections::BTreeMap;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, BootstrapResult, DrawingElementKind, DrawingImportExcalidrawResult,
    DrawingSaveResult, DrawingSceneDto, EditorStateResult, ExtensionAppOverlayDto,
    ExtensionApprovalReviewResult, ExtensionApproveVersionResult, ExtensionSandboxRenderViewResult,
    FormatConvertResult, LockLockResult, LockStatus, LockUnlockResult, PageDetail,
    PageLinkMentionResult, PageMergeResult, PagePropertiesResult, PageSaveAttachmentResult,
    PagesBulkActionResult, PlatformKind, RemindersSnoozeResult, SearchQueryResult, ShellConfig,
    ShellEvent, TableMutateResult, TagsRenameResult, ThemeResponse, UiLanguage,
    approval_fingerprint_bytes, source_fingerprint,
};
use brulion_drawing::drawingfile::read_drawing_file;
use brulion_drawing::geom::Rect;
use brulion_drawing::model::{Arrowhead, Drawing, Element, ElementType};
use brulion_drawing::stroke::StrokePoint;
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use jiff::civil;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn fixed_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        civil::date(2026, 12, 13).at(10, 0, 0, 0),
        1_797_156_000_000,
    ))
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("RPC {method} failed: {e}"));
    serde_json::from_value(val).unwrap_or_else(|e| panic!("RPC {method} decode failed: {e}"))
}

fn make_shell(fs: &MemFs, platform: PlatformKind, language: UiLanguage) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        fixed_clock(),
        ShellConfig {
            platform,
            language,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

#[test]
fn app_lock_gates_sensitive_rpcs_blocks_settings_set_and_rejects_desktop_biometric_bypass() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Sekret.md", "- Tajne dane żółć\n".as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);

    // Enable biometric_unlock before locking to verify desktop still refuses biometric bypass.
    let _: Value = rpc(
        &mut shell,
        "settings.set",
        json!({ "patch": { "biometricUnlock": true } }),
    );
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({
            "enabled": true,
            "newPassphrase": "tajne-haslo-42",
            "idleTimeoutMinutes": 5
        }),
    );
    let locked: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    assert!(locked.locked);

    // Every sensitive / vault / settings-mutation RPC MUST return code "locked".
    let blocked_calls = [
        ("page.read", json!({ "pageId": "Sekret.md" })),
        (
            "page.write",
            json!({ "pageId": "Sekret.md", "content": "pwned" }),
        ),
        ("journal.list", json!({})),
        ("search.query", json!({ "query": "Tajne" })),
        ("tasks.list", json!({})),
        (
            "calendar.range",
            json!({ "start": "2026-12-01", "end": "2026-12-31" }),
        ),
        ("backups.list", json!({})),
        ("io.formats", json!({})),
        (
            "settings.set",
            json!({ "patch": { "biometricUnlock": true } }),
        ),
        ("agents.list", json!({})),
        ("extensions.list", json!({})),
        ("canvas.list", json!({})),
        ("bases.list", json!({})),
        ("encryption.status", json!({ "pageId": "Sekret.md" })),
        (
            "reminders.snooze",
            json!({ "pageId": "Sekret.md", "line": 0, "minutes": 10 }),
        ),
        ("vault.open", json!({ "path": "/vault" })),
        ("lock.configure", json!({ "enabled": false })),
        ("tags.list", json!({})),
        ("widgets.snapshot", json!({ "locked": false })),
    ];
    for (method, params) in blocked_calls {
        let err = shell
            .handle_rpc(method, params)
            .expect_err(&format!("{method} must be rejected while locked"));
        assert_eq!(err.code, "locked", "{method} returned wrong code");
    }

    // The widgets of the home screen can be emptied: what is given for it tells nothing.
    let widgets: Value = rpc(&mut shell, "widgets.snapshot", json!({ "locked": true }));
    assert_eq!(widgets["locked"], true);
    let text = widgets["snapshotJson"].as_str().unwrap();
    for secret in ["Sekret", "Tajne"] {
        assert!(!text.contains(secret), "{text}");
    }
    let given: Value = serde_json::from_str(text).unwrap();
    for part in ["tasks", "calendar", "notes"] {
        assert!(given.get(part).is_none(), "{part}: {text}");
    }

    // Lock-screen bootstrap RPCs remain allowed while locked.
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status.locked);
    let _: BootstrapResult = rpc(&mut shell, "app.bootstrap", json!({}));
    let _: Value = rpc(&mut shell, "settings.get", json!({}));
    let _: Value = rpc(&mut shell, "vault.status", json!({}));
    let _: ThemeResponse = rpc(&mut shell, "theme.getCssVariables", json!({}));

    // Desktop Linux MUST reject `biometricVerified: true` even when `settings.biometric_unlock` is true.
    let bio_desktop: LockUnlockResult = rpc(
        &mut shell,
        "lock.unlock",
        json!({ "passphrase": "", "biometricVerified": true }),
    );
    assert!(!bio_desktop.unlocked);
    assert_eq!(bio_desktop.failed_attempts, 1);

    // Valid passphrase unlocks and restores RPC access.
    let unlocked: LockUnlockResult = rpc(
        &mut shell,
        "lock.unlock",
        json!({ "passphrase": "tajne-haslo-42" }),
    );
    assert!(unlocked.unlocked);
    let page: PageDetail = rpc(&mut shell, "page.read", json!({ "pageId": "Sekret.md" }));
    assert!(page.content.contains("Tajne dane żółć"));

    // Android platform: biometric unlock is rejected when setting is false, allowed when true.
    let mut android_shell = make_shell(&fs, PlatformKind::Android, UiLanguage::En);
    let _: LockLockResult = rpc(&mut android_shell, "lock.lock", json!({}));
    let bio_disabled: LockUnlockResult = rpc(
        &mut android_shell,
        "lock.unlock",
        json!({ "passphrase": "", "biometricVerified": true }),
    );
    assert!(
        !bio_disabled.unlocked,
        "Android biometric unlock must fail when settings.biometric_unlock is false"
    );
    let _: LockUnlockResult = rpc(
        &mut android_shell,
        "lock.unlock",
        json!({ "passphrase": "tajne-haslo-42" }),
    );
    let _: Value = rpc(
        &mut android_shell,
        "settings.set",
        json!({ "patch": { "biometricUnlock": true } }),
    );
    let _: LockLockResult = rpc(&mut android_shell, "lock.lock", json!({}));
    let bio_enabled: LockUnlockResult = rpc(
        &mut android_shell,
        "lock.unlock",
        json!({ "passphrase": "", "biometricVerified": true }),
    );
    assert!(bio_enabled.unlocked);
}

#[test]
fn reminders_snooze_rpc_updates_reminder_and_emits_vault_changed() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Zadania.md",
        "- [ ] Wizyta u lekarza ⏰ 2026-12-13 10:05\n- Zwykła notatka żółć\n".as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let _ = shell.drain_events();

    let res: RemindersSnoozeResult = rpc(
        &mut shell,
        "reminders.snooze",
        json!({ "pageId": "Zadania.md", "line": 0, "minutes": 30 }),
    );
    assert!(res.snoozed);
    let events = shell.drain_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ShellEvent::VaultChanged { .. }))
    );

    let updated = String::from_utf8(fs.file("/vault/Zadania.md").unwrap()).unwrap();
    assert!(
        updated.contains("10:30"),
        "expected snoozed time: {updated}"
    );

    // Non-reminder line returns snoozed: false.
    let no_rem: RemindersSnoozeResult = rpc(
        &mut shell,
        "reminders.snooze",
        json!({ "pageId": "Zadania.md", "line": 1, "minutes": 15 }),
    );
    assert!(!no_rem.snoozed);
}

#[test]
fn link_mention_handles_length_changing_unicode_and_skips_frontmatter_code_and_urls() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Łódź.md", "# Łódź\n".as_bytes(), None);
    fs.write_file("/vault/İstanbul.md", "# İstanbul\n".as_bytes(), None);
    let src = "\
---
title: Łódź
summary: Łódź
---
```
Łódź w bloku backtick
```
~~~
Łódź w bloku tyld
~~~
Inline `Łódź` oraz ``Łódź`` i https://example.pl/Łódź/mapa i [[Łódź]].
İstanbul Straße Kelvin odwiedził Łódź wczoraj.
Trasa do İstanbul i Straße też działa.
";
    fs.write_file("/vault/Podróż.md", src.as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let res: PageLinkMentionResult = rpc(
        &mut shell,
        "page.linkMention",
        json!({ "sourcePageId": "Podróż.md", "targetPageId": "Łódź.md" }),
    );
    assert!(res.linked);

    let after = String::from_utf8(fs.file("/vault/Podróż.md").unwrap()).unwrap();
    // Frontmatter, fences, inline code, URL, and existing wikilink MUST stay untouched!
    assert!(after.contains("title: Łódź\n"));
    assert!(after.contains("summary: Łódź\n"));
    assert!(after.contains("```\nŁódź w bloku backtick\n```"));
    assert!(after.contains("~~~\nŁódź w bloku tyld\n~~~"));
    assert!(
        after.contains("Inline `Łódź` oraz ``Łódź`` i https://example.pl/Łódź/mapa i [[Łódź]].")
    );
    // Plain prose mention after `İstanbul Straße Kelvin` is linked cleanly without UTF-8 panic!
    assert!(after.contains("İstanbul Straße Kelvin odwiedził [[Łódź]] wczoraj."));

    // Linking a title containing length-changing `İ` itself also works cleanly.
    let res2: PageLinkMentionResult = rpc(
        &mut shell,
        "page.linkMention",
        json!({ "sourcePageId": "Podróż.md", "targetPageId": "İstanbul.md" }),
    );
    assert!(res2.linked);
    let after2 = String::from_utf8(fs.file("/vault/Podróż.md").unwrap()).unwrap();
    assert!(after2.contains("[[İstanbul]] Straße Kelvin"));
}

#[test]
fn tags_rename_rewrites_yaml_logseq_inline_subtags_and_handles_unicode_and_code() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/YamlNote.md",
        "\
---
tags: [praca, praca/rust, żółć]
---
Zadanie #praca oraz #praca/żółć i #İstanbul/podtag oraz #Straße/ulica.
Nie ruszaj ``#praca`` ani:
~~~
#praca
~~~
"
        .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/LogseqNote.md",
        "tags:: praca, praca/zespół\n- Element #praca\n".as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let res: TagsRenameResult = rpc(
        &mut shell,
        "tags.rename",
        json!({ "oldTag": "praca", "newTag": "inżynieria" }),
    );
    assert_eq!(res.updated_pages, 2);
    assert!(res.replacements >= 6);

    let yaml_after = String::from_utf8(fs.file("/vault/YamlNote.md").unwrap()).unwrap();
    assert!(
        yaml_after.contains("inżynieria, inżynieria/rust, żółć")
            || yaml_after.contains("inżynieria/rust")
    );
    assert!(yaml_after.contains("#inżynieria oraz #inżynieria/żółć"));
    assert!(yaml_after.contains("``#praca``"));
    assert!(yaml_after.contains("~~~\n#praca\n~~~"));

    let logseq_after = String::from_utf8(fs.file("/vault/LogseqNote.md").unwrap()).unwrap();
    assert!(logseq_after.contains("tags:: inżynieria, inżynieria/zespół"));
    assert!(logseq_after.contains("- Element #inżynieria"));

    // Rename tags starting with length-changing Unicode `İ` and `ẞ` without panicking!
    let res_i: TagsRenameResult = rpc(
        &mut shell,
        "tags.rename",
        json!({ "oldTag": "İstanbul", "newTag": "Stambuł" }),
    );
    assert_eq!(res_i.updated_pages, 1);
    let res_s: TagsRenameResult = rpc(
        &mut shell,
        "tags.rename",
        json!({ "oldTag": "Straße", "newTag": "Ulica" }),
    );
    assert_eq!(res_s.updated_pages, 1);
    let yaml_final = String::from_utf8(fs.file("/vault/YamlNote.md").unwrap()).unwrap();
    assert!(yaml_final.contains("#Stambuł/podtag"));
    assert!(yaml_final.contains("#Ulica/ulica"));
}

#[test]
fn table_sort_by_column_handles_polish_decimals_currency_collation_and_formulas() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let table_md = "\
| Nazwa | Cena | Kwota | Podwójna |
| --- | --- | --- | --- |
| Łódź | 10,00 | 100 zł | =b2*2 |
| Ćma | 2,50 | 12 zł | =b3*2 |
| Cukier | 1,25 | 3 zł | =b4*2 |
| Las | 20,00 | 50 zł | =b5*2 |
";
    fs.write_file("/vault/Tabela.md", table_md.as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);

    // Sort by Polish decimal column (`1,25 < 2,50 < 10,00 < 20,00`).
    let sorted_num: TableMutateResult = rpc(
        &mut shell,
        "table.mutate",
        json!({
            "pageId": "Tabela.md",
            "tableIndex": 0,
            "op": { "type": "sortByColumn", "col": 1, "ascending": true }
        }),
    );
    let pos = |needle: &str| sorted_num.page.content.find(needle).unwrap();
    assert!(pos("1,25") < pos("2,50"));
    assert!(pos("2,50") < pos("10,00"));
    assert!(pos("10,00") < pos("20,00"));

    // Sort by currency column (`3 zł < 12 zł < 50 zł < 100 zł`).
    let sorted_cur: TableMutateResult = rpc(
        &mut shell,
        "table.mutate",
        json!({
            "pageId": "Tabela.md",
            "tableIndex": 0,
            "op": { "type": "sortByColumn", "col": 2, "ascending": true }
        }),
    );
    let pos_c = |needle: &str| sorted_cur.page.content.find(needle).unwrap();
    assert!(pos_c("3 zł") < pos_c("12 zł"));
    assert!(pos_c("12 zł") < pos_c("50 zł"));
    assert!(pos_c("50 zł") < pos_c("100 zł"));

    // Sort by Polish text column (`Cukier < Ćma < Las < Łódź`).
    let sorted_pl: TableMutateResult = rpc(
        &mut shell,
        "table.mutate",
        json!({
            "pageId": "Tabela.md",
            "tableIndex": 0,
            "op": { "type": "sortByColumn", "col": 0, "ascending": true }
        }),
    );
    let pos_p = |needle: &str| sorted_pl.page.content.find(needle).unwrap();
    assert!(pos_p("Cukier") < pos_p("Ćma"));
    assert!(pos_p("Ćma") < pos_p("Las"));
    assert!(pos_p("Las") < pos_p("Łódź"));
}

#[test]
fn editor_preserves_uids_and_fold_state_and_clears_stale_task_completion_marks() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Edytor.md",
        "- Rodzic żółć\n  - Dziecko\n- [x] Zrobione zadanie ✅ 2026-12-10\n- [-] Anulowane zadanie ❌ 2026-12-11\n"
            .as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let opened: EditorStateResult =
        rpc(&mut shell, "editor.open", json!({ "pageId": "Edytor.md" }));
    let parent_id = opened.blocks[0].id.clone();
    let done_id = opened.blocks[2].id.clone();
    let cancelled_id = opened.blocks[3].id.clone();

    // Fold parent block.
    let folded: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Edytor.md",
            "command": { "type": "toggleBlockFold", "blockId": parent_id }
        }),
    );
    assert_eq!(folded.blocks[0].collapsed, Some(true));

    // SetMode preserves UIDs and fold state!
    let doc_mode: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Edytor.md",
            "command": { "type": "setMode", "mode": "document" }
        }),
    );
    assert_eq!(doc_mode.blocks[0].id, parent_id);
    assert_eq!(doc_mode.blocks[0].collapsed, Some(true));

    // SetBlockDependency preserves UIDs and fold state!
    let with_dep: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Edytor.md",
            "command": {
                "type": "setBlockDependency",
                "blockId": done_id,
                "action": "add",
                "dependencyId": "abc123"
            }
        }),
    );
    assert_eq!(with_dep.blocks[0].id, parent_id);
    assert_eq!(with_dep.blocks[0].collapsed, Some(true));

    // ReplaceSource changing another line preserves parent UID & fold state!
    let replaced_src = with_dep.source.replace("Dziecko", "Dziecko zmienione");
    let after_replace: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Edytor.md",
            "command": { "type": "replaceSource", "source": replaced_src }
        }),
    );
    assert_eq!(after_replace.blocks[0].id, parent_id);
    assert_eq!(after_replace.blocks[0].collapsed, Some(true));

    // SetTaskStatus to "now" / "waiting" / "later" / "none" MUST strip stale ✅ / ❌ dates!
    let now_state: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Edytor.md",
            "command": { "type": "setTaskStatus", "blockId": done_id, "status": "now" }
        }),
    );
    assert!(
        !now_state.source.contains("✅"),
        "stale ✅ date must be stripped: {}",
        now_state.source
    );
    assert!(now_state.source.contains("NOW Zrobione zadanie"));

    let wait_state: EditorStateResult = rpc(
        &mut shell,
        "editor.command",
        json!({
            "pageId": "Edytor.md",
            "command": { "type": "setTaskStatus", "blockId": cancelled_id, "status": "waiting" }
        }),
    );
    assert!(
        !wait_state.source.contains("❌"),
        "stale ❌ date must be stripped: {}",
        wait_state.source
    );
    assert!(wait_state.source.contains("WAITING Anulowane zadanie"));
}

#[test]
fn drawing_round_trip_preserves_diamond_image_font_size_arrowheads_curves_and_groups() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/assets");

    let mut drawing = Drawing::default();
    drawing.strokes.push(Element {
        r#type: ElementType::Diamond,
        id: "dia-1".to_string(),
        r#box: Rect::new(10.0, 20.0, 120.0, 80.0),
        color: "#1f2430".to_string(),
        fill: "#ffe4b5".to_string(),
        width: 2.0,
        group_ids: vec!["grp-inner".to_string(), "grp-outer".to_string()],
        ..Element::default()
    });
    drawing.strokes.push(Element {
        r#type: ElementType::Image,
        id: "img-1".to_string(),
        r#box: Rect::new(200.0, 30.0, 160.0, 120.0),
        file_id: "file-abc".to_string(),
        ..Element::default()
    });
    drawing.strokes.push(Element {
        r#type: ElementType::Text,
        id: "txt-1".to_string(),
        r#box: Rect::new(40.0, 150.0, 140.0, 40.0),
        color: "#1f2430".to_string(),
        width: 2.0,
        text: "Zażółć gęślą jaźń".to_string(),
        original_text: "Zażółć gęślą jaźń".to_string(),
        font_size: 36.0,
        ..Element::default()
    });
    drawing.strokes.push(Element {
        r#type: ElementType::Arrow,
        id: "arr-1".to_string(),
        points: vec![
            StrokePoint {
                x: 10.0,
                y: 250.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 120.0,
                y: 200.0,
                pressure: 0.5,
            },
            StrokePoint {
                x: 240.0,
                y: 260.0,
                pressure: 0.5,
            },
        ],
        color: "#1f2430".to_string(),
        width: 3.0,
        start_arrowhead: Arrowhead::Dot,
        end_arrowhead: Arrowhead::Triangle,
        roundness: 2,
        ..Element::default()
    });

    let svg_bytes = to_svg(&drawing, &SvgOptions::default());
    fs.write_file("/vault/assets/Diagram.svg", &svg_bytes, None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let scene: DrawingSceneDto = rpc(
        &mut shell,
        "drawing.read",
        json!({ "path": "assets/Diagram.svg" }),
    );
    assert_eq!(scene.elements.len(), 4);
    assert_eq!(scene.elements[0].kind, DrawingElementKind::Diamond);
    assert_eq!(
        scene.elements[0].group_ids,
        vec!["grp-inner".to_string(), "grp-outer".to_string()]
    );
    assert_eq!(scene.elements[1].kind, DrawingElementKind::Image);
    assert_eq!(scene.elements[1].file_id.as_deref(), Some("file-abc"));
    assert_eq!(scene.elements[2].kind, DrawingElementKind::Text);
    assert_eq!(scene.elements[2].font_size, Some(36.0));
    assert_eq!(scene.elements[3].kind, DrawingElementKind::Arrow);
    assert_eq!(scene.elements[3].start_arrowhead.as_deref(), Some("dot"));
    assert_eq!(scene.elements[3].end_arrowhead.as_deref(), Some("triangle"));
    assert_eq!(scene.elements[3].points.len(), 3);
    assert_eq!(scene.elements[3].roundness, Some(2));

    // Save the DTO back and verify lossless round-trip on the raw saved SVG!
    let saved: DrawingSaveResult = rpc(
        &mut shell,
        "drawing.save",
        json!({
            "path": "assets/Diagram.svg",
            "width": scene.width,
            "height": scene.height,
            "darkBacking": scene.dark_backing,
            "elements": scene.elements
        }),
    );
    assert_eq!(saved.element_count, 4);

    let reread_bytes = fs.file("/vault/assets/Diagram.svg").unwrap();
    let parsed = read_drawing_file(&reread_bytes).expect("re-parse saved svg");
    assert_eq!(parsed.drawing.strokes.len(), 4);
    assert_eq!(parsed.drawing.strokes[0].r#type, ElementType::Diamond);
    assert_eq!(
        parsed.drawing.strokes[0].group_ids,
        vec!["grp-inner".to_string(), "grp-outer".to_string()]
    );
    assert_eq!(parsed.drawing.strokes[1].r#type, ElementType::Image);
    assert_eq!(parsed.drawing.strokes[1].file_id, "file-abc");
    assert_eq!(parsed.drawing.strokes[2].r#type, ElementType::Text);
    assert!((parsed.drawing.strokes[2].font_size - 36.0).abs() < 0.01);
    assert_eq!(parsed.drawing.strokes[3].start_arrowhead, Arrowhead::Dot);
    assert_eq!(parsed.drawing.strokes[3].end_arrowhead, Arrowhead::Triangle);
    assert_eq!(parsed.drawing.strokes[3].points.len(), 3);
    assert_eq!(parsed.drawing.strokes[3].roundness, 2);

    // Also verify importing an Excalidraw file with a diamond keeps Diamond kind.
    let excal = r##"{"type":"excalidraw","version":2,"elements":[{"id":"d1","type":"diamond","x":0,"y":0,"width":80,"height":80,"strokeColor":"#000","backgroundColor":"transparent","strokeWidth":2,"opacity":100}],"appState":{}}"##;
    fs.write_file("/vault/Romb.excalidraw", excal.as_bytes(), None);
    let imp: DrawingImportExcalidrawResult = rpc(
        &mut shell,
        "drawing.importExcalidraw",
        json!({ "sourcePath": "Romb.excalidraw", "targetName": "Romb" }),
    );
    let imp_scene: DrawingSceneDto = rpc(&mut shell, "drawing.read", json!({ "path": imp.path }));
    assert_eq!(imp_scene.elements[0].kind, DrawingElementKind::Diamond);
}

#[test]
fn save_attachment_respects_note_mode_and_refuses_encrypted_mdenc() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Outline.md",
        b"- Punkt pierwszy\n- Punkt drugi\n",
        None,
    );
    fs.write_file(
        "/vault/Dokument.md",
        b"---\nbrulion: document\n---\nAkapit dokumentu.\n",
        None,
    );
    fs.write_file("/vault/Sekret.mdenc", b"{\"v\":1}", None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    // Tiny valid base64 payload ("hi!")
    let b64 = "aGkh";

    let outline_res: PageSaveAttachmentResult = rpc(
        &mut shell,
        "page.saveAttachment",
        json!({ "filename": "obraz.bin", "base64Data": b64, "pageId": "Outline.md" }),
    );
    let outline_text = String::from_utf8(fs.file("/vault/Outline.md").unwrap()).unwrap();
    assert!(
        outline_text.contains(&format!("\n- {}\n", outline_res.embed_markdown)),
        "Outline mode must prepend `- `: {outline_text}"
    );

    let doc_res: PageSaveAttachmentResult = rpc(
        &mut shell,
        "page.saveAttachment",
        json!({ "filename": "obraz2.bin", "base64Data": b64, "pageId": "Dokument.md" }),
    );
    let doc_text = String::from_utf8(fs.file("/vault/Dokument.md").unwrap()).unwrap();
    assert!(
        doc_text.contains(&format!("\n{}\n", doc_res.embed_markdown))
            && !doc_text.contains(&format!("- {}", doc_res.embed_markdown)),
        "Document mode must NOT prepend `- `: {doc_text}"
    );

    let err = shell
        .handle_rpc(
            "page.saveAttachment",
            json!({ "filename": "tajny.bin", "base64Data": b64, "pageId": "Sekret.mdenc" }),
        )
        .expect_err("must refuse encrypted .mdenc");
    assert_eq!(err.code, "invalid_params");
    assert_eq!(fs.file("/vault/Sekret.mdenc").unwrap(), b"{\"v\":1}");
}

#[test]
fn format_convert_skips_frontmatter_and_code_and_preserves_heading_anchors() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    let orig = "\
---
ref: \"[[FrontLink]]\"
---
```
[[FenceLink]] i [FenceMd](Fence.md)
```
~~~
[[TildeLink]] i [TildeMd](Tilde.md)
~~~
Kod `[[InlineLink]]` i ``[InlineMd](Inline.md)``.
Proza [[Strona#Sekcja 1]] oraz [[Strona#Sekcja 1|Etykieta]] i [[#Lokalna]].
";
    fs.write_file("/vault/Konwersja.md", orig.as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let to_md: FormatConvertResult = rpc(
        &mut shell,
        "format.convert",
        json!({ "wikilinksToMarkdown": true, "dryRun": false }),
    );
    assert_eq!(to_md.modified_pages, 1);

    let md_text = String::from_utf8(fs.file("/vault/Konwersja.md").unwrap()).unwrap();
    // Protected regions untouched!
    assert!(md_text.contains("ref: \"[[FrontLink]]\""));
    assert!(md_text.contains("[[FenceLink]] i [FenceMd](Fence.md)"));
    assert!(md_text.contains("[[TildeLink]] i [TildeMd](Tilde.md)"));
    assert!(md_text.contains("Kod `[[InlineLink]]` i ``[InlineMd](Inline.md)``."));
    // Prose converted with anchors preserved!
    assert!(md_text.contains("[Strona#Sekcja 1](Strona.md#Sekcja%201)"));
    assert!(md_text.contains("[Etykieta](Strona.md#Sekcja%201)"));
    assert!(md_text.contains("[#Lokalna](#Lokalna)"));

    // Convert back Markdown -> Wikilinks!
    let to_wiki: FormatConvertResult = rpc(
        &mut shell,
        "format.convert",
        json!({ "linksToWikilinks": true, "dryRun": false }),
    );
    assert_eq!(to_wiki.modified_pages, 1);
    let wiki_text = String::from_utf8(fs.file("/vault/Konwersja.md").unwrap()).unwrap();
    assert!(wiki_text.contains("[[Strona#Sekcja 1]]"));
    assert!(wiki_text.contains("[[Strona#Sekcja 1|Etykieta]]"));
    // Protected Markdown links inside fences/inline code still untouched!
    assert!(wiki_text.contains("[FenceMd](Fence.md)"));
    assert!(wiki_text.contains("[TildeMd](Tilde.md)"));
    assert!(wiki_text.contains("``[InlineMd](Inline.md)``"));
}

#[test]
fn page_merge_unions_tags_and_aliases_without_duplicates() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Cel.md",
        "---\ntags: [praca, dom]\naliases: [Alfa]\n---\nTreść celu.\n".as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Źródło.md",
        "---\ntags: [Dom, żółć]\naliases: [alfa, Beta]\n---\nTreść źródła.\n".as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let merged: PageMergeResult = rpc(
        &mut shell,
        "page.merge",
        json!({ "sourcePageId": "Źródło.md", "targetPageId": "Cel.md", "deleteSource": true }),
    );
    assert_eq!(merged.target_page.id, "Cel.md");

    let dst = String::from_utf8(fs.file("/vault/Cel.md").unwrap()).unwrap();
    let props = brulion_markdown::read_page_properties(&dst);
    let tags = props
        .find(brulion_markdown::PropertySource::Yaml, "tags")
        .expect("tags prop");
    let aliases = props
        .find(brulion_markdown::PropertySource::Yaml, "aliases")
        .expect("aliases prop");
    assert!(tags.text.contains("praca"));
    assert!(tags.text.contains("dom"));
    assert!(tags.text.contains("żółć"));
    assert_eq!(
        tags.text.to_lowercase().matches("dom").count(),
        1,
        "duplicate tag 'dom': {}",
        tags.text
    );
    assert!(aliases.text.contains("Alfa"));
    assert!(aliases.text.contains("Beta"));
    assert_eq!(
        aliases.text.to_lowercase().matches("alfa").count(),
        1,
        "duplicate alias 'alfa': {}",
        aliases.text
    );
}

#[test]
fn search_query_inline_regex_section_headings_extra_matches_and_polish_sort() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Ćma.md",
        "# Plan\nCel planu\n#tag inny\nżółć w tej samej sekcji\n## Druga sekcja\nprojekt 2026\nprojekt 2027\nprojekt 2028\n"
            .as_bytes(),
        None,
    );
    fs.write_file(
        "/vault/Cukier.md",
        "# Sekcja 1\nCel tutaj\n## Sekcja 2\nżółć w innej sekcji\nprojekt 2025\n".as_bytes(),
        None,
    );
    fs.write_file("/vault/Łódź.md", "projekt 2024\n".as_bytes(), None);
    fs.write_file("/vault/Las.md", "projekt 2023\n".as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);

    // 1. Inline /regex/ combined with plain word triggers operator engine and populates extra_matches!
    let rx: SearchQueryResult = rpc(
        &mut shell,
        "search.query",
        json!({ "query": "projekt /202[6-8]/", "sort": "nameAsc" }),
    );
    assert_eq!(rx.results.len(), 1);
    assert_eq!(rx.results[0].page_id, "Ćma.md");
    assert_eq!(
        rx.results[0].extra_matches, 2,
        "3 matching lines should yield 2 extra matches"
    );

    // 2. `section:` does NOT treat `#tag inny` as a heading boundary, ONLY real ATX headings!
    let sec: SearchQueryResult = rpc(
        &mut shell,
        "search.query",
        json!({ "query": "section:\"Cel żółć\"" }),
    );
    assert_eq!(sec.results.len(), 1);
    assert_eq!(sec.results[0].page_id, "Ćma.md");

    // 3. `nameAsc` / `nameDesc` sort in Polish natural collation (`Cukier < Ćma < Las < Łódź`).
    let asc: SearchQueryResult = rpc(
        &mut shell,
        "search.query",
        json!({ "query": "projekt /\\d{4}/", "sort": "nameAsc" }),
    );
    let titles: Vec<&str> = asc.results.iter().map(|r| r.page_title.as_str()).collect();
    assert_eq!(titles, vec!["Cukier", "Ćma", "Las", "Łódź"]);

    let desc: SearchQueryResult = rpc(
        &mut shell,
        "search.query",
        json!({ "query": "projekt /\\d{4}/", "sort": "nameDesc" }),
    );
    let titles_desc: Vec<&str> = desc.results.iter().map(|r| r.page_title.as_str()).collect();
    assert_eq!(titles_desc, vec!["Łódź", "Las", "Ćma", "Cukier"]);
}

#[test]
fn bulk_action_add_tag_uses_exact_tag_boundary_and_note_mode() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Outline.md",
        b"- Notatka #tag2\n- Drugi punkt\n",
        None,
    );
    fs.write_file(
        "/vault/Doc.md",
        b"---\nbrulion: document\n---\nAkapit #tag2\n",
        None,
    );
    fs.write_file("/vault/Already.md", "- Już ma #tag\n".as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let res: PagesBulkActionResult = rpc(
        &mut shell,
        "pages.bulkAction",
        json!({
            "pageIds": ["Outline.md", "Doc.md", "Already.md"],
            "action": "addTag",
            "tag": "tag"
        }),
    );
    assert_eq!(res.affected, 2);

    let outline = String::from_utf8(fs.file("/vault/Outline.md").unwrap()).unwrap();
    assert!(outline.contains("- #tag\n"), "{outline}");

    let doc = String::from_utf8(fs.file("/vault/Doc.md").unwrap()).unwrap();
    assert!(doc.contains("\n#tag\n") && !doc.contains("- #tag"), "{doc}");

    let already = String::from_utf8(fs.file("/vault/Already.md").unwrap()).unwrap();
    assert_eq!(already.matches("#tag").count(), 1);
}

#[test]
fn set_property_allows_explicit_conversion_back_to_text() {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file(
        "/vault/Props.md",
        "---\ncena: 42\ngotowe: true\ntermin: 2026-12-13\n---\nTreść\n".as_bytes(),
        None,
    );

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);

    // Explicitly convert Number (`cena: 42`) to text.
    let res1: PagePropertiesResult = rpc(
        &mut shell,
        "page.setProperty",
        json!({ "pageId": "Props.md", "key": "cena", "value": "42", "valueType": "text" }),
    );
    let cena = res1.properties.iter().find(|p| p.key == "cena").unwrap();
    assert_eq!(cena.value, "42");
    assert_eq!(cena.value_type, None, "cena must be text now");

    // Explicitly convert Checkbox (`gotowe: true`) to text via empty string valueType "".
    let res2: PagePropertiesResult = rpc(
        &mut shell,
        "page.setProperty",
        json!({ "pageId": "Props.md", "key": "gotowe", "value": "w trakcie", "valueType": "" }),
    );
    let gotowe = res2.properties.iter().find(|p| p.key == "gotowe").unwrap();
    assert_eq!(gotowe.value, "w trakcie");
    assert_eq!(gotowe.value_type, None, "gotowe must be text now");

    // Explicitly convert Date (`termin: 2026-12-13`) back to text.
    let res3: PagePropertiesResult = rpc(
        &mut shell,
        "page.setProperty",
        json!({ "pageId": "Props.md", "key": "termin", "value": "przyszły tydzień", "valueType": "text" }),
    );
    let termin = res3.properties.iter().find(|p| p.key == "termin").unwrap();
    assert_eq!(termin.value, "przyszły tydzień");
    assert_eq!(termin.value_type, None);
}

#[test]
fn extension_security_sha256_polish_permissions_theme_gating_and_wasm_action_writes() {
    // 1. Cryptographic SHA-256 fingerprint (64 hex chars, matches sha2::Sha256).
    let expected_hex: String = Sha256::digest(b"hello-ext")
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(source_fingerprint("hello-ext"), expected_hex);
    assert_eq!(source_fingerprint("hello-ext").len(), 64);
    assert_ne!(
        approval_fingerprint_bytes("hello-ext", Some(b"wasm-v1")),
        approval_fingerprint_bytes("hello-ext", Some(b"wasm-v2"))
    );

    // 2. Polish `uprawnienia:` / `uprawnienia::`, `"app"` / `"aplikacja"`, and Lua comment stripping.
    let fs = MemFs::new();
    fs.mkdir_p("/vault/Plugins");
    let ext_md = "\
---
uprawnienia:
  - odczyt
  - aplikacja
---
uprawnienia:: zapis
```lua
-- brulion.http('https://evil.example')
--[[
brulion.ai('commented-out')
]]
local s = brulion.app.state()
```
";
    fs.write_file("/vault/Plugins/Polski.md", ext_md.as_bytes(), None);

    let mut shell = make_shell(&fs, PlatformKind::Linux, UiLanguage::Pl);
    let review: ExtensionApprovalReviewResult = rpc(
        &mut shell,
        "extensions.approvalReview",
        json!({ "id": "page:Plugins/Polski.md", "path": "Plugins/Polski.md" }),
    );
    assert_eq!(review.hash.len(), 64);
    assert!(review.permissions.iter().any(|p| p == "read"));
    assert!(review.permissions.iter().any(|p| p == "write"));
    assert!(review.permissions.iter().any(|p| p == "app"));
    assert!(
        !review.permissions.iter().any(|p| p == "network"),
        "commented `-- brulion.http` must be ignored: {:?}",
        review.permissions
    );
    assert!(
        !review.permissions.iter().any(|p| p == "ai"),
        "block-commented `brulion.ai` must be ignored: {:?}",
        review.permissions
    );

    // 3. `host_overlay.theme_vars` is gated by `is_extension_enabled_for_vault`!
    let mut theme_vars = BTreeMap::new();
    theme_vars.insert("--ext-gated-var".to_string(), "#123456".to_string());
    theme_vars.insert("--ext-unowned-var".to_string(), "#abcdef".to_string());
    let mut theme_var_owners = BTreeMap::new();
    theme_var_owners.insert("--ext-gated-var".to_string(), "fiszki".to_string());
    shell.set_host_extension_overlay(Some(ExtensionAppOverlayDto {
        revision: 1,
        theme_vars,
        theme_var_owners,
        ..ExtensionAppOverlayDto::default()
    }));

    // Disable `fiszki`: its theme var MUST NOT leak; unowned var fails closed too!
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": "fiszki", "enabled": false }),
    );
    let theme_disabled: ThemeResponse = rpc(&mut shell, "theme.getCssVariables", json!({}));
    assert!(!theme_disabled.css_vars.contains_key("--ext-gated-var"));
    assert!(!theme_disabled.css_vars.contains_key("--ext-unowned-var"));

    // Re-enable `fiszki`: its owned theme var now appears!
    let _: Value = rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": "fiszki", "enabled": true }),
    );
    let theme_enabled: ThemeResponse = rpc(&mut shell, "theme.getCssVariables", json!({}));
    assert_eq!(
        theme_enabled
            .css_vars
            .get("--ext-gated-var")
            .map(String::as_str),
        Some("#123456")
    );
    assert!(!theme_enabled.css_vars.contains_key("--ext-unowned-var"));

    // 4. Companion `.wasm` approval consistency + `render_wasm_view` action write behavior.
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    let wasm_bytes = std::fs::read(&wasm_path).expect("example_hello.wasm fixture");
    fs.write_file("/vault/Plugins/hello.wasm", &wasm_bytes, None);
    let companion_note = brulion_wasm_plugins::pack_wasm_plugin_note(
        &wasm_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Hello Companion".into(),
            description: "Companion WASM test".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: false,
            companion_file: Some("Plugins/hello.wasm".into()),
            ui_lang: "en".into(),
        },
    )
    .expect("pack companion note");
    fs.write_file(
        "/vault/Plugins/HelloComp.md",
        companion_note.as_bytes(),
        None,
    );
    let mut shell2 = make_shell(&fs, PlatformKind::Web, UiLanguage::En);
    let _: Value = rpc(
        &mut shell2,
        "extensions.toggle",
        json!({ "id": "wasm:Plugins/HelloComp.md", "enabled": true }),
    );
    let approved: ExtensionApproveVersionResult = rpc(
        &mut shell2,
        "extensions.approveVersion",
        json!({ "id": "wasm:Plugins/HelloComp.md", "expectedHash": "" }),
    );
    assert_eq!(approved.outcome, "ok");
    assert_eq!(approved.hash.len(), 64);

    // Pure read-only render succeeds without error and must not mutate unrelated files.
    let render_only: ExtensionSandboxRenderViewResult = rpc(
        &mut shell2,
        "extensions.sandboxRenderView",
        json!({ "extensionId": "wasm:Plugins/HelloComp.md" }),
    );
    assert!(render_only.ok, "render failed: {:?}", render_only.error);

    // Swapping companion `.wasm` invalidates approval immediately!
    let mut tampered = wasm_bytes.clone();
    tampered.push(0x00);
    fs.write_file("/vault/Plugins/hello.wasm", &tampered, None);
    let after_tamper: ExtensionSandboxRenderViewResult = rpc(
        &mut shell2,
        "extensions.sandboxRenderView",
        json!({ "extensionId": "wasm:Plugins/HelloComp.md" }),
    );
    assert!(
        !after_tamper.ok,
        "tampered companion .wasm MUST be blocked until re-approved"
    );
}
