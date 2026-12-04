//! The port of `tests/core/fsrsfit/tst_fsrsfit.cpp`: the review log's lines (Polish and English,
//! malformed ones), the log's pages, FSRS-6's formulas against py-fsrs's and fsrs-rs's reference
//! sequences, the bounds, the log loss, and fits to simulated learners (the same mt19937 streams
//! as the C++ test, so the same logs).

use brulion_fsrsfit::*;

const DAY: i64 = 1440;

/// `QCOMPARE` on doubles and `qFuzzyCompare`: equal to 12 significant digits.
fn fuzzy(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() * 1e12 <= a.abs().min(b.abs())
}

macro_rules! assert_fuzzy {
    ($a:expr, $b:expr) => {{
        let (a, b): (f64, f64) = ($a, $b);
        assert!(fuzzy(a, b), "{a} != {b}");
    }};
}

/// std::mt19937 (its raw 32-bit numbers: the same on every platform as in the C++ test).
struct Mt19937 {
    mt: [u32; 624],
    index: usize,
}

impl Mt19937 {
    fn new(seed: u32) -> Self {
        let mut mt = [0u32; 624];
        mt[0] = seed;
        for i in 1..624 {
            mt[i] = 1_812_433_253u32
                .wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        Self { mt, index: 624 }
    }

    fn next_u32(&mut self) -> u32 {
        if self.index >= 624 {
            for i in 0..624 {
                let y = (self.mt[i] & 0x8000_0000) | (self.mt[(i + 1) % 624] & 0x7fff_ffff);
                let mag = if y & 1 != 0 { 0x9908_b0df } else { 0 };
                self.mt[i] = self.mt[(i + 397) % 624] ^ (y >> 1) ^ mag;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }
}

#[test]
fn mt19937_is_the_standard_one() {
    // C++11 [rand.predef]: the 10000th number of a default-constructed mt19937 (seed 5489).
    let mut generator = Mt19937::new(5489);
    let mut last = 0;
    for _ in 0..10_000 {
        last = generator.next_u32();
    }
    assert_eq!(last, 4_123_659_995);
}

/// A learner whose memory follows FSRS-6 with `truth`: `cards` cards, each first graded Good (or
/// Easy, Hard, Again as drawn), then reviewed at the interval of 90 % recall (± a third, drawn),
/// recalled with the probability `truth` predicts (Hard, Good or Easy as drawn), forgotten else.
fn simulate(
    truth: &Weights,
    cards: i32,
    reviews_each: i32,
    seed: u32,
    first_grade: i32,
) -> Vec<Review> {
    let mut generator = Mt19937::new(seed);
    let mut uniform = move || f64::from(generator.next_u32()) / 4_294_967_296.0;
    let mut out = Vec::new();
    for c in 0..cards {
        let id = format!("karta-{c}");
        let mut at = 1000 * DAY + i64::from(c) * 7;
        let first = uniform();
        let mut grade = if first_grade != 0 {
            first_grade
        } else if first < 0.1 {
            1
        } else if first < 0.2 {
            2
        } else if first < 0.9 {
            3
        } else {
            4
        };
        out.push(Review {
            card: id.clone(),
            minute: at,
            grade,
            state: 0,
        });
        let mut m = next(truth, None, grade, 0.0);
        for _ in 1..reviews_each {
            // The interval of 90 % recall: (1 + factor t / s)^decay = 0.9 ⇔ t = s.
            let days = (m.stability * (0.67 + 0.66 * uniform())).round().max(1.0);
            at += days as i64 * DAY;
            let recalled = uniform() < retrievability(truth, days, m.stability);
            let how = uniform();
            grade = if !recalled {
                1
            } else if how < 0.15 {
                2
            } else if how < 0.9 {
                3
            } else {
                4
            };
            out.push(Review {
                card: id.clone(),
                minute: at,
                grade,
                state: 2,
            });
            m = next(truth, Some(&m), grade, days);
        }
    }
    out
}

/// Fewer steps than the app takes (the tests run unoptimised).
fn quick() -> Options {
    Options {
        iterations: 120,
        ..Options::default()
    }
}

/// The default parameters with the initial stabilities (w0 … w3) times `factor`.
fn with_first_stabilities(factor: f64) -> Weights {
    let mut w = DEFAULT_WEIGHTS;
    for x in w.iter_mut().take(4) {
        *x *= factor;
    }
    w
}

/// Does `fitted` predict the recall `days` after a card's first Good at most half as far from
/// `truth`'s as the defaults do?
fn nearer_the_truth(fitted: &Weights, truth: &Weights, days: f64) -> bool {
    let recall = |w: &Weights| retrievability(w, days, next(w, None, 3, 0.0).stability);
    (recall(fitted) - recall(truth)).abs() < (recall(&DEFAULT_WEIGHTS) - recall(truth)).abs() / 2.0
}

fn review(card: &str, minute: i64, grade: i32, state: i32) -> Review {
    Review {
        card: card.to_owned(),
        minute,
        grade,
        state,
    }
}

/// `QDate(2026, 11, 20).toJulianDay()`.
const JD_2026_11_20: i64 = 2_461_365;

#[test]
fn log_lines() {
    let day = JD_2026_11_20 * DAY;
    let rows: &[(&str, &str, &str, i64, i32, i32)] = &[
        (
            "polish",
            "- 2026-11-20 18:30 dobrze · nowa · Stolica Peru",
            "Stolica Peru",
            day + 18 * 60 + 30,
            3,
            0,
        ),
        (
            "english",
            "- 2026-11-20 08:05 again · review · żółw",
            "żółw",
            day + 8 * 60 + 5,
            1,
            2,
        ),
        (
            "its id",
            "- 2026-11-20 8:05 łatwe · powtórka · Źdźbło trawy… <!--3fa2b1c0-->",
            "3fa2b1c0",
            day + 8 * 60 + 5,
            4,
            2,
        ),
        (
            "capitals, a star",
            "* 2026-11-20 23:59 Trudne · Ponowna · Gęś",
            "Gęś",
            day + 23 * 60 + 59,
            2,
            3,
        ),
        (
            "without diacritics",
            "- 2026-11-20 10:00 latwe · powtorka · x",
            "x",
            day + 600,
            4,
            2,
        ),
        (
            "learning",
            "- 2026-11-20 10:00 hard · learning · y",
            "y",
            day + 600,
            2,
            1,
        ),
        (
            "the page's title",
            "Powtórki fiszek: 2026-11. Każdy wiersz to jedna ocena.",
            "",
            -1,
            0,
            0,
        ),
        (
            "an unknown grade",
            "- 2026-11-20 10:00 świetnie · nowa · z",
            "",
            -1,
            0,
            0,
        ),
        (
            "an unknown state",
            "- 2026-11-20 10:00 dobrze · stara · z",
            "",
            -1,
            0,
            0,
        ),
        ("no date", "- dobrze · nowa · z", "", -1, 0, 0),
        (
            "a date that is none",
            "- 2026-02-30 10:00 dobrze · nowa · z",
            "",
            -1,
            0,
            0,
        ),
        (
            "a time that is none",
            "- 2026-11-20 25:00 dobrze · nowa · z",
            "",
            -1,
            0,
            0,
        ),
        (
            "no card",
            "- 2026-11-20 10:00 dobrze · nowa · ",
            "",
            -1,
            0,
            0,
        ),
        (
            "an empty comment",
            "- 2026-11-20 10:00 dobrze · nowa · Peru <!---->",
            "Peru <!---->",
            day + 600,
            3,
            0,
        ),
    ];
    for &(name, line, card, minute, grade, state) in rows {
        let got = parse_log(&format!("Tytuł\r\n\r\n{line}\r\n"));
        if minute < 0 {
            assert!(got.is_empty(), "{name}: {got:?}");
            continue;
        }
        assert_eq!(got, vec![review(card, minute, grade, state)], "{name}");
    }
}

#[test]
fn log_lines_qt_specifics() {
    // PCRE2's \s and \d are ASCII (no Unicode properties): a no-break space separates nothing and
    // an Arabic-Indic digit is no digit.
    assert!(parse_log("-\u{a0}2026-11-20 10:00 dobrze · nowa · z").is_empty());
    assert!(parse_log("- ٢٠٢٦-11-20 10:00 dobrze · nowa · z").is_empty());
    // … but a vertical tab and a form feed are white space.
    assert_eq!(
        parse_log("\x0b-\x0c2026-11-20 10:00 dobrze · nowa · z\x0b").len(),
        1
    );
    // Year 0 is no QDate; 29 February only in leap years.
    assert!(parse_log("- 0000-01-01 10:00 dobrze · nowa · z").is_empty());
    assert!(parse_log("- 2025-02-29 10:00 dobrze · nowa · z").is_empty());
    assert_eq!(parse_log("- 2024-02-29 10:00 dobrze · nowa · z").len(), 1);
    assert!(parse_log("- 1900-02-29 10:00 dobrze · nowa · z").is_empty());
    assert_eq!(parse_log("- 2000-02-29 10:00 dobrze · nowa · z").len(), 1);
    // QDate's Julian days: 1 January 2000 and 0001-01-01.
    assert_eq!(
        parse_log("- 2000-01-01 00:00 dobrze · nowa · z")[0].minute,
        2_451_545 * DAY
    );
    assert_eq!(
        parse_log("- 0001-01-01 00:01 dobrze · nowa · z")[0].minute,
        1_721_426 * DAY + 1
    );
    // Upper-case Polish letters lower to the words.
    assert_eq!(
        parse_log("- 2026-11-20 10:00 ŁATWE · POWTÓRKA · z")[0].grade,
        4
    );
}

#[test]
fn log_pages() {
    assert!(is_log_path("Fiszki/Powtórki 2026-11.md"));
    assert!(is_log_path("Flashcards/Reviews 2025-01.md"));
    assert!(!is_log_path("Fiszki/Powtórki 2026-11.txt"));
    assert!(!is_log_path("Nauka/Fiszki/Powtórki 2026-11.md"));
    assert!(!is_log_path("Fiszki/Powtórki listopad.md"));
    assert!(!is_log_path("Fiszki/Słówka.md"));
    // PCRE2's `$` before a final newline, as the C++ matches it.
    assert!(is_log_path("Fiszki/Powtórki 2026-11.md\n"));
    assert!(!is_log_path("Fiszki/Powtórki 2026-11.md\n\n"));
}

#[test]
fn parse_log_keeps_its_order() {
    let got = parse_log(
        "- 2026-11-21 10:00 dobrze · powtórka · b\n- 2026-11-20 10:00 znowu · nowa · a\n",
    );
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].card, "b");
    assert_eq!(got[1].card, "a");
}

// FSRS-6 as the flashcards extension computes it (py-fsrs 6.3.3's formulas and defaults).
#[test]
fn formulas() {
    let w = default_weights();
    let good = next(w, None, 3, 0.0);
    assert_eq!(good.stability, 2.3065);
    assert_fuzzy!(good.difficulty, 6.4133 - (0.8334f64 * 2.0).exp() + 1.0);
    assert_eq!(next(w, None, 1, 0.0).stability, 0.212);
    assert_eq!(next(w, None, 4, 0.0).stability, 8.2956);
    assert_eq!(next(w, None, 4, 0.0).difficulty, 1.0); // (clamped)
    // Recall is 90 % at the stability, more before, less after.
    assert_fuzzy!(retrievability(w, 2.3065, 2.3065), 0.9);
    assert!(retrievability(w, 1.0, 2.3065) > 0.9);
    assert!(retrievability(w, 10.0, 2.3065) < 0.9);
    // A Good three days later: py-fsrs's next_recall_stability.
    let r = retrievability(w, 3.0, good.stability);
    let s = good.stability
        * (1.0
            + 1.8722f64.exp()
                * (11.0 - good.difficulty)
                * good.stability.powf(-0.1666)
                * (((1.0 - r) * 0.796).exp() - 1.0));
    let after = next(w, Some(&good), 3, 3.0);
    assert_fuzzy!(after.stability, s);
    // Again: the smaller of the long- and the short-term forgetting stability.
    let lapse = next(w, Some(&after), 1, 20.0);
    assert!(lapse.stability < after.stability);
    assert!(lapse.difficulty > after.difficulty);
    // The same day: the short-term formula (a Good never lowers it).
    let same_day = next(w, Some(&good), 3, 0.0);
    assert_fuzzy!(
        same_day.stability,
        good.stability * 1.0f64.max((0.5425f64 * 0.0912).exp() * 2.3065f64.powf(-0.0658))
    );
}

// py-fsrs test_review_card: Good ×6, Again ×2, Good ×5, each at the due of the one before.
#[test]
fn reference_sequence() {
    let grades = [3, 3, 3, 3, 3, 3, 1, 1, 3, 3, 3, 3, 3];
    let intervals = [
        0.0, 2.0, 11.0, 46.0, 163.0, 498.0, 0.0, 0.0, 2.0, 4.0, 7.0, 12.0, 21.0,
    ];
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
    let mut m = Memory::default();
    for i in 0..grades.len() {
        let before = (i > 0).then_some(m);
        m = next(
            default_weights(),
            before.as_ref(),
            grades[i],
            if i == 0 { 0.0 } else { intervals[i - 1] },
        );
        assert!((m.stability - sd[i].0).abs() < 1e-6, "{i}: {}", m.stability);
        assert!(
            (m.difficulty - sd[i].1).abs() < 1e-6,
            "{i}: {}",
            m.difficulty
        );
    }
}

// fsrs-rs test_memory_state: Again, then Good 0, 1, 3, 8 and 21 days after the review before.
#[test]
fn reference_memory_state() {
    let mut m = next(default_weights(), None, 1, 0.0);
    for days in [0.0, 1.0, 3.0, 8.0, 21.0] {
        m = next(default_weights(), Some(&m), 3, days);
    }
    assert!((m.stability - 53.62691).abs() < 1e-4, "{}", m.stability);
    assert!((m.difficulty - 6.3574867).abs() < 1e-4, "{}", m.difficulty);
}

// Hard and Easy after a first Good, three days later: py-fsrs's factors w15 and w16; Hard's
// first difficulty; a grade out of 1 … 4 is the nearest.
#[test]
fn hard_and_easy() {
    let w = default_weights();
    let good = next(w, None, 3, 0.0);
    let r = retrievability(w, 3.0, good.stability);
    let grow = 1.8722f64.exp()
        * (11.0 - good.difficulty)
        * good.stability.powf(-0.1666)
        * (((1.0 - r) * 0.796).exp() - 1.0);
    assert_fuzzy!(
        next(w, Some(&good), 2, 3.0).stability,
        good.stability * (1.0 + grow * 0.6014)
    );
    assert_fuzzy!(
        next(w, Some(&good), 4, 3.0).stability,
        good.stability * (1.0 + grow * 1.8729)
    );
    assert!((next(w, None, 2, 0.0).difficulty - 5.11217071).abs() < 1e-7);
    assert_eq!(next(w, None, 9, 0.0).stability, 8.2956);
    assert_eq!(next(w, None, -3, 0.0).stability, 0.212);
}

// The clamps and the short-term bounds.
#[test]
fn bounds() {
    let w = default_weights();
    let good = next(w, None, 3, 0.0);
    assert_eq!(next(w, Some(&good), 2, 0.0).stability, good.stability);
    let easy = next(w, None, 4, 0.0);
    assert_eq!(next(w, Some(&easy), 4, 0.0).difficulty, 1.0);
    assert_eq!(next(w, Some(&easy), 4, 8.0).difficulty, 1.0);
    let again = next(w, None, 1, 0.0);
    let r = retrievability(w, 1.0, again.stability);
    let long_term = 1.4835
        * again.difficulty.powf(-0.0614)
        * ((again.stability + 1.0).powf(0.2629) - 1.0)
        * ((1.0 - r) * 1.6483).exp();
    let short_term = again.stability / (0.5425f64 * 0.0912).exp();
    assert_fuzzy!(
        next(w, Some(&again), 1, 1.0).stability,
        0.001f64.max(long_term.min(short_term))
    );
}

#[test]
fn clipped_keeps_the_bounds() {
    let mut w = [1e9; PARAM_COUNT];
    let mut c = clipped(&w);
    assert_eq!(c[0], 100.0);
    assert_eq!(c[4], 10.0);
    assert_eq!(c[7], 0.75);
    assert_eq!(c[20], 0.8);
    w = [-1e9; PARAM_COUNT];
    c = clipped(&w);
    assert_eq!(c[0], 0.001);
    assert_eq!(c[4], 1.0);
    assert_eq!(c[16], 1.0);
    assert_eq!(c[19], 0.01);
    assert_eq!(c[20], 0.1);
    w = [f64::NAN; PARAM_COUNT];
    assert_eq!(clipped(&w), DEFAULT_WEIGHTS);
    assert_eq!(clipped(&DEFAULT_WEIGHTS), DEFAULT_WEIGHTS);
}

#[test]
fn log_loss_of_one_card() {
    // A new card graded Good, then recalled three days later, then forgotten ten days after.
    let log = [
        review("a", 0, 3, 0),
        review("a", 3 * DAY + 30, 3, 2),
        review("a", 13 * DAY + 30, 1, 2),
    ];
    let w = default_weights();
    let m1 = next(w, None, 3, 0.0);
    let r1 = retrievability(w, 3.0, m1.stability);
    let m2 = next(w, Some(&m1), 3, 3.0);
    let r2 = retrievability(w, 10.0, m2.stability);
    assert_fuzzy!(log_loss(&log, w), (-r1.ln() - (1.0 - r2).ln()) / 2.0);
}

#[test]
fn log_loss_leaves_out_what_it_cannot_score() {
    let w = default_weights();
    // Reviews on the card's first day: they move its memory, nothing is predicted.
    assert_eq!(
        log_loss(
            &[
                review("a", 0, 3, 0),
                review("a", 10, 3, 1),
                review("a", 600, 1, 1)
            ],
            w
        ),
        0.0
    );
    // … only the reviews a day or more apart count, and each once.
    let scored = vec![review("a", 0, 3, 0), review("a", 3 * DAY, 3, 2)];
    let mut with_same_day = scored.clone();
    with_same_day.push(review("a", 3 * DAY + 30, 3, 2));
    assert_fuzzy!(log_loss(&with_same_day, w), log_loss(&scored, w));
    // A card first seen in review (the log began after it): its state is unknown.
    assert_eq!(
        log_loss(&[review("b", 0, 3, 2), review("b", 5 * DAY, 3, 2)], w),
        0.0
    );
    // The log's order does not matter, its cards' minutes do.
    let log = [
        review("a", 0, 3, 0),
        review("b", 0, 4, 0),
        review("a", 4 * DAY, 1, 2),
        review("b", 9 * DAY, 3, 2),
    ];
    let shuffled = [
        log[3].clone(),
        log[1].clone(),
        log[2].clone(),
        log[0].clone(),
    ];
    assert_fuzzy!(log_loss(&shuffled, w), log_loss(&log, w));
    assert!(log_loss(&log, w) > 0.0);
}

#[test]
fn fits_a_learner_who_remembers_longer() {
    // Their first memories last three times as long as the defaults say.
    let truth = with_first_stabilities(3.0);
    let log = simulate(&truth, 250, 4, 7, 0);
    let r = fit(&log, &DEFAULT_WEIGHTS, &quick());
    assert!(r.fitted);
    assert_eq!(r.cards, 250);
    assert_eq!(r.reviews, 750);
    assert!(
        r.loss_after < r.loss_before - 0.01,
        "{} → {}",
        r.loss_before,
        r.loss_after
    );
    assert_fuzzy!(r.loss_before, log_loss(&log, &DEFAULT_WEIGHTS));
    assert_fuzzy!(r.loss_after, log_loss(&log, &r.weights));
    // The recall a week after a first Good, as predicted: much nearer the truth.
    assert!(
        nearer_the_truth(&r.weights, &truth, 7.0),
        "{}",
        r.weights[2]
    );
    assert_eq!(clipped(&r.weights), r.weights);
}

// Every card first forgotten (Again), and remembered five times as long as the defaults say
// after it: Again's first stability (w0) moves up.
#[test]
fn fits_the_first_again() {
    let mut truth = DEFAULT_WEIGHTS;
    truth[0] *= 5.0;
    let r = fit(&simulate(&truth, 250, 3, 13, 1), &DEFAULT_WEIGHTS, &quick());
    assert!(r.fitted);
    assert!(r.weights[0] > 1.5 * DEFAULT_WEIGHTS[0], "{}", r.weights[0]);
}

#[test]
fn fits_a_learner_who_forgets_sooner() {
    let truth = with_first_stabilities(0.3);
    let log = simulate(&truth, 250, 4, 11, 0);
    let r = fit(&log, &DEFAULT_WEIGHTS, &quick());
    assert!(r.fitted);
    assert!(r.loss_after < r.loss_before - 0.01);
    assert!(
        nearer_the_truth(&r.weights, &truth, 2.0),
        "{}",
        r.weights[2]
    );
}

#[test]
fn a_log_that_fits_the_start_moves_it_little() {
    let log = simulate(&DEFAULT_WEIGHTS, 250, 4, 3, 0);
    let r = fit(&log, &DEFAULT_WEIGHTS, &quick());
    assert!(r.loss_after <= r.loss_before);
    assert!(
        (r.weights[2] - DEFAULT_WEIGHTS[2]).abs() < 1.5,
        "{}",
        r.weights[2]
    );
}

#[test]
fn too_few_reviews_keep_the_start() {
    let start = with_first_stabilities(2.0);
    let log = simulate(&DEFAULT_WEIGHTS, 10, 4, 5, 0); // 30 scored
    let r = fit(&log, &start, &Options::default());
    assert!(!r.fitted);
    assert_eq!(r.weights, start);
    assert_eq!(r.reviews, 30);
    assert_eq!(r.loss_after, r.loss_before);
    // Exactly as many as needed: fitted.
    let o = Options {
        min_reviews: 30,
        ..quick()
    };
    assert!(fit(&log, &start, &o).fitted);
    let none = fit(&[], &start, &Options::default());
    assert!(!none.fitted);
    assert_eq!(none.cards, 0);
    assert_eq!(none.loss_before, 0.0);
}

#[test]
fn start_outside_the_bounds_is_clipped() {
    let mut start = DEFAULT_WEIGHTS;
    start[20] = 5.0;
    let r = fit(&[], &start, &Options::default());
    assert_eq!(r.weights[20], 0.8);
}

#[test]
fn the_newest_reviews_beyond_the_limit() {
    // Cards reviewed one after another: the last ten's reviews are the newest forty.
    let mut log = simulate(&DEFAULT_WEIGHTS, 100, 4, 9, 0);
    for r in &mut log {
        let n: i64 = r.card[6..].parse().expect("karta-N");
        r.minute += n * 100_000 * DAY;
    }
    let mut o = Options {
        max_reviews: 40,
        min_reviews: 1,
        iterations: 5,
        ..Options::default()
    };
    let r = fit(&log, &DEFAULT_WEIGHTS, &o);
    assert_eq!(r.cards, 10);
    assert_eq!(r.reviews, 30);
    o.max_reviews = 0;
    assert_eq!(fit(&log, &DEFAULT_WEIGHTS, &o).cards, 0);
}

#[test]
fn hostile_values_stay_finite() {
    // Years between reviews, the same minute twice, minutes before the first.
    let mut log = Vec::new();
    for c in 0..40 {
        let id = c.to_string();
        log.push(review(&id, 0, 1 + c % 4, 0));
        log.push(review(&id, 0, 1, 1));
        log.push(review(&id, 1 << 40, 3, 2));
        log.push(review(&id, -5 * DAY, 4, 2));
        log.push(review(&id, (1 << 40) + 2 * DAY, 1 + (c / 4) % 4, 2));
    }
    let o = Options {
        min_reviews: 1,
        iterations: 50,
        ..Options::default()
    };
    let r = fit(&log, &DEFAULT_WEIGHTS, &o);
    assert!(r.weights.iter().all(|x| x.is_finite()));
    assert!(r.loss_after.is_finite());
    assert_eq!(clipped(&r.weights), r.weights);
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn parse_log_never_panics(text in "\\PC{0,120}") {
            for r in parse_log(&text) {
                prop_assert!((1..=4).contains(&r.grade));
                prop_assert!((0..=3).contains(&r.state));
                prop_assert!(!r.card.is_empty());
            }
        }

        #[test]
        fn generated_lines_parse_back(
            year in 1i64..=9999, month in 1i64..=12, day in 1i64..=28, hour in 0i64..24,
            minute in 0i64..60, grade in 0usize..9, state in 0usize..9,
            card in "[a-zA-ZąćęłńóśźżĄĆĘŁŃÓŚŹŻ0-9 ]{0,20}[a-zA-Ząćęłńóśźż]",
        ) {
            const GRADES: [(&str, i32); 9] = [("again", 1), ("hard", 2), ("good", 3), ("easy", 4),
                ("znowu", 1), ("trudne", 2), ("dobrze", 3), ("łatwe", 4), ("latwe", 4)];
            const STATES: [(&str, i32); 9] = [("new", 0), ("learning", 1), ("review", 2),
                ("relearning", 3), ("nowa", 0), ("nauka", 1), ("powtórka", 2), ("powtorka", 2),
                ("ponowna", 3)];
            let line = format!("- {year:04}-{month:02}-{day:02} {hour}:{minute:02} {} · {} · {card}",
                GRADES[grade].0, STATES[state].0);
            let got = parse_log(&line);
            prop_assert_eq!(got.len(), 1);
            prop_assert_eq!(got[0].grade, GRADES[grade].1);
            prop_assert_eq!(got[0].state, STATES[state].1);
            prop_assert_eq!(&got[0].card, card.trim());
        }

        #[test]
        fn next_stays_in_bounds(grades in proptest::collection::vec(1i32..=4, 1..12),
                                gaps in proptest::collection::vec(0u32..400, 12)) {
            let mut m: Option<Memory> = None;
            for (i, &g) in grades.iter().enumerate() {
                let next_m = next(&DEFAULT_WEIGHTS, m.as_ref(), g, f64::from(gaps[i]));
                prop_assert!(next_m.stability >= 0.001 && next_m.stability.is_finite());
                prop_assert!((1.0..=10.0).contains(&next_m.difficulty));
                m = Some(next_m);
            }
        }
    }
}
