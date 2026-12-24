//! `tst_notebook_pages`: pages and folders — the code the app's Workspace and brulion-cli share:
//! new page paths and pages (letter-case twins, sanitised names, dates as journal pages, the note
//! mode), folders (hidden names refused), renames and moves that keep every link and tag pointing
//! at the same file (the rows of tests/app/shell tst_shell_workspace renameKeepsTargets/movePath,
//! here without the app) with .brulion/config.json following special folders, and deleting to the
//! trash.

mod common;

use brulion_markdown::types::NoteMode;
use brulion_notebook::pages::*;
use brulion_util::paths;
use brulion_vault::{ChangeSource, VaultFs};
use common::Env;

const USER: ChangeSource = ChangeSource::User;

fn problem_string(p: &PathProblem) -> String {
    let kind = match p.kind {
        PathProblemKind::None => "none",
        PathProblemKind::Missing => "missing",
        PathProblemKind::NoName => "noName",
        PathProblemKind::IntoItself => "intoItself",
        PathProblemKind::HiddenPath => "hiddenPath",
        PathProblemKind::HiddenFolder => "hiddenFolder",
        PathProblemKind::NotAFolder => "notAFolder",
        PathProblemKind::FolderExists => "folderExists",
        PathProblemKind::PageExists => "pageExists",
        PathProblemKind::FileExists => "fileExists",
        PathProblemKind::Failed => "failed",
    };
    if p.name.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind}:{}", p.name)
    }
}

#[test]
fn new_page_paths() {
    let rows: Vec<(&str, &str, &str)> = vec![
        ("name", "Dom", "Dom.md"),
        ("with folders", "Projekty/Dom", "Projekty/Dom.md"),
        (
            "folder spelled by the vault",
            "projekty/Nowy",
            "Projekty/Nowy.md",
        ),
        ("sanitised", "Ważne: plan?/Łódź", "Ważne plan/Łódź.md"),
        ("typed with .md", "Notatka.md", "Notatka.md"),
        ("date", "2026-10-20", "journals/2026-10-20.md"),
        ("empty", "  ", ""),
        ("only slashes", "/ / /", ""),
    ];
    for (name, target, path) in rows {
        let env = Env::open(&[("Projekty/Dom.md", "x")]);
        assert_eq!(new_page_path(&env.fixture.vault, target), path, "{name}");
    }
}

#[test]
fn create_pages() {
    let mut env = Env::open(&[("Projekty/Dom.md", "- dom\n")]);
    let v = &mut env.fixture.vault;
    let page = create_page(v, "Projekty/Ogród", Some(""), None, "", USER);
    assert_eq!(page.path, "Projekty/Ogród.md");
    assert!(!page.existing);
    assert!(env.fixture.exists_behind("Projekty/Ogród.md"));
    let v = &mut env.fixture.vault;
    // A letter-case twin is that page: nothing written.
    let twin = create_page(v, "projekty/dom", Some(""), None, "", USER);
    assert_eq!(twin.path, "Projekty/Dom.md");
    assert!(twin.existing);
    assert_eq!(twin.wanted, "projekty/dom.md"); // as asked for
    assert_eq!(env.fixture.read_raw("Projekty/Dom.md"), b"- dom\n");
    let v = &mut env.fixture.vault;
    // Taken: "… 2".
    assert_eq!(
        create_page(v, "Projekty/Ogród", Some(""), None, "", USER).path,
        "Projekty/Ogród 2.md"
    );
    // Sanitised, with content and a mode that differs from the default (pages: document).
    let plan = create_page(
        v,
        "Ważne: plan?",
        Some(""),
        Some(NoteMode::Outline),
        "- a\n",
        USER,
    );
    assert_eq!(plan.path, "Ważne plan.md");
    assert_eq!(
        v.read_text(&plan.path).unwrap_or_default(),
        "---\nbrulion: outline\n---\n- a\n"
    );
    assert_eq!(
        new_page_text(v, "Nowa.md", Some(NoteMode::Outline), "- a\n"),
        v.read_text(&plan.path).unwrap_or_default()
    );
    assert_eq!(new_page_text(v, "Nowa.md", None, "- a\n"), "- a\n");
    // An empty name.
    let none = create_page(v, " / ", Some(""), None, "", USER);
    assert!(none.path.is_empty());
    assert_eq!(none.problem.kind, PathProblemKind::NoName);
    // Never a page the notebook would not show: in a folder it ignores, also under the other
    // names storage has for one (Windows' short name of .git and .obsidian).
    for (title, folder) in [
        ("logseq/Plan", "logseq"),
        ("node_modules/x", "node_modules"),
        ("GIT~1/Plan", "GIT~1"),
        ("a/OBSIDI~1/Plan", "OBSIDI~1"),
    ] {
        let hidden = create_page(v, title, Some(""), None, "", USER);
        assert!(
            hidden.path.is_empty() && hidden.problem.kind == PathProblemKind::HiddenPath,
            "{title}"
        );
        assert_eq!(hidden.problem.name, folder, "{title}");
        assert_eq!(
            planned_page(v, title, Some("")).problem.kind,
            PathProblemKind::HiddenPath,
            "{title}"
        );
    }
    assert!(!env.fixture.exists_behind("logseq") && !env.fixture.exists_behind("GIT~1"));
    // A hidden name typed is a visible one: the dot goes, as always.
    let v = &mut env.fixture.vault;
    assert_eq!(
        create_page(v, ".git/Plan", Some(""), None, "", USER).path,
        "git/Plan.md"
    );
}

#[test]
fn create_folders() {
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "nested",
            "Projekty/Nowy/Głęboki",
            "Projekty/Nowy/Głęboki",
            "none",
        ),
        ("sanitised", "Plany: 2026?", "Plany 2026", "none"),
        ("spelled by the vault", "projekty/x", "Projekty/x", "none"),
        ("hidden", ".ukryty", "", "hiddenFolder:.ukryty"),
        ("ignored", "a/node_modules", "", "hiddenFolder:node_modules"),
        ("a file", "Plan.md", "", "notAFolder:Plan.md"),
        ("empty", " / . / ..", "", "noName"),
    ];
    for (name, input, path, problem) in rows {
        let mut env = Env::open(&[("Projekty/Dom.md", "x"), ("Plan.md", "x")]);
        let folder = create_folder(&mut env.fixture.vault, input);
        assert_eq!(folder.path, path, "{name}");
        assert_eq!(problem_string(&folder.problem), problem, "{name}");
        if !path.is_empty() {
            let abs = env.fixture.abs(path);
            assert!(
                env.fixture.fs.metadata(&abs).is_some_and(|m| m.is_dir()),
                "{name}"
            );
        }
    }
}

#[test]
fn folder_list_and_info() {
    let mut env = Env::open(&[
        ("Projekty 2/a.md", "x"),
        ("Projekty/Dom.md", "x"),
        ("Projekty/Dom/Kuchnia.md", "x"),
        ("Projekty/plan.png", "png"),
        ("journals/2026-10-14.md", "x"),
        ("Ćwiczenia/x.md", "x"),
        (".git/HEAD", "x"),
    ]);
    let v = &mut env.fixture.vault;
    assert_eq!(
        folder_paths(v),
        vec![
            "Ćwiczenia",
            "journals",
            "Projekty",
            "Projekty/Dom",
            "Projekty 2"
        ]
    );
    let info = folder_info(v, "Projekty");
    assert!(info.exists);
    assert_eq!(info.pages, 2);
    assert_eq!(info.attachments, 1);
    assert_eq!(info.folders, 1);
    assert!(info.specials.is_empty());
    assert_eq!(folder_info(v, "journals").specials[0].special, "journals");
    assert!(!folder_info(v, "Brak").exists);
}

/// What a row of `rename_keeps_targets` does.
enum Action {
    Page(&'static str, &'static str),
    Folder(&'static str, &'static str),
    Title(&'static str, &'static str),
    Move(&'static str, &'static str),
}

struct Row {
    name: &'static str,
    files: Vec<(&'static str, &'static str)>,
    action: Action,
    new_path: &'static str,
    expected: Vec<(&'static str, &'static str)>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            name: "rename next to a root page of that name",
            files: vec![
                ("Ogród.md", "x"),
                ("Projekty/Dom.md", "x"),
                (
                    "Notatka.md",
                    "[[Dom]] [[Dom#Kuchnia|kuchnia]] ![[Dom#^abc1]] [[Ogród]] #dom",
                ),
            ],
            action: Action::Page("Projekty/Dom.md", "Ogród"),
            new_path: "Projekty/Ogród.md",
            expected: vec![(
                "Notatka.md",
                "[[Projekty/Ogród]] [[Projekty/Ogród#Kuchnia|kuchnia]] ![[Projekty/Ogród#^abc1]] [[Ogród]] #Projekty/Ogród",
            )],
        },
        Row {
            name: "folder rename keeps a bare link",
            files: vec![
                ("A/Dom.md", "x"),
                ("Bardzo/Dom.md", "x"),
                ("Notatka.md", "- [[Dom]]\r\n- [[Bardzo/Dom]]\r\n"),
            ],
            action: Action::Folder("A", "Archiwum"),
            new_path: "Archiwum",
            expected: vec![("Notatka.md", "- [[Archiwum/Dom]]\r\n- [[Bardzo/Dom]]\r\n")],
        },
        Row {
            name: "move to a shallower folder qualifies the other page",
            files: vec![
                ("Projekty/Dom.md", "x"),
                ("Archiwum/Stare/Dom.md", "x"),
                ("Notatka.md", "[[Dom]] i [x](Dom.md) i #dom"),
            ],
            action: Action::Move("Archiwum/Stare/Dom.md", ""),
            new_path: "Dom.md",
            expected: vec![(
                "Notatka.md",
                "[[Projekty/Dom]] i [x](Projekty/Dom.md) i #Projekty/Dom",
            )],
        },
        Row {
            name: "attachments in a renamed folder",
            files: vec![
                ("Projekty/plan.png", "png"),
                (
                    "Notatka.md",
                    "![[Projekty/plan.png]] ![](Projekty/plan.png)",
                ),
            ],
            action: Action::Folder("Projekty", "Prace domowe"),
            new_path: "Prace domowe",
            expected: vec![(
                "Notatka.md",
                "![[Prace domowe/plan.png]] ![](Prace%20domowe/plan.png)",
            )],
        },
        Row {
            name: "slash moves the page",
            files: vec![
                ("Projekty/Dom.md", "x"),
                ("Notatka.md", "[[Projekty/Dom]] [[Dom]]"),
            ],
            action: Action::Page("Projekty/Dom.md", "Archiwum/Stary dom"),
            new_path: "Archiwum/Stary dom.md",
            expected: vec![("Notatka.md", "[[Archiwum/Stary dom]] [[Stary dom]]")],
        },
        Row {
            name: "slash in a title stays in the folder",
            files: vec![
                ("Projekty/Sieci.md", "x"),
                ("Sieci.md", "y"),
                ("Notatka.md", "[[Projekty/Sieci]] i #Projekty/Sieci"),
            ],
            action: Action::Title("Projekty/Sieci.md", "TCP/IP"),
            new_path: "Projekty/TCP IP.md",
            expected: vec![("Notatka.md", "[[Projekty/TCP IP]] i #[[Projekty/TCP IP]]")],
        },
        Row {
            name: "moved page's relative links",
            files: vec![
                ("Projekty/B.md", "x"),
                ("Xy/B.md", "x"),
                ("Projekty/A.md", "[[B]] [[#Nagłówek]]"),
            ],
            action: Action::Move("Projekty/A.md", "Archiwum"),
            new_path: "Archiwum/A.md",
            expected: vec![("Archiwum/A.md", "[[Projekty/B]] [[#Nagłówek]]")],
        },
        Row {
            name: "queries naming the page follow it",
            files: vec![
                ("Dom.md", "x"),
                ("Notatka.md", "- #dom"),
                (
                    "Zapytania.md",
                    "```query\r\ntype:tasks tag:dom -tag:dom/kuchnia ref:[[Dom]] page:\"Dom\"\r\n```\r\n",
                ),
            ],
            action: Action::Page("Dom.md", "Mój dom"),
            new_path: "Mój dom.md",
            expected: vec![
                ("Notatka.md", "- #[[Mój dom]]"),
                (
                    "Zapytania.md",
                    "```query\r\ntype:tasks tag:[[Mój dom]] -tag:dom/kuchnia ref:[[Mój dom]] page:\"Mój dom\"\r\n```\r\n",
                ),
            ],
        },
        Row {
            name: "folder rename rewrites path filters",
            files: vec![
                ("Projekty/Dom.md", "x"),
                ("Projekty/Plan.md", "y"),
                (
                    "Zapytania.md",
                    "- ```query\n  path:Projekty/ -path:Projekty/Plan\n  ```\n",
                ),
            ],
            action: Action::Folder("Projekty", "Prace domowe"),
            new_path: "Prace domowe",
            expected: vec![(
                "Zapytania.md",
                "- ```query\n  path:[[Prace domowe/]] -path:[[Prace domowe/Plan]]\n  ```\n",
            )],
        },
        Row {
            name: "Polish names, CRLF and a BOM kept",
            files: vec![
                ("Żółw.md", "x"),
                ("Zwierzęta/Żółw.md", "y"),
                (
                    "Łąka.md",
                    "\u{FEFF}- [[Żółw]]\r\n- [[Zwierzęta/Żółw]] #żółw\r\n",
                ),
            ],
            action: Action::Move("Zwierzęta/Żółw.md", "Gady"),
            new_path: "Gady/Żółw.md",
            expected: vec![("Łąka.md", "\u{FEFF}- [[Żółw]]\r\n- [[Gady/Żółw]] #żółw\r\n")],
        },
    ]
}

#[test]
fn rename_keeps_targets() {
    for row in rows() {
        let name = row.name;
        let mut env = Env::open(&row.files);
        let (kind, path, arg) = match row.action {
            Action::Page(p, a) => ("page", p, a),
            Action::Folder(p, a) => ("folder", p, a),
            Action::Title(p, a) => ("title", p, a),
            Action::Move(p, a) => ("move", p, a),
        };
        let slash_moves = kind != "title";
        let to = if kind == "move" {
            if arg.is_empty() {
                paths::basename(path).to_owned()
            } else {
                format!("{arg}/{}", paths::basename(path))
            }
        } else {
            renamed_path(path, arg, kind == "folder", slash_moves)
        };
        let impact = relocation_impact(&mut env.fixture.vault, Some(&env.index), path, &to);
        assert!(impact.ok, "{name}");
        assert_eq!(impact.path, row.new_path, "{name}");
        let moved = match kind {
            "folder" => rename_folder(
                &mut env.fixture.vault,
                Some(&env.index),
                path,
                arg,
                slash_moves,
                USER,
                None,
            ),
            "move" => move_path(
                &mut env.fixture.vault,
                Some(&env.index),
                path,
                arg,
                USER,
                None,
            ),
            _ => rename_page(
                &mut env.fixture.vault,
                Some(&env.index),
                path,
                arg,
                slash_moves,
                USER,
                None,
            ),
        };
        assert_eq!(moved.path, row.new_path, "{name}");
        assert!(moved.problem.is_ok(), "{name}");
        assert!(env.vault().exists(row.new_path), "{name}");
        assert!(!env.vault().exists(path), "{name}");
        for (file, content) in &row.expected {
            // Bytes: EOLs, BOM.
            assert_eq!(
                env.fixture.read_raw(file),
                content.as_bytes(),
                "{name}: {file}"
            );
        }
        assert_eq!(impact.notes, row.expected.len(), "{name}");
        assert_eq!(moved.rewritten.len(), row.expected.len(), "{name}");
        // The planned texts (a dry run's diffs) are what the move wrote.
        assert_eq!(impact.rewrites.len(), row.expected.len(), "{name}");
        for r in &impact.rewrites {
            assert!(moved.rewritten.contains(&r.new_path), "{name}");
            assert_eq!(
                env.vault().read_text(&r.new_path).unwrap_or_default(),
                r.after,
                "{name}"
            );
            assert_ne!(r.before, r.after, "{name}");
        }
    }
}

#[test]
fn rename_onto_a_letter_case_twin_is_refused() {
    // Twins a sync from storage that tells letter case apart can leave: two files, two pages.
    let files = [
        ("Dom.md", "DUŻY\n"),
        ("dom.md", "mały\n"),
        ("Lista.md", "- [[Dom]] [[dom]]\n"),
        ("Zdjęcia/Plan.PNG", "png"),
        ("Zdjęcia/plan.png", "png"),
    ];
    // (name, the item, its new name, the problem)
    let rows = [
        ("page", "Dom.md", "dom", "pageExists:dom"),
        (
            "attachment",
            "Zdjęcia/Plan.PNG",
            "plan.png",
            "fileExists:plan.png",
        ),
    ];
    for (name, path, new_name, expected) in rows {
        let mut env = Env::open(&files);
        let to = renamed_path(path, new_name, false, false);
        // The preview refuses what the rename refuses, and nothing is touched.
        let impact = relocation_impact(&mut env.fixture.vault, Some(&env.index), path, &to);
        assert!(!impact.ok, "{name}");
        assert_eq!(problem_string(&impact.problem), expected, "{name}");
        let moved = rename_page(
            &mut env.fixture.vault,
            Some(&env.index),
            path,
            new_name,
            false,
            USER,
            None,
        );
        assert_eq!(moved.path, "", "{name}");
        assert_eq!(problem_string(&moved.problem), expected, "{name}");
        for (file, content) in files {
            assert_eq!(
                env.fixture.read_raw(file),
                content.as_bytes(),
                "{name}: {file}"
            );
        }
    }
    // A rename that changes only the letter case of one page still works.
    let mut env = Env::open(&[("Dom.md", "dom\n"), ("Lista.md", "- [[Dom]]\n")]);
    let moved = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "Dom.md",
        "DOM",
        false,
        USER,
        None,
    );
    assert_eq!(moved.path, "DOM.md");
    assert!(moved.problem.is_ok());
    assert_eq!(env.fixture.read_raw("DOM.md"), "dom\n".as_bytes());
    assert!(!env.fixture.exists_behind("Dom.md"));
}

#[test]
fn long_names_fit_a_file_system() {
    // File systems take 255 bytes a name: Polish and Cyrillic letters are two bytes, CJK ones
    // three, an emoji four — 180 of them (what the sanitiser lets through) do not fit.
    let rows = [
        ("ż", "ż".repeat(100)),
        ("я", "я".repeat(100)),
        ("漢", "漢".repeat(66)),
        ("😀", "😀".repeat(50)),
    ];
    for (letter, name) in rows {
        let title = letter.repeat(180);
        let mut env = Env::open(&[("Dom.md", "dom\n")]);
        // (Room for ".md", the " 2" of a taken name and a sync conflict's marker.)
        assert!(format!("{name} 99.md").len() <= 255, "{letter}");
        // The same name wherever a page or a folder is named.
        let path = format!("{name}.md");
        assert_eq!(new_page_path(&env.fixture.vault, &title), path, "{letter}");
        assert_eq!(
            renamed_path("Dom.md", &title, false, false),
            path,
            "{letter}"
        );
        assert_eq!(planned_folder(env.vault(), &title).path, name, "{letter}");
        assert_eq!(destination_folder(env.vault(), &title), name, "{letter}");
        let page = create_page(env.vault(), &title, Some(""), None, "x\n", USER);
        assert_eq!(page.path, path, "{letter}");
        assert!(env.fixture.exists_behind(&path), "{letter}");
    }
    // Mixed text is cut at a whole letter and trimmed; each segment of a path on its own.
    let long = "zażółć gęślą jaźń ".repeat(15);
    let mut env = Env::open(&[]);
    let page = create_page(
        env.vault(),
        &format!("Projekty/{long}"),
        Some(""),
        None,
        "",
        USER,
    );
    let name = paths::page_title(&page.path);
    assert!(page.path.starts_with("Projekty/"), "{}", page.path);
    assert!(
        name.len() <= 200 && name.len() > 190 && long.starts_with(name) && !name.ends_with(' '),
        "{name}"
    );
    // Names that fit stay as they were: 180 UTF-16 units at most, as ever.
    let page = create_page(env.vault(), &"a".repeat(200), Some(""), None, "", USER);
    assert_eq!(page.path, format!("{}.md", "a".repeat(180)));
    let page = create_page(env.vault(), &"ż".repeat(100), Some(""), None, "", USER);
    assert_eq!(page.path, format!("{}.md", "ż".repeat(100)));
}

#[test]
fn destination_folders() {
    // (name, the folder as typed, as it will be made)
    let rows = [
        ("there already", "Projekty", "Projekty"),
        ("new and clean", "Nowy/Głęboki", "Nowy/Głęboki"),
        (
            "new: sanitised per segment",
            "Ważne: 2026?/a*b",
            "Ważne 2026/a b",
        ),
        (
            "new in a folder spelled in another case",
            "projekty/Pod: folder?",
            "projekty/Pod folder",
        ),
        (
            "a name that is there stays, whatever it holds",
            "Stare: 2025?/Nowy: x?",
            "Stare: 2025?/Nowy x",
        ),
        (
            "a hidden name stays for the caller to refuse",
            ".ukryty/a?",
            ".ukryty/a",
        ),
        ("the root", "", ""),
        ("slashes and dots", "/./Projekty//Nowy?/", "Projekty/Nowy"),
        (
            "nothing left of a name",
            "Projekty/???",
            "Projekty/Untitled",
        ),
    ];
    for (name, typed, made) in rows {
        let mut env = Env::open(&[("Projekty/Dom.md", "x"), ("Stare: 2025?/Notatka.md", "y")]);
        assert_eq!(destination_folder(env.vault(), typed), made, "{name}");
        // (Nothing is made by asking.)
        assert!(!env.fixture.exists_behind("Nowy"), "{name}");
    }
}

#[test]
fn rename_leaves_notes_that_are_not_utf8() {
    // "Zażółć gęślą jaźń [[Dom]] #Dom" as old Notepad saved it on Polish Windows (windows-1250).
    let cp1250: &[u8] = b"Za\xbf\xf3\xb3\xe6 g\xea\x9cl\xb9 ja\x9f\xf1 [[Dom]] #Dom\r\n";
    // UTF-8 with one broken byte.
    let broken: &[u8] = b"\xc5\xbc\xc3\xb3\xc5\x82w \xff [[Dom]]\n";
    let mut env = Env::open_bytes(&[
        ("Dom.md", "dom\n".as_bytes()),
        ("Stara.md", cp1250),
        ("Zepsuta.md", broken),
        ("Dobra.md", "- [[Dom]] zażółć\n".as_bytes()),
        // Notes that are UTF-8 follow the rename as ever, byte for byte around their links: one
        // with a BOM and CRLF…
        (
            "Łąka.md",
            "\u{FEFF}- [[Dom]] gęślą\r\n- jaźń #Dom\r\n".as_bytes(),
        ),
        // …and one whose U+FFFD is its own character, not a byte that did not decode.
        ("Znak.md", "- znak \u{FFFD} [[Dom]]\n".as_bytes()),
    ]);
    let impact = relocation_impact(
        &mut env.fixture.vault,
        Some(&env.index),
        "Dom.md",
        "Chata.md",
    );
    assert!(impact.ok);
    // The preview counts what the move writes: the three notes that are UTF-8.
    assert_eq!(impact.notes, 3);
    assert_eq!(impact.links, 3);
    assert_eq!(impact.tags, 1);
    let planned: Vec<&str> = impact.rewrites.iter().map(|r| r.path.as_str()).collect();
    assert_eq!(planned, ["Dobra.md", "Znak.md", "Łąka.md"]);
    assert_eq!(impact.not_utf8, ["Stara.md", "Zepsuta.md"]);
    let moved = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "Dom.md",
        "Chata",
        false,
        USER,
        None,
    );
    assert_eq!(moved.path, "Chata.md");
    assert!(moved.problem.is_ok());
    assert_eq!(moved.rewritten, ["Dobra.md", "Znak.md", "Łąka.md"]);
    assert_eq!(moved.not_utf8, ["Stara.md", "Zepsuta.md"]);
    // Not a byte of them changed.
    assert_eq!(env.fixture.read_raw("Stara.md"), cp1250);
    assert_eq!(env.fixture.read_raw("Zepsuta.md"), broken);
    // Every other note names the page by its new name, its other bytes as they were.
    assert_eq!(env.fixture.read_str("Dobra.md"), "- [[Chata]] zażółć\n");
    assert_eq!(
        env.fixture.read_raw("Łąka.md"),
        "\u{FEFF}- [[Chata]] gęślą\r\n- jaźń #Chata\r\n".as_bytes()
    );
    assert_eq!(
        env.fixture.read_raw("Znak.md"),
        "- znak \u{FFFD} [[Chata]]\n".as_bytes()
    );
}

#[test]
fn a_moved_note_that_is_not_utf8_keeps_its_bytes() {
    // The moved note's own links are rewritten too ("moved page's relative links" above): not
    // when it is windows-1250 ("zażółć [[B]]").
    let cp1250: &[u8] = b"za\xbf\xf3\xb3\xe6 [[B]]\r\n";
    let mut env = Env::open_bytes(&[
        ("Projekty/B.md", "x".as_bytes()),
        ("Xy/B.md", "x".as_bytes()),
        ("Projekty/A.md", cp1250),
    ]);
    let impact = relocation_impact(
        &mut env.fixture.vault,
        Some(&env.index),
        "Projekty/A.md",
        "Archiwum/A.md",
    );
    assert!(impact.ok);
    assert_eq!((impact.notes, impact.links), (0, 0));
    assert!(impact.rewrites.is_empty());
    assert_eq!(impact.not_utf8, ["Archiwum/A.md"]);
    let moved = move_path(
        &mut env.fixture.vault,
        Some(&env.index),
        "Projekty/A.md",
        "Archiwum",
        USER,
        None,
    );
    assert_eq!(moved.path, "Archiwum/A.md");
    assert!(moved.rewritten.is_empty());
    assert_eq!(moved.not_utf8, ["Archiwum/A.md"]);
    assert_eq!(env.fixture.read_raw("Archiwum/A.md"), cp1250);
    assert!(!env.fixture.exists_behind("Projekty/A.md"));
}

#[test]
fn move_problems() {
    // (name, path, folder, expected, problem)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "page into a subfolder",
            "Notatka.md",
            "Projekty/Dom",
            "Projekty/Dom/Notatka.md",
            "none",
        ),
        (
            "page to the root",
            "Archiwum/Stare.md",
            "",
            "Stare.md",
            "none",
        ),
        (
            "folder into a folder",
            "Projekty/Dom",
            "Archiwum",
            "Archiwum/Dom",
            "none",
        ),
        (
            "attachment",
            "assets/plan.png",
            "Projekty",
            "Projekty/plan.png",
            "none",
        ),
        (
            "folder spelled in another case",
            "Notatka.md",
            "archiwum",
            "Archiwum/Notatka.md",
            "none",
        ),
        (
            "where it is",
            "Projekty/Plan.md",
            "Projekty",
            "Projekty/Plan.md",
            "none",
        ),
        ("into itself", "Projekty", "Projekty/Dom", "", "intoItself"),
        (
            "onto an existing name",
            "Plan.md",
            "Projekty",
            "",
            "pageExists:Plan",
        ),
        (
            "onto a case twin",
            "Notatka.md",
            "Inne",
            "",
            "pageExists:notatka",
        ),
        (
            "folder onto a case twin",
            "Archiwum",
            "Inne",
            "",
            "folderExists:archiwum",
        ),
        (
            "into .git",
            "Notatka.md",
            ".git",
            "",
            "hiddenPath:Notatka.md",
        ),
        (
            "into a new hidden folder",
            "Notatka.md",
            ".ukryty",
            "",
            "hiddenFolder:.ukryty",
        ),
        (
            "into a file",
            "Notatka.md",
            "Plan.md",
            "",
            "notAFolder:Plan.md",
        ),
        ("missing", "Brak.md", "", "", "missing:Brak"),
    ];
    for (name, path, folder, expected, problem) in rows {
        let mut env = Env::open(&[
            ("Notatka.md", "- [[Plan]] i [[Dom]]\n"),
            ("Plan.md", "x"),
            ("Projekty/Plan.md", "- [[Notatka]]\n"),
            ("Projekty/Dom/Kuchnia.md", "x"),
            ("Archiwum/Stare.md", "x"),
            ("Inne/notatka.md", "x"),
            ("Inne/archiwum/x.md", "x"),
            ("assets/plan.png", "png"),
            (".git/config", "x"),
        ]);
        let moved = move_path(
            &mut env.fixture.vault,
            Some(&env.index),
            path,
            folder,
            USER,
            None,
        );
        env.pump();
        assert_eq!(moved.path, expected, "{name}");
        assert_eq!(problem_string(&moved.problem), problem, "{name}");
        if !expected.is_empty() {
            assert!(env.vault().exists(expected), "{name}");
        }
        if env.vault().exists("Notatka.md") {
            let resolved = env
                .index
                .resolve_link("Plan", "Notatka.md")
                .map(|p| p.to_string());
            assert_eq!(resolved.as_deref(), Some("Plan.md"), "{name}");
        }
    }
}

#[test]
fn rename_problems() {
    let mut env = Env::open(&[("A/a.md", "x")]);
    let r = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "A",
        ".ukryty",
        false,
        USER,
        None,
    );
    assert_eq!(problem_string(&r.problem), "hiddenFolder:.ukryty");
    let r = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "A",
        "Ok/node_modules",
        true,
        USER,
        None,
    );
    assert_eq!(problem_string(&r.problem), "hiddenFolder:node_modules");
    let r = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "A",
        "  ",
        false,
        USER,
        None,
    );
    assert_eq!(problem_string(&r.problem), "noName");
    let r = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "Brak.md",
        "x",
        false,
        USER,
        None,
    );
    assert_eq!(problem_string(&r.problem), "missing:Brak");
    let r = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "A/a.md",
        "   ",
        false,
        USER,
        None,
    );
    assert_eq!(problem_string(&r.problem), "noName");
    // A rename that changes only the letter case is fine (one file on case-insensitive storage).
    let case_only = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "A/a.md",
        "A",
        false,
        USER,
        None,
    );
    assert_eq!(case_only.path, "A/A.md");
    assert!(env.fixture.exists_behind("A/A.md"));
    // Without a "/" moving, the name is one folder name.
    env.pump();
    let r = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "A",
        "Ok/node_modules",
        false,
        USER,
        None,
    );
    assert_eq!(r.path, "Ok node_modules");
}

#[test]
fn special_folders_follow() {
    let mut env = Env::open(&[
        ("journals/2026-10-13.md", "- wczoraj\n"),
        ("templates/journal.md", "- szablon\n"),
        ("assets/plan.png", "png"),
        ("Dom.md", "![[plan.png]]\n"),
    ]);
    let journals = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "journals",
        "Dziennik",
        false,
        USER,
        None,
    );
    env.pump();
    assert_eq!(journals.path, "Dziennik");
    // The weekly and monthly notes' folders are the journals folder: they follow it.
    assert_eq!(journals.rebased.len(), 3);
    assert_eq!(journals.rebased[0].key, "journalsFolder");
    assert_eq!(env.vault().config().journals_folder, "Dziennik");
    assert_eq!(env.vault().config().weekly_folder, "Dziennik");
    assert_eq!(env.vault().config().monthly_folder, "Dziennik");
    assert!(journals.config_error.is_empty());
    let templates = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "templates",
        "Szablony",
        false,
        USER,
        None,
    );
    env.pump();
    // The folder and the journal, weekly and monthly templates in it.
    assert_eq!(templates.rebased.len(), 4);
    assert_eq!(env.vault().config().journal_template, "Szablony/journal.md");
    assert_eq!(env.vault().config().weekly_template, "Szablony/weekly.md");
    assert_eq!(env.vault().config().monthly_template, "Szablony/monthly.md");
    // Named once: the journals folder names the weekly and monthly ones beside it.
    assert_eq!(specials_within(env.vault().config(), "Dziennik").len(), 1);
    let assets = move_path(
        &mut env.fixture.vault,
        Some(&env.index),
        "assets",
        "Pliki",
        USER,
        None,
    );
    env.pump();
    assert_eq!(assets.path, "Pliki/assets");
    assert_eq!(env.vault().config().attachments_folder, "Pliki/assets");
    let resolved = env
        .index
        .resolve_link("plan.png", "Dom.md")
        .map(|p| p.to_string());
    assert_eq!(resolved.as_deref(), Some("Pliki/assets/plan.png"));
    // Others leave the settings alone.
    assert!(
        !create_folder(&mut env.fixture.vault, "Inny")
            .path
            .is_empty()
    );
    let inny = rename_folder(
        &mut env.fixture.vault,
        Some(&env.index),
        "Inny",
        "Inny 2",
        false,
        USER,
        None,
    );
    assert!(inny.rebased.is_empty());
    assert_eq!(
        specials_within(env.vault().config(), "Pliki")[0].special,
        "attachments"
    );
}

#[test]
fn delete_to_the_trash() {
    let mut env = Env::open(&[("Projekty/Dom.md", "x"), ("Notatka.md", "y")]);
    let page = delete_path(&mut env.fixture.vault, "Notatka.md", USER);
    env.pump();
    assert_eq!(page.trash_path, ".trash/Notatka.md");
    assert!(!page.folder);
    assert!(env.fixture.exists_behind(".trash/Notatka.md"));
    let folder = delete_path(&mut env.fixture.vault, "Projekty", USER);
    assert_eq!(folder.trash_path, ".trash/Projekty");
    assert!(folder.folder);
    let missing = delete_path(&mut env.fixture.vault, "Brak.md", USER);
    assert_eq!(problem_string(&missing.problem), "missing:Brak");
    assert!(env.index.note("Notatka.md").is_none());
}

#[test]
fn renamed_paths() {
    // (name, path, new name, is_dir, slash_moves, result)
    let rows: Vec<(&str, &str, &str, bool, bool, &str)> = vec![
        ("page", "A/Dom.md", "Ogród", false, false, "A/Ogród.md"),
        (
            "typed with .md",
            "A/Dom.md",
            "Ogród.md",
            false,
            false,
            "A/Ogród.md",
        ),
        (
            "attachment keeps its type",
            "a/plan.png",
            "rzut",
            false,
            false,
            "a/rzut.png",
        ),
        (
            "slash moves",
            "A/Dom.md",
            "B/C/Dom",
            false,
            true,
            "B/C/Dom.md",
        ),
        (
            "slash sanitised",
            "A/Dom.md",
            "TCP/IP",
            false,
            false,
            "A/TCP IP.md",
        ),
        ("folder", "A/B", "Nowy?", true, false, "A/Nowy"),
        ("empty", "A/Dom.md", " ", false, false, ""),
    ];
    for (name, path, new_name, is_dir, slash_moves, result) in rows {
        assert_eq!(
            renamed_path(path, new_name, is_dir, slash_moves),
            result,
            "{name}"
        );
    }
}

/// A canvas (docs/SYNTAX.md §2 "Canvases") follows a page it shows and the links of its text
/// cards: its file is rewritten with the rest, every other byte kept; a renamed canvas keeps its
/// extension and the notes linking to it follow it.
#[test]
fn rename_rewrites_canvases() {
    let board = "{\n\t\"nodes\":[\n\
\t\t{\"id\":\"t1\",\"type\":\"text\",\"text\":\"Zobacz [[Budżet]]\",\"x\":0,\"y\":0,\"width\":250,\"height\":60},\n\
\t\t{\"id\":\"f1\",\"type\":\"file\",\"file\":\"Projekty/Kuchnia.md\",\"x\":300,\"y\":0,\"width\":400,\"height\":400}\n\
\t],\n\t\"edges\":[]\n}";
    let mut env = Env::open(&[
        ("Projekty/Kuchnia.md", "# Kuchnia\n"),
        ("Plany/Tablica.canvas", board),
        ("Budżet.md", "Koszty\n"),
        ("Notatka.md", "- [[Tablica.canvas]]\n"),
    ]);
    let moved = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "Projekty/Kuchnia.md",
        "Archiwum/Kuchnia",
        true,
        USER,
        None,
    );
    env.pump();
    assert!(moved.problem.is_ok());
    assert!(moved.rewritten.contains(&"Plany/Tablica.canvas".to_owned()));
    let mut expected = board.replace(
        "\"file\":\"Projekty/Kuchnia.md\"",
        "\"file\":\"Archiwum/Kuchnia.md\"",
    );
    assert_eq!(env.fixture.read_str("Plany/Tablica.canvas"), expected);
    let links = env.index.outgoing_links("Plany/Tablica.canvas");
    let target = links
        .last()
        .and_then(|l| l.target.clone())
        .map(|p| p.to_string());
    assert_eq!(target.as_deref(), Some("Archiwum/Kuchnia.md"));

    let renamed = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "Budżet.md",
        "Wydatki",
        false,
        USER,
        None,
    );
    env.pump();
    assert!(renamed.problem.is_ok());
    expected = expected.replace("[[Budżet]]", "[[Wydatki]]");
    assert_eq!(env.fixture.read_str("Plany/Tablica.canvas"), expected);

    // The canvas renamed: still a canvas, its links follow.
    let board2 = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "Plany/Tablica.canvas",
        "Remont",
        false,
        USER,
        None,
    );
    env.pump();
    assert!(board2.problem.is_ok());
    assert_eq!(board2.path, "Plany/Remont.canvas");
    assert_eq!(env.fixture.read_str("Notatka.md"), "- [[Remont.canvas]]\n");
    assert_eq!(env.fixture.read_str("Plany/Remont.canvas"), expected);
}

#[test]
fn rename_rewrites_canvas_group_background() {
    let board = "{\n\t\"nodes\":[\n\
\t\t{\"id\":\"g1\",\"type\":\"group\",\"x\":0,\"y\":0,\"width\":400,\"height\":300,\"label\":\"Kuchnia\",\"background\":\"assets/tło.png\",\"backgroundStyle\":\"cover\"},\n\
\t\t{\"id\":\"t1\",\"type\":\"text\",\"text\":\"Notatka\",\"x\":20,\"y\":20,\"width\":200,\"height\":60}\n\
\t],\n\t\"edges\":[],\n\t\"extra\":{\"keep\":1}\n}\n";
    let mut env = Env::open(&[("assets/tło.png", ""), ("Plany/Tablica.canvas", board)]);
    assert!(
        env.index
            .backlinks("assets/tło.png")
            .iter()
            .any(|b| &*b.path == "Plany/Tablica.canvas")
    );
    let moved = rename_page(
        &mut env.fixture.vault,
        Some(&env.index),
        "assets/tło.png",
        "obrazy/tło-2.png",
        true,
        USER,
        None,
    );
    env.pump();
    assert!(moved.problem.is_ok());
    assert!(moved.rewritten.contains(&"Plany/Tablica.canvas".to_owned()));
    let expected = board.replace(
        "\"background\":\"assets/tło.png\"",
        "\"background\":\"obrazy/tło-2.png\"",
    );
    assert_eq!(env.fixture.read_str("Plany/Tablica.canvas"), expected);
    assert!(
        env.index
            .backlinks("obrazy/tło-2.png")
            .iter()
            .any(|b| &*b.path == "Plany/Tablica.canvas")
    );
}
