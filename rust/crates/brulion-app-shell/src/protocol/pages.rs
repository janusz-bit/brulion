//! Page detail, properties, backlinks, outline, CRUD, comments, footnotes, bookmarks, and bulk-action payloads.

use serde::{Deserialize, Serialize};

use super::{EditorBlock, NoteMode};

// ---- Pages & Properties -------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageProperty {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageDetail {
    pub id: String,
    pub title: String,
    pub folder_id: String,
    pub folder_name: String,
    pub mode: NoteMode,
    pub favorite: bool,
    pub updated_at: String,
    pub properties: Vec<PageProperty>,
    pub tags: Vec<String>,
    pub blocks: Vec<EditorBlock>,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encryption_hint: Option<String>,
    /// `true` for a journal day that has no note yet: `content` and `blocks` are what the day
    /// starts with (the journal template, or nothing), and the first change writes its file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unwritten: Option<bool>,
    /// `true` when `page.create` made nothing: the answer is a note that was already there, its
    /// name differing from the asked one only in letter case. A caller with content for a new
    /// note must not write it over this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub existing: Option<bool>,
    /// The notebook the note was read from: another one may have a note with the same `id`
    /// (`PageWriteParams::vault_path`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BacklinkItem {
    pub page_id: String,
    pub page_title: String,
    pub block_id: String,
    pub snippet: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageBacklinksResult {
    pub linked: Vec<BacklinkItem>,
    pub unlinked: Vec<BacklinkItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outgoing: Vec<BacklinkItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outgoing_unlinked: Vec<BacklinkItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OutlineHeading {
    pub id: String,
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageOutlineResult {
    pub items: Vec<OutlineHeading>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageIdParams {
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageWriteParams {
    pub page_id: String,
    pub content: String,
    #[serde(default)]
    pub title: Option<String>,
    /// Compare-and-swap: the note's text the new `content` was made from (as `page.read` gave
    /// it). When the note no longer reads as this (line endings aside), nothing is written and
    /// the call fails with code `conflict`, carrying the current text. Left out, the write is
    /// unconditional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_content: Option<String>,
    /// The notebook the note was read from (`PageDetail::vault_path`). When another one is open,
    /// nothing is written and the call fails with code `other_vault`: a window may still hold a
    /// text of the notebook that was open before, whose notes have the same names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<String>,
}

/// How `page.append` separates the appended text from the note's last line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PageAppendSeparator {
    /// A blank line: the text becomes a paragraph (or block) of its own.
    #[default]
    BlankLine,
    /// A line break: the text continues a list (a journal day's bullets). A template's empty
    /// last bullet ("- ") is filled instead of left above it.
    Line,
}

/// `page.append`: adds `text` at the end of the note, reading and writing it in one step of the
/// backend, so nothing typed into the note in the meantime is lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageAppendParams {
    pub page_id: String,
    pub text: String,
    #[serde(default)]
    pub separator: PageAppendSeparator,
}

/// What `page.unappend` needs to take one `page.append` back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageAppendUndo {
    pub page_id: String,
    /// The exact text the append added at the end of the note (separator and line endings
    /// included).
    pub appended: String,
    /// What the append took off the end of the note to put it there (trailing blank lines, a
    /// template's empty last bullet).
    #[serde(default)]
    pub replaced: String,
    /// When the note was made for the appended text: its text before, so that the undo deletes
    /// the note again when that is all that is left (a journal day goes back to having no
    /// note). Left out, the undo only takes the text out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_if_restored_to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageAppendResult {
    pub page: PageDetail,
    /// The note had no file and the append made it (a journal day's first note).
    pub created: bool,
    /// Pass to `page.unappend` to take the appended text out again.
    pub undo: PageAppendUndo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageUnappendResult {
    pub page_id: String,
    /// The note was made for the appended text and nothing else was left: it is deleted.
    pub deleted: bool,
    /// The note after the appended text was taken out (absent when it was deleted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<PageDetail>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageCreateParams {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub mode: Option<NoteMode>,
}

/// `page.followLink`: a clicked `[[target]]` written in `from_page_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageFollowLinkParams {
    /// The link target as written (`Dom`, `Projekty/Dom`, `Dom#Kuchnia`, `Dom|alias`, a date).
    pub target: String,
    /// The note the link is written in (relative targets resolve against its folder).
    #[serde(default)]
    pub from_page_id: Option<String>,
}

/// The note a followed link opens: the one it resolves to, or the new empty one created for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageFollowLinkResult {
    pub page_id: String,
    pub title: String,
    /// The note did not exist and was created (empty, or a journal day from its template).
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRenameParams {
    pub page_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMoveParams {
    pub page_id: String,
    pub folder_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageDeleteResult {
    pub deleted: bool,
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageToggleFavoriteResult {
    pub page_id: String,
    pub favorite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageSetPropertyParams {
    pub page_id: String,
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub value_type: Option<String>,
    /// The property's value (`PageProperty::value`) that `value` was made from. When the note
    /// holds another one by now, nothing is written and the call fails with code `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_value: Option<String>,
    /// Adds a property and never changes one that is there: when the note has one of this name,
    /// nothing is written and the call fails with code `exists`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_new: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageDeletePropertyParams {
    pub page_id: String,
    pub key: String,
    /// The value the caller deletes. When the note holds another one by now, the property stays
    /// and the call fails with code `conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagePropertiesResult {
    pub properties: Vec<PageProperty>,
    /// The note is encrypted and its time was over a moment ago: the change is saved, and
    /// `properties` is empty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentItemDto {
    pub id: String,
    pub page_id: String,
    /// The `^id` (without the caret) of the block the comment is about; left out for a comment
    /// on the page itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    pub author: String,
    pub body: String,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentThreadDto {
    pub root: CommentItemDto,
    pub replies: Vec<CommentItemDto>,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentListResult {
    pub page_id: String,
    pub open_count: usize,
    pub threads: Vec<CommentThreadDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentsAddParams {
    pub page_id: String,
    pub body: String,
    /// The `^id` of the block the comment is about (with or without the caret; the block has it
    /// in the note already — `editor.command` `ensureBlockId` gives it one). Left out or blank:
    /// a comment on the page itself. Anything that is no block id (`[A-Za-z0-9-]+`) is refused.
    #[serde(default)]
    pub block_id: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub quote: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentsResolveParams {
    pub page_id: String,
    pub comment_id: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CommentsDeleteParams {
    pub page_id: String,
    pub comment_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageFootnoteDto {
    pub id: String,
    pub index: usize,
    pub text: String,
    pub inline: bool,
    pub ref_line: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub def_line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VaultPropertySummaryDto {
    pub key: String,
    pub value_type: String,
    pub count: usize,
    pub page_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PropertiesListResult {
    pub properties: Vec<VaultPropertySummaryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PropertiesManageParams {
    pub action: String,
    pub key: String,
    #[serde(default)]
    pub new_key: Option<String>,
    #[serde(default)]
    pub value_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PropertiesManageResult {
    pub ok: bool,
    pub modified_pages: usize,
    pub properties: Vec<VaultPropertySummaryDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BookmarkItemDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<BookmarkItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BookmarksListResult {
    pub items: Vec<BookmarkItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BookmarksSaveParams {
    pub items: Vec<BookmarkItemDto>,
    /// Snapshot of the bookmark list the caller last read. When provided, `bookmarks.save`
    /// performs a 3-way merge against the live `.brulion/bookmarks.json` so externally added
    /// bookmarks are preserved instead of overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_items: Option<Vec<BookmarkItemDto>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMergeParams {
    pub source_page_id: String,
    pub target_page_id: String,
    #[serde(default)]
    pub delete_source: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMergeResult {
    pub target_page: PageDetail,
    pub updated_links: usize,
    pub deleted_source: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageExtractParams {
    pub source_page_id: String,
    pub title: String,
    pub selection: String,
    #[serde(default)]
    pub embed: Option<bool>,
    #[serde(default)]
    pub folder_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageExtractResult {
    pub source_page: PageDetail,
    pub created_page: PageDetail,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageCreateUniqueParams {
    #[serde(default)]
    pub title_suffix: Option<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub template_path: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRandomParams {
    #[serde(default)]
    pub exclude_page_id: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageRandomResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageLinkMentionParams {
    pub source_page_id: String,
    pub target_page_id: String,
    #[serde(default)]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageLinkMentionResult {
    pub linked: bool,
    pub source_page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageSaveAttachmentParams {
    pub filename: String,
    pub base64_data: String,
    #[serde(default)]
    pub page_id: Option<String>,
    /// The page the caller adds the link to itself (`page.append`): when it can take none, the
    /// answer is its refusal and nothing is saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_page_id: Option<String>,
    /// Optional target vault folder (`""` / `"folder-pages"` for root) for importing dropped files
    /// directly into a folder instead of the default `attachments_folder`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageSaveAttachmentResult {
    pub path: String,
    pub embed_markdown: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesListMetaParams {
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PageMetaEntry {
    pub id: String,
    pub title: String,
    pub folder_id: String,
    pub folder_name: String,
    pub updated_at: String,
    pub updated_ms: i64,
    pub word_count: usize,
    pub backlink_count: usize,
    pub outgoing_link_count: usize,
    pub is_orphan: bool,
    pub encrypted: bool,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub open_tasks: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesListMetaResult {
    pub pages: Vec<PageMetaEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PagesBulkActionKind {
    AddTag,
    Favorite,
    Unfavorite,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesBulkActionParams {
    pub action: PagesBulkActionKind,
    pub page_ids: Vec<String>,
    #[serde(default)]
    pub tag: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PagesBulkActionResult {
    pub affected: usize,
    /// The notes that `delete` moved to the trash, as the caller named them: neither one that could
    /// not be deleted nor one that was not there.
    pub deleted_page_ids: Vec<String>,
    pub message: String,
}
