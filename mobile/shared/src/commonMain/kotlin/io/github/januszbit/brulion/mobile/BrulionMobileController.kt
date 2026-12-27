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
    val statusMessage: String = "Synced · Ready",
) {
    val isCurrentPageDirty: Boolean
        get() = activePage != null && activePage.path in dirtyPaths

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
) {
    private var newPageSeq = 1
    private val backStack = ArrayDeque<MobileDestination>()

    var state by mutableStateOf(
        MobileUiState(
            darkTheme = initialDarkTheme,
            destination = initialDestination,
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

    fun refreshAll() {
        val pages = engine.listPages()
        val journals = engine.listJournalDays()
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
        val tab = if (dest == MobileDestination.Journal) MobileInspectorTab.Day else MobileInspectorTab.Outline
        state = state.copy(
            destination = dest,
            drawerOpen = false,
            inspectorOpen = false,
            inspectorTab = tab,
            statusMessage = "Viewing ${dest.label}",
        )
        if (dest == MobileDestination.Search && state.searchQuery.isNotBlank()) {
            runSearch()
        }
    }

    fun navigateBack(): Boolean {
        if (state.pendingLeave != null) {
            state = state.copy(pendingLeave = null)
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
        if (backStack.isEmpty()) return false
        if (state.isCurrentPageDirty && state.destination == MobileDestination.Page) {
            state = state.copy(pendingLeave = PendingMobileLeave.Back)
            return true
        }
        popBackImmediate()
        return true
    }

    private fun popBackImmediate() {
        if (backStack.isEmpty()) return
        val prev = backStack.removeLast()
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
            statusMessage = if (nextDark) "Theme: Nocny 2" else "Theme: Papier 2",
        )
    }

    fun openPage(path: String) {
        val cur = state.activePage
        if (cur != null && cur.path == path && cur.path in state.dirtyPaths) {
            state = state.copy(
                destination = MobileDestination.Page,
                drawerOpen = false,
                inspectorOpen = false,
                statusMessage = "Resumed unsaved draft: ${cur.title}",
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
            state = state.copy(statusMessage = "Page not found: $path")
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
            state = state.copy(statusMessage = "Save failed for ${page.path}")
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
            statusMessage = "Saved ${updated.title}",
        )
        refreshAll()
        return true
    }

    fun discardCurrentEdits() {
        val page = state.activePage ?: return
        state = state.copy(dirtyPaths = state.dirtyPaths - page.path)
        openPageImmediate(page.path)
        state = state.copy(statusMessage = "Discarded edits")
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
        val title = "Untitled ${newPageSeq++}"
        val path = "Notes/$title.md"
        val created = engine.createPage(path, "# $title\n\n- Start writing here\n")
        if (created != null) {
            refreshAll()
            openPageImmediate(created.path)
            state = state.copy(statusMessage = "Created $title")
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
}
