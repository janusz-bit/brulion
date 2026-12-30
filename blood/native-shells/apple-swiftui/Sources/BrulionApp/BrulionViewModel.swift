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
    @Published public var pdfZoomPercent: Int = 100
    @Published public var pdfPageCount: Int = 0
    @Published public private(set) var pdfRenderedPage: PdfRenderedPage?
    @Published public private(set) var pdfRenderError: String?
    @Published public var webViewerUrl: String = "https://example.com"
    @Published public var logsSearchQuery: String = ""
    @Published public var logsLevelFilter: String = "all"

    // MARK: - Wave 1 Interactive Block Outliner State
    @Published public var isOutlinerMode: Bool = false
    @Published public var collapsedBlockIds: Set<String> = []
    @Published public var activeBlockIndex: Int = 0
    @Published public var editingBlockIndex: Int?
    @Published public var blockEditDraft: String = ""
    @Published public private(set) var outlinerStatusError: String?

    // MARK: - Wave 1 Editable Bases State
    @Published public var baseFilterQuery: String = ""
    @Published public var baseSortColumnId: String?
    @Published public var baseSortDirection: BaseSortDirection = .none
    @Published public private(set) var baseEditableRows: [BaseEditableRow] = []
    @Published public var baseNewRowPath: String = ""
    @Published public var baseSourceYaml: String = ""
    @Published public var baseExpectedHash: String?
    @Published public private(set) var basePendingAddedPaths: [String] = []
    @Published public private(set) var basePendingDeletedPaths: Set<String> = []
    @Published public private(set) var basePendingCellEdits: [String: [String: BaseCellEdit]] = [:]
    @Published public private(set) var isBaseDirty: Bool = false
    @Published public private(set) var baseSaveError: String?

    // MARK: - Wave 2 Interactive Canvas & Graph State
    @Published public var canvasViewport: BrulionViewportState = BrulionViewportState()
    @Published public var selectedCanvasNodeId: String?
    @Published public private(set) var isCanvasDirty: Bool = false
    @Published public private(set) var canvasStatusMessage: String = ""
    @Published public private(set) var canvasSaveError: String?
    @Published public var canvasNewNodeKind: String = "text"
    @Published public var canvasNewNodeLabel: String = ""
    @Published public var canvasEdgeFromId: String = ""
    @Published public var canvasEdgeToId: String = ""
    @Published public var canvasEdgeLabel: String = ""
    @Published public var graphViewport: BrulionViewportState = BrulionViewportState()
    @Published public private(set) var graphLayoutNodes: [BrulionGraphLayoutNode] = []

    // MARK: - Wave 2 Declarative Extension ViewTree State
    @Published public private(set) var extensionViewTreeRoot: BrulionViewTreeNode?
    @Published public private(set) var extensionViewFlatNodes: [BrulionViewTreeNode] = []
    @Published public private(set) var extensionViewTitle: String = ""
    @Published public var extensionViewInputs: [String: String] = [:]
    @Published public var extensionViewToggles: [String: Bool] = [:]
    @Published public private(set) var extensionViewStatusMessage: String = ""
    @Published public private(set) var extensionViewErrorMessage: String?

    // MARK: - Wave 2 Code Mode Git-Diff & Host-Wired PTY State
    @Published public private(set) var codeDiffFiles: [BrulionDiffFile] = []
    @Published public var selectedCodeDiffFilePath: String?
    @Published public private(set) var codeDiffStatusMessage: String = ""
    @Published public private(set) var codeDiffErrorMessage: String?
    @Published public private(set) var ptySessionId: String = ""
    @Published public private(set) var ptyState: BrulionPtySessionState = .closed
    @Published public private(set) var ptyCols: Int = 80
    @Published public private(set) var ptyRows: Int = 24
    @Published public var ptyInputText: String = ""
    @Published public private(set) var ptyOutputLines: [BrulionPtyLine] = []
    @Published public private(set) var ptyStatusMessage: String = ""
    @Published public private(set) var ptyErrorMessage: String?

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
    @Published public var drawingDocument: BrulionDrawingDocument = BrulionDrawingDocument()
    @Published public var drawingFilePath: String = "Drawings/Sketch.drawing.json"
    @Published public var drawingTextInput: String = ""
    @Published public var drawingExcalidrawBuffer: String = ""
    @Published public private(set) var drawingErrorMessage: String?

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
    private let hostEffectHandler: ((String, String) -> BrulionRpcResponse)?
    public var saveCanvasOverride: ((String, String) -> BrulionRpcResponse)?
    public var extensionCommandOverride: ((String, String, String) -> BrulionRpcResponse)?
    private var canvasLoadedHash: String?
    private var canvasNextNodeSeq: Int = 1
    private var canvasNextEdgeSeq: Int = 1
    private var ptyNextSeq: UInt64 = 1
    private static let maxPtyOutputLines: Int = 500

    public var selectedCanvasNode: CanvasNodeItem? {
        guard let selectedCanvasNodeId, let doc = activeCanvasDocument else { return nil }
        return doc.nodes.first { $0.id == selectedCanvasNodeId }
    }

    public var selectedCodeDiffFile: BrulionDiffFile? {
        if let path = selectedCodeDiffFilePath,
           let match = codeDiffFiles.first(where: { $0.displayPath == path })
        {
            return match
        }
        return codeDiffFiles.first
    }

    public var ptyIsOpen: Bool {
        ptyState == .open && !ptySessionId.isEmpty
    }

    public var ptyHasError: Bool {
        ptyErrorMessage != nil
    }

    public var palette: BrulionPalette {
        isDarkMode ? .nocny2 : .papier2
    }

    public var isBridgeConnected: Bool {
        bridge?.isOpen ?? false
    }

    public var isRustCryptoAttached: Bool {
        hybridRouter?.isRustFfiLoaded ?? false
    }

    public var pdfDpi: Int {
        let clampedZoom = min(max(pdfZoomPercent, 50), 300)
        return min(max(Int((Double(clampedZoom) * 1.5).rounded()), 36), 300)
    }

    public init(
        bridge: BrulionFFIBridge? = nil,
        hybridRouter: BrulionHybridRouter? = nil,
        autoBootstrap: Bool = true,
        hostEffectHandler: ((String, String) -> BrulionRpcResponse)? = nil
    ) {
        self.bridge = bridge
        self.hybridRouter = hybridRouter
        self.hostEffectHandler = hostEffectHandler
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
        resetOutlinerSelection()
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
            resetOutlinerSelection()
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
            resetOutlinerSelection()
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

    public func selectCanvas(path: String, forceDiscard: Bool = false) {
        guard !appLocked else {
            canvasSaveError = a11y(.canvasLockedRedacted)
            return
        }
        if isCanvasDirty && !forceDiscard {
            if selectedCanvasPath != path {
                let msg = a11y(.canvasErrorDirtySwitch)
                canvasSaveError = msg
                statusMessage = msg
                announceVoiceOver(msg, highPriority: true)
            }
            return
        }
        selectedCanvasPath = path
        canvasSaveError = nil
        guard let bridge else { return }
        let escPath = BrulionFFIBridge.jsonEscape(path)
        do {
            let reply = try bridge.rpc(method: "canvas.read", paramsJson: "{\"path\":\"\(escPath)\"}")
            applyCanvasDocumentJson(path: path, rawJson: reply)
        } catch {
            activeCanvasDocument = nil
            activeCanvasError = error.localizedDescription
            canvasLoadedHash = nil
            isCanvasDirty = false
        }
    }

    // MARK: - Wave 2 Interactive Canvas & Graph

    public func canvasPanBy(dx: Double, dy: Double) {
        guard !appLocked else { return }
        canvasViewport.panBy(dx: dx, dy: dy)
    }

    public func canvasZoomBy(_ delta: Double) {
        guard !appLocked else { return }
        canvasViewport.zoomBy(delta)
    }

    public func canvasSetZoom(_ zoom: Double) {
        guard !appLocked else { return }
        canvasViewport.setZoom(zoom)
    }

    public func canvasResetViewport() {
        guard !appLocked else { return }
        canvasViewport.reset()
    }

    public func selectCanvasNode(_ nodeId: String?) {
        guard !appLocked else { return }
        guard let nodeId, !nodeId.isEmpty, let doc = activeCanvasDocument,
              doc.nodes.contains(where: { $0.id == nodeId })
        else {
            selectedCanvasNodeId = nil
            return
        }
        selectedCanvasNodeId = nodeId
    }

    @discardableResult
    public func hitTestAndSelectCanvasNode(screenPoint: CGPoint) -> CanvasNodeItem? {
        guard !appLocked else { return nil }
        let hit = BrulionCanvasHelpers.hitTestNode(
            doc: activeCanvasDocument,
            viewport: canvasViewport,
            screenPoint: screenPoint
        )
        selectedCanvasNodeId = hit?.id
        return hit
    }

    @discardableResult
    public func addCanvasNode(
        kind: String,
        labelOrFile: String,
        x: Double,
        y: Double,
        width: Double = 200.0,
        height: Double = 96.0
    ) -> Bool {
        guard !appLocked else {
            canvasSaveError = a11y(.canvasLockedRedacted)
            return false
        }
        guard let doc = activeCanvasDocument else {
            canvasSaveError = a11y(.canvasErrorSaveFailed)
            return false
        }
        guard x.isFinite, y.isFinite, width.isFinite, height.isFinite, width > 0.0, height > 0.0 else {
            canvasSaveError = "Canvas node geometry must be finite and positive."
            return false
        }

        let normKind = BrulionCanvasHelpers.normalizeNodeKind(kind)
        let trimmed = labelOrFile.trimmingCharacters(in: .whitespacesAndNewlines)
        var textField = ""
        var fileField = ""
        var urlField = ""
        var labelField = ""

        switch normKind {
        case "file":
            guard let safePath = BrulionVaultPathValidator.normalizeRelativePath(trimmed) else {
                let msg = BrulionWave2Errors.formatUnsafeLinkError(target: trimmed, locale: locale)
                canvasSaveError = msg
                statusMessage = msg
                return false
            }
            fileField = safePath
        case "link":
            guard BrulionCanvasHelpers.isSafeCanvasUrl(trimmed) else {
                let msg = BrulionWave2Errors.formatUnsafeLinkError(target: trimmed, locale: locale)
                canvasSaveError = msg
                statusMessage = msg
                return false
            }
            urlField = trimmed
        case "group":
            labelField = trimmed
        default:
            textField = trimmed
        }

        var newId = ""
        repeat {
            newId = "n\(canvasNextNodeSeq)"
            canvasNextNodeSeq += 1
        } while doc.nodes.contains(where: { $0.id == newId })

        let newNode = CanvasNodeItem(
            id: newId,
            kind: normKind,
            x: x,
            y: y,
            width: width,
            height: height,
            color: "",
            text: textField,
            file: fileField,
            url: urlField,
            label: labelField
        )
        var updatedNodes = doc.nodes
        updatedNodes.append(newNode)
        activeCanvasDocument = CanvasDocumentData(path: doc.path, nodes: updatedNodes, edges: doc.edges)
        selectedCanvasNodeId = newId
        isCanvasDirty = true
        canvasSaveError = nil
        canvasStatusMessage = "Added node \(newId)"
        return true
    }

    @discardableResult
    public func updateCanvasNode(id: String, textOrLabel: String) -> Bool {
        guard !appLocked, let doc = activeCanvasDocument,
              let idx = doc.nodes.firstIndex(where: { $0.id == id })
        else {
            return false
        }
        let existing = doc.nodes[idx]
        let normKind = BrulionCanvasHelpers.normalizeNodeKind(existing.kind)
        let trimmed = textOrLabel.trimmingCharacters(in: .whitespacesAndNewlines)

        var textField = existing.text
        var fileField = existing.file
        var urlField = existing.url
        var labelField = existing.label

        switch normKind {
        case "file":
            guard let safePath = BrulionVaultPathValidator.normalizeRelativePath(trimmed) else {
                canvasSaveError = BrulionWave2Errors.formatUnsafeLinkError(target: trimmed, locale: locale)
                return false
            }
            fileField = safePath
        case "link":
            guard BrulionCanvasHelpers.isSafeCanvasUrl(trimmed) else {
                canvasSaveError = BrulionWave2Errors.formatUnsafeLinkError(target: trimmed, locale: locale)
                return false
            }
            urlField = trimmed
        case "group":
            labelField = trimmed
        default:
            textField = trimmed
        }

        var updatedNodes = doc.nodes
        updatedNodes[idx] = CanvasNodeItem(
            id: existing.id,
            kind: existing.kind,
            x: existing.x,
            y: existing.y,
            width: existing.width,
            height: existing.height,
            color: existing.color,
            text: textField,
            file: fileField,
            url: urlField,
            label: labelField
        )
        activeCanvasDocument = CanvasDocumentData(path: doc.path, nodes: updatedNodes, edges: doc.edges)
        isCanvasDirty = true
        canvasSaveError = nil
        return true
    }

    @discardableResult
    public func moveCanvasNode(id: String, x: Double, y: Double) -> Bool {
        guard !appLocked, let doc = activeCanvasDocument,
              x.isFinite, y.isFinite,
              let idx = doc.nodes.firstIndex(where: { $0.id == id })
        else {
            return false
        }
        let cur = doc.nodes[idx]
        var updatedNodes = doc.nodes
        updatedNodes[idx] = CanvasNodeItem(
            id: cur.id,
            kind: cur.kind,
            x: x,
            y: y,
            width: cur.width,
            height: cur.height,
            color: cur.color,
            text: cur.text,
            file: cur.file,
            url: cur.url,
            label: cur.label
        )
        activeCanvasDocument = CanvasDocumentData(path: doc.path, nodes: updatedNodes, edges: doc.edges)
        isCanvasDirty = true
        canvasSaveError = nil
        return true
    }

    @discardableResult
    public func nudgeSelectedCanvasNode(dx: Double, dy: Double) -> Bool {
        guard let node = selectedCanvasNode else { return false }
        return moveCanvasNode(id: node.id, x: node.x + dx, y: node.y + dy)
    }

    @discardableResult
    public func deleteCanvasNode(id: String) -> Bool {
        guard !appLocked, let doc = activeCanvasDocument, !id.isEmpty else { return false }
        let updatedNodes = doc.nodes.filter { $0.id != id }
        guard updatedNodes.count != doc.nodes.count else { return false }
        // Remove incident edges to preserve JSON Canvas 1.0 referential integrity.
        let updatedEdges = doc.edges.filter { $0.fromNode != id && $0.toNode != id }
        activeCanvasDocument = CanvasDocumentData(path: doc.path, nodes: updatedNodes, edges: updatedEdges)
        if selectedCanvasNodeId == id {
            selectedCanvasNodeId = nil
        }
        isCanvasDirty = true
        canvasSaveError = nil
        return true
    }

    @discardableResult
    public func addCanvasEdge(fromNode: String, toNode: String, label: String = "") -> Bool {
        guard !appLocked, let doc = activeCanvasDocument else { return false }
        let src = fromNode.trimmingCharacters(in: .whitespacesAndNewlines)
        let dst = toNode.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !src.isEmpty, !dst.isEmpty, src != dst else {
            canvasSaveError = "Edge requires two distinct existing nodes."
            return false
        }
        guard doc.nodes.contains(where: { $0.id == src }),
              doc.nodes.contains(where: { $0.id == dst })
        else {
            canvasSaveError = "Edge endpoints must reference existing canvas nodes."
            return false
        }
        let cleanLabel = label.trimmingCharacters(in: .whitespacesAndNewlines)
        if doc.edges.contains(where: { $0.fromNode == src && $0.toNode == dst && $0.label == cleanLabel }) {
            return false
        }
        var newId = ""
        repeat {
            newId = "e\(canvasNextEdgeSeq)"
            canvasNextEdgeSeq += 1
        } while doc.edges.contains(where: { $0.id == newId })

        var updatedEdges = doc.edges
        updatedEdges.append(CanvasEdgeItem(id: newId, fromNode: src, toNode: dst, label: cleanLabel))
        activeCanvasDocument = CanvasDocumentData(path: doc.path, nodes: doc.nodes, edges: updatedEdges)
        isCanvasDirty = true
        canvasSaveError = nil
        canvasStatusMessage = "Added edge \(src) -> \(dst)"
        return true
    }

    @discardableResult
    public func deleteCanvasEdge(id: String) -> Bool {
        guard !appLocked, let doc = activeCanvasDocument, !id.isEmpty else { return false }
        let updatedEdges = doc.edges.filter { $0.id != id }
        guard updatedEdges.count != doc.edges.count else { return false }
        activeCanvasDocument = CanvasDocumentData(path: doc.path, nodes: doc.nodes, edges: updatedEdges)
        isCanvasDirty = true
        canvasSaveError = nil
        return true
    }

    @discardableResult
    public func activateCanvasNode(id: String) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.canvasLockedRedacted)
            canvasSaveError = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard let node = activeCanvasDocument?.nodes.first(where: { $0.id == id }) else {
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"not_found\",\"message\":\"Canvas node not found.\"}")
        }
        selectedCanvasNodeId = node.id
        let normKind = BrulionCanvasHelpers.normalizeNodeKind(node.kind)
        if normKind == "file" || !node.file.isEmpty {
            let rawPath = !node.file.isEmpty ? node.file : node.displayTitle
            guard let safePath = BrulionVaultPathValidator.normalizeRelativePath(rawPath) else {
                let msg = BrulionWave2Errors.formatUnsafeLinkError(target: rawPath, locale: locale)
                canvasSaveError = msg
                statusMessage = msg
                return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_path\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
            }
            canvasSaveError = nil
            openNote(path: safePath)
            return .succeeded(json: "{\"kind\":\"file\",\"path\":\"\(BrulionFFIBridge.jsonEscape(safePath))\"}")
        }
        if normKind == "link" {
            let rawUrl = !node.url.isEmpty ? node.url : node.displayTitle
            guard BrulionCanvasHelpers.isSafeCanvasUrl(rawUrl) else {
                let msg = BrulionWave2Errors.formatUnsafeLinkError(target: rawUrl, locale: locale)
                canvasSaveError = msg
                statusMessage = msg
                return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"unsafe_url\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
            }
            canvasSaveError = nil
            canvasStatusMessage = "Link ready: \(rawUrl)"
            return .succeeded(json: "{\"kind\":\"link\",\"url\":\"\(BrulionFFIBridge.jsonEscape(rawUrl))\"}")
        }
        canvasStatusMessage = node.displayTitle
        return .succeeded(json: "{\"kind\":\"\(BrulionFFIBridge.jsonEscape(normKind))\",\"id\":\"\(BrulionFFIBridge.jsonEscape(node.id))\"}")
    }

    /// Saves the active Canvas document via `canvas.save` with external-modification conflict
    /// detection and dirty-buffer preservation on any error.
    @discardableResult
    public func saveActiveCanvas(forceOverwrite: Bool = false) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.canvasLockedRedacted)
            canvasSaveError = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard let doc = activeCanvasDocument, !doc.path.isEmpty else {
            let msg = a11y(.canvasErrorSaveFailed)
            canvasSaveError = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"no_canvas\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let serializedJson: String
        do {
            serializedJson = try BrulionCanvasHelpers.serializeCanvasJson(doc)
        } catch let err as BrulionCanvasSerializationError {
            let msg = BrulionWave2Errors.formatCanvasSaveError(rawMessage: err.message, locale: locale)
            canvasSaveError = msg
            statusMessage = msg
            announceVoiceOver(msg, highPriority: true)
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_canvas\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        } catch {
            let msg = BrulionWave2Errors.formatCanvasSaveError(rawMessage: error.localizedDescription, locale: locale)
            canvasSaveError = msg
            statusMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_canvas\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        // Conflict guard: verify disk/backend canvas was not modified externally since load.
        if !forceOverwrite,
           saveCanvasOverride == nil,
           let expectedHash = canvasLoadedHash,
           let bridge
        {
            let escPath = BrulionFFIBridge.jsonEscape(doc.path)
            if let currentRaw = try? bridge.rpc(method: "canvas.read", paramsJson: "{\"path\":\"\(escPath)\"}"),
               case .loaded(let currentDoc) = CanvasDocumentData.decode(path: doc.path, from: currentRaw),
               let currentCanon = try? BrulionCanvasHelpers.serializeCanvasJson(currentDoc)
            {
                let currentHash = BrulionBaseYamlHelper.fnv1a64Hex(currentCanon)
                if currentHash != expectedHash {
                    let msg = a11y(.canvasErrorConflict)
                    isCanvasDirty = true
                    canvasSaveError = msg
                    statusMessage = msg
                    announceVoiceOver(msg, highPriority: true)
                    return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"conflict\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
                }
            }
        }

        let resp: BrulionRpcResponse
        if let override = saveCanvasOverride {
            resp = override(doc.path, serializedJson)
        } else {
            guard let bridge else {
                let msg = BrulionWave2Errors.formatCanvasSaveError(rawMessage: "No active session", locale: locale)
                isCanvasDirty = true
                canvasSaveError = msg
                return .failed(status: .internalError, rawJson: "{\"ok\":false,\"code\":\"no_session\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
            }
            let escPath = BrulionFFIBridge.jsonEscape(doc.path)
            let escJson = BrulionFFIBridge.jsonEscape(serializedJson)
            do {
                resp = try bridge.rpcRaw(
                    method: "canvas.save",
                    paramsJson: "{\"path\":\"\(escPath)\",\"json\":\"\(escJson)\"}"
                )
            } catch {
                let msg = BrulionWave2Errors.formatCanvasSaveError(rawMessage: error.localizedDescription, locale: locale)
                isCanvasDirty = true
                canvasSaveError = msg
                statusMessage = msg
                return .failed(status: .internalError, rawJson: "{\"ok\":false,\"code\":\"rpc_failed\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
            }
        }

        let outcome = BrulionBoundaryOutcome.classify(resp)
        guard outcome.isSuccess else {
            let rawErr = BrulionJsonCodec.humanMessage(from: resp.json, fallback: outcome.summaryLabel)
            let msg = BrulionWave2Errors.formatCanvasSaveError(rawMessage: rawErr, locale: locale)
            isCanvasDirty = true
            canvasSaveError = msg
            statusMessage = msg
            announceVoiceOver(msg, highPriority: true)
            return outcome
        }

        isCanvasDirty = false
        canvasSaveError = nil
        canvasLoadedHash = BrulionBaseYamlHelper.fnv1a64Hex(serializedJson)
        canvasStatusMessage = "Saved \(doc.path)"
        statusMessage = canvasStatusMessage
        announceVoiceOver(canvasStatusMessage)
        refreshMetadata()
        return outcome
    }

    public func discardCanvasEdits() {
        isCanvasDirty = false
        canvasSaveError = nil
        if let path = selectedCanvasPath {
            selectCanvas(path: path, forceDiscard: true)
        }
    }

    public func graphPanBy(dx: Double, dy: Double) {
        guard !appLocked else { return }
        graphViewport.panBy(dx: dx, dy: dy)
    }

    public func graphZoomBy(_ delta: Double) {
        guard !appLocked else { return }
        graphViewport.zoomBy(delta)
    }

    public func graphSetZoom(_ zoom: Double) {
        guard !appLocked else { return }
        graphViewport.setZoom(zoom)
    }

    public func graphResetViewport() {
        guard !appLocked else { return }
        graphViewport.reset()
    }

    public func selectGraphNode(_ nodeId: String?) {
        guard !appLocked else { return }
        guard let nodeId, !nodeId.isEmpty,
              graphData.nodes.contains(where: { $0.id == nodeId })
        else {
            selectedGraphNodeId = nil
            return
        }
        selectedGraphNodeId = nodeId
    }

    @discardableResult
    public func hitTestAndSelectGraphNode(screenPoint: CGPoint) -> BrulionGraphLayoutNode? {
        guard !appLocked else { return nil }
        let hit = BrulionCanvasHelpers.hitTestGraphNode(
            nodes: graphLayoutNodes,
            viewport: graphViewport,
            screenPoint: screenPoint
        )
        selectedGraphNodeId = hit?.id
        return hit
    }

    @discardableResult
    public func activateGraphNode(id: String) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.graphLockedRedacted)
            statusMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard let safePath = BrulionVaultPathValidator.normalizeRelativePath(id) else {
            let msg = BrulionWave2Errors.formatUnsafeLinkError(target: id, locale: locale)
            statusMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_path\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        selectedGraphNodeId = safePath
        openNote(path: safePath)
        return .succeeded(json: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(safePath))\"}")
    }

    public func selectBase(path: String) {
        let changed = selectedBasePath != path
        selectedBasePath = path
        if changed {
            baseFilterQuery = ""
            baseSortColumnId = nil
            baseSortDirection = .none
            basePendingAddedPaths = []
            basePendingDeletedPaths = []
            basePendingCellEdits = [:]
            isBaseDirty = false
            baseSaveError = nil
            baseExpectedHash = nil
            baseSourceYaml = ""
        }
        guard let bridge else { return }
        let escPath = BrulionFFIBridge.jsonEscape(path)
        do {
            let reply = try bridge.rpc(method: "bases.evaluate", paramsJson: "{\"path\":\"\(escPath)\"}")
            applyBaseEvaluationJson(path: path, rawJson: reply)
        } catch {
            activeBaseResult = nil
            activeBaseError = error.localizedDescription
            baseEditableRows = []
        }
    }

    // MARK: - Wave 1 Interactive Block Outliner

    public var outlineDocument: BrulionParsedDocument {
        guard !appLocked else { return .empty }
        return BrulionBlockParser.parse(editorContent, collapsedIds: collapsedBlockIds)
    }

    public var outlineBlocks: [BrulionBlockNode] {
        outlineDocument.blocks
    }

    public var visibleOutlineBlocks: [BrulionBlockNode] {
        guard !appLocked else { return [] }
        let blocks = outlineDocument.blocks
        var visible: [BrulionBlockNode] = []
        visible.reserveCapacity(blocks.count)
        for idx in 0..<blocks.count {
            if !BrulionBlockParser.isBlockHiddenByFold(blocks: blocks, index: idx) {
                visible.append(blocks[idx])
            }
        }
        return visible
    }

    public func resetOutlinerSelection() {
        collapsedBlockIds.removeAll()
        editingBlockIndex = nil
        blockEditDraft = ""
        outlinerStatusError = nil
        activeBlockIndex = appLocked ? 0 : outlineDocument.firstEditableBodyIndex
    }

    public func setOutlinerMode(_ enabled: Bool) {
        if enabled && appLocked {
            outlinerStatusError = a11y(.outlinerLockedRedacted)
            return
        }
        isOutlinerMode = enabled
        outlinerStatusError = nil
        if enabled {
            editingBlockIndex = nil
            blockEditDraft = ""
            activeBlockIndex = outlineDocument.firstEditableBodyIndex
        }
    }

    public func toggleOutlinerMode() {
        setOutlinerMode(!isOutlinerMode)
    }

    public func toggleBlockFold(id: String) {
        guard !appLocked else { return }
        if collapsedBlockIds.contains(id) {
            collapsedBlockIds.remove(id)
        } else {
            collapsedBlockIds.insert(id)
        }
    }

    @discardableResult
    public func toggleBlockTask(at index: Int, persistNow: Bool = false) -> Bool {
        guard !appLocked else {
            outlinerStatusError = a11y(.outlinerLockedRedacted)
            return false
        }
        let updated = BrulionBlockParser.toggleTask(markdown: editorContent, blockIndex: index)
        guard updated != editorContent else { return false }
        editorContent = updated
        activeBlockIndex = index
        outlinerStatusError = nil
        markEditorDirty()
        if persistNow && isBridgeConnected {
            saveActiveNote()
        }
        return true
    }

    @discardableResult
    public func indentOutlineBlock(at index: Int) -> Bool {
        guard !appLocked else { return false }
        let updated = BrulionBlockParser.indentBlock(markdown: editorContent, blockIndex: index)
        guard updated != editorContent else { return false }
        editorContent = updated
        activeBlockIndex = index
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    @discardableResult
    public func outdentOutlineBlock(at index: Int) -> Bool {
        guard !appLocked else { return false }
        let updated = BrulionBlockParser.outdentBlock(markdown: editorContent, blockIndex: index)
        guard updated != editorContent else { return false }
        editorContent = updated
        activeBlockIndex = index
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    @discardableResult
    public func moveOutlineBlockUp(at index: Int) -> Bool {
        guard !appLocked else { return false }
        let updated = BrulionBlockParser.moveBlockUp(markdown: editorContent, blockIndex: index)
        guard updated != editorContent else { return false }
        editorContent = updated
        activeBlockIndex = max(outlineDocument.firstEditableBodyIndex, index - 1)
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    @discardableResult
    public func moveOutlineBlockDown(at index: Int) -> Bool {
        guard !appLocked else { return false }
        let updated = BrulionBlockParser.moveBlockDown(markdown: editorContent, blockIndex: index)
        guard updated != editorContent else { return false }
        editorContent = updated
        let maxIdx = max(0, outlineBlocks.count - 1)
        activeBlockIndex = min(maxIdx, index + 1)
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    public func beginEditingBlock(at index: Int) {
        guard !appLocked else { return }
        let blocks = outlineBlocks
        guard index >= 0 && index < blocks.count else { return }
        let node = blocks[index]
        guard node.isEditableSingleLine else {
            if node.kind == .frontmatter {
                outlinerStatusError = a11y(.outlinerFrontmatterLocked)
            }
            return
        }
        activeBlockIndex = index
        editingBlockIndex = index
        blockEditDraft = node.content
        outlinerStatusError = nil
    }

    public func cancelBlockEdit() {
        editingBlockIndex = nil
        blockEditDraft = ""
    }

    @discardableResult
    public func commitBlockEdit() -> Bool {
        guard let idx = editingBlockIndex else { return false }
        let ok = updateOutlineBlock(at: idx, content: blockEditDraft)
        editingBlockIndex = nil
        blockEditDraft = ""
        return ok
    }

    @discardableResult
    public func updateOutlineBlock(at index: Int, content: String) -> Bool {
        guard !appLocked else { return false }
        let updated = BrulionBlockParser.updateBlockContent(
            markdown: editorContent,
            blockIndex: index,
            newContent: content
        )
        guard updated != editorContent else { return false }
        editorContent = updated
        activeBlockIndex = index
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    @discardableResult
    public func insertOutlineBlockAfter(
        at index: Int,
        kind: BrulionBlockKind = .bullet,
        content: String = ""
    ) -> Bool {
        guard !appLocked else { return false }
        let updated = BrulionBlockParser.insertBlockAfter(
            markdown: editorContent,
            blockIndex: index,
            kind: kind,
            content: content
        )
        guard updated != editorContent else { return false }
        editorContent = updated
        let doc = outlineDocument
        activeBlockIndex = min(max(index + 1, doc.firstEditableBodyIndex), max(0, doc.blocks.count - 1))
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    @discardableResult
    public func deleteOutlineBlock(at index: Int) -> Bool {
        guard !appLocked else { return false }
        let blocks = outlineBlocks
        guard index >= 0 && index < blocks.count else { return false }
        if blocks[index].kind == .frontmatter {
            outlinerStatusError = a11y(.outlinerFrontmatterLocked)
            return false
        }
        let updated = BrulionBlockParser.deleteBlock(markdown: editorContent, blockIndex: index)
        guard updated != editorContent else { return false }
        editorContent = updated
        let nextDoc = outlineDocument
        if nextDoc.blocks.isEmpty {
            activeBlockIndex = 0
        } else {
            activeBlockIndex = min(max(index, nextDoc.firstEditableBodyIndex), nextDoc.blocks.count - 1)
        }
        editingBlockIndex = nil
        blockEditDraft = ""
        outlinerStatusError = nil
        markEditorDirty()
        return true
    }

    /// Handles clicking a parsed inline span (`[[wikilink]]`, `#tag`, `[label](url)`, `((block-ref))`).
    /// Enforces vault-jail checks on wikilinks and safe URL schemes on external links.
    @discardableResult
    public func activateInlineSpan(_ span: BrulionInlineSpan) -> Bool {
        guard !appLocked else {
            outlinerStatusError = a11y(.outlinerLockedRedacted)
            return false
        }
        outlinerStatusError = nil
        switch span.kind {
        case .wikilink:
            let baseTarget = span.target
                .components(separatedBy: "#")
                .first?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard let normalized = BrulionVaultPathValidator.normalizeRelativePath(baseTarget) else {
                outlinerStatusError = a11y(.outlinerInvalidWikilink)
                statusMessage = a11y(.outlinerInvalidWikilink)
                return false
            }
            let resolved = resolveWikilinkTarget(normalized)
            openNote(path: resolved)
            return true
        case .tag:
            let clean = span.target.hasPrefix("#") ? String(span.target.dropFirst()) : span.target
            guard !clean.isEmpty else { return false }
            searchQuery = "#\(clean)"
            navigate(to: .search)
            runSearch()
            return true
        case .link:
            guard BrulionUrlSafety.isSafeLinkUrl(span.target) else {
                outlinerStatusError = a11y(.outlinerUnsafeUrlBlocked)
                statusMessage = a11y(.outlinerUnsafeUrlBlocked)
                return false
            }
            statusMessage = span.target
            return true
        case .blockRef:
            let clean = span.target.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !clean.isEmpty else { return false }
            searchQuery = clean
            navigate(to: .search)
            runSearch()
            return true
        case .text, .bold, .italic, .code:
            return false
        }
    }

    private func resolveWikilinkTarget(_ normalized: String) -> String {
        let withExt = normalized.lowercased().hasSuffix(".md") || normalized.lowercased().hasSuffix(".mdenc")
            ? normalized
            : "\(normalized).md"
        let pages = vaultTree.allPages
        if let exact = pages.first(where: { $0.path == normalized || $0.path == withExt }) {
            return exact.path
        }
        let targetLower = normalized.lowercased()
        let withExtLower = withExt.lowercased()
        if let ciMatch = pages.first(where: {
            let p = $0.path.lowercased()
            return p == targetLower || p == withExtLower
        }) {
            return ciMatch.path
        }
        if let baseMatch = pages.first(where: {
            $0.title.lowercased() == targetLower || ($0.path as NSString).lastPathComponent.lowercased() == withExtLower
        }) {
            return baseMatch.path
        }
        return withExt
    }

    // MARK: - Wave 1 Editable Bases Table

    public var filteredAndSortedBaseRows: [BaseEditableRow] {
        let query = baseFilterQuery
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current)
        var rows = baseEditableRows
        if !query.isEmpty {
            rows = rows.filter { row in
                if row.title.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current).contains(query) {
                    return true
                }
                if row.path.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current).contains(query) {
                    return true
                }
                return row.valuesByColumn.values.contains {
                    $0.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: .current).contains(query)
                }
            }
        }
        guard let sortCol = baseSortColumnId, baseSortDirection != .none else {
            return rows
        }
        let ascending = baseSortDirection == .asc
        return rows.sorted { lhs, rhs in
            let lv = baseSortValue(for: lhs, columnId: sortCol)
            let rv = baseSortValue(for: rhs, columnId: sortCol)
            if let ln = Double(lv.replacingOccurrences(of: ",", with: ".")),
               let rn = Double(rv.replacingOccurrences(of: ",", with: ".")),
               ln.isFinite, rn.isFinite, ln != rn
            {
                return ascending ? ln < rn : ln > rn
            }
            let cmp = lv.localizedCaseInsensitiveCompare(rv)
            if cmp == .orderedSame {
                return lhs.path.localizedCaseInsensitiveCompare(rhs.path) == .orderedAscending
            }
            return ascending ? cmp == .orderedAscending : cmp == .orderedDescending
        }
    }

    private func baseSortValue(for row: BaseEditableRow, columnId: String) -> String {
        if let val = row.valuesByColumn[columnId] {
            return val
        }
        if let val = row.valuesByColumn["note.\(columnId)"] {
            return val
        }
        let lower = columnId.lowercased()
        if lower == "file.name" { return row.title }
        if lower == "file.path" { return row.path }
        if lower == "file.folder" { return row.folder }
        return ""
    }

    public func setBaseFilter(_ query: String) {
        baseFilterQuery = query
    }

    public func cycleBaseSort(columnId: String) {
        if baseSortColumnId != columnId {
            baseSortColumnId = columnId
            baseSortDirection = .asc
        } else {
            baseSortDirection = baseSortDirection.next
            if baseSortDirection == .none {
                baseSortColumnId = nil
            }
        }
    }

    @discardableResult
    public func addBaseRow(path rawPath: String? = nil) -> Bool {
        guard !appLocked else {
            baseSaveError = a11y(.bannerCryptoLocked)
            return false
        }
        let candidate = (rawPath ?? baseNewRowPath).trimmingCharacters(in: .whitespacesAndNewlines)
        guard let normalized = BrulionVaultPathValidator.normalizeRelativePath(candidate) else {
            baseSaveError = a11y(.basesInvalidRowPath)
            return false
        }
        let finalPath = normalized.lowercased().hasSuffix(".md") ? normalized : "\(normalized).md"
        let lowerFinal = finalPath.lowercased()
        if baseEditableRows.contains(where: { $0.path.lowercased() == lowerFinal }) {
            baseSaveError = a11y(.basesDuplicateRowPath)
            return false
        }
        let entry = VaultPageEntry(path: finalPath)
        var values: [String: String] = [:]
        if let cols = activeBaseResult?.columns {
            for col in cols {
                switch col.id.lowercased() {
                case "file.name": values[col.id] = entry.title
                case "file.path": values[col.id] = entry.path
                case "file.folder": values[col.id] = entry.folder
                default: values[col.id] = ""
                }
            }
        }
        baseEditableRows.append(
            BaseEditableRow(
                path: finalPath,
                title: entry.title,
                folder: entry.folder,
                valuesByColumn: values,
                originalValuesByColumn: values,
                isNew: true
            )
        )
        basePendingAddedPaths.append(finalPath)
        basePendingDeletedPaths.remove(finalPath)
        baseNewRowPath = ""
        baseSaveError = nil
        isBaseDirty = true
        return true
    }

    @discardableResult
    public func updateBaseCell(rowPath: String, columnId: String, value: String) -> Bool {
        guard !appLocked else {
            baseSaveError = a11y(.bannerCryptoLocked)
            return false
        }
        let isFormula = activeBaseResult?.columns.first(where: { $0.id == columnId })?.isFormula ?? false
        guard !BrulionBaseYamlHelper.isReadOnlyColumn(id: columnId, isFormula: isFormula) else {
            return false
        }
        guard let rowIdx = baseEditableRows.firstIndex(where: { $0.path == rowPath }) else {
            return false
        }
        let original = baseEditableRows[rowIdx].originalValuesByColumn[columnId] ?? ""
        baseEditableRows[rowIdx].valuesByColumn[columnId] = value
        var rowEdits = basePendingCellEdits[rowPath] ?? [:]
        if value == original {
            rowEdits.removeValue(forKey: columnId)
        } else {
            rowEdits[columnId] = BaseCellEdit(expectedValue: original, newValue: value)
        }
        if rowEdits.isEmpty {
            basePendingCellEdits.removeValue(forKey: rowPath)
        } else {
            basePendingCellEdits[rowPath] = rowEdits
        }
        baseSaveError = nil
        recomputeBaseDirty()
        return true
    }

    public func deleteBaseRow(path rowPath: String) {
        guard !appLocked else {
            baseSaveError = a11y(.bannerCryptoLocked)
            return
        }
        guard let rowIdx = baseEditableRows.firstIndex(where: { $0.path == rowPath }) else {
            return
        }
        let removed = baseEditableRows.remove(at: rowIdx)
        basePendingCellEdits.removeValue(forKey: rowPath)
        if removed.isNew {
            basePendingAddedPaths.removeAll { $0 == rowPath }
        } else {
            basePendingDeletedPaths.insert(rowPath)
        }
        baseSaveError = nil
        recomputeBaseDirty()
    }

    public func discardBaseEdits() {
        basePendingAddedPaths = []
        basePendingDeletedPaths = []
        basePendingCellEdits = [:]
        baseSaveError = nil
        isBaseDirty = false
        syncEditableRowsFromActiveBase()
    }

    /// Saves pending Bases edits via `page.create` (new rows), `bases.saveCells` (with `expectedValue`
    /// CAS guard), `cleanup.trash` (deleted rows), and optionally `bases.save` (with `expectedHash`
    /// CAS guard). On ANY failure, preserves `isBaseDirty = true` and all pending edits while
    /// surfacing the real backend error honestly.
    @discardableResult
    public func saveBaseChanges(saveSchemaYaml: Bool = false) -> Bool {
        guard !appLocked else {
            baseSaveError = a11y(.bannerCryptoLocked)
            return false
        }
        guard let bridge else {
            baseSaveError = a11y(.basesSaveFailed)
            isBaseDirty = true
            return false
        }
        guard let basePath = selectedBasePath ?? activeBaseResult?.path, !basePath.isEmpty else {
            baseSaveError = a11y(.basesSaveFailed)
            return false
        }

        baseSaveError = nil

        // 1. Create notes for newly added rows.
        var createdPaths: [String] = []
        for addedPath in basePendingAddedPaths {
            guard let row = baseEditableRows.first(where: { $0.path == addedPath }) else { continue }
            var fmLines: [String] = []
            for (colId, colVal) in row.valuesByColumn.sorted(by: { $0.key < $1.key }) {
                if BrulionBaseYamlHelper.isReadOnlyColumn(id: colId, isFormula: false) || colVal.isEmpty {
                    continue
                }
                let propKey = BrulionBaseYamlHelper.propertyKey(forColumnId: colId)
                fmLines.append("\(propKey): \(colVal)")
            }
            let content: String
            if fmLines.isEmpty {
                content = "# \(row.title)\n"
            } else {
                content = "---\n\(fmLines.joined(separator: "\n"))\n---\n\n# \(row.title)\n"
            }
            do {
                _ = try bridge.rpc(
                    method: "page.create",
                    paramsJson: encodePageCreate(path: addedPath, content: content)
                )
                createdPaths.append(addedPath)
            } catch {
                // Keep unsaved rows & dirty flag intact.
                basePendingAddedPaths.removeAll { createdPaths.contains($0) }
                isBaseDirty = true
                baseSaveError = formatBridgeError(error, fallback: a11y(.basesSaveFailed))
                return false
            }
        }
        basePendingAddedPaths.removeAll { createdPaths.contains($0) }

        // 2. Persist modified cell values with `expectedValue` CAS check.
        let editEntries = basePendingCellEdits.sorted { $0.key < $1.key }
        for (rowPath, colEdits) in editEntries {
            for (colId, edit) in colEdits.sorted(by: { $0.key < $1.key }) {
                let propKey = BrulionBaseYamlHelper.propertyKey(forColumnId: colId)
                let escPage = BrulionFFIBridge.jsonEscape(rowPath)
                let escKey = BrulionFFIBridge.jsonEscape(propKey)
                let escVal = BrulionFFIBridge.jsonEscape(edit.newValue)
                let escExp = BrulionFFIBridge.jsonEscape(edit.expectedValue)
                let params = "{\"pageId\":\"\(escPage)\",\"key\":\"\(escKey)\",\"value\":\"\(escVal)\",\"expectedValue\":\"\(escExp)\"}"
                do {
                    _ = try bridge.rpc(method: "bases.saveCells", paramsJson: params)
                    basePendingCellEdits[rowPath]?.removeValue(forKey: colId)
                    if basePendingCellEdits[rowPath]?.isEmpty == true {
                        basePendingCellEdits.removeValue(forKey: rowPath)
                    }
                } catch {
                    isBaseDirty = true
                    baseSaveError = formatBridgeError(error, fallback: a11y(.basesSaveFailed))
                    return false
                }
            }
        }

        // 3. Trash deleted rows via `cleanup.trash` (never silently dropped).
        let deletedSorted = Array(basePendingDeletedPaths).sorted()
        for delPath in deletedSorted {
            let escPath = BrulionFFIBridge.jsonEscape(delPath)
            do {
                _ = try bridge.rpc(method: "cleanup.trash", paramsJson: "{\"path\":\"\(escPath)\"}")
                basePendingDeletedPaths.remove(delPath)
            } catch {
                isBaseDirty = true
                baseSaveError = formatBridgeError(error, fallback: a11y(.basesSaveFailed))
                return false
            }
        }

        // 4. Persist base YAML schema via `bases.save` with `expectedHash` CAS guard when requested.
        if saveSchemaYaml {
            let yaml: String
            if !baseSourceYaml.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                yaml = baseSourceYaml
            } else {
                let colIds = activeBaseResult?.columns.map(\.id) ?? ["file.name"]
                yaml = BrulionBaseYamlHelper.buildBaseYaml(
                    viewName: activeBaseResult?.viewName ?? "Table",
                    columns: colIds
                )
            }
            let escBase = BrulionFFIBridge.jsonEscape(basePath)
            let escYaml = BrulionFFIBridge.jsonEscape(yaml)
            var params = "{\"path\":\"\(escBase)\",\"yaml\":\"\(escYaml)\""
            if let expected = baseExpectedHash, !expected.isEmpty {
                params += ",\"expectedHash\":\"\(BrulionFFIBridge.jsonEscape(expected))\""
            }
            params += "}"
            do {
                let saveReply = try bridge.rpc(method: "bases.save", paramsJson: params)
                if let obj = BrulionJsonCodec.parseObject(saveReply),
                   let newHash = BrulionJsonCodec.optionalString(obj, keys: ["hash"])
                {
                    baseExpectedHash = newHash
                } else {
                    baseExpectedHash = BrulionBaseYamlHelper.fnv1a64Hex(yaml)
                }
                baseSourceYaml = yaml
            } catch {
                isBaseDirty = true
                baseSaveError = formatBridgeError(error, fallback: a11y(.basesSaveFailed))
                return false
            }
        }

        isBaseDirty = false
        baseSaveError = nil
        refreshMetadata()
        selectBase(path: basePath)
        statusMessage = "Saved base \(basePath)"
        return true
    }

    private func formatBridgeError(_ error: Error, fallback: String) -> String {
        if case BrulionBridgeError.rpcError(let rawJson) = error {
            return BrulionJsonCodec.humanMessage(from: rawJson, fallback: fallback)
        }
        return BrulionJsonCodec.humanMessage(from: error.localizedDescription, fallback: fallback)
    }

    private func recomputeBaseDirty() {
        isBaseDirty = !basePendingAddedPaths.isEmpty
            || !basePendingDeletedPaths.isEmpty
            || !basePendingCellEdits.isEmpty
    }

    private func syncEditableRowsFromActiveBase() {
        guard let eval = activeBaseResult else {
            baseEditableRows = []
            return
        }
        baseEditableRows = eval.rows.map { row in
            var map = row.valuesByColumn
            for col in eval.columns {
                if map[col.id] == nil {
                    switch col.id.lowercased() {
                    case "file.name": map[col.id] = row.title
                    case "file.path": map[col.id] = row.path
                    case "file.folder": map[col.id] = row.folder
                    default: map[col.id] = ""
                    }
                }
            }
            return BaseEditableRow(
                path: row.path,
                title: row.title,
                folder: row.folder,
                valuesByColumn: map,
                originalValuesByColumn: map,
                isNew: false
            )
        }
        if let hash = eval.yamlHash, !hash.isEmpty {
            baseExpectedHash = hash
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
        if appLocked {
            extensionViewTreeRoot = nil
            extensionViewFlatNodes = []
            extensionViewTitle = ""
            extensionRenderData = nil
            let msg = a11y(.extErrorAppLocked)
            extensionViewErrorMessage = msg
            extensionRenderError = msg
            statusMessage = msg
            return
        }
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
        let raw = outcomeSummaryJson(outcome)
        applyExtensionViewJson(raw)
        if case .succeeded(let okJson) = outcome {
            _ = loadExtensionViewTreeJson(okJson, extId: resolvedExt, viewId: resolvedView)
        } else {
            extensionViewTreeRoot = nil
            extensionViewFlatNodes = []
            extensionViewTitle = ""
            let code = extractErrorCode(from: raw, fallback: outcome.summaryLabel)
            let rawMsg = BrulionJsonCodec.humanMessage(from: raw, fallback: "")
            let localized = BrulionWave2Errors.formatExtensionError(code: code, rawMessage: rawMsg, locale: locale)
            extensionViewErrorMessage = localized
            extensionViewStatusMessage = ""
            statusMessage = localized
        }
    }

    @discardableResult
    public func loadExtensionViewTreeJson(
        _ json: String,
        extId: String = "",
        viewId: String = ""
    ) -> BrulionViewTreeDecodeResult {
        if appLocked {
            let msg = a11y(.extErrorAppLocked)
            extensionViewTreeRoot = nil
            extensionViewFlatNodes = []
            extensionViewTitle = ""
            extensionViewErrorMessage = msg
            extensionViewStatusMessage = ""
            return BrulionViewTreeDecodeResult(
                isOk: false,
                extId: extId,
                viewId: viewId,
                title: "",
                root: nil,
                flatNodes: [],
                errorCode: "app_locked",
                errorMessage: msg
            )
        }
        let decoded = BrulionViewTreeDecoder.decode(json, defaultExtId: extId, defaultViewId: viewId)
        guard decoded.isOk else {
            extensionViewTreeRoot = nil
            extensionViewFlatNodes = []
            extensionViewTitle = ""
            let msg = BrulionWave2Errors.formatExtensionError(
                code: decoded.errorCode,
                rawMessage: decoded.errorMessage,
                locale: locale
            )
            extensionViewErrorMessage = msg
            extensionViewStatusMessage = ""
            statusMessage = msg
            return decoded
        }

        if !decoded.extId.isEmpty {
            selectedExtensionId = decoded.extId
        }
        if !decoded.viewId.isEmpty {
            selectedExtensionViewId = decoded.viewId
        }
        extensionViewTreeRoot = decoded.root
        extensionViewFlatNodes = decoded.flatNodes
        extensionViewTitle = decoded.title
        extensionViewInputs = [:]
        extensionViewToggles = [:]
        for node in decoded.flatNodes {
            if node.isInput {
                extensionViewInputs[node.id] = node.value
            }
            if node.isToggle {
                extensionViewToggles[node.id] = node.isChecked
            }
        }
        extensionViewErrorMessage = nil
        extensionViewStatusMessage = "\(decoded.title) (\(decoded.flatNodes.count))"
        statusMessage = extensionViewStatusMessage
        return decoded
    }

    @discardableResult
    public func invokeExtensionViewAction(
        extId: String? = nil,
        actionId: String,
        args: String = ""
    ) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.extErrorAppLocked)
            extensionViewErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let resolvedExt = (extId ?? selectedExtensionId).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedAction = actionId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !resolvedExt.isEmpty, !resolvedAction.isEmpty else {
            let msg = "Extension ID and command ID are required."
            extensionViewErrorMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_params\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let outcome: BrulionBoundaryOutcome
        if let override = extensionCommandOverride {
            outcome = BrulionBoundaryOutcome.classify(override(resolvedExt, resolvedAction, args))
        } else {
            let escExt = BrulionFFIBridge.jsonEscape(resolvedExt)
            let escCmd = BrulionFFIBridge.jsonEscape(resolvedAction)
            let escArgs = BrulionFFIBridge.jsonEscape(args)
            outcome = callRpcOutcome(
                method: "extensions.runCommand",
                paramsJson: "{\"extId\":\"\(escExt)\",\"commandId\":\"\(escCmd)\",\"args\":\"\(escArgs)\"}"
            )
        }

        guard outcome.isSuccess else {
            let raw = outcomeSummaryJson(outcome)
            let code = extractErrorCode(from: raw, fallback: outcome.summaryLabel)
            let rawMsg = BrulionJsonCodec.humanMessage(from: raw, fallback: "")
            let msg = BrulionWave2Errors.formatExtensionError(code: code, rawMessage: rawMsg, locale: locale)
            extensionViewErrorMessage = msg
            statusMessage = msg
            return outcome
        }

        extensionViewErrorMessage = nil
        extensionViewStatusMessage = "Executed \(resolvedAction)"
        statusMessage = extensionViewStatusMessage
        return outcome
    }

    public func setExtensionViewInput(controlId: String, value: String) {
        guard !appLocked, !controlId.isEmpty else { return }
        extensionViewInputs[controlId] = value
    }

    public func toggleExtensionViewControl(controlId: String, value: Bool) {
        guard !appLocked, !controlId.isEmpty else { return }
        extensionViewToggles[controlId] = value
    }

    @discardableResult
    public func activateExtensionViewLink(target: String) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.extErrorAppLocked)
            extensionViewErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard BrulionViewTreeDecoder.isSafeExtensionLink(target) else {
            let msg = BrulionWave2Errors.formatUnsafeLinkError(target: target, locale: locale)
            extensionViewErrorMessage = msg
            statusMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"view_tree_unsafe_link\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let trimmed = target.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.contains(":") {
            extensionViewErrorMessage = nil
            extensionViewStatusMessage = trimmed
            return .succeeded(json: "{\"url\":\"\(BrulionFFIBridge.jsonEscape(trimmed))\"}")
        }
        guard let safePath = BrulionVaultPathValidator.normalizeRelativePath(trimmed) else {
            let msg = BrulionWave2Errors.formatUnsafeLinkError(target: target, locale: locale)
            extensionViewErrorMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"view_tree_unsafe_link\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        extensionViewErrorMessage = nil
        openNote(path: safePath)
        return .succeeded(json: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(safePath))\"}")
    }

    public func setPdfDocumentPath(_ path: String) {
        if path != pdfDocumentPath {
            pdfRenderedPage = nil
            pdfRenderError = nil
            pdfPageIndex = 0
            pdfPageCount = 0
        }
        pdfDocumentPath = path
    }

    public func inspectPdf(path: String? = nil) {
        let target = (path ?? pdfDocumentPath).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolved = target.isEmpty ? "Sample.pdf" : target
        if resolved != pdfDocumentPath {
            pdfRenderedPage = nil
            pdfRenderError = nil
        }
        pdfDocumentPath = resolved
        let esc = BrulionFFIBridge.jsonEscape(resolved)
        let outcome = callHost(command: "pdf_inspect", paramsJson: "{\"path\":\"\(esc)\"}")
        let summaryJson = outcomeSummaryJson(outcome)
        applyPdfStatusJson(summaryJson)
        if let obj = BrulionJsonCodec.parseObject(summaryJson) {
            let count = BrulionJsonCodec.intValue(obj, keys: ["pageCount", "page_count"], default: 0)
            if count > 0 {
                pdfPageCount = count
            }
        }
    }

    /// Renders one PDF page through `brulion_session_host_effect` (`host_pdf_codec_required`,
    /// `op = "pdf_render_page"`) with strict vault-jail path validation and 8-byte PNG signature
    /// + IHDR verification. Fails closed honestly and clears any stale preview on error or App Lock.
    @discardableResult
    public func renderPdfPage(
        path: String? = nil,
        page: Int? = nil,
        dpi: Int? = nil,
        pdfBase64: String? = nil
    ) -> BrulionBoundaryOutcome {
        if appLocked {
            pdfRenderedPage = nil
            let msg = a11y(.pdfErrorAppLocked)
            pdfRenderError = msg
            statusMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let targetRaw = (path ?? pdfDocumentPath).trimmingCharacters(in: .whitespacesAndNewlines)
        let resolved = targetRaw.isEmpty ? "Sample.pdf" : targetRaw
        if resolved != pdfDocumentPath {
            pdfRenderedPage = nil
            pdfRenderError = nil
        }
        pdfDocumentPath = resolved

        guard let normalizedRel = BrulionVaultPathValidator.normalizeRelativePath(resolved) else {
            pdfRenderedPage = nil
            let msg = a11y(.pdfErrorInvalidPath)
            pdfRenderError = msg
            statusMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"pdf_invalid_path\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        var targetPageZeroBased = max(0, page ?? pdfPageIndex)
        if pdfPageCount > 0 {
            targetPageZeroBased = min(targetPageZeroBased, pdfPageCount - 1)
        }
        let targetPageOneBased = targetPageZeroBased + 1
        let targetDpi = min(max(dpi ?? pdfDpi, 36), 300)
        pdfPageIndex = targetPageZeroBased

        let resolvedBase64: String
        if let explicitB64 = pdfBase64, !explicitB64.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            resolvedBase64 = explicitB64.trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            guard let fileURL = BrulionVaultPathValidator.resolveInsideVault(
                vaultRoot: vaultPath,
                relativePath: normalizedRel
            ),
                  FileManager.default.fileExists(atPath: fileURL.path),
                  let bytes = try? Data(contentsOf: fileURL),
                  !bytes.isEmpty
            else {
                pdfRenderedPage = nil
                let msg = a11y(.pdfErrorNotFound)
                pdfRenderError = msg
                statusMessage = msg
                return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"pdf_not_found\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
            }
            resolvedBase64 = bytes.base64EncodedString()
        }

        let escB64 = BrulionFFIBridge.jsonEscape(resolvedBase64)
        let payload = "{\"op\":\"pdf_render_page\",\"pdfBase64\":\"\(escB64)\",\"page\":\(targetPageOneBased),\"dpi\":\(targetDpi)}"
        let outcome = callHostEffect(effectKind: "host_pdf_codec_required", payloadJson: payload)

        guard case .succeeded(let responseJson) = outcome else {
            pdfRenderedPage = nil
            let errRaw = outcomeSummaryJson(outcome)
            let code = extractErrorCode(from: errRaw, fallback: outcome.summaryLabel)
            let msg = localizedPdfErrorMessage(code: code, rawJson: errRaw)
            pdfRenderError = msg
            statusMessage = msg
            return outcome
        }

        guard let obj = BrulionJsonCodec.parseObject(responseJson) else {
            pdfRenderedPage = nil
            let msg = a11y(.pdfErrorInvalidPng)
            pdfRenderError = msg
            statusMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"invalid_png_output\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let pngB64 = BrulionJsonCodec.stringValue(obj, keys: ["pngBase64", "png_base64"])
        guard let validated = BrulionPngValidator.decodeAndValidatePng(base64: pngB64) else {
            pdfRenderedPage = nil
            let msg = a11y(.pdfErrorInvalidPng)
            pdfRenderError = msg
            statusMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"invalid_png_output\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let renderer = BrulionJsonCodec.stringValue(obj, keys: ["renderer"], default: "host")
        let width = max(validated.width, BrulionJsonCodec.intValue(obj, keys: ["width"], default: validated.width))
        let height = max(validated.height, BrulionJsonCodec.intValue(obj, keys: ["height"], default: validated.height))
        let byteLen = max(validated.data.count, BrulionJsonCodec.intValue(obj, keys: ["byteLen", "byte_len"], default: validated.data.count))
        pdfRenderedPage = PdfRenderedPage(
            path: normalizedRel,
            page: targetPageOneBased,
            dpi: targetDpi,
            width: width,
            height: height,
            renderer: renderer,
            byteLen: byteLen,
            pngData: validated.data
        )
        pdfRenderError = nil
        statusMessage = "\(a11y(.pdfRenderedOk)) (\(targetPageOneBased), \(width)×\(height))"
        return outcome
    }

    @discardableResult
    public func pdfPrevPage(path: String? = nil, pdfBase64: String? = nil) -> BrulionBoundaryOutcome {
        let next = max(0, pdfPageIndex - 1)
        return renderPdfPage(path: path, page: next, dpi: pdfDpi, pdfBase64: pdfBase64)
    }

    @discardableResult
    public func pdfNextPage(path: String? = nil, pdfBase64: String? = nil) -> BrulionBoundaryOutcome {
        var next = pdfPageIndex + 1
        if pdfPageCount > 0 {
            next = min(next, pdfPageCount - 1)
        }
        return renderPdfPage(path: path, page: next, dpi: pdfDpi, pdfBase64: pdfBase64)
    }

    @discardableResult
    public func pdfZoomIn(path: String? = nil, pdfBase64: String? = nil) -> BrulionBoundaryOutcome {
        pdfZoomPercent = min(300, pdfZoomPercent + 25)
        return renderPdfPage(path: path, page: pdfPageIndex, dpi: pdfDpi, pdfBase64: pdfBase64)
    }

    @discardableResult
    public func pdfZoomOut(path: String? = nil, pdfBase64: String? = nil) -> BrulionBoundaryOutcome {
        pdfZoomPercent = max(50, pdfZoomPercent - 25)
        return renderPdfPage(path: path, page: pdfPageIndex, dpi: pdfDpi, pdfBase64: pdfBase64)
    }

    private func extractErrorCode(from rawJson: String, fallback: String) -> String {
        if let env = BrulionJsonCodec.unwrapEnvelope(rawJson), !env.errorCode.isEmpty {
            return env.errorCode
        }
        if let obj = BrulionJsonCodec.parseObject(rawJson) {
            let code = BrulionJsonCodec.stringValue(obj, keys: ["code", "error_code"])
            if !code.isEmpty {
                return code
            }
        }
        return fallback
    }

    private func localizedPdfErrorMessage(code: String, rawJson: String) -> String {
        switch code {
        case "delegate_rust_ffi", "host_pdf_codec_required", "host_runtime_required":
            return a11y(.pdfErrorCodecRequired)
        case "host_pdf_renderer_unavailable":
            return a11y(.pdfErrorRendererUnavailable)
        case "invalid_png_output":
            return a11y(.pdfErrorInvalidPng)
        case "pdf_invalid_path":
            return a11y(.pdfErrorInvalidPath)
        case "pdf_not_found":
            return a11y(.pdfErrorNotFound)
        case "invalid_pdf":
            return a11y(.pdfErrorInvalidPdf)
        case "app_locked":
            return a11y(.pdfErrorAppLocked)
        default:
            return BrulionJsonCodec.humanMessage(from: rawJson, fallback: a11y(.pdfErrorCodecRequired))
        }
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

    // MARK: - DrawingBoard (Legacy Strokes + Wave 2 Excalidraw-Compatible Vector Document)

    public func addDrawingStroke(_ stroke: DrawingStroke) {
        guard !appLocked else { return }
        drawingStrokes.append(stroke)
    }

    public func undoDrawingStroke() {
        guard !appLocked else { return }
        if !drawingStrokes.isEmpty {
            drawingStrokes.removeLast()
        } else {
            _ = drawingDocument.undo()
        }
    }

    public func clearDrawingStrokes() {
        guard !appLocked else { return }
        drawingStrokes.removeAll()
        drawingDocument.clearWithUndo()
        drawingSaveStatus = "Cleared"
        drawingErrorMessage = nil
    }

    public func setDrawingTool(_ tool: BrulionDrawingTool) {
        guard !appLocked else { return }
        drawingDocument.activeTool = tool
    }

    public func setDrawingStrokeColor(_ hex: String) {
        guard !appLocked else { return }
        drawingDocument.strokeColor = hex
        if let parsed = BrulionDrawingPalette.parseHexUInt32(hex) {
            activeStrokeColorHex = parsed
        }
    }

    public func setDrawingFillColor(_ hex: String) {
        guard !appLocked else { return }
        drawingDocument.fillColor = hex
    }

    public func setDrawingStrokeWidth(_ width: Double) {
        guard !appLocked, width.isFinite else { return }
        let clamped = min(max(width, 0.5), 24.0)
        drawingDocument.strokeWidth = clamped
        activeStrokeWidth = CGFloat(clamped)
    }

    @discardableResult
    public func drawingAddFreehandStroke(points: [CGPoint]) -> BrulionDrawingElement? {
        guard !appLocked else { return nil }
        drawingErrorMessage = nil
        return drawingDocument.addFreehandStroke(points: points)
    }

    @discardableResult
    public func drawingAddRect(x: Double, y: Double, width: Double, height: Double) -> BrulionDrawingElement? {
        guard !appLocked else { return nil }
        drawingErrorMessage = nil
        return drawingDocument.addRect(x: x, y: y, width: width, height: height)
    }

    @discardableResult
    public func drawingAddEllipse(x: Double, y: Double, width: Double, height: Double) -> BrulionDrawingElement? {
        guard !appLocked else { return nil }
        drawingErrorMessage = nil
        return drawingDocument.addEllipse(x: x, y: y, width: width, height: height)
    }

    @discardableResult
    public func drawingAddArrow(x1: Double, y1: Double, x2: Double, y2: Double) -> BrulionDrawingElement? {
        guard !appLocked else { return nil }
        drawingErrorMessage = nil
        return drawingDocument.addArrow(x1: x1, y1: y1, x2: x2, y2: y2)
    }

    @discardableResult
    public func drawingAddText(x: Double, y: Double, text: String) -> BrulionDrawingElement? {
        guard !appLocked else { return nil }
        drawingErrorMessage = nil
        return drawingDocument.addText(x: x, y: y, text: text)
    }

    @discardableResult
    public func drawingSelectElement(at point: CGPoint) -> BrulionDrawingElement? {
        guard !appLocked else { return nil }
        return drawingDocument.selectElement(at: point)
    }

    @discardableResult
    public func drawingSelectElement(id: String?) -> Bool {
        guard !appLocked else { return false }
        return drawingDocument.selectElement(id: id)
    }

    @discardableResult
    public func drawingMoveSelected(dx: Double, dy: Double) -> Bool {
        guard !appLocked else { return false }
        return drawingDocument.moveSelected(dx: dx, dy: dy)
    }

    @discardableResult
    public func drawingDeleteSelected() -> Bool {
        guard !appLocked else { return false }
        return drawingDocument.deleteSelected()
    }

    @discardableResult
    public func drawingUndo() -> Bool {
        guard !appLocked else { return false }
        return drawingDocument.undo()
    }

    @discardableResult
    public func drawingRedo() -> Bool {
        guard !appLocked else { return false }
        return drawingDocument.redo()
    }

    @discardableResult
    public func exportDrawingExcalidrawV2() -> String {
        guard !appLocked else {
            drawingErrorMessage = a11y(.auxDrawingLockedRedacted)
            return ""
        }
        drawingDocument.backgroundHex = isDarkMode ? "#141417" : "#fcfcff"
        let exported = drawingDocument.serializeExcalidrawJson()
        drawingExcalidrawBuffer = exported
        drawingErrorMessage = nil
        drawingSaveStatus = "Exported Excalidraw v2 (\(drawingDocument.elements.count) elements)"
        return exported
    }

    @discardableResult
    public func importDrawingJson(_ json: String) -> Bool {
        guard !appLocked else {
            drawingErrorMessage = a11y(.auxDrawingLockedRedacted)
            return false
        }
        let result = drawingDocument.loadFromJson(json)
        guard result.ok else {
            let msg = result.errorMessage ?? "Invalid drawing JSON"
            drawingErrorMessage = msg
            drawingSaveStatus = "Import error: \(msg)"
            return false
        }
        drawingErrorMessage = nil
        drawingSaveStatus = "Imported \(drawingDocument.elements.count) element(s)"
        return true
    }

    /// Persists the Wave 2 vector `drawingDocument` to `.drawing.json` via `drawing.save`.
    @discardableResult
    public func saveDrawingDocument(path: String? = nil) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.auxDrawingLockedRedacted)
            drawingErrorMessage = msg
            drawingSaveStatus = "Save error: \(msg)"
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard let bridge else {
            let msg = "Cannot save: no active session"
            drawingErrorMessage = msg
            drawingSaveStatus = msg
            return .failed(status: .internalError, rawJson: "{\"ok\":false,\"code\":\"no_session\",\"message\":\"\(msg)\"}")
        }
        let rawPath = (path ?? drawingFilePath).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rawPath.isEmpty,
              let safePath = BrulionVaultPathValidator.normalizeRelativePath(rawPath)
        else {
            let msg = "Save error: invalid drawing path"
            drawingErrorMessage = msg
            drawingSaveStatus = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_path\",\"message\":\"\(msg)\"}")
        }
        drawingFilePath = safePath
        drawingDocument.backgroundHex = isDarkMode ? "#141417" : "#fcfcff"
        let docJson = drawingDocument.serializeBrulionDrawingJson()
        let escPath = BrulionFFIBridge.jsonEscape(safePath)
        let escDocJson = BrulionFFIBridge.jsonEscape(docJson)
        let paramsJson = "{\"path\":\"\(escPath)\",\"json\":\"\(escDocJson)\"}"

        do {
            let resp = try bridge.rpcRaw(method: "drawing.save", paramsJson: paramsJson)
            let outcome = BrulionBoundaryOutcome.classify(resp)
            guard outcome.isSuccess,
                  let data = resp.json.data(using: .utf8),
                  let reply = try? JSONDecoder().decode(DrawingSaveReply.self, from: data),
                  reply.ok != false,
                  reply.error == nil,
                  reply.error_code == nil,
                  reply.element_count == drawingDocument.elements.count
            else {
                let errText = BrulionJsonCodec.humanMessage(from: resp.json, fallback: resp.json)
                drawingErrorMessage = errText
                drawingSaveStatus = "Save error: \(errText)"
                return .failed(status: .rpcError, rawJson: resp.json)
            }
            drawingDocument.markClean()
            drawingErrorMessage = nil
            drawingSaveStatus = "Saved \(reply.element_count) element(s) to \(reply.path)"
            refreshMetadata()
            return outcome
        } catch {
            drawingErrorMessage = error.localizedDescription
            drawingSaveStatus = "Save error: \(error.localizedDescription)"
            return .failed(status: .internalError, rawJson: error.localizedDescription)
        }
    }

    /// Loads a `.drawing.json` file from the vault via `drawing.read` into `drawingDocument`.
    @discardableResult
    public func loadDrawingDocument(path: String? = nil) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.auxDrawingLockedRedacted)
            drawingErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard let bridge else {
            let msg = "Cannot load: no active session"
            drawingErrorMessage = msg
            return .failed(status: .internalError, rawJson: "{\"ok\":false,\"code\":\"no_session\",\"message\":\"\(msg)\"}")
        }
        let rawPath = (path ?? drawingFilePath).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rawPath.isEmpty,
              let safePath = BrulionVaultPathValidator.normalizeRelativePath(rawPath)
        else {
            let msg = "Load error: invalid drawing path"
            drawingErrorMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"invalid_path\",\"message\":\"\(msg)\"}")
        }
        drawingFilePath = safePath
        let escPath = BrulionFFIBridge.jsonEscape(safePath)
        do {
            let resp = try bridge.rpcRaw(method: "drawing.read", paramsJson: "{\"path\":\"\(escPath)\"}")
            let outcome = BrulionBoundaryOutcome.classify(resp)
            guard outcome.isSuccess else {
                let errText = BrulionJsonCodec.humanMessage(from: resp.json, fallback: "Unable to read drawing")
                drawingErrorMessage = errText
                drawingSaveStatus = "Load error: \(errText)"
                return outcome
            }
            let loaded = drawingDocument.loadFromJson(resp.json)
            guard loaded.ok else {
                let errText = loaded.errorMessage ?? "Invalid drawing JSON"
                drawingErrorMessage = errText
                drawingSaveStatus = "Load error: \(errText)"
                return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"invalid_drawing\",\"message\":\"\(BrulionFFIBridge.jsonEscape(errText))\"}")
            }
            drawingErrorMessage = nil
            drawingSaveStatus = "Loaded \(drawingDocument.elements.count) element(s) from \(safePath)"
            return outcome
        } catch {
            drawingErrorMessage = error.localizedDescription
            drawingSaveStatus = "Load error: \(error.localizedDescription)"
            return .failed(status: .internalError, rawJson: error.localizedDescription)
        }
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
        if drawingStrokes.isEmpty && !drawingDocument.elements.isEmpty {
            _ = saveDrawingDocument(path: path)
            return
        }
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
        if let hostEffectHandler {
            return hostEffectHandler(effectKind, payloadJson)
        }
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

    // MARK: - Wave 2 Code Mode Unified Git-Diff & Host-Wired PTY Panel

    public func loadCodeDiff(_ unifiedDiff: String) {
        guard !appLocked else {
            codeDiffErrorMessage = a11y(.codeDiffLockedRedacted)
            return
        }
        let parsed = BrulionGitDiffParser.parse(unifiedDiff)
        codeDiffFiles = parsed
        if parsed.isEmpty {
            selectedCodeDiffFilePath = nil
            codeDiffErrorMessage = nil
            codeDiffStatusMessage = a11y(.codeDiffEmpty)
            return
        }
        codeDiffErrorMessage = nil
        selectedCodeDiffFilePath = parsed[0].displayPath
        let totalAdd = parsed.reduce(0) { $0 + $1.additions }
        let totalDel = parsed.reduce(0) { $0 + $1.deletions }
        switch locale {
        case .en:
            codeDiffStatusMessage = "\(parsed.count) file(s) (+\(totalAdd) −\(totalDel))"
        case .pl:
            codeDiffStatusMessage = "\(parsed.count) plików (+\(totalAdd) −\(totalDel))"
        case .de:
            codeDiffStatusMessage = "\(parsed.count) Dateien (+\(totalAdd) −\(totalDel))"
        }
    }

    public func selectCodeDiffFile(path: String?) {
        guard !appLocked else { return }
        if let path, !path.isEmpty, codeDiffFiles.contains(where: { $0.displayPath == path }) {
            selectedCodeDiffFilePath = path
        } else {
            selectedCodeDiffFilePath = codeDiffFiles.first?.displayPath
        }
    }

    /// Loads live unified git diff for the selected project via audited Rust FFI
    /// (`host_process_runtime_required`, `op = "git_diff"`). Fails closed honestly when unavailable.
    @discardableResult
    public func fetchProjectGitDiff(repoPath: String? = nil) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.codeDiffLockedRedacted)
            codeDiffErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let selectedProjectPath = projects.first(where: { $0.id == selectedProjectId })?.path ?? ""
        let targetRepo = (repoPath ?? selectedProjectPath).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !targetRepo.isEmpty else {
            let msg = a11y(.codeDiffEmpty)
            codeDiffErrorMessage = msg
            return .failed(status: .invalidArgument, rawJson: "{\"ok\":false,\"code\":\"missing_repo_path\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let escRepo = BrulionFFIBridge.jsonEscape(targetRepo)
        let payload = "{\"op\":\"git_diff\",\"repoPath\":\"\(escRepo)\"}"
        let outcome = callHostEffect(effectKind: "host_process_runtime_required", payloadJson: payload)
        guard case .succeeded(let okJson) = outcome else {
            let raw = outcomeSummaryJson(outcome)
            let code = extractErrorCode(from: raw, fallback: outcome.summaryLabel)
            let rawMsg = BrulionJsonCodec.humanMessage(from: raw, fallback: "")
            let msg = BrulionWave2Errors.formatPtyError(code: code, rawMessage: rawMsg, locale: locale)
            codeDiffErrorMessage = msg
            codeDiffStatusMessage = ""
            statusMessage = msg
            return outcome
        }
        loadCodeDiff(okJson)
        return outcome
    }

    /// Opens an interactive PTY session via `brulion_session_host_effect`
    /// (`host_pty_required`, `op = "pty_spawn"`), failing closed honestly when unavailable.
    @discardableResult
    public func openPtySession(cols: Int = 80, rows: Int = 24, cwd: String = "") -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.ptyErrorAppLocked)
            ptyErrorMessage = msg
            ptyState = .closed
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let clampedCols = min(max(cols, 10), 500)
        let clampedRows = min(max(rows, 4), 200)
        ptyCols = clampedCols
        ptyRows = clampedRows

        let trimmedCwd = cwd.trimmingCharacters(in: .whitespacesAndNewlines)
        var payload = "{\"op\":\"pty_spawn\",\"cols\":\(clampedCols),\"rows\":\(clampedRows)"
        if !trimmedCwd.isEmpty {
            payload += ",\"cwd\":\"\(BrulionFFIBridge.jsonEscape(trimmedCwd))\""
        }
        payload += "}"

        let outcome = callHostEffect(effectKind: "host_pty_required", payloadJson: payload)
        guard case .succeeded(let okJson) = outcome else {
            applyPtyFailure(outcome)
            return outcome
        }
        guard let obj = BrulionJsonCodec.parseObject(okJson),
              let sid = BrulionJsonCodec.optionalString(obj, keys: ["sessionId", "session_id", "id"])
        else {
            let invalid = BrulionBoundaryOutcome.failed(
                status: .rpcError,
                rawJson: "{\"ok\":false,\"code\":\"invalid_pty_response\",\"message\":\"Host PTY runtime did not return a sessionId.\"}"
            )
            applyPtyFailure(invalid)
            return invalid
        }

        ptySessionId = sid
        ptyState = .open
        ptyErrorMessage = nil
        switch locale {
        case .en: ptyStatusMessage = "PTY session open (\(clampedCols)×\(clampedRows))."
        case .pl: ptyStatusMessage = "Sesja PTY otwarta (\(clampedCols)×\(clampedRows))."
        case .de: ptyStatusMessage = "PTY-Sitzung geöffnet (\(clampedCols)×\(clampedRows))."
        }
        statusMessage = ptyStatusMessage
        return outcome
    }

    @discardableResult
    public func sendPtyInput(_ data: String) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.ptyErrorAppLocked)
            ptyErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard ptyIsOpen else {
            let msg = a11y(.ptyErrorNotOpen)
            ptyErrorMessage = msg
            statusMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"pty_not_open\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let escSid = BrulionFFIBridge.jsonEscape(ptySessionId)
        let escData = BrulionFFIBridge.jsonEscape(data)
        let payload = "{\"op\":\"pty_write\",\"sessionId\":\"\(escSid)\",\"data\":\"\(escData)\"}"
        let outcome = callHostEffect(effectKind: "host_pty_required", payloadJson: payload)
        guard case .succeeded(let okJson) = outcome else {
            applyPtyFailure(outcome)
            return outcome
        }

        ptyErrorMessage = nil
        if let obj = BrulionJsonCodec.parseObject(okJson) {
            let output = BrulionJsonCodec.stringValue(obj, keys: ["output", "data", "raw", "text"])
            if !output.isEmpty {
                appendPtyOutput(stream: "stdout", text: output)
            }
        }
        return outcome
    }

    @discardableResult
    public func readPtyOutput(timeoutMs: Int = 50) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.ptyErrorAppLocked)
            ptyErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard ptyIsOpen else {
            let msg = a11y(.ptyErrorNotOpen)
            ptyErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"pty_not_open\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let clampedTimeout = min(max(timeoutMs, 0), 2000)
        let escSid = BrulionFFIBridge.jsonEscape(ptySessionId)
        let payload = "{\"op\":\"pty_read\",\"sessionId\":\"\(escSid)\",\"timeoutMs\":\(clampedTimeout)}"
        let outcome = callHostEffect(effectKind: "host_pty_required", payloadJson: payload)
        guard case .succeeded(let okJson) = outcome else {
            applyPtyFailure(outcome)
            return outcome
        }
        ptyErrorMessage = nil
        if let obj = BrulionJsonCodec.parseObject(okJson) {
            let rawOut = BrulionJsonCodec.stringValue(obj, keys: ["raw", "output", "text"])
            if !rawOut.isEmpty {
                appendPtyOutput(stream: "stdout", text: rawOut)
            } else {
                let lines = BrulionJsonCodec.stringArray(obj, keys: ["lines"]).filter { !$0.isEmpty }
                if !lines.isEmpty {
                    appendPtyOutput(stream: "stdout", text: lines.joined(separator: "\n"))
                }
            }
            if BrulionJsonCodec.boolValue(obj, keys: ["running"]) == false {
                ptyState = .closed
                ptySessionId = ""
            }
        }
        return outcome
    }

    @discardableResult
    public func resizePtySession(cols: Int, rows: Int) -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.ptyErrorAppLocked)
            ptyErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        let clampedCols = min(max(cols, 10), 500)
        let clampedRows = min(max(rows, 4), 200)
        ptyCols = clampedCols
        ptyRows = clampedRows

        guard ptyIsOpen else {
            let msg = a11y(.ptyErrorNotOpen)
            ptyErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"pty_not_open\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }

        let escSid = BrulionFFIBridge.jsonEscape(ptySessionId)
        let payload = "{\"op\":\"pty_resize\",\"sessionId\":\"\(escSid)\",\"cols\":\(clampedCols),\"rows\":\(clampedRows)}"
        let outcome = callHostEffect(effectKind: "host_pty_required", payloadJson: payload)
        guard outcome.isSuccess else {
            applyPtyFailure(outcome)
            return outcome
        }
        ptyErrorMessage = nil
        ptyStatusMessage = "PTY resized (\(clampedCols)×\(clampedRows))"
        return outcome
    }

    @discardableResult
    public func closePtySession() -> BrulionBoundaryOutcome {
        if appLocked {
            let msg = a11y(.ptyErrorAppLocked)
            ptyErrorMessage = msg
            return .failed(status: .rpcError, rawJson: "{\"ok\":false,\"code\":\"app_locked\",\"message\":\"\(BrulionFFIBridge.jsonEscape(msg))\"}")
        }
        guard !ptySessionId.isEmpty else {
            ptyState = .closed
            return .succeeded(json: "{\"closed\":true}")
        }
        let sid = ptySessionId
        let escSid = BrulionFFIBridge.jsonEscape(sid)
        let outcome = callHostEffect(
            effectKind: "host_pty_required",
            payloadJson: "{\"op\":\"pty_kill\",\"sessionId\":\"\(escSid)\"}"
        )
        ptySessionId = ""
        ptyState = .closed
        guard outcome.isSuccess else {
            applyPtyFailure(outcome)
            return outcome
        }
        ptyErrorMessage = nil
        switch locale {
        case .en: ptyStatusMessage = "PTY session closed."
        case .pl: ptyStatusMessage = "Sesja PTY zamknięta."
        case .de: ptyStatusMessage = "PTY-Sitzung geschlossen."
        }
        statusMessage = ptyStatusMessage
        return outcome
    }

    private func applyPtyFailure(_ outcome: BrulionBoundaryOutcome) {
        let raw = outcomeSummaryJson(outcome)
        let code = extractErrorCode(from: raw, fallback: outcome.summaryLabel)
        let rawMsg = BrulionJsonCodec.humanMessage(from: raw, fallback: "")
        let isUnavailable: Bool
        switch outcome {
        case .delegateRustFfi, .hostRuntimeRequired:
            isUnavailable = true
        default:
            isUnavailable = (code == "host_pty_required" || code == "delegate_rust_ffi" || code == "host_runtime_required")
        }
        let msg = BrulionWave2Errors.formatPtyError(
            code: isUnavailable ? "host_pty_required" : code,
            rawMessage: rawMsg,
            locale: locale
        )
        ptyState = isUnavailable ? .unavailable : .error
        ptyErrorMessage = msg
        ptyStatusMessage = ""
        statusMessage = msg
        announceVoiceOver(msg, highPriority: true)
    }

    private func appendPtyOutput(stream: String, text: String) {
        let normalized = text
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        for line in normalized.components(separatedBy: "\n") {
            if ptyOutputLines.count >= Self.maxPtyOutputLines {
                ptyOutputLines.removeFirst()
            }
            ptyOutputLines.append(BrulionPtyLine(seq: ptyNextSeq, stream: stream, text: line))
            ptyNextSeq += 1
        }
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
        appLocked = true
        scrubSensitiveWave1State()
        guard let bridge else {
            statusMessage = a11y(.announceAppLocked)
            announceVoiceOver(a11y(.announceAppLocked), highPriority: true)
            return
        }
        if isRustCryptoAttached {
            _ = callRpcOutcome(method: "lock.lock", paramsJson: "{}")
        }
        _ = try? bridge.uiActionRaw(actionJson: "{\"action\":\"lock_app\"}")
        refreshUiState()
        statusMessage = a11y(.announceAppLocked)
        announceVoiceOver(a11y(.announceAppLocked), highPriority: true)
    }

    private func scrubSensitiveWave1State() {
        // Wave 1 scrub
        collapsedBlockIds.removeAll()
        editingBlockIndex = nil
        blockEditDraft = ""
        activeBlockIndex = 0
        outlinerStatusError = nil
        pdfRenderedPage = nil
        pdfRenderError = nil
        // Wave 2 scrub (Canvas, Graph, Extension ViewTree, DrawingBoard, Code Diff, PTY)
        activeCanvasDocument = nil
        activeCanvasError = nil
        selectedCanvasNodeId = nil
        isCanvasDirty = false
        canvasLoadedHash = nil
        canvasStatusMessage = ""
        canvasSaveError = nil
        canvasViewport.reset()
        graphData = .empty
        graphLayoutNodes = []
        selectedGraphNodeId = nil
        graphViewport.reset()
        extensionViewTreeRoot = nil
        extensionViewFlatNodes = []
        extensionViewTitle = ""
        extensionViewInputs = [:]
        extensionViewToggles = [:]
        extensionViewStatusMessage = ""
        extensionViewErrorMessage = nil
        extensionRenderData = nil
        extensionRenderError = nil
        drawingStrokes = []
        drawingDocument.reset(backgroundHex: isDarkMode ? "#141417" : "#fcfcff")
        drawingTextInput = ""
        drawingExcalidrawBuffer = ""
        drawingSaveStatus = ""
        drawingErrorMessage = nil
        codeDiffFiles = []
        selectedCodeDiffFilePath = nil
        codeDiffStatusMessage = ""
        codeDiffErrorMessage = nil
        ptySessionId = ""
        ptyState = .closed
        ptyInputText = ""
        ptyOutputLines = []
        ptyStatusMessage = ""
        ptyErrorMessage = nil
        ptyNextSeq = 1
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
            canvasLoadedHash = nil
            selectedCanvasNodeId = nil
            isCanvasDirty = false
            canvasSaveError = nil
            canvasViewport.reset()
        case .loaded(let doc):
            activeCanvasDocument = doc
            activeCanvasError = nil
            selectedCanvasNodeId = nil
            isCanvasDirty = false
            canvasSaveError = nil
            canvasViewport.reset()
            if let canon = try? BrulionCanvasHelpers.serializeCanvasJson(doc) {
                canvasLoadedHash = BrulionBaseYamlHelper.fnv1a64Hex(canon)
            } else {
                canvasLoadedHash = BrulionBaseYamlHelper.fnv1a64Hex(rawJson)
            }
            canvasStatusMessage = "\(doc.nodes.count) nodes · \(doc.edges.count) edges"
        case .malformed(let msg):
            activeCanvasDocument = nil
            activeCanvasError = msg
            canvasLoadedHash = nil
            selectedCanvasNodeId = nil
            isCanvasDirty = false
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
            baseEditableRows = []
        case .loaded(let eval):
            activeBaseResult = eval
            activeBaseError = nil
            if !isBaseDirty {
                syncEditableRowsFromActiveBase()
            }
        case .malformed(let msg):
            activeBaseResult = nil
            activeBaseError = msg
            baseEditableRows = []
        }
    }

    public func applyGraphJson(_ raw: String) {
        graphJson = raw
        switch GraphDataModel.decode(from: raw) {
        case .empty:
            graphData = .empty
            graphLayoutNodes = []
            graphError = nil
        case .loaded(let model):
            graphData = model
            graphLayoutNodes = BrulionCanvasHelpers.computeGraphLayout(graph: model)
            graphViewport.reset()
            graphError = nil
        case .malformed(let msg):
            graphData = .empty
            graphLayoutNodes = []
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
            if summary.appLocked {
                scrubSensitiveWave1State()
            }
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
