//! Tests for chat/agent IPC methods, pictures, waits, schedules, notifications, and webhooks.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use brulion_extensions::events::Origin;
use brulion_ipc::protocol::control_error;
use tauri::Manager;

use crate::automation::AutomationRuntime;
use crate::backend::AppBackend;
use crate::ipc_server::bridge::Dispatched;
use crate::ipc_server::dispatch::dispatch_control_method;
use crate::paths::AutomationTargetMode;
use crate::rpc::SHELL_EVENT;

use super::{Stage, silent};

#[test]
fn chats_ipc_methods_dispatch_real_agents_rpcs() {
    let mut stage = Stage::new(Box::new(|_| None));

    // Start a new chat thread via `chatStart` -> `agents.send`.
    let started = stage.call(
        "chatStart",
        serde_json::json!({ "text": "Summarize my notes", "project": "Notebook" }),
    );
    assert!(started.ok, "chatStart failed: {}", started.message);
    let thread_id = started.result["thread"]["id"]
        .as_str()
        .expect("created thread id")
        .to_owned();
    assert!(!thread_id.is_empty());

    // List chats via `chats` -> `agents.list`.
    let listed = stage.call("chats", serde_json::json!({}));
    assert!(listed.ok, "chats failed: {}", listed.message);
    let threads = listed.result["threads"].as_array().expect("threads array");
    assert!(threads.iter().any(|t| t["id"] == thread_id));

    // Send a follow-up message via `chatSend` -> `agents.send`.
    let sent = stage.call(
        "chatSend",
        serde_json::json!({ "path": thread_id, "text": "Follow up question" }),
    );
    assert!(sent.ok, "chatSend failed: {}", sent.message);

    // Read the thread via `chatRead` -> `agents.list` filtered by path/threadId.
    let read = stage.call("chatRead", serde_json::json!({ "path": thread_id }));
    assert!(read.ok, "chatRead failed: {}", read.message);
    assert_eq!(read.result["thread"]["id"], thread_id);
    assert!(
        !read.result["messages"]
            .as_array()
            .expect("messages")
            .is_empty()
    );
}

#[test]
fn chat_live_and_remote_thread_steering_round_trip() {
    let mut stage = Stage::new(Box::new(|_| None));

    // 1. Start a thread with Polish diacritics; verify canonical `AI/thread--...md` path.
    let started = stage.call(
        "chatStart",
        serde_json::json!({ "text": "Zażółć gęślą jaźń — podsumuj zadania" }),
    );
    assert!(started.ok, "chatStart failed: {}", started.message);
    let canonical_path = started.result["path"]
        .as_str()
        .expect("canonical AI/*.md path")
        .to_owned();
    assert!(
        brulion_acp::is_remote_chat_path(&canonical_path),
        "expected valid remote chat path, got: {canonical_path}"
    );

    // 2. Query `chatLive` watching that path: verify valid `RemoteChats` payload with detail & agents.
    let live = stage.call(
        "chatLive",
        serde_json::json!({ "since": -1, "timeout": 0, "path": canonical_path }),
    );
    assert!(live.ok, "chatLive failed: {}", live.message);
    assert!(
        live.result["revision"].as_i64().unwrap_or(0) >= 1,
        "revision must be >= 1: {}",
        live.result
    );
    let chats = live.result["chats"].as_array().expect("chats array");
    assert!(
        chats.iter().any(|c| c["path"] == canonical_path),
        "created thread missing from chatLive: {chats:?}"
    );
    assert_eq!(live.result["detail"]["path"], canonical_path);
    assert!(
        !live.result["agents"]
            .as_array()
            .expect("agents array")
            .is_empty()
    );

    // 3. Read canonical path via `chatRead` and verify `brulion-chat` Markdown transcript.
    let page = stage.call("chatRead", serde_json::json!({ "path": canonical_path }));
    assert!(page.ok, "chatRead failed: {}", page.message);
    let md = page.result["text"].as_str().expect("markdown text");
    let parsed = brulion_chat::parse(md);
    assert!(
        parsed
            .messages
            .iter()
            .any(|m| m.text.contains("Zażółć gęślą jaźń")),
        "parsed chat Markdown should preserve Polish text, got: {md}"
    );

    // 4. Send follow-up via canonical path and verify `chatLive` revision increments.
    let rev_before = live.result["revision"].as_i64().unwrap_or(0);
    let sent = stage.call(
        "chatSend",
        serde_json::json!({ "path": canonical_path, "text": "Dodaj priorytety" }),
    );
    assert!(sent.ok, "chatSend failed: {}", sent.message);
    let live_after = stage.call(
        "chatLive",
        serde_json::json!({ "since": rev_before, "timeout": 0, "path": canonical_path }),
    );
    assert!(live_after.ok);
    assert!(
        live_after.result["revision"].as_i64().unwrap_or(0) > rev_before,
        "chatSend must advance chatLive revision"
    );

    // 5. `chatPartners` and `chatStop` answer cleanly.
    let partners = stage.call("chatPartners", serde_json::json!({}));
    assert!(partners.ok, "chatPartners failed: {}", partners.message);
    assert!(
        !partners.result["partners"]
            .as_array()
            .expect("partners array")
            .is_empty()
    );
    let stopped = stage.call("chatStop", serde_json::json!({ "path": canonical_path }));
    assert!(stopped.ok, "chatStop failed: {}", stopped.message);
}

/// A stand-in for an AI agent: a shell script that speaks just enough of the Agent Client
/// Protocol. It answers `initialize` and `session/new`, and a prompt with one chunk and the
/// end of its turn — but a prompt that says "czekaj" never.
const SCRIPTED_AGENT: &str = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/^{"id": *\([0-9][0-9]*\).*/\1/p')
  case "$line" in
*'"initialize"'*)
  printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}}\n' "$id" ;;
*'"session/new"'*)
  printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"s1"}}\n' "$id" ;;
*'"session/prompt"'*)
  case "$line" in *czekaj*) continue ;; esac
  printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Zażółć gęślą jaźń: gotowe."}}}}\n'
  printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
*'"method"'*)
  [ -z "$id" ] || printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id" ;;
  esac
done
"#;

/// A stage whose app has the Code project "Spiżarnia" (a folder of `dir`) and the scripted
/// agent `acp:skrypt`.
fn stage_with_project_and_agent(dir: &std::path::Path) -> Stage {
    use std::os::unix::fs::PermissionsExt;

    let agent = dir.join("agent.sh");
    std::fs::write(&agent, SCRIPTED_AGENT).unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let project = dir.join("spiżarnia");
    std::fs::create_dir(&project).unwrap();
    let state = dir.join("shell-state.json");
    std::fs::write(
        &state,
        serde_json::json!({
            "acpAgents": [{ "id": "skrypt", "name": "Skrypt", "command": agent, "args": [] }],
        })
        .to_string(),
    )
    .unwrap();

    let stage = Stage::new(Box::new(|_| None));
    stage
        .handle
        .manage(crate::acp_agents::AcpAgentsRuntime::with_paths(
            Some(state),
            Some(dir.join("secret-drops")),
            None,
        ));
    stage
        .handle
        .manage(crate::code_mode::CodeModeRuntime::from_persisted(
            None,
            crate::paths::PersistedCodeModeState {
                code_projects: vec![crate::paths::PersistedCodeProject {
                    id: "proj_1".to_owned(),
                    name: "Spiżarnia".to_owned(),
                    root_path: project.to_string_lossy().into_owned(),
                    added_at: "2026-12-15 10:00".to_owned(),
                }],
            },
        ));
    stage
}

/// The conversations `chats` lists that are named `name`.
fn conversations_named(stage: &mut Stage, name: &str) -> Vec<serde_json::Value> {
    let listed = stage.call("chats", serde_json::json!({}));
    assert!(listed.ok, "chats failed: {}", listed.message);
    let all = listed.result["conversations"]
        .as_array()
        .expect("conversations array");
    assert_eq!(listed.result["total"], all.len());
    all.iter().filter(|c| c["name"] == name).cloned().collect()
}

#[test]
fn chat_start_in_a_project_with_an_agent_makes_a_listed_thread_that_gets_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut stage = stage_with_project_and_agent(dir.path());
    let text = "Zażółć gęślą jaźń — dodaj łyżkę";

    let started = stage.call(
        "chatStart",
        serde_json::json!({ "text": text, "project": "Spiżarnia", "partner": "acp:skrypt" }),
    );
    assert!(started.ok, "chatStart failed: {}", started.message);
    let path = started.result["path"].as_str().expect("path").to_owned();
    assert!(path.starts_with("AI/thread--"), "{path}");
    assert!(brulion_acp::is_remote_chat_path(&path), "{path}");
    let thread_id = started.result["thread"]["id"]
        .as_str()
        .expect("the thread of the Agents view")
        .to_owned();
    assert_eq!(started.result["thread"]["title"], text);
    assert_eq!(started.result["thread"]["project"], "Spiżarnia");
    assert_eq!(started.result["thread"]["mode"], "build");
    let thread_path = started.result["threadPath"]
        .as_str()
        .expect("threadPath")
        .to_owned();
    assert_eq!(path, thread_path);

    // `agents.list` — what the Agents view's sidebar shows — has the thread, and the
    // conversation is listed once, by the path `chatStart` gave.
    let listed = stage.call("chats", serde_json::json!({}));
    assert!(listed.ok, "chats failed: {}", listed.message);
    assert!(
        listed.result["threads"]
            .as_array()
            .expect("threads array")
            .iter()
            .any(|t| t["id"] == thread_id.as_str() && t["title"] == text),
        "no thread {thread_id} in {}",
        listed.result["threads"]
    );
    let mine = conversations_named(&mut stage, text);
    assert_eq!(mine.len(), 1, "listed once: {mine:?}");
    assert_eq!(mine[0]["path"], path.as_str());
    assert_eq!(mine[0]["partner"], "acp:skrypt");
    // (The thread names who answers as the conversation does.)
    assert_eq!(started.result["thread"]["model"], mine[0]["partnerName"]);
    assert_ne!(mine[0]["partnerName"], "");
    assert_eq!(
        mine[0]["project"],
        brulion_acp::project_slug("Spiżarnia").as_str()
    );

    // `chatWait` answers when the agent's turn has ended, with what it said.
    let waited = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 9000 }));
    assert!(waited.ok, "chatWait failed: {}", waited.message);
    assert_eq!(waited.result["state"], "idle");
    assert_eq!(waited.result["answer"], "Zażółć gęślą jaźń: gotowe.");

    // The turn is written into the thread: the user's message and the answer.
    let deadline = Instant::now() + Duration::from_secs(10);
    let messages = loop {
        let read = stage.call("chatRead", serde_json::json!({ "path": thread_path }));
        assert!(read.ok, "chatRead failed: {}", read.message);
        let messages = read.result["messages"].as_array().cloned().unwrap();
        if messages.len() >= 2 {
            break messages;
        }
        assert!(
            Instant::now() < deadline,
            "the turn is not in the thread: {messages:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["text"], text);
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(messages[1]["text"], "Zażółć gęślą jaźń: gotowe.");
    // Still one conversation, not its session and its thread.
    assert_eq!(conversations_named(&mut stage, text).len(), 1);

    // A second message goes through the session and into the thread as well.
    let sent = stage.call(
        "chatSend",
        serde_json::json!({ "path": path, "text": "A teraz szklankę" }),
    );
    assert!(sent.ok, "chatSend failed: {}", sent.message);
    let waited = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 9000 }));
    assert!(waited.ok, "chatWait failed: {}", waited.message);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let read = stage.call("chatRead", serde_json::json!({ "path": thread_path }));
        let messages = read.result["messages"].as_array().cloned().unwrap();
        if messages.len() == 4 {
            assert_eq!(messages[2]["text"], "A teraz szklankę");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the second turn is not in the thread: {messages:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    // `chatRename` and `chatDelete` work over desktop IPC using the canonical path.
    let renamed = stage.call(
        "chatRename",
        serde_json::json!({ "path": path, "title": "Przemianowany wątek żółwia" }),
    );
    assert!(renamed.ok, "chatRename failed: {}", renamed.message);
    assert_eq!(renamed.result["title"], "Przemianowany wątek żółwia");
    assert_eq!(
        conversations_named(&mut stage, "Przemianowany wątek żółwia").len(),
        1
    );

    let deleted = stage.call("chatDelete", serde_json::json!({ "path": path }));
    assert!(deleted.ok, "chatDelete failed: {}", deleted.message);
    assert_eq!(deleted.result["deleted"], true);
    assert!(conversations_named(&mut stage, "Przemianowany wątek żółwia").is_empty());
}

const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG_BYTES: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01";

fn picture_param(name: &str, bytes: &[u8]) -> serde_json::Value {
    serde_json::json!({ "name": name, "data": brulion_qt::base64::encode(bytes) })
}

/// Opens a new notebook (a folder of `dir`) in the stage's app.
fn open_notebook(stage: &Stage, dir: &std::path::Path) {
    let state = stage.handle.state::<Mutex<AppBackend>>();
    let mut backend = state.lock().unwrap();
    backend
        .dispatch(
            "vault.create",
            serde_json::json!({ "name": "Notes", "path": dir.join("Notes") }),
        )
        .expect("vault.create");
    let _ = backend.drain_events();
}

/// The pictures sent to conversations that the notebook [`open_notebook`] made keeps among
/// its attachments, as the notebook names them.
fn kept_chat_pictures(dir: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir.join("Notes").join("assets")) else {
        return Vec::new();
    };
    let mut kept: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|e| format!("assets/{}", e.file_name().to_string_lossy()))
        .filter(|p| brulion_acp::is_chat_picture_path(p))
        .collect();
    kept.sort();
    kept
}

#[test]
fn chat_send_keeps_a_messages_pictures_in_the_notebook_and_names_them_in_the_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut stage = Stage::new(Box::new(|_| None));
    open_notebook(&stage, dir.path());
    let started = stage.call("chatStart", serde_json::json!({ "text": "Zakupy" }));
    assert!(started.ok, "chatStart failed: {}", started.message);
    let path = started.result["path"].as_str().expect("path").to_owned();
    let messages = |stage: &mut Stage| {
        let read = stage.call("chatRead", serde_json::json!({ "path": path }));
        assert!(read.ok, "chatRead failed: {}", read.message);
        (
            read.result["messages"].as_array().cloned().unwrap(),
            read.result["text"].as_str().unwrap_or_default().to_owned(),
        )
    };
    let (before, _) = messages(&mut stage);
    assert!(kept_chat_pictures(dir.path()).is_empty());

    // A message with two pictures: each is kept among the attachments under a name of its
    // own, and the message names them after its text, a line each.
    let sent = stage.call(
        "chatSend",
        serde_json::json!({
            "path": path,
            "text": "Co tu widać?",
            "pictures": [
                picture_param("Paragon żabki.jpg", JPEG_BYTES),
                // (Called a PNG, a JPEG by its bytes: kept as what it is.)
                picture_param("zrzut ekranu.png", JPEG_BYTES),
            ],
        }),
    );
    assert!(sent.ok, "chatSend failed: {}", sent.message);
    let kept = kept_chat_pictures(dir.path());
    assert_eq!(kept.len(), 2, "{kept:?}");
    let (after, text) = messages(&mut stage);
    let message = after
        .iter()
        .rev()
        .find(|m| m["role"] == "user")
        .and_then(|m| m["text"].as_str())
        .expect("the user's message")
        .to_owned();
    let (said, pictures) = brulion_acp::split_chat_pictures(&message);
    assert_eq!(said, "Co tu widać?");
    assert_eq!(pictures.len(), 2, "{message}");
    assert_eq!(
        pictures
            .iter()
            .map(|p| brulion_acp::chat_picture_display_name(p))
            .collect::<Vec<_>>(),
        ["Paragon żabki.jpg", "zrzut ekranu.jpg"]
    );
    for picture in &pictures {
        assert!(kept.contains(picture), "{picture} is not among {kept:?}");
        // The page another device reads (`chats/page`) names it too.
        assert!(text.contains(&format!("![[{picture}]]")), "{text}");
    }

    // A picture alone is a message.
    let sent = stage.call(
        "chatSend",
        serde_json::json!({ "path": path, "text": "", "pictures": [picture_param("ekran.png", PNG_BYTES)] }),
    );
    assert!(sent.ok, "chatSend failed: {}", sent.message);
    assert_eq!(kept_chat_pictures(dir.path()).len(), 3);
    let (with_picture_alone, _) = messages(&mut stage);
    let alone = with_picture_alone
        .iter()
        .rev()
        .find(|m| m["role"] == "user")
        .and_then(|m| m["text"].as_str())
        .unwrap()
        .to_owned();
    let (said, pictures) = brulion_acp::split_chat_pictures(&alone);
    assert_eq!((said.as_str(), pictures.len()), ("", 1), "{alone}");

    // What is no picture is refused whole: no message, nothing kept.
    let count = with_picture_alone.len();
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>";
    for (what, pictures) in [
        (
            "a drawing called a picture",
            serde_json::json!([picture_param("a.png", svg)]),
        ),
        (
            "a drawing",
            serde_json::json!([picture_param("a.svg", svg)]),
        ),
        (
            "a picture and a page",
            serde_json::json!([
                picture_param("a.png", PNG_BYTES),
                picture_param("b.jpg", b"<!DOCTYPE html><script>alert(1)</script>"),
            ]),
        ),
        ("no list", serde_json::json!("a.png")),
        (
            "too many",
            serde_json::Value::Array(
                (0..9)
                    .map(|i| picture_param(&format!("a{i}.png"), PNG_BYTES))
                    .collect(),
            ),
        ),
    ] {
        let refused = stage.call(
            "chatSend",
            serde_json::json!({ "path": path, "text": "Co tu widać?", "pictures": pictures }),
        );
        assert!(!refused.ok, "{what}");
        assert_eq!(refused.code, "bad_pictures", "{what}: {}", refused.message);
    }
    let refused = stage.call("chatSend", serde_json::json!({ "path": path, "text": " " }));
    assert_eq!(refused.code, control_error::BAD_PARAMS);
    // A conversation that is not there keeps no picture either.
    let refused = stage.call(
        "chatSend",
        serde_json::json!({
            "path": "AI/thread--nie-ma.md",
            "text": "",
            "pictures": [picture_param("a.png", PNG_BYTES)],
        }),
    );
    assert_eq!(refused.code, control_error::NOT_FOUND);
    assert_eq!(messages(&mut stage).0.len(), count);
    assert_eq!(kept_chat_pictures(dir.path()).len(), 3);
    assert!(before.len() < count);

    // A conversation's first message takes none — said, not dropped: no thread is made.
    let threads = |stage: &mut Stage| {
        stage.call("chats", serde_json::json!({})).result["threads"]
            .as_array()
            .map_or(0, Vec::len)
    };
    let threads_before = threads(&mut stage);
    let refused = stage.call(
        "chatStart",
        serde_json::json!({ "text": "Jak na zdjęciu", "pictures": [picture_param("a.png", PNG_BYTES)] }),
    );
    assert!(!refused.ok);
    assert_eq!(refused.code, "bad_pictures", "{}", refused.message);
    assert_eq!(threads(&mut stage), threads_before);
    assert_eq!(kept_chat_pictures(dir.path()).len(), 3);
}

/// [`SCRIPTED_AGENT`] that takes pictures, writes every prompt it gets into `prompts.log`
/// beside itself and takes a second over a prompt that says "powoli".
const PICTURE_AGENT: &str = r#"#!/bin/sh
log="$(dirname "$0")/prompts.log"
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/^{"id": *\([0-9][0-9]*\).*/\1/p')
  case "$line" in
*'"initialize"'*)
  printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":true}},"authMethods":[]}}\n' "$id" ;;
*'"session/new"'*)
  printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"s1"}}\n' "$id" ;;
*'"session/prompt"'*)
  printf '%s\n' "$line" >> "$log"
  case "$line" in *powoli*) sleep 1 ;; esac
  printf '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Widzę."}}}}\n'
  printf '{"jsonrpc":"2.0","id":%s,"result":{"stopReason":"end_turn"}}\n' "$id" ;;
*'"method"'*)
  [ -z "$id" ] || printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32601,"message":"method not found"}}\n' "$id" ;;
  esac
done
"#;

#[test]
fn chat_send_gives_an_agent_the_pictures_with_the_prompt_also_from_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let mut stage = stage_with_project_and_agent(dir.path());
    open_notebook(&stage, dir.path());
    std::fs::write(dir.path().join("agent.sh"), PICTURE_AGENT).unwrap();
    let prompts = |dir: &std::path::Path| -> Vec<serde_json::Value> {
        std::fs::read_to_string(dir.join("prompts.log"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
            .map(|v| v["params"]["prompt"].clone())
            .collect()
    };
    let wait_prompts = |dir: &std::path::Path, count: usize| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let got = prompts(dir);
            if got.len() >= count {
                return got;
            }
            assert!(Instant::now() < deadline, "{count} prompts, got {got:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    let started = stage.call(
        "chatStart",
        serde_json::json!({ "text": "Zakupy", "project": "Spiżarnia", "partner": "acp:skrypt" }),
    );
    assert!(started.ok, "chatStart failed: {}", started.message);
    let path = started.result["path"].as_str().expect("path").to_owned();
    let waited = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 9000 }));
    assert!(waited.ok, "chatWait failed: {}", waited.message);
    assert_eq!(wait_prompts(dir.path(), 1).len(), 1);

    // A message with a picture, said slowly: the agent gets its text — which names the
    // picture as the notebook keeps it — and the picture itself.
    let sent = stage.call(
        "chatSend",
        serde_json::json!({
            "path": path,
            "text": "Co tu widać? powoli",
            "pictures": [picture_param("Paragon żabki.jpg", JPEG_BYTES)],
        }),
    );
    assert!(sent.ok, "chatSend failed: {}", sent.message);
    // While it answers, another one waits its turn with a picture of its own.
    let queued = stage.call(
        "chatSend",
        serde_json::json!({
            "path": path,
            "text": "",
            "mode": "queue",
            "pictures": [picture_param("ekran.png", PNG_BYTES)],
        }),
    );
    assert!(queued.ok, "chatSend (queue) failed: {}", queued.message);

    let got = wait_prompts(dir.path(), 3);
    let kept = kept_chat_pictures(dir.path());
    assert_eq!(kept.len(), 2, "{kept:?}");
    let first = got[1].as_array().expect("blocks");
    assert_eq!(first.len(), 2, "{first:?}");
    assert_eq!(first[0]["type"], "text");
    let (said, named) =
        brulion_acp::split_chat_pictures(first[0]["text"].as_str().unwrap_or_default());
    assert_eq!(said, "Co tu widać? powoli");
    assert_eq!(named.len(), 1);
    assert!(kept.contains(&named[0]), "{named:?} not among {kept:?}");
    assert_eq!(first[1]["type"], "image");
    assert_eq!(first[1]["mimeType"], "image/jpeg");
    assert_eq!(
        first[1]["data"],
        brulion_qt::base64::encode(JPEG_BYTES).as_str()
    );
    // The one from the queue: its picture went with it.
    let second = got[2].as_array().expect("blocks");
    assert_eq!(second.len(), 2, "{second:?}");
    let (said, named) =
        brulion_acp::split_chat_pictures(second[0]["text"].as_str().unwrap_or_default());
    assert_eq!((said.as_str(), named.len()), ("", 1));
    assert_eq!(second[1]["type"], "image");
    assert_eq!(second[1]["mimeType"], "image/png");
    assert_eq!(
        second[1]["data"],
        brulion_qt::base64::encode(PNG_BYTES).as_str()
    );
}

#[test]
fn chat_start_refuses_an_agent_in_a_project_nobody_registered() {
    let dir = tempfile::tempdir().unwrap();
    let mut stage = stage_with_project_and_agent(dir.path());
    let refused = stage.call(
        "chatStart",
        serde_json::json!({ "text": "Policz", "project": "nie-ma", "partner": "acp:skrypt" }),
    );
    assert!(!refused.ok);
    assert_eq!(refused.code, control_error::NOT_FOUND);
    let listed = stage.call("chats", serde_json::json!({}));
    assert_eq!(listed.result["threads"], serde_json::json!([]));
    assert_eq!(listed.result["conversations"], serde_json::json!([]));
    assert_eq!(listed.result["total"], 0);
}

#[test]
fn chat_wait_times_out_while_the_turn_runs_and_refuses_what_it_cannot_wait_for() {
    let dir = tempfile::tempdir().unwrap();
    let mut stage = stage_with_project_and_agent(dir.path());

    let missing = stage.call("chatWait", serde_json::json!({ "ms": 100 }));
    assert!(!missing.ok);
    assert_eq!(missing.code, control_error::BAD_PARAMS);
    let unknown = stage.call(
        "chatWait",
        serde_json::json!({ "path": "AI/thread--nie-ma.md", "ms": 100 }),
    );
    assert!(!unknown.ok);
    assert_eq!(unknown.code, control_error::NOT_FOUND);

    // The scripted agent never ends a turn that says "czekaj".
    let started = stage.call(
        "chatStart",
        serde_json::json!({ "text": "czekaj", "project": "Spiżarnia", "partner": "acp:skrypt" }),
    );
    assert!(started.ok, "chatStart failed: {}", started.message);
    let path = started.result["path"].as_str().expect("path").to_owned();
    let asked = Instant::now();
    let late = stage.call("chatWait", serde_json::json!({ "path": path, "ms": 300 }));
    assert!(!late.ok);
    assert_eq!(late.code, control_error::TIMEOUT);
    assert!(
        asked.elapsed() >= Duration::from_millis(300),
        "{:?}",
        asked.elapsed()
    );
    let mine = conversations_named(&mut stage, "czekaj");
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_eq!(mine[0]["state"], "running");

    // A conversation without an agent has no turn to wait for: its answer at once.
    let plain = stage.call(
        "chatStart",
        serde_json::json!({ "text": "Podsumuj notatki" }),
    );
    assert!(plain.ok, "chatStart failed: {}", plain.message);
    let waited = stage.call(
        "chatWait",
        serde_json::json!({ "path": plain.result["path"], "ms": 5000 }),
    );
    assert!(waited.ok, "chatWait failed: {}", waited.message);
    assert_eq!(waited.result["state"], "idle");
    assert!(
        !waited.result["answer"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );
}

#[test]
fn chat_schedules_crud_and_run_use_real_automation_runtime() {
    let (mut stage, _vault) = Stage::with_full_runtimes(silent());

    let initial = stage.call("chatSchedules", serde_json::json!({}));
    assert!(initial.ok, "{} {}", initial.code, initial.message);
    assert_eq!(initial.result["available"], true);
    assert_eq!(initial.result["schedules"].as_array().unwrap().len(), 0);

    // Add with Polish natural-language cadence.
    let added = stage.call(
        "chatScheduleAdd",
        serde_json::json!({
            "title": "Poranny przegląd żółć",
            "prompt": "Podsumuj moje zadania ąćęłńóśźż",
            "when": "codziennie o 7:30",
            "destination": "continue"
        }),
    );
    assert!(added.ok, "{} {}", added.code, added.message);
    let sched_id = added.result["id"].as_str().unwrap().to_owned();
    assert_eq!(added.result["title"], "Poranny przegląd żółć");
    assert_eq!(added.result["destination"], "continue");
    assert_eq!(added.result["enabled"], true);
    assert!(added.result["next"].as_str().is_some_and(|s| !s.is_empty()));

    // Reject intervals under 15 min and unparseable rules with `bad_params`.
    let too_often = stage.call(
        "chatScheduleAdd",
        serde_json::json!({ "prompt": "Ping", "when": "co 5 minut" }),
    );
    assert!(!too_often.ok);
    assert_eq!(too_often.code, control_error::BAD_PARAMS);

    let bad_when = stage.call(
        "chatScheduleAdd",
        serde_json::json!({ "prompt": "Ping", "when": "całkowita bzdura" }),
    );
    assert!(!bad_when.ok);
    assert_eq!(bad_when.code, control_error::BAD_PARAMS);

    // Update via `chatScheduleSet`.
    let updated = stage.call(
        "chatScheduleSet",
        serde_json::json!({
            "id": sched_id,
            "enabled": false,
            "when": "every 2 hours"
        }),
    );
    assert!(updated.ok, "{} {}", updated.code, updated.message);
    assert_eq!(updated.result["enabled"], false);

    // Missing schedule returns `not_found`.
    let missing_set = stage.call(
        "chatScheduleSet",
        serde_json::json!({ "id": "nonexistent", "enabled": true }),
    );
    assert!(!missing_set.ok);
    assert_eq!(missing_set.code, control_error::NOT_FOUND);

    // `chatScheduleRun` with no AI provider returns explicit `failed` (never fakes ok).
    let run_err = stage.call("chatScheduleRun", serde_json::json!({ "id": sched_id }));
    assert!(!run_err.ok);
    assert_eq!(run_err.code, control_error::FAILED);

    // Remove via `chatScheduleRemove`.
    let removed = stage.call("chatScheduleRemove", serde_json::json!({ "id": sched_id }));
    assert!(removed.ok, "{} {}", removed.code, removed.message);
    assert_eq!(removed.result["removed"], true);

    let missing_rm = stage.call("chatScheduleRemove", serde_json::json!({ "id": sched_id }));
    assert!(!missing_rm.ok);
    assert_eq!(missing_rm.code, control_error::NOT_FOUND);
}

#[test]
fn chat_notify_emits_toast_records_notification_and_enforces_settings_and_rate_limit() {
    use tauri::Listener;

    let (mut stage, vault_dir) = Stage::with_full_runtimes(silent());
    std::fs::write(vault_dir.path().join("Żółta strona.md"), "# Żółta strona\n").unwrap();
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend.on_external_change(&vault_dir.path().to_string_lossy(), Origin::Other);
    }

    let toasts = Arc::new(Mutex::new(Vec::<String>::new()));
    let toasts_capture = Arc::clone(&toasts);
    stage._app.listen_any(SHELL_EVENT, move |ev| {
        if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(ev.payload())
            && parsed.get("type").and_then(serde_json::Value::as_str) == Some("toast")
            && let Some(msg) = parsed.get("message").and_then(serde_json::Value::as_str)
        {
            toasts_capture.lock().unwrap().push(msg.to_owned());
        }
    });

    let sent = stage.call(
        "chatNotify",
        serde_json::json!({
            "title": "Agent",
            "text": "Gotowe zażółć gęślą jaźń",
            "page": "Żółta strona",
            "path": "Czaty/demo.md"
        }),
    );
    assert!(sent.ok, "{} {}", sent.code, sent.message);
    assert_eq!(sent.result["sent"], true);
    assert_eq!(sent.result["opens"], "Żółta strona.md");
    assert!(
        toasts
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains("Gotowe zażółć gęślą jaźń"))
    );

    // Missing page returns `not_found`.
    let missing_page = stage.call(
        "chatNotify",
        serde_json::json!({
            "text": "Test",
            "page": "NieIstniejacaStrona",
            "path": "Czaty/demo.md"
        }),
    );
    assert!(!missing_page.ok);
    assert_eq!(missing_page.code, control_error::NOT_FOUND);

    // Disabling `extensionNotifications` refuses with `reason: "off"`.
    assert!(
        stage
            .call(
                "set",
                serde_json::json!({ "key": "extensionNotifications", "value": false })
            )
            .ok
    );
    let off = stage.call(
        "chatNotify",
        serde_json::json!({ "text": "Cicho", "path": "Czaty/demo.md" }),
    );
    assert!(!off.ok);
    assert_eq!(off.code, control_error::REFUSED);
    assert_eq!(off.details["reason"], "off");

    // Re-enable and hit the 10/hour rate limit on the 11th call for the same conversation.
    assert!(
        stage
            .call(
                "set",
                serde_json::json!({ "key": "extensionNotifications", "value": true })
            )
            .ok
    );
    for i in 2..=10 {
        let ok = stage.call(
            "chatNotify",
            serde_json::json!({ "text": format!("Ping {i}"), "path": "Czaty/demo.md" }),
        );
        assert!(ok.ok, "call #{i} failed: {} {}", ok.code, ok.message);
    }
    let limited = stage.call(
        "chatNotify",
        serde_json::json!({ "text": "Ping 11", "path": "Czaty/demo.md" }),
    );
    assert!(!limited.ok);
    assert_eq!(limited.code, control_error::REFUSED);
    assert_eq!(limited.details["reason"], "limit");
    assert!(limited.details["retryAfterMs"].as_u64().unwrap_or(0) > 0);
}

#[test]
fn chat_hook_executes_real_webhook_pipeline_and_enforces_token_and_rate_limit() {
    let (mut stage, vault_dir) = Stage::with_full_runtimes(silent());

    // Over the regular control socket without a Hook grant, `chatHook` is refused as unauthorized.
    let unauth = stage.call(
        "chatHook",
        serde_json::json!({ "token": "abc", "text": "hi" }),
    );
    assert!(!unauth.ok);
    assert_eq!(unauth.code, control_error::UNAUTHORIZED);

    // Register a real webhook rule in `AutomationRuntime` and obtain its secret token.
    let token = {
        let auto = stage.handle.state::<AutomationRuntime>();
        let state_arc = auto.state_arc();
        let mut guard = state_arc.lock().unwrap();
        let saved = guard
            .save_webhook(crate::automation::WebhookRuleInput {
                id: None,
                name: "Hook Żółć".to_owned(),
                enabled: true,
                prompt: "Zapisz wiadomość".to_owned(),
                target_mode: AutomationTargetMode::Page,
                target_page_title: "Webhooki Żółć".to_owned(),
                min_interval_seconds: 60,
                rotate_token: false,
                transform_seam: None,
            })
            .unwrap();
        saved.created_token.expect("fresh webhook token")
    };

    // Unknown token returns `{ status: "unknown" }`.
    let Dispatched::Ready(Ok(unknown)) = dispatch_control_method(
        &stage.handle,
        &stage.runtime.shared,
        "chatHook",
        "hooks",
        &serde_json::json!({ "token": "wrong-token", "text": "x" }),
    ) else {
        panic!("expected Ready(Ok) for unknown token");
    };
    assert_eq!(unknown["status"], "unknown");

    // Valid token writes the payload to the vault note and returns `status: "started"`.
    let Dispatched::Ready(Ok(started)) = dispatch_control_method(
        &stage.handle,
        &stage.runtime.shared,
        "chatHook",
        "hooks",
        &serde_json::json!({
            "token": token,
            "text": "Zażółć gęślą jaźń z webhooka",
            "kind": "text"
        }),
    ) else {
        panic!("expected Ready(Ok) for valid hook trigger");
    };
    assert_eq!(started["status"], "started");
    let output_path = started["outputPagePath"].as_str().unwrap();
    let written = std::fs::read_to_string(vault_dir.path().join(output_path)).unwrap();
    assert!(
        written.contains("Zażółć gęślą jaźń z webhooka"),
        "{written}"
    );

    // Immediate repeat trigger hits rate limit and returns `status: "busy"`.
    let Dispatched::Ready(Ok(busy)) = dispatch_control_method(
        &stage.handle,
        &stage.runtime.shared,
        "chatHook",
        "hooks",
        &serde_json::json!({ "token": token, "text": "again", "kind": "text" }),
    ) else {
        panic!("expected Ready(Ok) busy response");
    };
    assert_eq!(busy["status"], "busy");
    assert!(busy["retryAfterMs"].as_u64().unwrap_or(0) > 0);
}

#[test]
fn chat_request_secret_validates_params_and_refuses_explicitly_without_faking_ok() {
    let (mut stage, _vault) = Stage::with_full_runtimes(silent());

    let bad_url = stage.call(
        "chatRequestSecret",
        serde_json::json!({
            "label": "API Token",
            "url": "javascript:alert(1)"
        }),
    );
    assert!(!bad_url.ok);
    assert_eq!(bad_url.code, control_error::BAD_PARAMS);
    assert_eq!(bad_url.details["param"], "url");

    let bad_delivery = stage.call(
        "chatRequestSecret",
        serde_json::json!({
            "label": "API Token",
            "delivery": "clipboard"
        }),
    );
    assert!(!bad_delivery.ok);
    assert_eq!(bad_delivery.code, control_error::BAD_PARAMS);

    let refused = stage.call(
        "chatRequestSecret",
        serde_json::json!({
            "label": "Klucz API żółć",
            "url": "https://example.com/tokens",
            "delivery": "file"
        }),
    );
    assert!(!refused.ok);
    assert_eq!(refused.code, control_error::REFUSED);
    assert_eq!(refused.details["reason"], "unavailable");
}

#[test]
fn live_ipc_chat_orchestration_parent_filter_page_context_and_notes_access_option() {
    let mut stage = Stage::new(silent());
    let vault_dir = tempfile::tempdir().unwrap();
    let notes_dir = vault_dir.path().join("Notatki");
    std::fs::create_dir_all(&notes_dir).unwrap();
    std::fs::write(
        notes_dir.join("Żółw.md"),
        "# Plan żółwia\n- Sprawdzić moduł IPC\n",
    )
    .unwrap();
    let vault_str = vault_dir.path().to_string_lossy().into_owned();
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
            .expect("open temp vault");
    }

    // 1. Start parent thread with Polish page context, notesAccess=false, envMode="local".
    let parent = stage.call(
        "chatStart",
        serde_json::json!({
            "text": "Główny wątek żółwia",
            "page": "Notatki/Żółw.md",
            "notesAccess": false,
            "envMode": "local"
        }),
    );
    assert!(
        parent.ok,
        "parent chatStart failed: {} {}",
        parent.code, parent.message
    );
    let parent_path = parent.result["path"]
        .as_str()
        .expect("parent path")
        .to_owned();
    let parent_tid = parent.result["thread"]["id"]
        .as_str()
        .expect("parent thread id")
        .to_owned();
    assert_eq!(parent.result["page"], "Notatki/Żółw.md");
    assert_eq!(parent.result["notesAccess"], false);
    assert_eq!(parent.result["envMode"], "local");

    // 2. Toggle `notesAccess` on the saved thread via `chatOption` using `AI/thread--*.md`.
    let toggled = stage.call(
        "chatOption",
        serde_json::json!({
            "path": parent_path,
            "option": "notesAccess",
            "value": "true"
        }),
    );
    assert!(
        toggled.ok,
        "chatOption notesAccess failed: {} {}",
        toggled.code, toggled.message
    );
    assert_eq!(toggled.result["notesAccess"], true);
    assert_eq!(toggled.result["threadId"], parent_tid);

    // Invalid boolean for `notesAccess` fails with `bad_option`.
    let bad_bool = stage.call(
        "chatOption",
        serde_json::json!({
            "path": parent_path,
            "option": "notesAccess",
            "value": "może"
        }),
    );
    assert!(!bad_bool.ok);
    assert_eq!(bad_bool.code, "bad_option");

    // 3. Start a sub-conversation with `parent` and `wake: true`.
    let child = stage.call(
        "chatStart",
        serde_json::json!({
            "text": "Podwątek z polskimi znakami ąćęłńóśźż",
            "parent": parent_path,
            "wake": true
        }),
    );
    assert!(
        child.ok,
        "child chatStart failed: {} {}",
        child.code, child.message
    );
    assert_eq!(child.result["parentThreadId"], parent_tid);
    assert_eq!(child.result["parent"], parent_path);
    let child_path = child.result["path"]
        .as_str()
        .expect("child path")
        .to_owned();

    // 4. `chats` with `parent` returns ONLY the sub-conversation and annotates `parent`.
    let filtered = stage.call("chats", serde_json::json!({ "parent": parent_path }));
    assert!(filtered.ok, "{} {}", filtered.code, filtered.message);
    let convs = filtered.result["conversations"]
        .as_array()
        .expect("conversations");
    assert_eq!(
        convs.len(),
        1,
        "expected only 1 child conversation: {convs:?}"
    );
    assert_eq!(convs[0]["path"], child_path);
    assert_eq!(convs[0]["parent"], parent_path);
    assert_eq!(convs[0]["parentThreadId"], parent_tid);
    assert_eq!(filtered.result["total"], 1);

    // 5. `wake: true` woke the parent conversation with the child's completion summary.
    let parent_read = stage.call("chatRead", serde_json::json!({ "path": parent_path }));
    assert!(
        parent_read.ok,
        "{} {}",
        parent_read.code, parent_read.message
    );
    let parent_text = parent_read.result["text"].as_str().unwrap_or("");
    assert!(
        parent_text.contains(&child_path),
        "expected parent conversation to receive wake summary naming `{child_path}`, got:\n{parent_text}"
    );
}
