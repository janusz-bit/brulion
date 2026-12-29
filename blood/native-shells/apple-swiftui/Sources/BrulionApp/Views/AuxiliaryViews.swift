import Foundation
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

/// Auxiliary view 3: `DrawingBoard` — Excalidraw-compatible vector drawing board
/// supporting Select, Pen (Freedraw), Rectangle, Ellipse, Arrow, and Polish UTF-8 Text tools,
/// undo/redo, `.drawing.json` v1 persistence, and Excalidraw v2 round-trip.
struct DrawingBoard: View {
    @ObservedObject var viewModel: BrulionViewModel
    @State private var activeDragPoints: [CGPoint] = []
    @State private var dragStartPoint: CGPoint?
    @State private var dragCurrentPoint: CGPoint?
    @State private var lastMovePoint: CGPoint?

    private var strokeSwatches: [String] {
        viewModel.isDarkMode ? BrulionDrawingPalette.nocny2StrokeHexes : BrulionDrawingPalette.papier2StrokeHexes
    }

    var body: some View {
        VStack(spacing: 10) {
            HStack(spacing: 8) {
                Text(AuxiliaryViewKind.drawingBoard.localizedTitle(for: viewModel.locale))
                    .font(.headline)
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Undo") {
                    if !viewModel.drawingDocument.elements.isEmpty || viewModel.drawingDocument.canUndo {
                        _ = viewModel.drawingUndo()
                    } else {
                        viewModel.undoDrawingStroke()
                    }
                }
                .disabled(viewModel.appLocked || (!viewModel.drawingDocument.canUndo && viewModel.drawingStrokes.isEmpty))
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxDrawingUndoButton))
                .accessibilityIdentifier("DrawingBoard.undo")

                Button("Redo") { _ = viewModel.drawingRedo() }
                    .disabled(viewModel.appLocked || !viewModel.drawingDocument.canRedo)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingRedoButton))
                    .accessibilityIdentifier("DrawingBoard.redo")

                Button(role: .destructive) {
                    _ = viewModel.drawingDeleteSelected()
                } label: {
                    Image(systemName: "trash")
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                }
                .buttonStyle(.bordered)
                .disabled(viewModel.appLocked || viewModel.drawingDocument.selectedElementId == nil)
                .accessibilityLabel(viewModel.a11y(.auxDrawingDeleteSelectedButton))
                .accessibilityIdentifier("DrawingBoard.deleteSelected")

                Button("Clear") { viewModel.clearDrawingStrokes() }
                    .disabled(viewModel.appLocked)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingClearButton))
                    .accessibilityIdentifier("DrawingBoard.clear")

                Button("Save") { _ = viewModel.saveDrawingDocument() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .disabled(viewModel.appLocked)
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

            if viewModel.appLocked {
                BrulionDomainStatusCard(
                    icon: "lock.fill",
                    message: viewModel.a11y(.auxDrawingLockedRedacted),
                    isError: false,
                    palette: viewModel.palette
                )
                .accessibilityLabel(viewModel.a11y(.auxDrawingLockedRedacted))
                .accessibilityIdentifier("DrawingBoard.lockedCard")
                Spacer()
            } else {
                drawingToolAndPaletteBar
                drawingTextAndFileBar

                if let drawErr = viewModel.drawingErrorMessage {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle.fill",
                        message: drawErr,
                        isError: true,
                        palette: viewModel.palette
                    )
                    .accessibilityLabel(drawErr)
                    .accessibilityIdentifier("DrawingBoard.errorBanner")
                }

                drawingVectorCanvas
                drawingFooterBar
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
        .brulionEscapeDismiss { viewModel.closeAuxiliary() }
        .accessibilityLabel(AuxiliaryViewKind.drawingBoard.localizedTitle(for: viewModel.locale))
        .accessibilityIdentifier("DrawingBoard")
    }

    private var drawingToolAndPaletteBar: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(BrulionDrawingTool.allCases) { tool in
                    let isSelected = viewModel.drawingDocument.activeTool == tool
                    Button {
                        viewModel.setDrawingTool(tool)
                    } label: {
                        Image(systemName: tool.systemImage)
                            .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    }
                    .buttonStyle(.bordered)
                    .tint(isSelected ? viewModel.palette.accent : viewModel.palette.fgMuted)
                    .accessibilityLabel(toolAccessibilityLabel(tool))
                    .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                    .accessibilityIdentifier("DrawingBoard.tool.\(tool.rawValue)")
                }

                Divider().frame(height: 24)

                ForEach(strokeSwatches, id: \.self) { hex in
                    let isSelected = viewModel.drawingDocument.strokeColor.lowercased() == hex.lowercased()
                    let colorVal = BrulionDrawingPalette.parseHexUInt32(hex) ?? 0xff7a66
                    Button {
                        viewModel.setDrawingStrokeColor(hex)
                    } label: {
                        Circle()
                            .fill(Color(hex: colorVal))
                            .frame(width: 22, height: 22)
                            .overlay(
                                Circle()
                                    .stroke(isSelected ? viewModel.palette.fg : Color.clear, lineWidth: 2)
                            )
                    }
                    .buttonStyle(.plain)
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("\(AuxiliaryViewKind.drawingBoard.localizedTitle(for: viewModel.locale)) \(hex)")
                    .accessibilityValue(isSelected ? viewModel.a11y(.stateSelected) : "")
                    .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                    .accessibilityIdentifier("DrawingBoard.color.\(hex.dropFirst())")
                }
            }
        }
    }

    private var drawingTextAndFileBar: some View {
        VStack(spacing: 6) {
            HStack(spacing: 8) {
                TextField(viewModel.a11y(.auxDrawingTextField), text: $viewModel.drawingTextInput)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingTextField))
                    .accessibilityHint(viewModel.a11y(.hintEditorIme))
                    .accessibilityIdentifier("DrawingBoard.textField")

                Button(viewModel.a11y(.auxDrawingPlaceTextButton)) {
                    let label = viewModel.drawingTextInput.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !label.isEmpty else { return }
                    let yOff = 40.0 + Double(viewModel.drawingDocument.elements.count * 26)
                    if viewModel.drawingAddText(x: 40.0, y: yOff, text: label) != nil {
                        viewModel.drawingTextInput = ""
                    }
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxDrawingPlaceTextButton))
                .accessibilityIdentifier("DrawingBoard.placeText")
            }

            HStack(spacing: 8) {
                TextField(viewModel.a11y(.auxDrawingPathField), text: $viewModel.drawingFilePath)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled(true)
                    .accessibilityLabel(viewModel.a11y(.auxDrawingPathField))
                    .accessibilityIdentifier("DrawingBoard.pathField")

                Button(viewModel.a11y(.auxDrawingLoadButton)) {
                    _ = viewModel.loadDrawingDocument()
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxDrawingLoadButton))
                .accessibilityIdentifier("DrawingBoard.load")

                Button(viewModel.a11y(.auxDrawingExportExcalidrawButton)) {
                    _ = viewModel.exportDrawingExcalidrawV2()
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxDrawingExportExcalidrawButton))
                .accessibilityIdentifier("DrawingBoard.exportExcalidraw")

                Button(viewModel.a11y(.auxDrawingImportExcalidrawButton)) {
                    _ = viewModel.importDrawingJson(viewModel.drawingExcalidrawBuffer)
                }
                .buttonStyle(.bordered)
                .disabled(viewModel.drawingExcalidrawBuffer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.auxDrawingImportExcalidrawButton))
                .accessibilityIdentifier("DrawingBoard.importExcalidraw")
            }

            TextField(viewModel.a11y(.auxDrawingExcalidrawField), text: $viewModel.drawingExcalidrawBuffer)
                .textFieldStyle(.roundedBorder)
                .font(.caption.monospaced())
                .autocorrectionDisabled(true)
                .accessibilityLabel(viewModel.a11y(.auxDrawingExcalidrawField))
                .accessibilityIdentifier("DrawingBoard.excalidrawField")
        }
    }

    private var drawingVectorCanvas: some View {
        let doc = viewModel.drawingDocument
        let palette = viewModel.palette
        return Canvas { context, _ in
            for stroke in viewModel.drawingStrokes {
                drawLegacyStroke(points: stroke.points, colorHex: stroke.colorHex, width: stroke.lineWidth, in: &context)
            }
            for el in doc.elements {
                drawVectorElement(el, isSelected: doc.selectedElementId == el.id, palette: palette, in: &context)
            }
            drawActivePreview(doc: doc, in: &context)
        }
        .frame(maxWidth: .infinity, minHeight: 240, maxHeight: .infinity)
        .background(palette.bgPane)
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .gesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in
                    handleDragChanged(value)
                }
                .onEnded { value in
                    handleDragEnded(value)
                }
        )
        .accessibilityLabel(viewModel.a11y(.auxDrawingCanvas))
        .accessibilityValue("\(doc.elements.count + viewModel.drawingStrokes.count)")
        .accessibilityIdentifier("DrawingBoard.canvas")
    }

    private var drawingFooterBar: some View {
        HStack {
            Slider(
                value: Binding(
                    get: { viewModel.drawingDocument.strokeWidth },
                    set: { viewModel.setDrawingStrokeWidth($0) }
                ),
                in: 1...12
            )
            .frame(maxWidth: 180)
            .accessibilityLabel(viewModel.a11y(.auxDrawingBrushWidthSlider))
            .accessibilityValue("\(Int(viewModel.drawingDocument.strokeWidth.rounded()))")
            .accessibilityIdentifier("DrawingBoard.widthSlider")

            Text("\(viewModel.drawingDocument.elements.count) elements")
                .font(.caption.monospaced())
                .foregroundStyle(viewModel.palette.fgMuted)
            Spacer()
            if !viewModel.drawingSaveStatus.isEmpty {
                Text(viewModel.drawingSaveStatus)
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .lineLimit(1)
            }
        }
    }

    private func toolAccessibilityLabel(_ tool: BrulionDrawingTool) -> String {
        switch tool {
        case .select: return viewModel.a11y(.auxDrawingToolSelect)
        case .pen: return viewModel.a11y(.auxDrawingToolPen)
        case .rect: return viewModel.a11y(.auxDrawingToolRect)
        case .ellipse: return viewModel.a11y(.auxDrawingToolEllipse)
        case .arrow: return viewModel.a11y(.auxDrawingToolArrow)
        case .text: return viewModel.a11y(.auxDrawingToolText)
        }
    }

    private func handleDragChanged(_ value: DragGesture.Value) {
        switch viewModel.drawingDocument.activeTool {
        case .pen:
            activeDragPoints.append(value.location)
        case .rect, .ellipse, .arrow:
            if dragStartPoint == nil {
                dragStartPoint = value.startLocation
            }
            dragCurrentPoint = value.location
        case .select:
            if lastMovePoint == nil {
                _ = viewModel.drawingSelectElement(at: value.startLocation)
                lastMovePoint = value.startLocation
            } else if let prev = lastMovePoint, viewModel.drawingDocument.selectedElementId != nil {
                let dx = Double(value.location.x - prev.x)
                let dy = Double(value.location.y - prev.y)
                if abs(dx) >= 1.0 || abs(dy) >= 1.0 {
                    _ = viewModel.drawingMoveSelected(dx: dx, dy: dy)
                    lastMovePoint = value.location
                }
            }
        case .text:
            break
        }
    }

    private func handleDragEnded(_ value: DragGesture.Value) {
        switch viewModel.drawingDocument.activeTool {
        case .pen:
            if !activeDragPoints.isEmpty {
                _ = viewModel.drawingAddFreehandStroke(points: activeDragPoints)
                activeDragPoints = []
            }
        case .rect:
            if let start = dragStartPoint {
                let end = value.location
                _ = viewModel.drawingAddRect(
                    x: Double(start.x),
                    y: Double(start.y),
                    width: Double(end.x - start.x),
                    height: Double(end.y - start.y)
                )
            }
            dragStartPoint = nil
            dragCurrentPoint = nil
        case .ellipse:
            if let start = dragStartPoint {
                let end = value.location
                _ = viewModel.drawingAddEllipse(
                    x: Double(start.x),
                    y: Double(start.y),
                    width: Double(end.x - start.x),
                    height: Double(end.y - start.y)
                )
            }
            dragStartPoint = nil
            dragCurrentPoint = nil
        case .arrow:
            if let start = dragStartPoint {
                let end = value.location
                _ = viewModel.drawingAddArrow(
                    x1: Double(start.x),
                    y1: Double(start.y),
                    x2: Double(end.x),
                    y2: Double(end.y)
                )
            }
            dragStartPoint = nil
            dragCurrentPoint = nil
        case .select:
            if lastMovePoint == nil {
                _ = viewModel.drawingSelectElement(at: value.location)
            }
            lastMovePoint = nil
        case .text:
            let text = viewModel.drawingTextInput.trimmingCharacters(in: .whitespacesAndNewlines)
            let resolved = text.isEmpty ? "Text" : text
            _ = viewModel.drawingAddText(x: Double(value.location.x), y: Double(value.location.y), text: resolved)
            if !text.isEmpty {
                viewModel.drawingTextInput = ""
            }
        }
    }

    private func colorFromHexString(_ hex: String, fallback: Color) -> Color {
        if hex.lowercased() == "transparent" {
            return .clear
        }
        if let val = BrulionDrawingPalette.parseHexUInt32(hex) {
            return Color(hex: val)
        }
        return fallback
    }

    private func drawVectorElement(
        _ el: BrulionDrawingElement,
        isSelected: Bool,
        palette: BrulionPalette,
        in context: inout GraphicsContext
    ) {
        let strokeColor = colorFromHexString(el.strokeColor, fallback: palette.accent)
        let fillColor = colorFromHexString(el.backgroundColor, fallback: .clear)
        let style = StrokeStyle(lineWidth: CGFloat(el.strokeWidth), lineCap: .round, lineJoin: .round)
        let rect = CGRect(x: el.x, y: el.y, width: max(1.0, el.width), height: max(1.0, el.height))

        switch el.kind {
        case .freedraw:
            guard let first = el.points.first else { break }
            var path = Path()
            path.move(to: CGPoint(x: el.x + first.x, y: el.y + first.y))
            for pt in el.points.dropFirst() {
                path.addLine(to: CGPoint(x: el.x + pt.x, y: el.y + pt.y))
            }
            context.stroke(path, with: .color(strokeColor), style: style)

        case .rectangle:
            let path = Path(roundedRect: rect, cornerRadius: 4)
            if el.backgroundColor.lowercased() != "transparent" {
                context.fill(path, with: .color(fillColor))
            }
            context.stroke(path, with: .color(strokeColor), style: style)

        case .ellipse:
            let path = Path(ellipseIn: rect)
            if el.backgroundColor.lowercased() != "transparent" {
                context.fill(path, with: .color(fillColor))
            }
            context.stroke(path, with: .color(strokeColor), style: style)

        case .diamond:
            var path = Path()
            path.move(to: CGPoint(x: rect.midX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
            path.addLine(to: CGPoint(x: rect.midX, y: rect.maxY))
            path.addLine(to: CGPoint(x: rect.minX, y: rect.midY))
            path.closeSubpath()
            if el.backgroundColor.lowercased() != "transparent" {
                context.fill(path, with: .color(fillColor))
            }
            context.stroke(path, with: .color(strokeColor), style: style)

        case .line, .arrow:
            let p1 = el.points.first.map { CGPoint(x: el.x + $0.x, y: el.y + $0.y) }
                ?? CGPoint(x: el.x, y: el.y)
            let p2 = el.points.last.map { CGPoint(x: el.x + $0.x, y: el.y + $0.y) }
                ?? CGPoint(x: el.x + el.width, y: el.y + el.height)
            var path = Path()
            path.move(to: p1)
            path.addLine(to: p2)
            if el.kind == .arrow {
                let angle = atan2(p2.y - p1.y, p2.x - p1.x)
                let headLen: CGFloat = 12.0
                let wing1 = CGPoint(
                    x: p2.x - headLen * cos(angle - .pi / 6.0),
                    y: p2.y - headLen * sin(angle - .pi / 6.0)
                )
                let wing2 = CGPoint(
                    x: p2.x - headLen * cos(angle + .pi / 6.0),
                    y: p2.y - headLen * sin(angle + .pi / 6.0)
                )
                path.move(to: p2)
                path.addLine(to: wing1)
                path.move(to: p2)
                path.addLine(to: wing2)
            }
            context.stroke(path, with: .color(strokeColor), style: style)

        case .text:
            context.draw(
                Text(el.text).font(.body).foregroundColor(strokeColor),
                at: CGPoint(x: el.x, y: el.y),
                anchor: .topLeading
            )
        }

        if isSelected {
            let selRect = rect.insetBy(dx: -4, dy: -4)
            context.stroke(
                Path(selRect),
                with: .color(palette.focusRing),
                style: StrokeStyle(lineWidth: 1.5, dash: [4, 3])
            )
        }
    }

    private func drawActivePreview(doc: BrulionDrawingDocument, in context: inout GraphicsContext) {
        let previewColor = colorFromHexString(doc.strokeColor, fallback: viewModel.palette.accent)
        let style = StrokeStyle(lineWidth: CGFloat(doc.strokeWidth), lineCap: .round, lineJoin: .round)

        if !activeDragPoints.isEmpty, let first = activeDragPoints.first {
            var path = Path()
            path.move(to: first)
            for pt in activeDragPoints.dropFirst() {
                path.addLine(to: pt)
            }
            context.stroke(path, with: .color(previewColor), style: style)
        } else if let start = dragStartPoint, let current = dragCurrentPoint {
            let minX = min(start.x, current.x)
            let minY = min(start.y, current.y)
            let rect = CGRect(x: minX, y: minY, width: abs(current.x - start.x), height: abs(current.y - start.y))
            switch doc.activeTool {
            case .rect:
                context.stroke(Path(roundedRect: rect, cornerRadius: 4), with: .color(previewColor), style: style)
            case .ellipse:
                context.stroke(Path(ellipseIn: rect), with: .color(previewColor), style: style)
            case .arrow:
                var path = Path()
                path.move(to: start)
                path.addLine(to: current)
                context.stroke(path, with: .color(previewColor), style: style)
            default:
                break
            }
        }
    }

    private func drawLegacyStroke(points: [CGPoint], colorHex: UInt32, width: CGFloat, in context: inout GraphicsContext) {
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
