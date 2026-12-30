//! Wave B delegation tests for `habits.*` RPCs running through `nawyki.wasm` (and approved
//! `overrides: nawyki` user WASM plugin pages).

#![forbid(unsafe_code)]

mod habit_harness;

use std::collections::BTreeSet;
use std::sync::Arc;

use brulion_app_shell::{
    AppShell, HabitScheduleKind, HabitsSummaryResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::MemFs;
use brulion_wasm_plugins::wasm_plugin_hash;
use habit_harness::{STORE, TODAY, find_habit, put, rpc, summary};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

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

    // Type section (id=1): 5 function types.
    // 0: () -> i32
    // 1: (i32) -> i32
    // 2: (i32, i32) -> ()
    // 3: () -> i64
    // 4: (i32, i32) -> i64
    let mut types = Vec::new();
    push_uleb128(&mut types, 5);
    types.extend_from_slice(&[0x60, 0, 1, 0x7f]);
    types.extend_from_slice(&[0x60, 1, 0x7f, 1, 0x7f]);
    types.extend_from_slice(&[0x60, 2, 0x7f, 0x7f, 0]);
    types.extend_from_slice(&[0x60, 0, 1, 0x7e]);
    types.extend_from_slice(&[0x60, 2, 0x7f, 0x7f, 1, 0x7e]);
    push_section(&mut wasm, 1, &types);

    // Function section (id=3)
    let funcs = [5, 0, 1, 2, 3, 4];
    push_section(&mut wasm, 3, &funcs);

    // Memory section (id=5): min 1 page (64 KiB)
    let mem = [1, 0x00, 1];
    push_section(&mut wasm, 5, &mem);

    // Global section (id=6): mutable bump pointer starting at 8192
    let mut globals = vec![1, 0x7f, 0x01, 0x41];
    let mut s = 8192_i64;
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
    push_uleb128(&mut exports, 6);
    push_name(&mut exports, "memory");
    exports.extend_from_slice(&[0x02, 0]);
    for (idx, name) in [
        "brulion_abi_version",
        "brulion_alloc",
        "brulion_dealloc",
        "brulion_manifest",
        "brulion_call",
    ]
    .into_iter()
    .enumerate()
    {
        push_name(&mut exports, name);
        exports.push(0x00);
        push_uleb128(&mut exports, idx as u32);
    }
    push_section(&mut wasm, 7, &exports);

    // Code section (id=10)
    let encode_i64 = |out: &mut Vec<u8>, mut val: i64| {
        out.push(0x42); // i64.const
        loop {
            let mut byte = (val & 0x7f) as u8;
            val >>= 7;
            let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
            if !done {
                byte |= 0x80;
            }
            out.push(byte);
            if done {
                break;
            }
        }
    };

    let mut bodies: Vec<Vec<u8>> = Vec::new();
    // 0: brulion_abi_version() -> 1
    bodies.push(vec![0, 0x41, 0x01, 0x0b]);
    // 1: brulion_alloc(len) -> bump pointer
    bodies.push(vec![
        0, 0x23, 0x00, // global.get 0
        0x23, 0x00, // global.get 0
        0x20, 0x00, // local.get 0
        0x6a, // i32.add
        0x24, 0x00, // global.set 0
        0x0b, // end
    ]);
    // 2: brulion_dealloc(ptr, len) -> ()
    bodies.push(vec![0, 0x0b]);
    // 3: brulion_manifest() -> packed (ptr, len)
    let mut b3 = vec![0];
    encode_i64(&mut b3, manifest_packed);
    b3.push(0x0b);
    bodies.push(b3);
    // 4: brulion_call(ptr, len) -> packed (ptr, len)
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
        data.push(0x00); // active segment, memory 0
        data.push(0x41); // i32.const
        push_uleb128(&mut data, offset);
        data.push(0x0b);
        push_uleb128(&mut data, bytes.len() as u32);
        data.extend_from_slice(bytes);
    }
    push_section(&mut wasm, 11, &data);

    wasm
}

fn open_shell(files: &[(&str, &str)], lang: UiLanguage) -> (AppShell, MemFs) {
    let fs = MemFs::new();
    let clock = FixedClock::new(TODAY.at(10, 0, 0, 0), 1_797_847_200_000);
    let config = ShellConfig {
        platform: PlatformKind::Linux,
        language: lang,
        time_zone: TimeZone::UTC,
        ..ShellConfig::default()
    };
    let mut shell = AppShell::new(Arc::new(fs.clone()), Arc::new(clock), config);
    rpc(
        &mut shell,
        "vault.create",
        json!({ "name": "Zeszyt", "path": "/vault" }),
    );
    for &(path, text) in files {
        put(&fs, path, text);
    }
    rpc(&mut shell, "vault.open", json!({ "path": "/vault" }));
    (shell, fs)
}

fn override_plugin_note(manifest_json: &str, call_reply_json: &str) -> (String, String) {
    let wasm = build_static_override_wasm(manifest_json, call_reply_json);
    let b64 = encode_base64(&wasm);
    let hash = wasm_plugin_hash(&wasm, &["write".to_string()]);
    let note = format!(
        "---\ntags: [plugin, wasm]\noverrides: nawyki\npermissions: [write]\n---\n\n# Moje nawyki\n\n```wasm\n{b64}\n```\n"
    );
    (note, hash)
}

#[test]
fn overriding_nawyki_wasm_page_changes_habits_summary() {
    let manifest = json!({
        "id": "nawyki",
        "name": "Moje nawyki",
        "permissions": ["write"],
        "commands": [
            { "name": "list", "palette": false },
            { "name": "set", "palette": false },
            { "name": "schedule", "palette": false },
            { "name": "stats", "palette": false }
        ]
    })
    .to_string();
    let reply = json!({
        "ok": true,
        "value": {
            "date": "2026-12-22",
            "habits": [{
                "id": "hab-custom-override",
                "name": "Nadpisany nawyk ąćęłńóśźż",
                "key": "nadpisany nawyk acelnoz",
                "schedule": "codziennie",
                "scheduleText": "codziennie",
                "valid": true,
                "today": { "date": "2026-12-22", "mark": "done", "due": false },
                "streak": { "current": 42, "longest": 99, "unit": "days" },
                "rate": 0.87,
                "completedDates": ["2026-12-22"],
                "skippedDates": [],
                "days": [
                    { "date": "2026-12-22", "state": "done" }
                ]
            }],
            "undefined": []
        }
    })
    .to_string();
    let (note, _hash) = override_plugin_note(&manifest, &reply);

    let (mut shell, _fs) = open_shell(
        &[
            ("Nawyki.md", "- Medytacja\n  habit:: codziennie\n"),
            ("Plugins/Moje nawyki.md", &note),
        ],
        UiLanguage::Pl,
    );

    // Before approval: unapproved override MUST NOT run.
    let before = summary(&mut shell);
    assert_eq!(before.habits.len(), 1);
    assert_eq!(before.habits[0].name, "Medytacja");

    // Approve the override page for this device using the hash returned by approvalReview.
    let review = rpc(
        &mut shell,
        "extensions.approvalReview",
        json!({
            "id": "wasm:Plugins/Moje nawyki.md",
            "path": "Plugins/Moje nawyki.md"
        }),
    );
    let review_hash = review["hash"]
        .as_str()
        .expect("approvalReview must return hash");
    let approved = rpc(
        &mut shell,
        "extensions.approveVersion",
        json!({
            "id": "wasm:Plugins/Moje nawyki.md",
            "path": "Plugins/Moje nawyki.md",
            "expectedHash": review_hash,
            "enable": true
        }),
    );
    assert_eq!(approved["outcome"], "ok", "approval failed: {approved}");

    // After approval: `habits.summary` runs the overriding plugin instead of built-in data.
    let after = summary(&mut shell);
    assert_eq!(after.file_problem, None);
    assert_eq!(after.habits.len(), 1);
    assert_eq!(after.habits[0].id, "hab-custom-override");
    assert_eq!(after.habits[0].name, "Nadpisany nawyk ąćęłńóśźż");
    assert_eq!(after.habits[0].streak, 42);
    assert_eq!(after.habits[0].best_streak, 99);
    assert_eq!(after.habits[0].completion_rate, Some(87));
    assert!(after.habits[0].completed_today);
}

#[test]
fn disabled_nawyki_module_refuses_all_six_habits_rpcs() {
    let (mut shell, _fs) = open_shell(
        &[("Nawyki.md", "- Medytacja\n  habit:: codziennie\n")],
        UiLanguage::Pl,
    );
    rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": "nawyki", "enabled": false }),
    );
    for (method, params) in [
        ("habits.summary", json!({})),
        ("habits.toggle", json!({ "habitId": "hab-1" })),
        ("habits.create", json!({ "name": "Spacer" })),
        (
            "habits.update",
            json!({ "habitId": "hab-1", "name": "Joga" }),
        ),
        ("habits.delete", json!({ "habitId": "hab-1" })),
        ("habits.log", json!({ "habitId": "hab-1", "state": "done" })),
    ] {
        let err = shell
            .handle_rpc(method, params)
            .expect_err(&format!("{method} must be refused when nawyki is disabled"));
        assert!(
            !err.message.is_empty(),
            "{method} returned empty error message"
        );
    }
}

#[test]
fn syntax_md_habits_parity_table_pl_and_en() {
    let notes_pl = [
        (
            "Nawyki.md",
            "\
- Ćwiczenia żółć
  habit:: codziennie
  start:: 2026-12-16
- Co dwa dni ąćęłńóśźż
  habit:: co 2 dni
  start:: 2026-12-16
- Dni tygodnia
  habit:: pn, śr, pt
  start:: 2026-12-14
- Robocze
  habit:: w dni robocze
  start:: 2026-12-14
- Piętnasty
  habit:: co miesiąc 15.
  start:: 2026-12-01
- Ostatni
  habit:: co miesiąc ostatniego
  start:: 2026-11-01
- Trzy razy
  habit:: 3 razy w tygodniu
  start:: 2026-12-14
- Pięć na dwa
  habit:: 5 razy na 2 tygodnie
  start:: 2026-12-14
- Po wykonaniu
  habit:: co miesiąc 15. po wykonaniu
  start:: 2026-12-01
- Błędny
  habit:: co drugi wtorek
- Za dużo
  habit:: 8 razy w tygodniu
",
        ),
        (
            "journals/2026-12-16.md",
            "\
- [x] Ćwiczenia żółć #nawyk
- [x] Co dwa dni ąćęłńóśźż #nawyk
- [x] Dni tygodnia #nawyk
- [x] Trzy razy #nawyk
",
        ),
        (
            "journals/2026-12-18.md",
            "\
- [x] Ćwiczenia żółć #nawyk
- [x] Co dwa dni ąćęłńóśźż #nawyk
- [-] Dni tygodnia #nawyk
- [x] Trzy razy #nawyk
",
        ),
        (
            "journals/2026-12-20.md",
            "\
- [x] Co dwa dni ąćęłńóśźż #nawyk
- [x] Trzy razy #nawyk
",
        ),
    ];

    let (mut shell_pl, _fs) = open_shell(&notes_pl, UiLanguage::Pl);
    let sum_pl: HabitsSummaryResult = summary(&mut shell_pl);
    assert_eq!(sum_pl.file_problem, None);

    assert_eq!(
        find_habit(&sum_pl, "Ćwiczenia żółć").schedule_kind,
        HabitScheduleKind::Daily
    );
    assert_eq!(find_habit(&sum_pl, "Co dwa dni ąćęłńóśźż").streak, 3);
    assert_eq!(find_habit(&sum_pl, "Dni tygodnia").streak, 0);
    assert_eq!(find_habit(&sum_pl, "Dni tygodnia").best_streak, 1);
    assert_eq!(
        find_habit(&sum_pl, "Dni tygodnia").skipped_dates,
        vec!["2026-12-18"]
    );
    assert_eq!(find_habit(&sum_pl, "Robocze").weekdays, vec![1, 2, 3, 4, 5]);
    assert_eq!(find_habit(&sum_pl, "Piętnasty").month_day, Some(15));
    assert_eq!(find_habit(&sum_pl, "Ostatni").month_day, Some(0));
    assert_eq!(find_habit(&sum_pl, "Trzy razy").streak, 1);
    assert_eq!(find_habit(&sum_pl, "Pięć na dwa").schedule_times, Some(5));
    assert_eq!(find_habit(&sum_pl, "Po wykonaniu").month_day, Some(15));
    assert_eq!(
        find_habit(&sum_pl, "Błędny").schedule_kind,
        HabitScheduleKind::Invalid
    );
    assert_eq!(
        find_habit(&sum_pl, "Za dużo").schedule_kind,
        HabitScheduleKind::Invalid
    );

    let notes_en = [
        (
            "Habits.md",
            "\
- Reading
  habit:: every day
  start:: 2026-12-20
- Cardio
  habit:: every 3 days
  start:: 2026-12-16
- Strength
  habit:: mon, fri
  start:: 2026-12-14
- Workdays
  habit:: every weekday
  start:: 2026-12-14
- Bills
  habit:: every month on the 15th
  start:: 2026-12-01
- Review
  habit:: twice a month
  start:: 2026-12-01
- Broken
  habit:: every month on the 2nd Tuesday
",
        ),
        ("journals/2026-12-20.md", "- [x] Reading #habit\n"),
        ("journals/2026-12-21.md", "- [x] Reading #habit\n"),
        ("journals/2026-12-22.md", "- [x] Reading #habit\n"),
    ];

    let (mut shell_en, _fs) = open_shell(&notes_en, UiLanguage::En);
    let sum_en = summary(&mut shell_en);
    assert_eq!(find_habit(&sum_en, "Reading").streak, 3);
    assert_eq!(find_habit(&sum_en, "Cardio").schedule_interval, Some(3));
    assert_eq!(find_habit(&sum_en, "Strength").weekdays, vec![1, 5]);
    assert_eq!(
        find_habit(&sum_en, "Workdays").weekdays,
        vec![1, 2, 3, 4, 5]
    );
    assert_eq!(find_habit(&sum_en, "Bills").month_day, Some(15));
    assert_eq!(find_habit(&sum_en, "Review").schedule_times, Some(2));
    assert_eq!(
        find_habit(&sum_en, "Broken").schedule_kind,
        HabitScheduleKind::Invalid
    );

    // File-only ticks and openDates in `.brulion/habits.json` stay preserved.
    let store = json!({
        "habits": [{
            "id": "hab-file-only",
            "name": "Pływanie łódką ąćęłńóśźż",
            "targetPerWeek": 7,
            "scheduleKind": "daily",
            "weekdays": [],
            "kind": "boolean",
            "completedDates": ["2026-12-19", "2026-12-20"],
            "skippedDates": [],
            "openDates": { "2026-12": "18" },
            "valuesByDate": {}
        }]
    })
    .to_string();
    let (mut shell_store, fs_store) = open_shell(
        &[
            (STORE, &store),
            ("journals/2026-12-18.mdenc", "encrypted-placeholder"),
        ],
        UiLanguage::Pl,
    );
    let sum_store = summary(&mut shell_store);
    let h = find_habit(&sum_store, "Pływanie łódką ąćęłńóśźż");
    let done: BTreeSet<&str> = h.completed_dates.iter().map(String::as_str).collect();
    assert_eq!(done, BTreeSet::from(["2026-12-19", "2026-12-20"]));
    // Start is 2026-12-18 (from openDates) -> 18 missed, 19 done, 20 done, 21 missed, 22 pending => 2/4 = 50%.
    assert_eq!(h.completion_rate, Some(50));
    let raw_store: Value =
        serde_json::from_slice(&fs_store.file(&format!("/vault/{STORE}")).unwrap()).unwrap();
    assert_eq!(raw_store["habits"][0]["completedDates"][0], "2026-12-19");
}
