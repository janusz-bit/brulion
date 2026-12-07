//! A host for the tests of the project-files side: files in memory, processes answered by a
//! function, work off the main thread finished when the test says.

#![allow(dead_code)]

pub mod realgit;

use brulion_app_code::host::CodeFs;
use brulion_app_code::index::{CacheEvent, CodeFileIndex, FileIndexCache};
use brulion_app_code::runtime::Runner;
use brulion_app_code::search::CodeSearch;
use brulion_app_code::testing::{FakeBackground, FakeFs};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Command, Exit, Output};
use std::rc::Rc;
use std::sync::Arc;

pub struct World {
    pub fs: Arc<FakeFs>,
    pub bg: Rc<FakeBackground>,
    pub spawner: Rc<FakeSpawner>,
    pub runner: Rc<Runner>,
    pub cache: Rc<FileIndexCache>,
}

pub fn output(code: i32, stdout: &[u8]) -> Output {
    Output {
        exit: Exit::Code(code),
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
    }
}

pub fn world(git: &str, answer: impl FnMut(&Command) -> Output + Send + 'static) -> World {
    let fs = Arc::new(FakeFs::new());
    let bg = Rc::new(FakeBackground::new());
    let spawner = Rc::new(FakeSpawner::new(answer));
    let clock = Rc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 6).at(12, 0, 0, 0),
        0,
    ));
    let runner = Runner::new(spawner.clone(), clock);
    let cache = Rc::new(FileIndexCache::new(
        fs.clone(),
        bg.clone(),
        runner.clone(),
        git,
        true,
    ));
    World {
        fs,
        bg,
        spawner,
        runner,
        cache,
    }
}

impl World {
    pub fn code_fs(&self) -> Arc<dyn CodeFs> {
        self.fs.clone()
    }

    /// Ends the processes, runs their callbacks and the background work, until nothing is left.
    pub fn settle(&self) {
        for _ in 0..100 {
            let n = self.spawner.run_pending() + self.runner.poll() + self.bg.run_pending();
            if n == 0 {
                return;
            }
        }
    }

    /// `settle`, with the cache's `Updated` events handed to the views and the search; every event
    /// of the cache that came.
    pub fn settle_with(
        &self,
        views: &[&CodeFileIndex],
        search: Option<&CodeSearch>,
    ) -> Vec<CacheEvent> {
        let mut all = Vec::new();
        for _ in 0..100 {
            self.settle();
            let events = self.cache.take_events();
            if events.is_empty() {
                break;
            }
            for e in &events {
                if let CacheEvent::Updated(folder) = e {
                    for v in views {
                        v.cache_updated(folder);
                    }
                    if let Some(s) = search {
                        s.cache_updated(folder);
                    }
                }
            }
            all.extend(events);
        }
        all
    }
}

/// A project: Polish names, a nested folder, an ignored build folder, a binary file, a picture.
pub fn make_project(fs: &FakeFs, root: &str) {
    let put = |path: &str, bytes: &[u8]| fs.write(&format!("{root}/{path}"), bytes);
    put("README.md", "# Projekt żółwia\n".as_bytes());
    put(
        "src/main.cpp",
        "int main()\n{\n\treturn zolw(); // Żółw <b>&\n}\n".as_bytes(),
    );
    put("src/app/qml/Main.qml", b"import QtQuick\nItem {}\n");
    put("docs/żółw.md", "żółw idzie\n".as_bytes());
    put("build/out.o", b"x");
    let mut binary = vec![0u8, 1, 2];
    binary.extend("żółw".as_bytes());
    put("data.bin", &binary);
    put("logo.png", b"png");
    put(".gitignore", b"build/\n");
}

/// What `git ls-files -co --exclude-standard -z` lists for the project of [`make_project`].
pub fn listing() -> Vec<u8> {
    let mut out = Vec::new();
    for path in [
        ".gitignore",
        "README.md",
        "data.bin",
        "docs/żółw.md",
        "logo.png",
        "src/app/qml/Main.qml",
        "src/main.cpp",
    ] {
        out.extend(path.as_bytes());
        out.push(0);
    }
    out
}

pub fn paths(rows: &[brulion_app_code::index::FileRow]) -> Vec<String> {
    rows.iter().map(|r| r.path.clone()).collect()
}
