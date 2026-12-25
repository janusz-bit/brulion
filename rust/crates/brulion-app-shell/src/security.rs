//! Real cryptographic App Lock (`brulion-applock` + `brulion-crypto`) and Meld Encrypt
//! encrypted notes (`.mdenc` full-note & `%%🔐...🔐%%` inline fragments via `brulion-encryption`).
//!
//! Security invariants:
//! * Plaintext PINs, passphrases, and note passwords are NEVER written to disk, logged, or printed
//!   in `Debug` output.
//! * App Lock stores ONLY a salted PBKDF2-HMAC-SHA512 hash (`pbkdf2-sha512$210000$...`), policy
//!   flags, and wall-clock backoff counters inside `<device state>/applock.json` via
//!   `VaultFs` (working identically on desktop, Android, and browser WASM).
//! * Unlocked `.mdenc` note keys/plaintexts and revealed inline fragments live strictly in wiped
//!   session memory (`Keyring`, `SecureBytes`, `Plaintext`) and are cleared automatically on
//!   `lock.lock`, vault switch/close, `encryption.lockNote`, or when they were not used for the
//!   time set ([`SecurityState::expire_secrets`]).

use std::collections::HashMap;
use std::fmt;

use brulion_applock::{Attempts, LockState, Method, Policy, hash_pin, is_valid_pin, verify_pin};
use brulion_crypto::{
    DEFAULT_SECRET_ITERATIONS, SecureBytes, hash_secret, parse_secret_hash, verify_secret,
};
use brulion_encryption::{Failure, Keyring, NoteKey, Plaintext, fragments, meld};
use brulion_markdown::{
    EncryptedSpan, EncryptedVersion, find_encrypted_fragments, is_encrypted_note_path,
};
use brulion_notebook::OpenSecrets;
use brulion_util::paths;
use brulion_vault::VaultFs;
use serde::{Deserialize, Serialize};

use crate::protocol::{
    InlineEncryptedSpanDto, LockActivityEvent, LockConfigureParams, LockStatus, LockUnlockResult,
    RpcError, UiLanguage,
};
use crate::store_file::{
    StoreFile, StoreProblem, UnreadStore, read_store, understand_store, write_store,
};
use crate::utf16::byte_to_utf16_offset;

const APPLOCK_SCHEMA_VERSION: u32 = 1;
const APPLOCK_FILE: StoreFile = StoreFile {
    rel: "applock.json",
    limit: 64 * 1024,
};
const MIN_LOCK_SECRET_CHARS: usize = 4;
const MAX_LOCK_SECRET_CHARS: usize = 256;
const MAX_IDLE_TIMEOUT_MINUTES: u32 = 24 * 60;
const KEYRING_CANDIDATE_LIMIT: usize = 2;
/// How many rounds of key derivation one look of the clean-up at the encrypted notes may take: about
/// a second, as the window waits. (A note says itself how many it needs, up to 2,000,000, and may
/// come by a sync; one of Brulion's has 220,000.) Notes that were not tried count as locked.
const CLEANUP_ROUNDS: u32 = 1_800_000;
/// How long encrypted notes stay open without being used, until the settings say otherwise, and
/// with "Every time", which remembers no password but cannot lock a note while it is read.
const DEFAULT_SECRETS_TIMEOUT_MS: i64 = 5 * 60_000;
/// How long after the time was over a note still takes a save of what was typed into it before.
const SAVE_AFTER_LOCK_MS: i64 = 10_000;
/// The keyring's own timeout: none. [`SecurityState::expire_secrets`] alone decides.
const KEYRING_KEEPS: i64 = i64::MAX / 4;

/// Persisted App Lock state inside `<device state>/applock.json`.
/// Holds ONLY the salted PBKDF2-SHA512 hash, policy flags, optional user hint, and failure
/// counters — NEVER any plaintext PIN or passphrase.
///
/// `enabled` and `pin_hash` have no default: every file Brulion writes has both, and one without
/// them is a damaged one, not a notebook without a PIN.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedAppLock {
    #[serde(default = "default_schema_version")]
    version: u32,
    enabled: bool,
    pin_hash: String,
    #[serde(default)]
    idle_timeout_minutes: u32,
    #[serde(default)]
    lock_on_background: bool,
    /// Every PIN set in Brulion locks the start, so a value that is not understood does too.
    #[serde(default = "locks_on_start")]
    lock_on_start: bool,
    #[serde(default)]
    hint: String,
    #[serde(default)]
    failed_attempts: i32,
    #[serde(default)]
    last_failure_ms: i64,
}

const fn default_schema_version() -> u32 {
    APPLOCK_SCHEMA_VERSION
}

const fn locks_on_start() -> bool {
    true
}

/// Session-only unlocked `.mdenc` note key and hint (wiped automatically on drop).
pub struct UnlockedNoteEntry {
    pub key: NoteKey,
    pub hint: String,
    /// The bytes of the note's file (encrypted) as they were last read: what the next save may
    /// write over.
    pub read: Vec<u8>,
}

impl fmt::Debug for UnlockedNoteEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("UnlockedNoteEntry")
            .field("hint", &self.hint)
            .field("iterations", &self.key.iterations)
            .finish()
    }
}

/// A moment on both clocks. A computer that slept is told by the wall clock (Linux and macOS stop
/// the monotonic one), a wall clock set back by the monotonic one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Moment {
    pub mono: i64,
    pub wall: i64,
}

impl Moment {
    /// The time since `earlier`: the longer of what the two clocks say.
    fn since(self, earlier: Self) -> i64 {
        let mono = self.mono.saturating_sub(earlier.mono);
        mono.max(self.wall.saturating_sub(earlier.wall)).max(0)
    }

    fn ago(self, ms: i64) -> Self {
        Self {
            mono: self.mono.saturating_sub(ms.max(0)),
            wall: self.wall.saturating_sub(ms.max(0)),
        }
    }
}

/// A note whose time was over at `since`. Nobody reads it any more; what was typed into it before is
/// still saved ([`SAVE_AFTER_LOCK_MS`]).
struct ClosingNote {
    entry: UnlockedNoteEntry,
    since: Moment,
}

/// What [`SecurityState::expire_secrets`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Expired {
    Nothing,
    /// The time was over: every encrypted note and passage is locked.
    Locked,
    /// The time to save into these locked notes is over: nothing of them is left.
    Closed(Vec<String>),
}

/// Complete session security state owned by [`crate::AppShell`].
pub struct SecurityState {
    lock_state: LockState,
    pin_hash: Option<String>,
    loaded_from_vault: bool,
    /// The app lock's file is there, could not be read, and no PIN is known without it.
    file_unread: bool,
    hint: Option<String>,
    idle_timeout_minutes: u32,
    background_lock_minutes: i32,
    lock_on_background: bool,
    lock_on_start: bool,
    keyring: Keyring,
    unlocked_notes: HashMap<String, UnlockedNoteEntry>,
    decrypted_fragments: HashMap<(String, String), Plaintext>,
    /// Keys the clean-up found to notes that are not open, by path.
    cleanup_keys: HashMap<String, NoteKey>,
    /// Passages the clean-up read in notes that are not open, by path and payload.
    cleanup_passages: HashMap<(String, String), Plaintext>,
    /// How many of the remembered passwords were tried on an encrypted text and did not open it, by
    /// the hash of its path and itself.
    cleanup_refused: HashMap<u64, usize>,
    /// `None`: never by themselves.
    secrets_timeout_ms: Option<i64>,
    /// When encrypted notes were last used: opened, written, or typed and moved in.
    secrets_used: Moment,
    /// By path; a note opened again is not in it any more.
    closing: HashMap<String, ClosingNote>,
    /// The time was over since the last lock of everything: the windows keep, hidden, what could
    /// not be saved into the notes, until such a lock tells them to drop it.
    kept_in_windows: bool,
    /// The app's lock or another notebook took the keys since the last lock by hand: a window may
    /// keep the draft of a quick capture, hidden, which only a lock by hand drops.
    captures_hidden: bool,
}

impl fmt::Debug for SecurityState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecurityState")
            .field("locked", &self.lock_state.locked())
            .field("pin_configured", &self.pin_hash.is_some())
            .field("idle_timeout_minutes", &self.idle_timeout_minutes)
            .field("lock_on_background", &self.lock_on_background)
            .field("keyring_count", &self.keyring.len())
            .field("unlocked_notes", &self.unlocked_notes.len())
            .finish()
    }
}

impl SecurityState {
    /// Initialize security state from host-supplied `ShellConfig` defaults (hashing any
    /// initial passphrase immediately so plaintext never resides in state).
    pub fn new(
        mono_now: i64,
        lock_enabled: bool,
        initial_passphrase: Option<&str>,
        auto_lock_minutes: u32,
    ) -> Self {
        let pin_hash = initial_passphrase
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(hash_lock_secret);
        let idle_timeout_minutes = auto_lock_minutes.min(MAX_IDLE_TIMEOUT_MINUTES);
        let has_pin = pin_hash.is_some();

        let mut lock_state = LockState::new();
        lock_state.set_policy(Policy {
            enabled: has_pin || lock_enabled,
            method: Method::Pin,
            lock_on_start: false,
            background_minutes: 0,
            idle_minutes: if has_pin {
                i32::try_from(idle_timeout_minutes).unwrap_or(0)
            } else {
                0
            },
        });
        lock_state.started(mono_now);

        Self {
            lock_state,
            pin_hash,
            loaded_from_vault: false,
            file_unread: false,
            hint: None,
            idle_timeout_minutes,
            background_lock_minutes: 0,
            lock_on_background: false,
            lock_on_start: false,
            keyring: Keyring::new(KEYRING_KEEPS),
            unlocked_notes: HashMap::new(),
            decrypted_fragments: HashMap::new(),
            cleanup_keys: HashMap::new(),
            cleanup_passages: HashMap::new(),
            cleanup_refused: HashMap::new(),
            secrets_timeout_ms: Some(DEFAULT_SECRETS_TIMEOUT_MS),
            secrets_used: Moment::default(),
            closing: HashMap::new(),
            kept_in_windows: false,
            captures_hidden: false,
        }
    }

    /// True when App Lock is currently engaged and vault data RPCs must be gated.
    pub fn is_locked(&self) -> bool {
        self.lock_state.locked()
    }

    /// Replace or clear the in-memory lock secret (hashed immediately; never stored in plaintext).
    pub fn set_in_memory_passphrase(&mut self, passphrase: Option<&str>, mono_now: i64) {
        self.pin_hash = passphrase
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(hash_lock_secret);
        let has_pin = self.pin_hash.is_some();
        self.apply_policy(has_pin);
        if has_pin {
            self.lock_state.activity(mono_now);
        } else {
            self.lock_state.disable();
        }
    }

    /// Load persisted `<state_dir>/applock.json` when opening a vault (`state_dir`: the vault's
    /// device state folder, `Vault::device_state_path`).
    ///
    /// When `same_vault_refresh` is `true` (e.g. external filesystem watcher refresh of the
    /// already-open vault), active session keys and unlocked state are preserved.
    ///
    /// A file that is there and cannot be read opens the notebook without a PIN — locked with it,
    /// nothing would ever open it again —, which [`Self::lock_status`] says until there is a new
    /// PIN or the file can be read. A refresh keeps the PIN it has.
    pub fn on_vault_mounted(
        &mut self,
        fs: &dyn VaultFs,
        state_dir: &str,
        mono_now: i64,
        same_vault_refresh: bool,
    ) {
        if !same_vault_refresh {
            self.clear_session_secrets();
        }

        let loaded = load_applock_file(fs, state_dir);
        let unread = loaded.is_err();
        let Ok(Some(persisted)) = loaded else {
            if !same_vault_refresh && self.loaded_from_vault {
                self.pin_hash = None;
                self.loaded_from_vault = false;
                self.hint = None;
                self.lock_on_background = false;
                self.lock_on_start = false;
                self.lock_state.disable();
            }
            self.file_unread = unread && self.pin_hash.is_none();
            return;
        };
        self.file_unread = false;

        let valid_hash = (!persisted.pin_hash.is_empty()).then_some(persisted.pin_hash);
        let has_pin = valid_hash.is_some();
        let enabled = has_pin && persisted.enabled;

        self.pin_hash = valid_hash;
        self.loaded_from_vault = true;
        self.idle_timeout_minutes = persisted.idle_timeout_minutes.min(MAX_IDLE_TIMEOUT_MINUTES);
        self.lock_on_background = persisted.lock_on_background;
        self.lock_on_start = persisted.lock_on_start;
        self.hint = (!persisted.hint.trim().is_empty()).then(|| persisted.hint.trim().to_string());

        let was_locked = self.lock_state.locked();
        self.apply_policy(enabled);
        self.lock_state.restore_attempts(Attempts {
            failures: persisted.failed_attempts.max(0),
            last_failure: persisted.last_failure_ms,
        });

        if same_vault_refresh {
            if was_locked && enabled {
                self.lock_state.lock_now();
            }
        } else {
            self.lock_state.started(mono_now);
        }
    }

    /// Clear all in-memory note keys and plaintexts when the vault closes.
    pub fn on_vault_closed(&mut self) {
        self.clear_session_secrets();
        self.file_unread = false;
        if self.loaded_from_vault {
            self.pin_hash = None;
            self.loaded_from_vault = false;
            self.hint = None;
            self.lock_on_background = false;
            self.lock_on_start = false;
            self.lock_state.disable();
        }
    }

    /// The app lock's file may hold a PIN that nobody was asked for: told in
    /// [`Self::lock_status`], and only a new PIN is written over it.
    fn pin_unread(&self) -> bool {
        self.file_unread && self.pin_hash.is_none()
    }

    /// Build the current [`LockStatus`] DTO.
    pub fn lock_status(
        &self,
        now: Moment,
        encrypted_vault: bool,
        language: UiLanguage,
    ) -> LockStatus {
        // (No `observe_wall_clock` here: the anchor moves only where it is stored at once — the
        // PIN checks; a clock set back shows the full wait until then.)
        let pin_configured = self.pin_hash.is_some();
        let locked = self.lock_state.locked();
        let retry_after_ms = self.retry_after_ms(now.wall, now.mono);
        let failed_attempts = self.lock_state.attempts().failures;
        LockStatus {
            enabled: pin_configured || self.lock_state.policy().enabled || locked,
            locked,
            encrypted_vault,
            auto_lock_minutes: self.idle_timeout_minutes,
            configured: pin_configured,
            pin_configured,
            idle_timeout_minutes: self.idle_timeout_minutes,
            lock_on_background: self.lock_on_background,
            retry_after_ms,
            failed_attempts,
            hint: self.hint.clone(),
            keyring_count: self.keyring.len(),
            encrypted_notes_open: self.holds_secrets(),
            encrypted_notes_check_in_ms: self.secrets_due_in(now),
            file_problem: self.pin_unread().then(|| unread_applock_message(language)),
        }
    }

    /// Immediately lock the app and wipe every unlocked encrypted note / keyring entry from memory.
    pub fn lock_now(&mut self) -> bool {
        self.clear_session_secrets();
        if !self.lock_state.policy().enabled {
            self.lock_state.set_policy(Policy {
                enabled: true,
                method: Method::Pin,
                lock_on_start: self.lock_on_start,
                background_minutes: 0,
                idle_minutes: if self.pin_hash.is_some() {
                    i32::try_from(self.idle_timeout_minutes).unwrap_or(0)
                } else {
                    0
                },
            });
        }
        self.lock_state.lock_now();
        self.lock_state.locked()
    }

    /// Verify `passphrase` against the stored PBKDF2-SHA512 hash with `brulion-applock` backoff.
    pub fn unlock(
        &mut self,
        passphrase: &str,
        wall_now: i64,
        mono_now: i64,
        language: UiLanguage,
        persist_ctx: Option<(&dyn VaultFs, &str)>,
    ) -> LockUnlockResult {
        let Some(stored_hash) = self.pin_hash.clone() else {
            // No PIN configured yet: manual lock unlocks cleanly without a hardcoded backdoor.
            self.lock_state.unlocked(mono_now);
            self.lock_state.disable();
            return LockUnlockResult {
                unlocked: true,
                error: None,
                retry_after_ms: 0,
                failed_attempts: 0,
                message: None,
            };
        };

        self.observe_wall_clock(wall_now, mono_now, language, persist_ctx);
        if !self.lock_state.attempt_allowed(wall_now, mono_now) {
            let wait_ms = self.retry_after_ms(wall_now, mono_now);
            let msg = retry_wait_message(wait_ms, language);
            return LockUnlockResult {
                unlocked: false,
                error: Some(msg.clone()),
                retry_after_ms: wait_ms,
                failed_attempts: self.lock_state.attempts().failures,
                message: Some(msg),
            };
        }

        if verify_lock_secret(&stored_hash, passphrase) {
            self.lock_state.unlocked(mono_now);
            if let Some((fs, state_dir)) = persist_ctx {
                let _ = self.persist(fs, state_dir, language);
            }
            LockUnlockResult {
                unlocked: true,
                error: None,
                retry_after_ms: 0,
                failed_attempts: 0,
                message: None,
            }
        } else {
            self.lock_state.failed_attempt(wall_now, mono_now);
            if let Some((fs, state_dir)) = persist_ctx {
                let _ = self.persist(fs, state_dir, language);
            }
            let wait_ms = self.retry_after_ms(wall_now, mono_now);
            let failed_attempts = self.lock_state.attempts().failures;
            let msg = if wait_ms > 0 {
                retry_wait_message(wait_ms, language)
            } else {
                wrong_passphrase_message(language)
            };
            LockUnlockResult {
                unlocked: false,
                error: Some(msg.clone()),
                retry_after_ms: wait_ms,
                failed_attempts,
                message: Some(msg),
            }
        }
    }

    /// Unlocks the App Lock state after OS biometric / screen-lock authentication (`BiometricPrompt`)
    /// succeeded. Respects brute-force cooldown and requires `biometric_allowed == true` (only
    /// granted when `settings.biometric_unlock` is enabled on a platform with native biometric
    /// hardware verification). Unauthorized calls count as failed attempts to prevent silent probing.
    pub fn unlock_biometric(
        &mut self,
        biometric_allowed: bool,
        wall_now: i64,
        mono_now: i64,
        language: UiLanguage,
        persist_ctx: Option<(&dyn VaultFs, &str)>,
    ) -> LockUnlockResult {
        self.observe_wall_clock(wall_now, mono_now, language, persist_ctx);
        if !self.lock_state.attempt_allowed(wall_now, mono_now) {
            let wait_ms = self.retry_after_ms(wall_now, mono_now);
            let msg = retry_wait_message(wait_ms, language);
            return LockUnlockResult {
                unlocked: false,
                error: Some(msg.clone()),
                retry_after_ms: wait_ms,
                failed_attempts: self.lock_state.attempts().failures,
                message: Some(msg),
            };
        }
        if !biometric_allowed {
            self.lock_state.failed_attempt(wall_now, mono_now);
            if let Some((fs, state_dir)) = persist_ctx {
                let _ = self.persist(fs, state_dir, language);
            }
            let wait_ms = self.retry_after_ms(wall_now, mono_now);
            let failed_attempts = self.lock_state.attempts().failures;
            let msg = if wait_ms > 0 {
                retry_wait_message(wait_ms, language)
            } else {
                wrong_passphrase_message(language)
            };
            return LockUnlockResult {
                unlocked: false,
                error: Some(msg.clone()),
                retry_after_ms: wait_ms,
                failed_attempts,
                message: Some(msg),
            };
        }
        self.lock_state.unlocked(mono_now);
        if let Some((fs, state_dir)) = persist_ctx {
            let _ = self.persist(fs, state_dir, language);
        }
        LockUnlockResult {
            unlocked: true,
            error: None,
            retry_after_ms: 0,
            failed_attempts: 0,
            message: None,
        }
    }

    /// Configure App Lock PIN/passphrase and policy, persisting ONLY the salted hash and settings
    /// into `<device state>/applock.json` (`persist_ctx`: the file system and the open vault's
    /// device state folder). When it is refused, or the file cannot be written, nothing of the lock
    /// changes (a wrong PIN counts all the same).
    pub fn configure(
        &mut self,
        params: &LockConfigureParams,
        wall_now: i64,
        mono_now: i64,
        language: UiLanguage,
        persist_ctx: Option<(&dyn VaultFs, &str)>,
    ) -> Result<(), RpcError> {
        if self.lock_state.locked() {
            return Err(RpcError::new(
                "locked",
                "Unlock Brulion before modifying App Lock settings",
            ));
        }

        let wants_remove = params.remove_pin == Some(true);
        let new_secret = params.new_passphrase.as_deref().filter(|s| !s.is_empty());
        if self.pin_unread() && (wants_remove || new_secret.is_none()) {
            return Err(RpcError::new(
                "store_unreadable",
                unread_applock_message(language),
            ));
        }

        if (wants_remove || new_secret.is_some())
            && let Some(stored_hash) = self.pin_hash.clone()
        {
            self.observe_wall_clock(wall_now, mono_now, language, persist_ctx);
            if !self.lock_state.attempt_allowed(wall_now, mono_now) {
                let wait_ms = self.retry_after_ms(wall_now, mono_now);
                return Err(RpcError::new(
                    "rate_limited",
                    retry_wait_message(wait_ms, language),
                ));
            }
            let provided = params.current_passphrase.as_deref().unwrap_or("");
            if !verify_lock_secret(&stored_hash, provided) {
                self.lock_state.failed_attempt(wall_now, mono_now);
                if let Some((fs, state_dir)) = persist_ctx {
                    let _ = self.persist(fs, state_dir, language);
                }
                return Err(RpcError::new(
                    "invalid_passphrase",
                    wrong_passphrase_message(language),
                ));
            }
        }

        let new_hash = match new_secret {
            Some(secret) if !wants_remove => Some(
                hash_lock_secret(secret)
                    .ok_or_else(|| RpcError::invalid_params(invalid_secret_message(language)))?,
            ),
            _ => None,
        };

        let before = (
            self.lock_state.clone(),
            self.pin_hash.clone(),
            self.hint.clone(),
            self.idle_timeout_minutes,
            self.lock_on_background,
            self.lock_on_start,
        );
        if let Some(idle) = params.idle_timeout_minutes {
            self.idle_timeout_minutes = idle.min(MAX_IDLE_TIMEOUT_MINUTES);
        }
        if let Some(lock_bg) = params.lock_on_background {
            self.lock_on_background = lock_bg;
        }
        if let Some(hint) = params.hint.as_deref() {
            let trimmed = hint.trim();
            self.hint = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }

        if wants_remove {
            self.pin_hash = None;
            self.hint = None;
            self.lock_on_start = false;
            self.lock_state.disable();
        } else if new_hash.is_some() {
            self.pin_hash = new_hash;
            self.lock_on_start = true;
            self.apply_policy(true);
            self.lock_state.unlocked(mono_now);
        } else {
            let enabled = self.pin_hash.is_some();
            self.apply_policy(enabled);
            if enabled {
                self.lock_state.activity(mono_now);
            }
        }

        if let Some((fs, state_dir)) = persist_ctx {
            if let Err(not_written) = self.persist(fs, state_dir, language) {
                (
                    self.lock_state,
                    self.pin_hash,
                    self.hint,
                    self.idle_timeout_minutes,
                    self.lock_on_background,
                    self.lock_on_start,
                ) = before;
                return Err(not_written);
            }
            self.loaded_from_vault = true;
        }
        Ok(())
    }

    /// Process lifecycle/idle events through `brulion_applock::LockState`.
    /// Returns `true` when the event transitioned the shell into a locked state (and wiped the
    /// session keyring).
    pub fn handle_activity(&mut self, event: LockActivityEvent, mono_now: i64) -> bool {
        let has_pin = self.pin_hash.is_some();
        let locked_now = match event {
            LockActivityEvent::Activity => {
                self.lock_state.activity(mono_now);
                false
            }
            LockActivityEvent::Background => {
                if has_pin && self.lock_on_background {
                    self.lock_state.went_to_background(mono_now);
                }
                false
            }
            LockActivityEvent::Foreground => {
                if has_pin && self.lock_on_background {
                    self.lock_state.came_to_foreground(mono_now)
                } else {
                    self.lock_state.activity(mono_now);
                    false
                }
            }
            LockActivityEvent::Tick => has_pin && self.lock_state.tick(mono_now),
            LockActivityEvent::EncryptedNotes => false,
        };
        if locked_now {
            self.clear_session_secrets();
        }
        locked_now
    }

    // ---- Session Keyring & Unlocked Notes -------------------------------------------------------

    /// Forget all session passwords, unlocked note keys/plaintexts, and revealed inline passages.
    pub fn clear_session_secrets(&mut self) {
        self.keyring.clear();
        self.unlocked_notes.clear();
        self.decrypted_fragments.clear();
        self.forget_cleanup();
        self.closing.clear();
        self.kept_in_windows = false;
    }

    /// Whether a password, an open note or a revealed passage is held in memory.
    pub fn holds_secrets(&self) -> bool {
        !(self.keyring.is_empty()
            && self.unlocked_notes.is_empty()
            && self.decrypted_fragments.is_empty()
            && self.cleanup_keys.is_empty()
            && self.cleanup_passages.is_empty())
    }

    /// Whether the windows have something to drop when everything is locked: what is open here, or
    /// what they kept when the time was over.
    pub fn windows_hold_secrets(&self) -> bool {
        self.holds_secrets() || self.kept_in_windows
    }

    /// Everything was locked, and the windows had something to drop: whether a lock by hand has
    /// something left to tell them after it.
    pub fn windows_told_of_lock(&mut self, by_hand: bool) {
        self.captures_hidden = !by_hand;
    }

    /// Whether a lock by hand has something to tell the windows, also after another lock did.
    pub fn windows_hold_for_a_lock_by_hand(&self) -> bool {
        self.windows_hold_secrets() || self.captures_hidden
    }

    /// Locks every encrypted note once none was used for the time set, and later forgets the keys
    /// kept for the last saves. Asked before every request, so no answer holds a text whose time is
    /// over.
    pub fn expire_secrets(&mut self, now: Moment) -> Expired {
        if let Some(limit) = self.secrets_timeout_ms
            && self.holds_secrets()
            && now.since(self.secrets_used) >= limit
        {
            self.close_secrets(now);
            return Expired::Locked;
        }
        let over: Vec<String> = self
            .closing
            .iter()
            .filter(|(_, note)| now.since(note.since) >= SAVE_AFTER_LOCK_MS)
            .map(|(path, _)| path.clone())
            .collect();
        for path in &over {
            self.closing.remove(path);
        }
        if over.is_empty() {
            Expired::Nothing
        } else {
            Expired::Closed(over)
        }
    }

    /// Locks every note and passage for reading; a save on its way still finds its key.
    fn close_secrets(&mut self, now: Moment) {
        self.kept_in_windows = true;
        self.keyring.clear();
        self.decrypted_fragments.clear();
        self.forget_cleanup();
        for (path, entry) in self.unlocked_notes.drain() {
            self.closing.insert(path, ClosingNote { entry, since: now });
        }
    }

    /// Encrypted notes were used at `at`. A use after their time was over does not count.
    fn use_secrets(&mut self, at: Moment) {
        let in_time = self
            .secrets_timeout_ms
            .is_none_or(|limit| at.since(self.secrets_used) < limit);
        if in_time && at.mono > self.secrets_used.mono {
            self.secrets_used = at;
        }
    }

    /// The user typed or moved in a page that shows an encrypted text, `ms_ago` before `now`.
    pub fn secrets_used_ago(&mut self, ms_ago: i64, now: Moment) {
        if self.holds_secrets() {
            self.use_secrets(now.ago(ms_ago));
        }
    }

    /// How long until [`Self::expire_secrets`] has something to do.
    fn secrets_due_in(&self, now: Moment) -> Option<i64> {
        let left = |limit: i64, since: Moment| (limit - now.since(since)).max(0);
        let lock = self
            .secrets_timeout_ms
            .filter(|_| self.holds_secrets())
            .map(|limit| left(limit, self.secrets_used));
        let forget = self
            .closing
            .values()
            .map(|note| left(SAVE_AFTER_LOCK_MS, note.since));
        lock.into_iter().chain(forget).min()
    }

    pub fn keyring_len(&self) -> usize {
        self.keyring.len()
    }

    /// The user opened something of `path` with `password`.
    pub fn remember_password(&mut self, path: &str, password: &SecureBytes, now: Moment) {
        self.secrets_used = now;
        self.keyring.remember(path, password, now.mono);
        self.cleanup_refused.clear();
    }

    pub fn password_for(&self, path: &str, now: Moment) -> Option<SecureBytes> {
        self.keyring.password_for(path, now.mono)
    }

    pub fn candidates(&self, path: &str, now: Moment) -> Vec<SecureBytes> {
        self.keyring
            .candidates(path, now.mono, KEYRING_CANDIDATE_LIMIT)
    }

    /// An open note was written.
    pub fn secrets_written(&mut self, now: Moment) {
        self.use_secrets(now);
    }

    pub fn store_unlocked_note(&mut self, path: &str, entry: UnlockedNoteEntry) {
        self.closing.remove(path);
        self.unlocked_notes.insert(path.to_string(), entry);
    }

    pub fn unlocked_note(&self, path: &str) -> Option<&UnlockedNoteEntry> {
        self.unlocked_notes.get(path)
    }

    /// The key a save into the note is encrypted with: the open note's, or the one of a note whose
    /// time was over a moment ago.
    pub fn note_to_save(&self, path: &str) -> Option<&UnlockedNoteEntry> {
        self.unlocked_notes
            .get(path)
            .or_else(|| self.closing.get(path).map(|note| &note.entry))
    }

    /// The file of a note whose time was over a moment ago was read for a last save.
    pub fn note_was_read(&mut self, path: &str, bytes: Vec<u8>) {
        if let Some(note) = self.closing.get_mut(path) {
            note.entry.read = bytes;
        }
    }

    pub fn unlocked_note_mut(&mut self, path: &str) -> Option<&mut UnlockedNoteEntry> {
        self.unlocked_notes.get_mut(path)
    }

    pub fn remove_unlocked_note(&mut self, path: &str) {
        self.unlocked_notes.remove(path);
    }

    pub fn cache_decrypted_fragment(&mut self, path: &str, payload: &str, plaintext: Plaintext) {
        self.decrypted_fragments
            .insert((path.to_string(), payload.to_string()), plaintext);
    }

    pub fn remove_cached_fragment(&mut self, path: &str, payload: &str) {
        self.decrypted_fragments
            .remove(&(path.to_string(), payload.to_string()));
    }

    pub fn lock_page(&mut self, path: &str) {
        self.keyring.forget(path);
        self.unlocked_notes.remove(path);
        self.closing.remove(path);
        // (Its password may have opened other notes for the clean-up.)
        self.forget_cleanup();
        self.decrypted_fragments.retain(|(p, _), _| p != path);
    }

    pub fn renamed(&mut self, old_path: &str, new_path: &str) {
        if old_path == new_path {
            return;
        }
        self.forget_cleanup();
        self.keyring.renamed(old_path, new_path);
        if let Some(entry) = self.unlocked_notes.remove(old_path) {
            self.unlocked_notes.insert(new_path.to_string(), entry);
        }
        if let Some(note) = self.closing.remove(old_path) {
            self.closing.insert(new_path.to_string(), note);
        }
        let moved_frags: Vec<(String, Plaintext)> = self
            .decrypted_fragments
            .iter()
            .filter(|((p, _), _)| p == old_path)
            .map(|((_, payload), plain)| (payload.clone(), plain.clone()))
            .collect();
        self.decrypted_fragments.retain(|(p, _), _| p != old_path);
        for (payload, plain) in moved_frags {
            self.decrypted_fragments
                .insert((new_path.to_string(), payload), plain);
        }
    }

    /// Forgets what the clean-up learned of encrypted texts.
    fn forget_cleanup(&mut self) {
        self.cleanup_keys.clear();
        self.cleanup_passages.clear();
        self.cleanup_refused.clear();
    }

    /// What the clean-up may read of the encrypted notes: what is open, and what opens with the
    /// passwords remembered in this session. That is no use of them. The keys found, and what no
    /// password opened, are remembered as long as the passwords, so each scan gets further.
    pub fn open_to_cleanup(&mut self, now: Moment) -> CleanupSecrets<'_> {
        CleanupSecrets {
            security: self,
            now,
            rounds: 0,
        }
    }

    /// Inspect inline `%%🔐...🔐%%` Meld Encrypt fragments in `content`, opportunistically
    /// returning already-cached or keyring-decryptable plaintexts (bounded to at most 2 keyring
    /// candidates per fragment). That is no use of them: the app asks by itself after a sync too.
    pub fn collect_inline_spans(
        &mut self,
        path: &str,
        content: &str,
        now: Moment,
    ) -> Vec<InlineEncryptedSpanDto> {
        let spans = find_encrypted_fragments(content);
        if spans.is_empty() {
            return Vec::new();
        }
        let candidates = self.candidates(path, now);
        let mut out = Vec::with_capacity(spans.len());

        for (index, span) in spans.into_iter().enumerate() {
            let payload = content
                .get(span.payload_from..span.payload_to)
                .unwrap_or("");
            let cache_key = (path.to_string(), payload.to_string());
            let decrypted_text = if let Some(cached) = self.decrypted_fragments.get(&cache_key) {
                Some(cached.to_string())
            } else if !candidates.is_empty() {
                let mut found: Option<String> = None;
                for candidate in &candidates {
                    if let Ok(plain) = fragments::decrypt_fragment(content, &span, candidate) {
                        found = Some(plain.to_string());
                        self.decrypted_fragments.insert(cache_key.clone(), plain);
                        break;
                    }
                }
                found
            } else {
                None
            };

            out.push(InlineEncryptedSpanDto {
                index,
                start: byte_to_utf16_offset(content, span.from),
                end: byte_to_utf16_offset(content, span.to),
                hint: span.hint,
                version: encrypted_version_label(span.version).to_string(),
                hidden: span.hidden,
                decrypted_text,
            });
        }

        out
    }

    // ---- Internal helpers -----------------------------------------------------------------------

    /// Configure the grace period (in minutes) before locking after returning from background.
    pub fn set_background_lock_minutes(&mut self, minutes: i32) {
        self.background_lock_minutes = minutes.max(0);
        let enabled = self.pin_hash.is_some();
        self.apply_policy(enabled);
    }

    /// How long encrypted notes stay open without being used, in minutes. `0`: no password is
    /// remembered, what is open is locked now, and a note opened later locks after the default
    /// time; `< 0` (`-1`): they stay open until the notebook is closed or locked. Returns whether
    /// something was locked.
    pub fn set_secrets_timeout_minutes(&mut self, minutes: i32, now: Moment) -> bool {
        self.secrets_timeout_ms = match minutes {
            0 => Some(DEFAULT_SECRETS_TIMEOUT_MS),
            1.. => Some(i64::from(minutes) * 60_000),
            _ => None,
        };
        let locks = minutes == 0 && self.keyring.timeout() != 0 && self.holds_secrets();
        if locks {
            self.close_secrets(now);
        }
        self.keyring
            .set_timeout(if minutes == 0 { 0 } else { KEYRING_KEEPS });
        locks
    }

    fn apply_policy(&mut self, enabled: bool) {
        self.lock_state.set_policy(Policy {
            enabled,
            method: Method::Pin,
            lock_on_start: self.lock_on_start,
            background_minutes: self.background_lock_minutes.max(0),
            idle_minutes: if enabled {
                i32::try_from(self.idle_timeout_minutes).unwrap_or(0)
            } else {
                0
            },
        });
    }

    /// The wait before the next PIN: the longer of the wall-clock and the monotonic one (a wall
    /// clock set forward does not shorten it within a run).
    fn retry_after_ms(&self, wall_now: i64, mono_now: i64) -> i64 {
        self.lock_state.retry_wait_ms(wall_now, mono_now)
    }

    /// Feed the clocks to the PIN throttle before a check: a wall clock set back while a wait
    /// runs restarts the wait from `wall_now` (`LockState::observe_wall_clock`) instead of
    /// ending it, and the moved anchor is stored at once so a restart keeps it. (One set forward
    /// is answered by the monotonic wait, `LockState::attempt_allowed`.)
    fn observe_wall_clock(
        &mut self,
        wall_now: i64,
        mono_now: i64,
        language: UiLanguage,
        persist_ctx: Option<(&dyn VaultFs, &str)>,
    ) {
        if self.lock_state.observe_wall_clock(wall_now, mono_now)
            && let Some((fs, state_dir)) = persist_ctx
        {
            let _ = self.persist(fs, state_dir, language);
        }
    }

    fn persist(
        &mut self,
        fs: &dyn VaultFs,
        state_dir: &str,
        language: UiLanguage,
    ) -> Result<(), RpcError> {
        if self.pin_unread() {
            return Ok(());
        }
        let attempts = self.lock_state.attempts();
        let file = PersistedAppLock {
            version: APPLOCK_SCHEMA_VERSION,
            enabled: self.pin_hash.is_some(),
            pin_hash: self.pin_hash.clone().unwrap_or_default(),
            idle_timeout_minutes: self.idle_timeout_minutes,
            lock_on_background: self.lock_on_background,
            lock_on_start: self.lock_on_start,
            hint: self.hint.clone().unwrap_or_default(),
            failed_attempts: attempts.failures,
            last_failure_ms: attempts.last_failure,
        };
        write_store(fs, state_dir, APPLOCK_FILE, None, &file, language)?;
        self.file_unread = false;
        Ok(())
    }
}

// ---- Cryptographic PIN / Passphrase Helpers -----------------------------------------------------

/// [`SecurityState::open_to_cleanup`].
#[derive(Debug)]
pub struct CleanupSecrets<'a> {
    security: &'a mut SecurityState,
    now: Moment,
    /// The rounds of key derivation taken.
    rounds: u32,
}

impl CleanupSecrets<'_> {
    /// What `open` gives for the first of the remembered passwords that opens `sealed`, each try
    /// taking `rounds`. The first try of a look is always made, however long it takes, and the next
    /// look goes on after the passwords tried: so every text has its turn.
    fn with_passwords<T>(
        &mut self,
        path: &str,
        sealed: &str,
        rounds: u32,
        open: impl Fn(&SecureBytes) -> Option<T>,
    ) -> Option<T> {
        // (By the path, too: a page's own password is the first to be tried on its texts.)
        let known = brulion_text::fnv1a64(format!("{path}\0{sealed}").as_bytes());
        let refused = self.security.cleanup_refused.get(&known).copied();
        let candidates = self.security.candidates(path, self.now);
        for password in candidates.iter().skip(refused.unwrap_or(0)) {
            let rounds_after = self.rounds.saturating_add(rounds);
            if self.rounds > 0 && rounds_after > CLEANUP_ROUNDS {
                break;
            }
            self.rounds = rounds_after;
            if let Some(opened) = open(password) {
                return Some(opened);
            }
            *self.security.cleanup_refused.entry(known).or_default() += 1;
        }
        None
    }
}

impl OpenSecrets for CleanupSecrets<'_> {
    fn note(&mut self, path: &str, file_text: &str) -> Option<Plaintext> {
        let keys = [
            self.security.unlocked_note(path).map(|entry| &entry.key),
            self.security.cleanup_keys.get(path),
        ];
        for key in keys.into_iter().flatten() {
            let opened = meld::open_note_with_key(file_text, key);
            if opened.ok() {
                return Some(opened.text);
            }
        }
        // (One that cannot be read is refused before a key is derived.)
        let rounds = meld::read_note_file(file_text).map_or(0, |file| file.iterations);
        let opened = self.with_passwords(path, file_text, rounds, |password| {
            let opened = meld::open_note(file_text, password, None);
            opened.ok().then_some(opened)
        })?;
        self.security
            .cleanup_keys
            .insert(path.to_string(), opened.key);
        Some(opened.text)
    }

    fn passage(&mut self, path: &str, text: &str, span: &EncryptedSpan) -> Option<Plaintext> {
        let payload = text.get(span.payload_from..span.payload_to)?;
        let place = (path.to_string(), payload.to_string());
        let known = [
            self.security.decrypted_fragments.get(&place),
            self.security.cleanup_passages.get(&place),
        ];
        if let Some(plain) = known.into_iter().flatten().next() {
            return Some(plain.clone());
        }
        let rounds = meld::payload_iterations(span.version, payload);
        let plain = self.with_passwords(path, payload, rounds, |password| {
            fragments::decrypt_fragment(text, span, password).ok()
        })?;
        self.security.cleanup_passages.insert(place, plain.clone());
        Some(plain)
    }
}

/// Hash a 4–16 digit PIN via `brulion_applock::hash_pin` or a 4+ char passphrase via
/// `brulion_crypto::hash_secret` (same salted PBKDF2-HMAC-SHA512 format, 210,000 rounds).
pub fn hash_lock_secret(secret: &str) -> Option<String> {
    if is_valid_pin(secret) {
        let hashed = hash_pin(secret);
        (!hashed.is_empty()).then_some(hashed)
    } else {
        let char_len = secret.chars().count();
        if (MIN_LOCK_SECRET_CHARS..=MAX_LOCK_SECRET_CHARS).contains(&char_len) {
            let hashed = hash_secret(secret, None, DEFAULT_SECRET_ITERATIONS);
            (!hashed.is_empty()).then_some(hashed)
        } else {
            None
        }
    }
}

/// Constant-time verification of a PIN (`brulion_applock::verify_pin`) or passphrase
/// (`brulion_crypto::verify_secret`) against a stored salted PBKDF2-SHA512 hash.
pub fn verify_lock_secret(stored_hash: &str, candidate: &str) -> bool {
    if is_valid_pin(candidate) {
        verify_pin(stored_hash, candidate)
    } else {
        verify_secret(stored_hash, candidate)
    }
}

// ---- Path & Metadata Helpers for Encrypted Notes ------------------------------------------------

/// Strip `.mdenc` or `.encrypted` suffix (case-insensitive) from `path`.
pub fn strip_encrypted_extension(path: &str) -> &str {
    for ext in [".mdenc", ".encrypted"] {
        if path.len() >= ext.len()
            && path.is_char_boundary(path.len() - ext.len())
            && path[path.len() - ext.len()..].eq_ignore_ascii_case(ext)
        {
            return &path[..path.len() - ext.len()];
        }
    }
    path
}

/// Clean human title for either a Markdown note or an encrypted `.mdenc`/`.encrypted` note.
pub fn note_display_title(path: &str) -> String {
    if is_encrypted_note_path(path) {
        paths::basename(strip_encrypted_extension(path)).to_string()
    } else {
        paths::page_title(path).to_string()
    }
}

/// Read only the public hint of a `.mdenc` file without attempting decryption.
pub fn read_encrypted_note_hint(raw_file_text: &str) -> String {
    meld::read_note_file(raw_file_text)
        .map(|meta| meta.hint)
        .unwrap_or_default()
}

pub const fn encrypted_version_label(version: EncryptedVersion) -> &'static str {
    match version {
        EncryptedVersion::Obsolete => "v0",
        EncryptedVersion::Alpha => "v1",
        EncryptedVersion::Beta => "v2",
        EncryptedVersion::Gamma => "v3",
    }
}

// ---- Localized User-Facing Security Messages ----------------------------------------------------

pub fn wrong_passphrase_message(language: UiLanguage) -> String {
    match language {
        UiLanguage::Pl => "Nieprawidłowy PIN lub hasło. Spróbuj ponownie.",
        UiLanguage::En => "Incorrect PIN or passphrase. Try again.",
        UiLanguage::De => "Falscher PIN oder falsches Passwort. Bitte erneut versuchen.",
    }
    .to_string()
}

pub fn retry_wait_message(wait_ms: i64, language: UiLanguage) -> String {
    let secs = u64::try_from(wait_ms).unwrap_or(0).div_ceil(1000);
    match language {
        UiLanguage::Pl => format!("Zbyt wiele prób. Odczekaj {secs} s przed kolejną próbą."),
        UiLanguage::En => format!("Too many failed attempts. Wait {secs} s before trying again."),
        UiLanguage::De => {
            format!("Zu viele Fehlversuche. Bitte {secs} s bis zum nächsten Versuch warten.")
        }
    }
}

pub fn invalid_secret_message(language: UiLanguage) -> String {
    match language {
        UiLanguage::Pl => "PIN lub hasło musi mieć co najmniej 4 znaki.",
        UiLanguage::En => "PIN or passphrase must be at least 4 characters.",
        UiLanguage::De => "PIN oder Passwort muss mindestens 4 Zeichen lang sein.",
    }
    .to_string()
}

pub fn localized_encryption_failure(failure: Failure, language: UiLanguage) -> String {
    match (failure, language) {
        (Failure::WrongPassword, UiLanguage::Pl) => {
            "Nieprawidłowe hasło (lub zaszyfrowana treść została zmieniona)."
        }
        (Failure::WrongPassword, UiLanguage::De) => {
            "Falsches Passwort (oder der verschlüsselte Text wurde geändert)."
        }
        (Failure::Malformed, UiLanguage::Pl) => {
            "Zaszyfrowana treść jest uszkodzona i nie można jej odczytać."
        }
        (Failure::Malformed, UiLanguage::De) => {
            "Der verschlüsselte Text ist beschädigt und kann nicht gelesen werden."
        }
        (Failure::Unsupported, UiLanguage::Pl) => {
            "Ten zaszyfrowany zapis używa formatu nieobsługiwanego przez tę wersję Bruliona."
        }
        (Failure::Unsupported, UiLanguage::De) => {
            "Dieser verschlüsselte Text verwendet ein nicht unterstütztes Format."
        }
        (Failure::TooLarge, UiLanguage::Pl) => "Zaszyfrowana treść jest zbyt duża do otwarcia.",
        (Failure::TooLarge, UiLanguage::De) => "Der verschlüsselte Text ist zu groß zum Öffnen.",
        (other, UiLanguage::En) => meld::failure_message(other),
    }
    .to_string()
}

/// The answer to a change of an encrypted note that is locked; `title` is its name.
pub fn note_locked_error(title: &str, language: UiLanguage) -> RpcError {
    RpcError::new(
        "note_locked",
        match language {
            UiLanguage::Pl => format!(
                "Strona „{title}” jest zaszyfrowana i zablokowana. Odblokuj ją, a potem spróbuj \
                 ponownie."
            ),
            UiLanguage::En => {
                format!("The page “{title}” is encrypted and locked. Unlock it, then try again.")
            }
            UiLanguage::De => format!(
                "Die Seite „{title}“ ist verschlüsselt und gesperrt. Entsperre sie und versuche \
                 es dann erneut."
            ),
        },
    )
}

pub fn password_required_message(language: UiLanguage) -> String {
    match language {
        UiLanguage::Pl => "Podaj hasło, aby odszyfrować ten fragment.",
        UiLanguage::En => "Enter a password to decrypt this passage.",
        UiLanguage::De => "Gib ein Passwort ein, um diesen Abschnitt zu entschlüsseln.",
    }
    .to_string()
}

// ---- VaultFs Persistence for `<device state>/applock.json` --------------------------------------

/// The app lock's file; `None` only when there is no such file. Without `enabled` and a PIN that
/// can be checked it is not to be read — a file with nothing in it is one that was cut off —; any
/// other value this version does not understand is taken as the default.
fn load_applock_file(
    fs: &dyn VaultFs,
    state_dir: &str,
) -> Result<Option<PersistedAppLock>, UnreadStore> {
    let damaged = |why: &str| UnreadStore {
        rel: APPLOCK_FILE.rel,
        problem: StoreProblem::Damaged(why.to_owned()),
    };
    let read = read_store(fs, state_dir, APPLOCK_FILE)?;
    if read.absent {
        return Ok(None);
    }
    let json = read.json.ok_or_else(|| damaged("nothing in it"))?;
    let (file, _): (PersistedAppLock, _) =
        understand_store(APPLOCK_FILE, &json, &["enabled", "pinHash"])?;
    let no_pin = !file.enabled && file.pin_hash.is_empty();
    if !no_pin && parse_secret_hash(&file.pin_hash).is_none() {
        return Err(damaged("the PIN's hash is not one"));
    }
    Ok(Some(file))
}

/// What the user is told of a notebook that opened without a PIN because the app lock's file, which
/// is there, cannot be read; also when a change that sets no PIN would write over it.
fn unread_applock_message(language: UiLanguage) -> String {
    match language {
        UiLanguage::En => {
            "The app lock file on this device cannot be read, so the notebook opened without a \
             PIN. Set the PIN again in Settings."
        }
        UiLanguage::Pl => {
            "Nie udało się odczytać pliku blokady aplikacji na tym urządzeniu, więc notes otworzył \
             się bez PIN-u. Ustaw PIN ponownie w Ustawieniach."
        }
        UiLanguage::De => {
            "Die Datei der App-Sperre auf diesem Gerät kann nicht gelesen werden, deshalb wurde das \
             Notizbuch ohne PIN geöffnet. Lege die PIN in den Einstellungen neu fest."
        }
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// One look of the clean-up at texts that take 2,000,000 rounds a try, and how many tries it
    /// makes of them. None of the passwords opens any.
    fn tries_of_a_look(state: &mut SecurityState, texts: &[&str], rounds: u32) -> usize {
        let tries = Cell::new(0);
        let mut secrets = state.open_to_cleanup(Moment::default());
        for text in texts {
            let opened = secrets.with_passwords("Sejf.mdenc", text, rounds, |_| {
                tries.set(tries.get() + 1);
                None::<()>
            });
            assert!(opened.is_none());
        }
        tries.get()
    }

    #[test]
    fn the_cleanup_derives_keys_for_about_a_second() {
        let mut state = SecurityState::new(0, false, None, 0);
        for (path, password) in [("Żółw.mdenc", "raz"), ("Ćma.mdenc", "dwa")] {
            state.remember_password(path, &SecureBytes::from_utf8(password), Moment::default());
        }
        let texts = ["a", "b", "c"];
        // The dearest there are: one try a look, and every text has its turn, with each password.
        for look in 0..6 {
            assert_eq!(
                tries_of_a_look(&mut state, &texts, meld::MAX_ITERATIONS),
                1,
                "look {look}"
            );
        }
        assert_eq!(
            tries_of_a_look(&mut state, &texts, meld::MAX_ITERATIONS),
            0,
            "all were tried"
        );
        // Those Brulion writes.
        let many: Vec<String> = (0..30).map(|i| format!("sejf {i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(
            tries_of_a_look(&mut state, &many, meld::DEFAULT_ITERATIONS),
            8
        );
    }
}
