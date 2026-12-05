//! The `transclusions` role (`tst_editor_controller.cpp`: transclusions,
//! transcludedCodeBlocksShowTheirTextOnly, transclusionsOfThisPageAndCycles,
//! transclusionsAreDepthLimited) and the hover preview of links (`tst_editor_linkpreview.cpp`,
//! LinkPreview's model side: `link_preview`).

mod common;
mod embeds_common;

use std::rc::Rc;

use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, HostEvent, ValueMap};
use brulion_app_editor::model::BlockListModel;
use brulion_markdown::{MacroPiece, MacroPieceKind, MacroView};
use embeds_common::*;

#[test]
fn transclusions() {
    let mut f = Fixture::new(
        "- Wstęp ^wst\n- ![[Budżet#Październik]]\n- Zobacz ![[Inna#^inny1]] i !((kont))\n- ![[Brak strony]] ![[Budżet#Grudzień]]\n",
    );
    f.host.set_file(
        "Budżet.md",
        "# Budżet\n\n## Październik\n\n- Czynsz **1800 zł** #opłaty\n\t- [ ] Zapłacić 📅 2026-10-20\n- Jedzenie\n\n## Listopad\n\n- Prezenty\n",
    );
    f.host.set_file(
        "Kontakty.md",
        "- Hydraulik: pan Marek ^kont\n\t- 600 100 200\n",
    );
    f.page.blocks_mut().invalidate_rendering();
    // A section: the blocks under the heading up to the next one of its level.
    assert!(f.model().only_embeds_at(1));
    assert!(f.model().html_at(1).is_empty());
    let t = f.transclusions(1);
    assert_eq!(t.len(), 1);
    let section = &t[0];
    assert_eq!(st(section, "kind"), "heading");
    assert!(bo(section, "found"));
    assert_eq!(st(section, "title"), "Budżet › Październik");
    assert_eq!(st(section, "href"), "page:Bud%C5%BCet#Pa%C5%BAdziernik");
    assert_eq!(st(section, "path"), "Budżet.md");
    let blocks = maps(section, "blocks");
    assert_eq!(blocks.len(), 3);
    assert!(st(&blocks[0], "html").contains("<b>1800 zł</b>"));
    assert_eq!(int(&blocks[0], "depth"), 0);
    assert_eq!(int(&blocks[1], "depth"), 1);
    assert_eq!(st(&blocks[1], "task"), "todo");
    assert_eq!(st(&blocks[1], "path"), "Budżet.md");
    assert_eq!(int(&blocks[1], "line"), 5);
    assert!(!st(&blocks[1], "html").contains("[ ]"));
    assert!(st(&blocks[2], "html").contains("Jedzenie"));
    // A block of a page (with its children) and a vault-wide block embed, next to text.
    assert!(!f.model().only_embeds_at(2));
    assert!(!f.model().html_at(2).is_empty());
    let t = f.transclusions(2);
    assert_eq!(t.len(), 2);
    assert_eq!(st(&t[0], "kind"), "block");
    assert_eq!(st(&t[0], "title"), "Inna");
    assert_eq!(st(&t[0], "href"), "page:Inna#^inny1");
    assert!(st(&maps(&t[0], "blocks")[0], "html").contains("Blok z\u{a0}innej strony"));
    let contact = &t[1];
    assert_eq!(st(contact, "href"), "block:kont");
    assert_eq!(st(contact, "path"), "Kontakty.md");
    assert_eq!(st(contact, "title"), "Kontakty");
    let blocks = maps(contact, "blocks");
    assert_eq!(blocks.len(), 2);
    assert!(st(&blocks[0], "html").contains("pan Marek"));
    assert_eq!(int(&blocks[1], "depth"), 1);
    // Missing page and section.
    let t = f.transclusions(3);
    assert_eq!(t.len(), 2);
    assert!(!bo(&t[0], "found"));
    assert_eq!(st(&t[0], "message"), "missingPage");
    assert_eq!(st(&t[0], "title"), "Brak strony");
    assert_eq!(st(&t[1], "message"), "missingSection");
    // The index changed (another device edited the page): the embed follows.
    f.host
        .set_file("Budżet.md", "## Październik\n\n- Czynsz 1900 zł\n");
    f.page.handle_host_event(&HostEvent::IndexChanged);
    let blocks = maps(&f.transclusions(1)[0], "blocks");
    assert_eq!(blocks.len(), 1);
    assert!(st(&blocks[0], "html").contains("1900"));
}

#[test]
fn transcluded_code_blocks_show_their_text_only() {
    let mut f = Fixture::new("- ![[Inna]]\n");
    f.host.set_file(
        "Inna.md",
        "```js\nlet a = 1 < 2;\n```\n\n~~~\nb\n~~~\n\n```calc\nx = 2\n```\n",
    );
    f.page.blocks_mut().invalidate_rendering();
    let t = f.transclusions(0);
    assert_eq!(t.len(), 1);
    let blocks = maps(&t[0], "blocks");
    assert_eq!(blocks.len(), 3);
    assert_eq!(st(&blocks[0], "view"), "code");
    assert_eq!(st(&blocks[0], "html"), "<pre>let a = 1 &lt; 2;</pre>");
    assert_eq!(st(&blocks[1], "html"), "<pre>b</pre>");
    assert_eq!(st(&blocks[2], "view"), "code");
    assert_eq!(st(&blocks[2], "html"), "<pre>x = 2</pre>");
    // A code block embedded by its id: the code only, without the fences and the id line.
    let mut by_id = Fixture::new("- ![[Inna#^kod123]]\n- ![[Inna#^kod456]]\n");
    by_id.host.set_file(
        "Inna.md",
        "```js\nlet a = 1 < 2;\n```\n^kod123\n\n- ```py\n  b = 2\n  ```\n  ^kod456\n",
    );
    by_id.page.blocks_mut().invalidate_rendering();
    for r in 0..2 {
        let embeds = by_id.transclusions(r);
        assert_eq!(embeds.len(), 1);
        let shown = maps(&embeds[0], "blocks");
        assert_eq!(shown.len(), 1);
        assert_eq!(st(&shown[0], "view"), "code");
        assert_eq!(
            st(&shown[0], "html"),
            if r == 0 {
                "<pre>let a = 1 &lt; 2;</pre>"
            } else {
                "<pre>b = 2</pre>"
            }
        );
    }
}

#[test]
fn transclusions_of_this_page_and_cycles() {
    // ![[#Heading]] shows this page's section as edited (unsaved too); a section embedding itself
    // is shown once, with a note instead of the repetition.
    let mut f = Fixture::with_delay(
        "## Plan\n\n- Krok pierwszy\n- ![[#Plan]]\n\n## Inne\n\n- ![[#Plan]]\n",
        100_000,
    );
    let rows: Vec<usize> = (0..f.count())
        .filter(|&r| f.edit(r) == "![[#Plan]]")
        .collect();
    assert_eq!(rows.len(), 2);
    let (inner, outer) = (rows[0], rows[1]);
    assert!(inner > 0 && outer > inner);
    let blocks = maps(&f.transclusions(outer)[0], "blocks");
    assert_eq!(blocks.len(), 2);
    assert!(st(&blocks[0], "html").contains("Krok pierwszy"));
    assert_eq!(st(&blocks[1], "kind"), "embed");
    assert_eq!(st(&blocks[1], "message"), "cycle");
    assert_eq!(st(&f.transclusions(outer)[0], "href"), "page:#Plan");
    // The embed follows edits of this page right away.
    f.changed_rows();
    f.page.set_edit_text(1, "Krok pierwszy ąę", -1);
    let changed = f.changed_rows();
    let blocks = maps(&f.transclusions(outer)[0], "blocks");
    assert!(st(&blocks[0], "html").contains("Krok pierwszy ąę"));
    assert!(changed.contains(&outer), "{changed:?}");
    // The whole page embedded in itself.
    let s = Fixture::new("- Jedyny blok\n- ![[Strona]]\n");
    let blocks = maps(&s.transclusions(1)[0], "blocks");
    assert_eq!(blocks.len(), 2);
    assert_eq!(st(&blocks[1], "message"), "cycle");
}

#[test]
fn transclusions_are_depth_limited() {
    // A chain of pages embedding the next one: MAX_TRANSCLUSION_DEPTH levels, then a note.
    let mut f = Fixture::new("- ![[P1]]\n");
    for i in 1..=6 {
        f.host.set_file(
            &format!("P{i}.md"),
            &format!("- Poziom {i}\n- ![[P{}]]\n", i + 1),
        );
    }
    f.page.blocks_mut().invalidate_rendering();
    let blocks = maps(&f.transclusions(0)[0], "blocks");
    let levels = blocks.iter().filter(|m| st(m, "kind") == "block").count();
    let note = blocks
        .iter()
        .map(|m| st(m, "message"))
        .rfind(|m| !m.is_empty())
        .unwrap_or_default();
    assert_eq!(levels, BlockListModel::MAX_TRANSCLUSION_DEPTH);
    assert_eq!(note, "depth");
    // Big pages: at most MAX_TRANSCLUSION_BLOCKS blocks, the rest counted.
    let big: String = (0..100).map(|i| format!("- Wiersz {i}\n")).collect();
    f.host.set_file("Duża.md", &big);
    f.page.set_edit_text(0, "![[Duża]]", -1);
    let t = &f.transclusions(0)[0];
    assert_eq!(
        maps(t, "blocks").len(),
        BlockListModel::MAX_TRANSCLUSION_BLOCKS
    );
    assert_eq!(
        int(t, "more") as usize,
        100 - BlockListModel::MAX_TRANSCLUSION_BLOCKS
    );
}

fn record(text: &str) -> MacroView {
    MacroView {
        pieces: vec![MacroPiece {
            kind: MacroPieceKind::Text,
            text: text.into(),
            ..MacroPiece::default()
        }],
        ..MacroView::default()
    }
}

#[test]
fn transclusions_follow_macros_and_the_index() {
    // (Rust: what the C++'s followMacros / followIndex do with a row's transclusions, with no
    // C++ test of their own.) A transcluded macro shows its new value; the same value, or a row
    // whose embeds show none, renders nothing.
    let mut f = Fixture::new(
        "- ![[Inna]]
- ![[Kontakty]]
- zwykły
",
    );
    f.host.set_file(
        "Inna.md",
        "- Rekord: {{ext:silownia/rekord Przysiad}}
",
    );
    f.host.set_file(
        "Kontakty.md",
        "- Hydraulik ^kont
",
    );
    f.host.set_macros_on(true);
    f.host
        .set_macro_view("silownia/rekord Przysiad", record("120 kg"));
    f.page.blocks_mut().invalidate_rendering();
    let html = |f: &Fixture| st(&maps(&f.transclusions(0)[0], "blocks")[0], "html");
    assert!(html(&f).contains("120 kg"), "{}", html(&f));
    assert_eq!(f.transclusions(1).len(), 1);
    f.changed_rows();
    f.page.handle_host_event(&HostEvent::MacrosChanged);
    assert!(f.changed_rows().is_empty());
    f.host
        .set_macro_view("silownia/rekord Przysiad", record("125 kg"));
    f.page.handle_host_event(&HostEvent::MacrosChanged);
    assert_eq!(f.changed_rows(), vec![0]);
    assert!(html(&f).contains("125 kg"));
    // The index: only the row whose embed read the changed note.
    f.host.set_file(
        "Kontakty.md",
        "- Elektryk ^kont
",
    );
    f.page.handle_host_event(&HostEvent::IndexChanged);
    assert_eq!(f.changed_rows(), vec![1]);
    assert!(st(&maps(&f.transclusions(1)[0], "blocks")[0], "html").contains("Elektryk"));
    // A vault-wide block reference found through the host: its text changed elsewhere.
    let mut b = Fixture::new(
        "- !((kont))
- zwykły
",
    );
    b.host.set_file(
        "Kontakty.md",
        "- Hydraulik ^kont
",
    );
    b.page.blocks_mut().invalidate_rendering();
    assert!(st(&maps(&b.transclusions(0)[0], "blocks")[0], "html").contains("Hydraulik"));
    b.changed_rows();
    b.host.set_file(
        "Kontakty.md",
        "- Ślusarz ^kont
",
    );
    b.page.handle_host_event(&HostEvent::IndexChanged);
    assert_eq!(b.changed_rows(), vec![0]);
    assert!(st(&maps(&b.transclusions(0)[0], "blocks")[0], "html").contains("Ślusarz"));
}

// --- tst_editor_linkpreview.cpp: LinkPreview's model side ----------------------------------------

const BUDGET: &str = "# Budżet\n\n## Październik\n\n- Czynsz **1800 zł** #opłaty\n\t- [ ] Zapłacić 📅 2026-10-20\n- Jedzenie\n\n## Listopad\n\n- Prezenty\n";

fn populate(host: &FakeEditorHost) {
    host.set_file("Budżet.md", BUDGET);
    host.set_file(
        "Kontakty.md",
        "- Hydraulik: pan Marek ^kont\n\t- 600 100 200\n- Elektryk\n",
    );
    host.set_file(
        "Notatka.md",
        "- Wstęp [[#Plan]]\n- # Plan\n\t- Zażółć gęślą jaźń\n",
    );
    host.set_file("Pusta.md", "");
    host.set_file("Zażółć gęślą jaźń.md", "Źdźbło łąki — ćma, żółw.\n");
    host.set_file(
        "Html.md",
        "<script>alert(1)</script>\n\n- <b onclick=\"x()\">pogrubione</b> &amp; <img src=x>\n",
    );
}

/// `LinkPreview::isPreviewable`.
fn previewable(url: &str) -> bool {
    (url.starts_with("page:") && url.len() > 5) || (url.starts_with("block:") && url.len() > 6)
}

/// What `LinkPreview::preview()` shows: a model on the host, no page of its own, read anew.
fn preview_of(host: &Rc<FakeEditorHost>, href: &str, from: &str) -> ValueMap {
    let mut model = BlockListModel::new();
    model.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    if !previewable(href) {
        return ValueMap::new();
    }
    model.invalidate_rendering();
    model.link_preview(href, from)
}

fn all_html(preview: &ValueMap) -> String {
    maps(preview, "blocks")
        .iter()
        .map(|b| st(b, "html") + "\n")
        .collect()
}

fn populated() -> Rc<FakeEditorHost> {
    let host = Rc::new(FakeEditorHost::new());
    populate(&host);
    host
}

#[test]
fn previews() {
    #[allow(clippy::type_complexity)]
    let rows: &[(&str, &str, &str, &str, &str, bool, &str, usize, &str, &str)] = &[
        (
            "page without its title heading",
            "page:Bud%C5%BCet",
            "Notatka.md",
            "page",
            "Budżet",
            true,
            "",
            6,
            "<b>1800 zł</b>",
            ">Budżet<",
        ),
        (
            "section up to the next heading",
            "page:Bud%C5%BCet#Pa%C5%BAdziernik",
            "Notatka.md",
            "heading",
            "Budżet › Październik",
            true,
            "",
            3,
            "Jedzenie",
            "Prezenty",
        ),
        (
            "block of a page with its children",
            "page:Kontakty#^kont",
            "Notatka.md",
            "block",
            "Kontakty",
            true,
            "",
            2,
            "600 100 200",
            "Elektryk",
        ),
        (
            "vault-wide block reference",
            "block:kont",
            "Budżet.md",
            "block",
            "Kontakty",
            true,
            "",
            2,
            "pan Marek",
            "Elektryk",
        ),
        (
            "section of the note itself",
            "page:#Plan",
            "Notatka.md",
            "heading",
            "Notatka › Plan",
            true,
            "",
            1,
            "Zażółć gęślą jaźń",
            "Wstęp",
        ),
        (
            "polish page name",
            "page:Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%20ja%C5%BA%C5%84",
            "Notatka.md",
            "page",
            "Zażółć gęślą jaźń",
            true,
            "",
            1,
            "Źdźbło łąki",
            "",
        ),
        (
            "page not written yet",
            "page:Nowy%20pomys%C5%82",
            "Notatka.md",
            "page",
            "Nowy pomysł",
            false,
            "missingPage",
            0,
            "",
            "",
        ),
        (
            "missing section",
            "page:Bud%C5%BCet#Grudzie%C5%84",
            "Notatka.md",
            "heading",
            "Budżet › Grudzień",
            false,
            "missingSection",
            0,
            "",
            "",
        ),
        (
            "missing block of a page",
            "page:Kontakty#^brak",
            "Notatka.md",
            "block",
            "Kontakty",
            false,
            "missingBlock",
            0,
            "",
            "",
        ),
        (
            "unknown block reference",
            "block:nieznany",
            "Notatka.md",
            "block",
            "((nieznany))",
            false,
            "missingBlock",
            0,
            "",
            "",
        ),
        (
            "empty page",
            "page:Pusta",
            "Notatka.md",
            "page",
            "Pusta",
            true,
            "empty",
            0,
            "",
            "",
        ),
        (
            "a note's own HTML stays text",
            "page:Html",
            "Notatka.md",
            "page",
            "Html",
            true,
            "",
            2,
            "&lt;script&gt;",
            "<script",
        ),
    ];
    let host = populated();
    for &(name, href, from, kind, title, found, message, blocks, contains, absent) in rows {
        let p = preview_of(&host, href, from);
        assert!(!p.is_empty(), "{name}");
        assert_eq!(st(&p, "kind"), kind, "{name}");
        assert_eq!(st(&p, "title"), title, "{name}");
        assert_eq!(bo(&p, "found"), found, "{name}");
        assert_eq!(st(&p, "message"), message, "{name}");
        assert_eq!(maps(&p, "blocks").len(), blocks, "{name}");
        let html = all_html(&p);
        if !contains.is_empty() {
            assert!(html.contains(contains), "{name}: {html}");
        }
        if !absent.is_empty() {
            assert!(!html.contains(absent), "{name}: {html}");
        }
        // Never an onclick or another attribute a note wrote: the renderer's own markup only.
        assert!(!html.to_lowercase().contains("<b onclick"), "{name}");
        assert!(!html.to_lowercase().contains("<img"), "{name}");
    }
}

#[test]
fn blocks_carry_where_they_are() {
    let host = populated();
    let blocks = maps(
        &preview_of(&host, "page:Bud%C5%BCet#Pa%C5%BAdziernik", "Notatka.md"),
        "blocks",
    );
    assert_eq!(blocks.len(), 3);
    // Their file and line (a link inside resolves from there), depth and task status.
    assert_eq!(st(&blocks[1], "path"), "Budżet.md");
    assert_eq!(int(&blocks[1], "line"), 5);
    assert_eq!(int(&blocks[1], "depth"), 1);
    assert_eq!(st(&blocks[1], "task"), "todo");
    // The task's marker is the checkbox the view draws, its date a chip.
    assert!(!st(&blocks[1], "html").contains("[ ]"));
    assert!(st(&blocks[1], "html").contains("background-color:"));
}

#[test]
fn no_preview() {
    let rows = [
        "tag:op%C5%82aty",
        "ext:https://example.org/strona",
        "task:toggle",
        "reminder:3-20",
        "prio:4-6",
        "part:0:Firma%2FAdam",
        "page:zdj%C4%99cie.png",
        "page:wyk%C5%82ad.pdf#page=3",
        "page:",
        "page:#",
        "page:#^",
        "block:%20",
        "\u{0}page:x",
    ];
    let host = populated();
    host.set_file("wykład.pdf", "%PDF-1.4");
    for href in rows {
        assert!(preview_of(&host, href, "Notatka.md").is_empty(), "{href:?}");
        // (The model's own answer, also without LinkPreview's check of the scheme.)
        let mut model = BlockListModel::new();
        model.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        assert!(
            model.link_preview(href, "Notatka.md").is_empty(),
            "{href:?}"
        );
    }
}

#[test]
fn previewable_links() {
    let rows = [
        ("page:Bud%C5%BCet", true),
        ("page:Bud%C5%BCet#Pa%C5%BAdziernik", true),
        ("page:#Plan", true),
        ("block:kont", true),
        ("tag:op%C5%82aty", false),
        ("ext:https://example.org", false),
        ("task:toggle", false),
        ("date:3-14", false),
        ("day:0-12", false),
        ("part:0:Firma%2FAdam", false),
        ("", false),
        ("page:", false),
        ("block:", false),
        ("Budżet", false),
    ];
    let host = populated();
    for (url, expected) in rows {
        assert_eq!(
            !preview_of(&host, url, "Notatka.md").is_empty(),
            expected,
            "{url}"
        );
    }
}

/// A host that tells drawings apart (the shell's Workspace reads the file's start).
struct DrawingHost(FakeEditorHost);

impl EditorHost for DrawingHost {
    fn read(&self, path: &str) -> Option<String> {
        self.0.read(path)
    }
    fn write(&self, path: &str, content: &str) -> bool {
        self.0.write(path, content)
    }
    fn suggest_pages(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Vec<brulion_app_editor::host::PageSuggestion> {
        self.0.suggest_pages(prefix, limit)
    }
    fn suggest_blocks(
        &self,
        text: &str,
        limit: usize,
    ) -> Vec<brulion_app_editor::host::BlockSuggestion> {
        self.0.suggest_blocks(text, limit)
    }
    fn suggest_tags(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Vec<brulion_app_editor::host::TagSuggestion> {
        self.0.suggest_tags(prefix, limit)
    }
    fn resolve_link(&self, target: &str, from_path: &str) -> String {
        self.0.resolve_link(target, from_path)
    }
    fn block_text(&self, block_id: &str) -> String {
        self.0.block_text(block_id)
    }
    fn ensure_block_id(&self, path: &str, line: usize) -> String {
        self.0.ensure_block_id(path, line)
    }
    fn templates(&self) -> Vec<brulion_app_editor::host::TemplateInfo> {
        self.0.templates()
    }
    fn asset_url(&self, path: &str) -> String {
        self.0.asset_url(path)
    }
    fn save_attachment(&self, file_name: &str, data: &[u8]) -> String {
        self.0.save_attachment(file_name, data)
    }
    fn now(&self) -> jiff::civil::DateTime {
        self.0.now()
    }
    fn vault_config(&self) -> ValueMap {
        self.0.vault_config()
    }
    fn navigate(&self, route: &ValueMap, new_pane: bool) {
        self.0.navigate(route, new_pane)
    }
    fn open_url(&self, url: &str) {
        self.0.open_url(url)
    }
    fn is_drawing(&self, path: &str) -> bool {
        path.ends_with(".excalidraw.md")
    }
}

#[test]
fn drawing_page_has_no_preview() {
    let host = DrawingHost(FakeEditorHost::new());
    populate(&host.0);
    host.0.set_file(
        "Plan mieszkania.excalidraw.md",
        "---\nexcalidraw-plugin: parsed\n---\n# Excalidraw Data\n",
    );
    let mut model = BlockListModel::new();
    model.set_host(Some(Rc::new(host) as Rc<dyn EditorHost>));
    assert!(
        model
            .link_preview("page:Plan%20mieszkania.excalidraw", "Notatka.md")
            .is_empty()
    );
    assert!(!model.link_preview("page:Kontakty", "Notatka.md").is_empty()); // (a note still has one)
}

#[test]
fn malformed_percent_encoding_is_harmless() {
    let host = populated();
    // A broken escape is taken as it is: a page with that name does not exist yet.
    let p = preview_of(&host, "page:Bud%ZZet", "Notatka.md");
    assert!(!p.is_empty());
    assert!(!bo(&p, "found"));
    assert_eq!(st(&p, "message"), "missingPage");
}

#[test]
fn no_host_no_preview() {
    let model = BlockListModel::new();
    let p = model.link_preview("page:Bud%C5%BCet", "");
    // (LinkPreview asks nothing without a host; the model alone finds no page.)
    assert!(!bo(&p, "found"));
}

#[test]
fn refresh_reads_the_note_again() {
    let host = populated();
    assert!(all_html(&preview_of(&host, "page:Kontakty", "")).contains("Elektryk"));
    host.set_file("Kontakty.md", "- Ślusarz\n");
    let html = all_html(&preview_of(&host, "page:Kontakty", ""));
    assert!(html.contains("Ślusarz"));
    assert!(!html.contains("Elektryk"));
}

#[test]
fn palette_colours_the_text() {
    let host = populated();
    let mut model = BlockListModel::new();
    model.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    let html = all_html(&model.link_preview("page:Bud%C5%BCet#Pa%C5%BAdziernik", ""));
    assert!(!html.contains("#123456"));
    let mut palette = ValueMap::new();
    palette.insert(
        "tagFg".into(),
        brulion_markdown::Value::String("#123456".into()),
    );
    palette.insert(
        "tagBg".into(),
        brulion_markdown::Value::String("#abcdef".into()),
    );
    palette.insert(
        "link".into(),
        brulion_markdown::Value::String("no colour".into()),
    );
    model.set_palette(brulion_app_editor::model::renderer_palette(&palette));
    let html = all_html(&model.link_preview("page:Bud%C5%BCet#Pa%C5%BAdziernik", ""));
    assert!(html.contains("#123456"), "{html}");
    assert!(html.contains("#abcdef"), "{html}");
}

#[test]
fn big_pages_are_cut() {
    let host = Rc::new(FakeEditorHost::new());
    let big: String = (0..200)
        .map(|i| format!("- Wiersz {i} — źdźbło\n"))
        .collect();
    host.set_file("Duża.md", &big);
    let p = preview_of(&host, "page:Du%C5%BCa", "Notatka.md");
    assert!(bo(&p, "found"));
    assert!(maps(&p, "blocks").len() < 200);
    assert_eq!(maps(&p, "blocks").len() + int(&p, "more") as usize, 200);
}

#[test]
fn text_preview_renders_markdown_of_no_file() {
    let host = populated();
    let mut model = BlockListModel::new();
    model.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    let p = model.text_preview(
        "- Karta z [[Budżet]]\n\t- ![[Kontakty#^kont]]\n",
        "Notatka.md",
    );
    assert!(bo(&p, "found"));
    assert_eq!(st(&p, "message"), "");
    let blocks = maps(&p, "blocks");
    assert_eq!(st(&blocks[0], "kind"), "block");
    assert_eq!(st(&blocks[0], "path"), "Notatka.md");
    assert!(st(&blocks[0], "html").contains("Budżet"));
    assert_eq!(st(&blocks[1], "kind"), "embed");
    assert_eq!(st(&blocks[1], "title"), "Kontakty");
    assert!(st(&blocks[2], "html").contains("pan Marek"));
    let empty = model.text_preview("", "Notatka.md");
    assert_eq!(st(&empty, "message"), "empty");
    assert!(maps(&empty, "blocks").is_empty());
}
