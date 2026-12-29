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
                        Section(group.localizedTitle(for: viewModel.locale)) {
                            ForEach(DestinationKind.destinations(in: group)) { dest in
                                Label(viewModel.label(for: dest), systemImage: dest.systemImage)
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                                    .tag(dest)
                                    .accessibilityLabel(viewModel.label(for: dest))
                                    .accessibilityHint(viewModel.a11y(.hintOpenDestination))
                                    .accessibilityAddTraits(viewModel.selectedDestination == dest ? [.isSelected] : [])
                                    .accessibilityIdentifier(dest.accessibilityIdentifier)
                            }
                        }
                    }
                    Section(viewModel.a11y(.navToolsSection)) {
                        ForEach(AuxiliaryViewKind.allCases) { aux in
                            Button {
                                viewModel.openAuxiliary(aux)
                            } label: {
                                Label(aux.localizedTitle(for: viewModel.locale), systemImage: aux.systemImage)
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(aux.localizedTitle(for: viewModel.locale))
                            .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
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
                            .accessibilityLabel(viewModel.a11y(.sidebarQuickSearch))
                            .accessibilityHint(viewModel.a11y(.hintSubmitSearch))
                            .accessibilityIdentifier("sidebar.searchField")
                        ScrollView {
                            VaultFolderTreeView(
                                tree: viewModel.vaultTree,
                                activePageId: viewModel.activePageId,
                                locale: viewModel.locale,
                                palette: viewModel.palette
                            ) { path in
                                viewModel.openNote(path: path)
                            }
                        }
                        .accessibilityLabel(viewModel.a11y(.sidebarVaultTree))
                        .accessibilityIdentifier("sidebar.vaultTree")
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
                            Section(viewModel.a11y(.navAllDestinationsSection)) {
                                ForEach(DestinationKind.allCases) { dest in
                                    Button {
                                        viewModel.navigate(to: dest)
                                    } label: {
                                        Label(viewModel.label(for: dest), systemImage: dest.systemImage)
                                    }
                                    .accessibilityLabel(viewModel.label(for: dest))
                                    .accessibilityIdentifier("mobile.menu.\(dest.rawValue)")
                                }
                            }
                            Section(viewModel.a11y(.navAuxiliarySection)) {
                                ForEach(AuxiliaryViewKind.allCases) { aux in
                                    Button {
                                        viewModel.openAuxiliary(aux)
                                    } label: {
                                        Label(aux.localizedTitle(for: viewModel.locale), systemImage: aux.systemImage)
                                    }
                                    .accessibilityLabel(aux.localizedTitle(for: viewModel.locale))
                                    .accessibilityIdentifier("mobile.aux.\(aux.rawValue)")
                                }
                            }
                        } label: {
                            Image(systemName: "line.3.horizontal")
                                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                        }
                        .accessibilityLabel(viewModel.a11y(.navOpenMenu))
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
                .accessibilityAddTraits(active ? [.isSelected] : [])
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
        .accessibilityLabel(viewModel.a11y(.navBottomBar))
        .accessibilityIdentifier("mobile.bottomPill")
    }
    #endif

    private var workspaceContent: some View {
        VStack(spacing: 0) {
            RustTcbLockBanner(
                verified: viewModel.cryptoTcbVerified,
                appLocked: viewModel.appLocked,
                locale: viewModel.locale,
                palette: viewModel.palette
            )
            if let outcome = viewModel.lastHostBoundaryOutcome {
                HostBoundaryBanner(
                    outcome: outcome,
                    locale: viewModel.locale,
                    palette: viewModel.palette
                ) {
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
                .accessibilityLabel(viewModel.a11y(.toolbarCommandPalette))
                .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                .accessibilityIdentifier("toolbar.commandPalette")

                Button {
                    viewModel.saveActiveNote()
                } label: {
                    Label("Save", systemImage: "square.and.arrow.down")
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.toolbarSaveNote))
                .accessibilityHint(viewModel.a11y(.hintSaveNote))
                .accessibilityValue(viewModel.isDirty ? viewModel.a11y(.pageUnsavedValue) : viewModel.a11y(.pageSavedValue))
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
                .accessibilityLabel(viewModel.a11y(.toolbarToggleTheme))
                .accessibilityHint(viewModel.a11y(.hintToggleTheme))
                .accessibilityValue(viewModel.palette.surfaceName)
                .accessibilityIdentifier("toolbar.themeToggle")

                Button {
                    viewModel.toggleInspector()
                } label: {
                    Label("Inspector", systemImage: "sidebar.right")
                }
                .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.toolbarToggleInspector))
                .accessibilityValue(viewModel.showInspector ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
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
        .accessibilityElement(children: .combine)
        .accessibilityLabel(viewModel.a11y(.statusBarSummary))
        .accessibilityValue("\(viewModel.label(for: viewModel.selectedDestination)), \(viewModel.palette.surfaceName), \(viewModel.statusMessage)")
        .accessibilityIdentifier("shell.statusBar")
    }

    private var inspectorPane: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(viewModel.a11y(.inspectorTitle))
                .font(.headline)
                .foregroundStyle(viewModel.palette.fg)
                .accessibilityAddTraits(.isHeader)
            Text(viewModel.a11y(.inspectorUiState))
                .font(.caption.weight(.semibold))
                .foregroundStyle(viewModel.palette.fgMuted)
                .accessibilityAddTraits(.isHeader)
            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    LabeledContent("Vault", value: viewModel.uiStateSummary.activeVault.isEmpty ? viewModel.vaultPath : viewModel.uiStateSummary.activeVault)
                    LabeledContent("Destination", value: viewModel.label(for: viewModel.selectedDestination))
                    LabeledContent("Surface", value: viewModel.uiStateSummary.surface)
                    LabeledContent("Locale", value: viewModel.uiStateSummary.locale.uppercased())
                    LabeledContent("Active Page", value: viewModel.uiStateSummary.activePage ?? viewModel.activePageId)
                    LabeledContent("Focus Mode", value: viewModel.uiStateSummary.focusMode ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                    LabeledContent("App Locked", value: viewModel.uiStateSummary.appLocked ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                    LabeledContent("Window Holds", value: "\(viewModel.uiStateSummary.windowHoldCount)")
                    if !viewModel.uiStateSummary.dirtyPaths.isEmpty {
                        Text("Dirty: \(viewModel.uiStateSummary.dirtyPaths.joined(separator: ", "))")
                            .font(.caption2)
                            .foregroundStyle(viewModel.palette.warning)
                    }
                }
                .font(.caption)
                .foregroundStyle(viewModel.palette.fg)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityLabel(viewModel.a11y(.inspectorUiState))
            .accessibilityIdentifier("shell.inspector.uiState")
            Divider()
            Text(viewModel.a11y(.inspectorHostEvents))
                .font(.caption.weight(.semibold))
                .foregroundStyle(viewModel.palette.fgMuted)
                .accessibilityAddTraits(.isHeader)
            ScrollView {
                if viewModel.hostEvents.isEmpty {
                    Text(viewModel.a11y(.emptyStateNoItems))
                        .font(.caption)
                        .foregroundStyle(viewModel.palette.fgMuted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    LazyVStack(alignment: .leading, spacing: 6) {
                        ForEach(viewModel.hostEvents) { event in
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text("#\(event.seq)")
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(viewModel.palette.fgFaint)
                                    Text(event.kind)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(viewModel.palette.info)
                                }
                                if !event.summary.isEmpty {
                                    Text(event.summary)
                                        .font(.caption2)
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                        .lineLimit(2)
                                }
                            }
                            .padding(6)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(viewModel.palette.bgSunken)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.inspectorHostEvents))
            .accessibilityIdentifier("shell.inspector.hostEvents")
        }
        .padding(12)
        .frame(width: BrulionLayoutMetrics.inspectorWidth)
        .background(viewModel.palette.bgPane)
        .accessibilityLabel(viewModel.a11y(.inspectorTitle))
        .accessibilityIdentifier("shell.inspector")
    }

    private var commandPaletteSheet: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(viewModel.a11y(.paletteTitle))
                .font(.headline)
                .accessibilityAddTraits(.isHeader)
            TextField("Type a destination or tool...", text: $viewModel.commandPaletteQuery)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel(viewModel.a11y(.paletteSearchField))
                .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                .accessibilityIdentifier("palette.searchField")
            List {
                Section(viewModel.a11y(.navAllDestinationsSection)) {
                    ForEach(filteredDestinations) { dest in
                        Button {
                            viewModel.closeCommandPalette()
                            viewModel.navigate(to: dest)
                        } label: {
                            Label(viewModel.label(for: dest), systemImage: dest.systemImage)
                        }
                        .accessibilityLabel(viewModel.label(for: dest))
                        .accessibilityIdentifier("palette.dest.\(dest.rawValue)")
                    }
                }
                Section(viewModel.a11y(.navAuxiliarySection)) {
                    ForEach(filteredAuxiliaries) { aux in
                        Button {
                            viewModel.closeCommandPalette()
                            viewModel.openAuxiliary(aux)
                        } label: {
                            Label(aux.localizedTitle(for: viewModel.locale), systemImage: aux.systemImage)
                        }
                        .accessibilityLabel(aux.localizedTitle(for: viewModel.locale))
                        .accessibilityIdentifier("palette.aux.\(aux.rawValue)")
                    }
                }
            }
            .frame(minHeight: 260)
            HStack {
                Spacer()
                Button("Close") { viewModel.closeCommandPalette() }
                    .keyboardShortcut(.cancelAction)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.paletteCloseButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("palette.closeButton")
            }
        }
        .padding(16)
        .frame(minWidth: 380, minHeight: 380)
        .brulionEscapeDismiss { _ = viewModel.dismissActiveOverlay() }
        .accessibilityLabel(viewModel.a11y(.paletteTitle))
        .accessibilityIdentifier("palette.sheet")
    }

    private var quitConfirmationSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(viewModel.a11y(.quitTitle))
                .font(.title3.weight(.bold))
                .accessibilityAddTraits(.isHeader)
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
                .keyboardShortcut(.cancelAction)
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.quitStayButton))
                .accessibilityHint(viewModel.a11y(.hintDismissEscape))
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
                .accessibilityLabel(viewModel.a11y(.quitSaveAndQuitButton))
                .accessibilityIdentifier("quit.saveAndQuitButton")

                Button("Discard", role: .destructive) {
                    _ = viewModel.requestAppQuit(forceDiscard: true)
                    #if os(macOS)
                    onQuitResolved(true)
                    #endif
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.quitDiscardButton))
                .accessibilityIdentifier("quit.discardButton")
            }
        }
        .padding(20)
        .frame(minWidth: 360)
        .brulionEscapeDismiss {
            viewModel.showQuitConfirmation = false
            #if os(macOS)
            onQuitResolved(false)
            #endif
        }
        .accessibilityLabel(viewModel.a11y(.quitTitle))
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
