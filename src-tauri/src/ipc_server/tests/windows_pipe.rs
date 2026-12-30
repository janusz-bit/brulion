//! Cross-platform bridge tests for [`windows_pipe::PipeControlCore`] plus Windows end-to-end
//! tests of [`windows_pipe::WindowsPipeControl`] against
//! [`brulion_ipc::windows_transport::ControlClient`].

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_ipc::protocol::control_error;

use crate::ipc_server::windows_pipe::{
    MAX_CONNECTIONS, MAX_INFLIGHT_BYTES, MAX_PENDING_OUT, PipeControlCore, PipeWorkerCmd,
    PipeWorkerEvent, READ_CHUNK,
};
use crate::ipc_server::*;

#[test]
fn pipe_control_core_bridges_polish_requests_backpressure_and_disconnects() {
    const {
        assert!(MAX_CONNECTIONS >= 16);
        assert!(MAX_INFLIGHT_BYTES >= 64 * 1024);
        assert!(MAX_PENDING_OUT >= 1024 * 1024);
        assert!(READ_CHUNK >= 1024);
    }

    let mut core = PipeControlCore::new();
    let mut cmds = Vec::new();
    let in_flight = Arc::new(AtomicUsize::new(0));

    // Deliver a Polish UTF-8 JSON-lines request split across two pipe chunks (splitting
    // across multi-byte UTF-8 boundaries is valid in PipeMode::Byte).
    let req_line =
        r#"{"id":7,"method":"capture","params":{"text":"Zażółć gęślą jaźń"}}"#.as_bytes();
    let mut framed = req_line.to_vec();
    framed.push(b'\n');
    let split_at = framed.len() / 2;
    let first_half = framed[..split_at].to_vec();
    let second_half = framed[split_at..].to_vec();

    in_flight.fetch_add(first_half.len() + second_half.len(), Ordering::AcqRel);
    let reqs = core.drain_events(
        [
            PipeWorkerEvent::Connected { conn_id: 1 },
            PipeWorkerEvent::Received {
                conn_id: 1,
                bytes: first_half,
                in_flight: Some(Arc::clone(&in_flight)),
            },
            PipeWorkerEvent::Received {
                conn_id: 1,
                bytes: second_half,
                in_flight: Some(Arc::clone(&in_flight)),
            },
        ],
        &mut cmds,
    );
    assert_eq!(
        in_flight.load(Ordering::Acquire),
        0,
        "all drained bytes must be released from the in-flight counter"
    );
    assert!(cmds.is_empty(), "valid request emits no immediate writes");
    assert_eq!(reqs.len(), 1);
    let (req, reply) = &reqs[0];
    assert_eq!(req.method, "capture");
    assert_eq!(qt_object_to_serde(&req.params)["text"], "Zażółć gęślą jaźń");
    assert!(core.is_connected(reply));

    // Answer ok with Polish text and verify the outgoing JSON-line command.
    let mut payload = QtObject::new();
    payload.insert("saved", "Zażółć gęślą jaźń");
    assert!(core.answer_ok(reply, &QtValue::Object(payload), &mut cmds));
    assert_eq!(cmds.len(), 1);
    let PipeWorkerCmd::Write { conn_id, bytes } = &cmds[0] else {
        panic!("expected Write command, got {:?}", cmds[0]);
    };
    assert_eq!(*conn_id, 1);
    assert!(bytes.ends_with(b"\n"));
    let resp: serde_json::Value = serde_json::from_slice(bytes).expect("valid JSON response");
    assert_eq!(resp["id"], 7);
    assert_eq!(resp["ok"], true);
    assert_eq!(resp["result"]["saved"], "Zażółć gęślą jaźń");

    // Second request answered via `answer_fail`.
    cmds.clear();
    let req2_bytes = br#"{"id":8,"method":"state","params":{}}"#.to_vec();
    let mut req2_framed = req2_bytes;
    req2_framed.push(b'\n');
    let reqs2 = core.drain_events(
        [PipeWorkerEvent::Received {
            conn_id: 1,
            bytes: req2_framed,
            in_flight: None,
        }],
        &mut cmds,
    );
    assert_eq!(reqs2.len(), 1);
    let mut details = QtObject::new();
    details.insert("field", "żółć");
    assert!(core.answer_fail(
        &reqs2[0].1,
        control_error::BAD_PARAMS,
        "Zły parametr",
        &details,
        &mut cmds
    ));
    let PipeWorkerCmd::Write { bytes, .. } = cmds.last().expect("error write") else {
        panic!("expected Write for answer_fail");
    };
    let err_json: serde_json::Value =
        serde_json::from_slice(bytes).expect("valid JSON error response");
    assert_eq!(err_json["id"], 8);
    assert_eq!(err_json["ok"], false);
    assert_eq!(err_json["error"]["code"], control_error::BAD_PARAMS);
    assert_eq!(err_json["error"]["details"]["field"], "żółć");

    // Malformed JSON line yields an immediate parse_error write.
    cmds.clear();
    let bad_reqs = core.drain_events(
        [PipeWorkerEvent::Received {
            conn_id: 1,
            bytes: b"{not valid json\n".to_vec(),
            in_flight: None,
        }],
        &mut cmds,
    );
    assert!(bad_reqs.is_empty());
    assert!(
        cmds.iter().any(|c| matches!(c, PipeWorkerCmd::Write { conn_id: 1, bytes } if String::from_utf8_lossy(bytes).contains("parse_error"))),
        "expected parse_error write in {cmds:?}"
    );

    // Disconnect clears `is_connected`.
    cmds.clear();
    let _ = core.drain_events([PipeWorkerEvent::Disconnected { conn_id: 1 }], &mut cmds);
    assert!(!core.is_connected(reply));

    // `close_all` clears any remaining live connection cleanly.
    let _ = core.drain_events([PipeWorkerEvent::Connected { conn_id: 2 }], &mut cmds);
    let reqs3 = core.drain_events(
        [PipeWorkerEvent::Received {
            conn_id: 2,
            bytes: b"{\"id\":9,\"method\":\"hello\",\"params\":{}}\n".to_vec(),
            in_flight: None,
        }],
        &mut cmds,
    );
    assert_eq!(reqs3.len(), 1);
    assert!(core.is_connected(&reqs3[0].1));
    core.close_all();
    assert!(!core.is_connected(&reqs3[0].1));
}

#[cfg(windows)]
#[test]
fn windows_pipe_control_serves_control_client_polish_reopen_and_blocks_squatting() {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use brulion_ipc::windows_transport::{ControlClient, pipe_path_for_key};
    use brulion_qtjson::{Object as QtObject, Value as QtValue};
    use tauri::Manager;

    use crate::backend::AppBackend;

    let rand = brulion_crypto::random_bytes(8, None);
    let suffix: String = rand.iter().map(|b| format!("{b:02x}")).collect();
    let raw_key = format!(
        "brulion-test-winpipe-{}-{suffix}-control",
        std::process::id()
    );
    let pipe_path = pipe_path_for_key(&raw_key);

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::new()));
    let handle = app.handle().clone();
    let shared = Arc::new(IpcShared::new(
        format!("brulion-test-winpipe-{suffix}"),
        pipe_path.clone(),
        true,
    ));
    let runtime = IpcRuntime {
        shared: Arc::clone(&shared),
    };

    let mut pump = ControlPump::new();
    pump.add(Box::new(windows_pipe::WindowsPipeControl::new(
        pipe_path.clone(),
    )));
    pump.add(Box::new(LoopbackShareControl::new()));

    // 1. First tick binds the named pipe and marks `ipc_get_status().running == true`.
    pump.tick(&handle, &shared);
    let status = runtime.status();
    assert!(
        status.running,
        "WindowsPipeControl should be running; error={:?}",
        status.error
    );
    assert_eq!(status.socket_path, pipe_path);
    assert!(status.error.is_none());

    // 2. Pipe squatting protection: a second WindowsPipeControl on the same pipe name MUST
    //    fail synchronously in `listen()` (`first_pipe_instance(true)`).
    let mut squatter = windows_pipe::WindowsPipeControl::new(pipe_path.clone());
    assert!(
        !squatter.listen(),
        "first_pipe_instance(true) must refuse a duplicate listener on {pipe_path}"
    );
    assert!(!squatter.error().is_empty());

    // Helper: run a closure on a worker thread while pumping `ControlPump`.
    let serve = |pump: &mut ControlPump, f: Box<dyn FnOnce() + Send>| {
        let worker = std::thread::spawn(f);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !worker.is_finished() {
            assert!(
                Instant::now() < deadline,
                "timed out serving Windows pipe client"
            );
            pump.tick(&handle, &shared);
            std::thread::sleep(Duration::from_millis(2));
        }
        worker.join().unwrap();
    };

    // 3. Real `brulion_ipc::windows_transport::ControlClient`: `hello`, `commands`, and
    //    Polish UTF-8 `command` (`toggle-inspector`).
    let pipe_for_client = pipe_path.clone();
    serve(
        &mut pump,
        Box::new(move || {
            let mut client = ControlClient::with_environment(&pipe_for_client, |k| {
                (k == brulion_ipc::client::CLIENT_VARIABLE).then(|| "win-pipe-test".to_owned())
            });
            assert!(
                client.connect(Duration::from_secs(5)),
                "connect failed: {}",
                client.error_string()
            );

            let hello = client.call("hello", &QtObject::new(), Duration::from_secs(5));
            assert!(hello.ok, "hello failed: {} {}", hello.code, hello.message);

            let mut cmd_params = QtObject::new();
            cmd_params.insert("id", "toggle-inspector");
            cmd_params.insert("arg", "zażółć gęślą jaźń");
            let cmd = client.call("command", &cmd_params, Duration::from_secs(5));
            assert!(cmd.ok, "command failed: {} {}", cmd.code, cmd.message);
            let QtValue::Object(obj) = &cmd.result else {
                panic!("expected object result");
            };
            assert_eq!(obj.value("commandId").to_qstring(), "toggle-inspector");
            assert!(obj.value("uiOnly").to_bool());

            // Concurrent second client while first is still connected (proves zero-gap accept).
            let mut client2 = ControlClient::with_environment(&pipe_for_client, |_| None);
            assert!(
                client2.connect(Duration::from_secs(5)),
                "second concurrent client failed: {}",
                client2.error_string()
            );
            let hello2 = client2.call("hello", &QtObject::new(), Duration::from_secs(5));
            assert!(hello2.ok, "second client hello failed");
        }),
    );

    // 4. Toggling Remote Control OFF closes the pipe completely so `ControlClient::connect`
    //    returns `false` with an EMPTY `error_string()` (enabling `app_not_running`).
    shared.enabled.store(false, Ordering::Relaxed);
    pump.tick(&handle, &shared);
    assert!(!runtime.status().running);

    let mut probe = ControlClient::with_environment(&pipe_path, |_| None);
    assert!(
        !probe.connect(Duration::from_millis(200)),
        "pipe must refuse connections when Remote Control is OFF"
    );
    assert_eq!(
        probe.error_string(),
        "",
        "missing pipe should leave error_string empty so CLI reports app_not_running"
    );

    // 5. Toggling Remote Control back ON cleanly reopens the exact same pipe name without
    //    `ERROR_ACCESS_DENIED` or `ERROR_PIPE_BUSY`.
    shared.enabled.store(true, Ordering::Relaxed);
    pump.tick(&handle, &shared);
    let reopened = runtime.status();
    assert!(
        reopened.running,
        "reopening WindowsPipeControl failed: {:?}",
        reopened.error
    );
    assert!(reopened.error.is_none());

    let pipe_after_reopen = pipe_path.clone();
    serve(
        &mut pump,
        Box::new(move || {
            let mut client = ControlClient::with_environment(&pipe_after_reopen, |_| None);
            assert!(
                client.connect(Duration::from_secs(5)),
                "reconnect after reopen failed: {}",
                client.error_string()
            );
            let hello = client.call("hello", &QtObject::new(), Duration::from_secs(5));
            assert!(hello.ok, "hello after reopen failed");
        }),
    );

    pump.close(&shared);
}
