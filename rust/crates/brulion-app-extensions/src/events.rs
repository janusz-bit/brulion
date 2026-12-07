//! Events emitted by the extension system's models and controllers (R7): what the C++ classes
//! emit as Qt signals and schedule through `QTimer`s, returned as plain values through
//! `take_events()`.

use brulion_extensions::VariantMap;

/// Which roles changed in a [`ModelEvent::Changed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Roles {
    /// Every role (Qt's empty role list).
    All,
    /// Specific role indices into the model's `role_names()`.
    Some(Vec<usize>),
}

impl Roles {
    pub fn is_all(&self) -> bool {
        matches!(self, Roles::All)
    }

    pub fn has(&self, role: usize) -> bool {
        match self {
            Roles::All => true,
            Roles::Some(list) => list.contains(&role),
        }
    }
}

/// List-model events mirroring `QAbstractItemModel`'s signals in emission order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelEvent {
    Reset,
    Inserted {
        first: usize,
        last: usize,
    },
    Removed {
        first: usize,
        last: usize,
    },
    Moved {
        first: usize,
        last: usize,
        destination: usize,
    },
    Changed {
        first: usize,
        last: usize,
        roles: Roles,
    },
    CountChanged,
    Signal(&'static str),
}

/// Timers owned by [`crate::WorkspaceExtensions`] and driven by the host (R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExtensionTimer {
    /// Debounced change/task/journal hook flush (600 ms single-shot).
    ChangeFlush,
    /// Deferred scan of changed extension pages (0 ms single-shot).
    ProcessPages,
    /// Extension rest/countdown timer tick (250 ms repeating).
    RestTick,
    /// Midnight / day-change check for `day` hooks (10 s repeating).
    DayCheck,
    /// Deferred macro evaluation slice (0 ms single-shot, or 16/200 ms).
    MacroRun,
    /// Coalesced `MacrosChanged` notification (30 ms single-shot).
    MacrosChanged,
    /// Coalesced `AppRevisionChanged` notification (0 ms single-shot).
    AppChanged,
    /// Debounced `route` hooks (150 ms single-shot).
    RouteHooks,
    /// Debounced flashcards due count refresh (1500 ms single-shot).
    FlashcardsDue,
    /// Periodic flashcards due count refresh (5 min repeating).
    FlashcardsDueClock,
    /// Deferred post-open / save / deferred hook run (0 ms single-shot).
    DeferredHooks,
}

/// Events emitted by [`crate::WorkspaceExtensions`].
#[derive(Debug, Clone, PartialEq)]
pub enum ExtensionsEvent {
    /// Extension views or underlying data changed.
    Changed,
    /// Registered commands changed.
    CommandsChanged,
    /// Enabled built-ins list changed.
    EnabledChanged,
    /// Revision counter bumped (`revisionChanged`).
    RevisionChanged,
    /// Rest timer state changed (`restChanged`).
    RestChanged,
    /// Running timer list changed (`timersChanged`).
    TimersChanged,
    /// Status text / toast message from an extension (`message(text, tone)`).
    Message { text: String, tone: String },
    /// Status toast with an action button (`messageWithButton`).
    MessageWithButton {
        text: String,
        tone: String,
        label: String,
        id: i64,
    },
    /// Page requested by pressing a result toast button (`pageRequested`).
    PageRequested(String),
    /// Active question changed (`questionChanged`).
    QuestionChanged,
    /// Queued chat questions changed (`chatQuestionsChanged`).
    ChatQuestionsChanged,
    /// Pending AI requests count changed (`aiPendingChanged`).
    AiPendingChanged,
    /// Chat partner answered (`chatAnswered`).
    ChatAnswered { chat: String, text: String },
    /// Chat partner failed (`chatFailed`).
    ChatFailed { chat: String, error: String },
    /// Streamed partial answer for an active chat call (`chatPartial`).
    ChatPartial {
        chat: String,
        text: String,
        thoughts: String,
    },
    /// Status line update for an active chat call (`chatStatus`).
    ChatStatus { chat: String, text: String },
    /// Flashcards due count changed (`flashcardsDueChanged`).
    FlashcardsDueChanged,
    /// App contributions, themes, input rules, tag styles, or view replacements changed.
    AppRevisionChanged,
    /// Active built-in view replacements changed (`viewReplacementsChanged`).
    ViewReplacementsChanged,
    /// Live extensions changed (`liveChanged`).
    LiveChanged,
    /// One or more cached macro views changed (`macrosChanged`).
    MacrosChanged,
    /// Macro or view help dialog requested (`macroHelpRequested`).
    MacroHelpRequested { extension: String, source: String },
    /// Start or restart a host-driven timer.
    StartTimer {
        timer: ExtensionTimer,
        ms: i32,
        repeating: bool,
    },
    /// Stop a host-driven timer.
    StopTimer { timer: ExtensionTimer },
}

/// Events emitted by [`crate::ExtensionViewModel`].
#[derive(Debug, Clone, PartialEq)]
pub enum ViewModelEvent {
    Model(ModelEvent),
    /// A row's controls model changed.
    ControlsChanged(usize),
    /// Top-level properties changed (`title`, `source`, etc.).
    ViewChanged,
    BusyChanged,
    ErrorChanged,
    StaleChanged,
    LiveChanged,
    TimerChanged,
    ShowPicturesChanged,
    /// Open a notebook page (0-based line, or `None` for top).
    OpenPage {
        page: String,
        line: Option<usize>,
    },
    /// Open a daily note (`"YYYY-MM-DD"`).
    OpenJournal(String),
    /// Open another view of this extension.
    OpenView {
        extension: String,
        view: String,
        params: VariantMap,
    },
    /// Run a command of this extension.
    RunCommand {
        extension: String,
        name: String,
    },
    /// A non-fatal status/notice text for the user.
    Notice(String),
}

/// Events emitted by [`crate::AppScripting`].
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptingEvent {
    /// Merged theme overrides changed.
    ThemeChanged,
    /// Live scripting revision, clients, or tracked changes changed.
    LiveChanged,
    /// A toast requested via `brulion.app.toast`.
    Toast {
        text: String,
        tone: String,
        button_label: String,
        button_id: i64,
    },
    /// Navigation requested via `brulion.app.navigate`.
    Navigate(VariantMap),
    /// Open page requested via `brulion.app.open`.
    OpenPage {
        page: String,
        line: Option<usize>,
        side: bool,
    },
    /// Back navigation requested via `brulion.app.back`.
    Back,
    /// Command invocation requested via `brulion.app.run`.
    RunCommand(String),
}

/// Events emitted by [`crate::FlashcardFitter`].
#[derive(Debug, Clone, PartialEq)]
pub enum FlashcardsEvent {
    /// Running state changed.
    RunningChanged,
    /// A fit completed and was applied (or skipped if not better / too few reviews).
    Fitted { result: VariantMap, summary: String },
}
