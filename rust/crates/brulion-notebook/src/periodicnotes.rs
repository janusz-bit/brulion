//! Weekly and monthly notes in a vault (`periodicnotes.h`, docs/SYNTAX.md §1 "Weekly and monthly
//! notes"): where the note of a period is (also under another letter case of its folder), its
//! starting text from the period's template and creating it — as [`crate::journals`] does for the
//! daily notes. The names themselves: `brulion-periodic`.

use brulion_dates::{Now, UiLocale};
use brulion_markdown::is_encrypted_note_path;
use brulion_markdown::templates::{TemplateVars, apply_template};
use brulion_periodic::{
    Period, PeriodicSettings, date_from_path, folder, path_for, period_end, period_start,
    periodic_note_from_path, template_path,
};
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault, VaultPath};
use jiff::civil::Date;

use crate::journals::{EnsuredJournal, create_unless_there};
use crate::support::on_disk;

/// The file a weekly or monthly note is.
///
/// A writer has to say what it does with an encrypted period before it gets a path: there is none
/// to write plain text to, neither in the encrypted file nor beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum PeriodicNoteFile {
    /// The Markdown file that is there, or the one that will be created ("" when there can be
    /// none).
    Plain(VaultPath),
    /// The period's page is encrypted as a whole.
    Encrypted(EncryptedPeriod),
}

impl PeriodicNoteFile {
    /// The file to open or to name. Never the file to write plain text to: see [`Self::to_write`].
    pub fn to_open(&self) -> &str {
        match self {
            Self::Plain(path) | Self::Encrypted(EncryptedPeriod { path, .. }) => path,
        }
    }

    /// The file plain text may be written to.
    pub fn to_write(self) -> Result<VaultPath, EncryptedPeriod> {
        match self {
            Self::Plain(path) => Ok(path),
            Self::Encrypted(period) => Err(period),
        }
    }
}

/// A week or month whose page is encrypted, met by a writer of plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedPeriod {
    /// Whether this is a weekly or monthly note.
    pub period: Period,
    /// The encrypted file (e.g. `journals/2026-W52.mdenc` or `journals/2026-12.mdenc`).
    pub path: VaultPath,
}

impl std::fmt::Display for EncryptedPeriod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self.period {
            Period::Week => "week",
            Period::Month => "month",
        };
        write!(
            f,
            "the page of this {what} is encrypted ({}); nothing was written",
            self.path
        )
    }
}

impl std::error::Error for EncryptedPeriod {}

/// The period start date of the encrypted periodic note `path`.
pub fn period_of_encrypted(
    period: Period,
    path: &str,
    settings: &PeriodicSettings,
) -> Option<Date> {
    if !is_encrypted_note_path(path) {
        return None;
    }
    let (stem, _) = path.rsplit_once('.')?;
    date_from_path(period, &format!("{stem}.md"), settings)
}

/// The plain note of the period holding `date` under any spelling `date_from_path` accepts that is
/// still present on disk (the configured spelling first); "" when there is none.
fn existing_plain_periodic_note(vault: &Vault, period: Period, date: Date) -> VaultPath {
    let settings = vault.config().periodic();
    let Some(start) = period_start(period, date) else {
        return String::new();
    };
    let folder = folder(period, &settings);
    let preferred = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let in_preferred = |path: &str| preferred.is_empty() || path.starts_with(&preferred);
    let mut found = String::new();
    for f in vault.markdown_files() {
        if date_from_path(period, &f.path, &settings) != Some(start) {
            continue;
        }
        if !on_disk(vault, &f.path) {
            continue;
        }
        if found.is_empty() || (in_preferred(&f.path) && !in_preferred(&found)) {
            found = f.path;
        }
    }
    found
}

/// The encrypted note of `period` holding `date` under any accepted spelling; `plain` is where its
/// plain file would be.
fn encrypted_periodic(
    vault: &Vault,
    period: Period,
    date: Date,
    plain: &str,
    extra_folder: Option<&str>,
) -> Option<EncryptedPeriod> {
    let settings = vault.config().periodic();
    let start = period_start(period, date)?;
    let is_of_period = |path: &str| period_of_encrypted(period, path, &settings) == Some(start);
    // What a scan found, then the folders the period's file may be in as they are on the disk: a
    // file that just arrived is in no list yet, and has the name its own device gave it.
    let listed = vault.files_where(|f| !f.is_dir && is_of_period(&f.path));
    let mut found: Vec<VaultPath> = listed.into_iter().map(|f| f.path).collect();
    found.retain(|path| on_disk(vault, path));
    if found.is_empty() {
        let plain_dir = paths::dirname(plain);
        found = vault.files_on_disk(plain_dir, is_of_period);
        let config_folder = folder(period, &settings);
        if plain_dir != config_folder {
            found.extend(vault.files_on_disk(&config_folder, is_of_period));
        }
        if let Some(extra) = extra_folder
            && extra != plain_dir
            && extra != config_folder
        {
            found.extend(vault.files_on_disk(extra, is_of_period));
        }
    }
    // Several: the name a plain file would have, the configured folder's spelling, else the first.
    let stem = paths::strip_markdown_extension(plain);
    let config_folder = folder(period, &settings);
    let preferred = if config_folder.is_empty() {
        String::new()
    } else {
        format!("{config_folder}/")
    };
    let exact_stem = |path: &str| path.rsplit_once('.').is_some_and(|(s, _)| s == stem);
    let in_preferred = |path: &str| preferred.is_empty() || path.starts_with(&preferred);
    let rank = |path: &str| (!exact_stem(path), !in_preferred(path));
    found.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
    let path = found.into_iter().next()?;
    Some(EncryptedPeriod { period, path })
}

/// The folder of a stale plain entry still listed in `vault.markdown_files()`, if any.
fn stale_plain_folder(vault: &Vault, period: Period, date: Date) -> Option<String> {
    let settings = vault.config().periodic();
    let start = period_start(period, date)?;
    vault
        .markdown_files()
        .into_iter()
        .find(|f| date_from_path(period, &f.path, &settings) == Some(start))
        .map(|f| paths::dirname(&f.path).to_owned())
}

/// The note of the period holding `date`, plain or encrypted: its existing file (also one that
/// just arrived on disk and the vault has not listed yet, or one under another accepted name), else
/// where it will be created. Never writes.
///
/// A period that has both files is its plain one, matching [`crate::journals::day_note`].
pub fn periodic_note(vault: &mut Vault, period: Period, date: Date) -> PeriodicNoteFile {
    let path = path_for(period, date, &vault.config().periodic());
    // (The disk decides: a plain page that was encrypted on another device a moment ago can still
    // be in the vault's list.)
    if path.is_empty() || on_disk(vault, &path) {
        return PeriodicNoteFile::Plain(path);
    }
    let existing = existing_plain_periodic_note(vault, period, date);
    if !existing.is_empty() {
        return PeriodicNoteFile::Plain(existing);
    }
    let extra = stale_plain_folder(vault, period, date);
    match encrypted_periodic(vault, period, date, &path, extra.as_deref()) {
        Some(enc) => {
            if !on_disk(vault, &enc.path) {
                // In a folder spelled in another Unicode form, which the vault finds by its path
                // once it has listed it.
                vault.rescan();
            }
            PeriodicNoteFile::Encrypted(enc)
        }
        None => PeriodicNoteFile::Plain(path),
    }
}

/// The encrypted note of the period whose plain file `path` would be: for a writer that was given
/// a path and is about to create that file. `None` when the file is there or is no period's.
pub fn encrypted_periodic_at(vault: &mut Vault, path: &str) -> Option<EncryptedPeriod> {
    if on_disk(vault, path) {
        return None;
    }
    let settings = vault.config().periodic();
    let found = periodic_note_from_path(path, &settings)?;
    periodic_note(vault, found.period, found.start)
        .to_write()
        .err()
}

/// The note of the period holding `date` under any spelling `date_from_path` or
/// `period_of_encrypted` accepts (a plain file winning when both exist, the configured spelling
/// first); "" when there is none.
pub fn existing_periodic_note(vault: &Vault, period: Period, date: Date) -> VaultPath {
    let existing = existing_plain_periodic_note(vault, period, date);
    if !existing.is_empty() {
        return existing;
    }
    let plain = path_for(period, date, &vault.config().periodic());
    if plain.is_empty() {
        return String::new();
    }
    let extra = stale_plain_folder(vault, period, date);
    encrypted_periodic(vault, period, date, &plain, extra.as_deref())
        .map(|enc| enc.path)
        .unwrap_or_default()
}

/// The note of the period holding `date`: its existing file (plain or encrypted, also one on disk
/// the vault has not listed yet), else where it will be created. Never writes; "" for a date no
/// period holds.
pub fn periodic_file_for(vault: &mut Vault, period: Period, date: Date) -> VaultPath {
    periodic_note(vault, period, date).to_open().to_owned()
}

/// The text a new note of the period starts with: its template (`weekly_template` /
/// `monthly_template`) filled in with `{{date}}` the period's first day (at `now`'s time),
/// `{{end}}` its last day and `{{title}}` the file's name; "" without a template. Never writes.
pub fn new_periodic_text(
    vault: &mut Vault,
    period: Period,
    date: Date,
    now: &Now,
    locale: UiLocale,
) -> String {
    let tpl = template_path(period, &vault.config().periodic());
    let Some(start) = period_start(period, date) else {
        return String::new();
    };
    if tpl.is_empty() || !vault.exists(&tpl) {
        return String::new();
    }
    let Some(text) = vault.read_text(&tpl) else {
        return String::new();
    };
    let file = periodic_file_for(vault, period, date);
    let vars = TemplateVars {
        now: start.to_datetime(now.datetime.time()),
        title: paths::page_title(&file),
        locale,
        end: period_end(period, date),
        variable: None,
    };
    apply_template(&text, &vars).text
}

/// The note of the period holding `date`, created from its template when missing (a note another
/// program creates meanwhile is kept, as [`crate::ensure_journal`]). A period whose page is
/// encrypted gets no plain one beside it.
pub fn ensure_periodic_note(
    vault: &mut Vault,
    period: Period,
    date: Date,
    now: &Now,
    locale: UiLocale,
    source: ChangeSource,
) -> Result<EnsuredJournal, EncryptedPeriod> {
    let path = periodic_note(vault, period, date).to_write()?;
    if path.is_empty() {
        return Ok(EnsuredJournal::default());
    }
    if vault.exists(&path) || on_disk(vault, &path) {
        return Ok(EnsuredJournal {
            path,
            ..EnsuredJournal::default()
        });
    }
    let content = new_periodic_text(vault, period, date, now, locale);
    Ok(create_unless_there(vault, path, &content, source))
}
