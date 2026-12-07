//! Real-disk and real-`git` test harness for `GitClient` (`tests/gitcli_repo.rs`) and `CodeGit`
//! (`tests/codegit.rs`): an isolated temporary `HOME` and global git config (no process-global env
//! mutation, so no `unsafe`), a `CodeFs` over `std::fs` with `copy_with_mtime` and an isolated
//! trash folder, and a `FakeSpawner` that runs real `std::process::Command`s with an optional
//! Rust interceptor for `gh` or scripted failures.

#![allow(dead_code)]

use brulion_app_code::codegit::{CodeGit, CodeGitEvent};
use brulion_app_code::gitclient::GitClient;
use brulion_app_code::host::{CodeFs, ZipListing};
use brulion_app_code::runtime::Runner;
use brulion_codefiles::{DirEntry, FileStat, ViewerFs};
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Command, Exit, Output};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

pub fn has_git() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        std::process::Command::new("git")
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

pub fn path_to_slash(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    if let Some(stripped) = s.strip_prefix("//?/") {
        stripped.to_string()
    } else {
        s
    }
}

pub fn write_file(path: &str, content: &[u8]) {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent).expect("create parent folders");
    }
    std::fs::write(path, content).expect("write test file");
}

pub fn read_file(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|_| b"<missing>".to_vec())
}

pub fn path_exists(path: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

pub fn canonical_string(path: &str) -> String {
    std::fs::canonicalize(path).map_or_else(|_| brulion_qt::clean_path(path), |p| path_to_slash(&p))
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

pub fn slot<T: 'static>() -> (Rc<RefCell<Option<T>>>, impl FnOnce(T) + 'static) {
    let cell = Rc::new(RefCell::new(None));
    let put = Rc::clone(&cell);
    (cell, move |v| *put.borrow_mut() = Some(v))
}

pub fn output_ok(stdout: &[u8]) -> Output {
    Output {
        exit: Exit::Code(0),
        stdout: stdout.to_vec(),
        stderr: Vec::new(),
    }
}

pub fn output_err(code: i32, stderr: &str) -> Output {
    Output {
        exit: Exit::Code(code),
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

pub struct TempDir {
    path: String,
}

impl TempDir {
    pub fn new(prefix: &str) -> Self {
        let base = std::env::temp_dir().join("brulion-app-code-git-tests");
        let _ = std::fs::create_dir_all(&base);
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let dir = base.join(format!("{prefix}-{pid}-{id}"));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let canon = std::fs::canonicalize(&dir).unwrap_or(dir);
        Self {
            path: path_to_slash(&canon),
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn file_path(&self, rel: &str) -> String {
        format!("{}/{rel}", self.path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub struct RealFs {
    home: String,
    trash_dir: String,
    temp_root: String,
    trashed: Mutex<Vec<String>>,
    seq: AtomicU64,
}

impl std::fmt::Debug for RealFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RealFs").field("home", &self.home).finish()
    }
}

impl RealFs {
    pub fn new(home: &str, trash_dir: &str, temp_root: &str) -> Self {
        let _ = std::fs::create_dir_all(trash_dir);
        let _ = std::fs::create_dir_all(temp_root);
        Self {
            home: home.to_string(),
            trash_dir: trash_dir.to_string(),
            temp_root: temp_root.to_string(),
            trashed: Mutex::new(Vec::new()),
            seq: AtomicU64::new(0),
        }
    }

    pub fn trashed(&self) -> Vec<String> {
        self.trashed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl ViewerFs for RealFs {
    fn stat(&self, path: &str) -> FileStat {
        match std::fs::metadata(path) {
            Ok(m) if m.is_file() => FileStat::File {
                size: m.len() as i64,
            },
            Ok(m) if m.is_dir() => FileStat::Folder,
            _ => FileStat::Missing,
        }
    }

    fn read_start(&self, path: &str, max: i64) -> Option<Vec<u8>> {
        let file = std::fs::File::open(path).ok()?;
        let mut buf = Vec::new();
        file.take(max.max(0) as u64).read_to_end(&mut buf).ok()?;
        Some(buf)
    }
}

impl CodeFs for RealFs {
    fn list_dir(&self, absolute: &str) -> Vec<DirEntry> {
        let Ok(read) = std::fs::read_dir(absolute) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_symlink = entry.file_type().is_ok_and(|t| t.is_symlink());
            let is_dir = std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir());
            out.push(DirEntry {
                name,
                is_dir,
                is_symlink,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn modified_ms(&self, absolute: &str) -> Option<i64> {
        let m = std::fs::symlink_metadata(absolute).ok()?.modified().ok()?;
        match m.duration_since(UNIX_EPOCH) {
            Ok(d) => Some(d.as_millis() as i64),
            Err(e) => Some(-(e.duration().as_millis() as i64)),
        }
    }

    fn read_small(&self, absolute: &str, max_size: i64) -> Option<Vec<u8>> {
        let meta = std::fs::metadata(absolute).ok()?;
        if !meta.is_file() || meta.len() as i64 > max_size {
            return None;
        }
        std::fs::read(absolute).ok()
    }

    fn read_all(&self, absolute: &str) -> Option<Vec<u8>> {
        std::fs::read(absolute).ok()
    }

    fn write_atomic(&self, absolute: &str, bytes: &[u8]) -> Result<(), String> {
        if let Some(parent) = Path::new(absolute).parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(absolute, bytes).map_err(|e| e.to_string())
    }

    fn zip_listing(&self, _absolute: &str, _max_entries: usize) -> Option<ZipListing> {
        None
    }

    fn is_symlink(&self, absolute: &str) -> bool {
        std::fs::symlink_metadata(absolute).is_ok_and(|m| m.file_type().is_symlink())
    }

    fn read_symlink(&self, absolute: &str) -> Option<String> {
        std::fs::read_link(absolute).ok().map(|p| path_to_slash(&p))
    }

    fn canonical_path(&self, absolute: &str) -> String {
        canonical_string(absolute)
    }

    fn home_dir(&self) -> String {
        self.home.clone()
    }

    fn make_temp_dir(&self, prefix: &str) -> Result<String, String> {
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let path = format!("{}/{prefix}{n}", self.temp_root);
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn copy_with_mtime(&self, from: &str, to: &str) -> bool {
        let Ok(meta) = std::fs::metadata(from) else {
            return false;
        };
        let Ok(mtime) = meta.modified() else {
            return false;
        };
        if let Some(parent) = Path::new(to).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let Ok(mut src) = std::fs::File::open(from) else {
            return false;
        };
        let Ok(mut dst) = std::fs::File::create(to) else {
            return false;
        };
        if std::io::copy(&mut src, &mut dst).is_err() {
            return false;
        }
        let _ = dst.flush();
        dst.set_modified(mtime).is_ok()
    }

    fn remove_file(&self, absolute: &str) -> bool {
        std::fs::remove_file(absolute).is_ok()
    }

    fn move_to_trash(&self, absolute: &str) -> bool {
        let _ = std::fs::create_dir_all(&self.trash_dir);
        let name = Path::new(absolute)
            .file_name()
            .map_or_else(|| "file".to_string(), |n| n.to_string_lossy().into_owned());
        let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let dest = format!("{}/{n}-{name}", self.trash_dir);
        let moved = std::fs::rename(absolute, &dest).is_ok()
            || (std::fs::copy(absolute, &dest).is_ok() && std::fs::remove_file(absolute).is_ok());
        if moved {
            self.trashed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(absolute.to_string());
        }
        moved
    }

    fn create_dir_all(&self, absolute: &str) -> bool {
        !absolute.is_empty() && std::fs::create_dir_all(absolute).is_ok()
    }

    fn remove_empty_dir(&self, absolute: &str) -> bool {
        std::fs::remove_dir(absolute).is_ok()
    }

    fn remove_dir_all(&self, absolute: &str) -> bool {
        std::fs::remove_dir_all(absolute).is_ok()
    }
}

pub type Interceptor = Box<dyn FnMut(&Command) -> Option<Output> + Send>;

pub fn run_real_command(cmd: &Command, env_overrides: &[(String, String)]) -> Output {
    let mut process = std::process::Command::new(&cmd.program);
    process.args(&cmd.args);
    if !cmd.working_dir.is_empty() {
        process.current_dir(&cmd.working_dir);
    }
    for (k, v) in env_overrides {
        process.env(k, v);
    }
    for (k, v) in &cmd.env {
        match v {
            Some(val) => {
                process.env(k, val);
            }
            None => {
                process.env_remove(k);
            }
        }
    }
    process.stdin(std::process::Stdio::piped());
    process.stdout(std::process::Stdio::piped());
    process.stderr(std::process::Stdio::piped());
    let mut child = match process.spawn() {
        Ok(c) => c,
        Err(e) => {
            return Output {
                exit: Exit::FailedToStart(e.to_string()),
                stdout: Vec::new(),
                stderr: Vec::new(),
            };
        }
    };
    {
        let stdin = child.stdin.take();
        if !cmd.stdin.is_empty()
            && let Some(mut s) = stdin
        {
            let _ = s.write_all(&cmd.stdin);
        }
    }
    match child.wait_with_output() {
        Ok(out) => {
            let exit = match out.status.code() {
                Some(code) => Exit::Code(code),
                None => Exit::Crashed,
            };
            Output {
                exit,
                stdout: out.stdout,
                stderr: out.stderr,
            }
        }
        Err(e) => Output {
            exit: Exit::FailedToStart(e.to_string()),
            stdout: Vec::new(),
            stderr: Vec::new(),
        },
    }
}

pub struct TestEnv {
    pub home: TempDir,
    pub fs: Arc<RealFs>,
    pub clock: Rc<FixedClock>,
    pub spawner: Rc<FakeSpawner>,
    pub runner: Rc<Runner>,
    pub git_env: Vec<(String, String)>,
    interceptor: Arc<Mutex<Option<Interceptor>>>,
    gh_log: Arc<Mutex<Vec<Command>>>,
}

impl Default for TestEnv {
    fn default() -> Self {
        Self::new()
    }
}

impl TestEnv {
    pub fn new() -> Self {
        let home = TempDir::new("home");
        let gitconfig = home.file_path("gitconfig");
        write_file(
            &gitconfig,
            b"[init]\n\tdefaultBranch = main\n[advice]\n\tdetachedHead = false\n",
        );
        let xdg = home.file_path("xdg");
        let trash = home.file_path("trash");
        let temp_root = home.file_path("tmp");
        let _ = std::fs::create_dir_all(&xdg);
        let temp_raw = path_to_slash(&std::env::temp_dir());
        let temp_canon = canonical_string(&temp_raw);
        let sep = if cfg!(windows) { ';' } else { ':' };
        let ceiling = if temp_raw == temp_canon {
            temp_raw
        } else {
            format!("{temp_raw}{sep}{temp_canon}")
        };
        let git_env = vec![
            ("GIT_CONFIG_GLOBAL".to_string(), gitconfig),
            ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
            ("HOME".to_string(), home.path().to_string()),
            ("XDG_CONFIG_HOME".to_string(), xdg),
            ("GIT_CEILING_DIRECTORIES".to_string(), ceiling),
        ];
        let fs = Arc::new(RealFs::new(home.path(), &trash, &temp_root));
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1_800_000_000_000, |d| d.as_millis() as i64);
        let clock = Rc::new(FixedClock::new(
            jiff::civil::date(2026, 12, 7).at(12, 0, 0, 0),
            now_ms,
        ));
        let interceptor: Arc<Mutex<Option<Interceptor>>> = Arc::new(Mutex::new(None));
        let gh_log: Arc<Mutex<Vec<Command>>> = Arc::new(Mutex::new(Vec::new()));
        let env_for_spawner = git_env.clone();
        let hook = Arc::clone(&interceptor);
        let log = Arc::clone(&gh_log);
        let spawner = Rc::new(FakeSpawner::new(move |cmd| {
            if cmd.program == "gh" || cmd.program.ends_with("/fake-gh") {
                log.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(cmd.clone());
            }
            if let Some(ref mut f) = *hook.lock().unwrap_or_else(|e| e.into_inner())
                && let Some(out) = f(cmd)
            {
                return out;
            }
            run_real_command(cmd, &env_for_spawner)
        }));
        let runner = Runner::new(spawner.clone(), clock.clone());
        Self {
            home,
            fs,
            clock,
            spawner,
            runner,
            git_env,
            interceptor,
            gh_log,
        }
    }

    pub fn code_fs(&self) -> Arc<dyn CodeFs> {
        self.fs.clone()
    }

    pub fn client(&self) -> GitClient {
        GitClient::new(self.runner.clone(), self.code_fs(), "git", "")
    }

    pub fn client_with_gh(&self, gh: &str) -> GitClient {
        GitClient::new(self.runner.clone(), self.code_fs(), "git", gh)
    }

    pub fn code_git(&self) -> CodeGit {
        CodeGit::new(self.runner.clone(), self.code_fs(), "git", "")
    }

    pub fn code_git_with_gh(&self, gh: &str) -> CodeGit {
        CodeGit::new(self.runner.clone(), self.code_fs(), "git", gh)
    }

    pub fn set_interceptor(&self, f: impl FnMut(&Command) -> Option<Output> + Send + 'static) {
        *self.interceptor.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f));
    }

    pub fn clear_interceptor(&self) {
        *self.interceptor.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn gh_commands(&self) -> Vec<Command> {
        self.gh_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn clear_gh_log(&self) {
        self.gh_log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn settle(&self) {
        for _ in 0..500 {
            let n = self.spawner.run_pending() + self.runner.poll();
            if n == 0 {
                return;
            }
        }
        panic!("TestEnv::settle did not converge");
    }

    pub fn await_call<T: 'static>(&self, start: impl FnOnce(Box<dyn FnOnce(T)>)) -> T {
        let (cell, put) = slot::<T>();
        start(Box::new(put));
        self.settle();
        cell.borrow_mut().take().expect("callback was not invoked")
    }

    pub fn git_in_status(&self, folder: &str, args: &[&str]) -> (i32, Vec<u8>, Vec<u8>) {
        let mut cmd = Command::new("git");
        cmd.working_dir = folder.to_string();
        cmd.args.push("-C".to_string());
        cmd.args.push(folder.to_string());
        cmd.args.extend(args.iter().map(|s| (*s).to_string()));
        cmd.env.push(("LC_ALL".to_string(), Some("C".to_string())));
        let out = run_real_command(&cmd, &self.git_env);
        let code = match out.exit {
            Exit::Code(c) => c,
            _ => -1,
        };
        (code, out.stdout, out.stderr)
    }

    pub fn git_in(&self, folder: &str, args: &[&str]) -> Vec<u8> {
        let (code, stdout, stderr) = self.git_in_status(folder, args);
        assert_eq!(
            code,
            0,
            "git {args:?} in {folder} failed ({code}): {}",
            String::from_utf8_lossy(&stderr)
        );
        stdout
    }
}

pub struct Repo<'a> {
    env: &'a TestEnv,
    pub dir: TempDir,
}

impl<'a> Repo<'a> {
    pub fn new(env: &'a TestEnv) -> Self {
        let repo = Self {
            env,
            dir: TempDir::new("repo"),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "Testowy Użytkownik"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo
    }

    pub fn plain(env: &'a TestEnv) -> Self {
        Self {
            env,
            dir: TempDir::new("plain"),
        }
    }

    pub fn root(&self) -> &str {
        self.dir.path()
    }

    pub fn path(&self, rel: &str) -> String {
        self.dir.file_path(rel)
    }

    pub fn write(&self, rel: &str, content: &[u8]) {
        write_file(&self.path(rel), content);
    }

    pub fn read(&self, rel: &str) -> Vec<u8> {
        read_file(&self.path(rel))
    }

    pub fn exists(&self, rel: &str) -> bool {
        path_exists(&self.path(rel))
    }

    pub fn remove(&self, rel: &str) {
        let _ = std::fs::remove_file(self.path(rel));
    }

    pub fn git(&self, args: &[&str]) -> Vec<u8> {
        self.env.git_in(self.root(), args)
    }

    pub fn git_status(&self, args: &[&str]) -> (i32, Vec<u8>, Vec<u8>) {
        self.env.git_in_status(self.root(), args)
    }

    pub fn text(&self, args: &[&str]) -> String {
        String::from_utf8_lossy(&self.git(args)).trim().to_string()
    }

    pub fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    pub fn index_bytes(&self) -> Vec<u8> {
        std::fs::read(self.path(".git/index")).unwrap_or_else(|_| b"<no index>".to_vec())
    }

    /// Creates a branch `inna` and `main` that both modify `wspólny.txt` (same line) and
    /// conflict on `usunięty.txt` (modified on `main`, deleted on `inna`).
    pub fn make_conflict(&self) {
        self.write("wspólny.txt", b"jeden\ndwa\ntrzy\n");
        self.write("usunięty.txt", b"stary\n");
        self.commit_all("baza");
        self.git(&["switch", "-q", "-c", "inna"]);
        self.write("wspólny.txt", b"jeden\nDWA z innej\ntrzy\n");
        self.git(&["rm", "-q", "usunięty.txt"]);
        self.commit_all("inna zmiana");
        self.git(&["switch", "-q", "main"]);
        self.write("wspólny.txt", b"jeden\nDWA z main\ntrzy\n");
        self.write("usunięty.txt", b"zmieniony\n");
        self.commit_all("main zmiana");
    }
}

pub fn last_action(events: &[CodeGitEvent], action_name: &str) -> Option<(bool, String, String)> {
    events.iter().rev().find_map(|e| match e {
        CodeGitEvent::ActionFinished {
            action,
            ok,
            message,
            url,
        } if action == action_name => Some((*ok, message.clone(), url.clone())),
        _ => None,
    })
}
