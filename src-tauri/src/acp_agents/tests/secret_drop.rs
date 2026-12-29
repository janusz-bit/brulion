use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use brulion_secretdrop::{SecretFs, sweep as sweep_secret_drops};
use tauri::Manager;

use crate::acp_agents::commands::{secret_drop_create, secret_drop_list_or_discard};
use crate::acp_agents::dto::SecretDropInfoDto;
use crate::acp_agents::runtime::AcpAgentsRuntime;
use crate::acp_agents::secret_drop::{DropClock, OsSecretFs, SecretDropManager};

#[test]
fn secret_drop_writes_owner_only_file_and_expires_and_discards() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("drops");
    let mut mgr = SecretDropManager::new(&base.to_string_lossy());

    let secret_val = "ghp_super_secret_token_9876543210";
    let created = mgr
        .create_at(
            "session-alpha",
            "GitHub Token",
            secret_val,
            Some(60),
            DropClock {
                mono_ms: 1_000,
                wall_ms: 1_765_000_000_000,
            },
        )
        .expect("secret drop created");

    assert_eq!(created.owner, "session-alpha");
    assert_eq!(created.label, "GitHub Token");
    assert_eq!(created.expires_at_ms, 1_765_000_060_000);
    assert!(!created.masked_preview.contains("super_secret"));
    assert!(!created.masked_preview.contains("9876543210"));
    let dto_debug = format!("{created:?}");
    assert!(!dto_debug.contains(secret_val));

    let path = PathBuf::from(&created.file_path);
    assert!(path.exists(), "secret file must exist on disk");
    assert_eq!(fs::read_to_string(&path).unwrap(), secret_val);

    #[cfg(unix)]
    {
        let file_mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600, "secret file must be owner-only (0600)");
        let run_dir_mode = fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(run_dir_mode, 0o700, "run dir must be owner-only (0700)");
    }

    // Advance past the 60s lifetime: tick sweeps and deletes the file from disk.
    let after_expiry = mgr.list_at(None, 61_500);
    assert_eq!(after_expiry.discarded_count, 1);
    assert!(after_expiry.drops.is_empty());
    assert!(!path.exists(), "expired secret file must be deleted");

    // Create another drop and verify explicit owner discard removes it immediately.
    let second = mgr
        .create_at(
            "session-beta",
            "API Key",
            "sk-live-another-secret-value",
            Some(900),
            DropClock {
                mono_ms: 70_000,
                wall_ms: 1_765_000_070_000,
            },
        )
        .expect("second secret drop created");
    let second_path = PathBuf::from(&second.file_path);
    assert!(second_path.exists());

    let discarded = mgr.discard_owner_at("session-beta", 71_000);
    assert_eq!(discarded.discarded_count, 1);
    assert!(discarded.drops.is_empty());
    assert!(
        !second_path.exists(),
        "discarded secret file must be deleted from disk"
    );
}

/// Waits (at most `limit`) until `path` is gone from the disk, asking nothing of the app.
fn wait_until_gone(path: &Path, limit: Duration) -> bool {
    let started = Instant::now();
    while path.exists() {
        if started.elapsed() >= limit {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    true
}

fn app_with_secret_drops(base: &Path) -> tauri::App<tauri::test::MockRuntime> {
    let app = tauri::test::mock_app();
    app.manage(AcpAgentsRuntime::with_paths(
        None,
        Some(base.to_path_buf()),
        None,
    ));
    app
}

fn drop_secret(
    app: &tauri::App<tauri::test::MockRuntime>,
    owner: &str,
    value: &str,
    lifetime_seconds: u64,
) -> Result<SecretDropInfoDto, String> {
    tauri::async_runtime::block_on(secret_drop_create(
        app.handle().clone(),
        owner.to_owned(),
        "Hasło do źródła — żółw".to_owned(),
        value.to_owned(),
        Some(lifetime_seconds),
    ))
}

#[test]
fn secret_drop_sweeper_purges_an_expired_file_without_any_list_or_create() {
    // Values of this test alone: while a secret lives the process's log redaction masks it,
    // in the lines of the tests running beside this one too.
    let short_value = "Zażółć gęślą jaźń — sekret krótki";
    let long_value = "Pchnąć w tę łódź jeża — sekret długi";
    let dir = tempfile::tempdir().unwrap();
    let app = app_with_secret_drops(&dir.path().join("drops"));

    // The long-lived one comes first: the sweeper already waits for its far deadline when
    // the short one arrives, and has to be told of the nearer one.
    let long =
        drop_secret(&app, "sesja-długa", long_value, 600).expect("long-lived secret drop created");
    let long_path = PathBuf::from(&long.file_path);
    let short =
        drop_secret(&app, "sesja-krótka", short_value, 1).expect("short-lived secret drop created");
    let short_path = PathBuf::from(&short.file_path);
    assert_eq!(fs::read_to_string(&short_path).unwrap(), short_value);

    assert!(
        wait_until_gone(&short_path, Duration::from_secs(10)),
        "the expired secret must leave the disk with nobody listing or creating drops"
    );
    assert_eq!(
        fs::read_to_string(&long_path).unwrap(),
        long_value,
        "a secret whose time is not up stays"
    );

    // A sweeper that ran out of work serves the next secret too.
    tauri::async_runtime::block_on(secret_drop_list_or_discard(
        app.handle().clone(),
        "discardAll".to_owned(),
        None,
    ))
    .expect("discarded");
    assert!(!long_path.exists());
    let again =
        drop_secret(&app, "sesja-krótka", short_value, 1).expect("a later secret drop created");
    assert!(
        wait_until_gone(Path::new(&again.file_path), Duration::from_secs(10)),
        "a secret created after the sweeper went idle must be purged as well"
    );
}

/// What a run of an earlier version left: a `run-*` folder holding a secret.
fn leave_run_folder(base: &Path, name: &str, secret: &str) -> PathBuf {
    let folder = base.join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("secret-0123456789abcdef01234567"), secret).unwrap();
    folder
}

fn lock_of(folder: &Path) -> PathBuf {
    let mut name = folder.file_name().unwrap().to_os_string();
    name.push(".lock");
    folder.with_file_name(name)
}

#[test]
fn secret_drop_start_removes_what_a_crashed_run_left_on_every_platform() {
    let secret = "Zażółć gęślą jaźń — zostawione po awarii";
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("drops");

    // An earlier version's lock: its PID as text, no system lock (the PID is this
    // process's own, as when a dead run's PID was given to a new process).
    let legacy = leave_run_folder(&base, "run-1111111111111111", secret);
    fs::write(lock_of(&legacy), std::process::id().to_string()).unwrap();
    // A lock whose holder is gone without unlocking (a crash closes its handles).
    let crashed = leave_run_folder(&base, "run-2222222222222222", secret);
    {
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock_of(&crashed).to_string_lossy()));
    }
    assert!(lock_of(&crashed).exists());
    // A lock file holding no PID at all.
    let garbled = leave_run_folder(&base, "run-3333333333333333", secret);
    fs::write(lock_of(&garbled), "żółw").unwrap();
    // A lock whose folder is already gone.
    let orphan_lock = base.join("run-4444444444444444.lock");
    fs::write(&orphan_lock, "1").unwrap();

    let app = app_with_secret_drops(&base);

    for folder in [&legacy, &crashed, &garbled] {
        assert!(!folder.exists(), "{} must be swept", folder.display());
        assert!(!lock_of(folder).exists(), "its lock must be removed too");
    }
    assert!(
        !orphan_lock.exists(),
        "a free lock with no folder is removed"
    );
    assert_eq!(
        fs::read_dir(&base).unwrap().count(),
        0,
        "nothing of the crashed runs is left"
    );
    drop(app);
}

#[test]
fn secret_drop_sweep_keeps_a_lock_held_in_this_process_until_it_is_let_go() {
    let secret = "Zażółć gęślą jaźń — żywy przebieg";
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("drops");
    let base_str = base.to_string_lossy().into_owned();

    // A live run of this process (its own handle): kept by a second start's sweep.
    let mut live = SecretDropManager::new(&base_str);
    let created = live
        .create_at(
            "sesja-żywa",
            "Żeton",
            secret,
            Some(600),
            DropClock {
                mono_ms: 0,
                wall_ms: 1_765_000_000_000,
            },
        )
        .expect("secret drop created");
    let live_file = PathBuf::from(&created.file_path);
    let live_folder = live_file.parent().unwrap().to_path_buf();
    // Another handle of this process holding a lock.
    let held = leave_run_folder(&base, "run-5555555555555555", secret);
    let mut holder = OsSecretFs::default();
    assert!(holder.try_lock(&lock_of(&held).to_string_lossy()));

    assert_eq!(sweep_secret_drops(&mut OsSecretFs::default(), &base_str), 0);
    let again = SecretDropManager::new(&base_str);
    assert_eq!(fs::read_to_string(&live_file).unwrap(), secret);
    assert!(lock_of(&live_folder).exists());
    assert!(held.exists() && lock_of(&held).exists());
    // The holder itself cannot take its lock twice.
    assert!(!holder.try_lock(&lock_of(&held).to_string_lossy()));

    // Let go without unlocking (as a crash does): the next sweep removes it.
    drop(holder);
    assert_eq!(sweep_secret_drops(&mut OsSecretFs::default(), &base_str), 1);
    assert!(!held.exists() && !lock_of(&held).exists());
    assert_eq!(fs::read_to_string(&live_file).unwrap(), secret);

    drop(again);
    drop(live);
    assert!(!live_folder.exists() && !lock_of(&live_folder).exists());
}

#[cfg(unix)]
#[test]
fn secret_drop_lock_is_owner_only_and_never_one_removed_from_its_path_or_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let lock = dir.path().join("run-7777777777777777.lock");
    let lock_str = lock.to_string_lossy().into_owned();
    let mut holder = OsSecretFs::default();
    assert!(holder.try_lock(&lock_str));
    assert_eq!(
        fs::metadata(&lock).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::read_to_string(&lock).unwrap(),
        std::process::id().to_string()
    );

    // A handle opened before the holder removed its file (it does so while holding it) locks
    // a file no longer at the path once the holder lets go: it is no lock of that path.
    let early = OsSecretFs::open_lock_file(&lock_str).unwrap();
    holder.unlock(&lock_str);
    assert!(!lock.exists());
    early.try_lock().expect("the removed file is free");
    assert!(!OsSecretFs::is_still_at(&early, &lock_str));
    fs::write(&lock, "żółw").unwrap();
    assert!(!OsSecretFs::is_still_at(&early, &lock_str));
    drop(early);

    // A link in a lock's place is never taken (nor is what it points at created).
    let target = dir.path().join("cel-łącza");
    let link = dir.path().join("run-8888888888888888.lock");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(!OsSecretFs::default().try_lock(&link.to_string_lossy()));
    assert!(!target.exists());
}

#[cfg(unix)]
#[test]
fn secret_drop_unlock_releases_flock_despite_inherited_fd() {
    let dir = tempfile::tempdir().unwrap();

    // `OsSecretFs::unlock` must call `File::unlock()` explicitly after unlinking so a
    // duplicate fd referencing the same open file description (as held transiently by a
    // `fork()`ed child before `execve()` closes `FD_CLOEXEC`) cannot keep `flock` held.
    let lock = dir.path().join("run-zamek-aaaa1111bbbb2222.lock");
    let lock_str = lock.to_string_lossy().into_owned();
    let mut holder = OsSecretFs::default();
    assert!(holder.try_lock(&lock_str));
    let early = OsSecretFs::open_lock_file(&lock_str).unwrap();
    let inherited_unlock_fd = holder.locks.get(&lock_str).unwrap().try_clone().unwrap();

    holder.unlock(&lock_str);
    assert!(
        !lock.exists(),
        "Unix unlock must remove the lock file while still holding the lock"
    );
    early
        .try_lock()
        .expect("explicit File::unlock must release flock even while an inherited fd is open");
    assert!(!OsSecretFs::is_still_at(&early, &lock_str));
    drop(early);
    drop(inherited_unlock_fd);
}

#[cfg(unix)]
#[test]
fn secret_drop_drop_releases_flock_despite_inherited_fd() {
    let secret = "Zażółć gęślą jaźń — zamek";
    let dir = tempfile::tempdir().unwrap();

    // Dropping `OsSecretFs` without calling `unlock` must also call `File::unlock()` on
    // held lock handles (while leaving the lock file on disk for `sweep_secret_drops`).
    let base = dir.path().join("drops-zamek");
    let base_str = base.to_string_lossy().into_owned();
    let held = leave_run_folder(&base, "run-cccc3333dddd4444", secret);
    let held_lock = lock_of(&held);
    let held_lock_str = held_lock.to_string_lossy().into_owned();
    let mut holder = OsSecretFs::default();
    assert!(holder.try_lock(&held_lock_str));
    let inherited_drop_fd = holder
        .locks
        .get(&held_lock_str)
        .unwrap()
        .try_clone()
        .unwrap();

    drop(holder);
    assert!(
        held_lock.exists(),
        "dropping OsSecretFs without unlock must leave the lock file on disk for sweep"
    );
    assert_eq!(
        sweep_secret_drops(&mut OsSecretFs::default(), &base_str),
        1,
        "sweep must reclaim the dropped lock even while an inherited fd is open"
    );
    assert!(!held.exists() && !held_lock.exists());
    drop(inherited_drop_fd);
}

#[cfg(unix)]
#[test]
fn secret_drop_unlock_and_drop_sweep_are_race_free_under_concurrent_subprocesses() {
    let secret = "Zażółć gęślą jaźń — zamek równoległy";
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("drops-concurrent");
    let base_str = base.to_string_lossy().into_owned();
    let stop = Arc::new(AtomicBool::new(false));
    let spawned = Arc::new(AtomicU64::new(0));

    let spawners: Vec<_> = (0..2)
        .map(|_| {
            let stop = Arc::clone(&stop);
            let spawned = Arc::clone(&spawned);
            thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let status = Command::new("sh")
                        .args(["-c", ":"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .expect("spawn sh");
                    assert!(status.success());
                    spawned.fetch_add(1, Ordering::Relaxed);
                }
            })
        })
        .collect();

    // Wait briefly for the sibling threads to begin spawning so `fork()`/`exec()` overlaps
    // our lock/unlock/drop cycles.
    let wait_start = Instant::now();
    while spawned.load(Ordering::Relaxed) == 0 && wait_start.elapsed() < Duration::from_secs(2) {
        thread::yield_now();
    }

    for i in 0..64u64 {
        let lock = dir.path().join(format!("run-unlock-{i:016x}.lock"));
        let lock_str = lock.to_string_lossy().into_owned();
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock_str));
        let early = OsSecretFs::open_lock_file(&lock_str).unwrap();
        holder.unlock(&lock_str);
        assert!(!lock.exists());
        early.try_lock().unwrap_or_else(|e| {
            panic!("unlock leaked flock under concurrent fork/exec (iter {i}): {e}")
        });
        assert!(!OsSecretFs::is_still_at(&early, &lock_str));
        drop(early);

        let held = leave_run_folder(&base, &format!("run-drop-{i:016x}"), secret);
        let mut holder = OsSecretFs::default();
        assert!(holder.try_lock(&lock_of(&held).to_string_lossy()));
        drop(holder);
        assert_eq!(
            sweep_secret_drops(&mut OsSecretFs::default(), &base_str),
            1,
            "drop+sweep raced with concurrent fork/exec (iter {i})"
        );
        assert!(!held.exists() && !lock_of(&held).exists());
    }

    stop.store(true, Ordering::Relaxed);
    for handle in spawners {
        handle.join().expect("spawner thread finished cleanly");
    }
}

const LOCK_HOLDER_ENV: &str = "BRULION_TEST_SECRET_DROP_LOCK";
const LOCK_HELD_LINE: &str = "secret-drop-lock-held";

/// Run by [`secret_drop_sweep_keeps_a_lock_a_live_child_process_holds_until_it_is_killed`]
/// as a child process: takes the lock it is given and waits to be killed.
#[test]
#[ignore = "a helper the cross-process sweep test starts as a child process"]
fn secret_drop_lock_holder_child() {
    let Some(lock) = env::var_os(LOCK_HOLDER_ENV) else {
        return;
    };
    let mut holder = OsSecretFs::default();
    assert!(holder.try_lock(&lock.to_string_lossy()));
    println!("{LOCK_HELD_LINE}");
    io::stdout().flush().unwrap();
    let _ = io::stdin().read_to_end(&mut Vec::new());
}

#[test]
fn secret_drop_sweep_keeps_a_lock_a_live_child_process_holds_until_it_is_killed() {
    let secret = "Zażółć gęślą jaźń — proces potomny";
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("drops");
    let base_str = base.to_string_lossy().into_owned();
    let folder = leave_run_folder(&base, "run-6666666666666666", secret);

    let mut child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "acp_agents::tests::secret_drop::secret_drop_lock_holder_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LOCK_HOLDER_ENV, lock_of(&folder))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start the lock holder");
    let stdout = BufReader::new(child.stdout.take().unwrap());
    let held = stdout
        .lines()
        .map_while(Result::ok)
        // (libtest writes the test's name before its output, on the same line)
        .any(|line| line.contains(LOCK_HELD_LINE));
    if !held {
        let _ = child.kill();
        let _ = child.wait();
        panic!("the child process never took the lock");
    }

    // The child lives (its PID is not this one's): its folder stays.
    let kept = sweep_secret_drops(&mut OsSecretFs::default(), &base_str);
    let kept_by_start = SecretDropManager::new(&base_str);
    let still_there = folder.exists() && lock_of(&folder).exists();

    // Killed (no clean-up of its own): the system lets go of its lock.
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(kept, 0);
    assert!(still_there, "a live process's folder must be kept");
    assert_eq!(
        fs::read_to_string(folder.join("secret-0123456789abcdef01234567")).unwrap(),
        secret
    );
    assert_eq!(sweep_secret_drops(&mut OsSecretFs::default(), &base_str), 1);
    assert!(!folder.exists() && !lock_of(&folder).exists());
    drop(kept_by_start);
}
