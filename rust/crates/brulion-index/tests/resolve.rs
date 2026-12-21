//! Link resolution (docs/SYNTAX.md §2) and its incremental maintenance in VaultIndex — the rows
//! of `tests/core/index/tst_index_resolve.cpp`.

mod fixture;

use brulion_index::VaultIndex;

fn resolved(index: &VaultIndex, target: &str, from: &str) -> String {
    index
        .resolve_link(target, from)
        .map_or("<none>".to_owned(), |p| p.to_string())
}

fn backlink_sources(index: &VaultIndex, path: &str) -> Vec<String> {
    index
        .backlinks(path)
        .iter()
        .map(|b| b.path.to_string())
        .collect()
}

fn target(index: &VaultIndex, path: &str, i: usize) -> Option<String> {
    index.outgoing_links(path)[i]
        .target
        .as_ref()
        .map(|t| t.to_string())
}

fn strings(list: &[std::sync::Arc<str>]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn fixture_targets() {
    let none = "<none>";
    let rows: &[(&str, &str, &str, &str)] = &[
        // 1) exact path, with or without .md, case-insensitive
        ("exact path", "Projekty/Dom", "", "Projekty/Dom.md"),
        (
            "exact path with .md",
            "Projekty/Dom.md",
            "",
            "Projekty/Dom.md",
        ),
        (
            "exact path, other case",
            "projekty/DOM",
            "",
            "Projekty/Dom.md",
        ),
        ("root anchored", "/Zakupy", "Projekty/Dom.md", "Zakupy.md"),
        (
            "attachment path",
            "assets/salon.png",
            "",
            "assets/salon.png",
        ),
        (
            "attachment path, case",
            "ASSETS/Salon.PNG",
            "",
            "assets/salon.png",
        ),
        // 2) relative to the linking file's folder
        (
            "explicit relative",
            "../Zakupy.md",
            "Projekty/Budżet.md",
            "Zakupy.md",
        ),
        (
            "dot relative",
            "./Budżet",
            "Projekty/Dom.md",
            "Projekty/Budżet.md",
        ),
        (
            "bare name in source folder",
            "Dom",
            "Archiwum/Stare/Inna.md",
            "Archiwum/Stare/Dom.md",
        ),
        (
            "relative subpath",
            "Stare/Dom",
            "Archiwum/Notatka.md",
            "Archiwum/Stare/Dom.md",
        ),
        // 3) base name: shortest path, then alphabetical
        ("unique base name", "Budżet", "", "Projekty/Budżet.md"),
        ("duplicate name -> shortest", "Dom", "", "Projekty/Dom.md"),
        (
            "duplicate name, lower case",
            "dom",
            "Notatki.md",
            "Projekty/Dom.md",
        ),
        (
            "base name with .md",
            "Jan Kowalski.md",
            "",
            "Ludzie/Jan Kowalski.md",
        ),
        ("path suffix", "Stare/Dom", "", "Archiwum/Stare/Dom.md"),
        (
            "attachment by name",
            "salon.png",
            "Projekty/Dom.md",
            "assets/salon.png",
        ),
        ("attachment at root", "plan.pdf", "", "plan.pdf"),
        // 4) aliases (frontmatter and Logseq alias::)
        ("frontmatter alias", "Remont", "", "Projekty/Dom.md"),
        ("multi-word alias, case", "dom jana", "", "Projekty/Dom.md"),
        ("logseq alias", "Janek", "", "Ludzie/Jan Kowalski.md"),
        // fragments and decoration are ignored
        (
            "block fragment",
            "Projekty/Dom#^plan01",
            "",
            "Projekty/Dom.md",
        ),
        (
            "heading fragment",
            "Budżet#Koszty",
            "",
            "Projekty/Budżet.md",
        ),
        ("display part", "Remont|remoncie", "", "Projekty/Dom.md"),
        ("brackets", "[[Zakupy]]", "", "Zakupy.md"),
        ("surrounding spaces", "  Zakupy  ", "", "Zakupy.md"),
        ("backslashes", "Projekty\\Dom", "", "Projekty/Dom.md"),
        // Unicode: NFD input, Polish letters in other case
        ("nfd target", "Budz\u{0307}et", "", "Projekty/Budżet.md"),
        ("upper-case polish", "BUDŻET", "", "Projekty/Budżet.md"),
        // unresolved
        ("missing page", "Nieistniejąca strona", "", none),
        ("missing attachment", "brak.png", "", none),
        ("empty without source", "", "", none),
        (
            "only a fragment",
            "#^plan01",
            "Projekty/Dom.md",
            "Projekty/Dom.md",
        ),
        ("diacritics matter", "Budzet", "", none),
    ];
    let index = fixture::built();
    for (name, t, from, expected) in rows {
        assert_eq!(resolved(&index, t, from), *expected, "{name}");
    }
}

#[test]
fn exact_path_beats_base_name() {
    let mut index = VaultIndex::default();
    index.update("a/Note.md", "x");
    index.update("Note.md", "x");
    index.update("b/c/Note.md", "x");
    assert_eq!(resolved(&index, "Note", "b/c/Other.md"), "Note.md"); // root first
    assert_eq!(resolved(&index, "c/Note", "b/Other.md"), "b/c/Note.md"); // relative to b/
    assert_eq!(resolved(&index, "a/Note", "b/Other.md"), "a/Note.md"); // exact path
}

#[test]
fn shortest_then_alphabetical() {
    let mut index = VaultIndex::default();
    index.update("zz/Note.md", "x");
    index.update("aa/Note.md", "x");
    index.update("long/path/Note.md", "x");
    assert_eq!(resolved(&index, "Note", ""), "aa/Note.md");
    index.remove("aa/Note.md");
    assert_eq!(resolved(&index, "Note", ""), "zz/Note.md");
}

#[test]
fn attachments_versus_notes() {
    let mut index = VaultIndex::default();
    index.update("img/photo.png", "");
    index.update("notes/photo.png.md", "note named like a file");
    index.update("Dr. Smith.md", "x");
    index.update("files/Dr. Smith", ""); // an attachment without a real extension
    assert_eq!(resolved(&index, "photo.png", ""), "img/photo.png"); // attachments first
    assert_eq!(resolved(&index, "Dr. Smith", ""), "Dr. Smith.md"); // ". Smith" is no extension
    assert_eq!(resolved(&index, "files/Dr. Smith", ""), "files/Dr. Smith");
    // An exact path (+ .md) at the vault root still wins over everything else.
    index.update("photo.png.md", "root note");
    assert_eq!(resolved(&index, "photo.png", ""), "photo.png.md");
    index.remove("photo.png.md");
    assert!(index.contains("img/photo.png"));
    assert_eq!(
        strings(&index.attachments()),
        ["files/Dr. Smith", "img/photo.png"]
    );
    assert!(index.note("img/photo.png").is_none());
}

#[test]
fn exact_spelling_wins_among_case_variants() {
    let mut index = VaultIndex::default();
    index.update("A.md", "x");
    index.update("a.md", "y");
    index.update("x/Ż.md", "x");
    index.update("x/ż.md", "y");
    assert_eq!(resolved(&index, "a", ""), "a.md");
    assert_eq!(resolved(&index, "A", ""), "A.md");
    assert_eq!(resolved(&index, "a.md", ""), "a.md");
    assert_eq!(resolved(&index, "ż", "x/N.md"), "x/ż.md");
    assert_eq!(resolved(&index, "Ż", "x/N.md"), "x/Ż.md");
    assert_eq!(resolved(&index, "x/ż", ""), "x/ż.md");
    // Another case: shortest, then code units.
    assert_eq!(resolved(&index, "Ż", ""), "x/Ż.md");
    index.update("N.md", "[[a]] [[A]]");
    assert_eq!(target(&index, "N.md", 0).as_deref(), Some("a.md"));
    assert_eq!(target(&index, "N.md", 1).as_deref(), Some("A.md"));
}

#[test]
fn notes_before_extensionless_attachments() {
    let mut index = VaultIndex::default();
    index.update("files/Dom", "");
    index.update("files/Dom.md", "x");
    assert_eq!(resolved(&index, "files/Dom", ""), "files/Dom.md");
    assert_eq!(resolved(&index, "Dom", "files/N.md"), "files/Dom.md");
    index.remove("files/Dom.md");
    assert_eq!(resolved(&index, "files/Dom", ""), "files/Dom");
}

#[test]
fn dotted_page_names() {
    let mut index = VaultIndex::default();
    index.update(
        "A.md",
        "[[Spotkanie 14.10.2026]] [[v1.2]] [[zdjęcie.png]] [[Dr. Who]]",
    );
    let mut names: Vec<String> = index
        .missing_pages()
        .iter()
        .map(|m| m.name.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["Dr. Who", "Spotkanie 14.10.2026", "v1.2"]);
    let g = index.graph(false, true);
    assert_eq!(g.nodes.len(), 4); // A + three missing pages, no node for the image
    index.update("Spotkania/Spotkanie 14.10.2026.md", "x");
    index.update("v1.2.md", "x");
    assert_eq!(
        target(&index, "A.md", 0).as_deref(),
        Some("Spotkania/Spotkanie 14.10.2026.md")
    );
    assert_eq!(target(&index, "A.md", 1).as_deref(), Some("v1.2.md"));
    assert_eq!(index.missing_pages().len(), 1);
}

#[test]
fn percent_encoded_markdown_targets() {
    let mut index = VaultIndex::default();
    index.update("Języki/C#.md", "x");
    index.update("A|B.md", "x");
    index.update("assets/wykres #1.png", "");
    index.update(
        "N.md",
        "[nuty](Języki/C%23.md) [ab](A%7CB.md#Sekcja) ![](assets/wykres%20%231.png) [[C#]] [[Brak%23]]",
    );
    let links = index.outgoing_links("N.md");
    assert_eq!(links.len(), 5);
    assert_eq!(links[0].target.as_deref(), Some("Języki/C#.md"));
    assert_eq!(links[1].target.as_deref(), Some("A|B.md"));
    assert_eq!(links[1].link.heading, "Sekcja");
    assert_eq!(links[2].target.as_deref(), Some("assets/wykres #1.png"));
    assert!(links[3].target.is_none()); // [[C#]] is page "C", heading ""
    assert_eq!(index.backlinks("Języki/C#.md").len(), 1);
    // Incremental: removing and re-adding the target relinks the decoded link.
    index.remove("Języki/C#.md");
    assert!(target(&index, "N.md", 0).is_none());
    index.update("Języki/C#.md", "y");
    assert_eq!(target(&index, "N.md", 0).as_deref(), Some("Języki/C#.md"));
    // An alias with '#' is reached by such a link too.
    index.update("Q.md", "[q](F%23)");
    index.update("Muzyka/Fis.md", "---\naliases: [\"F#\"]\n---\nx");
    assert_eq!(target(&index, "Q.md", 0).as_deref(), Some("Muzyka/Fis.md"));
}

#[test]
fn markdown_extension_variants() {
    let mut index = VaultIndex::default();
    index.update("Old.markdown", "x");
    assert_eq!(resolved(&index, "Old", ""), "Old.markdown");
    assert_eq!(resolved(&index, "old.markdown", ""), "Old.markdown");
}

#[test]
fn nfd_paths_resolve() {
    let mut index = VaultIndex::default();
    let nfd_path = "Notatki/Z\u{0307}o\u{0301}\u{0142}w.md"; // "Żółw" decomposed
    index.update(nfd_path, "x");
    assert_eq!(resolved(&index, "żółw", ""), nfd_path);
    assert_eq!(resolved(&index, "Notatki/Żółw", ""), nfd_path);
}

// ---- incremental maintenance ------------------------------------------------------------------

#[test]
fn link_resolves_when_page_appears() {
    let mut index = VaultIndex::default();
    index.update("A.md", "- see [[Nowa Strona]] and [[nowa strona#Sekcja]]");
    assert_eq!(index.missing_pages().len(), 1);
    assert_eq!(index.missing_pages()[0].name, "Nowa Strona");
    // Before the page exists, its references are the links that will resolve to it.
    assert_eq!(
        backlink_sources(&index, "folder/Nowa Strona.md"),
        ["A.md", "A.md"]
    );

    index.update("folder/Nowa Strona.md", "hello");
    assert_eq!(
        backlink_sources(&index, "folder/Nowa Strona.md"),
        ["A.md", "A.md"]
    );
    assert!(index.missing_pages().is_empty());
    assert_eq!(strings(&index.links_to("folder/Nowa Strona.md")), ["A.md"]);

    index.remove("folder/Nowa Strona.md");
    assert_eq!(
        backlink_sources(&index, "folder/Nowa Strona.md"),
        ["A.md", "A.md"]
    );
    assert!(index.backlinks("folder/Inna.md").is_empty());
    assert_eq!(index.missing_pages().len(), 1);
}

#[test]
fn link_moves_to_better_target() {
    let mut index = VaultIndex::default();
    index.update("src.md", "[[Note]]");
    index.update("deep/er/Note.md", "x");
    assert_eq!(
        target(&index, "src.md", 0).as_deref(),
        Some("deep/er/Note.md")
    );
    index.update("a/Note.md", "x"); // shorter path appears later
    assert_eq!(target(&index, "src.md", 0).as_deref(), Some("a/Note.md"));
    assert_eq!(backlink_sources(&index, "a/Note.md"), ["src.md"]);
    assert!(index.backlinks("deep/er/Note.md").is_empty());
    index.update("Note.md", "x"); // the vault root wins
    assert_eq!(target(&index, "src.md", 0).as_deref(), Some("Note.md"));
}

#[test]
fn alias_changes_relink() {
    let mut index = VaultIndex::default();
    index.update("A.md", "- [[Szef]]");
    index.update("Ludzie/Ania.md", "---\naliases: [Szef]\n---\nAnia");
    assert_eq!(backlink_sources(&index, "Ludzie/Ania.md"), ["A.md"]);
    index.update("Ludzie/Ania.md", "---\naliases: [Szefowa]\n---\nAnia");
    assert!(index.backlinks("Ludzie/Ania.md").is_empty());
    assert_eq!(index.missing_pages()[0].name, "Szef");
    index.update("Ludzie/Ania.md", "alias:: Szef, Szefowa\n\nAnia");
    assert_eq!(backlink_sources(&index, "Ludzie/Ania.md"), ["A.md"]);
    // A real page of that name beats the alias.
    index.update("Szef.md", "x");
    assert_eq!(resolved(&index, "Szef", ""), "Szef.md");
    assert!(index.backlinks("Ludzie/Ania.md").is_empty());
}

#[test]
fn attachment_appears_later() {
    let mut index = VaultIndex::default();
    index.update("Note.md", "![[zdjęcie.JPG]] and ![](assets/zdjęcie.jpg)");
    assert!(index.missing_pages().is_empty()); // missing attachments are not pages
    index.update("assets/zdjęcie.jpg", "");
    let links = index.outgoing_links("Note.md");
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].target.as_deref(), Some("assets/zdjęcie.jpg"));
    assert_eq!(links[1].target.as_deref(), Some("assets/zdjęcie.jpg"));
    assert_eq!(strings(&index.links_to("assets/zdjęcie.jpg")), ["Note.md"]);
    index.remove("assets/zdjęcie.jpg");
    assert!(target(&index, "Note.md", 0).is_none());
    assert!(!index.contains("assets/zdjęcie.jpg"));
}

#[test]
fn rename_keeps_links_by_name() {
    let mut index = VaultIndex::default();
    index.update("A.md", "[[Plan]] ((blk))");
    index.update("Plan.md", "Treść ^blk");
    assert_eq!(backlink_sources(&index, "Plan.md"), ["A.md", "A.md"]);
    let before = index.version();
    index.rename("Plan.md", "Archiwum/Plan.md", "Treść ^blk");
    assert!(index.version() > before);
    assert!(!index.contains("Plan.md"));
    assert_eq!(
        backlink_sources(&index, "Archiwum/Plan.md"),
        ["A.md", "A.md"]
    );
    assert_eq!(&*index.block_by_id("blk").unwrap().path, "Archiwum/Plan.md");
    // A rename to another name leaves the link unresolved.
    index.rename("Archiwum/Plan.md", "Archiwum/Projekt.md", "Treść ^blk");
    assert_eq!(index.missing_pages()[0].name, "Plan");
    assert!(index.links_to("Archiwum/Projekt.md").is_empty());
    // Block references follow the block, wherever it lives.
    assert_eq!(backlink_sources(&index, "Archiwum/Projekt.md"), ["A.md"]);
}

#[test]
fn rename_attachment() {
    let mut index = VaultIndex::default();
    index.update("N.md", "![[a.png]] ![[b.png]]");
    index.update("a.png", "");
    index.rename("a.png", "img/b.png", "");
    let links = index.outgoing_links("N.md");
    assert!(links[0].target.is_none());
    assert_eq!(links[1].target.as_deref(), Some("img/b.png"));
    assert_eq!(strings(&index.attachments()), ["img/b.png"]);
}

#[test]
fn self_links() {
    let mut index = VaultIndex::default();
    index.update("P.md", "Zobacz [[#Sekcja]], [[P]] i [[#^x]]\n\nTekst ^x");
    assert_eq!(resolved(&index, "", "P.md"), "P.md");
    assert!(index.backlinks("P.md").is_empty()); // self excluded
    assert_eq!(strings(&index.links_to("P.md")), ["P.md"]); // [[P]] links by name
    index.update("P.md", "Zobacz [[#Sekcja]]");
    assert!(index.links_to("P.md").is_empty()); // same-page links do not count
}

#[test]
fn external_links_are_not_files() {
    let mut index = VaultIndex::default();
    index.update(
        "N.md",
        "[x](https://example.com/a.md) <mailto:a@b.pl> https://x.pl [d](C:/docs/a.md)",
    );
    let links = index.outgoing_links("N.md");
    assert_eq!(links.len(), 1); // only the Windows path is a (missing) file link
    assert_eq!(links[0].link.target, "C:/docs/a.md");
    assert_eq!(index.missing_pages().len(), 1);
}

#[test]
fn frontmatter_links_count() {
    let mut index = VaultIndex::default();
    index.update("Ania.md", "x");
    index.update("B.md", "---\nrelated: \"[[Ania]]\"\n---\ntext");
    assert_eq!(backlink_sources(&index, "Ania.md"), ["B.md"]);
}

/// A standalone Obsidian Base (`.base`) is not Markdown, so the index knows it by name alongside
/// the attachments: that is what resolves `[[QA-Tablica.base]]` and `![[…base]]` embeds, and what
/// Bases' file queries, relocation and exports read. Telling a database view from a real
/// attachment is the job of the Attachments and Cleanup views (`paths::is_base_path`), never of
/// the index — dropping `.base` here would break those links.
#[test]
fn base_files_stay_resolvable_by_name() {
    let mut index = VaultIndex::default();
    index.update("Żółć/QA-Tablica.base", "views:\n  - type: table\n");
    index.update("Duże/Projekty.BASE", "views: []\n");
    index.update(
        "Notatka.md",
        "[[QA-Tablica.base]] i ![[Żółć/QA-Tablica.base#Widok]] oraz [[projekty.base]]",
    );
    assert_eq!(
        resolved(&index, "QA-Tablica.base", "Notatka.md"),
        "Żółć/QA-Tablica.base"
    );
    assert_eq!(
        resolved(&index, "Projekty.BASE", "Notatka.md"),
        "Duże/Projekty.BASE"
    );
    assert_eq!(
        backlink_sources(&index, "Żółć/QA-Tablica.base"),
        ["Notatka.md", "Notatka.md"]
    );
    assert_eq!(
        strings(&index.attachments()),
        ["Duże/Projekty.BASE", "Żółć/QA-Tablica.base"]
    );
}
