import SwiftUI

/// Vault attachment listing (`attachments`).
struct AttachmentsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Attachments")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.attachments) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh attachments")
                    .accessibilityIdentifier("attachments.refreshButton")
            }
            ScrollView {
                Text(viewModel.attachmentsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                    .frame(maxWidth: 160)
                    .accessibilityLabel("Agent thread identifier")
                    .accessibilityIdentifier("agents.threadIdField")
                Spacer()
                Button("Test LLM Runtime") {
                    _ = viewModel.sendAiMessage(prompt: viewModel.agentPromptInput.isEmpty ? "Ping" : viewModel.agentPromptInput)
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel("Test external AI host runtime")
                .accessibilityIdentifier("agents.testRuntimeButton")
            }

            HStack(spacing: 10) {
                TextField("Prompt to start or enqueue FIFO...", text: $viewModel.agentPromptInput)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel("Agent prompt input")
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
                .accessibilityLabel("Start or queue agent prompt")
                .accessibilityIdentifier("agents.startQueueButton")
                Button("Cancel") { _ = viewModel.agentCancelTurn() }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Cancel active agent turn")
                    .accessibilityIdentifier("agents.cancelButton")
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Stream State")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.fgMuted)
                    Text(viewModel.agentStreamJson)
                        .font(.caption.monospaced())
                        .foregroundStyle(viewModel.palette.fg)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                        .accessibilityIdentifier("agents.streamJson")
                    Divider()
                    Text("Persisted Threads")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.fgMuted)
                    Text(viewModel.agentsJson)
                        .font(.caption.monospaced())
                        .foregroundStyle(viewModel.palette.fgMuted)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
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
                Text("Projects")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.projects) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh code projects")
                    .accessibilityIdentifier("projects.refreshButton")
            }
            ScrollView {
                Text(viewModel.projectsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("Extensions (Luau / WASM)")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Open Extension View") { viewModel.navigate(to: .extension) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Open sandboxed extension view")
                    .accessibilityIdentifier("extensions.openDetailButton")
                Button("Refresh") { viewModel.loadDestinationData(.extensions) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh extensions list")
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
                Text("Extension Sandbox View")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Render") { viewModel.loadDestinationData(.extension) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Attempt sandboxed extension render")
                    .accessibilityIdentifier("extension.renderButton")
            }
            ScrollView {
                Text(viewModel.extensionViewJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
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
                Text("PDF Viewer")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Inspect") { viewModel.loadDestinationData(.pdf) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Inspect PDF metadata")
                    .accessibilityIdentifier("pdf.inspectButton")
                Button("Render Page") {
                    let outcome = viewModel.callHost(command: "pdf_render_page", paramsJson: "{\"path\":\"Sample.pdf\",\"page\":0}")
                    viewModel.statusMessage = "pdf_render_page: \(outcome.summaryLabel)"
                }
                .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                .accessibilityLabel("Attempt PDF page render")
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
                Text("Web Viewer")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Check Remote TLS") { viewModel.loadDestinationData(.webViewer) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Verify remote TLS boundary")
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
            .accessibilityIdentifier("webViewer.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
