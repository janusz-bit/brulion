//! Brulion's inter-process messages (`src/ipc`): the single-instance messages, the remote
//! control's JSON-lines protocol with its server and clients as state machines fed bytes (R7:
//! no sockets, no clock in them), the profile names, and — on Unix — the transport that puts them
//! on sockets whose peer's credentials are checked. Persisted and wire formats byte for byte
//! (R8): the JSON is `brulion-qtjson`'s, the messages and error texts the C++'s.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`appmessage`] | `appmessage.h` | [`AppMessage`], [`encode_message`], [`parse_message`], [`open_message`], [`share_message`], [`uri_message`], [`launch_message`] |
//! | [`profile`] | `profile.h` | [`is_valid_profile_name`], [`organization_name`], [`profile_argument`], [`choose_profile`], [`apply_profile`]; the app's settings file ([`profile::settings_file`], on `brulion-qsettings`) |
//! | [`protocol`] | `controlprotocol.h` | [`parse_request`], [`encode_request`], [`encode_result`], [`encode_error`], the methods ([`control_methods`], [`check_request`]), targets, modifiers, [`route_matches`], [`trusted_peer`], [`listener_problem`], [`folder_problem`] |
//! | [`server`] | `controlserver.h` | [`ControlServer`]: connections fed bytes, [`ServerAction`]s out; [`ControlReply`]; grants ([`GrantScope`]) |
//! | [`client`] | `controlclient.h` | [`Response`], [`ClientSession`] (identity from the environment, ids, refusals), [`answer_to`] |
//! | [`async_client`] | `asynccontrolclient.h` | [`AsyncControlClient`]: the lasting link of `acp serve`, as a state machine over milliseconds |
//! | [`transport`] (Unix) | `singleinstance.h`, the `QLocalServer`/`QLocalSocket` parts of `controlserver.h`, `controlclient.h`, `controlprotocol.h` | `std::os::unix::net` sockets, `SO_PEERCRED` and `kill(pid, 0)` through `rustix`'s safe API: [`transport::SingleInstance`], [`transport::ControlSocketServer`], [`transport::ControlClient`], [`transport::connect_trusted`] |
//!
//! # Differences from the C++
//!
//! * The server and the clients are state machines (a QObject with signals became actions and
//!   events that are taken); the handler is the host's: it answers a [`ServerAction::Request`]
//!   through [`ControlServer::answer_ok`] / [`ControlServer::answer_fail`]. The in-process
//!   `ControlReply(id, deliver)` (the app's own dispatch of an agent's calls) is the app's.
//! * [`ControlServer::add_grant`] takes the 256 random bits (`[u32; 8]`) from the caller.
//! * The process environment is the host's: [`profile::apply_profile`] gives the choice and
//!   [`ProfileChoice::exported`] the value to put into `BRULION_PROFILE` (`set_var` is `unsafe`).
//! * A profile name with a trailing newline is no name (the C++'s `^…$` accepts one).
//! * [`protocol::check_request`]'s range messages print the limits as `QString::arg(double)`
//!   does (`'g'`, six digits: `1e+07`; every limit the protocol has is a row of
//!   `tst_ipc_settings_ini`'s `rangeLimits`, which runs `QString::arg(double)` itself).
//! * Windows' named pipes and the SID check are not ported yet (the transport is `cfg(unix)`);
//!   macOS and the other Unixes tell no peer uid here (`-1`), which [`transport`] treats as
//!   Qt's does on them (any peer, the socket file's mode decides).
//! * No `XDG_RUNTIME_DIR` fallback to `/tmp/runtime-<user>` (Qt creates one): without the
//!   variable the key is a bare name and the single instance is off, as the C++ does for an
//!   empty runtime folder.

#![forbid(unsafe_code)]

pub mod appmessage;
pub mod async_client;
pub mod client;
pub mod instance;
pub mod profile;
pub mod protocol;
pub mod server;
#[cfg(unix)]
pub mod transport;
pub mod windows_transport;

pub use appmessage::{
    AppMessage, encode_message, launch_message, open_message, parse_message, share_message,
    uri_message,
};
pub use async_client::{AsyncControlClient, CallId, ClientAction};
pub use brulion_qsettings::{Environment, Platform};
pub use client::{ClientSession, Response, answer_to, response_of};
pub use profile::{
    APPLICATION_NAME, DESKTOP_ID, ORGANIZATION_DOMAIN, ProcessEnvironment, ProfileChoice,
    app_data_dir, apply_profile, choose_profile, is_valid_profile_name, organization_name,
    profile_argument, tauri_shell_state_path,
};
pub use protocol::{
    CONTROL_PROTOCOL_VERSION, ControlFailure, ControlRequest, FolderFacts, MAX_CLIENT_NAME,
    MAX_LINE_BYTES, MethodSpec, Modifiers, MouseButton, ParamSpec, ParamType, TargetKind,
    check_request, check_target, clean_client_name, control_error, control_folder_problem,
    control_key_for, control_methods, encode_error, encode_request, encode_result,
    find_control_method, folder_problem, listener_problem, parse_modifiers, parse_mouse_button,
    parse_request, route_matches, string_list, target_kind, trusted_peer, trusted_peer_lenient,
};
pub use server::{ConnId, ControlReply, ControlServer, GrantScope, ServerAction};
