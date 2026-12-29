package io.github.januszbit.brulion.mobile

import kotlin.math.abs
import kotlin.math.roundToLong

/**
 * All 20 canonical `SettingsSectionId` sections shared across desktop, web, and mobile shells
 * (`web/src/views/settings/types.ts` & `tests/android/mobile-surface-manifest.json`).
 */
enum class MobileSettingsSection(val id: String, val androidOnly: Boolean = false) {
    Appearance("appearance"),
    Editor("editor"),
    Layout("layout"),
    Shortcuts("shortcuts"),
    Language("language"),
    Vault("vault"),
    Sync("sync"),
    Ai("ai"),
    Media("media"),
    Security("security"),
    Reminders("reminders"),
    Backups("backups"),
    System("system"),
    About("about"),
    Integrations("integrations"),
    Automation("automation"),
    Io("io"),
    Publish("publish"),
    Extensions("extensions"),
    Android("android", androidOnly = true),
}

/**
 * All 6 canonical auxiliary views/dialogs shared across every native shell.
 */
enum class MobileAuxiliaryView(val id: String, val titleKey: String) {
    StartView("StartView", "aux.start"),
    IntroView("IntroView", "aux.intro"),
    DrawingBoard("DrawingBoard", "aux.drawing_board"),
    ScanView("ScanView", "aux.scan"),
    BackupsView("BackupsView", "aux.backups"),
    LogsView("LogsView", "aux.logs"),
}

/** Drawing tool kinds supported by Compose `Canvas` in [MobileAuxiliaryView.DrawingBoard]. */
enum class DrawingStrokeTool(val id: String, val strokeWidthPx: Float) {
    Pen("pen", 4f),
    Highlighter("highlighter", 16f),
    Eraser("eraser", 24f),
}

data class DrawingPoint(
    val x: Float,
    val y: Float,
)

data class DrawingStroke(
    val id: Int,
    val tool: DrawingStrokeTool,
    val colorArgb: Long,
    val points: List<DrawingPoint>,
)

/**
 * Reconciled reminder item returned by Blood `reminders_reconcile` / `reminders_next_due`.
 * When `app_locked == true`, Blood enforces `title == "Locked"`, `body == ""`, `redacted == true`.
 */
data class ReconciledReminderView(
    val id: String,
    val source: String,
    val title: String,
    val body: String,
    val dueEpochSec: Long,
    val snoozedUntilSec: Long,
    val dismissed: Boolean,
    val redacted: Boolean,
)

/**
 * Honest fail-closed status banner for host calls or RPCs that cannot run directly inside
 * Blood (`delegate_rust_ffi`, `host_tls_required`, `host_runtime_required`, or errors).
 */
enum class HostStatusKind {
    Ok,
    DelegateRustFfi,
    HostTlsRequired,
    HostRuntimeRequired,
    Error,
}

data class HostStatusBanner(
    val kind: HostStatusKind,
    val command: String,
    val message: String,
)

// -----------------------------------------------------------------------------
// Typed Domain Models (decoded cleanly from Blood/Rust RPC & host responses)
// -----------------------------------------------------------------------------

data class HabitSummaryItem(
    val name: String,
    val schedule: String = "daily",
    val totalChecks: Int = 0,
    val currentStreak: Int = 0,
    val longestStreak: Int = 0,
)

data class FlashcardItem(
    val id: String,
    val kind: String = "Basic",
    val question: String,
    val answer: String,
    val deck: String = "",
    val path: String = "",
    val cardState: String = "New",
    val stability: Double = 0.0,
    val difficulty: Double = 0.0,
    val reps: Int = 0,
    val lapses: Int = 0,
    val dueDate: String = "",
)

data class FlashcardStatsItem(
    val total: Int = 0,
    val newCount: Int = 0,
    val learningCount: Int = 0,
    val dueCount: Int = 0,
    val reviewCount: Int = 0,
    val avgStability: Double = 0.0,
    val avgDifficulty: Double = 0.0,
    val avgRetrievability: Double = 0.0,
)

data class GymMuscleVolumeItem(
    val weekLabel: String,
    val muscle: String,
    val effectiveSets: Double,
    val tonnageKg: Double,
)

data class GymPersonalRecordItem(
    val exerciseName: String,
    val maxWeightKg: Double,
    val maxWeightDate: String,
    val maxE1rmKg: Double,
    val maxE1rmReps: Int,
)

data class GymWeightTrendItem(
    val count: Int = 0,
    val latestKg: Double? = null,
    val latestDate: String = "",
    val deltaVsPreviousKg: Double? = null,
    val movingAvg7dKg: Double? = null,
    val minKg: Double? = null,
    val maxKg: Double? = null,
    val latestBodyFatPct: Double? = null,
)

data class GymSummaryItem(
    val sessionCount: Int = 0,
    val totalTonnageKg: Double = 0.0,
    val muscleVolume: List<GymMuscleVolumeItem> = emptyList(),
    val personalRecords: List<GymPersonalRecordItem> = emptyList(),
    val weightTrend: GymWeightTrendItem = GymWeightTrendItem(),
)

data class CanvasListItem(
    val path: String,
    val name: String,
)

data class CanvasSummaryInfo(
    val path: String,
    val nodeCount: Int,
    val edgeCount: Int,
    val elementCount: Int,
)

data class BaseListItem(
    val path: String,
    val name: String,
)

data class BaseColumnItem(
    val key: String,
    val label: String,
    val readOnly: Boolean = false,
)

data class BaseRowItem(
    val path: String,
    val cells: List<Pair<String, String>>,
)

data class BaseEvaluationItem(
    val path: String,
    val columns: List<BaseColumnItem>,
    val rows: List<BaseRowItem>,
    val hash: String = "",
    val rawYaml: String = "",
)

data class AttachmentItem(
    val relPath: String,
    val fileName: String,
    val extension: String,
    val sizeBytes: Long,
    val referencedBy: List<String>,
)

data class ProjectThreadItem(
    val id: String,
    val title: String,
    val projectId: String = "",
    val agent: String = "",
    val updatedAt: String = "",
    val turnCount: Int = 0,
    val path: String = "",
    val isProject: Boolean = false,
)

data class ExtensionItem(
    val id: String,
    val name: String,
    val description: String = "",
    val path: String = "",
    val kind: String = "BuiltIn",
    val enabled: Boolean = false,
    val approved: Boolean = false,
    val overridden: Boolean = false,
    val declaredPermissions: List<String> = emptyList(),
)

data class PdfInspectInfo(
    val path: String,
    val annotationCount: Int = 0,
    val pageCount: Int? = null,
    val sizeBytes: Long? = null,
)

enum class AgentTurnPhaseView(val id: String) {
    Idle("Idle"),
    Starting("Starting"),
    Streaming("Streaming"),
    AwaitingPermission("AwaitingPermission"),
    Canceling("Canceling"),
    Errored("Errored"),
    ;

    companion object {
        fun fromRaw(raw: String?): AgentTurnPhaseView = when (raw?.trim()?.lowercase()) {
            "starting" -> Starting
            "streaming" -> Streaming
            "awaitingpermission", "awaiting_permission" -> AwaitingPermission
            "canceling", "cancelling" -> Canceling
            "errored", "error", "failed" -> Errored
            else -> Idle
        }
    }
}

data class QueuedPromptItem(
    val id: Long,
    val text: String,
)

data class AgentThreadStreamView(
    val threadId: String,
    val phase: AgentTurnPhaseView = AgentTurnPhaseView.Idle,
    val activePrompt: String = "",
    val streamedText: String = "",
    val pendingPermissionId: String = "",
    val pendingPermissionSummary: String = "",
    val lastError: String = "",
    val queue: List<QueuedPromptItem> = emptyList(),
)

data class BackupSummaryItem(
    val id: String,
    val createdAt: String,
    val noteCount: Int,
    val totalBytes: Long,
    val manifestChecksum: String,
    val filePath: String,
)

enum class LogLevelFilter(val id: String) {
    All("all"),
    Info("info"),
    Warn("warn"),
    Error("error"),
    Debug("debug"),
}

data class DiagnosticLogItem(
    val seq: Long,
    val level: String,
    val source: String,
    val message: String,
) {
    val levelNormalized: String
        get() = when (level.trim().lowercase()) {
            "warning", "warn" -> "warn"
            "error", "err", "fatal", "critical" -> "error"
            "debug", "trace" -> "debug"
            else -> "info"
        }

    fun matches(filter: LogLevelFilter): Boolean = when (filter) {
        LogLevelFilter.All -> true
        LogLevelFilter.Info -> levelNormalized == "info"
        LogLevelFilter.Warn -> levelNormalized == "warn"
        LogLevelFilter.Error -> levelNormalized == "error"
        LogLevelFilter.Debug -> levelNormalized == "debug"
    }
}

/** Pure-Kotlin locale-safe formatting helpers for structured mobile cards. */
object BrulionFormatters {
    fun oneDecimal(value: Double): String {
        if (!value.isFinite()) return "0"
        val scaled = (value * 10.0).roundToLong()
        val absScaled = abs(scaled)
        val whole = absScaled / 10L
        val frac = absScaled % 10L
        val sign = if (scaled < 0L) "-" else ""
        return if (frac == 0L) "$sign$whole" else "$sign$whole.$frac"
    }

    fun percent(ratio: Double): String {
        if (!ratio.isFinite()) return "0%"
        val pct = (ratio.coerceIn(0.0, 1.0) * 100.0).roundToLong()
        return "$pct%"
    }

    fun byteSize(bytes: Long): String {
        val safe = bytes.coerceAtLeast(0L)
        return when {
            safe < 1024L -> "$safe B"
            safe < 1024L * 1024L -> "${oneDecimal(safe / 1024.0)} KB"
            safe < 1024L * 1024L * 1024L -> "${oneDecimal(safe / (1024.0 * 1024.0))} MB"
            else -> "${oneDecimal(safe / (1024.0 * 1024.0 * 1024.0))} GB"
        }
    }

    fun fileDisplayName(path: String): String =
        path.trimEnd('/').substringAfterLast('/').ifBlank { path }

    fun shortTimestamp(raw: String): String {
        val trimmed = raw.trim()
        if (trimmed.length >= 16 && trimmed.contains('T')) {
            return trimmed.substring(0, 16).replace('T', ' ')
        }
        return trimmed
    }
}

/**
 * Resilient typed decoders for all domain, agent, backup, and diagnostic JSON payloads.
 * Accepts `snake_case` and `camelCase`, unwraps nested envelopes (`data`, `result`,
 * `result_json`, `items`, etc.) and Blood `HostRecord { id, json }` entries, and never throws.
 */
object BrulionDomainDecoders {

    private fun unwrapList(raw: String, vararg arrayKeys: String): List<BrulionJsonValue> {
        val root = BrulionJson.unwrap(raw) ?: return emptyList()
        return when (root) {
            is BrulionJsonValue.Arr -> root.items
            is BrulionJsonValue.Obj -> {
                for (key in arrayKeys) {
                    val found = root.arr(key)
                    if (found.isNotEmpty()) return found
                }
                val fallbacks = listOf("items", "entries", "list", "files", "rows", "summaries", "records")
                for (key in fallbacks) {
                    val found = root.arr(key)
                    if (found.isNotEmpty()) return found
                }
                emptyList()
            }
            else -> emptyList()
        }
    }

    private fun unwrapObject(raw: String): BrulionJsonValue.Obj? {
        val root = BrulionJson.unwrap(raw) ?: return null
        return root as? BrulionJsonValue.Obj
    }

    /** Unwraps Blood `HostRecord { id, json }` into `(id, innerObject)` if present. */
    private fun unwrapHostRecord(obj: BrulionJsonValue.Obj): Pair<String, BrulionJsonValue.Obj> {
        val recordId = obj.str("id").orEmpty()
        val rawInner = obj.fields["json"]
        val innerObj = when (rawInner) {
            is BrulionJsonValue.Obj -> rawInner
            is BrulionJsonValue.Str -> BrulionJson.parse(rawInner.value) as? BrulionJsonValue.Obj
            else -> null
        }
        return if (innerObj != null) recordId to innerObj else recordId to obj
    }

    fun decodeHabits(raw: String): List<HabitSummaryItem> =
        unwrapList(raw, "habits", "summaries").mapNotNull { entry ->
            when (entry) {
                is BrulionJsonValue.Obj -> {
                    val name = entry.str("name", "title", "habit")?.trim().orEmpty()
                    if (name.isEmpty()) return@mapNotNull null
                    HabitSummaryItem(
                        name = name,
                        schedule = entry.str("schedule", "frequency")?.ifBlank { "daily" } ?: "daily",
                        totalChecks = (entry.long("total_checks", "totalChecks", "checks") ?: 0L).toInt().coerceAtLeast(0),
                        currentStreak = (entry.long("current_streak", "currentStreak", "streak") ?: 0L).toInt().coerceAtLeast(0),
                        longestStreak = (entry.long("longest_streak", "longestStreak", "bestStreak", "best_streak") ?: 0L).toInt().coerceAtLeast(0),
                    )
                }
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }?.let { HabitSummaryItem(name = it) }
                else -> null
            }
        }

    fun decodeFlashcardsDue(raw: String): List<FlashcardItem> =
        unwrapList(raw, "cards", "due", "flashcards").mapNotNull { entry ->
            val obj = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val question = obj.str("question", "front")?.trim().orEmpty()
            val answer = obj.str("answer", "back")?.trim().orEmpty()
            if (question.isEmpty() && answer.isEmpty()) return@mapNotNull null
            val fsrs = obj.obj("card", "fsrs")
            val dueRaw = fsrs?.fields?.get("due")
            val dueStr = when (dueRaw) {
                is BrulionJsonValue.Str -> dueRaw.value
                is BrulionJsonValue.Obj -> {
                    val y = dueRaw.long("year")
                    val m = dueRaw.long("month")
                    val d = dueRaw.long("day")
                    if (y != null && m != null && d != null) {
                        "$y-${m.toString().padStart(2, '0')}-${d.toString().padStart(2, '0')}"
                    } else ""
                }
                else -> obj.str("due", "dueDate", "due_date").orEmpty()
            }
            FlashcardItem(
                id = obj.str("id", "cardId", "card_id")?.ifBlank { question.hashCode().toString() }
                    ?: question.hashCode().toString(),
                kind = obj.str("kind", "type") ?: "Basic",
                question = question.ifBlank { answer },
                answer = answer,
                deck = obj.str("deck") ?: obj.stringList("decks").firstOrNull().orEmpty(),
                path = obj.str("path").orEmpty(),
                cardState = fsrs?.str("state") ?: obj.str("state") ?: "New",
                stability = fsrs?.double("stability") ?: obj.double("stability") ?: 0.0,
                difficulty = fsrs?.double("difficulty") ?: obj.double("difficulty") ?: 0.0,
                reps = (fsrs?.long("reps") ?: obj.long("reps") ?: 0L).toInt().coerceAtLeast(0),
                lapses = (fsrs?.long("lapses") ?: obj.long("lapses") ?: 0L).toInt().coerceAtLeast(0),
                dueDate = dueStr,
            )
        }

    fun decodeFlashcardStats(raw: String): FlashcardStatsItem? {
        val obj = unwrapObject(raw) ?: return null
        val hasKnownKey = listOf("total", "due_count", "dueCount", "new_count", "newCount", "review_count", "reviewCount")
            .any { it in obj.fields }
        if (!hasKnownKey) return null
        return FlashcardStatsItem(
            total = (obj.long("total") ?: 0L).toInt().coerceAtLeast(0),
            newCount = (obj.long("new_count", "newCount") ?: 0L).toInt().coerceAtLeast(0),
            learningCount = (obj.long("learning_count", "learningCount") ?: 0L).toInt().coerceAtLeast(0),
            dueCount = (obj.long("due_count", "dueCount") ?: 0L).toInt().coerceAtLeast(0),
            reviewCount = (obj.long("review_count", "reviewCount") ?: 0L).toInt().coerceAtLeast(0),
            avgStability = obj.double("avg_stability", "avgStability") ?: 0.0,
            avgDifficulty = obj.double("avg_difficulty", "avgDifficulty") ?: 0.0,
            avgRetrievability = obj.double("avg_retrievability", "avgRetrievability") ?: 0.0,
        )
    }

    fun decodeGymSummary(raw: String): GymSummaryItem? {
        val obj = unwrapObject(raw) ?: return null
        val hasKnownKey = listOf(
            "session_count", "sessionCount", "total_tonnage_kg", "totalTonnageKg",
            "muscle_volume", "muscleVolume", "personal_records", "personalRecords",
            "weight_trend", "weightTrend",
        ).any { it in obj.fields }
        if (!hasKnownKey) return null

        val volume = obj.arr("muscle_volume", "muscleVolume").mapNotNull { entry ->
            val v = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val muscle = v.str("muscle")?.trim().orEmpty()
            if (muscle.isEmpty()) return@mapNotNull null
            GymMuscleVolumeItem(
                weekLabel = v.str("week_label", "weekLabel").orEmpty(),
                muscle = muscle,
                effectiveSets = v.double("effective_sets", "effectiveSets") ?: 0.0,
                tonnageKg = v.double("tonnage_kg", "tonnageKg") ?: 0.0,
            )
        }
        val prs = obj.arr("personal_records", "personalRecords").mapNotNull { entry ->
            val p = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val name = p.str("exercise_name", "exerciseName", "exercise_key", "exerciseKey")?.trim().orEmpty()
            if (name.isEmpty()) return@mapNotNull null
            val dateRaw = p.fields["max_weight_date"] ?: p.fields["maxWeightDate"]
            val dateStr = when (dateRaw) {
                is BrulionJsonValue.Str -> dateRaw.value
                is BrulionJsonValue.Obj -> {
                    val y = dateRaw.long("year")
                    val m = dateRaw.long("month")
                    val d = dateRaw.long("day")
                    if (y != null && m != null && d != null) {
                        "$y-${m.toString().padStart(2, '0')}-${d.toString().padStart(2, '0')}"
                    } else ""
                }
                else -> ""
            }
            GymPersonalRecordItem(
                exerciseName = name,
                maxWeightKg = p.double("max_weight_kg", "maxWeightKg") ?: 0.0,
                maxWeightDate = dateStr,
                maxE1rmKg = p.double("max_e1rm_kg", "maxE1rmKg") ?: 0.0,
                maxE1rmReps = (p.long("max_e1rm_reps", "maxE1rmReps") ?: 0L).toInt().coerceAtLeast(0),
            )
        }
        val wtObj = obj.obj("weight_trend", "weightTrend")
        val wtDateRaw = wtObj?.fields?.get("latest_date") ?: wtObj?.fields?.get("latestDate")
        val wtDateStr = when (wtDateRaw) {
            is BrulionJsonValue.Str -> wtDateRaw.value
            is BrulionJsonValue.Obj -> {
                val y = wtDateRaw.long("year")
                val m = wtDateRaw.long("month")
                val d = wtDateRaw.long("day")
                if (y != null && m != null && d != null) {
                    "$y-${m.toString().padStart(2, '0')}-${d.toString().padStart(2, '0')}"
                } else ""
            }
            else -> ""
        }
        val weightTrend = GymWeightTrendItem(
            count = (wtObj?.long("count") ?: 0L).toInt().coerceAtLeast(0),
            latestKg = wtObj?.double("latest_kg", "latestKg"),
            latestDate = wtDateStr,
            deltaVsPreviousKg = wtObj?.double("delta_vs_previous_kg", "deltaVsPreviousKg"),
            movingAvg7dKg = wtObj?.double("moving_avg_7d_kg", "movingAvg7dKg"),
            minKg = wtObj?.double("min_kg", "minKg"),
            maxKg = wtObj?.double("max_kg", "maxKg"),
            latestBodyFatPct = wtObj?.double("latest_body_fat_pct", "latestBodyFatPct"),
        )
        return GymSummaryItem(
            sessionCount = (obj.long("session_count", "sessionCount") ?: 0L).toInt().coerceAtLeast(0),
            totalTonnageKg = obj.double("total_tonnage_kg", "totalTonnageKg") ?: 0.0,
            muscleVolume = volume,
            personalRecords = prs,
            weightTrend = weightTrend,
        )
    }

    fun decodeGymExercises(raw: String): List<String> =
        unwrapList(raw, "exercises").mapNotNull { entry ->
            when (entry) {
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }
                is BrulionJsonValue.Obj -> entry.str("name", "exercise", "title")?.trim()?.takeIf { it.isNotEmpty() }
                else -> null
            }
        }

    fun decodeCanvasList(raw: String): List<CanvasListItem> =
        unwrapList(raw, "canvases", "files").mapNotNull { entry ->
            when (entry) {
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }?.let {
                    CanvasListItem(path = it, name = BrulionFormatters.fileDisplayName(it))
                }
                is BrulionJsonValue.Obj -> {
                    val path = entry.str("path", "rel_path", "relPath")?.trim().orEmpty()
                    if (path.isEmpty()) return@mapNotNull null
                    CanvasListItem(
                        path = path,
                        name = entry.str("name", "title")?.ifBlank { null } ?: BrulionFormatters.fileDisplayName(path),
                    )
                }
                else -> null
            }
        }

    fun decodeCanvasSummary(path: String, raw: String): CanvasSummaryInfo? {
        val obj = unwrapObject(raw) ?: return null
        val nodes = obj.arr("nodes").size
        val edges = obj.arr("edges").size
        val elements = obj.arr("elements").size
        return CanvasSummaryInfo(
            path = path,
            nodeCount = nodes,
            edgeCount = edges,
            elementCount = elements,
        )
    }

    fun decodeBasesList(raw: String): List<BaseListItem> =
        unwrapList(raw, "bases", "files").mapNotNull { entry ->
            when (entry) {
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }?.let {
                    BaseListItem(path = it, name = BrulionFormatters.fileDisplayName(it))
                }
                is BrulionJsonValue.Obj -> {
                    val path = entry.str("path", "rel_path", "relPath")?.trim().orEmpty()
                    if (path.isEmpty()) return@mapNotNull null
                    BaseListItem(
                        path = path,
                        name = entry.str("name", "title")?.ifBlank { null } ?: BrulionFormatters.fileDisplayName(path),
                    )
                }
                else -> null
            }
        }

    fun decodeBaseEvaluation(path: String, raw: String): BaseEvaluationItem? {
        val obj = unwrapObject(raw) ?: return null
        val hash = obj.str("hash").orEmpty()
        val rawYaml = obj.str("yaml").orEmpty()
        val evalObj = obj.obj("result") ?: obj
        val columns = evalObj.arr("columns").mapNotNull { entry ->
            when (entry) {
                is BrulionJsonValue.Obj -> {
                    val key = entry.str("key", "id", "property", "name")?.trim().orEmpty()
                    if (key.isEmpty()) return@mapNotNull null
                    val colType = entry.str("type", "kind").orEmpty().lowercase()
                    val isReadOnly = (entry.bool("readOnly", "read_only") == true) ||
                        key.startsWith("file.", ignoreCase = true) ||
                        key.startsWith("formula.", ignoreCase = true) ||
                        colType == "formula"
                    BaseColumnItem(
                        key = key,
                        label = entry.str("label", "name", "display_name", "displayName")?.ifBlank { key } ?: key,
                        readOnly = isReadOnly,
                    )
                }
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }?.let {
                    val isReadOnly = it.startsWith("file.", ignoreCase = true) || it.startsWith("formula.", ignoreCase = true)
                    BaseColumnItem(it, it, readOnly = isReadOnly)
                }
                else -> null
            }
        }
        val rows = evalObj.arr("rows").mapNotNull { entry ->
            val r = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val rowPath = r.str("path", "page_path", "pagePath", "id").orEmpty()
            val cells = r.arr("cells").mapNotNull { c ->
                val co = c as? BrulionJsonValue.Obj ?: return@mapNotNull null
                val k = co.str("key", "column", "property").orEmpty()
                val v = co.str("value", "display", "text") ?: when (val rawV = co.fields["value"]) {
                    is BrulionJsonValue.Str -> rawV.value
                    is BrulionJsonValue.Num -> rawV.raw
                    is BrulionJsonValue.Bool -> rawV.value.toString()
                    else -> ""
                }
                if (k.isEmpty() && v.isEmpty()) null else k to v
            }
            BaseRowItem(path = rowPath, cells = cells)
        }
        return BaseEvaluationItem(path = path, columns = columns, rows = rows, hash = hash, rawYaml = rawYaml)
    }

    fun decodeAttachments(raw: String): List<AttachmentItem> =
        unwrapList(raw, "attachments", "files").mapNotNull { entry ->
            val obj = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val relPath = obj.str("rel_path", "relPath", "path")?.trim().orEmpty()
            val fileName = obj.str("file_name", "fileName", "name")?.trim().orEmpty()
                .ifBlank { BrulionFormatters.fileDisplayName(relPath) }
            if (relPath.isEmpty() && fileName.isEmpty()) return@mapNotNull null
            val ext = obj.str("extension", "ext").orEmpty()
                .ifBlank { fileName.substringAfterLast('.', "").lowercase() }
            AttachmentItem(
                relPath = relPath.ifBlank { fileName },
                fileName = fileName,
                extension = ext.lowercase(),
                sizeBytes = (obj.long("size_bytes", "sizeBytes", "size") ?: 0L).coerceAtLeast(0L),
                referencedBy = obj.stringList("referenced_by", "referencedBy", "references"),
            )
        }

    fun decodeProjectThreads(raw: String, isProject: Boolean = false): List<ProjectThreadItem> =
        unwrapList(raw, "threads", "projects").mapNotNull { entry ->
            val outer = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val (recId, inner) = unwrapHostRecord(outer)
            val id = inner.str("id", "thread_id", "threadId")?.ifBlank { recId } ?: recId
            val title = inner.str("title", "name")?.trim().orEmpty()
                .ifBlank { inner.str("path")?.let(BrulionFormatters::fileDisplayName).orEmpty() }
                .ifBlank { id }
            if (title.isEmpty() && id.isEmpty()) return@mapNotNull null
            val turns = inner.arr("turns").size
            ProjectThreadItem(
                id = id.ifBlank { title },
                title = title,
                projectId = inner.str("project_id", "projectId").orEmpty(),
                agent = inner.str("agent", "provider", "model").orEmpty(),
                updatedAt = inner.str("updated_at", "updatedAt", "created_at", "createdAt").orEmpty(),
                turnCount = turns,
                path = inner.str("path", "root").orEmpty(),
                isProject = isProject,
            )
        }

    fun decodeExtensions(raw: String): List<ExtensionItem> =
        unwrapList(raw, "extensions", "plugins").mapNotNull { entry ->
            val obj = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val id = obj.str("id", "ext_id", "extId")?.trim().orEmpty()
            val name = obj.str("name", "title")?.trim().orEmpty().ifBlank { id }
            if (id.isEmpty() && name.isEmpty()) return@mapNotNull null
            ExtensionItem(
                id = id.ifBlank { name },
                name = name,
                description = obj.str("description", "summary").orEmpty(),
                path = obj.str("path").orEmpty(),
                kind = obj.str("kind", "type") ?: "BuiltIn",
                enabled = obj.bool("enabled") ?: false,
                approved = obj.bool("approved") ?: false,
                overridden = obj.bool("overridden") ?: false,
                declaredPermissions = obj.stringList("declared_permissions", "declaredPermissions", "permissions"),
            )
        }

    fun decodePdfInspect(raw: String, fallbackPath: String): PdfInspectInfo? {
        val obj = unwrapObject(raw) ?: return null
        val path = obj.str("path")?.ifBlank { fallbackPath } ?: fallbackPath
        val hasKnownKey = listOf("path", "annotationCount", "annotation_count", "pageCount", "page_count", "sizeBytes", "size_bytes")
            .any { it in obj.fields }
        if (!hasKnownKey) return null
        return PdfInspectInfo(
            path = path,
            annotationCount = (obj.long("annotationCount", "annotation_count") ?: 0L).toInt().coerceAtLeast(0),
            pageCount = obj.long("pageCount", "page_count")?.toInt()?.coerceAtLeast(0),
            sizeBytes = obj.long("sizeBytes", "size_bytes")?.coerceAtLeast(0L),
        )
    }

    fun decodeAgentThreadStream(raw: String): AgentThreadStreamView? {
        val obj = unwrapObject(raw) ?: return null
        val threadId = obj.str("thread_id", "threadId")?.trim().orEmpty()
        val hasKnownKey = listOf("thread_id", "threadId", "phase", "active_prompt", "activePrompt", "streamed_text", "streamedText", "queue")
            .any { it in obj.fields }
        if (!hasKnownKey) return null
        val queue = obj.arr("queue").mapIndexedNotNull { idx, entry ->
            when (entry) {
                is BrulionJsonValue.Obj -> {
                    val txt = entry.str("text", "prompt")?.trim().orEmpty()
                    if (txt.isEmpty()) return@mapIndexedNotNull null
                    QueuedPromptItem(id = entry.long("id") ?: (idx + 1L), text = txt)
                }
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }?.let {
                    QueuedPromptItem(id = idx + 1L, text = it)
                }
                else -> null
            }
        }
        return AgentThreadStreamView(
            threadId = threadId.ifBlank { "default" },
            phase = AgentTurnPhaseView.fromRaw(obj.str("phase", "status")),
            activePrompt = obj.str("active_prompt", "activePrompt").orEmpty(),
            streamedText = obj.str("streamed_text", "streamedText", "delta").orEmpty(),
            pendingPermissionId = obj.str("pending_permission_id", "pendingPermissionId").orEmpty(),
            pendingPermissionSummary = obj.str("pending_permission_summary", "pendingPermissionSummary").orEmpty(),
            lastError = obj.str("last_error", "lastError", "error").orEmpty(),
            queue = queue,
        )
    }

    fun decodeBackups(raw: String): List<BackupSummaryItem> =
        unwrapList(raw, "backups").mapNotNull { entry ->
            val obj = entry as? BrulionJsonValue.Obj ?: return@mapNotNull null
            val id = obj.str("id", "backupId", "backup_id")?.trim().orEmpty()
            if (id.isEmpty()) return@mapNotNull null
            BackupSummaryItem(
                id = id,
                createdAt = obj.str("created_at", "createdAt", "timestamp").orEmpty(),
                noteCount = (obj.long("note_count", "noteCount", "notes") ?: 0L).toInt().coerceAtLeast(0),
                totalBytes = (obj.long("total_bytes", "totalBytes", "size_bytes", "sizeBytes") ?: 0L).coerceAtLeast(0L),
                manifestChecksum = obj.str("manifest_checksum", "manifestChecksum", "checksum").orEmpty(),
                filePath = obj.str("file_path", "filePath", "path").orEmpty(),
            )
        }

    fun decodeDiagnosticLogs(raw: String): List<DiagnosticLogItem> =
        unwrapList(raw, "logs", "entries").mapIndexedNotNull { idx, entry ->
            when (entry) {
                is BrulionJsonValue.Obj -> {
                    val msg = entry.str("message", "msg", "text").orEmpty()
                    val src = entry.str("source", "component", "tag").orEmpty()
                    if (msg.isEmpty() && src.isEmpty()) return@mapIndexedNotNull null
                    DiagnosticLogItem(
                        seq = entry.long("seq", "id") ?: (idx + 1L),
                        level = entry.str("level", "severity") ?: "info",
                        source = src.ifBlank { "app" },
                        message = msg,
                    )
                }
                is BrulionJsonValue.Str -> entry.value.trim().takeIf { it.isNotEmpty() }?.let {
                    DiagnosticLogItem(seq = idx + 1L, level = "info", source = "app", message = it)
                }
                else -> null
            }
        }
}

/**
 * Dynamic `FLAG_SECURE` policy matching Brulion's Android privacy contract:
 * never allow OS screenshots or recent-apps previews while locked, viewing an
 * encrypted `.mdenc` note, or when explicit screen-capture protection is enabled.
 */
object BrulionFlagSecurePolicy {
    fun shouldEnableFlagSecure(
        appLocked: Boolean,
        activePagePath: String?,
        explicitScreenProtection: Boolean,
        activeNoteEncrypted: Boolean = false,
    ): Boolean {
        if (appLocked || explicitScreenProtection || activeNoteEncrypted) return true
        val norm = activePagePath?.trim()?.lowercase() ?: return false
        return norm.endsWith(".mdenc")
    }
}

/** Classifies a `HostReply` or `RpcResponse` honestly without ever dumping raw JSON payloads to users. */
object HostReplyClassifier {
    fun classify(command: String, response: RpcResponse): HostStatusBanner = when {
        response.ok -> HostStatusBanner(
            kind = HostStatusKind.Ok,
            command = command,
            message = BrulionJson.extractHumanMessage(response.json) ?: "OK",
        )
        response.json.contains("delegate_rust_ffi") -> HostStatusBanner(
            kind = HostStatusKind.DelegateRustFfi,
            command = command,
            message = "Handled by encrypted storage engine.",
        )
        response.json.contains("host_tls_required") || response.json.contains("\"route\":\"HostTlsRequired\"") -> HostStatusBanner(
            kind = HostStatusKind.HostTlsRequired,
            command = command,
            message = "Secure HTTPS connection is not configured on this device.",
        )
        response.json.contains("host_runtime_required") ||
            response.json.contains("\"route\":\"HostRuntimeRequired\"") ||
            response.json.contains("host_image_codec_required") ||
            response.json.contains("host_pdf_codec_required") ||
            response.json.contains("host_pty_required") ||
            response.json.contains("host_stt_runtime_required") ||
            response.json.contains("host_sandbox_vm_required") ||
            response.json.contains("host_process_runtime_required") ||
            response.json.contains("host_llm_provider_required") -> HostStatusBanner(
            kind = HostStatusKind.HostRuntimeRequired,
            command = command,
            message = "This feature requires host app support that is not attached to this session.",
        )
        else -> HostStatusBanner(
            kind = HostStatusKind.Error,
            command = command,
            message = BrulionJson.extractHumanMessage(response.error)
                ?: BrulionJson.extractHumanMessage(response.json)
                ?: "Could not complete request.",
        )
    }
}
