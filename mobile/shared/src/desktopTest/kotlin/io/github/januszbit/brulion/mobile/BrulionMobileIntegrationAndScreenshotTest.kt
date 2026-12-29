package io.github.januszbit.brulion.mobile

import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.json.JSONObject
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class BrulionMobileIntegrationAndScreenshotTest {

    @Test
    fun hybridJniBridgeRoutesCoreToBloodAndAuditedE2eeToRust() {
        assertEquals(1, BrulionHybridJni.bloodAbiVersion())
        assertEquals(1, BrulionHybridJni.rustAbiVersion())
        assertTrue(BrulionHybridJni.bloodVersion().isNotBlank())
        assertTrue(BrulionHybridJni.rustVersion().isNotBlank())
        val tokens = BrulionHybridJni.designTokensJson()
        assertTrue(tokens.contains("#000000") && tokens.contains("#ff7a66"))

        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val tcb = engine.verifyCryptoTcb()
            assertTrue(tcb.bloodFailClosedVerified, "Blood core must fail closed on encryption.* / lock.*: $tcb")
            assertTrue(tcb.rustFfiAvailable, "Audited Rust FFI must be available: $tcb")

            // Exercise REAL audited Rust ChaCha20-Poly1305 + Argon2id encryption across JNI!
            val lockStatus = engine.callRpc("lock.status", "{}")
            assertTrue(lockStatus.ok, "Rust lock.status failed: $lockStatus")

            val secretPath = "Notes/SecretTest.md"
            val created = engine.createPage(secretPath, "# Top Secret\n\nConfidential payload.\n")
            assertNotNull(created)

            val encRep = engine.callRpc(
                "encryption.encryptNote",
                JSONObject().put("pageId", secretPath).put("password", "correct-horse-battery-staple").toString(),
            )
            assertTrue(encRep.ok, "Rust encryption.encryptNote failed: $encRep")
            val encPageId = JSONObject(encRep.json).optString("pageId", "")
            assertTrue(encPageId.endsWith(".mdenc"), "Expected .mdenc pageId from Rust encryptNote, got: $encRep")

            val lockNoteRep = engine.callRpc(
                "encryption.lockNote",
                JSONObject().put("pageId", encPageId).toString(),
            )
            assertTrue(lockNoteRep.ok, "Rust encryption.lockNote failed: $lockNoteRep")

            val statusRep = engine.callRpc(
                "encryption.status",
                JSONObject().put("pageId", encPageId).toString(),
            )
            assertTrue(statusRep.ok && statusRep.json.contains("\"isEncryptedNote\":true"), "Unexpected status: $statusRep")

            val wrongPw = engine.callRpc(
                "encryption.unlockNote",
                JSONObject().put("pageId", encPageId).put("password", "wrong-password").toString(),
            )
            assertFalse(wrongPw.ok && !wrongPw.json.contains("\"ok\":false"), "Wrong password must be rejected: $wrongPw")

            val unlockRep = engine.callRpc(
                "encryption.unlockNote",
                JSONObject().put("pageId", encPageId).put("password", "correct-horse-battery-staple").toString(),
            )
            assertTrue(unlockRep.ok && unlockRep.json.contains("\"ok\":true"), "Rust encryption.unlockNote failed: $unlockRep")
        }
    }

    @Test
    fun mobileControllerEditsSavesProtectsDirtyDraftsAndTogglesTasks() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val ctrl = BrulionMobileController(engine)
            assertTrue(ctrl.state.pages.size >= 5)
            assertTrue(ctrl.state.journalDays.size >= 2)
            assertTrue(ctrl.state.cryptoTcb.bloodFailClosedVerified)
            assertTrue(ctrl.state.cryptoTcb.rustFfiAvailable)

            // 1. Open page, edit title & active block, verify dirty draft guard
            val target = "Projects/Mobile Compose Roadmap.md"
            ctrl.openPage(target)
            assertEquals(MobileDestination.Page, ctrl.state.destination)
            assertFalse(ctrl.state.isCurrentPageDirty)

            ctrl.selectBlock(0)
            ctrl.editActiveBlock("- Edited live in Kotlin Compose Multiplatform")
            ctrl.addBlockAfterActive()
            ctrl.editActiveBlock("- Added block persisted via libbrulion_blood")
            assertTrue(ctrl.state.isCurrentPageDirty)

            // Attempting to navigate away while dirty MUST block and set pendingLeave
            ctrl.navigate(MobileDestination.Journal)
            assertNotNull(ctrl.state.pendingLeave)
            assertEquals(MobileDestination.Page, ctrl.state.destination)
            // Hardware Back on modal dismisses modal instead of leaving
            assertTrue(ctrl.navigateBack())
            assertEquals(null, ctrl.state.pendingLeave)
            assertEquals(MobileDestination.Page, ctrl.state.destination)

            // Hardware Back on dirty Page MUST block and set PendingMobileLeave.Back
            assertTrue(ctrl.navigateBack())
            assertEquals(PendingMobileLeave.Back, ctrl.state.pendingLeave)
            assertEquals(MobileDestination.Page, ctrl.state.destination)
            ctrl.cancelPendingLeave()

            // Re-opening the same dirty page preserves unsaved edits without clobbering
            ctrl.openPage(target)
            assertTrue(ctrl.state.isCurrentPageDirty)
            assertTrue(ctrl.state.editorLines.any { it.contains("Edited live in Kotlin Compose Multiplatform") })

            // Creating a new page while dirty MUST guard instead of dropping unsaved edits
            ctrl.createNewPage()
            assertEquals(PendingMobileLeave.CreateNewPage, ctrl.state.pendingLeave)
            ctrl.cancelPendingLeave()

            // Explicit Save writes through libbrulion_blood and clears dirty state
            assertTrue(ctrl.saveCurrentPage())
            assertFalse(ctrl.state.isCurrentPageDirty)
            val reread = engine.readPage(target)
            assertNotNull(reread)
            assertTrue(reread.content.contains("Edited live in Kotlin Compose Multiplatform"))
            assertTrue(reread.content.contains("Added block persisted via libbrulion_blood"))

            // 2. Capture journal entry & toggle task from Tasks view without destination hijack
            val beforeOpen = ctrl.state.openTaskCount
            ctrl.updateCaptureInput("Review Android exact alarms")
            ctrl.submitCapture()
            assertEquals(beforeOpen + 1, ctrl.state.openTaskCount)

            // Task text must be cleaned of raw metadata emoji markers
            assertTrue(ctrl.state.tasks.none { it.text.contains("⏰") || it.text.contains("📅") || it.text.contains("✅") })

            ctrl.navigate(MobileDestination.Tasks)
            val firstOpen = ctrl.state.tasks.first { !it.done }
            ctrl.toggleTaskRow(firstOpen.path, firstOpen.lineIdx)
            assertEquals(beforeOpen, ctrl.state.openTaskCount)
            assertEquals(MobileDestination.Tasks, ctrl.state.destination)

            // 3. Search & clean snippets + theme toggle
            ctrl.navigate(MobileDestination.Search)
            ctrl.updateSearchQuery("Compose")
            assertTrue(ctrl.state.searchHits.isNotEmpty())
            assertTrue(ctrl.state.searchHits.none { it.snippet.contains("⏰") || it.snippet.contains("📅") || it.snippet.contains("✅") })

            assertTrue(ctrl.state.darkTheme)
            ctrl.toggleTheme()
            assertFalse(ctrl.state.darkTheme)
            ctrl.toggleTheme()
            assertTrue(ctrl.state.darkTheme)

            // 4. Create new page when clean
            val pagesBefore = ctrl.state.pages.size
            ctrl.createNewPage()
            assertEquals(pagesBefore + 1, ctrl.state.pages.size)
            assertEquals(MobileDestination.Page, ctrl.state.destination)
        }
    }

    @Test
    fun renderPhoneAndTabletScreenshotsHeadless() {
        val outDir = File(System.getProperty("brulion.screenshots.dir") ?: "build/screenshots")
        outDir.mkdirs()

        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            // 1. Phone Nocny 2 — Journal stream (412 x 915 dp @ 2x = 824 x 1830 px)
            val ctrlDarkJournal = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_journal.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlDarkJournal,
            )

            // 2. Phone Nocny 2 — Note Block Editor with live margin & keyboard toolbar (dirty)
            val ctrlDarkEditor = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlDarkEditor.openPage("Projects/Mobile Compose Roadmap.md")
            ctrlDarkEditor.selectBlock(2)
            ctrlDarkEditor.editActiveBlock("- [ ] Verify Nocny 2 live margin and Compose editing")
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_editor.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlDarkEditor,
            )

            // 3. Phone Nocny 2 — Single-column flat Left Navigation Drawer
            val ctrlDarkDrawer = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlDarkDrawer.setDrawerOpen(true)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_drawer.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlDarkDrawer,
            )

            // 4. Phone Nocny 2 — Inspector Drawer (Links tab on roadmap note)
            val ctrlInspectorLinks = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlInspectorLinks.openPage("Projects/Mobile Compose Roadmap.md")
            ctrlInspectorLinks.setInspectorTab(MobileInspectorTab.Links)
            ctrlInspectorLinks.setInspectorOpen(true)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_inspector_links.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlInspectorLinks,
                minCoralHits = 0,
            )

            // 5. Phone Nocny 2 — Inspector Drawer (Day tab on Journal)
            val ctrlInspectorDay = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlInspectorDay.setInspectorTab(MobileInspectorTab.Day)
            ctrlInspectorDay.setInspectorOpen(true)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_inspector_day.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlInspectorDay,
                minCoralHits = 0,
            )

            // 6. Phone Nocny 2 — Unsaved Changes Layer 3 Modal over Scrim
            val ctrlUnsavedModal = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlUnsavedModal.openPage("Projects/Mobile Compose Roadmap.md")
            ctrlUnsavedModal.selectBlock(0)
            ctrlUnsavedModal.editActiveBlock("- Unsaved draft awaiting confirmation")
            ctrlUnsavedModal.navigate(MobileDestination.Journal)
            assertNotNull(ctrlUnsavedModal.state.pendingLeave)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_unsaved_modal.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlUnsavedModal,
            )

            // 7. Phone Nocny 2 — Tasks (Overdue / Active / Completed sections)
            val ctrlTasks = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Tasks)
            ctrlTasks.toggleShowCompletedTasks()
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_tasks.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlTasks,
            )

            // 8. Phone Nocny 2 — Search with live query results
            val ctrlSearch = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Search)
            ctrlSearch.updateSearchQuery("Compose")
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_search.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlSearch,
            )

            // 9. Phone Nocny 2 — All Pages
            val ctrlAllPages = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.AllPages)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_all_pages.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlAllPages,
                minCoralHits = 0,
            )

            // 10. Phone Nocny 2 — Agents
            val ctrlAgents = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Agents)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_agents.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlAgents,
            )

            // 11. Phone Nocny 2 — Tags
            val ctrlTags = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Tags)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_tags.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlTags,
                minCoralHits = 0,
            )

            // 12. Phone Nocny 2 — Calendar
            val ctrlCalendar = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Calendar)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_calendar.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlCalendar,
                minCoralHits = 0,
            )

            // 13. Phone Nocny 2 — Graph
            val ctrlGraph = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Graph)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_graph.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlGraph,
                minCoralHits = 0,
            )

            // 14. Phone Nocny 2 — Settings
            val ctrlSettings = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Settings)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_settings.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlSettings,
            )

            // 15. Phone Papier 2 — Light Journal stream
            val ctrlLightJournal = BrulionMobileController(engine, initialDarkTheme = false, initialDestination = MobileDestination.Journal)
            renderAndVerifyPng(
                file = File(outDir, "phone_papier2_journal.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = false,
                controller = ctrlLightJournal,
            )

            // 16. Phone Papier 2 — Light Note Editor
            val ctrlLightEditor = BrulionMobileController(engine, initialDarkTheme = false, initialDestination = MobileDestination.Journal)
            ctrlLightEditor.openPage("Projects/Mobile Compose Roadmap.md")
            ctrlLightEditor.selectBlock(2)
            renderAndVerifyPng(
                file = File(outDir, "phone_papier2_editor.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = false,
                controller = ctrlLightEditor,
            )

            // 17. Tablet Nocny 2 — Rail + Page Tree + Journal
            val ctrlTablet = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            renderAndVerifyPng(
                file = File(outDir, "tablet_nocny2_journal.png"),
                widthDp = 820,
                heightDp = 1024,
                density = 2f,
                isDark = true,
                controller = ctrlTablet,
            )

            // 18. Tablet Nocny 2 — Rail + Page Tree + Note Editor with Save/Discard bar
            val ctrlTabletEditor = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlTabletEditor.openPage("Projects/Mobile Compose Roadmap.md")
            ctrlTabletEditor.selectBlock(1)
            ctrlTabletEditor.editActiveBlock("- Tablet editing verified with Save/Discard toolbar and Inspector")
            renderAndVerifyPng(
                file = File(outDir, "tablet_nocny2_editor.png"),
                widthDp = 820,
                heightDp = 1024,
                density = 2f,
                isDark = true,
                controller = ctrlTabletEditor,
            )

            // 19. Phone Nocny 2 — Narrow 360 x 800 dp phone stress test (drawer capped width + editor toolbar)
            val ctrlNarrow360 = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            ctrlNarrow360.setDrawerOpen(true)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_narrow_360.png"),
                widthDp = 360,
                heightDp = 800,
                density = 2f,
                isDark = true,
                controller = ctrlNarrow360,
            )

            // 20. Phone Nocny 2 — Landscape 915 x 412 dp phone MUST stay in PhoneShell (never 3-pane TabletShell!)
            val ctrlLandscape = BrulionMobileController(engine, initialDarkTheme = true, initialDestination = MobileDestination.Journal)
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_landscape_915x412.png"),
                widthDp = 915,
                heightDp = 412,
                density = 2f,
                isDark = true,
                controller = ctrlLandscape,
            )

            // 21. Phone Papier 2 — Android 1.3x font scale stress test (412 x 915 dp)
            val ctrlFontScale = BrulionMobileController(engine, initialDarkTheme = false, initialDestination = MobileDestination.Journal)
            ctrlFontScale.openPage("Projects/Mobile Compose Roadmap.md")
            ctrlFontScale.selectBlock(2)
            ctrlFontScale.editActiveBlock("- [ ] Verified 1.3x font scale without wrapping or clipping")
            renderAndVerifyPng(
                file = File(outDir, "phone_papier2_fontscale_130.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                fontScale = 1.3f,
                isDark = false,
                controller = ctrlFontScale,
            )

            // 22. Phone Nocny 2 — Polish (PL) locale Journal with diacritics & CLDR pluralization
            val ctrlPolish = BrulionMobileController(
                engine = engine,
                initialDarkTheme = true,
                initialDestination = MobileDestination.Journal,
                initialLocale = MobileLocale.Pl,
            )
            renderAndVerifyPng(
                file = File(outDir, "phone_nocny2_journal_pl.png"),
                widthDp = 412,
                heightDp = 915,
                density = 2f,
                isDark = true,
                controller = ctrlPolish,
            )
        }
    }

    @Test
    fun nocny2AndPapier2PalettesSatisfyWcagAaContrast() {
        assertTrue(BrulionContrast.verifyPaletteWcagAa(Nocny2Palette), "Nocny 2 palette must meet WCAG AA >= 4.5:1")
        assertTrue(BrulionContrast.verifyPaletteWcagAa(Papier2Palette), "Papier 2 palette must meet WCAG AA >= 4.5:1")
        assertTrue(BrulionContrast.contrastRatio(Nocny2Palette.ink, Nocny2Palette.ground) >= 15.0)
        assertTrue(BrulionContrast.contrastRatio(Papier2Palette.ink, Papier2Palette.ground) >= 12.0)
    }

    @Test
    fun layoutClassifierKeepsPhoneInLandscapeOutOfTabletShell() {
        assertTrue(BrulionLayoutClassifier.usesPhoneShell(412.dp, 915.dp))
        assertTrue(BrulionLayoutClassifier.usesPhoneShell(360.dp, 800.dp))
        // Critical regression check: phone in landscape (915x412 dp) MUST stay in PhoneShell!
        assertTrue(BrulionLayoutClassifier.usesPhoneShell(915.dp, 412.dp))
        assertFalse(BrulionLayoutClassifier.usesPhoneShell(820.dp, 1024.dp))
        assertFalse(BrulionLayoutClassifier.usesPhoneShell(1024.dp, 768.dp))
    }

    @Test
    fun mobileI18nEnforcesParityPolishPluralsHonestStatusAndBackGuard() {
        assertTrue(BrulionMobileI18n.verifyTrilingualParity(), "EN/PL/DE Mobile i18n keys must match 100% without ASCII .../(s)/->")

        // Exact Polish CLDR pluralization (1, 2, 5, 12, 22)
        assertEquals("1 notatka", BrulionMobileI18n.tp(MobileLocale.Pl, "notes", 1))
        assertEquals("2 notatki", BrulionMobileI18n.tp(MobileLocale.Pl, "notes", 2))
        assertEquals("5 notatek", BrulionMobileI18n.tp(MobileLocale.Pl, "notes", 5))
        assertEquals("12 notatek", BrulionMobileI18n.tp(MobileLocale.Pl, "notes", 12))
        assertEquals("22 notatki", BrulionMobileI18n.tp(MobileLocale.Pl, "notes", 22))

        assertEquals("1 słowo", BrulionMobileI18n.tp(MobileLocale.Pl, "words", 1))
        assertEquals("3 słowa", BrulionMobileI18n.tp(MobileLocale.Pl, "words", 3))
        assertEquals("14 słów", BrulionMobileI18n.tp(MobileLocale.Pl, "words", 14))

        assertEquals("1 otwarte zadanie", BrulionMobileI18n.tp(MobileLocale.Pl, "open_tasks", 1))
        assertEquals("4 otwarte zadania", BrulionMobileI18n.tp(MobileLocale.Pl, "open_tasks", 4))
        assertEquals("5 otwartych zadań", BrulionMobileI18n.tp(MobileLocale.Pl, "open_tasks", 5))

        assertEquals("“Note”", BrulionMobileI18n.quote(MobileLocale.En, "Note"))
        assertEquals("„Notatka”", BrulionMobileI18n.quote(MobileLocale.Pl, "Notatka"))
        assertEquals("„Notiz“", BrulionMobileI18n.quote(MobileLocale.De, "Notiz"))

        JniBrulionEngine.openMemory(seedSample = true, todayIso = "2026-12-27").use { engine ->
            val ctrl = BrulionMobileController(engine, initialDestination = MobileDestination.Page)
            // Truth in copy: never claim "Synced" without remote sync
            assertFalse(ctrl.state.statusMessage.contains("Synced"))
            assertTrue(ctrl.state.cryptoTcb.detail.contains("→"))
            assertFalse(ctrl.state.cryptoTcb.detail.contains("->"))

            // Locale switching updates journal headings and honest local status
            ctrl.setLocale(MobileLocale.Pl)
            assertEquals("To urządzenie · Gotowe", ctrl.state.statusMessage)
            assertTrue(ctrl.state.journalDays.first().heading.contains("27 grudnia 2026"))

            ctrl.setLocale(MobileLocale.De)
            assertEquals("Dieses Gerät · Bereit", ctrl.state.statusMessage)
            assertTrue(ctrl.state.journalDays.first().heading.contains("27. Dezember 2026"))

            // BackHandler guard when starting directly on Page (empty backStack) with dirty edits
            assertFalse(ctrl.canNavigateBack())
            ctrl.editActiveBlock("- Unsaved edit guarded even on empty backStack")
            assertTrue(ctrl.canNavigateBack())
            assertTrue(ctrl.navigateBack())
            assertEquals(PendingMobileLeave.Back, ctrl.state.pendingLeave)
        }
    }

    private fun renderAndVerifyPng(
        file: File,
        widthDp: Int,
        heightDp: Int,
        density: Float,
        isDark: Boolean,
        controller: BrulionMobileController,
        minCoralHits: Int? = null,
        fontScale: Float = 1f,
    ) {
        val widthPx = (widthDp * density).toInt()
        val heightPx = (heightDp * density).toInt()
        val scene = ImageComposeScene(
            width = widthPx,
            height = heightPx,
            density = Density(density, fontScale = fontScale),
        ) {
            BrulionMobileApp(controller = controller)
        }
        try {
            val image: Image = scene.render()
            val encoded = image.encodeToData(EncodedImageFormat.PNG)
                ?: error("Failed to encode PNG for ${file.name}")
            file.writeBytes(encoded.bytes)

            val bitmap = org.jetbrains.skia.Bitmap.makeFromImage(image)
            var groundHits = 0
            var coralHits = 0
            var inkHits = 0
            for (y in 0 until heightPx step 4) {
                for (x in 0 until widthPx step 4) {
                    val argb = bitmap.getColor(x, y)
                    val r = (argb shr 16) and 0xFF
                    val g = (argb shr 8) and 0xFF
                    val b = argb and 0xFF
                    if (isDark) {
                        if (r <= 14 && g <= 14 && b <= 18) groundHits++
                        if (r >= 210 && g in 85..160 && b in 75..135) coralHits++
                        if ((r >= 185 && g >= 185 && b >= 190) || (b >= 210 && g >= 135)) inkHits++
                    } else {
                        if (r >= 238 && g >= 242 && b >= 246) groundHits++
                        if (r in 145..215 && g in 45..100 && b in 12..60) coralHits++
                        if (r <= 65 && g <= 70 && b <= 85) inkHits++
                    }
                }
            }
            println("PASS: ${file.name} (${widthPx}x${heightPx}) ground=$groundHits coral=$coralHits ink=$inkHits")
            val expectedMinCoral = minCoralHits ?: if (
                controller.state.destination == MobileDestination.Page &&
                !controller.state.isCurrentPageDirty
            ) {
                5
            } else {
                15
            }
            assertTrue(file.length() > 4096L, "${file.name} looks unexpectedly empty (${file.length()} bytes)")
            assertTrue(groundHits > 1000, "${file.name} missing expected ground surface pixels")
            assertTrue(coralHits >= expectedMinCoral, "${file.name} missing expected coral accent pixels (got $coralHits, expected >= $expectedMinCoral)")
            assertTrue(inkHits > 100, "${file.name} missing rendered text ink pixels")
        } finally {
            scene.close()
        }
    }
}
