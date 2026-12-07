//! `tst_editor_controller.cpp`'s link tests over the fake host: link menus, path parts, links
//! under the caret, copied links, headings, block ids, following links. What the C++ fake's
//! index answers (shortest link targets, link parts) is given as data where a test needs it.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::controller::links::LinkAction;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{
    BlockSuggestion, EditorHost, PageSuggestion, TagSuggestion, TemplateInfo, ValueMap, map_str,
};
use brulion_markdown::{InlineRenderer, LinkKind, LinkPartTarget, LinkPartTargetKind, Value};
use common::{Fixture, PAGE, clipboard_text, install_clipboard};
use regex::Regex;

/// Pages of the path-part tests: a page beside its folder, a folder without its page.
const PART_FILES: [&str; 3] = [
    "Firma.md",
    "Firma/Adam cośtam.md",
    "Projekty/Zażółć gęślą jaźń.md",
];

fn route_pairs(route: &ValueMap) -> String {
    route
        .iter()
        .map(|(k, v)| format!("{k}={}", v.to_qstring()))
        .collect::<Vec<_>>()
        .join(";")
}

/// A host that delegates to a fake one, for the tests that change what it answers (the C++
/// tests' subclasses of FakeEditorHost).
macro_rules! delegate_to_fake {
    () => {
        fn read(&self, path: &str) -> Option<String> {
            self.inner.read(path)
        }
        fn write(&self, path: &str, content: &str) -> bool {
            self.inner.write(path, content)
        }
        fn write_if_unchanged(
            &self,
            path: &str,
            content: &str,
            expected: &str,
        ) -> brulion_app_editor::host::WriteResult {
            self.inner.write_if_unchanged(path, content, expected)
        }
        fn suggest_pages(&self, prefix: &str, limit: usize) -> Vec<PageSuggestion> {
            self.inner.suggest_pages(prefix, limit)
        }
        fn suggest_blocks(&self, text: &str, limit: usize) -> Vec<BlockSuggestion> {
            self.inner.suggest_blocks(text, limit)
        }
        fn suggest_tags(&self, prefix: &str, limit: usize) -> Vec<TagSuggestion> {
            self.inner.suggest_tags(prefix, limit)
        }
        fn resolve_link(&self, target: &str, from_path: &str) -> String {
            self.inner.resolve_link(target, from_path)
        }
        fn link_target(&self, path: &str, from_path: &str) -> String {
            self.inner.link_target(path, from_path)
        }
        fn block_text(&self, block_id: &str) -> String {
            self.inner.block_text(block_id)
        }
        fn linked_block_text(&self, path: &str, block_id: &str) -> String {
            self.inner.linked_block_text(path, block_id)
        }
        fn ensure_block_id(&self, path: &str, line: usize) -> String {
            self.inner.ensure_block_id(path, line)
        }
        fn templates(&self) -> Vec<TemplateInfo> {
            self.inner.templates()
        }
        fn asset_url(&self, path: &str) -> String {
            self.inner.asset_url(path)
        }
        fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
            self.inner.save_attachment(file_name, data)
        }
        fn now(&self) -> jiff::civil::DateTime {
            self.inner.now()
        }
        fn vault_config(&self) -> ValueMap {
            self.inner.vault_config()
        }
        fn navigate(&self, route: &ValueMap, new_pane: bool) {
            self.inner.navigate(route, new_pane)
        }
        fn open_url(&self, url: &str) {
            self.inner.open_url(url)
        }
    };
}

fn page_on(host: Rc<dyn EditorHost>, path: &str) -> PageController {
    let mut page = PageController::new();
    page.set_host(Some(host));
    page.set_path(path);
    page
}

#[test]
fn link_menu_copy_text() {
    let f = Fixture::new(
        "- Zobacz [[Inna#Drugi blok]], [[Nowa strona]], #[[ważne sprawy]] i #zakupy\n",
    );
    let m = f.page.link_menu("page:Inna#Drugi%20blok", "").unwrap();
    assert_eq!(m.kind, "page");
    assert!(!m.unresolved);
    assert_eq!(m.path.as_deref(), Some("Inna.md"));
    assert_eq!(m.copy_text, "[[Inna#Drugi blok]]");
    let m = f.page.link_menu("page:Nowa%20strona", "").unwrap();
    assert!(m.unresolved);
    assert_eq!(m.copy_text, "[[Nowa strona]]");
    // [[#Heading]] in an item of another page names that page.
    let m = f.page.link_menu("page:#Plan", "Inna.md").unwrap();
    assert_eq!(m.copy_text, "[[Inna#Plan]]");
    let m = f.page.link_menu("tag:wa%C5%BCne%20sprawy", "").unwrap();
    assert_eq!(m.kind, "tag");
    assert_eq!(m.tag.as_deref(), Some("ważne sprawy"));
    assert_eq!(m.copy_text, "#[[ważne sprawy]]");
    assert_eq!(
        f.page.link_menu("tag:zakupy", "").unwrap().copy_text,
        "#zakupy"
    );
    assert_eq!(
        f.page.link_menu("block:abc", "").unwrap().copy_text,
        "((abc))"
    );
    assert_eq!(
        f.page
            .link_menu("ext:https://example.org/a", "")
            .unwrap()
            .copy_text,
        "https://example.org/a"
    );
    assert!(f.page.link_menu("date:1-2", "").is_none());
    assert!(f.page.link_menu("nonsense", "").is_none());
    // The tag view and Tasks are routes through the host.
    let mut route = ValueMap::new();
    route.insert("view".into(), Value::String("tag".into()));
    route.insert("tag".into(), Value::String("zakupy".into()));
    route.insert("overview".into(), Value::Bool(true));
    f.page.navigate(&route, false);
    assert_eq!(
        f.host.last_route().unwrap().0.get("overview"),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        f.text(),
        "- Zobacz [[Inna#Drugi blok]], [[Nowa strona]], #[[ważne sprawy]] i #zakupy\n"
    );
}

// --- path parts of a link (docs/SYNTAX.md §2 "Path parts") ---------------------------------------

#[test]
fn path_parts_render() {
    let f = Fixture::at(
        "- Zapytać się [[Firma/Adam cośtam]] o to\n- [[Projekty/Zażółć gęślą jaźń|Projekt]]\n",
        0,
        PAGE,
        &PART_FILES,
    );
    let html = f.html(0);
    assert!(
        html.contains("href=\"part:1:Firma%2FAdam%20co%C5%9Btam\""),
        "{html}"
    );
    assert!(
        html.contains("href=\"page:Firma%2FAdam%20co%C5%9Btam\""),
        "{html}"
    );
    assert!(html.contains(">Adam cośtam</a>"), "{html}");
    // The raw line is unchanged; a link with a display text stays one.
    assert_eq!(f.edit(0), "Zapytać się [[Firma/Adam cośtam]] o to");
    assert!(!f.html(1).contains("part:"));
}

#[test]
fn path_parts_activate() {
    let rows: &[(&str, &str, bool, &str)] = &[
        (
            "a part",
            "part:1:Firma%2FAdam%20co%C5%9Btam",
            false,
            "from=Notatki/Strona.md;linkPart=1;linkTarget=Firma/Adam cośtam;target=Firma;view=page",
        ),
        (
            "in the side panel",
            "part:1:Firma%2FAdam%20co%C5%9Btam",
            true,
            "from=Notatki/Strona.md;linkPart=1;linkTarget=Firma/Adam cośtam;target=Firma;view=page",
        ),
        (
            "the second of three",
            "part:2:A%2FB%2FC",
            false,
            "from=Notatki/Strona.md;linkPart=2;linkTarget=A/B/C;target=A/B;view=page",
        ),
        (
            "the last part",
            "page:Firma%2FAdam%20co%C5%9Btam",
            false,
            "from=Notatki/Strona.md;path=Firma/Adam cośtam.md;target=Firma/Adam cośtam;view=page",
        ),
        ("part 0", "part:0:Firma%2FAdam", false, ""),
        ("no parent part", "part:2:Firma%2FAdam", false, ""),
        ("no path", "part:1:Firma", false, ""),
        ("no number", "part:x:Firma%2FAdam", false, ""),
    ];
    for &(name, url, new_pane, route) in rows {
        let mut f = Fixture::at(
            "- [[Firma/Adam cośtam]] i [[A/B/C]]\n",
            0,
            PAGE,
            &PART_FILES,
        );
        assert_eq!(
            f.page.activate_link(0, url, new_pane),
            LinkAction::None,
            "{name}"
        );
        if route.is_empty() {
            assert_eq!(f.host.navigation_count(), 0, "{name}");
            continue;
        }
        assert_eq!(f.host.navigation_count(), 1, "{name}");
        let (got, pane) = f.host.last_route().unwrap();
        assert_eq!(pane, new_pane, "{name}");
        assert_eq!(route_pairs(&got), route, "{name}");
    }
}

#[test]
#[allow(clippy::type_complexity)]
fn path_parts_menu() {
    // (The C++ fake's index resolves the parts; here the index's answer is given.)
    let rows: &[(
        &str,
        &str,
        &str,
        LinkPartTarget,
        &str,
        bool,
        &str,
        &str,
        &str,
    )] = &[
        (
            "a page",
            "part:1:Firma%2FAdam%20co%C5%9Btam",
            "Firma/Adam cośtam",
            LinkPartTarget {
                kind: LinkPartTargetKind::Page,
                path: "Firma.md".into(),
                prefix: "Firma".into(),
            },
            "page",
            false,
            "[[Firma]]",
            "Firma.md",
            "",
        ),
        (
            "a folder",
            "part:1:Projekty%2FZa%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%20ja%C5%BA%C5%84",
            "Projekty/Zażółć gęślą jaźń",
            LinkPartTarget {
                kind: LinkPartTargetKind::Folder,
                path: "Projekty".into(),
                prefix: "Projekty".into(),
            },
            "folder",
            false,
            "Projekty/",
            "Projekty",
            "Projekty",
        ),
        (
            "a new page",
            "part:1:Nowa%2FStrona",
            "Nowa/Strona",
            LinkPartTarget {
                kind: LinkPartTargetKind::New,
                path: String::new(),
                prefix: "Nowa".into(),
            },
            "new",
            true,
            "[[Nowa]]",
            "",
            "",
        ),
    ];
    for (name, url, target_written, opens, target, unresolved, copy_text, path, folder) in rows {
        let f = Fixture::at("- strona\n", 0, PAGE, &PART_FILES);
        f.host.set_link_part(target_written, 1, opens.clone());
        let m = f.page.link_menu(url, "").unwrap();
        assert_eq!(m.kind, "page", "{name}");
        assert!(m.part, "{name}");
        assert_eq!(m.target.as_deref(), Some(*target), "{name}");
        assert_eq!(m.unresolved, *unresolved, "{name}");
        assert_eq!(m.copy_text, *copy_text, "{name}");
        assert_eq!(m.path.as_deref(), Some(*path), "{name}");
        assert_eq!(m.folder.as_deref(), Some(*folder), "{name}");
    }
    // A folder whose path is not one token is quoted as a `path:` filter takes it.
    let f = Fixture::at("- strona\n", 0, PAGE, &PART_FILES);
    f.host.set_link_part(
        "Zażółć gęślą/Jaźń",
        1,
        LinkPartTarget {
            kind: LinkPartTargetKind::Folder,
            path: "Zażółć gęślą".into(),
            prefix: "Zażółć gęślą".into(),
        },
    );
    let m = f
        .page
        .link_menu(
            "part:1:Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%2FJa%C5%BA%C5%84",
            "",
        )
        .unwrap();
    assert_eq!(m.copy_text, "\"Zażółć gęślą/\"");
}

#[test]
fn malformed_path_part_menus() {
    let f = Fixture::new("- strona\n");
    for bad in [
        "part:",
        "part:0:A%2FB",
        "part:2:A%2FB",
        "part:1:A",
        "part:01:A%2FB",
    ] {
        assert!(f.page.link_menu(bad, "").is_none(), "{bad}");
    }
}

#[test]
fn link_at_cursor() {
    let task = "- [ ] Zapytać się [[Firma/Adam cośtam]]\n";
    // The caret before the needle's first character (edit text) plus the offset.
    let rows: &[(&str, &str, &str, isize, &str)] = &[
        (
            "on the part",
            task,
            "Firma",
            2,
            "part:1:Firma%2FAdam%20co%C5%9Btam",
        ),
        (
            "right after the part",
            task,
            "/Adam",
            0,
            "part:1:Firma%2FAdam%20co%C5%9Btam",
        ),
        (
            "on the last part",
            task,
            "Adam",
            1,
            "page:Firma%2FAdam%20co%C5%9Btam",
        ),
        (
            "on the brackets",
            task,
            "[[Firma",
            0,
            "page:Firma%2FAdam%20co%C5%9Btam",
        ),
        ("outside", task, "Zapytać", 3, ""),
        ("a heading", "## Plan [[A/B]]\n", "A/", 0, "part:1:A%2FB"),
        ("a quote", "> Cytat [[A/B]]\n", "A/", 1, "part:1:A%2FB"),
        ("a tag", "- #zakupy\n", "zakupy", 0, "tag:zakupy"),
        (
            "a nested tag's parent",
            "- #zakupy/spożywcze\n",
            "zakupy",
            0,
            "tag:zakupy",
        ),
        (
            "a nested tag's last part",
            "- #zakupy/spożywcze\n",
            "spożywcze",
            0,
            "tag:zakupy%2Fspo%C5%BCywcze",
        ),
        ("inline code", "- `[[A/B]]`\n", "A/", 0, ""),
        ("a code block", "```\n[[A/B]]\n```\n", "A/", 0, ""),
    ];
    for &(name, content, needle, offset, url) in rows {
        let f = Fixture::at(content, 0, PAGE, &PART_FILES);
        let edit = f.edit(0);
        let at = edit
            .find(needle)
            .unwrap_or_else(|| panic!("{name}: {edit}")) as isize;
        assert_eq!(f.page.link_at_cursor(0, at + offset), url, "{name}");
        // Out of range: clamped, never a crash.
        f.page.link_at_cursor(0, -5);
        f.page.link_at_cursor(0, edit.len() as isize + 50);
        assert_eq!(f.page.link_at_cursor(7, 0), "", "{name}");
    }
}

#[test]
fn link_in_text() {
    let f = Fixture::at(
        "| a |\n| - |\n| [[Firma/Adam cośtam]] x |\n",
        0,
        PAGE,
        &PART_FILES,
    );
    let cell = "[[Firma/Adam cośtam]] x";
    assert_eq!(
        f.page.link_in_text(0, cell, 3),
        "part:1:Firma%2FAdam%20co%C5%9Btam"
    );
    assert_eq!(
        f.page.link_in_text(0, cell, 10),
        "page:Firma%2FAdam%20co%C5%9Btam"
    );
    assert_eq!(f.page.link_in_text(0, cell, cell.len() as isize), "");
    assert_eq!(f.page.link_in_text(0, "x", 5), "");
    assert_eq!(f.page.link_in_text(-1, "[[A/B]]", 2), "");
    // Inside "ś" (bytes): no link (the C++'s positions are characters).
    let inside = cell.find('ś').unwrap() as isize + 1;
    assert_eq!(f.page.link_in_text(0, cell, inside), "");
}

#[test]
fn path_parts_in_embeds_and_results() {
    // The text of another page (an embed, a query result) splits too. (What its parts open is
    // the index's: VaultIndex::resolveLinkPart, not in the fake.)
    let f = Fixture::new("- strona\n");
    f.host.set_file("Klienci/Notatka.md", "- [[Firma/Adam]]\n");
    f.host.set_file("Klienci/Firma/Adam.md", "- Adam\n");
    let ctx = f
        .page
        .blocks()
        .render_context_for("Klienci/Notatka.md", "- [[Firma/Adam]]\n", 0);
    let html = InlineRenderer::new(ctx).render("[[Firma/Adam]]");
    assert!(html.contains("part:1:Firma%2FAdam"), "{html}");
}

#[test]
fn block_refs() {
    let mut f = Fixture::new("- cel\n- inny\n");
    let id = f.page.ensure_block_ref(0);
    assert_eq!(id.len(), 6);
    assert_eq!(f.text(), format!("- cel ^{id}\n- inny\n"));
    assert_eq!(f.page.ensure_block_ref(0), id); // stable
    assert_eq!(f.page.copy_block_ref(0), id);
    assert_eq!(clipboard_text(), format!("(({id}))"));
    assert_eq!(f.page.journal_link("2026-10-15"), "[[2026-10-15]]");
    assert_eq!(f.page.journal_link("2026-10-15 09:00"), "[[2026-10-15]]");
    assert_eq!(f.page.journal_link("15.10.2026"), "");
}

// --- copying links (docs/SYNTAX.md §2 "Copied links") ------------------------------------------

/// A page with every kind of block: rows 0 frontmatter, 1 "# Wyjazd", 2 a paragraph,
/// 3 "## Plan #praca", 4 a list item, 5 a task, 6 a Logseq heading item, 7 its child,
/// 8 code, 9 a table, 10 a block that has an id.
const LINK_PAGE: &str = "---\ntytuł: Wyjazd\n---\n# Wyjazd\n\nAkapit o wyjeździe\nw dwóch liniach.\n\n## Plan #praca\n\n\
- Kupić bilety\n- [ ] Spakować się 📅 2026-10-20\n- ## Lista rzeczy\n\t- szczoteczka\n\n\
```js\nconst a = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nGotowy blok ^gotowy\n";

#[test]
fn copy_links() {
    let rows: &[(&str, isize, &str, &str, bool)] = &[
        ("paragraph ref", 2, "blockRef", "((ID))", true),
        ("paragraph link", 2, "blockLink", "[[Strona#^ID]]", true),
        ("paragraph embed", 2, "embed", "!((ID))", true),
        ("heading", 3, "heading", "[[Strona#Plan praca]]", false),
        ("heading embed", 3, "embed", "![[Strona#Plan praca]]", false),
        ("heading ref", 3, "blockRef", "((ID))", true),
        ("heading block link", 1, "blockLink", "[[Strona#^ID]]", true),
        ("list item", 4, "blockRef", "((ID))", true),
        ("task", 5, "blockLink", "[[Strona#^ID]]", true),
        (
            "logseq heading",
            6,
            "heading",
            "[[Strona#Lista rzeczy]]",
            false,
        ),
        ("child", 7, "embed", "!((ID))", true),
        ("code", 8, "blockLink", "[[Strona#^ID]]", true),
        ("table", 9, "blockRef", "((ID))", true),
        ("existing id", 10, "blockLink", "[[Strona#^gotowy]]", false),
        ("page", -1, "page", "[[Strona]]", false),
        ("page from a row", 4, "page", "[[Strona]]", false),
    ];
    for &(name, row, kind, pattern, writes_id) in rows {
        let mut f = Fixture::new(LINK_PAGE);
        let before = f.text();
        let could_undo = f.page.can_undo();
        install_clipboard();
        let r = f.page.copy_link(row, kind);
        assert!(r.ok, "{name}: {}", r.reason);
        let id = if row >= 0 {
            f.page.blocks().document().at(row as usize).block_id.clone()
        } else {
            String::new()
        };
        let expected = pattern.replace("ID", &id);
        assert_eq!(r.text, expected, "{name}");
        assert_eq!(clipboard_text(), expected, "{name}");
        if writes_id {
            // Only the id was added — one undo step takes it away again.
            assert_eq!(id.len(), 6, "{name}");
            assert_eq!(f.text().matches(&format!("^{id}")).count(), 1, "{name}");
            let without = Regex::new(&format!(r"\n?[ ]?\^{id}"))
                .unwrap()
                .replace_all(&f.text(), "")
                .into_owned();
            assert_eq!(without, before, "{name}");
            assert!(f.page.can_undo(), "{name}");
            f.page.undo();
            assert_eq!(f.text(), before, "{name}");
            f.page.redo();
            // A second copy gives the same link and writes nothing.
            let with_id = f.text();
            assert_eq!(f.page.copy_link(row, kind).text, expected, "{name}");
            assert_eq!(f.text(), with_id, "{name}");
        } else {
            assert_eq!(f.text(), before, "{name}");
            assert_eq!(f.page.can_undo(), could_undo, "{name}");
        }
        // What was copied reads back as a link to that block / heading.
        let scan = brulion_markdown::extract_inline(&expected, 0, 0);
        assert_eq!(scan.links.len(), 1, "{name}");
        let link = &scan.links[0];
        if !link.heading.is_empty() {
            assert_eq!(f.page.row_of_heading(&link.heading), row, "{name}");
        } else if !link.block_id.is_empty() {
            assert_eq!(f.page.row_of_block_id(&link.block_id), row, "{name}");
        } else if link.kind == LinkKind::BlockRef || link.kind == LinkKind::BlockEmbed {
            assert_eq!(f.page.row_of_block_id(&link.target), row, "{name}");
        }
    }
}

#[test]
fn copy_link_failures() {
    let mut f = Fixture::new(LINK_PAGE);
    let before = f.text();
    let reason = |f: &mut Fixture, row: isize, kind: &str| {
        let r = f.page.copy_link(row, kind);
        if r.ok { "" } else { r.reason }
    };
    assert_eq!(reason(&mut f, -1, "blockRef"), "noRow"); // nothing edited or selected
    assert_eq!(reason(&mut f, 99, "heading"), "noRow");
    assert_eq!(reason(&mut f, 2, "heading"), "notHeading"); // a paragraph has no heading link
    assert_eq!(reason(&mut f, 0, "blockRef"), "noId"); // the frontmatter cannot carry an id
    assert_eq!(reason(&mut f, 2, "nieznany"), "noRow");
    assert_eq!(f.text(), before);
    // The documentation notebook: no new ids (its pages stay as shipped), other links work.
    f.page.set_allow_new_block_ids(false);
    assert_eq!(reason(&mut f, 2, "blockRef"), "readOnly");
    assert_eq!(reason(&mut f, 4, "embed"), "readOnly");
    assert_eq!(reason(&mut f, 3, "heading"), "");
    assert_eq!(reason(&mut f, 10, "blockRef"), ""); // an id the block has
    assert_eq!(reason(&mut f, -1, "page"), "");
    assert_eq!(f.text(), before);
    assert!(!f.page.can_undo());
    f.page.set_allow_new_block_ids(true);
    // Source mode: the blocks are not being edited.
    f.page.set_source_mode(true);
    assert_eq!(reason(&mut f, 2, "blockRef"), "sourceMode");
    assert_eq!(reason(&mut f, -1, "page"), "");
    f.page.set_source_mode(false);
    // No clipboard that takes it: not copied.
    install_clipboard().set_refuses(true);
    let r = f.page.copy_link(-1, "page");
    assert!(!r.ok);
    assert_eq!(r.reason, "noClipboard");
    assert_eq!(r.text, "[[Strona]]");
    // No page.
    let mut empty = PageController::new();
    assert_eq!(empty.copy_link(-1, "page").reason, "noPage");
    assert_eq!(empty.link_target(), "");
}

#[test]
fn copy_link_targets() {
    // The title, or the path when the title leads to another page; a daily note by its name.
    let mut f = Fixture::new("- a\n");
    assert_eq!(f.page.link_target(), "Strona");
    f.host.set_file("Stare/Strona.md", "- stara\n"); // "Strona" now leads there (shorter path)
    assert_eq!(f.page.link_target(), "Notatki/Strona");
    let text = f.page.copy_link(0, "blockLink").text;
    assert_eq!(
        text,
        format!(
            "[[Notatki/Strona#^{}]]",
            f.page.blocks().document().at(0).block_id
        )
    );
    assert_eq!(f.page.copy_link(-1, "page").text, "[[Notatki/Strona]]");
    // Deeper: the shortest folder path that tells the pages apart (VaultIndex::linkTarget, given
    // here as the index's answer).
    f.host
        .set_file("Archiwum/2025/Notatki/Strona.md", "- archiwalna\n");
    f.host
        .set_link_target("Archiwum/2025/Notatki/Strona.md", "2025/Notatki/Strona");
    let mut deep = page_on(f.host.clone(), "Archiwum/2025/Notatki/Strona.md");
    assert_eq!(deep.link_target(), "2025/Notatki/Strona");
    assert_eq!(deep.copy_link(-1, "page").text, "[[2025/Notatki/Strona]]");
    assert_eq!(f.page.link_target(), "Notatki/Strona"); // an exact path: still this page
    // A page not written yet: its title.
    let fresh = page_on(f.host.clone(), "Pomysły/Żółw.md");
    assert_eq!(fresh.link_target(), "Żółw");
    // A daily note, also before it exists.
    let mut day = page_on(f.host.clone(), "journals/2026-10-22.md");
    assert_eq!(day.link_target(), "2026-10-22");
    let row = day.start_new_page("");
    day.set_edit_text(row, "Spotkanie o 9", -1);
    let text = day.copy_link(row, "blockLink").text;
    assert!(
        Regex::new(r"^\[\[2026-10-22#\^[a-z0-9]{6}\]\]$")
            .unwrap()
            .is_match(&text),
        "{text}"
    );
}

#[test]
fn copy_duplicate_headings() {
    let mut f = Fixture::new(
        "# Projekt\n## Plan\n### Zadania\n## Budżet\n### Zadania\n# Archiwum\n## Plan\n# A\n## B\n# A\n## B\n",
    );
    let mut copied = |row: isize, kind: &str| f.page.copy_link(row, kind).text;
    assert_eq!(copied(0, "heading"), "[[Strona#Projekt]]");
    assert_eq!(copied(1, "heading"), "[[Strona#Projekt#Plan]]");
    assert_eq!(copied(2, "heading"), "[[Strona#Plan#Zadania]]");
    assert_eq!(copied(4, "heading"), "[[Strona#Budżet#Zadania]]");
    assert_eq!(copied(6, "heading"), "[[Strona#Archiwum#Plan]]");
    assert_eq!(copied(4, "embed"), "![[Strona#Budżet#Zadania]]");
    assert_eq!(f.page.row_of_heading("Budżet#Zadania"), 4);
    assert_eq!(f.page.row_of_heading("budzet#ZADANIA"), 4);
    assert_eq!(f.page.row_of_heading("Archiwum#Plan"), 6);
    assert_eq!(f.page.row_of_heading("Zadania"), 2);
    assert_eq!(f.page.row_of_heading("Nieznany"), -1);
    assert!(!f.page.can_undo()); // nothing written so far
    // The same path twice: a block link, the id written into the heading.
    let link = f.page.copy_link(10, "heading").text;
    let id = f.page.blocks().document().at(10).block_id.clone();
    assert_eq!(link, format!("[[Strona#^{id}]]"));
    assert!(f.text().ends_with(&format!("# A\n## B ^{id}\n")));
    assert_eq!(
        f.page.copy_link(10, "embed").text,
        format!("![[Strona#^{id}]]")
    );
}

/// `copiedLinksMatchTheCommandLine` without the command line (`notebook::blockLinks` and the real
/// index are not in Rust): its rows whose page part the fake can tell, every row's links checked
/// against the rule `blockLinks` documents.
#[test]
fn copied_links_match_the_command_line() {
    let headings = "# Projekt\n## Plan\n### Zadania\n## Budżet\n### Zadania\n# Archiwum\n## Plan\n# A\n## B\n# A\n## B\n## Zakupy\n- mleko\n## Zakupy\n";
    let rows: &[(&str, &str, &str, &[&str], &str)] = &[
        ("blocks", LINK_PAGE, PAGE, &[], "Strona"),
        ("repeated headings", headings, PAGE, &[], "Strona"),
        (
            "same name in another folder",
            LINK_PAGE,
            PAGE,
            &["Stare/Strona.md"],
            "Notatki/Strona",
        ),
        (
            "a daily note named like a page",
            LINK_PAGE,
            "journals/2026-10-22.md",
            &["Stare/2026-10-22.md"],
            "2026-10-22",
        ),
    ];
    for &(name, content, path, others, target) in rows {
        let mut f = Fixture::at(content, 0, path, others);
        let page = f.page.link_target();
        assert_eq!(page, target, "{name}");
        assert_eq!(
            f.page.copy_link(-1, "page").text,
            format!("[[{page}]]"),
            "{name}"
        );
        for row in 0..f.count() as isize {
            let mut copied = |kind: &str| {
                let r = f.page.link_text(row, kind);
                if r.ok { r.text } else { String::new() }
            };
            let block_ref = copied("blockRef"); // adds the id first, as `block link` does
            let block_link = copied("blockLink");
            let embed = copied("embed");
            let heading = copied("heading");
            if block_ref.is_empty() {
                continue;
            }
            let id = f.page.blocks().document().at(row as usize).block_id.clone();
            assert_eq!(block_ref, format!("(({id}))"), "{name} {row}");
            assert_eq!(block_link, format!("[[{page}#^{id}]]"), "{name} {row}");
            if f.page.is_heading(row) {
                if heading == block_link {
                    assert_eq!(embed, format!("![[{page}#^{id}]]"), "{name} {row}");
                } else {
                    assert!(heading.starts_with(&format!("[[{page}#")), "{name} {row}");
                    assert_eq!(embed, format!("!{heading}"), "{name} {row}");
                }
            } else {
                assert_eq!(embed, format!("!(({id}))"), "{name} {row}");
                assert_eq!(heading, "", "{name} {row}");
            }
        }
    }
}

#[test]
fn heading_sections() {
    let f = Fixture::new(
        "Wstęp\n\n# Zażółć gęślą jaźń\n\nAkapit\n\n- punkt\n\t- głębiej\n## Podsekcja\n\nTekst\n",
    );
    assert_eq!(f.page.heading_row_for(0), -1); // above the first heading
    assert_eq!(f.page.heading_row_for(1), 1);
    assert_eq!(f.page.heading_row_for(3), 1);
    assert_eq!(f.page.heading_row_for(4), 1);
    assert_eq!(f.page.heading_row_for(5), 5);
    assert_eq!(f.page.heading_row_for(6), 5);
    assert_eq!(f.page.heading_row_for(-1), -1);
    assert!(f.page.is_heading(1));
    assert!(!f.page.is_heading(2));
    assert_eq!(f.page.row_of_heading("zazolc gesla jazn"), 1);
    assert_eq!(f.page.row_of_heading("Zażółć gęślą jaźń#Podsekcja"), 5);
}

/// New ids avoid every id of the notebook — also one whose block has no text.
struct RefusingHost {
    inner: FakeEditorHost,
    asked: RefCell<Vec<String>>,
}

impl EditorHost for RefusingHost {
    delegate_to_fake!();
    fn block_id_taken(&self, id: &str) -> bool {
        self.asked.borrow_mut().push(id.to_owned());
        self.asked.borrow().len() < 3
    }
}

#[test]
fn same_host_ids_are_avoided() {
    let host = Rc::new(RefusingHost {
        inner: FakeEditorHost::new(),
        asked: RefCell::new(Vec::new()),
    });
    host.inner.set_file(PAGE, "- nowy blok\n");
    let mut page = page_on(host.clone(), PAGE);
    let id = page.ensure_block_ref(0);
    assert_eq!(host.asked.borrow().len(), 3);
    assert_eq!(&id, host.asked.borrow().last().unwrap());
    let real = FakeEditorHost::new();
    real.set_file("Pusta.md", "- \n  id:: pusty1\n");
    assert!(real.block_text("pusty1").is_empty());
    assert!(real.block_id_taken("pusty1"));
    assert!(!real.block_id_taken("brak"));
}

#[test]
fn same_and_moved_links() {
    // Links to this page scroll here every time; a block moved to another page is opened there; a
    // missing target says so.
    let mut f = Fixture::new(
        "## Plan na wrzesień\n\n- blok ^abc\n- [[Strona#Plan na wrzesień]] [[#^abc]]\n",
    );
    let scrolled_to = |r: LinkAction| {
        if let LinkAction::ScrollTo { row } = r {
            row
        } else {
            -1
        }
    };
    for _twice in 0..2 {
        assert_eq!(
            scrolled_to(
                f.page
                    .activate_link(2, "page:Strona#Plan%20na%20wrzesie%C5%84", false)
            ),
            0
        );
        assert_eq!(
            scrolled_to(f.page.activate_link(2, "page:Strona#%5Eabc", false)),
            1
        );
        assert_eq!(
            scrolled_to(f.page.activate_link(2, "page:#%5Eabc", false)),
            1
        );
        assert_eq!(
            scrolled_to(f.page.activate_link(
                2,
                "page:Notatki%2FStrona#plan%20na%20wrzesien",
                false
            )),
            0
        );
        assert_eq!(
            scrolled_to(
                f.page
                    .activate_link(2, "page:#Plan%20na%20wrzesie%C5%84", false)
            ),
            0
        );
        assert_eq!(
            scrolled_to(f.page.activate_link(
                2,
                "page:Strona#Inna%20sekcja#Plan%20na%20wrzesie%C5%84",
                false
            )),
            0
        );
        assert_eq!(scrolled_to(f.page.activate_link(2, "block:abc", false)), 1);
    }
    assert_eq!(f.host.navigation_count(), 0);
    // Missing here and anywhere: said, not navigated.
    assert_eq!(
        f.page.activate_link(2, "page:Strona#Nieznany", false),
        LinkAction::NotFound {
            kind: "heading",
            name: "Nieznany".into()
        }
    );
    assert_eq!(
        f.page.activate_link(2, "page:Strona#%5Ebrak", false),
        LinkAction::NotFound {
            kind: "block",
            name: "brak".into()
        }
    );
    // A ((reference)): nowhere in the notebook.
    assert_eq!(
        f.page.activate_link(2, "block:brak", false),
        LinkAction::NotFound {
            kind: "ref",
            name: "brak".into()
        }
    );
    assert_eq!(f.host.navigation_count(), 0);
    // The block is on another page now (Inna.md has ^inny1): the shell is asked to open it.
    assert_eq!(
        f.page.activate_link(2, "page:Strona#%5Einny1", false),
        LinkAction::None
    );
    assert_eq!(f.host.navigation_count(), 1);
    let route = f.host.last_route().unwrap().0;
    assert_eq!(map_str(&route, "path"), PAGE);
    assert_eq!(map_str(&route, "blockId"), "inny1");
    // In a new pane (the side panel) even this page is opened by the shell.
    f.page
        .activate_link(2, "page:Strona#Plan%20na%20wrzesie%C5%84", true);
    assert_eq!(f.host.navigation_count(), 2);
    assert_eq!(
        map_str(&f.host.last_route().unwrap().0, "heading"),
        "Plan na wrzesień"
    );
    // Another page's heading: a route with the heading.
    f.page.activate_link(2, "page:Inna#Sekcja", false);
    let route = f.host.last_route().unwrap().0;
    assert_eq!(map_str(&route, "path"), "Inna.md");
    assert_eq!(map_str(&route, "heading"), "Sekcja");
    // … saying where it came from (the page header's "From …"; this page's own routes do not).
    assert_eq!(map_str(&route, "from"), PAGE);
    f.page
        .activate_link(2, "page:Strona#Plan%20na%20wrzesie%C5%84", true);
    assert!(!f.host.last_route().unwrap().0.contains_key("from"));
    // [[Inna#^inny1]] without an alias reads like the block.
    let other = Fixture::new("- [[Inna#^inny1]]\n");
    assert!(
        other.html(0).contains("Inna › Blok z innej strony"),
        "{}",
        other.html(0)
    );
}

/// Right after opening the index is built in the background.
struct LateIndexHost {
    inner: FakeEditorHost,
    finished: Cell<usize>,
}

impl EditorHost for LateIndexHost {
    delegate_to_fake!();
    fn finish_indexing(&self) {
        self.finished.set(self.finished.get() + 1);
    }
    fn block_id_taken(&self, id: &str) -> bool {
        self.finished.get() > 0 && self.inner.block_id_taken(id)
    }
}

#[test]
fn links_wait_for_the_index() {
    // A ((id)) or a moved block of a page not indexed yet must not be said to be missing, nor a
    // new id be taken by one.
    let host = Rc::new(LateIndexHost {
        inner: FakeEditorHost::new(),
        finished: Cell::new(0),
    });
    host.inner
        .set_file(PAGE, "- ((inny1)) [[Strona#^inny1]]\n- nowy blok\n");
    host.inner
        .set_file("Inna.md", "- Blok z innej strony ^inny1\n");
    let mut page = page_on(host.clone(), PAGE);
    assert_eq!(
        page.activate_link(0, "block:inny1", false),
        LinkAction::None
    );
    assert_eq!(host.finished.get(), 1);
    assert_eq!(host.inner.navigation_count(), 1);
    assert_eq!(
        map_str(&host.inner.last_route().unwrap().0, "blockId"),
        "inny1"
    );
    assert_eq!(
        page.activate_link(0, "page:Strona#%5Einny1", false),
        LinkAction::None
    ); // moved: the shell opens it
    assert_eq!(host.inner.navigation_count(), 2);
    // Here: no index needed.
    page.ensure_block_ref(1);
    let before = host.finished.get();
    let id = page.blocks().document().at(1).block_id.clone();
    assert!(matches!(
        page.activate_link(0, &format!("block:{id}"), false),
        LinkAction::ScrollTo { .. }
    ));
    assert_eq!(host.finished.get(), before);
    // A new id: the index is complete before the ids are checked.
    let fresh = Rc::new(LateIndexHost {
        inner: FakeEditorHost::new(),
        finished: Cell::new(0),
    });
    fresh.inner.set_file(PAGE, "- blok\n");
    let mut other = page_on(fresh.clone(), PAGE);
    assert!(!other.ensure_block_ref(0).is_empty());
    assert_eq!(fresh.finished.get(), 1);
}

#[test]
fn block_link_labels() {
    // [[Page#^id]] shows the text of that page's block; a block of this page shows its live text;
    // a block moved away the text where the link now leads.
    let host = Rc::new(FakeEditorHost::new());
    host.set_file(
        PAGE,
        "- Moje podsumowanie ^summary\n- [[Inna#^summary]] i [[#^summary]]\n- ((summary))\n- [[Strona#^przen]]\n",
    );
    host.set_file("Inna.md", "- Podsumowanie innej strony ^summary\n");
    host.set_file("Archiwum.md", "- Blok przeniesiony do archiwum ^przen\n");
    let mut page = page_on(host.clone(), PAGE);
    let html = |page: &PageController, row: usize| page.blocks().html_at(row);
    assert!(
        html(&page, 1).contains("Inna › Podsumowanie innej strony"),
        "{}",
        html(&page, 1)
    );
    assert!(html(&page, 1).contains(">Moje podsumowanie<"));
    assert!(!html(&page, 1).contains("Inna › Moje"));
    assert!(
        html(&page, 3).contains("Strona › Blok przeniesiony do archiwum"),
        "{}",
        html(&page, 3)
    );
    // Editing the block re-renders the links to it (as ((id)) always did).
    page.start_editing(0, -1);
    page.set_edit_text(0, "Nowy tekst ^summary", -1);
    assert!(
        html(&page, 1).contains("Nowy tekst") && !html(&page, 1).contains("Moje podsumowanie"),
        "{}",
        html(&page, 1)
    );
    assert!(html(&page, 1).contains("Inna › Podsumowanie innej strony"));
    assert!(html(&page, 2).contains("Nowy tekst"));
}

#[test]
fn links() {
    let mut f = Fixture::new("- [ ] zadanie ⏰ 2026-10-16 09:00 ^c1\n- [[Inna#^inny1]] ((c1))\n");
    f.page.activate_link(1, "page:Inna#%5Einny1", false);
    assert_eq!(f.host.navigation_count(), 1);
    let route = f.host.last_route().unwrap().0;
    assert_eq!(map_str(&route, "path"), "Inna.md");
    assert_eq!(map_str(&route, "blockId"), "inny1");
    f.page.activate_link(1, "page:Nowa%20strona", false);
    let route = f.host.last_route().unwrap().0;
    assert_eq!(map_str(&route, "path"), "");
    assert_eq!(map_str(&route, "target"), "Nowa strona");
    // A tag goes to the host as a tag route: the host opens the page it names.
    f.page.activate_link(0, "tag:%C5%BC%C3%B3%C5%82w", false);
    let route = f.host.last_route().unwrap().0;
    assert_eq!(map_str(&route, "view"), "tag");
    assert_eq!(map_str(&route, "tag"), "żółw");
    f.page.activate_link(0, "ext:https://example.com/a", false);
    assert_eq!(f.host.opened_urls().len(), 1);
    assert_eq!(
        f.page.activate_link(1, "block:c1", false),
        LinkAction::ScrollTo { row: 0 }
    );
    match f.page.activate_link(0, "reminder:10-30", false) {
        LinkAction::Reminder { from, .. } => assert_eq!(from, 10),
        other => panic!("{other:?}"),
    }
    f.page.activate_link(0, "task:toggle", false);
    assert!(f.text().starts_with("- [x] zadanie"));
    // The rendered reminder chip links to the token's range in the body (UTF-16 units of it).
    let html = f.html(0);
    let k = html.find("reminder:").unwrap();
    let range = &html[k + 9..k + html[k..].find('"').unwrap()];
    let (a, b) = range.split_once('-').unwrap();
    let body = f.body(0);
    let (from, to) = (
        common::byte_at(&body, a.parse().unwrap()),
        common::byte_at(&body, b.parse().unwrap()),
    );
    assert_eq!(&body[from..to], "⏰ 2026-10-16 09:00");
}
