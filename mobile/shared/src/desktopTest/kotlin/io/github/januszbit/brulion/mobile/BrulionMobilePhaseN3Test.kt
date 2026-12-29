package io.github.januszbit.brulion.mobile

import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.jetbrains.skia.EncodedImageFormat
import org.json.JSONObject
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class BrulionMobilePhaseN3Test {

    @Test
    fun canonicalRegistriesMatchAll21Destinations20SettingsAnd6AuxiliaryViews() {
        val expectedDestinations = setOf(
            "journal", "calendar", "tasks", "flashcards", "habits", "gym",
            "canvas", "bases", "allPages", "tags", "graph", "search",
            "attachments", "agents", "projects", "extensions", "extension",
            "settings", "page", "pdf", "webViewer",
        )
        assertEquals(expectedDestinations, MobileDestination.entries.map { it.id }.toSet())
        assertEquals(21, MobileDestination.entries.size)

        val expectedSettings = setOf(
            "appearance", "editor", "layout", "shortcuts", "language",
            "vault", "sync", "ai", "media", "security",
            "reminders", "backups", "system", "about", "integrations",
            "automation", "io", "publish", "extensions", "android",
        )
        assertEquals(expectedSettings, MobileSettingsSection.entries.map { it.id }.toSet())
        assertEquals(20, MobileSettingsSection.entries.size)
        assertTrue(MobileSettingsSection.Android.androidOnly)

        val expectedAux = setOf(
            "StartView", "IntroView", "DrawingBoard", "ScanView", "BackupsView", "LogsView",
        )
        assertEquals(expectedAux, MobileAuxiliaryView.entries.map { it.id }.toSet())
        assertEquals(6, MobileAuxiliaryView.entries.size)

        assertTrue(BrulionMobileI18n.verifyTrilingualParity(), "EN/PL/DE parity failed after adding Phase N3 keys")
    }

    @Test
    fun hostCallUiOrchestrationI18nPluralsAndPolishUtf8RoundTripOverLiveJni() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            // 1. Native hostCall + fail-closed host_tls_required & host_runtime_required
            val statusRep = engine.hostCall("blood_engine_status", "{}")
            assertTrue(statusRep.ok && statusRep.json.contains("delegate_rust_ffi"), "Unexpected status: $statusRep")

            val tlsRep = engine.hostCall("github_sync_now", "{}")
            assertFalse(tlsRep.ok)
            assertTrue(tlsRep.json.contains("host_tls_required"), "github_sync_now must fail closed: $tlsRep")

            val scanRep = engine.hostCall("docscan_detect_corners", "{}")
            assertFalse(scanRep.ok)
            assertTrue(
                scanRep.json.contains("\"route\":\"HostRuntimeRequired\"") &&
                    scanRep.json.contains("host_image_codec_required"),
                "docscan_detect_corners must fail closed with HostRuntimeRequired/host_image_codec_required: $scanRep",
            )

            val ptyRep = engine.hostCall("code_pty_spawn", "{}")
            assertFalse(ptyRep.ok)
            assertTrue(
                ptyRep.json.contains("\"route\":\"HostRuntimeRequired\"") ||
                    ptyRep.json.contains("host_runtime_required") ||
                    ptyRep.json.contains("host_pty_required"),
                "code_pty_spawn must fail closed with HostRuntimeRequired: $ptyRep",
            )

            // 2. Polish UTF-8 round-trip across page CRUD, search, and diagnostics logs
            val polishSample = "Zażółć gęślą jaźń ąćęłńóśźż"
            val polishPath = "Projekty/Żółw Łódź.md"
            val created = engine.createPage(polishPath, "# Żółw Łódź\n\n- $polishSample\n")
            assertNotNull(created)
            val reread = engine.readPage(polishPath)
            assertNotNull(reread)
            assertTrue(reread.content.contains(polishSample), "Polish UTF-8 lost on readPage: ${reread.content}")
            val hits = engine.search("gęślą")
            assertTrue(hits.any { it.path == polishPath }, "Polish UTF-8 search failed: $hits")

            val logRep = engine.hostCall(
                "diag_log_event",
                JSONObject()
                    .put("level", "info")
                    .put("source", "mobile-n3")
                    .put("message", polishSample)
                    .toString(),
            )
            assertTrue(logRep.ok, "diag_log_event failed: $logRep")
            val logs = engine.hostCall("diag_get_logs", "{}")
            assertTrue(logs.ok && logs.json.contains(polishSample), "Polish UTF-8 lost in diag_get_logs: $logs")

            // 3. Multi-window hold isolation with Polish UTF-8 dirty path
            val holdMain = engine.uiAction(
                JSONObject()
                    .put("action", "window_hold")
                    .put("window_id", "main")
                    .put("reason", "source")
                    .put("dirty_path", "Łódź.md")
                    .toString(),
            )
            assertTrue(holdMain.ok && holdMain.json.contains("Łódź.md"), "window_hold main failed: $holdMain")

            val holdPop = engine.uiAction(
                JSONObject()
                    .put("action", "window_hold")
                    .put("window_id", "popout")
                    .put("reason", "source")
                    .put("dirty_path", "Żółw.md")
                    .toString(),
            )
            assertTrue(holdPop.ok && holdPop.json.contains("Żółw.md"), "window_hold popout failed: $holdPop")

            val stateTwo = engine.uiState()
            assertTrue(stateTwo.contains("\"window_hold_count\":2"), "Expected 2 holds: $stateTwo")

            val closePop = engine.uiAction(
                JSONObject()
                    .put("action", "window_request_close")
                    .put("window_id", "popout")
                    .put("force_discard", true)
                    .toString(),
            )
            assertTrue(closePop.ok, "window_request_close popout failed: $closePop")
            val stateOne = engine.uiState()
            assertTrue(stateOne.contains("\"window_hold_count\":1"), "Main hold must survive popout force-discard: $stateOne")

            // 4. Agent FIFO queue promotion (zero dropped messages)
            val a1 = engine.uiAction(
                JSONObject().put("action", "agent_stream_start").put("thread_id", "t1").put("prompt", "Pierwszy").toString(),
            )
            assertTrue(a1.ok && a1.json.contains("Pierwszy"))
            val a2 = engine.uiAction(
                JSONObject().put("action", "agent_stream_start").put("thread_id", "t1").put("prompt", "Drugi ąćę").toString(),
            )
            assertTrue(a2.ok && a2.json.contains("Drugi ąćę"))
            val a3 = engine.uiAction(
                JSONObject().put("action", "agent_stream_queue").put("thread_id", "t1").put("prompt", "Trzeci łńó").toString(),
            )
            assertTrue(a3.ok && a3.json.contains("Trzeci łńó"))
            val finish1 = engine.uiAction(
                JSONObject().put("action", "agent_stream_finish").put("thread_id", "t1").put("error", "").toString(),
            )
            assertTrue(finish1.ok && finish1.json.contains("Drugi ąćę"), "Expected FIFO promotion to 'Drugi ąćę': $finish1")
            val finish2 = engine.uiAction(
                JSONObject().put("action", "agent_stream_finish").put("thread_id", "t1").put("error", "").toString(),
            )
            assertTrue(finish2.ok && finish2.json.contains("Trzeci łńó"), "Expected FIFO promotion to 'Trzeci łńó': $finish2")

            // 5. Blood C11 ABI i18n_translate with Polish CLDR plurals
            assertEquals("1 zadanie", engine.i18nTranslate("pl", "count.tasks", 1L))
            assertEquals("2 zadania", engine.i18nTranslate("pl", "count.tasks", 2L))
            assertEquals("5 zadań", engine.i18nTranslate("pl", "count.tasks", 5L))
            assertEquals("12 zadań", engine.i18nTranslate("pl", "count.tasks", 12L))
            assertEquals("23 zadania", engine.i18nTranslate("pl", "count.tasks", 23L))
            assertEquals("1 task", engine.i18nTranslate("en", "count.tasks", 1L))
            assertEquals("23 tasks", engine.i18nTranslate("en", "count.tasks", 23L))
            assertEquals("1 Aufgabe", engine.i18nTranslate("de", "count.tasks", 1L))
            assertEquals("23 Aufgaben", engine.i18nTranslate("de", "count.tasks", 23L))
        }
    }

    @Test
    fun controllerHandlesAllAuxiliaryViewsSettingsSectionsRemindersRedactionAndDrawingStrokes() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val ctrl = BrulionMobileController(engine)

            // All 21 destinations navigable
            for (dest in MobileDestination.entries) {
                if (dest == MobileDestination.Page) continue
                ctrl.navigate(dest)
                assertEquals(dest, ctrl.state.destination)
            }

            // All 20 settings sections selectable
            ctrl.navigate(MobileDestination.Settings)
            for (sec in MobileSettingsSection.entries) {
                ctrl.selectSettingsSection(sec)
                assertEquals(sec, ctrl.state.activeSettingsSection)
            }

            // Honest fail-closed banner on Sync host test
            ctrl.selectSettingsSection(MobileSettingsSection.Sync)
            val syncRep = ctrl.runHostCommand("github_sync_now", "{}")
            assertFalse(syncRep.ok)
            assertEquals(HostStatusKind.HostTlsRequired, ctrl.state.hostStatusBanner?.kind)

            // Reminder reconciliation from real vault notes + locked redaction + FLAG_SECURE policy
            assertNotNull(
                engine.createPage(
                    "Notes/Przypomnienia.md",
                    "# Przypomnienia\n\n- [ ] Przegląd projektu ąćęłńóśźż ⏰ 09:00 📅 2025-12-26\n",
                ),
            )
            val unredacted = ctrl.reconcileVaultReminders(nowEpochSec = 1_766_840_500L)
            assertNotNull(unredacted)
            assertFalse(unredacted.redacted)
            assertTrue(unredacted.title.contains("Przegląd projektu ąćęłńóśźż"))
            assertFalse(ctrl.state.shouldEnableFlagSecure)

            ctrl.setAppLocked(true, nowEpochSec = 1_766_840_500L)
            assertTrue(ctrl.state.shouldEnableFlagSecure)
            val redacted = ctrl.state.nextDueReminder
            assertNotNull(redacted)
            assertTrue(redacted.redacted)
            assertEquals("Locked", redacted.title)
            assertEquals("", redacted.body)

            ctrl.setAppLocked(false, nowEpochSec = 1_766_840_500L)
            assertFalse(ctrl.state.shouldEnableFlagSecure)
            assertTrue(ctrl.state.nextDueReminder?.title?.contains("Przegląd projektu ąćęłńóśźż") == true)

            // Encrypted .mdenc path also enables FLAG_SECURE
            assertTrue(BrulionFlagSecurePolicy.shouldEnableFlagSecure(false, "Notes/Secret.mdenc", false))
            assertTrue(BrulionFlagSecurePolicy.shouldEnableFlagSecure(false, "Notes/Plain.md", true))
            assertFalse(BrulionFlagSecurePolicy.shouldEnableFlagSecure(false, "Notes/Plain.md", false))

            // All 6 auxiliary views + BackHandler dismissal
            for (aux in MobileAuxiliaryView.entries) {
                ctrl.openAuxiliaryView(aux)
                assertEquals(aux, ctrl.state.activeAuxiliaryView)
                assertTrue(ctrl.canNavigateBack())
                assertTrue(ctrl.navigateBack())
                assertEquals(null, ctrl.state.activeAuxiliaryView)
            }

            // DrawingBoard strokes add/undo/clear/save
            ctrl.openAuxiliaryView(MobileAuxiliaryView.DrawingBoard)
            ctrl.addDrawingStroke(listOf(DrawingPoint(10f, 10f), DrawingPoint(120f, 90f)))
            ctrl.addDrawingStroke(listOf(DrawingPoint(20f, 40f), DrawingPoint(160f, 140f)))
            assertEquals(2, ctrl.state.drawingStrokes.size)
            ctrl.undoDrawingStroke()
            assertEquals(1, ctrl.state.drawingStrokes.size)
            ctrl.saveDrawingToVault("Szkic Łódź.excalidraw")
            assertTrue(ctrl.state.drawingSavedNotice.isNotBlank())
            ctrl.clearDrawingStrokes()
            assertTrue(ctrl.state.drawingStrokes.isEmpty())

            // ScanView honest fail-closed runtime message
            ctrl.openAuxiliaryView(MobileAuxiliaryView.ScanView)
            ctrl.runScanRuntimeCheck()
            assertEquals(HostStatusKind.HostRuntimeRequired, ctrl.state.hostStatusBanner?.kind)
        }
    }

    @Test
    fun renderPhaseN3ScreenshotsForLandscapeTabletSettingsAndAuxiliaryViews() {
        val outDir = File(System.getProperty("brulion.screenshots.dir") ?: "build/screenshots")
        outDir.mkdirs()

        assertTrue(BrulionLayoutClassifier.usesPhoneShell(412.dp, 915.dp))
        assertTrue(BrulionLayoutClassifier.usesPhoneShell(844.dp, 390.dp))
        assertFalse(BrulionLayoutClassifier.usesPhoneShell(1280.dp, 800.dp))

        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val drawCtrl = BrulionMobileController(engine, initialDarkTheme = true)
            drawCtrl.openAuxiliaryView(MobileAuxiliaryView.DrawingBoard)
            drawCtrl.addDrawingStroke(listOf(DrawingPoint(40f, 180f), DrawingPoint(200f, 90f), DrawingPoint(360f, 220f)))
            renderSimplePng(File(outDir, "phone_n3_drawing_board.png"), 412, 915, drawCtrl)

            val settingsCtrl = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Settings)
            settingsCtrl.selectSettingsSection(MobileSettingsSection.Security)
            settingsCtrl.reconcileVaultReminders()
            settingsCtrl.setAppLocked(true)
            renderSimplePng(File(outDir, "phone_n3_settings_security.png"), 412, 915, settingsCtrl)

            val landscapeCtrl = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            renderSimplePng(File(outDir, "phone_n3_landscape_844x390.png"), 844, 390, landscapeCtrl)

            val tabletCtrl = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Extensions)
            renderSimplePng(File(outDir, "tablet_n3_1280x800_extensions.png"), 1280, 800, tabletCtrl)
        }
    }

    private fun renderSimplePng(
        file: File,
        widthDp: Int,
        heightDp: Int,
        controller: BrulionMobileController,
    ) {
        val density = 1.5f
        val scene = ImageComposeScene(
            width = (widthDp * density).toInt(),
            height = (heightDp * density).toInt(),
            density = Density(density),
        ) {
            BrulionMobileApp(controller = controller)
        }
        try {
            val image = scene.render()
            val encoded = image.encodeToData(EncodedImageFormat.PNG)
                ?: error("Failed to encode PNG for ${file.name}")
            file.writeBytes(encoded.bytes)
            assertTrue(file.length() > 4096L, "${file.name} looks unexpectedly small (${file.length()} bytes)")
            println("PASS: ${file.name} (${file.length()} bytes)")
        } finally {
            scene.close()
        }
    }
}
