//! A notebook in memory with the [`NotebookHost`] over it: the vault over `MemFs`, its index, the
//! host and an engine started on it (what `tst_extensions_*` build over a temporary folder).
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::VariantMap;
use brulion_extensions::notebookhost::{NotebookHost, Options};
use brulion_extensions::{CallResult, Engine, Extension, Limits, Status};
use brulion_index::VaultIndex;
use brulion_vault::{ChangeSource, MemFs, Vault, VaultClock};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

pub const ROOT: &str = "/tmp/t/v";
pub const STATE: &str = "/tmp/t/s";

/// A fixed wall clock (UTC), 2026-10-14 10:11:12.
#[derive(Debug)]
pub struct TestClock;

impl VaultClock for TestClock {
    fn now_ms(&self) -> i64 {
        1_791_972_672_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

/// 2026-11-14 09:00, the day most of the tests are set on.
pub fn nov_14() -> DateTime {
    date(2026, 11, 14).at(9, 0, 0, 0)
}

pub fn options_at(now: DateTime, dry_run: bool) -> Options {
    Options {
        now: Some(Rc::new(move || now)),
        dry_run,
        ..Options::default()
    }
}

pub struct Nb {
    pub fs: MemFs,
    pub vault: Rc<RefCell<Vault>>,
    pub index: Rc<RefCell<VaultIndex>>,
    pub host: Rc<RefCell<NotebookHost>>,
    pub engine: Engine,
    /// What `brulion.timer` (the rest timer of the gym) asked: `(seconds, label)`.
    pub timers: Rc<RefCell<Vec<(i64, String)>>>,
}

impl Nb {
    /// A notebook holding `files` (path, text), its host with `options` and an engine on it.
    pub fn open(files: &[(&str, &str)], options: Options) -> Nb {
        Nb::open_configured(files, options, |_| {})
    }

    /// The same with the index's settings changed by `tweak` before the notes are indexed (the
    /// first day of the week, the daily notes' file name format): the vault keeps its own.
    pub fn open_configured(
        files: &[(&str, &str)],
        options: Options,
        tweak: impl FnOnce(&mut brulion_markdown::VaultConfig),
    ) -> Nb {
        let fs = MemFs::new();
        assert!(fs.mkdir_p(ROOT));
        for (path, text) in files {
            assert!(
                fs.write_file(&format!("{ROOT}/{path}"), text.as_bytes(), None),
                "{path}"
            );
        }
        let mut vault = Vault::new(ROOT, STATE, Arc::new(fs.clone()), Arc::new(TestClock));
        vault.open().expect("the vault opens");
        let mut config = brulion_notebook::dialect_config(vault.config());
        tweak(&mut config);
        let mut index = VaultIndex::new(config);
        for f in vault.files() {
            let text = if brulion_index::reads_text(&f.path) {
                vault.read_text(&f.path).unwrap_or_default()
            } else {
                String::new()
            };
            index.update(&f.path, &text);
        }
        vault.take_events();
        let vault = Rc::new(RefCell::new(vault));
        let index = Rc::new(RefCell::new(index));
        let host = Rc::new(RefCell::new(NotebookHost::new(
            vault.clone(),
            index.clone(),
            options,
        )));
        let timers: Rc<RefCell<Vec<(i64, String)>>> = Rc::new(RefCell::new(Vec::new()));
        {
            let timers = timers.clone();
            host.borrow_mut().on_timer = Some(Box::new(move |_extension, seconds, label| {
                timers.borrow_mut().push((seconds, label.to_string()));
            }));
        }
        let engine = Engine::new();
        engine
            .start(
                host.clone(),
                Limits {
                    timeout_ms: 5000,
                    memory_bytes: 64 << 20,
                },
            )
            .expect("the engine starts");
        Nb {
            fs,
            vault,
            index,
            host,
            engine,
            timers,
        }
    }

    /// A notebook as the tests of the built-in extensions open it: `files`, the host's clock at
    /// `now`, the languages `language` (the interface's and the notebook's), the index kept up to
    /// date, and the built-in extension `id` loaded.
    pub fn open_builtin(files: &[(&str, &str)], id: &str, language: &str, now: DateTime) -> Nb {
        let nb = Nb::open(
            files,
            Options {
                language: language.into(),
                ui_language: language.into(),
                update_index: true,
                ..options_at(now, false)
            },
        );
        let loaded = nb
            .engine
            .load(&brulion_extensions::builtin::builtin_extension(id));
        assert!(loaded.ok(), "{}", loaded.error);
        nb
    }

    /// The text of a note through the vault (`Vault::readText`), "" when it is none.
    pub fn file(&self, path: &str) -> String {
        self.vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    /// The 0-based `line` of a note's text split at `\n`, "" past the end.
    pub fn line_of(&self, path: &str, line: usize) -> String {
        self.file(path)
            .split('\n')
            .nth(line)
            .unwrap_or("")
            .to_string()
    }

    /// Writes a note as a sync would (the vault and the index), outside any extension.
    pub fn write_outside(&self, path: &str, content: &str) {
        assert!(
            self.vault
                .borrow_mut()
                .write_text(path, content, ChangeSource::User)
        );
        self.index.borrow_mut().update(path, content);
    }

    /// `engine.runCommand(id, name, ctx)`.
    pub fn command(&self, id: &str, name: &str, ctx: &VariantMap) -> CallResult {
        self.engine.run_command(id, name, ctx)
    }

    /// Loads an extension `id` that may write.
    pub fn load_writer(&self, id: &str) {
        let mut e = Extension::new(id, "");
        e.permissions = vec!["write".into()];
        let r = self.engine.load(&e);
        assert!(r.ok(), "{}", r.error);
    }

    /// The text of a file as it is on the disk, or "<missing>".
    pub fn on_disk(&self, path: &str) -> String {
        match self.fs.file(&format!("{ROOT}/{path}")) {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => "<missing>".into(),
        }
    }

    /// Evaluates `code` as extension `t`.
    pub fn run(&self, code: &str) -> CallResult {
        self.engine.evaluate("t", code, "test")
    }

    pub fn run_ok(&self, code: &str) -> CallResult {
        let r = self.run(code);
        assert!(r.ok(), "{}: {}", code, r.error);
        r
    }

    pub fn run_error(&self, code: &str) -> CallResult {
        let r = self.run(code);
        assert_eq!(r.status, Status::Error, "{code}");
        r
    }
}
