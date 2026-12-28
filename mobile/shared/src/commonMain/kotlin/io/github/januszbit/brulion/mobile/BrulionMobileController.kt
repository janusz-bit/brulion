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

data class MobileUiState(
    val darkTheme: Boolean = true,
    val locale: MobileLocale = MobileLocale.En,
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
    val activeExtensionId: String = "nawyki",
    val pdfViewerPath: String = "",
    val webViewerUrl: String = "https://github.com/janusz-bit/brulion",
    val diagnosticLogsJson: String = "[]",
    val backupSummaryJson: String = "[]",
    val scanStatusMessage: String = "",
    val nextDueReminder: ReconciledReminderView? = null,
    val agentThreadId: String = "mobile-default",
    val agentPromptInput: String = "",
    val agentThreadSnapshotJson: String = "{}",
    val windowHoldCount: Int = 0,
    val i18nEngineSample: String = "",
) {
    val isCurrentPageDirty: Boolean
        get() = activePage != null && activePage.path in dirtyPaths

    val shouldEnableFlagSecure: Boolean
        get() = BrulionFlagSecurePolicy.shouldEnableFlagSecure(
            appLocked = appLocked,
            activePagePath = activePage?.path,
            explicitScreenProtection = explicitScreenProtection,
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
) {
    private var newPageSeq = 1
    private val backStack = ArrayDeque<MobileDestination>()

    var state by mutableStateOf(
        MobileUiState(
            darkTheme = initialDarkTheme,
            locale = initialLocale,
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
        val pages = engine.listPages()
        val journals = localizeJournalDays(engine.listJournalDays(), state.locale)
        val tasks = engine.listTasks()
        val tcb = engine.verifyCryptoTcb()
        val rev = engine.persistenceRev()
        state = state.copy(
            pages = pages,
            journalDays = journals,
            tasks = tasks,
            cryptoTcb = tcb,
            persistenceRev = rev,
        )
    }

    fun setLocale(locale: MobileLocale) {
        if (state.locale == locale) return
        engine.uiAction("{\"action\":\"set_locale\",\"locale\":\"${locale.code}\"}")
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
        engine.uiAction("{\"action\":\"navigate\",\"destination\":\"${dest.id}\"}")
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
    fun canNavigateBack(): Boolean =
        state.pendingLeave != null ||
            state.activeAuxiliaryView != null ||
            state.drawerOpen ||
            state.inspectorOpen ||
            backStack.isNotEmpty() ||
            (state.isCurrentPageDirty && state.destination == MobileDestination.Page)

    fun navigateBack(): Boolean {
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
        state = state.copy(drawerOpen = open, inspectorOpen = if (open) false else state.inspectorOpen)
    }

    fun setInspectorOpen(open: Boolean) {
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
            "{\"darkMode\":$nextDark,\"theme\":\"$surface\",\"accent\":\"coral\"}",
        )
        state = state.copy(
            darkTheme = nextDark,
            statusMessage = if (nextDark) "Nocny 2" else "Papier 2",
        )
    }

    fun openPage(path: String) {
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
        val rawLines = det.content.lines()
        val body = mutableListOf<String>()
        rawLines.forEachIndexed { idx, line ->
            if (idx == 0 && line.trim().startsWith("# ")) return@forEachIndexed
            if (body.isEmpty() && line.trim().isEmpty()) return@forEachIndexed
            body.add(line)
        }
        if (body.isEmpty()) body.add("- ")
        val outline = engine.pageOutline(det.path)
        val (backlinks, forward) = engine.pageBacklinks(det.path)
        if (state.destination != MobileDestination.Page) {
            backStack.addLast(state.destination)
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
            activeLineIdx = 0,
            statusMessage = "Opened ${det.title}",
        )
    }

    fun selectBlock(idx: Int) {
        if (idx in state.editorLines.indices) {
            state = state.copy(activeLineIdx = idx)
        }
    }

    fun editTitle(value: String) {
        val page = state.activePage ?: return
        if (value == state.editorTitle) return
        state = state.copy(
            editorTitle = value,
            dirtyPaths = state.dirtyPaths + page.path,
        )
    }

    fun editActiveBlock(value: String) {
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
        val page = state.activePage ?: return
        val next = state.editorLines.toMutableList()
        val insertAt = (state.activeLineIdx + 1).coerceIn(0, next.size)
        next.add(insertAt, "- ")
        state = state.copy(
            editorLines = next,
            activeLineIdx = insertAt,
            dirtyPaths = state.dirtyPaths + page.path,
            statusMessage = "Added block",
        )
    }

    fun toggleBlockTask(idx: Int) {
        val page = state.activePage ?: return
        if (idx !in state.editorLines.indices) return
        val next = state.editorLines.toMutableList()
        val cur = next[idx]
        next[idx] = when {
            cur.contains("- [ ] ") -> cur.replaceFirst("- [ ] ", "- [x] ")
            cur.contains("- [x] ") -> cur.replaceFirst("- [x] ", "- [ ] ")
            cur.contains("- [X] ") -> cur.replaceFirst("- [X] ", "- [ ] ")
            else -> "- [ ] ${cur.trim().removePrefix("- ")}"
        }
        state = state.copy(
            editorLines = next,
            dirtyPaths = state.dirtyPaths + page.path,
        )
    }

    fun saveCurrentPage(): Boolean {
        val page = state.activePage ?: return false
        val md = BrulionBlockParser.assembleMarkdown(state.editorTitle, state.editorLines)
        val updated = engine.writePage(page.path, md) ?: run {
            state = state.copy(statusMessage = BrulionMobileI18n.errorMsg(state.locale, "save", page.path))
            return false
        }
        val outline = engine.pageOutline(updated.path)
        val (backlinks, forward) = engine.pageBacklinks(updated.path)
        state = state.copy(
            activePage = updated,
            activeOutline = outline,
            activeBacklinks = backlinks,
            activeForwardLinks = forward,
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
        state = state.copy(pdfViewerPath = path.trim())
    }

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

    fun dismissHostStatusBanner() {
        state = state.copy(hostStatusBanner = null)
    }

    /** Fetches real live JSON payloads from Blood RPCs/host commands for secondary destinations. */
    fun refreshDestinationData(dest: MobileDestination) {
        val (key, rep) = when (dest) {
            MobileDestination.Habits -> "habits" to engine.callRpc("habits.list", "{}")
            MobileDestination.Flashcards -> "flashcards" to engine.callRpc("flashcards.list", "{}")
            MobileDestination.Gym -> "gym" to engine.callRpc("gym.overview", "{}")
            MobileDestination.Canvas -> "canvas" to engine.callRpc("canvas.list", "{}")
            MobileDestination.Bases -> "bases" to engine.callRpc("bases.list", "{}")
            MobileDestination.Attachments -> "attachments" to engine.callRpc("attachments.list", "{}")
            MobileDestination.Projects -> "projects" to engine.hostCall("code_threads_list", "{}")
            MobileDestination.Extensions -> "extensions" to engine.callRpc("extensions.list", "{}")
            MobileDestination.Extension -> "extension" to engine.callRpc("extensions.list", "{}")
            MobileDestination.Pdf -> "pdf" to engine.hostCall("pdf_inspect", "{\"path\":\"${escapeJson(state.pdfViewerPath)}\"}")
            MobileDestination.WebViewer -> "webViewer" to engine.hostCall("blood_engine_status", "{}")
            else -> return
        }
        val payload = if (rep.ok) rep.json else rep.error.ifBlank { rep.json }
        state = state.copy(
            domainPayloads = state.domainPayloads + (key to payload),
            hostStatusBanner = if (rep.ok) state.hostStatusBanner else HostReplyClassifier.classify(dest.id, rep),
        )
    }

    fun setAppLocked(locked: Boolean, nowEpochSec: Long = 1_766_840_500L) {
        val action = if (locked) "{\"action\":\"lock_app\"}" else "{\"action\":\"unlock_app\"}"
        engine.uiAction(action)
        val nextRem = queryNextDueReminder(nowEpochSec)
        state = state.copy(
            appLocked = locked,
            nextDueReminder = nextRem,
            statusMessage = if (locked) BrulionMobileI18n.t(state.locale, "reminders.locked_title") else BrulionMobileI18n.t(state.locale, "status.local_ready"),
        )
    }

    fun setExplicitScreenProtection(enabled: Boolean) {
        state = state.copy(explicitScreenProtection = enabled)
    }

    /** Reconciles reminders in Blood and returns next due item (redacted when `appLocked == true`). */
    fun reconcileSampleReminders(nowEpochSec: Long = 1_766_840_500L): ReconciledReminderView? {
        val itemsJson = "[{\"id\":\"rem-1\",\"source\":\"vault\",\"title\":\"Spotkanie w Łodzi\",\"body\":\"Przejrzeć szyfrowaną notatkę\",\"due_epoch_sec\":${nowEpochSec - 60L},\"snoozed_until_sec\":0,\"dismissed\":false,\"redacted\":false}]"
        engine.uiAction("{\"action\":\"reminders_reconcile\",\"items_json\":\"${escapeJson(itemsJson)}\"}")
        val nextRem = queryNextDueReminder(nowEpochSec)
        state = state.copy(nextDueReminder = nextRem)
        return nextRem
    }

    private fun queryNextDueReminder(nowEpochSec: Long): ReconciledReminderView? {
        val rep = engine.uiAction("{\"action\":\"reminders_next_due\",\"now_epoch_sec\":$nowEpochSec}")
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

    fun saveDrawingToVault(name: String = "Szkic.excalidraw") {
        val strokeJson = state.drawingStrokes.joinToString(",") { s ->
            val pts = s.points.joinToString(",") { "{\"x\":${it.x},\"y\":${it.y}}" }
            "{\"id\":${s.id},\"tool\":\"${s.tool.id}\",\"color\":${s.colorArgb},\"points\":[$pts]}"
        }
        val payload = "{\"path\":\"${escapeJson(name)}\",\"elements\":[$strokeJson]}"
        val rep = engine.callRpc("drawing.save", payload)
        state = state.copy(
            drawingSavedNotice = if (rep.ok) {
                "${BrulionMobileI18n.t(state.locale, "editor.saved")}: $name (${state.drawingStrokes.size})"
            } else {
                rep.error.ifBlank { rep.json }
            },
        )
        if (rep.ok) refreshAll()
    }

    fun runScanRuntimeCheck() {
        val rep = runHostCommand("docscan_detect_corners", "{\"source\":\"gallery\"}")
        state = state.copy(
            scanStatusMessage = if (rep.ok) rep.json else BrulionMobileI18n.t(state.locale, "host.runtime_required"),
        )
    }

    fun refreshBackups() {
        val rep = engine.callRpc("backups.list", "{}")
        state = state.copy(backupSummaryJson = if (rep.ok) rep.json else rep.error.ifBlank { rep.json })
    }

    fun createBackup() {
        val rep = engine.callRpc("backups.create", "{}")
        refreshBackups()
        state = state.copy(
            statusMessage = if (rep.ok) BrulionMobileI18n.t(state.locale, "editor.saved") else rep.error.ifBlank { rep.json },
        )
    }

    fun refreshLogs() {
        val rep = engine.hostCall("diag_get_logs", "{}")
        state = state.copy(diagnosticLogsJson = if (rep.ok) rep.json else rep.error.ifBlank { rep.json })
    }

    fun logDiagnosticEvent(level: String, source: String, message: String) {
        engine.hostCall(
            "diag_log_event",
            "{\"level\":\"${escapeJson(level)}\",\"source\":\"${escapeJson(source)}\",\"message\":\"${escapeJson(message)}\"}",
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
            "{\"action\":\"agent_stream_start\",\"thread_id\":\"${escapeJson(state.agentThreadId)}\",\"prompt\":\"${escapeJson(prompt)}\"}",
        )
        state = state.copy(
            agentPromptInput = if (promptOverride == null) "" else state.agentPromptInput,
            agentThreadSnapshotJson = rep.json,
        )
        return rep
    }

    fun finishAgentTurn(error: String = ""): RpcResponse {
        val rep = engine.uiAction(
            "{\"action\":\"agent_stream_finish\",\"thread_id\":\"${escapeJson(state.agentThreadId)}\",\"error\":\"${escapeJson(error)}\"}",
        )
        state = state.copy(agentThreadSnapshotJson = rep.json)
        return rep
    }

    fun syncWindowHold(windowId: String, reason: String, dirtyPath: String) {
        engine.uiAction(
            "{\"action\":\"window_hold\",\"window_id\":\"${escapeJson(windowId)}\",\"reason\":\"${escapeJson(reason)}\",\"dirty_path\":\"${escapeJson(dirtyPath)}\"}",
        )
        refreshWindowHoldCount()
    }

    fun releaseWindowHold(windowId: String) {
        engine.uiAction("{\"action\":\"window_release\",\"window_id\":\"${escapeJson(windowId)}\"}")
        refreshWindowHoldCount()
    }

    private fun refreshWindowHoldCount() {
        val snap = engine.uiState()
        val count = extractJsonLongField(snap, "window_hold_count")?.toInt() ?: 0
        state = state.copy(windowHoldCount = count)
    }

    private fun escapeJson(raw: String): String = buildString(raw.length + 8) {
        for (ch in raw) {
            when (ch) {
                '\\' -> append("\\\\")
                '"' -> append("\\\"")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                '\t' -> append("\\t")
                else -> append(ch)
            }
        }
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
                    '"', '\\', '/' -> sb.append(next)
                    'n' -> sb.append('\n')
                    'r' -> sb.append('\r')
                    't' -> sb.append('\t')
                    else -> sb.append(next)
                }
                i += 2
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
}
