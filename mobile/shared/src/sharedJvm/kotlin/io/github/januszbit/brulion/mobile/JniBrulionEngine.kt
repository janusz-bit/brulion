package io.github.januszbit.brulion.mobile

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/**
 * Live hybrid native engine for Android & JVM/Desktop:
 * - Routes all 229 non-crypto RPCs, 272 host commands, UI orchestration state machine,
 *   and EN/PL/DE i18n directly to pure Blood (`libbrulion_blood.so`).
 * - Routes ALL 12 `encryption.*` and `lock.*` RPCs strictly to audited Rust
 *   (`libbrulion_platform_ffi.so`, ChaCha20-Poly1305 + Argon2id + `rustls`).
 * - Verifies fail-closed delegation (`delegate_rust_ffi`) on `libbrulion_blood.so`.
 */
class JniBrulionEngine(
    private val bloodHandle: Long,
    private val rustHandle: Long,
    private val clock: BrulionClock = systemBrulionClock(),
    private val isDiskSession: Boolean = false,
    private val diskVaultDir: String? = null,
) : BrulionEngine {

    override val todayIso: String
        get() = clock.todayIso()

    private var closed = false

    companion object {
        private fun resolveClock(clock: BrulionClock, todayIsoOverride: String?): BrulionClock =
            if (todayIsoOverride.isNullOrBlank()) {
                clock
            } else {
                FixedBrulionClock(todayIsoOverride, clock.nowEpochSec())
            }

        fun openMemory(
            platform: Int = BrulionHybridJni.PLATFORM_ANDROID,
            seedSample: Boolean = true,
            vaultPath: String = "/brulion-mobile",
            clock: BrulionClock = systemBrulionClock(),
            todayIso: String? = null,
        ): JniBrulionEngine {
            val blood = BrulionHybridJni.bloodOpenMemory(platform)
            val rust = try {
                BrulionHybridJni.rustOpenMemory(platform)
            } catch (t: Throwable) {
                BrulionHybridJni.bloodClose(blood)
                throw t
            }
            val engine = JniBrulionEngine(
                bloodHandle = blood,
                rustHandle = rust,
                clock = resolveClock(clock, todayIso),
            )
            val rootJson = JSONObject()
                .put("name", "Brulion Mobile")
                .put("path", vaultPath)
                .toString()
            engine.callBlood("vault.create", rootJson)
            // Keep Rust session vault aligned so encryption.* RPCs operate on the same vault path
            engine.callRust("vault.create", rootJson)
            if (seedSample) {
                engine.seedSampleNotebook()
            }
            return engine
        }

        fun openDisk(
            configDir: String,
            dataDir: String,
            vaultDir: String,
            platform: Int = BrulionHybridJni.PLATFORM_ANDROID,
            clock: BrulionClock = systemBrulionClock(),
            todayIso: String? = null,
        ): JniBrulionEngine {
            val blood = BrulionHybridJni.bloodOpenDisk(configDir, dataDir, platform)
            val rust = try {
                BrulionHybridJni.rustOpenDisk(configDir, dataDir, platform)
            } catch (t: Throwable) {
                BrulionHybridJni.bloodClose(blood)
                throw t
            }
            val engine = JniBrulionEngine(
                bloodHandle = blood,
                rustHandle = rust,
                clock = resolveClock(clock, todayIso),
                isDiskSession = true,
                diskVaultDir = vaultDir,
            )
            val openParams = JSONObject().put("path", vaultDir).toString()
            val createParams = JSONObject()
                .put("name", "Brulion")
                .put("path", vaultDir)
                .toString()
            val opened = engine.callBlood("vault.open", openParams)
            if (!opened.ok) {
                engine.callBlood("vault.create", createParams)
            }
            val rustOpened = engine.callRust("vault.open", openParams)
            if (!rustOpened.ok) {
                engine.callRust("vault.create", createParams)
            }
            return engine
        }
    }

    private fun callBlood(method: String, paramsJson: String): RpcResponse {
        check(!closed) { "JniBrulionEngine is closed" }
        val res = BrulionHybridJni.bloodRpc(bloodHandle, method, paramsJson)
        return RpcResponse(ok = res.isOk, json = res.json, error = if (res.isOk) "" else res.json)
    }

    private fun callRust(method: String, paramsJson: String): RpcResponse {
        check(!closed) { "JniBrulionEngine is closed" }
        val res = BrulionHybridJni.rustRpc(rustHandle, method, paramsJson)
        return RpcResponse(ok = res.isOk, json = res.json, error = if (res.isOk) "" else res.json)
    }

    fun seedSampleNotebook() {
        val today = todayIso
        val yesterday = BrulionIsoDates.addDays(today, -1L) ?: today
        val twoDaysAgo = BrulionIsoDates.addDays(today, -2L) ?: today
        val tomorrow = BrulionIsoDates.addDays(today, 1L) ?: today

        val todayMd = """
            # $today

            - Review [[Mobile Compose Roadmap]] touch targets and pill navigation #mobile
            - [ ] Verify exact alarm handoff with brulion-android ⏰ 17:30 📅 $today
            - [ ] Audit E2EE JNI delegation to Rust ChaCha20-Poly1305 📅 $twoDaysAgo
            - [x] Link libbrulion_blood.so + libbrulion_platform_ffi.so via C11 JNI ✅ $today
            - Agent checked Nocny 2 contrast thresholds on 412dp phone layout #agent
        """.trimIndent() + "\n"

        val yesterdayMd = """
            # $yesterday

            - Chose Kotlin / Jetpack Compose Multiplatform for Mobile over WebView.
            - [x] Verified BrulionJniBridge live JVM integration ✅ $yesterday
            - Linked [[Nocny 2 Mobile Tokens]] and [[Offline E2EE Vault]].
        """.trimIndent() + "\n"

        val roadmapMd = """
            # Mobile Compose Roadmap

            Tags: #mobile #compose #nocny2

            ## Phase 1 — Shell & Note Editor
            - Floating 60 dp pill bar with Journal, Tasks, Search, and Agents
            - Single-column flat menu drawer for secondary destinations and pages
            - [ ] Test offline note editing & DirtyDraft unsaved confirmation ⏰ 19:00 📅 $today
            - [ ] Verify Papier 2 light surface and 1.3x Android font scale

            ## Phase 2 — Native Android Services
            - Reuse exact alarms, widgets, quick tiles, and camera scanner from brulion-android
            - See [[Nocny 2 Mobile Tokens]] and [[Offline E2EE Vault]]
        """.trimIndent() + "\n"

        val tokensMd = """
            # Nocny 2 Mobile Tokens

            Tags: #design #nocny2

            ## Phone Surface Rules
            - True black ground (`#000000`) full-bleed with 20 dp side padding
            - Live margin ticks 10 dp from edge: coral dot, amber alarm, crimson overdue, violet agent
            - Touch targets strictly >= 44 dp (48 dp comfortable list rows)
            - See [[Mobile Compose Roadmap]]
        """.trimIndent() + "\n"

        val e2eeMd = """
            # Offline E2EE Vault

            Tags: #security #e2ee #rust

            ## Trusted Computing Base
            - All 12 encryption.* and lock.* RPCs route exclusively to audited Rust FFI.
            - ChaCha20-Poly1305 AEAD, Argon2id KDF, and rustls TLS stay in pure Rust.
            - [ ] Verify whole-note .mdenc encrypt/unlock roundtrip over JNI 📅 $tomorrow
        """.trimIndent() + "\n"

        val notes = listOf(
            "journals/$today.md" to todayMd,
            "journals/$yesterday.md" to yesterdayMd,
            "Projects/Mobile Compose Roadmap.md" to roadmapMd,
            "Notes/Nocny 2 Mobile Tokens.md" to tokensMd,
            "Notes/Offline E2EE Vault.md" to e2eeMd,
        )
        for ((path, content) in notes) {
            val payload = JSONObject().put("path", path).put("content", content).toString()
            callBlood("page.create", payload)
            if (!isDiskSession) {
                syncPageToRust(path, content)
            }
        }
        callBlood("page.toggleFavorite", JSONObject().put("pageId", "Projects/Mobile Compose Roadmap.md").toString())
    }

    private fun syncPageToRust(path: String, content: String): String? {
        val norm = path.trimStart('/')
        val folder = norm.substringBeforeLast('/', "").trim('/')
        val stem = norm.substringAfterLast('/').removeSuffix(".md")
        val createJson = JSONObject().put("title", stem)
        if (folder.isNotEmpty()) {
            createJson.put("folderId", folder)
        }
        val created = callRust("page.create", createJson.toString())
        val rustId = if (created.ok && created.json.startsWith("{")) {
            JSONObject(created.json).optString("id", norm).ifBlank { norm }
        } else {
            norm
        }
        callRust("page.write", JSONObject().put("pageId", rustId).put("content", content).toString())
        return rustId
    }

    private fun refreshVaultFromDisk(call: (String, String) -> RpcResponse): RpcResponse? {
        val dir = diskVaultDir?.takeIf { it.isNotBlank() } ?: return null
        return call("vault.open", JSONObject().put("path", dir).toString())
    }

    private fun needsRustDiskRefresh(method: String): Boolean =
        when (method.trim()) {
            "encryption.status",
            "encryption.unlockNote",
            "encryption.encryptNote",
            "encryption.decryptNotePermanently",
            "encryption.encryptInline",
            "encryption.decryptInline",
            -> true
            else -> false
        }

    private fun mutatesDiskForEncryption(method: String, paramsJson: String): Boolean =
        when (method.trim()) {
            "encryption.encryptNote",
            "encryption.decryptNotePermanently",
            "encryption.encryptInline",
            -> true
            "encryption.decryptInline" -> try {
                JSONObject(paramsJson.ifBlank { "{}" }).optBoolean("permanent", false)
            } catch (_: JSONException) {
                false
            }
            else -> false
        }

    private fun isLogicalEncryptionOk(rep: RpcResponse): Boolean {
        if (!rep.ok) return false
        val trimmed = rep.json.trim()
        if (!trimmed.startsWith("{")) return true
        return try {
            val obj = JSONObject(trimmed)
            !obj.has("ok") || obj.optBoolean("ok", true)
        } catch (_: JSONException) {
            true
        }
    }

    override fun callRpc(method: String, paramsJson: String): RpcResponse {
        if (!isAuditedCryptoMethod(method)) {
            return callBlood(method, paramsJson)
        }
        if (isDiskSession && needsRustDiskRefresh(method)) {
            val refreshed = refreshVaultFromDisk(::callRust)
            if (refreshed != null && !refreshed.ok) {
                return refreshed
            }
        }
        val rep = callRust(method, paramsJson)
        if (isDiskSession && mutatesDiskForEncryption(method, paramsJson) && isLogicalEncryptionOk(rep)) {
            val bloodRefreshed = refreshVaultFromDisk(::callBlood)
            if (bloodRefreshed != null && !bloodRefreshed.ok) {
                // Disk mutation already succeeded in Rust; surface refresh failure explicitly
                // rather than silently leaving Blood with a stale plaintext index.
                return RpcResponse(
                    ok = false,
                    json = rep.json,
                    error = "Encryption succeeded on disk, but refreshing Blood vault index failed: ${bloodRefreshed.error}",
                )
            }
        }
        return rep
    }

    override fun hostCall(command: String, paramsJson: String): RpcResponse {
        check(!closed) { "JniBrulionEngine is closed" }
        val res = BrulionHybridJni.bloodHostCall(bloodHandle, command, paramsJson)
        return RpcResponse(ok = res.isOk, json = res.json, error = if (res.isOk) "" else res.json)
    }

    override fun hostEffect(effectKind: String, payloadJson: String): RpcResponse {
        check(!closed) { "JniBrulionEngine is closed" }
        val res = BrulionHybridJni.rustHostEffect(rustHandle, effectKind, payloadJson)
        return RpcResponse(ok = res.isOk, json = res.json, error = if (res.isOk) "" else res.json)
    }

    override fun uiAction(actionJson: String): RpcResponse {
        check(!closed) { "JniBrulionEngine is closed" }
        val res = BrulionHybridJni.bloodUiAction(bloodHandle, actionJson)
        return RpcResponse(ok = res.isOk, json = res.json, error = if (res.isOk) "" else res.json)
    }

    override fun uiState(): String {
        check(!closed) { "JniBrulionEngine is closed" }
        return BrulionHybridJni.bloodUiState(bloodHandle)
    }

    override fun i18nTranslate(locale: String, key: String, count: Long?): String {
        check(!closed) { "JniBrulionEngine is closed" }
        return BrulionHybridJni.bloodI18nTranslate(locale, key, count)
    }

    private fun isEncryptedPath(path: String): Boolean =
        path.trim().endsWith(".mdenc", ignoreCase = true)

    private fun parseRustPagesList(json: String): JSONArray? = try {
        val trimmed = json.trim()
        when {
            trimmed.startsWith("{") -> JSONObject(trimmed).optJSONArray("pages")
            trimmed.startsWith("[") -> JSONArray(trimmed)
            else -> null
        }
    } catch (_: JSONException) {
        null
    }

    override fun listPages(): List<PageMeta> {
        val merged = LinkedHashMap<String, PageMeta>()
        val bloodRep = callBlood("pages.listMeta", "{}")
        if (bloodRep.ok && bloodRep.json.isNotBlank()) {
            val arr = JSONArray(bloodRep.json)
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                val path = o.optString("path", "").trimStart('/')
                if (path.isEmpty()) continue
                val enc = o.optBoolean("encrypted", false) || isEncryptedPath(path)
                merged[path] = PageMeta(
                    path = path,
                    title = o.optString("title", ""),
                    folder = o.optString("folder", ""),
                    favorite = o.optBoolean("favorite", false),
                    tags = o.optJSONArray("tags").toStringList(),
                    wordCount = o.optInt("word_count", 0),
                    taskCount = o.optInt("task_count", 0),
                    linkCount = o.optInt("link_count", 0),
                    encrypted = enc,
                )
            }
        }

        val rustReady = if (isDiskSession) {
            val refreshed = refreshVaultFromDisk(::callRust)
            refreshed == null || refreshed.ok
        } else {
            true
        }
        val rustRep = if (rustReady) callRust("pages.listMeta", "{}") else null
        val rustPagesArr = if (rustRep != null && rustRep.ok && rustRep.json.isNotBlank()) {
            parseRustPagesList(rustRep.json)
        } else {
            null
        }
        if (rustPagesArr != null) {
            for (i in 0 until rustPagesArr.length()) {
                val o = rustPagesArr.getJSONObject(i)
                val id = o.optString("id", "").trimStart('/')
                val isEnc = o.optBoolean("encrypted", false) || isEncryptedPath(id)
                if (!isEnc || id.isEmpty()) continue
                merged[id] = PageMeta(
                    path = id,
                    title = o.optString("title", ""),
                    folder = o.optString("folderName", ""),
                    favorite = o.optBoolean("favorite", false),
                    tags = o.optJSONArray("tags").toStringList(),
                    wordCount = o.optInt("wordCount", 0),
                    taskCount = o.optInt("openTasks", 0),
                    linkCount = o.optInt("backlinkCount", 0) + o.optInt("outgoingLinkCount", 0),
                    encrypted = true,
                )
            }
        } else {
            // Fail closed (e.g. App Lock active or Rust refresh failed): never leak encrypted note
            // titles from Blood either, while preserving Blood's plaintext pages.
            merged.entries.removeAll { it.value.encrypted || isEncryptedPath(it.key) }
        }
        return merged.values.toList()
    }

    override fun listJournalDays(): List<JournalDayCard> {
        val rep = callBlood("journal.list", JSONObject().put("limit", 14).toString())
        if (!rep.ok || rep.json.isBlank()) return emptyList()
        val arr = JSONArray(rep.json)
        val out = ArrayList<JournalDayCard>(arr.length())
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            val date = o.optString("date", "")
            val path = o.optString("path", "")
            val detail = readPage(path)
            val blocks = mutableListOf<NoteBlock>()
            if (detail != null) {
                val lines = detail.content.lines()
                lines.forEachIndexed { idx, line ->
                    val trimmed = line.trim()
                    if (trimmed.isEmpty()) return@forEachIndexed
                    if (idx == 0 && trimmed.startsWith("# ")) return@forEachIndexed
                    blocks.add(BrulionBlockParser.parseBlock(idx, line, todayIso, isEditing = false))
                }
            }
            val (eyebrow, heading, badge) = BrulionBlockParser.formatDayEyebrowAndHeading(date, todayIso)
            out.add(
                JournalDayCard(
                    date = date,
                    path = path,
                    eyebrow = eyebrow,
                    heading = heading,
                    badge = badge,
                    isToday = date == todayIso,
                    wordCount = o.optInt("word_count", 0),
                    taskCount = o.optInt("task_count", 0),
                    blocks = blocks,
                ),
            )
        }
        return out
    }

    override fun readPage(path: String): PageDetail? {
        if (isEncryptedPath(path)) {
            if (isDiskSession) {
                val refreshed = refreshVaultFromDisk(::callRust)
                if (refreshed != null && !refreshed.ok) return null
            }
            val rep = callRust("page.read", JSONObject().put("pageId", path).toString())
            if (!rep.ok || rep.json.isBlank()) return null
            return parseRustPageDetail(JSONObject(rep.json))
        }
        val rep = callBlood("page.read", JSONObject().put("pageId", path).toString())
        if (!rep.ok || rep.json.isBlank()) return null
        return parsePageDetail(JSONObject(rep.json))
    }

    override fun writePage(path: String, content: String): PageDetail? {
        val payload = JSONObject().put("pageId", path).put("content", content).toString()
        if (isEncryptedPath(path)) {
            if (isDiskSession) {
                val refreshed = refreshVaultFromDisk(::callRust)
                if (refreshed != null && !refreshed.ok) return null
            }
            val rep = callRust("page.write", payload)
            if (!rep.ok || rep.json.isBlank()) return null
            return parseRustPageDetail(JSONObject(rep.json))
        }
        val rep = callBlood("page.write", payload)
        if (!rep.ok || rep.json.isBlank()) return null
        if (!isDiskSession) {
            // Mirror plaintext update to Rust session for consistent E2EE/lock state in memory mode
            callRust("page.write", payload)
        }
        return parsePageDetail(JSONObject(rep.json))
    }

    override fun createPage(path: String, content: String): PageDetail? {
        val payload = JSONObject().put("path", path).put("content", content).toString()
        val rep = callBlood("page.create", payload)
        if (!rep.ok || rep.json.isBlank()) return null
        if (!isDiskSession) {
            syncPageToRust(path, content)
        }
        return parsePageDetail(JSONObject(rep.json))
    }

    override fun captureJournal(text: String): Boolean {
        val trimmed = text.trim()
        if (trimmed.isEmpty()) return false
        val rep = callBlood("journal.capture", JSONObject().put("text", trimmed).toString())
        return rep.ok
    }

    override fun pageOutline(path: String): List<OutlineHeading> {
        if (isEncryptedPath(path)) {
            if (isDiskSession) {
                val refreshed = refreshVaultFromDisk(::callRust)
                if (refreshed != null && !refreshed.ok) return emptyList()
            }
            val rep = callRust("page.outline", JSONObject().put("pageId", path).toString())
            if (!rep.ok || rep.json.isBlank()) return emptyList()
            val arr = JSONObject(rep.json).optJSONArray("items") ?: return emptyList()
            val out = ArrayList<OutlineHeading>(arr.length())
            for (i in 0 until arr.length()) {
                val h = arr.getJSONObject(i)
                out.add(
                    OutlineHeading(
                        level = h.optInt("level", 1),
                        text = h.optString("text", ""),
                        line = i,
                    ),
                )
            }
            return out
        }
        val rep = callBlood("page.outline", JSONObject().put("pageId", path).toString())
        if (!rep.ok || rep.json.isBlank()) return emptyList()
        val arr = JSONObject(rep.json).optJSONArray("headings") ?: return emptyList()
        val out = ArrayList<OutlineHeading>(arr.length())
        for (i in 0 until arr.length()) {
            val h = arr.getJSONObject(i)
            out.add(
                OutlineHeading(
                    level = h.optInt("level", 1),
                    text = h.optString("text", ""),
                    line = h.optInt("line", h.optInt("line_idx", 0)),
                ),
            )
        }
        return out
    }

    override fun pageBacklinks(path: String): Pair<List<String>, List<String>> {
        if (isEncryptedPath(path)) {
            if (isDiskSession) {
                val refreshed = refreshVaultFromDisk(::callRust)
                if (refreshed != null && !refreshed.ok) return emptyList<String>() to emptyList()
            }
            val rep = callRust("page.backlinks", JSONObject().put("pageId", path).toString())
            if (!rep.ok || rep.json.isBlank()) return emptyList<String>() to emptyList()
            val obj = JSONObject(rep.json)
            return obj.optJSONArray("linked").toBacklinkPageIds() to obj.optJSONArray("outgoing").toBacklinkPageIds()
        }
        val rep = callBlood("page.backlinks", JSONObject().put("pageId", path).toString())
        if (!rep.ok || rep.json.isBlank()) return emptyList<String>() to emptyList()
        val obj = JSONObject(rep.json)
        return obj.optJSONArray("backlinks").toStringList() to obj.optJSONArray("forward_links").toStringList()
    }

    override fun listTasks(): List<TaskItem> {
        val rep = callBlood("tasks.list", JSONObject().put("includeDone", true).toString())
        if (!rep.ok || rep.json.isBlank()) return emptyList()
        val arr = JSONArray(rep.json)
        val out = ArrayList<TaskItem>(arr.length())
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            val path = o.optString("path", "")
            val statusStr = o.optString("status", "Todo")
            val done = statusStr.equals("Done", ignoreCase = true) ||
                statusStr.equals("Cancelled", ignoreCase = true) ||
                o.optBoolean("completed", false)
            val text = o.optString("text", "")
            val dueObj = o.optJSONObject("due")
            val dueStr = when {
                dueObj != null && dueObj.has("date") -> {
                    val d = dueObj.getJSONObject("date")
                    "%04d-%02d-%02d".format(d.optInt("year"), d.optInt("month"), d.optInt("day"))
                }
                o.optString("due", "").length >= 10 -> o.optString("due", "").take(10)
                else -> BrulionBlockParser.extractDueDate(text)
            }
            val overdue = !done && dueStr.isNotEmpty() && dueStr < todayIso
            val remTime = BrulionBlockParser.extractReminderTime(text)
            out.add(
                TaskItem(
                    path = path,
                    pageTitle = path.substringAfterLast('/').removeSuffix(".md"),
                    lineIdx = o.optInt("line_idx", 0),
                    text = BrulionBlockParser.cleanDisplayText(text),
                    done = done,
                    due = dueStr,
                    overdue = overdue,
                    hasReminder = remTime.isNotEmpty(),
                    reminderTime = remTime,
                ),
            )
        }
        return out
    }

    override fun listVaultReminders(): List<VaultReminderItem> {
        val allTasks = listTasks()
        val completedKeys = HashSet<String>()
        for (task in allTasks) {
            if (task.done) {
                completedKeys.add("${task.path}:${task.lineIdx}")
            }
        }

        val items = LinkedHashMap<String, VaultReminderItem>()
        val calRep = callBlood(
            "calendar.range",
            JSONObject().put("start", "1970-01-01").put("end", "2100-12-31").toString(),
        )
        if (calRep.ok && calRep.json.isNotBlank()) {
            val arr = JSONArray(calRep.json)
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                val kind = o.optString("kind", "")
                if (kind != "reminder" && kind != "alarm") continue
                val path = o.optString("path", "")
                val lineIdx = o.optInt("line_idx", 0)
                val key = "$path:$lineIdx"
                if (path.isBlank() || key in completedKeys) continue
                val rawTitle = o.optString("title", "")
                val trimmedTitle = rawTitle.trim()
                if (trimmedTitle.startsWith("- [x] ") ||
                    trimmedTitle.startsWith("- [X] ") ||
                    trimmedTitle.startsWith("- [-] ")
                ) {
                    continue
                }
                val date = o.optString("date", "")
                val timeStr = BrulionBlockParser.extractReminderTime(rawTitle)
                val hm = BrulionIsoDates.parseHourMinute(timeStr)
                val (hour, minute) = hm ?: (9 to 0)
                val dueEpochSec = BrulionIsoDates.toEpochSecondsUtc(date, hour, minute) ?: continue
                val pageTitle = path.substringAfterLast('/').removeSuffix(".md")
                val cleanTitle = BrulionBlockParser.cleanReminderTitle(rawTitle).ifBlank { pageTitle }
                val body = if (hm != null) "$pageTitle · $date $timeStr" else "$pageTitle · $date"
                items[key] = VaultReminderItem(
                    id = "vault:$key",
                    source = "vault",
                    title = cleanTitle,
                    body = body,
                    dueEpochSec = dueEpochSec,
                )
            }
        }

        for (task in allTasks) {
            if (task.done || (!task.hasReminder && task.due.isEmpty())) continue
            val key = "${task.path}:${task.lineIdx}"
            if (key in items) continue
            val date = when {
                BrulionIsoDates.parse(task.due) != null -> task.due
                task.path.startsWith("journals/") && BrulionIsoDates.parse(task.pageTitle) != null -> task.pageTitle
                else -> todayIso
            }
            val hm = BrulionIsoDates.parseHourMinute(task.reminderTime)
            val (hour, minute) = hm ?: (9 to 0)
            val dueEpochSec = BrulionIsoDates.toEpochSecondsUtc(date, hour, minute) ?: continue
            val body = if (hm != null) {
                "${task.pageTitle} · $date ${task.reminderTime}"
            } else {
                "${task.pageTitle} · $date"
            }
            items[key] = VaultReminderItem(
                id = "vault:$key",
                source = "vault",
                title = task.text.ifBlank { task.pageTitle },
                body = body,
                dueEpochSec = dueEpochSec,
            )
        }

        return items.values.sortedBy { it.dueEpochSec }
    }

    override fun toggleTask(path: String, lineIdx: Int): Boolean {
        val rep = callBlood(
            "tasks.toggle",
            JSONObject().put("pageId", path).put("lineIdx", lineIdx).toString(),
        )
        return rep.ok
    }

    override fun search(query: String): List<SearchHit> {
        val q = query.trim()
        if (q.isEmpty()) return emptyList()
        val rep = callBlood("search.query", JSONObject().put("query", q).toString())
        if (!rep.ok || rep.json.isBlank()) return emptyList()
        val arr = JSONArray(rep.json)
        val out = ArrayList<SearchHit>(arr.length())
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            out.add(
                SearchHit(
                    path = o.optString("path", ""),
                    title = o.optString("title", ""),
                    snippet = BrulionBlockParser.cleanDisplayText(o.optString("snippet", "")),
                    score = o.optInt("score", 0),
                ),
            )
        }
        return out
    }

    override fun verifyCryptoTcb(): CryptoTcbReport {
        val bloodEnc = BrulionHybridJni.bloodRpc(bloodHandle, "encryption.status", "{}")
        val bloodLock = BrulionHybridJni.bloodRpc(bloodHandle, "lock.status", "{}")
        val bloodFailClosed = bloodEnc.isDelegatedToRustFfi && bloodLock.isDelegatedToRustFfi

        val rustLock = BrulionHybridJni.rustRpc(rustHandle, "lock.status", "{}")
        val rustVer = BrulionHybridJni.rustVersion()
        val bloodVer = BrulionHybridJni.bloodVersion()
        val rustOk = rustLock.isOk

        return CryptoTcbReport(
            bloodFailClosedVerified = bloodFailClosed,
            rustFfiAvailable = rustOk,
            rustVersion = rustVer,
            bloodVersion = bloodVer,
            lockStatusSummary = if (rustOk) "App Lock and encryption ready" else "Could not reach encryption engine",
            detail = if (bloodFailClosed && rustOk) {
                "Brulion core v$bloodVer → audited encryption v$rustVer"
            } else {
                "Could not verify encryption boundary"
            },
        )
    }

    override fun persistenceRev(): Long = BrulionHybridJni.bloodPersistenceRev(bloodHandle)

    override fun close() {
        if (closed) return
        closed = true
        BrulionHybridJni.bloodClose(bloodHandle)
        BrulionHybridJni.rustClose(rustHandle)
    }

    private fun parsePageDetail(o: JSONObject): PageDetail = PageDetail(
        path = o.optString("path", ""),
        title = o.optString("title", ""),
        content = o.optString("content", ""),
        favorite = o.optBoolean("favorite", false),
        tags = o.optJSONArray("tags").toStringList(),
        linkCount = o.optInt("link_count", 0),
        taskCount = o.optInt("task_count", 0),
        encrypted = o.optBoolean("encrypted", false) || isEncryptedPath(o.optString("path", "")),
        unlocked = o.optBoolean("unlocked", false),
        encryptionHint = o.optString("encryption_hint", ""),
    )

    private fun parseRustPageDetail(o: JSONObject): PageDetail {
        val path = o.optString("id", o.optString("path", "")).trimStart('/')
        val blocks = o.optJSONArray("blocks")
        var taskCount = 0
        if (blocks != null) {
            for (i in 0 until blocks.length()) {
                val b = blocks.optJSONObject(i) ?: continue
                if (b.optBoolean("isTask", false)) taskCount++
            }
        }
        return PageDetail(
            path = path,
            title = o.optString("title", ""),
            content = o.optString("content", ""),
            favorite = o.optBoolean("favorite", false),
            tags = o.optJSONArray("tags").toStringList(),
            linkCount = o.optInt("link_count", 0),
            taskCount = taskCount,
            encrypted = o.optBoolean("encrypted", false) || isEncryptedPath(path),
            unlocked = o.optBoolean("unlocked", false),
            encryptionHint = o.optString("encryptionHint", ""),
        )
    }

    private fun JSONArray?.toBacklinkPageIds(): List<String> {
        if (this == null) return emptyList()
        val list = ArrayList<String>(length())
        for (i in 0 until length()) {
            val item = optJSONObject(i)
            val id = item?.optString("pageId", "").orEmpty().trimStart('/')
            if (id.isNotEmpty()) list.add(id)
        }
        return list
    }

    private fun JSONArray?.toStringList(): List<String> {
        if (this == null) return emptyList()
        val list = ArrayList<String>(length())
        for (i in 0 until length()) {
            list.add(optString(i, ""))
        }
        return list
    }
}
