//! Shell extensions, scripting, macros, flashcards, and extension models without Qt
//! (`src/app/shell`; docs/RUST.md Phase 7).
//!
//! No Qt, no async runtime, no QML/QObject dependencies (R7): clock, picture resolution, AI
//! transport, notebook opening, and app settings/navigation enter through narrow traits in
//! [`host`], and Qt signals and `QTimer`s are returned as plain events in [`events`].
//!
//! | Module (C++ file) | API |
//! |---|---|
//! | [`workspace_extensions`] (`workspaceextensions.{h,cpp}`, `workspaceapp.cpp`) | [`WorkspaceExtensions`], [`ExportFile`], [`format_value`] |
//! | [`macros`] (`workspacemacros.cpp`) | macro views & caching, `macro_texts`, `with_macro_texts`, `macro_suggestions`, `template_variable`, `panels`, `embeddable_views` |
//! | [`models`] (`extensionmodels.{h,cpp}`, `ExtensionFormModel`) | [`ExtensionRow`], [`ExtensionListModel`], [`ConsoleLine`], [`ExtensionConsoleModel`], [`FormField`], [`ExtensionFormModel`] |
//! | [`viewmodel`] (`extensionviewmodel.{h,cpp}`) | [`ExtensionControlsModel`], [`ExtensionViewModel`], [`MarkdownBlock`], [`markdown_blocks`], [`markdown_html`], [`markdown_plain`], [`palette_of`] |
//! | [`scripting`] (`appscripting.{h,cpp}`, `navigation.cpp`, `appsettings.cpp`) | [`AppScripting`], [`SettingSpec`], [`setting_specs`], [`notebook_setting_specs`], [`setting_spec`], [`route_views`], [`normalize_route`], [`same_route`], [`apply_vault_config_patch`] |
//! | [`flashcards`] (`workspaceflashcards.cpp`) | [`FlashcardFitter`], [`FlashcardFitJob`], [`FlashcardFitOutput`], [`summary_of`], [`result_map`] |
//! | [`events`] | [`ModelEvent`], [`Roles`], [`ExtensionTimer`], [`ExtensionsEvent`], [`ViewModelEvent`], [`ScriptingEvent`], [`FlashcardsEvent`] |
//! | [`host`] | [`Clock`], [`SystemClock`], [`PictureHost`], [`WebPictureState`], [`AiPictureLoader`], [`NotebookOpener`], [`AppCommandInfo`], [`ScriptingHost`] |
//! | [`testing`] | [`testing::FakeClock`], [`testing::FakePictureHost`], [`testing::FakeAiPictures`], [`testing::FakeLocalAi`], [`testing::FakeNotebookOpener`], [`testing::FakeScriptingHost`], [`testing::TestWorkspace`] |

#![forbid(unsafe_code)]

pub mod events;
pub mod flashcards;
pub mod host;
pub mod macros;
pub mod models;
pub mod scripting;
pub mod testing;
pub mod viewmodel;
pub mod workspace_extensions;

pub use events::{
    ExtensionTimer, ExtensionsEvent, FlashcardsEvent, ModelEvent, Roles, ScriptingEvent,
    ViewModelEvent,
};
pub use flashcards::{
    FlashcardFitJob, FlashcardFitOutput, FlashcardFitter, result_map, summary_of,
};
pub use host::{
    AiPictureLoader, AppCommandInfo, Clock, NotebookOpener, PictureHost, ScriptingHost,
    SystemClock, WebPictureState,
};
pub use models::{
    CONSOLE_ROLES, ConsoleLine, EXTENSION_LIST_ROLES, ExtensionConsoleModel, ExtensionFormModel,
    ExtensionListModel, ExtensionRow, FORM_ROLES, FormField,
};
pub use scripting::{
    AppScripting, DeferredAction, LiveUndoFn, PendingToastButton, SettingSpec,
    apply_vault_config_patch, bottom_nav_views, client_name, edit_distance, is_live_who,
    json_object_to_variant_map, normalize_route, notebook_setting_specs, route_views, same_route,
    setting_spec, setting_specs, sidebar_items, sidebar_section_ids,
};
pub use viewmodel::{
    CONTROL_ROLES, ExtensionControlsModel, ExtensionViewModel, MarkdownBlock, MarkdownBlockKind,
    VIEW_ROLES, markdown_block, markdown_blocks, markdown_html, markdown_plain, palette_of,
};
pub use workspace_extensions::{
    AppCallHandler, ExportFile, NotifierFn, NotifyCallHandler, TimerArmFn, TimerCancelFn,
    WorkspaceExtensions, format_value,
};
