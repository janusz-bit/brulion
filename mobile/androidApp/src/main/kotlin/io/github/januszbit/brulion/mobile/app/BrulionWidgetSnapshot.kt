package io.github.januszbit.brulion.mobile.app

import org.json.JSONArray
import org.json.JSONObject

/** Minimal note item for Android home-screen widget rendering. */
data class WidgetNoteItem(
    val path: String,
    val title: String,
    val snippet: String = "",
    val favorite: Boolean = false,
) {
    fun toJson(redacted: Boolean): JSONObject = JSONObject()
        .put("path", if (redacted) "" else path)
        .put("title", if (redacted) BrulionWidgetSnapshot.LOCKED_TITLE else title)
        .put("snippet", if (redacted) "" else snippet)
        .put("favorite", if (redacted) false else favorite)
        .put("redacted", redacted)
}

/** Minimal task item for Android home-screen widget rendering. */
data class WidgetTaskItem(
    val id: String,
    val path: String,
    val pageTitle: String,
    val text: String,
    val due: String = "",
    val overdue: Boolean = false,
    val done: Boolean = false,
) {
    fun toJson(redacted: Boolean): JSONObject = JSONObject()
        .put("id", id)
        .put("path", if (redacted) "" else path)
        .put("pageTitle", if (redacted) BrulionWidgetSnapshot.LOCKED_TITLE else pageTitle)
        .put("text", if (redacted) BrulionWidgetSnapshot.LOCKED_TITLE else text)
        .put("due", if (redacted) "" else due)
        .put("overdue", if (redacted) false else overdue)
        .put("done", if (redacted) false else done)
        .put("redacted", redacted)
}

/**
 * Immutable home-screen widget snapshot.
 *
 * When [locked] is true, [redacted] is strictly true, every note/task title & text is
 * replaced with `"Locked"`, paths/snippets/due dates are cleared to `""`, and sensitive
 * counts (`openTaskCount`, `overdueTaskCount`, `noteCount`) are zeroed by default.
 */
data class BrulionWidgetSnapshot(
    val generatedAtIso: String,
    val locked: Boolean,
    val redacted: Boolean,
    val noteCount: Int,
    val openTaskCount: Int,
    val overdueTaskCount: Int,
    val notes: List<WidgetNoteItem>,
    val tasks: List<WidgetTaskItem>,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("generatedAtIso", generatedAtIso)
        .put("locked", locked)
        .put("redacted", redacted)
        .put("noteCount", noteCount)
        .put("openTaskCount", openTaskCount)
        .put("overdueTaskCount", overdueTaskCount)
        .put("notes", JSONArray().also { arr -> notes.forEach { arr.put(it.toJson(redacted)) } })
        .put("tasks", JSONArray().also { arr -> tasks.forEach { arr.put(it.toJson(redacted)) } })

    companion object {
        const val LOCKED_TITLE = "Locked"
        const val DEFAULT_MAX_NOTES = 10
        const val DEFAULT_MAX_TASKS = 12

        /**
         * Builds a safe widget snapshot honoring App Lock redaction.
         * Never leaks note titles, task text, file paths, snippets, or `.mdenc` contents when locked.
         */
        fun build(
            notes: List<WidgetNoteItem>,
            tasks: List<WidgetTaskItem>,
            generatedAtIso: String,
            appLocked: Boolean,
            hideCountsWhenLocked: Boolean = true,
            maxNotes: Int = DEFAULT_MAX_NOTES,
            maxTasks: Int = DEFAULT_MAX_TASKS,
        ): BrulionWidgetSnapshot {
            val openTasks = tasks.filter { !it.done }
            val overdueCount = openTasks.count { it.overdue }
            if (appLocked) {
                val redactedNotes = notes
                    .take(maxNotes.coerceAtLeast(0))
                    .map { WidgetNoteItem(path = "", title = LOCKED_TITLE, snippet = "", favorite = false) }
                val redactedTasks = openTasks
                    .take(maxTasks.coerceAtLeast(0))
                    .mapIndexed { idx, _ ->
                        WidgetTaskItem(
                            id = "locked-$idx",
                            path = "",
                            pageTitle = LOCKED_TITLE,
                            text = LOCKED_TITLE,
                            due = "",
                            overdue = false,
                            done = false,
                        )
                    }
                return BrulionWidgetSnapshot(
                    generatedAtIso = generatedAtIso,
                    locked = true,
                    redacted = true,
                    noteCount = if (hideCountsWhenLocked) 0 else notes.size,
                    openTaskCount = if (hideCountsWhenLocked) 0 else openTasks.size,
                    overdueTaskCount = if (hideCountsWhenLocked) 0 else overdueCount,
                    notes = redactedNotes,
                    tasks = redactedTasks,
                )
            }

            // Even when unlocked, redact encrypted `.mdenc` note snippets so ciphertext/plaintext never leaks.
            val safeNotes = notes
                .take(maxNotes.coerceAtLeast(0))
                .map { note ->
                    if (note.path.trim().lowercase().endsWith(".mdenc")) {
                        note.copy(snippet = "")
                    } else {
                        note
                    }
                }

            val prioritizedTasks = openTasks
                .sortedWith(
                    compareByDescending<WidgetTaskItem> { it.overdue }
                        .thenBy { it.due.ifEmpty { "9999-99-99" } }
                        .thenBy { it.id },
                )
                .take(maxTasks.coerceAtLeast(0))

            return BrulionWidgetSnapshot(
                generatedAtIso = generatedAtIso,
                locked = false,
                redacted = false,
                noteCount = notes.size,
                openTaskCount = openTasks.size,
                overdueTaskCount = overdueCount,
                notes = safeNotes,
                tasks = prioritizedTasks,
            )
        }
    }
}
