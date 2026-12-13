//! The Unix transport over real sockets (tst_ipc_control: serverAndClient, liveServerIsNotTakenOver,
//! staleSocketFileIsReplaced, onlyInAPrivateFolder, peersOfThisUserOnly; tst_ipc_singleinstance: all
//! but the messages' own table).
#![cfg(unix)]

mod common;

use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use brulion_ipc::transport::{
    ControlClient, ControlEvent, ControlSocketServer, LockError, LockFile, SingleInstance,
    SingleInstanceEvent, connect_trusted, own_uid, peer_uid, socket_folder_problem,
};
use brulion_ipc::{
    GrantScope, instance, launch_message, open_message, parse_message, share_message,
};
use brulion_qtjson::{Object, Value};
use common::obj;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A private folder of its own (mode 0700), removed at the end.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("brt-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        TempDir(dir)
    }

    fn key(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

const SECOND: Duration = Duration::from_secs(1);

/// A control server on a thread of its own: `ControlClient` blocks its thread while it waits.
struct ServerThread {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    error: String,
}

impl ServerThread {
    fn start(
        key: &str,
        setup: impl FnOnce(&mut ControlSocketServer) + Send + 'static,
    ) -> ServerThread {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let key = key.to_owned();
        let flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let mut server = ControlSocketServer::new();
            setup(&mut server);
            let listening = server.listen(&key);
            tx.send((listening, server.error_string().to_owned()))
                .unwrap();
            while !flag.load(Ordering::SeqCst) {
                for event in server.poll() {
                    let ControlEvent::Request { request, reply } = event else {
                        continue;
                    };
                    match request.method.as_str() {
                        "hello" => {
                            let mut r = Object::new();
                            r.insert("protocol", 1);
                            r.insert("client", request.client.as_str());
                            r.insert("granted", request.granted);
                            server.answer_ok(&reply, &Value::Object(r));
                        }
                        "type" => {
                            let mut r = Object::new();
                            r.insert("echo", request.params.value("text").clone());
                            server.answer_ok(&reply, &Value::Object(r));
                        }
                        "state" => {
                            let mut r = Object::new();
                            r.insert("client", request.client.as_str());
                            r.insert("granted", request.granted);
                            server.answer_ok(&reply, &Value::Object(r));
                        }
                        _ => {
                            server.answer_fail(
                                &reply,
                                "not_found",
                                "Nie ma takiego elementu",
                                &Object::new(),
                            );
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            server.close();
        });
        let (listening, error) = rx.recv().unwrap();
        assert!(listening || !error.is_empty());
        ServerThread {
            stop,
            handle: listening.then_some(handle),
            error,
        }
    }

    fn listening(&self) -> bool {
        self.handle.is_some()
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
    }
}

impl Drop for ServerThread {
    fn drop(&mut self) {
        self.stop();
    }
}

fn client(key: &str) -> ControlClient {
    ControlClient::with_environment(key, |_| None)
}

#[test]
fn a_server_and_a_client_talk() {
    let dir = TempDir::new();
    let key = dir.key("brulion-test-control");
    let mut server = ServerThread::start(&key, |_| {});
    assert!(server.listening(), "{}", server.error);
    // Owner only: rw for the user, nothing for the group and others.
    let meta = std::fs::symlink_metadata(&key).unwrap();
    assert!(meta.file_type().is_socket());
    assert_eq!(meta.mode() & 0o777, 0o600);

    let mut c = client(&key);
    assert!(c.connect(SECOND));
    assert!(c.is_connected());
    let r = c.call("hello", &Object::new(), Duration::from_secs(5));
    assert!(r.ok, "{}", r.code);
    assert_eq!(r.result.get("protocol").to_int(), 1);
    let r = c.call(
        "type",
        &obj(r#"{"text":"Zażółć gęślą jaźń"}"#),
        Duration::from_secs(5),
    );
    assert!(r.ok);
    assert_eq!(r.result.get("echo").to_qstring(), "Zażółć gęślą jaźń");
    let r = c.call("find", &obj(r#"{"text":"Żółw"}"#), Duration::from_secs(5));
    assert!(!r.ok && !r.transport_error);
    assert_eq!(r.code, "not_found");
    assert_eq!(r.message, "Nie ma takiego elementu");
    // Refused before the handler: an unknown method, bad parameters.
    assert_eq!(
        c.call("explode", &Object::new(), Duration::from_secs(5))
            .code,
        "unknown_method"
    );
    let r = c.call("click", &obj(r#"{"x":1}"#), Duration::from_secs(5));
    assert_eq!(r.code, "bad_params");
    assert_eq!(r.details.value("param").to_qstring(), "");

    // The server goes: the client sees the end, the socket file is gone.
    server.stop();
    assert!(!Path::new(&key).exists());
    let r = c.call("hello", &Object::new(), Duration::from_secs(2));
    assert!(r.transport_error);
    let mut late = client(&key);
    assert!(!late.connect(Duration::from_millis(300)));
}

#[test]
fn a_live_server_is_not_taken_over() {
    let dir = TempDir::new();
    let key = dir.key("brulion-test-live");
    let server = ServerThread::start(&key, |_| {});
    assert!(server.listening());
    let mut second = ControlSocketServer::new();
    // Another Brulion run (--no-single-instance) keeps its socket.
    assert!(!second.listen(&key));
    assert!(!second.error_string().is_empty());
    assert!(!second.is_listening());
    let mut c = client(&key);
    assert!(c.connect(SECOND));
    assert!(c.call("hello", &Object::new(), Duration::from_secs(5)).ok);
}

#[test]
fn a_stale_socket_file_is_replaced() {
    let dir = TempDir::new();
    let key = dir.key("brulion-test-stale");
    // A socket file left behind by a crashed run: bound, then closed without unlinking.
    drop(UnixListener::bind(&key).unwrap());
    assert!(Path::new(&key).exists());
    assert!(!client(&key).connect(Duration::from_millis(300))); // nobody answers there
    let server = ServerThread::start(&key, |_| {});
    assert!(server.listening(), "{}", server.error);
    let mut c = client(&key);
    assert!(c.connect(SECOND));
    assert!(c.call("hello", &Object::new(), Duration::from_secs(5)).ok);
}

#[test]
fn a_server_without_a_handler_is_not_ready() {
    let dir = TempDir::new();
    let key = dir.key("brulion-test-nohandler");
    let server = ServerThread::start(&key, |s| s.server_mut().set_has_handler(false));
    assert!(server.listening());
    let mut c = client(&key);
    assert!(c.connect(SECOND));
    assert_eq!(
        c.call("hello", &Object::new(), Duration::from_secs(5)).code,
        "not_ready"
    );
}

#[test]
fn a_socket_lives_only_in_a_private_folder() {
    let dir = TempDir::new();
    // A bare name (no runtime folder): never the temp folder.
    let bare = format!("brulion-test-bare-{}-control", std::process::id());
    let mut server = ControlSocketServer::new();
    assert!(!server.listen(&bare));
    assert!(!server.error_string().is_empty());
    assert!(!server.is_listening());
    assert!(!std::env::temp_dir().join(&bare).exists());

    // A folder the group or others can write to (the shared /tmp is 1777).
    let shared = dir.path().join("wspólny");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o1777)).unwrap();
    let in_shared = format!("{}/brulion-test-control", shared.display());
    assert!(!server.listen(&in_shared));
    assert!(
        server.error_string().starts_with("Others can access"),
        "{}",
        server.error_string()
    );
    assert!(!Path::new(&in_shared).exists());
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o770)).unwrap();
    assert!(!server.listen(&in_shared));

    // A symbolic link to a private folder: whoever owns the link decides where it points.
    let target = dir.path().join("prywatny");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("dowiązanie")).unwrap();
    assert!(!server.listen(&dir.key("dowiązanie/brulion-test-control")));
    assert!(
        server.error_string().contains("symbolic link"),
        "{}",
        server.error_string()
    );

    // The private folder itself (strictly 0700: group-readable 0750 is rejected).
    let key = format!("{}/brulion-test-control", target.display());
    assert!(server.listen(&key), "{}", server.error_string());
    assert_eq!(server.socket_path(), key);
    let mut c = client(&key);
    assert!(c.connect(SECOND));
    assert_eq!(c.error_string(), "");
    server.close();
    assert!(!Path::new(&key).exists());
    assert!(socket_folder_problem(&key, "x").is_empty());

    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o750)).unwrap();
    assert!(!server.listen(&key));
    assert!(
        server.error_string().starts_with("Others can access"),
        "{}",
        server.error_string()
    );
    assert!(!socket_folder_problem(&key, "x").is_empty());
}

#[test]
fn only_this_users_processes_are_talked_to() {
    let dir = TempDir::new();
    let key = dir.key("rozmówca");
    let listener = UnixListener::bind(&key).unwrap();
    let own = own_uid();
    let stream = UnixStream::connect(&key).unwrap();
    let (accepted, _) = listener.accept().unwrap();
    if cfg!(any(target_os = "linux", target_os = "android")) {
        assert!(own >= 0);
        // A real connection: each end sees this user at the other.
        assert_eq!(peer_uid(&accepted), own);
        assert_eq!(peer_uid(&stream), own);
        assert!(connect_trusted(&key, SECOND).unwrap().is_some());
    }
    assert!(
        connect_trusted(&dir.key("nobody-here"), SECOND)
            .unwrap()
            .is_none()
    );
}

#[test]
fn grants_work_over_the_socket() {
    let dir = TempDir::new();
    let key = dir.key("brulion-test-identity");
    let token = Arc::new(Mutex::new(String::new()));
    let slot = Arc::clone(&token);
    let server = ServerThread::start(&key, move |s| {
        s.set_open(false);
        *slot.lock().unwrap() = s.add_grant("Agent", GrantScope::Full);
    });
    assert!(server.listening());
    let token = token.lock().unwrap().clone();
    assert_eq!(token.len(), 64);

    let mut granted = client(&key);
    granted.set_identity(&token, "Ktoś");
    assert!(granted.connect(SECOND));
    let r = granted.call("state", &Object::new(), Duration::from_secs(5));
    assert!(r.ok, "{}", r.message);
    assert_eq!(r.result.get("client").to_qstring(), "Agent");
    assert!(r.result.get("granted").to_bool());

    // A refused token: connected, but every call answers the refusal (no transport error).
    let mut wrong = client(&key);
    wrong.set_identity("00ff", "");
    assert!(wrong.connect(SECOND));
    let r = wrong.call("state", &Object::new(), Duration::from_secs(5));
    assert!(!r.ok && !r.transport_error);
    assert_eq!(r.code, "unauthorized");
    assert_eq!(
        wrong
            .call("hello", &Object::new(), Duration::from_secs(5))
            .code,
        "unauthorized"
    );
    // No token at all: the closed server refuses the request itself.
    let mut none = client(&key);
    assert!(none.token().is_empty());
    assert!(none.connect(SECOND));
    assert_eq!(
        none.call("state", &Object::new(), Duration::from_secs(5))
            .code,
        "unauthorized"
    );

    // The environment of a program an agent started.
    let env = |name: &str| match name {
        "BRULION_APP_TOKEN" => Some(token.clone()),
        "BRULION_APP_CLIENT" => Some("Żółw\nbłotny".to_owned()),
        _ => None,
    };
    let mut from_env = ControlClient::with_environment(&key, env);
    assert_eq!(from_env.token(), token);
    assert_eq!(from_env.client(), "Żółw błotny");
    assert!(from_env.connect(SECOND));
    let r = from_env.call("state", &Object::new(), Duration::from_secs(5));
    assert!(r.ok, "{}", r.message);
    assert_eq!(r.result.get("client").to_qstring(), "Agent");
}

// ---- The single instance ----------------------------------------------------------------------------

/// A primary in a thread of its own, as the running app is another process.
struct Primary {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    messages: Arc<Mutex<Vec<Vec<u8>>>>,
    refused: Arc<Mutex<Vec<i64>>>,
    listening: bool,
    error: String,
}

impl Primary {
    fn start(key: &str) -> Primary {
        let stop = Arc::new(AtomicBool::new(false));
        let messages = Arc::new(Mutex::new(Vec::new()));
        let refused = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let (key, flag) = (key.to_owned(), Arc::clone(&stop));
        let (seen, refusals) = (Arc::clone(&messages), Arc::clone(&refused));
        let handle = std::thread::spawn(move || {
            let mut instance = SingleInstance::new(&key);
            let listening = instance.listen();
            tx.send((listening, instance.error_string().to_owned()))
                .unwrap();
            while !flag.load(Ordering::SeqCst) {
                for event in instance.poll() {
                    match event {
                        SingleInstanceEvent::Message(m) => seen.lock().unwrap().push(m),
                        SingleInstanceEvent::Refused(uid) => refusals.lock().unwrap().push(uid),
                    }
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let (listening, error) = rx.recv().unwrap();
        Primary {
            stop,
            handle: Some(handle),
            messages,
            refused,
            listening,
            error,
        }
    }

    fn messages(&self) -> Vec<Vec<u8>> {
        self.messages.lock().unwrap().clone()
    }
}

impl Drop for Primary {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
    }
}

#[test]
fn keys_are_per_app_data_folder_in_the_runtime_folder() {
    let runtime = "/run/user/1000";
    let a = instance::key_for("/home/ala/.local/share/Brulion", runtime);
    assert_eq!(
        a,
        instance::key_for("/home/ala/.local/share/Brulion/", runtime)
    );
    assert_ne!(
        instance::key_for("/a", runtime),
        instance::key_for("/b", runtime)
    );
    assert!(a.starts_with("/run/user/1000/brulion-"));
    assert_eq!(a.len(), "/run/user/1000/brulion-".len() + 16);
    assert!(
        a["/run/user/1000/brulion-".len()..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert!(instance::key_for("/home/żółw", runtime).starts_with("/run/user/1000/brulion-"));
    // No runtime folder: the bare name.
    let bare = instance::key_for("/a", "");
    assert!(bare.starts_with("brulion-") && !bare.contains('/'));
    // SHA-1 of "/a" is 2256c6ac80d3eb2693897a53c615c4840981e5aa.
    assert_eq!(bare, "brulion-2256c6ac80d3eb26");
    assert_eq!(
        instance::key_for("/a", "/run/user/1000/"),
        "/run/user/1000/brulion-2256c6ac80d3eb26"
    );
}

#[test]
fn a_second_launch_activates_the_first() {
    let dir = TempDir::new();
    let key = dir.key("brulion-si");
    assert!(!SingleInstance::new(&key).send_to_primary(b"activate", Duration::from_millis(200))); // nobody there yet
    let primary = Primary::start(&key);
    assert!(primary.listening, "{}", primary.error);
    let mut second = SingleInstance::new(&key);
    assert!(second.send_to_primary(b"activate", SECOND));
    wait_until("the first message", || primary.messages().len() == 1);
    assert_eq!(primary.messages()[0], b"activate");
    assert!(second.send_to_primary(b"capture", SECOND));
    wait_until("the second message", || primary.messages().len() == 2);
    assert_eq!(primary.messages()[1], b"capture");
    assert!(primary.refused.lock().unwrap().is_empty()); // a connection of this user
}

#[test]
fn a_simultaneous_launch_does_not_steal_the_socket() {
    let dir = TempDir::new();
    let key = dir.key("brulion-si");
    let first = Primary::start(&key);
    assert!(first.listening);
    let mut second = SingleInstance::new(&key);
    assert!(!second.listen());
    assert!(!second.is_listening());
    assert_eq!(
        second.error_string(),
        "",
        "another instance is the primary: no error"
    );
    assert!(second.send_to_primary(b"activate", SECOND)); // what main() does then
    let mut third = SingleInstance::new(&key);
    assert!(!third.listen());
    assert!(third.send_to_primary(b"today", SECOND));
    wait_until("both messages", || first.messages().len() == 2);
    assert_eq!(first.messages()[1], b"today");
}

#[test]
fn a_message_from_the_command_line_is_delivered_and_a_probe_sends_nothing() {
    let dir = TempDir::new();
    let key = dir.key("brulion-si");
    let mut cli = SingleInstance::new(&key);
    assert!(!cli.is_primary_running(Duration::from_millis(100)));
    let app = Primary::start(&key);
    assert!(app.listening);
    assert!(cli.is_primary_running(SECOND)); // probing sends nothing
    let route = obj(r#"{"view":"journal","date":"2026-12-06"}"#);
    assert!(cli.send_to_primary(&open_message(&route, "/home/ala/Notatki"), SECOND));
    wait_until("the message", || !app.messages().is_empty());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(app.messages().len(), 1, "nothing from the probe");
    let message = parse_message(&app.messages()[0]).unwrap();
    assert_eq!(message.verb, "open");
    assert_eq!(message.payload.value("route"), &Value::Object(route));
    assert_eq!(
        message.payload.value("vault").to_qstring(),
        "/home/ala/Notatki"
    );
}

#[test]
fn a_share_message_arrives_in_one_line_with_its_token() {
    let dir = TempDir::new();
    let key = dir.key("brulion-si");
    let app = Primary::start(&key);
    assert!(app.listening);
    let share = obj(
        r#"{"source":"open","files":[{"path":"/home/ala/Zażółć gęślą\njaźń \"cytat\".md","name":"jaźń.md"},{"path":"/tmp/b.txt"}]}"#,
    );
    let message = share_message(&share, b"tok_123/ABC");
    assert!(!message.contains(&b'\n'));
    let mut second = SingleInstance::new(&key);
    assert!(second.send_to_primary(&message, SECOND));
    assert!(second.send_to_primary(&launch_message("activate", b"x-1"), SECOND));
    wait_until("both messages", || app.messages().len() == 2);
    let received = parse_message(&app.messages()[0]).unwrap();
    assert_eq!(received.verb, "share");
    assert_eq!(received.payload.value("share"), &Value::Object(share));
    assert_eq!(
        received.payload.value("activationToken").to_qstring(),
        "tok_123/ABC"
    );
    let activate = parse_message(&app.messages()[1]).unwrap();
    assert_eq!(activate.verb, "activate");
    assert_eq!(
        activate.payload.value("activationToken").to_qstring(),
        "x-1"
    );
}

#[test]
fn a_stale_socket_and_lock_are_replaced() {
    let dir = TempDir::new();
    let key = dir.key("brulion-si");
    // A socket file left by a crashed instance.
    drop(UnixListener::bind(&key).unwrap());
    // And its lock: a process that is gone (a pid no process has).
    std::fs::write(format!("{key}.lock"), "2147483646\nbrulion\nlocalhost\n").unwrap();
    let next = Primary::start(&key);
    assert!(next.listening, "{}", next.error);
    let mut other = SingleInstance::new(&key);
    assert!(other.send_to_primary(b"activate", SECOND));
    wait_until("the message", || next.messages().len() == 1);
}

#[test]
fn a_live_locks_owner_is_never_replaced() {
    let dir = TempDir::new();
    let lock_path = dir.key("x.lock");
    let first = LockFile::try_lock(&lock_path).unwrap();
    assert_eq!(LockFile::try_lock(&lock_path).unwrap_err(), LockError::Held);
    drop(first);
    assert!(!Path::new(&lock_path).exists());
    let again = LockFile::try_lock(&lock_path).unwrap();
    let body = std::fs::read_to_string(&lock_path).unwrap();
    assert_eq!(body.lines().next().unwrap(), std::process::id().to_string());
    drop(again);
    // A file being written (empty) is a lock someone is taking.
    std::fs::write(&lock_path, "").unwrap();
    assert_eq!(LockFile::try_lock(&lock_path).unwrap_err(), LockError::Held);
}

#[test]
fn the_single_instance_lives_only_in_a_private_folder() {
    let dir = TempDir::new();
    // A bare key (no runtime folder): never the temp folder.
    let bare = format!("brulion-test-bare-{}", std::process::id());
    let mut app = SingleInstance::new(&bare);
    assert!(!app.listen());
    assert!(!app.is_listening());
    assert!(
        app.error_string().contains("runtime folder"),
        "{}",
        app.error_string()
    );
    assert!(!std::env::temp_dir().join(&bare).exists());
    assert!(!std::env::temp_dir().join(format!("{bare}.lock")).exists());
    assert!(!SingleInstance::new(&bare).send_to_primary(b"activate", Duration::from_millis(200)));

    // A folder the group or others can write to.
    let shared = dir.path().join("wspólny");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o1777)).unwrap();
    let mut in_shared = SingleInstance::new(&format!("{}/brulion-test", shared.display()));
    assert!(!in_shared.listen());
    assert!(
        in_shared.error_string().contains("Others can access"),
        "{}",
        in_shared.error_string()
    );
    assert_eq!(std::fs::read_dir(&shared).unwrap().count(), 0);
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o770)).unwrap();
    assert!(!SingleInstance::new(&format!("{}/brulion-test", shared.display())).listen());

    // A symbolic link to a private folder.
    let target = dir.path().join("prywatny");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("dowiązanie")).unwrap();
    let mut through_link = SingleInstance::new(&dir.key("dowiązanie/brulion-test"));
    assert!(!through_link.listen());
    assert!(
        through_link.error_string().contains("symbolic link"),
        "{}",
        through_link.error_string()
    );

    // The private folder itself (0700 allowed; group-readable 0750 rejected).
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o750)).unwrap();
    let key = format!("{}/brulion-test", target.display());
    let mut group_readable = SingleInstance::new(&key);
    assert!(!group_readable.listen());
    assert!(
        group_readable.error_string().contains("Others can access"),
        "{}",
        group_readable.error_string()
    );

    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut primary = SingleInstance::new(&key);
    assert!(primary.listen(), "{}", primary.error_string());
    assert_eq!(primary.error_string(), "");
    let mut second = SingleInstance::new(&key);
    assert!(second.is_primary_running(SECOND));
    assert!(second.send_to_primary(b"today", SECOND));
    assert_eq!(second.error_string(), "");
    let events = {
        let mut got = Vec::new();
        wait_until("the message", || {
            got.extend(primary.poll());
            !got.is_empty()
        });
        got
    };
    assert_eq!(events, [SingleInstanceEvent::Message(b"today".to_vec())]);
}

#[test]
fn a_lock_that_cannot_be_made_is_no_running_primary() {
    let dir = TempDir::new();
    let folder = dir.path().join("zablokowany");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o500)).unwrap();
    // (A superuser can write there all the same: the check is for ordinary users.)
    if own_uid() == 0 {
        return;
    }
    let mut app = SingleInstance::new(&format!("{}/brulion-test", folder.display()));
    assert!(!app.listen());
    assert!(!app.is_listening());
    assert!(!app.error_string().is_empty());
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(app.listen(), "{}", app.error_string()); // tried anew
    assert_eq!(app.error_string(), "");
}
