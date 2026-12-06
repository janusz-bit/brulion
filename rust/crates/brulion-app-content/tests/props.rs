//! Property tests of the list models: random changes of the notebook and of the models' own
//! properties keep the rows unique, sorted and in step with a fresh build, and every view that
//! follows the model's events (`ViewMirror`) shows what the model holds.

mod common;

use std::collections::HashSet;

use brulion_app_content::chat::ChatListModel;
use brulion_app_content::events::ListView;
use brulion_app_content::fake_host::FakeContentHost;
use brulion_app_content::host::ContentHost;
use brulion_app_content::journal::JournalListModel;
use brulion_app_content::listcore::WorkspaceList;
use brulion_app_content::pagelist::PageListModel;
use brulion_app_content::refs::BacklinksModel;
use brulion_app_content::taglist::TagListModel;
use brulion_app_content::util::compare_names;
use common::*;
use proptest::prelude::*;
use std::rc::Rc;

const FILES: [&str; 9] = [
    "Alfa.md",
    "Beta.md",
    "Łódź.md",
    "Zebra.md",
    "Projekty/Dom.md",
    "Projekty/Stare/Plan.md",
    "journals/2026-10-13.md",
    "journals/2026-10-12.md",
    "journals/2026_10_11.md",
];

const CONTENTS: [&str; 6] = [
    "- [[Alfa]] #tag1\n",
    "- tekst żółw\n",
    "---\naliases: [Aka]\ntags: [tag2]\n---\n- [[Beta]]\n",
    "- \n",
    "- #tag1 #tag2 [[Łódź]] [[Projekty/Dom]]\n",
    "# Nagłówek\n- zażółć gęślą jaźń\n",
];

#[derive(Debug, Clone)]
enum Op {
    Put(usize, usize),
    Remove(usize),
    Rename(usize, usize),
    Filter(usize),
    Folder(usize),
    Sort(usize),
    Descending(bool),
    Journals(bool),
    Recursive(bool),
    Refresh,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0..FILES.len(), 0..CONTENTS.len()).prop_map(|(f, c)| Op::Put(f, c)),
        2 => (0..FILES.len()).prop_map(Op::Remove),
        1 => (0..FILES.len(), 0..FILES.len()).prop_map(|(a, b)| Op::Rename(a, b)),
        1 => (0..4usize).prop_map(Op::Filter),
        1 => (0..4usize).prop_map(Op::Folder),
        1 => (0..6usize).prop_map(Op::Sort),
        1 => any::<bool>().prop_map(Op::Descending),
        1 => any::<bool>().prop_map(Op::Journals),
        1 => any::<bool>().prop_map(Op::Recursive),
        2 => Just(Op::Refresh),
    ]
}

const FILTERS: [&str; 4] = ["", "alfa", "lodz", "dom"];
const FOLDERS: [&str; 4] = ["", "Projekty", "journals", "Projekty/Stare"];
const SORTS: [&str; 6] = ["title", "folder", "modified", "backlinks", "tags", "bogus"];

fn table(m: &dyn ListView) -> Vec<Vec<String>> {
    (0..m.row_count())
        .map(|r| {
            (0..m.role_names().len())
                .map(|k| m.role_value(r, k))
                .collect()
        })
        .collect()
}

fn apply_file_op(host: &Rc<FakeContentHost>, op: &Op, tick: &mut i64) -> bool {
    match op {
        Op::Put(f, c) => {
            host.put_at(FILES[*f], CONTENTS[*c], 1_700_000_000_000 + *tick);
            *tick += 1000;
            true
        }
        Op::Remove(f) => {
            host.remove(FILES[*f]);
            true
        }
        Op::Rename(a, b) if a != b => {
            if !host.exists(FILES[*a]) {
                return false;
            }
            host.rename(FILES[*a], FILES[*b]);
            true
        }
        _ => false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    // The page list: unique, sorted by the key asked for, as a fresh model builds it.
    #[test]
    fn page_list_follows_random_changes(ops in proptest::collection::vec(op(), 1..40)) {
        let host = open(&[]);
        let (mut model, mut mirror) = start(PageListModel::new(), &host);
        let (mut filter, mut folder, mut sort) = (0usize, 0usize, 0usize);
        let (mut desc, mut journals, mut recursive) = (false, false, true);
        let mut tick = 0i64;
        for o in &ops {
            if apply_file_op(&host, o, &mut tick) {
                changed(&mut model);
            }
            match o {
                Op::Filter(i) => { filter = *i; model.set_filter(FILTERS[*i]); }
                Op::Folder(i) => { folder = *i; model.set_folder(FOLDERS[*i]); }
                Op::Sort(i) => { sort = *i; model.set_sort_key(SORTS[*i]); }
                Op::Descending(b) => { desc = *b; model.set_descending(*b); }
                Op::Journals(b) => { journals = *b; model.set_include_journals(*b); }
                Op::Recursive(b) => { recursive = *b; model.set_recursive(*b); }
                _ => {}
            }
            if matches!(o, Op::Refresh) || model.pending_refresh_ms() == Some(0) {
                model.fire_timer();
                mirror.assert_current(&model);
            }
        }
        model.refresh_now();
        mirror.assert_current(&model);

        // Unique.
        let paths = col(&model, "path");
        let unique: HashSet<&String> = paths.iter().collect();
        prop_assert_eq!(unique.len(), paths.len());

        // Sorted by the key asked for (ties by title: not checked).
        let key = SORTS[sort];
        let numbers = |role: &str| -> Vec<i64> { col(&model, role).iter().map(|v| v.parse().unwrap()).collect() };
        let ordered = |v: &[i64]| -> bool {
            if desc { v.windows(2).all(|w| w[0] >= w[1]) } else { v.windows(2).all(|w| w[0] <= w[1]) }
        };
        match key {
            "modified" => prop_assert!(ordered(&numbers("modified"))),
            "backlinks" => prop_assert!(ordered(&numbers("backlinks"))),
            "tags" => prop_assert!(ordered(&numbers("tagCount"))),
            "folder" => {
                let folders = col(&model, "folder");
                let in_order = folders.windows(2).all(|w| {
                    let c = compare_names(&w[0], &w[1]);
                    if desc { c.is_ge() } else { c.is_le() }
                });
                prop_assert!(in_order);
            }
            _ => {
                // By title: titles in order (daily notes in date order among themselves).
                let titles = col(&model, "title");
                let dates = col(&model, "journalDate");
                if dates.iter().all(|d| d.is_empty()) {
                    let in_order = titles.windows(2).all(|w| {
                        let c = compare_names(&w[0], &w[1]);
                        if desc { c.is_ge() } else { c.is_le() }
                    });
                    prop_assert!(in_order);
                }
            }
        }

        // In step with a fresh build.
        let mut fresh = PageListModel::new();
        fresh.set_host(Some(dynhost(&host)));
        fresh.set_filter(FILTERS[filter]);
        fresh.set_folder(FOLDERS[folder]);
        fresh.set_sort_key(key);
        fresh.set_descending(desc);
        fresh.set_include_journals(journals);
        fresh.set_recursive(recursive);
        fresh.refresh_now();
        prop_assert_eq!(table(&model), table(&fresh));
        prop_assert_eq!(model.total_count(), fresh.total_count());
        prop_assert_eq!(model.journals_folder_listed(), fresh.journals_folder_listed());
    }

    // The journal's days: newest first, unique, today first, none after today, equal to a fresh
    // build once the days listed before are the ones with something written (the C++ keeps an
    // emptied day while its file exists).
    #[test]
    fn journal_days_follow_random_changes(ops in proptest::collection::vec(op(), 1..40)) {
        let host = open(&[]);
        let (mut model, mut mirror) = start(JournalListModel::new(), &host);
        let mut tick = 0i64;
        for o in &ops {
            if apply_file_op(&host, o, &mut tick) {
                changed(&mut model);
            }
            if matches!(o, Op::Refresh) || model.pending_refresh_ms().is_some() {
                model.fire_timer();
                mirror.assert_current(&model);
            }
        }
        model.refresh_now();
        mirror.assert_current(&model);
        let dates = col(&model, "date");
        prop_assert_eq!(&dates[0], "2026-10-14");
        prop_assert!(dates.windows(2).all(|w| w[0] > w[1]));
        let unique: HashSet<&String> = dates.iter().collect();
        prop_assert_eq!(unique.len(), dates.len());
        // Every listed day but today has its file.
        for (i, _) in dates.iter().enumerate().skip(1) {
            prop_assert_eq!(val(&model, i, "exists"), "true".to_string());
        }
        // A model with no memory of what was listed lists the days with something written.
        let mut fresh = JournalListModel::new();
        fresh.set_host(Some(dynhost(&host)));
        fresh.set_include_empty(true);
        fresh.refresh_now();
        let all = col(&fresh, "date");
        prop_assert!(dates.iter().all(|d| all.contains(d)));
    }

    // The tags: unique keys, the same rows as a fresh build, sorted by name segment by segment
    // when asked.
    #[test]
    fn tag_list_follows_random_changes(ops in proptest::collection::vec(op(), 1..40), by_name in any::<bool>()) {
        let host = open(&[]);
        let (mut model, mut mirror) = start(TagListModel::new(), &host);
        model.set_sort_key(if by_name { "name" } else { "count" });
        let mut tick = 0i64;
        for o in &ops {
            if apply_file_op(&host, o, &mut tick) {
                changed(&mut model);
            }
            if matches!(o, Op::Refresh) || model.pending_refresh_ms() == Some(0) {
                model.fire_timer();
                mirror.assert_current(&model);
            }
        }
        model.refresh_now();
        mirror.assert_current(&model);
        let tags = col(&model, "tag");
        let unique: HashSet<&String> = tags.iter().collect();
        prop_assert_eq!(unique.len(), tags.len());
        let mut fresh = TagListModel::new();
        fresh.set_host(Some(dynhost(&host)));
        fresh.set_sort_key(if by_name { "name" } else { "count" });
        fresh.refresh_now();
        prop_assert_eq!(table(&model), table(&fresh));
        if !by_name {
            let counts: Vec<i64> = col(&model, "count").iter().map(|c| c.parse().unwrap()).collect();
            prop_assert!(counts.windows(2).all(|w| w[0] >= w[1]));
        }
    }

    // The backlinks of a page: unique row keys (a header per page, a row per block), in step with
    // a fresh build.
    #[test]
    fn backlinks_follow_random_changes(ops in proptest::collection::vec(op(), 1..40), limit in 0usize..4) {
        let host = open(&[]);
        let (mut model, mut mirror) = start(BacklinksModel::new(), &host);
        model.set_path("Alfa.md");
        model.set_limit(limit);
        let mut tick = 0i64;
        for o in &ops {
            if apply_file_op(&host, o, &mut tick) {
                changed(&mut model);
            }
            if matches!(o, Op::Refresh) || model.pending_refresh_ms().is_some() {
                model.fire_timer();
                mirror.assert_current(&model);
            }
        }
        model.refresh_now();
        mirror.assert_current(&model);
        let mut fresh = BacklinksModel::new();
        fresh.set_host(Some(dynhost(&host)));
        fresh.set_path("Alfa.md");
        fresh.set_limit(limit);
        fresh.refresh_now();
        prop_assert_eq!(table(&model), table(&fresh));
        // A page has one header.
        let headers: Vec<String> = (0..model.row_count())
            .filter(|i| val(&model, *i, "rowType") == "page")
            .map(|i| val(&model, i, "path"))
            .collect();
        let unique: HashSet<&String> = headers.iter().collect();
        prop_assert_eq!(unique.len(), headers.len());
    }

    // The conversations' list: unique, the sections in order (pinned, recent, archived), as a
    // fresh build lists them.
    #[test]
    fn chat_list_follows_random_changes(
        marks in proptest::collection::vec((0..6usize, 0..4usize), 1..12),
        show_archived in any::<bool>(),
        query in 0..3usize,
    ) {
        let host = open(&[]);
        let frontmatters = ["", "---\npinned: true\n---\n", "---\narchived: true\n---\n", "---\npinned: true\narchived: true\n---\n"];
        let (mut model, mut mirror) = start(ChatListModel::new(), &host);
        model.set_show_archived(show_archived);
        let queries = ["", "zolw", "kot"];
        model.set_query(queries[query]);
        for (n, (file, mark)) in marks.iter().enumerate() {
            let path = format!("AI/2026-11-1{file} Rozmowa {file}.md");
            let text = format!("{}- 🧑 pytanie o żółwia {n}\n- 🤖 odpowiedź o kocie\n", frontmatters[*mark]);
            host.put_at(&path, &text, 1_700_000_000_000 + (n as i64) * 1000);
            changed(&mut model);
            model.fire_timer();
            mirror.assert_current(&model);
        }
        model.refresh_now();
        mirror.assert_current(&model);
        let paths = col(&model, "path");
        let unique: HashSet<&String> = paths.iter().collect();
        prop_assert_eq!(unique.len(), paths.len());
        let rank = |s: &str| ["pinned", "recent", "snoozed", "settled", "archived"].iter().position(|x| *x == s).unwrap();
        let ranks: Vec<usize> = col(&model, "section").iter().map(|s| rank(s)).collect();
        prop_assert!(ranks.windows(2).all(|w| w[0] <= w[1]));
        let mut fresh = ChatListModel::new();
        fresh.set_host(Some(dynhost(&host)));
        fresh.set_show_archived(show_archived);
        fresh.set_query(queries[query]);
        fresh.refresh_now();
        prop_assert_eq!(table(&model), table(&fresh));
    }
}
