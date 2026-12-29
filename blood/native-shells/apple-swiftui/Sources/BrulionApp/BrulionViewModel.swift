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

    // MARK: - Live Backend Snapshots
    @Published public var treeJson: String = "{}"
    @Published public var allPagesJson: String = "[]"
    @Published public var searchResultsJson: String = "[]"
    @Published public var tasksJson: String = "[]"
    @Published public var calendarJson: String = "{}"
    @Published public var flashcardsJson: String = "[]"
    @Published public var habitsJson: String = "{}"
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

    public func loadDestinationData(_ destination: DestinationKind) {
        guard let bridge else { return }
        switch destination {
        case .page:
            _ = reloadActivePageIfClean()
        case .journal:
            openTodayJournal(date: journalDate)
        case .calendar:
            if let res = try? bridge.rpc(method: "calendar.range", paramsJson: "{\"start\":\"2026-12-01\",\"end\":\"2026-12-31\"}") {
                calendarJson = res
            }
        case .tasks:
            if let res = try? bridge.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}") {
                tasksJson = res
            }
        case .flashcards:
            if let res = try? bridge.rpc(method: "flashcards.due", paramsJson: "{}") {
                flashcardsJson = res
            }
        case .habits:
            if let res = try? bridge.rpc(method: "habits.summary", paramsJson: "{}") {
                habitsJson = res
            }
        case .gym:
            if let res = try? bridge.rpc(method: "gym.summary", paramsJson: "{}") {
                gymJson = res
            }
        case .canvas:
            if let res = try? bridge.rpc(method: "canvas.list", paramsJson: "{}") {
                canvasJson = res
            }
        case .bases:
            if let res = try? bridge.rpc(method: "bases.list", paramsJson: "{}") {
                basesJson = res
            }
        case .allPages:
            if let res = try? bridge.rpc(method: "pages.listMeta", paramsJson: "{}") {
                allPagesJson = res
            }
        case .tags:
            if let res = try? bridge.rpc(method: "tags.list", paramsJson: "{}") {
                tagsJson = res
            }
        case .graph:
            if let res = try? bridge.rpc(method: "graph.data", paramsJson: "{}") {
                graphJson = res
            }
        case .search:
            if !searchQuery.isEmpty {
                runSearch()
            }
        case .attachments:
            if let res = try? bridge.rpc(method: "attachments.list", paramsJson: "{}") {
                attachmentsJson = res
            }
        case .agents:
            if let res = try? bridge.rpc(method: "agents.list", paramsJson: "{}") {
                agentsJson = res
            }
        case .projects:
            if let res = try? bridge.rpc(method: "projects.list", paramsJson: "{}") {
                projectsJson = res
            }
        case .extensions:
            if let res = try? bridge.rpc(method: "extensions.list", paramsJson: "{}") {
                extensionsJson = res
            }
        case .extension:
            let outcome = callRpcOutcome(method: "extensions.sandboxRenderView", paramsJson: "{\"id\":\"example\"}")
            extensionViewJson = outcomeSummaryJson(outcome)
        case .settings:
            if let res = try? bridge.rpc(method: "settings.get", paramsJson: "{}") {
                settingsJson = res
            }
        case .pdf:
            let outcome = callHost(command: "pdf_inspect", paramsJson: "{\"path\":\"Sample.pdf\"}")
            pdfStatusJson = outcomeSummaryJson(outcome)
        case .webViewer:
            let outcome = callHost(command: "webpicture_download", paramsJson: "{\"url\":\"https://example.com\"}")
            webViewerStatusJson = outcomeSummaryJson(outcome)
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
            searchResultsJson = try bridge.rpc(
                method: "search.query",
                paramsJson: "{\"query\":\"\(escaped)\"}"
            )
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

    public func refreshIoFormats() {
        guard let bridge else { return }
        if let res = try? bridge.rpc(method: "io.formats", paramsJson: "{}") {
            ioFormatsJson = res
        }
    }

    public func refreshBackups() {
        guard let bridge else { return }
        if let res = try? bridge.rpc(method: "backups.list", paramsJson: "{}") {
            backupsJson = res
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
            vimOutputJson = reply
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
        vimOutputJson = "{}"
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
        logsJson = outcomeSummaryJson(outcome)
    }

    public func clearDiagnosticLogs() {
        _ = callHost(command: "diag_clear_logs", paramsJson: "{}")
        fetchDiagnosticLogs()
    }

    public func fetchRemindersStatus() {
        let outcome = callHost(command: "reminders_status", paramsJson: "{}")
        remindersStatusJson = outcomeSummaryJson(outcome)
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
        agentStreamJson = reply
        return reply
    }

    @discardableResult
    public func agentAppendDelta(threadId: String? = nil, delta: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(delta)
        let json = "{\"action\":\"agent_stream_delta\",\"thread_id\":\"\(tid)\",\"delta\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        agentStreamJson = reply
        return reply
    }

    @discardableResult
    public func agentEnqueue(threadId: String? = nil, prompt: String) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(prompt)
        let json = "{\"action\":\"agent_stream_queue\",\"thread_id\":\"\(tid)\",\"prompt\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        agentStreamJson = reply
        return reply
    }

    @discardableResult
    public func agentCancelTurn(threadId: String? = nil) -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let json = "{\"action\":\"agent_stream_cancel\",\"thread_id\":\"\(tid)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        agentStreamJson = reply
        return reply
    }

    @discardableResult
    public func agentFinishTurn(threadId: String? = nil, error: String = "") -> String {
        guard let bridge else { return "{\"ok\":false,\"error_code\":\"no_session\"}" }
        let tid = BrulionFFIBridge.jsonEscape(threadId ?? agentThreadId)
        let esc = BrulionFFIBridge.jsonEscape(error)
        let json = "{\"action\":\"agent_stream_finish\",\"thread_id\":\"\(tid)\",\"error\":\"\(esc)\"}"
        let reply = (try? bridge.uiActionRaw(actionJson: json))?.json ?? "{\"ok\":false}"
        agentStreamJson = reply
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
        uiStateJson = raw
        if let data = raw.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        {
            if let locked = obj["app_locked"] as? Bool {
                appLocked = locked
            }
            if let holds = obj["window_hold_count"] as? Int {
                windowHoldCount = holds
            } else if let holds = obj["window_hold_count"] as? NSNumber {
                windowHoldCount = holds.intValue
            }
            if let fm = obj["focus_mode"] as? Bool {
                focusMode = fm
            }
        }
    }

    public func refreshMetadata() {
        guard let bridge else { return }
        if let tree = try? bridge.rpc(method: "tree.list", paramsJson: "{}") {
            treeJson = tree
        }
        if let tasks = try? bridge.rpc(method: "tasks.list", paramsJson: "{\"includeDone\":true}") {
            tasksJson = tasks
        }
        if let events = try? bridge.pollEvents(), events != "[]" {
            latestEventsJson = events
        }
        if let rev = try? bridge.persistenceRev() {
            persistenceRev = rev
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
