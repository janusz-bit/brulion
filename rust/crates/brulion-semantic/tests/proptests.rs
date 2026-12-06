//! Property tests: a saved index reads back whatever it holds, any bytes are read or refused
//! without a crash, the sorted lists are sorted, the chunks keep their promises.

mod common;

use brulion_semantic::{
    CHUNKER_VERSION, Calibration, Chunk, ScoredId, VectorIndex, chunk_note, fuse_convex, normalize,
    note_chunks, note_key, passage_excerpt,
};
use common::{chunk, random_vector};
use proptest::prelude::*;

fn text() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zżółćęśąA-Z0-9 .,\\-\n\r\t#>*`~|\\[\\]😀]{0,300}")
        .expect("a pattern")
}

proptest! {
    #[test]
    fn chunks_keep_their_promises(title in "[a-zżółć ]{0,12}", content in text(), max in 1usize..40) {
        let chunks = chunk_note(&title, &content, max);
        prop_assert!(!chunks.is_empty());
        let lines = content.split('\n').count() as i32;
        for c in &chunks {
            let prefix = format!("{title}\n");
            prop_assert!(c.text.starts_with(&prefix));
            prop_assert!((0..=lines).contains(&c.line));
            let body = &c.text[title.len() + 1..];
            // No chunk is longer than the limit, but a part of one word per ASCII space.
            prop_assert!(body.split_whitespace().count() <= max, "{body:?}");
        }
        for c in note_chunks(&title, &content) {
            prop_assert!(c.text.starts_with(&title));
        }
    }

    #[test]
    fn a_key_is_never_zero_and_follows_the_text(title in text(), content in text()) {
        prop_assert_ne!(note_key(&title, &content), 0);
        prop_assert_eq!(note_key(&title, &content), note_key(&title, &content));
    }

    #[test]
    fn excerpts_have_no_line_breaks_or_fences(content in text(), line in 0usize..8, chars in 0usize..300) {
        let out = passage_excerpt(&content, line, chars);
        prop_assert!(!out.contains('\n'));
        prop_assert_eq!(out.trim(), out.as_str());
    }

    #[test]
    fn a_saved_index_reads_back(
        notes in 0usize..12,
        dim in 1usize..12,
        seed in 0u32..1000,
        model in "[a-z0-9\\-]{1,12}",
    ) {
        let mut index = VectorIndex::default();
        for i in 0..notes {
            let n = 1 + i % 3;
            let chunks: Vec<Chunk> = (0..n)
                .map(|k| chunk(if k % 2 == 0 { "T\nthe and is" } else { "T\nnie jest się" }, (k * 3) as i32))
                .collect();
            let vectors: Vec<_> = (0..n)
                .map(|k| random_vector(dim, seed + (i * 5 + k) as u32))
                .collect();
            index.set(&format!("Żółw {i}.md"), &chunks, &vectors, i as u64 + 1);
        }
        let bytes = index.save(&model);
        let loaded = VectorIndex::load(&bytes, &model);
        if notes == 0 {
            prop_assert!(loaded.is_none());
        } else {
            let loaded = loaded.expect("an index");
            prop_assert_eq!(loaded.ids(), index.ids());
            prop_assert_eq!(loaded.chunk_count(), index.chunk_count());
            prop_assert_eq!(loaded.save(&model).len(), bytes.len());
            let query = random_vector(dim, seed + 7);
            let a = index.search(&query, 100, false);
            let b = loaded.search(&query, 100, false);
            prop_assert_eq!(a.len(), b.len());
            for hit in &a {
                let other = b.iter().find(|h| h.id == hit.id).expect("the same notes");
                prop_assert!((hit.score - other.score).abs() < 5e-3);
            }
        }
        prop_assert!(VectorIndex::load(&bytes, "another-model-id-").is_none());
    }

    #[test]
    fn any_bytes_are_read_or_refused(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
        let _ = VectorIndex::load(&bytes, "e5");
    }

    #[test]
    fn a_changed_file_is_read_or_refused(at in 0usize..1000, byte in any::<u8>(), cut in 0usize..1000) {
        let mut index = VectorIndex::default();
        for i in 0..4 {
            index.set(
                &format!("n{i}.md"),
                &[chunk("T\nx", i), chunk("T\ny", 2 * i)],
                &[random_vector(6, i as u32), random_vector(6, 9 + i as u32)],
                u64::from(CHUNKER_VERSION),
            );
        }
        let mut bytes = index.save("e5");
        let n = bytes.len();
        bytes[at % n] = byte;
        let _ = VectorIndex::load(&bytes, "e5");
        bytes.truncate(cut % (n + 1));
        let _ = VectorIndex::load(&bytes, "e5");
    }

    #[test]
    fn a_search_is_sorted_and_limited(notes in 1usize..30, limit in 0usize..40, seed in 0u32..500, calibrate in any::<bool>()) {
        let mut index = common::random_index(notes, 6, seed);
        if calibrate {
            index.set_calibration(index.estimate_calibration(&random_vector(6, seed + 1)));
        }
        let query = random_vector(6, seed + 2);
        let hits = index.search(&query, limit, calibrate);
        prop_assert!(hits.len() <= limit.min(notes));
        for pair in hits.windows(2) {
            prop_assert!(pair[0].score > pair[1].score || (pair[0].score == pair[1].score && pair[0].id < pair[1].id));
        }
        // The scores of `score` are the same.
        let ids: Vec<String> = hits.iter().map(|h| h.id.clone()).collect();
        for (a, b) in hits.iter().zip(index.score(&ids, &query, calibrate)) {
            prop_assert_eq!(a, &b);
        }
    }

    #[test]
    fn fusion_is_sorted_within_zero_and_one(
        lexical in proptest::collection::vec(("[a-e]{1,2}", 0.0f64..100.0), 0..8),
        semantic in proptest::collection::vec(("[a-e]{1,2}", -1.0f64..1.0), 0..8),
        alpha in -0.5f64..1.5,
        limit in -1i32..12,
    ) {
        let lex: Vec<ScoredId> = lexical.iter().map(|(id, s)| ScoredId::new(id, *s)).collect();
        let sem: Vec<ScoredId> = semantic.iter().map(|(id, s)| ScoredId::new(id, *s)).collect();
        let fused = fuse_convex(&lex, &sem, alpha, limit);
        for pair in fused.windows(2) {
            prop_assert!(pair[0].score > pair[1].score || (pair[0].score == pair[1].score && pair[0].id < pair[1].id));
        }
        for hit in &fused {
            prop_assert!((-1e-9..=1.0 + 1e-9).contains(&hit.score));
        }
        if let Ok(limit) = usize::try_from(limit) {
            prop_assert!(fused.len() <= limit);
        }
    }

    #[test]
    fn a_normalized_vector_has_length_one(xs in proptest::collection::vec((-100i32..100).prop_map(|x| x as f32 / 7.0), 1..40)) {
        let mut v = xs.clone();
        normalize(&mut v);
        if xs.iter().any(|&x| x != 0.0) {
            prop_assert!((brulion_semantic::dot(&v, &v).sqrt() - 1.0).abs() < 1e-3);
        }
        let c = Calibration { direction: v.clone(), ..Calibration::default() };
        prop_assert_eq!(c.apply(&v, true).len(), v.len());
    }
}
