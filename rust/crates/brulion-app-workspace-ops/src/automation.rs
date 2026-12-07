//! `brulion://` automation controller (`src/app/shell/appautomation.cpp`): handles URI links,
//! policy (`ask` / `key` / `off`), per-notebook keys via [`brulion_automation::KeyStore`],
//! waiting queue while a notebook opens, notebook switching, confirmation dialog state,
//! compare-and-swap writes through [`VaultWriter`], x-callback URL validation, chat prompt
//! partner resolution, and translated toasts/error messages.

use std::collections::{BTreeMap, HashMap};

use brulion_automation::{
    Access, Action, Context, Decision, KeyState, KeyStore, KnownNotebook, LinkPolicy, Outcome,
    Place, Plan, Request, UriError, Writer, access_name, action_from_name, action_name, build_uri,
    chat_link_uri, decide, failure, key_state, match_notebook, parse_uri, policy_from_name,
    policy_name, uri_error_code, with_query,
};
use brulion_dates::{Now, iso_date, ui_locale_or};
use brulion_notebook::{Edit, WriteOptions, WriteResult, WriteStatus, decode_text};
use brulion_qt::{eq_ignoring_case, left};
use brulion_qtjson::{Object, Value};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use brulion_vault::{ChangeSource, Vault, VaultFs, WriteOutcome};

/// Settings key for the automation link policy (`AppSettings`).
pub const POLICY_SETTING_KEY: &str = "automation/links";
/// Maximum waiting URIs queued while no notebook is ready.
pub const MAX_WAITING_URIS: usize = 8;

/// Writes through an open [`Vault`] using compare-and-swap and strict UTF-8 validation
/// (`VaultWriter` in `appautomation.cpp`).
#[derive(Debug)]
pub struct VaultWriter<'a> {
    vault: &'a mut Vault,
}

impl<'a> VaultWriter<'a> {
    pub fn new(vault: &'a mut Vault) -> Self {
        Self { vault }
    }
}

impl Writer for VaultWriter<'_> {
    fn edit(&mut self, path: &str, edit: Edit<'_>, options: &WriteOptions) -> WriteResult {
        let mut out = WriteResult {
            path: path.to_owned(),
            ..WriteResult::default()
        };
        let attempts = options.attempts.max(1);
        for _ in 0..attempts {
            let exists = self.vault.exists(path)
                || self
                    .vault
                    .fs()
                    .metadata(&self.vault.absolute_path(path))
                    .is_some_and(|m| m.is_file());
            if !exists && !options.may_create {
                out.status = WriteStatus::NotFound;
                return out;
            }
            let current = if exists {
                let Some(bytes) = self.vault.read_binary(path) else {
                    out.status = WriteStatus::Failed;
                    out.error = self.vault.error_string().to_owned();
                    return out;
                };
                if std::str::from_utf8(&bytes).is_err() {
                    out.status = WriteStatus::Encoding;
                    return out;
                }
                decode_text(&bytes)
            } else {
                String::new()
            };
            let input = if exists {
                current.as_str()
            } else {
                options.initial_text.as_str()
            };
            let Some(next) = edit(input, exists) else {
                out.status = WriteStatus::Refused;
                return out;
            };
            out.before.clone_from(&current);
            out.after.clone_from(&next);
            if exists && next == current {
                out.status = WriteStatus::Unchanged;
                return out;
            }
            let expected = if exists { current.as_str() } else { "" };
            match self
                .vault
                .write_text_if_unchanged(path, &next, expected, ChangeSource::User)
            {
                WriteOutcome::Written => {
                    out.status = WriteStatus::Written;
                    out.created = !exists;
                    return out;
                }
                WriteOutcome::Changed => continue,
                WriteOutcome::Failed => {
                    out.status = WriteStatus::Failed;
                    out.error = self.vault.error_string().to_owned();
                    return out;
                }
            }
        }
        out.status = WriteStatus::Conflict;
        out
    }
}

/// Whether `url` is a safe x-callback address (valid, non-empty scheme, never Brulion's own,
/// files, data, scripts, content, or intents).
pub fn callback_allowed(url: &Url) -> bool {
    const REFUSED: [&str; 10] = [
        "brulion",
        "web+brulion",
        "file",
        "data",
        "javascript",
        "vbscript",
        "blob",
        "about",
        "content",
        "intent",
    ];
    let scheme = url.scheme();
    url.is_valid() && !scheme.is_empty() && !REFUSED.contains(&to_lower(scheme).as_str())
}

/// Deduplicated list of known user notebooks: the open one first, then recent ones, excluding
/// documentation notebooks.
pub fn known_notebooks(
    open_root: &str,
    recent: &[KnownNotebook],
    is_docs: impl Fn(&str) -> bool,
    fs: &dyn VaultFs,
) -> Vec<KnownNotebook> {
    let mut out: Vec<KnownNotebook> = Vec::new();
    let mut add = |root: &str, name: &str| {
        if root.is_empty() || is_docs(root) {
            return;
        }
        let id = Vault::id_for_path(fs, root);
        if out.iter().any(|k| Vault::id_for_path(fs, &k.root) == id) {
            return;
        }
        let resolved_name = if name.is_empty() {
            file_name_of(root).to_owned()
        } else {
            name.to_owned()
        };
        out.push(KnownNotebook {
            root: root.to_owned(),
            name: resolved_name,
        });
    };
    add(open_root, "");
    for item in recent {
        add(&item.root, &item.name);
    }
    out
}

fn file_name_of(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Lifecycle state of the app shell as seen by [`AutomationController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppStatus {
    #[default]
    Boot,
    Loading,
    Ready,
    Other,
}

/// Chat partner descriptor for `brulion://chat?partner=…` matching.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatPartnerInfo {
    pub id: String,
    pub label: String,
}

/// Pending automation confirmation dialog data (`AppController::pendingAutomation`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PendingAutomationInfo {
    pub action: String,
    pub access: String,
    pub kind: String,
    pub notebook: String,
    pub target: String,
    pub path: String,
    pub heading: String,
    pub block_id: String,
    pub place: String,
    pub block: String,
    pub journal: bool,
    pub day: String,
    pub today: bool,
    pub new_page: bool,
    pub exists: bool,
    pub extension: String,
    pub command: String,
    pub when: String,
    pub source: String,
    pub origin: String,
}

/// Result of [`AutomationController::confirm_automation`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConfirmResult {
    pub ok: bool,
    pub error: String,
    pub path: String,
}

/// Events emitted by [`AutomationController`].
#[derive(Debug, Clone, PartialEq)]
pub enum AutomationEvent {
    AutomationChanged,
    PendingAutomationChanged,
    PublishAutomationTarget(Option<Object>),
    Toast {
        text: String,
        kind: String,
    },
    ToastWithAction {
        id: i32,
        text: String,
        kind: String,
        action_label: String,
    },
    ShowWindow,
    Navigate(Object),
    QuickCapture,
    UiActionRequested(String),
}

/// Host capabilities required by [`AutomationController`].
pub trait AutomationHost {
    fn app_status(&self) -> AppStatus;
    fn is_open(&self) -> bool;
    fn in_docs_vault(&self) -> bool;
    fn root_path(&self) -> String;
    fn vault_id(&self) -> String;
    fn vault_id_for_path(&self, root: &str) -> String;
    fn last_user_vault(&self) -> String;
    fn recent_vaults(&self) -> Vec<KnownNotebook>;
    fn is_docs_path(&self, path: &str) -> bool;
    fn open_recent_vault(&mut self, root: &str) -> bool;
    fn data_dir(&self) -> String;
    fn policy_setting(&self) -> String;
    fn set_policy_setting(&mut self, policy: &str);
    fn language(&self) -> String;
    fn follows_outside_links(&self) -> bool;
    fn device_state_path(&self, root: &str) -> String;
    fn now(&self) -> Now;
    fn finish_indexing(&mut self);
    fn plan_request(&mut self, request: &Request, context: &Context) -> Option<Plan>;
    fn execute_plan(&mut self, plan: &Plan, request_id: &str) -> Option<Outcome>;
    fn chat_partners(&self) -> Vec<ChatPartnerInfo>;
    fn default_chat_partner(&self) -> String;
    fn resolve_route(&self, route: Object) -> Object {
        route
    }
    fn has_approved_command(&self, extension: &str, command: &str) -> bool;
    fn run_extension_command(&mut self, extension: &str, command: &str, page: &str, args: &Object);
    fn open_external_url(&mut self, url: &Url);
}

#[derive(Debug, Clone)]
struct PendingAutomation {
    request: Request,
    plan: Plan,
    origin: String,
}

/// Controller for `brulion://` automation addresses (`src/app/shell/appautomation.cpp`).
#[derive(Debug, Default)]
pub struct AutomationController {
    waiting_uris: Vec<(String, String)>,
    pending: Option<PendingAutomation>,
    next_toast_id: i32,
    automation_toasts: HashMap<i32, Object>,
    events: Vec<AutomationEvent>,
}

impl AutomationController {
    pub fn new() -> Self {
        Self {
            waiting_uris: Vec::new(),
            pending: None,
            next_toast_id: 1,
            automation_toasts: HashMap::new(),
            events: Vec::new(),
        }
    }

    /// Current policy name (`"ask"` | `"key"` | `"off"`).
    pub fn policy(&self, host: &dyn AutomationHost) -> &'static str {
        policy_name(policy_from_name(&host.policy_setting()))
    }

    pub fn set_policy(&mut self, host: &mut dyn AutomationHost, policy: &str) {
        let name = policy_name(policy_from_name(policy));
        if name == self.policy(host) {
            return;
        }
        host.set_policy_setting(name);
        self.events.push(AutomationEvent::AutomationChanged);
        self.publish_automation_target(host);
    }

    /// Current notebook's automation key (`""` if none, closed, or docs).
    pub fn automation_key(&self, host: &dyn AutomationHost) -> String {
        if !host.is_open() || host.in_docs_vault() {
            return String::new();
        }
        KeyStore::new(KeyStore::file_in(&host.data_dir())).key(&host.vault_id())
    }

    pub fn create_automation_key(&mut self, host: &dyn AutomationHost) -> String {
        if !host.is_open() || host.in_docs_vault() {
            return String::new();
        }
        let mut store = KeyStore::new(KeyStore::file_in(&host.data_dir()));
        let key = store.ensure_key(&host.vault_id());
        if key.is_empty() {
            let msg = tr!(
                "brulion::shell::AppController",
                "Could not save the automation key: %1",
                store.error()
            );
            self.toast(msg, "error");
        }
        self.events.push(AutomationEvent::AutomationChanged);
        self.publish_automation_target(host);
        key
    }

    pub fn renew_automation_key(&mut self, host: &dyn AutomationHost) -> String {
        if !host.is_open() || host.in_docs_vault() {
            return String::new();
        }
        let mut store = KeyStore::new(KeyStore::file_in(&host.data_dir()));
        let key = store.renew(&host.vault_id());
        if key.is_empty() {
            let msg = tr!(
                "brulion::shell::AppController",
                "Could not save the automation key: %1",
                store.error()
            );
            self.toast(msg, "error");
        } else {
            let msg = tr!(
                "brulion::shell::AppController",
                "New automation key: links and automations with the old one no longer write."
            );
            self.toast(msg, "info");
        }
        self.events.push(AutomationEvent::AutomationChanged);
        self.publish_automation_target(host);
        key
    }

    pub fn remove_automation_key(&mut self, host: &dyn AutomationHost) {
        if !host.is_open() || host.in_docs_vault() {
            return;
        }
        let mut store = KeyStore::new(KeyStore::file_in(&host.data_dir()));
        if !store.remove(&host.vault_id()) {
            let msg = tr!(
                "brulion::shell::AppController",
                "Could not save the automation key: %1",
                store.error()
            );
            self.toast(msg, "error");
        }
        self.events.push(AutomationEvent::AutomationChanged);
        self.publish_automation_target(host);
    }

    /// Builds a `brulion://` URI for `action` and `params` (parameters ordered canonically).
    pub fn automation_link(
        &self,
        host: &dyn AutomationHost,
        action: &str,
        params: &BTreeMap<String, String>,
        with_key: bool,
    ) -> String {
        const ORDER: [&str; 10] = [
            "page", "title", "date", "heading", "block", "text", "due", "remind", "alarm", "query",
        ];
        let Some(parsed) = action_from_name(action) else {
            return String::new();
        };
        let mut keys: Vec<&String> = params.keys().collect();
        keys.sort_by_key(|k| {
            ORDER
                .iter()
                .position(|&o| o == k.as_str())
                .unwrap_or(ORDER.len())
        });
        let mut req = Request {
            action: parsed,
            ..Request::default()
        };
        for key in keys {
            if let Some(value) = params.get(key)
                && !value.is_empty()
            {
                req.params.push((key.clone(), value.clone()));
            }
        }
        if host.is_open() && !host.in_docs_vault() {
            req.vault = file_name_of(&host.root_path()).to_owned();
        }
        if with_key {
            req.key = self.automation_key(host);
        }
        build_uri(&req)
    }

    /// Builds a `brulion://open?page=…` URI for a page, optional heading or block id.
    pub fn page_automation_link(
        &self,
        host: &dyn AutomationHost,
        path: &str,
        heading: &str,
        block_id: &str,
    ) -> String {
        if !host.is_open() || path.is_empty() {
            return String::new();
        }
        let normalized = paths::normalize(path);
        let stripped = paths::strip_markdown_extension(&normalized);
        let mut req = Request {
            action: Action::Open,
            ..Request::default()
        };
        req.params.push(("page".to_owned(), stripped.to_owned()));
        if !block_id.is_empty() {
            req.params.push(("block".to_owned(), block_id.to_owned()));
        } else if !heading.is_empty() {
            req.params.push(("heading".to_owned(), heading.to_owned()));
        }
        if !host.in_docs_vault() {
            req.vault = file_name_of(&host.root_path()).to_owned();
        }
        build_uri(&req)
    }

    /// Builds a `brulion://chat` prompt link (no notebook named).
    pub fn chat_prompt_link(&self, prompt: &str, partner: &str, page: &str) -> String {
        chat_link_uri(prompt, partner, page)
    }

    /// Handles an incoming `brulion://` or `web+brulion://` URI.
    pub fn receive_uri(&mut self, host: &mut dyn AutomationHost, uri: &str, origin: &str) {
        let parsed = parse_uri(uri);
        let Some(request) = parsed.request else {
            if parsed.error != UriError::NotBrulion {
                let err = automation_error_text(uri_error_code(parsed.error), &parsed.detail);
                let msg = tr!(
                    "brulion::shell::AppController",
                    "This Brulion link cannot be used: %1",
                    err
                );
                self.toast(msg, "warning");
            }
            return;
        };
        if policy_from_name(self.policy(host)) == LinkPolicy::Off {
            self.toast(automation_error_text("links_off", ""), "warning");
            return;
        }
        let status = host.app_status();
        if status == AppStatus::Boot || status == AppStatus::Loading {
            self.queue_waiting(uri, origin);
            return;
        }
        if status != AppStatus::Ready || !host.is_open() {
            self.queue_waiting(uri, origin);
            let msg = tr!(
                "brulion::shell::AppController",
                "Open or create a notebook first: the Brulion link runs once one is open."
            );
            self.toast(msg, "warning");
            return;
        }
        let mut root = if host.in_docs_vault() {
            host.last_user_vault()
        } else {
            host.root_path()
        };
        if !request.vault.is_empty() {
            let known = self.known_notebooks_from_host(host);
            let matched = match_notebook(&request.vault, &known);
            let Some(index) = matched.index else {
                self.toast(
                    automation_error_text(&matched.error, &request.vault),
                    "warning",
                );
                return;
            };
            root.clone_from(&known[index].root);
        }
        if root.is_empty() {
            let msg = tr!(
                "brulion::shell::AppController",
                "Brulion links write into your own notebook. Open or create one first."
            );
            self.toast(msg, "warning");
            return;
        }
        let current_root = host.root_path();
        if host.in_docs_vault()
            || host.vault_id_for_path(&root) != host.vault_id_for_path(&current_root)
        {
            self.queue_waiting(uri, origin);
            if !host.open_recent_vault(&root) {
                self.waiting_uris.retain(|(u, _)| u != uri);
            }
            return;
        }
        self.handle_automation(host, &request, origin);
    }

    /// Replays URIs queued while the notebook was opening.
    pub fn apply_pending_uris(&mut self, host: &mut dyn AutomationHost) {
        if host.app_status() != AppStatus::Ready {
            return;
        }
        let queued = std::mem::take(&mut self.waiting_uris);
        for (uri, origin) in queued {
            self.receive_uri(host, &uri, &origin);
        }
    }

    /// Handles the `"Open"` button on a toast emitted after a background write.
    pub fn on_toast_action(&mut self, host: &dyn AutomationHost, toast_id: i32) {
        if let Some(route) = self.automation_toasts.remove(&toast_id)
            && !route.is_empty()
            && host.app_status() == AppStatus::Ready
        {
            self.events.push(AutomationEvent::Navigate(route));
        }
    }

    /// Details of the automation awaiting user confirmation (`None` when none waits).
    pub fn pending_automation(&self, host: &dyn AutomationHost) -> Option<PendingAutomationInfo> {
        let pending = self.pending.as_ref()?;
        let plan = &pending.plan;
        let notebook = file_name_of(&host.root_path()).to_owned();
        let target = if plan.journal || plan.path.is_empty() {
            String::new()
        } else {
            paths::page_title(&plan.path).to_owned()
        };
        let today_date = host.now().date();
        Some(PendingAutomationInfo {
            action: action_name(plan.action).to_owned(),
            access: access_name(plan.access).to_owned(),
            kind: plan.kind.clone(),
            notebook,
            target,
            path: plan.path.clone(),
            heading: plan.insert.heading.trim().to_owned(),
            block_id: plan.insert.block_id.trim().to_owned(),
            place: if plan.insert.place == Place::Start {
                "start".to_owned()
            } else {
                "end".to_owned()
            },
            block: if plan.new_page {
                plan.initial_text.clone()
            } else {
                plan.insert.block.clone()
            },
            journal: plan.journal,
            day: plan.day.map(iso_date).unwrap_or_default(),
            today: plan.day == Some(today_date),
            new_page: plan.new_page,
            exists: plan.exists,
            extension: plan.extension.clone(),
            command: plan.command.clone(),
            when: plan.reminder.map(|r| r.to_string()).unwrap_or_default(),
            source: pending.request.source.clone(),
            origin: pending.origin.clone(),
        })
    }

    /// Carries out the pending confirmed automation (re-planned against current notebook state).
    pub fn confirm_automation(&mut self, host: &mut dyn AutomationHost) -> ConfirmResult {
        let Some(pending) = self.pending.take() else {
            return ConfirmResult {
                ok: false,
                error: tr!("brulion::shell::AppController", "Nothing to write."),
                path: String::new(),
            };
        };
        self.events.push(AutomationEvent::PendingAutomationChanged);
        if host.app_status() != AppStatus::Ready || !host.is_open() {
            return ConfirmResult {
                ok: false,
                error: tr!(
                    "brulion::shell::AppController",
                    "Open or create a notebook first."
                ),
                path: String::new(),
            };
        }
        host.finish_indexing();
        let context = Context {
            now: host.now(),
            locale: ui_locale_or(&host.language()),
        };
        let Some(plan) = host.plan_request(&pending.request, &context) else {
            return ConfirmResult {
                ok: false,
                error: tr!(
                    "brulion::shell::AppController",
                    "Open or create a notebook first."
                ),
                path: String::new(),
            };
        };
        if !plan.ok() {
            let message = automation_error_text(&plan.error, &plan.detail);
            self.toast(message.clone(), "warning");
            return ConfirmResult {
                ok: false,
                error: message,
                path: String::new(),
            };
        }
        let outcome = self.carry_out_automation(host, &pending.request, &plan);
        ConfirmResult {
            ok: outcome.ok,
            error: if outcome.ok {
                String::new()
            } else {
                automation_error_text(&outcome.error, &outcome.message)
            },
            path: outcome.path,
        }
    }

    /// Cancels a pending confirmation dialog without writing anything.
    pub fn dismiss_automation(&mut self) {
        if self.pending.take().is_some() {
            self.events.push(AutomationEvent::PendingAutomationChanged);
        }
    }

    /// Computes and emits the Android background automation target payload (no-op when viewing
    /// the documentation notebook).
    pub fn publish_automation_target(&mut self, host: &dyn AutomationHost) {
        if host.in_docs_vault() {
            return;
        }
        let target = if host.is_open() && host.app_status() == AppStatus::Ready {
            let root = host.root_path();
            let mut obj = Object::new();
            obj.insert("root", Value::from(root.as_str()));
            obj.insert("stateDir", Value::from(host.device_state_path(&root)));
            obj.insert("name", Value::from(file_name_of(&root)));
            obj.insert("policy", Value::from(self.policy(host)));
            obj.insert("language", Value::from(host.language()));
            obj.insert(
                "followOutsideLinks",
                Value::from(host.follows_outside_links()),
            );
            Some(obj)
        } else {
            None
        };
        self.events
            .push(AutomationEvent::PublishAutomationTarget(target));
    }

    /// Number of URIs waiting for a notebook to finish opening.
    pub fn waiting_count(&self) -> usize {
        self.waiting_uris.len()
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<AutomationEvent> {
        std::mem::take(&mut self.events)
    }

    fn queue_waiting(&mut self, uri: &str, origin: &str) {
        if self.waiting_uris.len() < MAX_WAITING_URIS {
            self.waiting_uris.push((uri.to_owned(), origin.to_owned()));
        }
    }

    fn known_notebooks_from_host(&self, host: &dyn AutomationHost) -> Vec<KnownNotebook> {
        let mut out: Vec<KnownNotebook> = Vec::new();
        let mut add = |root: &str, name: &str| {
            if root.is_empty() || host.is_docs_path(root) {
                return;
            }
            let id = host.vault_id_for_path(root);
            if out.iter().any(|k| host.vault_id_for_path(&k.root) == id) {
                return;
            }
            let resolved_name = if name.is_empty() {
                file_name_of(root).to_owned()
            } else {
                name.to_owned()
            };
            out.push(KnownNotebook {
                root: root.to_owned(),
                name: resolved_name,
            });
        };
        if !host.in_docs_vault() {
            add(&host.root_path(), "");
        }
        for item in host.recent_vaults() {
            add(&item.root, &item.name);
        }
        out
    }

    fn handle_automation(
        &mut self,
        host: &mut dyn AutomationHost,
        request: &Request,
        origin: &str,
    ) {
        host.finish_indexing();
        let context = Context {
            now: host.now(),
            locale: ui_locale_or(&host.language()),
        };
        let Some(plan) = host.plan_request(request, &context) else {
            return;
        };
        let stored_key = KeyStore::new(KeyStore::file_in(&host.data_dir())).key(&host.vault_id());
        let key = key_state(&request.key, &stored_key);
        let verdict = decide(plan.access, policy_from_name(self.policy(host)), key, true);
        if verdict.decision == Decision::Refuse {
            self.toast(automation_error_text(&verdict.error, ""), "warning");
            return;
        }
        let keyed = key == KeyState::Valid;
        if !plan.ok() {
            self.toast(automation_error_text(&plan.error, &plan.detail), "warning");
            if plan.error == "exists" && !plan.route.is_empty() {
                self.events.push(AutomationEvent::ShowWindow);
                self.events
                    .push(AutomationEvent::Navigate(plan.route.clone()));
            }
            if keyed {
                let mut failed = failure(&plan.error, &plan.detail, plan.action);
                failed.id.clone_from(&request.id);
                self.call_back(host, request, &failed);
            }
            return;
        }
        if verdict.decision == Decision::Confirm {
            self.pending = Some(PendingAutomation {
                request: request.clone(),
                plan,
                origin: origin.to_owned(),
            });
            self.events.push(AutomationEvent::PendingAutomationChanged);
            self.events.push(AutomationEvent::ShowWindow);
            self.events
                .push(AutomationEvent::UiActionRequested("automation".to_owned()));
            return;
        }
        let outcome = self.carry_out_automation(host, request, &plan);
        if keyed {
            self.call_back(host, request, &outcome);
        }
    }

    fn carry_out_automation(
        &mut self,
        host: &mut dyn AutomationHost,
        request: &Request,
        plan: &Plan,
    ) -> Outcome {
        if plan.access == Access::Open {
            let mut route = plan.route.clone();
            let view = route.value("view").to_qstring();
            if view == "chat" && route.contains_key("partner") {
                let wanted = route
                    .remove("partner")
                    .map(|v| v.to_qstring())
                    .unwrap_or_default();
                let matched_id = host.chat_partners().into_iter().find_map(|p| {
                    if eq_ignoring_case(&p.id, &wanted) || eq_ignoring_case(&p.label, &wanted) {
                        Some(p.id)
                    } else {
                        None
                    }
                });
                if let Some(id) = matched_id {
                    route.insert("partner", Value::from(id));
                } else {
                    route.insert("partnerMissing", Value::from(wanted));
                }
            }
            if view == "chat" && !route.contains_key("partner") {
                let default_partner = host.default_chat_partner();
                if !default_partner.is_empty() {
                    route.insert("partner", Value::from(default_partner));
                }
            }
            if view == "capture" {
                self.events.push(AutomationEvent::QuickCapture);
            } else {
                self.events.push(AutomationEvent::ShowWindow);
                let resolved = host.resolve_route(route);
                self.events.push(AutomationEvent::Navigate(resolved));
            }
            return host
                .execute_plan(plan, &request.id)
                .unwrap_or_else(|| Outcome {
                    ok: true,
                    action: action_name(plan.action).to_owned(),
                    id: request.id.clone(),
                    path: plan.path.clone(),
                    route: plan.route.clone(),
                    ..Outcome::default()
                });
        }
        if plan.access == Access::Run {
            let mut out = Outcome {
                action: action_name(plan.action).to_owned(),
                id: request.id.clone(),
                ..Outcome::default()
            };
            if !host.has_approved_command(&plan.extension, &plan.command) {
                out.error = "not_approved".to_owned();
                out.message = format!("{}/{}", plan.extension, plan.command);
                self.toast(automation_error_text(&out.error, &out.message), "warning");
                return out;
            }
            self.events.push(AutomationEvent::ShowWindow);
            host.run_extension_command(&plan.extension, &plan.command, &plan.page, &plan.args);
            out.ok = true;
            out.path.clone_from(&plan.page);
            return out;
        }
        let outcome = host
            .execute_plan(plan, &request.id)
            .unwrap_or_else(|| failure("failed", &plan.path, plan.action));
        if !outcome.ok {
            self.toast(
                automation_error_text(&outcome.error, &outcome.message),
                "warning",
            );
            return outcome;
        }
        let today = plan.journal && plan.day == Some(host.now().date());
        let day = plan.day.map(iso_date).unwrap_or_default();
        let page = paths::page_title(&plan.path);
        let reminder = plan.kind == "reminder" || plan.kind == "alarm";
        let task = plan.kind == "task" || plan.kind == "due";
        let text = if plan.new_page {
            tr!("brulion::shell::AppController", "New page “%1”", page)
        } else if today {
            if reminder {
                tr!(
                    "brulion::shell::AppController",
                    "Reminder added to today's journal"
                )
            } else if task {
                tr!(
                    "brulion::shell::AppController",
                    "Task added to today's journal"
                )
            } else {
                tr!("brulion::shell::AppController", "Added to today's journal")
            }
        } else if plan.journal {
            if reminder {
                tr!(
                    "brulion::shell::AppController",
                    "Reminder added to the journal of %1",
                    day
                )
            } else if task {
                tr!(
                    "brulion::shell::AppController",
                    "Task added to the journal of %1",
                    day
                )
            } else {
                tr!(
                    "brulion::shell::AppController",
                    "Added to the journal of %1",
                    day
                )
            }
        } else if reminder {
            tr!(
                "brulion::shell::AppController",
                "Reminder added to “%1”",
                page
            )
        } else if task {
            tr!("brulion::shell::AppController", "Task added to “%1”", page)
        } else {
            tr!("brulion::shell::AppController", "Added to “%1”", page)
        };
        let route = if outcome.route.is_empty() {
            plan.route.clone()
        } else {
            outcome.route.clone()
        };
        if plan.open {
            self.events.push(AutomationEvent::ShowWindow);
            let resolved = host.resolve_route(route);
            self.events.push(AutomationEvent::Navigate(resolved));
            self.toast(text, "success");
        } else {
            let id = self.next_toast_id;
            self.next_toast_id += 1;
            self.automation_toasts.insert(id, route);
            self.events.push(AutomationEvent::ToastWithAction {
                id,
                text,
                kind: "success".to_owned(),
                action_label: tr!("brulion::shell::AppController", "Open"),
            });
        }
        outcome
    }

    fn call_back(&self, host: &mut dyn AutomationHost, request: &Request, outcome: &Outcome) {
        let base = if outcome.ok {
            &request.x_success
        } else {
            &request.x_error
        };
        if base.is_empty() {
            return;
        }
        let url = Url::new(&with_query(base, &outcome.callback_params()));
        if callback_allowed(&url) {
            host.open_external_url(&url);
        }
    }

    fn toast(&mut self, text: String, kind: &str) {
        self.events.push(AutomationEvent::Toast {
            text,
            kind: kind.to_owned(),
        });
    }
}

/// Translated error text for any automation error code (`AppController::automationErrorText`).
pub fn automation_error_text(error: &str, detail: &str) -> String {
    let d = left(detail, 120);
    match error {
        "too_long" => tr!("brulion::shell::AppController", "the link is too long"),
        "no_action" | "unknown_action" => tr!(
            "brulion::shell::AppController",
            "Brulion does not know what it asks for (%1)",
            d
        ),
        "bad_encoding" => tr!(
            "brulion::shell::AppController",
            "it is not encoded correctly"
        ),
        "duplicate" => tr!("brulion::shell::AppController", "it gives “%1” twice", d),
        "unknown_parameter" => tr!(
            "brulion::shell::AppController",
            "The Brulion link has a part Brulion does not know: %1",
            d
        ),
        "missing_parameter" => tr!(
            "brulion::shell::AppController",
            "The Brulion link misses “%1”.",
            d
        ),
        "missing_text" => tr!(
            "brulion::shell::AppController",
            "The Brulion link has no text to write."
        ),
        "missing_title" => tr!(
            "brulion::shell::AppController",
            "The Brulion link gives no title for the new page."
        ),
        "page_not_found" => tr!(
            "brulion::shell::AppController",
            "No page “%1” in this notebook.",
            d
        ),
        "not_a_page" => tr!("brulion::shell::AppController", "“%1” is not a page.", d),
        "heading_not_found" => tr!(
            "brulion::shell::AppController",
            "The page has no such heading."
        ),
        "block_not_found" => tr!(
            "brulion::shell::AppController",
            "The page has no such block."
        ),
        "exists" => tr!(
            "brulion::shell::AppController",
            "A page with this name already exists: %1",
            paths::page_title(d)
        ),
        "template_not_found" => tr!("brulion::shell::AppController", "No template “%1”.", d),
        "date_not_understood" => tr!(
            "brulion::shell::AppController",
            "Brulion does not understand the date in the link (%1).",
            d
        ),
        "recurrence_not_understood" => tr!(
            "brulion::shell::AppController",
            "Brulion does not understand the repetition “%1”.",
            d
        ),
        "bad_priority" => tr!("brulion::shell::AppController", "Unknown priority “%1”.", d),
        "bad_args" => tr!(
            "brulion::shell::AppController",
            "The command's arguments in the link are not a JSON object."
        ),
        "unknown_view" => tr!(
            "brulion::shell::AppController",
            "Brulion has no view “%1”.",
            d
        ),
        "not_utf8" => tr!(
            "brulion::shell::AppController",
            "The page is not UTF-8 text: Brulion does not change it."
        ),
        "conflict" => tr!(
            "brulion::shell::AppController",
            "The page kept changing: nothing was written."
        ),
        "links_off" => tr!(
            "brulion::shell::AppController",
            "Brulion links are turned off on this device (Settings → Automation)."
        ),
        "key_required" => tr!(
            "brulion::shell::AppController",
            "Writing through Brulion links needs the notebook's automation key (Settings → Automation)."
        ),
        "wrong_key" => tr!(
            "brulion::shell::AppController",
            "The Brulion link's automation key is not this notebook's: nothing was done."
        ),
        "unknown_notebook" => tr!(
            "brulion::shell::AppController",
            "No notebook “%1” on this device.",
            d
        ),
        "ambiguous_notebook" => tr!(
            "brulion::shell::AppController",
            "Several notebooks are called “%1”: the link should name its folder.",
            d
        ),
        "not_approved" => tr!(
            "brulion::shell::AppController",
            "The extension's command %1 is not available: the extension is not approved on this device, or has no such command.",
            d
        ),
        _ => tr!(
            "brulion::shell::AppController",
            "Could not write: %1",
            if d.is_empty() { error } else { d }
        ),
    }
}
