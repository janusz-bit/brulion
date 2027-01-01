//! Unit and integration tests for `ipc_server`, split by domain.

#[cfg(unix)]
mod chat_methods;
#[cfg(unix)]
mod extensions_and_eval;
#[cfg(unix)]
mod lock_and_open;
mod loopback_share;
#[cfg(unix)]
mod params_and_protocol;
#[cfg(unix)]
mod plugin_stage5;
mod pool_reset;
#[cfg(unix)]
mod window_bridge;
mod windows_pipe;

#[cfg(unix)]
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use brulion_ipc::transport::ControlClient;
#[cfg(unix)]
use brulion_qtjson::Value as QtValue;
#[cfg(unix)]
use tauri::{AppHandle, Manager};

#[cfg(unix)]
use crate::automation::AutomationRuntime;
#[cfg(unix)]
use crate::backend::AppBackend;
#[cfg(unix)]
use crate::extensions_vm::ExtensionsVmRuntime;
#[cfg(unix)]
use crate::ipc_server::bridge::MethodFailure;
#[cfg(unix)]
use crate::ipc_server::pump::ControlPump;
#[cfg(unix)]
use crate::ipc_server::runtime::{IpcRuntime, IpcShared, IpcUiReplyPayload, IpcUiRequestPayload};
#[cfg(unix)]
use crate::ipc_server::{IPC_UI_REQUEST_EVENT, qt_object_to_serde, serde_to_qt};

// ---- The window's methods: the socket, the shell and a window that answers ----------------

pub(super) type WindowScript =
    dyn Fn(&IpcUiRequestPayload) -> Option<Result<serde_json::Value, MethodFailure>> + Send + Sync;

/// A real control socket served by [`ControlPump`] for an app on Tauri's mock runtime, and a
/// stand-in for the window: what it is asked is noted in `asked`, and answered as `script`
/// says (`None`: no answer at all).
pub(super) struct Stage {
    _app: tauri::App<tauri::test::MockRuntime>,
    pub(super) handle: AppHandle<tauri::test::MockRuntime>,
    runtime: IpcRuntime,
    pump: ControlPump,
    pub(super) socket: String,
    pub(super) asked: Arc<Mutex<Vec<IpcUiRequestPayload>>>,
    _dir: tempfile::TempDir,
}

impl Stage {
    pub(super) fn new(script: Box<WindowScript>) -> Stage {
        use std::os::unix::fs::PermissionsExt;
        use tauri::Listener;

        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let socket = dir
            .path()
            .join("brulion-test-control")
            .to_string_lossy()
            .into_owned();
        let app = tauri::test::mock_app();
        app.manage(Mutex::new(AppBackend::new()));
        let runtime = IpcRuntime {
            shared: Arc::new(IpcShared::new("test".to_owned(), socket.clone(), true)),
        };
        app.manage(runtime.clone());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (noted, answers) = (Arc::clone(&asked), runtime.clone());
        app.listen_any(IPC_UI_REQUEST_EVENT, move |event| {
            let request: IpcUiRequestPayload = serde_json::from_str(event.payload()).unwrap();
            noted.lock().unwrap().push(request.clone());
            let Some(answer) = script(&request) else {
                return;
            };
            answers.deliver_ui_reply(match answer {
                Ok(result) => IpcUiReplyPayload {
                    req_id: request.req_id,
                    ok: true,
                    result,
                    error_code: None,
                    error_message: None,
                    error_details: None,
                },
                Err(failure) => IpcUiReplyPayload {
                    req_id: request.req_id,
                    ok: false,
                    result: serde_json::Value::Null,
                    error_code: Some(failure.code),
                    error_message: Some(failure.message),
                    error_details: Some(failure.details),
                },
            });
        });
        let mut stage = Stage {
            handle: app.handle().clone(),
            _app: app,
            pump: ControlPump::with_socket(socket.clone()),
            runtime,
            socket,
            asked,
            _dir: dir,
        };
        stage.turn();
        assert!(
            stage.pump.lines[0].listening,
            "{}",
            stage.pump.lines[0].transport.error()
        );
        stage
    }

    fn turn(&mut self) {
        self.pump.tick(&self.handle, &self.runtime.shared);
    }

    /// Runs `client` on a thread of its own while the socket is served.
    fn serve<T: Send + 'static>(&mut self, client: impl FnOnce(String) -> T + Send + 'static) -> T {
        let socket = self.socket.clone();
        let worker = std::thread::spawn(move || client(socket));
        while !worker.is_finished() {
            self.turn();
            std::thread::sleep(Duration::from_millis(2));
        }
        worker.join().unwrap()
    }

    /// One call of a client that connects, asks and leaves.
    fn call(&mut self, method: &'static str, params: serde_json::Value) -> Answer {
        self.serve(move |socket| ask(&socket, method, &params, Duration::from_secs(10)))
    }

    fn asked(&self) -> Vec<(String, serde_json::Value)> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|r| (r.method.clone(), r.params.clone()))
            .collect()
    }
}

/// A control answer as plain JSON.
#[derive(Debug)]
pub(super) struct Answer {
    ok: bool,
    result: serde_json::Value,
    code: String,
    message: String,
    details: serde_json::Value,
}

pub(super) fn ask(
    socket: &str,
    method: &str,
    params: &serde_json::Value,
    wait: Duration,
) -> Answer {
    let mut client = ControlClient::with_environment(socket, |name| {
        (name == brulion_ipc::client::CLIENT_VARIABLE).then(|| "test-client".to_owned())
    });
    assert!(
        client.connect(Duration::from_secs(5)),
        "{}",
        client.error_string()
    );
    let QtValue::Object(object) = serde_to_qt(params) else {
        panic!("params are an object");
    };
    let response = client.call(method, &object, wait);
    let result = match &response.result {
        QtValue::Object(o) => qt_object_to_serde(o),
        _ => serde_json::Value::Null,
    };
    Answer {
        ok: response.ok,
        result,
        code: response.code,
        message: response.message,
        details: qt_object_to_serde(&response.details),
    }
}

pub(super) fn silent() -> Box<WindowScript> {
    Box::new(|_| None)
}

pub(super) fn ask_as(
    socket: &str,
    client_name: &str,
    method: &str,
    params: &serde_json::Value,
    wait: Duration,
) -> Answer {
    let name = client_name.to_owned();
    let mut client = ControlClient::with_environment(socket, move |var| {
        (var == brulion_ipc::client::CLIENT_VARIABLE).then(|| name.clone())
    });
    assert!(
        client.connect(Duration::from_secs(5)),
        "{}",
        client.error_string()
    );
    let QtValue::Object(object) = serde_to_qt(params) else {
        panic!("params are an object");
    };
    let response = client.call(method, &object, wait);
    let result = match &response.result {
        QtValue::Object(o) => qt_object_to_serde(o),
        _ => serde_json::Value::Null,
    };
    Answer {
        ok: response.ok,
        result,
        code: response.code,
        message: response.message,
        details: qt_object_to_serde(&response.details),
    }
}

impl Stage {
    pub(super) fn with_full_runtimes(script: Box<WindowScript>) -> (Stage, tempfile::TempDir) {
        let stage = Stage::new(script);
        let vault_dir = tempfile::tempdir().unwrap();
        let vault_str = vault_dir.path().to_string_lossy().into_owned();
        {
            let backend_state = stage.handle.state::<Mutex<AppBackend>>();
            let mut backend = backend_state.lock().unwrap();
            backend
                .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
                .unwrap();
        }
        stage._app.manage(ExtensionsVmRuntime::new());
        stage._app.manage(AutomationRuntime::with_state_path(None));
        (stage, vault_dir)
    }

    fn call_as(
        &mut self,
        client_name: &'static str,
        method: &'static str,
        params: serde_json::Value,
    ) -> Answer {
        self.serve(move |socket| {
            ask_as(
                &socket,
                client_name,
                method,
                &params,
                Duration::from_secs(10),
            )
        })
    }
}
