//! A project's files for the "Code" mode (docs/CODE-FILES.md) — the port of the C++ core module
//! `codefiles` (`src/core/codefiles`):
//!
//! * [`prepare_query`], [`match_path`], [`score_path`] — the file picker's fuzzy matcher (base-
//!   name hits first, consecutive runs, word and path-separator starts, case; Polish letters
//!   folded);
//! * [`FileIndex`] — the files and folders of a folder, from `git ls-files -z` or a walk of the
//!   folder (lent: [`WalkFs`]), bounded, sorted, queried by fuzzy match;
//! * [`SearchOptions`], [`ripgrep_arguments`], [`parse_ripgrep_line`], [`git_grep_arguments`],
//!   [`parse_git_grep`], [`search_text`], [`match_ranges`] — the project search (the host runs
//!   the programs);
//! * [`read_for_viewer`] (the file lent: [`ViewerFs`]), [`shape_of`], [`encode_edited`],
//!   [`language_for_path`], [`parse_file_link`], [`relative_inside`], [`mention_at`],
//!   [`with_mention`], [`hash_at`], [`mentioned_paths`], [`dropped_files`], [`review_comment`] —
//!   the viewer's and the composer's helpers;
//! * [`lex_code_line`] — syntax colours of code, a table-driven lexer per language (and shell
//!   sessions, `console`); [`language_for_fence`] — a Markdown fence's info string as the lexer's
//!   language.
//!
//! # Where it matches Qt on purpose
//!
//! The differential test `tests/qt_oracle.rs` runs the C++ module and this crate on the same
//! inputs (the C++ tests' and generated paths, queries, rg/git grep output, links, mentions,
//! lines of code in every language) and compares the answers.
//!
//! * The matcher, the lexers and the mentions walk UTF-16 units and test each with `QChar`'s
//!   rules (a surrogate is no letter); scores and spans are the C++'s, positions are converted
//!   to bytes at the end (R5). Lengths and limits count UTF-16 units: 64 and 512 of the matcher,
//!   400 of a search line, 10 000 of a lexed line, 40 of a review label.
//! * Paths sort in UTF-16 order (`QString`'s `operator<`); text is read as `QString::fromUtf8`
//!   reads it; JSON as `QJsonDocument` does (`brulion-qtjson`); file: links as `QUrl` does
//!   (`brulion-qurl`); `QByteArray::fromBase64` and `QByteArrayView::toInt` as Qt has them.
//!
//! # Differences
//!
//! * Positions, carets, ranges and spans are byte offsets (R5); one that would fall inside a
//!   surrogate pair (a query matching half of an emoji) stands at its character's start.
//! * Regular expressions are fancy-regex's (PCRE's common syntax; a pattern's error message is
//!   fancy-regex's, not PCRE2's).
//! * The folder walk, the viewer's file and a relative folder's base are the host's: the walk
//!   sorts what [`WalkFs`] lists (`QDir::Name | QDir::DirsLast`), and [`relative_inside`] takes
//!   the folder as absolute (no current directory here).

#![forbid(unsafe_code)]

mod fileindex;
mod fuzzy;
mod highlight;
mod languages;
mod qchar;
mod search;
mod viewer;

pub use fileindex::{
    DEFAULT_MAX_ENTRIES, DirEntry, FileIndex, Hit, Kinds, MAX_WALK_DEPTH, WalkFs,
    clean_relative_path, skipped_folder,
};
pub use fuzzy::{
    FuzzyMatch, FuzzyQuery, MAX_PATH_LENGTH, MAX_QUERY_LENGTH, fold_unit, match_path,
    prepare_query, score_path,
};
pub use highlight::{
    CodeSpan, CodeState, CodeToken, code_token_name, has_syntax, language_for_fence, lex_code_line,
};
pub use search::{
    MAX_LINE_LENGTH, SearchExpression, SearchMatch, SearchOptions, clipped, git_grep_arguments,
    match_ranges, match_ranges_of, parse_git_grep, parse_ripgrep_line, pattern_error,
    ripgrep_arguments, search_expression, search_text,
};
pub use viewer::{
    Dropped, FileKind, FileLink, FileStat, MAX_VIEW_BYTES, MentionAt, TextShape, ViewerFile,
    ViewerFs, dropped_files, encode_edited, hash_at, hash_end, is_picture_name, language_for_path,
    looks_binary, mention_at, mention_end, mentioned_paths, parse_file_link, read_for_viewer,
    relative_inside, review_comment, review_label, shape_of, table_separator, threads_named,
    with_hash, with_mention,
};
