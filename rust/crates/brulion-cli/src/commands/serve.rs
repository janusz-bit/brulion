//! Remote MCP server (`mcp serve|password|clients|revoke`), remote ACP host (`acp serve|pair|clients|grant|revoke`),
//! Brulion's built-in ACP stdio agent (`acp agent`), webhook HTTP server (`app hooks serve`), and
//! local agent usage reporting (`acp usage`), wired over `brulion-cli-serve`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use brulion_acp::{LineSink, OWN_APP_TOKEN_VARIABLE};
use brulion_ai::{Client as AiClient, Post, Settings as AiSettings, Task, Transport};
use brulion_cli_serve::acp::agent::{
    AcpAgent, AcpAgentOptions, AgentNotebook, ai_problem_for_cli,
    ai_settings_from_shell_state_json, ai_settings_of_app,
};
use brulion_cli_serve::acp::host::{
    AcpCommandOutput, AcpHost, AcpHostOptions, DEFAULT_PORT as ACP_DEFAULT_PORT,
    HostTransportAction, PairTrustChecker, PairTrustOp, STATE_FILE_NAME, SyncHook, SyncTicket,
    acp_clients, acp_grant, acp_pair, acp_revoke, format_cannot_listen, host_started_envelope,
    load_host_agents, parse_host_agents, parse_host_listen,
};
use brulion_cli_serve::acp::trust::{TailnetTrust, TailnetTrustOptions, WhoisLookup};
use brulion_cli_serve::acp::usage::{AcpUsageRequest, run_acp_usage};
use brulion_cli_serve::authserver::{MetadataFetcher, NoMetadataFetcher};
use brulion_cli_serve::cli_types::{
    CliError as ServeCliError, CommandResult as ServeCommandResult,
};
use brulion_cli_serve::hooks::{
    HOOK_TOKEN_VARIABLE, HookAppClient, HookRelay, HookTransportAction,
    started_envelope as hooks_started_envelope, validate_hook_serve_args, verify_hook_grant,
};
use brulion_cli_serve::host::{ClockHandle, StateFs, StdStateFs, SystemClock, std_fs};
use brulion_cli_serve::hostsync::{HostSync, HostSyncOptions, SyncOutcomeReport};
use brulion_cli_serve::http::ConnId;
use brulion_cli_serve::mcpremote::{
    AUTH_FILE_NAME, McpBackend, McpPolicy as ServeMcpPolicy, Outcome as ServeOutcome,
    RemoteMcpServer, RemoteOptions, RemoteTransportAction, list_remote_clients, load_password_file,
    parse_listen_address, revoke_remote_clients, set_remote_password,
};
use brulion_cli_serve::oauth::{PASSWORD_ITERATIONS, Store as OAuthStore};
use brulion_dates::ui_language;
use brulion_host::Clock;
use brulion_index::VaultIndex;
use brulion_ipc::client::{INSTANCE_VARIABLE, SHARE_TOKEN_VARIABLE, SOCKET_VARIABLE};
use brulion_ipc::instance::{runtime_folder_for, single_instance_key as ipc_single_instance_key};
use brulion_ipc::{Platform, control_key_for};
use brulion_notebook::dialect_config;
use brulion_qsettings::{Settings as QSettings, Value as SettingsValue};
use brulion_qt::{HostAddress, Protocol, clean_path, dir_file_path, from_utf8};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_tailscale::Status as TailscaleStatus;
use brulion_tr::tr;
use brulion_vault::{StdFs, SystemClock as VaultSystemClock, Vault, VaultClock};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::commands::serve_runtime::{
    AppSocketBridge, ProcEvent, StdAgentSpawner, StdCommandSpawner, StdGitBackend, StdPtyFactory,
    build_tailscale_whois, drain_proc_events, probe_tailscale,
};
use crate::commands::serve_sync::{NextcloudPass, NextcloudSyncRunner};
use crate::commands::serve_tls::{
    PeerStream, RustlsTlsLoader, SharedTlsConfig, write_all_tcp_nonblocking,
};
use crate::context::{Call, Context, parse_fixed_now};
use crate::mcp::{McpDispatcher, McpPolicy, Outcome, find_tool};
use crate::registry::{Command, tool_name};
use crate::run::{Streams, output, output_with_vault};
use crate::types::{CliError, CommandResult, EXIT_UNAVAILABLE, EXIT_USAGE, Globals};

const MCP_DEFAULT_PORT: i64 = 8780;
const MCP_MAINTENANCE_INTERVAL_MS: u64 = 30_000;
const MAX_QUESTION_WAIT_SECONDS: i64 = 7 * 24 * 60 * 60;

// ---- Type adapters between `brulion-cli` and `brulion-cli-serve` --------------------------------

fn from_serve_error(err: ServeCliError) -> CliError {
    CliError::new(err.exit, &err.code, err.message).with_details(err.details)
}

fn from_serve_result(res: ServeCommandResult) -> CommandResult {
    CommandResult {
        value: res.value,
        warnings: res.warnings,
        error: res.error.map(from_serve_error),
        text: res.text,
        raw: res.raw,
    }
}

fn from_acp_output(out: AcpCommandOutput) -> CommandResult {
    if out.ok {
        CommandResult {
            value: Value::Object(out.value),
            text: out.text,
            ..CommandResult::default()
        }
    } else {
        CommandResult::failure(
            CliError::new(out.exit_code, &out.error_code, out.error_message)
                .with_details(out.error_details),
        )
    }
}

fn to_cli_policy(policy: &ServeMcpPolicy) -> McpPolicy {
    McpPolicy {
        read_only: policy.read_only,
        allow_destructive: policy.allow_destructive,
        app_control: policy.app_control,
        app_chat: policy.app_chat,
        no_notes: policy.no_notes,
        remote: policy.remote,
        app_device: policy.app_device.clone(),
        tunnelled: policy.tunnelled,
        ..McpPolicy::default()
    }
}

fn to_serve_outcome(outcome: Outcome) -> ServeOutcome {
    ServeOutcome {
        response: outcome.response,
        http_status: outcome.http_status,
        negotiated: outcome.negotiated,
        modern: outcome.modern,
    }
}

/// Production [`McpBackend`] backed by [`Context`] and [`McpDispatcher`].
#[derive(Debug)]
pub struct DispatcherBackend {
    ctx: Context,
}

impl DispatcherBackend {
    pub fn new(ctx: Context) -> Self {
        Self { ctx }
    }

    pub fn context(&self) -> &Context {
        &self.ctx
    }

    pub fn context_mut(&mut self) -> &mut Context {
        &mut self.ctx
    }
}

impl McpBackend for DispatcherBackend {
    fn handle(&mut self, request: &Object, policy: &ServeMcpPolicy) -> ServeOutcome {
        let cli_policy = to_cli_policy(policy);
        let mut dispatcher = McpDispatcher::new(&mut self.ctx);
        to_serve_outcome(dispatcher.handle(request, &cli_policy))
    }

    fn tool_info(&self, name: &str, policy: &ServeMcpPolicy) -> Option<(bool, String)> {
        let cli_policy = to_cli_policy(policy);
        find_tool(name, &cli_policy).map(|c| (c.def.writes, tool_name(c)))
    }

    fn notebook_name(&self) -> String {
        let root = self.ctx.vault_root().trim_end_matches('/');
        root.rsplit('/').next().unwrap_or(root).to_owned()
    }

    fn program_name(&self) -> String {
        self.ctx.program.clone()
    }
}

// ---- Clocks, paths, argument helpers ------------------------------------------------------------

#[derive(Debug)]
struct FixedHostClock {
    local: DateTime,
    utc_ms: i64,
    origin: Instant,
}

impl Clock for FixedHostClock {
    fn now_local(&self) -> DateTime {
        self.local
    }

    fn now_utc_ms(&self) -> i64 {
        self.utc_ms
    }

    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

#[derive(Debug)]
struct FixedAgentVaultClock {
    now_ms: i64,
}

impl VaultClock for FixedAgentVaultClock {
    fn now_ms(&self) -> i64 {
        self.now_ms
    }

    fn time_zone(&self) -> TimeZone {
        TimeZone::system()
    }
}

fn now_utc_ms(ctx: &Context) -> i64 {
    if let Some(fixed) = parse_fixed_now(&ctx.globals.now)
        && let Ok(ts) = TimeZone::system().to_timestamp(fixed)
    {
        return ts.as_millisecond();
    }
    Timestamp::now().as_millisecond()
}

fn host_clock(ctx: &Context) -> ClockHandle {
    if let Some(fixed) = parse_fixed_now(&ctx.globals.now) {
        let utc_ms = TimeZone::system().to_timestamp(fixed).map_or_else(
            |_| Timestamp::now().as_millisecond(),
            Timestamp::as_millisecond,
        );
        return Arc::new(FixedHostClock {
            local: fixed,
            utc_ms,
            origin: Instant::now(),
        });
    }
    Arc::new(SystemClock::new())
}

/// Resolves `--auth-file` or defaults to `<state_dir>/mcp-remote.json`.
pub fn remote_auth_file(ctx: &mut Context, args: &Object) -> Result<String, CliError> {
    let given = args.value("authFile").to_qstring();
    let given = given.trim();
    if !given.is_empty() {
        let expanded = ctx.expand_home(given);
        return Ok(clean_path(&ctx.absolute_file_path(&expanded)));
    }
    ctx.resolve_vault()?;
    let state = ctx.state_dir();
    if state.is_empty() {
        return Err(CliError::new(
            EXIT_USAGE,
            "auth_file_required",
            tr!(
                "brulion::cli",
                "Without device state (--no-history) give the state file with --auth-file"
            ),
        ));
    }
    Ok(dir_file_path(&state, AUTH_FILE_NAME))
}

/// Resolves `--state-file` or defaults to `<state_dir>/acp-remote.json`.
fn host_state_file(ctx: &mut Context, args: &Object) -> Result<String, CliError> {
    let given = args.value("stateFile").to_qstring();
    let given = given.trim();
    if !given.is_empty() {
        let expanded = ctx.expand_home(given);
        return Ok(clean_path(&ctx.absolute_file_path(&expanded)));
    }
    ctx.resolve_vault()?;
    let state = ctx.state_dir();
    if state.is_empty() {
        return Err(CliError::new(
            EXIT_USAGE,
            "state_file_required",
            tr!(
                "brulion::cli",
                "Without device state (--no-history) give the state file with --state-file"
            ),
        ));
    }
    Ok(dir_file_path(&state, STATE_FILE_NAME))
}

fn parse_int_arg(value: &Value, default: i64) -> Option<i64> {
    if value.is_undefined() {
        return Some(default);
    }
    if value.is_double() {
        return Some(value.to_integer());
    }
    value.to_qstring().trim().parse::<i64>().ok()
}

fn list_argument(args: &Object, name: &str) -> Vec<String> {
    args.value(name)
        .to_qstring()
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn host_address_to_ip(addr: &HostAddress) -> Option<IpAddr> {
    match addr.protocol() {
        Protocol::IPv4 => addr
            .to_ipv4_address()
            .map(|v| IpAddr::V4(Ipv4Addr::from(v))),
        Protocol::IPv6 => Some(IpAddr::V6(Ipv6Addr::from(addr.to_ipv6_address()))),
        Protocol::Unknown => None,
    }
}

fn is_any_address(addr: &HostAddress) -> bool {
    match addr.protocol() {
        Protocol::IPv4 => addr.to_ipv4_address() == Some(0),
        Protocol::IPv6 => addr.to_ipv6_address() == [0; 16],
        Protocol::Unknown => false,
    }
}

fn write_log_line(stderr: &mut dyn Write, line: &str) {
    let _ = stderr.write_all(line.as_bytes());
    let _ = stderr.write_all(b"\n");
    let _ = stderr.flush();
}

fn drain_logs(log_buf: &Rc<RefCell<Vec<String>>>, stderr: &mut dyn Write) {
    let lines: Vec<String> = log_buf.borrow_mut().drain(..).collect();
    for line in lines {
        write_log_line(stderr, &line);
    }
}

fn fail_run(
    ctx: &Context,
    command: &'static Command,
    err: CliError,
    streams: &mut Streams<'_>,
) -> i32 {
    output(ctx, Some(command), &CommandResult::failure(err), streams)
}

fn fail_run_with_vault(
    globals: &Globals,
    vault_root: &str,
    command: &'static Command,
    err: CliError,
    streams: &mut Streams<'_>,
) -> i32 {
    output_with_vault(
        globals,
        vault_root,
        Some(command),
        &CommandResult::failure(err),
        streams,
    )
}

// ---- Handler stubs for server / stdio commands when called via `execute()` ----------------------

/// `mcp serve`: `run()` starts the server itself, so as a tool/command it refuses.
pub(super) fn mcp_serve_command(call: &mut Call<'_>) -> CommandResult {
    call.fail(
        EXIT_USAGE,
        "not_a_tool",
        &tr!(
            "brulion::cli",
            "mcp serve starts the server; it is no tool of its own"
        ),
        Object::new(),
    )
}

/// `acp serve`: `run()` starts the server itself, so as a tool/command it refuses.
pub(super) fn acp_serve_command(call: &mut Call<'_>) -> CommandResult {
    call.fail(
        EXIT_USAGE,
        "not_a_tool",
        &tr!(
            "brulion::cli",
            "acp serve starts the server; it is no tool of its own"
        ),
        Object::new(),
    )
}

/// `acp agent`: `run()` drives the stdio ACP protocol itself, so as a tool/command it refuses.
pub(super) fn acp_agent_command(call: &mut Call<'_>) -> CommandResult {
    call.fail(
        EXIT_USAGE,
        "not_a_tool",
        &tr!(
            "brulion::cli",
            "acp agent talks to an editor; it is no tool of its own"
        ),
        Object::new(),
    )
}

// ---- Companion / management commands ------------------------------------------------------------

/// `mcp password [--auth-file <path>] [--print-hash]`.
pub(super) fn mcp_password(call: &mut Call<'_>) -> CommandResult {
    let print_hash = call.flag("printHash");
    let file = match remote_auth_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) if !print_hash => return CommandResult::failure(err),
        Err(_) => String::new(),
    };
    if !call.ctx.globals.stdin_text {
        return call.fail(
            EXIT_USAGE,
            "password_needs_stdin",
            &tr!(
                "brulion::cli",
                "Type the password on a terminal, or give it on standard input with --stdin"
            ),
            Object::new(),
        );
    }
    let password = call.ctx.read_stdin();
    from_serve_result(set_remote_password(
        std_fs(),
        &file,
        &password,
        print_hash,
        call.dry_run(),
        None,
    ))
}

/// `mcp clients [--auth-file <path>]`.
pub(super) fn mcp_clients(call: &mut Call<'_>) -> CommandResult {
    let file = match remote_auth_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) => return CommandResult::failure(err),
    };
    from_serve_result(list_remote_clients(std_fs(), &file, now_utc_ms(call.ctx)))
}

/// `mcp revoke [<connection>] [--all] [--auth-file <path>]`.
pub(super) fn mcp_revoke(call: &mut Call<'_>) -> CommandResult {
    let file = match remote_auth_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) => return CommandResult::failure(err),
    };
    let target = call.str("connection");
    let all = call.flag("all");
    from_serve_result(revoke_remote_clients(std_fs(), &file, &target, all))
}

/// `acp pair [--state-file <path>]`.
pub(super) fn acp_pair_cmd(call: &mut Call<'_>) -> CommandResult {
    let file = match host_state_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) => return CommandResult::failure(err),
    };
    let clock = host_clock(call.ctx);
    from_acp_output(acp_pair(&file, std_fs(), &clock, call.dry_run()))
}

/// `acp clients [--state-file <path>]`.
pub(super) fn acp_clients_cmd(call: &mut Call<'_>) -> CommandResult {
    let file = match host_state_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) => return CommandResult::failure(err),
    };
    let clock = host_clock(call.ctx);
    from_acp_output(acp_clients(&file, std_fs(), &clock))
}

/// `acp grant <device> <scopes> [--state-file <path>]`.
pub(super) fn acp_grant_cmd(call: &mut Call<'_>) -> CommandResult {
    let file = match host_state_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) => return CommandResult::failure(err),
    };
    let device = call.str("device");
    let scopes = call.str("scopes");
    from_acp_output(acp_grant(&file, &device, &scopes, std_fs()))
}

/// `acp revoke [<device>] [--all] [--scope <scope>] [--state-file <path>]`.
pub(super) fn acp_revoke_cmd(call: &mut Call<'_>) -> CommandResult {
    let file = match host_state_file(call.ctx, &call.args) {
        Ok(f) => f,
        Err(err) => return CommandResult::failure(err),
    };
    let device = call.str("device");
    let all = call.flag("all");
    let scope = call.str("scope");
    from_acp_output(acp_revoke(&file, &device, all, &scope, std_fs()))
}

/// `acp usage [--agent claude|codex] [--days N] [--notebook] [--all]`.
pub(super) fn acp_usage_cmd(call: &mut Call<'_>) -> CommandResult {
    let days = if call.has("days") {
        call.integer("days", 30)
    } else {
        30
    };
    let notebook = call.flag("notebook");
    let all = call.flag("all");
    let vault_root = if notebook && !all && (1..=366).contains(&days) {
        if let Err(err) = call.ctx.resolve_vault() {
            return CommandResult::failure(err);
        }
        Some(call.ctx.vault_root().to_owned())
    } else {
        None
    };

    let mut environment = HashMap::new();
    for name in ["CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
        if let Some(value) = call.ctx.env(name) {
            environment.insert(name.to_owned(), value);
        }
    }
    let home = call
        .ctx
        .env("HOME")
        .or_else(|| call.ctx.env("USERPROFILE"))
        .unwrap_or_default();
    let has_cache_env = call
        .ctx
        .env("XDG_CACHE_HOME")
        .is_some_and(|v| !v.is_empty())
        || !home.is_empty();
    let cache_dir = if has_cache_env {
        call.ctx.app_cache_dir()
    } else {
        String::new()
    };

    let now = call.ctx.now();
    let req = AcpUsageRequest {
        agent: call.str("agent"),
        days,
        notebook,
        all,
        vault_root,
        environment,
        home,
        cache_dir,
        now_utc_ms: now_utc_ms(call.ctx),
        today: now.date(),
        time_zone: TimeZone::system(),
    };
    from_serve_result(run_acp_usage(&req))
}

// ---- `mcp serve` daemon entrypoint --------------------------------------------------------------

/// Starts `brulion-cli mcp serve`: validates options, opens the notebook, binds TCP, starts
/// [`RemoteMcpServer`] wired to [`DispatcherBackend`], prints the startup JSON line, and runs
/// the non-blocking HTTP loop until stopped.
pub(crate) fn serve_remote_mcp(
    mut ctx: Context,
    command: &'static Command,
    args: &Object,
    streams: &mut Streams<'_>,
) -> i32 {
    if let Err(err) = ctx.resolve_vault() {
        return fail_run(&ctx, command, err, streams);
    }

    let listen_raw = args.value("listen").to_qstring();
    let listen = if listen_raw.trim().is_empty() {
        "127.0.0.1"
    } else {
        listen_raw.trim()
    };
    let Some(address) = parse_listen_address(listen) else {
        return fail_run(
            &ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_listen",
                tr!("brulion::cli", "--listen takes an IP address"),
            )
            .detail("listen", listen),
            streams,
        );
    };

    let Some(port) =
        parse_int_arg(args.value("port"), MCP_DEFAULT_PORT).and_then(|p| u16::try_from(p).ok())
    else {
        return fail_run(
            &ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_port",
                tr!("brulion::cli", "--port takes 0 … 65535"),
            ),
            streams,
        );
    };

    let auth_file = match remote_auth_file(&mut ctx, args) {
        Ok(f) => f,
        Err(err) => return fail_run(&ctx, command, err, streams),
    };

    let fs = std_fs();
    let password_file = args.value("passwordFile").to_qstring();
    let password_hash = if !password_file.is_empty() {
        match load_password_file(&fs, &password_file, PASSWORD_ITERATIONS) {
            Ok(hash) => hash,
            Err(err) => return fail_run(&ctx, command, from_serve_error(err), streams),
        }
    } else {
        String::new()
    };

    let tls_cert_raw = args.value("tlsCert").to_qstring();
    let tls_key_raw = args.value("tlsKey").to_qstring();
    let tls_certificate = if tls_cert_raw.trim().is_empty() {
        String::new()
    } else {
        ctx.expand_home(tls_cert_raw.trim())
    };
    let tls_key = if tls_key_raw.trim().is_empty() {
        String::new()
    } else {
        ctx.expand_home(tls_key_raw.trim())
    };
    let public_url = args.value("publicUrl").to_qstring();

    if tls_certificate.is_empty() != tls_key.is_empty() {
        return fail_run(
            &ctx,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!("brulion::cli", "--tls-cert and --tls-key go together"),
            ),
            streams,
        );
    }
    if public_url.trim().is_empty() && is_any_address(&address) {
        return fail_run(
            &ctx,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!(
                    "brulion::cli",
                    "--public-url is needed when the server listens on all addresses"
                ),
            ),
            streams,
        );
    }
    if password_hash.is_empty() {
        let mut store = OAuthStore::with_fs(auth_file.clone(), fs.clone());
        if let Err(err) = store.refresh() {
            return fail_run(
                &ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    tr!("brulion::cli", "Cannot read %1: %2", auth_file, err),
                ),
                streams,
            );
        }
        if store.state().password.is_empty() {
            return fail_run(
                &ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    tr!(
                        "brulion::cli",
                        "No password is set: run %1 mcp password first (or give --password-file)",
                        ctx.program
                    ),
                ),
                streams,
            );
        }
    }

    let options = RemoteOptions {
        address: address.clone(),
        port,
        public_url,
        auth_file: auth_file.clone(),
        password_hash,
        read_only: ctx.globals.read_only || args.value("readOnly").to_bool(),
        allow_destructive: ctx.globals.allow_destructive
            || args.value("allowDestructive").to_bool(),
        tls_certificate,
        tls_key,
        allowed_origins: list_argument(args, "allowedOrigin"),
        allowed_hosts: list_argument(args, "allowedHost"),
        ..RemoteOptions::default()
    };

    ctx.serving = true;
    if let Ok(nb) = ctx.notebook() {
        nb.index();
    }

    let Some(ip) = host_address_to_ip(&address) else {
        return fail_run(
            &ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_listen",
                tr!("brulion::cli", "--listen takes an IP address"),
            )
            .detail("listen", listen),
            streams,
        );
    };
    let listener = match TcpListener::bind(SocketAddr::new(ip, options.port)) {
        Ok(l) => l,
        Err(err) => {
            return fail_run(
                &ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    format_cannot_listen(&address, options.port, &err.to_string()),
                ),
                streams,
            );
        }
    };
    let bound_port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(err) => {
            return fail_run(
                &ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    format_cannot_listen(&address, options.port, &err.to_string()),
                ),
                streams,
            );
        }
    };

    let err_globals = ctx.globals.clone();
    let vault_root = ctx.vault_root().to_owned();
    let stop = ctx.stop_signal();
    let on_listening = ctx.take_on_listening();
    let clock = host_clock(&ctx);
    let read_only = options.read_only;
    let allow_destructive = options.allow_destructive;

    let log_buf: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let log_sink_buf = Rc::clone(&log_buf);
    let tls_config: SharedTlsConfig = Rc::new(RefCell::new(None));
    let mut server = RemoteMcpServer::with_seams(
        Box::new(DispatcherBackend::new(ctx)),
        options,
        fs,
        clock.clone(),
    );
    server.set_tls_loader(Box::new(RustlsTlsLoader::new(Rc::clone(&tls_config))));
    server.set_log(Box::new(move |line| {
        log_sink_buf.borrow_mut().push(line.to_owned());
    }));

    if let Err(err) = server.start(bound_port) {
        drain_logs(&log_buf, streams.stderr);
        return fail_run_with_vault(
            &err_globals,
            &vault_root,
            command,
            CliError::new(EXIT_UNAVAILABLE, "cannot_serve", err),
            streams,
        );
    }

    let tls_enabled = server.is_tls();
    if tls_enabled && tls_config.borrow().is_none() {
        drain_logs(&log_buf, streams.stderr);
        return fail_run_with_vault(
            &err_globals,
            &vault_root,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!(
                    "brulion::cli",
                    "TLS was requested but no TLS configuration was loaded"
                ),
            ),
            streams,
        );
    }

    let mut result = Object::new();
    result.insert("endpoint", server.endpoint());
    result.insert("port", i64::from(server.port()));
    result.insert("address", address.to_string());
    result.insert("tls", tls_enabled);
    result.insert("readOnly", read_only);
    result.insert("allowDestructive", allow_destructive);
    result.insert("authFile", auth_file.as_str());

    let mut started = Object::new();
    started.insert("ok", true);
    started.insert("command", command.def.id);
    started.insert("vault", vault_root.as_str());
    started.insert("result", result);
    started.insert("warnings", Value::Array(Vec::new()));

    let line = format!(
        "{}\n",
        to_json(&Value::Object(started), JsonFormat::Compact)
    );
    let _ = streams.stdout.write_all(line.as_bytes());
    let _ = streams.stdout.flush();

    let tls_note = if tls_enabled { ", HTTPS" } else { "" };
    let ro_note = if read_only { ", read-only" } else { "" };
    write_log_line(
        streams.stderr,
        &format!(
            "serving {vault_root} at {} (listening on {address} port {}{tls_note}{ro_note})",
            server.endpoint(),
            server.port(),
        ),
    );
    drain_logs(&log_buf, streams.stderr);

    if let Some(hook) = on_listening {
        hook(bound_port);
    }

    run_mcp_tcp_loop(
        listener,
        &mut server,
        tls_enabled,
        &tls_config,
        &clock,
        stop.as_ref(),
        &log_buf,
        streams.stderr,
    );
    0
}

#[allow(clippy::too_many_arguments)]
fn run_mcp_tcp_loop(
    listener: TcpListener,
    server: &mut RemoteMcpServer,
    tls_enabled: bool,
    tls_config: &SharedTlsConfig,
    clock: &ClockHandle,
    stop: Option<&Arc<AtomicBool>>,
    log_buf: &Rc<RefCell<Vec<String>>>,
    stderr: &mut dyn Write,
) {
    let _ = listener.set_nonblocking(true);
    let mut conns: HashMap<ConnId, PeerStream> = HashMap::new();
    let mut next_conn: ConnId = 1;
    let mut buf = [0u8; 16384];
    let mut last_maintain = clock.monotonic_ms();

    loop {
        if stop.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            break;
        }
        let mut did_work = false;

        loop {
            match listener.accept() {
                Ok((stream, peer)) => {
                    let _ = stream.set_nonblocking(true);
                    let peer_stream = if tls_enabled {
                        let Some(cfg) = tls_config.borrow().clone() else {
                            // Never downgrade to plaintext when TLS is requested.
                            let _ = stream.shutdown(Shutdown::Both);
                            continue;
                        };
                        match PeerStream::tls(cfg, stream) {
                            Ok(s) => s,
                            Err(_) => continue,
                        }
                    } else {
                        PeerStream::plain(stream)
                    };
                    let id = next_conn;
                    next_conn += 1;
                    let peer_addr = HostAddress::parse(&peer.ip().to_string());
                    conns.insert(id, peer_stream);
                    server.accept(id, peer_addr, peer.port(), clock.monotonic_ms());
                    did_work = true;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }

        let ids: Vec<ConnId> = conns.keys().copied().collect();
        for id in ids {
            let mut closed = false;
            for _ in 0..4 {
                let read_res = match conns.get_mut(&id) {
                    Some(stream) => stream.read(&mut buf),
                    None => break,
                };
                match read_res {
                    Ok(0) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                    Ok(n) => {
                        server.receive(id, &buf[..n], clock.monotonic_ms());
                        did_work = true;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                }
            }
            if closed {
                conns.remove(&id);
                server.disconnect(id);
            }
        }

        let now_mono = clock.monotonic_ms();
        server.poll(now_mono);
        if now_mono.saturating_sub(last_maintain) >= MCP_MAINTENANCE_INTERVAL_MS {
            server.maintain();
            last_maintain = now_mono;
        }

        for action in server.take_transport_actions() {
            match action {
                RemoteTransportAction::Write { conn, bytes } => {
                    did_work = true;
                    let ok = conns
                        .get_mut(&conn)
                        .is_some_and(|stream| stream.write_all_nonblocking(&bytes));
                    if !ok {
                        if let Some(stream) = conns.remove(&conn) {
                            stream.abort();
                        }
                        server.disconnect(conn);
                    }
                }
                RemoteTransportAction::Disconnect { conn } => {
                    did_work = true;
                    if let Some(stream) = conns.remove(&conn) {
                        stream.shutdown_graceful();
                    }
                    server.disconnect(conn);
                }
                RemoteTransportAction::Abort { conn } => {
                    did_work = true;
                    if let Some(stream) = conns.remove(&conn) {
                        stream.abort();
                    }
                    server.disconnect(conn);
                }
                RemoteTransportAction::FetchMetadata {
                    reply,
                    pending_id,
                    url,
                    lang,
                    cors,
                } => {
                    did_work = true;
                    let res = NoMetadataFetcher.fetch(&url);
                    server.complete_metadata(
                        reply,
                        &pending_id,
                        res,
                        &lang,
                        &cors,
                        clock.monotonic_ms(),
                    );
                }
                RemoteTransportAction::Log(_) => {}
            }
        }

        drain_logs(log_buf, stderr);

        if !did_work {
            thread::sleep(Duration::from_millis(10));
        }
    }

    drain_logs(log_buf, stderr);
}

// ---- `acp serve` daemon entrypoint --------------------------------------------------------------

/// `acp serve --nextcloud`'s sync bookkeeping in the device's state folder (its own file: the
/// notebook's `store.json` belongs to the notebook the server keeps open).
const SYNC_STORE_FILE_NAME: &str = "acp-nextcloud-sync.json";

/// [`SyncHook`] over [`HostSync`] with the real Nextcloud runner: finished passes come back over
/// `results` and are delivered on the server's loop ([`SyncHook::poll`]); a turn waits for the
/// pass started before it (its ticket is released when that pass ends).
struct HostSyncAdapter {
    sync: HostSync,
    results: std::sync::mpsc::Receiver<SyncOutcomeReport>,
    done_tickets: Rc<RefCell<Vec<SyncTicket>>>,
    last_ticket: SyncTicket,
}

impl SyncHook for HostSyncAdapter {
    fn status(&self) -> Object {
        self.sync.status()
    }

    fn sync_before_turn(&mut self) -> Option<SyncTicket> {
        self.last_ticket += 1;
        let ticket = self.last_ticket;
        let done = Rc::clone(&self.done_tickets);
        self.sync
            .sync_now(Some(Box::new(move |_ok| done.borrow_mut().push(ticket))));
        Some(ticket)
    }

    fn sync_after_turn(&mut self) {
        self.sync.sync_now(None);
    }

    fn changed(&mut self) {
        self.sync.changed();
    }

    fn poll(&mut self) -> Vec<SyncTicket> {
        while let Ok(report) = self.results.try_recv() {
            self.sync.on_finished(&report);
        }
        self.sync.poll();
        std::mem::take(&mut *self.done_tickets.borrow_mut())
    }
}

fn read_secret_file(fs: &dyn StateFs, path: &str) -> Result<String, String> {
    let bytes = fs.read(path)?;
    let limit = bytes.len().min(4096);
    let mut secret = from_utf8(&bytes[..limit]);
    while secret.ends_with('\n') || secret.ends_with('\r') {
        secret.pop();
    }
    Ok(secret)
}

fn build_tailnet_pair_trust(
    owner_login: &str,
    users: Vec<String>,
    behind_serve: bool,
    loopback_only: bool,
    this_node: String,
    mut whois: Box<dyn WhoisLookup>,
) -> (PairTrustChecker, Vec<String>) {
    let trust = TailnetTrust::new(
        owner_login,
        TailnetTrustOptions {
            users,
            behind_serve,
            loopback_only,
            this_node,
        },
    );
    let allowed = trust.allowed_logins().to_vec();
    let checker: PairTrustChecker =
        Box::new(move |request| PairTrustOp::Ready(trust.check(request, Some(whois.as_mut()))));
    (checker, allowed)
}

/// Watches the standard input for its end. Answers the flag that is set then, and one to set once
/// the server looks at the first: until that the process ends by itself, nothing being served yet.
fn watch_for_eof() -> (Arc<AtomicBool>, Arc<AtomicBool>) {
    let stop = Arc::new(AtomicBool::new(false));
    let is_serving = Arc::new(AtomicBool::new(false));
    let flags = (Arc::clone(&stop), Arc::clone(&is_serving));
    thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut sink = [0u8; 256];
        while let Ok(n) = stdin.read(&mut sink) {
            if n == 0 {
                break;
            }
        }
        stop.store(true, Ordering::SeqCst);
        if !is_serving.load(Ordering::SeqCst) {
            std::process::exit(0);
        }
    });
    flags
}

/// Starts `brulion-cli acp serve`: validates options and agents, opens the notebook, binds TCP,
/// starts [`AcpHost`], prints the startup JSON line, and runs the non-blocking HTTP loop until
/// stopped.
pub(crate) fn serve_acp_host(
    ctx: &mut Context,
    command: &'static Command,
    args: &Object,
    streams: &mut Streams<'_>,
) -> i32 {
    ctx.serving = true;
    // (From the start: reading a large notebook takes a while, and whoever started it may be gone.)
    let eof_stop =
        (ctx.stop_signal().is_none() && args.value("stopOnEof").to_bool()).then(watch_for_eof);
    let mut options = AcpHostOptions {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        ..AcpHostOptions::default()
    };

    if let Some(token) = ctx
        .env(SHARE_TOKEN_VARIABLE)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        options.app_token = token;
        options.app_socket = ctx
            .env(SOCKET_VARIABLE)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
    }
    options.own_token = ctx
        .env(OWN_APP_TOKEN_VARIABLE)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();

    if let Err(err) = ctx.resolve_vault() {
        return fail_run(ctx, command, err, streams);
    }

    let tailnet = args.value("tailscale").to_bool();
    let behind_serve = args.value("tailscaleServe").to_bool();
    if tailnet && behind_serve {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_tailscale",
                tr!(
                    "brulion::cli",
                    "--tailscale and --tailscale-serve exclude each other"
                ),
            ),
            streams,
        );
    }

    let listen_raw = args.value("listen").to_qstring();
    let listen_given = !listen_raw.trim().is_empty();
    let listen = if listen_given {
        listen_raw.trim()
    } else {
        "127.0.0.1"
    };
    let address = match parse_host_listen(listen) {
        Ok(addr) => addr,
        Err(msg) => {
            return fail_run(
                ctx,
                command,
                CliError::new(EXIT_USAGE, "bad_listen", msg).detail("listen", listen),
                streams,
            );
        }
    };
    options.address = address.clone();

    let Some(port) = parse_int_arg(args.value("port"), i64::from(ACP_DEFAULT_PORT))
        .and_then(|p| u16::try_from(p).ok())
    else {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_port",
                tr!("brulion::cli", "--port takes 0 … 65535"),
            ),
            streams,
        );
    };
    options.port = port;
    options.public_url = args.value("publicUrl").to_qstring();
    let tls_cert_raw = args.value("tlsCert").to_qstring();
    let tls_key_raw = args.value("tlsKey").to_qstring();
    options.tls_certificate = if tls_cert_raw.trim().is_empty() {
        String::new()
    } else {
        ctx.expand_home(tls_cert_raw.trim())
    };
    options.tls_key = if tls_key_raw.trim().is_empty() {
        String::new()
    } else {
        ctx.expand_home(tls_key_raw.trim())
    };
    options.allowed_hosts = list_argument(args, "allowedHost");
    options.allowed_origins = list_argument(args, "allowedOrigin");
    options.tools = !args.value("noTools").to_bool();
    options.app_tools = !args.value("noAppTools").to_bool();
    options.tools_program = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ctx.program.clone());
    options.host_name = ctx
        .env("HOSTNAME")
        .or_else(|| ctx.env("COMPUTERNAME"))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "localhost".to_owned());
    options.runtime_dir = ctx
        .env("XDG_RUNTIME_DIR")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| std::env::temp_dir().to_string_lossy().into_owned());

    let wait_val = args.value("questionWait");
    if !wait_val.is_undefined() {
        let Some(seconds) =
            parse_int_arg(wait_val, -1).filter(|s| (0..=MAX_QUESTION_WAIT_SECONDS).contains(s))
        else {
            return fail_run(
                ctx,
                command,
                CliError::new(
                    EXIT_USAGE,
                    "bad_question_wait",
                    tr!("brulion::cli", "--question-wait takes 0 … 604800 seconds"),
                ),
                streams,
            );
        };
        options.question_wait_ms = seconds * 1000;
    }

    options.allow_http = args.value("allowHttp").to_bool();
    let projects_raw = args.value("projects").to_qstring();
    if !projects_raw.trim().is_empty() {
        let expanded = ctx.expand_home(projects_raw.trim());
        options.projects_file = clean_path(&ctx.absolute_file_path(&expanded));
    }

    let std_state_fs = StdStateFs::new();
    let agents_raw = args.value("agents").to_qstring();
    if !agents_raw.trim().is_empty() {
        let expanded = ctx.expand_home(agents_raw.trim());
        options.agents_file = clean_path(&ctx.absolute_file_path(&expanded));
    }
    // Read here for the refusal of a bad agent; the server reads the file again as it changes.
    let loaded = parse_host_agents(&args.value("agent").to_qstring()).and_then(|inline| {
        let all = load_host_agents(&options.agents_file, &inline, &std_state_fs)?;
        Ok((inline, all))
    });
    let agents = match loaded {
        Ok((inline, all)) => {
            // A pipe (`--agents <(...)`) gives its list once: those agents stay as they are.
            if options.agents_file.is_empty()
                || std::path::Path::new(&options.agents_file).is_file()
            {
                options.agents = inline;
            } else {
                options.agents = all.clone();
                options.agents_file.clear();
            }
            all
        }
        Err(msg) => {
            return fail_run(
                ctx,
                command,
                CliError::new(EXIT_USAGE, "bad_agent", msg),
                streams,
            );
        }
    };
    let state_file = match host_state_file(ctx, args) {
        Ok(f) => f,
        Err(err) => return fail_run(ctx, command, err, streams),
    };
    options.state_file = state_file.clone();

    let no_tailnet_trust = args.value("noTailnetTrust").to_bool();
    let tailnet_users = list_argument(args, "tailnetUser");
    let mut tailnet_status: Option<TailscaleStatus> = None;
    let mut tailnet_dns = String::new();
    if tailnet || behind_serve {
        if behind_serve && listen_given && !address.is_loopback() {
            return fail_run(
                ctx,
                command,
                CliError::new(
                    EXIT_USAGE,
                    "bad_listen",
                    tr!(
                        "brulion::cli",
                        "--tailscale-serve listens on this computer only (127.0.0.1)"
                    ),
                ),
                streams,
            );
        }
        match probe_tailscale(ctx) {
            Ok(ts) => {
                let dns = ts.dns_name.trim().trim_end_matches('.').to_owned();
                if behind_serve && options.public_url.trim().is_empty() && !dns.is_empty() {
                    options.public_url = format!("https://{dns}");
                }
                if !dns.is_empty() && options.public_host.is_empty() {
                    options.public_host = dns.clone();
                }
                if tailnet && !listen_given {
                    if let Some(ipv4) = ts.ipv4() {
                        options.address = HostAddress::parse(&ipv4.to_string());
                    } else {
                        return fail_run(
                            ctx,
                            command,
                            CliError::new(
                                EXIT_UNAVAILABLE,
                                "no_tailscale",
                                tr!(
                                    "brulion::cli",
                                    "Tailscale is not usable here: %1",
                                    "no Tailscale IPv4 address"
                                ),
                            ),
                            streams,
                        );
                    }
                }
                tailnet_dns = dns;
                tailnet_status = Some(ts);
            }
            Err(why) => {
                return fail_run(
                    ctx,
                    command,
                    CliError::new(
                        EXIT_UNAVAILABLE,
                        "no_tailscale",
                        tr!("brulion::cli", "Tailscale is not usable here: %1", &why),
                    ),
                    streams,
                );
            }
        }
    } else if !args.value("tailnetUser").to_qstring().trim().is_empty() {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_tailscale",
                tr!(
                    "brulion::cli",
                    "--tailnet-user needs --tailscale or --tailscale-serve"
                ),
            ),
            streams,
        );
    }

    let has_app_link = !options.app_socket.is_empty() && !options.app_token.is_empty();
    if agents.is_empty() && !has_app_link {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!(
                    "brulion::cli",
                    "No agent: give one with --agent (or --agents)"
                ),
            ),
            streams,
        );
    }
    if options.tls_certificate.is_empty() != options.tls_key.is_empty() {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!("brulion::cli", "--tls-cert and --tls-key go together"),
            ),
            streams,
        );
    }
    if options.public_url.trim().is_empty() && is_any_address(&options.address) {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!(
                    "brulion::cli",
                    "--public-url is needed when the server listens on all addresses"
                ),
            ),
            streams,
        );
    }

    match ctx.notebook() {
        Ok(nb) => {
            nb.index();
        }
        Err(err) => return fail_run(ctx, command, err, streams),
    }

    let clock = host_clock(ctx);
    let log_buf: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let mut sync_hook: Option<Box<dyn SyncHook>> = None;
    let nextcloud = args.value("nextcloud").to_qstring();
    if !nextcloud.trim().is_empty() {
        let mut sync_opts = HostSyncOptions {
            server: nextcloud.trim().to_owned(),
            user: args.value("nextcloudUser").to_qstring(),
            folder: args.value("nextcloudFolder").to_qstring(),
            device: args.value("deviceName").to_qstring().trim().to_owned(),
            ..HostSyncOptions::default()
        };
        if sync_opts.device.is_empty() {
            sync_opts.device = options.host_name.clone();
        }
        let interval_val = args.value("syncInterval");
        if !interval_val.is_undefined()
            && let Some(secs) = parse_int_arg(interval_val, 300)
        {
            sync_opts.interval_seconds = i32::try_from(secs).unwrap_or(300);
        }
        let pw_file = args.value("nextcloudPasswordFile").to_qstring();
        if !pw_file.is_empty() {
            match read_secret_file(&std_state_fs, &pw_file) {
                Ok(secret) => sync_opts.password = secret,
                Err(err) => {
                    return fail_run(
                        ctx,
                        command,
                        CliError::new(
                            EXIT_UNAVAILABLE,
                            "cannot_read",
                            tr!("brulion::cli", "Cannot read %1: %2", pw_file, err),
                        ),
                        streams,
                    );
                }
            }
        }
        let mut sync = HostSync::new(sync_opts, clock.clone());
        let state = ctx.state_dir();
        let pass = NextcloudPass {
            vault_root: ctx.vault_root().to_owned(),
            dav_url: sync.dav_url().to_owned(),
            user: sync.options().user.trim().to_owned(),
            password: sync.options().password.clone(),
            device: sync.device_name().to_owned(),
            // The pass's own bookkeeping: the notebook's LocalStore is the open notebook's.
            store_path: if state.is_empty() {
                String::new()
            } else {
                dir_file_path(&state, SYNC_STORE_FILE_NAME)
            },
        };
        let sync_log = Rc::clone(&log_buf);
        sync.set_log(Box::new(move |line| {
            sync_log.borrow_mut().push(line.to_owned());
        }));
        let (results_tx, results) = std::sync::mpsc::channel();
        if let Err(err) = sync.start(Box::new(NextcloudSyncRunner::new(pass, results_tx))) {
            return fail_run(
                ctx,
                command,
                CliError::new(EXIT_USAGE, "bad_sync", err),
                streams,
            );
        }
        sync_hook = Some(Box::new(HostSyncAdapter {
            sync,
            results,
            done_tickets: Rc::new(RefCell::new(Vec::new())),
            last_ticket: 0,
        }));
    }

    let Some(ip) = host_address_to_ip(&options.address) else {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_listen",
                tr!("brulion::cli", "--listen takes an IP address"),
            )
            .detail("listen", listen),
            streams,
        );
    };
    let listener = match TcpListener::bind(SocketAddr::new(ip, options.port)) {
        Ok(l) => l,
        Err(err) => {
            return fail_run(
                ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    format_cannot_listen(&options.address, options.port, &err.to_string()),
                ),
                streams,
            );
        }
    };
    let bound_port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(err) => {
            return fail_run(
                ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    format_cannot_listen(&options.address, options.port, &err.to_string()),
                ),
                streams,
            );
        }
    };

    let listen_address = options.address.clone();
    let loopback_only = options.address.is_loopback();
    let tools_enabled = options.tools;
    let app_socket_path = options.app_socket.clone();
    let app_chats_enabled = !app_socket_path.is_empty();
    let sync_enabled = sync_hook.is_some();
    let projects_file = options.projects_file.clone();
    let vault_root = ctx.vault_root().to_owned();

    let (proc_tx, proc_rx) = std::sync::mpsc::channel::<ProcEvent>();
    let log_sink_buf = Rc::clone(&log_buf);
    let tls_config: SharedTlsConfig = Rc::new(RefCell::new(None));
    let mut host = AcpHost::new(vault_root.as_str(), options, std_fs(), clock);
    host.set_tls_loader(Box::new(RustlsTlsLoader::new(Rc::clone(&tls_config))));
    host.set_log(Box::new(move |line| {
        log_sink_buf.borrow_mut().push(line.to_owned());
    }));
    host.set_agent_spawner(Box::new(StdAgentSpawner::new(proc_tx.clone())));
    host.set_command_spawner(Box::new(StdCommandSpawner::new(proc_tx.clone())));
    host.set_pty_factory(Box::new(StdPtyFactory::new(proc_tx)));
    host.set_git(Box::new(StdGitBackend));
    host.set_sync(sync_hook);

    let mut tailnet_info: Option<Object> = None;
    if let Some(ref ts) = tailnet_status {
        let trust_enabled = !no_tailnet_trust;
        let allowed_users = if trust_enabled {
            let (checker, allowed) = build_tailnet_pair_trust(
                &ts.login,
                tailnet_users,
                behind_serve,
                loopback_only,
                tailnet_dns.clone(),
                Box::new(build_tailscale_whois(ctx)),
            );
            host.set_pair_trust(checker);
            allowed
        } else {
            Vec::new()
        };
        let mut info = Object::new();
        info.insert("name", tailnet_dns.as_str());
        info.insert("login", ts.login.as_str());
        info.insert("serve", behind_serve);
        info.insert("trust", trust_enabled);
        info.insert(
            "users",
            Value::Array(
                allowed_users
                    .iter()
                    .map(|u| Value::from(u.as_str()))
                    .collect(),
            ),
        );
        tailnet_info = Some(info);
    }

    if let Err(err) = host.start(bound_port) {
        drain_logs(&log_buf, streams.stderr);
        return fail_run(
            ctx,
            command,
            CliError::new(EXIT_UNAVAILABLE, "cannot_serve", err),
            streams,
        );
    }

    let tls_enabled = host.is_tls();
    if tls_enabled && tls_config.borrow().is_none() {
        drain_logs(&log_buf, streams.stderr);
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_UNAVAILABLE,
                "cannot_serve",
                tr!(
                    "brulion::cli",
                    "TLS was requested but no TLS configuration was loaded"
                ),
            ),
            streams,
        );
    }

    let started = host_started_envelope(
        command.def.id,
        &vault_root,
        &host,
        &listen_address,
        &agents,
        tools_enabled,
        app_chats_enabled,
        sync_enabled,
        &projects_file,
        tailnet_info.as_ref(),
        &state_file,
    );
    let line = format!(
        "{}\n",
        to_json(&Value::Object(started), JsonFormat::Compact)
    );
    let _ = streams.stdout.write_all(line.as_bytes());
    let _ = streams.stdout.flush();

    let tls_note = if tls_enabled { ", HTTPS" } else { "" };
    let sync_note = if sync_enabled {
        ", synced with Nextcloud"
    } else {
        ""
    };
    write_log_line(
        streams.stderr,
        &format!(
            "serving {vault_root} at {} (listening on {listen_address} port {}{tls_note}{sync_note})",
            host.public_url(),
            host.port(),
        ),
    );
    drain_logs(&log_buf, streams.stderr);

    ctx.notify_listening(bound_port);

    let stop = match ctx.stop_signal() {
        Some(flag) => Some(flag),
        None => eof_stop.map(|(stop, is_serving)| {
            is_serving.store(true, Ordering::SeqCst);
            stop
        }),
    };

    run_acp_tcp_loop(
        listener,
        &mut host,
        tls_enabled,
        &tls_config,
        app_socket_path,
        &proc_rx,
        stop.as_ref(),
        &log_buf,
        streams.stderr,
    );
    0
}

#[allow(clippy::too_many_arguments)]
fn run_acp_tcp_loop(
    listener: TcpListener,
    host: &mut AcpHost,
    tls_enabled: bool,
    tls_config: &SharedTlsConfig,
    app_socket_path: String,
    proc_rx: &std::sync::mpsc::Receiver<ProcEvent>,
    stop: Option<&Arc<AtomicBool>>,
    log_buf: &Rc<RefCell<Vec<String>>>,
    stderr: &mut dyn Write,
) {
    let _ = listener.set_nonblocking(true);
    let mut conns: HashMap<ConnId, PeerStream> = HashMap::new();
    let mut next_conn: ConnId = 1;
    let mut buf = [0u8; 16384];
    let mut app_bridge = AppSocketBridge::new(app_socket_path);

    loop {
        if stop.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            break;
        }
        let mut did_work = false;

        if app_bridge.pump(host) {
            did_work = true;
        }
        if drain_proc_events(proc_rx, host) {
            did_work = true;
        }

        loop {
            match listener.accept() {
                Ok((stream, peer)) => {
                    let _ = stream.set_nonblocking(true);
                    let peer_stream = if tls_enabled {
                        let Some(cfg) = tls_config.borrow().clone() else {
                            // Never downgrade to plaintext when TLS is requested.
                            let _ = stream.shutdown(Shutdown::Both);
                            continue;
                        };
                        match PeerStream::tls(cfg, stream) {
                            Ok(s) => s,
                            Err(_) => continue,
                        }
                    } else {
                        PeerStream::plain(stream)
                    };
                    let id = next_conn;
                    next_conn += 1;
                    let peer_addr = HostAddress::parse(&peer.ip().to_string());
                    conns.insert(id, peer_stream);
                    host.accept(id, peer_addr, peer.port());
                    did_work = true;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }

        let ids: Vec<ConnId> = conns.keys().copied().collect();
        for id in ids {
            let mut closed = false;
            for _ in 0..4 {
                let read_res = match conns.get_mut(&id) {
                    Some(stream) => stream.read(&mut buf),
                    None => break,
                };
                match read_res {
                    Ok(0) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                    Ok(n) => {
                        host.receive(id, &buf[..n]);
                        did_work = true;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                }
            }
            if closed {
                conns.remove(&id);
                host.disconnect(id);
            }
        }

        host.poll();
        if app_bridge.pump(host) {
            did_work = true;
        }

        for action in host.take_actions() {
            match action {
                HostTransportAction::Write { conn, bytes } => {
                    did_work = true;
                    let ok = conns
                        .get_mut(&conn)
                        .is_some_and(|stream| stream.write_all_nonblocking(&bytes));
                    if !ok {
                        if let Some(stream) = conns.remove(&conn) {
                            stream.abort();
                        }
                        host.disconnect(conn);
                    }
                }
                HostTransportAction::Close { conn } => {
                    did_work = true;
                    if let Some(stream) = conns.remove(&conn) {
                        stream.shutdown_graceful();
                    }
                    host.disconnect(conn);
                }
                HostTransportAction::Abort { conn } => {
                    did_work = true;
                    if let Some(stream) = conns.remove(&conn) {
                        stream.abort();
                    }
                    host.disconnect(conn);
                }
            }
        }

        drain_logs(log_buf, stderr);

        if !did_work {
            thread::sleep(Duration::from_millis(10));
        }
    }

    drain_logs(log_buf, stderr);
}

// ---- `acp agent` stdio entrypoint ---------------------------------------------------------------

fn open_agent_notebook(ctx: &mut Context) -> Result<AgentNotebook, String> {
    ctx.resolve_vault().map_err(|e| e.message)?;
    let root = ctx.vault_root().to_owned();
    let state_dir = ctx.state_dir();
    let clock: Arc<dyn VaultClock> = match parse_fixed_now(&ctx.globals.now)
        .and_then(|fixed| TimeZone::system().to_timestamp(fixed).ok())
    {
        Some(ts) => Arc::new(FixedAgentVaultClock {
            now_ms: ts.as_millisecond(),
        }),
        None => Arc::new(VaultSystemClock),
    };
    let mut vault = Vault::new(&root, &state_dir, Arc::new(StdFs::new()), clock);
    vault.open()?;
    let config = dialect_config(vault.config());
    let mut index = VaultIndex::new(config);
    // Before any note is read: reminders and task clocks are local wall-clock times (the zone
    // of both clocks above).
    index.set_time_zone(TimeZone::system());
    for file in vault.files() {
        let text = if brulion_index::reads_text(&file.path) {
            vault.read_text(&file.path).unwrap_or_default()
        } else {
            String::new()
        };
        index.update(&file.path, &text);
    }
    vault.take_events();
    Ok(AgentNotebook {
        vault: Rc::new(RefCell::new(vault)),
        index: Rc::new(RefCell::new(index)),
        root,
    })
}

fn settings_for_agent(ctx: &Context) -> QSettings {
    let mut settings = QSettings::new();
    for key in ["ai/provider", "ai/model", "ai/localModel", "ai/baseUrl"] {
        let val = ctx.settings_value(key);
        if !val.is_empty() {
            settings.set(key, SettingsValue::String(val));
        }
    }
    settings
}

fn tauri_ai_settings_of_app(ctx: &Context) -> Option<AiSettings> {
    let path = ctx.tauri_shell_state_path()?;
    let bytes = std::fs::read(&path).ok()?;
    ai_settings_from_shell_state_json(&bytes)
}

/// Starts `brulion-cli acp agent`: runs Brulion's built-in AI assistant over ACP JSON-RPC on
/// `streams.stdin` and `streams.stdout`, logging diagnostics to `streams.stderr`.
pub(crate) fn serve_acp_agent(
    ctx: &mut Context,
    _command: &'static Command,
    _args: &Object,
    streams: &mut Streams<'_>,
) -> i32 {
    ctx.serving = true;
    let (notebook, problem) = match open_agent_notebook(ctx) {
        Ok(nb) => (Some(nb), String::new()),
        Err(why) => (None, why),
    };

    let qsettings = settings_for_agent(ctx);
    let app_data_dir = if ctx.env("XDG_DATA_HOME").is_some_and(|v| !v.is_empty())
        || ctx.env("HOME").is_some_and(|v| !v.is_empty())
        || ctx.env("APPDATA").is_some_and(|v| !v.is_empty())
        || ctx.env("USERPROFILE").is_some_and(|v| !v.is_empty())
    {
        ctx.app_data_dir()
    } else {
        String::new()
    };
    let ai = if !qsettings.is_empty() {
        ai_settings_of_app(&qsettings, &app_data_dir, &StdStateFs::new())
    } else if let Some(tauri_ai) = tauri_ai_settings_of_app(ctx) {
        tauri_ai
    } else {
        ai_settings_of_app(&qsettings, &app_data_dir, &StdStateFs::new())
    };
    let ai_problem = ai_problem_for_cli(&ai);

    let mut options = AcpAgentOptions {
        ai,
        ai_problem,
        language: ui_language(&ctx.language()).to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        ..AcpAgentOptions::default()
    };
    if !ctx.globals.now.is_empty() {
        let fixed = ctx.now().datetime;
        options.now = Some(Rc::new(move || fixed));
    }

    let posts: Rc<RefCell<VecDeque<Task>>> = Rc::new(RefCell::new(VecDeque::new()));
    let post_queue = Rc::clone(&posts);
    let post: Post = Rc::new(move |task| {
        post_queue.borrow_mut().push_back(task);
    });
    let transport = match ctx.http_client() {
        Some(http) => Transport::Plain(http),
        None => Transport::None,
    };
    let ai_client = AiClient::new(transport, post);

    let out_buf: Rc<RefCell<Vec<Vec<u8>>>> = Rc::new(RefCell::new(Vec::new()));
    let out_sink_buf = Rc::clone(&out_buf);
    let send: LineSink = Box::new(move |bytes| {
        out_sink_buf.borrow_mut().push(bytes.to_vec());
    });

    let log_buf: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let log_sink_buf = Rc::clone(&log_buf);

    let has_notebook = notebook.is_some();
    let provider = options.ai.provider.clone();
    let model = options.ai.model.clone();
    let ai_problem_log = options.ai_problem.clone();

    let mut agent = AcpAgent::new(notebook, problem.as_str(), options, ai_client, send);
    agent.set_log(Box::new(move |line| {
        log_sink_buf.borrow_mut().push(line.to_owned());
    }));

    if has_notebook {
        let model_suffix = if model.is_empty() {
            String::new()
        } else {
            format!(" ({model})")
        };
        write_log_line(
            streams.stderr,
            &format!(
                "Brulion's assistant for {}, asking {provider}{model_suffix}",
                ctx.vault_root(),
            ),
        );
    } else {
        write_log_line(streams.stderr, &format!("no notebook: {problem}"));
    }
    if !ai_problem_log.is_empty() {
        write_log_line(streams.stderr, &ai_problem_log);
    }

    let flush_out = |buf: &Rc<RefCell<Vec<Vec<u8>>>>, stdout: &mut dyn Write| {
        let chunks: Vec<Vec<u8>> = buf.borrow_mut().drain(..).collect();
        for chunk in chunks {
            let _ = stdout.write_all(&chunk);
        }
        let _ = stdout.flush();
    };

    let mut line = Vec::new();
    loop {
        line.clear();
        match streams.stdin.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {
                agent.received(&line);
                loop {
                    let mut progressed = false;
                    while let Some(task) = posts.borrow_mut().pop_front() {
                        task();
                        progressed = true;
                    }
                    if ctx.step_http() {
                        progressed = true;
                    }
                    agent.poll();
                    if !progressed && posts.borrow().is_empty() {
                        break;
                    }
                }
                flush_out(&out_buf, streams.stdout);
                drain_logs(&log_buf, streams.stderr);
            }
            Err(_) => break,
        }
    }

    agent.closed();
    flush_out(&out_buf, streams.stdout);
    drain_logs(&log_buf, streams.stderr);
    0
}

// ---- `app hooks serve` daemon entrypoint --------------------------------------------------------

struct IpcHookAppClient {
    #[cfg(unix)]
    client: brulion_ipc::transport::ControlClient,
    #[cfg(windows)]
    client: brulion_ipc::windows_transport::ControlClient,
    connected: bool,
}

impl std::fmt::Debug for IpcHookAppClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IpcHookAppClient")
            .field("connected", &self.connected)
            .finish_non_exhaustive()
    }
}

impl IpcHookAppClient {
    fn new(control_key: &str, token: &str, ctx: &Context) -> Self {
        #[cfg(unix)]
        let mut client =
            brulion_ipc::transport::ControlClient::with_environment(control_key, |name| {
                ctx.env(name)
            });
        #[cfg(windows)]
        let mut client =
            brulion_ipc::windows_transport::ControlClient::with_environment(control_key, |name| {
                ctx.env(name)
            });
        #[cfg(any(unix, windows))]
        {
            client.set_identity(token, "webhooks");
            Self {
                client,
                connected: false,
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (control_key, token, ctx);
            Self { connected: false }
        }
    }

    fn ensure_connected(&mut self) -> Result<(), String> {
        if self.connected {
            return Ok(());
        }
        #[cfg(any(unix, windows))]
        {
            if !self.client.connect(Duration::from_millis(2000)) {
                let why = self.client.error_string();
                return Err(if why.is_empty() {
                    tr!("brulion::cli", "nothing listens")
                } else {
                    why.to_owned()
                });
            }
            self.connected = true;
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err("IPC transport is not available on this platform".to_owned())
        }
    }
}

impl HookAppClient for IpcHookAppClient {
    fn call(&mut self, method: &str, params: &Object) -> Result<Object, String> {
        self.ensure_connected()?;
        #[cfg(any(unix, windows))]
        {
            let mut resp = self.client.call(method, params, Duration::from_secs(10));
            if resp.transport_error && method != "hello" {
                self.connected = false;
                if self.ensure_connected().is_ok() {
                    resp = self.client.call(method, params, Duration::from_secs(10));
                }
            }
            if resp.ok {
                return Ok(resp.result.to_object());
            }
            if resp.transport_error {
                self.connected = false;
            }
            let message = if !resp.message.is_empty() {
                resp.message
            } else if !resp.code.is_empty() {
                resp.code
            } else {
                "IPC request failed".to_owned()
            };
            Err(message)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (method, params);
            Err("IPC transport is not available on this platform".to_owned())
        }
    }
}

/// Starts `brulion-cli app hooks serve`: validates options and the app's `GrantScope::Hook` grant,
/// binds TCP, prints the startup JSON line, and serves `POST /…/hooks/<token>` via [`HookRelay`].
pub(crate) fn serve_app_hooks(
    ctx: &mut Context,
    command: &'static Command,
    args: &Object,
    streams: &mut Streams<'_>,
) -> i32 {
    let token_env = ctx.env(HOOK_TOKEN_VARIABLE).unwrap_or_default();
    let app_data_dir = ctx.app_data_dir();
    let runtime_dir = runtime_folder_for(Platform::current(), |name| ctx.env(name));
    let mut options = match validate_hook_serve_args(args, &token_env, &app_data_dir, &runtime_dir)
    {
        Ok(opts) => opts,
        Err(err) => return fail_run(ctx, command, from_serve_error(err), streams),
    };
    if let Some(socket) = ctx
        .env(SOCKET_VARIABLE)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        options.control_key = socket;
    } else if ctx
        .env(INSTANCE_VARIABLE)
        .is_some_and(|s| !s.trim().is_empty())
    {
        let inst = ipc_single_instance_key(
            Platform::current(),
            |name| ctx.env(name),
            &ctx.profile_name(),
        );
        options.control_key = control_key_for(&inst);
    }

    let mut app = IpcHookAppClient::new(&options.control_key, &options.token, ctx);
    if let Err(err) = verify_hook_grant(&mut app) {
        return fail_run(ctx, command, from_serve_error(err), streams);
    }

    let Some(ip) = host_address_to_ip(&options.listen) else {
        return fail_run(
            ctx,
            command,
            CliError::new(
                EXIT_USAGE,
                "bad_listen",
                tr!("brulion::cli", "--listen is an IP address of this computer"),
            ),
            streams,
        );
    };
    let listener = match TcpListener::bind(SocketAddr::new(ip, options.port)) {
        Ok(l) => l,
        Err(err) => {
            return fail_run(
                ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    format_cannot_listen(&options.listen, options.port, &err.to_string()),
                ),
                streams,
            );
        }
    };
    let bound_port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(err) => {
            return fail_run(
                ctx,
                command,
                CliError::new(
                    EXIT_UNAVAILABLE,
                    "cannot_serve",
                    format_cannot_listen(&options.listen, options.port, &err.to_string()),
                ),
                streams,
            );
        }
    };

    let clock = host_clock(ctx);
    let log_buf: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let log_sink_buf = Rc::clone(&log_buf);
    let mut relay = HookRelay::new(app, clock);
    relay.set_log(Box::new(move |line| {
        log_sink_buf.borrow_mut().push(line.to_owned());
    }));

    let (started, startup_log) = hooks_started_envelope(command.def.id, &options, bound_port);
    let line = format!(
        "{}\n",
        to_json(&Value::Object(started), JsonFormat::Compact)
    );
    let _ = streams.stdout.write_all(line.as_bytes());
    let _ = streams.stdout.flush();
    write_log_line(streams.stderr, &startup_log);
    drain_logs(&log_buf, streams.stderr);

    ctx.notify_listening(bound_port);

    let stop = match ctx.stop_signal() {
        Some(flag) => Some(flag),
        None if options.stop_on_eof => {
            let eof_stop = Arc::new(AtomicBool::new(false));
            let watcher = Arc::clone(&eof_stop);
            thread::spawn(move || {
                let mut stdin = std::io::stdin();
                let mut sink = [0u8; 256];
                while let Ok(n) = stdin.read(&mut sink) {
                    if n == 0 {
                        break;
                    }
                }
                watcher.store(true, Ordering::Relaxed);
            });
            Some(eof_stop)
        }
        None => None,
    };

    run_hooks_tcp_loop(
        listener,
        &mut relay,
        stop.as_ref(),
        &log_buf,
        streams.stderr,
    );
    0
}

fn run_hooks_tcp_loop<A: HookAppClient>(
    listener: TcpListener,
    relay: &mut HookRelay<A>,
    stop: Option<&Arc<AtomicBool>>,
    log_buf: &Rc<RefCell<Vec<String>>>,
    stderr: &mut dyn Write,
) {
    let _ = listener.set_nonblocking(true);
    let mut conns: HashMap<ConnId, TcpStream> = HashMap::new();
    let mut next_conn: ConnId = 1;
    let mut buf = [0u8; 16384];

    loop {
        if stop.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            break;
        }
        let mut did_work = false;

        loop {
            match listener.accept() {
                Ok((stream, peer)) => {
                    let _ = stream.set_nonblocking(true);
                    let id = next_conn;
                    next_conn += 1;
                    let peer_addr = HostAddress::parse(&peer.ip().to_string());
                    conns.insert(id, stream);
                    relay.accept(id, peer_addr, peer.port());
                    did_work = true;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }

        let ids: Vec<ConnId> = conns.keys().copied().collect();
        for id in ids {
            let mut closed = false;
            for _ in 0..4 {
                let read_res = match conns.get_mut(&id) {
                    Some(stream) => stream.read(&mut buf),
                    None => break,
                };
                match read_res {
                    Ok(0) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                    Ok(n) => {
                        relay.receive(id, &buf[..n]);
                        did_work = true;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => {
                        closed = true;
                        did_work = true;
                        break;
                    }
                }
            }
            if closed {
                conns.remove(&id);
                relay.disconnect(id);
            }
        }

        relay.poll();

        for action in relay.take_actions() {
            match action {
                HookTransportAction::Write { conn, bytes } => {
                    did_work = true;
                    let ok = conns
                        .get_mut(&conn)
                        .is_some_and(|stream| write_all_tcp_nonblocking(stream, &bytes));
                    if !ok {
                        conns.remove(&conn);
                        relay.disconnect(conn);
                    }
                }
                HookTransportAction::Disconnect { conn } | HookTransportAction::Abort { conn } => {
                    did_work = true;
                    if let Some(stream) = conns.remove(&conn) {
                        let _ = stream.shutdown(Shutdown::Both);
                    }
                    relay.disconnect(conn);
                }
                HookTransportAction::Log(_) => {}
            }
        }

        drain_logs(log_buf, stderr);

        if !did_work {
            thread::sleep(Duration::from_millis(10));
        }
    }

    drain_logs(log_buf, stderr);
}

#[cfg(test)]
mod tailnet_trust_tests {
    use brulion_cli_serve::http::Request;
    use brulion_tailscale::{Identity, SERVE_LOGIN_HEADER};

    use super::*;

    struct StubWhois {
        identity: Option<Identity>,
    }

    impl WhoisLookup for StubWhois {
        fn whois(
            &mut self,
            _peer: &HostAddress,
            _peer_port: u16,
        ) -> Result<Option<Identity>, String> {
            Ok(self.identity.clone())
        }
    }

    #[test]
    fn build_tailnet_pair_trust_evaluates_owner_extra_users_self_and_serve_header() {
        let (mut checker, allowed) = build_tailnet_pair_trust(
            "ala@github",
            vec!["ola@github".to_owned(), "tagged-devices".to_owned()],
            false,
            false,
            "nixos.tail1ea20e.ts.net".to_owned(),
            Box::new(StubWhois {
                identity: Some(Identity {
                    login: "ola@github".to_owned(),
                    node: "telefon-oli".to_owned(),
                    node_dns_name: "telefon-oli.tail1ea20e.ts.net".to_owned(),
                    ..Identity::default()
                }),
            }),
        );
        assert_eq!(allowed, vec!["ala@github", "ola@github"]);

        let req = Request {
            method: "POST".to_owned(),
            path: "/acp/v1/pair".to_owned(),
            peer: HostAddress::parse("100.98.93.12"),
            peer_port: 41641,
            ..Request::default()
        };
        let PairTrustOp::Ready(verdict) = checker(&req) else {
            panic!("expected synchronous Ready verdict");
        };
        assert!(verdict.trusted, "{}", verdict.why);
        assert_eq!(verdict.node, "telefon-oli");

        // Connections from this computer itself are never trusted without a code.
        let (mut self_checker, _) = build_tailnet_pair_trust(
            "ala@github",
            Vec::new(),
            false,
            false,
            "nixos.tail1ea20e.ts.net".to_owned(),
            Box::new(StubWhois {
                identity: Some(Identity {
                    login: "ala@github".to_owned(),
                    node: "nixos".to_owned(),
                    node_dns_name: "nixos.tail1ea20e.ts.net".to_owned(),
                    ..Identity::default()
                }),
            }),
        );
        let PairTrustOp::Ready(self_verdict) = self_checker(&req) else {
            panic!("expected synchronous Ready verdict");
        };
        assert!(!self_verdict.trusted);

        // Behind Tailscale Serve on loopback, a single Serve header is trusted when whois is empty.
        let (mut serve_checker, _) = build_tailnet_pair_trust(
            "ala@github",
            Vec::new(),
            true,
            true,
            "nixos.tail1ea20e.ts.net".to_owned(),
            Box::new(StubWhois { identity: None }),
        );
        let mut serve_req = Request {
            method: "POST".to_owned(),
            path: "/acp/v1/pair".to_owned(),
            peer: HostAddress::parse("127.0.0.1"),
            peer_port: 5555,
            ..Request::default()
        };
        serve_req.headers.add(SERVE_LOGIN_HEADER, "ala@github");
        let PairTrustOp::Ready(serve_verdict) = serve_checker(&serve_req) else {
            panic!("expected synchronous Ready verdict");
        };
        assert!(serve_verdict.trusted, "{}", serve_verdict.why);
    }
}
