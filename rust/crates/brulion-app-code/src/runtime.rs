//! What the objects of this crate drive instead of Qt's event loop: processes through the host's
//! [`Spawner`] ([`Runner`]), work off the main thread ([`Background`]) and the list models'
//! change events ([`ModelEvent`]).
//!
//! The crate's state is single-threaded (`Rc`/`RefCell`); a host callback that may run on another
//! thread ([`brulion_host::ProcessCallback`] is `Send`) only drops the result into an inbox, and
//! the host calls [`Runner::poll`] on its main thread to run what waits for it — in the order the
//! processes ended, never inside `spawn`.

use brulion_host::{Clock, Command, Exit, Output, ProcessId, Spawner};
use brulion_tr::tr;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// What one run of a program gave (`gitcli::RunResult`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RunResult {
    pub exit_code: i32,
    pub out: Vec<u8>,
    /// Standard error as text (its first 256 KiB).
    pub err: String,
    /// Why it did not run to its end ("" when it did): did not start, timed out, crashed, stopped.
    pub failure: String,
    /// Its standard output was longer than [`RunSpec::max_output`] and was cut there.
    pub output_cut: bool,
    /// The program never started (not installed, not executable).
    pub failed_to_start: bool,
    /// It was killed for running past [`RunSpec::timeout_ms`].
    pub timed_out: bool,
}

impl RunResult {
    pub fn ok(&self) -> bool {
        self.failure.is_empty() && self.exit_code == 0
    }

    /// For the user: the failure, else the last lines of standard error ("fatal: " / "error: "
    /// taken off), else of standard output, else the exit code.
    pub fn message(&self) -> String {
        if !self.failure.is_empty() {
            return self.failure.clone();
        }
        let e = last_lines(&self.err);
        if !e.is_empty() {
            return e;
        }
        let head = &self.out[..self.out.len().min(64 * 1024)];
        let o = last_lines(&brulion_qt::from_utf8(head));
        if !o.is_empty() {
            return o;
        }
        tr!(
            "GitMessages",
            "The command ended with code %1",
            self.exit_code
        )
    }
}

/// The lines worth showing of a program's output: those git starts with "fatal:" / "error:"
/// (the prefix taken off), else the last few.
fn last_lines(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut errors: Vec<&str> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("fatal: ") {
            errors.push(rest);
        } else if let Some(rest) = line.strip_prefix("error: ") {
            errors.push(rest);
        }
        lines.push(line);
    }
    let pick = if errors.is_empty() { &lines } else { &errors };
    pick[pick.len().saturating_sub(4)..].join("\n")
}

/// A program's output as lines, empty ones left out: '\n'-separated, a '\r' before it dropped.
pub fn output_lines(out: &[u8]) -> Vec<String> {
    brulion_qt::from_utf8(out)
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// How a run is limited and named.
#[derive(Clone, Debug, Default)]
pub struct RunSpec {
    /// Killed after this many milliseconds (0: never).
    pub timeout_ms: u64,
    /// Standard output kept at most (0: no limit).
    pub max_output: usize,
    /// A name for the run: [`Runner::stop`] ends it ("" none).
    pub tag: String,
    /// The program's name for the messages ("git", "gh", "rg"; "" the command's program).
    pub name: String,
}

const MAX_ERROR_BYTES: usize = 256 * 1024;

struct Pending {
    process: ProcessId,
    deadline: Option<u64>,
    max_output: usize,
    tag: String,
    name: String,
    timeout_ms: u64,
    timed_out: bool,
    stopped: bool,
    done: Box<dyn FnOnce(RunResult)>,
}

/// Runs programs through the host and hands each result to the callback given with it, on the
/// host's main thread, from [`Runner::poll`].
pub struct Runner {
    spawner: Rc<dyn Spawner>,
    clock: Rc<dyn Clock>,
    inbox: Arc<Mutex<Vec<(u64, Output)>>>,
    pending: RefCell<HashMap<u64, Pending>>,
    deferred: RefCell<Vec<Box<dyn FnOnce()>>>,
    next: Cell<u64>,
}

impl std::fmt::Debug for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runner")
            .field("running", &self.pending.borrow().len())
            .finish()
    }
}

impl Runner {
    pub fn new(spawner: Rc<dyn Spawner>, clock: Rc<dyn Clock>) -> Rc<Runner> {
        Rc::new(Runner {
            spawner,
            clock,
            inbox: Arc::new(Mutex::new(Vec::new())),
            pending: RefCell::new(HashMap::new()),
            deferred: RefCell::new(Vec::new()),
            next: Cell::new(1),
        })
    }

    /// Runs `f` from a later [`Runner::poll`], never from inside the call that asks (an early
    /// failure the client reports as it would a process's end).
    pub fn defer(&self, f: impl FnOnce() + 'static) {
        self.deferred.borrow_mut().push(Box::new(f));
    }

    /// Starts `command`; `done` gets its result from a later [`Runner::poll`] (never before `run`
    /// returns). A failure to start comes the same way.
    pub fn run(&self, command: Command, spec: &RunSpec, done: impl FnOnce(RunResult) + 'static) {
        let token = self.next.get();
        self.next.set(token + 1);
        let program = command.program.clone();
        let inbox = Arc::clone(&self.inbox);
        let process = self.spawner.spawn(
            command,
            Box::new(move |output| {
                inbox
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push((token, output));
            }),
        );
        let deadline = (spec.timeout_ms > 0).then(|| self.clock.monotonic_ms() + spec.timeout_ms);
        self.pending.borrow_mut().insert(
            token,
            Pending {
                process,
                deadline,
                max_output: spec.max_output,
                tag: spec.tag.clone(),
                name: if spec.name.is_empty() {
                    program
                } else {
                    spec.name.clone()
                },
                timeout_ms: spec.timeout_ms,
                timed_out: false,
                stopped: false,
                done: Box::new(done),
            },
        );
    }

    /// Runs the callbacks of the processes that have ended; how many.
    pub fn poll(&self) -> usize {
        let mut count = 0;
        loop {
            let deferred: Vec<Box<dyn FnOnce()>> = std::mem::take(&mut *self.deferred.borrow_mut());
            let ended: Vec<(u64, Output)> =
                std::mem::take(&mut *self.inbox.lock().unwrap_or_else(|e| e.into_inner()));
            if ended.is_empty() && deferred.is_empty() {
                return count;
            }
            for f in deferred {
                f();
                count += 1;
            }
            for (token, output) in ended {
                let pending = self.pending.borrow_mut().remove(&token);
                if let Some(p) = pending {
                    let result = result_of(output, &p);
                    (p.done)(result);
                    count += 1;
                }
            }
        }
    }

    /// Kills what has run past its time limit (the host calls it now and then).
    pub fn tick(&self) {
        let now = self.clock.monotonic_ms();
        let mut late: Vec<ProcessId> = Vec::new();
        for p in self.pending.borrow_mut().values_mut() {
            if !p.timed_out && p.deadline.is_some_and(|d| now >= d) {
                p.timed_out = true;
                late.push(p.process);
            }
        }
        for id in late {
            self.spawner.kill(id);
        }
    }

    /// Stops the runs named `tag`: each ends as failed, "Stopped". False when none ran.
    pub fn stop(&self, tag: &str) -> bool {
        if tag.is_empty() {
            return false;
        }
        let mut victims: Vec<ProcessId> = Vec::new();
        for p in self.pending.borrow_mut().values_mut() {
            if p.tag == tag && !p.stopped {
                p.stopped = true;
                victims.push(p.process);
            }
        }
        let any = !victims.is_empty();
        for id in victims {
            self.spawner.kill(id);
        }
        any
    }

    /// Runs going on (started, their callbacks not yet called).
    pub fn running(&self) -> usize {
        self.pending.borrow().len()
    }

    /// The host's clock used by this runner (also used for relative timestamps in `CodeGit`).
    pub fn clock(&self) -> &Rc<dyn Clock> {
        &self.clock
    }
}

fn result_of(output: Output, p: &Pending) -> RunResult {
    let mut result = RunResult {
        exit_code: -1,
        ..RunResult::default()
    };
    let mut out = output.stdout;
    if p.max_output > 0 && out.len() > p.max_output {
        out.truncate(p.max_output);
        result.output_cut = true;
        result.failure = tr!("GitMessages", "The output was too long");
    }
    result.out = out;
    let mut err = output.stderr;
    err.truncate(MAX_ERROR_BYTES);
    result.err = brulion_qt::from_utf8(&err);
    match output.exit {
        Exit::Code(code) => result.exit_code = code,
        Exit::Crashed => {
            result.timed_out = p.timed_out && !p.stopped;
            if result.failure.is_empty() {
                result.failure = if p.stopped {
                    tr!("GitMessages", "Stopped")
                } else if p.timed_out {
                    tr!(
                        "GitMessages",
                        "%1 did not finish within %2 s",
                        p.name,
                        p.timeout_ms / 1000
                    )
                } else {
                    tr!("GitMessages", "%1 stopped unexpectedly", p.name)
                };
            }
        }
        Exit::FailedToStart(message) => {
            result.failed_to_start = true;
            result.failure = match p.name.as_str() {
                "gh" => tr!(
                    "GitMessages",
                    "The GitHub CLI (gh) could not be started: %1",
                    message
                ),
                "git" => tr!("GitMessages", "git could not be started: %1", message),
                _ => message,
            };
        }
    }
    result
}

/// What the host runs off the main thread (its pool; on the web, from the event loop): `work`
/// there, then `done` with its result on the main thread, later — never before `run` returns.
pub trait Background {
    fn run(
        &self,
        work: Box<dyn FnOnce() -> Box<dyn Any + Send> + Send>,
        done: Box<dyn FnOnce(Box<dyn Any + Send>)>,
    );
}

/// `work` off the main thread, then `done` with what it returned.
pub fn on_background<T: Send + 'static>(
    background: &dyn Background,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(T) + 'static,
) {
    background.run(
        Box::new(move || Box::new(work()) as Box<dyn Any + Send>),
        Box::new(move |result| {
            if let Ok(value) = result.downcast::<T>() {
                done(*value);
            }
        }),
    );
}

/// A change a list model reports (`QAbstractItemModel`'s signals).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelEvent {
    /// `modelReset`.
    Reset,
    /// `rowsInserted(first, last)`.
    Inserted { first: usize, last: usize },
    /// `dataChanged(first, last, roles)` (role names).
    Changed {
        first: usize,
        last: usize,
        roles: Vec<&'static str>,
    },
}

/// The variables that would make git work on another repository, index or work tree than the
/// folder's (inherited from a hook, a terminal inside a repository …).
const REPOSITORY_VARIABLES: [&str; 12] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

/// How a git or gh run differs from the defaults (`gitcli::RunOptions`).
#[derive(Clone, Debug, Default)]
pub struct GitOptions {
    /// GIT_OPTIONAL_LOCKS=0 and no fsmonitor hook: a command that only reads.
    pub read_only: bool,
    /// The fsmonitor hook off without the rest of `read_only`.
    pub no_hooks: bool,
    /// Written to standard input, which is closed after it.
    pub input: Vec<u8>,
    /// More environment (GIT_INDEX_FILE …), after the defaults.
    pub env: Vec<(String, String)>,
    /// 0: the client's local limit.
    pub timeout_ms: u64,
    /// Standard output kept at most (0: 256 MiB).
    pub max_output: usize,
    /// A name for the run: stop(tag) ends it.
    pub tag: String,
}

/// The program, its arguments and its environment of a git run: `git -C <folder> --no-pager -c
/// color.ui=false …`, the environment without the variables that would point git elsewhere, git
/// never waiting for a password (`GIT_TERMINAL_PROMPT=0`), its English messages (`LC_ALL=C`).
pub fn git_command(program: &str, folder: &str, arguments: &[String], o: &GitOptions) -> Command {
    let mut args: Vec<String> = vec![
        "-C".to_string(),
        folder.to_string(),
        "--no-pager".to_string(),
        "-c".to_string(),
        "color.ui=false".to_string(),
    ];
    if o.read_only || o.no_hooks {
        args.push("-c".to_string());
        args.push("core.fsmonitor=false".to_string());
    }
    args.extend(arguments.iter().cloned());
    let mut command = Command::new(program);
    command.args = args;
    command.working_dir = folder.to_string();
    for name in REPOSITORY_VARIABLES {
        command.env.push((name.to_string(), None));
    }
    command.env.push(("LANGUAGE".to_string(), None));
    let set = |command: &mut Command, k: &str, v: &str| {
        command.env.push((k.to_string(), Some(v.to_string())));
    };
    set(&mut command, "LC_ALL", "C");
    set(&mut command, "GIT_TERMINAL_PROMPT", "0");
    set(&mut command, "GIT_PAGER", "cat");
    set(&mut command, "PAGER", "cat");
    if o.read_only {
        set(&mut command, "GIT_OPTIONAL_LOCKS", "0");
    }
    for (k, v) in &o.env {
        set(&mut command, k, v);
    }
    command.stdin = o.input.clone();
    command
}

/// `gh <arguments>` in `folder`, with its prompts, spinner, colours and update notice off.
pub fn gh_command(program: &str, folder: &str, arguments: &[String], o: &GitOptions) -> Command {
    let mut command = Command::new(program);
    command.args = arguments.to_vec();
    command.working_dir = folder.to_string();
    for name in REPOSITORY_VARIABLES {
        command.env.push((name.to_string(), None));
    }
    command.env.push(("LANGUAGE".to_string(), None));
    for (k, v) in [
        ("LC_ALL", "C"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_PAGER", "cat"),
        ("PAGER", "cat"),
        ("GH_PROMPT_DISABLED", "1"),
        ("GH_NO_UPDATE_NOTIFIER", "1"),
        ("GH_SPINNER_DISABLED", "1"),
        ("GH_PAGER", "cat"),
        ("NO_COLOR", "1"),
        ("CLICOLOR", "0"),
    ] {
        command.env.push((k.to_string(), Some(v.to_string())));
    }
    if o.read_only {
        command
            .env
            .push(("GIT_OPTIONAL_LOCKS".to_string(), Some("0".to_string())));
    }
    for (k, v) in &o.env {
        command.env.push((k.clone(), Some(v.clone())));
    }
    command.stdin = o.input.clone();
    command
}
