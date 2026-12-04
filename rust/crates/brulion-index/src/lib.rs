//! Brulion's notebook index — the Rust side of `src/core/index` (`index.h`): [`VaultIndex`], the
//! incremental in-memory index of a vault's notes (link resolution, backlinks, unlinked
//! references, block ids, tags as page links, tasks and their dependencies, reminders, journals,
//! attachments, full-text search, suggestions, page-property keys and values, the graph,
//! relocation plans), the query language, and the index cache on the device.
//!
//! | Module (C++ source) | API |
//! |---|---|
//! | [`vaultindex`] (`vaultindex.h`, `vaultindex_p.h`, `vaultindex.cpp`) | [`VaultIndex`]: `update` / `remove` / `rename` / `clear` / `set_config`, batches ([`Links`], `begin_batch` / `end_batch`), `take_changed`, `version` / `serial` / `changes_since` → [`IndexChanges`], loading elsewhere (`prepare`, `prepare_save`, `prepare_parsed` → [`PreparedNote`], `update_prepared`, `reserve_sequence`, `adopt_search`), the full-text upkeep (`search_step`, `take_search_job` → [`SearchJob`], `apply_search_job`, `flush_search`, `pending_search_documents`); [`Entry`]; the result types ([`Backlink`], [`ResolvedLink`], [`TaskRef`], [`ReminderRef`], [`JournalRef`], [`TagCount`], [`SearchHit`], …); [`content_key`], [`parse_fingerprint`], [`is_indexable`], [`reads_text`] |
//! | [`views`] (`vaultindex_views.cpp`) | notes, links (`resolve_link`, `resolve_link_part`, `note_folder`, `outgoing_links`, `backlinks`, `links_to`, `unlinked_references`, `missing_pages`, `link_target`, `tag_target`), tags as page links (`resolve_tag`, `tags_naming`, `tag_references`, `tags_to`), lists (`paths`, `attachments`, `tags`, `tasks`, `reminders`, `journals`, `notes_with_queries`), `block_by_id`, `search`, `suggest_pages` / `suggest_tags` / `suggest_blocks`, `graph` |
//! | [`properties`] (`properties.cpp`) | `property_keys`, `property_values` |
//! | [`taskdeps`] (`taskdeps.cpp`) | `tasks_with_id`, `has_task_id`, `is_task_blocked`, `is_task_blocking`, `task_dependencies`, `running_clocks` |
//! | [`relocate`] (`relocate.cpp`) | [`relocate::RelocationPlan`], [`relocate::RelocationPlanner`], `plan_relocation` |
//! | [`resolve`] (`resolve_p.h`, `resolve.cpp`) | [`resolve::NameTable`], [`resolve::ResolvePlan`], the keys (`path_key`, `link_key`, …) |
//! | [`search`] (`searchindex.h`) | [`search::SearchIndex`] (BM25+, prefix and fuzzy terms), its snapshot and the cache's search section ([`search::SearchEncoder`], [`search::SearchDecoder`]) |
//! | [`query`] (`query.h`, `queryparse.cpp`, `querymessages.cpp`) | [`query::parse_query`], the query types, key tokens, names in query blocks |
//! | [`queryrun`] (`queryrun.cpp`, `querycache.h`) | [`run_query`], [`QueryCache`], [`query_resolves_names`] |
//! | [`notecache`] (`notecache.h`) | [`notecache::IndexFollower`], [`notecache::NoteCache`] |
//! | [`tasktime`] (`tasktime.h`) | [`tasktime::summarize_time`], [`tasktime::task_spent_seconds`] |
//! | [`indexcache`] (`indexcache.h`, `indexcache_p.h`) | the cache file: [`indexcache::Identity`], [`indexcache::Reader`], [`indexcache::Writer`], the note codec |
//! | [`snapshot`] (`indexcache.h`'s `Snapshot`, `SnapshotTaker`) | [`snapshot::SnapshotTaker`], [`snapshot::take_snapshot`], [`snapshot::encode_index`] |
//! | [`unlinked`], [`suggest`], [`textutil`], [`smallsets`] (`*_p.h`) | the internals: mentions, name ranking, excerpts, compact path sets |
//! | [`access`] (`IndexAccess`) | build counts and the whole state as lines (tests) |
//!
//! # The API in Rust (docs/RUST.md "brulion-index")
//!
//! * **No QObject, no timers, no threads** (R7). `changed()` is [`VaultIndex::take_changed`] (the
//!   host asks once per event-loop turn) and the value [`VaultIndex::end_batch`] returns; the
//!   full-text index's background work is driven by the host ([`VaultIndex::search_step`] with
//!   an `out_of_time` callback as its clock, or jobs it runs on its threads); the relocation
//!   planner, the snapshot taker and the cache writer step the same way.
//! * **Owned data.** Results are values: paths are `Arc<str>` ([`SharedPath`], the C++'s
//!   implicitly shared `QString`), the derived lists `Arc<Vec<_>>` patched copy-on-write as Qt
//!   detaches a shared `QList`, a task in a result is the parse's `Arc<Task>`. A note's record
//!   ([`Entry`]) is immutable once filed and shared with the lists and the cache's snapshots; the
//!   resolution of its links lives beside it. [`VaultIndex`] is `Send` (not `Sync`: the C++'s
//!   const methods that build lists on first use are `&self` over a `RefCell`).
//! * **Incremental updates as values:** [`VaultIndex::changes_since`] → [`IndexChanges`],
//!   [`notecache::IndexFollower`] / [`notecache::NoteCache`] for consumers.
//! * **Persistence:** the index holds no database; the only file is the index cache, written and
//!   read byte for byte as the C++ writes it (positions converted to UTF-16 units at the format's
//!   edge), so either side reads the other's file until the facade switches (R8).
//!
//! # Where it matches Qt on purpose
//!
//! * Everything the C++ sorts "by code units" is sorted by UTF-16 code units
//!   (`brulion_util::strings::utf16_cmp`), and "shortest path" counts UTF-16 units: the same
//!   order and the same winner as the C++, also for paths with emoji.
//! * Excerpts are cut and measured in UTF-16 units (120 by default), the suggestion ranks and
//!   edit distances run on UTF-16 units, so excerpts and ranks are the C++'s to the character.
//! * Case-insensitive comparisons are Qt's (`brulion-qt`), NFC is `brulion_util::unicode::nfc`,
//!   folding `brulion_text::fold_key`.
//!
//! # Differences
//!
//! * Positions are UTF-8 byte offsets (R5); `-1` of the C++ (a page, no block) is `None`.
//! * Local wall-clock times (task clocks) are measured in a `jiff::tz::TimeZone` passed in.
//! * [`notecache::NoteCache`]'s values are ordered by UTF-8 bytes (the C++'s `std::map` by UTF-16
//!   units): they differ only between U+E000…U+FFFF and characters above U+FFFF.
//! * The unlinked-reference masks blank one space per byte (the C++: per UTF-16 unit); a name
//!   matches across any run of white space, so no match changes.
//! * Lone surrogates cannot reach Rust (a facade gives U+FFFD).
//! * Each module lists its own: [`query`], [`search`], [`indexcache`].

#![forbid(unsafe_code)]

pub mod access;
pub mod canvasglue;
pub mod indexcache;
pub mod notecache;
pub mod properties;
pub mod query;
pub mod queryrun;
pub mod relocate;
pub mod resolve;
pub mod search;
pub mod smallsets;
pub mod snapshot;
pub mod suggest;
pub mod taskdeps;
pub mod tasktime;
pub mod textutil;
pub mod tr;
pub mod unlinked;
pub mod vaultindex;
pub mod views;

pub use brulion_markdown::{ParsedNote, VaultConfig, VaultPath};
pub use queryrun::{QueryCache, query_resolves_names, run_query};
pub use tr::Tr;
pub use vaultindex::*;
