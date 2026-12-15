//! The index cache when a notebook opens (docs/PERFORMANCE.md "Cold start: the index cache"):
//! `<notebook>/.brulion/state/index-cache.bin` holds every note's parse and the full-text index,
//! an open parses only the notes that changed since it was written, a cache that cannot be
//! trusted is not used, and the file is written by the host's calls — never by an RPC.

use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, INDEX_CACHE_FILE, IndexCacheConfig, IndexLoadStats, PlatformKind, ShellConfig,
    UiLanguage, WorkerJob, WorkerPool,
};
use brulion_host::Clock;
use brulion_vault::memfs::MemFs;
use brulion_vault::{CreateError, FsWriter, Meta, Replaced, VaultFs};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const NOTES: usize = 36;
const VAULT: &str = "/notatnik";
const QUIET_MS: u64 = 5_000;
const MAX_DIRTY_MS: u64 = 600_000;

/// A clock the test moves by hand.
struct ManualClock(AtomicU64);

impl ManualClock {
    fn new() -> Arc<Self> {
        Arc::new(Self(AtomicU64::new(1_000)))
    }

    fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_utc_ms(&self) -> i64 {
        1_797_163_200_000
    }

    fn now_local(&self) -> DateTime {
        date(2026, 12, 14).at(9, 0, 0, 0)
    }

    fn monotonic_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Something [`CountingFs`] does the first time `path` is looked at after the notebook's folder
/// was listed (`Vault::open`'s scan): a change by another program while the index loads.
type StatHook = (String, Box<dyn FnOnce() + Send>);

/// Counts the whole-file reads of every path (the notes an open reads).
struct CountingFs {
    inner: MemFs,
    reads: Mutex<HashMap<String, u32>>,
    listed: AtomicBool,
    on_stat: Mutex<Option<StatHook>>,
}

impl CountingFs {
    fn new(inner: MemFs) -> Arc<Self> {
        Arc::new(Self {
            inner,
            reads: Mutex::new(HashMap::new()),
            listed: AtomicBool::new(false),
            on_stat: Mutex::new(None),
        })
    }

    /// Runs `hook` once, when `path` is first looked at after the notebook's folder was listed.
    fn on_stat_after_scan(&self, path: &str, hook: impl FnOnce() + Send + 'static) {
        *self.on_stat.lock().unwrap() = Some((path.to_owned(), Box::new(hook)));
    }

    /// Whether the hook of [`Self::on_stat_after_scan`] ran.
    fn hook_ran(&self) -> bool {
        self.on_stat.lock().unwrap().is_none()
    }

    fn count(&self, path: &str) {
        *self
            .reads
            .lock()
            .unwrap()
            .entry(path.to_owned())
            .or_default() += 1;
    }

    /// How often each Markdown note was read since the last call.
    fn take_note_reads(&self) -> HashMap<String, u32> {
        std::mem::take(&mut *self.reads.lock().unwrap())
            .into_iter()
            .filter(|(path, _)| path.ends_with(".md"))
            .collect()
    }
}

impl VaultFs for CountingFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        if self.listed.load(Ordering::SeqCst) {
            let hook = {
                let mut slot = self.on_stat.lock().unwrap();
                match slot.as_ref() {
                    Some((at, _)) if at == path => slot.take().map(|(_, hook)| hook),
                    _ => None,
                }
            };
            if let Some(hook) = hook {
                hook();
            }
        }
        self.inner.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.inner.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        if path.trim_end_matches('/') == VAULT {
            self.listed.store(true, Ordering::SeqCst);
        }
        self.inner.read_dir(path)
    }
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        self.count(path);
        self.inner.read(path, limit)
    }
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.count(path);
        self.inner.open_read(path)
    }
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.inner.create_new(path)
    }
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        self.inner.create_truncate(path)
    }
    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.inner.sync_file(path)
    }
    fn copy_permissions(&self, from: &str, to: &str) {
        self.inner.copy_permissions(from, to);
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        self.inner.rename(from, to)
    }
    fn replace(&self, from: &str, to: &str) -> Replaced {
        self.inner.replace(from, to)
    }
    fn remove_file(&self, path: &str) -> bool {
        self.inner.remove_file(path)
    }
    fn remove_dir(&self, path: &str) -> bool {
        self.inner.remove_dir(path)
    }
    fn remove_dir_all(&self, path: &str) -> bool {
        self.inner.remove_dir_all(path)
    }
    fn create_dir(&self, path: &str) -> bool {
        self.inner.create_dir(path)
    }
    fn create_dir_all(&self, path: &str) -> bool {
        self.inner.create_dir_all(path)
    }
    fn storage_id(&self, path: &str) -> String {
        self.inner.storage_id(path)
    }
    fn syncs(&self) -> bool {
        self.inner.syncs()
    }
    fn monotonic_ns(&self) -> u64 {
        self.inner.monotonic_ns()
    }
    fn sleep_ms(&self, ms: u64) {
        self.inner.sleep_ms(ms);
    }
}

fn note_text(i: usize) -> String {
    let next = (i + 1) % NOTES;
    format!(
        "# Notatka {i}\n\
         - TODO Zadanie znacznik{i:03}: zażółć gęślą jaźń #pilne\n\
         - Zwykły blok z linkiem [[Notatka {next}]] i słowem kaczeńce #projekt\n\
         \x20 - Zagnieżdżony blok ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ numer {i}\n\
         - DONE Skończone zadanie {i} #projekt/pod-tag\n\
         - [ ] Pole wyboru {i} z odwołaniem do [[Wspólna strona]]\n"
    )
}

fn note_path(root: &str, i: usize) -> String {
    format!("{root}/Notatka {i}.md")
}

fn notebook_at(root: &str) -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(root);
    for i in 0..NOTES {
        fs.write_file(&note_path(root, i), note_text(i).as_bytes(), None);
    }
    fs.write_file(
        &format!("{root}/Wspólna strona.md"),
        "# Wspólna strona\n- Tu trafiają odwołania. Żółw i kaczeńce.\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{root}/journals/2026_12_13.md"),
        "- Dziennik: spotkanie w sprawie [[Notatka 3]] #pilne\n- TODO Zadzwonić do Łucji\n"
            .as_bytes(),
        None,
    );
    fs.write_file(&format!("{root}/obrazek.png"), b"\x89PNG not really", None);
    fs
}

fn notebook() -> MemFs {
    notebook_at(VAULT)
}

/// Every Markdown note of the test notebook.
const MARKDOWN_NOTES: usize = NOTES + 2;

fn cache_config() -> IndexCacheConfig {
    IndexCacheConfig {
        min_notes: 0,
        first_save_quiet_ms: QUIET_MS,
        max_dirty_ms: MAX_DIRTY_MS,
        ..IndexCacheConfig::default()
    }
}

fn open_with(
    fs: Arc<dyn VaultFs>,
    clock: &Arc<ManualClock>,
    root: &str,
    index_cache: Option<IndexCacheConfig>,
) -> AppShell {
    open_with_workers(fs, clock, root, index_cache, WorkerPool::default())
}

fn open_with_workers(
    fs: Arc<dyn VaultFs>,
    clock: &Arc<ManualClock>,
    root: &str,
    index_cache: Option<IndexCacheConfig>,
    index_load_workers: WorkerPool,
) -> AppShell {
    let shell = AppShell::new(
        fs,
        Arc::clone(clock) as Arc<dyn Clock>,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            vault_path: Some(root.to_owned()),
            time_zone: TimeZone::get("Europe/Warsaw").expect("zone"),
            index_cache,
            index_load_workers,
            ..ShellConfig::default()
        },
    );
    assert_eq!(shell.active_vault_path(), Some(root), "the notebook opened");
    shell
}

fn open_cached(fs: &MemFs, clock: &Arc<ManualClock>) -> AppShell {
    open_with(Arc::new(fs.clone()), clock, VAULT, Some(cache_config()))
}

fn open_plain(fs: &MemFs) -> AppShell {
    open_with(Arc::new(fs.clone()), &ManualClock::new(), VAULT, None)
}

fn stats(shell: &AppShell) -> IndexLoadStats {
    shell
        .index_load_stats()
        .expect("a notebook is open")
        .clone()
}

fn cache_file(root: &str) -> String {
    format!("{root}/.brulion/state/{INDEX_CACHE_FILE}")
}

fn cache_bytes(fs: &MemFs) -> Option<Vec<u8>> {
    fs.file(&cache_file(VAULT))
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// The pages a `search.query` answer found.
fn result_pages(answer: &Value) -> Vec<String> {
    answer["results"]
        .as_array()
        .expect("results")
        .iter()
        .filter_map(|r| r["pageId"].as_str().map(str::to_owned))
        .collect()
}

fn pending_search(shell: &AppShell) -> usize {
    shell
        .active_index()
        .expect("a notebook is open")
        .pending_search_documents()
}

/// Builds the whole full-text index (as the host's warm-up does after a start).
fn warm_search(shell: &mut AppShell) {
    while shell.warm_search_index(1_000) {}
    assert_eq!(pending_search(shell), 0);
}

/// Opens the notebook with the cache on, builds the full-text index and writes the cache the
/// way the host does when the app goes to the background.
fn write_cache(fs: &MemFs) {
    let clock = ManualClock::new();
    let mut shell = open_cached(fs, &clock);
    warm_search(&mut shell);
    let step = shell.save_index_cache();
    assert!(step.saved_bytes.is_some_and(|b| b > 0), "{step:?}");
    assert!(cache_bytes(fs).is_some(), "the cache file is there");
}

/// What the app answers from the index and the full-text index: searches (Polish letters, a
/// phrase, a title, a tag, nothing), tags, tasks, backlinks, the graph, the tree, a page.
fn answers(shell: &mut AppShell) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for query in [
        "kaczeńce",
        "zażółć gęślą jaźń",
        "ąćęłńóśźż",
        "ĄĆĘŁŃÓŚŹŻ",
        "Notatka 7",
        "Żółw",
        "Łucji",
        "#pilne",
        "pod-tag",
        "tego słowa nie ma nigdzie",
    ] {
        out.push((
            format!("search.query {query}"),
            rpc(shell, "search.query", json!({ "query": query })),
        ));
    }
    out.push(("tags.list".into(), rpc(shell, "tags.list", json!({}))));
    out.push((
        "tags.blocks".into(),
        rpc(shell, "tags.blocks", json!({ "tag": "projekt" })),
    ));
    out.push(("tasks.list".into(), rpc(shell, "tasks.list", json!({}))));
    out.push((
        "tasks.list zażółć".into(),
        rpc(shell, "tasks.list", json!({ "query": "zażółć" })),
    ));
    for page in ["Wspólna strona.md", "Notatka 3.md", "Notatka 0.md"] {
        out.push((
            format!("page.backlinks {page}"),
            rpc(shell, "page.backlinks", json!({ "pageId": page })),
        ));
        out.push((
            format!("page.read {page}"),
            rpc(shell, "page.read", json!({ "pageId": page })),
        ));
        out.push((
            format!("page.outline {page}"),
            rpc(shell, "page.outline", json!({ "pageId": page })),
        ));
    }
    out.push(("graph.data".into(), rpc(shell, "graph.data", json!({}))));
    out.push(("tree.list".into(), rpc(shell, "tree.list", json!({}))));
    out.push(("journal.list".into(), rpc(shell, "journal.list", json!({}))));
    out.push(("vault.status".into(), rpc(shell, "vault.status", json!({}))));
    out
}

/// Block ids are numbered by each shell as its pages are read (`blk-28`): not part of what
/// the index answers.
fn without_session_ids(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some(number) = text.strip_prefix("blk-")
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
            {
                *text = "blk".to_owned();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(without_session_ids),
        Value::Object(fields) => fields.values_mut().for_each(without_session_ids),
        _ => {}
    }
}

fn assert_same_answers(with_cache: &mut AppShell, without: &mut AppShell) {
    let cached = answers(with_cache);
    let plain = answers(without);
    assert_eq!(cached.len(), plain.len());
    for ((name, mut a), (_, mut b)) in cached.into_iter().zip(plain) {
        without_session_ids(&mut a);
        without_session_ids(&mut b);
        assert_eq!(a, b, "{name} differs with the index cache");
    }
}

// ---- reading ------------------------------------------------------------------------------------

#[test]
fn a_second_open_of_an_unchanged_notebook_parses_no_note() {
    let mem = notebook();
    let fs = CountingFs::new(mem.clone());
    let clock = ManualClock::new();

    let mut first = open_with(fs.clone(), &clock, VAULT, Some(cache_config()));
    let cold = stats(&first);
    assert_eq!(cold.cache, "absent");
    assert_eq!(cold.parsed, MARKDOWN_NOTES, "{cold:?}");
    assert_eq!(cold.from_cache, 0);
    assert_eq!(cold.attachments, 1);
    let cold_reads = fs.take_note_reads();
    assert_eq!(cold_reads.len(), MARKDOWN_NOTES);
    warm_search(&mut first);
    assert!(first.save_index_cache().saved_bytes.is_some());
    drop(first);
    let _ = fs.take_note_reads();

    let second = open_with(fs.clone(), &clock, VAULT, Some(cache_config()));
    let warm = stats(&second);
    assert_eq!(warm.cache, "used");
    assert_eq!(warm.parsed, 0, "no note is parsed again: {warm:?}");
    assert_eq!(warm.from_cache, MARKDOWN_NOTES);
    assert_eq!(warm.records_rejected, 0);
    assert!(
        warm.search_from_cache,
        "the full-text index comes from the cache"
    );
    assert_eq!(
        pending_search(&second),
        0,
        "no full-text document is built again"
    );
    // The cache holds a note's parse as offsets into its text, so each note is still read —
    // exactly once, never a second time for the full-text index.
    let warm_reads = fs.take_note_reads();
    assert_eq!(warm_reads.len(), MARKDOWN_NOTES, "{warm_reads:?}");
    assert!(warm_reads.values().all(|&n| n == 1), "{warm_reads:?}");
}

#[test]
fn only_the_note_that_changed_is_parsed_again() {
    let fs = notebook();
    write_cache(&fs);

    let changed = note_path(VAULT, 5);
    fs.write_file(
        &changed,
        "# Notatka 5\n- Zupełnie nowa treść: źdźbło trawy [[Notatka 9]] #świeży\n".as_bytes(),
        None,
    );
    let clock = ManualClock::new();
    let mut cached = open_cached(&fs, &clock);
    let s = stats(&cached);
    assert_eq!(s.cache, "used");
    assert_eq!(s.parsed, 1, "{s:?}");
    assert_eq!(s.from_cache, MARKDOWN_NOTES - 1);
    assert_eq!(
        pending_search(&cached),
        1,
        "only its full-text document is built"
    );

    let found = rpc(&mut cached, "search.query", json!({ "query": "źdźbło" }));
    assert_eq!(
        found["results"].as_array().map(Vec::len),
        Some(1),
        "{found}"
    );
    // What the note said before is not found in it any more (the search is fuzzy: its
    // neighbours' markers still match).
    let old = rpc(
        &mut cached,
        "search.query",
        json!({ "query": "znacznik005" }),
    );
    assert!(
        !result_pages(&old).contains(&"Notatka 5.md".to_owned()),
        "{old}"
    );
    assert!(
        result_pages(&old).contains(&"Notatka 4.md".to_owned()),
        "{old}"
    );
    assert_same_answers(&mut cached, &mut open_plain(&fs));
}

#[test]
fn a_change_that_keeps_size_and_time_is_still_seen() {
    let fs = notebook();
    write_cache(&fs);
    // Another program rewrote the note with text of the same length and put the old time back.
    let path = note_path(VAULT, 7);
    let before = String::from_utf8(fs.file(&path).expect("note")).expect("utf-8");
    let after = before.replace("kaczeńce", "kaczeńcy");
    assert_eq!(before.len(), after.len());
    assert_ne!(before, after);
    assert!(fs.rewrite_keeping_stamp(&path, after.as_bytes()));

    let mut cached = open_cached(&fs, &ManualClock::new());
    let s = stats(&cached);
    assert_eq!(s.parsed, 1, "{s:?}");
    let found = rpc(&mut cached, "search.query", json!({ "query": "kaczeńcy" }));
    assert_eq!(
        found["results"].as_array().map(Vec::len),
        Some(1),
        "{found}"
    );
    assert_same_answers(&mut cached, &mut open_plain(&fs));
}

#[test]
fn a_new_note_is_parsed_and_a_deleted_one_is_gone() {
    let fs = notebook();
    write_cache(&fs);

    fs.write_file(
        &format!("{VAULT}/Zupełnie nowa.md"),
        "# Zupełnie nowa\n- TODO Świeże zadanie z linkiem [[Notatka 1]] #nowy\n".as_bytes(),
        None,
    );
    assert!(fs.remove_file(&note_path(VAULT, 11)));

    let mut cached = open_cached(&fs, &ManualClock::new());
    let s = stats(&cached);
    assert_eq!(s.cache, "used");
    assert_eq!(s.parsed, 1, "only the new note: {s:?}");
    assert_eq!(s.from_cache, MARKDOWN_NOTES - 1, "{s:?}");

    let gone = rpc(
        &mut cached,
        "search.query",
        json!({ "query": "znacznik011" }),
    );
    assert!(
        !result_pages(&gone).contains(&"Notatka 11.md".to_owned()),
        "{gone}"
    );
    assert!(
        result_pages(&gone).contains(&"Notatka 10.md".to_owned()),
        "{gone}"
    );
    assert!(
        cached
            .handle_rpc("page.read", json!({ "pageId": "Notatka 11.md" }))
            .is_err(),
        "the deleted note is no page any more"
    );
    let new = rpc(&mut cached, "search.query", json!({ "query": "Świeże" }));
    assert_eq!(new["results"].as_array().map(Vec::len), Some(1), "{new}");
    assert_same_answers(&mut cached, &mut open_plain(&fs));
}

#[test]
fn answers_are_the_same_with_and_without_the_cache() {
    let fs = notebook();
    let mut plain = open_plain(&fs);
    assert_eq!(stats(&plain).cache, "none");
    assert_eq!(stats(&plain).parsed, MARKDOWN_NOTES);

    // A first open with the cache on (it parses everything, no cache yet).
    let mut cold = open_cached(&fs, &ManualClock::new());
    assert_same_answers(&mut cold, &mut plain);
    drop(cold);

    // A cache with the full-text section.
    write_cache(&fs);
    let mut warm = open_cached(&fs, &ManualClock::new());
    assert!(stats(&warm).search_from_cache);
    assert_eq!(stats(&warm).parsed, 0);
    assert_same_answers(&mut warm, &mut plain);
    // The searches above found something at all (the comparison is not of two empty lists).
    let hits = rpc(&mut warm, "search.query", json!({ "query": "kaczeńce" }));
    assert!(
        hits["results"]
            .as_array()
            .is_some_and(|r| r.len() > NOTES / 2),
        "{hits}"
    );
}

#[test]
fn a_cache_without_the_full_text_section_gives_the_same_answers() {
    let fs = notebook();
    // Saved before the full-text index was built: the notes only.
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    assert_eq!(pending_search(&shell), MARKDOWN_NOTES);
    assert!(shell.save_index_cache().saved_bytes.is_some());
    drop(shell);

    let mut warm = open_cached(&fs, &ManualClock::new());
    let s = stats(&warm);
    assert_eq!(s.cache, "used");
    assert_eq!(s.parsed, 0);
    // (The section is there, with no document in it yet.)
    assert_eq!(pending_search(&warm), MARKDOWN_NOTES);
    assert_same_answers(&mut warm, &mut open_plain(&fs));
}

// ---- loading on the host's threads ----------------------------------------------------------------

/// How many threads the tests' load pool lends.
const LOAD_THREADS: usize = 3;

/// A host's pool of real threads (as `src-tauri` lends them to an open), counting its jobs.
fn load_pool() -> (WorkerPool, Arc<AtomicUsize>) {
    let started = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&started);
    let pool = WorkerPool::new(LOAD_THREADS, move |job: WorkerJob| {
        count.fetch_add(1, Ordering::SeqCst);
        std::thread::Builder::new()
            .name("test-index-load".to_owned())
            .spawn(job)
            .expect("a load thread");
    });
    (pool, started)
}

/// Opens `fs` with the load pool and checks that its threads did the work.
fn open_on_threads(fs: Arc<dyn VaultFs>, index_cache: Option<IndexCacheConfig>) -> AppShell {
    let (pool, started) = load_pool();
    let shell = open_with_workers(fs, &ManualClock::new(), VAULT, index_cache, pool);
    let s = stats(&shell);
    assert_eq!(s.workers, LOAD_THREADS, "{s:?}");
    assert_eq!(
        started.load(Ordering::SeqCst),
        LOAD_THREADS,
        "every lent thread got a job"
    );
    shell
}

/// [`open_on_threads`], and the full-text documents the workers prepared came with the notes:
/// nothing is left for `warm_search_index`.
fn open_threaded(fs: Arc<dyn VaultFs>, index_cache: Option<IndexCacheConfig>) -> AppShell {
    let mut shell = open_on_threads(fs, index_cache);
    assert_eq!(
        pending_search(&shell),
        0,
        "the workers' full-text documents were adopted: {:?}",
        stats(&shell)
    );
    assert!(
        !shell.warm_search_index(1_000),
        "nothing is left for the warm-up"
    );
    shell
}

#[test]
fn a_threaded_open_without_a_cache_gives_the_answers_of_an_inline_one() {
    let fs = notebook();
    let mut threaded = open_threaded(Arc::new(fs.clone()), None);
    let s = stats(&threaded);
    assert_eq!(s.cache, "none");
    assert_eq!((s.parsed, s.from_cache), (MARKDOWN_NOTES, 0), "{s:?}");
    assert!(!s.search_from_cache);
    assert_same_answers(&mut threaded, &mut open_plain(&fs));

    // The cache on but no file yet: the same.
    let mut cold = open_threaded(Arc::new(fs.clone()), Some(cache_config()));
    assert_eq!(stats(&cold).cache, "absent");
    assert_same_answers(&mut cold, &mut open_plain(&fs));
    // A cache written after a threaded open is the one an inline open writes.
    assert!(cold.save_index_cache().saved_bytes.is_some());
    drop(cold);
    let mut warm = open_cached(&fs, &ManualClock::new());
    let w = stats(&warm);
    assert_eq!((w.parsed, w.from_cache), (0, MARKDOWN_NOTES), "{w:?}");
    assert!(w.search_from_cache);
    assert_eq!(pending_search(&warm), 0);
    assert_same_answers(&mut warm, &mut open_plain(&fs));
}

#[test]
fn a_threaded_open_from_the_cache_gives_the_answers_of_an_inline_one() {
    let fs = notebook();
    write_cache(&fs);
    let mut threaded = open_threaded(Arc::new(fs.clone()), Some(cache_config()));
    let s = stats(&threaded);
    assert_eq!(s.cache, "used");
    assert_eq!((s.parsed, s.from_cache), (0, MARKDOWN_NOTES), "{s:?}");
    assert!(s.search_from_cache);
    let mut inline = open_cached(&fs, &ManualClock::new());
    assert_same_answers(&mut threaded, &mut inline);
    assert_same_answers(&mut threaded, &mut open_plain(&fs));

    // One note changed, one new, one gone since the cache was written: those are parsed on the
    // threads, their documents set on the cache's full-text index.
    fs.write_file(
        &note_path(VAULT, 5),
        "# Notatka 5\n- Zupełnie nowa treść: źdźbło trawy [[Notatka 9]] #świeży\n".as_bytes(),
        None,
    );
    fs.write_file(
        &format!("{VAULT}/Zupełnie nowa.md"),
        "# Zupełnie nowa\n- TODO Świeże zadanie z linkiem [[Notatka 1]] #nowy\n".as_bytes(),
        None,
    );
    assert!(fs.remove_file(&note_path(VAULT, 11)));
    let mut threaded = open_threaded(Arc::new(fs.clone()), Some(cache_config()));
    let s = stats(&threaded);
    assert_eq!((s.parsed, s.from_cache), (2, MARKDOWN_NOTES - 2), "{s:?}");
    let found = rpc(&mut threaded, "search.query", json!({ "query": "źdźbło" }));
    assert_eq!(result_pages(&found), vec!["Notatka 5.md".to_owned()]);
    let gone = rpc(
        &mut threaded,
        "search.query",
        json!({ "query": "znacznik011" }),
    );
    assert!(
        !result_pages(&gone).contains(&"Notatka 11.md".to_owned()),
        "{gone}"
    );
    assert_same_answers(&mut threaded, &mut open_cached(&fs, &ManualClock::new()));
    assert_same_answers(&mut threaded, &mut open_plain(&fs));
}

#[test]
fn a_threaded_open_of_a_cache_saved_before_the_full_text_index_was_built() {
    let fs = notebook();
    // Saved before the full-text index was built: the notes only.
    let mut shell = open_cached(&fs, &ManualClock::new());
    assert!(shell.save_index_cache().saved_bytes.is_some());
    drop(shell);

    // The notes come from the cache; its section has no document of them, and the workers make
    // none for a note from a cache with a section: as after an inline open, the warm-up builds
    // them (not on the thread that opens the notebook).
    let mut threaded = open_on_threads(Arc::new(fs.clone()), Some(cache_config()));
    let s = stats(&threaded);
    assert_eq!((s.parsed, s.from_cache), (0, MARKDOWN_NOTES), "{s:?}");
    assert_eq!(pending_search(&threaded), MARKDOWN_NOTES);
    assert_same_answers(&mut threaded, &mut open_plain(&fs));
    warm_search(&mut threaded);
    assert_same_answers(&mut threaded, &mut open_plain(&fs));
}

/// The new text of "Notatka 3", written by another program while the notebook loads.
const CHANGED_WHILE_LOADING: &str = "# Notatka 3\n- Przepisana w trakcie otwierania: źdźbło [[Notatka 4]] #świeży\n- TODO Nowe zadanie\n";

/// Opens the notebook with `workers` while another program rewrites "Notatka 3" — after the
/// open listed the folder, before any note is read — and checks that the index holds the new
/// text.
fn open_with_a_change_while_loading(mem: &MemFs, workers: WorkerPool) -> AppShell {
    let fs = CountingFs::new(mem.clone());
    let disk = mem.clone();
    fs.on_stat_after_scan(&cache_file(VAULT), move || {
        disk.write_file(&note_path(VAULT, 3), CHANGED_WHILE_LOADING.as_bytes(), None);
    });
    let mut shell = open_with_workers(
        fs.clone(),
        &ManualClock::new(),
        VAULT,
        Some(cache_config()),
        workers,
    );
    assert!(fs.hook_ran(), "the note changed while the index loaded");
    let found = rpc(&mut shell, "search.query", json!({ "query": "źdźbło" }));
    assert_eq!(result_pages(&found), vec!["Notatka 3.md".to_owned()]);
    let page = rpc(&mut shell, "page.read", json!({ "pageId": "Notatka 3.md" }));
    assert!(
        page.to_string().contains("Przepisana w trakcie otwierania"),
        "{page}"
    );
    shell
}

#[test]
fn a_note_changed_while_a_threaded_open_loads_is_indexed_as_an_inline_open_does() {
    for with_cache in [false, true] {
        let disk = || {
            let fs = notebook();
            if with_cache {
                write_cache(&fs);
            }
            fs
        };
        let (threaded_disk, inline_disk) = (disk(), disk());

        let (pool, _) = load_pool();
        let mut threaded = open_with_a_change_while_loading(&threaded_disk, pool);
        let s = stats(&threaded);
        assert_eq!(s.workers, LOAD_THREADS);
        if with_cache {
            assert_eq!(s.cache, "used");
            assert_eq!((s.parsed, s.from_cache), (1, MARKDOWN_NOTES - 1), "{s:?}");
        } else {
            assert_eq!(s.cache, "absent");
        }
        assert_eq!(pending_search(&threaded), 0, "{s:?}");
        let mut inline = open_with_a_change_while_loading(&inline_disk, WorkerPool::default());
        assert_eq!(stats(&inline).parsed, s.parsed);
        assert_same_answers(&mut threaded, &mut inline);
        assert_same_answers(&mut threaded, &mut open_plain(&threaded_disk));

        // The vault knows the text the workers read: an edit in the app is no conflict.
        rpc(
            &mut threaded,
            "page.write",
            json!({ "pageId": "Notatka 3.md", "content": "# Notatka 3\n- Po zmianie w aplikacji: żuraw\n" }),
        );
        let written = String::from_utf8(threaded_disk.file(&note_path(VAULT, 3)).expect("note"))
            .expect("utf-8");
        assert!(written.contains("żuraw"), "{written}");
    }
}

// ---- a cache that cannot be trusted ----------------------------------------------------------------

/// Opens with the cache at hand and expects it refused: everything parsed, the same answers.
fn assert_falls_back(fs: &MemFs, config: IndexCacheConfig, why: &str) -> AppShell {
    let clock = ManualClock::new();
    let mut shell = open_with(Arc::new(fs.clone()), &clock, VAULT, Some(config));
    let s = stats(&shell);
    assert!(
        s.cache.starts_with("invalid"),
        "{why}: the cache must be refused, got {s:?}"
    );
    assert_eq!(s.parsed, MARKDOWN_NOTES, "{why}: {s:?}");
    assert_eq!(s.from_cache, 0, "{why}");
    assert!(!s.search_from_cache, "{why}");
    assert_eq!(pending_search(&shell), MARKDOWN_NOTES, "{why}");
    assert_same_answers(&mut shell, &mut open_plain(fs));
    shell
}

#[test]
fn a_corrupt_cache_file_is_ignored() {
    let fs = notebook();
    write_cache(&fs);
    let good = cache_bytes(&fs).expect("cache");

    // Not a cache at all.
    fs.write_file(&cache_file(VAULT), b"to nie jest pamiec podreczna", None);
    assert_falls_back(&fs, cache_config(), "garbage");

    // Empty.
    fs.write_file(&cache_file(VAULT), b"", None);
    assert_falls_back(&fs, cache_config(), "empty");

    // Cut in the middle and near the end (the footer and the checksums go missing).
    for keep in [good.len() / 2, good.len() - 5, 24] {
        fs.write_file(&cache_file(VAULT), &good[..keep], None);
        assert_falls_back(&fs, cache_config(), &format!("truncated to {keep}"));
    }

    // One bit flipped in the directory at the end of the file.
    let mut flipped = good.clone();
    let at = flipped.len() - 40;
    flipped[at] ^= 0x10;
    fs.write_file(&cache_file(VAULT), &flipped, None);
    assert_falls_back(&fs, cache_config(), "a flipped bit");

    // A folder where the file should be.
    assert!(fs.remove_file(&cache_file(VAULT)));
    fs.mkdir_p(&cache_file(VAULT));
    assert_falls_back(&fs, cache_config(), "a folder");
}

#[test]
fn a_flipped_bit_inside_a_note_record_costs_only_that_note() {
    let fs = notebook();
    write_cache(&fs);
    let good = cache_bytes(&fs).expect("cache");
    // Every byte of the first quarter in turn would be slow; a spread of them is enough to hit
    // records. Whatever is hit, the open works and answers as without a cache.
    let mut plain = open_plain(&fs);
    for at in (40..good.len() / 2).step_by(good.len() / 23 + 1) {
        let mut damaged = good.clone();
        damaged[at] ^= 0x04;
        fs.write_file(&cache_file(VAULT), &damaged, None);
        let mut shell = open_cached(&fs, &ManualClock::new());
        let s = stats(&shell);
        assert_eq!(s.parsed + s.from_cache, MARKDOWN_NOTES, "byte {at}: {s:?}");
        assert_same_answers(&mut shell, &mut plain);
    }
}

#[test]
fn a_cache_of_another_parse_configuration_is_ignored() {
    let fs = notebook();
    write_cache(&fs);
    // The journals folder decides which notes are journal days: another parse.
    fs.write_file(
        &format!("{VAULT}/.brulion/config.json"),
        br#"{"journalsFolder":"dziennik"}"#,
        None,
    );
    let shell = assert_falls_back(&fs, cache_config(), "another journals folder");
    assert!(
        stats(&shell).cache.contains("configuration"),
        "{:?}",
        stats(&shell)
    );
}

#[test]
fn a_cache_of_another_notebook_is_ignored() {
    let fs = notebook();
    write_cache(&fs);
    let cache = cache_bytes(&fs).expect("cache");

    // The same notes in another folder, with the first notebook's cache file copied over.
    let other = "/inny notatnik";
    let fs = notebook_at(other);
    fs.write_file(&cache_file(other), &cache, None);
    let clock = ManualClock::new();
    let mut shell = open_with(Arc::new(fs.clone()), &clock, other, Some(cache_config()));
    let s = stats(&shell);
    assert_eq!(s.cache, "invalid: another notebook", "{s:?}");
    assert_eq!(s.parsed, MARKDOWN_NOTES);
    let mut plain = open_with(Arc::new(fs.clone()), &ManualClock::new(), other, None);
    assert_same_answers(&mut shell, &mut plain);
}

#[test]
fn a_cache_of_another_version_or_time_zone_is_ignored() {
    let fs = notebook();
    write_cache(&fs);
    assert_falls_back(
        &fs,
        IndexCacheConfig {
            app_version: "0.0.1-inna".into(),
            ..cache_config()
        },
        "another app version",
    );

    // Task clocks are measured in local time: a parse made in another zone is not this one's.
    let clock = ManualClock::new();
    let shell = AppShell::new(
        Arc::new(fs.clone()),
        Arc::clone(&clock) as Arc<dyn Clock>,
        ShellConfig {
            vault_path: Some(VAULT.to_owned()),
            time_zone: TimeZone::get("America/New_York").expect("zone"),
            index_cache: Some(cache_config()),
            ..ShellConfig::default()
        },
    );
    let s = stats(&shell);
    assert!(s.cache.starts_with("invalid"), "{s:?}");
    assert_eq!(s.parsed, MARKDOWN_NOTES);
}

#[test]
fn a_refused_cache_is_replaced_by_a_good_one() {
    let fs = notebook();
    fs.write_file(&cache_file(VAULT), b"zepsute", None);
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    assert!(stats(&shell).cache.starts_with("invalid"));
    warm_search(&mut shell);
    assert!(shell.save_index_cache().saved_bytes.is_some());
    drop(shell);

    let again = open_cached(&fs, &ManualClock::new());
    assert_eq!(stats(&again).cache, "used");
    assert_eq!(stats(&again).parsed, 0);
}

// ---- writing: never on the RPC path ---------------------------------------------------------------

/// Runs the host's steps until nothing more is asked for right away.
fn run_steps(shell: &mut AppShell) -> Option<u64> {
    let mut saved = None;
    for _ in 0..10_000 {
        let step = shell.index_cache_step();
        assert_eq!(step.failed, None);
        saved = saved.or(step.saved_bytes);
        if step.next_ms != Some(1) {
            return saved;
        }
    }
    panic!("the index cache keeper never came to rest");
}

#[test]
fn an_open_that_parsed_writes_the_cache_a_moment_later_and_no_rpc_does() {
    let fs = notebook();
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    assert_eq!(cache_bytes(&fs), None, "the open itself writes no cache");

    // The app is used: nothing of it writes the cache.
    warm_search(&mut shell);
    rpc(&mut shell, "search.query", json!({ "query": "kaczeńce" }));
    rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": "Notatka 2.md", "content": "# Notatka 2\n- Zmienione przez RPC\n" }),
    );
    rpc(&mut shell, "tasks.list", json!({}));
    assert_eq!(cache_bytes(&fs), None, "an RPC never writes the cache");

    // The host's step before the quiet time is over: nothing yet, and it says when.
    clock.advance(QUIET_MS - 1_000);
    let step = shell.index_cache_step();
    assert_eq!(step.saved_bytes, None);
    assert_eq!(step.next_ms, Some(1_000));
    assert_eq!(cache_bytes(&fs), None);

    clock.advance(1_000);
    let saved = run_steps(&mut shell);
    assert!(saved.is_some_and(|b| b > 0), "{saved:?}");
    let written = cache_bytes(&fs).expect("the cache file");
    assert_eq!(saved, Some(written.len() as u64));

    // The next start uses it, the note changed by the RPC included.
    drop(shell);
    let next = open_cached(&fs, &ManualClock::new());
    let s = stats(&next);
    assert_eq!((s.cache.as_str(), s.parsed), ("used", 0), "{s:?}");
    assert!(s.search_from_cache);
}

#[test]
fn changes_are_written_at_most_every_ten_minutes() {
    let fs = notebook();
    write_cache(&fs);
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    let at_open = cache_bytes(&fs).expect("cache");
    // Everything came from the cache: nothing to write.
    clock.advance(QUIET_MS * 3);
    assert_eq!(run_steps(&mut shell), None);
    assert_eq!(shell.index_cache_step().next_ms, None, "nothing scheduled");

    // Notes change again and again over nine minutes: no write.
    for minute in 0..9 {
        rpc(
            &mut shell,
            "page.write",
            json!({
                "pageId": "Notatka 4.md",
                "content": format!("# Notatka 4\n- Wersja {minute} żółć\n"),
            }),
        );
        // (The host's keeper thread first looks in a minute after the first change: the ten
        // minutes still count from the change, which the RPC itself noted.)
        if minute > 0 {
            assert_eq!(run_steps(&mut shell), None, "minute {minute}");
        }
        assert_eq!(cache_bytes(&fs).as_ref(), Some(&at_open), "minute {minute}");
        clock.advance(60_000);
    }
    let waiting = shell.index_cache_step();
    assert_eq!(waiting.saved_bytes, None);
    assert_eq!(
        waiting.next_ms,
        Some(60_000),
        "ten minutes after the first change"
    );

    // Ten minutes after the first unsaved change: one write, with the last version.
    clock.advance(60_000);
    warm_search(&mut shell);
    assert!(run_steps(&mut shell).is_some());
    let after = cache_bytes(&fs).expect("cache");
    assert_ne!(after, at_open);
    assert_eq!(shell.index_cache_step().next_ms, None);
    drop(shell);

    let next = open_cached(&fs, &ManualClock::new());
    assert_eq!(stats(&next).parsed, 0, "{:?}", stats(&next));
}

#[test]
fn going_to_the_background_writes_what_changed_and_nothing_otherwise() {
    let fs = notebook();
    write_cache(&fs);
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    let at_open = cache_bytes(&fs).expect("cache");

    let idle = shell.save_index_cache();
    assert_eq!(idle.saved_bytes, None, "nothing changed: nothing written");
    assert_eq!(cache_bytes(&fs).as_ref(), Some(&at_open));

    rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": "Notatka 6.md", "content": "# Notatka 6\n- Przed wyjściem z aplikacji\n" }),
    );
    assert_eq!(cache_bytes(&fs).as_ref(), Some(&at_open));
    warm_search(&mut shell);
    let saved = shell.save_index_cache();
    assert!(saved.saved_bytes.is_some(), "{saved:?}");
    assert_ne!(cache_bytes(&fs).as_ref(), Some(&at_open));
    assert_eq!(saved.next_ms, None, "saved: the ten-minute timer is off");

    drop(shell);
    let next = open_cached(&fs, &ManualClock::new());
    assert_eq!(stats(&next).parsed, 0, "{:?}", stats(&next));
}

#[test]
fn closing_the_notebook_writes_what_changed() {
    let fs = notebook();
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    warm_search(&mut shell);
    assert_eq!(cache_bytes(&fs), None);
    rpc(&mut shell, "vault.close", json!({}));
    assert!(
        cache_bytes(&fs).is_some(),
        "the cache is there for the next open"
    );
    assert_eq!(shell.index_cache_step(), Default::default());

    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    let s = stats(&shell);
    assert_eq!((s.cache.as_str(), s.parsed), ("used", 0), "{s:?}");
}

#[test]
fn opening_another_notebook_writes_the_cache_of_the_one_left() {
    let fs = notebook();
    let other = "/drugi";
    fs.mkdir_p(other);
    fs.write_file(&format!("{other}/Jedna.md"), "- jedna\n".as_bytes(), None);
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    warm_search(&mut shell);
    rpc(&mut shell, "vault.open", json!({ "path": other }));
    assert!(cache_bytes(&fs).is_some());
    assert_eq!(shell.index_cache_file(), Some(cache_file(other)));
}

/// A host's pool whose jobs wait until the test runs them (as on another thread).
fn parked_pool() -> (WorkerPool, Arc<Mutex<Vec<WorkerJob>>>) {
    let jobs: Arc<Mutex<Vec<WorkerJob>>> = Arc::new(Mutex::new(Vec::new()));
    let queue = Arc::clone(&jobs);
    let pool = WorkerPool::new(1, move |job| queue.lock().unwrap().push(job));
    (pool, jobs)
}

#[test]
fn with_host_threads_the_file_is_encoded_and_written_on_them() {
    let fs = notebook();
    let (pool, jobs) = parked_pool();
    let config = IndexCacheConfig {
        workers: pool,
        ..cache_config()
    };
    let clock = ManualClock::new();
    let mut shell = open_with(Arc::new(fs.clone()), &clock, VAULT, Some(config.clone()));
    warm_search(&mut shell);

    // The save that is due after the open: the shell only takes the snapshot.
    clock.advance(QUIET_MS);
    let mut step = shell.index_cache_step();
    while step.next_ms == Some(1) {
        step = shell.index_cache_step();
    }
    assert_eq!(
        jobs.lock().unwrap().len(),
        1,
        "one job for the host's thread"
    );
    assert_eq!(
        cache_bytes(&fs),
        None,
        "nothing is encoded or written while the shell is held"
    );
    assert_eq!(step.saved_bytes, None);
    assert!(
        step.next_ms.is_some_and(|ms| ms <= 1_000),
        "the host looks for the job's result soon: {step:?}"
    );

    // The host's thread runs it — without the shell.
    let job = jobs.lock().unwrap().pop().expect("job");
    job();
    let written = cache_bytes(&fs).expect("written by the host's thread");
    let done = shell.index_cache_step();
    assert_eq!(done.saved_bytes, Some(written.len() as u64));
    assert_eq!(done.next_ms, None);

    // Going to the background after a change: again only a job.
    rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": "Notatka 8.md", "content": "# Notatka 8\n- Zmiana w tle\n" }),
    );
    warm_search(&mut shell);
    let _ = shell.save_index_cache();
    assert_eq!(cache_bytes(&fs).as_ref(), Some(&written));
    let job = jobs.lock().unwrap().pop().expect("job");
    job();
    assert_ne!(cache_bytes(&fs).as_ref(), Some(&written));
    drop(shell);

    let next = open_with(
        Arc::new(fs.clone()),
        &ManualClock::new(),
        VAULT,
        Some(config),
    );
    assert_eq!(stats(&next).parsed, 0, "{:?}", stats(&next));
}

#[test]
fn a_failed_write_is_reported_and_harms_nothing() {
    let fs = notebook();
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    warm_search(&mut shell);
    // The state folder cannot take the file: a folder of that name is in the way.
    fs.mkdir_p(&cache_file(VAULT));
    let step = shell.save_index_cache();
    assert_eq!(step.saved_bytes, None);
    assert!(step.failed.is_some(), "{step:?}");
    // The notebook works on.
    let hits = rpc(&mut shell, "search.query", json!({ "query": "kaczeńce" }));
    assert!(hits["results"].as_array().is_some_and(|r| !r.is_empty()));
    rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": "Notatka 1.md", "content": "# Notatka 1\n- Dalej działa\n" }),
    );
    assert_eq!(
        String::from_utf8(fs.file(&note_path(VAULT, 1)).expect("note")).expect("utf-8"),
        "# Notatka 1\n- Dalej działa\n"
    );
}

#[test]
fn a_reload_of_the_open_notebook_keeps_the_time_of_its_save() {
    let fs = notebook();
    let clock = ManualClock::new();
    let mut shell = open_cached(&fs, &clock);
    warm_search(&mut shell);

    // The files changed under the app one second after the open: it is loaded again (what the
    // desktop app does on a change by another program). The first save stays due.
    clock.advance(1_000);
    fs.write_file(
        &note_path(VAULT, 3),
        "# Notatka 3\n- Zmienione przez inny program\n".as_bytes(),
        None,
    );
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    warm_search(&mut shell);
    assert_eq!(shell.index_cache_step().next_ms, Some(QUIET_MS - 1_000));
    clock.advance(QUIET_MS - 1_000);
    assert!(run_steps(&mut shell).is_some());
    let saved = cache_bytes(&fs).expect("cache");

    // Later reloads parse only what changed and do not write the cache each time: their notes
    // wait for the ten-minute cap like any other change.
    clock.advance(30_000);
    fs.write_file(
        &note_path(VAULT, 3),
        "# Notatka 3\n- Zmienione drugi raz\n".as_bytes(),
        None,
    );
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    let s = stats(&shell);
    assert_eq!((s.cache.as_str(), s.parsed), ("used", 1), "{s:?}");
    warm_search(&mut shell);
    let step = shell.index_cache_step();
    assert_eq!(step.next_ms, Some(MAX_DIRTY_MS));
    clock.advance(QUIET_MS * 2);
    assert_eq!(run_steps(&mut shell), None);
    assert_eq!(cache_bytes(&fs).as_ref(), Some(&saved));

    // Another reload in between does not push the save further away.
    clock.advance(60_000);
    rpc(&mut shell, "vault.open", json!({ "path": VAULT }));
    warm_search(&mut shell);
    assert_eq!(
        shell.index_cache_step().next_ms,
        Some(MAX_DIRTY_MS - QUIET_MS * 2 - 60_000)
    );
    clock.advance(MAX_DIRTY_MS);
    assert!(run_steps(&mut shell).is_some());
    assert_ne!(cache_bytes(&fs).as_ref(), Some(&saved));
}

// ---- hosts without a cache --------------------------------------------------------------------------

#[test]
fn a_small_notebook_gets_no_cache_file() {
    let fs = notebook();
    let clock = ManualClock::new();
    // The default: no cache under 200 notes (the guide, a new notebook).
    let mut shell = open_with(
        Arc::new(fs.clone()),
        &clock,
        VAULT,
        Some(IndexCacheConfig::default()),
    );
    warm_search(&mut shell);
    clock.advance(MAX_DIRTY_MS * 2);
    assert_eq!(run_steps(&mut shell), None);
    assert_eq!(shell.save_index_cache().saved_bytes, None);
    rpc(&mut shell, "vault.close", json!({}));
    assert_eq!(cache_bytes(&fs), None);
}

#[test]
fn without_the_setting_no_cache_is_read_or_written() {
    let fs = notebook();
    write_cache(&fs);
    let cache = cache_bytes(&fs).expect("cache");
    // The browser build's shell: the cache file of another host is neither read…
    let clock = ManualClock::new();
    let mut shell = open_with(Arc::new(fs.clone()), &clock, VAULT, None);
    let s = stats(&shell);
    assert_eq!(s.cache, "none");
    assert_eq!(s.parsed, MARKDOWN_NOTES);
    assert_eq!(shell.index_cache_file(), None);
    // …nor written.
    rpc(
        &mut shell,
        "page.write",
        json!({ "pageId": "Notatka 2.md", "content": "# Notatka 2\n- zmiana\n" }),
    );
    clock.advance(MAX_DIRTY_MS * 2);
    assert_eq!(shell.index_cache_step(), Default::default());
    assert_eq!(shell.save_index_cache(), Default::default());
    rpc(&mut shell, "vault.close", json!({}));
    assert_eq!(cache_bytes(&fs), Some(cache));
}

// ---- measurement --------------------------------------------------------------------------------

/// Copies the folder `from` on disk into `to` (its notes only, no `.brulion`).
fn copy_into(mem: &MemFs, from: &std::path::Path, to: &str) {
    mem.mkdir_p(to);
    for entry in std::fs::read_dir(from).expect("folder") {
        let entry = entry.expect("entry");
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{to}/{name}");
        if entry.file_type().expect("type").is_dir() {
            copy_into(mem, &entry.path(), &path);
        } else {
            mem.write_file(&path, &std::fs::read(entry.path()).expect("file"), None);
        }
    }
}

/// Opens a notebook inline and on 1, 2 and 4 load threads, without and with the index cache,
/// interleaved, and prints the medians (docs/PERFORMANCE.md "Cold start on worker threads").
/// The notebook is read into memory first (`MemFs`: no disk in the numbers).
/// `BRULION_BENCH_NOTEBOOK=<folder of scripts/bench-notebook.py> cargo test --release --locked -p
/// brulion-app-shell --test index_cache -- --ignored --nocapture open_on_load_threads_measured`.
#[test]
#[ignore = "a measurement: needs BRULION_BENCH_NOTEBOOK and a release build"]
fn open_on_load_threads_measured() {
    use std::time::Instant;

    let folder = std::env::var("BRULION_BENCH_NOTEBOOK").expect("BRULION_BENCH_NOTEBOOK");
    let rounds: usize = std::env::var("BRULION_BENCH_ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(9);
    let root = VAULT.to_owned();
    let mem = MemFs::new();
    copy_into(&mem, std::path::Path::new(&folder), &root);
    let fs: Arc<dyn VaultFs> = Arc::new(mem.clone());
    let cache = cache_file(&root);
    let config = IndexCacheConfig {
        min_notes: 0,
        ..IndexCacheConfig::default()
    };
    let pool = |threads: usize| {
        if threads == 0 {
            return WorkerPool::default();
        }
        WorkerPool::new(threads, |job: WorkerJob| {
            std::thread::Builder::new()
                .name("bench-index-load".to_owned())
                .spawn(job)
                .expect("a load thread");
        })
    };
    // (threads, from the cache) → [open ms], [warm-up ms]
    type Samples = ((usize, bool), Vec<f64>, Vec<f64>);
    let mut times: Vec<Samples> = Vec::new();
    for from_cache in [false, true] {
        for threads in [0, 1, 2, 4] {
            times.push(((threads, from_cache), Vec::new(), Vec::new()));
        }
    }
    let mut cache_bytes: Option<Vec<u8>> = None;
    for round in 0..=rounds {
        for (key, open_ms, warm_ms) in &mut times {
            let (threads, from_cache) = *key;
            if from_cache {
                let bytes = cache_bytes.as_ref().expect("written by the first open");
                mem.write_file(&cache, bytes, None);
            } else {
                let _ = mem.remove_file(&cache);
            }
            let started = Instant::now();
            let mut shell = open_with_workers(
                Arc::clone(&fs),
                &ManualClock::new(),
                &root,
                Some(config.clone()),
                pool(threads),
            );
            let open = started.elapsed().as_secs_f64() * 1e3;
            let s = stats(&shell);
            assert_eq!(s.cache, if from_cache { "used" } else { "absent" });
            assert_eq!(s.workers, threads);
            let started = Instant::now();
            while shell.warm_search_index(8) {}
            let warm = started.elapsed().as_secs_f64() * 1e3;
            if cache_bytes.is_none() {
                assert!(shell.save_index_cache().saved_bytes.is_some());
                cache_bytes = Some(mem.file(&cache).expect("cache written"));
            }
            drop(shell);
            if round > 0 {
                // (The first round warms the page cache.)
                open_ms.push(open);
                warm_ms.push(warm);
            }
        }
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        format!(
            "{:.0} ms [{:.0}–{:.0}]",
            v[v.len() / 2],
            v[0],
            v[v.len() - 1]
        )
    };
    for ((threads, from_cache), mut open, mut warm) in times {
        println!(
            "{} {threads} threads: open {}, full-text index after it {}",
            if from_cache { "cache   " } else { "no cache" },
            median(&mut open),
            median(&mut warm)
        );
    }
}
