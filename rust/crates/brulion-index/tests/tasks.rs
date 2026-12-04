//! `tst_index_tasks.cpp`: task dependencies (🆔 / ⛔ across notes: blocked, blocking, missing
//! ids, cycles), running clocks; the `is:` query filter and the time summaries wait for the query
//! and tasktime ports (`#[cfg(any())]` below: remove it after the merge).

#![allow(clippy::type_complexity, clippy::needless_late_init)]

mod common;

use brulion_index::*;

const BUDOWA: &str = "Budowa.md";
const JOURNAL: &str = "journals/2026-11-03.md";

fn texts(refs: &[TaskRef]) -> Vec<String> {
    refs.iter().map(|t| t.task.text.clone()).collect()
}

/// The block of the task with `text` in `path`.
fn block_of(index: &VaultIndex, path: &str, text: &str) -> Option<usize> {
    index
        .tasks_of(path)
        .iter()
        .find(|t| t.task.text == text)
        .map(|t| t.block)
}

fn fill(index: &mut VaultIndex) {
    index.update(
        BUDOWA,
        "- [ ] Wylać fundament 🆔 fund\n\
         - [ ] Postawić ściany 🆔 sciany ⛔ fund\n\
         - [ ] Dach ⛔ fund,sciany 📅 2026-11-20\n\
         - [x] Projekt gotowy 🆔 proj\n\
         - [ ] Pozwolenie ⛔ proj\n",
    );
    index.update(
        JOURNAL,
        "- [ ] Zamówić żwir ⛔ fund\n\
         - [ ] Nieznane ⛔ brak-takiego\n\
         - [-] Anulowane 🆔 anul\n\
         - [ ] Po anulowanym ⛔ anul\n\
         - [x] Zrobione choć czeka ⛔ fund\n\
         - [ ] Kura 🆔 kura ⛔ jajko\n\
         - [ ] Jajko 🆔 jajko ⛔ kura\n\
         - [ ] Sam na siebie 🆔 sam ⛔ sam\n\
         - [ ] Dwa razy 🆔 dwa\n\
         - [x] Dwa razy, zrobione 🆔 dwa\n\
         - [ ] Czeka na dwa ⛔ dwa\n",
    );
}

#[test]
fn blocked() {
    // (row, path, text, blocked, blocking, missing, cycle)
    let rows: &[(&str, &str, &str, bool, bool, bool, bool)] = &[
        (
            "an open id blocks",
            BUDOWA,
            "Postawić ściany",
            true,
            true,
            false,
            false,
        ),
        (
            "the first one blocks the others",
            BUDOWA,
            "Wylać fundament",
            false,
            true,
            false,
            false,
        ),
        ("two ids", BUDOWA, "Dach", true, false, false, false),
        (
            "done dependency",
            BUDOWA,
            "Pozwolenie",
            false,
            false,
            false,
            false,
        ),
        (
            "done id blocks nothing",
            BUDOWA,
            "Projekt gotowy",
            false,
            false,
            false,
            false,
        ),
        (
            "in another note",
            JOURNAL,
            "Zamówić żwir",
            true,
            false,
            false,
            false,
        ),
        (
            "missing id: not blocked, flagged",
            JOURNAL,
            "Nieznane",
            false,
            false,
            true,
            false,
        ),
        (
            "cancelled dependency",
            JOURNAL,
            "Po anulowanym",
            false,
            false,
            false,
            false,
        ),
        (
            "a done task is never blocked",
            JOURNAL,
            "Zrobione choć czeka",
            false,
            false,
            false,
            false,
        ),
        ("cycle", JOURNAL, "Kura", true, true, false, true),
        (
            "cycle, other end",
            JOURNAL,
            "Jajko",
            true,
            true,
            false,
            true,
        ),
        (
            "itself",
            JOURNAL,
            "Sam na siebie",
            false,
            false,
            false,
            true,
        ),
        (
            "duplicated id, one open",
            JOURNAL,
            "Czeka na dwa",
            true,
            false,
            false,
            false,
        ),
    ];
    for &(row, path, text, blocked, blocking, missing, cycle) in rows {
        let mut index = VaultIndex::default();
        fill(&mut index);
        let block = block_of(&index, path, text).expect(row);
        assert_eq!(index.is_task_blocked(path, block), blocked, "{row}");
        assert_eq!(index.is_task_blocking(path, block), blocking, "{row}");
        let deps = index.task_dependencies(path, block);
        assert_eq!(deps.blocked, blocked, "{row}");
        assert_eq!(deps.missing, missing, "{row}");
        assert_eq!(deps.cycle, cycle, "{row}");
    }
}

#[test]
fn dependency_details() {
    let mut index = VaultIndex::default();
    fill(&mut index);
    let roof = block_of(&index, BUDOWA, "Dach").unwrap();
    let deps = index.task_dependencies(BUDOWA, roof);
    assert_eq!(deps.depends_on.len(), 2);
    assert_eq!(deps.depends_on[0].id, "fund");
    assert_eq!(texts(&deps.depends_on[0].tasks), ["Wylać fundament"]);
    assert!(deps.depends_on[0].open);
    assert_eq!(texts(&deps.depends_on[1].tasks), ["Postawić ściany"]);
    let base = block_of(&index, BUDOWA, "Wylać fundament").unwrap();
    let waiting = index.task_dependencies(BUDOWA, base);
    assert_eq!(
        texts(&waiting.dependents),
        ["Postawić ściany", "Dach", "Zamówić żwir"]
    );
    assert_eq!(
        texts(&index.tasks_with_id("dwa")),
        ["Dwa razy", "Dwa razy, zrobione"]
    );
    assert!(index.has_task_id("fund"));
    assert!(!index.has_task_id("FUND")); // case-sensitive
    assert!(!index.has_task_id("brak-takiego"));
    assert_eq!(index.task_dependencies(BUDOWA, 99).depends_on.len(), 0);
    assert!(!index.is_task_blocked("Nie ma.md", 0));
}

/// The notes `clocks` reads.
fn clock_notes(index: &mut VaultIndex) {
    index.update(
        "Praca.md",
        "tags:: praca\n\n\
         - DOING Raport o żółwiach #pilne\n  :LOGBOOK:\n  \
         CLOCK: [2026-11-02 Mon 23:30:00]--[2026-11-03 Tue 00:30:00] =>  01:00:00\n  \
         CLOCK: [2026-11-03 Tue 10:00:00]\n  :END:\n\
         - [x] Spotkanie\n  :LOGBOOK:\n  \
         CLOCK: [2026-11-03 Tue 08:00:00]--[2026-11-03 Tue 08:45:00] =>  00:45:00\n  :END:\n\
         - [ ] Bez czasu\n",
    );
    index.update(
        "journals/2026-11-01.md",
        "- [x] Niedziela\n  :LOGBOOK:\n  \
         CLOCK: [2026-11-01 Sun 12:00:00]--[2026-11-01 Sun 12:20:00] =>  00:20:00\n  :END:\n",
    );
}

#[test]
fn running_clocks() {
    // (The first line of `clocks`; the rest needs the query and tasktime ports.)
    let mut index = VaultIndex::default();
    clock_notes(&mut index);
    assert_eq!(texts(&index.running_clocks()), ["Raport o żółwiach #pilne"]);
}

// ---- after the query and tasktime merges --------------------------------------------------------

mod after_merge {
    use super::*;
    use brulion_index::query::*;
    use brulion_index::tasktime::*;
    use brulion_markdown::TaskStatus;
    use jiff::civil::{DateTime, Weekday};

    const TODAY: jiff::civil::Date = jiff::civil::date(2026, 11, 3);

    fn parsed(source: &str) -> Query {
        parse_query(source).unwrap_or_else(|e| panic!("unexpected query error: {}", e.english()))
    }

    fn result_texts(r: &QueryResult) -> Vec<String> {
        r.items
            .iter()
            .map(|i| i.task.as_ref().map_or(String::new(), |t| t.text.clone()))
            .collect()
    }

    fn run(q: &Query, index: &VaultIndex) -> QueryResult {
        run_query(q, index, TODAY, Weekday::Monday, &QueryOptions::default())
    }

    #[test]
    fn queries() {
        let rows: &[(&str, &[&str])] = &[
            ("is:blocked path:Budowa", &["Postawić ściany", "Dach"]),
            (
                "-is:blocked status:open path:Budowa",
                &["Wylać fundament", "Pozwolenie"],
            ),
            (
                "is:blocking",
                &[
                    "Wylać fundament",
                    "Postawić ściany",
                    "Kura",
                    "Jajko",
                    "Dwa razy",
                ],
            ),
            ("jest:zablokowane path:Budowa", &["Postawić ściany", "Dach"]),
            (
                "is:blocked,blocking path:Budowa",
                &["Wylać fundament", "Postawić ściany", "Dach"],
            ),
            (
                "is:blocked sort:due path:Budowa",
                &["Dach", "Postawić ściany"],
            ),
        ];
        for &(query, expected) in rows {
            let mut index = VaultIndex::default();
            fill(&mut index);
            let q = parsed(query);
            assert_eq!(q.kind, QueryType::Tasks, "{query}");
            assert_eq!(result_texts(&run(&q, &index)), expected, "{query}");
        }
    }

    #[test]
    fn parse_errors() {
        for query in ["is:zielone", "is:", "type:pages is:blocked"] {
            let r = parse_query(query);
            assert!(r.is_err(), "{query}");
            assert!(!r.unwrap_err().english().is_empty(), "{query}");
        }
    }

    #[test]
    fn incremental() {
        let mut index = VaultIndex::default();
        fill(&mut index);
        let q = parsed("is:blocked");
        let mut cache = QueryCache::default();
        let options = QueryOptions::default();
        cache.update(&q, &index, TODAY, Weekday::Monday, &options);
        assert_eq!(cache.result(&index).total, run(&q, &index).total);
        let version = index.version();
        let budowa = common::content(&index, BUDOWA);
        index.update(
            BUDOWA,
            &brulion_markdown::set_task_status(&budowa, 0, TaskStatus::Done, TODAY),
        );
        let changes = index.changes_since(version);
        assert!(common::strs(&changes.notes).contains(&JOURNAL.to_owned()));
        cache.update(&q, &index, TODAY, Weekday::Monday, &options);
        assert_eq!(
            result_texts(&cache.result(&index)),
            result_texts(&run(&q, &index))
        );
        assert!(!result_texts(&cache.result(&index)).contains(&"Zamówić żwir".to_owned()));
        assert!(result_texts(&cache.result(&index)).contains(&"Dach".to_owned()));

        let v2 = index.version();
        index.remove(BUDOWA);
        assert!(common::strs(&index.changes_since(v2).notes).contains(&JOURNAL.to_owned()));
        let j = block_of(&index, JOURNAL, "Zamówić żwir").unwrap();
        assert!(index.task_dependencies(JOURNAL, j).missing);
        let v3 = index.version();
        index.update("Nowa.md", "- [/] Wylać fundament 🆔 fund\n");
        assert!(common::strs(&index.changes_since(v3).notes).contains(&JOURNAL.to_owned()));
        assert!(index.is_task_blocked(JOURNAL, j));
        cache.update(&q, &index, TODAY, Weekday::Monday, &options);
        assert_eq!(
            result_texts(&cache.result(&index)),
            result_texts(&run(&q, &index))
        );
        let v4 = index.version();
        index.update("Inna.md", "- [ ] nowe ⛔ fund\n");
        assert!(common::strs(&index.changes_since(v4).notes).contains(&"Nowa.md".to_owned()));
    }

    #[test]
    fn clocks() {
        let mut index = VaultIndex::default();
        clock_notes(&mut index);
        assert_eq!(texts(&index.running_clocks()), ["Raport o żółwiach #pilne"]);
        assert_eq!(
            result_texts(&run(&parsed("is:running"), &index)),
            ["Raport o żółwiach #pilne"]
        );
        assert_eq!(
            result_texts(&run(&parsed("is:tracked sort:page"), &index)),
            ["Niedziela", "Raport o żółwiach #pilne", "Spotkanie"]
        );
        let now: DateTime = TODAY.at(10, 30, 0, 0);
        assert_eq!(
            task_spent_seconds(
                &index.running_clocks()[0].task,
                Some(now),
                &jiff::tz::TimeZone::system()
            ),
            3600 + 1800
        );
        let all = index.tasks();
        let days = summarize_time(
            &index,
            &all,
            TimeGroup::Day,
            None,
            None,
            Some(now),
            &jiff::tz::TimeZone::system(),
        );
        assert_eq!(days.rows.len(), 3);
        assert_eq!(days.rows[0].key, "2026-11-01");
        assert_eq!(days.rows[1].seconds, 30 * 60);
        assert_eq!(days.rows[2].seconds, 30 * 60 + 30 * 60 + 45 * 60);
        assert_eq!(days.rows[2].tasks, 2);
        assert_eq!(days.total, (20 + 90 + 45) * 60);
        assert_eq!(days.tasks, 3);

        let today = summarize_time(
            &index,
            &all,
            TimeGroup::Page,
            Some(TODAY),
            Some(TODAY),
            Some(now),
            &jiff::tz::TimeZone::system(),
        );
        assert_eq!(today.rows.len(), 1);
        assert_eq!(today.rows[0].label, "Praca");
        assert_eq!(today.rows[0].seconds, 105 * 60);
        assert_eq!(today.rows[0].tasks, 2);

        let tags = summarize_time(
            &index,
            &all,
            TimeGroup::Tag,
            None,
            None,
            None,
            &jiff::tz::TimeZone::system(),
        );
        assert_eq!(tags.rows.len(), 3);
        assert_eq!(tags.rows[0].key, "praca");
        assert_eq!(tags.rows[0].seconds, 105 * 60);
        assert_eq!(tags.rows[1].key, "pilne");
        assert_eq!(tags.rows[1].seconds, 60 * 60);
        assert_eq!(tags.rows[2].key, "");
        assert_eq!(tags.total, 125 * 60);

        let tasks = summarize_time(
            &index,
            &all,
            TimeGroup::Task,
            None,
            None,
            Some(now),
            &jiff::tz::TimeZone::system(),
        );
        assert_eq!(tasks.rows[0].label, "Raport o żółwiach #pilne");
        assert_eq!(tasks.rows[0].path, "Praca.md");
        assert_eq!(tasks.rows[0].line, Some(2));
        assert_eq!(tasks.rows[0].seconds, 90 * 60);
    }

    #[test]
    fn clocks_over_centuries() {
        let mut note = String::from("- DOING Wieczne zadanie\n  :LOGBOOK:\n");
        for _ in 0..100 {
            note += "  CLOCK: [0001-01-01 Mon 00:00]--[9999-12-31 Fri 00:00]\n";
        }
        note += "  CLOCK: [2026-11-03 Tue 08:00:00]--[2026-11-03 Tue 09:00:00] =>  01:00:00\n  \
                 CLOCK: [0001-01-01 Mon 00:00]\n  :END:\n";
        let mut index = VaultIndex::default();
        index.update("Wieczność.md", &note);
        let now: DateTime = TODAY.at(10, 30, 0, 0);
        let all = index.tasks();
        assert_eq!(all.len(), 1);
        assert_eq!(
            task_spent_seconds(&all[0].task, Some(now), &jiff::tz::TimeZone::system()),
            3600
        );
        for group in [
            TimeGroup::Day,
            TimeGroup::Page,
            TimeGroup::Tag,
            TimeGroup::Task,
        ] {
            let summary = summarize_time(
                &index,
                &all,
                group,
                None,
                None,
                Some(now),
                &jiff::tz::TimeZone::system(),
            );
            assert_eq!(summary.rows.len(), 1);
            assert_eq!(summary.total, 3600);
        }
        assert_eq!(
            summarize_time(
                &index,
                &all,
                TimeGroup::Day,
                None,
                None,
                Some(now),
                &jiff::tz::TimeZone::system()
            )
            .rows[0]
                .key,
            "2026-11-03"
        );
    }
}
