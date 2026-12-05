//! Performance of VaultIndex on a synthetic vault of 3000 notes (~30 lines each): bulk indexing,
//! the first search, other queries and incremental edits — `tests/core/index/tst_index_perf.cpp`.
//! The bounds are the C++'s, generous (a Raspberry Pi 4 under load); the times are printed.
//!
//! The full test needs the full-text index and the query language (`bulk_index_and_queries`,
//! compiled once fork B's search and query modules are merged); `bulk_index_and_views` runs the
//! rest of it now.

use std::time::Instant;

use brulion_index::{Links, MAX_UNLINKED_REFERENCES, VaultIndex};

const WORDS: [&str; 12] = [
    "notatka",
    "zadanie",
    "żółw",
    "łódź",
    "projekt",
    "spotkanie",
    "raport",
    "zakupy",
    "kawa",
    "ogród",
    "dom",
    "praca",
];

struct Note {
    path: String,
    content: String,
}

/// Deterministic synthetic note number `i`: a journal-ish outline with tasks, links, block ids,
/// block references, reminders, tags and URLs (byte for byte the C++'s `syntheticNote`).
fn synthetic_note(i: usize, total: usize) -> Note {
    let mut lines: Vec<String> = Vec::new();
    let day = format!("{:02}", i % 28 + 1);
    let month = format!("{:02}", i % 12 + 1);
    let journal = i.is_multiple_of(3);
    let path = if journal {
        format!("journals/2025-{month}-{day}-{i}.md")
    } else {
        format!("Strony/Folder {}/Strona {i}.md", i % 40)
    };
    if i.is_multiple_of(5) {
        lines.push("---".into());
        lines.push(format!("aliases: [Alias {i}]"));
        lines.push(format!("tags: [temat{}]", i % 30));
        lines.push("---".into());
    }
    lines.push(format!("# Notatka {i}"));
    lines.push(String::new());
    for k in 0..24 {
        let w = WORDS[(i + k) % WORDS.len()];
        let target = format!("Strona {}", (i * 7 + k * 13) % total);
        match k % 6 {
            0 => lines.push(format!("- [ ] {w} numer {k} 📅 2026-{month}-{day} #{w}")),
            1 => lines.push(format!("  - szczegóły {w} [[{target}]] ^b{i}x{k}")),
            2 => lines.push(format!(
                "- Tekst o {w} i {} w kontekście ((b{}x1))",
                WORDS[(k * 3) % WORDS.len()],
                (i + 1) % total
            )),
            3 => lines.push(format!("- [x] zrobione {w} ✅ 2026-{month}-{day}")),
            4 => lines.push(format!("- przypomnienie {w} ⏰ 2026-{month}-{day} 09:30")),
            _ => lines.push(format!(
                "Akapit {k}: {w} {w} [[Nieistniejąca {k}]] https://example.com/{i}"
            )),
        }
    }
    Note {
        path,
        content: lines.join("\n"),
    }
}

/// The C++'s BRULION_TEST_SLOWDOWN (sanitizer builds), here also 4 for an unoptimised build.
fn slowdown() -> u128 {
    let env: u128 = std::env::var("BRULION_TEST_SLOWDOWN")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    if cfg!(debug_assertions) { env * 4 } else { env }
}

fn notes(total: usize) -> Vec<Note> {
    (0..total).map(|i| synthetic_note(i, total)).collect()
}

fn build(index: &mut VaultIndex, notes: &[Note]) -> u128 {
    let timer = Instant::now();
    index.begin_batch(Links::Now);
    for n in notes {
        index.update(&n.path, &n.content);
    }
    index.end_batch(Links::Now);
    timer.elapsed().as_millis()
}

#[test]
fn bulk_index_and_views() {
    const TOTAL: usize = 3000;
    let notes = notes(TOTAL);
    let mut index = VaultIndex::default();
    let indexing = build(&mut index, &notes);
    assert_eq!(index.paths().len(), TOTAL);
    assert!(indexing < 20000 * slowdown(), "indexing took {indexing} ms");

    let timer = Instant::now();
    let tasks = index.tasks();
    let tags = index.tags();
    let suggestions = index.suggest_pages("stro", 20);
    let blocks = index.suggest_blocks("tekst kawa", 20);
    let backlinks = index.backlinks("Strony/Folder 7/Strona 7.md");
    let unlinked = index.unlinked_references("Strony/Folder 7/Strona 7.md");
    let graph = index.graph(true, true);
    let views = timer.elapsed().as_millis();
    assert!(tasks.len() > TOTAL * 4);
    assert!(tags.len() > 10);
    assert_eq!(suggestions.len(), 20);
    assert!(!blocks.is_empty());
    assert!(!backlinks.is_empty());
    assert!(unlinked.len() <= MAX_UNLINKED_REFERENCES);
    assert!(graph.nodes.len() > TOTAL);
    assert!(views < 10000 * slowdown(), "views took {views} ms");

    // Incremental edits stay cheap.
    let timer = Instant::now();
    for (i, n) in notes.iter().enumerate().take(50) {
        index.update(&n.path, &format!("{}\n- edycja {i}", n.content));
    }
    index.remove(&notes[60].path);
    index.rename(&notes[61].path, "Nowe/Strona 61.md", &notes[61].content);
    index.flush_search();
    let edits = timer.elapsed().as_millis();
    assert_eq!(index.paths().len(), TOTAL - 1);
    assert!(edits < 5000 * slowdown(), "edits took {edits} ms");
    eprintln!(
        "[perf] index {TOTAL} notes: {indexing} ms; views: {views} ms; 52 edits + flush: {edits} ms"
    );
}

// Enable after fork B's search and query merge (replace `any()` with `all()`).
#[test]
fn bulk_index_and_queries() {
    use brulion_index::query::DEFAULT_QUERY_LIMIT;
    use brulion_index::query::{QueryOptions, parse_query};
    use brulion_index::run_query;
    use jiff::civil::{Weekday, date};
    const TOTAL: usize = 3000;
    let notes = notes(TOTAL);
    let mut index = VaultIndex::default();
    let indexing = build(&mut index, &notes);
    assert_eq!(index.paths().len(), TOTAL);
    assert!(indexing < 20000 * slowdown(), "indexing took {indexing} ms");

    let timer = Instant::now();
    let hits = index.search("zolw", 50);
    let first_search = timer.elapsed().as_millis();
    assert!(!hits.is_empty());
    assert!(
        first_search < 20000 * slowdown(),
        "first search took {first_search} ms"
    );

    let timer = Instant::now();
    assert!(!index.search("spotkanie raport", 50).is_empty());
    assert!(!index.search("spotkanei", 50).is_empty()); // fuzzy over the whole dictionary
    assert!(!index.search("s", 50).is_empty()); // prefix of thousands of terms
    let tasks = index.tasks();
    let tags = index.tags();
    let suggestions = index.suggest_pages("stro", 20);
    let blocks = index.suggest_blocks("tekst kawa", 20);
    let backlinks = index.backlinks("Strony/Folder 7/Strona 7.md");
    let unlinked = index.unlinked_references("Strony/Folder 7/Strona 7.md");
    let graph = index.graph(true, true);
    let today = date(2026, 6, 1);
    let options = QueryOptions::default();
    let run = |source: &str| {
        let q = parse_query(source).expect("valid");
        run_query(&q, &index, today, Weekday::Monday, &options)
    };
    let result = run("status:open due:<=2026-06-30 tag:kawa sort:due limit:50");
    let text = run("type:blocks \"łódź\" group:page");
    // Unfiltered, sorted and grouped: every task / block of the vault goes through the sort.
    let broad = run("type:tasks sort:due,-priority,page");
    let all_blocks = run("type:blocks sort:page,-date group:tag");
    let queries = timer.elapsed().as_millis();
    assert_eq!(broad.total, TOTAL * 8);
    assert_eq!(broad.items.len(), DEFAULT_QUERY_LIMIT);
    assert!(all_blocks.total > TOTAL * 10);
    assert!(!all_blocks.groups.is_empty());

    assert!(tasks.len() > TOTAL * 4);
    assert!(tags.len() > 10);
    assert_eq!(suggestions.len(), 20);
    assert!(!blocks.is_empty());
    assert!(!backlinks.is_empty());
    assert!(unlinked.len() <= MAX_UNLINKED_REFERENCES);
    assert!(graph.nodes.len() > TOTAL);
    assert!(result.total > 0);
    assert!(text.total > 0);
    assert!(queries < 10000 * slowdown(), "queries took {queries} ms");

    // Incremental edits stay cheap.
    let timer = Instant::now();
    for (i, n) in notes.iter().enumerate().take(50) {
        index.update(&n.path, &format!("{}\n- edycja {i}", n.content));
    }
    index.remove(&notes[60].path);
    index.rename(&notes[61].path, "Nowe/Strona 61.md", &notes[61].content);
    assert!(!index.search("edycja", 50).is_empty());
    let edits = timer.elapsed().as_millis();
    assert_eq!(index.paths().len(), TOTAL - 1);
    assert!(edits < 5000 * slowdown(), "edits took {edits} ms");

    eprintln!(
        "[perf] index {TOTAL} notes: {indexing} ms; first search (builds the search index): {first_search} ms; other queries: {queries} ms; 52 edits + search: {edits} ms"
    );
}
