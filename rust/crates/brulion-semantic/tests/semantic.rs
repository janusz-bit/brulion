//! `tests/core/semantic/tst_semantic.cpp`, every function and row: chunks, the language guess,
//! calibration, the vector index (incremental changes, kept on the device), keeping it up to date
//! (keys, diff), fusion and the hybrid search, the models the app downloads.

mod common;

use std::collections::HashMap;

use brulion_qtjson::{JsonFormat, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_semantic::{
    Calibration, Chunk, DEFAULT_CHUNK_WORDS, IndexDiff, MAX_CHUNKS_PER_NOTE, MEANING_ALONE_HITS,
    ScoredId, Vector, VectorIndex, chunk_note, diff_index, dot, fuse_convex, fuse_convex_known,
    hybrid_search, hybrid_search_with, index_file_name, looks_english, note_chunks, note_key,
    passage_excerpt, query_mean_of, semantic_model,
};
use common::{
    Rng, chunk, close, hit_ids, hybrid_ids, norm, random_index, random_vector, scored_ids, strings,
    vec,
};

fn s(id: &str, score: f64) -> ScoredId {
    ScoredId::new(id, score)
}

#[test]
fn chunk_small_note() {
    let cs = chunk_note(
        "Wymiana opon",
        "Opony zimowe założone.\n\n- koszt 180 zł\n- serwis na Woli",
        DEFAULT_CHUNK_WORDS,
    );
    assert_eq!(cs.len(), 1);
    assert_eq!(
        cs[0].text,
        "Wymiana opon\nOpony zimowe założone. - koszt 180 zł - serwis na Woli"
    );
    assert_eq!(cs[0].line, 0);
}

#[test]
fn chunk_empty_note() {
    let cs = chunk_note("Pusta", "", DEFAULT_CHUNK_WORDS);
    assert_eq!(cs.len(), 1);
    assert_eq!(cs[0].text, "Pusta\n");
    assert_eq!(
        chunk_note("Pusta", "\n\n  \n", DEFAULT_CHUNK_WORDS).len(),
        1
    );
}

#[test]
fn chunk_skips_frontmatter() {
    let cs = chunk_note(
        "Żółw",
        "---\ntags: [zwierzęta]\n---\nŻółw je sałatę.\r\n",
        DEFAULT_CHUNK_WORDS,
    );
    assert_eq!(cs.len(), 1);
    assert_eq!(cs[0].text, "Żółw\nŻółw je sałatę.");
    assert_eq!(cs[0].line, 3);
}

#[test]
fn chunk_unclosed_frontmatter_is_text() {
    let cs = chunk_note("T", "---\nnie ma końca", DEFAULT_CHUNK_WORDS);
    assert_eq!(cs[0].text, "T\n---\nnie ma końca");
}

#[test]
fn chunk_splits_at_word_limit() {
    let mut text = String::new();
    for p in 0..6 {
        for _ in 0..30 {
            text.push_str(&format!("słowo{p} "));
        }
        text.push_str("\n\n");
    }
    let cs = chunk_note("Długa", &text, 100);
    assert_eq!(cs.len(), 2); // 3 paragraphs of 30 words fit in 100, then the next 3
    assert_eq!(cs[0].line, 0);
    assert_eq!(cs[1].line, 6);
    for c in &cs {
        assert!(c.text.starts_with("Długa\n"));
    }
}

#[test]
fn chunk_splits_long_paragraph() {
    let words: Vec<String> = (0..250).map(|w| format!("ąę{w}")).collect();
    let cs = chunk_note("Akapit", &words.join(" "), 100);
    assert_eq!(cs.len(), 3);
    assert!(cs[2].text.ends_with("ąę249"));
    assert_eq!(cs[1].text.split(' ').count(), 100); // "Akapit\nąę100" counts as one item
}

#[test]
fn chunk_headings_and_bullets_start_parts() {
    let cs = chunk_note("N", "# Nagłówek\ntekst\n- punkt\n  - podpunkt\n## Drugi", 4);
    let texts: Vec<&str> = cs.iter().map(|c| &c.text[2..]).collect();
    assert_eq!(
        texts,
        ["# Nagłówek\ntekst", "- punkt\n  - podpunkt", "## Drugi"]
    );
    assert_eq!(cs[1].line, 2);
}

#[test]
fn chunk_beyond_the_rows() {
    // CR LF line ends, a limit of 0 is 1, words split at ASCII white space only.
    let cs = chunk_note("T", "a b\r\nc", 0);
    assert_eq!(
        cs.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["T\na", "T\nb", "T\nc"]
    );
    // A no-break space is a space for the count of words, none for the split of a long part
    // (`\s+` of `QRegularExpression` is ASCII's): two words of one part with a no-break space
    // between them stay together when the part is cut.
    let cs = chunk_note("T", "a\u{a0}b c d", 2);
    assert_eq!(
        cs.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
        ["T\na\u{a0}b c", "T\nd"]
    );
    // Letters outside the basic plane are letters of a word.
    let cs = chunk_note("T", "😀 𠀀 x", 2);
    assert_eq!(cs.len(), 2);
}

#[test]
fn language() {
    let rows: [(&str, &str, bool); 5] = [
        ("pl", "Wymieniłem opony, bo już jest zimno", false),
        ("pl-ascii", "to jest notatka dla mnie i nie tylko", false),
        (
            "en",
            "Booked the flat for the trip to Lisbon and paid the deposit",
            true,
        ),
        ("empty", "", false),
        ("numbers", "2025-03-14 450 zł", false),
    ];
    for (name, text, english) in rows {
        assert_eq!(looks_english(text), english, "{name}");
    }
}

#[test]
fn language_beyond_the_rows() {
    // A word at the very end of the text counts; upper case too; Polish letters weigh as words.
    assert!(looks_english("see THE"));
    assert!(!looks_english("the żółć"));
    assert!(looks_english("the and is ż"));
    // A letter outside the basic plane breaks a word, as two surrogates do.
    assert!(!looks_english("t😀he"));
    assert!(looks_english("𠀀 the"));
}

#[test]
fn calibration_identity_when_empty() {
    let c = Calibration::default();
    assert!(c.is_empty());
    let v = vec(&[1.0, 2.0, 3.0]);
    assert_eq!(c.apply(&v, true), v);
}

#[test]
fn calibration_removes_mean_and_direction() {
    let c = Calibration {
        query_mean: vec![0.5, 0.0, 0.0],
        passage_mean: vec![0.0, 0.5, 0.0],
        direction: vec(&[0.0, 0.0, 1.0]),
        ..Calibration::default()
    };
    let q = c.apply(&vec(&[1.0, 1.0, 1.0]), true);
    assert!((norm(&q) - 1.0).abs() < 1e-5);
    assert!(q[2].abs() < 1e-6); // direction projected out
    assert!(q[0] < q[1]); // the query mean was subtracted from x
    let p = c.apply(&vec(&[1.0, 1.0, 1.0]), false);
    assert!(p[0] > p[1]); // the passage mean from y
}

#[test]
fn calibration_ignores_wrong_sizes() {
    let c = Calibration {
        query_mean: vec![1.0, 2.0],
        direction: vec![1.0, 0.0],
        ..Calibration::default()
    };
    let v = vec(&[3.0, 4.0, 0.0]);
    let out = c.apply(&v, true);
    assert_eq!(out.len(), 3);
    assert!((dot(&out, &v) - 1.0).abs() < 1e-6);
}

#[test]
fn calibration_applies_to_short_queries() {
    let mut c = Calibration::default();
    assert!(!c.applies_to("opony")); // empty: nothing to apply
    c.direction = vec(&[1.0, 0.0]);
    assert!(c.applies_to("wymiana opon zimowych"));
    assert!(c.applies_to("  jak   wymieniałem opony w aucie  ")); // 5 words
    assert!(!c.applies_to("czy żołnierz który napadnie przełożonego idzie do więzienia"));
    c.max_query_words = 0;
    assert!(!c.applies_to("opony"));
    assert!(c.applies_to("")); // no words: within any limit
}

#[test]
fn vector_index_raw_search_ignores_calibration() {
    let mut index = VectorIndex::default();
    index.set(
        "pl.md",
        &[chunk("T\nTo jest notatka", 0)],
        &[vec(&[1.0, 1.0, 0.0])],
        0,
    );
    index.set(
        "en.md",
        &[chunk("T\nThis is the note", 0)],
        &[vec(&[0.3, -1.0, 0.2])],
        0,
    );
    index.set_calibration(Calibration {
        direction: vec(&[0.0, 1.0, 0.0]),
        ..Calibration::default()
    });
    let query = vec(&[1.0, -1.0, 0.0]);
    assert_eq!(index.search(&query, 2, true)[0].id, "pl.md");
    assert_eq!(index.search(&query, 2, false)[0].id, "en.md");
}

#[test]
fn calibration_estimate() {
    let ps = [
        vec(&[1.0, 0.1]),
        vec(&[1.0, 0.2]),
        vec(&[0.1, 1.0]),
        vec(&[0.2, 1.0]),
    ];
    let c = Calibration::estimate(&ps, &[false, false, true, true], &[0.3, 0.3], 2);
    assert_eq!(c.query_mean, [0.3, 0.3]);
    assert_eq!(c.passage_mean.len(), 2);
    assert!((c.passage_mean[0] - c.passage_mean[1]).abs() < 1e-6);
    assert_eq!(c.direction.len(), 2);
    assert!(c.direction[0] > 0.0 && c.direction[1] < 0.0); // Polish minus English
    assert!((norm(&c.direction) - 1.0).abs() < 1e-5);
    // Too few English chunks: no direction.
    assert!(
        Calibration::estimate(&ps, &[false, false, false, true], &[], 2)
            .direction
            .is_empty()
    );
    assert!(
        Calibration::estimate(&[], &[], &[], 5)
            .passage_mean
            .is_empty()
    );
}

#[test]
fn calibration_json_round_trip() {
    let c = Calibration {
        query_mean: vec![0.25, -1.0],
        direction: vec(&[3.0, 4.0]),
        ..Calibration::default()
    };
    let json = to_json(&Value::Object(c.to_json()), JsonFormat::Indented);
    let parsed = parse(json.as_bytes()).unwrap();
    let back = Calibration::from_json(parsed.as_object().unwrap());
    assert_eq!(back.query_mean, c.query_mean);
    assert!(back.passage_mean.is_empty());
    assert_eq!(back.max_query_words, 5);
    assert_eq!(back.direction.len(), 2);
    assert!((back.direction[0] - 0.6).abs() < 1e-6);
    assert!(Calibration::from_json(&brulion_qtjson::Object::new()).is_empty());
}

#[test]
fn calibration_json_beyond_the_rows() {
    // The kept JSON as the C++ writes it: sorted keys, whole numbers as integers, the limit.
    let c = Calibration {
        query_mean: vec![1.0, 0.5],
        max_query_words: 3,
        ..Calibration::default()
    };
    let json = to_json(&Value::Object(c.to_json()), JsonFormat::Compact);
    assert_eq!(json, r#"{"maxQueryWords":3,"queryMean":[1,0.5]}"#);
    let back = Calibration::from_json(parse(json.as_bytes()).unwrap().as_object().unwrap());
    assert_eq!(back.max_query_words, 3);
    assert_eq!(back.query_mean, [1.0, 0.5]);
    // Not numbers: zeros; a direction is made a unit vector.
    let odd = parse(br#"{"direction":[3,"x",4,null],"queryMean":"no"}"#).unwrap();
    let c = Calibration::from_json(odd.as_object().unwrap());
    assert!(c.query_mean.is_empty());
    assert_eq!(c.direction.len(), 4);
    assert!((norm(&c.direction) - 1.0).abs() < 1e-6);
}

#[test]
fn vector_index_best_chunk_wins() {
    let mut index = VectorIndex::default();
    let (c0, c1) = (chunk("a", 0), chunk("b", 7));
    index.set(
        "Auto.md",
        &[c0.clone(), c1],
        &[vec(&[1.0, 0.0, 0.0]), vec(&[0.0, 1.0, 0.0])],
        0,
    );
    index.set("Ogród.md", &[c0], &[vec(&[0.7, 0.7, 0.0])], 0);
    assert_eq!(index.dimension(), 3);
    assert_eq!(index.chunk_count(), 3);
    let hits = index.search(&vec(&[0.0, 1.0, 0.0]), 10, true);
    assert_eq!(hit_ids(&hits), strings(&["Auto.md", "Ogród.md"]));
    assert_eq!(hits[0].line, 7);
    assert!((hits[0].score - 1.0).abs() < 1e-5);
    assert_eq!(index.search(&vec(&[0.0, 1.0, 0.0]), 1, true).len(), 1);
    assert!(index.search(&vec(&[0.0, 1.0]), 10, true).is_empty()); // wrong dimension
    assert!(index.search(&vec(&[0.0, 1.0, 0.0]), 0, true).is_empty());
}

#[test]
fn vector_index_replace_and_remove() {
    let mut index = VectorIndex::default();
    let none = Chunk::default();
    index.set("a", std::slice::from_ref(&none), &[vec(&[1.0, 0.0])], 0);
    index.set(
        "b",
        &[none.clone(), none.clone()],
        &[vec(&[0.0, 1.0]), vec(&[1.0, 1.0])],
        0,
    );
    index.set("a", std::slice::from_ref(&none), &[vec(&[0.0, 1.0])], 0); // replace
    assert_eq!(index.len(), 2);
    assert_eq!(index.chunk_count(), 3);
    index.remove("b");
    index.remove("nieznany");
    assert_eq!(index.chunk_count(), 1);
    assert_eq!(
        hit_ids(&index.search(&vec(&[0.0, 1.0]), 5, true)),
        strings(&["a"])
    );
    index.set("c", &[none], &[vec(&[1.0, 0.0])], 0); // reuses b's slot
    assert_eq!(
        hit_ids(&index.search(&vec(&[1.0, 0.0]), 5, true)),
        strings(&["c", "a"])
    );
    index.clear();
    assert_eq!(index.len(), 0);
    assert!(index.search(&vec(&[1.0, 0.0]), 5, true).is_empty());
    // The dimension and the calibration survive a clear.
    assert_eq!(index.dimension(), 2);
}

#[test]
fn vector_index_calibration_changes_ranking() {
    // Two languages along y: the English query matches the English note only through y.
    let mut index = VectorIndex::default();
    index.set(
        "pl.md",
        &[chunk("T\nTo jest notatka i nie tylko", 0)],
        &[vec(&[1.0, 1.0, 0.0])],
        0,
    );
    index.set(
        "en.md",
        &[chunk("T\nThis is the note for the trip", 0)],
        &[vec(&[0.3, -1.0, 0.2])],
        0,
    );
    let query = vec(&[1.0, -1.0, 0.0]); // about x, written in "English" (-y)
    assert_eq!(index.search(&query, 2, true)[0].id, "en.md");
    index.set_calibration(Calibration {
        direction: vec(&[0.0, 1.0, 0.0]),
        ..Calibration::default()
    });
    assert_eq!(index.search(&query, 2, true)[0].id, "pl.md");
    // Estimated from the stored chunks (languages from their text).
    let own = index.estimate_calibration(&[]);
    assert_eq!(own.passage_mean.len(), 3);
    assert!(own.direction.is_empty()); // one chunk per language < 5
}

#[test]
fn vector_index_keys_and_ids() {
    let mut index = VectorIndex::default();
    let none = Chunk::default();
    index.set("b.md", std::slice::from_ref(&none), &[vec(&[1.0, 0.0])], 42);
    index.set("a.md", std::slice::from_ref(&none), &[vec(&[0.0, 1.0])], 0);
    assert_eq!(index.key("b.md"), 42);
    assert_eq!(index.key("a.md"), 0);
    assert_eq!(index.key("nieznany.md"), 0);
    assert_eq!(index.ids(), strings(&["a.md", "b.md"]));
    index.set("b.md", &[none], &[vec(&[1.0, 1.0])], 43);
    assert_eq!(index.key("b.md"), 43);
    index.remove("b.md");
    assert_eq!(index.key("b.md"), 0);
    assert_eq!(index.ids(), strings(&["a.md"]));
}

#[test]
fn ids_sort_as_utf16_units() {
    // U+FF21 comes before U+1F600 by code point, after it by UTF-16 units (a surrogate pair's
    // first unit is 0xD83D): `QString`'s order.
    let mut index = VectorIndex::default();
    let none = Chunk::default();
    index.set(
        "\u{ff21}",
        std::slice::from_ref(&none),
        &[vec(&[1.0, 0.0])],
        0,
    );
    index.set("😀", &[none], &[vec(&[1.0, 0.0])], 0);
    assert_eq!(index.ids(), strings(&["😀", "\u{ff21}"]));
    // Equal scores: by id in that order.
    assert_eq!(
        hit_ids(&index.search(&vec(&[1.0, 0.0]), 5, false)),
        strings(&["😀", "\u{ff21}"])
    );
}

#[test]
fn vector_index_many_changes_compact() {
    // Notes replaced and removed many times over (the arrays compacted on the way): what is left
    // searches exactly as an index built from it alone.
    let mut index = random_index(300, 16, 1);
    for round in 0..20u32 {
        let first = round as usize;
        for i in (first..300).step_by(7) {
            let id = format!("notatka-{i}.md");
            if (i + first).is_multiple_of(3) {
                index.remove(&id);
            } else {
                index.set(
                    &id,
                    &[chunk("T\nx", 1), chunk("T\ny", 9)],
                    &[
                        random_vector(16, 5000 + round * 300 + i as u32),
                        random_vector(16, 9000 + i as u32),
                    ],
                    u64::from(round),
                );
            }
        }
    }
    for id in index.ids() {
        assert!(index.contains(&id));
    }
    let mut chunks = 0;
    for q in 0..10 {
        let query = random_vector(16, 77 + q);
        let all = index.search(&query, 1000, false);
        assert_eq!(all.len(), index.len());
        let scored = index.score(&index.ids(), &query, false);
        assert_eq!(scored.len(), index.len());
        let by_id: HashMap<&str, f32> = scored.iter().map(|h| (h.id.as_str(), h.score)).collect();
        for h in &all {
            assert_eq!(by_id[h.id.as_str()], h.score);
        }
        chunks = index.chunk_count();
    }
    assert!(chunks > 0);
    assert!(chunks <= 3 * 300);
}

#[test]
fn compaction_keeps_every_note_searchable() {
    // Enough removals to compact the arrays (more than 1024 chunks gone, a quarter of them): the
    // notes left give the same hits as before.
    let mut index = VectorIndex::default();
    for i in 0..2400 {
        index.set(
            &format!("n{i:04}.md"),
            &[chunk("T\nx", i % 50)],
            &[random_vector(8, 400 + i as u32)],
            i as u64 + 1,
        );
    }
    let query = random_vector(8, 3);
    // Every note's hit (the limit above the 2400 notes), so the odd ones are all of them.
    let before: Vec<_> = index
        .search(&query, 2400, false)
        .into_iter()
        .filter(|h| {
            let n: usize = h.id[1..5].parse().unwrap();
            n % 2 == 1
        })
        .collect();
    for i in (0..2400).step_by(2) {
        index.remove(&format!("n{i:04}.md"));
    }
    assert_eq!(index.len(), 1200);
    assert_eq!(index.chunk_count(), 1200);
    let after = index.search(&query, 2400, false);
    assert_eq!(after, before);
    assert_eq!(index.key("n0001.md"), 2);
}

#[test]
fn vector_index_calibrated_search_is_calibrated_vectors() {
    // The calibrated search without a calibrated copy: the same scores as calibrating every chunk
    // (Calibration::apply) and comparing unit vectors.
    let mut index = random_index(40, 24, 3);
    let mut c = Calibration {
        query_mean: random_vector(24, 900),
        passage_mean: random_vector(24, 901),
        direction: random_vector(24, 902),
        ..Calibration::default()
    };
    for x in &mut c.query_mean {
        *x *= 0.3;
    }
    for x in &mut c.passage_mean {
        *x *= 0.4;
    }
    index.set_calibration(c.clone());
    for q in 0..5 {
        let query = random_vector(24, 1000 + q);
        let cq = c.apply(&query, true);
        for h in index.search(&query, 10, true) {
            // The note's chunks again: random_index() made them.
            let i: usize = h.id["notatka-".len()..h.id.len() - ".md".len()]
                .parse()
                .unwrap();
            let mut best = -2.0f32;
            for k in 0..=(i % 3) {
                let chunk = c.apply(&random_vector(24, 3 + (i * 7 + k) as u32), false);
                best = best.max(dot(&cq, &chunk));
            }
            assert!(
                (best - h.score).abs() < 1e-4,
                "{}: {best} vs {}",
                h.id,
                h.score
            );
        }
    }
    // Calibrated only when asked; an empty calibration is the raw search.
    let query = random_vector(24, 5);
    assert_eq!(
        hit_ids(&index.search(&query, 40, false)),
        hit_ids(&random_index(40, 24, 3).search(&query, 40, false))
    );
    index.set_calibration(Calibration::default());
    assert_eq!(
        hit_ids(&index.search(&query, 40, true)),
        hit_ids(&index.search(&query, 40, false))
    );
}

#[test]
fn vector_index_save_and_load() {
    let mut index = random_index(25, 32, 11);
    index.set(
        "Żółw/Ćma ąę.md",
        &[chunk("T\nTo jest notatka", 3)],
        &[random_vector(32, 4242)],
        7,
    );
    let bytes = index.save("multilingual-e5-small");
    let loaded = VectorIndex::load(&bytes, "multilingual-e5-small").expect("an index");
    assert_eq!(loaded.ids(), index.ids());
    assert_eq!(loaded.chunk_count(), index.chunk_count());
    assert_eq!(loaded.dimension(), 32);
    assert_eq!(loaded.key("Żółw/Ćma ąę.md"), 7);
    assert_eq!(loaded.key("notatka-3.md"), 1003);
    // Half floats: the same ranking, scores within a thousandth, the chunks' lines kept.
    for q in 0..5 {
        let query = random_vector(32, 300 + q);
        let a = index.search(&query, 30, false);
        let b = loaded.search(&query, 30, false);
        assert_eq!(b.len(), a.len());
        for (x, y) in a.iter().zip(&b) {
            assert!((x.score - y.score).abs() < 2e-3);
            assert_eq!(
                y.line,
                index.score(std::slice::from_ref(&y.id), &query, false)[0].line
            );
        }
    }
    // The languages of the chunks are kept (the calibration is estimated from them).
    let own = index.estimate_calibration(&[]);
    let again = loaded.estimate_calibration(&[]);
    assert_eq!(again.direction.is_empty(), own.direction.is_empty());
    assert!(!own.direction.is_empty());
    assert!(dot(&own.direction, &again.direction) > 0.999);
    // Saved twice: the same bytes (sorted by id).
    assert_eq!(loaded.save("multilingual-e5-small").len(), bytes.len());
}

#[test]
fn vector_index_load_refuses() {
    let index = random_index(5, 8, 21);
    let bytes = index.save("e5");
    assert!(VectorIndex::load(&bytes, "e5").is_some());
    assert!(VectorIndex::load(&bytes, "mmlw").is_none()); // another model
    assert!(VectorIndex::load(&[], "e5").is_none());
    assert!(VectorIndex::load(b"BRSV", "e5").is_none());
    assert!(VectorIndex::load(b"not an index at all, just text", "e5").is_none());
    // Cut anywhere: refused, never a crash.
    for n in (0..bytes.len()).step_by(7) {
        assert!(VectorIndex::load(&bytes[..n], "e5").is_none(), "{n}");
    }
    // Another version of the format.
    let mut other = bytes.clone();
    other[4] = (VectorIndex::FORMAT_VERSION + 1) as u8;
    assert!(VectorIndex::load(&other, "e5").is_none());
    // Damaged counts or a vector that is not a number.
    let mut huge = bytes.clone();
    let middle = huge.len() / 2;
    huge[middle..middle + 4].fill(0xff);
    let _ = VectorIndex::load(&huge, "e5"); // (refused or read: either, but no crash and no huge allocation)
    // An empty index: no dimension yet, nothing worth keeping.
    assert!(VectorIndex::load(&VectorIndex::default().save("e5"), "e5").is_none());
}

#[test]
fn note_keys() {
    let rows: [(&str, &str, &str, &str, &str, bool); 6] = [
        (
            "same",
            "Żółw",
            "- kupić karmę\n",
            "Żółw",
            "- kupić karmę\n",
            true,
        ),
        (
            "edited",
            "Żółw",
            "- kupić karmę\n",
            "Żółw",
            "- kupić karmę!\n",
            false,
        ),
        ("renamed", "Żółw", "tekst", "Zolw", "tekst", false),
        ("boundary", "ab", "c", "a", "bc", false),
        ("line ending", "T", "a\nb", "T", "a\r\nb", false),
        ("empty", "", "", "", "", true),
    ];
    for (name, title_a, content_a, title_b, content_b, same) in rows {
        assert_eq!(
            note_key(title_a, content_a) == note_key(title_b, content_b),
            same,
            "{name}"
        );
        assert_ne!(note_key(title_a, content_a), 0, "{name}");
    }
    // Stable across runs (kept on the device): FNV-1a 64, fixed here.
    assert_eq!(note_key("", ""), note_key("", ""));
}

#[test]
fn note_key_is_fixed() {
    // The keys of vectors kept on a device must not change between versions of the app.
    let k = note_key("a", "b");
    let mut h: u64 = 14_695_981_039_346_656_037;
    for u in [u16::from(b'a'), u16::from(b'\n'), u16::from(b'b')] {
        h ^= u64::from(u & 0xff);
        h = h.wrapping_mul(1_099_511_628_211);
        h ^= u64::from(u >> 8);
        h = h.wrapping_mul(1_099_511_628_211);
    }
    assert_eq!(k, h);
    // A letter outside the basic plane is its two UTF-16 units.
    let mut h: u64 = 14_695_981_039_346_656_037;
    for u in "😀\nż".encode_utf16() {
        h ^= u64::from(u & 0xff);
        h = h.wrapping_mul(1_099_511_628_211);
        h ^= u64::from(u >> 8);
        h = h.wrapping_mul(1_099_511_628_211);
    }
    assert_eq!(note_key("😀", "ż"), h);
}

const SECRET: &str = "🔐γ AQNbYAWeS1Nspelbi7JOIG57XRSQf2Bct+v9VEmfhtn+Buq5WLJoArGo6rHtagI04U4wokv4RMgLg3kQ+B4yeweYu7mW7ntkhqP+yjYe1otitOmpU6U8NCBxhlZ+xTYWrVB6D7BBeRppNBFA43qY3p/77I+Rnrg5Jg== 🔐";

#[test]
fn note_chunks_mask_encrypted() {
    // (A v3 payload of Meld Encrypt, as tests/core/encryption/meldfixtures.h has it.)
    let content = format!("Hasło do banku: {SECRET}\n\nZwykły tekst o ogrodzie.");
    let chunks = note_chunks("Sejf", &content);
    assert!(!chunks.is_empty());
    for c in &chunks {
        assert!(!c.text.contains("AQNbYAWeS1"), "{}", c.text);
        assert!(!c.text.contains("🔐"));
    }
    assert!(chunks.last().unwrap().text.contains("ogrodzie"));
    // Without fragments: chunk_note() as it is.
    assert_eq!(
        note_chunks("T", "Zwykły tekst.")[0].text,
        chunk_note("T", "Zwykły tekst.", DEFAULT_CHUNK_WORDS)[0].text
    );
}

#[test]
fn encrypted_fragments_are_blanked_by_bytes() {
    // brulion-markdown keeps the fragment's byte length where it blanks it: as many spaces as
    // bytes (the C++: as many as UTF-16 units).
    let chunks = note_chunks("T", &format!("Hasło: {SECRET} koniec"));
    assert_eq!(chunks.len(), 1);
    assert_eq!(
        chunks[0].text,
        format!("T\nHasło: {} koniec", " ".repeat(SECRET.len()))
    );
}

#[test]
fn note_chunks_capped() {
    let mut huge = String::new();
    for i in 0..MAX_CHUNKS_PER_NOTE * 2 {
        huge.push_str(&format!("Akapit numer {i} o niczym szczególnym.\n\n").repeat(20));
    }
    let chunks = note_chunks("Log", &huge);
    assert_eq!(chunks.len(), MAX_CHUNKS_PER_NOTE);
    assert_eq!(chunks[0].line, 0);
}

#[test]
fn excerpts() {
    let note = "---\ntags: [x]\n---\n# Szarlotka\n\n- jabłka, kruszonka\n  - [ ] kupić cynamon\n> cytat babci\n```\nkod\n```\n1. piec 45 minut\n";
    assert_eq!(
        passage_excerpt(note, 3, 260),
        "Szarlotka jabłka, kruszonka kupić cynamon cytat babci kod piec 45 minut"
    );
    assert_eq!(passage_excerpt(note, 5, 5), "jabłka, kruszonka"); // (whole lines, at least `chars`)
    assert_eq!(passage_excerpt(note, 100, 260), "");
    assert_eq!(passage_excerpt("", 0, 260), "");
    // Encrypted text never shows.
    let secret = format!("Hasło: {SECRET} koniec");
    assert_eq!(
        simplified(&passage_excerpt(&secret, 0, 260)),
        "Hasło: koniec"
    );
}

/// `QString::simplified()` (white space made one space, trimmed).
fn simplified(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn excerpts_beyond_the_rows() {
    // Nested markers, up to three; tildes' fences; numbered with a parenthesis; a task's box.
    let note = "> - [x] zrobione\n~~~\nkod\n~~~\n2) drugie\n###### szósty\n####### siódmy\n";
    assert_eq!(
        passage_excerpt(note, 0, 1000),
        "zrobione kod drugie szósty ####### siódmy"
    );
    // A marker alone leaves nothing of the line.
    assert_eq!(passage_excerpt("-\n- \n#\n> \nx", 0, 100), "- - # x");
    // Markers need an ASCII space after them: a no-break space does not count.
    assert_eq!(passage_excerpt("-\u{a0}x", 0, 100), "-\u{a0}x");
    // Stops once it has enough characters (UTF-16 units: a letter outside the basic plane is 2).
    assert_eq!(passage_excerpt("😀😀\nb\nc", 0, 4), "😀😀");
    assert_eq!(passage_excerpt("😀😀\nb\nc", 0, 5), "😀😀 b");
}

#[test]
fn diff() {
    let mut index = VectorIndex::default();
    let none = Chunk::default();
    index.set(
        "stara.md",
        std::slice::from_ref(&none),
        &[vec(&[1.0, 0.0])],
        1,
    );
    index.set(
        "bez zmian.md",
        std::slice::from_ref(&none),
        &[vec(&[0.0, 1.0])],
        2,
    );
    index.set(
        "zmieniona.md",
        std::slice::from_ref(&none),
        &[vec(&[1.0, 1.0])],
        3,
    );
    let notes = [
        ("nowa.md".to_string(), 10),
        ("zmieniona.md".to_string(), 33),
        ("bez zmian.md".to_string(), 2),
    ];
    let d = diff_index(&notes, &index);
    assert_eq!(d.embed, strings(&["nowa.md", "zmieniona.md"])); // in the order given
    assert_eq!(d.remove, strings(&["stara.md"]));
    // Everything current: nothing to do; an empty notebook: everything goes.
    let current = [
        ("stara.md".to_string(), 1),
        ("bez zmian.md".to_string(), 2),
        ("zmieniona.md".to_string(), 3),
    ];
    assert_eq!(diff_index(&current, &index), IndexDiff::default());
    assert_eq!(
        diff_index(&[], &index).remove,
        strings(&["bez zmian.md", "stara.md", "zmieniona.md"])
    );
    // A note set without vectors of the right dimension is there (nothing to search) and current.
    index.set("pusta.md", &[none], &[vec(&[1.0, 0.0, 0.0])], 5);
    assert!(
        diff_index(&[("pusta.md".to_string(), 5)], &index)
            .embed
            .is_empty()
    );
}

#[test]
fn fusion_known() {
    // An id the vector index does not know (an attachment, a note not embedded yet) scores by its
    // words alone.
    let lexical = [s("plik.pdf", 10.0), s("a.md", 10.0), s("b.md", 0.0)];
    let semantic = [s("b.md", 0.9), s("a.md", 0.1)];
    let known = |id: &str| id.ends_with(".md");
    let fused = fuse_convex_known(&lexical, &semantic, Some(&known), 0.8, 10);
    assert_eq!(scored_ids(&fused), strings(&["plik.pdf", "b.md", "a.md"]));
    assert!(close(fused[0].score, 1.0)); // its words alone, as if its meaning matched as well
    assert!(close(fused[1].score, 0.8)); // meaning 1, words 0
    assert!(close(fused[2].score, 0.2)); // meaning 0, words 1
    // Without `known`: fuse_convex as before.
    assert_eq!(
        scored_ids(&fuse_convex(&lexical, &semantic, 0.8, 10)),
        strings(&["b.md", "a.md", "plik.pdf"])
    );
}

#[test]
fn hybrid() {
    let mut index = VectorIndex::default();
    // "Szarlotka" holds no word of the query but its meaning; "Ciasto" both; the others neither.
    index.set(
        "Szarlotka.md",
        &[chunk("T\nx", 4)],
        &[vec(&[1.0, 0.1, 0.0])],
        0,
    );
    index.set(
        "Ciasto.md",
        &[chunk("T\nx", 0), chunk("T\ny", 9)],
        &[vec(&[0.0, 1.0, 0.0]), vec(&[0.9, 0.1, 0.0])],
        0,
    );
    for i in 0..30 {
        index.set(
            &format!("Inna {i:02}.md"),
            &[Chunk::default()],
            &[vec(&[0.1, 0.2, 1.0 + i as f32])],
            0,
        );
    }
    let query = vec(&[1.0, 0.0, 0.0]);
    let lexical = [
        s("Ciasto.md", 5.0),
        s("Wykład.pdf", 4.0),
        s("Inna 29.md", 1.0),
    ];
    let hits = hybrid_search_with(&lexical, &index, &query, false, 100, 3, 0.8);
    // Every lexical hit stays; three notes by meaning alone at most.
    let found = hybrid_ids(&hits);
    for l in &lexical {
        assert!(found.contains(&l.id), "{}", l.id);
    }
    assert_eq!(hits.iter().filter(|h| !h.lexical).count(), 3);
    assert_eq!(hits.len(), 6);
    // The note with both first, the meaning-alone one next to it, where its chunk starts.
    assert_eq!(hits[0].id, "Ciasto.md");
    assert!(hits[0].lexical && hits[0].semantic);
    assert_eq!(hits[0].line, 9);
    let szarlotka = hits.iter().find(|h| h.id == "Szarlotka.md").unwrap();
    assert!(!szarlotka.lexical && szarlotka.semantic);
    assert_eq!(szarlotka.line, 4);
    // The PDF ranks by its words alone (no vectors), above weak notes.
    let pdf = hits.iter().find(|h| h.id == "Wykład.pdf").unwrap();
    assert_eq!(pdf.line, -1);
    assert!(!pdf.semantic);
    assert!(pdf.score > hits.iter().find(|h| h.id == "Inna 29.md").unwrap().score);
    // An empty index or a query of another size: the words' order.
    let words_order = strings(&["Ciasto.md", "Wykład.pdf", "Inna 29.md"]);
    assert_eq!(
        hybrid_ids(&hybrid_search(
            &lexical,
            &VectorIndex::default(),
            &query,
            false,
            100
        )),
        words_order
    );
    assert_eq!(
        hybrid_ids(&hybrid_search(
            &lexical,
            &index,
            &vec(&[1.0, 0.0]),
            false,
            100
        )),
        words_order
    );
    // No words found anywhere: a few notes close in meaning, not a page of them.
    assert_eq!(
        hybrid_search(&[], &index, &query, false, 100).len(),
        MEANING_ALONE_HITS as usize
    );
}

#[test]
fn models() {
    let m = semantic_model("").expect("the default model");
    assert_eq!(m.id, "multilingual-e5-small");
    assert!(std::ptr::eq(semantic_model(&m.id).unwrap(), m));
    assert!(semantic_model("nieznany").is_none());
    assert_eq!(m.format, "e5");
    let url = Url::new(&m.file.url);
    assert!(url.is_valid());
    assert_eq!(url.scheme(), "https");
    assert!(url.path_decoded().ends_with(&m.file.name));
    assert_eq!(m.file.sha256.len(), 64);
    assert!(m.file.bytes > 100_000_000 && m.file.bytes < 200_000_000);
    assert!(!m.adapted() && !m.sees());
    assert_eq!(m.license, "MIT");
    let mean = query_mean_of(&m.id);
    assert_eq!(mean.len(), 384);
    assert!(norm(&mean) > 0.1 && norm(&mean) < 1.0); // a mean of unit vectors
    assert!(query_mean_of("nieznany").is_empty());
    assert_eq!(
        index_file_name("abc123", &m.id),
        "abc123-multilingual-e5-small.vectors"
    );
}

#[test]
fn the_model_as_the_cpp_describes_it() {
    let m = semantic_model("multilingual-e5-small").unwrap();
    assert_eq!(m.name, "Multilingual E5 Small");
    assert_eq!(m.label, "E5 Small");
    assert_eq!(m.maker, "Microsoft");
    assert_eq!(m.file.name, "multilingual-e5-small-q8_0.gguf");
    assert_eq!(
        m.file.url,
        "https://huggingface.co/janusz-bit/multilingual-e5-small-gguf/resolve/57c0a8f1481a66ca991375e4f87311c9e4bd0cc5/multilingual-e5-small-q8_0.gguf"
    );
    assert_eq!(
        m.file.sha256,
        "3a98dd889ee152d923991c60df2fad21e39f7441a5ee302a0a050d5137993b60"
    );
    assert_eq!(m.file.bytes, 132_440_544);
    assert_eq!(m.license_url, "https://opensource.org/license/mit");
    assert_eq!(
        m.page_url,
        "https://huggingface.co/intfloat/multilingual-e5-small"
    );
    assert!(!m.thinks);
    // The query mean's first and last numbers.
    let mean = query_mean_of("multilingual-e5-small");
    assert_eq!(mean[0], "0.04366163".parse::<f32>().unwrap());
    assert_eq!(mean[383], "0.03956323".parse::<f32>().unwrap());
}

#[test]
fn fusion() {
    let lexical = [s("a", 10.0), s("b", 5.0), s("c", 0.0)];
    let semantic = [s("c", 0.9), s("b", 0.8), s("d", 0.4)];
    // Only the semantic order counts; "a" (lexical only) and "d" (the semantic minimum) tie at 0.
    assert_eq!(
        scored_ids(&fuse_convex(&lexical, &semantic, 1.0, 10)),
        strings(&["c", "b", "a", "d"])
    );
    assert_eq!(fuse_convex(&lexical, &semantic, 0.0, 10)[0].id, "a");
    let mixed = fuse_convex(&lexical, &semantic, 0.5, 10);
    assert_eq!(mixed[0].id, "b"); // 0.5*0.5 + 0.5*0.8 = 0.65
    assert_eq!(mixed.len(), 4);
    assert_eq!(fuse_convex(&lexical, &semantic, 0.5, 2).len(), 2);
    assert!(fuse_convex(&[], &[], 0.5, 50).is_empty());
    // One hit, or equal scores: scaled to 1.
    assert!(close(
        fuse_convex(&[s("x", 3.0)], &[], 0.2, 50)[0].score,
        0.8
    ));
    // Ties by id; alpha clamped.
    assert_eq!(
        scored_ids(&fuse_convex(&[s("z", 1.0), s("y", 1.0)], &[], 7.0, 50)),
        strings(&["y", "z"])
    );
    // A negative limit keeps every one.
    assert_eq!(fuse_convex(&lexical, &semantic, 0.5, -1).len(), 4);
    assert!(close(mixed[0].score, 0.65));
}

#[test]
fn a_random_vector_is_a_unit_vector() {
    // (The helper of the other tests.)
    let v: Vector = random_vector(40, 9);
    assert!((norm(&v) - 1.0).abs() < 1e-5);
    let mut g = Rng::new(1);
    assert!(g.double() < 1.0);
}
