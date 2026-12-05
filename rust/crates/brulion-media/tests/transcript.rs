//! `tst_media_transcript.cpp` ported function by function, every row: the text made a plain
//! paragraph (no Markdown out of words heard), placed under the block that embeds the recording
//! in outlines and documents, with tabs or spaces, CRLF, several embeds of the same file, links
//! written another way; every other byte stays. With times: segments made sentences, the
//! sentences paragraphs, each paragraph of a longer transcript starting with a link to its moment.

use brulion_media::*;

fn t(start: i64, end: i64, text: &str) -> TimedText {
    TimedText::new(start, end, text)
}

#[test]
fn text() {
    let rows: [(&str, &[&str], &str); 24] = [
        (
            "segments joined",
            &[" Dzień dobry.", "Kupić mleko. "],
            "Dzień dobry. Kupić mleko.",
        ),
        (
            "white space collapsed",
            &["Ala\n ma\t\tkota"],
            "Ala ma kota",
        ),
        (
            "control characters",
            &["za\u{0007}żółć\u{200B}gęślą"],
            "za żółćgęślą",
        ),
        ("a heading", &["# Punkt pierwszy"], "\\# Punkt pierwszy"),
        ("a list", &["- jajka"], "\\- jajka"),
        ("a plus", &["+ dodatek"], "\\+ dodatek"),
        ("a star", &["* gwiazdka"], "\\* gwiazdka"),
        ("an ordered list", &["1. Pierwsze"], "1\\. Pierwsze"),
        (
            "an ordered list with a parenthesis",
            &["12) Dwanaście"],
            "12\\) Dwanaście",
        ),
        ("a number is no list", &["2026 rok"], "2026 rok"),
        ("a quote", &["> cytat"], "\\> cytat"),
        ("a table", &["| a |"], "\\| a |"),
        ("a fence", &["```kod"], "\\```kod"),
        ("a formula", &["$$ x $$"], "\\$$ x $$"),
        ("a rule", &["---"], "\\---"),
        (
            "a link inside",
            &["Zobacz [[Strona]] i ((abc)) oraz {{data}}"],
            "Zobacz \\[[Strona]] i \\((abc)) oraz \\{{data}}",
        ),
        (
            "a tag inside",
            &["Ważne #projekt teraz"],
            "Ważne \\#projekt teraz",
        ),
        ("a tag at the start", &["#zakupy chleb"], "\\#zakupy chleb"),
        ("a number sign before a digit", &["pokój #12"], "pokój #12"),
        ("a backslash", &["C:\\Windows"], "C:\\\\Windows"),
        ("an emoji stays whole", &["👨‍👩‍👧 rodzina"], "👨‍👩‍👧 rodzina"),
        ("blank", &["  ", "\n"], ""),
        ("nothing", &[], ""),
        // (Rust only) characters above U+FFFF are kept whatever they are, and are no letters.
        (
            "a flag's tags and an astral letter",
            &["🏴\u{E0067}\u{E0062}\u{E007F} #𝐀"],
            "🏴\u{E0067}\u{E0062}\u{E007F} #𝐀",
        ),
    ];
    for (name, segments, expected) in rows {
        assert_eq!(transcript_text(segments), expected, "{name}");
    }
}

#[test]
fn place() {
    #[allow(clippy::type_complexity)]
    let rows: [(&str, &str, &str, i64, Option<&str>, i64); 19] = [
        (
            "an outline item gets a child",
            "- Rano\n- ![[Nagranie 2026-11-20 18.30.m4a]]\n- Wieczorem\n",
            "Nagranie 2026-11-20 18.30.m4a",
            1,
            Some(
                "- Rano\n- ![[Nagranie 2026-11-20 18.30.m4a]]\n\t- Kupić mleko i chleb.\n- Wieczorem\n",
            ),
            2,
        ),
        (
            "before the item's other children",
            "- ![[a.ogg]]\n  - stare\n",
            "a.ogg",
            0,
            Some("- ![[a.ogg]]\n  - Kupić mleko i chleb.\n  - stare\n"),
            1,
        ),
        (
            "a nested item, tabs",
            "- Dziennik\n\t- Notatka ![[g.mp3]]\n",
            "g.mp3",
            1,
            Some("- Dziennik\n\t- Notatka ![[g.mp3]]\n\t\t- Kupić mleko i chleb.\n"),
            2,
        ),
        (
            "a task",
            "- [ ] Oddzwonić ![[r.m4a]]\n",
            "r.m4a",
            0,
            Some("- [ ] Oddzwonić ![[r.m4a]]\n\t- Kupić mleko i chleb.\n"),
            1,
        ),
        (
            "a document paragraph gets the next paragraph",
            "# Spotkanie\n\n![[Nagranie.m4a]]\n\nDalej tekst.\n",
            "Nagranie.m4a",
            2,
            Some("# Spotkanie\n\n![[Nagranie.m4a]]\n\nKupić mleko i chleb.\n\nDalej tekst.\n"),
            4,
        ),
        (
            "the last paragraph without a final line break",
            "Tekst\n\n![[n.wav]]",
            "n.wav",
            2,
            Some("Tekst\n\n![[n.wav]]\n\nKupić mleko i chleb."),
            4,
        ),
        (
            "CRLF",
            "- a\r\n- ![[n.ogg]]\r\n",
            "n.ogg",
            1,
            Some("- a\r\n- ![[n.ogg]]\r\n\t- Kupić mleko i chleb.\r\n"),
            2,
        ),
        (
            "a Markdown embed",
            "- ![nagranie](assets/Nagranie%201.m4a)\n",
            "assets/Nagranie%201.m4a",
            0,
            Some("- ![nagranie](assets/Nagranie%201.m4a)\n\t- Kupić mleko i chleb.\n"),
            1,
        ),
        (
            "decoded target matches",
            "- ![x](assets/Nagranie%201.m4a)\n",
            "assets/Nagranie 1.m4a",
            0,
            Some("- ![x](assets/Nagranie%201.m4a)\n\t- Kupić mleko i chleb.\n"),
            1,
        ),
        (
            "by the file's name",
            "- ![[assets/głos.ogg]]\n",
            "głos.ogg",
            0,
            Some("- ![[assets/głos.ogg]]\n\t- Kupić mleko i chleb.\n"),
            1,
        ),
        (
            "a time fragment",
            "- ![[w.mp3#t=83]]\n",
            "w.mp3",
            0,
            Some("- ![[w.mp3#t=83]]\n\t- Kupić mleko i chleb.\n"),
            1,
        ),
        (
            "the nearest of two embeds",
            "- ![[n.ogg]]\n- x\n- y\n- ![[n.ogg]]\n",
            "n.ogg",
            3,
            Some("- ![[n.ogg]]\n- x\n- y\n- ![[n.ogg]]\n\t- Kupić mleko i chleb.\n"),
            4,
        ),
        (
            "the first without a line",
            "- ![[n.ogg]]\n- x\n- ![[n.ogg]]\n",
            "n.ogg",
            -1,
            Some("- ![[n.ogg]]\n\t- Kupić mleko i chleb.\n- x\n- ![[n.ogg]]\n"),
            1,
        ),
        (
            "a link is no embed",
            "- [[n.ogg]]\n- ![[n.ogg]]\n",
            "n.ogg",
            0,
            Some("- [[n.ogg]]\n- ![[n.ogg]]\n\t- Kupić mleko i chleb.\n"),
            2,
        ),
        (
            "in code it is no embed",
            "- `![[n.ogg]]`\n",
            "n.ogg",
            0,
            None,
            -1,
        ),
        (
            "after frontmatter",
            "---\ntags: głos\n---\n- ![[n.ogg]]\n",
            "n.ogg",
            3,
            Some("---\ntags: głos\n---\n- ![[n.ogg]]\n\t- Kupić mleko i chleb.\n"),
            4,
        ),
        ("not there", "- nic\n", "n.ogg", 0, None, -1),
        ("another file", "- ![[m.ogg]]\n", "n.ogg", 0, None, -1),
        ("empty note", "", "n.ogg", 0, None, -1),
    ];
    let text = transcript_text(&["Kupić mleko i chleb."]);
    for (name, content, target, near, result, line) in rows {
        let near = (near >= 0).then_some(near as usize);
        let p = place_transcript(content, target, near, &text);
        assert_eq!(p.as_ref().map(|p| p.content.as_str()), result, "{name}");
        assert_eq!(p.map_or(-1, |p| p.line as i64), line, "{name}");
    }
}

#[test]
fn ends_sentence_rows() {
    let rows = [
        ("a full stop", "Kupić mleko.", true),
        ("a question", "Czy już? ", true),
        ("an exclamation in quotes", "Powiedział „Dość!”", true),
        ("an ellipsis", "I wtedy…", true),
        ("in brackets", "(tak jak wczoraj.)", true),
        ("a comma", "Najpierw,", false),
        ("a word", "i potem", false),
        ("full-width", "はい。", true),
        ("nothing", "", false),
    ];
    for (name, text, ends) in rows {
        assert_eq!(ends_sentence(text), ends, "{name}");
    }
}

#[test]
fn sentences() {
    // Whisper's cut in the middle of a sentence is mended; blank segments go.
    let segments = [
        t(0, 2000, " Dzień dobry,"),
        t(2000, 4200, "dziś omówimy"),
        t(4200, 5000, " "),
        t(5000, 7000, "plan na jutro."),
        t(7500, 9000, "Żółwie też?"),
        t(9000, 9800, "Tak"),
    ];
    assert_eq!(
        transcript_sentences(&segments, 60000),
        [
            t(0, 7000, "Dzień dobry, dziś omówimy plan na jutro."),
            t(7500, 9000, "Żółwie też?"),
            t(9000, 9800, "Tak")
        ]
    );
    // Speech without punctuation: cut once a run is long.
    let run: Vec<TimedText> = (0..10)
        .map(|i| t(i * 10000, i * 10000 + 10000, "słowo"))
        .collect();
    let cut = transcript_sentences(&run, 30000);
    assert_eq!(cut.len(), 4);
    assert_eq!(cut[0], t(0, 30000, "słowo słowo słowo"));
    assert_eq!(cut[3], t(90000, 100_000, "słowo"));
    assert!(transcript_sentences(&[], 60000).is_empty());
}

#[test]
fn paragraphs() {
    let rules = ParagraphRules::default();
    // A pause after a sentence's end starts a paragraph; a pause inside a sentence does not.
    let paused = [
        t(0, 3000, "Pierwsza sprawa."),
        t(6000, 8000, "Druga sprawa,"),
        t(11000, 12000, "po przerwie."),
        t(12000, 14000, "I trzecia."),
    ];
    assert_eq!(
        transcript_paragraphs(&paused, &rules),
        [
            t(0, 3000, "Pierwsza sprawa."),
            t(6000, 14000, "Druga sprawa, po przerwie. I trzecia.")
        ]
    );
    // Half a minute of talk without pauses: a paragraph at the first sentence's end after it.
    let talk: Vec<TimedText> = (0..12)
        .map(|i| t(i * 7000, i * 7000 + 7000, &format!("Zdanie {}.", i + 1)))
        .collect();
    let p = transcript_paragraphs(&talk, &rules);
    assert_eq!(p.len(), 3);
    assert_eq!(p[0].start_ms, 0);
    assert_eq!(
        p[0].text,
        "Zdanie 1. Zdanie 2. Zdanie 3. Zdanie 4. Zdanie 5."
    );
    assert_eq!(p[1].start_ms, 35000);
    assert_eq!(p[2].start_ms, 70000);
    assert_eq!(p[2].end_ms, 84000);
    // Many characters: a paragraph sooner.
    let short = ParagraphRules {
        length_chars: 20,
        ..rules
    };
    assert_eq!(transcript_paragraphs(&talk, &short).len(), 5);
    // One sentence: one paragraph.
    assert_eq!(
        transcript_paragraphs(&[t(0, 4000, "Kupić mleko.")], &rules),
        [t(0, 4000, "Kupić mleko.")]
    );
    assert!(transcript_paragraphs(&[t(0, 1000, "  ")], &rules).is_empty());
}

#[test]
fn moment_link_rows() {
    let rows: [(&str, bool, &str, i64, i64, &str); 7] = [
        (
            "wiki",
            true,
            "Nagranie 2026-11-20 18.30.m4a",
            120_000,
            83400,
            "[[Nagranie 2026-11-20 18.30.m4a#t=83|1:23]]",
        ),
        ("the start", true, "a.ogg", 60000, 0, "[[a.ogg#t=0|0:00]]"),
        (
            "an hour long",
            true,
            "wykład.mp3",
            4_000_000,
            83000,
            "[[wykład.mp3#t=83|0:01:23]]",
        ),
        (
            "Markdown",
            false,
            "assets/Nagranie 1 (rano).m4a",
            -1,
            5999,
            "[0:05](assets/Nagranie%201%20%28rano%29.m4a#t=5)",
        ),
        (
            "Markdown keeps letters",
            false,
            "głos#1.ogg",
            -1,
            61000,
            "[1:01](głos%231.ogg#t=61)",
        ),
        ("negative", true, "a.ogg", -1, -5, "[[a.ogg#t=0|0:00]]"),
        ("no target", true, "", -1, 1000, ""),
    ];
    for (name, wiki, target, duration, ms, link) in rows {
        let links = MomentLinks {
            wiki,
            target: target.into(),
            duration_ms: duration,
        };
        assert_eq!(moment_link(&links, ms), link, "{name}");
    }
}

#[test]
fn blocks() {
    let links = MomentLinks {
        wiki: true,
        target: "n.m4a".into(),
        duration_ms: 90000,
    };
    // One paragraph: the text alone, as before.
    assert_eq!(
        transcript_blocks(&[t(0, 4000, "# Kupić mleko")], &links),
        ["\\# Kupić mleko"]
    );
    // More: each one's moment first; blank ones go.
    assert_eq!(
        transcript_blocks(
            &[
                t(0, 31000, "Pierwsza część."),
                t(31000, 32000, " "),
                t(32000, 70000, "Druga #część [[tu]].")
            ],
            &links
        ),
        [
            "[[n.m4a#t=0|0:00]] Pierwsza część.",
            "[[n.m4a#t=32|0:32]] Druga \\#część \\[[tu]]."
        ]
    );
    assert!(transcript_blocks(&[], &links).is_empty());
}

#[test]
fn place_timed() {
    let rows: [(&str, &str, &str, Option<&str>, i64); 5] = [
        (
            "an outline item gets its children",
            "- Rano\n- ![[Nagranie 2026-11-20 18.30.m4a]]\n\t- stare\n- Wieczorem\n",
            "Nagranie 2026-11-20 18.30.m4a",
            Some(concat!(
                "- Rano\n- ![[Nagranie 2026-11-20 18.30.m4a]]\n",
                "\t- [[Nagranie 2026-11-20 18.30.m4a#t=0|0:00]] Dzień dobry.\n",
                "\t- [[Nagranie 2026-11-20 18.30.m4a#t=34|0:34]] Kupić mleko i chleb.\n",
                "\t- stare\n- Wieczorem\n"
            )),
            2,
        ),
        (
            "a document gets paragraphs",
            "# Spotkanie\r\n\r\n![[Nagranie.m4a]]\r\n\r\nDalej tekst.\r\n",
            "Nagranie.m4a",
            Some(concat!(
                "# Spotkanie\r\n\r\n![[Nagranie.m4a]]\r\n\r\n[[Nagranie.m4a#t=0|0:00]] Dzień dobry.\r\n\r\n",
                "[[Nagranie.m4a#t=34|0:34]] Kupić mleko i chleb.\r\n\r\nDalej tekst.\r\n"
            )),
            4,
        ),
        (
            "a Markdown embed gets Markdown links",
            "- ![nagranie](assets/Nagranie%201.m4a#t=10)\n",
            "assets/Nagranie 1.m4a",
            Some(concat!(
                "- ![nagranie](assets/Nagranie%201.m4a#t=10)\n\t- [0:00](assets/Nagranie%201.m4a#t=0) Dzień ",
                "dobry.\n",
                "\t- [0:34](assets/Nagranie%201.m4a#t=34) Kupić mleko i chleb.\n"
            )),
            1,
        ),
        (
            "a path in the embed",
            "- ![[assets/głos.ogg]]\n",
            "głos.ogg",
            Some(concat!(
                "- ![[assets/głos.ogg]]\n\t- [[assets/głos.ogg#t=0|0:00]] Dzień dobry.\n",
                "\t- [[assets/głos.ogg#t=34|0:34]] Kupić mleko i chleb.\n"
            )),
            1,
        ),
        ("not there", "- nic\n", "n.ogg", None, -1),
    ];
    let paragraphs = [
        t(0, 30000, "Dzień dobry."),
        t(34200, 61000, "Kupić mleko i chleb."),
    ];
    for (name, content, target, result, line) in rows {
        let p = place_timed_transcript(content, target, None, &paragraphs, Some(61000));
        assert_eq!(p.as_ref().map(|p| p.content.as_str()), result, "{name}");
        assert_eq!(p.map_or(-1, |p| p.line as i64), line, "{name}");
    }
}

#[test]
fn place_timed_short() {
    // One paragraph: the transcript as it has always been (no link: the player is right above).
    let p = place_timed_transcript(
        "- ![[n.ogg]]\n",
        "n.ogg",
        Some(0),
        &[t(0, 5000, "Kupić mleko.")],
        Some(5000),
    )
    .unwrap();
    assert_eq!(p.content, "- ![[n.ogg]]\n\t- Kupić mleko.\n");
    assert_eq!(p.line, 1);
    // Nothing heard: not placed.
    assert!(place_timed_transcript("- ![[n.ogg]]\n", "n.ogg", Some(0), &[], Some(5000)).is_none());
    assert!(
        place_timed_transcript(
            "- ![[n.ogg]]\n",
            "",
            Some(0),
            &[t(0, 5000, "x")],
            Some(5000)
        )
        .is_none()
    );
}

#[test]
fn blank() {
    assert!(place_transcript("- ![[n.ogg]]\n", "n.ogg", Some(0), "  ").is_none());
    assert!(place_transcript("- ![[n.ogg]]\n", "", Some(0), "x").is_none());
}
