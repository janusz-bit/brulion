//! Ports every test function and `_data()` row from `tests/app/background/tst_automation_run.cpp`
//! plus real-disk `KeyStore` interop and `AutomationSession` queue tests.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_background::{AutomationHost, AutomationRunner, AutomationSession};
use brulion_automation::KeyStore;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_vault::{MemFs, StdFs, Vault, VaultFs};

use common::{FixedClock, K_AUTOMATION_NOW_UTC_MS, TempDir};

const TEST_KEY: &str = "abcdef234567abcdef234567abcdef23";

struct MemFixture {
    fs: MemFs,
    root: String,
    state: String,
    data: String,
    key: String,
}

impl MemFixture {
    fn new() -> Self {
        let fs = MemFs::new();
        let root = "/tmp/Notatki".to_owned();
        let state = "/tmp/state".to_owned();
        let data = "/tmp/data".to_owned();
        fs.mkdir_p(&root);
        fs.write_file(
            &format!("{root}/Zakupy.md"),
            "# Zakupy\n\n## Dziś\n- chleb\n".as_bytes(),
            Some(K_AUTOMATION_NOW_UTC_MS),
        );
        fs.write_file(
            &format!("{root}/templates/journal.md"),
            "## Plan\n- \n".as_bytes(),
            Some(K_AUTOMATION_NOW_UTC_MS),
        );
        let vault_id = Vault::id_for_path(&fs, &root);
        let mut keys = Object::new();
        keys.insert(vault_id.as_str(), TEST_KEY);
        let keys_json = to_json(&Value::Object(keys), JsonFormat::Indented);
        fs.write_file(
            &KeyStore::file_in(&data),
            keys_json.as_bytes(),
            Some(K_AUTOMATION_NOW_UTC_MS),
        );
        Self {
            fs,
            root,
            state,
            data,
            key: TEST_KEY.to_owned(),
        }
    }

    fn target(&self, policy: &str) -> Object {
        let mut t = Object::new();
        t.insert("root", self.root.as_str());
        t.insert("stateDir", self.state.as_str());
        t.insert("name", "Notatki");
        t.insert("policy", policy);
        t.insert("language", "pl");
        t.insert("remindersOn", true);
        t
    }

    fn job(&self, uri: &str, target: Object) -> Object {
        let mut j = Object::new();
        j.insert("uri", uri);
        j.insert("id", "r1");
        j.insert("target", Value::Object(target));
        j
    }

    fn read_raw(&self, rel: &str) -> String {
        String::from_utf8(
            self.fs
                .file(&format!("{}/{rel}", self.root))
                .unwrap_or_default(),
        )
        .expect("utf8")
    }
}

// ---- 1. writesWithTheKey ------------------------------------------------------------------------

#[test]
fn writes_with_the_key() {
    let f = MemFixture::new();
    let clock = Arc::new(FixedClock::utc(K_AUTOMATION_NOW_UTC_MS));
    let mut runner = AutomationRunner::new(&f.data, Arc::new(f.fs.clone()), clock);

    let r = runner.run(&f.job(
        &format!(
            "brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=%C5%BC%C3%B3%C5%82ty+ser&key={}",
            f.key
        ),
        f.target("ask"),
    ));
    assert!(
        r.value("ok").to_bool(),
        "error: {}",
        r.value("error").to_qstring()
    );
    assert!(r.value("keyed").to_bool());
    assert_eq!(r.value("path").to_qstring(), "Zakupy.md");
    assert_eq!(r.value("line").to_int(), 5);
    assert_eq!(
        r.value("file").to_qstring(),
        brulion_qt::dir_file_path(&f.root, "Zakupy.md")
    );
    assert_eq!(r.value("id").to_qstring(), "r1");
    assert_eq!(
        f.read_raw("Zakupy.md"),
        "# Zakupy\n\n## Dziś\n- chleb\n- żółty ser\n"
    );

    // A task with a reminder: the time for the provisional alarm, the notebook for its body.
    let r = runner.run(&f.job(
        &format!(
            "brulion://task?text=Zadzwoni%C4%87+do+mamy&remind=jutro+o+18&vault=notatki&key={}",
            f.key
        ),
        f.target("ask"),
    ));
    assert!(
        r.value("ok").to_bool(),
        "error: {}",
        r.value("error").to_qstring()
    );
    assert_eq!(r.value("reminder").to_qstring(), "2026-11-21 18:00");
    assert_eq!(r.value("kind").to_qstring(), "reminder");
    assert_eq!(
        r.value("vault").to_qstring(),
        Vault::id_for_path(&f.fs, &f.root)
    );
    assert_eq!(r.value("name").to_qstring(), "Notatki");
    assert_eq!(
        f.read_raw("journals/2026-11-20.md"),
        "## Plan\n- [ ] Zadzwonić do mamy ⏰ 2026-11-21 18:00\n"
    );

    // An error of a keyed request: reported, nothing written.
    let r = runner.run(&f.job(
        &format!("brulion://append?page=Brak&text=x&key={}", f.key),
        f.target("ask"),
    ));
    assert!(!r.value("ok").to_bool());
    assert_eq!(r.value("error").to_qstring(), "page_not_found");
    assert!(r.value("keyed").to_bool());
}

// ---- 2. refuses + refuses_data (all 7 rows) -----------------------------------------------------

#[test]
fn refuses_all_rows() {
    let f = MemFixture::new();
    let rows = [
        (
            "no key",
            "brulion://append?page=Zakupy&text=x",
            "ask",
            "key_required",
        ),
        (
            "wrong key",
            "brulion://append?page=Zakupy&text=x&key=zly",
            "ask",
            "wrong_key",
        ),
        (
            "off",
            "brulion://append?page=Zakupy&text=x&key=KEY",
            "off",
            "links_off",
        ),
        (
            "opening",
            "brulion://open?page=Zakupy&key=KEY",
            "ask",
            "needs_app",
        ),
        (
            "a command",
            "brulion://run?extension=a&command=b&key=KEY",
            "ask",
            "needs_app",
        ),
        (
            "another notebook",
            "brulion://append?vault=Praca&page=Zakupy&text=x&key=KEY",
            "ask",
            "unknown_notebook",
        ),
        ("malformed", "brulion://append?text=%ZZ", "ask", "bad_uri"),
    ];

    for (name, uri, policy, expected_error) in rows {
        let before = f.read_raw("Zakupy.md");
        let clock = Arc::new(FixedClock::utc(K_AUTOMATION_NOW_UTC_MS));
        let mut runner = AutomationRunner::new(&f.data, Arc::new(f.fs.clone()), clock);
        let resolved_uri = uri.replace("KEY", &f.key);
        let r = runner.run(&f.job(&resolved_uri, f.target(policy)));
        assert!(!r.value("ok").to_bool(), "row: {name}");
        assert_eq!(r.value("error").to_qstring(), expected_error, "row: {name}");
        assert!(!r.value("keyed").to_bool(), "row: {name}");
        assert!(!r.contains_key("path"), "row: {name}");
        assert_eq!(f.read_raw("Zakupy.md"), before, "row: {name}");
    }
}

// ---- 3. noTarget --------------------------------------------------------------------------------

#[test]
fn no_target() {
    let f = MemFixture::new();
    let clock = Arc::new(FixedClock::utc(K_AUTOMATION_NOW_UTC_MS));
    let mut runner = AutomationRunner::new(&f.data, Arc::new(f.fs.clone()), clock);

    let r = runner.run(&f.job(
        &format!("brulion://append?page=Zakupy&text=x&key={}", f.key),
        Object::new(),
    ));
    assert_eq!(r.value("error").to_qstring(), "no_notebook");

    // Another folder is another notebook: it has no key.
    let mut gone = f.target("ask");
    gone.insert("root", "/tmp/usunięty");
    let r = runner.run(&f.job(
        &format!("brulion://append?page=Zakupy&text=x&key={}", f.key),
        gone.clone(),
    ));
    assert_eq!(r.value("error").to_qstring(), "wrong_key");

    // If the missing folder DID have its own stored key, opening it fails with no_notebook.
    let gone_id = Vault::id_for_path(&f.fs, "/tmp/usunięty");
    let mut keys = Object::new();
    keys.insert(gone_id.as_str(), TEST_KEY);
    f.fs.write_file(
        &KeyStore::file_in(&f.data),
        to_json(&Value::Object(keys), JsonFormat::Indented).as_bytes(),
        Some(K_AUTOMATION_NOW_UTC_MS),
    );
    let r = runner.run(&f.job(
        &format!("brulion://append?page=Zakupy&text=x&key={}", f.key),
        gone,
    ));
    assert_eq!(r.value("error").to_qstring(), "no_notebook");
}

// ---- 4. Real-disk interop with brulion_automation::KeyStore -------------------------------------

#[test]
fn writes_with_the_key_on_real_disk_with_keystore() {
    let dir = TempDir::new("automation-disk");
    let root = dir.file_path("Notatki");
    let data = dir.file_path("data");
    dir.write(
        "Notatki/Zakupy.md",
        "# Zakupy\n\n## Dziś\n- chleb\n".as_bytes(),
    );
    dir.write("Notatki/templates/journal.md", "## Plan\n- \n".as_bytes());

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let vault_id = Vault::id_for_path(fs.as_ref(), &root);
    let mut store = KeyStore::new(KeyStore::file_in(&data));
    let key = store.ensure_key(&vault_id);
    assert!(!key.is_empty());

    let clock = Arc::new(FixedClock::utc(K_AUTOMATION_NOW_UTC_MS));
    let mut runner = AutomationRunner::new(&data, fs, clock);

    let mut target = Object::new();
    target.insert("root", root.as_str());
    target.insert("stateDir", dir.file_path("state"));
    target.insert("name", "Notatki");
    target.insert("policy", "ask");
    target.insert("language", "pl");
    target.insert("remindersOn", true);

    let mut job = Object::new();
    job.insert(
        "uri",
        format!(
            "brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=%C5%BC%C3%B3%C5%82ty+ser&key={key}"
        ),
    );
    job.insert("id", "disk-1");
    job.insert("target", Value::Object(target));

    let r = runner.run(&job);
    assert!(r.value("ok").to_bool(), "{r:?}");
    assert_eq!(r.value("line").to_int(), 5);
    assert_eq!(
        String::from_utf8(dir.read("Notatki/Zakupy.md")).expect("utf8"),
        "# Zakupy\n\n## Dziś\n- chleb\n- żółty ser\n"
    );
    assert_eq!(runner.open_root(), root);
    runner.close_notebook();
    assert!(runner.open_root().is_empty());
}

// ---- 5. AutomationSession queue draining --------------------------------------------------------

struct FakeAutomationHost {
    queue: RefCell<VecDeque<Object>>,
    results: RefCell<Vec<Object>>,
    flushes: Cell<usize>,
}

impl AutomationHost for FakeAutomationHost {
    fn take_job(&self) -> Option<Object> {
        self.queue.borrow_mut().pop_front()
    }

    fn on_finished(&self, result: Object) {
        self.results.borrow_mut().push(result);
    }

    fn flush_log(&self) {
        self.flushes.set(self.flushes.get() + 1);
    }
}

#[test]
fn automation_session_drains_queue_and_flushes_logs() {
    let f = MemFixture::new();
    let clock = Arc::new(FixedClock::utc(K_AUTOMATION_NOW_UTC_MS));
    let host = Rc::new(FakeAutomationHost {
        queue: RefCell::new(VecDeque::from([
            f.job(
                &format!("brulion://append?page=Zakupy&text=mleko&key={}", f.key),
                f.target("ask"),
            ),
            f.job("brulion://append?page=Zakupy&text=maslo", f.target("ask")),
        ])),
        results: RefCell::new(Vec::new()),
        flushes: Cell::new(0),
    });

    let mut session = AutomationSession::new(&f.data, Arc::new(f.fs.clone()), clock, host.clone());
    assert_eq!(session.drain_pending(), 2);
    assert!(!session.poll_once());
    assert_eq!(host.flushes.get(), 2);
    let results = host.results.borrow();
    assert_eq!(results.len(), 2);
    assert!(results[0].value("ok").to_bool());
    assert!(!results[1].value("ok").to_bool());
    assert_eq!(results[1].value("error").to_qstring(), "key_required");
}
