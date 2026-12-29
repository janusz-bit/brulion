import SwiftUI

/// Explicit fail-closed banner reporting whether `encryption.status` and `lock.status`
/// delegate strictly to the audited Rust Crypto TCB (`contracts/brulion_ffi.h`).
struct RustTcbLockBanner: View {
    let verified: Bool
    let appLocked: Bool
    let locale: BrulionLocale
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
        .accessibilityValue(appLocked ? BrulionA11yString.stateOn.localized(for: locale) : BrulionA11yString.stateOff.localized(for: locale))
        .accessibilityAddTraits(.isStaticText)
        .accessibilityIdentifier("banner.rustCryptoTcb")
    }

    private var bannerText: String {
        if !verified {
            return BrulionA11yString.bannerCryptoPending.localized(for: locale)
        }
        if appLocked {
            return BrulionA11yString.bannerCryptoLocked.localized(for: locale)
        }
        return BrulionA11yString.bannerCryptoVerified.localized(for: locale)
    }
}

/// Honest boundary status banner surfaced whenever a backend command returns
/// `delegate_rust_ffi`, `host_tls_required`, or `host_runtime_required`.
struct HostBoundaryBanner: View {
    let outcome: BrulionBoundaryOutcome
    let locale: BrulionLocale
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
                    .accessibilityLabel(BrulionA11yString.bannerBoundaryDismiss.localized(for: locale))
                    .accessibilityHint(BrulionA11yString.hintDismissEscape.localized(for: locale))
                    .accessibilityIdentifier("banner.hostBoundary.dismiss")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .background(tintColor.opacity(0.12))
            .accessibilityLabel(titleText)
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
            return BrulionA11yString.bannerBoundaryDelegateRust.localized(for: locale)
        case .hostTlsRequired:
            return BrulionA11yString.bannerBoundaryTlsRequired.localized(for: locale)
        case .hostRuntimeRequired:
            return BrulionA11yString.bannerBoundaryRuntimeRequired.localized(for: locale)
        case .failed(let status, _):
            return "\(BrulionA11yString.bannerBoundaryFailed.localized(for: locale)) (status=\(status.rawValue))"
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
                    .accessibilityLabel("\(viewModel.a11y(.pageTitleLabel)): \(viewModel.activePageId)")
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("page.activeTitle")
                if viewModel.isDirty {
                    Text(viewModel.a11y(.pageUnsavedValue))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(viewModel.palette.warning)
                        .accessibilityLabel(viewModel.a11y(.pageUnsavedBadge))
                        .accessibilityIdentifier("page.dirtyBadge")
                }
                Spacer()
                Button("Save") { viewModel.saveActiveNote() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.pageSaveButton))
                    .accessibilityHint(viewModel.a11y(.hintSaveNote))
                    .accessibilityValue(viewModel.isDirty ? viewModel.a11y(.pageUnsavedValue) : viewModel.a11y(.pageSavedValue))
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
                        .autocorrectionDisabled(true)
                        .onSubmit { viewModel.feedVimKeys() }
                        .accessibilityLabel(viewModel.a11y(.pageVimInput))
                        .accessibilityIdentifier("page.vimInput")
                    Button("Feed") { viewModel.feedVimKeys() }
                        .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .accessibilityLabel(viewModel.a11y(.pageVimFeedButton))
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
            .autocorrectionDisabled(false)
            .scrollContentBackground(.hidden)
            .background(viewModel.palette.bg)
            .padding(16)
            .accessibilityLabel(viewModel.a11y(.pageEditor))
            .accessibilityHint(viewModel.a11y(.hintEditorIme))
            .accessibilityValue(viewModel.isDirty ? viewModel.a11y(.pageUnsavedValue) : viewModel.a11y(.pageSavedValue))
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
                    .autocorrectionDisabled(true)
                    .frame(maxWidth: 160)
                    .accessibilityLabel(viewModel.a11y(.journalDateField))
                    .accessibilityIdentifier("journal.dateField")
                Button("Open Day") { viewModel.openTodayJournal() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.journalOpenDayButton))
                    .accessibilityIdentifier("journal.openButton")
                Spacer()
                Button("Save") { viewModel.saveActiveNote() }
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.journalSaveButton))
                    .accessibilityHint(viewModel.a11y(.hintSaveNote))
                    .accessibilityIdentifier("journal.saveButton")
            }
            .padding(12)
            .background(viewModel.palette.bgPane)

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
            .autocorrectionDisabled(false)
            .scrollContentBackground(.hidden)
            .background(viewModel.palette.bg)
            .padding(16)
            .accessibilityLabel(viewModel.a11y(.journalEditor))
            .accessibilityHint(viewModel.a11y(.hintEditorIme))
            .accessibilityValue(viewModel.isDirty ? viewModel.a11y(.pageUnsavedValue) : viewModel.a11y(.pageSavedValue))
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
                    .accessibilityLabel(viewModel.a11y(.allPagesNewTitleField))
                    .accessibilityHint(viewModel.a11y(.hintEditorIme))
                    .accessibilityIdentifier("allPages.newTitleField")
                Button("Create") { viewModel.createNewNote() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.allPagesCreateButton))
                    .accessibilityIdentifier("allPages.createButton")
                Button("Refresh") { viewModel.loadDestinationData(.allPages) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.allPagesRefreshButton))
                    .accessibilityIdentifier("allPages.refreshButton")
            }
            ScrollView {
                Text(viewModel.allPagesJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.allPagesList))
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
                    .accessibilityLabel(viewModel.a11y(.searchQueryField))
                    .accessibilityHint(viewModel.a11y(.hintSubmitSearch))
                    .accessibilityIdentifier("search.queryField")
                Button("Search") { viewModel.runSearch() }
                    .buttonStyle(.borderedProminent)
                    .tint(viewModel.palette.accent)
                    .frame(minWidth: BrulionLayoutMetrics.minTouchTarget, minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.searchSubmitButton))
                    .accessibilityIdentifier("search.submitButton")
            }
            ScrollView {
                Text(viewModel.searchResultsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.searchResults))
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
                Text(viewModel.a11y(.tagsHeader))
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(viewModel.palette.fg)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Refresh") { viewModel.loadDestinationData(.tags) }
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.tagsRefreshButton))
                    .accessibilityIdentifier("tags.refreshButton")
            }
            ScrollView {
                Text(viewModel.tagsJson)
                    .font(.caption.monospaced())
                    .foregroundStyle(viewModel.palette.fg)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .textSelection(.enabled)
            }
            .accessibilityLabel(viewModel.a11y(.tagsList))
            .accessibilityIdentifier("tags.json")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
