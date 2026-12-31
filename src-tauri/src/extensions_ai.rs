//! `brulion.ai` of an extension the VM runs (`extensions_vm.rs`): its question goes to the
//! provider of Settings → AI, away from the VM's thread, so that neither the app nor another
//! extension waits for the model.
//!
//! What crosses here is untrusted on both sides. The request is a script's: it was checked and
//! limited by `brulion_ai::request_from` before a ticket was made for it, and it can choose
//! neither the provider nor the address. The answer is a server's: its size is limited by
//! `execute_ai_http_call`, and the API key and the provider's address are taken out of it should
//! a server echo them, so that neither reaches a script (or, through its messages, a note or the
//! log).
//!
//! A request ends with the call it belongs to: when the app is locked, when the extension is
//! switched off, unloaded or loaded in another version, when another notebook is opened, or after
//! [`MODEL_TIME`]; a reaction's also when Restricted Mode is switched on. Dropping the request's future closes its connection; the app's end ends it
//! like every other task.

#![forbid(unsafe_code)]

use std::sync::{Mutex, TryLockError};
use std::time::Duration;

use brulion_extensions::{Variant, VariantMap, vtext};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_http::reqwest;
use tokio::sync::oneshot;

use crate::ai::{execute_ai_http_call, resolve_provider_settings};
use crate::backend::AppBackend;
use crate::extensions_vm::{ExtensionsVmRuntime, VmNotebook};
use crate::paths::{AiProviderKind, PersistedAiConfig};

/// The longest one answer of the model may take (docs/EXTENSIONS.md "Sandbox and limits").
pub(crate) const MODEL_TIME: Duration = Duration::from_millis(brulion_ai::TIMEOUT_MS as u64);

/// How often a waiting request looks whether its extension may still run.
const CHECK_EVERY: Duration = Duration::from_millis(400);

/// Keys (and names in an address) shorter than this are placeholders of local servers ("none",
/// "x"): taking them out of an answer would only spoil it.
const SHORTEST_KEY: usize = 6;

/// What a script is told when no request can be made with the settings. The reason may name files
/// of this device or the provider's address: it goes to the app's log.
const UNUSABLE: &str = "the AI provider cannot be used (Settings → AI)";

/// A `brulion.ai` call of the VM that waits for its answer.
#[derive(Debug)]
pub(crate) struct AiTicket {
    /// Names the call in the session that made it, and in no other.
    pub id: u64,
    /// The extension that asks, by its id in `extensions.list` (or the one it was loaded under).
    pub extension: String,
    /// A reaction asks (`brulion.on`): nobody called it, and Restricted Mode ends it.
    pub is_reaction: bool,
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
        is_reaction,
        request,
        call_gone,
        ..
    } = ticket;
    tokio::select! {
        biased;
        _ = call_gone => None,
        () = until_withdrawn(app, notebook, extension, *is_reaction) => None,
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
    let unusable = |why: &str, secrets: &[String]| {
        log::warn!(
            "brulion.ai: no request can be made: {}",
            without(why, secrets)
        );
        refusal(UNUSABLE)
    };
    let settings = match resolve_provider_settings(app, &config).await {
        Ok(settings) => settings,
        Err(why) => {
            return unusable(&why, &secrets_of(&config.api_key, &config.base_url, true));
        }
    };
    let call = match brulion_ai::http_request(&settings, request, false) {
        Ok(call) => call,
        Err(why) => {
            return unusable(
                &why,
                &secrets_of(&settings.api_key, &settings.base_url, true),
            );
        }
    };
    let time_ms = u64::try_from(time.as_millis())
        .unwrap_or(u64::MAX)
        .min(u64::from(brulion_ai::TIMEOUT_MS));
    let response = execute_ai_http_call(&call, time_ms).await;
    if response.timed_out {
        return refusal(&no_answer_within(time));
    }
    let reply = brulion_ai::read_reply(&settings, &response);
    let secrets = secrets_of(&settings.api_key, &settings.base_url, !reply.ok);
    without_secrets(reply.to_variant(), &secrets)
}

/// What no script may learn of the provider: its key, its address and the name and password in
/// it. In an error (`is_error`) also the bare host, which a model's answer may well be about.
/// The longest first, so that none leaves a part of another behind.
fn secrets_of(api_key: &str, base_url: &str, is_error: bool) -> Vec<String> {
    let mut secrets = vec![api_key.trim().to_owned()];
    let base_url = base_url.trim().trim_end_matches('/');
    secrets.push(base_url.to_owned());
    if let Ok(mut url) = reqwest::Url::parse(base_url) {
        secrets.push(url.password().unwrap_or_default().to_owned());
        secrets.push(url.username().to_owned());
        let host = url.host_str().unwrap_or_default().to_owned();
        let _ = url.set_username("");
        let _ = url.set_password(None);
        secrets.push(url.as_str().trim_end_matches('/').to_owned());
        if is_error {
            if let Some(port) = url.port() {
                secrets.push(format!("{host}:{port}"));
            }
            secrets.push(host);
        }
    }
    secrets.retain(|secret| secret.chars().count() >= SHORTEST_KEY);
    secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    secrets.dedup();
    secrets
}

/// `text` with every one of `secrets` taken out.
fn without(text: &str, secrets: &[String]) -> String {
    secrets.iter().fold(text.to_owned(), |text, secret| {
        text.replace(secret.as_str(), "•••")
    })
}

/// `answer` with `secrets` taken out of every text and name in it.
fn without_secrets(answer: VariantMap, secrets: &[String]) -> VariantMap {
    answer
        .into_iter()
        .map(|(name, value)| (without(&name, secrets), hide_in(value, secrets)))
        .collect()
}

fn hide_in(value: Variant, secrets: &[String]) -> Variant {
    match value {
        Variant::String(text) => Variant::String(without(&text, secrets)),
        Variant::StringList(list) => {
            Variant::StringList(list.iter().map(|t| without(t, secrets)).collect())
        }
        Variant::List(list) => {
            Variant::List(list.into_iter().map(|v| hide_in(v, secrets)).collect())
        }
        Variant::Map(map) => Variant::Map(without_secrets(map, secrets)),
        other => other,
    }
}

/// Ends once `extension` may not run any more in `notebook`: the app is locked, it was switched
/// off, another notebook is open, or none, or Restricted Mode is on and a reaction asked. (An
/// extension unloaded in the VM ends its call there, at once.)
async fn until_withdrawn<R: Runtime>(
    app: &AppHandle<R>,
    notebook: &VmNotebook,
    extension: &str,
    is_reaction: bool,
) {
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tick.tick().await;
        let restricted = is_reaction && !app.state::<ExtensionsVmRuntime>().feed().may_run();
        if restricted || !may_run(app, notebook, extension) {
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
    !backend.is_locked()
        && VmNotebook::of_backend(&backend).as_ref() == Some(notebook)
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
        ExtCommandResultDto, LiveExtensionSnapshot, ext_vm_answer_question, ext_vm_dispatch_action,
        ext_vm_eval_console, ext_vm_eval_macro, ext_vm_list, ext_vm_render_view,
        run_command_within,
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
            Self::start_at(0, reply)
        }

        fn start_at(port: u16, reply: Reply) -> Self {
            let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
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
            let asking = self.start_by_id(&format!("page:{name}.md"), command, time);
            thread::spawn(move || asking.join().unwrap().unwrap())
        }

        /// [`Self::start`] of the extension `id`, with what the window gets of it.
        fn start_by_id(
            &self,
            id: &str,
            command: &str,
            time: Duration,
        ) -> thread::JoinHandle<Result<ExtCommandResultDto, String>> {
            let app = self.app.handle().clone();
            let (id, command) = (id.to_owned(), command.to_owned());
            thread::spawn(move || {
                tauri::async_runtime::block_on(run_command_within(
                    &app,
                    time,
                    id,
                    command,
                    None,
                    Some("Żółta strona".to_owned()),
                ))
            })
        }

        fn set_ai(&self, config: PersistedAiConfig) {
            self.app
                .state::<Mutex<AppBackend>>()
                .lock()
                .unwrap()
                .set_ai_config_persisted(config);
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
        answer.insert(format!("nagłówek {KEY}"), vtext("x"));
        let clean = format!(
            "{:?}",
            without_secrets(answer.clone(), &secrets_of(KEY, "", false))
        );
        assert!(
            !clean.contains(KEY) && clean.contains("klucz to •••."),
            "{clean}"
        );
        assert_eq!(
            without_secrets(answer.clone(), &secrets_of("k", "", false)),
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
    fn a_locked_app_ends_the_request_and_runs_nothing_until_it_is_unlocked() {
        let server = ModelServer::start(Reply::Later(completion("Zażółć")));
        let code = format!(
            "{ASKS}\nbrulion.view('main', function() return {{ brulion.ui.heading('Tajne') }} end, \
             {{ nic = function() end }})\nbrulion.macro('m', function() return 'tajne' end)"
        );
        let stage = Stage::new(&[("Pytacz", "ai, write", code.as_str())], Some(&server));
        let app = stage.app.handle();
        // Loaded for this run: it has no switch and no approval that a lock could hide.
        let notebook =
            VmNotebook::of_backend(&app.state::<Mutex<AppBackend>>().lock().unwrap()).unwrap();
        let loaded = app
            .state::<ExtensionsVmRuntime>()
            .load_live_blocking(
                &notebook,
                true,
                LiveExtensionSnapshot {
                    id: "na-zywo".to_owned(),
                    title: "Na żywo".to_owned(),
                    source: code.clone(),
                    permissions: vec!["ai".to_owned(), "write".to_owned()],
                    who: "test".to_owned(),
                    wasm_base64: None,
                },
            )
            .unwrap();
        assert!(loaded.result.ok, "{:?}", loaded.result.error);
        stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
        let note = stage.root.join("Odpowiedź.md");
        let refused = |what: &str, res: Result<String, String>| {
            let why = res.expect_err(what);
            assert!(why.starts_with("locked: "), "{what}: {why}");
        };
        let ids = ["page:Pytacz.md", "na-zywo"];

        for (n, id) in ids.into_iter().enumerate() {
            // Locked while the server holds the answer.
            server.left.store(false, Ordering::SeqCst);
            let asking = stage.start_by_id(id, "pytaj", LONG);
            wait_until("the server is asked", || server.asked() == 2 * n + 1);
            let locked = Instant::now();
            stage.rpc("lock.lock", json!({}));
            let ended = asking.join().unwrap().unwrap();
            assert!(locked.elapsed() < LONG / 4, "{id}: it ends at once");
            assert!(
                ended.error.as_deref().is_some_and(|e| e.contains("locked")),
                "{:?}",
                ended.error
            );
            wait_until("the connection is closed", || {
                server.left.load(Ordering::SeqCst)
            });

            // Locked: nothing runs, and nothing is told of the notebook.
            use tauri::async_runtime::block_on;
            let shown = |value: &dyn std::fmt::Debug| format!("{value:?}");
            let s = str::to_owned;
            refused(
                "a view",
                block_on(ext_vm_render_view(
                    app.clone(),
                    s(id),
                    None,
                    None,
                    None,
                    None,
                ))
                .map(|v| shown(&v)),
            );
            refused(
                "an action",
                block_on(ext_vm_dispatch_action(
                    app.clone(),
                    s(id),
                    None,
                    s("nic"),
                    None,
                    None,
                ))
                .map(|v| shown(&v)),
            );
            refused(
                "a command",
                stage
                    .start_by_id(id, "pytaj", LONG)
                    .join()
                    .unwrap()
                    .map(|v| shown(&v)),
            );
            refused(
                "an answer",
                block_on(ext_vm_answer_question(app.clone(), 1, None, None, None))
                    .map(|v| shown(&v)),
            );
            refused(
                "the console",
                block_on(ext_vm_eval_console(
                    app.clone(),
                    s("return #brulion.pages()"),
                    None,
                ))
                .map(|v| shown(&v)),
            );
            refused(
                "a macro",
                block_on(ext_vm_eval_macro(app.clone(), s(id), s("m"), None, None))
                    .map(|v| shown(&v)),
            );
            refused(
                "the list",
                block_on(ext_vm_list(app.clone(), None)).map(|v| shown(&v)),
            );
            stage.rpc("lock.unlock", json!({ "passphrase": "4829" }));

            // Locked in the very moment the answer comes: the script does not get it.
            let asking = stage.start_by_id(id, "pytaj", LONG);
            wait_until("the server is asked", || server.asked() == 2 * n + 2);
            stage.rpc("lock.lock", json!({}));
            server.release();
            assert!(!asking.join().unwrap().unwrap().ok);
            assert!(!note.exists(), "{id} wrote into a locked notebook");
            server.released.store(false, Ordering::SeqCst);
            stage.rpc("lock.unlock", json!({ "passphrase": "4829" }));
        }

        // Unlocked, everything is as before.
        server.release();
        for id in ids {
            let done = stage
                .start_by_id(id, "pytaj", LONG)
                .join()
                .unwrap()
                .unwrap();
            assert!(done.ok, "{id}: {:?}", done.error);
            assert_eq!(fs::read_to_string(&note).unwrap(), "Zażółć\n");
            fs::remove_file(&note).unwrap();
            let view = tauri::async_runtime::block_on(ext_vm_render_view(
                app.clone(),
                id.to_owned(),
                None,
                None,
                None,
                None,
            ))
            .unwrap();
            assert_eq!(view.title, "Tajne", "{:?}", view.error);
        }
    }

    #[test]
    fn neither_the_providers_address_nor_a_models_path_reaches_a_script() {
        let caught = r#"brulion.command("pytaj", function()
    local ok, why = pcall(brulion.ai, "Cześć")
    return tostring(ok) .. ": " .. tostring(why)
end)"#;
        // A server (or a proxy before it) that repeats the address it was asked at.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let base = format!("http://zofia.k:sekret77@127.0.0.1:{port}/v1");
        let body = json!({ "error": { "message": format!(
            "zażółć: {base}/chat/completions, http://127.0.0.1:{port}/v1, zofia.k / sekret77"
        ) } });
        let server = ModelServer::start_at(port, Reply::With(502, body.to_string()));
        let stage = Stage::new(&[("Łapie", "ai", caught)], None);
        let config = PersistedAiConfig {
            provider: AiProviderKind::Openai,
            base_url: format!("{base}/"),
            model: "model".to_owned(),
            ..PersistedAiConfig::default()
        };
        stage.set_ai(config.clone());
        let told = stage.run("Łapie", "pytaj").output;
        assert_eq!(server.asked(), 1);
        assert!(
            told.contains("HTTP 502") && told.contains("zażółć: •••"),
            "{told}"
        );
        for part in ["127.0.0.1", &port.to_string(), "zofia.k", "sekret77"] {
            assert!(!told.contains(part), "{part} in {told}");
        }

        // Settings no request can be made with, and a model whose file is gone.
        for unusable in [
            PersistedAiConfig {
                base_url: "ftp://zofia.k:sekret77@dom.example".to_owned(),
                ..config.clone()
            },
            PersistedAiConfig {
                provider: AiProviderKind::Local,
                model: "/nie/ma/zofia.gguf".to_owned(),
                base_url: String::new(),
                ..config.clone()
            },
        ] {
            stage.set_ai(unusable);
            let told = stage.run("Łapie", "pytaj").output;
            assert!(
                told.ends_with("brulion.ai: the AI provider cannot be used (Settings → AI)"),
                "{told}"
            );
        }
        assert_eq!(server.asked(), 1);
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
brulion.command("z przerwami", function()
    while true do
        for _ = 1, 40 do pcall(brulion.ai, {}) end
        brulion.ask("Dalej?")
    end
end)
brulion.command("model", function()
    local m = brulion.aiModel()
    return m.provider .. " " .. m.model
end)
brulion.command("za długie", function()
    return brulion.ai(string.rep("ż", 200001))
end)"#;
        let stage = Stage::new(&[("Pętla", "ai", code)], Some(&server));
        // A question to the user in between starts no new count.
        let asked = stage.run("Pętla", "z przerwami").question.expect("asks");
        let ended = tauri::async_runtime::block_on(ext_vm_answer_question(
            stage.app.handle().clone(),
            asked.serial,
            Some(asked.is_wasm),
            None,
            Some(json!("tak")),
        ))
        .unwrap();
        let why = ended.error.expect("an error");
        assert!(why.contains("asked more than 64 times"), "{why}");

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

    /// The editor saves `text` as the page `name`.
    fn save(stage: &Stage, name: &str, text: &str) {
        stage.rpc(
            "page.write",
            json!({ "pageId": format!("{name}.md"), "content": text }),
        );
    }

    /// The app as it runs — a notebook with `pages`, its extensions loaded —, and their reactions
    /// told of what happens from now on.
    fn with_reactions(
        stage: &Stage,
        pages: &[&str],
        restricted: bool,
    ) -> Arc<crate::reactions::ReactionFeed> {
        for page in pages {
            stage.rpc("page.create", json!({ "title": page }));
        }
        let app = stage.app.handle();
        let feed = Arc::clone(app.state::<ExtensionsVmRuntime>().feed());
        crate::reactions::connect(app, &feed);
        app.state::<Mutex<AppBackend>>()
            .lock()
            .unwrap()
            .set_reactions(Arc::clone(&feed));
        tauri::async_runtime::block_on(ext_vm_list(app.clone(), None)).expect("the extensions");
        feed.window(restricted, None);
        assert!(feed.is_listening());
        feed
    }

    #[test]
    fn a_reaction_runs_only_while_the_app_lets_it() {
        let stage = Stage::new(
            &[(
                "Dziennikarz",
                "write",
                "brulion.on('save', function(e)\n\
                     brulion.appendToPage('Zapisane', '- ' .. e.page)\n\
                 end)",
            )],
            None,
        );
        let note = || fs::read_to_string(stage.root.join("Zapisane.md")).unwrap_or_default();
        let a_while = || thread::sleep(Duration::from_millis(400));

        let pages = ["W trybie ograniczonym", "Pierwsza", "Druga"];
        let feed = with_reactions(&stage, &pages, true);
        save(&stage, "W trybie ograniczonym", "- cisza\n");
        a_while();
        assert_eq!(note(), "", "Restricted Mode");

        feed.window(false, None);
        a_while();
        assert_eq!(note(), "", "nor afterwards for what happened in it");
        save(&stage, "Pierwsza", "- zażółć\n");
        wait_until("the reaction ran", || note().contains("Pierwsza"));

        stage.switch("Dziennikarz", false);
        save(&stage, "Druga", "- gęślą\n");
        a_while();
        stage.switch("Dziennikarz", true);
        a_while();
        assert_eq!(note(), "- Pierwsza\n", "switched off");
    }

    #[test]
    fn a_locked_app_runs_no_reaction_until_it_is_unlocked() {
        let stage = Stage::new(
            &[(
                "Dziennikarz",
                "write",
                "brulion.on('change', function(e)\n\
                     brulion.appendToPage('Zmienione', '- ' .. table.concat(e.pages, ', '))\n\
                 end)",
            )],
            None,
        );
        let note = || fs::read_to_string(stage.root.join("Zmienione.md")).unwrap_or_default();
        with_reactions(&stage, &["Żółw"], false);
        stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
        save(&stage, "Żółw", "- przed blokadą\n");
        stage.rpc("lock.lock", json!({}));
        thread::sleep(Duration::from_millis(1500));
        assert_eq!(note(), "");
        stage.rpc("lock.unlock", json!({ "passphrase": "4829" }));
        wait_until("it hears once the app is unlocked", || note() == "- Żółw\n");
    }

    #[test]
    fn nobody_who_types_waits_for_a_reaction() {
        let stage = Stage::new(
            &[(
                "Powolny",
                "write",
                "brulion.on('save', function(e)\n\
                     brulion.appendToPage('Początek', '- ' .. e.page)\n\
                     local start = os.clock()\n\
                     while os.clock() - start < 3 do end\n\
                     brulion.appendToPage('Koniec', '- ' .. e.page)\n\
                 end)",
            )],
            None,
        );
        with_reactions(&stage, &["Żółw"], false);
        let there = |name: &str| stage.root.join(name).exists();
        let mut longest = Duration::ZERO;
        let mut typed = 0;
        let begun = Instant::now();
        while !there("Koniec.md") {
            assert!(begun.elapsed() < Duration::from_secs(30), "no reaction ran");
            let started = Instant::now();
            save(&stage, "Żółw", &format!("- zażółć {typed}\n"));
            if there("Początek.md") && !there("Koniec.md") {
                longest = longest.max(started.elapsed());
                typed += 1;
            }
            assert!(typed < 10_000, "the reaction does not end");
            thread::sleep(Duration::from_millis(20));
        }
        assert!(typed > 5, "typed {typed} times while it ran");
        assert!(longest < Duration::from_millis(1500), "{longest:?}");
    }

    #[test]
    fn a_reaction_that_asks_the_model_holds_up_nobody_and_its_calls_come_in_turn() {
        let server = ModelServer::start(Reply::Later(completion("Zażółć gęślą jaźń")));
        let stage = Stage::new(
            &[
                (
                    "Streszcza",
                    "ai, write",
                    "brulion.on('save', function(e)\n\
                         local text = brulion.ai('Streść: ' .. e.page)\n\
                         brulion.appendToPage('Streszczenia', '- ' .. e.page .. ': ' .. text)\n\
                     end)",
                ),
                (
                    "Inne",
                    "write",
                    "brulion.on('save', function(e)\n\
                         brulion.appendToPage('Zapisane', '- ' .. e.page)\n\
                     end)",
                ),
            ],
            Some(&server),
        );
        with_reactions(&stage, &["Pierwsza", "Druga"], false);
        let read = |name: &str| fs::read_to_string(stage.root.join(name)).unwrap_or_default();
        for page in ["Pierwsza", "Druga"] {
            save(&stage, page, "- żółw\n");
        }
        wait_until("the server is asked", || server.asked() == 1);
        wait_until("another extension's reactions go on", || {
            read("Zapisane.md") == "- Pierwsza\n- Druga\n"
        });
        assert_eq!(server.asked(), 1, "the second waits for the first");
        assert_eq!(read("Streszczenia.md"), "");
        server.release();
        wait_until("both are answered", || {
            read("Streszczenia.md") == "- Pierwsza: Zażółć gęślą jaźń\n- Druga: Zażółć gęślą jaźń\n"
        });
    }

    #[test]
    fn a_tick_is_the_users_though_a_reaction_writes_the_page_before_it_is_told_of() {
        let hears = "brulion.on('task', function(e)\n\
                 brulion.appendToPage(HEARD, '- ' .. e.plain .. ': ' .. e.source .. e.by)\n\
             end)";
        let writer = format!(
            "local HEARD = 'Słyszy pisarz'\n{hears}\n\
             brulion.on('route', function(e)\n\
                 if e.view == 'calendar' then\n\
                     brulion.appendToPage('Lista', '- kalendarz')\n\
                 elseif e.view == 'tasks' then\n\
                     brulion.appendToPage('Lista', '- raz')\n\
                     local start = os.clock()\n\
                     while os.clock() - start < 2 do end\n\
                     brulion.appendToPage('Lista', '- dwa')\n\
                 end\n\
             end)"
        );
        let other = format!(
            "local HEARD = 'Słyszy inny'\n{hears}\n\
             brulion.on('change', function(e)\n\
                 if table.find(e.paths, 'Lista.md') and not brulion.read('Znane') then\n\
                     brulion.write('Znane', '- Lista')\n\
                 end\n\
             end)"
        );
        let stage = Stage::new(
            &[("Pisarz", "write", &writer), ("Inny", "write", &other)],
            None,
        );
        let feed = with_reactions(&stage, &["Lista"], false);
        let read = |name: &str| {
            fs::read_to_string(stage.root.join(format!("{name}.md"))).unwrap_or_default()
        };
        let shows = |view: &str| {
            let route = crate::reactions::WindowRoute {
                view: view.to_owned(),
                ..crate::reactions::WindowRoute::default()
            };
            feed.window(false, Some(route));
        };
        shows("journals");
        save(&stage, "Lista", "- [ ] kupić żółwia\n- [ ] zażółcić\n");
        // (The burst with the page itself is over once somebody was told of it.)
        wait_until("the page is known", || !read("Znane").is_empty());

        // Ticked, and another view at once: its reaction writes the page first.
        save(&stage, "Lista", "- [x] kupić żółwia\n- [ ] zażółcić\n");
        shows("calendar");
        wait_until("the reaction to the view wrote", || {
            read("Lista") == "- [x] kupić żółwia\n- [ ] zażółcić\n- kalendarz\n"
        });
        let first = "- kupić żółwia: app\n";
        wait_until("both hear of the first task", || {
            read("Słyszy pisarz") == first && read("Słyszy inny") == first
        });

        // Ticked while a slow reaction is between two writes of the page.
        shows("tasks");
        wait_until("the slow reaction runs", || {
            read("Lista").ends_with("- raz\n")
        });
        let ticked = "- [x] kupić żółwia\n- [x] zażółcić\n- kalendarz\n- raz\n";
        save(&stage, "Lista", ticked);
        wait_until("the slow reaction ended", || {
            read("Lista") == format!("{ticked}- dwa\n")
        });
        let both = format!("{first}- zażółcić: app\n");
        wait_until("both hear of the second task", || {
            read("Słyszy pisarz") == both && read("Słyszy inny") == both
        });
    }

    #[test]
    fn what_the_user_typed_while_the_model_answered_is_not_written_over() {
        let server = ModelServer::start(Reply::Later(completion("Zażółć")));
        let stage = Stage::new(
            &[(
                "Dopisuje",
                "ai, write",
                "brulion.on('save', function(e)\n\
                     local text = brulion.read('Lista')\n\
                     local answer = brulion.ai('Co dalej?')\n\
                     brulion.write('Lista', text .. '- ' .. answer .. '\\n')\n\
                 end)",
            )],
            Some(&server),
        );
        with_reactions(&stage, &["Lista", "Żółw"], false);
        save(&stage, "Lista", "- jeden\n");
        wait_until("the model is asked", || server.asked() == 1);
        let typed = "- jeden\n- użytkownik pisze dalej\n";
        save(&stage, "Lista", typed);
        server.release();
        let console = || {
            let vm = stage.app.state::<ExtensionsVmRuntime>();
            let lines = vm.console_lines(Some(0), 100).lines;
            lines.into_iter().any(|l| l.text.contains("stale:"))
        };
        wait_until("the write is refused", console);
        // (The second save is answered with the text as it is then.)
        let list = || fs::read_to_string(stage.root.join("Lista.md")).unwrap_or_default();
        wait_until("the next call", || list() == format!("{typed}- Zażółć\n"));
    }

    /// A reaction read the page at `path`, asks the model, and writes the page with the answer;
    /// `gone` is done to the page meanwhile.
    fn taken_away_while_the_model_answers(path: &str, gone: impl FnOnce(&Stage)) -> Stage {
        let name = path.rsplit('/').next().unwrap().trim_end_matches(".md");
        let server = ModelServer::start(Reply::Later(completion("Zażółć")));
        let code = format!(
            "brulion.on('route', function(e)\n\
                 local text = brulion.read('{name}')\n\
                 local answer = brulion.ai('Co dalej?')\n\
                 brulion.write('{name}', text .. '- ' .. answer .. '\\n')\n\
             end)"
        );
        let stage = Stage::new(&[("Dopisuje", "ai, write", &code)], Some(&server));
        let file = stage.root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "- hasło do banku: żółw123\n").unwrap();
        stage.rpc("vault.open", json!({ "path": stage.root }));
        let feed = with_reactions(&stage, &[], false);
        for view in ["journals", "calendar"] {
            let route = crate::reactions::WindowRoute {
                view: view.to_owned(),
                ..crate::reactions::WindowRoute::default()
            };
            feed.window(false, Some(route));
        }
        wait_until("the model is asked", || server.asked() == 1);
        gone(&stage);
        assert!(!file.exists());
        server.release();
        wait_until("the write is refused", || {
            let vm = stage.app.state::<ExtensionsVmRuntime>();
            let lines = vm.console_lines(Some(0), 100).lines;
            lines.iter().any(|l| l.text.contains("stale:"))
        });
        stage
    }

    #[test]
    fn a_page_encrypted_while_the_model_answers_does_not_come_back_in_plain_text() {
        for path in ["Sekret.md", "Prywatne/Sekret.md"] {
            let stage = taken_away_while_the_model_answers(path, |stage| {
                stage.rpc(
                    "encryption.encryptNote",
                    json!({ "pageId": path, "password": "bardzo tajne 1" }),
                );
            });
            assert!(!stage.root.join("Sekret.md").exists(), "{path}");
            assert!(!stage.root.join(path).exists());
            assert!(stage.root.join(path.replace(".md", ".mdenc")).exists());
        }
    }

    #[test]
    fn a_page_deleted_or_renamed_while_the_model_answers_stays_so() {
        let deleted = taken_away_while_the_model_answers("Lista.md", |stage| {
            stage.rpc("page.delete", json!({ "pageId": "Lista.md" }));
        });
        assert!(!deleted.root.join("Lista.md").exists());
        let renamed = taken_away_while_the_model_answers("Lista.md", |stage| {
            fs::rename(stage.root.join("Lista.md"), stage.root.join("Nowa.md")).unwrap();
        });
        assert!(!renamed.root.join("Lista.md").exists());
    }

    #[test]
    fn the_text_of_a_page_that_is_gone_goes_into_no_other_page_by_any_of_its_names() {
        // (Read by `read`, then written by `last`: by path and title, an alias in other letters, a
        // block's text, and a line added by the name it was read by.)
        let writes = "brulion.write(NAME, text .. '- ' .. a .. '\\n')";
        let appends = "brulion.appendToPage(NAME, '- ' .. a)";
        let blocks = "brulion.blocks({ page = 'Skrytka' })[1].text";
        for (read, last, name) in [
            ("brulion.read(e.path)", writes, "e.page"),
            ("brulion.read(e.path)", appends, "e.page"),
            ("brulion.read(e.page)", appends, "e.page"),
            ("brulion.read('Dom/Sejf')", writes, "'Sejf.md'"),
            ("brulion.read('Skrytka')", writes, "'skrytka'"),
            ("brulion.read(e.path)", writes, "'Skrytka'"),
            (blocks, writes, "'Skrytka'"),
            (blocks, appends, "'Skrytka'"),
        ] {
            let case = format!("{read}, {last}, {name}");
            let server = ModelServer::start(Reply::Later(completion("STRESZCZENIE")));
            let code = format!(
                "brulion.on('save', function(e)\n if e.path ~= 'Dom/Sejf.md' then return end\n\
                 local text = {read}\n local a = brulion.ai('?')\n {}\n end)",
                last.replace("NAME", name)
            );
            let stage = Stage::new(&[("Dopisuje", "ai, write", &code)], Some(&server));
            for folder in ["Dom", "Praca"] {
                fs::create_dir_all(stage.root.join(folder)).unwrap();
            }
            fs::write(stage.root.join("Praca/Sejf.md"), "- praca\n").unwrap();
            let secret = |line: &str| format!("---\naliases: [Skrytka]\n---\n- {line}\n");
            fs::write(stage.root.join("Dom/Sejf.md"), secret("x")).unwrap();
            with_reactions(&stage, &["Inna"], false);
            stage.rpc(
                "page.write",
                json!({ "pageId": "Dom/Sejf.md", "content": secret("TAJNE") }),
            );
            wait_until("the model is asked", || server.asked() == 1);
            stage.rpc(
                "encryption.encryptNote",
                json!({ "pageId": "Dom/Sejf.md", "password": "Źdźbło trawy" }),
            );
            server.release();
            let stale = || {
                let vm = stage.app.state::<ExtensionsVmRuntime>();
                let lines = vm.console_lines(Some(0), 100).lines;
                lines.iter().any(|l| l.text.contains("stale:"))
            };
            wait_until(&format!("the write is refused: {case}"), stale);
            let other = fs::read_to_string(stage.root.join("Praca/Sejf.md")).unwrap();
            assert_eq!(other, "- praca\n", "{case}");
            for word in ["TAJNE", "STRESZCZENIE"] {
                assert_eq!(
                    files_with(&stage.root, word),
                    Vec::<PathBuf>::new(),
                    "{case}"
                );
            }
        }
    }

    /// The files below `dir` that hold `word`.
    fn files_with(dir: &std::path::Path, word: &str) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                found.extend(files_with(&path, word));
            } else if fs::read(&path)
                .is_ok_and(|b| b.windows(word.len()).any(|w| w == word.as_bytes()))
            {
                found.push(path);
            }
        }
        found
    }

    /// A notebook with a page of a secret that reactions have heard of; `hide` is done to it, and
    /// reactions hear of that and of a note after it. The files that hold the secret then.
    fn secret_after(page: &str, hide: impl FnOnce(&Stage)) -> Vec<PathBuf> {
        let stage = Stage::new(
            &[(
                "Słuchacz",
                "write",
                "brulion.on('change', function(e)\n\
                     for _, path in e.paths do brulion.appendToPage('Znane', '- ' .. path) end\n\
                 end)",
            )],
            None,
        );
        let known = |path: &str| {
            let text = fs::read_to_string(stage.root.join("Znane.md")).unwrap_or_default();
            text.matches(path).count()
        };
        let path = format!("{page}.md");
        let feed = with_reactions(&stage, &[page, "Inna"], false);
        save(&stage, page, "- sekret CHRZĄSZCZ\n");
        wait_until("the page is known", || known(&path) == 1);
        hide(&stage);
        assert_eq!(
            files_with(stage.dir.path(), "CHRZĄSZCZ"),
            Vec::<PathBuf>::new()
        );
        feed.changed(
            std::iter::once(path.as_str()),
            brulion_extensions::events::Origin::App,
        );
        wait_until("the page is known to be hidden", || known(&path) == 2);
        save(&stage, "Inna", "- żółw\n");
        wait_until("a round after that", || known("Inna.md") > 0);
        files_with(stage.dir.path(), "CHRZĄSZCZ")
    }

    #[test]
    fn what_was_encrypted_or_deleted_for_good_leaves_no_plain_text_beside_reactions() {
        let password = "Źdźbło trawy 1";
        let none = Vec::<PathBuf>::new();
        let encrypted = |page: &str| {
            let id = format!("{page}.md");
            secret_after(page, |stage| {
                stage.rpc(
                    "encryption.encryptNote",
                    json!({ "pageId": id, "password": password }),
                );
            })
        };
        assert_eq!(encrypted("Sejf"), none, "a note");
        assert_eq!(encrypted("journals/2026-12-24"), none, "a day");
        let inline = secret_after("Sejf", |stage| {
            stage.rpc(
                "encryption.encryptInline",
                json!({
                    "pageId": "Sejf.md", "text": "CHRZĄSZCZ", "start": 9, "end": 18,
                    "password": password,
                }),
            );
        });
        assert_eq!(inline, none, "a passage");
        // Encrypted by another device: the sync takes the plain file and this device's versions
        // are not the extensions' to write.
        let synced = secret_after("Sejf", |stage| {
            fs::remove_file(stage.root.join("Sejf.md")).unwrap();
            fs::write(stage.root.join("Sejf.mdenc"), "{}").unwrap();
        });
        assert_eq!(synced, none, "by a sync");
        let deleted = secret_after("Sejf", |stage| {
            stage.rpc("page.delete", json!({ "pageId": "Sejf.md" }));
            let trash = stage.rpc("trash.list", json!({}));
            let path = &trash["items"][0]["trashPath"];
            stage.rpc("trash.deletePermanent", json!({ "trashPath": path }));
        });
        assert_eq!(deleted, none, "deleted for good");
    }

    #[test]
    fn a_locked_app_leaves_no_plain_text_of_an_encrypted_note() {
        let left = secret_after("Sejf", |stage| {
            stage.rpc("lock.configure", json!({ "newPassphrase": "4829" }));
            stage.rpc(
                "encryption.encryptNote",
                json!({ "pageId": "Sejf.md", "password": "Źdźbło trawy 1" }),
            );
            stage.rpc("lock.lock", json!({}));
            thread::sleep(Duration::from_millis(900));
            stage.rpc("lock.unlock", json!({ "passphrase": "4829" }));
        });
        assert_eq!(left, Vec::<PathBuf>::new());
    }

    #[test]
    fn a_view_shown_reads_what_was_saved_though_nobody_listens_to_changes() {
        let stage = Stage::new(
            &[(
                "Kopista",
                "write",
                "brulion.on('route', function(e) brulion.write('Kopia', brulion.read('Lista')) end)",
            )],
            None,
        );
        let feed = with_reactions(&stage, &["Lista"], false);
        let shows = |view: &str| {
            let route = crate::reactions::WindowRoute {
                view: view.to_owned(),
                ..crate::reactions::WindowRoute::default()
            };
            feed.window(false, Some(route));
        };
        shows("journals");
        save(&stage, "Lista", "- nowy tekst: gęś\n");
        shows("calendar");
        let copy = || fs::read_to_string(stage.root.join("Kopia.md")).unwrap_or_default();
        wait_until("the copy is made", || !copy().is_empty());
        assert!(copy().contains("- nowy tekst: gęś"), "{}", copy());
    }

    #[test]
    fn an_answer_right_after_restricted_mode_is_switched_on_is_not_used() {
        let server = ModelServer::start(Reply::Later(completion("Zażółć gęślą jaźń")));
        let stage = Stage::new(
            &[(
                "Streszcza",
                "ai, write",
                "brulion.on('save', function(e)\n\
                     brulion.appendToPage('Streszczenia', '- ' .. brulion.ai('Streść: ' .. e.page))\n\
                 end)\n\
                 brulion.command('pytaj', function() return brulion.ai('Żółw?') end)",
            )],
            Some(&server),
        );
        let feed = with_reactions(&stage, &["Żółw"], false);
        save(&stage, "Żółw", "- tekst\n");
        wait_until("the model is asked", || server.asked() == 1);
        feed.window(true, None);
        server.release();
        let console = || {
            let vm = stage.app.state::<ExtensionsVmRuntime>();
            let lines = vm.console_lines(Some(0), 100).lines;
            lines.into_iter().map(|l| l.text).collect::<Vec<_>>()
        };
        wait_until("the reaction is ended", || {
            let says = |line: &String| line.contains("Restricted mode was switched on");
            console().iter().any(says)
        });
        assert!(!stage.root.join("Streszczenia.md").exists());
        // What the user starts is no reaction.
        assert_eq!(stage.run("Streszcza", "pytaj").output, "Zażółć gęślą jaźń");
    }

    #[test]
    fn a_question_of_a_window_loaded_again_is_asked_no_longer() {
        let code = "brulion.command('spytaj', function() return brulion.ask('Imię żółwia?') end)";
        let stage = Stage::new(&[("Pytalski", "", code)], None);
        stage.app.state::<ExtensionsVmRuntime>().questions_lost();
        let question = stage.run("Pytalski", "spytaj").question.expect("asks");
        stage.app.state::<ExtensionsVmRuntime>().questions_lost();
        let answered = tauri::async_runtime::block_on(ext_vm_answer_question(
            stage.app.handle().clone(),
            question.serial,
            Some(question.is_wasm),
            None,
            Some(json!("Zażółć")),
        ))
        .unwrap();
        assert!(!answered.ok);
        assert_eq!(
            answered.error.as_deref(),
            Some("Suspended call could not be resumed.")
        );
    }

    #[test]
    fn restricted_mode_ends_a_reaction_that_waits_for_the_model() {
        let server = ModelServer::start(Reply::Later(completion("Zażółć gęślą jaźń")));
        let stage = Stage::new(
            &[(
                "Streszcza",
                "ai, write",
                "brulion.on('save', function(e)\n\
                     local text = brulion.ai('Streść: ' .. e.page)\n\
                     brulion.appendToPage('Streszczenia', '- ' .. e.page .. ': ' .. text)\n\
                 end)",
            )],
            Some(&server),
        );
        let feed = with_reactions(&stage, &["Pierwsza", "Druga"], false);
        let note = || fs::read_to_string(stage.root.join("Streszczenia.md")).unwrap_or_default();
        save(&stage, "Pierwsza", "- żółw\n");
        wait_until("the model is asked", || server.asked() == 1);
        feed.window(true, None);
        thread::sleep(Duration::from_millis(600));
        server.release();
        thread::sleep(Duration::from_millis(400));
        assert_eq!(note(), "", "it went on in Restricted Mode");

        feed.window(false, None);
        save(&stage, "Druga", "- żaba\n");
        wait_until("the next one is made", || {
            note() == "- Druga: Zażółć gęślą jaźń\n"
        });
        assert_eq!(server.asked(), 2);
    }
}
