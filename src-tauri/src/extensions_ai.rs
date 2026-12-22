//! `brulion.ai` of an extension the VM runs (`extensions_vm.rs`): its question goes to the
//! provider of Settings → AI, away from the VM's thread, so that neither the app nor another
//! extension waits for the model.
//!
//! What crosses here is untrusted on both sides. The request is a script's: it was checked and
//! limited by `brulion_ai::request_from` before a ticket was made for it, and it can choose
//! neither the provider nor the address. The answer is a server's: its size is limited by
//! `execute_ai_http_call`, and the API key is taken out of it should a server echo it, so that no
//! key reaches a script (or, through its messages, a note or the log).
//!
//! A request ends with the call it belongs to: when the extension is switched off, unloaded or
//! loaded in another version, when another notebook is opened, or after [`MODEL_TIME`]. Dropping
//! the request's future closes its connection; the app's end ends it like every other task.

#![forbid(unsafe_code)]

use std::sync::{Mutex, TryLockError};
use std::time::Duration;

use brulion_extensions::{Variant, VariantMap, vtext};
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::oneshot;

use crate::ai::{execute_ai_http_call, resolve_provider_settings};
use crate::backend::AppBackend;
use crate::extensions_vm::{ExtensionsVmRuntime, VmNotebook};
use crate::paths::{AiProviderKind, PersistedAiConfig};

/// The longest one answer of the model may take (docs/EXTENSIONS.md "Sandbox and limits").
pub(crate) const MODEL_TIME: Duration = Duration::from_millis(brulion_ai::TIMEOUT_MS as u64);

/// How often a waiting request looks whether its extension may still run.
const CHECK_EVERY: Duration = Duration::from_millis(400);

/// Keys shorter than this are placeholders of local servers ("none", "x"): taking them out of an
/// answer would only spoil it.
const SHORTEST_KEY: usize = 6;

/// A `brulion.ai` call of the VM that waits for its answer.
#[derive(Debug)]
pub(crate) struct AiTicket {
    /// Names the call in the session that made it, and in no other.
    pub id: u64,
    /// The extension that asks, by its id in `extensions.list` (or the one it was loaded under).
    pub extension: String,
    pub request: brulion_ai::Request,
    /// The notes the call wrote before it asked: the window shows them while the model writes.
    pub mutated_paths: Vec<String>,
    /// Ends when the session drops the call: the extension was unloaded, or the session closed.
    pub call_gone: oneshot::Receiver<()>,
}

/// What the model answered to `ticket` of a call made in `notebook`, as `brulion.ai` takes it
/// (`{text, …}` or `{error}`); `None` when the call it belongs to is gone and nothing may be
/// answered any more.
pub(crate) async fn model_answer<R: Runtime>(
    app: &AppHandle<R>,
    notebook: &VmNotebook,
    ticket: &mut AiTicket,
    time: Duration,
) -> Option<VariantMap> {
    let AiTicket {
        extension,
        request,
        call_gone,
        ..
    } = ticket;
    tokio::select! {
        biased;
        _ = call_gone => None,
        () = until_withdrawn(app, notebook, extension) => None,
        answer = ask_provider(app, request, time) => Some(answer),
        () = tokio::time::sleep(time) => Some(refusal(&no_answer_within(time))),
    }
}

/// `brulion.ai`'s answer for a request that was not made or failed.
pub(crate) fn refusal(why: &str) -> VariantMap {
    let mut answer = VariantMap::new();
    answer.insert("error".into(), vtext(why));
    answer
}

fn no_answer_within(time: Duration) -> String {
    let seconds = time.as_secs();
    if seconds >= 120 {
        format!("no answer within {} minutes", seconds / 60)
    } else {
        format!("no answer within {seconds} s")
    }
}

/// Asks the provider of Settings → AI.
async fn ask_provider<R: Runtime>(
    app: &AppHandle<R>,
    request: &brulion_ai::Request,
    time: Duration,
) -> VariantMap {
    let for_config = app.clone();
    let config = tauri::async_runtime::spawn_blocking(move || {
        let state = for_config.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.ai_config()
    })
    .await;
    let config: PersistedAiConfig = match config {
        Ok(config) => config,
        Err(e) => return refusal(&format!("the AI settings could not be read: {e}")),
    };
    if config.provider == AiProviderKind::None {
        return refusal("no AI provider is set up (Settings → AI)");
    }
    let settings = match resolve_provider_settings(app, &config).await {
        Ok(settings) => settings,
        Err(why) => return without_key(refusal(&why), &config.api_key),
    };
    let call = match brulion_ai::http_request(&settings, request, false) {
        Ok(call) => call,
        Err(why) => return without_key(refusal(&why), &settings.api_key),
    };
    let time_ms = u64::try_from(time.as_millis())
        .unwrap_or(u64::MAX)
        .min(u64::from(brulion_ai::TIMEOUT_MS));
    let response = execute_ai_http_call(&call, time_ms).await;
    if response.timed_out {
        return refusal(&no_answer_within(time));
    }
    let reply = brulion_ai::read_reply(&settings, &response);
    without_key(reply.to_variant(), &settings.api_key)
}

/// `answer` with the API key taken out of every text in it.
fn without_key(answer: VariantMap, key: &str) -> VariantMap {
    let key = key.trim();
    if key.len() < SHORTEST_KEY {
        return answer;
    }
    answer
        .into_iter()
        .map(|(name, value)| (name, hide_in(value, key)))
        .collect()
}

fn hide_in(value: Variant, key: &str) -> Variant {
    match value {
        Variant::String(text) if text.contains(key) => Variant::String(text.replace(key, "•••")),
        Variant::StringList(list) => {
            Variant::StringList(list.into_iter().map(|t| t.replace(key, "•••")).collect())
        }
        Variant::List(list) => Variant::List(list.into_iter().map(|v| hide_in(v, key)).collect()),
        Variant::Map(map) => Variant::Map(without_key(map, key)),
        other => other,
    }
}

/// Ends once `extension` may not run any more in `notebook`: it was switched off, another
/// notebook is open, or none. (An extension unloaded in the VM ends its call there, at once.)
async fn until_withdrawn<R: Runtime>(app: &AppHandle<R>, notebook: &VmNotebook, extension: &str) {
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tick.tick().await;
        if !may_run(app, notebook, extension) {
            return;
        }
    }
}

fn may_run<R: Runtime>(app: &AppHandle<R>, notebook: &VmNotebook, extension: &str) -> bool {
    let state = app.state::<Mutex<AppBackend>>();
    let backend = match state.try_lock() {
        Ok(backend) => backend,
        Err(TryLockError::Poisoned(e)) => e.into_inner(),
        // The app is busy with a request: look again at the next tick rather than hold up the
        // async runtime.
        Err(TryLockError::WouldBlock) => return true,
    };
    VmNotebook::of_backend(&backend).as_ref() == Some(notebook)
        && (backend.is_extension_enabled(extension)
            || app
                .try_state::<ExtensionsVmRuntime>()
                .is_some_and(|vm| vm.is_live(extension)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Instant;

    use serde_json::{Value, json};
    use tauri::test::MockRuntime;

    use crate::extensions_vm::tests::approve;
    use crate::extensions_vm::{
        ExtCommandResultDto, ext_vm_answer_question, ext_vm_dispatch_action, run_command_within,
    };

    const KEY: &str = "sk-tajny-klucz-1234567890";
    const LONG: Duration = Duration::from_secs(60);

    /// How the loopback server answers a request.
    #[derive(Clone)]
    enum Reply {
        /// With this status and body.
        With(u16, String),
        /// With this body once [`ModelServer::release`] is called.
        Later(String),
        /// Never: it waits until the client is gone.
        Never,
    }

    /// An OpenAI-compatible server on the loopback.
    struct ModelServer {
        url: String,
        /// The head and the body of every request.
        requests: Arc<Mutex<Vec<(String, Value)>>>,
        released: Arc<AtomicBool>,
        /// Connections the client closed before they were answered.
        left: Arc<AtomicBool>,
    }

    fn completion(text: &str) -> String {
        json!({
            "id": "x", "object": "chat.completion", "model": "model-próbny",
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": text },
                          "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 7, "completion_tokens": 3 }
        })
        .to_string()
    }

    impl ModelServer {
        fn start(reply: Reply) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let server = Self {
                url: format!("http://{}/v1", listener.local_addr().unwrap()),
                requests: Arc::default(),
                released: Arc::default(),
                left: Arc::default(),
            };
            let (requests, released, left) = (
                Arc::clone(&server.requests),
                Arc::clone(&server.released),
                Arc::clone(&server.left),
            );
            thread::spawn(move || {
                for socket in listener.incoming() {
                    let Ok(mut socket) = socket else { return };
                    let reply = reply.clone();
                    let (requests, released, left) = (
                        Arc::clone(&requests),
                        Arc::clone(&released),
                        Arc::clone(&left),
                    );
                    thread::spawn(move || {
                        let mut reader = BufReader::new(socket.try_clone().unwrap());
                        let (mut head, mut length) = (String::new(), 0usize);
                        loop {
                            let mut line = String::new();
                            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            if line == "\r\n" {
                                break;
                            }
                            if let Some(v) =
                                line.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                length = v.trim().parse().unwrap_or(0);
                            }
                            head.push_str(&line);
                        }
                        let mut body = vec![0; length];
                        reader.read_exact(&mut body).unwrap();
                        requests
                            .lock()
                            .unwrap()
                            .push((head, serde_json::from_slice(&body).unwrap()));
                        let (status, body) = match reply {
                            Reply::With(status, body) => (status, body),
                            Reply::Later(_) | Reply::Never => {
                                // The client sends nothing more: a read that ends is its leaving.
                                socket
                                    .set_read_timeout(Some(Duration::from_millis(20)))
                                    .unwrap();
                                loop {
                                    if let Reply::Later(body) = &reply
                                        && released.load(Ordering::SeqCst)
                                    {
                                        break (200, body.clone());
                                    }
                                    let mut byte = [0u8; 1];
                                    if matches!(socket.read(&mut byte), Ok(0)) {
                                        left.store(true, Ordering::SeqCst);
                                        return;
                                    }
                                }
                            }
                        };
                        let _ = write!(
                            socket,
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                    });
                }
            });
            server
        }

        fn asked(&self) -> usize {
            self.requests.lock().unwrap().len()
        }

        fn release(&self) {
            self.released.store(true, Ordering::SeqCst);
        }
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(20), "{what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// The app with a notebook whose extensions are approved and switched on.
    struct Stage {
        app: tauri::App<MockRuntime>,
        root: PathBuf,
        dir: tempfile::TempDir,
    }

    impl Stage {
        fn new(extensions: &[(&str, &str, &str)], server: Option<&ModelServer>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("Notatnik");
            fs::create_dir_all(&root).unwrap();
            for (name, permissions, code) in extensions {
                let rel = format!("{name}.md");
                fs::write(
                    root.join(&rel),
                    format!(
                        "---\ntags: [extension]\npermissions: [{permissions}]\n---\n\n\
                         ```luau\n{code}\n```\n"
                    ),
                )
                .unwrap();
                approve(&root, &rel);
            }
            let app = tauri::test::mock_app();
            app.manage(Mutex::new(AppBackend::with_state_path_and_default_vault(
                Some(dir.path().join("config").join("shell-state.json")),
                Some(root.clone()),
            )));
            app.manage(ExtensionsVmRuntime::new());
            app.manage(crate::local_ai::LocalLlamaRuntime::default());
            let stage = Self { app, root, dir };
            stage.rpc("vault.open", json!({ "path": stage.root }));
            for (name, _, _) in extensions {
                stage.switch(name, true);
            }
            if let Some(server) = server {
                stage
                    .app
                    .state::<Mutex<AppBackend>>()
                    .lock()
                    .unwrap()
                    .set_ai_config_persisted(PersistedAiConfig {
                        provider: AiProviderKind::Openai,
                        base_url: server.url.clone(),
                        model: "model-próbny".to_owned(),
                        api_key: KEY.to_owned(),
                        ..PersistedAiConfig::default()
                    });
            }
            stage
        }

        fn rpc(&self, method: &str, params: Value) -> Value {
            self.app
                .state::<Mutex<AppBackend>>()
                .lock()
                .unwrap()
                .dispatch(method, params)
                .unwrap_or_else(|e| panic!("{method}: {e:?}"))
        }

        fn switch(&self, name: &str, on: bool) {
            self.rpc(
                "extensions.toggle",
                json!({ "id": format!("page:{name}.md"), "enabled": on }),
            );
        }

        /// Starts `command` of the extension page `name`; its result by joining the thread.
        fn start(
            &self,
            name: &str,
            command: &str,
            time: Duration,
        ) -> thread::JoinHandle<ExtCommandResultDto> {
            let app = self.app.handle().clone();
            let (id, command) = (format!("page:{name}.md"), command.to_owned());
            thread::spawn(move || {
                tauri::async_runtime::block_on(run_command_within(
                    &app,
                    time,
                    id,
                    command,
                    None,
                    Some("Żółta strona".to_owned()),
                ))
                .unwrap()
            })
        }

        fn run(&self, name: &str, command: &str) -> ExtCommandResultDto {
            self.start(name, command, LONG).join().unwrap()
        }
    }

    /// Asks the model about the page on screen, writes the answer down and gives it back.
    const ASKS: &str = r#"brulion.command("pytaj", function(ctx)
    local text, reply = brulion.ai({ system = "Odpowiadaj po polsku", prompt = "Streść: " .. ctx.page })
    brulion.write("Odpowiedź", text .. "\n")
    return text .. "|" .. reply.model .. "|" .. tostring(reply.outputTokens)
end)"#;

    #[test]
    fn an_answer_comes_back_and_the_vm_serves_others_while_the_model_writes() {
        let server = ModelServer::start(Reply::Later(completion("Zażółć gęślą jaźń")));
        let stage = Stage::new(
            &[
                ("Pytacz", "ai, write", ASKS),
                (
                    "Inne",
                    "",
                    "brulion.command('licz', function() return 'policzone' end)",
                ),
            ],
            Some(&server),
        );
        let asking = stage.start("Pytacz", "pytaj", LONG);
        wait_until("the server is asked", || server.asked() == 1);

        // The model is still writing: another extension's command and the app's own requests go on.
        let other = stage.run("Inne", "licz");
        assert_eq!(other.output, "policzone", "{:?}", other.error);
        assert!(!asking.is_finished());
        stage.rpc("extensions.list", json!({}));

        server.release();
        let done = asking.join().unwrap();
        assert!(done.ok, "{:?}", done.error);
        assert_eq!(done.output, "Zażółć gęślą jaźń|model-próbny|3");
        assert_eq!(done.mutated_paths, ["Odpowiedź.md"]);
        assert_eq!(
            fs::read_to_string(stage.root.join("Odpowiedź.md")).unwrap(),
            "Zażółć gęślą jaźń\n"
        );

        let requests = server.requests.lock().unwrap();
        let (head, body) = &requests[0];
        assert!(
            head.contains(&format!("Bearer {KEY}")),
            "the provider gets the key: {head}"
        );
        assert_eq!(body["model"], "model-próbny");
        let sent = body["messages"].to_string();
        assert!(sent.contains("Odpowiadaj po polsku"), "{sent}");
        assert!(sent.contains("Streść: Żółta strona"), "{sent}");
    }

    #[test]
    fn without_the_permission_or_a_provider_nothing_is_asked() {
        let server = ModelServer::start(Reply::With(200, completion("nie powinno")));
        let caught = r#"brulion.command("pytaj", function()
    local ok, why = pcall(brulion.ai, "Cześć")
    return tostring(ok) .. ": " .. tostring(why)
end)"#;
        let stage = Stage::new(
            &[("Bez zgody", "write", ASKS), ("Łapie", "ai", caught)],
            Some(&server),
        );
        let refused = stage.run("Bez zgody", "pytaj");
        assert!(!refused.ok);
        assert!(
            refused
                .error
                .as_deref()
                .is_some_and(|e| e.contains("permission denied: ai")),
            "{:?}",
            refused.error
        );
        assert_eq!(server.asked(), 0);

        // No provider: a clean error at the script's line, which `pcall` catches.
        stage
            .app
            .state::<Mutex<AppBackend>>()
            .lock()
            .unwrap()
            .set_ai_config_persisted(PersistedAiConfig::default());
        let told = stage.run("Łapie", "pytaj");
        assert!(told.ok, "{:?}", told.error);
        assert!(told.output.starts_with("false: "), "{}", told.output);
        assert!(
            told.output
                .contains("brulion.ai: no AI provider is set up (Settings → AI)"),
            "{}",
            told.output
        );
        assert_eq!(server.asked(), 0);
    }

    #[test]
    fn a_servers_error_is_told_without_the_key_it_repeats() {
        let body = json!({ "error": { "message": format!("Zły klucz {KEY}, zażółć") } });
        let server = ModelServer::start(Reply::With(401, body.to_string()));
        let stage = Stage::new(&[("Pytacz", "ai, write", ASKS)], Some(&server));
        let failed = stage.run("Pytacz", "pytaj");
        let why = failed.error.expect("an error");
        assert!(!failed.ok && why.contains("HTTP 401"), "{why}");
        assert!(why.contains("Zły klucz •••, zażółć"), "{why}");
        assert!(!why.contains(KEY), "{why}");
        assert!(!stage.root.join("Odpowiedź.md").exists());

        // Nor may an answer carry it.
        let mut answer = VariantMap::new();
        answer.insert("text".into(), vtext(format!("klucz to {KEY}.")));
        answer.insert(
            "toolCalls".into(),
            Variant::List(vec![Variant::Map(VariantMap::from([(
                "input".to_owned(),
                Variant::StringList(vec![KEY.to_owned()]),
            )]))]),
        );
        let clean = format!("{:?}", without_key(answer.clone(), KEY));
        assert!(
            !clean.contains(KEY) && clean.contains("klucz to •••."),
            "{clean}"
        );
        assert_eq!(
            without_key(answer.clone(), "k"),
            answer,
            "a placeholder hides nothing"
        );
    }

    #[test]
    fn a_model_that_never_answers_ends_with_the_time_limit() {
        let server = ModelServer::start(Reply::Never);
        let stage = Stage::new(&[("Pytacz", "ai, write", ASKS)], Some(&server));
        let started = Instant::now();
        let failed = stage
            .start("Pytacz", "pytaj", Duration::from_millis(600))
            .join()
            .unwrap();
        assert!(started.elapsed() < Duration::from_secs(15));
        let why = failed.error.expect("an error");
        assert!(why.contains("brulion.ai: no answer within"), "{why}");
        wait_until("the connection is closed", || {
            server.left.load(Ordering::SeqCst)
        });
        // The extension goes on afterwards.
        assert!(
            !stage
                .start("Pytacz", "pytaj", Duration::from_millis(300))
                .join()
                .unwrap()
                .ok
        );
    }

    #[test]
    fn switched_off_unloaded_or_in_another_notebook_the_request_ends() {
        let notes_of = |stage: &Stage| stage.root.join("Odpowiedź.md").exists();
        let ended = |result: &ExtCommandResultDto| {
            assert!(!result.ok);
            let why = result.error.as_deref().unwrap_or_default();
            assert!(why.contains("request to the AI model ended"), "{why}");
        };

        // Switched off: the VM is not asked anything, the request ends all the same.
        let server = ModelServer::start(Reply::Later(completion("za późno")));
        let stage = Stage::new(&[("Pytacz", "ai, write", ASKS)], Some(&server));
        let asking = stage.start("Pytacz", "pytaj", LONG);
        wait_until("the server is asked", || server.asked() == 1);
        let withdrawn = Instant::now();
        stage.switch("Pytacz", false);
        ended(&asking.join().unwrap());
        assert!(
            withdrawn.elapsed() < LONG / 4,
            "it ends at once, not with the time limit"
        );
        wait_until("the connection is closed", || {
            server.left.load(Ordering::SeqCst)
        });
        assert!(!notes_of(&stage));

        // On again, with the server answering: nothing of the old call is left in the way.
        stage.switch("Pytacz", true);
        server.release();
        let again = stage.run("Pytacz", "pytaj");
        assert!(again.ok, "{:?}", again.error);
        fs::remove_file(stage.root.join("Odpowiedź.md")).unwrap();

        // Changed while it waits: the answer belongs to code that no longer runs.
        server.released.store(false, Ordering::SeqCst);
        let asking = stage.start("Pytacz", "pytaj", LONG);
        wait_until("the server is asked", || server.asked() == 3);
        let page = stage.root.join("Pytacz.md");
        let code = fs::read_to_string(&page).unwrap();
        fs::write(&page, code.replace("Streść", "Zmienione")).unwrap();
        server.release();
        ended(&asking.join().unwrap());
        assert!(!notes_of(&stage));
        fs::write(&page, code).unwrap();

        // Another notebook opened while it waits.
        server.released.store(false, Ordering::SeqCst);
        let asking = stage.start("Pytacz", "pytaj", LONG);
        wait_until("the server is asked", || server.asked() == 4);
        let other = stage.dir.path().join("Inny");
        fs::create_dir_all(&other).unwrap();
        let withdrawn = Instant::now();
        stage.rpc("vault.open", json!({ "path": other }));
        ended(&asking.join().unwrap());
        assert!(withdrawn.elapsed() < LONG / 4);
        assert!(!notes_of(&stage) && !other.join("Odpowiedź.md").exists());
    }

    #[test]
    fn an_action_goes_through_a_question_and_the_model_and_draws_its_view() {
        let server = ModelServer::start(Reply::With(200, completion("żółw")));
        let code = r#"local last = "nic"
brulion.view("main", function() return { brulion.ui.heading("Jest: " .. last) } end, {
    zwierz = function()
        last = brulion.ai("Jakie zwierzę?")
        return { message = "Gotowe: " .. last, tone = "success" }
    end,
})
brulion.command("dwa", function()
    local kto = brulion.ask("Kto?")
    return kto .. ": " .. brulion.ai("Co lubi " .. kto .. "?") .. " " .. brulion.ai("Na pewno?")
end)"#;
        let stage = Stage::new(&[("Widok", "ai", code)], Some(&server));
        let id = "page:Widok.md".to_owned();
        let act = tauri::async_runtime::block_on(ext_vm_dispatch_action(
            stage.app.handle().clone(),
            id.clone(),
            None,
            "zwierz".to_owned(),
            None,
            None,
        ))
        .unwrap();
        assert!(act.ok, "{:?}", act.error);
        assert_eq!(act.toast.as_deref(), Some("Gotowe: żółw"));
        assert_eq!(act.toast_tone.as_deref(), Some("success"));
        assert_eq!(act.view.title, "Jest: żółw");

        let asked = stage.run("Widok", "dwa").question.expect("a question");
        let done = tauri::async_runtime::block_on(ext_vm_answer_question(
            stage.app.handle().clone(),
            asked.serial,
            Some(asked.is_wasm),
            None,
            Some(json!("Łoś")),
        ))
        .unwrap();
        assert_eq!(done.output, "Łoś: żółw żółw", "{:?}", done.error);
        assert_eq!(server.asked(), 3);
    }

    #[test]
    fn a_script_that_asks_for_ever_is_ended() {
        let server = ModelServer::start(Reply::With(200, completion("ok")));
        let code = r#"brulion.command("w kółko", function()
    while true do pcall(brulion.ai, "jeszcze raz") end
end)
brulion.command("bez pytania", function()
    while true do pcall(brulion.ai, {}) end
end)
brulion.command("model", function()
    local m = brulion.aiModel()
    return m.provider .. " " .. m.model
end)
brulion.command("za długie", function()
    return brulion.ai(string.rep("ż", 200001))
end)"#;
        let stage = Stage::new(&[("Pętla", "ai", code)], Some(&server));
        for command in ["w kółko", "bez pytania"] {
            let ended = stage.run("Pętla", command);
            let why = ended.error.expect("an error");
            assert!(why.contains("asked more than 64 times"), "{command}: {why}");
        }
        assert_eq!(
            server.asked(),
            64,
            "a request without a prompt is never sent"
        );
        assert_eq!(stage.run("Pętla", "model").output, "openai model-próbny");
        let long = stage.run("Pętla", "za długie").error.expect("an error");
        assert!(long.contains("the request is too long"), "{long}");
        assert_eq!(server.asked(), 64);
    }
}
