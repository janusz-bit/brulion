//! Webhook server controller for scheduled conversations (`src/app/shell/hookserver.{h,cpp}`):
//! supervises `brulion-cli app hooks serve --listen ... --port ... [--public-url ...] --stop-on-eof`
//! via [`ServerProcess`], obtains/revokes a scoped hook grant from remote control, passes it in
//! `BRULION_APP_HOOK_TOKEN` (never on the command line), and resolves Tailscale MagicDNS / tailnet
//! addresses through an async lookup hook.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_qurl::Url;
use brulion_tailscale::Status as TailscaleStatus;
use brulion_tr::tr;

use crate::serverprocess::{ProcessHost, ServerProcess, ServerProcessEvent, ServerState};

/// Default port for `brulion-cli app hooks serve`.
pub const DEFAULT_HOOK_PORT: i32 = 8791;
/// Environment variable carrying the scoped remote-control hook grant.
pub const HOOK_TOKEN_VARIABLE: &str = "BRULION_APP_HOOK_TOKEN";

/// Configuration of [`HookServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookConfig {
    pub enabled: bool,
    /// `""` (this computer only: `127.0.0.1`) or `"tailnet"`.
    pub address: String,
    pub port: i32,
    /// Public base URL callers use (`""` = the address the server listens on).
    pub public_url: String,
}

impl Default for HookConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            address: String::new(),
            port: DEFAULT_HOOK_PORT,
            public_url: String::new(),
        }
    }
}

/// Pure launch parameters for `brulion-cli app hooks serve`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookLaunch {
    pub listen: String,
    pub port: i32,
    pub public_url: String,
}

impl Default for HookLaunch {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1".to_owned(),
            port: DEFAULT_HOOK_PORT,
            public_url: String::new(),
        }
    }
}

/// Pure CLI arguments after the program prefix for `launch`.
pub fn hook_arguments(launch: &HookLaunch) -> Vec<String> {
    let mut args = vec![
        "app".to_owned(),
        "hooks".to_owned(),
        "serve".to_owned(),
        "--listen".to_owned(),
        launch.listen.clone(),
        "--port".to_owned(),
        launch.port.to_string(),
    ];
    if !launch.public_url.is_empty() {
        args.push("--public-url".to_owned());
        args.push(launch.public_url.clone());
    }
    args.push("--stop-on-eof".to_owned());
    args
}

/// Callback that allocates a scoped hook grant token (`""` on failure).
pub type GrantFn = Box<dyn FnMut() -> String>;
/// Callback that revokes a previously allocated grant token.
pub type RevokeFn = Box<dyn FnMut(&str)>;

/// Events emitted by [`HookServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookServerEvent {
    Changed,
    /// The host should query Tailscale status and call [`HookServer::on_tailscale_status`] with
    /// this `serial`.
    LookupTailscale {
        serial: u64,
    },
}

/// Controller for the scheduled-conversation webhook server.
pub struct HookServer {
    config: HookConfig,
    command: Vec<String>,
    server: ServerProcess,
    host: Rc<RefCell<dyn ProcessHost>>,
    grant: Option<GrantFn>,
    revoke: Option<RevokeFn>,
    token: String,
    tailnet_name: String,
    url: String,
    launch_error: String,
    detecting: u64,
    events: Vec<HookServerEvent>,
}

impl fmt::Debug for HookServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HookServer")
            .field("config", &self.config)
            .field("state", &self.state())
            .field("base_url", &self.base_url())
            .field("tailnet_name", &self.tailnet_name)
            .field("launch_error", &self.launch_error)
            .finish_non_exhaustive()
    }
}

impl HookServer {
    pub fn new(host: Rc<RefCell<dyn ProcessHost>>, clock: Arc<dyn Clock>) -> Self {
        let server = ServerProcess::new(
            "Webhooks of scheduled conversations",
            Rc::clone(&host),
            clock,
        );
        Self {
            config: HookConfig::default(),
            command: Vec::new(),
            server,
            host,
            grant: None,
            revoke: None,
            token: String::new(),
            tailnet_name: String::new(),
            url: String::new(),
            launch_error: String::new(),
            detecting: 0,
            events: Vec::new(),
        }
    }

    pub fn set_command(&mut self, command: Vec<String>) {
        self.command = command;
    }

    pub fn set_grants(&mut self, grant: GrantFn, revoke: RevokeFn) {
        self.grant = Some(grant);
        self.revoke = Some(revoke);
        self.apply();
    }

    pub fn available(&self) -> bool {
        self.host.borrow().can_run() && !self.command.is_empty() && self.grant.is_some()
    }

    pub fn on(&self) -> bool {
        self.config.enabled
    }

    pub fn config(&self) -> &HookConfig {
        &self.config
    }

    pub fn tailnet_name(&self) -> &str {
        &self.tailnet_name
    }

    pub fn server(&self) -> &ServerProcess {
        &self.server
    }

    pub fn server_mut(&mut self) -> &mut ServerProcess {
        &mut self.server
    }

    pub fn take_events(&mut self) -> Vec<HookServerEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn set_config(&mut self, mut config: HookConfig) {
        config.address = if config.address.trim() == "tailnet" {
            "tailnet".to_owned()
        } else {
            String::new()
        };
        if !(1024..=65535).contains(&config.port) {
            config.port = DEFAULT_HOOK_PORT;
        }
        let mut public_url = config.public_url.trim().to_owned();
        while public_url.ends_with('/') {
            public_url.pop();
        }
        config.public_url = public_url;
        if config == self.config && (self.server.active() || !config.enabled) {
            return;
        }
        self.config = config;
        self.apply();
    }

    pub fn state(&self) -> &'static str {
        if !self.config.enabled || !self.available() {
            return "off";
        }
        if !self.launch_error.is_empty() {
            return "failed";
        }
        match self.server.state() {
            ServerState::Stopped | ServerState::Starting => "starting",
            ServerState::Running => "running",
            ServerState::Waiting => "waiting",
            ServerState::Failed => "failed",
        }
    }

    pub fn base_url(&self) -> String {
        if !self.config.public_url.is_empty() {
            return self.config.public_url.clone();
        }
        if !self.url.is_empty() {
            return self.url.clone();
        }
        if self.config.address == "tailnet" && !self.tailnet_name.is_empty() {
            return format!("http://{}:{}", self.tailnet_name, self.config.port);
        }
        format!("http://127.0.0.1:{}", self.config.port)
    }

    pub fn status(&self) -> String {
        if !self.available() {
            return tr!(
                "brulion::shell::HookServer",
                "Webhooks need the desktop app with brulion-cli."
            );
        }
        match self.state() {
            "off" => tr!(
                "brulion::shell::HookServer",
                "Off: no scheduled conversation is started from elsewhere."
            ),
            "starting" => tr!("brulion::shell::HookServer", "Starting…"),
            "running" => {
                let base = self.base_url();
                let host = Url::new(&base).host();
                if matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1") {
                    tr!(
                        "brulion::shell::HookServer",
                        "On at %1 · this computer only: put your own reverse proxy or Tailscale Funnel in front to reach it from elsewhere",
                        base
                    )
                } else {
                    tr!("brulion::shell::HookServer", "On at %1", base)
                }
            }
            "waiting" => {
                let why = if !self.launch_error.is_empty() {
                    self.launch_error.as_str()
                } else {
                    self.server.error()
                };
                tr!(
                    "brulion::shell::HookServer",
                    "Stopped: %1 — trying again soon",
                    why
                )
            }
            _ => {
                let why = if !self.launch_error.is_empty() {
                    self.launch_error.as_str()
                } else {
                    self.server.error()
                };
                tr!("brulion::shell::HookServer", "Stopped: %1", why)
            }
        }
    }

    /// Stop the server and revoke its active hook grant.
    pub fn stop(&mut self) {
        self.detecting = self.detecting.wrapping_add(1);
        self.server.stop();
        self.drain_server_events();
        if !self.token.is_empty() {
            let tok = std::mem::take(&mut self.token);
            if let Some(revoke) = self.revoke.as_mut() {
                revoke(&tok);
            }
        }
        self.url.clear();
    }

    /// Deliver the asynchronous Tailscale status lookup result for `serial`.
    pub fn on_tailscale_status(
        &mut self,
        serial: u64,
        status: Option<&TailscaleStatus>,
        error: &str,
    ) {
        if serial != self.detecting {
            return;
        }
        let tailnet = status
            .is_some_and(|s| s.running() && !s.dns_name.is_empty() && !s.addresses.is_empty());
        let next_name = if tailnet {
            status.map(|s| s.dns_name.clone()).unwrap_or_default()
        } else {
            String::new()
        };
        if self.tailnet_name != next_name {
            self.tailnet_name = next_name;
            self.events.push(HookServerEvent::Changed);
        }
        let mut launch = HookLaunch {
            listen: "127.0.0.1".to_owned(),
            port: self.config.port,
            public_url: self.config.public_url.clone(),
        };
        if self.config.address == "tailnet" {
            if !tailnet {
                let reason = status.map_or(error, |s| s.backend_state.as_str());
                self.launch_error = tr!(
                    "brulion::shell::HookServer",
                    "Tailscale does not run here (%1): choose “This computer only”, or start it.",
                    reason
                );
                log::warn!("Webhooks: {}", self.launch_error);
                self.events.push(HookServerEvent::Changed);
                return;
            }
            if let Some(s) = status {
                let addr = s.ipv4().unwrap_or(&s.addresses[0]);
                launch.listen = addr.to_string();
                if launch.public_url.is_empty() {
                    launch.public_url = format!("http://{}:{}", s.dns_name, self.config.port);
                }
            }
        }
        self.launch(&launch);
    }

    /// Forward process stdout to the inner [`ServerProcess`] and process state transitions.
    pub fn on_stdout(&mut self, handle: u64, bytes: &[u8]) {
        self.server.on_stdout(handle, bytes);
        self.drain_server_events();
    }

    /// Forward process stderr to the inner [`ServerProcess`].
    pub fn on_stderr(&mut self, handle: u64, bytes: &[u8]) {
        self.server.on_stderr(handle, bytes);
        self.drain_server_events();
    }

    /// Forward process exit to the inner [`ServerProcess`].
    pub fn on_exited(&mut self, handle: u64, exit_code: i32, crashed: bool) {
        self.server.on_exited(handle, exit_code, crashed);
        self.drain_server_events();
    }

    /// Forward asynchronous start failure to the inner [`ServerProcess`].
    pub fn on_failed_to_start(&mut self, handle: u64, why: &str) {
        self.server.on_failed_to_start(handle, why);
        self.drain_server_events();
    }

    /// Drive inner [`ServerProcess`] timers.
    pub fn on_tick(&mut self) {
        self.server.on_tick();
        self.drain_server_events();
    }

    fn apply(&mut self) {
        self.launch_error.clear();
        self.stop();
        if !self.config.enabled || !self.available() {
            self.events.push(HookServerEvent::Changed);
            return;
        }
        let serial = self.detecting;
        self.events
            .push(HookServerEvent::LookupTailscale { serial });
        self.events.push(HookServerEvent::Changed);
    }

    fn launch(&mut self, launch: &HookLaunch) {
        self.token = self.grant.as_mut().map(|g| g()).unwrap_or_default();
        if self.token.is_empty() {
            self.launch_error = tr!(
                "brulion::shell::HookServer",
                "the app's remote control could not give it a grant"
            );
            self.events.push(HookServerEvent::Changed);
            return;
        }
        let mut env = self.host.borrow().system_environment();
        env.insert(HOOK_TOKEN_VARIABLE.to_owned(), self.token.clone());
        self.server.set_environment(env);
        let program = self.command[0].clone();
        let mut args = self.command[1..].to_vec();
        args.extend(hook_arguments(launch));
        self.server.set_program(program, args);
        log::info!(
            "Webhooks: starting on {} port {}",
            launch.listen,
            launch.port
        );
        self.server.start();
        self.drain_server_events();
        self.events.push(HookServerEvent::Changed);
    }

    fn drain_server_events(&mut self) {
        for event in self.server.take_events() {
            match event {
                ServerProcessEvent::StateChanged(state) => {
                    if state != ServerState::Running {
                        self.url.clear();
                    }
                    self.events.push(HookServerEvent::Changed);
                }
                ServerProcessEvent::Announced(obj) => {
                    self.url = obj.value("url").to_qstring();
                    log::info!("Webhooks: on at {}", self.url);
                    self.events.push(HookServerEvent::Changed);
                }
                ServerProcessEvent::LogLine(line) => {
                    log::info!("webhooks: {line}");
                }
            }
        }
    }
}
