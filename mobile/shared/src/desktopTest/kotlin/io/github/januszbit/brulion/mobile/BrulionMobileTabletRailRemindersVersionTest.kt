package io.github.januszbit.brulion.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.graphics.asComposeCanvas
import androidx.compose.ui.platform.PlatformContext
import androidx.compose.ui.scene.CanvasLayersComposeScene
import androidx.compose.ui.scene.ComposeScene
import androidx.compose.ui.scene.ComposeSceneContext
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsOwner
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import org.jetbrains.skia.EncodedImageFormat
import org.jetbrains.skia.Image
import org.jetbrains.skia.Surface
import java.io.File
import java.time.LocalDate
import java.time.ZoneOffset
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class BrulionMobileTabletRailRemindersVersionTest {

    private val railDestinations = listOf(
        MobileDestination.Journal,
        MobileDestination.Tasks,
        MobileDestination.Search,
        MobileDestination.Agents,
        MobileDestination.AllPages,
        MobileDestination.Calendar,
        MobileDestination.Habits,
        MobileDestination.Flashcards,
        MobileDestination.Gym,
        MobileDestination.Canvas,
        MobileDestination.Bases,
        MobileDestination.Tags,
        MobileDestination.Graph,
        MobileDestination.Attachments,
        MobileDestination.Projects,
        MobileDestination.Extensions,
        MobileDestination.Extension,
        MobileDestination.Pdf,
        MobileDestination.WebViewer,
        MobileDestination.Settings,
    )

    private val phonePillDestinations = listOf(
        MobileDestination.Journal,
        MobileDestination.Tasks,
        MobileDestination.Search,
        MobileDestination.Agents,
    )

    private val forbiddenDeveloperTokens = listOf(
        "FLAG_SECURE=",
        "FLAG_SECURE",
        "keys=",
        "delegate_rust_ffi",
        "host_tls_required",
        "host_runtime_required",
        "github_sync_now",
        "ai_test_connection",
        "publish_test_target",
        "diag_get_logs",
        "pdf_render_page",
        "libbrulion_blood",
        "libbrulion_platform_ffi",
        "SCHEDULE_EXACT_ALARM",
        "POST_NOTIFICATIONS",
        "RECORD_AUDIO",
        "MODIFY_AUDIO_SETTINGS",
        "ACCESS_NETWORK_STATE",
        "(redacted)",
    )

    private fun readCargoWorkspaceVersion(): String {
        var dir: File? = File(System.getProperty("user.dir") ?: ".").absoluteFile
        while (dir != null) {
            val candidate = File(dir, "rust/Cargo.toml")
            if (candidate.isFile) {
                var inWorkspacePkg = false
                for (rawLine in candidate.readLines()) {
                    val line = rawLine.trim()
                    if (line.startsWith("[")) {
                        inWorkspacePkg = line == "[workspace.package]"
                        continue
                    }
                    if (inWorkspacePkg && line.startsWith("version")) {
                        val match = Regex("""version\s*=\s*"([^"]+)"""").find(line)
                        if (match != null) return match.groupValues[1]
                    }
                }
                error("Could not find [workspace.package].version in ${candidate.absolutePath}")
            }
            dir = dir.parentFile
        }
        error("Could not locate rust/Cargo.toml walking up from ${System.getProperty("user.dir")}")
    }

    private fun collectNodes(root: SemanticsNode): List<SemanticsNode> {
        val out = mutableListOf<SemanticsNode>()
        fun visit(node: SemanticsNode) {
            out.add(node)
            for (child in node.children) {
                visit(child)
            }
        }
        visit(root)
        return out
    }

    @OptIn(InternalComposeUiApi::class)
    private class TestComposeHarness(
        width: Int,
        height: Int,
        density: Density,
        content: @Composable () -> Unit,
    ) : AutoCloseable {
        val semanticsOwners = mutableListOf<SemanticsOwner>()
        private val surface: Surface = Surface.makeRasterN32Premul(width, height)
        private val listener = object : PlatformContext.SemanticsOwnerListener {
            override fun onSemanticsOwnerAppended(semanticsOwner: SemanticsOwner) {
                semanticsOwners.add(semanticsOwner)
            }

            override fun onSemanticsOwnerRemoved(semanticsOwner: SemanticsOwner) {
                semanticsOwners.remove(semanticsOwner)
            }

            override fun onSemanticsChange(semanticsOwner: SemanticsOwner) = Unit

            override fun onLayoutChange(semanticsOwner: SemanticsOwner, semanticsNodeId: Int) = Unit
        }
        private val platformCtx = object : PlatformContext by PlatformContext.Empty {
            override val semanticsOwnerListener: PlatformContext.SemanticsOwnerListener = listener
        }
        private val sceneCtx = object : ComposeSceneContext by ComposeSceneContext.Empty {
            override val platformContext: PlatformContext = platformCtx
        }
        val scene: ComposeScene = CanvasLayersComposeScene(
            density = density,
            size = IntSize(width, height),
            composeSceneContext = sceneCtx,
        )

        init {
            scene.setContent(content)
        }

        fun render(nanoTime: Long = 0L): Image {
            surface.canvas.clear(0)
            scene.render(surface.canvas.asComposeCanvas(), nanoTime)
            return surface.makeImageSnapshot()
        }

        fun settleRender(): Image {
            var img = render()
            var steps = 0
            while (scene.hasInvalidations() && steps < 6) {
                img = render((steps + 1) * 16_000_000L)
                steps++
            }
            return img
        }

        override fun close() {
            scene.close()
            surface.close()
        }
    }

    private fun collectUnmergedNodes(harness: TestComposeHarness): List<SemanticsNode> =
        harness.semanticsOwners.flatMap { collectNodes(it.unmergedRootSemanticsNode) }

    private fun collectMergedNodes(harness: TestComposeHarness): List<SemanticsNode> =
        harness.semanticsOwners.flatMap { collectNodes(it.rootSemanticsNode) }

    private fun nodeTexts(node: SemanticsNode): List<String> =
        node.config.getOrNull(SemanticsProperties.Text)?.map { it.text }.orEmpty()

    private fun clickTextNode(harness: TestComposeHarness, label: String): Boolean {
        val allMerged = collectMergedNodes(harness)
        for (node in allMerged) {
            if (nodeTexts(node).any { it == label }) {
                val click = node.config.getOrNull(SemanticsActions.OnClick)
                if (click?.action != null) {
                    click.action!!.invoke()
                    harness.settleRender()
                    return true
                }
            }
        }
        val allUnmerged = collectUnmergedNodes(harness)
        for (node in allUnmerged) {
            if (nodeTexts(node).any { it == label }) {
                var cur: SemanticsNode? = node
                while (cur != null) {
                    val click = cur.config.getOrNull(SemanticsActions.OnClick)
                    if (click?.action != null) {
                        click.action!!.invoke()
                        harness.settleRender()
                        return true
                    }
                    cur = cur.parent
                }
            }
        }
        return false
    }

    private fun assertNoOverflowOrEllipsis(node: SemanticsNode, label: String, context: String) {
        val action = node.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action
        assertNotNull(action, "Missing GetTextLayoutResult for '$label' in $context")
        val results = mutableListOf<TextLayoutResult>()
        val ok = action.invoke(results)
        assertTrue(ok && results.isNotEmpty(), "GetTextLayoutResult failed/empty for '$label' in $context")
        for (layout in results) {
            assertFalse(
                layout.didOverflowHeight,
                "Text '$label' has vertical overflow in $context (size=${node.size}, layoutSize=${layout.size}, mpH=${layout.multiParagraph.height})",
            )
            assertFalse(
                layout.multiParagraph.didExceedMaxLines,
                "Text '$label' exceeded maxLines in $context (lines=${layout.lineCount})",
            )
            if (layout.layoutInput.softWrap) {
                assertFalse(
                    layout.hasVisualOverflow,
                    "Text '$label' has visual overflow in $context (size=${node.size}, layoutSize=${layout.size}, " +
                        "ovW=${layout.didOverflowWidth}, ovH=${layout.didOverflowHeight}, " +
                        "mpW=${layout.multiParagraph.width}, mpH=${layout.multiParagraph.height}, " +
                        "constraints=${layout.layoutInput.constraints})",
                )
            }
            for (line in 0 until layout.lineCount) {
                val lineWidth = layout.getLineRight(line) - layout.getLineLeft(line)
                assertTrue(
                    lineWidth <= layout.size.width + 0.5f && lineWidth <= layout.layoutInput.constraints.maxWidth + 0.5f,
                    "Text '$label' line $line width ($lineWidth) overflows box width (${layout.size.width}, max=${layout.layoutInput.constraints.maxWidth}) in $context",
                )
                assertFalse(
                    layout.isLineEllipsized(line),
                    "Text '$label' is ellipsized on line $line in $context (size=${node.size}, layoutSize=${layout.size})",
                )
            }
        }
    }

    private fun savePng(harness: TestComposeHarness, file: File) {
        val image = harness.render()
        val encoded = image.encodeToData(EncodedImageFormat.PNG)
            ?: error("Failed to encode PNG for ${file.name}")
        file.writeBytes(encoded.bytes)
        assertTrue(file.length() > 4096L, "${file.name} looks unexpectedly small (${file.length()} bytes)")
    }

    @Test
    fun bloodCoreVersionMatchesCargoWorkspaceVersion() {
        val expectedVersion = readCargoWorkspaceVersion()
        val bloodVer = BrulionHybridJni.bloodVersion()
        val rustVer = BrulionHybridJni.rustVersion()

        assertEquals(
            expectedVersion,
            bloodVer,
            "libbrulion_blood version ($bloodVer) must match rust/Cargo.toml ($expectedVersion)",
        )
        assertTrue(bloodVer != "0.55.0", "libbrulion_blood must not report stale 0.55.0")
        assertEquals(
            expectedVersion,
            rustVer,
            "libbrulion_platform_ffi version ($rustVer) must match rust/Cargo.toml ($expectedVersion)",
        )

        JniBrulionEngine.openMemory(seedSample = false).use { engine ->
            val tcb = engine.verifyCryptoTcb()
            assertEquals(expectedVersion, tcb.bloodVersion)
        }
    }

    @Test
    fun settingsRemindersReconcilesRealVaultRemindersWithoutHardcodedDemo() {
        val fixedEpoch = LocalDate.of(2026, 12, 29).atTime(12, 0).toEpochSecond(ZoneOffset.UTC)
        val clock = FixedBrulionClock(todayIsoValue = "2026-12-29", epochSecValue = fixedEpoch)

        JniBrulionEngine.openMemory(seedSample = false, clock = clock).use { engine ->
            val ctrl = BrulionMobileController(
                engine = engine,
                initialDestination = MobileDestination.Settings,
                initialLocale = MobileLocale.Pl,
                clock = clock,
            )
            ctrl.selectSettingsSection(MobileSettingsSection.Reminders)

            val density = 1.5f
            TestComposeHarness(
                width = (412 * density).toInt(),
                height = (915 * density).toInt(),
                density = Density(density),
            ) {
                BrulionMobileApp(controller = ctrl)
            }.use { harness ->
                harness.settleRender()

                val reconcileLabel = BrulionMobileI18n.t(MobileLocale.Pl, "reminders.reconcile")
                assertTrue(
                    clickTextNode(harness, reconcileLabel),
                    "Could not find/click Reminders reconcile button '$reconcileLabel'",
                )

                assertNull(
                    ctrl.state.nextDueReminder,
                    "Empty vault must not produce a hardcoded demo reminder, got: ${ctrl.state.nextDueReminder}",
                )
                val emptyTexts = collectUnmergedNodes(harness).flatMap(::nodeTexts)
                assertTrue(
                    emptyTexts.none { it.contains("Spotkanie w Łodzi") },
                    "Empty vault UI must never show hardcoded 'Spotkanie w Łodzi': $emptyTexts",
                )

                val noteBody = """
                    # Spotkania

                    - [ ] Przegląd projektu w Gdańsku ąćęłńóśźż ⏰ 09:30 📅 2026-12-29
                    - [x] Ukończone zadanie ⏰ 08:00 📅 2026-12-29
                    - Spotkanie bez checkboxa ąćęłńóśźż ⏰ 2026-12-28 10:15
                """.trimIndent() + "\n"
                assertNotNull(engine.createPage("Notes/Spotkania.md", noteBody))
                ctrl.refreshAll()
                harness.settleRender()

                assertTrue(
                    clickTextNode(harness, reconcileLabel),
                    "Could not click Reminders reconcile button after creating note",
                )

                val rem = ctrl.state.nextDueReminder
                assertNotNull(rem, "Expected earliest due real vault reminder after reconcile")
                assertTrue(
                    rem.title.contains("Spotkanie bez checkboxa ąćęłńóśźż"),
                    "Expected standalone Polish reminder as earliest due, got: $rem",
                )
                assertFalse(rem.title.contains("Spotkanie w Łodzi"), "Hardcoded demo reminder leaked: $rem")
                assertFalse(rem.title.contains("Ukończone zadanie"), "Completed task must not surface as due: $rem")

                val populatedTexts = collectUnmergedNodes(harness).flatMap(::nodeTexts)
                assertTrue(
                    populatedTexts.any { it.contains("Spotkanie bez checkboxa ąćęłńóśźż") },
                    "Settings -> Reminders must render real vault reminder title, got: $populatedTexts",
                )
                assertTrue(
                    populatedTexts.none { it.contains("Spotkanie w Łodzi") },
                    "Settings -> Reminders must never render hardcoded 'Spotkanie w Łodzi'",
                )

                ctrl.lockAppNow()
                val lockedRem = ctrl.state.nextDueReminder
                assertNotNull(lockedRem)
                assertTrue(lockedRem.redacted, "Reminder must be redacted while app is locked")
                assertEquals("Locked", lockedRem.title)
                assertEquals("", lockedRem.body)
            }
        }
    }

    @Test
    fun userFacingCopyHasNoRawDeveloperStringsAcrossEnPlDe() {
        assertTrue(BrulionMobileI18n.verifyTrilingualParity(), "EN/PL/DE i18n parity check failed")

        val violations = mutableListOf<String>()
        val settingsSectionsToScan = listOf(
            MobileSettingsSection.Security,
            MobileSettingsSection.Reminders,
            MobileSettingsSection.Sync,
            MobileSettingsSection.Ai,
            MobileSettingsSection.Publish,
            MobileSettingsSection.System,
            MobileSettingsSection.About,
            MobileSettingsSection.Android,
            MobileSettingsSection.Language,
            MobileSettingsSection.Editor,
        )

        fun scanScene(harness: TestComposeHarness, context: String) {
            harness.settleRender()
            val texts = collectUnmergedNodes(harness).flatMap(::nodeTexts)
            for (txt in texts) {
                for (tok in forbiddenDeveloperTokens) {
                    if (txt.contains(tok)) {
                        violations.add("[$context] token='$tok' in text='$txt'")
                    }
                }
            }
        }

        for (locale in listOf(MobileLocale.En, MobileLocale.Pl, MobileLocale.De)) {
            JniBrulionEngine.openMemory(seedSample = true).use { engine ->
                val ctrl = BrulionMobileController(engine, initialLocale = locale)
                val tcbDetail = ctrl.state.cryptoTcb.detail
                if (tcbDetail.contains("delegate_rust_ffi")) {
                    violations.add("[${locale.code}:cryptoTcb.detail] contains delegate_rust_ffi: '$tcbDetail'")
                }
                assertTrue(tcbDetail.contains("→"), "cryptoTcb.detail must keep arrow '→': $tcbDetail")

                val density = 1.5f
                TestComposeHarness(
                    width = (412 * density).toInt(),
                    height = (915 * density).toInt(),
                    density = Density(density),
                ) {
                    BrulionMobileApp(controller = ctrl)
                }.use { harness ->
                    ctrl.openPage("Projects/Mobile Compose Roadmap.md")
                    ctrl.navigate(MobileDestination.Settings)
                    for (sec in settingsSectionsToScan) {
                        ctrl.selectSettingsSection(sec)
                        scanScene(harness, "${locale.code}:Settings/${sec.id}")
                    }

                    // Trigger Sync fail-closed banner and scan it too
                    ctrl.selectSettingsSection(MobileSettingsSection.Sync)
                    ctrl.runHostCommand("github_sync_now", "{}")
                    scanScene(harness, "${locale.code}:Settings/sync-banner")
                    ctrl.dismissHostStatusBanner()

                    // Scan Agents, Pdf, WebViewer, Projects
                    for (dest in listOf(
                        MobileDestination.Agents,
                        MobileDestination.Pdf,
                        MobileDestination.WebViewer,
                        MobileDestination.Projects,
                    )) {
                        ctrl.navigate(dest)
                        scanScene(harness, "${locale.code}:Dest/${dest.id}")
                    }

                    // Scan AppLockCover
                    ctrl.configureAppLock(newPassphrase = "4829", hint = "Rok")
                    ctrl.lockAppNow()
                    scanScene(harness, "${locale.code}:AppLockCover")
                    ctrl.unlockAppWithPin("4829")
                }
            }
        }

        assertTrue(
            violations.isEmpty(),
            "Found ${violations.size} raw developer string(s) in user-facing UI:\n" +
                violations.distinct().joinToString("\n"),
        )
    }

    @Test
    fun tabletRailFitsAllLabelsWithoutClippingOrOverflowAt1024x768InPlDeEn() {
        val outDir = File(System.getProperty("brulion.screenshots.dir") ?: "build/screenshots")
        outDir.mkdirs()

        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            for (locale in listOf(MobileLocale.Pl, MobileLocale.De, MobileLocale.En)) {
                val ctrl = BrulionMobileController(
                    engine = engine,
                    initialDarkTheme = true,
                    initialDestination = MobileDestination.Journal,
                    initialLocale = locale,
                )
                for (density in listOf(1f, 1.5f)) {
                    val widthDp = 1024
                    val heightDp = 768
                    val widthPx = (widthDp * density).toInt()
                    val heightPx = (heightDp * density).toInt()
                    val railMaxRightPx = 212f * density
                    TestComposeHarness(
                        width = widthPx,
                        height = heightPx,
                        density = Density(density),
                    ) {
                        BrulionMobileApp(controller = ctrl)
                    }.use { harness ->
                        harness.settleRender()
                        if (density == 1f && (locale == MobileLocale.Pl || locale == MobileLocale.De)) {
                            savePng(harness, File(outDir, "tablet_1024x768_${locale.code}.png"))
                        }

                        val allNodes = collectUnmergedNodes(harness)
                        val context = "tablet 1024x768 ${locale.code} @${density}x"
                        val failures = mutableListOf<String>()

                        if (allNodes.isEmpty()) {
                            failures.add("Semantics tree is empty in $context (semanticsOwners=${harness.semanticsOwners.size})")
                        }

                        for (dest in railDestinations) {
                            val label = BrulionMobileI18n.destinationLabel(locale, dest)
                            val candidate = allNodes
                                .filter { node ->
                                    nodeTexts(node).any { it == label } &&
                                        node.positionInRoot.x < railMaxRightPx
                                }
                                .minByOrNull { it.positionInRoot.x }

                            if (candidate == null) {
                                failures.add("Missing rail label '$label' (${dest.id}) in $context")
                                continue
                            }

                            val layoutAction = candidate.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action
                            if (layoutAction == null) {
                                failures.add("Missing GetTextLayoutResult for '$label' in $context")
                            } else {
                                val results = mutableListOf<TextLayoutResult>()
                                val ok = layoutAction.invoke(results)
                                if (!ok || results.isEmpty()) {
                                    failures.add("Empty TextLayoutResult for '$label' in $context")
                                } else {
                                    for (layout in results) {
                                        if (layout.hasVisualOverflow) {
                                            failures.add("Visual overflow on '$label' in $context (size=${candidate.size}, layout=${layout.size})")
                                        }
                                        for (line in 0 until layout.lineCount) {
                                            if (layout.isLineEllipsized(line)) {
                                                failures.add("Ellipsized '$label' on line $line in $context (size=${candidate.size}, layout=${layout.size})")
                                            }
                                        }
                                    }
                                }
                            }

                            val pos = candidate.positionInRoot
                            val size = candidate.size
                            val bounds = candidate.boundsInRoot
                            if (pos.y < -0.5f || pos.y + size.height > heightPx + 1f) {
                                failures.add("Vertical overflow on '$label' in $context (y=${pos.y}, h=${size.height}, viewportH=$heightPx)")
                            }
                            if (bounds.height < size.height - 1f || bounds.width < size.width - 1f) {
                                failures.add("Scroll/viewport clipping on '$label' in $context (bounds=$bounds, size=$size)")
                            }
                            if (pos.x < -0.5f || pos.x + size.width > railMaxRightPx + 1f) {
                                failures.add("Horizontal rail bound exceeded by '$label' in $context (x=${pos.x}, w=${size.width}, railMax=$railMaxRightPx)")
                            }
                        }

                        assertTrue(
                            failures.isEmpty(),
                            "Tablet rail layout failures ($context):\n" + failures.joinToString("\n"),
                        )
                    }
                }
            }

            // Phone floating pill at 360x800 dp in PL and DE
            for (locale in listOf(MobileLocale.Pl, MobileLocale.De)) {
                val ctrl = BrulionMobileController(
                    engine = engine,
                    initialDarkTheme = true,
                    initialDestination = MobileDestination.Journal,
                    initialLocale = locale,
                )
                val density = 2f
                TestComposeHarness(
                    width = (360 * density).toInt(),
                    height = (800 * density).toInt(),
                    density = Density(density),
                ) {
                    BrulionMobileApp(controller = ctrl)
                }.use { harness ->
                    harness.settleRender()
                    val allNodes = collectUnmergedNodes(harness)
                    val context = "phone pill 360x800 ${locale.code}"
                    for (dest in phonePillDestinations) {
                        val label = BrulionMobileI18n.destinationLabel(locale, dest)
                        val pillNode = allNodes
                            .filter { nodeTexts(it).any { t -> t == label } }
                            .maxByOrNull { it.positionInRoot.y }
                        assertNotNull(pillNode, "Missing phone pill label '$label' in $context")
                        assertNoOverflowOrEllipsis(pillNode, label, context)
                    }
                }
            }
        }
    }
}
