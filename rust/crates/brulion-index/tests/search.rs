//! tst_index_search.cpp's SearchIndex tests (the VaultIndex ones live with the index).

use brulion_index::search::{SearchIndex, decode_search, encode_search};
use std::collections::BTreeMap;

const NONE: [&str; 0] = [];

fn ids(hits: &[brulion_index::search::Hit]) -> Vec<String> {
    hits.iter().map(|h| h.id.clone()).collect()
}

fn fuzzy_eq(a: f64, b: f64) -> bool {
    // qFuzzyCompare
    (a - b).abs() * 1_000_000_000_000.0 <= a.abs().min(b.abs())
}

#[test]
fn tokenize() {
    let long = format!("{} krótkie", "a".repeat(70));
    let rows: Vec<(&str, &str, Vec<&str>)> = vec![
        (
            "polish",
            "Kupić farbę (2 l)",
            vec!["kupic", "farbe", "2", "l"],
        ),
        ("upper diacritics", "ŻÓŁW Łódź", vec!["zolw", "lodz"]),
        ("nfd", "z\u{0307}o\u{0301}\u{0142}w", vec!["zolw"]),
        (
            "markdown",
            "- [ ] [[Strona 7]] #praca/raporty",
            vec!["strona", "7", "praca", "raporty"],
        ),
        ("dates", "📅 2026-10-15", vec!["2026", "10", "15"]),
        ("emoji only", "🔁 ⏰", vec![]),
        ("long token dropped", &long, vec!["krotkie"]),
        ("empty", "", vec![]),
    ];
    for (name, text, tokens) in rows {
        assert_eq!(SearchIndex::tokenize(text), tokens, "{name}");
    }
}

#[test]
fn search_index_basics() {
    let mut s = SearchIndex::new();
    s.set("a", "Żółw", &NONE, "zielony żółw pływa");
    s.set("b", "Kot", &["Mruczek"], "kot śpi na żółtym kocu");
    assert_eq!(s.len(), 2);
    assert!(s.contains("a"));
    assert_eq!(ids(&s.search("zolw", 10)), ["a"]);
    assert_eq!(ids(&s.search("MRUCZEK", 10)), ["b"]);
    s.set("a", "Pies", &NONE, "pies");
    assert!(s.search("zolw", 10).is_empty());
    assert_eq!(s.len(), 2);
    s.remove("b");
    s.remove("unknown");
    assert_eq!(s.len(), 1);
    assert!(s.search("kot", 10).is_empty());
    assert!(s.search("   ", 10).is_empty());
    assert!(s.search("pies", 0).is_empty());
    s.set("c", "Kot", &NONE, "nowy");
    assert_eq!(ids(&s.search("kot", 10)), ["c"]);
    s.clear();
    assert_eq!(s.len(), 0);
    assert_eq!(s.term_count(), 0);
}

/// A small deterministic generator (the C++ uses QRandomGenerator(42); only the comparison with a
/// fresh index matters).
struct Lcg(u64);
impl Lcg {
    fn bounded(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

#[test]
fn search_index_churn_matches_fresh() {
    let words = [
        "żółw",
        "zolw",
        "spotkanie",
        "spot",
        "łódź",
        "lodz",
        "raport",
        "kawa",
        "ogród",
        "źdźbło",
        "gęś",
        "jaźń",
        "zebranie",
        "spotkanei",
    ];
    let mut rng = Lcg(42);
    let mut churned = SearchIndex::new();
    let mut docs: BTreeMap<String, (String, String)> = BTreeMap::new();
    for step in 0..3000 {
        let id = format!("Notatka {}.md", rng.bounded(40));
        if rng.bounded(5) == 0 {
            churned.remove(&id);
            docs.remove(&id);
            continue;
        }
        let mut content = String::new();
        let n = rng.bounded(12);
        for _ in 0..n {
            content += words[rng.bounded(words.len() as u64) as usize];
            content.push(' ');
        }
        let title = words[rng.bounded(words.len() as u64) as usize].to_owned();
        churned.set(&id, &title, &NONE, &content);
        docs.insert(id, (title, content));
        if step % 500 == 0 {
            churned.squeeze();
        }
    }
    let mut fresh = SearchIndex::new();
    for (id, (t, c)) in &docs {
        fresh.set(id, t, &NONE, c);
    }
    let moved = churned;
    assert_eq!(moved.len(), fresh.len());
    assert_eq!(moved.term_count(), fresh.term_count());
    for q in [
        "zolw",
        "żółw",
        "spotkanie",
        "spot",
        "spotkanei",
        "lodz kawa",
    ] {
        let a = moved.search(q, 100);
        let b = fresh.search(q, 100);
        assert_eq!(ids(&a), ids(&b), "{q}");
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.terms, y.terms);
            assert!(fuzzy_eq(x.score, y.score));
        }
    }
}

#[test]
fn search_index_large_term_frequencies() {
    let rows = [
        ("packed", 31, 31, 1000),
        ("title over", 32, 0, 1),
        ("aliases over", 0, 40, 0),
        ("both over", 100, 33, 5),
        ("content at the limit", 1, 0, 2_097_151),
        ("content over", 0, 0, 2_097_152),
    ];
    let repeat = |n: usize| "żółw ".repeat(n);
    for (name, title, aliases, content) in rows {
        let idf = (1.0f64 + 0.5 / 1.5).ln();
        let boost = [3.0, 2.0, 1.0];
        let mut expected = 0.0;
        for (f, tf) in [(0, title), (1, aliases), (2, content)] {
            if tf > 0 {
                let tf = f64::from(tf);
                expected += boost[f] * idf * (0.5 + tf * 2.2 / (tf + 1.2));
            }
        }
        let mut s = SearchIndex::new();
        s.set("inny.md", "Kot", &NONE, "kot");
        s.remove("inny.md");
        let (t, a, c) = (
            repeat(title as usize),
            repeat(aliases as usize),
            repeat(content as usize),
        );
        s.set("a.md", &t, &[a.as_str()], &c);
        s.set("a.md", &t, &[a.as_str()], &c);
        let hits = s.search("żółw", 10);
        assert_eq!(hits.len(), 1, "{name}");
        assert!(
            fuzzy_eq(hits[0].score, expected),
            "{name}: {} != {expected}",
            hits[0].score
        );
        let decoded = decode_search(&encode_search(&s)).expect("decoded");
        let hits = decoded.search("żółw", 10);
        assert_eq!(hits.len(), 1);
        assert!(fuzzy_eq(hits[0].score, expected));
        assert_eq!(encode_search(&decoded), encode_search(&s));
        s.set("b.md", &repeat(40), &NONE, "kot");
        s.remove("a.md");
        let hits = s.search("żółw", 10);
        assert_eq!(ids(&hits), ["b.md"]);
        let title_only = 3.0 * idf * (0.5 + 40.0 * 2.2 / (40.0 + 1.2));
        assert!(fuzzy_eq(hits[0].score, title_only));
        assert_eq!(ids(&s.search("kot", 10)), ["b.md"]);
    }
}

#[test]
fn search_index_boosts_title_then_aliases() {
    let mut s = SearchIndex::new();
    s.set("content", "Inna", &NONE, "ogród ogród");
    s.set("alias", "Druga", &["Ogród"], "coś");
    s.set("title", "Ogród", &NONE, "coś");
    assert_eq!(ids(&s.search("ogrod", 10)), ["title", "alias", "content"]);
}

#[test]
fn search_index_match_kinds() {
    let mut s = SearchIndex::new();
    s.set("exact", "x", &NONE, "raport");
    s.set("prefix", "x", &NONE, "raportowanie");
    s.set("fuzzy", "x", &NONE, "rapotr");
    s.set("far", "x", &NONE, "rampa");
    let hits = s.search("raport", 10);
    let i = ids(&hits);
    assert_eq!(i[0], "exact");
    assert!(i.contains(&"prefix".to_owned()));
    assert!(i.contains(&"fuzzy".to_owned()));
    assert!(!i.contains(&"far".to_owned()));
    assert_eq!(hits[0].terms, ["raport"]);
    assert_eq!(s.search("rapor", 10).len(), 3);
}

#[test]
fn search_index_prefix_only_for_last_term() {
    let mut s = SearchIndex::new();
    s.set("a", "x", &NONE, "raportowanie kawa");
    s.set("b", "y", &NONE, "kawa");
    assert_eq!(ids(&s.search("kawa rap", 10)), ["a"]);
    assert_eq!(s.search("rap kawa", 10).len(), 2);
}

#[test]
fn search_index_fuzzy_distances() {
    let rows = [
        ("3 chars: exact only", "kot", "kit", false),
        ("prefix", "kawa", "kaw", true),
        ("4 chars: substitution", "kawa", "kara", true),
        ("4 chars: two typos", "kawa", "kora", false),
        ("9 chars: two typos", "spotkanie", "spatkonie", true),
        ("8 chars: two typos", "zakupowy", "zakopawy", true),
        ("7 chars query: two typos", "raporty", "rapurto", false),
        ("8 chars: three typos", "zakupowy", "zukopawi", false),
        ("diacritics are no typos", "źdźbło", "zdzblo", true),
    ];
    for (name, word, query, found) in rows {
        let mut s = SearchIndex::new();
        s.set("doc", "tytuł", &NONE, word);
        assert_eq!(!s.search(query, 10).is_empty(), found, "{name}");
    }
}

#[test]
fn search_index_and_then_or() {
    let mut s = SearchIndex::new();
    s.set("both", "a", &NONE, "kawa mleko");
    s.set("kawa", "b", &NONE, "kawa");
    s.set("mleko", "c", &NONE, "mleko");
    assert_eq!(ids(&s.search("kawa mleko", 10)), ["both"]);
    let either = ids(&s.search("kawa herbata", 10));
    assert_eq!(either.len(), 2);
    assert!(either.contains(&"both".to_owned()) && either.contains(&"kawa".to_owned()));
    assert_eq!(s.search("kawa mleko", 1).len(), 1);
}

#[test]
fn search_index_literal_matches_before_typos() {
    let mut s = SearchIndex::new();
    let mut long_day = String::new();
    for i in 0..40 {
        long_day +=
            &format!("Spotkanie z ekipą remontową, zakupy, farba do ścian, lista rzeczy nr {i}\n");
    }
    long_day += "Nakarmić żółwia Franka\n";
    s.set("dzien", "2026-10-14", &NONE, &long_day);
    s.set("zolc", "Żółć", &NONE, "Żółć, ćma, źdźbło");
    s.set("zolwie", "Notatki", &NONE, "żółwie lądowe");
    let hits = s.search("zolw", 10);
    assert_eq!(ids(&hits), ["zolwie", "dzien", "zolc"]);
    assert_eq!(hits.last().unwrap().terms, ["zolc"]);
    s.set("exact", "x", &NONE, "zolw");
    assert_eq!(ids(&s.search("zolw", 10))[0], "exact");
    assert_eq!(ids(&s.search("zolw", 10)).last().unwrap(), "zolc");
    let mut m = SearchIndex::new();
    m.set("typo", "Kawa", &NONE, "kawa mleka");
    m.set(
        "literal",
        "x",
        &NONE,
        "lista: kawa, herbata, cukier, mleko, chleb, masło",
    );
    assert_eq!(ids(&m.search("kawa mleko", 10)), ["literal", "typo"]);
}

#[test]
fn search_index_is_deterministic() {
    let mut s = SearchIndex::new();
    for id in ["c", "a", "b"] {
        s.set(id, "x", &NONE, "to samo");
    }
    assert_eq!(ids(&s.search("samo", 10)), ["a", "b", "c"]);
}

#[test]
fn revisions_are_unique_and_grow() {
    let mut a = SearchIndex::new();
    let mut b = SearchIndex::new();
    assert_eq!(a.revision(), 0);
    a.set("x", "t", &NONE, "żółw");
    b.set("x", "t", &NONE, "żółw");
    assert_ne!(a.revision(), b.revision());
    let r = a.revision();
    a.squeeze();
    assert!(a.revision() > r);
    assert_eq!(a.content_key("x"), 0);
    a.set_document("y", SearchIndex::prepare("Ż", &NONE, "ą"), 77);
    assert_eq!(a.content_key("y"), 77);
    assert_eq!(a.ids(), ["x", "y"]);
}

#[test]
fn encrypted_fragments_make_no_words() {
    let doc = SearchIndex::prepare(
        "t",
        &NONE,
        "jawne %%🔐β RlnsQriAmH0U5/O9fiS5eb6h7YXZQH+S7KOYIBsuyi6wYRW4tDzgVE1hpbf9gvcLbUrqDLf5BRwiOyRsETstoTwyIH4Wp+p1/lQIjQqEM2rS4jtorZ1t23yv5un/V0pJc2uKDZXddWBiuzoTFfvUx/Wtd8hPwKbwRA== 🔐%% słowo",
    );
    let terms: Vec<&str> = doc.terms.iter().map(|(t, _)| t.as_str()).collect();
    assert!(terms.contains(&"jawne") && terms.contains(&"slowo"));
    assert!(!terms.iter().any(|t| t.contains("rlnsq")));
}

#[test]
fn stepped_codec_equals_the_whole() {
    use brulion_index::search::{SearchDecoder, SearchEncoder};
    use std::sync::Arc;
    let mut s = SearchIndex::new();
    for i in 0..30 {
        s.set(
            &format!("Notatki/{i}.md"),
            "Żółw",
            &["Ćma"],
            &format!("spotkanie {i} kawa łódź {}", "x".repeat(i)),
        );
    }
    s.remove("Notatki/3.md");
    let whole = encode_search(&s);
    // One term per step.
    let snapshot = s.snapshot();
    let mut enc = SearchEncoder::new(&snapshot);
    let mut body = Vec::new();
    let mut steps = 0;
    while !enc.step(&mut body, &mut || true) {
        steps += 1;
    }
    assert!(steps > 10);
    assert_eq!(body, whole);
    let data: Arc<[u8]> = Arc::from(whole.as_slice());
    let mut dec = SearchDecoder::new(data.clone(), 0..data.len());
    let mut steps = 0;
    while !dec.step(&mut || true) {
        steps += 1;
    }
    assert!(steps > 10 && !dec.failed());
    assert_eq!(encode_search(&dec.take()), whole);
    // A section inside a larger file; a range outside it fails at once.
    let mut file = b"head".to_vec();
    file.extend_from_slice(&whole);
    file.extend_from_slice(b"tail");
    let file: Arc<[u8]> = Arc::from(file);
    let mut dec = SearchDecoder::new(file.clone(), 4..4 + whole.len());
    while !dec.step(&mut || false) {}
    assert_eq!(encode_search(&dec.take()), whole);
    let mut bad = SearchDecoder::new(file.clone(), 4..file.len() + 1);
    assert!(bad.step(&mut || false) && bad.failed());
    assert!(SearchDecoder::failing().failed());
    // A trailing byte fails; so does every truncation.
    let mut longer = whole.clone();
    longer.push(0);
    assert!(decode_search(&longer).is_none());
    for cut in 0..whole.len() {
        assert!(decode_search(&whole[..cut]).is_none(), "{cut}");
    }
}
