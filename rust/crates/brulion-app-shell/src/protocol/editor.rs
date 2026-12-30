//! Editor blocks, commands, Vim mode, spellcheck, writing assistant, block refs, and paste payloads.

use serde::{Deserialize, Serialize};

use super::NoteMode;

// ---- Editor Blocks & Journal --------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MarginTickKind {
    Reminder,
    Overdue,
    Agent,
    Conflict,
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct MarginTick {
    pub kind: MarginTickKind,
    pub label: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum EditorBlockKind {
    ListItem,
    Paragraph,
    Heading,
    Code,
    Table,
    Quote,
    Callout,
    Rule,
    Html,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlock {
    pub id: String,
    pub indent: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<EditorBlockKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_marker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_children: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_task: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overdue: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticks: Option<Vec<MarginTick>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_status: Option<String>,
    /// A task's words as the task list says them (`TaskItem::text`): `text` without the metadata,
    /// which only the Markdown parser can tell apart. It says whether a listed task is still the
    /// one on this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<String>,
    // The chips' words, in the UI's language: the rule of `recurrence` ("co tydzień w
    // poniedziałek") and the task's done and cancelled dates as the other chips say dates
    // ("wczoraj", "pt 4 gru").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_iso: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reminder_alarm: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depends_on: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
}

// ---- Editor Commands ----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum MoveDirection {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EditorCommand {
    #[serde(rename_all = "camelCase")]
    AppendBlock {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
        /// Markdown pasted into the new block, in the same command (one undo step): the add-a-block
        /// row's paste.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<BlockPaste>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instead_of: Option<ReplacedBlock>,
    },
    #[serde(rename_all = "camelCase")]
    UpdateBlock {
        block_id: String,
        text: String,
        /// The block's text as the editor showed it when the typing began. A block that reads
        /// otherwise by now — changed by another program, a sync, another window — is not
        /// written over: it stays as it is, `text` goes into a new block right below it, and the
        /// result names that block (`draftKeptAs`).
        ///
        /// An editor that still shows the text it saved last, with a marker the note has taken for
        /// the block's own (`- [ ] kup` reads "kup"), gives that text: `text` then replaces it with
        /// its markers, also where the last save went into a block beside this one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_text: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ToggleBlockFold {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ToggleBlockTask {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetMode {
        mode: NoteMode,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceSource {
        source: String,
    },
    #[serde(rename_all = "camelCase")]
    InsertBlockAfter {
        after_block_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
        /// As `appendBlock`'s `paste`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<BlockPaste>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instead_of: Option<ReplacedBlock>,
    },
    /// A new block right above `beforeBlockId` (at its depth unless `indent` says another), in one
    /// undo step: `insertBlockAfter` and a move up over the block, as Vim's `O` needs. The block
    /// itself stays as it is (id, children, fold).
    #[serde(rename_all = "camelCase")]
    InsertBlockBefore {
        before_block_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        indent: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_task: Option<bool>,
    },
    /// Markdown pasted into a block being edited (a converted `text/html` paste): `text` is the
    /// block's text as the editor holds it (its draft, as for `updateBlock`) and `markdown` goes
    /// over `from..to` of it (UTF-16 code units, after any task marker). One list item brings its
    /// text, not a second marker; several blocks become blocks after this one (the first joins
    /// the text before the caret, relative nesting kept, the text after the caret goes to the end
    /// of the last one). One undo step; the result's `focus` says where the caret goes.
    #[serde(rename_all = "camelCase")]
    PasteMarkdown {
        block_id: String,
        /// As `updateBlock`'s `baseText`: a block changed meanwhile is not written over, the
        /// paste goes into a new block below it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_text: Option<String>,
        text: String,
        from: usize,
        to: usize,
        markdown: String,
        /// The clipboard's own text, not the Markdown of converted HTML: a single list item
        /// behind other text keeps its dash (`Temp: - 5 degrees`), as it is only a marker where
        /// the block starts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plain: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    SplitBlock {
        block_id: String,
        /// Split position in UTF-16 code units relative to the block's display text (after any task marker).
        offset: usize,
    },
    #[serde(rename_all = "camelCase")]
    MergeWithPrevious {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteBlock {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    IndentBlock {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    OutdentBlock {
        block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    MoveBlock {
        block_id: String,
        direction: MoveDirection,
    },
    #[serde(rename_all = "camelCase")]
    MoveBlockTo {
        block_id: String,
        target_gap: usize,
        target_depth: usize,
    },
    #[serde(rename_all = "camelCase")]
    MoveRange {
        first_block_id: String,
        last_block_id: String,
        target_gap: usize,
        target_depth: usize,
    },
    #[serde(rename_all = "camelCase")]
    RemoveRange {
        first_block_id: String,
        last_block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    IndentRange {
        first_block_id: String,
        last_block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    OutdentRange {
        first_block_id: String,
        last_block_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SetTaskStatus {
        block_id: String,
        status: String,
    },
    #[serde(rename_all = "camelCase")]
    SetBlockPriority {
        block_id: String,
        priority: String,
    },
    #[serde(rename_all = "camelCase")]
    SetBlockDate {
        block_id: String,
        /// `"due"` | `"scheduled"` | `"start"` | `"reminder"` | `"recurrence"`
        kind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alarm: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        recurrence: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetBlockDependency {
        block_id: String,
        /// `"add"` | `"remove"`
        action: String,
        dependency_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_block_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    EnsureBlockId {
        block_id: String,
    },
    Undo,
    Redo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorOpenParams {
    pub page_id: String,
    #[serde(default)]
    pub mode: Option<NoteMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorCommandParams {
    pub page_id: String,
    pub command: EditorCommand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorStateResult {
    pub page_id: String,
    pub mode: NoteMode,
    pub blocks: Vec<EditorBlock>,
    pub source: String,
    /// After an `updateBlock` whose block had changed under the typing (`baseText`): the id of
    /// the new block that holds what was typed, right below the block left as it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_kept_as: Option<String>,
    /// After a `pasteMarkdown` and after a command that makes a block (`appendBlock`,
    /// `insertBlockAfter`, `insertBlockBefore`): the block and caret (UTF-16 code units of its
    /// text) to edit next. After a `splitBlock` only when it put a line break into the block's code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<EditorFocus>,
    /// The note is encrypted and locked, so `blocks` and `source` are empty. After an
    /// `editor.command`: its time was over a moment ago, and the change is saved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// After an `editor.command`: the blocks it made, took away or gave another text. A block that
    /// is otherwise in `blocks` than the window had it, and not here, was changed by somebody else
    /// (another program, another view of the page).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<BlockChange>,
}

/// What a command itself did to a block (`EditorStateResult::changes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlockChange {
    pub block_id: String,
    /// The block's `text` when the command came to it; none: the command made the block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Its `text` after the command; none: the command took the block away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// Markdown to paste into a block just made (`appendBlock`, `insertBlockAfter`): the rules of
/// `pasteMarkdown`, over the empty point `at` (UTF-16 code units of the block's `text`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BlockPaste {
    pub markdown: String,
    pub at: usize,
    /// As `pasteMarkdown`'s `plain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plain: Option<bool>,
}

/// The block a new one is made instead of (`appendBlock`, `insertBlockAfter`): an "add a block" row
/// that was saved while it stayed open, and then moved in or out or made a task. It goes in the same
/// command, so the note has the row's text throughout, and one undo step brings the old block back.
/// Its children stay, one level up. A block that is gone already is no error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReplacedBlock {
    pub block_id: String,
    /// Its `text` as the window has it. A block that reads otherwise by now stays, beside the new
    /// one: another program has written into it.
    pub reads: String,
}

/// A caret in a block's text as the editor shows it (after any task marker).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorFocus {
    pub block_id: String,
    /// UTF-16 code units.
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimFeedParams {
    pub text: String,
    pub line: usize,
    pub column: usize,
    #[serde(default)]
    pub mode: Option<String>,
    pub key: String,
    #[serde(default)]
    pub ctrl: Option<bool>,
    #[serde(default)]
    pub alt: Option<bool>,
    #[serde(default)]
    pub shift: Option<bool>,
    /// The page the text is of. The engine forgets what it holds when encrypted notes lock, if a
    /// key was pressed in one; without a page the text counts as one of theirs.
    #[serde(default)]
    pub page_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimPositionDto {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimFeedResult {
    pub text: String,
    pub line: usize,
    pub column: usize,
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_start: Option<VimPositionDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_end: Option<VimPositionDto>,
    pub status_text: String,
    pub command_buffer: String,
    pub handled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimResetParams {
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct VimResetResult {
    pub mode: String,
}

// ---- Milestone 6A: Spellcheck, Writing Assistant, Block Refs, Headings & Input Rules -----------

/// One misspelled word of a `spell.check` text: its UTF-16 range and the word as written. Its
/// corrections are not part of the mark (computing them costs far more than the check): the
/// editor asks `spell.suggest` for the one word whose popover opens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellMarkDto {
    pub from: usize,
    pub to: usize,
    pub word: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckParams {
    pub text: String,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckResult {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub marks: Vec<SpellMarkDto>,
    pub dictionary_words: Vec<String>,
}

/// `spell.checkBatch`: checks multiple block texts in one RPC call, sharing the compiled
/// dictionaries, cached notebook vocabulary, and per-word lookup verdicts across all items.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckBatchParams {
    pub texts: Vec<String>,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
}

/// Batched spelling marks corresponding 1:1 with `SpellCheckBatchParams.texts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellCheckBatchResult {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub results: Vec<Vec<SpellMarkDto>>,
    pub dictionary_words: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellWordParams {
    pub word: String,
}

/// `spell.suggest`: corrections of one word, in the languages of the request (the spelling
/// languages when `languages` is left out), as `spell.check` would check it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellSuggestParams {
    pub word: String,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
}

/// Up to five corrections of `word`, the best first; empty when no dictionary of the languages
/// has one (or spell checking is off).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellSuggestResult {
    /// The word as the request gave it (trimmed), so an answer can be matched to its question.
    pub word: String,
    pub suggestions: Vec<String>,
}

/// Availability of a real Hunspell dictionary for one spelling language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellDictionaryStatusDto {
    /// Primary language subtag (`"en"`, `"pl"`, `"de"`, …).
    pub language: String,
    /// True when a real Hunspell `.aff`/`.dic` dictionary is available for `language`.
    pub available: bool,
    /// Matched dictionary identifier (e.g. `"pl_PL"`, `"en_US"`), when `available` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellConfigResult {
    pub enabled: bool,
    pub languages: Vec<String>,
    pub dictionary_words: Vec<String>,
    /// True when at least one real Hunspell dictionary is available on this host.
    #[serde(default)]
    pub available: bool,
    /// Per-language real dictionary availability so the UI can explain missing dictionaries.
    #[serde(default)]
    pub dictionaries: Vec<SpellDictionaryStatusDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SpellSetConfigParams {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub languages: Option<Vec<String>>,
    #[serde(default)]
    pub dictionary_words: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingPresetDto {
    pub id: String,
    pub instruction: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingPresetsResult {
    pub presets: Vec<WritingPresetDto>,
    pub max_text: usize,
    pub max_context: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingDiffChangeDto {
    /// `"same"` | `"removed"` | `"added"`
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingDiffParams {
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingDiffResult {
    pub changes: Vec<WritingDiffChangeDto>,
}

/// The editor's writing assistant asked for a run: what `ai_writing_run` of the desktop app takes.
/// `writing.request` builds what the model is told from it; `writing.finish` cleans the model's
/// `answer` for the note and diffs it against `text`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingRunParams {
    /// `"rewrite"` | `"continue"` | `"summarize"`
    #[serde(default)]
    pub action: String,
    /// A preset of `writing.presets`, or `"translate"` with `targetLanguage`.
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub target_language: String,
    /// The user's own words.
    #[serde(default)]
    pub instruction: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub inline: bool,
    /// `writing.finish` only: the model's answer.
    #[serde(default)]
    pub answer: String,
}

/// The request for the model that a [`WritingRunParams`] makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingRequestResult {
    /// Why nothing can be sent ("" when it can): no text, a text too long, nothing to do. Then the
    /// other fields are empty: no prompt is built for a request that is not sent.
    pub problem: String,
    pub system: String,
    /// The one user message: the task, the user's own words, the note's text in its tags.
    pub message: String,
    /// The answer's token budget: at most 16000 (`brulion_writing::request`).
    pub max_tokens: u32,
    pub effort: String,
}

/// The model's answer as it goes into the note, and what it changes in the text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WritingFinishResult {
    /// Why the answer is not taken ("" when it is): the answer or the text is longer than
    /// `brulion_writing::MAX_ANSWER`.
    pub problem: String,
    pub result: String,
    /// What "Replace" writes in place of `text` (`brulion_writing::replacement`): the text and the
    /// continuation joined by the rules of the note, or the result with the text's own blanks.
    pub replacement: String,
    pub diff: Vec<WritingDiffChangeDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlocksParams {
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlockRefDto {
    pub page_id: String,
    pub page_title: String,
    pub block_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_id: Option<String>,
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorBlocksResult {
    pub items: Vec<EditorBlockRefDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorHeadingsParams {
    #[serde(default)]
    pub page_title: Option<String>,
    #[serde(default)]
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorHeadingRefDto {
    pub page_id: String,
    pub page_title: String,
    pub heading: String,
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorHeadingsResult {
    pub items: Vec<EditorHeadingRefDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorInputRuleParams {
    pub text: String,
    pub cursor: usize,
    #[serde(default)]
    pub typed: Option<usize>,
    #[serde(default)]
    pub source_mode: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorInputRuleResult {
    pub matched: bool,
    pub from: usize,
    pub to: usize,
    pub replace: String,
}

/// `editor.pasteHtml`: HTML from the clipboard (`text/html`) and its `text/plain`, to Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorPasteHtmlParams {
    pub html: String,
    /// The clipboard's `text/plain` (empty when it had none).
    #[serde(default)]
    pub text: String,
}

/// What `editor.pasteHtml` made of a paste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PasteHtmlOutcome {
    /// `markdown` holds the converted text.
    Converted,
    /// Brulion's own copy: its text is the Markdown it was made from.
    OwnCopy,
    /// The plain text already reads as Markdown (Obsidian, a code editor): it is what was meant.
    TextIsMarkdown,
    /// The HTML carries nothing the plain text lacks (a code editor's coloured spans).
    NoStructure,
    /// The HTML holds no text.
    Empty,
    /// Over `MAX_PASTE_HTML_BYTES`: not converted.
    TooLarge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct EditorPasteHtmlResult {
    pub outcome: PasteHtmlOutcome,
    /// The Markdown to paste (only with `converted`), without a trailing line break.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    /// Pictures left out: only absolute http(s) addresses stay.
    pub dropped_images: u32,
}
