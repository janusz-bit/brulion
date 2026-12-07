//! The website a target publishes, built from the chosen notes ([`crate::selection`]) by the io
//! module's HTML exports: the static site (`html_site_files`: a page per note, the index, tag
//! pages, backlinks among the published pages only, search) or one HTML document; every file with
//! its hashes for the incremental publish (`site.h`, `site.cpp`).

use std::collections::HashSet;

use brulion_calc::CalcLocale;
use brulion_crypto::{Base64Mode, Hash, decode_base64, digest};
use brulion_github::blob_sha;
use brulion_index::VaultIndex;
use brulion_io::FileEntry;
use brulion_io::exporter::{ExportInput, HtmlSiteOptions, run_export};
use brulion_io::exporters::{builtin_exporters, html_site_files};
use brulion_qt::from_utf8;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_vault::config::VaultConfig;

use crate::messages::published_footer;
use crate::protect::{SiteProtection, lock_texts, protect_site};
use crate::selection::{
    PublishSelection, VaultPath, is_encrypted_file, is_hidden_path, select_files, strip_encrypted,
};
use crate::target::{PublishTarget, SiteContent, TargetKind};

const CONFIG_PATH: &str = ".brulion/config.json";

/// One file of the site.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SiteFile {
    /// From the site's root: "index.html", "Projekty/Plan.html", "assets/kot.jpg".
    pub path: String,
    pub data: Vec<u8>,
    /// Hex.
    pub sha256: String,
    /// Git's blob id ([`brulion_github::blob_sha`]): what a GitHub tree lists.
    pub git_sha: String,
}

#[derive(Debug, Clone)]
pub struct SiteInput {
    /// The chosen pages and attachments with their bytes (vault paths), and
    /// `.brulion/config.json` when the notebook has one (its folders and formats).
    pub files: Vec<FileEntry>,
    pub config: VaultConfig,
    /// The site's title (the notebook's name, or the target's title).
    pub title: String,
    /// The time the charts' queries count from ("today"); never written into the pages.
    pub now: Option<jiff::civil::DateTime>,
    pub content: SiteContent,
    /// `.nojekyll` at the root (GitHub Pages then serves files and folders starting with "_").
    pub nojekyll: bool,
    /// The pages' footer ("" = "Published with Brulion").
    pub footer: String,
    /// Password-protected pages ([`crate::protect`]): the site without its search, then every
    /// page and file encrypted. `protection.password` is the caller's to fill (the secret
    /// "pages").
    pub protect: bool,
    pub protection: SiteProtection,
    /// The language of inline calculations' results: the UI's.
    pub calc_locale: CalcLocale,
}

impl Default for SiteInput {
    fn default() -> Self {
        SiteInput {
            files: Vec::new(),
            config: VaultConfig::default(),
            title: String::new(),
            now: None,
            content: SiteContent::Site,
            nojekyll: false,
            footer: String::new(),
            protect: false,
            protection: SiteProtection::default(),
            calc_locale: CalcLocale::Polish,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SiteBuild {
    /// Sorted by path.
    pub files: Vec<SiteFile>,
    pub pages: usize,
    pub attachments: usize,
    pub bytes: i64,
    /// Encrypted fragments removed ([`strip_encrypted`]) and the pages they were in.
    pub fragments_removed: usize,
    pub pages_with_fragments_removed: Vec<VaultPath>,
    /// Pages left out while building: encrypted as a whole (their text, read now, said so).
    pub encrypted_pages: Vec<VaultPath>,
    /// The pages are password-protected (their files hold only ciphertext).
    pub protected_pages: bool,
    /// "" — built; "no-page-password": protection without a password (no files then).
    pub error_code: String,
}

impl SiteBuild {
    pub fn file(&self, path: &str) -> Option<&SiteFile> {
        self.files.iter().find(|f| f.path == path)
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from_digit(u32::from(b >> 4), 16).unwrap_or('0'));
        out.push(char::from_digit(u32::from(b & 15), 16).unwrap_or('0'));
    }
    out
}

fn site_file(path: &str, data: Vec<u8>) -> SiteFile {
    SiteFile {
        path: path.to_owned(),
        sha256: hex(&digest(Hash::Sha256, &data)),
        git_sha: blob_sha(&data),
        data,
    }
}

/// Build the site of `input` (pure; any thread): encrypted fragments removed from every page, a
/// page encrypted as a whole left out, macros of extensions kept as written (they are computed
/// over the whole notebook, private pages too), pictures from the internet as their addresses;
/// with `protect` encrypted with the password ([`protect_site`]).
pub fn build_site(input: &SiteInput) -> SiteBuild {
    let mut out = SiteBuild::default();
    let mut export = ExportInput {
        config: input.config.clone(),
        vault_name: input.title.clone(),
        now: input.now,
        footer: if input.footer.is_empty() {
            published_footer()
        } else {
            input.footer.clone()
        },
        calc_locale: input.calc_locale,
        ..ExportInput::default()
    };
    for f in &input.files {
        if f.path == CONFIG_PATH {
            export.files.push(f.clone());
            continue;
        }
        if is_hidden_path(&f.path) || is_encrypted_file(&f.path) || paths::is_conflict_copy(&f.path)
        {
            continue;
        }
        if !paths::is_markdown(&f.path) {
            export.files.push(f.clone());
            out.attachments += 1;
            continue;
        }
        let stripped = strip_encrypted(&from_utf8(&f.data));
        if stripped.whole_page {
            out.encrypted_pages.push(f.path.clone());
            continue;
        }
        if stripped.removed > 0 {
            out.fragments_removed += stripped.removed;
            out.pages_with_fragments_removed.push(f.path.clone());
            export
                .files
                .push(FileEntry::new(f.path.clone(), stripped.text.into_bytes()));
        } else {
            export.files.push(f.clone());
        }
        out.pages += 1;
    }
    let mut files: Vec<FileEntry> = Vec::new();
    if input.content == SiteContent::Document {
        let registry = builtin_exporters();
        if let Some(single) = registry.by_id("html-single") {
            for f in run_export(single, &export).files {
                files.push(FileEntry::new("index.html", f.data));
            }
        }
    } else {
        let options = HtmlSiteOptions {
            // Its index would hold every page's text.
            search: !input.protect,
        };
        files = html_site_files(&export, &options);
    }
    if input.nojekyll {
        files.push(FileEntry::new(".nojekyll", Vec::new()));
    }
    if input.protect {
        let protected = protect_site(&files, &input.protection, &lock_texts());
        if !protected.error_code.is_empty() {
            out.error_code = protected.error_code;
            return out;
        }
        files = protected.files;
        out.protected_pages = true;
    }
    let mut seen: HashSet<String> = HashSet::new();
    for f in files {
        if f.path.is_empty() || !seen.insert(f.path.clone()) {
            continue;
        }
        out.bytes += f.data.len() as i64;
        out.files.push(site_file(&f.path, f.data));
    }
    out.files.sort_by(|a, b| utf16_cmp(&a.path, &b.path));
    out
}

/// The files of a selection to read: its pages and attachments (and `.brulion/config.json`).
pub fn files_to_read(selection: &PublishSelection) -> Vec<VaultPath> {
    let mut out = selection.pages.clone();
    out.extend(selection.attachments.iter().cloned());
    out.push(CONFIG_PATH.to_owned());
    out
}

/// The [`SiteInput`] of `target` for the read `files` (no reading); a protected target's salt, not
/// its password.
pub fn site_input_for(
    target: &PublishTarget,
    files: Vec<FileEntry>,
    config: &VaultConfig,
    notebook_name: &str,
    now: Option<jiff::civil::DateTime>,
) -> SiteInput {
    let mut input = SiteInput {
        files,
        config: config.clone(),
        title: if target.title.trim().is_empty() {
            notebook_name.to_owned()
        } else {
            target.title.trim().to_owned()
        },
        now,
        content: target.content,
        nojekyll: target.kind == TargetKind::GitHubPages && target.content == SiteContent::Site,
        protect: target.protect,
        ..SiteInput::default()
    };
    if target.protect {
        input.protection.salt =
            decode_base64(&target.protect_salt, Base64Mode::Strict).unwrap_or_default();
    }
    input
}

/// What publishing a target of a notebook needs, prepared in one go (the command line; the app
/// reads the files in chunks itself): its selection and the [`SiteInput`] with the files read.
#[derive(Debug, Clone)]
pub struct PreparedSite {
    pub selection: PublishSelection,
    pub input: SiteInput,
    /// Files that could not be read (left out).
    pub unreadable: Vec<VaultPath>,
}

/// Reads a notebook file's bytes (`None` when it cannot be read).
pub type ReadFile<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// The selection of `target` and its [`SiteInput`] with the files read. `config` is the
/// notebook's full configuration ([`select_files`]).
pub fn prepare_site(
    index: &VaultIndex,
    config: &VaultConfig,
    target: &PublishTarget,
    read: ReadFile<'_>,
    notebook_name: &str,
    now: Option<jiff::civil::DateTime>,
) -> PreparedSite {
    let selection = select_files(index, config, &target.scope);
    let mut files = Vec::new();
    let mut unreadable = Vec::new();
    for path in files_to_read(&selection) {
        match read(&path) {
            Some(data) => files.push(FileEntry::new(path, data)),
            None => {
                if path != CONFIG_PATH {
                    unreadable.push(path);
                }
            }
        }
    }
    let input = site_input_for(target, files, config, notebook_name, now);
    PreparedSite {
        selection,
        input,
        unreadable,
    }
}
