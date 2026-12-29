import SwiftUI

/// Calendar range & due reminders view (`calendar`).
struct CalendarView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.calendarHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.calendar) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.calendarRefreshButton))
                    .accessibilityIdentifier("calendar.refreshButton")
            }
            ScrollView {
                Text(viewModel.calendarJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.calendarData))
            .accessibilityIdentifier("calendar.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Task management workspace (`tasks`).
struct TasksView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                TextField("New task...", text: $viewModel.newTaskText)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { viewModel.addTask() }
                    .accessibilityLabel(viewModel.a11y(.tasksNewField))
                    .accessibilityHint(viewModel.a11y(.hintEditorIme))
                    .accessibilityIdentifier("tasks.newField")
                Button("Add") { viewModel.addTask() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.tasksAddButton))
                    .accessibilityIdentifier("tasks.addButton")
                Button("Toggle Sample") { viewModel.toggleTask() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.tasksToggleButton))
                    .accessibilityIdentifier("tasks.toggleButton")
            }
            ScrollView {
                Text(viewModel.tasksJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.tasksList))
            .accessibilityIdentifier("tasks.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// FSRS flashcards review workspace (`flashcards`).
struct FlashcardsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.flashcardsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Load Due") { viewModel.loadDestinationData(.flashcards) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.flashcardsLoadDueButton))
                    .accessibilityIdentifier("flashcards.refreshButton")
            }
            ScrollView {
                Text(viewModel.flashcardsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.flashcardsList))
            .accessibilityIdentifier("flashcards.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Habit tracker view (`habits`).
struct HabitsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.habitsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.habits) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.habitsRefreshButton))
                    .accessibilityIdentifier("habits.refreshButton")
            }
            ScrollView {
                Text(viewModel.habitsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.habitsData))
            .accessibilityIdentifier("habits.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Gym & strength log view (`gym`).
struct GymView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.gymHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.gym) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.gymRefreshButton))
                    .accessibilityIdentifier("gym.refreshButton")
            }
            ScrollView {
                Text(viewModel.gymJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.gymData))
            .accessibilityIdentifier("gym.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Spatial canvas view (`canvas`) with shortcut into `DrawingBoard`.
struct CanvasView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.canvasHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Open DrawingBoard") { viewModel.openAuxiliary(.drawingBoard) }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.canvasOpenDrawingBoardButton))
                    .accessibilityHint(viewModel.a11y(.hintOpenAuxiliary))
                    .accessibilityIdentifier("canvas.openDrawingBoard")
                Button("Refresh") { viewModel.loadDestinationData(.canvas) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.canvasRefreshButton))
                    .accessibilityIdentifier("canvas.refreshButton")
            }
            ScrollView {
                Text(viewModel.canvasJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.canvasList))
            .accessibilityIdentifier("canvas.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Structured database/table view (`bases`).
struct BasesView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.basesHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.bases) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.basesRefreshButton))
                    .accessibilityIdentifier("bases.refreshButton")
            }
            ScrollView {
                Text(viewModel.basesJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.basesList))
            .accessibilityIdentifier("bases.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Knowledge graph view (`graph`) with live SwiftUI `Canvas` topology preview.
struct GraphView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.graphHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.graph) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.graphRefreshButton))
                    .accessibilityIdentifier("graph.refreshButton")
            }
            Canvas { context, size in
                let center = CGPoint(x: size.width / 2, y: size.height / 2)
                let radius = min(size.width, size.height) * 0.34
                let nodeCount = 5
                var nodes: [CGPoint] = [center]
                for i in 0..<nodeCount {
                    let angle = (Double(i) / Double(nodeCount)) * 2.0 * Double.pi
                    nodes.append(
                        CGPoint(
                            x: center.x + CGFloat(cos(angle)) * radius,
                            y: center.y + CGFloat(sin(angle)) * radius
                        )
                    )
                }
                for i in 1..<nodes.count {
                    var edge = Path()
                    edge.move(to: center)
                    edge.addLine(to: nodes[i])
                    context.stroke(edge, with: .color(viewModel.palette.border), lineWidth: 1.5)
                }
                for (idx, pt) in nodes.enumerated() {
                    let rect = CGRect(x: pt.x - 8, y: pt.y - 8, width: 16, height: 16)
                    context.fill(
                        Path(ellipseIn: rect),
                        with: .color(idx == 0 ? viewModel.palette.accent : viewModel.palette.info)
                    )
                }
            }
            .frame(height: 180)
            .background(viewModel.palette.bgPane)
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .accessibilityLabel(viewModel.a11y(.graphTopologyCanvas))
            .accessibilityIdentifier("graph.canvas")

            ScrollView {
                Text(viewModel.graphJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.graphData))
            .accessibilityIdentifier("graph.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
