//! All pages, the inactive lists, search, the history and the outline
//! (`tst_content_models.cpp`).

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use brulion_app_content::events::{ListView, ModelEvent};
use brulion_app_content::history::HistoryModel;
use brulion_app_content::host::ContentHost;
use brulion_app_content::journal::JournalListModel;
use brulion_app_content::listcore::WorkspaceList;
use brulion_app_content::outline::{OutlineModel, OutlineSource, SourceRole};
use brulion_app_content::pagelist::PageListModel;
use brulion_app_content::search::SearchResultModel;
use brulion_app_content::util::compare_names;
use common::*;
use jiff::civil::date;

#[test]
fn page_list_sort_and_filter() {
    let host = open(&[
        ("Łódź.md", "- miasto [[Lody]] #podróże\n"),
        ("Lody.md", "---\naliases: [Sorbet]\n---\n- przepis\n"),
        ("Zebra.md", "- [[Lody]] i [[Łódź]] #zoo #podróże\n"),
        ("Projekty/Żaba.md", "- [[Lody]]\n"),
        ("journals/2026-10-13.md", "- [[Łódź]]\n"),
    ]);
    let (mut model, mut mirror) = start(PageListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "title"),
        strings(&["Lody", "Łódź", "Zebra", "Żaba"])
    );
    assert_eq!(model.total_count(), 4);
    assert_eq!(val(&model, 0, "backlinks"), "3"); // Łódź, Zebra, Żaba
    assert_eq!(val(&model, 1, "backlinks"), "2"); // Zebra + the journal
    assert_eq!(val(&model, 2, "tagCount"), "2");
    assert_eq!(val(&model, 3, "folder"), "Projekty");

    model.set_sort_key("backlinks");
    model.set_descending(true);
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title")[0], "Lody");
    model.set_sort_key("title");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "title"),
        strings(&["Żaba", "Zebra", "Łódź", "Lody"])
    );
    model.set_descending(false);

    // Diacritic-insensitive filter over titles, aliases and folders, with highlights.
    model.set_filter("lodz");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Łódź"]));
    assert_eq!(
        marked("Łódź", &model.page(0).unwrap().title_matches),
        "Łódź"
    );
    model.set_filter("sorbet");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Lody"]));
    model.set_filter("");
    model.set_folder("Projekty");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Żaba"]));
    // Without subfolders: only the folder's own pages (at the root: the root's).
    host.put("Projekty/Stare/Dom.md", "- x\n");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Dom", "Żaba"]));
    model.set_recursive(false);
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Żaba"]));
    assert_eq!(model.total_count(), 1);
    model.set_folder("");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Lody", "Łódź", "Zebra"]));
    model.set_recursive(true);
    host.remove("Projekty/Stare/Dom.md");
    // The journals folder lists its daily notes without "Journals" (in date order, also when the
    // file names do not sort by date); other folders and the root do not.
    assert!(!model.journals_folder_listed());
    host.put("journals/2026_05_16.md", "- sobota\n");
    model.set_folder("journals");
    refresh(&mut model, &mut mirror);
    assert!(model.journals_folder_listed());
    assert_eq!(
        col(&model, "path"),
        strings(&["journals/2026_05_16.md", "journals/2026-10-13.md"])
    );
    assert_eq!(model.total_count(), 2);
    assert_eq!(val(&model, 0, "journalDate"), "2026-05-16");
    model.set_folder("journalsy");
    refresh(&mut model, &mut mirror);
    assert!(!model.journals_folder_listed());
    assert_eq!(model.row_count(), 0);
    model.set_folder("");
    refresh(&mut model, &mut mirror);
    assert!(!model.journals_folder_listed());
    host.remove("journals/2026_05_16.md");
    model.set_include_journals(true);
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 5);

    // Modified order follows writes (newest first) without a reset.
    model.set_include_journals(false);
    model.set_sort_key("modified");
    model.set_descending(true);
    refresh(&mut model, &mut mirror);
    host.set_now(date(2026, 10, 14).at(10, 31, 0, 0));
    host.put("Zebra.md", "- zmieniona\n");
    let resets0 = resets(&model);
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title")[0], "Zebra");
    assert_eq!(resets(&model), resets0);
    assert!(!val(&model, 0, "modifiedLabel").is_empty());
    assert_eq!(model.row_of("Zebra.md"), Some(0));
}

// A canvas (or any page the index lists that is not Markdown) has its last change too: the list
// reads every listed path's stat, not only the Markdown files'.
#[test]
fn page_list_dates_every_kind_of_page() {
    let host = open(&[
        ("Łąka.md", "- [[Plan remontu.canvas]]\n"),
        (
            "Projekty/Plan remontu.canvas",
            "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"Ściany\",\"x\":0,\"y\":0,\"width\":100,\"height\":60}],\"edges\":[]}",
        ),
    ]);
    let (mut model, mut mirror) = start(PageListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    let paths = col(&model, "path");
    assert!(
        paths.contains(&"Projekty/Plan remontu.canvas".to_string()),
        "{paths:?}"
    );
    for row in 0..model.row_count() {
        let modified: i64 = val(&model, row, "modified").parse().unwrap();
        assert!(modified > 0, "{}", val(&model, row, "path"));
        assert!(
            !val(&model, row, "modifiedLabel").is_empty(),
            "{}",
            val(&model, row, "path")
        );
    }
}

// The page list sorts with each title's key computed once: the order is compare_names' (digits by
// value, Polish letters after their base letters, case ignored), also by folder.
#[test]
fn page_list_sorts_by_compare_names() {
    let titles = [
        "Ćwiczenia 10",
        "ćwiczenia 2",
        "Cwiczenia",
        "żaba",
        "Zebra",
        "źdźbło",
        "Łąka",
        "lato 007",
        "Lato 7a",
        "Ąę",
        "a",
        "B",
        "ósemka",
        "Osa",
    ];
    let files: Vec<(String, String)> = titles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            (
                format!(
                    "{}{t}.md",
                    if i % 2 == 1 {
                        "Ź folder/"
                    } else {
                        "a folder/"
                    }
                ),
                "- x\n".to_string(),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let host = open(&refs);
    let (mut model, mut mirror) = start(PageListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    let mut expected: Vec<String> = titles.iter().map(|t| t.to_string()).collect();
    expected.sort_by(|a, b| compare_names(a, b));
    assert_eq!(col(&model, "title"), expected);
    model.set_descending(true);
    refresh(&mut model, &mut mirror);
    expected.reverse();
    assert_eq!(col(&model, "title"), expected);
    // By folder: "a folder" before "Ź folder", titles in order within each.
    model.set_descending(false);
    model.set_sort_key("folder");
    refresh(&mut model, &mut mirror);
    let folders = col(&model, "folder");
    assert_eq!(folders.first().unwrap(), "a folder");
    assert_eq!(folders.last().unwrap(), "Ź folder");
    assert!(
        folders
            .windows(2)
            .all(|w| compare_names(&w[0], &w[1]).is_le())
    );
}

// A list that is not active (its view kept hidden) computes nothing when notes change: it only
// goes stale, and is computed at once when it becomes active again. Its first fill and changes of
// its own properties are computed while inactive too.
#[test]
fn inactive_lists_go_stale() {
    let host = open(&[("Alfa.md", "- a\n"), ("Beta.md", "- b\n")]);
    let mut model = PageListModel::new();
    model.set_active(false);
    let mut mirror = ViewMirror::new(&model);
    model.set_host(Some(dynhost(&host))); // the first fill
    assert_eq!(model.pending_refresh_ms(), Some(0));
    model.fire_timer();
    mirror.assert_current(&model);
    assert_eq!(model.row_count(), 2);
    let filled = signals(&model, "refreshed");
    assert!(!model.is_stale());

    host.put("Gamma.md", "- g\n");
    changed(&mut model);
    host.put("Alfa.md", "- a, zmieniona\n");
    changed(&mut model);
    assert_eq!(model.pending_refresh_ms(), None);
    assert_eq!(signals(&model, "refreshed"), filled);
    assert_eq!(model.row_count(), 2);
    assert!(model.is_stale());

    // Shown again: computed before anything reads it.
    let active_changed = signals(&model, "activeChanged");
    model.set_active(true);
    mirror.assert_current(&model);
    assert_eq!(signals(&model, "activeChanged"), active_changed + 1);
    assert_eq!(signals(&model, "refreshed"), filled + 1);
    assert!(!model.is_stale());
    assert_eq!(col(&model, "title"), strings(&["Alfa", "Beta", "Gamma"]));

    // Active: changes follow as before (after the delay).
    host.put("Delta.md", "- d\n");
    changed(&mut model);
    assert_eq!(model.pending_refresh_ms(), Some(400));
    model.fire_timer();
    mirror.assert_current(&model);
    assert_eq!(model.row_count(), 4);

    // Hidden again with nothing changed: shown again, nothing is computed.
    model.set_active(false);
    let before = signals(&model, "refreshed");
    model.set_active(true);
    assert_eq!(signals(&model, "refreshed"), before);

    // The model's own properties are computed while inactive (the view's filter field).
    model.set_active(false);
    model.set_filter("gam");
    model.fire_timer();
    mirror.assert_current(&model);
    assert_eq!(col(&model, "title"), strings(&["Gamma"]));

    // The other lists of the kept views (Journal, Search) follow the same rule.
    let (mut days, mut days_mirror) = {
        let mut d = JournalListModel::new();
        d.set_active(false);
        let m = ViewMirror::new(&d);
        d.set_host(Some(dynhost(&host)));
        (d, m)
    };
    days.fire_timer();
    days_mirror.assert_current(&days);
    assert_eq!(days.row_count(), 1); // today, before its file exists
    host.put("journals/2026-10-13.md", "- wczoraj\n");
    changed(&mut days);
    assert_eq!(days.pending_refresh_ms(), None);
    assert_eq!(days.row_count(), 1);
    days.set_active(true);
    days_mirror.assert_current(&days);
    assert_eq!(days.row_count(), 2);
}

// ---- Search ---------------------------------------------------------------------------------------

#[test]
fn search_results() {
    let host = open(&[
        (
            "Projekty/Remont mieszkania.md",
            "- kafelki do łazienki\n- remont kuchni w listopadzie\n",
        ),
        ("Żółw.md", "- karmić żółwia sałatą\n"),
        (
            "journals/2026-10-13.md",
            "- zadzwonić do fachowca od remontu\n",
        ),
    ]);
    let (mut model, mut mirror) = start(SearchResultModel::new(), &host);
    model.set_query("remont");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 2);
    assert_eq!(model.total_count(), 2);
    assert_eq!(model.terms(), ["remont".to_string()]);
    let first = model.row(0).unwrap().clone();
    assert_eq!(first.path, "Projekty/Remont mieszkania.md"); // title match first
    assert_eq!(marked(&first.title, &first.title_matches), "Remont");
    let journal_row = col(&model, "journalDate")
        .iter()
        .position(|d| d == "2026-10-13")
        .expect("the journal's hit");
    let j = model.row(journal_row).unwrap().clone();
    assert_eq!(j.line, 0);
    assert_eq!(marked(&j.excerpt, &j.excerpt_matches), "remont");

    model.set_scope("pages");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "path"),
        strings(&["Projekty/Remont mieszkania.md"])
    );
    assert_eq!(model.total_count(), 2);
    model.set_scope("journals");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "path"), strings(&["journals/2026-10-13.md"]));
    model.set_scope("all");
    model.set_folder("Projekty");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 1);
    assert_eq!(model.folders().len(), 2); // "Projekty" and "journals"
    model.set_folder("");

    // Without diacritics; the results follow the vault.
    model.set_query("zolw");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "title"), strings(&["Żółw"]));
    let row = model.row(0).unwrap().clone();
    assert_eq!(marked("Żółw", &row.title_matches), "Żółw");
    host.put("Notatki/Żółwie.md", "- żółwie lądowe\n");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 2);
    model.set_query("   ");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 0);
}

// A table row in an excerpt reads as its cells (no pipes, no formula, no delimiter row), and a
// note's other matching lines are counted: "+N more in this note".
#[test]
fn search_excerpt_readable_and_more_matches() {
    let host = open(&[(
        "Remont.md",
        "# Remont\n\n| Rzecz | Cena | Ilość | Razem |\n|---|---:|---:|---|\n\
         | Farba (galon) | 45 | 6 | =[Cena]*[Ilość] |\n\n- farba do kuchni\n\
         - kupić farbę i wałek\n- zażółć gęślą jaźń\n",
    )]);
    let (mut model, mut mirror) = start(SearchResultModel::new(), &host);
    model.set_query("farba");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 1);
    let hit = model.row(0).unwrap().clone();
    let excerpt = hit.excerpt.clone();
    assert!(
        !excerpt.contains('|') && !excerpt.contains("=[") && !excerpt.contains("---"),
        "{excerpt}"
    );
    assert!(excerpt.contains("Farba (galon) · 45 · 6"), "{excerpt}");
    assert_eq!(
        marked(&excerpt, &hit.excerpt_matches)
            .chars()
            .take(5)
            .collect::<String>()
            .to_lowercase(),
        "farba"
    );
    // Besides the table's row (the excerpt's): "farba do kuchni" ("farbę" does not begin with the
    // word typed).
    assert_eq!(hit.more_matches, 1);
    // With a palette (the new look): rendered, the words found tinted as the find bar tints them.
    assert_eq!(hit.excerpt_marked_html, "");
    let palette: std::collections::BTreeMap<String, String> = [
        ("highlightBackground", "#ffcc00"),
        ("highlightForeground", "#1f2430"),
        ("link", "#2c6aa3"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    model.set_palette(&palette);
    refresh(&mut model, &mut mirror);
    // (Known difference: the renderer crate's `with_find_highlight` has no ink argument yet, the
    // words are tinted without `;color:#1f2430`.)
    let marked_html = model.row(0).unwrap().excerpt_marked_html.clone();
    assert!(
        marked_html.contains("background-color:#ffcc00") && !marked_html.contains('|'),
        "{marked_html}"
    );

    // "+1 more in this note" unfolded: the other line, its number in the note and its text
    // rendered with the word marked; nothing for a row out of range or a limit of 0.
    let more = model.more_match_lines(0, 20);
    assert_eq!(more.len(), 1);
    assert_eq!(more[0].line, 6);
    assert_eq!(more[0].excerpt, "farba do kuchni");
    assert!(
        more[0].html.contains("background-color:#ffcc00") && more[0].html.contains("kuchni"),
        "{}",
        more[0].html
    );
    assert!(model.more_match_lines(1, 20).is_empty());
    assert!(model.more_match_lines(0, 0).is_empty());
    // Without a palette: the plain line only.
    model.set_palette(&Default::default());
    refresh(&mut model, &mut mirror);
    let plain = model.more_match_lines(0, 20);
    assert_eq!(plain[0].excerpt, "farba do kuchni");
    assert_eq!(plain[0].html, "");
}

// A note's excerpt rendered as the note renders it (`excerptHtml`): its date chip and tag drawn,
// not as typed, the matches where the rendered text shows them (one in a tag: the tag whole); only
// with a palette (none: nothing rendered), never an attachment's.
#[test]
fn search_excerpt_rendered() {
    use brulion_markdown::rendered_text_from_html;
    let host = open(&[
        (
            "Dom.md",
            "- zamówić farbę na remont 📅 2026-10-16 #remont\n",
        ),
        ("Kuchnia.md", "- TODO remont kuchni\n"),
    ]);
    let (mut model, mut mirror) = start(SearchResultModel::new(), &host);
    model.set_query("remont");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 2);
    let kitchen = col(&model, "path")
        .iter()
        .position(|p| p == "Kuchnia.md")
        .unwrap();
    let home = 1 - kitchen;
    assert_eq!(
        val(&model, home, "excerpt"),
        "zamówić farbę na remont 📅 2026-10-16 #remont"
    );
    assert_eq!(val(&model, home, "excerptHtml"), "");
    assert!(model.row(home).unwrap().excerpt_html_matches.is_empty());
    // (Rendered by themselves: a new palette or language runs the search again.)
    let palette: std::collections::BTreeMap<String, String> =
        [("tagFg", "#6a4bd6"), ("dueFg", "#123456")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
    model.set_palette(&palette);
    model.set_palette(&palette);
    assert_eq!(signals(&model, "paletteChanged"), 1);
    assert_eq!(
        model.palette().get("tagFg").map(String::as_str),
        Some("#6a4bd6")
    );
    model.fire_timer();
    mirror.assert_current(&model);
    assert!(!val(&model, home, "excerptHtml").is_empty());
    model.set_locale("en");
    model.set_locale("en");
    assert_eq!(signals(&model, "localeChanged"), 1);
    assert_eq!(model.locale(), "en");
    model.fire_timer();
    mirror.assert_current(&model);
    assert!(val(&model, home, "excerptHtml").contains("Oct"));
    let html = val(&model, home, "excerptHtml");
    assert!(
        html.contains("#6a4bd6") && html.contains("#123456"),
        "{html}"
    );
    let rt = rendered_text_from_html(&html, &[]);
    assert!(!rt.text.contains("2026-10-16"), "{}", rt.text); // the chip's date in words
    assert!(
        rt.text.starts_with("zamówić farbę na remont") && rt.text.contains('📅'),
        "{}",
        rt.text
    );
    assert_eq!(
        marked(&rt.text, &model.row(home).unwrap().excerpt_html_matches),
        "remont|\u{a0}#remont\u{a0}" // (the tag whole, its pill's padding too)
    );
    // A task's marker is not drawn (no box to tick in a result); the match then at the start.
    let task = rendered_text_from_html(&val(&model, kitchen, "excerptHtml"), &[]);
    assert!(task.text.starts_with("remont kuchni"), "{}", task.text);
    assert_eq!(
        marked(
            &task.text,
            &model.row(kitchen).unwrap().excerpt_html_matches
        ),
        "remont"
    );
    // Another language: the chip's date in it.
    model.set_locale("pl");
    model.fire_timer();
    mirror.assert_current(&model);
    assert!(val(&model, home, "excerptHtml").contains("paź"));
    // The palette gone: plain excerpts again.
    model.set_palette(&Default::default());
    refresh(&mut model, &mut mirror);
    assert_eq!(val(&model, home, "excerptHtml"), "");
}

#[test]
fn search_real_matches_before_typos() {
    // The sample notebook: "zolw" is a prefix of "żółwia" in a long day, and one letter away from
    // "Żółć" in a short one, which the index's BM25 score ranks higher.
    let host = open(&[
        (
            "journals/2026-10-07.md",
            "- Początek remontu! #projekt/dom\n- [x] Wybrać kolor ścian w salonie\n\
             - Skończona „Ferdydurke” — [[Książki 2026]]\n- Żółć, ćma, źdźbło, łąka — Brulion lubi polskie znaki.\n",
        ),
        (
            "journals/2026-10-14.md",
            "- Pierwszy dzień z [[Witaj w Brulionie|Brulionem]] #przewodnik\n\
             - [ ] Przejrzeć [[Remont mieszkania]] i zamówić farbę 📅 2026-10-16\n\
             - Spotkanie z ekipą remontową ⏰ 2026-10-15 17:30\n\
             - Przeczytane dziś: 40 stron „Lalki” — [[Książki 2026]]\n\
             - Pomysł na obiad: [[Przepisy#Pierogi ruskie|pierogi ruskie]] #pomysł\n\
             \x20 - albo żurek, jeśli będzie zakwas\n\
             - Szybkie notatki (Ctrl+Shift+N, na telefonie skrót na ikonie Brulionu) trafiają właśnie tutaj.\n\
             - Plan na wieczór\n  - Nakarmić żółwia Franka\n",
        ),
    ]);
    let (mut model, mut mirror) = start(SearchResultModel::new(), &host);
    model.set_query("zolw");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "path"),
        strings(&["journals/2026-10-14.md", "journals/2026-10-07.md"])
    );
    let first = model.row(0).unwrap().clone();
    assert_eq!(marked(&first.excerpt, &first.excerpt_matches), "żółw");
    assert!(model.row(1).unwrap().excerpt_matches.is_empty()); // the typo-tolerant hit, last
}

// Attachments merge with the notes by what was typed, then by score; the scope "attachments" and
// the query's own filters narrow them (the attachments' text itself is the host's).
#[test]
fn search_attachments_merge_with_notes() {
    use brulion_attachments::{Hit, Kind};
    let host = open(&[("Notatka.md", "- dziennik: żółw\n")]);
    host.set_attachment_hits(vec![Hit {
        path: "pliki/zolw.pdf".into(),
        kind: Kind::Pdf,
        page: 3,
        matched_pages: 2,
        page_count: 10,
        score: 1.0,
        literal: 1,
        excerpt: "żółw na stronie trzeciej".into(),
        find: "żółw".into(),
        ..Hit::default()
    }]);
    let (mut model, mut mirror) = start(SearchResultModel::new(), &host);
    model.set_query("zolw");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.attachment_count(), 1);
    let pdf = model
        .row(
            col(&model, "kind")
                .iter()
                .position(|k| k == "pdf")
                .expect("the PDF"),
        )
        .unwrap()
        .clone();
    assert_eq!((pdf.page, pdf.page_count, pdf.matched_pages), (3, 10, 2));
    assert_eq!(pdf.title, "zolw.pdf");
    assert_eq!(pdf.folder, "pliki");
    model.set_scope("attachments");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "kind"), strings(&["pdf"]));
    model.set_scope("all");
    model.set_query("zolw in:notes");
    refresh(&mut model, &mut mirror);
    assert!(model.query_filtered());
    assert_eq!(col(&model, "kind"), strings(&["note"]));
    model.set_query("zolw in:pdf");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "kind"), strings(&["pdf"]));
}

// ---- History ----------------------------------------------------------------------------------------

#[test]
fn history_list() {
    let host = open(&[("Notatka.md", "- wersja 1\n")]);
    let (mut model, mut mirror) = start(HistoryModel::new(), &host);
    model.set_path("Notatka.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 0);
    assert_eq!(model.current_text(), "- wersja 1\n");
    assert!(model.exists());

    assert!(host.write_file("Notatka.md", "- wersja 2 zażółć\n"));
    host.set_now(date(2026, 10, 14).at(10, 40, 0, 0));
    assert!(host.write_file("Notatka.md", "- wersja 3\n"));
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 2);
    assert_eq!(model.text_at(0), "- wersja 2 zażółć\n"); // newest first
    assert_eq!(model.text_at(1), "- wersja 1\n");
    assert_eq!(val(&model, 0, "reason"), "user");
    assert_eq!(
        val(&model, 0, "reasonLabel"),
        brulion_app_content::history::reason_label("user")
    );
    assert_eq!(val(&model, 0, "newest"), "true");
    assert_eq!(val(&model, 1, "newest"), "false");
    assert_eq!(val(&model, 0, "day"), "Today");
    assert!(!val(&model, 0, "clock").is_empty());
    assert_eq!(val(&model, 1, "sizeLabel"), "11 B");
    assert_eq!(model.current_text(), "- wersja 3\n");

    // Restoring keeps the replaced text as a version.
    assert!(model.restore(1));
    mirror.assert_current(&model);
    assert_eq!(host.file("Notatka.md"), "- wersja 1\n");
    assert_eq!(model.current_text(), "- wersja 1\n");
    assert_eq!(model.text_at(0), "- wersja 3\n");
    assert_eq!(model.row_count(), 3);
    let id = val(&model, 2, "id");
    assert_eq!(model.row_of(&id), Some(2));
    assert!(!model.restore(7));

    // A deleted page keeps its versions.
    host.remove("Notatka.md");
    refresh(&mut model, &mut mirror);
    assert!(!model.exists());
    assert_eq!(model.current_text(), "");
    assert!(model.row_count() >= 3);
    assert!(model.restore(0));
    assert!(host.exists("Notatka.md"));
}

#[test]
fn history_of_command_line_edits() {
    // brulion-cli writes with the History reason "cli" (an AI agent's edits can be found and
    // undone in the app's history).
    let host = open(&[("Dziennik.md", "- rano\n")]);
    host.set_history_reason("cli");
    assert!(host.write_file("Dziennik.md", "- rano\n- od agenta: żółw\n"));
    let (mut model, mut mirror) = start(HistoryModel::new(), &host);
    model.set_path("Dziennik.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 1);
    assert_eq!(val(&model, 0, "reason"), "cli");
    assert_eq!(
        val(&model, 0, "reasonLabel"),
        "Replaced from the command line (agent)"
    );
    assert_eq!(val(&model, 0, "reasonIcon"), "terminal");
    assert_ne!(
        brulion_app_content::history::reason_label("cli"),
        brulion_app_content::history::reason_label("user")
    );
}

// A page's versions on GitHub and on the server join this device's, in time order, their text
// fetched when asked for.
#[test]
fn history_with_remote_versions() {
    use brulion_app_content::host::RemoteVersion;
    let host = open(&[("Notatka.md", "- teraz\n")]);
    let now_ms = host.now_ms();
    host.add_version("Notatka.md", now_ms - 5_000, "user", "- lokalnie\n");
    host.set_github(vec![RemoteVersion {
        id: "abcdef0123456".into(),
        reason: "github".into(),
        time_ms: now_ms - 1_000,
        size: 0,
        message: "Zmiana żółwia".into(),
        author: "Jan".into(),
    }]);
    host.set_server(vec![RemoteVersion {
        id: "42".into(),
        reason: "server".into(),
        time_ms: now_ms - 9_000,
        size: 2048,
        message: String::new(),
        author: "Ola".into(),
    }]);
    let (mut model, mut mirror) = start(HistoryModel::new(), &host);
    model.set_path("Notatka.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "reason"),
        strings(&["github", "user", "server"])
    );
    assert_eq!(
        val(&model, 0, "reasonLabel"),
        "In the repository: Zmiana żółwia"
    );
    assert_eq!(val(&model, 0, "sizeLabel"), "Jan · abcdef0");
    assert_eq!(val(&model, 2, "reasonLabel"), "On the server, by Ola");
    assert_eq!(val(&model, 2, "sizeLabel"), "2,0 kB");
    // The text arrives when asked for; restoring waits for it.
    assert_eq!(model.text_at(0), "");
    assert!(!model.restore(0));
    host.set_remote_text("abcdef0123456", "- z repozytorium\n");
    let serial = model.text_serial();
    assert_eq!(model.text_at(0), "- z repozytorium\n");
    assert_eq!(model.text_serial(), serial + 1);
    assert!(model.restore(0));
    assert_eq!(host.file("Notatka.md"), "- z repozytorium\n");
}

// ---- Outline ----------------------------------------------------------------------------------------

struct Item {
    level: i64,
    text: String,
    view: String,
    line: i64,
}

#[derive(Default)]
struct Blocks(RefCell<Vec<Item>>);

impl Blocks {
    fn add(&self, level: i64, text: &str, view: &str, line: i64) {
        self.0.borrow_mut().push(Item {
            level,
            text: text.to_string(),
            view: view.to_string(),
            line,
        });
    }
}

impl OutlineSource for Blocks {
    fn row_count(&self) -> usize {
        self.0.borrow().len()
    }
    fn heading_level(&self, row: usize) -> i64 {
        self.0.borrow()[row].level
    }
    fn plain_text(&self, row: usize) -> String {
        self.0.borrow()[row].text.clone()
    }
    fn view(&self, row: usize) -> Option<String> {
        Some(self.0.borrow()[row].view.clone())
    }
    fn line(&self, row: usize) -> Option<i64> {
        Some(self.0.borrow()[row].line)
    }
}

#[test]
fn outline_follows_the_blocks() {
    let blocks = Rc::new(Blocks::default());
    blocks.add(0, "wstęp", "text", 0);
    blocks.add(2, "Plan dnia", "heading", 2);
    blocks.add(0, "- punkt", "text", 3);
    blocks.add(3, "Zakupy  na  jutro", "heading", 5);
    blocks.add(2, "  ", "heading", 7); // empty heading: skipped
    blocks.add(1, "## w kodzie", "code", 9); // not a heading view
    let mut outline = OutlineModel::new();
    let mut mirror = ViewMirror::new(&outline);
    outline.set_source(Some(blocks.clone()));
    mirror.assert_current(&outline);
    assert_eq!(outline.count(), 2);
    assert_eq!(
        col(&outline, "text"),
        strings(&["Plan dnia", "Zakupy na jutro"])
    );
    assert_eq!(col(&outline, "depth"), strings(&["0", "1"]));
    assert_eq!(col(&outline, "row"), strings(&["1", "3"]));
    assert_eq!(outline.entry_for_source_row(0), None);
    assert_eq!(outline.entry_for_source_row(2), Some(0));
    assert_eq!(outline.entry_for_source_row(10), Some(1));

    // Typing in a heading updates in place; a new heading resets.
    let resets0 = resets(&outline);
    blocks.0.borrow_mut()[1].text = "Plan dnia — środa".to_string();
    outline.source_data_changed(&[SourceRole::PlainText]);
    assert!(outline.is_pending());
    outline.fire_timer();
    mirror.assert_current(&outline);
    assert_eq!(col(&outline, "text")[0], "Plan dnia — środa");
    assert_eq!(resets(&outline), resets0);
    blocks.add(1, "Tytuł", "heading", 11);
    outline.source_structure_changed();
    outline.fire_timer();
    mirror.assert_current(&outline);
    assert_eq!(outline.count(), 3);
    assert_eq!(col(&outline, "depth"), strings(&["1", "2", "0"]));
    // A change of other roles only (the editor's html rendered again after an index change, a
    // selection, a fold): the outline does not read every row again.
    let changed0 = outline
        .events()
        .iter()
        .filter(|e| matches!(e, ModelEvent::Changed { .. }))
        .count();
    blocks.0.borrow_mut()[1].text = "Plan bez sygnału".to_string(); // seen only when rebuilt
    outline.source_data_changed(&[SourceRole::Other]);
    assert!(!outline.is_pending());
    outline.fire_timer();
    assert_eq!(col(&outline, "text")[0], "Plan dnia — środa");
    let changed1 = outline
        .events()
        .iter()
        .filter(|e| matches!(e, ModelEvent::Changed { .. }))
        .count();
    assert_eq!(changed1, changed0);
    // Its roles: rebuilt.
    outline.source_data_changed(&[SourceRole::PlainText]);
    outline.fire_timer();
    mirror.assert_current(&outline);
    assert_eq!(col(&outline, "text")[0], "Plan bez sygnału");
    outline.set_source(None);
    mirror.assert_current(&outline);
    assert_eq!(outline.count(), 0);
}

#[test]
fn host_is_shared_through_a_trait_object() {
    // (The models hold `Rc<dyn ContentHost>`; the fake is the same notebook for each of them.)
    let host = open(&[("Alfa.md", "- a\n")]);
    let shared: Rc<dyn ContentHost> = dynhost(&host);
    assert!(shared.exists("Alfa.md"));
    host.put("Beta.md", "- b\n");
    assert!(shared.exists("Beta.md"));
}
