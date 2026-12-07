//! `agentshare.{h,cpp}`: sharing local ACP agents with other devices (`AgentShare`).
//!
//! Manages the `brulion-cli acp serve` process configuration (`serve_arguments`), LAN address
//! selection (`lan_address`), Tailscale peer discovery (`tailnet_computers`), notebook config
//! offers (`offers_from`), app grants (`AppGrant` / `OwnHost`), and pairing/revoke/grant/clients
//! CLI commands.

use std::cell::RefCell;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_acp::{
    HostOffer, HostProject, OWN_APP_TOKEN_VARIABLE, RemoteAgent, Scope, Scopes, host_offers,
    host_projects_json, is_project_id, normalize_remote_base, same_host, scope_names, scopes_from,
    with_host_offer, without_host_offer,
};
use brulion_host::{Clock, Command, Spawner};
use brulion_qt::{HostAddress, Protocol, clean_path, date_time_from_iso, eq_ignoring_case};
use brulion_qtjson::{JsonFormat, Object, Value, parse as parse_json, to_json};
use brulion_qurl::Url;
use brulion_tailscale::{Status as TailscaleStatus, is_tailnet_address, is_tailnet_host};
use brulion_tr::tr;
use jiff::tz::TimeZone;

use crate::types::{
    AgentConfig, AgentsSource, format_hm, random_hex_token, set_scope_flag, utc_ms_to_civil,
};

/// Default port `brulion-cli acp serve` listens on (`AgentShare::DefaultPort`).
pub const DEFAULT_PORT: u16 = 8790;
/// Environment variable carrying the app's remote-control socket path.
pub const SOCKET_VARIABLE: &str = "BRULION_APP_SOCKET";
/// Environment variable carrying the app's remote-control share grant token.
pub const TOKEN_VARIABLE: &str = "BRULION_APP_SHARE_TOKEN";
/// Debounce interval before applying changed share settings (`m_applyTimer`).
pub const APPLY_DEBOUNCE_MS: u64 = 300;

/// State of the supervised `brulion-cli acp serve` process (`ServerProcess::State`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServerState {
    #[default]
    Stopped,
    Starting,
    Running,
    Waiting,
    Failed,
}

impl ServerState {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            ServerState::Starting | ServerState::Running | ServerState::Waiting
        )
    }
}

/// Process launch specification handed to [`AgentShareHost::start_server`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerLaunch {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, Option<String>)>,
}

/// Parameters for building `brulion-cli acp serve` arguments (`AgentShare::Launch`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub root: String,
    pub agents_file: String,
    pub projects_file: String,
    pub address: String,
    pub tailscale: bool,
    pub trust: bool,
    pub lan: String,
    pub port: u16,
}

impl Default for Launch {
    fn default() -> Self {
        Self {
            root: String::new(),
            agents_file: String::new(),
            projects_file: String::new(),
            address: String::new(),
            tailscale: false,
            trust: true,
            lan: String::new(),
            port: DEFAULT_PORT,
        }
    }
}

/// Grant issued by the app's remote-control server for one `acp serve` process (`AgentShare::AppGrant`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppGrant {
    pub socket: String,
    pub token: String,
}

/// This app's own local server address and token (`AgentShare::OwnHost`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnHost {
    pub url: String,
    pub token: String,
}

/// Another computer in the user's tailnet (`AgentShare::TailnetComputer`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TailnetComputer {
    pub url: String,
    pub name: String,
}

/// One offered agent row (`AgentShare::offersFrom`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostOfferRow {
    pub url: String,
    pub host: String,
    pub agent: String,
    pub name: String,
}

/// One paired device returned by `acp clients` (`AgentShare::pairedDevices`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub last_used: String,
    pub scopes: Vec<String>,
}

/// Events emitted by [`AgentShare`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentShareEvent {
    Changed,
    DevicesChanged,
    PairingChanged,
    OffersChanged,
    Message { text: String, kind: String },
}

pub type GrantFn = Rc<dyn Fn() -> AppGrant>;
pub type RevokeFn = Rc<dyn Fn(&str)>;
pub type TailscaleCallback = Box<dyn FnOnce(Option<TailscaleStatus>, String)>;

/// Host interface required by [`AgentShare`] (server supervision, Tailscale local API, network
/// interfaces, app data folder, Code mode projects, and vault config read/write).
pub trait AgentShareHost {
    fn start_server(&self, launch: ServerLaunch);
    fn stop_server(&self);
    fn server_state(&self) -> ServerState;
    fn server_error(&self) -> String;
    fn tailscale_status(&self, done: TailscaleCallback);
    fn lan_addresses(&self) -> Vec<HostAddress>;
    fn device_name(&self) -> String;
    fn app_data_dir(&self) -> String;
    fn code_projects(&self) -> Vec<HostProject>;
    fn vault_root(&self) -> Option<String>;
    fn read_vault_config(&self) -> Option<String>;
    fn write_vault_config(&self, text: &str) -> Result<(), String>;
}

fn local_agents(agents: &[AgentConfig]) -> Vec<AgentConfig> {
    agents
        .iter()
        .filter(|a| !a.is_remote() && !a.command.trim().is_empty())
        .cloned()
        .collect()
}

fn is_link_local_v4(a: &HostAddress) -> bool {
    a.is_in_subnet(&HostAddress::parse("169.254.0.0"), 16)
}

fn is_private_ipv4(a: &HostAddress) -> bool {
    a.is_in_subnet(&HostAddress::parse("10.0.0.0"), 8)
        || a.is_in_subnet(&HostAddress::parse("172.16.0.0"), 12)
        || a.is_in_subnet(&HostAddress::parse("192.168.0.0"), 16)
}

/// Builds the CLI arguments for `brulion-cli acp serve` (`AgentShare::serveArguments`).
pub fn serve_arguments(l: &Launch) -> Result<Vec<String>, String> {
    let mut args = vec![
        "--vault".to_owned(),
        l.root.clone(),
        "--compact".to_owned(),
        "acp".to_owned(),
        "serve".to_owned(),
        "--agents".to_owned(),
        l.agents_file.clone(),
        "--stop-on-eof".to_owned(),
    ];
    if !l.projects_file.is_empty() {
        args.push("--projects".to_owned());
        args.push(l.projects_file.clone());
    }
    let port = l.port.to_string();
    let typed = l.address.trim();
    if typed.is_empty() {
        if l.tailscale {
            args.extend(["--tailscale".to_owned(), "--port".to_owned(), port]);
            if !l.trust {
                args.push("--no-tailnet-trust".to_owned());
            }
            return Ok(args);
        }
        if l.lan.is_empty() {
            return Err(tr!(
                "brulion::shell::AgentShare",
                "this computer has no address in a network: connect it, or type its address"
            ));
        }
        args.extend([
            "--listen".to_owned(),
            l.lan.clone(),
            "--port".to_owned(),
            port.clone(),
            "--public-url".to_owned(),
            format!("http://{}:{port}", l.lan),
            "--allow-http".to_owned(),
        ]);
        return Ok(args);
    }

    let with_scheme = if typed.contains("://") {
        typed.to_owned()
    } else {
        format!("http://{typed}")
    };
    let url = normalize_remote_base(&with_scheme);
    let url_str = url.to_display_string();
    if !url.is_valid() || url_str.is_empty() {
        return Err(tr!(
            "brulion::shell::AgentShare",
            "“%1” is no address: type it as http://192.168.1.10:8790 or https://agents.example.com",
            typed
        ));
    }
    let https = url.scheme() == "https";
    let host = url.host();
    let ip = HostAddress::parse(&host);
    let given = if url.port() >= 0 {
        url.port().to_string()
    } else if https {
        "443".to_owned()
    } else {
        port.clone()
    };

    if is_tailnet_host(&host) {
        if https {
            args.extend(["--tailscale-serve".to_owned(), "--port".to_owned(), port]);
        } else {
            args.extend(["--tailscale".to_owned(), "--port".to_owned(), given]);
        }
        args.extend(["--public-url".to_owned(), url_str]);
        if !l.trust {
            args.push("--no-tailnet-trust".to_owned());
        }
        return Ok(args);
    }
    if https {
        args.extend([
            "--listen".to_owned(),
            "127.0.0.1".to_owned(),
            "--port".to_owned(),
            port,
            "--public-url".to_owned(),
            url_str,
        ]);
        return Ok(args);
    }
    if !ip.is_null() {
        args.extend([
            "--listen".to_owned(),
            ip.to_string(),
            "--port".to_owned(),
            given,
            "--public-url".to_owned(),
            url_str,
        ]);
        if !ip.is_loopback() {
            args.push("--allow-http".to_owned());
        }
        return Ok(args);
    }
    Err(tr!(
        "brulion::shell::AgentShare",
        "type this computer's address in your network (http://192.168.1.10:8790), its tailnet name, or an https:// address"
    ))
}

/// Picks the best LAN IPv4 address from interface addresses (`AgentShare::lanAddress`).
///
/// Prefers RFC 1918 private IPv4 addresses, skipping IPv6, loopback, link-local (`169.254.0.0/16`),
/// and Tailscale CGNAT (`100.64.0.0/10`). Falls back to the first public IPv4 address.
pub fn lan_address(addresses: &[HostAddress]) -> String {
    let mut other = String::new();
    for a in addresses {
        if a.protocol() != Protocol::IPv4
            || a.is_loopback()
            || is_link_local_v4(a)
            || is_tailnet_address(a)
        {
            continue;
        }
        if is_private_ipv4(a) {
            return a.to_string();
        }
        if other.is_empty() {
            other = a.to_string();
        }
    }
    other
}

/// Lists online non-mobile computers belonging to the same user in `status` (`AgentShare::tailnetComputers`).
pub fn tailnet_computers(status: &TailscaleStatus, port: u16) -> Vec<TailnetComputer> {
    let mut out = Vec::new();
    for p in &status.peers {
        if p.user_id != status.user_id || !p.online || p.os == "android" || p.os == "ios" {
            continue;
        }
        let name = if p.host_name.is_empty() {
            p.dns_name.split('.').next().unwrap_or("").to_owned()
        } else {
            p.host_name.clone()
        };
        out.push(TailnetComputer {
            url: format!("http://{}:{port}", p.dns_name),
            name,
        });
    }
    out
}

/// Extracts offered agents from a notebook config JSON, excluding this computer and already-added
/// remote agents (`AgentShare::offersFrom`).
pub fn offers_from(
    config: &Object,
    own_url: &str,
    own_host: &str,
    added: &[(String, String)],
) -> Vec<HostOfferRow> {
    let mut out = Vec::new();
    for o in host_offers(config) {
        if (!own_url.is_empty() && same_host(&o.url, own_url))
            || (!own_host.is_empty() && eq_ignoring_case(&o.host, own_host))
        {
            continue;
        }
        for a in o.agents {
            let here = added
                .iter()
                .any(|(u, id)| same_host(u, &o.url) && *id == a.id);
            if here {
                continue;
            }
            out.push(HostOfferRow {
                url: o.url.clone(),
                host: o.host.clone(),
                agent: a.id,
                name: a.name,
            });
        }
    }
    out
}

struct State {
    host: Rc<dyn AgentShareHost>,
    agents: Rc<dyn AgentsSource>,
    spawner: Rc<dyn Spawner>,
    clock: Arc<dyn Clock>,
    zone: TimeZone,
    command: Vec<String>,
    port: u16,
    on: bool,
    address: String,
    trust: bool,
    root: String,
    shareable: bool,
    waiting: String,
    launch_error: String,
    launch_key: String,
    url: String,
    tailnet: bool,
    owner: String,
    automatic: String,
    devices: i32,
    paired: Vec<PairedDevice>,
    pairing: bool,
    pair_code: String,
    pair_link: String,
    pair_expires: String,
    offers: Vec<HostOfferRow>,
    offered_url: String,
    offered_root: String,
    detecting: i32,
    apply_at_ms: Option<u64>,
    grant: Option<GrantFn>,
    revoke: Option<RevokeFn>,
    app_token: String,
    own_token: String,
    last_launch: Option<ServerLaunch>,
    cli_inbox: Arc<std::sync::Mutex<Vec<CliOutcome>>>,
    events: Vec<AgentShareEvent>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("on", &self.on)
            .field("url", &self.url)
            .field("devices", &self.devices)
            .finish_non_exhaustive()
    }
}

impl State {
    fn available(&self) -> bool {
        self.agents.available() && !self.command.is_empty()
    }

    fn state_str(&self) -> &'static str {
        if !self.on {
            return "off";
        }
        if !self.waiting.is_empty() {
            return match self.waiting.as_str() {
                "notebook" => "notebook",
                "agents" => "agents",
                _ => "off",
            };
        }
        if !self.launch_error.is_empty() {
            return "failed";
        }
        match self.host.server_state() {
            ServerState::Stopped | ServerState::Starting => "starting",
            ServerState::Running => "running",
            ServerState::Waiting => "waiting",
            ServerState::Failed => "failed",
        }
    }

    fn unencrypted(&self) -> bool {
        let url = Url::new(&self.url);
        let host = url.host();
        url.scheme() == "http"
            && !is_tailnet_host(&host)
            && !HostAddress::parse(&host).is_loopback()
    }

    fn revoke_app_grant(&mut self) {
        let token = std::mem::take(&mut self.app_token);
        if !token.is_empty()
            && let Some(revoke) = self.revoke.clone()
        {
            revoke(&token);
        }
    }

    fn build_launch_env(&mut self) -> Vec<(String, Option<String>)> {
        self.revoke_app_grant();
        let mut env = vec![
            (SOCKET_VARIABLE.to_owned(), None),
            (TOKEN_VARIABLE.to_owned(), None),
        ];
        self.own_token = random_hex_token();
        env.push((
            OWN_APP_TOKEN_VARIABLE.to_owned(),
            Some(self.own_token.clone()),
        ));
        if let Some(grant) = self.grant.clone() {
            let g = grant();
            if g.token.is_empty() || g.socket.is_empty() {
                if !g.token.is_empty()
                    && let Some(revoke) = self.revoke.clone()
                {
                    revoke(&g.token);
                }
            } else {
                self.app_token = g.token.clone();
                env.push((SOCKET_VARIABLE.to_owned(), Some(g.socket)));
                env.push((TOKEN_VARIABLE.to_owned(), Some(g.token)));
            }
        }
        env
    }

    fn write_agents_file(&self) -> Result<String, String> {
        let dir = format!("{}/agent-share", self.host.app_data_dir());
        if std::fs::create_dir_all(&dir).is_err() {
            return Err(tr!(
                "brulion::shell::AgentShare",
                "Cannot write the agents' list (%1)",
                dir
            ));
        }
        let mut list = Vec::new();
        for a in local_agents(&self.agents.agents()) {
            let mut o = Object::new();
            o.insert("id", a.id.as_str());
            o.insert("name", a.name.as_str());
            o.insert("command", a.command.as_str());
            list.push(Value::Object(o));
        }
        let path = format!("{dir}/agents.json");
        let text = to_json(&Value::Array(list), JsonFormat::Indented);
        std::fs::write(&path, text.as_bytes()).map_err(|e| {
            tr!(
                "brulion::shell::AgentShare",
                "Cannot write the agents' list: %1",
                e
            )
        })?;
        Ok(path)
    }

    fn write_projects_file(&self) -> Result<String, String> {
        let dir = format!("{}/agent-share", self.host.app_data_dir());
        if std::fs::create_dir_all(&dir).is_err() {
            return Err(tr!(
                "brulion::shell::AgentShare",
                "Cannot write the projects' list (%1)",
                dir
            ));
        }
        let projects: Vec<HostProject> = self
            .host
            .code_projects()
            .into_iter()
            .filter(|p| is_project_id(&p.id) && Path::new(&p.path).is_absolute())
            .map(|mut p| {
                p.path = clean_path(&p.path);
                p
            })
            .collect();
        let path = format!("{dir}/projects.json");
        let bytes = host_projects_json(&projects);
        std::fs::write(&path, bytes).map_err(|e| {
            tr!(
                "brulion::shell::AgentShare",
                "Cannot write the projects' list: %1",
                e
            )
        })?;
        Ok(path)
    }

    fn read_offers(&mut self) {
        let raw = self
            .host
            .read_vault_config()
            .and_then(|text| parse_json(text.as_bytes()).ok())
            .map(|v| v.to_object())
            .unwrap_or_default();
        let added: Vec<(String, String)> = self
            .agents
            .agents()
            .into_iter()
            .filter(|a| a.is_remote())
            .map(|a| (a.remote_url, a.remote_id))
            .collect();
        let offers = offers_from(&raw, &self.url, &self.host.device_name(), &added);
        if offers == self.offers {
            return;
        }
        self.offers = offers;
        self.events.push(AgentShareEvent::OffersChanged);
    }

    fn write_offer(&mut self) {
        let Some(vroot) = self.host.vault_root() else {
            return;
        };
        if clean_path(&vroot) != self.root {
            return;
        }
        let raw = match self.host.read_vault_config() {
            Some(text) => match parse_json(text.as_bytes()) {
                Ok(Value::Object(o)) => o,
                _ => return,
            },
            None => Object::new(),
        };
        let offer = HostOffer {
            url: normalize_remote_base(&self.url).to_display_string(),
            host: self.host.device_name(),
            agents: local_agents(&self.agents.agents())
                .into_iter()
                .map(|a| RemoteAgent {
                    id: a.id,
                    name: a.name,
                    command: String::new(),
                })
                .collect(),
        };
        self.offered_url = offer.url.clone();
        self.offered_root = self.root.clone();
        if host_offers(&raw).iter().any(|o| *o == offer) {
            return;
        }
        let next = with_host_offer(&raw, &offer);
        let text = to_json(&Value::Object(next), JsonFormat::Indented);
        let _ = self.host.write_vault_config(&text);
    }

    fn remove_offer(&mut self) {
        let Some(vroot) = self.host.vault_root() else {
            return;
        };
        if !self.offered_root.is_empty() && clean_path(&vroot) != self.offered_root {
            return;
        }
        let Some(text) = self.host.read_vault_config() else {
            return;
        };
        let Ok(Value::Object(raw)) = parse_json(text.as_bytes()) else {
            return;
        };
        let own = self.host.device_name();
        let mut next = raw.clone();
        for o in host_offers(&raw) {
            if (!self.offered_url.is_empty() && same_host(&o.url, &self.offered_url))
                || eq_ignoring_case(&o.host, &own)
            {
                next = without_host_offer(&next, &o.url);
            }
        }
        self.offered_url.clear();
        self.offered_root.clear();
        if next == raw {
            return;
        }
        let serialized = to_json(&Value::Object(next), JsonFormat::Indented);
        let _ = self.host.write_vault_config(&serialized);
    }

    fn finish_launch(&mut self, l: &Launch) {
        let mut args = match serve_arguments(l) {
            Ok(args) => args,
            Err(error) => {
                self.launch_error = error;
                self.host.stop_server();
                self.events.push(AgentShareEvent::Changed);
                return;
            }
        };
        let agents = local_agents(&self.agents.agents());
        if !agents.iter().any(|a| a.tools) {
            args.push("--no-tools".to_owned());
        }
        let mut full_args = self.command[1..].to_vec();
        full_args.extend(args);
        let env = self.build_launch_env();
        let spec = ServerLaunch {
            program: self.command[0].clone(),
            args: full_args,
            env,
        };
        self.last_launch = Some(spec.clone());
        self.host.start_server(spec);
        self.events.push(AgentShareEvent::Changed);
    }
}

/// Controller for sharing this computer's local ACP agents (`brulion::shell::AgentShare`).
#[derive(Debug)]
pub struct AgentShare {
    state: Rc<RefCell<State>>,
}

impl Drop for AgentShare {
    fn drop(&mut self) {
        self.state.borrow_mut().revoke_app_grant();
    }
}

impl AgentShare {
    pub fn new(
        host: Rc<dyn AgentShareHost>,
        agents: Rc<dyn AgentsSource>,
        spawner: Rc<dyn Spawner>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let share = Self {
            state: Rc::new(RefCell::new(State {
                host,
                agents,
                spawner,
                clock,
                zone: TimeZone::UTC,
                command: Vec::new(),
                port: DEFAULT_PORT,
                on: false,
                address: String::new(),
                trust: true,
                root: String::new(),
                shareable: false,
                waiting: String::new(),
                launch_error: String::new(),
                launch_key: String::new(),
                url: String::new(),
                tailnet: false,
                owner: String::new(),
                automatic: String::new(),
                devices: -1,
                paired: Vec::new(),
                pairing: false,
                pair_code: String::new(),
                pair_link: String::new(),
                pair_expires: String::new(),
                offers: Vec::new(),
                offered_url: String::new(),
                offered_root: String::new(),
                detecting: 0,
                apply_at_ms: None,
                grant: None,
                revoke: None,
                app_token: String::new(),
                own_token: String::new(),
                last_launch: None,
                cli_inbox: Arc::new(std::sync::Mutex::new(Vec::new())),
                events: Vec::new(),
            })),
        };
        share.state.borrow_mut().read_offers();
        share
    }

    pub fn set_command(&mut self, command: Vec<String>) {
        self.state.borrow_mut().command = command;
    }

    pub fn set_port(&mut self, port: u16) {
        self.state.borrow_mut().port = port;
    }

    pub fn set_time_zone(&mut self, zone: TimeZone) {
        self.state.borrow_mut().zone = zone;
    }

    pub fn set_app_grants(&mut self, grant: Option<GrantFn>, revoke: Option<RevokeFn>) {
        let mut s = self.state.borrow_mut();
        s.grant = grant;
        s.revoke = revoke;
        if s.grant.is_some()
            && s.host.server_state().is_active()
            && s.app_token.is_empty()
            && let Some(mut spec) = s.last_launch.clone()
        {
            spec.env = s.build_launch_env();
            s.last_launch = Some(spec.clone());
            s.host.start_server(spec);
        }
    }

    pub fn available(&self) -> bool {
        self.state.borrow().available()
    }

    pub fn on(&self) -> bool {
        self.state.borrow().on
    }

    pub fn state(&self) -> &'static str {
        self.state.borrow().state_str()
    }

    pub fn url(&self) -> String {
        self.state.borrow().url.clone()
    }

    pub fn tailnet(&self) -> bool {
        self.state.borrow().tailnet
    }

    pub fn owner(&self) -> String {
        self.state.borrow().owner.clone()
    }

    pub fn unencrypted(&self) -> bool {
        self.state.borrow().unencrypted()
    }

    pub fn automatic_address(&self) -> String {
        self.state.borrow().automatic.clone()
    }

    pub fn devices(&self) -> i32 {
        self.state.borrow().devices
    }

    pub fn paired_devices(&self) -> Vec<PairedDevice> {
        self.state.borrow().paired.clone()
    }

    pub fn pairing(&self) -> bool {
        self.state.borrow().pairing
    }

    pub fn pair_code(&self) -> String {
        self.state.borrow().pair_code.clone()
    }

    pub fn pair_link(&self) -> String {
        self.state.borrow().pair_link.clone()
    }

    pub fn pair_expires(&self) -> String {
        self.state.borrow().pair_expires.clone()
    }

    pub fn offers(&self) -> Vec<HostOfferRow> {
        self.state.borrow().offers.clone()
    }

    pub fn app_token(&self) -> String {
        self.state.borrow().app_token.clone()
    }

    pub fn own_host(&self) -> OwnHost {
        let s = self.state.borrow();
        if s.state_str() != "running" || s.url.is_empty() || s.own_token.is_empty() {
            return OwnHost::default();
        }
        OwnHost {
            url: s.url.clone(),
            token: s.own_token.clone(),
        }
    }

    pub fn status(&self) -> String {
        let s = self.state.borrow();
        if !s.available() {
            return tr!(
                "brulion::shell::AgentShare",
                "brulion-cli was not found: it comes with Brulion's package."
            );
        }
        match s.state_str() {
            "off" => tr!(
                "brulion::shell::AgentShare",
                "Your phone can then use the AI agents of this computer."
            ),
            "notebook" => tr!(
                "brulion::shell::AgentShare",
                "Open a notebook of yours: the open one is shared."
            ),
            "agents" => tr!(
                "brulion::shell::AgentShare",
                "Add an agent of this computer first."
            ),
            "starting" => tr!("brulion::shell::AgentShare", "Starting…"),
            "running" => {
                if s.tailnet && !s.owner.is_empty() {
                    tr!(
                        "brulion::shell::AgentShare",
                        "On at %1 · your devices in the tailnet pair by themselves",
                        s.url
                    )
                } else if s.unencrypted() {
                    tr!(
                        "brulion::shell::AgentShare",
                        "On at %1 · not encrypted on your network",
                        s.url
                    )
                } else {
                    tr!("brulion::shell::AgentShare", "On at %1", s.url)
                }
            }
            "waiting" => {
                let why = if !s.launch_error.is_empty() {
                    s.launch_error.clone()
                } else {
                    s.host.server_error()
                };
                tr!(
                    "brulion::shell::AgentShare",
                    "Stopped: %1 — trying again soon",
                    why
                )
            }
            _ => {
                let why = if !s.launch_error.is_empty() {
                    s.launch_error.clone()
                } else {
                    s.host.server_error()
                };
                tr!("brulion::shell::AgentShare", "Stopped: %1", why)
            }
        }
    }

    pub fn take_events(&mut self) -> Vec<AgentShareEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    pub fn set_settings(&mut self, on: bool, address: &str, trust: bool) {
        let mut s = self.state.borrow_mut();
        let trimmed = address.trim().to_owned();
        if s.on == on && s.address == trimmed && s.trust == trust {
            return;
        }
        let was_on = s.on;
        s.on = on;
        s.address = trimmed;
        s.trust = trust;
        if was_on && !on {
            s.remove_offer();
        }
        s.events.push(AgentShareEvent::Changed);
        s.apply_at_ms = Some(s.clock.monotonic_ms().saturating_add(APPLY_DEBOUNCE_MS));
    }

    pub fn set_notebook(&mut self, root: &str, shareable: bool) {
        let clean = if root.is_empty() {
            String::new()
        } else {
            clean_path(root)
        };
        let mut s = self.state.borrow_mut();
        if s.root == clean && s.shareable == shareable {
            return;
        }
        s.root = clean;
        s.shareable = shareable;
        s.apply_at_ms = Some(s.clock.monotonic_ms().saturating_add(APPLY_DEBOUNCE_MS));
    }

    pub fn agents_changed(&mut self) {
        let mut s = self.state.borrow_mut();
        s.read_offers();
        s.apply_at_ms = Some(s.clock.monotonic_ms().saturating_add(APPLY_DEBOUNCE_MS));
    }

    pub fn on_vault_changed(&mut self) {
        self.state.borrow_mut().read_offers();
    }

    pub fn on_projects_changed(&mut self) {
        let s = self.state.borrow();
        if matches!(
            s.host.server_state(),
            ServerState::Running | ServerState::Starting
        ) {
            let _ = s.write_projects_file();
        }
    }

    pub fn on_server_state_changed(&mut self) {
        let mut s = self.state.borrow_mut();
        let st = s.host.server_state();
        if st != ServerState::Running && st != ServerState::Starting {
            s.revoke_app_grant();
        }
        if st != ServerState::Running {
            s.url.clear();
            s.tailnet = false;
            s.owner.clear();
        }
        s.events.push(AgentShareEvent::Changed);
    }

    pub fn on_server_announced(&mut self, result: &Object) {
        {
            let mut s = self.state.borrow_mut();
            s.url = result.value("url").to_qstring();
            let tailnet = result.value("tailnet").to_object();
            s.tailnet = !tailnet.is_empty();
            s.owner = if tailnet.value("trust").to_bool() {
                tailnet.value("login").to_qstring()
            } else {
                String::new()
            };
            s.events.push(AgentShareEvent::Changed);
            let url_host = Url::new(&s.url).host();
            if s.tailnet && is_tailnet_host(&url_host) {
                s.write_offer();
            } else {
                s.remove_offer();
            }
            s.read_offers();
        }
        self.count_devices();
    }

    pub fn on_server_log_line(&mut self, line: &str) {
        if line.starts_with("paired ") {
            self.count_devices();
        }
    }

    pub fn next_timer_ms(&self) -> Option<u64> {
        self.state.borrow().apply_at_ms
    }

    pub fn run_timers(&mut self) {
        let due = {
            let mut s = self.state.borrow_mut();
            let now = s.clock.monotonic_ms();
            if let Some(at) = s.apply_at_ms
                && now >= at
            {
                s.apply_at_ms = None;
                true
            } else {
                false
            }
        };
        if due {
            self.apply_now();
        }
    }

    /// Applies settings immediately (what the debounce timer calls).
    pub fn apply_now(&mut self) {
        enum Next {
            Done,
            DetectTailscale {
                host: Rc<dyn AgentShareHost>,
                serial: i32,
                launch: Launch,
            },
        }
        let next = {
            let mut s = self.state.borrow_mut();
            s.apply_at_ms = None;
            s.launch_error.clear();
            let halt = |s: &mut State, waiting: &str| {
                s.waiting = waiting.to_owned();
                s.launch_key.clear();
                s.detecting += 1;
                s.host.stop_server();
                s.events.push(AgentShareEvent::Changed);
            };
            if !s.on || !s.available() {
                halt(&mut s, "");
                Next::Done
            } else if s.root.is_empty() || !s.shareable {
                halt(&mut s, "notebook");
                Next::Done
            } else {
                let agents = local_agents(&s.agents.agents());
                if agents.is_empty() {
                    halt(&mut s, "agents");
                    Next::Done
                } else {
                    s.waiting.clear();
                    let mut key = format!(
                        "{}\n{}\n{}",
                        s.root,
                        s.address,
                        if s.trust { '1' } else { '0' }
                    );
                    for a in &agents {
                        key.push_str(&format!(
                            "\n{}\t{}\t{}\t{}",
                            a.id,
                            a.name,
                            a.command,
                            if a.tools { '1' } else { '0' }
                        ));
                    }
                    let st = s.host.server_state();
                    if key == s.launch_key
                        && st != ServerState::Stopped
                        && st != ServerState::Failed
                    {
                        s.events.push(AgentShareEvent::Changed);
                        Next::Done
                    } else {
                        s.launch_key = key;
                        let agents_file = match s.write_agents_file() {
                            Ok(path) => path,
                            Err(err) => {
                                s.launch_error = err;
                                s.host.stop_server();
                                s.events.push(AgentShareEvent::Changed);
                                return;
                            }
                        };
                        let projects_file = s.write_projects_file().unwrap_or_default();
                        let launch = Launch {
                            root: s.root.clone(),
                            agents_file,
                            projects_file,
                            address: s.address.clone(),
                            tailscale: false,
                            trust: s.trust,
                            lan: String::new(),
                            port: s.port,
                        };
                        if !launch.address.is_empty() {
                            s.finish_launch(&launch);
                            Next::Done
                        } else {
                            s.detecting += 1;
                            let serial = s.detecting;
                            s.host.stop_server();
                            s.events.push(AgentShareEvent::Changed);
                            Next::DetectTailscale {
                                host: Rc::clone(&s.host),
                                serial,
                                launch,
                            }
                        }
                    }
                }
            }
        };

        if let Next::DetectTailscale {
            host,
            serial,
            mut launch,
        } = next
        {
            let weak: Weak<RefCell<State>> = Rc::downgrade(&self.state);
            host.tailscale_status(Box::new(move |status, _why| {
                let Some(state_rc) = weak.upgrade() else {
                    return;
                };
                let mut s = state_rc.borrow_mut();
                if serial != s.detecting {
                    return;
                }
                let dns_name = status
                    .as_ref()
                    .filter(|st| {
                        st.running() && !st.dns_name.is_empty() && !st.addresses.is_empty()
                    })
                    .map(|st| st.dns_name.clone());
                launch.tailscale = dns_name.is_some();
                if !launch.tailscale {
                    launch.lan = lan_address(&s.host.lan_addresses());
                }
                let port = launch.port;
                s.automatic = if let Some(dns) = dns_name {
                    format!("http://{dns}:{port}")
                } else if launch.lan.is_empty() {
                    String::new()
                } else {
                    format!("http://{}:{port}", launch.lan)
                };
                s.finish_launch(&launch);
            }));
        }
    }

    pub fn find_tailnet_computers(&self, done: impl FnOnce(Vec<TailnetComputer>) + 'static) {
        let host = {
            let s = self.state.borrow();
            if !s.agents.available() {
                return;
            }
            Rc::clone(&s.host)
        };
        let weak = Rc::downgrade(&self.state);
        host.tailscale_status(Box::new(move |status, _| {
            if weak.upgrade().is_none() {
                return;
            }
            if let Some(st) = status
                && st.running()
            {
                done(tailnet_computers(&st, DEFAULT_PORT));
            }
        }));
    }

    fn run_cli(
        state_rc: &Rc<RefCell<State>>,
        arguments: Vec<String>,
        done: impl FnOnce(bool, Object) + Send + 'static,
    ) {
        let (spawner, cmd) = {
            let s = state_rc.borrow();
            if s.command.is_empty() || s.root.is_empty() {
                drop(s);
                done(false, Object::new());
                return;
            }
            let mut full_args = s.command[1..].to_vec();
            full_args.extend(["--vault".to_owned(), s.root.clone(), "--compact".to_owned()]);
            full_args.extend(arguments);
            let mut cmd = Command::new(&s.command[0]);
            cmd.args = full_args;
            (Rc::clone(&s.spawner), cmd)
        };
        spawner.spawn(
            cmd,
            Box::new(move |output| {
                let obj = match output.exit {
                    brulion_host::Exit::FailedToStart(why) => {
                        let mut err = Object::new();
                        err.insert("message", why.as_str());
                        let mut o = Object::new();
                        o.insert("error", err);
                        o
                    }
                    _ => parse_json(&output.stdout)
                        .ok()
                        .map(|v| v.to_object())
                        .unwrap_or_default(),
                };
                let ok = obj.value("ok").to_bool();
                done(ok, obj);
            }),
        );
    }

    pub fn new_pairing(&mut self) {
        {
            let mut s = self.state.borrow_mut();
            if s.pairing {
                return;
            }
            if s.state_str() != "running" {
                s.events.push(AgentShareEvent::Message {
                    text: tr!(
                        "brulion::shell::AgentShare",
                        "Turn on sharing first: the code is for this computer's agents."
                    ),
                    kind: "info".to_owned(),
                });
                return;
            }
            s.pairing = true;
            s.events.push(AgentShareEvent::PairingChanged);
        }
        // `ProcessCallback` is `Send`, so we deliver the parsed CLI result via `apply_pairing_result`
        // or a channel; here we store into a shared slot polled by `poll_cli()` or directly if
        // `AgentShare` owns a `std::sync::Mutex<Vec<CliResult>>`!
        let inbox = self.cli_inbox();
        Self::run_cli(
            &self.state,
            vec!["acp".to_owned(), "pair".to_owned()],
            move |ok, json| {
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CliOutcome::Pairing { ok, json });
            },
        );
    }

    pub fn close_pairing(&mut self) {
        let changed = {
            let mut s = self.state.borrow_mut();
            if s.pair_code.is_empty() && s.pair_link.is_empty() {
                false
            } else {
                s.pair_code.clear();
                s.pair_link.clear();
                s.pair_expires.clear();
                s.events.push(AgentShareEvent::PairingChanged);
                true
            }
        };
        if changed {
            self.count_devices();
        }
    }

    pub fn unpair_all(&mut self) {
        let inbox = self.cli_inbox();
        Self::run_cli(
            &self.state,
            vec!["acp".to_owned(), "revoke".to_owned(), "--all".to_owned()],
            move |ok, json| {
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CliOutcome::UnpairAll { ok, json });
            },
        );
    }

    pub fn unpair(&mut self, id: &str) {
        let inbox = self.cli_inbox();
        Self::run_cli(
            &self.state,
            vec!["acp".to_owned(), "revoke".to_owned(), id.to_owned()],
            move |ok, json| {
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CliOutcome::Unpair { ok, json });
            },
        );
    }

    pub fn set_device_scope(&mut self, id: &str, scope: &str, on: bool) {
        let next_scopes = {
            let s = self.state.borrow();
            let Some(dev) = s.paired.iter().find(|d| d.id == id) else {
                return;
            };
            let Ok(one) = scopes_from(&[scope.to_owned()]) else {
                return;
            };
            let target_scope = if one.contains(Scope::See) {
                Scope::See
            } else if one.contains(Scope::Steer) {
                Scope::Steer
            } else if one.contains(Scope::Start) {
                Scope::Start
            } else {
                return;
            };
            let current = scopes_from(&dev.scopes).unwrap_or(Scopes::NONE);
            let updated = set_scope_flag(current, target_scope, on);
            scope_names(updated).join(",")
        };
        let inbox = self.cli_inbox();
        Self::run_cli(
            &self.state,
            vec![
                "acp".to_owned(),
                "grant".to_owned(),
                id.to_owned(),
                next_scopes,
            ],
            move |ok, json| {
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CliOutcome::Grant { ok, json });
            },
        );
    }

    pub fn count_devices(&mut self) {
        let inbox = self.cli_inbox();
        Self::run_cli(
            &self.state,
            vec!["acp".to_owned(), "clients".to_owned()],
            move |ok, json| {
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(CliOutcome::Clients { ok, json });
            },
        );
    }

    /// Processes any finished `brulion-cli` subprocess results (pairing, revoke, grant, clients).
    pub fn poll_cli(&mut self) {
        let items: Vec<CliOutcome> = {
            let inbox = self.cli_inbox();
            let mut guard = inbox.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *guard)
        };
        let mut recount = false;
        for item in items {
            match item {
                CliOutcome::Pairing { ok, json } => {
                    let mut s = self.state.borrow_mut();
                    s.pairing = false;
                    if !ok {
                        let why = json
                            .value("error")
                            .to_object()
                            .value("message")
                            .to_qstring();
                        let reason = if why.is_empty() {
                            tr!("brulion::shell::AgentShare", "brulion-cli did not answer")
                        } else {
                            why
                        };
                        s.events.push(AgentShareEvent::Message {
                            text: tr!("brulion::shell::AgentShare", "No pairing code: %1", reason),
                            kind: "error".to_owned(),
                        });
                    } else {
                        let r = json.value("result").to_object();
                        s.pair_code = r.value("code").to_qstring();
                        s.pair_link = r.value("link").to_qstring();
                        let expires_str = r.value("expires").to_qstring();
                        s.pair_expires = date_time_from_iso(&expires_str)
                            .and_then(|dt| utc_ms_to_civil(dt.utc_ms(0), &s.zone))
                            .map(format_hm)
                            .unwrap_or_default();
                    }
                    s.events.push(AgentShareEvent::PairingChanged);
                }
                CliOutcome::UnpairAll { ok, json } => {
                    let mut s = self.state.borrow_mut();
                    if !ok {
                        let why = json
                            .value("error")
                            .to_object()
                            .value("message")
                            .to_qstring();
                        s.events.push(AgentShareEvent::Message {
                            text: tr!(
                                "brulion::shell::AgentShare",
                                "The devices were not unpaired: %1",
                                why
                            ),
                            kind: "error".to_owned(),
                        });
                    } else {
                        s.events.push(AgentShareEvent::Message {
                            text: tr!(
                                "brulion::shell::AgentShare",
                                "Every device was unpaired: each pairs again to use the agents."
                            ),
                            kind: "success".to_owned(),
                        });
                        recount = true;
                    }
                }
                CliOutcome::Unpair { ok, json } => {
                    let mut s = self.state.borrow_mut();
                    if !ok {
                        let why = json
                            .value("error")
                            .to_object()
                            .value("message")
                            .to_qstring();
                        s.events.push(AgentShareEvent::Message {
                            text: tr!(
                                "brulion::shell::AgentShare",
                                "The device was not unpaired: %1",
                                why
                            ),
                            kind: "error".to_owned(),
                        });
                    } else {
                        recount = true;
                    }
                }
                CliOutcome::Grant { ok, json } => {
                    let mut s = self.state.borrow_mut();
                    if !ok {
                        let why = json
                            .value("error")
                            .to_object()
                            .value("message")
                            .to_qstring();
                        s.events.push(AgentShareEvent::Message {
                            text: tr!(
                                "brulion::shell::AgentShare",
                                "What the device may do was not changed: %1",
                                why
                            ),
                            kind: "error".to_owned(),
                        });
                    }
                    recount = true;
                }
                CliOutcome::Clients { ok, json } => {
                    let mut s = self.state.borrow_mut();
                    let mut paired = Vec::new();
                    if let Some(arr) = json.value("result").to_object().value("devices").as_array()
                    {
                        for v in arr {
                            let d = v.to_object();
                            let scopes: Vec<String> = d
                                .value("scopes")
                                .as_array()
                                .map(|a| a.iter().map(Value::to_qstring).collect())
                                .unwrap_or_default();
                            paired.push(PairedDevice {
                                id: d.value("id").to_qstring(),
                                name: d.value("name").to_qstring(),
                                last_used: d.value("lastUsed").to_qstring(),
                                scopes,
                            });
                        }
                    }
                    let n = if ok { paired.len() as i32 } else { -1 };
                    if n != s.devices || paired != s.paired {
                        s.devices = n;
                        s.paired = paired;
                        s.events.push(AgentShareEvent::DevicesChanged);
                    }
                }
            }
        }
        if recount {
            self.count_devices();
        }
    }

    fn cli_inbox(&self) -> Arc<std::sync::Mutex<Vec<CliOutcome>>> {
        // Lazily stored via a tiny helper? No — let's keep it on `State`!
        Arc::clone(&self.state.borrow().cli_inbox)
    }
}

#[derive(Debug)]
enum CliOutcome {
    Pairing { ok: bool, json: Object },
    UnpairAll { ok: bool, json: Object },
    Unpair { ok: bool, json: Object },
    Grant { ok: bool, json: Object },
    Clients { ok: bool, json: Object },
}

/// Serializes an [`Object`] compactly (re-exported convenience for tests).
pub fn compact_json(o: &Object) -> Vec<u8> {
    to_json(&Value::Object(o.clone()), JsonFormat::Compact).into_bytes()
}
