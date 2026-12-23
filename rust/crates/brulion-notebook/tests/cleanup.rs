//! `tst_notebook_cleanup`: what "Clean up" offers — notes and attachments nothing refers to; every
//! kind of reference keeps a file off the list, and what nobody links to on purpose is never on
//! it.

use brulion_index::VaultIndex;
use brulion_notebook::{UnreferencedFile, dialect_config, unreferenced_files};
use brulion_vault::config::VaultConfig;

fn listed(files: &[(&str, &str)], config: &VaultConfig) -> Vec<String> {
    let mut index = VaultIndex::default();
    index.set_config(dialect_config(config));
    for (path, content) in files {
        index.update(path, content);
    }
    unreferenced_files(&index, config)
        .into_iter()
        .map(|f| f.path)
        .collect()
}

fn listed_default(files: &[(&str, &str)]) -> Vec<String> {
    listed(files, &VaultConfig::default())
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn references() {
    let page = "Żółw domowy.md";
    let picture = "assets/Zdjęcie żółwia.png";
    let no_extension = "LICENSE";
    // (name, the text of Inna.md, which is linked itself, the file it may refer to, listed)
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("no reference", "- nic\n", page, true),
        ("plain mention of a page", "- Żółw domowy\n", page, true),
        ("wiki link", "- [[Żółw domowy]]\n", page, false),
        (
            "wiki link, letter case",
            "- [[żółw DOMOWY|on]]\n",
            page,
            false,
        ),
        ("embed", "- ![[Żółw domowy]]\n", page, false),
        (
            "Markdown link",
            "- [on](%C5%BB%C3%B3%C5%82w%20domowy.md)\n",
            page,
            false,
        ),
        ("tag", "- #[[Żółw domowy]]\n", page, false),
        (
            "page tag",
            "---\ntags: [Żółw domowy]\n---\n- a\n",
            page,
            false,
        ),
        (
            "query ref",
            "```query\nref:[[Żółw domowy]]\n```\n",
            page,
            false,
        ),
        (
            "query page",
            "```query\npage:\"Żółw domowy\"\n```\n",
            page,
            false,
        ),
        (
            "query tag",
            "```query\ntag:[[Żółw domowy]]\n```\n",
            page,
            false,
        ),
        (
            "link in frontmatter",
            "---\nrodzic: \"[[Żółw domowy]]\"\n---\n- a\n",
            page,
            false,
        ),
        (
            "link in a property",
            "rodzic:: [[Żółw domowy]]\n\n- a\n",
            page,
            false,
        ),
        ("a link to another page", "- [[Żółw]]\n", page, true),
        ("attachment: no reference", "- nic\n", picture, true),
        (
            "attachment: embed",
            "- ![[Zdjęcie żółwia.png]]\n",
            picture,
            false,
        ),
        (
            "attachment: link",
            "- [[assets/Zdjęcie żółwia.png]]\n",
            picture,
            false,
        ),
        (
            "attachment: Markdown, encoded",
            "- ![](assets/Zdj%C4%99cie%20%C5%BC%C3%B3%C5%82wia.png)\n",
            picture,
            false,
        ),
        (
            "attachment: raw HTML",
            "<img src=\"assets/Zdjęcie żółwia.png\" width=\"100\">\n",
            picture,
            false,
        ),
        (
            "attachment: raw HTML, encoded, other case",
            "<img src='assets/zdj%C4%99cie%20%C5%BC%C3%B3%C5%82wia.PNG'>\n",
            picture,
            false,
        ),
        (
            "attachment: in frontmatter",
            "---\ncover: assets/Zdjęcie żółwia.png\n---\n- a\n",
            picture,
            false,
        ),
        (
            "attachment: name inside a longer word",
            "- MojeZdjęcie żółwia.png\n",
            picture,
            true,
        ),
        (
            "attachment: another extension",
            "- Zdjęcie żółwia.pngx\n",
            picture,
            true,
        ),
        (
            "attachment without an extension: a word is no reference",
            "- LICENSE\n",
            no_extension,
            true,
        ),
        (
            "attachment without an extension: a link",
            "- [[LICENSE]]\n",
            no_extension,
            false,
        ),
    ];
    for (name, linking, file, is_listed) in rows {
        let content = if file.ends_with(".md") {
            "- treść\n"
        } else {
            ""
        };
        let out = listed_default(&[
            ("Strona główna.md", "- [[Inna]]\n"),
            ("Inna.md", linking),
            (file, content),
        ]);
        assert_eq!(out.iter().any(|p| p == file), is_listed, "{name}");
        assert!(!out.iter().any(|p| p == "Inna.md"), "{name}");
    }
}

#[test]
fn own_references_do_not_count() {
    let own =
        "# Żółw\n- [[Żółw]] ![[Żółw]] #Żółw ((abc))\n- blok ^abc\n```query\nref:[[Żółw]]\n```\n";
    assert_eq!(listed_default(&[("Żółw.md", own)]), strings(&["Żółw.md"]));
}

#[test]
fn block_reference() {
    let files = [
        ("Bloki.md", "- blok ^abc123\n"),
        ("Inna.md", "- ((abc123))\n"),
    ];
    assert_eq!(listed_default(&files), strings(&["Inna.md"]));
}

#[test]
fn a_reference_from_an_unreferenced_note_counts() {
    let files = [
        ("A.md", "- [[B]]\n"),
        ("B.md", "- [[C]]\n"),
        ("C.md", "- c\n"),
    ];
    assert_eq!(listed_default(&files), strings(&["A.md"]));
}

#[test]
fn a_reference_from_a_journal_or_template_counts() {
    let files = [
        ("journals/2026-10-14.md", "- [[A]]\n"),
        ("templates/Spotkanie.md", "- ![[logo.png]]\n"),
        ("A.md", "- a\n"),
        ("assets/logo.png", ""),
    ];
    assert!(listed_default(&files).is_empty());
}

#[test]
fn never_listed() {
    let config = VaultConfig {
        templates_folder: "Szablony".into(),
        journal_template: "Inne/dziennik.md".into(),
        ..VaultConfig::default()
    };
    let files = [
        ("journals/2026-10-14.md", "- dziś\n"),
        ("Szablony/Spotkanie.md", "- szablon\n"),
        ("Szablony/logo.png", ""),
        ("Inne/dziennik.md", "- szablon\n"),
        (".sync_abc.db", ""),
        (".ukryte/plik.txt", ""),
        ("Szablony2/Notatka.md", "- nie szablon\n"),
        ("journals/Notatka w dziennikach.md", "- nie dziennik\n"),
    ];
    assert_eq!(
        listed(&files, &config),
        strings(&["Szablony2/Notatka.md", "journals/Notatka w dziennikach.md"])
    );
}

/// A standalone Obsidian Base (`.base`, any letter case) is a database view of the notebook, not
/// an attachment: an unlinked one is never offered for deletion, while the unlinked pictures and
/// PDFs beside it still are.
#[test]
fn base_files_are_never_listed_as_attachments() {
    let files = [
        ("Żółć/QA-Tablica.base", "views:\n  - type: table\n"),
        ("Duże/PROJEKTY.BASE", "views: []\n"),
        ("Żółć/zdjęcie.png", ""),
        ("Dokumenty/umowa.PDF", ""),
    ];
    let all = {
        let mut index = VaultIndex::default();
        for (path, content) in &files {
            index.update(path, content);
        }
        unreferenced_files(&index, &VaultConfig::default())
    };
    assert_eq!(
        all.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        ["Dokumenty/umowa.PDF", "Żółć/zdjęcie.png"]
    );
    assert!(all.iter().all(|f| f.attachment));
}

#[test]
fn non_note_files_are_never_listed_as_orphans_or_attachments() {
    let files = [
        ("Plany/Tablica żółwia.canvas", r#"{"nodes":[],"edges":[]}"#),
        ("Plany/BOARD.CANVAS", r#"{"nodes":[],"edges":[]}"#),
        ("Żółć/QA-Tablica.base", "views:\n  - type: table\n"),
        ("Tajne/Hasła.mdenc", r#"{"version":"3.0"}"#),
        (
            "Rysunki/Szkic.excalidraw",
            r#"{"type":"excalidraw","version":2,"elements":[]}"#,
        ),
        (
            "Rysunki/Schemat.excalidraw.md",
            "---\nexcalidraw-plugin: parsed\n---\n# Drawing\n",
        ),
        (
            "Rysunki/BezRozszerzenia.md",
            "---\nexcalidraw-plugin: parsed\n---\n# Drawing\n",
        ),
        ("Prawdziwa sierota.md", "- odizolowana notatka\n"),
        ("assets/nieużyte.png", ""),
        ("assets/ikona.svg", "<svg><circle r='1'/></svg>"),
    ];
    let mut index = VaultIndex::default();
    for (path, content) in &files {
        index.update(path, content);
    }
    let out = unreferenced_files(&index, &VaultConfig::default());
    let summary: Vec<(&str, bool)> = out
        .iter()
        .map(|f| (f.path.as_str(), f.attachment))
        .collect();
    assert_eq!(
        summary,
        [
            ("Prawdziwa sierota.md", false),
            ("assets/ikona.svg", true),
            ("assets/nieużyte.png", true),
        ]
    );
}

#[test]
fn notes_first_each_sorted_with_what_deleting_would_take() {
    let mut index = VaultIndex::default();
    index.update(
        "B.md",
        "- [ ] do zrobienia\n- [/] w toku\n- [>] odłożone\n- [x] zrobione\n- [-] anulowane\n",
    );
    index.update(
        "A.md",
        "- spotkanie ⏰ 2026-11-05 10:00\n- [x] zrobione ⏰ 2026-11-05 10:00\n",
    );
    index.update("z.png", "");
    index.update("assets/a.pdf", "");
    let file =
        |path: &str, attachment: bool, open_tasks: usize, reminders: usize| UnreferencedFile {
            path: path.into(),
            attachment,
            open_tasks,
            reminders,
        };
    let expected = vec![
        file("A.md", false, 0, 1),
        file("B.md", false, 3, 0),
        file("assets/a.pdf", true, 0, 0),
        file("z.png", true, 0, 0),
    ];
    assert_eq!(
        unreferenced_files(&index, &VaultConfig::default()),
        expected
    );
}

#[test]
fn empty() {
    assert!(listed_default(&[]).is_empty());
}

#[test]
fn malformed_notes() {
    // Dots with nothing around them, an unclosed link and fence, a name at the text's edges.
    let files = [
        ("A.md", "...\n[[\n```query\n.png\n"),
        ("B.md", "x.png"),
        ("x.png", ""),
        ("y.png", ""),
    ];
    assert_eq!(listed_default(&files), strings(&["A.md", "B.md", "y.png"]));
}

#[test]
fn canvas_group_background_is_referenced() {
    let board = r##"{
	"nodes":[
		{"id":"g1","type":"group","x":0,"y":0,"width":400,"height":300,"label":"Plain","background":"assets/tło.png"},
		{"id":"g2","type":"group","x":420,"y":0,"width":400,"height":300,"background":"assets/moje tło.png"},
		{"id":"g3","type":"group","x":840,"y":0,"width":400,"height":300,"background":"a/[Szkic] 1.png"},
		{"id":"g4","type":"group","x":1260,"y":0,"width":400,"height":300,"background":"a/bg#1.png"},
		{"id":"g5","type":"group","x":1680,"y":0,"width":400,"height":300,"background":"a/bg|1.png"},
		{"id":"g6","type":"group","x":2100,"y":0,"width":400,"height":300,"background":"a/bg^1.png"},
		{"id":"g7","type":"group","x":2520,"y":0,"width":400,"height":300,"background":"  assets/trim.png  "},
		{"id":"g8","type":"group","x":2940,"y":0,"width":400,"height":300,"background":"./assets/rel.png"},
		{"id":"g9","type":"group","x":3360,"y":0,"width":400,"height":300,"background":"assets\\win.png"},
		{"id":"g10","type":"group","x":3780,"y":0,"width":400,"height":300,"background":"ASSETS/UPPER.PNG"},
		{"id":"g11","type":"group","x":4200,"y":0,"width":400,"height":300,"background":"bare.png"},
		{"id":"g12","type":"group","x":4620,"y":0,"width":400,"height":300,"background":"assets/z\u0307o\u0301łw.png"}
	],
	"edges":[]
}"##;
    let files = [
        ("Plany/Tło.canvas", board),
        ("assets/tło.png", ""),
        ("assets/moje tło.png", ""),
        ("a/[Szkic] 1.png", ""),
        ("a/bg#1.png", ""),
        ("a/bg|1.png", ""),
        ("a/bg^1.png", ""),
        ("assets/trim.png", ""),
        ("assets/rel.png", ""),
        ("assets/win.png", ""),
        ("assets/upper.png", ""),
        ("assets/bare.png", ""),
        ("assets/żółw.png", ""),
        ("assets/unused.png", ""),
    ];
    assert_eq!(listed_default(&files), strings(&["assets/unused.png"]));
}

#[test]
fn plugin_folder_notes_are_never_listed() {
    let files = [
        ("Plugins/Hello.md", "- wasm or luau extension\n"),
        ("plugins/lower.md", "- lowercase folder\n"),
        ("Plugins/Sub/Nested.md", "- nested\n"),
        ("Plugins/companion.wasm", ""),
        ("Plugins/helper.luau", ""),
        ("Wtyczki/Witaj.md", "- polska wtyczka\n"),
        ("WTYCZKI/Sub/Modul.md", "- zagnieżdżona\n"),
        ("Erweiterungen/Hallo.md", "- deutsches plugin\n"),
        ("Notes/Plugins/Orphan.md", "- not top-level plugin folder\n"),
        ("Plugins.md", "- root note named Plugins\n"),
        ("Plugins2/Orphan.md", "- different folder\n"),
        ("Orphan.md", "- real orphan beside plugins\n"),
        ("assets/unused.png", ""),
    ];
    assert_eq!(
        listed_default(&files),
        strings(&[
            "Notes/Plugins/Orphan.md",
            "Orphan.md",
            "Plugins.md",
            "Plugins2/Orphan.md",
            "assets/unused.png",
        ])
    );
}
