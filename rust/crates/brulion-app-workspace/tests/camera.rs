//! Ports `tests/app/shell/tst_workspace_camera.cpp` (all 6 test cases) using in-memory fakes.

mod common;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use brulion_app_workspace::{
    CameraEvent, CapturedPhoto, PAGE_PHOTO_PREFIX, PhotoCamera, SCAN_PHOTO_PREFIX,
    ScanSessionStore, Workspace, WorkspaceCamera, WorkspacePlatform,
};

use common::{TestEnv, tiny_png};

#[derive(Debug, Default)]
struct FakeCamera {
    asked: Vec<(String, String)>,
    pending: Vec<CapturedPhoto>,
    refuse: bool,
}

impl PhotoCamera for FakeCamera {
    fn take(&mut self, notebook: &str, purpose: &str) -> bool {
        if self.refuse {
            return false;
        }
        self.asked.push((notebook.to_owned(), purpose.to_owned()));
        true
    }

    fn take_photos_where(
        &mut self,
        notebook: &str,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Vec<CapturedPhoto> {
        let mut out = Vec::new();
        let mut keep = Vec::new();
        for p in std::mem::take(&mut self.pending) {
            let matches_vault = p.notebook.is_empty() || p.notebook == notebook;
            if matches_vault && wanted(&p.purpose) {
                out.push(p);
            } else {
                keep.push(p);
            }
        }
        self.pending = keep;
        out
    }
}

#[derive(Debug, Default)]
struct FakeScanStore {
    files: RefCell<HashMap<String, Vec<u8>>>,
    dirs: RefCell<HashSet<String>>,
    scan_folders: HashMap<String, String>,
    waiting: HashMap<String, Vec<String>>,
}

impl FakeScanStore {
    fn put_file(&self, path: &str, bytes: Vec<u8>) {
        self.files.borrow_mut().insert(path.to_owned(), bytes);
    }

    fn add_scan(&mut self, scan_id: &str, folder: &str) {
        self.dirs.borrow_mut().insert(folder.to_owned());
        self.scan_folders
            .insert(scan_id.to_owned(), folder.to_owned());
    }

    fn has_file(&self, path: &str) -> bool {
        self.files.borrow().contains_key(path)
    }
}

impl ScanSessionStore for FakeScanStore {
    fn folder_of(&self, scan: &str) -> Option<String> {
        self.scan_folders.get(scan).cloned()
    }

    fn waiting_for(&self, page: &str) -> Vec<String> {
        self.waiting.get(page).cloned().unwrap_or_default()
    }

    fn list_photo_files(&self, folder: &str) -> Vec<String> {
        let prefix = format!("{folder}/");
        self.files
            .borrow()
            .keys()
            .filter_map(|p| {
                let name = p.strip_prefix(&prefix)?;
                (!name.contains('/') && name.starts_with("photo.")).then(|| name.to_owned())
            })
            .collect()
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.borrow().contains(path)
    }

    fn is_file(&self, path: &str) -> bool {
        self.files.borrow().contains_key(path)
    }

    fn remove_file(&self, path: &str) -> bool {
        self.files.borrow_mut().remove(path).is_some()
    }

    fn rename_or_copy_file(&self, from: &str, to: &str) -> bool {
        let mut files = self.files.borrow_mut();
        let Some(bytes) = files.remove(from) else {
            return false;
        };
        files.insert(to.to_owned(), bytes);
        true
    }
}

#[derive(Debug)]
struct LocalFilePlatform {
    store: Rc<FakeScanStore>,
}

impl WorkspacePlatform for LocalFilePlatform {
    fn read_local_file(&self, path: &str, max_bytes: u64) -> Option<Vec<u8>> {
        let bytes = self.store.files.borrow().get(path)?.clone();
        if (bytes.len() as u64) > max_bytes {
            return None;
        }
        Some(bytes)
    }

    fn local_file_exists(&self, path: &str) -> bool {
        self.store.is_file(path)
    }

    fn remove_local_file(&self, path: &str) -> bool {
        self.store.remove_file(path)
    }
}

fn setup_workspace_with_store(env: &TestEnv, store: &Rc<FakeScanStore>) -> Workspace {
    let mut ws = env.make_workspace();
    ws.set_platform(Box::new(LocalFilePlatform {
        store: Rc::clone(store),
    }));
    ws.open(&env.root, &env.state_dir).expect("open vault");
    ws.finish_indexing();
    let _ = ws.take_events();
    ws
}

#[test]
fn photo_inserted_while_alive_uses_handler_and_deletes_cache_file() {
    let env = TestEnv::new();
    env.write_text("Note.md", "- Hello\n");
    let store = Rc::new(FakeScanStore::default());
    let mut ws = setup_workspace_with_store(&env, &store);

    let mut cam = FakeCamera::default();
    let mut wcam = WorkspaceCamera::new();

    // Simulate an active editor handling PhotoTaken and deleting the cache file.
    let store_for_handler = Rc::clone(&store);
    let inserted = Rc::new(RefCell::new(Vec::<String>::new()));
    let inserted_clone = Rc::clone(&inserted);
    wcam.set_photo_taken_handler(Some(Box::new(move |ws, page, file| {
        let imported = ws.import_attachment_local_file(file, u64::MAX);
        assert!(!imported.is_empty());
        store_for_handler.remove_file(file);
        let cur = ws.read(page).unwrap_or_default();
        ws.write(page, &format!("{cur}- ![[{imported}]]\n"));
        inserted_clone.borrow_mut().push(imported);
    })));

    assert!(wcam.take_photo(&ws, Some(&mut cam), "Note.md"));
    assert_eq!(cam.asked.len(), 1);
    assert_eq!(cam.asked[0].1, format!("{PAGE_PHOTO_PREFIX}Note.md"));

    store.put_file("/tmp/photo1.jpg", tiny_png(4, 4));
    cam.pending.push(CapturedPhoto {
        file: "/tmp/photo1.jpg".into(),
        notebook: ws.vault_id(),
        purpose: format!("{PAGE_PHOTO_PREFIX}Note.md"),
    });

    wcam.take_captured_photos(&mut ws, Some(&mut cam), store.as_ref());
    let events = wcam.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CameraEvent::PhotoTaken { page, file } if page == "Note.md" && file == "/tmp/photo1.jpg"
    )));
    // Handler consumed & deleted the file, so no duplicate `Stored` fallback occurred.
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, CameraEvent::Stored { .. }))
    );
    assert!(!store.has_file("/tmp/photo1.jpg"));
    assert_eq!(inserted.borrow().len(), 1);
    assert!(ws.read("Note.md").unwrap().contains("![["));
}

#[test]
fn photo_after_restart_appends_to_page() {
    let env = TestEnv::new();
    env.write_text("Plan.md", "- First\n");
    let store = Rc::new(FakeScanStore::default());
    let mut ws = setup_workspace_with_store(&env, &store);

    let mut cam = FakeCamera::default();
    let mut wcam = WorkspaceCamera::new();
    // Simulate cold restart: `wcam` never called `take_photo`, photo waits in camera queue.
    store.put_file("/tmp/restart.jpg", tiny_png(8, 8));
    cam.pending.push(CapturedPhoto {
        file: "/tmp/restart.jpg".into(),
        notebook: ws.vault_id(),
        purpose: format!("{PAGE_PHOTO_PREFIX}Plan.md"),
    });

    wcam.take_captured_photos(&mut ws, Some(&mut cam), store.as_ref());
    let events = wcam.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CameraEvent::Stored { page, path } if page == "Plan.md" && path.ends_with(".jpg")
    )));
    assert!(!store.has_file("/tmp/restart.jpg"));
    let text = ws.read("Plan.md").unwrap();
    assert!(text.contains("- First"));
    assert!(text.contains("![["));
}

#[test]
fn photo_for_deleted_page_falls_back_to_journal() {
    let env = TestEnv::new();
    let store = Rc::new(FakeScanStore::default());
    let mut ws = setup_workspace_with_store(&env, &store);

    let mut cam = FakeCamera::default();
    let mut wcam = WorkspaceCamera::new();
    store.put_file("/tmp/orphan.jpg", tiny_png(4, 4));
    cam.pending.push(CapturedPhoto {
        file: "/tmp/orphan.jpg".into(),
        notebook: ws.vault_id(),
        purpose: format!("{PAGE_PHOTO_PREFIX}Gone.md"),
    });

    wcam.take_captured_photos(&mut ws, Some(&mut cam), store.as_ref());
    let events = wcam.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CameraEvent::Stored { page, .. } if page == "journals/2026-05-15.md"
    )));
    let journal = ws.read("journals/2026-05-15.md").unwrap();
    assert!(journal.contains("![["));
}

#[test]
fn non_editor_photos_stay_queued_for_chat() {
    let env = TestEnv::new();
    let store = Rc::new(FakeScanStore::default());
    let mut ws = setup_workspace_with_store(&env, &store);

    let mut cam = FakeCamera::default();
    let mut wcam = WorkspaceCamera::new();
    store.put_file("/tmp/chat.jpg", tiny_png(4, 4));
    cam.pending.push(CapturedPhoto {
        file: "/tmp/chat.jpg".into(),
        notebook: ws.vault_id(),
        purpose: "chat:draft-1".into(),
    });

    wcam.take_captured_photos(&mut ws, Some(&mut cam), store.as_ref());
    assert!(wcam.take_events().is_empty());
    // Chat photo was left untouched in the camera queue!
    assert_eq!(cam.pending.len(), 1);
    assert_eq!(cam.pending[0].purpose, "chat:draft-1");
}

#[test]
fn scan_page_while_alive_moves_photo_and_emits_scan_photo_taken() {
    let env = TestEnv::new();
    let mut store_inner = FakeScanStore::default();
    store_inner.add_scan("scan1", "/scans/scan1");
    store_inner.put_file("/scans/scan1/photo.old", b"old".to_vec());
    let store = Rc::new(store_inner);
    let mut ws = setup_workspace_with_store(&env, &store);

    let mut cam = FakeCamera::default();
    let mut wcam = WorkspaceCamera::new();
    assert!(wcam.take_scan_page(&ws, Some(&mut cam), store.as_ref(), "scan1", "Doc.md"));
    // Invalid scan id with colon is refused.
    assert!(!wcam.take_scan_page(&ws, Some(&mut cam), store.as_ref(), "bad:id", "Doc.md"));

    store.put_file("/tmp/scan_new.jpg", tiny_png(10, 10));
    cam.pending.push(CapturedPhoto {
        file: "/tmp/scan_new.jpg".into(),
        notebook: ws.vault_id(),
        purpose: format!("{SCAN_PHOTO_PREFIX}scan1:Doc.md"),
    });

    wcam.take_captured_photos(&mut ws, Some(&mut cam), store.as_ref());
    let events = wcam.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CameraEvent::ScanPhotoTaken { scan, file }
            if scan == "scan1" && file == "/scans/scan1/photo.jpg"
    )));
    assert!(!store.has_file("/scans/scan1/photo.old"));
    assert!(store.has_file("/scans/scan1/photo.jpg"));
}

#[test]
fn scan_page_after_restart_emits_scan_waiting_and_failure_clears_asked() {
    let env = TestEnv::new();
    let mut store_inner = FakeScanStore::default();
    store_inner.add_scan("scan2", "/scans/scan2");
    store_inner
        .waiting
        .insert("Doc.md".into(), vec!["scan2".into()]);
    let store = Rc::new(store_inner);
    let mut ws = setup_workspace_with_store(&env, &store);

    let mut cam = FakeCamera::default();
    let mut wcam = WorkspaceCamera::new();
    assert_eq!(wcam.waiting_scan(store.as_ref(), "Doc.md"), "scan2");

    store.put_file("/tmp/scan2_raw.jpg", tiny_png(10, 10));
    cam.pending.push(CapturedPhoto {
        file: "/tmp/scan2_raw.jpg".into(),
        notebook: ws.vault_id(),
        purpose: format!("{SCAN_PHOTO_PREFIX}scan2:Doc.md"),
    });

    wcam.take_captured_photos(&mut ws, Some(&mut cam), store.as_ref());
    let events = wcam.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CameraEvent::ScanWaiting { scan, page } if scan == "scan2" && page == "Doc.md"
    )));

    // Camera failure signal emits CaptureFailed for editor purposes, ignores non-editor.
    wcam.on_camera_failed("chat:other", "cancelled");
    assert!(wcam.take_events().is_empty());

    wcam.on_camera_failed(&format!("{PAGE_PHOTO_PREFIX}Doc.md"), "camera busy");
    let events = wcam.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        CameraEvent::CaptureFailed { page, why } if page == "Doc.md" && why == "camera busy"
    )));
}
