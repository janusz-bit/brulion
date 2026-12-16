//! App Lock's wrong-PIN wait against a wall clock set *forward*: within a running shell the wait
//! is measured on the monotonic clock too, so jumping the system clock ahead by the current wait
//! before each guess (real time standing still) never lets a guess through — for `lock.unlock`
//! and for the current-PIN check of `lock.configure` (changing or removing the PIN). A restart
//! keeps the stored wall-clock wait, and a clock set back still restarts it.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use brulion_app_shell::{
    AppShell, LockLockResult, LockStatus, LockUnlockResult, PlatformKind, ShellConfig, UiLanguage,
};
use brulion_host::Clock;
use brulion_vault::MemFs;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const MINUTE: i64 = 60 * 1000;

/// A clock whose wall time and monotonic time are moved separately.
#[derive(Debug)]
struct SplitClock {
    wall: AtomicI64,
    mono: AtomicI64,
}

impl SplitClock {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            wall: AtomicI64::new(1_796_724_000_000),
            mono: AtomicI64::new(5_000),
        })
    }
    /// Real time passes: both clocks move.
    fn advance(&self, ms: i64) {
        self.wall.fetch_add(ms, Ordering::SeqCst);
        self.mono.fetch_add(ms, Ordering::SeqCst);
    }
    /// Somebody sets the system clock: only the wall clock moves (either way).
    fn set_wall_by(&self, ms: i64) {
        self.wall.fetch_add(ms, Ordering::SeqCst);
    }
    fn wall(&self) -> i64 {
        self.wall.load(Ordering::SeqCst)
    }
}

impl Clock for SplitClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        jiff::civil::date(2026, 12, 16).at(10, 0, 0, 0)
    }
    fn now_utc_ms(&self) -> i64 {
        self.wall()
    }
    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.mono.load(Ordering::SeqCst)).unwrap_or(0)
    }
}

fn rpc<T: DeserializeOwned>(shell: &mut AppShell, method: &str, params: Value) -> T {
    let val = shell
        .handle_rpc(method, params)
        .unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
    serde_json::from_value(val).unwrap_or_else(|e| panic!("decoding {method}: {e}"))
}

fn shell(fs: &MemFs, clock: &Arc<SplitClock>) -> AppShell {
    AppShell::new(
        Arc::new(fs.clone()),
        Arc::<SplitClock>::clone(clock),
        ShellConfig {
            platform: PlatformKind::Linux,
            language: UiLanguage::En,
            vault_path: Some("/vault".to_string()),
            ..ShellConfig::default()
        },
    )
}

fn vault() -> MemFs {
    let fs = MemFs::new();
    fs.mkdir_p("/vault");
    fs.write_file("/vault/Start.md", "- Zażółć gęślą jaźń\n".as_bytes(), None);
    fs
}

#[test]
fn applock_clock_set_forward_never_skips_the_wrong_pin_wait() {
    let fs = vault();
    let clock = SplitClock::new();
    let mut shell = shell(&fs, &clock);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    let _: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    for _ in 0..5 {
        let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "0000" }));
        assert!(!res.unlocked);
    }

    // The wall clock jumps ahead by the wait (and by a day): still waiting, even the right PIN.
    for jump in [30_000, 24 * 60 * MINUTE] {
        clock.set_wall_by(jump);
        let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
        assert!(status.locked);
        assert_eq!(status.retry_after_ms, 30_000, "jump {jump}");
        let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
        assert!(!res.unlocked, "jump {jump}");
        assert_eq!(res.retry_after_ms, 30_000);
        assert_eq!(res.failed_attempts, 5);
    }
    // Brute force: the clock set forward by the longest wait before every guess.
    for guess in 0..50 {
        clock.set_wall_by(15 * MINUTE);
        let pin = format!("{:04}", 1000 + guess);
        let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": pin }));
        assert!(!res.unlocked);
        assert_eq!(res.failed_attempts, 5, "guess {guess} was checked");
    }

    // Real time passes.
    clock.advance(29_999);
    let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(!res.unlocked);
    assert_eq!(res.retry_after_ms, 1);
    clock.advance(1);
    let ok: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(ok.unlocked);
    assert_eq!(ok.failed_attempts, 0);
}

#[test]
fn applock_pin_change_with_clock_set_forward_stays_throttled() {
    let fs = vault();
    let clock = SplitClock::new();
    let mut shell = shell(&fs, &clock);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    for wrong in ["0000", "", "żółć", "48290", "4829 "] {
        let err = shell
            .handle_rpc(
                "lock.configure",
                json!({ "currentPassphrase": wrong, "newPassphrase": "1111" }),
            )
            .expect_err("wrong current PIN");
        assert_eq!(err.code, "invalid_passphrase", "{wrong:?}");
    }
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert_eq!(status.failed_attempts, 5);

    for jump in [30_000, 15 * MINUTE, 365 * 24 * 60 * MINUTE] {
        clock.set_wall_by(jump);
        for params in [
            json!({ "currentPassphrase": "4829", "newPassphrase": "1111" }),
            json!({ "currentPassphrase": "4829", "removePin": true }),
        ] {
            let err = shell
                .handle_rpc("lock.configure", params)
                .expect_err("rate limited after the clock went forward");
            assert_eq!(err.code, "rate_limited", "jump {jump}");
        }
    }

    // A restart forgets the in-process real-time anchor: the stored wall-clock wait (long over
    // on the jumped clock) decides alone.
    drop(shell);
    let mut shell = self::shell(&fs, &clock);
    let status: LockStatus = rpc(&mut shell, "lock.status", json!({}));
    assert!(status.locked, "a PIN locks on start");
    assert_eq!(status.failed_attempts, 5);
    assert_eq!(status.retry_after_ms, 0);
    let ok: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(ok.unlocked);
    let changed: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "currentPassphrase": "4829", "newPassphrase": "1111" }),
    );
    assert!(changed.pin_configured);
    assert_eq!(changed.failed_attempts, 0);
}

#[test]
fn applock_clock_set_forward_then_back_waits_on_both_clocks() {
    let fs = vault();
    let clock = SplitClock::new();
    let mut shell = shell(&fs, &clock);
    let _: LockStatus = rpc(
        &mut shell,
        "lock.configure",
        json!({ "newPassphrase": "4829" }),
    );
    let _: LockLockResult = rpc(&mut shell, "lock.lock", json!({}));
    for _ in 0..5 {
        let _: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "0000" }));
    }
    // Five wrong: 30 s. Real time 20 s, the wall clock set back a minute: the wall wait starts
    // again (30 s from the rollback) although only 10 s of the real one are left.
    clock.advance(20_000);
    clock.set_wall_by(-MINUTE);
    let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(!res.unlocked);
    assert_eq!(res.failed_attempts, 5);
    assert_eq!(res.retry_after_ms, 30_000);
    // Then forward a day: the wall wait is over, the real one has 10 s left.
    clock.set_wall_by(24 * 60 * MINUTE);
    let res: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(!res.unlocked);
    assert_eq!(res.retry_after_ms, 10_000);
    clock.advance(10_000);
    let ok: LockUnlockResult = rpc(&mut shell, "lock.unlock", json!({ "passphrase": "4829" }));
    assert!(ok.unlocked);
}
