//! `tests/core/speech/tst_speech_live.cpp`, every function and row, the half about text while
//! recording (`live.h`): the windows due a step at a time, growing until long enough, then kept —
//! all their segments but one cut at the window's end, which the next window hears again —, a
//! window of one segment kept whole with an overlap and the word repeated at the seam dropped,
//! silence kept as nothing, a window the recording moved past ignored, a recognizer far behind
//! (the oldest never heard live), the longest window, too little to hear; the tail a small field
//! shows; Whisper's loops (a phrase again and again) said once.

use brulion_speech::{
    LiveRules, LiveWindows, Segment, Window, text_tail, without_loops, without_repeat,
};

/// `ms` of a quiet tone at 1000 samples a second (one sample a millisecond: the arithmetic stays
/// readable).
fn sound(ms: usize) -> Vec<f32> {
    vec![0.1; ms]
}

fn seg(start: i64, end: i64, text: &str) -> Segment {
    Segment::new(start, end, text)
}

#[test]
fn windows_grow_then_are_kept() {
    let mut live = LiveWindows::new(1000);
    assert_eq!(live.sample_rate(), 1000);
    live.append(&sound(2999));
    assert!(!live.due());
    live.append(&sound(1));
    assert!(live.due());
    assert_eq!(live.recorded_ms(), 3000);

    let mut w = live.take();
    assert_eq!(w.from, 0);
    assert_eq!(w.to, 3000);
    assert_eq!(w.samples.len(), 3000);
    assert!(!w.closing);
    assert!(!live.due()); // (taken: the next one a step later)
    live.heard(&w, &[seg(0, 2800, " Dzień dobry")]);
    assert_eq!(live.tentative(), "Dzień dobry");
    assert_eq!(live.committed(), "");
    assert_eq!(live.text(), "Dzień dobry");

    // The same window, longer: its text replaces the one before.
    live.append(&sound(3000));
    assert!(live.due());
    w = live.take();
    assert_eq!(w.from, 0);
    assert_eq!(w.to, 6000);
    assert!(!w.closing);
    live.heard(
        &w,
        &[
            seg(0, 2500, "Dzień dobry,"),
            seg(2500, 5900, "dziś omówimy"),
        ],
    );
    assert_eq!(live.text(), "Dzień dobry, dziś omówimy");

    // Ten seconds: kept — but the last segment reaches the end (a word may be cut there): heard
    // again by the next window.
    live.append(&sound(4000));
    w = live.take();
    assert_eq!(w.to, 10000);
    assert!(w.closing);
    live.heard(
        &w,
        &[
            seg(0, 2500, "Dzień dobry,"),
            seg(2500, 6000, "dziś omówimy plan"),
            seg(6000, 10000, "na jut"),
        ],
    );
    assert_eq!(live.committed(), "Dzień dobry, dziś omówimy plan");
    assert_eq!(live.tentative(), "");
    assert_eq!(
        live.committed_segments(),
        [
            seg(0, 2500, "Dzień dobry,"),
            seg(2500, 6000, "dziś omówimy plan")
        ]
    );
    assert!(!live.due());

    live.append(&sound(3000));
    assert!(live.due());
    w = live.take();
    assert_eq!(w.from, 6000);
    assert_eq!(w.to, 13000);
    assert_eq!(w.samples.len(), 7000);
    assert!(!w.closing);
    live.heard(
        &w,
        &[seg(0, 1500, "na jutro."), seg(1500, 6800, "Żółwie też.")],
    );
    assert_eq!(
        live.text(),
        "Dzień dobry, dziś omówimy plan na jutro. Żółwie też."
    );
}

#[test]
fn one_segment_kept_whole_and_the_seam() {
    let mut live = LiveWindows::new(1000);
    live.append(&sound(10000));
    let mut w = live.take();
    assert!(w.closing);
    live.heard(&w, &[seg(0, 9990, "Kupić mleko")]);
    assert_eq!(live.committed(), "Kupić mleko");
    // The next window starts a moment before the end (the overlap) …
    live.append(&sound(3000));
    w = live.take();
    assert_eq!(w.from, 9800);
    assert_eq!(w.to, 13000);
    // … and the word heard twice there counts once.
    live.heard(&w, &[seg(0, 3000, "Mleko i chleb")]);
    assert_eq!(live.text(), "Kupić mleko i chleb");
}

#[test]
fn silence_is_kept_as_nothing() {
    let mut live = LiveWindows::new(1000);
    live.append(&sound(12000));
    let w = live.take();
    assert_eq!(w.to, 12000);
    assert!(w.closing);
    live.heard(&w, &[seg(0, 12000, "[BLANK_AUDIO]")]);
    assert_eq!(live.text(), "");
    live.append(&sound(3000));
    assert_eq!(live.take().from, 11800);
}

#[test]
fn a_window_left_behind_is_ignored() {
    let mut live = LiveWindows::new(1000);
    live.append(&sound(4000));
    let first = live.take();
    let mut other = first.clone();
    other.from = 500;
    live.heard(&other, &[seg(0, 1000, "nie ten")]);
    assert_eq!(live.text(), "");
    live.heard(&first, &[seg(0, 1000, "ten")]);
    assert_eq!(live.text(), "ten");
    // Nothing heard: no window at all.
    live.heard(&Window::default(), &[seg(0, 1000, "nic")]);
    assert_eq!(live.text(), "ten");
}

#[test]
fn times_past_the_end_are_the_end() {
    let mut live = LiveWindows::new(1000);
    live.append(&sound(10000));
    let w = live.take();
    live.heard(&w, &[seg(-50, 4000, "Raz."), seg(4000, 30000, "Dwa.")]);
    // (The second reaches the end: heard again next time.)
    assert_eq!(live.committed_segments(), [seg(0, 4000, "Raz.")]);
    live.append(&sound(1000));
    assert_eq!(live.take().from, 4000);
}

#[test]
fn far_behind() {
    // A recognizer that never came back: what waited longest is never heard live.
    let mut live = LiveWindows::new(1000);
    live.append(&sound(59000));
    live.append(&sound(11000));
    let w = live.take();
    assert_eq!(w.from, 45000);
    assert_eq!(w.to, 70000);
    assert!(w.closing);
    assert_eq!(w.samples.len(), 25000);
}

#[test]
fn the_longest_window() {
    let mut live = LiveWindows::new(1000);
    live.append(&sound(30000));
    let w = live.take();
    assert_eq!(w.from, 0);
    assert_eq!(w.to, 25000);
    assert!(w.closing);
    live.heard(&w, &[seg(0, 12000, "Pierwsze zdanie.")]);
    // The rest is due at once.
    assert!(live.due());
    assert_eq!(live.take().from, 24800);
}

#[test]
fn too_little_and_reset() {
    let mut live = LiveWindows::new(16000);
    live.append(&[]); // (the C++'s null pointer)
    live.append(&[0.0; 8000]);
    assert!(!live.due());
    assert!(live.take().is_null());
    let quick = LiveRules {
        step_ms: 100,
        shortest_ms: 100,
        ..LiveRules::default()
    };
    let mut fast = LiveWindows::with_rules(16000, quick);
    fast.append(&[0.0; 1600]);
    assert!(fast.due());
    let w = fast.take();
    assert_eq!(w.to, 1600);
    fast.heard(&w, &[seg(0, 100, "Tak")]);
    assert_eq!(fast.text(), "Tak");
    fast.reset();
    assert_eq!(fast.text(), "");
    assert_eq!(fast.recorded_ms(), 0);
    assert!(!fast.due());
}

#[test]
fn tail() {
    let rows: [(&str, &str, i32, &str); 5] = [
        ("it fits", " Ala ma kota ", 20, "Ala ma kota"),
        ("from a word", "Ala ma kota i psa", 8, "…i psa"),
        ("one long word", "Zażółćgęśląjaźń", 5, "…ąjaźń"),
        ("nothing", "", 10, ""),
        ("no room", "tekst", 0, ""),
    ];
    for (name, text, max, tail) in rows {
        assert_eq!(text_tail(text, max), tail, "{name}");
    }
    // A negative room is none either; the cut never splits a letter outside the basic plane.
    assert_eq!(text_tail("tekst", -3), "");
    assert_eq!(text_tail("a😀😀😀😀😀", 5), "…😀😀");
    assert_eq!(text_tail("😀😀😀😀😀", 5), "…😀😀");
}

#[test]
fn repeat() {
    let rows: [(&str, &str, &str, &str); 5] = [
        ("repeated", "Kupić mleko.", "Mleko i chleb", "i chleb"),
        ("another word", "Kupić mleko", "chleb", "chleb"),
        ("nothing before", "", " Tak ", "Tak"),
        ("only the repeat", "raz dwa", "dwa,", ""),
        ("punctuation alone", "raz ...", "... dwa", "... dwa"),
    ];
    for (name, before, next, result) in rows {
        assert_eq!(without_repeat(before, next), result, "{name}");
    }
}

#[test]
fn loops() {
    let rows: [(&str, &str, &str); 9] = [
        (
            "a sentence again and again",
            "Dzień dobry. Dzień dobry. Dzień dobry. Dzień dobry. Potem model",
            "Dzień dobry. Potem model",
        ),
        (
            "two words",
            "I to nie w nie w nie w nie w nie w czora",
            "I to nie w czora",
        ),
        ("a word", "puię puię, puię, PUIĘ reko", "PUIĘ reko"),
        ("twice is kept", "nie, nie, tak", "nie, nie, tak"),
        (
            "nothing repeats",
            "Kupić mleko i chleb",
            "Kupić mleko i chleb",
        ),
        ("spaces", "  raz   dwa  ", "raz dwa"),
        ("empty", "", ""),
        ("punctuation is no word", "… … … …", "… … … …"),
        (
            "a long phrase",
            "a b c d e f g h a b c d e f g h a b c d e f g h koniec",
            "a b c d e f g h koniec",
        ),
    ];
    for (name, text, result) in rows {
        assert_eq!(without_loops(text), result, "{name}");
    }
}

#[test]
fn a_loop_is_heard_once() {
    // Whisper stuck: the same segment again and again, a phrase inside one.
    let mut live = LiveWindows::new(1000);
    live.append(&sound(10000));
    let w = live.take();
    assert!(w.closing);
    live.heard(
        &w,
        &[
            seg(0, 1000, "Dzień dobry."),
            seg(1000, 2000, "Dzień dobry."),
            seg(2000, 3000, "Dzień dobry."),
            seg(3000, 4000, "Dzień dobry."),
            seg(4000, 6000, "Potem nie w nie w nie w nie w."),
        ],
    );
    assert_eq!(live.committed(), "Dzień dobry. Dzień dobry. Potem nie w.");
}

#[test]
fn a_letter_outside_the_basic_plane_is_no_letter_of_a_word() {
    // The C++ asks each UTF-16 unit for a letter or a number: a word of letters outside the plane
    // alone compares as no word, so it is never "the same" and never a loop.
    assert_eq!(without_loops("𠀀 𠀀 𠀀 𠀀"), "𠀀 𠀀 𠀀 𠀀");
    assert_eq!(without_repeat("raz 𠀀", "𠀀 dwa"), "𠀀 dwa");
    // With a letter of the plane in it they are words.
    assert_eq!(without_loops("a𠀀 a𠀀 a𠀀 a𠀀"), "a𠀀");
}
