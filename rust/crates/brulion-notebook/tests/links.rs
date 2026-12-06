//! `tst_notebook_links`: the links Brulion copies, as `brulion-cli block link` gives them: a block's
//! ((id)), [[Page#^id]] and !((id)) (the id added when missing, Polish text kept), a heading's
//! [[Page#Heading]] / ![[Page#Heading]] — or, when its name is not unique, the links through its
//! id ![[Page#^id]], as the editor copies them — and the page part of a link.

use std::cell::RefCell;

use brulion_index::VaultIndex;
use brulion_index::query::{QueryFilterKind, parse_query};
use brulion_markdown::VaultConfig;
use brulion_notebook::{block_links, copied_link, page_link_target, page_link_target_in};
use brulion_util::paths;

#[test]
fn block_links_rows() {
    // (name, content, line, wiki link, embed, heading link); "ID" is the block's id, "" = no links.
    let rows: Vec<(&str, &str, usize, &str, &str, &str)> = vec![
        (
            "block with an id",
            "# Dom\n- farba ^abc123\n",
            1,
            "[[Dom#^abc123]]",
            "!((abc123))",
            "",
        ),
        (
            "block without one",
            "# Dom\n- żółta farba\n",
            1,
            "[[Dom#^ID]]",
            "!((ID))",
            "",
        ),
        (
            "unique heading",
            "# Dom\n## Zakupy\n- farba\n## Plan\n",
            1,
            "[[Dom#^ID]]",
            "![[Dom#Zakupy]]",
            "[[Dom#Zakupy]]",
        ),
        (
            "Logseq heading in a list item",
            "- ## Lista rzeczy\n\t- szczoteczka\n",
            0,
            "[[Dom#^ID]]",
            "![[Dom#Lista rzeczy]]",
            "[[Dom#Lista rzeczy]]",
        ),
        (
            "repeated heading",
            "## Zakupy\n- mleko\n## Zakupy\n- chleb\n",
            2,
            "[[Dom#^ID]]",
            "![[Dom#^ID]]",
            "",
        ),
        (
            "same name, other parents",
            "# Projekt\n## Zadania\n# Archiwum\n## Zadania\n",
            3,
            "[[Dom#^ID]]",
            "![[Dom#Archiwum#Zadania]]",
            "[[Dom#Archiwum#Zadania]]",
        ),
        (
            "blank line after a block",
            "- a\n\n- b\n",
            1,
            "[[Dom#^ID]]",
            "!((ID))",
            "",
        ),
        ("frontmatter", "---\ntytuł: Dom\n---\n- a\n", 1, "", "", ""),
    ];
    for (name, content, line, wiki, embed, heading) in rows {
        let links = block_links(content, line, "Dom", None);
        if wiki.is_empty() {
            assert!(links.is_none(), "{name}");
            continue;
        }
        let links = links.unwrap_or_else(|| panic!("{name}: links"));
        assert_eq!(links.id.chars().count(), 6, "{name}");
        assert_eq!(
            links.added,
            !content.contains(&format!("^{}", links.id)),
            "{name}"
        );
        assert_eq!(
            links.content.matches(&format!("^{}", links.id)).count(),
            1,
            "{name}"
        );
        // The block's first line.
        assert_eq!(
            links.line,
            if content.starts_with("- a\n\n") {
                0
            } else {
                line
            },
            "{name}"
        );
        assert_eq!(links.ref_text, format!("(({}))", links.id), "{name}");
        assert_eq!(links.wiki_link, wiki.replace("ID", &links.id), "{name}");
        assert_eq!(links.embed, embed.replace("ID", &links.id), "{name}");
        assert_eq!(links.heading_link, heading, "{name}");
        // Asked again on the text with the id: the same links, nothing added.
        let again = block_links(&links.content, line, "Dom", None).expect("again");
        assert!(!again.added, "{name}");
        assert_eq!(again.id, links.id, "{name}");
        assert_eq!(again.embed, links.embed, "{name}");
    }
}

#[test]
fn taken_ids_are_avoided() {
    let asked: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let is_taken = |id: &str| {
        asked.borrow_mut().push(id.to_owned());
        asked.borrow().len() < 3 // the first two are taken elsewhere in the notebook
    };
    let links = block_links("- a\n", 0, "Dom", Some(&is_taken)).expect("links");
    assert_eq!(asked.borrow().len(), 3);
    assert_eq!(Some(&links.id), asked.borrow().last());
}

#[test]
fn page_link_target_rows() {
    let config = VaultConfig::default();
    let no_shortest = |_: &str| String::new();
    let nowhere = |_: &str| String::new();
    // The index's shortest target wins.
    let shortest = |_: &str| "Projekty/Dom".to_owned();
    assert_eq!(
        page_link_target(
            "Archiwum/Projekty/Dom.md",
            &config,
            Some(&shortest),
            Some(&nowhere)
        ),
        "Projekty/Dom"
    );
    // Not indexed yet (a new page): the title, or the path when the title leads elsewhere.
    assert_eq!(
        page_link_target(
            "Projekty/Dom.md",
            &config,
            Some(&no_shortest),
            Some(&nowhere)
        ),
        "Dom"
    );
    let elsewhere = |_: &str| "Dom.md".to_owned();
    assert_eq!(
        page_link_target(
            "Projekty/Dom.md",
            &config,
            Some(&no_shortest),
            Some(&elsewhere)
        ),
        "Projekty/Dom"
    );
    let here = |_: &str| "Projekty/Dom.md".to_owned();
    assert_eq!(
        page_link_target("Projekty/Dom.md", &config, Some(&no_shortest), Some(&here)),
        "Dom"
    );
    assert_eq!(
        page_link_target("Projekty/Dom.md", &config, None, None),
        "Dom"
    );
    // A daily note by its name, whatever the index says.
    assert_eq!(
        page_link_target(
            "journals/2026-10-22.md",
            &config,
            Some(&shortest),
            Some(&elsewhere)
        ),
        "2026-10-22"
    );
    assert_eq!(
        page_link_target("", &config, Some(&shortest), Some(&nowhere)),
        ""
    );
}

#[test]
fn copied_links() {
    // (name, url, from path, text, path)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        ("tag", "tag:dom", "", "#dom", ""),
        (
            "tag with spaces",
            "tag:wa%C5%BCne%20sprawy",
            "",
            "#[[ważne sprawy]]",
            "",
        ),
        ("block", "block:abc123", "", "((abc123))", ""),
        (
            "web address",
            "ext:https://example.org/a?b=1",
            "",
            "https://example.org/a?b=1",
            "",
        ),
        // The page by its shortest target (two pages are called "Dom"), the heading kept.
        (
            "page with heading",
            "page:Dom#Plan%20pi%C4%99tra",
            "Inne.md",
            "[[Projekty/Dom#Plan piętra]]",
            "Projekty/Dom.md",
        ),
        (
            "same page heading",
            "page:#Zakupy",
            "Projekty/Dom.md",
            "[[Projekty/Dom#Zakupy]]",
            "Projekty/Dom.md",
        ),
        (
            "daily note",
            "page:2026-10-22",
            "Inne.md",
            "[[2026-10-22]]",
            "journals/2026-10-22.md",
        ),
        (
            "no such page",
            "page:Nowa%20strona",
            "Inne.md",
            "[[Nowa strona]]",
            "",
        ),
        (
            "no such page, heading",
            "page:Nowa#Cel",
            "Inne.md",
            "[[Nowa#Cel]]",
            "",
        ),
        ("date chip", "date:1-2", "", "", ""),
        ("no scheme", "Dom", "", "", ""),
    ];
    let config = VaultConfig::default();
    let resolve = |target: &str, _: &str| match target {
        "Dom" => "Projekty/Dom.md".to_owned(),
        "2026-10-22" => "journals/2026-10-22.md".to_owned(),
        _ => String::new(),
    };
    let shortest = |p: &str| {
        if p == "Projekty/Dom.md" {
            "Projekty/Dom".to_owned()
        } else {
            String::new()
        }
    };
    for (name, url, from, text, path) in rows {
        let copied = copied_link(url, from, &config, Some(&resolve), Some(&shortest), None);
        assert_eq!(copied.text, text, "{name}");
        assert_eq!(copied.path, path, "{name}");
    }
}

/// With an index: `VaultIndex::link_target`, the shortest target that tells same-named pages in
/// different folders apart — the text every copy-link command writes.
#[test]
fn page_link_target_with_index() {
    let rows: Vec<(&str, &str, &str)> = vec![
        ("unique title", "Zakupy/Spożywcze.md", "Spożywcze"),
        ("the shortest of two Dom", "Dom.md", "Dom"),
        (
            "the other Dom by its folder",
            "Archiwum/Projekty/Dom.md",
            "Projekty/Dom",
        ),
        ("Żółw twice, deeper", "Zwierzęta/Gady/Żółw.md", "Gady/Żółw"),
        ("Żółw twice, shallower", "Ogród/Żółw.md", "Żółw"),
        ("a daily note", "journals/2026-10-22.md", "2026-10-22"),
        (
            "a daily note named twice",
            "journals/2026-10-23.md",
            "2026-10-23",
        ),
        (
            "a page not written yet",
            "Nowe/Plan wakacji.md",
            "Plan wakacji",
        ),
        ("a new page named like another", "Nowe/Dom.md", "Nowe/Dom"),
    ];
    for (name, path, target) in rows {
        let mut index = VaultIndex::default();
        for p in [
            "Dom.md",
            "Archiwum/Projekty/Dom.md",
            "Zakupy/Spożywcze.md",
            "Zwierzęta/Gady/Żółw.md",
            "Ogród/Żółw.md",
            "journals/2026-10-22.md",
            "journals/2026-10-23.md",
            "Stare/2026-10-23.md",
        ] {
            index.update(p, "- notatka\n");
        }
        let got = page_link_target_in(path, index.config(), Some(&index));
        assert_eq!(got, target, "{name}");
        // The target reaches the page (once it exists) — a daily note keeps its file name, which
        // reads as the date, even when another page has that name too.
        if index.contains(path) && !path.starts_with("journals/") {
            let reached = index.resolve_link(&got, "").map(|p| p.to_string());
            assert_eq!(reached.as_deref(), Some(path), "{name}");
        }
        assert_eq!(
            page_link_target_in(path, index.config(), None),
            paths::page_title(path),
            "{name}"
        );
    }
}

/// A path part of a link (part:, docs/SYNTAX.md §2 "Path parts"): what it opens, as a link pasted
/// anywhere reaches it — a page by its shortest target, a folder by its path for a `path:` filter,
/// a new page as written.
#[test]
fn copied_part_links() {
    // (name, url, text, path, folder)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        ("a page", "part:1:Firma%2FNowa", "[[Firma]]", "Firma.md", ""),
        (
            "a page named like another",
            "part:2:Archiwum%2FFirma%2FX",
            "[[Archiwum/Firma]]",
            "Archiwum/Firma.md",
            "",
        ),
        (
            "a folder",
            "part:2:Klienci%2FFirma%2FAdam",
            "Klienci/Firma/",
            "Klienci/Firma",
            "Klienci/Firma",
        ),
        (
            "a Polish folder",
            "part:1:Zwierz%C4%99ta%2F%C5%BB%C3%B3%C5%82w",
            "Zwierzęta/",
            "Zwierzęta",
            "Zwierzęta",
        ),
        // Not one token of a query: quoted, so that `path:` + the copied text filters that folder.
        (
            "a folder with a space",
            "part:2:Projekty%2FZa%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%2FNowa",
            "\"Projekty/Zażółć gęślą/\"",
            "Projekty/Zażółć gęślą",
            "Projekty/Zażółć gęślą",
        ),
        (
            "a folder with a comma",
            "part:1:Stare%2C%20nowe%2FX",
            "\"Stare, nowe/\"",
            "Stare, nowe",
            "Stare, nowe",
        ),
        (
            "a folder with a quote",
            "part:1:Cytat%20%22A%22%2FX",
            "«Cytat \"A\"/»",
            "Cytat \"A\"",
            "Cytat \"A\"",
        ),
        (
            "a folder with „”",
            "part:1:%E2%80%9EDom%E2%80%9D%2FX",
            "\"„Dom”/\"",
            "„Dom”",
            "„Dom”",
        ),
        ("a new page", "part:1:Nowa%2FStrona", "[[Nowa]]", "", ""),
        (
            "a new deeper page",
            "part:2:Nowa%2FG%C5%82%C4%99boka%2FStrona",
            "[[Nowa/Głęboka]]",
            "",
            "",
        ),
        ("part 0", "part:0:Firma%2FAdam", "", "", ""),
        ("the last part", "part:2:Firma%2FAdam", "", "", ""),
        ("no path", "part:1:Firma", "", "", ""),
        ("no number", "part::Firma%2FAdam", "", "", ""),
    ];
    let mut index = VaultIndex::default();
    for p in [
        "Firma.md",
        "Klienci/Firma/Adam.md",
        "Archiwum/Firma.md",
        "Zwierzęta/Gady/Żółw.md",
        "Projekty/Zażółć gęślą/Notatki.md",
        "Stare, nowe/a.md",
        "Cytat \"A\"/b.md",
        "„Dom”/c.md",
    ] {
        index.update(p, "- notatka\n");
    }
    let resolve = |target: &str, from: &str| {
        index
            .resolve_link(target, from)
            .map(|p| p.to_string())
            .unwrap_or_default()
    };
    let shortest = |p: &str| index.link_target(p, "").unwrap_or_default();
    let part = |target: &str, k: usize, from: &str| index.resolve_link_part(target, k, from);
    for (name, url, text, path, folder) in rows {
        let copied = copied_link(
            url,
            "Notatka.md",
            index.config(),
            Some(&resolve),
            Some(&shortest),
            Some(&part),
        );
        assert_eq!(copied.text, text, "{name}");
        assert_eq!(copied.path, path, "{name}");
        assert_eq!(copied.folder, folder, "{name}");
        if !folder.is_empty() {
            // The copied folder path is one `path:` value: the folder with its trailing '/'.
            let query = parse_query(&format!("path:{}", copied.text)).expect("a query");
            assert_eq!(query.filters.len(), 1, "{name}");
            assert_eq!(query.filters[0].kind, QueryFilterKind::Path, "{name}");
            assert_eq!(
                query.filters[0].values,
                vec![format!("{folder}/")],
                "{name}"
            );
        }
        // Without the part resolver nothing is copied.
        assert_eq!(
            copied_link(
                url,
                "Notatka.md",
                index.config(),
                Some(&resolve),
                Some(&shortest),
                None
            )
            .text,
            "",
            "{name}"
        );
    }
}
