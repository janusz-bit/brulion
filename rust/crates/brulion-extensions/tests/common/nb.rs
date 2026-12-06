//! A notebook in memory with the [`NotebookHost`] over it: the vault over `MemFs`, its index, the
//! host and an engine started on it (what `tst_extensions_*` build over a temporary folder).
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_extensions::notebookhost::{NotebookHost, Options};
use brulion_extensions::{CallResult, Engine, Extension, Limits, Status};
use brulion_index::VaultIndex;
use brulion_vault::{MemFs, Vault, VaultClock};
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
}

impl Nb {
    /// A notebook holding `files` (path, text), its host with `options` and an engine on it.
    pub fn open(files: &[(&str, &str)], options: Options) -> Nb {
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
        let index = brulion_notebook::build_index(&mut vault);
        vault.take_events();
        let vault = Rc::new(RefCell::new(vault));
        let index = Rc::new(RefCell::new(index));
        let host = Rc::new(RefCell::new(NotebookHost::new(
            vault.clone(),
            index.clone(),
            options,
        )));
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
        }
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
