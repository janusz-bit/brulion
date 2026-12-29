import Foundation
import SwiftUI

#if os(macOS)
import AppKit
#elseif os(iOS)
import UIKit
#endif

/// Canonical trilingual (EN / PL / DE) VoiceOver labels, hints, status values,
/// and status announcements matching `contracts/i18n/{en,pl,de}.json`.
///
/// Exhaustive switch over all three locales guarantees zero raw key leaks and
/// preserves full Polish diacritics (`ąćęłńóśźż` / `ĄĆĘŁŃÓŚŹŻ`) on live locale switches.
public enum BrulionA11yString: String, CaseIterable, Sendable {
    // MARK: - Navigation & Chrome
    case navToolsSection
    case navAllDestinationsSection
    case navAuxiliarySection
    case navOpenMenu
    case navBottomBar
    case sidebarQuickSearch
    case sidebarVaultTree
    case statusBarSummary
    case inspectorTitle
    case inspectorUiState
    case inspectorHostEvents

    // MARK: - Toolbar
    case toolbarCommandPalette
    case toolbarSaveNote
    case toolbarToggleTheme
    case toolbarToggleInspector

    // MARK: - Banners
    case bannerCryptoVerified
    case bannerCryptoLocked
    case bannerCryptoPending
    case bannerBoundaryDelegateRust
    case bannerBoundaryTlsRequired
    case bannerBoundaryRuntimeRequired
    case bannerBoundaryFailed
    case bannerBoundaryDismiss

    // MARK: - Core Workspace Views
    case pageTitleLabel
    case pageUnsavedBadge
    case pageSavedValue
    case pageUnsavedValue
    case pageSaveButton
    case pageVimInput
    case pageVimFeedButton
    case pageEditor
    case journalDateField
    case journalOpenDayButton
    case journalSaveButton
    case journalEditor
    case allPagesNewTitleField
    case allPagesCreateButton
    case allPagesRefreshButton
    case allPagesList
    case searchQueryField
    case searchSubmitButton
    case searchResults
    case tagsHeader
    case tagsRefreshButton
    case tagsList

    // MARK: - Planning & Knowledge Views
    case calendarHeader
    case calendarRefreshButton
    case calendarData
    case tasksNewField
    case tasksAddButton
    case tasksToggleButton
    case tasksList
    case flashcardsHeader
    case flashcardsLoadDueButton
    case flashcardsList
    case habitsHeader
    case habitsRefreshButton
    case habitsData
    case gymHeader
    case gymRefreshButton
    case gymData
    case canvasHeader
    case canvasOpenDrawingBoardButton
    case canvasRefreshButton
    case canvasList
    case basesHeader
    case basesRefreshButton
    case basesList
    case graphHeader
    case graphRefreshButton
    case graphTopologyCanvas
    case graphData

    // MARK: - Code & Tools Views
    case attachmentsHeader
    case attachmentsRefreshButton
    case attachmentsList
    case agentsThreadIdField
    case agentsTestRuntimeButton
    case agentsPromptField
    case agentsStartQueueButton
    case agentsCancelButton
    case agentsStreamState
    case agentsThreadsList
    case projectsHeader
    case projectsRefreshButton
    case projectsList
    case extensionsHeader
    case extensionsOpenDetailButton
    case extensionsRefreshButton
    case extensionsList
    case extensionDetailHeader
    case extensionRenderButton
    case extensionDetailOutput
    case pdfHeader
    case pdfInspectButton
    case pdfRenderButton
    case pdfStatusOutput
    case webViewerHeader
    case webViewerCheckTlsButton
    case webViewerStatusOutput

    // MARK: - Settings
    case settingsDarkModeToggle
    case settingsVimToggle
    case settingsResetVimButton
    case settingsSidebarToggle
    case settingsInspectorToggle
    case settingsFocusModeToggle
    case settingsLanguagePicker
    case settingsOpenStartViewButton
    case settingsSaveSyncthingButton
    case settingsTestAiRuntimeButton
    case settingsOpenDrawingBoardButton
    case settingsOpenScanViewButton
    case settingsVerifyTcbButton
    case settingsLockAppButton
    case settingsUnlockAppButton
    case settingsRefreshRemindersButton
    case settingsOpenBackupsButton
    case settingsCreateBackupButton
    case settingsOpenLogsButton
    case settingsTestGitHubSyncButton
    case settingsTestWebhookButton
    case settingsLoadIoFormatsButton
    case settingsOpenExtensionsButton
    case settingsAndroidOnlyNotice
    case settingsAndroidOnlySuffix

    // MARK: - Overlays, Command Palette & Quit Confirmation
    case paletteTitle
    case paletteSearchField
    case paletteCloseButton
    case quitTitle
    case quitStayButton
    case quitSaveAndQuitButton
    case quitDiscardButton

    // MARK: - Auxiliary Views
    case auxCloseButton
    case auxStartOpenJournalButton
    case auxStartNewPolishNoteButton
    case auxStartOpenIntroButton
    case auxStartVaultTree
    case auxIntroThemeDarkButton
    case auxIntroThemeLightButton
    case auxIntroGetStartedButton
    case auxDrawingUndoButton
    case auxDrawingClearButton
    case auxDrawingSaveButton
    case auxDrawingCanvas
    case auxDrawingBrushWidthSlider
    case auxScanRunButton
    case auxBackupsCreateButton
    case auxBackupsRefreshButton
    case auxBackupsList
    case auxLogsRefreshButton
    case auxLogsClearButton
    case auxLogsOutput

    // MARK: - Accessibility States, Hints & Announcements
    case stateOn
    case stateOff
    case stateSelected
    case hintOpenDestination
    case hintOpenAuxiliary
    case hintSubmitSearch
    case hintSaveNote
    case hintToggleTheme
    case hintDismissEscape
    case hintEditorIme
    case hintToggleSwitch
    case hintAppLockToggle
    case announceNoteSaved
    case announceAppLocked
    case announceAppUnlocked
    case announceThemeDark
    case announceThemeLight
    case announceLocaleChanged
    case announceOverlayClosed

    // MARK: - Interactive Domain Controls & States
    case emptyStateNoItems
    case decodeErrorBanner
    case openNoteAction
    case filterAll
    case filterOpenOnly
    case tasksToggleItem
    case flashcardsRevealAnswer
    case flashcardsHideAnswer
    case flashcardsGradeAgain
    case flashcardsGradeHard
    case flashcardsGradeGood
    case flashcardsGradeEasy
    case habitsNewNameField
    case habitsAddButton
    case habitsToggleTodayButton
    case gymExerciseField
    case gymWeightField
    case gymSetsField
    case gymRepsField
    case gymLogSetButton
    case backupsRestoreButton
    case logsFilterField
    case logsLevelPicker
    case extensionToggleSwitch
    case pdfPathField
    case pdfPrevPageButton
    case pdfNextPageButton
    case webViewerUrlField
    case calendarStartField
    case calendarEndField
    case agentsFinishTurnButton
    case graphSelectedNodeOpen

    // MARK: - Wave 1 Outliner, Editable Bases & PDF Render
    case editorModeSource
    case editorModeOutliner
    case editorModeToggle
    case outlinerEmptyNote
    case outlinerFoldBlock
    case outlinerUnfoldBlock
    case outlinerToggleTask
    case outlinerIndentBlock
    case outlinerOutdentBlock
    case outlinerMoveUp
    case outlinerMoveDown
    case outlinerEditBlock
    case outlinerSaveBlock
    case outlinerCancelEdit
    case outlinerInsertBlock
    case outlinerDeleteBlock
    case outlinerBlockEditor
    case outlinerFrontmatterLocked
    case outlinerUnsafeUrlBlocked
    case outlinerInvalidWikilink
    case outlinerLockedRedacted
    case basesFilterField
    case basesSortAsc
    case basesSortDesc
    case basesSortNone
    case basesNewRowField
    case basesAddRowButton
    case basesDeleteRowButton
    case basesSaveButton
    case basesDiscardButton
    case basesUnsavedBadge
    case basesReadOnlyBadge
    case basesCellLabel
    case basesInvalidRowPath
    case basesDuplicateRowPath
    case basesSaveFailed
    case pdfZoomOutButton
    case pdfZoomInButton
    case pdfZoomLabel
    case pdfRenderedPreview
    case pdfErrorCodecRequired
    case pdfErrorRendererUnavailable
    case pdfErrorInvalidPng
    case pdfErrorInvalidPath
    case pdfErrorNotFound
    case pdfErrorInvalidPdf
    case pdfErrorAppLocked
    case pdfRenderedOk

    // MARK: - Wave 2 Canvas/Graph, Extension ViewTree, Excalidraw & Code Diff/PTY
    case canvasZoomOutButton
    case canvasZoomInButton
    case canvasResetViewportButton
    case canvasAddNodeButton
    case canvasNodeKindPicker
    case canvasNodeLabelField
    case canvasDeleteNodeButton
    case canvasAddEdgeButton
    case canvasEdgeFromField
    case canvasEdgeToField
    case canvasEdgeLabelField
    case canvasDeleteEdgeButton
    case canvasSaveButton
    case canvasDiscardButton
    case canvasUnsavedBadge
    case canvasLockedRedacted
    case canvasErrorConflict
    case canvasErrorDirtySwitch
    case canvasErrorSaveFailed
    case graphZoomOutButton
    case graphZoomInButton
    case graphResetViewportButton
    case graphLockedRedacted
    case extViewIdField
    case extViewTreeContainer
    case extErrorSandboxRequired
    case extErrorMaxDepth
    case extErrorMaxNodes
    case extErrorUnsafeLink
    case extErrorAppLocked
    case auxDrawingToolSelect
    case auxDrawingToolPen
    case auxDrawingToolRect
    case auxDrawingToolEllipse
    case auxDrawingToolArrow
    case auxDrawingToolText
    case auxDrawingRedoButton
    case auxDrawingDeleteSelectedButton
    case auxDrawingTextField
    case auxDrawingPlaceTextButton
    case auxDrawingPathField
    case auxDrawingLoadButton
    case auxDrawingExportExcalidrawButton
    case auxDrawingImportExcalidrawButton
    case auxDrawingExcalidrawField
    case auxDrawingLockedRedacted
    case codeDiffHeader
    case codeDiffRefreshButton
    case codeDiffFilesList
    case codeDiffLinesViewer
    case codeDiffEmpty
    case codeDiffLockedRedacted
    case ptyHeader
    case ptyOpenButton
    case ptyCloseButton
    case ptyReadButton
    case ptySendButton
    case ptyInputField
    case ptyOutputViewer
    case ptyEmptyOutput
    case ptyErrorHostRequired
    case ptyErrorNotOpen
    case ptyErrorAppLocked

    public func localized(for locale: BrulionLocale) -> String {
        switch locale {
        case .en: return english
        case .pl: return polish
        case .de: return german
        }
    }

    private var english: String {
        switch self {
        case .navToolsSection: return "Tools"
        case .navAllDestinationsSection: return "All destinations"
        case .navAuxiliarySection: return "Auxiliary tools"
        case .navOpenMenu: return "Open navigation menu"
        case .navBottomBar: return "Primary navigation bar"
        case .sidebarQuickSearch: return "Sidebar quick search"
        case .sidebarVaultTree: return "Notebook file tree"
        case .statusBarSummary: return "Workspace status bar"
        case .inspectorTitle: return "Inspector"
        case .inspectorUiState: return "Interface state"
        case .inspectorHostEvents: return "Host events"

        case .toolbarCommandPalette: return "Open command palette"
        case .toolbarSaveNote: return "Save active note"
        case .toolbarToggleTheme: return "Toggle Nocny 2 and Papier 2 theme"
        case .toolbarToggleInspector: return "Toggle inspector panel"

        case .bannerCryptoVerified: return "E2EE and App Lock routed fail-closed to audited Rust FFI."
        case .bannerCryptoLocked: return "App locked — reminder bodies and note titles are redacted."
        case .bannerCryptoPending: return "Crypto TCB verification pending — encrypted note operations stay locked fail-closed."
        case .bannerBoundaryDelegateRust: return "Requires audited Rust Crypto TCB (delegate_rust_ffi)"
        case .bannerBoundaryTlsRequired: return "Remote TLS adapter required (host_tls_required)"
        case .bannerBoundaryRuntimeRequired: return "External host runtime required (host_runtime_required)"
        case .bannerBoundaryFailed: return "Host operation failed"
        case .bannerBoundaryDismiss: return "Dismiss host boundary notice"

        case .pageTitleLabel: return "Active note title"
        case .pageUnsavedBadge: return "Unsaved changes"
        case .pageSavedValue: return "Saved"
        case .pageUnsavedValue: return "Unsaved"
        case .pageSaveButton: return "Save active note"
        case .pageVimInput: return "Vim key sequence input"
        case .pageVimFeedButton: return "Apply Vim keys"
        case .pageEditor: return "Markdown note editor"
        case .journalDateField: return "Journal date"
        case .journalOpenDayButton: return "Open journal day page"
        case .journalSaveButton: return "Save journal entry"
        case .journalEditor: return "Journal Markdown editor"
        case .allPagesNewTitleField: return "New note title"
        case .allPagesCreateButton: return "Create new note"
        case .allPagesRefreshButton: return "Refresh all pages list"
        case .allPagesList: return "All pages list"
        case .searchQueryField: return "Search query"
        case .searchSubmitButton: return "Run full-text search"
        case .searchResults: return "Search results"
        case .tagsHeader: return "Tags"
        case .tagsRefreshButton: return "Refresh tags"
        case .tagsList: return "Tags list"

        case .calendarHeader: return "Calendar"
        case .calendarRefreshButton: return "Refresh calendar range"
        case .calendarData: return "Calendar entries"
        case .tasksNewField: return "New task text"
        case .tasksAddButton: return "Add task"
        case .tasksToggleButton: return "Toggle sample task completion"
        case .tasksList: return "Tasks list"
        case .flashcardsHeader: return "Flashcards"
        case .flashcardsLoadDueButton: return "Load due flashcards"
        case .flashcardsList: return "Due flashcards list"
        case .habitsHeader: return "Habits"
        case .habitsRefreshButton: return "Refresh habits summary"
        case .habitsData: return "Habits summary"
        case .gymHeader: return "Gym"
        case .gymRefreshButton: return "Refresh gym summary"
        case .gymData: return "Gym summary"
        case .canvasHeader: return "Canvas"
        case .canvasOpenDrawingBoardButton: return "Open freehand drawing board"
        case .canvasRefreshButton: return "Refresh canvas boards"
        case .canvasList: return "Canvas boards list"
        case .basesHeader: return "Bases"
        case .basesRefreshButton: return "Refresh bases"
        case .basesList: return "Bases list"
        case .graphHeader: return "Graph"
        case .graphRefreshButton: return "Refresh graph data"
        case .graphTopologyCanvas: return "Knowledge graph topology preview"
        case .graphData: return "Graph connections data"

        case .attachmentsHeader: return "Attachments"
        case .attachmentsRefreshButton: return "Refresh attachments"
        case .attachmentsList: return "Attachments list"
        case .agentsThreadIdField: return "Agent thread identifier"
        case .agentsTestRuntimeButton: return "Test external AI host runtime"
        case .agentsPromptField: return "Agent prompt input"
        case .agentsStartQueueButton: return "Start or queue agent prompt"
        case .agentsCancelButton: return "Cancel active agent turn"
        case .agentsStreamState: return "Agent stream state"
        case .agentsThreadsList: return "Persisted agent threads"
        case .projectsHeader: return "Projects"
        case .projectsRefreshButton: return "Refresh code projects"
        case .projectsList: return "Projects list"
        case .extensionsHeader: return "Extensions"
        case .extensionsOpenDetailButton: return "Open sandboxed extension view"
        case .extensionsRefreshButton: return "Refresh extensions list"
        case .extensionsList: return "Extensions list"
        case .extensionDetailHeader: return "Extension sandbox view"
        case .extensionRenderButton: return "Attempt sandboxed extension render"
        case .extensionDetailOutput: return "Extension view output"
        case .pdfHeader: return "PDF viewer"
        case .pdfInspectButton: return "Inspect PDF metadata"
        case .pdfRenderButton: return "Attempt PDF page render"
        case .pdfStatusOutput: return "PDF viewer status"
        case .webViewerHeader: return "Web viewer"
        case .webViewerCheckTlsButton: return "Verify remote TLS boundary"
        case .webViewerStatusOutput: return "Web viewer status"

        case .settingsDarkModeToggle: return "Nocny 2 dark theme"
        case .settingsVimToggle: return "Vim editing mode"
        case .settingsResetVimButton: return "Reset Vim state"
        case .settingsSidebarToggle: return "Show sidebar"
        case .settingsInspectorToggle: return "Show inspector"
        case .settingsFocusModeToggle: return "Focus mode"
        case .settingsLanguagePicker: return "Interface language"
        case .settingsOpenStartViewButton: return "Open start screen"
        case .settingsSaveSyncthingButton: return "Save Syncthing configuration"
        case .settingsTestAiRuntimeButton: return "Test AI host runtime"
        case .settingsOpenDrawingBoardButton: return "Open drawing board"
        case .settingsOpenScanViewButton: return "Open document scanner"
        case .settingsVerifyTcbButton: return "Verify audited Rust crypto TCB"
        case .settingsLockAppButton: return "Lock app"
        case .settingsUnlockAppButton: return "Unlock app"
        case .settingsRefreshRemindersButton: return "Refresh reminders status"
        case .settingsOpenBackupsButton: return "Open backups dialog"
        case .settingsCreateBackupButton: return "Create backup now"
        case .settingsOpenLogsButton: return "Open diagnostic logs"
        case .settingsTestGitHubSyncButton: return "Test GitHub sync TLS boundary"
        case .settingsTestWebhookButton: return "Test outbound webhook TLS boundary"
        case .settingsLoadIoFormatsButton: return "Load import and export formats"
        case .settingsOpenExtensionsButton: return "Open extensions view"
        case .settingsAndroidOnlyNotice: return "Android-only settings are unavailable on macOS and iOS."
        case .settingsAndroidOnlySuffix: return "Android only"

        case .paletteTitle: return "Quick switcher and commands"
        case .paletteSearchField: return "Command palette filter"
        case .paletteCloseButton: return "Close command palette"
        case .quitTitle: return "Unsaved changes"
        case .quitStayButton: return "Stay in Brulion"
        case .quitSaveAndQuitButton: return "Save and quit"
        case .quitDiscardButton: return "Discard unsaved changes and quit"

        case .auxCloseButton: return "Close dialog"
        case .auxStartOpenJournalButton: return "Open today's journal"
        case .auxStartNewPolishNoteButton: return "Create Polish UTF-8 sample note"
        case .auxStartOpenIntroButton: return "Open introduction walkthrough"
        case .auxStartVaultTree: return "Vault directory overview"
        case .auxIntroThemeDarkButton: return "Select Nocny 2 dark theme"
        case .auxIntroThemeLightButton: return "Select Papier 2 light theme"
        case .auxIntroGetStartedButton: return "Close introduction and get started"
        case .auxDrawingUndoButton: return "Undo last stroke"
        case .auxDrawingClearButton: return "Clear drawing canvas"
        case .auxDrawingSaveButton: return "Save drawing to notebook"
        case .auxDrawingCanvas: return "Freehand drawing canvas"
        case .auxDrawingBrushWidthSlider: return "Brush width"
        case .auxScanRunButton: return "Run document scan to PDF"
        case .auxBackupsCreateButton: return "Create notebook backup"
        case .auxBackupsRefreshButton: return "Refresh backups list"
        case .auxBackupsList: return "Backups list"
        case .auxLogsRefreshButton: return "Refresh diagnostic logs"
        case .auxLogsClearButton: return "Clear diagnostic logs"
        case .auxLogsOutput: return "Diagnostic logs output"

        case .stateOn: return "On"
        case .stateOff: return "Off"
        case .stateSelected: return "Selected"
        case .hintOpenDestination: return "Opens this section in the workspace."
        case .hintOpenAuxiliary: return "Opens an auxiliary dialog. Press Escape to close."
        case .hintSubmitSearch: return "Press Return to run full-text search."
        case .hintSaveNote: return "Writes the current note to the notebook."
        case .hintToggleTheme: return "Switches between Nocny 2 dark and Papier 2 light surfaces."
        case .hintDismissEscape: return "Press Escape to dismiss."
        case .hintEditorIme: return "Supports Markdown and Polish diacritics input."
        case .hintToggleSwitch: return "Toggles this setting immediately."
        case .hintAppLockToggle: return "Locks or unlocks the app and redacts reminder details while locked."
        case .announceNoteSaved: return "Note saved."
        case .announceAppLocked: return "App locked. Reminder details are hidden."
        case .announceAppUnlocked: return "App unlocked."
        case .announceThemeDark: return "Switched to Nocny 2 dark theme."
        case .announceThemeLight: return "Switched to Papier 2 light theme."
        case .announceLocaleChanged: return "Interface language switched to English."
        case .announceOverlayClosed: return "Dialog closed."

        case .emptyStateNoItems: return "Nothing here yet."
        case .decodeErrorBanner: return "Could not read structured data from the backend."
        case .openNoteAction: return "Open note"
        case .filterAll: return "All"
        case .filterOpenOnly: return "Open"
        case .tasksToggleItem: return "Toggle task completion"
        case .flashcardsRevealAnswer: return "Show answer"
        case .flashcardsHideAnswer: return "Hide answer"
        case .flashcardsGradeAgain: return "Again"
        case .flashcardsGradeHard: return "Hard"
        case .flashcardsGradeGood: return "Good"
        case .flashcardsGradeEasy: return "Easy"
        case .habitsNewNameField: return "New habit name"
        case .habitsAddButton: return "Add habit"
        case .habitsToggleTodayButton: return "Toggle today's check"
        case .gymExerciseField: return "Exercise name"
        case .gymWeightField: return "Weight in kg"
        case .gymSetsField: return "Sets"
        case .gymRepsField: return "Reps"
        case .gymLogSetButton: return "Log set"
        case .backupsRestoreButton: return "Restore backup"
        case .logsFilterField: return "Filter diagnostic logs"
        case .logsLevelPicker: return "Log severity filter"
        case .extensionToggleSwitch: return "Enable extension"
        case .pdfPathField: return "PDF document path"
        case .pdfPrevPageButton: return "Previous PDF page"
        case .pdfNextPageButton: return "Next PDF page"
        case .webViewerUrlField: return "Web page URL"
        case .calendarStartField: return "Calendar start date"
        case .calendarEndField: return "Calendar end date"
        case .agentsFinishTurnButton: return "Finish active turn"
        case .graphSelectedNodeOpen: return "Open selected note"

        case .editorModeSource: return "Source"
        case .editorModeOutliner: return "Outliner"
        case .editorModeToggle: return "Editor display mode"
        case .outlinerEmptyNote: return "No blocks yet. Insert a block or switch to Source."
        case .outlinerFoldBlock: return "Collapse block"
        case .outlinerUnfoldBlock: return "Expand block"
        case .outlinerToggleTask: return "Toggle task checkbox"
        case .outlinerIndentBlock: return "Indent block"
        case .outlinerOutdentBlock: return "Outdent block"
        case .outlinerMoveUp: return "Move block up"
        case .outlinerMoveDown: return "Move block down"
        case .outlinerEditBlock: return "Edit block"
        case .outlinerSaveBlock: return "Save block"
        case .outlinerCancelEdit: return "Cancel block edit"
        case .outlinerInsertBlock: return "Insert block below"
        case .outlinerDeleteBlock: return "Delete block"
        case .outlinerBlockEditor: return "Block Markdown text"
        case .outlinerFrontmatterLocked: return "Frontmatter stays anchored at the top."
        case .outlinerUnsafeUrlBlocked: return "Blocked unsafe link scheme."
        case .outlinerInvalidWikilink: return "Wikilink target rejected by vault jail."
        case .outlinerLockedRedacted: return "Note outline hidden while app is locked."
        case .basesFilterField: return "Filter rows"
        case .basesSortAsc: return "Sorted ascending"
        case .basesSortDesc: return "Sorted descending"
        case .basesSortNone: return "Unsorted"
        case .basesNewRowField: return "New note path (e.g. Folder/Item.md)"
        case .basesAddRowButton: return "Add row"
        case .basesDeleteRowButton: return "Delete row"
        case .basesSaveButton: return "Save changes"
        case .basesDiscardButton: return "Discard"
        case .basesUnsavedBadge: return "Unsaved base edits"
        case .basesReadOnlyBadge: return "Read-only"
        case .basesCellLabel: return "Base cell"
        case .basesInvalidRowPath: return "Invalid note path rejected by vault jail."
        case .basesDuplicateRowPath: return "A row with that path already exists."
        case .basesSaveFailed: return "Failed to save base changes. Edits were preserved."
        case .pdfZoomOutButton: return "Zoom out PDF"
        case .pdfZoomInButton: return "Zoom in PDF"
        case .pdfZoomLabel: return "PDF zoom"
        case .pdfRenderedPreview: return "Rendered PDF page preview"
        case .pdfErrorCodecRequired: return "PDF rendering requires the audited Rust FFI host runtime."
        case .pdfErrorRendererUnavailable: return "No PDF renderer (pdftoppm or mutool) is available on this host."
        case .pdfErrorInvalidPng: return "Host returned invalid or spoofed PNG bytes."
        case .pdfErrorInvalidPath: return "PDF path rejected by vault jail."
        case .pdfErrorNotFound: return "PDF file not found in the active vault."
        case .pdfErrorInvalidPdf: return "Selected file is not a valid PDF document."
        case .pdfErrorAppLocked: return "PDF preview is locked while app is locked."
        case .pdfRenderedOk: return "PDF page rendered."

        case .canvasZoomOutButton: return "Zoom out canvas"
        case .canvasZoomInButton: return "Zoom in canvas"
        case .canvasResetViewportButton: return "Reset canvas viewport"
        case .canvasAddNodeButton: return "Add canvas node"
        case .canvasNodeKindPicker: return "New canvas node kind"
        case .canvasNodeLabelField: return "New canvas node text, file path, or URL"
        case .canvasDeleteNodeButton: return "Delete selected canvas node"
        case .canvasAddEdgeButton: return "Add canvas edge"
        case .canvasEdgeFromField: return "Source node ID"
        case .canvasEdgeToField: return "Target node ID"
        case .canvasEdgeLabelField: return "Edge label"
        case .canvasDeleteEdgeButton: return "Delete canvas edge"
        case .canvasSaveButton: return "Save canvas board"
        case .canvasDiscardButton: return "Discard canvas edits"
        case .canvasUnsavedBadge: return "Unsaved canvas edits"
        case .canvasLockedRedacted: return "Canvas board hidden while app is locked."
        case .canvasErrorConflict: return "Canvas changed on disk since it was loaded. Local edits were preserved."
        case .canvasErrorDirtySwitch: return "Save or discard unsaved canvas edits before switching boards."
        case .canvasErrorSaveFailed: return "Could not save Canvas board. Unsaved changes were preserved."
        case .graphZoomOutButton: return "Zoom out graph"
        case .graphZoomInButton: return "Zoom in graph"
        case .graphResetViewportButton: return "Reset graph viewport"
        case .graphLockedRedacted: return "Knowledge graph hidden while app is locked."
        case .extViewIdField: return "Extension view ID"
        case .extViewTreeContainer: return "Declarative extension view tree"
        case .extErrorSandboxRequired: return "Running this extension requires the host Luau/WASM sandbox runtime (host_sandbox_vm_required)."
        case .extErrorMaxDepth: return "Extension ViewTree exceeded maximum nesting depth (16)."
        case .extErrorMaxNodes: return "Extension ViewTree exceeded maximum node count (512)."
        case .extErrorUnsafeLink: return "Unsafe link in extension ViewTree was blocked by security policy."
        case .extErrorAppLocked: return "Extension views are hidden while app is locked."
        case .auxDrawingToolSelect: return "Select tool"
        case .auxDrawingToolPen: return "Freehand pen tool"
        case .auxDrawingToolRect: return "Rectangle tool"
        case .auxDrawingToolEllipse: return "Ellipse tool"
        case .auxDrawingToolArrow: return "Arrow tool"
        case .auxDrawingToolText: return "Text tool"
        case .auxDrawingRedoButton: return "Redo drawing action"
        case .auxDrawingDeleteSelectedButton: return "Delete selected drawing element"
        case .auxDrawingTextField: return "Drawing text label"
        case .auxDrawingPlaceTextButton: return "Place text on canvas"
        case .auxDrawingPathField: return "Drawing file path"
        case .auxDrawingLoadButton: return "Load drawing from notebook"
        case .auxDrawingExportExcalidrawButton: return "Export Excalidraw v2"
        case .auxDrawingImportExcalidrawButton: return "Import Excalidraw v2"
        case .auxDrawingExcalidrawField: return "Excalidraw exchange payload"
        case .auxDrawingLockedRedacted: return "Drawing board hidden while app is locked."
        case .codeDiffHeader: return "Unified Git Diff"
        case .codeDiffRefreshButton: return "Refresh git diff"
        case .codeDiffFilesList: return "Changed files list"
        case .codeDiffLinesViewer: return "Unified diff lines"
        case .codeDiffEmpty: return "No changes in git diff."
        case .codeDiffLockedRedacted: return "Git diff hidden while app is locked."
        case .ptyHeader: return "Terminal (PTY)"
        case .ptyOpenButton: return "Open PTY session"
        case .ptyCloseButton: return "Close PTY session"
        case .ptyReadButton: return "Read PTY output"
        case .ptySendButton: return "Send PTY command"
        case .ptyInputField: return "Terminal command input"
        case .ptyOutputViewer: return "Terminal output"
        case .ptyEmptyOutput: return "No terminal output yet."
        case .ptyErrorHostRequired: return "Interactive PTY terminal requires an attached Rust FFI host runtime (host_pty_required)."
        case .ptyErrorNotOpen: return "No active PTY session — open a terminal session first."
        case .ptyErrorAppLocked: return "Terminal session blocked while app is locked."
        }
    }

    private var polish: String {
        switch self {
        case .navToolsSection: return "Narzędzia"
        case .navAllDestinationsSection: return "Wszystkie widoki"
        case .navAuxiliarySection: return "Okna pomocnicze"
        case .navOpenMenu: return "Otwórz menu nawigacji"
        case .navBottomBar: return "Dolny pasek nawigacji"
        case .sidebarQuickSearch: return "Szybkie wyszukiwanie w panelu bocznym"
        case .sidebarVaultTree: return "Drzewo plików notatnika"
        case .statusBarSummary: return "Pasek stanu obszaru roboczego"
        case .inspectorTitle: return "Panel boczny"
        case .inspectorUiState: return "Stan interfejsu"
        case .inspectorHostEvents: return "Zdarzenia hosta"

        case .toolbarCommandPalette: return "Otwórz paletę poleceń"
        case .toolbarSaveNote: return "Zapisz bieżącą notatkę"
        case .toolbarToggleTheme: return "Przełącz motyw Nocny 2 i Papier 2"
        case .toolbarToggleInspector: return "Pokaż lub ukryj panel boczny"

        case .bannerCryptoVerified: return "Szyfrowanie E2EE i blokada aplikacji kierowane bezpiecznie do zweryfikowanego Rust FFI."
        case .bannerCryptoLocked: return "Aplikacja zablokowana — tytuły notatek i treść przypomnień są ukryte."
        case .bannerCryptoPending: return "Weryfikacja kryptografii w toku — szyfrowane notatki pozostają zablokowane."
        case .bannerBoundaryDelegateRust: return "Wymaga zweryfikowanego modułu kryptografii Rust (delegate_rust_ffi)"
        case .bannerBoundaryTlsRequired: return "Wymaga bezpiecznego adaptera TLS (host_tls_required)"
        case .bannerBoundaryRuntimeRequired: return "Wymaga zewnętrznego środowiska hosta (host_runtime_required)"
        case .bannerBoundaryFailed: return "Operacja hosta nie powiodła się"
        case .bannerBoundaryDismiss: return "Zamknij komunikat o granicy hosta"

        case .pageTitleLabel: return "Tytuł aktywnej notatki"
        case .pageUnsavedBadge: return "Niezapisane zmiany"
        case .pageSavedValue: return "Zapisano"
        case .pageUnsavedValue: return "Niezapisane"
        case .pageSaveButton: return "Zapisz bieżącą notatkę"
        case .pageVimInput: return "Pole sekwencji klawiszy Vim"
        case .pageVimFeedButton: return "Zastosuj klawisze Vim"
        case .pageEditor: return "Edytor notatek Markdown"
        case .journalDateField: return "Data dziennika"
        case .journalOpenDayButton: return "Otwórz stronę dnia w dzienniku"
        case .journalSaveButton: return "Zapisz wpis w dzienniku"
        case .journalEditor: return "Edytor Markdown dziennika"
        case .allPagesNewTitleField: return "Tytuł nowej notatki"
        case .allPagesCreateButton: return "Utwórz nową notatkę"
        case .allPagesRefreshButton: return "Odśwież listę wszystkich stron"
        case .allPagesList: return "Lista wszystkich stron"
        case .searchQueryField: return "Zapytanie wyszukiwania"
        case .searchSubmitButton: return "Uruchom wyszukiwanie pełnotekstowe"
        case .searchResults: return "Wyniki wyszukiwania"
        case .tagsHeader: return "Tagi"
        case .tagsRefreshButton: return "Odśwież tagi"
        case .tagsList: return "Lista tagów"

        case .calendarHeader: return "Kalendarz"
        case .calendarRefreshButton: return "Odśwież zakres kalendarza"
        case .calendarData: return "Wpisy kalendarza"
        case .tasksNewField: return "Treść nowego zadania"
        case .tasksAddButton: return "Dodaj zadanie"
        case .tasksToggleButton: return "Przełącz ukończenie przykładowego zadania"
        case .tasksList: return "Lista zadań"
        case .flashcardsHeader: return "Fiszki"
        case .flashcardsLoadDueButton: return "Wczytaj fiszki do powtórki"
        case .flashcardsList: return "Lista fiszek do powtórki"
        case .habitsHeader: return "Nawyki"
        case .habitsRefreshButton: return "Odśwież podsumowanie nawyków"
        case .habitsData: return "Podsumowanie nawyków"
        case .gymHeader: return "Siłownia"
        case .gymRefreshButton: return "Odśwież podsumowanie siłowni"
        case .gymData: return "Podsumowanie siłowni"
        case .canvasHeader: return "Tablica"
        case .canvasOpenDrawingBoardButton: return "Otwórz tablicę rysunkową"
        case .canvasRefreshButton: return "Odśwież tablice"
        case .canvasList: return "Lista tablic"
        case .basesHeader: return "Bazy"
        case .basesRefreshButton: return "Odśwież bazy"
        case .basesList: return "Lista baz"
        case .graphHeader: return "Graf"
        case .graphRefreshButton: return "Odśwież dane grafu"
        case .graphTopologyCanvas: return "Podgląd topologii grafu wiedzy"
        case .graphData: return "Dane powiązań grafu"

        case .attachmentsHeader: return "Załączniki"
        case .attachmentsRefreshButton: return "Odśwież załączniki"
        case .attachmentsList: return "Lista załączników"
        case .agentsThreadIdField: return "Identyfikator wątku agenta"
        case .agentsTestRuntimeButton: return "Sprawdź środowisko AI hosta"
        case .agentsPromptField: return "Pole polecenia dla agenta"
        case .agentsStartQueueButton: return "Uruchom lub dodaj polecenie do kolejki"
        case .agentsCancelButton: return "Anuluj bieżącą odpowiedź agenta"
        case .agentsStreamState: return "Stan strumienia agenta"
        case .agentsThreadsList: return "Zapisane wątki agentów"
        case .projectsHeader: return "Projekty"
        case .projectsRefreshButton: return "Odśwież projekty kodu"
        case .projectsList: return "Lista projektów"
        case .extensionsHeader: return "Rozszerzenia"
        case .extensionsOpenDetailButton: return "Otwórz widok rozszerzenia"
        case .extensionsRefreshButton: return "Odśwież listę rozszerzeń"
        case .extensionsList: return "Lista rozszerzeń"
        case .extensionDetailHeader: return "Widok piaskownicy rozszerzenia"
        case .extensionRenderButton: return "Wyrenderuj widok rozszerzenia"
        case .extensionDetailOutput: return "Wynik widoku rozszerzenia"
        case .pdfHeader: return "Przeglądarka PDF"
        case .pdfInspectButton: return "Sprawdź metadane PDF"
        case .pdfRenderButton: return "Renderuj stronę PDF"
        case .pdfStatusOutput: return "Stan przeglądarki PDF"
        case .webViewerHeader: return "Przeglądarka stron"
        case .webViewerCheckTlsButton: return "Sprawdź granicę zdalnego TLS"
        case .webViewerStatusOutput: return "Stan przeglądarki stron"

        case .settingsDarkModeToggle: return "Ciemny motyw Nocny 2"
        case .settingsVimToggle: return "Tryb edycji Vim"
        case .settingsResetVimButton: return "Zresetuj stan Vim"
        case .settingsSidebarToggle: return "Pokaż panel boczny plików"
        case .settingsInspectorToggle: return "Pokaż panel inspektora"
        case .settingsFocusModeToggle: return "Tryb skupienia"
        case .settingsLanguagePicker: return "Język interfejsu"
        case .settingsOpenStartViewButton: return "Otwórz ekran startowy"
        case .settingsSaveSyncthingButton: return "Zapisz konfigurację Syncthing"
        case .settingsTestAiRuntimeButton: return "Sprawdź środowisko AI hosta"
        case .settingsOpenDrawingBoardButton: return "Otwórz tablicę rysunkową"
        case .settingsOpenScanViewButton: return "Otwórz skaner dokumentów"
        case .settingsVerifyTcbButton: return "Zweryfikuj kryptografię Rust FFI"
        case .settingsLockAppButton: return "Zablokuj aplikację"
        case .settingsUnlockAppButton: return "Odblokuj aplikację"
        case .settingsRefreshRemindersButton: return "Odśwież stan przypomnień"
        case .settingsOpenBackupsButton: return "Otwórz okno kopii zapasowych"
        case .settingsCreateBackupButton: return "Utwórz kopię zapasową teraz"
        case .settingsOpenLogsButton: return "Otwórz dziennik diagnostyczny"
        case .settingsTestGitHubSyncButton: return "Sprawdź granicę TLS synchronizacji GitHub"
        case .settingsTestWebhookButton: return "Sprawdź granicę TLS webhooka"
        case .settingsLoadIoFormatsButton: return "Wczytaj formaty importu i eksportu"
        case .settingsOpenExtensionsButton: return "Otwórz widok rozszerzeń"
        case .settingsAndroidOnlyNotice: return "Ustawienia przeznaczone wyłącznie dla systemu Android nie są dostępne na macOS i iOS."
        case .settingsAndroidOnlySuffix: return "tylko Android"

        case .paletteTitle: return "Szybkie przejście i polecenia"
        case .paletteSearchField: return "Filtr palety poleceń"
        case .paletteCloseButton: return "Zamknij paletę poleceń"
        case .quitTitle: return "Niezapisane zmiany"
        case .quitStayButton: return "Zostań w Brulionie"
        case .quitSaveAndQuitButton: return "Zapisz i zakończ"
        case .quitDiscardButton: return "Odrzuć niezapisane zmiany i zakończ"

        case .auxCloseButton: return "Zamknij okno"
        case .auxStartOpenJournalButton: return "Otwórz dzisiejszy dziennik"
        case .auxStartNewPolishNoteButton: return "Utwórz przykładową notatkę z polskimi znakami ąćęłńóśźż"
        case .auxStartOpenIntroButton: return "Otwórz przewodnik wprowadzający"
        case .auxStartVaultTree: return "Przegląd katalogów notatnika"
        case .auxIntroThemeDarkButton: return "Wybierz ciemny motyw Nocny 2"
        case .auxIntroThemeLightButton: return "Wybierz jasny motyw Papier 2"
        case .auxIntroGetStartedButton: return "Zamknij wprowadzenie i rozpocznij"
        case .auxDrawingUndoButton: return "Cofnij ostatnie pociągnięcie"
        case .auxDrawingClearButton: return "Wyczyść tablicę rysunkową"
        case .auxDrawingSaveButton: return "Zapisz rysunek w notatniku"
        case .auxDrawingCanvas: return "Płótno do rysowania odręcznego"
        case .auxDrawingBrushWidthSlider: return "Grubość pędzla"
        case .auxScanRunButton: return "Skanuj dokument do PDF"
        case .auxBackupsCreateButton: return "Utwórz kopię zapasową notatnika"
        case .auxBackupsRefreshButton: return "Odśwież listę kopii zapasowych"
        case .auxBackupsList: return "Lista kopii zapasowych"
        case .auxLogsRefreshButton: return "Odśwież dziennik diagnostyczny"
        case .auxLogsClearButton: return "Wyczyść dziennik diagnostyczny"
        case .auxLogsOutput: return "Treść dziennika diagnostycznego"

        case .stateOn: return "Włączone"
        case .stateOff: return "Wyłączone"
        case .stateSelected: return "Zaznaczone"
        case .hintOpenDestination: return "Otwiera tę sekcję w obszarze roboczym."
        case .hintOpenAuxiliary: return "Otwiera okno pomocnicze. Naciśnij Escape, aby zamknąć."
        case .hintSubmitSearch: return "Naciśnij Enter, aby uruchomić wyszukiwanie."
        case .hintSaveNote: return "Zapisuje bieżącą notatkę w notatniku."
        case .hintToggleTheme: return "Przełącza między ciemnym motywem Nocny 2 a jasnym Papier 2."
        case .hintDismissEscape: return "Naciśnij Escape, aby zamknąć."
        case .hintEditorIme: return "Obsługuje Markdown oraz polskie znaki diakrytyczne ĄĆĘŁŃÓŚŹŻ."
        case .hintToggleSwitch: return "Natychmiast przełącza to ustawienie."
        case .hintAppLockToggle: return "Blokuje lub odblokowuje aplikację oraz ukrywa treść przypomnień."
        case .announceNoteSaved: return "Zapisano notatkę."
        case .announceAppLocked: return "Aplikacja zablokowana. Szczegóły przypomnień są ukryte."
        case .announceAppUnlocked: return "Aplikacja odblokowana."
        case .announceThemeDark: return "Przełączono na ciemny motyw Nocny 2."
        case .announceThemeLight: return "Przełączono na jasny motyw Papier 2."
        case .announceLocaleChanged: return "Zmieniono język interfejsu na polski."
        case .announceOverlayClosed: return "Zamknięto okno."

        case .emptyStateNoItems: return "Brak elementów do wyświetlenia."
        case .decodeErrorBanner: return "Nie udało się odczytać ustrukturyzowanych danych z silnika."
        case .openNoteAction: return "Otwórz notatkę"
        case .filterAll: return "Wszystkie"
        case .filterOpenOnly: return "Otwarte"
        case .tasksToggleItem: return "Przełącz stan ukończenia zadania"
        case .flashcardsRevealAnswer: return "Pokaż odpowiedź"
        case .flashcardsHideAnswer: return "Ukryj odpowiedź"
        case .flashcardsGradeAgain: return "Powtórz"
        case .flashcardsGradeHard: return "Trudne"
        case .flashcardsGradeGood: return "Dobrze"
        case .flashcardsGradeEasy: return "Łatwe"
        case .habitsNewNameField: return "Nazwa nowego nawyku"
        case .habitsAddButton: return "Dodaj nawyk"
        case .habitsToggleTodayButton: return "Przełącz dzisiejsze odhaczenie"
        case .gymExerciseField: return "Nazwa ćwiczenia"
        case .gymWeightField: return "Ciężar w kg"
        case .gymSetsField: return "Serie"
        case .gymRepsField: return "Powtórzenia"
        case .gymLogSetButton: return "Zapisz serię"
        case .backupsRestoreButton: return "Przywróć kopię zapasową"
        case .logsFilterField: return "Filtruj dziennik diagnostyczny"
        case .logsLevelPicker: return "Filtr poziomu dziennika"
        case .extensionToggleSwitch: return "Włącz rozszerzenie"
        case .pdfPathField: return "Ścieżka dokumentu PDF"
        case .pdfPrevPageButton: return "Poprzednia strona PDF"
        case .pdfNextPageButton: return "Następna strona PDF"
        case .webViewerUrlField: return "Adres strony internetowej"
        case .calendarStartField: return "Data początkowa kalendarza"
        case .calendarEndField: return "Data końcowa kalendarza"
        case .agentsFinishTurnButton: return "Zakończ bieżącą odpowiedź"
        case .graphSelectedNodeOpen: return "Otwórz zaznaczoną notatkę"

        case .editorModeSource: return "Źródło"
        case .editorModeOutliner: return "Konspekt"
        case .editorModeToggle: return "Tryb wyświetlania edytora"
        case .outlinerEmptyNote: return "Brak bloków. Dodaj blok lub przełącz na źródło."
        case .outlinerFoldBlock: return "Zwiń blok"
        case .outlinerUnfoldBlock: return "Rozwiń blok"
        case .outlinerToggleTask: return "Przełącz pole wyboru zadania"
        case .outlinerIndentBlock: return "Zwiększ wcięcie bloku"
        case .outlinerOutdentBlock: return "Zmniejsz wcięcie bloku"
        case .outlinerMoveUp: return "Przenieś blok wyżej"
        case .outlinerMoveDown: return "Przenieś blok niżej"
        case .outlinerEditBlock: return "Edytuj blok"
        case .outlinerSaveBlock: return "Zapisz blok"
        case .outlinerCancelEdit: return "Anuluj edycję bloku"
        case .outlinerInsertBlock: return "Wstaw blok poniżej"
        case .outlinerDeleteBlock: return "Usuń blok"
        case .outlinerBlockEditor: return "Treść bloku Markdown"
        case .outlinerFrontmatterLocked: return "Nagłówek YAML pozostaje zakotwiczony na górze."
        case .outlinerUnsafeUrlBlocked: return "Zablokowano niebezpieczny schemat odnośnika."
        case .outlinerInvalidWikilink: return "Cel linku wiki odrzucony przez granicę notatnika."
        case .outlinerLockedRedacted: return "Konspekt notatki jest ukryty, gdy aplikacja jest zablokowana."
        case .basesFilterField: return "Filtruj wiersze"
        case .basesSortAsc: return "Sortowanie rosnące"
        case .basesSortDesc: return "Sortowanie malejące"
        case .basesSortNone: return "Bez sortowania"
        case .basesNewRowField: return "Ścieżka nowej notatki (np. Folder/Element.md)"
        case .basesAddRowButton: return "Dodaj wiersz"
        case .basesDeleteRowButton: return "Usuń wiersz"
        case .basesSaveButton: return "Zapisz zmiany"
        case .basesDiscardButton: return "Odrzuć"
        case .basesUnsavedBadge: return "Niezapisane zmiany w bazie"
        case .basesReadOnlyBadge: return "Tylko do odczytu"
        case .basesCellLabel: return "Komórka bazy"
        case .basesInvalidRowPath: return "Nieprawidłowa ścieżka notatki odrzucona przez granicę notatnika."
        case .basesDuplicateRowPath: return "Wiersz o takiej ścieżce już istnieje."
        case .basesSaveFailed: return "Nie udało się zapisać zmian w bazie. Edycje zostały zachowane."
        case .pdfZoomOutButton: return "Pomniejsz PDF"
        case .pdfZoomInButton: return "Powiększ PDF"
        case .pdfZoomLabel: return "Powiększenie PDF"
        case .pdfRenderedPreview: return "Podgląd wyrenderowanej strony PDF"
        case .pdfErrorCodecRequired: return "Renderowanie PDF wymaga zweryfikowanego środowiska hosta Rust FFI."
        case .pdfErrorRendererUnavailable: return "Brak renderera PDF (pdftoppm lub mutool) na tym hoście."
        case .pdfErrorInvalidPng: return "Host zwrócił nieprawidłowe lub sfałszowane bajty PNG."
        case .pdfErrorInvalidPath: return "Ścieżka PDF odrzucona przez granicę notatnika."
        case .pdfErrorNotFound: return "Nie znaleziono pliku PDF w aktywnym notatniku."
        case .pdfErrorInvalidPdf: return "Wybrany plik nie jest prawidłowym dokumentem PDF."
        case .pdfErrorAppLocked: return "Podgląd PDF jest ukryty, gdy aplikacja jest zablokowana."
        case .pdfRenderedOk: return "Wyrenderowano stronę PDF."

        case .canvasZoomOutButton: return "Pomniejsz tablicę"
        case .canvasZoomInButton: return "Powiększ tablicę"
        case .canvasResetViewportButton: return "Zresetuj widok tablicy"
        case .canvasAddNodeButton: return "Dodaj węzeł tablicy"
        case .canvasNodeKindPicker: return "Typ nowego węzła tablicy"
        case .canvasNodeLabelField: return "Tekst, ścieżka notatki lub adres URL węzła"
        case .canvasDeleteNodeButton: return "Usuń zaznaczony węzeł tablicy"
        case .canvasAddEdgeButton: return "Dodaj połączenie tablicy"
        case .canvasEdgeFromField: return "ID węzła źródłowego"
        case .canvasEdgeToField: return "ID węzła docelowego"
        case .canvasEdgeLabelField: return "Etykieta połączenia"
        case .canvasDeleteEdgeButton: return "Usuń połączenie tablicy"
        case .canvasSaveButton: return "Zapisz tablicę"
        case .canvasDiscardButton: return "Odrzuć zmiany na tablicy"
        case .canvasUnsavedBadge: return "Niezapisane zmiany na tablicy"
        case .canvasLockedRedacted: return "Tablica Canvas jest ukryta, gdy aplikacja jest zablokowana."
        case .canvasErrorConflict: return "Tablica została zmieniona na dysku od czasu wczytania. Lokalne zmiany zostały zachowane."
        case .canvasErrorDirtySwitch: return "Zapisz lub odrzuć niezapisane zmiany przed zmianą tablicy."
        case .canvasErrorSaveFailed: return "Nie udało się zapisać tablicy Canvas. Niezapisane zmiany zostały zachowane."
        case .graphZoomOutButton: return "Pomniejsz graf"
        case .graphZoomInButton: return "Powiększ graf"
        case .graphResetViewportButton: return "Zresetuj widok grafu"
        case .graphLockedRedacted: return "Graf wiedzy jest ukryty, gdy aplikacja jest zablokowana."
        case .extViewIdField: return "Identyfikator widoku rozszerzenia"
        case .extViewTreeContainer: return "Deklaratywne drzewo widoku rozszerzenia"
        case .extErrorSandboxRequired: return "Uruchomienie tego rozszerzenia wymaga piaskownicy hosta Luau/WASM (host_sandbox_vm_required)."
        case .extErrorMaxDepth: return "Widok rozszerzenia przekroczył maksymalną głębokość zagnieżdżenia (16)."
        case .extErrorMaxNodes: return "Widok rozszerzenia przekroczył maksymalną liczbę węzłów (512)."
        case .extErrorUnsafeLink: return "Zablokowano niebezpieczny odnośnik w widoku rozszerzenia."
        case .extErrorAppLocked: return "Widoki rozszerzeń są ukryte, gdy aplikacja jest zablokowana."
        case .auxDrawingToolSelect: return "Narzędzie zaznaczania"
        case .auxDrawingToolPen: return "Narzędzie pióra odręcznego"
        case .auxDrawingToolRect: return "Narzędzie prostokąta"
        case .auxDrawingToolEllipse: return "Narzędzie elipsy"
        case .auxDrawingToolArrow: return "Narzędzie strzałki"
        case .auxDrawingToolText: return "Narzędzie tekstu"
        case .auxDrawingRedoButton: return "Ponów operację rysowania"
        case .auxDrawingDeleteSelectedButton: return "Usuń zaznaczony element rysunku"
        case .auxDrawingTextField: return "Treść etykiety tekstowej rysunku"
        case .auxDrawingPlaceTextButton: return "Umieść tekst na płótnie"
        case .auxDrawingPathField: return "Ścieżka pliku rysunku"
        case .auxDrawingLoadButton: return "Wczytaj rysunek z notatnika"
        case .auxDrawingExportExcalidrawButton: return "Eksportuj Excalidraw v2"
        case .auxDrawingImportExcalidrawButton: return "Importuj Excalidraw v2"
        case .auxDrawingExcalidrawField: return "Dane wymiany Excalidraw"
        case .auxDrawingLockedRedacted: return "Tablica rysunkowa jest ukryta, gdy aplikacja jest zablokowana."
        case .codeDiffHeader: return "Zunifikowany diff Git"
        case .codeDiffRefreshButton: return "Odśwież diff Git"
        case .codeDiffFilesList: return "Lista zmienionych plików"
        case .codeDiffLinesViewer: return "Wiersze zunifikowanego diffu"
        case .codeDiffEmpty: return "Brak zmian w diffie Git."
        case .codeDiffLockedRedacted: return "Diff Git jest ukryty, gdy aplikacja jest zablokowana."
        case .ptyHeader: return "Terminal (PTY)"
        case .ptyOpenButton: return "Otwórz sesję PTY"
        case .ptyCloseButton: return "Zamknij sesję PTY"
        case .ptyReadButton: return "Odczytaj wyjście PTY"
        case .ptySendButton: return "Wyślij polecenie PTY"
        case .ptyInputField: return "Pole polecenia terminala"
        case .ptyOutputViewer: return "Wyjście terminala"
        case .ptyEmptyOutput: return "Brak wyjścia terminala."
        case .ptyErrorHostRequired: return "Interaktywny terminal PTY wymaga podłączonego środowiska hosta Rust FFI (host_pty_required)."
        case .ptyErrorNotOpen: return "Brak aktywnej sesji PTY — najpierw otwórz terminal."
        case .ptyErrorAppLocked: return "Sesja terminala jest zablokowana, gdy aplikacja jest zablokowana."
        }
    }

    private var german: String {
        switch self {
        case .navToolsSection: return "Werkzeuge"
        case .navAllDestinationsSection: return "Alle Ansichten"
        case .navAuxiliarySection: return "Hilfsdialoge"
        case .navOpenMenu: return "Navigationsmenü öffnen"
        case .navBottomBar: return "Untere Navigationsleiste"
        case .sidebarQuickSearch: return "Schnellsuche in der Seitenleiste"
        case .sidebarVaultTree: return "Dateibaum des Notizbuchs"
        case .statusBarSummary: return "Statusleiste des Arbeitsbereichs"
        case .inspectorTitle: return "Inspektor"
        case .inspectorUiState: return "Oberflächenstatus"
        case .inspectorHostEvents: return "Host-Ereignisse"

        case .toolbarCommandPalette: return "Befehlspalette öffnen"
        case .toolbarSaveNote: return "Aktive Notiz speichern"
        case .toolbarToggleTheme: return "Zwischen Nocny 2 und Papier 2 wechseln"
        case .toolbarToggleInspector: return "Inspektor ein- oder ausblenden"

        case .bannerCryptoVerified: return "E2EE und App-Sperre werden sicher an das geprüfte Rust-FFI geleitet."
        case .bannerCryptoLocked: return "App gesperrt — Notiztitel und Erinnerungen sind ausgeblendet."
        case .bannerCryptoPending: return "Krypto-Prüfung ausstehend — verschlüsselte Notizen bleiben gesperrt."
        case .bannerBoundaryDelegateRust: return "Geprüfte Rust-Kryptografie erforderlich (delegate_rust_ffi)"
        case .bannerBoundaryTlsRequired: return "TLS-Adapter für entfernte Verbindungen erforderlich (host_tls_required)"
        case .bannerBoundaryRuntimeRequired: return "Externe Host-Laufzeit erforderlich (host_runtime_required)"
        case .bannerBoundaryFailed: return "Host-Vorgang fehlgeschlagen"
        case .bannerBoundaryDismiss: return "Host-Hinweis schließen"

        case .pageTitleLabel: return "Titel der aktiven Notiz"
        case .pageUnsavedBadge: return "Ungespeicherte Änderungen"
        case .pageSavedValue: return "Gespeichert"
        case .pageUnsavedValue: return "Ungespeichert"
        case .pageSaveButton: return "Aktive Notiz speichern"
        case .pageVimInput: return "Vim-Tastenfolge"
        case .pageVimFeedButton: return "Vim-Tasten anwenden"
        case .pageEditor: return "Markdown-Notizeditor"
        case .journalDateField: return "Tagebuchdatum"
        case .journalOpenDayButton: return "Tagesseite im Tagebuch öffnen"
        case .journalSaveButton: return "Tagebucheintrag speichern"
        case .journalEditor: return "Tagebuch-Markdown-Editor"
        case .allPagesNewTitleField: return "Titel der neuen Notiz"
        case .allPagesCreateButton: return "Neue Notiz erstellen"
        case .allPagesRefreshButton: return "Seitenliste aktualisieren"
        case .allPagesList: return "Liste aller Seiten"
        case .searchQueryField: return "Suchbegriff"
        case .searchSubmitButton: return "Volltextsuche starten"
        case .searchResults: return "Suchergebnisse"
        case .tagsHeader: return "Schlagwörter"
        case .tagsRefreshButton: return "Schlagwörter aktualisieren"
        case .tagsList: return "Schlagwörterliste"

        case .calendarHeader: return "Kalender"
        case .calendarRefreshButton: return "Kalenderbereich aktualisieren"
        case .calendarData: return "Kalendereinträge"
        case .tasksNewField: return "Text der neuen Aufgabe"
        case .tasksAddButton: return "Aufgabe hinzufügen"
        case .tasksToggleButton: return "Beispielaufgabe umschalten"
        case .tasksList: return "Aufgabenliste"
        case .flashcardsHeader: return "Lernkarten"
        case .flashcardsLoadDueButton: return "Fällige Lernkarten laden"
        case .flashcardsList: return "Liste fälliger Lernkarten"
        case .habitsHeader: return "Gewohnheiten"
        case .habitsRefreshButton: return "Gewohnheiten aktualisieren"
        case .habitsData: return "Gewohnheitsübersicht"
        case .gymHeader: return "Training"
        case .gymRefreshButton: return "Trainingsübersicht aktualisieren"
        case .gymData: return "Trainingsübersicht"
        case .canvasHeader: return "Canvas"
        case .canvasOpenDrawingBoardButton: return "Zeichenfläche öffnen"
        case .canvasRefreshButton: return "Canvas-Liste aktualisieren"
        case .canvasList: return "Liste der Canvas-Flächen"
        case .basesHeader: return "Datenbanken"
        case .basesRefreshButton: return "Datenbanken aktualisieren"
        case .basesList: return "Datenbankliste"
        case .graphHeader: return "Graph"
        case .graphRefreshButton: return "Graphdaten aktualisieren"
        case .graphTopologyCanvas: return "Vorschau der Wissensgraph-Topologie"
        case .graphData: return "Graph-Verbindungsdaten"

        case .attachmentsHeader: return "Anhänge"
        case .attachmentsRefreshButton: return "Anhänge aktualisieren"
        case .attachmentsList: return "Liste der Anhänge"
        case .agentsThreadIdField: return "Agent-Thread-Kennung"
        case .agentsTestRuntimeButton: return "Externe KI-Laufzeit prüfen"
        case .agentsPromptField: return "Eingabe für Agent-Auftrag"
        case .agentsStartQueueButton: return "Auftrag starten oder einreihen"
        case .agentsCancelButton: return "Aktiven Agent-Schritt abbrechen"
        case .agentsStreamState: return "Agent-Stream-Status"
        case .agentsThreadsList: return "Gespeicherte Agent-Threads"
        case .projectsHeader: return "Projekte"
        case .projectsRefreshButton: return "Codeprojekte aktualisieren"
        case .projectsList: return "Projektliste"
        case .extensionsHeader: return "Erweiterungen"
        case .extensionsOpenDetailButton: return "Erweiterungsansicht öffnen"
        case .extensionsRefreshButton: return "Erweiterungsliste aktualisieren"
        case .extensionsList: return "Erweiterungsliste"
        case .extensionDetailHeader: return "Sandbox-Erweiterungsansicht"
        case .extensionRenderButton: return "Erweiterungsansicht rendern"
        case .extensionDetailOutput: return "Ausgabe der Erweiterungsansicht"
        case .pdfHeader: return "PDF-Ansicht"
        case .pdfInspectButton: return "PDF-Metadaten prüfen"
        case .pdfRenderButton: return "PDF-Seite rendern"
        case .pdfStatusOutput: return "PDF-Ansichtsstatus"
        case .webViewerHeader: return "Webansicht"
        case .webViewerCheckTlsButton: return "Entfernte TLS-Grenze prüfen"
        case .webViewerStatusOutput: return "Status der Webansicht"

        case .settingsDarkModeToggle: return "Dunkles Design Nocny 2"
        case .settingsVimToggle: return "Vim-Bearbeitungsmodus"
        case .settingsResetVimButton: return "Vim-Status zurücksetzen"
        case .settingsSidebarToggle: return "Seitenleiste anzeigen"
        case .settingsInspectorToggle: return "Inspektor anzeigen"
        case .settingsFocusModeToggle: return "Fokusmodus"
        case .settingsLanguagePicker: return "Sprache der Oberfläche"
        case .settingsOpenStartViewButton: return "Startbildschirm öffnen"
        case .settingsSaveSyncthingButton: return "Syncthing-Konfiguration speichern"
        case .settingsTestAiRuntimeButton: return "KI-Host-Laufzeit prüfen"
        case .settingsOpenDrawingBoardButton: return "Zeichenfläche öffnen"
        case .settingsOpenScanViewButton: return "Dokumentenscanner öffnen"
        case .settingsVerifyTcbButton: return "Geprüfte Rust-Krypto-TCB verifizieren"
        case .settingsLockAppButton: return "App sperren"
        case .settingsUnlockAppButton: return "App entsperren"
        case .settingsRefreshRemindersButton: return "Erinnerungsstatus aktualisieren"
        case .settingsOpenBackupsButton: return "Sicherungsdialog öffnen"
        case .settingsCreateBackupButton: return "Sicherung jetzt erstellen"
        case .settingsOpenLogsButton: return "Diagnoseprotokolle öffnen"
        case .settingsTestGitHubSyncButton: return "GitHub-Sync-TLS-Grenze prüfen"
        case .settingsTestWebhookButton: return "Webhook-TLS-Grenze prüfen"
        case .settingsLoadIoFormatsButton: return "Import- und Exportformate laden"
        case .settingsOpenExtensionsButton: return "Erweiterungsansicht öffnen"
        case .settingsAndroidOnlyNotice: return "Nur für Android verfügbare Einstellungen sind auf macOS und iOS nicht verfügbar."
        case .settingsAndroidOnlySuffix: return "nur Android"

        case .paletteTitle: return "Schnellwechsel und Befehle"
        case .paletteSearchField: return "Befehlspaletten-Filter"
        case .paletteCloseButton: return "Befehlspalette schließen"
        case .quitTitle: return "Ungespeicherte Änderungen"
        case .quitStayButton: return "In Brulion bleiben"
        case .quitSaveAndQuitButton: return "Speichern und beenden"
        case .quitDiscardButton: return "Ungespeicherte Änderungen verwerfen und beenden"

        case .auxCloseButton: return "Dialog schließen"
        case .auxStartOpenJournalButton: return "Heutiges Tagebuch öffnen"
        case .auxStartNewPolishNoteButton: return "Polnische UTF-8-Beispielnotiz erstellen"
        case .auxStartOpenIntroButton: return "Einführung öffnen"
        case .auxStartVaultTree: return "Übersicht des Notizbuch-Verzeichnisses"
        case .auxIntroThemeDarkButton: return "Dunkles Design Nocny 2 wählen"
        case .auxIntroThemeLightButton: return "Helles Design Papier 2 wählen"
        case .auxIntroGetStartedButton: return "Einführung schließen und starten"
        case .auxDrawingUndoButton: return "Letzten Strich rückgängig machen"
        case .auxDrawingClearButton: return "Zeichenfläche leeren"
        case .auxDrawingSaveButton: return "Zeichnung im Notizbuch speichern"
        case .auxDrawingCanvas: return "Freihand-Zeichenfläche"
        case .auxDrawingBrushWidthSlider: return "Pinselbreite"
        case .auxScanRunButton: return "Dokument als PDF scannen"
        case .auxBackupsCreateButton: return "Notizbuch-Sicherung erstellen"
        case .auxBackupsRefreshButton: return "Sicherungsliste aktualisieren"
        case .auxBackupsList: return "Liste der Sicherungen"
        case .auxLogsRefreshButton: return "Diagnoseprotokolle aktualisieren"
        case .auxLogsClearButton: return "Diagnoseprotokolle leeren"
        case .auxLogsOutput: return "Ausgabe der Diagnoseprotokolle"

        case .stateOn: return "Ein"
        case .stateOff: return "Aus"
        case .stateSelected: return "Ausgewählt"
        case .hintOpenDestination: return "Öffnet diesen Bereich im Arbeitsbereich."
        case .hintOpenAuxiliary: return "Öffnet ein Hilfsfenster. Mit Escape schließen."
        case .hintSubmitSearch: return "Eingabetaste drücken, um die Suche zu starten."
        case .hintSaveNote: return "Speichert die aktuelle Notiz im Notizbuch."
        case .hintToggleTheme: return "Wechselt zwischen dunklem Design Nocny 2 und hellem Papier 2."
        case .hintDismissEscape: return "Mit Escape schließen."
        case .hintEditorIme: return "Unterstützt Markdown sowie polnische Diakritika."
        case .hintToggleSwitch: return "Schaltet diese Einstellung sofort um."
        case .hintAppLockToggle: return "Sperrt oder entsperrt die App und blendet Erinnerungen aus."
        case .announceNoteSaved: return "Notiz gespeichert."
        case .announceAppLocked: return "App gesperrt. Erinnerungsdetails sind ausgeblendet."
        case .announceAppUnlocked: return "App entsperrt."
        case .announceThemeDark: return "Auf dunkles Design Nocny 2 umgestellt."
        case .announceThemeLight: return "Auf helles Design Papier 2 umgestellt."
        case .announceLocaleChanged: return "Sprache der Oberfläche auf Deutsch umgestellt."
        case .announceOverlayClosed: return "Dialog geschlossen."

        case .emptyStateNoItems: return "Noch keine Einträge vorhanden."
        case .decodeErrorBanner: return "Strukturierte Backend-Daten konnten nicht gelesen werden."
        case .openNoteAction: return "Notiz öffnen"
        case .filterAll: return "Alle"
        case .filterOpenOnly: return "Offen"
        case .tasksToggleItem: return "Aufgabenstatus umschalten"
        case .flashcardsRevealAnswer: return "Antwort anzeigen"
        case .flashcardsHideAnswer: return "Antwort verbergen"
        case .flashcardsGradeAgain: return "Nochmal"
        case .flashcardsGradeHard: return "Schwer"
        case .flashcardsGradeGood: return "Gut"
        case .flashcardsGradeEasy: return "Leicht"
        case .habitsNewNameField: return "Name der neuen Gewohnheit"
        case .habitsAddButton: return "Gewohnheit hinzufügen"
        case .habitsToggleTodayButton: return "Heutigen Haken umschalten"
        case .gymExerciseField: return "Übungsname"
        case .gymWeightField: return "Gewicht in kg"
        case .gymSetsField: return "Sätze"
        case .gymRepsField: return "Wiederholungen"
        case .gymLogSetButton: return "Satz protokollieren"
        case .backupsRestoreButton: return "Sicherung wiederherstellen"
        case .logsFilterField: return "Diagnoseprotokolle filtern"
        case .logsLevelPicker: return "Protokollstufe filtern"
        case .extensionToggleSwitch: return "Erweiterung aktivieren"
        case .pdfPathField: return "Pfad zum PDF-Dokument"
        case .pdfPrevPageButton: return "Vorherige PDF-Seite"
        case .pdfNextPageButton: return "Nächste PDF-Seite"
        case .webViewerUrlField: return "Webseiten-URL"
        case .calendarStartField: return "Startdatum des Kalenders"
        case .calendarEndField: return "Enddatum des Kalenders"
        case .agentsFinishTurnButton: return "Aktiven Schritt abschließen"
        case .graphSelectedNodeOpen: return "Ausgewählte Notiz öffnen"

        case .editorModeSource: return "Quelltext"
        case .editorModeOutliner: return "Gliederung"
        case .editorModeToggle: return "Editor-Anzeigemodus"
        case .outlinerEmptyNote: return "Noch keine Blöcke. Block einfügen oder zu Quelltext wechseln."
        case .outlinerFoldBlock: return "Block einklappen"
        case .outlinerUnfoldBlock: return "Block ausklappen"
        case .outlinerToggleTask: return "Aufgabenkontrollkästchen umschalten"
        case .outlinerIndentBlock: return "Block einrücken"
        case .outlinerOutdentBlock: return "Block ausrücken"
        case .outlinerMoveUp: return "Block nach oben verschieben"
        case .outlinerMoveDown: return "Block nach unten verschieben"
        case .outlinerEditBlock: return "Block bearbeiten"
        case .outlinerSaveBlock: return "Block speichern"
        case .outlinerCancelEdit: return "Blockbearbeitung abbrechen"
        case .outlinerInsertBlock: return "Block darunter einfügen"
        case .outlinerDeleteBlock: return "Block löschen"
        case .outlinerBlockEditor: return "Markdown-Text des Blocks"
        case .outlinerFrontmatterLocked: return "Frontmatter bleibt oben verankert."
        case .outlinerUnsafeUrlBlocked: return "Unsicheres Link-Schema blockiert."
        case .outlinerInvalidWikilink: return "Wikilink-Ziel durch Notizbuch-Grenze abgelehnt."
        case .outlinerLockedRedacted: return "Notizgliederung ist bei gesperrter App ausgeblendet."
        case .basesFilterField: return "Zeilen filtern"
        case .basesSortAsc: return "Aufsteigend sortiert"
        case .basesSortDesc: return "Absteigend sortiert"
        case .basesSortNone: return "Unsortiert"
        case .basesNewRowField: return "Neuer Notizpfad (z. B. Ordner/Eintrag.md)"
        case .basesAddRowButton: return "Zeile hinzufügen"
        case .basesDeleteRowButton: return "Zeile löschen"
        case .basesSaveButton: return "Änderungen speichern"
        case .basesDiscardButton: return "Verwerfen"
        case .basesUnsavedBadge: return "Ungespeicherte Datenbankänderungen"
        case .basesReadOnlyBadge: return "Schreibgeschützt"
        case .basesCellLabel: return "Datenbankzelle"
        case .basesInvalidRowPath: return "Ungültiger Notizpfad durch Notizbuch-Grenze abgelehnt."
        case .basesDuplicateRowPath: return "Eine Zeile mit diesem Pfad existiert bereits."
        case .basesSaveFailed: return "Datenbankänderungen konnten nicht gespeichert werden. Änderungen bleiben erhalten."
        case .pdfZoomOutButton: return "PDF verkleinern"
        case .pdfZoomInButton: return "PDF vergrößern"
        case .pdfZoomLabel: return "PDF-Zoom"
        case .pdfRenderedPreview: return "Gerenderte PDF-Seitenvorschau"
        case .pdfErrorCodecRequired: return "PDF-Rendering erfordert die geprüfte Rust-FFI-Host-Laufzeit."
        case .pdfErrorRendererUnavailable: return "Auf diesem Host ist kein PDF-Renderer (pdftoppm oder mutool) verfügbar."
        case .pdfErrorInvalidPng: return "Host hat ungültige oder gefälschte PNG-Bytes zurückgegeben."
        case .pdfErrorInvalidPath: return "PDF-Pfad durch Notizbuch-Grenze abgelehnt."
        case .pdfErrorNotFound: return "PDF-Datei wurde im aktiven Notizbuch nicht gefunden."
        case .pdfErrorInvalidPdf: return "Die ausgewählte Datei ist kein gültiges PDF-Dokument."
        case .pdfErrorAppLocked: return "PDF-Vorschau ist bei gesperrter App ausgeblendet."
        case .pdfRenderedOk: return "PDF-Seite gerendert."

        case .canvasZoomOutButton: return "Canvas verkleinern"
        case .canvasZoomInButton: return "Canvas vergrößern"
        case .canvasResetViewportButton: return "Canvas-Ansicht zurücksetzen"
        case .canvasAddNodeButton: return "Canvas-Knoten hinzufügen"
        case .canvasNodeKindPicker: return "Typ des neuen Canvas-Knotens"
        case .canvasNodeLabelField: return "Text, Notizpfad oder URL des Knotens"
        case .canvasDeleteNodeButton: return "Ausgewählten Canvas-Knoten löschen"
        case .canvasAddEdgeButton: return "Canvas-Verbindung hinzufügen"
        case .canvasEdgeFromField: return "Quellknoten-ID"
        case .canvasEdgeToField: return "Zielknoten-ID"
        case .canvasEdgeLabelField: return "Verbindungsbeschriftung"
        case .canvasDeleteEdgeButton: return "Canvas-Verbindung löschen"
        case .canvasSaveButton: return "Canvas speichern"
        case .canvasDiscardButton: return "Canvas-Änderungen verwerfen"
        case .canvasUnsavedBadge: return "Ungespeicherte Canvas-Änderungen"
        case .canvasLockedRedacted: return "Canvas ist bei gesperrter App ausgeblendet."
        case .canvasErrorConflict: return "Canvas wurde seit dem Laden auf dem Datenträger geändert. Lokale Änderungen bleiben erhalten."
        case .canvasErrorDirtySwitch: return "Speichern oder verwerfen Sie ungespeicherte Canvas-Änderungen vor dem Wechsel."
        case .canvasErrorSaveFailed: return "Canvas konnte nicht gespeichert werden. Ungespeicherte Änderungen bleiben erhalten."
        case .graphZoomOutButton: return "Graph verkleinern"
        case .graphZoomInButton: return "Graph vergrößern"
        case .graphResetViewportButton: return "Graph-Ansicht zurücksetzen"
        case .graphLockedRedacted: return "Wissensgraph ist bei gesperrter App ausgeblendet."
        case .extViewIdField: return "Erweiterungsansichts-ID"
        case .extViewTreeContainer: return "Deklarativer Ansichtsbaum der Erweiterung"
        case .extErrorSandboxRequired: return "Diese Erweiterung erfordert die Host-Sandbox (Luau/WASM) (host_sandbox_vm_required)."
        case .extErrorMaxDepth: return "Die Erweiterungsansicht hat die maximale Verschachtelungstiefe (16) überschritten."
        case .extErrorMaxNodes: return "Die Erweiterungsansicht hat die maximale Knotenanzahl (512) überschritten."
        case .extErrorUnsafeLink: return "Unsicherer Link in der Erweiterungsansicht wurde blockiert."
        case .extErrorAppLocked: return "Erweiterungsansichten sind bei gesperrter App ausgeblendet."
        case .auxDrawingToolSelect: return "Auswahlwerkzeug"
        case .auxDrawingToolPen: return "Freihandstift-Werkzeug"
        case .auxDrawingToolRect: return "Rechteck-Werkzeug"
        case .auxDrawingToolEllipse: return "Ellipsen-Werkzeug"
        case .auxDrawingToolArrow: return "Pfeil-Werkzeug"
        case .auxDrawingToolText: return "Text-Werkzeug"
        case .auxDrawingRedoButton: return "Zeichenschritt wiederholen"
        case .auxDrawingDeleteSelectedButton: return "Ausgewähltes Zeichenelement löschen"
        case .auxDrawingTextField: return "Textbeschriftung der Zeichnung"
        case .auxDrawingPlaceTextButton: return "Text auf Zeichenfläche platzieren"
        case .auxDrawingPathField: return "Dateipfad der Zeichnung"
        case .auxDrawingLoadButton: return "Zeichnung aus Notizbuch laden"
        case .auxDrawingExportExcalidrawButton: return "Excalidraw v2 exportieren"
        case .auxDrawingImportExcalidrawButton: return "Excalidraw v2 importieren"
        case .auxDrawingExcalidrawField: return "Excalidraw-Austauschdaten"
        case .auxDrawingLockedRedacted: return "Zeichenfläche ist bei gesperrter App ausgeblendet."
        case .codeDiffHeader: return "Vereinheitlichter Git-Diff"
        case .codeDiffRefreshButton: return "Git-Diff aktualisieren"
        case .codeDiffFilesList: return "Liste geänderter Dateien"
        case .codeDiffLinesViewer: return "Zeilen des Git-Diffs"
        case .codeDiffEmpty: return "Keine Änderungen im Git-Diff."
        case .codeDiffLockedRedacted: return "Git-Diff ist bei gesperrter App ausgeblendet."
        case .ptyHeader: return "Terminal (PTY)"
        case .ptyOpenButton: return "PTY-Sitzung öffnen"
        case .ptyCloseButton: return "PTY-Sitzung schließen"
        case .ptyReadButton: return "PTY-Ausgabe lesen"
        case .ptySendButton: return "PTY-Befehl senden"
        case .ptyInputField: return "Terminal-Befehlseingabe"
        case .ptyOutputViewer: return "Terminalausgabe"
        case .ptyEmptyOutput: return "Noch keine Terminalausgabe."
        case .ptyErrorHostRequired: return "Das interaktive PTY-Terminal erfordert die verbundene Rust-FFI-Hostlaufzeit (host_pty_required)."
        case .ptyErrorNotOpen: return "Keine aktive PTY-Sitzung — öffnen Sie zuerst das Terminal."
        case .ptyErrorAppLocked: return "Terminalsitzung ist bei gesperrter App blockiert."
        }
    }
}

/// Cross-platform VoiceOver status announcer with strict PIN / passphrase redaction.
/// Never emits credential text (PINs, passphrases, passwords, or secret tokens) to
/// `NSAccessibility` (macOS) or `UIAccessibility` (iOS).
@MainActor
public final class BrulionVoiceOverAnnouncer {
    public private(set) var lastAnnouncement: String = ""
    public private(set) var announcementHistory: [String] = []
    private let maxHistoryCount = 32

    public init() {}

    /// Strips explicit candidate secrets plus JSON/plaintext PIN, password, passphrase,
    /// and token patterns before any text reaches VoiceOver.
    public nonisolated static func sanitizeAnnouncement(
        _ message: String,
        secretCandidates: [String] = []
    ) -> String {
        var result = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !result.isEmpty else { return "" }

        for candidate in secretCandidates {
            let trimmed = candidate.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                result = result.replacingOccurrences(of: trimmed, with: "[redacted]")
            }
        }

        let patterns: [(String, String)] = [
            ("(\"(?:pin|password|passphrase|secret|token|haslo|hasło)\"\\s*:\\s*\")[^\"]*(\")", "$1[redacted]$2"),
            ("(?i)\\b(pin|password|passphrase|hasło|haslo|passwort|token|secret)\\b(\\s*[:=]\\s*|\\s+)([^\\s,;\"'\\]}]+)", "$1$2[redacted]"),
        ]
        for (pattern, template) in patterns {
            if let regex = try? NSRegularExpression(pattern: pattern, options: []) {
                let fullRange = NSRange(result.startIndex..<result.endIndex, in: result)
                result = regex.stringByReplacingMatches(
                    in: result,
                    options: [],
                    range: fullRange,
                    withTemplate: template
                )
            }
        }
        return result
    }

    @discardableResult
    public func announce(
        _ message: String,
        highPriority: Bool = false,
        secretCandidates: [String] = []
    ) -> String {
        let sanitized = Self.sanitizeAnnouncement(message, secretCandidates: secretCandidates)
        guard !sanitized.isEmpty else { return "" }

        lastAnnouncement = sanitized
        announcementHistory.append(sanitized)
        if announcementHistory.count > maxHistoryCount {
            announcementHistory.removeFirst(announcementHistory.count - maxHistoryCount)
        }

        #if os(macOS)
        if let app = NSApp {
            let target: Any = app.mainWindow ?? app.keyWindow ?? app
            let level: NSAccessibilityPriorityLevel = highPriority ? .high : .medium
            NSAccessibility.post(
                element: target,
                notification: .announcementRequested,
                userInfo: [
                    .announcement: sanitized,
                    .priority: level.rawValue,
                ]
            )
        }
        #elseif os(iOS)
        UIAccessibility.post(notification: .announcement, argument: sanitized)
        #endif

        return sanitized
    }
}

extension View {
    /// Attaches macOS Escape-key dismissal (`.onExitCommand`) cleanly behind `#if os(macOS)`
    /// while remaining 100% compatible with iOS SwiftUI compilation.
    @ViewBuilder
    func brulionEscapeDismiss(_ action: @escaping () -> Void) -> some View {
        #if os(macOS)
        self.onExitCommand(perform: action)
        #else
        self
        #endif
    }
}
