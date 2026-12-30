//! Pages and folders as the app and the command line change them (`pages.h`, docs/SYNTAX.md §1
//! "Folders", §2 "Rewriting on rename and move"): new page paths and pages (letter-case twins are
//! the same page), folders (names sanitised, hidden ones refused), and every rename and move
//! through one [`relocate`]: the index plans which notes to rewrite so that each link and tag
//! keeps naming the file it named (`VaultIndex::plan_relocation`), the vault moves the files
//! (history, watches), the planned notes are written (one history step each) and the settings of
//! `.brulion/config.json` that name a moved special folder follow it. Deleting moves to `.trash/`.
//!
//! Problems come back as a [`PathProblem`] (an error kind and the name to show) — the app turns
//! them into its translated messages, the command line into error codes.
//!
//! The vault is `&mut` where the C++'s is `const` (its `exists` and `stat` settle writes in
//! flight); the index, when given, must hold every note and follow the vault's changes (the
//! planned notes are found where they are after the move).

use std::collections::HashSet;

use brulion_dates::{QtLocale, qt_format};
use brulion_index::relocate::RelocationPlan;
use brulion_index::{FileMove, VaultIndex, reads_text};
use brulion_markdown::types::NoteMode;
use brulion_markdown::{
    is_encrypted_note_path, journal_date_from_path, journal_path_for_date, with_note_mode_choice,
};
use brulion_text::compare_names;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{eq_ignore_case, nfc};
use brulion_vault::config::{VaultConfig, same_vault_config};
use brulion_vault::{ChangeSource, TRASH_FOLDER, Vault, VaultPath};
use jiff::civil::Date;

use crate::journals::{encrypted_day_at, journal_file_for};
use crate::periodicnotes::encrypted_periodic_at;
use crate::support::{dialect_config, on_disk, trimmed};

/// Writes a note's new text ([`relocate`]'s rewritten notes). Default: `Vault::write_text`.
pub type WriteText<'a> = &'a mut dyn FnMut(&str, &str) -> bool;

/// What a page or folder operation was refused for, or failed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PathProblemKind {
    #[default]
    None,
    /// The source no longer exists (name: its title).
    Missing,
    /// No usable name.
    NoName,
    /// A folder into itself.
    IntoItself,
    /// The target is a path the notebook ignores (name: its last segment).
    HiddenPath,
    /// A new folder name would be hidden (name: that segment).
    HiddenFolder,
    /// A file where a folder is needed (name: its file name).
    NotAFolder,
    /// (name: the folder's name)
    FolderExists,
    /// (name: the page's title)
    PageExists,
    /// An attachment of that name (name: the file name).
    FileExists,
    /// I/O error (detail: `Vault::error_string`).
    Failed,
}

/// Why a page or folder operation was refused or failed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PathProblem {
    pub kind: PathProblemKind,
    pub name: String,
    pub detail: String,
}

impl PathProblem {
    pub fn is_ok(&self) -> bool {
        self.kind == PathProblemKind::None
    }
}

fn problem(kind: PathProblemKind, name: &str, detail: &str) -> PathProblem {
    PathProblem {
        kind,
        name: name.to_owned(),
        detail: detail.to_owned(),
    }
}

/// Is `inner` `outer` itself or inside it?
fn is_within(inner: &str, outer: &str) -> bool {
    !outer.is_empty()
        && (inner == outer
            || inner
                .strip_prefix(outer)
                .is_some_and(|rest| rest.starts_with('/')))
}

/// Does the file at `path` hold UTF-8, so that writing `text` — its decoded content, edited —
/// keeps every byte the edit does not touch? The vault reads every byte of a broken character as
/// one U+FFFD: a text without one was decoded without loss; with one, the bytes say whether the
/// character is the note's own. A file that cannot be read does not hold it (nothing is written
/// over what could not be checked).
pub fn holds_utf8(vault: &mut Vault, path: &str, text: &str) -> bool {
    if !text.contains('\u{FFFD}') {
        return true;
    }
    vault
        .read_binary(path)
        .is_some_and(|bytes| std::str::from_utf8(&bytes).is_ok())
}

/// A folder name the vault would hide: a leading '.' or an ignored folder (logseq, .git, …).
fn hidden_name(segment: &str) -> bool {
    segment.starts_with('.') || paths::is_ignored(segment)
}

/// File systems take 255 bytes a name (ext4, F2FS, exFAT): a page's or folder's name keeps room
/// for ".md", the " 2" of a taken name and a sync conflict's marker (as the importers'
/// `page_segment`).
const MAX_NAME_BYTES: usize = 200;

/// One segment of a typed name as a page's or folder's name: `paths::sanitize_file_name`, then at
/// most [`MAX_NAME_BYTES`] of UTF-8, cut at a whole character. The sanitiser limits UTF-16 units
/// (180): that many Polish or Cyrillic letters are 360 bytes, CJK ones 540 — "File name too long".
fn segment_name(segment: &str) -> String {
    let name = paths::sanitize_file_name(segment);
    if name.len() <= MAX_NAME_BYTES {
        return name;
    }
    let mut end = MAX_NAME_BYTES;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    name[..end].trim_end().to_owned()
}

/// The segments of a typed name sanitised like file names; blank ones dropped.
fn sanitized_segments<'a>(segments: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    segments
        .into_iter()
        .map(trimmed)
        .filter(|s| !s.is_empty())
        .map(segment_name)
        .collect()
}

/// The page of the segments `parts` in `folder` ("" or null: the notebook root).
fn page_path(folder: &str, parts: &[String]) -> VaultPath {
    let base = paths::normalize(folder);
    let relative = format!("{}.md", parts.join("/"));
    if base.is_empty() {
        relative
    } else {
        paths::join(&base, &relative)
    }
}

/// The settings of the notebook that name folders (and the templates, the theme page), with
/// their keys: (config key, `special`).
const SPECIAL_SETTINGS: [(&str, &str); 10] = [
    ("journalsFolder", "journals"),         // the daily notes
    ("templatesFolder", "templates"),       // the templates offered
    ("attachmentsFolder", "attachments"),   // pasted pictures
    ("newPagesFolder", "newPages"),         // new pages
    ("journalTemplate", "journalTemplate"), // a file
    ("weeklyFolder", "weekly"),             // weekly notes
    ("monthlyFolder", "monthly"),           // monthly notes
    ("weeklyTemplate", "weeklyTemplate"),   // a file
    ("monthlyTemplate", "monthlyTemplate"), // a file
    ("themePage", "themePage"),             // a file: the theme
];

fn setting(config: &VaultConfig, i: usize) -> &String {
    match i {
        0 => &config.journals_folder,
        1 => &config.templates_folder,
        2 => &config.attachments_folder,
        3 => &config.new_pages_folder,
        4 => &config.journal_template,
        5 => &config.weekly_folder,
        6 => &config.monthly_folder,
        7 => &config.weekly_template,
        8 => &config.monthly_template,
        _ => &config.theme_page,
    }
}

fn setting_mut(config: &mut VaultConfig, i: usize) -> &mut String {
    match i {
        0 => &mut config.journals_folder,
        1 => &mut config.templates_folder,
        2 => &mut config.attachments_folder,
        3 => &mut config.new_pages_folder,
        4 => &mut config.journal_template,
        5 => &mut config.weekly_folder,
        6 => &mut config.monthly_folder,
        7 => &mut config.weekly_template,
        8 => &mut config.monthly_template,
        _ => &mut config.theme_page,
    }
}

/// A page title typed with its extension ("Notatka.md") names the page "Notatka"; otherwise the
/// title as given.
pub fn without_md_extension(title: &str) -> String {
    let t = trimmed(title);
    if t.len() > 3
        && brulion_qt::ends_with_ignoring_case(t, ".md")
        && let Some(head) = t.get(..t.len() - 3)
        && !head.ends_with('/')
    {
        return head.to_owned();
    }
    title.to_owned()
}

/// `QDate::fromString(text, Qt::ISODate)` as a `Date`.
fn iso_date_of(text: &str) -> Option<Date> {
    let (y, m, d) = brulion_qt::date_from_iso(text)?;
    Date::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
    )
    .ok()
}

/// Path a new page named `target` gets: "Projekty/Dom" → "<newPagesFolder>/Projekty/Dom.md"
/// (segments sanitised, folders spelled as the vault spells them), a date ("2026-10-20" or the
/// journal file format) that day's journal page; "" for an empty name. Never writes.
pub fn new_page_path(vault: &Vault, target: &str) -> VaultPath {
    let config = vault.config();
    // [[2026-10-20]]: a day without a note yet opens that day's journal page.
    let name = without_md_extension(target);
    let name = trimmed(&name);
    // (`QDate::fromString(text, format)`: English names, two-digit years from 1900.)
    let day = qt_format::parse_date(name, &config.journal_file_format, QtLocale::C, 1900)
        .or_else(|| iso_date_of(name));
    if let Some(day) = day {
        return journal_path_for_date(day, &dialect_config(config), QtLocale::C);
    }
    // SYNTAX.md §2: an unresolved link points to a page in newPagesFolder ("Projekty/Dom" keeps
    // its folders). The page is not created here: the editor creates it with its first content.
    let parts = sanitized_segments(name.split('/').filter(|s| !s.is_empty()));
    if parts.is_empty() {
        return String::new();
    }
    // Folders as the vault spells them: [[projekty/Dom]] next to "Projekty/" is a page in it.
    vault.existing_case(&page_path(&config.new_pages_folder, &parts))
}

/// What [`create_page`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreatedPage {
    /// The new page ("Dom 2.md" when taken), the case twin, or "" on failure.
    pub path: VaultPath,
    /// The path asked for (before "Dom 2.md" or the twin).
    pub wanted: VaultPath,
    /// `path` is a page whose name differs only in letter case: nothing written.
    pub existing: bool,
    /// NoName or Failed when `path` is "".
    pub problem: PathProblem,
}

fn refused_page(kind: PathProblemKind, name: &str) -> CreatedPage {
    CreatedPage {
        problem: problem(kind, name, ""),
        ..CreatedPage::default()
    }
}

/// The logical vault path stem of a whole encrypted note (`.mdenc`, legacy `.encrypted`, or
/// `.md.encrypted` / `.markdown.encrypted`, any letter case), or `None` when `path` is not an
/// encrypted note or has an empty basename stem (such as `".mdenc"`).
///
/// Examples: `"Dom.mdenc"` → `Some("Dom")`, `"Projekty/DOM.md.encrypted"` →
/// `Some("Projekty/DOM")`, `"Dom.md"` → `None`.
pub fn encrypted_note_stem(path: &str) -> Option<&str> {
    if !is_encrypted_note_path(path) {
        return None;
    }
    let without_enc = [".mdenc", ".encrypted"].iter().find_map(|ext| {
        (path.len() >= ext.len()
            && path.is_char_boundary(path.len() - ext.len())
            && path[path.len() - ext.len()..].eq_ignore_ascii_case(ext))
        .then(|| &path[..path.len() - ext.len()])
    })?;
    let stem = paths::strip_markdown_extension(without_enc);
    if paths::basename(stem).is_empty() {
        return None;
    }
    Some(stem)
}

/// Rank an encrypted note candidate against `wanted_stem` (exact case before case-folded, `.mdenc`
/// before legacy `.encrypted`, then lexicographical).
fn encrypted_candidate_rank<'a>(candidate: &'a str, wanted_stem: &str) -> (bool, bool, &'a str) {
    let exact_stem = encrypted_note_stem(candidate).is_some_and(|s| s == wanted_stem);
    let is_mdenc = candidate.len() >= 6
        && candidate.is_char_boundary(candidate.len() - 6)
        && candidate[candidate.len() - 6..].eq_ignore_ascii_case(".mdenc");
    (!exact_stem, !is_mdenc, candidate)
}

/// The existing encrypted note whose logical page name collides with the plain Markdown path
/// `plain_path` (same folder and stem ignoring letter case and NFC/NFD normalization, across
/// `.mdenc`, legacy `.encrypted`, and `.md.encrypted`, as well as encrypted daily journal and
/// weekly/monthly periodic notes under any accepted folder/date spelling).
///
/// Returns `None` when `plain_path` is not a Markdown path, is ignored, or already exists on disk
/// as a plain file.
pub fn encrypted_page_at(vault: &mut Vault, plain_path: &str) -> Option<VaultPath> {
    let plain = paths::normalize(plain_path);
    if plain.is_empty() || !paths::is_markdown(&plain) || paths::is_ignored(&plain) {
        return None;
    }
    if on_disk(vault, &plain) {
        return None;
    }
    if let Some(day) = encrypted_day_at(vault, &plain) {
        return Some(day.path);
    }
    if let Some(period) = encrypted_periodic_at(vault, &plain) {
        return Some(period.path);
    }
    let wanted_stem = paths::strip_markdown_extension(&plain);
    let wanted_folder = paths::dirname(&plain);
    let matches_wanted = |candidate: &str| {
        encrypted_note_stem(candidate).is_some_and(|stem| eq_ignore_case(&nfc(stem), wanted_stem))
            && !paths::is_ignored(candidate)
    };
    let mut found = vault.encrypted_file_paths(matches_wanted);
    found.retain(|path| on_disk(vault, path));
    if found.is_empty() {
        found = vault.encrypted_files_on_disk(wanted_folder, matches_wanted);
    }
    found.sort_by(|a, b| {
        encrypted_candidate_rank(a, wanted_stem).cmp(&encrypted_candidate_rank(b, wanted_stem))
    });
    let path = found.into_iter().next()?;
    if !on_disk(vault, &path) {
        // Discovered on disk under another Unicode form (e.g. NFD) not yet in `vault.disk_names`.
        vault.rescan();
    }
    Some(path)
}

/// Resolves a wiki/page link target (such as `"Dom"`, `"dom"`, `"Sub/Dom"`, `"./Dom"`, `"/Dom"`,
/// or `"Żółw"`) written in note `from` against encrypted notes in `vault`, mirroring
/// `VaultIndex::resolve_link`'s priority order (exact vault path → path relative to `from` →
/// basename / path-suffix match; shortest path wins ties).
pub fn resolve_encrypted_page_link(
    vault: &mut Vault,
    raw_target: &str,
    from: &str,
) -> Option<VaultPath> {
    let mut target = trimmed(raw_target).replace('\\', "/");
    if target.is_empty() {
        return None;
    }
    let root_anchored = target.starts_with('/');
    while let Some(rest) = target.strip_prefix('/') {
        target = rest.to_owned();
    }
    let explicit_relative = target.starts_with("./") || target.starts_with("../");
    let without_ext = without_md_extension(&target);
    let target_stem = paths::normalize(&without_ext);
    if target_stem.is_empty() {
        return None;
    }
    let from_dir = paths::dirname(&paths::normalize(from)).to_owned();
    let rel_stem = if !root_anchored && (!from_dir.is_empty() || explicit_relative) {
        let joined = if from_dir.is_empty() {
            without_ext.clone()
        } else {
            format!("{from_dir}/{without_ext}")
        };
        let norm = paths::normalize(&joined);
        (!norm.is_empty()).then_some(norm)
    } else {
        None
    };

    // Gather listed encrypted notes still on disk, plus a direct disk check of the target,
    // relative, newPages, journals, and root folders so newly-arrived or NFD files are found too.
    let mut candidates: Vec<VaultPath> = vault
        .encrypted_file_paths(|p| !paths::is_ignored(p))
        .into_iter()
        .filter(|p| on_disk(vault, p))
        .collect();
    let mut folders_to_probe: Vec<String> = Vec::new();
    let mut push_folder = |folder: &str| {
        let f = paths::normalize(folder);
        if !folders_to_probe.iter().any(|seen| eq_ignore_case(seen, &f)) {
            folders_to_probe.push(f);
        }
    };
    push_folder(paths::dirname(&target_stem));
    if let Some(ref rel) = rel_stem {
        push_folder(paths::dirname(rel));
    }
    push_folder(&from_dir);
    push_folder(&vault.config().new_pages_folder.clone());
    push_folder(&vault.config().journals_folder.clone());
    push_folder("");
    let folder_refs: Vec<&str> = folders_to_probe.iter().map(String::as_str).collect();
    for disk_path in vault.encrypted_files_on_disk_in(&folder_refs, |p| !paths::is_ignored(p)) {
        if !candidates.contains(&disk_path) {
            candidates.push(disk_path);
        }
    }

    let suffix_match = |stem: &str, wanted: &str| -> bool {
        if eq_ignore_case(stem, wanted) {
            return true;
        }
        if wanted.contains('/') {
            let suffix = format!("/{wanted}");
            stem.len() > suffix.len()
                && stem.is_char_boundary(stem.len() - suffix.len())
                && eq_ignore_case(&stem[stem.len() - suffix.len()..], &suffix)
        } else {
            eq_ignore_case(paths::basename(stem), wanted)
        }
    };

    let mut best: Option<(u8, usize, bool, bool, VaultPath)> = None;
    for path in candidates {
        let Some(raw_stem) = encrypted_note_stem(&path) else {
            continue;
        };
        let stem = nfc(raw_stem);
        let priority = if explicit_relative {
            if rel_stem
                .as_deref()
                .is_some_and(|rel| eq_ignore_case(&stem, rel))
            {
                0u8
            } else {
                continue;
            }
        } else if eq_ignore_case(&stem, &target_stem) {
            0u8
        } else if !root_anchored
            && rel_stem
                .as_deref()
                .is_some_and(|rel| eq_ignore_case(&stem, rel))
        {
            1u8
        } else if !root_anchored && suffix_match(&stem, &target_stem) {
            2u8
        } else {
            continue;
        };
        let (_, not_mdenc, _) = encrypted_candidate_rank(&path, &target_stem);
        let exact_case = stem.as_ref() == target_stem;
        let key = (priority, utf16_len(&path), !exact_case, not_mdenc, path);
        if best.as_ref().is_none_or(|cur| key < *cur) {
            best = Some(key);
        }
    }

    let found = best?.4;
    if !on_disk(vault, &found) {
        vault.rescan();
    }
    Some(found)
}

/// The first free plain Markdown path starting from `wanted` (`"Dom.md"`, `"Dom 2.md"`, …) that
/// collides with neither a plain file nor an encrypted note (in any letter case, Unicode form, or
/// encrypted extension).
pub fn next_free_page_path(vault: &mut Vault, wanted: &str) -> VaultPath {
    let base = vault.existing_case(wanted);
    paths::unique_path(&base, |candidate| {
        let spelled = vault.existing_case(candidate);
        vault.exists(&spelled)
            || on_disk(vault, &spelled)
            || encrypted_page_at(vault, candidate).is_some()
    })
}

/// Where [`create_page`] would put the page, without writing: `path` is the case twin or existing
/// encrypted page (`existing`), or the path asked for (`create_page` picks `"Dom 2.md"` when that
/// plain path is taken). `folder`: `None` the vault's `newPagesFolder`, `Some("")` the root.
pub fn planned_page(vault: &mut Vault, title: &str, folder: Option<&str>) -> CreatedPage {
    // "Projekty/Dom" creates the page "Dom" in the folder "Projekty".
    let title = without_md_extension(title);
    let parts = sanitized_segments(title.split('/').filter(|s| !s.is_empty()));
    if parts.is_empty() {
        return refused_page(PathProblemKind::NoName, "");
    }
    let folder = folder.map_or_else(|| vault.config().new_pages_folder.clone(), str::to_owned);
    let wanted = page_path(&folder, &parts);
    // Never a page the notebook would not show: one in a folder it ignores ("logseq/Plan"), also
    // under another name storage has for such a folder ("GIT~1/Plan": paths::is_ignored()).
    if paths::is_ignored(&wanted) {
        let hidden = parts
            .iter()
            .find(|part| paths::is_ignored(part))
            .unwrap_or(&parts[parts.len() - 1]);
        return refused_page(PathProblemKind::HiddenPath, hidden);
    }
    let mut out = CreatedPage {
        wanted: wanted.clone(),
        path: wanted.clone(),
        ..CreatedPage::default()
    };
    // A page whose name differs only in letter case ("dom" next to "Dom"): one file on Android's
    // shared storage and other case-insensitive folders a synced vault may land in, and one page
    // for links — that page is the result instead of a second one.
    let spelled = vault.existing_case(&wanted);
    if spelled != wanted
        && let Some(existing) = vault.stat(&spelled)
        && !existing.is_dir
    {
        out.path = spelled;
        out.existing = true;
        return out;
    }
    // An encrypted note of the same logical page name (any case, NFC/NFD, `.mdenc`, legacy
    // `.encrypted` / `.md.encrypted`, or an encrypted daily/periodic note) is the page of that
    // name: never create a plain `.md` sibling beside it.
    if let Some(encrypted) = encrypted_page_at(vault, &wanted) {
        out.path = encrypted;
        out.existing = true;
    }
    out
}

/// The text a new page at `path` gets from [`create_page`]: `content`, with `mode` as the
/// frontmatter key `brulion:` when the page would not get that mode anyway. Never writes.
pub fn new_page_text(vault: &Vault, path: &str, mode: Option<NoteMode>, content: &str) -> String {
    let Some(mode) = mode else {
        return content.to_owned();
    };
    // The mode chosen for the page is written only when the new page would not get it anyway
    // (docs/SYNTAX.md §4 "Note mode": an empty page takes the notebook's page mode).
    let config = dialect_config(vault.config());
    with_note_mode_choice(
        content,
        mode,
        journal_date_from_path(path, &config).is_some(),
        &config,
    )
}

/// Finish creating a page already planned by [`planned_page`]. Skips [`next_free_page_path`]
/// when `out.wanted` (with existing folder casing) does not collide with a plain file, since
/// [`planned_page`] already ruled out encrypted collisions for `out.wanted`.
pub fn create_planned_page(
    vault: &mut Vault,
    mut out: CreatedPage,
    mode: Option<NoteMode>,
    content: &str,
    source: ChangeSource,
) -> CreatedPage {
    if out.path.is_empty() || out.existing {
        return out;
    }
    let base = vault.existing_case(&out.wanted);
    let target = if !vault.exists(&base) && !on_disk(vault, &base) {
        base
    } else {
        next_free_page_path(vault, &out.wanted)
    };
    let text = new_page_text(vault, &target, mode, content);
    out.path = vault.create(&target, &text, source);
    if out.path.is_empty() {
        out.problem = problem(PathProblemKind::Failed, "", vault.error_string());
    }
    out
}

/// Create a page `title` ("Projekty/Dom" creates folders) in `folder` (`None`: the vault's
/// newPagesFolder; `Some("")` the root) with `content`. `mode`, when given, is written as the
/// frontmatter key `brulion:` only when the page would not get that mode anyway. A page differing
/// only in letter case is that page (`existing`).
pub fn create_page(
    vault: &mut Vault,
    title: &str,
    folder: Option<&str>,
    mode: Option<NoteMode>,
    content: &str,
    source: ChangeSource,
) -> CreatedPage {
    let out = planned_page(vault, title, folder);
    create_planned_page(vault, out, mode, content, source)
}

/// What [`create_folder`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreatedFolder {
    /// "" on failure.
    pub path: VaultPath,
    /// `path` is a folder already there (in any letter case): nothing new.
    pub existing: bool,
    pub problem: PathProblem,
}

fn refused_folder(kind: PathProblemKind, name: &str, detail: &str) -> CreatedFolder {
    CreatedFolder {
        problem: problem(kind, name, detail),
        ..CreatedFolder::default()
    }
}

/// What [`create_folder`] would do, without writing: its checks (NoName, HiddenFolder,
/// NotAFolder) and the folder it would make or reuse (`existing`), spelled as the vault spells
/// it.
pub fn planned_folder(vault: &mut Vault, raw_path: &str) -> CreatedFolder {
    let mut segments: Vec<String> = Vec::new();
    let unified = raw_path.replace('\\', "/");
    for raw in unified.split('/').filter(|s| !s.is_empty()) {
        let segment = nfc(trimmed(raw)).into_owned();
        if segment.is_empty() || segment == "." || segment == ".." {
            continue;
        }
        // Hidden as typed (".notatki": the leading dot would be dropped) or once sanitised
        // ("logseq?" becomes "logseq").
        let clean = segment_name(&segment);
        if hidden_name(&segment) || hidden_name(&clean) {
            let shown = if hidden_name(&segment) {
                &segment
            } else {
                &clean
            };
            return refused_folder(PathProblemKind::HiddenFolder, shown, "");
        }
        segments.push(clean);
    }
    if segments.is_empty() {
        return refused_folder(PathProblemKind::NoName, "", "");
    }
    // Folders as the vault spells them ("projekty/Nowy" goes into "Projekty/").
    let mut out = CreatedFolder {
        path: vault.existing_case(&segments.join("/")),
        ..CreatedFolder::default()
    };
    if let Some(existing) = vault.stat(&out.path) {
        if !existing.is_dir {
            return refused_folder(PathProblemKind::NotAFolder, paths::basename(&out.path), "");
        }
        out.existing = true;
    }
    out
}

/// Create a folder ("Projekty/Dom" creates both levels; folders used as spelled in the vault).
/// Every new name is sanitised like a page title; a name that would be hidden is refused
/// (HiddenFolder), so is a file of that name (NotAFolder). An existing folder is fine.
pub fn create_folder(vault: &mut Vault, raw_path: &str) -> CreatedFolder {
    let out = planned_folder(vault, raw_path);
    if out.path.is_empty() || vault.create_folder(&out.path) {
        return out;
    }
    let detail = vault.error_string().to_owned();
    refused_folder(PathProblemKind::Failed, "", &detail)
}

/// Tracked folders (not hidden or ignored ones) in Polish alphabetical order, segment by segment.
pub fn folder_paths(vault: &Vault) -> Vec<String> {
    let mut out: Vec<String> = vault
        .folders()
        .into_iter()
        .filter(|f| !paths::is_ignored(&f.path))
        .map(|f| f.path)
        .collect();
    // Polish order segment by segment: "Projekty" before "Projekty 2" and "Projekty/Dom".
    out.sort_by(|a, b| {
        let (sa, sb): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect());
        for (x, y) in sa.iter().zip(&sb) {
            let c = compare_names(x, y);
            if c.is_ne() {
                return c;
            }
        }
        sa.len().cmp(&sb.len())
    });
    out
}

/// A setting of `.brulion/config.json` that names a folder (or the journal template file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecialPath {
    /// "journals" | "templates" | "attachments" | "newPages" | "journalTemplate" | "weekly" |
    /// "monthly" | "weeklyTemplate" | "monthlyTemplate" | "themePage".
    pub special: String,
    /// The config key ("journalsFolder", …).
    pub key: String,
    pub path: VaultPath,
}

/// The settings naming `path` or something in it (the weekly and monthly folders when they are
/// the journals folder: that one names them).
pub fn specials_within(config: &VaultConfig, path: &str) -> Vec<SpecialPath> {
    let mut out = Vec::new();
    if path.is_empty() {
        return out;
    }
    let journals = paths::normalize(&config.journals_folder);
    for (i, (key, special)) in SPECIAL_SETTINGS.iter().enumerate() {
        let value = paths::normalize(setting(config, i));
        // Weekly and monthly notes next to the daily ones: the journals folder names them.
        if (*special == "weekly" || *special == "monthly") && value == journals {
            continue;
        }
        if is_within(&value, path) {
            out.push(SpecialPath {
                special: (*special).to_owned(),
                key: (*key).to_owned(),
                path: value,
            });
        }
    }
    out
}

/// `specials_within` without a weekly or monthly template that is not there (the defaults name
/// files most notebooks never create).
fn present_specials_within(vault: &mut Vault, path: &str) -> Vec<SpecialPath> {
    let mut out = specials_within(vault.config(), path);
    out.retain(|s| {
        !((s.special == "weeklyTemplate" || s.special == "monthlyTemplate")
            && !vault.exists(&s.path))
    });
    out
}

/// What a folder holds ([`folder_info`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderInfo {
    pub exists: bool,
    /// Markdown files inside at any depth, without conflict copies.
    pub pages: usize,
    /// Other files inside.
    pub attachments: usize,
    /// Subfolders at any depth.
    pub folders: usize,
    pub specials: Vec<SpecialPath>,
}

pub fn folder_info(vault: &mut Vault, raw_path: &str) -> FolderInfo {
    let mut out = FolderInfo::default();
    let path = paths::normalize(raw_path);
    if path.is_empty() {
        return out;
    }
    out.exists = vault.stat(&path).is_some_and(|s| s.is_dir);
    let prefix = format!("{path}/");
    for f in vault.files() {
        if !f.path.starts_with(&prefix) {
            continue;
        }
        if !paths::is_markdown(&f.path) {
            out.attachments += 1;
        } else if !paths::is_conflict_copy(&f.path) {
            out.pages += 1;
        }
    }
    out.folders = vault
        .folders()
        .iter()
        .filter(|f| f.path.starts_with(&prefix))
        .count();
    out.specials = present_specials_within(vault, &path);
    out
}

/// `path` with its folders spelled as the vault spells them (case-insensitive storage).
pub fn spelled_folders(vault: &Vault, path: &str) -> VaultPath {
    if !path.contains('/') {
        return path.to_owned();
    }
    let folder = vault.existing_case(paths::dirname(path));
    paths::join(&folder, paths::basename(path))
}

/// A folder something is created in or moved into, typed by the user (a command's argument, a
/// `brulion://` address), as it will be made: every segment of a folder that is not there yet
/// sanitised like a page title (docs/SYNTAX.md §1 "Folders": `a:b?` → `a b`), as
/// [`create_folder`] names a new folder. Folders that exist stay as given — a notebook can hold
/// names this would change —, and so does a new segment with a hidden name (a leading '.'): the
/// callers refuse it, it is never renamed into a visible one. Never for a folder a setting names:
/// that one is made as the setting spells it.
pub fn destination_folder(vault: &mut Vault, folder: &str) -> VaultPath {
    let mut out = String::new();
    for segment in paths::normalize(folder)
        .split('/')
        .filter(|s| !s.is_empty())
    {
        let given = paths::join(&out, segment);
        let spelled = vault.existing_case(&given);
        out = if vault.stat(&spelled).is_some() || segment.starts_with('.') {
            given
        } else {
            paths::join(&out, &segment_name(segment))
        };
    }
    out
}

/// A folder name typed in a rename that the vault would hide, else "" (see [`renamed_path`]).
pub fn hidden_typed_segment(new_name: &str, is_dir: bool, slash_moves: bool) -> String {
    let unified = new_name.replace('\\', "/");
    let segments: Vec<String> = if slash_moves {
        unified
            .split('/')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        vec![unified.replace('/', " ")]
    };
    for (i, segment) in segments.iter().enumerate() {
        let segment = trimmed(segment);
        if (is_dir || i + 1 < segments.len()) && hidden_name(segment) {
            return segment.to_owned();
        }
    }
    String::new()
}

/// The path a rename gives `path`: `new_name` in its folder (an attachment keeps its type, a page
/// gets ".md"); with `slash_moves` a "/" makes it a path from the notebook root, else it is
/// sanitised like any character a file name cannot have. "" when unusable.
pub fn renamed_path(raw_path: &str, new_name: &str, is_dir: bool, slash_moves: bool) -> VaultPath {
    let path = paths::normalize(raw_path);
    if path.is_empty() {
        return String::new();
    }
    let note = !is_dir && paths::is_markdown(&path);
    let ext = if is_dir {
        String::new()
    } else if paths::extension(&path).is_empty() {
        ".md".to_owned()
    } else {
        paths::extension(&path)
    };
    // Typed with the extension ("Notatka.md"): one extension.
    let typed = if note {
        trimmed(&without_md_extension(new_name)).to_owned()
    } else {
        trimmed(new_name).to_owned()
    };
    // A title: its "/" is sanitised like the other characters a file name cannot have ("TCP/IP"
    // → "TCP IP"); in the Rename dialog it separates folders.
    let moves = slash_moves && typed.contains('/');
    let mut parts = if moves {
        sanitized_segments(
            typed
                .replace('\\', "/")
                .split('/')
                .filter(|s| !s.is_empty()),
        )
    } else {
        sanitized_segments([typed.as_str()])
    };
    let Some(mut name) = parts.pop() else {
        return String::new();
    };
    // A page gets its extension back, an attachment keeps its type ("plan" → "plan.png").
    if !is_dir && (note || !brulion_qt::ends_with_ignoring_case(&name, &ext)) {
        name.push_str(&ext);
    }
    // "/" in the name: a path from the notebook root; else the item stays in its folder.
    let folder = if moves {
        parts.join("/")
    } else {
        paths::dirname(&path).to_owned()
    };
    if folder.is_empty() {
        name
    } else {
        format!("{folder}/{name}")
    }
}

/// Why `from` cannot be moved or renamed to `to` (None when it can). `index` (complete, may be
/// `None`) finds pages whose path differs only in letter case.
pub fn relocation_problem(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    from: &str,
    to: &str,
) -> PathProblem {
    let source = if from.is_empty() {
        None
    } else {
        vault.stat(from)
    };
    let Some(source) = source else {
        return problem(PathProblemKind::Missing, paths::page_title(from), "");
    };
    if to.is_empty() {
        return problem(PathProblemKind::NoName, "", "");
    }
    if is_within(to, from) && to != from {
        return problem(PathProblemKind::IntoItself, "", "");
    }
    // Never into a folder the notebook ignores (.git, logseq, .trash, …); new names the vault
    // would hide are refused (folders that exist already, like a scanned ".notatki", are fine).
    if paths::is_ignored(to) {
        return problem(PathProblemKind::HiddenPath, paths::basename(to), "");
    }
    let segments: Vec<&str> = to.split('/').collect();
    for (i, segment) in segments.iter().enumerate() {
        if !hidden_name(segment) {
            continue;
        }
        // A new name: the item's own when it is renamed, or a folder that is not there yet.
        let last = i + 1 == segments.len();
        let is_new = if last {
            *segment != paths::basename(from)
        } else {
            let spelled = vault.existing_case(&segments[..=i].join("/"));
            vault.stat(&spelled).is_none()
        };
        if is_new {
            return problem(PathProblemKind::HiddenFolder, segment, "");
        }
    }
    // A page into itself as a folder ("Dom.md" into "Dom.md/") is no folder.
    let mut parent = paths::dirname(to).to_owned();
    while !parent.is_empty() {
        let spelled = vault.existing_case(&parent);
        if let Some(st) = vault.stat(&spelled)
            && !st.is_dir
        {
            return problem(PathProblemKind::NotAFolder, paths::basename(&parent), "");
        }
        parent = paths::dirname(&parent).to_owned();
    }
    if eq_ignore_case(from, to) {
        // Only the letter case changes — unless that spelling is another file already (twins
        // "Dom.md" and "dom.md", which storage that tells letter case apart can hold): the
        // rename would hit it, and the vault refuses.
        if to != from && vault.exists(to) {
            let name = paths::basename(to);
            if source.is_dir {
                return problem(PathProblemKind::FolderExists, name, "");
            }
            if paths::is_markdown(from) {
                return problem(PathProblemKind::PageExists, paths::page_title(name), "");
            }
            return problem(PathProblemKind::FileExists, name, "");
        }
        return PathProblem::default();
    }
    // The name taken, also in another letter case ("dom" next to "Dom": one file on
    // case-insensitive storage, and links do not tell them apart).
    let spelled = vault.existing_case(to);
    let spelled_taken = vault.exists(&spelled);
    if spelled_taken || vault.exists(to) {
        let name = paths::basename(if spelled_taken { &spelled } else { to });
        if source.is_dir {
            return problem(PathProblemKind::FolderExists, name, "");
        }
        if paths::is_markdown(from) {
            return problem(PathProblemKind::PageExists, paths::page_title(name), "");
        }
        return problem(PathProblemKind::FileExists, name, "");
    }
    // Another page whose path differs only in case (the index knows every note).
    if let Some(index) = index
        && paths::is_markdown(to)
    {
        for other in index.paths().iter() {
            if eq_ignore_case(other, to) && !eq_ignore_case(other, from) {
                return problem(PathProblemKind::PageExists, paths::page_title(other), "");
            }
        }
    }
    // Never rename or move a plain page onto a name already held by an encrypted note (`.mdenc`,
    // legacy `.encrypted`/`.md.encrypted`, case/NFD variants, or encrypted daily/periodic notes).
    if !source.is_dir && paths::is_markdown(to) {
        if let Some(encrypted) = encrypted_page_at(vault, to)
            && !eq_ignore_case(&encrypted, from)
        {
            let title = encrypted_note_stem(&encrypted)
                .map_or_else(|| paths::page_title(to), paths::basename);
            return problem(PathProblemKind::PageExists, title, "");
        }
    } else if !source.is_dir
        && is_encrypted_note_path(to)
        && let Some(stem) = encrypted_note_stem(to)
    {
        let plain_candidate = format!("{stem}.md");
        let plain_spelled = vault.existing_case(&plain_candidate);
        if vault.exists(&plain_spelled) || on_disk(vault, &plain_spelled) {
            return problem(PathProblemKind::PageExists, paths::basename(stem), "");
        }
        // Also check if `stem` is a journal day whose plain note exists under another spelling.
        let dialect = dialect_config(vault.config());
        if let Some(day) = journal_date_from_path(&plain_candidate, &dialect) {
            let existing_day = journal_file_for(vault, day);
            if !existing_day.is_empty() && on_disk(vault, &existing_day) {
                return problem(PathProblemKind::PageExists, paths::basename(stem), "");
            }
        }
        // Another encrypted note of the same stem (e.g. `.encrypted` vs `.mdenc`), excluding `from`.
        if let Some(other_enc) = encrypted_page_at(vault, &plain_candidate)
            && !eq_ignore_case(&other_enc, from)
        {
            return problem(PathProblemKind::PageExists, paths::basename(stem), "");
        }
    }
    PathProblem::default()
}

/// The file moves of moving `from` (a file, or a folder with everything in it) to `to`.
pub fn file_moves(vault: &mut Vault, from: &str, to: &str) -> Vec<FileMove> {
    if !vault.stat(from).is_some_and(|s| s.is_dir) {
        return vec![FileMove {
            from: from.to_owned(),
            to: to.to_owned(),
        }];
    }
    let prefix = format!("{from}/");
    vault
        .files()
        .into_iter()
        .filter_map(|f| {
            f.path.strip_prefix(&prefix).map(|rest| FileMove {
                from: f.path.clone(),
                to: format!("{to}/{rest}"),
            })
        })
        .collect()
}

/// A note [`relocate`] would rewrite (its links or tags name a moved file).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlannedRewrite {
    /// Where it is now.
    pub path: VaultPath,
    /// Where it is after the move (`path`, unless it moves itself).
    pub new_path: VaultPath,
    /// Its text now.
    pub before: String,
    /// Its text with the links and tags rewritten.
    pub after: String,
}

/// What `relocate(from, to)` would do.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RelocationImpact {
    pub ok: bool,
    /// `to` is `from`: nothing to do.
    pub same: bool,
    /// The new path (spelled as the vault spells its folders).
    pub path: VaultPath,
    pub problem: PathProblem,
    /// Links rewritten (with ```query filters naming a page or folder).
    pub links: usize,
    /// Tag occurrences rewritten (with ```query `tag:` filters).
    pub tags: usize,
    /// ```query filter values among them.
    pub queries: usize,
    /// Notes rewritten.
    pub notes: usize,
    /// The settings that follow ("journals", …).
    pub specials: Vec<String>,
    /// The notes rewritten, with their texts (with an index).
    pub rewrites: Vec<PlannedRewrite>,
    /// Notes whose links or tags name a moved file but that stay as they are, because they are
    /// not UTF-8 (where they are after the move; counted nowhere above).
    pub not_utf8: Vec<VaultPath>,
}

/// [`relocation_impact`] in two parts, for a caller that plans a few notes at a time
/// (`RelocationPlanner`: the dragged row's ghost): the checks and the settings that follow, with
/// the file moves to plan (none unless `with_moves`, ok and not same) …
pub fn relocation_checks(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    raw_from: &str,
    raw_to: &str,
    with_moves: bool,
) -> (RelocationImpact, Vec<FileMove>) {
    let mut out = RelocationImpact::default();
    let from = paths::normalize(raw_from);
    let to = spelled_folders(vault, &paths::normalize(raw_to));
    out.path = to.clone();
    if from == to && vault.exists(&from) {
        out.ok = true;
        out.same = true;
        return (out, Vec::new());
    }
    out.problem = relocation_problem(vault, index, &from, &to);
    if !out.problem.is_ok() {
        return (out, Vec::new());
    }
    out.ok = true;
    // The settings relocate() changes (special folders, the journal template file).
    for s in present_specials_within(vault, &from) {
        out.specials.push(s.special);
    }
    let moves = if with_moves {
        file_moves(vault, &from, &to)
    } else {
        Vec::new()
    };
    (out, moves)
}

/// … and the counts and rewrites of their plan.
pub fn add_relocation_plan(impact: &mut RelocationImpact, plan: &RelocationPlan) {
    impact.links = plan.links();
    impact.tags = plan.tags();
    impact.queries = plan.queries();
    impact.notes = plan.files().len();
    impact.rewrites = plan
        .files()
        .iter()
        .map(|f| PlannedRewrite {
            path: f.path.clone(),
            new_path: f.new_path.clone(),
            before: f.before.clone(),
            after: f.after.clone(),
        })
        .collect();
}

/// … without the planned notes that are not UTF-8: [`relocate`] leaves them as they are (their
/// decoded text written back would lose every byte of a broken character), so they leave the
/// counts and the rewrites [`add_relocation_plan`] added and are listed in `not_utf8`.
pub fn leave_notes_not_utf8(
    vault: &mut Vault,
    impact: &mut RelocationImpact,
    plan: &RelocationPlan,
) {
    for f in plan.files() {
        if holds_utf8(vault, &f.path, &f.before) {
            continue;
        }
        // (As `RelocationPlan::links`, `tags` and `queries` count a note.)
        let links = (f.links + f.queries).saturating_sub(f.query_tags);
        impact.links = impact.links.saturating_sub(links);
        impact.tags = impact.tags.saturating_sub(f.tags + f.query_tags);
        impact.queries = impact.queries.saturating_sub(f.queries);
        impact.notes = impact.notes.saturating_sub(1);
        impact.rewrites.retain(|r| r.path != f.path);
        impact.not_utf8.push(f.new_path.clone());
    }
}

/// What `relocate(from, to)` would do. `index` must hold every note (the CLI builds it whole, the
/// app finishes indexing first).
pub fn relocation_impact(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    from: &str,
    to: &str,
) -> RelocationImpact {
    let (mut out, moves) = relocation_checks(vault, index, from, to, index.is_some());
    if let Some(index) = index
        && out.ok
        && !out.same
    {
        let plan = index.plan_relocation(&moves);
        add_relocation_plan(&mut out, &plan);
        leave_notes_not_utf8(vault, &mut out, &plan);
    }
    out
}

/// A setting of `.brulion/config.json` rebased by [`relocate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RebasedSetting {
    /// As [`SpecialPath::special`].
    pub special: String,
    pub key: String,
    /// The new value.
    pub value: VaultPath,
}

/// What [`relocate`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Relocation {
    /// The new path ("" on failure; `from` itself when it is there already).
    pub path: VaultPath,
    /// When `path` is "".
    pub problem: PathProblem,
    pub folder: bool,
    /// Into another folder (else a rename in place).
    pub moving: bool,
    /// Notes whose links or tags were rewritten (their new paths).
    pub rewritten: Vec<VaultPath>,
    /// Notes left as they are although their links or tags name a moved file (their new paths):
    /// they are not UTF-8, and their decoded text written back would lose every byte of a broken
    /// character.
    pub not_utf8: Vec<VaultPath>,
    /// Settings that followed the move.
    pub rebased: Vec<RebasedSetting>,
    /// The settings could not be saved (`Vault::error_string`).
    pub config_error: String,
}

fn refused_relocation(kind: PathProblemKind, name: &str) -> Relocation {
    Relocation {
        problem: problem(kind, name, ""),
        ..Relocation::default()
    }
}

/// Move or rename `from` to `to` keeping every link and tag (see the module's comment). `index`
/// must hold every note and follow the vault's changes (the planned notes are found where they
/// are after the move). Refused moves change nothing.
pub fn relocate(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    raw_from: &str,
    raw_to: &str,
    source: ChangeSource,
    mut write: Option<WriteText<'_>>,
) -> Relocation {
    let mut out = Relocation::default();
    let from = paths::normalize(raw_from);
    let to = spelled_folders(vault, &paths::normalize(raw_to));
    if from == to && vault.exists(&from) {
        out.folder = vault.stat(&from).is_some_and(|s| s.is_dir);
        out.path = from;
        return out;
    }
    out.problem = relocation_problem(vault, index, &from, &to);
    if !out.problem.is_ok() {
        return out;
    }
    out.folder = vault.stat(&from).is_some_and(|s| s.is_dir);
    out.moving = paths::dirname(&from) != paths::dirname(&to);
    // Every note that links to a moved file must be in the index before the plan asks.
    let (moves, plan) = match index {
        Some(index) => {
            let moves = file_moves(vault, &from, &to);
            let plan = index.plan_relocation(&moves);
            (moves, plan)
        }
        None => (Vec::new(), RelocationPlan::default()),
    };
    if !vault.rename(&from, &to, source) {
        out.problem = problem(PathProblemKind::Failed, "", vault.error_string());
        return out;
    }
    out.path = to.clone();
    // The planned notes, where they are now (also a moved note itself); one write — one history
    // step — each. A note saved since the plan was made gets the plan applied to its text.
    let mut already_rewritten: HashSet<String> = HashSet::new();
    for f in plan.files() {
        let Some(content) = vault.read_text(&f.new_path) else {
            continue;
        };
        let rewritten = plan.rewrite(&f.path, &content);
        if rewritten == content {
            continue;
        }
        // A note that is not UTF-8 is never rewritten (docs/CLI.md "Writing safely"): its text
        // was read with a U+FFFD for every byte of a broken character, and those would be
        // written. It keeps its bytes and is reported; every other note still follows the move.
        if !holds_utf8(vault, &f.new_path, &content) {
            out.not_utf8.push(f.new_path.clone());
            continue;
        }
        let written = match write.as_mut() {
            Some(write) => write(&f.new_path, &rewritten),
            None => vault.write_text(&f.new_path, &rewritten, source),
        };
        if written {
            already_rewritten.insert(f.new_path.clone());
            out.rewritten.push(f.new_path.clone());
        }
    }
    // `.base` YAML files are not indexed as markdown notes, so rewrite their `file.path`,
    // `file.folder`, and `file.inFolder(...)` references directly when a relocation plan exists.
    if index.is_some() && !moves.is_empty() {
        let base_paths: Vec<String> = vault
            .files()
            .into_iter()
            .filter(|f| f.path.to_ascii_lowercase().ends_with(".base"))
            .map(|f| f.path)
            .collect();
        for base_path in base_paths {
            if already_rewritten.contains(&base_path) {
                continue;
            }
            let Some(content) = vault.read_text(&base_path) else {
                continue;
            };
            let rewritten = plan.rewrite(&base_path, &content);
            if rewritten == content {
                continue;
            }
            if !holds_utf8(vault, &base_path, &content) {
                out.not_utf8.push(base_path);
                continue;
            }
            let written = match write.as_mut() {
                Some(write) => write(&base_path, &rewritten),
                None => vault.write_text(&base_path, &rewritten, source),
            };
            if written {
                out.rewritten.push(base_path);
            }
        }
    }
    // Settings naming `from` or a path in it follow it.
    let mut config = vault.config().clone();
    for (i, (key, special)) in SPECIAL_SETTINGS.iter().enumerate() {
        let value = paths::normalize(setting(&config, i));
        if !is_within(&value, &from) {
            continue;
        }
        let moved = format!("{to}{}", &value[from.len()..]);
        *setting_mut(&mut config, i) = moved.clone();
        out.rebased.push(RebasedSetting {
            special: (*special).to_owned(),
            key: (*key).to_owned(),
            value: moved,
        });
    }
    if !out.rebased.is_empty()
        && !same_vault_config(&config, vault.config())
        && !vault.save_config(&config)
    {
        out.config_error = vault.error_string().to_owned();
    }
    out
}

/// [`rename_page`] and [`rename_folder`]: `new_name` is checked as typed, before it is
/// sanitised.
#[allow(clippy::too_many_arguments)]
fn rename_item(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    raw_path: &str,
    new_name: &str,
    is_dir: bool,
    slash_moves: bool,
    source: ChangeSource,
    write: Option<WriteText<'_>>,
) -> Relocation {
    let path = paths::normalize(raw_path);
    if !vault.exists(&path) {
        let shown = if is_dir {
            paths::basename(&path)
        } else {
            paths::page_title(&path)
        };
        return refused_relocation(PathProblemKind::Missing, shown);
    }
    // A name the vault would hide is refused (as for a new folder); a blank one gives no path.
    let hidden = hidden_typed_segment(new_name, is_dir, slash_moves);
    if !hidden.is_empty() {
        return refused_relocation(PathProblemKind::HiddenFolder, &hidden);
    }
    let to = renamed_path(&path, new_name, is_dir, slash_moves);
    if to.is_empty() {
        return refused_relocation(PathProblemKind::NoName, "");
    }
    relocate(vault, index, &path, &to, source, write)
}

/// Rename a page (or attachment) in its folder; `slash_moves`: a "/" in `new_title` moves it (a
/// path from the notebook root, the Rename dialog), else it is sanitised (the page header's
/// title).
pub fn rename_page(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    raw_path: &str,
    new_title: &str,
    slash_moves: bool,
    source: ChangeSource,
    write: Option<WriteText<'_>>,
) -> Relocation {
    rename_item(
        vault,
        index,
        raw_path,
        new_title,
        false,
        slash_moves,
        source,
        write,
    )
}

/// Rename a folder the same way.
pub fn rename_folder(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    raw_path: &str,
    new_name: &str,
    slash_moves: bool,
    source: ChangeSource,
    write: Option<WriteText<'_>>,
) -> Relocation {
    rename_item(
        vault,
        index,
        raw_path,
        new_name,
        true,
        slash_moves,
        source,
        write,
    )
}

/// Move a page, an attachment or a folder into `target_folder` ("" = the notebook root).
pub fn move_path(
    vault: &mut Vault,
    index: Option<&VaultIndex>,
    raw_path: &str,
    target_folder: &str,
    source: ChangeSource,
    write: Option<WriteText<'_>>,
) -> Relocation {
    let path = paths::normalize(raw_path);
    let folder = paths::normalize(target_folder);
    if !vault.exists(&path) {
        return refused_relocation(PathProblemKind::Missing, paths::page_title(&path));
    }
    if !folder.is_empty() {
        let spelled = vault.existing_case(&folder);
        if vault.stat(&spelled).is_some_and(|st| !st.is_dir) {
            return refused_relocation(PathProblemKind::NotAFolder, paths::basename(&folder));
        }
    }
    let name = paths::basename(&path);
    let to = if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    };
    relocate(vault, index, &path, &to, source, write)
}

/// What [`delete_path`] did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeletedPath {
    /// Its path inside `.trash/` (a folder: its top entry); "" on failure.
    pub trash_path: VaultPath,
    pub folder: bool,
    /// Missing or Failed when `trash_path` is "".
    pub problem: PathProblem,
}

/// Move a file or folder to the trash.
pub fn delete_path(vault: &mut Vault, raw_path: &str, source: ChangeSource) -> DeletedPath {
    let path = paths::normalize(raw_path);
    if !vault.exists(&path) {
        return DeletedPath {
            problem: problem(PathProblemKind::Missing, paths::page_title(&path), ""),
            ..DeletedPath::default()
        };
    }
    let before: HashSet<String> = vault.trash().into_iter().map(|f| f.path).collect();
    let mut out = DeletedPath {
        folder: vault.stat(&path).is_some_and(|s| s.is_dir),
        ..DeletedPath::default()
    };
    if !vault.remove(&path, source) {
        out.problem = problem(
            PathProblemKind::Failed,
            paths::page_title(&path),
            vault.error_string(),
        );
        return out;
    }
    // The new entry in the trash: ".trash/<path with a time stamp>" (a folder: its top entry).
    let depth = path.matches('/').count() + 2; // ".trash" + the path's segments
    for f in vault.trash() {
        if before.contains(&f.path) {
            continue;
        }
        out.trash_path = f.path.split('/').take(depth).collect::<Vec<_>>().join("/");
        return out;
    }
    out.trash_path = format!("{TRASH_FOLDER}/{path}");
    out
}

/// Reads every file of `vault` into a fresh index the way the app and the CLI build theirs (the
/// text of the files the index reads, nothing for the others).
pub fn build_index(vault: &mut Vault) -> VaultIndex {
    let mut index = VaultIndex::new(dialect_config(vault.config()));
    for f in vault.files() {
        let text = if reads_text(&f.path) {
            vault.read_text(&f.path).unwrap_or_default()
        } else {
            String::new()
        };
        index.update(&f.path, &text);
    }
    index
}
