//! `ChatLineage` edge cases: cycles, self-links, missing parents, chains deeper than
//! `MAX_DEPTH`, side chats, Polish titles in any letter case, and cache invalidation.

use brulion_app_chats::host::NotebookHost;
use brulion_app_chats::lineage::{
    ChatLineage, MAX_DEPTH, is_conversation_path, resolve_conversation_target, written_links,
};
use brulion_app_chats::testing::FakeChatHost;

const ROOT: &str = "AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż.md";

fn page(parent: Option<&str>, side: Option<&str>) -> String {
    let mut fm = String::new();
    if let Some(p) = parent {
        fm.push_str(&format!("parent: \"{p}\"\n"));
    }
    if let Some(s) = side {
        fm.push_str(&format!("side: \"{s}\"\n"));
    }
    if fm.is_empty() {
        "- 🧑 Cześć\n".to_owned()
    } else {
        format!("---\n{fm}---\n- 🧑 Cześć\n")
    }
}

fn link(path: &str) -> String {
    format!("[[{}]]", path.strip_suffix(".md").unwrap_or(path))
}

fn chat(n: usize) -> String {
    format!("AI/2026-12-16 Łańcuch {n} źdźbło.md")
}

#[test]
fn written_links_read_every_spelling_of_a_link() {
    for (fm, want) in [
        ("parent: \"[[AI/Zażółć]]\"", "AI/Zażółć"),
        ("parent: '[[AI/Zażółć|Gęś]]'", "AI/Zażółć"),
        ("parent: \"[[AI/Zażółć#Nagłówek ąę]]\"", "AI/Zażółć"),
        ("parent: AI/Zażółć gęślą", "AI/Zażółć gęślą"),
        ("Parent: \"  [[ AI/Jaźń ]]  \"", "AI/Jaźń"),
        ("parent: \"\"", ""),
        ("parent: \"[[\"", "[["),
        ("parent: \"[[]]\"", ""),
    ] {
        let content = format!("---\n{fm}\n---\n- 🧑 Cześć\n");
        assert_eq!(written_links(&content).parent, want, "{fm}");
    }
    let both = "---\nside: \"[[AI/Gospodarz ąę]]\"\nparent: \"[[AI/Rodzic]]\"\n---\n";
    let links = written_links(both);
    assert_eq!(links.parent, "AI/Rodzic");
    assert_eq!(links.side, "AI/Gospodarz ąę");
    // No frontmatter, unclosed frontmatter, or links only in the body give nothing.
    for content in [
        "",
        "- 🧑 parent: [[AI/Zażółć]]\n",
        "---\nparent: \"[[AI/Zażółć]]\"\n",
    ] {
        let links = written_links(content);
        assert!(
            links.parent.is_empty() && links.side.is_empty(),
            "{content:?}"
        );
    }
}

#[test]
fn conversation_paths_and_targets_with_polish_names() {
    assert!(is_conversation_path(ROOT));
    assert!(is_conversation_path("ai/zażółć.MD"));
    assert!(!is_conversation_path("AI/Zażółć.txt"));
    assert!(!is_conversation_path(
        "Rozmowa/Zażółć gęślą jaźń ąćęłńóśźż.md"
    ));
    assert!(!is_conversation_path("AIX/Zażółć.md"));
    assert!(!is_conversation_path(""));

    let mut host = FakeChatHost::new();
    host.write(ROOT, &page(None, None)).unwrap();
    host.write("Rozmowa/Zażółć gęślą jaźń ąćęłńóśźż.md", "x")
        .unwrap();
    for target in [
        ROOT,
        "AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż",
        "ai/2026-12-16 ZAŻÓŁĆ GĘŚLĄ JAŹŃ ĄĆĘŁŃÓŚŹŻ",
        "2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż",
        "  AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż.md  ",
    ] {
        assert_eq!(resolve_conversation_target(target, &host), ROOT, "{target}");
    }
    for target in [
        "",
        "  ",
        "Rozmowa/Zażółć gęślą jaźń ąćęłńóśźż",
        "AI/Nie ma",
        "Zażółć",
    ] {
        assert_eq!(resolve_conversation_target(target, &host), "", "{target}");
    }
}

#[test]
fn self_links_missing_parents_and_notes_outside_ai_are_no_parents() {
    let mut host = FakeChatHost::new();
    host.write(ROOT, &page(Some(&link(&ROOT.to_uppercase())), None))
        .unwrap();
    let orphan = "AI/2026-12-16 Sierota ąę.md";
    host.write(
        orphan,
        &page(Some("[[AI/Nie istnieje]]"), Some("[[AI/Też nie]]")),
    )
    .unwrap();
    let outsider = "AI/2026-12-16 Z zewnątrz.md";
    host.write(outsider, &page(Some("[[Notatki/Zażółć]]"), None))
        .unwrap();
    host.write("Notatki/Zażółć.md", "x").unwrap();
    // A note outside AI/ that names a parent is no sub-conversation.
    host.write("Notatki/Dziecko.md", &page(Some(&link(ROOT)), None))
        .unwrap();

    let mut lineage = ChatLineage::new();
    for path in [ROOT, orphan, outsider] {
        assert_eq!(lineage.parent_of(path, &host), "", "{path}");
        assert_eq!(lineage.depth(path, &host), 0, "{path}");
        assert_eq!(lineage.side_of(path, &host), "", "{path}");
    }
    assert!(lineage.children_of(ROOT, &host).is_empty());
    assert!(!lineage.is_descendant(ROOT, ROOT, &host));
    assert!(!lineage.is_descendant("", ROOT, &host));
    assert!(!lineage.is_descendant(ROOT, "", &host));
    assert_eq!(lineage.parent_of("", &host), "");
    assert_eq!(lineage.depth("", &host), 0);
}

#[test]
fn cycles_end_depth_and_descent_checks() {
    let a = "AI/2026-12-16 Ąą.md";
    let b = "AI/2026-12-16 Ćć.md";
    let c = "AI/2026-12-16 Ęę.md";
    let x = "AI/2026-12-16 Obca.md";
    let mut host = FakeChatHost::new();
    host.write(a, &page(Some(&link(c)), None)).unwrap();
    host.write(b, &page(Some(&link(a)), None)).unwrap();
    host.write(c, &page(Some(&link(b)), None)).unwrap();
    host.write(x, &page(None, None)).unwrap();

    let mut lineage = ChatLineage::new();
    // Every walk stops: the depth is bounded, and only members of the loop descend from it.
    for p in [a, b, c] {
        assert!(lineage.depth(p, &host) <= MAX_DEPTH + 1, "{p}");
        assert!(!lineage.is_descendant(p, x, &host));
        assert!(!lineage.is_descendant(x, p, &host));
    }
    assert!(lineage.is_descendant(b, a, &host));
    assert!(lineage.is_descendant(c, a, &host));
    assert_eq!(lineage.children_of(a, &host), vec![b.to_owned()]);

    // A two-node loop in different letter cases.
    let mut host = FakeChatHost::new();
    host.write(a, &page(Some(&link(&b.to_uppercase())), None))
        .unwrap();
    host.write(b, &page(Some(&link(&a.to_lowercase())), None))
        .unwrap();
    let mut lineage = ChatLineage::new();
    assert_eq!(lineage.parent_of(a, &host), b);
    assert_eq!(lineage.parent_of(&b.to_uppercase(), &host), a);
    assert_eq!(lineage.depth(a, &host), 2);
    assert!(!lineage.is_descendant(x, a, &host));
}

#[test]
fn deep_chains_count_to_the_cap_and_descend_all_the_way() {
    let mut host = FakeChatHost::new();
    let n = MAX_DEPTH + 4;
    host.write(&chat(0), &page(None, None)).unwrap();
    for i in 1..=n {
        host.write(&chat(i), &page(Some(&link(&chat(i - 1))), None))
            .unwrap();
    }
    let mut lineage = ChatLineage::new();
    for i in 0..=n {
        let depth = lineage.depth(&chat(i), &host);
        assert_eq!(depth, i.min(MAX_DEPTH + 2), "{i}");
        assert!(depth >= i.min(MAX_DEPTH + 1));
    }
    assert!(lineage.is_descendant(&chat(n), &chat(0), &host));
    assert!(!lineage.is_descendant(&chat(0), &chat(n), &host));
    assert_eq!(lineage.children_of(&chat(2), &host), vec![chat(3)]);
    assert_eq!(
        lineage.running_children(&chat(2), &host, |p| p == chat(3)),
        1
    );
}

#[test]
fn side_chats_and_children_sorted_with_polish_titles() {
    let mut host = FakeChatHost::new();
    host.write(ROOT, &page(None, None)).unwrap();
    let kids = [
        "AI/2026-12-16 Żaba.md",
        "AI/2026-12-16 Ąbecadło.md",
        "AI/2026-12-16 Zebra.md",
    ];
    for k in kids {
        host.write(k, &page(Some(&link(ROOT)), None)).unwrap();
    }
    let side = "AI/2026-12-16 Na marginesie ąę.md";
    host.write(side, &page(None, Some(&link(&ROOT.to_lowercase()))))
        .unwrap();

    let mut lineage = ChatLineage::new();
    let mut sorted: Vec<String> = kids.iter().map(|s| (*s).to_owned()).collect();
    sorted.sort();
    assert_eq!(lineage.children_of(ROOT, &host), sorted);
    assert_eq!(lineage.children_of(&ROOT.to_uppercase(), &host), sorted);
    assert_eq!(lineage.side_of(side, &host), ROOT);
    assert_eq!(lineage.sides_of(ROOT, &host), vec![side.to_owned()]);
    assert_eq!(lineage.parent_of(side, &host), "");
    let rows = lineage.side_chat_rows(ROOT, &host, |_, _| ("Na marginesie".into(), "idle".into()));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].messages, 1);
    let rows = lineage.children_rows(ROOT, &host, |p, _| {
        (
            p.to_owned(),
            String::new(),
            String::new(),
            "idle".into(),
            false,
        )
    });
    assert_eq!(rows.len(), 3);
}

#[test]
fn changes_outside_ai_keep_the_cache_and_conversation_changes_rebuild_it() {
    let child = "AI/2026-12-16 Dziecko ąę.md";
    let mut host = FakeChatHost::new();
    host.write(ROOT, &page(None, None)).unwrap();
    host.write(child, &page(None, None)).unwrap();
    let mut lineage = ChatLineage::new();
    assert_eq!(lineage.parent_of(child, &host), "");
    let rev = lineage.revision();

    host.write(child, &page(Some(&link(ROOT)), None)).unwrap();
    lineage.on_files_changed(&["Notatki/Zażółć.md".to_owned()]);
    assert_eq!(lineage.revision(), rev);
    // (Still the cached answer.)
    assert_eq!(lineage.parent_of(child, &host), "");

    lineage.on_files_changed(&[child.to_owned()]);
    assert!(lineage.revision() > rev);
    assert_eq!(lineage.parent_of(child, &host), ROOT);

    // The parent renamed: the child's link no longer resolves until it is rewritten.
    let renamed = "AI/2026-12-16 Gęś po zmianie.md";
    host.rename(ROOT, renamed).unwrap();
    lineage.on_files_changed(&[]);
    assert_eq!(lineage.parent_of(child, &host), "");
    host.write(child, &page(Some(&link(renamed)), None))
        .unwrap();
    lineage.on_files_changed(&[ROOT.to_owned(), renamed.to_owned()]);
    assert_eq!(lineage.parent_of(child, &host), renamed);
    assert!(lineage.children_of(ROOT, &host).is_empty());
}
