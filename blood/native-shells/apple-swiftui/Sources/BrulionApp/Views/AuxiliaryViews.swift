import SwiftUI

/// Auxiliary view 1: `StartView` — vault overview and quick launch actions.
struct StartView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(AuxiliaryViewKind.startView.localizedTitle(for: viewModel.locale))
                .font(.largeTitle.weight(.bold))
                .foregroundStyle(viewModel.palette.fg)
                .accessibilityAddTraits(.isHeader)
            Text("Active vault: \(viewModel.vaultPath)")
                .font(.subheadline.monospaced())
                .foregroundStyle(viewModel.palette.fgMuted)

            HStack(spacing: 12) {
                Button("Today's Journal") {
                    viewModel.closeAuxiliary()
                    viewModel.openTodayJournal()
                }
                .buttonStyle(.borderedProminent)
                .tint(viewModel.palette.accent)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxStartOpenJournalButton))
                .accessibilityIdentifier("StartView.openJournal")

                Button("New Polish Note") {
                    viewModel.createNewNote(
                        title: "Łódź",
                        content: "# Łódź\n\nZażółć gęślą jaźń — ąćęłńóśźż.\n"
                    )
                    viewModel.closeAuxiliary()
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxStartNewPolishNoteButton))
                .accessibilityIdentifier("StartView.newPolishNote")

                Button("Intro") {
                    viewModel.openAuxiliary(.introView)
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxStartOpenIntroButton))
                .accessibilityIdentifier("StartView.openIntro")
            }

            Divider()
            ScrollView {
                VaultFolderTreeView(
                    tree: viewModel.vaultTree,
                    activePageId: viewModel.activePageId,
                    locale: viewModel.locale,
                    palette: viewModel.palette
                ) { path in
                    viewModel.closeAuxiliary()
                    viewModel.openNote(path: path)
                }
            }
            .accessibilityLabel(viewModel.a11y(.auxStartVaultTree))
            .accessibilityIdentifier("StartView.vaultTree")
            Spacer()
            HStack {
                Spacer()
                Button("Close") { viewModel.closeAuxiliary() }
                    .keyboardShortcut(.cancelAction)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxCloseButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("StartView.close")
            }
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.startView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("StartView")
    }
}

/// Auxiliary view 2: `IntroView` — first-run onboarding walkthrough.
struct IntroView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(AuxiliaryViewKind.introView.localizedTitle(for: viewModel.locale))
                .font(.title.weight(.bold))
                .foregroundStyle(viewModel.palette.fg)
                .accessibilityAddTraits(.isHeader)

            VStack(alignment: .leading, spacing: 8) {
                Label("Offline-first Markdown with Polish UTF-8 support (ąćęłńóśźż).", systemImage: "doc.text")
                Label("Nocny 2 (#000000 / #ff7a66) & Papier 2 (#fbfcfd / #b8461c).", systemImage: "paintbrush")
                Label("E2EE & App Lock fail closed to audited Rust FFI (delegate_rust_ffi).", systemImage: "lock.shield")
                Label("Remote TLS and external runtimes report honest boundary status.", systemImage: "checkmark.shield")
            }
            .font(.body)
            .foregroundStyle(viewModel.palette.fg)

            HStack(spacing: 12) {
                Button("Nocny 2") { viewModel.setTheme(isDark: true) }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxIntroThemeDarkButton))
                    .accessibilityAddTraits(viewModel.isDarkMode ? [.isSelected] : [])
                    .accessibilityIdentifier("IntroView.themeDark")
                Button("Papier 2") { viewModel.setTheme(isDark: false) }
                    .buttonStyle(.bordered)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxIntroThemeLightButton))
                    .accessibilityAddTraits(!viewModel.isDarkMode ? [.isSelected] : [])
                    .accessibilityIdentifier("IntroView.themeLight")
            }

            Spacer()
            HStack {
                Spacer()
                Button("Get Started") { viewModel.closeAuxiliary() }
                    .keyboardShortcut(.cancelAction)
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxIntroGetStartedButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("IntroView.close")
            }
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.introView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("IntroView")
    }
}

/// Auxiliary view 3: `DrawingBoard` — freehand SwiftUI `Canvas` stroke board.
struct DrawingBoard: View {
    @ObservedObject var viewModel: BrulionViewModel
    @State private var currentPoints: [CGPoint] = []

    private let paletteSwatches: [UInt32] = [0xff7a66, 0x7fd1a8, 0x86b7ff, 0xb9a2ff, 0xededf0]

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 10) {
                Text(AuxiliaryViewKind.drawingBoard.localizedTitle(for: viewModel.locale))
                    .font(.headline)
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                ForEach(paletteSwatches, id: \.self) { hex in
                    let isSelected = viewModel.activeStrokeColorHex == hex
                    Button {
                        viewModel.activeStrokeColorHex = hex
                    } label: {
                        Circle()
                            .fill(Color(hex: hex))
                            .frame(width: 24, height: 24)
                            .overlay(
                                Circle()
                                    .stroke(
                                        isSelected ? viewModel.palette.fg : Color.clear,
                                        lineWidth: 2
                                    )
                            )
                    }
                    .buttonStyle(.plain)
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("\(AuxiliaryViewKind.drawingBoard.localizedTitle(for: viewModel.locale)) \(String(format: "#%06x", hex))")
                    .accessibilityValue(isSelected ? viewModel.a11y(.stateSelected) : "")
                    .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                    .accessibilityIdentifier("DrawingBoard.color.\(String(format: "%06x", hex))")
                }
                Spacer()
                Button("Undo") { viewModel.undoDrawingStroke() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingUndoButton))
                    .accessibilityIdentifier("DrawingBoard.undo")
                Button("Clear") { viewModel.clearDrawingStrokes() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingClearButton))
                    .accessibilityIdentifier("DrawingBoard.clear")
                Button("Save") { viewModel.saveDrawing() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingSaveButton))
                    .accessibilityIdentifier("DrawingBoard.save")
                Button("Close") { viewModel.closeAuxiliary() }
                    .keyboardShortcut(.cancelAction)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxCloseButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("DrawingBoard.close")
            }

            Canvas { context, _ in
                for stroke in viewModel.drawingStrokes {
                    drawStroke(points: stroke.points, colorHex: stroke.colorHex, width: stroke.lineWidth, in: &context)
                }
                if !currentPoints.isEmpty {
                    drawStroke(
                        points: currentPoints,
                        colorHex: viewModel.activeStrokeColorHex,
                        width: viewModel.activeStrokeWidth,
                        in: &context
                    )
                }
            }
            .frame(maxWidth: .infinity, minHeight: 280, maxHeight: .infinity)
            .background(viewModel.palette.bgPane)
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { value in
                        currentPoints.append(value.location)
                    }
                    .onEnded { _ in
                        if !currentPoints.isEmpty {
                            let stroke = DrawingStroke(
                                points: currentPoints,
                                colorHex: viewModel.activeStrokeColorHex,
                                lineWidth: viewModel.activeStrokeWidth
                            )
                            viewModel.addDrawingStroke(stroke)
                            currentPoints = []
                        }
                    }
            )
            .accessibilityLabel(viewModel.a11y(.auxDrawingCanvas))
            .accessibilityValue("\(viewModel.drawingStrokes.count)")
            .accessibilityIdentifier("DrawingBoard.canvas")

            HStack {
                Slider(value: $viewModel.activeStrokeWidth, in: 1...12)
                    .frame(maxWidth: 200)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingBrushWidthSlider))
                    .accessibilityValue("\(Int(viewModel.activeStrokeWidth.rounded()))")
                    .accessibilityIdentifier("DrawingBoard.widthSlider")
                Text("\(viewModel.drawingStrokes.count) strokes")
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                Spacer()
                if !viewModel.drawingSaveStatus.isEmpty {
                    Text(viewModel.drawingSaveStatus)
                        .font(.caption)
                        .foregroundStyle(viewModel.palette.fgMuted)
                }
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.drawingBoard.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("DrawingBoard")
    }

    private func drawStroke(points: [CGPoint], colorHex: UInt32, width: CGFloat, in context: inout GraphicsContext) {
        guard let first = points.first else { return }
        var path = Path()
        path.move(to: first)
        for pt in points.dropFirst() {
            path.addLine(to: pt)
        }
        context.stroke(
            path,
            with: .color(Color(hex: colorHex)),
            style: StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round)
        )
    }
}

/// Auxiliary view 4: `ScanView` — honest document scanner host boundary.
struct ScanView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(AuxiliaryViewKind.scanView.localizedTitle(for: viewModel.locale))
                .font(.title2.weight(.bold))
                .foregroundStyle(viewModel.palette.fg)
                .accessibilityAddTraits(.isHeader)
            Text("Document scanning invokes `docscan_to_pdf` on the host. When no native Vision/OCR runtime is attached, it fails closed with `host_runtime_required`.")
                .font(.body)
                .foregroundStyle(viewModel.palette.fgMuted)

            Button("Run Document Scan") {
                _ = viewModel.runDocumentScanToPdf()
            }
            .buttonStyle(.borderedProminent)
            .tint(viewModel.palette.accent)
            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
            .accessibilityLabel(viewModel.a11y(.auxScanRunButton))
            .accessibilityIdentifier("ScanView.runButton")

            if let outcome = viewModel.lastHostBoundaryOutcome {
                HostBoundaryBanner(
                    outcome: outcome,
                    locale: viewModel.locale,
                    palette: viewModel.palette
                ) {
                    viewModel.lastHostBoundaryOutcome = nil
                }
            }

            Spacer()
            HStack {
                Spacer()
                Button("Close") { viewModel.closeAuxiliary() }
                    .keyboardShortcut(.cancelAction)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxCloseButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("ScanView.close")
            }
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.scanView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("ScanView")
    }
}

/// Auxiliary view 5: `BackupsView` — live backup creation & listing.
struct BackupsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(AuxiliaryViewKind.backupsView.localizedTitle(for: viewModel.locale))
                    .font(.title2.weight(.bold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Create Backup") { viewModel.createBackup() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxBackupsCreateButton))
                    .accessibilityIdentifier("BackupsView.createButton")
                Button("Refresh") { viewModel.refreshBackups() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxBackupsRefreshButton))
                    .accessibilityIdentifier("BackupsView.refreshButton")
                Button("Close") { viewModel.closeAuxiliary() }
                    .keyboardShortcut(.cancelAction)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxCloseButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("BackupsView.close")
            }
            ScrollView {
                if let err = viewModel.backupsError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if viewModel.backups.isEmpty {
                    BrulionDomainStatusCard(icon: "externaldrive.badge.timemachine", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.backups) { backup in
                            HStack(spacing: 12) {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(backup.id)
                                        .font(.headline.monospaced())
                                        .foregroundStyle(viewModel.palette.fg)
                                    Text("\(backup.createdAt) · \(backup.noteCount) notes · \(backup.formattedSize)")
                                        .font(.caption.monospaced())
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                    if !backup.manifestChecksum.isEmpty {
                                        Text("SHA \(String(backup.manifestChecksum.prefix(12)))")
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(viewModel.palette.fgFaint)
                                    }
                                }
                                Spacer()
                                Button(viewModel.a11y(.backupsRestoreButton)) {
                                    viewModel.restoreBackup(id: backup.id)
                                }
                                .buttonStyle(.bordered)
                                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                                .accessibilityLabel("\(viewModel.a11y(.backupsRestoreButton)): \(backup.id)")
                                .accessibilityIdentifier("BackupsView.restore.\(backup.id)")
                            }
                            .padding(12)
                            .background(viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.auxBackupsList))
            .accessibilityIdentifier("BackupsView.list")
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.backupsView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("BackupsView")
    }
}

/// Auxiliary view 6: `LogsView` — filterable diagnostic host log viewer.
struct LogsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    private var filteredLogs: [DiagnosticLogItem] {
        let query = viewModel.logsSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let level = viewModel.logsLevelFilter.lowercased()
        return viewModel.diagnosticLogs.filter { entry in
            let levelOk = level == "all" || entry.level.lowercased() == level
            let queryOk = query.isEmpty
                || entry.message.lowercased().contains(query)
                || entry.source.lowercased().contains(query)
                || entry.level.lowercased().contains(query)
            return levelOk && queryOk
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(AuxiliaryViewKind.logsView.localizedTitle(for: viewModel.locale))
                    .font(.title2.weight(.bold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.fetchDiagnosticLogs() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxLogsRefreshButton))
                    .accessibilityIdentifier("LogsView.refreshButton")
                Button("Clear") { viewModel.clearDiagnosticLogs() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxLogsClearButton))
                    .accessibilityIdentifier("LogsView.clearButton")
                Button("Close") { viewModel.closeAuxiliary() }
                    .keyboardShortcut(.cancelAction)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxCloseButton))
                    .accessibilityHint(viewModel.a11y(.hintDismissEscape))
                    .accessibilityIdentifier("LogsView.close")
            }

            HStack(spacing: 10) {
                TextField("Filter logs...", text: $viewModel.logsSearchQuery)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(viewModel.a11y(.logsFilterField))
                    .accessibilityIdentifier("LogsView.filterField")
                Picker(viewModel.a11y(.logsLevelPicker), selection: $viewModel.logsLevelFilter) {
                    Text("All").tag("all")
                    Text("Info").tag("info")
                    Text("Warn").tag("warn")
                    Text("Error").tag("error")
                }
                .frame(maxWidth: 130)
                .accessibilityLabel(viewModel.a11y(.logsLevelPicker))
                .accessibilityIdentifier("LogsView.levelPicker")
            }

            ScrollView {
                if let err = viewModel.logsError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if filteredLogs.isEmpty {
                    BrulionDomainStatusCard(icon: "list.bullet.rectangle", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                } else {
                    LazyVStack(alignment: .leading, spacing: 6) {
                        ForEach(filteredLogs) { entry in
                            VStack(alignment: .leading, spacing: 3) {
                                HStack(spacing: 8) {
                                    Text("#\(entry.seq)")
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(viewModel.palette.fgFaint)
                                    Text(entry.level.uppercased())
                                        .font(.caption2.monospaced().weight(.semibold))
                                        .foregroundStyle(logLevelColor(entry.level))
                                    Text(entry.source)
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                    Spacer()
                                }
                                Text(entry.message)
                                    .font(.caption)
                                    .foregroundStyle(viewModel.palette.fg)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .padding(10)
                            .background(viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                            .accessibilityIdentifier("LogsView.entry.\(entry.seq)")
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.auxLogsOutput))
            .accessibilityIdentifier("LogsView.list")
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.logsView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("LogsView")
    }

    private func logLevelColor(_ level: String) -> Color {
        switch level.lowercased() {
        case "error": return viewModel.palette.danger
        case "warn", "warning": return viewModel.palette.warning
        default: return viewModel.palette.info
        }
    }
}
