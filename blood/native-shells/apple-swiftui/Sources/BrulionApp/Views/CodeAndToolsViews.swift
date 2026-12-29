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
                Text(viewModel.attachmentsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.attachmentsList))
            .accessibilityIdentifier("attachments.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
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
                    .frame(maxWidth: 160)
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
                Button("Cancel") { _ = viewModel.agentCancelTurn() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.agentsCancelButton))
                    .accessibilityIdentifier("agents.cancelButton")
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    Text(viewModel.a11y(.agentsStreamState))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.fgMuted)
                        .accessibilityAddTraits(.isHeader)
                    Text(viewModel.agentStreamJson)
                        .font(.caption.monospaced())
                        .foregroundStyle(viewModel.palette.fg)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                        .accessibilityLabel(viewModel.a11y(.agentsStreamState))
                        .accessibilityIdentifier("agents.streamJson")
                    Divider()
                    Text(viewModel.a11y(.agentsThreadsList))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.fgMuted)
                        .accessibilityAddTraits(.isHeader)
                    Text(viewModel.agentsJson)
                        .font(.caption.monospaced())
                        .foregroundStyle(viewModel.palette.fgMuted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                        .accessibilityLabel(viewModel.a11y(.agentsThreadsList))
                        .accessibilityIdentifier("agents.listJson")
                }
            }
        }
        .padding(16)
        .background(viewModel.palette.bg)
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
                Text(viewModel.projectsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.projectsList))
            .accessibilityIdentifier("projects.json")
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
                Text(viewModel.extensionsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.extensionsList))
            .accessibilityIdentifier("extensions.json")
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
            HStack {
                Text(viewModel.a11y(.extensionDetailHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Render") { viewModel.loadDestinationData(.extension) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.extensionRenderButton))
                    .accessibilityIdentifier("extension.renderButton")
            }
            ScrollView {
                Text(viewModel.extensionViewJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.extensionDetailOutput))
            .accessibilityIdentifier("extension.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// PDF document viewer (`pdf`) with honest host codec status.
struct PdfViewerView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(viewModel.a11y(.pdfHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Inspect") { viewModel.loadDestinationData(.pdf) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.pdfInspectButton))
                    .accessibilityIdentifier("pdf.inspectButton")
                Button("Render Page") {
                    let outcome = viewModel.callHost(command: "pdf_render_page", paramsJson: "{\"path\":\"Sample.pdf\",\"page\":0}")
                    viewModel.statusMessage = "pdf_render_page: \(outcome.summaryLabel)"
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel(viewModel.a11y(.pdfRenderButton))
                .accessibilityIdentifier("pdf.renderButton")
            }
            Text("Raster page rendering requires an attached PDF codec runtime (`host_runtime_required` if unattached).")
                .font(.caption)
                .foregroundStyle(viewModel.palette.fgMuted)
            ScrollView {
                Text(viewModel.pdfStatusJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.pdfStatusOutput))
            .accessibilityIdentifier("pdf.json")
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
            HStack {
                Text(viewModel.a11y(.webViewerHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Check Remote TLS") { viewModel.loadDestinationData(.webViewer) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.webViewerCheckTlsButton))
                    .accessibilityIdentifier("webViewer.checkTlsButton")
            }
            Text("Remote fetches fail closed with `host_tls_required` when no audited TLS transport adapter is attached.")
                .font(.caption)
                .foregroundStyle(viewModel.palette.fgMuted)
            ScrollView {
                Text(viewModel.webViewerStatusJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.webViewerStatusOutput))
            .accessibilityIdentifier("webViewer.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
