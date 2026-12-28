package io.github.januszbit.brulion.mobile.app

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.widget.RemoteViews
import org.json.JSONArray
import org.json.JSONObject

/** Pure display model rendered into `R.layout.brulion_widget` by [BrulionGlanceWidgetProvider]. */
data class WidgetDisplayState(
    val title: String,
    val subtitle: String,
    val primaryLine: String,
    val secondaryLine: String,
    val redacted: Boolean,
)

/**
 * Android home-screen widget provider rendering redacted or unlocked Brulion snapshots
 * derived strictly through [BrulionWidgetSnapshot.build].
 *
 * Fail-closed guarantee: whenever persisted App Lock state is true, the stored snapshot is
 * marked locked/redacted, or the snapshot JSON cannot be parsed, zero note titles, paths,
 * snippets, task texts, or counts are ever rendered into `RemoteViews`.
 */
class BrulionGlanceWidgetProvider : AppWidgetProvider() {

    override fun onUpdate(
        context: Context,
        appWidgetManager: AppWidgetManager,
        appWidgetIds: IntArray,
    ) {
        val persistedLocked = BrulionAlarmReceiver.readPersistedLockState(context)
        val rawJson = readSnapshotJson(context)
        val display = resolveDisplayFromJson(rawJson, persistedAppLocked = persistedLocked)

        val launchIntent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val pendingIntent = PendingIntent.getActivity(
            context,
            WIDGET_REQUEST_CODE,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        for (widgetId in appWidgetIds) {
            val views = RemoteViews(context.packageName, R.layout.brulion_widget).apply {
                setTextViewText(R.id.widget_title, display.title)
                setTextViewText(R.id.widget_subtitle, display.subtitle)
                setTextViewText(R.id.widget_primary_line, display.primaryLine)
                setTextViewText(R.id.widget_secondary_line, display.secondaryLine)
                setOnClickPendingIntent(R.id.widget_root, pendingIntent)
            }
            appWidgetManager.updateAppWidget(widgetId, views)
        }
    }

    companion object {
        const val WIDGET_PREFS = "io.github.januszbit.brulion.mobile.widget"
        const val KEY_SNAPSHOT_JSON = "snapshot_json"
        private const val WIDGET_REQUEST_CODE = 4201

        fun persistSnapshot(context: Context, snapshot: BrulionWidgetSnapshot) {
            context.getSharedPreferences(WIDGET_PREFS, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_SNAPSHOT_JSON, snapshot.toJson().toString())
                .apply()
        }

        fun readSnapshotJson(context: Context): String? =
            context.getSharedPreferences(WIDGET_PREFS, Context.MODE_PRIVATE)
                .getString(KEY_SNAPSHOT_JSON, null)

        /** Persists a safe [BrulionWidgetSnapshot] and refreshes all placed instances of this widget. */
        fun updateAllWidgets(
            context: Context,
            notes: List<WidgetNoteItem>,
            tasks: List<WidgetTaskItem>,
            generatedAtIso: String,
            appLocked: Boolean,
        ) {
            val snapshot = BrulionWidgetSnapshot.build(
                notes = notes,
                tasks = tasks,
                generatedAtIso = generatedAtIso,
                appLocked = appLocked,
            )
            persistSnapshot(context, snapshot)
            val manager = AppWidgetManager.getInstance(context) ?: return
            val component = ComponentName(context, BrulionGlanceWidgetProvider::class.java)
            val ids = manager.getAppWidgetIds(component)
            if (ids.isNotEmpty()) {
                val updateIntent = Intent(context, BrulionGlanceWidgetProvider::class.java).apply {
                    action = AppWidgetManager.ACTION_APPWIDGET_UPDATE
                    putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, ids)
                }
                context.sendBroadcast(updateIntent)
            }
        }

        /** Pure JVM-testable converter from [BrulionWidgetSnapshot] to safe widget display strings. */
        fun toDisplayState(snapshot: BrulionWidgetSnapshot): WidgetDisplayState {
            if (snapshot.locked || snapshot.redacted) {
                return WidgetDisplayState(
                    title = "Brulion",
                    subtitle = BrulionWidgetSnapshot.LOCKED_TITLE,
                    primaryLine = BrulionWidgetSnapshot.LOCKED_TITLE,
                    secondaryLine = "",
                    redacted = true,
                )
            }

            val topTask = snapshot.tasks.firstOrNull()
            val topNote = snapshot.notes.firstOrNull()
            val subtitle = "${snapshot.noteCount} notes · ${snapshot.openTaskCount} open"
            val primary = when {
                topTask != null -> topTask.text
                topNote != null -> topNote.title
                else -> "No notes or open tasks"
            }
            val secondary = when {
                topTask != null && topTask.overdue && topTask.due.isNotEmpty() -> "Overdue · ${topTask.due}"
                topTask != null && topTask.due.isNotEmpty() -> "Due ${topTask.due}"
                topNote != null && topNote.snippet.isNotEmpty() -> topNote.snippet
                else -> ""
            }
            return WidgetDisplayState(
                title = "Brulion",
                subtitle = subtitle,
                primaryLine = primary,
                secondaryLine = secondary,
                redacted = false,
            )
        }

        /**
         * Pure JVM-testable parser that always re-applies [BrulionWidgetSnapshot.build] lock redaction.
         * Corrupt or missing JSON fails closed to locked/empty display when locked, or clean empty state.
         */
        fun resolveDisplayFromJson(
            rawJson: String?,
            persistedAppLocked: Boolean,
        ): WidgetDisplayState {
            if (persistedAppLocked) {
                val lockedSnap = BrulionWidgetSnapshot.build(
                    notes = emptyList(),
                    tasks = emptyList(),
                    generatedAtIso = "",
                    appLocked = true,
                )
                return toDisplayState(lockedSnap)
            }
            if (rawJson.isNullOrBlank()) {
                return WidgetDisplayState(
                    title = "Brulion",
                    subtitle = "0 notes · 0 open",
                    primaryLine = "Open Brulion to sync",
                    secondaryLine = "",
                    redacted = false,
                )
            }
            return try {
                val obj = JSONObject(rawJson)
                val locked = obj.optBoolean("locked", false) || obj.optBoolean("redacted", false)
                val notes = parseNotes(obj.optJSONArray("notes"))
                val tasks = parseTasks(obj.optJSONArray("tasks"))
                val snap = BrulionWidgetSnapshot.build(
                    notes = notes,
                    tasks = tasks,
                    generatedAtIso = obj.optString("generatedAtIso", ""),
                    appLocked = locked,
                )
                toDisplayState(snap)
            } catch (_: Exception) {
                val failClosed = BrulionWidgetSnapshot.build(
                    notes = emptyList(),
                    tasks = emptyList(),
                    generatedAtIso = "",
                    appLocked = true,
                )
                toDisplayState(failClosed)
            }
        }

        private fun parseNotes(arr: JSONArray?): List<WidgetNoteItem> {
            if (arr == null) return emptyList()
            val out = ArrayList<WidgetNoteItem>(arr.length())
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                out.add(
                    WidgetNoteItem(
                        path = o.optString("path", ""),
                        title = o.optString("title", ""),
                        snippet = o.optString("snippet", ""),
                        favorite = o.optBoolean("favorite", false),
                    ),
                )
            }
            return out
        }

        private fun parseTasks(arr: JSONArray?): List<WidgetTaskItem> {
            if (arr == null) return emptyList()
            val out = ArrayList<WidgetTaskItem>(arr.length())
            for (i in 0 until arr.length()) {
                val o = arr.optJSONObject(i) ?: continue
                out.add(
                    WidgetTaskItem(
                        id = o.optString("id", "task-$i"),
                        path = o.optString("path", ""),
                        pageTitle = o.optString("pageTitle", ""),
                        text = o.optString("text", ""),
                        due = o.optString("due", ""),
                        overdue = o.optBoolean("overdue", false),
                        done = o.optBoolean("done", false),
                    ),
                )
            }
            return out
        }
    }
}
