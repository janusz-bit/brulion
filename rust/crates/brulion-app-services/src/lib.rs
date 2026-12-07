//! UI-free application-level services and desktop-integration shell controllers
//! (`src/app/shell`):
//!
//! | Module | C++ source | Purpose |
//! |---|---|---|
//! | [`notificationcenter`] | `notificationcenter.{h,cpp}` | Notification log (`notify/log`), rate-limited external posting gate, text cleaning & read tracking |
//! | [`traypopup`] | `traypopup.{h,cpp}` | Pure taskbar-edge detection, tray popup placement, and deactivation reopen guard |
//! | [`navigation`] | `navigation.{h,cpp}` | Canonical route normalization (`ROUTE_VIEWS`) and per-tab back/forward [`RouteHistory`] |
//! | [`tabs`] | `tabs.{h,cpp}` | Multi-tab bar, split view, detached windows, and compact JSON save/restore ([`TabSet`]) |
//! | [`serverprocess`] | `serverprocess.{h,cpp}` | Supervised background server process over [`ProcessHost`] (announcement, backoff, stop escalation) |
//! | [`mcpserver`] | `mcpserversupervisor.{h,cpp}` | Remote MCP server supervisor (`brulion-cli mcp serve`, exponential backoff, bounded stderr log) |
//! | [`hookserver`] | `hookserver.{h,cpp}` | Scheduled-conversation webhook server (`brulion-cli app hooks serve`) with Tailscale resolution |
//! | [`themepages`] | `themepages.{h,cpp}` | Notebook theme page discovery, issue formatting, swatch previews, and theme export |
//! | [`appshare`] | `appshare.cpp` | Incoming shares & desktop "Open with" validation, preview, merging, saving, and inbox cleanup |
//! | [`remotecontrol`] | `remotecontrol.{h,cpp}` | Transport-agnostic remote-control server, grants, handles, secret redaction, input/wait/event queues |
//! | [`appcontroller`] | `appcontroller.{h,cpp}` | Top-level app lifecycle, vault opening, navigation, tabs, shares, toasts, tray, and instance messages |
//!
//! All modules are UI-free (Tauri v2 + WASM + CLI ready), `#![forbid(unsafe_code)]`, and interact
//! with processes, IPC transports, clocks, and platform APIs exclusively through narrow host
//! traits.

#![forbid(unsafe_code)]

pub mod appcontroller;
pub mod appshare;
pub mod hookserver;
pub mod mcpserver;
pub mod navigation;
pub mod notificationcenter;
pub mod remotecontrol;
pub mod serverprocess;
pub mod tabs;
pub mod themepages;
pub mod traypopup;

pub use appcontroller::{
    AppController, AppEvent, AppHost, AppStatus, LaunchOptions, PermissionsState, Platform,
    SyncStatus, ToastItem, parse_launch_options, parse_route_option, untouched_period_text,
};
pub use appshare::{
    LoadedShareFile, PendingShareFileView, PendingShareView, SaveShareChoice, SaveShareResult,
    ShareAction, ShareFs, ShareManager, ShareWorkspace, StdShareFs, notebook_page_of, preview_of,
    remove_share_copies,
};
pub use hookserver::{
    DEFAULT_HOOK_PORT, GrantFn, HOOK_TOKEN_VARIABLE, HookConfig, HookLaunch, HookServer,
    HookServerEvent, RevokeFn, hook_arguments,
};
pub use mcpserver::{
    ClipboardFn, DEFAULT_MCP_PORT, FileExistsFn, MAX_LOG_LINES, McpConfig, McpServerEvent,
    McpServerSupervisor, mcp_arguments, restart_delay_ms,
};
pub use navigation::{
    ROUTE_VIEWS, Route, RouteHistory, home_route, normalize_route, same_route, view_route,
};
pub use notificationcenter::{
    LOG_KEY, MAX_AGE_DAYS, MAX_ENTRIES, MAX_PER_HOUR, MAX_TEXT, MAX_TITLE, NotificationCenter,
    NotificationEntryView, NotificationEvent, NotificationKind, NotificationPost, PostResult,
};
pub use remotecontrol::{
    CONTROL_METHODS, CONTROL_PROTOCOL_VERSION, CapturedPng, ControlErrorPayload, ControlReply,
    ControlRequest, ControlResponse, ControlTransport, DEFAULT_WAIT_TIMEOUT_MS,
    FakeControlTransport, GrantScope, HandleLookup, HandleTable, HookOutcome, MAX_EVENTS,
    MAX_LAST_TOASTS, MAX_WAIT_TIMEOUT_MS, MethodSpec, REMOTE_CONTROL_SETTING_KEY, RemoteControl,
    RemoteControlHost, RemoteControlInfo, RemoteControlOptions, ResolvedTarget, SETTLE_MAX_MS,
    SETTLE_QUIET_MS, UiGesture, UiItemId, UiNode, UiRect, WindowSnapshot, client_who,
    encode_response_line, error_code, find_method, is_chat_method, method_allowed_for_scope,
    parse_request_line,
};
pub use serverprocess::{
    DEFAULT_RETRY_DELAYS_MS, DEFAULT_STABLE_MS, DEFAULT_STOP_MS, FakeProcess, FakeProcessHost,
    PrepareEnv, ProcessHost, ServerProcess, ServerProcessEvent, ServerState, SpawnSpec,
    SpawnedProcess, without_time,
};
pub use tabs::{Tab, TabSet};
pub use themepages::{
    AppearanceSnapshot, ThemePageIssueView, ThemePageStateView, ThemePageSummary, ThemePages,
    ThemePagesHost, build_exported_theme_page, format_theme_issue,
};
pub use traypopup::{
    Point, Rect, Size, TRAY_POPUP_CLICK_SLOP_PX, TRAY_POPUP_HELD_CLICK_MS,
    TRAY_POPUP_REOPEN_GUARD_MS, TrayEdge, TrayScreen, tray_edge, tray_popup_position,
    tray_popup_position_on_screen, tray_popup_should_reopen,
};
