import CoreGraphics
import Foundation
import SwiftUI

#if os(macOS)
import AppKit
#endif

/// Platform-neutral view model driving all 21 canonical destinations, 6 auxiliary views,
/// 20 settings sections, unified `host_call` dispatch, UI orchestration, EN/PL/DE i18n,
/// Vim mode (`vim.feed`), and fail-closed Rust Crypto TCB verification.
@MainActor
public final class BrulionViewModel: ObservableObject {
    // MARK: - Navigation & Chrome
    @Published public var selectedDestination: DestinationKind = .page
    @Published public var selectedSettingsSection: SettingsSectionId = .appearance
    @Published public var activeAuxiliaryView: AuxiliaryViewKind?
    @Published public var isDarkMode: Bool = true
    @Published public var locale: BrulionLocale = .en
    @Published public var showSidebar: Bool = true
    @Published public var showInspector: Bool = false
    @Published public var focusMode: Bool = false
    @Published public var showCommandPalette: Bool = false
    @Published public var commandPaletteQuery: String = ""

    // MARK: - Vault & Editor State
    @Published public var vaultPath: String = "/brulion-apple"
    @Published public var activePageId: String = "Welcome.md"
    @Published public var editorContent: String = ""
    @Published public var isDirty: Bool = false
    @Published public private(set) var isImeComposing: Bool = false
    @Published public var journalDate: String = "2026-12-27"
    @Published public var newTaskText: String = ""
    @Published public var searchQuery: String = ""
    @Published public var newNoteTitle: String = ""
    @Published public var vimEnabled: Bool = false
    @Published public var vimKeyInput: String = "jdd"
    @Published public var vimOutputJson: String = "{}"

    // MARK: - Live Backend Snapshots (Raw Diagnostic Buffers)
    @Published public var treeJson: String = "{}"
    @Published public var allPagesJson: String = "[]"
    @Published public var searchResultsJson: String = "[]"
    @Published public var tasksJson: String = "[]"
    @Published public var calendarJson: String = "[]"
    @Published public var flashcardsJson: String = "[]"
    @Published public var habitsJson: String = "[]"
    @Published public var gymJson: String = "{}"
    @Published public var canvasJson: String = "[]"
    @Published public var basesJson: String = "[]"
    @Published public var tagsJson: String = "[]"
    @Published public var graphJson: String = "{}"
    @Published public var attachmentsJson: String = "[]"
    @Published public var agentsJson: String = "[]"
    @Published public var projectsJson: String = "[]"
    @Published public var extensionsJson: String = "[]"
    @Published public var extensionViewJson: String = "{}"
    @Published public var settingsJson: String = "{}"
    @Published public var ioFormatsJson: String = "[]"
    @Published public var backupsJson: String = "[]"
    @Published public var logsJson: String = "[]"
    @Published public var pdfStatusJson: String = "{}"
    @Published public var webViewerStatusJson: String = "{}"
    @Published public var remindersStatusJson: String = "{}"
    @Published public var latestEventsJson: String = "[]"
    @Published public var uiStateJson: String = "{}"

    // MARK: - Typed Decoded Domain Models
    @Published public private(set) var vaultTree: VaultTreeSnapshot = .empty
    @Published public private(set) var allPages: [PageMetaItem] = []
    @Published public private(set) var allPagesError: String?
    @Published public private(set) var searchHits: [SearchHitItem] = []
    @Published public private(set) var searchError: String?
    @Published public private(set) var tags: [TagSummaryItem] = []
    @Published public private(set) var tagsError: String?
    @Published public private(set) var calendarItems: [CalendarEntryItem] = []
    @Published public private(set) var calendarError: String?
    @Published public private(set) var tasks: [TaskItem] = []
    @Published public private(set) var tasksError: String?
    @Published public private(set) var dueFlashcards: [FlashcardItem] = []
    @Published public private(set) var flashcardsError: String?
    @Published public private(set) var habits: [HabitSummaryItem] = []
    @Published public private(set) var habitsError: String?
    @Published public private(set) var gymSummary: GymSummaryData = .empty
    @Published public private(set) var gymError: String?
    @Published public private(set) var canvasFiles: [CanvasFileItem] = []
    @Published public private(set) var canvasError: String?
    @Published public private(set) var activeCanvasDocument: CanvasDocumentData?
    @Published public private(set) var activeCanvasError: String?
    @Published public private(set) var baseFiles: [BaseFileItem] = []
    @Published public private(set) var basesError: String?
    @Published public private(set) var activeBaseResult: BaseEvaluationData?
    @Published public private(set) var activeBaseError: String?
    @Published public private(set) var graphData: GraphDataModel = .empty
    @Published public private(set) var graphError: String?
    @Published public private(set) var attachments: [AttachmentItem] = []
    @Published public private(set) var attachmentsError: String?
    @Published public private(set) var agentThreads: [AgentThreadItem] = []
    @Published public private(set) var agentsError: String?
    @Published public private(set) var agentStreamState: AgentStreamStateModel = .idle
    @Published public private(set) var agentStreamError: String?
    @Published public private(set) var projects: [ProjectItem] = []
    @Published public private(set) var projectsError: String?
    @Published public private(set) var extensions: [ExtensionItem] = []
    @Published public private(set) var extensionsError: String?
    @Published public private(set) var extensionRenderData: ExtensionRenderData?
    @Published public private(set) var extensionRenderError: String?
    @Published public private(set) var pdfStatus: PdfStatusSummary = .empty
    @Published public private(set) var pdfError: String?
    @Published public private(set) var webViewerStatus: WebViewerStatusSummary = .empty
    @Published public private(set) var webViewerError: String?
    @Published public private(set) var backups: [BackupEntryItem] = []
    @Published public private(set) var backupsError: String?
    @Published public private(set) var diagnosticLogs: [DiagnosticLogItem] = []
    @Published public private(set) var logsError: String?
    @Published public private(set) var vimStatus: VimStatusSummary = .idle
    @Published public private(set) var remindersStatus: RemindersStatusSummary = .empty
    @Published public private(set) var ioFormats: [IoFormatItem] = []
    @Published public private(set) var ioFormatsError: String?
    @Published public private(set) var uiStateSummary: UiStateSummary = .empty
    @Published public private(set) var hostEvents: [HostEventItem] = []

    // MARK: - Interactive Domain Form & Selection State
    @Published public var calendarStartDate: String = "2026-12-01"
    @Published public var calendarEndDate: String = "2026-12-31"
    @Published public var showCompletedTasks: Bool = true
    @Published public var newHabitName: String = ""
    @Published public var newHabitSchedule: String = "daily"
    @Published public var gymExerciseInput: String = ""
    @Published public var gymWeightInput: String = "60"
    @Published public var gymSetsInput: String = "3"
    @Published public var gymRepsInput: String = "8"
    @Published public var selectedCanvasPath: String?
    @Published public var selectedBasePath: String?
    @Published public var selectedGraphNodeId: String?
    @Published public var selectedTag: String?
    @Published public var selectedProjectId: String?
    @Published public var selectedExtensionId: String = "example"
    @Published public var selectedExtensionViewId: String = "overview"
    @Published public var pdfDocumentPath: String = "Sample.pdf"
    @Published public var pdfPageIndex: Int = 0
    @Published public var webViewerUrl: String = "https://example.com"
    @Published public var logsSearchQuery: String = ""
    @Published public var logsLevelFilter: String = "all"

    // MARK: - Agent Streaming & Reminders Orchestration
    @Published public var agentThreadId: String = "thread-apple-1"
    @Published public var agentPromptInput: String = ""
    @Published public var agentStreamJson: String = "{}"
    @Published public var nextDueReminderJson: String = "{}"

    // MARK: - DrawingBoard State
    @Published public var drawingStrokes: [DrawingStroke] = []
    @Published public var activeStrokeColorHex: UInt32 = 0xff7a66
    @Published public var activeStrokeWidth: CGFloat = 3.0
    @Published public var drawingSaveStatus: String = ""

    // MARK: - Security, Quit Negotiation & Honest Boundary Status
    @Published public var cryptoTcbVerified: Bool = false
    @Published public var rustCryptoBackendLoaded: Bool = false
    @Published public var appLocked: Bool = false
    @Published public var windowHoldCount: Int = 0
    @Published public var pendingQuitDirtyPaths: [String] = []
    @Published public var showQuitConfirmation: Bool = false
    @Published public var persistenceRev: UInt64 = 0
    @Published public var lastHostBoundaryOutcome: BrulionBoundaryOutcome?
    @Published public var statusMessage: String = "Initializing..."
    @Published public private(set) var lastVoiceOverAnnouncement: String = ""
    @Published public private(set) var destinationBeforeAuxiliary: DestinationKind?
    @Published public var localizedNavTitles: [DestinationKind: String] = [:]
    @Published public var polishPluralSample: String = ""

    public let voiceOverAnnouncer = BrulionVoiceOverAnnouncer()
    private var bridge: BrulionFFIBridge?
    private var hybridRouter: BrulionHybridRouter?

    public var palette: BrulionPalette {
        isDarkMode ? .nocny2 : .papier2
    }

    public var isBridgeConnected: Bool {
        bridge?.isOpen ?? false
    }

    public var isRustCryptoAttached: Bool {
        hybridRouter?.isRustFfiLoaded ?? false
    }

    public init(
        bridge: BrulionFFIBridge? = nil,
        hybridRouter: BrulionHybridRouter? = nil,
        autoBootstrap: Bool = true
    ) {
        self.bridge = bridge
        self.hybridRouter = hybridRouter
        if let bridge {
            hybridRouter?.setBloodBridge(bridge)
            rustCryptoBackendLoaded = hybridRouter?.isRustFfiLoaded ?? false
            cryptoTcbVerified = bridge.verifyRustCryptoTcb()
            refreshTranslations()
            refreshUiState()
            refreshMetadata()
            statusMessage = "Connected (ABI v\(BrulionFFIBridge.abiVersion()))"
        } else if autoBootstrap {
            bootstrap()
        } else {
            rustCryptoBackendLoaded = hybridRouter?.isRustFfiLoaded ?? false
            statusMessage = "No backend session attached"
        }
    }

    /// Attaches or replaces the dynamic hybrid router used for fail-closed crypto routing.
    public func attachHybridRouter(_ router: BrulionHybridRouter) {
        if let bridge {
            router.setBloodBridge(bridge)
        }
        hybridRouter = router
        rustCryptoBackendLoaded = router.isRustFfiLoaded
        statusMessage = router.isRustFfiLoaded
            ? "Audited Rust FFI attached (ABI v\(router.loadedRustAbiVersion ?? 0))"
            : "Hybrid router attached (Rust FFI unattached — fail-closed)"
    }

    // MARK: - Lifecycle

    public func bootstrap(vaultPath: String = "/brulion-apple") {
        self.vaultPath = vaultPath
        do {
            let session = try BrulionFFIBridge.openMemory()
            self.bridge = session
            let rustLoadError = bindOrDiscoverHybridRouter(bloodBridge: session, configDir: nil, dataDir: nil)
            self.rustCryptoBackendLoaded = self.hybridRouter?.isRustFfiLoaded ?? false
            let escapedVault = BrulionFFIBridge.jsonEscape(vaultPath)
            _ = try session.rpc(method: "vault.create", paramsJson: "{\"path\":\"\(escapedVault)\"}")
            let seed = "# Brulion Apple SwiftUI\n\nZażółć gęślą jaźń — ąćęłńóśźż.\n\n- [ ] Verify Nocny 2 tokens\n- [ ] Keep E2EE in audited Rust FFI\n"
            _ = try session.rpc(
                method: "page.create",
                paramsJson: encodePageCreate(path: activePageId, content: seed)
            )
            editorContent = seed
            isDirty = false
            cryptoTcbVerified = session.verifyRustCryptoTcb()
            _ = try? session.uiActionRaw(actionJson: "{\"action\":\"set_locale\",\"locale\":\"\(locale.rawValue)\"}")
            refreshTranslations()
            refreshMetadata()
            refreshUiState()
            if let rustLoadError {
                statusMessage = "Ready (Rust FFI unavailable — fail-closed: \(rustLoadError))"
            } else {
                statusMessage = "Ready (ABI v\(BrulionFFIBridge.abiVersion()))"
            }
        } catch {
            cryptoTcbVerified = false
            statusMessage = "Init failed: \(error.localizedDescription)"
        }
    }

    public func bootstrapDisk(configDir: String, dataDir: String, vaultPath: String) {
        self.vaultPath = vaultPath
        do {
            let session = try BrulionFFIBridge.openDisk(configDir: configDir, dataDir: dataDir)
            self.bridge = session
            let rustLoadError = bindOrDiscoverHybridRouter(
                bloodBridge: session,
                configDir: configDir,
                dataDir: dataDir
            )
            self.rustCryptoBackendLoaded = self.hybridRouter?.isRustFfiLoaded ?? false
            cryptoTcbVerified = session.verifyRustCryptoTcb()
            let escapedVault = BrulionFFIBridge.jsonEscape(vaultPath)
            _ = try session.rpcRaw(method: "vault.open", paramsJson: "{\"path\":\"\(escapedVault)\"}")
            refreshTranslations()
            refreshMetadata()
            refreshUiState()
            if let rustLoadError {
                statusMessage = "Disk vault ready (Rust FFI unavailable — fail-closed: \(rustLoadError))"
            } else {
                statusMessage = "Disk vault ready (ABI v\(BrulionFFIBridge.abiVersion()))"
            }
        } catch {
            cryptoTcbVerified = false
            statusMessage = "Disk init failed: \(error.localizedDescription)"
        }
    }

    private func bindOrDiscoverHybridRouter(
        bloodBridge: BrulionFFIBridge,
        configDir: String?,
        dataDir: String?
    ) -> String? {
        if let existing = hybridRouter {
            existing.setBloodBridge(bloodBridge)
            return nil
        }
        do {
            hybridRouter = try BrulionHybridRouter.fromEnvironment(
                bloodBridge: bloodBridge,
                configDir: configDir,
                dataDir: dataDir
            )
            return nil
        } catch {
            hybridRouter = BrulionHybridRouter(bloodBridge: bloodBridge)
            return error.localizedDescription
        }
    }

    // MARK: - Navigation & Views

    public func a11y(_ key: BrulionA11yString) -> String {
        key.localized(for: locale)
    }

    @discardableResult
    public func announceVoiceOver(
        _ message: String,
        highPriority: Bool = false,
        secretCandidates: [String] = []
    ) -> String {
        let emitted = voiceOverAnnouncer.announce(
            message,
            highPriority: highPriority,
            secretCandidates: secretCandidates
        )
        if !emitted.isEmpty {
            lastVoiceOverAnnouncement = emitted
        }
        return emitted
    }

    public func label(for destination: DestinationKind) -> String {
        localizedNavTitles[destination] ?? destination.defaultTitle
    }

    public func navigate(to destination: DestinationKind, pagePath: String? = nil) {
        if let pagePath, !pagePath.isEmpty, pagePath != activePageId {
            guard flushDirtyEditsIfNeeded() else {
                return
            }
            activePageId = pagePath
            isImeComposing = false
        }

        selectedDestination = destination
        if let bridge {
            var json = "{\"action\":\"navigate\",\"destination\":\"\(destination.rawValue)\""
            if let pagePath, !pagePath.isEmpty {
                json += ",\"page_path\":\"\(BrulionFFIBridge.jsonEscape(pagePath))\""
            }
            json += "}"
            _ = try? bridge.uiActionRaw(actionJson: json)
            refreshUiState()
            loadDestinationData(destination)
        }
        statusMessage = label(for: destination)
    }

    public func openAuxiliary(_ view: AuxiliaryViewKind) {
        if activeAuxiliaryView == nil {
            destinationBeforeAuxiliary = selectedDestination
        }
        activeAuxiliaryView = view
        switch view {
        case .backupsView:
            refreshBackups()
        case .logsView:
            fetchDiagnosticLogs()
        case .scanView:
            statusMessage = "Scan ready — document scanner requires host runtime"
        case .drawingBoard:
            statusMessage = "DrawingBoard ready"
        case .startView:
            refreshMetadata()
        case .introView:
            statusMessage = "Intro walkthrough"
        }
    }

    public func closeAuxiliary() {
        let wasOpen = activeAuxiliaryView != nil
        activeAuxiliaryView = nil
        if let previous = destinationBeforeAuxiliary {
            selectedDestination = previous
            destinationBeforeAuxiliary = nil
        }
        if wasOpen {
            announceVoiceOver(a11y(.announceOverlayClosed))
        }
    }

    /// Dismisses the topmost modal overlay (Quit confirmation -> Command Palette -> Auxiliary dialog)
    /// when Escape (`.onExitCommand` / `.cancelAction`) is pressed, restoring previous navigation state.
    @discardableResult
    public func dismissActiveOverlay() -> Bool {
        if showQuitConfirmation {
            showQuitConfirmation = false
            announceVoiceOver(a11y(.announceOverlayClosed))
            return true
        }
        if showCommandPalette {
            closeCommandPalette()
            announceVoiceOver(a11y(.announceOverlayClosed))
            return true
        }
        if activeAuxiliaryView != nil {
            closeAuxiliary()
            return true
        }
        return false
    }

    public func selectSettingsSection(_ section: SettingsSectionId) {
        selectedSettingsSection = section
        if section.isAndroidOnly {
            statusMessage = "Android-only settings are unavailable on Apple platforms"
            return
        }
        switch section {
        case .language:
            refreshTranslations()
        case .security:
            verifyCryptoTcb()
        case .reminders:
            fetchRemindersStatus()
        case .backups:
            refreshBackups()
        case .io:
            refreshIoFormats()
        case .extensions:
            loadDestinationData(.extensions)
        case .system:
            refreshUiState()
        default:
            break
        }
    }

    public func openCommandPalette() {
        commandPaletteQuery = ""
        showCommandPalette = true
    }

    public func closeCommandPalette() {
        showCommandPalette = false
    }

    public func openNote(path: String) {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        navigate(to: .page, pagePath: trimmed)
    }

    public func loadDestinationData(_ destination: DestinationKind) {
        guard let bridge else { return }
        switch destination {
        case .page:
            _ = reloadActivePageIfClean()
        case .journal:
            openTodayJournal(date: journalDate)
        case .calendar:
            let startEsc = BrulionFFIBridge.jsonEscape(calendarStartDate)
            let endEsc = BrulionFFIBridge.jsonEscape(calendarEndDate)
            if let res = try? bridge.rpc(method: "calendar.range", paramsJson: "{\"start\":\"\(startEsc)\",\"end\":\"\(endEsc)\"}") {
                applyCalendarJson(res)
            }
        case .tasks:
            if let res = try? bridge.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}") {
                applyTasksJson(res)
            }
        case .flashcards:
            if let res = try? bridge.rpc(method: "flashcards.due", paramsJson: "{}") {
                applyFlashcardsJson(res)
            }
        case .habits:
            if let res = try? bridge.rpc(method: "habits.summary", paramsJson: "{}") {
                applyHabitsJson(res)
            }
        case .gym:
            if let res = try? bridge.rpc(method: "gym.summary", paramsJson: "{}") {
                applyGymJson(res)
            }
        case .canvas:
            if let res = try? bridge.rpc(method: "canvas.list", paramsJson: "{}") {
                applyCanvasListJson(res)
                if let first = selectedCanvasPath ?? canvasFiles.first?.path {
                    selectCanvas(path: first)
                }
            }
        case .bases:
            if let res = try? bridge.rpc(method: "bases.list", paramsJson: "{}") {
                applyBasesListJson(res)
                if let first = selectedBasePath ?? baseFiles.first?.path {
                    selectBase(path: first)
                }
            }
        case .allPages:
            if let res = try? bridge.rpc(method: "pages.listMeta", paramsJson: "{}") {
                applyAllPagesJson(res)
            }
        case .tags:
            if let res = try? bridge.rpc(method: "tags.list", paramsJson: "{}") {
                applyTagsJson(res)
            }
        case .graph:
            if let res = try? bridge.rpc(method: "graph.data", paramsJson: "{}") {
                applyGraphJson(res)
            }
        case .search:
            if !searchQuery.isEmpty {
                runSearch()
            }
        case .attachments:
            if let res = try? bridge.rpc(method: "attachments.list", paramsJson: "{}") {
                applyAttachmentsJson(res)
            }
        case .agents:
            if let res = try? bridge.rpc(method: "agents.list", paramsJson: "{}") {
                applyAgentsListJson(res)
            }
        case .projects:
            if let res = try? bridge.rpc(method: "projects.list", paramsJson: "{}") {
                applyProjectsJson(res)
            }
        case .extensions:
            if let res = try? bridge.rpc(method: "extensions.list", paramsJson: "{}") {
                applyExtensionsJson(res)
            }
        case .extension:
            renderExtensionView(extId: selectedExtensionId, viewId: selectedExtensionViewId)
        case .settings:
            if let res = try? bridge.rpc(method: "settings.get", paramsJson: "{}") {
                settingsJson = res
            }
        case .pdf:
            inspectPdf(path: pdfDocumentPath)
        case .webViewer:
            checkWebViewerUrl(webViewerUrl)
        }
    }

    // MARK: - Core Note & Domain RPCs (with Polish IME & Dirty-Buffer Protection)

    /// Marks active IME dead-key / marked-text composition so background refreshes never
    /// overwrite in-progress Polish diacritic input.
    public func beginImeComposition() {
        isImeComposing = true
    }

    /// Ends active IME composition after committed text reaches the editor buffer.
    public func endImeComposition() {
        isImeComposing = false
    }

    public func markEditorDirty() {
        guard !isDirty else { return }
        isDirty = true
        holdWindow(windowId: "main", reason: "unsaved", dirtyPath: activePageId)
    }

    /// Reloads `activePageId` from the backend ONLY when the editor has no unsaved edits
    /// and no active IME dead-key / marked-text composition. Never overwrites dirty text.
    @discardableResult
    public func reloadActivePageIfClean() -> Bool {
        guard !isDirty, !isImeComposing, let bridge else {
            return false
        }
        let esc = BrulionFFIBridge.jsonEscape(activePageId)
        guard let reply = try? bridge.rpc(method: "page.read", paramsJson: "{\"pageId\":\"\(esc)\"}") else {
            return false
        }
        if let detail = Self.extractPageDetail(from: reply) {
            editorContent = detail.content
        } else {
            editorContent = reply
        }
        return true
    }

    /// Persists active unsaved edits to `activePageId` before switching pages or creating a note.
    /// Returns `false` if saving fails so the caller never silently discards dirty edits.
    @discardableResult
    public func flushDirtyEditsIfNeeded() -> Bool {
        guard isDirty else { return true }
        guard let bridge else { return false }
        do {
            _ = try bridge.rpc(
                method: "page.write",
                paramsJson: encodePageWrite(pageId: activePageId, content: editorContent)
            )
            isDirty = false
            releaseWindow(windowId: "main")
            return true
        } catch {
            statusMessage = "Save error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
            return false
        }
    }

    public func createNewNote(title: String? = nil, content: String? = nil) {
        guard let bridge else {
            statusMessage = "Cannot create note: no active session"
            announceVoiceOver(statusMessage, highPriority: true)
            return
        }
        guard flushDirtyEditsIfNeeded() else {
            return
        }
        let rawTitle = (title ?? newNoteTitle).trimmingCharacters(in: .whitespacesAndNewlines)
        let noteName = rawTitle.isEmpty ? "Untitled-\(Int(persistenceRev) + 1).md" : (rawTitle.hasSuffix(".md") ? rawTitle : "\(rawTitle).md")
        let body = content ?? "# \(rawTitle.isEmpty ? "Nowa notatka" : rawTitle)\n\n"
        do {
            _ = try bridge.rpc(method: "page.create", paramsJson: encodePageCreate(path: noteName, content: body))
            activePageId = noteName
            editorContent = body
            newNoteTitle = ""
            isDirty = false
            isImeComposing = false
            selectedDestination = .page
            refreshMetadata()
            statusMessage = "Created \(noteName)"
        } catch {
            statusMessage = "Create error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func saveActiveNote() {
        guard let bridge else {
            statusMessage = "Cannot save: no active session"
            announceVoiceOver(statusMessage, highPriority: true)
            return
        }
        do {
            _ = try bridge.rpc(
                method: "page.write",
                paramsJson: encodePageWrite(pageId: activePageId, content: editorContent)
            )
            isDirty = false
            releaseWindow(windowId: "main")
            refreshMetadata()
            statusMessage = "Saved \(activePageId)"
            announceVoiceOver("\(a11y(.announceNoteSaved)) \(activePageId)")
        } catch {
            statusMessage = "Save error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func openTodayJournal(date: String? = nil) {
        guard let bridge else { return }
        let target = date ?? journalDate
        guard flushDirtyEditsIfNeeded() else {
            return
        }
        journalDate = target
        selectedDestination = .journal
        do {
            let reply = try bridge.rpc(
                method: "journal.dayPage",
                paramsJson: "{\"date\":\"\(BrulionFFIBridge.jsonEscape(target))\"}"
            )
            if let detail = Self.extractPageDetail(from: reply) {
                if let resolvedPath = detail.path, !resolvedPath.isEmpty {
                    activePageId = resolvedPath
                }
                editorContent = detail.content
            } else {
                editorContent = reply
            }
            isDirty = false
            isImeComposing = false
            refreshMetadata()
            statusMessage = "Journal \(target)"
        } catch {
            statusMessage = "Journal error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func runSearch() {
        guard let bridge else { return }
        let escaped = BrulionFFIBridge.jsonEscape(searchQuery)
        do {
            let reply = try bridge.rpc(
                method: "search.query",
                paramsJson: "{\"query\":\"\(escaped)\"}"
            )
            applySearchResultsJson(reply)
            statusMessage = "Search updated"
        } catch {
            statusMessage = "Search error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func addTask(pageId: String? = nil) {
        guard let bridge else { return }
        let text = newTaskText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }

        // If `tasks.add` targets the currently edited page (or the active journal page),
        // flush unsaved edits first so the task appends to the latest text without data loss.
        // If another note is dirty in the editor, keep its unsaved buffer untouched.
        let targetsActivePage: Bool
        if let pageId, !pageId.isEmpty {
            targetsActivePage = (pageId == activePageId)
        } else {
            targetsActivePage = activePageId.lowercased().hasPrefix("journals/")
        }
        if targetsActivePage && isDirty {
            guard flushDirtyEditsIfNeeded() else { return }
        }

        let esc = BrulionFFIBridge.jsonEscape(text)
        let params: String
        if let pageId, !pageId.isEmpty {
            params = "{\"text\":\"\(esc)\",\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\"}"
        } else {
            params = "{\"text\":\"\(esc)\"}"
        }

        do {
            _ = try bridge.rpc(method: "tasks.add", paramsJson: params)
            newTaskText = ""
            if targetsActivePage {
                _ = reloadActivePageIfClean()
            }
            loadDestinationData(.tasks)
            refreshMetadata()
            statusMessage = "Task added"
        } catch {
            statusMessage = "Task add error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func toggleTask(pageId: String? = nil, lineIdx: Int = 2) {
        guard let bridge else { return }
        let esc = BrulionFFIBridge.jsonEscape(pageId ?? activePageId)
        do {
            _ = try bridge.rpc(
                method: "tasks.toggle",
                paramsJson: "{\"pageId\":\"\(esc)\",\"lineIdx\":\(lineIdx)}"
            )
            loadDestinationData(.tasks)
            refreshMetadata()
            statusMessage = "Task toggled"
        } catch {
            statusMessage = "Task error: \(error.localizedDescription)"
        }
    }

    public func reviewFlashcard(cardId: String, grade: String) {
        guard let bridge else { return }
        let escId = BrulionFFIBridge.jsonEscape(cardId)
        let escGrade = BrulionFFIBridge.jsonEscape(grade)
        do {
            _ = try bridge.rpc(
                method: "flashcards.review",
                paramsJson: "{\"cardId\":\"\(escId)\",\"grade\":\"\(escGrade)\"}"
            )
            loadDestinationData(.flashcards)
            refreshMetadata()
            statusMessage = "Flashcard graded (\(grade))"
        } catch {
            statusMessage = "Flashcard review error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func createHabit(name: String? = nil, schedule: String? = nil) {
        guard let bridge else { return }
        let trimmed = (name ?? newHabitName).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let sched = (schedule ?? newHabitSchedule).trimmingCharacters(in: .whitespacesAndNewlines)
        let escName = BrulionFFIBridge.jsonEscape(trimmed)
        let escSched = BrulionFFIBridge.jsonEscape(sched.isEmpty ? "daily" : sched)
        do {
            _ = try bridge.rpc(
                method: "habits.create",
                paramsJson: "{\"name\":\"\(escName)\",\"schedule\":\"\(escSched)\"}"
            )
            newHabitName = ""
            loadDestinationData(.habits)
            refreshMetadata()
            statusMessage = "Habit added: \(trimmed)"
        } catch {
            statusMessage = "Habit error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func toggleHabit(name: String) {
        guard let bridge else { return }
        let escName = BrulionFFIBridge.jsonEscape(name)
        do {
            _ = try bridge.rpc(
                method: "habits.toggle",
                paramsJson: "{\"name\":\"\(escName)\"}"
            )
            loadDestinationData(.habits)
            refreshMetadata()
            statusMessage = "Habit toggled: \(name)"
        } catch {
            statusMessage = "Habit toggle error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func logGymSet(
        exercise: String? = nil,
        weightKg: Double? = nil,
        sets: Int? = nil,
        reps: Int? = nil,
        date: String? = nil
    ) {
        guard let bridge else { return }
        let exName = (exercise ?? gymExerciseInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !exName.isEmpty else { return }
        let parsedWeight = weightKg ?? Double(gymWeightInput.replacingOccurrences(of: ",", with: ".")) ?? 60.0
        let parsedSets = max(1, sets ?? Int(gymSetsInput) ?? 3)
        let parsedReps = max(1, reps ?? Int(gymRepsInput) ?? 8)
        let escEx = BrulionFFIBridge.jsonEscape(exName)
        var params = "{\"exercise\":\"\(escEx)\",\"weightKg\":\(parsedWeight),\"sets\":\(parsedSets),\"reps\":\(parsedReps)"
        if let date, !date.isEmpty {
            params += ",\"date\":\"\(BrulionFFIBridge.jsonEscape(date))\""
        }
        params += "}"
        do {
            _ = try bridge.rpc(method: "gym.logSet", paramsJson: params)
            gymExerciseInput = ""
            loadDestinationData(.gym)
            refreshMetadata()
            statusMessage = "Logged \(exName)"
        } catch {
            statusMessage = "Gym log error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func selectCanvas(path: String) {
        selectedCanvasPath = path
        guard let bridge else { return }
        let escPath = BrulionFFIBridge.jsonEscape(path)
        do {
            let reply = try bridge.rpc(method: "canvas.read", paramsJson: "{\"path\":\"\(escPath)\"}")
            applyCanvasDocumentJson(path: path, rawJson: reply)
        } catch {
            activeCanvasDocument = nil
            activeCanvasError = error.localizedDescription
        }
    }

    public func selectBase(path: String) {
        selectedBasePath = path
        guard let bridge else { return }
        let escPath = BrulionFFIBridge.jsonEscape(path)
        do {
            let reply = try bridge.rpc(method: "bases.evaluate", paramsJson: "{\"path\":\"\(escPath)\"}")
            applyBaseEvaluationJson(path: path, rawJson: reply)
        } catch {
            activeBaseResult = nil
            activeBaseError = error.localizedDescription
        }
    }

    public func toggleExtension(id: String, enabled: Bool) {
        guard let bridge else { return }
        let escId = BrulionFFIBridge.jsonEscape(id)
        do {
            _ = try bridge.rpc(
                method: "extensions.toggle",
                paramsJson: "{\"extId\":\"\(escId)\",\"enabled\":\(enabled)}"
            )
            loadDestinationData(.extensions)
            statusMessage = "\(id): \(enabled ? "enabled" : "disabled")"
        } catch {
            statusMessage = "Extension toggle error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    public func renderExtensionView(extId: String? = nil, viewId: String? = nil) {
        let targetExt = (extId ?? selectedExtensionId).trimmingCharacters(in: .whitespacesAndNewlines)
        let targetView = (viewId ?? selectedExtensionViewId).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedExt = targetExt.isEmpty ? "example" : targetExt
        let resolvedView = targetView.isEmpty ? "overview" : targetView
        selectedExtensionId = resolvedExt
        selectedExtensionViewId = resolvedView
        let escExt = BrulionFFIBridge.jsonEscape(resolvedExt)
        let escView = BrulionFFIBridge.jsonEscape(resolvedView)
        let outcome = callRpcOutcome(
            method: "extensions.sandboxRenderView",
            paramsJson: "{\"extId\":\"\(escExt)\",\"viewId\":\"\(escView)\"}"
        )
        applyExtensionViewJson(outcomeSummaryJson(outcome))
    }

    public func inspectPdf(path: String? = nil) {
        let target = (path ?? pdfDocumentPath).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolved = target.isEmpty ? "Sample.pdf" : target
        pdfDocumentPath = resolved
        let esc = BrulionFFIBridge.jsonEscape(resolved)
        let outcome = callHost(command: "pdf_inspect", paramsJson: "{\"path\":\"\(esc)\"}")
        applyPdfStatusJson(outcomeSummaryJson(outcome))
    }

    public func renderPdfPage(path: String? = nil, page: Int? = nil) {
        let target = (path ?? pdfDocumentPath).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolved = target.isEmpty ? "Sample.pdf" : target
        let targetPage = max(0, page ?? pdfPageIndex)
        pdfDocumentPath = resolved
        pdfPageIndex = targetPage
        let esc = BrulionFFIBridge.jsonEscape(resolved)
        let outcome = callHost(command: "pdf_render_page", paramsJson: "{\"path\":\"\(esc)\",\"page\":\(targetPage)}")
        applyPdfStatusJson(outcomeSummaryJson(outcome))
        statusMessage = "pdf_render_page: \(outcome.summaryLabel)"
    }

    public func checkWebViewerUrl(_ url: String? = nil) {
        let target = (url ?? webViewerUrl).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolved = target.isEmpty ? "https://example.com" : target
        webViewerUrl = resolved
        let esc = BrulionFFIBridge.jsonEscape(resolved)
        let outcome = callHost(command: "webpicture_download", paramsJson: "{\"url\":\"\(esc)\"}")
        applyWebViewerStatusJson(url: resolved, rawJson: outcomeSummaryJson(outcome))
    }

    public func refreshIoFormats() {
        guard let bridge else { return }
        if let res = try? bridge.rpc(method: "io.formats", paramsJson: "{}") {
            applyIoFormatsJson(res)
        }
    }

    public func refreshBackups() {
        guard let bridge else { return }
        if let res = try? bridge.rpc(method: "backups.list", paramsJson: "{}") {
            applyBackupsJson(res)
        }
    }

    public func createBackup() {
        guard let bridge else { return }
        do {
            _ = try bridge.rpc(method: "backups.create", paramsJson: "{}")
            refreshBackups()
            refreshMetadata()
            statusMessage = "Backup created"
        } catch {
            statusMessage = "Backup error: \(error.localizedDescription)"
        }
    }

    public func restoreBackup(id: String) {
        guard let bridge else { return }
        let escId = BrulionFFIBridge.jsonEscape(id)
        do {
            _ = try bridge.rpc(method: "backups.restore", paramsJson: "{\"backupId\":\"\(escId)\"}")
            refreshBackups()
            refreshMetadata()
            _ = reloadActivePageIfClean()
            statusMessage = "Restored backup \(id)"
        } catch {
            statusMessage = "Backup restore error: \(error.localizedDescription)"
            announceVoiceOver(statusMessage, highPriority: true)
        }
    }

    // MARK: - Vim Mode (`vim.feed` / `vim.reset`)

    public func feedVimKeys(_ keys: String? = nil) {
        guard let bridge else { return }
        let seq = keys ?? vimKeyInput
        let escText = BrulionFFIBridge.jsonEscape(editorContent)
        let escKeys = BrulionFFIBridge.jsonEscape(seq)
        do {
            let reply = try bridge.rpc(
                method: "vim.feed",
                paramsJson: "{\"text\":\"\(escText)\",\"keys\":\"\(escKeys)\"}"
            )
            applyVimOutputJson(reply)
            if let data = reply.data(using: .utf8),
               let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
               let lines = obj["lines"] as? [String]
            {
                editorContent = lines.joined(separator: "\n")
            }
            refreshMetadata()
            statusMessage = "Vim applied: \(seq)"
        } catch {
            statusMessage = "Vim error: \(error.localizedDescription)"
        }
    }

    public func resetVim() {
        guard let bridge else { return }
        _ = try? bridge.rpcRaw(method: "vim.reset", paramsJson: "{}")
        applyVimOutputJson("{}")
        statusMessage = "Vim reset"
    }

    // MARK: - DrawingBoard

    public func addDrawingStroke(_ stroke: DrawingStroke) {
        drawingStrokes.append(stroke)
    }

    public func undoDrawingStroke() {
        if !drawingStrokes.isEmpty {
            drawingStrokes.removeLast()
        }
    }

    public func clearDrawingStrokes() {
        drawingStrokes.removeAll()
        drawingSaveStatus = "Cleared"
    }

    private static let posixLocale = Locale(identifier: "en_US_POSIX")
    private static let drawingCoordLimit: Double = 1_000_000.0
    private static let drawingMaxStrokeWidth: Double = 200.0

    private struct DrawingSaveReply: Decodable {
        let path: String
        let element_count: Int
        let ok: Bool?
        let error: String?
        let error_code: String?
    }

    private static func formatDrawingDouble(_ value: Double) -> String? {
        guard value.isFinite, abs(value) <= drawingCoordLimit else {
            return nil
        }
        let normalized = value == 0.0 ? 0.0 : value
        var formatted = String(format: "%.6f", locale: posixLocale, normalized)
        if formatted.contains(".") {
            while formatted.hasSuffix("0") {
                formatted.removeLast()
            }
            if formatted.hasSuffix(".") {
                formatted.removeLast()
            }
        }
        if formatted == "-0" {
            formatted = "0"
        }
        return formatted
    }

    public func saveDrawing(path: String = "Drawings/Sketch.drawing.json") {
        guard let bridge else {
            drawingSaveStatus = "Cannot save: no active session"
            return
        }
        guard !path.isEmpty else {
            drawingSaveStatus = "Save error: path must not be empty"
            return
        }

        let background = isDarkMode ? "#141417" : "#fcfcff"
        var elementsJson: [String] = []
        elementsJson.reserveCapacity(drawingStrokes.count)
        var emitted = 0
        var totalPoints = 0

        for (index, stroke) in drawingStrokes.enumerated() {
            if stroke.points.isEmpty {
                continue
            }

            let width = Double(stroke.lineWidth)
            guard width.isFinite,
                  width > 0.0,
                  width <= Self.drawingMaxStrokeWidth,
                  let widthStr = Self.formatDrawingDouble(width),
                  widthStr != "0"
            else {
                drawingSaveStatus = "Save error: stroke \(index + 1) has invalid width"
                return
            }

            let firstX = Double(stroke.points[0].x)
            let firstY = Double(stroke.points[0].y)
            guard firstX.isFinite,
                  firstY.isFinite,
                  abs(firstX) <= Self.drawingCoordLimit,
                  abs(firstY) <= Self.drawingCoordLimit
            else {
                drawingSaveStatus = "Save error: stroke \(index + 1) has invalid point"
                return
            }

            var minX = firstX
            var minY = firstY
            var maxX = firstX
            var maxY = firstY
            for pt in stroke.points.dropFirst() {
                let px = Double(pt.x)
                let py = Double(pt.y)
                guard px.isFinite,
                      py.isFinite,
                      abs(px) <= Self.drawingCoordLimit,
                      abs(py) <= Self.drawingCoordLimit
                else {
                    drawingSaveStatus = "Save error: stroke \(index + 1) has invalid point"
                    return
                }
                if px < minX { minX = px }
                if py < minY { minY = py }
                if px > maxX { maxX = px }
                if py > maxY { maxY = py }
            }

            guard let xStr = Self.formatDrawingDouble(minX),
                  let yStr = Self.formatDrawingDouble(minY),
                  let wStr = Self.formatDrawingDouble(maxX - minX),
                  let hStr = Self.formatDrawingDouble(maxY - minY)
            else {
                drawingSaveStatus = "Save error: stroke \(index + 1) coordinates out of bounds"
                return
            }

            var pointsJson: [String] = []
            pointsJson.reserveCapacity(stroke.points.count)
            for pt in stroke.points {
                let dx = Double(pt.x) - minX
                let dy = Double(pt.y) - minY
                guard let dxStr = Self.formatDrawingDouble(dx),
                      let dyStr = Self.formatDrawingDouble(dy)
                else {
                    drawingSaveStatus = "Save error: stroke \(index + 1) coordinates out of bounds"
                    return
                }
                pointsJson.append("{\"x\":\(dxStr),\"y\":\(dyStr),\"pressure\":0.5}")
            }

            emitted += 1
            totalPoints += stroke.points.count
            let colorHex = String(format: "#%06x", locale: Self.posixLocale, stroke.colorHex & 0x00ff_ffff)
            let elem = "{\"id\":\"stroke-\(emitted)\",\"type\":\"freedraw\",\"x\":\(xStr),\"y\":\(yStr),\"width\":\(wStr),\"height\":\(hStr),\"strokeColor\":\"\(colorHex)\",\"backgroundColor\":\"transparent\",\"strokeWidth\":\(widthStr),\"opacity\":100,\"points\":[\(pointsJson.joined(separator: ","))]}"
            elementsJson.append(elem)
        }

        let escPath = BrulionFFIBridge.jsonEscape(path)
        let paramsJson = "{\"path\":\"\(escPath)\",\"doc\":{\"version\":1,\"background\":\"\(background)\",\"elements\":[\(elementsJson.joined(separator: ","))]}}"

        do {
            let resp = try bridge.rpcRaw(method: "drawing.save", paramsJson: paramsJson)
            guard resp.status == .ok,
                  !resp.json.isEmpty,
                  let data = resp.json.data(using: .utf8)
            else {
                drawingSaveStatus = "Save error: \(resp.json)"
                return
            }
            guard let reply = try? JSONDecoder().decode(DrawingSaveReply.self, from: data),
                  reply.ok != false,
                  reply.error == nil,
                  reply.error_code == nil
            else {
                drawingSaveStatus = "Save error: invalid drawing.save reply: \(resp.json)"
                return
            }
            guard reply.element_count == emitted else {
                drawingSaveStatus = "Save error: saved \(reply.element_count) of \(emitted) stroke(s) to \(reply.path)"
                return
            }
            drawingSaveStatus = "Saved \(emitted) stroke(s) (\(totalPoints) pts) to \(reply.path)"
        } catch {
            drawingSaveStatus = "Save error: \(error.localizedDescription)"
        }
    }

    // MARK: - Host Commands (`host_call`) — Fail-Closed Boundary Handling

    @discardableResult
    public func callHost(command: String, paramsJson: String = "{}") -> BrulionBoundaryOutcome {
        guard let bridge else {
            let outcome = BrulionBoundaryOutcome.failed(status: .internalError, rawJson: "{\"error\":\"no_session\"}")
            lastHostBoundaryOutcome = outcome
            statusMessage = "No active session"
            return outcome
        }
        do {
            let resp = try bridge.hostCallRaw(command: command, paramsJson: paramsJson)
            let outcome = BrulionBoundaryOutcome.classify(resp)
            lastHostBoundaryOutcome = outcome
            switch outcome {
            case .succeeded:
                statusMessage = "\(command): OK"
            case .delegateRustFfi:
                statusMessage = "\(command): requires audited Rust FFI (delegate_rust_ffi)"
            case .hostTlsRequired:
                statusMessage = "\(command): remote TLS required (host_tls_required)"
            case .hostRuntimeRequired:
                statusMessage = "\(command): external host runtime required (host_runtime_required)"
            case .failed(let st, _):
                statusMessage = "\(command): failed (status=\(st.rawValue))"
            }
            return outcome
        } catch {
            let outcome = BrulionBoundaryOutcome.failed(status: .internalError, rawJson: error.localizedDescription)
            lastHostBoundaryOutcome = outcome
            statusMessage = "\(command): \(error.localizedDescription)"
            return outcome
        }
    }

    /// Dispatches one JSON-RPC honoring the hybrid TCB boundary: `encryption.*` and `lock.*`
    /// always route through `hybridRouter` (audited Rust FFI when loaded, else fail-closed
    /// `delegate_rust_ffi`), never to Blood.
    public func routeRpcRaw(method: String, paramsJson: String = "{}") throws -> BrulionRpcResponse {
        if let hybridRouter {
            return try hybridRouter.rpcRaw(method: method, paramsJson: paramsJson)
        }
        if BrulionHybridRouter.requiresRustCryptoTcb(method) {
            let escMethod = BrulionFFIBridge.jsonEscape(method.trimmingCharacters(in: .whitespacesAndNewlines))
            return BrulionRpcResponse(
                status: .rpcError,
                json: "{\"ok\":false,\"error_code\":\"delegate_rust_ffi\",\"message\":\"Audited Rust FFI backend is not attached for \(escMethod)\"}"
            )
        }
        guard let bridge else {
            throw BrulionBridgeError.sessionClosed
        }
        return try bridge.rpcRaw(method: method, paramsJson: paramsJson)
    }

    @discardableResult
    public func callRpcOutcome(method: String, paramsJson: String = "{}") -> BrulionBoundaryOutcome {
        do {
            let resp = try routeRpcRaw(method: method, paramsJson: paramsJson)
            let outcome = BrulionBoundaryOutcome.classify(resp)
            lastHostBoundaryOutcome = outcome
            return outcome
        } catch BrulionBridgeError.sessionClosed {
            let outcome = BrulionBoundaryOutcome.failed(status: .internalError, rawJson: "{\"error\":\"no_session\"}")
            lastHostBoundaryOutcome = outcome
            return outcome
        } catch {
            let outcome = BrulionBoundaryOutcome.failed(status: .internalError, rawJson: error.localizedDescription)
            lastHostBoundaryOutcome = outcome
            return outcome
        }
    }

    /// Executes an audited native `HostEffect` via `hybridRouter` (`brulion_session_host_effect`).
    /// Fails closed with `delegate_rust_ffi` when audited Rust FFI is not attached.
    public func hostEffectRaw(effectKind: String, payloadJson: String = "{}") throws -> BrulionRpcResponse {
        if let hybridRouter {
            return try hybridRouter.hostEffectRaw(effectKind: effectKind, payloadJson: payloadJson)
        }
        let trimmed = effectKind.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return BrulionRpcResponse(
                status: .invalidArgument,
                json: "{\"ok\":false,\"error_code\":\"invalid_argument\",\"message\":\"HostEffect kind cannot be empty\"}"
            )
        }
        let escKind = BrulionFFIBridge.jsonEscape(trimmed)
        return BrulionRpcResponse(
            status: .rpcError,
            json: "{\"ok\":false,\"error_code\":\"delegate_rust_ffi\",\"message\":\"Audited Rust FFI backend is not attached for host effect \(escKind)\"}"
        )
    }

    @discardableResult
    public func callHostEffect(effectKind: String, payloadJson: String = "{}") -> BrulionBoundaryOutcome {
        do {
            let resp = try hostEffectRaw(effectKind: effectKind, payloadJson: payloadJson)
            let outcome = BrulionBoundaryOutcome.classify(resp)
            lastHostBoundaryOutcome = outcome
            switch outcome {
            case .succeeded:
                statusMessage = "\(effectKind): OK"
            case .delegateRustFfi:
                statusMessage = "\(effectKind): requires audited Rust FFI (delegate_rust_ffi)"
            case .hostTlsRequired:
                statusMessage = "\(effectKind): remote TLS required (host_tls_required)"
            case .hostRuntimeRequired:
                statusMessage = "\(effectKind): external host runtime required (host_runtime_required)"
            case .failed(let st, _):
                statusMessage = "\(effectKind): failed (status=\(st.rawValue))"
            }
            return outcome
        } catch {
            let outcome = BrulionBoundaryOutcome.failed(status: .internalError, rawJson: error.localizedDescription)
            lastHostBoundaryOutcome = outcome
            statusMessage = "\(effectKind): \(error.localizedDescription)"
            return outcome
        }
    }

    @discardableResult
    public func saveSyncConfig(enabled: Bool, provider: String) -> BrulionBoundaryOutcome {
        let esc = BrulionFFIBridge.jsonEscape(provider)
        return callHost(command: "sync_save_config", paramsJson: "{\"enabled\":\(enabled),\"provider\":\"\(esc)\"}")
    }

    @discardableResult
    public func triggerGitHubSync() -> BrulionBoundaryOutcome {
        callHost(command: "github_sync_now", paramsJson: "{}")
    }

    @discardableResult
    public func triggerWebhookTest() -> BrulionBoundaryOutcome {
        callHost(command: "webhook_test_trigger", paramsJson: "{}")
    }

    @discardableResult
    public func sendAiMessage(prompt: String) -> BrulionBoundaryOutcome {
        let esc = BrulionFFIBridge.jsonEscape(prompt)
        return callHost(command: "ai_send_message", paramsJson: "{\"prompt\":\"\(esc)\"}")
    }

    @discardableResult
    public func runDocumentScanToPdf() -> BrulionBoundaryOutcome {
        callHost(command: "docscan_to_pdf", paramsJson: "{}")
    }

    public func fetchDiagnosticLogs() {
        let outcome = callHost(command: "diag_get_logs", paramsJson: "{}")
        applyLogsJson(outcomeSummaryJson(outcome))
    }

    public func clearDiagnosticLogs() {
        _ = callHost(command: "diag_clear_logs", paramsJson: "{}")
        fetchDiagnosticLogs()
    }

    public func fetchRemindersStatus() {
        let outcome = callHost(command: "reminders_status", paramsJson: "{}")
        applyRemindersStatusJson(outcomeSummaryJson(outcome))
    }

    // MARK: - UI Orchestration (`ui_action` / `ui_state`)

    @discardableResult
    public func holdWindow(windowId: String, reason: String, dirtyPath: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let json = "{\"action\":\"window_hold\",\"window_id\":\"\(BrulionFFIBridge.jsonEscape(windowId))\",\"reason\":\"\(BrulionFFIBridge.jsonEscape(reason))\",\"dirty_path\":\"\(BrulionFFIBridge.jsonEscape(dirtyPath))\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        refreshUiState()
        return reply
    }

    @discardableResult
    public func releaseWindow(windowId: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let json = "{\"action\":\"window_release\",\"window_id\":\"\(BrulionFFIBridge.jsonEscape(windowId))\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        refreshUiState()
        return reply
    }

    public func requestWindowClose(windowId: String, forceDiscard: Bool = false) -> QuitDecision {
        guard let bridge else { return .allowed }
        let json = "{\"action\":\"window_request_close\",\"window_id\":\"\(BrulionFFIBridge.jsonEscape(windowId))\",\"force_discard\":\(forceDiscard)}"
        guard let reply = try? bridge.uiActionRaw(actionJson: json) else {
            return .failed(reason: "ui_action failed")
        }
        let decision = QuitDecision.parse(replyJson: reply.json)
        refreshUiState()
        return decision
    }

    public func requestAppQuit(forceDiscard: Bool = false) -> QuitDecision {
        guard let bridge else { return .allowed }
        let json = "{\"action\":\"request_quit\",\"force_discard\":\(forceDiscard)}"
        guard let reply = try? bridge.uiActionRaw(actionJson: json) else {
            return .failed(reason: "ui_action failed")
        }
        let decision = QuitDecision.parse(replyJson: reply.json)
        if case .needsConfirmation(let paths) = decision {
            pendingQuitDirtyPaths = paths
            showQuitConfirmation = true
        } else {
            pendingQuitDirtyPaths = []
            showQuitConfirmation = false
        }
        refreshUiState()
        return decision
    }

    @discardableResult
    public func agentStartOrQueue(threadId: String? = nil, prompt: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(prompt)
        let json = "{\"action\":\"agent_stream_start\",\"thread_id\":\"\(tid)\",\"prompt\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        applyAgentStreamJson(reply)
        return reply
    }

    @discardableResult
    public func agentAppendDelta(threadId: String? = nil, delta: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(delta)
        let json = "{\"action\":\"agent_stream_delta\",\"thread_id\":\"\(tid)\",\"delta\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        applyAgentStreamJson(reply)
        return reply
    }

    @discardableResult
    public func agentEnqueue(threadId: String? = nil, prompt: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(prompt)
        let json = "{\"action\":\"agent_stream_queue\",\"thread_id\":\"\(tid)\",\"prompt\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        applyAgentStreamJson(reply)
        return reply
    }

    @discardableResult
    public func agentCancelTurn(threadId: String? = nil) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let json = "{\"action\":\"agent_stream_cancel\",\"thread_id\":\"\(tid)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        applyAgentStreamJson(reply)
        return reply
    }

    @discardableResult
    public func agentFinishTurn(threadId: String? = nil, error: String = "") -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(error)
        let json = "{\"action\":\"agent_stream_finish\",\"thread_id\":\"\(tid)\",\"error\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        applyAgentStreamJson(reply)
        return reply
    }

    @discardableResult
    public func reconcileReminders(itemsJson: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let esc = BrulionFFIBridge.jsonEscape(itemsJson)
        let json = "{\"action\":\"reminders_reconcile\",\"items_json\":\"\(esc)\"}"
        return (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
    }

    @discardableResult
    public func nextDueReminder(nowEpochSec: UInt64) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let json = "{\"action\":\"reminders_next_due\",\"now_epoch_sec\":\(nowEpochSec)}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        nextDueReminderJson = reply
        return reply
    }

    public func lockApp() {
        guard let bridge else { return }
        if isRustCryptoAttached {
            _ = callRpcOutcome(method: "lock.lock", paramsJson: "{}")
        }
        _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"lock_app\"}")
        refreshUiState()
        statusMessage = a11y(.announceAppLocked)
        announceVoiceOver(a11y(.announceAppLocked), highPriority: true)
    }

    public func unlockApp() {
        guard let bridge else { return }
        _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"unlock_app\"}")
        refreshUiState()
        statusMessage = a11y(.announceAppUnlocked)
        announceVoiceOver(a11y(.announceAppUnlocked), highPriority: true)
    }

    /// Configures App Lock PIN through audited Rust FFI (`lock.configure`), failing closed
    /// with `delegate_rust_ffi` when Rust FFI is unattached and NEVER announcing the PIN.
    @discardableResult
    public func configureAppLock(pin: String) -> BrulionBoundaryOutcome {
        let escPin = BrulionFFIBridge.jsonEscape(pin)
        let outcome = callRpcOutcome(
            method: "lock.configure",
            paramsJson: "{\"enabled\":true,\"method\":\"pin\",\"pin\":\"\(escPin)\",\"idleMinutes\":0}"
        )
        if outcome.isSuccess {
            statusMessage = a11y(.bannerCryptoVerified)
            announceVoiceOver(a11y(.bannerCryptoVerified), highPriority: true, secretCandidates: [pin])
        } else {
            statusMessage = a11y(.bannerBoundaryDelegateRust)
            announceVoiceOver(a11y(.bannerBoundaryDelegateRust), highPriority: true, secretCandidates: [pin])
        }
        return outcome
    }

    /// Unlocks App Lock with a PIN through audited Rust FFI (`lock.unlock`), NEVER announcing
    /// or logging the PIN text to VoiceOver or status bars.
    @discardableResult
    public func unlockAppWithPin(_ pin: String) -> BrulionBoundaryOutcome {
        let escPin = BrulionFFIBridge.jsonEscape(pin)
        let outcome = callRpcOutcome(
            method: "lock.unlock",
            paramsJson: "{\"pin\":\"\(escPin)\"}"
        )
        if case .succeeded(let json) = outcome, json.contains("\"unlocked\":true") {
            if let bridge {
                _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"unlock_app\"}")
                refreshUiState()
            } else {
                appLocked = false
            }
            statusMessage = a11y(.announceAppUnlocked)
            announceVoiceOver(a11y(.announceAppUnlocked), highPriority: true, secretCandidates: [pin])
        } else {
            let msg = outcome.summaryLabel == "delegate_rust_ffi"
                ? a11y(.bannerBoundaryDelegateRust)
                : a11y(.bannerCryptoLocked)
            statusMessage = msg
            announceVoiceOver(msg, highPriority: true, secretCandidates: [pin])
        }
        return outcome
    }

    /// Encrypts the active note via audited Rust FFI (`encryption.encryptNote`), failing closed
    /// without Rust FFI and NEVER leaking the passphrase to VoiceOver announcements.
    @discardableResult
    public func encryptActiveNote(password: String) -> BrulionBoundaryOutcome {
        let escId = BrulionFFIBridge.jsonEscape(activePageId)
        let escPw = BrulionFFIBridge.jsonEscape(password)
        let outcome = callRpcOutcome(
            method: "encryption.encryptNote",
            paramsJson: "{\"pageId\":\"\(escId)\",\"password\":\"\(escPw)\"}"
        )
        if outcome.isSuccess {
            statusMessage = a11y(.bannerCryptoVerified)
            announceVoiceOver(a11y(.bannerCryptoVerified), highPriority: true, secretCandidates: [password])
        } else {
            statusMessage = a11y(.bannerBoundaryDelegateRust)
            announceVoiceOver(a11y(.bannerBoundaryDelegateRust), highPriority: true, secretCandidates: [password])
        }
        return outcome
    }

    public func setFocusMode(_ enabled: Bool) {
        focusMode = enabled
        guard let bridge else { return }
        _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"set_focus_mode\",\"enabled\":\(enabled)}")
        refreshUiState()
    }

    public func toggleFocusMode() {
        setFocusMode(!focusMode)
    }

    public func toggleSidebar() {
        showSidebar.toggle()
        guard let bridge else { return }
        _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"toggle_sidebar\"}")
        refreshUiState()
    }

    public func toggleInspector() {
        showInspector.toggle()
        guard let bridge else { return }
        _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"toggle_inspector\"}")
        refreshUiState()
    }

    public func setTheme(isDark: Bool) {
        isDarkMode = isDark
        if let bridge {
            let mode = isDark ? "dark" : "light"
            let surface = isDark ? "nocny2" : "papier2"
            _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"set_theme\",\"mode\":\"\(mode)\",\"surface\":\"\(surface)\"}")
            refreshUiState()
        }
        let msg = isDark ? a11y(.announceThemeDark) : a11y(.announceThemeLight)
        statusMessage = msg
        announceVoiceOver(msg)
    }

    public func setLocale(_ newLocale: BrulionLocale) {
        locale = newLocale
        if let bridge {
            _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"set_locale\",\"locale\":\"\(newLocale.rawValue)\"}")
            refreshUiState()
        }
        refreshTranslations()
        statusMessage = "Language: \(newLocale.nativeLabel)"
        announceVoiceOver(a11y(.announceLocaleChanged))
    }

    public func translate(key: String, count: UInt64? = nil) -> String {
        guard isBridgeConnected else {
            return key
        }
        do {
            return try BrulionFFIBridge.i18nTranslate(locale: locale.rawValue, key: key, count: count)
        } catch {
            statusMessage = "i18n error (\(key)): \(error.localizedDescription)"
            return key
        }
    }

    public func refreshTranslations() {
        guard isBridgeConnected else { return }
        var map: [DestinationKind: String] = [:]
        for dest in DestinationKind.allCases {
            map[dest] = translate(key: dest.i18nKey)
        }
        localizedNavTitles = map
        let one = translate(key: "count.tasks", count: 1)
        let few = translate(key: "count.tasks", count: 23)
        let many = translate(key: "count.tasks", count: 5)
        polishPluralSample = "\(one) · \(few) · \(many)"
    }

    public func verifyCryptoTcb() {
        cryptoTcbVerified = bridge?.verifyRustCryptoTcb() ?? false
        rustCryptoBackendLoaded = hybridRouter?.isRustFfiLoaded ?? false
        if cryptoTcbVerified && rustCryptoBackendLoaded {
            statusMessage = "Rust Crypto TCB verified (audited Rust FFI attached)"
        } else if cryptoTcbVerified {
            statusMessage = "Rust Crypto TCB verified (delegate_rust_ffi)"
        } else {
            statusMessage = "Crypto TCB unverified — encrypted operations stay locked"
        }
    }

    public func refreshUiState() {
        guard let bridge, let raw = try? bridge.uiState() else { return }
        applyUiStateJson(raw)
    }

    public func refreshMetadata() {
        guard let bridge else { return }
        if let tree = try? bridge.rpc(method: "tree.list", paramsJson: "{}") {
            applyTreeJson(tree)
        }
        if let tasksReply = try? bridge.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}") {
            applyTasksJson(tasksReply)
        }
        if let events = try? bridge.pollEvents(), events != "[]" {
            applyHostEventsJson(events)
        }
        if let rev = try? bridge.persistenceRev() {
            persistenceRev = rev
        }
    }

    // MARK: - Typed Payload Decoders (Resilient to Empty & Malformed JSON)

    public func applyTreeJson(_ raw: String) {
        treeJson = raw
        vaultTree = VaultTreeSnapshot.decode(from: raw)
    }

    public func applyAllPagesJson(_ raw: String) {
        allPagesJson = raw
        switch PageMetaItem.decodeList(from: raw) {
        case .empty:
            allPages = []
            allPagesError = nil
        case .loaded(let items):
            allPages = items
            allPagesError = nil
        case .malformed(let msg):
            allPages = []
            allPagesError = msg
        }
    }

    public func applySearchResultsJson(_ raw: String) {
        searchResultsJson = raw
        switch SearchHitItem.decodeList(from: raw) {
        case .empty:
            searchHits = []
            searchError = nil
        case .loaded(let items):
            searchHits = items
            searchError = nil
        case .malformed(let msg):
            searchHits = []
            searchError = msg
        }
    }

    public func applyTagsJson(_ raw: String) {
        tagsJson = raw
        switch TagSummaryItem.decodeList(from: raw) {
        case .empty:
            tags = []
            tagsError = nil
        case .loaded(let items):
            tags = items
            tagsError = nil
        case .malformed(let msg):
            tags = []
            tagsError = msg
        }
    }

    public func applyCalendarJson(_ raw: String) {
        calendarJson = raw
        switch CalendarEntryItem.decodeList(from: raw) {
        case .empty:
            calendarItems = []
            calendarError = nil
        case .loaded(let items):
            calendarItems = items
            calendarError = nil
        case .malformed(let msg):
            calendarItems = []
            calendarError = msg
        }
    }

    public func applyTasksJson(_ raw: String) {
        tasksJson = raw
        switch TaskItem.decodeList(from: raw) {
        case .empty:
            tasks = []
            tasksError = nil
        case .loaded(let items):
            tasks = items
            tasksError = nil
        case .malformed(let msg):
            tasks = []
            tasksError = msg
        }
    }

    public func applyFlashcardsJson(_ raw: String) {
        flashcardsJson = raw
        switch FlashcardItem.decodeList(from: raw) {
        case .empty:
            dueFlashcards = []
            flashcardsError = nil
        case .loaded(let items):
            dueFlashcards = items
            flashcardsError = nil
        case .malformed(let msg):
            dueFlashcards = []
            flashcardsError = msg
        }
    }

    public func applyHabitsJson(_ raw: String) {
        habitsJson = raw
        switch HabitSummaryItem.decodeList(from: raw) {
        case .empty:
            habits = []
            habitsError = nil
        case .loaded(let items):
            habits = items
            habitsError = nil
        case .malformed(let msg):
            habits = []
            habitsError = msg
        }
    }

    public func applyGymJson(_ raw: String) {
        gymJson = raw
        switch GymSummaryData.decode(from: raw) {
        case .empty:
            gymSummary = .empty
            gymError = nil
        case .loaded(let data):
            gymSummary = data
            gymError = nil
        case .malformed(let msg):
            gymSummary = .empty
            gymError = msg
        }
    }

    public func applyCanvasListJson(_ raw: String) {
        canvasJson = raw
        switch CanvasFileItem.decodeList(from: raw) {
        case .empty:
            canvasFiles = []
            canvasError = nil
        case .loaded(let items):
            canvasFiles = items
            canvasError = nil
        case .malformed(let msg):
            canvasFiles = []
            canvasError = msg
        }
    }

    public func applyCanvasDocumentJson(path: String, rawJson: String) {
        switch CanvasDocumentData.decode(path: path, from: rawJson) {
        case .empty:
            activeCanvasDocument = nil
            activeCanvasError = nil
        case .loaded(let doc):
            activeCanvasDocument = doc
            activeCanvasError = nil
        case .malformed(let msg):
            activeCanvasDocument = nil
            activeCanvasError = msg
        }
    }

    public func applyBasesListJson(_ raw: String) {
        basesJson = raw
        switch BaseFileItem.decodeList(from: raw) {
        case .empty:
            baseFiles = []
            basesError = nil
        case .loaded(let items):
            baseFiles = items
            basesError = nil
        case .malformed(let msg):
            baseFiles = []
            basesError = msg
        }
    }

    public func applyBaseEvaluationJson(path: String, rawJson: String) {
        switch BaseEvaluationData.decode(path: path, from: rawJson) {
        case .empty:
            activeBaseResult = nil
            activeBaseError = nil
        case .loaded(let eval):
            activeBaseResult = eval
            activeBaseError = nil
        case .malformed(let msg):
            activeBaseResult = nil
            activeBaseError = msg
        }
    }

    public func applyGraphJson(_ raw: String) {
        graphJson = raw
        switch GraphDataModel.decode(from: raw) {
        case .empty:
            graphData = .empty
            graphError = nil
        case .loaded(let model):
            graphData = model
            graphError = nil
        case .malformed(let msg):
            graphData = .empty
            graphError = msg
        }
    }

    public func applyAttachmentsJson(_ raw: String) {
        attachmentsJson = raw
        switch AttachmentItem.decodeList(from: raw) {
        case .empty:
            attachments = []
            attachmentsError = nil
        case .loaded(let items):
            attachments = items
            attachmentsError = nil
        case .malformed(let msg):
            attachments = []
            attachmentsError = msg
        }
    }

    public func applyAgentsListJson(_ raw: String) {
        agentsJson = raw
        switch AgentThreadItem.decodeList(from: raw) {
        case .empty:
            agentThreads = []
            agentsError = nil
        case .loaded(let items):
            agentThreads = items
            agentsError = nil
        case .malformed(let msg):
            agentThreads = []
            agentsError = msg
        }
    }

    public func applyAgentStreamJson(_ raw: String) {
        agentStreamJson = raw
        switch AgentStreamStateModel.decode(from: raw) {
        case .empty:
            agentStreamState = .idle
            agentStreamError = nil
        case .loaded(let state):
            agentStreamState = state
            agentStreamError = nil
        case .malformed(let msg):
            agentStreamState = .idle
            agentStreamError = msg
        }
    }

    public func applyProjectsJson(_ raw: String) {
        projectsJson = raw
        switch ProjectItem.decodeList(from: raw) {
        case .empty:
            projects = []
            projectsError = nil
        case .loaded(let items):
            projects = items
            projectsError = nil
        case .malformed(let msg):
            projects = []
            projectsError = msg
        }
    }

    public func applyExtensionsJson(_ raw: String) {
        extensionsJson = raw
        switch ExtensionItem.decodeList(from: raw) {
        case .empty:
            extensions = []
            extensionsError = nil
        case .loaded(let items):
            extensions = items
            extensionsError = nil
        case .malformed(let msg):
            extensions = []
            extensionsError = msg
        }
    }

    public func applyExtensionViewJson(_ raw: String) {
        extensionViewJson = raw
        switch ExtensionRenderData.decode(from: raw) {
        case .empty:
            extensionRenderData = nil
            extensionRenderError = nil
        case .loaded(let data):
            extensionRenderData = data
            extensionRenderError = nil
        case .malformed(let msg):
            extensionRenderData = nil
            extensionRenderError = msg
        }
    }

    public func applyPdfStatusJson(_ raw: String) {
        pdfStatusJson = raw
        switch PdfStatusSummary.decode(from: raw) {
        case .empty:
            pdfStatus = .empty
            pdfError = nil
        case .loaded(let status):
            pdfStatus = status
            pdfError = nil
        case .malformed(let msg):
            pdfStatus = .empty
            pdfError = msg
        }
    }

    public func applyWebViewerStatusJson(url: String, rawJson: String) {
        webViewerStatusJson = rawJson
        switch WebViewerStatusSummary.decode(url: url, from: rawJson) {
        case .empty:
            webViewerStatus = .empty
            webViewerError = nil
        case .loaded(let status):
            webViewerStatus = status
            webViewerError = nil
        case .malformed(let msg):
            webViewerStatus = .empty
            webViewerError = msg
        }
    }

    public func applyBackupsJson(_ raw: String) {
        backupsJson = raw
        switch BackupEntryItem.decodeList(from: raw) {
        case .empty:
            backups = []
            backupsError = nil
        case .loaded(let items):
            backups = items
            backupsError = nil
        case .malformed(let msg):
            backups = []
            backupsError = msg
        }
    }

    public func applyLogsJson(_ raw: String) {
        logsJson = raw
        switch DiagnosticLogItem.decodeList(from: raw) {
        case .empty:
            diagnosticLogs = []
            logsError = nil
        case .loaded(let items):
            diagnosticLogs = items
            logsError = nil
        case .malformed(let msg):
            diagnosticLogs = []
            logsError = msg
        }
    }

    public func applyVimOutputJson(_ raw: String) {
        vimOutputJson = raw
        switch VimStatusSummary.decode(from: raw) {
        case .empty, .malformed:
            vimStatus = .idle
        case .loaded(let summary):
            vimStatus = summary
        }
    }

    public func applyRemindersStatusJson(_ raw: String) {
        remindersStatusJson = raw
        switch RemindersStatusSummary.decode(from: raw) {
        case .empty, .malformed:
            remindersStatus = .empty
        case .loaded(let summary):
            remindersStatus = summary
        }
    }

    public func applyIoFormatsJson(_ raw: String) {
        ioFormatsJson = raw
        switch IoFormatItem.decodeList(from: raw) {
        case .empty:
            ioFormats = []
            ioFormatsError = nil
        case .loaded(let items):
            ioFormats = items
            ioFormatsError = nil
        case .malformed(let msg):
            ioFormats = []
            ioFormatsError = msg
        }
    }

    public func applyUiStateJson(_ raw: String) {
        uiStateJson = raw
        switch UiStateSummary.decode(from: raw) {
        case .loaded(let summary):
            uiStateSummary = summary
            appLocked = summary.appLocked
            windowHoldCount = summary.windowHoldCount
            focusMode = summary.focusMode
        case .empty, .malformed:
            uiStateSummary = .empty
        }
    }

    public func applyHostEventsJson(_ raw: String) {
        latestEventsJson = raw
        switch HostEventItem.decodeList(from: raw) {
        case .loaded(let items):
            hostEvents = items
        case .empty, .malformed:
            hostEvents = []
        }
    }

    // MARK: - Helpers

    private static func extractPageDetail(from json: String) -> (path: String?, content: String)? {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let content = obj["content"] as? String
        else {
            return nil
        }
        let path = (obj["path"] as? String) ?? (obj["id"] as? String)
        return (path: path, content: content)
    }

    private func outcomeSummaryJson(_ outcome: BrulionBoundaryOutcome) -> String {
        switch outcome {
        case .succeeded(let json):
            return json
        case .delegateRustFfi(let raw),
             .hostTlsRequired(let raw),
             .hostRuntimeRequired(let raw),
             .failed(_, let raw):
            return raw
        }
    }

    private func encodePageCreate(path: String, content: String) -> String {
        "{\"path\":\"\(BrulionFFIBridge.jsonEscape(path))\",\"content\":\"\(BrulionFFIBridge.jsonEscape(content))\"}"
    }

    private func encodePageWrite(pageId: String, content: String) -> String {
        "{\"pageId\":\"\(BrulionFFIBridge.jsonEscape(pageId))\",\"content\":\"\(BrulionFFIBridge.jsonEscape(content))\"}"
    }
}

#if os(macOS)
/// macOS Dock/Quit coordinator wired to Blood's `request_quit` negotiation.
/// Returns `.terminateLater` and presents the confirmation sheet when unsaved drafts
/// or active window holds exist, then answers AppKit via `replyToPendingTerminate(_:)`.
public final class WindowQuitCoordinator: NSObject, NSApplicationDelegate {
    @MainActor
    public weak var viewModel: BrulionViewModel?
    @MainActor
    private var isTerminateDeferred: Bool = false

    public func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        MainActor.assumeIsolated {
            guard let viewModel else { return .terminateNow }
            let decision = viewModel.requestAppQuit(forceDiscard: false)
            switch decision {
            case .allowed:
                isTerminateDeferred = false
                return .terminateNow
            case .needsConfirmation, .failed:
                isTerminateDeferred = true
                return .terminateLater
            }
        }
    }

    @MainActor
    public func replyToPendingTerminate(_ shouldTerminate: Bool) {
        if isTerminateDeferred {
            isTerminateDeferred = false
            NSApplication.shared.reply(toApplicationShouldTerminate: shouldTerminate)
        } else if shouldTerminate {
            NSApplication.shared.terminate(nil)
        }
    }

    public func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }
}
#endif
