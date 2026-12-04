//! Property tests of the query parser, the query names and the full-text index.

use brulion_index::query::*;
use brulion_index::search::{SearchIndex, decode_search, encode_search};
use brulion_index::textutil::is_token_char;
use proptest::prelude::*;

const NONE: [&str; 0] = [];

fn query_text() -> impl Strategy<Value = String> {
    let atoms = prop::sample::select(vec![
        "type:",
        "tasks",
        "status:",
        "open",
        "tag:",
        "#praca",
        "page:",
        "ref:",
        "[[",
        "]]",
        "\"",
        "„",
        "”",
        "“",
        "«",
        "»",
        ",",
        ":",
        "::",
        "..",
        "-",
        "<=",
        ">",
        "=",
        " ",
        "\n",
        "\r",
        "//",
        "# ",
        "#",
        "koszt",
        "Żółw",
        "ąćęłńóśźż",
        "🦕",
        "𝐀",
        "x\u{301}",
        "sort:",
        "group:",
        "view:",
        "columns:",
        "summary:",
        "=suma",
        "limit:",
        "20",
        "due:",
        "today",
        "+7d",
        "none",
        "is:",
        "blocked",
        "*",
        "\u{FEFF}",
    ]);
    prop::collection::vec(atoms, 0..24).prop_map(|v| v.concat())
}

fn note_text() -> impl Strategy<Value = String> {
    (
        query_text(),
        query_text(),
        prop::sample::select(vec![
            "```query\n",
            "- ```query\n  ",
            "~~~query\n",
            "```js\n",
        ]),
    )
        .prop_map(|(a, b, fence)| format!("Wstęp {a}\n\n{fence}{b}\n```\n- {a}\n"))
}

fn words() -> impl Strategy<Value = String> {
    let w = prop::sample::select(vec![
        "żółw",
        "zolw",
        "Żółć",
        "spotkanie",
        "spot",
        "kawa",
        "mleko",
        "łódź",
        "raport",
        "🦕",
        "𝐀𝐁",
        "ǅ",
        "ſ",
        "ﬃ",
        "2026",
        "x",
        "-",
        " ",
        "\n",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ]);
    prop::collection::vec(w, 0..12).prop_map(|v| v.join(" "))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn parse_never_panics_and_keeps_the_source(src in query_text()) {
        if let Ok(q) = parse_query(&src) {
            prop_assert_eq!(&q.source, &src);
            if let Some(l) = q.limit {
                prop_assert!((1..=MAX_QUERY_LIMIT).contains(&l));
            }
        }
    }

    #[test]
    fn key_tokens_lie_inside_the_source(src in query_text()) {
        for t in query_key_tokens(&src) {
            prop_assert!(t.from <= t.value_from && t.value_from <= t.to && t.to <= src.len());
            prop_assert!(src.is_char_boundary(t.from) && src.is_char_boundary(t.value_from));
            prop_assert!(src.is_char_boundary(t.to));
            prop_assert_eq!(t.negated, src[t.from..].starts_with('-'));
        }
    }

    #[test]
    fn names_are_their_ranges_and_retargeting_keeps_the_rest(note in note_text(), value in "[a-zż ,\"]{0,8}") {
        let names = find_query_names(&note, None);
        for n in &names {
            prop_assert_eq!(&note[n.from..n.to], n.value.as_str());
        }
        let edits: Vec<QueryNameEdit> = names
            .iter()
            .map(|n| QueryNameEdit { from: n.from, to: n.to, value: value.clone() })
            .collect();
        let (out, applied) = retarget_query_names(&note, &edits);
        if applied == 0 {
            prop_assert_eq!(&out, &note);
        }
        if let (Some(first), Some(last)) = (names.first(), names.last()) {
            prop_assert!(out.starts_with(&note[..first.from]));
            prop_assert!(out.ends_with(&note[last.to..]));
        }
        // Nothing to do: the same text.
        prop_assert_eq!(retarget_query_names(&note, &[]), (note.clone(), 0));
    }

    #[test]
    fn tokens_are_folded_words(text in words()) {
        for t in SearchIndex::tokenize(&text) {
            prop_assert!(!t.is_empty());
            prop_assert!(t.chars().all(is_token_char));
            prop_assert!(t.encode_utf16().count() <= 64);
            prop_assert_eq!(brulion_text::fold_key(&t), t.clone());
        }
    }

    #[test]
    fn search_does_not_depend_on_the_order_of_documents(docs in prop::collection::vec((words(), words()), 1..8), q in words()) {
        let mut a = SearchIndex::new();
        let mut b = SearchIndex::new();
        for (i, (t, c)) in docs.iter().enumerate() {
            a.set(&format!("{i}.md"), t, &NONE, c);
        }
        for (i, (t, c)) in docs.iter().enumerate().rev() {
            b.set(&format!("{i}.md"), t, &NONE, c);
        }
        let (x, y) = (a.search(&q, 50), b.search(&q, 50));
        prop_assert_eq!(x.len(), y.len());
        for (h, k) in x.iter().zip(&y) {
            prop_assert_eq!(&h.id, &k.id);
            prop_assert_eq!(h.score.to_bits(), k.score.to_bits());
            prop_assert_eq!(&h.terms, &k.terms);
        }
    }

    #[test]
    fn the_cache_codec_round_trips(docs in prop::collection::vec((words(), words()), 0..8), removed in 0usize..8, q in words()) {
        let mut s = SearchIndex::new();
        for (i, (t, c)) in docs.iter().enumerate() {
            s.set(&format!("Notatki/{i}.md"), t, &[c.as_str()], c);
        }
        s.remove(&format!("Notatki/{removed}.md"));
        let bytes = encode_search(&s);
        let d = decode_search(&bytes).expect("decodes");
        prop_assert_eq!(encode_search(&d), bytes);
        prop_assert_eq!(d.len(), s.len());
        prop_assert_eq!(d.term_count(), s.term_count());
        let (x, y) = (s.search(&q, 50), d.search(&q, 50));
        prop_assert_eq!(x, y);
    }

    #[test]
    fn broken_sections_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..64)) {
        let _ = decode_search(&bytes);
    }
}
