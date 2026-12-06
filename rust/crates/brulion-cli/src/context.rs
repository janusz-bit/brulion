//! The state of a run and of one command call (`context.cpp`, `cli_p.h`'s `Context` and `Call`).
//!
//! What waits for the notebook (docs/RUST.md, Phase 6): the notebook itself is behind
//! [`NotebookOpener`] / [`Notebook`], traits the `brulion-notebook` port will implement (the
//! C++'s `notebook::Notebook`: pages, references, edits with the device's write lock, the index);
//! the app's settings file, QSettings' INI dialect, behind [`Settings`] (`brulion-qsettings` is
//! not merged). Neither has an implementation here, so a command that needs the notebook gets
//! `not_ported`, and the language and the notebook's folder come from the options and the
//! environment alone.

use std::fmt;

use brulion_dates::{
    DateSpec, NaturalDate, Now, UiLocale, Weekday, parse_date_spec, parse_iso_date,
    parse_natural_date, strip_natural_date, ui_language, ui_locale_or,
};
use brulion_qt::{clean_path, from_utf8, string_to_i32};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use crate::registry::{Command, option_name};
use crate::types::{CliError, CommandResult, EXIT_PARSE, EXIT_UNAVAILABLE, Globals};

/// What runs a command (`Handler`).
pub type Handler = fn(&mut Call<'_>) -> CommandResult;

/// The app's settings file, read only (never written by the CLI): the C++ reads
/// `QSettings(IniFormat, UserScope, "Brulion[-profile]", "Brulion")`.
///
/// TODO(Phase 6): the INI reader (`brulion-qsettings`, branch `t3/rust-port-ipc-settings`) is the
/// implementation; until it is merged the CLI sees no settings ([`NoSettings`]): the app's
/// language setting `ui/language`, the current notebook `vaults/current`, the recent ones
/// `vaults/recent` and `vaults/followOutsideLinks` all answer "not set".
pub trait Settings {
    /// The value of `key` ("ui/language", "vaults/current") as text.
    fn value(&self, key: &str) -> Option<String>;
}

/// No settings file: every key is missing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoSettings;

impl Settings for NoSettings {
    fn value(&self, _key: &str) -> Option<String> {
        None
    }
}

/// How the notebook is opened (`notebook::Notebook::Options`, the parts the CLI sets).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NotebookOptions {
    /// The device's state folder ("" = none: no history).
    pub state_dir: String,
    /// The MCP server keeps the notebook watched.
    pub watch: bool,
    /// The version history's reason for every write: "cli".
    pub history_reason: String,
    /// The app's setting `vaults/followOutsideLinks`.
    pub follow_outside_links: bool,
    /// `--now` as written ("" = the real clock).
    pub fixed_now: String,
}

/// An opened notebook. TODO(Phase 6): the `brulion-notebook` port's `Notebook` is what a handler
/// asks for (pages, references, edits, the index); this trait only names the seam.
pub trait Notebook {
    /// The notebook's folder.
    fn root(&self) -> &str;
}

/// Opens notebooks: the host's (the `brulion-notebook` port's) implementation.
pub trait NotebookOpener {
    /// Opens the notebook at `root`, or says why not (`vault_missing`, `vault_not_a_folder`,
    /// `vault_unavailable`, exit 5).
    fn open(&self, root: &str, options: &NotebookOptions) -> Result<Box<dyn Notebook>, CliError>;
}

/// The environment variables of a run (a function so tests need not touch the process's).
pub type Environment = Box<dyn Fn(&str) -> Option<String>>;

/// Standard input, read once when a command asks for it.
pub type StdinSource = Box<dyn FnMut() -> Vec<u8>>;

/// The state of a run (one process; the MCP server keeps it for all its calls).
pub struct Context {
    pub globals: Globals,
    /// The MCP server: the notebook stays open and watched.
    pub serving: bool,
    pub program: String,
    /// Standard input had bytes that were not valid UTF-8 (they were replaced).
    pub stdin_invalid_utf8: bool,
    settings: Box<dyn Settings>,
    environment: Environment,
    opener: Option<Box<dyn NotebookOpener>>,
    notebook: Option<Box<dyn Notebook>>,
    stdin_source: StdinSource,
    stdin: Option<String>,
    root: String,
    source: String,
}

impl fmt::Debug for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Context")
            .field("globals", &self.globals)
            .field("serving", &self.serving)
            .field("program", &self.program)
            .field("root", &self.root)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl Default for Context {
    fn default() -> Self {
        Context::new()
    }
}

impl Context {
    /// A context over the process's environment and standard input, without settings or a
    /// notebook.
    pub fn new() -> Self {
        Context {
            globals: Globals::default(),
            serving: false,
            program: "brulion-cli".to_owned(),
            stdin_invalid_utf8: false,
            settings: Box::new(NoSettings),
            environment: Box::new(|name| std::env::var(name).ok()),
            opener: None,
            notebook: None,
            stdin_source: Box::new(|| {
                let mut bytes = Vec::new();
                let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut bytes);
                bytes
            }),
            stdin: None,
            root: String::new(),
            source: String::new(),
        }
    }

    /// The app's settings (see [`Settings`]).
    pub fn with_settings(mut self, settings: Box<dyn Settings>) -> Self {
        self.settings = settings;
        self
    }

    /// The environment variables (tests).
    pub fn with_environment(mut self, environment: Environment) -> Self {
        self.environment = environment;
        self
    }

    /// Opens notebooks with `opener`.
    pub fn with_opener(mut self, opener: Box<dyn NotebookOpener>) -> Self {
        self.opener = Some(opener);
        self
    }

    /// Standard input from `source` (tests, the MCP server).
    pub fn with_stdin_source(mut self, source: StdinSource) -> Self {
        self.stdin_source = source;
        self
    }

    /// A fixed text instead of the real standard input.
    pub fn set_stdin(&mut self, text: &str) {
        self.stdin = Some(text.to_owned());
    }

    /// An environment variable.
    pub fn env(&self, name: &str) -> Option<String> {
        // `--profile` stands for BRULION_PROFILE (the C++ sets the variable; a Rust program does
        // not change its environment).
        if name == "BRULION_PROFILE" && !self.globals.profile.is_empty() {
            return Some(self.globals.profile.clone());
        }
        (self.environment)(name)
    }

    /// The clock: `--now` ("YYYY-MM-DD HH:mm", local time), else the real one.
    pub fn now(&self) -> Now {
        if let Some(fixed) = parse_fixed_now(&self.globals.now) {
            return Now::new(fixed, TimeZone::system());
        }
        let zone = TimeZone::system();
        Now::new(zone.to_datetime(jiff::Timestamp::now()), zone)
    }

    /// Today's date.
    pub fn today(&self) -> Date {
        self.now().date()
    }

    /// The language of note content: `--lang`, else the app's setting `ui/language`, else (never
    /// chosen) English, as the app (`dates::uiLanguage()`).
    pub fn language(&self) -> String {
        if !self.globals.lang.is_empty() {
            return self.globals.lang.clone();
        }
        ui_language(&self.settings_value("ui/language")).to_owned()
    }

    pub fn locale(&self) -> UiLocale {
        ui_locale_or(&self.language())
    }

    /// The first day of the week: the notebook's setting, Monday without a notebook.
    ///
    /// TODO(Phase 6): `vault().config().weekStartsOn` once the notebook is behind the seam.
    pub fn week_start(&self) -> Weekday {
        Weekday::Monday
    }

    /// A value of the app's settings, as text ("" when not set).
    pub fn settings_value(&self, key: &str) -> String {
        self.settings.value(key).unwrap_or_default()
    }

    /// The app's data folder (`QStandardPaths::AppDataLocation`: `$XDG_DATA_HOME/Brulion`, else
    /// `~/.local/share/Brulion`, with the profile's organisation name as the C++ app has it).
    pub fn app_data_dir(&self) -> String {
        let base = match self.env("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
            Some(dir) => dir,
            None => format!("{}/.local/share", self.env("HOME").unwrap_or_default()),
        };
        let organization = match self.env("BRULION_PROFILE") {
            Some(profile) if is_valid_profile_name(&profile) => format!("Brulion-{profile}"),
            _ => "Brulion".to_owned(),
        };
        format!("{base}/{organization}/Brulion")
    }

    /// Finds the notebook folder (`--vault`, `BRULION_VAULT`, the app's current notebook) and
    /// checks it is a folder.
    ///
    /// TODO(Phase 6): the C++ also skips the app's documentation notebook
    /// (`notebook::docsNotebookLanguage`) and falls back to the last other recent notebook; that
    /// needs the notebook port and the recent list (`vaults/recent`).
    pub fn resolve_vault(&mut self) -> Result<(), CliError> {
        if !self.root.is_empty() {
            return Ok(());
        }
        let (path, source) = if !self.globals.vault.trim().is_empty() {
            (self.globals.vault.clone(), "option")
        } else if let Some(env) = self
            .env("BRULION_VAULT")
            .filter(|value| !value.trim().is_empty())
        {
            (env, "environment")
        } else {
            (self.settings_value("vaults/current"), "settings")
        };
        self.source = source.to_owned();
        if path.trim().is_empty() {
            return Err(CliError::new(
                EXIT_UNAVAILABLE,
                "no_vault",
                tr!(
                    "brulion::cli",
                    "No notebook: give --vault <folder>, set BRULION_VAULT, or open a notebook in the app"
                ),
            ));
        }
        let root = clean_path(&self.absolute_file_path(&self.expand_home(path.trim())));
        match std::fs::metadata(&root) {
            Err(_) => Err(CliError::new(
                EXIT_UNAVAILABLE,
                "vault_missing",
                tr!(
                    "brulion::cli",
                    "The notebook folder %1 does not exist (brulion-cli init <folder> creates one)",
                    root
                ),
            )
            .detail("path", root.as_str())
            .detail("source", self.source.as_str())),
            Ok(info) if !info.is_dir() => Err(CliError::new(
                EXIT_UNAVAILABLE,
                "vault_not_a_folder",
                tr!("brulion::cli", "%1 is not a folder", root),
            )
            .detail("path", root.as_str())
            .detail("source", self.source.as_str())),
            Ok(_) => {
                self.root = root;
                Ok(())
            }
        }
    }

    /// The notebook's folder (after [`Self::resolve_vault`]).
    pub fn vault_root(&self) -> &str {
        &self.root
    }

    /// Where the notebook was named: "option", "environment" or "settings".
    pub fn vault_source(&self) -> &str {
        &self.source
    }

    /// The device's state folder: none with `--no-history`, the one named with `--state-dir`.
    ///
    /// TODO(Phase 6): without either, `notebook::deviceStatePath(appDataDir, root)`.
    pub fn state_dir(&self) -> String {
        if self.globals.no_history {
            return String::new();
        }
        if !self.globals.state_dir.trim().is_empty() {
            return clean_path(
                &self.absolute_file_path(&self.expand_home(self.globals.state_dir.trim())),
            );
        }
        String::new()
    }

    /// The opened notebook (opened on first use): the opener's, or `not_ported` without one.
    pub fn notebook(&mut self) -> Result<&dyn Notebook, CliError> {
        if self.notebook.is_none() {
            self.resolve_vault()?;
            let Some(opener) = self.opener.as_ref() else {
                return Err(not_ported_notebook());
            };
            let options = NotebookOptions {
                state_dir: self.state_dir(),
                watch: self.serving,
                history_reason: "cli".to_owned(),
                follow_outside_links: matches!(
                    self.settings_value("vaults/followOutsideLinks").as_str(),
                    "true" | "1"
                ),
                fixed_now: self.globals.now.clone(),
            };
            self.notebook = Some(opener.open(&self.root, &options)?);
        }
        match self.notebook.as_deref() {
            Some(notebook) => Ok(notebook),
            None => Err(not_ported_notebook()),
        }
    }

    /// Closes the notebook (the MCP server, between runs).
    pub fn close_notebook(&mut self) {
        self.notebook = None;
    }

    /// Standard input as text, read once. Invalid UTF-8 is replaced
    /// ([`Self::stdin_invalid_utf8`]); a leading byte order mark goes.
    pub fn read_stdin(&mut self) -> String {
        if let Some(text) = &self.stdin {
            return text.clone();
        }
        let bytes = (self.stdin_source)();
        let mut text = from_utf8(&bytes);
        self.stdin_invalid_utf8 = text.as_bytes() != bytes.as_slice();
        if let Some(rest) = text.strip_prefix('\u{feff}') {
            text = rest.to_owned();
        }
        self.stdin = Some(text.clone());
        text
    }

    /// "~/x" → "$HOME/x".
    fn expand_home(&self, path: &str) -> String {
        if path == "~" || path.starts_with("~/") {
            return format!("{}{}", self.env("HOME").unwrap_or_default(), &path[1..]);
        }
        path.to_owned()
    }

    /// `QFileInfo::absoluteFilePath()`: relative to the working folder.
    pub(crate) fn absolute_file_path(&self, path: &str) -> String {
        if path.starts_with('/') {
            return path.to_owned();
        }
        let cwd = std::env::current_dir()
            .map(|dir| dir.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{cwd}/{path}")
    }
}

/// What a command that needs the notebook says while the notebook is not behind the seam.
pub(crate) fn not_ported_notebook() -> CliError {
    CliError::new(
        crate::types::EXIT_INTERNAL,
        "not_ported",
        tr!(
            "brulion::cli",
            "This build of brulion-cli cannot open a notebook yet (the notebook is not ported to Rust)"
        ),
    )
}

/// `^[A-Za-z0-9_-]{1,32}$` (`ipc::isValidProfileName`; PCRE's `$` also stands before a final
/// line feed).
pub fn is_valid_profile_name(name: &str) -> bool {
    let name = name.strip_suffix('\n').unwrap_or(name);
    (1..=32).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `QDateTime::fromString(text, "yyyy-MM-dd HH:mm")`: exactly that shape, a real date, an hour
/// 00–23 and a minute 00–59.
pub fn parse_fixed_now(text: &str) -> Option<DateTime> {
    let b = text.as_bytes();
    if b.len() != 16 || b[4] != b'-' || b[7] != b'-' || b[10] != b' ' {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| b[range].iter().all(u8::is_ascii_digit);
    let shaped = digits(0..4) && digits(5..7) && digits(8..10);
    if !shaped {
        return None;
    }
    let (year, month, day) = brulion_qt::date_from_iso(text.get(..10)?)?;
    let (hour, minute) = brulion_qt::time_from_hh_mm(text.get(11..)?)?;
    let date = Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()?;
    let time = Time::new(i8::try_from(hour).ok()?, i8::try_from(minute).ok()?, 0, 0).ok()?;
    Some(DateTime::from_parts(date, time))
}

/// One command being run: its arguments, its warnings, the helpers commands share (`Call`).
pub struct Call<'a> {
    pub ctx: &'a mut Context,
    pub cmd: &'static Command,
    pub args: Object,
    pub warnings: Vec<Value>,
    /// Set by a helper that failed (it returned nothing); [`Call::failed`] turns it into the
    /// result.
    pub error: Option<CliError>,
}

impl fmt::Debug for Call<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("cmd", &self.cmd.def.id)
            .field("args", &self.args)
            .finish_non_exhaustive()
    }
}

impl<'a> Call<'a> {
    pub fn new(ctx: &'a mut Context, cmd: &'static Command, args: Object) -> Self {
        Call {
            ctx,
            cmd,
            args,
            warnings: Vec::new(),
            error: None,
        }
    }

    // ---- arguments

    /// An argument as text (a number as its digits), "" when missing.
    pub fn str(&self, name: &str) -> String {
        let v = self.args.value(name);
        if v.is_double() {
            v.to_integer().to_string()
        } else {
            v.to_qstring()
        }
    }

    /// Was the argument given (and not an empty text)?
    pub fn has(&self, name: &str) -> bool {
        match self.args.value(name) {
            Value::Undefined => false,
            Value::String(text) => !text.as_str().is_empty(),
            _ => true,
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        self.args.value(name).to_bool()
    }

    /// An integer argument; a whole number of 64 bits is saturated to an `i32`, never wrapped.
    pub fn integer(&self, name: &str, fallback: i32) -> i32 {
        let v = self.args.value(name);
        if v.is_double() {
            return i32::try_from(
                v.to_integer()
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)),
            )
            .unwrap_or(fallback);
        }
        string_to_i32(&v.to_qstring()).unwrap_or(fallback)
    }

    /// A Text argument, or standard input with `--stdin`; "" when neither.
    pub fn text(&mut self, name: &str) -> String {
        let from_stdin = self.ctx.globals.stdin_text
            && self
                .cmd
                .def
                .args
                .iter()
                .any(|a| a.name == name && a.from_stdin);
        if !from_stdin {
            return self.str(name);
        }
        let text = self.ctx.read_stdin();
        if self.ctx.stdin_invalid_utf8 {
            self.warn(
                "stdin_invalid_utf8",
                &tr!(
                    "brulion::cli",
                    "Standard input was not valid UTF-8: invalid bytes were replaced"
                ),
                Object::new(),
            );
        }
        text
    }

    pub fn dry_run(&self) -> bool {
        self.ctx.globals.dry_run
    }

    // ---- results

    pub fn ok(&self, value: impl Into<Value>, text: &str) -> CommandResult {
        CommandResult {
            value: value.into(),
            text: text.to_owned(),
            ..CommandResult::default()
        }
    }

    pub fn fail(&self, exit: i32, code: &str, message: &str, details: Object) -> CommandResult {
        CommandResult::failure(CliError::new(exit, code, message).with_details(details))
    }

    /// The error a helper recorded (else "internal").
    pub fn failed(&self) -> CommandResult {
        CommandResult::failure(self.error.clone().unwrap_or_else(|| {
            CliError::new(
                crate::types::EXIT_INTERNAL,
                "internal",
                tr!("brulion::cli", "Something went wrong"),
            )
        }))
    }

    /// Records an error for [`Self::failed`] and lets a helper return nothing.
    pub fn set_error(&mut self, exit: i32, code: &str, message: &str, details: Object) {
        self.error = Some(CliError::new(exit, code, message).with_details(details));
    }

    /// Adds a warning (once: the same warning twice is one).
    pub fn warn(&mut self, code: &str, message: &str, details: Object) {
        let mut w = Object::new();
        w.insert("code", code);
        w.insert("message", message);
        if !details.is_empty() {
            w.insert("details", details);
        }
        let w = Value::Object(w);
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    // ---- dates

    /// A day: "" = today, an ISO date or a date phrase (Polish, English, German).
    pub fn date(&mut self, phrase: &str) -> Option<Date> {
        let t = phrase.trim();
        if t.is_empty() {
            return Some(self.ctx.today());
        }
        if let Some(iso) = parse_iso_date(t) {
            return Some(iso);
        }
        let found =
            parse_natural_date(t, &self.ctx.now(), self.ctx.week_start(), self.ctx.locale());
        if let Some(found) = found
            && surrounded_by_spaces(t, &found)
        {
            return Some(found.spec.date); // a date with nothing but spaces around it
        }
        let mut examples = Vec::new();
        for e in ["dziś", "wczoraj", "w piątek", "2026-10-15", "next monday"] {
            examples.push(Value::from(e));
        }
        let mut details = Object::new();
        details.insert("phrase", t);
        details.insert("examples", examples);
        self.set_error(
            EXIT_PARSE,
            "date_not_understood",
            &tr!("brulion::cli", "Not a date: %1", t),
            details,
        );
        None
    }

    /// A date with an optional time ("jutro 9:00", "2026-10-15 18:30"); a time-only phrase is
    /// today or tomorrow. Words that are no date make a warning.
    pub fn date_spec(&mut self, phrase: &str, arg_name: &str) -> Option<DateSpec> {
        let t = phrase.trim();
        if let Some(spec) = parse_date_spec(t) {
            return Some(spec);
        }
        let found =
            parse_natural_date(t, &self.ctx.now(), self.ctx.week_start(), self.ctx.locale());
        let Some(found) = found else {
            let mut examples = Vec::new();
            for e in [
                "jutro 9:00",
                "w piątek o 18",
                "2026-10-15 09:00",
                "tomorrow 6pm",
            ] {
                examples.push(Value::from(e));
            }
            let mut details = Object::new();
            details.insert("argument", arg_name);
            details.insert("phrase", t);
            details.insert("examples", examples);
            self.set_error(
                EXIT_PARSE,
                "date_not_understood",
                &tr!("brulion::cli", "Not a date: %1", t),
                details,
            );
            return None;
        };
        let ignored = strip_natural_date(t, &found).trim().to_owned();
        if !ignored.is_empty() {
            let mut details = Object::new();
            details.insert("argument", arg_name);
            details.insert("ignored", ignored.as_str());
            let option = option_name(arg_name);
            self.warn(
                "ignored_words",
                &tr!(
                    "brulion::cli",
                    "Words that are no date were ignored in %1: %2",
                    option,
                    ignored
                ),
                details,
            );
        }
        Some(found.spec)
    }
}

/// A phrase that is a date and nothing else but spaces around it.
fn surrounded_by_spaces(text: &str, found: &NaturalDate) -> bool {
    let before = text.get(..found.start).unwrap_or("x");
    let after = text.get(found.end()..).unwrap_or("x");
    before.trim().is_empty() && after.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::registry::find_command;
    use crate::types::EXIT_PARSE;

    struct MapSettings(HashMap<&'static str, &'static str>);

    impl Settings for MapSettings {
        fn value(&self, key: &str) -> Option<String> {
            self.0.get(key).map(|v| (*v).to_owned())
        }
    }

    fn no_env() -> Environment {
        Box::new(|_| None)
    }

    #[test]
    fn the_fixed_clock() {
        let rows: &[(&str, bool)] = &[
            ("2026-10-14 10:30", true),
            ("2026-02-29 10:30", false), // 2026 is no leap year
            ("2028-02-29 00:00", true),
            ("2026-10-14 24:00", false),
            ("2026-10-14 10:60", false),
            ("2026-10-14T10:30", false),
            ("2026-10-14 10:30:00", false),
            ("2026-1-14 10:30", false),
            ("2026/10/14 10:30", false),
            ("2026", false),
            ("", false),
            ("żółw żółw żółwżółw", false),
        ];
        for &(text, valid) in rows {
            assert_eq!(parse_fixed_now(text).is_some(), valid, "{text:?}");
        }
        let fixed = parse_fixed_now("2026-10-14 10:30").expect("valid");
        assert_eq!((fixed.hour(), fixed.minute()), (10, 30));
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.now = "2026-10-14 10:30".to_owned();
        assert_eq!(ctx.now().datetime, fixed);
        assert_eq!(ctx.today().to_string(), "2026-10-14");
    }

    #[test]
    fn profile_names() {
        for name in ["zrzuty", "A_b-9", "x", &"a".repeat(32), "name\n"] {
            assert!(is_valid_profile_name(name), "{name:?}");
        }
        for name in ["", "../Brulion", "a b", "żółw", &"a".repeat(33), "a\nb"] {
            assert!(!is_valid_profile_name(name), "{name:?}");
        }
    }

    #[test]
    fn language_from_the_options_then_the_settings() {
        let settings = MapSettings(HashMap::from([("ui/language", "pl")]));
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_settings(Box::new(settings));
        assert_eq!(ctx.language(), "pl");
        ctx.globals.lang = "de".to_owned();
        assert_eq!(ctx.language(), "de");
        // Never chosen: English.
        let ctx = Context::new().with_environment(no_env());
        assert_eq!(ctx.language(), "en");
        assert_eq!(ctx.week_start(), Weekday::Monday);
    }

    #[test]
    fn the_notebook_is_found_from_the_option_the_environment_or_the_settings() {
        let temp = std::env::temp_dir()
            .to_string_lossy()
            .trim_end_matches('/')
            .to_owned();
        // The option wins.
        let mut ctx = Context::new().with_environment(Box::new(|name| {
            (name == "BRULION_VAULT").then(|| "/nie/ma".to_owned())
        }));
        ctx.globals.vault = temp.clone();
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_root(), temp);
        assert_eq!(ctx.vault_source(), "option");
        // The environment next.
        let value = temp.clone();
        let mut ctx = Context::new().with_environment(Box::new(move |name| {
            (name == "BRULION_VAULT").then(|| value.clone())
        }));
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_source(), "environment");
        // Then the app's current notebook.
        let settings = MapSettings(HashMap::from([(
            "vaults/current",
            Box::leak(temp.clone().into_boxed_str()) as &'static str,
        )]));
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_settings(Box::new(settings));
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_source(), "settings");
        // A path is cleaned and a file is no notebook.
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.vault = format!("{temp}/./");
        ctx.resolve_vault().expect("exists");
        assert_eq!(ctx.vault_root(), temp);
        let file = std::env::temp_dir().join(format!("brulion-cli-file-{}", std::process::id()));
        std::fs::write(&file, "x").expect("a file");
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.vault = file.to_string_lossy().into_owned();
        let error = ctx.resolve_vault().expect_err("a file");
        assert_eq!(error.code, "vault_not_a_folder");
        assert_eq!(error.exit, EXIT_UNAVAILABLE);
        let _ = std::fs::remove_file(file);
        // "~/…" is the home folder's.
        let mut ctx = Context::new().with_environment(Box::new(|name| {
            (name == "HOME").then(|| "/nie/ma/domu".to_owned())
        }));
        ctx.globals.vault = "~/Notatki".to_owned();
        let error = ctx.resolve_vault().expect_err("no such folder");
        assert_eq!(error.code, "vault_missing");
        assert_eq!(
            error.details.value("path").to_qstring(),
            "/nie/ma/domu/Notatki"
        );
        // Nothing named: no_vault. Without an opener the notebook cannot be opened.
        let mut ctx = Context::new().with_environment(no_env());
        assert_eq!(ctx.resolve_vault().expect_err("none").code, "no_vault");
        ctx.globals.vault = temp;
        assert_eq!(
            ctx.notebook().err().map(|e| e.code),
            Some("not_ported".to_owned())
        );
    }

    #[test]
    fn a_notebook_from_the_opener() {
        struct Fake(String);
        impl Notebook for Fake {
            fn root(&self) -> &str {
                &self.0
            }
        }
        struct Opener;
        impl NotebookOpener for Opener {
            fn open(
                &self,
                root: &str,
                options: &NotebookOptions,
            ) -> Result<Box<dyn Notebook>, CliError> {
                assert_eq!(options.history_reason, "cli");
                assert!(options.watch);
                Ok(Box::new(Fake(root.to_owned())))
            }
        }
        let temp = std::env::temp_dir()
            .to_string_lossy()
            .trim_end_matches('/')
            .to_owned();
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_opener(Box::new(Opener));
        ctx.serving = true;
        ctx.globals.vault = temp.clone();
        assert_eq!(ctx.notebook().expect("opened").root(), temp);
        // --no-history: no device state.
        ctx.globals.no_history = true;
        assert_eq!(ctx.state_dir(), "");
        ctx.close_notebook();
    }

    #[test]
    fn standard_input() {
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_stdin_source(Box::new(|| b"\xEF\xBB\xBFzolc\xFF\n".to_vec()));
        let text = ctx.read_stdin();
        assert!(text.starts_with("zolc"), "{text:?}");
        assert!(text.ends_with("\u{fffd}\n"), "{text:?}");
        assert!(ctx.stdin_invalid_utf8);
        // Read once.
        assert_eq!(ctx.read_stdin(), text);
        let mut ctx = Context::new().with_environment(no_env());
        ctx.set_stdin("żółw");
        assert_eq!(ctx.read_stdin(), "żółw");
        assert!(!ctx.stdin_invalid_utf8);
    }

    fn new_call<'a>(ctx: &'a mut Context, id: &str, args: Object) -> Call<'a> {
        Call::new(ctx, find_command(id).expect("a command"), args)
    }

    #[test]
    fn arguments_of_a_call() {
        let mut ctx = Context::new().with_environment(no_env());
        let mut args = Object::new();
        args.insert("text", "żółw");
        args.insert("limit", 7);
        args.insert("blocks", true);
        args.insert("empty", "");
        args.insert("huge", i64::MAX);
        args.insert("number", "42");
        let call = new_call(&mut ctx, "search", args);
        assert_eq!(call.str("text"), "żółw");
        assert_eq!(call.str("limit"), "7");
        assert_eq!(call.str("missing"), "");
        assert!(call.has("text") && call.has("limit"));
        assert!(!call.has("empty"), "an empty text is not given");
        assert!(!call.has("missing"));
        assert!(call.flag("blocks"));
        assert!(!call.flag("text"));
        assert_eq!(call.integer("limit", 1), 7);
        assert_eq!(call.integer("number", 1), 42);
        assert_eq!(call.integer("text", 1), 1);
        assert_eq!(call.integer("missing", 9), 9);
        // Saturated, never wrapped.
        assert_eq!(call.integer("huge", 0), i32::MAX);
    }

    #[test]
    fn text_from_standard_input_and_warnings() {
        let mut ctx = Context::new()
            .with_environment(no_env())
            .with_stdin_source(Box::new(|| b"a\xFFb".to_vec()));
        ctx.globals.stdin_text = true;
        let mut args = Object::new();
        args.insert("text", "z argumentu");
        let mut call = new_call(&mut ctx, "capture", args);
        // `capture`'s text may come from standard input.
        assert_eq!(call.text("text"), "a\u{fffd}b");
        assert_eq!(call.warnings.len(), 1);
        // The same warning is kept once.
        let _ = call.text("text");
        assert_eq!(call.warnings.len(), 1);
        assert_eq!(
            call.warnings[0].get("code").to_qstring(),
            "stdin_invalid_utf8"
        );
        // An argument that cannot come from standard input stays as given.
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.stdin_text = true;
        let mut args = Object::new();
        args.insert("ref", "Dom");
        let mut call = new_call(&mut ctx, "page.read", args);
        assert_eq!(call.text("ref"), "Dom");
        // Errors are recorded for `failed()`.
        assert_eq!(
            call.failed().error.map(|e| e.code),
            Some("internal".to_owned())
        );
        call.set_error(3, "not_found", "No page", Object::new());
        let failed = call.failed();
        assert_eq!(failed.error.as_ref().map(|e| e.exit), Some(3));
    }

    #[test]
    fn dates_of_a_call() {
        let mut ctx = Context::new().with_environment(no_env());
        ctx.globals.now = "2026-10-14 10:30".to_owned();
        ctx.globals.lang = "pl".to_owned();
        let mut call = new_call(&mut ctx, "journal.read", Object::new());
        // "" is today, an ISO date as it is, a phrase read as the app reads it.
        assert_eq!(
            call.date("").map(|d| d.to_string()),
            Some("2026-10-14".to_owned())
        );
        assert_eq!(
            call.date("2026-12-24").map(|d| d.to_string()),
            Some("2026-12-24".to_owned())
        );
        assert_eq!(
            call.date("  wczoraj ").map(|d| d.to_string()),
            Some("2026-10-13".to_owned())
        );
        // Words around the date are no day.
        assert_eq!(call.date("kupić mleko wczoraj"), None);
        let error = call.error.take().expect("an error");
        assert_eq!(error.exit, EXIT_PARSE);
        assert_eq!(error.code, "date_not_understood");
        assert_eq!(error.message, "Not a date: kupić mleko wczoraj");
        assert_eq!(error.details.value("examples").to_array().len(), 5);
        // A date with a time; ignored words are a warning.
        let spec = call.date_spec("jutro 9:00", "due").expect("a date");
        assert_eq!(spec.to_string(), "2026-10-15 09:00");
        assert!(call.warnings.is_empty());
        let spec = call
            .date_spec("Kupić mleko jutro 9:00", "due")
            .expect("a date");
        assert_eq!(spec.to_string(), "2026-10-15 09:00");
        assert_eq!(call.warnings.len(), 1);
        assert_eq!(call.warnings[0].get("code").to_qstring(), "ignored_words");
        assert_eq!(
            call.warnings[0].get("details").get("argument").to_qstring(),
            "due"
        );
        assert_eq!(
            call.warnings[0].get("details").get("ignored").to_qstring(),
            "Kupić mleko"
        );
        assert_eq!(
            call.warnings[0].get("message").to_qstring(),
            "Words that are no date were ignored in --due: Kupić mleko"
        );
        // Not a date at all.
        assert_eq!(call.date_spec("nic", "remind"), None);
        let error = call.error.take().expect("an error");
        assert_eq!(error.details.value("argument").to_qstring(), "remind");
    }
}
