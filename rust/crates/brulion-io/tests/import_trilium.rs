//! Trilium importer (`tst_io_import_trilium.cpp`): real exports (`tests/core/io/fixtures/trilium`,
//! made by Trilium servers 0.106, 0.99 and 0.63), synthetic exports built in the test (hostile and
//! damaged ones included) and the content conversion (CKEditor HTML, Turndown Markdown) on its own;
//! canvas notes as one drawing (an SVG with the Excalidraw scene, `brulion-drawing`).

mod imp;

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use brulion_dates::QtLocale;
use brulion_drawing::excalidraw::{
    HEAD_BYTES, MAX_SCENE_BYTES, looks_like_excalidraw_svg, svg_payload,
};
use brulion_drawing::svgwrite::{SvgOptions, safe_data_url, to_svg};
use brulion_drawing::{Drawing, ElementType, editable as drawing_editable, read_drawing};
use brulion_io::importer::{ImportOptions, ImportResult};
use brulion_io::importers::builtin_registry;
use brulion_io::trilium;
use brulion_io::{FileEntry, InputFile, ZipReadOptions, read_zip};
use brulion_markdown::{Value, VariantMap};
use brulion_util::unicode::case_fold;
use imp::*;
use regex::Regex;
use serde_json::{Value as JVal, json};

const TRILIUM_FIXTURES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../tests/data/io/fixtures/trilium"
);

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{TRILIUM_FIXTURES}/{name}"))
        .unwrap_or_else(|e| panic!("read trilium fixture {name}: {e}"))
}

fn import_files(files: &[InputFile], o: &ImportOptions) -> ImportResult {
    import_with("trilium", files, o)
}

fn import_fixture(name: &str) -> ImportResult {
    import_files(&[bytes(name, &fixture(name))], &options("Trilium"))
}

fn sorted<const N: usize>(mut list: [&str; N]) -> Vec<String> {
    list.sort_unstable();
    list.into_iter().map(str::to_owned).collect()
}

fn sorted_vec(mut list: Vec<String>) -> Vec<String> {
    list.sort();
    list
}

fn has_warning(r: &ImportResult, fragment: &str) -> bool {
    r.warnings.iter().any(|w| w.contains(fragment))
}

fn scalar(note: &str, key: &str) -> String {
    frontmatter_of(note)
        .get(key)
        .map(Value::to_qstring)
        .unwrap_or_default()
}

fn list(note: &str, key: &str) -> Vec<String> {
    frontmatter_of(note)
        .get(key)
        .map(Value::to_string_list)
        .unwrap_or_default()
}

#[derive(Debug, PartialEq, Eq)]
enum Plain {
    Scalar(String),
    List(Vec<String>),
}

/// Frontmatter values as strings and string lists (YAML readers differ in the list type).
fn plain(map: &VariantMap) -> BTreeMap<String, Plain> {
    map.iter()
        .map(|(k, v)| {
            let pv = match v {
                Value::List(_) | Value::StringList(_) => Plain::List(v.to_string_list()),
                _ => Plain::Scalar(v.to_qstring()),
            };
            (k.clone(), pv)
        })
        .collect()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn count_bytes(haystack: &[u8], needle: &[u8]) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            count += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    count
}

// --- synthetic exports -------------------------------------------------------------------------

/// A note of a synthetic `!!!meta.json`.
#[derive(Clone)]
struct Meta {
    id: String,
    title: String,
    data: String,
    dir: String,
    children: Vec<Meta>,
    attributes: Vec<JVal>,
    note_type: String,
    mime: String,
    prefix: String,
    clone: bool,
    attachments: Vec<JVal>,
}

impl Meta {
    fn new(id: &str, title: &str) -> Meta {
        Meta {
            id: id.to_owned(),
            title: title.to_owned(),
            data: String::new(),
            dir: String::new(),
            children: Vec::new(),
            attributes: Vec::new(),
            note_type: "text".to_owned(),
            mime: "text/html".to_owned(),
            prefix: String::new(),
            clone: false,
            attachments: Vec::new(),
        }
    }

    fn data(mut self, s: &str) -> Self {
        self.data = s.to_owned();
        self
    }

    fn dir(mut self, s: &str) -> Self {
        self.dir = s.to_owned();
        self
    }

    fn children(mut self, c: Vec<Meta>) -> Self {
        self.children = c;
        self
    }

    fn attributes(mut self, a: Vec<JVal>) -> Self {
        self.attributes = a;
        self
    }

    fn note_type(mut self, t: &str) -> Self {
        self.note_type = t.to_owned();
        self
    }

    fn mime(mut self, m: &str) -> Self {
        self.mime = m.to_owned();
        self
    }

    fn prefix(mut self, p: &str) -> Self {
        self.prefix = p.to_owned();
        self
    }

    fn clone_note(mut self) -> Self {
        self.clone = true;
        self
    }

    fn attachments(mut self, a: Vec<JVal>) -> Self {
        self.attachments = a;
        self
    }

    fn to_json(&self) -> JVal {
        let mut o = serde_json::Map::new();
        o.insert("isClone".to_owned(), json!(self.clone));
        o.insert("noteId".to_owned(), json!(self.id));
        o.insert("title".to_owned(), json!(self.title));
        o.insert("type".to_owned(), json!(self.note_type));
        o.insert("mime".to_owned(), json!(self.mime));
        o.insert(
            "attributes".to_owned(),
            JVal::Array(self.attributes.clone()),
        );
        o.insert("format".to_owned(), json!("html"));
        o.insert(
            "prefix".to_owned(),
            if self.prefix.is_empty() {
                JVal::Null
            } else {
                json!(self.prefix)
            },
        );
        if !self.data.is_empty() {
            o.insert("dataFileName".to_owned(), json!(self.data));
        }
        if !self.dir.is_empty() {
            o.insert("dirFileName".to_owned(), json!(self.dir));
        }
        if !self.attachments.is_empty() {
            o.insert(
                "attachments".to_owned(),
                JVal::Array(self.attachments.clone()),
            );
        }
        if !self.children.is_empty() {
            o.insert(
                "children".to_owned(),
                JVal::Array(self.children.iter().map(Meta::to_json).collect()),
            );
        }
        JVal::Object(o)
    }
}

fn label(name: &str, value: &str) -> JVal {
    json!({"type": "label", "name": name, "value": value, "isInheritable": false})
}

fn relation(name: &str, target: &str) -> JVal {
    json!({"type": "relation", "name": name, "value": target, "isInheritable": false})
}

fn meta_json_version(top: &[Meta], format_version: i32) -> Vec<u8> {
    let files: Vec<JVal> = top.iter().map(Meta::to_json).collect();
    json!({
        "formatVersion": format_version,
        "appVersion": "0.106.0",
        "files": files,
    })
    .to_string()
    .into_bytes()
}

fn meta_json(top: &[Meta]) -> Vec<u8> {
    meta_json_version(top, 2)
}

/// A text note's page as the HTML export writes it.
fn page(title: &str, content: &str) -> Vec<u8> {
    let esc = brulion_qt::to_html_escaped(title);
    format!(
        "<html>\n<head>\n<meta charset=\"utf-8\">\n<title data-trilium-title>{esc}</title>\n\
</head>\n<body>\n<div class=\"content\">\n<h1 data-trilium-h1>{esc}</h1>\n\
<div class=\"ck-content\">{content}</div>\n</div>\n</body>\n</html>\n"
    )
    .into_bytes()
}

fn import_zip(entries: &[FileEntry]) -> ImportResult {
    import_files(&[zip("trilium.zip", entries)], &options("Trilium"))
}

/// Targets of the wiki links and embeds of a page (`[[target|…]]`, `![[target#…]]`).
fn wiki_targets(text: &str) -> Vec<String> {
    let link = Regex::new(r"\[\[([^\]|#\n]+)").expect("valid pattern");
    link.captures_iter(text)
        .map(|m| m[1].trim().to_owned())
        .collect()
}

/// An attachment of a synthetic meta.
fn attachment(id: &str, title: &str, mime: &str, file: &str) -> JVal {
    json!({
        "attachmentId": id,
        "title": title,
        "role": if mime.starts_with("image/") { "image" } else { "file" },
        "mime": mime,
        "dataFileName": file,
    })
}

/// JSON written with single quotes: every `'` becomes `"`.
fn sq_json(text: &str) -> Vec<u8> {
    text.replace('\'', "\"").into_bytes()
}

/// A file of a synthetic export with its attachment's meta.
#[derive(Clone)]
struct ExportFile {
    meta: JVal,
    name: String,
    data: Vec<u8>,
}

/// A synthetic export of the canvas note `title` (id "c1", content `scene`) with its attachments,
/// and other notes after it.
fn canvas_export(
    scene: &[u8],
    files: &[ExportFile],
    others: &[Meta],
    title: &str,
) -> Vec<FileEntry> {
    let data_name = format!("{title}.json");
    let mut canvas = Meta::new("c1", title)
        .data(&data_name)
        .note_type("canvas")
        .mime("application/json");
    let mut entries: Vec<FileEntry> = Vec::new();
    for f in files {
        canvas.attachments.push(f.meta.clone());
        entries.push(entry(&f.name, &f.data));
    }
    let mut top = vec![canvas];
    top.extend(others.iter().cloned());
    entries.insert(0, entry("!!!meta.json", &meta_json(&top)));
    entries.push(entry(&data_name, scene));
    entries
}

/// Trilium's picture of the canvas `title`: the attachment "canvas-export.svg" (or ".png").
fn canvas_picture(data: &[u8], title: &str, extension: &str) -> ExportFile {
    let file = format!("{title}_canvas-export.{extension}");
    let mime = if extension == "svg" {
        "image/svg+xml"
    } else {
        "image/png"
    };
    ExportFile {
        meta: attachment("x1", &format!("canvas-export.{extension}"), mime, &file),
        name: file,
        data: data.to_vec(),
    }
}

/// An image attachment `title` of the canvas "Szkic ćwiczeń".
fn canvas_attachment(id: &str, title: &str, mime: &str, data: &[u8]) -> ExportFile {
    let suffix = if title.contains('.') { "" } else { ".png" };
    let file = format!("Szkic ćwiczeń_{title}{suffix}");
    ExportFile {
        meta: attachment(id, title, mime, &file),
        name: file,
        data: data.to_vec(),
    }
}

/// The scene embedded in a drawing's SVG, as JSON.
fn embedded_scene(svg: &[u8]) -> JVal {
    svg_payload(svg)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<JVal>(&bytes).ok())
        .unwrap_or_else(|| json!({}))
}

/// The ids of a drawing's elements: those Brulion draws, then the foreign ones.
fn element_ids(d: &Drawing) -> Vec<String> {
    let mut ids: Vec<String> = d.strokes.iter().map(|s| s.id.clone()).collect();
    for v in &d.foreign {
        ids.push(v.get("id").to_qstring());
    }
    ids
}

fn canvas_strokes() -> Vec<u8> {
    sq_json(
        "{'type':'excalidraw','version':2,'source':'https://triliumnotes.org','elements':[\
         {'id':'k1','type':'freedraw','x':10,'y':20,'width':40,'height':10,'angle':0,'strokeColor':'#1e1e1e',\
         'backgroundColor':'transparent','fillStyle':'solid','strokeWidth':2,'strokeStyle':'solid','roughness':1,\
         'opacity':100,'groupIds':[],'frameId':null,'roundness':null,'seed':1,'version':3,'versionNonce':5,\
         'isDeleted':false,'boundElements':null,'updated':1761568000000,'link':null,'locked':false,\
         'points':[[0,0],[20,5],[40,10]],'pressures':[0.3,0.5,0.7],'simulatePressure':false,\
         'lastCommittedPoint':null,'customData':{'notatka':'źdźbło żyta'}},\
         {'id':'k2','type':'freedraw','x':60,'y':20,'width':0,'height':30,'angle':0,'strokeColor':'#e03131',\
         'backgroundColor':'transparent','fillStyle':'solid','strokeWidth':1,'strokeStyle':'solid','roughness':1,\
         'opacity':100,'groupIds':[],'roundness':null,'seed':2,'version':2,'versionNonce':6,'isDeleted':false,\
         'boundElements':null,'updated':1761568000000,'link':null,'locked':false,'points':[[0,0],[0,15],[0,30]],\
         'pressures':[],'simulatePressure':true}],'files':{},\
         'appState':{'scrollX':0,'scrollY':0,'zoom':{'value':1},'gridModeEnabled':false,\
         'viewBackgroundColor':'transparent'}}",
    )
}

const CANVAS_PICTURE_ROOT: &[u8] = b"<svg version='1.1' xmlns='http://www.w3.org/2000/svg' viewBox='0 0 240 120' width='240' height='120' class='trilium-drawing-picture'>";

fn canvas_picture_bytes() -> Vec<u8> {
    let mut out = CANVAS_PICTURE_ROOT.to_vec();
    out.extend_from_slice(
        b"<!-- svg-source:excalidraw --><style>@media (prefers-color-scheme: dark){svg.trilium-drawing-picture\
          {filter:invert(93%) hue-rotate(180deg)}}</style><defs><style class='style-fonts'>@font-face{\
          font-family:Excalifont;src:url(data:font/woff2;base64,d09GMgABAAAAAA)}</style></defs>\
          <rect x='0' y='0' width='240' height='120' fill='#ffffff'/><path d='M10 20 L50 30' \
          stroke='#1e1e1e'/><path d='M60 20 L60 50' stroke='#e03131'/></svg>",
    );
    out
}

/// The conversion of one text note with references resolved by name: `X.html` -> [[X]].
fn test_resolver() -> trilium::Resolver {
    let scheme = Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("valid pattern");
    trilium::Resolver {
        link: Some(Rc::new(move |href: &str, label: &str, reference: bool| {
            if scheme.is_match(href) {
                return None;
            }
            if href.starts_with("#root") {
                return Some(label.to_owned()); // a note outside the export
            }
            let name = href.split('.').next().unwrap_or("");
            if reference {
                Some(format!("[[{name}]]"))
            } else {
                Some(format!("[[{name}|{label}]]"))
            }
        })),
        image: Some(Rc::new(|src: &str, _alt: &str| format!("![[{src}]]"))),
        include: Some(Rc::new(|id: &str| format!("![[note {id}]]"))),
    }
}

// --- detection ---------------------------------------------------------------------------------

#[test]
fn detect() {
    let rows: [(&str, Vec<InputFile>, &str); 10] = [
        (
            "HTML export",
            vec![bytes("a.zip", &fixture("html.zip"))],
            "trilium",
        ),
        (
            "Markdown export",
            vec![bytes("a.zip", &fixture("markdown.zip"))],
            "trilium",
        ),
        (
            "0.63 export",
            vec![bytes("a.zip", &fixture("0.63-html.zip"))],
            "trilium",
        ),
        (
            "unpacked into a folder",
            vec![
                bytes("Eksport/!!!meta.json", &meta_json(&[])),
                bytes("Eksport/a.html", &page("a", "<p>x</p>")),
            ],
            "trilium",
        ),
        (
            "damaged meta",
            vec![
                bytes("!!!meta.json", b"{ zepsute"),
                bytes("a.html", b"<p>x</p>"),
            ],
            "trilium",
        ),
        (
            "other app's meta.json",
            vec![
                bytes("meta.json", &meta_json(&[])),
                bytes("a.html", b"<p>x</p>"),
            ],
            "html",
        ),
        (
            "plain HTML",
            vec![bytes("strona.html", b"<p>x</p>")],
            "html",
        ),
        // Trilium's export of a single note has no meta: the generic importers take it.
        (
            "single note HTML",
            vec![bytes("o.html", &fixture("single-ogrod.html"))],
            "html",
        ),
        (
            "single note Markdown",
            vec![bytes("o.md", &fixture("single-ogrod.md"))],
            "markdown",
        ),
        ("Markdown", vec![bytes("a.md", b"# x")], "markdown"),
    ];
    let reg = builtin_registry();
    for (name, files, expected) in rows {
        assert_eq!(
            reg.detect_importer(&files, false).map(|i| i.id()),
            Some(expected),
            "{name}"
        );
    }
}

// --- the real exports --------------------------------------------------------------------------

#[test]
fn whole_tree() {
    let r = import_fixture("html.zip");
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Archiwum.md",
            "Trilium/Archiwum/Bardzo długi tytuł notatki o planowaniu ogrodu warzywnego na sezon 2026 i dalej.md",
            "Trilium/Archiwum/Zarchiwizowana notatka.md",
            "Trilium/Inne typy/Mapa myśli.md",
            "Trilium/Inne typy/Mapa relacji.md",
            "Trilium/Inne typy/Pusta notatka.md",
            "Trilium/Inne typy/Strona WWW.md",
            "Trilium/Inne typy/widok.html.md",
            "Trilium/Osoby/Jan Kowalski.md",
            "Trilium/Projekty.md",
            "Trilium/Projekty/Biblioteka.md",
            "Trilium/Projekty/Biblioteka/Część I - Rozdział 1 Gleba.md",
            "Trilium/Projekty/Biblioteka/Rozdział 2 Nawożenie.md",
            "Trilium/Projekty/Diagram przepływu.md",
            "Trilium/Projekty/Kod.md",
            "Trilium/Projekty/Kod/Analiza plonów.md",
            "Trilium/Projekty/Kod/Notatka Markdown.md",
            "Trilium/Projekty/Kod/dane.md",
            "Trilium/Projekty/Kod/skrypt.js.md",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Trilium/Projekty/Spotkanie 2026-10-14.md",
            "Trilium/Projekty/Szkic grządek.md",
            "Trilium/Projekty/Untitled.md",
            "Trilium/Projekty/Zadania 2.md",
            "Trilium/Projekty/Zadania.md",
            "Trilium/Szablony/Osoba (szablon).md",
            "assets/Trilium/Inne typy/Mapa myśli.json",
            "assets/Trilium/Projekty/Diagram przepływu.svg",
            "assets/Trilium/Projekty/Ogród plan budżet/lista zakupów.txt",
            "assets/Trilium/Projekty/Ogród plan budżet/zdjęcie grządki.png",
            "assets/Trilium/Projekty/Szkic grządek.svg",
            "assets/Trilium/Projekty/kropka.png",
            "assets/Trilium/Projekty/umowa.pdf",
            "journals/2025-12-31.md",
            "journals/2026-10-14.md",
            "journals/2026-10-16.md",
        ])
    );
    // The protected note, three notes without a counterpart, links out of the export.
    assert_eq!(r.warnings.len(), 3, "{:?}", r.warnings);
    assert!(has_warning(&r, "1 protected note"));
    assert!(has_warning(
        &r,
        "“Wyszukiwanie: projekty”, “Mapa notatek”, “Notatka renderowana”"
    ));
    assert!(has_warning(&r, "only their text was kept"));
    // Attachments are the exported bytes.
    let zip = read_zip(
        &fixture("html.zip"),
        &mut Vec::new(),
        &ZipReadOptions::default(),
    );
    assert_eq!(
        file_at(&r, "assets/Trilium/Projekty/kropka.png")
            .unwrap()
            .data,
        entry_data(&zip, "root/Projekty/kropka.png")
    );
    assert_eq!(
        file_at(
            &r,
            "assets/Trilium/Projekty/Ogród plan budżet/zdjęcie grządki.png"
        )
        .unwrap()
        .data,
        entry_data(&zip, "root/Projekty/Ogród planbudżet_zdjęcie grządki.png")
    );
    // The canvas: one drawing — Trilium's picture with the scene inside.
    let canvas = &file_at(&r, "assets/Trilium/Projekty/Szkic grządek.svg")
        .unwrap()
        .data;
    let picture = entry_data(&zip, "root/Projekty/Szkic grządek_canvas-export.svg");
    let gt = picture.iter().position(|&b| b == b'>').unwrap();
    assert!(canvas.starts_with(&picture[..=gt]));
    assert!(find_bytes(canvas, b"<rect x=\"5\" y=\"5\" width=\"90\"").is_some());
    assert!(canvas.ends_with(&picture[gt + 1..]));
    assert!(looks_like_excalidraw_svg(
        &canvas[..canvas.len().min(HEAD_BYTES)]
    ));
    let d = read_drawing(canvas).expect("valid drawing");
    assert!(drawing_editable(&d));
    assert_eq!(d.strokes.len(), 2);
    assert_eq!(d.strokes[0].id, "r1");
    assert_eq!(d.strokes[0].r#type, ElementType::Rectangle);
    assert_eq!(d.strokes[1].id, "t1");
    assert_eq!(d.strokes[1].text, "Grządka");
    // Daily notes are appended to existing ones.
    assert!(file_at(&r, "journals/2026-10-16.md").unwrap().append);
}

#[test]
fn pages() {
    let both: [(&str, &str, &str); 21] = [
        // Every link names the page by its vault path; the children follow the content (as
        // Trilium shows them), image notes embedded, file notes linked.
        (
            "tags and properties",
            "Trilium/Projekty.md",
            "---\ntags:\n  - projekt\nstatus: w toku\n---\nWszystkie bieżące projekty. Zobacz też \
[[Trilium/Archiwum|Archiwum]].\n\n---\n\n\
- [[Trilium/Projekty/Ogród plan budżet|Ogród: plan/budżet?]]\n\
- [[Trilium/Projekty/Zadania|Zadania]]\n- [[Trilium/Projekty/Zadania 2|Zadania]]\n\
- [[Trilium/Projekty/Kod|Kod]]\n- [[Trilium/Projekty/Biblioteka|Biblioteka]]\n\
- [[Trilium/Projekty/Diagram przepływu|Diagram przepływu]]\n\
- [[Trilium/Projekty/Szkic grządek|Szkic grządek]]\n- ![[assets/Trilium/Projekty/kropka.png]]\n\
- [[assets/Trilium/Projekty/umowa.pdf|umowa.pdf]]\n\
- [[Trilium/Projekty/Spotkanie 2026-10-14|Spotkanie 2026-10-14]]\n\
- [[Trilium/Projekty/Untitled|???]]\n",
        ),
        (
            "done task",
            "Trilium/Projekty/Zadania 2.md",
            "Drugi notatnik o tym samym tytule (rodzeństwo z duplikatem nazwy).\n\n- [x] Zrobione zadanie\n",
        ),
        (
            "folder page",
            "Trilium/Projekty/Kod.md",
            "- [[Trilium/Projekty/Kod/skrypt.js|skrypt.js]]\n- [[Trilium/Projekty/Kod/dane|dane]]\n\
- [[Trilium/Projekty/Kod/Notatka Markdown|Notatka Markdown]]\n\
- [[Trilium/Projekty/Kod/Analiza plonów|Analiza plonów]]\n",
        ),
        (
            "book with a prefixed child",
            "Trilium/Projekty/Biblioteka.md",
            "- [[Trilium/Projekty/Biblioteka/Część I - Rozdział 1 Gleba|Część I - Rozdział 1: Gleba]]\n\
- [[Trilium/Projekty/Biblioteka/Rozdział 2 Nawożenie|Rozdział 2: Nawożenie]]\n",
        ),
        // The clone placement and the other children (not the protected one).
        (
            "clone placement",
            "Trilium/Archiwum.md",
            "Stare rzeczy.\n\n---\n\n- [[Trilium/Projekty/Spotkanie 2026-10-14|2026 - Spotkanie 2026-10-14]]\n\
- [[Trilium/Archiwum/Zarchiwizowana notatka|Zarchiwizowana notatka]]\n\
- [[Trilium/Archiwum/Bardzo długi tytuł notatki o planowaniu ogrodu warzywnego na sezon 2026 i dalej|\
Bardzo długi tytuł notatki o planowaniu ogrodu warzywnego na sezon 2026 i dalej]]\n",
        ),
        (
            "title made of forbidden characters",
            "Trilium/Projekty/Untitled.md",
            "---\naliases:\n  - \"???\"\n---\nTytuł złożony wyłącznie z niedozwolonych znaków.\n",
        ),
        (
            "template",
            "Trilium/Szablony/Osoba (szablon).md",
            "---\ntelefon: \"\"\nurodziny: \"\"\npracodawca: \"\"\n---\nSzablon notatki o osobie.\n",
        ),
        (
            "python code",
            "Trilium/Projekty/Kod/Analiza plonów.md",
            "```python\ndef plon(kg: float) -> str:\n    return f\"Zebrano {kg} kg — świetnie!\"\n```\n",
        ),
        (
            "javascript code",
            "Trilium/Projekty/Kod/skrypt.js.md",
            "```javascript\n// Licznik grządek\nconst grządki = [\"marchew\", \"pietruszka\"];\n\
api.log(`Liczba: ${grządki.length}`);\n```\n",
        ),
        (
            "html code",
            "Trilium/Inne typy/widok.html.md",
            "```html\n<p>Widok renderowany: <b>ąęś</b></p>\n```\n",
        ),
        (
            "markdown code",
            "Trilium/Projekty/Kod/Notatka Markdown.md",
            "# Notatka w Markdown\n\nLink do [[Trilium/Projekty/Ogród plan budżet|planu ogrodu]] i \
**pogrubienie**.\n\n- [ ] zadanie w Markdown\n- [x] zrobione\n",
        ),
        (
            "mermaid",
            "Trilium/Projekty/Diagram przepływu.md",
            "![[assets/Trilium/Projekty/Diagram przepływu.svg]]\n\n```mermaid\ngraph LR\n    A[Siew] --> B[Zbiór]\n```\n",
        ),
        (
            "canvas",
            "Trilium/Projekty/Szkic grządek.md",
            "![[assets/Trilium/Projekty/Szkic grządek.svg]]\n",
        ),
        (
            "mind map",
            "Trilium/Inne typy/Mapa myśli.md",
            "- Ogród\n\t- Warzywa\n\t- Kwiaty\n\n[[assets/Trilium/Inne typy/Mapa myśli.json|Mapa myśli.json]]\n",
        ),
        (
            "relation map",
            "Trilium/Inne typy/Mapa relacji.md",
            "- [[Trilium/Osoby/Jan Kowalski|Jan Kowalski]]\n- [[Trilium/Projekty|Projekty]]\n",
        ),
        (
            "web view",
            "Trilium/Inne typy/Strona WWW.md",
            "<https://example.org/>\n",
        ),
        ("empty note", "Trilium/Inne typy/Pusta notatka.md", ""),
        (
            "journal",
            "journals/2026-10-14.md",
            "Spotkanie w sprawie działki: [[Trilium/Projekty/Spotkanie 2026-10-14|Spotkanie 2026-10-14]].\n\n\
- [x] Zadzwonić do sąsiada\n",
        ),
        (
            "journal with a property",
            "journals/2026-10-16.md",
            "---\nnastrój: dobry\n---\nDziś: **sadzenie czosnku**.\n\n- [ ] Posadzić czosnek o 10:00\n\
- [/] Grabienie liści\n\nZobacz [[Trilium/Projekty/Zadania|Zadania]].\n",
        ),
        (
            "journal of another year",
            "journals/2025-12-31.md",
            "Podsumowanie roku. Sylwester 🎆\n",
        ),
        // Trilium has no inline tags: "#archived" in the text is no tag in Brulion either.
        (
            "hashtag in the text",
            "Trilium/Archiwum/Zarchiwizowana notatka.md",
            "Ukryta w drzewie przez \\#archived, ale eksportowana.\n",
        ),
    ];
    let html = import_fixture("html.zip");
    let md = import_fixture("markdown.zip");
    for (fname, r) in [("html.zip", &html), ("markdown.zip", &md)] {
        for (name, path, content) in both {
            assert_eq!(text_at(r, path), content, "{fname} {name}");
        }
    }
    assert_eq!(
        text_at(&html, "Trilium/Projekty/Zadania.md"),
        "- [x] Kupić nasiona marchwi\n- [ ] Przekopać grządkę (ok. 2 h)\n\
- [/] Zamówić **kompostownik**\n- [ ] Szklarnia?\n- [-] Oczko wodne\n\
\t- [ ] zagnieżdżone: wybrać folię\n"
    );
    assert_eq!(
        text_at(&md, "Trilium/Projekty/Zadania.md"),
        concat!(
            "- [x] Kupić nasiona marchwi\n",
            "- [ ] Przekopać grządkę (ok. 2 h)\n",
            "- [/] Zamówić **kompostownik**\n",
            "- [ ] Szklarnia?\n",
            "- [-] Oczko wodne\n",
            "    - [ ] zagnieżdżone: wybrać folię\n",
        )
    );
}

#[test]
fn person_properties() {
    for f in ["html.zip", "markdown.zip"] {
        let text = text_at(&import_fixture(f), "Trilium/Osoby/Jan Kowalski.md");
        let fm = frontmatter_of(&text);
        assert_eq!(scalar(&text, "telefon"), "000 000 000", "{f}");
        assert_eq!(scalar(&text, "urodziny"), "1990-01-31", "{f}");
        assert_eq!(
            scalar(&text, "opis"),
            "Ma \"cudzysłowy\", przecinki, #hasze i: dwukropki",
            "{f}"
        );
        assert_eq!(
            scalar(&text, "pracodawca"),
            "[[Trilium/Projekty|Projekty]]",
            "{f}"
        );
        assert!(!fm.contains_key("template"), "{f}");
        assert_eq!(body_of(&text), "Fikcyjna osoba do testów.\n", "{f}");
    }
}

#[test]
fn rich_note() {
    let both = [
        "\\# To nie jest nagłówek",
        "### Nagłówek trzeci — zażółć gęślą jaźń",
        "| **Ogórki** \\| gruntowe | 8 zł |",
        "```python",
        "```javascript",
        "const a = 1 < 2 && true;",
        "```mermaid",
        "> Cytat: „Kto sieje wiatr, ten zbiera burzę.”",
        "> [!tip]",
        "> Wskazówka: podlewaj rano.",
        "> [!warning]",
        "> Uwaga na **przymrozki**!",
        "Wzór w linii $E=mc^2$ i blokowy:",
        "```math",
        "\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}",
        "Przypis do tekstu[^1].",
        "> [!note]- Szczegóły (zwijane)",
        "> Ukryta treść.",
        "Odnośnik referencyjny: [[Trilium/Projekty/Spotkanie 2026-10-14|Spotkanie 2026-10-14]].",
        "Zwykły link wewnętrzny z własnym tekstem: [[Trilium/Osoby/Jan Kowalski|autor planu]]; do klonu przez drugą ścieżkę: [[Trilium/Projekty/Spotkanie 2026-10-14|spotkanie w archiwum]].",
        "Do innego poddrzewa: [[Trilium/Szablony/Osoba (szablon)|Osoba (szablon)]], do folderu: [[Trilium/Projekty/Kod|Kod]], do kodu: [[Trilium/Projekty/Kod/skrypt.js|skrypt.js]], do duplikatu: [[Trilium/Projekty/Zadania 2|Zadania]], do dnia: [[2026-10-16]].",
        "Do notatki chronionej: Sekretne hasła, do wykluczonej: Nie eksportuj, do nieistniejącej: \\[missing note\\].",
        "Załącznik (plik): [[assets/Trilium/Projekty/Ogród plan budżet/lista zakupów.txt|lista zakupów.txt]].",
        "Podgląd linku: [Example Domain](https://example.org/) w zdaniu.",
        "[Artykuł o ogrodach](https://example.org/artykul)",
        "Ikona w linii w tekście.",
        "![[assets/Trilium/Projekty/Ogród plan budżet/zdjęcie grządki.png]]",
        "Zdjęcie grządki (załącznik)",
        "Obraz z notatki-obrazu w linii: ![[assets/Trilium/Projekty/kropka.png]]",
        "![[assets/Trilium/Projekty/Diagram przepływu.svg]]",
        "![[Trilium/Projekty/Zadania]]",
        // The last line of a code block has no indentation of the pretty-printed page.
        "    A[Start] --> B[Koniec]",
    ];
    let html_text = text_at(
        &import_fixture("html.zip"),
        "Trilium/Projekty/Ogród plan budżet.md",
    );
    let md_text = text_at(
        &import_fixture("markdown.zip"),
        "Trilium/Projekty/Ogród plan budżet.md",
    );
    for (fname, text) in [("html.zip", &html_text), ("markdown.zip", &md_text)] {
        let lines: Vec<&str> = text.split('\n').collect();
        for line in both {
            assert!(
                lines.contains(&line),
                "{fname} missing {line:?} in:\n{text}"
            );
        }
    }
    let html_lines: Vec<&str> = html_text.split('\n').collect();
    for (name, line) in [
        (
            "html inline formatting",
            "Plan ogrodu na rok 2026. Tekst **pogrubiony**, *kursywa*, podkreślenie, ~~przekreślenie~~, `kod_w_linii()`, H2O, m2, `Ctrl`+`S`, ==zaznaczenie==, czerwony tekst i emoji 🌱.",
        ),
        (
            "html escaping",
            "Znaki specjalne: \\<script>alert(1)\\</script>, \\*gwiazdki\\*, \\_podkreślniki\\_, [nawiasy], a&b, 100% i \\ukośnik.",
        ),
        ("html lists", "5) Lista od piątki"),
        (
            "html footnote",
            "[^1]: Treść przypisu z *ogonkami*: ąćęłńóśźż.",
        ),
    ] {
        assert!(html_lines.contains(&line), "{name}:\n{html_text}");
    }
    let md_lines: Vec<&str> = md_text.split('\n').collect();
    for (name, line) in [
        (
            "markdown inline formatting",
            "Plan ogrodu na rok 2026. Tekst **pogrubiony**, _kursywa_, podkreślenie, ~~przekreślenie~~, `kod_w_linii()`, H2O, m2, `Ctrl`+`S`, ==zaznaczenie==, czerwony tekst i emoji 🌱.",
        ),
        (
            "markdown escaping",
            "Znaki specjalne: \\<script\\>alert(1)\\</script\\>, \\*gwiazdki\\*, \\_podkreślniki\\_, \\[nawiasy\\], a&b, 100% i \\\\ukośnik.",
        ),
        ("markdown lists", "5)  Lista od piątki"),
        (
            "markdown footnote",
            "[^1]: Treść przypisu z _ogonkami_: ąćęłńóśźż.",
        ),
    ] {
        assert!(md_lines.contains(&line), "{name}:\n{md_text}");
    }
}

#[test]
fn rich_note_frontmatter() {
    let text = text_at(
        &import_fixture("html.zip"),
        "Trilium/Projekty/Ogród plan budżet.md",
    );
    let fm = frontmatter_of(&text);
    assert_eq!(list(&text, "aliases"), ["Ogród: plan/budżet?"]);
    assert_eq!(list(&text, "tags"), ["ważne"]);
    assert_eq!(scalar(&text, "priorytet"), "wysoki");
    assert_eq!(
        scalar(&text, "autor"),
        "[[Trilium/Osoby/Jan Kowalski|Jan Kowalski]]"
    );
    assert_eq!(
        scalar(&text, "inspiracja"),
        "[[Trilium/Projekty/Biblioteka/Część I - Rozdział 1 Gleba|Rozdział 1: Gleba]]"
    );
    assert!(!fm.contains_key("iconClass"));
    assert!(!fm.contains_key("includeNoteLink"));
    // Every attachment is shown by the content, none is listed again.
    assert!(!text.contains("zdjęcie grządki.png|"));
}

#[test]
fn markdown_export_matches_html_export() {
    let html = import_fixture("html.zip");
    let md = import_fixture("markdown.zip");
    assert_eq!(paths_of(&md), paths_of(&html));
    assert_eq!(md.warnings, html.warnings);
}

#[test]
fn subtree() {
    for f in ["subtree-projekty-html.zip", "subtree-projekty-markdown.zip"] {
        let r = import_fixture(f);
        assert!(file_at(&r, "Trilium/Projekty.md").is_some(), "{f}");
        assert!(
            file_at(&r, "Trilium/Projekty/Kod/skrypt.js.md").is_some(),
            "{f}"
        );
        assert!(!paths_of(&r).join("\n").contains("journals/"), "{f}");
        let text = text_at(&r, "Trilium/Projekty/Ogród plan budżet.md");
        // Links to notes outside the subtree keep their text; relations to them are gone.
        assert!(
            text.contains("Zwykły link wewnętrzny z własnym tekstem: autor planu;"),
            "{f}:\n{text}"
        );
        assert!(
            text.contains(
                "Do innego poddrzewa: Osoba (szablon), do folderu: [[Trilium/Projekty/Kod|Kod]]"
            ),
            "{f}:\n{text}"
        );
        assert!(text.contains("do dnia: 16 - Piątek."), "{f}:\n{text}");
        assert!(!frontmatter_of(&text).contains_key("autor"), "{f}");
        assert_eq!(
            scalar(&text, "inspiracja"),
            "[[Trilium/Projekty/Biblioteka/Część I - Rozdział 1 Gleba|Rozdział 1: Gleba]]",
            "{f}"
        );
        assert_eq!(r.warnings.len(), 1, "{f}: {:?}", r.warnings);
        assert!(has_warning(&r, "only their text was kept"), "{f}");
    }
}

#[test]
fn protected_session() {
    // Exported while a protected session was open: the protected note is there, the clone whose
    // first place is outside the export is a whole note with its prefix.
    let r = import_fixture("archiwum-protected-session.zip");
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Archiwum.md",
            "Trilium/Archiwum/2026 - Spotkanie 2026-10-14.md",
            "Trilium/Archiwum/Bardzo długi tytuł notatki o planowaniu ogrodu warzywnego na sezon 2026 i dalej.md",
            "Trilium/Archiwum/Sekretne hasła.md",
            "Trilium/Archiwum/Zarchiwizowana notatka.md",
        ])
    );
    assert_eq!(
        list(
            &text_at(&r, "Trilium/Archiwum/2026 - Spotkanie 2026-10-14.md"),
            "aliases"
        ),
        ["Spotkanie 2026-10-14"]
    );
    assert!(r.warnings.is_empty());
}

#[test]
fn older_versions() {
    let rows: [(&str, &str, &str, &str); 12] = [
        // 0.99 points the mermaid image at the note's .dat file: its rendered SVG is shown.
        (
            "0.99 html mermaid image",
            "0.99-subtree-projekty-html.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "![[assets/Trilium/Projekty/Diagram przepływu.svg]]",
        ),
        (
            "0.99 html attachment named by its title",
            "0.99-subtree-projekty-html.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "![[assets/Trilium/Projekty/Ogród plan budżet/zdjęcie grządki.png]]",
        ),
        (
            "0.99 markdown unescaped html",
            "0.99-subtree-projekty-markdown.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Znaki specjalne: \\<script>alert(1)\\</script>, \\*gwiazdki\\*, \\_podkreślniki\\_, \\[nawiasy\\], a&b, 100% i \\\\ukośnik.",
        ),
        (
            "0.99 markdown code note (.mkd)",
            "0.99-subtree-projekty-markdown.zip",
            "Trilium/Projekty/Kod/Notatka Markdown.md",
            "Link do [[Trilium/Projekty/Ogród plan budżet|planu ogrodu]] i **pogrubienie**.",
        ),
        (
            "0.63 html links",
            "0.63-html.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Linki: [[Trilium/Projekty/Spotkanie 2026-10-14|Spotkanie 2026-10-14]], [[Trilium/Osoby/Jan Kowalski|autor]], [[Trilium/Projekty/Kod|Kod]], [[Trilium/Projekty/Zadania 2|Zadania]], Sekretne hasła, [[2026-10-16]], [[Trilium/Projekty/Bardzo długi tytuł notatki o planowaniu ogrodu warzywnego na sezon 2026 i dalej|Bardzo długi tytuł notatki o planowaniu ogrodu warzywnego na sezon 2026 i dalej]], [example.org](https://example.org/), załącznik [[assets/Trilium/Projekty/Ogród plan budżet/lista zakupów.txt|lista zakupów.txt]].",
        ),
        (
            "0.63 html old markup",
            "0.63-html.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Tekst **pogrubiony**, *kursywa*, podkreślenie, ~~przekreślenie~~, `kod()`, H2O, ==zaznaczenie==, czerwony 🌱.",
        ),
        (
            "0.63 html math",
            "0.63-html.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Wzór $E=mc^2$.",
        ),
        (
            "0.63 markdown strike and literal tag",
            "0.63-markdown.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Tekst **pogrubiony**, _kursywa_, podkreślenie, ~~przekreślenie~~, `kod()`, H2O, zaznaczenie, czerwony 🌱.",
        ),
        (
            "0.63 markdown math",
            "0.63-markdown.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "Wzór $E=mc^2$.",
        ),
        // Attachment names with spaces, unencoded (not valid CommonMark).
        (
            "0.63 markdown raw attachment names",
            "0.63-markdown.zip",
            "Trilium/Projekty/Ogród plan budżet.md",
            "![[assets/Trilium/Projekty/Ogród plan budżet/zdjęcie grządki.png]]",
        ),
        (
            "0.63 day note",
            "0.63-html.zip",
            "journals/2026-10-16.md",
            "- [ ] Posadzić czosnek",
        ),
        (
            "0.63 mermaid without image",
            "0.63-html.zip",
            "Trilium/Projekty/Diagram przepływu.md",
            "```mermaid",
        ),
    ];
    let mut cache: BTreeMap<&str, ImportResult> = BTreeMap::new();
    for (name, fname, path, line) in rows {
        let r = cache.entry(fname).or_insert_with(|| import_fixture(fname));
        let text = text_at(r, path);
        assert!(
            text.split('\n').any(|l| l == line),
            "{name} missing {line:?} in:\n{text}"
        );
        // The automatic relations of old versions are not properties.
        assert!(
            !text.contains("internalLink") && !text.contains("imageLink"),
            "{name}"
        );
    }
}

#[test]
fn older_versions_list_no_attachment_twice() {
    // The attachments shown in the text are not listed again at its end.
    for f in [
        "0.63-html.zip",
        "0.63-markdown.zip",
        "0.99-subtree-projekty-markdown.zip",
    ] {
        let text = text_at(&import_fixture(f), "Trilium/Projekty/Ogród plan budżet.md");
        assert_eq!(text.matches("zdjęcie grządki.png").count(), 1, "{f}");
        assert_eq!(text.matches("lista zakupów.txt|").count(), 1, "{f}");
    }
}

#[test]
fn canvas_of_older_versions() {
    let rows: [(&str, &str, bool); 4] = [
        // 0.99: the attachment's file name cut to 30 characters, its title intact.
        ("0.99 html", "0.99-subtree-projekty-html.zip", true),
        ("0.99 markdown", "0.99-subtree-projekty-markdown.zip", true),
        // 0.63: no attachments, an empty scene — Brulion draws its own (empty) picture.
        ("0.63 html", "0.63-html.zip", false),
        ("0.63 markdown", "0.63-markdown.zip", false),
    ];
    for (name, fname, picture) in rows {
        let r = import_fixture(fname);
        assert_eq!(
            text_at(&r, "Trilium/Projekty/Szkic grządek.md"),
            "![[assets/Trilium/Projekty/Szkic grządek.svg]]\n",
            "{name}"
        );
        assert!(
            file_at(&r, "assets/Trilium/Projekty/Szkic grządek.excalidraw").is_none(),
            "{name}"
        );
        let svg = &file_at(&r, "assets/Trilium/Projekty/Szkic grządek.svg")
            .unwrap()
            .data;
        let d = read_drawing(svg).expect("valid drawing");
        assert!(drawing_editable(&d), "{name}");
        if picture {
            let root = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"60\" ";
            assert!(svg.starts_with(root), "{name}");
            assert_eq!(element_ids(&d), ["r1", "t1"], "{name}");
        } else {
            assert!(element_ids(&d).is_empty(), "{name}");
            assert_eq!(svg, &to_svg(&d, &SvgOptions::default()), "{name}");
            assert!(
                find_bytes(svg, b"width=\"320\" height=\"180\"").is_some(),
                "{name}"
            );
        }
    }
}

#[test]
fn imports_into_the_vault_root() {
    let mut o = options("");
    o.config.journals_folder = "Dziennik".to_owned();
    o.config.journal_file_format = "dd.MM.yyyy".to_owned();
    let r = import_files(&[bytes("a.zip", &fixture("html.zip"))], &o);
    assert!(file_at(&r, "Projekty.md").is_some());
    assert!(file_at(&r, "assets/Trilium/Projekty/kropka.png").is_some());
    assert!(file_at(&r, "Dziennik/16.10.2026.md").is_some());
    assert!(text_at(&r, "Projekty/Ogród plan budżet.md").contains("do dnia: [[16.10.2026]]"));
}

#[test]
fn existing_vault_pages() {
    // A second import into the same folder: pages and attachments get new names, links follow.
    let o = with_existing(
        options("Trilium"),
        &[
            "Trilium/Projekty/Zadania.md",
            "assets/Trilium/Projekty/kropka.png",
        ],
    );
    let r = import_files(&[bytes("a.zip", &fixture("html.zip"))], &o);
    assert!(file_at(&r, "Trilium/Projekty/Zadania 2.md").is_some());
    assert!(file_at(&r, "Trilium/Projekty/Zadania 3.md").is_some());
    assert!(file_at(&r, "Trilium/Projekty/Zadania.md").is_none());
    assert!(file_at(&r, "assets/Trilium/Projekty/kropka 2.png").is_some());
    assert_eq!(r.warnings.len(), 3); // nothing renamed afterwards
    let text = text_at(&r, "Trilium/Projekty/Ogród plan budżet.md");
    assert!(text.contains("![[Trilium/Projekty/Zadania 2]]"), "{text}");
    assert!(
        text.contains("do duplikatu: [[Trilium/Projekty/Zadania 3|Zadania]]"),
        "{text}"
    );
    assert!(
        text.contains("![[assets/Trilium/Projekty/kropka 2.png]]"),
        "{text}"
    );
}

#[test]
fn two_exports_at_once() {
    // Both unpack next to each other: the second export's files are not lost silently.
    let r = import_files(
        &[
            bytes("a.zip", &fixture("html.zip")),
            bytes("b.zip", &fixture("archiwum-protected-session.zip")),
        ],
        &options("Trilium"),
    );
    assert!(file_at(&r, "Trilium/Projekty.md").is_some());
    assert!(has_warning(&r, "appears twice"));
    assert!(has_warning(&r, "not part of the Trilium export"));
}

// --- synthetic exports -------------------------------------------------------------------------

#[test]
fn broken_meta() {
    let rows: [(&str, &[u8]); 4] = [
        ("not json", b"{ \"formatVersion\": 2, \"files\": [ "),
        ("array", b"[1, 2, 3]"),
        (
            "files not a list",
            b"{\"formatVersion\": 2, \"files\": {\"a\": 1}}",
        ),
        ("empty", b""),
    ];
    for (name, meta) in rows {
        let r = import_zip(&[
            entry("!!!meta.json", meta),
            entry("Notatka.html", &page("N", "<p>x</p>")),
        ]);
        assert!(r.files.is_empty(), "{name}");
        assert_eq!(r.warnings.len(), 1, "{name}: {:?}", r.warnings);
        assert!(
            r.warnings[0].contains("!!!meta.json"),
            "{name}: {}",
            r.warnings[0]
        );
    }
}

#[test]
fn share_export() {
    let meta = json!({
        "formatVersion": 2,
        "files": [
            Meta::new("a1", "Strona").data("Strona.html").to_json(),
            {"noImport": true, "dataFileName": "assets/style.css"},
        ],
    })
    .to_string()
    .into_bytes();
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Strona.html", b"<html><body>strona</body></html>"),
        entry("assets/style.css", b"body{}"),
    ]);
    assert!(r.files.is_empty());
    assert_eq!(r.warnings.len(), 1);
    assert!(r.warnings[0].contains("web publishing"));
}

#[test]
fn unknown_format_version() {
    let r = import_zip(&[
        entry(
            "!!!meta.json",
            &meta_json_version(&[Meta::new("a1", "Nowa").data("Nowa.html")], 7),
        ),
        entry("Nowa.html", &page("Nowa", "<p>treść</p>")),
    ]);
    assert_eq!(text_at(&r, "Trilium/Nowa.md"), "treść\n");
    assert_eq!(r.warnings.len(), 1);
    assert!(r.warnings[0].contains("(7)"));
}

#[test]
fn hostile_paths() {
    let rows = [
        ("parent dirs", "../../../../etc/passwd", "../../etc/passwd"),
        ("absolute", "/etc/passwd", "/etc/passwd"),
        (
            "backslashes",
            "..\\..\\Windows\\win.ini",
            "C:\\Windows\\win.ini",
        ),
        ("protected folder", ".brulion/config.json", ".brulion"),
        (
            "control characters",
            "a\u{0001}b.html",
            "tytuł\nz nową\tlinią",
        ),
    ];
    for (name, data_file_name, title) in rows {
        let meta = meta_json(&[Meta::new("root", "root").dir("../..").children(vec![
            Meta::new("z1", title)
                .data(data_file_name)
                .dir("../x")
                .children(vec![Meta::new("z2", "dziecko").data("../../dziecko.html")]),
        ])]);
        let r = import_zip(&[
            entry("!!!meta.json", &meta),
            entry("etc/passwd", &page("x", "<p>wczytane z archiwum</p>")),
            entry("dziecko.html", &page("x", "<p>dziecko</p>")),
        ]);
        assert!(!r.files.is_empty(), "{name}");
        for f in &r.files {
            assert!(
                f.path.starts_with("Trilium/") || f.path.starts_with("assets/Trilium/"),
                "{name}: {}",
                f.path
            );
            for segment in f.path.split('/') {
                assert!(
                    !segment.is_empty() && !segment.starts_with('.'),
                    "{name}: {}",
                    f.path
                );
                assert!(
                    !segment.contains('\\') && !segment.contains('\n') && !segment.contains('\t'),
                    "{name}: {}",
                    f.path
                );
            }
        }
    }
}

#[test]
fn missing_files() {
    let meta = meta_json(&[
        Meta::new("a1", "Bez pliku").data("Bez pliku.html"),
        Meta::new("a2", "Obraz")
            .data("brak.png")
            .note_type("image")
            .mime("image/png"),
        Meta::new("a3", "Jest").data("Jest.html"),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Jest.html", &page("Jest", "<p><img src=\"brak.png\"></p>")),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted(["Trilium/Bez pliku.md", "Trilium/Jest.md"])
    );
    assert_eq!(text_at(&r, "Trilium/Bez pliku.md"), "");
    assert!(has_warning(&r, "no file in it"));
    assert!(has_warning(
        &r,
        "attachments referenced by notes are missing"
    ));
}

#[test]
fn names_unique_ignoring_case() {
    let meta = meta_json(&[
        Meta::new("a1", "Dom").data("Dom.html"),
        Meta::new("a2", "dom").data("1_dom.html"),
        Meta::new("a3", "DOM")
            .data("2_DOM.html")
            .dir("DOM")
            .children(vec![Meta::new("a4", "Pokój").data("Pokój.html")]),
        Meta::new("a5", "Spis").data("Spis.html"),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Dom.html", &page("Dom", "<p>1</p>")),
        entry("1_dom.html", &page("dom", "<p>2</p>")),
        entry("2_DOM.html", &page("DOM", "<p>3</p>")),
        entry("DOM/Pokój.html", &page("Pokój", "<p>4</p>")),
        entry(
            "Spis.html",
            &page(
                "Spis",
                "<p><a class=\"reference-link\" href=\"1_dom.html\">dom</a>, \
                 <a href=\"DOM/Pok%C3%B3j.html\">pokój</a>, <a href=\"#root/a3\">trzeci</a></p>",
            ),
        ),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/DOM 3.md",
            "Trilium/DOM 3/Pokój.md",
            "Trilium/Dom.md",
            "Trilium/Spis.md",
            "Trilium/dom 2.md",
        ])
    );
    // The link text as written ("pokój", not the title "Pokój").
    assert_eq!(
        text_at(&r, "Trilium/Spis.md"),
        "[[Trilium/dom 2|dom]], [[Trilium/DOM 3/Pokój|pokój]], [[Trilium/DOM 3|trzeci]]\n"
    );
}

#[test]
fn clones_in_folders() {
    // "Ludzie" has no content but holds a clone: it gets a page listing its children.
    let meta = meta_json(&[
        Meta::new("p1", "Praca")
            .data("Praca.html")
            .dir("Praca")
            .children(vec![Meta::new("n1", "Anna").data("Anna.html")]),
        Meta::new("l1", "Ludzie").dir("Ludzie").children(vec![
            Meta::new("n2", "Bartek").data("Bartek.html"),
            Meta::new("n1", "Anna")
                .data("Anna.clone.html")
                .mime("")
                .prefix("Szefowa")
                .clone_note(),
        ]),
        Meta::new("x1", "Inne")
            .dir("Inne")
            .children(vec![Meta::new("n3", "Cecylia").data("Cecylia.html")]),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Praca.html", &page("Praca", "<p>praca</p>")),
        entry("Praca/Anna.html", &page("Anna", "<p>Anna</p>")),
        entry("Ludzie/Bartek.html", &page("Bartek", "<p>Bartek</p>")),
        entry(
            "Ludzie/Anna.clone.html",
            &page("Anna", "<p>This is a clone</p>"),
        ),
        entry("Inne/Cecylia.html", &page("Cecylia", "<p>C</p>")),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Inne/Cecylia.md",
            "Trilium/Ludzie.md",
            "Trilium/Ludzie/Bartek.md",
            "Trilium/Praca.md",
            "Trilium/Praca/Anna.md",
        ])
    );
    assert_eq!(
        text_at(&r, "Trilium/Ludzie.md"),
        "- [[Trilium/Ludzie/Bartek|Bartek]]\n- [[Trilium/Praca/Anna|Szefowa - Anna]]\n"
    );
}

#[test]
fn labels() {
    type LabelRow<'a> = (&'a str, Vec<JVal>, Vec<(&'a str, Plain)>);
    let rows: [LabelRow<'_>; 5] = [
        (
            "tags",
            vec![
                label("ważne", ""),
                label("do zrobienia", ""),
                label("1234", ""),
            ],
            vec![("tags", Plain::List(strings(&["ważne", "do-zrobienia"])))],
        ),
        (
            "system labels dropped",
            vec![
                label("iconClass", "bx bx-star"),
                label("archived", ""),
                label("sorted", ""),
                label("cssClass", "x"),
                label("shareAlias", "a"),
                label("board:groupBy", "status"),
                label("runOnNoteChange", ""),
                label("widget", ""),
                label("shared", ""),
                label("bookZoomLevel", "2"),
                label("noteInfoWidgetDisabled", ""),
            ],
            vec![("tags", Plain::List(strings(&["shared"])))],
        ),
        (
            "properties",
            vec![
                label("status", "w toku"),
                label("kolor", "zielony"),
                label("kolor", "żółty"),
                label("pageUrl", "https://x.org"),
            ],
            vec![
                ("status", Plain::Scalar("w toku".to_owned())),
                ("kolor", Plain::List(strings(&["zielony", "żółty"]))),
                ("source", Plain::Scalar("https://x.org".to_owned())),
            ],
        ),
        (
            "relations",
            vec![
                relation("autor", "b1"),
                relation("dzień", "d1"),
                relation("internalLink", "b1"),
                relation("template", "b1"),
                relation("brak", "nieznana"),
            ],
            vec![
                ("autor", Plain::Scalar("[[Trilium/Beata|Beata]]".to_owned())),
                ("dzień", Plain::Scalar("[[2026-10-14]]".to_owned())),
            ],
        ),
        (
            "tags label merged",
            vec![label("tags", "a, b c"), label("x", "")],
            vec![("tags", Plain::List(strings(&["a", "b-c", "x"])))],
        ),
    ];
    for (name, attributes, expected) in rows {
        let meta = meta_json(&[
            Meta::new("a1", "Notatka")
                .data("Notatka.html")
                .attributes(attributes),
            Meta::new("b1", "Beata").data("Beata.html"),
            Meta::new("d1", "14 - Środa")
                .data("14.html")
                .attributes(vec![label("dateNote", "2026-10-14")]),
        ]);
        let r = import_zip(&[
            entry("!!!meta.json", &meta),
            entry("Notatka.html", &page("Notatka", "<p>x</p>")),
            entry("Beata.html", &page("Beata", "<p>b</p>")),
            entry("14.html", &page("14 - Środa", "<p>dzień</p>")),
        ]);
        let expected_map: BTreeMap<String, Plain> = expected
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        assert_eq!(
            plain(&frontmatter_of(&text_at(&r, "Trilium/Notatka.md"))),
            expected_map,
            "{name}"
        );
    }
}

#[test]
fn calendar() {
    // Calendar, year and month notes are folders only; a day's child is a page in the mirrored
    // folder, linked from the day; an empty day makes no daily note.
    let meta = meta_json(&[Meta::new("c1", "Kalendarz")
        .dir("Kalendarz")
        .attributes(vec![label("calendarRoot", ""), label("sorted", "")])
        .children(vec![
            Meta::new("y1", "2026")
                .dir("2026")
                .attributes(vec![label("yearNote", "2026")])
                .children(vec![
                    Meta::new("m1", "10 - Październik")
                        .data("10 - Październik.html")
                        .dir("10 - Październik")
                        .attributes(vec![label("monthNote", "2026-10")])
                        .children(vec![
                            Meta::new("d1", "16 - Piątek")
                                .data("16 - Piątek.html")
                                .dir("16 - Piątek")
                                .attributes(vec![label("dateNote", "2026-10-16")])
                                .children(vec![
                                    Meta::new("s1", "Spotkanie").data("Spotkanie.html"),
                                ]),
                            Meta::new("d2", "17 - Sobota")
                                .data("17 - Sobota.html")
                                .attributes(vec![label("dateNote", "2026-10-17")]),
                        ]),
                ]),
        ])]);
    let month = "Kalendarz/2026/10 - Październik/";
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry(
            &format!("{month}16 - Piątek.html"),
            &page("16 - Piątek", "<p>piątek</p>"),
        ),
        entry(
            &format!("{month}16 - Piątek/Spotkanie.html"),
            &page("Spotkanie", "<p>o 10</p>"),
        ),
        entry(
            &format!("{month}17 - Sobota.html"),
            &page("17 - Sobota", ""),
        ),
        entry(
            "Kalendarz/2026/10 - Październik.html",
            &page("10 - Październik", "<p>plan miesiąca</p>"),
        ),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Kalendarz/2026/10 - Październik.md",
            "Trilium/Kalendarz/2026/10 - Październik/16 - Piątek/Spotkanie.md",
            "journals/2026-10-16.md",
        ])
    );
    assert_eq!(
        text_at(&r, "journals/2026-10-16.md"),
        "piątek\n\n---\n\n- [[Trilium/Kalendarz/2026/10 - Październik/16 - Piątek/Spotkanie|Spotkanie]]\n"
    );
    // The month lists its days (the empty one is no daily note).
    assert_eq!(
        text_at(&r, "Trilium/Kalendarz/2026/10 - Październik.md"),
        "plan miesiąca\n\n---\n\n- [[2026-10-16]]\n"
    );
}

#[test]
fn protected_notes() {
    let meta = meta_json(&[Meta::new("a1", "Jawna")
        .data("Jawna.html")
        .dir("Jawna")
        .children(vec![
            Meta::new("p1", "[protected]"),
            Meta::new("p2", "[protected]")
                .dir("[protected]")
                .children(vec![Meta::new("c1", "Dziecko").data("Dziecko.html")]),
        ])]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry(
            "Jawna.html",
            &page("Jawna", "<p><a href=\"Jawna/\">tajne</a></p>"),
        ),
        entry(
            "Jawna/[protected]/Dziecko.html",
            &page("Dziecko", "<p>d</p>"),
        ),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted(["Trilium/Jawna.md", "Trilium/Jawna/protected/Dziecko.md"])
    );
    assert_eq!(text_at(&r, "Trilium/Jawna.md"), "tajne\n");
    assert!(has_warning(&r, "2 protected note"));
    assert!(has_warning(&r, "only their text was kept"));
}

#[test]
fn deep_tree() {
    let mut leaf = Meta::new("n60", "Liść").data("Liść.html");
    let mut path = "Liść.html".to_owned();
    for k in (0..60).rev() {
        let title = format!("Poziom {k}");
        leaf = Meta::new(&format!("n{k}"), &title)
            .dir(&title)
            .children(vec![leaf]);
        path = format!("{title}/{path}");
    }
    let r = import_zip(&[
        entry("!!!meta.json", &meta_json(&[leaf])),
        entry(&path, &page("Liść", "<p>dno</p>")),
    ]);
    assert_eq!(r.files.len(), 1);
    // "Trilium/" + 40 folders + the page.
    assert_eq!(r.files[0].path.matches('/').count(), 41);
    assert!(has_warning(&r, "nested too deeply"));
}

#[test]
fn large_note_kept_as_file() {
    let big = page("Duża", &format!("<p>{}</p>", "a".repeat(17 << 20)));
    let r = import_zip(&[
        entry(
            "!!!meta.json",
            &meta_json(&[Meta::new("a1", "Duża").data("Duża.html")]),
        ),
        entry("Duża.html", &big),
    ]);
    assert_eq!(
        text_at(&r, "Trilium/Duża.md"),
        "[[assets/Trilium/Duża.html|Duża.html]]\n"
    );
    assert_eq!(file_at(&r, "assets/Trilium/Duża.html").unwrap().data, big);
    assert!(has_warning(&r, "too large to convert"));
}

#[test]
fn images_and_attachments() {
    let note = Meta::new("a1", "Notatka")
        .data("Notatka.html")
        .attachments(vec![
            attachment("at1", "skan", "application/pdf", "Notatka_skan.pdf"),
            attachment("at2", "wykres.png", "image/png", "Notatka_wykres.png"),
        ]);
    let html = "<p><img src=\"data:image/png;base64,UE5H\"> \
                <img src=\"https://example.org/x.png\" alt=\"zdalny\"> \
                <img src=\"file:///etc/passwd\"> \
                <img src=\"api/attachments/at2/image/wykres.png\"></p>\
                <p><a href=\"javascript:alert(1)\">skrypt</a> <script>alert(2)</script>\
                <iframe src=\"https://evil.example\"></iframe></p>";
    let r = import_zip(&[
        entry("!!!meta.json", &meta_json(&[note])),
        entry("Notatka.html", &page("Notatka", html)),
        entry("Notatka_skan.pdf", b"%PDF-1.4"),
        entry("Notatka_wykres.png", b"PNG"),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Notatka.md",
            "assets/Trilium/Notatka/image-1.png",
            "assets/Trilium/Notatka/skan.pdf",
            "assets/Trilium/Notatka/wykres.png",
        ])
    );
    assert_eq!(
        text_at(&r, "Trilium/Notatka.md"),
        "![[assets/Trilium/Notatka/image-1.png]] ![zdalny](https://example.org/x.png) \
         ![[assets/Trilium/Notatka/wykres.png]]\n\nskrypt\n\n![[assets/Trilium/Notatka/skan.pdf]]\n"
    );
    assert_eq!(
        file_at(&r, "assets/Trilium/Notatka/image-1.png")
            .unwrap()
            .data,
        b"PNG"
    );
}

#[test]
fn reimport_links_stay_in_their_import() {
    // A second import into the same folder, into a vault that also has pages named like the
    // notes elsewhere: Trilium's links are exact, so every link names a page of its own import.
    let first = import_fixture("html.zip");
    let mut vault: HashSet<String> = first.files.iter().map(|f| case_fold(&f.path)).collect();
    for p in ["Zadania.md", "Projekty.md", "Notatki/Jan Kowalski.md"] {
        vault.insert(case_fold(p));
    }
    let mut o = options("Trilium");
    o.exists = Some(Rc::new(move |p: &str| vault.contains(&case_fold(p))));
    let second = import_files(&[bytes("a.zip", &fixture("html.zip"))], &o);
    let own: HashSet<String> = second.files.iter().map(|f| case_fold(&f.path)).collect();
    let mut links = 0;
    for f in &second.files {
        if !f.path.ends_with(".md") {
            continue;
        }
        for target in wiki_targets(&String::from_utf8_lossy(&f.data)) {
            if brulion_dates::qt_format::parse_date(&target, "yyyy-MM-dd", QtLocale::C, 1900)
                .is_some()
            {
                continue; // a daily note
            }
            let key = case_fold(&target);
            assert!(
                own.contains(&key) || own.contains(&format!("{key}.md")),
                "{} -> {target}",
                f.path
            );
            links += 1;
        }
    }
    assert!(links > 40, "only {links} links");
    assert!(
        text_at(&second, "Trilium/Projekty 2/Kod/Notatka Markdown.md")
            .contains("[[Trilium/Projekty 2/Ogród plan budżet|planu ogrodu]]")
    );
    assert_eq!(
        scalar(
            &text_at(&second, "Trilium/Projekty 2/Ogród plan budżet.md"),
            "autor"
        ),
        "[[Trilium/Osoby/Jan Kowalski 2|Jan Kowalski]]"
    );
}

#[test]
fn diagram_images_brulion_cannot_show() {
    // Mermaid and mind-map SVGs draw their labels in <foreignObject> and style everything with
    // CSS: Qt shows black shapes. They are linked below the source instead of being embedded.
    let mermaid_svg =
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><style>#m .node rect{fill:#ECECFF}</style><g \
        class=\"node\"><rect/><foreignObject width=\"60\" height=\"24\"><div \
        xmlns=\"http://www.w3.org/1999/xhtml\"><span>Start</span></div></foreignObject></g></svg>";
    let mind_map_svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect fill=\"#252526\"/>\
        <foreignObject><div>Ogród</div></foreignObject></svg>"
        .as_bytes();
    let canvas_svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><style class=\"style-fonts\">\
        @font-face{font-family:Virgil}</style><rect width=\"5\" height=\"5\"/></svg>";
    let mermaid = Meta::new("m1", "Flow")
        .data("Flow.dat")
        .note_type("mermaid")
        .mime("text/vnd.mermaid")
        .attachments(vec![attachment(
            "a1",
            "mermaid-export.svg",
            "image/svg+xml",
            "Flow_mermaid-export.svg",
        )]);
    let mind_map = Meta::new("m2", "Mapa")
        .data("Mapa.json")
        .note_type("mindMap")
        .mime("application/json")
        .attachments(vec![attachment(
            "a2",
            "mindmap-export.svg",
            "image/svg+xml",
            "Mapa_mindmap-export.svg",
        )]);
    let canvas = Meta::new("m3", "Szkic")
        .data("Szkic.json")
        .note_type("canvas")
        .mime("application/json")
        .attachments(vec![attachment(
            "a3",
            "canvas-export.svg",
            "image/svg+xml",
            "Szkic_canvas-export.svg",
        )]);
    let text_note = Meta::new("t1", "Opis").data("Opis.html");
    let r = import_zip(&[
        entry(
            "!!!meta.json",
            &meta_json(&[mermaid, mind_map, canvas, text_note]),
        ),
        entry("Flow.dat", b"graph TD\n    A[Start] --> B[Koniec]\n"),
        entry("Flow_mermaid-export.svg", mermaid_svg),
        entry(
            "Mapa.json",
            r#"{"nodeData":{"topic":"Ogród","children":[{"topic":"Warzywa"}]}}"#.as_bytes(),
        ),
        entry("Mapa_mindmap-export.svg", mind_map_svg),
        entry("Szkic.json", br#"{"type":"excalidraw","elements":[]}"#),
        entry("Szkic_canvas-export.svg", canvas_svg),
        entry(
            "Opis.html",
            &page(
                "Opis",
                "<section class=\"include-note\" data-note-id=\"m1\">&nbsp;</section>\
                 <p><img src=\"Flow_mermaid-export.svg\"></p>",
            ),
        ),
    ]);
    assert_eq!(
        text_at(&r, "Trilium/Flow.md"),
        "```mermaid\ngraph TD\n    A[Start] --> B[Koniec]\n```\n\n[[assets/Trilium/Flow.svg|Flow.svg]]\n"
    );
    assert_eq!(
        text_at(&r, "Trilium/Mapa.md"),
        "- Ogród\n\t- Warzywa\n\n[[assets/Trilium/Mapa.svg|Mapa.svg]]\n\n[[assets/Trilium/Mapa.json|Mapa.json]]\n"
    );
    // Excalidraw's SVGs render (their <style> holds only fonts): one drawing (without a size of
    // its own, the picture still is one).
    assert_eq!(
        text_at(&r, "Trilium/Szkic.md"),
        "![[assets/Trilium/Szkic.svg]]\n"
    );
    let gt = canvas_svg.iter().position(|&b| b == b'>').unwrap();
    assert!(
        file_at(&r, "assets/Trilium/Szkic.svg")
            .unwrap()
            .data
            .starts_with(&canvas_svg[..=gt])
    );
    assert!(file_at(&r, "assets/Trilium/Szkic.excalidraw").is_none());
    // An include-note box and an image of the diagram show its page (with the source).
    assert_eq!(
        text_at(&r, "Trilium/Opis.md"),
        "![[Trilium/Flow]]\n\n![[Trilium/Flow]]\n"
    );
    assert_eq!(
        file_at(&r, "assets/Trilium/Flow.svg").unwrap().data,
        mermaid_svg
    );
}

#[test]
fn canvas_becomes_one_drawing() {
    struct CanvasRow<'a> {
        name: &'a str,
        scene: Vec<u8>,
        extension: &'a str,
        picture: Vec<u8>,
        page: &'a str,
        stored: Vec<&'a str>,
        one_drawing: bool,
        start: Vec<u8>,
        editable: bool,
        ids: Vec<&'a str>,
    }

    let md = "Trilium/Szkic ćwiczeń.md";
    let svg = "assets/Trilium/Szkic ćwiczeń.svg";
    let source = "assets/Trilium/Szkic ćwiczeń.excalidraw";
    let embedded = "![[assets/Trilium/Szkic ćwiczeń.svg]]\n";
    let linked = "[[assets/Trilium/Szkic ćwiczeń.svg|Szkic ćwiczeń.svg]]\n";
    let before = "![[assets/Trilium/Szkic ćwiczeń.svg]]\n\n\
                  [[assets/Trilium/Szkic ćwiczeń.excalidraw|Szkic ćwiczeń.excalidraw]]\n";
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), "Grządka".as_bytes()].concat();
    let strokes = canvas_strokes();
    let picture = canvas_picture_bytes();

    // A web page embedded in the canvas, below the strokes (Excalidraw's fractional indices):
    // Brulion shows the drawing, never edits it.
    let web_page = String::from_utf8(strokes.clone())
        .unwrap()
        .replace(
            "\"elements\":[",
            "\"elements\":[{\"id\":\"w1\",\"type\":\"embeddable\",\"x\":0,\"y\":80,\
             \"width\":120,\"height\":60,\"link\":\"https://example.org/żółw\",\"index\":\"a0\"},",
        )
        .replace("{\"id\":\"k1\",", "{\"id\":\"k1\",\"index\":\"a1\",")
        .replace("{\"id\":\"k2\",", "{\"id\":\"k2\",\"index\":\"a2\",")
        .into_bytes();
    let html_picture = String::from_utf8(picture.clone())
        .unwrap()
        .replace(
            "</svg>",
            "<foreignObject width='120' height='60'><div xmlns='http://www.w3.org/1999/xhtml'>\
             example.org</div></foreignObject></svg>",
        )
        .into_bytes();

    // zadam/trilium before 0.61: no "type", the picture in the content.
    let legacy_root = b"<svg xmlns='http://www.w3.org/2000/svg' width='50' height='40'>";
    let k1 = find_bytes(&strokes, br#"{"id":"k1""#).unwrap();
    let k2 = find_bytes(&strokes, br#",{"id":"k2""#).unwrap();
    let mut legacy = sq_json(
        "{'_meta':'This note has type `canvas`. It uses excalidraw and stores an \
         exported svg alongside.','elements':[",
    );
    legacy.extend_from_slice(&strokes[k1..k2]);
    legacy.extend_from_slice(&sq_json(
        "],'appState':{'viewBackgroundColor':'#ffffff'},'files':{},'svg':'",
    ));
    legacy.extend_from_slice(legacy_root);
    legacy.extend_from_slice(b"<path d='M10 20 L50 30'/></svg>\"}");

    let empty_scene =
        sq_json("{'type':'excalidraw','version':2,'elements':[],'files':{},'appState':{}}");

    let rows = [
        CanvasRow {
            name: "strokes and Trilium's picture",
            scene: strokes.clone(),
            extension: "svg",
            picture: picture.clone(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: CANVAS_PICTURE_ROOT.to_vec(),
            editable: true,
            ids: vec!["k1", "k2"],
        },
        CanvasRow {
            name: "no picture",
            scene: strokes.clone(),
            extension: "",
            picture: Vec::new(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: Vec::new(),
            editable: true,
            ids: vec!["k1", "k2"],
        },
        CanvasRow {
            name: "old Trilium content",
            scene: legacy.clone(),
            extension: "",
            picture: Vec::new(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: legacy_root.to_vec(),
            editable: true,
            ids: vec!["k1"],
        },
        CanvasRow {
            name: "old Trilium content and a picture",
            scene: legacy,
            extension: "svg",
            picture: picture.clone(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: CANVAS_PICTURE_ROOT.to_vec(),
            editable: true,
            ids: vec!["k1"],
        },
        // New Trilium's picture of an empty canvas.
        CanvasRow {
            name: "empty picture",
            scene: empty_scene,
            extension: "svg",
            picture: b"<svg xmlns='http://www.w3.org/2000/svg' width='0' height='0'></svg>"
                .to_vec(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: Vec::new(),
            editable: true,
            ids: Vec::new(),
        },
        // A PNG was only the picture: not imported.
        CanvasRow {
            name: "PNG picture",
            scene: strokes.clone(),
            extension: "png",
            picture: png.clone(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: Vec::new(),
            editable: true,
            ids: vec!["k1", "k2"],
        },
        CanvasRow {
            name: "picture that is no SVG",
            scene: strokes.clone(),
            extension: "svg",
            picture: "<html><body>Grządka</body></html>".as_bytes().to_vec(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: Vec::new(),
            editable: true,
            ids: vec!["k1", "k2"],
        },
        CanvasRow {
            name: "web page and Trilium's picture",
            scene: web_page.clone(),
            extension: "svg",
            picture: picture.clone(),
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: CANVAS_PICTURE_ROOT.to_vec(),
            editable: false,
            ids: vec!["k1", "k2", "w1"],
        },
        // HTML in Trilium's picture: Qt's SVG renderer cannot show it — linked; Brulion draws an
        // editable drawing itself — embedded.
        CanvasRow {
            name: "web page and HTML in the picture",
            scene: web_page.clone(),
            extension: "svg",
            picture: html_picture.clone(),
            page: linked,
            stored: vec![md, svg],
            one_drawing: true,
            start: CANVAS_PICTURE_ROOT.to_vec(),
            editable: false,
            ids: vec!["k1", "k2", "w1"],
        },
        CanvasRow {
            name: "strokes and HTML in the picture",
            scene: strokes,
            extension: "svg",
            picture: html_picture,
            page: embedded,
            stored: vec![md, svg],
            one_drawing: true,
            start: CANVAS_PICTURE_ROOT.to_vec(),
            editable: true,
            ids: vec!["k1", "k2"],
        },
        // Without a picture of Trilium's, Brulion's own would miss the web page: as before.
        CanvasRow {
            name: "web page without a picture",
            scene: web_page.clone(),
            extension: "",
            picture: Vec::new(),
            page: "[[assets/Trilium/Szkic ćwiczeń.excalidraw|Szkic ćwiczeń.excalidraw]]\n",
            stored: vec![md, source],
            one_drawing: false,
            start: Vec::new(),
            editable: false,
            ids: Vec::new(),
        },
        CanvasRow {
            name: "web page and a PNG picture",
            scene: web_page,
            extension: "png",
            picture: png.clone(),
            page: "![[assets/Trilium/Szkic ćwiczeń.png]]\n\n\
                   [[assets/Trilium/Szkic ćwiczeń.excalidraw|Szkic ćwiczeń.excalidraw]]\n",
            stored: vec![md, "assets/Trilium/Szkic ćwiczeń.png", source],
            one_drawing: false,
            start: Vec::new(),
            editable: false,
            ids: Vec::new(),
        },
        // Content that is no scene: as before, nothing lost.
        CanvasRow {
            name: "damaged content",
            scene: sq_json("{'elements': 5}"),
            extension: "svg",
            picture: picture.clone(),
            page: before,
            stored: vec![md, svg, source],
            one_drawing: false,
            start: Vec::new(),
            editable: false,
            ids: Vec::new(),
        },
        CanvasRow {
            name: "not JSON",
            scene: "zepsute { ąę".as_bytes().to_vec(),
            extension: "svg",
            picture: picture.clone(),
            page: before,
            stored: vec![md, svg, source],
            one_drawing: false,
            start: Vec::new(),
            editable: false,
            ids: Vec::new(),
        },
        CanvasRow {
            name: "JSON array",
            scene: b"[1, 2]".to_vec(),
            extension: "svg",
            picture: picture.clone(),
            page: before,
            stored: vec![md, svg, source],
            one_drawing: false,
            start: Vec::new(),
            editable: false,
            ids: Vec::new(),
        },
        CanvasRow {
            name: "another kind of scene",
            scene: sq_json("{'type':'mermaid','elements':[]}"),
            extension: "svg",
            picture,
            page: before,
            stored: vec![md, svg, source],
            one_drawing: false,
            start: Vec::new(),
            editable: false,
            ids: Vec::new(),
        },
    ];

    for row in rows {
        let mut files = Vec::new();
        if !row.extension.is_empty() {
            files.push(canvas_picture(&row.picture, "Szkic ćwiczeń", row.extension));
        }
        let r = import_zip(&canvas_export(&row.scene, &files, &[], "Szkic ćwiczeń"));
        assert_eq!(
            paths_of(&r),
            sorted_vec(row.stored.iter().map(|s| (*s).to_owned()).collect()),
            "{}",
            row.name
        );
        assert_eq!(text_at(&r, md), row.page, "{}", row.name);
        assert!(r.warnings.is_empty(), "{}: {:?}", row.name, r.warnings);
        let svg_file = file_at(&r, svg);
        if !row.one_drawing {
            if row.extension == "svg" {
                assert_eq!(svg_file.unwrap().data, row.picture, "{}", row.name);
            }
            assert_eq!(file_at(&r, source).unwrap().data, row.scene, "{}", row.name);
            continue;
        }
        let svg_bytes = &svg_file.expect("svg file").data;
        assert!(
            looks_like_excalidraw_svg(&svg_bytes[..svg_bytes.len().min(HEAD_BYTES)]),
            "{}",
            row.name
        );
        assert_eq!(
            count_bytes(svg_bytes, b"payload-type:application/vnd.excalidraw+json"),
            1,
            "{}",
            row.name
        );
        let d = read_drawing(svg_bytes).expect("valid drawing");
        assert_eq!(drawing_editable(&d), row.editable, "{}", row.name);
        assert_eq!(element_ids(&d), row.ids, "{}", row.name);
        if row.start.is_empty() {
            assert_eq!(
                svg_bytes,
                &to_svg(&d, &SvgOptions::default()),
                "{}",
                row.name
            );
        } else {
            assert!(svg_bytes.starts_with(&row.start), "{}", row.name);
            if row.extension == "svg" {
                // Trilium's picture whole after the scene
                let gt = row.picture.iter().position(|&b| b == b'>').unwrap();
                assert!(svg_bytes.ends_with(&row.picture[gt + 1..]), "{}", row.name);
            }
        }
        // The scene as excalidraw.com keeps it: Trilium's own keys left out, the elements as
        // Trilium stored them.
        let scene_val = embedded_scene(svg_bytes);
        assert_eq!(scene_val["type"], "excalidraw", "{}", row.name);
        assert_eq!(scene_val["version"], 2, "{}", row.name);
        assert!(scene_val.get("_meta").is_none(), "{}", row.name);
        assert!(scene_val.get("svg").is_none(), "{}", row.name);
        assert!(scene_val["files"].is_object(), "{}", row.name);
        // The elements in Trilium's order (what is drawn over what); a drawing Brulion only shows
        // keeps them exactly (the fractional indices too).
        let given_val: JVal = serde_json::from_slice(&row.scene).unwrap();
        let given = given_val["elements"].as_array().unwrap();
        let elements = scene_val["elements"].as_array().unwrap();
        let ids_of = |arr: &[JVal]| -> Vec<String> {
            arr.iter()
                .map(|v| v["id"].as_str().unwrap_or("").to_owned())
                .collect()
        };
        assert_eq!(ids_of(elements), ids_of(given), "{}", row.name);
        if !row.editable {
            assert_eq!(elements, given, "{}", row.name);
        }
        for v in elements {
            if v["id"] != "k1" {
                continue;
            }
            assert_eq!(v["customData"]["notatka"], "źdźbło żyta", "{}", row.name);
            assert_eq!(v["pressures"].as_array().unwrap().len(), 3, "{}", row.name);
        }
    }
}

#[test]
fn canvas_pictures_inside_the_scene() {
    // Trilium (0.61 and later) keeps the pictures pasted into a canvas as image attachments
    // titled with their fileId: they go into the scene's files, as excalidraw.com keeps them, not
    // into files of their own.
    let file_id = format!("f00d{}", "7".repeat(36));
    let png = [b"\x89PNG\r\n\x1a\nIHDR ".as_slice(), "zdjęcie".as_bytes()].concat();
    let gif = "data:image/gif;base64,R0lGODlhAQABAAAAACw=";
    let scene = sq_json(&format!(
        "{{'type':'excalidraw','version':2,'elements':[{{'id':'i1','type':'image','x':0,'y':0,'width':40,\
         'height':40,'fileId':'{file_id}','status':'saved','scale':[1,1]}},{{'id':'i2','type':'image',\
         'x':50,'y':0,'width':40,'height':40,'fileId':'f1'}}],'files':{{'f1':{{'id':'f1','mimeType':'image/gif',\
         'dataURL':'{gif}','created':5}}}},'appState':{{}}}}"
    ));
    let r = import_zip(&canvas_export(
        &scene,
        &[
            canvas_picture(&canvas_picture_bytes(), "Szkic ćwiczeń", "svg"),
            canvas_attachment("x2", &file_id, "image/png", &png),
            // The scene has f1 already: its own wins, the attachment (the same picture) is not
            // kept again.
            canvas_attachment("x3", "f1", "image/png", &png),
            // Not a picture of the scene: attachments as before.
            canvas_attachment("x4", "zdjęcie.png", "image/png", &png),
            canvas_attachment(
                "x5",
                "notatki.txt",
                "text/plain",
                "Notatki do szkicu: ąę".as_bytes(),
            ),
        ],
        &[],
        "Szkic ćwiczeń",
    ));
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Szkic ćwiczeń.md",
            "assets/Trilium/Szkic ćwiczeń.svg",
            "assets/Trilium/Szkic ćwiczeń/notatki.txt",
            "assets/Trilium/Szkic ćwiczeń/zdjęcie.png",
        ])
    );
    assert_eq!(
        text_at(&r, "Trilium/Szkic ćwiczeń.md"),
        "![[assets/Trilium/Szkic ćwiczeń.svg]]\n\n![[assets/Trilium/Szkic ćwiczeń/zdjęcie.png]]\n\
         [[assets/Trilium/Szkic ćwiczeń/notatki.txt|notatki.txt]]\n"
    );
    assert!(r.warnings.is_empty());
    let svg = &file_at(&r, "assets/Trilium/Szkic ćwiczeń.svg")
        .unwrap()
        .data;
    let scene_val = embedded_scene(svg);
    let files = scene_val["files"].as_object().unwrap();
    assert_eq!(files.len(), 2);
    let folded = &files[&file_id];
    assert_eq!(folded["id"], file_id);
    assert_eq!(folded["mimeType"], "image/png");
    assert_eq!(
        folded["dataURL"],
        format!("data:image/png;base64,{}", brulion_qt::base64::encode(&png))
    );
    assert_eq!(folded["created"], 0);
    assert_eq!(files["f1"]["dataURL"], gif);
    assert_eq!(files["f1"]["created"], 5);
    // Brulion draws both pictures.
    let d = read_drawing(svg).expect("valid drawing");
    assert!(drawing_editable(&d));
    assert!(!safe_data_url(&d.files, &file_id).is_empty());
}

#[test]
fn canvas_picture_shown_by_another_note() {
    // A picture pasted into the canvas that a text note shows too: in the scene, and still a file
    // of its own for that note (not the whole drawing in its place) — also when the drawing is one
    // Brulion only links.
    let file_id = format!("f00d{}", "5".repeat(36));
    let png = [
        b"\x89PNG\r\n\x1a\nIHDR ".as_slice(),
        "zdjęcie łąki".as_bytes(),
    ]
    .concat();
    let scene = sq_json(&format!(
        "{{'type':'excalidraw','version':2,'elements':[{{'id':'i1','type':'image','x':0,'y':0,\
         'width':40,'height':40,'fileId':'{file_id}'}}],'files':{{}},'appState':{{}}}}"
    ));
    let web_page = String::from_utf8(scene.clone())
        .unwrap()
        .replace(
            "\"elements\":[",
            "\"elements\":[{\"id\":\"w1\",\"type\":\"embeddable\",\"x\":0,\"y\":80,\
             \"width\":120,\"height\":60,\"link\":\"https://example.org/\"},",
        )
        .into_bytes();
    let pic = canvas_picture_bytes();
    let html_picture = String::from_utf8(pic.clone())
        .unwrap()
        .replace(
            "</svg>",
            "<foreignObject><div>example.org</div></foreignObject></svg>",
        )
        .into_bytes();
    let picture_path = format!("assets/Trilium/Szkic ćwiczeń/{file_id}.png");
    let text_note = Meta::new("t1", "Opis").data("Opis.html");
    let image = format!("<p><img src=\"Szkic ćwiczeń_{file_id}.png\"></p>");
    let cases = [
        (scene, pic, "![[assets/Trilium/Szkic ćwiczeń.svg]]\n"),
        (
            web_page,
            html_picture,
            "[[assets/Trilium/Szkic ćwiczeń.svg|Szkic ćwiczeń.svg]]\n",
        ),
    ];
    for (sc, tr_pic, shown) in cases {
        let mut entries = canvas_export(
            &sc,
            &[
                canvas_picture(&tr_pic, "Szkic ćwiczeń", "svg"),
                canvas_attachment("x2", &file_id, "image/png", &png),
            ],
            std::slice::from_ref(&text_note),
            "Szkic ćwiczeń",
        );
        entries.push(entry("Opis.html", &page("Opis", &image)));
        let r = import_zip(&entries);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(
            paths_of(&r),
            sorted_vec(vec![
                "Trilium/Opis.md".to_owned(),
                "Trilium/Szkic ćwiczeń.md".to_owned(),
                "assets/Trilium/Szkic ćwiczeń.svg".to_owned(),
                picture_path.clone(),
            ])
        );
        assert_eq!(
            text_at(&r, "Trilium/Opis.md"),
            format!("![[{picture_path}]]\n")
        );
        assert_eq!(file_at(&r, &picture_path).unwrap().data, png);
        // (Shown by Opis: not listed under the drawing.)
        assert_eq!(text_at(&r, "Trilium/Szkic ćwiczeń.md"), shown);
        let files = &embedded_scene(
            &file_at(&r, "assets/Trilium/Szkic ćwiczeń.svg")
                .unwrap()
                .data,
        )["files"];
        assert_eq!(
            files[&file_id]["dataURL"],
            format!("data:image/png;base64,{}", brulion_qt::base64::encode(&png))
        );
    }
}

#[test]
fn canvas_files_of_old_trilium() {
    // Pictures inside the content: an object by fileId (zadam/trilium), an array (some
    // TriliumNext versions) — an object by id in the scene.
    let image = "{'id':'i1','type':'image','x':0,'y':0,'width':20,'height':20,'fileId':'f1'},\
                 {'id':'i2','type':'image','x':30,'y':0,'width':20,'height':20,'fileId':'f2'}";
    let f1_sq = "{'id':'f1','mimeType':'image/png','dataURL':'data:image/png;base64,iVBORw0KGgo=','created':1}";
    let f2_sq = "{'id':'f2','mimeType':'image/jpeg','dataURL':'data:image/jpeg;base64,/9j/4AAQ','created':2}";
    let f1_val: JVal = serde_json::from_slice(&sq_json(f1_sq)).unwrap();
    let f2_val: JVal = serde_json::from_slice(&sq_json(f2_sq)).unwrap();
    let variants = [
        format!("[{f1_sq},{{'mimeType':'image/png'}},{f2_sq},5]"),
        format!("{{'f1':{f1_sq},'f2':{f2_sq}}}"),
    ];
    for files in variants {
        let scene = sq_json(&format!(
            "{{'_meta':'canvas','elements':[{image}],'appState':{{}},'files':{files},'svg':''}}"
        ));
        let r = import_zip(&canvas_export(&scene, &[], &[], "Szkic ćwiczeń"));
        assert_eq!(
            paths_of(&r),
            sorted([
                "Trilium/Szkic ćwiczeń.md",
                "assets/Trilium/Szkic ćwiczeń.svg",
            ])
        );
        let svg = &file_at(&r, "assets/Trilium/Szkic ćwiczeń.svg")
            .unwrap()
            .data;
        let scene_val = embedded_scene(svg);
        let in_scene = scene_val["files"].as_object().unwrap();
        let keys: Vec<&str> = in_scene.keys().map(String::as_str).collect();
        assert_eq!(keys, ["f1", "f2"]);
        assert_eq!(in_scene["f1"], f1_val);
        assert_eq!(in_scene["f2"], f2_val);
        let d = read_drawing(svg).expect("valid drawing");
        assert!(drawing_editable(&d));
        assert_eq!(svg, &to_svg(&d, &SvgOptions::default())); // an empty "svg": no picture of Trilium's
    }
}

#[test]
fn canvas_referenced_from_other_notes() {
    // An image of Trilium's picture and an include-note box show the drawing; a link leads to its
    // page.
    let text_note = Meta::new("t1", "Opis").data("Opis.html");
    let image = "<p><img src=\"Szkic_canvas-export.svg\"></p>";
    let html = "<section class=\"include-note\" data-note-id=\"c1\">&nbsp;</section>\
                <p>Zobacz <a href=\"Szkic.json\">szkic</a>.</p>";
    let strokes = canvas_strokes();
    let pic = canvas_picture_bytes();
    let web_page = String::from_utf8(strokes.clone())
        .unwrap()
        .replace(
            "\"elements\":[",
            "\"elements\":[{\"id\":\"w1\",\"type\":\"embeddable\",\"x\":0,\"y\":80,\
             \"width\":120,\"height\":60,\"link\":\"https://example.org/\"},",
        )
        .into_bytes();
    let html_picture = String::from_utf8(pic.clone())
        .unwrap()
        .replace(
            "</svg>",
            "<foreignObject><div>example.org</div></foreignObject></svg>",
        )
        .into_bytes();
    let cases = [
        (
            "Trilium's picture",
            strokes.clone(),
            pic,
            "![[assets/Trilium/Szkic.svg]]",
        ),
        // (only the include box: no picture to refer to)
        (
            "no picture",
            strokes,
            Vec::new(),
            "![[assets/Trilium/Szkic.svg]]",
        ),
        // A drawing Brulion can show neither way: its page.
        (
            "web page and HTML in the picture",
            web_page,
            html_picture,
            "![[Trilium/Szkic]]",
        ),
    ];
    for (name, scene, picture, shown) in cases {
        let mut files = Vec::new();
        if !picture.is_empty() {
            files.push(canvas_picture(&picture, "Szkic", "svg"));
        }
        let mut entries = canvas_export(&scene, &files, std::slice::from_ref(&text_note), "Szkic");
        let body = if picture.is_empty() {
            html.to_owned()
        } else {
            format!("{image}{html}")
        };
        entries.push(entry("Opis.html", &page("Opis", &body)));
        let r = import_zip(&entries);
        assert!(r.warnings.is_empty(), "{name}: {:?}", r.warnings);
        let shown_image = if picture.is_empty() {
            String::new()
        } else {
            format!("{shown}\n\n")
        };
        assert_eq!(
            text_at(&r, "Trilium/Opis.md"),
            format!("{shown_image}{shown}\n\nZobacz [[Trilium/Szkic|szkic]].\n"),
            "{name}"
        );
    }
}

#[test]
fn canvas_pictures_too_large() {
    // Pictures that would make the drawing larger than Brulion reads (MAX_SCENE_BYTES) stay files
    // next to the drawing, with a warning.
    let mut state: u64 = 20_261_029;
    let mut random_photo = |len: usize| -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len / 8 {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            let v = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.resize(len, 0);
        out
    };
    let rows: [(&str, Vec<Vec<u8>>, bool); 3] = [
        // Its data URL alone is more than a scene may hold: not even encoded.
        (
            "a picture larger than a scene",
            vec![vec![0u8; MAX_SCENE_BYTES / 4 * 3 + 1]],
            false,
        ),
        // The scene would be read, its payload (base64 of the compressed scene: some twice the
        // pictures' bytes for photos) not: the drawing read back tells.
        (
            "photos whose payload is too large",
            vec![random_photo(9 * 1024 * 1024), random_photo(9 * 1024 * 1024)],
            false,
        ),
        // One file of the export named by many attachments: each would be a picture of its own in
        // the scene — refused before any is encoded (the import's memory stays bounded).
        (
            "one file named by many pictures",
            vec![vec![b'x'; 1024 * 1024]; 40],
            true,
        ),
    ];
    for (name, pictures, shared) in rows {
        let mut elements = String::new();
        let mut files = vec![canvas_picture(
            &canvas_picture_bytes(),
            "Szkic ćwiczeń",
            "svg",
        )];
        let mut ids: Vec<String> = Vec::new();
        let mut stored: Vec<String> = vec![
            "Trilium/Szkic ćwiczeń.md".to_owned(),
            "assets/Trilium/Szkic ćwiczeń.svg".to_owned(),
        ];
        let mut page_text = "![[assets/Trilium/Szkic ćwiczeń.svg]]\n\n".to_owned();
        for (k, data) in pictures.iter().enumerate() {
            let file_id = format!("b16{k:037}");
            let id = format!("i{k}");
            if !elements.is_empty() {
                elements.push(',');
            }
            elements.push_str(&format!(
                "{{'id':'{id}','type':'image','x':0,'y':0,'width':40,'height':40,'fileId':'{file_id}'}}"
            ));
            ids.push(id);
            let mut f = canvas_attachment(&format!("x{k}"), &file_id, "image/png", data);
            if shared {
                f.name = "Szkic ćwiczeń_zdjęcie.png".to_owned();
                f.meta["dataFileName"] = json!(f.name);
            }
            files.push(f);
            let pic_path = format!("assets/Trilium/Szkic ćwiczeń/{file_id}.png");
            if k > 0 {
                page_text.push('\n');
            }
            page_text.push_str(&format!("![[{pic_path}]]"));
            stored.push(pic_path);
        }
        page_text.push('\n');
        let scene = sq_json(&format!(
            "{{'type':'excalidraw','version':2,'elements':[{elements}],'files':{{}},'appState':{{}}}}"
        ));
        let mut seen = HashSet::new();
        let inputs: Vec<InputFile> = canvas_export(&scene, &files, &[], "Szkic ćwiczeń")
            .into_iter()
            .filter(|e| seen.insert(e.path.clone()))
            .map(|e| InputFile::new(e.path, e.data))
            .collect();
        // Unpacked (a ZIP of it would take long to make).
        let r = import_files(&inputs, &options("Trilium"));
        assert_eq!(r.warnings.len(), 1, "{name}: {:?}", r.warnings);
        assert!(
            has_warning(&r, "pictures of the drawing “Szkic ćwiczeń” are too large"),
            "{name}: {}",
            r.warnings[0]
        );
        assert_eq!(paths_of(&r), sorted_vec(stored.clone()), "{name}");
        for (k, data) in pictures.iter().enumerate() {
            assert_eq!(file_at(&r, &stored[k + 2]).unwrap().data, *data, "{name}");
        }
        assert_eq!(text_at(&r, "Trilium/Szkic ćwiczeń.md"), page_text, "{name}");
        let svg = &file_at(&r, "assets/Trilium/Szkic ćwiczeń.svg")
            .unwrap()
            .data;
        assert!(svg.starts_with(CANVAS_PICTURE_ROOT), "{name}");
        let d = read_drawing(svg).expect("valid drawing");
        assert!(d.files.is_empty(), "{name}"); // the pictures' elements without their files: placeholders
        assert_eq!(element_ids(&d), ids, "{name}");
    }
}

#[test]
fn import_twice_is_deterministic() {
    // No clock, no random numbers in the drawing: the same export gives the same bytes (an import
    // into a vault that has them stores them once).
    let file_id = format!("c0ffee{}", "1".repeat(34));
    let scene = String::from_utf8(canvas_strokes())
        .unwrap()
        .replace(
            "\"elements\":[",
            &format!(
                "\"elements\":[{{\"id\":\"i1\",\"type\":\"image\",\"x\":0,\"y\":0,\"width\":9,\
                 \"height\":9,\"fileId\":\"{file_id}\"}},"
            ),
        )
        .into_bytes();
    let entries = canvas_export(
        &scene,
        &[
            canvas_picture(&canvas_picture_bytes(), "Szkic ćwiczeń", "svg"),
            canvas_attachment(
                "x2",
                &file_id,
                "image/png",
                &[b"\x89PNG ".as_slice(), "ąę".as_bytes()].concat(),
            ),
        ],
        &[],
        "Szkic ćwiczeń",
    );
    let a = import_zip(&entries);
    let b = import_zip(&entries);
    let path = "assets/Trilium/Szkic ćwiczeń.svg";
    assert!(file_at(&a, path).is_some());
    assert_eq!(
        file_at(&a, path).unwrap().data,
        file_at(&b, path).unwrap().data
    );
    let fixture_path = "assets/Trilium/Projekty/Szkic grządek.svg";
    let html_first = import_fixture("html.zip");
    let html_second = import_fixture("html.zip");
    assert_eq!(
        file_at(&html_first, fixture_path).unwrap().data,
        file_at(&html_second, fixture_path).unwrap().data
    );
    // The HTML and the Markdown export of the same canvas: the same drawing.
    assert_eq!(
        file_at(&import_fixture("markdown.zip"), fixture_path)
            .unwrap()
            .data,
        file_at(&html_first, fixture_path).unwrap().data
    );
}

#[test]
fn page_titled_like_a_day() {
    // A page "2026-10-16" next to the day note of 2026-10-16: the link to the day names the daily
    // note by its path, so it does not open the page.
    let meta = meta_json(&[
        Meta::new("p1", "2026-10-16").data("2026-10-16.html"),
        Meta::new("d1", "16 - Piątek")
            .data("16.html")
            .attributes(vec![label("dateNote", "2026-10-16")]),
        Meta::new("n1", "Linki").data("Linki.html"),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("2026-10-16.html", &page("2026-10-16", "<p>strona</p>")),
        entry("16.html", &page("16 - Piątek", "<p>dzień</p>")),
        entry(
            "Linki.html",
            &page(
                "Linki",
                "<p><a href=\"2026-10-16.html\">strona</a>, <a href=\"16.html\">dzień</a></p>",
            ),
        ),
    ]);
    assert_eq!(
        text_at(&r, "Trilium/Linki.md"),
        "[[Trilium/2026-10-16|strona]], [[journals/2026-10-16|2026-10-16]]\n"
    );
    assert_eq!(text_at(&r, "journals/2026-10-16.md"), "dzień\n");
}

#[test]
fn day_note_titles() {
    // A day note's own title beyond Trilium's "24 - Thursday" is kept as a heading.
    let meta = meta_json(&[
        Meta::new("d1", "24 - Czwartek - Wigilia!")
            .data("24.html")
            .attributes(vec![label("dateNote", "2026-12-24")]),
        Meta::new("d2", "25 - Piątek")
            .data("25.html")
            .attributes(vec![label("dateNote", "2026-12-25")]),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("24.html", &page("24", "<p>prezenty</p>")),
        entry("25.html", &page("25", "<p>święta</p>")),
    ]);
    assert_eq!(
        text_at(&r, "journals/2026-12-24.md"),
        "# Wigilia!\n\nprezenty\n"
    );
    assert_eq!(text_at(&r, "journals/2026-12-25.md"), "święta\n");
}

#[test]
fn book_of_images() {
    // A collection of images shows them; Trilium's view labels are no properties.
    let book = Meta::new("b1", "Zdjęcia z wycieczki")
        .dir("Zdjęcia z wycieczki")
        .note_type("book")
        .attributes(vec![label("bookZoomLevel", "2"), label("viewType", "grid")])
        .children(vec![
            Meta::new("i1", "01.jpeg")
                .data("01.jpeg")
                .note_type("image")
                .mime("image/jpeg"),
            Meta::new("i2", "02.jpeg")
                .data("02.jpeg")
                .note_type("image")
                .mime("image/jpeg"),
            Meta::new("f1", "plan.pdf")
                .data("plan.pdf")
                .note_type("file")
                .mime("application/pdf"),
        ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta_json(&[book])),
        entry("Zdjęcia z wycieczki/01.jpeg", b"JPEG1"),
        entry("Zdjęcia z wycieczki/02.jpeg", b"JPEG2"),
        entry("Zdjęcia z wycieczki/plan.pdf", b"%PDF"),
    ]);
    assert_eq!(
        text_at(&r, "Trilium/Zdjęcia z wycieczki.md"),
        "- ![[assets/Trilium/Zdjęcia z wycieczki/01.jpeg]]\n\
         - ![[assets/Trilium/Zdjęcia z wycieczki/02.jpeg]]\n\
         - [[assets/Trilium/Zdjęcia z wycieczki/plan.pdf|plan.pdf]]\n"
    );
}

#[test]
fn child_lists() {
    // A page lists its children below its content (as Trilium's note list does); with
    // #hideChildrenOverview only what has no other place: clone placements, images, files.
    let tree = |attributes: Vec<JVal>| {
        meta_json(&[
            Meta::new("p1", "Rodzic")
                .data("Rodzic.html")
                .dir("Rodzic")
                .attributes(attributes)
                .children(vec![
                    Meta::new("c1", "Dziecko").data("Dziecko.html"),
                    Meta::new("i1", "foto.png")
                        .data("foto.png")
                        .note_type("image")
                        .mime("image/png"),
                    Meta::new("o1", "Inna")
                        .data("Inna.clone.html")
                        .mime("")
                        .clone_note(),
                ]),
            Meta::new("o1", "Inna").data("Inna.html"),
        ])
    };
    let files = [
        entry("Rodzic.html", &page("Rodzic", "<ul><li>punkt</li></ul>")),
        entry("Rodzic/Dziecko.html", &page("Dziecko", "<p>d</p>")),
        entry("Rodzic/foto.png", b"PNG"),
        entry("Inna.html", &page("Inna", "<p>i</p>")),
    ];
    let mut e1 = vec![entry("!!!meta.json", &tree(Vec::new()))];
    e1.extend_from_slice(&files);
    let r = import_zip(&e1);
    // The rule keeps the content's list and the child list apart.
    assert_eq!(
        text_at(&r, "Trilium/Rodzic.md"),
        "- punkt\n\n---\n\n- [[Trilium/Rodzic/Dziecko|Dziecko]]\n\
         - ![[assets/Trilium/Rodzic/foto.png]]\n- [[Trilium/Inna|Inna]]\n"
    );
    let mut e2 = vec![entry(
        "!!!meta.json",
        &tree(vec![label("hideChildrenOverview", "")]),
    )];
    e2.extend_from_slice(&files);
    let r = import_zip(&e2);
    assert_eq!(
        text_at(&r, "Trilium/Rodzic.md"),
        "- punkt\n\n---\n\n- ![[assets/Trilium/Rodzic/foto.png]]\n- [[Trilium/Inna|Inna]]\n"
    );
}

#[test]
fn empty_collections() {
    // A calendar root without content and children (the journal is not in the export) and an empty
    // collection make no page.
    let meta = meta_json(&[
        Meta::new("c1", "Journal")
            .data("Journal.dat")
            .note_type("book")
            .attributes(vec![
                label("calendarRoot", ""),
                label("viewType", "calendar"),
            ]),
        Meta::new("b1", "Pusta kolekcja")
            .data("Pusta kolekcja.html")
            .note_type("book"),
        Meta::new("n1", "Notatka").data("Notatka.html"),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Journal.dat", b""),
        entry("Pusta kolekcja.html", &page("Pusta kolekcja", "")),
        entry("Notatka.html", &page("Notatka", "<p>x</p>")),
    ]);
    assert_eq!(paths_of(&r), ["Trilium/Notatka.md"]);
}

#[test]
fn many_same_titled_siblings() {
    // Thousands of untitled notes and of Trilium's default title in one folder: " 2", " 3" … are
    // found without trying every smaller number again.
    const COUNT: usize = 10_000;
    let mut notes = Vec::with_capacity(COUNT);
    let mut entries = Vec::with_capacity(COUNT + 1);
    let html = page("x", "<p>x</p>");
    for k in 0..COUNT {
        let file = format!("n{k}.html");
        let title = if k.is_multiple_of(2) {
            ""
        } else {
            "nowa notatka"
        };
        notes.push(Meta::new(&format!("n{k}"), title).data(&file));
        entries.push(entry(&file, &html));
    }
    entries.insert(0, entry("!!!meta.json", &meta_json(&notes)));
    let archive = zip("duży.zip", &entries);
    let started = Instant::now();
    let r = import_files(&[archive], &options("Trilium"));
    let ms = started.elapsed().as_millis();
    assert_eq!(r.files.len(), COUNT);
    assert!(file_at(&r, "Trilium/Untitled.md").is_some());
    assert!(file_at(&r, "Trilium/Untitled 5000.md").is_some());
    assert!(file_at(&r, "Trilium/nowa notatka 5000.md").is_some());
    assert!(ms < 60_000, "took {ms} ms");
}

#[test]
fn long_backtick_runs() {
    // A code note and a mermaid note full of backticks: their fences are found in one pass.
    let ticks = "`".repeat(1_000_000);
    let meta = meta_json(&[
        Meta::new("c1", "Kod")
            .data("Kod.py")
            .note_type("code")
            .mime("text/x-python"),
        Meta::new("m1", "Diagram")
            .data("Diagram.dat")
            .note_type("mermaid")
            .mime("text/vnd.mermaid"),
    ]);
    let started = Instant::now();
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Kod.py", format!("x = 1\n{ticks}").as_bytes()),
        entry("Diagram.dat", format!("graph TD\n{ticks}").as_bytes()),
    ]);
    assert!(started.elapsed().as_secs() < 60);
    let fence = "`".repeat(1_000_001);
    assert!(text_at(&r, "Trilium/Kod.md").starts_with(&format!("{fence}python\nx = 1\n")));
    assert!(text_at(&r, "Trilium/Diagram.md").starts_with(&format!("{fence}mermaid\n")));
}

#[test]
fn many_attributes() {
    // Tens of thousands of labels on one note: the frontmatter is built in linear time.
    const COUNT: usize = 30_000;
    let mut attributes = Vec::with_capacity(COUNT * 2);
    for k in 0..COUNT {
        attributes.push(label("kolor", &format!("k{k}")));
        attributes.push(label(&format!("tag{k}"), ""));
    }
    let meta = meta_json(&[Meta::new("a1", "Notatka")
        .data("Notatka.html")
        .attributes(attributes)]);
    let started = Instant::now();
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Notatka.html", &page("Notatka", "<p>x</p>")),
    ]);
    assert!(started.elapsed().as_secs() < 60);
    let note = text_at(&r, "Trilium/Notatka.md");
    let colors = list(&note, "kolor");
    assert_eq!(colors.len(), COUNT);
    assert_eq!(colors.last().map(String::as_str), Some("k29999"));
    assert_eq!(list(&note, "tags").len(), COUNT);
}

#[test]
fn deep_nesting_on_a_worker_stack() {
    // The deepest nesting the limits allow converts on a thread with an Android worker thread's
    // 1 MB stack.
    let rows = [
        (
            "mixed",
            format!(
                "{}dno",
                "<aside class=\"admonition note\"><details><summary>s</summary><blockquote><ul><li><p>a</p><p>b</p><section>".repeat(3000)
            ),
        ),
        (
            "collapsible blocks",
            format!("{}dno", "<details><summary>s</summary>".repeat(3000)),
        ),
        (
            "lists with blocks",
            format!("{}dno", "<ul><li><p>a</p><p>b</p>".repeat(3000)),
        ),
    ];
    for (name, html) in rows {
        let out = std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(move || trilium::html_note_to_markdown(&html, &test_resolver()))
            .expect("a thread")
            .join()
            .expect("the conversion finishes");
        assert!(
            out.contains("dno"),
            "{name}: tail {:?}",
            &out[out.floor_char_boundary(out.len().saturating_sub(200))..]
        );
    }
}

#[test]
fn long_titles_in_a_deep_tree() {
    // 30 levels of 190-letter titles: folders stop growing at about 1 KB of path (Linux and
    // Android allow 4096 bytes for a whole path); deeper notes stay in an ancestor's folder.
    let mut leaf = Meta::new("n30", "Liść").data("Liść.html");
    let mut path = "Liść.html".to_owned();
    let zs = "ż".repeat(190);
    for k in (0..30).rev() {
        let dir = format!("d{k}");
        leaf = Meta::new(&format!("n{k}"), &format!("{k} {zs}"))
            .dir(&dir)
            .children(vec![leaf]);
        path = format!("{dir}/{path}");
    }
    let r = import_zip(&[
        entry("!!!meta.json", &meta_json(&[leaf])),
        entry(&path, &page("Liść", "<p>dno</p>")),
    ]);
    assert_eq!(r.files.len(), 1);
    assert!(r.files[0].path.len() < 1500, "{}", r.files[0].path);
    assert!(r.files[0].path.ends_with("/Liść.md"));
    assert!(has_warning(&r, "nested too deeply"));
}

#[test]
fn names_the_vault_ignores() {
    // Folders named like the ones the vault skips ("logseq", "node_modules") get another name; a
    // page on a daily note's path too (an import into the vault root).
    let meta = meta_json(&[
        Meta::new("l1", "logseq")
            .dir("logseq")
            .children(vec![Meta::new("c1", "Strona").data("Strona.html")]),
        Meta::new("m1", "node_modules")
            .data("node_modules.html")
            .dir("node_modules")
            .children(vec![Meta::new("c2", "Moduł").data("Moduł.html")]),
        Meta::new("j1", "journals")
            .dir("journals")
            .children(vec![Meta::new("p1", "2026-10-16").data("2026-10-16.html")]),
        Meta::new("d1", "16 - Piątek")
            .data("16.html")
            .attributes(vec![label("dateNote", "2026-10-16")]),
    ]);
    let r = import_files(
        &[zip(
            "t.zip",
            &[
                entry("!!!meta.json", &meta),
                entry("logseq/Strona.html", &page("Strona", "<p>s</p>")),
                entry("node_modules.html", &page("n", "<p>n</p>")),
                entry("node_modules/Moduł.html", &page("M", "<p>m</p>")),
                entry("journals/2026-10-16.html", &page("p", "<p>strona</p>")),
                entry("16.html", &page("d", "<p>dzień</p>")),
            ],
        )],
        &options(""),
    );
    assert_eq!(
        paths_of(&r),
        sorted([
            "journals/2026-10-16 2.md",
            "journals/2026-10-16.md",
            "logseq 2/Strona.md",
            "node_modules 2.md",
            "node_modules 2/Moduł.md",
        ])
    );
    assert_eq!(text_at(&r, "journals/2026-10-16.md"), "dzień\n");
    assert_eq!(text_at(&r, "journals/2026-10-16 2.md"), "strona\n");
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn attachment_names_stay_in_their_folder() {
    // Titles with "/" or ".." name files, not folders.
    let note = Meta::new("a1", "Notatka")
        .data("Notatka.html")
        .attachments(vec![
            attachment("at1", "a/b/c.png", "image/png", "Notatka_c.png"),
            attachment("at2", "../../x.png", "image/png", "Notatka_x.png"),
            attachment("at3", "C:\\Windows\\win.ini", "text/plain", "Notatka_w.ini"),
        ]);
    let file = Meta::new("f1", "Plik")
        .data("plik.sh")
        .note_type("file")
        .mime("application/x-sh")
        .attributes(vec![label("originalFileName", "../../../../tmp/x.sh")]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta_json(&[note, file])),
        entry("Notatka.html", &page("Notatka", "<p>x</p>")),
        entry("Notatka_c.png", b"C"),
        entry("Notatka_x.png", b"X"),
        entry("Notatka_w.ini", b"W"),
        entry("plik.sh", b"echo"),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/Notatka.md",
            "assets/Trilium/Notatka/C Windows win.ini",
            "assets/Trilium/Notatka/a b c.png",
            "assets/Trilium/Notatka/x.png",
            "assets/Trilium/tmp x.sh",
        ])
    );
}

#[test]
fn windows_reserved_titles() {
    // Vaults sync to Windows too: names it reserves get a "_", the title stays an alias;
    // bidirectional controls are dropped from names.
    let meta = meta_json(&[
        Meta::new("a1", "CON").data("CON.html"),
        Meta::new("a2", "nul.txt").data("nul.txt.html"),
        Meta::new("a3", "\u{202E}fdp.exe").data("x.html"),
        Meta::new("a4", "Konsola").data("Konsola.html"),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("CON.html", &page("CON", "<p>1</p>")),
        entry("nul.txt.html", &page("nul.txt", "<p>2</p>")),
        entry("x.html", &page("x", "<p>3</p>")),
        entry("Konsola.html", &page("Konsola", "<p>4</p>")),
    ]);
    assert_eq!(
        paths_of(&r),
        sorted([
            "Trilium/CON_.md",
            "Trilium/Konsola.md",
            "Trilium/fdp.exe.md",
            "Trilium/nul_.txt.md",
        ])
    );
    assert_eq!(list(&text_at(&r, "Trilium/CON_.md"), "aliases"), ["CON"]);
}

#[test]
fn damaged_utf8() {
    // Trilium writes UTF-8: one damaged byte is one replacement character, not a whole note read
    // in a single-byte code page.
    let mut html = page("Ogród", "<p>Zażółć gęślą jaźń</p>");
    let pos = find_bytes(&html, b"Za").unwrap();
    html.insert(pos + 2, 0xFF);
    let mut code = "# zażółć\nprint(\"gęślą\")\n".as_bytes().to_vec();
    code.insert(2, 0xFE);
    let meta = meta_json(&[
        Meta::new("a1", "Ogród").data("Ogród.html"),
        Meta::new("c1", "Kod")
            .data("Kod.py")
            .note_type("code")
            .mime("text/x-python"),
    ]);
    let r = import_zip(&[
        entry("!!!meta.json", &meta),
        entry("Ogród.html", &html),
        entry("Kod.py", &code),
    ]);
    assert_eq!(
        text_at(&r, "Trilium/Ogród.md"),
        "Za\u{FFFD}żółć gęślą jaźń\n"
    );
    assert_eq!(
        text_at(&r, "Trilium/Kod.md"),
        "```python\n# \u{FFFD}zażółć\nprint(\"gęślą\")\n```\n"
    );
}

// --- content conversion ------------------------------------------------------------------------

#[test]
fn html_conversion() {
    let rows = [
        (
            "task states",
            "<ul class=\"todo-list\"><li data-trilium-task-state=\"doing\"><label><input type=\"checkbox\">\
             <span>w toku</span></label></li><li data-trilium-task-state=\"cancelled\"><label><input \
             type=\"checkbox\"><span>anulowane</span></label><ul class=\"todo-list\"><li><label><input \
             type=\"checkbox\" checked=\"checked\"><span>pod</span></label></li></ul></li>\
             <li data-trilium-task-state=\"maybe\"><label><input type=\"checkbox\"><span>może</span></label>\
             </li></ul>",
            "- [/] w toku\n- [-] anulowane\n\t- [x] pod\n- [ ] może",
        ),
        (
            "admonition",
            "<aside class=\"admonition important\"><p>Ważne <em>bardzo</em></p><p>drugi akapit</p></aside><blockquote><p>cytat</p></blockquote>",
            "> [!important]\n> Ważne *bardzo*\n>\n> drugi akapit\n\n> cytat",
        ),
        (
            "details open with nested admonition",
            "<details open><summary>Więcej *info*</summary><aside class=\"admonition tip\"><p>rada</p></aside></details>",
            "> [!note]+ Więcej \\*info\\*\n> > [!tip]\n> > rada",
        ),
        (
            "math",
            "<p>a <span class=\"math-tex\">\\(x_1 &lt; y`\\)</span></p><span class=\"math-tex\">\\[\\int_0^1 x\\,dx\\]</span>",
            "a `` $x_1 < y`$ ``\n\n```math\n\\int_0^1 x\\,dx\n```",
        ),
        // A formula is checked in its paragraph as the editor reads it. A `$` of the text that
        // would pair with it (or with another `$` of the text) is escaped, so the formula stays;
        // where a letter or digit right after it pairs the delimiters differently, the formulas of
        // that line stay code with their LaTeX source.
        (
            "formulas next to prices",
            "<p>Cena $5, a wzór <span class=\"math-tex\">\\(x^2\\)</span>. Kosztuje 5$.<span class=\"math-tex\">\\(y\\)</span></p>",
            "Cena $5, a wzór $x^2$. Kosztuje 5$.$y$",
        ),
        (
            "prices pairing next to a formula",
            "<p>Cena $10, Netflix 15$ i wzór <span class=\"math-tex\">\\(x^2\\)</span> – żółw</p>",
            "Cena \\$10, Netflix 15$ i wzór $x^2$ – żółw",
        ),
        (
            "formula after a dollar of the text",
            "<p>Zmienna $b,<span class=\"math-tex\">\\(x\\)</span> koniec</p>",
            "Zmienna \\$b,$x$ koniec",
        ),
        (
            "formula before a digit",
            "<p><span class=\"math-tex\">\\(x\\)</span>2 i <span class=\"math-tex\">\\(y\\)</span></p>",
            "`$x$`2 i `$y$`",
        ),
        (
            "dollar on the line before",
            "<p>Cena $b<br>wzór,<span class=\"math-tex\">\\(x\\)</span></p><p>Dalej <span class=\"math-tex\">\\(y\\)</span>.</p>",
            "Cena \\$b\nwzór,$x$\n\nDalej $y$.",
        ),
        // Text that only looks like a formula to the editor is text: its dollar is escaped, and
        // its hashtags too.
        (
            "hashtag between dollars",
            "<p>Plik $a$b #pilne$ koniec</p>",
            "Plik \\$a$b \\#pilne$ koniec",
        ),
        (
            "footnotes",
            "<p>tekst<span class=\"footnote-reference\" data-footnote-index=\"2\" data-footnote-id=\"ab\"><sup>\
             <a href=\"#fnab\">[2]</a></sup></span></p><ol class=\"footnote-section footnotes\"><li \
             class=\"footnote-item\" data-footnote-index=\"2\" data-footnote-id=\"ab\"><span \
             class=\"footnote-back-link\"><sup><strong><a href=\"#fnrefab\">^</a></strong></sup></span><div \
             class=\"footnote-content\"><p>przypis <a href=\"Inna.html\">link</a></p><p>dalej</p></div>\
             </li></ol>",
            "tekst[^2]\n\n[^2]: przypis [[Inna|link]]\n\n    dalej",
        ),
        (
            "include note and previews",
            "<section class=\"include-note\" data-note-id=\"Ab12\" data-box-size=\"small\">&nbsp;</section>\
             <p><span class=\"link-mention\" data-url=\"https://x.org/?a=1&amp;b=2\" \
             data-title=\"X &amp; Y\"></span> i <span class=\"tn-icon bx bx-star\"></span>ikona</p>\
             <section class=\"link-embed\" data-url=\"https://y.org\"></section>",
            "![[note Ab12]]\n\n[X & Y](https://x.org/?a=1&b=2) i ikona\n\n<https://y.org>",
        ),
        (
            "code languages",
            "<pre><code class=\"language-text-x-csrc\">int x;</code></pre><pre><code \
             class=\"language-text-x-trilium-auto\">auto</code></pre><pre><code \
             class=\"language-application-javascript-env-backend\">api.x()</code></pre>",
            "```c\nint x;\n```\n\n```\nauto\n```\n\n```javascript\napi.x()\n```",
        ),
        (
            "reference and plain links",
            "<p><a class=\"reference-link\" href=\"Cel.html\">Stary tytuł</a> <a \
             href=\"Cel.html\">własny</a> <a href=\"https://example.org\">www</a></p>",
            "[[Cel]] [[Cel|własny]] [www](https://example.org)",
        ),
        (
            "figure caption and page break",
            "<figure class=\"image\"><img src=\"a.png\"><figcaption>Podpis</figcaption></figure><div \
             class=\"page-break\" style=\"page-break-after:always;\"><span style=\"display:none;\">&nbsp;\
             </span></div><p>po</p>",
            "![[a.png]]\n\nPodpis\n\npo",
        ),
        (
            "scripts and unsafe links",
            "<p><script>alert(1)</script><a href=\"javascript:alert(2)\">kliknij</a><img src=\"x\" \
             onerror=\"alert(3)\"></p><iframe src=\"https://evil.example\"></iframe>",
            "kliknij![[x]]",
        ),
        (
            "forged markers",
            "<p><img src=\"trilium-raw:0\"> <a href=\"trilium-ref:x\">a</a></p>",
            "![[trilium-raw-:0]] [a](trilium-ref-:x)",
        ),
        ("forged block markers", "<p>a\u{E0F0}0\u{E0F1}b</p>", "a0b"),
        // Items holding several blocks keep them, indented below the marker.
        (
            "list item with code",
            "<ol><li><p>Krok pierwszy</p><pre><code class=\"language-text-x-sh\">echo raz\n  wcięte  </code></pre></li><li><p>Krok drugi</p></li></ol>",
            "1. Krok pierwszy\n\n   ```sh\n   echo raz\n     wcięte  \n   ```\n2. Krok drugi",
        ),
        (
            "list item starting with code",
            "<ol><li><pre><code>#include &lt;x&gt;  </code></pre><p>po</p></li></ol>",
            "1. ```\n   #include <x>  \n   ```\n\n   po",
        ),
        (
            "list item with text around a paragraph",
            "<ul><li>nazwa to sh (<p>NB: /bin/sh bywa dowiązaniem</p>)</li><li>dalej</li></ul>",
            "- nazwa to sh (\n\n  NB: /bin/sh bywa dowiązaniem\n\n  )\n- dalej",
        ),
        (
            "list items with a quote, an image and a nested list",
            "<ul><li>Krok 3<blockquote><p>cytat</p></blockquote></li><li><p>obraz</p><figure \
             class=\"image\"><img src=\"a.png\"></figure><ul><li>pod</li></ul></li></ul>",
            "- Krok 3\n\n  > cytat\n- obraz\n\n  ![[a.png]]\n\t- pod",
        ),
        (
            "to-do items with blocks",
            "<ul class=\"todo-list\"><li><label class=\"todo-list__label\"><input type=\"checkbox\" \
             checked=\"checked\"><span class=\"todo-list__label__description\">zrobione</span></label>\
             <pre><code>kod</code></pre></li><li data-trilium-task-state=\"doing\"><label><input \
             type=\"checkbox\"><span>w toku</span></label><p>opis</p></li></ul>",
            "- [x] zrobione\n\n  ```\n  kod\n  ```\n- [/] w toku\n\n  opis",
        ),
        (
            "empty to-do items left out",
            "<ul class=\"todo-list\"><li><label class=\"todo-list__label\"><input type=\"checkbox\" \
             disabled=\"disabled\"><span class=\"todo-list__label__description\">&nbsp;&nbsp;</span>\
             </label></li><li><label><input type=\"checkbox\" checked><span>zrobione</span></label></li></ul>",
            "- [x] zrobione",
        ),
        (
            "lists and quotes next to each other",
            "<ol><li>a</li></ol><ol start=\"5\"><li>b</li><li>c</li></ol><ul><li>d</li></ul><ul><li>e</li>\
             </ul><blockquote><p>f</p></blockquote><blockquote><p>g</p></blockquote>",
            "1. a\n\n5) b\n6) c\n\n- d\n\n* e\n\n> f\n\n> g",
        ),
        (
            "quote in a table stays in its cell",
            "<table><tr><td><blockquote><p>q</p></blockquote></td><td>x</td></tr></table>",
            "| q | x |\n| --- | --- |",
        ),
        // Footnotes of notes Trilium imported from Markdown.
        (
            "footnotes of an imported note",
            "<p>tekst<a\n  href=\"#fn2b8\"><sup>[1]</sup></a> i dalej</p><ol><li><p><a \
             href=\"#fnref2b8\"><strong><sup>^</sup></strong></a></p><p><a \
             href=\"https://example.org/x\">źródło</a></p></li></ol>",
            "tekst[^1] i dalej\n\n[^1]: [źródło](https://example.org/x)",
        ),
        // Pretty-printed pages: the indentation after `</pre>` is no part of the code.
        (
            "code of a pretty-printed page",
            "<p>a</p><pre><code>x = 1</code></pre>\n        <p>b</p>",
            "a\n\n```\nx = 1\n```\n\nb",
        ),
        // Trilium has no inline tags: hashtag-like text stays text.
        (
            "hashtags",
            "<p>Ukryta przez #archived, kolor #a13d5f, kanał #node.js, numer #2, # spacja, C#, (#nawias) i \
             <code>#kod</code></p><p>#początek</p>",
            "Ukryta przez \\#archived, kolor \\#a13d5f, kanał \\#node.js, numer #2, # spacja, C#, (\\#nawias) i \
             `#kod`\n\n\\#początek",
        ),
        (
            "code fences longer than the code's backticks",
            "<pre><code>a ```` b</code></pre><p><span class=\"math-tex\">\\(x``y\\)</span></p>",
            "`````\na ```` b\n`````\n\n``` $x``y$ ```",
        ),
    ];
    let resolver = test_resolver();
    for (name, html, markdown) in rows {
        assert_eq!(
            trilium::html_note_to_markdown(html, &resolver),
            markdown,
            "{name}"
        );
    }
}

#[test]
fn page_body() {
    let html = String::from_utf8(page("T", "<p>x</p><div>y</div>")).unwrap();
    assert_eq!(trilium::note_body(&html), "<p>x</p><div>y</div>");
    assert_eq!(
        trilium::note_body("<html><body><h1 data-trilium-h1>T</h1><p>x</p></body></html>"),
        "<p>x</p>"
    );
    assert_eq!(trilium::note_body("<p>fragment</p>"), "<p>fragment</p>");
}

#[test]
fn markdown_conversion() {
    let rows = [
        ("title line removed", "# Tytuł\r\nTreść\n", "Treść"),
        ("other heading kept", "# Inny\nTreść", "# Inny\nTreść"),
        (
            "callout type",
            "> [!WARNING]\n> Uwaga",
            "> [!warning]\n> Uwaga",
        ),
        (
            "task states",
            "- [?] może\n- [/] w toku\n    - [!] własny",
            "- [ ] może\n- [/] w toku\n    - [ ] własny",
        ),
        (
            "math",
            "Wzór $E=mc^2$ i $$a$$, ale $5 i $10.\n\n$$\\sum x$$",
            "Wzór $E=mc^2$ i $$a$$, ale $5 i $10.\n\n```math\n\\sum x\n```",
        ),
        ("math of 0.63", "Wzór \\\\(E=mc^2\\\\).", "Wzór $E=mc^2$."),
        (
            "single tilde strike",
            "~skreślone~ i ~~podwójne~~, około ~5 km",
            "~~skreślone~~ i ~~podwójne~~, około ~5 km",
        ),
        (
            "raw html escaped, autolinks kept",
            "Znaki <script>alert(1)</script> i <b> oraz <https://x.org> <a@b.pl>",
            "Znaki \\<script>alert(1)\\</script> i \\<b> oraz <https://x.org> <a@b.pl>",
        ),
        (
            "inline html islands",
            "H<sub>2</sub>O, <kbd>Ctrl</kbd>, <span style=\"color:red\">czerwony</span>, ikona \
             <span class=\"tn-icon bx bx-star\"></span> tu, <a class=\"reference-link\" href=\"Cel.md\">Cel</a>",
            "H2O, `Ctrl`, czerwony, ikona tu, [[Cel]]",
        ),
        (
            "html block",
            "Przed\n<figure class=\"image\"><img src=\"a.png\"></figure><section class=\"include-note\" data-note-id=\"N1\">&nbsp;</section>\nPo",
            "Przed\n\n![[a.png]]\n\n![[note N1]]\n\nPo",
        ),
        (
            "details block",
            "<details>\n    <summary>Więcej</summary>\n    <p>Ukryte.</p>\n</details>",
            "> [!note]- Więcej\n> Ukryte.",
        ),
        (
            "footnotes",
            "Tekst<sup><a href=\"#fnab\">[1]</a></sup>.\n\n1.  <sup><strong><a href=\"#fnrefab\">^</a></strong></sup>\n    \n    Przypis _ważny_.\n    \n    Drugi akapit.",
            "Tekst[^1].\n\n[^1]: Przypis _ważny_.\n\n    Drugi akapit.",
        ),
        (
            "links",
            "[tekst](Cel.md) ![](obraz.png) [www](https://x.org) [stary](Plik z spacjami.txt) [poza](#root/abc/def)",
            "[[Cel|tekst]] ![[obraz.png]] [www](https://x.org) [[Plik z spacjami|stary]] poza",
        ),
        (
            "code untouched",
            "```text-x-python\nx = \"<b>$a$</b>\"  \n```\n`$b$ <i>`\n~~~csrc\n~x~\n~~~",
            "```python\nx = \"<b>$a$</b>\"  \n```\n`$b$ <i>`\n~~~c\n~x~\n~~~",
        ),
        // zadam/trilium 0.6x: Turndown escaped the TeX (`\` -> `\\`, `_` -> `\_`, `[` -> `\[`).
        (
            "math of 0.63 unescaped",
            "Makro \\\\(% \\\\f is #1f(#2) \\\\int\\_{-\\\\infty}^\\\\infty \\\\hat\\\\xi\\\\,e^{2 \\\\pi i}\\\\) koniec",
            "Makro $% \\f is #1f(#2) \\int_{-\\infty}^\\infty \\hat\\xi\\,e^{2 \\pi i}$ koniec",
        ),
        (
            "display math of 0.63",
            "Przed\n\n\\\\\\[\\\\displaystyle \\\\frac{1}{2\\_a}\\\\\\]\n\nPo",
            "Przed\n\n```math\n\\displaystyle \\frac{1}{2_a}\n```\n\nPo",
        ),
        (
            "display math blocks on one line",
            "$$a$$ $$\\Gamma(n)$$",
            "```math\na\n```\n\n```math\n\\Gamma(n)\n```",
        ),
        (
            "inline math before a letter",
            "$x$y oraz $5 i $10",
            "`$x$`y oraz $5 i $10",
        ),
        (
            "inline math after a dollar of the text",
            "Zmienna $b,\\\\(x\\\\) koniec",
            "Zmienna $b,`$x$` koniec",
        ),
        (
            "inline math after a dollar on the line before",
            "Cena $b\nwzór,$x$ i $y$",
            "Cena $b\nwzór,`$x$` i `$y$`",
        ),
        (
            "hashtag after a formula and a letter",
            "Wzór $a$b #pilne$ koniec",
            "Wzór `$a$`b \\#pilne$ koniec",
        ),
        (
            "math with angle brackets",
            "$a<b$ i <b>x</b> <i",
            "$a<b$ i **x** \\<i",
        ),
        (
            "footnotes of an imported note",
            "Tekst.[<sup>[1]</sup>](#fn2b8)\n\n1.  [**<sup>^</sup>**](#fnref2b8)\n    \n    [https://x.org/a](https://x.org/a)",
            "Tekst.[^1]\n\n[^1]: [https://x.org/a](https://x.org/a)",
        ),
        (
            "bracketed superscript",
            "Indeks<sup>[2]</sup> i H<sub>2</sub>O",
            "Indeks\\[2\\] i H2O",
        ),
        (
            "figures in a table row",
            "| <figure class=\"image\"><img src=\"a.png\"></figure> | tekst |\n| --- | --- |\n| x <figure class=\"image\"><img src=\"b.png\"><figcaption>Podpis</figcaption></figure> | y |",
            "| ![[a.png]] | tekst |\n| --- | --- |\n| x ![[b.png]] Podpis | y |",
        ),
        (
            "ordered lists next to each other",
            "1.  a\n2.  b\n\n5.  c\n6.  d\n\n7.  e\n\nakapit\n\n1.  f",
            "1.  a\n2.  b\n\n5)  c\n6)  d\n\n7)  e\n\nakapit\n\n1.  f",
        ),
        (
            "empty to-do items left out",
            "- [ ] \n- [x] zrobione\n- [ ] \u{00A0}\u{00A0}\n    - [ ] pod",
            "- [x] zrobione\n-\n    - [ ] pod",
        ),
        (
            "hashtags",
            "Tag #archived, #2, [link](#frag), [[Cel#Sekcja]] i `#kod`\n#początek",
            "Tag \\#archived, #2, [[#frag|link]], [[Cel#Sekcja]] i `#kod`\n\\#początek",
        ),
    ];
    let resolver = test_resolver();
    for (name, markdown, expected) in rows {
        assert_eq!(
            trilium::markdown_note_to_markdown(markdown, "Tytuł", &resolver),
            expected,
            "{name}"
        );
    }
}

#[test]
fn formulas_give_no_tags() {
    // A formula's `#` is part of the formula: no tag for the imported note (SYNTAX §11), and the
    // importer's marks never reach a note, also when the export holds those characters itself.
    let resolver = test_resolver();
    let md = trilium::markdown_note_to_markdown(
        "Makro \\\\(% \\\\f is #1f(#2) \\\\int\\_{-\\\\infty}^\\\\infty\\\\) koniec",
        "",
        &resolver,
    );
    assert_eq!(
        md,
        "Makro $% \\f is #1f(#2) \\int_{-\\infty}^\\infty$ koniec"
    );
    assert!(
        brulion_markdown::inlines::extract_inline(&md, 0, 0)
            .tags
            .is_empty()
    );
    let marks = "\u{E0F2}$x$\u{E0F3}";
    assert_eq!(
        trilium::markdown_note_to_markdown(&format!("a {marks}2"), "", &resolver),
        "a $x$2"
    );
    assert_eq!(
        trilium::html_note_to_markdown(&format!("<p>a {marks}2</p>"), &resolver),
        "a $x$2"
    );
}

#[test]
fn pathological_content() {
    // Hostile notes never crash and stay (close to) linear: a generous bound.
    let rows: [(&str, String, bool); 17] = [
        ("nested spans", format!("{}x", "<span>".repeat(5000)), false),
        (
            "nested admonitions",
            "<aside class=\"admonition note\"><p>a</p>".repeat(3000),
            false,
        ),
        (
            "nested details",
            "<details><summary>s</summary><p>a</p>".repeat(3000),
            false,
        ),
        ("nested sections", "<section><aside>".repeat(3000), false),
        (
            "task states without checkboxes",
            "<ul><li data-trilium-task-state=\"doing\">".repeat(2000),
            false,
        ),
        (
            "unclosed math and footnotes",
            format!(
                "{}{}",
                "<span class=\"math-tex\">\\(x".repeat(5000),
                "<ol class=\"footnote-section\"><li>".repeat(3000)
            ),
            false,
        ),
        (
            "markdown line of islands",
            "<span>a</span><sub>".repeat(20_000),
            true,
        ),
        (
            "markdown unclosed blocks",
            "<details>\n".repeat(20_000),
            true,
        ),
        (
            "markdown math and tildes",
            "$a$ ~b~ \\\\(c\\\\) ".repeat(20_000),
            true,
        ),
        (
            "deep spans",
            format!("{}x", "<span>".repeat(150_000)),
            false,
        ),
        ("deep divs", format!("{}x", "<div>".repeat(150_000)), false),
        (
            "deep unclosed lists",
            format!("{}x", "<ol><li>".repeat(40_000)),
            false,
        ),
        (
            "deep lists with blocks",
            "<ul><li><p>a</p><p>b</p>".repeat(20_000),
            false,
        ),
        // Long backtick runs: fences and code spans grow in one pass.
        (
            "backticks in code",
            format!("<pre><code>{}</code></pre>", "`".repeat(1_000_000)),
            false,
        ),
        (
            "backticks in math",
            format!(
                "<span class=\"math-tex\">\\({}\\)</span>",
                "`".repeat(1_000_000)
            ),
            false,
        ),
        (
            "markdown backticks in math",
            format!("$${}$$", "`".repeat(1_000_000)),
            true,
        ),
        (
            "markdown display math of 0.63",
            format!("{}x", "\\\\\\[a\\\\\\] ".repeat(100_000)),
            true,
        ),
    ];
    let resolver = test_resolver();
    for (name, content, markdown) in rows {
        let started = Instant::now();
        if markdown {
            let _ = trilium::markdown_note_to_markdown(&content, "T", &resolver);
        } else {
            let _ = trilium::html_note_to_markdown(&content, &resolver);
        }
        let ms = started.elapsed().as_millis();
        assert!(ms < 60_000, "{name} took {ms} ms");
    }
}

#[test]
fn many_notes() {
    // A large export: 3000 notes in 30 folders, each linking to the previous one, with a to-do
    // list and a table — every link resolves, the import stays fast.
    const FOLDERS: usize = 30;
    const PER_FOLDER: usize = 100;
    let mut folders = Vec::with_capacity(FOLDERS);
    let mut entries = Vec::with_capacity(FOLDERS * PER_FOLDER + 1);
    for f in 0..FOLDERS {
        let folder_title = format!("Folder {f}");
        let mut children = Vec::with_capacity(PER_FOLDER);
        for k in 0..PER_FOLDER {
            let n = f * PER_FOLDER + k;
            let title = format!("Notatka {n}");
            let data_name = format!("{title}.html");
            children.push(Meta::new(&format!("n{n}"), &title).data(&data_name));
            let previous = if n == 0 {
                String::new()
            } else {
                format!("#root/f0/n{}", n - 1)
            };
            entries.push(entry(
                &format!("{folder_title}/{data_name}"),
                &page(
                    &title,
                    &format!(
                        "<p>Treść notatki {n} — zażółć gęślą jaźń. <a href=\"{previous}\">poprzednia</a></p>\
                         <ul class=\"todo-list\"><li><label><input type=\"checkbox\"><span>zadanie</span></label></li></ul>\
                         <figure class=\"table\"><table><tr><td>a</td><td>b</td></tr></table></figure>"
                    ),
                ),
            ));
        }
        folders.push(
            Meta::new(&format!("f{f}"), &folder_title)
                .dir(&folder_title)
                .children(children),
        );
    }
    entries.insert(0, entry("!!!meta.json", &meta_json(&folders)));
    let archive = zip("duży.zip", &entries);
    let started = Instant::now();
    let r = import_files(&[archive], &options("Trilium"));
    let ms = started.elapsed().as_millis();
    assert_eq!(r.files.len(), FOLDERS * PER_FOLDER);
    assert_eq!(
        text_at(&r, "Trilium/Folder 29/Notatka 2999.md"),
        "Treść notatki 2999 — zażółć gęślą jaźń. [[Trilium/Folder 29/Notatka 2998|poprzednia]]\n\n\
         - [ ] zadanie\n\n| a | b |\n| --- | --- |\n"
    );
    assert!(r.warnings.is_empty());
    assert!(ms < 120_000, "took {ms} ms");
}

#[test]
fn languages() {
    let rows = [
        ("python", "text/x-python", true, "python"),
        (
            "frontend js",
            "application/javascript;env=frontend",
            true,
            "javascript",
        ),
        ("plain", "text/plain", true, ""),
        ("c++", "text/x-c++src", true, "cpp"),
        ("unknown mime", "text/x-zig", true, "zig"),
        ("unknown src mime", "text/x-foosrc", true, "foo"),
        ("mermaid", "text/vnd.mermaid", true, "mermaid"),
        (
            "sqlite trilium",
            "text/x-sqlite; schema=trilium",
            true,
            "sql",
        ),
        ("class python", "text-x-python", false, "python"),
        ("class csrc", "csrc", false, "c"),
        ("class auto", "text-x-trilium-auto", false, ""),
        ("class plain", "plain", false, ""),
        (
            "class backend",
            "application-javascript-env-backend",
            false,
            "javascript",
        ),
        ("fence python", "python", false, "python"),
        ("fence custom", "calc", false, "calc"),
        ("hostile", "x\"><script>", false, "xscript"),
    ];
    for (name, input, mime, expected) in rows {
        let got = if mime {
            trilium::language_for_mime(input)
        } else {
            trilium::language_for_code_class(input)
        };
        assert_eq!(got, expected, "{name}");
    }
}
