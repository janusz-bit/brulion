//! The Pandoc Markdown exporter (`tst_io_pandoc.cpp`): one document with a section per note, links
//! as identifiers, Brulion's syntax translated, text escaped. The rows of `inlineText` and
//! `embeddedPictureSchemes` are in `render.rs`; `throughPandoc` (it reads what the `pandoc`
//! program makes of the document, and is skipped where it is not installed) is not ported.

mod common;

use std::collections::HashMap;

use brulion_io::exporter::{ExportInput, ExportedFile, WebPictureCopy, run_export};
use brulion_io::exportpandoc::PandocExporter;
use brulion_io::{FileEntry, ZipReadOptions, read_zip};
use common::{entry_data, entry_paths};
use jiff::civil::date;

const DOM: &str = "---\n\
tags: [dom, remont]\n\
---\n\
# Dom\n\
\n\
Plan remontu ^plan\n\
\n\
## Zakupy na już\n\
\n\
- [ ] Kup farbę 📅 2026-10-20 ⏳ 2026-10-18 10:00 🔁 every week ⏫ #zakupy ^farba\n\
- [x] Zmierz ściany ✅ 2026-10-10\n\
- [/] Malowanie\n\
\t- [-] Tapeta\n\
- [>] Meble\n\
\n\
1. pierwszy\n\
2. drugi\n\
\n\
```js\n\
let x = 1; // [[nie link]]\n\
```\n\
\n\
| Pokój | Kolor |\n\
| --- | :-: |\n\
| Salon \\| hol | =SUM(A1) |\n\
\n\
> [!warning] Uwaga\n\
> Pamiętaj o ((farba))\n\
\n\
Zdjęcie: ![[assets/salon.png]] i [plan](../assets/plan.pdf)\n\
⏰ 2026-10-16 09:00 Zadzwoń do fachowca\n";

const ZAKUPY: &str = "- Lista na [[Dom]] i [[Projekty/Dom#^farba|farba]], [[Dom#Zakupy na już]]\n\
- ![[Dom#^plan]]\n\
- Odnośnik do ((farba)) i [[Nie ma takiej]]\n\
- TODO Logseq marker\n\
\x20 SCHEDULED: <2026-10-21 Wed>\n\
- [[2026-10-14]] notatka\n";

const WZORY: &str = "Pole koła: $\\pi r^2$, a $$\\frac{a}{b}$$ też.\n\
\n\
```math\n\
\\sum_{i=1}^{n} i\n\
\n\
= \\frac{n(n+1)}{2}\n\
```\n\
\n\
- ```math\n\
\x20 e^{i\\pi} + 1 = 0\n\
\x20 ```\n\
- **gruby** i *kursywa* ==zaznaczenie== ~~skreślenie~~ `kod`\n\
\n\
Przypis[^1].\n\
\n\
[^1]: Treść przypisu.\n";

const UNSAFE: &str = "<script>alert(1)</script>\n\
\n\
Tekst <b>pogrubiony</b> [x](javascript:alert(1)) & \"cudzysłów\" @jan $5 i $6 x^2 a~b *gwiazdka\n\
# nie nagłówek, bo w akapicie? \n\
linia\n\
- myślnik\n\
1. jeden\n\
: dwukropek\n";

const JOURNAL: &str = "- Rano: zadzwonić ⏰! 2026-10-14 07:30\n- ![[Zakupy]]\n";

fn text(path: &str, content: &str) -> FileEntry {
    FileEntry::new(path, content.as_bytes().to_vec())
}

fn fixture() -> ExportInput {
    ExportInput {
        files: vec![
            text("Projekty/Dom.md", DOM),
            text("Zakupy.md", ZAKUPY),
            text("Wzory.md", WZORY),
            text("Bezpieczeństwo.md", UNSAFE),
            text("journals/2026-10-14.md", JOURNAL),
            FileEntry::new("assets/salon.png", b"\x89PNG-salon".to_vec()),
            FileEntry::new("assets/plan.pdf", b"%PDF-plan".to_vec()),
            FileEntry::new("assets/nieużywany.png", b"\x89PNG-unused".to_vec()),
            text(".brulion/config.json", "{\"version\": 1}"),
        ],
        vault_name: "Mój skarbiec".to_owned(),
        now: Some(date(2026, 10, 15).at(12, 0, 0, 0)),
        ..ExportInput::default()
    }
}

fn export_pandoc(input: &ExportInput) -> ExportedFile {
    let r = run_export(&PandocExporter, input);
    assert_eq!(r.files.len(), 1);
    r.files.into_iter().next().expect("one file")
}

fn entries_of(file: &ExportedFile) -> Vec<FileEntry> {
    let mut warnings = Vec::new();
    read_zip(&file.data, &mut warnings, &ZipReadOptions::default())
}

/// The document of an export (the .md in the archive folder).
fn document_of(file: &ExportedFile, folder: &str) -> String {
    String::from_utf8_lossy(&entry_data(
        &entries_of(file),
        &format!("{folder}/{folder}.md"),
    ))
    .into_owned()
}

fn fixture_document() -> String {
    document_of(&export_pandoc(&fixture()), "Mój skarbiec")
}

#[test]
fn archive() {
    let f = export_pandoc(&fixture());
    assert_eq!(f.name, "Mój skarbiec-2026-10-15-pandoc.zip");
    assert_eq!(f.mime, "application/zip");
    let entries = entries_of(&f);
    // The document and the attachments it links to — not the unused picture, not the config.
    assert_eq!(
        entry_paths(&entries),
        [
            "Mój skarbiec/Mój skarbiec.md",
            "Mój skarbiec/assets/plan.pdf",
            "Mój skarbiec/assets/salon.png"
        ]
    );
    assert_eq!(
        entry_data(&entries, "Mój skarbiec/assets/salon.png"),
        b"\x89PNG-salon"
    );
    assert_eq!(export_pandoc(&fixture()).data, f.data); // deterministic
    // An empty notebook is a document with a title only.
    let empty = document_of(&export_pandoc(&ExportInput::default()), "Brulion");
    assert_eq!(empty, "---\ntitle: 'Brulion'\n---\n");
}

#[test]
fn sections() {
    let doc = fixture_document();
    assert!(
        doc.starts_with(
            "---\ntitle: 'Mój skarbiec'\ndate: '2026-10-15'\n---\n\n# Bezpieczeństwo {#n1}\n"
        ),
        "{doc}"
    );
    // Pages by path, then journals; the note's own "# Dom" is its section heading, once.
    let headings: Vec<&str> = doc.split('\n').filter(|l| l.starts_with("# ")).collect();
    assert_eq!(
        headings,
        [
            "# Bezpieczeństwo {#n1}",
            "# Dom {#n2}",
            "# Wzory {#n3}",
            "# Zakupy {#n4}",
            "# 2026-10-14 {#n5}"
        ]
    );
    assert!(!doc.contains("## Dom"));
    // The note's headings one level down, tags under the title (a tag naming a page links to it).
    assert!(doc.contains("\n### Zakupy na już {#n2-zakupy-na-już}\n"));
    assert!(doc.contains(
        "# Dom {#n2}\n\n[#dom](#n2){.tag} [#remont]{.tag} [#zakupy](#n4){.tag}\n\n\
         []{#n2-block-plan}Plan remontu\n"
    ));
}

#[test]
fn links() {
    let doc = fixture_document();
    assert!(
        doc.contains(
            "- Lista na [Dom](#n2) i [farba](#n2-block-farba), \
             [Dom > Zakupy na już](#n2-zakupy-na-już)\n"
        ),
        "{doc}"
    );
    // Block references show the block's text; a missing page is its name.
    assert!(doc.contains(
        "- Odnośnik do [Kup farbę \\#zakupy](#n2-block-farba) i [Nie ma takiej]{.missing}\n"
    ));
    assert!(doc.contains("- [2026-10-14](#n5) notatka\n"));
    // Attachments relative to the document; pictures as images.
    assert!(doc.contains(
        "Zdjęcie: ![salon.png](assets/salon.png) i [plan](assets/plan.pdf)\\\n\
         Zadzwoń do fachowca [reminder: 2026-10-16 09:00]{.reminder}\n"
    ));
}

#[test]
fn embeds() {
    let doc = fixture_document();
    // A block embed and a page embed: a copy without identifiers, embeds inside it as links.
    assert!(
        doc.contains("- ::: {.embed}\n  **[Dom](#n2-block-plan)**\n\n  Plan remontu\n  :::\n"),
        "{doc}"
    );
    assert!(doc.contains(
        "- ::: {.embed}\n  **[Zakupy](#n4)**\n\n\
         \x20 - Lista na [Dom](#n2) i [farba](#n2-block-farba), [Dom > Zakupy na już](#n2-zakupy-na-już)\n\
         \x20 - [Dom](#n2-block-plan)\n"
    ));
    assert_eq!(doc.matches("{#n2-block-farba}").count(), 1);
}

#[test]
fn tasks() {
    let doc = fixture_document();
    assert!(
        doc.contains(
            "- [ ] []{#n2-block-farba}Kup farbę [#zakupy](#n4){.tag} [due: 2026-10-20]{.due} \
             [scheduled: 2026-10-18 10:00]{.scheduled} [repeats: every week]{.recurrence} \
             [priority: high]{.priority}\n\
             - [x] Zmierz ściany [done: 2026-10-10]{.done}\n\
             - [ ] Malowanie [in progress]{.status}\n\
             \x20 - [x] ~~Tapeta~~\n\
             - [ ] Meble [deferred]{.status}\n\n\
             1. pierwszy\n2. drugi\n"
        ),
        "{doc}"
    );
    // Logseq markers and planning lines, reminders and alarms.
    assert!(doc.contains("- [ ] Logseq marker [scheduled: 2026-10-21]{.scheduled}\n"));
    assert!(doc.contains("- Rano: zadzwonić [alarm: 2026-10-14 07:30]{.alarm}\n"));
    assert!(!doc.contains("📅") && !doc.contains("⏰") && !doc.contains("⏫"));
}

#[test]
fn blocks() {
    let doc = fixture_document();
    assert!(
        doc.contains("```js\nlet x = 1; // [[nie link]]\n```\n"),
        "{doc}"
    );
    assert!(doc.contains("| Pokój | Kolor |\n|---|:-:|\n| Salon \\| hol | `=SUM(A1)` |\n"));
    assert!(doc.contains(
        "::: {.callout .callout-warning}\n**Uwaga**\n\n\
         Pamiętaj o [Kup farbę \\#zakupy](#n2-block-farba)\n:::\n"
    ));
    // Raw HTML is text (a code block), as in the app.
    assert!(doc.contains("```\n<script>alert(1)</script>\n```\n"));
}

#[test]
fn math() {
    let doc = fixture_document();
    assert!(
        doc.contains("Pole koła: $\\pi r^2$, a $$\\frac{a}{b}$$ też.\n"),
        "{doc}"
    );
    // ```math as display math (blank lines dropped), also in a list item.
    assert!(doc.contains("\n$$\n\\sum_{i=1}^{n} i\n= \\frac{n(n+1)}{2}\n$$\n"));
    assert!(doc.contains("- $$\n  e^{i\\pi} + 1 = 0\n  $$\n"));
    assert!(doc.contains("- **gruby** i *kursywa* [zaznaczenie]{.mark} ~~skreślenie~~ `kod`\n"));
}

#[test]
fn footnotes() {
    let doc = fixture_document();
    // Labels per note: two notes may both have [^1].
    assert!(
        doc.contains("Przypis[^n3-1].\n\n[^n3-1]: Treść przypisu.\n"),
        "{doc}"
    );
}

#[test]
fn escaping() {
    let doc = fixture_document();
    assert!(
        doc.contains(
            "Tekst \\<b>pogrubiony\\</b> \\[x\\](javascript:alert(1)) \\& \"cudzysłów\" \\@jan \
             \\$5 i \\$6 x\\^2 a\\~b \\*gwiazdka\n"
        ),
        "{doc}"
    );
}

#[test]
fn single_page() {
    let one = ExportInput {
        files: vec![
            text("Projekty/Dom.md", DOM),
            FileEntry::new("assets/salon.png", b"\x89PNG".to_vec()),
        ],
        vault_name: "Dom".to_owned(),
        ..ExportInput::default()
    };
    let f = export_pandoc(&one);
    let doc = document_of(&f, "Dom");
    // The page is the document: its title as the title, headings as written, no own heading.
    assert!(
        doc.starts_with(
            "---\ntitle: 'Dom'\n---\n\n[#dom]{.tag} [#remont]{.tag} [#zakupy]{.tag}\n\n\
             []{#n1-block-plan}Plan remontu\n\n## Zakupy na już {#n1-zakupy-na-już}\n"
        ),
        "{doc}"
    );
    assert!(doc.contains("Pamiętaj o [Kup farbę \\#zakupy](#n1-block-farba)"));
    assert_eq!(
        entry_paths(&entries_of(&f)),
        ["Dom/Dom.md", "Dom/assets/salon.png"]
    );
}

#[test]
fn hostile_names() {
    let input = ExportInput {
        files: vec![
            text("Strona.md", "![[javascript:x.png]] ![[a b (1).png]]\n"),
            FileEntry::new("javascript:x.png", b"x".to_vec()),
            FileEntry::new("a b (1).png", b"y".to_vec()),
        ],
        vault_name: "Notatki 'Ani' #1".to_owned(),
        ..ExportInput::default()
    };
    let f = export_pandoc(&input);
    let entries = entries_of(&f);
    let first = entry_paths(&entries).remove(0);
    let folder = first.split('/').next().unwrap_or("").to_owned();
    let doc = String::from_utf8_lossy(&entry_data(&entries, &format!("{folder}/{folder}.md")))
        .into_owned();
    assert!(
        doc.contains("![javascript:x.png](./javascript:x.png) ![a b (1).png](a%20b%20%281%29.png)"),
        "{doc}"
    );
    assert!(doc.starts_with("---\ntitle: 'Strona'\n"));
    let mut two = input.clone();
    two.files.push(text("Druga.md", "x"));
    assert!(
        document_of(&export_pandoc(&two), &folder)
            .starts_with("---\ntitle: 'Notatki ''Ani'' \\#1'\n")
    );
}

// "Pictures from the internet: Include copies": the copies are files of the archive, linked
// relatively; pictures without a copy keep their URL.
#[test]
fn web_picture_copies() {
    let copy = |data: &[u8], format: &str, name: &str| WebPictureCopy {
        data: data.to_vec(),
        format: format.to_owned(),
        file_name: name.to_owned(),
    };
    let mut input = ExportInput {
        files: vec![
            text(
                "Strona.md",
                "![kot](https://a.pl/x/kot.jpg) ![[https://b.pl/y/kot.jpg|drugi]]\n\n\
                 ![łąka](https://c.pl/Zdj%C4%99cie%20%C5%82%C4%85ki.jpg) \
                 ![rysunek](https://d.pl/rysunek?id=1) ![bez kopii](https://e.pl/e.png)\n\n\
                 ```\n![kod](https://a.pl/x/kot.jpg)\n```\n",
            ),
            FileEntry::new("assets/web/kot.jpg", b"local-kot".to_vec()),
        ],
        vault_name: "Notatki".to_owned(),
        ..ExportInput::default()
    };
    input.web_pictures = HashMap::from([
        (
            "https://a.pl/x/kot.jpg".to_owned(),
            copy(b"JPEG-a", "jpg", "kot.jpg"),
        ),
        (
            "https://b.pl/y/kot.jpg".to_owned(),
            copy(b"JPEG-b", "jpg", "kot.jpg"),
        ),
        (
            "https://c.pl/Zdj%C4%99cie%20%C5%82%C4%85ki.jpg".to_owned(),
            copy(b"JPEG-c", "jpg", "Zdjęcie łąki.jpg"),
        ),
        (
            "https://d.pl/rysunek?id=1".to_owned(),
            copy(b"<svg/>", "svg", "rysunek.svg"),
        ),
        (
            "https://f.pl/nieużywany.png".to_owned(),
            copy(b"PNG-f", "png", "nieużywany.png"),
        ),
        ("https://e.pl/e.png".to_owned(), copy(b"", "png", "e.png")), // no bytes: no copy
    ]);
    let entries = entries_of(&export_pandoc(&input));
    let doc = String::from_utf8_lossy(&entry_data(&entries, "Notatki/Notatki.md")).into_owned();
    assert_eq!(
        entry_data(&entries, "Notatki/assets/web/kot 2.jpg"),
        b"JPEG-a"
    );
    assert_eq!(
        entry_data(&entries, "Notatki/assets/web/kot 3.jpg"),
        b"JPEG-b"
    );
    assert_eq!(
        entry_data(&entries, "Notatki/assets/web/Zdjęcie łąki.jpg"),
        b"JPEG-c"
    );
    assert_eq!(
        entry_data(&entries, "Notatki/assets/web/rysunek.svg"),
        b"<svg/>"
    );
    assert!(
        doc.contains("![kot](assets/web/kot%202.jpg) ![drugi](assets/web/kot%203.jpg)"),
        "{doc}"
    );
    assert!(
        doc.contains("![łąka](assets/web/Zdjęcie%20łąki.jpg)"),
        "{doc}"
    );
    assert!(doc.contains("![rysunek](assets/web/rysunek.svg)"), "{doc}");
    assert!(doc.contains("![bez kopii](https://e.pl/e.png)"), "{doc}");
    assert!(doc.contains("![kod](https://a.pl/x/kot.jpg)"), "{doc}"); // code stays code
    let paths = entry_paths(&entries);
    assert!(!paths.join("\n").contains("nieużywany"), "{paths:?}");
    assert!(!paths.contains(&"Notatki/assets/web/e.png".to_owned()));

    // Without copies every picture keeps its URL.
    input.web_pictures.clear();
    let plain = document_of(&export_pandoc(&input), "Notatki");
    assert!(
        plain.contains("![kot](https://a.pl/x/kot.jpg) ![drugi](https://b.pl/y/kot.jpg)"),
        "{plain}"
    );
}

#[test]
fn malformed() {
    let rows = [
        ("unclosed fence", "```js\nlet x\n"),
        ("unclosed math", "$$\\frac{a}{b\n\n- ```math\n"),
        ("deep nesting", "- a\n\t- b\n\t\t- c\n\t\t\t\t\t\t\t\t- d\n"),
        ("empty items", "- \n- [ ] \n  - \n"),
        ("broken table", "| a |\n| b | c | d |\n"),
        ("only frontmatter", "---\ntags: [x\n---\n"),
        ("self embed", "![[Strona]]\n![[Strona#^nie]]\n((nie))\n"),
        ("control chars", "a\u{1}b\u{0}c\n"),
    ];
    for (name, note) in rows {
        let input = ExportInput {
            files: vec![text("Strona.md", note), text("Inna.md", "![[Strona]]")],
            ..ExportInput::default()
        };
        let r = run_export(&PandocExporter, &input);
        assert_eq!(r.files.len(), 1, "{name}");
        assert!(
            document_of(&r.files[0], "Brulion").starts_with("---\ntitle: 'Brulion'\n---\n"),
            "{name}"
        );
    }
}
