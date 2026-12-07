//! Apple Notes importer (docs/IMPORT.md "Apple Notes"): the notes database of a Mac — the folder
//! ~/Library/Group Containers/group.com.apple.notes copied from the Mac (or a ZIP of it): its
//! NoteStore.sqlite (with NoteStore.sqlite-wal, whose committed changes count) and the
//! attachments under Accounts/<account>/ (Media, FallbackImages, FallbackPDFs, Previews). Read
//! with Brulion's own SQLite reader ([`crate::sqlitereader`]) and protocol buffers decoder
//! ([`crate::protobuf`]), after Obsidian Importer's Apple Notes importer and the Apple Cloud Notes
//! Parser's schema.
//!
//! Folders become folders (the default "Notes" folder the import folder itself, several accounts
//! a folder each); notes in "Recently Deleted" and locked notes are left out (counted). A note's
//! formatted text (the gzipped NoteStoreProto: text + attribute runs) becomes Markdown: title,
//! heading and subheading, bold / italic / strikethrough, highlights, links, monospaced blocks as
//! code fences, bulleted, dashed, numbered lists and checklists (`- [x]`) with their levels, block
//! quotes; its first line is the title (left out of the text). Attachments: pictures and files
//! (Media), drawings (their rendered image), scanned documents (the PDF, else the page images),
//! tables (the CRDT of the table: a Markdown table), web links (a link with the page's title),
//! #tags, @mentions, links to other notes (wiki links) (`import_applenotes.cpp`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use brulion_markdown::{Value, VariantMap};
use brulion_qt::simplified;
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::{case_fold, is_space};
use jiff::Timestamp;
use regex::Regex;

use crate::files::InputFile;
use crate::htmlmarkdown::escape_markdown_text;
use crate::htmlutil::escape_text_formulas;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{
    ImportContext, VaultPath, add_title_alias, attachment_link, note_with_frontmatter,
    page_segment, tag_name, wall_clock,
};
use crate::iomsg::plural;
use crate::links::wiki_link;
use crate::protobuf::ProtoMessage;
use crate::sqlitereader::{SqlValue, SqliteReader};
use crate::zip::gunzip;

/// Seconds between the Unix epoch and Core Data's (2001-01-01 UTC).
const CORE_DATA_EPOCH: i64 = 978_307_200;
/// Largest unpacked note or table.
const MAX_NOTE_BYTES: i64 = 64 << 20;
const MAX_FOLDER_DEPTH: usize = 32;
const MAX_TITLE_LENGTH: usize = 200;
const ATTACHMENT_CHAR: char = '\u{FFFC}';
const SOFT_RETURN: char = '\u{2028}';

/// `\s` of PCRE without Unicode properties.
const WS: &str = r"[ \t\n\x0B\x0C\r]";

const DEFAULT: i32 = -1;
const TITLE: i32 = 0;
const HEADING: i32 = 1;
const SUBHEADING: i32 = 2;
const MONOSPACED: i32 = 4;
const DOTTED_LIST: i32 = 100;
const DASHED_LIST: i32 = 101;
const NUMBERED_LIST: i32 = 102;
const CHECKBOX: i32 = 103;

const REGULAR: i32 = 0;
const BOLD: i32 = 1;
const ITALIC: i32 = 2;
const BOLD_ITALIC: i32 = 3;

fn is_list_style(s: i32) -> bool {
    matches!(s, DOTTED_LIST | DASHED_LIST | NUMBERED_LIST | CHECKBOX)
}

fn is_note_store(f: &InputFile) -> bool {
    paths::basename(&f.path) == "NoteStore.sqlite" && f.data.starts_with(b"SQLite format 3\0")
}

/// One attribute run of a note's text.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    length: i32,
    style: i32,
    indent: i32,
    checklist: bool,
    done: bool,
    blockquote: bool,
    weight: i32,
    strikethrough: bool,
    link: String,
    emphasis: i32,
    attachment_id: String,
    attachment_uti: String,
}

impl Default for Run {
    fn default() -> Self {
        Run {
            length: 0,
            style: DEFAULT,
            indent: 0,
            checklist: false,
            done: false,
            blockquote: false,
            weight: REGULAR,
            strikethrough: false,
            link: String::new(),
            emphasis: 0,
            attachment_id: String::new(),
            attachment_uti: String::new(),
        }
    }
}

impl Run {
    /// The same look as `o` (everything but the length).
    fn same_look(&self, o: &Run) -> bool {
        self.style == o.style
            && self.indent == o.indent
            && self.checklist == o.checklist
            && self.done == o.done
            && self.blockquote == o.blockquote
            && self.weight == o.weight
            && self.strikethrough == o.strikethrough
            && self.link == o.link
            && self.emphasis == o.emphasis
            && self.attachment_id == o.attachment_id
            && self.attachment_uti == o.attachment_uti
    }

    fn block_attachment(&self) -> bool {
        !self.attachment_id.is_empty()
            && !self
                .attachment_uti
                .contains("com.apple.notes.inlinetextattachment")
    }
}

#[derive(Debug, Default)]
struct NoteText {
    text: String,
    runs: Vec<Run>,
    valid: bool,
}

/// A Note message (ciofecaforensics.Note: 2 noteText, 5 attributeRun).
fn parse_note(note: &ProtoMessage) -> NoteText {
    let mut out = NoteText::default();
    if !note.valid() {
        return out;
    }
    out.text = note.string(2);
    for f in note.repeated(5) {
        let r = ProtoMessage::new(f.bytes);
        if !r.valid() {
            continue;
        }
        let mut run = Run {
            length: r.integer(1, 0).clamp(0, 1 << 30) as i32,
            ..Run::default()
        };
        let ps = r.message(2);
        if ps.valid() {
            run.style = if ps.has(1) {
                ps.integer(1, 0) as i32
            } else {
                DEFAULT
            };
            run.indent = ps.integer(4, 0).clamp(0, 12) as i32;
            let cl = ps.message(5);
            run.checklist = cl.valid() && ps.has(5);
            run.done = cl.integer(2, 0) != 0;
            run.blockquote = ps.integer(8, 0) != 0;
        }
        run.weight = r.integer(5, 0) as i32;
        run.strikethrough = r.integer(7, 0) != 0;
        run.link = r.string(9);
        run.emphasis = r.integer(14, 0) as i32;
        let att = r.message(12);
        if att.valid() && r.has(12) {
            run.attachment_id = att.string(1);
            run.attachment_uti = att.string(2);
        }
        out.runs.push(run);
    }
    out.valid = true;
    out
}

/// A NoteStoreProto (gzipped): 2 Document → 3 Note.
fn decode_note_data(zdata: &[u8]) -> NoteText {
    let Some(raw) = gunzip(zdata, MAX_NOTE_BYTES) else {
        return NoteText::default();
    };
    parse_note(&ProtoMessage::new(&raw).message(2).message(3))
}

fn first_line(text: &str) -> String {
    for line in text.split('\n') {
        let line: String = line
            .chars()
            .filter(|&c| c != ATTACHMENT_CHAR)
            .map(|c| {
                if c == SOFT_RETURN || c == '\u{2029}' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        let line = line.trim();
        if !line.is_empty() {
            return line.to_owned();
        }
    }
    String::new()
}

fn note_title(text: &str, stored: &str) -> String {
    static MARKER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"^(?:[-+*]|[0-9]+[.)]){WS}+")).expect("valid pattern")
    });
    let mut line = first_line(text);
    if line.is_empty() {
        return simplified(stored);
    }
    let stripped = MARKER.replace(&line, "").trim().to_owned();
    if !stripped.is_empty() {
        line = stripped;
    }
    if utf16_len(&line) > MAX_TITLE_LENGTH {
        line = line[..cut_length(&line, MAX_TITLE_LENGTH)]
            .trim()
            .to_owned();
    }
    line
}

/// One row of ZICCLOUDSYNCINGOBJECT (the columns the import reads).
#[derive(Debug, Default)]
struct CloudObject {
    pk: i64,
    entity: i32,
    values: HashMap<String, SqlValue>,
}

impl CloudObject {
    fn text(&self, column: &str) -> String {
        self.values
            .get(column)
            .map(SqlValue::to_text)
            .unwrap_or_default()
    }
    fn integer(&self, column: &str) -> i64 {
        self.values.get(column).map_or(0, SqlValue::to_i64)
    }
    fn real(&self, column: &str) -> f64 {
        self.values.get(column).map_or(0.0, SqlValue::to_f64)
    }
    fn blob(&self, column: &str) -> Vec<u8> {
        self.values
            .get(column)
            .map(SqlValue::to_bytes)
            .unwrap_or_default()
    }
    fn is_null(&self, column: &str) -> bool {
        !self.values.get(column).is_some_and(SqlValue::is_valid)
    }
}

struct AppleNotesImporter;

impl Importer for AppleNotesImporter {
    fn id(&self) -> &str {
        "applenotes"
    }
    fn name(&self) -> String {
        "Apple Notes".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["NoteStore.sqlite", "*.zip"].map(String::from).to_vec()
    }
    fn detect(&self, files: &[InputFile]) -> i32 {
        if files.iter().any(is_note_store) {
            95
        } else {
            0
        }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let Some(store) = files.iter().find(|f| is_note_store(f)) else {
            ctx.warn(&tr!(
                "IoMessages",
                "No NoteStore.sqlite was found: choose the group.com.apple.notes folder copied from the Mac."
            ));
            return ctx.take();
        };
        let mut db = Database::new(files, store, &mut ctx);
        if db.open() {
            db.import_notes();
        }
        ctx.take()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    None,
    Code,
    List,
}

struct Fragment {
    run: Run,
    text: String,
}

struct Database<'a> {
    store: &'a InputFile,
    ctx: &'a mut ImportContext,
    /// Folded path under the group folder.
    by_path: HashMap<String, &'a InputFile>,
    /// Folded "<account>/<path>".
    by_account_path: HashMap<String, &'a InputFile>,
    /// Folded path under any account.
    by_relative: HashMap<String, &'a InputFile>,
    db: Option<SqliteReader>,
    entities: HashMap<String, i32>,
    objects: Vec<CloudObject>,
    by_pk: HashMap<i64, usize>,
    by_identifier: HashMap<String, usize>,
    note_data: HashMap<i64, Vec<u8>>,
    /// Note identifier (upper case) → page.
    note_paths: HashMap<String, VaultPath>,
    titles: HashMap<usize, String>,
    paths: HashMap<usize, VaultPath>,
    multi_account: bool,
    current_folder: i64,
    mode: Mode,
    list_number: i32,
    list_indent: i32,
    unreadable: i64,
    missing_files: i64,
    unknown_attachments: i64,
}

impl<'a> Database<'a> {
    fn new(files: &'a [InputFile], store: &'a InputFile, ctx: &'a mut ImportContext) -> Self {
        static ACCOUNT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)^Accounts/([^/]+)/(.+)$").expect("valid pattern"));
        let root = paths::dirname(&store.path).to_owned();
        let prefix = if root.is_empty() {
            String::new()
        } else {
            format!("{root}/")
        };
        let mut by_path = HashMap::new();
        let mut by_account_path = HashMap::new();
        let mut by_relative = HashMap::new();
        for f in files {
            if !prefix.is_empty() && !f.path.starts_with(&prefix) {
                continue;
            }
            let rel = &f.path[prefix.len()..];
            by_path.insert(case_fold(rel), f);
            if let Some(m) = ACCOUNT.captures(rel) {
                by_account_path.insert(case_fold(&format!("{}/{}", &m[1], &m[2])), f);
                by_relative.insert(case_fold(&m[2]), f);
            }
        }
        Database {
            store,
            ctx,
            by_path,
            by_account_path,
            by_relative,
            db: None,
            entities: HashMap::new(),
            objects: Vec::new(),
            by_pk: HashMap::new(),
            by_identifier: HashMap::new(),
            note_data: HashMap::new(),
            note_paths: HashMap::new(),
            titles: HashMap::new(),
            paths: HashMap::new(),
            multi_account: false,
            current_folder: 0,
            mode: Mode::None,
            list_number: 0,
            list_indent: 0,
            unreadable: 0,
            missing_files: 0,
            unknown_attachments: 0,
        }
    }

    fn open(&mut self) -> bool {
        let wal: &[u8] = self
            .by_path
            .get("notestore.sqlite-wal")
            .map_or(&[][..], |w| w.data.as_slice());
        let reader = match SqliteReader::open(self.store.data.clone(), wal) {
            Ok(r) => r,
            Err(error) => {
                self.ctx.warn(&tr!(
                    "IoMessages",
                    "NoteStore.sqlite cannot be read: %1",
                    error
                ));
                return false;
            }
        };
        let (Some(keys), Some(objects), Some(note_data)) = (
            reader.table("Z_PRIMARYKEY").cloned(),
            reader.table("ZICCLOUDSYNCINGOBJECT").cloned(),
            reader.table("ZICNOTEDATA").cloned(),
        ) else {
            self.ctx.warn(&tr!(
                "IoMessages",
                "This NoteStore.sqlite has no notes Brulion can read (it may come from a macOS version before 10.11)."
            ));
            return false;
        };
        let column = |table: &crate::sqlitereader::SqlTable, name: &str| {
            table.columns.iter().position(|c| c.as_str() == name)
        };
        let (ent_column, name_column) = (column(&keys, "Z_ENT"), column(&keys, "Z_NAME"));
        let mut entities: HashMap<String, i32> = HashMap::new();
        reader.scan(
            &keys,
            &mut |_, v| {
                let at = |c: Option<usize>| c.and_then(|c| v.get(c)).cloned().unwrap_or_default();
                entities.insert(at(name_column).to_text(), at(ent_column).to_i64() as i32);
                true
            },
            &[],
        );
        self.entities = entities;
        // The columns differ between macOS versions: those the table has.
        const WANTED: [&str; 33] = [
            "Z_PK",
            "Z_ENT",
            "ZIDENTIFIER",
            "ZTITLE1",
            "ZTITLE2",
            "ZNAME",
            "ZFOLDER",
            "ZPARENT",
            "ZFOLDERTYPE",
            "ZOWNER",
            "ZNOTE",
            "ZMEDIA",
            "ZTYPEUTI",
            "ZFILENAME",
            "ZGENERATION1",
            "ZFALLBACKIMAGEGENERATION",
            "ZFALLBACKPDFGENERATION",
            "ZSIZEWIDTH",
            "ZSIZEHEIGHT",
            "ZALTTEXT",
            "ZTOKENCONTENTIDENTIFIER",
            "ZTITLE",
            "ZURLSTRING",
            "ZMERGEABLEDATA1",
            "ZCREATIONDATE",
            "ZCREATIONDATE1",
            "ZCREATIONDATE2",
            "ZCREATIONDATE3",
            "ZMODIFICATIONDATE",
            "ZMODIFICATIONDATE1",
            "ZISPASSWORDPROTECTED",
            "ZISPINNED",
            "ZMARKEDFORDELETION",
        ];
        let mut columns: Vec<usize> = Vec::new();
        let mut names: Vec<&str> = Vec::new();
        for c in WANTED {
            if let Some(i) = column(&objects, c) {
                columns.push(i);
                names.push(c);
            }
        }
        let mut collected: Vec<CloudObject> = Vec::new();
        let complete = reader.scan(
            &objects,
            &mut |rowid, v| {
                let mut o = CloudObject {
                    pk: rowid,
                    ..CloudObject::default()
                };
                for (k, &col) in columns.iter().enumerate() {
                    if let Some(value) = v.get(col).filter(|value| value.is_valid()) {
                        o.values.insert(names[k].to_owned(), value.clone());
                    }
                }
                o.entity = o.integer("Z_ENT") as i32;
                if o.values.contains_key("Z_PK") {
                    o.pk = o.integer("Z_PK");
                }
                collected.push(o);
                true
            },
            &columns,
        );
        for (i, o) in collected.iter().enumerate() {
            self.by_pk.insert(o.pk, i);
            let id = o.text("ZIDENTIFIER");
            if !id.is_empty() {
                self.by_identifier
                    .insert(brulion_util::unicode::to_upper(&id), i);
            }
        }
        self.objects = collected;
        let note_column = column(&note_data, "ZNOTE");
        let data_column = column(&note_data, "ZDATA");
        let wanted: Vec<usize> = [note_column, data_column].into_iter().flatten().collect();
        let mut datas: HashMap<i64, Vec<u8>> = HashMap::new();
        let notes_complete = reader.scan(
            &note_data,
            &mut |_, v| {
                let at = |c: Option<usize>| c.and_then(|c| v.get(c)).cloned().unwrap_or_default();
                let data = at(data_column).to_bytes();
                if !data.is_empty() {
                    datas.insert(at(note_column).to_i64(), data);
                }
                true
            },
            &wanted,
        );
        self.note_data = datas;
        if !complete || !notes_complete {
            self.ctx.warn(&tr!(
                "IoMessages",
                "NoteStore.sqlite is damaged; the notes Brulion could read were imported."
            ));
        }
        self.db = Some(reader);
        true
    }

    fn import_notes(&mut self) {
        let note_entity = self.entities.get("ICNote").copied().unwrap_or(-1);
        // Notes to import and where they go.
        let mut accounts_with_notes: HashSet<i64> = HashSet::new();
        let mut notes: Vec<usize> = Vec::new();
        let (mut locked, mut deleted) = (0i64, 0i64);
        for i in 0..self.objects.len() {
            let o = &self.objects[i];
            if o.entity != note_entity || o.is_null("ZTITLE1") {
                continue;
            }
            if o.integer("ZMARKEDFORDELETION") != 0 || self.folder_type(o.integer("ZFOLDER")) == 1 {
                deleted += 1;
                continue;
            }
            if o.integer("ZISPASSWORDPROTECTED") != 0 {
                locked += 1;
                continue;
            }
            notes.push(i);
            accounts_with_notes.insert(self.account_of(o.integer("ZFOLDER")));
        }
        self.multi_account = accounts_with_notes.len() > 1;
        // Titles and paths first: notes link to each other.
        let mut texts: HashMap<usize, NoteText> = HashMap::new();
        for &i in &notes {
            let (pk, stored, folder, identifier) = {
                let o = &self.objects[i];
                (
                    o.pk,
                    o.text("ZTITLE1"),
                    o.integer("ZFOLDER"),
                    o.text("ZIDENTIFIER"),
                )
            };
            let text = decode_note_data(self.note_data.get(&pk).map_or(&[][..], Vec::as_slice));
            if !text.valid {
                self.unreadable += 1;
                continue;
            }
            let title = note_title(&text.text, &stored);
            let mut segments = self.folder_segments(folder);
            segments.push(page_segment(&if title.is_empty() {
                tr!("IoMessages", "Untitled note")
            } else {
                title.clone()
            }));
            let path = self.ctx.claim_page(&segments.join("/"));
            self.note_paths
                .insert(brulion_util::unicode::to_upper(&identifier), path.clone());
            self.titles.insert(i, title);
            self.paths.insert(i, path);
            texts.insert(i, text);
        }
        for &i in &notes {
            if let Some(text) = texts.get(&i) {
                self.write_note(i, text);
            }
        }
        if locked > 0 {
            self.ctx.warn(&plural(
                "%n locked note(s) were left out: unlock them in Apple Notes (on the Mac) and copy the folder again.",
                locked,
            ));
        }
        if deleted > 0 {
            self.ctx.warn(&plural(
                "%n recently deleted note(s) were left out.",
                deleted,
            ));
        }
        if self.unreadable > 0 {
            let n = self.unreadable;
            self.ctx.warn(&plural(
                "%n note(s) could not be read and were left out.",
                n,
            ));
        }
        if self.missing_files > 0 {
            let n = self.missing_files;
            self.ctx.warn(&plural(
                "%n attachment(s) are not in the copied folder (still in iCloud, or the folder was copied without them) and were left out.",
                n,
            ));
        }
        if self.unknown_attachments > 0 {
            let n = self.unknown_attachments;
            self.ctx.warn(&plural(
                "%n attachment(s) of a kind Brulion does not know were left out.",
                n,
            ));
        }
        if notes.is_empty() {
            self.ctx.warn(&tr!(
                "IoMessages",
                "No notes were found in NoteStore.sqlite."
            ));
        }
    }

    fn object(&self, pk: i64) -> Option<&CloudObject> {
        self.by_pk.get(&pk).map(|&i| &self.objects[i])
    }

    fn by_identifier(&self, id: &str) -> Option<&CloudObject> {
        self.by_identifier
            .get(&brulion_util::unicode::to_upper(id))
            .map(|&i| &self.objects[i])
    }

    fn folder_type(&self, folder: i64) -> i32 {
        self.object(folder)
            .map_or(0, |f| f.integer("ZFOLDERTYPE") as i32)
    }

    fn account_of(&self, folder: i64) -> i64 {
        self.object(folder).map_or(0, |f| f.integer("ZOWNER"))
    }

    fn account_uuid(&self, folder: i64) -> String {
        self.object(self.account_of(folder))
            .map(|a| a.text("ZIDENTIFIER"))
            .unwrap_or_default()
    }

    /// Folders from the account down to the note's folder (the default "Notes" folder adds none).
    fn folder_segments(&self, folder: i64) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<i64> = HashSet::new();
        let mut current = folder;
        while current != 0 && !seen.contains(&current) && out.len() < MAX_FOLDER_DEPTH {
            seen.insert(current);
            let Some(f) = self.object(current) else {
                break;
            };
            let name = simplified(&f.text("ZTITLE2"));
            if !f.text("ZIDENTIFIER").starts_with("DefaultFolder") && !name.is_empty() {
                out.insert(0, page_segment(&name));
            }
            current = f.integer("ZPARENT");
        }
        if self.multi_account
            && let Some(a) = self.object(self.account_of(folder))
            && !a.text("ZNAME").trim().is_empty()
        {
            out.insert(0, page_segment(&simplified(&a.text("ZNAME"))));
        }
        out
    }

    fn wall(core_data: f64, zone: &jiff::tz::TimeZone) -> String {
        if core_data <= 0.0 {
            return String::new();
        }
        match Timestamp::from_second(core_data as i64 + CORE_DATA_EPOCH) {
            Ok(at) => wall_clock(&at, zone),
            Err(_) => String::new(),
        }
    }

    fn write_note(&mut self, index: usize, text: &NoteText) {
        let (folder, mut created, c2, c1, modified, pinned) = {
            let o = &self.objects[index];
            (
                o.integer("ZFOLDER"),
                o.real("ZCREATIONDATE3"),
                o.real("ZCREATIONDATE2"),
                o.real("ZCREATIONDATE1"),
                o.real("ZMODIFICATIONDATE1"),
                o.integer("ZISPINNED") != 0,
            )
        };
        self.current_folder = folder;
        let body = self.convert(text, false);
        let mut fm = VariantMap::new();
        let zone = self.ctx.options().time_zone.clone();
        if created <= 0.0 {
            created = c2;
        }
        if created <= 0.0 {
            created = c1;
        }
        let c = Self::wall(created, &zone);
        if !c.is_empty() {
            fm.insert("created".to_owned(), Value::String(c));
        }
        let u = Self::wall(modified, &zone);
        if !u.is_empty() {
            fm.insert("updated".to_owned(), Value::String(u));
        }
        if pinned {
            fm.insert("pinned".to_owned(), Value::Bool(true));
        }
        fm.insert("source".to_owned(), Value::String("Apple Notes".to_owned()));
        add_title_alias(&mut fm, self.titles.get(&index).map_or("", String::as_str));
        let path = self.paths.get(&index).cloned().unwrap_or_default();
        self.ctx.add_page(
            &path,
            &note_with_frontmatter(
                &fm,
                &[
                    "aliases".to_owned(),
                    "created".to_owned(),
                    "updated".to_owned(),
                    "pinned".to_owned(),
                    "source".to_owned(),
                ],
                &escape_text_formulas(&body),
            ),
        );
    }

    // ---- Text ----------------------------------------------------------------------------------

    /// Runs with the same look joined, then split at line breaks and outer whitespace (Markdown
    /// marks must not cross lines nor start or end at a space).
    fn fragments(note: &NoteText) -> Vec<Fragment> {
        static SPLIT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(r"(^{WS}+|{WS}*\n{WS}*|{WS}+$)")).expect("valid pattern")
        });
        let mut out: Vec<Fragment> = Vec::new();
        // The text in UTF-16 units, as the runs' lengths count them.
        let units: Vec<u16> = note.text.encode_utf16().collect();
        let mut offset = 0usize;
        let mut i = 0;
        while i < note.runs.len() {
            let run = &note.runs[i];
            let mut unit_text: Vec<u16> = Vec::new();
            loop {
                let length = note.runs[i].length.max(0) as usize;
                let from = offset.min(units.len());
                let to = (offset + length).min(units.len());
                unit_text.extend_from_slice(&units[from..to]);
                offset += length;
                i += 1;
                if !(i < note.runs.len() && note.runs[i].same_look(run)) {
                    break;
                }
            }
            let text = String::from_utf16_lossy(&unit_text);
            let mut pos = 0usize;
            for m in SPLIT.find_iter(&text) {
                if m.is_empty() {
                    continue;
                }
                if m.start() > pos {
                    out.push(Fragment {
                        run: run.clone(),
                        text: text[pos..m.start()].to_owned(),
                    });
                }
                out.push(Fragment {
                    run: run.clone(),
                    text: m.as_str().to_owned(),
                });
                pos = m.end();
            }
            if pos < text.len() {
                out.push(Fragment {
                    run: run.clone(),
                    text: text[pos..].to_owned(),
                });
            }
        }
        // Text without runs (a damaged note): plain.
        if offset < units.len() && note.runs.is_empty() {
            out.push(Fragment {
                run: Run::default(),
                text: note.text.clone(),
            });
        }
        out
    }

    fn has_text(s: &str) -> bool {
        s.chars().any(|c| !is_space(c))
    }

    fn convert(&mut self, note: &NoteText, table: bool) -> String {
        static URL_LINE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^https?://[^ \t\n\x0B\x0C\r]+$").expect("valid pattern"));
        static BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" *\n").expect("valid pattern"));
        let mut frags = Self::fragments(note);
        // A heading's bold is the heading's own.
        for f in &mut frags {
            if matches!(f.run.style, TITLE | HEADING | SUBHEADING)
                && (f.run.weight == BOLD || f.run.weight == BOLD_ITALIC)
            {
                f.run.weight = if f.run.weight == BOLD_ITALIC {
                    ITALIC
                } else {
                    REGULAR
                };
            }
        }
        let mut skip_title =
            !table && note.text.contains('\n') && !URL_LINE.is_match(&first_line(&note.text));
        let mut title_started = false;
        let mut quoted = false;
        let mut out = String::new();
        self.mode = Mode::None;
        self.list_number = 0;
        self.list_indent = 0;
        for j in 0..frags.len() {
            let run = frags[j].run.clone();
            let mut fragment = frags[j].text.clone();
            if skip_title {
                if !run.attachment_id.is_empty() {
                    skip_title = false;
                } else {
                    if Self::has_text(&fragment) {
                        title_started = true;
                    }
                    if title_started && fragment.contains('\n') {
                        skip_title = false;
                    }
                    continue;
                }
            }
            let at_line_start =
                j == 0 || frags[j - 1].text.contains('\n') || out.is_empty() || out.ends_with('\n');
            if at_line_start && Self::has_text(&fragment) {
                // A blank line ends a quote (else the next line would continue it).
                if quoted && !run.blockquote && !out.ends_with("\n\n") {
                    out.push('\n');
                }
                quoted = run.blockquote;
            }
            out.push_str(&self.mode_change(&run));
            if fragment.contains(SOFT_RETURN) {
                let replacement = if self.mode == Mode::List {
                    format!("\n{}", "\t".repeat(run.indent as usize + 1))
                } else {
                    "\n".to_owned()
                };
                fragment = fragment.replace(SOFT_RETURN, &replacement);
            }
            if !Self::has_text(&fragment) || self.mode == Mode::Code {
                if self.mode == Mode::Code {
                    fragment.retain(|c| c != ATTACHMENT_CHAR);
                }
                out.push_str(&fragment);
                continue;
            }
            if !run.attachment_id.is_empty() {
                let a = self.attachment(&run);
                if at_line_start && !run.block_attachment() {
                    let p = self.paragraph(&run, &a);
                    out.push_str(&p);
                } else {
                    out.push_str(&a);
                }
                continue;
            }
            fragment.retain(|c| c != ATTACHMENT_CHAR);
            let mut t = if !run.link.is_empty() && run.link == fragment {
                if is_web_link(&run.link) {
                    fragment.clone()
                } else {
                    escape_markdown_text(&fragment, false, false)
                }
            } else {
                let mut t = escape_markdown_text(&fragment, false, false);
                match run.weight {
                    BOLD => t = format!("**{t}**"),
                    ITALIC => t = format!("*{t}*"),
                    BOLD_ITALIC => t = format!("***{t}***"),
                    _ => {}
                }
                if run.strikethrough {
                    t = format!("~~{t}~~");
                }
                if !run.link.is_empty() {
                    t = self.link_to(&run.link, &t);
                }
                t
            };
            if run.emphasis > 0 {
                t = format!("=={t}==");
            }
            if at_line_start {
                let p = self.paragraph(&run, &t);
                out.push_str(&p);
            } else {
                out.push_str(&t);
            }
        }
        if self.mode == Mode::Code {
            out.push_str("\n```");
        }
        self.mode = Mode::None;
        out = collapse_blank_lines(&out).trim().to_owned();
        if table {
            out = BR.replace_all(&out, "<br>").replace('|', "\\|");
        }
        out
    }

    fn mode_change(&mut self, run: &Run) -> String {
        let mut prefix = String::new();
        if self.mode == Mode::List
            && ((run.indent == 0 && !is_list_style(run.style)) || run.block_attachment())
        {
            self.mode = Mode::None;
            // A blank line ends the list (else the paragraph would continue its last item).
            prefix.push('\n');
        }
        if self.mode == Mode::Code && run.style != MONOSPACED {
            self.mode = Mode::None;
            prefix.push_str("```\n");
        }
        if self.mode == Mode::None {
            if run.style == MONOSPACED {
                self.mode = Mode::Code;
                prefix.push_str("\n```\n");
            } else if is_list_style(run.style) {
                self.mode = Mode::List;
            }
        }
        prefix
    }

    fn paragraph(&mut self, run: &Run, text: &str) -> String {
        static BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(&format!(r"^(?:[-+*>]{WS}|#{{1,6}}{WS}|[0-9]+[.)]{WS})"))
                .expect("valid pattern")
        });
        let indent = "\t".repeat(run.indent as usize);
        let mut prelude = if run.blockquote { "> " } else { "" }.to_owned();
        if self.list_number != 0 && (run.style != NUMBERED_LIST || self.list_indent != run.indent) {
            self.list_indent = run.indent;
            self.list_number = 0;
        }
        match run.style {
            TITLE => return format!("{prelude}# {text}"),
            HEADING => return format!("{prelude}## {text}"),
            SUBHEADING => return format!("{prelude}### {text}"),
            DASHED_LIST | DOTTED_LIST => return format!("{prelude}{indent}- {text}"),
            NUMBERED_LIST => {
                self.list_number += 1;
                return format!("{prelude}{indent}{}. {text}", self.list_number);
            }
            CHECKBOX => {
                return format!(
                    "{prelude}{indent}{}{text}",
                    if run.done { "- [x] " } else { "- [ ] " }
                );
            }
            _ => {}
        }
        if self.mode == Mode::List {
            prelude.push_str(&indent);
        }
        // Text that would read as Markdown at a line start ("1. ", "- ", "# ").
        if BLOCK_START.is_match(text) {
            return format!("{prelude}\\{text}");
        }
        format!("{prelude}{text}")
    }

    fn link_to(&self, url: &str, label: &str) -> String {
        static NOTE_URI: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"applenotes:note/([^?&#/ \t\n\x0B\x0C\r]+)").expect("valid pattern")
        });
        if let Some(m) = NOTE_URI.captures(url) {
            let target = self
                .note_paths
                .get(&brulion_util::unicode::to_upper(&m[1]))
                .cloned()
                .unwrap_or_default();
            if target.is_empty() {
                return label.to_owned();
            }
            return wiki_link(
                paths::strip_markdown_extension(&target),
                "",
                "",
                label,
                false,
            );
        }
        if !is_web_link(url) {
            return label.to_owned();
        }
        format!("[{label}]({})", encode_destination(url))
    }

    // ---- Attachments ---------------------------------------------------------------------------

    fn file(&self, relative: &str) -> Option<&'a InputFile> {
        let account = self.account_uuid(self.current_folder);
        if !account.is_empty()
            && let Some(f) = self
                .by_account_path
                .get(&case_fold(&format!("{account}/{relative}")))
        {
            return Some(*f);
        }
        if let Some(f) = self.by_path.get(&case_fold(relative)) {
            return Some(*f);
        }
        self.by_relative.get(&case_fold(relative)).copied()
    }

    /// The attachment's file added to the vault: its embed / link, "" when it is not there.
    fn add_file(&mut self, relative: &str, name: &str) -> String {
        let Some(f) = self.file(relative) else {
            self.missing_files += 1;
            return String::new();
        };
        let file_name = if name.trim().is_empty() {
            paths::basename(&f.path).to_owned()
        } else {
            name.trim().to_owned()
        };
        let path = self.ctx.add_attachment_file(&file_name, f);
        attachment_link(&path, "")
    }

    fn media_of(&mut self, attachment_media: i64) -> String {
        let Some(media) = self.object(attachment_media) else {
            self.missing_files += 1;
            return String::new();
        };
        let (id, name, generation) = (
            media.text("ZIDENTIFIER"),
            media.text("ZFILENAME"),
            media.text("ZGENERATION1"),
        );
        if name.is_empty() {
            self.missing_files += 1;
            return String::new();
        }
        let path = if generation.is_empty() {
            format!("Media/{id}/{name}")
        } else {
            format!("Media/{id}/{generation}/{name}")
        };
        if self.file(&path).is_some() {
            return self.add_file(&path, &name);
        }
        self.add_file(&format!("Media/{id}/{name}"), &name)
    }

    fn drawing(&mut self, id: &str, generation: &str) -> String {
        let drawing = tr!("IoMessages", "Drawing");
        if !generation.is_empty() {
            let p = format!("FallbackImages/{id}/{generation}/FallbackImage.png");
            if self.file(&p).is_some() {
                return self.add_file(&p, &format!("{drawing}.png"));
            }
        }
        for ext in [".png", ".jpg", ".jpeg"] {
            let p = format!("FallbackImages/{id}{ext}");
            if self.file(&p).is_some() {
                return self.add_file(&p, &format!("{drawing}{ext}"));
            }
        }
        self.missing_files += 1;
        String::new()
    }

    fn scan_pages(&mut self, blob: &[u8]) -> String {
        let Some(raw) = gunzip(blob, MAX_NOTE_BYTES) else {
            self.missing_files += 1;
            return String::new();
        };
        let mut links: Vec<String> = Vec::new();
        let data = ProtoMessage::new(&raw).message(2).message(3);
        for e in data.repeated(3) {
            let entry = ProtoMessage::new(e.bytes);
            let map = entry.message(13);
            if !map.valid() || !entry.has(13) {
                continue;
            }
            let image_id = map.first(3).message(2).string(4);
            let Some(image) = self.by_identifier(&image_id) else {
                continue;
            };
            let (identifier, width, height, media) = (
                image.text("ZIDENTIFIER"),
                image.integer("ZSIZEWIDTH"),
                image.integer("ZSIZEHEIGHT"),
                image.pk,
            );
            let preview = format!("Previews/{identifier}-1-{width}x{height}-0.jpeg");
            let link = if self.file(&preview).is_some() {
                let name = format!("{}.jpg", tr!("IoMessages", "Scan page"));
                self.add_file(&preview, &name)
            } else {
                // `mediaOf(*image)`: the image object's own media.
                self.media_of_object(media)
            };
            if !link.is_empty() {
                links.push(link);
            }
        }
        links.join("\n\n")
    }

    /// `mediaOf` of the object `pk`: its ZMEDIA object's file.
    fn media_of_object(&mut self, pk: i64) -> String {
        let media = self.object(pk).map_or(0, |a| a.integer("ZMEDIA"));
        self.media_of(media)
    }

    fn attachment(&mut self, run: &Run) -> String {
        let uti = run.attachment_uti.as_str();
        let found = self.by_identifier(&run.attachment_id).map(|a| a.pk);
        if uti == "com.apple.notes.inlinetextattachment.hashtag" {
            let tag = found
                .and_then(|pk| self.object(pk))
                .map(|a| tag_name(&a.text("ZALTTEXT")))
                .unwrap_or_default();
            return if tag.is_empty() {
                String::new()
            } else {
                format!("#{tag}")
            };
        }
        if uti == "com.apple.notes.inlinetextattachment.mention" {
            return found
                .and_then(|pk| self.object(pk))
                .map(|a| escape_markdown_text(&a.text("ZALTTEXT"), false, false))
                .unwrap_or_default();
        }
        if uti == "com.apple.notes.inlinetextattachment.link" {
            let url = found
                .and_then(|pk| self.object(pk))
                .map(|a| a.text("ZTOKENCONTENTIDENTIFIER"));
            return url.map(|u| self.link_to(&u, "")).unwrap_or_default();
        }
        let Some(pk) = found else {
            self.unknown_attachments += 1;
            return String::new();
        };
        let a = self.object(pk).expect("an object found by its identifier");
        let (id, generation, pdf_generation, url, title, blob, media) = (
            a.text("ZIDENTIFIER"),
            a.text("ZFALLBACKIMAGEGENERATION"),
            a.text("ZFALLBACKPDFGENERATION"),
            a.text("ZURLSTRING"),
            simplified(&a.text("ZTITLE")),
            a.blob("ZMERGEABLEDATA1"),
            a.integer("ZMEDIA"),
        );
        let out = match uti {
            "com.apple.notes.table" => self.table(&blob),
            "public.url" => {
                if is_web_link(&url) {
                    format!(
                        "[**{}**]({})",
                        escape_markdown_text(
                            if title.is_empty() { &url } else { &title },
                            false,
                            true
                        ),
                        encode_destination(&url)
                    )
                } else {
                    escape_markdown_text(&title, false, false)
                }
            }
            "com.apple.notes.gallery" => self.scan_pages(&blob),
            "com.apple.paper.doc.scan" => {
                let pdf = format!("FallbackPDFs/{id}/{pdf_generation}/FallbackPDF.pdf");
                let plain_pdf = format!("FallbackPDFs/{id}/FallbackPDF.pdf");
                let name = format!("{}.pdf", tr!("IoMessages", "Scan"));
                if self.file(&pdf).is_some() {
                    self.add_file(&pdf, &name)
                } else {
                    self.add_file(&plain_pdf, &name)
                }
            }
            "com.apple.paper" | "com.apple.drawing" | "com.apple.drawing.2" => {
                self.drawing(&id, &generation)
            }
            _ => self.media_of(media),
        };
        if out.is_empty() {
            return String::new();
        }
        if run.block_attachment() {
            format!("\n{out}\n")
        } else {
            out
        }
    }

    /// A table attachment's CRDT (MergableDataProto) as a Markdown table.
    fn table(&mut self, blob: &[u8]) -> String {
        let Some(raw) = gunzip(blob, MAX_NOTE_BYTES) else {
            return String::new();
        };
        let data = ProtoMessage::new(&raw).message(2).message(3);
        let mut keys: Vec<String> = Vec::new();
        let mut types: Vec<String> = Vec::new();
        let mut uuids: Vec<Vec<u8>> = Vec::new();
        let mut objects: Vec<ProtoMessage> = Vec::new();
        for f in data.fields() {
            if f.wire != 2 {
                continue;
            }
            match f.number {
                3 => objects.push(ProtoMessage::new(f.bytes)),
                4 => keys.push(f.as_string()),
                5 => types.push(f.as_string()),
                6 => uuids.push(f.bytes.to_vec()),
                _ => {}
            }
        }
        let object_at = |i: i64| -> ProtoMessage {
            usize::try_from(i)
                .ok()
                .and_then(|i| objects.get(i))
                .cloned()
                .unwrap_or_default()
        };
        // ObjectID {2 unsignedIntegerValue, 4 stringValue, 6 objectIndex} → the referenced object's
        // UUID (its custom map's first entry names the index into `uuids`).
        let target_uuid = |object_id: &ProtoMessage| -> Vec<u8> {
            let reference = object_at(object_id.integer(6, -1));
            let at = reference.message(13).first(3).message(2).integer(2, -1);
            usize::try_from(at)
                .ok()
                .and_then(|i| uuids.get(i))
                .cloned()
                .unwrap_or_default()
        };
        let locations = |object: &ProtoMessage| -> (HashMap<Vec<u8>, i32>, i32) {
            let mut indices: HashMap<Vec<u8>, i32> = HashMap::new();
            let mut ordering: Vec<Vec<u8>> = Vec::new();
            let ordered = object.message(16).message(1);
            for att in ordered.message(1).repeated(2) {
                ordering.push(ProtoMessage::new(att.bytes).bytes(2).to_vec());
            }
            for el in ordered.message(2).repeated(1) {
                let element = ProtoMessage::new(el.bytes);
                let wanted = target_uuid(&element.message(1));
                let at = ordering
                    .iter()
                    .position(|u| *u == wanted)
                    .map_or(-1, |p| p as i32);
                indices.insert(target_uuid(&element.message(2)), at);
            }
            (indices, ordering.len() as i32)
        };
        let root_index = objects.iter().position(|o| {
            let map = o.message(13);
            o.has(13)
                && usize::try_from(map.integer(1, -1))
                    .ok()
                    .and_then(|i| types.get(i))
                    .is_some_and(|t| t == "com.apple.notes.ICTable")
        });
        let Some(root_index) = root_index else {
            return String::new();
        };
        let mut rows: HashMap<Vec<u8>, i32> = HashMap::new();
        let mut columns: HashMap<Vec<u8>, i32> = HashMap::new();
        let (mut row_count, mut column_count) = (0i32, 0i32);
        let mut cells = ProtoMessage::default();
        for e in objects[root_index].message(13).repeated(3) {
            let entry = ProtoMessage::new(e.bytes);
            let key = usize::try_from(entry.integer(1, -1))
                .ok()
                .and_then(|i| keys.get(i))
                .cloned()
                .unwrap_or_default();
            let target = object_at(entry.message(2).integer(6, -1));
            match key.as_str() {
                "crRows" => (rows, row_count) = locations(&target),
                "crColumns" => (columns, column_count) = locations(&target),
                "cellColumns" => cells = target,
                _ => {}
            }
        }
        if row_count <= 0 || column_count <= 0 || row_count > 10_000 || column_count > 200 {
            return String::new();
        }
        let (row_count, column_count) = (row_count as usize, column_count as usize);
        let mut grid: Vec<Vec<String>> = vec![vec![String::new(); column_count]; row_count];
        for c in cells.message(6).repeated(1) {
            let column = ProtoMessage::new(c.bytes);
            let x = columns
                .get(&target_uuid(&column.message(1)))
                .copied()
                .unwrap_or(-1);
            let row_data = object_at(column.message(2).integer(6, -1));
            for r in row_data.message(6).repeated(1) {
                let row = ProtoMessage::new(r.bytes);
                let y = rows
                    .get(&target_uuid(&row.message(1)))
                    .copied()
                    .unwrap_or(-1);
                let content = object_at(row.message(2).integer(6, -1));
                if x < 0
                    || y < 0
                    || x as usize >= column_count
                    || y as usize >= row_count
                    || !content.has(10)
                {
                    continue;
                }
                let cell = parse_note(&content.message(10));
                let saved = self.mode;
                grid[y as usize][x as usize] = self.convert(&cell, true);
                self.mode = saved;
            }
        }
        let mut out = String::from("\n");
        for (y, row) in grid.iter().enumerate() {
            out.push_str(&format!("| {} |\n", row.join(" | ")));
            if y == 0 {
                out.push('|');
                for _ in 0..column_count {
                    out.push_str(" --- |");
                }
                out.push('\n');
            }
        }
        out
    }
}

/// Runs of blank lines as one, outside code fences.
fn collapse_blank_lines(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut fence = false;
    for line in text.split('\n') {
        if line.starts_with("```") {
            fence = !fence;
        }
        if !fence && line.trim().is_empty() && out.last().is_some_and(|l| l.trim().is_empty()) {
            continue;
        }
        out.push(line);
    }
    out.join("\n")
}

fn is_web_link(url: &str) -> bool {
    let scheme = Url::new(url).scheme().to_lowercase();
    matches!(scheme.as_str(), "http" | "https" | "mailto" | "tel")
}

fn encode_destination(url: &str) -> String {
    url.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

pub fn make_applenotes_importer() -> Box<dyn Importer> {
    Box::new(AppleNotesImporter)
}
