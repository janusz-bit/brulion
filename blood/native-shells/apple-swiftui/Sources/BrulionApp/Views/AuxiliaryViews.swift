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
                Text(viewModel.treeJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityLabel(viewModel.a11y(.auxStartVaultTree))
            .accessibilityIdentifier("StartView.treeJson")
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
                Text(viewModel.backupsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.auxBackupsList))
            .accessibilityIdentifier("BackupsView.json")
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.backupsView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("BackupsView")
    }
}

/// Auxiliary view 6: `LogsView` — diagnostic host log viewer.
struct LogsView: View {
    @ObservedObject var viewModel: BrulionViewModel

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
            ScrollView {
                Text(viewModel.logsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.auxLogsOutput))
            .accessibilityIdentifier("LogsView.json")
        }
        .padding(20)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.logsView.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("LogsView")
    }
}
