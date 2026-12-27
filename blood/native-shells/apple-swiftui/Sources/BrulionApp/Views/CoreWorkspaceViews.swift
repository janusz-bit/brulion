import SwiftUI

/// Explicit fail-closed banner reporting whether `encryption.status` and `lock.status`
/// delegate strictly to the audited Rust Crypto TCB (`contracts/brulion_ffi.h`).
struct RustTcbLockBanner: View {
    let verified: Bool
    let appLocked: Bool
    let palette: BrulionPalette

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: verified ? (appLocked ? "lock.fill" : "lock.shield.fill") : "exclamationmark.shield.fill")
                .foregroundStyle(verified ? (appLocked ? palette.warning : palette.success) : palette.danger)
            Text(bannerText)
                .font(.caption)
                .foregroundStyle(palette.fg)
            Spacer()
        }
        .padding(.horizontal, 14)
        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
        .background((verified ? (appLocked ? palette.warning : palette.success) : palette.danger).opacity(0.14))
        .accessibilityElement(children: .combine)
        .accessibilityLabel(bannerText)
        .accessibilityIdentifier("banner.rustCryptoTcb")
    }

    private var bannerText: String {
        if !verified {
            return "Crypto TCB verification pending — encrypted note operations stay locked fail-closed."
        }
        if appLocked {
            return "App locked — reminder bodies and note titles are redacted."
        }
        return "E2EE & App Lock routed fail-closed to audited Rust FFI (contracts/brulion_ffi.h)."
    }
}

/// Honest boundary status banner surfaced whenever a backend command returns
/// `delegate_rust_ffi`, `host_tls_required`, or `host_runtime_required`.
struct HostBoundaryBanner: View {
    let outcome: BrulionBoundaryOutcome
    let palette: BrulionPalette
    let onDismiss: () -> Void

    var body: some View {
        if case .succeeded = outcome {
            EmptyView()
        } else {
            HStack(spacing: 8) {
                Image(systemName: iconName)
                    .foregroundStyle(tintColor)
                VStack(alignment: .leading, spacing: 2) {
                    Text(titleText)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(palette.fg)
                    Text(detailText)
                        .font(.caption2)
                        .foregroundStyle(palette.fgMuted)
                        .lineLimit(2)
                }
                Spacer()
                Button("Dismiss", action: onDismiss)
                    .buttonStyle(.borderless)
                    .font(.caption)
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Dismiss host boundary notice")
                    .accessibilityIdentifier("banner.hostBoundary.dismiss")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .background(tintColor.opacity(0.12))
            .accessibilityIdentifier("banner.hostBoundary")
        }
    }

    private var iconName: String {
        switch outcome {
        case .delegateRustFfi: return "lock.shield"
        case .hostTlsRequired: return "network.slash"
        case .hostRuntimeRequired: return "cpu"
        default: return "exclamationmark.triangle"
        }
    }

    private var tintColor: Color {
        switch outcome {
        case .delegateRustFfi: return palette.agent
        case .hostTlsRequired: return palette.warning
        case .hostRuntimeRequired: return palette.info
        default: return palette.danger
        }
    }

    private var titleText: String {
        switch outcome {
        case .delegateRustFfi:
            return "Requires audited Rust Crypto TCB (delegate_rust_ffi)"
        case .hostTlsRequired:
            return "Remote TLS adapter required (host_tls_required)"
        case .hostRuntimeRequired:
            return "External host runtime required (host_runtime_required)"
        case .failed(let status, _):
            return "Host operation failed (status=\(status.rawValue))"
        case .succeeded:
            return ""
        }
    }

    private var detailText: String {
        switch outcome {
        case .delegateRustFfi(let raw),
             .hostTlsRequired(let raw),
             .hostRuntimeRequired(let raw),
             .failed(_, let raw):
            return raw
        case .succeeded:
            return ""
        }
    }
}

/// Primary Markdown note workspace (`page`).
struct PageWorkspaceView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Text(viewModel.activePageId)
                    .font(.headline)
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityIdentifier("page.activeTitle")
                if viewModel.isDirty {
                    Text("Unsaved")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.warning)
                        .accessibilityIdentifier("page.dirtyBadge")
                }
                Spacer()
                Button("Save") { viewModel.saveActiveNote() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Save active note")
                    .accessibilityIdentifier("page.saveButton")
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .background(viewModel.palette.bgPane)

            if viewModel.vimEnabled {
                HStack(spacing: 8) {
                    Text("VIM")
                        .font(.caption.monospaced().weight(.bold))
                        .foregroundStyle(viewModel.palette.accentOn)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(viewModel.palette.accent)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    TextField("Vim keys (e.g. jdd)", text: $viewModel.vimKeyInput)
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { viewModel.feedVimKeys() }
                        .accessibilityLabel("Vim key sequence input")
                        .accessibilityIdentifier("page.vimInput")
                    Button("Feed") { viewModel.feedVimKeys() }
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .accessibilityLabel("Apply Vim keys")
                        .accessibilityIdentifier("page.vimFeedButton")
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 6)
                .background(viewModel.palette.bgSunken)
            }

            TextEditor(
                text: Binding(
                    get: { viewModel.editorContent },
                    set: { updated in
                        viewModel.editorContent = updated
                        viewModel.markEditorDirty()
                    }
                )
            )
            .font(.system(size: 16, design: .serif))
            .foregroundStyle(viewModel.palette.fg)
            .scrollContentBackground(.hidden)
            .background(viewModel.palette.bg)
            .padding(16)
            .accessibilityLabel("Markdown note editor")
            .accessibilityIdentifier("page.editor")
        }
        .background(viewModel.palette.bg)
    }
}

/// Daily journal workspace (`journal`).
struct JournalView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                TextField("YYYY-MM-DD", text: $viewModel.journalDate)
                    .textFieldStyle(.roundedBorder)
                    .frame(maxWidth: 160)
                    .accessibilityLabel("Journal date")
                    .accessibilityIdentifier("journal.dateField")
                Button("Open Day") { viewModel.openTodayJournal() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Open journal day page")
                    .accessibilityIdentifier("journal.openButton")
                Spacer()
                Button("Save") { viewModel.saveActiveNote() }
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Save journal entry")
                    .accessibilityIdentifier("journal.saveButton")
            }
            .padding(12)
            .background(viewModel.palette.bgPane)

            TextEditor(text: $viewModel.editorContent)
                .font(.system(size: 16, design: .serif))
                .foregroundStyle(viewModel.palette.fg)
                .scrollContentBackground(.hidden)
                .background(viewModel.palette.bg)
                .padding(16)
                .accessibilityLabel("Journal Markdown editor")
                .accessibilityIdentifier("journal.editor")
        }
        .background(viewModel.palette.bg)
    }
}

/// All pages listing & quick note creator (`allPages`).
struct AllPagesView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                TextField("New note title (e.g. Łódź)", text: $viewModel.newNoteTitle)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { viewModel.createNewNote() }
                    .accessibilityLabel("New note title")
                    .accessibilityIdentifier("allPages.newTitleField")
                Button("Create") { viewModel.createNewNote() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Create new note")
                    .accessibilityIdentifier("allPages.createButton")
                Button("Refresh") { viewModel.loadDestinationData(.allPages) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh all pages list")
                    .accessibilityIdentifier("allPages.refreshButton")
            }
            ScrollView {
                Text(viewModel.allPagesJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel("All pages metadata JSON")
            .accessibilityIdentifier("allPages.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Full-text search view (`search`).
struct SearchView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                TextField("Search notes (incl. Polish diacritics)...", text: $viewModel.searchQuery)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { viewModel.runSearch() }
                    .accessibilityLabel("Search query")
                    .accessibilityIdentifier("search.queryField")
                Button("Search") { viewModel.runSearch() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Run full-text search")
                    .accessibilityIdentifier("search.submitButton")
            }
            ScrollView {
                Text(viewModel.searchResultsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel("Search results")
            .accessibilityIdentifier("search.results")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}

/// Tags browser (`tags`).
struct TagsView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Tags")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.tags) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel("Refresh tags")
                    .accessibilityIdentifier("tags.refreshButton")
            }
            ScrollView {
                Text(viewModel.tagsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityIdentifier("tags.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
