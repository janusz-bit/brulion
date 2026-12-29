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

/// Primary Markdown note workspace (`page`) supporting both Source and interactive Block Outliner modes.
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
                HStack(spacing: 4) {
                    Button(viewModel.a11y(.editorModeSource)) {
                        viewModel.setOutlinerMode(false)
                    }
                    .buttonStyle(.bordered)
                    .tint(!viewModel.isOutlinerMode ? viewModel.palette.accent : viewModel.palette.fgMuted)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.editorModeSource))
                    .accessibilityValue(!viewModel.isOutlinerMode ? viewModel.a11y(.stateSelected) : viewModel.a11y(.stateOff))
                    .accessibilityAddTraits(!viewModel.isOutlinerMode ? [.isSelected] : [])
                    .accessibilityIdentifier("page.mode.source")

                    Button(viewModel.a11y(.editorModeOutliner)) {
                        viewModel.setOutlinerMode(true)
                    }
                    .buttonStyle(.bordered)
                    .tint(viewModel.isOutlinerMode ? viewModel.palette.accent : viewModel.palette.fgMuted)
                    .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                    .accessibilityLabel(viewModel.a11y(.editorModeOutliner))
                    .accessibilityValue(viewModel.isOutlinerMode ? viewModel.a11y(.stateSelected) : viewModel.a11y(.stateOff))
                    .accessibilityAddTraits(viewModel.isOutlinerMode ? [.isSelected] : [])
                    .accessibilityIdentifier("page.mode.outliner")
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel(viewModel.a11y(.editorModeToggle))
                .accessibilityIdentifier("page.modeToggle")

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

            if let outlinerErr = viewModel.outlinerStatusError {
                BrulionDomainStatusCard(
                    icon: "exclamationmark.triangle",
                    message: outlinerErr,
                    isError: true,
                    palette: viewModel.palette
                )
                .padding(.horizontal, 16)
                .padding(.top, 8)
                .accessibilityLabel(outlinerErr)
                .accessibilityIdentifier("outliner.statusError")
            }

            if viewModel.vimEnabled && !viewModel.isOutlinerMode {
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

            if viewModel.isOutlinerMode {
                OutlinerBlockListView(viewModel: viewModel)
            } else {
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
        }
        .background(viewModel.palette.bg)
    }
}

private struct OutlinerBlockListView: View {
    @ObservedObject var viewModel: BrulionViewModel

    var body: some View {
        ScrollView {
            if viewModel.appLocked {
                BrulionDomainStatusCard(
                    icon: "lock.fill",
                    message: viewModel.a11y(.outlinerLockedRedacted),
                    isError: false,
                    palette: viewModel.palette
                )
                .padding(16)
                .accessibilityLabel(viewModel.a11y(.outlinerLockedRedacted))
                .accessibilityIdentifier("outliner.lockedCard")
            } else {
                let blocks = viewModel.visibleOutlineBlocks
                if blocks.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        BrulionDomainStatusCard(
                            icon: "list.bullet.indent",
                            message: viewModel.a11y(.outlinerEmptyNote),
                            isError: false,
                            palette: viewModel.palette
                        )
                        Button(viewModel.a11y(.outlinerInsertBlock)) {
                            _ = viewModel.insertOutlineBlockAfter(at: -1, kind: .bullet, content: "")
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(viewModel.palette.accent)
                        .frame(minHeight: BrulionLayoutMetrics.minTouchTarget)
                        .accessibilityLabel(viewModel.a11y(.outlinerInsertBlock))
                        .accessibilityIdentifier("outliner.insertFirstButton")
                    }
                    .padding(16)
                } else {
                    LazyVStack(alignment: .leading, spacing: 6) {
                        ForEach(blocks) { block in
                            OutlinerBlockRowView(block: block, viewModel: viewModel)
                        }
                    }
                    .padding(16)
                }
            }
        }
        .background(viewModel.palette.bg)
        .accessibilityLabel(viewModel.a11y(.editorModeOutliner))
        .accessibilityIdentifier("outliner.list")
    }
}

private struct OutlinerBlockRowView: View {
    let block: BrulionBlockNode
    @ObservedObject var viewModel: BrulionViewModel

    private var isActive: Bool {
        viewModel.activeBlockIndex == block.index
    }

    private var isEditing: Bool {
        viewModel.editingBlockIndex == block.index
    }

    private var isFrontmatter: Bool {
        block.kind == .frontmatter
    }

    private var clickableSpans: [BrulionInlineSpan] {
        block.inlineSpans.filter(\.isClickable)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .top, spacing: 8) {
                if block.isFoldable {
                    Button {
                        viewModel.toggleBlockFold(id: block.id)
                    } label: {
                        Image(systemName: block.isCollapsed ? "chevron.right" : "chevron.down")
                            .font(.caption)
                            .foregroundStyle(viewModel.palette.fgMuted)
                            .frame(minWidth: 28, minHeight: 28)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(
                        block.isCollapsed
                            ? viewModel.a11y(.outlinerUnfoldBlock)
                            : viewModel.a11y(.outlinerFoldBlock)
                    )
                    .accessibilityValue(
                        block.isCollapsed
                            ? viewModel.a11y(.stateOff)
                            : viewModel.a11y(.stateOn)
                    )
                    .accessibilityIdentifier("outliner.fold.\(block.index)")
                } else {
                    Color.clear
                        .frame(width: 28, height: 28)
                }

                if block.isTask {
                    Button {
                        _ = viewModel.toggleBlockTask(at: block.index, persistNow: true)
                    } label: {
                        Image(systemName: block.isChecked ? "checkmark.square.fill" : "square")
                            .font(.body)
                            .foregroundStyle(block.isChecked ? viewModel.palette.success : viewModel.palette.accent)
                            .frame(minWidth: 28, minHeight: 28)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("\(viewModel.a11y(.outlinerToggleTask)): \(block.content)")
                    .accessibilityValue(
                        block.isChecked
                            ? viewModel.a11y(.stateOn)
                            : viewModel.a11y(.stateOff)
                    )
                    .accessibilityIdentifier("outliner.taskToggle.\(block.index)")
                } else if block.kind != .blank {
                    Text(block.kindGlyph)
                        .font(.caption.monospaced().weight(.semibold))
                        .foregroundStyle(isFrontmatter ? viewModel.palette.fgFaint : viewModel.palette.accent)
                        .frame(minWidth: 24, alignment: .center)
                        .padding(.top, 4)
                }

                VStack(alignment: .leading, spacing: 6) {
                    if isEditing {
                        TextField(viewModel.a11y(.outlinerBlockEditor), text: $viewModel.blockEditDraft)
                            .textFieldStyle(.roundedBorder)
                            .onSubmit { _ = viewModel.commitBlockEdit() }
                            .accessibilityLabel(viewModel.a11y(.outlinerBlockEditor))
                            .accessibilityHint(viewModel.a11y(.hintEditorIme))
                            .accessibilityIdentifier("outliner.editField.\(block.index)")
                        HStack(spacing: 8) {
                            Button(viewModel.a11y(.outlinerSaveBlock)) {
                                _ = viewModel.commitBlockEdit()
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(viewModel.palette.accent)
                            .accessibilityLabel(viewModel.a11y(.outlinerSaveBlock))
                            .accessibilityIdentifier("outliner.saveEdit.\(block.index)")
                            Button(viewModel.a11y(.outlinerCancelEdit)) {
                                viewModel.cancelBlockEdit()
                            }
                            .buttonStyle(.bordered)
                            .accessibilityLabel(viewModel.a11y(.outlinerCancelEdit))
                            .accessibilityIdentifier("outliner.cancelEdit.\(block.index)")
                        }
                    } else {
                        Button {
                            viewModel.activeBlockIndex = block.index
                        } label: {
                            blockDisplayContent
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(block.displayText.isEmpty ? block.kind.rawValue : block.displayText)
                        .accessibilityAddTraits(isActive ? [.isSelected] : [])
                        .accessibilityIdentifier(block.accessibilityIdentifier)
                    }

                    if !block.isCollapsed && !clickableSpans.isEmpty {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 6) {
                                ForEach(clickableSpans) { span in
                                    Button(span.chipLabel) {
                                        _ = viewModel.activateInlineSpan(span)
                                    }
                                    .buttonStyle(.bordered)
                                    .font(.caption2)
                                    .tint(spanTint(for: span))
                                    .accessibilityLabel(span.chipLabel)
                                    .accessibilityIdentifier("outliner.span.\(span.id)")
                                }
                            }
                        }
                    }

                    if isActive && !isEditing {
                        HStack(spacing: 6) {
                            if block.isEditableSingleLine {
                                Button {
                                    viewModel.beginEditingBlock(at: block.index)
                                } label: {
                                    Image(systemName: "pencil")
                                }
                                .buttonStyle(.bordered)
                                .accessibilityLabel(viewModel.a11y(.outlinerEditBlock))
                                .accessibilityIdentifier("outliner.edit.\(block.index)")
                            }
                            if !isFrontmatter {
                                Button {
                                    _ = viewModel.outdentOutlineBlock(at: block.index)
                                } label: {
                                    Image(systemName: "decrease.indent")
                                }
                                .buttonStyle(.bordered)
                                .disabled(block.indentLevel == 0)
                                .accessibilityLabel(viewModel.a11y(.outlinerOutdentBlock))
                                .accessibilityIdentifier("outliner.outdent.\(block.index)")

                                Button {
                                    _ = viewModel.indentOutlineBlock(at: block.index)
                                } label: {
                                    Image(systemName: "increase.indent")
                                }
                                .buttonStyle(.bordered)
                                .accessibilityLabel(viewModel.a11y(.outlinerIndentBlock))
                                .accessibilityIdentifier("outliner.indent.\(block.index)")

                                Button {
                                    _ = viewModel.moveOutlineBlockUp(at: block.index)
                                } label: {
                                    Image(systemName: "arrow.up")
                                }
                                .buttonStyle(.bordered)
                                .disabled(block.index <= viewModel.outlineDocument.firstEditableBodyIndex)
                                .accessibilityLabel(viewModel.a11y(.outlinerMoveUp))
                                .accessibilityIdentifier("outliner.moveUp.\(block.index)")

                                Button {
                                    _ = viewModel.moveOutlineBlockDown(at: block.index)
                                } label: {
                                    Image(systemName: "arrow.down")
                                }
                                .buttonStyle(.bordered)
                                .disabled(block.index >= viewModel.outlineBlocks.count - 1)
                                .accessibilityLabel(viewModel.a11y(.outlinerMoveDown))
                                .accessibilityIdentifier("outliner.moveDown.\(block.index)")
                            }

                            Button {
                                _ = viewModel.insertOutlineBlockAfter(at: block.index, kind: .bullet, content: "")
                            } label: {
                                Image(systemName: "plus")
                            }
                            .buttonStyle(.bordered)
                            .accessibilityLabel(viewModel.a11y(.outlinerInsertBlock))
                            .accessibilityIdentifier("outliner.insert.\(block.index)")

                            if !isFrontmatter {
                                Button {
                                    _ = viewModel.deleteOutlineBlock(at: block.index)
                                } label: {
                                    Image(systemName: "trash")
                                        .foregroundStyle(viewModel.palette.danger)
                                }
                                .buttonStyle(.bordered)
                                .accessibilityLabel(viewModel.a11y(.outlinerDeleteBlock))
                                .accessibilityIdentifier("outliner.delete.\(block.index)")
                            }
                        }
                        .font(.caption)
                    }
                }
            }
        }
        .padding(.leading, block.indentPoints)
        .padding(8)
        .background(isActive ? viewModel.palette.bgElevated : viewModel.palette.bgPane)
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    @ViewBuilder
    private var blockDisplayContent: some View {
        switch block.kind {
        case .blank:
            Spacer().frame(height: 6)
        case .horizontalRule:
            Divider().background(viewModel.palette.border)
        case .codeFence, .frontmatter, .math:
            Text(block.displayText)
                .font(.caption.monospaced())
                .foregroundStyle(isFrontmatter ? viewModel.palette.fgFaint : viewModel.palette.fgMuted)
        case .heading:
            Text(inlineAttributedText)
                .font(headingFont(for: block.headingLevel))
                .foregroundStyle(viewModel.palette.fg)
        case .task:
            Text(inlineAttributedText)
                .font(.body)
                .strikethrough(block.isChecked)
                .foregroundStyle(block.isChecked ? viewModel.palette.fgMuted : viewModel.palette.fg)
        default:
            Text(inlineAttributedText)
                .font(.body)
                .foregroundStyle(viewModel.palette.fg)
        }
    }

    private var inlineAttributedText: AttributedString {
        var result = AttributedString()
        if block.isCollapsed {
            result.append(AttributedString(block.displayText))
            return result
        }
        for span in block.inlineSpans {
            var segment = AttributedString(span.displayText)
            switch span.kind {
            case .bold:
                segment.inlinePresentationIntent = .stronglyEmphasized
            case .italic:
                segment.inlinePresentationIntent = .emphasized
            case .code:
                segment.inlinePresentationIntent = .code
                segment.foregroundColor = viewModel.palette.accent
            case .wikilink:
                segment.foregroundColor = viewModel.palette.info
            case .tag:
                segment.foregroundColor = viewModel.palette.agent
            case .link:
                segment.foregroundColor = span.isSafeUrl ? viewModel.palette.info : viewModel.palette.danger
            case .blockRef:
                segment.foregroundColor = viewModel.palette.warning
            case .text:
                break
            }
            result.append(segment)
        }
        return result
    }

    private func headingFont(for level: Int) -> Font {
        switch level {
        case 1: return .title2.weight(.bold)
        case 2: return .title3.weight(.bold)
        case 3: return .headline.weight(.semibold)
        default: return .subheadline.weight(.semibold)
        }
    }

    private func spanTint(for span: BrulionInlineSpan) -> Color {
        switch span.kind {
        case .wikilink: return viewModel.palette.info
        case .tag: return viewModel.palette.agent
        case .link: return span.isSafeUrl ? viewModel.palette.info : viewModel.palette.danger
        case .blockRef: return viewModel.palette.warning
        default: return viewModel.palette.fgMuted
        }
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
