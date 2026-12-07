//! `tst_automation_policy`: what a brulion:// address may do — opening always, writing and
//! running with the notebook's key or after the user's "Write" (never where nobody can be asked),
//! a wrong key and policy Off refused; callbacks only with the key; keys random, compared in
//! constant time and kept per notebook in an owner-only file that survives damage.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use brulion_automation::{
    Access, DEFAULT_POLICY, Decision, KeyState, KeyStore, LinkPolicy, access_name, access_of,
    decide, generate_key, key_matches, key_state, may_call_back, parse_uri, policy_from_name,
    policy_name,
};
use proptest::prelude::*;

/// A fresh folder (removed when dropped).
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "brulion-automation-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        TempDir(dir)
    }

    fn path(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn access() {
    let rows = [
        ("open", "brulion://open?page=Dom", "open"),
        ("daily", "brulion://daily", "open"),
        ("search", "brulion://search?q=x", "open"),
        ("view", "brulion://view?name=calendar", "open"),
        ("capture dialog", "brulion://capture", "open"),
        (
            "capture dialog, blank text",
            "brulion://capture?text=%20%0A",
            "open",
        ),
        ("capture text", "brulion://capture?text=Mleko", "write"),
        ("append", "brulion://append?text=a", "write"),
        ("prepend", "brulion://prepend?text=a", "write"),
        ("task", "brulion://task?text=a", "write"),
        ("new", "brulion://new?title=a", "write"),
        ("run", "brulion://run?extension=a&command=b", "run"),
    ];
    for (name, uri, expected) in rows {
        let request = parse_uri(uri).request.expect("an address");
        assert_eq!(access_name(access_of(&request)), expected, "{name}");
    }
}

#[test]
fn decides() {
    use Access::{Open, Run, Write};
    use Decision::{Allow, Confirm, Refuse};
    use KeyState::{None as NoKey, Valid, Wrong};
    use LinkPolicy::{Ask, Key as KeyOnly, Off};
    type Row = (
        &'static str,
        Access,
        LinkPolicy,
        KeyState,
        bool,
        Decision,
        &'static str,
    );
    let rows: Vec<Row> = vec![
        ("open, no key", Open, Ask, NoKey, true, Allow, ""),
        ("open, policy key", Open, KeyOnly, NoKey, false, Allow, ""),
        (
            "open, wrong key",
            Open,
            Ask,
            Wrong,
            true,
            Refuse,
            "wrong_key",
        ),
        ("open, off", Open, Off, NoKey, true, Refuse, "links_off"),
        ("write, no key: asks", Write, Ask, NoKey, true, Confirm, ""),
        (
            "write, no key, nobody to ask",
            Write,
            Ask,
            NoKey,
            false,
            Refuse,
            "key_required",
        ),
        ("write, key", Write, Ask, Valid, false, Allow, ""),
        (
            "write, wrong key",
            Write,
            Ask,
            Wrong,
            true,
            Refuse,
            "wrong_key",
        ),
        (
            "write, policy key",
            Write,
            KeyOnly,
            NoKey,
            true,
            Refuse,
            "key_required",
        ),
        (
            "write, policy key, key",
            Write,
            KeyOnly,
            Valid,
            true,
            Allow,
            "",
        ),
        (
            "write, off, key",
            Write,
            Off,
            Valid,
            true,
            Refuse,
            "links_off",
        ),
        ("run, no key: asks", Run, Ask, NoKey, true, Confirm, ""),
        ("run, key", Run, Ask, Valid, true, Allow, ""),
        (
            "run, policy key",
            Run,
            KeyOnly,
            NoKey,
            true,
            Refuse,
            "key_required",
        ),
    ];
    for (name, access, policy, key, can_ask, decision, error) in rows {
        let v = decide(access, policy, key, can_ask);
        assert_eq!(v.decision, decision, "{name}");
        assert_eq!(v.error, error, "{name}");
    }
}

#[test]
fn callbacks_only_with_the_key() {
    assert!(may_call_back(KeyState::Valid));
    assert!(!may_call_back(KeyState::None));
    assert!(!may_call_back(KeyState::Wrong));
}

#[test]
fn policy_names() {
    for p in [LinkPolicy::Ask, LinkPolicy::Key, LinkPolicy::Off] {
        assert_eq!(policy_from_name(policy_name(p)), p);
    }
    assert_eq!(policy_from_name("OFF"), LinkPolicy::Off);
    assert_eq!(policy_from_name("whatever"), DEFAULT_POLICY);
    assert_eq!(policy_from_name(""), LinkPolicy::Ask);
}

#[test]
fn keys() {
    let mut seen = HashSet::new();
    for _ in 0..200 {
        let key = generate_key();
        assert_eq!(key.chars().count(), 32);
        assert!(
            key.chars()
                .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c))
        );
        assert!(seen.insert(key));
    }
}

#[test]
fn key_matching() {
    let key = "abcdefghijklmnopqrstuvwxyz234567";
    let rows: Vec<(&str, String, String, bool)> = vec![
        ("same", key.into(), key.into(), true),
        (
            "capitals and spaces",
            format!("  {} ", key.to_uppercase()),
            key.into(),
            true,
        ),
        ("shorter", key[..31].into(), key.into(), false),
        ("longer", format!("{key}a"), key.into(), false),
        (
            "one character",
            format!("b{}", &key[1..]),
            key.into(),
            false,
        ),
        ("empty given", String::new(), key.into(), false),
        ("no stored key", key.into(), String::new(), false),
        ("both empty", String::new(), String::new(), false),
        ("Polish letters", "zażółć".into(), "zażółć".into(), true),
    ];
    for (name, given, stored, matches) in rows {
        assert_eq!(key_matches(&given, &stored), matches, "{name}");
        let expected = if given.trim().is_empty() {
            KeyState::None
        } else if matches {
            KeyState::Valid
        } else {
            KeyState::Wrong
        };
        assert_eq!(key_state(&given, &stored), expected, "{name}");
    }
}

#[test]
fn key_store() {
    let dir = TempDir::new();
    let file = KeyStore::file_in(&dir.path());
    assert_eq!(file, format!("{}/secrets/automation-keys.json", dir.path()));
    let mut store = KeyStore::new(file.clone());
    assert_eq!(store.key("vault1"), "");
    let first = store.ensure_key("vault1");
    assert_eq!(first.chars().count(), 32);
    assert_eq!(store.ensure_key("vault1"), first);
    assert_eq!(KeyStore::new(file.clone()).key("vault1"), first);
    let other = store.ensure_key("vault2");
    assert_ne!(other, first);
    // Owner-only, like the other secrets (Unix modes; on Windows the user's profile keeps others
    // out).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file)
            .expect("the file")
            .permissions()
            .mode();
        assert_eq!(mode & 0o044, 0, "{mode:o}");
        let folder = std::fs::metadata(std::path::Path::new(&file).parent().expect("a folder"))
            .expect("the folder")
            .permissions()
            .mode();
        assert_eq!(folder & 0o077, 0, "{folder:o}");
    }
    let renewed = store.renew("vault1");
    assert!(!renewed.is_empty() && renewed != first);
    assert_eq!(store.key("vault1"), renewed);
    assert_eq!(store.key("vault2"), other);
    assert!(store.remove("vault1"));
    assert_eq!(store.key("vault1"), "");
    assert_eq!(store.key("vault2"), other);
    assert!(store.remove("never-had-one"));
    assert!(store.ensure_key("").is_empty());
    assert!(!store.error().is_empty());
}

#[test]
fn damaged_key_file() {
    let dir = TempDir::new();
    let file = KeyStore::file_in(&dir.path());
    std::fs::create_dir_all(std::path::Path::new(&file).parent().expect("a folder"))
        .expect("a folder");
    let damaged: [&[u8]; 4] = [b"not json", b"[1,2]", b"{\"v\": 5}", b"{\"v\": \"short\"}"];
    for bytes in damaged {
        std::fs::write(&file, bytes).expect("a damaged file");
        let mut store = KeyStore::new(file.clone());
        // A damaged entry is no key (a short one would be guessable); a new one replaces it.
        assert_eq!(store.key("v"), "", "{:?}", String::from_utf8_lossy(bytes));
        let key = store.ensure_key("v");
        assert_eq!(key.chars().count(), 32);
        assert_eq!(store.key("v"), key);
    }
}

proptest! {
    #[test]
    fn a_key_matches_itself_in_any_spelling(key in "[a-z2-7]{16,40}", pad in "[ \\t]{0,3}") {
        let padded = format!("{pad}{}{pad}", key.to_uppercase());
        let longer = format!("{key}x");
        prop_assert!(key_matches(&padded, &key));
        prop_assert!(!key_matches(&longer, &key));
    }
}
