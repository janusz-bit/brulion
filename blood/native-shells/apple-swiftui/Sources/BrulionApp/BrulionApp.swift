import Observation
import SwiftUI

@Observable
final class BrulionShellStore {
    var selectedDestination: BrulionDestination = .notes
    var isDarkMode: Bool = true
    var showInspector: Bool = false
    var activePageId: String = "Welcome.md"
    var editorContent: String = ""
    var treeJson: String = "{}"
    var searchQuery: String = ""
    var searchResultsJson: String = "[]"
    var tasksJson: String = "[]"
    var latestEventsJson: String = "[]"
    var persistenceRev: UInt64 = 0
    var cryptoTcbVerified: Bool = false
    var statusMessage: String = "Initializing..."

    private var bridge: BrulionFFIBridge?

    var palette: BrulionPalette {
        isDarkMode ? .nocny2 : .papier2
    }

    init() {
        bootstrap()
    }

    func bootstrap() {
        do {
            let session = try BrulionFFIBridge.openMemory()
            self.bridge = session
            _ = try session.rpc(method: "vault.create", paramsJson: #"{"path":"/brulion-apple"}"#)
            let seed = "# Brulion SwiftUI\n\n- [ ] Verify Nocny 2 tokens\n- [ ] Keep E2EE in audited Rust FFI\n"
            _ = try session.rpc(
                method: "page.create",
                paramsJson: encodePageCreate(path: activePageId, content: seed)
            )
            editorContent = seed
            cryptoTcbVerified = session.verifyRustCryptoTcb()
            refreshMetadata()
            statusMessage = "Ready (ABI v\(BrulionFFIBridge.abiVersion()))"
        } catch {
            statusMessage = "Init failed: \(error.localizedDescription)"
        }
    }

    func saveActiveNote() {
        guard let bridge else { return }
        do {
            _ = try bridge.rpc(
                method: "page.write",
                paramsJson: encodePageWrite(pageId: activePageId, content: editorContent)
            )
            refreshMetadata()
            statusMessage = "Saved \(activePageId)"
        } catch {
            statusMessage = "Save error: \(error.localizedDescription)"
        }
    }

    func openTodayJournal() {
        guard let bridge else { return }
        selectedDestination = .journal
        do {
            let reply = try bridge.rpc(method: "journal.dayPage", paramsJson: #"{"date":"2026-12-26"}"#)
            editorContent = reply
            refreshMetadata()
            statusMessage = "Opened Journal"
        } catch {
            statusMessage = "Journal error: \(error.localizedDescription)"
        }
    }

    func runSearch() {
        guard let bridge else { return }
        let escaped = jsonEscape(searchQuery)
        do {
            searchResultsJson = try bridge.rpc(
                method: "search.query",
                paramsJson: "{\"query\":\"\(escaped)\"}"
            )
            statusMessage = "Search updated"
        } catch {
            statusMessage = "Search error: \(error.localizedDescription)"
        }
    }

    func toggleFirstTask() {
        guard let bridge else { return }
        let escaped = jsonEscape(activePageId)
        do {
            _ = try bridge.rpc(
                method: "tasks.toggle",
                paramsJson: "{\"pageId\":\"\(escaped)\",\"lineIdx\":2}"
            )
            refreshMetadata()
            statusMessage = "Toggled task"
        } catch {
            statusMessage = "Task error: \(error.localizedDescription)"
        }
    }

    func refreshMetadata() {
        guard let bridge else { return }
        if let tree = try? bridge.rpc(method: "tree.list", paramsJson: "{}") {
            treeJson = tree
        }
        if let tasks = try? bridge.rpc(method: "tasks.list", paramsJson: #"{"includeDone":true}"#) {
            tasksJson = tasks
        }
        if let events = try? bridge.pollEvents(), events != "[]" {
            latestEventsJson = events
        }
        if let rev = try? bridge.persistenceRev() {
            persistenceRev = rev
        }
    }

    private func jsonEscape(_ text: String) -> String {
        text
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
            .replacingOccurrences(of: "\n", with: "\\n")
            .replacingOccurrences(of: "\r", with: "\\r")
            .replacingOccurrences(of: "\t", with: "\\t")
    }

    private func encodePageCreate(path: String, content: String) -> String {
        "{\"path\":\"\(jsonEscape(path))\",\"content\":\"\(jsonEscape(content))\"}"
    }

    private func encodePageWrite(pageId: String, content: String) -> String {
        "{\"pageId\":\"\(jsonEscape(pageId))\",\"content\":\"\(jsonEscape(content))\"}"
    }
}

struct RustTcbLockBanner: View {
    let verified: Bool
    let palette: BrulionPalette

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: verified ? "lock.shield.fill" : "exclamationmark.shield.fill")
                .foregroundStyle(verified ? palette.success : palette.warning)
            Text(
                verified
                    ? "E2EE & App Lock routed fail-closed to audited Rust FFI (contracts/brulion_ffi.h)"
                    : "Crypto TCB verification pending — encrypted note operations stay locked"
            )
            .font(.caption)
            .foregroundStyle(palette.fg)
            Spacer()
        }
        .padding(.horizontal, 14)
        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
        .background((verified ? palette.success : palette.warning).opacity(0.14))
    }
}

struct BrulionRootView: View {
    @Bindable var store: BrulionShellStore
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    #endif

    var body: some View {
        Group {
            #if os(iOS)
            if horizontalSizeClass == .compact {
                phoneTabShell
            } else {
                desktopSplitShell
            }
            #else
            desktopSplitShell
            #endif
        }
        .background(store.palette.bg)
        .preferredColorScheme(store.isDarkMode ? .dark : .light)
    }

    private var desktopSplitShell: some View {
        VStack(spacing: 0) {
            NavigationSplitView {
                List(BrulionDestination.allCases, selection: $store.selectedDestination) { dest in
                    Label(dest.title, systemImage: dest.systemImage)
                        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .tag(dest)
                }
                .navigationTitle("Brulion")
                .scrollContentBackground(.hidden)
                .background(store.palette.bgRail)
            } content: {
                VStack(alignment: .leading, spacing: 10) {
                    TextField("Search notes...", text: $store.searchQuery)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { store.runSearch() }
                    ScrollView {
                        Text(store.treeJson)
                            .font(.caption.monospaced())
                            .foregroundStyle(store.palette.fgMuted)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                .padding(12)
                .frame(minWidth: BrulionLayoutMetrics.treeWidth)
                .background(store.palette.bgPane)
            } detail: {
                HStack(spacing: 0) {
                    detailWorkspace
                    if store.showInspector {
                        inspectorPane
                    }
                }
            }

            // Desktop Layer-0 Status Bar (26pt)
            HStack(spacing: 12) {
                Text("Brulion SwiftUI · \(store.selectedDestination.title)")
                Text("Rev \(store.persistenceRev)")
                Text(store.statusMessage)
                Spacer()
                Text(store.palette.surfaceName)
            }
            .font(.system(size: 11, design: .monospaced))
            .foregroundStyle(store.palette.fgMuted)
            .padding(.horizontal, 12)
            .frame(height: BrulionLayoutMetrics.statusbarHeight)
            .background(store.palette.bgRail)
        }
    }

    private var phoneTabShell: some View {
        TabView(selection: $store.selectedDestination) {
            detailWorkspace
                .tabItem { Label("Notes", systemImage: BrulionDestination.notes.systemImage) }
                .tag(BrulionDestination.notes)

            detailWorkspace
                .tabItem { Label("Journal", systemImage: BrulionDestination.journal.systemImage) }
                .tag(BrulionDestination.journal)

            tasksPane
                .tabItem { Label("Tasks", systemImage: BrulionDestination.tasks.systemImage) }
                .tag(BrulionDestination.tasks)

            searchPane
                .tabItem { Label("Search", systemImage: BrulionDestination.search.systemImage) }
                .tag(BrulionDestination.search)

            settingsPane
                .tabItem { Label("Settings", systemImage: BrulionDestination.settings.systemImage) }
                .tag(BrulionDestination.settings)
        }
        .tint(store.palette.accent)
    }

    private var detailWorkspace: some View {
        VStack(spacing: 0) {
            RustTcbLockBanner(verified: store.cryptoTcbVerified, palette: store.palette)
            switch store.selectedDestination {
            case .tasks:
                tasksPane
            case .search:
                searchPane
            case .settings:
                settingsPane
            default:
                TextEditor(text: $store.editorContent)
                    .font(.system(size: 16, design: .serif))
                    .foregroundStyle(store.palette.fg)
                    .scrollContentBackground(.hidden)
                    .background(store.palette.bg)
                    .padding(16)
            }
        }
        .toolbar {
            ToolbarItemGroup {
                Button("Save") { store.saveActiveNote() }
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                Button("Today") { store.openTodayJournal() }
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                Button(store.isDarkMode ? "Papier 2" : "Nocny 2") {
                    store.isDarkMode.toggle()
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                Button("Inspector") {
                    store.showInspector.toggle()
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
            }
        }
    }

    private var tasksPane: some View {
        VStack(alignment: .leading, spacing: 12) {
            Button("Toggle Sample Task") { store.toggleFirstTask() }
                .buttonStyle(.borderedProminent)
                .tint(store.palette.accent)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
            ScrollView {
                Text(store.tasksJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(store.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(16)
        .background(store.palette.bg)
    }

    private var searchPane: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                TextField("Full-text search...", text: $store.searchQuery)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { store.runSearch() }
                Button("Search") { store.runSearch() }
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
            }
            ScrollView {
                Text(store.searchResultsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(store.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(16)
        .background(store.palette.bg)
    }

    private var settingsPane: some View {
        Form {
            Toggle("Nocny 2 Dark Theme", isOn: $store.isDarkMode)
            LabeledContent("C-ABI Version", value: "\(BrulionFFIBridge.abiVersion())")
            LabeledContent("Persistence Rev", value: "\(store.persistenceRev)")
            LabeledContent("Crypto TCB", value: store.cryptoTcbVerified ? "Rust FFI Verified" : "Locked")
        }
        .scrollContentBackground(.hidden)
        .background(store.palette.bg)
    }

    private var inspectorPane: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Host Events")
                .font(.headline)
                .foregroundStyle(store.palette.fg)
            ScrollView {
                Text(store.latestEventsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(store.palette.fgMuted)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(12)
        .frame(width: BrulionLayoutMetrics.inspectorWidth)
        .background(store.palette.bgPane)
    }
}

@main
struct BrulionApp: App {
    @State private var store = BrulionShellStore()

    var body: some Scene {
        WindowGroup("Brulion") {
            BrulionRootView(store: store)
        }
        .commands {
            CommandMenu("Brulion") {
                Button("New Note") {
                    store.selectedDestination = .notes
                }
                .keyboardShortcut("n", modifiers: [.command])

                Button("Today's Journal") {
                    store.openTodayJournal()
                }
                .keyboardShortcut("j", modifiers: [.command])

                Button("Search") {
                    store.selectedDestination = .search
                }
                .keyboardShortcut("f", modifiers: [.command, .shift])

                Button("Toggle Nocny 2 / Papier 2") {
                    store.isDarkMode.toggle()
                }
                .keyboardShortcut("t", modifiers: [.command, .shift])
            }
        }
    }
}
