//! The built-in flashcards extension (`src/core/extensions/builtin/fiszki.luau`, docs/SYNTAX.md
//! "Flashcards") on a real notebook (`tst_extensions_flashcards.cpp`): a vault, its index and the
//! `NotebookHost` writing to the (in-memory) disk.
//!
//! * FSRS-6 against the reference implementations' vectors (py-fsrs 6.3.3, ts-fsrs, fsrs-rs): the
//!   review sequence's intervals and every step's stability and difficulty, the memory state after
//!   a lapse and same-day reviews, the first review of each grade, learning and relearning steps,
//!   retrievability, the SM-2 conversion, the fuzz's ranges and its seeded generator;
//! * every card format of the Obsidian Spaced Repetition plugin and of Logseq, with Polish text,
//!   decks by tag line / frontmatter / the card's own tag, and malformed input;
//! * the state read and written back with every other byte kept (CRLF, a BOM, no final line
//!   break, a block id, a comment on its own line, a code fence at the end), Logseq's properties in
//!   one write, the review log and the undo of both;
//! * the queue: learning steps due, reviews due, the day's new-card limit counted from the log,
//!   studying ahead and more new cards; the decks, review and statistics views' nodes, the review
//!   session (reveal, grade, undo) through the view's actions;
//! * whole-note reviews (the plugin's #review notes): its `osrSchedule` ported with its own tests,
//!   the state read and written in the frontmatter, the queue, the review view's session with undo;
//! * 5000 cards counted and drawn within the time limit, and again after another note changed.

// The rows of the tables are `Vec`s: their element types come from the annotation.
#![allow(clippy::useless_vec, clippy::type_complexity)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use brulion_extensions::{CallResult, Variant, VariantExt, VariantMap, vtext};
use brulion_vault::config::{FlashcardsConfig, flashcards_settings};
use common::nb::Nb;
use common::{approx, params};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

const ID: &str = "fiszki";

fn now() -> DateTime {
    date(2026, 11, 20).at(18, 30, 0, 0)
}

/// The time limit's bound of work (the C++'s `Limits{}.timeoutMs * BRULION_TEST_SLOWDOWN`) on a
/// wall clock: five times.
const WORK_MS: u128 = 5 * 2000;

/// "2026-11-20 18:30" local → the UTC text the extension writes (`brulion.toUtc`).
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

/// A card of the `list` command as the tests compare it: "kind sibling/siblings question → answer".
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
    nb: Nb,
}

fn open(files: &[(&str, &str)]) -> Cards {
    open_in(files, "pl")
}

fn open_in(files: &[(&str, &str)], language: &str) -> Cards {
    Cards {
        nb: Nb::open_builtin(files, ID, language, now()),
    }
}

impl Cards {
    fn on_disk(&self, path: &str) -> String {
        self.nb.on_disk(path)
    }

    fn write(&self, path: &str, content: &str) {
        self.nb.write_outside(path, content);
    }

    fn call(&self, name: &str, args: &VariantMap) -> CallResult {
        self.nb.command(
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
        if !r.ok() {
            eprintln!("{name}: {}", r.error);
        }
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

    fn render(&self, view: &str, params: &VariantMap) -> Variant {
        let r = self.nb.engine.render(ID, view, params);
        if !r.ok() {
            eprintln!("{view}: {}", r.error);
        }
        Variant::Map(r.value.to_map())
    }

    fn render0(&self, view: &str) -> Variant {
        self.render(view, &VariantMap::new())
    }

    fn act(&self, action: &str, args: &VariantMap) -> CallResult {
        self.nb.engine.act(ID, "review", action, args)
    }

    fn act2(&self, action: &str, args: &VariantMap) -> CallResult {
        self.nb.engine.act(ID, "notes", action, args)
    }
}

/// Every node of a view, depth first.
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

/// The deck entries of the decks view: "label|deck" of every `open` node of the review view.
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

fn check_close(a: f64, b: f64, tolerance: f64, what: &str) {
    assert!((a - b).abs() < tolerance, "{what}: {a} vs {b}");
}

// ---- FSRS-6 -------------------------------------------------------------------------------

// py-fsrs test_review_card / test_custom_scheduler_args, ts-fsrs FSRS-6 ivl_history: fuzz off,
// steps (1 min, 10 min) / (10 min), each review at the due of the one before.
#[test]
fn review_sequence() {
    let c = open(&[]);
    let grades = [3, 3, 3, 3, 3, 3, 1, 1, 3, 3, 3, 3, 3];
    let s = c.steps0(&grades);
    assert_eq!(s.len(), grades.len());
    let intervals: Vec<i64> = s.iter().map(|v| v.get("interval").to_i64()).collect();
    assert_eq!(
        intervals,
        vec![0, 2, 11, 46, 163, 498, 0, 0, 2, 4, 7, 12, 21]
    );
    // Each step's stability and difficulty as py-fsrs computes them (its port, f64).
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
            &format!("stability {i}"),
        );
        check_close(
            m.get("difficulty").to_f64(),
            sd[i].1,
            1e-6,
            &format!("difficulty {i}"),
        );
        assert_eq!(t(m, "state"), states[i], "{i}");
    }
    assert_eq!(s[0].get("minutes").to_i64(), 10); // the second learning step
    assert_eq!(s[6].get("minutes").to_i64(), 10); // relearning
    assert_eq!(s[6].get("lapses").to_i64(), 1);
    assert_eq!(s.last().unwrap().get("reps").to_i64(), 13);
}

// py-fsrs test_memo_state, ts-fsrs memory state[short-term], fsrs-rs test_memory_state: Again,
// then Good at day offsets 0, 1, 3, 8, 21 (the same-day formula of FSRS-6 included).
#[test]
fn memory_state() {
    let c = open(&[]);
    let s = c.steps(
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
    assert_eq!(s.len(), 6);
    let last = s.last().unwrap();
    check_close(last.get("stability").to_f64(), 53.62691, 1e-4, "stability");
    check_close(
        last.get("difficulty").to_f64(),
        6.3574867,
        1e-4,
        "difficulty",
    );
    // The steps between: 0.212 / 6.4133 after Again, 0.2466891878 after the same-day Good.
    check_close(s[0].get("stability").to_f64(), 0.212, 1e-9, "s0");
    check_close(s[1].get("stability").to_f64(), 0.2466891878, 1e-8, "s1");
    check_close(s[2].get("stability").to_f64(), 2.0214772516, 1e-8, "s2");
    check_close(s[3].get("stability").to_f64(), 7.8636988410, 1e-8, "s3");
    check_close(s[4].get("stability").to_f64(), 21.9177131532, 1e-8, "s4");
}

// The first review of a new card with each grade (ts-fsrs "first repeat", fsrs-rs next_states):
// S0 = w[g-1], D0 clamped, Again 1 min, Hard 6 min (the middle of 1 and 10, as ts-fsrs rounds
// it), Good 10 min, Easy straight to review in 8 days; and the retrievability at that due.
#[test]
fn first_review() {
    let rows = [
        ("again", 1, 0.212, 6.4133, "learning", 1),
        ("hard", 2, 1.2931, 5.11217071, "learning", 6),
        ("good", 3, 2.3065, 2.11810397, "learning", 10),
        ("easy", 4, 8.2956, 1.0, "review", 8 * 1440),
    ];
    let c = open(&[]);
    for (name, grade, stability, difficulty, state, minutes) in rows {
        let m = at(&c.steps0(&[grade]), 0);
        check_close(m.get("stability").to_f64(), stability, 1e-7, name);
        check_close(m.get("difficulty").to_f64(), difficulty, 1e-7, name);
        assert_eq!(t(&m, "state"), state, "{name}");
        assert_eq!(m.get("minutes").to_i64(), minutes, "{name}");
        if grade == 4 {
            // ts-fsrs "get retrievability": 8 days after a first Easy
            check_close(m.get("r").to_f64(), 0.9024733, 1e-6, name);
        }
    }
}

// The notebook's own parameters (fitted to its reviews: "flashcards" "fsrsWeights"), 21 numbers
// as a list or a text; anything else is the defaults.
#[test]
fn own_weights() {
    let list: Vec<Variant> = [
        0.212, 1.2931, 5.5, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
        0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
    ]
    .iter()
    .map(|d| Variant::Double(*d))
    .collect();
    let words: Vec<String> = list.iter().map(|v| v.to_qstring()).collect();
    let mut shorter = list.clone();
    shorter.pop();
    let mut word = list.clone();
    word[3] = vtext("dużo");
    let mut negative = list.clone();
    negative[20] = Variant::Double(-0.1);
    let rows: Vec<(&str, Option<Variant>, f64)> = vec![
        ("a list", Some(Variant::List(list.clone())), 5.5),
        ("a text", Some(vtext(words.join(", "))), 5.5),
        ("none", None, 2.3065),
        ("empty", Some(vtext("")), 2.3065),
        ("twenty", Some(Variant::List(shorter)), 2.3065),
        ("a word", Some(Variant::List(word)), 2.3065),
        ("a decay of no sense", Some(Variant::List(negative)), 2.3065),
    ];
    let c = open(&[]);
    for (name, weights, stability) in rows {
        let mut args = VariantMap::new();
        if let Some(w) = weights {
            args.insert("fsrsWeights".into(), w);
        }
        let m = at(&c.steps(ints(&[3, 3]), &args), 0);
        check_close(m.get("stability").to_f64(), stability, 1e-9, name);
        // Back to the defaults for a call without them.
        check_close(
            at(&c.steps0(&[3]), 0).get("stability").to_f64(),
            2.3065,
            1e-9,
            name,
        );
    }
}

// py-fsrs's step tests: Hard repeats a later step, a lone relearning step's Hard is 1.5 × it,
// Again in review relearns 10 minutes, then Good graduates (at least a day).
#[test]
fn learning_steps() {
    let c = open(&[]);
    // Good (step 1), Hard: the second step again.
    assert_eq!(at(&c.steps0(&[3, 2]), 1).get("minutes").to_i64(), 10);
    // Learning, review, Again: relearning 10 minutes; Hard there: 15; Good: back to review.
    let s = c.steps0(&[3, 3, 1, 2, 3]);
    assert_eq!(t(&s[2], "state"), "relearning");
    assert_eq!(s[2].get("minutes").to_i64(), 10);
    assert_eq!(s[3].get("minutes").to_i64(), 15);
    assert_eq!(t(&s[4], "state"), "review");
    assert!(s[4].get("interval").to_i64() >= 1);
    // Ten Easy grades in a row: the difficulty bottoms out at 1 (py test_repeated_correct_reviews).
    assert!(approx(
        c.steps0(&[4; 10])
            .last()
            .unwrap()
            .get("difficulty")
            .to_f64(),
        1.0
    ));
    // A same-day Hard never lowers the stability (FSRS-6: SInc ≥ 1 from Hard up).
    let same = c.steps(
        ints(&[4, 2]),
        &params([("at", texts(["2026-11-20 08:00", "2026-11-20 09:00"]))]),
    );
    assert!(same[1].get("stability").to_f64() >= same[0].get("stability").to_f64());
    // A lower desired retention, longer intervals; a higher, shorter.
    let interval = |more: VariantMap| at(&c.steps(ints(&[4]), &more), 0).get("interval").to_i64();
    let at90 = interval(VariantMap::new());
    let at80 = interval(params([("retention", Variant::Double(0.8))]));
    let at95 = interval(params([("retention", Variant::Int(95))]));
    assert!(at80 > at90 && at90 > at95, "{at80} {at90} {at95}");
    // Grades in words, both languages; a grade that is none is refused.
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

// fsrs-rs test_memory_from_sm2 (FSRS-6 defaults, retention 0.9): what an SM-2 card stands for.
#[test]
fn sm2_conversion() {
    let rows = [
        ("2.5 × 10 d", 2.5, 10, 10.0, 6.914055235771552),
        ("1.3 × 20 d (clamped)", 1.3, 20, 20.0, 10.0),
        ("2.0 × 15 d", 2.0, 15, 15.0, 8.0856746),
    ];
    let c = open(&[]);
    for (name, ease, interval, stability, difficulty) in rows {
        let m = c.command(
            "schedule",
            &params([(
                "sm2",
                Variant::List(vec![Variant::Double(ease), Variant::Int(interval)]),
            )]),
        );
        check_close(m.get("stability").to_f64(), stability, 1e-4, name);
        check_close(m.get("difficulty").to_f64(), difficulty, 1e-4, name);
    }
}

// The fuzz: py-fsrs's ranges, ts-fsrs 6's generator (FNV-1a + Mulberry32), and a fuzzed
// interval that is the same on every run and stays in its range.
#[test]
fn fuzz() {
    let c = open(&[]);
    let draw = c.command("schedule", &params([("draw", vtext("string-card-1"))]));
    assert_eq!(draw.get("hash").to_i64(), 2086300423);
    check_close(draw.get("draw").to_f64(), 0.643895001616329, 1e-12, "draw");
    for (days, low, high) in [(3, 2, 4), (10, 8, 12), (30, 27, 33), (100, 93, 107)] {
        let r = c.command("schedule", &params([("fuzzRange", Variant::Int(days))]));
        assert_eq!(r.get("low").to_i64(), low, "{days}");
        assert_eq!(r.get("high").to_i64(), high, "{days}");
    }
    // Good, Good, Good with fuzz: the third interval (11 days unfuzzed) within 9 … 13, and the
    // same for the same card; other cards spread over the range.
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
}

// ---- cards in notes -----------------------------------------------------------------------

#[test]
fn parse() {
    let tag = "---\ntags: [fiszki]\n---\n";
    let long = "x".repeat(100000);
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        ("single line", format!("{tag}Stolica Peru::Lima\nStolica Polski :: Warszawa\n"), vec!["basic 1/1 Stolica Peru → Lima".into(), "basic 1/1 Stolica Polski → Warszawa".into()]),
        ("both ways", format!("{tag}żółw:::turtle\n"), vec!["reversed 1/2 żółw → turtle".into(), "reversed 2/2 turtle → żółw".into()]),
        ("a::b:::c is both ways at :::", format!("{tag}a::b:::c\n"), vec!["reversed 1/2 a::b → c".into(), "reversed 2/2 c → a::b".into()]),
        ("multi-line", format!("{tag}Jaka rzeka płynie\nprzez Kraków?\n?\nWisła\nze źródłami w Beskidach\n"), vec!["multiline 1/1 Jaka rzeka płynie\nprzez Kraków? → Wisła\nze źródłami w Beskidach".into()]),
        ("multi-line both ways", format!("{tag}Gęś\n??\ngoose\n"), vec!["multireversed 1/2 Gęś → goose".into(), "multireversed 2/2 goose → Gęś".into()]),
        ("cloze", format!("{tag}Najwyższe są ==Rysy== w ==Tatrach==.\n"), vec!["cloze 1/2 Najwyższe są **[…]** w Tatrach. → Najwyższe są ==Rysy== w Tatrach.".into(), "cloze 2/2 Najwyższe są Rysy w **[…]**. → Najwyższe są Rysy w ==Tatrach==.".into()]),
        ("numbered cloze with a hint", format!("{tag}==1;;Kopernik;;astronom== urodził się w ==2;;Toruniu== (==1;;1473==).\n"), vec!["cloze 1/2 **[astronom]** urodził się w Toruniu (**[…]**). → ==Kopernik== urodził się w Toruniu (==1473==).".into(), "cloze 2/2 Kopernik urodził się w **[…]** (1473). → Kopernik urodził się w ==Toruniu== (1473).".into()]),
        ("Anki cloze", format!("{tag}Słowo {{{{c1::żółw::zwierzę}}}} i {{{{c2::jeż}}}}.\n"), vec!["cloze 1/2 Słowo **[zwierzę]** i jeż. → Słowo ==żółw== i jeż.".into(), "cloze 2/2 Słowo żółw i **[…]**. → Słowo żółw i ==jeż==.".into()]),
        ("list items, a block id", format!("{tag}- dom::house ^abc123\n- [ ] kot::cat\n"), vec!["basic 1/1 dom → house".into(), "basic 1/1 kot → cat".into()]),
        ("a property line is no card", format!("{tag}Stolica:: Warszawa\nid:: 64a1\n- Stolica:: Warszawa\n"), vec!["basic 1/1 Stolica → Warszawa".into()]),
        ("separator in inline code", format!("{tag}`a::b` i c::d\nPytanie z `kodem`::odpowiedź\n"), vec!["basic 1/1 Pytanie z `kodem` → odpowiedź".into()]),
        ("code fence", format!("{tag}```\nkod::nie karta\n```\n\nPytanie?\n?\n```lua\nprint(1)\n\n```\n"), vec!["multiline 1/1 Pytanie? → ```lua\nprint(1)\n\n```".into()]),
        ("HTML comment", format!("{tag}<!-- ukryte::nie -->\nwidoczne::tak\n"), vec!["basic 1/1 widoczne → tak".into()]),
        ("question mark without a question", format!("{tag}?\nA1\n\nQ2\n?\nA2\n"), vec!["multiline 1/1 Q2 → A2".into()]),
        ("unclosed cloze, empty sides", format!("{tag}tylko ==otwarty\n::\n====\n"), vec![]),
        ("no flashcard tag", "Stolica Peru::Lima\n".into(), vec![]),
        ("tag in the body, sub-deck", "# Hiszpański\n\n#flashcards/hiszpański\n\nperro::pies\n".into(), vec!["basic 1/1 perro → pies".into()]),
        ("frontmatter not a card", "---\ntags: [fiszki]\nopis:: nie::karta\n---\nA::B\n".into(), vec!["basic 1/1 A → B".into()]),
        ("scheduling comment on its own line", format!("{tag}pies::dog\n<!--SR:!2026-11-18,4,270-->\nkot::cat\n"), vec!["basic 1/1 pies → dog".into(), "basic 1/1 kot → cat".into()]),
        ("CRLF", format!("{tag}Zima::winter\n\nRok\n?\nyear\n").replace('\n', "\r\n"), vec!["basic 1/1 Zima → winter".into(), "multiline 1/1 Rok → year".into()]),
        ("a line of 100 000 characters", format!("{tag}{long}::yyyyyyyyyy\n"), vec![format!("basic 1/1 {long} → yyyyyyyyyy")]),
    ];
    for (name, note, expected) in rows {
        let c = open(&[("Nauka.md", note.as_str())]);
        assert_eq!(c.short_cards(&VariantMap::new()), expected, "{name}");
    }
}

// The plugin's card settings (docs/SYNTAX.md §15 "Settings of the cards"): separators of one's
// own (the longest looked for first), a separator switched off, the end-of-card marker, the cloze
// kinds; cases of the plugin's own parser tests with Polish text and malformed input.
#[test]
fn card_settings() {
    let tag = "---\ntags: [fiszki]\n---\n";
    let s = |key: &str, value: Variant| params([(key, value)]);
    let b = Variant::Bool;
    let rows: Vec<(&str, String, VariantMap, Vec<&str>)> = vec![
        (
            "a single-line separator of one's own",
            format!("{tag}stolica => Warszawa\nżółw::turtle\n"),
            s("singleLineSeparator", vtext("=>")),
            vec!["basic 1/1 stolica → Warszawa"],
        ),
        (
            "both ways: the longer separator first",
            format!("{tag}a <=> b\nc => d\n"),
            params([
                ("singleLineSeparator", vtext("=>")),
                ("singleLineReversedSeparator", vtext("<=>")),
            ]),
            vec![
                "reversed 1/2 a → b",
                "reversed 2/2 b → a",
                "basic 1/1 c → d",
            ],
        ),
        (
            "the both-ways separator off: :: is looked for",
            format!("{tag}a:::b\n"),
            s("singleLineReversedSeparator", vtext("")),
            vec!["basic 1/1 a → :b"],
        ),
        (
            "the single-line separator off",
            format!("{tag}a::b\nc:::d\n"),
            s("singleLineSeparator", vtext("")),
            vec!["reversed 1/2 c → d", "reversed 2/2 d → c"],
        ),
        (
            "a separator in inline code is none, of one's own too",
            format!("{tag}`a=>b` i c=>d\nPytanie `kod`=>odpowiedź\n"),
            s("singleLineSeparator", vtext("=>")),
            vec!["basic 1/1 Pytanie `kod` → odpowiedź"],
        ),
        (
            "multi-line separators of one's own",
            format!("{tag}Pytanie\n---\nOdpowiedź\n\nGęś\n----\ngoose\n\nZ\n?\nX\n"),
            params([
                ("multilineSeparator", vtext("---")),
                ("multilineReversedSeparator", vtext("----")),
            ]),
            vec![
                "multiline 1/1 Pytanie → Odpowiedź",
                "multireversed 1/2 Gęś → goose",
                "multireversed 2/2 goose → Gęś",
            ],
        ),
        (
            "a multi-line separator written with spaces still is a line of its own",
            format!("{tag}Pytanie\n  ///  \nOdpowiedź\n"),
            s("multilineSeparator", vtext(" /// ")),
            vec!["multiline 1/1 Pytanie → Odpowiedź"],
        ),
        (
            "multi-line separator off",
            format!("{tag}Q\n?\nA\n\nG\n??\nB\n"),
            s("multilineSeparator", vtext("")),
            vec!["multireversed 1/2 G → B", "multireversed 2/2 B → G"],
        ),
        (
            "an end marker: blank lines inside a card",
            format!(
                "{tag}Pytanie pierwsze\n?\nOdpowiedź\n\nz pustą linią\n---\nDrugie\n?\nodp\n---\n"
            ),
            s("multilineEndMarker", vtext("---")),
            vec![
                "multiline 1/1 Pytanie pierwsze → Odpowiedź\n\nz pustą linią",
                "multiline 1/1 Drugie → odp",
            ],
        ),
        (
            "an end marker: a blank line before no card, text after it, the last card unterminated",
            format!("{tag}tekst::karta\n\nA\n?\nB\n\n\nC\n---\nluźne\n\nD\n?\nE"),
            s("multilineEndMarker", vtext("---")),
            vec![
                "basic 1/1 tekst → karta",
                "multiline 1/1 A → B\n\n\nC",
                "multiline 1/1 D → E",
            ],
        ),
        (
            "an end marker: a cloze card goes on through blank lines",
            format!("{tag}Stolica ==Polski== to\n\nWarszawa ==jest==\n---\n"),
            s("multilineEndMarker", vtext("---")),
            vec![
                "cloze 1/2 Stolica **[…]** to\n\nWarszawa jest → Stolica ==Polski== to\n\nWarszawa jest",
                "cloze 2/2 Stolica Polski to\n\nWarszawa **[…]** → Stolica Polski to\n\nWarszawa ==jest==",
            ],
        ),
        (
            "no end marker: a blank line ends a card (the default)",
            format!("{tag}A\n?\nB\n\nC\n---\n"),
            VariantMap::new(),
            vec!["multiline 1/1 A → B"],
        ),
        (
            "bold clozes are off by default",
            format!("{tag}Stolicą jest **Warszawa**.\n"),
            VariantMap::new(),
            vec![],
        ),
        (
            "bold clozes",
            format!("{tag}Stolicą jest **Warszawa**.\n"),
            s("clozeBold", b(true)),
            vec!["cloze 1/1 Stolicą jest **[…]**. → Stolicą jest ==Warszawa==."],
        ),
        (
            "numbered bold clozes with a hint",
            format!("{tag}**1;;Kopernik;;astronom** w **2;;Toruniu**\n"),
            s("clozeBold", b(true)),
            vec![
                "cloze 1/2 **[astronom]** w Toruniu → ==Kopernik== w Toruniu",
                "cloze 2/2 Kopernik w **[…]** → Kopernik w ==Toruniu==",
            ],
        ),
        (
            "bold in inline code and an unclosed bold are text",
            format!("{tag}`**kod**` i **tekst** oraz **otwarte\n"),
            s("clozeBold", b(true)),
            vec![
                "cloze 1/1 `**kod**` i **[…]** oraz **otwarte → `**kod**` i ==tekst== oraz **otwarte",
            ],
        ),
        (
            "highlights off: ==x== is text, Anki's still a cloze",
            format!("{tag}Są ==Rysy== i {{{{c1::Giewont}}}}.\n"),
            s("clozeHighlights", b(false)),
            vec!["cloze 1/1 Są ==Rysy== i **[…]**. → Są ==Rysy== i ==Giewont==."],
        ),
        (
            "highlights and bold together",
            format!("{tag}==a== i **b**\n"),
            s("clozeBold", b(true)),
            vec![
                "cloze 1/2 **[…]** i b → ==a== i b",
                "cloze 2/2 a i **[…]** → a i ==b==",
            ],
        ),
        (
            "curly clozes",
            format!("{tag}{{{{Warszawa}}}} i {{{{Kraków}}}}\n"),
            s("clozeCurly", b(true)),
            vec![
                "cloze 1/2 **[…]** i Kraków → ==Warszawa== i Kraków",
                "cloze 2/2 Warszawa i **[…]** → Warszawa i ==Kraków==",
            ],
        ),
        (
            "numbered curly clozes ask only the numbered (the plugin's rule)",
            format!("{tag}Stolica to {{{{Warszawa}}}}, a {{{{1;;Kraków;;dawna}}}}.\n"),
            s("clozeCurly", b(true)),
            vec![
                "cloze 1/1 Stolica to Warszawa, a **[dawna]**. → Stolica to Warszawa, a ==Kraków==.",
            ],
        ),
        (
            "curly clozes leave Anki's and Logseq's alone",
            format!("{tag}{{{{c1::żółw}}}} {{{{cloze Paryż}}}}\n\n{{{{cloze Rzym}}}}\n"),
            s("clozeCurly", b(true)),
            vec!["cloze 1/1 **[…]** {{cloze Paryż}} → ==żółw== {{cloze Paryż}}"],
        ),
        (
            "curly clozes off by default",
            format!("{tag}{{{{Warszawa}}}}\n"),
            VariantMap::new(),
            vec![],
        ),
        // The plugin's "cloze patterns" of one's own: text, then [123;;]answer[;;hint], then text.
        (
            "a cloze pattern of one's own",
            format!("{tag}Stolica to <<Warszawa>>, a <<1;;Kraków;;dawna>>.\n"),
            s("clozePatterns", texts(["<<[123;;]answer[;;hint]>>"])),
            vec![
                "cloze 1/1 Stolica to Warszawa, a **[dawna]**. → Stolica to Warszawa, a ==Kraków==.",
            ],
        ),
        (
            "cloze patterns as a text, two of them",
            format!("{tag}<<żółw>> i |kot|\n"),
            s(
                "clozePatterns",
                vtext("<<[123;;]answer[;;hint]>>\n|[123;;]answer[;;hint]|"),
            ),
            vec![
                "cloze 1/2 **[…]** i kot → ==żółw== i kot",
                "cloze 2/2 żółw i **[…]** → żółw i ==kot==",
            ],
        ),
        (
            "a pattern without its answer is none",
            format!("{tag}<<żółw>>\n"),
            s("clozePatterns", texts(["<<x>>"])),
            vec![],
        ),
        (
            "empty curly and bold clozes are none",
            format!("{tag}{{{{}}}} i **** i {{{{  }}}}\n"),
            params([("clozeCurly", b(true)), ("clozeBold", b(true))]),
            vec![],
        ),
        (
            "settings that cannot be used are the defaults",
            format!("{tag}a::b\nc\n?\nd\n"),
            params([
                ("singleLineSeparator", Variant::Int(5)),
                ("multilineSeparator", vtext("x\ny")),
                ("multilineEndMarker", vtext("x".repeat(41))),
                ("clozeBold", vtext("maybe")),
            ]),
            vec!["basic 1/1 a → b", "multiline 1/1 c → d"],
        ),
        (
            "a property line is no card whatever the separators",
            format!("{tag}Stolica:: Warszawa\nid:: 64a1\nx => y\n"),
            s("singleLineSeparator", vtext("=>")),
            vec!["basic 1/1 x → y"],
        ),
    ];
    for (name, note, settings, expected) in rows {
        let c = open(&[("Nauka.md", note.as_str())]);
        assert_eq!(c.short_cards(&settings), expected, "{name}");
    }
}

// The cards depend on the settings: the same notebook read with other settings is read again.
#[test]
fn card_settings_change_the_cards() {
    let c = open(&[("Nauka.md", "#fiszki\n\nA => B\n\nC::D\n\nE ==F==\n")]);
    assert_eq!(c.short_cards(&VariantMap::new()).len(), 2);
    assert_eq!(
        c.short_cards(&params([("singleLineSeparator", vtext("=>"))])),
        vec!["basic 1/1 A → B", "cloze 1/1 E **[…]** → E ==F=="]
    );
    assert_eq!(
        c.short_cards(&params([("clozeHighlights", Variant::Bool(false))])),
        vec!["basic 1/1 C → D"]
    );
    assert_eq!(c.short_cards(&VariantMap::new()).len(), 2);
}

// A grade of a card with an end marker writes its state on the card's last line, not on a blank
// line before the marker; the line is found again.
#[test]
fn end_marker_state() {
    let markers = params([("multilineEndMarker", vtext("---"))]);
    let c = open(&[(
        "Nauka.md",
        "#fiszki\n\nPytanie\n?\nOdpowiedź\n\n\n---\nInne::karta\n",
    )]);
    let mut args = markers.clone();
    let list = c.cards(&markers);
    assert_eq!(list.len(), 2);
    args.insert("id".into(), list[0].get("id"));
    args.insert("grade".into(), vtext("good"));
    let r = c.command("grade", &args);
    assert!(t(&r, "error").is_empty(), "{}", t(&r, "message"));
    let text = c.on_disk("Nauka.md");
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(lines.len(), 10);
    assert!(
        lines[4].starts_with("Odpowiedź <!--SR:!fsrs,"),
        "{}",
        lines[4]
    );
    assert_eq!(lines[5], "");
    assert_eq!(lines[6], "");
    assert_eq!(lines[7], "---");
    assert_eq!(lines[8], "Inne::karta");
    assert_eq!(t(&c.cards(&markers)[0].get("memory"), "state"), "learning");
}

// "Folders as decks" (the plugin's convertFoldersToDecks): every note in a folder is read, tagged
// or not, and its cards are in its folder's deck whatever their tags say; notes outside any
// folder keep their tags'; the review log's pages are no cards.
#[test]
fn folders_as_decks() {
    let c = open(&[
        (
            "Nauka/Hiszpański/Czasowniki.md",
            "comer::jeść\n\n#fiszki/inne uno::jeden\n",
        ),
        (
            "Nauka/Historia.md",
            "---\ntags: [fiszki]\n---\nKopernik::astronom\n",
        ),
        ("Żywność/Owoce.md", "jabłko::apple\n"),
        ("Luźne.md", "#fiszki/x\n\ncat::kot\n"),
        ("Luźne bez tagu.md", "a::b\n"),
        (
            "Fiszki/Powtórki 2026-11.md",
            "- 2026-11-20 18:30 dobrze · nowa · A::B\n",
        ),
        (
            "Flashcards/Reviews 2026-11.md",
            "- 2026-11-20 18:30 good · new · C::D\n",
        ),
    ]);
    // Off: only the tagged notes.
    let questions: Vec<String> = c.all_cards().iter().map(|x| t(x, "question")).collect();
    assert_eq!(questions, vec!["cat", "Kopernik", "comer", "uno"]); // (a tag on a card line: a deck note)
    let on = params([("foldersAsDecks", Variant::Bool(true))]);
    let decks: BTreeMap<String, Vec<String>> = c
        .cards(&on)
        .iter()
        .map(|x| (t(x, "question"), x.get("decks").to_string_list()))
        .collect();
    assert_eq!(decks.len(), 5);
    assert_eq!(decks["comer"], vec!["nauka/hiszpański"]);
    assert_eq!(decks["uno"], vec!["nauka/hiszpański"]); // its own tag is no deck
    assert_eq!(decks["Kopernik"], vec!["nauka"]);
    assert_eq!(decks["jabłko"], vec!["żywność"]);
    assert_eq!(decks["cat"], vec!["fiszki/x"]); // outside any folder: its tag's
    assert!(!decks.contains_key("a"));
    assert!(!decks.contains_key("A"));
    assert!(!decks.contains_key("C"));
    let with_deck = |deck: &str| {
        c.cards(&params([
            ("foldersAsDecks", Variant::Bool(true)),
            ("deck", vtext(deck)),
        ]))
        .len()
    };
    assert_eq!(with_deck("tag:nauka"), 3);
    assert_eq!(with_deck("tag:nauka/hiszpański"), 2);
    assert_eq!(with_deck("tag:Żywność"), 1);
    // The decks by tag are the folders, shown without a "#".
    assert_eq!(
        deck_titles(&c.render("decks", &on)),
        vec![
            "Ucz się wszystkich|",
            "#fiszki|tag:fiszki",
            "x|tag:fiszki/x",
            "nauka|tag:nauka",
            "hiszpański|tag:nauka/hiszpański",
            "żywność|tag:żywność"
        ]
    );
    // A notebook with no folders is the same with it on.
    let c = open(&[("Płaska.md", "#fiszki\n\nx::y\n")]);
    assert_eq!(c.cards(&on).len(), 1);
    assert_eq!(
        c.cards(&on)[0].get("decks").to_string_list(),
        vec!["fiszki"]
    );
}

// Decks: the frontmatter's tags, a line of tags above (the last one), a card's own tag at its
// start; sub-decks are in their parent deck too.
#[test]
fn decks() {
    let c = open(&[
        (
            "Języki/Hiszpański.md",
            "---\ntags: [flashcards/hiszpański]\n---\nperro::pies\n\n#flashcards/hiszpański/czasowniki\n\ncomer::jeść\n#flashcards/hiszpański/liczby uno::jeden\n",
        ),
        (
            "Logseq.md",
            "- Co znaczy „brulion”? #card #słówka\n  - zeszyt\n",
        ),
    ]);
    let by_question: BTreeMap<String, Vec<String>> = c
        .all_cards()
        .iter()
        .map(|x| (t(x, "question"), x.get("decks").to_string_list()))
        .collect();
    assert_eq!(by_question["perro"], vec!["flashcards/hiszpański"]);
    assert_eq!(
        by_question["comer"],
        vec!["flashcards/hiszpański/czasowniki"]
    );
    assert_eq!(by_question["uno"], vec!["flashcards/hiszpański/liczby"]);
    assert_eq!(by_question["Co znaczy „brulion”?"], vec!["card", "słówka"]); // (its tags no words)
    let with = |key: &str, value: &str| c.cards(&params([(key, vtext(value))])).len();
    assert_eq!(with("deck", "tag:flashcards/hiszpański"), 3);
    assert_eq!(with("deck", "tag:flashcards/hiszpański/czasowniki"), 1);
    assert_eq!(with("deck", "folder:Języki"), 3);
    assert_eq!(with("deck", "page:logseq"), 1);
    // Other tags make other notes decks.
    assert_eq!(with("tags", "słówka"), 1);
}

// Logseq: the block the question, its children the answer, clozes hidden all at once (a cue
// shown), its properties no part of either.
#[test]
fn logseq() {
    let c = open(&[(
        "pages/Polski.md",
        "- Stolicą Francji jest {{cloze Paryż}} #card\n- Co znaczy „brulion”? #card\n  card-repeats:: 1\n  - zeszyt na **notatki**\n    - też: szkic\n- Najdłuższa rzeka to {{cloze Wisła \\\\ rzeka}} #card\n- zwykły blok\n",
    )]);
    assert_eq!(
        c.short_cards(&VariantMap::new()),
        vec![
            "logseq 1/1 Stolicą Francji jest **[…]** → Stolicą Francji jest ==Paryż==",
            "logseq 1/1 Co znaczy „brulion”? → zeszyt na **notatki**\n  - też: szkic",
            "logseq 1/1 Najdłuższa rzeka to **(rzeka)** → Najdłuższa rzeka to ==Wisła=="
        ]
    );
}

// ---- the state ----------------------------------------------------------------------------

// Read: an SM-2 segment converted, an FSRS segment as written, the placeholder of a sibling never
// reviewed, Logseq's own review, card-fsrs when it is the later.
#[test]
fn read_state() {
    let fsrs = format!(
        "fsrs,{},3,3.17,5.28,2,4,1,0,{}",
        utc("2026-11-23 09:00"),
        utc("2026-11-20 09:00")
    );
    let nauka = format!(
        "#fiszki\n\nsm::two <!--SR:!2026-11-25,10,250-->\nfs::rs <!--SR:!{fsrs}-->\nraz:::dwa <!--SR:!2000-01-01,1,250!2026-11-22,3,230-->\n"
    );
    let c = open(&[
        ("Nauka.md", nauka.as_str()),
        (
            "Logseq.md",
            "- logseq1 #card\n  card-last-interval:: 4\n  card-repeats:: 2\n  card-ease-factor:: 2.6\n  card-next-schedule:: 2026-11-24T08:00:00.000Z\n  card-last-reviewed:: 2026-11-20T08:00:00.000Z\n  card-last-score:: 5\n  - odpowiedź\n",
        ),
    ]);
    let memory = |q: &str| c.card_where(q).get("memory");
    let sm = memory("sm");
    assert_eq!(t(&sm, "state"), "review");
    assert_eq!(t(&sm, "due"), "2026-11-25 00:00");
    assert_eq!(sm.get("interval").to_i64(), 10);
    assert!(approx(sm.get("stability").to_f64(), 10.0));
    assert!(approx(sm.get("difficulty").to_f64(), 6.9141));
    assert_eq!(t(&sm, "lastReview"), "2026-11-15 00:00");
    let fs = memory("fs");
    assert_eq!(t(&fs, "due"), "2026-11-23 09:00");
    assert!(approx(fs.get("stability").to_f64(), 3.17));
    assert!(approx(fs.get("difficulty").to_f64(), 5.28));
    assert_eq!(fs.get("reps").to_i64(), 4);
    assert_eq!(fs.get("lapses").to_i64(), 1);
    assert_eq!(t(&fs, "lastReview"), "2026-11-20 09:00");
    assert_eq!(t(&memory("raz"), "state"), "new");
    assert_eq!(t(&memory("dwa"), "due"), "2026-11-22 00:00");
    let lq = memory("logseq1");
    assert_eq!(t(&lq, "state"), "review");
    assert_eq!(lq.get("reps").to_i64(), 2);
    assert_eq!(lq.get("interval").to_i64(), 4);
    assert!(approx(lq.get("stability").to_f64(), 4.0));
}

// Written: a grade puts the plugin's FSRS segment into the card's line (or its comment line),
// every other byte as it was.
#[test]
fn write_state() {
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
            "multi-line",
            "#fiszki\n\nPytanie\n?\nOdpowiedź\n\nX::Y\n",
            "Pytanie",
            "#fiszki\n\nPytanie\n?\nOdpowiedź %1\n\nX::Y\n",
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
        assert!(!is_empty(&card), "{name}");
        let r = c.command(
            "grade",
            &params([("id", card.get("id")), ("grade", vtext("good"))]),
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
        // Read back as written.
        let again = c.card_where(question).get("memory");
        assert!(
            approx(again.get("stability").to_f64(), m.get("stability").to_f64()),
            "{name}"
        );
        assert_eq!(t(&again, "lastReview"), "2026-11-20 18:30", "{name}");
        // The review log: a line for the grade, in the notes' language.
        let log = c.on_disk("Fiszki/Powtórki 2026-11.md");
        assert!(
            log.contains("- 2026-11-20 18:30 dobrze · ") && log.contains(question),
            "{name}: {log}"
        );
        // … naming the card (for fitting FSRS to one's reviews: docs/SYNTAX.md "The review log").
        assert!(
            log.contains(&format!(" <!--{}-->\n", t(&card, "id"))),
            "{name}: {log}"
        );
    }
}

// Siblings: the second side of a two-way card keeps the first's placeholder in front of it, an
// SM-2 sibling stays as it was; a Logseq card gets its six properties and card-fsrs in one write,
// in Logseq's order.
#[test]
fn write_siblings_and_logseq() {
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
    assert!(
        lines[2].starts_with("raz:::dwa <!--SR:!2000-01-01,1,250!fsrs,"),
        "{}",
        lines[2]
    );
    assert!(
        lines[3].starts_with("trzy:::cztery <!--SR:!2026-11-25,10,250!fsrs,"),
        "{}",
        lines[3]
    );
    c.command(
        "grade",
        &params([
            ("id", c.card_where("Pytanie").get("id")),
            ("grade", vtext("łatwe")),
            ("fuzz", Variant::Bool(false)),
        ]),
    );
    let text = c.on_disk("Logseq.md");
    let logseq: Vec<&str> = text.split('\n').collect();
    assert_eq!(logseq[0], "- Pytanie #card");
    assert_eq!(logseq[1], "  card-last-interval:: 8");
    assert_eq!(logseq[2], "  card-repeats:: 1");
    assert_eq!(logseq[3], "  card-ease-factor:: 3");
    assert_eq!(
        logseq[4],
        format!("  card-next-schedule:: {}", utc("2026-11-28 18:30"))
    );
    assert_eq!(
        logseq[5],
        format!("  card-last-reviewed:: {}", utc("2026-11-20 18:30"))
    );
    assert_eq!(logseq[6], "  card-last-score:: 5");
    assert!(
        logseq[7].starts_with(&format!(
            "  card-fsrs:: {},8,8.2956,1,2,1,0,0,",
            utc("2026-11-28 18:30")
        )),
        "{}",
        logseq[7]
    );
    assert_eq!(logseq[8], "  - Odpowiedź");
    assert_eq!(logseq[9], "- Inny");
    // Read back: card-fsrs, the later review.
    assert!(approx(
        c.card_where("Pytanie")
            .get("memory")
            .get("stability")
            .to_f64(),
        8.2956
    ));
    // Reviewed in Logseq afterwards (its card-last-reviewed later): Logseq's numbers count.
    let mut text = c.on_disk("Logseq.md");
    text = text.replace(
        &format!("card-last-reviewed:: {}", utc("2026-11-20 18:30")),
        "card-last-reviewed:: 2026-11-29T10:00:00.000Z",
    );
    text = text.replace("card-last-interval:: 8", "card-last-interval:: 20");
    c.write("Logseq.md", text.as_str());
    assert!(approx(
        c.card_where("Pytanie")
            .get("memory")
            .get("stability")
            .to_f64(),
        20.0
    ));
}

// The plugin's convertClozePatternsToInputs (clozesAsInputs): a cloze card asks for its hidden
// words in a field (checked against them alone), the other cards do not; typeAnswer still asks all.
#[test]
fn clozes_as_inputs() {
    let c = open(&[(
        "Nauka.md",
        "---\ntags: [fiszki]\n---\nNajwyższe są ==Rysy== w Tatrach.\n\nStolica Peru::Lima\n",
    )]);
    let inputs = params([
        ("fuzz", Variant::Bool(false)),
        ("clozesAsInputs", Variant::Bool(true)),
    ]);
    let mut view = c.render("review", &inputs);
    let cloze = nodes(&view).iter().any(|n| t(n, "text").contains("[…]"));
    let field = first_of_type(&view, "input", "");
    if cloze {
        assert_eq!(t(&field, "action"), "typed");
        let mut args = field.get("args").to_map();
        args.insert("value".into(), vtext("rysy"));
        assert!(c.act("typed", &args).ok());
        view = c.render("review", &inputs);
        let right = nodes(&view)
            .iter()
            .any(|n| t(n, "text").contains("rysy") && t(n, "tone") == "success");
        assert!(right);
    } else {
        assert!(is_empty(&field));
    }
    // The basic card alone: no field.
    let c = open(&[("Nauka.md", "---\ntags: [fiszki]\n---\nStolica Peru::Lima\n")]);
    assert!(is_empty(&first_of_type(
        &c.render("review", &inputs),
        "input",
        ""
    )));
    // The cloze alone: a field.
    let c = open(&[(
        "Nauka.md",
        "---\ntags: [fiszki]\n---\nNajwyższe są ==Rysy== w Tatrach.\n",
    )]);
    assert!(!is_empty(&first_of_type(
        &c.render("review", &inputs),
        "input",
        ""
    )));
    assert!(is_empty(&first_of_type(
        &c.render("review", &params([("fuzz", Variant::Bool(false))])),
        "input",
        ""
    )));
}

#[test]
fn typing_the_answer() {
    // With typeAnswer: a field before the answer is shown; the typed answer is shown with it,
    // right when it is the answer's words (letter case and diacritics aside), else marked wrong.
    let c = open(&[(
        "Nauka.md",
        "---\ntags: [fiszki]\n---\nStolica Peru::Lima\nStolica Chile::Santiago de Chile\n",
    )]);
    let typing = params([
        ("fuzz", Variant::Bool(false)),
        ("typeAnswer", Variant::Bool(true)),
    ]);
    let mut view = c.render("review", &typing);
    let field = first_of_type(&view, "input", "");
    assert_eq!(t(&field, "action"), "typed");
    assert!(!is_empty(&first_of_type(&view, "button", "reveal"))); // (the answer can still be shown)
    let mut args = field.get("args").to_map();
    args.insert("value".into(), vtext("  LIMA "));
    assert!(c.act("typed", &args).ok());
    view = c.render("review", &typing);
    let said = nodes(&view)
        .into_iter()
        .rfind(|n| t(n, "type") == "text" && t(n, "text").contains("LIMA"))
        .unwrap_or(Variant::Null);
    assert_eq!(t(&said, "tone"), "success");
    let grades = grade_nodes(&view);
    assert_eq!(grades.len(), 4);
    assert!(c.act("grade", &grades[2].get("args").to_map()).ok());
    // The next card: a wrong answer, then without the setting no field at all.
    view = c.render("review", &typing);
    args = first_of_type(&view, "input", "").get("args").to_map();
    args.insert("value".into(), vtext("Valparaíso"));
    assert!(c.act("typed", &args).ok());
    view = c.render("review", &typing);
    let wrong = nodes(&view).iter().any(|n| {
        t(n, "type") == "text" && t(n, "text").contains("Valparaíso") && t(n, "tone") == "danger"
    });
    assert!(wrong);
    assert!(is_empty(&first_of_type(
        &c.render("review", &params([("fuzz", Variant::Bool(false))])),
        "input",
        ""
    )));
    // Typed in a session of another card's: the typed answer is not shown on this one.
    assert!(
        c.act(
            "typed",
            &params([("id", vtext("nie-ma")), ("value", vtext("x"))])
        )
        .ok()
    );
}

// A grade through the review view: reveal, grade (the state and the log written), undo (both as
// they were, byte for byte).
#[test]
fn review_session() {
    let note = "---\ntags: [fiszki]\n---\nStolica Peru::Lima\nStolica Chile::Santiago\n";
    let c = open(&[("Nauka.md", note)]);
    let no_fuzz = params([("fuzz", Variant::Bool(false))]);
    let mut view = c.render("review", &no_fuzz);
    let reveal = first_of_type(&view, "button", "reveal");
    assert_eq!(t(&reveal, "key"), "space");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "Stolica Peru"
    );
    assert!(c.act("reveal", &reveal.get("args").to_map()).ok());
    view = c.render("review", &no_fuzz);
    let grades = grade_nodes(&view);
    assert_eq!(grades.len(), 4);
    assert_eq!(t(&grades[0], "hint"), "1 min");
    assert_eq!(t(&grades[2], "hint"), "10 min");
    assert_eq!(t(&grades[3], "hint"), "8 dni");
    assert_eq!(t(&grades[3], "key"), "4");
    assert!(c.act("grade", &grades[2].get("args").to_map()).ok());
    assert!(
        c.on_disk("Nauka.md")
            .contains("Stolica Peru::Lima <!--SR:!fsrs,")
    );
    assert!(
        c.on_disk("Fiszki/Powtórki 2026-11.md")
            .contains("dobrze · nowa · Stolica Peru")
    );
    // The next card; its args name its line as it is now.
    view = c.render0("review");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "Stolica Chile"
    );
    let undo = first_of_type(&view, "button", "undo");
    assert_eq!(t(&undo, "key"), "u");
    assert!(c.act("undo", &undo.get("args").to_map()).ok());
    assert_eq!(c.on_disk("Nauka.md"), note);
    assert!(
        !c.on_disk("Fiszki/Powtórki 2026-11.md")
            .contains("Stolica Peru")
    );
    // The card graded again shows with its answer.
    view = c.render0("review");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "Stolica Peru"
    );
    assert!(!is_empty(&first_of_type(&view, "button", "grade")));
    // A line changed meanwhile: the grade is refused, nothing written.
    let stale = first_of_type(&view, "button", "grade").get("args").to_map();
    let changed = format!("{note}nowa::linia\n").replace("Lima", "Lima!");
    c.write("Nauka.md", changed.as_str());
    let r = c.act("grade", &stale);
    assert!(r.ok());
    assert_eq!(t(&r.value, "tone"), "warning");
    assert!(!c.on_disk("Nauka.md").contains("<!--SR:"));
}

// The queue: learning cards whose step is over, reviews due, new cards up to the day's limit
// (counted from the log), studying ahead, more new cards.
#[test]
fn queue() {
    let mut note = String::from("#fiszki\n\n");
    for i in 1..=30 {
        note.push_str(&format!("nowe {i}::new {i}\n"));
    }
    note.push_str("stara::old <!--SR:!2026-11-20,5,250-->\n"); // due today
    note.push_str("jutro::tomorrow <!--SR:!2026-11-21,5,250-->\n"); // due tomorrow
    note.push_str(&format!(
        "ucząca::learning <!--SR:!fsrs,{},0,2.3,2.1,1,1,0,1,{}-->\n",
        utc("2026-11-20 18:20"),
        utc("2026-11-20 18:10")
    )); // a learning step over
    let mut log = String::from("x\n\n");
    for i in 0..15 {
        log.push_str(&format!("- 2026-11-20 08:{i:02} good · new · coś\n"));
    }
    log.push_str("- 2026-11-19 08:00 again · review · wczoraj\n");
    let c = open(&[
        ("Nauka.md", note.as_str()),
        ("Flashcards/Reviews 2026-11.md", log.as_str()),
    ]);
    let n = c.cmd("count");
    assert_eq!(n.get("review").to_i64(), 1);
    assert_eq!(n.get("due").to_i64(), 2); // the review and the learning card
    assert_eq!(n.get("new").to_i64(), 5); // 20 a day, 15 started today (the English log counts too)
    assert_eq!(
        c.command("count", &params([("newPerDay", Variant::Int(10))]))
            .get("new")
            .to_i64(),
        0
    );
    let due = c.cards(&params([("due", Variant::Bool(true))]));
    assert_eq!(due.len(), 7);
    assert_eq!(t(&due[0], "question"), "ucząca"); // learning first
    assert_eq!(t(&due[1], "question"), "stara"); // then reviews
    assert_eq!(t(&due[2], "question"), "nowe 1"); // then new, as written
    assert_eq!(
        c.cards(&params([
            ("due", Variant::Bool(true)),
            ("ahead", Variant::Int(1))
        ]))
        .len(),
        8
    );
    assert_eq!(
        c.cards(&params([
            ("due", Variant::Bool(true)),
            ("more", Variant::Int(10))
        ]))
        .len(),
        17
    );
    // The statistics: the log's grades and the retention of reviews.
    let st = c.cmd("stats");
    assert_eq!(st.get("reviewedToday").to_i64(), 15);
    assert!(approx(st.get("retention").to_f64(), 0.0)); // the one review was forgotten
    assert_eq!(st.get("total").to_i64(), 33);
    assert_eq!(st.get("perDay").to_list().len(), 30);
    assert_eq!(
        at(&st.get("forecast").to_list(), 1).get("count").to_i64(),
        1
    ); // tomorrow
}

// The views: decks by tag, page and folder with their counts; the statistics; the empty states.
#[test]
fn views() {
    let c = open(&[]);
    assert_eq!(
        t(&first_of_type(&c.render0("decks"), "empty", ""), "icon"),
        "layers"
    );
    let c = open(&[
        ("Nauka/Geografia.md", "#fiszki/geografia\n\nPeru::Lima\n"),
        ("Nauka/Języki/Angielski.md", "#flashcards\n\ndog::pies\n"),
    ]);
    assert_eq!(
        deck_titles(&c.render0("decks")),
        vec![
            "Ucz się wszystkich|",
            "#fiszki|tag:fiszki",
            "geografia|tag:fiszki/geografia",
            "#flashcards|tag:flashcards"
        ]
    );
    let folders: Vec<String> = nodes(&c.render("decks", &params([("group", vtext("folder"))])))
        .into_iter()
        .filter(|n| t(n, "type") == "open" && t(n, "view") == "review")
        .map(|n| n.get("params").get("deck").to_qstring())
        .collect();
    assert_eq!(folders, vec!["", "folder:Nauka", "folder:Nauka/Języki"]);
    let stats = c.render0("stats");
    assert_eq!(
        first_of_type(&stats, "stats", "")
            .get("items")
            .to_list()
            .len(),
        4
    );
    assert!(!is_empty(&first_of_type(&stats, "chart", "")));
    // A deck with nothing to study: done, with studying ahead offered.
    let done = c.render("review", &params([("deck", vtext("tag:nic"))]));
    assert_eq!(
        t(&first_of_type(&done, "empty", ""), "title"),
        "W tej talii nie ma fiszek"
    );
    // English.
    let c = open_in(&[("Words.md", "#flashcards\n\ndog::pies\n")], "en");
    assert_eq!(
        t(
            &first_of_type(&c.render0("review"), "button", "reveal"),
            "label"
        ),
        "Show answer"
    );
    // German: the interface's words German; a German notebook's written words (the review log) English.
    let c = open_in(&[("Wörter.md", "#flashcards\n\nHund::pies\n")], "de");
    assert_eq!(
        t(
            &first_of_type(&c.render0("review"), "button", "reveal"),
            "label"
        ),
        "Antwort zeigen"
    );
    // The German flashcards are "Lernkarten", as the app's sidebar and settings call them: the
    // page's header, the tabs' label and the empty state.
    let page = params([("shown", vtext("page"))]);
    let decks_de = c.render("decks", &page);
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
    let studied: Vec<String> = nodes(&c.render0("decks"))
        .into_iter()
        .filter(|n| t(n, "type") == "open" && t(n, "view") == "review")
        .map(|n| t(&n, "label").trim().to_string())
        .collect();
    assert_eq!(
        studied.first().map(String::as_str),
        Some("Alle lernen"),
        "{studied:?}"
    );
    let graded = c.command(
        "grade",
        &params([
            ("id", c.card_where("Hund").get("id")),
            ("grade", Variant::Int(3)),
        ]),
    );
    assert!(!graded.to_map().contains_key("error"));
    let log = c.on_disk("Flashcards/Reviews 2026-11.md");
    assert!(
        log.contains("- 2026-11-20 18:30 good · new · Hund <!--"),
        "{log}"
    );
}

// ---- whole-note reviews (the plugin's #review notes, docs/SYNTAX.md §15 "Notes to review") ----

// The plugin's `osrSchedule` (its tests/unit/scheduling/scheduling.test.ts, ported): the three
// grades from a new note, with a two-day delay, load balancing over each range of intervals;
// then what is ours — the one decimal without load balancing, the ease's floor, the interval's
// cap.
#[test]
fn note_schedule() {
    struct Row {
        name: &'static str,
        grade: &'static str,
        interval: f64,
        ease: f64,
        late: f64,
        histogram: Vec<(&'static str, i64)>,
        more: VariantMap,
        want_interval: f64,
        want_ease: f64,
    }
    let empty = || params([("histogram", Variant::Map(VariantMap::new()))]);
    let off = || params([("loadBalance", Variant::Bool(false))]);
    #[allow(clippy::too_many_arguments)]
    let row = |name, grade, interval, ease, late, histogram, more, want_interval, want_ease| Row {
        name,
        grade,
        interval,
        ease,
        late,
        histogram,
        more,
        want_interval,
        want_ease,
    };
    let notebook = FlashcardsConfig {
        easy_bonus: 2.0,
        load_balance: false,
        ..FlashcardsConfig::default()
    };
    let capped = FlashcardsConfig {
        max_note_interval: 30,
        ..FlashcardsConfig::default()
    };
    let rows = vec![
        row(
            "new, easy",
            "easy",
            1.0,
            250.0,
            0.0,
            vec![],
            empty(),
            4.0,
            270.0,
        ),
        row(
            "new, good",
            "good",
            1.0,
            250.0,
            0.0,
            vec![],
            empty(),
            3.0,
            250.0,
        ),
        row(
            "new, hard",
            "hard",
            1.0,
            250.0,
            0.0,
            vec![],
            empty(),
            1.0,
            230.0,
        ),
        row(
            "late, easy",
            "easy",
            10.0,
            250.0,
            2.0,
            vec![],
            empty(),
            42.0,
            270.0,
        ),
        row(
            "late, good",
            "good",
            10.0,
            250.0,
            2.0,
            vec![],
            empty(),
            28.0,
            250.0,
        ),
        row(
            "late, hard",
            "hard",
            10.0,
            250.0,
            2.0,
            vec![],
            empty(),
            5.0,
            230.0,
        ),
        row(
            "no fuzz up to a week",
            "good",
            2.0,
            250.0,
            0.0,
            vec![("5", 2)],
            VariantMap::new(),
            5.0,
            250.0,
        ),
        row(
            "a day each side up to three weeks",
            "good",
            7.0,
            250.0,
            0.0,
            vec![("17", 4), ("18", 5), ("19", 3)],
            VariantMap::new(),
            19.0,
            250.0,
        ),
        row(
            "an unused day wins at once",
            "good",
            10.0,
            250.0,
            0.0,
            vec![("23", 5), ("26", 1)],
            VariantMap::new(),
            25.0,
            250.0,
        ),
        row(
            "three days each side up to half a year",
            "good",
            25.0,
            250.0,
            0.0,
            vec![
                ("2", 5),
                ("59", 8),
                ("60", 9),
                ("61", 3),
                ("62", 5),
                ("63", 4),
                ("64", 4),
                ("65", 8),
                ("66", 2),
                ("67", 10),
            ],
            VariantMap::new(),
            66.0,
            250.0,
        ),
        row(
            "a week each side beyond",
            "good",
            500.0,
            250.0,
            0.0,
            vec![
                ("1245", 7),
                ("1246", 4),
                ("1247", 2),
                ("1248", 9),
                ("1249", 5),
                ("1250", 4),
                ("1251", 1),
                ("1252", 1),
                ("1254", 1),
            ],
            VariantMap::new(),
            1253.0,
            250.0,
        ),
        // Ours: no load balancing keeps one decimal (a Good is 2.5, an Easy 3.51 → 3.5) ...
        row(
            "off, good",
            "good",
            1.0,
            250.0,
            0.0,
            vec![],
            off(),
            2.5,
            250.0,
        ),
        row(
            "off, easy",
            "easy",
            1.0,
            250.0,
            0.0,
            vec![],
            off(),
            3.5,
            270.0,
        ),
        row(
            "off, hard keeps one day",
            "hard",
            1.0,
            250.0,
            0.0,
            vec![],
            off(),
            1.0,
            230.0,
        ),
        // ... the ease never goes below 130, an interval below a day counts as one, the cap
        // holds, the hard factor is a setting.
        row(
            "ease floor",
            "hard",
            5.0,
            140.0,
            0.0,
            vec![],
            empty(),
            3.0,
            130.0,
        ),
        row(
            "interval below a day",
            "good",
            0.0,
            250.0,
            0.0,
            vec![],
            empty(),
            3.0,
            250.0,
        ),
        row(
            "cap",
            "easy",
            30000.0,
            250.0,
            0.0,
            vec![],
            empty(),
            36525.0,
            270.0,
        ),
        row(
            "a hard factor",
            "hard",
            10.0,
            250.0,
            0.0,
            vec![],
            params([
                ("lapsesIntervalChange", Variant::Double(0.8)),
                ("histogram", Variant::Map(VariantMap::new())),
            ]),
            8.0,
            230.0,
        ),
        // The algorithm from the notebook's config (.brulion/config.json "flashcards", as the app
        // and brulion-cli hand it over): a larger easy bonus, no load balancing.
        row(
            "the notebook's easy bonus",
            "easy",
            1.0,
            250.0,
            0.0,
            vec![],
            flashcards_settings(&notebook),
            5.4,
            270.0,
        ),
        row(
            "the notebook's cap",
            "easy",
            300.0,
            250.0,
            0.0,
            vec![],
            flashcards_settings(&capped),
            30.0,
            270.0,
        ),
        row(
            "grades by number",
            "3",
            10.0,
            250.0,
            0.0,
            vec![],
            empty(),
            25.0,
            250.0,
        ),
        row(
            "grades in Polish",
            "łatwe",
            1.0,
            250.0,
            0.0,
            vec![],
            empty(),
            4.0,
            270.0,
        ),
    ];
    let c = open(&[]);
    for r in rows {
        let mut args = r.more.clone();
        args.insert("grade".into(), vtext(r.grade));
        args.insert("interval".into(), Variant::Double(r.interval));
        args.insert("ease".into(), Variant::Double(r.ease));
        args.insert("late".into(), Variant::Double(r.late));
        if !r.histogram.is_empty() {
            args.insert(
                "histogram".into(),
                Variant::Map(
                    r.histogram
                        .iter()
                        .map(|(k, v)| ((*k).to_string(), Variant::Int(*v)))
                        .collect(),
                ),
            );
        }
        let out = c.command("schedule-note", &args);
        assert!(
            t(&out, "error").is_empty(),
            "{}: {}",
            r.name,
            t(&out, "message")
        );
        assert!(
            approx(out.get("interval").to_f64(), r.want_interval),
            "{}: {}",
            r.name,
            out.get("interval").to_f64()
        );
        assert!(approx(out.get("ease").to_f64(), r.want_ease), "{}", r.name);
    }
}

#[test]
fn note_bad_grade() {
    let c = open(&[("Notatka.md", "#review\n")]);
    for grade in ["again", "1", "5", "wcale", ""] {
        assert_eq!(
            t(
                &c.command("schedule-note", &params([("grade", vtext(grade))])),
                "error"
            ),
            "bad_argument",
            "{grade}"
        );
        assert_eq!(
            t(
                &c.command(
                    "review-note",
                    &params([("page", vtext("Notatka")), ("grade", vtext(grade))])
                ),
                "error"
            ),
            "bad_argument",
            "{grade}"
        );
    }
    assert_eq!(c.on_disk("Notatka.md"), "#review\n");
    assert_eq!(
        t(
            &c.command(
                "review-note",
                &params([("page", vtext("Nie ma")), ("grade", vtext("good"))])
            ),
            "error"
        ),
        "note_not_found"
    );
    let c = open(&[("Zwykła.md", "Bez tagu.\n")]);
    assert_eq!(
        t(
            &c.command(
                "review-note",
                &params([("page", vtext("Zwykła")), ("grade", vtext("good"))])
            ),
            "error"
        ),
        "not_review_note"
    );
    assert_eq!(c.on_disk("Zwykła.md"), "Bez tagu.\n");
}

// A note reviewed on 2026-11-20: its frontmatter written in the plugin's keys with every other
// byte kept — other keys, quoted values, comments, the order of the three, line endings, a BOM, no
// final line break — made when missing, malformed state a new note's.
#[test]
fn note_state() {
    let rows = [
        (
            "no frontmatter: made",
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
            "a BOM stays first",
            "\u{FEFF}#review\nTreść\n",
            "good",
            "\u{FEFF}---\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\n#review\nTreść\n",
        ),
        (
            "a rule is no frontmatter",
            "#review\n---\nTreść\n",
            "easy",
            "---\nsr-due: 2026-11-24\nsr-interval: 4\nsr-ease: 270\n---\n#review\n---\nTreść\n",
        ),
        (
            "other keys stay; the state goes last",
            "---\ntags: [review, nauka]\nautor: Żółć\n---\nTreść\n",
            "good",
            "---\ntags: [review, nauka]\nautor: Żółć\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\nTreść\n",
        ),
        (
            "an empty frontmatter",
            "---\n---\n#review\n",
            "hard",
            "---\nsr-due: 2026-11-21\nsr-interval: 1\nsr-ease: 230\n---\n#review\n",
        ),
        (
            "closed by dots",
            "---\ntags: [review]\n...\nTreść\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n...\nTreść\n",
        ),
        (
            "no final line break",
            "---\ntags: [review]\n---\nTreść",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\nTreść",
        ),
        (
            "a partial state is new; the keys go after the first",
            "---\nsr-due: 2026-11-01\ntags: [review]\n---\nTreść\n",
            "good",
            "---\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\ntags: [review]\n---\nTreść\n",
        ),
        (
            "quoted values and a comment keep their style",
            "---\ntags: [review]\nsr-due: \"2026-11-20\"\nsr-interval: 3\nsr-ease: 250 # moja\n---\nTreść\n",
            "easy",
            "---\ntags: [review]\nsr-due: \"2026-12-01\"\nsr-interval: 11\nsr-ease: 270 # moja\n---\nTreść\n",
        ),
        (
            "the plugin's other date format is read, the preferred one written",
            "---\ntags: [review]\nsr-due: 20-11-2026\nsr-interval: 3\nsr-ease: 250\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-28\nsr-interval: 8\nsr-ease: 250\n---\n",
        ),
        (
            "JavaScript's date format",
            "---\ntags: [review]\nsr-due: Fri Nov 20 2026\nsr-interval: 3\nsr-ease: 250\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-28\nsr-interval: 8\nsr-ease: 250\n---\n",
        ),
        (
            "a malformed date: a new note",
            "---\ntags: [review]\nsr-due: jutro\nsr-interval: 30\nsr-ease: 300\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\n",
        ),
        (
            "an impossible day: a new note",
            "---\ntags: [review]\nsr-due: 2026-02-30\nsr-interval: 30\nsr-ease: 300\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\n",
        ),
        (
            "an interval of 0: a new note",
            "---\ntags: [review]\nsr-due: 2026-11-10\nsr-interval: 0\nsr-ease: 300\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-11-23\nsr-interval: 3\nsr-ease: 250\n---\n",
        ),
        (
            "overdue and hard: the keys keep their order and place",
            "---\nsr-ease: 250\nsr-interval: 10\nsr-due: 2026-11-10\ntags: [review]\n---\n",
            "hard",
            "---\nsr-ease: 230\nsr-interval: 6\nsr-due: 2026-11-26\ntags: [review]\n---\n",
        ),
        (
            "the interval as the plugin read it: a number with a unit",
            "---\ntags: [review]\nsr-due: 2026-11-18\nsr-interval: 4 dni\nsr-ease: 260\n---\n",
            "good",
            "---\ntags: [review]\nsr-due: 2026-12-03\nsr-interval: 13\nsr-ease: 260\n---\n",
        ),
    ];
    for (name, before, grade, after) in rows {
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
        // Read back: the state as written, due on its day.
        let note = at(&c.cmd("notes").get("notes").to_list(), 0);
        assert_eq!(t(&note, "due"), t(&r.get("after"), "due"), "{name}");
        assert!(
            approx(
                note.get("interval").to_f64(),
                r.get("after").get("interval").to_f64()
            ),
            "{name}"
        );
    }
}

// The plugin's tags and folders to ignore (flashcardTagsToIgnore, noteTagsToIgnore,
// noteFoldersToIgnore: a folder's path or a glob): an ignored note gives no cards; a note to
// review with a tag to ignore or in such a folder is not reviewed.
#[test]
fn ignored_tags_and_folders() {
    let c = open(&[
        ("Nauka.md", "#fiszki\n\nA::B\n"),
        ("Szkic.md", "#fiszki #szkic\n\nC::D\n"),
        ("Plan.md", "#fiszki #szkic/plan\n\nE::F\n"),
        ("Archiwum/Stare.md", "#fiszki\n\nG::H\n"),
        ("Kursy/2024/Lekcja.md", "#fiszki\n\nI::J\n"),
        ("Kursy/Wstęp.md", "#fiszki\n\nK::L\n"),
        ("Do powtórki.md", "#review\n\nTreść\n"),
        ("Wstrzymana.md", "#review #wstrzymane\n\nTreść\n"),
        ("Archiwum/Powtórka.md", "#review\n\nTreść\n"),
    ]);
    assert_eq!(c.short_cards(&VariantMap::new()).len(), 6);
    let ignoring = params([
        ("tagsToIgnore", vtext("#szkic")),
        ("foldersToIgnore", texts(["Archiwum", "Kursy/*/*.md"])),
        ("noteTagsToIgnore", vtext("wstrzymane")),
    ]);
    assert_eq!(
        c.short_cards(&ignoring),
        vec!["basic 1/1 K → L", "basic 1/1 A → B"]
    );
    let notes: Vec<String> = c
        .command("notes", &ignoring)
        .get("notes")
        .to_list()
        .iter()
        .map(|n| t(n, "path"))
        .collect();
    assert_eq!(notes, vec!["Do powtórki.md"]);
    // A text of tags or folders works as a list does.
    assert_eq!(
        c.short_cards(&params([("foldersToIgnore", vtext("Archiwum, Kursy"))]))
            .len(),
        3
    );
}

// Which notes, in which order: a tag (also a sub-tag, a block's, any letter case, a tag of one's
// own), due notes by their day — the earliest first —, then new ones by path; counts; the next
// grades' intervals (load balanced over the notes' due days); the due and new counts next to the
// cards'.
#[test]
fn note_queue() {
    let note = |tag: &str, state: &str| format!("---\ntags: [{tag}]\n{state}---\nTreść\n");
    let state = |due: &str| format!("sr-due: {due}\nsr-interval: 3\nsr-ease: 250\n");
    let a = note("review", &state("2026-11-18"));
    let b = note("Review", &state("2026-11-20"));
    let cc = note("review", &state("2026-11-21"));
    let f = note("nauka", &state("2026-11-01"));
    let g = note("review", &state("2026-11-10"));
    let c = open(&[
        ("A.md", a.as_str()),
        ("B.md", b.as_str()),
        ("C.md", cc.as_str()),
        ("D.md", "Nowa notatka #review\n"),
        ("Nauka/E.md", "#review/anatomia\n\nŚledziona\n"),
        ("F.md", f.as_str()),
        ("Inna/G.md", g.as_str()),
        ("Fiszki.md", "#fiszki\n\nA::B\n"),
    ]);
    let r = c.cmd("notes");
    let order: Vec<String> = r
        .get("notes")
        .to_list()
        .iter()
        .map(|n| format!("{} {}", t(n, "path"), t(n, "status")))
        .collect();
    assert_eq!(
        order,
        vec![
            "A.md due",
            "B.md due",
            "C.md scheduled",
            "D.md new",
            "Inna/G.md due",
            "Nauka/E.md new"
        ]
    );
    let counts = r.get("counts");
    assert_eq!(counts.get("due").to_i64(), 3);
    assert_eq!(counts.get("new").to_i64(), 2);
    assert_eq!(counts.get("scheduled").to_i64(), 4);
    assert_eq!(counts.get("total").to_i64(), 6);
    assert_eq!(r.get("tags").to_string_list(), vec!["review"]);
    // To review now: due ones by day (G, A, B), then the new.
    let now_list: Vec<String> = c
        .command("notes", &params([("due", Variant::Bool(true))]))
        .get("notes")
        .to_list()
        .iter()
        .map(|n| t(n, "path"))
        .collect();
    assert_eq!(
        now_list,
        vec!["Inna/G.md", "A.md", "B.md", "D.md", "Nauka/E.md"]
    );
    // What each grade would schedule: A is two days late.
    let next = at(&r.get("notes").to_list(), 0).get("next");
    assert!(approx(next.get("good").get("interval").to_f64(), 10.0));
    assert_eq!(t(&next.get("good"), "due"), "2026-11-30");
    assert!(approx(next.get("hard").get("interval").to_f64(), 2.0));
    assert!(approx(next.get("easy").get("interval").to_f64(), 18.0));
    // The counts beside the cards'.
    let n = c.cmd("count");
    assert_eq!(n.get("notesDue").to_i64(), 3);
    assert_eq!(n.get("notesNew").to_i64(), 2);
    assert_eq!(n.get("notesTotal").to_i64(), 6);
    assert_eq!(n.get("total").to_i64(), 1); // the one card
    // The decks' entry: the note's counts, once.
    let entries: Vec<Variant> = nodes(&c.render0("decks"))
        .into_iter()
        .filter(|node| t(node, "type") == "open" && t(node, "view") == "notes")
        .collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(t(&entries[0], "label"), "Notatki do powtórki");
    let counted = nodes(&c.render0("decks"))
        .iter()
        .any(|node| t(node, "text") == "3 do powtórki · 2 nowych · 6 wszystkich");
    assert!(counted);
    // A tag of one's own (the setting): only those notes.
    let c = open(&[("X.md", "#powtórka\n"), ("Y.md", "#review\n")]);
    let total = |args: VariantMap| {
        c.command("notes", &args)
            .get("counts")
            .get("total")
            .to_i64()
    };
    assert_eq!(
        total(params([("reviewTags", vtext("#Powtórka, nauka"))])),
        1
    );
    assert_eq!(
        total(params([("reviewTags", texts(["powtórka", "review"]))])),
        2
    );
    assert_eq!(total(VariantMap::new()), 1);
    // Notes without cards: the decks show the entry alone; without either, the empty state.
    assert_eq!(
        t(&first_of_type(&c.render0("decks"), "open", ""), "view"),
        "notes"
    );
    let c = open(&[]);
    assert_eq!(
        t(&first_of_type(&c.render0("decks"), "empty", ""), "icon"),
        "layers"
    );
    assert_eq!(
        t(&first_of_type(&c.render0("notes"), "empty", ""), "title"),
        "Nie ma notatek do powtórki"
    );
}

// The plugin's openRandomNote: the next note to review drawn from the due ones (then the new
// ones), the same one however often the view is drawn; every note still comes.
#[test]
fn random_note() {
    let mut files: Vec<(String, String)> = Vec::new();
    for n in ["A", "B", "C", "D", "E", "F"] {
        let day = if n == "F" { 9 } else { 1 };
        files.push((
            format!("{n}.md"),
            format!(
                "---\ntags: [review]\nsr-due: 2026-11-1{day}\nsr-interval: 3\nsr-ease: 250\n---\nNotatka {n}\n"
            ),
        ));
    }
    files.push(("Nowa.md".into(), "#review\n\nNowa notatka\n".into()));
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let c = open(&files);
    let random = params([("openRandomNote", Variant::Bool(true))]);
    let shown = |p: &VariantMap| {
        t(
            &first_of_type(&c.render("notes", p), "markdown", ""),
            "text",
        )
    };
    assert_eq!(shown(&VariantMap::new()), "Notatka A"); // (without it: the earliest due, by path)
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..7 {
        let now = shown(&random);
        assert_eq!(shown(&random), now); // (drawn again: the same)
        seen.push(now);
        let view = c.render("notes", &random);
        let args = first_of_type(&view, "button", "skip").get("args").to_map();
        assert!(c.act2("skip", &args).ok());
    }
    // The due ones first, in some order not by path; the new one last.
    assert_eq!(seen.last().unwrap(), "#review\n\nNowa notatka");
    let mut due: Vec<String> = seen[..6].to_vec();
    let by_path: Vec<String> = ["A", "B", "C", "D", "E", "F"]
        .iter()
        .map(|n| format!("Notatka {n}"))
        .collect();
    assert_ne!(due, by_path, "{}", due.join(", "));
    due.sort();
    assert_eq!(due, by_path);
}

#[test]
fn note_session() {
    let first = "---\ntags: [review]\nsr-due: 2026-11-19\nsr-interval: 4\nsr-ease: 260\n---\n# Notatka\n\nTreść ąę\n";
    let second = "#review\n\nDruga\n";
    let c = open(&[("Notatka.md", first), ("Nowa.md", second)]);
    let mut view = c.render0("notes");
    let texts_of = |view: &Variant| -> Vec<String> {
        nodes(view)
            .iter()
            .filter(|n| t(n, "type") == "markdown")
            .map(|n| t(n, "text"))
            .collect()
    };
    assert_eq!(texts_of(&view), vec!["# Notatka\n\nTreść ąę"]);
    let mut grades = grade_nodes(&view);
    assert_eq!(grades.len(), 3);
    assert_eq!(t(&grades[0], "hint"), "2 dni");
    assert_eq!(t(&grades[1], "hint"), "12 dni");
    assert_eq!(t(&grades[2], "hint"), "18 dni");
    assert_eq!(t(&grades[1], "key"), "2");
    assert_eq!(t(&first_of_type(&view, "button", "skip"), "key"), "s");
    // Good: written, the next note shown (a new one: 1, 3 and 4 days).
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
    grades = grade_nodes(&view);
    assert_eq!(t(&grades[0], "hint"), "1 dzień");
    assert_eq!(t(&grades[1], "hint"), "3 dni");
    assert_eq!(t(&grades[2], "hint"), "4 dni");
    // Skip it: nothing left today; the skipped can be shown again.
    assert!(
        c.act2(
            "skip",
            &first_of_type(&view, "button", "skip").get("args").to_map()
        )
        .ok()
    );
    view = c.render0("notes");
    assert_eq!(
        t(&first_of_type(&view, "empty", ""), "title"),
        "Notatki na dziś przejrzane"
    );
    assert!(c.act2("unskip", &VariantMap::new()).ok());
    view = c.render0("notes");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "#review\n\nDruga"
    );
    // Undo the first grade (a button of the done view too): the note as it was.
    assert!(c.act2("undo", &VariantMap::new()).ok());
    assert_eq!(c.on_disk("Notatka.md"), first);
    view = c.render0("notes");
    assert_eq!(
        t(&first_of_type(&view, "markdown", ""), "text"),
        "# Notatka\n\nTreść ąę"
    );
    // Grade a new note: its frontmatter is made; undone, the note is as it was again.
    assert!(
        c.act2(
            "skip",
            &first_of_type(&view, "button", "skip").get("args").to_map()
        )
        .ok()
    );
    view = c.render0("notes");
    assert!(
        c.act2("grade", &grade_nodes(&view)[2].get("args").to_map())
            .ok()
    );
    assert!(
        c.on_disk("Nowa.md")
            .starts_with("---\nsr-due: 2026-11-24\nsr-interval: 4\nsr-ease: 270\n---\n#review\n")
    );
    assert!(c.act2("undo", &VariantMap::new()).ok());
    assert_eq!(c.on_disk("Nowa.md"), second);
    // The header changed meanwhile (another device): the grade is refused, nothing written.
    assert!(c.act2("unskip", &VariantMap::new()).ok());
    view = c.render0("notes");
    let stale = grade_nodes(&view)[0].get("args").to_map();
    let edited = first.replace("sr-ease: 260", "sr-ease: 300");
    c.write("Notatka.md", edited.as_str());
    let r = c.act2("grade", &stale);
    assert!(r.ok());
    assert_eq!(t(&r.value, "tone"), "warning");
    assert_eq!(c.on_disk("Notatka.md"), edited);
}

// A long note is drawn in chunks cut at blank lines (never inside a code fence), the rest of a
// very long one is left to the editor.
#[test]
fn note_chunks() {
    let mut body = String::new();
    for i in 0..400 {
        body.push_str(&format!(
            "Akapit numer {i} ma trochę tekstu, żeby zająć miejsce w notatce.\n\n"
        ));
    }
    let long = format!("#review\n\n{body}");
    let c = open(&[("Długa.md", long.as_str())]);
    let mut chunks = 0;
    let mut size = 0;
    for n in nodes(&c.render0("notes")) {
        if t(&n, "type") == "markdown" {
            chunks += 1;
            let len = t(&n, "text").chars().count();
            size += len;
            assert!(len < 3300, "{len}");
        }
    }
    assert!(chunks > 7, "{chunks}");
    assert!(size > body.chars().count() * 9 / 10);
    // A fence with blank lines inside stays whole.
    let mut fenced = String::from("#review\n\n```\n");
    for i in 0..400 {
        fenced.push_str(&format!("kod {i}\n\n"));
    }
    fenced.push_str("```\n\nKoniec\n");
    let c = open(&[("Kod.md", fenced.as_str())]);
    let texts_found: Vec<String> = nodes(&c.render0("notes"))
        .iter()
        .filter(|n| t(n, "type") == "markdown")
        .map(|n| t(n, "text"))
        .collect();
    assert_eq!(texts_found.len(), 2);
    assert!(
        texts_found[0].starts_with("#review\n\n```\nkod 0")
            && texts_found[0].trim().ends_with("```")
    );
    assert_eq!(texts_found[1], "Koniec");
    // Very long: cut, with a line saying so.
    let mut huge = String::from("#review\n\n");
    for i in 0..2500 {
        huge.push_str(&format!("Akapit {i} — {}\n\n", "x".repeat(60)));
    }
    let c = open(&[("Ogromna.md", huge.as_str())]);
    let cut = nodes(&c.render0("notes"))
        .iter()
        .any(|n| t(n, "text") == "Dalsza część notatki jest w edytorze.");
    assert!(cut);
}

// Many cards: counted and drawn within the time limit (the decks of 5000 cards on 100 pages),
// drawn again after another note changed (the deck pages not parsed again).
#[test]
fn many_cards() {
    let mut files: Vec<(String, String)> = Vec::new();
    for p in 0..100 {
        let mut note = format!("#fiszki/talia{}\n\n", p % 8);
        for i in 0..50 {
            if i % 3 == 0 {
                note.push_str(&format!(
                    "pytanie {p} {i}::odpowiedź <!--SR:!2026-11-{},4,250-->\n",
                    10 + i % 15
                ));
            } else {
                note.push_str(&format!("pytanie {p} {i}::odpowiedź\n"));
            }
        }
        files.push((format!("Talie/{p}.md"), note));
    }
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let c = open(&files);
    // A wall clock here (the C++ counts the thread's CPU time): five times the C++'s bound.
    let timer = Instant::now();
    let n = c.cmd("count");
    let first = timer.elapsed().as_millis();
    assert_eq!(n.get("total").to_i64(), 5000);
    assert!(!is_empty(&first_of_type(&c.render0("decks"), "stats", "")));
    assert!(!is_empty(&first_of_type(
        &c.render0("review"),
        "markdown",
        ""
    )));
    c.write("Inna.md", "- zmiana\n");
    let timer = Instant::now();
    assert_eq!(c.cmd("count").get("total").to_i64(), 5000);
    let again = timer.elapsed().as_millis();
    assert!(!is_empty(&first_of_type(&c.render0("decks"), "stats", "")));
    eprintln!("5000 cards counted in {first} ms, again after another note changed in {again} ms");
    assert!(first < WORK_MS, "{first}");
    assert!(again < WORK_MS, "{again}");
}
