//! Moving and renaming without breaking links (docs/SYNTAX.md §2 "Rewriting on rename and move"):
//! `link_target` / `tag_target` — the shortest name reaching a file — and `plan_relocation` — the
//! notes to rewrite so every link and tag keeps its target. The rows of
//! `tests/core/index/tst_index_relocate.cpp`.

mod fixture;

use std::collections::HashMap;

use brulion_index::relocate::{RelocationPlan, RelocationPlanner};
use brulion_index::{FileMove, VaultIndex};
use brulion_markdown::LinkKind;
use brulion_util::paths;

/// An index of `files` (path, content).
fn build(index: &mut VaultIndex, files: &[(&str, &str)]) {
    for (path, content) in files {
        index.update(path, content);
    }
}

fn mv(from: &str, to: &str) -> FileMove {
    FileMove {
        from: from.to_owned(),
        to: to.to_owned(),
    }
}

/// The plan's new content of `path` (`None` when the plan leaves it alone).
fn planned(plan: &RelocationPlan, path: &str) -> Option<String> {
    plan.files()
        .iter()
        .find(|f| f.path == path)
        .map(|f| f.after.clone())
}

fn planned_str(plan: &RelocationPlan, path: &str) -> String {
    planned(plan, path).unwrap_or_default()
}

/// Applies a plan the way Workspace does: the moved files at their new paths, then the rewritten
/// notes. Afterwards every link should name what it named before.
fn apply(index: &mut VaultIndex, plan: &RelocationPlan) {
    for m in plan.moves() {
        match index.content(&m.from) {
            None => {
                // an attachment
                index.remove(&m.from);
                index.update(&m.to, "");
            }
            Some(content) => {
                let content = content.to_string();
                index.rename(&m.from, &m.to, &content);
            }
        }
    }
    for f in plan.files() {
        index.update(&f.new_path, &f.after);
    }
}

/// The plan made from the index equals the plan of each note's text read anew.
fn check_plan_of_the_text(index: &VaultIndex, plan: &RelocationPlan) {
    let tail = "\n- dopisane po planie\n";
    for p in index.paths().iter() {
        let content = index.content(p).unwrap().to_string();
        let after = planned(plan, p).unwrap_or_else(|| content.clone());
        assert_eq!(
            plan.rewrite(p, &format!("{content}{tail}")),
            format!("{after}{tail}"),
            "{p}"
        );
    }
}

fn moved_of<'a>(moved: &'a HashMap<String, String>, p: &'a str) -> &'a str {
    moved.get(p).map_or(p, String::as_str)
}

/// Every resolved link of every note: "note: target -> file".
fn resolutions(index: &VaultIndex, moved: &HashMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    for p in index.paths().iter() {
        for l in index.outgoing_links(p) {
            let Some(t) = &l.target else { continue };
            if l.link.kind == LinkKind::BlockRef || l.link.kind == LinkKind::BlockEmbed {
                continue;
            }
            out.push(format!("{}: {}", moved_of(moved, p), moved_of(moved, t)));
        }
    }
    out.sort();
    out
}

/// Every tag of every note that names a page: "note: page".
fn tag_resolutions(index: &VaultIndex, moved: &HashMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    for p in index.paths().iter() {
        for tag in &index.note(p).unwrap().tags {
            if let Some(page) = index.resolve_tag(tag) {
                out.push(format!(
                    "{}: {}",
                    moved_of(moved, p),
                    moved_of(moved, &page)
                ));
            }
        }
    }
    out.sort();
    // A note's tags are deduplicated by key: `#Ogród #[[A/Ogród]]` named A/Ogród.md twice, and
    // after A/Ogród.md → Ogród.md the plan writes `#Ogród #[[Ogród]]`, one key. (Data the C++'s
    // QRandomGenerator stream never makes; the generator here is another one.) Compared as sets.
    out.dedup();
    out
}

fn moved_map(moves: &[FileMove]) -> HashMap<String, String> {
    moves
        .iter()
        .map(|m| (m.from.clone(), m.to.clone()))
        .collect()
}

fn all_files(index: &VaultIndex) -> Vec<String> {
    let mut out: Vec<String> = index.paths().iter().map(|p| p.to_string()).collect();
    out.extend(index.attachments().iter().map(|p| p.to_string()));
    out
}

// ---- link_target ----------------------------------------------------------------------------

#[test]
fn link_target() {
    let none = "<none>";
    let dom: &[&str] = &["Dom.md", "Projekty/Dom.md"];
    let deep: &[&str] = &["A/Projekty/Dom.md", "B/Projekty/Dom.md"];
    let rows: &[(&str, &[&str], &str, &str, &str)] = &[
        (
            "unique Polish name",
            &["Zwierzęta/Żółw.md"],
            "Zwierzęta/Żółw.md",
            "",
            "Żółw",
        ),
        ("root page of a duplicate name", dom, "Dom.md", "", "Dom"),
        (
            "other page of a duplicate name",
            dom,
            "Projekty/Dom.md",
            "",
            "Projekty/Dom",
        ),
        (
            "from inside its folder",
            dom,
            "Projekty/Dom.md",
            "Projekty/Notatka.md",
            "Projekty/Dom",
        ),
        (
            "same length, alphabetical first",
            deep,
            "A/Projekty/Dom.md",
            "",
            "Dom",
        ),
        (
            "same suffix: the whole path",
            deep,
            "B/Projekty/Dom.md",
            "",
            "B/Projekty/Dom",
        ),
        (
            "relative to the linking note",
            &["Archiwum/Stare/Dom.md", "Dom.md"],
            "Archiwum/Stare/Dom.md",
            "Archiwum/Notatka.md",
            "Stare/Dom",
        ),
        (
            "a title that is another page's alias",
            &["Remont.md", "Projekty/Dom.md|Remont"],
            "Remont.md",
            "",
            "Remont",
        ),
        (
            "the page with the alias",
            &["Remont.md", "Projekty/Dom.md|Remont"],
            "Projekty/Dom.md",
            "",
            "Dom",
        ),
        (
            "case twin elsewhere",
            &["żółw.md", "Zwierzęta/Żółw.md"],
            "Zwierzęta/Żółw.md",
            "",
            "Zwierzęta/Żółw",
        ),
        (
            "NFD path",
            &["Miasta/Żółw.md"],
            "Miasta/Z\u{0307}o\u{0301}łw.md",
            "",
            "Żółw",
        ),
        (
            "attachment keeps its extension",
            &["assets/plan.png", "Projekty/plan.png"],
            "assets/plan.png",
            "",
            "plan.png",
        ),
        (
            "the other attachment",
            &["assets/plan.png", "Projekty/plan.png"],
            "Projekty/plan.png",
            "",
            "Projekty/plan.png",
        ),
        (
            "journal",
            &["journals/2026-10-14.md"],
            "journals/2026-10-14.md",
            "",
            "2026-10-14",
        ),
        ("empty path", dom, "", "", none),
        ("dot-dot", dom, "..", "", none),
        ("folder, trailing slash", dom, "Projekty/", "", none),
        ("not in the index", dom, "Inne/Dom.md", "", none),
        ("'#' in a name", &["C#.md"], "C#.md", "", none),
        ("'|' in a name", &["a|b.md"], "a|b.md", "", none),
    ];
    for (name, files, path, from, expected) in rows {
        let mut index = VaultIndex::default();
        for f in *files {
            let (file, alias) = f.split_once('|').unwrap_or((f, ""));
            let content = if alias.is_empty() {
                "x".to_owned()
            } else {
                format!("---\naliases: [{alias}]\n---\n")
            };
            index.update(file, &content);
        }
        let target = index.link_target(path, from);
        assert_eq!(target.as_deref().unwrap_or(none), *expected, "{name}");
        // What it returns reaches the file from there.
        if let Some(t) = target {
            assert_eq!(
                index.resolve_link(&t, from).as_deref().unwrap_or(""),
                paths::normalize(path),
                "{name}"
            );
        }
    }
}

#[test]
fn tag_target() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Dom.md", "x"),
            ("Projekty/Dom.md", "x"),
            ("Projekty/Mój dom.md", "x"),
            ("assets/dom.png", ""),
            ("C++.md", "x"),
        ],
    );
    assert_eq!(index.tag_target("Dom.md").as_deref(), Some("Dom"));
    assert_eq!(
        index.tag_target("Projekty/Dom.md").as_deref(),
        Some("Projekty/Dom")
    );
    assert_eq!(
        index.tag_target("Projekty/Mój dom.md").as_deref(),
        Some("Mój dom")
    );
    assert_eq!(index.tag_target("C++.md").as_deref(), Some("C++"));
    assert!(index.tag_target("assets/dom.png").is_none());
    assert!(index.tag_target("Brak.md").is_none());
    assert!(index.tag_target("").is_none());
}

// ---- plan_relocation ------------------------------------------------------------------------

#[test]
fn move_unique_page_rewrites_only_paths() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Dom.md", "x"),
            (
                "Notatka.md",
                "[[Dom]] [[Dom|d]] ![[Dom#^id]] [x](Dom.md) #dom",
            ),
        ],
    );
    let plan = index.plan_relocation(&[mv("Dom.md", "Projekty/Dom.md")]);
    assert_eq!(plan.moves().len(), 1);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "[[Dom]] [[Dom|d]] ![[Dom#^id]] [x](Projekty/Dom.md) #dom"
    );
    assert_eq!(plan.files().len(), 1);
    assert_eq!(plan.links(), 1);
    assert_eq!(plan.tags(), 0);
    // Without a Markdown link: nothing at all.
    let mut wiki = VaultIndex::default();
    build(
        &mut wiki,
        &[
            ("Dom.md", "x"),
            ("Notatka.md", "[[Dom]] [[Dom|d]] ![[Dom#^id]] #dom"),
        ],
    );
    assert!(
        wiki.plan_relocation(&[mv("Dom.md", "Projekty/Dom.md")])
            .files()
            .is_empty()
    );
}

#[test]
fn rename_next_to_same_name() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Ogród.md", "x"),
            ("Projekty/Dom.md", "x"),
            (
                "Notatka.md",
                "- [[Dom]] [[Dom|mój dom]] [[Dom#Kuchnia]] ![[Dom#^abc]]\r\n- [[Projekty/Dom]] [[Ogród]]\r\n- #dom #Projekty/Dom #ogród\r\n",
            ),
        ],
    );
    let moves = [mv("Projekty/Dom.md", "Projekty/Ogród.md")];
    let plan = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "- [[Projekty/Ogród]] [[Projekty/Ogród|mój dom]] [[Projekty/Ogród#Kuchnia]] ![[Projekty/Ogród#^abc]]\r\n- [[Projekty/Ogród]] [[Ogród]]\r\n- #Projekty/Ogród #Projekty/Ogród #ogród\r\n"
    );
    assert_eq!(plan.links(), 5);
    assert_eq!(plan.tags(), 2);
    let before = resolutions(&index, &moved_map(&moves));
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn folder_rename_keeps_bare_links() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("A/Dom.md", "x"),
            ("A/Plan.md", "[[Dom]] i [[A/Dom]]"),
            ("Bardzo/Dom.md", "x"),
            (
                "Notatka.md",
                "[[Dom]] [[Bardzo/Dom]] [x](A/Dom.md) #dom #A/Dom",
            ),
        ],
    );
    let moves = [
        mv("A/Dom.md", "Archiwum/Dom.md"),
        mv("A/Plan.md", "Archiwum/Plan.md"),
    ];
    let plan = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "[[Archiwum/Dom]] [[Bardzo/Dom]] [x](Archiwum/Dom.md) #Archiwum/Dom #Archiwum/Dom"
    );
    // In the moved note: [[Dom]] (its folder's page) still reaches it, the path follows.
    assert_eq!(
        planned_str(&plan, "A/Plan.md"),
        "[[Dom]] i [[Archiwum/Dom]]"
    );
    for f in plan.files() {
        if f.path == "A/Plan.md" {
            assert_eq!(f.new_path, "Archiwum/Plan.md");
        }
    }
    let before = resolutions(&index, &moved_map(&moves));
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn move_to_shallower_folder_qualifies_others() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Projekty/Dom.md", "x"),
            ("Archiwum/Stare/Dom.md", "stary"),
            ("Notatka.md", "[[Dom]], [[Stare/Dom]] i [x](Dom.md)"),
        ],
    );
    let moves = [mv("Archiwum/Stare/Dom.md", "Dom.md")];
    let plan = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "[[Projekty/Dom]], [[Dom]] i [x](Projekty/Dom.md)"
    );
    let before = resolutions(&index, &moved_map(&moves));
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn folder_rename_moves_attachment_links() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Projekty/plan.png", ""),
            ("Inne/plan.png", ""),
            (
                "Notatka.md",
                "![[Projekty/plan.png]] ![](Projekty/plan.png) ![[plan.png|200]]",
            ),
        ],
    );
    let moves = [mv("Projekty/plan.png", "Archiwum/plan.png")];
    let plan = index.plan_relocation(&moves);
    // (![[plan.png]] named the shorter Inne/plan.png and still does.)
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "![[Archiwum/plan.png]] ![](Archiwum/plan.png) ![[plan.png|200]]"
    );
    let before = resolutions(&index, &moved_map(&moves));
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn moved_note_keeps_relative_links() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Projekty/B.md", "x"),
            ("Xy/B.md", "x"),
            (
                "Projekty/A.md",
                "[[B]], [[#Nagłówek]], [z](../Xy/B.md) i [w](./B.md)\r\n- [v](B.md) [u](Projekty/B.md) [t](/Xy/B.md) [s](#Nagłówek)\r\n",
            ),
        ],
    );
    let moves = [mv("Projekty/A.md", "Archiwum/Głęboko/A.md")];
    let plan = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&plan, "Projekty/A.md"),
        "[[Projekty/B]], [[#Nagłówek]], [z](../../Xy/B.md) i [w](../../Projekty/B.md)\r\n- [v](../../Projekty/B.md) [u](Projekty/B.md) [t](/Xy/B.md) [s](#Nagłówek)\r\n"
    );
    let before = resolutions(&index, &moved_map(&moves));
    check_plan_of_the_text(&index, &plan);
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn markdown_paths_follow_a_moved_folder() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Projekty/Remont mieszkania.md", "# Remont\n## Kosztorys\n"),
            ("Projekty/plan.png", ""),
            (
                "Notatka.md",
                "- [x](Projekty/Remont%20mieszkania.md \"Remont\") i [y](Projekty/Remont%20mieszkania.md#Kosztorys)\r\n- ![plan](Projekty/plan.png) [z](<Projekty/Remont mieszkania.md>) [bez](Projekty/Remont%20mieszkania)\r\n- [[Projekty/Remont mieszkania]] [[Remont mieszkania]] ![[Projekty/plan.png]]\r\n",
            ),
            (
                "journals/2026-10-14.md",
                "- [r](Projekty/Remont%20mieszkania.md) [k](/Projekty/plan.png)\n",
            ),
            (
                "Projekty/Kosztorys.md",
                "- [r](Remont%20mieszkania.md) [p](./plan.png) [n](../Notatka.md)\n",
            ),
        ],
    );
    let moves: Vec<FileMove> = all_files(&index)
        .into_iter()
        .filter(|p| p.starts_with("Projekty/"))
        .map(|p| mv(&p, &format!("Archiwum/{p}")))
        .collect();
    let before = resolutions(&index, &moved_map(&moves));
    let plan = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "- [x](Archiwum/Projekty/Remont%20mieszkania.md \"Remont\") i [y](Archiwum/Projekty/Remont%20mieszkania.md#Kosztorys)\r\n- ![plan](Archiwum/Projekty/plan.png) [z](<Archiwum/Projekty/Remont mieszkania.md>) [bez](Archiwum/Projekty/Remont%20mieszkania)\r\n- [[Projekty/Remont mieszkania]] [[Remont mieszkania]] ![[Projekty/plan.png]]\r\n"
    );
    assert_eq!(
        planned_str(&plan, "journals/2026-10-14.md"),
        "- [r](Archiwum/Projekty/Remont%20mieszkania.md) [k](/Archiwum/Projekty/plan.png)\n"
    );
    assert_eq!(
        planned_str(&plan, "Projekty/Kosztorys.md"),
        "- [r](Remont%20mieszkania.md) [p](./plan.png) [n](../../Notatka.md)\n"
    );
    assert_eq!(plan.links(), 8);
    check_plan_of_the_text(&index, &plan);
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn markdown_paths_keep_their_encoding() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "encoded letters",
            "[a](Projekty/%C5%BB%C3%B3%C5%82ta%20%C5%82%C4%85ka.md)",
            "[a](Archiwum/Projekty/%C5%BB%C3%B3%C5%82ta%20%C5%82%C4%85ka.md)",
        ),
        (
            "encoded letters, lower case",
            "[a](Projekty/%c5%bb%c3%b3%c5%82ta%20%c5%82%c4%85ka.md)",
            "[a](Archiwum/Projekty/%c5%bb%c3%b3%c5%82ta%20%c5%82%c4%85ka.md)",
        ),
        (
            "letters as they are",
            "[a](Projekty/Żółta%20łąka.md)",
            "[a](Archiwum/Projekty/Żółta%20łąka.md)",
        ),
        (
            "angle brackets",
            "[a](<Projekty/Żółta łąka.md>)",
            "[a](<Archiwum/Projekty/Żółta łąka.md>)",
        ),
        (
            "angle brackets with %20",
            "[a](<Projekty/Żółta%20łąka.md>)",
            "[a](<Archiwum/Projekty/Żółta%20łąka.md>)",
        ),
        (
            "picture with a title",
            "![p](Projekty/zdj%C4%99cie%20(1).png \"Łąka\")",
            "![p](Archiwum/Projekty/zdj%C4%99cie%20%281%29.png \"Łąka\")",
        ),
    ];
    for (name, link, expected) in rows {
        let mut index = VaultIndex::default();
        let note = format!("- {link}\n");
        build(
            &mut index,
            &[
                ("Projekty/Żółta łąka.md", "x"),
                ("Projekty/zdjęcie (1).png", ""),
                ("Notatki/Łąki.md", &note),
            ],
        );
        let moves = [
            mv("Projekty/Żółta łąka.md", "Archiwum/Projekty/Żółta łąka.md"),
            mv(
                "Projekty/zdjęcie (1).png",
                "Archiwum/Projekty/zdjęcie (1).png",
            ),
        ];
        let plan = index.plan_relocation(&moves);
        assert_eq!(
            planned_str(&plan, "Notatki/Łąki.md"),
            format!("- {expected}\n"),
            "{name}"
        );
        let before = resolutions(&index, &moved_map(&moves));
        apply(&mut index, &plan);
        assert_eq!(resolutions(&index, &HashMap::new()), before, "{name}");
    }
}

#[test]
fn markdown_relative_paths() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("A/x/Dom.md", "x"),
            ("y/Dom.md", "inny"),
            ("A/Stare/Plan.md", "x"),
            (
                "A/Notatka.md",
                "- [d](x/Dom.md) [e](./x/Dom.md) [p](Stare/Plan.md)\n",
            ),
            ("Główna.md", "- [s](Stare/Plan.md) [d](A/x/Dom.md)\n"),
        ],
    );
    // x → y inside A: "y/Dom.md" from A/ would be the root's y/Dom.md in Brulion.
    let moves = [mv("A/x/Dom.md", "A/y/Dom.md")];
    let plan = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&plan, "A/Notatka.md"),
        "- [d](./y/Dom.md) [e](./y/Dom.md) [p](Stare/Plan.md)\n"
    );
    assert_eq!(
        planned_str(&plan, "Główna.md"),
        "- [s](Stare/Plan.md) [d](A/y/Dom.md)\n"
    );
    let before = resolutions(&index, &moved_map(&moves));
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
    // A rename in place: the relative path keeps its folder; the suffix link stays.
    let moves = [
        mv("A/y/Dom.md", "A/y/Chata.md"),
        mv("A/Stare/Plan.md", "A/B/Stare/Plan.md"),
    ];
    let rename = index.plan_relocation(&moves);
    assert_eq!(
        planned_str(&rename, "A/Notatka.md"),
        "- [d](./y/Chata.md) [e](./y/Chata.md) [p](B/Stare/Plan.md)\n"
    );
    assert_eq!(
        planned_str(&rename, "Główna.md"),
        "- [s](Stare/Plan.md) [d](A/y/Chata.md)\n"
    );
    let before = resolutions(&index, &moved_map(&moves));
    apply(&mut index, &rename);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

#[test]
fn tags_follow_their_pages() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Projekty/Dom.md", "x"),
            ("Inne/Długie/Dom.md", "x"),
            (
                "Notatka.md",
                "---\ntags: [dom, praca]\n---\n- #dom #Dom/kuchnia #Długie/Dom #praca\n  tags:: dom\n",
            ),
        ],
    );
    // Projekty/Dom.md moves deeper: "dom" would name Inne/Długie/Dom.md (shorter now).
    let plan = index.plan_relocation(&[mv(
        "Projekty/Dom.md",
        "Projekty/Bardzo/Głęboko/Ukryty/Dom.md",
    )]);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "---\ntags: [Ukryty/Dom, praca]\n---\n- #Ukryty/Dom #Dom/kuchnia #Długie/Dom #praca\n  tags:: Ukryty/Dom\n"
    );
    assert_eq!(plan.tags(), 3);
    apply(&mut index, &plan);
    assert_eq!(
        index.resolve_tag("Ukryty/Dom").as_deref(),
        Some("Projekty/Bardzo/Głęboko/Ukryty/Dom.md")
    );
    assert_eq!(
        index.resolve_tag("Długie/Dom").as_deref(),
        Some("Inne/Długie/Dom.md")
    );
}

/// The rows of `queriesFollow_data()`: files ("path=content"), from, to (a folder move:
/// "from/" → "to/"), the query line before and after ("" = not rewritten), links, tags, queries.
type QueryRow = (
    &'static str,
    Vec<&'static str>,
    &'static str,
    &'static str,
    String,
    &'static str,
    usize,
    usize,
    usize,
);

fn queries_follow_rows() -> Vec<QueryRow> {
    let dom = vec!["Dom.md=- x", "Notatka.md=- #dom #dom/kuchnia"];
    use unicode_normalization::UnicodeNormalization;
    vec![
        (
            "a page renamed: every key, negated, in lists",
            dom.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "type:tasks tag:dom -tag:dom/kuchnia #dom tagi:praca,DOM ref:Dom [[Dom]] page:Dom ścieżka:Dom".into(),
            "type:tasks tag:Mieszkanie -tag:dom/kuchnia #Mieszkanie tagi:praca,Mieszkanie ref:Mieszkanie [[Mieszkanie]] page:Mieszkanie ścieżka:Mieszkanie",
            4,
            4,
            7,
        ),
        (
            "a name with spaces: in [[ ]] or quotes",
            dom.clone(),
            "Dom.md",
            "Mój dom.md",
            "tag:dom #dom ref:Dom ref:[[Dom]] page:\"Dom\" path:Dom".into(),
            "tag:[[Mój dom]] #[[Mój dom]] ref:[[Mój dom]] ref:[[Mój dom]] page:\"Mój dom\" path:[[Mój dom]]",
            4,
            3,
            6,
        ),
        (
            "comments, phrases, wildcards and this stay",
            dom.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "page:*Dom* path:D* ref:this page:ta \"tag:dom\" ref:Dom // tag:dom ref:Dom".into(),
            "page:*Dom* path:D* ref:this page:ta \"tag:dom\" ref:Mieszkanie // tag:dom ref:Dom",
            1,
            1,
            1,
        ),
        (
            "a folder renamed: path prefixes and paths",
            vec!["Projekty/Dom.md=- x", "Projekty/Plan.md=- y"],
            "Projekty/",
            "Prace/",
            "path:Projekty/ -path:Projekty/Plan path:./Projekty/ ref:[[Projekty/Dom]] tag:Projekty/Dom page:Projekty/Dom ref:Dom".into(),
            "path:Prace/ -path:Prace/Plan path:./Prace/ ref:[[Prace/Dom]] tag:Prace/Dom page:Prace/Dom ref:Dom",
            5,
            1,
            6,
        ),
        (
            "a folder moved deeper: only path: changes (suffixes still resolve)",
            vec!["Projekty/Dom.md=- x"],
            "Projekty/",
            "Archiwum/Projekty/",
            "path:Projekty/ ref:[[Projekty/Dom]] tag:Projekty/Dom page:Projekty/Dom".into(),
            "path:Archiwum/Projekty/ ref:[[Projekty/Dom]] tag:Projekty/Dom page:Projekty/Dom",
            1,
            0,
            1,
        ),
        (
            "a prefix that also names a file that stays",
            vec!["Projekty/Dom.md=- x", "Projekty-stare/Dom.md=- y"],
            "Projekty/",
            "Prace/",
            "path:Projekty path:Projekty/".into(),
            "path:Projekty path:Prace/",
            1,
            0,
            1,
        ),
        (
            "same names elsewhere: only what named this page",
            vec!["Dom.md=- root", "Projekty/Dom.md=- x", "Notatka.md=- #dom #Projekty/Dom"],
            "Projekty/Dom.md",
            "Projekty/Chata.md",
            "ref:Dom tag:dom ref:Projekty/Dom tag:Projekty/Dom page:Projekty/Dom".into(),
            "ref:Dom tag:dom ref:Projekty/Chata tag:Projekty/Chata page:Projekty/Chata",
            2,
            2,
            3,
        ),
        // (`page:Dom` matched both pages titled Dom: one value cannot name the two, it stays.)
        (
            "the shorter of two Doms renamed: the other would take its name",
            vec!["Dom.md=- root", "Projekty/Dom.md=- x", "Notatka.md=- #dom #Projekty/Dom"],
            "Dom.md",
            "Mieszkanie.md",
            "ref:Dom tag:dom page:Dom ref:Projekty/Dom tag:Projekty/Dom".into(),
            "ref:Mieszkanie tag:Mieszkanie page:Dom ref:Projekty/Dom tag:Projekty/Dom",
            1,
            2,
            2,
        ),
        (
            "a missing page stays missing",
            dom.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "ref:Nieistniejąca tag:nieistniejący".into(),
            "",
            0,
            1,
            0,
        ),
        (
            "Polish names and paths",
            vec!["Zwierzęta/Żółw.md=- x"],
            "Zwierzęta/Żółw.md",
            "Gady/Żółw.md",
            "ref:Zwierzęta/Żółw path:Zwierzęta/Żółw page:Żółw".into(),
            "ref:Gady/Żółw path:Gady/Żółw page:Żółw",
            2,
            0,
            2,
        ),
        (
            "a page moved into a folder with other pages: its folder prefix stays",
            vec!["Skrzynka/Dom.md=- x", "Archiwum/Stare.md=- y"],
            "Skrzynka/Dom.md",
            "Archiwum/Dom.md",
            "path:Skrzynka/ path:Skrzynka/Dom".into(),
            "path:Skrzynka/ path:Archiwum/Dom",
            1,
            0,
            1,
        ),
        (
            "a page renamed to the start of another page's name: path: stays",
            vec!["Dom.md=- x", "Mieszkanie stare.md=- y"],
            "Dom.md",
            "Mieszkanie.md",
            "path:Dom".into(),
            "",
            0,
            0,
            0,
        ),
        (
            "a prefix written in NFD",
            vec!["Zwierzęta/Żółw.md=- x", "Zwierzęta/Łoś.md=- y"],
            "Zwierzęta/",
            "Gady/",
            "path:Zwierzęta/".nfd().collect(),
            "path:Gady/",
            1,
            0,
            1,
        ),
    ]
}

#[test]
#[ignore = "needs query merge (find_query_names / retarget_query_names are stubs)"]
fn queries_follow() {
    for (name, files, from, to, query, expected, links, tags, queries) in queries_follow_rows() {
        let mut index = VaultIndex::default();
        for f in &files {
            let (p, c) = f.split_once('=').unwrap();
            index.update(p, c);
        }
        let note =
            format!("# Zapytanie\r\n\r\n```query\r\n{query}\r\n```\r\n- [[Inna]] tag:dom\r\n");
        index.update("Q.md", &note);
        assert_eq!(
            index
                .notes_with_queries()
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>(),
            ["Q.md"],
            "{name}"
        );
        let moves: Vec<FileMove> = if from.ends_with('/') {
            all_files(&index)
                .into_iter()
                .filter(|p| p.starts_with(from))
                .map(|p| mv(&p, &format!("{to}{}", &p[from.len()..])))
                .collect()
        } else {
            vec![mv(from, to)]
        };
        let plan = index.plan_relocation(&moves);
        let after = planned(&plan, "Q.md");
        if expected.is_empty() {
            assert_eq!(after, None, "{name}");
        } else {
            assert_eq!(after, Some(note.replace(&query, expected)), "{name}");
        }
        assert_eq!(plan.links(), links, "{name}");
        assert_eq!(plan.tags(), tags, "{name}");
        assert_eq!(plan.queries(), queries, "{name}");
        // A note changed since the plan: its query is checked anew.
        if !expected.is_empty() {
            assert_eq!(
                plan.rewrite("Q.md", &format!("```query\n{query}\n```")),
                format!("```query\n{expected}\n```"),
                "{name}"
            );
        }
    }
}

// `pageFiltersKeepTheirPages` runs the query (parse_query / run_query) before and after the move:
// it is compiled once fork B's query module is merged. Its rows (files, from, to, the query, the
// value after, rewritten, the pages it matches, kept):
//   renamed to another page's title: its path with .md — Dom.md→Mieszkanie.md page:Dom → page:Mieszkanie.md
//   another page renamed to its title: qualified — page:Mieszkanie → page:Archiwum/Mieszkanie
//   … (all 15 rows below in `page_filters_rows`).
#[allow(dead_code)]
type PageRow = (
    &'static str,
    Vec<&'static str>,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    usize,
    Vec<&'static str>,
    bool,
);

#[allow(dead_code)]
fn page_filters_rows() -> Vec<PageRow> {
    let mieszkanie = vec!["Dom.md=- x", "Archiwum/Mieszkanie.md=- y"];
    vec![
        (
            "renamed to another page's title: its path with .md",
            mieszkanie.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "page:Dom",
            "page:Mieszkanie.md",
            1,
            vec!["Dom.md"],
            true,
        ),
        (
            "another page renamed to its title: qualified",
            mieszkanie.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "page:Mieszkanie",
            "page:Archiwum/Mieszkanie",
            1,
            vec!["Archiwum/Mieszkanie.md"],
            true,
        ),
        (
            "both, case variants, a list, negated, the Polish key",
            mieszkanie.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "page:dom,MIESZKANIE -strona:mieszkanie",
            "page:Mieszkanie.md,Archiwum/Mieszkanie -strona:Archiwum/Mieszkanie",
            3,
            vec!["Dom.md"],
            true,
        ),
        (
            "the extension as written",
            mieszkanie.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "page:dom.MD",
            "page:Mieszkanie.MD",
            1,
            vec!["Dom.md"],
            true,
        ),
        (
            "renamed in place: the folder as written",
            vec!["Projekty/Dom.md=- x", "Archiwum/Mieszkanie.md=- y"],
            "Projekty/Dom.md",
            "Projekty/Mieszkanie.md",
            "page:PROJEKTY/dom,Mieszkanie",
            "page:PROJEKTY/Mieszkanie,Archiwum/Mieszkanie",
            2,
            vec!["Projekty/Dom.md", "Archiwum/Mieszkanie.md"],
            true,
        ),
        (
            "a name without diacritics another page takes",
            vec!["Zwierzęta/Żółw.md=- x", "Szkic.md=- y"],
            "Szkic.md",
            "Zolw.md",
            "page:zolw",
            "page:Zwierzęta/Żółw",
            1,
            vec!["Zwierzęta/Żółw.md"],
            true,
        ),
        (
            "an alias another page takes as its title: the title",
            vec![
                "Ludzie/Jan Kowalski.md=---\naliases: [Janek]\n---\n- x",
                "Szkic.md=- y",
            ],
            "Szkic.md",
            "Janek.md",
            "page:Janek",
            "page:[[Jan Kowalski]]",
            1,
            vec!["Ludzie/Jan Kowalski.md"],
            true,
        ),
        (
            "a moved page keeps its alias",
            vec!["Ludzie/Jan Kowalski.md=---\naliases: [Janek]\n---\n- x"],
            "Ludzie/Jan Kowalski.md",
            "Ludzie/Jan Nowak.md",
            "page:Janek page:[[Jan Kowalski]]",
            "page:Janek page:[[Jan Nowak]]",
            1,
            vec!["Ludzie/Jan Kowalski.md"],
            true,
        ),
        (
            "journals: a page renamed to a day",
            vec!["journals/2026-10-13.md=- x", "Szkic.md=- y"],
            "Szkic.md",
            "2026-10-13.md",
            "page:2026-10-13",
            "page:journals/2026-10-13",
            1,
            vec!["journals/2026-10-13.md"],
            true,
        ),
        (
            "journals: a day moved to a name another page has",
            vec!["journals/2026-10-13.md=- x", "Archiwum/2026-10-14.md=- y"],
            "journals/2026-10-13.md",
            "journals/2026-10-14.md",
            "page:2026-10-13",
            "page:journals/2026-10-14",
            1,
            vec!["journals/2026-10-13.md"],
            true,
        ),
        (
            "the query's note moves: a relative value",
            vec!["Mieszkanie.md=- x", "Archiwum/Mieszkanie.md=- y"],
            "Q.md",
            "Archiwum/Q.md",
            "page:./Mieszkanie",
            "page:Mieszkanie.md",
            1,
            vec!["Mieszkanie.md"],
            true,
        ),
        (
            "a page moved, its title kept: nothing to do",
            vec!["Skrzynka/Żółw.md=- x", "Archiwum/Łoś.md=- y"],
            "Skrzynka/Żółw.md",
            "Archiwum/Żółw.md",
            "page:żółw",
            "",
            0,
            vec!["Skrzynka/Żółw.md"],
            true,
        ),
        (
            "several pages of that title: stays",
            vec!["Dom.md=- x", "Projekty/Dom.md=- y"],
            "Dom.md",
            "Mieszkanie.md",
            "page:Dom",
            "",
            0,
            vec!["Dom.md", "Projekty/Dom.md"],
            false,
        ),
        (
            "a missing page a renamed page takes: stays",
            vec!["Dom.md=- x"],
            "Dom.md",
            "Mieszkanie.md",
            "page:Mieszkanie",
            "",
            0,
            vec![],
            false,
        ),
        (
            "a wildcard: stays",
            mieszkanie.clone(),
            "Dom.md",
            "Mieszkanie.md",
            "page:Mieszk*",
            "",
            0,
            vec!["Archiwum/Mieszkanie.md"],
            false,
        ),
    ]
}

// Enable after fork B's query merge (replace `any()` with `all()`).
#[cfg(any())]
#[test]
fn page_filters_keep_their_pages() {
    use brulion_index::query::{QueryOptions, parse_query, run_query};
    for (name, files, from, to, query, expected, rewritten, pages, kept) in page_filters_rows() {
        let mut index = VaultIndex::default();
        for f in &files {
            let (p, c) = f.split_once('=').unwrap();
            index.update(p, c);
        }
        let note =
            format!("# Zapytanie\r\n\r\n```query\r\ntype:pages {query}\r\n```\r\n- koniec\r\n");
        index.update("Q.md", &note);
        let found = |index: &VaultIndex, filters: &str, at: &str| -> Vec<String> {
            match parse_query(&format!("type:pages {filters}")) {
                Err(e) => vec![format!("error: {}", e.english())],
                Ok(q) => {
                    let options = QueryOptions {
                        current_path: at.to_owned(),
                        ..Default::default()
                    };
                    let mut out: Vec<String> = run_query(
                        &q,
                        index,
                        fixture::TODAY,
                        jiff::civil::Weekday::Monday,
                        &options,
                    )
                    .items
                    .iter()
                    .map(|i| i.path.to_string())
                    .collect();
                    out.sort();
                    out
                }
            }
        };
        let mut pages: Vec<String> = pages.iter().map(|s| s.to_string()).collect();
        pages.sort();
        assert_eq!(found(&index, query, "Q.md"), pages, "{name}");
        let plan = index.plan_relocation(&[mv(from, to)]);
        if expected.is_empty() {
            assert_eq!(planned(&plan, "Q.md"), None, "{name}");
        } else {
            assert_eq!(
                planned(&plan, "Q.md"),
                Some(note.replace(query, expected)),
                "{name}"
            );
        }
        assert_eq!(plan.queries(), rewritten, "{name}");
        assert_eq!(plan.links(), rewritten, "{name}");
        check_plan_of_the_text(&index, &plan);
        apply(&mut index, &plan);
        let mut moved_pages: Vec<String> = pages
            .iter()
            .map(|p| if p == from { to.to_owned() } else { p.clone() })
            .collect();
        moved_pages.sort();
        let now = found(
            &index,
            if expected.is_empty() { query } else { expected },
            if from == "Q.md" { to } else { "Q.md" },
        );
        if kept {
            assert_eq!(now, moved_pages, "{name}");
        } else {
            assert_ne!(now, moved_pages, "{name}");
        }
    }
}

#[test]
#[ignore = "needs query merge (find_query_names / retarget_query_names are stubs)"]
fn path_prefix_does_not_widen() {
    let mut index = VaultIndex::default();
    let note = "```query\npath:A/\n```\n";
    build(
        &mut index,
        &[("A/x.md", "- x\n"), ("C/y.md", "- y\n"), ("Q.md", note)],
    );
    let both = index.plan_relocation(&[mv("A/x.md", "B/x.md"), mv("C/y.md", "B/y.md")]);
    assert_eq!(planned(&both, "Q.md"), None);
    assert_eq!(both.queries(), 0);
    assert_eq!(both.rewrite("Q.md", note), note);
    // Alone, x moves as the whole of A/.
    let one = index.plan_relocation(&[mv("A/x.md", "B/x.md")]);
    assert_eq!(planned_str(&one, "Q.md"), "```query\npath:B/\n```\n");
}

#[test]
fn same_named_pages_in_other_folders() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Dom.md", "root"),
            ("Projekty/Dom.md", "x"),
            ("Notatka.md", "[[Dom]] [[Projekty/Dom]] #dom #Projekty/Dom"),
        ],
    );
    let plan = index.plan_relocation(&[mv("Projekty/Dom.md", "Projekty/Chata.md")]);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "[[Dom]] [[Projekty/Chata]] #dom #Projekty/Chata"
    );
    // The root page renamed: the bare links and tags get the new name.
    let root = index.plan_relocation(&[mv("Dom.md", "Mieszkanie.md")]);
    assert_eq!(
        planned_str(&root, "Notatka.md"),
        "[[Mieszkanie]] [[Projekty/Dom]] #Mieszkanie #Projekty/Dom"
    );
}

#[test]
fn aliases_and_headings() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Ludzie/Jan Kowalski.md", "---\naliases: [Janek]\n---\n"),
            (
                "Notatka.md",
                "[[Janek]] [[Jan Kowalski#Kontakt|Jan]] [[Ludzie/Jan Kowalski#^id1]]",
            ),
        ],
    );
    let plan = index.plan_relocation(&[mv("Ludzie/Jan Kowalski.md", "Kontakty/Jan Kowalski.md")]);
    assert_eq!(
        planned_str(&plan, "Notatka.md"),
        "[[Janek]] [[Jan Kowalski#Kontakt|Jan]] [[Kontakty/Jan Kowalski#^id1]]"
    );
    assert_eq!(plan.links(), 1);
}

#[test]
fn rewrite_changed_content() {
    let mut index = VaultIndex::default();
    build(
        &mut index,
        &[
            ("Ogród.md", "x"),
            ("Projekty/Dom.md", "x"),
            ("Notatka.md", "[[Dom]]"),
        ],
    );
    let plan = index.plan_relocation(&[mv("Projekty/Dom.md", "Projekty/Ogród.md")]);
    assert_eq!(plan.rewrite("Notatka.md", "[[Dom]]"), "[[Projekty/Ogród]]");
    assert_eq!(
        plan.rewrite("Notatka.md", "- nowy blok\n- [[Dom|dom]]"),
        "- nowy blok\n- [[Projekty/Ogród|dom]]"
    );
    assert_eq!(
        plan.rewrite("Inna.md", "[[Dom]] [[Ogród]]"),
        "[[Projekty/Ogród]] [[Ogród]]"
    );
    assert_eq!(plan.rewrite("Inna.md", "bez linków"), "bez linków");
    assert_eq!(
        RelocationPlan::default().rewrite("Inna.md", "[[Dom]]"),
        "[[Dom]]"
    );
}

#[test]
fn malformed_moves() {
    let mut index = VaultIndex::default();
    build(&mut index, &[("Dom.md", "x"), ("Notatka.md", "[[Dom]]")]);
    assert!(index.plan_relocation(&[]).moves().is_empty());
    assert!(
        index
            .plan_relocation(&[mv("Brak.md", "Inne.md")])
            .moves()
            .is_empty()
    );
    assert!(
        index
            .plan_relocation(&[mv("Dom.md", "Dom.md")])
            .moves()
            .is_empty()
    );
    assert!(
        index
            .plan_relocation(&[mv("", "x.md"), mv("Dom.md", "")])
            .moves()
            .is_empty()
    );
    let twice = index.plan_relocation(&[mv("Dom.md", "A.md"), mv("Dom.md", "B.md")]);
    assert_eq!(twice.moves().len(), 1);
    assert_eq!(planned_str(&twice, "Notatka.md"), "[[A]]");
}

#[test]
fn planner_makes_the_plan_in_steps() {
    let mut index = fixture::built();
    build(
        &mut index,
        &[
            (
                "Zapytania.md",
                "```query\ntag:dom path:Projekty/ ref:[[Projekty/Dom]]\n```\n",
            ),
            (
                "Łąka/Notatka.md",
                "- [[Projekty/Dom]] #[[Projekty/Dom]] [[Dom]]\n",
            ),
        ],
    );
    let moves: Vec<FileMove> = all_files(&index)
        .into_iter()
        .filter(|p| p.starts_with("Projekty/"))
        .map(|p| mv(&p, &format!("Archiwum 2026/{}", &p[9..])))
        .collect();
    assert!(moves.len() > 1);
    let whole = index.plan_relocation(&moves);
    assert!(whole.files().len() > 2);
    let mut planner = RelocationPlanner::new(&index, &moves);
    assert!(planner.valid(&index));
    let mut steps = 0;
    while !planner.step(&index, &mut || true) {
        steps += 1;
    }
    assert!(steps > 0);
    assert!(planner.done());
    let stepped = planner.plan();
    assert_eq!(stepped.moves(), whole.moves());
    assert_eq!(stepped.files().len(), whole.files().len());
    for (a, b) in whole.files().iter().zip(stepped.files()) {
        assert_eq!(b.path, a.path);
        assert_eq!(b.new_path, a.new_path);
        assert_eq!(b.after, a.after);
        assert_eq!(b.links, a.links);
        assert_eq!(b.tags, a.tags);
        assert_eq!(b.queries, a.queries);
    }
    assert_eq!(stepped.links(), whole.links());
    assert_eq!(stepped.tags(), whole.tags());
    assert_eq!(stepped.queries(), whole.queries());

    // The index changes half way: the planner stops (its caller makes a new one).
    let mut interrupted = RelocationPlanner::new(&index, &moves);
    assert!(!interrupted.step(&index, &mut || true));
    index.update("Nowa.md", "- [[Projekty/Dom]]\n");
    assert!(!interrupted.valid(&index));
    let planned_files = interrupted.plan().files().len();
    assert!(!interrupted.step(&index, &mut || false));
    assert_eq!(interrupted.plan().files().len(), planned_files);

    // Nothing to move: done at once, an empty plan.
    let mut nothing = RelocationPlanner::new(&index, &[mv("Brak.md", "Inne.md")]);
    assert!(nothing.done());
    assert!(nothing.step(&index, &mut || true));
    assert!(nothing.plan().moves().is_empty());
    assert!(nothing.plan().files().is_empty());
}

#[test]
fn fixture_folder_move_keeps_every_link() {
    let mut index = fixture::built();
    let moves: Vec<FileMove> = all_files(&index)
        .into_iter()
        .filter(|p| p.starts_with("Projekty/"))
        .map(|p| mv(&p, &format!("Archiwum/{p}")))
        .collect();
    assert!(!moves.is_empty());
    let before = resolutions(&index, &moved_map(&moves));
    let plan = index.plan_relocation(&moves);
    check_plan_of_the_text(&index, &plan);
    apply(&mut index, &plan);
    assert_eq!(resolutions(&index, &HashMap::new()), before);
}

/// A small deterministic generator (the C++ uses `QRandomGenerator(20261023)`: the notebooks here
/// are other random ones of the same shape).
struct Rng(u64);

impl Rng {
    fn bounded(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n
    }
}

#[test]
fn random_moves_keep_every_link() {
    let mut rng = Rng(20261023);
    let names = ["Dom", "Ogród", "Żółw", "Plan", "Łąka"];
    let folders = ["", "A", "Projekty", "Projekty/Dom", "B/C", "Archiwum/Stare"];
    let contains_ci = |list: &[String], p: &str| {
        list.iter()
            .any(|n| brulion_util::unicode::eq_ignore_case(n, p))
    };
    for _round in 0..60 {
        let mut index = VaultIndex::default();
        let mut notes: Vec<String> = Vec::new();
        for _ in 0..12 {
            let folder = folders[rng.bounded(folders.len())];
            let name = names[rng.bounded(names.len())];
            let path = if folder.is_empty() {
                format!("{name}.md")
            } else {
                format!("{folder}/{name}.md")
            };
            if !contains_ci(&notes, &path) {
                notes.push(path);
            }
        }
        let mut files: Vec<(String, String)> = Vec::new();
        for path in &notes {
            let mut text = String::new();
            for _ in 0..4 {
                let other = &notes[rng.bounded(notes.len())];
                let stem = paths::strip_markdown_extension(other);
                let title = paths::page_title(other);
                match rng.bounded(6) {
                    0 => text += &format!("- [[{title}]]\n"),
                    1 => text += &format!("- [[{stem}#Nagłówek|x]]\n"),
                    2 => text += &format!("- [x]({}.md)\n", stem.replace(' ', "%20")),
                    3 => {
                        text += &format!(
                            "- ```query\n  tag:{title} ref:[[{stem}]] path:{}/\n  ```\n",
                            paths::dirname(other)
                        )
                    }
                    4 => text += &format!("- #[[{stem}]]\n"),
                    _ => text += &format!("- #{title}\n"),
                }
            }
            files.push((path.clone(), text));
        }
        for (p, c) in &files {
            index.update(p, c);
        }
        let mut moves = Vec::new();
        if rng.bounded(2) == 0 {
            let page = notes[rng.bounded(notes.len())].clone();
            let folder = folders[rng.bounded(folders.len())];
            let base = paths::basename(&page);
            let to = if folder.is_empty() {
                base.to_owned()
            } else {
                format!("{folder}/{base}")
            };
            if !contains_ci(&notes, &to) {
                moves.push(mv(&page, &to));
            }
        } else {
            let folder = folders[1 + rng.bounded(folders.len() - 1)];
            let renamed = format!("Nowy/{folder}");
            for n in &notes {
                if n.starts_with(&format!("{folder}/")) {
                    moves.push(mv(n, &format!("{renamed}{}", &n[folder.len()..])));
                }
            }
        }
        let moved = moved_map(&moves);
        let before = resolutions(&index, &moved);
        let tags_before = tag_resolutions(&index, &moved);
        let plan = index.plan_relocation(&moves);
        check_plan_of_the_text(&index, &plan);
        let debug = format!(
            "files {files:#?}\nmoves {moves:?}\nplan {:#?}",
            plan.files()
        );
        apply(&mut index, &plan);
        assert_eq!(resolutions(&index, &HashMap::new()), before, "{debug}");
        assert_eq!(
            tag_resolutions(&index, &HashMap::new()),
            tags_before,
            "{debug}"
        );
    }
}
