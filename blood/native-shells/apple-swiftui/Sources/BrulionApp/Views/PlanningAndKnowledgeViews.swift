import Foundation
import SwiftUI

/// Calendar range & due entries view (`calendar`).
struct CalendarView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text(viewModel.a11y(.calendarHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                TextField("Start", text: $viewModel.calendarStartDate)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled(true)
                    .frame(maxWidth: 120)
                    .accessibilityLabel(viewModel.a11y(.calendarStartField))
                    .accessibilityIdentifier("calendar.startField")
                TextField("End", text: $viewModel.calendarEndDate)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled(true)
                    .frame(maxWidth: 120)
                    .accessibilityLabel(viewModel.a11y(.calendarEndField))
                    .accessibilityIdentifier("calendar.endField")
                Button("Refresh") { viewModel.loadDestinationData(.calendar) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.calendarRefreshButton))
                    .accessibilityIdentifier("calendar.refreshButton")
            }

            ScrollView {
                if let err = viewModel.calendarError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if viewModel.calendarItems.isEmpty {
                    BrulionDomainStatusCard(
                        icon: "calendar",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.calendarItems) { item in
                            Button {
                                if item.kind == "journal" && !item.date.isEmpty {
                                    viewModel.openTodayJournal(date: item.date)
                                } else if !item.path.isEmpty {
                                    viewModel.openNote(path: item.path)
                                }
                            } label: {
                                HStack(spacing: 10) {
                                    Image(systemName: calendarIcon(for: item.kind))
                                        .foregroundStyle(calendarTint(for: item.kind))
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(item.title.isEmpty ? item.path : item.title)
                                            .font(.subheadline.weight(.medium))
                                            .foregroundStyle(viewModel.palette.fg)
                                        Text(item.path)
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(viewModel.palette.fgFaint)
                                    }
                                    Spacer()
                                    Text(item.date)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(viewModel.palette.bgElevated)
                                        .clipShape(Capsule())
                                }
                                .padding(12)
                                .background(viewModel.palette.bgPane)
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                            }
                            .buttonStyle(.plain)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel("\(item.date) \(item.kind): \(item.title)")
                            .accessibilityIdentifier("calendar.item.\(item.id)")
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.calendarData))
            .accessibilityIdentifier("calendar.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }

    private func calendarIcon(for kind: String) -> String {
        switch kind.lowercased() {
        case "journal": return "book.closed"
        case "task": return "checkmark.circle"
        case "alarm": return "alarm"
        default: return "bell"
        }
    }

    private func calendarTint(for kind: String) -> Color {
        switch kind.lowercased() {
        case "journal": return viewModel.palette.accent
        case "task": return viewModel.palette.info
        case "alarm": return viewModel.palette.danger
        default: return viewModel.palette.warning
        }
    }
}

/// Interactive task management workspace (`tasks`) wired directly to `tasks.toggle` & `tasks.add`.
struct TasksView: View {
    @ObservedObject var viewModel: BrulionViewModel

    private var filteredTasks: [TaskItem] {
        if viewModel.showCompletedTasks {
            return viewModel.tasks
        }
        return viewModel.tasks.filter { !$0.isDone }
    }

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
                Toggle(viewModel.a11y(.filterAll), isOn: $viewModel.showCompletedTasks)
                    .toggleStyle(.button)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.filterAll))
                    .accessibilityValue(viewModel.showCompletedTasks ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                    .accessibilityIdentifier("tasks.filterCompletedToggle")
            }

            ScrollView {
                if let err = viewModel.tasksError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if filteredTasks.isEmpty {
                    BrulionDomainStatusCard(
                        icon: "checkmark.circle",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(filteredTasks) { task in
                            TaskRowCard(
                                task: task,
                                viewModel: viewModel
                            )
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.tasksList))
            .accessibilityIdentifier("tasks.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

private struct TaskRowCard: View {
    let task: TaskItem
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        HStack(spacing: 10) {
            Button {
                viewModel.toggleTask(pageId: task.path, lineIdx: task.lineIdx)
            } label: {
                Image(systemName: task.isDone ? "checkmark.circle.fill" : "circle")
                    .font(.title3)
                    .foregroundStyle(task.isDone ? viewModel.palette.success : viewModel.palette.accent)
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(viewModel.a11y(.tasksToggleItem)): \(task.text)")
            .accessibilityValue(task.isDone ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
            .accessibilityIdentifier("tasks.toggle.\(task.id)")

            Button {
                viewModel.openNote(path: task.path)
            } label: {
                VStack(alignment: .leading, spacing: 3) {
                    Text(task.text)
                        .font(.body)
                        .strikethrough(task.isDone)
                        .foregroundStyle(task.isDone ? viewModel.palette.fgMuted : viewModel.palette.fg)
                    HStack(spacing: 8) {
                        Text("\(task.path):\(task.lineIdx + 1)")
                            .font(.caption2.monospaced())
                            .foregroundStyle(viewModel.palette.fgFaint)
                        if task.priority != "None" && !task.priority.isEmpty {
                            Text(task.priority)
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(viewModel.palette.warning)
                        }
                        if let due = task.dueDate {
                            Text(due)
                                .font(.caption2.monospaced())
                                .foregroundStyle(viewModel.palette.accent)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(viewModel.palette.accent.opacity(0.14))
                                .clipShape(Capsule())
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(task.path)")
            .accessibilityIdentifier("tasks.open.\(task.id)")
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(viewModel.palette.bgPane)
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

/// Interactive FSRS flashcards review workspace (`flashcards`).
struct FlashcardsView: View {
    @ObservedObject var viewModel: BrulionViewModel
    @State private var showAnswer: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.flashcardsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Text("\(viewModel.dueFlashcards.count)")
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.accent)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(viewModel.palette.bgElevated)
                    .clipShape(Capsule())
                Button("Load Due") {
                    showAnswer = false
                    viewModel.loadDestinationData(.flashcards)
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.flashcardsLoadDueButton))
                .accessibilityIdentifier("flashcards.refreshButton")
            }

            ScrollView {
                if let err = viewModel.flashcardsError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if let current = viewModel.dueFlashcards.first {
                    VStack(alignment: .leading, spacing: 14) {
                        HStack(spacing: 8) {
                            Text(current.deck)
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(viewModel.palette.agent)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .background(viewModel.palette.agent.opacity(0.14))
                                .clipShape(Capsule())
                            Text(current.state)
                                .font(.caption2.monospaced())
                                .foregroundStyle(viewModel.palette.fgMuted)
                            Spacer()
                            if !current.path.isEmpty {
                                Button(current.path) {
                                    viewModel.openNote(path: current.path)
                                }
                                .buttonStyle(.borderless)
                                .font(.caption.monospaced())
                                .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(current.path)")
                                .accessibilityIdentifier("flashcards.openSource")
                            }
                        }

                        Text(current.question)
                            .font(.title3.weight(.medium))
                            .foregroundStyle(viewModel.palette.fg)
                            .frame(maxWidth: .infinity, alignment: .leading)

                        if showAnswer {
                            Divider()
                            Text(current.answer)
                                .font(.body)
                                .foregroundStyle(viewModel.palette.success)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .accessibilityIdentifier("flashcards.answerText")

                            HStack(spacing: 8) {
                                gradeButton(title: viewModel.a11y(.flashcardsGradeAgain), grade: "Again", tint: viewModel.palette.danger, cardId: current.id)
                                gradeButton(title: viewModel.a11y(.flashcardsGradeHard), grade: "Hard", tint: viewModel.palette.warning, cardId: current.id)
                                gradeButton(title: viewModel.a11y(.flashcardsGradeGood), grade: "Good", tint: viewModel.palette.accent, cardId: current.id)
                                gradeButton(title: viewModel.a11y(.flashcardsGradeEasy), grade: "Easy", tint: viewModel.palette.success, cardId: current.id)
                            }
                        } else {
                            Button(viewModel.a11y(.flashcardsRevealAnswer)) {
                                showAnswer = true
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(viewModel.palette.accent)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel(viewModel.a11y(.flashcardsRevealAnswer))
                            .accessibilityIdentifier("flashcards.revealButton")
                        }
                    }
                    .padding(16)
                    .background(viewModel.palette.bgPane)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                } else {
                    BrulionDomainStatusCard(
                        icon: "rectangle.on.rectangle",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                }
            }
            .accessibilityLabel(viewModel.a11y(.flashcardsList))
            .accessibilityIdentifier("flashcards.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }

    private func gradeButton(title: String, grade: String, tint: Color, cardId: String) -> some View {
        Button(title) {
            showAnswer = false
            viewModel.reviewFlashcard(cardId: cardId, grade: grade)
        }
        .buttonStyle(.borderedProminent)
        .tint(tint)
        .frame(maxWidth: .infinity, minHeight: BrulionLayoutMetrics.minTouchTarget)
        .accessibilityLabel(title)
        .accessibilityIdentifier("flashcards.grade.\(grade.lowercased())")
    }
}

/// Interactive habit tracker view (`habits`).
struct HabitsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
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

            HStack(spacing: 10) {
                TextField("New habit...", text: $viewModel.newHabitName)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { viewModel.createHabit() }
                    .accessibilityLabel(viewModel.a11y(.habitsNewNameField))
                    .accessibilityHint(viewModel.a11y(.hintEditorIme))
                    .accessibilityIdentifier("habits.newNameField")
                Button(viewModel.a11y(.habitsAddButton)) { viewModel.createHabit() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.habitsAddButton))
                    .accessibilityIdentifier("habits.addButton")
            }

            ScrollView {
                if let err = viewModel.habitsError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if viewModel.habits.isEmpty {
                    BrulionDomainStatusCard(
                        icon: "flame",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.habits) { habit in
                            HStack(spacing: 12) {
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(habit.name)
                                        .font(.headline)
                                        .foregroundStyle(viewModel.palette.fg)
                                    Text("\(habit.schedule) · \(habit.totalChecks) total · best \(habit.longestStreak)")
                                        .font(.caption.monospaced())
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                }
                                Spacer()
                                Label("\(habit.currentStreak)", systemImage: "flame.fill")
                                    .font(.subheadline.monospaced().weight(.semibold))
                                    .foregroundStyle(habit.currentStreak > 0 ? viewModel.palette.accent : viewModel.palette.fgFaint)
                                Button {
                                    viewModel.toggleHabit(name: habit.name)
                                } label: {
                                    Image(systemName: habit.currentStreak > 0 ? "checkmark.circle.fill" : "circle")
                                        .font(.title3)
                                        .foregroundStyle(habit.currentStreak > 0 ? viewModel.palette.success : viewModel.palette.accent)
                                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("\(viewModel.a11y(.habitsToggleTodayButton)): \(habit.name)")
                                .accessibilityIdentifier("habits.toggle.\(habit.name)")
                            }
                            .padding(12)
                            .background(viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.habitsData))
            .accessibilityIdentifier("habits.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Interactive gym & strength log view (`gym`).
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

            gymSetForm

            ScrollView {
                if let err = viewModel.gymError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else {
                    VStack(alignment: .leading, spacing: 12) {
                        gymMetricsRow
                        gymRecordsSection
                        gymVolumeSection
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.gymData))
            .accessibilityIdentifier("gym.summary")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }

    private var gymSetForm: some View {
        HStack(spacing: 8) {
            TextField("Exercise...", text: $viewModel.gymExerciseInput)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel(viewModel.a11y(.gymExerciseField))
                .accessibilityIdentifier("gym.exerciseField")
            TextField("kg", text: $viewModel.gymWeightInput)
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: 68)
                .accessibilityLabel(viewModel.a11y(.gymWeightField))
                .accessibilityIdentifier("gym.weightField")
            TextField("Sets", text: $viewModel.gymSetsInput)
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: 52)
                .accessibilityLabel(viewModel.a11y(.gymSetsField))
                .accessibilityIdentifier("gym.setsField")
            TextField("Reps", text: $viewModel.gymRepsInput)
                .textFieldStyle(.roundedBorder)
                .frame(maxWidth: 52)
                .accessibilityLabel(viewModel.a11y(.gymRepsField))
                .accessibilityIdentifier("gym.repsField")
            Button(viewModel.a11y(.gymLogSetButton)) { viewModel.logGymSet() }
                .buttonStyle(.borderedProminent)
                .tint(viewModel.palette.accent)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.gymLogSetButton))
                .accessibilityIdentifier("gym.logSetButton")
        }
    }

    private var gymMetricsRow: some View {
        HStack(spacing: 10) {
            metricTile(title: "Sessions", value: "\(viewModel.gymSummary.sessionCount)")
            metricTile(title: "Tonnage", value: String(format: "%.0f kg", viewModel.gymSummary.totalTonnageKg))
            if let latest = viewModel.gymSummary.latestWeightKg {
                metricTile(title: "Bodyweight", value: String(format: "%.1f kg", latest))
            }
        }
    }

    @ViewBuilder
    private var gymRecordsSection: some View {
        if !viewModel.gymSummary.personalRecords.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("Personal Records")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .accessibilityAddTraits(.isHeader)
                ForEach(viewModel.gymSummary.personalRecords) { pr in
                    HStack {
                        Text(pr.exerciseName)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(viewModel.palette.fg)
                        Spacer()
                        Text(String(format: "%.1f kg · e1RM %.1f kg", pr.maxWeightKg, pr.maxE1rmKg))
                            .font(.caption.monospaced())
                            .foregroundStyle(viewModel.palette.accent)
                    }
                    .padding(10)
                    .background(viewModel.palette.bgPane)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }
            }
        }
    }

    @ViewBuilder
    private var gymVolumeSection: some View {
        if !viewModel.gymSummary.muscleVolume.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("Weekly Muscle Volume")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .accessibilityAddTraits(.isHeader)
                ForEach(viewModel.gymSummary.muscleVolume) { vol in
                    HStack {
                        Text("\(vol.muscle) (\(vol.weekLabel))")
                            .font(.subheadline)
                            .foregroundStyle(viewModel.palette.fg)
                        Spacer()
                        Text(String(format: "%.1f sets · %.0f kg", vol.effectiveSets, vol.tonnageKg))
                            .font(.caption.monospaced())
                            .foregroundStyle(viewModel.palette.fgMuted)
                    }
                    .padding(10)
                    .background(viewModel.palette.bgPane)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }
            }
        }
    }

    private func metricTile(title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.caption)
                .foregroundStyle(viewModel.palette.fgMuted)
            Text(value)
                .font(.title3.monospaced().weight(.semibold))
                .foregroundStyle(viewModel.palette.fg)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(viewModel.palette.bgPane)
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

/// Interactive spatial canvas view (`canvas`) with live board rendering and `DrawingBoard` shortcut.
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

            if let err = viewModel.canvasError {
                BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
            } else if viewModel.canvasFiles.isEmpty {
                BrulionDomainStatusCard(icon: "scribble.variable", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
            } else {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(viewModel.canvasFiles) { file in
                            let selected = viewModel.selectedCanvasPath == file.path
                            Button(file.name) {
                                viewModel.selectCanvas(path: file.path)
                            }
                            .buttonStyle(.bordered)
                            .tint(selected ? viewModel.palette.accent : viewModel.palette.fgMuted)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel(file.name)
                            .accessibilityAddTraits(selected ? [.isSelected] : [])
                            .accessibilityIdentifier("canvas.board.\(file.path)")
                        }
                    }
                }
                .accessibilityLabel(viewModel.a11y(.canvasList))
                .accessibilityIdentifier("canvas.list")

                if let doc = viewModel.activeCanvasDocument {
                    CanvasBoardPreview(doc: doc, palette: viewModel.palette)
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 6) {
                            ForEach(doc.nodes) { node in
                                HStack(spacing: 8) {
                                    Text(node.kind)
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(viewModel.palette.info)
                                    Text(node.displayTitle)
                                        .font(.subheadline)
                                        .foregroundStyle(viewModel.palette.fg)
                                        .lineLimit(2)
                                    Spacer()
                                    if !node.file.isEmpty {
                                        Button(viewModel.a11y(.openNoteAction)) {
                                            viewModel.openNote(path: node.file)
                                        }
                                        .buttonStyle(.borderless)
                                        .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(node.file)")
                                    }
                                }
                                .padding(8)
                                .background(viewModel.palette.bgPane)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    }
                } else if let docErr = viewModel.activeCanvasError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: docErr, isError: true, palette: viewModel.palette)
                }
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

private struct CanvasBoardPreview: View {
    let doc: CanvasDocumentData
    let palette: BrulionPalette

    var body: some View {
        Canvas { context, size in
            guard !doc.nodes.isEmpty else { return }
            let minX = doc.nodes.map(\.x).min() ?? 0
            let minY = doc.nodes.map(\.y).min() ?? 0
            let maxX = doc.nodes.map { $0.x + $0.width }.max() ?? 100
            let maxY = doc.nodes.map { $0.y + $0.height }.max() ?? 100
            let spanX = max(1, maxX - minX)
            let spanY = max(1, maxY - minY)
            let pad: CGFloat = 16
            let scale = min((size.width - pad * 2) / CGFloat(spanX), (size.height - pad * 2) / CGFloat(spanY))

            var centers: [String: CGPoint] = [:]
            for node in doc.nodes {
                let rx = pad + CGFloat(node.x - minX) * scale
                let ry = pad + CGFloat(node.y - minY) * scale
                let rw = max(18, CGFloat(node.width) * scale)
                let rh = max(14, CGFloat(node.height) * scale)
                centers[node.id] = CGPoint(x: rx + rw / 2, y: ry + rh / 2)
            }

            for edge in doc.edges {
                if let p1 = centers[edge.fromNode], let p2 = centers[edge.toNode] {
                    var line = Path()
                    line.move(to: p1)
                    line.addLine(to: p2)
                    context.stroke(line, with: .color(palette.border), lineWidth: 1.5)
                }
            }

            for node in doc.nodes {
                let rx = pad + CGFloat(node.x - minX) * scale
                let ry = pad + CGFloat(node.y - minY) * scale
                let rw = max(18, CGFloat(node.width) * scale)
                let rh = max(14, CGFloat(node.height) * scale)
                let rect = CGRect(x: rx, y: ry, width: rw, height: rh)
                let rounded = Path(roundedRect: rect, cornerRadius: 6)
                context.fill(rounded, with: .color(palette.bgElevated))
                context.stroke(rounded, with: .color(palette.accent), lineWidth: 1)
            }
        }
        .frame(height: 180)
        .background(palette.bgPane)
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .accessibilityLabel("\(doc.path) (\(doc.nodes.count) nodes, \(doc.edges.count) edges)")
        .accessibilityIdentifier("canvas.boardPreview")
    }
}

/// Interactive structured database/table view (`bases`).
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

            if let err = viewModel.basesError {
                BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
            } else if viewModel.baseFiles.isEmpty {
                BrulionDomainStatusCard(icon: "tablecells", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
            } else {
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(viewModel.baseFiles) { file in
                            let selected = viewModel.selectedBasePath == file.path
                            Button(file.name) {
                                viewModel.selectBase(path: file.path)
                            }
                            .buttonStyle(.bordered)
                            .tint(selected ? viewModel.palette.accent : viewModel.palette.fgMuted)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel(file.name)
                            .accessibilityAddTraits(selected ? [.isSelected] : [])
                            .accessibilityIdentifier("bases.file.\(file.path)")
                        }
                    }
                }
                .accessibilityLabel(viewModel.a11y(.basesList))
                .accessibilityIdentifier("bases.list")

                if let eval = viewModel.activeBaseResult {
                    BaseTableResultView(eval: eval, viewModel: viewModel)
                } else if let evalErr = viewModel.activeBaseError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: evalErr, isError: true, palette: viewModel.palette)
                }
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

private struct BaseTableResultView: View {
    let eval: BaseEvaluationData
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        let rows = viewModel.filteredAndSortedBaseRows
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text("\(eval.viewName) · \(eval.viewType)")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                if viewModel.isBaseDirty {
                    Text(viewModel.a11y(.basesUnsavedBadge))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.warning)
                        .accessibilityLabel(viewModel.a11y(.basesUnsavedBadge))
                        .accessibilityIdentifier("bases.dirtyBadge")
                }
                Spacer()
                Text("\(rows.count)/\(viewModel.baseEditableRows.count) rows")
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                if viewModel.isBaseDirty {
                    Button(viewModel.a11y(.basesDiscardButton)) {
                        viewModel.discardBaseEdits()
                    }
                    .buttonStyle(.bordered)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.basesDiscardButton))
                    .accessibilityIdentifier("bases.discardButton")
                }
                Button(viewModel.a11y(.basesSaveButton)) {
                    _ = viewModel.saveBaseChanges()
                }
                .buttonStyle(.borderedProminent)
                .tint(viewModel.palette.accent)
                .disabled(!viewModel.isBaseDirty)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.basesSaveButton))
                .accessibilityValue(viewModel.isBaseDirty ? viewModel.a11y(.pageUnsavedValue) : viewModel.a11y(.pageSavedValue))
                .accessibilityIdentifier("bases.saveButton")
            }

            if let saveErr = viewModel.baseSaveError {
                BrulionDomainStatusCard(
                    icon: "exclamationmark.triangle.fill",
                    message: saveErr,
                    isError: true,
                    palette: viewModel.palette
                )
                .accessibilityLabel(saveErr)
                .accessibilityIdentifier("bases.errorBanner")
            }

            if !eval.notice.isEmpty {
                Text(eval.notice)
                    .font(.caption)
                    .foregroundStyle(viewModel.palette.warning)
            }

            TextField(
                viewModel.a11y(.basesFilterField),
                text: Binding(
                    get: { viewModel.baseFilterQuery },
                    set: { viewModel.setBaseFilter($0) }
                )
            )
            .textFieldStyle(.roundedBorder)
            .accessibilityLabel(viewModel.a11y(.basesFilterField))
            .accessibilityIdentifier("bases.filterField")

            ScrollView([.horizontal, .vertical]) {
                LazyVStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 10) {
                        ForEach(eval.columns) { col in
                            let sortState = viewModel.baseSortColumnId == col.id ? viewModel.baseSortDirection : .none
                            Button {
                                viewModel.cycleBaseSort(columnId: col.id)
                            } label: {
                                HStack(spacing: 4) {
                                    Text(col.label)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                    if col.isReadOnly {
                                        Image(systemName: "lock")
                                            .font(.caption2)
                                            .foregroundStyle(viewModel.palette.fgFaint)
                                    }
                                    sortIcon(for: sortState)
                                }
                                .frame(minWidth: 140, minHeight: 28, alignment: .leading)
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("\(col.label), \(sortLabel(for: sortState))")
                            .accessibilityValue(sortLabel(for: sortState))
                            .accessibilityIdentifier("bases.sort.\(col.id)")
                        }
                        Spacer()
                            .frame(width: 96)
                    }
                    .padding(8)
                    .background(viewModel.palette.bgElevated)
                    .clipShape(RoundedRectangle(cornerRadius: 6))

                    if rows.isEmpty {
                        BrulionDomainStatusCard(
                            icon: "tablecells",
                            message: viewModel.a11y(.emptyStateNoItems),
                            isError: false,
                            palette: viewModel.palette
                        )
                    } else {
                        ForEach(rows) { row in
                            HStack(spacing: 10) {
                                ForEach(eval.columns) { col in
                                    let cellText = row.valuesByColumn[col.id] ?? (col.id == "file.name" ? row.title : "")
                                    if col.isReadOnly {
                                        Text(cellText.isEmpty ? "—" : cellText)
                                            .font(.subheadline)
                                            .foregroundStyle(viewModel.palette.fgMuted)
                                            .lineLimit(1)
                                            .frame(minWidth: 140, alignment: .leading)
                                            .accessibilityLabel("\(col.label): \(cellText) (\(viewModel.a11y(.basesReadOnlyBadge)))")
                                    } else {
                                        TextField(
                                            col.label,
                                            text: Binding(
                                                get: { row.valuesByColumn[col.id] ?? "" },
                                                set: { updated in
                                                    _ = viewModel.updateBaseCell(
                                                        rowPath: row.path,
                                                        columnId: col.id,
                                                        value: updated
                                                    )
                                                }
                                            )
                                        )
                                        .textFieldStyle(.roundedBorder)
                                        .frame(minWidth: 140)
                                        .accessibilityLabel("\(viewModel.a11y(.basesCellLabel)) \(col.label): \(row.title)")
                                        .accessibilityValue(cellText)
                                        .accessibilityIdentifier("bases.cell.\(row.path).\(col.id)")
                                    }
                                }

                                HStack(spacing: 4) {
                                    Button {
                                        viewModel.openNote(path: row.path)
                                    } label: {
                                        Image(systemName: "arrow.up.right.square")
                                            .frame(minWidth: 36, minHeight: 36)
                                    }
                                    .buttonStyle(.bordered)
                                    .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(row.title)")
                                    .accessibilityIdentifier("bases.row.\(row.path)")

                                    Button {
                                        viewModel.deleteBaseRow(path: row.path)
                                    } label: {
                                        Image(systemName: "trash")
                                            .foregroundStyle(viewModel.palette.danger)
                                            .frame(minWidth: 36, minHeight: 36)
                                    }
                                    .buttonStyle(.bordered)
                                    .accessibilityLabel("\(viewModel.a11y(.basesDeleteRowButton)): \(row.title)")
                                    .accessibilityIdentifier("bases.deleteRow.\(row.path)")
                                }
                                .frame(width: 96)
                            }
                            .padding(8)
                            .background(row.isNew ? viewModel.palette.accent.opacity(0.08) : viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                        }
                    }
                }
            }

            HStack(spacing: 8) {
                TextField(viewModel.a11y(.basesNewRowField), text: $viewModel.baseNewRowPath)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled(true)
                    .onSubmit { _ = viewModel.addBaseRow() }
                    .accessibilityLabel(viewModel.a11y(.basesNewRowField))
                    .accessibilityHint(viewModel.a11y(.hintEditorIme))
                    .accessibilityIdentifier("bases.newRowField")
                Button(viewModel.a11y(.basesAddRowButton)) {
                    _ = viewModel.addBaseRow()
                }
                .buttonStyle(.bordered)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.basesAddRowButton))
                .accessibilityIdentifier("bases.addRowButton")
            }
        }
    }

    @ViewBuilder
    private func sortIcon(for direction: BaseSortDirection) -> some View {
        switch direction {
        case .asc:
            Image(systemName: "arrow.up")
                .font(.caption2)
                .foregroundStyle(viewModel.palette.accent)
        case .desc:
            Image(systemName: "arrow.down")
                .font(.caption2)
                .foregroundStyle(viewModel.palette.accent)
        case .none:
            Image(systemName: "arrow.up.arrow.down")
                .font(.caption2)
                .foregroundStyle(viewModel.palette.fgFaint)
        }
    }

    private func sortLabel(for direction: BaseSortDirection) -> String {
        switch direction {
        case .asc: return viewModel.a11y(.basesSortAsc)
        case .desc: return viewModel.a11y(.basesSortDesc)
        case .none: return viewModel.a11y(.basesSortNone)
        }
    }
}

/// Interactive knowledge graph view (`graph`) rendering decoded nodes & edges with note selection.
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
                Text("\(viewModel.graphData.nodes.count) nodes · \(viewModel.graphData.edges.count) edges")
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                Button("Refresh") { viewModel.loadDestinationData(.graph) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.graphRefreshButton))
                    .accessibilityIdentifier("graph.refreshButton")
            }

            if let err = viewModel.graphError {
                BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
            } else {
                GraphTopologyCanvas(
                    graph: viewModel.graphData,
                    selectedNodeId: viewModel.selectedGraphNodeId ?? viewModel.activePageId,
                    palette: viewModel.palette
                )
                .frame(height: 190)
                .background(viewModel.palette.bgPane)
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .accessibilityLabel(viewModel.a11y(.graphTopologyCanvas))
                .accessibilityIdentifier("graph.canvas")

                ScrollView {
                    if viewModel.graphData.nodes.isEmpty {
                        BrulionDomainStatusCard(
                            icon: "point.3.connected.trianglepath.dotted",
                            message: viewModel.a11y(.emptyStateNoItems),
                            isError: false,
                            palette: viewModel.palette
                        )
                    } else {
                        LazyVStack(alignment: .leading, spacing: 6) {
                            ForEach(viewModel.graphData.nodes) { node in
                                let isSelected = viewModel.selectedGraphNodeId == node.id
                                HStack(spacing: 10) {
                                    Button {
                                        viewModel.selectedGraphNodeId = node.id
                                    } label: {
                                        HStack(spacing: 8) {
                                            Circle()
                                                .fill(isSelected ? viewModel.palette.accent : viewModel.palette.info)
                                                .frame(width: 10, height: 10)
                                            VStack(alignment: .leading, spacing: 2) {
                                                Text(node.title)
                                                    .font(.subheadline.weight(.medium))
                                                    .foregroundStyle(viewModel.palette.fg)
                                                Text(node.id)
                                                    .font(.caption2.monospaced())
                                                    .foregroundStyle(viewModel.palette.fgFaint)
                                            }
                                            Spacer()
                                            Text("deg \(node.degree)")
                                                .font(.caption2.monospaced())
                                                .foregroundStyle(viewModel.palette.fgMuted)
                                        }
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel("\(node.title), degree \(node.degree)")
                                    .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                                    .accessibilityIdentifier("graph.node.\(node.id)")

                                    Button(viewModel.a11y(.openNoteAction)) {
                                        viewModel.selectedGraphNodeId = node.id
                                        viewModel.openNote(path: node.id)
                                    }
                                    .buttonStyle(.bordered)
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                                    .accessibilityLabel("\(viewModel.a11y(.graphSelectedNodeOpen)): \(node.title)")
                                    .accessibilityIdentifier("graph.open.\(node.id)")
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(viewModel.palette.bgPane)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    }
                }
                .accessibilityLabel(viewModel.a11y(.graphData))
                .accessibilityIdentifier("graph.nodesList")
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

private struct GraphTopologyCanvas: View {
    let graph: GraphDataModel
    let selectedNodeId: String
    let palette: BrulionPalette

    var body: some View {
        Canvas { context, size in
            let nodes = graph.nodes
            guard !nodes.isEmpty else { return }
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            let radius = min(size.width, size.height) * 0.36

            var positions: [String: CGPoint] = [:]
            for (idx, node) in nodes.enumerated() {
                if nodes.count == 1 {
                    positions[node.id] = center
                } else {
                    let angle = (Double(idx) / Double(nodes.count)) * 2.0 * Double.pi - Double.pi / 2.0
                    positions[node.id] = CGPoint(
                        x: center.x + CGFloat(cos(angle)) * radius,
                        y: center.y + CGFloat(sin(angle)) * radius
                    )
                }
            }

            for edge in graph.edges {
                if let p1 = positions[edge.source], let p2 = positions[edge.target] {
                    var line = Path()
                    line.move(to: p1)
                    line.addLine(to: p2)
                    context.stroke(line, with: .color(palette.border), lineWidth: 1.5)
                }
            }

            for node in nodes {
                guard let pt = positions[node.id] else { continue }
                let r = CGFloat(min(14, 6 + node.degree))
                let rect = CGRect(x: pt.x - r, y: pt.y - r, width: r * 2, height: r * 2)
                let fill = node.id == selectedNodeId ? palette.accent : palette.info
                context.fill(Path(ellipseIn: rect), with: .color(fill))
            }
        }
    }
}
