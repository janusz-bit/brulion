//! Code mode's threads on another computer (`codehost.h`, docs/CODE.md "Threads on the phone",
//! docs/CLI.md "AI agents for other devices" → "Code mode's projects"): the projects a computer's
//! user added in Code mode there are offered to the devices paired with its `brulion-cli acp
//! serve`, and a thread of one of them runs its turns there — in the project's folder or a worktree
//! of it, with a git checkpoint before each turn — while the device keeps the conversation.
//!
//! ```text
//! device → host   GET  projects                              → {projects: [{id, name, path}]}
//!                 POST projects/<id>/worktrees {title, base} → 201 {folder, branch}
//!                 GET  projects/<id>/branches                → {branches: [{name, remote, current, isDefault}]}
//!                 GET  projects/<id>/changes?worktree=&since= → {changes: [{path, oldPath, change, …}]}
//!                 GET  projects/<id>/diff?worktree=&since=&path=&oldPath= → {path, oldText, newText, …}
//!                 POST projects/<id>/commit | push | pr | revert → what git did there
//!                 session/new | load | resume  params._meta["brulion/code"] = {project, worktree, branch}
//! host → device   {"jsonrpc": "2.0", "method": "_brulion/checkpoint",
//!                  "params": {sessionId, turn, checkpoint: {id, at}}}
//! ```
//!
//! A project id names a folder this computer's user added — never a folder the device names; what
//! a device asks of git there ([`RemoteGitRequest`]) is refused unless it reads: a commit's message
//! is never empty, its files are paths inside the work tree, a checkpoint an id.

use std::collections::HashSet;

use brulion_host::Http;
use brulion_qt::{clean_path, eq_ignoring_case, percent_encoded, simplified, string_to_i32};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;
use unicode_normalization::UnicodeNormalization;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::json::{array, obj, object, string, strings};
use crate::remote::{Done, RemoteError, RemoteErrorKind, remote_error_of, remote_request};
use crate::text::{left, trimmed};

/// The feature a host names (GET info's `features`, a stream's answer) when it runs Code mode's
/// threads (`acp serve --projects`).
pub const CODE_FEATURE: &str = "code";
/// The feature a host names when it runs threads without a project too: a session of
/// [`SCRATCH_PROJECT`] works in a folder of its own there, `~/.brulion/scratch/<CodeSession::thread>`.
pub const SCRATCH_FEATURE: &str = "scratch";
pub const SCRATCH_PROJECT: &str = "scratch";
/// The key of a session's [`CodeSession`] in its request's params' `_meta`.
pub const CODE_META_KEY: &str = "brulion/code";
/// The notification of a turn's checkpoint (an extension method of the protocol).
pub const CHECKPOINT_METHOD: &str = "_brulion/checkpoint";
/// The projects a host offers at most.
pub const MAX_HOST_PROJECTS: usize = 100;
/// The longest title of a new worktree's thread, and the longest path the host takes.
pub const MAX_WORKTREE_TITLE_CHARS: usize = 200;
pub const MAX_REMOTE_PATH_CHARS: usize = 4096;
/// The changes of one answer at most (more: `truncated`).
pub const MAX_REMOTE_CHANGES: usize = 1000;
/// The longest commit message, pull request title and description a device sends.
pub const MAX_COMMIT_MESSAGE_CHARS: usize = 20000;
pub const MAX_PULL_REQUEST_TITLE_CHARS: usize = 256;
pub const MAX_PULL_REQUEST_BODY_CHARS: usize = 65536;
/// The biggest body of a git request (a commit's message and files).
pub const MAX_REMOTE_GIT_BODY_BYTES: usize = 1024 * 1024;
/// The branches of one answer at most.
pub const MAX_REMOTE_BRANCHES: usize = 500;

/// A checkpoint's id: 1–200 of `[A-Za-z0-9_-]`, '/'-separated parts (none empty) — gitcli's rule.
fn is_checkpoint_id(id: &str) -> bool {
    if id.is_empty()
        || utf16_len(id) > 200
        || id.starts_with('/')
        || id.ends_with('/')
        || id.contains("//")
    {
        return false;
    }
    id.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/'))
}

/// An absolute path the host may be named: without a NUL, not too long.
fn absolute_path(path: &str) -> bool {
    !path.is_empty()
        && utf16_len(path) <= MAX_REMOTE_PATH_CHARS
        && !path.contains('\0')
        && path.starts_with('/')
}

/// A value of the address's query (percent-encoded: a path's spaces, "&", "#" …).
fn query_value(value: &str) -> String {
    percent_encoded(value)
}

/// A path inside a work tree, as git writes it: relative, '/'-separated, no part "", "." or "..",
/// nothing of .git, no NUL or backslash.
fn work_tree_part(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".." && !eq_ignoring_case(part, ".git")
}

fn work_tree_path(path: &str) -> bool {
    if path.is_empty()
        || utf16_len(path) > MAX_REMOTE_PATH_CHARS
        || path.contains('\0')
        || path.contains('\\')
    {
        return false;
    }
    !path.starts_with('/') && path.split('/').all(work_tree_part)
}

/// A name a branch may have, as far as this side tells (the host asks git's own rule too).
fn branch_char(c: char) -> bool {
    c > ' ' && c != '\u{7f}' && !"~^:?*[\\".contains(c)
}

/// A part of a name git refuses in a branch's ("..", "@{", "//", ".lock" at its end).
fn bad_branch_part(name: &str) -> bool {
    name.ends_with(".lock") || name.contains("..") || name.contains("@{") || name.contains("//")
}

fn branch_like(name: &str) -> bool {
    if name.is_empty()
        || utf16_len(name) > 250
        || name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
    {
        return false;
    }
    !bad_branch_part(name) && name.chars().all(branch_char)
}

/// The strings of a JSON list (at most `max`; what is no text left out).
fn strings_of(value: &Value, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for v in value.items() {
        if out.len() >= max {
            break;
        }
        if let Some(s) = v.as_str() {
            out.push(s.to_owned());
        }
    }
    out
}

/// "Mój Projekt (2)!" → "moj-projekt-2": lower-case ASCII letters, digits and dashes, Polish
/// letters without their marks, at most 40 characters ("project" when nothing is left) — the ids
/// of projects and the names of worktrees (the same rule as the app's `CodeProjects::slug()`).
pub fn project_slug(text: &str) -> String {
    // (Letters without their marks: "żółw" → "zolw"; "ł" has no decomposition.)
    let mut out = String::new();
    let mut dash = false;
    for c in text.nfkd() {
        let a = if c == 'ł' || c == 'Ł' { 'l' } else { c };
        if a.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            out.push(a.to_ascii_lowercase());
            dash = false;
        } else if a.general_category() != GeneralCategory::NonspacingMark {
            dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "project".to_owned()
    } else {
        out
    }
}

/// An id a project may have: what [`project_slug`] gives, with a "-<n>" after it (1–60
/// characters).
pub fn is_project_id(id: &str) -> bool {
    if id.is_empty()
        || utf16_len(id) > 60
        || id.starts_with('-')
        || id.ends_with('-')
        || id.contains("--")
    {
        return false;
    }
    id.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A project of the computer (the server's --projects file).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostProject {
    pub id: String,
    pub name: String,
    /// Absolute, clean.
    pub path: String,
    /// Where its new worktrees go ("" the default: [`default_worktrees_root`]).
    pub worktrees_root: String,
}

/// The projects of the --projects file: a JSON list [{id, name, path, worktreesRoot}] (an entry
/// without a valid id or an absolute path, or of an id given before, left out; at most
/// [`MAX_HOST_PROJECTS`]). `Err`: no JSON list, with why.
pub fn parse_host_projects(json: &[u8]) -> Result<Vec<HostProject>, String> {
    let list = match parse(json) {
        Ok(Value::Array(list)) => list,
        Ok(_) => return Err("no JSON list of projects ([{id, name, path}])".to_owned()),
        Err(e) => return Err(e.error_string().to_owned()),
    };
    let mut out: Vec<HostProject> = Vec::new();
    for v in &list {
        let o = v.to_object();
        let id = string(&o, "id");
        let name = left(&simplified(&string(&o, "name")), 80).to_owned();
        let path = string(&o, "path");
        let root = string(&o, "worktreesRoot");
        if !is_project_id(&id)
            || !absolute_path(&path)
            || (!root.is_empty() && !absolute_path(&root))
            || out.iter().any(|q| q.id == id)
        {
            continue;
        }
        out.push(HostProject {
            name: if name.is_empty() { id.clone() } else { name },
            id,
            path: clean_path(&path),
            worktrees_root: if root.is_empty() {
                String::new()
            } else {
                clean_path(&root)
            },
        });
        if out.len() >= MAX_HOST_PROJECTS {
            break;
        }
    }
    Ok(out)
}

pub fn host_projects_json(projects: &[HostProject]) -> Vec<u8> {
    let list: Vec<Value> = projects
        .iter()
        .map(|p| {
            let mut o = obj([
                ("id", p.id.as_str().into()),
                ("name", p.name.as_str().into()),
                ("path", p.path.as_str().into()),
            ]);
            if !p.worktrees_root.is_empty() {
                o.insert("worktreesRoot", p.worktrees_root.as_str());
            }
            Value::Object(o)
        })
        .collect();
    to_json(&Value::Array(list), JsonFormat::Indented).into_bytes()
}

/// The user's home folder (`QDir::homePath()`: `$HOME`, else the root).
fn home_path() -> String {
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() => clean_path(&home),
        _ => "/".to_owned(),
    }
}

/// `QDir(dir).filePath(name)`.
fn file_path(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        return name.to_owned();
    }
    if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// ~/.brulion/worktrees (the app's default too).
pub fn default_worktrees_root() -> String {
    file_path(&home_path(), ".brulion/worktrees")
}

/// Where threads without a project work, each in a folder of its own (~/.brulion/scratch — the
/// app's own default too).
pub fn default_scratch_root() -> String {
    file_path(&home_path(), ".brulion/scratch")
}

/// The folder and the branch of a new worktree.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreePlace {
    pub folder: String,
    pub branch: String,
}

/// The folder and the branch of a new worktree for a thread `title` of project `id`:
/// <root>/<id>/<slug of title> (-2, -3 … while `taken` says a folder is there) and
/// "brulion/<that name>" — as the app's `CodeProjects::worktreeFor()`.
pub fn worktree_place(
    root: &str,
    id: &str,
    title: &str,
    taken: Option<&dyn Fn(&str) -> bool>,
) -> WorktreePlace {
    let base = project_slug(title);
    let root = if root.is_empty() {
        default_worktrees_root()
    } else {
        root.to_owned()
    };
    let dir = file_path(&root, id);
    let mut name = base.clone();
    let mut n = 2;
    while taken.is_some_and(|t| t(&file_path(&dir, &name))) {
        name = format!("{base}-{n}");
        n += 1;
    }
    WorktreePlace {
        folder: clean_path(&file_path(&dir, &name)),
        branch: format!("brulion/{name}"),
    }
}

/// What a session of a thread names (its request's `_meta`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeSession {
    /// The host's project id.
    pub project: String,
    /// An absolute folder on the host ("" the project's own).
    pub worktree: String,
    /// The worktree's branch, as the thread's page says ("" none).
    pub branch: String,
    /// A thread without a project ([`SCRATCH_PROJECT`]): its folder's name there.
    pub thread: String,
}

impl CodeSession {
    pub fn is_empty(&self) -> bool {
        self.project.is_empty()
    }

    pub fn is_scratch(&self) -> bool {
        self.project == SCRATCH_PROJECT
    }

    pub fn thread_fits(&self) -> bool {
        // A thread without a project names its folder there (a project id's characters); a
        // project's none.
        if self.is_scratch() {
            is_project_id(&self.thread)
        } else {
            self.thread.is_empty()
        }
    }

    pub fn to_json(&self) -> Object {
        let mut o = obj([("project", self.project.as_str().into())]);
        if !self.worktree.is_empty() {
            o.insert("worktree", self.worktree.as_str());
        }
        if !self.branch.is_empty() {
            o.insert("branch", self.branch.as_str());
        }
        if !self.thread.is_empty() {
            o.insert("thread", self.thread.as_str());
        }
        o
    }

    /// `None`: no object, or a project id that is none, a worktree that is not an absolute path
    /// (or too long, or holds a NUL), a branch of a line break or too long.
    pub fn from_json(value: &Value) -> Option<CodeSession> {
        let o = value.as_object()?;
        let mut s = CodeSession {
            project: string(o, "project"),
            worktree: string(o, "worktree"),
            branch: string(o, "branch"),
            thread: string(o, "thread"),
        };
        if !s.thread_fits() {
            return None;
        }
        if !is_project_id(&s.project)
            || (!s.worktree.is_empty() && !absolute_path(&s.worktree))
            || utf16_len(&s.branch) > 250
            || s.branch.contains(['\n', '\r', '\0'])
        {
            return None;
        }
        if !s.worktree.is_empty() {
            s.worktree = clean_path(&s.worktree);
        }
        Some(s)
    }
}

/// `params` of a session's request with `session` in its `_meta` (other keys kept).
pub fn with_code_session(mut params: Object, session: &CodeSession) -> Object {
    let mut meta = object(&params, "_meta");
    meta.insert(CODE_META_KEY, session.to_json());
    params.insert("_meta", meta);
    params
}

/// The [`CodeSession`] of a session/new, session/load or session/resume message, taken out of it
/// (its `_meta` left without it, dropped when nothing is left). `None`: none — `malformed` true
/// when there was one that did not read (taken out all the same: the host refuses the request).
pub fn take_code_session(message: &mut Object, malformed: &mut bool) -> Option<CodeSession> {
    *malformed = false;
    let method = string(message, "method");
    if method != "session/new" && method != "session/load" && method != "session/resume" {
        return None;
    }
    let mut params = object(message, "params");
    let mut meta = object(&params, "_meta");
    if !meta.contains_key(CODE_META_KEY) {
        return None;
    }
    let session = CodeSession::from_json(meta.value(CODE_META_KEY));
    if session.is_none() {
        *malformed = true;
    }
    meta.remove(CODE_META_KEY);
    if meta.is_empty() {
        params.remove("_meta");
    } else {
        params.insert("_meta", meta);
    }
    message.insert("params", params);
    session
}

/// A checkpoint the host took before a turn of a thread (git: refs/brulion/checkpoints/<id>).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteCheckpoint {
    /// The agent's session.
    pub session: String,
    /// The turn's id (its prompt's _meta "brulion/turn"; "" none).
    pub turn: String,
    /// The checkpoint's (a gitcli checkpoint id).
    pub id: String,
    /// When (ISO 8601, UTC).
    pub at: String,
}

/// The `_brulion/checkpoint` notification of `c` (a JSON-RPC message).
pub fn checkpoint_notification(c: &RemoteCheckpoint) -> Object {
    let mut params = obj([
        ("sessionId", c.session.as_str().into()),
        (
            "checkpoint",
            obj([("id", c.id.as_str().into()), ("at", c.at.as_str().into())]).into(),
        ),
    ]);
    if !c.turn.is_empty() {
        params.insert("turn", c.turn.as_str());
    }
    obj([
        ("jsonrpc", "2.0".into()),
        ("method", CHECKPOINT_METHOD.into()),
        ("params", params.into()),
    ])
}

/// The checkpoint of that notification's params; `None` for one that is none (no session, an id
/// that is no checkpoint's).
pub fn read_checkpoint(params: &Object) -> Option<RemoteCheckpoint> {
    let checkpoint = object(params, "checkpoint");
    let c = RemoteCheckpoint {
        session: left(&string(params, "sessionId"), 500).to_owned(),
        turn: left(&string(params, "turn"), 200).to_owned(),
        id: string(&checkpoint, "id"),
        at: left(&string(&checkpoint, "at"), 40).to_owned(),
    };
    if c.session.is_empty() || !is_checkpoint_id(&c.id) {
        return None;
    }
    Some(c)
}

// ---- The device's side ---------------------------------------------------------------------------

/// A project the host offers (GET projects).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteProject {
    pub id: String,
    pub name: String,
    /// Its folder on the host.
    pub path: String,
}

/// GET projects: the host's projects (entries that are none left out). A host without them (an
/// older one): [`RemoteErrorKind::Refused`], status 404.
pub fn fetch_remote_projects(
    http: &dyn Http,
    base: &Url,
    token: &str,
    done: Done<Vec<RemoteProject>>,
) {
    http.send(
        remote_request("GET", base, "projects", token, None),
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let mut projects: Vec<RemoteProject> = Vec::new();
            if !e.failed() {
                for v in array(&o, "projects") {
                    let p = v.to_object();
                    let mut r = RemoteProject {
                        id: string(&p, "id"),
                        name: left(&simplified(&string(&p, "name")), 80).to_owned(),
                        path: string(&p, "path"),
                    };
                    if !is_project_id(&r.id)
                        || !absolute_path(&r.path)
                        || projects.iter().any(|q| q.id == r.id)
                    {
                        continue;
                    }
                    if r.name.is_empty() {
                        r.name = r.id.clone();
                    }
                    projects.push(r);
                    if projects.len() >= MAX_HOST_PROJECTS {
                        break;
                    }
                }
            }
            done(projects, e);
        }),
    );
}

/// A new worktree of a project made on the host.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteWorktree {
    pub folder: String,
    pub branch: String,
}

/// POST projects/<id>/worktrees {title, base}: a new worktree of the project made there for a
/// thread `title` (a new branch from `from`, "" the project's HEAD): its folder and branch there.
pub fn create_remote_worktree(
    http: &dyn Http,
    base: &Url,
    token: &str,
    project: &str,
    title: &str,
    from: &str,
    done: Done<RemoteWorktree>,
) {
    let mut body = obj([("title", left(title, MAX_WORKTREE_TITLE_CHARS).into())]);
    if !from.is_empty() {
        body.insert("base", from);
    }
    let mut request = remote_request(
        "POST",
        base,
        &format!("projects/{}/worktrees", query_value(project)),
        token,
        Some(&body),
    );
    request.timeout_ms += 60_000; // (git makes the worktree: a big repository takes a while)
    http.send(
        request,
        Box::new(move |result| {
            let mut o = Object::new();
            let mut e = remote_error_of(&result, Some(&mut o));
            let mut w = RemoteWorktree::default();
            if !e.failed() {
                w.folder = string(&o, "folder");
                w.branch = string(&o, "branch");
                if !absolute_path(&w.folder) {
                    e = RemoteError::new(
                        RemoteErrorKind::Malformed,
                        e.status,
                        "",
                        "no folder in the answer",
                    );
                }
            }
            done(w, e);
        }),
    );
}

/// A branch of a project there (GET projects/<id>/branches → {branches: [{name, remote?,
/// current?, isDefault?}]}): as gitcli's `pickerBranches()` lists them — a new worktree's base
/// picked on a device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteBranch {
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub is_default: bool,
}

pub fn remote_branches_json(branches: &[RemoteBranch]) -> Vec<Value> {
    branches
        .iter()
        .map(|b| {
            let mut o = obj([("name", b.name.as_str().into())]);
            if b.remote {
                o.insert("remote", true);
            }
            if b.current {
                o.insert("current", true);
            }
            if b.is_default {
                o.insert("isDefault", true);
            }
            Value::Object(o)
        })
        .collect()
}

/// The answer's branches: at most [`MAX_REMOTE_BRANCHES`], each with a name a branch may have (as
/// a worktree's base is checked), none twice.
pub fn remote_branches_from_json(answer: &Object) -> Vec<RemoteBranch> {
    let mut branches = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for v in array(answer, "branches") {
        let o = v.to_object();
        let name = string(&o, "name");
        if !branch_like(&name) || seen.contains(&name) {
            continue;
        }
        seen.insert(name.clone());
        branches.push(RemoteBranch {
            name,
            remote: o.value("remote").to_bool(),
            current: o.value("current").to_bool(),
            is_default: o.value("isDefault").to_bool(),
        });
        if branches.len() >= MAX_REMOTE_BRANCHES {
            break;
        }
    }
    branches
}

pub fn fetch_remote_branches(
    http: &dyn Http,
    base: &Url,
    token: &str,
    project: &str,
    done: Done<Vec<RemoteBranch>>,
) {
    let endpoint = format!("projects/{}/branches", query_value(project));
    http.send(
        remote_request("GET", base, &endpoint, token, None),
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let branches = if e.failed() {
                Vec::new()
            } else {
                remote_branches_from_json(&o)
            };
            done(branches, e);
        }),
    );
}

/// One changed file of a project there (GET projects/<id>/changes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteChange {
    pub path: String,
    /// A rename: where it came from.
    pub old_path: String,
    /// gitcli's `changeName()`: "modified", "added", "deleted", "renamed", "untracked" …
    pub change: String,
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
}

impl Default for RemoteChange {
    fn default() -> Self {
        Self {
            path: String::new(),
            old_path: String::new(),
            change: String::new(),
            additions: -1,
            deletions: -1,
            binary: false,
        }
    }
}

/// What a changes' request tells: the changes, whether there were more, the error.
pub type ChangesDone = Box<dyn FnOnce(Vec<RemoteChange>, bool, RemoteError) + Send>;

/// The files of the project's folder (or its worktree `worktree`) that changed since the
/// checkpoint `since` ("" against HEAD: every change not committed); `truncated`: more than
/// [`MAX_REMOTE_CHANGES`].
pub fn fetch_remote_changes(
    http: &dyn Http,
    base: &Url,
    token: &str,
    project: &str,
    worktree: &str,
    since: &str,
    done: ChangesDone,
) {
    let endpoint = format!(
        "projects/{}/changes?worktree={}&since={}",
        query_value(project),
        query_value(worktree),
        query_value(since)
    );
    http.send(
        remote_request("GET", base, &endpoint, token, None),
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let mut changes: Vec<RemoteChange> = Vec::new();
            if !e.failed() {
                for v in array(&o, "changes") {
                    let c = v.to_object();
                    let r = RemoteChange {
                        path: string(&c, "path"),
                        old_path: string(&c, "oldPath"),
                        change: string(&c, "change"),
                        additions: c.value("additions").to_int_or(-1),
                        deletions: c.value("deletions").to_int_or(-1),
                        binary: c.value("binary").to_bool(),
                    };
                    if r.path.is_empty() || utf16_len(&r.path) > MAX_REMOTE_PATH_CHARS {
                        continue;
                    }
                    changes.push(r);
                    if changes.len() >= MAX_REMOTE_CHANGES {
                        break;
                    }
                }
            }
            done(changes, o.value("truncated").to_bool(), e);
        }),
    );
}

/// A file's two texts there (GET projects/<id>/diff).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteDiff {
    pub path: String,
    pub old_text: String,
    pub new_text: String,
    pub old_exists: bool,
    pub new_exists: bool,
    pub binary: bool,
    pub too_large: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn fetch_remote_diff(
    http: &dyn Http,
    base: &Url,
    token: &str,
    project: &str,
    worktree: &str,
    since: &str,
    path: &str,
    old_path: &str,
    done: Done<RemoteDiff>,
) {
    let endpoint = format!(
        "projects/{}/diff?worktree={}&since={}&path={}&oldPath={}",
        query_value(project),
        query_value(worktree),
        query_value(since),
        query_value(path),
        query_value(old_path)
    );
    http.send(
        remote_request("GET", base, &endpoint, token, None),
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let mut d = RemoteDiff::default();
            if !e.failed() {
                d.path = string(&o, "path");
                d.old_text = string(&o, "oldText");
                d.new_text = string(&o, "newText");
                d.old_exists = o.value("oldExists").to_bool();
                d.new_exists = o.value("newExists").to_bool();
                d.binary = o.value("binary").to_bool();
                d.too_large = o.value("tooLarge").to_bool();
            }
            done(d, e);
        }),
    );
}

// ---- Git of a project there ---------------------------------------------------------------------------

/// What a device asks of the git of a project's folder there (or its worktree).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitKind {
    #[default]
    Commit,
    Push,
    PullRequest,
    Revert,
}

impl GitKind {
    const ALL: [GitKind; 4] = [
        GitKind::Commit,
        GitKind::Push,
        GitKind::PullRequest,
        GitKind::Revert,
    ];
}

/// What a device asks of the git of a project's folder there (or its worktree): a commit, a push,
/// a pull request, a turn reverted (POST projects/<id>/commit | push | pr | revert).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteGitRequest {
    pub kind: GitKind,
    /// An absolute folder there ("" the project's own).
    pub worktree: String,
    /// Commit: never empty.
    pub message: String,
    /// Commit: the files to commit (relative); none: every change.
    pub files: Vec<String>,
    /// PullRequest.
    pub title: String,
    /// PullRequest ("" none).
    pub body: String,
    /// PullRequest: the branch it goes into ("" the repository's default).
    pub base: String,
    /// PullRequest.
    pub draft: bool,
    /// Revert: the files back as this checkpoint has them.
    pub checkpoint: String,
}

impl RemoteGitRequest {
    /// "commit" | "push" | "pr" | "revert".
    pub fn endpoint(kind: GitKind) -> &'static str {
        match kind {
            GitKind::Commit => "commit",
            GitKind::Push => "push",
            GitKind::PullRequest => "pr",
            GitKind::Revert => "revert",
        }
    }

    /// The kind of an endpoint's last part; `None`: none of them.
    pub fn kind_of(endpoint: &str) -> Option<GitKind> {
        GitKind::ALL
            .into_iter()
            .find(|k| endpoint == Self::endpoint(*k))
    }

    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        if !self.worktree.is_empty() {
            o.insert("worktree", self.worktree.as_str());
        }
        match self.kind {
            GitKind::Commit => {
                o.insert("message", self.message.as_str());
                if !self.files.is_empty() {
                    o.insert("files", strings(&self.files));
                }
            }
            GitKind::PullRequest => {
                o.insert("title", self.title.as_str());
                o.insert("body", self.body.as_str());
                if !self.base.is_empty() {
                    o.insert("base", self.base.as_str());
                }
                if self.draft {
                    o.insert("draft", true);
                }
            }
            GitKind::Revert => o.insert("checkpoint", self.checkpoint.as_str()),
            GitKind::Push => {}
        }
        o
    }

    /// The request of a body (`kind` from the endpoint); `Err` the error code when it is no object
    /// or [`Self::problem`] names one.
    pub fn from_json(kind: GitKind, body: &Value) -> Result<RemoteGitRequest, String> {
        let mut r = RemoteGitRequest {
            kind,
            ..RemoteGitRequest::default()
        };
        let mut why = match body.as_object() {
            Some(o) => read_git_fields(o, &mut r),
            None => "bad_request".to_owned(),
        };
        if why.is_empty() {
            why = r.problem();
        }
        if why.is_empty() { Ok(r) } else { Err(why) }
    }

    /// Why it cannot be asked ("" it can): "bad_worktree" (no absolute folder), "bad_message"
    /// (empty, too long), "bad_files" (too many, a path that leaves the work tree or goes into
    /// .git), "bad_title", "bad_body", "bad_base" (no branch's name), "bad_checkpoint".
    pub fn problem(&self) -> String {
        if !self.worktree.is_empty() && !absolute_path(&self.worktree) {
            return "bad_worktree".to_owned();
        }
        match self.kind {
            GitKind::Commit => commit_problem(self),
            GitKind::PullRequest => pull_request_problem(self),
            GitKind::Revert => {
                if is_checkpoint_id(&self.checkpoint) {
                    String::new()
                } else {
                    "bad_checkpoint".to_owned()
                }
            }
            GitKind::Push => String::new(),
        }
    }
}

/// The text of `key` ("" when it is not there); false when it is there and no text.
fn text_of(o: &Object, key: &str) -> (String, bool) {
    let v = o.value(key);
    if v.is_undefined() || v.is_null() {
        return (String::new(), true);
    }
    (v.to_qstring(), v.is_string())
}

/// The fields of `o` a request of its kind takes; the code of the first that does not read ("" all
/// do).
fn read_git_fields(o: &Object, r: &mut RemoteGitRequest) -> String {
    let fields: &[(&str, &str)] = match r.kind {
        GitKind::Commit => &[("worktree", "bad_worktree"), ("message", "bad_message")],
        GitKind::PullRequest => &[
            ("worktree", "bad_worktree"),
            ("title", "bad_title"),
            ("body", "bad_body"),
            ("base", "bad_base"),
        ],
        GitKind::Revert => &[
            ("worktree", "bad_worktree"),
            ("checkpoint", "bad_checkpoint"),
        ],
        GitKind::Push => &[("worktree", "bad_worktree")],
    };
    for (key, code) in fields {
        let (text, ok) = text_of(o, key);
        if !ok {
            return (*code).to_owned();
        }
        match *key {
            "worktree" => r.worktree = text,
            "message" => r.message = text,
            "title" => r.title = text,
            "body" => r.body = text,
            "base" => r.base = text,
            _ => r.checkpoint = text,
        }
    }
    if !r.worktree.is_empty() && r.worktree.starts_with('/') {
        r.worktree = clean_path(&r.worktree);
    }
    if r.kind == GitKind::Commit {
        let files = o.value("files");
        if !files.is_undefined() && !files.is_array() {
            return "bad_files".to_owned();
        }
        for f in files.items() {
            match f.as_str() {
                Some(s) => r.files.push(s.to_owned()),
                None => return "bad_files".to_owned(),
            }
        }
    }
    r.draft = r.kind == GitKind::PullRequest && o.value("draft").to_bool();
    String::new()
}

fn commit_problem(r: &RemoteGitRequest) -> String {
    if trimmed(&r.message).is_empty() || utf16_len(&r.message) > MAX_COMMIT_MESSAGE_CHARS {
        return "bad_message".to_owned();
    }
    if r.files.len() > MAX_REMOTE_CHANGES || !r.files.iter().all(|f| work_tree_path(f)) {
        return "bad_files".to_owned();
    }
    String::new()
}

fn pull_request_problem(r: &RemoteGitRequest) -> String {
    if trimmed(&r.title).is_empty() || utf16_len(&r.title) > MAX_PULL_REQUEST_TITLE_CHARS {
        return "bad_title".to_owned();
    }
    if utf16_len(&r.body) > MAX_PULL_REQUEST_BODY_CHARS {
        return "bad_body".to_owned();
    }
    if !r.base.is_empty() && !branch_like(&r.base) {
        return "bad_base".to_owned();
    }
    String::new()
}

/// What git did there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteGitResult {
    /// The computer's words of it.
    pub message: String,
    /// Commit: the new commit.
    pub commit: String,
    /// Commit, Push: the branch ("" a detached HEAD).
    pub branch: String,
    /// Push: where it went ("origin").
    pub remote: String,
    /// PullRequest: its address.
    pub url: String,
    /// PullRequest: its number (0 unknown).
    pub number: i32,
    /// Revert: files written back.
    pub restored: Vec<String>,
    /// Revert: files added since, deleted.
    pub removed: Vec<String>,
    /// Revert: left as they are (ignored now, submodules).
    pub kept: Vec<String>,
}

impl RemoteGitResult {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        for (key, value) in [
            ("message", &self.message),
            ("commit", &self.commit),
            ("branch", &self.branch),
            ("remote", &self.remote),
            ("url", &self.url),
        ] {
            if !value.is_empty() {
                o.insert(key, value.as_str());
            }
        }
        if self.number > 0 {
            o.insert("number", self.number);
        }
        for (key, value) in [
            ("restored", &self.restored),
            ("removed", &self.removed),
            ("kept", &self.kept),
        ] {
            if !value.is_empty() {
                o.insert(key, strings(value));
            }
        }
        o
    }

    pub fn from_json(o: &Object) -> RemoteGitResult {
        RemoteGitResult {
            message: left(&string(o, "message"), 2000).to_owned(),
            commit: left(&string(o, "commit"), 100).to_owned(),
            branch: left(&string(o, "branch"), 250).to_owned(),
            remote: left(&string(o, "remote"), 250).to_owned(),
            url: left(&string(o, "url"), 2000).to_owned(),
            number: o.value("number").to_int().max(0),
            restored: strings_of(o.value("restored"), MAX_REMOTE_CHANGES),
            removed: strings_of(o.value("removed"), MAX_REMOTE_CHANGES),
            kept: strings_of(o.value("kept"), MAX_REMOTE_CHANGES),
        }
    }
}

/// The number of a pull request's address (".../pull/17" → 17; 0 none).
pub fn pull_request_number(url: &str) -> i32 {
    let Some(at) = url.rfind("/pull/") else {
        return 0;
    };
    let mut rest = &url[at + 6..];
    if let Some(slash) = rest.find('/') {
        rest = &rest[..slash];
    }
    match string_to_i32(rest) {
        Some(n) if n > 0 => n,
        _ => 0,
    }
}

/// POST projects/<project>/<endpoint> with `request`. A request [`RemoteGitRequest::problem`]
/// refuses is not sent: `done` at once (as the C++'s) with [`RemoteErrorKind::Refused`] (status
/// 400, the code).
pub fn remote_git(
    http: &dyn Http,
    base: &Url,
    token: &str,
    project: &str,
    request: &RemoteGitRequest,
    done: Done<RemoteGitResult>,
) {
    let why = request.problem();
    if !why.is_empty() {
        done(
            RemoteGitResult::default(),
            RemoteError::new(
                RemoteErrorKind::Refused,
                400,
                &why,
                &format!("The request cannot be sent: {why}"),
            ),
        );
        return;
    }
    let body = request.to_json();
    let endpoint = format!(
        "projects/{}/{}",
        query_value(project),
        RemoteGitRequest::endpoint(request.kind)
    );
    let mut r = remote_request("POST", base, &endpoint, token, Some(&body));
    // (Hooks run there; a push and gh go over the network.)
    let network = matches!(request.kind, GitKind::Push | GitKind::PullRequest);
    r.timeout_ms += if network { 180_000 } else { 60_000 };
    http.send(
        r,
        Box::new(move |result| {
            let mut o = Object::new();
            let e = remote_error_of(&result, Some(&mut o));
            let mut out = if e.failed() {
                RemoteGitResult::default()
            } else {
                RemoteGitResult::from_json(&o)
            };
            if out.number == 0 {
                out.number = pull_request_number(&out.url);
            }
            done(out, e);
        }),
    );
}
