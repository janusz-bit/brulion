//! Files another program (a sync, an external editor) changed under the open notebook are
//! followed path by path (`AppShell::apply_external_changes`): only the paths a watcher names are
//! read, and every answer — search, backlinks, tasks, the calendar, page lists, statistics,
//! attachments, comments — is the one a notebook loaded again from scratch gives.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::sync::{Arc, Mutex};

use brulion_app_shell::{
    AppShell, ExternalChange, ExternalChangeKind, ExternalChangesApplied, FullReloadReason,
    IndexCacheConfig, PlatformKind, ShellConfig, ShellEvent, UiLanguage, VaultChangeReason,
};
use brulion_host::testing::FixedClock;
use brulion_vault::memfs::MemFs;
use brulion_vault::{CreateError, FsWriter, Meta, Replaced, VaultFs};
use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const VAULT: &str = "/notatnik";
const NOTES: usize = 60;

/// Counts the whole-file reads of every path.
struct CountingFs {
    inner: MemFs,
    reads: Mutex<HashMap<String, u32>>,
}

impl CountingFs {
    fn new(inner: MemFs) -> Arc<Self> {
        Arc::new(Self {
            inner,
            reads: Mutex::new(HashMap::new()),
        })
    }

    fn count(&self, path: &str) {
        *self
            .reads
            .lock()
            .unwrap()
            .entry(path.to_owned())
            .or_default() += 1;
    }

    /// The notes (Markdown files outside `.brulion/`) read since the last call.
    fn take_note_reads(&self) -> BTreeSet<String> {
        std::mem::take(&mut *self.reads.lock().unwrap())
            .into_keys()
            .filter(|path| path.ends_with(".md") && !path.contains("/.brulion/"))
            .collect()
    }

    /// Every file read since the last call.
    fn take_reads(&self) -> BTreeSet<String> {
        std::mem::take(&mut *self.reads.lock().unwrap())
            .into_keys()
            .collect()
    }
}

impl VaultFs for CountingFs {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.inner.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.inner.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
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

fn note_name(i: usize) -> String {
    const WORDS: [&str; 6] = ["żółw", "łąka", "źdźbło", "gęśl", "jaźń", "kaczeńce"];
    format!("Notatka {i:02} {}", WORDS[i % WORDS.len()])
}

fn note_text(i: usize) -> String {
    let next = note_name((i + 1) % NOTES);
    let other = note_name((i * 7 + 3) % NOTES);
    format!(
        "# {name}\n\
         - TODO Zadanie numer{i:03}: zażółć gęślą jaźń #pilne\n\
         - Blok z linkiem [[{next}]] i słowem kaczeńce #projekt\n\
         \x20 - Zagnieżdżony blok ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ odsyła do [[{other}]]\n\
         - DONE Skończone zadanie {i} #projekt/pod-tag\n\
         - LATER Spotkanie SCHEDULED: <2026-12-{day:02}>\n",
        name = note_name(i),
        day = 1 + i % 28,
    )
}

fn abs(rel: &str) -> String {
    format!("{VAULT}/{rel}")
}

fn notebook() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p(VAULT);
    for i in 0..NOTES {
        fs.write_file(
            &abs(&format!("{}.md", note_name(i))),
            note_text(i).as_bytes(),
            None,
        );
    }
    fs.write_file(
        &abs("Wspólna strona.md"),
        "# Wspólna strona\n- Odwołania do [[Notatka 01 łąka]]. Żółw i kaczeńce.\n".as_bytes(),
        None,
    );
    fs.write_file(
        &abs("journals/2026_12_13.md"),
        "- Dziennik: spotkanie w sprawie [[Notatka 03 gęśl]] #pilne\n- TODO Zadzwonić do Łucji\n"
            .as_bytes(),
        None,
    );
    fs.write_file(&abs("Załączniki/zdjęcie.png"), b"\x89PNG not really", None);
    fs
}

fn open_shell(fs: Arc<dyn VaultFs>, index_cache: Option<IndexCacheConfig>) -> AppShell {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 0, 0, 0),
        1_797_242_400_000,
    ));
    let mut shell = AppShell::new(
        fs,
        clock,
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::Pl,
            time_zone: TimeZone::UTC,
            vault_path: Some(VAULT.to_string()),
            index_cache,
            ..ShellConfig::default()
        },
    );
    assert_eq!(shell.active_vault_path(), Some(VAULT));
    let _ = shell.drain_events();
    shell
}

struct Fixture {
    mem: MemFs,
    fs: Arc<CountingFs>,
    shell: AppShell,
    /// The same notebook in a shell that loads it again for every change (what the desktop
    /// backend did before): the answers to match.
    reference: AppShell,
}

impl Fixture {
    fn new() -> Self {
        let mem = notebook();
        let fs = CountingFs::new(mem.clone());
        let shell = open_shell(fs.clone(), None);
        let opened = fs.take_note_reads();
        assert!(
            opened.len() > NOTES,
            "opening reads every note ({} read)",
            opened.len()
        );
        let reference = open_shell(Arc::new(mem.clone()), None);
        Self {
            mem,
            fs,
            shell,
            reference,
        }
    }

    /// Hands the changes to the shell; returns what it did and the notes it read.
    fn apply(&mut self, changes: &[ExternalChange]) -> (ExternalChangesApplied, BTreeSet<String>) {
        let _ = self.fs.take_reads();
        let applied = self
            .shell
            .apply_external_changes(changes)
            .expect("apply_external_changes");
        (applied, self.fs.take_note_reads())
    }

    /// The reference shell after loading the notebook again: what a full reload answers.
    fn reloaded(&mut self) -> &mut AppShell {
        self.reference.open_vault(VAULT).expect("reload");
        let _ = self.reference.drain_events();
        &mut self.reference
    }
}

fn rpc(shell: &mut AppShell, method: &str, params: Value) -> Value {
    shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method}: {e}"))
}

/// One answer, or the error's code for a request a notebook refuses (a page that is gone).
fn ask(shell: &mut AppShell, method: &str, params: Value) -> Value {
    match shell.handle_rpc(method, params) {
        Ok(value) => value,
        Err(e) => json!({ "error": e.code }),
    }
}

/// The answers the views are built from.
fn answers(shell: &mut AppShell, pages: &[&str]) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for query in [
        "kaczeńce",
        "zażółć",
        "numer007",
        "świerszcz",
        "nowe słowo",
        "Łucji",
    ] {
        out.push((
            format!("search {query}"),
            ask(
                shell,
                "search.query",
                json!({ "query": query, "limit": 500 }),
            ),
        ));
    }
    for (label, method, params) in [
        ("tasks", "tasks.list", json!({})),
        ("pages", "pages.listMeta", json!({})),
        ("tree", "tree.list", json!({})),
        ("tags", "tags.list", json!({})),
        ("stats", "stats.summary", json!({})),
        (
            "calendar",
            "calendar.range",
            json!({ "start": "2026-12-01", "end": "2026-12-31" }),
        ),
        ("attachments", "attachments.list", json!({})),
        ("graph", "graph.data", json!({})),
        ("sync", "sync.status", json!({})),
        ("conflicts", "conflicts.list", json!({})),
    ] {
        out.push((label.to_owned(), ask(shell, method, params)));
    }
    for page in pages {
        for method in ["page.backlinks", "comments.list", "page.read"] {
            out.push((
                format!("{method} {page}"),
                ask(shell, method, json!({ "pageId": page })),
            ));
        }
    }
    out
}

/// Every answer of `shell` equals that of a notebook loaded again from scratch.
fn assert_same_as_reload(fx: &mut Fixture, pages: &[&str]) {
    let want = answers(fx.reloaded(), pages);
    let got = answers(&mut fx.shell, pages);
    assert_eq!(got.len(), want.len());
    for ((label, got), (_, want)) in got.iter().zip(&want) {
        assert_eq!(
            normalized(got),
            normalized(want),
            "{label}: the answer differs from a full reload"
        );
    }
}

/// Block ids are the editor session's own numbering (`blk-<n>`), not the notebook's.
fn normalized(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| {
                    let v = match (k.as_str(), v) {
                        ("id" | "blockId", Value::String(s)) if s.starts_with("blk-") => {
                            Value::String("blk".into())
                        }
                        _ => normalized(v),
                    };
                    (k.clone(), v)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(normalized).collect()),
        other => other.clone(),
    }
}

fn changed(path: &str) -> ExternalChange {
    ExternalChange::new(ExternalChangeKind::Modified, path)
}

fn created(path: &str) -> ExternalChange {
    ExternalChange::new(ExternalChangeKind::Created, path)
}

fn removed(path: &str) -> ExternalChange {
    ExternalChange::new(ExternalChangeKind::Removed, path)
}

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| abs(p)).collect()
}

fn search_pages(shell: &mut AppShell, query: &str) -> Vec<String> {
    let answer = rpc(
        shell,
        "search.query",
        json!({ "query": query, "limit": 500 }),
    );
    answer["results"]
        .as_array()
        .expect("results")
        .iter()
        .map(|r| r["pageId"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn an_edited_note_is_the_only_file_read_and_every_answer_matches_a_reload() {
    let mut fx = Fixture::new();
    let page = format!("{}.md", note_name(7));
    // The page is open in the editor before the change.
    let _ = rpc(&mut fx.shell, "page.read", json!({ "pageId": page }));
    assert!(search_pages(&mut fx.shell, "numer007").contains(&page));

    fx.mem.write_file(
        &abs(&page),
        "# Edytowana\n- TODO nowe słowo świerszcz [[Wspólna strona]] #pilne\n".as_bytes(),
        None,
    );
    let (applied, reads) = fx.apply(&[changed(&page)]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(reads, set(&[&page]), "only the edited note is read");

    let events = fx.shell.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            ShellEvent::VaultChanged {
                reason: VaultChangeReason::Pages,
                ..
            }
        )),
        "the views are told the notebook changed: {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ShellEvent::ExtensionsChanged { .. }))
    );
    assert!(!search_pages(&mut fx.shell, "numer007").contains(&page));
    assert_eq!(
        search_pages(&mut fx.shell, "świerszcz"),
        std::slice::from_ref(&page)
    );
    // The note's history keeps the text the other program replaced.
    let history = rpc(&mut fx.shell, "history.list", json!({ "pageId": page }));
    assert!(
        history.to_string().contains("external"),
        "the replaced text is in the history: {history}"
    );
    assert_same_as_reload(
        &mut fx,
        &[&page, "Wspólna strona.md", &format!("{}.md", note_name(8))],
    );
}

#[test]
fn a_note_changed_or_gone_on_the_disk_is_not_held_as_it_is_there() {
    let mut fx = Fixture::new();
    let page = format!("{}.md", note_name(7));
    let holds = |fx: &mut Fixture, text: Option<&str>| {
        let path = abs(&page);
        let done = match text {
            Some(text) => fx.mem.write_file(&path, text.as_bytes(), None),
            None => fx.mem.remove_file(&path),
        };
        assert!(done);
        let before = fx
            .shell
            .holds_notes_as_on_disk(&["Wspólna strona.md".to_owned(), page.clone()]);
        fx.apply(&[changed(&page)]);
        let after = fx.shell.holds_notes_as_on_disk(std::slice::from_ref(&page));
        (before, after)
    };
    assert_eq!(holds(&mut fx, Some(&note_text(7))), (true, true));
    // (A byte-order mark and Windows' line endings, as another program writes them.)
    let text = "\u{feff}# Zażółć\r\n- gęślą jaźń\r\n";
    assert_eq!(holds(&mut fx, Some(text)), (false, true));
    assert_eq!(holds(&mut fx, None), (false, true));
}

#[test]
fn a_full_reload_reads_every_note() {
    // What the incremental path saves: the reload the app did for every change before.
    let mut fx = Fixture::new();
    let _ = fx.fs.take_reads();
    fx.shell.open_vault(VAULT).expect("reload");
    assert!(fx.fs.take_note_reads().len() > NOTES);
}

#[test]
fn created_removed_and_renamed_notes_match_a_reload() {
    let mut fx = Fixture::new();
    fx.mem.write_file(
        &abs("Nowa źdźbło.md"),
        "# Nowa\n- Odsyła do [[Notatka 02 źdźbło]] i [[Wspólna strona]] — nowe słowo\n".as_bytes(),
        None,
    );
    let (applied, reads) = fx.apply(&[created("Nowa źdźbło.md")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(reads, set(&["Nowa źdźbło.md"]));
    assert_same_as_reload(
        &mut fx,
        &[
            "Nowa źdźbło.md",
            "Notatka 02 źdźbło.md",
            "Wspólna strona.md",
        ],
    );

    let gone = format!("{}.md", note_name(3));
    assert!(fx.mem.remove_file(&abs(&gone)));
    let (applied, reads) = fx.apply(&[removed(&gone)]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty(), "a removal reads no note: {reads:?}");
    assert_same_as_reload(&mut fx, &[&gone, "journals/2026_12_13.md"]);

    let from = format!("{}.md", note_name(1));
    let to = "Archiwum/Łąka przeniesiona.md";
    fx.mem.mkdir_p(&abs("Archiwum"));
    assert!(fx.mem.rename(&abs(&from), &abs(to)));
    let (applied, reads) = fx.apply(&[
        created("Archiwum"),
        ExternalChange::renamed(from.as_str(), to),
    ]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(
        reads,
        set(&[to]),
        "a rename reads the note at its new path only"
    );
    assert_same_as_reload(&mut fx, &[&from, to, "Wspólna strona.md"]);
}

#[test]
fn attachments_created_renamed_and_removed_match_a_reload() {
    let mut fx = Fixture::new();
    fx.mem
        .write_file(&abs("Załączniki/skan.pdf"), b"%PDF-1.4 skan", None);
    let (applied, reads) = fx.apply(&[created("Załączniki/skan.pdf")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty(), "no note is read: {reads:?}");
    assert_same_as_reload(&mut fx, &[]);

    assert!(
        fx.mem
            .rename(&abs("Załączniki/zdjęcie.png"), &abs("Załączniki/żaba.png"))
    );
    let (applied, reads) = fx.apply(&[ExternalChange::renamed(
        "Załączniki/zdjęcie.png",
        "Załączniki/żaba.png",
    )]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty(), "no note is read: {reads:?}");
    assert_same_as_reload(&mut fx, &[]);

    assert!(fx.mem.remove_file(&abs("Załączniki/skan.pdf")));
    let (applied, _) = fx.apply(&[removed("Załączniki/skan.pdf")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_same_as_reload(&mut fx, &[]);
}

#[test]
fn a_new_folder_named_alone_brings_everything_in_it() {
    let mut fx = Fixture::new();
    fx.mem.write_file(
        &abs("Projekty/Łąka/Plan.md"),
        "# Plan\n- TODO Skosić łąkę [[Notatka 05 jaźń]] #pilne\n".as_bytes(),
        None,
    );
    fx.mem
        .write_file(&abs("Projekty/Łąka/mapa.png"), b"\x89PNG mapa", None);
    // A watcher that saw only the folder appear (its contents came before the watch on it).
    let (applied, reads) = fx.apply(&[created("Projekty")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(reads, set(&["Projekty/Łąka/Plan.md"]));
    assert_same_as_reload(&mut fx, &["Projekty/Łąka/Plan.md", "Notatka 05 jaźń.md"]);

    // The folder renamed, then removed.
    assert!(fx.mem.rename(&abs("Projekty"), &abs("Ukończone")));
    let (applied, _) = fx.apply(&[ExternalChange::renamed("Projekty", "Ukończone")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_same_as_reload(
        &mut fx,
        &[
            "Projekty/Łąka/Plan.md",
            "Ukończone/Łąka/Plan.md",
            "Notatka 05 jaźń.md",
        ],
    );

    assert!(fx.mem.remove_dir_all(&abs("Ukończone")));
    let (applied, reads) = fx.apply(&[removed("Ukończone")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty());
    assert_same_as_reload(&mut fx, &["Ukończone/Łąka/Plan.md", "Notatka 05 jaźń.md"]);
}

#[test]
fn a_sync_conflict_copy_is_counted_as_after_a_reload() {
    let mut fx = Fixture::new();
    let copy = format!("{}.sync-conflict-20261214-101500-ABCDEFG.md", note_name(2));
    fx.mem.write_file(
        &abs(&copy),
        "# Kopia z telefonu\n- inna wersja źdźbła\n".as_bytes(),
        None,
    );
    let (applied, reads) = fx.apply(&[created(&copy)]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(reads, set(&[&copy]));
    let status = rpc(&mut fx.shell, "sync.status", json!({}));
    assert_eq!(status["conflictCount"], 1, "{status}");
    assert_same_as_reload(&mut fx, &[&copy]);

    // Another note changes: the count stays.
    let page = format!("{}.md", note_name(5));
    fx.mem
        .write_file(&abs(&page), "# Zmiana\n- nic więcej\n".as_bytes(), None);
    let _ = fx.apply(&[changed(&page)]);
    assert_same_as_reload(&mut fx, &[&page]);

    assert!(fx.mem.remove_file(&abs(&copy)));
    let _ = fx.apply(&[removed(&copy)]);
    assert_same_as_reload(&mut fx, &[&copy]);
}

#[test]
fn another_content_behind_the_same_size_and_time_is_found() {
    let mut fx = Fixture::new();
    let page = format!("{}.md", note_name(11));
    let before = fx.mem.file(&abs(&page)).expect("note");
    let mut after = before.clone();
    // Same length: "numer011" becomes "numer911".
    let at = after
        .windows(8)
        .position(|w| w == b"numer011")
        .expect("marker");
    after[at + 5] = b'9';
    assert!(fx.mem.rewrite_keeping_stamp(&abs(&page), &after));

    let (applied, reads) = fx.apply(&[changed(&page)]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(reads, set(&[&page]));
    assert_eq!(
        search_pages(&mut fx.shell, "numer911"),
        std::slice::from_ref(&page)
    );
    assert_same_as_reload(&mut fx, &[&page]);
}

#[test]
fn a_mixed_batch_with_own_writes_and_unknown_paths() {
    let mut fx = Fixture::new();
    // The app's own save: its watcher echo names a note the vault already knows as it is.
    let _ = rpc(
        &mut fx.shell,
        "page.create",
        json!({ "title": "Moja strona", "mode": "outline" }),
    );
    let own = rpc(&mut fx.shell, "pages.listMeta", json!({}));
    let own_id = own["pages"]
        .as_array()
        .and_then(|pages| {
            pages
                .iter()
                .find(|p| p["title"] == "Moja strona")
                .and_then(|p| p["id"].as_str())
        })
        .expect("the page made in the app")
        .to_owned();
    let page = format!("{}.md", note_name(20));
    fx.mem
        .write_file(&abs(&page), "# Zmieniona\n- nowe słowo\n".as_bytes(), None);
    let (applied, reads) = fx.apply(&[
        changed(&own_id),
        changed(&page),
        // Ignored names (a sync's temp file, `.git`) and a path that is already gone again.
        created(".git/index"),
        created("~syncthing~Notatka.md.tmp"),
        removed("nie ma mnie.md"),
    ]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.contains(&abs(&page)));
    assert!(
        reads.iter().all(|r| r == &abs(&page) || r == &abs(&own_id)),
        "only the named notes are read: {reads:?}"
    );
    assert_same_as_reload(&mut fx, &[&page, &own_id]);
}

#[test]
fn the_notebook_settings_load_the_notebook_again() {
    let mut fx = Fixture::new();
    fx.mem.write_file(
        &abs(".brulion/config.json"),
        br#"{"journalsFolder":"dziennik"}"#,
        None,
    );
    let (applied, reads) = fx.apply(&[changed(".brulion/config.json")]);
    assert_eq!(
        applied,
        ExternalChangesApplied::Reloaded(FullReloadReason::NotebookSettings)
    );
    assert!(reads.len() > NOTES, "a reload reads every note");
    assert_same_as_reload(&mut fx, &["journals/2026_12_13.md"]);

    let (applied, _) = fx.apply(&[]);
    assert_eq!(
        applied,
        ExternalChangesApplied::Reloaded(FullReloadReason::NoPaths)
    );
    let (applied, _) = fx.apply(&[changed(".brulion/templates/Spotkanie.md")]);
    assert_eq!(
        applied,
        ExternalChangesApplied::Reloaded(FullReloadReason::AppFiles)
    );
}

#[test]
fn the_personal_dictionary_is_read_again_without_a_reload() {
    let mut fx = Fixture::new();
    fx.mem.write_file(
        &abs(".brulion/dictionary.txt"),
        "gęślą\nźdźbło\n".as_bytes(),
        None,
    );
    let (applied, reads) = fx.apply(&[changed(".brulion/dictionary.txt")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty(), "no note is read: {reads:?}");
    let config = rpc(&mut fx.shell, "spell.getConfig", json!({}));
    assert_eq!(config["dictionaryWords"], json!(["gęślą", "źdźbło"]));

    assert!(fx.mem.remove_file(&abs(".brulion/dictionary.txt")));
    let (applied, _) = fx.apply(&[removed(".brulion/dictionary.txt")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    let config = rpc(&mut fx.shell, "spell.getConfig", json!({}));
    assert_eq!(config["dictionaryWords"], json!([]));
}

#[test]
fn comments_and_chats_from_another_device_are_followed() {
    let mut fx = Fixture::new();
    let page = format!("{}.md", note_name(4));
    // Another device comments on the page; a sync brings its comment file.
    let before: BTreeSet<String> = fx.mem.files_below(VAULT).into_iter().collect();
    {
        let mut other = open_shell(Arc::new(fx.mem.clone()), None);
        let _ = rpc(
            &mut other,
            "comments.add",
            json!({ "pageId": page, "body": "Uwaga z telefonu: żółw" }),
        );
    }
    let comment_files: Vec<String> = fx
        .mem
        .files_below(VAULT)
        .into_iter()
        .filter(|f| !before.contains(f) && f.starts_with(".brulion/comments/"))
        .collect();
    assert!(!comment_files.is_empty(), "the comment is a file");
    let changes: Vec<ExternalChange> = comment_files.iter().map(|f| created(f)).collect();
    let (applied, reads) = fx.apply(&changes);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty(), "no note is read: {reads:?}");
    let listed = rpc(&mut fx.shell, "comments.list", json!({ "pageId": page }));
    assert!(
        listed.to_string().contains("Uwaga z telefonu"),
        "the synced comment is listed: {listed}"
    );
    assert_same_as_reload(&mut fx, &[&page]);

    // A synced agent thread.
    fx.mem.write_file(
        &abs(".brulion/chats/z-telefonu.json"),
        r#"{"id":"z-telefonu","title":"Wątek z telefonu","project":"Notatki","model":"m","mode":"notes","state":"idle","updatedAgo":"12:34","changedFilesCount":0,"updatedAtMs":1700000000000,"messages":[{"id":"m1","role":"user","text":"Cześć","timestamp":"12:34"}]}"#
            .as_bytes(),
        None,
    );
    let (applied, reads) = fx.apply(&[created(".brulion/chats/z-telefonu.json")]);
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert!(reads.is_empty(), "no note is read: {reads:?}");
    let listed = rpc(&mut fx.shell, "agents.list", json!({}));
    assert!(
        listed["threads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == "z-telefonu"),
        "the synced thread is listed: {listed}"
    );
}

#[test]
fn the_device_state_alone_changes_nothing() {
    let mut fx = Fixture::new();
    let (applied, reads) = fx.apply(&[
        changed(".brulion/state/store.json"),
        created(".brulion/state/history/a/1.md"),
    ]);
    assert_eq!(applied, ExternalChangesApplied::Ignored);
    assert!(reads.is_empty());
    assert!(
        fx.shell.drain_events().is_empty(),
        "no event for the app's own state"
    );
}

fn cache_config() -> IndexCacheConfig {
    IndexCacheConfig {
        min_notes: 0,
        ..IndexCacheConfig::default()
    }
}

fn warm_search(shell: &mut AppShell) {
    while shell.warm_search_index(1_000) {}
}

#[test]
fn the_index_cache_learns_of_the_change() {
    let mem = notebook();
    let fs = CountingFs::new(mem.clone());
    {
        let mut first = open_shell(fs.clone(), Some(cache_config()));
        warm_search(&mut first);
        assert!(first.save_index_cache().saved_bytes.is_some());
    }
    let mut shell = open_shell(fs.clone(), Some(cache_config()));
    assert_eq!(shell.index_load_stats().expect("stats").parsed, 0);
    assert_eq!(
        shell.save_index_cache().saved_bytes,
        None,
        "nothing changed: nothing written"
    );

    let page = format!("{}.md", note_name(9));
    mem.write_file(&abs(&page), "# Inna treść\n- świerszcz\n".as_bytes(), None);
    let _ = fs.take_reads();
    let applied = shell
        .apply_external_changes(&[changed(&page)])
        .expect("apply");
    assert_eq!(applied, ExternalChangesApplied::Incremental);
    assert_eq!(fs.take_note_reads(), set(&[&page]));
    assert!(
        shell.index_cache_step().next_ms.is_some(),
        "the change makes a save due"
    );
    warm_search(&mut shell);
    assert!(
        shell.save_index_cache().saved_bytes.is_some(),
        "the change is saved into the cache"
    );

    // The notebook opened from that cache answers as the one that followed the change.
    let mut reopened = open_shell(fs.clone(), Some(cache_config()));
    let stats = reopened.index_load_stats().expect("stats").clone();
    assert_eq!(
        stats.parsed, 0,
        "every note comes from the cache: {stats:?}"
    );
    assert_eq!(
        search_pages(&mut reopened, "świerszcz"),
        std::slice::from_ref(&page)
    );
    assert_eq!(search_pages(&mut shell, "świerszcz"), [page]);
}

#[test]
fn without_an_open_notebook_it_is_an_error() {
    let clock = Arc::new(FixedClock::new(
        date(2026, 12, 14).at(10, 0, 0, 0),
        1_797_242_400_000,
    ));
    let mut shell = AppShell::new(Arc::new(MemFs::new()), clock, ShellConfig::default());
    assert!(shell.apply_external_changes(&[changed("a.md")]).is_err());
}

/// A folder stood in the place of the note for a moment, and the watcher told of it. The note is
/// back by now, which the watcher tells in its next batch: what is typed meanwhile is saved.
#[test]
fn a_note_back_in_the_place_of_a_folder_is_saved_before_the_watcher_tells_of_it() {
    let mut fx = Fixture::new();
    let page = "Wspólna strona.md";
    let folder = ExternalChange::new(ExternalChangeKind::Created, page);
    let read = rpc(&mut fx.shell, "page.read", json!({ "pageId": page }));
    let block = read["blocks"].as_array().unwrap().last().unwrap().clone();
    let text = block["text"].as_str().unwrap();
    let type_on = |shell: &mut AppShell, typed: &str| {
        let command = json!({
            "type": "updateBlock",
            "blockId": block["id"],
            "text": format!("{text}{typed}"),
            "baseText": text,
        });
        shell.handle_rpc(
            "editor.command",
            json!({ "pageId": page, "command": command }),
        )
    };
    let aside = abs("odłożone");
    assert!(fx.mem.rename(&abs(page), &aside));
    fx.mem.mkdir_p(&abs(page));
    assert_eq!(fx.apply(&[folder]).0, ExternalChangesApplied::Incremental);
    let refused = type_on(&mut fx.shell, " Źdźbło").unwrap_err();
    assert_eq!(
        refused.message,
        format!("Cannot read the note {page}: nothing was written")
    );

    assert!(fx.mem.remove_dir(&abs(page)));
    assert!(fx.mem.rename(&aside, &abs(page)));
    type_on(&mut fx.shell, " Źdźbło trawy").expect("the note is back");
    let bytes = fx.mem.read(&abs(page), 1 << 20).unwrap().unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "# Wspólna strona\n- Odwołania do [[Notatka 01 łąka]]. Żółw i kaczeńce. Źdźbło trawy\n"
    );
    assert_same_as_reload(&mut fx, &[page]);
}
