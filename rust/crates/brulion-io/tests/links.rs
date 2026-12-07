//! Link rewriting (`links_p.h`). The C++ has no test file of its own for it (the importers' and
//! exporters' tests cover it); these tests pin what the importers rely on.

use std::cell::RefCell;

use brulion_io::links::{
    FoundLink, encode_link_path, markdown_fragment, markdown_link, percent_decode, relative_path,
    replace_links, wiki_link,
};
use brulion_markdown::LinkKind;

fn found(content: &str) -> Vec<FoundLink> {
    let seen = RefCell::new(Vec::new());
    let same = replace_links(content, &|link| {
        seen.borrow_mut().push(link.clone());
        None
    });
    assert_eq!(same, content);
    seen.into_inner()
}

#[test]
fn wiki_links_are_replaced_outside_code_only() {
    let content =
        "Zobacz [[Stara]] i `[[Stara]]` oraz ![[Stara#Nagłówek|alias]].\n```\n[[Stara]]\n```\n";
    let out = replace_links(content, &|link| match link.kind {
        LinkKind::Wiki if link.target == "Stara" => {
            Some(wiki_link("Nowa", "", "", &link.display, false))
        }
        LinkKind::Embed => Some(wiki_link(
            "Nowa",
            &link.heading,
            &link.block_id,
            &link.display,
            true,
        )),
        _ => None,
    });
    assert_eq!(
        out,
        "Zobacz [[Nowa]] i `[[Stara]]` oraz ![[Nowa#Nagłówek|alias]].\n```\n[[Stara]]\n```\n"
    );
}

#[test]
fn markdown_links_are_taken_apart() {
    let links = found("[plik](a%20b.md \"tytuł\") ![obraz](img.png) [sieć](https://x.pl/a)\n");
    let markdown: Vec<&FoundLink> = links
        .iter()
        .filter(|l| l.kind == LinkKind::Markdown)
        .collect();
    assert!(markdown.len() >= 3, "{links:?}");
    assert_eq!(markdown[0].display, "plik");
    assert_eq!(markdown[0].destination, "a%20b.md");
    assert_eq!(markdown[0].title, "\"tytuł\"");
    assert!(!markdown[0].image);
    assert!(!markdown[0].has_url_scheme);
    assert_eq!(markdown[1].display, "obraz");
    assert!(markdown[1].image);
    assert_eq!(markdown[1].destination, "img.png");
    assert!(markdown[2].has_url_scheme);
    assert_eq!(markdown[2].destination, "https://x.pl/a");
}

#[test]
fn an_unchanged_note_is_returned_as_it_is() {
    let content = "- [ ] zadanie [[A]]\r\n\r\n> cytat [b](c.md)\r\n";
    assert_eq!(replace_links(content, &|_| None), content);
    assert_eq!(
        replace_links(content, &|link| Some(link.raw.clone())),
        content
    );
}

#[test]
fn builders() {
    assert_eq!(wiki_link("A", "H", "", "x", false), "[[A#H|x]]");
    assert_eq!(wiki_link("A", "", "id", "", true), "![[A#^id]]");
    assert_eq!(wiki_link("A", "H", "id", "", false), "[[A#H]]");
    assert_eq!(markdown_link("l", "a%20b.md", false, ""), "[l](a%20b.md)");
    assert_eq!(
        markdown_link("l", "i.png", true, "\"t\""),
        "![l](i.png \"t\")"
    );
    assert_eq!(markdown_fragment("Zażółć gęślą", ""), "#Zażółć%20gęślą");
    assert_eq!(markdown_fragment("", "id"), "#^id");
    assert_eq!(markdown_fragment("", ""), "");
}

#[test]
fn paths() {
    assert_eq!(
        encode_link_path("a b/(c)#d?e\\f%g.md"),
        "a%20b/%28c%29%23d%3Fe%5Cf%25g.md"
    );
    assert_eq!(encode_link_path("Zażółć/\u{1}x"), "Zażółć/%01x");
    assert_eq!(percent_decode("a%20b%C5%BC%2F"), "a bż/");
    assert_eq!(percent_decode("100%"), "100%");
    assert_eq!(percent_decode("%ZZ%00x"), "%ZZ%00x");
    assert_eq!(percent_decode("%C5"), "%C5"); // not UTF-8: as written
    assert_eq!(relative_path("a/b", "a/c/x.png"), "../c/x.png");
    assert_eq!(relative_path("", "x.png"), "x.png");
    assert_eq!(relative_path("a", "a/x.png"), "x.png");
    assert_eq!(relative_path("a/b/c", "a/x.png"), "../../x.png");
}
