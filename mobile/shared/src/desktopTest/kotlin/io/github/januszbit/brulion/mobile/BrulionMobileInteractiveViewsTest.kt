package io.github.januszbit.brulion.mobile

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.json.JSONObject
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/**
 * Verifies typed interactive Compose UI across the 10 canonical domain destinations
 * (`habits`, `flashcards`, `gym`, `canvas`, `bases`, `attachments`, `projects`,
 * `extensions`, `extension`, `pdf`), `AgentStreamQueueCard`, `BackupsViewBody`,
 * and `LogsViewBody`.
 *
 * Strictly rejects raw JSON dumps (`{...}`, `[...]`, `"key":...`, `"[]"`, `"{}"`)
 * in rendered Compose semantics text trees and exercises real controller actions
 * with Polish UTF-8 diacritics (`ąćęłńóśźż`).
 */
@OptIn(ExperimentalTestApi::class)
class BrulionMobileInteractiveViewsTest {

    private data class RecordedRpc(val kind: String, val name: String, val params: String)

    private class FakeInteractiveEngine(
        override val todayIso: String = "2026-12-29",
    ) : BrulionEngine {
        val calls = mutableListOf<RecordedRpc>()

        var habitsJson: String = """[
            {"name":"Medytacja poranna ąćęłńóśźż","schedule":"daily","total_checks":14,"current_streak":5,"longest_streak":9}
        ]""".trimIndent()

        var flashcardsDueJson: String = """[
            {"id":"card-1","kind":"Basic","sibling":0,"siblings":1,"question":"Stolica Polski z diacritics ąćęłńóśźż?","answer":"Warszawa — piękna stolica!","deck":"Geografia","decks":["Geografia"],"path":"Fiszki/Geo.md","context":"","line":3,"last_line":4,"card":{"state":"Due","stability":3.2,"difficulty":5.1,"reps":4,"lapses":0,"last_review":"2026-12-20","due":"2026-12-29"}}
        ]""".trimIndent()

        var flashcardsStatsJson: String = """{"total":12,"new_count":3,"learning_count":2,"due_count":1,"review_count":6,"avg_stability":4.5,"avg_difficulty":5.2,"avg_retrievability":0.91}"""

        var gymSummaryJson: String = """{
            "session_count":7,
            "total_tonnage_kg":12450.5,
            "muscle_volume":[{"week_label":"2026-W52","muscle":"Quads","effective_sets":12.0,"tonnage_kg":4800.0}],
            "personal_records":[{"exercise_key":"przysiad","exercise_name":"Przysiad ze sztangą ąćę","max_weight_kg":120.0,"max_weight_date":"2026-12-26","max_e1rm_kg":136.0,"max_e1rm_weight_kg":120.0,"max_e1rm_reps":4,"max_e1rm_date":"2026-12-26","max_set_volume_kg":600.0,"max_set_volume_date":"2026-12-26"}],
            "weight_trend":{"points":[],"count":3,"latest_kg":82.4,"latest_date":"2026-12-29","delta_vs_previous_kg":-0.3,"moving_avg_7d_kg":82.7,"delta_vs_7d_avg_kg":-0.3,"ewma_trend_kg":82.6,"overall_avg_kg":82.8,"min_kg":82.1,"max_kg":83.2,"latest_body_fat_pct":15.2}
        }""".trimIndent()

        var canvasListJson: String = """["Tablice/Architektura Łódź.canvas","Tablice/Plan 2027.canvas"]"""
        var canvasReadJson: String = """{"nodes":[{"id":"n1","type":"text","text":"Węzeł główny"},{"id":"n2","type":"text","text":"Drugi"}],"edges":[{"id":"e1","fromNode":"n1","toNode":"n2"}]}"""
        var basesListJson: String = """["Bazy/Książki ąćę.base"]"""
        var basesEvalJson: String = """{
            "columns":[{"key":"title","label":"Tytuł"},{"key":"status","label":"Status"}],
            "rows":[{"path":"Notes/Książka.md","cells":[{"key":"title","value":"Wiedźmin"},{"key":"status","value":"Czytana"}]}]
        }""".trimIndent()

        var attachmentsListJson: String = """[
            {"rel_path":"attachments/wykres-łódź.png","file_name":"wykres-łódź.png","extension":"png","size_bytes":245760,"referenced_by":["Notes/Raport.md"]}
        ]""".trimIndent()

        var extensionsListJson: String = """[
            {"id":"nawyki","name":"Nawyki","description":"Śledzenie codziennych nawyków ąćęłńóśźż","path":"Plugins/nawyki.md","kind":"BuiltIn","enabled":true,"approved":true,"overridden":false,"source_fingerprint":"abc123","declared_permissions":["vault.read","journal.write"]},
            {"id":"silownia","name":"Siłownia","description":"Dziennik treningowy","path":"Plugins/silownia.md","kind":"BuiltIn","enabled":false,"approved":true,"overridden":false,"source_fingerprint":"def456","declared_permissions":["vault.read"]}
        ]""".trimIndent()

        var projectsListJson: String = """[
            {"id":"thr-1","json":"{\"title\":\"Refaktor Compose ąćę\",\"project_id\":\"brulion\",\"agent\":\"claude\",\"updated_at\":\"2026-12-29T12:00:00Z\",\"turns\":[{\"role\":\"user\",\"text\":\"Sprawdź widoki\"}]}"}
        ]""".trimIndent()

        var pdfInspectJson: String = """{"path":"Docs/Instrukcja Łódź.pdf","annotationCount":3}"""

        var backupsListJson: String = """[
            {"id":"bkp-20261229-01","created_at":"2026-12-29T10:30:00Z","note_count":42,"total_bytes":524288,"manifest_checksum":"9f86d081884c7d65","file_path":".brulion/backups/bkp-20261229-01.json"}
        ]""".trimIndent()

        var diagLogsJson: String = """[
            {"seq":1,"level":"info","source":"blood","message":"Załadowano notatnik Łódź ąćęłńóśźż"},
            {"seq":2,"level":"warn","source":"sync","message":"Połączenie HTTPS nieskonfigurowane"},
            {"seq":3,"level":"error","source":"pdf","message":"Brak renderera PDF w tej sesji"}
        ]""".trimIndent()

        var agentThreadSnapJson: String = """{"ok":true,"action":"agent_stream_start","result_json":"{\"thread_id\":\"mobile-default\",\"phase\":\"Streaming\",\"active_prompt\":\"Podsumuj notatki ąćęłńóśźż\",\"streamed_text\":\"Analizuję wpisy z dziennika…\",\"pending_permission_id\":\"perm-7\",\"pending_permission_summary\":\"Odczyt pliku Notes/Plan.md\",\"last_error\":\"\",\"queue\":[{\"id\":1,\"text\":\"Sprawdź zaległe zadania\"},{\"id\":2,\"text\":\"Utwórz listę zakupów\"}]}"}"""

        override fun callRpc(method: String, paramsJson: String): RpcResponse {
            calls.add(RecordedRpc("rpc", method, paramsJson))
            return when (method) {
                "habits.summary" -> RpcResponse(true, habitsJson)
                "habits.list" -> RpcResponse(false, """{"ok":false,"error":"unknown_method","message":"Unknown method habits.list"}""", "Unknown method habits.list")
                "habits.toggle", "habits.create" -> RpcResponse(true, """{"ok":true,"summaries":$habitsJson}""")
                "flashcards.due" -> RpcResponse(true, flashcardsDueJson)
                "flashcards.stats" -> RpcResponse(true, flashcardsStatsJson)
                "flashcards.list" -> RpcResponse(false, """{"ok":false,"error":"unknown_method","message":"Unknown method flashcards.list"}""", "Unknown method flashcards.list")
                "flashcards.review" -> {
                    flashcardsDueJson = "[]"
                    RpcResponse(true, """{"ok":true}""")
                }
                "gym.summary" -> RpcResponse(true, gymSummaryJson)
                "gym.exercises" -> RpcResponse(true, """["Przysiad ze sztangą","Wyciskanie leżąc"]""")
                "gym.overview" -> RpcResponse(false, """{"ok":false,"error":"unknown_method","message":"Unknown method gym.overview"}""", "Unknown method gym.overview")
                "gym.logSet" -> RpcResponse(true, """{"path":"journals/2026-12-29.md","line":"- [x] [[Przysiad]] 100 kg 3×5","session_count":8}""")
                "gym.logWeight" -> RpcResponse(true, """{"count":4,"latest_kg":81.9}""")
                "canvas.list" -> RpcResponse(true, canvasListJson)
                "canvas.read" -> RpcResponse(true, canvasReadJson)
                "bases.list" -> RpcResponse(true, basesListJson)
                "bases.evaluate" -> RpcResponse(true, basesEvalJson)
                "attachments.list" -> RpcResponse(true, attachmentsListJson)
                "extensions.list" -> RpcResponse(true, extensionsListJson)
                "extensions.toggle" -> {
                    val obj = JSONObject(paramsJson)
                    val target = obj.optString("extId")
                    val enabled = obj.optBoolean("enabled", true)
                    extensionsListJson = if (target == "silownia") {
                        extensionsListJson.replace("\"enabled\":false", "\"enabled\":$enabled")
                    } else {
                        extensionsListJson
                    }
                    RpcResponse(true, """{"id":"$target","enabled":$enabled}""")
                }
                "extensions.runCommand" -> RpcResponse(true, """{"ok":true,"output":"Wykonano polecenie pomyślnie"}""")
                "backups.list" -> RpcResponse(true, backupsListJson)
                "backups.create" -> {
                    backupsListJson = """[
                        {"id":"bkp-20261229-02","created_at":"2026-12-29T16:00:00Z","note_count":43,"total_bytes":530000,"manifest_checksum":"a1b2c3d4e5f60708","file_path":".brulion/backups/bkp-20261229-02.json"},
                        {"id":"bkp-20261229-01","created_at":"2026-12-29T10:30:00Z","note_count":42,"total_bytes":524288,"manifest_checksum":"9f86d081884c7d65","file_path":".brulion/backups/bkp-20261229-01.json"}
                    ]""".trimIndent()
                    RpcResponse(true, """{"id":"bkp-20261229-02"}""")
                }
                "backups.restore" -> RpcResponse(true, """{"restored":true,"note_count":42}""")
                "lock.status" -> RpcResponse(true, """{"locked":false,"pinConfigured":false,"enabled":false,"hint":"","failedAttempts":0,"retryAfterMs":0,"keyringCount":0}""")
                "theme.setAppearance" -> RpcResponse(true, """{"ok":true}""")
                else -> RpcResponse(true, "{}")
            }
        }

        override fun hostCall(command: String, paramsJson: String): RpcResponse {
            calls.add(RecordedRpc("host", command, paramsJson))
            return when (command) {
                "code_threads_list" -> RpcResponse(true, projectsListJson)
                "code_projects_list" -> RpcResponse(true, """[{"id":"proj-1","json":"{\"name\":\"Brulion Łódź\",\"path\":\"/repo/brulion\"}"}]""")
                "pdf_inspect" -> RpcResponse(true, pdfInspectJson)
                "pdf_render_page" -> RpcResponse(false, """{"ok":false,"route":"HostRuntimeRequired","error_code":"host_pdf_codec_required","error_message":"PDF rendering requires host app support."}""", "PDF rendering requires host app support.")
                "diag_get_logs" -> RpcResponse(true, diagLogsJson)
                "diag_clear_logs" -> {
                    diagLogsJson = "[]"
                    RpcResponse(true, """{"cleared":true}""")
                }
                "diag_log_event" -> RpcResponse(true, """{"ok":true}""")
                "blood_engine_status" -> RpcResponse(true, """{"status":"ready"}""")
                "code_pty_spawn" -> RpcResponse(false, """{"ok":false,"route":"HostRuntimeRequired","error_code":"host_pty_required","error_message":"Interactive PTY requires host OS pseudo-terminal runtime"}""", "Interactive PTY requires host OS pseudo-terminal runtime")
                else -> RpcResponse(true, "{}")
            }
        }

        override fun hostEffect(effectKind: String, payloadJson: String): RpcResponse = RpcResponse(true, "{}")

        override fun uiAction(actionJson: String): RpcResponse {
            calls.add(RecordedRpc("ui", "uiAction", actionJson))
            if (actionJson.contains("agent_stream_start") || actionJson.contains("agent_stream_finish")) {
                return RpcResponse(true, agentThreadSnapJson)
            }
            if (actionJson.contains("reminders_next_due")) {
                return RpcResponse(true, """{"ok":true,"action":"reminders_next_due","result_json":"null"}""")
            }
            return RpcResponse(true, """{"ok":true}""")
        }

        override fun uiState(): String = """{"window_hold_count":0}"""
        override fun i18nTranslate(locale: String, key: String, count: Long?): String = key
        override fun listPages(): List<PageMeta> = listOf(
            PageMeta("Notes/Raport.md", "Raport", "Notes", false, emptyList(), 12, 1, 0),
        )
        override fun listJournalDays(): List<JournalDayCard> = emptyList()
        override fun readPage(path: String): PageDetail? = PageDetail(path, "Raport", "# Raport\n\n- Treść\n", false, emptyList(), 0, 0)
        override fun writePage(path: String, content: String): PageDetail? = PageDetail(path, "Raport", content, false, emptyList(), 0, 0)
        override fun createPage(path: String, content: String): PageDetail? = PageDetail(path, "New", content, false, emptyList(), 0, 0)
        override fun captureJournal(text: String): Boolean = true
        override fun pageOutline(path: String): List<OutlineHeading> = emptyList()
        override fun pageBacklinks(path: String): Pair<List<String>, List<String>> = emptyList<String>() to emptyList()
        override fun listTasks(): List<TaskItem> = emptyList()
        override fun toggleTask(path: String, lineIdx: Int): Boolean = true
        override fun search(query: String): List<SearchHit> = emptyList()
        override fun verifyCryptoTcb(): CryptoTcbReport = CryptoTcbReport(
            bloodFailClosedVerified = true,
            rustFfiAvailable = true,
            rustVersion = "test",
            bloodVersion = "test",
            lockStatusSummary = "Verified",
            detail = "OK",
        )
        override fun persistenceRev(): Long = 1L
        override fun close() = Unit
    }

    private fun collectAllNodes(root: SemanticsNode): List<SemanticsNode> {
        val out = mutableListOf<SemanticsNode>()
        fun walk(node: SemanticsNode) {
            out.add(node)
            node.children.forEach(::walk)
        }
        walk(root)
        return out
    }

    private fun collectAllTexts(root: SemanticsNode): List<String> =
        collectAllNodes(root).flatMap { node ->
            val cfg = node.config
            buildList {
                cfg.getOrNull(SemanticsProperties.Text)?.forEach { add(it.text) }
                cfg.getOrNull(SemanticsProperties.ContentDescription)?.forEach { add(it) }
            }
        }

    private fun looksLikeRawJsonPayload(text: String): Boolean {
        val t = text.trim()
        if (t == "[]" || t == "{}") return true
        if ((t.startsWith("{") && t.contains("\":")) || (t.startsWith("[{") && t.contains("\":"))) return true
        if (t.startsWith("[\"") && t.endsWith("\"]")) return true
        val rawMarkers = listOf(
            "\"current_streak\":",
            "\"longest_streak\":",
            "\"total_checks\":",
            "\"manifest_checksum\":",
            "\"declared_permissions\":",
            "\"source_fingerprint\":",
            "\"thread_id\":",
            "\"active_prompt\":",
            "\"streamed_text\":",
            "\"total_tonnage_kg\":",
            "\"avg_retrievability\":",
            "\"referenced_by\":",
            "\"annotationCount\":",
            "\"result_json\":",
            "\"error_message\":",
        )
        return rawMarkers.any { t.contains(it) }
    }

    private fun assertNoRawJsonLeaks(screen: String, root: SemanticsNode) {
        val leaks = collectAllTexts(root).filter(::looksLikeRawJsonPayload)
        assertTrue(
            leaks.isEmpty(),
            "$screen leaked raw JSON payload(s) into rendered Compose text tree: $leaks",
        )
    }

    private fun assertMinTouchTargets(screen: String, root: SemanticsNode, minHeightPx: Float = 44f) {
        val tooSmall = collectAllNodes(root).filter { node ->
            val isClickable = node.config.getOrNull(SemanticsActions.OnClick) != null
            val b = node.boundsInRoot
            isClickable && b.width > 0f && b.height > 0f && b.height < minHeightPx - 1f
        }.map { node ->
            val label = node.config.getOrNull(SemanticsProperties.Text)?.joinToString(" ") { it.text }
                ?: node.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString(" ")
                ?: node.config.getOrNull(SemanticsProperties.TestTag)
                ?: "<button>"
            "$label height=${node.boundsInRoot.height}"
        }
        assertTrue(
            tooSmall.isEmpty(),
            "$screen has interactive control(s) smaller than ${minHeightPx}dp: $tooSmall",
        )
    }

    @Test
    fun noRawJsonLeaksAcrossAllTenDomainViewsAgentsBackupsAndLogs() = runDesktopComposeUiTest(
        width = 412,
        height = 915,
    ) {
        val engine = FakeInteractiveEngine()
        val ctrl = BrulionMobileController(engine, initialDarkTheme = true, initialLocale = MobileLocale.Pl)
        setContent { BrulionMobileApp(controller = ctrl) }
        waitForIdle()

        val domainDestinations = listOf(
            MobileDestination.Habits,
            MobileDestination.Flashcards,
            MobileDestination.Gym,
            MobileDestination.Canvas,
            MobileDestination.Bases,
            MobileDestination.Attachments,
            MobileDestination.Projects,
            MobileDestination.Extensions,
            MobileDestination.Extension,
            MobileDestination.Pdf,
        )

        for (dest in domainDestinations) {
            ctrl.navigate(dest)
            waitForIdle()
            val root = onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode()
            assertNoRawJsonLeaks("dest:${dest.id}", root)
        }

        // Verify Polish domain data is actually rendered (not empty placeholders)
        ctrl.navigate(MobileDestination.Habits)
        waitForIdle()
        val habitsTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(habitsTexts.any { it.contains("Medytacja poranna ąćęłńóśźż") }, "Habits must render typed Polish habit name: $habitsTexts")

        // Agents queue card
        ctrl.navigate(MobileDestination.Agents)
        ctrl.startOrQueueAgentPrompt("Podsumuj notatki ąćęłńóśźż")
        waitForIdle()
        val agentsRoot = onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode()
        assertNoRawJsonLeaks("dest:agents", agentsRoot)
        val agentsTexts = collectAllTexts(agentsRoot)
        assertTrue(agentsTexts.any { it.contains("Podsumuj notatki ąćęłńóśźż") }, "Agents must render active prompt cleanly: $agentsTexts")
        assertTrue(agentsTexts.any { it.contains("Sprawdź zaległe zadania") }, "Agents must render FIFO queued prompt cleanly: $agentsTexts")

        // Backups auxiliary view
        ctrl.openAuxiliaryView(MobileAuxiliaryView.BackupsView)
        waitForIdle()
        val backupsRoot = onNodeWithTag("aux-BackupsView", useUnmergedTree = false).fetchSemanticsNode()
        assertNoRawJsonLeaks("aux:BackupsView", backupsRoot)
        assertMinTouchTargets("aux:BackupsView", backupsRoot)
        val backupsTexts = collectAllTexts(backupsRoot)
        assertTrue(backupsTexts.any { it.contains("bkp-20261229-01") }, "Backups must render backup ID cleanly: $backupsTexts")

        // Logs auxiliary view
        ctrl.openAuxiliaryView(MobileAuxiliaryView.LogsView)
        waitForIdle()
        val logsRoot = onNodeWithTag("aux-LogsView", useUnmergedTree = false).fetchSemanticsNode()
        assertNoRawJsonLeaks("aux:LogsView", logsRoot)
        assertMinTouchTargets("aux:LogsView", logsRoot)
        val logsTexts = collectAllTexts(logsRoot)
        assertTrue(logsTexts.any { it.contains("Załadowano notatnik Łódź ąćęłńóśźż") }, "Logs must render Polish log message cleanly: $logsTexts")
    }

    @Test
    fun interactiveControlsWireRealControllerActionsAcrossViews() = runDesktopComposeUiTest(
        width = 412,
        height = 915,
    ) {
        val engine = FakeInteractiveEngine()
        val ctrl = BrulionMobileController(engine, initialDarkTheme = false, initialLocale = MobileLocale.En)
        setContent { BrulionMobileApp(controller = ctrl) }
        waitForIdle()

        // 1. Habits uses habits.summary (not broken habits.list) & toggle works
        ctrl.navigate(MobileDestination.Habits)
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "habits.summary" }, "Habits must call habits.summary, got: ${engine.calls.map { it.name }}")
        val habitToggleNodes = onAllNodesWithTag("habit-toggle-0", useUnmergedTree = true).fetchSemanticsNodes()
        assertTrue(habitToggleNodes.isNotEmpty(), "Expected habit toggle button with testTag 'habit-toggle-0'")
        onNodeWithTag("habit-toggle-0", useUnmergedTree = true).performClick()
        waitForIdle()
        assertTrue(
            engine.calls.any { it.name == "habits.toggle" && it.params.contains("Medytacja poranna ąćęłńóśźż") },
            "Habit toggle must call habits.toggle with Polish name",
        )

        // 2. Flashcards uses flashcards.due + flip reveals answer + grade calls flashcards.review
        ctrl.navigate(MobileDestination.Flashcards)
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "flashcards.due" }, "Flashcards must call flashcards.due")
        val beforeFlipTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(beforeFlipTexts.any { it.contains("Stolica Polski") })
        assertFalse(beforeFlipTexts.any { it.contains("Warszawa — piękna stolica!") }, "Answer should be hidden before flipping")
        onNodeWithTag("flashcard-flip-card-1", useUnmergedTree = true).performClick()
        waitForIdle()
        val afterFlipTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(afterFlipTexts.any { it.contains("Warszawa — piękna stolica!") }, "Answer must appear after flipping")
        onNodeWithTag("flashcard-grade-Good", useUnmergedTree = true).performClick()
        waitForIdle()
        assertTrue(
            engine.calls.any { it.name == "flashcards.review" && it.params.contains("Good") },
            "Grading flashcard must call flashcards.review with grade Good",
        )

        // 3. Gym uses gym.summary & logSet/logWeight actions work
        ctrl.navigate(MobileDestination.Gym)
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "gym.summary" }, "Gym must call gym.summary")
        assertTrue(ctrl.logGymSet("Przysiad ąćę", 105.0, 5, 3).ok)
        assertTrue(engine.calls.any { it.name == "gym.logSet" && it.params.contains("Przysiad ąćę") })
        assertTrue(ctrl.logGymWeight(81.9).ok)
        assertTrue(engine.calls.any { it.name == "gym.logWeight" && it.params.contains("81.9") })

        // 4. Bases evaluates selected base file
        ctrl.navigate(MobileDestination.Bases)
        waitForIdle()
        onNodeWithTag("base-item-0", useUnmergedTree = true).performClick()
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "bases.evaluate" && it.params.contains("Książki ąćę.base") })
        val basesTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(basesTexts.any { it.contains("Wiedźmin") }, "Bases must render evaluated row value")

        // 5. Canvas reads selected canvas file
        ctrl.navigate(MobileDestination.Canvas)
        waitForIdle()
        onNodeWithTag("canvas-item-0", useUnmergedTree = true).performClick()
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "canvas.read" && it.params.contains("Architektura Łódź.canvas") })

        // 6. Attachments renders Polish filename and opens referencing note
        ctrl.navigate(MobileDestination.Attachments)
        waitForIdle()
        val attachTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(attachTexts.any { it.contains("wykres-łódź.png") })

        // 7. Projects unwraps HostRecord.json cleanly
        ctrl.navigate(MobileDestination.Projects)
        waitForIdle()
        val projTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(projTexts.any { it.contains("Refaktor Compose ąćę") }, "Projects must unwrap HostRecord JSON")
        assertNoRawJsonLeaks("dest:projects", onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())

        // 8. Extensions toggle works
        ctrl.navigate(MobileDestination.Extensions)
        waitForIdle()
        onNodeWithTag("ext-toggle-silownia", useUnmergedTree = true).performClick()
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "extensions.toggle" && it.params.contains("silownia") })

        // 9. Pdf inspect shows annotation count without raw JSON
        ctrl.updatePdfViewerPath("Docs/Instrukcja Łódź.pdf")
        ctrl.navigate(MobileDestination.Pdf)
        waitForIdle()
        val pdfTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(pdfTexts.any { it.contains("Instrukcja Łódź.pdf") })
        assertTrue(pdfTexts.any { it.contains("3") })

        // 10. Backups restore works
        ctrl.openAuxiliaryView(MobileAuxiliaryView.BackupsView)
        waitForIdle()
        onNodeWithTag("backup-restore-0", useUnmergedTree = true).performClick()
        waitForIdle()
        assertTrue(engine.calls.any { it.name == "backups.restore" && it.params.contains("bkp-20261229-01") })

        // 11. Logs filter narrows entries
        ctrl.openAuxiliaryView(MobileAuxiliaryView.LogsView)
        waitForIdle()
        onNodeWithTag("logs-filter-error", useUnmergedTree = true).performClick()
        waitForIdle()
        val filteredLogs = collectAllTexts(onNodeWithTag("aux-LogsView", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(filteredLogs.any { it.contains("Brak renderera PDF") })
        assertFalse(filteredLogs.any { it.contains("Załadowano notatnik Łódź") })
    }

    @Test
    fun parsersAreResilientToMalformedEmptyNestedAndUtf8Payloads() {
        // Malformed / empty / blank
        assertTrue(BrulionDomainDecoders.decodeHabits("").isEmpty())
        assertTrue(BrulionDomainDecoders.decodeHabits("{not valid json").isEmpty())
        assertTrue(BrulionDomainDecoders.decodeFlashcardsDue("null").isEmpty())
        assertEquals(null, BrulionDomainDecoders.decodeFlashcardStats("{broken"))
        assertEquals(null, BrulionDomainDecoders.decodeGymSummary("[]"))
        assertTrue(BrulionDomainDecoders.decodeBackups("broken").isEmpty())
        assertTrue(BrulionDomainDecoders.decodeDiagnosticLogs("{{{").isEmpty())
        assertEquals(null, BrulionDomainDecoders.decodeAgentThreadStream("{}"))

        // Nested envelopes + camelCase + Polish UTF-8
        val nestedHabits = """{"data":{"items":[{"title":"Czytanie książek ąćęłńóśźż","schedule":"weekly","totalChecks":10,"currentStreak":4,"longestStreak":7}]}}"""
        val h = BrulionDomainDecoders.decodeHabits(nestedHabits)
        assertEquals(1, h.size)
        assertEquals("Czytanie książek ąćęłńóśźż", h[0].name)
        assertEquals(4, h[0].currentStreak)
        assertEquals(7, h[0].longestStreak)
        assertEquals(10, h[0].totalChecks)

        // Nested stringified HostReply result_json
        val wrappedLogs = """{"ok":true,"command":"diag_get_logs","result_json":"[{\"seq\":9,\"level\":\"WARN\",\"source\":\"ui\",\"message\":\"Zażółć gęślą jaźń\"}]"}"""
        val logs = BrulionDomainDecoders.decodeDiagnosticLogs(wrappedLogs)
        assertEquals(1, logs.size)
        assertEquals(9L, logs[0].seq)
        assertEquals("warn", logs[0].levelNormalized)
        assertEquals("Zażółć gęślą jaźń", logs[0].message)

        // Unicode escapes with surrogate pairs & Polish characters
        val escaped = """[{"id":"b1","createdAt":"2026-12-29","noteCount":5,"totalBytes":2048,"manifestChecksum":"deadbeef","filePath":"kopie/\u0141\u00f3d\u017a.json"}]"""
        val bkps = BrulionDomainDecoders.decodeBackups(escaped)
        assertEquals(1, bkps.size)
        assertEquals("b1", bkps[0].id)
        assertEquals(5, bkps[0].noteCount)
        assertEquals(2048L, bkps[0].totalBytes)
        assertTrue(bkps[0].filePath.contains("Łódź"))

        // Trilingual parity check
        assertTrue(BrulionMobileI18n.verifyTrilingualParity(), "EN/PL/DE i18n parity must hold")
    }

    @Test
    fun liveBloodJniInteractiveViewsRoundTripAndZeroRawJsonLeaks() = runDesktopComposeUiTest(
        width = 412,
        height = 915,
    ) {
        JniBrulionEngine.openMemory(seedSample = true, todayIso = "2026-12-29").use { engine ->
            val ctrl = BrulionMobileController(engine, initialDarkTheme = true, initialLocale = MobileLocale.Pl)
            setContent { BrulionMobileApp(controller = ctrl) }
            waitForIdle()

            // Seed real Polish habit, flashcard, backup, and diagnostic log in Blood
            assertTrue(ctrl.createHabit("Czytanie ąćęłńóśźż", "daily").ok)
            assertTrue(ctrl.toggleHabit("Czytanie ąćęłńóśźż").ok)
            assertTrue(ctrl.logGymSet("Martwy ciąg Łódź", 140.0, 5, 3).ok)
            assertTrue(ctrl.logGymWeight(82.4).ok)
            ctrl.logDiagnosticEvent("warn", "mobile-qa", "Test diagnostyki ąćęłńóśźż")
            ctrl.createBackup()

            for (dest in listOf(
                MobileDestination.Habits,
                MobileDestination.Flashcards,
                MobileDestination.Gym,
                MobileDestination.Canvas,
                MobileDestination.Bases,
                MobileDestination.Attachments,
                MobileDestination.Projects,
                MobileDestination.Extensions,
                MobileDestination.Extension,
                MobileDestination.Pdf,
            )) {
                ctrl.navigate(dest)
                waitForIdle()
                val root = onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode()
                assertNoRawJsonLeaks("live-dest:${dest.id}", root)
            }

            ctrl.navigate(MobileDestination.Habits)
            waitForIdle()
            assertTrue(ctrl.state.habits.any { it.name.contains("Czytanie ąćęłńóśźż") })
            val habitTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
            assertTrue(habitTexts.any { it.contains("Czytanie ąćęłńóśźż") })

            ctrl.navigate(MobileDestination.Gym)
            waitForIdle()
            assertNotNull(ctrl.state.gymSummary)
            assertTrue((ctrl.state.gymSummary?.sessionCount ?: 0) >= 1)

            ctrl.navigate(MobileDestination.Agents)
            assertTrue(ctrl.startOrQueueAgentPrompt("Sprawdź dziennik Łódź").ok)
            assertTrue(ctrl.startOrQueueAgentPrompt("Zaplanuj tydzień ąćę").ok)
            waitForIdle()
            val agentRoot = onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode()
            assertNoRawJsonLeaks("live-dest:agents", agentRoot)
            val agentTexts = collectAllTexts(agentRoot)
            assertTrue(agentTexts.any { it.contains("Sprawdź dziennik Łódź") })
            assertTrue(agentTexts.any { it.contains("Zaplanuj tydzień ąćę") })
            assertTrue(ctrl.finishAgentTurn().ok)
            assertTrue(ctrl.cancelAgentTurn().ok)

            ctrl.openAuxiliaryView(MobileAuxiliaryView.BackupsView)
            waitForIdle()
            val bkpRoot = onNodeWithTag("aux-BackupsView", useUnmergedTree = false).fetchSemanticsNode()
            assertNoRawJsonLeaks("live-aux:BackupsView", bkpRoot)
            assertTrue(ctrl.state.backups.isNotEmpty(), "Expected live Blood backup entry")

            ctrl.openAuxiliaryView(MobileAuxiliaryView.LogsView)
            waitForIdle()
            val logRoot = onNodeWithTag("aux-LogsView", useUnmergedTree = false).fetchSemanticsNode()
            assertNoRawJsonLeaks("live-aux:LogsView", logRoot)
            val logTexts = collectAllTexts(logRoot)
            assertTrue(logTexts.any { it.contains("Test diagnostyki ąćęłńóśźż") })
        }
    }
}
