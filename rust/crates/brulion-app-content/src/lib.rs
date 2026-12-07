//! The content area's logic — the Rust side of `src/app/content` (docs/UI.md "Navigation",
//! docs/RUST.md Phase 7 "the content area's logic"): the list models the content views show, as
//! rows of plain structs with every QML role a field, their changes as [`events::ModelEvent`]s,
//! and what they read from the notebook through the [`host::ContentHost`] trait. No Qt, no
//! drawing, no I/O or clock of its own.
//!
//! Text is UTF-8 and positions are byte offsets (R5); the C++'s UTF-16 highlight positions are
//! converted only in a facade (`brulion-text-offsets`).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`events`] | [`events::ModelEvent`], [`events::Roles`], [`events::ListView`] |
//! | [`listcore`] (`workspacemodel.h/.cpp`) | [`listcore::ListCore::apply_rows`] (`applyRows`), [`listcore::WorkspaceList`] (`WorkspaceListModel`: refresh, `active`, stale rows, index-change filtering) |
//! | [`host`] | [`host::ContentHost`], [`host::Route`], [`host::CalendarItem`], [`host::RemoteVersion`] |
//! | [`fake_host`] | [`fake_host::FakeContentHost`]: the tests' notebook over a real `VaultIndex` |
//! | [`journal`] (`journallistmodel.h/.cpp`) | [`journal::JournalListModel`]: today first, then the earlier days with a note, kept while their file exists |
//! | [`pagelist`] (`pagelistmodel.h/.cpp`) | [`pagelist::PageListModel`]: All pages, sorted, filtered, by folder; [`pagelist::backlink_counts`] |
//! | [`taglist`] (`taglistmodel.h/.cpp`) | [`taglist::TagListModel`] |
//! | [`outline`] (`outlinemodel.h/.cpp`) | [`outline::OutlineModel`] over an [`outline::OutlineSource`] |
//! | [`search`] (`searchmodel.h/.cpp`) | [`search::SearchResultModel`]: notes, attachments, search by meaning, excerpts rendered |
//! | [`refs`] (`refmodels.h/.cpp`) | [`refs::BacklinksModel`], [`refs::TagBlocksModel`]: references grouped by page |
//! | [`history`] (`historymodel.h/.cpp`) | [`history::HistoryModel`]: a page's versions (device, GitHub, server) |
//! | [`chat`] (`chatmodels.h/.cpp`) | [`chat::ChatListModel`], [`chat::ChatMessageModel`], [`chat::split_live_tail`], [`chat::shown_tail`], [`chat::MessageRenderer`] |
//! | [`pagetools`] (`pagetools.h/.cpp`) | [`pagetools::PageTools`]: rename impact, summary, links, calendar marks, exports |
//! | [`util`] (`contentutil.h/.cpp`) | [`util::link_mention`], [`util::search_terms`], [`util::match_positions`], [`util::plain_text`], [`util::render_context`], [`util::human_size`], [`util::short_age`], [`util::normalize_tag`], [`util::page_tags`] … |
//!
//! # Differences
//!
//! Timers are state the host drives (`pending_refresh_ms` / `fire_timer`); the workspace's
//! signals are the models' `on_*` calls; `QVariantMap` results are typed structs; highlight
//! positions are byte offsets of the matched characters.

#![forbid(unsafe_code)]

pub mod chat;
pub mod events;
pub mod fake_host;
pub mod history;
pub mod host;
pub mod journal;
pub mod listcore;
pub mod outline;
pub mod pagelist;
pub mod pagetools;
pub mod refs;
pub mod search;
pub mod taglist;
pub mod util;
