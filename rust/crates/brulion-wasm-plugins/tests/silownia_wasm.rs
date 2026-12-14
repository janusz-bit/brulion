//! End-to-end integration tests for the Rust WebAssembly port of Brulion's built-in Gym Log plugin
//! (`plugins/silownia/` -> `silownia.wasm`) running inside `WasmEngine` over `NotebookHost`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use brulion_extensions::builtin::builtin_extension;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::viewtree::{LineContent, parse_view};
use brulion_extensions::{
    CallResult, Host, Status, Variant, VariantExt, VariantMap, resolved_data, vmap, vtext,
};
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin};
use jiff::Span;
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

const ID: &str = "silownia";

const SAMPLE_NOTES: &[(&str, &str)] = &[
    (
        "Trening A.md",
        "tags:: plan-treningowy\nprzerwa:: 3 min\n\n- [[Przysiad]] 3×5\n- [[Wyciskanie leżąc]] 3×5\n- [[Wiosłowanie sztangą]] 3×5\n",
    ),
    (
        "Trening B.md",
        "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n- [[Wyciskanie żołnierskie]] 3×5\n- [[Martwy ciąg]] 1×5\n  progresja:: +5 kg\n- [[Podciąganie]] MC 3×8\n",
    ),
    (
        "journals/2026-11-02.md",
        "- Trening A #trening\n  plan:: [[Trening A]]\n  - [x] [[Przysiad]] 95 kg 3×5\n  - [x] [[Wyciskanie leżąc]] 60 kg × 10; 77,5 kg 3×5\n- Zakupy: mleko, chleb\n",
    ),
    (
        "journals/2026-11-04.md",
        "- Trening B #trening\n  plan:: [[Trening B]]\n  - [x] [[Przysiad]] 97,5 kg 3×5\n  - [x] [[Wyciskanie żołnierskie]] 45 kg × 5, 5, 4\n  - [x] [[Martwy ciąg]] 120 kg 1×5 ✅ 2026-11-04\n  - [x] [[Podciąganie]] MC × 8, 7, 6\n",
    ),
    (
        "journals/2026-11-06.md",
        "- Trening A #trening\n  - [x] [[Przysiad]] 100 kg 3×5\n  - [x] [[Wyciskanie leżąc]] 80 kg × 5, 5, 4 @9\n  - [ ] [[Wiosłowanie sztangą]] 60 kg 3×5\n  - Rozgrzewka na rowerku, bez liczb\n",
    ),
    ("journals/2026-11-08.md", "- [[Bieg]] 5 km 27:30 #trening\n"),
    (
        "journals/2026-11-09.md",
        "- Trening B #trening\n  - [x] [[przysiad]] 102,5 kg 3×5\n  - [-] [[Martwy ciąg]] 125 kg 1×5\n",
    ),
];

#[derive(Debug)]
struct FixedClock;
impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        1_794_421_800_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

fn silownia_wasm_bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES
        .get_or_init(|| {
            brulion_wasm_plugins::builtin_wasm_plugin("silownia")
                .expect("built-in silownia.wasm must be embedded")
                .bytes
        })
        .as_slice()
}

struct GymNb {
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    host: Rc<RefCell<NotebookHost>>,
    engine: WasmEngine,
    timers: Rc<RefCell<Vec<(i64, String)>>>,
}

impl GymNb {
    fn open(files: &[(&str, &str)], language: &str, now: DateTime) -> Self {
        let fs = MemFs::new();
        assert!(fs.mkdir_p("/vault"));
        for &(path, content) in files {
            assert!(fs.write_file(&format!("/vault/{path}"), content.as_bytes(), None));
        }
        let mut vault = Vault::new("/vault", "/state", Arc::new(fs), Arc::new(FixedClock));
        vault.open().expect("open mem vault");
        let cfg = dialect_config(vault.config());
        let mut index = VaultIndex::new(cfg);
        for &(path, content) in files {
            index.update(path, content);
        }
        vault.take_events();

        let vault = Rc::new(RefCell::new(vault));
        let index = Rc::new(RefCell::new(index));
        let options = HostOptions {
            now: Some(Rc::new(move || now)),
            language: language.into(),
            ui_language: language.into(),
            update_index: true,
            ..HostOptions::default()
        };
        let host = Rc::new(RefCell::new(NotebookHost::new(
            vault.clone(),
            index.clone(),
            options,
        )));

        let timers: Rc<RefCell<Vec<(i64, String)>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let t = timers.clone();
            host.borrow_mut().on_timer = Some(Box::new(move |_ext, seconds, label| {
                t.borrow_mut().push((seconds, label.to_string()));
            }));
        }

        let engine = WasmEngine::new();
        engine
            .start(host.clone(), WasmLimits::default())
            .expect("start wasm engine");

        let mut plugin = WasmPlugin::new(ID, silownia_wasm_bytes().to_vec())
            .named(ID)
            .permissions(["write"]);
        plugin.data = builtin_extension(ID).data;

        let loaded = engine.load(&plugin);
        assert!(loaded.ok(), "failed to load silownia.wasm: {loaded:?}");

        Self {
            vault,
            index,
            host,
            engine,
            timers,
        }
    }

    fn file(&self, path: &str) -> String {
        self.vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    fn line_of(&self, path: &str, line: usize) -> String {
        self.file(path)
            .split('\n')
            .nth(line)
            .unwrap_or("")
            .trim_end_matches('\r')
            .to_string()
    }

    fn write_outside(&self, path: &str, content: &str) {
        assert!(
            self.vault
                .borrow_mut()
                .write_text(path, content, ChangeSource::User)
        );
        self.index.borrow_mut().update(path, content);
    }

    fn command(&self, name: &str, ctx: &VariantMap) -> CallResult {
        self.engine.run_command(ID, name, ctx)
    }

    fn render(&self, view: &str, params: &VariantMap) -> Variant {
        let r = self.engine.render(ID, view, params);
        assert!(r.ok(), "render {view} failed: {}", r.error);
        r.value
    }

    fn act(&self, view: &str, action: &str, args: &VariantMap) -> CallResult {
        self.engine.act(ID, view, action, args)
    }
}

fn open(files: &[(&str, &str)], language: &str) -> GymNb {
    GymNb::open(files, language, date(2026, 11, 11).at(18, 30, 0, 0))
}

fn open_pl(files: &[(&str, &str)]) -> GymNb {
    open(files, "pl")
}

fn params<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    let mut m = VariantMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    m
}

fn ctx_at(nb: &GymNb, path: &str, line: usize) -> VariantMap {
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(path));
    ctx.insert("selection".into(), vtext(""));
    let block = nb.host.borrow().block_at(path, line);
    if !block.is_empty() {
        ctx.insert("block".into(), Variant::Map(block));
    }
    ctx
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.05
}

fn text_of(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

fn json_text(v: &Variant) -> String {
    serde_json::to_string(&variant_to_json_simple(v)).unwrap_or_default()
}

fn variant_to_json_simple(v: &Variant) -> serde_json::Value {
    match v {
        Variant::Null => serde_json::Value::Null,
        Variant::Bool(b) => serde_json::Value::Bool(*b),
        Variant::Int(n) => serde_json::json!(n),
        Variant::Double(d) => serde_json::json!(d),
        Variant::String(s) => serde_json::Value::String(s.clone()),
        Variant::StringList(list) => serde_json::json!(list),
        Variant::List(list) => {
            serde_json::Value::Array(list.iter().map(variant_to_json_simple).collect())
        }
        Variant::Map(map) => {
            let mut m = serde_json::Map::new();
            for (k, val) in map {
                m.insert(k.clone(), variant_to_json_simple(val));
            }
            serde_json::Value::Object(m)
        }
        Variant::Date(d) => serde_json::Value::String(d.to_string()),
        Variant::DateTime(dt) => serde_json::Value::String(dt.to_string()),
    }
}

fn controls_of(card: &Variant) -> Vec<Variant> {
    card.get("children")
        .to_list()
        .iter()
        .flat_map(|line| line.get("children").to_list())
        .collect()
}

fn card_of(view: &Variant, exercise: &str) -> Variant {
    for card in view.get("children").to_list() {
        if card.get("type").to_qstring() != "card" {
            continue;
        }
        let controls = controls_of(&card);
        if controls.len() > 1 && controls[1].get("page").to_qstring() == exercise {
            return card;
        }
    }
    Variant::Null
}

fn control(card: &Variant, kind: &str, nth: usize) -> Variant {
    controls_of(card)
        .into_iter()
        .filter(|c| c.get("type").to_qstring() == kind)
        .nth(nth - 1)
        .unwrap_or(Variant::Null)
}

fn lines_of(card: &Variant) -> String {
    card.get("children")
        .to_list()
        .iter()
        .map(|line| {
            let types: Vec<String> = line
                .get("children")
                .to_list()
                .iter()
                .map(|c| c.get("type").to_qstring())
                .collect();
            format!("{}: {}", line.get("type").to_qstring(), types.join(" "))
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn act_today(nb: &GymNb, node: &Variant, extra: &[(&str, Variant)]) -> CallResult {
    let mut args = node.get("args").to_map();
    for (k, v) in extra {
        args.insert((*k).to_string(), v.clone());
    }
    nb.act("today", &node.get("action").to_qstring(), &args)
}

fn catalog_search(nb: &GymNb, args: VariantMap) -> Variant {
    let ctx = params([("page", vtext("")), ("args", Variant::Map(args))]);
    let r = nb.command("catalog-search", &ctx);
    assert!(r.ok(), "catalog-search failed: {}", r.error);
    r.value
}

fn ids(found: &Variant) -> Vec<String> {
    found
        .get("exercises")
        .to_list()
        .iter()
        .map(|e| e.get("id").to_qstring())
        .collect()
}

// ---- Manifest & Settings ----------------------------------------------------------------------

#[test]
fn manifest_and_settings() {
    let nb = open_pl(SAMPLE_NOTES);
    let manifest = nb.engine.manifest_of(ID).expect("manifest");
    assert_eq!(manifest.id, "silownia");
    assert_eq!(manifest.name, "Siłownia");

    let commands: BTreeMap<String, _> = nb
        .engine
        .commands()
        .into_iter()
        .map(|c| (c.name.clone(), c))
        .collect();
    assert_eq!(commands.len(), 8);
    assert!(commands["start"].palette && !commands["start"].needs_block);
    assert!(commands["tidy"].palette && commands["tidy"].needs_block);
    assert!(commands["add-set"].palette && commands["add-set"].needs_block);
    assert!(commands["from-catalog"].palette);
    assert!(commands["weight"].palette);
    assert!(!commands["catalog-search"].palette);
    assert!(!commands["volume-report"].palette);
    assert!(!commands["weights"].palette);

    let views: BTreeMap<String, _> = nb
        .engine
        .views()
        .into_iter()
        .map(|v| (v.name.clone(), v))
        .collect();
    assert_eq!(
        views.keys().cloned().collect::<Vec<_>>(),
        vec![
            "catalog", "exercise", "progress", "today", "volume", "weight"
        ]
    );
    assert_eq!(
        views["today"].actions,
        vec!["addSet", "removeSet", "reps", "toggle", "weight"]
    );

    let macros: Vec<String> = nb.engine.macros().into_iter().map(|m| m.name).collect();
    assert_eq!(macros, vec!["rekord", "sesje", "waga"]);

    let vars: Vec<String> = nb.engine.variables().into_iter().map(|v| v.name).collect();
    assert_eq!(vars, vec!["plan"]);

    let settings = nb.engine.settings_of(ID);
    assert_eq!(settings.len(), 2);
    assert_eq!(settings[0].get("key").to_qstring(), "rest");
    assert_eq!(settings[1].get("key").to_qstring(), "unit");

    let values = nb.engine.setting_values(ID);
    assert_eq!(values.get("rest").map(VariantExt::to_i64), Some(120));
    assert_eq!(
        values.get("unit").map(Variant::to_qstring).as_deref(),
        Some("kg")
    );
}

// ---- Tidy (PL & EN) ---------------------------------------------------------------------------

#[test]
fn tidy_polish_and_english() {
    let same = |line: &'static str| (line, Some(line));
    let to = |line: &'static str, expected: &'static str| (line, Some(expected));
    let mut rows: Vec<(&str, Option<&str>)> = vec![
        same("- [[Przysiad]] 100 kg 5×5"),
        same("- [[Wyciskanie leżąc]] 60 kg × 10; 80 kg × 5, 5, 4 @9"),
        to(
            "- [[Wyciskanie leżąc]] 60 kg × 10, 80 kg × 5, 5, 4",
            "- [[Wyciskanie leżąc]] 60 kg × 10; 80 kg × 5, 5, 4",
        ),
        to("- Przysiad 4x8 60kg", "- Przysiad 60 kg 4×8"),
        to("- Przysiad: 3 x 5 x 100 kg", "- Przysiad 100 kg 3×5"),
        same("- [[Wyciskanie żołnierskie]] 42,5 kg 3×8 @7,5"),
        to(
            "- [[Wyciskanie żołnierskie]] 42.5 kg 3x8",
            "- [[Wyciskanie żołnierskie]] 42,5 kg 3×8",
        ),
        same("- [[Podciąganie]] MC × 10, 8, 6"),
        same("- [[Podciąganie]] 3×8"),
        to("- [[Wiosłowanie]] 3 x 8", "- [[Wiosłowanie]] 3×8"),
        same("- [[Dipy]] MC+10 kg 3×8"),
        same("- [[Podciąganie]] MC-20 kg × 5"),
        same("- [[Plank]] 3×60 s"),
        to("- [[Plank]] 3x2 min", "- [[Plank]] 3×2 min"),
        same("- [[Plank]] 45 s"),
        same("- [[Bieg]] 5 km 27:30"),
        same("- [[Rower]] 42,2 km 1:35:10"),
        same("- [x] [[Wiosłowanie sztangą|Wiosłowanie]] 60 kg × 8 ✅ 2026-11-04"),
        to(
            "- [x] [[Wiosłowanie sztangą|Wiosłowanie]] 60kg x8 ✅ 2026-11-04",
            "- [x] [[Wiosłowanie sztangą|Wiosłowanie]] 60 kg × 8 ✅ 2026-11-04",
        ),
        same("- [[Przysiad]] 225 lb 3×5 #nogi ^ab12cd"),
        to(
            "- [[Przysiad]] 225lbs 3x5 #nogi ^ab12cd",
            "- [[Przysiad]] 225 lb 3×5 #nogi ^ab12cd",
        ),
        same("- Rozciąganie 10 min"),
        same("- [[Przysiad]] 100 kg × 5 ciężko, kolano boli"),
        same("- [[Przysiad]] 100 kg 3×5 (kolano boli 2 dni, 3 serie lżej)"),
        same("- [[Przysiad]] 100 kg 3×5 — 2 tygodnie przerwy"),
        same("- [[Ćwiczenie 21]] 10 kg × 21"),
        same("- Bieg 21,1 km"),
        to(
            "- [[Przysiad]] 100 kg × 5,5,4",
            "- [[Przysiad]] 100 kg × 5, 5, 4",
        ),
        to("- [[Przysiad]] 100kg 3x5", "- [[Przysiad]] 100 kg 3×5"),
        same("- [[Przysiad]] 100 kg × 1"),
        to(
            "  - [ ] [[Przysiad]]  100 kg   5 x 5",
            "  - [ ] [[Przysiad]] 100 kg 5×5",
        ),
        to(
            "- TODO [[Przysiad]] 100 kg 5x5",
            "- TODO [[Przysiad]] 100 kg 5×5",
        ),
    ];
    for none in [
        "- Trening A",
        "- Trening: Push",
        "- [[Przysiad]]",
        "- 100 kg 5×5",
        "- [[Przysiad",
        "- [[]] 5×5",
    ] {
        rows.push((none, None));
    }

    for (line, expected) in rows {
        let before = format!("# Linie\r\n\r\n{line}\r\n- dalej\r\n");
        let nb = open_pl(&[("Linie.md", before.as_str())]);
        let r = nb.command("tidy", &ctx_at(&nb, "Linie.md", 2));
        assert!(r.ok(), "{line}: {}", r.error);
        let after = nb.file("Linie.md");
        match expected {
            None => {
                assert!(
                    r.value.to_qstring().starts_with("Ustaw kursor"),
                    "{line}: {}",
                    r.value.to_qstring()
                );
                assert_eq!(after, before, "{line}");
            }
            Some(exp) => {
                assert_eq!(
                    after,
                    format!("# Linie\r\n\r\n{exp}\r\n- dalej\r\n"),
                    "{line}"
                );
                assert!(
                    nb.command("tidy", &ctx_at(&nb, "Linie.md", 2)).ok(),
                    "{line}"
                );
                assert_eq!(nb.file("Linie.md"), after, "{line}");
            }
        }
    }

    // English tidy
    let nb = open(
        &[(
            "Lines.md",
            "- [[Squat]] 3x8 100kg\n- [[Pull-up]] bw x 10, 8\n",
        )],
        "en",
    );
    assert!(nb.command("tidy", &ctx_at(&nb, "Lines.md", 0)).ok());
    assert!(nb.command("tidy", &ctx_at(&nb, "Lines.md", 1)).ok());
    assert_eq!(
        nb.file("Lines.md"),
        "- [[Squat]] 100 kg 3×8\n- [[Pull-up]] BW × 10, 8\n"
    );
    assert!(
        nb.command("tidy", &ctx_at(&nb, "Lines.md", 5))
            .value
            .to_qstring()
            .starts_with("Put the cursor")
    );
}

// ---- History, Progress View, Page Wrapper -----------------------------------------------------

#[test]
fn history_progress_and_page_wrapper() {
    let nb = open_pl(SAMPLE_NOTES);
    let list = nb.render("progress", &VariantMap::new());
    let parsed_list = parse_view(&list.to_map());
    assert_eq!(parsed_list.len(), 6, "expected 6 exercise rows");

    let names: Vec<String> = list
        .get("children")
        .to_list()
        .iter()
        .map(|row| row.get("children").to_list()[0].get("label").to_qstring())
        .collect();
    assert_eq!(
        names,
        vec![
            "Bieg",
            "Martwy ciąg",
            "Podciąganie",
            "Przysiad",
            "Wyciskanie leżąc",
            "Wyciskanie żołnierskie",
        ]
    );
    let squat_row = list.get("children").to_list()[3].clone();
    assert_eq!(
        squat_row.get("children").to_list()[1]
            .get("text")
            .to_qstring(),
        "Rekord: 102,5 kg × 5 (szac. 1RM 119,6 kg), 2026-11-09 · 4 sesje"
    );

    // Single exercise progress view + viewtree::parse_view validation
    let squat = nb.render("progress", &params([("exercise", vtext("Przysiad"))]));
    let parsed_squat = parse_view(&squat.to_map());
    assert!(
        parsed_squat
            .iter()
            .any(|l| matches!(l.content, LineContent::Chart(_)))
    );
    assert!(
        parsed_squat
            .iter()
            .any(|l| matches!(l.content, LineContent::TableHead(_)))
    );

    let mut chart = Variant::Null;
    let mut table = Variant::Null;
    for item in squat.get("children").to_list() {
        match item.get("type").to_qstring().as_str() {
            "chart" => chart = item,
            "table" => table = item,
            _ => {}
        }
    }
    assert_eq!(
        chart.get("labels").to_string_list(),
        vec!["2026-11-02", "2026-11-04", "2026-11-06", "2026-11-09"]
    );
    let estimates = chart.get("series").to_list()[0].get("values").to_list();
    assert_eq!(estimates.len(), 4);
    assert_eq!((estimates[0].to_f64() * 10.0).round() as i64, 1108);
    assert_eq!((estimates[3].to_f64() * 10.0).round() as i64, 1196);

    let rows = table.get("rows").to_list();
    assert_eq!(
        rows[0].to_string_list(),
        vec!["2026-11-09", "102,5 kg 3×5", "1537,5 kg", "119,6 kg"]
    );
    assert_eq!(
        rows[3].to_string_list(),
        vec!["2026-11-02", "95 kg 3×5", "1425 kg", "110,8 kg"]
    );

    // Page mode wraps with header + tabs + timer banner
    let page_view = nb.render("progress", &params([("shown", vtext("page"))]));
    let parsed_page = parse_view(&page_view.to_map());
    assert!(matches!(parsed_page[0].content, LineContent::Header(_)));
    assert!(matches!(parsed_page[1].content, LineContent::Tabs(_)));
    assert!(matches!(parsed_page[2].content, LineContent::Timer(_)));
}

// ---- Start Command (choose suspend/resume), Today View & Actions, Add-Set (form + timer) ------

#[test]
fn start_today_view_actions_and_add_set() {
    let nb = open_pl(SAMPLE_NOTES);
    let no_params = VariantMap::new();

    // Empty today view parses cleanly via parse_view
    let empty_today = nb.render("today", &no_params);
    let parsed_empty = parse_view(&empty_today.to_map());
    assert!(matches!(parsed_empty[0].content, LineContent::Empty(_)));

    // Start command suspends with choose
    let mut r = nb.command("start", &no_params);
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(r.value.get("kind").to_qstring(), "choose");
    assert_eq!(
        r.value.get("options").to_string_list(),
        vec!["Trening A", "Trening B"]
    );
    r = nb.engine.resume(&vtext("Trening B"));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Trening „Trening B” dopisany do dzisiejszej notatki"
    );
    let today_path = "journals/2026-11-11.md";
    assert_eq!(
        nb.file(today_path).trim(),
        "- Trening B #trening\n  plan:: [[Trening B]]\n  - [ ] [[Przysiad]] 105 kg 3×5\n  - [ ] [[Wyciskanie żołnierskie]] 45 kg 3×5\n  - [ ] [[Martwy ciąg]] 125 kg × 5\n  - [ ] [[Podciąganie]] MC 3×8"
    );

    // Cancelled start
    assert_eq!(nb.command("start", &no_params).status, Status::Suspended);
    assert_eq!(
        nb.engine.resume(&Variant::Null).value.to_qstring(),
        "Anulowano"
    );

    // Today view with active workout parses cleanly
    let view = nb.render("today", &no_params);
    let parsed_today = parse_view(&view.to_map());
    assert!(parsed_today.len() >= 10);
    assert_eq!(
        view.get("children").to_list()[0].get("text").to_qstring(),
        "Trening B"
    );

    let mut row = card_of(&view, "Przysiad");
    assert_eq!(text_of(&control(&row, "text", 1), "text"), "105 kg 3×5");
    assert!(!control(&row, "check", 1).get("checked").to_bool());

    // "+ seria" adds set and starts rest timer (120s default)
    assert!(act_today(&nb, &control(&row, "button", 1), &[]).ok());
    assert_eq!(nb.line_of(today_path, 2), "  - [ ] [[Przysiad]] 105 kg 4×5");
    assert_eq!(
        nb.timers.borrow().first(),
        Some(&(120, "Przerwa".to_string()))
    );

    // Custom rest setting changes rest arg
    assert!(
        nb.host
            .borrow_mut()
            .set_setting(ID, "rest", &Variant::Int(90))
            .is_ok()
    );
    let rest_arg = control(
        &card_of(&nb.render("today", &no_params), "Przysiad"),
        "button",
        1,
    )
    .get("args")
    .get("rest")
    .to_i64();
    assert_eq!(rest_arg, 90);
    assert!(
        nb.host
            .borrow_mut()
            .set_setting(ID, "rest", &Variant::Null)
            .is_ok()
    );

    // Card layout & steppers
    row = card_of(&nb.render("today", &no_params), "Przysiad");
    assert_eq!(
        lines_of(&row),
        "row: check link text|row: stepper stepper|row: button button open"
    );
    assert!(
        act_today(
            &nb,
            &control(&row, "stepper", 1),
            &[("value", Variant::Double(107.5))]
        )
        .ok()
    );
    row = card_of(&nb.render("today", &no_params), "Przysiad");
    assert!(
        act_today(
            &nb,
            &control(&row, "stepper", 2),
            &[("value", Variant::Int(3))]
        )
        .ok()
    );
    assert_eq!(
        nb.line_of(today_path, 2),
        "  - [ ] [[Przysiad]] 105 kg 3×5; 107,5 kg × 3"
    );

    // "− seria"
    row = card_of(&nb.render("today", &no_params), "Przysiad");
    assert!(act_today(&nb, &control(&row, "button", 2), &[]).ok());
    assert_eq!(nb.line_of(today_path, 2), "  - [ ] [[Przysiad]] 105 kg 3×5");

    // Tick / untick with done date
    row = card_of(&nb.render("today", &no_params), "Przysiad");
    assert!(act_today(&nb, &control(&row, "check", 1), &[]).ok());
    assert_eq!(
        nb.line_of(today_path, 2),
        "  - [x] [[Przysiad]] 105 kg 3×5 ✅ 2026-11-11"
    );
    row = card_of(&nb.render("today", &no_params), "Przysiad");
    assert!(control(&row, "check", 1).get("checked").to_bool());
    assert!(act_today(&nb, &control(&row, "check", 1), &[]).ok());
    assert_eq!(nb.line_of(today_path, 2), "  - [ ] [[Przysiad]] 105 kg 3×5");

    // Stale line refusal
    let stale = card_of(&nb.render("today", &no_params), "Martwy ciąg");
    let mut lines: Vec<String> = nb
        .file(today_path)
        .split('\n')
        .map(str::to_string)
        .collect();
    lines[4] = "  - [ ] [[Martwy ciąg]] 130 kg × 5".into();
    nb.write_outside(today_path, &lines.join("\n"));
    let stale_res = act_today(&nb, &control(&stale, "button", 1), &[]);
    assert_eq!(stale_res.status, Status::Error);
    assert!(stale_res.error.contains("stale"), "{}", stale_res.error);

    // Bodyweight card has reps stepper only
    row = card_of(&nb.render("today", &no_params), "Podciąganie");
    assert_eq!(control(&row, "stepper", 1).get("unit").to_qstring(), "");
    assert_eq!(
        lines_of(&row),
        "row: check link text|row: stepper|row: button button open"
    );

    // `add-set` command with form suspend/resume + rest timer
    nb.timers.borrow_mut().clear();
    let mut add_r = nb.command("add-set", &ctx_at(&nb, "journals/2026-11-04.md", 3));
    assert_eq!(add_r.status, Status::Suspended);
    assert_eq!(add_r.value.get("kind").to_qstring(), "form");
    let fields = add_r.value.get("fields").to_list();
    assert!(approx(fields[0].get("value").to_f64(), 45.0));
    assert!(approx(fields[1].get("value").to_f64(), 4.0));
    add_r = nb.engine.resume(&vmap([
        ("weight", Variant::Double(47.5)),
        ("reps", Variant::Int(3)),
    ]));
    assert!(add_r.ok(), "{}", add_r.error);
    assert_eq!(
        nb.line_of("journals/2026-11-04.md", 3),
        "  - [x] [[Wyciskanie żołnierskie]] 45 kg × 5, 5, 4; 47,5 kg × 3"
    );
    assert_eq!(nb.timers.borrow().len(), 1);
}

#[test]
fn rest_from_plan_and_unloaded_plan() {
    // Rest inherited from Trening A (przerwa:: 3 min = 180s)
    let mut notes: Vec<(&str, &str)> = SAMPLE_NOTES.to_vec();
    notes.push((
        "journals/2026-11-11.md",
        "- Trening A #trening\n  plan:: [[Trening A]]\n  - [ ] [[Przysiad]] 100 kg 3×5\n",
    ));
    let nb = open_pl(&notes);
    let row = card_of(&nb.render("today", &VariantMap::new()), "Przysiad");
    assert_eq!(
        control(&row, "button", 1).get("args").get("rest").to_i64(),
        180
    );

    // Unloaded plan without history -> setting weight applies to every set
    let nb2 = open_pl(&[(
        "Nowy plan.md",
        "tags:: plan-treningowy\n\n- [[Przysiad]] 3×5\n- [[Pompki]] MC 3×10\n",
    )]);
    nb2.command("start", &VariantMap::new());
    assert!(nb2.engine.resume(&vtext("Nowy plan")).ok());
    let row = card_of(&nb2.render("today", &VariantMap::new()), "Przysiad");
    assert!(approx(
        control(&row, "stepper", 1).get("value").to_f64(),
        0.0
    ));
    assert!(
        act_today(
            &nb2,
            &control(&row, "stepper", 1),
            &[("value", Variant::Int(60))]
        )
        .ok()
    );
    assert_eq!(
        nb2.line_of("journals/2026-11-11.md", 2),
        "  - [ ] [[Przysiad]] 60 kg 3×5"
    );
}

// ---- Catalog: search, from-catalog, catalog & exercise views ----------------------------------

#[test]
fn catalog_search_from_catalog_and_views() {
    let nb = open_pl(SAMPLE_NOTES);
    // Cold load of the 268 KB bundled `exercises.json` + serializing all 879 rows (`limit = 2000`)
    // via `brulion-plugin-sdk`'s generic `serde_json::Value` IPC exceeds `DEFAULT_CALL_FUEL` (50M).
    // Bump fuel for this bulk call, then drop back to `WasmLimits::default()` to verify all warm
    // catalog commands, views, and actions fit within default 50M fuel.
    nb.engine.set_limits(WasmLimits {
        fuel: 800_000_000,
        ..WasmLimits::default()
    });

    // Full catalog search (triggers cold load + returns all 879 exercises)
    let all = catalog_search(&nb, params([("limit", Variant::Int(2000))]));
    assert!(all.get("total").to_i64() > 850);
    let every = ids(&all);
    assert_eq!(every.iter().collect::<BTreeSet<_>>().len(), every.len());

    // Subsequent catalog operations must all fit comfortably inside default 50M fuel
    nb.engine.set_limits(WasmLimits::default());

    // By id with Polish instructions
    let squat = catalog_search(&nb, params([("id", vtext("back-squat"))]))
        .get("exercises")
        .to_list()[0]
        .clone();
    assert_eq!(text_of(&squat, "pl"), "Przysiad ze sztangą");
    assert_eq!(text_of(&squat, "muscles"), "czworogłowe uda");
    assert_eq!(text_of(&squat, "equipmentName"), "sztanga");
    assert!(squat.get("instructions").to_list().len() >= 3);
    assert_eq!(
        catalog_search(&nb, params([("id", vtext("nie-ma"))]))
            .get("unknown")
            .to_qstring(),
        "id"
    );

    // Ranking & filters
    assert_eq!(
        ids(&catalog_search(&nb, params([("query", vtext("przysiad"))])))[0],
        "back-squat"
    );
    assert_eq!(
        ids(&catalog_search(
            &nb,
            params([("query", vtext("WYCISKANIE LEZAC"))])
        ))[0],
        "bench-press"
    );
    assert_eq!(
        ids(&catalog_search(&nb, params([("query", vtext("allahy"))])))[0],
        "cable-crunch"
    );
    assert_eq!(
        ids(&catalog_search(
            &nb,
            params([
                ("muscle", vtext("Klatka piersiowa")),
                ("equipment", vtext("hantle")),
            ])
        ))[0],
        "dumbbell-fly"
    );
    assert_eq!(
        catalog_search(&nb, params([("muscle", vtext("skrzydła"))]))
            .get("unknown")
            .to_qstring(),
        "muscle"
    );

    // `from-catalog` ask -> choose -> write page
    let none = VariantMap::new();
    let mut r = nb.command("from-catalog", &none);
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(r.value.get("kind").to_qstring(), "ask");
    r = nb.engine.resume(&vtext("WYCISKANIE HANTLI"));
    assert_eq!(r.status, Status::Suspended);
    assert_eq!(r.value.get("kind").to_qstring(), "choose");
    assert!(
        r.value
            .get("options")
            .to_string_list()
            .contains(&"Wyciskanie hantli na ławce skośnej".to_string())
    );
    r = nb
        .engine
        .resume(&vtext("Wyciskanie hantli na ławce skośnej"));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        r.value.to_qstring(),
        "Utworzono stronę „Wyciskanie hantli na ławce skośnej”"
    );
    let page_path = nb
        .host
        .borrow()
        .path_of("Wyciskanie hantli na ławce skośnej");
    assert!(nb.file(&page_path).starts_with(
        "katalog:: incline-dumbbell-press\nmiesnie:: klatka piersiowa\nmiesnie-pomocnicze:: barki, triceps\nsprzet:: hantle\nkategoria:: siłowe\npoziom:: początkujący\n\n## Wykonanie\n\n1. "
    ));

    // Single match skips choose; second time reports exists
    nb.command("from-catalog", &none);
    r = nb.engine.resume(&vtext("kółko"));
    assert_eq!(r.value.to_qstring(), "Utworzono stronę „Kółko do brzucha”");
    nb.command("from-catalog", &none);
    r = nb.engine.resume(&vtext("ab wheel"));
    assert_eq!(
        r.value.to_qstring(),
        "Strona „Kółko do brzucha” już istnieje"
    );

    // Catalog view + parse_view + search/filter/addToToday/clear
    let cat_view = nb.render("catalog", &none);
    assert!(!parse_view(&cat_view.to_map()).is_empty());
    assert!(json_text(&cat_view).contains("879 ćwiczeń"));
    assert!(
        nb.act(
            "catalog",
            "search",
            &params([("value", vtext("wiosłowanie"))])
        )
        .ok()
    );
    assert!(
        nb.act(
            "catalog",
            "filter",
            &params([("key", vtext("equipment")), ("value", vtext("barbell"))])
        )
        .ok()
    );
    let filtered = json_text(&nb.render("catalog", &none));
    assert!(filtered.contains("Wiosłowanie sztangą"));
    assert!(!filtered.contains("Wiosłowanie hantlem"));
    let add_res = nb.act(
        "catalog",
        "addToToday",
        &params([("id", vtext("barbell-row"))]),
    );
    assert!(add_res.ok(), "{}", add_res.error);
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        "- Trening #trening\n  - [ ] [[Wiosłowanie sztangą]] 3×10\n"
    );
    assert!(
        nb.act("catalog", "addToToday", &params([("id", vtext("running"))]))
            .ok()
    );
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        "- Trening #trening\n  - [ ] [[Wiosłowanie sztangą]] 3×10\n  - [ ] [[Bieg]] 20 min\n"
    );
    assert!(nb.act("catalog", "clear", &none).ok());
    assert!(nb.act("catalog", "more", &none).ok());

    // Exercise view + pictures + Polish instructions + createPage action + parse_view
    let data = builtin_extension(ID).data;
    let polish = resolved_data(&data["instructions-pl"]).to_map();
    let first_pl = polish["back-squat"].to_list()[0].to_qstring();
    let ex_view = nb.render("exercise", &params([("id", vtext("back-squat"))]));
    let parsed_ex = parse_view(&ex_view.to_map());
    let pics = parsed_ex.iter().find_map(|l| match &l.content {
        LineContent::Pictures(p) => Some(p),
        _ => None,
    });
    let pics = pics.expect("expected pictures node on back-squat");
    assert_eq!(pics.label, "Zdjęcia z free-exercise-db");
    assert_eq!(pics.items.len(), 2);
    assert_eq!(pics.items[0].caption, "Początek ruchu");
    assert_eq!(pics.items[1].caption, "Koniec ruchu");
    assert!(json_text(&ex_view).contains(&first_pl.chars().take(30).collect::<String>()));

    // `createPage` action on exercise view
    let create_res = nb.act(
        "exercise",
        "createPage",
        &params([("id", vtext("romanian-deadlift"))]),
    );
    assert!(create_res.ok(), "{}", create_res.error);
    assert_eq!(
        text_of(&create_res.value, "message"),
        "Utworzono stronę „Martwy ciąg rumuński”"
    );
    let rdl_path = nb.host.borrow().path_of("Martwy ciąg rumuński");
    assert!(
        nb.file(&rdl_path)
            .starts_with("katalog:: romanian-deadlift\n")
    );

    // English instructions on English notebook
    let nb_en = open(&[], "en");
    nb_en.engine.set_limits(WasmLimits {
        fuel: 250_000_000,
        ..WasmLimits::default()
    });
    let english = resolved_data(&data["instructions"]).to_map();
    let first_en = english["back-squat"].to_list()[0].to_qstring();
    let en_ex = json_text(&nb_en.render("exercise", &params([("id", vtext("back-squat"))])));
    assert!(en_ex.contains(&first_en.chars().take(30).collect::<String>()));
    assert!(!en_ex.contains(&first_pl.chars().take(30).collect::<String>()));
}

// ---- Exercise photos & videos -------------------------------------------------------------------

const PICTURES_BASE: &str = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/f00c92c7dcf1216a928a52c3706c7ce8e2f71ed5/exercises/";

fn media_notes() -> Vec<(&'static str, &'static str)> {
    let mut notes = SAMPLE_NOTES.to_vec();
    notes.extend_from_slice(&[
        (
            "Ćwiczenia/Przysiad.md",
            "katalog:: back-squat\nvideo:: [[przysiad-bok.mp4]], https://youtu.be/abc\nmedia:: zdjęcia/przysiad łydki.jpg; javascript:alert(1); ../poza.mp4; brak-pliku.webm\n\n- Technika ąćęłńóśźż\n- ![[przód.webm]]\n\n```\n![[w-kodzie.mp4]]\n```\n",
        ),
        ("assets/przysiad-bok.mp4", ""),
        ("Ćwiczenia/zdjęcia/przysiad łydki.jpg", ""),
        ("filmy/przód.webm", ""),
        ("w-kodzie.mp4", ""),
        ("Moje ćwiczenie.md", "wideo:: moje.mp4\n"),
        ("moje.mp4", ""),
        (
            "Zły pomysł.md",
            "video:: javascript:alert(1), file:///etc/passwd.mp4, /etc/shadow.mp4, http://example.com/x.mp4\n\n![[../../poza.webm]]\n",
        ),
        (
            "journals/2026-11-11.md",
            "- Trening #trening\n  - [ ] [[Przysiad]] 100 kg 3×5\n  - [ ] [[Moje ćwiczenie]] 20 kg 3×10\n  - [ ] [[Rzut beretem]] 3×5\n",
        ),
    ]);
    notes
}

fn media_summary(media: &Variant) -> Vec<String> {
    media
        .to_list()
        .iter()
        .map(|m| {
            format!(
                "{} {} remote={} missing={}",
                m.get("kind").to_qstring(),
                m.get("src").to_qstring(),
                m.get("remote").to_bool(),
                m.get("missing").to_bool()
            )
        })
        .collect()
}

fn pictures_lines(view: &Variant) -> Vec<brulion_extensions::viewtree::Pictures> {
    parse_view(&view.to_map())
        .into_iter()
        .filter_map(|l| match l.content {
            LineContent::Pictures(p) => Some(p),
            _ => None,
        })
        .collect()
}

#[test]
fn exercise_pictures_and_note_media() {
    let nb = open_pl(&media_notes());

    // `catalog-search` rows carry the catalog frames; by id, the exercise note's media too.
    let squat = catalog_search(&nb, params([("id", vtext("back-squat"))]))
        .get("exercises")
        .to_list()[0]
        .clone();
    assert_eq!(
        squat.get("pictures").to_string_list(),
        vec![
            format!("{PICTURES_BASE}Barbell_Squat/0.jpg"),
            format!("{PICTURES_BASE}Barbell_Squat/1.jpg"),
        ]
    );
    assert_eq!(text_of(&squat, "mediaPage"), "Przysiad");
    assert_eq!(
        media_summary(&squat.get("media")),
        vec![
            "video assets/przysiad-bok.mp4 remote=false missing=false",
            "link https://youtu.be/abc remote=true missing=false",
            "image Ćwiczenia/zdjęcia/przysiad łydki.jpg remote=false missing=false",
            "video brak-pliku.webm remote=false missing=true",
            "video filmy/przód.webm remote=false missing=false",
        ]
    );
    let found = catalog_search(&nb, params([("query", vtext("przysiad"))]));
    let first = found.get("exercises").to_list()[0].clone();
    assert_eq!(first.get("pictures").to_list().len(), 2);
    // A catalog exercise without free-exercise-db frames has none, and no note media.
    let swing = catalog_search(&nb, params([("id", vtext("kettlebell-swing"))]))
        .get("exercises")
        .to_list()[0]
        .clone();
    assert!(swing.get("pictures").to_list().is_empty());
    assert!(swing.get("media").to_list().is_empty());

    // The exercise view: the catalog's frames, then the note's photos, videos, link and the
    // missing file — nothing unsafe.
    let ex = nb.render("exercise", &params([("id", vtext("back-squat"))]));
    let pics = pictures_lines(&ex);
    assert_eq!(pics.len(), 2, "{}", json_text(&ex));
    assert_eq!(pics[0].label, "Zdjęcia z free-exercise-db");
    assert!(pics[0].items.iter().all(|p| p.web));
    assert_eq!(pics[1].label, "Z notatki ćwiczenia");
    assert_eq!(pics[1].items.len(), 1);
    assert_eq!(pics[1].items[0].src, "Ćwiczenia/zdjęcia/przysiad łydki.jpg");
    assert!(!pics[1].items[0].web);
    let text = json_text(&ex);
    for wanted in [
        "Film: przysiad-bok.mp4",
        "Film: przód.webm",
        "Link do filmu: youtu.be",
        "Brak pliku: brak-pliku.webm",
    ] {
        assert!(text.contains(wanted), "{wanted} in {text}");
    }
    for unwanted in ["javascript", "poza.mp4", "w-kodzie"] {
        assert!(!text.contains(unwanted), "{unwanted} in {text}");
    }

    // The workout: one quiet "Photos and videos" button per exercise that has any.
    let today = nb.render("today", &VariantMap::new());
    let squat_card = card_of(&today, "Przysiad");
    assert_eq!(
        lines_of(&squat_card),
        "row: check link text|row: stepper stepper|row: button button open"
    );
    let open_media = control(&squat_card, "open", 1);
    assert_eq!(text_of(&open_media, "label"), "Zdjęcia i filmy");
    assert_eq!(text_of(&open_media, "view"), "exercise");
    assert_eq!(text_of(&open_media.get("params"), "id"), "back-squat");
    assert_eq!(text_of(&open_media.get("params"), "name"), "Przysiad");
    let own = control(&card_of(&today, "Moje ćwiczenie"), "open", 1);
    assert_eq!(text_of(&own.get("params"), "name"), "Moje ćwiczenie");
    assert_eq!(text_of(&own.get("params"), "id"), "");
    assert_eq!(
        lines_of(&card_of(&today, "Rzut beretem")),
        "row: check link text|row: stepper stepper|row: button button"
    );

    // An exercise outside the catalog shows its note's media; one without any says so.
    let mine = json_text(&nb.render("exercise", &params([("name", vtext("Moje ćwiczenie"))])));
    assert!(mine.contains("Film: moje.mp4"), "{mine}");
    assert!(mine.contains("\"page\":\"Moje ćwiczenie\""), "{mine}");
    let hostile = json_text(&nb.render("exercise", &params([("name", vtext("Zły pomysł"))])));
    assert!(hostile.contains("Nieznane ćwiczenie") || hostile.contains("\"empty\""));
    for unwanted in ["javascript", "passwd", "shadow", "example.com", "poza"] {
        assert!(!hostile.contains(unwanted), "{unwanted} in {hostile}");
    }
    let nothing = json_text(&nb.render("exercise", &params([("name", vtext("Rzut beretem"))])));
    assert!(!nothing.contains("Film:"));

    // English and German words.
    let en = open(&media_notes(), "en");
    let en_ex = json_text(&en.render("exercise", &params([("id", vtext("back-squat"))])));
    assert!(en_ex.contains("From the exercise note"), "{en_ex}");
    assert!(en_ex.contains("Video: przysiad-bok.mp4"));
    assert!(en_ex.contains("Missing file: brak-pliku.webm"));
    let de = open(&media_notes(), "de");
    let de_today = json_text(&de.render("today", &VariantMap::new()));
    assert!(de_today.contains("Fotos und Videos"), "{de_today}");
}

// ---- Weekly Volume & kg/lb Conversions --------------------------------------------------------

#[test]
fn weekly_volume_and_unit_conversion() {
    let nb = open_pl(&[
        (
            "journals/2026-11-02.md",
            "- Trening A #trening\n  - [x] [[Przysiad]] 100 kg 5×5\n  - [x] [[Wyciskanie leżąc]] 80 kg 3×5\n  - [x] [[Podciąganie]] MC × 10, 8\n  - [ ] [[Martwy ciąg]] 140 kg 1×5\n  - [-] [[Wiosłowanie sztangą]] 60 kg 3×5\n- 80 kg #waga\n",
        ),
        (
            "journals/2026-11-09.md",
            "- Trening B #trening\n  - [x] [[Moje ćwiczenie]] 20 kg 3×10\n  - [x] [[Deska]] 3×60 s\n  - [x] [[Wykroki]] 225 lb 2×10\n  - [x] Rzut oszczepem 10 kg 3×5\n  - [x] [[Stare ćwiczenie]] 50 kg 2×10\n",
        ),
        (
            "Moje ćwiczenie.md",
            "miesnie:: Klatka, przednie aktony barków\nmiesnie-pomocnicze:: triceps\n",
        ),
        (
            "Stare ćwiczenie.md",
            "kategoria:: nogi\nmięśnie:: łydki\nsprzęt:: maszyna\n",
        ),
    ]);

    let ctx = params([
        ("page", vtext("")),
        ("args", vmap([("weeks", Variant::Int(2))])),
    ]);
    // Cold catalog load for muscle resolution (see comment in `catalog_search_from_catalog_and_views`).
    nb.engine.set_limits(WasmLimits {
        fuel: 250_000_000,
        ..WasmLimits::default()
    });
    let r = nb.command("volume-report", &ctx);
    assert!(r.ok(), "{}", r.error);
    nb.engine.set_limits(WasmLimits::default());
    let report = r.value;
    assert_eq!(text_of(&report, "unit"), "kg");
    assert_eq!(
        report.get("weeks").to_string_list(),
        vec!["2026-11-02", "2026-11-09"]
    );
    let totals = report.get("totals").to_list();
    assert!(approx(totals[0].to_f64(), 5140.0));
    assert!(approx(totals[1].to_f64(), 3791.2));
    assert_eq!(report.get("sets").to_list()[0].to_i64(), 10);
    assert_eq!(
        report.get("unassigned").to_string_list(),
        vec!["Rzut oszczepem"]
    );

    let muscles: BTreeMap<String, Variant> = report
        .get("muscles")
        .to_list()
        .into_iter()
        .map(|m| (m.get("id").to_qstring(), m))
        .collect();
    assert!(approx(
        muscles["quadriceps"].get("volume").to_list()[0].to_f64(),
        2500.0
    ));
    assert!(approx(
        muscles["glutes"].get("volume").to_list()[0].to_f64(),
        1250.0
    ));
    assert!(approx(
        muscles["lats"].get("volume").to_list()[0].to_f64(),
        1440.0
    ));
    assert!(approx(
        muscles["calves"].get("volume").to_list()[1].to_f64(),
        1000.0 + 2041.2 / 2.0
    ));

    // Switch unit to pounds -> values converted to lb
    assert!(
        nb.host
            .borrow_mut()
            .set_setting(ID, "unit", &vtext("lb"))
            .is_ok()
    );
    let pounds = nb.command("volume-report", &ctx).value;
    assert_eq!(text_of(&pounds, "unit"), "lb");
    assert!(approx(pounds.get("totals").to_list()[0].to_f64(), 11331.8));
    assert!(
        nb.host
            .borrow_mut()
            .set_setting(ID, "unit", &vtext("kg"))
            .is_ok()
    );

    // Volume view parses cleanly with heatmap + stats + chart + table
    assert!(
        nb.act("volume", "weeks", &params([("value", vtext("4"))]))
            .ok()
    );
    let view = nb.render("volume", &params([("weeks", vtext("2"))]));
    let parsed = parse_view(&view.to_map());
    assert!(
        parsed
            .iter()
            .any(|l| matches!(l.content, LineContent::Stats(_)))
    );
    assert!(
        parsed
            .iter()
            .any(|l| matches!(l.content, LineContent::Chart(_)))
    );
    assert!(
        parsed
            .iter()
            .any(|l| matches!(l.content, LineContent::HeatmapHead(_)))
    );
    assert!(
        parsed
            .iter()
            .any(|l| matches!(l.content, LineContent::TableHead(_)))
    );
    let all = json_text(&view);
    assert!(all.contains("czworogłowe uda, tydzień od 2.11: 2500 kg, 5 serii"));
    assert!(all.contains("Bez przypisanych mięśni: Rzut oszczepem"));
}

// ---- Body Weight Logging, Trend, Views, and Macros --------------------------------------------

#[test]
fn body_weight_commands_views_and_macros() {
    let before = "- Śniadanie: owsianka\r\n- [ ] Zadzwonić do Łukasza\r\n- 80 kg #waga";
    let nb = open_pl(&[
        ("journals/2026-11-11.md", before),
        ("journals/2026-11-04.md", "- 81 kg 20 % #waga\n"),
    ]);
    let w_args = |args: Variant| params([("page", vtext("")), ("args", args)]);

    // `weight` with text arg (keeps CRLF!)
    let mut r = nb.command(
        "weight",
        &w_args(vmap([("text", vtext("82,5 kg 18 % rano"))])),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(text_of(&r.value, "line"), "82,5 kg 18 % rano #waga");
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        format!("{before}\r\n- 82,5 kg 18 % rano #waga\r\n")
    );

    // `weight` with structured args in lb on another day
    r = nb.command(
        "weight",
        &w_args(vmap([
            ("weight", Variant::Int(181)),
            ("unit", vtext("lb")),
            ("date", vtext("2026-11-10")),
            ("notes", vtext("po urlopie")),
        ])),
    );
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        nb.file("journals/2026-11-10.md"),
        "- 181 lb po urlopie #waga\n"
    );

    // `weight` with no args suspends with form: test cancel AND submit
    let form_r = nb.command("weight", &VariantMap::new());
    assert_eq!(form_r.status, Status::Suspended);
    assert_eq!(form_r.value.get("kind").to_qstring(), "form");
    let cancel_r = nb.engine.resume(&Variant::Null);
    assert_eq!(cancel_r.value.to_qstring(), "Anulowano");

    assert!(
        nb.act("weight", "range", &params([("value", vtext("365"))]))
            .ok()
    );

    // Invalid inputs refused
    r = nb.command("weight", &w_args(vmap([("text", vtext("dużo"))])));
    assert_eq!(text_of(&r.value, "tone"), "warning");
    r = nb.command(
        "weight",
        &w_args(vmap([
            ("weight", Variant::Int(80)),
            ("date", vtext("2026-02-30")),
        ])),
    );
    assert_eq!(text_of(&r.value, "tone"), "error");

    // `weights` report & Hacker's Diet trend
    let log = nb
        .command("weights", &w_args(Variant::Map(VariantMap::new())))
        .value;
    assert_eq!(log.get("entries").to_list().len(), 4);
    assert!(approx(log.get("latest").to_f64(), 82.5));
    assert_eq!(text_of(&log, "latestDate"), "2026-11-11");
    let t1 = 81.0 + (1.0 - 0.9_f64.powi(6)) * (181.0 * 0.45359237 - 81.0);
    let t2 = t1 + 0.1 * (82.5 - t1);
    assert!(approx(
        log.get("trend").to_f64(),
        (t2 * 100.0).round() / 100.0
    ));
    assert!(approx(log.get("fat").to_f64(), 18.0));
    assert!(log.to_map().contains_key("change7"));
    // Entry without body fat must not contain `fat` key
    assert!(!log.get("entries").to_list()[0].to_map().is_empty());
    assert!(!log.get("entries").to_list()[1].to_map().contains_key("fat"));

    // Weight view + parse_view + add / Undo remove
    let today_before = nb.file("journals/2026-11-11.md");
    r = nb.act("weight", "add", &params([("value", vtext("82,4"))]));
    assert!(r.ok(), "{}", r.error);
    assert_eq!(
        nb.file("journals/2026-11-11.md"),
        format!("{today_before}- 82,4 kg #waga\r\n")
    );
    let undo = r.value.get("button");
    assert_eq!(text_of(&undo, "label"), "Cofnij");
    assert!(nb.act("weight", "remove", &undo.get("args").to_map()).ok());
    assert_eq!(nb.file("journals/2026-11-11.md"), today_before);

    let view = nb.render("weight", &VariantMap::new());
    let parsed = parse_view(&view.to_map());
    assert!(
        parsed
            .iter()
            .any(|l| matches!(l.content, LineContent::Stats(_)))
    );
    assert!(
        parsed
            .iter()
            .any(|l| matches!(l.content, LineContent::Chart(_)))
    );
    let shown = json_text(&view);
    assert!(
        shown.contains("82,5 kg") && shown.contains("Trend") && shown.contains("Tkanka tłuszczowa")
    );

    // Macro {{ext:silownia/waga}}
    let waga_macro = nb.engine.run_macro(
        ID,
        "waga",
        &params([("args", Variant::List(Vec::new()))]),
        None,
    );
    assert!(waga_macro.ok(), "{}", waga_macro.error);
    let waga_text = json_text(&waga_macro.value);
    assert!(
        waga_text.contains("82,5 kg")
            && waga_text.contains("trend")
            && waga_text.contains("2026-11-11")
    );

    // `weight` form submit writes weigh-in
    let form_submit = nb.command("weight", &VariantMap::new());
    assert_eq!(form_submit.status, Status::Suspended);
    let submitted = nb.engine.resume(&vmap([
        ("weight", Variant::Double(81.5)),
        ("fat", Variant::Double(17.5)),
    ]));
    assert!(submitted.ok(), "{}", submitted.error);
    assert_eq!(text_of(&submitted.value, "line"), "81,5 kg 17,5 % #waga");
}

// ---- Macros (`rekord`, `sesje`) & Template Variable (`plan`) ----------------------------------

#[test]
fn macros_and_plan_variable() {
    let nb = open_pl(SAMPLE_NOTES);

    // rekord macro
    let rec = nb.engine.run_macro(
        ID,
        "rekord",
        &params([("args", Variant::List(vec![vtext("Przysiad")]))]),
        None,
    );
    assert!(rec.ok(), "{}", rec.error);
    let rec_json = json_text(&rec.value);
    assert!(rec_json.contains("102,5 kg × 5") && rec_json.contains("119,6 kg"));

    let rec_empty = nb.engine.run_macro(
        ID,
        "rekord",
        &params([("args", Variant::List(Vec::new()))]),
        None,
    );
    assert!(rec_empty.ok());
    assert_eq!(rec_empty.value.get("text").to_qstring(), "podaj ćwiczenie");

    // sesje macro (all time & windowed)
    let ses_all = nb.engine.run_macro(
        ID,
        "sesje",
        &params([("args", Variant::List(vec![vtext("Przysiad")]))]),
        None,
    );
    assert!(ses_all.ok(), "{}", ses_all.error);
    assert_eq!(ses_all.value.to_qstring(), "4 sesje");

    let ses_5d = nb.engine.run_macro(
        ID,
        "sesje",
        &params([("args", Variant::List(vec![vtext("Przysiad"), vtext("6")]))]),
        None,
    );
    assert!(ses_5d.ok(), "{}", ses_5d.error);
    assert_eq!(ses_5d.value.to_qstring(), "2 sesje");

    // template variable `plan`
    let plan_b = nb.engine.run_variable(
        ID,
        "plan",
        &params([("args", Variant::List(vec![vtext("trening b")]))]),
        None,
    );
    assert!(plan_b.ok(), "{}", plan_b.error);
    assert_eq!(
        plan_b.value.to_qstring(),
        "- Trening B #trening\n  plan:: [[Trening B]]\n  - [ ] [[Przysiad]] 105 kg 3×5\n  - [ ] [[Wyciskanie żołnierskie]] 45 kg 3×5\n  - [ ] [[Martwy ciąg]] 125 kg × 5\n  - [ ] [[Podciąganie]] MC 3×8"
    );

    // Default (first plan alphabetically = Trening A)
    let plan_default = nb.engine.run_variable(
        ID,
        "plan",
        &params([("args", Variant::List(Vec::new()))]),
        None,
    );
    assert!(plan_default.ok());
    assert!(
        plan_default
            .value
            .to_qstring()
            .starts_with("- Trening A #trening")
    );
}

// ---- English & German Localization, Hostile Inputs, Two Years Performance ---------------------

#[test]
fn english_german_hostile_and_two_years() {
    // English notes & UI
    let en = open(
        &[
            (
                "Workout A.md",
                "tags:: workout-plan\n\n- [[Squat]] 3×5\n- [[Pull-up]] BW 3×8\n",
            ),
            (
                "journals/2026-11-09.md",
                "- Workout A #workout\n  - [x] [[Squat]] 100 kg 3×5\n  - [x] [[Pull-up]] BW × 8, 8, 8\n",
            ),
        ],
        "en",
    );
    en.command("start", &VariantMap::new());
    let r = en.engine.resume(&vtext("Workout A"));
    assert_eq!(
        r.value.to_qstring(),
        "Workout “Workout A” added to today's note"
    );
    assert_eq!(
        en.file("journals/2026-11-11.md").trim(),
        "- Workout A #workout\n  plan:: [[Workout A]]\n  - [ ] [[Squat]] 102.5 kg 3×5\n  - [ ] [[Pull-up]] BW 3×8"
    );

    // German UI over English written words
    let de = open(
        &[
            ("Workout A.md", "tags:: workout-plan\n\n- [[Squat]] 3×5\n"),
            (
                "journals/2026-11-09.md",
                "- Workout A #workout\n  - [x] [[Squat]] 100 kg 3×5\n",
            ),
        ],
        "de",
    );
    de.command("start", &VariantMap::new());
    let r_de = de.engine.resume(&vtext("Workout A"));
    assert_eq!(
        r_de.value.to_qstring(),
        "Training „Workout A“ zur heutigen Notiz hinzugefügt"
    );
    de.engine.set_limits(WasmLimits {
        fuel: 250_000_000,
        ..WasmLimits::default()
    });
    assert!(json_text(&de.render("volume", &VariantMap::new())).contains("Wochenvolumen"));
    de.engine.set_limits(WasmLimits::default());

    // Hostile lines do not blow fuel or time limits
    let mut big = String::from("- Trening #trening\n");
    big.push_str(&format!("  - [[X]] {}\n", "1".repeat(100_000)));
    big.push_str(&format!("  - [[X]] {}\n", "@".repeat(50_000)));
    big.push_str(&format!("  - [[X]] {}\n", "5x5 ".repeat(20_000)));
    big.push_str("  - [[X]] 999999999999x5\n");
    big.push_str(&format!("  - [[X]] {}\n", "mc+".repeat(20_000)));
    big.push_str("  - [[Y]] 100 kg 5×5\n");
    let hostile = open_pl(&[("journals/2026-11-11.md", big.as_str())]);
    let view = hostile.render("today", &VariantMap::new());
    assert!(!card_of(&view, "Y").to_map().is_empty());
    assert!(!card_of(&view, "X").to_map().is_empty());

    // Two years of workouts (400 sessions, ~2000 blocks): cold `brulion::blocks` JSON transfer
    // is ~800 KB, so allow extra fuel for cold index read, then verify warm render fits in 50M.
    let mut notes: Vec<(String, String)> = Vec::new();
    for i in 1..=400i64 {
        let day = date(2024, 11, 1)
            .checked_add(Span::new().days(i * 18 / 10))
            .unwrap();
        notes.push((
            format!("journals/{day}.md"),
            format!(
                "- Trening A #trening\n  - [x] [[Przysiad]] {} kg 3×5\n  - [x] [[Wyciskanie leżąc]] {} kg × 5, 5, 4\n  - [x] [[Podciąganie]] MC × 8, 7, 6\n  - [x] [[Plank]] 3×60 s\n",
                60 + i / 4,
                40 + i / 8
            ),
        ));
    }
    let files: Vec<(&str, &str)> = notes
        .iter()
        .map(|(p, c)| (p.as_str(), c.as_str()))
        .collect();
    let perf = open_pl(&files);
    perf.engine.set_limits(WasmLimits {
        fuel: 800_000_000,
        ..WasmLimits::default()
    });
    let t0 = Instant::now();
    let one = perf.render("progress", &params([("exercise", vtext("Przysiad"))]));
    let d1 = t0.elapsed().as_millis();
    assert!(!parse_view(&one.to_map()).is_empty());

    // Warm render over cached 400 workouts fits inside default 50M fuel!
    perf.engine.set_limits(WasmLimits::default());
    let t1 = Instant::now();
    let all = perf.render("progress", &VariantMap::new());
    let d2 = t1.elapsed().as_millis();
    assert_eq!(all.get("children").to_list().len(), 4);
    eprintln!("silownia.wasm 400 workouts: progress(one)={d1}ms, progress(all)={d2}ms");
}
