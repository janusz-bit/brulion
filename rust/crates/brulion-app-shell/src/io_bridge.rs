//! Pure-Rust bridge for Milestone 4B features shared identically between Tauri and WASM:
//! - QR Code extensions (single block, plain/markdown format, arbitrary pairing/E2EE key text,
//!   and saving scanned/assembled QR text as a new note or today's journal entry).
//! - CSV column mapping analysis (`io.analyzeCsv`) via `brulion_io::csvimport::analyze_csv`.
//! - Memory/WASM & dry-run import (`io.importFiles`) across all 19 `brulion_io` importers.
//! - Single-page export (`io.exportPage`) supporting native vector PDF (`PaperPdfRenderer`),
//!   password-protected single-file HTML (`BRL1` via `brulion_publish::protect`), Markdown,
//!   DOCX, Pandoc, and JSON.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::rc::Rc;

use brulion_crypto::{Base64Mode, decode_base64, encode_base64};
use brulion_index::VaultIndex;
use brulion_io::csvimport::{
    CsvColumnOptions, CsvFlavor, CsvImportMode, CsvImportOptions, analyze_csv,
    csv_column_type_from_name, csv_column_type_name,
};
use brulion_io::exporter::{ExportInput, prepare_export_input, run_export};
use brulion_io::exportpaper::exporters_with_paper;
use brulion_io::files::{FileEntry, InputFile};
use brulion_io::importer::{ExistsFn, ImportOptions, ImportedFile, append_imported, run_import};
use brulion_io::importers::builtin_registry;
use brulion_markdown::parse_note;
use brulion_notebook::dialect_config;
use brulion_publish::protect::{PROTECT_ITERATIONS, SiteProtection, lock_texts, protect_site};
use brulion_qr::{
    MAX_BYTES, MAX_CODES, NoteTextOptions, TextFormat, encode as encode_qr, note_text, split_text,
};
use brulion_util::paths;
use brulion_vault::config::VaultConfig;
use brulion_vault::{ChangeSource, Vault};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::paper_pdf::{PaperPdfOptions, PaperPdfRenderer};
use crate::protocol::{
    CsvColumnInfoDto, CsvFileAnalysisDto, CsvImportOptionsDto, IoAnalyzeCsvParams,
    IoCsvAnalysisResult, IoExportPageParams, IoExportPageResult, IoImportFilesParams,
    IoImportFilesResult, IoMemoryFileDto, PageQrParams, PageQrResult, QrEncodeParams, QrPartDto,
    QrReceiveParams, QrReceiveResult, RpcError,
};
use crate::unwritten::read_utf8_for_edit;

const MAX_SAMPLE_PATHS: usize = 25;

fn path_stem(path: &str) -> String {
    let base = path.rsplit('/').next().unwrap_or(path);
    base.rsplit_once('.')
        .map_or_else(|| base.to_string(), |(stem, _)| stem.to_string())
}

fn vault_display_name(vault: &Vault) -> String {
    let trimmed = vault.root_path().trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("Brulion")
        .to_string()
}

// ---- QR Extensions ------------------------------------------------------------------------------

pub fn build_page_qr_for_content_with_options(
    norm: &str,
    title: &str,
    content: &str,
    config: &VaultConfig,
    tz: &TimeZone,
    params: &PageQrParams,
) -> Result<PageQrResult, RpcError> {
    let effective_content = if let Some(block_idx) = params.block_index {
        let dialect = dialect_config(config);
        let parsed = parse_note(norm, content, &dialect, tz);
        if let Some(block) = parsed.blocks.get(block_idx) {
            block.text.as_str().to_string()
        } else {
            return Err(RpcError::invalid_params(format!(
                "Block index {block_idx} out of range"
            )));
        }
    } else {
        content.to_string()
    };

    let format = match params.format.as_deref() {
        Some(f) if f.eq_ignore_ascii_case("plain") => TextFormat::PlainText,
        _ => TextFormat::Markdown,
    };

    let mut payload = if params.block_index.is_some() {
        effective_content.trim().to_string()
    } else {
        note_text(
            &effective_content,
            &NoteTextOptions {
                format,
                title: title.to_string(),
                block_text: None,
            },
        )
    };
    if payload.is_empty() {
        payload = effective_content.trim().to_string();
    }
    if payload.is_empty() {
        payload = title.to_string();
    }

    encode_payload_to_qr(norm, title, &payload, MAX_BYTES)
}

pub fn build_page_qr_with_options(
    vault: &mut Vault,
    tz: &TimeZone,
    params: &PageQrParams,
) -> Result<PageQrResult, RpcError> {
    let norm = paths::normalize(params.page_id.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("pageId cannot be empty"));
    }
    let content = vault
        .read_text(&norm)
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
    let title = path_stem(&norm);
    let config = vault.config().clone();
    build_page_qr_for_content_with_options(&norm, &title, &content, &config, tz, params)
}

pub fn encode_arbitrary_qr(params: &QrEncodeParams) -> Result<PageQrResult, RpcError> {
    let payload = params.text.trim();
    if payload.is_empty() {
        return Err(RpcError::invalid_params("QR text cannot be empty"));
    }
    let title = if params.title.trim().is_empty() {
        "QR".to_string()
    } else {
        params.title.trim().to_string()
    };
    let bound = params
        .max_part_bytes
        .map_or(MAX_BYTES, |b| b.clamp(64, MAX_BYTES));
    encode_payload_to_qr("__qr_custom__", &title, payload, bound)
}

fn encode_payload_to_qr(
    page_id: &str,
    title: &str,
    payload: &str,
    max_part_bytes: usize,
) -> Result<PageQrResult, RpcError> {
    let mut chunks = split_text(payload, max_part_bytes);
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    let truncated = chunks.len() > MAX_CODES;
    chunks.truncate(MAX_CODES);

    let total = chunks.len();
    let mut parts = Vec::with_capacity(total);
    for (idx, chunk) in chunks.iter().enumerate() {
        let code =
            encode_qr(chunk).ok_or_else(|| RpcError::internal("Failed to encode QR code chunk"))?;
        let size = usize::try_from(code.size).unwrap_or(0);
        let mut rows = Vec::with_capacity(size);
        for y in 0..code.size {
            let mut row = String::with_capacity(size);
            for x in 0..code.size {
                row.push(if code.dark(x, y) { '1' } else { '0' });
            }
            rows.push(row);
        }
        parts.push(QrPartDto {
            index: idx + 1,
            total,
            size,
            rows,
        });
    }

    Ok(PageQrResult {
        page_id: page_id.to_string(),
        title: title.to_string(),
        truncated,
        parts,
    })
}

pub fn receive_qr_into_vault(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &QrReceiveParams,
    now_local: DateTime,
) -> Result<QrReceiveResult, RpcError> {
    let text = params.text.trim();
    if text.is_empty() {
        return Err(RpcError::invalid_params("Scanned QR text is empty"));
    }

    let to_journal = params
        .target
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("journal"));

    if to_journal {
        let date = now_local.date();
        let journal_folder = vault.config().journals_folder.clone();
        let rel = if journal_folder.trim().is_empty() {
            format!(
                "{:04}-{:02}-{:02}.md",
                date.year(),
                date.month(),
                date.day()
            )
        } else {
            format!(
                "{}/{:04}-{:02}-{:02}.md",
                journal_folder.trim().trim_end_matches('/'),
                date.year(),
                date.month(),
                date.day()
            )
        };
        // Strict: an unreadable day is never taken for an empty one, and a day that is not
        // UTF-8 would be written back with U+FFFD in place of its letters.
        let existing = read_utf8_for_edit(vault, &rel)?.unwrap_or_default();
        let next = if existing.trim().is_empty() {
            text.to_string()
        } else {
            format!("{}\n\n{text}", existing.trim_end())
        };
        if !vault.write_text(&rel, &next, ChangeSource::User) {
            return Err(RpcError::io(format!("Failed writing journal note: {rel}")));
        }
        index.update(&rel, &next);
        let title = path_stem(&rel);
        return Ok(QrReceiveResult {
            ok: true,
            page_id: rel.clone(),
            path: rel,
            title,
        });
    }

    let raw_title = params
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            text.lines()
                .next()
                .map(|l| l.trim().trim_start_matches('#').trim())
                .filter(|l| !l.is_empty())
                .map(|l| l.chars().take(48).collect::<String>())
                .unwrap_or_else(|| {
                    format!(
                        "QR {:04}-{:02}-{:02} {:02}{:02}",
                        now_local.year(),
                        now_local.month(),
                        now_local.day(),
                        now_local.hour(),
                        now_local.minute()
                    )
                })
        });

    let safe_stem: String = raw_title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_string();
    let base_stem = if safe_stem.is_empty() {
        "QR Note".to_string()
    } else {
        safe_stem
    };
    let mut candidate = format!("{base_stem}.md");
    let mut suffix = 2usize;
    while vault.exists(&candidate) {
        candidate = format!("{base_stem} ({suffix}).md");
        suffix += 1;
    }

    if !vault.write_text(&candidate, text, ChangeSource::User) {
        return Err(RpcError::io(format!("Failed saving QR note: {candidate}")));
    }
    index.update(&candidate, text);

    Ok(QrReceiveResult {
        ok: true,
        page_id: candidate.clone(),
        path: candidate,
        title: raw_title,
    })
}

// ---- CSV Column Mapping Analysis (`io.analyzeCsv`) ----------------------------------------------

pub fn dto_to_csv_options(dto: &CsvImportOptionsDto) -> CsvImportOptions {
    let mut opts = CsvImportOptions::default();
    if let Some(ref mode) = dto.mode {
        opts.mode = if mode.eq_ignore_ascii_case("table") {
            CsvImportMode::Table
        } else {
            CsvImportMode::Pages
        };
    }
    if let Some(ref enc) = dto.encoding {
        opts.encoding = enc.trim().to_string();
    }
    if let Some(ref sep) = dto.separator {
        opts.separator = sep.chars().next();
    }
    opts.header = dto.header;
    if let Some(ref tc) = dto.title_column {
        opts.title_column = tc.clone();
    }
    if let Some(ref tt) = dto.title_template {
        opts.title_template = tt.clone();
    }
    if let Some(ref ft) = dto.folder_template {
        opts.folder_template = ft.clone();
    }
    if let Some(ref bc) = dto.body_column {
        opts.body_column = bc.clone();
    }
    if let Some(ref ls) = dto.list_separator {
        opts.list_separator = ls.clone();
    }
    if let Some(base) = dto.base {
        opts.base = base;
    }
    if let Some(att) = dto.attachments {
        opts.attachments = att;
    }
    let mut cols = HashMap::new();
    for (header, col) in &dto.columns {
        cols.insert(
            header.clone(),
            CsvColumnOptions {
                property: col.property.clone(),
                kind: csv_column_type_from_name(&col.kind).unwrap_or_default(),
            },
        );
    }
    opts.columns = cols;
    opts
}

pub fn analyze_csv_input_files(
    input_files: &[InputFile],
    flavor_name: Option<&str>,
    options_dto: Option<&CsvImportOptionsDto>,
    tz: &TimeZone,
) -> IoCsvAnalysisResult {
    let flavor = match flavor_name {
        Some(f) if f.eq_ignore_ascii_case("airtable") => CsvFlavor::Airtable,
        _ => CsvFlavor::Generic,
    };
    let opts = options_dto.map(dto_to_csv_options).unwrap_or_default();
    let analysis = analyze_csv(input_files, &opts, flavor, tz);
    IoCsvAnalysisResult {
        files: analysis
            .files
            .into_iter()
            .map(|f| CsvFileAnalysisDto {
                path: f.path,
                name: f.name,
                encoding: f.encoding,
                encoding_detected: f.encoding_detected,
                separator: f.separator.to_string(),
                header: f.header,
                columns: f
                    .columns
                    .into_iter()
                    .map(|c| CsvColumnInfoDto {
                        name: c.name,
                        property: c.property,
                        inferred: csv_column_type_name(c.inferred).to_string(),
                        kind: csv_column_type_name(c.kind).to_string(),
                        list_separator: c.list_separator,
                        attachments: c.attachments,
                        filled: c.filled,
                        sample: c.sample,
                    })
                    .collect(),
                rows: f.rows,
                row_count: f.row_count,
                title_column: f.title_column,
                body_column: f.body_column,
                titles: f.titles,
                sample_page: f.sample_page,
                truncated: f.truncated,
            })
            .collect(),
        warnings: analysis.warnings,
    }
}

pub fn decode_memory_files(files: &[IoMemoryFileDto]) -> Result<Vec<InputFile>, RpcError> {
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        let norm = paths::normalize(f.path.trim());
        if norm.is_empty() {
            continue;
        }
        let data =
            decode_base64(f.content_base64.trim(), Base64Mode::Forgiving).ok_or_else(|| {
                RpcError::invalid_params(format!("Invalid base64 payload for file: {}", f.path))
            })?;
        out.push(FileEntry::new(norm, data));
    }
    Ok(out)
}

pub fn analyze_csv_memory(
    params: &IoAnalyzeCsvParams,
    tz: &TimeZone,
) -> Result<IoCsvAnalysisResult, RpcError> {
    let inputs = decode_memory_files(&params.files)?;
    if inputs.is_empty() {
        return Err(RpcError::invalid_params(
            "At least one CSV file is required",
        ));
    }
    Ok(analyze_csv_input_files(
        &inputs,
        params.flavor.as_deref(),
        params.options.as_ref(),
        tz,
    ))
}

// ---- Memory / WASM & Dry-run Import (`io.importFiles`) ------------------------------------------

pub fn import_memory_files(
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &IoImportFilesParams,
    tz: &TimeZone,
) -> Result<IoImportFilesResult, RpcError> {
    let importer_id = params.importer_id.trim();
    if importer_id.is_empty() {
        return Err(RpcError::invalid_params("importerId is required"));
    }
    let registry = builtin_registry();
    let importer = registry
        .by_id(importer_id)
        .ok_or_else(|| RpcError::invalid_params(format!("Unknown importer: {importer_id}")))?;

    let inputs = decode_memory_files(&params.files)?;
    if inputs.is_empty() {
        return Err(RpcError::invalid_params("No input files provided"));
    }

    let target_folder = params
        .target_folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(paths::normalize)
        .unwrap_or_else(|| "Imported".to_string());
    let dry_run = params.dry_run.unwrap_or(false);

    // Snapshot existing vault paths so `run_import` avoids overwriting existing notes.
    let existing_paths: std::collections::HashSet<String> = vault
        .files()
        .into_iter()
        .map(|f| f.path.to_lowercase())
        .collect();
    let exists_fn: ExistsFn = Rc::new(move |rel: &str| {
        let norm = paths::normalize(rel).to_lowercase();
        existing_paths.contains(&norm)
    });

    let mut options = ImportOptions {
        config: vault.config().clone(),
        target_folder: target_folder.clone(),
        exists: Some(exists_fn),
        time_zone: tz.clone(),
        ..ImportOptions::default()
    };
    if let Some(ref csv_dto) = params.csv_options {
        options.csv = dto_to_csv_options(csv_dto);
    }

    let result = run_import(importer, &inputs, &options);
    let mut warnings = result.warnings;
    let counts = write_imported_files(vault, index, &result.files, dry_run, &mut warnings);
    let ImportCounts {
        imported_pages,
        imported_assets,
        skipped,
        sample_paths,
    } = counts;

    Ok(IoImportFilesResult {
        importer_id: importer_id.to_string(),
        dry_run,
        imported_pages,
        imported_assets,
        skipped,
        sample_paths,
        warnings,
        target_folder,
    })
}

/// What [`write_imported_files`] did with an importer's output.
#[derive(Debug, Default, PartialEq, Eq)]
struct ImportCounts {
    /// Notes written (planned, in a dry run).
    imported_pages: usize,
    /// Attachments written (planned, in a dry run).
    imported_assets: usize,
    /// Files with no usable path, pages to be appended to a note that cannot be read or is not
    /// UTF-8, and files whose write failed.
    skipped: usize,
    sample_paths: Vec<String>,
}

/// Write an importer's output into the vault. Every file ends up in exactly one of the three
/// counts, so they always add up to `files.len()`; a page or an asset is counted only once its write
/// succeeded (a dry run counts what it would write and writes nothing).
fn write_imported_files(
    vault: &mut Vault,
    index: &mut VaultIndex,
    files: &[ImportedFile],
    dry_run: bool,
    warnings: &mut Vec<String>,
) -> ImportCounts {
    let mut counts = ImportCounts::default();
    for file in files {
        let norm = paths::normalize(&file.path);
        if norm.is_empty() {
            counts.skipped += 1;
            continue;
        }
        let is_md = norm.to_ascii_lowercase().ends_with(".md");

        // An appended page goes onto the note already there, which is read strictly: one that
        // cannot be read is never taken for an empty note (it would be replaced by the import
        // alone), and one that is not UTF-8 would be written back with U+FFFD in its letters.
        // Such a target is skipped with a warning (also in a dry run, so the plan matches).
        let existing = if is_md && file.append {
            match read_utf8_for_edit(vault, &norm) {
                Ok(existing) => existing,
                Err(error) => {
                    warnings.push(error.message);
                    counts.skipped += 1;
                    continue;
                }
            }
        } else {
            None
        };
        if counts.sample_paths.len() < MAX_SAMPLE_PATHS {
            counts.sample_paths.push(norm.clone());
        }

        let written = if dry_run {
            true
        } else if is_md {
            let text = if file.append {
                let existing = existing.unwrap_or_default();
                let merged = append_imported(existing.as_bytes(), &file.data);
                String::from_utf8_lossy(&merged).into_owned()
            } else {
                String::from_utf8_lossy(&file.data).into_owned()
            };
            let ok = vault.write_text(&norm, &text, ChangeSource::User);
            if ok {
                index.update(&norm, &text);
            } else {
                warnings.push(format!("Cannot write {norm}"));
            }
            ok
        } else {
            let ok = vault.write_binary(&norm, &file.data, ChangeSource::User);
            if !ok {
                warnings.push(format!("Cannot write asset {norm}"));
            }
            ok
        };

        if !written {
            counts.skipped += 1;
        } else if is_md {
            counts.imported_pages += 1;
        } else {
            counts.imported_assets += 1;
        }
    }
    counts
}

// ---- Single-Page Export (`io.exportPage`) -------------------------------------------------------

pub fn export_single_page(
    vault: &mut Vault,
    params: &IoExportPageParams,
    now_local: DateTime,
) -> Result<IoExportPageResult, RpcError> {
    let norm = paths::normalize(params.page_id.trim());
    if norm.is_empty() {
        return Err(RpcError::invalid_params("pageId is required"));
    }
    let content = vault
        .read_text(&norm)
        .ok_or_else(|| RpcError::not_found(format!("Page not found: {norm}")))?;
    let stem = path_stem(&norm);

    let format = params.format.trim().to_ascii_lowercase();
    if format == "markdown" || format == "md" {
        let bytes = content.into_bytes();
        return Ok(IoExportPageResult {
            format: "markdown".to_string(),
            file_name: format!("{stem}.md"),
            mime_type: "text/markdown; charset=utf-8".to_string(),
            size_bytes: bytes.len(),
            content_base64: encode_base64(&bytes),
            protected: false,
            warnings: Vec::new(),
        });
    }

    let pdf_renderer = PaperPdfRenderer::shared(PaperPdfOptions {
        margin_mm: params.margin_mm,
        include_toc: params.include_toc.unwrap_or(false),
        page_numbers: params.page_numbers.unwrap_or(true),
    });
    let registry = exporters_with_paper(Some(pdf_renderer));
    let exporter_id = match format.as_str() {
        "pdf" => "pdf",
        "html" | "html-single" => "html-single",
        "docx" => "docx",
        "pandoc" => "pandoc",
        "json" => "json",
        other => other,
    };
    let exporter = registry
        .by_id(exporter_id)
        .ok_or_else(|| RpcError::invalid_params(format!("Unsupported export format: {format}")))?;

    let mut files = vec![FileEntry::new(norm.clone(), content.into_bytes())];
    // Include vault attachments referenced by the page so images embed cleanly.
    for f in vault.files() {
        let lower = f.path.to_ascii_lowercase();
        if !lower.ends_with(".md")
            && !f.path.starts_with('.')
            && let Some(bytes) = vault.read_binary(&f.path)
            && bytes.len() <= 8 * 1024 * 1024
        {
            files.push(FileEntry::new(f.path, bytes));
        }
    }

    let input = ExportInput {
        files,
        config: vault.config().clone(),
        vault_name: vault_display_name(vault),
        now: Some(now_local),
        paper_size: params
            .paper_size
            .as_deref()
            .unwrap_or("a4")
            .to_ascii_lowercase(),
        ..ExportInput::default()
    };
    let prepared = prepare_export_input(exporter_id, &input);
    let mut exported = run_export(exporter, &prepared);
    let primary = exported
        .files
        .drain(..)
        .next()
        .ok_or_else(|| RpcError::internal("Exporter produced no output file"))?;

    let mut out_bytes = primary.data;
    let mut protected = false;

    if exporter_id == "html-single"
        && let Some(password) = params.password.as_deref().filter(|p| !p.is_empty())
    {
        let mut texts = lock_texts();
        if let Some(hint) = params
            .password_hint
            .as_deref()
            .map(str::trim)
            .filter(|h| !h.is_empty())
        {
            texts.prompt = format!("{} ({hint})", texts.prompt);
        }
        let protection = SiteProtection {
            password: password.to_owned(),
            salt: Vec::new(),
            iterations: PROTECT_ITERATIONS,
            random: None,
        };
        let sealed = protect_site(
            &[FileEntry::new("index.html", out_bytes)],
            &protection,
            &texts,
        );
        if !sealed.error_code.is_empty() {
            return Err(RpcError::internal(format!(
                "Failed to password-protect HTML: {}",
                sealed.error_code
            )));
        }
        out_bytes = sealed
            .files
            .into_iter()
            .find(|f| f.path == "index.html")
            .map(|f| f.data)
            .ok_or_else(|| RpcError::internal("Missing protected index.html output"))?;
        protected = true;
    }

    Ok(IoExportPageResult {
        format: exporter_id.to_string(),
        file_name: if primary.name.is_empty() {
            format!("{stem}{}", exporter.file_extension())
        } else {
            primary.name
        },
        mime_type: if primary.mime.is_empty() {
            "application/octet-stream".to_string()
        } else {
            primary.mime
        },
        size_bytes: out_bytes.len(),
        content_base64: encode_base64(&out_bytes),
        protected,
        warnings: exported.warnings,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_vault::{MemFs, SystemClock, VaultFs};

    use super::*;

    fn open_vault() -> (Vault, VaultIndex, MemFs) {
        let mem = MemFs::new();
        let fs: Arc<dyn VaultFs> = Arc::new(mem.clone());
        let mut vault = Vault::new("/vault", "", fs, Arc::new(SystemClock));
        vault.open().expect("open vault");
        let index = VaultIndex::new(dialect_config(vault.config()));
        (vault, index, mem)
    }

    fn files(paths: &[&str]) -> Vec<ImportedFile> {
        paths
            .iter()
            .map(|p| ImportedFile::new(p, format!("# {p}\n- ąćęłńóśźż\n").into_bytes()))
            .collect()
    }

    #[test]
    fn import_memory_files_empty_and_failed_paths_are_skipped_once() {
        let (mut vault, mut index, mem) = open_vault();
        assert!(mem.write_file("/vault/Zablokowane", b"plik", None));
        let batch = files(&[
            "",
            "/",
            "./",
            "Dobre/Zażółć gęślą jaźń.md",
            "Dobre/zdjęcie-ąćęłńóśźż.png",
            "Zablokowane/x.md",
            "Zablokowane/obraz.png",
        ]);
        let mut warnings = Vec::new();

        let counts = write_imported_files(&mut vault, &mut index, &batch, false, &mut warnings);

        assert_eq!(counts.imported_pages, 1, "{counts:?}");
        assert_eq!(counts.imported_assets, 1, "{counts:?}");
        assert_eq!(counts.skipped, 5, "{counts:?}");
        assert_eq!(
            counts.imported_pages + counts.imported_assets + counts.skipped,
            batch.len()
        );
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            vault
                .read_text("Dobre/Zażółć gęślą jaźń.md")
                .is_some_and(|t| t.contains("ąćęłńóśźż"))
        );
    }

    #[test]
    fn import_memory_files_dry_run_counts_the_plan_and_writes_nothing() {
        let (mut vault, mut index, mem) = open_vault();
        assert!(mem.write_file("/vault/Zablokowane", b"plik", None));
        let batch = files(&["", "Zablokowane/x.md", "Nowe/Łódź.md", "Nowe/a.png"]);
        let mut warnings = Vec::new();

        let counts = write_imported_files(&mut vault, &mut index, &batch, true, &mut warnings);

        assert_eq!(
            (
                counts.imported_pages,
                counts.imported_assets,
                counts.skipped
            ),
            (2, 1, 1),
            "{counts:?}"
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(mem.metadata("/vault/Nowe").is_none());
    }

    #[test]
    fn import_memory_files_empty_batch_counts_nothing() {
        let (mut vault, mut index, _mem) = open_vault();
        let mut warnings = Vec::new();
        assert_eq!(
            write_imported_files(&mut vault, &mut index, &[], false, &mut warnings),
            ImportCounts::default()
        );
    }
}
