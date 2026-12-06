//! The grouped references (`tst_content_models.cpp`): backlinks grouped by page, tags that name a
//! page, the limit, unlinked mentions turned into links, tag blocks and the tag list, and what the
//! rows follow of the notebook.

mod common;

use brulion_app_content::events::ListView;
use brulion_app_content::host::ContentHost;
use brulion_app_content::listcore::WorkspaceList;
use brulion_app_content::pagelist::PageListModel;
use brulion_app_content::pagetools::PageTools;
use brulion_app_content::refs::{BacklinksModel, TagBlocksModel};
use brulion_app_content::taglist::TagListModel;
use common::*;

/// "title (count)" for header rows, "  line: text" for refs (readable comparisons).
fn outline(m: &dyn ListView) -> Vec<String> {
    (0..m.row_count())
        .map(|i| {
            if val(m, i, "rowType") == "page" {
                format!("{} ({})", val(m, i, "title"), val(m, i, "count"))
            } else {
                format!("  {}: {}", val(m, i, "line"), val(m, i, "text"))
            }
        })
        .collect()
}

/// Runs the pending refresh (the timer fired) and checks the view followed.
fn settle<M: WorkspaceList + ListView>(m: &mut M, mirror: &mut ViewMirror) {
    if m.pending_refresh_ms().is_some() {
        m.fire_timer();
    }
    mirror.assert_current(&*m);
}

#[test]
fn backlinks_grouped_by_page() {
    let host = open(&[
        ("Projekty/Remont mieszkania.md", "# Remont\n- kafelki\n"),
        ("journals/2026-10-12.md", "- Rano: [[Remont mieszkania]]\n"),
        (
            "journals/2026-10-13.md",
            "- Zakupy\n  - [ ] farba do [[Remont mieszkania|remontu]] i [[Remont mieszkania]] <b>tanio</b>\n",
        ),
        (
            "Budżet.md",
            "Akapit o ![[Remont mieszkania]].\n\n- osobny blok z ((abc123))\n",
        ),
        ("Notatki/Ząbki.md", "- [[Remont mieszkania#Remont]] ^xyz\n"),
        ("Projekty/Remont mieszkania 2.md", "- blok ^abc123\n"),
    ]);
    let (mut model, mut mirror) = start(BacklinksModel::new(), &host);
    model.set_path("Projekty/Remont mieszkania.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        outline(&model),
        strings(&[
            "2026-10-13 (1)",
            "  1: farba do remontu i Remont mieszkania <b>tanio</b>",
            "2026-10-12 (1)",
            "  0: Rano: Remont mieszkania",
            "Budżet (1)",
            "  0: Akapit o Remont mieszkania.",
            "Ząbki (1)",
            "  0: Remont mieszkania › Remont",
        ])
    );
    assert_eq!(model.ref_count(), 4);
    assert_eq!(model.page_count(), 4);
    assert_eq!(val(&model, 0, "journalDate"), "2026-10-13");
    assert_eq!(val(&model, 1, "breadcrumb"), "Zakupy");
    assert_eq!(val(&model, 1, "taskStatus"), "todo");
    let html = val(&model, 1, "html");
    assert!(html.contains("page:Remont%20mieszkania"), "{html}");
    // The checkbox is the row's own (ContentRefRow's TaskBox), not a glyph in the text.
    assert!(
        !html.contains("task:toggle") && !html.contains("[ ]") && html.contains("farba"),
        "{html}"
    );
    assert!(
        !html.contains("<b>tanio") && html.contains("&lt;b&gt;tanio"),
        "{html}"
    ); // escaped
    assert_eq!(val(&model, 7, "blockId"), "xyz");
    assert_eq!(val(&model, 7, "folder"), "Notatki");

    // Collapsing keeps the header and its count.
    model.toggle_collapsed("journals/2026-10-13.md");
    mirror.assert_current(&model);
    assert_eq!(model.row_count(), 7);
    assert_eq!(val(&model, 0, "collapsed"), "true");
    assert_eq!(val(&model, 0, "count"), "1");
    assert_eq!(model.ref_count(), 4);
    model.toggle_collapsed("journals/2026-10-13.md");
    mirror.assert_current(&model);
    assert_eq!(model.row_count(), 8);

    // Checking the task in the list writes the file; the row follows (no reset).
    let resets0 = resets(&model);
    assert!(model.toggle_task(1));
    assert!(host.file("journals/2026-10-13.md").contains("- [x] farba"));
    refresh(&mut model, &mut mirror);
    assert_eq!(val(&model, 1, "taskStatus"), "done");
    assert_eq!(resets(&model), resets0);
    assert!(!model.toggle_task(0)); // a header

    // The checkbox's status menu: any status, and "no status" removes the marker (the block
    // stays a backlink, now without a checkbox).
    assert!(model.set_task_status(1, "deferred"));
    assert!(host.file("journals/2026-10-13.md").contains("- [>] farba"));
    refresh(&mut model, &mut mirror);
    assert_eq!(val(&model, 1, "taskStatus"), "deferred");
    assert!(!model.set_task_status(1, "deferred")); // unchanged
    assert!(!model.set_task_status(1, "bogus"));
    assert!(!model.set_task_status(0, "todo")); // a header
    assert!(model.set_task_status(1, ""));
    assert!(host.file("journals/2026-10-13.md").contains("- farba"));
    refresh(&mut model, &mut mirror);
    assert_eq!(val(&model, 1, "taskStatus"), "");
    assert!(!model.set_task_status(1, "todo")); // no task any more
    assert!(!model.toggle_task(1));
    assert_eq!(resets(&model), resets0);

    // ((abc123)) points at the other page's block.
    let (mut other, mut other_mirror) = start(BacklinksModel::new(), &host);
    other.set_path("Projekty/Remont mieszkania 2.md");
    refresh(&mut other, &mut other_mirror);
    assert_eq!(
        outline(&other),
        strings(&["Budżet (1)", "  2: osobny blok z blok"])
    );
}

// A tag names a page (docs/SYNTAX.md §3): its references list the tagged blocks with the linking
// ones (one row per block), pages tagged as a whole, and for a page not written yet what already
// names it. Exactly the tag: sub-tags and other spellings are other pages.
#[test]
fn references_include_tags() {
    let host = open(&[
        ("Projekty/Dom.md", "# Dom\n- plan\n"),
        (
            "journals/2026-10-13.md",
            "- [[Dom]] i #dom w jednym bloku\n- tylko #Dom\n- #dom/kuchnia podtag\n",
        ),
        ("journals/2026-10-12.md", "- stare #dom\n"),
        ("Lista.md", "---\ntags: [dom]\n---\n- treść bez tagu\n"),
        ("Logseq.md", "tags:: dom\n\n- x #dom\n"),
        ("Żółw.md", "- zwierzę\n"),
        ("Zoo.md", "- #żółw\n- #zolw\n"),
        (
            "Notatki.md",
            "- #praca dziś\n- [[Praca]] jutro\n- #praca/raporty\n",
        ),
    ]);
    let (mut model, mut mirror) = start(BacklinksModel::new(), &host);
    model.set_path("Projekty/Dom.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        outline(&model),
        strings(&[
            "2026-10-13 (2)",
            "  0: Dom i #dom w jednym bloku",
            "  1: tylko #Dom",
            "2026-10-12 (1)",
            "  0: stare #dom",
            "Lista (0)",
            "Logseq (1)",
            "  2: x #dom",
        ])
    );
    assert_eq!(
        col(&model, "pageLevel"),
        strings(&[
            "false", "false", "false", "false", "false", "true", "true", "false"
        ])
    );
    assert_eq!(model.ref_count(), 6); // a page tagged as a whole is one reference
    assert_eq!(model.page_count(), 4);
    assert_eq!(model.tagged_count(), 6);
    assert_eq!(signals(&model, "taggedCountChanged"), 1);

    // Polish letters count, diacritics are not folded: #zolw is another page.
    model.set_path("Żółw.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(outline(&model), strings(&["Zoo (1)", "  0: #żółw"]));
    model.set_path("zolw.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(outline(&model), strings(&["Zoo (1)", "  1: #zolw"]));
    // A page that exists only as a tag and a link: both, in one group; not the sub-tag.
    model.set_path("Praca.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        outline(&model),
        strings(&["Notatki (2)", "  0: #praca dziś", "  1: Praca jutro"])
    );

    // The page tools: what a rename touches, the tag that names the page.
    let mut tools = PageTools::new();
    tools.set_host(Some(dynhost(&host)));
    let impact = tools.rename_impact("Projekty/Dom.md");
    assert_eq!(impact.links, 1);
    assert_eq!(impact.tags, 6); // #dom ×4, `tags:: dom`, frontmatter `dom`
    assert_eq!(impact.notes, 4);
    let s = tools.summary("Projekty/Dom.md");
    assert_eq!(s.backlinks, 4);
    let tag = s.tag.expect("the tag that names the page");
    assert_eq!(tag.key, "dom");
    assert_eq!(tag.text, "#dom");
    assert_eq!(tag.references, 6);
    assert_eq!(tag.sub_tags.len(), 1);
    assert_eq!(tag.sub_tags[0].tag, "dom/kuchnia");
    // A page not written yet: what names it already.
    let praca = tools.summary("Praca.md");
    assert_eq!(praca.backlinks, 1);
    let praca_tag = praca.tag.expect("a tag");
    assert_eq!(praca_tag.references, 1);
    assert_eq!(praca_tag.sub_tags.len(), 1);
    assert_eq!(tools.tag_for("Ludzie/Jan Kowalski.md"), "#[[Jan Kowalski]]");
    assert_eq!(tools.tag_for("Żółw.md"), "#żółw");
    // The All pages column counts the pages that tag a page.
    let (mut pages, mut pages_mirror) = start(PageListModel::new(), &host);
    refresh(&mut pages, &mut pages_mirror);
    let paths = col(&pages, "path");
    let row = paths.iter().position(|p| p == "Projekty/Dom.md").unwrap();
    assert_eq!(val(&pages, row, "backlinks"), "4");
}

// Past the limit a page tagged as a whole is left out like a block: counted as hidden, so "show
// more" lists it.
#[test]
fn references_limit_counts_whole_pages() {
    let host = open(&[
        ("Projekt.md", "- opis\n"),
        ("journals/2026-10-13.md", "- a #projekt\n- b #projekt\n"),
        ("Zeta.md", "---\ntags: [projekt]\n---\n- treść\n"),
        ("Omega.md", "tags:: projekt\n\n- treść\n"),
    ]);
    let (mut model, mut mirror) = start(BacklinksModel::new(), &host);
    model.set_path("Projekt.md");
    model.set_limit(2);
    refresh(&mut model, &mut mirror);
    assert_eq!(
        outline(&model),
        strings(&["2026-10-13 (2)", "  0: a #projekt", "  1: b #projekt"])
    );
    assert_eq!(model.ref_count(), 4);
    assert_eq!(model.page_count(), 3);
    assert_eq!(model.hidden_count(), 2);
    model.set_limit(4);
    refresh(&mut model, &mut mirror);
    assert_eq!(
        outline(&model),
        strings(&[
            "2026-10-13 (2)",
            "  0: a #projekt",
            "  1: b #projekt",
            "Omega (0)",
            "Zeta (0)"
        ])
    );
    assert_eq!(model.hidden_count(), 0);
    // A block past the limit after a page tagged as a whole: both counted.
    model.set_limit(1);
    refresh(&mut model, &mut mirror);
    assert_eq!(
        outline(&model),
        strings(&["2026-10-13 (2)", "  0: a #projekt"])
    );
    assert_eq!(model.hidden_count(), 3);
}

// The tag that names a page not written yet is the one in use naming it most exactly
// (#praca/raporty for praca/raporty.md, not #raporty); the tag list knows each tag's page.
#[test]
fn tags_of_nested_and_alias_pages() {
    let host = open(&[
        (
            "journals/2026-10-13.md",
            "- raport #praca/raporty\n- #praca/raporty/q4 kwartał\n- #raporty inne\n- dzwonić do #Janek\n- #dom\n",
        ),
        (
            "Ludzie/Jan Kowalski.md",
            "---\naliases: [Janek]\n---\n- tel.\n",
        ),
        ("Projekty/Dom.md", "- x\n"),
    ]);
    let mut tools = PageTools::new();
    tools.set_host(Some(dynhost(&host)));
    let raporty = tools.summary("praca/raporty.md").tag.expect("a tag");
    assert_eq!(raporty.key, "praca/raporty");
    assert_eq!(raporty.text, "#praca/raporty");
    assert_eq!(raporty.references, 2); // #praca/raporty and #raporty name it
    assert_eq!(raporty.sub_tags.len(), 1);
    assert_eq!(raporty.sub_tags[0].tag, "praca/raporty/q4");
    assert_eq!(tools.tag_for("praca/raporty.md"), "#praca/raporty");
    assert_eq!(
        tools.summary("raporty.md").tag.expect("a tag").key,
        "raporty"
    );
    // the alias in use
    assert_eq!(
        tools
            .summary("Ludzie/Jan Kowalski.md")
            .tag
            .expect("a tag")
            .key,
        "janek"
    );
    // No tag names a picture (its references only suggest a link).
    assert!(tools.tag_for("assets/photo.png").is_empty());
    let photo = tools.summary("assets/photo.png").tag.expect("an empty tag");
    assert!(photo.key.is_empty());
    assert!(photo.text.is_empty());

    let (mut tags, mut mirror) = start(TagListModel::new(), &host);
    refresh(&mut tags, &mut mirror);
    let names = col(&tags, "tag");
    let page_of = |tag: &str| {
        let row = names.iter().position(|n| n == tag).unwrap();
        format!(
            "{}|{}",
            val(&tags, row, "page"),
            val(&tags, row, "pageTitle")
        )
    };
    assert_eq!(page_of("dom"), "Projekty/Dom.md|Dom");
    assert_eq!(page_of("janek"), "Ludzie/Jan Kowalski.md|Jan Kowalski");
    assert_eq!(page_of("praca/raporty"), "|");
}

#[test]
fn unlinked_mentions_become_links() {
    let host = open(&[
        ("Projekty/Dom.md", "---\naliases: [Domek]\n---\n- strona\n"),
        ("Archiwum/Dom.md", "- stary\n"),
        (
            "Plan.md",
            "- kupić farbę do domu\n- remont: dom i domek\n- `dom` w kodzie\n- już [[Projekty/Dom]]\n",
        ),
        (
            "journals/2026-10-13.md",
            "- Domek na działce, Dom\r\n- inne\r\n",
        ),
    ]);
    let (mut model, mut mirror) = start(BacklinksModel::new(), &host);
    model.set_path("Projekty/Dom.md");
    model.set_mode("unlinked");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.names(), strings(&["Dom", "Domek"]));
    assert_eq!(
        outline(&model),
        strings(&[
            "2026-10-13 (1)",
            "  0: Domek na działce, Dom",
            "Plan (1)",
            "  1: remont: dom i domek",
        ])
    );
    assert!(val(&model, 1, "html").contains("<span style=\"background-color:"));

    // "dom" alone resolves to the other Dom — the link names this page's path and keeps the text
    // as written.
    assert!(model.link_mention(3));
    assert_eq!(
        host.file("Plan.md"),
        "- kupić farbę do domu\n- remont: [[Projekty/Dom|dom]] i domek\n- `dom` w kodzie\n- już [[Projekty/Dom]]\n"
    );
    // An alias resolves by itself; CRLF is kept.
    assert!(model.link_mention(1));
    assert_eq!(
        host.file("journals/2026-10-13.md"),
        "- [[Domek]] na działce, Dom\r\n- inne\r\n"
    );
    refresh(&mut model, &mut mirror);

    // link_all goes through what is left (the journal's "Dom", the plan's "domek").
    let linked = model.link_all();
    assert!(linked >= 1, "{linked}");
    refresh(&mut model, &mut mirror);
    assert_eq!(model.ref_count(), 0);
    assert!(
        host.file("journals/2026-10-13.md")
            .contains("[[Projekty/Dom|Dom]]")
    );

    let (mut linked_model, mut linked_mirror) = start(BacklinksModel::new(), &host);
    linked_model.set_path("Projekty/Dom.md");
    refresh(&mut linked_model, &mut linked_mirror);
    assert_eq!(linked_model.page_count(), 2);
    assert!(!model.link_mention(0)); // nothing listed any more
}

#[test]
fn tag_blocks_and_list() {
    let host = open(&[
        (
            "Praca.md",
            "---\ntags: [Praca]\n---\n- spotkanie #Praca/Projekt\n- bez tagu\n",
        ),
        (
            "journals/2026-10-13.md",
            "- [ ] raport #praca\n  - szczegóły #inny\n- obiad #dom\n",
        ),
        ("Dom.md", "- remont #dom #pilne\n"),
    ]);
    let (mut blocks, mut mirror) = start(TagBlocksModel::new(), &host);
    blocks.set_tag("#Praca");
    refresh(&mut blocks, &mut mirror);
    assert_eq!(blocks.tag(), "praca");
    assert_eq!(blocks.display().to_lowercase(), "praca");
    assert_eq!(
        outline(&blocks),
        strings(&[
            "2026-10-13 (1)",
            "  0: raport #praca",
            "Praca (1)",
            "  3: spotkanie #Praca/Projekt",
        ])
    );
    assert_eq!(val(&blocks, 2, "pageLevel"), "true");
    assert_eq!(val(&blocks, 0, "pageLevel"), "false");
    assert_eq!(blocks.sub_tags().len(), 1);
    assert_eq!(blocks.sub_tags()[0].tag, "praca/projekt");
    let (mut sub, mut sub_mirror) = start(TagBlocksModel::new(), &host);
    sub.set_tag("praca/projekt");
    refresh(&mut sub, &mut sub_mirror);
    assert_eq!(sub.parent_tag(), "praca");
    assert_eq!(sub.ref_count(), 1);

    let (mut list, mut list_mirror) = start(TagListModel::new(), &host);
    refresh(&mut list, &mut list_mirror);
    assert_eq!(list.total_count(), 5);
    assert_eq!(col(&list, "tag")[0], "dom"); // most used first (2), ties by name
    list.set_sort_key("name");
    refresh(&mut list, &mut list_mirror);
    assert_eq!(
        col(&list, "tag"),
        strings(&["dom", "inny", "pilne", "praca", "praca/projekt"])
    );
    assert_eq!(val(&list, 4, "depth"), "1");
    assert_eq!(val(&list, 4, "leaf"), "Projekt");
    assert_eq!(val(&list, 4, "parent"), "praca");
    list.set_filter("PRAC");
    refresh(&mut list, &mut list_mirror);
    assert_eq!(col(&list, "tag"), strings(&["praca", "praca/projekt"]));
    assert_eq!(list.tag(0).unwrap().matches.len(), 4);
}

// A page's references are computed again only when a note they come from changes, or one that may
// now add some (a new link or tag naming the page; for mentions, any other note): typing in the
// page itself — every autosave — computes nothing, also for the unlinked mentions, which read the
// text of the whole notebook.
#[test]
fn references_skip_edits_of_the_page_itself() {
    let host = open(&[
        ("Cel.md", "- strona celu\n"),
        ("Źródło.md", "- link do [[Cel]]\n"),
        ("Inna.md", "- tu jest Cel bez linku\n"),
        ("Obca.md", "- nic\n"),
    ]);
    let (mut linked, mut linked_mirror) = start(BacklinksModel::new(), &host);
    linked.set_path("Cel.md");
    refresh(&mut linked, &mut linked_mirror);
    let (mut unlinked, mut unlinked_mirror) = start(BacklinksModel::new(), &host);
    unlinked.set_path("Cel.md");
    unlinked.set_mode("unlinked");
    refresh(&mut unlinked, &mut unlinked_mirror);
    assert_eq!(linked.ref_count(), 1);
    assert_eq!(unlinked.ref_count(), 1);
    let (linked0, unlinked0) = (
        signals(&linked, "refreshed"),
        signals(&unlinked, "refreshed"),
    );

    // The page itself, twice (two autosaves), with links to itself (no backlinks).
    host.put("Cel.md", "- strona celu, zmieniona [[Cel]]\n");
    changed(&mut linked);
    changed(&mut unlinked);
    host.put(
        "Cel.md",
        "- strona celu, zmieniona dwa razy [[Cel]] [[#Nagłówek]]\n",
    );
    changed(&mut linked);
    changed(&mut unlinked);
    assert_eq!(linked.pending_refresh_ms(), None);
    assert_eq!(unlinked.pending_refresh_ms(), None);
    assert_eq!(signals(&linked, "refreshed"), linked0);
    assert_eq!(signals(&unlinked, "refreshed"), unlinked0);

    // A note without a link: the linked list stays, the mentions are looked for again.
    host.put("Obca.md", "- nic, a teraz Cel\n");
    changed(&mut linked);
    changed(&mut unlinked);
    settle(&mut unlinked, &mut unlinked_mirror);
    assert_eq!(unlinked.ref_count(), 2);
    assert_eq!(linked.pending_refresh_ms(), None);
    assert_eq!(signals(&linked, "refreshed"), linked0);

    // The note the reference comes from: its row follows.
    host.put("Źródło.md", "- nowy tekst z [[Cel]]\n");
    changed(&mut linked);
    settle(&mut linked, &mut linked_mirror);
    assert_eq!(signals(&linked, "refreshed"), linked0 + 1);
    assert_eq!(
        outline(&linked),
        strings(&["Źródło (1)", "  0: nowy tekst z Cel"])
    );
    // A note that links to the page now, and a tag naming it.
    host.put("Obca.md", "- teraz z [[Cel]]\n");
    changed(&mut linked);
    settle(&mut linked, &mut linked_mirror);
    assert_eq!(linked.ref_count(), 2);
    host.put("Inna.md", "- otagowana #Cel\n");
    changed(&mut linked);
    settle(&mut linked, &mut linked_mirror);
    assert_eq!(linked.ref_count(), 3);
    // A link taken out of a note the rows came from.
    host.put("Źródło.md", "- bez linku\n");
    changed(&mut linked);
    settle(&mut linked, &mut linked_mirror);
    assert_eq!(linked.ref_count(), 2);
    // A new page (names changed): computed again.
    let before = signals(&linked, "refreshed");
    host.put("Nowa.md", "- [[Cel]]\n");
    changed(&mut linked);
    settle(&mut linked, &mut linked_mirror);
    assert!(signals(&linked, "refreshed") > before);
    assert_eq!(linked.ref_count(), 3);
}

// What the rows show of other notes — the icon of a page they link to (the page itself too), the
// text of a `[[Page#^id]]` block — follows that note, although it is not where the rows come from;
// typing in the page that does not change what they show computes nothing.
#[test]
fn references_follow_what_they_show_of_other_notes() {
    let host = open(&[
        ("Cel.md", "- strona celu\n- blok docelowy ^abc\n"),
        ("Źródło.md", "- [[Cel]] i [[Cel#^abc]] oraz [[Inna]]\n"),
        ("Inna.md", "- inna strona\n"),
    ]);
    let (mut linked, mut mirror) = start(BacklinksModel::new(), &host);
    linked.set_path("Cel.md");
    refresh(&mut linked, &mut mirror);
    assert_eq!(linked.ref_count(), 1);
    let html = |m: &BacklinksModel| val(m, 1, "html");
    assert!(html(&linked).contains("blok docelowy"));
    let refreshed = signals(&linked, "refreshed");

    // Typing in the page outside the block the row shows: nothing to compute.
    host.put("Cel.md", "- strona celu, zmieniona\n- blok docelowy ^abc\n");
    changed(&mut linked);
    assert_eq!(linked.pending_refresh_ms(), None);
    assert_eq!(signals(&linked, "refreshed"), refreshed);

    // The block the row shows: its new text.
    host.put(
        "Cel.md",
        "- strona celu, zmieniona\n- blok poprawiony ^abc\n",
    );
    changed(&mut linked);
    settle(&mut linked, &mut mirror);
    assert!(html(&linked).contains("blok poprawiony"));
    assert!(!html(&linked).contains("blok docelowy"));

    // The page's icon, in front of the links to it.
    let without_icon = html(&linked);
    host.put(
        "Cel.md",
        "---\nicon: 🚀\n---\n- strona celu, zmieniona\n- blok poprawiony ^abc\n",
    );
    changed(&mut linked);
    settle(&mut linked, &mut mirror);
    assert_ne!(html(&linked), without_icon);

    // Another page the row links to: its icon too.
    let before_other = html(&linked);
    host.put("Inna.md", "---\nicon: 🌳\n---\n- inna strona\n");
    changed(&mut linked);
    settle(&mut linked, &mut mirror);
    assert_ne!(html(&linked), before_other);
    // …but not its text, which the row does not show.
    let count = signals(&linked, "refreshed");
    host.put("Inna.md", "---\nicon: 🌳\n---\n- inna strona, zmieniona\n");
    changed(&mut linked);
    assert_eq!(linked.pending_refresh_ms(), None);
    assert_eq!(signals(&linked, "refreshed"), count);
}

// A list that is not active (its view kept hidden) computes nothing when notes change: it only
// goes stale, and is computed at once when it becomes active again.
#[test]
fn inactive_references_go_stale() {
    let host = open(&[("Cel.md", "- cel\n"), ("Źródło.md", "- [[Cel]]\n")]);
    let (mut linked, mut mirror) = start(BacklinksModel::new(), &host);
    linked.set_path("Cel.md");
    refresh(&mut linked, &mut mirror);
    linked.set_active(false);
    host.put("Inna.md", "- też [[Cel]]\n");
    changed(&mut linked);
    assert!(linked.is_stale());
    assert_eq!(linked.pending_refresh_ms(), None);
    assert_eq!(linked.ref_count(), 1);
    linked.set_active(true);
    mirror.assert_current(&linked);
    assert_eq!(linked.ref_count(), 2);
    assert!(host.exists("Inna.md"));
}
