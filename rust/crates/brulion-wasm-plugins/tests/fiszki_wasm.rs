//! End-to-end integration tests for the Flashcards (FSRS-6) WASM plugin (`fiszki.wasm`)
//! running inside `WasmEngine` over `NotebookHost`.
//!
//! Verifies:
//! - Manifest views (`decks`, `review`, `stats`, `notes`), icons, actions, and commands (`palette: false`)
//! - Views parsed via `brulion_extensions::viewtree::parse_view` (including `shown = "page"` wrapper)
//! - FSRS-6 scheduling math (reference vectors, same-day reviews, custom weights, learning steps, SM-2 migration, deterministic fuzz)
//! - Obsidian Spaced Repetition cards (`::`, `:::`, `?`, `??`, clozes `==...==`, `**...**`, `{{...}}`, Anki `{{c1::...}}`, custom patterns, card settings, `foldersAsDecks`, ignore filters)
//! - Logseq `#card` blocks (`{{cloze ...}}`, cues, properties, external Logseq updates)
//! - Byte-for-byte state persistence (CRLF, BOM, no trailing newline, block id, comment line, code fence), review logs (PL/EN/DE), and undo/reset
//! - Whole-note reviews (`#review`, `osrSchedule` with load balancing, YAML frontmatter preservation, queue, `openRandomNote`, view actions, chunking)
//! - Commands (`count`, `list`, `show`, `grade`, `notes`, `review-note`, `schedule-note`, `stats`, `schedule`, `occlusion`)
//! - Picture occlusion cards (`%%occlusion …%%`) and the recall fork's `tracked_files.json` state

#![allow(clippy::useless_vec, clippy::type_complexity)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::viewtree::{LineContent, parse_view};
use brulion_extensions::{CallResult, Variant, VariantExt, VariantMap, vtext};
use brulion_index::VaultIndex;
use brulion_notebook::dialect_config;
use brulion_vault::config::{FlashcardsConfig, flashcards_settings};
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

const ID: &str = "fiszki";
const ROOT: &str = "/vault";
const STATE: &str = "/state";

#[derive(Debug)]
struct FixedClock;

impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        1_794_600_000_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

fn now() -> DateTime {
    date(2026, 11, 20).at(18, 30, 0, 0)
}

fn fiszki_wasm_bytes() -> &'static [u8] {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    BYTES.get_or_init(|| {
        brulion_wasm_plugins::builtin_wasm_plugin("fiszki")
            .expect("built-in fiszki.wasm must be embedded")
            .bytes
    })
}

fn utc(local: &str) -> String {
    let dt: DateTime = format!("{}T{}:00", &local[..10], &local[11..])
        .parse()
        .unwrap();
    let ts = TimeZone::system()
        .to_ambiguous_timestamp(dt)
        .compatible()
        .unwrap();
    let u = TimeZone::UTC.to_datetime(ts);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        u.year(),
        u.month(),
        u.day(),
        u.hour(),
        u.minute(),
        u.second()
    )
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

fn check_close(a: f64, b: f64, tolerance: f64, what: &str) {
    assert!((a - b).abs() < tolerance, "{what}: {a} vs {b}");
}

fn params<const N: usize>(items: [(&str, Variant); N]) -> VariantMap {
    let mut m = VariantMap::new();
    for (k, v) in items {
        m.insert(k.to_string(), v);
    }
    m
}

fn t(v: &Variant, key: &str) -> String {
    v.get(key).to_qstring()
}

fn at(list: &[Variant], i: usize) -> Variant {
    list.get(i).cloned().unwrap_or(Variant::Null)
}

fn ints(items: &[i64]) -> Variant {
    Variant::List(items.iter().map(|n| Variant::Int(*n)).collect())
}

fn texts<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Variant {
    Variant::List(items.into_iter().map(|s| vtext(s.as_ref())).collect())
}

fn short_of(c: &Variant) -> String {
    format!(
        "{} {}/{} {} → {}",
        t(c, "kind"),
        c.get("sibling").to_i64(),
        c.get("siblings").to_i64(),
        t(c, "question"),
        t(c, "answer")
    )
}

struct Cards {
    fs: MemFs,
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    engine: WasmEngine,
}

fn open(files: &[(&str, &str)]) -> Cards {
    open_in(files, "pl")
}

fn open_in(files: &[(&str, &str)], language: &str) -> Cards {
    let fs = MemFs::new();
    assert!(fs.mkdir_p(ROOT));
    for &(path, text) in files {
        assert!(
            fs.write_file(&format!("{ROOT}/{path}"), text.as_bytes(), None),
            "{path}"
        );
    }
    let mut vault = Vault::new(ROOT, STATE, Arc::new(fs.clone()), Arc::new(FixedClock));
    vault.open().expect("open mem vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for f in vault.files() {
        let text = if brulion_index::reads_text(&f.path) {
            vault.read_text(&f.path).unwrap_or_default()
        } else {
            String::new()
        };
        index.update(&f.path, &text);
    }
    vault.take_events();

    let vault = Rc::new(RefCell::new(vault));
    let index = Rc::new(RefCell::new(index));
    let host = Rc::new(RefCell::new(NotebookHost::new(
        vault.clone(),
        index.clone(),
        HostOptions {
            now: Some(Rc::new(now)),
            language: language.into(),
            ui_language: language.into(),
            update_index: true,
            ..HostOptions::default()
        },
    )));
    let engine = WasmEngine::new();
    engine
        .start(host, WasmLimits::default())
        .expect("start wasm engine");
    let plugin = WasmPlugin::new(ID, fiszki_wasm_bytes().to_vec())
        .named("Fiszki")
        .permissions(["write"]);
    let loaded = engine.load(&plugin);
    assert!(loaded.ok(), "load fiszki.wasm failed: {:?}", loaded);
    Cards {
        fs,
        vault,
        index,
        engine,
    }
}

impl Cards {
    fn on_disk(&self, path: &str) -> String {
        match self.fs.file(&format!("{ROOT}/{path}")) {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => "<missing>".into(),
        }
    }

    fn write(&self, path: &str, content: &str) {
        assert!(
            self.vault
                .borrow_mut()
                .write_text(path, content, ChangeSource::User)
        );
        self.index.borrow_mut().update(path, content);
    }

    fn call(&self, name: &str, args: &VariantMap) -> CallResult {
        self.engine.run_command(
            ID,
            name,
            &params([
                ("page", vtext("")),
                ("selection", vtext("")),
                ("args", Variant::Map(args.clone())),
            ]),
        )
    }

    fn command(&self, name: &str, args: &VariantMap) -> Variant {
        let r = self.call(name, args);
        assert!(r.ok(), "{name} failed: {}", r.error);
        Variant::Map(r.value.to_map())
    }

    fn cmd(&self, name: &str) -> Variant {
        self.command(name, &VariantMap::new())
    }

    fn cards(&self, args: &VariantMap) -> Vec<Variant> {
        self.command("list", args).get("cards").to_list()
    }

    fn all_cards(&self) -> Vec<Variant> {
        self.cards(&VariantMap::new())
    }

    fn short_cards(&self, args: &VariantMap) -> Vec<String> {
        self.cards(args).iter().map(short_of).collect()
    }

    fn card_where(&self, question: &str) -> Variant {
        self.all_cards()
            .into_iter()
            .find(|c| t(c, "question") == question)
            .unwrap_or(Variant::Null)
    }

    fn steps(&self, grades: Variant, more: &VariantMap) -> Vec<Variant> {
        let mut args = more.clone();
        args.insert("grades".into(), grades);
        args.entry("fuzz".into()).or_insert(Variant::Bool(false));
        args.entry("start".into())
            .or_insert(vtext("2022-11-29 12:30"));
        self.command("schedule", &args).get("steps").to_list()
    }

    fn steps0(&self, grades: &[i64]) -> Vec<Variant> {
        self.steps(ints(grades), &VariantMap::new())
    }

    fn render(&self, view: &str, p: &VariantMap) -> Variant {
        let r = self.engine.render(ID, view, p);
        assert!(r.ok(), "render {view} failed: {}", r.error);
        Variant::Map(r.value.to_map())
    }

    fn render0(&self, view: &str) -> Variant {
        self.render(view, &VariantMap::new())
    }

    fn act(&self, action: &str, args: &VariantMap) -> CallResult {
        self.engine.act(ID, "review", action, args)
    }

    fn act2(&self, action: &str, args: &VariantMap) -> CallResult {
        self.engine.act(ID, "notes", action, args)
    }
}

fn walk(node: &Variant, out: &mut Vec<Variant>) {
    out.push(node.clone());
    for c in node.get("children").to_list() {
        walk(&c, out);
    }
}

fn nodes(root: &Variant) -> Vec<Variant> {
    let mut out = Vec::new();
    walk(root, &mut out);
    out
}

fn first_of_type(root: &Variant, kind: &str, action: &str) -> Variant {
    nodes(root)
        .into_iter()
        .find(|n| t(n, "type") == kind && (action.is_empty() || t(n, "action") == action))
        .unwrap_or(Variant::Null)
}

fn is_empty(v: &Variant) -> bool {
    v.to_map().is_empty()
}

fn grade_nodes(view: &Variant) -> Vec<Variant> {
    nodes(view)
        .into_iter()
        .filter(|n| t(n, "action") == "grade")
        .collect()
}

fn deck_titles(view: &Variant) -> Vec<String> {
    nodes(view)
        .into_iter()
        .filter(|n| t(n, "type") == "open" && t(n, "view") == "review")
        .map(|n| {
            format!(
                "{}|{}",
                t(&n, "label").trim(),
                n.get("params").get("deck").to_qstring()
            )
        })
        .collect()
}

// ---- Manifest & Viewtree -----------------------------------------------------------------------

#[test]
fn manifest_and_viewtree() {
    let c = open(&[
        (
            "Nauka/Geografia.md",
            "#fiszki/geografia\n\nStolica Peru::Lima\n",
        ),
        (
            "Notatka.md",
            "#review\n\nTreść notatki z polskimi znakami: żółć.\n",
        ),
    ]);
    let manifest = c.engine.manifest_of(ID).expect("manifest");
    assert_eq!(manifest.id, "fiszki");

    let views = c.engine.views();
    let by_name: BTreeMap<String, _> = views.into_iter().map(|v| (v.name.clone(), v)).collect();
    assert_eq!(by_name["decks"].icon, "layers");
    assert!(by_name["decks"].actions.is_empty());
    assert_eq!(by_name["review"].icon, "layers");
    assert_eq!(
        by_name["review"].actions,
        vec!["grade", "reset", "reveal", "typed", "undo"]
    );
    assert_eq!(by_name["stats"].icon, "chart-column");
    assert_eq!(by_name["notes"].icon, "file-text");
    assert_eq!(
        by_name["notes"].actions,
        vec!["grade", "skip", "undo", "unskip"]
    );

    let cmds = c.engine.commands();
    let cmd_names: Vec<String> = cmds.iter().map(|x| x.name.clone()).collect();
    assert_eq!(
        cmd_names,
        vec![
            "count",
            "due",
            "grade",
            "list",
            "notes",
            "occlusion",
            "review-note",
            "schedule",
            "schedule-note",
            "show",
            "stats",
            "undo",
        ]
    );
    assert!(cmds.iter().all(|x| !x.palette));

    // All four views parse cleanly via viewtree::parse_view (both standalone and shown="page")
    for view in ["decks", "review", "stats", "notes"] {
        let standalone = c.render0(view);
        let parsed = parse_view(&standalone.to_map());
        assert!(!parsed.is_empty(), "{view} standalone produced empty tree");

        let page = c.render(view, &params([("shown", vtext("page"))]));
        let parsed_page = parse_view(&page.to_map());
        assert!(
            matches!(
                parsed_page.first().map(|l| &l.content),
                Some(LineContent::Header(_))
            ),
            "{view} page should start with Header: {parsed_page:?}"
        );
        assert!(
            parsed_page
                .iter()
                .any(|l| matches!(l.content, LineContent::Tabs(_))),
            "{view} page should contain Tabs"
        );
    }
}

// ---- FSRS-6 scheduling -------------------------------------------------------------------------

#[test]
fn fsrs6_reference_vectors() {
    let c = open(&[]);
    let grades = [3, 3, 3, 3, 3, 3, 1, 1, 3, 3, 3, 3, 3];
    let s = c.steps0(&grades);
    assert_eq!(s.len(), grades.len());
    let intervals: Vec<i64> = s.iter().map(|v| v.get("interval").to_i64()).collect();
    assert_eq!(
        intervals,
        vec![0, 2, 11, 46, 163, 498, 0, 0, 2, 4, 7, 12, 21]
    );
    let sd = [
        (2.3065, 2.1181039705),
        (2.3065, 2.1112142358),
        (10.9710482631, 2.1043313908),
        (46.3168584401, 2.0974554288),
        (162.9998157747, 2.0905863426),
        (497.8765551246, 2.0837241256),
        (6.8904125076, 7.3832023200),
        (2.1545983743, 9.1251047661),
        (2.1545983743, 9.1112080307),
        (3.9831233795, 9.0973251919),
        (7.2362544769, 9.0834562360),
        (12.4830435787, 9.0696011491),
        (20.7703572850, 9.0557599172),
    ];
    let states = [
        "learning",
        "review",
        "review",
        "review",
        "review",
        "review",
        "relearning",
        "relearning",
        "review",
        "review",
        "review",
        "review",
        "review",
    ];
    for (i, m) in s.iter().enumerate() {
        check_close(
            m.get("stability").to_f64(),
            sd[i].0,
            1e-6,
            &format!("s {i}"),
        );
        check_close(
            m.get("difficulty").to_f64(),
            sd[i].1,
            1e-6,
            &format!("d {i}"),
        );
        assert_eq!(t(m, "state"), states[i], "{i}");
    }
    assert_eq!(s[0].get("minutes").to_i64(), 10);
    assert_eq!(s[6].get("minutes").to_i64(), 10);
    assert_eq!(s[6].get("lapses").to_i64(), 1);
    assert_eq!(s.last().unwrap().get("reps").to_i64(), 13);

    // Same-day short-term stability & memory state vector
    let mem = c.steps(
        ints(&[1, 3, 3, 3, 3, 3]),
        &params([(
            "at",
            texts([
                "2022-11-29 12:30",
                "2022-11-29 12:30",
                "2022-11-30 12:30",
                "2022-12-03 12:30",
                "2022-12-11 12:30",
                "2023-01-01 12:30",
            ]),
        )]),
    );
    check_close(
        mem.last().unwrap().get("stability").to_f64(),
        53.62691,
        1e-4,
        "mem s",
    );
    check_close(
        mem.last().unwrap().get("difficulty").to_f64(),
        6.3574867,
        1e-4,
        "mem d",
    );
    check_close(
        mem[1].get("stability").to_f64(),
        0.2466891878,
        1e-8,
        "same-day s1",
    );

    // First review of each grade + retrievability
    for (name, grade, stab, diff, state, mins) in [
        ("again", 1, 0.212, 6.4133, "learning", 1),
        ("hard", 2, 1.2931, 5.11217071, "learning", 6),
        ("good", 3, 2.3065, 2.11810397, "learning", 10),
        ("easy", 4, 8.2956, 1.0, "review", 8 * 1440),
    ] {
        let m = at(&c.steps0(&[grade]), 0);
        check_close(m.get("stability").to_f64(), stab, 1e-7, name);
        check_close(m.get("difficulty").to_f64(), diff, 1e-7, name);
        assert_eq!(t(&m, "state"), state, "{name}");
        assert_eq!(m.get("minutes").to_i64(), mins, "{name}");
        if grade == 4 {
            check_close(m.get("r").to_f64(), 0.9024733, 1e-6, "easy r");
        }
    }

    // SM-2 conversion
    for (name, ease, interval, stab, diff) in [
        ("2.5x10", 2.5, 10, 10.0, 6.914055235771552),
        ("1.3x20", 1.3, 20, 20.0, 10.0),
        ("2.0x15", 2.0, 15, 15.0, 8.0856746),
    ] {
        let m = c.command(
            "schedule",
            &params([(
                "sm2",
                Variant::List(vec![Variant::Double(ease), Variant::Int(interval)]),
            )]),
        );
        check_close(m.get("stability").to_f64(), stab, 1e-4, name);
        check_close(m.get("difficulty").to_f64(), diff, 1e-4, name);
    }

    // Deterministic FNV-1a + Mulberry32 fuzz & ranges
    let draw = c.command("schedule", &params([("draw", vtext("string-card-1"))]));
    assert_eq!(draw.get("hash").to_i64(), 2_086_300_423);
    check_close(draw.get("draw").to_f64(), 0.643895001616329, 1e-12, "draw");
    for (days, low, high) in [(3, 2, 4), (10, 8, 12), (30, 27, 33), (100, 93, 107)] {
        let r = c.command("schedule", &params([("fuzzRange", Variant::Int(days))]));
        assert_eq!(r.get("low").to_i64(), low, "{days}");
        assert_eq!(r.get("high").to_i64(), high, "{days}");
    }
    let mut seen = BTreeSet::new();
    for k in 0..40 {
        let args = params([
            ("fuzz", Variant::Bool(true)),
            ("seed", vtext(format!("card-{k}"))),
        ]);
        let a = at(&c.steps(ints(&[3, 3, 3]), &args), 2)
            .get("interval")
            .to_i64();
        let b = at(&c.steps(ints(&[3, 3, 3]), &args), 2)
            .get("interval")
            .to_i64();
        assert_eq!(a, b);
        assert!((9..=13).contains(&a), "{a}");
        seen.insert(a);
    }
    assert!(seen.len() >= 3);

    // Custom weights (list, text, invalid fallback) + Polish/English grade words + bad grade error
    let custom_w: Vec<Variant> = [
        0.212, 1.2931, 5.5, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
        0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
    ]
    .iter()
    .map(|d| Variant::Double(*d))
    .collect();
    let m_custom = at(
        &c.steps(
            ints(&[3]),
            &params([("fsrsWeights", Variant::List(custom_w))]),
        ),
        0,
    );
    check_close(m_custom.get("stability").to_f64(), 5.5, 1e-9, "custom w");
    check_close(
        at(&c.steps0(&[3]), 0).get("stability").to_f64(),
        2.3065,
        1e-9,
        "reverted to default w",
    );
    assert_eq!(
        c.steps(texts(["dobrze", "good"]), &VariantMap::new()).len(),
        2
    );
    assert_eq!(
        t(
            &c.command("schedule", &params([("grades", texts(["wow"]))])),
            "error"
        ),
        "bad_argument"
    );
}

// ---- Card parsing & settings -------------------------------------------------------------------

#[test]
fn card_formats_settings_and_logseq() {
    let tag = "---\ntags: [fiszki]\n---\n";
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "single line",
            format!("{tag}Stolica Peru::Lima\nStolica Polski :: Warszawa\n"),
            vec![
                "basic 1/1 Stolica Peru → Lima".into(),
                "basic 1/1 Stolica Polski → Warszawa".into(),
            ],
        ),
        (
            "both ways",
            format!("{tag}żółw:::turtle\n"),
            vec![
                "reversed 1/2 żółw → turtle".into(),
                "reversed 2/2 turtle → żółw".into(),
            ],
        ),
        (
            "a::b:::c",
            format!("{tag}a::b:::c\n"),
            vec![
                "reversed 1/2 a::b → c".into(),
                "reversed 2/2 c → a::b".into(),
            ],
        ),
        (
            "multiline",
            format!("{tag}Jaka rzeka płynie\nprzez Kraków?\n?\nWisła\nze źródłami w Beskidach\n"),
            vec!["multiline 1/1 Jaka rzeka płynie\nprzez Kraków? → Wisła\nze źródłami w Beskidach".into()],
        ),
        (
            "multiline reversed",
            format!("{tag}Gęś\n??\ngoose\n"),
            vec![
                "multireversed 1/2 Gęś → goose".into(),
                "multireversed 2/2 goose → Gęś".into(),
            ],
        ),
        (
            "clozes",
            format!("{tag}Najwyższe są ==Rysy== w ==Tatrach==.\n"),
            vec![
                "cloze 1/2 Najwyższe są **[…]** w Tatrach. → Najwyższe są ==Rysy== w Tatrach.".into(),
                "cloze 2/2 Najwyższe są Rysy w **[…]**. → Najwyższe są Rysy w ==Tatrach==.".into(),
            ],
        ),
        (
            "numbered cloze with hint",
            format!("{tag}==1;;Kopernik;;astronom== urodził się w ==2;;Toruniu== (==1;;1473==).\n"),
            vec![
                "cloze 1/2 **[astronom]** urodził się w Toruniu (**[…]**). → ==Kopernik== urodził się w Toruniu (==1473==).".into(),
                "cloze 2/2 Kopernik urodził się w **[…]** (1473). → Kopernik urodził się w ==Toruniu== (1473).".into(),
            ],
        ),
        (
            "Anki cloze",
            format!("{tag}Słowo {{{{c1::żółw::zwierzę}}}} i {{{{c2::jeż}}}}.\n"),
            vec![
                "cloze 1/2 Słowo **[zwierzę]** i jeż. → Słowo ==żółw== i jeż.".into(),
                "cloze 2/2 Słowo żółw i **[…]**. → Słowo żółw i ==jeż==.".into(),
            ],
        ),
        (
            "list items, block id, property skipped, code skipped, HTML comment skipped",
            format!(
                "{tag}- dom::house ^abc123\n- [ ] kot::cat\nStolica:: Warszawa\n`a::b` i c::d\n<!-- ukryte::nie -->\n```\nkod::nie\n```\n"
            ),
            vec![
                "basic 1/1 dom → house".into(),
                "basic 1/1 kot → cat".into(),
            ],
        ),
        (
            "CRLF",
            format!("{tag}Zima::winter\n\nRok\n?\nyear\n").replace('\n', "\r\n"),
            vec![
                "basic 1/1 Zima → winter".into(),
                "multiline 1/1 Rok → year".into(),
            ],
        ),
    ];
    for (name, note, expected) in rows {
        let c = open(&[("Nauka.md", note.as_str())]);
        assert_eq!(c.short_cards(&VariantMap::new()), expected, "{name}");
    }

    // Custom separators, bold/curly/custom clozes, multilineEndMarker
    let c = open(&[(
        "Nauka.md",
        "---\ntags: [fiszki]\n---\nStolica => Warszawa\n\n**1;;Kopernik;;astronom** w **2;;Toruniu**\n\n{{Kraków}}\n\n<<Gdańsk>>\n",
    )]);
    assert_eq!(
        c.short_cards(&params([
            ("singleLineSeparator", vtext("=>")),
            ("clozeBold", Variant::Bool(true)),
            ("clozeCurly", Variant::Bool(true)),
            ("clozePatterns", texts(["<<[123;;]answer[;;hint]>>"])),
        ])),
        vec![
            "basic 1/1 Stolica → Warszawa",
            "cloze 1/2 **[astronom]** w Toruniu → ==Kopernik== w Toruniu",
            "cloze 2/2 Kopernik w **[…]** → Kopernik w ==Toruniu==",
            "cloze 1/1 **[…]** → ==Kraków==",
            "cloze 1/1 **[…]** → ==Gdańsk==",
        ]
    );

    // Logseq #card blocks
    let c = open(&[(
        "pages/Polski.md",
        "- Stolicą Francji jest {{cloze Paryż}} #card\n- Co znaczy „brulion”? #card #słówka\n  card-repeats:: 1\n  - zeszyt na **notatki**\n    - też: szkic\n- Najdłuższa rzeka to {{cloze Wisła \\\\ rzeka}} #card\n- zwykły blok\n",
    )]);
    assert_eq!(
        c.short_cards(&VariantMap::new()),
        vec![
            "logseq 1/1 Stolicą Francji jest **[…]** → Stolicą Francji jest ==Paryż==",
            "logseq 1/1 Co znaczy „brulion”? → zeszyt na **notatki**\n  - też: szkic",
            "logseq 1/1 Najdłuższa rzeka to **(rzeka)** → Najdłuższa rzeka to ==Wisła==",
        ]
    );

    // foldersAsDecks + ignored tags/folders
    let c = open(&[
        ("Nauka/Hiszpański/Czasowniki.md", "comer::jeść\n"),
        ("Archiwum/Stare.md", "#fiszki\n\nG::H\n"),
        ("Kursy/2024/Lekcja.md", "#fiszki\n\nI::J\n"),
        ("Szkic.md", "#fiszki #szkic\n\nC::D\n"),
        ("Luźne.md", "#fiszki/x\n\ncat::kot\n"),
    ]);
    let filtered = c.short_cards(&params([
        ("foldersAsDecks", Variant::Bool(true)),
        ("tagsToIgnore", vtext("#szkic")),
        ("foldersToIgnore", texts(["Archiwum", "Kursy/*/*.md"])),
    ]));
    assert_eq!(
        filtered,
        vec!["basic 1/1 cat → kot", "basic 1/1 comer → jeść"]
    );
}

// ---- State persistence, show, grade, review log, Logseq write ----------------------------------

#[test]
fn state_persistence_show_grade_and_logseq() {
    let rows = [
        (
            "single line",
            "#fiszki\n\nA::B\nC::D\n",
            "A",
            "#fiszki\n\nA::B %1\nC::D\n",
        ),
        (
            "CRLF, no final break",
            "#fiszki\r\n\r\nA::B\r\nC::D",
            "C",
            "#fiszki\r\n\r\nA::B\r\nC::D %1",
        ),
        (
            "BOM",
            "\u{FEFF}A::B #fiszki\n",
            "A",
            "\u{FEFF}A::B #fiszki %1\n",
        ),
        (
            "block id stays last",
            "#fiszki\n- A::B ^abc-1\n",
            "A",
            "#fiszki\n- A::B %1 ^abc-1\n",
        ),
        (
            "comment on its own line",
            "#fiszki\n\nA::B\n<!--SR:!2026-11-18,4,270-->\nC::D\n",
            "A",
            "#fiszki\n\nA::B\n%1\nC::D\n",
        ),
        (
            "ends with a fence",
            "#fiszki\n\nKod?\n?\n```\nx\n```\n",
            "Kod?",
            "#fiszki\n\nKod?\n?\n```\nx\n```\n%1\n",
        ),
    ];
    for (name, before, question, after) in rows {
        let c = open(&[("Nauka.md", before)]);
        let card = c.card_where(question);
        let id = card.get("id");
        // Verify `show` command returns card + next schedule preview
        let shown = c.command("show", &params([("id", id.clone())]));
        assert_eq!(t(&shown, "question"), question, "{name}");
        assert!(!is_empty(&shown.get("next").get("good")), "{name}");

        let r = c.command(
            "grade",
            &params([("id", id.clone()), ("grade", vtext("good"))]),
        );
        assert!(t(&r, "error").is_empty(), "{name}: {}", t(&r, "message"));
        let m = r.get("after");
        let comment = format!(
            "<!--SR:!fsrs,{},{},{},{},{},{},{},{},{}-->",
            utc(&t(&m, "due")),
            m.get("interval").to_i64(),
            m.get("stability").to_qstring(),
            m.get("difficulty").to_qstring(),
            if t(&m, "state") == "review" { 2 } else { 1 },
            m.get("reps").to_i64(),
            m.get("lapses").to_i64(),
            m.get("step").to_i64(),
            utc("2026-11-20 18:30")
        );
        assert_eq!(
            c.on_disk("Nauka.md"),
            after.replace("%1", comment.as_str()),
            "{name}"
        );
        let again = c.card_where(question).get("memory");
        assert!(approx(
            again.get("stability").to_f64(),
            m.get("stability").to_f64()
        ));
        assert_eq!(t(&again, "lastReview"), "2026-11-20 18:30");

        let log = c.on_disk("Fiszki/Powtórki 2026-11.md");
        assert!(log.contains("- 2026-11-20 18:30 dobrze · ") && log.contains(question));
        assert!(log.contains(&format!(" <!--{}-->\n", t(&card, "id"))));
    }

    // Siblings + Logseq property writes + external Logseq review taking precedence
    let c = open(&[
        (
            "Nauka.md",
            "#fiszki\n\nraz:::dwa\ntrzy:::cztery <!--SR:!2026-11-25,10,250-->\n",
        ),
        ("Logseq.md", "- Pytanie #card\n  - Odpowiedź\n- Inny\n"),
    ]);
    c.command(
        "grade",
        &params([
            ("id", c.card_where("dwa").get("id")),
            ("grade", Variant::Int(3)),
        ]),
    );
    c.command(
        "grade",
        &params([
            ("id", c.card_where("cztery").get("id")),
            ("grade", Variant::Int(4)),
        ]),
    );
    let text = c.on_disk("Nauka.md");
    let lines: Vec<&str> = text.split('\n').collect();
    assert!(lines[2].starts_with("raz:::dwa <!--SR:!2000-01-01,1,250!fsrs,"));
    assert!(lines[3].starts_with("trzy:::cztery <!--SR:!2026-11-25,10,250!fsrs,"));

    c.command(
        "grade",
        &params([
            ("id", c.card_where("Pytanie").get("id")),
            ("grade", vtext("łatwe")),
            ("fuzz", Variant::Bool(false)),
        ]),
    );
    let logseq_text = c.on_disk("Logseq.md");
    let lq: Vec<&str> = logseq_text.split('\n').collect();
    assert_eq!(lq[0], "- Pytanie #card");
    assert_eq!(lq[1], "  card-last-interval:: 8");
    assert_eq!(lq[2], "  card-repeats:: 1");
    assert_eq!(lq[3], "  card-ease-factor:: 3");
    assert_eq!(
        lq[4],
        format!("  card-next-schedule:: {}", utc("2026-11-28 18:30"))
    );
    assert_eq!(
        lq[5],
        format!("  card-last-reviewed:: {}", utc("2026-11-20 18:30"))
    );
    assert_eq!(lq[6], "  card-last-score:: 5");
    assert!(lq[7].starts_with(&format!(
        "  card-fsrs:: {},8,8.2956,1,2,1,0,0,",
        utc("2026-11-28 18:30")
    )));
    assert_eq!(lq[8], "  - Odpowiedź");
    assert_eq!(lq[9], "- Inny");

    // External Logseq review later overrides card-fsrs
    let updated = logseq_text
        .replace(
            &format!("card-last-reviewed:: {}", utc("2026-11-20 18:30")),
            "card-last-reviewed:: 2026-11-29T10:00:00.000Z",
        )
        .replace("card-last-interval:: 8", "card-last-interval:: 20");
    c.write("Logseq.md", &updated);
    assert!(approx(
        c.card_where("Pytanie")
            .get("memory")
            .get("stability")
            .to_f64(),
        20.0
    ));

    // Error paths on show / grade
    assert_eq!(
        t(
            &c.command("show", &params([("id", vtext("nope"))])),
            "error"
        ),
        "card_not_found"
    );
    assert_eq!(
        t(
            &c.command(
                "grade",
                &params([("id", vtext("nope")), ("grade", vtext("good"))])
            ),
            "error"
        ),
        "card_not_found"
    );
    assert_eq!(
        t(
            &c.command(
                "grade",
                &params([("id", vtext("nope")), ("grade", vtext("bogus"))])
            ),
            "error"
        ),
        "bad_argument"
    );
}

// ---- Review view actions, typing, queue, stats, localization -----------------------------------

#[test]
fn review_session_queue_stats_and_views() {
    let note = "---\ntags: [fiszki]\n---\nStolica Peru::Lima\nStolica Chile::Santiago\n";
    let c = open(&[("Nauka.md", note)]);
    let no_fuzz = params([("fuzz", Variant::Bool(false))]);

    let mut view = c.render("review", &no_fuzz);
    assert!(!parse_view(&view.to_map()).is_empty());
    let reveal = first_of_type(&view, "button", "reveal");
    assert_eq!(t(&reveal, "key"), "space");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "Stolica Peru"
    );

    assert!(c.act("reveal", &reveal.get("args").to_map()).ok());
    view = c.render("review", &no_fuzz);
    assert!(!parse_view(&view.to_map()).is_empty());
    let grades = grade_nodes(&view);
    assert_eq!(grades.len(), 4);
    assert_eq!(t(&grades[0], "hint"), "1 min");
    assert_eq!(t(&grades[2], "hint"), "10 min");
    assert_eq!(t(&grades[3], "hint"), "8 dni");
    assert!(c.act("grade", &grades[2].get("args").to_map()).ok());
    assert!(
        c.on_disk("Nauka.md")
            .contains("Stolica Peru::Lima <!--SR:!fsrs,")
    );
    assert!(
        c.on_disk("Fiszki/Powtórki 2026-11.md")
            .contains("dobrze · nowa · Stolica Peru")
    );

    // Next card shown, undo restores both note & log
    view = c.render0("review");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "Stolica Chile"
    );
    let undo = first_of_type(&view, "button", "undo");
    assert!(c.act("undo", &undo.get("args").to_map()).ok());
    assert_eq!(c.on_disk("Nauka.md"), note);
    assert!(
        !c.on_disk("Fiszki/Powtórki 2026-11.md")
            .contains("Stolica Peru")
    );

    // Card shown again with answer; external edit makes stale grade return warning
    view = c.render0("review");
    let stale = first_of_type(&view, "button", "grade").get("args").to_map();
    c.write("Nauka.md", &note.replace("Lima", "Lima!"));
    let warn = c.act("grade", &stale);
    assert!(warn.ok());
    assert_eq!(t(&warn.value, "tone"), "warning");
    assert!(!c.on_disk("Nauka.md").contains("<!--SR:"));

    // Reset action
    let c = open(&[(
        "Nauka.md",
        "#fiszki\n\nStolica Peru::Lima <!--SR:!2026-11-25,10,250-->\n",
    )]);
    let view = c.render("review", &params([("ahead", Variant::Int(10))]));
    let reveal_args = first_of_type(&view, "button", "reveal")
        .get("args")
        .to_map();
    let r = c.act("reset", &reveal_args);
    assert!(r.ok());
    assert_eq!(t(&r.value, "tone"), "success");
    assert_eq!(c.on_disk("Nauka.md"), "#fiszki\n\nStolica Peru::Lima\n");

    // Typed answer + clozesAsInputs
    let c = open(&[(
        "Nauka.md",
        "---\ntags: [fiszki]\n---\nNajwyższe są ==Rysy== w Tatrach.\n",
    )]);
    let cloze_in = params([
        ("fuzz", Variant::Bool(false)),
        ("clozesAsInputs", Variant::Bool(true)),
    ]);
    let mut view = c.render("review", &cloze_in);
    let field = first_of_type(&view, "input", "");
    assert_eq!(t(&field, "action"), "typed");
    let mut args = field.get("args").to_map();
    args.insert("value".into(), vtext("rysy"));
    assert!(c.act("typed", &args).ok());
    view = c.render("review", &cloze_in);
    assert!(
        nodes(&view)
            .iter()
            .any(|n| t(n, "text").contains("rysy") && t(n, "tone") == "success")
    );

    // Queue, daily new limit from log, count, stats, decks grouping
    let mut big = String::from("#fiszki\n\n");
    for i in 1..=30 {
        big.push_str(&format!("nowe {i}::new {i}\n"));
    }
    big.push_str("stara::old <!--SR:!2026-11-20,5,250-->\n");
    big.push_str("jutro::tomorrow <!--SR:!2026-11-21,5,250-->\n");
    big.push_str(&format!(
        "ucząca::learning <!--SR:!fsrs,{},0,2.3,2.1,1,1,0,1,{}-->\n",
        utc("2026-11-20 18:20"),
        utc("2026-11-20 18:10")
    ));
    let mut log = String::from("x\n\n");
    for i in 0..15 {
        log.push_str(&format!("- 2026-11-20 08:{i:02} good · new · coś\n"));
    }
    log.push_str("- 2026-11-19 08:00 again · review · wczoraj\n");
    let c = open(&[
        ("Nauka/Talie.md", big.as_str()),
        ("Flashcards/Reviews 2026-11.md", log.as_str()),
    ]);
    let cnt = c.cmd("count");
    assert_eq!(cnt.get("review").to_i64(), 1);
    assert_eq!(cnt.get("due").to_i64(), 2);
    assert_eq!(cnt.get("new").to_i64(), 5);
    assert_eq!(cnt.get("total").to_i64(), 33);

    let due = c.cards(&params([("due", Variant::Bool(true))]));
    assert_eq!(due.len(), 7);
    assert_eq!(t(&due[0], "question"), "ucząca");
    assert_eq!(t(&due[1], "question"), "stara");
    assert_eq!(t(&due[2], "question"), "nowe 1");

    let st = c.cmd("stats");
    assert_eq!(st.get("reviewedToday").to_i64(), 15);
    assert!(approx(st.get("retention").to_f64(), 0.0));
    assert_eq!(st.get("perDay").to_list().len(), 30);
    assert_eq!(
        at(&st.get("forecast").to_list(), 1).get("count").to_i64(),
        1
    );

    let stats_view = c.render0("stats");
    let parsed_stats = parse_view(&stats_view.to_map());
    assert!(
        parsed_stats
            .iter()
            .filter(|l| matches!(l.content, LineContent::Chart(_)))
            .count()
            == 2
    );

    // Decks by tag & folder + EN / DE localization
    let c_multi = open(&[
        ("Nauka/Geografia.md", "#fiszki/geografia\n\nPeru::Lima\n"),
        ("Nauka/Języki/Angielski.md", "#flashcards\n\ndog::pies\n"),
    ]);
    assert_eq!(
        deck_titles(&c_multi.render0("decks")),
        vec![
            "Ucz się wszystkich|",
            "#fiszki|tag:fiszki",
            "geografia|tag:fiszki/geografia",
            "#flashcards|tag:flashcards",
        ]
    );
    let c_en = open_in(&[("Words.md", "#flashcards\n\ndog::pies\n")], "en");
    assert_eq!(
        t(
            &first_of_type(&c_en.render0("review"), "button", "reveal"),
            "label"
        ),
        "Show answer"
    );
    let c_de = open_in(&[("Wörter.md", "#flashcards\n\nHund::pies\n")], "de");
    assert_eq!(
        t(
            &first_of_type(&c_de.render0("review"), "button", "reveal"),
            "label"
        ),
        "Antwort zeigen"
    );
    // The German flashcards are "Lernkarten", as the app's sidebar and settings call them: the
    // plugin's name, its page's header, the tabs' label and the empty state.
    assert_eq!(
        c_de.engine.manifest_of(ID).expect("de manifest").name,
        "Lernkarten"
    );
    let page = params([("shown", vtext("page"))]);
    let decks_de = c_de.render("decks", &page);
    assert_eq!(
        t(&first_of_type(&decks_de, "header", ""), "title"),
        "Lernkarten"
    );
    assert_eq!(
        t(&first_of_type(&decks_de, "tabs", ""), "label"),
        "Ansichten der Lernkarten"
    );
    let none_de = open_in(&[], "de");
    assert_eq!(
        t(
            &first_of_type(&none_de.render("decks", &page), "empty", ""),
            "title"
        ),
        "Noch keine Lernkarten"
    );

    // typeAnswer on a basic card (wrong answer shows warning + diff, right answer shows success)
    let c_type = open(&[("Nauka.md", "#fiszki\n\nStolica Peru::Lima\n")]);
    let type_p = params([
        ("fuzz", Variant::Bool(false)),
        ("typeAnswer", Variant::Bool(true)),
    ]);
    let view = c_type.render("review", &type_p);
    let field = first_of_type(&view, "input", "");
    assert_eq!(t(&field, "action"), "typed");
    let mut args = field.get("args").to_map();
    args.insert("value".into(), vtext("Cusco"));
    assert!(c_type.act("typed", &args).ok());
    let view = c_type.render("review", &type_p);
    assert!(
        nodes(&view)
            .iter()
            .any(|n| t(n, "text").contains("Cusco") && t(n, "tone") == "danger")
    );

    // multilineEndMarker writes scheduling comment before the end marker
    let c_end = open(&[(
        "Nauka.md",
        "#fiszki\n\nPierwsza linia\n?\nDruga linia\n\nTrzecia linia\n---\n\nInny tekst\n",
    )]);
    let end_p = params([
        ("multilineEndMarker", vtext("---")),
        ("fuzz", Variant::Bool(false)),
    ]);
    let cards = c_end.cards(&end_p);
    assert_eq!(cards.len(), 1);
    assert_eq!(t(&cards[0], "answer"), "Druga linia\n\nTrzecia linia");
    let mut g_args = end_p.clone();
    g_args.insert("id".into(), cards[0].get("id"));
    g_args.insert("grade".into(), vtext("good"));
    let g_res = c_end.command("grade", &g_args);
    assert!(t(&g_res, "error").is_empty(), "{}", t(&g_res, "message"));
    let disk = c_end.on_disk("Nauka.md");
    assert!(disk.contains("Trzecia linia <!--SR:!fsrs,"));
    assert!(disk.contains("-->\n---\n\nInny tekst\n"));
    let cards_after = c_end.cards(&end_p);
    assert_eq!(cards_after.len(), 1);
    assert_eq!(t(&cards_after[0].get("memory"), "state"), "learning");
}

// ---- Whole-note reviews ------------------------------------------------------------------------

#[test]
fn whole_note_reviews_schedule_state_and_session() {
    let c = open(&[]);
    let empty_hist = || params([("histogram", Variant::Map(VariantMap::new()))]);
    let notebook_cfg = FlashcardsConfig {
        easy_bonus: 2.0,
        load_balance: false,
        ..FlashcardsConfig::default()
    };

    // schedule-note vectors
    let check_sched = |grade: &str,
                       ivl: f64,
                       ease: f64,
                       late: f64,
                       more: VariantMap,
                       want_i: f64,
                       want_e: f64| {
        let mut args = more;
        args.insert("grade".into(), vtext(grade));
        args.insert("interval".into(), Variant::Double(ivl));
        args.insert("ease".into(), Variant::Double(ease));
        args.insert("late".into(), Variant::Double(late));
        let out = c.command("schedule-note", &args);
        assert!(t(&out, "error").is_empty(), "{}", t(&out, "message"));
        assert!(
            approx(out.get("interval").to_f64(), want_i),
            "{grade}: {}",
            out.get("interval").to_f64()
        );
        assert!(
            approx(out.get("ease").to_f64(), want_e),
            "{grade}: {}",
            out.get("ease").to_f64()
        );
    };
    check_sched("easy", 1.0, 250.0, 0.0, empty_hist(), 4.0, 270.0);
    check_sched("good", 1.0, 250.0, 0.0, empty_hist(), 3.0, 250.0);
    check_sched("hard", 1.0, 250.0, 0.0, empty_hist(), 1.0, 230.0);
    check_sched("good", 10.0, 250.0, 2.0, empty_hist(), 28.0, 250.0);
    check_sched(
        "easy",
        1.0,
        250.0,
        0.0,
        flashcards_settings(&notebook_cfg),
        5.4,
        270.0,
    );
    check_sched(
        "good",
        7.0,
        250.0,
        0.0,
        params([(
            "histogram",
            Variant::Map(params([
                ("17", Variant::Int(4)),
                ("18", Variant::Int(5)),
                ("19", Variant::Int(3)),
            ])),
        )]),
        19.0,
        250.0,
    );

    // Frontmatter creation, preservation (CRLF, BOM, comments, quotes, key order, date formats)
    let state_rows = [
        (
            "no frontmatter",
            "#review\n\nZażółć gęślą jaźń\n",
            "good",
            "---\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\n#review\n\nZażółć gęślą jaźń\n",
        ),
        (
            "CRLF",
            "#review\r\n\r\nŁąka\r\n",
            "good",
            "---\r\nsr-due: 2026-11-23\r\nsr-interval: 3\r\nsr-ease: 250\r\n---\r\n#review\r\n\r\nŁąka\r\n",
        ),
        (
            "BOM",
            "\u{FEFF}#review\nTreść\n",
            "good",
            "\u{FEFF}---\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\n#review\nTreść\n",
        ),
        (
            "quoted and comment",
            "---\ntags: [review]\nsr-due: \"2026-11-20\"\nsr-interval: 3\nsr-ease: 250 # moja\n---\nTreść\n",
            "easy",
            "---\ntags: [review]\nsr-due: \"2026-12-01\"\nsr-interval: 11\nsr-ease: 270 # moja\n---\nTreść\n",
        ),
        (
            "DD-MM-YYYY date",
            "---\ntags: [review]\nsr-due: 20-11-2026\nsr-interval: 3\nsr-ease: 250\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-28\nsr-interval: 8\nsr-ease: 250\n---\n",
        ),
        (
            "JS date",
            "---\ntags: [review]\nsr-due: Fri Nov 20 2026\nsr-interval: 3\nsr-ease: 250\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-28\nsr-interval: 8\nsr-ease: 250\n---\n",
        ),
    ];
    for (name, before, grade, after) in state_rows {
        let c = open(&[("Notatka.md", before)]);
        assert_eq!(
            c.cmd("notes").get("counts").get("total").to_i64(),
            1,
            "{name}"
        );
        let r = c.command(
            "review-note",
            &params([("page", vtext("Notatka")), ("grade", vtext(grade))]),
        );
        assert!(t(&r, "error").is_empty(), "{name}: {}", t(&r, "message"));
        assert_eq!(c.on_disk("Notatka.md"), after, "{name}");
    }

    // Notes view session: grade, skip, unskip, undo, stale header refusal
    let first = "---\ntags: [review]\nsr-due: 2026-11-19\nsr-interval: 4\nsr-ease: 260\n---\n# Notatka\n\nTreść ąę\n";
    let second = "#review\n\nDruga\n";
    let c = open(&[("Notatka.md", first), ("Nowa.md", second)]);
    let mut view = c.render0("notes");
    assert!(!parse_view(&view.to_map()).is_empty());
    let grades = grade_nodes(&view);
    assert_eq!(grades.len(), 3);
    assert_eq!(t(&grades[1], "hint"), "12 dni");

    assert!(c.act2("grade", &grades[1].get("args").to_map()).ok());
    assert_eq!(
        c.on_disk("Notatka.md"),
        first
            .replace("2026-11-19", "2026-12-02")
            .replace("sr-interval: 4", "sr-interval: 12")
    );
    view = c.render0("notes");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "#review\n\nDruga"
    );
    let skip_args = first_of_type(&view, "button", "skip").get("args").to_map();
    assert!(c.act2("skip", &skip_args).ok());
    view = c.render0("notes");
    assert_eq!(
        t(&first_of_type(&view, "empty", ""), "title"),
        "Notatki na dziś przejrzane"
    );
    assert!(c.act2("unskip", &VariantMap::new()).ok());
    assert!(c.act2("undo", &VariantMap::new()).ok());
    assert_eq!(c.on_disk("Notatka.md"), first);

    // Custom #powtorka tag + error cases
    let c_pow = open(&[
        ("X.md", "#powtorka\n\nTreść\n"),
        ("Zwykła.md", "Bez tagu.\n"),
    ]);
    let res = c_pow.command("notes", &params([("reviewTags", vtext("powtorka"))]));
    assert_eq!(res.get("counts").get("total").to_i64(), 1);
    assert_eq!(
        t(
            &c_pow.command(
                "review-note",
                &params([("page", vtext("Zwykła")), ("grade", vtext("good"))])
            ),
            "error"
        ),
        "not_review_note"
    );
    assert_eq!(
        t(
            &c_pow.command(
                "review-note",
                &params([("page", vtext("Nie ma")), ("grade", vtext("good"))])
            ),
            "error"
        ),
        "note_not_found"
    );
    assert_eq!(
        t(
            &c_pow.command(
                "review-note",
                &params([("page", vtext("X")), ("grade", vtext("again"))])
            ),
            "error"
        ),
        "bad_argument"
    );

    // openRandomNote + long note body chunking with fenced code block
    let mut long_note = String::from("#review\n\n");
    for k in 0..40 {
        long_note.push_str(&format!(
            "Akapit {k} z polskim tekstem zażółć gęślą jaźń powtórzony kilka razy aby przekroczyć limit.\n\n"
        ));
    }
    long_note.push_str("```rust\nfn main() {}\n```\n");
    let c_long = open(&[
        ("A.md", long_note.as_str()),
        ("B.md", "#review\n\nKrótka\n"),
    ]);
    let view = c_long.render("notes", &params([("openRandomNote", Variant::Bool(true))]));
    assert!(!parse_view(&view.to_map()).is_empty());
    let view_a = c_long.render0("notes");
    let md_chunks: Vec<_> = nodes(&view_a)
        .into_iter()
        .filter(|n| t(n, "type") == "markdown")
        .collect();
    assert!(md_chunks.len() >= 2, "expected chunked markdown blocks");
    assert!(
        md_chunks
            .iter()
            .any(|n| t(n, "text").contains("```rust\nfn main() {}\n```"))
    );
}

// ---- Link weighting of whole-note reviews (PageRank) -------------------------------------------

#[test]
fn whole_note_reviews_weigh_new_notes_by_links_and_pagerank() {
    // Obsidian Spaced Repetition's `noteCalcNewSchedule`: a new note starts from the eases of the
    // notes it links to (weighted by links × PageRank), the new notes go highest PageRank first.
    let c = open(&[
        (
            "Łatwa.md",
            "---\ntags: [review]\nsr-due: 2026-12-30\nsr-interval: 30\nsr-ease: 300\n---\nŁatwa\n",
        ),
        (
            "Nowa.md",
            "#review\n\n[[Łatwa]], [[Łatwa|ta]] i ![[Łatwa#Wstęp]]\n",
        ),
        ("Ala.md", "#review\n\nBez linków\n"),
        ("Spis.md", "[[Nowa]] [[Nowa]] `[[Ala]]`\n"),
    ]);
    let listed = c.command("notes", &params([("due", Variant::Bool(true))]));
    let order: Vec<String> = listed
        .get("notes")
        .to_list()
        .iter()
        .map(|n| t(n, "page"))
        .collect();
    assert_eq!(order, ["Nowa", "Ala"], "the linked new note first");

    // c = ln(3.5) / ln(64) ≈ 0.3012; ease = 0.6988 × 250 + 0.3012 × 300 ≈ 265.
    let out = c.command(
        "review-note",
        &params([("page", vtext("Nowa")), ("grade", vtext("good"))]),
    );
    assert!(t(&out, "error").is_empty(), "{}", t(&out, "message"));
    assert_eq!(out.get("after").get("ease").to_f64(), 265.0);
    assert!(
        c.on_disk("Nowa.md").contains("sr-ease: 265\n"),
        "{}",
        c.on_disk("Nowa.md")
    );

    // A note linking nowhere starts from the base ease.
    let out = c.command(
        "review-note",
        &params([("page", vtext("Ala")), ("grade", vtext("good"))]),
    );
    assert_eq!(out.get("after").get("ease").to_f64(), 250.0);
}

#[test]
fn whole_note_review_pagerank_avoids_reading_non_review_notes() {
    use brulion_extensions::host::HostError;
    use brulion_extensions::{
        BlockQuery, Host, InsertAt, ModuleSource, NoteLink, NotifySpec, PageQuery, TimerSpec,
    };

    struct CountingHost {
        inner: NotebookHost,
        read_calls: Vec<String>,
        links_calls: usize,
    }

    impl Host for CountingHost {
        fn pages(&mut self, tag: &str) -> Vec<String> {
            self.inner.pages(tag)
        }
        fn find_pages(&mut self, query: &PageQuery) -> Vec<String> {
            self.inner.find_pages(query)
        }
        fn read(&mut self, page: &str) -> Option<String> {
            self.read_calls.push(page.to_string());
            self.inner.read(page)
        }
        fn page(&mut self, page: &str) -> VariantMap {
            self.inner.page(page)
        }
        fn blocks(&mut self, query: &BlockQuery) -> Vec<Variant> {
            self.inner.blocks(query)
        }
        fn search(&mut self, query: &str, limit: usize) -> Vec<Variant> {
            self.inner.search(query, limit)
        }
        fn query(&mut self, source: &str, limit: usize) -> Result<VariantMap, HostError> {
            self.inner.query(source, limit)
        }
        fn query_page(
            &mut self,
            source: &str,
            limit: usize,
            offset: usize,
        ) -> Result<VariantMap, HostError> {
            self.inner.query_page(source, limit, offset)
        }
        fn attachments(&mut self) -> Vec<String> {
            self.inner.attachments()
        }
        fn links(&mut self) -> Vec<NoteLink> {
            self.links_calls += 1;
            self.inner.links()
        }
        fn revision(&mut self) -> i64 {
            self.inner.revision()
        }
        fn check_extension(&mut self, page: &str, content: &str) -> VariantMap {
            self.inner.check_extension(page, content)
        }
        fn module(&mut self, requester: &str, name: &str) -> ModuleSource {
            self.inner.module(requester, name)
        }
        fn settings(&mut self, extension: &str) -> VariantMap {
            self.inner.settings(extension)
        }
        fn set_setting(
            &mut self,
            extension: &str,
            key: &str,
            value: &Variant,
        ) -> Result<(), HostError> {
            self.inner.set_setting(extension, key, value)
        }
        fn write(&mut self, extension: &str, page: &str, content: &str) -> Result<(), HostError> {
            self.inner.write(extension, page, content)
        }
        fn append_to_journal(
            &mut self,
            extension: &str,
            date: &str,
            markdown: &str,
        ) -> Result<(), HostError> {
            self.inner.append_to_journal(extension, date, markdown)
        }
        fn replace_block(
            &mut self,
            extension: &str,
            reference: &str,
            text: &str,
            task: Option<&str>,
        ) -> Result<String, HostError> {
            self.inner.replace_block(extension, reference, text, task)
        }
        fn append_to_page(
            &mut self,
            extension: &str,
            page: &str,
            markdown: &str,
        ) -> Result<(), HostError> {
            self.inner.append_to_page(extension, page, markdown)
        }
        fn insert_block(
            &mut self,
            extension: &str,
            reference: &str,
            markdown: &str,
            at: InsertAt,
        ) -> Result<String, HostError> {
            self.inner.insert_block(extension, reference, markdown, at)
        }
        fn remove_block(&mut self, extension: &str, reference: &str) -> Result<(), HostError> {
            self.inner.remove_block(extension, reference)
        }
        fn set_task(
            &mut self,
            extension: &str,
            reference: &str,
            status: &str,
        ) -> Result<String, HostError> {
            self.inner.set_task(extension, reference, status)
        }
        fn set_property(
            &mut self,
            extension: &str,
            reference: &str,
            key: &str,
            value: &str,
        ) -> Result<String, HostError> {
            self.inner.set_property(extension, reference, key, value)
        }
        fn set_properties(
            &mut self,
            extension: &str,
            reference: &str,
            props: &[(String, String)],
        ) -> Result<String, HostError> {
            self.inner.set_properties(extension, reference, props)
        }
        fn lines(&mut self, page: &str) -> Option<Vec<Variant>> {
            self.inner.lines(page)
        }
        fn replace_line(
            &mut self,
            extension: &str,
            reference: &str,
            text: &str,
        ) -> Result<String, HostError> {
            self.inner.replace_line(extension, reference, text)
        }
        fn insert_lines(
            &mut self,
            extension: &str,
            reference: &str,
            text: &str,
            before: bool,
        ) -> Result<String, HostError> {
            self.inner.insert_lines(extension, reference, text, before)
        }
        fn remove_line(&mut self, extension: &str, reference: &str) -> Result<(), HostError> {
            self.inner.remove_line(extension, reference)
        }
        fn today(&mut self) -> String {
            self.inner.today()
        }
        fn now(&mut self) -> String {
            self.inner.now()
        }
        fn week_start(&mut self) -> i64 {
            self.inner.week_start()
        }
        fn language(&mut self) -> String {
            self.inner.language()
        }
        fn ui_language(&mut self) -> String {
            self.inner.ui_language()
        }
        fn timer(&mut self, extension: &str, seconds: i64, label: &str) {
            self.inner.timer(extension, seconds, label)
        }
        fn start_timer(&mut self, extension: &str, spec: &TimerSpec) {
            self.inner.start_timer(extension, spec)
        }
        fn stop_timer(&mut self, extension: &str) {
            self.inner.stop_timer(extension)
        }
        fn notify(&mut self, extension: &str, spec: &NotifySpec) -> Result<(), String> {
            self.inner.notify(extension, spec)
        }
        fn log(&mut self, extension: &str, message: &str) {
            self.inner.log(extension, message)
        }
        fn status(&mut self, extension: &str, text: &str) {
            self.inner.status(extension, text)
        }
        fn ai_model(&mut self) -> VariantMap {
            self.inner.ai_model()
        }
        fn app(
            &mut self,
            extension: &str,
            operation: &str,
            args: &VariantMap,
        ) -> Result<Variant, HostError> {
            self.inner.app(extension, operation, args)
        }
        fn app_changed(&mut self, extension: &str) {
            self.inner.app_changed(extension)
        }
    }

    let files = [
        (
            "Łatwa.md",
            "---\ntags: [review]\nsr-due: 2026-12-30\nsr-interval: 30\nsr-ease: 300\n---\nŁatwa\n",
        ),
        (
            "Nowa.md",
            "#review\n\n[[Łatwa]], [[Łatwa|ta]] i ![[Łatwa#Wstęp]]\n",
        ),
        ("Ala.md", "#review\n\nBez linków\n"),
        ("Spis.md", "[[Nowa]] [[Nowa]] `[[Ala]]`\n"),
        ("Żółć/Śniadanie.md", "Poranny opis z linkiem do [[Nowa]]\n"),
        ("Zwykła.md", "Notatka bez żadnych linków ani tagów.\n"),
    ];
    let fs = MemFs::new();
    assert!(fs.mkdir_p(ROOT));
    for &(path, text) in &files {
        assert!(fs.write_file(&format!("{ROOT}/{path}"), text.as_bytes(), None));
    }
    let mut vault = Vault::new(ROOT, STATE, Arc::new(fs), Arc::new(FixedClock));
    vault.open().expect("open mem vault");
    let cfg = dialect_config(vault.config());
    let mut index = VaultIndex::new(cfg);
    for f in vault.files() {
        let text = if brulion_index::reads_text(&f.path) {
            vault.read_text(&f.path).unwrap_or_default()
        } else {
            String::new()
        };
        index.update(&f.path, &text);
    }
    vault.take_events();

    let inner = NotebookHost::new(
        Rc::new(RefCell::new(vault)),
        Rc::new(RefCell::new(index)),
        HostOptions {
            now: Some(Rc::new(now)),
            language: "pl".into(),
            ui_language: "pl".into(),
            update_index: true,
            ..HostOptions::default()
        },
    );
    let counting = Rc::new(RefCell::new(CountingHost {
        inner,
        read_calls: Vec::new(),
        links_calls: 0,
    }));
    let host_dyn: Rc<RefCell<dyn Host>> = counting.clone();
    let engine = WasmEngine::new();
    engine
        .start(host_dyn, WasmLimits::default())
        .expect("start wasm engine");
    let plugin = WasmPlugin::new(ID, fiszki_wasm_bytes().to_vec())
        .named("Fiszki")
        .permissions(["write"]);
    assert!(engine.load(&plugin).ok());

    let listed = engine.run_command(
        ID,
        "notes",
        &params([
            ("page", vtext("")),
            ("selection", vtext("")),
            ("args", Variant::Map(params([("due", Variant::Bool(true))]))),
        ]),
    );
    assert!(listed.ok(), "{}", listed.error);
    let order: Vec<String> = listed
        .value
        .get("notes")
        .to_list()
        .iter()
        .map(|n| t(n, "page"))
        .collect();
    assert_eq!(order, ["Nowa", "Ala"], "linked new note must rank first");

    let reads = counting.borrow().read_calls.clone();
    assert!(
        counting.borrow().links_calls >= 1,
        "fiszki PageRank must call brulion.links at least once"
    );
    for non_review in ["Spis.md", "Żółć/Śniadanie.md", "Zwykła.md"] {
        assert!(
            !reads.iter().any(|p| p == non_review),
            "fiszki PageRank must not read non-review note `{non_review}`; reads were: {reads:?}"
        );
    }

    // Starting ease of `Nowa.md` still matches the 3 links to `Łatwa.md` (ease 300 -> 265).
    let reviewed = engine.run_command(
        ID,
        "review-note",
        &params([
            ("page", vtext("")),
            ("selection", vtext("")),
            (
                "args",
                Variant::Map(params([("page", vtext("Nowa")), ("grade", vtext("good"))])),
            ),
        ]),
    );
    assert!(reviewed.ok(), "{}", reviewed.error);
    assert_eq!(reviewed.value.get("after").get("ease").to_f64(), 265.0);
}

// ---- Revision caching & scale ------------------------------------------------------------------

#[test]
fn revision_caching_and_many_cards() {
    // 20 pages x 25 cards = 500 cards (mix of new & SM-2) within default WasmLimits.
    let mut owned: Vec<(String, String)> = Vec::new();
    for p in 0..20 {
        let mut note = format!("#fiszki/talia{p}\n\n");
        for i in 0..25 {
            if i % 3 == 0 {
                note.push_str(&format!(
                    "pytanie {p} {i}::odpowiedź <!--SR:!2026-11-{},4,250-->\n",
                    10 + i % 15
                ));
            } else {
                note.push_str(&format!("pytanie {p} {i}::odpowiedź\n"));
            }
        }
        owned.push((format!("Talie/{p}.md"), note));
    }
    owned.push(("Inna.md".into(), "# Notatka\n\nZwykły tekst.\n".into()));
    let refs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let c = open(&refs);

    let first = c.cmd("count");
    assert_eq!(first.get("total").to_i64(), 500);
    assert!(first.get("due").to_i64() > 0);
    assert_eq!(first.get("new").to_i64(), 20);

    // Views render and parse cleanly at scale
    let decks_view = c.render0("decks");
    assert!(!parse_view(&decks_view.to_map()).is_empty());
    let review_view = c.render0("review");
    assert!(!parse_view(&review_view.to_map()).is_empty());

    // Editing an unrelated note bumps notebook revision; page_cache avoids re-parsing all 20 decks.
    c.write("Inna.md", "# Notatka\n\nZmieniona treść.\n");
    let after_unrelated = c.cmd("count");
    assert_eq!(after_unrelated.get("total").to_i64(), 500);
    assert_eq!(
        after_unrelated.get("due").to_i64(),
        first.get("due").to_i64()
    );

    // Editing a deck page invalidates only that page's cache entry and updates counts.
    let mut edited = owned[0].1.clone();
    edited.push_str("dodatkowe pytanie::dodatkowa odpowiedź\n");
    c.write("Talie/0.md", &edited);
    let after_deck_edit = c.cmd("count");
    assert_eq!(after_deck_edit.get("total").to_i64(), 501);
}

#[test]
fn hiszpanski_note_inline_code_math_html_comments_and_nested_decks() {
    let note = concat!(
        "---\n",
        "tags: [fiszki/hiszpański]\n",
        "---\n",
        "# Hiszpański\n\n",
        "Słówka na pierwszy tydzień. Każdy wiersz z `::` to fiszka — otwórz **Fiszki** na pasku bocznym, żeby się ich uczyć. Wiersz `:::` działa w obie strony, a pytanie z wierszem `?` i odpowiedzią pod nim to fiszka z kilku wierszy.\n\n",
        "Tekst <!-- ukryte::komentarz --> oraz $f :: A \\to B$ i $x == y$ nie tworzą fiszek.\n\n",
        "$$\n",
        "g :: X \\to Y\n",
        "?\n",
        "nie jest fiszką\n",
        "$$\n\n",
        "## Zwierzęta\n",
        "el perro::pies <!--SR:!2026-11-20,4,250-->\n",
        "el gato::kot <!--SR:!2026-11-21,6,260-->\n",
        "la tortuga:::żółw\n",
        "el caballo::koń\n\n",
        "## Zwroty\n",
        "¿Cómo estás?\n",
        "?\n",
        "Jak się masz? — odpowiedz: *Estoy bien, gracias.*\n\n",
        "Hiszpańskie ==ser== to „być” na stałe, a ==estar== — „być” chwilowo.\n\n",
        "## Liczby\n",
        "#fiszki/hiszpański/liczby\n\n",
        "uno::jeden\n",
        "dos::dwa\n",
        "tres::trzy\n",
    );
    let c = open(&[("Nauka/Hiszpański.md", note)]);

    // Total counts on fixed test clock 2026-11-20: 11 cards (1 due, 9 new, 1 tomorrow).
    let root = c.command("count", &params([("deck", vtext("tag:fiszki"))]));
    assert_eq!(root.get("total").to_i64(), 11);
    assert_eq!(root.get("due").to_i64(), 1);
    assert_eq!(root.get("new").to_i64(), 9);

    let es = c.command("count", &params([("deck", vtext("tag:fiszki/hiszpański"))]));
    assert_eq!(es.get("total").to_i64(), 11);
    assert_eq!(es.get("due").to_i64(), 1);
    assert_eq!(es.get("new").to_i64(), 9);

    let nums = c.command(
        "count",
        &params([("deck", vtext("tag:fiszki/hiszpański/liczby"))]),
    );
    assert_eq!(nums.get("total").to_i64(), 3);
    assert_eq!(nums.get("due").to_i64(), 0);
    assert_eq!(nums.get("new").to_i64(), 3);

    // Multiline card under `## Zwroty` has clean question without heading leak.
    let listed = c.short_cards(&VariantMap::new());
    assert_eq!(listed.len(), 11);
    assert!(
        listed.contains(
            &"multiline 1/1 ¿Cómo estás? → Jak się masz? — odpowiedz: *Estoy bien, gracias.*"
                .to_string()
        )
    );
}

// ---- Picture occlusion cards & the recall fork's tracked_files.json ---------------------------

const SERCE: &str = "#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 2 50 50 10 10;;Lewa komora;;pompuje%%\r\n%%occlusion 1 10 10 20 10;;Aorta%%\r\n\r\nżółw::turtle\r\n";

#[test]
fn picture_occlusion_cards_schedule_one_per_group_and_masks_are_edited_byte_for_byte() {
    let c = open(&[("Anatomia.md", SERCE)]);
    let cards = c.all_cards();
    let occl: Vec<&Variant> = cards
        .iter()
        .filter(|x| t(x, "kind") == "occlusion")
        .collect();
    assert_eq!(
        occl.len(),
        2,
        "{:?}",
        cards.iter().map(short_of).collect::<Vec<_>>()
    );
    assert_eq!(
        t(occl[0], "question"),
        "Serce — budowa\n\n![[Serce.png]]\n\n*Obszar 1*"
    );
    assert_eq!(t(occl[0], "answer"), "Aorta");
    assert_eq!(
        t(occl[1], "question"),
        "Serce — budowa\n\n![[Serce.png]]\n\n*Obszar 2* (pompuje)"
    );
    let o = occl[1].get("occlusion");
    assert_eq!(t(&o, "image"), "Serce.png");
    assert_eq!(o.get("imageLine").to_i64(), 3);
    assert_eq!(o.get("group").to_i64(), 2);
    assert_eq!(o.get("masks").to_list().len(), 2);
    assert_eq!(at(&o.get("masks").to_list(), 0).get("x").to_i64(), 5000);

    // Grading group 2 (the second segment) writes the comment on the paragraph's last line.
    let r = c.command(
        "grade",
        &params([("id", occl[1].get("id")), ("grade", vtext("good"))]),
    );
    assert!(t(&r, "error").is_empty(), "{}", t(&r, "message"));
    let after = c.on_disk("Anatomia.md");
    let comment_line = after
        .split("\r\n")
        .find(|l| {
            l.starts_with("%%occlusion 1 10 10 20 10;;Aorta%% <!--SR:!2000-01-01,1,250!fsrs,")
        })
        .unwrap_or_else(|| panic!("{after}"));
    assert!(comment_line.ends_with("-->"));
    assert!(after.starts_with("#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 2 50 50 10 10;;Lewa komora;;pompuje%%\r\n"));
    assert!(after.ends_with("\r\n\r\nżółw::turtle\r\n"));

    // `occlusion`: masks moved and one added; the comment moves to the new last mask line.
    let masks = Variant::List(vec![
        Variant::Map(params([
            ("group", Variant::Int(2)),
            ("x", Variant::Int(5000)),
            ("y", Variant::Int(5000)),
            ("width", Variant::Int(1000)),
            ("height", Variant::Int(1000)),
            ("label", vtext("Lewa komora")),
            ("hint", vtext("pompuje")),
        ])),
        Variant::Map(params([
            ("group", Variant::Int(1)),
            ("x", Variant::Int(1250)),
            ("y", Variant::Int(1000)),
            ("width", Variant::Int(2000)),
            ("height", Variant::Int(1000)),
            ("label", vtext("Aorta")),
        ])),
    ]);
    let r = c.command(
        "occlusion",
        &params([
            ("page", vtext("Anatomia")),
            ("image", vtext("Serce.png")),
            ("line", Variant::Int(4)),
            ("masks", masks),
        ]),
    );
    assert!(r.get("changed").to_bool(), "{r:?}");
    let edited = c.on_disk("Anatomia.md");
    let expected = after.replace(
        "%%occlusion 1 10 10 20 10;;Aorta%% <!--SR:",
        "%%occlusion 1 12.5 10 20 10;;Aorta%% <!--SR:",
    );
    assert_eq!(edited, expected);
    // A stale line is refused.
    let r = c.command(
        "occlusion",
        &params([
            ("page", vtext("Anatomia")),
            ("image", vtext("Serce.png")),
            ("line", Variant::Int(2)),
            ("masks", Variant::List(Vec::new())),
        ]),
    );
    assert_eq!(t(&r, "error"), "stale");
    assert_eq!(c.on_disk("Anatomia.md"), expected);
}

const TRACKED: &str = r##"{
  "items": [
    {"nextReview": 1798617600000, "ID": 7, "fileIndex": 0, "itemType": "card", "deckName": "fiszki", "timesReviewed": 4, "timesCorrect": 4, "errorStreak": 0,
     "data": {"dueAt": "2026-12-30T08:00:00.000Z", "stability": 20.5, "difficulty": 4.1, "state": 2, "scheduledDays": 20, "learningStep": 0, "reps": 4, "lapses": 0, "lastReviewAt": "2026-11-19T08:00:00.000Z", "własne": [1.50, "ą"]}}
  ],
  "trackedFiles": [{"path": "Hiszpański — słówka.md", "items": {}, "tags": ["#fiszki"], "cardItems": [{"lineNo": 2, "cardTextHash": "000000", "itemIds": [7]}]}],
  "mtime": 0
}"##;

#[test]
fn the_recall_forks_tracked_files_given_as_an_option_schedule_and_update_a_card() {
    let c = open(&[(
        "Hiszpański — słówka.md",
        "#fiszki\n\nel perro::pies\nel gato::kot\n",
    )]);
    let opts = params([("trackedFiles", vtext(TRACKED))]);
    let cards = c.cards(&opts);
    let perro = cards
        .iter()
        .find(|x| t(x, "question") == "el perro")
        .unwrap()
        .clone();
    let m = perro.get("memory");
    assert_eq!(t(&m, "state"), "review", "{m:?}");
    check_close(m.get("stability").to_f64(), 20.5, 1e-6, "stability");
    let gato = cards
        .iter()
        .find(|x| t(x, "question") == "el gato")
        .unwrap();
    assert_eq!(t(&gato.get("memory"), "state"), "new");
    // Without the option the card is new.
    let plain = c.card_where("el perro");
    assert_eq!(t(&plain.get("memory"), "state"), "new");

    let mut args = opts.clone();
    args.insert("id".into(), perro.get("id"));
    args.insert("grade".into(), vtext("good"));
    let r = c.command("grade", &args);
    let updated = t(&r, "trackedFiles");
    assert!(
        updated.contains("\"timesReviewed\": 5, \"timesCorrect\": 5, \"errorStreak\": 0"),
        "{updated}"
    );
    assert!(updated.contains("\"reps\": 5"));
    assert!(updated.contains("\"własne\": [1.50, \"ą\"]"));
    assert!(!updated.contains("\"nextReview\": 1798617600000"));
    assert!(updated.ends_with("\"mtime\": 0\n}"));
    // A malformed store is ignored.
    let broken = params([("trackedFiles", vtext("{\"items\": ["))]);
    let r = c.command("grade", &{
        let mut a = broken.clone();
        a.insert("id".into(), c.card_where("el gato").get("id"));
        a.insert("grade".into(), vtext("good"));
        a
    });
    assert!(t(&r, "trackedFiles").is_empty());
}

#[test]
fn wave_a_due_returns_decks_previews_images_uncapped_and_tracked_overlay() {
    let c = open(&[
        (
            "Nauka/Słówka.md",
            "#fiszki/polski\n\nżółć::diacritics\nłąka::meadow\nćma::moth\n",
        ),
        (
            "Obrazy/Atlas.md",
            "---\ntags: [fiszki]\n---\n![[Płuca — przekrój.png]]\n```\n![[W_kodzie.png]]\n```\n<!--\n![[W_komentarzu.png]]\n-->\n",
        ),
        (
            "Fiszki/Powtórki 2026-11.md",
            "Powtórki fiszek: 2026-11.\n\n- 2026-11-20 09:00 dobrze · nowa · pierwsza <!--a1-->\n- 2026-11-20 09:15 łatwe · powtórka · druga <!--a2-->\n",
        ),
    ]);

    // Capped default (newPerDay=2, 1 new already logged today -> 1 new card returned).
    let capped = c.command(
        "due",
        &params([("newPerDay", Variant::Int(2)), ("language", vtext("en"))]),
    );
    assert!(t(&capped, "error").is_empty(), "{capped:?}");
    assert!(!capped.get("uncapped").to_bool());
    assert_eq!(capped.get("reviewedToday").to_i64(), 2);
    assert_eq!(capped.get("dueCount").to_i64(), 1);
    assert_eq!(capped.get("cards").to_list().len(), 1);

    // Uncapped returns all 3 new cards with intervalPreviews in requested language.
    let uncapped_en = c.command(
        "due",
        &params([
            ("newPerDay", Variant::Int(2)),
            ("uncapped", Variant::Bool(true)),
            ("language", vtext("en")),
        ]),
    );
    assert!(uncapped_en.get("uncapped").to_bool());
    assert_eq!(uncapped_en.get("dueCount").to_i64(), 3);
    let cards_en = uncapped_en.get("cards").to_list();
    assert_eq!(cards_en.len(), 3);
    let zolc = cards_en
        .iter()
        .find(|x| t(x, "question") == "żółć")
        .expect("Polish card present");
    let p_days = zolc.get("intervalPreviews").to_list();
    let p_mins = zolc.get("intervalPreviewsMinutes").to_list();
    let p_text_en = zolc.get("intervalPreviewsText").to_list();
    assert_eq!(p_days.len(), 4);
    assert_eq!(p_mins.len(), 4);
    assert_eq!(p_text_en.len(), 4);
    assert_eq!(p_days[0].to_i64(), 0);
    assert!(p_mins[0].to_i64() >= 1);
    assert!(p_days[3].to_i64() >= 1);
    assert!(p_text_en[3].to_qstring().contains("day"), "{p_text_en:?}");

    // Language switch on intervalPreviewsText (pl / de).
    let due_pl = c.command(
        "due",
        &params([("allNew", Variant::Bool(true)), ("language", vtext("pl"))]),
    );
    let p_text_pl = at(&due_pl.get("cards").to_list(), 0)
        .get("intervalPreviewsText")
        .to_list();
    assert!(
        p_text_pl[3].to_qstring().contains("dn") || p_text_pl[3].to_qstring().contains("dzień"),
        "{p_text_pl:?}"
    );
    let due_de = c.command(
        "due",
        &params([("allNew", Variant::Bool(true)), ("language", vtext("de"))]),
    );
    let p_text_de = at(&due_de.get("cards").to_list(), 0)
        .get("intervalPreviewsText")
        .to_list();
    assert!(p_text_de[3].to_qstring().contains("Tg."), "{p_text_de:?}");

    // Hierarchical decks.
    let decks = uncapped_en.get("decks").to_list();
    assert!(
        decks
            .iter()
            .any(|d| t(d, "deck") == "tag:fiszki" && d.get("depth").to_i64() == 0),
        "{decks:?}"
    );
    assert!(
        decks.iter().any(|d| t(d, "deck") == "tag:fiszki/polski"
            && d.get("depth").to_i64() == 1
            && d.get("new").to_i64() == 3),
        "{decks:?}"
    );

    // occlusionImages collects unmasked deck-note picture and skips fenced/commented images.
    let imgs = uncapped_en.get("occlusionImages").to_list();
    assert_eq!(imgs.len(), 1, "{imgs:?}");
    let img0 = &imgs[0];
    assert_eq!(t(img0, "image"), "Płuca — przekrój.png");
    assert_eq!(img0.get("imageLine").to_i64(), 3);
    assert!(img0.get("masks").to_list().is_empty());

    // trackedFiles overlay promotes matching card to review state inside `due`.
    let tracked_json = r##"{
      "items": [
        {"nextReview": 1700000000000, "ID": 9, "fileIndex": 0, "itemType": "card", "deckName": "fiszki", "timesReviewed": 3, "timesCorrect": 3, "errorStreak": 0,
         "data": {"dueAt": "2026-11-19T08:00:00.000Z", "stability": 12.0, "difficulty": 5.0, "state": 2, "scheduledDays": 12, "learningStep": 0, "reps": 3, "lapses": 0, "lastReviewAt": "2026-11-07T08:00:00.000Z"}}
      ],
      "trackedFiles": [{"path": "Nauka/Słówka.md", "items": {}, "tags": ["#fiszki/polski"], "cardItems": [{"lineNo": 2, "cardTextHash": "000000", "itemIds": [9]}]}],
      "mtime": 0
    }"##;
    let due_tracked = c.command("due", &params([("trackedFiles", vtext(tracked_json))]));
    let zolc_tracked = due_tracked
        .get("cards")
        .to_list()
        .into_iter()
        .find(|x| t(x, "question") == "żółć")
        .expect("tracked card present");
    assert_eq!(t(&zolc_tracked.get("memory"), "state"), "review");
}

#[test]
fn wave_a_grade_and_undo_round_trip_restores_notes_logs_logseq_and_tracked_files() {
    // 1. LF + CRLF Polish note with sibling reversed card + existing monthly log page.
    let lf_note = "#fiszki\n\nżółw:::turtle\nćma::moth\n";
    let crlf_note = "#fiszki\r\n\r\nłąka::meadow\r\n";
    let log_page =
        "Powtórki fiszek: 2026-11.\n\n- 2026-11-19 08:00 dobrze · nowa · stara <!--00000000-->\n";
    let c = open(&[
        ("LF.md", lf_note),
        ("CRLF.md", crlf_note),
        ("Fiszki/Powtórki 2026-11.md", log_page),
    ]);

    // Grade one sibling of `żółw:::turtle` (LF).
    let zolw = c
        .all_cards()
        .into_iter()
        .find(|x| t(x, "question") == "żółw" && x.get("sibling").to_i64() == 1)
        .unwrap();
    let g1 = c.command(
        "grade",
        &params([
            ("id", zolw.get("id")),
            ("grade", vtext("easy")),
            ("allNew", Variant::Bool(true)),
        ]),
    );
    assert!(t(&g1, "error").is_empty(), "{g1:?}");
    assert!(g1.get("nextIntervalDays").to_i64() >= 1);
    // 4 cards total (żółw:::turtle = 2 siblings, ćma::moth, łąka::meadow); 1 graded -> 3 left.
    assert_eq!(g1.get("remaining").to_i64(), 3);
    assert_ne!(c.on_disk("LF.md"), lf_note);
    assert_ne!(c.on_disk("Fiszki/Powtórki 2026-11.md"), log_page);
    let u1 = c.command("undo", &params([("steps", g1.get("steps"))]));
    assert!(u1.get("undone").to_bool(), "{u1:?}");
    assert_eq!(c.on_disk("LF.md"), lf_note);
    assert_eq!(c.on_disk("Fiszki/Powtórki 2026-11.md"), log_page);

    // Grade CRLF note and undo back byte-for-byte.
    let laka = c.card_where("łąka");
    let g2 = c.command(
        "grade",
        &params([("id", laka.get("id")), ("grade", vtext("good"))]),
    );
    assert!(t(&g2, "error").is_empty(), "{g2:?}");
    assert_eq!(g2.get("nextIntervalDays").to_i64(), 0);
    assert!(g2.get("nextIntervalMinutes").to_i64() >= 1);
    assert_ne!(c.on_disk("CRLF.md"), crlf_note);
    let u2 = c.command("undo", &params([("steps", g2.get("steps"))]));
    assert!(u2.get("undone").to_bool(), "{u2:?}");
    assert_eq!(c.on_disk("CRLF.md"), crlf_note);
    assert_eq!(c.on_disk("Fiszki/Powtórki 2026-11.md"), log_page);

    // 2. Logseq #card block round-trip.
    let logseq_note = "- Pytanie o gżegżółkę #card\n  - Odpowiedź z ąę\n";
    let c_ls = open(&[
        ("Logseq.md", logseq_note),
        ("Fiszki/Powtórki 2026-11.md", log_page),
    ]);
    let ls_card = c_ls
        .all_cards()
        .into_iter()
        .find(|x| t(x, "kind") == "logseq")
        .expect("logseq card");
    let g_ls = c_ls.command(
        "grade",
        &params([("id", ls_card.get("id")), ("grade", vtext("good"))]),
    );
    assert!(t(&g_ls, "error").is_empty(), "{g_ls:?}");
    assert!(c_ls.on_disk("Logseq.md").contains("card-repeats::"));
    let u_ls = c_ls.command("undo", &params([("steps", g_ls.get("steps"))]));
    assert!(u_ls.get("undone").to_bool(), "{u_ls:?}");
    assert!(
        !c_ls.on_disk("Logseq.md").contains("card-repeats:: 1"),
        "{}",
        c_ls.on_disk("Logseq.md")
    );
    assert_eq!(c_ls.on_disk("Fiszki/Powtórki 2026-11.md"), log_page);

    // 3. trackedFiles round-trip via grade -> undo.
    let c_tr = open(&[
        (
            "Hiszpański — słówka.md",
            "#fiszki\n\nel perro::pies\nel gato::kot\n",
        ),
        ("Fiszki/Powtórki 2026-11.md", log_page),
    ]);
    let perro = c_tr
        .cards(&params([("trackedFiles", vtext(TRACKED))]))
        .into_iter()
        .find(|x| t(x, "question") == "el perro")
        .unwrap();
    let g_tr = c_tr.command(
        "grade",
        &params([
            ("id", perro.get("id")),
            ("grade", vtext("good")),
            ("trackedFiles", vtext(TRACKED)),
        ]),
    );
    assert!(!t(&g_tr, "trackedFiles").is_empty());
    let u_tr = c_tr.command("undo", &params([("steps", g_tr.get("steps"))]));
    assert!(u_tr.get("undone").to_bool(), "{u_tr:?}");
    assert_eq!(t(&u_tr, "trackedFiles"), TRACKED);
    assert_eq!(
        c_tr.on_disk("Hiszpański — słówka.md"),
        "#fiszki\n\nel perro::pies\nel gato::kot\n"
    );

    // 4. Reject malformed, traversal, and .mdenc undo payloads without modifying files.
    for bad in [
        vtext("not-an-array"),
        Variant::List(vec![Variant::Map(params([
            ("kind", vtext("write")),
            ("ref", vtext("../escape.md")),
            ("text", vtext("x")),
        ]))]),
        Variant::List(vec![Variant::Map(params([
            ("kind", vtext("write")),
            ("ref", vtext("tajne.mdenc")),
            ("text", vtext("x")),
        ]))]),
    ] {
        let res = c.command("undo", &params([("steps", bad)]));
        assert!(!res.get("undone").to_bool(), "{res:?}");
        assert_eq!(t(&res, "error"), "bad_argument", "{res:?}");
    }
    assert_eq!(c.on_disk("LF.md"), lf_note);
    assert_eq!(c.on_disk("CRLF.md"), crlf_note);
}

#[test]
fn wave_a_stats_includes_4_grade_daily_reviews_streak_and_retention_30d_pct() {
    let c = open(&[
        ("Deck.md", "#fiszki\n\nżółw::turtle\n"),
        (
            "Fiszki/Powtórki 2026-11.md",
            "Powtórki fiszek: 2026-11.\n\n\
             - 2026-11-18 10:00 dobrze · nowa · a <!--1-->\n\
             - 2026-11-19 10:00 trudne · powtórka · b <!--2-->\n\
             - 2026-11-19 10:05 łatwe · powtórka · c <!--3-->\n\
             - 2026-11-20 08:00 znowu · powtórka · d <!--4-->\n\
             - 2026-11-20 08:05 trudne · nauka · e <!--5-->\n\
             - 2026-11-20 08:10 dobrze · powtórka · f <!--6-->\n\
             - 2026-11-20 08:15 łatwe · nowa · g <!--7-->\n",
        ),
    ]);
    let s = c.cmd("stats");
    assert_eq!(s.get("perDay").to_list().len(), 30);
    assert_eq!(s.get("forecast").to_list().len(), 30);
    assert_eq!(s.get("reviewedToday").to_i64(), 4);
    assert_eq!(s.get("totalReviews30d").to_i64(), 7);
    assert_eq!(s.get("reviews").to_i64(), 7);
    assert_eq!(s.get("streakDays").to_i64(), 3);
    // Passed = 6 / 7 -> 85.7%
    check_close(
        s.get("retention30dPct").to_f64(),
        85.7,
        1e-6,
        "retention30dPct",
    );
    // state==2 reviews: 4 total (b, c, d, f), 3 recalled -> 0.75
    check_close(s.get("retention").to_f64(), 0.75, 1e-6, "retention");

    let daily = s.get("dailyReviews").to_list();
    assert_eq!(daily.len(), 14);
    let today = &daily[13];
    assert_eq!(t(today, "date"), "2026-11-20");
    assert_eq!(today.get("again").to_i64(), 1);
    assert_eq!(today.get("hard").to_i64(), 1);
    assert_eq!(today.get("good").to_i64(), 1);
    assert_eq!(today.get("easy").to_i64(), 1);
    let yesterday = &daily[12];
    assert_eq!(t(yesterday, "date"), "2026-11-19");
    assert_eq!(yesterday.get("again").to_i64(), 0);
    assert_eq!(yesterday.get("hard").to_i64(), 1);
    assert_eq!(yesterday.get("good").to_i64(), 0);
    assert_eq!(yesterday.get("easy").to_i64(), 1);
}

#[test]
fn wave_a_occlusion_supports_0based_image_line_and_rejects_conflicts() {
    let note = "\u{feff}#fiszki\r\n\r\nSerce\r\n![[Serce.png]]\r\n";
    let c = open(&[("Anatomia.md", note)]);

    let masks = Variant::List(vec![Variant::Map(params([
        ("group", Variant::Int(1)),
        ("x", Variant::Int(1250)),
        ("y", Variant::Int(2500)),
        ("width", Variant::Int(3000)),
        ("height", Variant::Int(1500)),
        ("label", vtext("Żółć")),
        ("hint", vtext("wątroba")),
    ]))]);

    // Save using 0-based `imageLine: 3`.
    let r = c.command(
        "occlusion",
        &params([
            ("page", vtext("Anatomia")),
            ("image", vtext("Serce.png")),
            ("imageLine", Variant::Int(3)),
            ("masks", masks.clone()),
        ]),
    );
    assert!(t(&r, "error").is_empty(), "{r:?}");
    assert!(r.get("changed").to_bool());
    assert_eq!(r.get("imageLine").to_i64(), 3);
    assert_eq!(r.get("line").to_i64(), 4);
    let expected = "\u{feff}#fiszki\r\n\r\nSerce\r\n![[Serce.png]]\r\n%%occlusion 1 12.5 25 30 15;;Żółć;;wątroba%%\r\n";
    assert_eq!(c.on_disk("Anatomia.md"), expected);

    // Agreeing pair (`line: 4`, `imageLine: 3`) succeeds with `changed: false`.
    let r_same = c.command(
        "occlusion",
        &params([
            ("page", vtext("Anatomia")),
            ("image", vtext("Serce.png")),
            ("line", Variant::Int(4)),
            ("imageLine", Variant::Int(3)),
            ("masks", masks.clone()),
        ]),
    );
    assert!(t(&r_same, "error").is_empty(), "{r_same:?}");
    assert!(!r_same.get("changed").to_bool());

    // Conflicting pair (`line: 4`, `imageLine: 4`) is rejected explicitly.
    let r_conflict = c.command(
        "occlusion",
        &params([
            ("page", vtext("Anatomia")),
            ("image", vtext("Serce.png")),
            ("line", Variant::Int(4)),
            ("imageLine", Variant::Int(4)),
            ("masks", masks),
        ]),
    );
    assert_eq!(t(&r_conflict, "error"), "bad_argument", "{r_conflict:?}");
    assert_eq!(c.on_disk("Anatomia.md"), expected);
}
