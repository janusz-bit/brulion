//! The page tools (`tst_content_models.cpp`): what a rename touches, title checks, the summary and
//! the header's chips following the notebook, wiki links, the calendar's marks, tag suggestions;
//! and each reference rendered as the editor holds its block.

mod common;

use brulion_app_content::events::ListView;
use brulion_app_content::fake_host::FakeContentHost;
use brulion_app_content::host::{CalendarItem, ContentHost};
use brulion_app_content::listcore::WorkspaceList;
use brulion_app_content::pagetools::PageTools;
use brulion_app_content::refs::BacklinksModel;
use brulion_app_content::util::{render_block_at, render_context};
use brulion_dates::UiLocale;
use brulion_markdown::inlinerenderer::Palette;
use common::*;
use std::rc::Rc;

fn tools_on(host: &Rc<FakeContentHost>) -> PageTools {
    let mut tools = PageTools::new();
    tools.set_host(Some(dynhost(host)));
    tools
}

/// The notebook changed (the revision and its names): the summary follows.
fn notify(tools: &mut PageTools) {
    tools.notebook_changed();
    tools.notebook_changed();
}

/// The next event-loop turn: a posted refresh runs.
fn turn(tools: &mut PageTools) {
    if tools.refresh_pending() {
        tools.run_posted();
    }
}

// What a rename rewrites, said before a name is typed: the ```query filters naming the page count
// as links and tags.
#[test]
fn rename_impact_counts_queries() {
    let host = open(&[
        ("Dom.md", "- strona\n"),
        ("Notatka.md", "- #dom [[Dom]]\n"),
        (
            "Zapytania.md",
            "- ```query\n  tag:dom ref:Dom [[Dom]] page:\"Dom\" path:Dom tag:dom/x ref:Inna\n  ```\n",
        ),
        ("Inna.md", "- x\n"),
    ]);
    let tools = tools_on(&host);
    let any = tools.rename_impact("Dom.md");
    assert_eq!(any.notes, 2);
    assert_eq!(any.links, 5); // [[Dom]] + ref:, [[…]], page:, path:
    assert_eq!(any.tags, 2); // #dom + tag:dom (not tag:dom/x)
    assert_eq!(any.queries, 5);
}

#[test]
fn page_tools() {
    let host = open(&[
        (
            "Projekty/Dom.md",
            "---\naliases: [Domek, Chata]\ntags: [projekt, \"#Remont\"]\nstatus: w toku\n---\n# Dom\n- plan <script>\n- ![[plan.png]]\n",
        ),
        ("Archiwum/Dom.md", "- stary\n"),
        ("A.md", "- [[Projekty/Dom]] i [[Projekty/Dom|dom]]\n"),
        ("B.md", "- ![[Projekty/Dom]] ((zzz))\n"),
        ("Projekty/Inne.md", "- tu [[Dom]] #remont\n"),
        ("Projekty/żółw.md", "- zwierzę\n"),
        ("assets/plan.png", "\u{89}PNG"),
        ("journals/2026_10_13.md", "- z Logseqa\n"),
    ]);
    let tools = tools_on(&host);
    let impact = tools.rename_impact("Projekty/Dom.md");
    assert_eq!(impact.notes, 3);
    assert_eq!(impact.links, 4);
    assert_eq!(tools.rename_impact("Nie ma.md").notes, 0);

    assert_eq!(
        tools.validate_title("Projekty/Dom.md", "Dom nad jeziorem"),
        ""
    );
    assert!(!tools.validate_title("Projekty/Dom.md", "   ").is_empty());
    assert!(!tools.validate_title("Projekty/Dom.md", "Inne").is_empty());
    assert_eq!(tools.validate_title("Projekty/Dom.md", "dom"), ""); // only the case changes
    assert_eq!(tools.validate_title("Projekty/Dom.md", "Dom/Inne"), ""); // "/" becomes a space
    // Another page's name in another case: one file on case-insensitive storage (Android).
    assert!(!tools.validate_title("Projekty/Dom.md", "inne").is_empty());
    assert!(!tools.validate_title("Projekty/Dom.md", "ŻÓŁW").is_empty());
    assert_eq!(tools.validate_title("Projekty/Dom.md", "Żółwie"), "");
    assert_eq!(tools.validate_title("Projekty/Inne.md", "INNE"), ""); // its own name
    assert_eq!(
        tools.validate_title("Projekty/Dom.md", "Inne"),
        "A page named “Inne” already exists in this folder."
    );
    assert_eq!(
        tools.validate_title("Projekty/Dom.md", ""),
        "Enter a title."
    );

    let s = tools.summary("Projekty/Dom.md");
    assert_eq!(s.aliases, strings(&["Domek", "Chata"]));
    assert_eq!(s.tags.len(), 2);
    assert_eq!(s.tags[0].tag, "projekt");
    assert_eq!(s.tags[1].tag, "remont");
    assert_eq!(s.properties.len(), 1);
    assert_eq!(s.properties[0].value, "w toku");
    assert_eq!(s.folder_parts.len(), 1);
    assert_eq!(s.backlinks, 3);
    assert!(s.exists);
    assert!(s.words >= 3);

    assert_eq!(tools.wiki_link("Projekty/Dom.md"), "[[Projekty/Dom]]"); // "Dom" alone is ambiguous
    assert_eq!(tools.wiki_link("Projekty/Inne.md"), "[[Inne]]");
    // The page part of every copied link: a daily note by its file name, an attachment by the
    // shortest name that reaches it, a page not written yet by its title.
    assert_eq!(tools.wiki_link("journals/2026_10_13.md"), "[[2026_10_13]]");
    assert_eq!(tools.wiki_link("assets/plan.png"), "[[plan.png]]");
    assert_eq!(tools.wiki_link("Nowe/Plan podróży.md"), "[[Plan podróży]]");
    assert_eq!(
        tools.journal_path_for("2026-10-13"),
        "journals/2026_10_13.md"
    ); // Logseq's name
    assert_eq!(
        tools.journal_path_for("2026-10-12"),
        "journals/2026-10-12.md"
    ); // not there yet
    assert!(!host.exists("journals/2026-10-12.md"));
    assert_eq!(tools.journal_path_for("2026-13-45"), "");
    assert_eq!(
        tools.export_file_name("Projekty/Dom.md", "html"),
        "Dom.html"
    );
    assert_eq!(
        tools.export_file_name("Projekty/Dom.md", "markdown"),
        "Dom.md"
    );
    assert_eq!(
        tools.export_text("Projekty/Dom.md", "markdown"),
        host.file("Projekty/Dom.md")
    );
    assert_eq!(tools.export_text("Nie ma.md", "markdown"), "");
    let formats = tools.export_formats();
    assert_eq!(
        formats.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        ["markdown", "html"]
    );
    assert_eq!(formats[1].extension, ".html");

    // (The HTML document is the host's exporter: here it answers nothing, as for a page that
    // cannot be read.)
    assert!(tools.save_export("Projekty/Dom.md", "markdown", "/tmp/Dom.md"));
    let saved = host.saved_files();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].0, "/tmp/Dom.md");
    assert_eq!(saved[0].1, host.file("Projekty/Dom.md").into_bytes());
    assert!(!tools.save_export("Projekty/Dom.md", "markdown", ""));
    assert!(tools.copy_export("Projekty/Dom.md", "markdown"));
    assert_eq!(host.clipboard(), Some(host.file("Projekty/Dom.md")));
    assert!(tools.copy_text("żółw"));
    assert_eq!(host.clipboard().as_deref(), Some("żółw"));
}

// Links of rendered note text are followed like the editor does: from the note they are in; a
// link to a missing page opens it ready to be written.
#[test]
fn open_link_routes() {
    let host = open(&[("Dom.md", "- x\n"), ("Projekty/Inne.md", "- y\n")]);
    let tools = tools_on(&host);
    assert!(tools.open_link("page:Dom", "Projekty/Inne.md", false));
    assert!(tools.open_link("page:Nowa%20strona#Nag%C5%82%C3%B3wek", "Dom.md", true));
    assert!(tools.open_link("page:Dom#%5Eabc", "Dom.md", false));
    assert!(tools.open_link("tag:%C5%BC%C3%B3%C5%82w", "Dom.md", false));
    assert!(tools.open_link("block:abc", "Dom.md", false));
    assert!(tools.open_link("ext:https://example.com", "Dom.md", false));
    assert!(!tools.open_link("task:toggle", "Dom.md", false));
    assert!(!tools.open_link("reminder:0-5", "Dom.md", false));
    assert!(!tools.open_link("bez-dwukropka", "Dom.md", false));
    let routes = host.navigations();
    assert_eq!(routes.len(), 5);
    assert_eq!(
        (routes[0].0.path.as_str(), routes[0].0.target.as_str()),
        ("Dom.md", "Dom")
    );
    assert_eq!(
        (
            routes[1].0.path.as_str(),
            routes[1].0.target.as_str(),
            routes[1].0.heading.as_str(),
            routes[1].1
        ),
        ("", "Nowa strona", "Nagłówek", true)
    );
    assert_eq!(routes[2].0.block_id, "abc");
    assert_eq!(routes[3].0.tag, "żółw");
    assert_eq!(routes[4].0.block_id, "abc");
    assert_eq!(host.opened_urls(), strings(&["https://example.com"]));
}

// The page header's summary as typed properties: kept up to date when the notebook changes.
#[test]
fn page_tools_header_summary() {
    let host = open(&[
        (
            "Praca/Raport.md",
            "---\naliases: [Sprawozdanie]\ntags: [praca, \"#Pilne\"]\n---\n- treść\n",
        ),
        ("Praca.md", "- strona tagu\n"),
        (
            "Notatka.md",
            "- #praca/raporty i #praca/spotkania, znowu #praca/raporty\n- #praca\n",
        ),
    ]);
    let mut tools = tools_on(&host);
    assert!(tools.folder_parts().is_empty()); // no path yet
    assert_eq!(tools.header_summary().tag, None);
    let signals_before = tools.events().len();
    tools.set_path("Praca/Raport.md");
    let summary_changed = |t: &PageTools| {
        t.events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    brulion_app_content::events::ModelEvent::Signal("summaryChanged")
                )
            })
            .count()
    };
    assert_eq!(summary_changed(&tools), 1);
    assert!(tools.events().len() > signals_before);
    let parts = tools.folder_parts();
    assert_eq!(parts.len(), 1);
    assert_eq!(
        (parts[0].title.as_str(), parts[0].path.as_str()),
        ("Praca", "Praca")
    );
    let aliases = tools.alias_chips();
    assert_eq!(aliases.len(), 1);
    assert_eq!(
        (
            aliases[0].name.as_str(),
            aliases[0].key.as_str(),
            aliases[0].editable
        ),
        ("Sprawozdanie", "", false)
    );
    let tags = tools.tag_chips();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].key, "praca");
    assert_eq!(tags[1].key, "pilne");
    assert!(!tags[1].editable);

    // The page named by a tag: its key, text and sub-tags.
    tools.set_path("Praca.md");
    let tag = tools.header_tag().expect("the tag naming the page").clone();
    assert_eq!(tag.key, "praca");
    assert_eq!(tag.text, "#praca");
    assert!(tag.references > 0);
    let mut sub: Vec<String> = tools.sub_tags().iter().map(|t| t.tag.clone()).collect();
    sub.sort();
    assert_eq!(sub, strings(&["praca/raporty", "praca/spotkania"]));
    assert!(tools.folder_parts().is_empty());

    // A change in the notebook (another sub-tag): the summary follows.
    let before = summary_changed(&tools);
    host.put("Inna.md", "- #praca/zadania\n");
    notify(&mut tools);
    turn(&mut tools);
    assert!(summary_changed(&tools) > before);
    assert_eq!(tools.sub_tags().len(), 3);

    // No path: empty again.
    tools.set_path("");
    assert!(
        tools.header_tag().is_none() && tools.sub_tags().is_empty() && tools.tag_chips().is_empty()
    );
}

// The header's summary is computed again only for changes it shows: an edit of an unrelated page
// (every autosave while typing there) computes nothing; the page's own edits, a new referrer, a
// note that stopped linking, a sub-tag's count and the names do.
#[test]
fn page_tools_summary_follows_only_what_it_shows() {
    let host = open(&[
        ("Praca.md", "- strona tagu, słów pięć\n"),
        ("Notatka.md", "- [[Praca]] i #praca/raporty\n"),
        ("Obca.md", "- zażółć gęślą jaźń\n"),
        ("Druga.md", "- nic o pracy\n"),
    ]);
    let mut tools = tools_on(&host);
    tools.set_path("Praca.md");
    turn(&mut tools);
    assert_eq!(tools.summary("Praca.md").backlinks, 1);
    let mut computed = tools.summaries_computed();

    // An unrelated page, typed in several times.
    for text in [
        "- zażółć gęślą jaźń, więcej\n",
        "- zażółć gęślą jaźń, jeszcze więcej\n",
    ] {
        host.put("Obca.md", text);
        notify(&mut tools);
        turn(&mut tools);
    }
    assert_eq!(tools.summaries_computed(), computed);

    // The page itself: computed again, on the next turn. Its words are no part of the header's
    // summary (summary() counts them): a new word changes nothing the header shows.
    let summary_changed = |t: &PageTools| {
        t.events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    brulion_app_content::events::ModelEvent::Signal("summaryChanged")
                )
            })
            .count()
    };
    let changed0 = summary_changed(&tools);
    host.put("Praca.md", "- strona tagu, słów teraz sześć\n");
    notify(&mut tools);
    assert_eq!(tools.summaries_computed(), computed); // (not inside the save: on the next turn)
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    assert_eq!(summary_changed(&tools), changed0);
    assert_eq!(tools.summary("Praca.md").words, 5);
    // A tag of its own does.
    host.put(
        "Praca.md",
        "tags:: żółty\n\n- strona tagu, słów teraz sześć\n",
    );
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    assert_eq!(summary_changed(&tools), changed0 + 1);
    assert_eq!(tools.tag_chips().len(), 1);
    assert_eq!(tools.tag_chips()[0].key, "żółty");

    // A new referrer: a page that did not link here does now.
    host.put("Druga.md", "- teraz o [[Praca]]\n");
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    assert_eq!(tools.summary("Praca.md").backlinks, 2);
    // ... and stops (it is among the referrers kept from the last summary).
    host.put("Druga.md", "- znowu nic\n");
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    assert_eq!(tools.summary("Praca.md").backlinks, 1);

    // A sub-tag's count: another block of a note carrying it (its tags stay the same).
    assert_eq!(tools.sub_tags().len(), 1);
    assert_eq!(tools.sub_tags()[0].count, 1);
    host.put(
        "Notatka.md",
        "- [[Praca]] i #praca/raporty\n- znów #praca/raporty\n",
    );
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    assert_eq!(tools.sub_tags()[0].count, 2);
    // A new sub-tag in a note that carried none.
    host.put("Obca.md", "- zażółć #praca/spotkania\n");
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    assert_eq!(tools.sub_tags().len(), 2);

    // The page's edit waits for the next turn; a new page (the names) computes at once, and the
    // waiting computation finds nothing left to do.
    host.put("Praca.md", "- a\n");
    notify(&mut tools);
    host.put("Nowa.md", "- świeża\n");
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);

    // Again an unrelated edit: nothing.
    host.put("Nowa.md", "- świeża, dalej\n");
    notify(&mut tools);
    turn(&mut tools);
    assert_eq!(tools.summaries_computed(), computed);
}

// A tag spelling the notebook did not use before (the page's path, an alias) names the page too:
// the summary is computed again although no note it read changed.
#[test]
fn page_tools_summary_follows_new_tag_spellings() {
    let host = open(&[
        (
            "Projekty/Dom.md",
            "---\naliases: [dommek]\n---\n- remont łazienki\n",
        ),
        ("Notatka.md", "- [[Projekty/Dom]]\n"),
        ("Druga.md", "- nic\n"),
    ]);
    let mut tools = tools_on(&host);
    tools.set_path("Projekty/Dom.md");
    turn(&mut tools);
    let mut computed = tools.summaries_computed();
    host.put("Druga.md", "- teraz #projekty/dom\n");
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
    host.put("Druga.md", "- teraz #projekty/dom i #dommek\n");
    notify(&mut tools);
    turn(&mut tools);
    computed += 1;
    assert_eq!(tools.summaries_computed(), computed);
}

fn item(kind: &str, date: &str, status: &str, alarm: bool) -> CalendarItem {
    CalendarItem {
        kind: kind.into(),
        date: date.into(),
        status: status.into(),
        alarm,
        title: "Zadanie".into(),
        path: "Plan.md".into(),
        line: 0,
        time: String::new(),
    }
}

// The side panel's calendar: marks of a range and the entries of a day (the entries themselves
// are the host's: here the ones the C++ test's notes give).
#[test]
fn calendar_marks_and_entries() {
    let host = open(&[
        ("journals/2026-10-12.md", "- dzień z notatką\n"),
        ("Plan.md", "- plan\n"),
    ]);
    host.set_calendar(vec![
        item("journal", "2026-10-12", "", false),
        item("due", "2026-10-12", "todo", false),
        item("due", "2026-10-12", "done", false),
        item("due", "2026-10-15", "todo", false),
        item("reminder", "2026-10-15", "", false),
        item("scheduled", "2026-10-16", "todo", false),
        item("reminder", "2026-10-16", "", true),
    ]);
    let tools = tools_on(&host);
    let marks = tools.calendar_marks("2026-10-10", "2026-10-20", "2026-10-14");
    // A journal comes first, then at most three kinds a day, each once.
    let monday = &marks["2026-10-12"];
    assert_eq!(monday.len(), 2); // (the done task is no "overdue": the same kind is not repeated)
    assert_eq!(monday[0], "journal");
    assert!(monday.contains(&"overdue".to_string()), "{monday:?}");
    let thursday = &marks["2026-10-15"];
    assert!(
        thursday.contains(&"due".to_string()) && thursday.contains(&"reminder".to_string()),
        "{thursday:?}"
    );
    assert!(!thursday.contains(&"overdue".to_string())); // not before today
    let friday = &marks["2026-10-16"];
    assert!(
        friday.contains(&"scheduled".to_string()) && friday.contains(&"alarm".to_string()),
        "{friday:?}"
    );
    assert!(!marks.contains_key("2026-10-13"));
    for kinds in marks.values() {
        let mut once = kinds.clone();
        once.dedup();
        assert_eq!(&once, kinds);
    }
    // The same day seen from earlier: nothing is overdue yet.
    assert!(
        !tools
            .calendar_marks("2026-10-12", "2026-10-12", "2026-10-01")
            .get("2026-10-12")
            .is_some_and(|k| k.contains(&"overdue".to_string()))
    );
    assert!(
        tools
            .calendar_marks("zły", "2026-10-12", "2026-10-14")
            .is_empty()
    );

    // A day's entries leave its journal out.
    let entries = tools.calendar_entries("2026-10-12");
    assert_eq!(entries.len(), 2);
    assert!(
        entries
            .iter()
            .all(|e| e.kind != "journal" && e.path == "Plan.md")
    );
    assert!(tools.calendar_entries("2026-10-13").is_empty());

    let without = PageTools::new(); // no notebook
    assert!(
        without
            .calendar_marks("2026-10-10", "2026-10-20", "2026-10-14")
            .is_empty()
    );
    assert!(without.calendar_entries("2026-10-12").is_empty());
}

#[test]
fn tag_suggestions() {
    let tools = PageTools::new();
    assert!(tools.tag_suggestions(&[]).is_empty());
    let rows = tools.tag_suggestions(&[
        ("praca".into(), 3),
        ("żółw".into(), 0),
        ("Zażółć gęślą".into(), 0),
    ]);
    let shown: Vec<(&str, &str, &str, &str)> = rows
        .iter()
        .map(|r| {
            (
                r.title.as_str(),
                r.value.as_str(),
                r.subtitle.as_str(),
                r.icon.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("#praca", "praca", "3", ""),
            ("#żółw", "żółw", "", ""),
            ("#Zażółć gęślą", "Zażółć gęślą", "", ""),
        ]
    );
}

// Each reference is its block as the editor holds it (BlockDocument), rendered: found in the
// indexed note without parsing all of it — nested items, a task, a block in a quote, after
// frontmatter and page properties, CRLF and a byte order mark.
#[test]
fn backlinks_render_each_block_as_the_editor_holds_it() {
    let host = open(&[
        ("Cel.md", "- cel\n"),
        (
            "Lista.md",
            "- Góra\n\t- środek z [[Cel]]\n\t\t- [ ] zadanie [[Cel]] **pilne** ^z1\n\t- obok\n- [[Cel]] na wierzchu\n",
        ),
        (
            "Dokument.md",
            "---\ntags: [żółty]\n---\nstatus:: szkic\n\n# Nagłówek o [[Cel]]\n\nAkapit\nw dwóch liniach [[Cel]]\n\n> cytat z [[Cel]]\n> dalej\n\n1. numer [[Cel]]\n   ciąg dalszy\n",
        ),
        (
            "Windows.md",
            "\u{feff}- pierwszy [[Cel]]\r\n  - drugi #cel\r\n\r\n- trzeci [[Cel|cel]]\r\n",
        ),
    ]);
    let (mut model, mut mirror) = start(BacklinksModel::new(), &host);
    model.set_today("2026-10-14");
    model.set_path("Cel.md");
    refresh(&mut model, &mut mirror);
    let mut refs = 0;
    for i in 0..model.row_count() {
        if val(&model, i, "rowType") != "ref" {
            continue;
        }
        refs += 1;
        let path = val(&model, i, "path");
        let line: usize = val(&model, i, "line").parse().unwrap();
        let idx = host.index();
        let mut ctx = render_context(
            Some(&*host),
            idx.as_deref(),
            &path,
            Some(jiff::civil::date(2026, 10, 14)),
            UiLocale::Polish,
            Palette::default(),
        );
        ctx.task_checkbox = false;
        let want = render_block_at(&host.read_file(&path), line, &ctx);
        assert!(!want.is_empty(), "{path}:{line}");
        assert_eq!(val(&model, i, "html"), want, "{path}:{line}");
    }
    assert_eq!(refs, 10);
    assert_eq!(model.ref_count(), 10);
}

// A busy page: two years of daily notes, each a dozen blocks that mention [[Praca]]: the page's
// references (50 shown) are refreshed after every save anywhere in the notebook, so a refresh must
// not render every reference — an unrelated save is skipped by the index-change filter; showing
// more renders the next ones.
#[test]
fn backlinks_of_a_busy_page() {
    let host = open(&[
        ("Praca.md", "# Praca\n- projekty\n"),
        ("Inna.md", "- coś innego\n"),
    ]);
    for d in 0..120 {
        let day = jiff::civil::date(2026, 10, 14)
            .checked_sub(jiff::Span::new().days(d))
            .unwrap();
        let mut text = String::new();
        for b in 0..12 {
            if b % 4 == 0 {
                text.push_str(&format!(
                    "- [ ] Spotkanie w [[Praca]] o **budżecie** ⏰ 2026-10-20 09:00 #praca żółć {b}\n"
                ));
            } else {
                text.push_str(&format!(
                    "- Notatka {b} z dnia: zażółć gęślą jaźń [[Inna]] `kod` ~~skreślone~~\n"
                ));
            }
            text.push_str("  - podpunkt z [link](https://example.com) i ((abc))\n");
        }
        host.put(
            &format!("journals/{}.md", brulion_app_content::util::iso_date(day)),
            &text,
        );
    }
    let (mut refs, mut mirror) = start(BacklinksModel::new(), &host);
    refs.set_path("Praca.md");
    refs.set_limit(50);
    refresh(&mut refs, &mut mirror);
    assert_eq!(refs.ref_count(), 120 * 3);
    assert_eq!(refs.hidden_count(), 120 * 3 - 50);
    assert!(val(&refs, 1, "html").contains("<b>budżecie</b>"));

    // A save in an unrelated note (typing elsewhere): the rows stay, nothing is computed.
    let (resets0, events0) = (resets(&refs), refs.events().len());
    for save in 0..5 {
        host.put("Inna.md", &format!("- coś innego, dopisane {save}\n"));
        changed(&mut refs);
        assert_eq!(refs.pending_refresh_ms(), None);
    }
    assert_eq!(refs.events().len(), events0);
    assert_eq!(refs.ref_count(), 120 * 3);

    // Editing a referencing block updates its row.
    let path = val(&refs, 1, "path");
    let content = host.file(&path).replace("**budżecie**", "*planie*");
    host.put(&path, &content);
    changed(&mut refs);
    refs.fire_timer();
    mirror.assert_current(&refs);
    assert!(
        val(&refs, 1, "html").contains("<i>planie</i>"),
        "{}",
        val(&refs, 1, "html")
    );
    assert_eq!(resets(&refs), resets0);

    // Shown rows are rendered; showing more renders the next ones.
    refs.set_limit(100);
    refresh(&mut refs, &mut mirror);
    let ref_rows: Vec<usize> = (0..refs.row_count())
        .filter(|i| val(&refs, *i, "rowType") == "ref")
        .collect();
    assert_eq!(ref_rows.len(), 100);
    assert!(
        ref_rows
            .iter()
            .all(|i| val(&refs, *i, "html").contains("href=\"page:Praca\""))
    );
}
