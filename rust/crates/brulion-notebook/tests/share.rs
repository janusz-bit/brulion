//! `tst_notebook_share`: shares from other apps ("Share → Brulion"): the platform's JSON read
//! defensively and written back (round trip), one capture text from a title, a text and a link
//! (the previous app's share target cases), the browser's share target query (form encoding,
//! malformed escapes, invalid UTF-8, unknown and repeated keys, the length cap), files opened
//! with Brulion on a desktop (`--open`: the command line split, relative paths, file URLs, other
//! URLs, duplicates, the caps, two opens merged) and which of them are pages of the open
//! notebook, which files are accepted (text types only, size cap, NUL bytes), decoding (UTF-8
//! with and without a BOM, UTF-16, windows-1250/1252, line endings kept), a new page's title and
//! content, and the journal block of a shared file.

use brulion_notebook::share::*;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn compose_shared_text_rows() {
    // (name, subject, text, url, expected)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        // The previous app's cases (archive/web-v1 share-target.test.ts).
        (
            "title and url",
            "Przepis na żurek",
            "",
            "https://kuchnia.pl/zurek",
            "[Przepis na żurek](https://kuchnia.pl/zurek)",
        ),
        (
            "url in the text",
            "Wideo",
            "Zobacz to https://yt.be/abc",
            "",
            "[Wideo](https://yt.be/abc) — Zobacz to",
        ),
        ("bare url", "", "https://a.pl", "", "<https://a.pl>"),
        ("title equals text", "Notatka", "Notatka", "", "Notatka"),
        (
            "brackets in the title",
            "Tytuł [x]",
            "tekst https://b.pl",
            "https://b.pl",
            "[Tytuł x](https://b.pl) — tekst",
        ),
        ("plain text", "", "Sam tekst", "", "Sam tekst"),
        // More.
        ("empty", "", "", "", ""),
        ("blanks only", "  \t", "\n \n", " ", ""),
        (
            "lines kept",
            "",
            "Pierwsza linia\nDruga — ąę\n\nCzwarta",
            "",
            "Pierwsza linia\nDruga — ąę\n\nCzwarta",
        ),
        (
            "polish letters in the url",
            "Łódź – Wikipedia",
            "https://pl.wikipedia.org/wiki/Łódź",
            "",
            "[Łódź – Wikipedia](https://pl.wikipedia.org/wiki/Łódź)",
        ),
        (
            "parentheses in the url",
            "Kraków",
            "https://pl.wikipedia.org/wiki/Kraków_(ujednoznacznienie)",
            "",
            "[Kraków](https://pl.wikipedia.org/wiki/Kraków_%28ujednoznacznienie%29)",
        ),
        (
            "link in parentheses",
            "",
            "Ciekawy artykuł (https://a.pl/x)",
            "",
            "<https://a.pl/x> — Ciekawy artykuł",
        ),
        (
            "link in parentheses, then a dot",
            "Źródło",
            "Ciekawy artykuł (https://a.pl/x). Dalej",
            "",
            "[Źródło](https://a.pl/x) — Ciekawy artykuł. Dalej",
        ),
        (
            "link ends a parenthesis",
            "",
            "Żółw (zob. https://a.pl/żółw)",
            "",
            "<https://a.pl/żółw> — Żółw (zob.)",
        ),
        (
            "parenthesised link with parentheses",
            "Kraków",
            "Hasło (https://pl.wikipedia.org/wiki/Kraków_(ujednoznacznienie))",
            "",
            "[Kraków](https://pl.wikipedia.org/wiki/Kraków_%28ujednoznacznienie%29) — Hasło",
        ),
        (
            "link in square brackets",
            "",
            "Spis [https://a.pl/spis]",
            "",
            "<https://a.pl/spis> — Spis",
        ),
        (
            "link in angle brackets",
            "Strona",
            "<https://a.pl/x>",
            "",
            "[Strona](https://a.pl/x)",
        ),
        (
            "subject equals the url",
            "https://a.pl/x",
            "https://a.pl/x",
            "",
            "<https://a.pl/x>",
        ),
        (
            "http",
            "",
            "Strona http://stara.pl/ do zobaczenia",
            "",
            "<http://stara.pl/> — Strona do zobaczenia",
        ),
        (
            "ftp is text",
            "Pliki",
            "ftp://serwer.pl/plik",
            "",
            "Pliki — ftp://serwer.pl/plik",
        ),
        (
            "sentence dot after the link",
            "",
            "Przeczytaj https://a.pl/ś.",
            "",
            "<https://a.pl/ś> — Przeczytaj",
        ),
        (
            "title inside the text",
            "Zakupy",
            "Zakupy: mleko, chleb",
            "",
            "Zakupy: mleko, chleb",
        ),
        (
            "title whitespace collapsed",
            "  Dwa\n  wiersze  ",
            "",
            "https://c.pl",
            "[Dwa wiersze](https://c.pl)",
        ),
        (
            "title only",
            "Zażółć gęślą jaźń",
            "",
            "",
            "Zażółć gęślą jaźń",
        ),
        (
            "only brackets as title",
            "[]",
            "",
            "https://d.pl",
            "<https://d.pl>",
        ),
        (
            "angle bracket in url",
            "",
            "",
            "https://e.pl/a>b",
            "<https://e.pl/a%3Eb>",
        ),
    ];
    for (name, subject, text, url, expected) in rows {
        assert_eq!(compose_shared_text(subject, text, url), expected, "{name}");
    }
}

#[test]
fn check_shared_file_rows() {
    use SharedFileProblem::{None, NotText, TooLarge};
    // (name, file name, mime, size, expected)
    let rows: Vec<(&str, &str, &str, i64, SharedFileProblem)> = vec![
        (".md", "Lista zakupów.md", "", 120, None),
        (".MD", "NOTATKA.MD", "application/octet-stream", 1, None),
        (".markdown", "a.markdown", "", -1, None),
        (".txt", "żółw.txt", "text/plain", 0, None),
        ("text/plain without a name", "", "text/plain", 10, None),
        (
            "text/markdown",
            "bez rozszerzenia",
            "Text/Markdown",
            10,
            None,
        ),
        ("image", "zdjęcie.png", "image/png", 10, NotText),
        ("nothing known", "", "", 10, NotText),
        ("pdf", "umowa.pdf", "application/pdf", 10, NotText),
        ("at the cap", "duży.md", "", SHARED_FILE_MAX_BYTES, None),
        (
            "over the cap",
            "duży.md",
            "",
            SHARED_FILE_MAX_BYTES + 1,
            TooLarge,
        ),
        (
            "not text and large",
            "film.mp4",
            "video/mp4",
            SHARED_FILE_MAX_BYTES * 40,
            NotText,
        ),
    ];
    for (name, file, mime, size, expected) in rows {
        assert_eq!(check_shared_file(file, mime, size), expected, "{name}");
    }
}

#[test]
fn errors_and_binary() {
    assert_eq!(shared_file_error(SharedFileProblem::None), "");
    assert_eq!(shared_file_error(SharedFileProblem::NotText), "notText");
    assert_eq!(shared_file_error(SharedFileProblem::TooLarge), "tooLarge");
    assert_eq!(shared_file_error(SharedFileProblem::Binary), "binary");
    assert!(!looks_binary(b""));
    assert!(!looks_binary("Zwykły tekst\r\n".as_bytes()));
    assert!(looks_binary(b"PNG\0\0\x01"));
    assert!(!looks_binary(b"\xFF\xFEZ\0a\0"));
    assert!(!looks_binary(b"\xFE\xFF\0Z\0a"));
}

#[test]
fn decode_shared_bytes_rows() {
    // (name, bytes, expected)
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend_from_slice("ąę".as_bytes());
    let rows: Vec<(&str, Vec<u8>, &str)> = vec![
        (
            "utf-8",
            "Zażółć gęślą jaźń\n".as_bytes().to_vec(),
            "Zażółć gęślą jaźń\n",
        ),
        ("utf-8 bom", bom, "ąę"),
        ("utf-16 le", b"\xFF\xFE\x05\x01\x0A\x00".to_vec(), "ą\n"),
        ("utf-16 be", b"\xFE\xFF\x01\x42\x00\x0A".to_vec(), "ł\n"),
        (
            "windows-1250",
            b"Za\xBF\xF3\xB3\xE6 \xB9\x9C\xBF\x9F".to_vec(),
            "Zażółć ąśżź",
        ),
        ("windows-1252", b"caf\xE9 \x80".to_vec(), "café €"),
        ("crlf kept", b"a\r\nb\r\n".to_vec(), "a\r\nb\r\n"),
        ("invalid utf-8 -> legacy", b"\xC3(\xB9\xB3".to_vec(), "Ă(ął"),
        ("empty", Vec::new(), ""),
    ];
    for (name, bytes, expected) in rows {
        assert_eq!(decode_shared_bytes(&bytes), expected, "{name}");
    }
}

#[test]
fn shared_page_title_rows() {
    let long_line =
        "Bardzo długi pierwszy wiersz notatki, który zdecydowanie przekracza sześćdziesiąt znaków";
    let one_long_word = "ż".repeat(70);
    let sixty = "ż".repeat(60);
    // (name, file name, text, expected)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "file name",
            "Lista zakupów.md",
            "# Inny tytuł",
            "Lista zakupów",
        ),
        ("upper-case extension", "notatka.TXT", "", "notatka"),
        ("markdown extension", "Plan.markdown", "", "Plan"),
        ("other extension kept", "wersja 1.2", "", "wersja 1.2"),
        ("sanitised", "a:b?c*.md", "", "a b c"),
        ("folder in the name", "Download/Łódź.md", "", "Łódź"),
        (
            "heading",
            "",
            "# Zażółć gęślą jaźń\nreszta",
            "Zażółć gęślą jaźń",
        ),
        (
            "checkbox",
            "",
            "\n\n- [ ] zadanie do zrobienia\n",
            "zadanie do zrobienia",
        ),
        ("numbered", "", "1. Pierwszy punkt", "Pierwszy punkt"),
        (
            "emphasis and link",
            "",
            "**Ważne**: [strona](https://a.pl) i [[Dom|dom]]",
            "Ważne strona i dom",
        ),
        (
            "frontmatter skipped",
            "",
            "---\ntags: a\n---\n## Treść",
            "Treść",
        ),
        (
            "reserved characters in text",
            "",
            "Co/kiedy? #pilne",
            "Co kiedy pilne",
        ),
        (
            "long line cut on a word",
            "",
            long_line,
            "Bardzo długi pierwszy wiersz notatki, który zdecydowanie",
        ),
        ("one long word", "", &one_long_word, &sixty),
        (
            "bare link dropped",
            "",
            "https://a.pl/x\nZobacz https://b.pl",
            "Zobacz",
        ),
        ("autolink dropped", "", "<https://a.pl> — opis", "opis"),
        ("nothing", "", "  \n\n", "Udostępnione"),
        (".md alone", ".md", "", "Udostępnione"),
        ("only markers", "", "- \n#\n---", "Udostępnione"),
        (".md alone, text", ".md", "Z treści", "Z treści"),
    ];
    for (name, file_name, text, expected) in rows {
        let title = shared_page_title(file_name, text, "Udostępnione");
        assert_eq!(title, expected, "{name}");
        assert!(title.encode_utf16().count() <= 180, "{name}");
        assert!(!title.contains('/'), "{name}");
    }
}

#[test]
fn shared_page_content_rows() {
    let rows: Vec<(&str, &str, &str)> = vec![
        ("kept", "# Tytuł\n\n- a\n", "# Tytuł\n\n- a\n"),
        ("newline added", "jedna linia", "jedna linia\n"),
        ("crlf added", "a\r\nb", "a\r\nb\r\n"),
        ("crlf kept", "a\r\nb\r\n", "a\r\nb\r\n"),
        (
            "txt not reformatted",
            "  wcięcie\tz tabem  \n*nie lista",
            "  wcięcie\tz tabem  \n*nie lista\n",
        ),
        ("blank", " \n\t\n", ""),
        ("empty", "", ""),
    ];
    for (name, text, expected) in rows {
        assert_eq!(shared_page_content(text), expected, "{name}");
    }
}

#[test]
fn shared_file_block_rows() {
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "lines below the title",
            "Lista zakupów",
            "mleko\r\nchleb\r\n",
            "- **Lista zakupów**\n  mleko\n  chleb",
        ),
        (
            "nested list kept",
            "Plan",
            "- a\n  - b\n\tc",
            "- **Plan**\n  - a\n    - b\n  \tc",
        ),
        (
            "blank runs as one",
            "Ż",
            "\n\na\n\n\n\nb\n\n",
            "- **Ż**\n  a\n\n  b",
        ),
        (
            "frontmatter dropped",
            "Notatka",
            "---\ntags: x\n---\ntreść",
            "- **Notatka**\n  treść",
        ),
        ("empty file", "Pusty", "", "- **Pusty**"),
        (
            "trailing spaces dropped",
            "T",
            "a   \nb\t",
            "- **T**\n  a\n  b",
        ),
        (
            "asterisks in the title",
            "**Gwiazdki**",
            "x",
            "- **Gwiazdki**\n  x",
        ),
    ];
    for (name, title, text, expected) in rows {
        assert_eq!(shared_file_block(title, text), expected, "{name}");
    }
}

fn parse_object(json: &str) -> SharedContent {
    shared_content_from_json_bytes(json.as_bytes())
}

#[test]
fn from_json() {
    let json = "{\"subject\":\"Artykuł\",\"text\":\"Zażółć https://a.pl\",\"dir\":\"/x/share-in/1\",\n\
\"files\":[{\"path\":\"/x/share-in/1/0/Łódź.md\",\"name\":\"Łódź.md\",\"mime\":\"text/markdown\",\"size\":12},\n\
{\"name\":\"duży.txt\",\"error\":\"tooLarge\",\"size\":9999999},\n\
\"nie obiekt\",\n\
{\"path\":\"/x/b.txt\",\"name\":7,\"mime\":null,\"size\":\"10\"}]}";
    let share = parse_object(json);
    assert_eq!(share.subject, "Artykuł");
    assert_eq!(share.text, "Zażółć https://a.pl");
    assert_eq!(share.url, "");
    assert_eq!(share.dir, "/x/share-in/1");
    assert_eq!(share.files.len(), 3);
    assert_eq!(share.files[0].path, "/x/share-in/1/0/Łódź.md");
    assert_eq!(share.files[0].name, "Łódź.md");
    assert_eq!(share.files[0].mime, "text/markdown");
    assert_eq!(share.files[0].size, 12);
    assert_eq!(share.files[0].error, "");
    assert_eq!(share.files[1].error, "tooLarge");
    assert_eq!(share.files[1].path, "");
    // Wrong types count as absent.
    assert_eq!(share.files[2].path, "/x/b.txt");
    assert_eq!(share.files[2].name, "");
    assert_eq!(share.files[2].mime, "");
    assert_eq!(share.files[2].size, -1);
    assert!(!share.is_empty());
}

#[test]
fn from_json_malformed() {
    let rows: Vec<(&str, &str, bool)> = vec![
        ("empty input", "", true),
        ("broken", "{\"text\":\"ą", true),
        ("array", "[\"text\"]", true),
        ("string", "\"tekst\"", true),
        ("empty object", "{}", true),
        (
            "wrong types",
            "{\"text\":1,\"subject\":[],\"files\":{\"a\":1}}",
            true,
        ),
        ("files not objects", "{\"files\":[1,\"a\",null,{}]}", true),
        ("blank text", "{\"text\":\"  \\n\"}", true),
        ("subject only", "{\"subject\":\"Ś\"}", false),
        (
            "file without path",
            "{\"files\":[{\"name\":\"a.md\"}]}",
            false,
        ),
        ("nul in a string", "{\"text\":\"a\\u0000b\"}", false),
    ];
    for (name, json, empty) in rows {
        assert_eq!(parse_object(json).is_empty(), empty, "{name}");
    }
}

#[test]
fn from_json_file_without_path_is_unreadable() {
    let share = parse_object("{\"files\":[{\"name\":\"a.md\"}]}");
    assert_eq!(share.files.len(), 1);
    assert_eq!(share.files[0].error, "unreadable");
}

#[test]
fn from_query_rows() {
    // (name, query, subject, text, url)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "title, text and url",
            "share-title=Artyku%C5%82&share-text=Ciekawe&share-url=https%3A%2F%2Fa.pl",
            "Artykuł",
            "Ciekawe",
            "https://a.pl",
        ),
        (
            "raw utf-8",
            "share-text=Zażółć gęślą jaźń",
            "",
            "Zażółć gęślą jaźń",
            "",
        ),
        (
            "encoded utf-8",
            "share-text=Za%C5%BC%C3%B3%C5%82%C4%87+g%C4%99%C5%9Bl%C4%85+ja%C5%BA%C5%84",
            "",
            "Zażółć gęślą jaźń",
            "",
        ),
        (
            "upper-case escapes",
            "share-text=%C5%81%c3%b3d%C5%BA",
            "",
            "Łódź",
            "",
        ),
        (
            "leading question mark",
            "?share-title=Tytu%C5%82",
            "Tytuł",
            "",
            "",
        ),
        (
            "plus and an encoded plus",
            "share-text=a+b%2Bc",
            "",
            "a b+c",
            "",
        ),
        (
            "percent without hex digits",
            "share-text=100%+pewne%zz",
            "",
            "100% pewne%zz",
            "",
        ),
        ("percent at the end", "share-text=50%", "", "50%", ""),
        ("truncated sequence", "share-text=%C5", "", "\u{FFFD}", ""),
        (
            "invalid utf-8",
            "share-text=%E2%28%A1",
            "",
            "\u{FFFD}(\u{FFFD}",
            "",
        ),
        ("line breaks kept", "share-text=a%0D%0Ab", "", "a\r\nb", ""),
        (
            "encoded ampersand and equals",
            "share-text=Ala+%26+kot+%3D+2",
            "",
            "Ala & kot = 2",
            "",
        ),
        (
            "unknown keys left out",
            "share-text=x&nosw&v=3&selftest=share&title=y&text=z",
            "",
            "x",
            "",
        ),
        (
            "repeated key: the first",
            "share-text=pierwszy&share-text=drugi",
            "",
            "pierwszy",
            "",
        ),
        (
            "keys are case-sensitive",
            "Share-Text=x&SHARE-URL=y",
            "",
            "",
            "",
        ),
        ("encoded key", "share%2Dtext=x", "", "x", ""),
        ("key without a value", "share-text", "", "", ""),
        (
            "empty values",
            "share-title=&share-text=&share-url=",
            "",
            "",
            "",
        ),
        ("ampersands only", "&&&", "", "", ""),
        ("equals only", "=", "", "", ""),
        ("percent only", "%", "", "", ""),
        ("empty", "", "", "", ""),
        (
            "value with equals signs",
            "share-url=https://a.pl/?q=1&share-title=T",
            "T",
            "",
            "https://a.pl/?q=1",
        ),
    ];
    for (name, query, subject, text, url) in rows {
        let share = shared_content_from_query(query);
        assert_eq!(share.subject, subject, "{name}");
        assert_eq!(share.text, text, "{name}");
        assert_eq!(share.url, url, "{name}");
        assert!(share.files.is_empty(), "{name}");
        assert_eq!(share.source, "", "{name}");
        assert_eq!(share.dir, "", "{name}");
        assert_eq!(
            share.is_empty(),
            subject.is_empty() && text.is_empty() && url.is_empty(),
            "{name}"
        );
    }
}

#[test]
fn from_query_long_text() {
    // Cut to SHARED_TEXT_MAX_CHARS characters ("ą" is one UTF-16 unit).
    let query = format!("share-text={}", "ą".repeat(SHARED_TEXT_MAX_CHARS + 1));
    assert_eq!(
        shared_content_from_query(&query)
            .text
            .encode_utf16()
            .count(),
        SHARED_TEXT_MAX_CHARS
    );
    // Never between the halves of a surrogate pair: an emoji across the limit goes as a whole.
    let emoji = format!("share-text={}😀b", "a".repeat(SHARED_TEXT_MAX_CHARS - 1));
    let cut = shared_content_from_query(&emoji).text;
    assert_eq!(cut.encode_utf16().count(), SHARED_TEXT_MAX_CHARS - 1);
    // An emoji that fits ends the text whole.
    let emoji = format!("share-text={}😀b", "a".repeat(SHARED_TEXT_MAX_CHARS - 2));
    assert!(shared_content_from_query(&emoji).text.ends_with('😀'));
}

#[test]
fn from_query_composes() {
    // Chrome on Android: a page's title, the link in the text.
    let share = shared_content_from_query(
        "share-title=Przepis+na+%C5%BCurek&share-text=Zobacz+to+https%3A%2F%2Fkuchnia.pl%2F%C5%BCurek",
    );
    assert_eq!(
        compose_shared_text(&share.subject, &share.text, &share.url),
        "[Przepis na żurek](https://kuchnia.pl/żurek) — Zobacz to"
    );
    let link = shared_content_from_query(
        "share-title=%C5%81%C3%B3d%C5%BA&share-url=https%3A%2F%2Fl.pl%2Fx",
    );
    assert_eq!(
        compose_shared_text(&link.subject, &link.text, &link.url),
        "[Łódź](https://l.pl/x)"
    );
}

#[test]
fn to_json_round_trip() {
    let share = SharedContent {
        subject: "Artykuł o Łodzi".into(),
        text: "Zażółć gęślą jaźń\r\ndruga linia".into(),
        url: "https://pl.wikipedia.org/wiki/Łódź".into(),
        dir: "/dane/share-in/1792000000000-1".into(),
        source: "open".into(),
        files: vec![
            SharedFile {
                path: "/home/ala/Lista zakupów.md".into(),
                name: "Lista zakupów.md".into(),
                mime: "text/markdown".into(),
                size: 120,
                error: String::new(),
            },
            SharedFile {
                name: "duży.txt".into(),
                size: 9_999_999,
                error: "tooLarge".into(),
                ..SharedFile::default()
            },
            SharedFile {
                path: "/home/ala/b.txt".into(),
                ..SharedFile::default()
            },
            SharedFile {
                name: "21.md".into(),
                error: "tooMany".into(),
                ..SharedFile::default()
            },
        ],
    };
    let json = shared_content_to_json(&share);
    let third = json
        .value("files")
        .at(2)
        .as_object()
        .expect("an object")
        .clone();
    assert!(!third.contains_key("size")); // -1 left out
    assert!(!third.contains_key("name")); // "" left out
    let back = shared_content_from_json(&json);
    assert_eq!(back, share);
    // Also through the bytes a second launch sends.
    let bytes = to_json(&Value::Object(json), JsonFormat::Compact);
    assert_eq!(
        shared_content_from_json_bytes(bytes.as_bytes()).files[0].name,
        "Lista zakupów.md"
    );
    // An empty share is an empty object.
    assert!(shared_content_to_json(&SharedContent::default()).is_empty());
    // Only "open" is a source.
    for source in [
        Value::from("web"),
        Value::from(42),
        Value::from("OPEN"),
        Value::Undefined,
    ] {
        let mut object = Object::new();
        object.insert("text", "t");
        object.insert("source", source);
        assert_eq!(shared_content_from_json(&object).source, "");
    }
}

#[test]
fn split_open_arguments_rows() {
    // (name, arguments, options, files)
    type Strs<'a> = Vec<&'a str>;
    let rows: Vec<(&str, Strs, Strs, Strs)> = vec![
        ("program only", vec!["brulion"], vec!["brulion"], vec![]),
        (
            "open without files",
            vec!["brulion", "--open"],
            vec!["brulion"],
            vec![],
        ),
        (
            "options, then files",
            vec!["brulion", "--vault", "/v", "--open", "a.md", "--capture"],
            vec!["brulion", "--vault", "/v"],
            vec!["a.md", "--capture"],
        ),
        (
            "a second --open is a file",
            vec!["brulion", "--open", "Żółw.md", "--open"],
            vec!["brulion"],
            vec!["Żółw.md", "--open"],
        ),
        (
            "no --open: positional arguments stay options",
            vec!["brulion", "a.md", "--today"],
            vec!["brulion", "a.md", "--today"],
            vec![],
        ),
        (
            "--open=x is no separator",
            vec!["brulion", "--open=a.md"],
            vec!["brulion", "--open=a.md"],
            vec![],
        ),
        ("empty", vec![], vec![], vec![]),
    ];
    for (name, arguments, options, files) in rows {
        let split = split_open_arguments(&strings(&arguments));
        assert_eq!(split.options, strings(&options), "{name}");
        assert_eq!(split.files, strings(&files), "{name}");
    }
}

const WD: &str = "/tmp/brulion-share-test/praca";
const UP: &str = "/tmp/brulion-share-test";

#[test]
fn opened_files_share_rows() {
    // "<wd>" is the working directory, "<up>" its parent. Paths are "" for an entry without one.
    // (name, arguments, paths, names, errors)
    type Strs<'a> = Vec<&'a str>;
    let rows: Vec<(&str, Strs, Strs, Strs, Strs)> = vec![
        (
            "relative",
            vec!["Lista zakupów.md"],
            vec!["<wd>/Lista zakupów.md"],
            vec!["Lista zakupów.md"],
            vec![""],
        ),
        (
            "parent folder",
            vec!["../a.md"],
            vec!["<up>/a.md"],
            vec!["a.md"],
            vec![""],
        ),
        (
            "cleaned",
            vec!["x/./y//z.txt"],
            vec!["<wd>/x/y/z.txt"],
            vec!["z.txt"],
            vec![""],
        ),
        (
            "absolute",
            vec!["<wd>/Notatki/Łódź.md"],
            vec!["<wd>/Notatki/Łódź.md"],
            vec!["Łódź.md"],
            vec![""],
        ),
        (
            "file url, percent-encoded",
            vec!["file://<wd>/Za%C5%BC%C3%B3%C5%82%C4%87.md"],
            vec!["<wd>/Zażółć.md"],
            vec!["Zażółć.md"],
            vec![""],
        ),
        (
            "file url, raw letters",
            vec!["file://<wd>/gęś.txt"],
            vec!["<wd>/gęś.txt"],
            vec!["gęś.txt"],
            vec![""],
        ),
        (
            "web address",
            vec!["https://example.com/notatki/a.md"],
            vec![""],
            vec!["a.md"],
            vec!["unreadable"],
        ),
        (
            "another computer's file",
            vec!["smb://serwer/udział/Żółw.md"],
            vec![""],
            vec!["Żółw.md"],
            vec!["unreadable"],
        ),
        (
            "a colon in a name is a path",
            vec!["notatka:ważna.md"],
            vec!["<wd>/notatka:ważna.md"],
            vec!["notatka:ważna.md"],
            vec![""],
        ),
        (
            "empty skipped",
            vec!["", "a.md", ""],
            vec!["<wd>/a.md"],
            vec!["a.md"],
            vec![""],
        ),
        (
            "the same file twice",
            vec!["a.md", "<wd>/a.md", "./a.md", "file://<wd>/a.md"],
            vec!["<wd>/a.md"],
            vec!["a.md"],
            vec![""],
        ),
        (
            "a name with a line break and quotes",
            vec!["dwie\nlinie \"cytat\".md"],
            vec!["<wd>/dwie\nlinie \"cytat\".md"],
            vec!["dwie\nlinie \"cytat\".md"],
            vec![""],
        ),
        (
            "an option-like name",
            vec!["--capture"],
            vec!["<wd>/--capture"],
            vec!["--capture"],
            vec![""],
        ),
        ("none", vec![], vec![], vec![], vec![]),
    ];
    for (name, arguments, paths, names, errors) in rows {
        let expand = |s: &str| s.replace("<wd>", WD).replace("<up>", UP);
        let args: Vec<String> = arguments.iter().map(|a| expand(a)).collect();
        let share = opened_files_share(&args, WD);
        assert_eq!(share.source, "open", "{name}");
        assert_eq!(share.dir, "", "{name}");
        assert!(
            share.subject.is_empty() && share.text.is_empty() && share.url.is_empty(),
            "{name}"
        );
        assert_eq!(share.files.len(), paths.len(), "{name}");
        for (i, file) in share.files.iter().enumerate() {
            assert_eq!(file.path, expand(paths[i]), "{name}");
            assert_eq!(file.name, names[i], "{name}");
            assert_eq!(file.error, errors[i], "{name}");
            assert_eq!(file.mime, "", "{name}");
            assert_eq!(file.size, -1, "{name}");
        }
        // What a second launch sends reads back the same.
        let back = shared_content_from_json(&shared_content_to_json(&share));
        assert_eq!(back.files.len(), share.files.len(), "{name}");
        assert_eq!(back.source, "open", "{name}");
    }
}

#[test]
fn opened_files_share_caps() {
    let args: Vec<String> = (0..150).map(|i| format!("/notatki/{i}.md")).collect();
    let share = opened_files_share(&args, "/");
    assert_eq!(share.files.len(), SHARED_ENTRIES_MAX);
    for file in &share.files[..SHARED_FILES_MAX] {
        assert_eq!(file.error, "");
    }
    assert_eq!(share.files[SHARED_FILES_MAX].error, "tooMany");
    assert_eq!(share.files[SHARED_FILES_MAX].path, "");
    assert_eq!(share.files[SHARED_FILES_MAX].name, "20.md");
    assert_eq!(share.files.last().map(|f| f.name.as_str()), Some("99.md"));
}

#[test]
fn merge_opened_shares_rows() {
    let waiting = opened_files_share(&strings(&["/n/a.md", "/n/b.md"]), "/");
    let newer = opened_files_share(&strings(&["/n/b.md", "/n/c.md"]), "/");
    let merged = merge_opened_shares(&waiting, &newer);
    assert_eq!(merged.source, "open");
    assert_eq!(merged.dir, "");
    assert_eq!(merged.files.len(), 3);
    assert_eq!(merged.files[0].path, "/n/a.md");
    assert_eq!(merged.files[1].path, "/n/b.md");
    assert_eq!(merged.files[2].path, "/n/c.md");

    // The caps again: 15 + 15 → 20 readable, 10 "tooMany".
    let first: Vec<String> = (0..15).map(|i| format!("/n/pierwszy-{i}.md")).collect();
    let second: Vec<String> = (0..15).map(|i| format!("/n/drugi-{i}.md")).collect();
    let merged = merge_opened_shares(
        &opened_files_share(&first, "/"),
        &opened_files_share(&second, "/"),
    );
    assert_eq!(merged.files.len(), 30);
    assert_eq!(
        merged.files.iter().filter(|f| f.error.is_empty()).count(),
        SHARED_FILES_MAX
    );
    assert_eq!(merged.files[20].error, "tooMany");
    assert_eq!(merged.files[20].name, "drugi-5.md");

    // Text from the newer share when it has some, else the waiting one's.
    let mut waiting = waiting;
    let mut newer = newer;
    waiting.subject = "Stary".into();
    assert_eq!(merge_opened_shares(&waiting, &newer).subject, "Stary");
    newer.text = "Nowy tekst ą".into();
    let merged = merge_opened_shares(&waiting, &newer);
    assert_eq!(merged.subject, "");
    assert_eq!(merged.text, "Nowy tekst ą");
    // A dir of either is never kept.
    waiting.dir = "/dane/share-in/1".into();
    assert_eq!(merge_opened_shares(&waiting, &newer).dir, "");
    // Entries without a path (another computer's file, a file over the cap) are listed once by
    // name and reason.
    let merged = merge_opened_shares(
        &opened_files_share(&strings(&["smb://s/a.md"]), "/"),
        &opened_files_share(&strings(&["smb://s/a.md", "smb://s/b.md"]), "/"),
    );
    assert_eq!(merged.files.len(), 2);
    assert_eq!(merged.files[1].name, "b.md");
}

#[test]
fn page_for_opened_file_rows() {
    // (name, file, root, ignore case, page)
    let rows: Vec<(&str, &str, &str, bool, &str)> = vec![
        (
            "in a folder",
            "/v/Projekty/Plan.md",
            "/v",
            false,
            "Projekty/Plan.md",
        ),
        ("at the root, polish", "/v/Żółw.md", "/v", false, "Żółw.md"),
        ("root with a slash", "/v/a.md", "/v/", false, "a.md"),
        (
            "markdown extension",
            "/v/a.markdown",
            "/v",
            false,
            "a.markdown",
        ),
        ("upper-case extension", "/v/A.MD", "/v", false, "A.MD"),
        (
            "journal",
            "/v/journals/2026-10-14.md",
            "/v",
            false,
            "journals/2026-10-14.md",
        ),
        ("a sibling folder", "/v2/a.md", "/v", false, ""),
        ("the folder itself", "/v", "/v", false, ""),
        ("the folder with a slash", "/v/", "/v", false, ""),
        ("outside", "/home/ala/a.md", "/v", false, ""),
        ("a text file", "/v/notatka.txt", "/v", false, ""),
        ("no extension", "/v/README", "/v", false, ""),
        ("obsidian settings", "/v/.obsidian/x.md", "/v", false, ""),
        ("trash", "/v/.trash/x.md", "/v", false, ""),
        ("brulion's folder", "/v/.brulion/x.md", "/v", false, ""),
        ("logseq", "/v/logseq/custom.md", "/v", false, ""),
        // The notebook's own rule (paths::is_ignored): a folder starting with "." holds pages too.
        (
            "a folder with a dot",
            "/v/.szkice/Pomysł.md",
            "/v",
            false,
            ".szkice/Pomysł.md",
        ),
        (
            "a deeper folder with a dot",
            "/v/a/.ukryty/x.md",
            "/v",
            false,
            "a/.ukryty/x.md",
        ),
        (
            "a page with a dot",
            "/v/.notatka.md",
            "/v",
            false,
            ".notatka.md",
        ),
        ("syncthing's folder", "/v/.stversions/a.md", "/v", false, ""),
        ("git's folder deeper", "/v/a/.git/b.md", "/v", false, ""),
        (
            "node modules",
            "/v/node_modules/x/README.md",
            "/v",
            false,
            "",
        ),
        ("a lock file", "/v/.~lock.a.md#", "/v", false, ""),
        (
            "a syncthing temporary file",
            "/v/~syncthing~a.md.tmp",
            "/v",
            false,
            "",
        ),
        (
            "a conflict copy is a page",
            "/v/a.sync-conflict-20261028-101010-ABCDEFG.md",
            "/v",
            false,
            "a.sync-conflict-20261028-101010-ABCDEFG.md",
        ),
        ("not clean", "/v/a/../b.md", "/v", false, ""),
        ("double slash", "/v//b.md", "/v", false, ""),
        ("letter case of the folder", "/V/a.md", "/v", false, ""),
        (
            "letter case ignored",
            "C:/Users/ala/NOTATKI/Plan.md",
            "C:/Users/ala/Notatki",
            true,
            "Plan.md",
        ),
        (
            "windows sibling",
            "C:/Notatki2/a.md",
            "C:/Notatki",
            true,
            "",
        ),
        ("root of a drive", "D:/a.md", "D:/", true, "a.md"),
        ("the system root", "/a.md", "/", false, "a.md"),
        ("empty file", "", "/v", false, ""),
        ("empty root", "/v/a.md", "", false, ""),
    ];
    for (name, file, root, ignore_case, page) in rows {
        assert_eq!(
            page_for_opened_file(file, root, ignore_case),
            page,
            "{name}"
        );
    }
}

#[test]
fn from_json_too_many_files() {
    let files: Vec<Value> = (0..150)
        .map(|i| {
            let mut entry = Object::new();
            entry.insert("path", format!("/x/{i}.md"));
            entry.insert("name", format!("{i}.md"));
            Value::Object(entry)
        })
        .collect();
    let mut object = Object::new();
    object.insert("files", Value::Array(files));
    let share = shared_content_from_json(&object);
    assert_eq!(share.files.len(), 100);
    for file in &share.files[..SHARED_FILES_MAX] {
        assert_eq!(file.error, "");
    }
    assert_eq!(share.files[SHARED_FILES_MAX].error, "tooMany");
    assert_eq!(share.files[SHARED_FILES_MAX].path, "");
    assert_eq!(share.files.last().map(|f| f.name.as_str()), Some("99.md"));
}
