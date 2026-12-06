//! `tst_acp_codehost.cpp`: Code mode's threads on another computer — the slug of ids and worktrees,
//! project ids, the --projects file, a new worktree's folder and branch, what a thread's session
//! names in `_meta`, a turn's checkpoint, and what a device asks of git there.

mod common;

use std::sync::{Arc, Mutex};

use brulion_acp::{
    Block, CHECKPOINT_METHOD, CODE_META_KEY, ClientEvent, CodeSession, GitKind, HostProject,
    MAX_COMMIT_MESSAGE_CHARS, MAX_HOST_PROJECTS, MAX_PULL_REQUEST_BODY_CHARS,
    MAX_PULL_REQUEST_TITLE_CHARS, MAX_REMOTE_BRANCHES, MAX_REMOTE_CHANGES, MAX_REMOTE_PATH_CHARS,
    RemoteBranch, RemoteCheckpoint, RemoteError, RemoteErrorKind, RemoteGitRequest,
    RemoteGitResult, RemoteTurn, SCRATCH_PROJECT, TurnInput, checkpoint_notification,
    default_worktrees_root, fetch_remote_branches, host_projects_json, is_project_id,
    parse_host_projects, project_slug, pull_request_number, read_checkpoint,
    remote_branches_from_json, remote_branches_json, remote_git, take_code_session,
    with_code_session, worktree_place,
};
use brulion_host::{Header, Http, HttpCallback, HttpRequest, HttpResponse, HttpResult, RequestId};
use brulion_qt::clean_path;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_qurl::Url;
use common::{Agent, j, jo, q, s};

fn st(x: &str) -> String {
    x.to_owned()
}

fn session(project: &str, worktree: &str, branch: &str) -> CodeSession {
    CodeSession {
        project: st(project),
        worktree: st(worktree),
        branch: st(branch),
        thread: String::new(),
    }
}

#[test]
fn slug() {
    let rows = [
        ("words", st("Mój Projekt (2)!"), "moj-projekt-2"),
        ("Polish", st("Łódź — żółw"), "lodz-zolw"),
        ("a title", st("Napraw błąd #12"), "napraw-blad-12"),
        ("nothing left", st("…"), "project"),
        ("empty", String::new(), "project"),
        ("long", "a".repeat(60), &"a".repeat(40)),
        ("dashes", st("--a--b--"), "a-b"),
    ];
    for (name, text, slug) in rows {
        assert_eq!(project_slug(&text), slug, "{name}");
        assert!(is_project_id(&project_slug(&text)), "{name}");
    }
}

#[test]
fn project_ids() {
    let rows = [
        ("slug", st("projekt-zolwia"), true),
        ("numbered", st("ala-2"), true),
        ("empty", String::new(), false),
        ("upper case", st("Ala"), false),
        ("a path", st("../ala"), false),
        ("a slash", st("a/b"), false),
        ("Polish", st("żółw"), false),
        ("leading dash", st("-a"), false),
        ("double dash", st("a--b"), false),
        ("too long", "a".repeat(61), false),
    ];
    for (name, id, ok) in rows {
        assert_eq!(is_project_id(&id), ok, "{name}");
    }
}

#[test]
fn projects_file() {
    let json = r#"[
        {"id": "zolw", "name": "Projekt  żółwia", "path": "/home/ala/kod/zolw/", "worktreesRoot": "/home/ala/drzewa"},
        {"id": "zolw", "name": "drugi", "path": "/x"},
        {"id": "../x", "name": "zły", "path": "/x"},
        {"id": "bez-sciezki", "name": "x"},
        {"id": "wzgledna", "path": "kod/x"},
        {"id": "zly-korzen", "path": "/x", "worktreesRoot": "drzewa"},
        {"id": "bez-nazwy", "path": "/srv/x"},
        7
    ]"#;
    let read = parse_host_projects(json.as_bytes()).expect("a list");
    assert_eq!(read.len(), 2);
    assert_eq!(
        read[0],
        HostProject {
            id: st("zolw"),
            name: st("Projekt żółwia"),
            path: st("/home/ala/kod/zolw"),
            worktrees_root: st("/home/ala/drzewa")
        }
    );
    assert_eq!(read[1].name, "bez-nazwy"); // (no name: its id)
    assert_eq!(
        parse_host_projects(&host_projects_json(&read)),
        Ok(read.clone())
    );
    // No list: refused, with why.
    let error = parse_host_projects(br#"{"projects": []}"#).expect_err("no list");
    assert!(!error.is_empty());
    assert!(parse_host_projects(b"nie json").is_err());
    // At most MAX_HOST_PROJECTS.
    let many: Vec<String> = (0..MAX_HOST_PROJECTS + 5)
        .map(|i| format!(r#"{{"id":"p-{i}","path":"/p/{i}"}}"#))
        .collect();
    let list = format!("[{}]", many.join(","));
    assert_eq!(
        parse_host_projects(list.as_bytes()).unwrap().len(),
        MAX_HOST_PROJECTS
    );
}

#[test]
fn worktrees() {
    let taken = [
        st("/drzewa/zolw/napraw-blad-12"),
        st("/drzewa/zolw/napraw-blad-12-2"),
    ];
    let is_taken = |f: &str| taken.iter().any(|t| t == f);
    let place = worktree_place("/drzewa", "zolw", "Napraw błąd #12", Some(&is_taken));
    assert_eq!(place.folder, "/drzewa/zolw/napraw-blad-12-3");
    assert_eq!(place.branch, "brulion/napraw-blad-12-3");
    let first = worktree_place("", "zolw", "Nowy wątek", None);
    assert_eq!(
        first.folder,
        clean_path(&format!("{}/zolw/nowy-watek", default_worktrees_root()))
    );
    assert_eq!(first.branch, "brulion/nowy-watek");
}

#[test]
fn session_json() {
    let sess = session("zolw", "/home/ala/drzewa/zolw/napraw", "brulion/napraw");
    assert_eq!(
        CodeSession::from_json(&Value::Object(sess.to_json())),
        Some(sess)
    );
    assert_eq!(
        CodeSession::from_json(&j(r#"{"project":"zolw"}"#)),
        Some(session("zolw", "", ""))
    );
    // A worktree as it is cleaned.
    assert_eq!(
        CodeSession::from_json(&j(r#"{"project":"zolw","worktree":"/a/b/../c/"}"#))
            .unwrap()
            .worktree,
        "/a/c"
    );
    // None: no object, an id that is none, a worktree that is not absolute, a NUL, a branch of lines.
    assert!(CodeSession::from_json(&Value::from("zolw")).is_none());
    assert!(CodeSession::from_json(&j(r#"{"project":"../etc"}"#)).is_none());
    assert!(CodeSession::from_json(&j(r#"{"project":"zolw","worktree":"drzewa/x"}"#)).is_none());
    let mut nul = jo(r#"{"project":"zolw"}"#);
    nul.insert("worktree", "/a\0b");
    assert!(CodeSession::from_json(&Value::Object(nul)).is_none());
    assert!(CodeSession::from_json(&j(r#"{"project":"zolw","branch":"a\nb"}"#)).is_none());
    let long = format!(
        r#"{{"project":"zolw","worktree":{}}}"#,
        q(&format!("/{}", "a".repeat(MAX_REMOTE_PATH_CHARS)))
    );
    assert!(CodeSession::from_json(&j(&long)).is_none());
    // A thread without a project: SCRATCH_PROJECT and the thread's folder name there (a project
    // id's characters); without one, or one that is no such name: none.
    let scratch = CodeSession {
        project: st(SCRATCH_PROJECT),
        thread: st("2026-11-29-hejo"),
        ..CodeSession::default()
    };
    assert_eq!(
        CodeSession::from_json(&Value::Object(scratch.to_json())),
        Some(scratch.clone())
    );
    assert!(scratch.is_scratch());
    assert!(!CodeSession::default().is_scratch());
    assert!(CodeSession::from_json(&j(&format!(r#"{{"project":"{SCRATCH_PROJECT}"}}"#))).is_none());
    assert!(
        CodeSession::from_json(&j(&format!(
            r#"{{"project":"{SCRATCH_PROJECT}","thread":"../x"}}"#
        )))
        .is_none()
    );
    // (a project's: no thread)
    assert!(CodeSession::from_json(&j(r#"{"project":"zolw","thread":"a"}"#)).is_none());
}

#[test]
fn taken_out() {
    // Written into a session's request with other `_meta` keys, taken out again.
    let sess = session("zolw", "", "");
    let mut params = jo(r#"{"cwd":"/telefon","_meta":{"brulion/app":{"handle":"h"}}}"#);
    params = with_code_session(params, &sess);
    let mut message = jo(r#"{"jsonrpc":"2.0","id":3,"method":"session/new"}"#);
    message.insert("params", params);
    let mut malformed = true;
    assert_eq!(
        take_code_session(&mut message, &mut malformed),
        Some(sess.clone())
    );
    assert!(!malformed);
    let meta = message
        .value("params")
        .to_object()
        .value("_meta")
        .to_object();
    assert!(!meta.contains_key(CODE_META_KEY));
    assert!(meta.contains_key("brulion/app"));
    // Its `_meta` alone: dropped.
    let mut alone = jo(r#"{"method":"session/load"}"#);
    alone.insert(
        "params",
        with_code_session(jo(r#"{"sessionId":"s1"}"#), &sess),
    );
    assert!(take_code_session(&mut alone, &mut malformed).is_some());
    assert!(!alone.value("params").to_object().contains_key("_meta"));
    assert_eq!(
        alone
            .value("params")
            .to_object()
            .value("sessionId")
            .to_qstring(),
        "s1"
    );
    // A malformed one: taken out all the same, and said so.
    let mut bad =
        jo(r#"{"method":"session/resume","params":{"_meta":{"brulion/code":{"project":"/etc"}}}}"#);
    assert!(take_code_session(&mut bad, &mut malformed).is_none());
    assert!(malformed);
    assert!(!bad.value("params").to_object().contains_key("_meta"));
    // Other methods: untouched.
    let mut prompt = jo(r#"{"method":"session/prompt"}"#);
    prompt.insert("params", with_code_session(Object::new(), &sess));
    let before = prompt.clone();
    assert!(take_code_session(&mut prompt, &mut malformed).is_none());
    assert!(!malformed);
    assert_eq!(prompt, before);
    // None: none.
    let mut plain = jo(r#"{"method":"session/new","params":{"cwd":"/x"}}"#);
    assert!(take_code_session(&mut plain, &mut malformed).is_none());
    assert!(!malformed);
}

#[test]
fn checkpoint() {
    let c = RemoteCheckpoint {
        session: st("s1"),
        turn: st("tura-1"),
        id: st("0123456789abcdef0123456789abcdef"),
        at: st("2026-11-26T10:00:00Z"),
    };
    let n = checkpoint_notification(&c);
    assert_eq!(n.value("method").to_qstring(), CHECKPOINT_METHOD);
    assert!(!n.contains_key("id")); // (a notification)
    assert_eq!(
        read_checkpoint(&n.value("params").to_object()),
        Some(c.clone())
    );
    // Ids that are none: refused.
    for id in [
        String::new(),
        st("../x"),
        st("a b"),
        st("a//b"),
        "a".repeat(201),
        st("żółw"),
    ] {
        let mut p = n.value("params").to_object();
        p.insert("checkpoint", jo(&format!(r#"{{"id":{}}}"#, q(&id))));
        assert!(read_checkpoint(&p).is_none(), "{id}");
    }
    // (no session)
    assert!(read_checkpoint(&jo(&format!(r#"{{"checkpoint":{{"id":"{}"}}}}"#, c.id))).is_none());
    // The turn kept carries it.
    let turn = RemoteTurn::from_json(&jo(&format!(
        r#"{{"session":"s1","turn":"tura-1","state":"done","checkpoint":{{"id":"{}","at":"{}"}}}}"#,
        c.id, c.at
    )))
    .expect("a turn");
    assert_eq!(turn.checkpoint, c.id);
    assert_eq!(turn.checkpoint_at, c.at);
    assert!(
        RemoteTurn::from_json(&jo(r#"{"state":"done"}"#))
            .unwrap()
            .checkpoint
            .is_empty()
    );
}

#[test]
fn client_hears_the_checkpoint() {
    let mut agent = Agent::new();
    let mut input = TurnInput {
        cwd: st("/home/ala/kod/zolw"),
        first_prompt: vec![Block::text_block("Napraw testy")],
        prompt: vec![Block::text_block("Napraw testy")],
        ..TurnInput::default()
    };
    input
        .session_meta
        .insert(CODE_META_KEY, session("zolw", "", "").to_json());
    assert!(agent.client.prompt("AI/Wątek żółwia.md", input));
    let init = agent.last("initialize");
    agent.reply(&init, j(r#"{"protocolVersion":1,"agentCapabilities":{}}"#));
    let created = agent.last("session/new");
    assert_eq!(s(&created, "params._meta.brulion/code.project"), "");
    assert_eq!(
        created
            .value("params")
            .to_object()
            .value("_meta")
            .to_object()
            .value(CODE_META_KEY)
            .to_object()
            .value("project")
            .to_qstring(),
        "zolw"
    );
    agent.reply(&created, j(r#"{"sessionId":"s1"}"#));
    let heard = |agent: &mut Agent| -> Vec<(String, String, Object)> {
        agent
            .events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::ExtensionNotified {
                    key,
                    method,
                    params,
                } => Some((key.clone(), method.clone(), params.clone())),
                _ => None,
            })
            .collect()
    };
    // The computer's notification: handed on with its conversation …
    agent.write(checkpoint_notification(&RemoteCheckpoint {
        session: st("s1"),
        turn: String::new(),
        id: st("abc123"),
        at: st("2026-11-26T10:00:00Z"),
    }));
    let h = heard(&mut agent);
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].0, "AI/Wątek żółwia.md");
    assert_eq!(h[0].1, CHECKPOINT_METHOD);
    assert_eq!(read_checkpoint(&h[0].2).unwrap().id, "abc123");
    // … of a session it knows not: no conversation.
    agent.write(checkpoint_notification(&RemoteCheckpoint {
        session: st("s9"),
        turn: String::new(),
        id: st("abc124"),
        at: String::new(),
    }));
    let h = heard(&mut agent);
    assert_eq!(h.len(), 2);
    assert!(h[1].0.is_empty());
    // Other notifications are not extensions'.
    agent.write_text(r#"{"method":"other/thing","params":{"sessionId":"s1"}}"#);
    assert_eq!(heard(&mut agent).len(), 2);
    assert!(!agent.sent().is_empty());
}

#[test]
fn git_requests() {
    for k in [
        GitKind::Commit,
        GitKind::Push,
        GitKind::PullRequest,
        GitKind::Revert,
    ] {
        assert_eq!(
            RemoteGitRequest::kind_of(RemoteGitRequest::endpoint(k)),
            Some(k)
        );
    }
    assert_eq!(RemoteGitRequest::endpoint(GitKind::PullRequest), "pr");
    assert!(RemoteGitRequest::kind_of("worktrees").is_none());
    assert!(RemoteGitRequest::kind_of("").is_none());
    // Written and read back, each kind with what it takes (nothing else).
    let commit = RemoteGitRequest {
        worktree: st("/home/ala/drzewa/zolw/napraw"),
        message: st("Napraw błąd żółwia\n\nTreść"),
        files: vec![st("src/żółw.cpp"), st("Dom.md")],
        ..RemoteGitRequest::default()
    };
    assert_eq!(
        RemoteGitRequest::from_json(GitKind::Commit, &Value::Object(commit.to_json())),
        Ok(commit.clone())
    );
    assert_eq!(commit.problem(), "");
    let pr = RemoteGitRequest {
        kind: GitKind::PullRequest,
        title: st("Rabat 10%"),
        body: st("Opis zmian"),
        base: st("main"),
        draft: true,
        ..RemoteGitRequest::default()
    };
    assert_eq!(
        RemoteGitRequest::from_json(GitKind::PullRequest, &Value::Object(pr.to_json())),
        Ok(pr.clone())
    );
    assert!(!pr.to_json().contains_key("message"));
    let revert = RemoteGitRequest {
        kind: GitKind::Revert,
        checkpoint: st("0123456789abcdef0123456789abcdef"),
        ..RemoteGitRequest::default()
    };
    assert_eq!(
        RemoteGitRequest::from_json(GitKind::Revert, &Value::Object(revert.to_json())),
        Ok(revert.clone())
    );
    assert!(!revert.to_json().contains_key("title"));
    let push = RemoteGitRequest {
        kind: GitKind::Push,
        ..RemoteGitRequest::default()
    };
    assert_eq!(push.to_json(), Object::new());
    assert_eq!(
        RemoteGitRequest::from_json(GitKind::Push, &j("{}")),
        Ok(push)
    );
    // A worktree as it is cleaned; no object: refused.
    assert_eq!(
        RemoteGitRequest::from_json(GitKind::Push, &j(r#"{"worktree":"/a/b/../c/"}"#))
            .unwrap()
            .worktree,
        "/a/c"
    );
    assert_eq!(
        RemoteGitRequest::from_json(GitKind::Push, &j("[]")),
        Err(st("bad_request"))
    );
}

#[test]
fn git_refusals() {
    let ok = r#"{"message":"Napraw"}"#;
    let with = |key: &str, v: Value| {
        let mut o = jo(ok);
        o.insert(key, v);
        Value::Object(o)
    };
    let obj = |text: &str| j(text);
    let mut many: Vec<Value> = (0..MAX_REMOTE_CHANGES)
        .map(|i| Value::from(format!("plik-{i}.md")))
        .collect();
    let as_many = Value::Array(many.clone());
    many.push(Value::from("jeszcze.md"));
    let too_many = Value::Array(many);
    let mut nul_worktree = Object::new();
    nul_worktree.insert("worktree", "/a\0b");
    let rows: Vec<(&str, GitKind, Value, &str)> = vec![
        ("no message", GitKind::Commit, obj("{}"), "bad_message"),
        (
            "blank message",
            GitKind::Commit,
            obj(r#"{"message":" \n\t "}"#),
            "bad_message",
        ),
        (
            "message not text",
            GitKind::Commit,
            obj(r#"{"message":7}"#),
            "bad_message",
        ),
        (
            "long message",
            GitKind::Commit,
            obj(&format!(
                r#"{{"message":{}}}"#,
                q(&"ż".repeat(MAX_COMMIT_MESSAGE_CHARS + 1))
            )),
            "bad_message",
        ),
        (
            "relative worktree",
            GitKind::Commit,
            with("worktree", Value::from("drzewa/x")),
            "bad_worktree",
        ),
        (
            "worktree NUL",
            GitKind::Push,
            Value::Object(nul_worktree),
            "bad_worktree",
        ),
        (
            "worktree not text",
            GitKind::Push,
            obj(r#"{"worktree":true}"#),
            "bad_worktree",
        ),
        (
            "files not a list",
            GitKind::Commit,
            with("files", Value::from("Dom.md")),
            "bad_files",
        ),
        (
            "a file not text",
            GitKind::Commit,
            with("files", j("[3]")),
            "bad_files",
        ),
        (
            "dot dot",
            GitKind::Commit,
            with("files", j(r#"["../obcy"]"#)),
            "bad_files",
        ),
        (
            "inner dot dot",
            GitKind::Commit,
            with("files", j(r#"["a/../../b"]"#)),
            "bad_files",
        ),
        (
            "absolute",
            GitKind::Commit,
            with("files", j(r#"["/etc/passwd"]"#)),
            "bad_files",
        ),
        (
            "backslash",
            GitKind::Commit,
            with("files", j(r#"["a\\..\\b"]"#)),
            "bad_files",
        ),
        (
            ".git",
            GitKind::Commit,
            with("files", j(r#"[".git/config"]"#)),
            "bad_files",
        ),
        (
            ".git alone",
            GitKind::Commit,
            with("files", j(r#"[".git"]"#)),
            "bad_files",
        ),
        (
            ".GIT inside",
            GitKind::Commit,
            with("files", j(r#"["a/.GIT/hooks/x"]"#)),
            "bad_files",
        ),
        (
            "empty file",
            GitKind::Commit,
            with("files", j(r#"[""]"#)),
            "bad_files",
        ),
        (
            "file NUL",
            GitKind::Commit,
            with("files", j(r#"["a\u0000b"]"#)),
            "bad_files",
        ),
        (
            "long file",
            GitKind::Commit,
            with(
                "files",
                j(&format!(r#"["{}"]"#, "a".repeat(MAX_REMOTE_PATH_CHARS + 1))),
            ),
            "bad_files",
        ),
        (
            "as many files as taken",
            GitKind::Commit,
            with("files", as_many),
            "",
        ),
        (
            "too many files",
            GitKind::Commit,
            with("files", too_many),
            "bad_files",
        ),
        ("no title", GitKind::PullRequest, obj("{}"), "bad_title"),
        (
            "blank title",
            GitKind::PullRequest,
            obj(r#"{"title":"   "}"#),
            "bad_title",
        ),
        (
            "long title",
            GitKind::PullRequest,
            obj(&format!(
                r#"{{"title":"{}"}}"#,
                "a".repeat(MAX_PULL_REQUEST_TITLE_CHARS + 1)
            )),
            "bad_title",
        ),
        (
            "long body",
            GitKind::PullRequest,
            obj(&format!(
                r#"{{"title":"t","body":"{}"}}"#,
                "a".repeat(MAX_PULL_REQUEST_BODY_CHARS + 1)
            )),
            "bad_body",
        ),
        (
            "base option",
            GitKind::PullRequest,
            obj(r#"{"title":"t","base":"--repo=x"}"#),
            "bad_base",
        ),
        (
            "base dots",
            GitKind::PullRequest,
            obj(r#"{"title":"t","base":"a..b"}"#),
            "bad_base",
        ),
        (
            "base space",
            GitKind::PullRequest,
            obj(r#"{"title":"t","base":"a b"}"#),
            "bad_base",
        ),
        (
            "base long",
            GitKind::PullRequest,
            obj(&format!(r#"{{"title":"t","base":"{}"}}"#, "a".repeat(251))),
            "bad_base",
        ),
        (
            "no checkpoint",
            GitKind::Revert,
            obj("{}"),
            "bad_checkpoint",
        ),
        (
            "checkpoint path",
            GitKind::Revert,
            obj(r#"{"checkpoint":"../x"}"#),
            "bad_checkpoint",
        ),
        (
            "checkpoint Polish",
            GitKind::Revert,
            obj(r#"{"checkpoint":"żółw"}"#),
            "bad_checkpoint",
        ),
        // Fine: what each takes.
        (
            "commit",
            GitKind::Commit,
            with("files", j(r#"["src/a b/żółw.md",".gitignore"]"#)),
            "",
        ),
        ("commit all", GitKind::Commit, obj(ok), ""),
        (
            "push",
            GitKind::Push,
            obj(r#"{"worktree":"/home/ala/x"}"#),
            "",
        ),
        (
            "pr",
            GitKind::PullRequest,
            obj(r#"{"title":"Żółw","base":"release/2.0"}"#),
            "",
        ),
        (
            "revert",
            GitKind::Revert,
            obj(r#"{"checkpoint":"abc-12_x"}"#),
            "",
        ),
    ];
    for (name, kind, body, code) in rows {
        let r = RemoteGitRequest::from_json(kind, &body);
        assert_eq!(r.is_ok(), code.is_empty(), "{name}");
        match r {
            Ok(r) => assert_eq!(r.problem(), "", "{name}"),
            Err(got) => assert_eq!(got, code, "{name}"),
        }
    }
}

#[test]
fn git_results() {
    let r = RemoteGitResult {
        message: st("Zatwierdzono"),
        commit: st("0123abc"),
        branch: st("brulion/żółw"),
        remote: st("origin"),
        url: st("https://github.com/ja/repo/pull/17"),
        number: 17,
        restored: vec![st("Dom.md")],
        removed: vec![st("Nowy.md")],
        kept: vec![st("build/x")],
    };
    assert_eq!(RemoteGitResult::from_json(&r.to_json()), r);
    assert_eq!(
        RemoteGitResult::from_json(&Object::new()),
        RemoteGitResult::default()
    );
    assert!(!RemoteGitResult::default().to_json().contains_key("number"));
    // (What is no text left out of a list; at most MAX_REMOTE_CHANGES.)
    let mut many = vec![Value::from(3), Value::from("a")];
    many.extend((0..MAX_REMOTE_CHANGES + 5).map(|i| Value::from(format!("p{i}"))));
    let mut o = Object::new();
    o.insert("restored", Value::Array(many));
    let read = RemoteGitResult::from_json(&o);
    assert_eq!(read.restored.len(), MAX_REMOTE_CHANGES);
    assert_eq!(read.restored[0], "a");
    // (Texts of the host cut to their sizes.)
    let cut = RemoteGitResult::from_json(&jo(&format!(
        r#"{{"commit":"{}","message":"{}","number":-3}}"#,
        "a".repeat(150),
        "ż".repeat(2500)
    )));
    assert_eq!(cut.commit.len(), 100);
    assert_eq!(brulion_util::strings::utf16_len(&cut.message), 2000);
    assert_eq!(cut.number, 0);
}

#[test]
fn pull_request_numbers() {
    let rows = [
        ("github", "https://github.com/ja/repo/pull/17", 17),
        ("slash after", "https://github.com/ja/repo/pull/9/", 9),
        (
            "files tab",
            "https://github.com/ja/repo/pull/123/files",
            123,
        ),
        (
            "merge request",
            "https://example.com/x/-/merge_requests/4",
            0,
        ),
        ("no number", "https://github.com/ja/repo/pull/abc", 0),
        ("empty", "", 0),
        ("zero", "https://github.com/ja/repo/pull/0", 0),
        ("too big", "https://github.com/ja/repo/pull/99999999999", 0),
    ];
    for (name, url, number) in rows {
        assert_eq!(pull_request_number(url), number, "{name}");
    }
}

/// A transport that answers inside `send` with a response the test sets (a test double: the real
/// hosts answer later).
#[derive(Default)]
struct Instant {
    sent: Mutex<Vec<HttpRequest>>,
    answer: Mutex<HttpResponse>,
}

impl Http for Instant {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        self.sent.lock().unwrap().push(request);
        let answer: HttpResult = Ok(self.answer.lock().unwrap().clone());
        done(answer);
        RequestId(1)
    }

    fn cancel(&self, _id: RequestId) {}
}

impl Instant {
    fn set(&self, status: u16, body: &str) {
        *self.answer.lock().unwrap() = HttpResponse {
            status,
            headers: vec![Header::new("content-type", "application/json")],
            body: body.as_bytes().to_vec(),
        };
    }
}

#[test]
fn branches() {
    // A project's branches there (a new worktree's base picked on the phone): written by the host,
    // read back bounded — no name, a name twice, a name that is no branch's left out.
    let sent = vec![
        RemoteBranch {
            name: st("main"),
            remote: false,
            current: true,
            is_default: true,
        },
        RemoteBranch {
            name: st("żółw/rabat"),
            ..RemoteBranch::default()
        },
        RemoteBranch {
            name: st("origin/obcy"),
            remote: true,
            ..RemoteBranch::default()
        },
    ];
    let mut list = remote_branches_json(&sent);
    list.push(j(r#"{"name":"main"}"#));
    list.push(j(r#"{"name":"-rf"}"#));
    list.push(j(r#"{"remote":true}"#));
    let mut answer = Object::new();
    answer.insert("branches", Value::Array(list));
    assert_eq!(remote_branches_from_json(&answer), sent);
    let many: Vec<Value> = (0..MAX_REMOTE_BRANCHES + 5)
        .map(|i| j(&format!(r#"{{"name":"b{i}"}}"#)))
        .collect();
    let mut big = Object::new();
    big.insert("branches", Value::Array(many));
    assert_eq!(remote_branches_from_json(&big).len(), MAX_REMOTE_BRANCHES);

    let transport = Instant::default();
    let mut body = Object::new();
    body.insert("branches", Value::Array(remote_branches_json(&sent)));
    transport.set(200, &to_json(&Value::Object(body), JsonFormat::Compact));
    let got: Arc<Mutex<Option<(Vec<RemoteBranch>, RemoteError)>>> = Arc::new(Mutex::new(None));
    let base = Url::new("https://pi.example.ts.net:8790");
    let sink = Arc::clone(&got);
    fetch_remote_branches(
        &transport,
        &base,
        "bat_x",
        "zolw",
        Box::new(move |b, e| *sink.lock().unwrap() = Some((b, e))),
    );
    let request = transport.sent.lock().unwrap()[0].clone();
    assert_eq!(request.method, "GET");
    assert!(
        Url::new(&request.url)
            .path_decoded()
            .ends_with("/projects/zolw/branches")
    );
    let (branches, error) = got.lock().unwrap().take().unwrap();
    assert!(!error.failed());
    assert_eq!(branches, sent);
    transport.set(
        404,
        r#"{"error":{"code":"not_found","message":"Not found"}}"#,
    );
    let sink = Arc::clone(&got);
    fetch_remote_branches(
        &transport,
        &base,
        "zolw",
        "zolw",
        Box::new(move |b, e| *sink.lock().unwrap() = Some((b, e))),
    );
    let (branches, error) = got.lock().unwrap().take().unwrap();
    assert_eq!(error.status, 404);
    assert!(branches.is_empty());
}

#[test]
fn git_sent() {
    // The device's side: sent to the endpoint with its body; an answer or an error read.
    let transport = Instant::default();
    transport.set(
        200,
        r#"{"commit":"abc","branch":"main","message":"Committed abc"}"#,
    );
    let base = Url::new("https://pi.example.ts.net:8790");
    let result: Arc<Mutex<Option<(RemoteGitResult, RemoteError)>>> = Arc::new(Mutex::new(None));
    let ask = |request: &RemoteGitRequest| {
        let sink = Arc::clone(&result);
        remote_git(
            &transport,
            &base,
            "bat_x",
            "zolw",
            request,
            Box::new(move |r, e| *sink.lock().unwrap() = Some((r, e))),
        );
        result.lock().unwrap().take().expect("answered at once")
    };
    let mut commit = RemoteGitRequest {
        message: st("Napraw żółwia"),
        ..RemoteGitRequest::default()
    };
    let (r, error) = ask(&commit);
    {
        let sent = transport.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].method, "POST");
        let path = Url::new(&sent[0].url).path_decoded();
        assert!(path.ends_with("/projects/zolw/commit"), "{path}");
        assert_eq!(
            brulion_qtjson::parse(&sent[0].body).unwrap(),
            Value::Object(commit.to_json())
        );
        assert!(sent[0].timeout_ms > 60_000); // (the repository's hooks run)
    }
    assert!(!error.failed());
    assert_eq!(r.commit, "abc");
    assert_eq!(r.branch, "main");
    assert_eq!(r.message, "Committed abc");
    // A pull request: its number from the address when the host gave none.
    transport.set(200, r#"{"url":"https://github.com/ja/repo/pull/21"}"#);
    let pr = RemoteGitRequest {
        kind: GitKind::PullRequest,
        title: st("Tytuł"),
        ..RemoteGitRequest::default()
    };
    let (r, _) = ask(&pr);
    {
        let sent = transport.sent.lock().unwrap();
        let path = Url::new(&sent.last().unwrap().url).path_decoded();
        assert!(path.ends_with("/projects/zolw/pr"));
        assert!(sent.last().unwrap().timeout_ms > 120_000); // (a push and gh over the network)
    }
    assert_eq!(r.number, 21);
    // The host's refusal.
    transport.set(
        409,
        r#"{"error":{"code":"git_failed","message":"Nothing to commit"}}"#,
    );
    let (_, error) = ask(&commit);
    assert_eq!(error.kind, RemoteErrorKind::Refused);
    assert_eq!(error.code, "git_failed");
    assert_eq!(error.detail, "Nothing to commit");
    // Refused here: never sent.
    let before = transport.sent.lock().unwrap().len();
    commit.message = st("   ");
    let (_, error) = ask(&commit);
    assert_eq!(transport.sent.lock().unwrap().len(), before);
    assert_eq!(error.kind, RemoteErrorKind::Refused);
    assert_eq!(error.status, 400);
    assert_eq!(error.code, "bad_message");
}
