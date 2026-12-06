//! Pandoc exporter (`export_pandoc.cpp`): the notes as one Pandoc Markdown document (YAML title
//! block, a section per note with identifiers for every link, block references and embeds
//! resolved) in a ZIP with the attachments it links to — `pandoc <name>.md -o <name>.docx` (or
//! .pdf, .odt, .epub…) in the unpacked folder. One page is exported as the document itself, without
//! a section heading.
//!
//! The one exporter part A has: the renderer's tests ([`crate::pandocrender`]) read the document.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use brulion_markdown::{BlockKind, ParsedNote};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{eq_ignore_case, is_space};

use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter};
use crate::exportutil::{
    ExportVault, VaultNote, block_text, linked_heading, mime_for_picture_format, ordered_notes,
    section_blocks, web_picture_file_name,
};
use crate::files::FileEntry;
use crate::importutil::PathClaims;
use crate::links::encode_link_path;
use crate::pandocrender::{PandocLinks, PandocRenderer};

/// A YAML single-quoted scalar (pandoc reads metadata values as Markdown: `text` is escaped).
fn yaml_string(text: &str) -> String {
    let escaped = PandocRenderer::escape(text)
        .replace('\n', " ")
        .replace('\'', "''");
    format!("'{escaped}'")
}

fn trimmed(s: &str) -> &str {
    s.trim_matches(is_space)
}

fn destination(fragment: &str) -> String {
    if fragment.is_empty() {
        String::new()
    } else {
        format!("#{fragment}")
    }
}

struct Document<'v> {
    vault: &'v ExportVault,
    notes: Vec<&'v VaultNote>,
    single: bool,
    prefixes: HashMap<String, String>,
    anchors: HashMap<String, String>,
    title_headings: HashMap<String, usize>,
    used: RefCell<HashSet<String>>,
    claims: RefCell<PathClaims>,
    claims_ready: Cell<bool>,
    web_paths: RefCell<HashMap<String, String>>,
    web_files: RefCell<Vec<FileEntry>>,
}

impl<'v> Document<'v> {
    fn new(vault: &'v ExportVault) -> Document<'v> {
        let notes = ordered_notes(vault);
        let single = notes.len() == 1;
        let mut prefixes = HashMap::new();
        let mut anchors = HashMap::new();
        let mut title_headings = HashMap::new();
        for (i, n) in notes.iter().enumerate() {
            let anchor = format!("n{}", i + 1);
            prefixes.insert(n.path.clone(), format!("{anchor}-"));
            if !single {
                anchors.insert(n.path.clone(), anchor);
            }
            // The first heading that repeats the title becomes the title (no heading twice).
            let Some(parsed) = &n.parsed else { continue };
            let first = parsed
                .blocks
                .iter()
                .position(|b| b.parent.is_none() && b.kind != BlockKind::Frontmatter);
            if let Some(at) = first {
                let b = &parsed.blocks[at];
                if b.kind == BlockKind::Heading
                    && b.heading_level == 1
                    && eq_ignore_case(trimmed(&b.text), trimmed(&parsed.title))
                {
                    title_headings.insert(n.path.clone(), at);
                }
            }
        }
        Document {
            vault,
            notes,
            single,
            prefixes,
            anchors,
            title_headings,
            used: RefCell::new(HashSet::new()),
            claims: RefCell::new(PathClaims::new(None)),
            claims_ready: Cell::new(false),
            web_paths: RefCell::new(HashMap::new()),
            web_files: RefCell::new(Vec::new()),
        }
    }

    fn render(&self, input: &ExportInput) -> String {
        let title = match (
            self.single,
            self.notes.first().and_then(|n| n.parsed.as_ref()),
        ) {
            (true, Some(parsed)) => parsed.title.clone(),
            _ => self.vault.vault_name(),
        };
        let mut out = format!("---\ntitle: {}\n", yaml_string(&title));
        if let Some(now) = input.now {
            out.push_str(&format!(
                "date: '{:04}-{:02}-{:02}'\n",
                now.year(),
                now.month(),
                now.day()
            ));
        }
        out.push_str("---\n");
        for n in &self.notes {
            let Some(parsed) = &n.parsed else { continue };
            let mut parts: Vec<String> = Vec::new();
            if !self.single {
                parts.push(format!(
                    "# {} {{#{}}}",
                    PandocRenderer::escape(&parsed.title),
                    self.anchors.get(&n.path).map_or("", String::as_str)
                ));
            }
            if !parsed.tags.is_empty() {
                let tags: Vec<String> = parsed
                    .tags
                    .iter()
                    .map(|t| match self.tag_link(t) {
                        Some(page) if !page.is_empty() => {
                            format!("[#{}]({page}){{.tag}}", PandocRenderer::escape(t))
                        }
                        _ => PandocRenderer::tag_span(t),
                    })
                    .collect();
                parts.push(tags.join(" "));
            }
            // An Obsidian Excalidraw plugin drawing: its picture, not the plugin's Markdown.
            let body = match self.vault.drawing_picture(&n.path) {
                Some(picture) => self.drawing_markdown(parsed, &picture),
                None => PandocRenderer::new(self.links(n, false)).render_note(parsed),
            };
            if !body.is_empty() {
                parts.push(body);
            }
            if !parts.is_empty() {
                out.push('\n');
                out.push_str(&parts.join("\n\n"));
                out.push('\n');
            }
        }
        out
    }

    /// The attachments the document links to, sorted.
    fn used_attachments(&self) -> Vec<String> {
        let mut out: Vec<String> = self.used.borrow().iter().cloned().collect();
        out.sort_by(|a, b| utf16_cmp(a, b));
        out
    }

    /// Identifier a link to `target` (heading / block) leads to; "" for the single note itself.
    fn fragment(&self, target: &str, heading: &str, block_id: &str) -> String {
        let prefix = self.prefixes.get(target).map_or("", String::as_str);
        if !block_id.is_empty() {
            return format!("{prefix}{}", PandocRenderer::block_anchor(block_id));
        }
        if !heading.is_empty() {
            // The identifier the heading itself gets: its block id's, else its text's.
            let parsed = self.vault.note(target).and_then(|n| n.parsed.as_ref());
            let found = parsed.and_then(|p| linked_heading(p, heading).map(|f| (p, f)));
            if let Some((p, at)) = found {
                if self.title_headings.get(target) != Some(&at) {
                    let b = &p.blocks[at];
                    return format!(
                        "{prefix}{}",
                        if b.id.is_empty() {
                            PandocRenderer::heading_anchor(&b.text)
                        } else {
                            PandocRenderer::block_anchor(&b.id)
                        }
                    );
                }
            }
        }
        self.anchors.get(target).cloned().unwrap_or_default()
    }

    /// The picture of an Obsidian Excalidraw plugin drawing (`ExportVault::drawing_picture`).
    fn drawing_markdown(&self, note: &ParsedNote, picture: &str) -> String {
        format!(
            "![{}]({})",
            PandocRenderer::escape(&note.title),
            self.attachment_path(picture)
        )
    }

    /// Path of an attachment from the document (it sits at the root of the archive folder). A
    /// first segment with ':' gets "./" (it would read as a URL scheme).
    fn attachment_path(&self, path: &str) -> String {
        self.used.borrow_mut().insert(path.to_owned());
        let mut href = encode_link_path(path);
        let colon = href.find(':');
        let slash = href.find('/');
        if let Some(c) = colon {
            if slash.is_none_or(|s| c < s) {
                href.insert_str(0, "./");
            }
        }
        href
    }

    /// Destination of the copy of a picture from the internet (`ExportInput::web_pictures`),
    /// claimed at its first use; `None`: the picture keeps its URL.
    fn web_picture_path(&self, url: &str) -> Option<String> {
        if let Some(found) = self.web_paths.borrow().get(url) {
            return Some(found.clone());
        }
        let copy = self.vault.input().web_pictures.get(url)?;
        if copy.data.is_empty() || mime_for_picture_format(&copy.format).is_empty() {
            return None;
        }
        if !self.claims_ready.get() {
            // The archive holds the document and the attachments at their paths.
            let mut claims = self.claims.borrow_mut();
            claims.reserve(&format!(
                "{}.md",
                paths::sanitize_file_name(&self.vault.vault_name())
            ));
            for a in self.vault.attachments() {
                claims.reserve(&a.path);
            }
            for a in self.vault.made_pictures() {
                claims.reserve(&a.path);
            }
            self.claims_ready.set(true);
        }
        let path = self
            .claims
            .borrow_mut()
            .claim(&format!("assets/web/{}", web_picture_file_name(copy)));
        self.web_files
            .borrow_mut()
            .push(FileEntry::new(path.clone(), copy.data.clone()));
        let encoded = encode_link_path(&path);
        self.web_paths
            .borrow_mut()
            .insert(url.to_owned(), encoded.clone());
        Some(encoded)
    }

    fn tag_link(&self, tag: &str) -> Option<String> {
        let page = self.vault.index().resolve_tag(tag)?;
        self.vault.note(&page)?;
        Some(destination(
            self.anchors.get(&*page).map_or("", String::as_str),
        ))
    }

    /// The links of `note`. An embedded copy of a note (`embedded`) has no identifiers (the
    /// original has them) and no nested embeds.
    fn links<'s>(&'s self, note: &VaultNote, embedded: bool) -> PandocLinks<'s> {
        let note_path = note.path.clone();
        let id_prefix = self.prefixes.get(&note_path).cloned().unwrap_or_default();
        let mut l = PandocLinks {
            footnote_prefix: id_prefix.clone(),
            id_prefix,
            ids: !embedded,
            heading_shift: if self.single { 0 } else { 1 },
            skip_block: self.title_headings.get(&note_path).copied(),
            ..PandocLinks::default()
        };
        let path = note_path.clone();
        l.page = Some(Box::new(move |target, heading, block_id| {
            if target.is_empty() {
                return Some(destination(&self.fragment(&path, heading, block_id)));
            }
            let resolved = self.vault.resolve(target, &path)?;
            if self.vault.note(&resolved).is_some() {
                return Some(destination(&self.fragment(&resolved, heading, block_id)));
            }
            Some(self.attachment_path(&resolved))
        }));
        let path = note_path.clone();
        l.drawing = Some(Box::new(move |target| {
            let resolved = self.vault.resolve(target, &path)?;
            let picture = self.vault.drawing_picture(&resolved)?;
            Some(self.attachment_path(&picture))
        }));
        let path = note_path.clone();
        l.attachment = Some(Box::new(move |target| {
            let resolved = self.vault.resolve(target, &path)?;
            if !self.vault.is_attachment(&resolved) {
                return None;
            }
            Some(self.attachment_path(&resolved))
        }));
        l.tag = Some(Box::new(move |tag| self.tag_link(tag)));
        l.web_picture = Some(Box::new(move |url| self.web_picture_path(url)));
        l.block = Some(Box::new(move |id| {
            let (block_path, index) = self.vault.block(id)?;
            let n = self.vault.note(&block_path)?;
            let parsed = n.parsed.as_ref()?;
            Some((
                destination(&self.fragment(&block_path, "", id)),
                block_text(parsed, index as i64),
            ))
        }));
        if !embedded {
            let path = note_path;
            l.embed = Some(Box::new(move |target, heading, block_id| -> String {
                let Some(resolved) = self.vault.resolve(target, &path) else {
                    return String::new();
                };
                let Some(n) = self.vault.note(&resolved) else {
                    return String::new();
                };
                let Some(parsed) = n.parsed.as_ref() else {
                    return String::new();
                };
                if resolved == path {
                    return String::new();
                }
                if let Some(picture) = self.vault.drawing_picture(&resolved) {
                    return self.drawing_markdown(parsed, &picture);
                }
                let inner = PandocRenderer::new(self.links(n, true));
                let blocks: Vec<usize> = if !block_id.is_empty() {
                    parsed
                        .block_ids
                        .get(block_id)
                        .copied()
                        .into_iter()
                        .collect()
                } else if !heading.is_empty() {
                    section_blocks(parsed, heading)
                } else {
                    Vec::new()
                };
                let label = PandocRenderer::escape(&parsed.title);
                let href = destination(&self.fragment(&resolved, heading, block_id));
                let title_link = if href.is_empty() {
                    label
                } else {
                    format!("[{label}]({href})")
                };
                let body = if blocks.is_empty() && heading.is_empty() && block_id.is_empty() {
                    inner.render_note(parsed)
                } else {
                    inner.render_blocks(parsed, &blocks, 0)
                };
                if body.is_empty() {
                    format!("**{title_link}**")
                } else {
                    format!("**{title_link}**\n\n{body}")
                }
            }));
        }
        l
    }
}

/// The "pandoc" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct PandocExporter;

impl Exporter for PandocExporter {
    fn id(&self) -> &str {
        "pandoc"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "Pandoc Markdown (ZIP)")
    }

    fn file_extension(&self) -> String {
        ".zip".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let document = Document::new(&vault);
        let text = document.render(input);
        let root = paths::sanitize_file_name(&vault.vault_name());
        let mut entries = vec![FileEntry::new(
            format!("{root}/{root}.md"),
            text.into_bytes(),
        )];
        for path in document.used_attachments() {
            if let Some(a) = vault.attachment(&path) {
                entries.push(FileEntry::new(format!("{root}/{}", a.path), a.data.clone()));
            }
        }
        for copy in document.web_files.borrow().iter() {
            entries.push(FileEntry::new(
                format!("{root}/{}", copy.path),
                copy.data.clone(),
            ));
        }
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("pandoc", ".zip"),
                mime: "application/zip".to_owned(),
                data: vault.zip(&entries),
            }],
            warnings: Vec::new(),
        }
    }
}

/// The "pandoc" exporter for a registry.
pub fn make_pandoc_exporter() -> Box<dyn Exporter> {
    Box::new(PandocExporter)
}
