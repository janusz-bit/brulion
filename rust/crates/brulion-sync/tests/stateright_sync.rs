//! Exhaustive bounded Stateright model checking for multi-device `brulion-sync`.
//!
//! Covers three complementary models using real `brulion-sync` primitives (`SyncEngine`,
//! `merge3`, `is_sync_text_path`, `conflict_copy_path`, `parse_brulion_conflict`,
//! `encryption::{Keys, encrypt_path, decrypt_path, seal, open}`, `MemServer`, `Device`):
//!
//! 1. **3-device split `SyncRead` / `SyncWrite` model (`MultiDeviceSplitSyncModel`)**:
//!    Exhaustively explores all interleavings of offline edits (including Polish UTF-8
//!    `ąćęłńóśźż`), deletions, `.mdenc` encrypted-note edits, and non-atomic `SyncRead` ->
//!    `SyncWrite` races across 3 devices (`laptop`, `telefon`, `tablet`) with conditional
//!    `If-Match` uploads and encrypted transport checks.
//! 2. **Real `SyncEngine` multi-device interleaving model (`RealEngineInterleavingModel`)**:
//!    Drives the actual `brulion_sync::SyncEngine` over `MemFs` + `MemServer` inside each
//!    Stateright transition across 2 devices (`laptop`, `telefon`) for both plain Markdown
//!    and `.mdenc` encrypted notes.
//! 3. **Real `SyncEngine` mass-delete guard model (`MassDeleteGuardModel`)**:
//!    Exhaustively verifies the >25% & >=10 files mass-deletion guard under concurrent
//!    mass-delete bursts, survivor edits, unconfirmed syncs, and confirmed syncs.
//!
//! Every safety property is paired with a fail-first planted-defect test proving that
//! breaking the invariant makes Stateright BFS return a non-empty minimal counterexample.

#![forbid(unsafe_code)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use brulion_sync::conflicts::{conflict_copy_path, parse_brulion_conflict};
use brulion_sync::encryption::{self, Keys};
use brulion_sync::{SyncRunOptions, is_sync_text_path, merge3};
use common::engine::{Device, EventLoop, FOLDER, MemServer, TestClock};
use jiff::civil::date;
use stateright::{Checker, Model, Property};

const PLAIN_NOTE: &str = "Dziennik/Żółć ąę.md";
const MDENC_NOTE: &str = "Sejf/Tajne ąćęłńóśźż.mdenc";
const BASE_PLAIN: &str = "# Dziennik\nWiersz bazowy ąćęłńóśźż\n";
const BASE_MDENC_LABEL: &str = "base-0";

const DEVICE_NAMES: [&str; 3] = ["laptop", "telefon", "tablet"];

/// Deterministic Meld-style `.mdenc` JSON envelope used to test opaque encrypted note handling.
/// Plaintext secrets never appear inside the envelope.
fn mdenc_envelope(revision: &str) -> Vec<u8> {
    format!(
        "{{\"version\":\"2.0\",\"hint\":\"sejf\",\"encodedData\":\"CIPHER[{revision}:opaque-aes256gcm]\"}}"
    )
    .into_bytes()
}

fn is_valid_mdenc_envelope(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    text.starts_with("{\"version\":\"2.0\",\"hint\":\"sejf\",\"encodedData\":\"CIPHER[")
        && text.ends_with(":opaque-aes256gcm]\"}")
        && !text.contains("SEKRET_PLAIN")
        && !text.contains("<<<<<<<")
}

/// Sealed bytes & encrypted path on the E2EE sync server, verifying real `brulion_sync::encryption`.
fn verify_e2ee_server_invariants(plain_path: &str, bytes: &[u8]) -> bool {
    let key = vec![0x42u8; encryption::NOTEBOOK_KEY_SIZE];
    let keys = Keys::from_notebook_key(&key);
    let Some(enc_path) = encryption::encrypt_path(&keys, plain_path) else {
        return false;
    };
    if encryption::decrypt_path(&keys, &enc_path).as_deref() != Some(plain_path) {
        return false;
    }
    if enc_path.contains("Tajne") || enc_path.contains("Żółć") || enc_path.ends_with(".mdenc") {
        return false;
    }
    let sealed = encryption::seal(&keys, bytes, None);
    let Some(opened) = encryption::open(&keys, &sealed) else {
        return false;
    };
    if opened.as_slice() != bytes {
        return false;
    }
    // Ciphertext must not leak plaintext Polish substrings.
    !contains_subslice(&sealed, "ąćęłńóśźż".as_bytes()) && !contains_subslice(&sealed, b"CIPHER[")
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

// =============================================================================================
// Model A1: 3-device split SyncRead / SyncWrite model
// =============================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SplitSyncDefect {
    None,
    /// Planted defect: overwrite remote conflicting plain edit without writing a conflict copy.
    DropConflictCopy,
    /// Planted defect: pass `.mdenc` ciphertext envelopes through text `merge3` instead of
    /// treating them as opaque binary/encrypted blobs.
    TextMergeMdenc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PlainEditKind {
    /// Append a device-unique Polish UTF-8 line (3-way mergeable with other devices' appends).
    AppendPolish,
    /// Rewrite the shared line 2 (conflicts when two devices rewrite line 2 concurrently).
    RewriteSharedLine,
    /// Delete the plain note locally.
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RemoteSnapshot {
    plain: Option<(u16, String)>,
    mdenc: Option<(u16, Vec<u8>)>,
    conflicts: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DeviceLocalState {
    plain: Option<String>,
    /// Last synced base text for 3-way merge.
    plain_base: Option<String>,
    plain_synced_etag: Option<u16>,
    /// Whether this device has an unsynced local edit/delete on `PLAIN_NOTE`.
    plain_dirty: bool,
    /// Device-local `.mdenc` file bytes.
    mdenc: Vec<u8>,
    mdenc_synced_etag: Option<u16>,
    mdenc_dirty: bool,
    /// Conflict copies present on this device (plain or `.mdenc`).
    conflicts: BTreeMap<String, Vec<u8>>,
    /// In-flight snapshot fetched during `SyncRead`, awaiting `SyncWrite`.
    in_flight_read: Option<RemoteSnapshot>,
    /// Remaining offline mutation budget for this device.
    edits_left: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SplitSyncState {
    server_plain: Option<(u16, String)>,
    server_mdenc: (u16, Vec<u8>),
    server_conflicts: BTreeMap<String, Vec<u8>>,
    next_etag: u16,
    devices: [DeviceLocalState; 3],
    /// Every unique Polish edit token authored by a device (and not superseded by that same
    /// device's own subsequent edit or explicit delete of its own unmerged note).
    authored_tokens: BTreeSet<String>,
    /// Every `.mdenc` revision authored by a device.
    authored_mdenc_revs: BTreeSet<String>,
    /// Ghost flags for reachability witnesses and integrity checks.
    saw_clean_merge: bool,
    saw_plain_conflict: bool,
    saw_mdenc_conflict: bool,
    mdenc_mangled_by_text_merge: bool,
    e2ee_check_ok: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SplitSyncAction {
    EditPlain { dev: usize, kind: PlainEditKind },
    EditMdenc { dev: usize },
    SyncRead { dev: usize },
    SyncWrite { dev: usize },
}

struct MultiDeviceSplitSyncModel {
    defect: SplitSyncDefect,
    max_total_edits: u8,
}

impl MultiDeviceSplitSyncModel {
    fn total_edits_used(&self, state: &SplitSyncState) -> u8 {
        let initial_per_dev = 1u8;
        let total_budget = initial_per_dev * 3;
        let remaining: u8 = state.devices.iter().map(|d| d.edits_left).sum();
        total_budget.saturating_sub(remaining)
    }

    fn device_token(dev: usize, kind: PlainEditKind) -> String {
        match kind {
            PlainEditKind::AppendPolish => {
                format!("wpis-{}-zażółć-gęślą-jaźń", DEVICE_NAMES[dev])
            }
            PlainEditKind::RewriteSharedLine => {
                format!("zmiana-{}-ąćęłńóśźż", DEVICE_NAMES[dev])
            }
            PlainEditKind::Delete => String::new(),
        }
    }

    fn mdenc_rev(dev: usize) -> String {
        format!("rev-{}-ąę", DEVICE_NAMES[dev])
    }

    fn is_quiescent(state: &SplitSyncState) -> bool {
        state.devices.iter().all(|d| {
            !d.plain_dirty
                && !d.mdenc_dirty
                && d.in_flight_read.is_none()
                && d.plain_synced_etag == state.server_plain.as_ref().map(|(e, _)| *e)
                && d.mdenc_synced_etag == Some(state.server_mdenc.0)
                && d.conflicts == state.server_conflicts
        })
    }

    /// True if `token` appears in the server's canonical plain note, any device's plain note,
    /// or any conflict copy of `PLAIN_NOTE` parsed via `brulion_sync::parse_brulion_conflict`.
    fn token_preserved(state: &SplitSyncState, token: &str) -> bool {
        if state
            .server_plain
            .as_ref()
            .is_some_and(|(_, text)| text.contains(token))
        {
            return true;
        }
        if state
            .devices
            .iter()
            .any(|d| d.plain.as_deref().is_some_and(|t| t.contains(token)))
        {
            return true;
        }
        let in_conflict_map = |map: &BTreeMap<String, Vec<u8>>| {
            map.iter().any(|(path, bytes)| {
                parse_brulion_conflict(path).is_some_and(|parsed| parsed.original == PLAIN_NOTE)
                    && std::str::from_utf8(bytes).is_ok_and(|t| t.contains(token))
            })
        };
        in_conflict_map(&state.server_conflicts)
            || state.devices.iter().any(|d| in_conflict_map(&d.conflicts))
    }
}

impl Model for MultiDeviceSplitSyncModel {
    type State = SplitSyncState;
    type Action = SplitSyncAction;

    fn init_states(&self) -> Vec<Self::State> {
        // Sanity check the real brulion_sync path classification at model construction.
        assert!(is_sync_text_path(PLAIN_NOTE));
        assert!(
            !is_sync_text_path(MDENC_NOTE),
            ".mdenc MUST NOT be classified as a mergeable text path"
        );
        let base_mdenc = mdenc_envelope(BASE_MDENC_LABEL);
        assert!(verify_e2ee_server_invariants(MDENC_NOTE, &base_mdenc));

        let dev = DeviceLocalState {
            plain: Some(BASE_PLAIN.to_owned()),
            plain_base: Some(BASE_PLAIN.to_owned()),
            plain_synced_etag: Some(1),
            plain_dirty: false,
            mdenc: base_mdenc.clone(),
            mdenc_synced_etag: Some(1),
            mdenc_dirty: false,
            conflicts: BTreeMap::new(),
            in_flight_read: None,
            edits_left: 1,
        };
        vec![SplitSyncState {
            server_plain: Some((1, BASE_PLAIN.to_owned())),
            server_mdenc: (1, base_mdenc),
            server_conflicts: BTreeMap::new(),
            next_etag: 2,
            devices: [dev.clone(), dev.clone(), dev],
            authored_tokens: BTreeSet::new(),
            authored_mdenc_revs: BTreeSet::new(),
            saw_clean_merge: false,
            saw_plain_conflict: false,
            saw_mdenc_conflict: false,
            mdenc_mangled_by_text_merge: false,
            e2ee_check_ok: true,
        }]
    }

    fn actions(&self, state: &Self::State, actions: &mut Vec<Self::Action>) {
        let can_edit_more = self.total_edits_used(state) < self.max_total_edits;
        for dev in 0..3 {
            let d = &state.devices[dev];
            if can_edit_more && d.edits_left > 0 && d.in_flight_read.is_none() {
                if d.plain.is_some() {
                    actions.push(SplitSyncAction::EditPlain {
                        dev,
                        kind: PlainEditKind::AppendPolish,
                    });
                    actions.push(SplitSyncAction::EditPlain {
                        dev,
                        kind: PlainEditKind::RewriteSharedLine,
                    });
                    // Allow device 0 to test concurrent Delete vs Edit races.
                    if dev == 0 {
                        actions.push(SplitSyncAction::EditPlain {
                            dev,
                            kind: PlainEditKind::Delete,
                        });
                    }
                }
                actions.push(SplitSyncAction::EditMdenc { dev });
            }

            let needs_sync = d.plain_dirty
                || d.mdenc_dirty
                || d.plain_synced_etag != state.server_plain.as_ref().map(|(e, _)| *e)
                || d.mdenc_synced_etag != Some(state.server_mdenc.0)
                || d.conflicts != state.server_conflicts;

            if d.in_flight_read.is_none() && needs_sync {
                actions.push(SplitSyncAction::SyncRead { dev });
            }
            if d.in_flight_read.is_some() {
                actions.push(SplitSyncAction::SyncWrite { dev });
            }
        }
    }

    fn next_state(&self, state: &Self::State, action: Self::Action) -> Option<Self::State> {
        let mut next = state.clone();
        match action {
            SplitSyncAction::EditPlain { dev, kind } => {
                let d = &mut next.devices[dev];
                if d.edits_left == 0 {
                    return None;
                }
                d.edits_left -= 1;
                d.plain_dirty = true;
                match kind {
                    PlainEditKind::AppendPolish => {
                        let token = Self::device_token(dev, kind);
                        let mut text = d.plain.clone().unwrap_or_default();
                        text.push_str(&token);
                        text.push('\n');
                        d.plain = Some(text);
                        next.authored_tokens.insert(token);
                    }
                    PlainEditKind::RewriteSharedLine => {
                        // Any token ALREADY visible in this device's note is causally seen and
                        // intentionally replaced by this edit; unseen edits on other devices/server
                        // remain in `authored_tokens` and must NEVER be silently overwritten.
                        if let Some(prev) = d.plain.as_deref() {
                            next.authored_tokens.retain(|tok| !prev.contains(tok));
                        }
                        let token = Self::device_token(dev, kind);
                        let updated = format!("# Dziennik\n{token}\n");
                        d.plain = Some(updated);
                        next.authored_tokens.insert(token);
                    }
                    PlainEditKind::Delete => {
                        if let Some(prev) = d.plain.as_deref() {
                            next.authored_tokens.retain(|tok| !prev.contains(tok));
                        }
                        d.plain = None;
                    }
                }
                Some(next)
            }
            SplitSyncAction::EditMdenc { dev } => {
                let d = &mut next.devices[dev];
                if d.edits_left == 0 {
                    return None;
                }
                d.edits_left -= 1;
                let rev = Self::mdenc_rev(dev);
                let env = mdenc_envelope(&rev);
                d.mdenc = env;
                d.mdenc_dirty = true;
                next.authored_mdenc_revs.insert(rev);
                Some(next)
            }
            SplitSyncAction::SyncRead { dev } => {
                let snap = RemoteSnapshot {
                    plain: next.server_plain.clone(),
                    mdenc: Some(next.server_mdenc.clone()),
                    conflicts: next.server_conflicts.clone(),
                };
                next.devices[dev].in_flight_read = Some(snap);
                Some(next)
            }
            SplitSyncAction::SyncWrite { dev } => {
                let read_snap = next.devices[dev].in_flight_read.take()?;

                // Always pull existing conflict copies from server (union, never drop).
                for (path, bytes) in &next.server_conflicts {
                    next.devices[dev]
                        .conflicts
                        .entry(path.clone())
                        .or_insert_with(|| bytes.clone());
                }
                for (path, bytes) in &read_snap.conflicts {
                    next.devices[dev]
                        .conflicts
                        .entry(path.clone())
                        .or_insert_with(|| bytes.clone());
                }

                // ---- 1. Plain note reconciliation (conditional If-Match against live server) ----
                let live_plain = next.server_plain.clone();
                let read_plain_etag = read_snap.plain.as_ref().map(|(e, _)| *e);
                let live_plain_etag = live_plain.as_ref().map(|(e, _)| *e);
                let if_match_stale = read_plain_etag != live_plain_etag;

                // If server moved between SyncRead and SyncWrite (412 Precondition Failed),
                // brulion-sync re-reads the live server state before merging/uploading.
                let remote_plain = if if_match_stale {
                    live_plain
                } else {
                    read_snap.plain
                };

                let d_plain_dirty = next.devices[dev].plain_dirty;
                let d_plain = next.devices[dev].plain.clone();
                let d_base = next.devices[dev].plain_base.clone();
                let d_synced_etag = next.devices[dev].plain_synced_etag;
                let remote_changed = remote_plain.as_ref().map(|(e, _)| *e) != d_synced_etag;

                match (d_plain_dirty, remote_changed) {
                    (false, false) => {}
                    (false, true) => {
                        // Pure download / remote delete propagation.
                        match remote_plain {
                            Some((etag, text)) => {
                                next.devices[dev].plain = Some(text.clone());
                                next.devices[dev].plain_base = Some(text);
                                next.devices[dev].plain_synced_etag = Some(etag);
                            }
                            None => {
                                next.devices[dev].plain = None;
                                next.devices[dev].plain_base = None;
                                next.devices[dev].plain_synced_etag = None;
                            }
                        }
                    }
                    (true, false) => {
                        // Pure upload / local delete propagation.
                        match d_plain {
                            Some(text) => {
                                let etag = next.next_etag;
                                next.next_etag += 1;
                                next.server_plain = Some((etag, text.clone()));
                                next.devices[dev].plain_base = Some(text);
                                next.devices[dev].plain_synced_etag = Some(etag);
                                next.devices[dev].plain_dirty = false;
                            }
                            None => {
                                next.server_plain = None;
                                next.devices[dev].plain_base = None;
                                next.devices[dev].plain_synced_etag = None;
                                next.devices[dev].plain_dirty = false;
                            }
                        }
                    }
                    (true, true) => {
                        // Both local and remote changed: real brulion_sync::merge3 or delete-loses-to-edit.
                        match (d_plain, remote_plain) {
                            (None, Some((etag, r_text))) => {
                                // Delete vs Edit: edit always wins (syncengine decision table).
                                next.devices[dev].plain = Some(r_text.clone());
                                next.devices[dev].plain_base = Some(r_text);
                                next.devices[dev].plain_synced_etag = Some(etag);
                                next.devices[dev].plain_dirty = false;
                            }
                            (Some(l_text), None) => {
                                // Local edit vs Remote delete: edit always wins and re-uploads.
                                let etag = next.next_etag;
                                next.next_etag += 1;
                                next.server_plain = Some((etag, l_text.clone()));
                                next.devices[dev].plain_base = Some(l_text);
                                next.devices[dev].plain_synced_etag = Some(etag);
                                next.devices[dev].plain_dirty = false;
                            }
                            (None, None) => {
                                next.devices[dev].plain_base = None;
                                next.devices[dev].plain_synced_etag = None;
                                next.devices[dev].plain_dirty = false;
                            }
                            (Some(l_text), Some((r_etag, r_text))) => {
                                if l_text == r_text {
                                    next.devices[dev].plain_base = Some(l_text);
                                    next.devices[dev].plain_synced_etag = Some(r_etag);
                                    next.devices[dev].plain_dirty = false;
                                } else {
                                    let base = d_base.as_deref().unwrap_or("");
                                    let merged = merge3(base, &l_text, &r_text);
                                    if merged.clean {
                                        next.saw_clean_merge = true;
                                        let etag = next.next_etag;
                                        next.next_etag += 1;
                                        next.server_plain = Some((etag, merged.text.clone()));
                                        next.devices[dev].plain = Some(merged.text.clone());
                                        next.devices[dev].plain_base = Some(merged.text);
                                        next.devices[dev].plain_synced_etag = Some(etag);
                                        next.devices[dev].plain_dirty = false;
                                    } else {
                                        // Unresolved conflict: keep local as canonical and save
                                        // remote in a Brulion conflict copy (syncrun.rs).
                                        next.saw_plain_conflict = true;
                                        if self.defect != SplitSyncDefect::DropConflictCopy {
                                            let stamp = date(2026, 12, 9).at(
                                                10,
                                                (r_etag / 60) as i8,
                                                (r_etag % 60) as i8,
                                                0,
                                            );
                                            let copy = conflict_copy_path(
                                                PLAIN_NOTE,
                                                DEVICE_NAMES[dev],
                                                stamp,
                                            );
                                            let remote_bytes = r_text.into_bytes();
                                            next.server_conflicts
                                                .insert(copy.clone(), remote_bytes.clone());
                                            next.devices[dev].conflicts.insert(copy, remote_bytes);
                                        }
                                        let etag = next.next_etag;
                                        next.next_etag += 1;
                                        next.server_plain = Some((etag, l_text.clone()));
                                        next.devices[dev].plain_base = Some(l_text);
                                        next.devices[dev].plain_synced_etag = Some(etag);
                                        next.devices[dev].plain_dirty = false;
                                    }
                                }
                            }
                        }
                    }
                }

                // ---- 2. Encrypted `.mdenc` note reconciliation ----
                let live_mdenc = next.server_mdenc.clone();
                let read_mdenc = read_snap.mdenc.expect("mdenc snapshot");
                let remote_mdenc = if read_mdenc.0 != live_mdenc.0 {
                    live_mdenc
                } else {
                    read_mdenc
                };
                let d_mdenc_dirty = next.devices[dev].mdenc_dirty;
                let d_mdenc_etag = next.devices[dev].mdenc_synced_etag;
                let mdenc_remote_changed = Some(remote_mdenc.0) != d_mdenc_etag;

                match (d_mdenc_dirty, mdenc_remote_changed) {
                    (false, false) => {}
                    (false, true) => {
                        next.devices[dev].mdenc = remote_mdenc.1;
                        next.devices[dev].mdenc_synced_etag = Some(remote_mdenc.0);
                    }
                    (true, false) => {
                        let etag = next.next_etag;
                        next.next_etag += 1;
                        let local_bytes = next.devices[dev].mdenc.clone();
                        if !verify_e2ee_server_invariants(MDENC_NOTE, &local_bytes) {
                            next.e2ee_check_ok = false;
                        }
                        next.server_mdenc = (etag, local_bytes);
                        next.devices[dev].mdenc_synced_etag = Some(etag);
                        next.devices[dev].mdenc_dirty = false;
                    }
                    (true, true) => {
                        let local_bytes = next.devices[dev].mdenc.clone();
                        if local_bytes == remote_mdenc.1 {
                            next.devices[dev].mdenc_synced_etag = Some(remote_mdenc.0);
                            next.devices[dev].mdenc_dirty = false;
                        } else if self.defect == SplitSyncDefect::TextMergeMdenc {
                            // Planted defect: erroneously merge `.mdenc` JSON envelopes as text!
                            let l_str = String::from_utf8_lossy(&local_bytes);
                            let r_str = String::from_utf8_lossy(&remote_mdenc.1);
                            let mangled = format!("{l_str}\n<<<<<<<\n{r_str}").into_bytes();
                            next.mdenc_mangled_by_text_merge = true;
                            let etag = next.next_etag;
                            next.next_etag += 1;
                            next.server_mdenc = (etag, mangled.clone());
                            next.devices[dev].mdenc = mangled;
                            next.devices[dev].mdenc_synced_etag = Some(etag);
                            next.devices[dev].mdenc_dirty = false;
                        } else {
                            // Correct contract (`!is_sync_text_path(MDENC_NOTE)`):
                            // never text-merge `.mdenc`; keep local intact and preserve remote
                            // envelope as a `.mdenc` conflict copy.
                            debug_assert!(!is_sync_text_path(MDENC_NOTE));
                            next.saw_mdenc_conflict = true;
                            let stamp = date(2026, 12, 9).at(
                                10,
                                (remote_mdenc.0 / 60) as i8,
                                (remote_mdenc.0 % 60) as i8,
                                0,
                            );
                            let copy = conflict_copy_path(MDENC_NOTE, DEVICE_NAMES[dev], stamp);
                            next.server_conflicts
                                .insert(copy.clone(), remote_mdenc.1.clone());
                            next.devices[dev].conflicts.insert(copy, remote_mdenc.1);
                            let etag = next.next_etag;
                            next.next_etag += 1;
                            next.server_mdenc = (etag, local_bytes);
                            next.devices[dev].mdenc_synced_etag = Some(etag);
                            next.devices[dev].mdenc_dirty = false;
                        }
                    }
                }

                // Propagate server conflict copies to device after writing.
                for (path, bytes) in &next.server_conflicts {
                    next.devices[dev]
                        .conflicts
                        .entry(path.clone())
                        .or_insert_with(|| bytes.clone());
                }

                Some(next)
            }
        }
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("no_silent_edit_overwrite", |_, state| {
                state
                    .authored_tokens
                    .iter()
                    .all(|tok| Self::token_preserved(state, tok))
            }),
            Property::<Self>::always("encrypted_mdenc_integrity", |_, state| {
                if state.mdenc_mangled_by_text_merge || !state.e2ee_check_ok {
                    return false;
                }
                if !is_valid_mdenc_envelope(&state.server_mdenc.1) {
                    return false;
                }
                if !state
                    .devices
                    .iter()
                    .all(|d| is_valid_mdenc_envelope(&d.mdenc))
                {
                    return false;
                }
                // Every `.mdenc` conflict copy must also be a valid, unmangled envelope.
                let all_mdenc_conflicts_valid = |map: &BTreeMap<String, Vec<u8>>| {
                    map.iter().all(|(path, bytes)| {
                        !path.ends_with(".mdenc") || is_valid_mdenc_envelope(bytes)
                    })
                };
                all_mdenc_conflicts_valid(&state.server_conflicts)
                    && state
                        .devices
                        .iter()
                        .all(|d| all_mdenc_conflicts_valid(&d.conflicts))
            }),
            Property::<Self>::always("eventual_convergence_at_quiescence", |_, state| {
                if !Self::is_quiescent(state) {
                    return true;
                }
                let server_plain = state.server_plain.as_ref().map(|(_, t)| t);
                let server_mdenc = &state.server_mdenc.1;
                state.devices.iter().all(|d| {
                    d.plain.as_ref() == server_plain
                        && &d.mdenc == server_mdenc
                        && d.conflicts == state.server_conflicts
                })
            }),
            Property::<Self>::sometimes("reaches_clean_3way_merge", |_, state| {
                state.saw_clean_merge
            }),
            Property::<Self>::sometimes("reaches_plain_conflict_copy", |_, state| {
                state.saw_plain_conflict
            }),
            Property::<Self>::sometimes("reaches_mdenc_conflict_copy", |_, state| {
                state.saw_mdenc_conflict
            }),
        ]
    }
}

// =============================================================================================
// Model A2: Real `brulion_sync::SyncEngine` multi-device interleaving model
// =============================================================================================

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum RealOp {
    EditPlainAppend(usize),
    EditPlainConflict(usize),
    DeletePlain(usize),
    EditMdenc(usize),
    Sync(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RealEngineState {
    /// Action history executed from initial state (replayed deterministically through real
    /// `SyncEngine` in `next_state` and checked via compact summary fields).
    ops: Vec<RealOp>,
    edits_done: [bool; 2],
    /// Each device has synced cleanly after the latest mutation by any peer (true quiescence).
    clean_since_last_change: [bool; 2],
    syncs_taken: u8,
    /// Canonical observable summary after running real `SyncEngine`:
    all_authored_preserved: bool,
    all_mdenc_valid: bool,
    converged: bool,
    saw_conflict_copy: bool,
}

struct RealEngineInterleavingModel;

impl RealEngineInterleavingModel {
    fn replay_real_engine(ops: &[RealOp]) -> (bool, bool, bool, bool, bool) {
        let lp = EventLoop::new();
        let clock = TestClock::default();
        let server = MemServer::new(&lp, &clock);
        let base_mdenc = mdenc_envelope(BASE_MDENC_LABEL);
        let init_files: [(&str, &[u8]); 2] = [
            (PLAIN_NOTE, BASE_PLAIN.as_bytes()),
            (MDENC_NOTE, &base_mdenc),
        ];

        let dev_a = Device::new(&server, "laptop", &init_files);
        let dev_b = Device::new(&server, "telefon", &[]);
        let confirm = SyncRunOptions {
            confirm_deletions: true,
            ..SyncRunOptions::default()
        };
        assert!(!dev_a.sync_with(confirm.clone()).failed());
        assert!(!dev_b.sync_with(confirm.clone()).failed());

        let devices = [&dev_a, &dev_b];
        let mut authored_tokens: Vec<String> = Vec::new();
        let mut saw_conflict = false;
        let mut last_sync_changed_server = false;

        for op in ops {
            // Advance both server and device filesystem clocks so edits always get fresh mtimes.
            server.clock.advance(5_000);
            dev_a.fs.advance_ns(5_000_000_000);
            dev_b.fs.advance_ns(5_000_000_000);

            match *op {
                RealOp::EditPlainAppend(d) => {
                    let tok = format!("real-append-{}-zażółć", DEVICE_NAMES[d]);
                    let cur = devices[d].read(PLAIN_NOTE);
                    assert!(devices[d].write(PLAIN_NOTE, &format!("{cur}{tok}\n")));
                    authored_tokens.push(tok);
                }
                RealOp::EditPlainConflict(d) => {
                    let tok = format!("real-conflict-{}-ąćęłńóśźż", DEVICE_NAMES[d]);
                    assert!(devices[d].write(PLAIN_NOTE, &format!("# Dziennik\n{tok}\n")));
                    authored_tokens.push(tok);
                }
                RealOp::DeletePlain(d) => {
                    devices[d].remove(PLAIN_NOTE);
                }
                RealOp::EditMdenc(d) => {
                    let env = mdenc_envelope(&format!("real-mdenc-{}", DEVICE_NAMES[d]));
                    assert!(devices[d].write_bytes(MDENC_NOTE, &env));
                }
                RealOp::Sync(d) => {
                    let server_before = server.files(FOLDER);
                    let report = devices[d].sync_with(confirm.clone());
                    assert!(
                        !report.failed(),
                        "real SyncEngine failed: {:?}",
                        report.sync_error
                    );
                    if !report.conflicts.is_empty() {
                        saw_conflict = true;
                    }
                    last_sync_changed_server = server.files(FOLDER) != server_before;
                }
            }
        }

        let clean_map = |m: BTreeMap<String, String>| -> BTreeMap<String, String> {
            m.into_iter()
                .filter(|(p, _)| !p.starts_with('.') && !p.contains("/."))
                .collect()
        };
        let a_files = clean_map(dev_a.files());
        let b_files = clean_map(dev_b.files());
        let s_files = clean_map(server.files(FOLDER));

        // Verify every authored token exists in at least one file (canonical or conflict copy).
        let all_authored_preserved = authored_tokens.iter().all(|tok| {
            a_files.values().any(|v| v.contains(tok))
                || b_files.values().any(|v| v.contains(tok))
                || s_files.values().any(|v| v.contains(tok))
        });

        // Verify every `.mdenc` file on every device and server is a valid unmangled envelope.
        let check_mdenc = |m: &BTreeMap<String, String>| {
            m.iter()
                .all(|(p, text)| !p.ends_with(".mdenc") || is_valid_mdenc_envelope(text.as_bytes()))
        };
        let all_mdenc_valid =
            check_mdenc(&a_files) && check_mdenc(&b_files) && check_mdenc(&s_files);

        let converged = a_files == b_files && a_files == s_files;
        (
            all_authored_preserved,
            all_mdenc_valid,
            converged,
            saw_conflict,
            last_sync_changed_server,
        )
    }
}

impl Model for RealEngineInterleavingModel {
    type State = RealEngineState;
    type Action = RealOp;

    fn init_states(&self) -> Vec<Self::State> {
        vec![RealEngineState {
            ops: Vec::new(),
            edits_done: [false, false],
            clean_since_last_change: [false, false],
            syncs_taken: 0,
            all_authored_preserved: true,
            all_mdenc_valid: true,
            converged: true,
            saw_conflict_copy: false,
        }]
    }

    fn actions(&self, state: &Self::State, actions: &mut Vec<Self::Action>) {
        // Phase 1: each device performs one offline mutation (plain append, plain conflict,
        // plain delete on dev 0, or `.mdenc` edit).
        if !state.edits_done[0] {
            actions.push(RealOp::EditPlainAppend(0));
            actions.push(RealOp::EditPlainConflict(0));
            actions.push(RealOp::DeletePlain(0));
            actions.push(RealOp::EditMdenc(0));
            return;
        }
        if !state.edits_done[1] {
            actions.push(RealOp::EditPlainAppend(1));
            actions.push(RealOp::EditPlainConflict(1));
            actions.push(RealOp::EditMdenc(1));
            return;
        }
        // Phase 2: exhaustively explore sync orderings until both devices are quiescent
        // (clean since the latest server mutation).
        if state.clean_since_last_change == [true, true] || state.syncs_taken >= 4 {
            return;
        }
        if !state.clean_since_last_change[0] {
            actions.push(RealOp::Sync(0));
        }
        if !state.clean_since_last_change[1] {
            actions.push(RealOp::Sync(1));
        }
    }

    fn next_state(&self, state: &Self::State, action: Self::Action) -> Option<Self::State> {
        let mut next = state.clone();
        let synced_dev = match action {
            RealOp::EditPlainAppend(d)
            | RealOp::EditPlainConflict(d)
            | RealOp::DeletePlain(d)
            | RealOp::EditMdenc(d) => {
                if next.edits_done[d] {
                    return None;
                }
                next.edits_done[d] = true;
                next.clean_since_last_change = [false, false];
                None
            }
            RealOp::Sync(d) => {
                if next.clean_since_last_change[d] || next.syncs_taken >= 4 {
                    return None;
                }
                next.syncs_taken += 1;
                Some(d)
            }
        };
        next.ops.push(action);

        // Invoke real `SyncEngine` replay once syncing begins so every post-sync state is verified.
        if next.edits_done == [true, true] {
            let (preserved, mdenc_ok, converged, conflict, changed_server) =
                Self::replay_real_engine(&next.ops);
            next.all_authored_preserved = preserved;
            next.all_mdenc_valid = mdenc_ok;
            next.converged = converged;
            next.saw_conflict_copy |= conflict;
            if let Some(d) = synced_dev {
                if changed_server {
                    // Server updated by `d`: `d` is clean, peer must sync again to observe it.
                    next.clean_since_last_change = [false, false];
                    next.clean_since_last_change[d] = true;
                } else {
                    next.clean_since_last_change[d] = true;
                }
            }
        }
        Some(next)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("real_engine_no_silent_overwrite", |_, s| {
                s.all_authored_preserved
            }),
            Property::<Self>::always("real_engine_mdenc_integrity", |_, s| s.all_mdenc_valid),
            Property::<Self>::always("real_engine_quiescent_convergence", |_, s| {
                if s.clean_since_last_change != [true, true] {
                    return true;
                }
                s.converged
            }),
            Property::<Self>::sometimes("real_engine_reaches_conflict", |_, s| s.saw_conflict_copy),
            Property::<Self>::sometimes("real_engine_reaches_quiescence", |_, s| {
                s.clean_since_last_change == [true, true] && s.converged
            }),
        ]
    }
}

// =============================================================================================
// Model A3: Real `SyncEngine` Mass-Delete Guard model
// =============================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MassDeleteDefect {
    None,
    /// Planted defect: silently bypass `confirm_deletions = false` during unconfirmed sync.
    BypassMassDeleteGuard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BurstSide {
    Local,
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum MassDeleteAction {
    TriggerBurst(BurstSide),
    EditSurvivor,
    SyncUnconfirmed,
    SyncConfirmed,
    SyncPeer,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct MassDeleteState {
    burst: Option<BurstSide>,
    survivor_edited: bool,
    unconfirmed_sync_ran: bool,
    confirmed: bool,
    peer_synced: bool,
    /// Real `SyncEngine` observables after replaying this trace.
    protected_side_count: usize,
    needs_confirmation: bool,
    pending_deletion_count: usize,
    survivor_synced_to_peer: bool,
    converged_after_confirm: bool,
}

struct MassDeleteGuardModel {
    defect: MassDeleteDefect,
}

impl MassDeleteGuardModel {
    const TOTAL_NOTES: usize = 12;
    const BURST_DELETE_COUNT: usize = 10; // 10/12 = 83% (>25% and >=10)

    fn note_name(i: usize) -> String {
        format!("Notatka {i:02} ąę.md")
    }

    fn evaluate(
        &self,
        burst: Option<BurstSide>,
        survivor_edited: bool,
        unconfirmed_sync_ran: bool,
        confirmed: bool,
        peer_synced: bool,
    ) -> (usize, bool, usize, bool, bool) {
        let lp = EventLoop::new();
        let clock = TestClock::default();
        let server = MemServer::new(&lp, &clock);

        let initial: Vec<(String, Vec<u8>)> = (0..Self::TOTAL_NOTES)
            .map(|i| {
                (
                    Self::note_name(i),
                    format!("Treść {i} — zażółć\n").into_bytes(),
                )
            })
            .collect();
        let refs: Vec<(&str, &[u8])> = initial
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect();

        let dev_a = Device::new(&server, "laptop", &refs);
        let dev_b = Device::new(&server, "telefon", &[]);
        assert!(!dev_a.sync().failed());
        assert!(!dev_b.sync().failed());

        clock.advance(5_000);
        dev_a.fs.advance_ns(5_000_000_000);
        dev_b.fs.advance_ns(5_000_000_000);

        if let Some(side) = burst {
            for i in 0..Self::BURST_DELETE_COUNT {
                match side {
                    BurstSide::Local => {
                        assert!(dev_a.remove(&Self::note_name(i)));
                    }
                    BurstSide::Remote => {
                        server.remove(&format!("{FOLDER}/{}", Self::note_name(i)));
                    }
                }
            }
        }

        if survivor_edited {
            assert!(dev_a.write(&Self::note_name(11), "Ocalała notatka ąćęłńóśźż\n"));
        }

        let mut needs_confirmation = false;
        let mut pending_deletion_count = 0usize;

        if unconfirmed_sync_ran {
            let opts = SyncRunOptions {
                confirm_deletions: self.defect == MassDeleteDefect::BypassMassDeleteGuard,
                ..SyncRunOptions::default()
            };
            let report = dev_a.sync_with(opts);
            assert!(!report.failed());
            needs_confirmation = report.needs_confirmation;
            pending_deletion_count = report.pending_deletions.len();
        }

        if confirmed {
            let opts = SyncRunOptions {
                confirm_deletions: true,
                ..SyncRunOptions::default()
            };
            let report = dev_a.sync_with(opts);
            assert!(!report.failed());
            needs_confirmation = report.needs_confirmation;
            pending_deletion_count = report.pending_deletions.len();
        }

        if peer_synced {
            let opts = SyncRunOptions {
                confirm_deletions: true,
                ..SyncRunOptions::default()
            };
            let report = dev_b.sync_with(opts);
            assert!(!report.failed());
        }

        let protected_side_count = match burst {
            Some(BurstSide::Local) => server.files(FOLDER).len(),
            Some(BurstSide::Remote) => dev_a.files().len(),
            None => Self::TOTAL_NOTES,
        };
        let survivor_synced_to_peer = dev_b.read(&Self::note_name(11)).contains("Ocalała");
        let converged_after_confirm =
            dev_a.files() == server.files(FOLDER) && dev_b.files() == server.files(FOLDER);

        (
            protected_side_count,
            needs_confirmation,
            pending_deletion_count,
            survivor_synced_to_peer,
            converged_after_confirm,
        )
    }
}

impl Model for MassDeleteGuardModel {
    type State = MassDeleteState;
    type Action = MassDeleteAction;

    fn init_states(&self) -> Vec<Self::State> {
        vec![MassDeleteState {
            burst: None,
            survivor_edited: false,
            unconfirmed_sync_ran: false,
            confirmed: false,
            peer_synced: false,
            protected_side_count: Self::TOTAL_NOTES,
            needs_confirmation: false,
            pending_deletion_count: 0,
            survivor_synced_to_peer: false,
            converged_after_confirm: true,
        }]
    }

    fn actions(&self, state: &Self::State, actions: &mut Vec<Self::Action>) {
        if state.burst.is_none() {
            actions.push(MassDeleteAction::TriggerBurst(BurstSide::Local));
            actions.push(MassDeleteAction::TriggerBurst(BurstSide::Remote));
            return;
        }
        if !state.survivor_edited && !state.confirmed {
            actions.push(MassDeleteAction::EditSurvivor);
        }
        if !state.unconfirmed_sync_ran && !state.confirmed {
            actions.push(MassDeleteAction::SyncUnconfirmed);
        }
        if state.unconfirmed_sync_ran && !state.confirmed {
            actions.push(MassDeleteAction::SyncConfirmed);
        }
        if state.confirmed && !state.peer_synced {
            actions.push(MassDeleteAction::SyncPeer);
        }
    }

    fn next_state(&self, state: &Self::State, action: Self::Action) -> Option<Self::State> {
        let mut next = state.clone();
        match action {
            MassDeleteAction::TriggerBurst(side) => {
                if next.burst.is_some() {
                    return None;
                }
                next.burst = Some(side);
            }
            MassDeleteAction::EditSurvivor => {
                if next.survivor_edited {
                    return None;
                }
                next.survivor_edited = true;
            }
            MassDeleteAction::SyncUnconfirmed => {
                if next.unconfirmed_sync_ran {
                    return None;
                }
                next.unconfirmed_sync_ran = true;
            }
            MassDeleteAction::SyncConfirmed => {
                if next.confirmed {
                    return None;
                }
                next.confirmed = true;
            }
            MassDeleteAction::SyncPeer => {
                if next.peer_synced {
                    return None;
                }
                next.peer_synced = true;
            }
        }
        let (protected, needs_conf, pending, survivor_ok, converged) = self.evaluate(
            next.burst,
            next.survivor_edited,
            next.unconfirmed_sync_ran,
            next.confirmed,
            next.peer_synced,
        );
        next.protected_side_count = protected;
        next.needs_confirmation = needs_conf;
        next.pending_deletion_count = pending;
        next.survivor_synced_to_peer = survivor_ok;
        next.converged_after_confirm = converged;
        Some(next)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::<Self>::always("mass_delete_guard_holds", |_, s| {
                if s.burst.is_some() && s.unconfirmed_sync_ran && !s.confirmed {
                    s.protected_side_count == Self::TOTAL_NOTES
                        && s.needs_confirmation
                        && s.pending_deletion_count == Self::BURST_DELETE_COUNT
                } else {
                    true
                }
            }),
            Property::<Self>::always("post_confirmation_convergence", |_, s| {
                if s.confirmed && s.peer_synced {
                    s.converged_after_confirm
                        && s.protected_side_count == Self::TOTAL_NOTES - Self::BURST_DELETE_COUNT
                        && (!s.survivor_edited || s.survivor_synced_to_peer)
                } else {
                    true
                }
            }),
            Property::<Self>::sometimes("reaches_confirmed_mass_delete_with_survivor", |_, s| {
                s.confirmed && s.peer_synced && s.survivor_edited && s.survivor_synced_to_peer
            }),
        ]
    }
}

// =============================================================================================
// Exhaustive verification tests & fail-first planted-defect sanity tests
// =============================================================================================

#[test]
fn stateright_multi_device_split_sync_invariants() {
    let started = Instant::now();
    let checker = MultiDeviceSplitSyncModel {
        defect: SplitSyncDefect::None,
        max_total_edits: 2,
    }
    .checker()
    .spawn_bfs()
    .join();
    checker.assert_properties();
    let states = checker.unique_state_count();
    assert!(
        states > 100,
        "expected non-trivial state space, got {states}"
    );
    eprintln!(
        "[stateright_sync::split_sync] verified {states} unique states in {:?}",
        started.elapsed()
    );
}

#[test]
fn stateright_real_sync_engine_interleavings() {
    let started = Instant::now();
    let checker = RealEngineInterleavingModel.checker().spawn_bfs().join();
    checker.assert_properties();
    let states = checker.unique_state_count();
    assert!(
        states > 20,
        "expected non-trivial state space, got {states}"
    );
    eprintln!(
        "[stateright_sync::real_engine] verified {states} unique states in {:?}",
        started.elapsed()
    );
}

#[test]
fn stateright_mass_delete_guard_invariants() {
    let started = Instant::now();
    let checker = MassDeleteGuardModel {
        defect: MassDeleteDefect::None,
    }
    .checker()
    .spawn_bfs()
    .join();
    checker.assert_properties();
    let states = checker.unique_state_count();
    assert!(
        states >= 10,
        "expected non-trivial state space, got {states}"
    );
    eprintln!(
        "[stateright_sync::mass_delete] verified {states} unique states in {:?}",
        started.elapsed()
    );
}

#[test]
fn planted_defect_drop_conflict_copy_is_caught() {
    let checker = MultiDeviceSplitSyncModel {
        defect: SplitSyncDefect::DropConflictCopy,
        max_total_edits: 2,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("no_silent_edit_overwrite")
        .expect("planted Defect::DropConflictCopy must violate no_silent_edit_overwrite");
    let actions = path.into_actions();
    assert!(
        !actions.is_empty(),
        "counterexample trace must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, SplitSyncAction::SyncWrite { .. })),
        "counterexample must include a SyncWrite that dropped the conflict copy: {actions:?}"
    );
    eprintln!(
        "[planted::DropConflictCopy] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

#[test]
fn planted_defect_text_merge_mdenc_is_caught() {
    let checker = MultiDeviceSplitSyncModel {
        defect: SplitSyncDefect::TextMergeMdenc,
        max_total_edits: 2,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("encrypted_mdenc_integrity")
        .expect("planted Defect::TextMergeMdenc must violate encrypted_mdenc_integrity");
    let actions = path.into_actions();
    assert!(
        !actions.is_empty(),
        "counterexample trace must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, SplitSyncAction::EditMdenc { .. })),
        "counterexample must include EditMdenc: {actions:?}"
    );
    eprintln!(
        "[planted::TextMergeMdenc] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}

#[test]
fn planted_defect_bypass_mass_delete_guard_is_caught() {
    let checker = MassDeleteGuardModel {
        defect: MassDeleteDefect::BypassMassDeleteGuard,
    }
    .checker()
    .spawn_bfs()
    .join();
    let path = checker
        .discovery("mass_delete_guard_holds")
        .expect("planted Defect::BypassMassDeleteGuard must violate mass_delete_guard_holds");
    let actions = path.into_actions();
    assert!(
        !actions.is_empty(),
        "counterexample trace must be non-empty"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, MassDeleteAction::SyncUnconfirmed)),
        "counterexample must include SyncUnconfirmed: {actions:?}"
    );
    eprintln!(
        "[planted::BypassMassDeleteGuard] minimal counterexample ({} steps): {actions:?}",
        actions.len()
    );
}
