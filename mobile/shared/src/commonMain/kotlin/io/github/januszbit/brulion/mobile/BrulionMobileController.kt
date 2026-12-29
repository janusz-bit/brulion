package io.github.januszbit.brulion.mobile

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

enum class MobileInspectorTab(val label: String) {
    Outline("Outline"),
    Links("Links"),
    Day("Day"),
}

sealed interface PendingMobileLeave {
    data class OpenPage(val path: String) : PendingMobileLeave
    data class Navigate(val destination: MobileDestination) : PendingMobileLeave
    data object Back : PendingMobileLeave
    data object CreateNewPage : PendingMobileLeave
}

/**
 * Non-secret lifecycle snapshot persisted across Android process recreation (`onSaveInstanceState`).
 * Never contains PINs, passphrases, or encrypted `.mdenc` note titles/bodies.
 */
data class MobileSessionSnapshot(
    val darkTheme: Boolean,
    val locale: MobileLocale,
    val destination: MobileDestination,
    val activeSettingsSection: MobileSettingsSection,
    val explicitScreenProtection: Boolean,
    val activePagePath: String? = null,
    val dirtyPagePath: String? = null,
    val dirtyTitle: String = "",
    val dirtyLines: List<String> = emptyList(),
    val dirtyActiveLineIdx: Int = 0,
)

data class MobileUiState(
    val darkTheme: Boolean = true,
    val locale: MobileLocale = MobileLocale.En,
    val todayIso: String = "",
    val vaultName: String = "Brulion",
    val destination: MobileDestination = MobileDestination.Journal,
    val drawerOpen: Boolean = false,
    val inspectorOpen: Boolean = false,
    val inspectorTab: MobileInspectorTab = MobileInspectorTab.Day,
    val pages: List<PageMeta> = emptyList(),
    val journalDays: List<JournalDayCard> = emptyList(),
    val tasks: List<TaskItem> = emptyList(),
    val showCompletedTasks: Boolean = false,
    val activePage: PageDetail? = null,
    val activeOutline: List<OutlineHeading> = emptyList(),
    val activeBacklinks: List<String> = emptyList(),
    val activeForwardLinks: List<String> = emptyList(),
    val editorTitle: String = "",
    val editorLines: List<String> = listOf("- "),
    val editorLineEnding: String = "\n",
    val editorHasTrailingNewline: Boolean = true,
    val editorSourceMode: Boolean = false,
    val editorFoldedLines: Set<Int> = emptySet(),
    val editorNotice: String = "",
    val activeLineIdx: Int = 0,
    val dirtyPaths: Set<String> = emptySet(),
    val pendingLeave: PendingMobileLeave? = null,
    val captureInput: String = "",
    val searchQuery: String = "",
    val searchHits: List<SearchHit> = emptyList(),
    val pageFilter: String = "",
    val cryptoTcb: CryptoTcbReport = CryptoTcbReport(
        bloodFailClosedVerified = false,
        rustFfiAvailable = false,
        rustVersion = "",
        bloodVersion = "",
        lockStatusSummary = "Unverified",
        detail = "Not checked yet",
    ),
    val persistenceRev: Long = 0L,
    val statusMessage: String = BrulionMobileI18n.t(MobileLocale.En, "status.local_ready"),
    val activeAuxiliaryView: MobileAuxiliaryView? = null,
    val activeSettingsSection: MobileSettingsSection = MobileSettingsSection.Appearance,
    val appLocked: Boolean = false,
    val explicitScreenProtection: Boolean = false,
    val drawingTool: DrawingStrokeTool = DrawingStrokeTool.Pen,
    val drawingStrokes: List<DrawingStroke> = emptyList(),
    val drawingSavedNotice: String = "",
    val hostStatusBanner: HostStatusBanner? = null,
    val domainPayloads: Map<String, String> = emptyMap(),
    val domainErrors: Map<String, String> = emptyMap(),
    val habits: List<HabitSummaryItem> = emptyList(),
    val habitNameInput: String = "",
    val flashcardsDue: List<FlashcardItem> = emptyList(),
    val flashcardStats: FlashcardStatsItem? = null,
    val revealedFlashcardIds: Set<String> = emptySet(),
    val gymSummary: GymSummaryItem? = null,
    val gymExercises: List<String> = emptyList(),
    val gymExerciseInput: String = "",
    val gymWeightInput: String = "60",
    val gymRepsInput: String = "8",
    val gymSetsInput: String = "3",
    val gymBodyweightInput: String = "",
    val canvases: List<CanvasListItem> = emptyList(),
    val selectedCanvasSummary: CanvasSummaryInfo? = null,
    val bases: List<BaseListItem> = emptyList(),
    val activeBaseEvaluation: BaseEvaluationItem? = null,
    val baseFilterQuery: String = "",
    val baseSortColumn: String = "",
    val baseSortAscending: Boolean = true,
    val basePendingCellEdits: Map<Pair<String, String>, String> = emptyMap(),
    val baseAddedRows: List<BaseRowItem> = emptyList(),
    val baseDeletedRowPaths: Set<String> = emptySet(),
    val baseNewRowPathInput: String = "",
    val baseDirty: Boolean = false,
    val baseSaving: Boolean = false,
    val baseSaveError: String = "",
    val baseSaveNotice: String = "",
    val attachments: List<AttachmentItem> = emptyList(),
    val attachmentFilter: String = "",
    val projectThreads: List<ProjectThreadItem> = emptyList(),
    val codeProjects: List<ProjectThreadItem> = emptyList(),
    val extensions: List<ExtensionItem> = emptyList(),
    val extensionCommandInput: String = "status",
    val extensionCommandMessage: String = "",
    val activeExtensionId: String = "nawyki",
    val pdfViewerPath: String = "",
    val pdfInfo: PdfInspectInfo? = null,
    val pdfCurrentPage: Int = 1,
    val pdfZoomPercent: Int = 100,
    val pdfRenderedPngBytes: ByteArray? = null,
    val pdfRenderedWidth: Int = 0,
    val pdfRenderedHeight: Int = 0,
    val pdfRenderedPage: Int = 0,
    val pdfRenderedZoomPercent: Int = 100,
    val pdfRenderError: String = "",
    val pdfRenderStatus: String = "",
    val webViewerUrl: String = "https://github.com/janusz-bit/brulion",
    val diagnosticLogsJson: String = "[]",
    val diagnosticLogs: List<DiagnosticLogItem> = emptyList(),
    val logsError: String = "",
    val logLevelFilter: LogLevelFilter = LogLevelFilter.All,
    val backupSummaryJson: String = "[]",
    val backups: List<BackupSummaryItem> = emptyList(),
    val backupsError: String = "",
    val scanStatusMessage: String = "",
    val nextDueReminder: ReconciledReminderView? = null,
    val reconciledReminderCount: Int = 0,
    val remindersReconciled: Boolean = false,
    val agentThreadId: String = "mobile-default",
    val agentPromptInput: String = "",
    val agentThreadSnapshotJson: String = "{}",
    val agentThreadStream: AgentThreadStreamView? = null,
    val windowHoldCount: Int = 0,
    val i18nEngineSample: String = "",
    val lockConfigured: Boolean = false,
    val lockEnabled: Boolean = false,
    val lockHint: String = "",
    val lockFailedAttempts: Int = 0,
    val lockRetryAfterMs: Long = 0L,
    val lockError: String = "",
    val lockPinInput: String = "",
    val lockConfigNewPin: String = "",
    val lockConfigCurrentPin: String = "",
    val activeNoteEncrypted: Boolean = false,
    val activeNoteUnlocked: Boolean = false,
    val activeNoteEncryptionHint: String = "",
    val encryptionKeyringCount: Int = 0,
    val encryptionPasswordInput: String = "",
    val encryptionStatusMessage: String = "",
    val encryptionError: String = "",
) {
    val isCurrentPageDirty: Boolean
        get() = activePage != null && activePage.path in dirtyPaths

    val shouldEnableFlagSecure: Boolean
        get() = BrulionFlagSecurePolicy.shouldEnableFlagSecure(
            appLocked = appLocked,
            activePagePath = activePage?.path,
            explicitScreenProtection = explicitScreenProtection,
            activeNoteEncrypted = activeNoteEncrypted,
        )

    val openTaskCount: Int
        get() = tasks.count { !it.done }

    val overdueTaskCount: Int
        get() = tasks.count { !it.done && it.overdue }

    val nextReminderTime: String
        get() = tasks.firstOrNull { !it.done && it.hasReminder }?.reminderTime ?: ""
}

/**
 * Unidirectional state controller for the Mobile Compose GUI backed by [BrulionEngine].
 * Enforces dirty-draft protection (never silently discarding edits) and fail-closed E2EE TCB checks.
 */
class BrulionMobileController(
    private val engine: BrulionEngine,
    initialDarkTheme: Boolean = true,
    initialDestination: MobileDestination = MobileDestination.Journal,
    initialLocale: MobileLocale = MobileLocale.En,
    private val clock: BrulionClock = systemBrulionClock(),
) {
    private var newPageSeq = 1
    private val backStack = ArrayDeque<MobileDestination>()

    var state by mutableStateOf(
        MobileUiState(
            darkTheme = initialDarkTheme,
            locale = initialLocale,
            todayIso = engine.todayIso,
            destination = initialDestination,
            statusMessage = BrulionMobileI18n.t(initialLocale, "status.local_ready"),
        ),
    )
        private set

    init {
        refreshAll()
        if (initialDestination == MobileDestination.Page) {
            val first = state.pages.firstOrNull { !it.path.startsWith("journals/") } ?: state.pages.firstOrNull()
            if (first != null) {
                openPageImmediate(first.path)
            }
        }
    }

    private fun localizeJournalDays(days: List<JournalDayCard>, locale: MobileLocale): List<JournalDayCard> =
        days.map { day ->
            val (eyebrow, heading, badge) = BrulionMobileI18n.formatDayEyebrowHeadingBadge(
                locale = locale,
                iso = day.date,
                todayIso = engine.todayIso,
            )
            day.copy(eyebrow = eyebrow, heading = heading, badge = badge)
        }

    fun refreshAll() {
        val currentToday = engine.todayIso
        val pages = engine.listPages()
        val journals = localizeJournalDays(engine.listJournalDays(), state.locale)
        val tasks = engine.listTasks()
        val tcb = engine.verifyCryptoTcb()
        val rev = engine.persistenceRev()
        state = state.copy(
            todayIso = currentToday,
            pages = pages,
            journalDays = journals,
            tasks = tasks,
            cryptoTcb = tcb,
            persistenceRev = rev,
        )
        refreshLockStatus()
    }

    fun setLocale(locale: MobileLocale) {
        if (state.locale == locale) return
        engine.uiAction(BrulionJson.objectOf("action" to "set_locale", "locale" to locale.code))
        val pluralSample = BrulionMobileI18n.translateWithBridge(
            engine = engine,
            locale = locale,
            key = "count.tasks",
            count = state.openTaskCount.toLong(),
        )
        state = state.copy(
            locale = locale,
            journalDays = localizeJournalDays(state.journalDays, locale),
            statusMessage = BrulionMobileI18n.t(locale, "status.local_ready"),
            i18nEngineSample = pluralSample,
        )
    }

    fun navigate(dest: MobileDestination) {
        if (state.appLocked) return
        if (state.isCurrentPageDirty && state.destination == MobileDestination.Page && dest != MobileDestination.Page) {
            state = state.copy(
                drawerOpen = false,
                pendingLeave = PendingMobileLeave.Navigate(dest),
            )
            return
        }
        navigateImmediate(dest)
    }

    private fun navigateImmediate(dest: MobileDestination) {
        if (state.destination != dest) {
            backStack.addLast(state.destination)
        }
        engine.uiAction(BrulionJson.objectOf("action" to "navigate", "destination" to dest.id))
        val tab = if (dest == MobileDestination.Journal) MobileInspectorTab.Day else MobileInspectorTab.Outline
        state = state.copy(
            destination = dest,
            activeAuxiliaryView = null,
            drawerOpen = false,
            inspectorOpen = false,
            inspectorTab = tab,
            statusMessage = BrulionMobileI18n.destinationLabel(state.locale, dest),
        )
        if (dest == MobileDestination.Search && state.searchQuery.isNotBlank()) {
            runSearch()
        } else {
            refreshDestinationData(dest)
        }
    }

    /** Whether Android hardware/gesture Back should be intercepted by Brulion instead of exiting the app. */
    fun canNavigateBack(): Boolean {
        if (state.appLocked) return false
        return state.pendingLeave != null ||
            state.activeAuxiliaryView != null ||
            state.drawerOpen ||
            state.inspectorOpen ||
            backStack.isNotEmpty() ||
            (state.isCurrentPageDirty && state.destination == MobileDestination.Page)
    }

    fun navigateBack(): Boolean {
        if (state.appLocked) return false
        if (state.pendingLeave != null) {
            state = state.copy(pendingLeave = null)
            return true
        }
        if (state.activeAuxiliaryView != null) {
            state = state.copy(activeAuxiliaryView = null)
            return true
        }
        if (state.drawerOpen) {
            state = state.copy(drawerOpen = false)
            return true
        }
        if (state.inspectorOpen) {
            state = state.copy(inspectorOpen = false)
            return true
        }
        if (state.isCurrentPageDirty && state.destination == MobileDestination.Page) {
            state = state.copy(pendingLeave = PendingMobileLeave.Back)
            return true
        }
        if (backStack.isEmpty()) return false
        popBackImmediate()
        return true
    }

    private fun popBackImmediate() {
        val prev = if (backStack.isNotEmpty()) backStack.removeLast() else MobileDestination.Journal
        state = state.copy(destination = prev)
    }

    fun setDrawerOpen(open: Boolean) {
        if (state.appLocked && open) return
        state = state.copy(drawerOpen = open, inspectorOpen = if (open) false else state.inspectorOpen)
    }

    fun setInspectorOpen(open: Boolean) {
        if (state.appLocked && open) return
        state = state.copy(inspectorOpen = open, drawerOpen = if (open) false else state.drawerOpen)
    }

    fun setInspectorTab(tab: MobileInspectorTab) {
        state = state.copy(inspectorTab = tab)
    }

    fun toggleTheme() {
        val nextDark = !state.darkTheme
        val surface = if (nextDark) "nocny2" else "papier2"
        engine.callRpc(
            "theme.setAppearance",
            BrulionJson.objectOf("darkMode" to nextDark, "theme" to surface, "accent" to "coral"),
        )
        state = state.copy(
            darkTheme = nextDark,
            statusMessage = if (nextDark) "Nocny 2" else "Papier 2",
        )
    }

    fun openPage(path: String) {
        if (state.appLocked) return
        val cur = state.activePage
        if (cur != null && cur.path == path && cur.path in state.dirtyPaths) {
            state = state.copy(
                destination = MobileDestination.Page,
                drawerOpen = false,
                inspectorOpen = false,
                statusMessage = cur.title,
            )
            return
        }
        if (cur != null && cur.path != path && cur.path in state.dirtyPaths) {
            state = state.copy(
                drawerOpen = false,
                pendingLeave = PendingMobileLeave.OpenPage(path),
            )
            return
        }
        openPageImmediate(path)
    }

    fun openPageImmediate(path: String) {
        val det = engine.readPage(path)
        if (det == null) {
            state = state.copy(statusMessage = BrulionMobileI18n.errorMsg(state.locale, "open", path))
            return
        }
        val isEncrypted = det.encrypted || det.path.trim().lowercase().endsWith(".mdenc")
        val isLockedEncrypted = isEncrypted && !det.unlocked
        val lineEnding = if (isLockedEncrypted) "\n" else BrulionMarkdownCodec.detectDominantLineEnding(det.content)
        val hasTrailingNewline = if (isLockedEncrypted) true else det.content.endsWith('\n') || det.content.endsWith('\r')
        val body = if (isLockedEncrypted) {
            emptyList()
        } else {
            val rawLines = det.content.lines()
            val parsed = mutableListOf<String>()
            rawLines.forEachIndexed { idx, line ->
                if (idx == 0 && line.trim().startsWith("# ")) return@forEachIndexed
                if (parsed.isEmpty() && line.trim().isEmpty()) return@forEachIndexed
                parsed.add(line)
            }
            // Drop trailing empty slot produced by trailing newline in `String.lines()`
            if (hasTrailingNewline && parsed.size > 1 && parsed.last().isEmpty()) {
                parsed.removeAt(parsed.lastIndex)
            }
            if (parsed.isEmpty()) parsed.add("- ")
            parsed
        }
        val outline = if (isLockedEncrypted) emptyList() else engine.pageOutline(det.path)
        val (backlinks, forward) = if (isLockedEncrypted) {
            emptyList<String>() to emptyList()
        } else {
            engine.pageBacklinks(det.path)
        }
        if (state.destination != MobileDestination.Page) {
            backStack.addLast(state.destination)
        }
        val initialFmRange = if (isLockedEncrypted) null else BrulionMarkdownCodec.frontmatterLineRange(body)
        val initialActiveIdx = if (initialFmRange != null && body.isNotEmpty()) {
            (initialFmRange.last + 1).coerceIn(0, body.lastIndex)
        } else {
            0
        }
        state = state.copy(
            destination = MobileDestination.Page,
            drawerOpen = false,
            inspectorOpen = false,
            inspectorTab = MobileInspectorTab.Outline,
            activePage = det,
            activeOutline = outline,
            activeBacklinks = backlinks,
            activeForwardLinks = forward,
            editorTitle = det.title,
            editorLines = body,
            editorLineEnding = lineEnding,
            editorHasTrailingNewline = hasTrailingNewline,
            editorFoldedLines = emptySet(),
            editorNotice = "",
            activeLineIdx = initialActiveIdx,
            activeNoteEncrypted = isEncrypted,
            activeNoteUnlocked = isEncrypted && det.unlocked,
            activeNoteEncryptionHint = det.encryptionHint,
            encryptionError = "",
            encryptionStatusMessage = "",
            statusMessage = if (isLockedEncrypted) {
                BrulionMobileI18n.t(state.locale, "e2ee.state_encrypted_locked")
            } else {
                "Opened ${det.title}"
            },
        )
        refreshEncryptionStatus(det.path)
    }

    fun selectBlock(idx: Int) {
        if (idx in state.editorLines.indices) {
            state = state.copy(activeLineIdx = idx)
        }
    }

    private fun isActiveNoteLockedEncrypted(): Boolean =
        state.activeNoteEncrypted && !state.activeNoteUnlocked

    fun editTitle(value: String) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        val page = state.activePage ?: return
        if (value == state.editorTitle) return
        state = state.copy(
            editorTitle = value,
            dirtyPaths = state.dirtyPaths + page.path,
        )
    }

    fun editActiveBlock(value: String) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        val page = state.activePage ?: return
        val idx = state.activeLineIdx
        if (idx !in state.editorLines.indices) return
        if (state.editorLines[idx] == value) return
        val next = state.editorLines.toMutableList()
        next[idx] = value
        state = state.copy(
            editorLines = next,
            dirtyPaths = state.dirtyPaths + page.path,
        )
    }

    fun addBlockAfterActive() {
        insertBlockAfter(state.activeLineIdx, "- ")
    }

    fun toggleEditorSourceMode() {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        state = state.copy(editorSourceMode = !state.editorSourceMode, editorNotice = "")
    }

    fun editSourceMarkdown(raw: String) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        val page = state.activePage ?: return
        val normalized = raw.replace("\r\n", "\n").replace('\r', '\n')
        val hasTrailing = raw.endsWith('\n') || raw.endsWith('\r')
        val lines = if (normalized.isEmpty()) {
            listOf("")
        } else {
            val split = normalized.split('\n').toMutableList()
            if (hasTrailing && split.size > 1 && split.last().isEmpty()) {
                split.removeAt(split.lastIndex)
            }
            split
        }
        val detectedEnding = if (raw.contains("\r\n")) "\r\n" else state.editorLineEnding
        val currentText = state.editorLines.joinToString("\n")
        if (lines.joinToString("\n") == currentText && hasTrailing == state.editorHasTrailingNewline) return
        state = state.copy(
            editorLines = lines,
            editorLineEnding = detectedEnding,
            editorHasTrailingNewline = hasTrailing,
            activeLineIdx = state.activeLineIdx.coerceIn(0, lines.lastIndex),
            editorFoldedLines = state.editorFoldedLines.filter { it in lines.indices }.toSet(),
            dirtyPaths = state.dirtyPaths + page.path,
            editorNotice = "",
        )
    }

    fun toggleBlockFold(startLineIdx: Int) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        if (startLineIdx !in state.editorLines.indices) return
        val next = if (startLineIdx in state.editorFoldedLines) {
            state.editorFoldedLines - startLineIdx
        } else {
            state.editorFoldedLines + startLineIdx
        }
        state = state.copy(editorFoldedLines = next)
    }

    fun indentBlock(idx: Int = state.activeLineIdx) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        val page = state.activePage ?: return
        if (idx !in state.editorLines.indices) return
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        if (fm != null && idx in fm) return
        val next = state.editorLines.toMutableList()
        next[idx] = BrulionMarkdownCodec.indentLine(next[idx])
        state = state.copy(
            editorLines = next,
            dirtyPaths = state.dirtyPaths + page.path,
            editorNotice = "",
        )
    }

    fun outdentBlock(idx: Int = state.activeLineIdx) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        val page = state.activePage ?: return
        if (idx !in state.editorLines.indices) return
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        if (fm != null && idx in fm) return
        val updated = BrulionMarkdownCodec.outdentLine(state.editorLines[idx])
        if (updated == state.editorLines[idx]) return
        val next = state.editorLines.toMutableList()
        next[idx] = updated
        state = state.copy(
            editorLines = next,
            dirtyPaths = state.dirtyPaths + page.path,
            editorNotice = "",
        )
    }

    fun moveBlockUp(idx: Int = state.activeLineIdx): Boolean {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return false
        val page = state.activePage ?: return false
        if (idx !in state.editorLines.indices || idx <= 0) return false
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        // Anchor YAML frontmatter at top so blocks can never move into or above it.
        if (fm != null && (idx in fm || idx - 1 in fm)) return false
        val next = state.editorLines.toMutableList()
        val tmp = next[idx - 1]
        next[idx - 1] = next[idx]
        next[idx] = tmp
        state = state.copy(
            editorLines = next,
            activeLineIdx = idx - 1,
            editorFoldedLines = remapFoldedAfterSwap(state.editorFoldedLines, idx, idx - 1),
            dirtyPaths = state.dirtyPaths + page.path,
            editorNotice = BrulionMobileI18n.t(state.locale, "editor.block_moved"),
        )
        return true
    }

    fun moveBlockDown(idx: Int = state.activeLineIdx): Boolean {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return false
        val page = state.activePage ?: return false
        if (idx !in state.editorLines.indices || idx >= state.editorLines.lastIndex) return false
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        if (fm != null && idx in fm) return false
        val next = state.editorLines.toMutableList()
        val tmp = next[idx + 1]
        next[idx + 1] = next[idx]
        next[idx] = tmp
        state = state.copy(
            editorLines = next,
            activeLineIdx = idx + 1,
            editorFoldedLines = remapFoldedAfterSwap(state.editorFoldedLines, idx, idx + 1),
            dirtyPaths = state.dirtyPaths + page.path,
            editorNotice = BrulionMobileI18n.t(state.locale, "editor.block_moved"),
        )
        return true
    }

    fun deleteBlock(idx: Int = state.activeLineIdx): Boolean {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return false
        val page = state.activePage ?: return false
        if (idx !in state.editorLines.indices) return false
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        if (fm != null && idx in fm) return false
        val next = state.editorLines.toMutableList()
        next.removeAt(idx)
        if (next.isEmpty()) next.add("- ")
        val nextActive = idx.coerceIn(0, next.lastIndex)
        val nextFolded = state.editorFoldedLines.mapNotNull { line ->
            when {
                line == idx -> null
                line > idx -> line - 1
                else -> line
            }
        }.filter { it in next.indices }.toSet()
        state = state.copy(
            editorLines = next,
            activeLineIdx = nextActive,
            editorFoldedLines = nextFolded,
            dirtyPaths = state.dirtyPaths + page.path,
            editorNotice = BrulionMobileI18n.t(state.locale, "editor.block_deleted"),
        )
        return true
    }

    fun insertBlockAfter(idx: Int, text: String = "- "): Boolean {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return false
        val page = state.activePage ?: return false
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        val rawInsertAt = (idx + 1).coerceIn(0, state.editorLines.size)
        val insertAt = if (fm != null && rawInsertAt <= fm.last) fm.last + 1 else rawInsertAt
        val next = state.editorLines.toMutableList()
        next.add(insertAt, text)
        val nextFolded = state.editorFoldedLines.map { if (it >= insertAt) it + 1 else it }.toSet()
        state = state.copy(
            editorLines = next,
            activeLineIdx = insertAt,
            editorFoldedLines = nextFolded,
            dirtyPaths = state.dirtyPaths + page.path,
            statusMessage = "Added block",
        )
        return true
    }

    private fun remapFoldedAfterSwap(folded: Set<Int>, a: Int, b: Int): Set<Int> =
        folded.map { line ->
            when (line) {
                a -> b
                b -> a
                else -> line
            }
        }.toSet()

    /** Validates and opens a clickable `[[wikilink]]` target inside the vault jail. */
    fun openWikilink(rawTarget: String): Boolean {
        if (state.appLocked) return false
        val safeTarget = BrulionVaultPathValidator.validateWikilinkTarget(rawTarget)
        if (safeTarget == null) {
            val msg = BrulionMobileI18n.t(state.locale, "editor.wikilink_blocked")
            state = state.copy(editorNotice = msg, statusMessage = msg)
            return false
        }
        val lower = safeTarget.lowercase()
        val withMd = if (lower.endsWith(".md") || lower.endsWith(".mdenc")) lower else "$lower.md"
        val resolved = state.pages.firstOrNull { p ->
            val pLower = p.path.lowercase()
            val base = pLower.substringAfterLast('/')
            val stem = base.removeSuffix(".mdenc").removeSuffix(".md")
            pLower == lower ||
                pLower == withMd ||
                base == lower ||
                base == withMd ||
                stem == lower ||
                p.title.equals(safeTarget, ignoreCase = true)
        }
        if (resolved == null) {
            val msg = "${BrulionMobileI18n.t(state.locale, "editor.wikilink_not_found")}: $safeTarget"
            state = state.copy(editorNotice = msg, statusMessage = msg)
            return false
        }
        openPage(resolved.path)
        return true
    }

    /** Navigates to Search filtered by a clicked inline `#tag`. */
    fun openTagSearch(tag: String) {
        if (state.appLocked) return
        val clean = tag.trim().removePrefix("#")
        if (clean.isEmpty()) return
        state = state.copy(searchQuery = "#$clean")
        navigate(MobileDestination.Search)
    }

    fun toggleBlockTask(idx: Int) {
        if (state.appLocked || isActiveNoteLockedEncrypted()) return
        val page = state.activePage ?: return
        if (idx !in state.editorLines.indices) return
        val fm = BrulionMarkdownCodec.frontmatterLineRange(state.editorLines)
        if (fm != null && idx in fm) return
        val next = state.editorLines.toMutableList()
        next[idx] = BrulionMarkdownCodec.toggleTaskLine(next[idx])
        state = state.copy(
            editorLines = next,
            dirtyPaths = state.dirtyPaths + page.path,
        )
    }

    fun saveCurrentPage(): Boolean {
        if (state.appLocked) return false
        val page = state.activePage ?: return false
        val isEncPath = page.path.trim().lowercase().endsWith(".mdenc")
        if ((state.activeNoteEncrypted || page.encrypted || isEncPath) && !state.activeNoteUnlocked) {
            state = state.copy(
                encryptionError = BrulionMobileI18n.t(state.locale, "e2ee.state_encrypted_locked"),
                statusMessage = BrulionMobileI18n.errorMsg(state.locale, "save", page.path),
            )
            return false
        }
        val baseMd = BrulionBlockParser.assembleMarkdown(state.editorTitle, state.editorLines)
        val trimmedEnding = if (state.editorHasTrailingNewline) baseMd else baseMd.trimEnd('\n')
        val md = if (state.editorLineEnding == "\r\n") trimmedEnding.replace("\n", "\r\n") else trimmedEnding
        val updated = engine.writePage(page.path, md) ?: run {
            state = state.copy(statusMessage = BrulionMobileI18n.errorMsg(state.locale, "save", page.path))
            if (isEncPath || state.activeNoteEncrypted) {
                refreshEncryptionStatus(page.path)
            }
            return false
        }
        val updatedEncrypted = updated.encrypted || updated.path.trim().lowercase().endsWith(".mdenc")
        val updatedLocked = updatedEncrypted && !updated.unlocked
        val outline = if (updatedLocked) emptyList() else engine.pageOutline(updated.path)
        val (backlinks, forward) = if (updatedLocked) {
            emptyList<String>() to emptyList()
        } else {
            engine.pageBacklinks(updated.path)
        }
        state = state.copy(
            activePage = if (updatedLocked) updated.copy(content = "") else updated,
            activeOutline = outline,
            activeBacklinks = backlinks,
            activeForwardLinks = forward,
            editorLines = if (updatedLocked) emptyList() else state.editorLines,
            activeNoteEncrypted = updatedEncrypted,
            activeNoteUnlocked = updatedEncrypted && updated.unlocked,
            activeNoteEncryptionHint = if (updatedEncrypted) updated.encryptionHint else state.activeNoteEncryptionHint,
            dirtyPaths = state.dirtyPaths - page.path,
            statusMessage = "${BrulionMobileI18n.t(state.locale, "editor.saved")} ${BrulionMobileI18n.quote(state.locale, updated.title)}",
        )
        refreshAll()
        return true
    }

    fun discardCurrentEdits() {
        val page = state.activePage ?: return
        state = state.copy(dirtyPaths = state.dirtyPaths - page.path)
        openPageImmediate(page.path)
        state = state.copy(statusMessage = BrulionMobileI18n.t(state.locale, "editor.discard"))
    }

    fun confirmSaveAndLeave() {
        if (!saveCurrentPage()) return
        val action = state.pendingLeave
        state = state.copy(pendingLeave = null)
        when (action) {
            is PendingMobileLeave.OpenPage -> openPageImmediate(action.path)
            is PendingMobileLeave.Navigate -> navigateImmediate(action.destination)
            PendingMobileLeave.Back -> popBackImmediate()
            PendingMobileLeave.CreateNewPage -> createNewPageImmediate()
            null -> {}
        }
    }

    fun confirmDiscardAndLeave() {
        val curPath = state.activePage?.path
        val action = state.pendingLeave
        state = state.copy(
            pendingLeave = null,
            dirtyPaths = if (curPath != null) state.dirtyPaths - curPath else state.dirtyPaths,
        )
        when (action) {
            is PendingMobileLeave.OpenPage -> openPageImmediate(action.path)
            is PendingMobileLeave.Navigate -> navigateImmediate(action.destination)
            PendingMobileLeave.Back -> popBackImmediate()
            PendingMobileLeave.CreateNewPage -> createNewPageImmediate()
            null -> {}
        }
    }

    fun cancelPendingLeave() {
        state = state.copy(pendingLeave = null)
    }

    fun createNewPage() {
        if (state.isCurrentPageDirty) {
            state = state.copy(
                drawerOpen = false,
                pendingLeave = PendingMobileLeave.CreateNewPage,
            )
            return
        }
        createNewPageImmediate()
    }

    private fun createNewPageImmediate() {
        val title = "${BrulionMobileI18n.t(state.locale, "common.untitled")} ${newPageSeq++}"
        val path = "Notes/$title.md"
        val created = engine.createPage(path, "# $title\n\n- \n")
        if (created != null) {
            refreshAll()
            openPageImmediate(created.path)
            state = state.copy(statusMessage = title)
        }
    }

    fun updateCaptureInput(text: String) {
        state = state.copy(captureInput = text)
    }

    fun submitCapture() {
        val text = state.captureInput.trim()
        if (text.isEmpty()) return
        if (engine.captureJournal(text)) {
            state = state.copy(captureInput = "", statusMessage = "Captured to today's journal")
            refreshAll()
        }
    }

    fun toggleTaskRow(path: String, lineIdx: Int) {
        if (engine.toggleTask(path, lineIdx)) {
            refreshAll()
            if (
                state.destination == MobileDestination.Page &&
                state.activePage?.path == path &&
                !state.isCurrentPageDirty
            ) {
                openPageImmediate(path)
            }
            state = state.copy(statusMessage = "Updated task")
        }
    }

    fun toggleShowCompletedTasks() {
        state = state.copy(showCompletedTasks = !state.showCompletedTasks)
    }

    fun updatePageFilter(q: String) {
        state = state.copy(pageFilter = q)
    }

    fun updateSearchQuery(q: String) {
        state = state.copy(searchQuery = q)
        runSearch()
    }

    fun runSearch() {
        val hits = engine.search(state.searchQuery)
        state = state.copy(searchHits = hits)
    }

    fun verifyCryptoTcb() {
        val tcb = engine.verifyCryptoTcb()
        state = state.copy(cryptoTcb = tcb, statusMessage = tcb.lockStatusSummary)
    }

    fun openAuxiliaryView(view: MobileAuxiliaryView) {
        if (state.appLocked) return
        state = state.copy(
            activeAuxiliaryView = view,
            drawerOpen = false,
            inspectorOpen = false,
            statusMessage = BrulionMobileI18n.auxiliaryViewLabel(state.locale, view),
        )
        when (view) {
            MobileAuxiliaryView.LogsView -> refreshLogs()
            MobileAuxiliaryView.BackupsView -> refreshBackups()
            else -> {}
        }
    }

    fun closeAuxiliaryView() {
        state = state.copy(activeAuxiliaryView = null)
    }

    fun selectSettingsSection(section: MobileSettingsSection) {
        state = state.copy(activeSettingsSection = section)
        when (section) {
            MobileSettingsSection.Security -> {
                refreshLockStatus()
                state.activePage?.path?.let { refreshEncryptionStatus(it) }
            }
            MobileSettingsSection.Reminders -> runHostCommand("reminders_status", "{}")
            MobileSettingsSection.Backups -> refreshBackups()
            MobileSettingsSection.System -> runHostCommand("blood_engine_status", "{}")
            else -> {}
        }
    }

    fun selectExtension(extensionId: String) {
        val trimmed = extensionId.trim()
        if (trimmed.isEmpty()) return
        state = state.copy(activeExtensionId = trimmed)
        navigate(MobileDestination.Extension)
    }

    fun updateWebViewerUrl(url: String) {
        state = state.copy(webViewerUrl = url.trim())
    }

    fun updatePdfViewerPath(path: String) {
        state = state.copy(
            pdfViewerPath = path.trim(),
            pdfCurrentPage = 1,
            pdfRenderedPngBytes = null,
            pdfRenderedWidth = 0,
            pdfRenderedHeight = 0,
            pdfRenderedPage = 0,
            pdfRenderStatus = "",
            pdfRenderError = "",
        )
    }

    fun pdfPrevPage() {
        val next = (state.pdfCurrentPage - 1).coerceAtLeast(1)
        if (next == state.pdfCurrentPage) return
        state = state.copy(pdfCurrentPage = next, pdfRenderError = "")
    }

    fun pdfNextPage() {
        val maxPage = state.pdfInfo?.pageCount?.takeIf { it > 0 } ?: Int.MAX_VALUE
        val next = (state.pdfCurrentPage + 1).coerceAtMost(maxPage)
        if (next == state.pdfCurrentPage) return
        state = state.copy(pdfCurrentPage = next, pdfRenderError = "")
    }

    fun pdfZoomOut() {
        val next = (state.pdfZoomPercent - 25).coerceIn(50, 300)
        state = state.copy(pdfZoomPercent = next)
    }

    fun pdfZoomIn() {
        val next = (state.pdfZoomPercent + 25).coerceIn(50, 300)
        state = state.copy(pdfZoomPercent = next)
    }

    private fun clearPdfPreviewState(errorMessage: String = ""): MobileUiState =
        state.copy(
            pdfRenderedPngBytes = null,
            pdfRenderedWidth = 0,
            pdfRenderedHeight = 0,
            pdfRenderedPage = 0,
            pdfRenderStatus = "",
            pdfRenderError = errorMessage,
        )

    /**
     * Triggers host-side PDF page rasterization via `brulion_session_host_effect`
     * (`host_pdf_codec_required` / `op = "pdf_render_page"`).
     * Enforces App Lock, vault-jail relative path validation, and strict 8-byte PNG signature
     * + IHDR validation before surfacing any rendered bytes. Clears stale images on any error.
     */
    fun renderPdfPageWithHostEffect(
        path: String = state.pdfViewerPath,
        page: Int = state.pdfCurrentPage,
        zoomPercent: Int = state.pdfZoomPercent,
        pdfBase64: String? = null,
    ): RpcResponse {
        val safePage = page.coerceAtLeast(1)
        val safeZoom = zoomPercent.coerceIn(50, 300)
        val dpi = ((150 * safeZoom) / 100).coerceIn(36, 300)

        if (state.appLocked) {
            val err = BrulionMobileI18n.t(state.locale, "pdf.app_locked")
            state = clearPdfPreviewState(err).copy(
                domainErrors = state.domainErrors + ("pdf" to err),
                statusMessage = err,
            )
            return RpcResponse(ok = false, json = BrulionJson.objectOf("code" to "app_locked", "message" to err), error = err)
        }

        val safePath = BrulionVaultPathValidator.validateRelativePath(path)
        if (safePath == null) {
            val err = BrulionMobileI18n.t(state.locale, "pdf.invalid_path")
            state = clearPdfPreviewState(err).copy(
                domainErrors = state.domainErrors + ("pdf" to err),
                statusMessage = err,
            )
            return RpcResponse(ok = false, json = BrulionJson.objectOf("code" to "invalid_path", "message" to err), error = err)
        }

        // Clear any stale preview before invoking the host executor.
        state = clearPdfPreviewState("").copy(
            pdfCurrentPage = safePage,
            pdfZoomPercent = safeZoom,
        )

        val payloadFields = mutableListOf<Pair<String, Any?>>(
            "op" to "pdf_render_page",
            "path" to safePath,
            "page" to safePage,
            "dpi" to dpi,
        )
        if (!pdfBase64.isNullOrBlank()) {
            payloadFields.add("pdfBase64" to pdfBase64)
        }
        val rep = engine.hostEffect("host_pdf_codec_required", BrulionJson.objectFrom(payloadFields))
        val parsedObj = BrulionJson.unwrap(rep.json) as? BrulionJsonValue.Obj
        val errorCode = parsedObj?.str("code", "error_code", "error").orEmpty()
        val hasLogicalErr = !rep.ok ||
            parsedObj?.bool("ok") == false ||
            errorCode.isNotBlank() && parsedObj?.str("pngBase64", "png_base64").isNullOrBlank()

        if (hasLogicalErr) {
            val msg = when {
                errorCode == "app_locked" -> BrulionMobileI18n.t(state.locale, "pdf.app_locked")
                errorCode == "host_pdf_renderer_unavailable" ||
                    errorCode == "host_pdf_codec_required" ||
                    rep.json.contains("host_pdf_renderer_unavailable") ||
                    rep.json.contains("host_pdf_codec_required") ->
                    BrulionMobileI18n.t(state.locale, "pdf.renderer_unavailable")
                else -> humanErrorMessage(rep).ifBlank { BrulionMobileI18n.t(state.locale, "pdf.render_failed") }
            }
            state = clearPdfPreviewState(msg).copy(
                domainErrors = state.domainErrors + ("pdf" to msg),
                hostStatusBanner = HostReplyClassifier.classify("pdf_render_page", if (rep.ok) RpcResponse(false, rep.json, msg) else rep),
                statusMessage = msg,
            )
            return if (rep.ok) RpcResponse(false, rep.json, msg) else rep
        }

        val pngB64 = parsedObj?.str("pngBase64", "png_base64").orEmpty()
        val decoded = BrulionPdfPngValidator.decodeAndValidatePng(pngB64)
        if (decoded == null) {
            val msg = BrulionMobileI18n.t(state.locale, "pdf.invalid_png")
            state = clearPdfPreviewState(msg).copy(
                domainErrors = state.domainErrors + ("pdf" to msg),
                hostStatusBanner = HostStatusBanner(HostStatusKind.Error, "pdf_render_page", msg),
                statusMessage = msg,
            )
            return RpcResponse(ok = false, json = BrulionJson.objectOf("code" to "invalid_png", "message" to msg), error = msg)
        }

        val (pngBytes, width, height) = decoded
        val rendererName = parsedObj?.str("renderer").orEmpty()
        val status = buildString {
            append(BrulionMobileI18n.t(state.locale, "pdf.rendered_status"))
            append(' ')
            append(safePage)
            append(" · ")
            append(width)
            append('×')
            append(height)
            append(" · ")
            append(safeZoom)
            append('%')
            if (rendererName.isNotBlank()) {
                append(" (")
                append(rendererName)
                append(')')
            }
        }
        state = state.copy(
            pdfRenderedPngBytes = pngBytes,
            pdfRenderedWidth = width,
            pdfRenderedHeight = height,
            pdfRenderedPage = safePage,
            pdfRenderedZoomPercent = safeZoom,
            pdfRenderError = "",
            pdfRenderStatus = status,
            domainErrors = state.domainErrors - "pdf",
            hostStatusBanner = null,
            statusMessage = status,
        )
        return rep
    }

    /** Triggers host-side PDF page rasterization with RFC 8259 JSON-escaped parameters. */
    fun renderPdfPage(
        path: String = state.pdfViewerPath,
        page: Int = 1,
    ): RpcResponse {
        state = clearPdfPreviewState("")
        return runHostCommand(
            "pdf_render_page",
            BrulionJson.objectOf("path" to path, "page" to page),
        )
    }

    /** Triggers host-side remote URL TLS check with RFC 8259 JSON-escaped parameters. */
    fun checkWebViewerUrl(
        url: String = state.webViewerUrl,
    ): RpcResponse = runHostCommand(
        "webpicture_download",
        BrulionJson.objectOf("url" to url),
    )

    /** Dispatches a host command honestly, surfacing `host_tls_required` / `host_runtime_required` banners. */
    fun runHostCommand(command: String, paramsJson: String = "{}"): RpcResponse {
        val rep = engine.hostCall(command, paramsJson)
        val banner = HostReplyClassifier.classify(command, rep)
        state = state.copy(
            hostStatusBanner = banner,
            statusMessage = when (banner.kind) {
                HostStatusKind.HostTlsRequired -> BrulionMobileI18n.t(state.locale, "host.tls_required")
                HostStatusKind.HostRuntimeRequired -> BrulionMobileI18n.t(state.locale, "host.runtime_required")
                HostStatusKind.DelegateRustFfi -> BrulionMobileI18n.t(state.locale, "host.delegate_rust")
                HostStatusKind.Ok -> state.statusMessage
                HostStatusKind.Error -> banner.message
            },
        )
        return rep
    }

    /** Executes an audited Rust `HostEffect` via `brulion_session_host_effect`, failing closed on lock/SSRF/errors. */
    fun runHostEffect(effectKind: String, payloadJson: String = "{}"): RpcResponse {
        val rep = engine.hostEffect(effectKind, payloadJson)
        val banner = HostReplyClassifier.classify(effectKind, rep)
        state = state.copy(
            hostStatusBanner = banner,
            statusMessage = when (banner.kind) {
                HostStatusKind.HostTlsRequired -> BrulionMobileI18n.t(state.locale, "host.tls_required")
                HostStatusKind.HostRuntimeRequired -> BrulionMobileI18n.t(state.locale, "host.runtime_required")
                HostStatusKind.DelegateRustFfi -> BrulionMobileI18n.t(state.locale, "host.delegate_rust")
                HostStatusKind.Ok -> state.statusMessage
                HostStatusKind.Error -> banner.message
            },
        )
        return rep
    }

    fun dismissHostStatusBanner() {
        state = state.copy(hostStatusBanner = null)
    }

    private fun humanErrorMessage(rep: RpcResponse): String =
        BrulionJson.extractHumanMessage(rep.error)
            ?: BrulionJson.extractHumanMessage(rep.json)
            ?: BrulionMobileI18n.t(state.locale, "common.error")

    /** Fetches live JSON payloads from canonical Blood RPCs/host commands and decodes them into typed models. */
    fun refreshDestinationData(dest: MobileDestination) {
        when (dest) {
            MobileDestination.Habits -> {
                val rep = engine.callRpc("habits.summary", "{}")
                val habits = if (rep.ok) BrulionDomainDecoders.decodeHabits(rep.json) else emptyList()
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("habits" to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - "habits" else state.domainErrors + ("habits" to humanErrorMessage(rep)),
                    habits = if (rep.ok) habits else state.habits,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.Flashcards -> {
                val dueRep = engine.callRpc("flashcards.due", "{}")
                val statsRep = engine.callRpc("flashcards.stats", "{}")
                val cards = if (dueRep.ok) BrulionDomainDecoders.decodeFlashcardsDue(dueRep.json) else emptyList()
                val stats = if (statsRep.ok) BrulionDomainDecoders.decodeFlashcardStats(statsRep.json) else null
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("flashcards" to if (dueRep.ok) dueRep.json else ""),
                    domainErrors = if (dueRep.ok) state.domainErrors - "flashcards" else state.domainErrors + ("flashcards" to humanErrorMessage(dueRep)),
                    flashcardsDue = if (dueRep.ok) cards else state.flashcardsDue,
                    flashcardStats = if (statsRep.ok) stats else state.flashcardStats,
                    revealedFlashcardIds = state.revealedFlashcardIds.intersect(cards.map { it.id }.toSet()),
                    hostStatusBanner = if (dueRep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, dueRep),
                )
            }
            MobileDestination.Gym -> {
                val rep = engine.callRpc("gym.summary", "{}")
                val exRep = engine.callRpc("gym.exercises", "{}")
                val summary = if (rep.ok) BrulionDomainDecoders.decodeGymSummary(rep.json) else null
                val exercises = if (exRep.ok) BrulionDomainDecoders.decodeGymExercises(exRep.json) else state.gymExercises
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("gym" to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - "gym" else state.domainErrors + ("gym" to humanErrorMessage(rep)),
                    gymSummary = if (rep.ok) summary else state.gymSummary,
                    gymExercises = exercises,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.Canvas -> {
                val rep = engine.callRpc("canvas.list", "{}")
                val items = if (rep.ok) BrulionDomainDecoders.decodeCanvasList(rep.json) else emptyList()
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("canvas" to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - "canvas" else state.domainErrors + ("canvas" to humanErrorMessage(rep)),
                    canvases = if (rep.ok) items else state.canvases,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.Bases -> {
                val rep = engine.callRpc("bases.list", "{}")
                val items = if (rep.ok) BrulionDomainDecoders.decodeBasesList(rep.json) else emptyList()
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("bases" to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - "bases" else state.domainErrors + ("bases" to humanErrorMessage(rep)),
                    bases = if (rep.ok) items else state.bases,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.Attachments -> {
                val rep = engine.callRpc("attachments.list", "{}")
                val items = if (rep.ok) BrulionDomainDecoders.decodeAttachments(rep.json) else emptyList()
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("attachments" to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - "attachments" else state.domainErrors + ("attachments" to humanErrorMessage(rep)),
                    attachments = if (rep.ok) items else state.attachments,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.Projects -> {
                val threadsRep = engine.hostCall("code_threads_list", "{}")
                val projectsRep = engine.hostCall("code_projects_list", "{}")
                val threads = if (threadsRep.ok) BrulionDomainDecoders.decodeProjectThreads(threadsRep.json, isProject = false) else emptyList()
                val projects = if (projectsRep.ok) BrulionDomainDecoders.decodeProjectThreads(projectsRep.json, isProject = true) else emptyList()
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("projects" to if (threadsRep.ok) threadsRep.json else ""),
                    domainErrors = if (threadsRep.ok) state.domainErrors - "projects" else state.domainErrors + ("projects" to humanErrorMessage(threadsRep)),
                    projectThreads = if (threadsRep.ok) threads else state.projectThreads,
                    codeProjects = if (projectsRep.ok) projects else state.codeProjects,
                    hostStatusBanner = if (threadsRep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, threadsRep),
                )
            }
            MobileDestination.Extensions, MobileDestination.Extension -> {
                val key = if (dest == MobileDestination.Extension) "extension" else "extensions"
                val rep = engine.callRpc("extensions.list", "{}")
                val items = if (rep.ok) BrulionDomainDecoders.decodeExtensions(rep.json) else emptyList()
                state = state.copy(
                    domainPayloads = state.domainPayloads + (key to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - key else state.domainErrors + (key to humanErrorMessage(rep)),
                    extensions = if (rep.ok) items else state.extensions,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.Pdf -> {
                val rep = engine.hostCall("pdf_inspect", BrulionJson.objectOf("path" to state.pdfViewerPath))
                val info = if (rep.ok) BrulionDomainDecoders.decodePdfInspect(rep.json, state.pdfViewerPath) else null
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("pdf" to if (rep.ok) rep.json else ""),
                    domainErrors = if (rep.ok) state.domainErrors - "pdf" else state.domainErrors + ("pdf" to humanErrorMessage(rep)),
                    pdfInfo = if (rep.ok) info else state.pdfInfo,
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            MobileDestination.WebViewer -> {
                val rep = engine.hostCall("blood_engine_status", "{}")
                state = state.copy(
                    domainPayloads = state.domainPayloads + ("webViewer" to if (rep.ok) rep.json else ""),
                    hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
                )
            }
            else -> return
        }
    }

    fun updateHabitNameInput(name: String) {
        state = state.copy(habitNameInput = name)
    }

    fun toggleHabit(name: String, date: String = state.todayIso): RpcResponse {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return RpcResponse(false, "", "Habit name must not be empty")
        val rep = engine.callRpc(
            "habits.toggle",
            BrulionJson.objectOf("name" to trimmed, "date" to date),
        )
        if (rep.ok) {
            state = state.copy(statusMessage = BrulionMobileI18n.t(state.locale, "habits.toggled"))
            refreshDestinationData(MobileDestination.Habits)
            refreshAll()
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("habits" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun createHabit(name: String = state.habitNameInput, schedule: String = "daily"): RpcResponse {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return RpcResponse(false, "", "Habit name must not be empty")
        val rep = engine.callRpc(
            "habits.create",
            BrulionJson.objectOf("name" to trimmed, "schedule" to schedule),
        )
        if (rep.ok) {
            state = state.copy(
                habitNameInput = "",
                statusMessage = BrulionMobileI18n.t(state.locale, "habits.created"),
            )
            refreshDestinationData(MobileDestination.Habits)
            refreshAll()
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("habits" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun flipFlashcard(cardId: String) {
        val next = if (cardId in state.revealedFlashcardIds) {
            state.revealedFlashcardIds - cardId
        } else {
            state.revealedFlashcardIds + cardId
        }
        state = state.copy(revealedFlashcardIds = next)
    }

    fun reviewFlashcard(cardId: String, grade: String): RpcResponse {
        val rep = engine.callRpc(
            "flashcards.review",
            BrulionJson.objectOf("cardId" to cardId, "grade" to grade),
        )
        if (rep.ok) {
            state = state.copy(
                revealedFlashcardIds = state.revealedFlashcardIds - cardId,
                statusMessage = BrulionMobileI18n.t(state.locale, "flashcards.reviewed"),
            )
            refreshDestinationData(MobileDestination.Flashcards)
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("flashcards" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun updateGymExerciseInput(value: String) {
        state = state.copy(gymExerciseInput = value)
    }

    fun updateGymWeightInput(value: String) {
        state = state.copy(gymWeightInput = value)
    }

    fun updateGymRepsInput(value: String) {
        state = state.copy(gymRepsInput = value)
    }

    fun updateGymSetsInput(value: String) {
        state = state.copy(gymSetsInput = value)
    }

    fun updateGymBodyweightInput(value: String) {
        state = state.copy(gymBodyweightInput = value)
    }

    fun logGymSet(
        exercise: String = state.gymExerciseInput,
        weightKg: Double? = state.gymWeightInput.trim().replace(',', '.').toDoubleOrNull(),
        reps: Int? = state.gymRepsInput.trim().toIntOrNull(),
        sets: Int? = state.gymSetsInput.trim().toIntOrNull(),
        date: String = state.todayIso,
    ): RpcResponse {
        val cleanEx = exercise.trim()
        if (cleanEx.isEmpty() || weightKg == null || !weightKg.isFinite() || weightKg < 0.0 || reps == null || reps <= 0 || sets == null || sets <= 0) {
            val err = BrulionMobileI18n.t(state.locale, "common.invalid_number")
            state = state.copy(domainErrors = state.domainErrors + ("gym" to err), statusMessage = err)
            return RpcResponse(false, "", err)
        }
        val rep = engine.callRpc(
            "gym.logSet",
            BrulionJson.objectOf(
                "exercise" to cleanEx,
                "weightKg" to weightKg,
                "reps" to reps,
                "sets" to sets,
                "date" to date,
            ),
        )
        if (rep.ok) {
            state = state.copy(
                gymExerciseInput = "",
                statusMessage = BrulionMobileI18n.t(state.locale, "gym.logged_set"),
            )
            refreshDestinationData(MobileDestination.Gym)
            refreshAll()
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("gym" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun logGymWeight(
        weightKg: Double? = state.gymBodyweightInput.trim().replace(',', '.').toDoubleOrNull(),
        date: String = state.todayIso,
    ): RpcResponse {
        if (weightKg == null || !weightKg.isFinite() || weightKg <= 0.0) {
            val err = BrulionMobileI18n.t(state.locale, "common.invalid_number")
            state = state.copy(domainErrors = state.domainErrors + ("gym" to err), statusMessage = err)
            return RpcResponse(false, "", err)
        }
        val rep = engine.callRpc(
            "gym.logWeight",
            BrulionJson.objectOf("weightKg" to weightKg, "date" to date),
        )
        if (rep.ok) {
            state = state.copy(
                gymBodyweightInput = "",
                statusMessage = BrulionMobileI18n.t(state.locale, "gym.logged_weight"),
            )
            refreshDestinationData(MobileDestination.Gym)
            refreshAll()
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("gym" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun inspectCanvas(path: String): RpcResponse {
        val rep = engine.callRpc("canvas.read", BrulionJson.objectOf("path" to path))
        if (rep.ok) {
            state = state.copy(
                selectedCanvasSummary = BrulionDomainDecoders.decodeCanvasSummary(path, rep.json),
                domainErrors = state.domainErrors - "canvas",
            )
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("canvas" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun evaluateBase(path: String): RpcResponse {
        val rep = engine.callRpc("bases.evaluate", BrulionJson.objectOf("path" to path))
        if (rep.ok) {
            state = state.copy(
                activeBaseEvaluation = BrulionDomainDecoders.decodeBaseEvaluation(path, rep.json),
                basePendingCellEdits = emptyMap(),
                baseAddedRows = emptyList(),
                baseDeletedRowPaths = emptySet(),
                baseNewRowPathInput = "",
                baseDirty = false,
                baseSaveError = "",
                baseSaveNotice = "",
                domainErrors = state.domainErrors - "bases",
            )
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("bases" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun updateBaseFilterQuery(query: String) {
        state = state.copy(baseFilterQuery = query)
    }

    fun toggleBaseSort(columnKey: String) {
        val clean = columnKey.trim()
        if (clean.isEmpty()) return
        if (state.baseSortColumn == clean) {
            if (state.baseSortAscending) {
                state = state.copy(baseSortAscending = false)
            } else {
                state = state.copy(baseSortColumn = "", baseSortAscending = true)
            }
        } else {
            state = state.copy(baseSortColumn = clean, baseSortAscending = true)
        }
    }

    fun updateBaseNewRowPathInput(path: String) {
        state = state.copy(baseNewRowPathInput = path, baseSaveError = "")
    }

    /** Returns the live editable view of rows (merged pending edits, added/deleted rows, filter, sort). */
    fun visibleBaseRows(): List<BaseRowItem> {
        val eval = state.activeBaseEvaluation ?: return emptyList()
        val combined = buildList {
            for (row in eval.rows) {
                if (row.path !in state.baseDeletedRowPaths) add(row)
            }
            for (row in state.baseAddedRows) {
                if (row.path !in state.baseDeletedRowPaths) add(row)
            }
        }.map { row ->
            val cellMap = LinkedHashMap<String, String>()
            for ((k, v) in row.cells) cellMap[k] = v
            for (col in eval.columns) {
                val edit = state.basePendingCellEdits[row.path to col.key]
                if (edit != null) cellMap[col.key] = edit
            }
            for ((pair, v) in state.basePendingCellEdits) {
                if (pair.first == row.path) cellMap[pair.second] = v
            }
            BaseRowItem(path = row.path, cells = cellMap.entries.map { it.key to it.value })
        }

        val q = state.baseFilterQuery.trim().lowercase()
        val filtered = if (q.isEmpty()) {
            combined
        } else {
            combined.filter { row ->
                row.path.lowercase().contains(q) ||
                    row.cells.any { (_, v) -> v.lowercase().contains(q) }
            }
        }

        val sortCol = state.baseSortColumn
        if (sortCol.isEmpty()) return filtered
        val comparator = Comparator<BaseRowItem> { a, b ->
            val av = if (sortCol == "file.name" || sortCol == "file.path") {
                a.path
            } else {
                a.cells.firstOrNull { it.first == sortCol }?.second.orEmpty()
            }
            val bv = if (sortCol == "file.name" || sortCol == "file.path") {
                b.path
            } else {
                b.cells.firstOrNull { it.first == sortCol }?.second.orEmpty()
            }
            val an = av.trim().replace(',', '.').toDoubleOrNull()
            val bn = bv.trim().replace(',', '.').toDoubleOrNull()
            val cmp = if (an != null && bn != null && an.isFinite() && bn.isFinite()) {
                an.compareTo(bn)
            } else {
                av.lowercase().compareTo(bv.lowercase())
            }
            if (state.baseSortAscending) cmp else -cmp
        }
        return filtered.sortedWith(comparator)
    }

    private fun isBaseColumnReadOnly(columnKey: String): Boolean {
        if (columnKey.startsWith("file.", ignoreCase = true) || columnKey.startsWith("formula.", ignoreCase = true)) {
            return true
        }
        val col = state.activeBaseEvaluation?.columns?.firstOrNull { it.key == columnKey }
        return col?.readOnly == true
    }

    fun editBaseCell(rowPath: String, columnKey: String, value: String): Boolean {
        if (state.appLocked) return false
        if (state.activeBaseEvaluation == null) return false
        if (isBaseColumnReadOnly(columnKey)) {
            val err = BrulionMobileI18n.t(state.locale, "bases.readonly_cell")
            state = state.copy(baseSaveError = err, statusMessage = err)
            return false
        }
        val nextEdits = state.basePendingCellEdits + ((rowPath to columnKey) to value)
        state = state.copy(
            basePendingCellEdits = nextEdits,
            baseDirty = true,
            baseSaveError = "",
            baseSaveNotice = "",
        )
        return true
    }

    fun addBaseRow(rawPath: String = state.baseNewRowPathInput): Boolean {
        if (state.appLocked) return false
        val eval = state.activeBaseEvaluation ?: return false
        val validated = BrulionVaultPathValidator.validateRelativePath(rawPath)
        if (validated == null) {
            val err = BrulionMobileI18n.t(state.locale, "bases.invalid_row_path")
            state = state.copy(baseSaveError = err, statusMessage = err)
            return false
        }
        val finalPath = if (validated.lowercase().endsWith(".md")) validated else "$validated.md"
        val existingLower = buildSet {
            eval.rows.forEach { if (it.path !in state.baseDeletedRowPaths) add(it.path.lowercase()) }
            state.baseAddedRows.forEach { if (it.path !in state.baseDeletedRowPaths) add(it.path.lowercase()) }
        }
        if (finalPath.lowercase() in existingLower) {
            val err = BrulionMobileI18n.t(state.locale, "bases.duplicate_row")
            state = state.copy(baseSaveError = err, statusMessage = err)
            return false
        }
        val cells = eval.columns.map { col ->
            col.key to when {
                col.key.equals("file.name", ignoreCase = true) -> BrulionFormatters.fileDisplayName(finalPath).removeSuffix(".md")
                col.key.equals("file.path", ignoreCase = true) -> finalPath
                else -> ""
            }
        }
        state = state.copy(
            baseAddedRows = state.baseAddedRows + BaseRowItem(path = finalPath, cells = cells),
            baseDeletedRowPaths = state.baseDeletedRowPaths - finalPath,
            baseNewRowPathInput = "",
            baseDirty = true,
            baseSaveError = "",
            baseSaveNotice = "",
        )
        return true
    }

    fun deleteBaseRow(rowPath: String): Boolean {
        if (state.appLocked) return false
        if (state.activeBaseEvaluation == null) return false
        val wasAdded = state.baseAddedRows.any { it.path == rowPath }
        val nextAdded = state.baseAddedRows.filterNot { it.path == rowPath }
        val nextDeleted = if (wasAdded) state.baseDeletedRowPaths else state.baseDeletedRowPaths + rowPath
        val nextEdits = state.basePendingCellEdits.filterKeys { it.first != rowPath }
        val stillDirty = nextEdits.isNotEmpty() || nextAdded.isNotEmpty() || nextDeleted.isNotEmpty()
        state = state.copy(
            baseAddedRows = nextAdded,
            baseDeletedRowPaths = nextDeleted,
            basePendingCellEdits = nextEdits,
            baseDirty = stillDirty,
            baseSaveError = "",
            baseSaveNotice = "",
        )
        return true
    }

    fun discardBaseEdits() {
        state = state.copy(
            basePendingCellEdits = emptyMap(),
            baseAddedRows = emptyList(),
            baseDeletedRowPaths = emptySet(),
            baseNewRowPathInput = "",
            baseDirty = false,
            baseSaveError = "",
            baseSaveNotice = "",
        )
    }

    private fun hasRpcLogicalError(rep: RpcResponse): Boolean {
        if (!rep.ok) return true
        val parsed = BrulionJson.unwrap(rep.json) as? BrulionJsonValue.Obj ?: return false
        if (parsed.bool("ok") == false) return true
        if (parsed.str("error", "error_code") != null) return true
        if (parsed.str("code") != null && parsed.str("message") != null) return true
        return false
    }

    private fun buildUpdatedBaseYaml(eval: BaseEvaluationItem, addedRows: List<BaseRowItem>, deletedPaths: Set<String>): String {
        val baseYaml = eval.rawYaml.trim().ifBlank {
            buildString {
                appendLine("views:")
                appendLine("  - type: table")
                appendLine("    name: All")
                if (eval.columns.isNotEmpty()) {
                    appendLine("    order:")
                    eval.columns.forEach { appendLine("      - ${it.key}") }
                }
            }.trimEnd()
        }
        val sb = StringBuilder(baseYaml)
        if (addedRows.isNotEmpty()) {
            sb.append("\n# added_rows: ")
            sb.append(addedRows.joinToString(",") { it.path })
        }
        if (deletedPaths.isNotEmpty()) {
            sb.append("\n# excluded_rows: ")
            sb.append(deletedPaths.joinToString(",") { it })
        }
        sb.append('\n')
        return sb.toString()
    }

    /**
     * Persists pending cell edits via `bases.saveCells` and structural changes via `bases.save`.
     * Preserves `baseDirty = true` and every failed edit honestly when any backend call fails.
     */
    fun saveBaseChanges(): Boolean {
        if (state.appLocked) return false
        val eval = state.activeBaseEvaluation ?: return false
        if (!state.baseDirty && state.basePendingCellEdits.isEmpty() && state.baseAddedRows.isEmpty() && state.baseDeletedRowPaths.isEmpty()) {
            return true
        }
        state = state.copy(baseSaving = true, baseSaveError = "", baseSaveNotice = "")

        val remainingEdits = LinkedHashMap<Pair<String, String>, String>(state.basePendingCellEdits)
        var firstError: String? = null

        // 1. Structural changes (added/deleted rows) via `bases.save`
        val hasStructural = state.baseAddedRows.isNotEmpty() || state.baseDeletedRowPaths.isNotEmpty()
        var nextHash = eval.hash
        var remainingAdded = state.baseAddedRows
        var remainingDeleted = state.baseDeletedRowPaths
        if (hasStructural) {
            val updatedYaml = buildUpdatedBaseYaml(eval, state.baseAddedRows, state.baseDeletedRowPaths)
            val fields = mutableListOf<Pair<String, Any?>>(
                "path" to eval.path,
                "yaml" to updatedYaml,
            )
            if (eval.hash.isNotBlank()) {
                fields.add("expectedHash" to eval.hash)
            }
            val saveRep = engine.callRpc("bases.save", BrulionJson.objectFrom(fields))
            if (hasRpcLogicalError(saveRep)) {
                firstError = humanErrorMessage(saveRep).ifBlank { BrulionMobileI18n.t(state.locale, "bases.save_failed") }
            } else {
                val parsedObj = BrulionJson.unwrap(saveRep.json) as? BrulionJsonValue.Obj
                nextHash = parsedObj?.str("hash")?.takeIf { it.isNotBlank() } ?: nextHash
                remainingAdded = emptyList()
                remainingDeleted = emptySet()
            }
        }

        // 2. Inline cell edits via `bases.saveCells`
        val originalByPath = eval.rows.associate { row ->
            row.path to row.cells.toMap()
        }
        for ((keyPair, newValue) in state.basePendingCellEdits) {
            val (rowPath, colKey) = keyPair
            if (isBaseColumnReadOnly(colKey)) {
                firstError = firstError ?: BrulionMobileI18n.t(state.locale, "bases.readonly_cell")
                continue
            }
            val originalValue = originalByPath[rowPath]?.get(colKey).orEmpty()
            val payload = BrulionJson.objectOf(
                "pageId" to rowPath,
                "key" to colKey,
                "value" to newValue,
                "expectedValue" to originalValue,
            )
            val cellRep = engine.callRpc("bases.saveCells", payload)
            if (hasRpcLogicalError(cellRep)) {
                firstError = firstError ?: humanErrorMessage(cellRep).ifBlank { BrulionMobileI18n.t(state.locale, "bases.save_failed") }
            } else {
                remainingEdits.remove(keyPair)
            }
        }

        if (firstError != null) {
            state = state.copy(
                baseSaving = false,
                basePendingCellEdits = remainingEdits,
                baseAddedRows = remainingAdded,
                baseDeletedRowPaths = remainingDeleted,
                baseDirty = true,
                baseSaveError = firstError,
                domainErrors = state.domainErrors + ("bases" to firstError),
                statusMessage = firstError,
            )
            return false
        }

        val updatedRows = buildList {
            for (row in eval.rows) {
                if (row.path !in state.baseDeletedRowPaths) {
                    val map = LinkedHashMap<String, String>()
                    row.cells.forEach { (k, v) -> map[k] = v }
                    state.basePendingCellEdits.forEach { (pair, v) ->
                        if (pair.first == row.path) map[pair.second] = v
                    }
                    add(BaseRowItem(row.path, map.entries.map { it.key to it.value }))
                }
            }
            for (row in state.baseAddedRows) {
                val map = LinkedHashMap<String, String>()
                row.cells.forEach { (k, v) -> map[k] = v }
                state.basePendingCellEdits.forEach { (pair, v) ->
                    if (pair.first == row.path) map[pair.second] = v
                }
                add(BaseRowItem(row.path, map.entries.map { it.key to it.value }))
            }
        }
        val notice = BrulionMobileI18n.t(state.locale, "bases.saved")
        state = state.copy(
            activeBaseEvaluation = eval.copy(rows = updatedRows, hash = nextHash),
            baseSaving = false,
            basePendingCellEdits = emptyMap(),
            baseAddedRows = emptyList(),
            baseDeletedRowPaths = emptySet(),
            baseDirty = false,
            baseSaveError = "",
            baseSaveNotice = notice,
            domainErrors = state.domainErrors - "bases",
            statusMessage = notice,
        )
        return true
    }

    fun updateAttachmentFilter(query: String) {
        state = state.copy(attachmentFilter = query)
    }

    fun toggleExtension(extId: String, enabled: Boolean): RpcResponse {
        val rep = engine.callRpc(
            "extensions.toggle",
            BrulionJson.objectOf("extId" to extId, "enabled" to enabled),
        )
        if (rep.ok) {
            refreshDestinationData(state.destination)
        } else {
            state = state.copy(
                domainErrors = state.domainErrors + ("extensions" to humanErrorMessage(rep)),
                statusMessage = humanErrorMessage(rep),
            )
        }
        return rep
    }

    fun updateExtensionCommandInput(commandId: String) {
        state = state.copy(extensionCommandInput = commandId)
    }

    fun runExtensionCommand(
        extId: String = state.activeExtensionId,
        commandId: String = state.extensionCommandInput,
        args: String = "",
    ): RpcResponse {
        val cleanCmd = commandId.trim()
        if (cleanCmd.isEmpty()) return RpcResponse(false, "", "Command ID must not be empty")
        val rep = engine.callRpc(
            "extensions.runCommand",
            BrulionJson.objectOf("extId" to extId, "commandId" to cleanCmd, "args" to args),
        )
        val msg = if (rep.ok) {
            BrulionJson.extractHumanMessage(rep.json) ?: BrulionMobileI18n.t(state.locale, "ext.command_ran")
        } else {
            humanErrorMessage(rep)
        }
        state = state.copy(
            extensionCommandMessage = msg,
            statusMessage = msg,
            hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify("extensions.runCommand", rep),
        )
        return rep
    }

    fun updateLockPinInput(pin: String) {
        state = state.copy(lockPinInput = pin, lockError = "")
    }

    fun updateLockConfigNewPin(pin: String) {
        state = state.copy(lockConfigNewPin = pin, lockError = "")
    }

    fun updateLockConfigCurrentPin(pin: String) {
        state = state.copy(lockConfigCurrentPin = pin, lockError = "")
    }

    fun updateEncryptionPasswordInput(password: String) {
        state = state.copy(encryptionPasswordInput = password, encryptionError = "")
    }

    /** Queries audited Rust `lock.status` and strictly syncs Blood's reminder redaction gate. */
    fun refreshLockStatus(nowEpochSec: Long = clock.nowEpochSec()): RpcResponse {
        val rep = engine.callRpc("lock.status", "{}")
        if (!rep.ok || rep.json.isBlank()) {
            state = state.copy(
                lockError = rep.error.ifBlank { BrulionMobileI18n.t(state.locale, "lock.status_error") },
            )
            return rep
        }
        val locked = extractJsonBooleanField(rep.json, "locked") ?: state.appLocked
        val configured = extractJsonBooleanField(rep.json, "pinConfigured")
            ?: extractJsonBooleanField(rep.json, "configured")
            ?: state.lockConfigured
        val enabled = extractJsonBooleanField(rep.json, "enabled") ?: state.lockEnabled
        val hint = extractJsonStringField(rep.json, "hint") ?: ""
        val failures = extractJsonLongField(rep.json, "failedAttempts")?.toInt() ?: 0
        val retryMs = extractJsonLongField(rep.json, "retryAfterMs") ?: 0L
        val keyringCount = extractJsonLongField(rep.json, "keyringCount")?.toInt() ?: state.encryptionKeyringCount

        // Always keep Blood's reminder redaction strictly synchronized with audited Rust lock.status.
        val syncAction = if (locked) "{\"action\":\"lock_app\"}" else "{\"action\":\"unlock_app\"}"
        engine.uiAction(syncAction)
        val nextRem = queryNextDueReminder(nowEpochSec)

        state = state.copy(
            appLocked = locked,
            lockConfigured = configured,
            lockEnabled = enabled,
            lockHint = hint,
            lockFailedAttempts = failures,
            lockRetryAfterMs = retryMs,
            encryptionKeyringCount = keyringCount,
            drawerOpen = if (locked) false else state.drawerOpen,
            inspectorOpen = if (locked) false else state.inspectorOpen,
            activeAuxiliaryView = if (locked) null else state.activeAuxiliaryView,
            pendingLeave = if (locked) null else state.pendingLeave,
            activeNoteUnlocked = if (locked) false else state.activeNoteUnlocked,
            editorSourceMode = if (locked) false else state.editorSourceMode,
            editorFoldedLines = if (locked) emptySet() else state.editorFoldedLines,
            editorNotice = if (locked) "" else state.editorNotice,
            pdfRenderedPngBytes = if (locked) null else state.pdfRenderedPngBytes,
            pdfRenderedWidth = if (locked) 0 else state.pdfRenderedWidth,
            pdfRenderedHeight = if (locked) 0 else state.pdfRenderedHeight,
            pdfRenderedPage = if (locked) 0 else state.pdfRenderedPage,
            pdfRenderStatus = if (locked) "" else state.pdfRenderStatus,
            pdfRenderError = if (locked) "" else state.pdfRenderError,
            basePendingCellEdits = if (locked) emptyMap() else state.basePendingCellEdits,
            baseAddedRows = if (locked) emptyList() else state.baseAddedRows,
            baseDeletedRowPaths = if (locked) emptySet() else state.baseDeletedRowPaths,
            baseNewRowPathInput = if (locked) "" else state.baseNewRowPathInput,
            baseDirty = if (locked) false else state.baseDirty,
            baseSaveError = if (locked) "" else state.baseSaveError,
            baseSaveNotice = if (locked) "" else state.baseSaveNotice,
            activeBaseEvaluation = if (locked) null else state.activeBaseEvaluation,
            nextDueReminder = nextRem,
        )
        return rep
    }

    /** Configures or removes the App Lock PIN via audited Rust `lock.configure`. */
    fun configureAppLock(
        newPassphrase: String? = state.lockConfigNewPin.takeIf { it.isNotEmpty() },
        currentPassphrase: String? = state.lockConfigCurrentPin.takeIf { it.isNotEmpty() },
        removePin: Boolean = false,
        hint: String? = null,
    ): RpcResponse {
        val fields = mutableListOf<Pair<String, Any?>>()
        if (!newPassphrase.isNullOrEmpty()) {
            fields.add("newPassphrase" to newPassphrase)
        }
        if (!currentPassphrase.isNullOrEmpty()) {
            fields.add("currentPassphrase" to currentPassphrase)
        }
        if (removePin) {
            fields.add("removePin" to true)
        }
        if (hint != null) {
            fields.add("hint" to hint)
        }
        val payload = BrulionJson.objectFrom(fields)
        val rep = engine.callRpc("lock.configure", payload)
        if (!rep.ok) {
            val err = extractJsonStringField(rep.json, "message")
                ?: extractJsonStringField(rep.json, "error")
                ?: rep.error.ifBlank { rep.json }
            state = state.copy(lockError = err, statusMessage = err)
            return rep
        }
        val msgKey = if (removePin) "lock.pin_removed" else "lock.pin_saved"
        state = state.copy(
            lockConfigNewPin = "",
            lockConfigCurrentPin = "",
            lockError = "",
            statusMessage = BrulionMobileI18n.t(state.locale, msgKey),
        )
        refreshLockStatus()
        return rep
    }

    /** Locks the session immediately in audited Rust (`lock.lock`) and redacts Blood reminders. */
    fun lockAppNow(nowEpochSec: Long = clock.nowEpochSec()): RpcResponse {
        val rep = engine.callRpc("lock.lock", "{}")
        // Fail closed: even if lock.lock returns an unexpected payload, check Rust status and clear secrets.
        state = state.copy(
            lockPinInput = "",
            lockError = "",
            encryptionPasswordInput = "",
            activeNoteUnlocked = false,
            editorSourceMode = false,
            editorFoldedLines = emptySet(),
            editorNotice = "",
            pdfRenderedPngBytes = null,
            pdfRenderedWidth = 0,
            pdfRenderedHeight = 0,
            pdfRenderedPage = 0,
            pdfRenderStatus = "",
            pdfRenderError = "",
            basePendingCellEdits = emptyMap(),
            baseAddedRows = emptyList(),
            baseDeletedRowPaths = emptySet(),
            baseNewRowPathInput = "",
            baseDirty = false,
            baseSaveError = "",
            baseSaveNotice = "",
            activeBaseEvaluation = null,
            drawerOpen = false,
            inspectorOpen = false,
            activeAuxiliaryView = null,
            pendingLeave = null,
        )
        refreshLockStatus(nowEpochSec)
        val lockedNow = state.appLocked || extractJsonBooleanField(rep.json, "locked") == true
        if (lockedNow) {
            engine.uiAction("{\"action\":\"lock_app\"}")
            val nextRem = queryNextDueReminder(nowEpochSec)
            state = state.copy(
                appLocked = true,
                nextDueReminder = nextRem,
                statusMessage = BrulionMobileI18n.t(state.locale, "reminders.locked_title"),
            )
        }
        return rep
    }

    /** Verifies PIN/passphrase through audited Rust `lock.unlock`. Never bypasses a configured PIN. */
    fun unlockAppWithPin(
        passphrase: String = state.lockPinInput,
        nowEpochSec: Long = clock.nowEpochSec(),
    ): RpcResponse {
        val payload = BrulionJson.objectOf("passphrase" to passphrase)
        val rep = engine.callRpc("lock.unlock", payload)
        val unlocked = rep.ok && extractJsonBooleanField(rep.json, "unlocked") == true
        if (unlocked) {
            state = state.copy(
                lockPinInput = "",
                lockError = "",
                lockFailedAttempts = 0,
                lockRetryAfterMs = 0L,
            )
            refreshLockStatus(nowEpochSec)
            state = state.copy(
                statusMessage = BrulionMobileI18n.t(state.locale, "status.local_ready"),
            )
        } else {
            val failures = extractJsonLongField(rep.json, "failedAttempts")?.toInt() ?: (state.lockFailedAttempts + 1)
            val retryMs = extractJsonLongField(rep.json, "retryAfterMs") ?: 0L
            val err = extractJsonStringField(rep.json, "error")
                ?: extractJsonStringField(rep.json, "message")
                ?: BrulionMobileI18n.t(state.locale, "lock.wrong_pin")
            engine.uiAction("{\"action\":\"lock_app\"}")
            val nextRem = queryNextDueReminder(nowEpochSec)
            state = state.copy(
                appLocked = true,
                lockPinInput = "",
                lockFailedAttempts = failures,
                lockRetryAfterMs = retryMs,
                lockError = err,
                nextDueReminder = nextRem,
                statusMessage = err,
            )
        }
        return rep
    }

    /**
     * Backward-compatible convenience routed strictly through audited Rust `lock.lock` / `lock.unlock`.
     * When a PIN is configured in Rust, `setAppLocked(false)` fails closed and stays locked.
     */
    fun setAppLocked(locked: Boolean, nowEpochSec: Long = clock.nowEpochSec()) {
        if (locked) {
            lockAppNow(nowEpochSec)
        } else {
            unlockAppWithPin(passphrase = "", nowEpochSec = nowEpochSec)
        }
    }

    /** Queries audited Rust `encryption.status` for a note path. */
    fun refreshEncryptionStatus(pageId: String = state.activePage?.path.orEmpty()): RpcResponse? {
        if (pageId.isBlank()) {
            state = state.copy(
                activeNoteEncrypted = false,
                activeNoteUnlocked = false,
                activeNoteEncryptionHint = "",
            )
            return null
        }
        val rep = engine.callRpc("encryption.status", BrulionJson.objectOf("pageId" to pageId))
        if (rep.ok && rep.json.isNotBlank()) {
            val isEnc = extractJsonBooleanField(rep.json, "isEncryptedNote")
                ?: pageId.trim().lowercase().endsWith(".mdenc")
            val isUnlocked = extractJsonBooleanField(rep.json, "isUnlocked") ?: false
            val hint = extractJsonStringField(rep.json, "hint") ?: ""
            val keyringCount = extractJsonLongField(rep.json, "keyringCount")?.toInt() ?: state.encryptionKeyringCount
            state = state.copy(
                activeNoteEncrypted = isEnc,
                activeNoteUnlocked = isUnlocked,
                activeNoteEncryptionHint = hint,
                encryptionKeyringCount = keyringCount,
                encryptionError = "",
            )
        }
        return rep
    }

    /** Encrypts the active note into `.mdenc` using audited Rust ChaCha20-Poly1305 + Argon2id. */
    fun encryptActiveNote(
        password: String = state.encryptionPasswordInput,
        hint: String = "",
    ): RpcResponse {
        val current = state.activePage
            ?: return RpcResponse(ok = false, json = "", error = BrulionMobileI18n.t(state.locale, "e2ee.no_active_note")).also {
                state = state.copy(encryptionError = it.error)
            }
        val fields = mutableListOf<Pair<String, Any?>>(
            "pageId" to current.path,
            "password" to password,
        )
        if (hint.isNotBlank()) {
            fields.add("hint" to hint)
        }
        val rep = engine.callRpc("encryption.encryptNote", BrulionJson.objectFrom(fields))
        val okField = extractJsonBooleanField(rep.json, "ok") ?: false
        val encPageId = extractJsonStringField(rep.json, "pageId").orEmpty()
        if (!rep.ok || !okField || !encPageId.endsWith(".mdenc")) {
            val err = extractJsonStringField(rep.json, "error")
                ?: extractJsonStringField(rep.json, "message")
                ?: rep.error.ifBlank { BrulionMobileI18n.t(state.locale, "e2ee.encrypt_error") }
            state = state.copy(encryptionError = err, statusMessage = err)
            return rep
        }
        val updatedActive = current.copy(
            path = encPageId,
            encrypted = true,
            unlocked = true,
            encryptionHint = hint,
        )
        state = state.copy(
            activePage = updatedActive,
            dirtyPaths = state.dirtyPaths - current.path,
            activeNoteEncrypted = true,
            activeNoteUnlocked = true,
            activeNoteEncryptionHint = hint,
            encryptionPasswordInput = "",
            encryptionError = "",
            encryptionStatusMessage = BrulionMobileI18n.t(state.locale, "e2ee.encrypted_toast"),
            statusMessage = BrulionMobileI18n.t(state.locale, "e2ee.encrypted_toast"),
        )
        refreshEncryptionStatus(encPageId)
        refreshAll()
        return rep
    }

    /** Evicts decrypted note key/content from Rust keyring (`encryption.lockNote`). */
    fun lockActiveNote(pageId: String? = state.activePage?.path): RpcResponse {
        val payload = if (pageId.isNullOrBlank()) "{}" else BrulionJson.objectOf("pageId" to pageId)
        val rep = engine.callRpc("encryption.lockNote", payload)
        val okField = extractJsonBooleanField(rep.json, "ok") ?: false
        val keyringCount = extractJsonLongField(rep.json, "keyringCount")?.toInt() ?: 0
        if (!rep.ok || !okField) {
            val err = extractJsonStringField(rep.json, "error")
                ?: extractJsonStringField(rep.json, "message")
                ?: rep.error.ifBlank { BrulionMobileI18n.t(state.locale, "e2ee.lock_error") }
            state = state.copy(encryptionError = err)
            return rep
        }
        val activePath = state.activePage?.path
        val locksActive = pageId.isNullOrBlank() || pageId == activePath
        val activeEnc = locksActive && state.activeNoteEncrypted
        state = state.copy(
            activePage = if (activeEnc) {
                state.activePage?.copy(content = "", encrypted = true, unlocked = false)
            } else {
                state.activePage
            },
            activeOutline = if (activeEnc) emptyList() else state.activeOutline,
            activeBacklinks = if (activeEnc) emptyList() else state.activeBacklinks,
            activeForwardLinks = if (activeEnc) emptyList() else state.activeForwardLinks,
            dirtyPaths = if (activeEnc && activePath != null) state.dirtyPaths - activePath else state.dirtyPaths,
            activeNoteUnlocked = false,
            encryptionKeyringCount = keyringCount,
            encryptionPasswordInput = "",
            encryptionError = "",
            editorLines = if (activeEnc) emptyList() else state.editorLines,
            encryptionStatusMessage = BrulionMobileI18n.t(state.locale, "e2ee.locked_toast"),
            statusMessage = BrulionMobileI18n.t(state.locale, "e2ee.locked_toast"),
        )
        if (!pageId.isNullOrBlank()) {
            refreshEncryptionStatus(pageId)
        }
        return rep
    }

    /** Unlocks an encrypted `.mdenc` note through audited Rust `encryption.unlockNote`. */
    fun unlockActiveNote(
        password: String = state.encryptionPasswordInput,
        pageId: String = state.activePage?.path.orEmpty(),
    ): RpcResponse {
        if (pageId.isBlank()) {
            return RpcResponse(ok = false, json = "", error = BrulionMobileI18n.t(state.locale, "e2ee.no_active_note")).also {
                state = state.copy(encryptionError = it.error)
            }
        }
        val payload = BrulionJson.objectOf("pageId" to pageId, "password" to password)
        val rep = engine.callRpc("encryption.unlockNote", payload)
        val okField = extractJsonBooleanField(rep.json, "ok") ?: false
        val keyringCount = extractJsonLongField(rep.json, "keyringCount")?.toInt() ?: state.encryptionKeyringCount
        if (!rep.ok || !okField) {
            val err = extractJsonStringField(rep.json, "error")
                ?: extractJsonStringField(rep.json, "message")
                ?: rep.error.ifBlank { BrulionMobileI18n.t(state.locale, "e2ee.unlock_error") }
            state = state.copy(
                activeNoteUnlocked = false,
                encryptionPasswordInput = "",
                encryptionError = err,
                statusMessage = err,
            )
            return rep
        }
        if (pageId == state.activePage?.path) {
            val det = engine.readPage(pageId)
            val unlockedContent = when {
                det != null && det.unlocked -> det.content
                else -> extractJsonStringField(rep.json, "content")
            }
            val restoredLines = if (unlockedContent != null) {
                val raw = unlockedContent.lines()
                val body = mutableListOf<String>()
                raw.forEachIndexed { idx, line ->
                    if (idx == 0 && line.trim().startsWith("# ")) return@forEachIndexed
                    if (body.isEmpty() && line.trim().isEmpty()) return@forEachIndexed
                    body.add(line)
                }
                if (body.isEmpty()) listOf("- ") else body
            } else {
                state.editorLines
            }
            val outline = if (det != null && det.unlocked) engine.pageOutline(det.path) else state.activeOutline
            val (backlinks, forward) = if (det != null && det.unlocked) {
                engine.pageBacklinks(det.path)
            } else {
                state.activeBacklinks to state.activeForwardLinks
            }
            state = state.copy(
                activePage = if (det != null && det.unlocked) det else state.activePage?.copy(encrypted = true, unlocked = true),
                activeOutline = outline,
                activeBacklinks = backlinks,
                activeForwardLinks = forward,
                editorTitle = if (det != null && det.unlocked) det.title else state.editorTitle,
                editorLines = restoredLines,
                activeLineIdx = 0,
                dirtyPaths = state.dirtyPaths - pageId,
                activeNoteEncrypted = true,
                activeNoteUnlocked = true,
                activeNoteEncryptionHint = if (det != null && det.unlocked) det.encryptionHint else state.activeNoteEncryptionHint,
                encryptionKeyringCount = keyringCount,
                encryptionPasswordInput = "",
                encryptionError = "",
                encryptionStatusMessage = BrulionMobileI18n.t(state.locale, "e2ee.unlocked_toast"),
                statusMessage = BrulionMobileI18n.t(state.locale, "e2ee.unlocked_toast"),
            )
        } else {
            state = state.copy(
                encryptionKeyringCount = keyringCount,
                encryptionPasswordInput = "",
                encryptionError = "",
                encryptionStatusMessage = BrulionMobileI18n.t(state.locale, "e2ee.unlocked_toast"),
                statusMessage = BrulionMobileI18n.t(state.locale, "e2ee.unlocked_toast"),
            )
        }
        return rep
    }

    fun setExplicitScreenProtection(enabled: Boolean) {
        state = state.copy(explicitScreenProtection = enabled)
    }

    /** Clears transient PIN/passphrase fields when the Activity moves to the background. */
    fun clearSecretInputs() {
        if (state.lockPinInput.isEmpty() &&
            state.lockConfigNewPin.isEmpty() &&
            state.lockConfigCurrentPin.isEmpty() &&
            state.encryptionPasswordInput.isEmpty()
        ) {
            return
        }
        state = state.copy(
            lockPinInput = "",
            lockConfigNewPin = "",
            lockConfigCurrentPin = "",
            encryptionPasswordInput = "",
        )
    }

    /**
     * Exports safe, non-secret UI and unsaved plaintext draft state for Android `onSaveInstanceState`.
     * Refuses to export active page paths, titles, or drafts whenever App Lock is active or the
     * active note is encrypted (`.mdenc`).
     */
    fun exportSessionSnapshot(): MobileSessionSnapshot {
        val active = state.activePage
        val isProtectedNote = state.activeNoteEncrypted ||
            active?.encrypted == true ||
            active?.path?.trim()?.lowercase()?.endsWith(".mdenc") == true
        val canExportPage = !state.appLocked && active != null && !isProtectedNote
        val canExportDirty = canExportPage && state.isCurrentPageDirty
        return MobileSessionSnapshot(
            darkTheme = state.darkTheme,
            locale = state.locale,
            destination = state.destination,
            activeSettingsSection = state.activeSettingsSection,
            explicitScreenProtection = state.explicitScreenProtection,
            activePagePath = if (canExportPage) active!!.path else null,
            dirtyPagePath = if (canExportDirty) active!!.path else null,
            dirtyTitle = if (canExportDirty) state.editorTitle else "",
            dirtyLines = if (canExportDirty) state.editorLines.toList() else emptyList(),
            dirtyActiveLineIdx = if (canExportDirty) state.activeLineIdx else 0,
        )
    }

    /**
     * Restores safe UI preferences and (only when unlocked and not encrypted) unsaved plaintext
     * drafts across Android process recreation.
     */
    fun restoreSessionSnapshot(snapshot: MobileSessionSnapshot) {
        state = state.copy(
            darkTheme = snapshot.darkTheme,
            locale = snapshot.locale,
            journalDays = localizeJournalDays(state.journalDays, snapshot.locale),
            activeSettingsSection = snapshot.activeSettingsSection,
            explicitScreenProtection = snapshot.explicitScreenProtection,
        )
        // Never bypass App Lock or restore note drafts while locked.
        if (state.appLocked) return

        val dirtyPath = snapshot.dirtyPagePath?.takeIf {
            it.isNotBlank() && !it.trim().lowercase().endsWith(".mdenc")
        }
        val activePath = snapshot.activePagePath?.takeIf {
            it.isNotBlank() && !it.trim().lowercase().endsWith(".mdenc")
        }
        if (dirtyPath != null) {
            openPageImmediate(dirtyPath)
            if (state.activePage?.path == dirtyPath && !state.activeNoteEncrypted) {
                val safeLines = if (snapshot.dirtyLines.isNotEmpty()) snapshot.dirtyLines else listOf("- ")
                state = state.copy(
                    editorTitle = snapshot.dirtyTitle,
                    editorLines = safeLines,
                    activeLineIdx = snapshot.dirtyActiveLineIdx.coerceIn(0, safeLines.lastIndex),
                    dirtyPaths = state.dirtyPaths + dirtyPath,
                )
            }
            return
        }
        if (snapshot.destination == MobileDestination.Page && activePath != null) {
            openPageImmediate(activePath)
        } else if (snapshot.destination != MobileDestination.Page) {
            navigateImmediate(snapshot.destination)
        }
    }

    /** Reconciles real vault reminders in Blood and returns next due item (redacted when `appLocked == true`). */
    fun reconcileVaultReminders(nowEpochSec: Long = clock.nowEpochSec()): ReconciledReminderView? {
        val vaultItems = engine.listVaultReminders()
        val itemsJson = vaultItems.joinToString(prefix = "[", postfix = "]", separator = ",") { item ->
            BrulionJson.objectOf(
                "id" to item.id,
                "source" to item.source,
                "title" to item.title,
                "body" to item.body,
                "due_epoch_sec" to item.dueEpochSec,
                "snoozed_until_sec" to 0,
                "dismissed" to false,
                "redacted" to false,
            )
        }
        engine.uiAction(BrulionJson.objectOf("action" to "reminders_reconcile", "items_json" to itemsJson))
        val nextRem = queryNextDueReminder(nowEpochSec)
        val statusMsg = when {
            nextRem != null && nextRem.redacted -> BrulionMobileI18n.t(state.locale, "reminders.locked_title")
            nextRem != null -> nextRem.title
            vaultItems.isEmpty() -> BrulionMobileI18n.t(state.locale, "reminders.empty")
            else -> BrulionMobileI18n.remindersUpcomingSummary(state.locale, vaultItems.size)
        }
        state = state.copy(
            tasks = engine.listTasks(),
            nextDueReminder = nextRem,
            reconciledReminderCount = vaultItems.size,
            remindersReconciled = true,
            statusMessage = statusMsg,
        )
        return nextRem
    }

    private fun queryNextDueReminder(nowEpochSec: Long): ReconciledReminderView? {
        val rep = engine.uiAction(BrulionJson.objectOf("action" to "reminders_next_due", "now_epoch_sec" to nowEpochSec))
        if (!rep.ok || rep.json.isBlank()) return null
        val resultJson = extractJsonStringField(rep.json, "result_json") ?: return null
        if (resultJson == "null" || resultJson.isBlank()) return null
        val id = extractJsonStringField(resultJson, "id") ?: return null
        return ReconciledReminderView(
            id = id,
            source = extractJsonStringField(resultJson, "source") ?: "vault",
            title = extractJsonStringField(resultJson, "title") ?: "",
            body = extractJsonStringField(resultJson, "body") ?: "",
            dueEpochSec = extractJsonLongField(resultJson, "due_epoch_sec") ?: 0L,
            snoozedUntilSec = extractJsonLongField(resultJson, "snoozed_until_sec") ?: 0L,
            dismissed = resultJson.contains("\"dismissed\":true"),
            redacted = resultJson.contains("\"redacted\":true"),
        )
    }

    fun selectDrawingTool(tool: DrawingStrokeTool) {
        state = state.copy(drawingTool = tool)
    }

    fun addDrawingStroke(points: List<DrawingPoint>, colorArgb: Long = 0xFFFF7A66L) {
        if (points.isEmpty()) return
        val nextId = (state.drawingStrokes.maxOfOrNull { it.id } ?: 0) + 1
        val stroke = DrawingStroke(
            id = nextId,
            tool = state.drawingTool,
            colorArgb = if (state.drawingTool == DrawingStrokeTool.Eraser) 0xFF000000L else colorArgb,
            points = points,
        )
        state = state.copy(drawingStrokes = state.drawingStrokes + stroke, drawingSavedNotice = "")
    }

    fun undoDrawingStroke() {
        if (state.drawingStrokes.isEmpty()) return
        state = state.copy(drawingStrokes = state.drawingStrokes.dropLast(1), drawingSavedNotice = "")
    }

    fun clearDrawingStrokes() {
        state = state.copy(drawingStrokes = emptyList(), drawingSavedNotice = "")
    }

    private data class DrawingSavePayload(
        val json: String,
        val strokeCount: Int,
    )

    private fun appendJsonDouble(out: StringBuilder, raw: Double): Boolean {
        if (!raw.isFinite() || kotlin.math.abs(raw) > 1_000_000.0) return false
        val scaled = kotlin.math.round(raw * 1_000_000.0).toLong()
        if (scaled == 0L) {
            out.append('0')
            return true
        }
        val absScaled = if (scaled < 0L) {
            out.append('-')
            -scaled
        } else {
            scaled
        }
        val intPart = absScaled / 1_000_000L
        val fracPart = (absScaled % 1_000_000L).toInt()
        out.append(intPart)
        if (fracPart != 0) {
            val frac = fracPart.toString().padStart(6, '0').trimEnd('0')
            out.append('.')
            out.append(frac)
        }
        return true
    }

    private fun formatRgbHex(argb: Long): String {
        val r = ((argb ushr 16) and 0xFFL).toInt()
        val g = ((argb ushr 8) and 0xFFL).toInt()
        val b = (argb and 0xFFL).toInt()
        val digits = "0123456789abcdef"
        return buildString(7) {
            append('#')
            append(digits[r ushr 4])
            append(digits[r and 0x0F])
            append(digits[g ushr 4])
            append(digits[g and 0x0F])
            append(digits[b ushr 4])
            append(digits[b and 0x0F])
        }
    }

    private fun buildDrawingSavePayload(
        path: String,
        strokes: List<DrawingStroke>,
        darkTheme: Boolean,
    ): Pair<DrawingSavePayload?, String> {
        if (path.isBlank()) {
            return null to "Could not save drawing: path must not be empty."
        }
        if (strokes.size > 10_000) {
            return null to "Could not save drawing: stroke limit exceeded."
        }
        val background = if (darkTheme) "#141417" else "#fcfcff"
        val out = StringBuilder(256 + strokes.size * 128)
        out.append("{\"path\":\"")
        out.append(BrulionJson.escape(path))
        out.append("\",\"doc\":{\"version\":1,\"background\":\"")
        out.append(background)
        out.append("\",\"elements\":[")

        var emitted = 0
        for ((idx, stroke) in strokes.withIndex()) {
            if (stroke.points.isEmpty()) continue
            val strokeNum = idx + 1
            val strokeWidth = stroke.tool.strokeWidthPx.toDouble()
            if (!strokeWidth.isFinite() || strokeWidth <= 0.0 || strokeWidth > 200.0) {
                return null to "Could not save drawing: stroke $strokeNum has invalid width."
            }
            val p0 = stroke.points[0]
            if (!p0.x.isFinite() || !p0.y.isFinite()) {
                return null to "Could not save drawing: stroke $strokeNum has non-finite point."
            }
            var minX = p0.x.toDouble()
            var minY = p0.y.toDouble()
            var maxX = minX
            var maxY = minY
            for (k in 1 until stroke.points.size) {
                val pt = stroke.points[k]
                if (!pt.x.isFinite() || !pt.y.isFinite()) {
                    return null to "Could not save drawing: stroke $strokeNum has non-finite point."
                }
                val px = pt.x.toDouble()
                val py = pt.y.toDouble()
                if (px < minX) minX = px
                if (py < minY) minY = py
                if (px > maxX) maxX = px
                if (py > maxY) maxY = py
            }
            val width = maxX - minX
            val height = maxY - minY
            if (!width.isFinite() || !height.isFinite() || width < 0.0 || height < 0.0) {
                return null to "Could not save drawing: stroke $strokeNum has invalid bounds."
            }

            if (emitted > 0) out.append(',')
            emitted++
            out.append("{\"id\":\"stroke-")
            out.append(emitted)
            out.append("\",\"type\":\"freedraw\",\"x\":")
            if (!appendJsonDouble(out, minX)) {
                return null to "Could not save drawing: stroke $strokeNum x out of bounds."
            }
            out.append(",\"y\":")
            if (!appendJsonDouble(out, minY)) {
                return null to "Could not save drawing: stroke $strokeNum y out of bounds."
            }
            out.append(",\"width\":")
            if (!appendJsonDouble(out, width)) {
                return null to "Could not save drawing: stroke $strokeNum width out of bounds."
            }
            out.append(",\"height\":")
            if (!appendJsonDouble(out, height)) {
                return null to "Could not save drawing: stroke $strokeNum height out of bounds."
            }
            out.append(",\"strokeColor\":\"")
            out.append(formatRgbHex(stroke.colorArgb))
            out.append("\",\"backgroundColor\":\"transparent\",\"strokeWidth\":")
            if (!appendJsonDouble(out, strokeWidth)) {
                return null to "Could not save drawing: stroke $strokeNum width invalid."
            }
            out.append(",\"opacity\":100,\"points\":[")
            for (k in stroke.points.indices) {
                if (k > 0) out.append(',')
                val pt = stroke.points[k]
                out.append("{\"x\":")
                if (!appendJsonDouble(out, pt.x.toDouble() - minX)) {
                    return null to "Could not save drawing: stroke $strokeNum point x out of bounds."
                }
                out.append(",\"y\":")
                if (!appendJsonDouble(out, pt.y.toDouble() - minY)) {
                    return null to "Could not save drawing: stroke $strokeNum point y out of bounds."
                }
                out.append(",\"pressure\":0.5}")
            }
            out.append("]}")
        }
        out.append("]}}")
        return DrawingSavePayload(json = out.toString(), strokeCount = emitted) to ""
    }

    fun saveDrawingToVault(name: String = "Szkic.drawing.json") {
        val (payload, buildError) = buildDrawingSavePayload(
            path = name,
            strokes = state.drawingStrokes,
            darkTheme = state.darkTheme,
        )
        if (payload == null) {
            state = state.copy(drawingSavedNotice = buildError)
            return
        }

        val rep = engine.callRpc("drawing.save", payload.json)
        val errorField = extractJsonStringField(rep.json, "error")
        val errorCode = extractJsonStringField(rep.json, "code")
        val errorMessage = extractJsonStringField(rep.json, "message")
        val okField = extractJsonBooleanField(rep.json, "ok")
        val hasLogicalError = errorField != null ||
            okField == false ||
            (errorCode != null && errorMessage != null)
        val reportedCount = if (rep.ok && !hasLogicalError) {
            extractJsonLongField(rep.json, "element_count")
        } else {
            null
        }
        val savedOk = rep.ok &&
            rep.json.isNotBlank() &&
            !hasLogicalError &&
            reportedCount == payload.strokeCount.toLong()

        val notice = when {
            savedOk -> {
                val savedPath = extractJsonStringField(rep.json, "path") ?: name
                "${BrulionMobileI18n.t(state.locale, "editor.saved")}: $savedPath (${payload.strokeCount})"
            }
            rep.ok && !hasLogicalError && reportedCount != null -> {
                "Could not save drawing: saved $reportedCount of ${payload.strokeCount} stroke(s)."
            }
            errorCode != null && errorMessage != null -> "$errorCode: $errorMessage"
            errorField != null -> errorField
            errorMessage != null -> errorMessage
            else -> rep.error.ifBlank { rep.json.ifBlank { "Could not save drawing." } }
        }
        state = state.copy(drawingSavedNotice = notice)
        if (savedOk) refreshAll()
    }

    fun runScanRuntimeCheck() {
        val rep = runHostCommand("docscan_detect_corners", BrulionJson.objectOf("source" to "gallery"))
        state = state.copy(
            scanStatusMessage = if (rep.ok) rep.json else BrulionMobileI18n.t(state.locale, "host.runtime_required"),
        )
    }

    fun reportScanStatus(message: String) {
        state = state.copy(
            scanStatusMessage = message,
            statusMessage = message,
        )
    }

    fun refreshBackups() {
        val rep = engine.callRpc("backups.list", "{}")
        val items = if (rep.ok) BrulionDomainDecoders.decodeBackups(rep.json) else emptyList()
        state = state.copy(
            backupSummaryJson = if (rep.ok) rep.json else "",
            backups = if (rep.ok) items else state.backups,
            backupsError = if (rep.ok) "" else humanErrorMessage(rep),
        )
    }

    fun createBackup() {
        val rep = engine.callRpc("backups.create", "{}")
        refreshBackups()
        state = state.copy(
            backupsError = if (rep.ok) "" else humanErrorMessage(rep),
            statusMessage = if (rep.ok) BrulionMobileI18n.t(state.locale, "editor.saved") else humanErrorMessage(rep),
        )
    }

    fun restoreBackup(backupId: String): RpcResponse {
        val cleanId = backupId.trim()
        if (cleanId.isEmpty()) return RpcResponse(false, "", "Backup ID must not be empty")
        val rep = engine.callRpc(
            "backups.restore",
            BrulionJson.objectOf("backupId" to cleanId),
        )
        if (rep.ok) {
            refreshBackups()
            refreshAll()
            state = state.copy(
                backupsError = "",
                statusMessage = BrulionMobileI18n.t(state.locale, "backups.restored"),
            )
        } else {
            val err = humanErrorMessage(rep)
            state = state.copy(backupsError = err, statusMessage = err)
        }
        return rep
    }

    fun refreshLogs() {
        val rep = engine.hostCall("diag_get_logs", "{}")
        val items = if (rep.ok) BrulionDomainDecoders.decodeDiagnosticLogs(rep.json) else emptyList()
        state = state.copy(
            diagnosticLogsJson = if (rep.ok) rep.json else "",
            diagnosticLogs = if (rep.ok) items else state.diagnosticLogs,
            logsError = if (rep.ok) "" else humanErrorMessage(rep),
        )
    }

    fun selectLogLevelFilter(filter: LogLevelFilter) {
        state = state.copy(logLevelFilter = filter)
    }

    fun logDiagnosticEvent(level: String, source: String, message: String) {
        engine.hostCall(
            "diag_log_event",
            BrulionJson.objectOf("level" to level, "source" to source, "message" to message),
        )
        refreshLogs()
    }

    fun clearLogs() {
        engine.hostCall("diag_clear_logs", "{}")
        refreshLogs()
    }

    fun updateAgentPromptInput(text: String) {
        state = state.copy(agentPromptInput = text)
    }

    fun startOrQueueAgentPrompt(promptOverride: String? = null): RpcResponse {
        val prompt = (promptOverride ?: state.agentPromptInput).trim()
        if (prompt.isEmpty()) return RpcResponse(ok = false, json = "", error = "Prompt must not be empty")
        val rep = engine.uiAction(
            BrulionJson.objectOf(
                "action" to "agent_stream_start",
                "thread_id" to state.agentThreadId,
                "prompt" to prompt,
            ),
        )
        val decoded = if (rep.ok) BrulionDomainDecoders.decodeAgentThreadStream(rep.json) else state.agentThreadStream
        state = state.copy(
            agentPromptInput = if (promptOverride == null) "" else state.agentPromptInput,
            agentThreadSnapshotJson = rep.json,
            agentThreadStream = decoded,
        )
        return rep
    }

    fun finishAgentTurn(error: String = ""): RpcResponse {
        val rep = engine.uiAction(
            BrulionJson.objectOf(
                "action" to "agent_stream_finish",
                "thread_id" to state.agentThreadId,
                "error" to error,
            ),
        )
        val decoded = if (rep.ok) BrulionDomainDecoders.decodeAgentThreadStream(rep.json) else state.agentThreadStream
        state = state.copy(
            agentThreadSnapshotJson = rep.json,
            agentThreadStream = decoded,
        )
        return rep
    }

    fun cancelAgentTurn(): RpcResponse {
        val rep = engine.uiAction(
            BrulionJson.objectOf(
                "action" to "agent_stream_cancel",
                "thread_id" to state.agentThreadId,
            ),
        )
        val decoded = if (rep.ok) BrulionDomainDecoders.decodeAgentThreadStream(rep.json) else state.agentThreadStream
        state = state.copy(
            agentThreadSnapshotJson = rep.json,
            agentThreadStream = decoded,
        )
        return rep
    }

    fun syncWindowHold(windowId: String, reason: String, dirtyPath: String) {
        engine.uiAction(
            BrulionJson.objectOf(
                "action" to "window_hold",
                "window_id" to windowId,
                "reason" to reason,
                "dirty_path" to dirtyPath,
            ),
        )
        refreshWindowHoldCount()
    }

    fun releaseWindowHold(windowId: String) {
        engine.uiAction(BrulionJson.objectOf("action" to "window_release", "window_id" to windowId))
        refreshWindowHoldCount()
    }

    private fun refreshWindowHoldCount() {
        val snap = engine.uiState()
        val count = extractJsonLongField(snap, "window_hold_count")?.toInt() ?: 0
        state = state.copy(windowHoldCount = count)
    }

    private fun extractJsonStringField(json: String, field: String): String? {
        val marker = "\"$field\":"
        val idx = json.indexOf(marker)
        if (idx < 0) return null
        var i = idx + marker.length
        while (i < json.length && json[i].isWhitespace()) i++
        if (i >= json.length || json[i] != '"') return null
        i++
        val sb = StringBuilder()
        while (i < json.length) {
            val c = json[i]
            if (c == '\\' && i + 1 < json.length) {
                when (val next = json[i + 1]) {
                    '"', '\\', '/' -> {
                        sb.append(next)
                        i += 2
                    }
                    'b' -> {
                        sb.append('\b')
                        i += 2
                    }
                    'f' -> {
                        sb.append('\u000C')
                        i += 2
                    }
                    'n' -> {
                        sb.append('\n')
                        i += 2
                    }
                    'r' -> {
                        sb.append('\r')
                        i += 2
                    }
                    't' -> {
                        sb.append('\t')
                        i += 2
                    }
                    'u' -> {
                        if (i + 5 < json.length) {
                            val code = json.substring(i + 2, i + 6).toIntOrNull(16)
                            if (code != null) {
                                sb.append(code.toChar())
                                i += 6
                            } else {
                                sb.append(next)
                                i += 2
                            }
                        } else {
                            sb.append(next)
                            i += 2
                        }
                    }
                    else -> {
                        sb.append(next)
                        i += 2
                    }
                }
            } else if (c == '"') {
                return sb.toString()
            } else {
                sb.append(c)
                i++
            }
        }
        return null
    }

    private fun extractJsonLongField(json: String, field: String): Long? {
        val marker = "\"$field\":"
        val idx = json.indexOf(marker)
        if (idx < 0) return null
        var i = idx + marker.length
        while (i < json.length && json[i].isWhitespace()) i++
        val start = i
        while (i < json.length && (json[i].isDigit() || json[i] == '-')) i++
        return if (i > start) json.substring(start, i).toLongOrNull() else null
    }

    private fun extractJsonBooleanField(json: String, field: String): Boolean? {
        val marker = "\"$field\":"
        val idx = json.indexOf(marker)
        if (idx < 0) return null
        var i = idx + marker.length
        while (i < json.length && json[i].isWhitespace()) i++
        return when {
            json.startsWith("true", i) -> true
            json.startsWith("false", i) -> false
            else -> null
        }
    }
}
