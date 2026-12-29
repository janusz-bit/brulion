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
        case .delegateRustFfi(let raw):
            return BrulionJsonCodec.humanMessage(
                from: raw,
                fallback: BrulionA11yString.bannerBoundaryDelegateRust.localized(for: locale)
            )
        case .hostTlsRequired(let raw):
            return BrulionJsonCodec.humanMessage(
                from: raw,
                fallback: BrulionA11yString.bannerBoundaryTlsRequired.localized(for: locale)
            )
        case .hostRuntimeRequired(let raw):
            return BrulionJsonCodec.humanMessage(
                from: raw,
                fallback: BrulionA11yString.bannerBoundaryRuntimeRequired.localized(for: locale)
            )
        case .failed(_, let raw):
            return BrulionJsonCodec.humanMessage(
                from: raw,
                fallback: BrulionA11yString.bannerBoundaryFailed.localized(for: locale)
            )
        case .succeeded:
            return ""
        }
    }
}

/// Reusable empty/error state card adhering to Nocny 2 / Papier 2 tokens.
struct BrulionDomainStatusCard: View {
    let icon: String
    let message: String
    let isError: Bool
    let palette: BrulionPalette

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .foregroundStyle(isError ? palette.danger : palette.fgMuted)
            Text(message)
                .font(.subheadline)
                .foregroundStyle(isError ? palette.danger : palette.fgMuted)
            Spacer()
        }
        .padding(12)
        .background((isError ? palette.danger.opacity(0.12) : palette.bgPane))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

/// Interactive collapsible folder and page tree shared by the workspace sidebar and `StartView`.
struct VaultFolderTreeView: View {
    let tree: VaultTreeSnapshot
    let activePageId: String
    let locale: BrulionLocale
    let palette: BrulionPalette
    let onSelectPage: (String) -> Void
    @State private var collapsedFolders: Set<String> = []

    var body: some View {
        let rows = tree.flattenedRows(collapsedFolders: collapsedFolders)
        if let err = tree.decodeError {
            BrulionDomainStatusCard(
                icon: "exclamationmark.triangle",
                message: err,
                isError: true,
                palette: palette
            )
        } else if rows.isEmpty {
            BrulionDomainStatusCard(
                icon: "doc.text",
                message: BrulionA11yString.emptyStateNoItems.localized(for: locale),
                isError: false,
                palette: palette
            )
        } else {
            LazyVStack(alignment: .leading, spacing: 2) {
                ForEach(rows) { row in
                    switch row.kind {
                    case .folder(let path, let name, let count, let isExpanded):
                        Button {
                            if collapsedFolders.contains(path) {
                                collapsedFolders.remove(path)
                            } else {
                                collapsedFolders.insert(path)
                            }
                        } label: {
                            HStack(spacing: 6) {
                                Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                                    .font(.caption2)
                                    .foregroundStyle(palette.fgFaint)
                                Image(systemName: isExpanded ? "folder.fill" : "folder")
                                    .foregroundStyle(palette.accent)
                                Text(name)
                                    .font(.subheadline.weight(.medium))
                                    .foregroundStyle(palette.fg)
                                    .lineLimit(1)
                                Spacer()
                                Text("\(count)")
                                    .font(.caption2.monospaced())
                                    .foregroundStyle(palette.fgFaint)
                            }
                            .padding(.leading, CGFloat(row.depth) * 14)
                            .padding(.horizontal, 6)
                            .frame(minHeight: 34)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("\(name) (\(count))")
                        .accessibilityValue(isExpanded ? BrulionA11yString.stateOn.localized(for: locale) : BrulionA11yString.stateOff.localized(for: locale))
                        .accessibilityIdentifier("sidebar.folder.\(path)")

                    case .page(let page):
                        VaultPageRowButton(
                            page: page,
                            depth: row.depth,
                            isSelected: page.path == activePageId,
                            locale: locale,
                            palette: palette,
                            onSelect: { onSelectPage(page.path) }
                        )
                    }
                }
            }
        }
    }
}

private struct VaultPageRowButton: View {
    let page: VaultPageEntry
    let depth: Int
    let isSelected: Bool
    let locale: BrulionLocale
    let palette: BrulionPalette
    let onSelect: () -> Void

    var body: some View {
        Button(action: onSelect) {
            HStack(spacing: 8) {
                Image(systemName: page.path.hasSuffix(".mdenc") ? "lock.doc" : "doc.text")
                    .foregroundStyle(isSelected ? palette.accent : palette.fgMuted)
                Text(page.title)
                    .font(.subheadline)
                    .foregroundStyle(isSelected ? palette.fg : palette.fgMuted)
                    .lineLimit(1)
                Spacer()
            }
            .padding(.leading, CGFloat(depth) * 14 + 8)
            .padding(.trailing, 8)
            .frame(minHeight: 34)
            .background(isSelected ? palette.bgElevated : Color.clear)
            .clipShape(RoundedRectangle(cornerRadius: 7))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(BrulionA11yString.openNoteAction.localized(for: locale)): \(page.title)")
        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
        .accessibilityIdentifier("sidebar.page.\(page.path)")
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
                if let err = viewModel.allPagesError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if viewModel.allPages.isEmpty {
                    BrulionDomainStatusCard(
                        icon: "doc.on.doc",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.allPages) { page in
                            Button {
                                viewModel.openNote(path: page.path)
                            } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack(spacing: 8) {
                                        Image(systemName: page.favorite ? "star.fill" : "doc.text")
                                            .foregroundStyle(page.favorite ? viewModel.palette.warning : viewModel.palette.accent)
                                        Text(page.title)
                                            .font(.headline)
                                            .foregroundStyle(viewModel.palette.fg)
                                        Spacer()
                                        if !page.folder.isEmpty {
                                            Text(page.folder)
                                                .font(.caption2.monospaced())
                                                .foregroundStyle(viewModel.palette.fgMuted)
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(viewModel.palette.bgElevated)
                                                .clipShape(Capsule())
                                        }
                                    }
                                    HStack(spacing: 12) {
                                        Text(page.path)
                                            .font(.caption.monospaced())
                                            .foregroundStyle(viewModel.palette.fgFaint)
                                            .lineLimit(1)
                                        Spacer()
                                        Text("\(page.wordCount)w · \(page.taskCount)t · \(page.linkCount)l")
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(viewModel.palette.fgMuted)
                                    }
                                    if !page.tags.isEmpty {
                                        HStack(spacing: 6) {
                                            ForEach(page.tags.prefix(5), id: \.self) { tag in
                                                Text("#\(tag)")
                                                    .font(.caption2)
                                                    .foregroundStyle(viewModel.palette.agent)
                                                    .padding(.horizontal, 6)
                                                    .padding(.vertical, 2)
                                                    .background(viewModel.palette.agent.opacity(0.14))
                                                    .clipShape(Capsule())
                                            }
                                        }
                                    }
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(viewModel.palette.bgPane)
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                            }
                            .buttonStyle(.plain)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(page.title)")
                            .accessibilityIdentifier("allPages.row.\(page.path)")
                        }
                    }
                }
            }
            .accessibilityLabel(viewModel.a11y(.allPagesList))
            .accessibilityIdentifier("allPages.list")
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
                if let err = viewModel.searchError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if viewModel.searchHits.isEmpty {
                    BrulionDomainStatusCard(
                        icon: "magnifyingglass",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.searchHits) { hit in
                            Button {
                                viewModel.openNote(path: hit.path)
                            } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Image(systemName: "doc.text.magnifyingglass")
                                            .foregroundStyle(viewModel.palette.accent)
                                        Text(hit.title)
                                            .font(.headline)
                                            .foregroundStyle(viewModel.palette.fg)
                                        Spacer()
                                        Text("Score \(hit.score)")
                                            .font(.caption2.monospaced())
                                            .foregroundStyle(viewModel.palette.fgMuted)
                                    }
                                    Text(hit.path)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(viewModel.palette.fgFaint)
                                    if !hit.snippet.isEmpty {
                                        Text(hit.snippet)
                                            .font(.subheadline)
                                            .foregroundStyle(viewModel.palette.fgMuted)
                                            .lineLimit(3)
                                    }
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(viewModel.palette.bgPane)
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                            }
                            .buttonStyle(.plain)
                            .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                            .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(hit.title)")
                            .accessibilityIdentifier("search.hit.\(hit.path)")
                        }
                    }
                }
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
                if let err = viewModel.tagsError {
                    BrulionDomainStatusCard(
                        icon: "exclamationmark.triangle",
                        message: err,
                        isError: true,
                        palette: viewModel.palette
                    )
                } else if viewModel.tags.isEmpty {
                    BrulionDomainStatusCard(
                        icon: "tag",
                        message: viewModel.a11y(.emptyStateNoItems),
                        isError: false,
                        palette: viewModel.palette
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(viewModel.tags) { item in
                            let isSelected = viewModel.selectedTag == item.tag
                            VStack(alignment: .leading, spacing: 6) {
                                Button {
                                    viewModel.selectedTag = isSelected ? nil : item.tag
                                } label: {
                                    HStack(spacing: 8) {
                                        Image(systemName: "tag.fill")
                                            .foregroundStyle(viewModel.palette.agent)
                                        Text("#\(item.tag)")
                                            .font(.headline)
                                            .foregroundStyle(viewModel.palette.fg)
                                        Spacer()
                                        Text("\(item.pageCount)")
                                            .font(.caption.monospaced())
                                            .foregroundStyle(viewModel.palette.fgMuted)
                                            .padding(.horizontal, 8)
                                            .padding(.vertical, 2)
                                            .background(viewModel.palette.bgElevated)
                                            .clipShape(Capsule())
                                    }
                                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("#\(item.tag) (\(item.pageCount))")
                                .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                                .accessibilityIdentifier("tags.row.\(item.tag)")

                                if isSelected && !item.pageIds.isEmpty {
                                    Divider()
                                    ForEach(item.pageIds, id: \.self) { pagePath in
                                        Button {
                                            viewModel.openNote(path: pagePath)
                                        } label: {
                                            HStack(spacing: 8) {
                                                Image(systemName: "doc.text")
                                                    .foregroundStyle(viewModel.palette.accent)
                                                Text(pagePath)
                                                    .font(.subheadline)
                                                    .foregroundStyle(viewModel.palette.info)
                                                Spacer()
                                            }
                                            .frame(minHeight: 36)
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityLabel("\(viewModel.a11y(.openNoteAction)): \(pagePath)")
                                        .accessibilityIdentifier("tags.page.\(pagePath)")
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
            .accessibilityLabel(viewModel.a11y(.tagsList))
            .accessibilityIdentifier("tags.list")
        }
        .padding(16)
        .background(viewModel.palette.bg)
    }
}
