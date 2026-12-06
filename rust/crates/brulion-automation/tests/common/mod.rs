//! Helpers of the plan tests: a notebook in memory (a vault over `MemFs`, the headless
//! `Notebook` on top), files written "behind its back", the clock of the C++ tests.
#![allow(dead_code)]

use std::sync::Arc;

use brulion_automation::{
    Context, NotebookWriter, Outcome, Plan, Request, execute, parse_uri, plan,
};
use brulion_dates::{Now, UiLocale};
use brulion_notebook::{Notebook, NotebookOptions};
use brulion_vault::{MemFs, VaultClock, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;

/// A fixed wall clock (UTC), 2026-10-14 10:11:12 (History's stamps; the plans read `now()`).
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

/// 2026-11-20 10:00, a Friday.
pub fn now() -> Now {
    Now::floating(date(2026, 11, 20).at(10, 0, 0, 0))
}

pub fn context() -> Context {
    Context {
        now: now(),
        locale: UiLocale::Polish,
    }
}

pub fn request(uri: &str) -> Request {
    let parsed = parse_uri(uri);
    parsed
        .request
        .unwrap_or_else(|| panic!("not an address: {uri} ({:?})", parsed.error))
}

pub const ROOT: &str = "/tmp/t/Notatnik 1";
pub const STATE: &str = "/tmp/t/state";

/// A notebook over `files` (path, bytes) in memory.
pub struct Env {
    pub fs: MemFs,
    pub notebook: Notebook,
}

impl Env {
    pub fn new(files: &[(&str, &[u8])]) -> Env {
        let fs = MemFs::new();
        assert!(fs.mkdir_p(ROOT));
        for (path, bytes) in files {
            assert!(
                fs.write_file(&format!("{ROOT}/{path}"), bytes, None),
                "{path}"
            );
        }
        let notebook = Notebook::open(
            ROOT,
            NotebookOptions {
                state_dir: STATE.into(),
                temp_dir: "/tmp/t/tmp".into(),
                ..NotebookOptions::default()
            },
            Arc::new(fs.clone()),
            Arc::new(TestClock),
        )
        .map_err(|(_, e)| e)
        .expect("the notebook opens");
        Env { fs, notebook }
    }

    /// Writes `bytes` to `root/path` like another program would.
    pub fn put(&self, path: &str, bytes: &[u8]) {
        assert!(
            self.fs.write_file(&format!("{ROOT}/{path}"), bytes, None),
            "{path}"
        );
    }

    pub fn read(&self, path: &str) -> Vec<u8> {
        self.fs.file(&format!("{ROOT}/{path}")).unwrap_or_default()
    }

    pub fn exists(&self, path: &str) -> bool {
        self.fs.file(&format!("{ROOT}/{path}")).is_some()
    }

    pub fn plan_of(&mut self, uri: &str) -> Plan {
        let r = request(uri);
        let (vault, index) = self.notebook.vault_and_index();
        plan(&r, vault, index, &context())
    }

    pub fn run(&mut self, uri: &str) -> Outcome {
        let r = request(uri);
        let p = {
            let (vault, index) = self.notebook.vault_and_index();
            plan(&r, vault, index, &context())
        };
        let mut writer = NotebookWriter::new(&mut self.notebook);
        execute(&p, &mut writer, &r.id)
    }
}
