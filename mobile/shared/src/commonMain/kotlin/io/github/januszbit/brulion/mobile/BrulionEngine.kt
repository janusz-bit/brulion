package io.github.januszbit.brulion.mobile

/** Canonical mobile/tablet destinations aligned with `DESIGN.md` & `docs/REDESIGN.md`. */
enum class MobileDestination(val id: String, val label: String) {
    Journal("journal", "Journal"),
    Tasks("tasks", "Tasks"),
    Search("search", "Search"),
    Agents("agents", "Agents"),
    AllPages("allPages", "All pages"),
    Page("page", "Note"),
    Calendar("calendar", "Calendar"),
    Habits("habits", "Habits"),
    Flashcards("flashcards", "Flashcards"),
    Tags("tags", "Tags"),
    Graph("graph", "Graph"),
    Settings("settings", "Settings"),
}

/** Nocny 2 live margin tick kinds (`DESIGN.md` "The margin"). */
enum class MarginTickKind {
    None,
    Edit,
    Reminder,
    Overdue,
    Agent,
    Conflict,
}

data class PageMeta(
    val path: String,
    val title: String,
    val folder: String,
    val favorite: Boolean,
    val tags: List<String>,
    val wordCount: Int,
    val taskCount: Int,
    val linkCount: Int,
)

data class PageDetail(
    val path: String,
    val title: String,
    val content: String,
    val favorite: Boolean,
    val tags: List<String>,
    val linkCount: Int,
    val taskCount: Int,
)

data class OutlineHeading(
    val level: Int,
    val text: String,
    val line: Int,
)

data class NoteBlock(
    val lineIdx: Int,
    val raw: String,
    val displayText: String,
    val isHeading: Boolean,
    val headingLevel: Int,
    val isTask: Boolean,
    val taskDone: Boolean,
    val tick: MarginTickKind,
    val tickLabel: String,
)

data class JournalDayCard(
    val date: String,
    val path: String,
    val eyebrow: String,
    val heading: String,
    val badge: String,
    val isToday: Boolean,
    val wordCount: Int,
    val taskCount: Int,
    val blocks: List<NoteBlock>,
)

data class TaskItem(
    val path: String,
    val pageTitle: String,
    val lineIdx: Int,
    val text: String,
    val done: Boolean,
    val due: String,
    val overdue: Boolean,
    val hasReminder: Boolean,
    val reminderTime: String,
)

data class SearchHit(
    val path: String,
    val title: String,
    val snippet: String,
    val score: Int,
)

data class CryptoTcbReport(
    val bloodFailClosedVerified: Boolean,
    val rustFfiAvailable: Boolean,
    val rustVersion: String,
    val bloodVersion: String,
    val lockStatusSummary: String,
    val detail: String,
)

data class RpcResponse(
    val ok: Boolean,
    val json: String,
    val error: String = "",
)

/**
 * Platform-neutral hybrid backend contract consumed by Compose Multiplatform UI.
 *
 * Non-crypto RPCs execute in pure Blood (`libbrulion_blood.so`).
 * All 12 `encryption.*` and `lock.*` RPCs route exclusively to audited Rust
 * (`libbrulion_platform_ffi.so` via `contracts/brulion_ffi.h`).
 */
interface BrulionEngine : AutoCloseable {
    val todayIso: String
    fun isAuditedCryptoMethod(method: String): Boolean =
        method.trim().startsWith("encryption.") || method.trim().startsWith("lock.")

    fun callRpc(method: String, paramsJson: String = "{}"): RpcResponse
    fun listPages(): List<PageMeta>
    fun listJournalDays(): List<JournalDayCard>
    fun readPage(path: String): PageDetail?
    fun writePage(path: String, content: String): PageDetail?
    fun createPage(path: String, content: String): PageDetail?
    fun captureJournal(text: String): Boolean
    fun pageOutline(path: String): List<OutlineHeading>
    fun pageBacklinks(path: String): Pair<List<String>, List<String>>
    fun listTasks(): List<TaskItem>
    fun toggleTask(path: String, lineIdx: Int): Boolean
    fun search(query: String): List<SearchHit>
    fun verifyCryptoTcb(): CryptoTcbReport
    fun persistenceRev(): Long
}

/** Shared pure-Kotlin Markdown block & Nocny 2 margin parser matching `brulion_desktop_ui`. */
object BrulionBlockParser {
    fun extractReminderTime(line: String): String {
        val idx = line.indexOf("⏰")
        if (idx < 0) return ""
        val parts = line.substring(idx).trim().split(" ")
        for (tok in parts) {
            val t = tok.trim()
            if (t.length == 5 && t.contains(":")) return t
        }
        return "alarm"
    }

    fun extractDueDate(line: String): String {
        val idx = line.indexOf("📅")
        if (idx < 0) return ""
        val parts = line.substring(idx).trim().split(" ")
        for (tok in parts) {
            val t = tok.trim()
            if (t.length == 10 && t.count { it == '-' } == 2) return t
        }
        return ""
    }

    fun parseBlock(lineIdx: Int, raw: String, todayIso: String, isEditing: Boolean): NoteBlock {
        val trimmed = raw.trim()
        var isHeading = false
        var headingLevel = 0
        var isTask = false
        var taskDone = false
        var display = trimmed

        when {
            trimmed.startsWith("### ") -> {
                isHeading = true; headingLevel = 3; display = trimmed.removePrefix("### ").trim()
            }
            trimmed.startsWith("## ") -> {
                isHeading = true; headingLevel = 2; display = trimmed.removePrefix("## ").trim()
            }
            trimmed.startsWith("# ") -> {
                isHeading = true; headingLevel = 1; display = trimmed.removePrefix("# ").trim()
            }
            trimmed.startsWith("- [x] ") || trimmed.startsWith("- [X] ") -> {
                isTask = true; taskDone = true; display = trimmed.drop(6).trim()
            }
            trimmed.startsWith("- [ ] ") -> {
                isTask = true; taskDone = false; display = trimmed.drop(6).trim()
            }
            trimmed.startsWith("- ") -> {
                display = trimmed.removePrefix("- ").trim()
            }
        }

        val due = extractDueDate(trimmed)
        val isOverdue = isTask && !taskDone && due.isNotEmpty() && due < todayIso
        val remTime = extractReminderTime(trimmed)
        val hasAgent = trimmed.contains("#agent") || trimmed.contains("@agent")
        val hasConflict = trimmed.contains("#conflict")

        // Strip trailing emoji metadata markers from rendered display prose so Nocny 2
        // renders crisp semantic mono badges instead of clashing bitmap emojis.
        val cleanDisplay = display
            .replace(Regex("\\s*⏰\\s*\\d{2}:\\d{2}"), "")
            .replace(Regex("\\s*📅\\s*\\d{4}-\\d{2}-\\d{2}"), "")
            .replace(Regex("\\s*✅\\s*\\d{4}-\\d{2}-\\d{2}"), "")
            .replace(Regex("\\s+#agent\\b"), "")
            .trim()

        val (tick, tickLabel) = when {
            isEditing -> MarginTickKind.Edit to "editing"
            isOverdue -> MarginTickKind.Overdue to "overdue"
            hasConflict -> MarginTickKind.Conflict to "conflict"
            remTime.isNotEmpty() -> MarginTickKind.Reminder to remTime
            hasAgent -> MarginTickKind.Agent to "agent"
            else -> MarginTickKind.None to ""
        }

        return NoteBlock(
            lineIdx = lineIdx,
            raw = raw,
            displayText = cleanDisplay,
            isHeading = isHeading,
            headingLevel = headingLevel,
            isTask = isTask,
            taskDone = taskDone,
            tick = tick,
            tickLabel = tickLabel,
        )
    }

    fun assembleMarkdown(title: String, lines: List<String>): String {
        val sb = StringBuilder()
        val cleanTitle = title.trim()
        var start = 0
        if (lines.isNotEmpty() && lines[0].trim().startsWith("# ")) {
            sb.append(if (cleanTitle.isEmpty()) lines[0] else "# $cleanTitle")
            start = 1
        } else if (cleanTitle.isNotEmpty()) {
            sb.append("# ").append(cleanTitle)
        }
        for (i in start until lines.size) {
            if (sb.isNotEmpty()) sb.append('\n')
            sb.append(lines[i])
        }
        sb.append('\n')
        return sb.toString()
    }

    fun formatDayEyebrowAndHeading(iso: String, todayIso: String): Triple<String, String, String> =
        when (iso) {
            todayIso -> Triple("Today · Sunday", "December 27, 2026", "Today")
            "2026-12-26" -> Triple("Yesterday · Saturday", "December 26, 2026", "Yesterday")
            "2026-12-25" -> Triple("Friday", "December 25, 2026", "")
            else -> Triple("Journal", iso, "")
        }
}
