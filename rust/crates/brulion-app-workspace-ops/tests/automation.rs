//! Port of all 11 tests from `tests/app/shell/tst_automation.cpp` plus `callback_allowed` and
//! `automation_error_text` tests.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_app_workspace_ops::automation::{
    AppStatus, AutomationController, AutomationEvent, AutomationHost, ChatPartnerInfo, VaultWriter,
    automation_error_text, callback_allowed,
};
use brulion_automation::{
    Context, KnownNotebook, Outcome, Plan, Request, execute, parse_uri, plan,
};
use brulion_dates::{Now, TimeZone};
use brulion_notebook::session::{Notebook, NotebookOptions};
use brulion_qtjson::Object;
use brulion_qurl::Url;
use brulion_vault::{StdFs, SystemClock, Vault};
use jiff::civil::DateTime;

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "brulion-app-workspace-ops-auto-{}-{}-{id}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path_str(&self, rel: &str) -> String {
        self.0.join(rel).to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_raw(file: &str, bytes: &[u8]) {
    if let Some(parent) = Path::new(file).parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(file, bytes).unwrap();
}

fn read_raw(file: &str) -> Vec<u8> {
    std::fs::read(file).unwrap_or_default()
}

fn make_notebook(tmp: &TempDir, name: &str) -> String {
    let root = tmp.path_str(name);
    write_raw(
        &format!("{root}/Zakupy.md"),
        b"# Zakupy\n\n## Dzi\xC5\x9B\n- chleb\n\n## Jutro\n- ser\n",
    );
    write_raw(
        &format!("{root}/templates/journal.md"),
        b"## Plan dnia\n- \n",
    );
    root
}

struct FakeAutomationHost {
    status: AppStatus,
    notebook: Option<Notebook>,
    root: String,
    in_docs: bool,
    docs_root: String,
    last_user_vault: String,
    recents: Vec<KnownNotebook>,
    data_dir: String,
    policy: String,
    language: String,
    now: Now,
    partners: Vec<ChatPartnerInfo>,
    default_partner: String,
    approved_commands: Vec<(String, String)>,
    ran_commands: Vec<(String, String, String)>,
    opened_external: Vec<String>,
    routes: Vec<Object>,
}

impl FakeAutomationHost {
    fn new(tmp: &TempDir) -> Self {
        let data_dir = tmp.path_str("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        Self {
            status: AppStatus::Boot,
            notebook: None,
            root: String::new(),
            in_docs: false,
            docs_root: String::new(),
            last_user_vault: String::new(),
            recents: Vec::new(),
            data_dir,
            policy: "ask".to_owned(),
            language: "en".to_owned(),
            now: Now::new(
                DateTime::new(2026, 11, 20, 10, 0, 0, 0).unwrap(),
                TimeZone::UTC,
            ),
            partners: Vec::new(),
            default_partner: String::new(),
            approved_commands: Vec::new(),
            ran_commands: Vec::new(),
            opened_external: Vec::new(),
            routes: Vec::new(),
        }
    }

    fn open(&mut self, root: &str) {
        let state_dir = format!("{root}-state");
        std::fs::create_dir_all(&state_dir).unwrap();
        let nb = Notebook::open(
            root,
            NotebookOptions {
                state_dir,
                ..NotebookOptions::default()
            },
            Arc::new(StdFs::new()),
            Arc::new(SystemClock),
        )
        .expect("open notebook");
        self.root = root.to_owned();
        self.in_docs = !self.docs_root.is_empty() && root == self.docs_root;
        if !self.in_docs {
            self.last_user_vault = root.to_owned();
            if !self.recents.iter().any(|r| r.root == root) {
                let name = Path::new(root)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.recents.push(KnownNotebook {
                    root: root.to_owned(),
                    name,
                });
            }
        }
        self.notebook = Some(nb);
        self.status = AppStatus::Ready;
    }

    fn current_route(&self) -> Object {
        self.routes.last().cloned().unwrap_or_default()
    }
}

impl AutomationHost for FakeAutomationHost {
    fn app_status(&self) -> AppStatus {
        self.status
    }

    fn is_open(&self) -> bool {
        self.notebook.is_some()
    }

    fn in_docs_vault(&self) -> bool {
        self.in_docs
    }

    fn root_path(&self) -> String {
        self.root.clone()
    }

    fn vault_id(&self) -> String {
        self.notebook
            .as_ref()
            .map(|_| Vault::id_for_path(&StdFs::new(), &self.root))
            .unwrap_or_default()
    }

    fn vault_id_for_path(&self, root: &str) -> String {
        Vault::id_for_path(&StdFs::new(), root)
    }

    fn last_user_vault(&self) -> String {
        self.last_user_vault.clone()
    }

    fn recent_vaults(&self) -> Vec<KnownNotebook> {
        self.recents.clone()
    }

    fn is_docs_path(&self, path: &str) -> bool {
        !self.docs_root.is_empty() && path == self.docs_root
    }

    fn open_recent_vault(&mut self, root: &str) -> bool {
        self.open(root);
        true
    }

    fn data_dir(&self) -> String {
        self.data_dir.clone()
    }

    fn policy_setting(&self) -> String {
        self.policy.clone()
    }

    fn set_policy_setting(&mut self, policy: &str) {
        self.policy = policy.to_owned();
    }

    fn language(&self) -> String {
        self.language.clone()
    }

    fn follows_outside_links(&self) -> bool {
        false
    }

    fn device_state_path(&self, root: &str) -> String {
        format!("{root}-state")
    }

    fn now(&self) -> Now {
        self.now.clone()
    }

    fn finish_indexing(&mut self) {
        if let Some(nb) = self.notebook.as_mut() {
            let _ = nb.index();
        }
    }

    fn plan_request(&mut self, request: &Request, context: &Context) -> Option<Plan> {
        let nb = self.notebook.as_mut()?;
        let (vault, index) = nb.vault_and_index();
        Some(plan(request, vault, index, context))
    }

    fn execute_plan(&mut self, p: &Plan, request_id: &str) -> Option<Outcome> {
        let nb = self.notebook.as_mut()?;
        let mut writer = VaultWriter::new(nb.vault());
        let outcome = execute(p, &mut writer, request_id);
        nb.sync();
        Some(outcome)
    }

    fn chat_partners(&self) -> Vec<ChatPartnerInfo> {
        self.partners.clone()
    }

    fn default_chat_partner(&self) -> String {
        self.default_partner.clone()
    }

    fn has_approved_command(&self, extension: &str, command: &str) -> bool {
        self.approved_commands
            .iter()
            .any(|(e, c)| e == extension && c == command)
    }

    fn run_extension_command(
        &mut self,
        extension: &str,
        command: &str,
        page: &str,
        _args: &Object,
    ) {
        self.ran_commands
            .push((extension.to_owned(), command.to_owned(), page.to_owned()));
    }

    fn open_external_url(&mut self, url: &Url) {
        self.opened_external.push(url.to_encoded());
    }
}

fn drain_events(
    ctrl: &mut AutomationController,
    host: &mut FakeAutomationHost,
) -> Vec<AutomationEvent> {
    let events = ctrl.take_events();
    for ev in &events {
        if let AutomationEvent::Navigate(route) = ev {
            host.routes.push(route.clone());
        }
    }
    events
}

fn count_ui_actions(events: &[AutomationEvent], action: &str) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, AutomationEvent::UiActionRequested(a) if a == action))
        .count()
}

fn last_toast(events: &[AutomationEvent]) -> String {
    events
        .iter()
        .rev()
        .find_map(|e| match e {
            AutomationEvent::Toast { text, .. } => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn opens() {
    let tmp = TempDir::new("opens");
    let root = make_notebook(&tmp, "opens");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    let mut ctrl = AutomationController::new();

    ctrl.receive_uri(&mut host, "brulion://open?page=zakupy&heading=Jutro", "");
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("path").to_qstring(), "Zakupy.md");
    assert_eq!(host.current_route().value("heading").to_qstring(), "Jutro");

    ctrl.receive_uri(&mut host, "brulion://daily?date=wczoraj", "");
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("view").to_qstring(), "journal");
    assert_eq!(
        host.current_route().value("date").to_qstring(),
        "2026-11-19"
    );

    ctrl.receive_uri(
        &mut host,
        "web+brulion://search?q=%C5%BC%C3%B3%C5%82w",
        "web",
    );
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("view").to_qstring(), "search");
    assert_eq!(host.current_route().value("query").to_qstring(), "żółw");

    ctrl.receive_uri(&mut host, "brulion://view?name=calendar", "");
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("view").to_qstring(), "calendar");

    // Opening a day never creates its note.
    assert!(!Path::new(&format!("{root}/journals/2026-11-19.md")).exists());

    ctrl.receive_uri(&mut host, "brulion://capture", "");
    let events = drain_events(&mut ctrl, &mut host);
    assert!(
        events.contains(&AutomationEvent::QuickCapture)
            || count_ui_actions(&events, "capture") == 1
    );
}

#[test]
fn writing_asks_first() {
    let tmp = TempDir::new("asks");
    let root = make_notebook(&tmp, "asks");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    let mut ctrl = AutomationController::new();

    ctrl.receive_uri(
        &mut host,
        "brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=Mleko&x-source=Strona",
        "",
    );
    let events = drain_events(&mut ctrl, &mut host);
    assert_eq!(count_ui_actions(&events, "automation"), 1);

    let pending = ctrl.pending_automation(&host).expect("pending automation");
    assert_eq!(pending.action, "append");
    assert_eq!(pending.target, "Zakupy");
    assert_eq!(pending.heading, "Dziś");
    assert_eq!(pending.block, "- Mleko");
    assert_eq!(pending.source, "Strona");

    let before = read_raw(&format!("{root}/Zakupy.md"));
    // Cancel: nothing written.
    ctrl.dismiss_automation();
    assert!(ctrl.pending_automation(&host).is_none());
    assert_eq!(read_raw(&format!("{root}/Zakupy.md")), before);

    // Confirm write.
    ctrl.receive_uri(
        &mut host,
        "brulion://append?page=Zakupy&heading=Dzi%C5%9B&text=Mleko",
        "",
    );
    let _ = drain_events(&mut ctrl, &mut host);
    let result = ctrl.confirm_automation(&mut host);
    assert!(result.ok, "{}", result.error);
    assert_eq!(
        read_raw(&format!("{root}/Zakupy.md")),
        "# Zakupy\n\n## Dziś\n- chleb\n- Mleko\n\n## Jutro\n- ser\n".as_bytes()
    );
    assert!(ctrl.pending_automation(&host).is_none());
    assert!(!ctrl.confirm_automation(&mut host).ok);
}

#[test]
fn key_writes_at_once() {
    let tmp = TempDir::new("keyed");
    let root = make_notebook(&tmp, "keyed");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    let mut ctrl = AutomationController::new();

    let k = ctrl.create_automation_key(&host);
    assert_eq!(k.len(), 32);
    assert_eq!(ctrl.automation_key(&host), k);
    let _ = ctrl.take_events();

    ctrl.receive_uri(
        &mut host,
        &format!("brulion://task?text=Zadzwoni%C4%87+do+mamy&remind=jutro+o+18&key={k}"),
        "",
    );
    let events = drain_events(&mut ctrl, &mut host);
    assert_eq!(count_ui_actions(&events, "automation"), 0);
    assert_eq!(
        String::from_utf8(read_raw(&format!("{root}/journals/2026-11-20.md"))).unwrap(),
        "## Plan dnia\n- [ ] Zadzwonić do mamy ⏰ 2026-11-21 18:00\n"
    );
    let toast_with_action: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            AutomationEvent::ToastWithAction { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(toast_with_action, vec!["Reminder added to today's journal"]);

    // New page with key (case-insensitive uppercase key): opens by default.
    ctrl.receive_uri(
        &mut host,
        &format!(
            "brulion://new?title=Pomys%C5%82y&text=pierwszy&key={}",
            k.to_uppercase()
        ),
        "",
    );
    drain_events(&mut ctrl, &mut host);
    assert_eq!(read_raw(&format!("{root}/Pomysły.md")), b"pierwszy\n");
    assert_eq!(
        host.current_route().value("path").to_qstring(),
        "Pomysły.md"
    );

    // Never overwrites an existing page: opens it instead.
    ctrl.receive_uri(
        &mut host,
        &format!("brulion://new?title=zakupy&text=inne&key={k}"),
        "",
    );
    drain_events(&mut ctrl, &mut host);
    assert_eq!(
        read_raw(&format!("{root}/Zakupy.md")),
        "# Zakupy\n\n## Dziś\n- chleb\n\n## Jutro\n- ser\n".as_bytes()
    );
    assert_eq!(host.current_route().value("path").to_qstring(), "Zakupy.md");
}

#[test]
fn refusals() {
    let tmp = TempDir::new("refusals");
    let root = make_notebook(&tmp, "refusals");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    let mut ctrl = AutomationController::new();

    let k = ctrl.create_automation_key(&host);
    let before = read_raw(&format!("{root}/Zakupy.md"));
    let _ = ctrl.take_events();

    ctrl.receive_uri(&mut host, "brulion://append?page=Zakupy&text=x&key=zly", "");
    let events = drain_events(&mut ctrl, &mut host);
    assert!(last_toast(&events).contains("key"));

    // Policy Key: no dialog, no write without key; opening still works.
    ctrl.set_policy(&mut host, "key");
    assert_eq!(ctrl.policy(&host), "key");
    ctrl.receive_uri(&mut host, "brulion://append?page=Zakupy&text=x", "");
    let events = drain_events(&mut ctrl, &mut host);
    assert_eq!(count_ui_actions(&events, "automation"), 0);
    assert_eq!(read_raw(&format!("{root}/Zakupy.md")), before);

    ctrl.receive_uri(&mut host, "brulion://open?page=Zakupy%23Jutro", "");
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("heading").to_qstring(), "Jutro");

    // Policy Off: nothing, not even with key.
    ctrl.set_policy(&mut host, "off");
    ctrl.receive_uri(
        &mut host,
        &format!("brulion://append?page=Zakupy&text=x&key={k}"),
        "",
    );
    ctrl.receive_uri(&mut host, "brulion://daily", "");
    let events = drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("heading").to_qstring(), "Jutro");
    assert_eq!(read_raw(&format!("{root}/Zakupy.md")), before);
    assert!(last_toast(&events).contains("Settings"));

    ctrl.set_policy(&mut host, "whatever");
    assert_eq!(ctrl.policy(&host), "ask");

    // Malformed addresses and unknown parts are told, never guessed.
    let _ = ctrl.take_events();
    ctrl.receive_uri(&mut host, "brulion://append?text=50%", "");
    ctrl.receive_uri(
        &mut host,
        &format!("brulion://append?page=Zakupy&heding=Dzi%C5%9B&text=x&key={k}"),
        "",
    );
    ctrl.receive_uri(&mut host, "brulion://delete?page=Zakupy", "");
    let events = drain_events(&mut ctrl, &mut host);
    let toast_count = events
        .iter()
        .filter(|e| matches!(e, AutomationEvent::Toast { .. }))
        .count();
    assert_eq!(toast_count, 3);
    assert_eq!(read_raw(&format!("{root}/Zakupy.md")), before);

    // Unapproved extension command never runs.
    ctrl.receive_uri(
        &mut host,
        &format!("brulion://run?extension=obca&command=zrob&key={k}"),
        "",
    );
    let events = drain_events(&mut ctrl, &mut host);
    assert!(last_toast(&events).contains("obca/zrob"));
}

#[test]
fn keys_per_notebook() {
    let tmp = TempDir::new("keysA");
    let first = make_notebook(&tmp, "keysA");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&first);
    let mut ctrl = AutomationController::new();

    let k = ctrl.create_automation_key(&host);
    assert_eq!(ctrl.create_automation_key(&host), k);
    let renewed = ctrl.renew_automation_key(&host);
    assert!(!renewed.is_empty() && renewed != k);

    ctrl.receive_uri(
        &mut host,
        &format!("brulion://append?page=Zakupy&text=stary&key={k}"),
        "",
    );
    let _ = drain_events(&mut ctrl, &mut host);
    assert!(!String::from_utf8_lossy(&read_raw(&format!("{first}/Zakupy.md"))).contains("stary"));

    ctrl.remove_automation_key(&host);
    assert_eq!(ctrl.automation_key(&host), "");
    ctrl.receive_uri(
        &mut host,
        &format!("brulion://append?page=Zakupy&text=bez&key={renewed}"),
        "",
    );
    let events = drain_events(&mut ctrl, &mut host);
    assert_eq!(count_ui_actions(&events, "automation"), 0);
    assert!(!String::from_utf8_lossy(&read_raw(&format!("{first}/Zakupy.md"))).contains("bez"));
}

#[test]
fn waits_for_the_notebook() {
    let tmp = TempDir::new("launch");
    let root = make_notebook(&tmp, "launch");
    let mut host = FakeAutomationHost::new(&tmp);
    let mut ctrl = AutomationController::new();

    // URIs received before the notebook finishes opening are queued.
    ctrl.receive_uri(&mut host, "brulion://open?page=Zakupy", "");
    ctrl.receive_uri(&mut host, "brulion://view?name=tasks", "");
    assert_eq!(ctrl.waiting_count(), 2);

    host.open(&root);
    ctrl.apply_pending_uris(&mut host);
    drain_events(&mut ctrl, &mut host);
    assert_eq!(ctrl.waiting_count(), 0);
    assert_eq!(host.routes.len(), 2);
    assert_eq!(host.routes[0].value("path").to_qstring(), "Zakupy.md");
    assert_eq!(host.routes[1].value("view").to_qstring(), "tasks");
}

#[test]
fn other_notebook() {
    let tmp = TempDir::new("other");
    let home = make_notebook(&tmp, "Dom");
    let work = make_notebook(&tmp, "Praca");
    write_raw(&format!("{work}/Projekt.md"), b"- start\n");

    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&work);
    host.open(&home);
    let mut ctrl = AutomationController::new();

    // Named by folder name: opens `Praca` first, then applies waiting URI there.
    ctrl.receive_uri(&mut host, "brulion://open?vault=praca&page=Projekt", "");
    ctrl.apply_pending_uris(&mut host);
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.root, work);
    assert_eq!(
        host.current_route().value("path").to_qstring(),
        "Projekt.md"
    );

    // Unknown notebook: told in toast, current notebook stays open.
    ctrl.receive_uri(&mut host, "brulion://open?vault=Nieznany&page=Projekt", "");
    let events = drain_events(&mut ctrl, &mut host);
    assert!(last_toast(&events).contains("Nieznany"));
    assert_eq!(host.root, work);
}

#[test]
fn from_the_documentation() {
    let tmp = TempDir::new("docs-back");
    let root = make_notebook(&tmp, "docs-back");
    let docs = make_notebook(&tmp, "docs-en");
    let mut host = FakeAutomationHost::new(&tmp);
    host.docs_root = docs.clone();
    host.open(&root);
    host.open(&docs);
    assert!(host.in_docs);
    let mut ctrl = AutomationController::new();

    ctrl.receive_uri(&mut host, "brulion://open?page=Zakupy", "");
    ctrl.apply_pending_uris(&mut host);
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.root, root);
    assert_eq!(host.current_route().value("path").to_qstring(), "Zakupy.md");
}

#[test]
fn instance_message_and_note_links() {
    let tmp = TempDir::new("messages");
    let root = make_notebook(&tmp, "messages");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    let mut ctrl = AutomationController::new();

    ctrl.receive_uri(&mut host, "brulion://open?page=Zakupy", "instance");
    drain_events(&mut ctrl, &mut host);
    assert_eq!(host.current_route().value("path").to_qstring(), "Zakupy.md");

    // Link clicked in a note: writes ask for confirmation like any other.
    ctrl.receive_uri(&mut host, "brulion://capture?text=Z+notatki", "note");
    let events = drain_events(&mut ctrl, &mut host);
    assert_eq!(count_ui_actions(&events, "automation"), 1);
    assert_eq!(ctrl.pending_automation(&host).unwrap().block, "- Z notatki");
    ctrl.dismiss_automation();
}

#[test]
fn links() {
    let tmp = TempDir::new("links");
    let root = make_notebook(&tmp, "Mój notatnik");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    let mut ctrl = AutomationController::new();

    let k = ctrl.create_automation_key(&host);
    let params = BTreeMap::from([
        ("page".to_owned(), "Zakupy".to_owned()),
        ("text".to_owned(), "Mleko 2%".to_owned()),
    ]);
    let link = ctrl.automation_link(&host, "append", &params, true);
    let parsed = parse_uri(&link);
    let req = parsed.request.expect("valid automation link");
    assert_eq!(req.vault, "Mój notatnik");
    assert_eq!(req.key, k);
    assert_eq!(req.value(&["text"]), "Mleko 2%");

    let x_params = BTreeMap::from([("text".to_owned(), "x".to_owned())]);
    assert!(
        !ctrl
            .automation_link(&host, "append", &x_params, false)
            .contains("key=")
    );
    assert!(
        ctrl.automation_link(&host, "nonsense", &BTreeMap::new(), false)
            .is_empty()
    );
    assert_eq!(
        ctrl.page_automation_link(&host, "Zakupy.md", "Jutro", ""),
        "brulion://open?page=Zakupy&heading=Jutro&vault=M%C3%B3j%20notatnik"
    );
}

#[test]
fn prompt_links() {
    let tmp = TempDir::new("prompty");
    let root = make_notebook(&tmp, "prompty");
    let mut host = FakeAutomationHost::new(&tmp);
    host.open(&root);
    host.partners = vec![ChatPartnerInfo {
        id: "acp:claude".to_owned(),
        label: "Claude Code".to_owned(),
    }];
    let mut ctrl = AutomationController::new();

    ctrl.receive_uri(
        &mut host,
        "brulion://chat?prompt=Co%20mam%20kupi%C4%87%3F%E2%80%8B&page=zakupy&partner=acp%3Aclaude",
        "",
    );
    drain_events(&mut ctrl, &mut host);
    let route = host.current_route();
    assert_eq!(route.value("view").to_qstring(), "chat");
    assert!(route.value("new").to_bool());
    assert!(route.value("fromLink").to_bool());
    assert_eq!(route.value("draft").to_qstring(), "Co mam kupić?");
    assert_eq!(route.value("hidden").to_int(), 1);
    assert_eq!(route.value("page").to_qstring(), "Zakupy");
    assert_eq!(route.value("partner").to_qstring(), "acp:claude");
    assert!(!route.contains_key("prompt"));

    // Match by label as well; unknown partner/page reported without writing.
    ctrl.receive_uri(
        &mut host,
        "brulion://chat?prompt=Hej&partner=claude%20code",
        "",
    );
    drain_events(&mut ctrl, &mut host);
    assert_eq!(
        host.current_route().value("partner").to_qstring(),
        "acp:claude"
    );

    ctrl.receive_uri(
        &mut host,
        "brulion://chat?prompt=Hej&partner=acp%3Agemini&page=Brak",
        "",
    );
    drain_events(&mut ctrl, &mut host);
    let route = host.current_route();
    assert!(!route.contains_key("partner"));
    assert_eq!(route.value("partnerMissing").to_qstring(), "acp:gemini");
    assert_eq!(route.value("pageMissing").to_qstring(), "Brak");
    assert!(!Path::new(&format!("{root}/AI")).exists());

    let link = ctrl.chat_prompt_link("Podsumuj „Zakupy”", "acp:claude", "Zakupy");
    assert_eq!(
        link,
        "brulion://chat?prompt=Podsumuj%20%E2%80%9EZakupy%E2%80%9D&partner=acp%3Aclaude&page=Zakupy"
    );
    assert!(!link.contains("vault="));
}

#[test]
fn callback_and_error_helpers() {
    assert!(callback_allowed(&Url::new("myapp://done")));
    assert!(callback_allowed(&Url::new("http://example.com")));
    assert!(callback_allowed(&Url::new("https://example.com")));
    assert!(!callback_allowed(&Url::new("file:///etc/passwd")));
    assert!(!callback_allowed(&Url::new("javascript:alert(1)")));
    assert!(!callback_allowed(&Url::new("data:text/plain,hi")));
    assert!(!callback_allowed(&Url::new("vbscript:x")));
    assert!(!callback_allowed(&Url::new("blob:https://example.com/1")));
    assert!(!callback_allowed(&Url::new("about:blank")));
    assert!(!callback_allowed(&Url::new("content://example/item")));
    assert!(!callback_allowed(&Url::new("intent://example")));
    assert!(!callback_allowed(&Url::new("brulion://open")));
    assert!(!callback_allowed(&Url::new("web+brulion://open")));
    assert!(automation_error_text("links_off", "").contains("Settings"));
    assert!(automation_error_text("not_approved", "a/b").contains("a/b"));
}
