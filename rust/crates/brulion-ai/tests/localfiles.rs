//! The files of the models on the device (`tst_ai_localfiles.cpp`) against a small file server in
//! memory: a download file after file, checked by SHA-256; one that broke off goes on from where
//! it stopped (an HTTP range) or from the start (a server without ranges); a damaged file is
//! thrown away; cancel and remove; models sharing a file, a folder of an older version (adopted
//! once), the free space a download needs.

mod common;

use brulion_ai::local::{LocalFile, LocalModel};
use brulion_ai::localfiles::{FilesEvent, LocalModelFiles};
use brulion_host::testing::FixedClock;
use common::file_server::FileServer;
use common::{TempDir, write};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

fn bytes_of(seed: u8, size: usize) -> Vec<u8> {
    (0..size)
        .map(|i| (i32::from(seed) + (i as i32) * 31 + (i as i32) / 251) as u8)
        .collect()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn content_of(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

/// The files of a folder (not its hidden ones), by name.
fn files_in(folder: &str, hidden: bool) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| hidden || !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// What a run ended with: the arguments of `finished`.
type Ended = (String, bool, String);

struct Fixture {
    server: Rc<FileServer>,
    dir: TempDir,
    files: LocalModelFiles,
    log: Vec<FilesEvent>,
    model_bytes: Vec<u8>,
    projector_bytes: Vec<u8>,
    /// Large enough to take many pieces to send.
    adapter_bytes: Vec<u8>,
    model: LocalModel,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let server = Rc::new(FileServer::new());
        let dir = TempDir::new(name);
        let model_bytes = bytes_of(b'm', 300 * 1000);
        let projector_bytes = bytes_of(b'p', 70 * 1000);
        let adapter_bytes = bytes_of(b'a', 4 * 1000 * 1000);
        server.insert("/files/model.gguf", &model_bytes);
        server.insert("/files/projector.gguf", &projector_bytes);
        server.insert("/files/adapter.gguf", &adapter_bytes);
        let model = LocalModel {
            id: "test".into(),
            name: "Test".into(),
            format: "lfm3".into(),
            file: LocalFile {
                name: "model.gguf".into(),
                url: server.url("/files/model.gguf"),
                sha256: sha256(&model_bytes),
                bytes: model_bytes.len() as i64,
                path: String::new(),
            },
            projector: LocalFile {
                name: "projector.gguf".into(),
                url: server.url("/files/projector.gguf"),
                sha256: sha256(&projector_bytes),
                bytes: projector_bytes.len() as i64,
                path: String::new(),
            },
            ..LocalModel::default()
        };
        let clock = Arc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 6).at(12, 0, 0, 0),
            0,
        ));
        let folder = format!("{}/models", dir.path().display());
        let files = LocalModelFiles::new(&folder, server.clone(), clock);
        Self {
            server,
            dir,
            files,
            log: Vec::new(),
            model_bytes,
            projector_bytes,
            adapter_bytes,
            model,
        }
    }

    fn folder(&self) -> String {
        format!("{}/models", self.dir.path().display())
    }

    fn drain(&mut self) {
        let events = self.files.take_events();
        self.log.extend(events);
    }

    fn finished(&self) -> Vec<Ended> {
        self.log
            .iter()
            .filter_map(|e| match e {
                FilesEvent::Finished { id, ok, error } => Some((id.clone(), *ok, error.clone())),
                _ => None,
            })
            .collect()
    }

    fn count(&self, event: &FilesEvent) -> usize {
        self.log.iter().filter(|e| *e == event).count()
    }

    /// Runs a download to its end; the arguments of `finished`.
    fn run(&mut self, model: &LocalModel) -> Ended {
        let before = self.finished().len();
        self.files.download(model);
        for _ in 0..100_000 {
            self.drain();
            if self.finished().len() > before {
                return self.finished().pop().expect("an ending");
            }
            let delivered = self.server.pump(&mut self.files, usize::MAX);
            let mut checked = false;
            while self.files.check_pending() {
                self.files.step_check();
                checked = true;
            }
            if delivered == 0 && !checked {
                self.drain();
                if self.finished().len() > before {
                    return self.finished().pop().expect("an ending");
                }
                panic!("the download neither ended nor goes on");
            }
        }
        panic!("the download does not end");
    }

    /// Delivers pieces, one at a time, until `done` says so.
    fn pump_until(&mut self, done: impl Fn(&LocalModelFiles) -> bool) {
        for _ in 0..100_000 {
            if done(&self.files) {
                return;
            }
            if self.server.pump(&mut self.files, 1) == 0 {
                break;
            }
        }
        assert!(done(&self.files), "the pieces ran out first");
        self.drain();
    }
}

fn textless(f: &Fixture) -> LocalModel {
    LocalModel {
        projector: LocalFile::default(),
        ..f.model.clone()
    }
}

fn adapted_of(f: &Fixture, plain: &LocalModel) -> LocalModel {
    LocalModel {
        id: "dostrojony".into(),
        adapter: LocalFile {
            name: "adapter.gguf".into(),
            url: f.server.url("/files/adapter.gguf"),
            sha256: sha256(&f.adapter_bytes),
            bytes: f.adapter_bytes.len() as i64,
            path: String::new(),
        },
        ..plain.clone()
    }
}

#[test]
fn downloads_and_checks() {
    let mut f = Fixture::new("lf-downloads");
    assert_eq!(f.files.folder(), f.folder());
    assert_eq!(
        f.files.path_of(&f.model.file),
        format!("{}/model.gguf", f.folder())
    );
    assert!(!f.files.has(&f.model));
    assert_eq!(f.files.bytes_here(&f.model), 0);
    assert_eq!(f.files.downloading(), "");

    let model = f.model.clone();
    f.files.download(&model);
    assert_eq!(f.files.downloading(), "test");
    assert_eq!(f.files.total(), 370 * 1000);
    f.files.download(&model); // one at a time: ignored
    f.log.clear();
    // (Run on from here: the first request is already out.)
    let ended = loop {
        f.drain();
        if let Some(ended) = f.finished().pop() {
            break ended;
        }
        f.server.pump(&mut f.files, usize::MAX);
        while f.files.check_pending() {
            f.files.step_check();
        }
    };
    assert_eq!(f.finished().len(), 1);
    assert_eq!(ended, ("test".to_string(), true, String::new()));
    assert!(f.count(&FilesEvent::Progress) >= 2);
    assert_eq!(f.count(&FilesEvent::Changed), 1);
    assert_eq!(f.files.downloading(), "");

    // Both files, whole, under their names, and the model marked downloaded; nothing else left.
    assert!(f.files.has(&f.model));
    assert_eq!(f.files.bytes_here(&f.model), 370 * 1000);
    assert_eq!(content_of(&f.files.path_of(&f.model.file)), f.model_bytes);
    assert_eq!(
        content_of(&f.files.path_of(&f.model.projector)),
        f.projector_bytes
    );
    assert_eq!(
        files_in(&f.folder(), false),
        ["model.gguf", "projector.gguf", "test.downloaded"]
    );
    let requests = f.server.requests.borrow().clone();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].path, "/files/model.gguf");
    assert_eq!(requests[0].range, "");
    assert_eq!(requests[1].path, "/files/projector.gguf");

    // Again: nothing to download.
    assert!(f.run(&model).1);
    assert_eq!(f.server.requests.borrow().len(), 2);

    // A model of one file (it reads text only), that file the other's: whole, but not downloaded
    // as this model until asked for — which takes no request.
    let mut text_only = textless(&f);
    text_only.id = "text".into();
    assert!(!f.files.has(&text_only));
    assert!(f.run(&text_only).1);
    assert_eq!(f.server.requests.borrow().len(), 2);
    assert!(f.files.has(&text_only));
    assert!(!f.files.has(&LocalModel::default()));
}

#[test]
fn models_share_a_file() {
    // The maker's model alone, and the same with an adapter over it.
    let mut f = Fixture::new("lf-share");
    let plain = textless(&f);
    let adapted = adapted_of(&f, &plain);
    assert_eq!(adapted.files().len(), 2);
    assert_eq!(adapted.bytes(), 300 * 1000 + 4 * 1000 * 1000);
    let models = vec![plain.clone(), adapted.clone()];
    assert!(f.run(&plain).1);
    assert!(!f.files.has(&adapted));
    assert_eq!(f.files.bytes_here(&adapted), 300 * 1000);
    // The other one fetches only its own file.
    assert!(f.run(&adapted).1);
    assert_eq!(f.server.requests.borrow().len(), 2);
    assert_eq!(f.server.requests.borrow()[1].path, "/files/adapter.gguf");
    assert!(f.files.has(&adapted));

    // Either can go: the file both need stays while the other is here …
    assert!(f.files.remove(&plain, &models));
    assert!(!f.files.has(&plain));
    assert!(f.files.has(&adapted));
    assert_eq!(content_of(&f.files.path_of(&plain.file)), f.model_bytes);
    // … and goes with the last one.
    assert!(f.files.remove(&adapted, &models));
    assert!(!f.files.has(&adapted));
    assert!(files_in(&f.folder(), true).is_empty());

    // The other way round: the adapter goes, the model's own file stays.
    assert!(f.run(&adapted).1);
    assert!(f.run(&plain).1);
    assert!(f.files.remove(&adapted, &models));
    assert!(f.files.has(&plain));
    assert_eq!(
        files_in(&f.folder(), false),
        ["model.gguf", "test.downloaded"]
    );
    assert!(f.files.remove(&plain, &models));

    // Only the same file stays for another model, not one that has its name (another checksum: a
    // different file — the models the app knows never have one).
    assert!(f.run(&plain).1);
    let mut namesake = plain.clone();
    namesake.id = "imiennik".into();
    namesake.file.sha256 = sha256("zupełnie inny plik".as_bytes());
    assert!(f.run(&namesake).1); // (a whole file is known by its size)
    assert!(f.files.has(&namesake));
    assert!(f.files.remove(&plain, &[plain.clone(), namesake.clone()]));
    assert!(!Path::new(&f.files.path_of(&plain.file)).exists());
    assert!(!f.files.has(&namesake));
    assert!(
        f.files
            .remove(&namesake, &[plain.clone(), namesake.clone()])
    );
    assert!(files_in(&f.folder(), true).is_empty());

    // A file of a model being downloaded stays too (it may be the one being written). The adapter
    // takes many pieces to arrive: a moment within it is never missed.
    assert!(f.run(&plain).1);
    f.files.download(&adapted);
    f.pump_until(|files| files.received() > 300 * 1000 + 4 * 1000);
    assert_eq!(f.files.downloading(), adapted.id);
    assert!(f.files.remove(&plain, &models));
    assert_eq!(f.files.downloading(), adapted.id);
    assert_eq!(content_of(&f.files.path_of(&plain.file)), f.model_bytes);
    f.files.cancel();
}

#[test]
fn a_folder_of_an_older_version() {
    // Its models' files, whole, but none marked downloaded (older versions never did).
    let mut f = Fixture::new("lf-older");
    for (name, bytes) in [
        ("model.gguf", &f.model_bytes),
        ("projector.gguf", &f.projector_bytes),
    ] {
        write(Path::new(&format!("{}/{name}", f.folder())), bytes);
    }
    let mut plain = f.model.clone();
    plain.id = "zwykły".into();
    plain.projector = LocalFile::default();
    let mut missing = f.model.clone();
    missing.id = "brak".into();
    missing.file = LocalFile {
        name: "inny.gguf".into(),
        url: f.server.url("/files/model.gguf"),
        sha256: sha256(&f.model_bytes),
        bytes: f.model_bytes.len() as i64,
        path: String::new(),
    };
    let model = f.model.clone();
    assert!(!f.files.has(&model));
    f.files
        .adopt(&[model.clone(), plain.clone(), missing.clone()]);
    assert!(f.files.has(&model));
    assert!(f.files.has(&plain));
    assert!(!f.files.has(&missing));
    assert!(Path::new(&format!("{}/.adopted", f.folder())).exists());
    // Once adopted, never again: one removed stays removed.
    let models = vec![model.clone(), plain.clone(), missing];
    assert!(f.files.remove(&plain, &models));
    f.files.adopt(&models);
    assert!(!f.files.has(&plain));
    assert!(f.files.has(&model));
    assert_eq!(f.server.requests.borrow().len(), 0);
}

#[test]
fn adopted_once() {
    // The maker's model and the same with an adapter over it: they share the model's file.
    let mut f = Fixture::new("lf-adopted");
    let plain = textless(&f);
    let adapted = adapted_of(&f, &plain);
    let models = vec![plain.clone(), adapted.clone()];
    let marked = |folder: &str| -> Vec<String> {
        files_in(folder, true)
            .into_iter()
            .filter(|n| n.ends_with(".downloaded"))
            .collect()
    };

    // A fresh install: nothing to adopt, the folder is adopted all the same …
    f.files.adopt(&models);
    assert_eq!(files_in(&f.folder(), true), [".adopted"]);
    // … and the adapted model downloaded, the app gone before its adapter came: only the shared
    // file is there.
    f.server.remove("/files/adapter.gguf");
    assert!(!f.run(&adapted).1);
    assert!(Path::new(&f.files.path_of(&plain.file)).exists());
    // The next start takes that file for neither model.
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 6).at(12, 0, 0, 0),
        0,
    ));
    f.files = LocalModelFiles::new(&f.folder(), f.server.clone(), clock.clone());
    f.files.adopt(&models);
    assert!(!f.files.has(&plain));
    assert!(!f.files.has(&adapted));
    assert!(marked(&f.folder()).is_empty());
    // The maker's model downloaded (its file was there: nothing asked for); then removed while
    // the adapted one downloads — its file stays for that one —, that download stopped.
    assert!(f.run(&plain).1);
    assert!(f.files.has(&plain));
    f.server.insert("/files/adapter.gguf", &f.adapter_bytes);
    f.files.download(&adapted);
    assert_eq!(f.files.downloading(), adapted.id);
    assert!(f.files.remove(&plain, &models));
    f.files.cancel();
    assert_eq!(f.files.downloading(), "");
    assert!(Path::new(&f.files.path_of(&plain.file)).exists());
    assert!(marked(&f.folder()).is_empty());
    // The next start: the model removed stays removed, though its file is whole and nothing is
    // marked (as in an older version's folder).
    f.files = LocalModelFiles::new(&f.folder(), f.server.clone(), clock);
    f.files.adopt(&models);
    assert!(!f.files.has(&plain));
    assert!(!f.files.has(&adapted));
    assert!(marked(&f.folder()).is_empty());
}

#[test]
fn nothing_missing_needs_no_space() {
    let mut f = Fixture::new("lf-space");
    f.files.set_spare_bytes(1 << 60); // more to leave free than any disk has
    f.files.set_free_space(Some(Box::new(|_| Some(1 << 40))));
    // Something to download: refused before anything is asked for.
    std::fs::create_dir_all(f.folder()).unwrap();
    let model = f.model.clone();
    let refused = f.run(&model);
    assert!(!refused.1);
    assert!(refused.2.contains("not enough free space"), "{}", refused.2);
    assert!(!f.files.has(&model));
    // Its files all there already (another model's, an older version's): only marked downloaded
    // — no space is needed for that.
    for (name, bytes) in [
        ("model.gguf", &f.model_bytes),
        ("projector.gguf", &f.projector_bytes),
    ] {
        write(Path::new(&format!("{}/{name}", f.folder())), bytes);
    }
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    assert!(f.files.has(&model));
    assert!(f.server.requests.borrow().is_empty());
}

#[test]
fn goes_on_where_it_broke_off() {
    let mut f = Fixture::new("lf-resume");
    let model = f.model.clone();
    // The connection breaks after 100 000 bytes of the model.
    f.server.break_after.set(100 * 1000);
    let ended = f.run(&model);
    assert_eq!(ended.0, "test");
    assert!(!ended.1);
    assert!(!ended.2.is_empty());
    assert!(!f.files.has(&model));
    assert_eq!(f.files.bytes_here(&model), 100 * 1000);
    assert_eq!(
        content_of(&format!("{}/model.gguf.part", f.folder())),
        f.model_bytes[..100 * 1000]
    );
    assert!(!Path::new(&format!("{}/model.gguf", f.folder())).exists());

    // The next download asks for the rest only.
    f.server.break_after.set(-1);
    f.server.requests.borrow_mut().clear();
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    let requests = f.server.requests.borrow().clone();
    let asked: Vec<String> = requests
        .iter()
        .map(|r| format!("{} {}", r.path, r.range))
        .collect();
    assert!(
        requests
            .iter()
            .any(|r| r.path == "/files/model.gguf" && r.range == "bytes=100000-"),
        "{asked:?}"
    );
    let projector_ranges: Vec<&str> = requests
        .iter()
        .filter(|r| r.path == "/files/projector.gguf")
        .map(|r| r.range.as_str())
        .collect();
    assert_eq!(projector_ranges, [""]);
    assert_eq!(content_of(&f.files.path_of(&model.file)), f.model_bytes);
    assert_eq!(
        content_of(&f.files.path_of(&model.projector)),
        f.projector_bytes
    );
    assert!(f.files.has(&model));
}

#[test]
fn a_server_without_ranges_starts_again() {
    let mut f = Fixture::new("lf-noranges");
    let model = f.model.clone();
    f.server.break_after.set(50 * 1000);
    assert!(!f.run(&model).1);
    assert_eq!(f.files.bytes_here(&model), 50 * 1000);
    // Asked for the rest, it sends the whole file: taken from the start, not appended.
    f.server.break_after.set(-1);
    f.server.ranges.set(false);
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    assert_eq!(content_of(&f.files.path_of(&model.file)), f.model_bytes);
}

#[test]
fn a_damaged_file_is_thrown_away() {
    let mut f = Fixture::new("lf-damaged");
    let model = f.model.clone();
    let mut damaged = f.model_bytes.clone();
    damaged[1234] = damaged[1234].wrapping_add(1);
    f.server.insert("/files/model.gguf", &damaged);
    let ended = f.run(&model);
    assert!(!ended.1);
    assert!(ended.2.contains("damaged"), "{}", ended.2);
    assert!(!f.files.has(&model));
    assert_eq!(f.files.bytes_here(&model), 0);
    assert!(files_in(&f.folder(), true).is_empty());
    assert_eq!(f.count(&FilesEvent::Changed), 0);
    // The right file after all.
    f.server.insert("/files/model.gguf", &f.model_bytes);
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    assert!(f.files.has(&model));
}

#[test]
fn a_longer_answer_is_cut_off() {
    // A server that sends more than the file's size (another file, an endless answer): the
    // download stops at once and keeps nothing — the storage is not filled first.
    let mut f = Fixture::new("lf-longer");
    let model = f.model.clone();
    let mut longer = f.model_bytes.clone();
    longer.extend(bytes_of(b'x', 4 * 1000 * 1000));
    f.server.insert("/files/model.gguf", &longer);
    let ended = f.run(&model);
    assert!(!ended.1);
    assert!(ended.2.contains("more than the file's"), "{}", ended.2);
    assert!(!f.files.has(&model));
    assert!(files_in(&f.folder(), true).is_empty());
    assert_eq!(f.count(&FilesEvent::Changed), 0);
    // The same when the download goes on after a part: the rest is longer than what is missing.
    f.server.insert("/files/model.gguf", &f.model_bytes);
    f.server.break_after.set(100 * 1000);
    let ended = f.run(&model);
    assert!(!ended.1);
    assert_eq!(
        std::fs::metadata(format!("{}.part", f.files.path_of(&model.file)))
            .unwrap()
            .len(),
        100 * 1000
    );
    f.server.break_after.set(-1);
    let mut longer = f.model_bytes.clone();
    longer.extend(bytes_of(b'x', 1000 * 1000));
    f.server.insert("/files/model.gguf", &longer);
    let ended = f.run(&model);
    assert!(!ended.1);
    assert!(ended.2.contains("more than the file's"), "{}", ended.2);
    assert!(files_in(&f.folder(), true).is_empty());
    // The right file after all.
    f.server.insert("/files/model.gguf", &f.model_bytes);
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    assert!(f.files.has(&model));
    assert_eq!(content_of(&f.files.path_of(&model.file)), f.model_bytes);
}

#[test]
fn server_errors() {
    let mut f = Fixture::new("lf-errors");
    let model = f.model.clone();
    f.server.remove("/files/model.gguf");
    let ended = f.run(&model);
    assert!(!ended.1);
    assert!(ended.2.contains("404"), "{}", ended.2);
    assert_eq!(f.files.bytes_here(&model), 0); // the error page is no part of the file
    // Nothing listens there at all.
    let mut elsewhere = model.clone();
    elsewhere.file.url = "http://127.0.0.1:9/model.gguf".into();
    let ended = f.run(&elsewhere);
    assert!(!ended.1);
    assert!(!ended.2.is_empty());
    assert_eq!(f.files.downloading(), "");
}

#[test]
fn cancel_and_go_on() {
    let mut f = Fixture::new("lf-cancel");
    let model = f.model.clone();
    f.files.download(&model);
    f.pump_until(|files| files.received() > 20 * 1000);
    assert!(f.files.received() < 300 * 1000);
    f.files.cancel();
    f.drain();
    let finished = f.finished();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0], ("test".to_string(), false, String::new())); // cancelled: no error to show
    assert_eq!(f.files.downloading(), "");
    let here = f.files.bytes_here(&model);
    assert!(here > 20 * 1000 && here < 300 * 1000, "{here}");
    f.files.cancel(); // nothing runs: nothing happens
    f.drain();
    assert_eq!(f.finished().len(), 1);

    f.server.requests.borrow_mut().clear();
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    assert_eq!(
        f.server.requests.borrow()[0].range,
        format!("bytes={here}-")
    );
    assert_eq!(content_of(&f.files.path_of(&model.file)), f.model_bytes);
}

#[test]
fn a_whole_part_is_only_checked() {
    // The app closed after the last byte, before the file was checked and named.
    let mut f = Fixture::new("lf-wholepart");
    write(
        Path::new(&format!("{}/model.gguf.part", f.folder())),
        &f.model_bytes,
    );
    let model = f.model.clone();
    assert_eq!(f.files.bytes_here(&model), 300 * 1000);
    let ended = f.run(&model);
    assert!(ended.1, "{}", ended.2);
    let requests = f.server.requests.borrow().clone();
    assert_eq!(requests.len(), 1); // the projector only
    assert_eq!(requests[0].path, "/files/projector.gguf");
    assert!(f.files.has(&model));
}

#[test]
fn remove() {
    let mut f = Fixture::new("lf-remove");
    let model = f.model.clone();
    assert!(f.run(&model).1);
    f.log.clear();
    assert!(f.files.remove(&model, &[]));
    f.drain();
    assert_eq!(f.count(&FilesEvent::Changed), 1);
    assert!(!f.files.has(&model));
    assert_eq!(f.files.bytes_here(&model), 0);
    assert!(files_in(&f.folder(), true).is_empty());
    assert!(f.files.remove(&model, &[])); // nothing there: fine

    // Nothing is being downloaded: a model without an id is not taken for the one that is.
    assert!(f.run(&model).1);
    let mut nameless = model.clone();
    nameless.id.clear();
    assert!(f.files.remove(&model, &[model.clone(), nameless]));
    assert!(files_in(&f.folder(), true).is_empty());

    // Removing while it downloads stops the download and takes its part too.
    let before = f.finished().len();
    f.files.download(&model);
    f.pump_until(|files| files.received() > 8 * 1000);
    assert!(f.files.remove(&model, &[]));
    f.drain();
    let finished = f.finished();
    assert_eq!(finished.len(), before + 1);
    assert!(!finished[before].1);
    assert_eq!(f.files.downloading(), "");
    assert!(files_in(&f.folder(), true).is_empty());
}

#[test]
fn a_folder_that_cannot_be_made() {
    let mut f = Fixture::new("lf-blocked");
    // A file where the folder should be.
    write(
        Path::new(&format!("{}/models", f.dir.path().display())),
        b"",
    );
    let model = f.model.clone();
    let ended = f.run(&model);
    assert!(!ended.1);
    assert!(!ended.2.is_empty());
    assert!(f.server.requests.borrow().is_empty());
}
