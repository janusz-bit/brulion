//! Import from other apps (`commands_import.cpp`, docs/CLI.md "Commands", docs/IMPORT.md):
//! `import <path>` — a file, a folder or a ZIP — through `brulion-io`'s importers (and
//! `brulion-cloudimport` for Todoist, Airtable and CSV attachment downloads when an HTTP driver
//! is provided), plus `import formats`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_shell::{filter_plugin_imported_files, parse_plugin_format_id};
use brulion_cloudimport::{
    AirtableBase, AirtableDownload, CloudHost, Download, TodoistDownload, UrlFilesDownload,
};
use brulion_crypto::{Base64Mode, decode_base64, encode_base64};
use brulion_extensions::Host;
use brulion_extensions::notebookhost::NotebookHost;
use brulion_io::csvimport::{
    CsvColumnOptions, CsvFlavor, CsvImportMode, CsvImportOptions, analyze_csv,
    csv_column_type_from_name, csv_column_type_name,
};
use brulion_io::files::{FileEntry, InputFile};
use brulion_io::importer::{
    ImportOptions, ImportedFile, append_imported, prepare_import_files, run_import,
};
use brulion_io::importers::builtin_registry;
use brulion_io::zip::ZipReadOptions;
use brulion_markdown::{find_frontmatter, journal_date_from_path};
use brulion_notebook::periodicnotes::{EncryptedPeriod, encrypted_periodic_at};
use brulion_notebook::{EncryptedDay, EncryptedDays, dialect_config, encrypted_page_at};
use brulion_periodic::Period;
use brulion_qt::{ends_with_ignoring_case, from_utf8};
use brulion_qtjson::{Object, Value};
use brulion_sync::Task;
use brulion_sync::http::{HostTransport, HttpTransport};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::ChangeSource;
use brulion_wasm_plugins::{
    ExporterSeamInput, ImporterSeamInput, MAX_IPC_BYTES, SeamInputFile, WasmEngine, WasmLimits,
    WasmPlugin, sanitize_export_filename, validate_exporter_output, validate_importer_output,
    variant_to_json,
};
use serde_json::{Value as JsonValue, json};

use crate::commands::common::{extension_host_options, int};
use crate::commands::wasm::{CliProfileQuery, resolve_cli_profile};
use crate::context::Call;
use crate::notes::trimmed;
use crate::types::{
    CommandResult, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_PARSE, EXIT_REFUSED,
    EXIT_UNAVAILABLE, EXIT_USAGE,
};

/// What one import reads from disk at most (as the app's file gatherer).
const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_TOTAL_BYTES: i64 = 1536 * 1024 * 1024;
const MAX_FILES: usize = 200_000;
/// Files listed in the result.
const LISTED_FILES: usize = 200;
/// ZIP archives larger than this are unpacked from the disk (as the app's file gatherer does).
const DISK_ARCHIVE_BYTES: u64 = 16 * 1024 * 1024;

static STAGING_SEQ: AtomicU64 = AtomicU64::new(0);

fn is_zip_archive_name(name: &str) -> bool {
    ends_with_ignoring_case(name, ".zip")
        || ends_with_ignoring_case(name, ".bear2bk")
        || ends_with_ignoring_case(name, ".textpack")
}

/// Temporary folder for large staged archive entries, removed on drop.
struct StagingDir(PathBuf);

impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder for the large attachments an input's archives hold (removed with it); `None` (all in
/// memory) when the cache cannot take one.
fn staging_folder(cache_dir: &str) -> Option<StagingDir> {
    if cache_dir.is_empty() || std::fs::create_dir_all(cache_dir).is_err() {
        return None;
    }
    let seq = STAGING_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = Path::new(cache_dir).join(format!("import-{}-{seq}", std::process::id()));
    std::fs::create_dir(&dir).ok()?;
    Some(StagingDir(dir))
}

/// Collect regular files under `dir` (recursively, skipping symlinks) in sorted relative order.
fn walk_files(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    children.sort();
    for path in children {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk_files(root, &path, out);
        } else if meta.is_file()
            && let Ok(rel) = path.strip_prefix(root)
        {
            let rel_posix = rel.to_string_lossy().replace('\\', "/");
            out.push((path, rel_posix));
        }
    }
}

/// The files of a path: the file itself, or a folder's files (its name kept as the top folder).
fn read_input(call: &mut Call<'_>, raw_path: &str) -> Option<Vec<InputFile>> {
    let path = Path::new(raw_path);
    let Ok(meta) = std::fs::metadata(path) else {
        call.set_error(
            EXIT_NOT_FOUND,
            "not_found",
            &tr!("brulion::cli", "No such file or folder: %1", raw_path),
            Object::new(),
        );
        return None;
    };
    let abs = call.ctx.absolute_file_path(raw_path);
    let abs_path = PathBuf::from(&abs);
    let top_name = abs_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| raw_path.to_owned());
    let mut out: Vec<InputFile> = Vec::new();
    let mut total: i64 = 0;

    let mut add = |file: &Path, name: String| -> bool {
        let Ok(file_meta) = std::fs::metadata(file) else {
            call.warn(
                "unreadable",
                &tr!("brulion::cli", "“%1” cannot be read.", name),
                Object::new(),
            );
            return true;
        };
        let size = file_meta.len();
        if size > MAX_FILE_BYTES {
            call.warn(
                "file_too_large",
                &tr!(
                    "brulion::cli",
                    "“%1” is larger than 1 GB and was skipped.",
                    name
                ),
                Object::new(),
            );
            return true;
        }
        let size_i64 = i64::try_from(size).unwrap_or(i64::MAX);
        if total.saturating_add(size_i64) > MAX_TOTAL_BYTES || out.len() >= MAX_FILES {
            call.warn(
                "input_too_large",
                &tr!(
                    "brulion::cli",
                    "The input is larger than Brulion imports at once; the rest was left out."
                ),
                Object::new(),
            );
            return false;
        }
        if size > DISK_ARCHIVE_BYTES && is_zip_archive_name(&name) {
            if File::open(file).is_err() {
                call.warn(
                    "unreadable",
                    &tr!("brulion::cli", "“%1” cannot be read.", name),
                    Object::new(),
                );
                return true;
            }
            let file_str = file.to_string_lossy().replace('\\', "/");
            out.push(InputFile::on_disk_file(name, file_str, size_i64));
        } else {
            let Ok(bytes) = std::fs::read(file) else {
                call.warn(
                    "unreadable",
                    &tr!("brulion::cli", "“%1” cannot be read.", name),
                    Object::new(),
                );
                return true;
            };
            out.push(InputFile::new(name, bytes));
        }
        if let Some(last) = out.last() {
            total = total.saturating_add(last.size());
        }
        true
    };

    if meta.is_dir() {
        let mut found = Vec::new();
        walk_files(&abs_path, &abs_path, &mut found);
        for (file, rel) in found {
            if !add(&file, format!("{top_name}/{rel}")) {
                break;
            }
        }
    } else {
        add(&abs_path, top_name);
    }
    Some(out)
}

/// `"Rok=text; Cena=number:Cena brutto; Uwagi=skip"` -> the columns' choices.
fn parse_column_options(spec: &str) -> (HashMap<String, CsvColumnOptions>, Vec<String>) {
    let mut out = HashMap::new();
    let mut warnings = Vec::new();
    for raw in spec.split(';').filter(|part| !part.is_empty()) {
        let item = trimmed(raw);
        let Some(eq) = item.find('=') else {
            warnings.push(tr!(
                "brulion::cli",
                "“%1” is no column=type[:property]; it was ignored.",
                item
            ));
            continue;
        };
        if eq == 0 {
            warnings.push(tr!(
                "brulion::cli",
                "“%1” is no column=type[:property]; it was ignored.",
                item
            ));
            continue;
        }
        let name = trimmed(&item[..eq]).to_owned();
        let rest = &item[eq + 1..];
        let (type_part, prop_part) = match rest.find(':') {
            Some(colon) => (&rest[..colon], Some(&rest[colon + 1..])),
            None => (rest, None),
        };
        let type_name = trimmed(type_part);
        let mut opt = CsvColumnOptions::default();
        let lookup = if type_name.is_empty() {
            "auto"
        } else {
            type_name
        };
        if let Some(kind) = csv_column_type_from_name(lookup) {
            opt.kind = kind;
        } else {
            warnings.push(tr!(
                "brulion::cli",
                "“%1” is no column type; types: %2.",
                type_name,
                "auto, text, number, date, datetime, checkbox, list, tags, links, attachments, skip"
            ));
        }
        if let Some(prop) = prop_part {
            opt.property = trimmed(prop).to_owned();
        }
        out.insert(name, opt);
    }
    (out, warnings)
}

fn csv_options(call: &mut Call<'_>) -> CsvImportOptions {
    let mut o = CsvImportOptions {
        mode: if call.str("csvMode") == "table" {
            CsvImportMode::Table
        } else {
            CsvImportMode::Pages
        },
        encoding: call.str("encoding"),
        title_column: call.str("titleColumn"),
        title_template: call.str("titleTemplate"),
        folder_template: call.str("folderTemplate"),
        body_column: call.str("bodyColumn"),
        list_separator: call.str("listSeparator"),
        base: !call.flag("noBase"),
        ..CsvImportOptions::default()
    };
    let separator = call.str("separator");
    if separator == "tab" || separator == "\\t" {
        o.separator = Some('\t');
    } else {
        let mut chars = separator.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            o.separator = Some(ch);
        }
    }
    match call.str("header").as_str() {
        "yes" => o.header = Some(true),
        "no" => o.header = Some(false),
        _ => {}
    }
    let (columns, warnings) = parse_column_options(&call.str("columns"));
    for warning in warnings {
        call.warn("bad_column", &warning, Object::new());
    }
    o.columns = columns;
    o
}

/// Queued timer tasks for cloud downloads.
type TaskQueue = Rc<RefCell<VecDeque<Task>>>;

/// Builds a [`CloudHost`] and its task queue from the context's HTTP driver, or records
/// `download_network` (exit 5) when no HTTP driver is installed.
fn cloud_host(call: &mut Call<'_>) -> Option<(CloudHost, TaskQueue)> {
    let Some(http) = call.ctx.http_client() else {
        call.set_error(
            EXIT_UNAVAILABLE,
            "download_network",
            &tr!(
                "brulion::cli",
                "No network transport is available in this build of brulion-cli"
            ),
            Object::new(),
        );
        return None;
    };
    let transport: Rc<dyn HttpTransport> = Rc::new(HostTransport::new(http));
    let queue: TaskQueue = Rc::new(RefCell::new(VecDeque::new()));
    let q = Rc::clone(&queue);
    let host = CloudHost {
        transport,
        post_after: Rc::new(move |_delay_ms, task| {
            q.borrow_mut().push_back(task);
        }),
        now_ms: Rc::new(|| jiff::Timestamp::now().as_millisecond()),
    };
    Some((host, queue))
}

/// Drives queued timer tasks and the HTTP driver until `done` is true or nothing remains.
fn drain_until(call: &Call<'_>, queue: &RefCell<VecDeque<Task>>, done: &Cell<bool>) {
    while !done.get() {
        let mut progressed = false;
        loop {
            let next = queue.borrow_mut().pop_front();
            let Some(task) = next else {
                break;
            };
            progressed = true;
            task();
            if done.get() {
                return;
            }
        }
        if call.ctx.step_http() {
            progressed = true;
        }
        if !progressed {
            break;
        }
    }
}

/// Run a cloud download to completion; returns its files or `None` with `call.error` set.
fn wait_for(
    call: &mut Call<'_>,
    queue: &RefCell<VecDeque<Task>>,
    download: &Download,
    start: impl FnOnce(),
) -> Option<Vec<FileEntry>> {
    let done = Rc::new(Cell::new(false));
    let files = Rc::new(RefCell::new(None::<Vec<FileEntry>>));
    let warnings = Rc::new(RefCell::new(Vec::<String>::new()));
    let failure = Rc::new(RefCell::new(None::<(String, String)>));

    {
        let done = Rc::clone(&done);
        let files = Rc::clone(&files);
        let warnings = Rc::clone(&warnings);
        download.on_finished(move |result, warns| {
            *files.borrow_mut() = Some(result.to_vec());
            warnings.borrow_mut().extend(warns.iter().cloned());
            done.set(true);
        });
    }
    {
        let done = Rc::clone(&done);
        let failure = Rc::clone(&failure);
        download.on_failed(move |code, message| {
            *failure.borrow_mut() = Some((code.to_owned(), message.to_owned()));
            done.set(true);
        });
    }

    start();
    drain_until(call, queue, &done);

    for warning in warnings.borrow().iter() {
        call.warn("download", warning, Object::new());
    }
    if let Some((code, message)) = failure.borrow_mut().take() {
        let exit = if code == "network" {
            EXIT_UNAVAILABLE
        } else {
            EXIT_CONFLICT
        };
        call.set_error(
            exit,
            &format!("download_{}", code.replace('-', "_")),
            &message,
            Object::new(),
        );
        return None;
    }
    let result = files.borrow_mut().take();
    if result.is_none() && call.error.is_none() {
        call.set_error(
            EXIT_UNAVAILABLE,
            "download_network",
            &tr!(
                "brulion::cli",
                "The download did not finish (no answer from the network)"
            ),
            Object::new(),
        );
    }
    result
}

fn read_token(call: &mut Call<'_>) -> String {
    let file = call.str("tokenFile");
    let token = if file == "-" {
        call.ctx.read_stdin()
    } else if !file.is_empty() {
        match File::open(&file) {
            Ok(f) => {
                let mut buf = Vec::new();
                let _ = f.take(4096).read_to_end(&mut buf);
                from_utf8(&buf)
            }
            Err(_) => {
                call.set_error(
                    EXIT_NOT_FOUND,
                    "not_found",
                    &tr!("brulion::cli", "The token file cannot be read: %1", file),
                    Object::new(),
                );
                String::new()
            }
        }
    } else {
        call.ctx.env("BRULION_IMPORT_TOKEN").unwrap_or_default()
    };
    trimmed(&token).to_owned()
}

/// Todoist or Airtable through their APIs.
fn download_service(call: &mut Call<'_>, format: &str) -> Option<Vec<InputFile>> {
    let token = read_token(call);
    if call.error.is_some() {
        return None;
    }
    if token.is_empty() {
        call.set_error(
            EXIT_USAGE,
            "token_required",
            &tr!(
                "brulion::cli",
                "Give the token with --token-file FILE (or - for standard input) or BRULION_IMPORT_TOKEN."
            ),
            Object::new(),
        );
        return None;
    }
    let (host, queue) = cloud_host(call)?;
    if format == "todoist" {
        let download = TodoistDownload::new(host);
        return wait_for(call, &queue, &download, || download.start(&token));
    }
    let download = AirtableDownload::new(host);
    let mut base = call.str("base");
    let mut base_name = base.clone();
    if !base.starts_with("app") {
        let done = Rc::new(Cell::new(false));
        let bases: Rc<RefCell<Vec<AirtableBase>>> = Rc::new(RefCell::new(Vec::new()));
        let failure: Rc<RefCell<Option<(String, String)>>> = Rc::new(RefCell::new(None));
        {
            let done = Rc::clone(&done);
            let bases = Rc::clone(&bases);
            download.on_bases_listed(move |listed| {
                *bases.borrow_mut() = listed.to_vec();
                done.set(true);
            });
        }
        {
            let done = Rc::clone(&done);
            let failure = Rc::clone(&failure);
            download.on_failed(move |code, message| {
                *failure.borrow_mut() = Some((code.to_owned(), message.to_owned()));
                done.set(true);
            });
        }
        download.list_bases(&token);
        drain_until(call, &queue, &done);
        if let Some((code, message)) = failure.borrow_mut().take() {
            call.set_error(
                EXIT_CONFLICT,
                &format!("download_{}", code.replace('-', "_")),
                &message,
                Object::new(),
            );
            return None;
        }
        let listed = bases.borrow();
        let mut names = Vec::new();
        for b in listed.iter() {
            names.push(b.name.clone());
            let matched = if base.is_empty() {
                listed.len() == 1
            } else {
                to_lower(&b.name) == to_lower(&base)
            };
            if matched {
                base = b.id.clone();
                base_name = b.name.clone();
            }
        }
        if !base.starts_with("app") {
            let mut details = Object::new();
            details.insert(
                "bases",
                Value::Array(names.iter().map(|n| Value::from(n.as_str())).collect()),
            );
            call.set_error(
                EXIT_NOT_FOUND,
                "base_not_found",
                &tr!(
                    "brulion::cli",
                    "Choose the base with --base (its name or id): %1",
                    names.join(", ")
                ),
                details,
            );
            return None;
        }
    }
    let ids: Vec<String> = call
        .str("tables")
        .split(',')
        .filter(|part| !part.is_empty())
        .map(|part| trimmed(part).to_owned())
        .collect();
    wait_for(call, &queue, &download, || {
        download.start(&token, &base, &base_name, &ids);
    })
}

/// `import`.
pub(super) fn import_command(call: &mut Call<'_>) -> CommandResult {
    let registry = builtin_registry();
    let path = call.str("path");
    let format = call.str("from");
    if let Some((plugin_id, seam_key)) = parse_plugin_format_id(&format) {
        return import_via_plugin_seam(call, &format, plugin_id, seam_key, &path);
    }
    if !format.is_empty() && registry.by_id(&format).is_none() {
        return call.fail(
            EXIT_USAGE,
            "bad_format",
            &tr!(
                "brulion::cli",
                "No importer “%1” (brulion-cli import formats lists them).",
                format
            ),
            Object::new(),
        );
    }
    let via_token =
        call.has("tokenFile") || (path.is_empty() && (format == "todoist" || format == "airtable"));
    let mut input = if via_token {
        if format != "todoist" && format != "airtable" {
            return call.fail(
                EXIT_USAGE,
                "bad_format",
                &tr!(
                    "brulion::cli",
                    "A token downloads from Todoist or Airtable: --from todoist or airtable."
                ),
                Object::new(),
            );
        }
        let Some(files) = download_service(call, &format) else {
            return call.failed();
        };
        files
    } else {
        if path.is_empty() {
            return call.fail(
                EXIT_USAGE,
                "path_required",
                &tr!("brulion::cli", "Give the file, folder or ZIP to import."),
                Object::new(),
            );
        }
        let Some(files) = read_input(call, &path) else {
            return call.failed();
        };
        files
    };
    if input.is_empty() {
        return call.fail(
            EXIT_NOT_FOUND,
            "nothing_to_import",
            &tr!("brulion::cli", "Nothing was read from “%1”.", path),
            Object::new(),
        );
    }
    // Prepared once (archives unpacked, large attachments into the staging folder).
    let staging = staging_folder(&call.ctx.app_cache_dir());
    {
        let mut limits = ZipReadOptions::default();
        if let Some(dir) = &staging {
            limits.staging_folder = dir.0.to_string_lossy().replace('\\', "/");
        }
        let mut warnings = Vec::new();
        input = prepare_import_files(&input, &mut warnings, &limits);
        for warning in warnings {
            call.warn("import", &warning, Object::new());
        }
    }
    let importer = if format.is_empty() {
        registry.detect_importer(&input, true)
    } else {
        registry.by_id(&format)
    };
    let Some(importer) = importer else {
        return call.fail(
            EXIT_PARSE,
            "not_recognised",
            &tr!(
                "brulion::cli",
                "Brulion does not recognise these files; choose the app with --from (brulion-cli import formats)."
            ),
            Object::new(),
        );
    };
    let importer_id = importer.id().to_owned();
    let importer_name = importer.name();
    let mut options = ImportOptions {
        csv: csv_options(call),
        now: Some(call.ctx.now().datetime),
        input_prepared: true,
        ..ImportOptions::default()
    };
    if call.flag("downloadAttachments") && (importer_id == "csv" || importer_id == "airtable") {
        let flavor = if importer_id == "airtable" {
            CsvFlavor::Airtable
        } else {
            CsvFlavor::Generic
        };
        let analysis = analyze_csv(&input, &options.csv, flavor, &options.time_zone);
        let mut wanted = Vec::new();
        for f in &analysis.files {
            for r in &f.attachments {
                wanted.push((r.url.clone(), r.name.clone()));
            }
        }
        if !wanted.is_empty() && !call.dry_run() {
            let Some((host, queue)) = cloud_host(call) else {
                return call.failed();
            };
            let download = UrlFilesDownload::new(host);
            let Some(files) = wait_for(call, &queue, &download, || download.start(&wanted)) else {
                return call.failed();
            };
            let mut prep_warnings = Vec::new();
            let prepared =
                prepare_import_files(&files, &mut prep_warnings, &ZipReadOptions::default());
            for warning in prep_warnings {
                call.warn("import", &warning, Object::new());
            }
            input.extend(prepared);
        }
    }
    if call.nb().is_none() {
        return call.failed();
    }
    let mut folder = if call.has("folder") {
        call.str("folder")
    } else {
        format!("Import/{}", paths::sanitize_file_name(&importer_name))
    };
    if folder == "." {
        folder.clear();
    }
    if !folder.is_empty() {
        let Some(clean) = call.vault_path(&folder) else {
            return call.failed();
        };
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        // A folder the import makes is named as `folder create` names it (docs/SYNTAX.md §1).
        folder = brulion_notebook::pages::destination_folder(nb.vault(), &clean);
    }
    let (config, existing) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let vault = nb.vault();
        let existing: HashSet<String> = vault
            .files()
            .into_iter()
            .map(|f| to_lower(&paths::normalize(&f.path)))
            .chain(
                vault
                    .folders()
                    .into_iter()
                    .map(|f| to_lower(&paths::normalize(&f.path))),
            )
            .collect();
        (vault.config().clone(), existing)
    };
    options.target_folder = folder.clone();
    options.config = config.clone();
    options.exists = Some(Rc::new(move |p: &str| {
        existing.contains(&to_lower(&paths::normalize(p)))
    }));

    // The plan (and the CSV mapping, for a look before writing).
    let plan = run_import(importer, &input, &options);
    for warning in &plan.warnings {
        call.warn("import", warning, Object::new());
    }
    let mut result = Object::new();
    result.insert("importer", importer_id.as_str());
    result.insert("name", importer_name.as_str());
    result.insert("folder", folder.as_str());
    if importer_id == "csv" || importer_id == "airtable" {
        let flavor = if importer_id == "airtable" {
            CsvFlavor::Airtable
        } else {
            CsvFlavor::Generic
        };
        let analysis = analyze_csv(&input, &options.csv, flavor, &options.time_zone);
        let mut files_json = Vec::new();
        for f in &analysis.files {
            let mut columns = Vec::new();
            for c in &f.columns {
                let mut col = Object::new();
                col.insert("name", c.name.as_str());
                col.insert("property", c.property.as_str());
                col.insert("type", csv_column_type_name(c.kind));
                col.insert("inferred", csv_column_type_name(c.inferred));
                col.insert("filled", c.filled);
                columns.push(Value::Object(col));
            }
            let sep = if f.separator == '\t' {
                "tab".to_owned()
            } else {
                f.separator.to_string()
            };
            let mut file_obj = Object::new();
            file_obj.insert("file", f.path.as_str());
            file_obj.insert("encoding", f.encoding.as_str());
            file_obj.insert("separator", sep);
            file_obj.insert("header", f.header);
            file_obj.insert("rows", f.row_count);
            file_obj.insert("titleColumn", f.title_column.as_str());
            file_obj.insert("bodyColumn", f.body_column.as_str());
            file_obj.insert("columns", columns);
            file_obj.insert("attachments", int(f.attachments.len()));
            file_obj.insert("samplePage", f.sample_page.as_str());
            files_json.push(Value::Object(file_obj));
        }
        result.insert("csv", files_json);
    }

    let mut pages = 0_i64;
    let mut journals = 0_i64;
    let mut attachments = 0_i64;
    let mut appended = 0_i64;
    let mut renamed = 0_i64;
    let mut written = 0_i64;
    let mut listed: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();
    let dialect = dialect_config(&config);
    let dry_run = call.dry_run();
    if !dry_run && !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    // Days, weeks and months whose page is encrypted: nothing plain goes beside it, and there is
    // no key to it here.
    enum EncryptedTarget {
        Day(EncryptedDay),
        Period(EncryptedPeriod),
        Page(String),
    }
    impl EncryptedTarget {
        fn path(&self) -> &str {
            match self {
                Self::Day(day) => &day.path,
                Self::Period(period) => &period.path,
                Self::Page(path) => path,
            }
        }
    }
    let mut encrypted: Vec<(String, EncryptedTarget)> = Vec::new();
    let mut encrypted_days = EncryptedDays::new(vault);
    for f in &plan.files {
        if let Some(day) = encrypted_days.at(vault, &f.path) {
            encrypted.push((f.path.clone(), EncryptedTarget::Day(day)));
            continue;
        }
        if let Some(period) = encrypted_periodic_at(vault, &f.path) {
            encrypted.push((f.path.clone(), EncryptedTarget::Period(period)));
            continue;
        }
        if let Some(enc_page) = encrypted_page_at(vault, &f.path) {
            encrypted.push((f.path.clone(), EncryptedTarget::Page(enc_page)));
            continue;
        }
        let journal = f.append || journal_date_from_path(&f.path, &dialect).is_some();
        let page = paths::is_markdown(&f.path);
        let mut used = f.path.clone();
        if !dry_run {
            if f.append && vault.exists(&f.path) {
                let Some(existing_bytes) = vault.read_binary(&f.path) else {
                    let mut err = Object::new();
                    err.insert("path", f.path.as_str());
                    err.insert("message", vault.error_string());
                    failed.push(Value::Object(err));
                    continue;
                };
                let mut addition = from_utf8(&f.data);
                if let Some(fm) = find_frontmatter(&addition) {
                    addition = addition[fm.body_start..].to_owned();
                }
                let addition = trimmed(&addition);
                let current = from_utf8(&existing_bytes);
                if !addition.is_empty() && !current.contains(addition) {
                    let section = format!("## Import ({importer_name})\n\n{addition}\n");
                    let merged = append_imported(&existing_bytes, section.as_bytes());
                    if !vault.write_binary(&f.path, &merged, ChangeSource::Import) {
                        let mut err = Object::new();
                        err.insert("path", f.path.as_str());
                        err.insert("message", vault.error_string());
                        failed.push(Value::Object(err));
                        continue;
                    }
                }
                appended += 1;
            } else {
                used = if f.file.is_empty() {
                    vault.create_binary(&f.path, &f.data, ChangeSource::Import)
                } else {
                    vault.create_binary_from(&f.path, &f.file, ChangeSource::Import)
                };
                if used.is_empty() {
                    let mut err = Object::new();
                    err.insert("path", f.path.as_str());
                    err.insert("message", vault.error_string());
                    failed.push(Value::Object(err));
                    continue;
                }
                if to_lower(&used) != to_lower(&f.path) {
                    renamed += 1;
                }
            }
        }
        written += 1;
        if journal {
            journals += 1;
        } else if page {
            pages += 1;
        } else {
            attachments += 1;
        }
        if listed.len() < LISTED_FILES {
            let mut item = Object::new();
            item.insert("path", used.as_str());
            item.insert(
                "kind",
                if journal {
                    "journal"
                } else if page {
                    "page"
                } else {
                    "attachment"
                },
            );
            item.insert("size", f.size());
            listed.push(Value::Object(item));
        }
    }
    result.insert("skipped", int(encrypted.len()));
    for (path, target) in encrypted {
        let mut details = Object::new();
        details.insert("path", target.path());
        let message = match &target {
            EncryptedTarget::Day(day) => tr!(
                "brulion::cli",
                "%1 was not imported: the page of that day is encrypted (%2)",
                path,
                day.path
            ),
            EncryptedTarget::Period(period) => match period.period {
                Period::Week => tr!(
                    "brulion::cli",
                    "%1 was not imported: the page of that week is encrypted (%2)",
                    path,
                    period.path
                ),
                Period::Month => tr!(
                    "brulion::cli",
                    "%1 was not imported: the page of that month is encrypted (%2)",
                    path,
                    period.path
                ),
            },
            EncryptedTarget::Page(enc) => tr!(
                "brulion::cli",
                "%1 was not imported: that page is encrypted (%2)",
                path,
                enc
            ),
        };
        call.warn("note_encrypted", &message, details);
    }
    result.insert("pages", pages);
    result.insert("journals", journals);
    result.insert("appended", appended);
    result.insert("attachments", attachments);
    result.insert("renamed", renamed);
    result.insert("written", if dry_run { 0 } else { written });
    result.insert("files", listed);
    result.insert("total", int(plan.files.len()));
    let failed_count = failed.len();
    result.insert("failed", failed);
    if dry_run {
        result.insert("dryRun", true);
    }
    let target_label = if folder.is_empty() { "." } else { &folder };
    let text = if dry_run {
        tr!(
            "brulion::cli",
            "%1: would write %2 page(s), %3 daily note(s), %4 attachment(s) into %5",
            importer_name,
            pages,
            journals,
            attachments,
            target_label
        )
    } else {
        tr!(
            "brulion::cli",
            "%1: wrote %2 page(s), %3 daily note(s), %4 attachment(s) into %5",
            importer_name,
            pages,
            journals,
            attachments,
            target_label
        )
    };
    if failed_count > 0 {
        let message = tr!("brulion::cli", "%n file(s) could not be written.")
            .replace("%n", &failed_count.to_string());
        return call.fail(EXIT_INTERNAL, "write_failed", &message, result);
    }
    call.ok(result, &text)
}

/// Resolves an approved + enabled plugin providing `seam_kind` (`"importer"` or `"exporter"`)
/// matching `(plugin_id, seam_key)`.
fn resolve_cli_seam_plugin(
    call: &mut Call<'_>,
    plugin_id: &str,
    seam_kind: &str,
    seam_key: &str,
) -> Result<(WasmPlugin, String), Box<CommandResult>> {
    let language = call.ctx.language();
    let restricted_mode = call
        .ctx
        .env("BRULION_RESTRICTED_MODE")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let session_preset = call.ctx.mcp_session_preset.clone();
    let session_toolsets = call.ctx.mcp_session_toolsets.clone();
    let read_only = call.ctx.globals.read_only;

    let nb = match call.nb() {
        Some(nb) => nb,
        None => return Err(Box::new(call.failed())),
    };
    let (profile, discovered) = resolve_cli_profile(
        nb,
        &CliProfileQuery {
            project_id: None,
            thread_id: None,
            preset_id: None,
            session_preset_id: session_preset.as_deref(),
            session_toolsets: &session_toolsets,
            notes_access: true,
            read_only,
            restricted_mode,
            language: &language,
        },
    );

    let matched_disc = discovered
        .into_iter()
        .find(|d| d.record.id == plugin_id || d.short_id == plugin_id);
    let Some(disc) = matched_disc else {
        return Err(Box::new(call.fail(
            EXIT_USAGE,
            "bad_format",
            &tr!(
                "brulion::cli",
                "No plugin `%1` provides %2 seam `%3`",
                plugin_id,
                seam_kind,
                seam_key
            ),
            Object::new(),
        )));
    };
    let canonical_id = disc.record.id.clone();
    let eff = profile
        .effective_plugins
        .iter()
        .find(|p| p.id == canonical_id);
    let is_enabled = eff.is_some_and(|p| p.enabled);
    let is_approved = eff.is_some_and(|p| p.approved);
    if !is_approved {
        return Err(Box::new(call.fail(
            EXIT_REFUSED,
            "plugin_unapproved",
            &tr!(
                "brulion::cli",
                "Plugin `%1` is not approved on this device",
                canonical_id
            ),
            Object::new(),
        )));
    }
    if !is_enabled {
        return Err(Box::new(call.fail(
            EXIT_REFUSED,
            "plugin_disabled",
            &tr!("brulion::cli", "Plugin `%1` is disabled", canonical_id),
            Object::new(),
        )));
    }
    let Some(seam_entry) = profile
        .seams
        .iter()
        .find(|s| s.plugin_id == canonical_id && s.seam == seam_kind && s.key == seam_key)
    else {
        return Err(Box::new(call.fail(
            EXIT_USAGE,
            "bad_format",
            &tr!(
                "brulion::cli",
                "Plugin `%1` does not declare %2 seam `%3`",
                canonical_id,
                seam_kind,
                seam_key
            ),
            Object::new(),
        )));
    };
    let Some(wasm_plugin) = disc.plugin else {
        return Err(Box::new(call.fail(
            EXIT_REFUSED,
            "plugin_unapproved",
            &tr!(
                "brulion::cli",
                "Plugin `%1` is not approved on this device",
                canonical_id
            ),
            Object::new(),
        )));
    };
    let label = if seam_entry.label.trim().is_empty() {
        format!("{} ({})", seam_key, seam_entry.plugin_name)
    } else {
        seam_entry.label.clone()
    };
    Ok((wasm_plugin, label))
}

/// Executes a plugin `importer` seam (`--from plugin:<id>:<key>`) over in-memory bytes,
/// validating every returned path against the vault jail and encrypted-note guards.
fn import_via_plugin_seam(
    call: &mut Call<'_>,
    format_id: &str,
    plugin_id: &str,
    seam_key: &str,
    raw_path: &str,
) -> CommandResult {
    if raw_path.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "path_required",
            &tr!("brulion::cli", "Give the file, folder or ZIP to import."),
            Object::new(),
        );
    }
    let (wasm_plugin, seam_label) =
        match resolve_cli_seam_plugin(call, plugin_id, "importer", seam_key) {
            Ok(pair) => pair,
            Err(res) => return *res,
        };
    let Some(input_files) = read_input(call, raw_path) else {
        return call.failed();
    };
    if input_files.is_empty() {
        return call.fail(
            EXIT_NOT_FOUND,
            "nothing_to_import",
            &tr!("brulion::cli", "Nothing was read from “%1”.", raw_path),
            Object::new(),
        );
    }

    let mut seam_files = Vec::with_capacity(input_files.len());
    let mut total_bytes: usize = 0;
    for f in &input_files {
        let bytes = if f.file.is_empty() {
            f.data.clone()
        } else {
            match std::fs::read(&f.file) {
                Ok(b) => b,
                Err(_) => continue,
            }
        };
        total_bytes = total_bytes.saturating_add(bytes.len());
        if total_bytes > MAX_IPC_BYTES {
            return call.fail(
                EXIT_USAGE,
                "input_too_large",
                &tr!(
                    "brulion::cli",
                    "Plugin importer input exceeds %1 bytes",
                    MAX_IPC_BYTES
                ),
                Object::new(),
            );
        }
        seam_files.push(SeamInputFile {
            path: f.path.clone(),
            content_base64: encode_base64(&bytes),
        });
    }

    let mut folder = if call.has("folder") {
        call.str("folder")
    } else {
        format!("Import/{}", paths::sanitize_file_name(&seam_label))
    };
    if folder == "." {
        folder.clear();
    }
    if !folder.is_empty() {
        let Some(clean) = call.vault_path(&folder) else {
            return call.failed();
        };
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        folder = brulion_notebook::pages::destination_folder(nb.vault(), &clean);
    }

    let seam_input = ImporterSeamInput {
        files: seam_files,
        target_folder: folder.clone(),
        options: json!({}),
    };
    let mut options = extension_host_options(call);
    options.dry_run = true;
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let raw_output = nb.with_shared_parts(|vault, index| {
        let host: Rc<RefCell<dyn Host>> =
            Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
        let engine = WasmEngine::new();
        engine.start(host, WasmLimits::default())?;
        let loaded = engine.load(&wasm_plugin);
        if !loaded.ok() {
            return Err(loaded.error);
        }
        let res = engine.run_seam(
            &wasm_plugin.id,
            "importer",
            seam_key,
            serde_json::to_value(&seam_input).unwrap_or(JsonValue::Null),
            None,
        );
        if !res.ok() {
            return Err(if res.error.is_empty() {
                format!(
                    "Plugin importer `{format_id}` failed ({})",
                    res.status.name()
                )
            } else {
                res.error
            });
        }
        Ok::<_, String>(variant_to_json(&res.value))
    });
    let raw_json = match raw_output {
        Ok(v) => v,
        Err(err) => return call.fail(EXIT_PARSE, "plugin_importer_failed", &err, Object::new()),
    };

    let (decoded, mut seam_warnings) = match validate_importer_output(&raw_json) {
        Ok(pair) => pair,
        Err(err) => return call.fail(EXIT_PARSE, "invalid_importer_output", &err, Object::new()),
    };
    let (safe_files, rejected_jail) = filter_plugin_imported_files(decoded, &mut seam_warnings);
    for w in &seam_warnings {
        call.warn("import", w, Object::new());
    }

    let dry_run = call.dry_run();
    if !dry_run && !call.lock() {
        return call.failed();
    }
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let dialect = dialect_config(vault.config());
    let mut encrypted_days = EncryptedDays::new(vault);
    let mut pages = 0_i64;
    let mut journals = 0_i64;
    let mut attachments = 0_i64;
    let mut appended = 0_i64;
    let mut renamed = 0_i64;
    let mut written = 0_i64;
    let mut skipped_encrypted = 0_i64;
    let mut encrypted_warnings: Vec<(String, String, String)> = Vec::new();
    let mut listed: Vec<Value> = Vec::new();
    let mut failed: Vec<Value> = Vec::new();

    for f in &safe_files {
        if let Some(day) = encrypted_days.at(vault, &f.path) {
            skipped_encrypted += 1;
            encrypted_warnings.push((
                day.path.clone(),
                tr!(
                    "brulion::cli",
                    "%1 was not imported: the page of that day is encrypted (%2)",
                    f.path,
                    day.path
                ),
                "note_encrypted".to_owned(),
            ));
            continue;
        }
        if let Some(period) = encrypted_periodic_at(vault, &f.path) {
            skipped_encrypted += 1;
            encrypted_warnings.push((
                period.path.clone(),
                tr!(
                    "brulion::cli",
                    "%1 was not imported: that periodic page is encrypted (%2)",
                    f.path,
                    period.path
                ),
                "note_encrypted".to_owned(),
            ));
            continue;
        }
        if let Some(enc) = encrypted_page_at(vault, &f.path) {
            skipped_encrypted += 1;
            encrypted_warnings.push((
                enc.clone(),
                tr!(
                    "brulion::cli",
                    "%1 was not imported: that page is encrypted (%2)",
                    f.path,
                    enc
                ),
                "note_encrypted".to_owned(),
            ));
            continue;
        }
        let journal = f.append || journal_date_from_path(&f.path, &dialect).is_some();
        let page = paths::is_markdown(&f.path);
        let mut used = f.path.clone();
        if !dry_run {
            if f.append && vault.exists(&f.path) {
                let Some(existing_bytes) = vault.read_binary(&f.path) else {
                    let mut err = Object::new();
                    err.insert("path", f.path.as_str());
                    err.insert("message", vault.error_string());
                    failed.push(Value::Object(err));
                    continue;
                };
                let mut addition = from_utf8(&f.data);
                if let Some(fm) = find_frontmatter(&addition) {
                    addition = addition[fm.body_start..].to_owned();
                }
                let addition = trimmed(&addition);
                let current = from_utf8(&existing_bytes);
                if !addition.is_empty() && !current.contains(addition) {
                    let section = format!("## Import ({seam_label})\n\n{addition}\n");
                    let merged = append_imported(&existing_bytes, section.as_bytes());
                    if !vault.write_binary(&f.path, &merged, ChangeSource::Import) {
                        let mut err = Object::new();
                        err.insert("path", f.path.as_str());
                        err.insert("message", vault.error_string());
                        failed.push(Value::Object(err));
                        continue;
                    }
                }
                appended += 1;
            } else {
                used = vault.create_binary(&f.path, &f.data, ChangeSource::Import);
                if used.is_empty() {
                    let mut err = Object::new();
                    err.insert("path", f.path.as_str());
                    err.insert("message", vault.error_string());
                    failed.push(Value::Object(err));
                    continue;
                }
                if to_lower(&used) != to_lower(&f.path) {
                    renamed += 1;
                }
            }
        }
        written += 1;
        if journal {
            journals += 1;
        } else if page {
            pages += 1;
        } else {
            attachments += 1;
        }
        if listed.len() < LISTED_FILES {
            let mut item = Object::new();
            item.insert("path", used.as_str());
            item.insert(
                "kind",
                if journal {
                    "journal"
                } else if page {
                    "page"
                } else {
                    "attachment"
                },
            );
            item.insert("size", ImportedFile::size(f));
            listed.push(Value::Object(item));
        }
    }

    for (enc_path, msg, code) in encrypted_warnings {
        let mut details = Object::new();
        details.insert("path", enc_path.as_str());
        call.warn(&code, &msg, details);
    }

    let mut result = Object::new();
    result.insert("importer", format_id);
    result.insert("name", seam_label.as_str());
    result.insert("folder", folder.as_str());
    result.insert("pages", pages);
    result.insert("journals", journals);
    result.insert("appended", appended);
    result.insert("attachments", attachments);
    result.insert("renamed", renamed);
    result.insert("skipped", skipped_encrypted + int(rejected_jail));
    result.insert("written", if dry_run { 0 } else { written });
    result.insert("files", listed);
    result.insert("total", int(safe_files.len() + rejected_jail));
    let failed_count = failed.len();
    result.insert("failed", failed);
    if dry_run {
        result.insert("dryRun", true);
    }
    let target_label = if folder.is_empty() { "." } else { &folder };
    let text = if dry_run {
        tr!(
            "brulion::cli",
            "%1: would write %2 page(s), %3 daily note(s), %4 attachment(s) into %5",
            seam_label,
            pages,
            journals,
            attachments,
            target_label
        )
    } else {
        tr!(
            "brulion::cli",
            "%1: wrote %2 page(s), %3 daily note(s), %4 attachment(s) into %5",
            seam_label,
            pages,
            journals,
            attachments,
            target_label
        )
    };
    if failed_count > 0 {
        let message = tr!("brulion::cli", "%n file(s) could not be written.")
            .replace("%n", &failed_count.to_string());
        return call.fail(EXIT_INTERNAL, "write_failed", &message, result);
    }
    call.ok(result, &text)
}

/// Appends enabled+approved plugin seams matching `seam_kind` to a formats list when a vault is
/// available.
fn collect_plugin_seam_formats(
    call: &mut Call<'_>,
    seam_kind: &str,
) -> Vec<(String, String, String)> {
    if call.ctx.resolve_vault().is_err() {
        return Vec::new();
    }
    let language = call.ctx.language();
    let restricted_mode = call
        .ctx
        .env("BRULION_RESTRICTED_MODE")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    let session_preset = call.ctx.mcp_session_preset.clone();
    let session_toolsets = call.ctx.mcp_session_toolsets.clone();
    let read_only = call.ctx.globals.read_only;
    let Ok(nb) = call.ctx.notebook() else {
        return Vec::new();
    };
    let (profile, _) = resolve_cli_profile(
        nb,
        &CliProfileQuery {
            project_id: None,
            thread_id: None,
            preset_id: None,
            session_preset_id: session_preset.as_deref(),
            session_toolsets: &session_toolsets,
            notes_access: true,
            read_only,
            restricted_mode,
            language: &language,
        },
    );
    profile
        .seams
        .into_iter()
        .filter(|s| s.enabled && s.seam == seam_kind)
        .map(|s| {
            let id = format!("plugin:{}:{}", s.plugin_id, s.key);
            let name = if s.label.trim().is_empty() {
                format!("{} ({})", s.key, s.plugin_name)
            } else {
                s.label
            };
            let desc = format!("Plugin seam ({})", s.plugin_name);
            (id, name, desc)
        })
        .collect()
}

/// `import formats`.
pub(super) fn import_formats(call: &mut Call<'_>) -> CommandResult {
    let registry = builtin_registry();
    let mut out = Vec::new();
    let mut lines = Vec::new();
    for importer in registry.importers() {
        let id = importer.id();
        let name = importer.name();
        let file_types = importer.file_types();
        let mut item = Object::new();
        item.insert("id", id);
        item.insert("name", name.as_str());
        item.insert(
            "fileTypes",
            Value::Array(file_types.iter().map(|t| Value::from(t.as_str())).collect()),
        );
        out.push(Value::Object(item));
        lines.push(format!("{id:<11}  {name:<18}  {}", file_types.join(" ")));
    }
    for (id, name, desc) in collect_plugin_seam_formats(call, "importer") {
        let mut item = Object::new();
        item.insert("id", id.as_str());
        item.insert("name", name.as_str());
        item.insert("fileTypes", Vec::<Value>::new());
        item.insert("description", desc.as_str());
        item.insert("plugin", true);
        out.push(Value::Object(item));
        lines.push(format!("{id:<11}  {name:<18}  {desc}"));
    }
    let mut result = Object::new();
    result.insert("formats", out);
    call.ok(result, &lines.join("\n"))
}

/// `export <ref> --to <format> [--out <path>]`.
pub(super) fn export_command(call: &mut Call<'_>) -> CommandResult {
    let page_ref = trimmed(&call.str("ref")).to_owned();
    let format = trimmed(&call.str("to")).to_owned();
    let out_arg = trimmed(&call.str("out")).to_owned();

    if format.is_empty() {
        return call.fail(
            EXIT_USAGE,
            "missing_format",
            &tr!("brulion::cli", "Specify an export format with --to"),
            Object::new(),
        );
    }

    let Some(resolved_page) = call.page(&page_ref, true) else {
        return call.failed();
    };
    let page_path = resolved_page.path;
    let language = call.ctx.language();
    let (markdown, title, frontmatter_json) = {
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let (vault, index) = nb.vault_and_index();
        let Some(markdown) = vault.read_text(&page_path) else {
            return call.fail(
                EXIT_NOT_FOUND,
                "not_found",
                &tr!("brulion::cli", "Page not found: %1", page_path),
                Object::new(),
            );
        };
        let title = paths::page_title(&page_path).to_owned();
        let mut fm = serde_json::Map::new();
        if let Some(note) = index.note(&page_path) {
            for (k, v) in &note.frontmatter {
                fm.insert(k.clone(), variant_to_json(v));
            }
        }
        (markdown, title, JsonValue::Object(fm))
    };

    let (file_name, mime_type, bytes, warnings) = if let Some((plugin_id, seam_key)) =
        parse_plugin_format_id(&format)
    {
        let (wasm_plugin, _) = match resolve_cli_seam_plugin(call, plugin_id, "exporter", seam_key)
        {
            Ok(pair) => pair,
            Err(res) => return *res,
        };
        let seam_input = ExporterSeamInput {
            page_id: page_path.clone(),
            title: title.clone(),
            markdown: markdown.clone(),
            frontmatter: frontmatter_json,
            language,
            options: json!({}),
        };
        let mut options = extension_host_options(call);
        options.dry_run = true;
        let Some(nb) = call.nb() else {
            return call.failed();
        };
        let raw_output = nb.with_shared_parts(|vault, index| {
            let host: Rc<RefCell<dyn Host>> =
                Rc::new(RefCell::new(NotebookHost::new(vault, index, options)));
            let engine = WasmEngine::new();
            engine.start(host, WasmLimits::default())?;
            let loaded = engine.load(&wasm_plugin);
            if !loaded.ok() {
                return Err(loaded.error);
            }
            let res = engine.run_seam(
                &wasm_plugin.id,
                "exporter",
                seam_key,
                serde_json::to_value(&seam_input).unwrap_or(JsonValue::Null),
                None,
            );
            if !res.ok() {
                return Err(if res.error.is_empty() {
                    format!("Plugin exporter `{format}` failed ({})", res.status.name())
                } else {
                    res.error
                });
            }
            Ok::<_, String>(variant_to_json(&res.value))
        });
        let raw_json = match raw_output {
            Ok(v) => v,
            Err(err) => {
                return call.fail(EXIT_PARSE, "plugin_exporter_failed", &err, Object::new());
            }
        };
        let fallback = format!("{title}.txt");
        let (validated, _) = match validate_exporter_output(&raw_json, &fallback) {
            Ok(pair) => pair,
            Err(err) => {
                return call.fail(EXIT_PARSE, "invalid_exporter_output", &err, Object::new());
            }
        };
        let Some(decoded) = decode_base64(validated.content_base64.trim(), Base64Mode::Forgiving)
        else {
            return call.fail(
                EXIT_PARSE,
                "invalid_exporter_output",
                &tr!("brulion::cli", "Plugin exporter returned invalid base64"),
                Object::new(),
            );
        };
        (
            validated.file_name,
            validated.mime_type,
            decoded,
            validated.warnings,
        )
    } else {
        match format.to_ascii_lowercase().as_str() {
            "markdown" | "md" => (
                sanitize_export_filename(&format!("{title}.md"), "export.md"),
                "text/markdown; charset=utf-8".to_owned(),
                markdown.into_bytes(),
                Vec::new(),
            ),
            "json" => {
                let payload = json!({
                    "page": page_path,
                    "title": title,
                    "frontmatter": frontmatter_json,
                    "markdown": markdown,
                });
                let bytes = serde_json::to_vec_pretty(&payload).unwrap_or_default();
                (
                    sanitize_export_filename(&format!("{title}.json"), "export.json"),
                    "application/json; charset=utf-8".to_owned(),
                    bytes,
                    Vec::new(),
                )
            }
            _ => {
                return call.fail(
                    EXIT_USAGE,
                    "bad_format",
                    &tr!(
                        "brulion::cli",
                        "No exporter “%1” (brulion-cli export formats lists them).",
                        format
                    ),
                    Object::new(),
                );
            }
        }
    };

    for w in &warnings {
        call.warn("export", w, Object::new());
    }

    let dry_run = call.dry_run();
    let mut result = Object::new();
    result.insert("format", format.as_str());
    result.insert("page", page_path.as_str());
    result.insert("fileName", file_name.as_str());
    result.insert("mimeType", mime_type.as_str());
    result.insert("bytes", int(bytes.len()));

    if !out_arg.is_empty() {
        let out_path = PathBuf::from(&out_arg);
        let target = if out_path.is_dir() {
            out_path.join(&file_name)
        } else {
            out_path
        };
        let target_str = target.to_string_lossy().into_owned();
        result.insert("outPath", target_str.as_str());
        if dry_run {
            result.insert("dryRun", true);
            result.insert("written", false);
            return call.ok(
                result,
                &format!(
                    "Dry run: would export {page_path} -> {target_str} ({} B)",
                    bytes.len()
                ),
            );
        }
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            return call.fail(EXIT_INTERNAL, "write_failed", &e.to_string(), Object::new());
        }
        if let Err(e) = std::fs::write(&target, &bytes) {
            return call.fail(EXIT_INTERNAL, "write_failed", &e.to_string(), Object::new());
        }
        result.insert("written", true);
        return call.ok(
            result,
            &format!("Exported {page_path} -> {target_str} ({} B)", bytes.len()),
        );
    }

    result.insert("contentBase64", encode_base64(&bytes).as_str());
    if let Ok(utf8_text) = std::str::from_utf8(&bytes) {
        result.insert("text", utf8_text);
        return call.ok(result, utf8_text);
    }
    call.ok(
        result,
        &format!("Exported {page_path} as {file_name} ({} B)", bytes.len()),
    )
}

/// `export formats`.
pub(super) fn export_formats(call: &mut Call<'_>) -> CommandResult {
    let mut out = Vec::new();
    let mut lines = Vec::new();
    for (id, name, desc) in [
        ("markdown", "Markdown", "Raw Markdown note (.md)"),
        (
            "json",
            "JSON",
            "Structured page metadata and Markdown (.json)",
        ),
    ] {
        let mut item = Object::new();
        item.insert("id", id);
        item.insert("name", name);
        item.insert("description", desc);
        out.push(Value::Object(item));
        lines.push(format!("{id:<11}  {name:<18}  {desc}"));
    }
    for (id, name, desc) in collect_plugin_seam_formats(call, "exporter") {
        let mut item = Object::new();
        item.insert("id", id.as_str());
        item.insert("name", name.as_str());
        item.insert("description", desc.as_str());
        item.insert("plugin", true);
        out.push(Value::Object(item));
        lines.push(format!("{id:<11}  {name:<18}  {desc}"));
    }
    let mut result = Object::new();
    result.insert("formats", out);
    call.ok(result, &lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use brulion_io::csvimport::CsvColumnType;

    use super::*;

    #[test]
    fn column_options_parse_types_properties_and_warnings() {
        let (cols, warnings) = parse_column_options(
            "Rok=text; Cena=number:Cena brutto; Uwagi=skip; Puste=:etykieta; Zly=bogus; bez_rowna",
        );
        assert_eq!(cols["Rok"].kind, CsvColumnType::Text);
        assert_eq!(cols["Rok"].property, "");
        assert_eq!(cols["Cena"].kind, CsvColumnType::Number);
        assert_eq!(cols["Cena"].property, "Cena brutto");
        assert_eq!(cols["Uwagi"].kind, CsvColumnType::Skip);
        assert_eq!(cols["Puste"].kind, CsvColumnType::Auto);
        assert_eq!(cols["Puste"].property, "etykieta");
        assert_eq!(cols["Zly"].kind, CsvColumnType::Auto);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("bogus"));
        assert!(warnings[1].contains("bez_rowna"));
    }

    #[test]
    fn zip_archive_extensions_ignore_case() {
        for name in ["export.zip", "backup.ZIP", "notes.bear2bk", "a.TextPack"] {
            assert!(is_zip_archive_name(name), "{name}");
        }
        for name in ["notes.md", "archive.tar.gz", "zip"] {
            assert!(!is_zip_archive_name(name), "{name}");
        }
    }
}
