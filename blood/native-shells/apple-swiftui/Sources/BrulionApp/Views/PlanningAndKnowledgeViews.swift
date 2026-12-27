import SwiftUI

/// Calendar range & due reminders view (`calendar`).
struct CalendarView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Calendar")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.calendar) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh calendar range")
                    .accessibilityIdentifier("calendar.refreshButton")
            }
            ScrollView {
                Text(viewModel.calendarJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                    .accessibilityLabel("New task text")
                    .accessibilityIdentifier("tasks.newField")
                Button("Add") { viewModel.addTask() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Add task")
                    .accessibilityIdentifier("tasks.addButton")
                Button("Toggle Sample") { viewModel.toggleTask() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Toggle sample task completion")
                    .accessibilityIdentifier("tasks.toggleButton")
            }
            ScrollView {
                Text(viewModel.tasksJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Flashcards (FSRS)")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Load Due") { viewModel.loadDestinationData(.flashcards) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Load due flashcards")
                    .accessibilityIdentifier("flashcards.refreshButton")
            }
            ScrollView {
                Text(viewModel.flashcardsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Habits")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.habits) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh habits summary")
                    .accessibilityIdentifier("habits.refreshButton")
            }
            ScrollView {
                Text(viewModel.habitsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Gym")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.gym) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh gym summary")
                    .accessibilityIdentifier("gym.refreshButton")
            }
            ScrollView {
                Text(viewModel.gymJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Canvas")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Open DrawingBoard") { viewModel.openAuxiliary(.drawingBoard) }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Open freehand drawing board")
                    .accessibilityIdentifier("canvas.openDrawingBoard")
                Button("Refresh") { viewModel.loadDestinationData(.canvas) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh canvas boards")
                    .accessibilityIdentifier("canvas.refreshButton")
            }
            ScrollView {
                Text(viewModel.canvasJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Bases")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.bases) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh bases")
                    .accessibilityIdentifier("bases.refreshButton")
            }
            ScrollView {
                Text(viewModel.basesJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Graph")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.graph) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh graph data")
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
            .accessibilityLabel("Knowledge graph topology preview")
            .accessibilityIdentifier("graph.canvas")

            ScrollView {
                Text(viewModel.graphJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityIdentifier("graph.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
