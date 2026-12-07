//! What a brulion:// address may do without asking (`policy.h`, docs/UI.md "Automation",
//! "Safety"). Any web page, any app and any program on the device can fire such an address — so:
//!
//! * opening (a page, a day, a view, search, the capture dialog) is always allowed: it changes
//!   nothing (a link never creates a page by opening it);
//! * writing (new, append, prepend, task, capture with text) and running an extension's command
//!   need the notebook's automation key in the address (`key=…`: one random key per notebook and
//!   device, never in the notebook's files, so it does not travel with a sync) — or, without it,
//!   the user's "Write" in a dialog that shows what would be written where (policy Ask, the
//!   default). Policy Key refuses writing without the key, policy Off makes every address do
//!   nothing;
//! * a wrong key is refused whatever the address asks (the caller hears why);
//! * nothing ever overwrites or deletes: writes add a block or create a page whose name is free;
//!   extension commands run only for extensions approved on this device.
//!
//! The x-callback addresses and Android's result broadcast are used only for a request with a
//! valid key: otherwise a web page could learn from them which pages exist.

use std::io::Read;
use std::path::Path;

use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::unicode::to_lower;

use crate::qt::trimmed;
use crate::uri::{Action, Request};

/// What an action does to the notebook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Access {
    /// Shows something (open, daily, search, view, capture without text).
    #[default]
    Open,
    /// Adds to a page or creates one (new, append, prepend, task, capture with text).
    Write,
    /// Runs an approved extension's command (which may write).
    Run,
}

/// What `request` does to the notebook.
pub fn access_of(request: &Request) -> Access {
    match request.action {
        Action::Open
        | Action::Daily
        | Action::Search
        | Action::View
        | Action::Pair
        | Action::Chat => Access::Open,
        Action::Capture => {
            if trimmed(&request.value(&["text"])).is_empty() {
                Access::Open
            } else {
                Access::Write
            }
        }
        Action::New | Action::Append | Action::Prepend | Action::Task => Access::Write,
        Action::Run => Access::Run,
    }
}

/// "open", "write", "run".
pub fn access_name(access: Access) -> &'static str {
    match access {
        Access::Open => "open",
        Access::Write => "write",
        Access::Run => "run",
    }
}

/// The device's setting for addresses without a valid key ("automation/links").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkPolicy {
    /// Writing asks first (default).
    #[default]
    Ask,
    /// Writing only with the key.
    Key,
    /// Addresses do nothing.
    Off,
}

/// The policy when a setting names none.
pub const DEFAULT_POLICY: LinkPolicy = LinkPolicy::Ask;

/// "ask", "key", "off".
pub fn policy_name(policy: LinkPolicy) -> &'static str {
    match policy {
        LinkPolicy::Ask => "ask",
        LinkPolicy::Key => "key",
        LinkPolicy::Off => "off",
    }
}

/// The policy a setting's value names; [`DEFAULT_POLICY`] for anything else.
pub fn policy_from_name(name: &str) -> LinkPolicy {
    let n = trimmed(name);
    if brulion_qt::eq_ignoring_case(n, "key") {
        LinkPolicy::Key
    } else if brulion_qt::eq_ignoring_case(n, "off") {
        LinkPolicy::Off
    } else {
        DEFAULT_POLICY
    }
}

/// The key an address carries, compared with the notebook's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    /// No key in the address.
    None,
    /// The notebook's key.
    Valid,
    /// A key that is not the notebook's (or the notebook has none).
    Wrong,
}

/// [`key_matches`] as a [`KeyState`] ("" given: `None`).
pub fn key_state(given: &str, stored: &str) -> KeyState {
    if trimmed(given).is_empty() {
        KeyState::None
    } else if key_matches(given, stored) {
        KeyState::Valid
    } else {
        KeyState::Wrong
    }
}

/// What to do with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Do it now.
    Allow,
    /// Show what it would do and wait for the user's "Write".
    Confirm,
    /// Do nothing ([`Verdict::error`] says why).
    Refuse,
}

/// [`decide`]'s answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub decision: Decision,
    /// Why it was refused: "links_off" (policy Off), "key_required" (writing without the key
    /// under policy Key, or where nobody can be asked), "wrong_key"; "" otherwise.
    pub error: String,
}

/// What to do with a request of `access` under `policy` with `key`. `can_ask`: a dialog can be
/// shown (the app's window; not Android's background run or a broadcast) — without it a write
/// without the key is refused.
pub fn decide(access: Access, policy: LinkPolicy, key: KeyState, can_ask: bool) -> Verdict {
    let refuse = |error: &str| Verdict {
        decision: Decision::Refuse,
        error: error.to_owned(),
    };
    if policy == LinkPolicy::Off {
        return refuse("links_off");
    }
    if key == KeyState::Wrong {
        return refuse("wrong_key");
    }
    if access == Access::Open || key == KeyState::Valid {
        return Verdict {
            decision: Decision::Allow,
            error: String::new(),
        };
    }
    if policy == LinkPolicy::Ask && can_ask {
        return Verdict {
            decision: Decision::Confirm,
            error: String::new(),
        };
    }
    refuse("key_required")
}

/// The x-callback addresses (and Android's result broadcast) may be used: only with a valid key.
pub fn may_call_back(key: KeyState) -> bool {
    key == KeyState::Valid
}

/// A new random key: 32 characters of [a-z2-7] (from the system's generator).
pub fn generate_key() -> String {
    brulion_util::strings::random_text("abcdefghijklmnopqrstuvwxyz234567", 32)
}

/// `given` is `stored` (both non-empty), compared in constant time; letter case and spaces around
/// count as typos and are ignored.
pub fn key_matches(raw_given: &str, raw_stored: &str) -> bool {
    let given: Vec<u16> = to_lower(trimmed(raw_given)).encode_utf16().collect();
    let stored: Vec<u16> = to_lower(trimmed(raw_stored)).encode_utf16().collect();
    if given.is_empty() || stored.is_empty() {
        return false;
    }
    // Constant time over the stored key's length: the time says nothing about how much matched.
    let mut diff: u16 = u16::from(given.len() != stored.len());
    for (i, unit) in stored.iter().enumerate() {
        diff |= unit ^ given.get(i).copied().unwrap_or(0xffff);
    }
    diff == 0
}

/// The most of a key file that is read: it is a few hundred bytes; never read a planted giant.
const MAX_KEY_FILE: u64 = 1024 * 1024;

/// The device's automation keys, one per notebook: a JSON file `{"<Vault::id()>": "<key>"}` with
/// owner-only permissions in the app's data folder (`secrets/automation-keys.json`, next to the
/// other secrets). The app shows, creates and renews them (Settings → Automation); brulion-cli
/// reads them for `uri build --with-key`, Android's background run to check a request.
#[derive(Debug, Clone)]
pub struct KeyStore {
    file: String,
    error: String,
}

impl KeyStore {
    pub fn new(file: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            error: String::new(),
        }
    }

    /// "<appDataDir>/secrets/automation-keys.json".
    pub fn file_in(app_data_dir: &str) -> String {
        brulion_qt::clean_path(&format!("{app_data_dir}/secrets/automation-keys.json"))
    }

    pub fn file(&self) -> &str {
        &self.file
    }

    /// The notebook's key, "" when it has none (or the file cannot be read).
    pub fn key(&self, vault_id: &str) -> String {
        if vault_id.is_empty() {
            return String::new();
        }
        let keys = read_keys(&self.file);
        let key = keys
            .get(vault_id)
            .and_then(Value::as_str)
            .map(|k| trimmed(k).to_owned())
            .unwrap_or_default();
        // A damaged entry is no key (it would be guessable).
        if brulion_util::strings::utf16_len(&key) >= 16 {
            key
        } else {
            String::new()
        }
    }

    /// The notebook's key, made now when it has none; "" (and [`Self::error`]) when it cannot be
    /// saved.
    pub fn ensure_key(&mut self, vault_id: &str) -> String {
        let existing = self.key(vault_id);
        if !existing.is_empty() {
            self.error.clear();
            return existing;
        }
        self.renew(vault_id)
    }

    /// A new key for the notebook (the old one stops working); "" (and [`Self::error`]) on
    /// failure.
    pub fn renew(&mut self, vault_id: &str) -> String {
        let fresh = generate_key();
        if self.save(vault_id, &fresh) {
            fresh
        } else {
            String::new()
        }
    }

    /// The notebook has no key any more.
    pub fn remove(&mut self, vault_id: &str) -> bool {
        self.save(vault_id, "")
    }

    /// Why the last change failed ("" after a success).
    pub fn error(&self) -> &str {
        &self.error
    }

    fn save(&mut self, vault_id: &str, key: &str) -> bool {
        self.error.clear();
        if vault_id.is_empty() {
            self.error = "no notebook".into();
            return false;
        }
        let mut keys = read_keys(&self.file);
        if key.is_empty() {
            if !keys.contains_key(vault_id) {
                return true;
            }
            keys.remove(vault_id);
        } else {
            keys.insert(vault_id, key);
        }
        let folder = Path::new(&self.file)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        if let Err(e) = std::fs::create_dir_all(&folder) {
            self.error = format!("cannot create {} ({e})", folder.display());
            return false;
        }
        set_owner_only(&folder, true);
        let text = to_json(&Value::Object(keys), JsonFormat::Indented);
        if let Err(e) = write_private(&self.file, text.as_bytes()) {
            self.error = e.to_string();
            return false;
        }
        true
    }
}

/// The keys file's object ({} when it is missing, damaged or not an object).
fn read_keys(file: &str) -> Object {
    let Ok(f) = std::fs::File::open(file) else {
        return Object::new();
    };
    let mut bytes = Vec::new();
    if f.take(MAX_KEY_FILE).read_to_end(&mut bytes).is_err() {
        return Object::new();
    }
    match parse(&bytes) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

/// Owner-only permissions (Unix modes; on Windows the user's profile keeps others out).
fn set_owner_only(path: &Path, folder: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if folder { 0o700 } else { 0o600 };
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    }
    #[cfg(not(unix))]
    {
        let _ = (path, folder);
    }
}

/// `QSaveFile`: the bytes go to a file next to the target (owner-only from the start) that
/// replaces it when complete.
fn write_private(file: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temp = format!("{file}.{}.tmp", std::process::id());
    let result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut out = options.open(&temp)?;
        out.write_all(bytes)?;
        out.sync_all()?;
        drop(out);
        std::fs::rename(&temp, file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
        return result;
    }
    set_owner_only(Path::new(file), false);
    Ok(())
}
