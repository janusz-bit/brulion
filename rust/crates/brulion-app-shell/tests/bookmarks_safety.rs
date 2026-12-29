//! Safety guarantees for `.brulion/bookmarks.json` (and `.obsidian/bookmarks.json` fallback):
//! 1. Damaged, truncated/half-synced, non-UTF-8, wrong-shape, unreadable, and > 2 MiB files refuse
//!    both `bookmarks.list` and `bookmarks.save` with `store_unreadable` and stay byte-for-byte
//!    intact on disk.
//! 2. Saving from an older snapshot (`baseItems`) performs a 3-way merge against the live file so
//!    externally added bookmarks (including Polish names like "Źdźbło" and nested group children)
//!    are preserved rather than overwritten, while intentional removals and external deletions are
//!    respected.
//! 3. Concurrent writes mid-save retry against the newest disk state (`with_newest`) or refuse with
//!    `store_changed` without clobbering.

use std::io::Read;
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, BookmarkItemDto, BookmarksListResult, PlatformKind, RpcError, ShellConfig, UiLanguage,
};
use brulion_host::testing::FixedClock;
use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, VaultFs};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const BOOKMARKS: &str = "/vault/.brulion/bookmarks.json";
const OBSIDIAN_BOOKMARKS: &str = "/vault/.obsidian/bookmarks.json";

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault/.brulion");
    fs.write_file("/vault/Start.md", b"# Start\n", None);
    fs.write_file("/vault/Źdźbło.md", b"# \xc5\xb9d\xc5\xbab\xc5\x82o\n", None);
    fs
}

fn start_lang(fs: Arc<dyn VaultFs>, language: UiLanguage) -> AppShell {
    let dt = jiff::civil::date(2026, 12, 29).at(10, 30, 0, 0);
    AppShell::new(
        fs,
        Arc::new(FixedClock::new(dt, 1_798_540_200_000)),
        ShellConfig {
            platform: PlatformKind::Linux,
            language,
            vault_path: Some("/vault".to_owned()),
            ..ShellConfig::default()
        },
    )
}

fn open(fs: &MemFs) -> AppShell {
    start_lang(Arc::new(fs.clone()), UiLanguage::Pl)
}

fn call<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let value = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{method}: unexpected result: {e}"))
}

fn fails(shell: &mut AppShell, method: &str, params: Value) -> RpcError {
    shell
        .handle_rpc(method, params)
        .expect_err("the call should have been refused")
}

type PendingSync = (&'static str, Vec<Vec<u8>>);

/// [`MemFs`] that injects a concurrent external write to a target file right before our write's
/// `create_dir_all` step (simulating a sync writing between read and atomic rename).
struct Meanwhile {
    fs: MemFs,
    synced: Mutex<Option<PendingSync>>,
}

impl Meanwhile {
    fn new(fs: &MemFs) -> Arc<Self> {
        Arc::new(Self {
            fs: fs.clone(),
            synced: Mutex::new(None),
        })
    }

    fn sync_before_writes(&self, path: &'static str, mut contents: Vec<Vec<u8>>) {
        contents.reverse();
        *self.synced.lock().unwrap() = Some((path, contents));
    }
}

impl VaultFs for Meanwhile {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.fs.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.fs.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.fs.read_dir(path)
    }
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        self.fs.read(path, limit)
    }
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.fs.open_read(path)
    }
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.fs.create_new(path)
    }
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        self.fs.create_truncate(path)
    }
    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.fs.sync_file(path)
    }
    fn copy_permissions(&self, from: &str, to: &str) {
        self.fs.copy_permissions(from, to);
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        self.fs.rename(from, to)
    }
    fn replace(&self, from: &str, to: &str) -> Replaced {
        self.fs.replace(from, to)
    }
    fn remove_file(&self, path: &str) -> bool {
        self.fs.remove_file(path)
    }
    fn remove_dir(&self, path: &str) -> bool {
        self.fs.remove_dir(path)
    }
    fn remove_dir_all(&self, path: &str) -> bool {
        self.fs.remove_dir_all(path)
    }
    fn create_dir(&self, path: &str) -> bool {
        self.fs.create_dir(path)
    }
    fn create_dir_all(&self, path: &str) -> bool {
        if let Some((synced, contents)) = self.synced.lock().unwrap().as_mut()
            && synced.rsplit_once('/').is_some_and(|(dir, _)| dir == path)
            && let Some(content) = contents.pop()
        {
            self.fs.write_file(synced, &content, None);
        }
        self.fs.create_dir_all(path)
    }
    fn storage_id(&self, path: &str) -> String {
        self.fs.storage_id(path)
    }
    fn syncs(&self) -> bool {
        self.fs.syncs()
    }
    fn monotonic_ns(&self) -> u64 {
        self.fs.monotonic_ns()
    }
    fn sleep_ms(&self, ms: u64) {
        self.fs.sleep_ms(ms);
    }
}

fn sample_valid_bookmarks() -> Vec<u8> {
    serde_json::to_vec_pretty(&json!({
        "items": [
            {
                "id": "bm-1",
                "type": "file",
                "title": "Źdźbło",
                "path": "Źdźbło.md"
            }
        ]
    }))
    .unwrap()
}

#[test]
fn damaged_truncated_non_utf8_and_oversized_bookmarks_refuse_list_and_save_byte_intact() {
    let fs = notebook();
    let whole = sample_valid_bookmarks();
    let truncated = whole[..whole.len() / 2].to_vec();
    let non_utf8 = b"{\"items\":[{\"id\":\"bm-1\",\"title\":\"\xff\xfe\"}]}".to_vec();
    let garbage = b"\0\0\0\0 za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87".to_vec();
    let wrong_shape = br#"{"items": "wszystkie"}"#.to_vec();
    let not_object = b"[1, 2, 3]".to_vec();
    let mut oversized = br#"{"items":[{"id":"bm-1","type":"file","title":""#.to_vec();
    oversized.resize(2 * 1024 * 1024 + 64, b'a');
    oversized.extend_from_slice(br#"","path":"Start.md"}]}"#);

    let cases: [(&str, Vec<u8>); 6] = [
        ("truncated", truncated),
        ("non-utf8", non_utf8),
        ("garbage", garbage),
        ("wrong-shape", wrong_shape),
        ("not-object", not_object),
        ("oversized > 2 MiB", oversized),
    ];

    // Even if a valid `.obsidian/bookmarks.json` sits beside the damaged `.brulion/bookmarks.json`,
    // neither list nor save may silently fall back or overwrite the damaged primary file.
    fs.mkdir_p("/vault/.obsidian");
    fs.write_file(OBSIDIAN_BOOKMARKS, &whole, None);

    let mut shell = open(&fs);
    for (label, bytes) in cases {
        fs.write_file(BOOKMARKS, &bytes, None);

        let list_err = fails(&mut shell, "bookmarks.list", json!({}));
        assert_eq!(list_err.code, "store_unreadable", "{label} list");
        assert!(
            list_err.message.contains(".brulion/bookmarks.json"),
            "{label} list message: {}",
            list_err.message
        );
        assert_eq!(
            fs.file(BOOKMARKS).as_deref(),
            Some(bytes.as_slice()),
            "{label} list must leave file byte-for-byte intact"
        );

        let save_err = fails(
            &mut shell,
            "bookmarks.save",
            json!({
                "items": [{ "id": "bmg-1", "kind": "group", "title": "Nowa grupa 1", "items": [] }]
            }),
        );
        assert_eq!(save_err.code, "store_unreadable", "{label} save");
        assert!(
            save_err.message.contains(".brulion/bookmarks.json"),
            "{label} save message: {}",
            save_err.message
        );
        assert_eq!(
            fs.file(BOOKMARKS).as_deref(),
            Some(bytes.as_slice()),
            "{label} save must leave file byte-for-byte intact"
        );
    }

    // Permission-denied `.brulion/bookmarks.json` also refuses both list and save.
    fs.write_file(BOOKMARKS, &whole, None);
    fs.set_permissions(BOOKMARKS, false, true, false);
    assert_eq!(
        fails(&mut shell, "bookmarks.list", json!({})).code,
        "store_unreadable"
    );
    assert_eq!(
        fails(
            &mut shell,
            "bookmarks.save",
            json!({ "items": [], "baseItems": [] })
        )
        .code,
        "store_unreadable"
    );
    fs.set_permissions(BOOKMARKS, true, true, false);
    assert_eq!(fs.file(BOOKMARKS).as_deref(), Some(whole.as_slice()));
}

#[test]
fn damaged_obsidian_fallback_refuses_when_brulion_bookmarks_is_absent() {
    let fs = notebook();
    fs.mkdir_p("/vault/.obsidian");
    let whole = sample_valid_bookmarks();
    let truncated = whole[..whole.len() / 2].to_vec();
    fs.write_file(OBSIDIAN_BOOKMARKS, &truncated, None);

    let mut shell = start_lang(Arc::new(fs.clone()), UiLanguage::En);
    let list_err = fails(&mut shell, "bookmarks.list", json!({}));
    assert_eq!(list_err.code, "store_unreadable");
    assert!(list_err.message.contains(".obsidian/bookmarks.json"));

    let save_err = fails(
        &mut shell,
        "bookmarks.save",
        json!({ "items": [{ "id": "b1", "kind": "file", "title": "Start", "path": "Start.md" }] }),
    );
    assert_eq!(save_err.code, "store_unreadable");
    assert_eq!(fs.file(BOOKMARKS), None);
    assert_eq!(fs.file(OBSIDIAN_BOOKMARKS), Some(truncated));
}

#[test]
fn save_from_older_list_preserves_externally_added_bookmarks_and_applies_local_deltas() {
    let fs = notebook();
    let start_item = BookmarkItemDto {
        id: "bm-start".into(),
        kind: "file".into(),
        title: "Start".into(),
        path: Some("Start.md".into()),
        subpath: None,
        query: None,
        items: vec![],
    };
    let zdzblo_item = BookmarkItemDto {
        id: "bm-zdzblo".into(),
        kind: "file".into(),
        title: "Źdźbło".into(),
        path: Some("Źdźbło.md".into()),
        subpath: None,
        query: None,
        items: vec![],
    };
    let group_item = BookmarkItemDto {
        id: "bmg-1".into(),
        kind: "group".into(),
        title: "Nowa grupa 1".into(),
        path: None,
        subpath: None,
        query: None,
        items: vec![],
    };

    // Initial state on disk: [Start]
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "items": [{ "id": "bm-start", "type": "file", "title": "Start", "path": "Start.md" }]
        }))
        .unwrap()
        .as_slice(),
        None,
    );

    let mut shell = open(&fs);
    let base: BookmarksListResult = call(&mut shell, "bookmarks.list", json!({}));
    assert_eq!(base.items, vec![start_item.clone()]);

    // Another program / sync adds "Źdźbło" to `.brulion/bookmarks.json` while the panel still
    // holds `base` = [Start].
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "schemaVersion": 2,
            "items": [
                { "id": "bm-start", "type": "file", "title": "Start", "path": "Start.md", "ctime": 12345 },
                { "id": "bm-zdzblo", "type": "file", "title": "Źdźbło", "path": "Źdźbło.md" }
            ]
        }))
        .unwrap()
        .as_slice(),
        None,
    );

    // Panel clicks "New group" using its older list (`baseItems: [Start]`).
    let saved: BookmarksListResult = call(
        &mut shell,
        "bookmarks.save",
        json!({
            "baseItems": [&start_item],
            "items": [&start_item, &group_item]
        }),
    );
    let titles: Vec<&str> = saved.items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, vec!["Start", "Źdźbło", "Nowa grupa 1"]);

    // Unknown top-level and item fields from disk were preserved.
    let raw: Value = serde_json::from_slice(&fs.file(BOOKMARKS).unwrap()).unwrap();
    assert_eq!(raw["schemaVersion"], json!(2));
    assert_eq!(raw["items"][0]["ctime"], json!(12345));

    // Next, another program adds "Gęś" externally while the panel (holding `[Start, Źdźbło, Nowa grupa 1]`)
    // removes "Start".
    let prev = saved.items.clone();
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "items": [
                { "id": "bm-start", "type": "file", "title": "Start", "path": "Start.md" },
                { "id": "bm-zdzblo", "type": "file", "title": "Źdźbło", "path": "Źdźbło.md" },
                { "id": "bmg-1", "type": "group", "title": "Nowa grupa 1" },
                { "id": "bm-ges", "type": "file", "title": "Gęś", "path": "Gęś.md" }
            ]
        }))
        .unwrap()
        .as_slice(),
        None,
    );
    let after_remove: BookmarksListResult = call(
        &mut shell,
        "bookmarks.save",
        json!({
            "baseItems": prev,
            "items": [&zdzblo_item, &group_item]
        }),
    );
    let titles_after: Vec<&str> = after_remove
        .items
        .iter()
        .map(|i| i.title.as_str())
        .collect();
    assert_eq!(titles_after, vec!["Źdźbło", "Nowa grupa 1", "Gęś"]);
}

#[test]
fn idless_obsidian_prepend_and_nested_group_merges_preserve_external_additions() {
    let fs = notebook();
    // ID-less Obsidian format on disk: [Start]
    fs.write_file(
        BOOKMARKS,
        br#"{"items":[{"type":"file","path":"Start.md","title":"Start"}]}"#,
        None,
    );

    let mut shell = open(&fs);
    let base: BookmarksListResult = call(&mut shell, "bookmarks.list", json!({}));
    assert_eq!(base.items.len(), 1);

    // Obsidian prepends "Źdźbło" WITHOUT an "id" field.
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "items": [
                { "type": "file", "path": "Źdźbło.md", "title": "Źdźbło" },
                { "type": "file", "path": "Start.md", "title": "Start" }
            ]
        }))
        .unwrap()
        .as_slice(),
        None,
    );

    // User removes "Start" using `base`: "Źdźbło" must stay!
    let saved: BookmarksListResult = call(
        &mut shell,
        "bookmarks.save",
        json!({
            "baseItems": base.items,
            "items": []
        }),
    );
    assert_eq!(saved.items.len(), 1);
    assert_eq!(saved.items[0].title, "Źdźbło");

    // Nested group: external program adds "Źdźbło" inside group `g1` while user removes child `c1`.
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "items": [{
                "id": "g1",
                "type": "group",
                "title": "Projekt",
                "items": [
                    { "id": "c1", "type": "file", "title": "Start", "path": "Start.md" },
                    { "id": "c2", "type": "file", "title": "Plan", "path": "Plan.md" }
                ]
            }]
        }))
        .unwrap()
        .as_slice(),
        None,
    );
    let nested_base: BookmarksListResult = call(&mut shell, "bookmarks.list", json!({}));
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "items": [{
                "id": "g1",
                "type": "group",
                "title": "Projekt",
                "items": [
                    { "id": "c1", "type": "file", "title": "Start", "path": "Start.md" },
                    { "id": "c2", "type": "file", "title": "Plan", "path": "Plan.md" },
                    { "id": "c3", "type": "file", "title": "Źdźbło", "path": "Źdźbło.md" }
                ]
            }]
        }))
        .unwrap()
        .as_slice(),
        None,
    );
    let nested_saved: BookmarksListResult = call(
        &mut shell,
        "bookmarks.save",
        json!({
            "baseItems": nested_base.items,
            "items": [{
                "id": "g1",
                "kind": "group",
                "title": "Projekt",
                "items": [
                    { "id": "c2", "kind": "file", "title": "Plan", "path": "Plan.md" }
                ]
            }]
        }),
    );
    let child_titles: Vec<&str> = nested_saved.items[0]
        .items
        .iter()
        .map(|c| c.title.as_str())
        .collect();
    assert_eq!(child_titles, vec!["Plan", "Źdźbło"]);
}

#[test]
fn concurrent_sync_during_save_retries_or_refuses_without_losing_synced_bookmarks() {
    let fs = notebook();
    fs.write_file(
        BOOKMARKS,
        serde_json::to_vec(&json!({
            "items": [{ "id": "bm-1", "type": "file", "title": "Start", "path": "Start.md" }]
        }))
        .unwrap()
        .as_slice(),
        None,
    );

    let meanwhile = Meanwhile::new(&fs);
    let mut shell = start_lang(meanwhile.clone(), UiLanguage::Pl);
    let base: BookmarksListResult = call(&mut shell, "bookmarks.list", json!({}));

    let synced_once = serde_json::to_vec(&json!({
        "items": [
            { "id": "bm-1", "type": "file", "title": "Start", "path": "Start.md" },
            { "id": "bm-sync", "type": "file", "title": "Źdźbło", "path": "Źdźbło.md" }
        ]
    }))
    .unwrap();
    meanwhile.sync_before_writes(BOOKMARKS, vec![synced_once]);

    let saved: BookmarksListResult = call(
        &mut shell,
        "bookmarks.save",
        json!({
            "baseItems": base.items,
            "items": [
                { "id": "bm-1", "kind": "file", "title": "Start", "path": "Start.md" },
                { "id": "bmg-local", "kind": "group", "title": "Grupa", "items": [] }
            ]
        }),
    );
    let titles: Vec<&str> = saved.items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, vec!["Start", "Źdźbło", "Grupa"]);

    // If the file changes on BOTH attempts, refuse with `store_changed` and keep the latest synced bytes.
    let first = serde_json::to_vec(&json!({
        "items": [{ "id": "bm-a", "type": "file", "title": "A", "path": "A.md" }]
    }))
    .unwrap();
    let second = serde_json::to_vec(&json!({
        "items": [{ "id": "bm-b", "type": "file", "title": "Żółw", "path": "Żółw.md" }]
    }))
    .unwrap();
    meanwhile.sync_before_writes(BOOKMARKS, vec![first, second.clone()]);
    let err = fails(
        &mut shell,
        "bookmarks.save",
        json!({
            "baseItems": saved.items,
            "items": [
                { "id": "bm-1", "kind": "file", "title": "Start", "path": "Start.md" }
            ]
        }),
    );
    assert_eq!(err.code, "store_changed");
    assert_eq!(fs.file(BOOKMARKS), Some(second));
}
