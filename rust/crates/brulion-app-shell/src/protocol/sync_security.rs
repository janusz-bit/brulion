//! Sync status, conflict resolution, cryptographic app lock, encrypted notes, inline encryption, and notifications payloads.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::{NavigateTarget, PageDetail};

// ---- Sync, Agents & Settings --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum SyncStateKind {
    Synced,
    Syncing,
    Conflict,
    Offline,
    #[default]
    Local,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub state: SyncStateKind,
    pub last_synced_at: String,
    pub conflict_count: usize,
    pub provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ConflictResolutionChoice {
    Local,
    Remote,
    Both,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum ConflictHunkKind {
    Ok,
    Conflict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictHunkDto {
    pub kind: ConflictHunkKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub base: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remote: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictEntry {
    pub id: String,
    pub path: String,
    pub local_updated_at: String,
    pub remote_updated_at: String,
    pub local_preview: String,
    pub remote_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_preview: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_content: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub remote_content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<ConflictHunkDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictsListResult {
    pub conflicts: Vec<ConflictEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictsResolveParams {
    pub conflict_id: String,
    pub choice: ConflictResolutionChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged_content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConflictsResolveResult {
    pub resolved: bool,
    pub remaining: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockStatus {
    pub enabled: bool,
    pub locked: bool,
    pub encrypted_vault: bool,
    pub auto_lock_minutes: u32,
    #[serde(default)]
    pub configured: bool,
    #[serde(default)]
    pub pin_configured: bool,
    #[serde(default)]
    pub idle_timeout_minutes: u32,
    #[serde(default)]
    pub lock_on_background: bool,
    #[serde(default)]
    pub retry_after_ms: i64,
    #[serde(default)]
    pub failed_attempts: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default)]
    pub keyring_count: usize,
    /// Whether an encrypted note or passage, or a password of one, is open in this session. When
    /// none is, a window shows no text of any.
    #[serde(default)]
    pub encrypted_notes_open: bool,
    /// When to send the next `lock.activity` `tick`: then the encrypted notes lock if nothing uses
    /// them until then, or the keys kept for the last saves into locked ones go. Absent when there
    /// is nothing to wait for (none is open, or they stay open until the notebook is locked).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_notes_check_in_ms: Option<i64>,
    /// Why the notebook is open without a PIN although it may have one, in the user's words: this
    /// device's `applock.json` is there and cannot be read. Gone with a new PIN, or once the file
    /// can be read; until then only `lock.configure` with a new PIN writes over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_problem: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockUnlockParams {
    #[serde(default)]
    pub passphrase: String,
    /// Set to `true` only after OS biometric / screen-lock authentication (`BiometricPrompt`)
    /// succeeded and `settings.biometric_unlock` is enabled.
    #[serde(default)]
    pub biometric_verified: bool,
}

impl fmt::Debug for LockUnlockParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockUnlockParams")
            .field("passphrase", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockUnlockResult {
    pub unlocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub retry_after_ms: i64,
    #[serde(default)]
    pub failed_attempts: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockLockResult {
    pub locked: bool,
}

// ---- Wave 8: Cryptographic App Lock & Real Encrypted Notes (.mdenc + Inline Meld Encrypt) -------

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockConfigureParams {
    #[serde(default)]
    pub current_passphrase: Option<String>,
    #[serde(default)]
    pub new_passphrase: Option<String>,
    #[serde(default)]
    pub remove_pin: Option<bool>,
    #[serde(default)]
    pub idle_timeout_minutes: Option<u32>,
    #[serde(default)]
    pub lock_on_background: Option<bool>,
    #[serde(default)]
    pub hint: Option<String>,
}

impl fmt::Debug for LockConfigureParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LockConfigureParams")
            .field(
                "current_passphrase",
                &self.current_passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "new_passphrase",
                &self.new_passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field("remove_pin", &self.remove_pin)
            .field("idle_timeout_minutes", &self.idle_timeout_minutes)
            .field("lock_on_background", &self.lock_on_background)
            .field("hint", &self.hint)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum LockActivityEvent {
    Activity,
    Background,
    Foreground,
    Tick,
    /// Only about the encrypted notes ([`LockActivityParams::encrypted_notes_idle_ms`], and
    /// whether their time is over): App Lock's own time neither starts again nor is looked at.
    EncryptedNotes,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LockActivityParams {
    pub event: LockActivityEvent,
    /// How long ago the user last typed or moved in a page that shows an encrypted note or
    /// passage. It counts as a use of the encrypted notes; reading a page does not, as the app
    /// reads it by itself too (a sync, another program's change).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_notes_idle_ms: Option<i64>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct InlineEncryptedSpanDto {
    pub index: usize,
    pub start: usize,
    pub end: usize,
    pub hint: String,
    pub version: String,
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decrypted_text: Option<String>,
}

impl fmt::Debug for InlineEncryptedSpanDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InlineEncryptedSpanDto")
            .field("index", &self.index)
            .field("start", &self.start)
            .field("end", &self.end)
            .field("hint", &self.hint)
            .field("version", &self.version)
            .field("hidden", &self.hidden)
            .field(
                "decrypted_text",
                &self.decrypted_text.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionStatusResult {
    pub page_id: String,
    pub path: String,
    pub is_encrypted_note: bool,
    pub is_unlocked: bool,
    pub hint: String,
    pub inline_spans: Vec<InlineEncryptedSpanDto>,
    pub keyring_count: usize,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionUnlockNoteParams {
    pub page_id: String,
    pub password: String,
}

impl fmt::Debug for EncryptionUnlockNoteParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionUnlockNoteParams")
            .field("page_id", &self.page_id)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionUnlockNoteResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub keyring_count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionLockNoteParams {
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionLockNoteResult {
    pub ok: bool,
    pub keyring_count: usize,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionEncryptNoteParams {
    pub page_id: String,
    pub password: String,
    #[serde(default)]
    pub hint: Option<String>,
}

impl fmt::Debug for EncryptionEncryptNoteParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionEncryptNoteParams")
            .field("page_id", &self.page_id)
            .field("password", &"[REDACTED]")
            .field("hint", &self.hint)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionDecryptNoteParams {
    pub page_id: String,
    pub password: String,
}

impl fmt::Debug for EncryptionDecryptNoteParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionDecryptNoteParams")
            .field("page_id", &self.page_id)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionNoteTransformResult {
    pub ok: bool,
    pub page_id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionEncryptInlineParams {
    pub page_id: String,
    pub text: String,
    pub password: String,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub hidden: Option<bool>,
    #[serde(default)]
    pub start: Option<usize>,
    #[serde(default)]
    pub end: Option<usize>,
}

impl fmt::Debug for EncryptionEncryptInlineParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionEncryptInlineParams")
            .field("page_id", &self.page_id)
            .field("text", &"[REDACTED]")
            .field("password", &"[REDACTED]")
            .field("hint", &self.hint)
            .field("hidden", &self.hidden)
            .field("start", &self.start)
            .field("end", &self.end)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionEncryptInlineResult {
    pub ok: bool,
    pub fragment: String,
    pub page: PageDetail,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionDecryptInlineParams {
    pub page_id: String,
    pub span_index: usize,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub permanent: Option<bool>,
}

impl fmt::Debug for EncryptionDecryptInlineParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionDecryptInlineParams")
            .field("page_id", &self.page_id)
            .field("span_index", &self.span_index)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("permanent", &self.permanent)
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EncryptionDecryptInlineResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plaintext: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl fmt::Debug for EncryptionDecryptInlineResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionDecryptInlineResult")
            .field("ok", &self.ok)
            .field("plaintext", &self.plaintext.as_ref().map(|_| "[REDACTED]"))
            .field("page", &self.page.as_ref().map(|p| &p.id))
            .field("error", &self.error)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum NotificationKind {
    Reminder,
    Sync,
    Agent,
    Backup,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotificationItem {
    pub id: String,
    pub kind: NotificationKind,
    pub title: String,
    pub body: String,
    pub timestamp: String,
    pub read: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<NavigateTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotificationsListResult {
    pub unread_count: usize,
    pub items: Vec<NotificationItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct NotificationsMarkAllReadResult {
    pub unread_count: usize,
}
