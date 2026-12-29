//! The exporters (`tst_io_export.cpp`): Markdown / Obsidian / Logseq ZIP, the HTML site, the single
//! HTML, JSON, iCalendar, OPML, the tasks CSV. Not here: `logseqRoundTrip` (it imports the export
//! with the Logseq importer, part B's), the rows `momentFormats`, `webPictureTargets` and
//! `clipboardWebPictureEmbed` (`exporter.rs`, `render.rs`: part A reaches them without an
//! exporter).
//!
//! Known differences from the C++ test, each from the model: `ExportInput::now` is a civil time
//! (the C++'s is a `QDateTime` in Warsaw's zone in the tests, so its JSON `exportedAt` has an
//! offset and its iCalendar `DTSTAMP` is UTC of Warsaw's noon): here `exportedAt` has none (the
//! local time the app passes has none either) and `DTSTAMP` is the system zone's.

mod common;

use std::collections::HashMap;

use brulion_io::exporter::{
    ExportInput, ExportedFile, HtmlSiteOptions, WebPictureCopy, run_export, web_picture_targets,
};
use brulion_io::exporters::{builtin_exporters, html_site_files};
use brulion_io::exportutil::logseq_uuid;
use brulion_io::ical;
use brulion_io::{FileEntry, ZipReadOptions, parse_csv, read_zip};
use brulion_markdown::TagStyle;
use common::{entry_data, entry_paths};
use jiff::civil::date;

fn text(path: &str, content: &str) -> FileEntry {
    FileEntry::new(path, content.as_bytes().to_vec())
}

fn bytes(path: &str, data: &[u8]) -> FileEntry {
    FileEntry::new(path, data.to_vec())
}

fn lines(l: &[&str]) -> String {
    format!("{}\n", l.join("\n"))
}

fn dom() -> String {
    lines(&[
        "---",
        "tags: [dom, remont]",
        "aliases: [Remont]",
        "---",
        "# Dom",
        "",
        "Plan remontu ^plan",
        "",
        "- [ ] Kup farbę 📅 2026-10-20 ⏳ 2026-10-18 10:00 🔁 every week ⏫ #zakupy ^farba",
        "- [x] Zmierz ściany ✅ 2026-10-10",
        "- [/] Malowanie",
        "\t- [-] Tapeta",
        "- [>] Meble",
        "",
        "1. pierwszy",
        "2. drugi",
        "",
        "```js",
        "let x = 1; // [[nie link]]",
        "```",
        "",
        "| Pokój | Kolor |",
        "| --- | --- |",
        "| Salon | biały |",
        "",
        "> [!note] Uwaga",
        "> Pamiętaj o ((farba))",
        "",
        "Zdjęcie: ![[assets/salon.png]] i [plan](../assets/plan.pdf)",
        "⏰ 2026-10-16 09:00 Zadzwoń do fachowca",
    ])
}

fn zakupy() -> String {
    lines(&[
        "- Lista na [[Dom]] i [[Projekty/Dom#^farba|farba]]",
        "- ![[Dom#^plan]]",
        "- Odnośnik do ((farba))",
        "- TODO Logseq marker",
        "  SCHEDULED: <2026-10-21 Wed>",
        "- [[2026-10-14]] notatka",
        "- [ ] =SUM(A1) podejrzane",
    ])
}

fn journal() -> String {
    lines(&[
        "- Rano: zadzwonić ⏰! 2026-10-14 07:30",
        "- [ ] Pranie 📅 2026-10-14",
    ])
}

const UNSAFE: &str = "<script>alert(1)</script>\n\nTekst <b>pogrubiony</b> [x](javascript:alert(1)) & \"cudzysłów\"\n";

fn fixture() -> ExportInput {
    ExportInput {
        files: vec![
            text("Projekty/Dom.md", &dom()),
            text("Zakupy.md", &zakupy()),
            text("journals/2026-10-14.md", &journal()),
            text("Bezpieczeństwo.md", UNSAFE),
            bytes("assets/salon.png", b"\x89PNG-salon"),
            bytes("assets/plan.pdf", b"%PDF-plan"),
            text(".trash/stary.md", "stary"),
            text(".brulion/config.json", "{\"version\": 1}"),
            text(
                "Zakupy.sync-conflict-20261014-101010-ABCDEFG.md",
                "konflikt",
            ),
        ],
        vault_name: "Mój skarbiec".to_owned(),
        now: Some(date(2026, 10, 15).at(12, 0, 0, 0)),
        ..ExportInput::default()
    }
}

fn export_with(id: &str, input: &ExportInput) -> ExportedFile {
    let registry = builtin_exporters();
    let e = registry.by_id(id).unwrap_or_else(|| panic!("{id}"));
    let r = run_export(e, input);
    assert_eq!(r.files.len(), 1, "{id}");
    r.files.into_iter().next().expect("one file")
}

fn zip_of(f: &ExportedFile) -> Vec<FileEntry> {
    let mut warnings = Vec::new();
    read_zip(&f.data, &mut warnings, &ZipReadOptions::default())
}

fn text_of(entries: &[FileEntry], path: &str) -> String {
    String::from_utf8_lossy(&entry_data(entries, path)).into_owned()
}

fn uuid(id: &str) -> String {
    logseq_uuid(id)
}

fn html_of(format: &str, input: &ExportInput, site_path: &str) -> String {
    let f = export_with(format, input);
    if format == "html-site" {
        text_of(&zip_of(&f), site_path)
    } else {
        String::from_utf8_lossy(&f.data).into_owned()
    }
}

#[test]
fn registry() {
    // io alone: DOCX (QtCore) but no PDF (the paper library registers it).
    let registry = builtin_exporters();
    let ids: Vec<&str> = registry.exporters().iter().map(|e| e.id()).collect();
    assert_eq!(
        ids,
        [
            "markdown-zip",
            "obsidian-zip",
            "logseq-zip",
            "html-site",
            "html-single",
            "docx",
            "pandoc",
            "json",
            "ics",
            "opml",
            "tasks-csv"
        ]
    );
    for e in registry.exporters() {
        assert!(!e.name().is_empty());
        assert!(e.file_extension().starts_with('.'));
        // Every exporter copes with an empty vault.
        let r = run_export(e.as_ref(), &ExportInput::default());
        assert_eq!(r.files.len(), 1, "{}", e.id());
        assert!(r.files[0].name.ends_with(&e.file_extension()), "{}", e.id());
    }
    assert!(registry.by_id("nope").is_none());
}

#[test]
fn file_names() {
    assert_eq!(
        export_with("markdown-zip", &fixture()).name,
        "Mój skarbiec-2026-10-15.zip"
    );
    assert_eq!(
        export_with("logseq-zip", &fixture()).name,
        "Mój skarbiec-2026-10-15-logseq.zip"
    );
    assert_eq!(
        export_with("tasks-csv", &fixture()).name,
        "Mój skarbiec-2026-10-15-tasks.csv"
    );
    assert_eq!(export_with("ics", &fixture()).mime, "text/calendar");
    assert_eq!(
        export_with("json", &ExportInput::default()).name,
        "Brulion.json"
    );
}

#[test]
fn macros_per_format() {
    // Macros of extensions (docs/SYNTAX.md §13 "Macros"): the documents show what the app
    // computed (ExportInput::macro_texts), escaped as Markdown; the Markdown exports keep the macro.
    let mut input = fixture();
    let note = "# Trening\n\nRekord: {{ext:silownia/rekord Przysiad}} i {{ext:obce/x}}\n\n\
                `{{ext:silownia/rekord Przysiad}}` w kodzie\n";
    input.files.push(text("Trening.md", note));
    input
        .macro_texts
        .entry("Trening.md".to_owned())
        .or_default()
        .insert(
            "{{ext:silownia/rekord Przysiad}}".to_owned(),
            "**120 kg × 3** \\<script\\>".to_owned(),
        );
    let html = html_of("html-single", &input, "");
    assert!(
        html.contains("<strong>120 kg × 3</strong> &lt;script&gt;"),
        "{}",
        &html[..html.len().min(4000)]
    );
    assert!(html.contains("{{ext:obce/x}}")); // nothing given: as written
    assert!(html.contains("<code>{{ext:silownia/rekord Przysiad}}</code>")); // code is code
    assert!(!html.contains("<script>"));
    let md = zip_of(&export_with("markdown-zip", &input));
    assert_eq!(text_of(&md, "Mój skarbiec/Trening.md"), note);
}

#[test]
fn inline_values_in_the_html() {
    // Inline calculations and inline Dataview queries (docs/SYNTAX.md §9, §10 "Inline queries"):
    // the documents show their values, the calculator first; the Markdown exports keep the code.
    let mut input = fixture();
    input.now = Some(date(2026, 10, 14).at(10, 0, 0, 0));
    let note = "---\nbudżet: 1500\n---\n# Łąka\n\n\
        Nazwa `= this.file.name`, budżet `= budżet * 2`, za tydzień `= date(today) + dur(1 week)`.\n\
        Miasto: `= [[Żaneta]].miasto`, osoba `= [[Żaneta]]`, brak `= this.nic`, błąd `= 2 +`.\n\n\
        ```\n`= 1 + 1` w bloku kodu\n```\n";
    input.files.push(text("Łąka.md", note));
    input.files.push(text("Żaneta.md", "miasto:: Kraków <b>\n"));
    let html = html_of("html-single", &input, "");
    let has = |t: &str| {
        assert!(html.contains(t), "missing: {t}");
    };
    has("Nazwa Łąka,");
    has("budżet 3000,"); // the calculator's value (Polish locale)
    has("za tydzień 2026-10-21.");
    has("Miasto: Kraków &lt;b&gt;,");
    has("brak <code>= this.nic</code>"); // no value: code
    has("błąd <code>= 2 +</code>");
    assert!(
        html.contains("<code>= 1 + 1</code> w bloku kodu")
            || html.contains("`= 1 + 1` w bloku kodu")
    );
    assert!(!html.contains("<b>"));
    assert!(!html.contains("`= [[Żaneta]]`"));
    // English numbers in an English UI.
    input.calc_locale = brulion_calc::CalcLocale::English;
    input.files.push(text("Liczby.md", "Połowa: `= 7 / 2`\n"));
    assert!(html_of("html-single", &input, "").contains("Połowa: 3.5"));
    // The Markdown exports keep the note as written.
    let md = zip_of(&export_with("markdown-zip", &input));
    assert_eq!(text_of(&md, "Mój skarbiec/Łąka.md"), note);
}

#[test]
fn markdown_zip() {
    let f = export_with("markdown-zip", &fixture());
    assert_eq!(f.mime, "application/zip");
    let entries = zip_of(&f);
    assert_eq!(
        entry_paths(&entries),
        [
            "Mój skarbiec/.brulion/config.json",
            "Mój skarbiec/Bezpieczeństwo.md",
            "Mój skarbiec/Projekty/Dom.md",
            "Mój skarbiec/Zakupy.md",
            "Mój skarbiec/assets/plan.pdf",
            "Mój skarbiec/assets/salon.png",
            "Mój skarbiec/journals/2026-10-14.md",
        ]
    );
    assert_eq!(text_of(&entries, "Mój skarbiec/Projekty/Dom.md"), dom());
    assert_eq!(
        entry_data(&entries, "Mój skarbiec/assets/salon.png"),
        b"\x89PNG-salon"
    );
    // Deterministic: same input, same bytes.
    assert_eq!(export_with("markdown-zip", &fixture()).data, f.data);
}

#[test]
fn obsidian_zip() {
    let entries = zip_of(&export_with("obsidian-zip", &fixture()));
    let root = "Mój skarbiec/";
    assert_eq!(
        text_of(&entries, &format!("{root}Zakupy.md")),
        "- Lista na [[Dom]] i [[Projekty/Dom#^farba|farba]]\n\
         - ![[Dom#^plan]]\n\
         - Odnośnik do [[Projekty/Dom#^farba]]\n\
         - [ ] Logseq marker ⏳ 2026-10-21\n\
         - [[2026-10-14]] notatka\n\
         - [ ] =SUM(A1) podejrzane\n"
    );
    assert!(
        text_of(&entries, &format!("{root}Projekty/Dom.md")).contains("> Pamiętaj o [[#^farba]]\n")
    );
    let daily = brulion_qtjson::parse(&entry_data(
        &entries,
        &format!("{root}.obsidian/daily-notes.json"),
    ))
    .expect("JSON");
    assert_eq!(daily.get("folder").to_qstring(), "journals");
    assert_eq!(daily.get("format").to_qstring(), "YYYY-MM-DD");
    assert_eq!(daily.get("template").to_qstring(), "templates/journal");
    let app = brulion_qtjson::parse(&entry_data(&entries, &format!("{root}.obsidian/app.json")))
        .expect("JSON");
    assert_eq!(app.get("attachmentFolderPath").to_qstring(), "assets");
    assert_eq!(
        entry_data(&entries, &format!("{root}assets/plan.pdf")),
        b"%PDF-plan"
    );
    assert!(!entry_paths(&entries).contains(&format!("{root}.brulion/config.json")));
}

// Obsidian does not read Logseq's :LOGBOOK: drawers (Brulion's time tracking): they would be text.
#[test]
fn obsidian_drops_logbook() {
    let input = ExportInput {
        files: vec![text(
            "Praca.md",
            "- [x] raport\n  :LOGBOOK:\n  CLOCK: [2026-11-03 Tue 10:00:00]--\
             [2026-11-03 Tue 10:25:00] =>  00:25:00\n  :END:\n- dalej\n",
        )],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("obsidian-zip", &input));
    assert_eq!(
        text_of(&entries, "Brulion/Praca.md"),
        "- [x] raport\n- dalej\n"
    );
}

#[test]
fn obsidian_relative_links() {
    let input = ExportInput {
        files: vec![
            text(
                "Projekty/Plan.md",
                "[[Sub/Dom]] [[Inne]] ![[../assets/a.png]] [[Sub/Dom|alias]]",
            ),
            text("Projekty/Sub/Dom.md", "dom"),
            text("Projekty/Inne.md", "i"),
            bytes("assets/a.png", b"A"),
        ],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("obsidian-zip", &input));
    assert_eq!(
        text_of(&entries, "Brulion/Projekty/Plan.md"),
        "[[Projekty/Sub/Dom]] [[Inne]] ![[assets/a.png]] [[Projekty/Sub/Dom|alias]]"
    );
}

#[test]
fn obsidian_paragraph_ids() {
    // Obsidian knows block ids only as " ^id": an `id::` line of a paragraph becomes one, so
    // references to the paragraph keep working.
    let input = ExportInput {
        files: vec![text(
            "A.md",
            "Akapit\nz id\nid:: abc\n\nInny\ntyp:: x\nid:: zostaje\n\n- odnośnik ((abc))\n",
        )],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("obsidian-zip", &input));
    assert_eq!(
        text_of(&entries, "Brulion/A.md"),
        "Akapit\nz id ^abc\n\nInny\ntyp:: x\nid:: zostaje\n\n- odnośnik [[#^abc]]\n"
    );
}

#[test]
fn logseq_zip() {
    let entries = zip_of(&export_with("logseq-zip", &fixture()));
    let root = "Mój skarbiec/";
    assert_eq!(
        entry_paths(&entries),
        [
            format!("{root}assets/plan.pdf"),
            format!("{root}assets/salon.png"),
            format!("{root}journals/2026_10_14.md"),
            format!("{root}logseq/config.edn"),
            format!("{root}pages/Bezpieczeństwo.md"),
            format!("{root}pages/Projekty___Dom.md"),
            format!("{root}pages/Zakupy.md"),
        ]
    );
    let dom = text_of(&entries, &format!("{root}pages/Projekty___Dom.md"));
    // #dom names this page, which Logseq knows as the namespace page "Projekty/Dom"; the alias
    // Remont stays (Logseq resolves alias:: itself).
    let expected = format!(
        "alias:: Remont\n\
         tags:: [[Projekty/Dom]], remont\n\
         \n\
         - # Dom\n\
         - Plan remontu\n\
         \x20 id:: {plan}\n\
         - TODO [#A] Kup farbę #zakupy\n\
         \x20 id:: {farba}\n\
         \x20 SCHEDULED: <2026-10-18 Sun 10:00 +1w>\n\
         \x20 DEADLINE: <2026-10-20 Tue>\n\
         - DONE Zmierz ściany ✅ 2026-10-10\n\
         - DOING Malowanie\n\
         \t- CANCELED Tapeta\n\
         - WAITING Meble\n\
         - pierwszy\n\
         \x20 logseq.order-list-type:: number\n\
         - drugi\n\
         \x20 logseq.order-list-type:: number\n\
         - ```js\n\
         \x20 let x = 1; // [[nie link]]\n\
         \x20 ```\n\
         - | Pokój | Kolor |\n\
         \x20 | --- | --- |\n\
         \x20 | Salon | biały |\n\
         - > [!note] Uwaga\n\
         \x20 > Pamiętaj o (({farba}))\n\
         - Zdjęcie: ![salon.png](../assets/salon.png) i [plan](../assets/plan.pdf)\n\
         \x20 ⏰ 2026-10-16 09:00 Zadzwoń do fachowca\n",
        plan = uuid("plan"),
        farba = uuid("farba")
    );
    assert_eq!(dom, expected);
    assert_eq!(
        text_of(&entries, &format!("{root}pages/Zakupy.md")),
        format!(
            "- Lista na [[Projekty/Dom]] i (({farba}))\n- {{{{embed (({plan}))}}}}\n- Odnośnik do (({farba}))\n\
             - TODO Logseq marker\n  SCHEDULED: <2026-10-21 Wed>\n- [[2026-10-14]] notatka\n\
             - TODO =SUM(A1) podejrzane\n",
            farba = uuid("farba"),
            plan = uuid("plan")
        )
    );
    assert_eq!(
        text_of(&entries, &format!("{root}journals/2026_10_14.md")),
        "- Rano: zadzwonić ⏰! 2026-10-14 07:30\n- TODO Pranie\n  DEADLINE: <2026-10-14 Wed>\n"
    );
    let edn = text_of(&entries, &format!("{root}logseq/config.edn"));
    assert!(edn.contains(":journal/page-title-format \"yyyy-MM-dd\""));
    assert!(edn.contains(":file/name-format :triple-lowbar"));
}

// A tag names a page (SYNTAX §3): when Logseq knows that page under another name, the tag says it.
#[test]
fn logseq_tags_name_pages() {
    let input = ExportInput {
        files: vec![
            text("Projekty/Dom.md", "- x"),
            text("Zakupy.md", "- y"),
            text("Ludzie/Jan Kowalski.md", "---\naliases: [Janek]\n---\n- z"),
            text(
                "Notatki.md",
                "- #dom, #Zakupy, #Janek, #praca, #[[Projekty/Dom]], `#dom`, #dom/kuchnia\n  tags:: dom, praca\n",
            ),
        ],
        ..ExportInput::default()
    };
    let page = text_of(
        &zip_of(&export_with("logseq-zip", &input)),
        "Brulion/pages/Notatki.md",
    );
    assert!(
        page.contains(
            "- #[[Projekty/Dom]], #Zakupy, #Janek, #praca, #[[Projekty/Dom]], `#dom`, #dom/kuchnia\n"
        ),
        "{page}"
    );
    assert!(page.contains("tags:: [[Projekty/Dom]], praca\n"), "{page}");
}

#[test]
fn logseq_keeps_what_logseq_cannot_say() {
    let input = ExportInput {
        files: vec![text(
            "Strona.md",
            "```js\nlet x = 1;\n```\n^kod1\n\n| a | b |\n| --- | --- |\n| 1 | 2 |\n^tab1\n\n\
             TODO to nie zadanie\n\n[ ] ani to\n\n- [ ] pilne 🔺\n- [ ] kiedyś ⏬\n- [ ] ważne ⏫\n",
        )],
        ..ExportInput::default()
    };
    let page = text_of(
        &zip_of(&export_with("logseq-zip", &input)),
        "Brulion/pages/Strona.md",
    );
    // The id of a code block or table follows its content (inside, it would be code / break the
    // table).
    assert!(
        page.contains(&format!(
            "- ```js\n  let x = 1;\n  ```\n  id:: {}\n",
            uuid("kod1")
        )),
        "{page}"
    );
    assert!(page.contains(&format!(
        "- | a | b |\n  | --- | --- |\n  | 1 | 2 |\n  id:: {}\n",
        uuid("tab1")
    )));
    // A paragraph that starts like a task stays text: a no-break space after the marker.
    assert!(page.contains("- TODO\u{A0}to nie zadanie\n"));
    assert!(page.contains("- [ ]\u{A0}ani to\n"));
    // Logseq has A/B/C only: highest and lowest keep their emoji, high becomes [#A].
    assert!(page.contains("- TODO pilne 🔺\n"));
    assert!(page.contains("- TODO kiedyś ⏬\n"));
    assert!(page.contains("- TODO [#A] ważne\n"));
}

#[test]
fn logseq_namespaces_and_assets() {
    let input = ExportInput {
        files: vec![
            text(
                "a/b/Strona?.md",
                "![[img/x.png]] [[c/d]] [t](../../c/d.md) ![[c/d]] [[a/b/Strona?|alias]]",
            ),
            text("c/d.md", "x"),
            bytes("a/b/img/x.png", b"X"),
            bytes("assets/img_x.png", b"Y"),
        ],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("logseq-zip", &input));
    assert_eq!(
        entry_paths(&entries),
        [
            "Brulion/assets/a_b_img_x.png",
            "Brulion/assets/img_x.png",
            "Brulion/logseq/config.edn",
            "Brulion/pages/a___b___Strona%3F.md",
            "Brulion/pages/c___d.md",
        ]
    );
    assert_eq!(
        text_of(&entries, "Brulion/pages/a___b___Strona%3F.md"),
        "- ![x.png](../assets/a_b_img_x.png) [[c/d]] [t]([[c/d]]) {{embed [[c/d]]}} [alias]([[a/b/Strona?]])\n"
    );
}

#[test]
fn html_site_files_are_the_zips_files() {
    // The site as files (publishing): what the ZIP holds in the notebook's folder, byte for byte;
    // the search box and its index only when asked for.
    let zipped = zip_of(&export_with("html-site", &fixture()));
    let root = "Mój skarbiec/";
    let files = html_site_files(&fixture(), &HtmlSiteOptions::default());
    assert_eq!(files.len(), zipped.len());
    for f in &files {
        let found = zipped
            .iter()
            .find(|z| z.path == format!("{root}{}", f.path));
        let found = found.unwrap_or_else(|| panic!("{}", f.path));
        assert_eq!(found.data, f.data, "{}", f.path);
    }
    assert!(files.iter().all(|f| f.path != "search.js"));
    let options = HtmlSiteOptions { search: true };
    let mut input = fixture();
    input.footer = "Opublikowano w Brulionie".to_owned();
    let searchable = html_site_files(&input, &options);
    let file = |path: &str| -> String {
        searchable
            .iter()
            .find(|f| f.path == path)
            .map_or_else(String::new, |f| {
                String::from_utf8_lossy(&f.data).into_owned()
            })
    };
    assert!(file("search.js").contains("brulionSearch"));
    let index = file("search-index.js");
    assert!(index.starts_with("window.brulionSearch="));
    assert!(index.contains("\"t\":\"Dom\""));
    assert!(index.contains("Projekty/Dom.html"));
    let dom = file("Projekty/Dom.html");
    assert!(dom.contains("<script src=\"../search.js\" data-root=\"../\" defer></script>"));
    assert!(dom.contains("<input type=\"search\" id=\"search\""));
    assert!(dom.contains("<footer>Opublikowano w Brulionie</footer>"));
    assert!(
        file("index.html").contains("<script src=\"search.js\" data-root=\"\" defer></script>")
    );
}

#[test]
fn html_site() {
    let entries = zip_of(&export_with("html-site", &fixture()));
    let root = "Mój skarbiec/";
    let paths = entry_paths(&entries);
    for p in [
        "index.html",
        "style.css",
        "Projekty/Dom.html",
        "Zakupy.html",
        "journals/2026-10-14.html",
        "tags/dom.html",
        "tags/zakupy.html",
        "assets/salon.png",
        "Bezpieczeństwo.html",
    ] {
        assert!(paths.contains(&format!("{root}{p}")), "{p}");
    }
    let dom = text_of(&entries, &format!("{root}Projekty/Dom.html"));
    assert!(dom.contains("<h1 class=\"title\">Dom</h1>"));
    // #zakupy names the page Zakupy (SYNTAX §3): the tag leads there.
    assert!(dom.contains(
        "<li class=\"task todo\" id=\"block-farba\"><input type=\"checkbox\" disabled> Kup farbę \
         <a class=\"tag\" href=\"../Zakupy.html\">#zakupy</a>"
    ));
    assert!(dom.contains("<p class=\"tags\"><a class=\"tag\" href=\"Dom.html\">#dom</a>"));
    assert!(dom.contains("<span class=\"chip due\">📅 2026-10-20</span>"));
    assert!(dom.contains(
        "<li class=\"task done\"><input type=\"checkbox\" disabled checked> Zmierz ściany"
    ));
    assert!(dom.contains("<img src=\"../assets/salon.png\" alt=\"salon.png\" loading=\"lazy\">"));
    assert!(dom.contains("<a class=\"internal\" href=\"../assets/plan.pdf\">plan</a>"));
    assert!(dom.contains("<ol><li>pierwszy</li><li>drugi</li></ol>"));
    assert!(
        dom.contains("<pre><code class=\"language-js\">let x = 1; // [[nie link]]</code></pre>")
    );
    assert!(dom.contains("<th>Pokój</th>"));
    assert!(
        dom.contains(
            "<div class=\"callout callout-note\"><div class=\"callout-title\">Uwaga</div>"
        )
    );
    assert!(dom.contains("<section class=\"backlinks\">"));
    assert!(dom.contains("<a href=\"../Zakupy.html\">Zakupy</a>"));
    assert!(dom.contains("<link rel=\"stylesheet\" href=\"../style.css\">"));
    let zakupy = text_of(&entries, &format!("{root}Zakupy.html"));
    assert!(zakupy.contains("<a class=\"internal\" href=\"Projekty/Dom.html\">Dom</a>"));
    assert!(
        zakupy.contains("<a class=\"internal\" href=\"Projekty/Dom.html#block-farba\">farba</a>")
    );
    assert!(
        zakupy.contains("<a class=\"block-ref\" href=\"Projekty/Dom.html#block-farba\">Kup farbę")
    );
    assert!(zakupy.contains("<div class=\"embed\"") || zakupy.contains("Plan remontu"));
    assert!(zakupy.contains("href=\"journals/2026-10-14.html\""));
    // Its references: the block tagged #zakupy.
    let at = zakupy
        .find("<section class=\"backlinks\">")
        .expect("references");
    let refs = &zakupy[at..];
    assert!(
        refs.contains("<li><a href=\"Projekty/Dom.html\">Dom</a><span class=\"excerpt\">Kup farbę"),
        "{refs}"
    );
    let unsafe_page = text_of(&entries, &format!("{root}Bezpieczeństwo.html"));
    assert!(!unsafe_page.contains("<script>"));
    assert!(!unsafe_page.contains("<b>"));
    assert!(
        !unsafe_page.contains("javascript:") || unsafe_page.contains("[x](javascript:alert(1))")
    );
    assert!(unsafe_page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(unsafe_page.contains("&amp; &quot;cudzysłów&quot;"));
    let index = text_of(&entries, &format!("{root}index.html"));
    assert!(index.contains("href=\"journals/2026-10-14.html\""));
    assert!(index.contains("href=\"Projekty/Dom.html\""));
    assert!(index.contains("href=\"tags/dom.html\""));
    let tag = text_of(&entries, &format!("{root}tags/dom.html"));
    assert!(tag.contains("<a href=\"../Projekty/Dom.html\">Dom</a>"));
}

#[test]
fn html_tags_follow_the_parser() {
    let input = ExportInput {
        files: vec![
            text(
                "Strona.md",
                "- #tag #- #_ #٣ (#ok) **#nie** [link #nie](https://x.pl) [[Inna|alias #nie]] ((b1))\n",
            ),
            text("Inna.md", "- [[Strona]] i #wewnątrz ^b1\n"),
        ],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let page = text_of(&entries, "Brulion/Strona.html");
    assert!(page.contains(">#tag</a>"), "{page}");
    assert!(page.contains(">#ok</a>"));
    let from = page.find("<ul><li>").expect("the list");
    let to = from + page[from..].find("</li></ul>").expect("its end");
    let item = &page[from..to];
    assert_eq!(item.matches("class=\"tag\"").count(), 2);
    assert!(item.contains("</a> #- #_ #٣ ("));
    assert!(page.contains(
        "<p class=\"tags\"><a class=\"tag\" href=\"tags/tag.html\">#tag</a> <a class=\"tag\" \
         href=\"tags/ok.html\">#ok</a></p>"
    ));
    // Link labels and block references never hold links of their own (no nested anchors).
    assert!(page.contains("rel=\"noopener\">link #nie</a>"));
    assert!(page.contains(">alias #nie</a>"));
    assert!(
        page.contains("<a class=\"block-ref\" href=\"Inna.html#block-b1\">Strona i #wewnątrz</a>")
    );
}

// Coloured highlights (docs/SYNTAX.md §11): `<mark>` with the palette's colour as Brulion writes it,
// never the note's CSS or attributes; unpaired tags and tags in code are text.
#[test]
fn html_coloured_highlights() {
    let input = ExportInput {
        files: vec![text(
            "Zakreślenia.md",
            "Zażółć <mark style=\"background: #FF5582A6;\">gęślą **jaźń**</mark> i ==zwykłe==.\n\n\
             <mark class=\"hltr-blue\" onclick=\"alert(1)\">niebieskie</mark> \
             <mark style=\"background:url(https://t.example/p.gif);position:fixed\">bez</mark>\n\n\
             `<mark>kod</mark>` <mark>otwarte\n",
        )],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let page = text_of(&entries, "Brulion/Zakreślenia.html");
    assert!(
        page.contains(
            "Zażółć <mark style=\"background: #FF5582A6;\">gęślą <strong>jaźń</strong></mark> i \
             <mark>zwykłe</mark>."
        ),
        "{page}"
    );
    assert!(
        page.contains("<mark style=\"background: #ADCCFFA6;\">niebieskie</mark> <mark>bez</mark>")
    );
    assert!(!page.contains("onclick"));
    assert!(!page.contains("t.example"));
    assert!(!page.contains("position:fixed"));
    assert!(page.contains("<code>&lt;mark&gt;kod&lt;/mark&gt;</code> &lt;mark&gt;otwarte"));
}

#[test]
fn html_tag_tints() {
    // Extensions' styles of blocks by tag (brulion.app.tagStyle) drawn as the editor draws them: a
    // light background and / or a bar at the left edge, from the first styled tag or a parent.
    let mut input = ExportInput {
        files: vec![text(
            "Zadania.md",
            "# Plan #pilne\n\n\
             - Zapłacić czynsz #pilne\n\
             - Remont #projekt/kuchnia\n\
             - Zwykły #dom\n\
             - Tło #tło\n\
             - Nic #nic\n\
             - `#pilne` w kodzie\n\n\
             Akapit #zły\n",
        )],
        ..ExportInput::default()
    };
    input.tag_styles = HashMap::from([
        ("pilne".to_owned(), TagStyle::new("danger", true, true)),
        ("projekt".to_owned(), TagStyle::new("#12ab34", false, true)),
        ("tło".to_owned(), TagStyle::new("success", true, false)),
        ("nic".to_owned(), TagStyle::new("info", false, false)),
        (
            "zły".to_owned(),
            TagStyle::new(
                "red;position:fixed;background:url(https://t.example/p.gif)",
                true,
                true,
            ),
        ),
    ]);
    let danger = " style=\"background-color:rgba(178,60,49,0.14);border-left:3px solid #b23c31;\
                   padding-left:.5em\"";
    for format in ["html-site", "html-single"] {
        let page = html_of(format, &input, "Brulion/Zadania.html");
        assert!(
            page.contains("<h1 id=\"") && page.contains(&format!("\"{danger}>Plan ")),
            "{page}"
        );
        assert!(
            page.contains(&format!("<li{danger}>Zapłacić czynsz ")),
            "{page}"
        );
        assert!(
            page.contains("<li style=\"border-left:3px solid #12ab34;padding-left:.5em\">Remont "),
            "{page}"
        );
        assert!(page.contains("<li>Zwykły "));
        assert!(
            page.contains("<li style=\"background-color:rgba(42,110,68,0.14)\">Tło "),
            "{page}"
        );
        assert!(page.contains("<li>Nic ")); // neither a background nor a bar: nothing
        assert!(page.contains("<li><code>#pilne</code> w kodzie"));
        assert!(page.contains("<p>Akapit "), "{page}"); // a tint that is no colour: none
        assert!(!page.contains("position:fixed"));
        assert!(!page.contains("t.example"));
    }
    // No styles: the blocks as before.
    input.tag_styles.clear();
    let plain = html_of("html-site", &input, "Brulion/Zadania.html");
    assert!(plain.contains("<li>Zapłacić czynsz "));
    assert!(!plain.contains("border-left:3px"));
}

#[test]
fn html_heading_links_match_like_the_app() {
    // Heading links and embeds as Brulion copies them (SYNTAX §2): markup and tag hashes left out,
    // an Obsidian heading path for a repeated heading, a heading with a block id. The export finds
    // the heading as the app does (markdown::findHeading).
    let input = ExportInput {
        files: vec![
            text(
                "Plan.md",
                "# Plan\n\n## Plan: **wrzesień** #praca\n\n- zadanie wrześniowe\n\n\
                 ## Budżet\n\n### Zadania\n\n- budżetowe zadanie\n\n## Remont\n\n\
                 ### Zadania\n\n- remontowe zadanie\n\n## Z identyfikatorem ^nag1\n\n\
                 - pod nagłówkiem\n",
            ),
            text(
                "Linki.md",
                "![[Plan#Plan wrzesień praca]]\n\n![[Plan#Remont#Zadania]]\n\n\
                 - [[Plan#Remont#Zadania]] [[Plan#plan wrzesien praca]] \
                 [[Plan#Z identyfikatorem]]\n",
            ),
        ],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let page = text_of(&entries, "Brulion/Linki.html");
    assert!(page.contains("zadanie wrześniowe"), "{page}");
    assert!(page.contains("remontowe zadanie"));
    assert!(!page.contains("budżetowe zadanie"));
    assert!(page.contains("href=\"Plan.html#zadania\""));
    assert!(!page.contains("#remont-zadania"));
    assert!(page.contains("href=\"Plan.html#plan-wrzesień-praca\""));
    assert!(page.contains("href=\"Plan.html#block-nag1\""));
    let plan = text_of(&entries, "Brulion/Plan.html");
    assert!(plan.contains("id=\"plan-wrzesień-praca\""));
    assert!(plan.contains("id=\"block-nag1\""));
}

#[test]
fn html_math() {
    let input = ExportInput {
        files: vec![text(
            "Wzory.md",
            "Pole koła: $\\pi r^2$, źródło: $\\sqrt{2}$.\n\n$$\\frac{a}{b}$$\n\n```math\n\\sum_{i=1}^{n} i\n```\n",
        )],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let page = text_of(&entries, "Brulion/Wzory.html");
    assert!(
        page.contains(
            "Pole koła: <span class=\"math\"><i>π</i><i>r</i><sup>2</sup></span>, źródło: \
             <span class=\"math\">√<span style=\"text-decoration:overline\">2</span></span>."
        ),
        "{page}"
    );
    assert!(page.contains(
        "<span class=\"math display\"><sup><i>a</i></sup>&#8260;<sub><i>b</i></sub></span>"
    ));
    assert!(page.contains(
        "<div class=\"math\">∑<sub><i>i</i> = 1</sub><sup><i>n</i></sup> <i>i</i></div>"
    ));
    assert!(!page.contains("language-math"));
}

// ```mermaid: the diagram's SVG (light, dark through prefers-color-scheme) with the source folded
// under it; a source Brulion cannot draw stays code; inside a list item too; never anything active
// from the note.
#[test]
fn html_mermaid() {
    let input = ExportInput {
        files: vec![text(
            "Diagramy.md",
            "```mermaid\n\
             graph TD\n\
             \x20 A[Początek <b>&</b>] --> B{Czy działa?}\n\
             \x20 click A \"javascript:alert(1)\"\n\
             ```\n\
             \n\
             ```mermaid\n\
             classDiagram\n\
             \x20 A <|-- B\n\
             ```\n\
             \n\
             ```mermaid\n\
             graph TD\n\
             \x20 A[niezamknięty --> B\n\
             ```\n\
             \n\
             - ```mermaid\n\
             \x20 pie title Zwierzęta\n\
             \x20 \"Psy\" : 3\n\
             \x20 ```\n",
        )],
        ..ExportInput::default()
    };
    for format in ["html-site", "html-single"] {
        let page = html_of(format, &input, "Brulion/Diagramy.html");
        assert!(
            page.contains("<figure class=\"mermaid\"><svg xmlns=\"http://www.w3.org/2000/svg\""),
            "{page}"
        );
        assert_eq!(page.matches("<figure class=\"mermaid\">").count(), 2);
        // (Simple formatting tags show their text.)
        assert!(page.contains(">Początek &amp;</text>"));
        assert!(page.contains("<title>Zwierzęta</title>"));
        assert!(page.contains("@media (prefers-color-scheme:dark){.bmd-"));
        assert!(page.contains(
            "<details><summary>Diagram source</summary><pre><code class=\"language-mermaid\">\
             graph TD\n  A[Początek &lt;b&gt;&amp;&lt;/b&gt;] --&gt; B{Czy działa?}"
        ));
        // The list item's diagram is the item.
        assert!(page.contains("<li><figure class=\"mermaid\"><svg"));
        // Not drawn: code, as before.
        assert!(page.contains(
            "<pre><code class=\"language-mermaid\">classDiagram\n  A &lt;|-- B</code></pre>"
        ));
        assert!(page.contains(
            "<pre><code class=\"language-mermaid\">graph TD\n  A[niezamknięty --&gt; B</code></pre>"
        ));
        assert!(
            page.contains("figure.mermaid svg{max-width:100%;height:auto}")
                || format == "html-site"
        );
        // (Only the note's own `javascript:` text, escaped in the folded source.)
        assert_eq!(page.matches("javascript").count(), 1);
        assert!(!page.contains("<script"));
        assert!(!page.contains("foreignObject"));
    }
    // Pandoc keeps the source (pandoc's own filters draw Mermaid where wanted).
    let pandoc = zip_of(&export_with("pandoc", &input));
    let mut doc = String::new();
    for path in entry_paths(&pandoc) {
        if path.ends_with(".md") {
            doc = text_of(&pandoc, &path);
        }
    }
    assert!(
        doc.contains("```mermaid\ngraph TD\n") || doc.contains("``` mermaid\ngraph TD\n"),
        "{doc}"
    );
    assert!(!doc.contains("<svg"));
}

// ```chart: the chart's SVG (light and dark) with its values in words and its source folded under
// it; a table's formulas are evaluated, a calc block of a list item read; a chart Brulion cannot
// draw stays code; the clipboard and Pandoc keep the source.
#[test]
fn html_chart() {
    let input = ExportInput {
        now: Some(date(2026, 11, 3).at(12, 0, 0, 0)),
        files: vec![text(
            "Wykresy.md",
            "| Miesiąc | Kwota |\n|---|---|\n| Styczeń | 100 |\n| Luty | =B1*2 |\n\
             | Razem | =sum(above) |\n\n\
             ```chart\ntype: bar\ntitle: Wydatki <i>\n```\n\n\
             ```chart\ntype: radar\n```\n\n\
             - ```calc\n  czynsz = 1800\n  prąd = 200\n  ```\n\
             - ```chart\n  calc: above\n  type: pie\n  ```\n\
             - [ ] zadanie #dom\n\
             - ```chart\n  query: type:tasks group:status\n  ```\n",
        )],
        ..ExportInput::default()
    };
    for format in ["html-site", "html-single"] {
        let page = html_of(format, &input, "Brulion/Wykresy.html");
        assert_eq!(
            page.matches(
                "<figure class=\"mermaid chart\"><svg xmlns=\"http://www.w3.org/2000/svg\""
            )
            .count(),
            3
        );
        assert!(page.contains("<title>Wydatki &lt;i&gt;</title>"), "{page}");
        assert!(page.contains("Bar chart “Wydatki &lt;i&gt;”: Styczeń: 100; Luty: 200."));
        assert!(!page.contains("Razem: 300")); // the summary row is left out
        assert!(page.contains("<details><summary>Chart data and source</summary>"));
        assert!(page.contains(
            "<pre><code class=\"language-chart\">type: bar\ntitle: Wydatki &lt;i&gt;</code></pre>"
        ));
        assert!(page.contains("czynsz: 1")); // the pie of the list item's calc block
        assert!(page.contains("Do zrobienia: 1") || page.contains("To do: 1")); // the query's group
        assert!(page.contains("<pre><code class=\"language-chart\">type: radar</code></pre>"));
        assert!(page.contains("@media (prefers-color-scheme:dark){.bmd-"));
        assert!(!page.contains("<script"));
    }
    let copied = brulion_io::clipboardhtml::clipboard_html(
        "```chart\ntype: bar\n```\n",
        &brulion_io::clipboardhtml::ClipboardHtmlOptions::default(),
    );
    assert!(
        copied.contains("<code class=\"language-chart\">type: bar</code>"),
        "{copied}"
    );
    assert!(!copied.contains("<svg"));
}

// `/Math formula` in an outline or a journal writes a ```math block inside a list item: the export
// shows the formula there too, and other fenced items as code blocks.
#[test]
fn html_fences_in_list_items() {
    let input = ExportInput {
        files: vec![text(
            "Konspekt.md",
            "- Wzór w konspekcie:\n\
             - ```math\n\
             \x20 a^2 + b^2 = c^2\n\
             \x20 ```\n\
             \x20 - ```calc\n\
             \x20   2 + 2\n\
             \x20   ```\n\
             - ~~~LaTeX\n\
             \x20 \\frac{1}{2}\n\
             \x20 ~~~\n\
             - Tekst i `kod`\n\
             \x20 ```js\n\
             \x20 x\n\
             \x20 ```\n\
             - [ ] ```math\n\
             - ```\n\
             - koniec\n",
        )],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let page = text_of(&entries, "Brulion/Konspekt.html");
    let formula = brulion_markdown::render_math("a^2 + b^2 = c^2", true);
    assert!(
        page.contains(&format!(
            "<li><div class=\"math\">{formula}</div><ul><li><pre><code class=\"language-calc\">2 + 2</code></pre></li></ul></li>"
        )),
        "{page}"
    );
    assert!(page.contains(&format!(
        "<li><div class=\"math\">{}</div></li>",
        brulion_markdown::render_math("\\frac{1}{2}", true)
    )));
    // Only an item that is nothing but the fence is a block; a lone opening fence is text.
    assert!(page.contains("<li>Tekst i <code>kod</code>"));
    assert!(page.contains("<li>```</li>"));
    assert!(!page.contains("<code>math"));
}

#[test]
fn html_single() {
    let f = export_with("html-single", &fixture());
    assert_eq!(f.mime, "text/html");
    let html = String::from_utf8_lossy(&f.data).into_owned();
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<nav class=\"toc\">"));
    assert!(html.contains("<style>"));
    assert!(html.contains(&format!(
        "src=\"data:image/png;base64,{}",
        brulion_qt::base64::encode(b"\x89PNG-salon")
    )));
    assert!(html.contains("href=\"data:application/pdf;base64,"));
    // Pages first (by path), then journals: Bezpieczeństwo n1, Projekty/Dom n2, Zakupy n3, journal n4.
    assert!(html.contains("<section class=\"note\" id=\"n2\">"));
    assert!(html.contains("id=\"n2-block-farba\""));
    assert!(html.contains("href=\"#n2-block-farba\""));
    assert!(html.contains("href=\"#n2\""));
    assert!(html.contains("href=\"#n4\""));
    assert!(html.contains("<a class=\"tag\" href=\"#n3\">#zakupy</a>")); // the page the tag names
    assert!(!html.contains("<script>"));
}

#[test]
fn excalidraw_drawings_as_pictures() {
    // Obsidian Excalidraw plugin drawings (`*.excalidraw.md`): embedded, linked as an attachment and
    // as a page — exported as their picture: Brulion's SVG (with the picture the plugin keeps in
    // its own file), or the plugin's export beside the file; never the plugin's Markdown.
    let data = |name: &str| {
        std::fs::read(format!(
            "{}/../../../tests/data/drawing/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap_or_default()
    };
    let png = brulion_qt::base64::decode_lenient(
        b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=",
    );
    let input = ExportInput {
        files: vec![
            bytes(
                "Excalidraw/Szkic ćwiczeń.excalidraw.md",
                &data("obsidian_mixed.excalidraw.md"),
            ),
            bytes("Excalidraw/Pasted Image 20261028143205.png", &png),
            bytes(
                "Excalidraw/Plan.excalidraw.md",
                &data("obsidian_freedraw.excalidraw.md"),
            ),
            bytes("Excalidraw/Plan.excalidraw.png", b"\x89PNG-eksport-wtyczki"),
            text(
                "Wykład.md",
                "- ![[Szkic ćwiczeń.excalidraw]]\n- ![[Szkic ćwiczeń.excalidraw.md]]\n\
                 - ![[Plan.excalidraw]]\n- [[Szkic ćwiczeń.excalidraw]]\n",
            ),
        ],
        vault_name: "Skarbiec".to_owned(),
        now: Some(date(2026, 10, 15).at(12, 0, 0, 0)),
        ..ExportInput::default()
    };

    // One document: the pictures as data: URIs, Brulion's SVG with the pasted picture in it.
    let single = html_of("html-single", &input, "");
    assert!(!single.contains("compressed-json"));
    assert!(!single.contains("Excalidraw Data"));
    let prefix = "<img class=\"drawing\" src=\"data:image/svg+xml;base64,";
    let at = single
        .find(prefix)
        .unwrap_or_else(|| panic!("{}", &single[..single.len().min(4000)]));
    let from = at + prefix.len();
    let end = from + single[from..].find('"').expect("the end of the URI");
    let svg = brulion_qt::base64::decode_lenient(&single.as_bytes()[from..end]);
    let svg_text = String::from_utf8_lossy(&svg).into_owned();
    assert!(svg_text.contains("<svg"));
    assert!(svg_text.contains(&format!(
        "data:image/png;base64,{}",
        brulion_qt::base64::encode(&png)
    )));
    // The plugin's own export of Plan is used as it is.
    assert!(single.contains(&format!(
        "src=\"data:image/png;base64,{}",
        brulion_qt::base64::encode(b"\x89PNG-eksport-wtyczki")
    )));

    // The website: the picture as a file beside the drawing, the embeds and the page show it.
    let site = zip_of(&export_with("html-site", &input));
    assert!(text_of(&site, "Skarbiec/Excalidraw/Szkic ćwiczeń.excalidraw.svg").contains("<svg"));
    let lecture = text_of(&site, "Skarbiec/Wykład.html");
    assert_eq!(
        lecture
            .matches("<img class=\"drawing\" src=\"Excalidraw/Szkic%20ćwiczeń.excalidraw.svg\"")
            .count(),
        2
    );
    assert!(lecture.contains("src=\"Excalidraw/Plan.excalidraw.png\""));
    // A link to it leads to its page.
    assert!(lecture.contains("href=\"Excalidraw/Szkic%20ćwiczeń.excalidraw.html\""));
    let page = text_of(&site, "Skarbiec/Excalidraw/Szkic ćwiczeń.excalidraw.html");
    assert!(page.contains("<img class=\"drawing\" src=\"Szkic%20ćwiczeń.excalidraw.svg\""));
    assert!(!page.contains("compressed-json"));

    // Pandoc: the picture in the archive, the document points at it.
    let pandoc = zip_of(&export_with("pandoc", &input));
    assert!(text_of(&pandoc, "Skarbiec/Excalidraw/Szkic ćwiczeń.excalidraw.svg").contains("<svg"));
    let document = text_of(&pandoc, "Skarbiec/Skarbiec.md");
    assert!(
        document.contains("](Excalidraw/Szkic%20ćwiczeń.excalidraw.svg)"),
        "{document}"
    );
    assert!(!document.contains("compressed-json"));

    // Exports of the vault's files add no picture of their own.
    for e in zip_of(&export_with("markdown-zip", &input)) {
        assert!(
            !e.path.ends_with("Szkic ćwiczeń.excalidraw.svg"),
            "{}",
            e.path
        );
    }
}

#[test]
fn html_hostile_file_names() {
    // File names that look like URL schemes ("javascript:…" is a valid Linux file name and arrives
    // through sync) must never turn into a scheme of an href / src.
    let input = ExportInput {
        files: vec![
            text("javascript:alert(1).md", "x #tag"),
            text(
                "Start.md",
                "[[javascript:alert(1)]] ![[data:x.png]] [[data:x.png]] #tag",
            ),
            bytes("data:x.png", b"PNG"),
        ],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let mut pages = 0;
    for e in &entries {
        if !e.path.ends_with(".html") {
            continue;
        }
        pages += 1;
        let html = String::from_utf8_lossy(&e.data).to_lowercase();
        assert!(!html.contains("href=\"javascript:"), "{}", e.path);
        assert!(!html.contains("href=\"data:"), "{}", e.path);
        assert!(!html.contains("src=\"data:"), "{}", e.path);
    }
    assert_eq!(pages, 4); // two notes, index, tag page
    let index = text_of(&entries, "Brulion/index.html");
    assert!(index.contains("href=\"./javascript:alert%281%29.html\""));
}

#[test]
fn markdown_link_targets_with_hash() {
    // "[C#](C%23.md)": the decoded target "C#.md" is a file name, not "C" + a fragment.
    let input = ExportInput {
        files: vec![
            text("C#.md", "język"),
            text("A.md", "[C#](C%23.md) [x](C%23.md#Sekcja)"),
        ],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let a = text_of(&entries, "Brulion/A.html");
    assert!(
        a.contains("<a class=\"internal\" href=\"C%23.html\">C#</a>"),
        "{a}"
    );
    assert!(a.contains("href=\"C%23.html#sekcja\""), "{a}");
}

#[test]
fn html_single_active_attachments() {
    // Attachments become data: URIs; an HTML attachment must never be a data:text/html document
    // (scripts) — it is offered as a download instead.
    let input = ExportInput {
        files: vec![
            text(
                "A.md",
                "[[assets/strona.html]] ![[assets/strona.html]] ![[assets/rysunek.svg]]",
            ),
            bytes("assets/strona.html", b"<script>alert(1)</script>"),
            bytes(
                "assets/rysunek.svg",
                b"<svg xmlns='http://www.w3.org/2000/svg'/>",
            ),
        ],
        ..ExportInput::default()
    };
    let html = html_of("html-single", &input, "");
    assert!(!html.contains("data:text/html"));
    assert_eq!(
        html.matches("href=\"data:application/octet-stream;base64,")
            .count(),
        2
    );
    assert!(html.contains("<img src=\"data:image/svg+xml;base64,")); // scripts never run inside <img>
}

// `![[https://…/kot.jpg]]` is a picture from the internet (docs/SYNTAX.md §2), not a missing
// attachment for its ".jpg"; `![[javascript:…]]` stays a (missing) file name.
#[test]
fn html_embedded_web_pictures() {
    for format in ["html-site", "html-single"] {
        let input = ExportInput {
            files: vec![text(
                "A.md",
                "![[https://example.com/kot.jpg]] ![[https://example.com/kot.jpg|Mój kot]] \
                 ![[https://example.com/foto?id=5]] ![[javascript:alert(1).png]]",
            )],
            ..ExportInput::default()
        };
        let html = html_of(format, &input, "Brulion/A.html");
        assert!(
            html.contains("<img src=\"https://example.com/kot.jpg\" alt=\"\" loading=\"lazy\">"),
            "{format}: {html}"
        );
        assert!(
            html.contains(
                "<img src=\"https://example.com/kot.jpg\" alt=\"Mój kot\" loading=\"lazy\">"
            ),
            "{format}: {html}"
        );
        assert!(
            html.contains("<img src=\"https://example.com/foto?id=5\""),
            "{html}"
        );
        assert!(
            !html.contains("missing\">https") && !html.contains("missing\">Mój kot"),
            "{html}"
        );
        assert!(!html.to_lowercase().contains("src=\"javascript"), "{html}");
        assert!(
            html.contains("<span class=\"missing\">javascript:alert(1).png</span>"),
            "{html}"
        );
    }
}

fn copy(data: &[u8], format: &str, file_name: &str) -> WebPictureCopy {
    WebPictureCopy {
        data: data.to_vec(),
        format: format.to_owned(),
        file_name: file_name.to_owned(),
    }
}

// "Pictures from the internet: Include copies": copies from the device's cache instead of the URLs.
#[test]
fn html_web_picture_copies() {
    for format in ["html-site", "html-single"] {
        let mut input = ExportInput {
            files: vec![
                text(
                    "Projekty/Dom.md",
                    "![kot](https://a.pl/x/kot.jpg) ![[https://b.pl/y/kot.jpg|drugi]]\n\n\
                     ![łąka](https://c.pl/Zdj%C4%99cie%20%C5%82%C4%85ki.jpg) \
                     ![rysunek](https://d.pl/rysunek?id=1) ![bez kopii](https://e.pl/e.png) \
                     ![zły](https://g.pl/zly.html)\n\n\
                     `![kod](https://a.pl/x/kot.jpg)`\n",
                ),
                text(
                    "Start.md",
                    "Też ![kot](https://a.pl/x/kot.jpg) [[Projekty/Dom]]",
                ),
            ],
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
            (
                "https://g.pl/zly.html".to_owned(),
                copy(b"<script>", "html", "zly.html"),
            ), // no picture
        ]);
        let f = export_with(format, &input);
        if format == "html-single" {
            let html = String::from_utf8_lossy(&f.data).into_owned();
            let uri = |mime: &str, data: &[u8]| {
                format!(
                    "src=\"data:{mime};base64,{}\"",
                    brulion_qt::base64::encode(data)
                )
            };
            assert_eq!(html.matches(&uri("image/jpeg", b"JPEG-a")).count(), 2); // both notes
            assert!(html.contains(&uri("image/jpeg", b"JPEG-b")));
            assert!(html.contains(&uri("image/jpeg", b"JPEG-c")));
            assert!(html.contains(&uri("image/svg+xml", b"<svg/>"))); // the format, not the URL, names it
            assert!(html.contains("src=\"https://e.pl/e.png\""));
            assert!(html.contains("src=\"https://g.pl/zly.html\""));
            assert!(!html.contains("data:text/html"));
            assert!(!html.contains("src=\"https://a.pl"));
            assert!(html.contains("<code>![kod](https://a.pl/x/kot.jpg)</code>"));
            continue;
        }
        let entries = zip_of(&f);
        assert_eq!(
            entry_data(&entries, "Brulion/assets/web/kot.jpg"),
            b"JPEG-a"
        );
        assert_eq!(
            entry_data(&entries, "Brulion/assets/web/kot 2.jpg"),
            b"JPEG-b"
        );
        assert_eq!(
            entry_data(&entries, "Brulion/assets/web/Zdjęcie łąki.jpg"),
            b"JPEG-c"
        );
        assert_eq!(
            entry_data(&entries, "Brulion/assets/web/rysunek.svg"),
            b"<svg/>"
        );
        let paths = entry_paths(&entries).join(", ");
        assert!(
            !paths.contains("nieużywany") && !paths.contains("zly"),
            "{paths}"
        );
        let dom = text_of(&entries, "Brulion/Projekty/Dom.html");
        assert!(
            dom.contains("<img src=\"../assets/web/kot.jpg\" alt=\"kot\""),
            "{dom}"
        );
        assert!(
            dom.contains("<img src=\"../assets/web/kot%202.jpg\" alt=\"drugi\""),
            "{dom}"
        );
        assert!(
            dom.contains("<img src=\"../assets/web/Zdjęcie%20łąki.jpg\""),
            "{dom}"
        );
        assert!(dom.contains("<img src=\"https://e.pl/e.png\""), "{dom}");
        assert!(
            dom.contains("<code>![kod](https://a.pl/x/kot.jpg)</code>"),
            "{dom}"
        );
        let start = text_of(&entries, "Brulion/Start.html");
        assert!(start.contains("<img src=\"assets/web/kot.jpg\""), "{start}");
    }
}

#[test]
fn html_without_web_picture_copies_keeps_urls() {
    let input = ExportInput {
        files: vec![text(
            "A.md",
            "![kot](https://a.pl/x/kot.jpg) ![[https://b.pl/y/kot.jpg]]",
        )],
        ..ExportInput::default()
    };
    let entries = zip_of(&export_with("html-site", &input));
    let a = text_of(&entries, "Brulion/A.html");
    assert!(
        a.contains("<img src=\"https://a.pl/x/kot.jpg\"")
            && a.contains("<img src=\"https://b.pl/y/kot.jpg\""),
        "{a}"
    );
    assert!(!entry_paths(&entries).join("\n").contains("assets/web"));
}

// (The C++'s `webPictureTargets` rows are in `render.rs`; this one checks the cleaned input.)
#[test]
fn web_picture_targets_skip_the_trash() {
    let input = ExportInput {
        files: vec![
            text("A.md", "![](https://a.pl/a.png)"),
            text(".trash/B.md", "![](https://kosz.pl/k.png)"),
        ],
        ..ExportInput::default()
    };
    assert_eq!(web_picture_targets(&input), ["https://a.pl/a.png"]);
}

#[test]
fn json() {
    let f = export_with("json", &fixture());
    assert_eq!(f.mime, "application/json");
    let root = brulion_qtjson::parse(&f.data).expect("JSON");
    assert_eq!(root.get("format").to_qstring(), "brulion-export");
    assert_eq!(root.get("version").to_int(), 1);
    assert_eq!(root.get("vault").to_qstring(), "Mój skarbiec");
    // (The C++'s zoned `QDateTime` adds the offset: "2026-10-15T12:00:00+02:00"; a local time, as the
    // app passes, and the civil `now` have none.)
    assert_eq!(root.get("exportedAt").to_qstring(), "2026-10-15T12:00:00");
    assert_eq!(
        root.get("config").get("journalsFolder").to_qstring(),
        "journals"
    );
    let notes = root.get("notes").as_array().expect("notes").clone();
    assert_eq!(notes.len(), 4);
    let dom_note = notes
        .iter()
        .find(|v| v.get("path").to_qstring() == "Projekty/Dom.md")
        .expect("the note");
    assert_eq!(dom_note.get("content").to_qstring(), dom());
    assert_eq!(dom_note.get("aliases").at(0).to_qstring(), "Remont");
    let task = dom_note.get("tasks").at(0);
    assert_eq!(task.get("status").to_qstring(), "todo");
    assert_eq!(task.get("due").to_qstring(), "2026-10-20");
    assert_eq!(task.get("scheduled").to_qstring(), "2026-10-18 10:00");
    assert_eq!(task.get("priority").to_qstring(), "high");
    assert_eq!(task.get("recurrence").to_qstring(), "every week");
    let resolved_attachment = dom_note
        .get("links")
        .as_array()
        .expect("links")
        .iter()
        .any(|l| l.get("resolved").to_qstring() == "assets/salon.png");
    assert!(resolved_attachment);
    let attachments = root
        .get("attachments")
        .as_array()
        .expect("attachments")
        .clone();
    assert_eq!(attachments.len(), 2);
    assert_eq!(
        brulion_qt::base64::decode_lenient(attachments[1].get("data").to_qstring().as_bytes()),
        b"\x89PNG-salon"
    );
}

/// DTSTAMP of an export made at `now` (a local time: the system's zone, as the exporter reads it).
fn stamp_of(now: jiff::civil::DateTime) -> String {
    let zoned = now
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .expect("a time");
    ical::format_utc(&zoned)
}

#[test]
fn ics() {
    let f = export_with("ics", &fixture());
    // CRLF line endings, folded to 75 octets.
    for line in f.data.split(|&b| b == b'\n') {
        if line.is_empty() {
            continue;
        }
        assert!(line.ends_with(b"\r"), "{}", String::from_utf8_lossy(line));
        assert!(line.len() <= 76);
    }
    assert!(f.data.ends_with(b"END:VCALENDAR\r\n"));
    let mut warnings = Vec::new();
    let roots = ical::parse(&f.data, &mut warnings);
    assert_eq!(roots.len(), 1);
    let cal = &roots[0];
    assert_eq!(cal.text("X-WR-CALNAME"), "Mój skarbiec");
    let stamp = stamp_of(date(2026, 10, 15).at(12, 0, 0, 0));
    let mut by_uid: HashMap<String, &ical::Component> = HashMap::new();
    for c in &cal.children {
        assert_eq!(c.property("DTSTAMP").expect("DTSTAMP").value, stamp);
        by_uid.insert(c.text("UID"), c);
    }
    let farba = by_uid.get("farba-task@brulion").expect("farba");
    assert_eq!(farba.name, "VTODO");
    assert_eq!(farba.text("SUMMARY"), "Kup farbę #zakupy");
    assert_eq!(farba.property("DUE").expect("DUE").value, "20261020");
    assert_eq!(farba.property("DUE").expect("DUE").param("VALUE"), "DATE");
    assert_eq!(farba.property("PRIORITY").expect("PRIORITY").value, "1");
    assert_eq!(farba.property("RRULE").expect("RRULE").value, "FREQ=WEEKLY");
    assert_eq!(
        farba.property("STATUS").expect("STATUS").value,
        "NEEDS-ACTION"
    );
    assert_eq!(farba.text("CATEGORIES"), "zakupy");
    let scheduled = by_uid.get("farba-scheduled@brulion").expect("scheduled");
    assert_eq!(scheduled.name, "VEVENT");
    assert_eq!(
        scheduled.property("DTSTART").expect("DTSTART").value,
        "20261018T100000"
    );
    assert_eq!(
        scheduled.property("DURATION").expect("DURATION").value,
        "PT30M"
    );
    // Reminders: a VEVENT with a VALARM; the alarm (⏰!) gets an audio alarm too.
    let mut reminders = 0;
    let mut audio = 0;
    for c in &cal.children {
        if !c.text("UID").contains("-reminder@") {
            continue;
        }
        reminders += 1;
        assert_eq!(c.name, "VEVENT");
        assert!(!c.children_named("VALARM").is_empty());
        for a in c.children_named("VALARM") {
            audio += i32::from(a.text("ACTION") == "AUDIO");
        }
        if c.text("SUMMARY") == "Rano: zadzwonić" {
            assert_eq!(
                c.property("DTSTART").expect("DTSTART").value,
                "20261014T073000"
            );
        }
    }
    assert_eq!(reminders, 2);
    assert_eq!(audio, 1);
    // Done tasks without a due date are not exported; tasks with a due date are VTODOs.
    let todos = cal.children.iter().filter(|c| c.name == "VTODO").count();
    assert_eq!(todos, 2); // Kup farbę, Pranie
    // Stable UIDs and output.
    assert_eq!(export_with("ics", &fixture()).data, f.data);
}

#[test]
fn ics_categories_and_text() {
    // CATEGORIES is a list: the commas between tags are separators, a comma inside a value is
    // escaped. TEXT never carries control characters.
    let input = ExportInput {
        files: vec![text(
            "A.md",
            "- [ ] Zadanie\u{7} #dom #[[a, b]] #praca 📅 2026-10-20\n",
        )],
        ..ExportInput::default()
    };
    let mut warnings = Vec::new();
    let roots = ical::parse(&export_with("ics", &input).data, &mut warnings);
    assert_eq!(roots.len(), 1);
    let todos = roots[0].children_named("VTODO");
    assert_eq!(todos.len(), 1);
    let categories = todos[0].property("CATEGORIES").expect("CATEGORIES");
    assert_eq!(categories.value, "dom,a\\, b,praca");
    assert!(!todos[0].text("SUMMARY").contains('\u{7}'));
}

/// The `outline` start tags of an OPML document: (the `text` attribute, `_complete` is "true", the
/// text of the open parent).
fn outlines(data: &[u8]) -> (Vec<(String, bool, Option<String>)>, bool) {
    use brulion_qxml::{Reader, TokenType};
    let mut r = Reader::from_bytes(data);
    let mut path: Vec<String> = Vec::new();
    let mut found = Vec::new();
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement
                if r.name() == "outline".encode_utf16().collect::<Vec<u16>>() =>
            {
                let attribute = |name: &str| -> Option<String> {
                    let wanted: Vec<u16> = name.encode_utf16().collect();
                    r.attributes()
                        .iter()
                        .find(|a| a.qualified_name == wanted)
                        .map(|a| String::from_utf16_lossy(&a.value))
                };
                let text = attribute("text").unwrap_or_default();
                let complete = attribute("_complete").as_deref() == Some("true");
                found.push((text.clone(), complete, path.last().cloned()));
                path.push(text);
            }
            TokenType::EndElement if r.name() == "outline".encode_utf16().collect::<Vec<u16>>() => {
                path.pop();
            }
            _ => {}
        }
    }
    (found, r.has_error())
}

#[test]
fn opml() {
    let f = export_with("opml", &fixture());
    let (found, error) = outlines(&f.data);
    assert!(!error);
    let has = |parent: &str, child: &str| {
        found
            .iter()
            .any(|(t, _, p)| t == child && p.as_deref() == Some(parent))
    };
    assert!(has("Dom", "Dom")); // page > heading
    assert!(has("Dom", "Plan remontu")); // heading > paragraph
    assert!(has(
        "Dom",
        "Kup farbę 📅 2026-10-20 ⏳ 2026-10-18 10:00 🔁 every week ⏫ #zakupy"
    ));
    assert!(has("Malowanie", "Tapeta"));
    assert!(has("2026-10-14", "Rano: zadzwonić ⏰! 2026-10-14 07:30"));
    let complete: Vec<&str> = found
        .iter()
        .filter(|(_, c, _)| *c)
        .map(|(t, _, _)| t.as_str())
        .collect();
    assert_eq!(complete, ["Zmierz ściany ✅ 2026-10-10", "Tapeta"]);
    // The document as Qt formats it: the declaration, then each tag on its own line, two spaces a level.
    let doc = String::from_utf8_lossy(&f.data).into_owned();
    assert!(
        doc.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head>\n    <title>Mój skarbiec</title>\n    <dateCreated>"),
        "{doc}"
    );
    assert!(doc.ends_with("</body>\n</opml>\n"), "{doc}");
}

#[test]
fn opml_control_characters() {
    // XML 1.0 cannot carry most control characters (nor U+FFFE/U+FFFF): the outline must stay
    // well-formed and complete.
    let input = ExportInput {
        files: vec![
            text("A.md", "- zły\u{B}znak\u{1} \u{FFFF}\u{0}koniec\n- dalej\n"),
            text("B.md", "- druga strona\n"),
        ],
        ..ExportInput::default()
    };
    let (found, error) = outlines(&export_with("opml", &input).data);
    assert!(!error);
    let texts: Vec<&str> = found.iter().map(|(t, _, _)| t.as_str()).collect();
    assert!(texts.contains(&"złyznak koniec"));
    assert!(texts.contains(&"dalej"));
    assert!(texts.contains(&"druga strona"));
}

#[test]
fn tasks_csv_path_injection() {
    // Paths come from the vault (any file name): they are neutralised like titles and text.
    let input = ExportInput {
        files: vec![text("@pliki/=SUMA.md", "- [ ] -zadanie\n")],
        ..ExportInput::default()
    };
    let data = export_with("tasks-csv", &input).data;
    let rows = parse_csv(&String::from_utf8_lossy(&data), ',');
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1][0], "'=SUMA");
    assert_eq!(rows[1][1], "'@pliki/=SUMA.md");
    assert_eq!(rows[1][4], "'-zadanie");
}

#[test]
fn tasks_csv() {
    let f = export_with("tasks-csv", &fixture());
    assert!(f.data.starts_with(b"\xEF\xBB\xBF"));
    let text = String::from_utf8_lossy(&f.data).into_owned();
    assert!(text.contains("\r\n"));
    let rows = parse_csv(&text, ',');
    assert_eq!(
        rows[0],
        [
            "Page",
            "Path",
            "Line",
            "Status",
            "Task",
            "Due",
            "Scheduled",
            "Start",
            "Created",
            "Done",
            "Cancelled",
            "Priority",
            "Recurrence",
            "Tags"
        ]
    );
    assert_eq!(rows.len(), 1 + 8);
    assert_eq!(
        rows[1],
        [
            "Dom",
            "Projekty/Dom.md",
            "9",
            "todo",
            "Kup farbę #zakupy",
            "2026-10-20",
            "2026-10-18 10:00",
            "",
            "",
            "",
            "",
            "high",
            "every week",
            "#zakupy"
        ]
    );
    assert!(rows.iter().any(|r| r[4] == "'=SUM(A1) podejrzane"));
}

#[test]
fn html_x_post_embeds() {
    let note = concat!(
        "# Notatka z X\n\n",
        "<blockquote class=\"twitter-tweet\" data-theme=\"dark\"><p lang=\"en\" dir=\"ltr\">",
        "RCO (Riemannian Constrained Optimization) has been accepted to ICLR 2027.\n\n",
        "Want to see how we do expert pruning? https://t.co/SzGuBPL485",
        "</p>&mdash; Michael Helcig (@mhelcig) ",
        "<a href=\"https://x.com/mhelcig/status/2134274180698808668?ref_src=twsrc%5Etfw\">December 19, 2026</a>",
        "</blockquote>\n",
        "<script async src=\"https://platform.x.com/widgets.js\" charset=\"utf-8\"></script>\n\n",
        "![Praca RCO &lt;ICLR&gt;](https://x.com/mhelcig/status/2134274180698808668)\n\n",
        "Inline wpis: ![](https://twitter.com/janusz/status/1234567890123456789) oraz obrazek ![](https://example.com/pic.png)\n",
    );
    let input = ExportInput {
        files: vec![text("X.md", note)],
        vault_name: "Skarbiec".to_owned(),
        ..ExportInput::default()
    };

    // X post URLs must never be collected as downloadable web pictures.
    let pics = web_picture_targets(&input);
    assert_eq!(pics, vec!["https://example.com/pic.png".to_owned()]);

    // Single HTML export renders static escaped cards with zero <script> execution.
    let html = html_of("html-single", &input, "");
    assert!(html.contains("class=\"x-embed\""), "{html}");
    assert!(html.contains("Michael Helcig"));
    assert!(html.contains("@mhelcig"));
    assert!(html.contains("December 19, 2026"));
    assert!(html.contains("RCO (Riemannian Constrained Optimization)"));
    assert!(html.contains("https://t.co/SzGuBPL485"));
    assert!(html.contains("https://x.com/mhelcig/status/2134274180698808668"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("platform.x.com/widgets.js"));
    // Standalone Obsidian X embed becomes an x-embed card, not a broken <img>.
    assert!(!html.contains("<img src=\"https://x.com/mhelcig/status/2134274180698808668\""));
    // Inline X embed inside a sentence becomes a canonical link, not a broken <img>.
    assert!(!html.contains("<img src=\"https://twitter.com/janusz/status/1234567890123456789\""));
    assert!(html.contains("href=\"https://x.com/janusz/status/1234567890123456789\""));
    // Regular Markdown export preserves the source byte-for-byte.
    let md = zip_of(&export_with("markdown-zip", &input));
    assert_eq!(text_of(&md, "Skarbiec/X.md"), note);
}

#[test]
fn html_x_post_embeds_video_mirrors_entities_and_polish_diacritics() {
    let note = concat!(
        "# Wpisy ąćęłńóśźż\n\n",
        "<blockquote class=\"twitter-video\" data-lang=\"pl\" data-cards=\"hidden\"><p dir=\"rtl\">",
        "Zażółć gęślą jaźń: https://en.wikipedia.org/wiki/Rust_(programming_language) &#xD800; &#x110000; &#0;",
        "</p>&mdash; Łukasz Żółć (@lukasz_zolc) ",
        "<a href=\"https://vxtwitter.com/lukasz_zolc/status/777888999/video/1\">19 grudnia 2026</a>",
        "</blockquote>\n",
        "<script async src=\"//platform.twitter.com/widgets.js\"></script>\n\n",
        "![Wpis o żółwiu|400](https://fxtwitter.com/lukasz_zolc/status/777888999 \"Tytuł\")\n\n",
        "Inline mirror: ![](https://fixupx.com/janusz/status/555444333) oraz obrazek ![](https://example.com/żółw.png)\n",
    );
    let input = ExportInput {
        files: vec![text("Zażółć.md", note)],
        vault_name: "Skarbiec".to_owned(),
        ..ExportInput::default()
    };

    // Mirror X URLs must never be collected as downloadable web pictures.
    let pics = web_picture_targets(&input);
    assert_eq!(pics, vec!["https://example.com/żółw.png".to_owned()]);

    let html = html_of("html-single", &input, "");
    assert!(html.contains("Łukasz Żółć"), "{html}");
    assert!(html.contains("@lukasz_zolc"), "{html}");
    assert!(html.contains("Zażółć gęślą jaźń"), "{html}");
    assert!(
        html.contains("href=\"https://en.wikipedia.org/wiki/Rust_(programming_language)\""),
        "{html}"
    );
    assert!(html.contains("&amp;#xD800;"), "{html}");
    assert!(html.contains("&amp;#x110000;"), "{html}");
    assert!(html.contains("&amp;#0;"), "{html}");
    assert!(html.contains("https://x.com/lukasz_zolc/status/777888999"));
    assert!(html.contains("href=\"https://x.com/janusz/status/555444333\""));
    assert!(!html.contains("<script"));
    assert!(!html.contains("platform.twitter.com/widgets.js"));
    assert!(!html.contains("<img src=\"https://fxtwitter.com/"));
    assert!(!html.contains("<img src=\"https://fixupx.com/"));
}

#[test]
fn html_youtube_embeds_render_static_cards_without_iframe_or_script() {
    let note = concat!(
        "# Filmy z YouTube\n\n",
        "![Wykład <Rust> & żółw](https://youtu.be/dQw4w9WgXcQ?t=1m23s)\n\n",
        "{{video https://www.youtube.com/shorts/9bZkp7q19f0}}\n\n",
        "<iframe width=\"560\" height=\"315\" src=\"https://www.youtube.com/embed/AbCdEf_12-9?start=42\" title=\"Demo &amp; testy\" allowfullscreen></iframe>\n\n",
        "Inline wideo: ![](https://www.youtube.com/watch?v=dQw4w9WgXcQ) oraz obrazek ![](https://example.com/okladka.png)\n",
    );
    let input = ExportInput {
        files: vec![text("YouTube.md", note)],
        vault_name: "Skarbiec".to_owned(),
        ..ExportInput::default()
    };

    // YouTube URLs must never be collected as downloadable web pictures.
    let pics = web_picture_targets(&input);
    assert_eq!(pics, vec!["https://example.com/okladka.png".to_owned()]);

    // Single HTML export renders static escaped cards with zero <iframe> and zero <script>.
    let html = html_of("html-single", &input, "");
    assert!(html.contains("class=\"youtube-embed\""), "{html}");
    assert!(html.contains("Wykład &lt;Rust&gt; &amp; żółw"), "{html}");
    assert!(html.contains("Demo &amp; testy"), "{html}");
    assert!(html.contains("1:23"), "{html}");
    assert!(html.contains("0:42"), "{html}");
    assert!(html.contains("YouTube Shorts"), "{html}");
    assert!(
        html.contains("href=\"https://www.youtube.com/watch?v=dQw4w9WgXcQ&amp;t=83s\""),
        "{html}"
    );
    assert!(
        html.contains("href=\"https://www.youtube.com/shorts/9bZkp7q19f0\""),
        "{html}"
    );
    assert!(
        html.contains("href=\"https://www.youtube.com/watch?v=AbCdEf_12-9&amp;t=42s\""),
        "{html}"
    );
    assert!(!html.contains("<iframe"), "{html}");
    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("<img src=\"https://youtu.be/"));
    assert!(!html.contains("<img src=\"https://www.youtube.com/"));

    // Markdown export preserves the source byte-for-byte.
    let md = zip_of(&export_with("markdown-zip", &input));
    assert_eq!(text_of(&md, "Skarbiec/YouTube.md"), note);
}

#[test]
fn html_media_embeds_vimeo_spotify_soundcloud_loom_render_static_cards_without_iframe_or_script() {
    let note = concat!(
        "# Media ąćęłńóśźż\n\n",
        "![Wykład <Rust> & żółw](https://vimeo.com/123456789?autoplay=1#t=1m23s)\n\n",
        "{{video https://vimeo.com/987654321}}\n\n",
        "<iframe src=\"https://player.vimeo.com/video/11223344?autoplay=1\" title=\"Film &amp; ąćęłńóśźż\"></iframe>\n\n",
        "![Podcast ąćęłńóśźż](https://open.spotify.com/episode/4cOdK2wGLETKBW3PvgPWqT?si=trackme&t=45)\n\n",
        "<iframe src=\"https://open.spotify.com/embed/track/37i9dQZF1DXcBWIGoYBM5M?utm_source=generator\" title=\"Muzyka &lt;test&gt;\"></iframe>\n\n",
        "![[https://soundcloud.com/jan-kowalski/sets/album-zolw|Album ąćęłńóśźż]]\n\n",
        "<iframe src=\"https://w.soundcloud.com/player/?url=https%3A//api.soundcloud.com/tracks/555666777&amp;auto_play=true\" title=\"Nagranie &amp; głos\"></iframe>\n\n",
        "{{video https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002?sid=abc&t=30}}\n\n",
        "<iframe src=\"https://www.loom.com/embed/0123456789abcdef0123456789abcdef\" title=\"Demo żółwia\"></iframe>\n\n",
        "Posłuchaj ![](https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT) i ![[https://vimeo.com/123456789|Klip]] oraz ![](https://example.com/okladka.png)\n\n",
        "<iframe src=\"https://evil.example/embed/123\"><script>alert(1)</script></iframe>\n",
    );
    let input = ExportInput {
        files: vec![text("Media.md", note)],
        vault_name: "Skarbiec".to_owned(),
        ..ExportInput::default()
    };

    let pics = web_picture_targets(&input);
    assert_eq!(pics, vec!["https://example.com/okladka.png".to_owned()]);

    let html = html_of("html-single", &input, "");
    for cls in [
        "class=\"media-embed media-embed-vimeo\"",
        "class=\"media-embed media-embed-spotify\"",
        "class=\"media-embed media-embed-soundcloud\"",
        "class=\"media-embed media-embed-loom\"",
        "class=\"raw-html\"",
    ] {
        assert!(html.contains(cls), "missing {cls} in:\n{html}");
    }
    for text in [
        "Vimeo",
        "Spotify",
        "SoundCloud",
        "Loom",
        "Wykład &lt;Rust&gt; &amp; żółw",
        "Film &amp; ąćęłńóśźż",
        "Podcast ąćęłńóśźż",
        "Muzyka &lt;test&gt;",
        "Album ąćęłńóśźż",
        "Nagranie &amp; głos",
        "Demo żółwia",
        "1:23",
        "0:45",
        "0:30",
        "href=\"https://vimeo.com/123456789#t=83s\"",
        "href=\"https://open.spotify.com/episode/4cOdK2wGLETKBW3PvgPWqT?t=45\"",
        "href=\"https://soundcloud.com/jan-kowalski/sets/album-zolw\"",
        "href=\"https://www.loom.com/share/e5b8c04bca094dd8a5507925ab887002?t=30\"",
    ] {
        assert!(html.contains(text), "missing {text} in:\n{html}");
    }
    for forbidden in [
        "<iframe",
        "<script",
        "autoplay=1",
        "auto_play=true",
        "<img src=\"https://vimeo.com/",
        "<img src=\"https://open.spotify.com/",
        "<img src=\"https://soundcloud.com/",
        "<img src=\"https://www.loom.com/",
    ] {
        assert!(
            !html.contains(forbidden),
            "unexpected {forbidden} in:\n{html}"
        );
    }

    let md = zip_of(&export_with("markdown-zip", &input));
    assert_eq!(text_of(&md, "Skarbiec/Media.md"), note);
}

#[test]
fn html_social_embeds_bluesky_reddit_codepen_figma_render_static_cards_without_iframe_or_script() {
    let note = concat!(
        "# Osadzenia społecznościowe i developerskie ąćęłńóśźż\n\n",
        "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\" data-bluesky-cid=\"bafyreih123\"><p lang=\"pl\">Zażółć &amp; &lt;gęślą&gt; jaźń!\n\nDrugi akapit z <a href=\"https://example.com/a\">linkiem</a> i <a href=\"javascript:alert(1)\">niebezpiecznym</a>.<script>alert(1)</script></p>&mdash; Łukasz Żółć (<a href=\"https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur\">@lukasz.bsky.social</a>) <a href=\"https://bsky.app/profile/lukasz.bsky.social/post/3l6oveex3ii2l?ref_src=embed\">19 gru 2026</a></blockquote>\n",
        "<script async src=\"https://embed.bsky.app/static/embed.js\" charset=\"utf-8\"></script>\n\n",
        "![Wpis <Bluesky> ąćęłńóśźż](https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l)\n\n",
        "<blockquote class=\"reddit-embed-bq\" data-embed-height=\"420\"><a href=\"https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/\">Wydanie Rust 2024 &amp; ąćęłńóśźż</a><br> by<a href=\"https://www.reddit.com/user/jan_kowalski/\">u/jan_kowalski</a> in<a href=\"https://www.reddit.com/r/rust/\">rust</a></blockquote>\n",
        "<script async=\"\" src=\"https://embed.reddit.com/widgets.js\" charset=\"UTF-8\"></script>\n\n",
        "![[https://old.reddit.com/r/polska/comments/9xyz8ab/|Wątek ąćęłńóśźż]]\n\n",
        "![Animacja <CSS> & żółw](https://codepen.io/jan_kowalski/pen/PoZgQWE)\n\n",
        "<iframe height=\"300\" title=\"Demo &amp; ąćęłńóśźż\" src=\"https://codepen.io/jan_kowalski/embed/AbCdEf1?default-tab=html,result\"></iframe>\n\n",
        "![Makieta Nocny 2 ąćęłńóśźż](https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931/Nocny-2?node-id=1-2)\n\n",
        "<iframe title=\"Projekt &lt;Figma&gt;\" src=\"https://www.figma.com/embed?embed_host=share&amp;url=https%3A%2F%2Fwww.figma.com%2Fboard%2FLKQ4FJ4bTnCSjedbRpk931%2FTablica\"></iframe>\n\n",
        "Zobacz ![](https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l) i ![[https://codepen.io/jan_kowalski/pen/PoZgQWE|Kod]] oraz ![](https://example.com/okladka.png)\n\n",
        "<iframe src=\"https://evil.example/embed/123\"><script>alert(1)</script></iframe>\n",
    );
    let input = ExportInput {
        files: vec![text("Social.md", note)],
        vault_name: "Skarbiec".to_owned(),
        ..ExportInput::default()
    };

    let pics = web_picture_targets(&input);
    assert_eq!(pics, vec!["https://example.com/okladka.png".to_owned()]);

    let html = html_of("html-single", &input, "");
    for cls in [
        "class=\"social-embed social-embed-bluesky\"",
        "class=\"social-embed social-embed-reddit\"",
        "class=\"social-embed social-embed-codepen\"",
        "class=\"social-embed social-embed-figma\"",
        "class=\"raw-html\"",
    ] {
        assert!(html.contains(cls), "missing {cls} in:\n{html}");
    }
    for expected in [
        "Bluesky",
        "Reddit",
        "CodePen",
        "Figma",
        "Łukasz Żółć",
        "@lukasz.bsky.social",
        "Zażółć &amp; &lt;gęślą&gt; jaźń!",
        "19 gru 2026",
        "Wpis &lt;Bluesky&gt; ąćęłńóśźż",
        "Wydanie Rust 2024 &amp; ąćęłńóśźż",
        "u/jan_kowalski",
        "r/rust",
        "Wątek ąćęłńóśźż",
        "Animacja &lt;CSS&gt; &amp; żółw",
        "Demo &amp; ąćęłńóśźż",
        "Makieta Nocny 2 ąćęłńóśźż",
        "Projekt &lt;Figma&gt;",
        "href=\"https://bsky.app/profile/lukasz.bsky.social/post/3l6oveex3ii2l\"",
        "href=\"https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/\"",
        "href=\"https://codepen.io/jan_kowalski/pen/PoZgQWE\"",
        "href=\"https://www.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?node-id=1-2\"",
        "href=\"https://codepen.io/jan_kowalski/pen/PoZgQWE\" rel=\"noopener\">Kod</a>",
        "href=\"https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l\" rel=\"noopener\">https://bsky.app/profile/jay.bsky.team/post/3l6oveex3ii2l</a>",
    ] {
        assert!(html.contains(expected), "missing {expected} in:\n{html}");
    }
    for forbidden in [
        "<iframe",
        "<script",
        "javascript:alert",
        "alert(1)</script>",
        "<img src=\"https://bsky.app/",
        "<img src=\"https://www.reddit.com/",
        "<img src=\"https://old.reddit.com/",
        "<img src=\"https://codepen.io/",
        "<img src=\"https://www.figma.com/",
    ] {
        assert!(
            !html.contains(forbidden),
            "unexpected {forbidden} in:\n{html}"
        );
    }

    let md = zip_of(&export_with("markdown-zip", &input));
    assert_eq!(text_of(&md, "Skarbiec/Social.md"), note);
}
