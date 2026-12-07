//! The shell's UI-free navigation, tabs, command palette, shortcuts, view traits/keeper,
//! folder choices and folder tree — the Rust side of `src/app/shell` (docs/RUST.md Phase 7,
//! shared backend for Tauri v2 and Qt).
//!
//! No Qt, no async runtime, no QML/QObject dependencies (R7): settings, workspace, views and
//! loaders come in through narrow host traits, timers are host-driven, and signals / model updates
//! are collected as typed events (`take_events()`). Text is UTF-8 and positions are byte offsets
//! (R5).
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`navigation`] (`navigation.h/.cpp`) | [`Route`], [`ROUTE_VIEWS`], [`normalize_route`], [`same_route`], [`RouteHistory`], [`folder_chain`] |
//! | [`tabs`] (`tabs.h/.cpp`) | [`Tab`], [`TabSet`] (bar, split pane, detached windows, view state, Qt-compatible JSON `save` / `restore`) |
//! | [`keys`] (`QKeySequence::PortableText`) | [`KeyCombination`], [`parse_chord`], [`format_chord`], Qt key & modifier constants |
//! | [`shortcutmap`] (`shortcutmap.h/.cpp`) | [`ShortcutMap`], [`ShortcutAction`], [`ShortcutSettings`], [`MemoryShortcutSettings`], [`ShortcutCheck`], [`ShortcutBinding`], [`ShortcutEntry`] |
//! | [`commandmodel`] (`commandmodel.h/.cpp`) | [`CommandModel`], [`CommandHost`], [`CommandItem`], [`StartGroup`], [`ArgumentRow`], [`NOTES_PROJECT_ID`] |
//! | [`viewtraits`] (`viewtraits.h/.cpp`) | [`ViewTraits`], [`ViewObject`], [`ViewProperty`], [`ComponentId`] |
//! | [`viewkeeper`] (`viewkeeper.h/.cpp`) | [`ViewKeeper`], [`ViewLoader`], [`ViewKeeperEvent`] |
//! | [`fuzzy`] (`ui/texthelper.cpp`) | [`fuzzy_match`], [`fuzzy_rank_list`], [`shortcut_keys`] |
//! | [`folderchoices`] (`folderchoices.h/.cpp`) | [`FolderChoice`], [`FolderChoiceTexts`], [`folder_choices`] |
//! | [`foldertreemodel`] (`foldertreemodel.h/.cpp`) | [`FolderTreeModel`], [`FolderTreeHost`], [`FakeFolderTreeHost`], [`FolderTreeRow`], [`FolderTreeRole`], [`FolderTreeEvent`] |
//!
//! # Differences
//!
//! * `QVariantMap` routes and view states use `brulion_markdown::Value` (`Route = BTreeMap<String, Value>`).
//! * Positions returned by [`fuzzy::fuzzy_match`] are UTF-8 byte offsets (R5); facades convert
//!   them to UTF-16 where needed.
//! * `ShortcutMap::normalize` and `sequence_for_key` parse and format Qt 6 PortableText key chords
//!   in pure Rust (`Meta+Ctrl+Alt+Shift+<Key>`).
//! * `ViewTraits` and `ViewKeeper` talk to views and loaders through [`ViewObject`] and
//!   [`ViewLoader`] behind `Weak<RefCell<...>>` instead of `QPointer<QObject>` and `QMetaObject`.
//! * Timers (`ViewKeeper` idle timeout, `FolderTreeModel` 80 ms refresh debounce) are host-driven
//!   state with explicit `Start*Timer` / `Stop*Timer` events and `fire_*_timer()` methods.

#![forbid(unsafe_code)]

pub mod commandmodel;
pub mod folderchoices;
pub mod foldertreemodel;
pub mod fuzzy;
pub mod keys;
pub mod navigation;
pub mod shortcutmap;
pub mod tabs;
pub mod viewkeeper;
pub mod viewtraits;

pub use commandmodel::{
    ArgumentRow, CommandHost, CommandItem, CommandModel, CommandModelEvent, ExtensionCommandInfo,
    ExtensionViewInfo, NOTES_PROJECT_ID, ProjectScriptInfo, StartGroup, ThreadPlace,
};
pub use folderchoices::{FolderChoice, FolderChoiceTexts, folder_choices};
pub use foldertreemodel::{
    DropTargetInfo, FakeFolderTreeHost, FolderTreeEvent, FolderTreeHost, FolderTreeModel,
    FolderTreeRole, FolderTreeRow, REFRESH_DEBOUNCE_MS, ROLE_NAMES,
};
pub use fuzzy::{FuzzyMatch, FuzzyRanked, fuzzy_match, fuzzy_rank_list, shortcut_keys};
pub use keys::{KeyCombination, format_chord, is_no_shortcut_key, parse_chord};
pub use navigation::{
    ROUTE_VIEWS, Route, RouteHistory, Value, folder_chain, normalize_route, route_page,
    route_string, route_view, route_views, same_route,
};
pub use shortcutmap::{
    MemoryShortcutSettings, ShortcutAction, ShortcutBinding, ShortcutCheck, ShortcutEntry,
    ShortcutMap, ShortcutMapEvent, ShortcutSettingValue, ShortcutSettings, ShortcutStatus,
};
pub use tabs::{Tab, TabSet};
pub use viewkeeper::{ViewKeeper, ViewKeeperEvent, ViewLoader};
pub use viewtraits::{ComponentId, ViewObject, ViewProperty, ViewTraits, ViewTraitsEvent};
