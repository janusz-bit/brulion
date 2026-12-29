//! What a command call does with the notebook (`context.cpp`'s `Call::nb`, `vaultPath`, `page`,
//! `lock`, `edit`, `writeJson`, `lineRef`): references resolved to pages, the write lock, edits
//! with their failures turned into errors.
//!
//! The C++ hands a lambda that edits a page the call itself, so it can set an error or add a
//! warning in the middle of an edit. Here the notebook is borrowed from the call while the edit
//! runs, so the lambda gets a [`Diag`] to collect them in; the call takes them over when the edit
//! is over ([`Call::edit`]).

use brulion_dates::{
    NaturalDate, Now, UiLocale, Weekday, iso_date, parse_iso_date, parse_natural_date,
};
use brulion_markdown::{is_encrypted_note_path, journal_date_from_path};
use brulion_notebook::periodicnotes::encrypted_periodic_at;
use brulion_notebook::{
    Current, DayNote, EncryptedDay, ItemRef, Notebook, WriteOptions, WriteResult, WriteStatus,
    day_note, dialect_config, encrypted_day_at, encrypted_note_stem, encrypted_page_at,
    format_line_ref, new_page_path, parse_item_ref, resolve_encrypted_page_link,
    without_md_extension,
};
use brulion_qtjson::{Object, Value};
use brulion_text::split_lines;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::{is_space, nfc, to_lower};
use brulion_vault::{TRASH_FOLDER, Vault};
use jiff::civil::Date;

use crate::context::{Call, push_warning};
use crate::output::unified_diff;
use crate::types::{
    CliError, EXIT_CONFLICT, EXIT_INTERNAL, EXIT_NOT_FOUND, EXIT_UNAVAILABLE, EXIT_USAGE,
};

/// The warnings and the error an edit's function collects (see the module's comment).
#[derive(Debug, Default)]
pub(crate) struct Diag {
    pub warnings: Vec<Value>,
    pub error: Option<CliError>,
}

impl Diag {
    pub fn warn(&mut self, code: &str, message: &str, details: Object) {
        push_warning(&mut self.warnings, code, message, details);
    }

    pub fn set_error(&mut self, exit: i32, code: &str, message: &str, details: Object) {
        self.error = Some(CliError::new(exit, code, message).with_details(details));
    }
}

/// A page reference resolved (docs/CLI.md "References"): `Call::PageRef`.
#[derive(Clone, Debug, Default)]
pub(crate) struct PageRef {
    pub path: String,
    pub exists: bool,
    /// The day, for a daily note.
    pub journal: Option<Date>,
    /// The ref had a line or block part.
    pub item: Option<ItemRef>,
}

/// `QString::trimmed()`.
pub(crate) fn trimmed(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `unicode::nfc(name).toLower()`: how page names are compared.
fn fold_name(name: &str) -> String {
    to_lower(&nfc(name))
}

/// "~/x" → "$HOME/x".
pub(crate) fn expand_home(path: &str, home: &str) -> String {
    if path == "~" || path.starts_with("~/") {
        return format!("{home}{}", &path[1..]);
    }
    path.to_owned()
}

/// A vault path given by the user: refused when outside the notebook, in .brulion/ or .trash/.
/// `root` is the notebook's folder.
pub(crate) fn vault_path_of(raw: &str, root: &str, home: &str) -> Result<String, CliError> {
    exact_vault_path_of(trimmed(raw), root, home)
}

/// [`vault_path_of`] a name that may begin or end with a space.
fn exact_vault_path_of(raw: &str, root: &str, home: &str) -> Result<String, CliError> {
    let mut t = expand_home(raw, home);
    if trimmed(&t).is_empty() {
        return Err(CliError::new(
            EXIT_USAGE,
            "path_required",
            tr!("brulion::cli", "A path is needed"),
        ));
    }
    if t.contains('\0') {
        return Err(CliError::new(
            EXIT_USAGE,
            "bad_path",
            tr!("brulion::cli", "The path contains a NUL character"),
        ));
    }
    if t.starts_with('/') {
        let abs = brulion_qt::clean_path(&t);
        if abs == root {
            return Ok(String::new());
        }
        let below = format!("{root}/");
        let Some(rest) = abs.strip_prefix(&below) else {
            return Err(CliError::new(
                EXIT_USAGE,
                "outside_vault",
                tr!("brulion::cli", "%1 is outside the notebook", abs),
            )
            .detail("path", abs.as_str()));
        };
        t = rest.to_owned();
    }
    let cleaned = brulion_qt::clean_path(&t.replace('\\', "/"));
    if cleaned == ".." || cleaned.starts_with("../") || cleaned.starts_with('/') {
        let shown = trimmed(raw).to_owned();
        return Err(CliError::new(
            EXIT_USAGE,
            "outside_vault",
            tr!("brulion::cli", "%1 is outside the notebook", shown),
        )
        .detail("path", shown.as_str()));
    }
    let mut p = paths::normalize(&cleaned);
    if p == "." {
        p.clear();
    }
    let first = p.split('/').next().unwrap_or("");
    if first == ".brulion" || first == TRASH_FOLDER || (!p.is_empty() && paths::is_ignored(&p)) {
        return Err(CliError::new(
            EXIT_USAGE,
            "ignored_path",
            tr!(
                "brulion::cli",
                "%1 is not a note: .brulion/, .trash/ and other hidden folders are off limits",
                p
            ),
        )
        .detail("path", p.as_str()));
    }
    Ok(p)
}

/// A file of the notebook at `path` on disk, listed by the vault or not (one that just arrived).
/// Never a link to a file or a file in a linked folder the vault does not follow
/// (`Vault::reaches`): those are not the notebook's and may lead anywhere on the disk.
pub(crate) fn is_file_on_disk(vault: &Vault, path: &str) -> bool {
    vault.reaches(path)
        && vault
            .fs()
            .metadata(&vault.absolute_path(path))
            .is_some_and(|m| m.is_file())
}

/// The clock and the language a reference is resolved with.
#[derive(Clone, Debug)]
pub(crate) struct PageEnv {
    pub now: Now,
    pub locale: UiLocale,
    pub week_start: Weekday,
    pub today: Date,
    pub home: String,
}

/// A phrase that is a date and nothing else but spaces around it.
fn date_around(text: &str, found: &NaturalDate) -> bool {
    let before = text.get(..found.start).unwrap_or("x");
    let after = text.get(found.end()..).unwrap_or("x");
    trimmed(before).is_empty() && trimmed(after).is_empty()
}

/// The daily note of `day`, plain or encrypted, or the one it would get.
fn day_ref(vault: &mut Vault, day: Date, item: Option<ItemRef>) -> PageRef {
    match day_note(vault, day) {
        DayNote::Plain(path) => finish(vault, &path, item),
        DayNote::Encrypted(EncryptedDay { path }) => PageRef {
            path,
            exists: true,
            journal: Some(day),
            item,
        },
    }
}

fn finish(vault: &mut Vault, path: &str, item: Option<ItemRef>) -> PageRef {
    let exists = vault.exists(path) || is_file_on_disk(vault, path);
    let journal = if let Some(stem) = encrypted_note_stem(path) {
        journal_date_from_path(&format!("{stem}.md"), &dialect_config(vault.config()))
    } else {
        journal_date_from_path(path, &dialect_config(vault.config()))
    };
    PageRef {
        path: path.to_owned(),
        exists,
        journal,
        item,
    }
}

/// `Call::page`: a vault path, "today" or an ISO date (the daily note), a page name (like
/// [[links]]: a title, a path suffix, an alias; several pages of that name are a conflict),
/// another date phrase when no page has that name, or an item ref. With `must_exist` a missing
/// page is not found; else the path it would get.
pub(crate) fn resolve_page(
    nb: &mut Notebook,
    env: &PageEnv,
    raw: &str,
    must_exist: bool,
    diag: &mut Diag,
) -> Option<PageRef> {
    let t = trimmed(raw);
    if t.is_empty() {
        diag.set_error(
            EXIT_USAGE,
            "ref_required",
            &tr!(
                "brulion::cli",
                "A page is needed: a path, a page name, a date or an item ref"
            ),
            Object::new(),
        );
        return None;
    }
    let Some(item) = parse_item_ref(t) else {
        let mut details = Object::new();
        let examples: Vec<Value> = [
            "Projekty/Dom.md",
            "Dom",
            "today",
            "Dom.md#L12@3f9a01bc",
            "Dom.md#^abc123",
            "((abc123))",
        ]
        .iter()
        .map(|e| Value::from(*e))
        .collect();
        details.insert("examples", examples);
        let shown: String = t.chars().take(200).collect(); // left(200) counts UTF-16 units
        diag.set_error(
            EXIT_USAGE,
            "bad_ref",
            &tr!("brulion::cli", "Not a valid reference: %1", shown),
            details,
        );
        return None;
    };
    let keep = (item.has_line() || item.has_block()).then(|| item.clone());
    if item.page.is_empty() {
        // ^id / ((id)): the block anywhere in the notebook.
        let found = nb.index().block_by_id(&item.block_id);
        let Some(block) = found else {
            let mut details = Object::new();
            details.insert("blockId", item.block_id.as_str());
            diag.set_error(
                EXIT_NOT_FOUND,
                "block_not_found",
                &tr!("brulion::cli", "No block with the id %1", item.block_id),
                details,
            );
            return None;
        };
        return Some(finish(nb.vault(), &block.path, keep));
    }
    let name = item.page.as_str();
    // 1. A path of a file (with or without ".md"; folders as spelled on any letter case).
    let root = nb.root().to_owned();
    let path = match vault_path_of(name, &root, &env.home) {
        Ok(path) => path,
        Err(error) => {
            diag.error = Some(error);
            return None;
        }
    };
    if path.is_empty() {
        diag.set_error(
            EXIT_USAGE,
            "not_a_page",
            &tr!("brulion::cli", "The notebook folder is not a page"),
            Object::new(),
        );
        return None;
    }
    let mut candidates = vec![path.clone()];
    if !paths::is_markdown(&path) {
        candidates.push(format!("{path}.md"));
    }
    for c in &candidates {
        let spelled = nb.vault().existing_case(c);
        if let Some(st) = nb.vault().stat(&spelled)
            && !st.is_dir
        {
            if is_encrypted_note_path(&spelled) {
                return Some(finish(nb.vault(), &spelled, keep));
            }
            if !paths::is_markdown(&spelled) {
                let mut details = Object::new();
                details.insert("path", spelled.as_str());
                diag.set_error(
                    EXIT_USAGE,
                    "not_a_page",
                    &tr!("brulion::cli", "%1 is an attachment, not a page", spelled),
                    details,
                );
                return None;
            }
            return Some(finish(nb.vault(), &spelled, keep));
        }
    }
    if paths::is_markdown(&path) && is_file_on_disk(nb.vault(), &path) {
        return Some(finish(nb.vault(), &path, keep)); // just arrived on disk
    }
    // 2. A day named unmistakably: "today" or "2026-10-15".
    if !name.contains('/') {
        if let Some(iso) = parse_iso_date(trimmed(name)) {
            return Some(day_ref(nb.vault(), iso, keep));
        }
        if trimmed(name).eq_ignore_ascii_case("today") {
            return Some(day_ref(nb.vault(), env.today, keep));
        }
    }
    // Another date phrase ("wczoraj", "w piątek", "Weekend") is a day only when no page has that
    // name: [[Poniedziałek]] opens the page Plan/Poniedziałek.md, so does the ref.
    let mut day: Option<Date> = None;
    if !name.contains('/') {
        let found = parse_natural_date(name, &env.now, env.week_start, env.locale);
        if let Some(found) = found
            && date_around(name, &found)
        {
            day = Some(found.spec.date);
        }
    }
    // 3. A page name as [[links]] read it: a title, or a path suffix ("Projekty/Dom").
    let key = fold_name(trimmed(&without_md_extension(name)));
    let by_suffix = key.contains('/');
    let suffix = format!("/{key}");
    let mut matches: Vec<String> = Vec::new();
    for f in nb.vault().markdown_files() {
        if paths::is_conflict_copy(&f.path) {
            continue;
        }
        let folded = fold_name(if by_suffix {
            paths::strip_markdown_extension(&f.path)
        } else {
            paths::page_title(&f.path)
        });
        if folded == key || (by_suffix && folded.ends_with(&suffix)) {
            matches.push(f.path);
        }
    }
    if matches.len() == 1 {
        let found = matches.remove(0);
        return Some(named(nb, name, &found, day, keep, diag));
    }
    if matches.len() > 1 {
        let mut details = Object::new();
        let list: Vec<Value> = matches.iter().map(|m| Value::from(m.as_str())).collect();
        details.insert("candidates", list);
        diag.set_error(
            EXIT_CONFLICT,
            "ambiguous_ref",
            &tr!(
                "brulion::cli",
                "Several pages are called %1: give the path",
                name
            ),
            details,
        );
        return None;
    }
    // 4. An alias (frontmatter `aliases:`), as links resolve it.
    let resolved = nb.index().resolve_link(name, "");
    if let Some(resolved) = resolved
        && paths::is_markdown(&resolved)
    {
        return Some(named(nb, name, &resolved, day, keep, diag));
    }
    // 4b. An encrypted note of that name (unless the caller asked for a specific missing `.md`
    // path with `must_exist: true`, which reports `page_not_found` just like encrypted daily and
    // periodic notes).
    if (!must_exist || !paths::is_markdown(name))
        && let Some(encrypted) = resolve_encrypted_page_link(nb.vault(), name, "")
    {
        return Some(named(nb, name, &encrypted, day, keep, diag));
    }
    // 5. The day of a date phrase.
    if let Some(day) = day {
        return Some(day_ref(nb.vault(), day, keep));
    }
    if !must_exist {
        let future = new_page_path(nb.vault(), name);
        if !future.is_empty() {
            // The name of a day in the notebook's own form ("24.12.2026"), or its path.
            let day = journal_date_from_path(&future, &dialect_config(nb.vault().config()));
            return Some(match day {
                Some(day) => day_ref(nb.vault(), day, keep),
                None => finish(nb.vault(), &future, keep),
            });
        }
    }
    let suggestions: Vec<Value> = nb
        .index()
        .suggest_pages(name, 5)
        .iter()
        .map(|s| Value::from(&*s.path))
        .collect();
    let mut details = Object::new();
    details.insert("ref", t);
    details.insert("suggestions", suggestions);
    diag.set_error(
        EXIT_NOT_FOUND,
        "page_not_found",
        &tr!("brulion::cli", "No page %1", name),
        details,
    );
    None
}

/// A page found by its name; when the name is also a date phrase, a warning says so.
fn named(
    nb: &mut Notebook,
    name: &str,
    found: &str,
    day: Option<Date>,
    keep: Option<ItemRef>,
    diag: &mut Diag,
) -> PageRef {
    if let Some(day) = day {
        let journal = day_note(nb.vault(), day).to_open().to_owned();
        let date = iso_date(day);
        let mut details = Object::new();
        details.insert("page", found);
        details.insert("date", date.as_str());
        details.insert("journal", journal.as_str());
        diag.warn(
            "ref_also_a_date",
            &tr!(
                "brulion::cli",
                "%1 is the page %2; for the daily note of %3 give the date",
                name,
                found,
                date
            ),
            details,
        );
    }
    finish(nb.vault(), found, keep)
}

/// `Call::lineRef`: "path#L13@hash" of the 0-based `line` of `content`, "" when out of range.
pub(crate) fn line_ref(path: &str, content: &str, line: i64) -> String {
    let lines = split_lines(content);
    match usize::try_from(line) {
        Ok(l) if l < lines.len() => format_line_ref(path, l, lines[l].text),
        _ => String::new(),
    }
}

/// The `io_error` of the note at `path` that is there and cannot be read, and why
/// (`Current::read_error`).
pub(crate) fn unreadable_error(path: &str, reason: &str) -> CliError {
    CliError::new(
        EXIT_INTERNAL,
        "io_error",
        tr!("brulion::cli", "Cannot read %1: %2", path, reason),
    )
    .detail("path", path)
}

impl Call<'_> {
    /// The notebook (opened on first use), or the error is recorded and nothing returned.
    pub(crate) fn nb(&mut self) -> Option<&mut Notebook> {
        match self.ctx.notebook() {
            Ok(notebook) => Some(notebook),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    /// `Notebook::read` of `path`, or nothing with an `io_error` recorded for a note that is there
    /// and cannot be read (`Current::read_error`: permissions, an I/O error, over the read limit).
    /// Such a note is neither missing nor empty: no command reports `page_not_found` for it or
    /// works on an empty text in its place (docs/TAURI.md "Writing a whole note").
    pub(crate) fn read_note(&mut self, path: &str) -> Option<Current> {
        if self.is_encrypted(path) {
            return None;
        }
        let current = self.nb()?.read(path);
        if let Some(reason) = &current.read_error {
            self.error = Some(unreadable_error(path, reason));
            return None;
        }
        Some(current)
    }

    /// What the call's helpers take over from an edit's function.
    pub(crate) fn absorb(&mut self, diag: Diag) {
        for w in diag.warnings {
            if !self.warnings.contains(&w) {
                self.warnings.push(w);
            }
        }
        if let Some(error) = diag.error {
            self.error = Some(error);
        }
    }

    /// A vault path given by the user (see [`vault_path_of`]).
    pub(crate) fn vault_path(&mut self, raw: &str) -> Option<String> {
        let home = self.ctx.env("HOME").unwrap_or_default();
        match vault_path_of(raw, self.ctx.vault_root(), &home) {
            Ok(path) => Some(path),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    /// [`Self::vault_path`] for a file that is taken as it is named: " Plan.md" is another one than
    /// "Plan.md".
    pub(crate) fn exact_vault_path(&mut self, raw: &str) -> Option<String> {
        let home = self.ctx.env("HOME").unwrap_or_default();
        exact_vault_path_of(raw, self.ctx.vault_root(), &home)
            .map_err(|error| self.error = Some(error))
            .ok()
    }

    /// The clock and the language a reference is resolved with.
    fn page_env(&self) -> PageEnv {
        PageEnv {
            now: self.ctx.now(),
            locale: self.ctx.locale(),
            week_start: self.ctx.week_start(),
            today: self.ctx.today(),
            home: self.ctx.env("HOME").unwrap_or_default(),
        }
    }

    /// Whether the note at `path`, or the day, week or month whose plain file `path` would be, is
    /// encrypted: the command has no key to it and ends with `note_encrypted`. Nothing plain is
    /// written into such a page or beside it.
    pub(crate) fn is_encrypted(&mut self, path: &str) -> bool {
        let encrypted = if is_encrypted_note_path(path) {
            path.to_owned()
        } else {
            let Some(nb) = self.nb() else {
                return false;
            };
            let vault = nb.vault();
            if let Some(day) = encrypted_day_at(vault, path) {
                day.path
            } else if let Some(period) = encrypted_periodic_at(vault, path) {
                period.path
            } else if let Some(page) = encrypted_page_at(vault, path) {
                page
            } else {
                return false;
            }
        };
        let mut details = Object::new();
        details.insert("path", encrypted.as_str());
        self.set_error(
            EXIT_CONFLICT,
            "note_encrypted",
            &tr!(
                "brulion::cli",
                "%1 is encrypted: unlock it in the app and read or change it there",
                encrypted
            ),
            details,
        );
        true
    }

    /// [`Self::is_encrypted`] of the daily note of `day`: for a command whose day is written by an
    /// extension, which would answer for it with an error of its own.
    pub(crate) fn is_day_encrypted(&mut self, day: Date) -> bool {
        let Some(nb) = self.nb() else {
            return false;
        };
        let path = day_note(nb.vault(), day).to_open().to_owned();
        self.is_encrypted(&path)
    }

    /// Resolves a page ref (see [`resolve_page`]) for a command that reads or changes the page.
    pub(crate) fn page(&mut self, raw: &str, must_exist: bool) -> Option<PageRef> {
        self.page_to_open(raw, must_exist)
            .filter(|page| !self.is_encrypted(&page.path))
    }

    /// Resolves a page ref for the app to show: a day's encrypted page, too.
    pub(crate) fn page_to_open(&mut self, raw: &str, must_exist: bool) -> Option<PageRef> {
        // The notebook first: opening it reads the week's first day the dates need.
        self.nb()?;
        let env = self.page_env();
        let mut diag = Diag::default();
        let found = {
            let nb = self.nb()?;
            resolve_page(nb, &env, raw, must_exist, &mut diag)
        };
        self.absorb(diag);
        found
    }

    /// Takes the device's write lock for the rest of the call (5: `lock_timeout`).
    pub(crate) fn lock(&mut self) -> bool {
        if self.lock.is_some() {
            return true;
        }
        let Some(nb) = self.nb() else {
            return false;
        };
        match nb.lock(10_000) {
            Ok(lock) => {
                self.lock = Some(lock);
                true
            }
            Err(message) => {
                self.set_error(
                    EXIT_UNAVAILABLE,
                    "lock_timeout",
                    &tr!("brulion::cli", "The notebook is busy: %1", message),
                    Object::new(),
                );
                false
            }
        }
    }

    /// `Notebook::edit` with the lock and the run's dry-run flag; failures become errors.
    /// `edit` gets the file's current text and whether the file exists; `None` refuses (it may
    /// say why in its [`Diag`]).
    pub(crate) fn edit(
        &mut self,
        path: &str,
        mut options: WriteOptions,
        edit: &mut dyn FnMut(&str, bool, &mut Diag) -> Option<String>,
    ) -> Option<WriteResult> {
        if !self.lock() || self.is_encrypted(path) {
            return None;
        }
        options.dry_run = options.dry_run || self.dry_run();
        let mut diag = Diag::default();
        let result = {
            let nb = self.nb()?;
            nb.edit(
                path,
                &mut |current: &str, exists: bool| edit(current, exists, &mut diag),
                &options,
            )
        };
        let own_error = diag.error.is_some();
        self.absorb(diag);
        match result.status {
            WriteStatus::Written | WriteStatus::Unchanged | WriteStatus::DryRun => Some(result),
            WriteStatus::Refused => {
                if !own_error && self.error.is_none() {
                    self.set_error(
                        EXIT_CONFLICT,
                        "refused",
                        &tr!("brulion::cli", "The change cannot be made"),
                        Object::new(),
                    );
                }
                None
            }
            WriteStatus::NotFound => {
                let mut details = Object::new();
                details.insert("path", path);
                self.set_error(
                    EXIT_NOT_FOUND,
                    "page_not_found",
                    &tr!("brulion::cli", "No page %1", path),
                    details,
                );
                None
            }
            WriteStatus::HashMismatch => {
                let mut details = Object::new();
                details.insert("path", path);
                details.insert("expected", options.expect_hash.as_str());
                details.insert("actual", result.hash_before.as_str());
                self.set_error(
                    EXIT_CONFLICT,
                    "hash_mismatch",
                    &tr!(
                        "brulion::cli",
                        "%1 changed since it was read (its hash is not the one expected): read it again",
                        path
                    ),
                    details,
                );
                None
            }
            WriteStatus::Conflict => {
                let mut details = Object::new();
                details.insert("path", path);
                self.set_error(
                    EXIT_CONFLICT,
                    "concurrent_change",
                    &tr!(
                        "brulion::cli",
                        "%1 kept changing while it was written (another program writes it): try again",
                        path
                    ),
                    details,
                );
                None
            }
            WriteStatus::Encoding => {
                let mut details = Object::new();
                details.insert("path", path);
                self.set_error(
                    EXIT_CONFLICT,
                    "unsupported_encoding",
                    &tr!(
                        "brulion::cli",
                        "%1 is not UTF-8: it is not changed, so no byte of it gets lost",
                        path
                    ),
                    details,
                );
                None
            }
            WriteStatus::Failed => {
                let mut details = Object::new();
                details.insert("path", path);
                self.set_error(
                    EXIT_INTERNAL,
                    "io_error",
                    &tr!("brulion::cli", "Could not write %1: %2", path, result.error),
                    details,
                );
                None
            }
        }
    }

    /// `{path, changed, created, hashBefore, hashAfter, dryRun?, diff?}` of a write.
    pub(crate) fn write_json(&self, r: &WriteResult) -> Object {
        let mut o = Object::new();
        o.insert("path", r.path.as_str());
        o.insert("changed", r.status == WriteStatus::Written);
        o.insert("created", r.created);
        o.insert("hashBefore", r.hash_before.as_str());
        o.insert(
            "hashAfter",
            if r.status == WriteStatus::DryRun {
                ""
            } else {
                r.hash_after.as_str()
            },
        );
        if r.status == WriteStatus::DryRun {
            o.insert("dryRun", true);
        }
        if r.status == WriteStatus::DryRun
            || (self.ctx.globals.diff && r.status == WriteStatus::Written)
        {
            o.insert("diff", unified_diff(&r.before, &r.after, &r.path, ""));
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_paths_stay_in_the_notebook() {
        let ok = [
            ("Projekty/Dom.md", "Projekty/Dom.md"),
            ("  Dom  ", "Dom"),
            ("./Dom.md", "Dom.md"),
            ("/n/Projekty/Dom.md", "Projekty/Dom.md"),
            ("/n", ""),
            ("a\\b.md", "a/b.md"),
            ("Zażółć/gęślą.md", "Zażółć/gęślą.md"),
        ];
        for (raw, want) in ok {
            assert_eq!(
                vault_path_of(raw, "/n", "/h").as_deref(),
                Ok(want),
                "{raw:?}"
            );
        }
        let refused = [
            ("", "path_required"),
            ("a\0b", "bad_path"),
            ("/etc/passwd", "outside_vault"),
            ("/nn/x.md", "outside_vault"),
            ("../x.md", "outside_vault"),
            ("a/../../x.md", "outside_vault"),
            ("~/x.md", "outside_vault"),
            (".brulion/config.json", "ignored_path"),
            (".trash/x.md", "ignored_path"),
            (".git/hooks/x.md", "ignored_path"),
        ];
        for (raw, code) in refused {
            let error = vault_path_of(raw, "/n", "/h").expect_err(raw);
            assert_eq!(error.code, code, "{raw:?}");
            assert_eq!(error.exit, 2, "{raw:?}");
        }
        // "~/…" is the home folder's: inside the notebook when the notebook is there.
        assert_eq!(
            vault_path_of("~/Notatki/x.md", "/h/Notatki", "/h").as_deref(),
            Ok("x.md")
        );
    }

    #[test]
    fn line_refs_hash_the_line() {
        let text = "- a\n- żółw\n";
        let reference = line_ref("Dom.md", text, 1);
        assert!(reference.starts_with("Dom.md#L2@"), "{reference}");
        assert_eq!(reference.len(), "Dom.md#L2@".len() + 8);
        assert_eq!(line_ref("Dom.md", text, 7), "");
        assert_eq!(line_ref("Dom.md", text, -1), "");
        // The same line gives the same ref, another text another one.
        assert_eq!(reference, line_ref("Dom.md", "x\n- żółw\n", 1));
        assert_ne!(reference, line_ref("Dom.md", "- a\n- żółw!\n", 1));
    }

    #[test]
    fn a_diag_collects_once() {
        let mut diag = Diag::default();
        diag.warn("moved", "The line moved", Object::new());
        diag.warn("moved", "The line moved", Object::new());
        assert_eq!(diag.warnings.len(), 1);
        diag.set_error(3, "line_not_found", "No line", Object::new());
        assert_eq!(diag.error.as_ref().map(|e| e.exit), Some(3));
    }
}
