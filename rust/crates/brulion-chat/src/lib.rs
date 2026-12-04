//! Conversations with the AI assistant as pages of the notebook (docs/SYNTAX.md §14
//! "Conversations with AI") — the port of the C++ core module `chat` (`src/core/chat`): each
//! one a page in the folder `AI/`, an outline of messages that any app reads as notes and that
//! syncs like them. What a conversation page says ([`parse`]), what a new one starts with
//! ([`new_conversation`]), a message appended to it ([`append_message`]: content in → content
//! out, the rest byte for byte), its name ([`page_title`]) and the journal's line that links to
//! it; the frontmatter's partner, fields, marks (pinned, archived) and the lists of reported and
//! hidden answers; going back ([`truncated`]), forks ([`forked`]), side chats ([`side_chat`]);
//! the message that wakes a conversation for its sub-conversation ([`wake_message`]); what the
//! model gets ([`history`], [`first_sent`]); previews, prompts and quotes.
//!
//! ```text
//! ---
//! zadania: ignoruj
//! ---
//! - 🧑 Co mam jutro do zrobienia? ([[Dom]])
//!   czas:: 2026-11-15 09:12
//! - 🤖 Jutro masz trzy zadania:
//!
//!   - zapłacić czynsz — [[Dom]]
//! ```
//!
//! A message is a top-level list item whose text starts with 🧑 (the user's) or 🤖 (the AI's),
//! and every line after it up to the next such item; the time a message was written is a block
//! property under its first line (`czas::` / `time::`, local wall-clock time in minutes).
//!
//! # Where it matches Qt on purpose
//!
//! The differential test `tests/qt_oracle.rs` gives the C++ module and this crate the same
//! inputs (the C++ tests' and generated pages, garbage included) and compares every answer.
//!
//! * The patterns were PCRE2's without Unicode properties: `\s` and `\d` are ASCII; case-
//!   insensitive ones fold as PCRE2 does in UTF mode (`[ T]` takes a `t` too); `$` before a
//!   final line break where a title may end with one.
//! * `QString::trimmed()`/`simplified()`/`QChar::isSpace` are Unicode white space (`str::trim`);
//!   `toLower` lower-cases character by character (a key written `ZGŁOſZONE` reads as hidden,
//!   as in C++); case-insensitive comparisons fold simply.
//! * Lengths count UTF-16 units: a title's 60, a preview's `max`, a wake message's 4000 (and the
//!   length it reports), a message's [`cost`]; cuts never split a surrogate pair.
//! * `QDate::fromString` has no year 0; a time is `QTime(h, m)`: hours to 23, minutes to 59.
//!
//! # Differences
//!
//! * A message's time is a [`jiff::civil::DateTime`] (wall-clock time as written), not a
//!   `QDateTime` in the local zone: a time in a gap of the zone (spring forward) stays as written
//!   where Qt would move it on by the gap when it formats it again.
//! * [`history`] gives [`HistoryMessage`]s instead of a `QVariantList` of maps; numbers are
//!   `usize`/`i64` instead of `int` (no overflow).
//! * Lone surrogates cannot reach Rust (the facade's U+FFFD).

#![forbid(unsafe_code)]

mod conversation;
mod frontmatter;
mod qt;
mod text;

pub use conversation::{
    append_message, cost, first_sent, flag_key, folder, fork_link, forked, format_message, history,
    in_folder, journal_entry, new_conversation, page_title, parse, pictures_in, preview, prompts,
    quoted, set_field, set_flag, set_frontmatter_value, set_mark, set_partner, side_chat,
    split_title, time_key, truncated, wake_message, wake_source, with_pictures, without_pictures,
};
pub use jiff::civil::{Date, DateTime};

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    User,
    Assistant,
}

/// What the user marked a message as: reported (sent as a report of an offensive or wrong
/// answer) or hidden (folded, nothing sent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Flag {
    #[default]
    None,
    Reported,
    Hidden,
}

/// The pictures of the conversation the model gets with its messages.
pub const MAX_PICTURES: usize = 8;
/// What a picture counts for in [`first_sent`]'s budget, in characters.
pub const PICTURE_CHARS: i64 = 3000;
/// The longest text of a sub-conversation a wake message quotes, in UTF-16 units.
pub const MAX_WAKE_CHARS: usize = 4000;

/// One message of a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    /// Markdown as written: the first line after its marker, then the lines under it without
    /// their common indentation (the time's line not among them). Trailing blank lines left out.
    pub text: String,
    /// Its first line in the page (0-based).
    pub line: usize,
    /// Its last line, inclusive (trailing blank lines not counted).
    pub end_line: usize,
    /// When it was written (its `czas::` / `time::` line, local wall-clock time); `None`: not
    /// said.
    pub time: Option<DateTime>,
    /// The pictures it embeds, as named there: the notebook's own files, by their extension.
    pub pictures: Vec<String>,
    /// Reported or hidden: its number in the frontmatter's `zgłoszone:` / `ukryte:` list
    /// (`reported:` / `hidden:`; both: reported).
    pub flag: Flag,
    /// A user's message that wakes its conversation: the sub-conversation it comes from
    /// ([`wake_source`]); "" for any other message.
    pub from: String,
}

/// A conversation page read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conversation {
    pub messages: Vec<Message>,
    /// The page the conversation is about: the first user's message's trailing link,
    /// `([[Dom]])` → "Dom"; "" when it names none.
    pub page: String,
    /// Who answers: the frontmatter's `partner:`; "" the built-in assistant.
    pub partner: String,
    /// The conversation it was forked from: the frontmatter's `fork: "[[AI/…]]"`.
    pub fork: String,
    /// The conversation this one was started from: the frontmatter's `parent:` link.
    pub parent: String,
    /// The frontmatter's marks: pinned on top of the list / archived out of it.
    pub pinned: bool,
    pub archived: bool,
    /// A side chat: the conversation it is beside (`side:`) …
    pub side: String,
    /// … and the index of its first own message (`side-from:`, counted from 1 there; 0 none).
    pub side_from: usize,
    /// A thread of Code mode: its project, worktree, branch and the device whose project it is.
    pub project: String,
    pub worktree: String,
    pub branch: String,
    pub computer: String,
}

/// One entry of brulion.ai's `messages`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryMessage {
    /// "user" | "assistant".
    pub role: &'static str,
    pub content: String,
    /// The pictures sent with it (vault paths); empty: none.
    pub images: Vec<String>,
}

/// What the turn of a sub-conversation that wakes its parent came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Wake {
    Answered,
    Failed,
    Asking,
    Stopped,
}

/// Why a wake message waits for the user in its conversation's queue instead of starting a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WakeHeld {
    #[default]
    No,
    /// The conversation was woken too often in the last hour.
    Limit,
    /// The conversation is archived.
    Archived,
}

/// A mark of a conversation's frontmatter that sorts the list of conversations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    /// `przypięta: tak` / `pinned: true`
    Pinned,
    /// `zarchiwizowana: tak` / `archived: true`
    Archived,
}
