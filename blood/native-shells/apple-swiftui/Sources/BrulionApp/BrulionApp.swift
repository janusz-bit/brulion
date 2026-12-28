import SwiftUI

#if os(macOS)
import AppKit
#endif

/// Main root shell adapting cleanly between macOS (`NavigationSplitView` + Layer-0 statusbar)
/// and iOS (`NavigationStack` + safe-area bottom pill on compact width, split view on regular).
struct BrulionRootView: View {
    @ObservedObject var viewModel: BrulionViewModel
    var onQuitResolved: (Bool) -> Void = { _ in }
    #if os(iOS)
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    #endif

    var body: some View {
        Group {
            #if os(iOS)
            if horizontalSizeClass == .compact {
                phoneNavigationShell
            } else {
                splitWorkspaceShell
            }
            #else
            splitWorkspaceShell
            #endif
        }
        .background(viewModel.palette.bg)
        .preferredColorScheme(viewModel.isDarkMode ? .dark : .light)
        .sheet(item: $viewModel.activeAuxiliaryView) { aux in
            auxiliarySheet(for: aux)
                .frame(minWidth: 420, minHeight: 380)
        }
        .sheet(isPresented: $viewModel.showCommandPalette) {
            commandPaletteSheet
        }
        .sheet(isPresented: $viewModel.showQuitConfirmation) {
            quitConfirmationSheet
        }
    }

    private var splitWorkspaceShell: some View {
        VStack(spacing: 0) {
            NavigationSplitView {
                List(
                    selection: Binding<DestinationKind?>(
                        get: { viewModel.selectedDestination },
                        set: { dest in
                            if let dest {
                                viewModel.navigate(to: dest)
                            }
                        }
                    )
                ) {
                    ForEach(DestinationGroup.allCases) { group in
                        Section(group.title) {
                            ForEach(DestinationKind.destinations(in: group)) { dest in
                                Label(viewModel.label(for: dest), systemImage: dest.systemImage)
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                                    .tag(dest)
                                    .accessibilityLabel(viewModel.label(for: dest))
                                    .accessibilityIdentifier(dest.accessibilityIdentifier)
                            }
                        }
                    }
                    Section("Tools") {
                        ForEach(AuxiliaryViewKind.allCases) { aux in
                            Button {
                                viewModel.openAuxiliary(aux)
                            } label: {
                                Label(aux.title, systemImage: aux.systemImage)
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(aux.title)
                            .accessibilityIdentifier(aux.accessibilityIdentifier)
                        }
                    }
                }
                .navigationTitle("Brulion")
                .scrollContentBackground(.hidden)
                .background(viewModel.palette.bgRail)
            } content: {
                if viewModel.showSidebar && !viewModel.focusMode {
                    VStack(alignment: .leading, spacing: 10) {
                        TextField("Search notes...", text: $viewModel.searchQuery)
                            .textFieldStyle(.roundedBorder)
                            .onSubmit {
                                viewModel.navigate(to: .search)
                                viewModel.runSearch()
                            }
                            .accessibilityLabel("Sidebar quick search")
                            .accessibilityIdentifier("sidebar.searchField")
                        ScrollView {
                            Text(viewModel.treeJson)
                                .font(.caption.monospaced())
                                .foregroundStyle(viewModel.palette.fgMuted)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .textSelection(.enabled)
                        }
                        .accessibilityIdentifier("sidebar.treeJson")
                    }
                    .padding(12)
                    .frame(minWidth: BrulionLayoutMetrics.treeWidth)
                    .background(viewModel.palette.bgPane)
                }
            } detail: {
                HStack(spacing: 0) {
                    workspaceContent
                    if viewModel.showInspector && !viewModel.focusMode {
                        Divider()
                        inspectorPane
                    }
                }
            }

            if !viewModel.focusMode {
                desktopStatusBar
            }
        }
    }

    #if os(iOS)
    private var phoneNavigationShell: some View {
        NavigationStack {
            workspaceContent
                .navigationTitle(viewModel.label(for: viewModel.selectedDestination))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Menu {
                            Section("All Destinations") {
                                ForEach(DestinationKind.allCases) { dest in
                                    Button {
                                        viewModel.navigate(to: dest)
                                    } label: {
                                        Label(viewModel.label(for: dest), systemImage: dest.systemImage)
                                    }
                                    .accessibilityIdentifier("mobile.menu.\(dest.rawValue)")
                                }
                            }
                            Section("Auxiliary") {
                                ForEach(AuxiliaryViewKind.allCases) { aux in
                                    Button {
                                        viewModel.openAuxiliary(aux)
                                    } label: {
                                        Label(aux.title, systemImage: aux.systemImage)
                                    }
                                    .accessibilityIdentifier("mobile.aux.\(aux.rawValue)")
                                }
                            }
                        } label: {
                            Image(systemName: "line.3.horizontal")
                                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                        }
                        .accessibilityLabel("Open navigation menu")
                        .accessibilityIdentifier("mobile.menuButton")
                    }
                }
                .safeAreaInset(edge: .bottom) {
                    if !viewModel.focusMode {
                        phoneBottomPill
                    }
                }
        }
        .tint(viewModel.palette.accent)
    }

    private var phoneBottomPill: some View {
        HStack(spacing: 4) {
            ForEach(DestinationKind.primaryPhoneTabs) { dest in
                let active = viewModel.selectedDestination == dest
                Button {
                    viewModel.navigate(to: dest)
                } label: {
                    VStack(spacing: 2) {
                        Image(systemName: dest.systemImage)
                            .font(.system(size: 16, weight: active ? .semibold : .regular))
                        Text(viewModel.label(for: dest))
                            .font(.caption2)
                            .lineLimit(1)
                    }
                    .foregroundStyle(active ? viewModel.palette.accent : viewModel.palette.fgMuted)
                    .frame(maxWidth: .infinity, minHeight: BrulionLayoutMetrics.minTouchTarget)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(viewModel.label(for: dest))
                .accessibilityIdentifier("mobile.pill.\(dest.rawValue)")
            }
        }
        .padding(.horizontal, 10)
        .frame(height: BrulionLayoutMetrics.bottomPillHeight)
        .background(viewModel.palette.bgElevated)
        .clipShape(Capsule())
        .overlay(Capsule().stroke(viewModel.palette.border, lineWidth: 1))
        .padding(.horizontal, BrulionLayoutMetrics.bottomPillHorizontalMargin)
        .padding(.bottom, 6)
        .accessibilityIdentifier("mobile.bottomPill")
    }
    #endif

    private var workspaceContent: some View {
        VStack(spacing: 0) {
            RustTcbLockBanner(
                verified: viewModel.cryptoTcbVerified,
                appLocked: viewModel.appLocked,
                palette: viewModel.palette
            )
            if let outcome = viewModel.lastHostBoundaryOutcome {
                HostBoundaryBanner(outcome: outcome, palette: viewModel.palette) {
                    viewModel.lastHostBoundaryOutcome = nil
                }
            }
            destinationView(for: viewModel.selectedDestination)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .toolbar {
            ToolbarItemGroup {
                Button {
                    viewModel.openCommandPalette()
                } label: {
                    Label("Commands", systemImage: "command")
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel("Open command palette")
                .accessibilityIdentifier("toolbar.commandPalette")

                Button {
                    viewModel.saveActiveNote()
                } label: {
                    Label("Save", systemImage: "square.and.arrow.down")
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel("Save active note")
                .accessibilityIdentifier("toolbar.save")

                Button {
                    viewModel.setTheme(isDark: !viewModel.isDarkMode)
                } label: {
                    Label(
                        viewModel.isDarkMode ? "Papier 2" : "Nocny 2",
                        systemImage: viewModel.isDarkMode ? "sun.max" : "moon"
                    )
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel("Toggle Nocny 2 and Papier 2 theme")
                .accessibilityIdentifier("toolbar.themeToggle")

                Button {
                    viewModel.toggleInspector()
                } label: {
                    Label("Inspector", systemImage: "sidebar.right")
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel("Toggle inspector panel")
                .accessibilityIdentifier("toolbar.inspectorToggle")
            }
        }
    }

    @ViewBuilder
    private func destinationView(for destination: DestinationKind) -> some View {
        switch destination {
        case .journal:
            JournalView(viewModel: viewModel)
        case .calendar:
            CalendarView(viewModel: viewModel)
        case .tasks:
            TasksView(viewModel: viewModel)
        case .flashcards:
            FlashcardsView(viewModel: viewModel)
        case .habits:
            HabitsView(viewModel: viewModel)
        case .gym:
            GymView(viewModel: viewModel)
        case .canvas:
            CanvasView(viewModel: viewModel)
        case .bases:
            BasesView(viewModel: viewModel)
        case .allPages:
            AllPagesView(viewModel: viewModel)
        case .tags:
            TagsView(viewModel: viewModel)
        case .graph:
            GraphView(viewModel: viewModel)
        case .search:
            SearchView(viewModel: viewModel)
        case .attachments:
            AttachmentsView(viewModel: viewModel)
        case .agents:
            AgentsView(viewModel: viewModel)
        case .projects:
            ProjectsView(viewModel: viewModel)
        case .extensions:
            ExtensionsView(viewModel: viewModel)
        case .extension:
            ExtensionDetailView(viewModel: viewModel)
        case .settings:
            SettingsView(viewModel: viewModel)
        case .page:
            PageWorkspaceView(viewModel: viewModel)
        case .pdf:
            PdfViewerView(viewModel: viewModel)
        case .webViewer:
            WebViewerView(viewModel: viewModel)
        }
    }

    @ViewBuilder
    private func auxiliarySheet(for aux: AuxiliaryViewKind) -> some View {
        switch aux {
        case .startView:
            StartView(viewModel: viewModel)
        case .introView:
            IntroView(viewModel: viewModel)
        case .drawingBoard:
            DrawingBoard(viewModel: viewModel)
        case .scanView:
            ScanView(viewModel: viewModel)
        case .backupsView:
            BackupsView(viewModel: viewModel)
        case .logsView:
            LogsView(viewModel: viewModel)
        }
    }

    private var desktopStatusBar: some View {
        HStack(spacing: 12) {
            Text("Brulion SwiftUI · \(viewModel.label(for: viewModel.selectedDestination))")
            Text("Rev \(viewModel.persistenceRev)")
            Text("Holds \(viewModel.windowHoldCount)")
            Text(viewModel.locale.rawValue.uppercased())
            Text(viewModel.statusMessage)
                .lineLimit(1)
            Spacer()
            Text(viewModel.palette.surfaceName)
        }
        .font(.system(size: 11, design: .monospaced))
        .foregroundStyle(viewModel.palette.fgMuted)
        .padding(.horizontal, 12)
        .frame(height: BrulionLayoutMetrics.statusbarHeight)
        .background(viewModel.palette.bgRail)
        .accessibilityIdentifier("shell.statusBar")
    }

    private var inspectorPane: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Inspector")
                .font(.headline)
                .foregroundStyle(viewModel.palette.fg)
            Text("UI State")
                .font(.caption.weight(.semibold))
                .foregroundStyle(viewModel.palette.fgMuted)
            ScrollView {
                Text(viewModel.uiStateJson)
                    .font(.caption2.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            Divider()
            Text("Host Events")
                .font(.caption.weight(.semibold))
                .foregroundStyle(viewModel.palette.fgMuted)
            ScrollView {
                Text(viewModel.latestEventsJson)
                    .font(.caption2.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
        }
        .padding(12)
        .frame(width: BrulionLayoutMetrics.inspectorWidth)
        .background(viewModel.palette.bgPane)
        .accessibilityIdentifier("shell.inspector")
    }

    private var commandPaletteSheet: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Quick Switcher & Commands")
                .font(.headline)
            TextField("Type a destination or tool...", text: $viewModel.commandPaletteQuery)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel("Command palette filter")
                .accessibilityIdentifier("palette.searchField")
            List {
                Section("Destinations") {
                    ForEach(filteredDestinations) { dest in
                        Button {
                            viewModel.closeCommandPalette()
                            viewModel.navigate(to: dest)
                        } label: {
                            Label(viewModel.label(for: dest), systemImage: dest.systemImage)
                        }
                        .accessibilityIdentifier("palette.dest.\(dest.rawValue)")
                    }
                }
                Section("Auxiliary Views") {
                    ForEach(filteredAuxiliaries) { aux in
                        Button {
                            viewModel.closeCommandPalette()
                            viewModel.openAuxiliary(aux)
                        } label: {
                            Label(aux.title, systemImage: aux.systemImage)
                        }
                        .accessibilityIdentifier("palette.aux.\(aux.rawValue)")
                    }
                }
            }
            .frame(minHeight: 260)
            HStack {
                Spacer()
                Button("Close") { viewModel.closeCommandPalette() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
            }
        }
        .padding(16)
        .frame(minWidth: 380, minHeight: 380)
        .accessibilityIdentifier("palette.sheet")
    }

    private var quitConfirmationSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Unsaved Changes")
                .font(.title3.weight(.bold))
            Text("The following drafts or window holds block closing:")
                .font(.body)
                .foregroundStyle(viewModel.palette.fgMuted)
            ForEach(viewModel.pendingQuitDirtyPaths, id: \.self) { path in
                Text("• \(path)")
                    .font(.body.monospaced())
            }
            HStack(spacing: 12) {
                Button("Stay") {
                    viewModel.showQuitConfirmation = false
                    #if os(macOS)
                    onQuitResolved(false)
                    #endif
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityIdentifier("quit.stayButton")

                Button("Save & Quit") {
                    viewModel.saveActiveNote()
                    let decision = viewModel.requestAppQuit(forceDiscard: false)
                    #if os(macOS)
                    if case .allowed = decision {
                        onQuitResolved(true)
                    }
                    #else
                    _ = decision
                    #endif
                }
                .buttonStyle(.borderedProminent)
                .tint(viewModel.palette.accent)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityIdentifier("quit.saveAndQuitButton")

                Button("Discard", role: .destructive) {
                    _ = viewModel.requestAppQuit(forceDiscard: true)
                    #if os(macOS)
                    onQuitResolved(true)
                    #endif
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityIdentifier("quit.discardButton")
            }
        }
        .padding(20)
        .frame(minWidth: 360)
        .accessibilityIdentifier("quit.confirmationSheet")
    }

    private var filteredDestinations: [DestinationKind] {
        let q = viewModel.commandPaletteQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return DestinationKind.allCases }
        return DestinationKind.allCases.filter { dest in
            dest.rawValue.lowercased().contains(q)
                || dest.defaultTitle.lowercased().contains(q)
                || viewModel.label(for: dest).lowercased().contains(q)
        }
    }

    private var filteredAuxiliaries: [AuxiliaryViewKind] {
        let q = viewModel.commandPaletteQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !q.isEmpty else { return AuxiliaryViewKind.allCases }
        return AuxiliaryViewKind.allCases.filter { aux in
            aux.rawValue.lowercased().contains(q) || aux.title.lowercased().contains(q)
        }
    }
}

@main
struct BrulionApp: App {
    @StateObject private var viewModel = BrulionViewModel()
    #if os(macOS)
    @NSApplicationDelegateAdaptor(WindowQuitCoordinator.self) private var quitCoordinator
    #endif

    var body: some Scene {
        WindowGroup("Brulion") {
            #if os(macOS)
            BrulionRootView(viewModel: viewModel) { shouldTerminate in
                quitCoordinator.replyToPendingTerminate(shouldTerminate)
            }
            .onAppear {
                quitCoordinator.viewModel = viewModel
            }
            #else
            BrulionRootView(viewModel: viewModel)
            #endif
        }
        .commands {
            CommandMenu("Brulion") {
                Button("Command Palette") {
                    viewModel.openCommandPalette()
                }
                .keyboardShortcut("k", modifiers: [.command])

                Button("New Note") {
                    viewModel.createNewNote()
                }
                .keyboardShortcut("n", modifiers: [.command])

                Button("Save Note") {
                    viewModel.saveActiveNote()
                }
                .keyboardShortcut("s", modifiers: [.command])

                Button("Search") {
                    viewModel.navigate(to: .search)
                }
                .keyboardShortcut("f", modifiers: [.command, .shift])

                Button("Toggle Focus Mode") {
                    viewModel.toggleFocusMode()
                }
                .keyboardShortcut("l", modifiers: [.command, .shift])

                Button("Today's Journal") {
                    viewModel.openTodayJournal()
                }
                .keyboardShortcut("j", modifiers: [.command])

                Button("Toggle Nocny 2 / Papier 2") {
                    viewModel.setTheme(isDark: !viewModel.isDarkMode)
                }
                .keyboardShortcut("t", modifiers: [.command, .shift])
            }
        }
    }
}
