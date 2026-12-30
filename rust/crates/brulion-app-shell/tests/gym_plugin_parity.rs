//! Comparison table and regression tests for `gym.*` RPCs (`brulion-app-shell/src/gym.rs`)
//! against the compiled `silownia.wasm` plugin (`plugins/silownia/`), plus `overrides: silownia`
//! and disabled-module gating.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_shell::{AppShell, PlatformKind, ShellConfig, UiLanguage};
use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::{Host, Variant, VariantMap, vtext};
use brulion_host::testing::FixedClock;
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::{MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{
    PackPluginOptions, WasmEngine, WasmLimits, builtin_wasm_plugin, json_to_variant,
    pack_wasm_plugin_note, variant_to_json,
};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const TODAY: Date = date(2026, 12, 17);
const NOW_MS: i64 = 1_797_530_400_000;

#[derive(Debug)]
struct TestVaultClock;

impl VaultClock for TestVaultClock {
    fn now_ms(&self) -> i64 {
        NOW_MS
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

fn make_fs(files: &[(&str, &str)]) -> MemFs {
    let fs = MemFs::new();
    assert!(fs.mkdir_p("/vault/journals"));
    for &(path, content) in files {
        assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
    }
    fs
}

fn open_shell(fs: &MemFs, language: UiLanguage) -> AppShell {
    let clock = Arc::new(FixedClock::new(TODAY.at(18, 0, 0, 0), NOW_MS));
    let mut shell = AppShell::new(
        Arc::new(fs.clone()),
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            time_zone: TimeZone::UTC,
            ..ShellConfig::default()
        },
    );
    shell.open_vault("/vault").expect("vault opens");
    shell
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e:?}"))
}

fn set_gym(shell: &mut AppShell, key: &str, value: Value) {
    rpc(
        shell,
        "extensions.setSetting",
        json!({ "extensionId": "silownia", "key": key, "value": value }),
    );
}

fn run_silownia_cmd(
    fs: &MemFs,
    lang: &str,
    unit: &str,
    rest: Option<i64>,
    command: &str,
    args: Value,
) -> (Value, Vec<(String, String)>) {
    let mut vault = Vault::new(
        "/vault",
        "/state",
        Arc::new(fs.clone()),
        Arc::new(TestVaultClock),
    );
    vault.open().expect("open vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for stat in vault.markdown_files() {
        if let Some(content) = vault.read_text(&stat.path) {
            index.update(&stat.path, &content);
        }
    }
    vault.take_events();

    let now = TODAY.at(18, 0, 0, 0);
    let host = Rc::new(RefCell::new(NotebookHost::new(
        Rc::new(RefCell::new(vault)),
        Rc::new(RefCell::new(index)),
        HostOptions {
            now: Some(Rc::new(move || now)),
            language: lang.to_string(),
            ui_language: lang.to_string(),
            dry_run: true,
            update_index: true,
            ..HostOptions::default()
        },
    )));
    if unit == "kg" || unit == "lb" {
        let _ = host
            .borrow_mut()
            .set_setting("silownia", "unit", &vtext(unit));
    }
    if let Some(r) = rest {
        let _ = host
            .borrow_mut()
            .set_setting("silownia", "rest", &Variant::Int(r));
    }

    let engine = WasmEngine::new();
    engine
        .start(
            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
            WasmLimits::default(),
        )
        .expect("start wasm engine");
    let mut plugin = builtin_wasm_plugin("silownia").expect("silownia.wasm embedded");
    if plugin.data.is_empty() {
        plugin.data = builtin_extension("silownia").data;
    }
    let loaded = engine.load(&plugin);
    assert!(loaded.ok(), "load silownia.wasm failed: {loaded:?}");

    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert(
        "args".into(),
        json_to_variant(&args).unwrap_or_else(|_| Variant::Map(VariantMap::new())),
    );
    let res = engine.run_command("silownia", command, &ctx);
    assert!(res.ok(), "silownia {command} failed: {}", res.error);
    let writes = host
        .borrow()
        .dry_writes()
        .iter()
        .map(|w| (w.path.clone(), w.after.clone()))
        .collect();
    (variant_to_json(&res.value), writes)
}

fn leb_u32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn leb_i64(mut v: i64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        let more = !((v >> 7 == 0 && (b & 0x40) == 0) || (v >> 7 == -1 && (b & 0x40) != 0));
        v >>= 7;
        out.push(if more { b | 0x80 } else { b });
        if !more {
            break;
        }
    }
}

fn push_section(wasm: &mut Vec<u8>, id: u8, body: &[u8]) {
    wasm.push(id);
    leb_u32(body.len() as u32, wasm);
    wasm.extend_from_slice(body);
}

fn push_name(out: &mut Vec<u8>, name: &str) {
    leb_u32(name.len() as u32, out);
    out.extend_from_slice(name.as_bytes());
}

fn push_func_body(out: &mut Vec<u8>, expr: &[u8]) {
    let mut body = vec![0x00]; // 0 local decls
    body.extend_from_slice(expr);
    body.push(0x0b); // end
    leb_u32(body.len() as u32, out);
    out.extend_from_slice(&body);
}

fn i64_const(val: i64) -> Vec<u8> {
    let mut out = vec![0x42];
    leb_i64(val, &mut out);
    out
}

/// Builds a minimal valid ABI v1 WASM plugin that returns `manifest_json` from `brulion_manifest`
/// and `resp_json` from every `brulion_call`.
fn build_override_wasm(manifest_json: &[u8], resp_json: &[u8]) -> Vec<u8> {
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

    // Type section: (i32) -> i32, () -> i64, (i32, i32) -> i64
    let types: &[u8] = &[
        0x03, 0x60, 0x01, 0x7f, 0x01, 0x7f, 0x60, 0x00, 0x01, 0x7e, 0x60, 0x02, 0x7f, 0x7f, 0x01,
        0x7e,
    ];
    push_section(&mut wasm, 1, types);
    push_section(&mut wasm, 3, &[0x03, 0x00, 0x01, 0x02]);
    // Memory: 1 page (64 KiB).
    push_section(&mut wasm, 5, &[0x01, 0x00, 0x01]);

    // Export memory, brulion_alloc, brulion_manifest, brulion_call.
    let mut exports = vec![0x04];
    push_name(&mut exports, "memory");
    exports.extend_from_slice(&[0x02, 0x00]);
    push_name(&mut exports, "brulion_alloc");
    exports.extend_from_slice(&[0x00, 0x00]);
    push_name(&mut exports, "brulion_manifest");
    exports.extend_from_slice(&[0x00, 0x01]);
    push_name(&mut exports, "brulion_call");
    exports.extend_from_slice(&[0x00, 0x02]);
    push_section(&mut wasm, 7, &exports);

    let manifest_ptr: u64 = 1024;
    let resp_ptr: u64 = 4096;
    let manifest_packed = ((manifest_ptr << 32) | (manifest_json.len() as u64)) as i64;
    let resp_packed = ((resp_ptr << 32) | (resp_json.len() as u64)) as i64;

    let mut code = vec![0x03];
    // brulion_alloc(len) -> 16384 (enough scratch space inside the 64 KiB page)
    push_func_body(&mut code, &[0x41, 0x80, 0x80, 0x01]);
    push_func_body(&mut code, &i64_const(manifest_packed));
    push_func_body(&mut code, &i64_const(resp_packed));
    push_section(&mut wasm, 10, &code);

    let mut data = vec![0x02];
    data.push(0x00);
    data.push(0x41);
    leb_i64(manifest_ptr as i64, &mut data);
    data.push(0x0b);
    leb_u32(manifest_json.len() as u32, &mut data);
    data.extend_from_slice(manifest_json);

    data.push(0x00);
    data.push(0x41);
    leb_i64(resp_ptr as i64, &mut data);
    data.push(0x0b);
    leb_u32(resp_json.len() as u32, &mut data);
    data.extend_from_slice(resp_json);
    push_section(&mut wasm, 11, &data);

    wasm
}

fn approx_eq(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

fn compare_summary_case(
    name: &str,
    files: &[(&str, &str)],
    lang: UiLanguage,
    lang_code: &str,
    unit: &str,
    rest: Option<i64>,
    weeks: u32,
) {
    let fs = make_fs(files);
    let mut shell = open_shell(&fs, lang);
    set_gym(&mut shell, "unit", json!(unit));
    if let Some(r) = rest {
        set_gym(&mut shell, "rest", json!(r));
    }

    let rpc_summary = rpc(
        &mut shell,
        "gym.summary",
        json!({ "unit": unit, "weeks": weeks }),
    );
    let (plugin_summary, _) = run_silownia_cmd(
        &fs,
        lang_code,
        unit,
        rest,
        "summary",
        json!({ "date": "2026-12-17", "unit": unit, "weeks": weeks }),
    );

    assert_eq!(
        rpc_summary["today"], plugin_summary["today"],
        "{name}: today"
    );
    assert_eq!(rpc_summary["unit"], plugin_summary["unit"], "{name}: unit");
    assert_eq!(
        rpc_summary["restSeconds"], plugin_summary["restSeconds"],
        "{name}: restSeconds"
    );

    // Workouts comparison (today + recent).
    for field in ["todayWorkouts", "recentWorkouts"] {
        let r_ws = rpc_summary[field].as_array().unwrap();
        let p_ws = plugin_summary[field].as_array().unwrap();
        assert_eq!(r_ws.len(), p_ws.len(), "{name}: {field}.len");
        for (i, (rw, pw)) in r_ws.iter().zip(p_ws.iter()).enumerate() {
            assert_eq!(rw["date"], pw["date"], "{name}: {field}[{i}].date");
            assert_eq!(rw["pageId"], pw["pageId"], "{name}: {field}[{i}].pageId");
            assert_eq!(rw["title"], pw["title"], "{name}: {field}[{i}].title");
            assert_eq!(
                rw["restSeconds"], pw["restSeconds"],
                "{name}: {field}[{i}].restSeconds"
            );
            assert_eq!(
                rw["totalSets"], pw["totalSets"],
                "{name}: {field}[{i}].totalSets"
            );
            assert!(
                approx_eq(
                    rw["totalVolume"].as_f64().unwrap(),
                    pw["totalVolume"].as_f64().unwrap(),
                    0.2
                ),
                "{name}: {field}[{i}].totalVolume rpc={} plugin={}",
                rw["totalVolume"],
                pw["totalVolume"]
            );
            let r_exs = rw["exercises"].as_array().unwrap();
            let p_exs = pw["exercises"].as_array().unwrap();
            assert_eq!(
                r_exs.len(),
                p_exs.len(),
                "{name}: {field}[{i}].exercises.len"
            );
            for (j, (re, pe)) in r_exs.iter().zip(p_exs.iter()).enumerate() {
                assert_eq!(re["name"], pe["name"], "{name}: {field}[{i}].ex[{j}].name");
                assert_eq!(re["done"], pe["done"], "{name}: {field}[{i}].ex[{j}].done");
                assert_eq!(re["line"], pe["line"], "{name}: {field}[{i}].ex[{j}].line");
                assert_eq!(
                    re["sets"].as_array().unwrap().len(),
                    pe["sets"].as_array().unwrap().len(),
                    "{name}: {field}[{i}].ex[{j}].sets.len"
                );
                assert_eq!(
                    re.get("catalogId"),
                    pe.get("catalogId"),
                    "{name}: {field}[{i}].ex[{j}].catalogId"
                );
                assert_eq!(
                    re.get("pictures"),
                    pe.get("pictures"),
                    "{name}: {field}[{i}].ex[{j}].pictures"
                );
                assert_eq!(
                    re.get("media"),
                    pe.get("media"),
                    "{name}: {field}[{i}].ex[{j}].media"
                );
            }
        }
    }

    // Plans comparison.
    let r_plans = rpc_summary["plans"].as_array().unwrap();
    let p_plans = plugin_summary["plans"].as_array().unwrap();
    assert_eq!(r_plans.len(), p_plans.len(), "{name}: plans.len");
    for (i, (rp, pp)) in r_plans.iter().zip(p_plans.iter()).enumerate() {
        assert_eq!(rp["pageId"], pp["pageId"], "{name}: plans[{i}].pageId");
        assert_eq!(rp["title"], pp["title"], "{name}: plans[{i}].title");
        assert_eq!(
            rp["restSeconds"], pp["restSeconds"],
            "{name}: plans[{i}].restSeconds"
        );
        let r_pe = rp["exercises"].as_array().unwrap();
        let p_pe = pp["exercises"].as_array().unwrap();
        assert_eq!(r_pe.len(), p_pe.len(), "{name}: plans[{i}].exercises.len");
        for (j, (re, pe)) in r_pe.iter().zip(p_pe.iter()).enumerate() {
            assert_eq!(re["name"], pe["name"], "{name}: plans[{i}].ex[{j}].name");
            assert_eq!(
                re["targetSets"], pe["targetSets"],
                "{name}: plans[{i}].ex[{j}].targetSets"
            );
            assert_eq!(
                re["targetReps"], pe["targetReps"],
                "{name}: plans[{i}].ex[{j}].targetReps"
            );
            assert_eq!(
                re["suggestedWeight"], pe["suggestedWeight"],
                "{name}: plans[{i}].ex[{j}].suggestedWeight"
            );
        }
    }

    // Weigh-ins comparison.
    let r_w = rpc_summary["weighIns"].as_array().unwrap();
    let p_w = plugin_summary["weighIns"].as_array().unwrap();
    assert_eq!(r_w.len(), p_w.len(), "{name}: weighIns.len");
    for (i, (rw, pw)) in r_w.iter().zip(p_w.iter()).enumerate() {
        assert_eq!(rw["date"], pw["date"], "{name}: weighIns[{i}].date");
        assert_eq!(rw["note"], pw["note"], "{name}: weighIns[{i}].note");
        assert!(
            approx_eq(
                rw["weight"].as_f64().unwrap(),
                pw["weight"].as_f64().unwrap(),
                0.2
            ),
            "{name}: weighIns[{i}].weight rpc={} plugin={}",
            rw["weight"],
            pw["weight"]
        );
        assert!(
            approx_eq(
                rw["trend"].as_f64().unwrap(),
                pw["trend"].as_f64().unwrap(),
                0.2
            ),
            "{name}: weighIns[{i}].trend rpc={} plugin={}",
            rw["trend"],
            pw["trend"]
        );
        assert_eq!(
            rw.get("bodyFatPct"),
            pw.get("bodyFatPct"),
            "{name}: weighIns[{i}].bodyFatPct"
        );
    }

    // Progress comparison.
    let r_prog = rpc_summary["progress"].as_array().unwrap();
    let p_prog = plugin_summary["progress"].as_array().unwrap();
    assert_eq!(r_prog.len(), p_prog.len(), "{name}: progress.len");
    for (i, (rp, pp)) in r_prog.iter().zip(p_prog.iter()).enumerate() {
        assert_eq!(rp["name"], pp["name"], "{name}: progress[{i}].name");
        assert_eq!(
            rp["sessions"], pp["sessions"],
            "{name}: progress[{i}].sessions"
        );
        assert_eq!(
            rp["lastDate"], pp["lastDate"],
            "{name}: progress[{i}].lastDate"
        );
        assert_eq!(
            rp["prWeight"], pp["prWeight"],
            "{name}: progress[{i}].prWeight"
        );
        assert_eq!(rp["pr1rm"], pp["pr1rm"], "{name}: progress[{i}].pr1rm");
    }

    // Volume comparison.
    let r_vol = rpc_summary["volume"].as_array().unwrap();
    let p_vol = plugin_summary["volume"].as_array().unwrap();
    assert_eq!(r_vol.len(), p_vol.len(), "{name}: volume.len");
    for (i, (rv, pv)) in r_vol.iter().zip(p_vol.iter()).enumerate() {
        assert_eq!(rv["muscle"], pv["muscle"], "{name}: volume[{i}].muscle");
        assert_eq!(
            rv["thisWeekSets"], pv["thisWeekSets"],
            "{name}: volume[{i}].thisWeekSets"
        );
        assert!(
            approx_eq(
                rv["thisWeekVolume"].as_f64().unwrap(),
                pv["thisWeekVolume"].as_f64().unwrap(),
                0.2
            ),
            "{name}: volume[{i}].thisWeekVolume rpc={} plugin={}",
            rv["thisWeekVolume"],
            pv["thisWeekVolume"]
        );
    }

    // Catalog length & pictures parity.
    assert_eq!(
        rpc_summary["catalog"].as_array().unwrap().len(),
        plugin_summary["catalog"].as_array().unwrap().len(),
        "{name}: catalog.len"
    );
}

#[test]
fn comparison_table_workouts_plans_weigh_ins_polish_and_english() {
    let polish_files: &[(&str, &str)] = &[
        (
            "Trening A.md",
            "tags:: plan-treningowy\nprzerwa:: 3 min\n\n- [[Przysiad]] 3×5\n- [[Wyciskanie leżąc]] 3×5\n- [[Wiosłowanie sztangą]] 3×5\n",
        ),
        (
            "Trening B.md",
            "#plan-treningowy\n\n- [[Martwy ciąg]] 1×5\n  progresja:: +5 kg\n- [[Podciąganie]] MC 3×8\n",
        ),
        (
            "journals/2026-12-10.md",
            "- 82,4 kg 17,5 % rano #waga\n- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 97,5 kg 3×5\n  - [x] [[Wyciskanie leżąc]] 75 kg × 5, 5, 4 @8,5\n  - [-] [[Martwy ciąg]] 120 kg 1×5\n",
        ),
        (
            "journals/2026-12-15.md",
            "- 82,1 kg 17,2 % #waga\n- Trening B #trening\n  plan:: [[Trening B]]\n  - [x] [[Martwy ciąg]] 125 kg 1×5\n  - [x] [[Podciąganie]] MC × 8, 7, 6\n",
        ),
        (
            "journals/2026-12-17.md",
            "- 81,9 kg po kawie #waga\n- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 100 kg 3×5\n  - [ ] [[Wiosłowanie sztangą]] 62,5 kg 3×5\n```\n- Fałszywy trening #trening\n  - [x] [[Przysiad]] 999 kg 1×1\n```\n",
        ),
        (
            "Ćwiczenia/Przysiad.md",
            "katalog:: back-squat\nvideo:: https://youtu.be/abc\n",
        ),
    ];

    let english_files: &[(&str, &str)] = &[
        (
            "Upper.md",
            "tags:: workout-plan\nrest:: 2 min\n\n- [[Bench Press]] 3x5\n- [[Barbell Row]] 3x8\n",
        ),
        (
            "journals/2026-12-14.md",
            "- 180.5 lb 15% morning #weight\n- Upper #workout\n  plan:: [[Upper]]\n  - [x] [[Bench Press]] 185 lb 3x5\n  - [x] [[Barbell Row]] 135 lb 3x8\n",
        ),
        (
            "journals/2026-12-17.md",
            "- 179.8 lb #weight\n- Upper #workout\n  plan:: [[Upper]]\n  - [x] [[Bench Press]] 190 lb 3x5\n  - [x] [[Running]] 5 km 26:30\n",
        ),
    ];

    type SummaryCase<'a> = (
        &'a str,
        &'a [(&'a str, &'a str)],
        UiLanguage,
        &'a str,
        &'a str,
        Option<i64>,
        u32,
    );
    let cases: &[SummaryCase<'_>] = &[
        (
            "pl-kg",
            polish_files,
            UiLanguage::Pl,
            "pl",
            "kg",
            Some(120),
            6,
        ),
        (
            "pl-lb",
            polish_files,
            UiLanguage::Pl,
            "pl",
            "lb",
            Some(150),
            6,
        ),
        (
            "en-lb",
            english_files,
            UiLanguage::En,
            "en",
            "lb",
            Some(90),
            4,
        ),
        (
            "en-kg",
            english_files,
            UiLanguage::En,
            "en",
            "kg",
            Some(120),
            4,
        ),
    ];

    for &(name, files, lang, lang_code, unit, rest, weeks) in cases {
        compare_summary_case(name, files, lang, lang_code, unit, rest, weeks);
    }
}

#[test]
fn comparison_table_mutations_match_plugin_writes() {
    let base: &[(&str, &str)] = &[
        (
            "Trening A.md",
            "tags:: plan-treningowy\nprzerwa:: 3 min\n\n- [[Przysiad]] 3×5\n- [[Wiosłowanie]] 3×8\n",
        ),
        (
            "journals/2026-12-17.md",
            "- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 100 kg 3×5\n  - [ ] [[Wiosłowanie]] 60 kg 3×8\n",
        ),
    ];

    // 1. logSet
    let fs_rpc = make_fs(base);
    let mut shell = open_shell(&fs_rpc, UiLanguage::Pl);
    rpc(
        &mut shell,
        "gym.logSet",
        json!({ "exercise": "Wiosłowanie", "weight": 62.5, "reps": 8, "setsCount": 3 }),
    );
    let rpc_after =
        String::from_utf8(fs_rpc.file("/vault/journals/2026-12-17.md").unwrap()).unwrap();

    let fs_plugin = make_fs(base);
    let (_, plugin_writes) = run_silownia_cmd(
        &fs_plugin,
        "pl",
        "kg",
        Some(120),
        "log-set",
        json!({ "exercise": "Wiosłowanie", "weight": 62.5, "reps": 8, "setsCount": 3, "date": "2026-12-17" }),
    );
    assert_eq!(plugin_writes.len(), 1);
    assert_eq!(rpc_after, plugin_writes[0].1, "logSet markdown mismatch");

    // 2. logWeight
    let fs_rpc = make_fs(base);
    let mut shell = open_shell(&fs_rpc, UiLanguage::Pl);
    rpc(
        &mut shell,
        "gym.logWeight",
        json!({ "weight": 82.5, "bodyFatPct": 16.5, "note": "rano ąćęłńóśźż" }),
    );
    let rpc_after =
        String::from_utf8(fs_rpc.file("/vault/journals/2026-12-17.md").unwrap()).unwrap();

    let fs_plugin = make_fs(base);
    let (_, plugin_writes) = run_silownia_cmd(
        &fs_plugin,
        "pl",
        "kg",
        Some(120),
        "weight",
        json!({ "weight": 82.5, "bodyFatPct": 16.5, "note": "rano ąćęłńóśźż", "date": "2026-12-17" }),
    );
    assert_eq!(plugin_writes.len(), 1);
    assert_eq!(rpc_after, plugin_writes[0].1, "logWeight markdown mismatch");

    // 3. startPlan
    let fs_rpc = make_fs(base);
    let mut shell = open_shell(&fs_rpc, UiLanguage::Pl);
    rpc(
        &mut shell,
        "gym.startPlan",
        json!({ "planPageId": "Trening A.md" }),
    );
    let rpc_after =
        String::from_utf8(fs_rpc.file("/vault/journals/2026-12-17.md").unwrap()).unwrap();

    let fs_plugin = make_fs(base);
    let (_, plugin_writes) = run_silownia_cmd(
        &fs_plugin,
        "pl",
        "kg",
        Some(120),
        "start-plan",
        json!({ "planPageId": "Trening A.md", "date": "2026-12-17" }),
    );
    assert_eq!(plugin_writes.len(), 1);
    assert_eq!(rpc_after, plugin_writes[0].1, "startPlan markdown mismatch");

    // 4. toggleExercise
    let fs_rpc = make_fs(base);
    let mut shell = open_shell(&fs_rpc, UiLanguage::Pl);
    rpc(
        &mut shell,
        "gym.toggleExercise",
        json!({ "pageId": "journals/2026-12-17.md", "line": 3, "done": true }),
    );
    let rpc_after =
        String::from_utf8(fs_rpc.file("/vault/journals/2026-12-17.md").unwrap()).unwrap();

    let fs_plugin = make_fs(base);
    let (_, plugin_writes) = run_silownia_cmd(
        &fs_plugin,
        "pl",
        "kg",
        Some(120),
        "toggle-exercise",
        json!({ "pageId": "journals/2026-12-17.md", "line": 3, "done": true }),
    );
    assert_eq!(plugin_writes.len(), 1);
    assert_eq!(
        rpc_after, plugin_writes[0].1,
        "toggleExercise markdown mismatch"
    );
}

#[test]
fn approved_overrides_silownia_plugin_answers_gym_summary() {
    let manifest = br#"{"id":"custom-gym","name":"Custom Gym","permissions":["write"],"commands":[{"name":"summary","palette":false}]}"#;
    let resp = json!({
        "ok": true,
        "value": {
            "ok": true,
            "today": "2026-12-17",
            "unit": "lb",
            "restSeconds": 777,
            "todayWorkouts": [],
            "recentWorkouts": [],
            "plans": [],
            "progress": [],
            "volume": [],
            "weighIns": [],
            "catalog": []
        }
    });
    let resp_bytes = serde_json::to_vec(&resp).unwrap();
    let wasm = build_override_wasm(manifest, &resp_bytes);
    let note_md = pack_wasm_plugin_note(
        &wasm,
        &PackPluginOptions {
            title: "Custom Gym".into(),
            description: "Overrides built-in silownia".into(),
            permissions: vec!["write".into()],
            overrides: "silownia".into(),
            gzip: true,
            companion_file: None,
            ui_lang: "en".into(),
        },
    )
    .expect("pack override note");

    let fs = make_fs(&[("Plugins/CustomGym.md", &note_md)]);
    let mut shell = open_shell(&fs, UiLanguage::En);

    // Before approval, built-in silownia still answers (unapproved override never runs).
    let before = rpc(&mut shell, "gym.summary", json!({}));
    assert_eq!(before["restSeconds"], 120);

    // Approve the overriding plugin note on this device.
    let review = rpc(
        &mut shell,
        "extensions.approvalReview",
        json!({ "id": "wasm:Plugins/CustomGym.md" }),
    );
    let hash = review["hash"].as_str().expect("hash").to_string();
    rpc(
        &mut shell,
        "extensions.approveVersion",
        json!({
            "id": "wasm:Plugins/CustomGym.md",
            "expectedHash": hash,
            "enable": true
        }),
    );

    // Now the approved override answers `gym.summary`.
    let after = rpc(&mut shell, "gym.summary", json!({}));
    assert_eq!(after["restSeconds"], 777, "override did not run: {after}");
    assert_eq!(after["unit"], "lb");
}

#[test]
fn disabled_silownia_refuses_all_six_gym_rpcs() {
    let fs = make_fs(&[(
        "journals/2026-12-17.md",
        "- Trening #trening\n  - [ ] [[Przysiad]] 60 kg\n",
    )]);
    let mut shell = open_shell(&fs, UiLanguage::En);
    rpc(
        &mut shell,
        "extensions.toggle",
        json!({ "id": "silownia", "enabled": false }),
    );

    let cases = [
        ("gym.summary", json!({})),
        (
            "gym.logSet",
            json!({ "exercise": "Squat", "weight": 60, "reps": 5 }),
        ),
        ("gym.startPlan", json!({ "planPageId": "Plan.md" })),
        (
            "gym.toggleExercise",
            json!({ "pageId": "journals/2026-12-17.md", "line": 1 }),
        ),
        ("gym.logWeight", json!({ "weight": 80 })),
        ("gym.exercises", json!({ "query": "squat" })),
    ];
    for (method, params) in cases {
        let err = shell.handle_rpc(method, params).expect_err(&format!(
            "{method} should be refused when silownia is disabled"
        ));
        assert!(
            err.message.to_lowercase().contains("disabled")
                || err.message.to_lowercase().contains("wyłączone"),
            "{method}: unexpected error {err:?}"
        );
    }
}
