//! Real Windows named-pipe remote-control integration tests (`WindowsPipeControl` ↔
//! `brulion_ipc::windows_transport::ControlClient`) exercising the production `IpcRuntime`
//! (`spawn_windows_loop`) and `LoopbackShareControl` coexistence.

#![forbid(unsafe_code)]
#![cfg(windows)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

use brulion_ipc::windows_transport::ControlClient;
use brulion_lib::backend::AppBackend;
use brulion_lib::ipc_server::{IpcRuntime, LOOPBACK_SHARE_SCHEME};
use brulion_qtjson::{Object as QtObject, Value as QtValue};
use tauri::Manager;

fn wait_until(label: &str, timeout: Duration, mut pred: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for: {label}");
}

#[test]
fn windows_named_pipe_runtime_serves_control_client_polish_reopen_share_and_blocks_squatting() {
    let rand = brulion_crypto::random_bytes(8, None);
    let suffix: String = rand.iter().map(|b| format!("{b:02x}")).collect();
    let app_data_dir = format!(r"C:\BrulionTest\winpipe-{}-{suffix}", std::process::id());

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::new()));
    let handle = app.handle().clone();

    let runtime = IpcRuntime::new(&app_data_dir, true);
    let expected_pipe = runtime.status().socket_path.clone();
    assert!(
        expected_pipe.starts_with(r"\\.\pipe\"),
        "expected canonical Windows pipe path, got `{expected_pipe}`"
    );

    // 1. Start the real Windows IPC loop and verify `status()` reports `running == true`.
    runtime.start_if_desktop(handle.clone(), true);
    wait_until(
        "WindowsPipeControl listening",
        Duration::from_secs(5),
        || runtime.status().running,
    );
    let st = runtime.status();
    assert!(st.running);
    assert_eq!(st.socket_path, expected_pipe);
    assert!(
        st.error.is_none(),
        "unexpected startup error: {:?}",
        st.error
    );

    // 2. Pipe squatting protection: a second IpcRuntime for the exact same app_data_dir MUST
    //    fail `first_pipe_instance(true)` and report `running == false` with an error.
    let squatter_app = tauri::test::mock_app();
    squatter_app.manage(Mutex::new(AppBackend::new()));
    let squatter_handle = squatter_app.handle().clone();
    let squatter = IpcRuntime::new(&app_data_dir, true);
    squatter.start_if_desktop(squatter_handle.clone(), true);
    wait_until(
        "squatter listener reports first_pipe_instance error",
        Duration::from_secs(5),
        || squatter.status().error.is_some(),
    );
    assert!(
        !squatter.status().running,
        "squatter must not claim running on an already-bound pipe"
    );
    squatter.set_enabled(squatter_handle, false);

    // 3. Real `brulion_ipc::windows_transport::ControlClient` talks to `WindowsPipeControl`:
    //    `hello`, `command` (`toggle-inspector` with Polish UTF-8 arg), and concurrent 2nd client.
    let mut client1 = ControlClient::with_environment(&expected_pipe, |k| {
        (k == brulion_ipc::client::CLIENT_VARIABLE).then(|| "win-e2e-unit".to_owned())
    });
    assert!(
        client1.connect(Duration::from_secs(5)),
        "ControlClient connect failed: {}",
        client1.error_string()
    );
    let hello1 = client1.call("hello", &QtObject::new(), Duration::from_secs(5));
    assert!(
        hello1.ok,
        "hello failed: {} {}",
        hello1.code, hello1.message
    );

    let mut cmd_params = QtObject::new();
    cmd_params.insert("id", "toggle-inspector");
    cmd_params.insert("arg", "zażółć gęślą jaźń");
    let cmd = client1.call("command", &cmd_params, Duration::from_secs(5));
    assert!(cmd.ok, "command failed: {} {}", cmd.code, cmd.message);
    let QtValue::Object(obj) = &cmd.result else {
        panic!("expected object result from command, got {:?}", cmd.result);
    };
    assert_eq!(obj.value("commandId").to_qstring(), "toggle-inspector");
    assert!(obj.value("uiOnly").to_bool());

    // Open a second concurrent client while client1 is still connected (verifies zero-gap accept).
    let mut client2 = ControlClient::with_environment(&expected_pipe, |_| None);
    assert!(
        client2.connect(Duration::from_secs(5)),
        "concurrent second ControlClient connect failed: {}",
        client2.error_string()
    );
    let hello2 = client2.call("hello", &QtObject::new(), Duration::from_secs(5));
    assert!(
        hello2.ok,
        "second client hello failed: {} {}",
        hello2.code, hello2.message
    );
    drop(client2);
    drop(client1);

    // 4. `LoopbackShareControl` continues issuing `tcp://127.0.0.1:<port>` share grants cleanly
    //    alongside `WindowsPipeControl`.
    let (share_addr, share_token) = runtime
        .issue_share_grant("acp-serve-test")
        .expect("LoopbackShareControl must still issue share grants on Windows");
    assert!(
        share_addr.starts_with(LOOPBACK_SHARE_SCHEME),
        "expected tcp:// share address, got `{share_addr}`"
    );
    runtime.revoke_share_grant(&share_token);

    // 5. Turning Remote Control OFF closes the named pipe cleanly; a probing `ControlClient`
    //    fails to connect with an EMPTY `error_string()` so `brulion-cli` reports `app_not_running`.
    runtime.set_enabled(handle.clone(), false);
    wait_until("WindowsPipeControl stopped", Duration::from_secs(5), || {
        !runtime.status().running
    });

    let mut probe = ControlClient::with_environment(&expected_pipe, |_| None);
    assert!(
        !probe.connect(Duration::from_millis(200)),
        "closed named pipe must refuse connections"
    );
    assert_eq!(
        probe.error_string(),
        "",
        "missing pipe must leave error_string empty so CLI reports app_not_running"
    );

    // 6. Turning Remote Control back ON cleanly reopens the exact same named pipe without
    //    `ERROR_ACCESS_DENIED` or `ERROR_PIPE_BUSY`.
    runtime.set_enabled(handle.clone(), true);
    wait_until(
        "WindowsPipeControl reopened",
        Duration::from_secs(5),
        || runtime.status().running,
    );
    assert!(
        runtime.status().error.is_none(),
        "reopen error: {:?}",
        runtime.status().error
    );

    let mut client3 = ControlClient::with_environment(&expected_pipe, |_| None);
    assert!(
        client3.connect(Duration::from_secs(5)),
        "connect after reopen failed: {}",
        client3.error_string()
    );
    let hello3 = client3.call("hello", &QtObject::new(), Duration::from_secs(5));
    assert!(
        hello3.ok,
        "hello after reopen failed: {} {}",
        hello3.code, hello3.message
    );
    drop(client3);

    // Clean teardown.
    runtime.set_enabled(handle, false);
    wait_until(
        "WindowsPipeControl final shutdown",
        Duration::from_secs(5),
        || !runtime.status().running,
    );
}
