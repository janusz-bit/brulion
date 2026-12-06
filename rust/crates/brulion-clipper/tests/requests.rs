//! Clip requests (`tst_clipper`: requests, requestValuesAreCleaned, tagTexts, links).

use brulion_clipper::{
    ClipKind, MAX_HTML_CHARS, MAX_META_CHARS, MAX_TEMPLATE_CHARS, MAX_URL_CHARS, PlaceKind,
    checked_folder, checked_link_url, checked_page_path, checked_web_url, clean_line, clean_tags,
    parse_clip_request, tag_text,
};
use brulion_qtjson::{Object, Value, parse};
use proptest::prelude::*;

/// `QJsonDocument::fromJson(json).object()`.
fn object(json: &[u8]) -> Object {
    match parse(json) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

fn obj(members: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (key, value) in members {
        o.insert(key, value);
    }
    o
}

#[test]
fn requests() {
    let long_html = format!("{{\"html\":\"{}\"}}", "a".repeat(MAX_HTML_CHARS + 1));
    let long_template = format!(
        "{{\"template\":{{\"text\":\"{}\"}}}}",
        "a".repeat(MAX_TEMPLATE_CHARS + 1)
    );
    // (name, json, code ("" = accepted), field)
    let rows: Vec<(&str, String, &str, &str)> = vec![
        ("minimal", "{}".into(), "", ""),
        (
            "article",
            r#"{"kind":"article","url":"https://a.pl/x","html":"<p>x</p>"}"#.into(),
            "",
            "",
        ),
        (
            "unknown kind",
            r#"{"kind":"video"}"#.into(),
            "bad_kind",
            "kind",
        ),
        (
            "kind not a string",
            r#"{"kind":3}"#.into(),
            "bad_kind",
            "kind",
        ),
        (
            "title not a string",
            r#"{"title":["x"]}"#.into(),
            "bad_value",
            "title",
        ),
        ("html too large", long_html, "too_large", "html"),
        (
            "folder with ..",
            r#"{"place":{"kind":"page","folder":"Wycinki/../../etc"}}"#.into(),
            "bad_folder",
            "place.folder",
        ),
        (
            "absolute folder",
            r#"{"place":{"folder":"/home/x"}}"#.into(),
            "bad_folder",
            "place.folder",
        ),
        (
            "drive",
            r#"{"place":{"folder":"C:\\Windows"}}"#.into(),
            "bad_folder",
            "place.folder",
        ),
        (
            "hidden folder",
            r#"{"place":{"folder":".brulion"}}"#.into(),
            "bad_folder",
            "place.folder",
        ),
        (
            "git by another name",
            r#"{"place":{"folder":"a/GIT~1"}}"#.into(),
            "bad_folder",
            "place.folder",
        ),
        (
            "folder not a string",
            r#"{"place":{"folder":7}}"#.into(),
            "bad_folder",
            "place.folder",
        ),
        (
            "unknown place",
            r#"{"place":{"kind":"desktop"}}"#.into(),
            "bad_place",
            "place.kind",
        ),
        (
            "heading without page",
            r#"{"place":{"kind":"heading","heading":"A"}}"#.into(),
            "bad_page",
            "place.page",
        ),
        (
            "heading with ..",
            r#"{"place":{"kind":"heading","page":"../x.md","heading":"A"}}"#.into(),
            "bad_page",
            "place.page",
        ),
        (
            "heading without heading",
            r#"{"place":{"kind":"heading","page":"Czytelnia.md"}}"#.into(),
            "no_heading",
            "place.heading",
        ),
        (
            "screenshot without picture",
            r#"{"kind":"screenshot"}"#.into(),
            "no_screenshot",
            "screenshot",
        ),
        (
            "screenshot not a picture",
            r#"{"kind":"screenshot","screenshot":"data:text/html;base64,PHNjcmlwdD4="}"#.into(),
            "bad_screenshot",
            "screenshot",
        ),
        (
            "picture of javascript",
            r#"{"kind":"picture","pictureUrl":"javascript:alert(1)"}"#.into(),
            "no_picture",
            "pictureUrl",
        ),
        (
            "link without address",
            r#"{"kind":"link","linkUrl":"javascript:x"}"#.into(),
            "no_link",
            "linkUrl",
        ),
        (
            "template page outside",
            r#"{"template":{"page":"../../.ssh/id_rsa"}}"#.into(),
            "bad_template",
            "template.page",
        ),
        (
            "template too large",
            long_template,
            "too_large",
            "template.text",
        ),
        (
            "tags of the wrong type",
            r#"{"tags":[1]}"#.into(),
            "bad_value",
            "tags",
        ),
        (
            "pictures not a bool",
            r#"{"downloadPictures":"yes"}"#.into(),
            "bad_value",
            "downloadPictures",
        ),
    ];
    for (name, json, code, field) in rows {
        let result = parse_clip_request(&object(json.as_bytes()));
        match result {
            Ok(_) => assert_eq!(("", ""), (code, field), "{name}"),
            Err(problem) => {
                assert_eq!(
                    (problem.code.as_str(), problem.field.as_str()),
                    (code, field),
                    "{name}"
                )
            }
        }
    }
}

#[test]
fn request_values_are_cleaned() {
    let o = obj(vec![
        ("kind", "Selection".into()),
        ("url", "javascript:alert(document.cookie)".into()),
        ("baseUrl", "https://przyroda.example/artykuly/".into()),
        ("title", "  Żółw\nstepowy\u{202e} w\togrodzie\u{7} ".into()),
        ("author", "a".repeat(5000).into()),
        ("image", "file:///etc/passwd".into()),
        ("tags", "#gady, [[ogród zimą]];  #Gady, a,b".into()),
        (
            "place",
            Value::Object(obj(vec![
                ("kind", "page".into()),
                ("folder", " Wycinki / Gady ".into()),
            ])),
        ),
        ("template", "Obsidian".into()),
        ("screenshot", "data:image/png;base64,iVBORw0KGgo=".into()),
    ]);
    let r = parse_clip_request(&o).expect("accepted");
    assert_eq!(r.kind, ClipKind::Selection);
    assert_eq!(r.url, "");
    assert_eq!(r.base_url, "https://przyroda.example/artykuly/");
    assert_eq!(r.title, "Żółw stepowy w ogrodzie");
    assert_eq!(r.author.chars().count(), MAX_META_CHARS);
    assert_eq!(r.image, "");
    assert_eq!(r.tags, ["gady", "ogród zimą", "a", "b"]);
    assert_eq!(r.place.kind, PlaceKind::Page);
    assert_eq!(r.place.folder, "Wycinki/Gady");
    assert!(!r.place.default_folder);
    assert_eq!(r.templ.builtin, "obsidian");
    assert!(r.screenshot.starts_with("data:image/png"));
    assert!(r.download_pictures);

    // No folder: the notebook's; an empty one: the root.
    let none = parse_clip_request(&Object::new()).expect("accepted");
    assert!(none.place.default_folder);
    let root = parse_clip_request(&obj(vec![(
        "place",
        Value::Object(obj(vec![("folder", "".into())])),
    )]))
    .expect("accepted");
    assert!(!root.place.default_folder && root.place.folder.is_empty());
}

#[test]
fn tag_texts() {
    assert_eq!(tag_text("gady"), "#gady");
    assert_eq!(tag_text("Projekty/Dom"), "#Projekty/Dom");
    assert_eq!(tag_text("ogród zimą"), "#[[ogród zimą]]");
    assert_eq!(tag_text("c++"), "#[[c++]]");
    assert_eq!(
        clean_tags(&["#[[a b]]", "A B", "   ", "x]]y"]),
        ["a b", "xy"]
    );
}

#[test]
fn links() {
    let long = format!("https://a.example/{}", "a".repeat(MAX_URL_CHARS));
    // (name, url, link, web)
    let rows: Vec<(&str, String, bool, bool)> = vec![
        (
            "https",
            "https://pl.wikipedia.org/wiki/Żółw".into(),
            true,
            true,
        ),
        ("http", "http://a.example/".into(), true, true),
        ("file", "file:///home/ja/strona.html".into(), true, false),
        ("mailto", "mailto:ja@example.com".into(), true, false),
        ("javascript", "javascript:alert(1)".into(), false, false),
        ("data", "data:text/html,<script>".into(), false, false),
        ("with a space", "https://a.example/a b".into(), false, false),
        ("no host", "https:///x".into(), false, false),
        ("control", "https://a.example/\u{1}".into(), false, false),
        ("too long", long, false, false),
    ];
    for (name, url, link, web) in rows {
        assert_eq!(!checked_link_url(&url).is_empty(), link, "{name}");
        assert_eq!(!checked_web_url(&url).is_empty(), web, "{name}");
    }
}

#[test]
fn folders_and_pages_are_vault_paths() {
    let rows = [
        ("", Some("")),
        ("   ", Some("")),
        ("Wycinki", Some("Wycinki")),
        (" Wycinki / Gady ", Some("Wycinki/Gady")),
        ("Żółw/Ąę", Some("Żółw/Ąę")),
        ("a//b", None),
        ("a/", None),
        ("/a", None),
        ("a\\b", None),
        ("C:/x", None),
        ("a/./b", None),
        ("a/../b", None),
        (".git", None),
        ("a/.hidden", None),
        ("a/GIT~1", None),
        ("a/b\u{7}", None),
        ("a/b\tc", None),
        ("a/1/2/3/4/5/6/7/8/9/10/11/12/13", None),
    ];
    for (folder, expected) in rows {
        assert_eq!(checked_folder(folder).as_deref(), expected, "{folder:?}");
    }
    assert_eq!(checked_folder(&"a".repeat(121)), None);
    assert_eq!(
        checked_folder(&"a".repeat(120)).as_deref(),
        Some(&*"a".repeat(120))
    );
    assert_eq!(
        checked_page_path("Czytelnia").as_deref(),
        Some("Czytelnia.md")
    );
    assert_eq!(
        checked_page_path("Projekty/Dom.md").as_deref(),
        Some("Projekty/Dom.md")
    );
    assert_eq!(checked_page_path("a.txt").as_deref(), Some("a.txt"));
    assert_eq!(checked_page_path("  "), None);
    assert_eq!(checked_page_path("../x.md"), None);
}

#[test]
fn lines_are_cleaned_and_cut() {
    assert_eq!(clean_line("  a \t\n b  ", 100), "a b");
    assert_eq!(clean_line("a\u{202e}b\u{feff}c\u{0}d", 100), "abcd");
    assert_eq!(clean_line("ąęółśżźćń", 4), "ąęół");
    // Never inside a surrogate pair.
    assert_eq!(clean_line("ab😀cd", 3), "ab");
    assert_eq!(clean_line("ab😀cd", 4), "ab😀");
    // (The non-breaking space is no `\s` of the pattern, but `trimmed()` takes it at the ends.)
    assert_eq!(
        clean_line("\u{a0}a\u{a0}\u{a0}b\u{a0}", 100),
        "a\u{a0}\u{a0}b"
    );
}

proptest! {
    /// Garbage in a request's values is refused or cleaned, never a panic; what is accepted
    /// satisfies the invariants the C++ promises.
    #[test]
    fn hostile_requests_never_panic(
        title in ".{0,200}",
        url in ".{0,200}",
        folder in ".{0,80}",
        tags in ".{0,200}",
        kind in prop::sample::select(vec!["article", "selection", "page", "screenshot", "bookmark", "picture", "link", "x"]),
    ) {
        let o = obj(vec![
            ("kind", kind.into()),
            ("title", title.as_str().into()),
            ("url", url.as_str().into()),
            ("linkUrl", url.as_str().into()),
            ("pictureUrl", url.as_str().into()),
            ("tags", tags.as_str().into()),
            ("place", Value::Object(obj(vec![("folder", folder.as_str().into())]))),
        ]);
        if let Ok(r) = parse_clip_request(&o) {
            prop_assert!(r.title.chars().count() <= 300);
            prop_assert!(r.tags.len() <= 32);
            prop_assert!(!r.title.contains(['\n', '\t']));
            prop_assert!(r.place.folder.is_empty() || checked_folder(&r.place.folder).as_deref() == Some(r.place.folder.as_str()));
            prop_assert!(r.url.is_empty() || checked_link_url(&r.url) == r.url);
        }
    }

    #[test]
    fn checked_paths_have_no_dots_or_hidden_parts(raw in ".{0,100}") {
        if let Some(path) = checked_page_path(&raw) {
            for part in path.split('/') {
                prop_assert!(!part.is_empty() && part != "." && part != ".." && !part.starts_with('.'));
            }
            prop_assert!(!path.contains('\\') && !path.starts_with('/'));
        }
    }
}
