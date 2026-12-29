import CoreGraphics
import Foundation

/// Sidebar grouping for Brulion's 21 canonical destinations.
public enum DestinationGroup: String, CaseIterable, Identifiable, Sendable {
    case workspace
    case planning
    case knowledge
    case codeAndTools

    public var id: String { rawValue }

    public var title: String {
        localizedTitle(for: .en)
    }

    public func localizedTitle(for locale: BrulionLocale) -> String {
        switch (self, locale) {
        case (.workspace, .en): return "Workspace"
        case (.workspace, .pl): return "Obszar roboczy"
        case (.workspace, .de): return "Arbeitsbereich"
        case (.planning, .en): return "Planning"
        case (.planning, .pl): return "Planowanie"
        case (.planning, .de): return "Planung"
        case (.knowledge, .en): return "Knowledge"
        case (.knowledge, .pl): return "Wiedza"
        case (.knowledge, .de): return "Wissen"
        case (.codeAndTools, .en): return "Code & Tools"
        case (.codeAndTools, .pl): return "Kod i narzędzia"
        case (.codeAndTools, .de): return "Code & Werkzeuge"
        }
    }
}

/// All 21 canonical Brulion `DestinationKind` views matching `blood/packages/brulion_ui_state/store.blood`
/// and `tests/android/mobile-surface-manifest.json`.
public enum DestinationKind: String, CaseIterable, Identifiable, Sendable {
    case journal
    case calendar
    case tasks
    case flashcards
    case habits
    case gym
    case canvas
    case bases
    case allPages
    case tags
    case graph
    case search
    case attachments
    case agents
    case projects
    case extensions
    case `extension`
    case settings
    case page
    case pdf
    case webViewer

    public var id: String { rawValue }

    /// Canonical `i18n.blood` key for the destination label.
    public var i18nKey: String {
        switch self {
        case .journal: return "nav.journal"
        case .calendar: return "nav.calendar"
        case .tasks: return "nav.tasks"
        case .flashcards: return "nav.flashcards"
        case .habits: return "nav.habits"
        case .gym: return "nav.gym"
        case .canvas: return "nav.canvas"
        case .bases: return "nav.bases"
        case .allPages: return "nav.all_pages"
        case .tags: return "nav.tags"
        case .graph: return "nav.graph"
        case .search: return "nav.search"
        case .attachments: return "nav.attachments"
        case .agents: return "nav.agents"
        case .projects: return "nav.projects"
        case .extensions: return "nav.extensions"
        case .extension: return "nav.extension"
        case .settings: return "nav.settings"
        case .page: return "nav.page"
        case .pdf: return "nav.pdf"
        case .webViewer: return "nav.web_viewer"
        }
    }

    public var defaultTitle: String {
        switch self {
        case .journal: return "Journal"
        case .calendar: return "Calendar"
        case .tasks: return "Tasks"
        case .flashcards: return "Flashcards"
        case .habits: return "Habits"
        case .gym: return "Gym"
        case .canvas: return "Canvas"
        case .bases: return "Bases"
        case .allPages: return "All Pages"
        case .tags: return "Tags"
        case .graph: return "Graph"
        case .search: return "Search"
        case .attachments: return "Attachments"
        case .agents: return "Agents"
        case .projects: return "Projects"
        case .extensions: return "Extensions"
        case .extension: return "Extension"
        case .settings: return "Settings"
        case .page: return "Page"
        case .pdf: return "PDF"
        case .webViewer: return "Web Viewer"
        }
    }

    public var systemImage: String {
        switch self {
        case .journal: return "book.closed"
        case .calendar: return "calendar"
        case .tasks: return "checkmark.circle"
        case .flashcards: return "rectangle.on.rectangle"
        case .habits: return "flame"
        case .gym: return "figure.strengthtraining.traditional"
        case .canvas: return "scribble.variable"
        case .bases: return "tablecells"
        case .allPages: return "doc.on.doc"
        case .tags: return "tag"
        case .graph: return "point.3.connected.trianglepath.dotted"
        case .search: return "magnifyingglass"
        case .attachments: return "paperclip"
        case .agents: return "sparkles"
        case .projects: return "folder"
        case .extensions: return "puzzlepiece.extension"
        case .extension: return "shippingbox"
        case .settings: return "gearshape"
        case .page: return "doc.text"
        case .pdf: return "doc.richtext"
        case .webViewer: return "globe"
        }
    }

    public var group: DestinationGroup {
        switch self {
        case .page, .journal, .allPages, .search:
            return .workspace
        case .calendar, .tasks, .habits, .flashcards, .gym:
            return .planning
        case .canvas, .bases, .tags, .graph, .attachments, .pdf, .webViewer:
            return .knowledge
        case .agents, .projects, .extensions, .extension, .settings:
            return .codeAndTools
        }
    }

    public var accessibilityIdentifier: String {
        "nav.\(rawValue)"
    }

    /// Primary RPC or host command invoked when opening this destination.
    public var backingMethod: String {
        switch self {
        case .journal: return "journal.dayPage"
        case .calendar: return "calendar.range"
        case .tasks: return "tasks.list"
        case .flashcards: return "flashcards.due"
        case .habits: return "habits.summary"
        case .gym: return "gym.summary"
        case .canvas: return "canvas.list"
        case .bases: return "bases.list"
        case .allPages: return "pages.listMeta"
        case .tags: return "tags.list"
        case .graph: return "graph.data"
        case .search: return "search.query"
        case .attachments: return "attachments.list"
        case .agents: return "agents.list"
        case .projects: return "projects.list"
        case .extensions: return "extensions.list"
        case .extension: return "extensions.sandboxRenderView"
        case .settings: return "settings.get"
        case .page: return "page.read"
        case .pdf: return "pdf_inspect"
        case .webViewer: return "webpicture_download"
        }
    }

    /// Five compact bottom-pill destinations used on iOS phone widths.
    public static let primaryPhoneTabs: [DestinationKind] = [
        .page, .journal, .tasks, .search, .settings,
    ]

    public static func destinations(in group: DestinationGroup) -> [DestinationKind] {
        allCases.filter { $0.group == group }
    }
}

/// All 6 canonical auxiliary views/sheets matching Brulion's native shell contract.
public enum AuxiliaryViewKind: String, CaseIterable, Identifiable, Sendable {
    case startView = "StartView"
    case introView = "IntroView"
    case drawingBoard = "DrawingBoard"
    case scanView = "ScanView"
    case backupsView = "BackupsView"
    case logsView = "LogsView"

    public var id: String { rawValue }

    public var title: String {
        localizedTitle(for: .en)
    }

    public func localizedTitle(for locale: BrulionLocale) -> String {
        switch (self, locale) {
        case (.startView, .en): return "Start"
        case (.startView, .pl): return "Start"
        case (.startView, .de): return "Start"
        case (.introView, .en): return "Introduction"
        case (.introView, .pl): return "Wprowadzenie"
        case (.introView, .de): return "Einführung"
        case (.drawingBoard, .en): return "Drawing Board"
        case (.drawingBoard, .pl): return "Tablica rysunkowa"
        case (.drawingBoard, .de): return "Zeichenfläche"
        case (.scanView, .en): return "Scan Document"
        case (.scanView, .pl): return "Skanuj dokument"
        case (.scanView, .de): return "Dokument scannen"
        case (.backupsView, .en): return "Backups"
        case (.backupsView, .pl): return "Kopie zapasowe"
        case (.backupsView, .de): return "Sicherungen"
        case (.logsView, .en): return "Diagnostic Logs"
        case (.logsView, .pl): return "Dziennik diagnostyczny"
        case (.logsView, .de): return "Diagnoseprotokolle"
        }
    }

    public var systemImage: String {
        switch self {
        case .startView: return "house"
        case .introView: return "hand.wave"
        case .drawingBoard: return "pencil.and.outline"
        case .scanView: return "doc.viewfinder"
        case .backupsView: return "externaldrive.badge.timemachine"
        case .logsView: return "list.bullet.rectangle"
        }
    }

    public var accessibilityIdentifier: String {
        "aux.\(rawValue)"
    }

    public var backingOperation: String {
        switch self {
        case .startView: return "vault.status"
        case .introView: return "app.bootstrap"
        case .drawingBoard: return "drawing.save"
        case .scanView: return "docscan_to_pdf"
        case .backupsView: return "backups.list"
        case .logsView: return "diag_get_logs"
        }
    }
}

/// All 20 canonical `SettingsSectionId` sections shared across Brulion clients.
public enum SettingsSectionId: String, CaseIterable, Identifiable, Sendable {
    case appearance
    case editor
    case layout
    case shortcuts
    case language
    case vault
    case sync
    case ai
    case media
    case security
    case reminders
    case backups
    case system
    case about
    case integrations
    case automation
    case io
    case publish
    case extensions
    case android

    public var id: String { rawValue }

    public var title: String {
        localizedTitle(for: .en)
    }

    public func localizedTitle(for locale: BrulionLocale) -> String {
        switch (self, locale) {
        case (.appearance, .en): return "Appearance"
        case (.appearance, .pl): return "Wygląd"
        case (.appearance, .de): return "Aussehen"
        case (.editor, .en): return "Editor"
        case (.editor, .pl): return "Edytor"
        case (.editor, .de): return "Editor"
        case (.layout, .en): return "Layout"
        case (.layout, .pl): return "Układ"
        case (.layout, .de): return "Layout"
        case (.shortcuts, .en): return "Shortcuts"
        case (.shortcuts, .pl): return "Skróty"
        case (.shortcuts, .de): return "Tastenkürzel"
        case (.language, .en): return "Language"
        case (.language, .pl): return "Język"
        case (.language, .de): return "Sprache"
        case (.vault, .en): return "Vault"
        case (.vault, .pl): return "Notatnik"
        case (.vault, .de): return "Notizbuch"
        case (.sync, .en): return "Sync"
        case (.sync, .pl): return "Synchronizacja"
        case (.sync, .de): return "Synchronisation"
        case (.ai, .en): return "AI"
        case (.ai, .pl): return "AI"
        case (.ai, .de): return "KI"
        case (.media, .en): return "Media"
        case (.media, .pl): return "Media"
        case (.media, .de): return "Medien"
        case (.security, .en): return "Security"
        case (.security, .pl): return "Bezpieczeństwo"
        case (.security, .de): return "Sicherheit"
        case (.reminders, .en): return "Reminders"
        case (.reminders, .pl): return "Przypomnienia"
        case (.reminders, .de): return "Erinnerungen"
        case (.backups, .en): return "Backups"
        case (.backups, .pl): return "Kopie zapasowe"
        case (.backups, .de): return "Sicherungen"
        case (.system, .en): return "System"
        case (.system, .pl): return "System"
        case (.system, .de): return "System"
        case (.about, .en): return "About"
        case (.about, .pl): return "O aplikacji"
        case (.about, .de): return "Über"
        case (.integrations, .en): return "Integrations"
        case (.integrations, .pl): return "Integracje"
        case (.integrations, .de): return "Integrationen"
        case (.automation, .en): return "Automation"
        case (.automation, .pl): return "Automatyzacja"
        case (.automation, .de): return "Automatisierung"
        case (.io, .en): return "Import & Export"
        case (.io, .pl): return "Import i eksport"
        case (.io, .de): return "Import & Export"
        case (.publish, .en): return "Publish"
        case (.publish, .pl): return "Publikacja"
        case (.publish, .de): return "Veröffentlichen"
        case (.extensions, .en): return "Extensions"
        case (.extensions, .pl): return "Rozszerzenia"
        case (.extensions, .de): return "Erweiterungen"
        case (.android, .en): return "Android"
        case (.android, .pl): return "Android"
        case (.android, .de): return "Android"
        }
    }

    public var systemImage: String {
        switch self {
        case .appearance: return "paintbrush"
        case .editor: return "textformat"
        case .layout: return "sidebar.squares.leading"
        case .shortcuts: return "command"
        case .language: return "globe"
        case .vault: return "archivebox"
        case .sync: return "arrow.triangle.2.circlepath"
        case .ai: return "cpu"
        case .media: return "photo.on.rectangle"
        case .security: return "lock.shield"
        case .reminders: return "bell.badge"
        case .backups: return "clock.arrow.circlepath"
        case .system: return "gearshape.2"
        case .about: return "info.circle"
        case .integrations: return "link"
        case .automation: return "bolt"
        case .io: return "square.and.arrow.up.on.square"
        case .publish: return "paperplane"
        case .extensions: return "puzzlepiece.extension"
        case .android: return "smartphone"
        }
    }

    public var isAndroidOnly: Bool {
        self == .android
    }

    public var platformSupportNote: String? {
        if self == .android {
            return "Android-only section: exact alarms, WorkManager schedules, Android home widgets, and FLAG_SECURE controls are unavailable on macOS and iOS."
        }
        return nil
    }

    public var accessibilityIdentifier: String {
        "settings.\(rawValue)"
    }
}

/// Freehand stroke recorded inside `DrawingBoard`.
public struct DrawingStroke: Identifiable, Sendable, Equatable {
    public let id: UUID
    public var points: [CGPoint]
    public var colorHex: UInt32
    public var lineWidth: CGFloat

    public init(id: UUID = UUID(), points: [CGPoint], colorHex: UInt32 = 0xff7a66, lineWidth: CGFloat = 3.0) {
        self.id = id
        self.points = points
        self.colorHex = colorHex
        self.lineWidth = lineWidth
    }
}

/// Outcome of a close/quit negotiation backed by Blood's `WindowQuitCoordinator`.
public enum QuitDecision: Sendable, Equatable {
    case allowed
    case needsConfirmation(dirtyPaths: [String])
    case failed(reason: String)

    /// Parses a Blood `ui_action` JSON reply for `window_request_close` or `request_quit`.
    public static func parse(replyJson: String) -> QuitDecision {
        if replyJson.contains("\"NeedsConfirmation\"") || replyJson.contains("NeedsConfirmation") {
            let paths = extractDirtyPaths(from: replyJson)
            return .needsConfirmation(dirtyPaths: paths)
        }
        if replyJson.contains("\"Allowed\"") || replyJson.contains("Allowed") {
            return .allowed
        }
        return .failed(reason: replyJson)
    }

    private static func extractDirtyPaths(from raw: String) -> [String] {
        guard let data = raw.data(using: .utf8),
              let outer = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return []
        }
        if let resultStr = outer["result_json"] as? String,
           let innerData = resultStr.data(using: .utf8),
           let inner = try? JSONSerialization.jsonObject(with: innerData) as? [String: Any],
           let variant = inner["NeedsConfirmation"] as? [String: Any],
           let dirty = variant["dirty_paths"] as? [String]
        {
            return dirty
        }
        if let variant = outer["NeedsConfirmation"] as? [String: Any],
           let dirty = variant["dirty_paths"] as? [String]
        {
            return dirty
        }
        return []
    }
}

/// Reminder preview honoring Blood's locked-app redaction invariant.
public struct ReminderDisplayItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let body: String
    public let dueEpochSec: UInt64
    public let redacted: Bool

    public init(id: String, title: String, body: String, dueEpochSec: UInt64, redacted: Bool) {
        self.id = id
        self.title = title
        self.body = body
        self.dueEpochSec = dueEpochSec
        self.redacted = redacted
    }

    public static func redactedIfLocked(
        id: String,
        title: String,
        body: String,
        dueEpochSec: UInt64,
        appLocked: Bool
    ) -> ReminderDisplayItem {
        if appLocked {
            return ReminderDisplayItem(
                id: id,
                title: "Locked",
                body: "",
                dueEpochSec: dueEpochSec,
                redacted: true
            )
        }
        return ReminderDisplayItem(
            id: id,
            title: title,
            body: body,
            dueEpochSec: dueEpochSec,
            redacted: false
        )
    }
}
