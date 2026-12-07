//! Code mode's logic — the Rust side of `src/app/gitpanel` and `src/app/codefiles` (docs/CODE.md,
//! docs/CODE-GIT.md, docs/CODE-FILES.md; docs/RUST.md Phase 7 "Code mode's logic"): no Qt, no
//! drawing, no I/O, processes or clock of its own. What the C++ host gives (processes, the folder
//! watcher, timers, the project's files) comes through `brulion-host`'s traits and the host
//! traits of this crate; the C++'s signals are returned events.
//!
//! Text is UTF-8 and every position is a byte offset (R5); UTF-16 positions the QML sees are
//! converted only in a facade (`brulion-text-offsets`).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`diff`] (`ui/diffhelper.cpp`'s `diffSequences`) | [`diff::diff_sequences`], [`diff::DiffOp`] |
//! | [`codegit`] (`codegit.{h,cpp}`) | [`codegit::CodeGit`] (async controller & state machine: refreshes, action queue, diff/patch/AI PR questions, comparisons, branches, worktrees, checkpoints, files/hunks/lines, merges/rebases, stashes, watcher/timer [`codegit::CodeGitEvent`]s), [`codegit::PanelState`] (`primary_action`, `unavailable_reason`, `commit_mode_for`), [`codegit::change_rows`], [`codegit::turn_rows`], [`codegit::branch_name_for`], [`codegit::when_text`] |
//! | [`gitclient`] (`gitcli/client.cpp`, `client_history.cpp`) | [`gitclient::GitClient`]: `repository`, `status` (including temp-index untracked line counts), `branches`, `worktrees`, `commit_all`, `push`, `pull`, `fetch`, `create_branch`, `checkout`, worktrees, `create_pull_request`, `log`, `merge_base`, `default_branch`, `remotes`, `pull_request_target`, `pull_request_for`, `init_repository`, `publish`, `running`, `stop` |
//! | [`gitfiles`] (`gitcli/client_files.cpp`) | [`gitfiles::CommitRequest`], [`gitfiles::HunkAction`], [`gitfiles::Resolution`], [`gitfiles::RangeHunkRequest`], `GitClient::file_texts`, `stage`, `unstage`, `discard`, `resolve`, `apply_hunk`, `revert_hunk`, `stage_hunk_of`, `apply_lines`, `conflict_markers`, `commit` |
//! | [`gitcheckpoints`] (`gitcli/checkpoints.cpp`) | [`gitcheckpoints::ChangesReport`], [`gitcheckpoints::RestoreReport`], [`gitcheckpoints::CheckpointList`], `GitClient::new_checkpoint_id`, `checkpoint_ref`, `checkpoint`, `changes_since`, `changes_between`, `revert_between`, `restore`, `drop_checkpoints`, `checkpoints` |
//! | [`gitops`] (`gitcli/client_operations.cpp`, `clone.cpp`) | [`gitops::Operation`], [`gitops::StashList`], [`gitops::HostedRepositoryList`], `GitClient::operation_in`, `abort_operation`, `continue_operation`, `skip_operation`, `stashes`, `stash_push`, `stash_apply`, `stash_drop`, `clone_repository`, `repository_list` |
//! | [`diffrows`] (`gitdiffrows.{h,cpp}`) | [`diffrows::diff_rows`], [`diffrows::find_rows`], [`diffrows::longest_line`], [`diffrows::line_html`], [`diffrows::tree_rows`], [`diffrows::review_comment`], [`diffrows::selected_ranges`], [`diffrows::language_of`] |
//! | [`files`] (`codefiles.cpp`, the `CodeFiles` singleton) | [`files::link_target`], [`files::absolute_path`], [`files::relative_paths`], [`files::with_recent`], [`files::recent_key`], [`files::file_icon`] |
//! | [`index`] (`codefileindex.cpp`) | [`index::FileIndexCache`], [`index::CodeFileIndex`], [`index::file_rows`] |
//! | [`document`] (`codefiledocument.cpp`) | [`document::CodeFileDocument`], [`document::line_segments`], [`document::line_html`], [`document::archive_lines`] |
//! | [`table`] (`codefiletable.cpp`) | [`table::CodeFileTable`], [`table::table_of`] |
//! | [`search`] (`codesearch.cpp`) | [`search::CodeSearch`], [`search::match_html`] |
//! | [`highlighter`] (`codehighlighter.cpp`'s logic) | [`highlighter::CodeHighlighter`], [`highlighter::diff_tints`] |
//! | [`runtime`] (`codefilesbackground_p.h`, the processes of `gitcli::Client`) | [`runtime::Runner`], [`runtime::Background`], [`runtime::on_background`], [`runtime::ModelEvent`], [`runtime::git_command`] |
//! | [`host`] | [`host::CodeFs`], [`host::DocServices`] |
//! | [`testing`] | [`testing::FakeFs`], [`testing::FakeBackground`], [`testing::FakeServices`] |
//!
//! # Differences
//!
//! `QVariantMap` rows are structs with the keys as fields; each module lists its own differences
//! from the C++.

#![forbid(unsafe_code)]

pub mod codegit;
pub mod diff;
pub mod diffrows;
pub mod document;
pub mod files;
pub mod gitcheckpoints;
pub mod gitclient;
pub mod gitfiles;
pub mod gitops;
pub mod highlighter;
pub mod host;
pub mod index;
pub mod runtime;
pub mod search;
pub mod table;
pub mod testing;
