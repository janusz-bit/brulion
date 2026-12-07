//! Encrypted notes controller (`src/app/shell/workspaceencryption.h/.cpp`): manages inline
//! encrypted fragments (`%%🔐γ … 🔐%%`), whole `.mdenc` encrypted pages, remembered passwords
//! ([`brulion_encryption::Keyring`]), inactivity locking, and background PBKDF2 key derivations
//! through explicit [`EncryptionJob`]s (R7: no threads or async runtime inside the crate).

use std::collections::HashMap;

use brulion_crypto::SecureBytes;
use brulion_encryption::{
    DEFAULT_ITERATIONS, Decrypted, Failure, Keyring, NoteKey, OpenedNote, Plaintext,
    decrypt_payload, derive_note_key, encrypt_fragment, open_note, open_note_with_key,
    read_note_file, reencrypt_fragment, write_note_file_with_key,
};
use brulion_markdown::{
    ENCRYPTED_NOTE_EXTENSION, EncryptedSpan, EncryptedVersion, encrypted_fragment_at,
    is_encrypted_note_path, is_valid_encrypted_hint,
};
use brulion_tr::tr;
use brulion_util::paths;

/// Settings key for inactivity lock timeout in minutes (`AppSettings`).
pub const LOCK_MINUTES_SETTING_KEY: &str = "privacy/encryptionLockMinutes";
/// Settings key for password remembering (`AppSettings`).
pub const REMEMBER_PASSWORDS_SETTING_KEY: &str = "privacy/rememberPasswords";
/// Default inactivity lock timeout (minutes).
pub const DEFAULT_LOCK_MINUTES: i32 = 5;

/// Monotonic clock closure returning milliseconds.
pub type EncryptionClock = Box<dyn Fn() -> i64>;

/// Compare-and-swap write outcome (`EditorHost::WriteResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageWriteResult {
    Written,
    Changed,
    Failed,
}

/// Host access to device-level encryption preferences (`AppSettings`).
pub trait EncryptionSettings {
    fn lock_minutes(&self) -> Option<i32>;
    fn set_lock_minutes(&mut self, minutes: i32);
    fn remember_passwords(&self) -> Option<bool>;
    fn set_remember_passwords(&mut self, on: bool);
}

/// Host workspace capabilities required by [`WorkspaceEncryption`].
pub trait EncryptionHost {
    fn is_open(&self) -> bool;
    fn exists(&mut self, path: &str) -> bool;
    fn existing_case(&mut self, path: &str) -> String;
    fn read(&mut self, path: &str) -> Option<String>;
    fn write_if_unchanged(&mut self, path: &str, content: &str, expected: &str) -> PageWriteResult;
    /// Renames `from` to `to` updating wiki links; returns the resulting path on success.
    fn relocate(&mut self, from: &str, to: &str) -> Option<String>;
    /// Creates a new binary file in the vault; returns created path or error string.
    fn create_binary(&mut self, path: &str, bytes: &[u8]) -> Result<String, String>;
    /// Vault config's `newPagesFolder`.
    fn new_pages_folder(&self) -> String;
    /// Removes version history for `path`.
    fn remove_history(&mut self, path: &str);
    /// Saves the device index cache if dirty so plaintext of a newly encrypted page leaves it.
    fn save_index_cache_if_dirty(&mut self);
    /// Asks open editors to flush pending edits before reading or locking.
    fn request_save_open_editors(&mut self);
    /// Waits for in-flight editor writes to complete.
    fn wait_for_writes(&mut self);
    /// Copies sensitive plaintext to the OS clipboard with password-manager hints.
    fn copy_sensitive_text(&mut self, text: &str) -> bool;
}

/// Parsed metadata of a single inline encrypted fragment (`fragmentInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FragmentInfo {
    pub ok: bool,
    pub hint: String,
    pub hidden: bool,
    pub version: i32,
    pub old: bool,
}

/// Parsed header metadata of a `.mdenc` note (`pageInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageInfo {
    pub ok: bool,
    pub exists: bool,
    pub blank: bool,
    pub hint: String,
    pub version: String,
    pub error: String,
}

/// Session state for an unlocked `.mdenc` page, used by [`crate::EncryptedPageHost`].
#[derive(Debug, Clone)]
pub struct PageSession {
    pub key: NoteKey,
    pub password: SecureBytes,
    pub hint: String,
    pub last_file: String,
    pub last_text: Plaintext,
    /// True if the file was modified elsewhere under another password: never written again.
    pub foreign: bool,
}

/// Signals emitted by [`WorkspaceEncryption`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncryptionEvent {
    SettingsChanged,
    UnlockedChanged,
    BusyChanged,
    FragmentOpened {
        id: i32,
        session: i32,
        text: String,
        error: String,
    },
    TextReady {
        id: i32,
        text: String,
        error: String,
    },
    PageUnlocked {
        id: i32,
        ok: bool,
        error: String,
    },
    PageConverted {
        id: i32,
        path: String,
        error: String,
    },
    /// The page is about to lock: its editors must save now while the key is still valid.
    PageLocking(String),
    /// The page locked (`reason` translated; `""` for timeout or `lock_all`).
    PageLocked {
        path: String,
        reason: String,
    },
    /// Everything locked (timeout, `lock_all`, or `reset`).
    AllLocked,
}

/// A background crypto job (or deferred event) queued by [`WorkspaceEncryption`].
///
/// The host may execute [`EncryptionJob::run`] on a worker thread (it is `Send`) and hand the
/// resulting [`EncryptionJobResult`] back to [`WorkspaceEncryption::finish_job`] on the main
/// thread.
#[derive(Debug)]
pub struct EncryptionJob {
    id: i32,
    counts_as_busy: bool,
    kind: JobKind,
}

#[derive(Debug)]
enum JobKind {
    Immediate(EncryptionEvent),
    OpenFragment {
        path: String,
        fragment: String,
        payload: String,
        version: EncryptedVersion,
        tries: Vec<SecureBytes>,
        typed: bool,
        remember: bool,
    },
    SealFragment {
        session: i32,
        span: Option<EncryptedSpan>,
        plaintext: String,
        password: SecureBytes,
    },
    ChangeFragmentPassword {
        session: i32,
        path: String,
        plaintext: String,
        password: SecureBytes,
        hint: String,
        hidden: bool,
    },
    EncryptFragment {
        path: String,
        plaintext: String,
        password: SecureBytes,
        hint: String,
        hidden: bool,
        remember: bool,
    },
    UnlockPage {
        path: String,
        file: String,
        tries: Vec<SecureBytes>,
        typed: bool,
        remember: bool,
    },
    EncryptPage {
        path: String,
        text: String,
        password: SecureBytes,
        hint: String,
        delete_history: bool,
    },
    ChangePagePassword {
        path: String,
        password: SecureBytes,
        hint: String,
        delete_history: bool,
    },
    CreatePage {
        base: String,
        name: String,
        password: SecureBytes,
        hint: String,
    },
}

/// Completed result of an [`EncryptionJob`], passed to [`WorkspaceEncryption::finish_job`].
#[derive(Debug)]
pub struct EncryptionJobResult {
    id: i32,
    counts_as_busy: bool,
    kind: JobResultKind,
}

#[derive(Debug)]
enum JobResultKind {
    Immediate(EncryptionEvent),
    OpenFragment {
        path: String,
        fragment: String,
        plain: Decrypted,
        password: SecureBytes,
        typed: bool,
        remember: bool,
    },
    SealFragment {
        session: i32,
        out: Option<String>,
    },
    ChangeFragmentPassword {
        session: i32,
        path: String,
        password: SecureBytes,
        out: Option<String>,
    },
    EncryptFragment {
        path: String,
        password: SecureBytes,
        remember: bool,
        out: Option<String>,
    },
    UnlockPage {
        path: String,
        file: String,
        note: OpenedNote,
        password: SecureBytes,
        typed: bool,
        remember: bool,
    },
    EncryptPage {
        path: String,
        text: String,
        password: SecureBytes,
        hint: String,
        delete_history: bool,
        key: NoteKey,
        file: String,
    },
    ChangePagePassword {
        path: String,
        password: SecureBytes,
        hint: String,
        delete_history: bool,
        key: NoteKey,
    },
    CreatePage {
        base: String,
        name: String,
        password: SecureBytes,
        hint: String,
        key: NoteKey,
        file: String,
    },
}

impl EncryptionJob {
    /// Request id associated with this job.
    pub fn id(&self) -> i32 {
        self.id
    }

    /// Runs the cryptographic work (may run on any worker thread).
    pub fn run(self) -> EncryptionJobResult {
        let kind = match self.kind {
            JobKind::Immediate(ev) => JobResultKind::Immediate(ev),
            JobKind::OpenFragment {
                path,
                fragment,
                payload,
                version,
                tries,
                typed,
                remember,
            } => {
                let mut plain = Err(Failure::WrongPassword);
                let mut matched_pw = SecureBytes::default();
                for t in tries {
                    plain = decrypt_payload(version, &payload, &t);
                    if plain.as_ref().err() != Some(&Failure::WrongPassword) {
                        matched_pw = t;
                        break;
                    }
                }
                JobResultKind::OpenFragment {
                    path,
                    fragment,
                    plain,
                    password: matched_pw,
                    typed,
                    remember,
                }
            }
            JobKind::SealFragment {
                session,
                span,
                plaintext,
                password,
            } => {
                let out = span.and_then(|s| reencrypt_fragment(&s, &plaintext, &password, None));
                JobResultKind::SealFragment { session, out }
            }
            JobKind::ChangeFragmentPassword {
                session,
                path,
                plaintext,
                password,
                hint,
                hidden,
            } => {
                let out = encrypt_fragment(&plaintext, &password, &hint, hidden, None);
                JobResultKind::ChangeFragmentPassword {
                    session,
                    path,
                    password,
                    out,
                }
            }
            JobKind::EncryptFragment {
                path,
                plaintext,
                password,
                hint,
                hidden,
                remember,
            } => {
                let out = encrypt_fragment(&plaintext, &password, &hint, hidden, None);
                JobResultKind::EncryptFragment {
                    path,
                    password,
                    remember,
                    out,
                }
            }
            JobKind::UnlockPage {
                path,
                file,
                tries,
                typed,
                remember,
            } => {
                let mut note = OpenedNote {
                    failure: Some(Failure::WrongPassword),
                    ..OpenedNote::default()
                };
                let mut matched_pw = SecureBytes::default();
                for t in tries {
                    note = open_note(&file, &t, None);
                    if note.failure != Some(Failure::WrongPassword) {
                        matched_pw = t;
                        break;
                    }
                }
                JobResultKind::UnlockPage {
                    path,
                    file,
                    note,
                    password: matched_pw,
                    typed,
                    remember,
                }
            }
            JobKind::EncryptPage {
                path,
                text,
                password,
                hint,
                delete_history,
            } => {
                let key = derive_note_key(&password, None, DEFAULT_ITERATIONS);
                let file = write_note_file_with_key(&text, &key, &hint, None).unwrap_or_default();
                JobResultKind::EncryptPage {
                    path,
                    text,
                    password,
                    hint,
                    delete_history,
                    key,
                    file,
                }
            }
            JobKind::ChangePagePassword {
                path,
                password,
                hint,
                delete_history,
            } => {
                let key = derive_note_key(&password, None, DEFAULT_ITERATIONS);
                JobResultKind::ChangePagePassword {
                    path,
                    password,
                    hint,
                    delete_history,
                    key,
                }
            }
            JobKind::CreatePage {
                base,
                name,
                password,
                hint,
            } => {
                let key = derive_note_key(&password, None, DEFAULT_ITERATIONS);
                let file = write_note_file_with_key("", &key, &hint, None).unwrap_or_default();
                JobResultKind::CreatePage {
                    base,
                    name,
                    password,
                    hint,
                    key,
                    file,
                }
            }
        };
        EncryptionJobResult {
            id: self.id,
            counts_as_busy: self.counts_as_busy,
            kind,
        }
    }
}

#[derive(Debug, Clone)]
struct FragmentSession {
    path: String,
    fragment: String,
    password: SecureBytes,
}

/// Replaces the last extension of `path` with `extension` (`"A/b.md"`, `"mdenc"` → `"A/b.mdenc"`).
fn with_extension(path: &str, extension: &str) -> String {
    let slash = path.rfind('/');
    let dot = path.rfind('.');
    let stem = match (slash, dot) {
        (Some(s), Some(d)) if d > s + 1 => &path[..d],
        (None, Some(d)) if d > 0 => &path[..d],
        _ => path,
    };
    format!("{stem}.{extension}")
}

/// Workspace encryption session controller (`brulion::shell::WorkspaceEncryption`).
pub struct WorkspaceEncryption {
    keyring: Keyring,
    fragments: HashMap<i32, FragmentSession>,
    pages: HashMap<String, PageSession>,
    next_id: i32,
    busy: i32,
    unlocked: bool,
    lock_minutes: i32,
    remember: bool,
    last_use: i64,
    clock: EncryptionClock,
    expiry_due_ms: Option<i64>,
    jobs: Vec<EncryptionJob>,
    events: Vec<EncryptionEvent>,
}

impl std::fmt::Debug for WorkspaceEncryption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceEncryption")
            .field("unlocked", &self.unlocked)
            .field("busy", &self.busy)
            .field("lock_minutes", &self.lock_minutes)
            .field("remember", &self.remember)
            .field("open_pages", &self.pages.len())
            .field("open_fragments", &self.fragments.len())
            .finish_non_exhaustive()
    }
}

impl WorkspaceEncryption {
    /// Creates a new encryption controller with an injected monotonic clock (milliseconds).
    pub fn new(clock: EncryptionClock) -> Self {
        let timeout_ms = i64::from(DEFAULT_LOCK_MINUTES) * 60 * 1000;
        Self {
            keyring: Keyring::new(timeout_ms),
            fragments: HashMap::new(),
            pages: HashMap::new(),
            next_id: 1,
            busy: 0,
            unlocked: false,
            lock_minutes: DEFAULT_LOCK_MINUTES,
            remember: true,
            last_use: 0,
            clock,
            expiry_due_ms: None,
            jobs: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Loads settings from the host and updates the keyring timeout.
    pub fn load_settings(&mut self, settings: &dyn EncryptionSettings) {
        self.lock_minutes = settings
            .lock_minutes()
            .unwrap_or(DEFAULT_LOCK_MINUTES)
            .clamp(1, 240);
        self.remember = settings.remember_passwords().unwrap_or(true);
        let timeout = if self.remember { self.timeout_ms() } else { 0 };
        self.keyring.set_timeout(timeout);
        self.events.push(EncryptionEvent::SettingsChanged);
    }

    pub fn set_clock(&mut self, clock: EncryptionClock) {
        self.clock = clock;
    }

    pub fn lock_minutes(&self) -> i32 {
        self.lock_minutes
    }

    pub fn set_lock_minutes(
        &mut self,
        settings: Option<&mut (dyn EncryptionSettings + '_)>,
        minutes: i32,
    ) {
        let minutes = minutes.clamp(1, 240);
        if minutes == self.lock_minutes {
            return;
        }
        self.lock_minutes = minutes;
        if let Some(s) = settings {
            s.set_lock_minutes(minutes);
        }
        let timeout = if self.remember { self.timeout_ms() } else { 0 };
        self.keyring.set_timeout(timeout);
        self.schedule_expiry();
        self.events.push(EncryptionEvent::SettingsChanged);
    }

    pub fn remember_passwords(&self) -> bool {
        self.remember
    }

    pub fn set_remember_passwords(
        &mut self,
        settings: Option<&mut (dyn EncryptionSettings + '_)>,
        on: bool,
    ) {
        if on == self.remember {
            return;
        }
        self.remember = on;
        if let Some(s) = settings {
            s.set_remember_passwords(on);
        }
        let timeout = if on { self.timeout_ms() } else { 0 };
        self.keyring.set_timeout(timeout);
        self.update_unlocked();
        self.events.push(EncryptionEvent::SettingsChanged);
    }

    pub fn unlocked(&self) -> bool {
        self.unlocked
    }

    pub fn busy(&self) -> bool {
        self.busy > 0
    }

    /// Delay in ms for the host's single-shot expiry timer (`None` when stopped).
    pub fn expiry_due_ms(&self) -> Option<i64> {
        self.expiry_due_ms
    }

    /// Called when the host's expiry timer fires.
    pub fn on_expiry_timer(&mut self, host: &mut dyn EncryptionHost) {
        self.expiry_due_ms = None;
        if !self.unlocked {
            return;
        }
        if self.now() - self.last_use >= self.timeout_ms() {
            self.lock_all(host);
        } else {
            self.schedule_expiry();
        }
    }

    // ---- Fragments ------------------------------------------------------------------------------

    /// Inspects `text` as a single encrypted fragment.
    pub fn fragment_info(&self, text: &str) -> FragmentInfo {
        let Some(span) = encrypted_fragment_at(text, 0, text.len()) else {
            return FragmentInfo::default();
        };
        FragmentInfo {
            ok: true,
            hint: span.hint,
            hidden: span.hidden,
            version: span.version as i32,
            old: span.version != EncryptedVersion::Gamma,
        }
    }

    /// Queues decryption of `fragment` on `path` with `password` (or remembered passwords when
    /// `password` is empty). Returns the request id.
    pub fn open_fragment(
        &mut self,
        host: &mut dyn EncryptionHost,
        path: &str,
        fragment: &str,
        password: &str,
        remember: bool,
    ) -> i32 {
        let id = self.alloc_id();
        self.expired_now(host);
        let span = encrypted_fragment_at(fragment, 0, fragment.len());
        let typed = !password.is_empty();
        let tries = if typed {
            vec![SecureBytes::from_utf8(password)]
        } else if self.remember {
            let now = self.now();
            self.keyring.candidates(path, now, 2)
        } else {
            Vec::new()
        };
        let Some(span) = span else {
            let error = tr!(
                "brulion::shell::WorkspaceEncryption",
                "This is not encrypted text Brulion can read."
            );
            self.queue_immediate(
                id,
                EncryptionEvent::FragmentOpened {
                    id,
                    session: 0,
                    text: String::new(),
                    error,
                },
            );
            return id;
        };
        if tries.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::FragmentOpened {
                    id,
                    session: 0,
                    text: String::new(),
                    error: String::new(),
                },
            );
            return id;
        }
        let payload = fragment[span.payload_from..span.payload_to].to_owned();
        self.queue_crypto(
            id,
            JobKind::OpenFragment {
                path: path.to_owned(),
                fragment: fragment.to_owned(),
                payload,
                version: span.version,
                tries,
                typed,
                remember,
            },
        );
        id
    }

    /// Re-encrypts an open fragment session under its password, hint, and visibility (v3).
    pub fn seal_fragment(
        &mut self,
        host: &mut dyn EncryptionHost,
        session: i32,
        plaintext: &str,
    ) -> i32 {
        let id = self.alloc_id();
        self.expired_now(host);
        let Some(entry) = self.fragments.get(&session) else {
            let error = tr!(
                "brulion::shell::WorkspaceEncryption",
                "The encrypted text was locked meanwhile. Open it again."
            );
            self.queue_immediate(
                id,
                EncryptionEvent::TextReady {
                    id,
                    text: String::new(),
                    error,
                },
            );
            return id;
        };
        let span = encrypted_fragment_at(&entry.fragment, 0, entry.fragment.len());
        let password = entry.password.clone();
        self.queue_crypto(
            id,
            JobKind::SealFragment {
                session,
                span,
                plaintext: plaintext.to_owned(),
                password,
            },
        );
        id
    }

    /// Re-encrypts an open fragment session under `new_password` and `hint`.
    pub fn change_fragment_password(
        &mut self,
        session: i32,
        plaintext: &str,
        new_password: &str,
        hint: &str,
    ) -> i32 {
        let id = self.alloc_id();
        let entry = self.fragments.get(&session);
        let error = if entry.is_none() {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "The encrypted text was locked meanwhile. Open it again."
            )
        } else if new_password.is_empty() {
            tr!("brulion::shell::WorkspaceEncryption", "Enter a password.")
        } else if !is_valid_encrypted_hint(hint) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "A hint cannot contain 🔐, 💡 or a line break."
            )
        } else {
            String::new()
        };
        if !error.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::TextReady {
                    id,
                    text: String::new(),
                    error,
                },
            );
            return id;
        }
        let entry = entry.expect("checked above");
        let hidden = encrypted_fragment_at(&entry.fragment, 0, entry.fragment.len())
            .is_none_or(|s| s.hidden);
        let path = entry.path.clone();
        self.queue_crypto(
            id,
            JobKind::ChangeFragmentPassword {
                session,
                path,
                plaintext: plaintext.to_owned(),
                password: SecureBytes::from_utf8(new_password),
                hint: hint.to_owned(),
                hidden,
            },
        );
        id
    }

    /// Creates a new encrypted fragment (hidden `%%…%%` or visible `🔐γ … 🔐`).
    pub fn encrypt_fragment(
        &mut self,
        path: &str,
        plaintext: &str,
        password: &str,
        hint: &str,
        hidden: bool,
        remember: bool,
    ) -> i32 {
        let id = self.alloc_id();
        let error = if password.is_empty() {
            tr!("brulion::shell::WorkspaceEncryption", "Enter a password.")
        } else if !is_valid_encrypted_hint(hint) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "A hint cannot contain 🔐, 💡 or a line break."
            )
        } else {
            String::new()
        };
        if !error.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::TextReady {
                    id,
                    text: String::new(),
                    error,
                },
            );
            return id;
        }
        self.queue_crypto(
            id,
            JobKind::EncryptFragment {
                path: path.to_owned(),
                plaintext: plaintext.to_owned(),
                password: SecureBytes::from_utf8(password),
                hint: hint.to_owned(),
                hidden,
                remember,
            },
        );
        id
    }

    /// Closes an open fragment session and forgets its session password.
    pub fn close_fragment(&mut self, session: i32) {
        if self.fragments.remove(&session).is_some() {
            self.update_unlocked();
        }
    }

    pub fn valid_hint(&self, hint: &str) -> bool {
        is_valid_encrypted_hint(hint)
    }

    // ---- Pages ----------------------------------------------------------------------------------

    pub fn is_encrypted_path(&self, path: &str) -> bool {
        is_encrypted_note_path(path)
    }

    /// Display name of a page (`"Sekrety/Sejf.mdenc"` → `"Sejf"`).
    pub fn page_name(&self, path: &str) -> String {
        let name = paths::page_title(path);
        if !self.is_encrypted_path(name) {
            return name.to_owned();
        }
        match name.rfind('.') {
            Some(dot) => name[..dot].to_owned(),
            None => name.to_owned(),
        }
    }

    /// Reads the unencrypted header of an encrypted page.
    pub fn page_info(&self, host: &mut dyn EncryptionHost, path: &str) -> PageInfo {
        let file = if self.is_encrypted_path(path) {
            host.read(path)
        } else {
            None
        };
        let Some(file) = file else {
            return PageInfo {
                ok: false,
                exists: false,
                error: tr!(
                    "brulion::shell::WorkspaceEncryption",
                    "The page does not exist."
                ),
                ..PageInfo::default()
            };
        };
        match read_note_file(&file) {
            Ok(note) => PageInfo {
                ok: true,
                exists: true,
                blank: note.blank,
                hint: note.hint,
                version: note.version,
                error: String::new(),
            },
            Err(failure) => PageInfo {
                ok: false,
                exists: true,
                error: self.error_for(failure),
                ..PageInfo::default()
            },
        }
    }

    /// Queues unlocking a `.mdenc` page with `password` (or remembered passwords if empty).
    pub fn unlock_page(
        &mut self,
        host: &mut dyn EncryptionHost,
        path: &str,
        password: &str,
        remember: bool,
    ) -> i32 {
        let id = self.alloc_id();
        self.expired_now(host);
        let file = if self.is_encrypted_path(path) {
            host.read(path)
        } else {
            None
        };
        let typed = !password.is_empty();
        let tries = if typed {
            vec![SecureBytes::from_utf8(password)]
        } else if self.remember && file.as_deref().is_some_and(|f| !f.is_empty()) {
            let now = self.now();
            self.keyring.candidates(path, now, 2)
        } else {
            Vec::new()
        };
        let Some(file) = file else {
            let error = tr!(
                "brulion::shell::WorkspaceEncryption",
                "The page does not exist."
            );
            self.queue_immediate(
                id,
                EncryptionEvent::PageUnlocked {
                    id,
                    ok: false,
                    error,
                },
            );
            return id;
        };
        if tries.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::PageUnlocked {
                    id,
                    ok: false,
                    error: String::new(),
                },
            );
            return id;
        }
        self.queue_crypto(
            id,
            JobKind::UnlockPage {
                path: path.to_owned(),
                file,
                tries,
                typed,
                remember,
            },
        );
        id
    }

    pub fn is_page_unlocked(&self, path: &str) -> bool {
        self.pages.contains_key(path)
    }

    /// Returns a mutable reference to an unlocked page's session (checking inactivity expiry).
    pub fn page_session_mut(
        &mut self,
        host: &mut dyn EncryptionHost,
        path: &str,
    ) -> Option<&mut PageSession> {
        if self.expired_now(host) {
            return None;
        }
        if !self.pages.contains_key(path) {
            return None;
        }
        self.used();
        self.pages.get_mut(path)
    }

    /// Like [`Self::page_session_mut`], taking a single save-and-wait callback so callers like
    /// [`crate::encryptedpagehost::EncryptedPageHost`] do not need two `&mut` borrows of the host.
    pub(crate) fn page_session_mut_with_flush(
        &mut self,
        path: &str,
        flush_editors: impl FnOnce(),
    ) -> Option<&mut PageSession> {
        if self.unlocked && self.now() - self.last_use >= self.timeout_ms() {
            self.lock_all_with(flush_editors);
            return None;
        }
        if !self.pages.contains_key(path) {
            return None;
        }
        self.used();
        self.pages.get_mut(path)
    }

    /// Read-only access to an unlocked page's session (for `holds_text`).
    pub fn page_session(&self, path: &str) -> Option<&PageSession> {
        if self.unlocked && self.now() - self.last_use >= self.timeout_ms() {
            return None;
        }
        self.pages.get(path)
    }

    /// Locks a single page now (editors save first while the key is still valid).
    pub fn lock_page(&mut self, host: &mut dyn EncryptionHost, path: &str) {
        if !self.pages.contains_key(path) {
            return;
        }
        self.events
            .push(EncryptionEvent::PageLocking(path.to_owned()));
        host.request_save_open_editors();
        host.wait_for_writes();
        self.pages.remove(path);
        self.events.push(EncryptionEvent::PageLocked {
            path: path.to_owned(),
            reason: String::new(),
        });
        self.update_unlocked();
    }

    /// Locks a page that was overwritten elsewhere under a different password.
    pub fn page_locked_out(&mut self, path: &str) {
        if self.pages.remove(path).is_none() {
            return;
        }
        let reason = tr!(
            "brulion::shell::WorkspaceEncryption",
            "This encrypted page was changed elsewhere under another password. Unlock it again with that password."
        );
        self.events.push(EncryptionEvent::PageLocked {
            path: path.to_owned(),
            reason,
        });
        self.update_unlocked();
    }

    /// Target `.mdenc` path for encrypting `path` (`""` if not Markdown or already taken).
    pub fn encrypted_path_for(&self, host: &mut dyn EncryptionHost, path: &str) -> String {
        if !paths::is_markdown(path) || !host.is_open() {
            return String::new();
        }
        let out = with_extension(path, ENCRYPTED_NOTE_EXTENSION);
        let existing = host.existing_case(&out);
        if host.exists(&existing) {
            String::new()
        } else {
            out
        }
    }

    /// Target `.md` path for decrypting `path` (`""` if not encrypted or already taken).
    pub fn decrypted_path_for(&self, host: &mut dyn EncryptionHost, path: &str) -> String {
        if !self.is_encrypted_path(path) || !host.is_open() {
            return String::new();
        }
        let out = with_extension(path, "md");
        let existing = host.existing_case(&out);
        if host.exists(&existing) {
            String::new()
        } else {
            out
        }
    }

    /// Converts a Markdown page into an encrypted `.mdenc` page (written in place, then renamed).
    pub fn encrypt_page(
        &mut self,
        host: &mut dyn EncryptionHost,
        path: &str,
        password: &str,
        hint: &str,
        delete_history: bool,
    ) -> i32 {
        let id = self.alloc_id();
        let target = self.encrypted_path_for(host, path);
        let error = if !host.is_open() || !host.exists(path) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "The page does not exist."
            )
        } else if target.is_empty() {
            if paths::is_markdown(path) {
                let candidate = with_extension(path, "mdenc");
                tr!(
                    "brulion::shell::WorkspaceEncryption",
                    "“%1” exists already.",
                    paths::basename(&candidate)
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceEncryption",
                    "Only a Markdown page can be encrypted."
                )
            }
        } else if password.is_empty() {
            tr!("brulion::shell::WorkspaceEncryption", "Enter a password.")
        } else if !is_valid_encrypted_hint(hint) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "A hint cannot contain 🔐, 💡 or a line break."
            )
        } else {
            String::new()
        };
        if !error.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error,
                },
            );
            return id;
        }
        host.request_save_open_editors();
        host.wait_for_writes();
        let text = host.read(path).unwrap_or_default();
        self.queue_crypto(
            id,
            JobKind::EncryptPage {
                path: path.to_owned(),
                text,
                password: SecureBytes::from_utf8(password),
                hint: hint.to_owned(),
                delete_history,
            },
        );
        id
    }

    /// Permanently decrypts an unlocked `.mdenc` page back to `.md`.
    pub fn decrypt_page(&mut self, host: &mut dyn EncryptionHost, path: &str) -> i32 {
        let id = self.alloc_id();
        let target = self.decrypted_path_for(host, path);
        let error = if !self.pages.contains_key(path) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "Unlock the page first."
            )
        } else if target.is_empty() {
            let candidate = with_extension(path, "md");
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "“%1” exists already.",
                paths::basename(&candidate)
            )
        } else {
            String::new()
        };
        if !error.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error,
                },
            );
            return id;
        }
        host.request_save_open_editors();
        host.wait_for_writes();
        let session = self.pages.get(path).cloned().expect("checked above");
        let file = host.read(path).unwrap_or_default();
        let mut note = open_note_with_key(&file, &session.key);
        if !note.ok() {
            note = open_note(&file, &session.password, None);
        }
        if let Some(failure) = note.failure {
            let err = self.error_for(failure);
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error: err,
                },
            );
            return id;
        }
        self.events
            .push(EncryptionEvent::PageLocking(path.to_owned()));
        host.request_save_open_editors();
        host.wait_for_writes();
        self.pages.remove(path);
        let Some(moved) = host.relocate(path, &target) else {
            self.pages.insert(path.to_owned(), session);
            let error = tr!(
                "brulion::shell::WorkspaceEncryption",
                "The page could not be renamed to a Markdown page."
            );
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error,
                },
            );
            return id;
        };
        let written = host.write_if_unchanged(&moved, &note.text, &file);
        drop(note);
        self.events.push(EncryptionEvent::PageLocked {
            path: path.to_owned(),
            reason: String::new(),
        });
        self.update_unlocked();
        if written == PageWriteResult::Written {
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: moved,
                    error: String::new(),
                },
            );
        } else {
            let error = tr!(
                "brulion::shell::WorkspaceEncryption",
                "The page was renamed but its text could not be written: it is still encrypted."
            );
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error,
                },
            );
        }
        id
    }

    /// Changes the password and hint of an unlocked `.mdenc` page.
    pub fn change_page_password(
        &mut self,
        host: &mut dyn EncryptionHost,
        path: &str,
        new_password: &str,
        hint: &str,
        delete_history: bool,
    ) -> i32 {
        let id = self.alloc_id();
        let error = if !self.pages.contains_key(path) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "Unlock the page first."
            )
        } else if new_password.is_empty() {
            tr!("brulion::shell::WorkspaceEncryption", "Enter a password.")
        } else if !is_valid_encrypted_hint(hint) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "A hint cannot contain 🔐, 💡 or a line break."
            )
        } else {
            String::new()
        };
        if !error.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error,
                },
            );
            return id;
        }
        host.request_save_open_editors();
        host.wait_for_writes();
        self.queue_crypto(
            id,
            JobKind::ChangePagePassword {
                path: path.to_owned(),
                password: SecureBytes::from_utf8(new_password),
                hint: hint.to_owned(),
                delete_history,
            },
        );
        id
    }

    /// Creates a new empty encrypted `.mdenc` page and leaves it unlocked.
    pub fn create_page(
        &mut self,
        host: &dyn EncryptionHost,
        title: &str,
        folder: &str,
        password: &str,
        hint: &str,
    ) -> i32 {
        let id = self.alloc_id();
        let name = paths::sanitize_file_name(title.trim());
        let error = if !host.is_open() {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "No notebook is open."
            )
        } else if name.is_empty() {
            tr!("brulion::shell::WorkspaceEncryption", "Enter a name.")
        } else if password.is_empty() {
            tr!("brulion::shell::WorkspaceEncryption", "Enter a password.")
        } else if !is_valid_encrypted_hint(hint) {
            tr!(
                "brulion::shell::WorkspaceEncryption",
                "A hint cannot contain 🔐, 💡 or a line break."
            )
        } else {
            String::new()
        };
        if !error.is_empty() {
            self.queue_immediate(
                id,
                EncryptionEvent::PageConverted {
                    id,
                    path: String::new(),
                    error,
                },
            );
            return id;
        }
        let base_raw = if folder.is_empty() {
            host.new_pages_folder()
        } else {
            folder.to_owned()
        };
        let base = paths::normalize(&base_raw);
        self.queue_crypto(
            id,
            JobKind::CreatePage {
                base,
                name,
                password: SecureBytes::from_utf8(password),
                hint: hint.to_owned(),
            },
        );
        id
    }

    // ---- Session lifecycle ----------------------------------------------------------------------

    /// Locks every open page (saving editors first) and wipes all passwords.
    pub fn lock_all(&mut self, host: &mut dyn EncryptionHost) {
        self.lock_all_with(|| {
            host.request_save_open_editors();
            host.wait_for_writes();
        });
    }

    fn lock_all_with(&mut self, flush_editors: impl FnOnce()) {
        let mut pages: Vec<String> = self.pages.keys().cloned().collect();
        pages.sort();
        for path in &pages {
            self.events.push(EncryptionEvent::PageLocking(path.clone()));
        }
        if !pages.is_empty() {
            flush_editors();
        }
        self.pages.clear();
        self.keyring.clear();
        self.fragments.clear();
        for path in pages {
            self.events.push(EncryptionEvent::PageLocked {
                path,
                reason: String::new(),
            });
        }
        self.events.push(EncryptionEvent::AllLocked);
        self.update_unlocked();
    }

    /// Resets session state on notebook open/close without waiting for writes.
    pub fn reset(&mut self) {
        self.pages.clear();
        self.keyring.clear();
        self.fragments.clear();
        self.events.push(EncryptionEvent::AllLocked);
        self.update_unlocked();
    }

    /// Updates inactivity timer on user activity inside unlocked content.
    pub fn touch(&mut self, host: &mut dyn EncryptionHost) {
        if self.unlocked && !self.expired_now(host) {
            self.used();
        }
    }

    /// Follows a page or folder rename for open page sessions and the keyring.
    pub fn on_path_renamed(&mut self, old_path: &str, new_path: &str) {
        self.keyring.renamed(old_path, new_path);
        let folder = format!("{old_path}/");
        let old_keys: Vec<String> = self
            .pages
            .keys()
            .filter(|k| k.as_str() == old_path || k.starts_with(&folder))
            .cloned()
            .collect();
        let mut moved = Vec::new();
        for key in old_keys {
            if let Some(session) = self.pages.remove(&key) {
                let to = if key == old_path {
                    new_path.to_owned()
                } else {
                    format!("{new_path}/{}", &key[folder.len()..])
                };
                if self.is_encrypted_path(&to) {
                    moved.push((to, session));
                }
            }
        }
        for (to, session) in moved {
            self.pages.insert(to, session);
        }
        self.update_unlocked();
    }

    /// Copies sensitive decrypted text to the clipboard via the host.
    pub fn copy_secret(&self, host: &mut dyn EncryptionHost, text: &str) -> bool {
        host.copy_sensitive_text(text)
    }

    // ---- Job queue & events ---------------------------------------------------------------------

    /// Takes queued background jobs to execute on worker threads or inline.
    pub fn take_jobs(&mut self) -> Vec<EncryptionJob> {
        std::mem::take(&mut self.jobs)
    }

    /// Applies a finished [`EncryptionJobResult`] on the main thread.
    pub fn finish_job(&mut self, host: &mut dyn EncryptionHost, result: EncryptionJobResult) {
        if result.counts_as_busy {
            self.busy = (self.busy - 1).max(0);
            if self.busy == 0 {
                self.events.push(EncryptionEvent::BusyChanged);
            }
        }
        let id = result.id;
        match result.kind {
            JobResultKind::Immediate(event) => self.events.push(event),
            JobResultKind::OpenFragment {
                path,
                fragment,
                plain,
                password,
                typed,
                remember,
            } => match plain {
                Err(failure) => {
                    let silent = !typed && failure == Failure::WrongPassword;
                    let error = if silent {
                        String::new()
                    } else {
                        self.error_for(failure)
                    };
                    self.events.push(EncryptionEvent::FragmentOpened {
                        id,
                        session: 0,
                        text: String::new(),
                        error,
                    });
                }
                Ok(plain_text) => {
                    let session = self.alloc_id();
                    if remember && self.remember {
                        let now = self.now();
                        self.keyring.remember(&path, &password, now);
                    }
                    self.fragments.insert(
                        session,
                        FragmentSession {
                            path,
                            fragment,
                            password,
                        },
                    );
                    self.used();
                    let text = (*plain_text).clone();
                    drop(plain_text);
                    self.events.push(EncryptionEvent::FragmentOpened {
                        id,
                        session,
                        text,
                        error: String::new(),
                    });
                }
            },
            JobResultKind::SealFragment { session, out } => match out {
                None => {
                    let error = tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "The encrypted text could not be saved."
                    );
                    self.events.push(EncryptionEvent::TextReady {
                        id,
                        text: String::new(),
                        error,
                    });
                }
                Some(sealed) => {
                    if let Some(entry) = self.fragments.get_mut(&session) {
                        entry.fragment.clone_from(&sealed);
                    }
                    self.used();
                    self.events.push(EncryptionEvent::TextReady {
                        id,
                        text: sealed,
                        error: String::new(),
                    });
                }
            },
            JobResultKind::ChangeFragmentPassword {
                session,
                path,
                password,
                out,
            } => {
                let text = out.unwrap_or_default();
                if let Some(entry) = self.fragments.get_mut(&session) {
                    entry.fragment.clone_from(&text);
                    entry.password = password.clone();
                }
                if self.remember {
                    let now = self.now();
                    self.keyring.remember(&path, &password, now);
                }
                self.used();
                let error = if text.is_empty() {
                    tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "The encrypted text could not be saved."
                    )
                } else {
                    String::new()
                };
                self.events
                    .push(EncryptionEvent::TextReady { id, text, error });
            }
            JobResultKind::EncryptFragment {
                path,
                password,
                remember,
                out,
            } => {
                let text = out.unwrap_or_default();
                if remember && self.remember {
                    let now = self.now();
                    self.keyring.remember(&path, &password, now);
                }
                self.used();
                let error = if text.is_empty() {
                    tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "The encrypted text could not be saved."
                    )
                } else {
                    String::new()
                };
                self.events
                    .push(EncryptionEvent::TextReady { id, text, error });
            }
            JobResultKind::UnlockPage {
                path,
                file,
                note,
                password,
                typed,
                remember,
            } => {
                if let Some(failure) = note.failure {
                    let silent = !typed && failure == Failure::WrongPassword;
                    let error = if silent {
                        String::new()
                    } else {
                        self.error_for(failure)
                    };
                    self.events.push(EncryptionEvent::PageUnlocked {
                        id,
                        ok: false,
                        error,
                    });
                    return;
                }
                if remember && self.remember {
                    let now = self.now();
                    self.keyring.remember(&path, &password, now);
                }
                self.pages.insert(
                    path,
                    PageSession {
                        key: note.key,
                        password,
                        hint: note.hint,
                        last_file: file,
                        last_text: note.text,
                        foreign: false,
                    },
                );
                self.used();
                self.events.push(EncryptionEvent::PageUnlocked {
                    id,
                    ok: true,
                    error: String::new(),
                });
            }
            JobResultKind::EncryptPage {
                path,
                text,
                password,
                hint,
                delete_history,
                key,
                file,
            } => {
                let written = host.write_if_unchanged(&path, &file, &text);
                if written != PageWriteResult::Written {
                    let error = if written == PageWriteResult::Changed {
                        tr!(
                            "brulion::shell::WorkspaceEncryption",
                            "The page changed meanwhile. Try again."
                        )
                    } else {
                        tr!(
                            "brulion::shell::WorkspaceEncryption",
                            "The encrypted page could not be written."
                        )
                    };
                    self.events.push(EncryptionEvent::PageConverted {
                        id,
                        path: String::new(),
                        error,
                    });
                    return;
                }
                let target = self.encrypted_path_for(host, &path);
                let moved = if target.is_empty() {
                    None
                } else {
                    host.relocate(&path, &target)
                };
                let Some(moved) = moved else {
                    host.write_if_unchanged(&path, &text, &file);
                    let error = tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "The page could not be renamed to an encrypted page."
                    );
                    self.events.push(EncryptionEvent::PageConverted {
                        id,
                        path: String::new(),
                        error,
                    });
                    return;
                };
                if delete_history {
                    host.remove_history(&moved);
                }
                host.save_index_cache_if_dirty();
                if self.remember {
                    let now = self.now();
                    self.keyring.remember(&moved, &password, now);
                }
                self.pages.insert(
                    moved.clone(),
                    PageSession {
                        key,
                        password,
                        hint,
                        last_file: file,
                        last_text: Plaintext::from(text),
                        foreign: false,
                    },
                );
                self.used();
                self.events.push(EncryptionEvent::PageConverted {
                    id,
                    path: moved,
                    error: String::new(),
                });
            }
            JobResultKind::ChangePagePassword {
                path,
                password,
                hint,
                delete_history,
                key,
            } => {
                let Some((last_text, last_file)) = self
                    .pages
                    .get(&path)
                    .map(|s| ((*s.last_text).clone(), s.last_file.clone()))
                else {
                    let error = tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "The page was locked meanwhile. Unlock it again."
                    );
                    self.events.push(EncryptionEvent::PageConverted {
                        id,
                        path: String::new(),
                        error,
                    });
                    return;
                };
                let file =
                    write_note_file_with_key(&last_text, &key, &hint, None).unwrap_or_default();
                let written = host.write_if_unchanged(&path, &file, &last_file);
                if written != PageWriteResult::Written {
                    let error = tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "The page changed meanwhile. Try again."
                    );
                    self.events.push(EncryptionEvent::PageConverted {
                        id,
                        path: String::new(),
                        error,
                    });
                    return;
                }
                if let Some(session) = self.pages.get_mut(&path) {
                    session.key = key;
                    session.password = password.clone();
                    session.hint = hint;
                    session.last_file = file;
                }
                if delete_history {
                    host.remove_history(&path);
                }
                self.keyring.forget(&path);
                if self.remember {
                    let now = self.now();
                    self.keyring.remember(&path, &password, now);
                }
                self.used();
                self.events.push(EncryptionEvent::PageConverted {
                    id,
                    path,
                    error: String::new(),
                });
            }
            JobResultKind::CreatePage {
                base,
                name,
                password,
                hint,
                key,
                file,
            } => {
                if !host.is_open() {
                    let error = tr!(
                        "brulion::shell::WorkspaceEncryption",
                        "No notebook is open."
                    );
                    self.events.push(EncryptionEvent::PageConverted {
                        id,
                        path: String::new(),
                        error,
                    });
                    return;
                }
                let wanted = paths::join(&base, &format!("{name}.{ENCRYPTED_NOTE_EXTENSION}"));
                let unique = paths::unique_path(&wanted, |p| {
                    let c = host.existing_case(p);
                    host.exists(&c)
                });
                let created = match host.create_binary(&unique, file.as_bytes()) {
                    Ok(created) => created,
                    Err(err) => {
                        let error = tr!(
                            "brulion::shell::WorkspaceEncryption",
                            "Could not create the page: %1",
                            err
                        );
                        self.events.push(EncryptionEvent::PageConverted {
                            id,
                            path: String::new(),
                            error,
                        });
                        return;
                    }
                };
                if self.remember {
                    let now = self.now();
                    self.keyring.remember(&created, &password, now);
                }
                self.pages.insert(
                    created.clone(),
                    PageSession {
                        key,
                        password,
                        hint,
                        last_file: file,
                        last_text: Plaintext::default(),
                        foreign: false,
                    },
                );
                self.used();
                self.events.push(EncryptionEvent::PageConverted {
                    id,
                    path: created,
                    error: String::new(),
                });
            }
        }
    }

    /// Runs all currently queued jobs synchronously on the calling thread (for tests or
    /// single-threaded hosts).
    pub fn run_pending_sync(&mut self, host: &mut dyn EncryptionHost) {
        while !self.jobs.is_empty() {
            let batch = self.take_jobs();
            for job in batch {
                let res = job.run();
                self.finish_job(host, res);
            }
        }
    }

    /// Drains pending events since the last call.
    pub fn take_events(&mut self) -> Vec<EncryptionEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- internals ------------------------------------------------------------------------------

    fn alloc_id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        id
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn timeout_ms(&self) -> i64 {
        i64::from(self.lock_minutes) * 60 * 1000
    }

    fn queue_immediate(&mut self, id: i32, event: EncryptionEvent) {
        self.jobs.push(EncryptionJob {
            id,
            counts_as_busy: false,
            kind: JobKind::Immediate(event),
        });
    }

    fn queue_crypto(&mut self, id: i32, kind: JobKind) {
        self.busy += 1;
        if self.busy == 1 {
            self.events.push(EncryptionEvent::BusyChanged);
        }
        self.jobs.push(EncryptionJob {
            id,
            counts_as_busy: true,
            kind,
        });
    }

    fn update_unlocked(&mut self) {
        let now_unlocked =
            !self.keyring.is_empty() || !self.pages.is_empty() || !self.fragments.is_empty();
        if now_unlocked != self.unlocked {
            self.unlocked = now_unlocked;
            self.events.push(EncryptionEvent::UnlockedChanged);
        }
        self.schedule_expiry();
    }

    fn used(&mut self) {
        self.last_use = self.now();
        self.keyring.touch(self.last_use);
        self.update_unlocked();
    }

    fn expired_now(&mut self, host: &mut dyn EncryptionHost) -> bool {
        if !self.unlocked || self.now() - self.last_use < self.timeout_ms() {
            return false;
        }
        self.lock_all(host);
        true
    }

    fn schedule_expiry(&mut self) {
        if !self.unlocked {
            self.expiry_due_ms = None;
            return;
        }
        let left = self.last_use + self.timeout_ms() - self.now();
        self.expiry_due_ms = Some(left.clamp(1000, 24 * 3600 * 1000));
    }

    fn error_for(&self, failure: Failure) -> String {
        match failure {
            Failure::WrongPassword => tr!("brulion::shell::WorkspaceEncryption", "Wrong password."),
            Failure::Malformed => tr!(
                "brulion::shell::WorkspaceEncryption",
                "The encrypted text is damaged and cannot be read."
            ),
            Failure::Unsupported => tr!(
                "brulion::shell::WorkspaceEncryption",
                "This encrypted text uses a format this version of Brulion does not know."
            ),
            Failure::TooLarge => tr!(
                "brulion::shell::WorkspaceEncryption",
                "The encrypted text is too large to open."
            ),
        }
    }
}
