//! tst_index_search.cpp's tests that need a VaultIndex: VaultIndex::search (excerpts, lines, the
//! background upkeep and the search worker), suggest_pages, suggest_blocks, suggest_tags.
//!
//! The C++ builds pending documents on the event loop (a timer, a few milliseconds per turn) or on
//! a worker the index was given. Here the host drives it: [`VaultIndex::search_step`] stands for
//! one event-loop turn (its `out_of_time` for the slice's clock), `take_search_job` /
//! `SearchJob::run` / `apply_search_job` for a job on the pool and its queued delivery.

mod common_query;

use brulion_index::{BlockRef, PageSuggestion, SearchHit, SearchJob, VaultIndex};
use brulion_markdown::BlockKind;
use brulion_util::strings::utf16_len;
use common_query::{Rng, block_text, built};

fn hit_paths(hits: &[SearchHit]) -> Vec<String> {
    hits.iter().map(|h| h.path.to_string()).collect()
}

fn suggestion_paths(list: &[PageSuggestion]) -> Vec<String> {
    list.iter().map(|s| s.path.to_string()).collect()
}

fn describe_search(hits: &[SearchHit]) -> Vec<String> {
    hits.iter()
        .map(|h| {
            format!(
                "{}:{}:{}",
                h.path,
                h.line.map_or(-1, |l| l as i64),
                h.excerpt
            )
        })
        .collect()
}

fn worker_note(i: usize, version: usize) -> String {
    format!(
        "# Notatka {i}\n- Zażółć gęślą jaźń, wersja {version} o {}\n- spotkanie numer {i} w Łodzi\n",
        if version % 2 == 1 {
            "łosiu"
        } else {
            "żubrze"
        }
    )
}

fn worker_results(index: &VaultIndex) -> Vec<String> {
    let mut out = Vec::new();
    for q in [
        "zazolc",
        "losiu",
        "zubrze",
        "wersja 3",
        "spotkanie 7",
        "notatka",
        "lodzi",
        "duzy",
    ] {
        out.extend(describe_search(&index.search(q, 50)));
        out.push("--".into());
    }
    out
}

fn fresh_results(index: &VaultIndex) -> Vec<String> {
    let mut fresh = VaultIndex::default();
    for path in index.paths().iter() {
        fresh.update(path, &index.content(path).unwrap_or_default());
    }
    fresh.flush_search();
    worker_results(&fresh)
}

/// A job's documents prepared (on another thread, as on the pool) and delivered.
fn run_job(index: &mut VaultIndex, mut job: SearchJob) {
    let job = std::thread::spawn(move || {
        job.run();
        job
    })
    .join()
    .expect("the job runs");
    index.apply_search_job(job);
}

/// Builds every pending document through the worker.
fn drain_jobs(index: &mut VaultIndex) {
    while let Some(job) = index.take_search_job(&mut || false) {
        run_job(index, job);
    }
}

#[test]
fn search_index_warms_up_in_the_background() {
    let mut index = VaultIndex::default();
    let mut body = String::new();
    for i in 0..120 {
        body += &format!("- Zażółć gęślą jaźń, notatka o ogrodzie i remoncie numer {i}\n");
    }
    let notes = 400;
    for i in 0..notes {
        index.update(
            &format!("Notatki/Strona {i}.md"),
            &(format!("# Żółwie kod{i}\n") + &body),
        );
    }
    assert_eq!(index.pending_search_documents(), notes);
    let mut seen = std::collections::HashSet::new();
    // Each event-loop turn: about the slice's time — here 37 documents.
    while index.pending_search_documents() > 0 {
        let mut n = 0;
        index.search_step(&mut || {
            n += 1;
            n >= 37
        });
        seen.insert(index.pending_search_documents());
    }
    assert_eq!(index.pending_search_documents(), 0);
    assert!(seen.len() > 2, "built in {} step(s)", seen.len());
    assert_eq!(
        &*index.search("zolwie kod17", 50)[0].path,
        "Notatki/Strona 17.md"
    );
    index.update("Notatki/Strona 3.md", "# Inny tytuł\n");
    assert_eq!(index.pending_search_documents(), 1);
    assert_eq!(
        &*index.search("inny tytul", 50)[0].path,
        "Notatki/Strona 3.md"
    );
    assert_eq!(index.pending_search_documents(), 0);
}

#[test]
fn search_worker_drops_stale_documents() {
    let mut index = VaultIndex::default();
    index.set_search_worker(true);
    for i in 0..20 {
        index.update(&format!("Strony/Notatka {i}.md"), &worker_note(i, 0));
    }
    assert_eq!(index.pending_search_documents(), 20);
    let job = index.take_search_job(&mut || false).expect("one job");
    assert!(index.take_search_job(&mut || false).is_none()); // one job at a time
    assert_eq!(index.pending_search_documents(), 20);
    // While its documents are prepared: an edit, a removal.
    index.update("Strony/Notatka 3.md", &worker_note(3, 1));
    index.remove("Strony/Notatka 5.md");
    assert_eq!(index.pending_search_documents(), 20);
    run_job(&mut index, job); // 18 documents in, two dropped
    assert_eq!(index.pending_search_documents(), 2);
    assert_eq!(
        hit_paths(&index.search("wersja 1 losiu", 50)),
        vec!["Strony/Notatka 3.md"]
    );
    assert_eq!(index.pending_search_documents(), 0);
    assert_eq!(worker_results(&index), fresh_results(&index));
    // A job out when search() builds everything itself: its late documents are dropped.
    index.update("Strony/Notatka 7.md", &worker_note(7, 3));
    let job = index.take_search_job(&mut || false).expect("a job");
    index.flush_search();
    index.update("Strony/Notatka 7.md", &worker_note(7, 4));
    assert_eq!(index.pending_search_documents(), 1);
    run_job(&mut index, job);
    assert_eq!(index.pending_search_documents(), 1); // the version 3 document did not count
    drain_jobs(&mut index);
    assert_eq!(index.pending_search_documents(), 0);
    assert_eq!(worker_results(&index), fresh_results(&index));
    // The index goes while a job is out: the job is a value, it runs and delivers nothing.
    index.update("Strony/Notatka 8.md", &worker_note(8, 5));
    let mut job = index.take_search_job(&mut || false).expect("a job");
    drop(index);
    std::thread::spawn(move || job.run()).join().expect("runs");
}

fn worker_matches_a_synchronous_build(pool: bool) {
    let mut index = VaultIndex::default();
    index.set_search_worker(pool);
    let mut big = String::new();
    for i in 0..3000 {
        big += &format!("- Duży akapit {i}: żółta łąka, źródło i gęś\n");
    }
    for i in 0..60 {
        index.update(&format!("Strony/Notatka {i}.md"), &worker_note(i, 0));
    }
    index.update("Duży.md", &big);
    // Background work: the pool's jobs (taken now, delivered later) or event-loop steps.
    let mut out: Vec<SearchJob> = Vec::new();
    let mut background = |index: &mut VaultIndex, rng: &mut Rng, out: &mut Vec<SearchJob>| {
        if pool {
            if let Some(job) = index.take_search_job(&mut || false) {
                out.push(job);
            }
            if !out.is_empty() && rng.bounded(2) == 0 {
                let job = out.remove(0);
                run_job(index, job);
            }
        } else {
            let mut n = 0;
            let limit = 1 + rng.bounded(20);
            index.search_step(&mut || {
                n += 1;
                n >= limit
            });
        }
    };
    let settle = |index: &mut VaultIndex, out: &mut Vec<SearchJob>| {
        for job in out.drain(..) {
            run_job(index, job);
        }
        if pool {
            drain_jobs(index);
        } else {
            while index.search_step(&mut || false) {}
        }
        assert_eq!(index.pending_search_documents(), 0);
    };
    let mut rng = Rng(20261118);
    settle(&mut index, &mut out);
    assert_eq!(worker_results(&index), fresh_results(&index));
    for round in 0..6 {
        for k in 0..15 {
            let i = rng.bounded(60) as usize;
            let path = format!("Strony/Notatka {i}.md");
            match rng.bounded(4) {
                0 => index.remove(&path),
                1 => index.rename(
                    &path,
                    &format!("Inne/Notatka {i} ćma.md"),
                    &worker_note(i, round + 1),
                ),
                _ => index.update(&path, &worker_note(i, round + k + 1)),
            }
            if k % 5 == 0 {
                for _ in 0..rng.bounded(4) {
                    background(&mut index, &mut rng, &mut out);
                }
            }
        }
        index.update(
            "Duży.md",
            &(big.clone() + &format!("- dopisek {round} o łosiu\n")),
        );
        for _ in 0..rng.bounded(3) {
            background(&mut index, &mut rng, &mut out);
        }
    }
    settle(&mut index, &mut out);
    assert_eq!(worker_results(&index), fresh_results(&index));
}

#[test]
fn search_worker_matches_a_synchronous_build_thread_pool() {
    worker_matches_a_synchronous_build(true);
}

#[test]
fn search_worker_matches_a_synchronous_build_inline() {
    worker_matches_a_synchronous_build(false);
}

#[test]
fn search_finds_diacritic_insensitive() {
    let index = built();
    let hits = index.search("zolw", 50);
    assert_eq!(
        hit_paths(&hits),
        vec!["Zakupy.md", "journals/2026-10-12.md"]
    );
    assert_eq!(hits[0].title, "Zakupy");
    assert_eq!(hits[0].line, Some(4));
    assert_eq!(hits[0].excerpt, "Żółw dla dzieci");
    assert_eq!(hits[1].line, Some(2));
    assert_eq!(hits[1].excerpt, "notatka o żółwiu i zółwiach");
    assert!(hits[0].score > hits[1].score);
    assert_eq!(hit_paths(&index.search("ŻÓŁW", 50)), hit_paths(&hits));
}

#[test]
fn search_title_boost_and_aliases() {
    let index = built();
    assert_eq!(
        hit_paths(&index.search("budżet", 50))[0],
        "Projekty/Budżet.md"
    );
    let remont = index.search("remont", 50);
    assert_eq!(&*remont[0].path, "Projekty/Dom.md");
    assert!(hit_paths(&remont).contains(&"journals/2026-10-12.md".to_owned()));
    assert_eq!(remont[0].line, Some(13));
    assert_eq!(remont[0].excerpt, "Sekcja #Remont/Łazienka");
}

#[test]
fn search_and_or_fuzzy() {
    let index = built();
    assert_eq!(
        hit_paths(&index.search("kupić farbę", 50)),
        vec!["journals/2026-10-13.md"]
    );
    assert_eq!(
        hit_paths(&index.search("hydraulka", 50)),
        vec!["journals/2026-10-13.md"]
    );
    assert_eq!(
        hit_paths(&index.search("hydraulika xyzzyq", 50)),
        vec!["journals/2026-10-13.md"]
    );
    assert!(index.search("qqqqqq", 50).is_empty());
    assert!(index.search("", 50).is_empty());
    assert!(index.search("  \n ", 50).is_empty());
    assert_eq!(index.search("dom", 2).len(), 2);
    assert!(index.search("dom", 0).is_empty());
}

#[test]
fn search_line_holds_the_most_words() {
    let mut index = VaultIndex::default();
    index.update(
        "Dom.md",
        "# Dom\n\n- [x] Pomalować płot w ogrodzie\n- [ ] Umyć okna w kuchni\n\
         - [ ] Wymienić filtr w okapie w kuchni 📅 2026-11-20\n- [ ] Wymienić filtr w odkurzaczu\n",
    );
    let hits = index.search("wymienić filtr w okapie", 50);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, Some(4));
    assert!(hits[0].excerpt.contains("okapie"), "{}", hits[0].excerpt);
    assert_eq!(index.search("filtr kuchni", 50)[0].line, Some(4));
    assert_eq!(index.search("wymienić filtr", 50)[0].line, Some(4));
    assert_eq!(index.search("kuchni", 50)[0].line, Some(3));
}

#[test]
fn search_excerpt_for_title_only_match() {
    let mut index = VaultIndex::default();
    index.update(
        "Ogród zimowy.md",
        "---\ntags: [x]\n---\n\nPierwszy akapit tekstu.\n\n- drugi blok",
    );
    let hits = index.search("zimowy", 50);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, None);
    assert_eq!(hits[0].excerpt, "Pierwszy akapit tekstu.");
}

#[test]
fn search_excerpt_around_match_in_long_line() {
    let mut index = VaultIndex::default();
    let filler = "słowo ".repeat(40);
    index.update(
        "Długi.md",
        &format!("- [ ] {filler}Igła w stogu {filler}^blok1"),
    );
    let hits = index.search("igla", 50);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, Some(0));
    let excerpt = &hits[0].excerpt;
    assert!(excerpt.contains("Igła w stogu"), "{excerpt}");
    assert!(excerpt.starts_with('…'));
    assert!(excerpt.ends_with('…'));
    assert!(utf16_len(excerpt) <= 122);
}

#[test]
fn search_is_updated_incrementally() {
    let mut index = VaultIndex::default();
    index.update("a.md", "jabłko");
    assert_eq!(index.search("jablko", 50).len(), 1);
    index.update("a.md", "gruszka");
    assert!(index.search("jablko", 50).is_empty());
    assert_eq!(index.search("gruszka", 50).len(), 1);
    index.rename("a.md", "b/Owoce.md", "gruszka");
    assert_eq!(hit_paths(&index.search("gruszka", 50)), vec!["b/Owoce.md"]);
    assert_eq!(hit_paths(&index.search("owoce", 50)), vec!["b/Owoce.md"]);
    index.remove("b/Owoce.md");
    assert!(index.search("gruszka", 50).is_empty());
}

#[test]
fn search_catches_up_in_the_background() {
    let mut index = VaultIndex::default();
    for i in 0..250 {
        index.update(
            &format!("n{i}.md"),
            &format!("notatka numer {i} pomarańcza"),
        );
    }
    // The host's quiet moment: background steps until nothing is pending.
    while index.search_step(&mut || false) {}
    assert_eq!(index.pending_search_documents(), 0);
    assert_eq!(index.search("pomarancza", 1000).len(), 250);
    index.flush_search();
    assert_eq!(index.search("numer", 5).len(), 5);
}

// ---- suggest_pages ------------------------------------------------------------------------------

#[test]
fn suggest_pages() {
    let index = built();
    let rows: &[(&str, &str, &[&str], &str)] = &[
        (
            "exact, duplicate names by path length",
            "dom",
            &["Projekty/Dom.md", "Archiwum/Stare/Dom.md"],
            "",
        ),
        ("alias prefix", "rem", &["Projekty/Dom.md"], "Remont"),
        ("diacritics", "budzet", &["Projekty/Budżet.md"], ""),
        ("title beats alias", "jan", &["Ludzie/Jan Kowalski.md"], ""),
        (
            "logseq alias",
            "janek",
            &["Ludzie/Jan Kowalski.md"],
            "Janek",
        ),
        ("word prefix", "kowal", &["Ludzie/Jan Kowalski.md"], ""),
        ("multi-word", "jan kow", &["Ludzie/Jan Kowalski.md"], ""),
        (
            "words out of order",
            "kow jan",
            &["Ludzie/Jan Kowalski.md"],
            "",
        ),
        (
            "path",
            "projekty/",
            &["Projekty/Dom.md", "Projekty/Budżet.md"],
            "",
        ),
        ("typo", "notatkk", &["Notatki.md"], ""),
        ("upper case + spaces", "  ZAKUPY ", &["Zakupy.md"], ""),
        ("no match", "xyzxyz", &[], ""),
    ];
    for (name, prefix, expected, alias) in rows {
        let list = index.suggest_pages(prefix, 20);
        let paths = suggestion_paths(&list);
        assert_eq!(
            &paths[..expected.len().min(paths.len())],
            *expected,
            "{name}"
        );
        if expected.is_empty() {
            assert!(list.is_empty(), "{name}");
        } else {
            assert_eq!(list[0].alias, *alias, "{name}");
        }
    }
}

#[test]
fn suggest_pages_ranking() {
    let mut index = VaultIndex::default();
    for p in [
        "Kawiarnie.md",
        "Dobra kawa.md",
        "Sękawa.md",
        "Kawa.md",
        "Karwasz.md",
        "Herbata.md",
    ] {
        index.update(p, "x");
    }
    let kawa = suggestion_paths(&index.suggest_pages("kawa", 20));
    assert_eq!(kawa[..3], ["Kawa.md", "Dobra kawa.md", "Sękawa.md"]);
    assert_eq!(kawa[3..], ["Karwasz.md", "Kawiarnie.md"]);
    let kaw = suggestion_paths(&index.suggest_pages("kaw", 20));
    assert_eq!(
        kaw[..4],
        ["Kawa.md", "Kawiarnie.md", "Dobra kawa.md", "Sękawa.md"]
    );
    assert!(!kaw.contains(&"Herbata.md".to_owned()));
    assert_eq!(index.suggest_pages("ka", 2).len(), 2);
    assert!(index.suggest_pages("ka", 0).is_empty());
}

#[test]
fn suggest_pages_recent_first_for_empty_prefix() {
    let mut index = VaultIndex::default();
    index.update("a.md", "1");
    index.update("b.md", "1");
    index.update("c.md", "1");
    index.update("a.md", "2");
    assert_eq!(
        suggestion_paths(&index.suggest_pages("", 20)),
        vec!["a.md", "c.md", "b.md"]
    );
    assert_eq!(
        suggestion_paths(&index.suggest_pages("  ", 1)),
        vec!["a.md"]
    );
}

// ---- suggest_blocks -----------------------------------------------------------------------------

fn texts(index: &VaultIndex, refs: &[BlockRef]) -> Vec<String> {
    refs.iter()
        .map(|r| block_text(index, &r.path, Some(r.block)))
        .collect()
}

#[test]
fn suggest_blocks() {
    let index = built();
    let plan = index.suggest_blocks("plan", 20);
    assert!(!plan.is_empty());
    assert_eq!(&*plan[0].path, "Projekty/Dom.md");
    assert_eq!(
        block_text(&index, &plan[0].path, Some(plan[0].block)),
        "Plan remontu domu w Krakowie."
    );
    let zolw = index.suggest_blocks("żółw", 20);
    assert_eq!(zolw.len(), 2);
    let t = texts(&index, &zolw);
    assert!(t.contains(&"Żółw dla dzieci".to_owned()));
    assert!(t.contains(&"notatka o żółwiu i zółwiach".to_owned()));
    let both = index.suggest_blocks("farbę kupić", 20);
    assert_eq!(both.len(), 1);
    assert_eq!(&*both[0].path, "journals/2026-10-13.md");
    assert!(index.suggest_blocks("farbę xyz", 20).is_empty());
    assert_eq!(index.suggest_blocks("a", 3).len(), 3);
}

#[test]
fn suggest_blocks_skips_frontmatter() {
    let mut index = VaultIndex::default();
    index.update(
        "k.md",
        "---\ntags: [kawa]\ntitle: Kawa ogród\n---\n- kawa z mlekiem w ogrodzie\n-   \n- herbata",
    );
    let refs = index.suggest_blocks("kawa ogrod", 10);
    assert_eq!(refs.len(), 1);
    assert_eq!(texts(&index, &refs), vec!["kawa z mlekiem w ogrodzie"]);
    assert_eq!(
        index.note("k.md").unwrap().blocks[0].kind,
        BlockKind::Frontmatter
    );
    assert!(index.suggest_blocks("tags", 10).is_empty());
}

#[test]
fn suggest_blocks_empty_query() {
    let mut index = VaultIndex::default();
    index.update("old.md", "- z id ^old1\n- bez id");
    index.update(
        "new.md",
        "---\ntags: [x]\n---\n- nowy bez id\n- nowy z id ^new1",
    );
    let refs = index.suggest_blocks("", 10);
    assert_eq!(
        texts(&index, &refs),
        vec!["nowy z id", "z id", "nowy bez id", "bez id"]
    );
    assert_eq!(index.suggest_blocks("", 1).len(), 1);
}

#[test]
fn suggestions_of_many_notes_by_recency() {
    let mut index = VaultIndex::default();
    let mut order: Vec<String> = Vec::new();
    let mut touch = |index: &mut VaultIndex, path: String, text: String| {
        index.update(&path, &text);
        order.retain(|p| *p != path);
        order.push(path);
    };
    for i in 0..300 {
        let path = format!("Notatka {i:03} źdźbło.md");
        let text = if i < 5 {
            format!("- z id {i} ^id{i}\n- bez id {i}")
        } else {
            format!("- bez id {i}")
        };
        touch(&mut index, path, text);
    }
    let mut i = 290;
    while i >= 100 {
        let text = if i == 290 {
            "- z id ponownie ^r290".to_owned()
        } else {
            format!("- bez id ponownie {i}")
        };
        touch(&mut index, format!("Notatka {i:03} źdźbło.md"), text);
        i -= 7;
    }
    let recent: Vec<String> = order.iter().rev().cloned().collect();
    assert_eq!(
        suggestion_paths(&index.suggest_pages("", 20)),
        recent[..20].to_vec()
    );
    assert_eq!(suggestion_paths(&index.suggest_pages("", 1000)), recent);
    let mut expected: Vec<String> = recent
        .iter()
        .filter(|p| index.note(p).is_some_and(|n| !n.blocks[0].id.is_empty()))
        .cloned()
        .collect();
    for p in &recent {
        if expected.len() >= 12 {
            break;
        }
        expected.push(p.clone());
    }
    let got: Vec<String> = index
        .suggest_blocks("", 12)
        .iter()
        .map(|r| r.path.to_string())
        .collect();
    assert_eq!(got, expected);
}

// ---- suggest_tags -------------------------------------------------------------------------------

#[test]
fn suggest_tags() {
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "tags in use first, then the page",
            "pra",
            &["praca tag 3 ", "Prawo jazdy page 0 Prawo jazdy.md"],
        ),
        (
            "'#' and diacritics ignored in what is typed",
            "#zolw",
            &["Żółw page 0 Zwierzęta/Żółw.md"],
        ),
        (
            "a tag in use names its page; the other Dom by its shortest tag",
            "dom",
            &["dom tag 2 Dom.md", "Projekty/Dom page 0 Projekty/Dom.md"],
        ),
        (
            "a sub-tag starting with the text",
            "proj",
            &["projekt/kuchnia tag 1 "],
        ),
        (
            "tags containing the text come last",
            "kuch",
            &["Kuchnia page 0 Kuchnia.md", "projekt/kuchnia tag 1 "],
        ),
        (
            "a page whose tag in use only contains the text: as that tag",
            "om",
            &["dom tag 2 Dom.md", "Projekty/Dom page 0 Projekty/Dom.md"],
        ),
        (
            "an alias",
            "janek",
            &["Janek page 0 Ludzie/Jan Kowalski.md"],
        ),
        ("nothing", "qqq", &[]),
    ];
    let mut index = VaultIndex::default();
    index.update("Dom.md", "- strona\n");
    index.update("Projekty/Dom.md", "- druga strona Dom\n");
    index.update("Prawo jazdy.md", "- kurs\n");
    index.update("Zwierzęta/Żółw.md", "- gad\n");
    index.update("Kuchnia.md", "- przepisy\n");
    index.update(
        "Ludzie/Jan Kowalski.md",
        "---\naliases: [Janek]\n---\n- kontakt\n",
    );
    index.update(
        "Notatki.md",
        "- #praca #dom\n- #praca\n- #Dom #projekt/kuchnia\n- #praca\n",
    );
    for (name, typed, entries) in rows {
        let got: Vec<String> = index
            .suggest_tags(typed, 20)
            .iter()
            .map(|s| {
                format!(
                    "{}{}{} {}",
                    s.tag,
                    if s.page { " page " } else { " tag " },
                    s.count,
                    s.path.as_deref().unwrap_or("")
                )
            })
            .collect();
        assert_eq!(got, *entries, "{name}");
        assert_eq!(index.suggest_tags(typed, 0).len(), 0, "{name}");
        assert_eq!(
            index.suggest_tags(typed, 1).len(),
            entries.len().min(1),
            "{name}"
        );
    }
}
