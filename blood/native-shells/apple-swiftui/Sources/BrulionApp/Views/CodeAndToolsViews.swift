import Foundation
import SwiftUI

/// Vault attachment listing (`attachments`).
struct AttachmentsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.attachmentsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.attachments) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.attachmentsRefreshButton))
                    .accessibilityIdentifier("attachments.refreshButton")
            }

            ScrollView {
                if let err = viewModel.attachmentsError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if viewModel.attachments.isEmpty {
                    BrulionDomainStatusCard(icon: "paperclip", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.attachments) { item in
                            VStack(alignment: .leading, spacing: 6) {
                                HStack(spacing: 8) {
                                    Image(systemName: attachmentIcon(for: item.fileExtension))
                                        .foregroundStyle(viewModel.palette.info)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(item.fileName)
                                            .font(.headline)
                                            .foregroundStyle(viewModel.palette.fg)
                                        Text(item.relPath)
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(viewModel.palette.fgFaint)
                                    }
                                    Spacer()
                                    Text(item.formattedSize)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                }
                                if !item.referencedBy.isEmpty {
                                    HStack(spacing: 6) {
                                        ForEach(item.referencedBy.prefix(4), id: \.self) { notePath in
                                            Button(notePath) {
                                                viewModel.openNote(path: notePath)
                                            }
                                            .buttonStyle(.bordered)
                                            .font(.caption2)
                                            .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(notePath)")
                                        }
                                    }
                                }
                            }
                            .padding(12)
                            .background(viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                            .accessibilityIdentifier("attachments.item.\(item.relPath)")
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.attachmentsList))
            .accessibilityIdentifier("attachments.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }

    private func attachmentIcon(for ext: String) -> String {
        switch ext.lowercased() {
        case "pdf": return "doc.richtext"
        case "png", "jpg", "jpeg", "webp", "gif", "heic": return "photo"
        case "mp3", "wav", "m4a", "ogg": return "waveform"
        case "mp4", "mov", "webm": return "film"
        default: return "paperclip"
        }
    }
}

/// Code-mode AI agents workspace (`agents`) wired to Blood's FIFO stream queue.
struct AgentsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                TextField("Thread ID", text: $viewModel.agentThreadId)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled(true)
                    .frame(maxWidth: 180)
                    .accessibilityLabel(viewModel.a11y(.agentsThreadIdField))
                    .accessibilityIdentifier("agents.threadIdField")
                Spacer()
                Button("Test LLM Runtime") {
                    _ = viewModel.sendAiMessage(prompt: viewModel.agentPromptInput.isEmpty ? "Ping" : viewModel.agentPromptInput)
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.agentsTestRuntimeButton))
                .accessibilityIdentifier("agents.testRuntimeButton")
            }

            HStack(spacing: 10) {
                TextField("Prompt to start or enqueue FIFO...", text: $viewModel.agentPromptInput)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(viewModel.a11y(.agentsPromptField))
                    .accessibilityHint(viewModel.a11y(.hintEditorIme))
                    .accessibilityIdentifier("agents.promptField")
                Button("Start / Queue") {
                    let prompt = viewModel.agentPromptInput.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !prompt.isEmpty else { return }
                    _ = viewModel.agentStartOrQueue(prompt: prompt)
                    viewModel.agentPromptInput = ""
                }
                .buttonStyle(.borderedProminent)
                .tint(viewModel.palette.agent)
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.agentsStartQueueButton))
                .accessibilityIdentifier("agents.startQueueButton")
                Button(viewModel.a11y(.agentsFinishTurnButton)) {
                    _ = viewModel.agentFinishTurn()
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.agentsFinishTurnButton))
                .accessibilityIdentifier("agents.finishButton")
                Button("Cancel") { _ = viewModel.agentCancelTurn() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.agentsCancelButton))
                    .accessibilityIdentifier("agents.cancelButton")
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    activeStreamCard
                    Divider()
                    persistedThreadsSection
                }
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }

    private var activeStreamCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(viewModel.a11y(.agentsStreamState))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Text(viewModel.agentStreamState.phase)
                    .font(.caption.monospaced().weight(.semibold))
                    .foregroundStyle(viewModel.palette.agent)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 2)
                    .background(viewModel.palette.agent.opacity(0.14))
                    .clipShape(Capsule())
            }
            if let err = viewModel.agentStreamError {
                BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    if !viewModel.agentStreamState.activePrompt.isEmpty {
                        LabeledContent("Active Prompt", value: viewModel.agentStreamState.activePrompt)
                    }
                    if !viewModel.agentStreamState.streamedText.isEmpty {
                        Text(viewModel.agentStreamState.streamedText)
                            .font(.body)
                            .foregroundStyle(viewModel.palette.fg)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if !viewModel.agentStreamState.pendingPermissionSummary.isEmpty {
                        Text("Permission required: \(viewModel.agentStreamState.pendingPermissionSummary)")
                            .font(.caption)
                            .foregroundStyle(viewModel.palette.warning)
                    }
                    if !viewModel.agentStreamState.lastError.isEmpty {
                        Text(viewModel.agentStreamState.lastError)
                            .font(.caption)
                            .foregroundStyle(viewModel.palette.danger)
                    }
                    if !viewModel.agentStreamState.queue.isEmpty {
                        Text("Queued FIFO (\(viewModel.agentStreamState.queue.count)):")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(viewModel.palette.fgMuted)
                        ForEach(viewModel.agentStreamState.queue) { item in
                            Text("• #\(item.id): \(item.text)")
                                .font(.caption)
                                .foregroundStyle(viewModel.palette.fg)
                        }
                    }
                    if viewModel.agentStreamState.activePrompt.isEmpty && viewModel.agentStreamState.queue.isEmpty {
                        Text(viewModel.a11y(.emptyStateNoItems))
                            .font(.caption)
                            .foregroundStyle(viewModel.palette.fgMuted)
                    }
                }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(viewModel.palette.bgPane)
                .clipShape(RoundedRectangle(cornerRadius: 10))
            }
        }
        .accessibilityLabel(viewModel.a11y(.agentsStreamState))
        .accessibilityIdentifier("agents.streamCard")
    }

    private var persistedThreadsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(viewModel.a11y(.agentsThreadsList))
                .font(.caption.weight(.semibold))
                .foregroundStyle(viewModel.palette.fgMuted)
                .accessibilityAddTraits(.isHeader)
            if let err = viewModel.agentsError {
                BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
            } else if viewModel.agentThreads.isEmpty {
                BrulionDomainStatusCard(icon: "sparkles", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
            } else {
                LazyVStack(alignment: .leading, spacing: 8) {
                    ForEach(viewModel.agentThreads) { thread in
                        Button {
                            viewModel.agentThreadId = thread.id
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack {
                                    Text(thread.title)
                                        .font(.headline)
                                        .foregroundStyle(viewModel.palette.fg)
                                    Spacer()
                                    Text("\(thread.turns.count) turns")
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                }
                                Text("\(thread.agent.isEmpty ? "agent" : thread.agent) · \(thread.updatedAt)")
                                    .font(.caption2.monospaced())
                                    .foregroundStyle(viewModel.palette.fgFaint)
                                if let lastTurn = thread.turns.last {
                                    Text("\(lastTurn.role): \(lastTurn.content)")
                                        .font(.caption)
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                        .lineLimit(2)
                                }
                            }
                            .padding(12)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(viewModel.agentThreadId == thread.id ? viewModel.palette.bgElevated : viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                        }
                        .buttonStyle(.plain)
                        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .accessibilityLabel(thread.title)
                        .accessibilityIdentifier("agents.thread.\(thread.id)")
                    }
                }
            }
        }
        .accessibilityLabel(viewModel.a11y(.agentsThreadsList))
        .accessibilityIdentifier("agents.threadsList")
    }
}

/// Code-mode projects list (`projects`).
struct ProjectsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.projectsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.projects) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.projectsRefreshButton))
                    .accessibilityIdentifier("projects.refreshButton")
            }

            ScrollView {
                if let err = viewModel.projectsError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if viewModel.projects.isEmpty {
                    BrulionDomainStatusCard(icon: "folder", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.projects) { project in
                            let selected = viewModel.selectedProjectId == project.id
                            Button {
                                viewModel.selectedProjectId = project.id
                                viewModel.statusMessage = "Selected project: \(project.name)"
                            } label: {
                                HStack(spacing: 10) {
                                    Image(systemName: project.remote ? "network" : "folder.fill")
                                        .foregroundStyle(selected ? viewModel.palette.accent : viewModel.palette.info)
                                    VStack(alignment: .leading, spacing: 2) {
                                        HStack(spacing: 6) {
                                            Text(project.name)
                                                .font(.headline)
                                                .foregroundStyle(viewModel.palette.fg)
                                            if project.pinned {
                                                Image(systemName: "pin.fill")
                                                    .font(.caption2)
                                                    .foregroundStyle(viewModel.palette.warning)
                                            }
                                        }
                                        Text(project.path)
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(viewModel.palette.fgFaint)
                                    }
                                    Spacer()
                                    Text(project.envMode)
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(viewModel.palette.fgMuted)
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(viewModel.palette.bgElevated)
                                        .clipShape(Capsule())
                                }
                                .padding(12)
                                .background(selected ? viewModel.palette.bgElevated : viewModel.palette.bgPane)
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                            }
                            .buttonStyle(.plain)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel(project.name)
                            .accessibilityAddTraits(selected ? [.isSelected] : [])
                            .accessibilityIdentifier("projects.item.\(project.id)")
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.projectsList))
            .accessibilityIdentifier("projects.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Extensions catalog view (`extensions`).
struct ExtensionsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.extensionsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Open Extension View") { viewModel.navigate(to: .extension) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.extensionsOpenDetailButton))
                    .accessibilityIdentifier("extensions.openDetailButton")
                Button("Refresh") { viewModel.loadDestinationData(.extensions) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.extensionsRefreshButton))
                    .accessibilityIdentifier("extensions.refreshButton")
            }
            Text("Sandboxed Luau/WASM execution requires an attached host VM runtime.")
                .font(.caption)
                .foregroundStyle(viewModel.palette.fgMuted)

            ScrollView {
                if let err = viewModel.extensionsError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if viewModel.extensions.isEmpty {
                    BrulionDomainStatusCard(icon: "puzzlepiece.extension", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.extensions) { ext in
                            VStack(alignment: .leading, spacing: 8) {
                                HStack(spacing: 10) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        HStack(spacing: 6) {
                                            Text(ext.name)
                                                .font(.headline)
                                                .foregroundStyle(viewModel.palette.fg)
                                            Text(ext.kind)
                                                .font(.caption2.monospaced())
                                                .foregroundStyle(viewModel.palette.agent)
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(viewModel.palette.agent.opacity(0.14))
                                                .clipShape(Capsule())
                                            if ext.approved {
                                                Image(systemName: "checkmark.seal.fill")
                                                    .font(.caption)
                                                    .foregroundStyle(viewModel.palette.success)
                                            }
                                        }
                                        if !ext.description.isEmpty {
                                            Text(ext.description)
                                                .font(.caption)
                                                .foregroundStyle(viewModel.palette.fgMuted)
                                        }
                                    }
                                    Spacer()
                                    Toggle(
                                        "",
                                        isOn: Binding(
                                            get: { ext.enabled },
                                            set: { viewModel.toggleExtension(id: ext.id, enabled: $0) }
                                        )
                                    )
                                    .labelsHidden()
                                    .accessibilityLabel("\(viewModel.a11y(.extensionToggleSwitch)): \(ext.name)")
                                    .accessibilityValue(ext.enabled ? viewModel.a11y(.stateOn) : viewModel.a11y(.stateOff))
                                    .accessibilityIdentifier("extensions.toggle.\(ext.id)")

                                    Button("View") {
                                        viewModel.selectedExtensionId = ext.id
                                        viewModel.navigate(to: .extension)
                                    }
                                    .buttonStyle(.bordered)
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                                    .accessibilityLabel("\(viewModel.a11y(.extensionsOpenDetailButton)): \(ext.name)")
                                    .accessibilityIdentifier("extensions.view.\(ext.id)")
                                }
                                if !ext.permissions.isEmpty {
                                    HStack(spacing: 6) {
                                        ForEach(ext.permissions, id: \.self) { perm in
                                            Text(perm)
                                                .font(.caption2.monospaced())
                                                .foregroundStyle(viewModel.palette.fgMuted)
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(viewModel.palette.bgElevated)
                                                .clipShape(Capsule())
                                        }
                                    }
                                }
                            }
                            .padding(12)
                            .background(viewModel.palette.bgPane)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.extensionsList))
            .accessibilityIdentifier("extensions.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Individual sandboxed extension view (`extension`).
struct ExtensionDetailView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text(viewModel.a11y(.extensionDetailHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                TextField("Extension ID", text: $viewModel.selectedExtensionId)
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled(true)
                    .frame(maxWidth: 160)
                    .accessibilityLabel(viewModel.a11y(.extensionsHeader))
                    .accessibilityIdentifier("extension.idField")
                Button("Render") { viewModel.renderExtensionView() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.extensionRenderButton))
                    .accessibilityIdentifier("extension.renderButton")
            }

            ScrollView {
                if let err = viewModel.extensionRenderError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else if let data = viewModel.extensionRenderData {
                    if let statusMsg = data.statusMessage {
                        BrulionDomainStatusCard(icon: "shippingbox", message: statusMsg, isError: false, palette: viewModel.palette)
                    } else {
                        VStack(alignment: .leading, spacing: 10) {
                            Text(data.title.isEmpty ? data.extId : data.title)
                                .font(.headline)
                                .foregroundStyle(viewModel.palette.fg)
                            if !data.stats.isEmpty {
                                HStack(spacing: 8) {
                                    ForEach(data.stats) { stat in
                                        VStack(alignment: .leading, spacing: 2) {
                                            Text(stat.label)
                                                .font(.caption2)
                                                .foregroundStyle(viewModel.palette.fgMuted)
                                            Text(stat.value)
                                                .font(.subheadline.monospaced().weight(.semibold))
                                                .foregroundStyle(viewModel.palette.fg)
                                        }
                                        .padding(10)
                                        .background(viewModel.palette.bgPane)
                                        .clipShape(RoundedRectangle(cornerRadius: 8))
                                    }
                                }
                            }
                            ForEach(Array(data.rows.enumerated()), id: \.offset) { _, row in
                                Text(row)
                                    .font(.body)
                                    .foregroundStyle(viewModel.palette.fg)
                                    .padding(10)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(viewModel.palette.bgPane)
                                    .clipShape(RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    }
                } else {
                    BrulionDomainStatusCard(icon: "shippingbox", message: viewModel.a11y(.emptyStateNoItems), isError: false, palette: viewModel.palette)
                }
            }
            .accessibilityLabel(viewModel.a11y(.extensionDetailOutput))
            .accessibilityIdentifier("extension.detailOutput")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// PDF document viewer (`pdf`) wired to `brulion_session_host_effect` (`pdf_render_page`)
/// with strict PNG signature verification, zoom/page controls, and honest fail-closed errors.
struct PdfViewerView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text(viewModel.a11y(.pdfHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Inspect") { viewModel.inspectPdf() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.pdfInspectButton))
                    .accessibilityIdentifier("pdf.inspectButton")
                Button("Render Page") { _ = viewModel.renderPdfPage() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.pdfRenderButton))
                    .accessibilityIdentifier("pdf.renderButton")
            }

            HStack(spacing: 10) {
                TextField(
                    "Document path...",
                    text: Binding(
                        get: { viewModel.pdfDocumentPath },
                        set: { viewModel.setPdfDocumentPath($0) }
                    )
                )
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled(true)
                .onSubmit { viewModel.inspectPdf() }
                .accessibilityLabel(viewModel.a11y(.pdfPathField))
                .accessibilityIdentifier("pdf.pathField")

                Button {
                    _ = viewModel.pdfPrevPage()
                } label: {
                    Image(systemName: "chevron.left")
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                }
                .disabled(viewModel.pdfPageIndex <= 0)
                .accessibilityLabel(viewModel.a11y(.pdfPrevPageButton))
                .accessibilityIdentifier("pdf.prevPageButton")

                Text(
                    viewModel.pdfPageCount > 0
                        ? "Page \(viewModel.pdfPageIndex + 1)/\(viewModel.pdfPageCount)"
                        : "Page \(viewModel.pdfPageIndex + 1)"
                )
                .font(.caption.monospaced())
                .foregroundStyle(viewModel.palette.fgMuted)

                Button {
                    _ = viewModel.pdfNextPage()
                } label: {
                    Image(systemName: "chevron.right")
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                }
                .disabled(viewModel.pdfPageCount > 0 && viewModel.pdfPageIndex + 1 >= viewModel.pdfPageCount)
                .accessibilityLabel(viewModel.a11y(.pdfNextPageButton))
                .accessibilityIdentifier("pdf.nextPageButton")
            }

            HStack(spacing: 8) {
                Button {
                    _ = viewModel.pdfZoomOut()
                } label: {
                    Image(systemName: "minus.magnifyingglass")
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                }
                .buttonStyle(.bordered)
                .disabled(viewModel.pdfZoomPercent <= 50)
                .accessibilityLabel(viewModel.a11y(.pdfZoomOutButton))
                .accessibilityIdentifier("pdf.zoomOutButton")

                Text("\(viewModel.pdfZoomPercent)% · \(viewModel.pdfDpi) DPI")
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fgMuted)
                    .accessibilityLabel("\(viewModel.a11y(.pdfZoomLabel)): \(viewModel.pdfZoomPercent)%")
                    .accessibilityIdentifier("pdf.zoomLabel")

                Button {
                    _ = viewModel.pdfZoomIn()
                } label: {
                    Image(systemName: "plus.magnifyingglass")
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                }
                .buttonStyle(.bordered)
                .disabled(viewModel.pdfZoomPercent >= 300)
                .accessibilityLabel(viewModel.a11y(.pdfZoomInButton))
                .accessibilityIdentifier("pdf.zoomInButton")
                Spacer()
            }

            ScrollView([.horizontal, .vertical]) {
                VStack(alignment: .leading, spacing: 12) {
                    if viewModel.appLocked {
                        BrulionDomainStatusCard(
                            icon: "lock.fill",
                            message: viewModel.a11y(.pdfErrorAppLocked),
                            isError: false,
                            palette: viewModel.palette
                        )
                        .accessibilityLabel(viewModel.a11y(.pdfErrorAppLocked))
                        .accessibilityIdentifier("pdf.lockedCard")
                    } else if let renderErr = viewModel.pdfRenderError {
                        BrulionDomainStatusCard(
                            icon: "exclamationmark.triangle.fill",
                            message: renderErr,
                            isError: true,
                            palette: viewModel.palette
                        )
                        .accessibilityLabel(renderErr)
                        .accessibilityIdentifier("pdf.renderError")
                    } else if let rendered = viewModel.pdfRenderedPage,
                              let swiftUIImage = BrulionPlatformImage.swiftUIImage(from: rendered.pngData)
                    {
                        VStack(alignment: .leading, spacing: 8) {
                            swiftUIImage
                                .resizable()
                                .scaledToFit()
                                .frame(maxWidth: .infinity)
                                .background(Color.white)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .accessibilityLabel("\(viewModel.a11y(.pdfRenderedPreview)): \(rendered.path), page \(rendered.page)")
                                .accessibilityIdentifier("pdf.renderedImage")
                            Text("\(rendered.path) · p.\(rendered.page) · \(rendered.width)×\(rendered.height) · \(rendered.dpi) DPI · \(rendered.renderer)")
                                .font(.caption2.monospaced())
                                .foregroundStyle(viewModel.palette.fgMuted)
                        }
                    } else if let err = viewModel.pdfError {
                        BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        LabeledContent("Document", value: viewModel.pdfStatus.path.isEmpty ? viewModel.pdfDocumentPath : viewModel.pdfStatus.path)
                        LabeledContent("Page", value: "\(viewModel.pdfPageIndex + 1)")
                        LabeledContent("Annotations", value: "\(viewModel.pdfStatus.annotationCount)")
                        if !viewModel.pdfStatus.statusMessage.isEmpty {
                            LabeledContent("Status", value: viewModel.pdfStatus.statusMessage)
                        }
                    }
                    .padding(12)
                    .background(viewModel.palette.bgPane)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                }
            }
            .accessibilityLabel(viewModel.a11y(.pdfStatusOutput))
            .accessibilityIdentifier("pdf.statusPanel")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Offline-safe web viewer (`webViewer`) honoring `host_tls_required` for remote URLs.
struct WebViewerView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Text(viewModel.a11y(.webViewerHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Check Remote TLS") { viewModel.checkWebViewerUrl() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.webViewerCheckTlsButton))
                    .accessibilityIdentifier("webViewer.checkTlsButton")
            }

            TextField("https://example.com", text: $viewModel.webViewerUrl)
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled(true)
                .onSubmit { viewModel.checkWebViewerUrl() }
                .accessibilityLabel(viewModel.a11y(.webViewerUrlField))
                .accessibilityIdentifier("webViewer.urlField")

            Text("Remote fetches fail closed with `host_tls_required` when no audited TLS transport adapter is attached.")
                .font(.caption)
                .foregroundStyle(viewModel.palette.fgMuted)

            ScrollView {
                if let err = viewModel.webViewerError {
                    BrulionDomainStatusCard(icon: "exclamationmark.triangle", message: err, isError: true, palette: viewModel.palette)
                } else {
                    VStack(alignment: .leading, spacing: 8) {
                        LabeledContent("URL", value: viewModel.webViewerStatus.url.isEmpty ? viewModel.webViewerUrl : viewModel.webViewerStatus.url)
                        LabeledContent("TLS Status", value: viewModel.webViewerStatus.ok ? "Connected" : (viewModel.webViewerStatus.errorCode.isEmpty ? "Offline" : viewModel.webViewerStatus.errorCode))
                        if !viewModel.webViewerStatus.message.isEmpty {
                            Text(viewModel.webViewerStatus.message)
                                .font(.caption)
                                .foregroundStyle(viewModel.palette.fgMuted)
                        }
                    }
                    .padding(12)
                    .background(viewModel.palette.bgPane)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                }
            }
            .accessibilityLabel(viewModel.a11y(.webViewerStatusOutput))
            .accessibilityIdentifier("webViewer.statusPanel")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
