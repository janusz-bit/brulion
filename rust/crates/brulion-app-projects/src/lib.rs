//! Code mode's projects, worktrees, clones, scripts, `t3.json` configuration, editors, thread
//! settling/snoozing, and remote projects without Qt or an async runtime (Phase 7 — shared Rust
//! backend for Tauri v2 and Qt; ports `src/app/shell/codeprojects.{h,cpp}`, `codeworktrees.cpp`,
//! `codeclones.cpp`, `codeconfig.cpp`, `codeeditors.cpp`, `codescriptsmodel.{h,cpp}`,
//! `codethreads.{h,cpp}`, `remoteprojects.{h,cpp}`).
//!
//! All I/O, process spawning (`brulion_host::Spawner` via `brulion_app_code::runtime::Runner`),
//! HTTP (`brulion_host::Http`), clock (`brulion_host::Clock`), detached editor launching, and
//! vault/chat access come through narrow host traits ([`host`]); Qt signals and model changes are
//! collected as typed events (`take_events()`).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`projects`] (`codeprojects.{h,cpp}`) | [`CodeProjects`], [`Project`], [`Script`], [`ProjectRow`], [`ScriptRow`], [`CodeProjectsEvent`], [`slug`], [`merge_scripts`], [`icon_of`] |
//! | [`config`] (`codeconfig.cpp`) | [`Config`], [`parse_config`], [`preview_url_of`], [`clean_line`], [`file_url_from_local_path`] |
//! | [`worktrees`] (`codeworktrees.cpp`) | [`WorktreeLocation`], [`WorktreeRow`], [`BranchRow`], [`BranchItem`], [`BranchOffer`], [`parse_pull_request`], [`worktree_name`], [`branch_row`] |
//! | [`clones`] (`codeclones.cpp`) | [`CloneRow`], [`CloneSourceInfo`], [`HostedRepoRow`], [`RepoItem`], [`CloneOffer`], [`clone_status`] |
//! | [`editors`] (`codeeditors.cpp`) | [`KnownEditor`], [`EditorRow`], [`known_editors`], [`editor_arguments`], [`split_command`], [`split_windows_command`], [`batch_command_line`] |
//! | [`scriptsmodel`] (`codescriptsmodel.{h,cpp}`) | [`CodeScriptsModel`], [`ScriptModelRow`], [`ScriptsModelEvent`] |
//! | [`threads`] (`codethreads.{h,cpp}`) | [`CodeThreads`], [`ThreadStateView`], [`CodeThreadsEvent`] |
//! | [`remote`] (`remoteprojects.{h,cpp}`) | [`RemoteProjects`], [`Computer`], [`RemoteProjectEntry`], [`RemoteChangeRow`], [`RemoteBranchRow`], [`RemoteProjectsEvent`] |
//! | [`host`] | [`ProjectsFs`], [`Launcher`], [`BranchNamer`], [`Restorer`], [`ThreadsHost`], [`ThreadFileStat`] |
//! | [`testing`] | [`testing::FakeProjectsFs`], [`testing::FakeLauncher`], [`testing::FakeThreadsHost`] |

#![forbid(unsafe_code)]

pub mod clones;
pub mod config;
pub mod editors;
pub mod host;
pub mod projects;
pub mod remote;
pub mod scriptsmodel;
pub mod testing;
pub mod threads;
pub mod worktrees;

pub use clones::{CloneOffer, CloneRow, CloneSourceInfo, HostedRepoRow, RepoItem, clone_status};
pub use config::{
    CONFIG_DEBOUNCE_MS, CONFIG_POLL_MS, Config, MAX_CONFIG_BYTES, clean_line,
    file_url_from_local_path, parse_config, preview_url_of,
};
pub use editors::{
    EditorRow, KnownEditor, batch_command_line, editor_arguments, known_editors, split_command,
    split_windows_command,
};
pub use host::{BranchNamer, Launcher, ProjectsFs, Restorer, ThreadFileStat, ThreadsHost};
pub use projects::{
    BRANCH_NAME_TIMEOUT_MS, CodeProjects, CodeProjectsEvent, MAX_PROJECTS, MAX_SCRIPTS, NOTES_ID,
    Project, ProjectRow, SCRATCH_ID, Script, ScriptRow, clean_icon, icon_of, merge_scripts,
    script_from_json, script_to_json, slug, slug_or_empty,
};
pub use remote::{
    Computer, RemoteBranchRow, RemoteChangeRow, RemoteProjectEntry, RemoteProjects,
    RemoteProjectsEvent, TakenHerePredicate,
};
pub use scriptsmodel::{CodeScriptsModel, ScriptModelRow, ScriptsModelEvent};
pub use threads::{
    CodeThreads, CodeThreadsEvent, DEFAULT_AUTO_SETTLE_DAYS, TIDY_INTERVAL_MS, ThreadStateView,
};
pub use worktrees::{
    BranchItem, BranchOffer, BranchOfferKind, BranchRow, WorktreeLocation, WorktreeRow, branch_row,
    parse_pull_request, worktree_name,
};
