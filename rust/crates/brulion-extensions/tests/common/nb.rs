//! A notebook in memory with the [`NotebookHost`] over it (pure Rust, no Luau VM).
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::notebookhost::{NotebookHost, Options};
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
    /// What `brulion.timer` asked: `(seconds, label)`.
    pub timers: Rc<RefCell<Vec<(i64, String)>>>,
}

impl Nb {
    pub fn open(files: &[(&str, &str)], options: Options) -> Nb {
        Nb::open_configured(files, options, |_| {})
    }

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
        Nb {
            fs,
            vault,
            index,
            host,
            timers,
        }
    }

    pub fn file(&self, path: &str) -> String {
        self.vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    pub fn line_of(&self, path: &str, line: usize) -> String {
        self.file(path)
            .split('\n')
            .nth(line)
            .unwrap_or("")
            .to_string()
    }

    pub fn write_outside(&self, path: &str, content: &str) {
        assert!(
            self.vault
                .borrow_mut()
                .write_text(path, content, ChangeSource::User)
        );
        self.index.borrow_mut().update(path, content);
    }

    pub fn on_disk(&self, path: &str) -> String {
        match self.fs.file(&format!("{ROOT}/{path}")) {
            Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            None => "<missing>".into(),
        }
    }
}
