//! Weekly and monthly notes in a vault (`periodicnotes.h`, docs/SYNTAX.md §1 "Weekly and monthly
//! notes"): where the note of a period is (also under another letter case of its folder), its
//! starting text from the period's template and creating it — as [`crate::journals`] does for the
//! daily notes. The names themselves: `brulion-periodic`.

use brulion_dates::{Now, UiLocale};
use brulion_markdown::templates::{TemplateVars, apply_template};
use brulion_periodic::template_path;
use brulion_periodic::{Period, date_from_path, folder, path_for, period_end, period_start};
use brulion_util::paths;
use brulion_vault::{ChangeSource, Vault, VaultPath};
use jiff::civil::Date;

use crate::journals::{EnsuredJournal, create_unless_there};
use crate::support::on_disk;

/// The note of the period holding `date` under any spelling `date_from_path` accepts (the folder
/// in another letter case), the configured spelling first; "" when there is none.
pub fn existing_periodic_note(vault: &Vault, period: Period, date: Date) -> VaultPath {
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
        if found.is_empty() || (in_preferred(&f.path) && !in_preferred(&found)) {
            found = f.path;
        }
    }
    found
}

/// The note of the period holding `date`: its existing file (also one on disk the vault has not
/// listed yet), else where it will be created. Never writes; "" for a date no period holds.
pub fn periodic_file_for(vault: &mut Vault, period: Period, date: Date) -> VaultPath {
    let path = path_for(period, date, &vault.config().periodic());
    if path.is_empty() {
        return String::new();
    }
    if vault.exists(&path) || on_disk(vault, &path) {
        return path;
    }
    let existing = existing_periodic_note(vault, period, date);
    if existing.is_empty() { path } else { existing }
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
/// program creates meanwhile is kept, as [`crate::ensure_journal`]).
pub fn ensure_periodic_note(
    vault: &mut Vault,
    period: Period,
    date: Date,
    now: &Now,
    locale: UiLocale,
    source: ChangeSource,
) -> EnsuredJournal {
    let path = periodic_file_for(vault, period, date);
    if path.is_empty() {
        return EnsuredJournal::default();
    }
    if vault.exists(&path) || on_disk(vault, &path) {
        return EnsuredJournal {
            path,
            ..EnsuredJournal::default()
        };
    }
    let content = new_periodic_text(vault, period, date, now, locale);
    create_unless_there(vault, path, &content, source)
}
