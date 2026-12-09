//! Markdown exporters (`export_markdown.cpp`): a plain ZIP of the vault ("markdown-zip") and an
//! Obsidian-ready ZIP ("obsidian-zip": Logseq syntax converted to Obsidian Tasks syntax, block
//! references as `[[Page#^id]]`, `.obsidian` settings).

use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::config::VaultConfig;

use crate::exporter::{ExportInput, ExportResult, ExportedFile, Exporter};
use crate::exportutil::{ExportVault, VaultNote, moment_format};
use crate::files::FileEntry;
use crate::links::{FoundLink, replace_links, wiki_link};
use crate::logseq::{LogbookDrawers, logseq_blocks_to_brulion};
use brulion_markdown::LinkKind;

fn root_folder(vault: &ExportVault) -> String {
    paths::sanitize_file_name(&vault.vault_name())
}

/// The "markdown-zip" exporter: the vault's files as they are, in a folder of the archive.
#[derive(Debug, Clone, Copy, Default)]
pub struct MarkdownZipExporter;

impl Exporter for MarkdownZipExporter {
    fn id(&self) -> &str {
        "markdown-zip"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "Markdown (ZIP)")
    }

    fn file_extension(&self) -> String {
        ".zip".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let root = root_folder(&vault);
        let entries: Vec<FileEntry> = input
            .files
            .iter()
            .map(|f| FileEntry::new(format!("{root}/{}", f.path), f.data.clone()))
            .collect();
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("", ".zip"),
                mime: "application/zip".to_owned(),
                data: vault.zip(&entries),
            }],
            warnings: Vec::new(),
        }
    }
}

/// The "obsidian-zip" exporter.
#[derive(Debug, Clone, Copy, Default)]
pub struct ObsidianZipExporter;

impl Exporter for ObsidianZipExporter {
    fn id(&self) -> &str {
        "obsidian-zip"
    }

    fn name(&self) -> String {
        tr!("IoMessages", "Obsidian (ZIP)")
    }

    fn file_extension(&self) -> String {
        ".zip".to_owned()
    }

    fn run(&self, input: &ExportInput) -> ExportResult {
        let vault = ExportVault::new(input);
        let root = format!("{}/", root_folder(&vault));
        let mut entries: Vec<FileEntry> = Vec::new();
        for n in vault.notes() {
            entries.push(FileEntry::new(
                format!("{root}{}", n.path),
                to_obsidian(&vault, n).into_bytes(),
            ));
        }
        for a in vault.attachments() {
            entries.push(FileEntry::new(format!("{root}{}", a.path), a.data.clone()));
        }
        entries.push(FileEntry::new(
            format!("{root}.obsidian/app.json"),
            app_json(vault.config()),
        ));
        entries.push(FileEntry::new(
            format!("{root}.obsidian/daily-notes.json"),
            daily_notes_json(vault.config()),
        ));
        if !vault.config().templates_folder.is_empty() {
            entries.push(FileEntry::new(
                format!("{root}.obsidian/templates.json"),
                templates_json(vault.config()),
            ));
        }
        // Round-trip Obsidian-compatible vault metadata & CSS snippets stored under `.brulion/`.
        for f in &input.files {
            let norm = paths::normalize(&f.path);
            let mapped = match norm.as_str() {
                ".brulion/types.json" => Some(".obsidian/types.json".to_owned()),
                ".brulion/bookmarks.json" => Some(".obsidian/bookmarks.json".to_owned()),
                ".brulion/graph.json" => Some(".obsidian/graph.json".to_owned()),
                ".brulion/hotkeys.json" => Some(".obsidian/hotkeys.json".to_owned()),
                ".brulion/workspaces.json" => Some(".obsidian/workspaces.json".to_owned()),
                ".brulion/unique-note.json" => Some(".obsidian/zk-prefixer.json".to_owned()),
                ".brulion/appearance.json" => Some(".obsidian/appearance.json".to_owned()),
                _ => norm
                    .strip_prefix(".brulion/snippets/")
                    .filter(|rest| {
                        !rest.is_empty()
                            && !rest.contains('/')
                            && brulion_qt::ends_with_ignoring_case(rest, ".css")
                    })
                    .map(|rest| format!(".obsidian/snippets/{rest}")),
            };
            if let Some(target) = mapped {
                entries.push(FileEntry::new(format!("{root}{target}"), f.data.clone()));
            }
        }
        ExportResult {
            files: vec![ExportedFile {
                name: vault.file_name("obsidian", ".zip"),
                mime: "application/zip".to_owned(),
                data: vault.zip(&entries),
            }],
            warnings: Vec::new(),
        }
    }
}

fn to_obsidian(vault: &ExportVault, note: &VaultNote) -> String {
    // Obsidian does not read Logseq's drawers: they would show as text.
    let content = logseq_blocks_to_brulion(&note.content, LogbookDrawers::Remove);
    replace_links(&content, &|l: &FoundLink| -> Option<String> {
        match l.kind {
            LinkKind::BlockRef | LinkKind::BlockEmbed => {
                let (block_path, _) = vault.block(&l.target)?;
                let page = if block_path == note.path {
                    String::new()
                } else {
                    paths::strip_markdown_extension(&block_path).to_owned()
                };
                Some(wiki_link(
                    &page,
                    "",
                    &l.target,
                    "",
                    l.kind == LinkKind::BlockEmbed,
                ))
            }
            LinkKind::Wiki | LinkKind::Embed => {
                // Brulion resolves path links relative to the note; Obsidian from the vault root.
                if !l.target.contains('/') {
                    return None;
                }
                let resolved = vault.resolve(&l.target, &note.path)?;
                let target = if paths::is_markdown(&resolved) {
                    paths::strip_markdown_extension(&resolved).to_owned()
                } else {
                    resolved
                };
                if brulion_util::unicode::eq_ignore_case(&target, &l.target) {
                    return None;
                }
                Some(wiki_link(
                    &target,
                    &l.heading,
                    &l.block_id,
                    &l.display,
                    l.kind == LinkKind::Embed,
                ))
            }
            _ => None,
        }
    })
}

fn app_json(config: &VaultConfig) -> Vec<u8> {
    let mut o = Object::new();
    o.insert(
        "attachmentFolderPath",
        if config.attachments_folder.is_empty() {
            "/"
        } else {
            config.attachments_folder.as_str()
        },
    );
    o.insert("newLinkFormat", "shortest");
    o.insert("useMarkdownLinks", false);
    if !config.new_pages_folder.is_empty() {
        o.insert("newFileLocation", "folder");
        o.insert("newFileFolderPath", config.new_pages_folder.as_str());
    }
    to_json(&Value::Object(o), JsonFormat::Indented).into_bytes()
}

fn daily_notes_json(config: &VaultConfig) -> Vec<u8> {
    let mut o = Object::new();
    o.insert("folder", config.journals_folder.as_str());
    o.insert("format", moment_format(&config.journal_file_format));
    if !config.journal_template.is_empty() {
        o.insert(
            "template",
            paths::strip_markdown_extension(&config.journal_template),
        );
    }
    to_json(&Value::Object(o), JsonFormat::Indented).into_bytes()
}

fn templates_json(config: &VaultConfig) -> Vec<u8> {
    let mut o = Object::new();
    o.insert("folder", config.templates_folder.as_str());
    to_json(&Value::Object(o), JsonFormat::Indented).into_bytes()
}

/// The "markdown-zip" exporter for a registry.
pub fn make_markdown_zip_exporter() -> Box<dyn Exporter> {
    Box::new(MarkdownZipExporter)
}

/// The "obsidian-zip" exporter for a registry.
pub fn make_obsidian_zip_exporter() -> Box<dyn Exporter> {
    Box::new(ObsidianZipExporter)
}
