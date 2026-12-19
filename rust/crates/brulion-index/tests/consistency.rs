//! `tst_index_consistency.cpp`: incremental upkeep — after every update / remove / rename of a
//! deterministic random sequence, everything the index derives equals a fresh index of the same
//! files; also with notes prepared on other threads, with links resolved at a batch's end and with
//! a full-text index built elsewhere. The change log names every note whose tasks, reminders,
//! links or shown block texts changed.
//!
//! The random sequences come from `common::compare::Rng` (the C++'s `QRandomGenerator(seed)` gives
//! other ones): the same properties over other edits.

#![allow(clippy::type_complexity, clippy::needless_late_init)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use brulion_index::*;
use brulion_markdown::LinkKind;
use common::compare::*;
use jiff::civil::Time;

const PATHS: &[&str] = &[
    "A.md",
    "B.md",
    "x/A.md",
    "x/C.md",
    "y/z/B.md",
    "Ż.md",
    "C.md",
    "img.png",
    "x/img.png",
    "journals/2026-10-14.md",
    "D.md",
    "y/Ż.md",
];

const LINES: &[&str] = &[
    "- [[A]]",
    "- [[b#Nagłówek]]",
    "- [[C|ce]] i [[x/A]]",
    "- [[Ż]] oraz [[ż]]",
    "- ![[img.png]]",
    "- ((id1)) i !((id2))",
    "- tekst ^id1",
    "- inne ^id2",
    "- #tag1 i #Tag2/sub",
    "- [ ] zadanie 📅 2026-10-15 #tag1",
    "- przypomnienie ⏰ 2026-10-16 10:00",
    "- [link](../A.md) i [b](B.md)",
    "- [[D]] [[E]] [[Brak]]",
    "- samo [[#Nagłówek]] i [[#^id1]]",
    "Akapit o żółwiu i A oraz D.",
    "- [ ] najpierw 🆔 t1",
    "- [x] gotowe 🆔 t2",
    "- [ ] potem ⛔ t1,t2",
    "- [/] czeka 🆔 t3 ⛔ t4",
    "- [ ] w kółko 🆔 t4 ⛔ t3",
    "- [ ] brak ⛔ nieznane",
];

const HEADERS: &[&str] = &[
    "",
    "---\naliases: [E]\n---\n",
    "---\naliases: [A, Brak]\ntags: [Strona]\n---\n",
    "alias:: D\ntags:: logseq\n\n",
];

fn random_content(rng: &mut Rng) -> String {
    let mut out = HEADERS[rng.bounded(HEADERS.len())].to_owned();
    let n = 1 + rng.bounded(5);
    for _ in 0..n {
        out += LINES[rng.bounded(LINES.len())];
        out.push('\n');
    }
    out
}

const TRICKY_PATHS: &[&str] = &[
    "A.md",
    "a.md",
    "x/A.md",
    "x/sub/A.md",
    "Ż.md",
    "x/Z\u{307}.md",
    "y/z/c.markdown",
    "C.md",
    "img.png",
    "x/IMG.PNG",
    "Spotkanie 14.10.md",
    "q/Q.md",
];

const TRICKY_LINES: &[&str] = &[
    "- [[a]] i [[A]]",
    "- [[./A]] [[../A]] [[/A]]",
    "- [[sub/A]] [[x/sub/a]]",
    "- [[ż]] [[Ż]] [[x/ż.md]] [[z\u{307}]]",
    "- [[c]] [[C.markdown]] [[y/z/c]]",
    "- ![[img.png]] ![[IMG.png]] ![[x/img.png]]",
    "- [r](../C.md) [s](./A.md) [t](/q/Q.md) [u](Spotkanie%2014.10.md)",
    "- [[Spotkanie 14.10]] [[q]] [[Q|kju]]",
    "- [[Alias/W]] [[W]] [[img]]",
    "- ((id1)) tekst ^id1",
];

const TRICKY_HEADERS: &[&str] = &[
    "",
    "---\naliases: [Alias/W, img]\n---\n",
    "---\naliases: [q, ż]\n---\n",
    "alias:: W, c\n\n",
];

fn tricky_content(rng: &mut Rng) -> String {
    let mut out = TRICKY_HEADERS[rng.bounded(TRICKY_HEADERS.len())].to_owned();
    let n = 1 + rng.bounded(4);
    for _ in 0..n {
        out += TRICKY_LINES[rng.bounded(TRICKY_LINES.len())];
        out.push('\n');
    }
    out
}

fn is_note(p: &str) -> bool {
    p.ends_with(".md") || p.ends_with(".markdown")
}

/// A fresh index of `files` (in path order).
fn fresh_of(files: &BTreeMap<String, String>, config: Option<VaultConfig>) -> VaultIndex {
    let mut fresh = VaultIndex::new(config.unwrap_or_default());
    let sorted: BTreeMap<&String, &String> = files.iter().collect();
    for (p, c) in sorted {
        fresh.update(p, c);
    }
    fresh
}

#[test]
fn random_edits_match_fresh_index() {
    for seed in [1u64, 7, 42, 2026] {
        let mut rng = Rng::new(seed);
        let mut index = VaultIndex::default();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for step in 0..150 {
            let path = PATHS[rng.bounded(PATHS.len())];
            let op = rng.bounded(100);
            let what;
            if op < 55 {
                let content = if path.ends_with(".md") {
                    random_content(&mut rng)
                } else {
                    String::new()
                };
                files.insert(path.into(), content.clone());
                index.update(path, &content);
                what = format!("update {path}");
            } else if op < 70 {
                files.remove(path);
                index.remove(path);
                what = format!("remove {path}");
            } else if op < 90 {
                let to = PATHS[rng.bounded(PATHS.len())];
                if !files.contains_key(path)
                    || to == path
                    || to.ends_with(".md") != path.ends_with(".md")
                {
                    continue;
                }
                let content = if rng.bounded(2) == 1 {
                    files[path].clone()
                } else {
                    random_content(&mut rng)
                };
                files.remove(path);
                let stored = if to.ends_with(".md") {
                    content
                } else {
                    String::new()
                };
                files.insert(to.into(), stored.clone());
                index.rename(path, to, &stored);
                what = format!("rename {path} -> {to}");
            } else {
                let Some(c) = files.get(path).cloned() else {
                    continue;
                };
                index.update(path, &c);
                what = format!("touch {path}");
            }
            let fresh = fresh_of(&files, None);
            compare_indexes(&index, &fresh, &format!("seed {seed} step {step}: {what}"));
        }
    }
}

#[test]
fn tricky_names_match_fresh_index() {
    for seed in [3u64, 11, 123, 4242, 77777] {
        let mut rng = Rng::new(seed);
        let mut index = VaultIndex::default();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for step in 0..200 {
            let path = TRICKY_PATHS[rng.bounded(TRICKY_PATHS.len())];
            let op = rng.bounded(100);
            let what;
            if op < 60 {
                let content = if is_note(path) {
                    tricky_content(&mut rng)
                } else {
                    String::new()
                };
                files.insert(path.into(), content.clone());
                index.update(path, &content);
                what = format!("update {path}");
            } else if op < 75 {
                files.remove(path);
                index.remove(path);
                what = format!("remove {path}");
            } else {
                let to = TRICKY_PATHS[rng.bounded(TRICKY_PATHS.len())];
                if !files.contains_key(path) || to == path || is_note(to) != is_note(path) {
                    continue;
                }
                let content = if rng.bounded(2) == 1 {
                    files[path].clone()
                } else {
                    tricky_content(&mut rng)
                };
                files.remove(path);
                let stored = if is_note(to) { content } else { String::new() };
                files.insert(to.into(), stored.clone());
                index.rename(path, to, &stored);
                what = format!("rename {path} -> {to}");
            }
            let fresh = fresh_of(&files, None);
            compare_indexes(
                &index,
                &fresh,
                &format!("seed {seed} tricky step {step}: {what}"),
            );
        }
    }
}

#[test]
fn prepared_updates_match_fresh_index() {
    for seed in [5u64, 99, 31337] {
        let mut rng = Rng::new(seed);
        let mut index = VaultIndex::default();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for step in 0..160 {
            let path = TRICKY_PATHS[rng.bounded(TRICKY_PATHS.len())];
            let op = rng.bounded(100);
            let what;
            if op < 70 {
                let content = if is_note(path) {
                    tricky_content(&mut rng)
                } else {
                    String::new()
                };
                files.insert(path.into(), content.clone());
                if step % 2 == 0 && is_note(path) {
                    let config = index.config().clone();
                    let save = step % 4 == 0;
                    let (p, c) = (path.to_owned(), content.clone());
                    let prepared = std::thread::spawn(move || {
                        if save {
                            VaultIndex::prepare_save(&p, &c, &config, &jiff::tz::TimeZone::UTC)
                        } else {
                            VaultIndex::prepare(&p, &c, &config, &jiff::tz::TimeZone::UTC)
                        }
                    })
                    .join()
                    .expect("worker");
                    assert!(prepared.is_valid());
                    assert_eq!(prepared.path(), path);
                    assert_eq!(prepared.content_key(), content_key(&content));
                    index.update_prepared(prepared, None);
                    what = format!("prepared {path}");
                } else {
                    index.update(path, &content);
                    what = format!("update {path}");
                }
            } else {
                files.remove(path);
                index.remove(path);
                what = format!("remove {path}");
            }
            let fresh = fresh_of(&files, None);
            compare_indexes(
                &index,
                &fresh,
                &format!("seed {seed} prepared step {step}: {what}"),
            );
        }
    }
}

#[test]
fn links_at_batch_end_match_fresh_index() {
    for seed in [3u64, 77, 4242, 90001] {
        let mut rng = Rng::new(seed);
        let mut index = VaultIndex::default();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for round in 0..40 {
            let nesting = rng.bounded(3); // 0: alone, 1: inside a Now batch, 2: around one
            // (The lists built before the batch must follow what its end resolves.)
            let _ = index.missing_pages();
            let _ = index.backlinks("A.md");
            if nesting == 1 {
                index.begin_batch(Links::Now);
            }
            index.begin_batch(Links::AtEnd);
            if nesting == 2 {
                index.begin_batch(Links::Now);
            }
            let steps = 1 + rng.bounded(12);
            for _ in 0..steps {
                let path = TRICKY_PATHS[rng.bounded(TRICKY_PATHS.len())];
                let op = rng.bounded(100);
                if op < 60 {
                    let content = if is_note(path) {
                        tricky_content(&mut rng)
                    } else {
                        String::new()
                    };
                    files.insert(path.into(), content.clone());
                    if op < 30 && is_note(path) {
                        let prepared = VaultIndex::prepare(
                            path,
                            &content,
                            index.config(),
                            &jiff::tz::TimeZone::UTC,
                        );
                        index.update_prepared(prepared, None);
                    } else {
                        index.update(path, &content);
                    }
                } else if op < 80 {
                    files.remove(path);
                    index.remove(path);
                } else if files.contains_key(path) {
                    let to = TRICKY_PATHS[rng.bounded(TRICKY_PATHS.len())];
                    if to == path || files.contains_key(to) || is_note(path) != is_note(to) {
                        continue;
                    }
                    let content = files.remove(path).expect("present");
                    files.insert(to.into(), content.clone());
                    index.rename(path, to, &content);
                }
            }
            if nesting == 2 {
                index.end_batch(Links::Now);
            }
            index.end_batch(Links::AtEnd);
            if nesting == 1 {
                index.end_batch(Links::Now);
            }
            let fresh = fresh_of(&files, None);
            compare_indexes(
                &index,
                &fresh,
                &format!("seed {seed} batch {round} (nesting {nesting})"),
            );
        }
    }
}

#[test]
fn prepared_save_keeps_tag_spellings() {
    let mut by_update = VaultIndex::default();
    let mut by_prepared = VaultIndex::default();
    let versions = [
        "- zakupy #Żółw\n- mleko #praca\n",
        "- zakupy #ŻÓŁW\n- mleko #praca\n",
        "- zakupy, chleb #ŻÓŁW\n- mleko #praca\n",
        "---\ntags: [Łódź]\n---\n- zakupy #żółw\n- mleko #praca #łódź\n",
    ];
    let spelled = ["Żółw", "ŻÓŁW", "ŻÓŁW", "żółw"];
    for (i, v) in versions.iter().enumerate() {
        by_update.update("Zakupy.md", v);
        let prepared = VaultIndex::prepare_save(
            "Zakupy.md",
            v,
            by_prepared.config(),
            &jiff::tz::TimeZone::UTC,
        );
        by_prepared.update_prepared(prepared, None);
        assert_eq!(
            describe_tags(&by_prepared.tags()),
            describe_tags(&by_update.tags())
        );
        let tags = by_prepared.tags();
        let turtle = tags.iter().find(|t| t.tag == "żółw").expect("żółw");
        assert_eq!(turtle.display, spelled[i]);
    }
    compare_indexes(&by_prepared, &by_update, "tag spellings");
}

#[test]
fn update_prepared_rules() {
    let mut index = VaultIndex::default();
    index.update("A.md", "- [[B]] #żółw");
    let version = index.version();
    let p = VaultIndex::prepare(
        "A.md",
        "- [[B]] #żółw",
        index.config(),
        &jiff::tz::TimeZone::UTC,
    );
    index.update_prepared(p, None);
    assert_eq!(index.version(), version);
    let other = VaultConfig {
        journals_folder: "dziennik".into(),
        ..Default::default()
    };
    index.update_prepared(
        VaultIndex::prepare(
            "dziennik/2026-10-28.md",
            "- dzień",
            &other,
            &jiff::tz::TimeZone::UTC,
        ),
        None,
    );
    assert!(
        index
            .note("dziennik/2026-10-28.md")
            .unwrap()
            .journal_date
            .is_none()
    );
    let mut journals = VaultIndex::new(other.clone());
    journals.update_prepared(
        VaultIndex::prepare(
            "dziennik/2026-10-28.md",
            "- dzień",
            &VaultConfig::default(),
            &jiff::tz::TimeZone::UTC,
        ),
        None,
    );
    assert_eq!(
        journals
            .note("dziennik/2026-10-28.md")
            .unwrap()
            .journal_date,
        Some(common::date(2026, 10, 28))
    );
    let p = VaultIndex::prepare(
        ".trash/X.md",
        "- x",
        index.config(),
        &jiff::tz::TimeZone::UTC,
    );
    index.update_prepared(p, None);
    assert!(index.note(".trash/X.md").is_none());
    let p = VaultIndex::prepare(
        "X.sync-conflict-20261028-120000-ABCDEFG.md",
        "- x",
        index.config(),
        &jiff::tz::TimeZone::UTC,
    );
    index.update_prepared(p, None);
    assert_eq!(
        common::strs(&index.paths()),
        ["A.md", "dziennik/2026-10-28.md"]
    );
    index.update_prepared(PreparedNote::default(), None);
    assert_eq!(index.paths().len(), 2);
    // Fingerprints: the fields parsing depends on.
    let mut c = VaultConfig::default();
    let base = parse_fingerprint(&c);
    c.journal_mode = brulion_markdown::NoteMode::Document; // (newPagesFolder has no field here)
    assert_eq!(parse_fingerprint(&c), base);
    c.default_reminder_time = Time::constant(7, 30, 0, 0);
    assert_ne!(parse_fingerprint(&c), base);
    assert_ne!(content_key("żółw"), content_key("zolw"));
    assert_eq!(content_key(""), 0xcbf29ce484222325);
}

#[test]
fn reserved_sequences_keep_path_order() {
    let notes = [
        "a.md",
        "b.md",
        "c.md",
        "journals/2026-10-27.md",
        "journals/2026-10-28.md",
    ];
    let mut serial = VaultIndex::default();
    for p in notes {
        serial.update(p, &format!("- {p}"));
    }
    let mut loaded = VaultIndex::default();
    let base = loaded.reserve_sequence(notes.len());
    for i in (0..notes.len()).rev() {
        let p = VaultIndex::prepare(
            notes[i],
            &format!("- {}", notes[i]),
            loaded.config(),
            &jiff::tz::TimeZone::UTC,
        );
        loaded.update_prepared(p, Some(base + i as u64));
    }
    assert_eq!(describe_recency(&loaded), describe_recency(&serial));
    loaded.update("a.md", "- zmieniona");
    assert_eq!(describe_recency(&loaded)[0], "a.md");
}

#[test]
fn adopt_search_validates() {
    use brulion_index::search::SearchIndex;
    let mut files: BTreeMap<String, String> = [
        ("Żółw.md", "- spotkanie z żółwiem"),
        ("Zmieniona.md", "- stara treść spotkanie"),
        ("Usunięta.md", "- spotkanie usunięte"),
        ("Bez dokumentu.md", "- żółw bez dokumentu"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .collect();
    let mut built = SearchIndex::default();
    for (path, text) in &files {
        if path == "Bez dokumentu.md" {
            continue;
        }
        let n = brulion_markdown::parse_note(
            path,
            text,
            &VaultConfig::default(),
            &jiff::tz::TimeZone::UTC,
        );
        built.set_document(
            path,
            SearchIndex::prepare(&n.title, &n.aliases, text),
            content_key(text),
        );
    }
    built.set_document(
        "Obca.md",
        SearchIndex::prepare("Obca", &[] as &[&str], "spotkanie"),
        1,
    );
    files.insert("Zmieniona.md".into(), "- nowa treść spotkanei".into());
    files.remove("Usunięta.md");
    let mut index = VaultIndex::default();
    index.set_search_built_elsewhere(true);
    for (p, c) in &files {
        index.update(p, c);
    }
    index.adopt_search(built);
    assert_eq!(index.pending_search_documents(), 2);
    let fresh = fresh_of(&files, None);
    for q in ["zolw", "żółw", "spotkanie", "spot", "spotkanei", "stara"] {
        assert_eq!(
            describe_search(&index.search(q, DEFAULT_SEARCH_LIMIT)),
            describe_search(&fresh.search(q, DEFAULT_SEARCH_LIMIT)),
            "{q}"
        );
    }
    assert_eq!(index.pending_search_documents(), 0);
}

/// What a note shows that may depend on other notes or change with it.
fn fingerprint(index: &VaultIndex, path: &str) -> Option<String> {
    let note = index.note(path)?;
    let mut parts = describe_tasks(&index.tasks_of(path));
    parts.extend(describe_reminders(&index.reminders_of(path)));
    for t in index.tasks_of(path) {
        parts.push(format!(
            "deps {} {} {}",
            t.block,
            index.is_task_blocked(path, t.block),
            index.is_task_blocking(path, t.block)
        ));
    }
    parts.push(note.journal_date.map_or("-".to_owned(), |d| d.to_string()));
    parts.push(note.title.clone());
    for l in index.outgoing_links(path) {
        parts.push(format!(
            "{}->{}",
            l.link.from,
            l.target.as_deref().unwrap_or("")
        ));
        let shown = l.link.kind == LinkKind::BlockRef || l.link.kind == LinkKind::BlockEmbed;
        if shown
            && !l.link.block_id.is_empty()
            && let Some(r) = index.block_by_id(&l.link.block_id)
        {
            parts.push(
                index
                    .note(&r.path)
                    .and_then(|n| n.blocks.get(r.block))
                    .map_or("?".to_owned(), |b| b.text.as_str().to_owned()),
            );
        }
    }
    Some(parts.join("\n"))
}

fn fingerprints(index: &VaultIndex) -> BTreeMap<String, String> {
    index
        .paths()
        .iter()
        .map(|p| (p.to_string(), fingerprint(index, p).unwrap_or_default()))
        .collect()
}

#[test]
fn change_log_names_every_dependent() {
    for seed in [1u64, 7, 42, 2026] {
        let mut rng = Rng::new(seed);
        let mut index = VaultIndex::default();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        for step in 0..200 {
            let before = fingerprints(&index);
            let mut files0 = common::strs(&index.paths());
            files0.extend(common::strs(&index.attachments()));
            let version = index.version();
            let path = PATHS[rng.bounded(PATHS.len())];
            let op = rng.bounded(100);
            let what;
            if op < 60 {
                let content = if path.ends_with(".md") {
                    random_content(&mut rng)
                } else {
                    String::new()
                };
                files.insert(path.into(), content.clone());
                index.update(path, &content);
                what = format!("update {path}");
            } else if op < 75 {
                files.remove(path);
                index.remove(path);
                what = format!("remove {path}");
            } else {
                let to = PATHS[rng.bounded(PATHS.len())];
                if !files.contains_key(path)
                    || to == path
                    || to.ends_with(".md") != path.ends_with(".md")
                {
                    continue;
                }
                let content = if rng.bounded(2) == 1 {
                    files[path].clone()
                } else {
                    random_content(&mut rng)
                };
                files.remove(path);
                let stored = if to.ends_with(".md") {
                    content
                } else {
                    String::new()
                };
                files.insert(to.into(), stored.clone());
                index.rename(path, to, &stored);
                what = format!("rename {path} -> {to}");
            }
            let ctx = format!("seed {seed} step {step}: {what}");
            let changes = index.changes_since(version);
            assert!(changes.complete, "{ctx}");
            let notes: Vec<String> = common::strs(&changes.notes);
            let mut sorted = notes.clone();
            sorted.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
            assert_eq!(notes, sorted, "{ctx}");
            let after = fingerprints(&index);
            let all: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
            for p in all {
                if before.get(p) != after.get(p) {
                    assert!(notes.contains(p), "{ctx} — not logged: {p}");
                }
            }
            let mut files1 = common::strs(&index.paths());
            files1.extend(common::strs(&index.attachments()));
            if files0 != files1 {
                assert!(changes.names, "{ctx}");
            }
            if version == index.version() {
                assert!(changes.notes.is_empty() && !changes.names, "{ctx}");
            }
        }
    }
}

// queryCacheEqualsRunQuery: needs the query module (fork B). Enable by removing the `cfg`.
#[test]
fn query_cache_equals_run_query() {
    use brulion_index::query::*;
    const QUERY_LINES_EXTRA: &[&str] = &[
        "- [ ] pilne ⏫ 📅 2026-10-12 #tag2/sub",
        "- [/] w toku 🔼 ⏳ 2026-10-14 [[A]]",
        "- [x] zrobione ✅ 2026-10-13 #tag1",
        "- dwa ⏰ 2026-10-14 08:00 i ⏰ 2026-10-14 08:00",
        "- [ ] cykliczne 🔁 every week 📅 2026-10-16 ⏰ 2026-10-15 18:00",
        "  - podpunkt o żółwiu #tag1 [[Ż]]",
        "- [-] anulowane 📅 2026-10-01 ⏰ 2026-10-13 07:00",
        "```query\ntag:tag1\n```",
    ];
    const QUERY_HEADERS_EXTRA: &[&str] = &[
        "---\ntags: [strona]\nstatus: aktywny\n---\n",
        "typ:: projekt\n\n",
    ];
    let query_lines: Vec<&str> = LINES.iter().chain(QUERY_LINES_EXTRA).copied().collect();
    let query_headers: Vec<&str> = HEADERS.iter().chain(QUERY_HEADERS_EXTRA).copied().collect();
    let query_content = |rng: &mut Rng| {
        let mut out = query_headers[rng.bounded(query_headers.len())].to_owned();
        let n = 1 + rng.bounded(6);
        for _ in 0..n {
            out += query_lines[rng.bounded(query_lines.len())];
            out.push('\n');
        }
        out
    };
    let describe_item = |item: &QueryItem| {
        format!(
            "{}#{:?}|{:?}|{:?}",
            item.path, item.block, item.task, item.reminder
        )
    };
    let describe_result = |r: &QueryResult| {
        let mut out = vec![format!("type {:?} total {}", r.kind, r.total)];
        out.extend(r.items.iter().map(describe_item));
        for g in &r.groups {
            out.push(format!("group {}|{}", g.key, g.label));
            out.extend(g.items.iter().map(|i| format!("  {}", describe_item(i))));
        }
        out
    };
    let sources = [
        "type:tasks status:open due:<=+7d sort:due",
        "#tag1 sort:-priority",
        "ref:[[A]]",
        "page:Ż",
        "page:this",
        "[[x/A]] -tag:tag2/sub",
        "type:reminders sort:remind",
        "type:blocks \"żółw\"",
        "type:pages tag:strona",
        "type:pages sort:page",
        "group:tag",
        "group:page limit:3",
        "path:x/",
        "due:none",
        "remind:overdue",
        "type:tasks sort:page,-status limit:5",
        "is:blocked",
        "-is:blocked status:open sort:due",
        "is:blocking,blocked group:status",
    ];
    let queries: Vec<Query> = sources
        .iter()
        .map(|s| parse_query(s).expect("parses"))
        .collect();
    let options = QueryOptions {
        current_path: "x/A.md".into(),
        now: Some(Time::constant(12, 0, 0, 0)),
        ..Default::default()
    };
    let today = common::TODAY;
    for seed in [3u64, 17, 404, 2026] {
        let mut caches: Vec<QueryCache> =
            (0..queries.len()).map(|_| QueryCache::default()).collect();
        let mut rng = Rng::new(seed);
        let mut index = VaultIndex::default();
        let mut files: BTreeMap<String, String> = BTreeMap::new();
        let mut partial = 0;
        for step in 0..120 {
            let path = PATHS[rng.bounded(PATHS.len())];
            let op = rng.bounded(100);
            if op < 65 {
                let content = if path.ends_with(".md") {
                    query_content(&mut rng)
                } else {
                    String::new()
                };
                files.insert(path.into(), content.clone());
                index.update(path, &content);
            } else if op < 78 {
                files.remove(path);
                index.remove(path);
            } else {
                let to = PATHS[rng.bounded(PATHS.len())];
                if !files.contains_key(path)
                    || to == path
                    || to.ends_with(".md") != path.ends_with(".md")
                {
                    continue;
                }
                let content = if rng.bounded(2) == 1 {
                    files[path].clone()
                } else {
                    query_content(&mut rng)
                };
                files.remove(path);
                let stored = if to.ends_with(".md") {
                    content
                } else {
                    String::new()
                };
                files.insert(to.into(), stored.clone());
                index.rename(path, to, &stored);
            }
            let fresh = fresh_of(&files, None);
            for q in 0..queries.len() {
                if (step + q) % 3 == 1 {
                    continue;
                }
                let cached = caches[q].run(
                    &queries[q],
                    &index,
                    today,
                    jiff::civil::Weekday::Monday,
                    &options,
                );
                if !caches[q].last_sync().full {
                    partial += 1;
                }
                assert_eq!(
                    describe_result(&cached),
                    describe_result(&run_query(
                        &queries[q],
                        &index,
                        today,
                        jiff::civil::Weekday::Monday,
                        &options
                    )),
                    "step {step}, query {}",
                    sources[q]
                );
                assert_eq!(
                    describe_result(&cached),
                    describe_result(&run_query(
                        &queries[q],
                        &fresh,
                        today,
                        jiff::civil::Weekday::Monday,
                        &options
                    ))
                );
                assert_eq!(caches[q].total(), cached.total);
            }
        }
        assert!(partial > 100);
    }
}

#[test]
fn property_lists_follow_edits() {
    let mut index = VaultIndex::default();
    let mut files: BTreeMap<String, String> = [
        (
            "Projekt.md",
            "---\nstatus: aktywny\ntags: [praca]\n---\n- treść\n",
        ),
        ("Żółw.md", "status:: Aktywny\nmiasto:: Łódź\n\n- tekst\n"),
        ("Inny.md", "- bez właściwości\n"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .collect();
    let check = |index: &VaultIndex, files: &BTreeMap<String, String>, step: &str| {
        let fresh = fresh_of(files, None);
        compare_indexes(index, &fresh, step);
    };
    for (p, c) in &files {
        index.update(p, c);
    }
    check(&index, &files, "start");
    for (path, content, step) in [
        (
            "Projekt.md",
            "---\nstatus: zamknięty\ntags: [praca]\npriorytet: 2\n---\n- treść\n",
            "property edit",
        ),
        (
            "Żółw.md",
            "status:: Aktywny\nmiasto:: Łódź\n\n- inny tekst o żółwiu\n",
            "body edit",
        ),
    ] {
        files.insert(path.into(), content.into());
        index.update(path, content);
        check(&index, &files, step);
    }
    let moved = files.remove("Żółw.md").expect("present");
    files.insert("Archiwum/Żółw.md".into(), moved.clone());
    index.rename("Żółw.md", "Archiwum/Żółw.md", &moved);
    check(&index, &files, "rename");
    files.remove("Projekt.md");
    index.remove("Projekt.md");
    check(&index, &files, "remove");
    files.insert(
        "Inny.md".into(),
        "miasto:: Kraków\n\n- teraz z właściwością\n".into(),
    );
    index.update("Inny.md", "miasto:: Kraków\n\n- teraz z właściwością\n");
    check(&index, &files, "property added");
}

#[test]
fn config_change_matches_fresh_index() {
    let mut rng = Rng::new(99);
    let mut index = VaultIndex::default();
    let mut files: BTreeMap<String, String> = BTreeMap::new();
    for p in PATHS {
        let content = if p.ends_with(".md") {
            random_content(&mut rng)
        } else {
            String::new()
        };
        files.insert((*p).into(), content.clone());
        index.update(p, &content);
    }
    files.insert("daily/14.10.2026.md".into(), "- ⏰ 2026-10-15".into());
    index.update("daily/14.10.2026.md", "- ⏰ 2026-10-15");
    let config = VaultConfig {
        journals_folder: "daily".into(),
        journal_file_format: "dd.MM.yyyy".into(),
        default_reminder_time: Time::constant(6, 0, 0, 0),
        ..Default::default()
    };
    index.set_config(config.clone());
    let fresh = fresh_of(&files, Some(config));
    compare_indexes(&index, &fresh, "config");
    assert_eq!(index.journals().len(), 1);
}
