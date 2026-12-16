//! `ChatSecrets` transitions and error paths: a failing secret file, renames followed by the
//! turn's end, expiry, unknown clients, and closing the notebook with requests and files out.
//!
//! Every test runs over [`RecordingFs`], an in-memory `SecretFs` that scripts failures and records
//! each call, and its own `SecretRegistry`, so the redaction counts are the test's alone.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use brulion_app_chats::host::NotebookHost;
use brulion_app_chats::secrets::{
    ChatSecrets, MAX_WAIT_MS, MIN_WAIT_MS, SecretEvent, SecretReply, SecretRequest,
};
use brulion_app_chats::testing::FakeChatHost;
use brulion_log::SecretRegistry;
use brulion_qtjson::Object;
use brulion_secretdrop::{MAX_LIFETIME_MS, SecretFs};

const CHAT: &str = "AI/2026-12-16 Zażółć gęślą jaźń ąćęłńóśźż.md";
const RENAMED: &str = "AI/2026-12-16 Gęślą jaźń po zmianie nazwy.md";
const OTHER: &str = "AI/2026-12-16 Źdźbło łąki.md";
const BASE: &str = "/run/user/1000/brulion-sekrety";
const SECRET: &str = "ghp_ZażółćGęśląJaźń0123456789";
const SECRET_2: &str = "hasło-routera-ąćęłńóśźż-42";

/// In-memory [`SecretFs`] that records every call and fails on cue.
#[derive(Debug, Default)]
struct RecordingFs {
    dirs: BTreeSet<String>,
    files: BTreeMap<String, Vec<u8>>,
    locks: BTreeSet<String>,
    /// Outcome of each next `write_new_private_file` (`Ok(true)` once the script runs out). An
    /// `Ok(false)` leaves a partly written file behind, as a disk that fills mid-write does.
    writes: VecDeque<Result<bool, String>>,
    fail_lock: bool,
    fail_private: bool,
    calls: Vec<String>,
}

impl RecordingFs {
    fn new() -> Self {
        Self::default()
    }

    fn failing_writes(outcomes: impl IntoIterator<Item = Result<bool, String>>) -> Self {
        Self {
            writes: outcomes.into_iter().collect(),
            ..Self::default()
        }
    }

    fn secret_files(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    fn count(&self, op: &str) -> usize {
        self.calls
            .iter()
            .filter(|c| c.split(' ').next() == Some(op))
            .count()
    }

    fn removed(&self, path: &str) -> usize {
        self.calls
            .iter()
            .filter(|c| *c == &format!("remove_file {path}"))
            .count()
    }
}

impl SecretFs for RecordingFs {
    fn exists(&self, path: &str) -> bool {
        self.dirs.contains(path) || self.files.contains_key(path) || self.locks.contains(path)
    }

    fn is_dir(&self, path: &str) -> bool {
        self.dirs.contains(path)
    }

    fn is_symlink(&self, _path: &str) -> bool {
        false
    }

    fn make_path(&mut self, path: &str) -> bool {
        self.calls.push(format!("make_path {path}"));
        self.dirs.insert(path.to_owned());
        true
    }

    fn make_dir(&mut self, path: &str) -> bool {
        self.calls.push(format!("make_dir {path}"));
        self.dirs.insert(path.to_owned());
        true
    }

    fn make_private(&mut self, path: &str) -> bool {
        self.calls.push(format!("make_private {path}"));
        !self.fail_private
    }

    fn write_new_private_file(&mut self, path: &str, bytes: &[u8]) -> Result<bool, String> {
        self.calls.push(format!("write {path}"));
        let outcome = self.writes.pop_front().unwrap_or(Ok(true));
        match &outcome {
            Ok(true) => {
                self.files.insert(path.to_owned(), bytes.to_vec());
            }
            Ok(false) => {
                self.files
                    .insert(path.to_owned(), bytes[..bytes.len() / 2].to_vec());
            }
            Err(_) => {}
        }
        outcome
    }

    fn remove_file(&mut self, path: &str) -> bool {
        self.calls.push(format!("remove_file {path}"));
        self.files.remove(path).is_some()
    }

    fn remove_recursively(&mut self, path: &str) -> bool {
        self.calls.push(format!("remove_recursively {path}"));
        let prefix = format!("{path}/");
        self.files.retain(|k, _| !k.starts_with(&prefix));
        self.dirs.retain(|k| k != path && !k.starts_with(&prefix));
        true
    }

    fn try_lock(&mut self, path: &str) -> bool {
        self.calls.push(format!("try_lock {path}"));
        !self.fail_lock && self.locks.insert(path.to_owned())
    }

    fn unlock(&mut self, path: &str) {
        self.calls.push(format!("unlock {path}"));
        self.locks.remove(path);
    }

    fn run_folders(&self, _base: &str) -> Vec<String> {
        Vec::new()
    }

    fn run_locks(&self, _base: &str) -> Vec<String> {
        Vec::new()
    }
}

fn host_with(paths: &[&str]) -> FakeChatHost {
    let mut host = FakeChatHost::new();
    for p in paths {
        host.write(p, "- 🧑 Cześć, potrzebuję tokenu\n").unwrap();
    }
    host
}

fn request(path: &str, label: &str) -> SecretRequest {
    SecretRequest {
        path: path.to_owned(),
        label: label.to_owned(),
        reason: "Żeby wypchnąć gałąź".to_owned(),
        agent: "Agent Łucja".to_owned(),
        ..SecretRequest::default()
    }
}

fn ask(secrets: &mut ChatSecrets<RecordingFs>, host: &FakeChatHost, path: &str) -> u64 {
    secrets
        .ask(request(path, "Token GitHuba"), host)
        .expect("the request is queued")
}

/// The reply of request `id` among `events`.
fn reply_of(events: &[SecretEvent], id: u64) -> Option<&SecretReply> {
    events.iter().find_map(|e| match e {
        SecretEvent::Resolved { id: rid, reply } if *rid == id => Some(reply),
        _ => None,
    })
}

fn err_code(reply: Option<&SecretReply>) -> Option<(String, Object)> {
    match reply {
        Some(SecretReply::Err { code, details, .. }) => Some((code.clone(), details.clone())),
        _ => None,
    }
}

/// The file handed over in request `id`'s reply.
fn handed_file(events: &[SecretEvent], id: u64) -> String {
    match reply_of(events, id) {
        Some(SecretReply::Ok(o)) => {
            assert_eq!(o.value("delivery").to_qstring(), "file");
            o.value("file").to_qstring()
        }
        other => panic!("request {id} was not handed a file: {other:?}"),
    }
}

#[test]
fn send_when_the_disk_refuses_resolves_failed_and_leaves_no_state() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT]);
    let fs = RecordingFs::failing_writes([Err("Brak miejsca na dysku: ąę".to_owned())]);
    let mut secrets = ChatSecrets::with_registry(fs, BASE, &REG);
    let id = ask(&mut secrets, &host, CHAT);
    secrets.take_events();
    let serial = secrets.serial();

    assert!(!secrets.send(CHAT, SECRET, 0));

    let events = secrets.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        SecretEvent::Message { text, kind } if kind == "error" && text.contains("Brak miejsca na dysku: ąę")
    )));
    let (code, _) = err_code(reply_of(&events, id)).expect("failed reply");
    assert_eq!(code, "failed");
    assert!(events.contains(&SecretEvent::Changed));
    assert!(secrets.serial() > serial);
    // Nothing of the request or the value is left.
    assert!(!secrets.pending(CHAT));
    assert_eq!(secrets.pending_id(CHAT), None);
    assert!(secrets.card(CHAT).is_none());
    assert!(!secrets.holds_secret(CHAT));
    assert!(secrets.active_files(CHAT).is_empty());
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(REG.count(), 0);
    assert!(REG.redact(SECRET).contains(SECRET));
    assert_eq!(secrets.next_timer_ms(), None);
    // The request is gone: answering again does nothing, and the agent may ask again.
    assert!(!secrets.send(CHAT, SECRET, 0));
    assert!(secrets.take_events().is_empty());
    let again = ask(&mut secrets, &host, CHAT);
    assert_ne!(again, id);
    assert!(secrets.send(CHAT, SECRET, 0));
    let events = secrets.take_events();
    let file = handed_file(&events, again);
    assert_eq!(secrets.fs().secret_files(), vec![file.clone()]);
    assert_eq!(REG.count(), 1);
    secrets.turn_ended(CHAT, false);
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(REG.count(), 0);
}

#[test]
fn send_when_the_file_is_written_only_in_part_removes_it() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT]);
    let fs = RecordingFs::failing_writes([Ok(false)]);
    let mut secrets = ChatSecrets::with_registry(fs, BASE, &REG);
    let id = ask(&mut secrets, &host, CHAT);

    assert!(!secrets.send(CHAT, SECRET, 0));

    let events = secrets.take_events();
    let (code, _) = err_code(reply_of(&events, id)).expect("failed reply");
    assert_eq!(code, "failed");
    // The half-written file was deleted at once, not left for the 15 minutes.
    assert_eq!(secrets.fs().count("write"), 1);
    assert_eq!(secrets.fs().count("remove_file"), 1);
    assert!(secrets.fs().secret_files().is_empty());
    assert!(!secrets.holds_secret(CHAT));
    assert_eq!(REG.count(), 0);
    assert!(!secrets.pending(CHAT));
}

#[test]
fn send_when_the_private_folder_cannot_be_made_writes_nothing() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT, OTHER]);
    let fs = RecordingFs {
        fail_lock: true,
        ..RecordingFs::new()
    };
    let mut secrets = ChatSecrets::with_registry(fs, BASE, &REG);
    let id = ask(&mut secrets, &host, CHAT);
    assert!(!secrets.send(CHAT, SECRET, 0));
    let (code, _) = err_code(reply_of(&secrets.take_events(), id)).expect("failed reply");
    assert_eq!(code, "failed");
    assert_eq!(secrets.fs().count("write"), 0);
    assert!(secrets.fs().locks.is_empty());

    // A base that cannot be made private fails the same way.
    secrets.fs_mut().fail_lock = false;
    secrets.fs_mut().fail_private = true;
    let id = ask(&mut secrets, &host, OTHER);
    assert!(!secrets.send(OTHER, SECRET, 0));
    let (code, _) = err_code(reply_of(&secrets.take_events(), id)).expect("failed reply");
    assert_eq!(code, "failed");
    assert_eq!(secrets.fs().count("write"), 0);
    assert_eq!(REG.count(), 0);

    // An inline value needs no file: it is handed over even though files cannot be written.
    let id = secrets
        .ask(
            SecretRequest {
                inline_value: true,
                ..request(CHAT, "PIN")
            },
            &host,
        )
        .unwrap();
    assert!(secrets.send(CHAT, SECRET_2, 0));
    match reply_of(&secrets.take_events(), id) {
        Some(SecretReply::Ok(o)) => {
            assert_eq!(o.value("delivery").to_qstring(), "value");
            assert_eq!(o.value("value").to_qstring(), SECRET_2);
        }
        other => panic!("inline value not handed over: {other:?}"),
    }
    assert!(secrets.holds_secret(CHAT));
    assert!(secrets.active_files(CHAT).is_empty());
    assert_eq!(REG.count(), 1);
    secrets.turn_ended(CHAT, true);
    assert!(!secrets.holds_secret(CHAT));
    assert_eq!(REG.count(), 0);
}

#[test]
fn send_refuses_without_a_request_an_empty_value_or_path() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    assert!(!secrets.send(CHAT, SECRET, 0));
    assert!(!secrets.send("", SECRET, 0));
    ask(&mut secrets, &host, CHAT);
    assert!(!secrets.send(CHAT, "", 0));
    assert!(secrets.pending(CHAT));
    assert_eq!(secrets.fs().count("write"), 0);
    assert_eq!(REG.count(), 0);
}

#[test]
fn ask_refuses_paths_outside_the_conversation_folder_and_a_second_request() {
    static REG: SecretRegistry = SecretRegistry::new();
    let outside = "Rozmowa/Zażółć gęślą jaźń ąćęłńóśźż.md";
    // (On a case-insensitive disk the same note answers to another letter case too.)
    let upper = CHAT.to_uppercase();
    let host = host_with(&[CHAT, &upper, outside]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let Err(SecretReply::Err { code, .. }) = secrets.ask(request(outside, "Token"), &host) else {
        panic!("a note outside AI/ is no conversation");
    };
    assert_eq!(code, "not_found");
    let Err(SecretReply::Err { code, .. }) = secrets.ask(request(RENAMED, "Token"), &host) else {
        panic!("a missing conversation");
    };
    assert_eq!(code, "not_found");
    let Err(SecretReply::Err { code, .. }) = secrets.ask(request(CHAT, " \n\t "), &host) else {
        panic!("a blank label");
    };
    assert_eq!(code, "bad_params");

    ask(&mut secrets, &host, CHAT);
    // The same conversation in another letter case is the same conversation.
    let Err(SecretReply::Err { code, details, .. }) = secrets.ask(request(&upper, "Drugi"), &host)
    else {
        panic!("a second request while one waits");
    };
    assert_eq!(code, "busy");
    assert_eq!(details.value("label").to_qstring(), "Token GitHuba");
    assert!(secrets.pending(&CHAT.to_lowercase()));
}

#[test]
fn ask_clamps_the_wait_and_times_out_at_the_deadline() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT, OTHER]);
    let now = host.monotonic_ms() as i64;
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let short = secrets
        .ask(
            SecretRequest {
                wait_ms: -5,
                ..request(CHAT, "PIN")
            },
            &host,
        )
        .unwrap();
    let long = secrets
        .ask(
            SecretRequest {
                wait_ms: i64::MAX,
                ..request(OTHER, "Hasło")
            },
            &host,
        )
        .unwrap();
    assert_eq!(secrets.next_timer_ms(), Some(now + MIN_WAIT_MS));
    secrets.take_events();

    secrets.tick(now + MIN_WAIT_MS - 1);
    assert!(secrets.take_events().is_empty());
    secrets.tick(now + MIN_WAIT_MS);
    let events = secrets.take_events();
    assert_eq!(err_code(reply_of(&events, short)).unwrap().0, "timeout");
    assert!(reply_of(&events, long).is_none());
    assert_eq!(secrets.next_timer_ms(), Some(now + MAX_WAIT_MS));
    secrets.tick(now + MAX_WAIT_MS);
    assert_eq!(
        err_code(reply_of(&secrets.take_events(), long)).unwrap().0,
        "timeout"
    );
    assert_eq!(secrets.next_timer_ms(), None);
}

#[test]
fn renamed_conversation_loses_its_file_when_the_turn_ends_on_the_new_path() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let id = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, 0));
    let file = handed_file(&secrets.take_events(), id);

    host.rename(CHAT, RENAMED).unwrap();
    secrets.on_renamed(CHAT, RENAMED);
    // The file follows the conversation to its new name.
    assert_eq!(secrets.active_files(RENAMED), vec![file.clone()]);
    assert!(secrets.holds_secret(RENAMED));
    assert!(!secrets.holds_secret(CHAT));
    // The old name's turn is no more: ending it leaves the file alone.
    secrets.turn_ended(CHAT, false);
    assert_eq!(secrets.fs().secret_files(), vec![file.clone()]);

    secrets.turn_ended(RENAMED, false);
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(secrets.fs().removed(&file), 1);
    assert!(!secrets.holds_secret(RENAMED));
    assert_eq!(REG.count(), 0);
    assert!(REG.redact(SECRET).contains(SECRET));
}

#[test]
fn renamed_conversation_keeps_its_pending_request_and_answers_under_the_new_name() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    // A first secret handed over, then a second request in the same turn.
    let first = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, 0));
    let first_file = handed_file(&secrets.take_events(), first);
    let second = ask(&mut secrets, &host, CHAT);
    let serial = secrets.serial();

    host.rename(CHAT, RENAMED).unwrap();
    secrets.on_renamed(CHAT, RENAMED);
    assert!(secrets.serial() > serial);
    assert!(secrets.take_events().contains(&SecretEvent::Changed));
    assert!(!secrets.pending(CHAT));
    assert_eq!(secrets.pending_id(RENAMED), Some(second));
    assert_eq!(secrets.card(RENAMED).unwrap().label, "Token GitHuba");
    assert!(
        secrets
            .question_text(RENAMED)
            .contains("Agent Łucja asks for a secret: Token GitHuba")
    );

    assert!(secrets.send(RENAMED, SECRET_2, 0));
    let second_file = handed_file(&secrets.take_events(), second);
    let mut both = vec![first_file.clone(), second_file.clone()];
    both.sort();
    let mut active = secrets.active_files(RENAMED);
    active.sort();
    assert_eq!(active, both);
    assert_eq!(REG.count(), 2);

    secrets.turn_ended(RENAMED, true);
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(REG.count(), 0);
}

#[test]
fn a_new_conversation_under_a_renamed_ones_old_name_keeps_its_own_secret() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let old = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, 0));
    let renamed_file = handed_file(&secrets.take_events(), old);
    host.rename(CHAT, RENAMED).unwrap();
    secrets.on_renamed(CHAT, RENAMED);

    // A new conversation is started under the old name and is handed a secret of its own.
    host.write(CHAT, "- 🧑 Nowa rozmowa\n").unwrap();
    let new = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET_2, 0));
    let new_file = handed_file(&secrets.take_events(), new);
    assert_eq!(secrets.active_files(CHAT), vec![new_file.clone()]);
    assert_eq!(secrets.active_files(RENAMED), vec![renamed_file.clone()]);

    // The renamed conversation's turn ends: only its own file goes.
    secrets.turn_ended(RENAMED, false);
    assert_eq!(secrets.fs().secret_files(), vec![new_file.clone()]);
    assert!(secrets.holds_secret(CHAT));
    assert!(!secrets.holds_secret(RENAMED));
    assert!(!REG.redact(SECRET_2).contains(SECRET_2));
    assert!(REG.redact(SECRET).contains(SECRET));

    secrets.turn_ended(CHAT, false);
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(REG.count(), 0);
}

#[test]
fn expiry_deletes_the_file_and_forgets_the_conversation() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let t0 = 1_000;
    let id = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, t0));
    let file = handed_file(&secrets.take_events(), id);
    host.rename(CHAT, RENAMED).unwrap();
    secrets.on_renamed(CHAT, RENAMED);
    assert_eq!(secrets.next_timer_ms(), Some(t0 + MAX_LIFETIME_MS));

    secrets.tick(t0 + MAX_LIFETIME_MS - 1);
    assert!(secrets.take_events().is_empty());
    assert_eq!(secrets.fs().secret_files(), vec![file.clone()]);

    secrets.tick(t0 + MAX_LIFETIME_MS);
    let events = secrets.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SecretEvent::Expired { path, .. } if *path == file)),
        "{events:?}"
    );
    assert!(secrets.fs().secret_files().is_empty());
    assert!(!secrets.holds_secret(RENAMED));
    assert!(secrets.active_files(RENAMED).is_empty());
    assert_eq!(REG.count(), 0);
    assert_eq!(secrets.next_timer_ms(), None);

    // The turn ending afterwards deletes nothing twice.
    secrets.turn_ended(RENAMED, false);
    assert_eq!(secrets.fs().removed(&file), 1);

    // A later secret in the renamed conversation lives and dies on its own.
    let id = ask(&mut secrets, &host, RENAMED);
    assert!(secrets.send(RENAMED, SECRET_2, t0 + MAX_LIFETIME_MS));
    let later = handed_file(&secrets.take_events(), id);
    assert_eq!(secrets.active_files(RENAMED), vec![later.clone()]);
    secrets.turn_ended(RENAMED, false);
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(REG.count(), 0);
}

#[test]
fn expiry_of_one_secret_keeps_the_conversations_other_one() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let first = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, 0));
    let first_file = handed_file(&secrets.take_events(), first);
    let second = secrets
        .ask(
            SecretRequest {
                inline_value: true,
                ..request(CHAT, "PIN")
            },
            &host,
        )
        .unwrap();
    assert!(secrets.send(CHAT, SECRET_2, 60_000));
    assert!(matches!(
        reply_of(&secrets.take_events(), second),
        Some(SecretReply::Ok(_))
    ));

    secrets.tick(MAX_LIFETIME_MS);
    let events = secrets.take_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SecretEvent::Expired { path, .. } if *path == first_file))
    );
    // The inline value still lives, so it is still the conversation's.
    assert!(secrets.holds_secret(CHAT));
    assert_eq!(REG.count(), 1);
    assert!(!REG.redact(SECRET_2).contains(SECRET_2));

    secrets.tick(60_000 + MAX_LIFETIME_MS);
    assert!(
        secrets
            .take_events()
            .iter()
            .any(|e| matches!(e, SecretEvent::Expired { path, .. } if path.is_empty()))
    );
    assert!(!secrets.holds_secret(CHAT));
    assert_eq!(REG.count(), 0);
}

#[test]
fn drop_client_of_an_unknown_request_changes_nothing() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT, OTHER]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    let id = ask(&mut secrets, &host, CHAT);
    secrets.take_events();
    let serial = secrets.serial();

    secrets.drop_client(id + 100);
    secrets.drop_client(0);
    assert_eq!(secrets.serial(), serial);
    assert!(secrets.take_events().is_empty());
    assert_eq!(secrets.pending_id(CHAT), Some(id));

    // A known client: its card goes without a reply (nobody waits for one).
    let other = ask(&mut secrets, &host, OTHER);
    secrets.take_events();
    secrets.drop_client(id);
    assert_eq!(secrets.take_events(), vec![SecretEvent::Changed]);
    assert!(!secrets.pending(CHAT));
    assert_eq!(secrets.pending_id(OTHER), Some(other));
    // Its answer arriving late is refused and writes nothing.
    assert!(!secrets.send(CHAT, SECRET, 0));
    assert_eq!(secrets.fs().count("write"), 0);
    // Dropping it twice is harmless.
    let serial = secrets.serial();
    secrets.drop_client(id);
    assert_eq!(secrets.serial(), serial);
}

#[test]
fn reset_refuses_pending_requests_and_deletes_every_file() {
    static REG: SecretRegistry = SecretRegistry::new();
    let mut host = host_with(&[CHAT, OTHER]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    // CHAT: a file handed over, renamed, and a second request waiting.
    let first = ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, 0));
    let file = handed_file(&secrets.take_events(), first);
    host.rename(CHAT, RENAMED).unwrap();
    secrets.on_renamed(CHAT, RENAMED);
    let waiting = ask(&mut secrets, &host, RENAMED);
    // OTHER: an inline value handed over.
    secrets
        .ask(
            SecretRequest {
                inline_value: true,
                ..request(OTHER, "PIN")
            },
            &host,
        )
        .unwrap();
    assert!(secrets.send(OTHER, SECRET_2, 0));
    secrets.take_events();
    assert_eq!(REG.count(), 2);

    secrets.reset();

    let events = secrets.take_events();
    let (code, details) = err_code(reply_of(&events, waiting)).expect("refused reply");
    assert_eq!(code, "refused");
    assert_eq!(details.value("reason").to_qstring(), "closed");
    assert!(!secrets.pending(RENAMED));
    assert!(secrets.fs().secret_files().is_empty());
    assert_eq!(secrets.fs().removed(&file), 1);
    assert!(!secrets.holds_secret(RENAMED));
    assert!(!secrets.holds_secret(OTHER));
    assert_eq!(REG.count(), 0);
    assert_eq!(secrets.next_timer_ms(), None);

    // Nothing is deleted twice afterwards, and the notebook can be used again.
    secrets.turn_ended(RENAMED, false);
    secrets.tick(MAX_LIFETIME_MS * 2);
    assert!(secrets.take_events().is_empty());
    assert_eq!(secrets.fs().removed(&file), 1);
    let again = ask(&mut secrets, &host, OTHER);
    assert!(secrets.send(OTHER, SECRET, 0));
    handed_file(&secrets.take_events(), again);
    assert_eq!(REG.count(), 1);
}

#[test]
fn turn_ended_refuses_the_waiting_request_with_its_reason() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    for (stopped, reason) in [(true, "stopped"), (false, "ended")] {
        let id = ask(&mut secrets, &host, CHAT);
        secrets.turn_ended(&CHAT.to_uppercase(), stopped);
        let (code, details) = err_code(reply_of(&secrets.take_events(), id)).unwrap();
        assert_eq!(code, "refused");
        assert_eq!(details.value("reason").to_qstring(), reason);
        assert!(!secrets.pending(CHAT));
    }
    // An empty path or a conversation with nothing out does nothing.
    secrets.turn_ended("", true);
    secrets.turn_ended(OTHER, true);
    assert!(secrets.take_events().is_empty());
}

#[test]
fn dropping_the_controller_removes_its_run_folder_and_lock() {
    static REG: SecretRegistry = SecretRegistry::new();
    let host = host_with(&[CHAT]);
    let mut secrets = ChatSecrets::with_registry(RecordingFs::new(), BASE, &REG);
    ask(&mut secrets, &host, CHAT);
    assert!(secrets.send(CHAT, SECRET, 0));
    assert_eq!(secrets.fs().locks.len(), 1);
    assert_eq!(REG.count(), 1);
    drop(secrets);
    assert_eq!(REG.count(), 0);
}
