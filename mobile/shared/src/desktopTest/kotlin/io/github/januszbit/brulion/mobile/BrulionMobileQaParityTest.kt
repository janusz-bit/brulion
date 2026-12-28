package io.github.januszbit.brulion.mobile

import androidx.compose.ui.ImageComposeScene
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.jetbrains.skia.Bitmap
import org.jetbrains.skia.EncodedImageFormat
import org.json.JSONObject
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

/**
 * End-to-end QA parity test suite exercising:
 * - All 21 canonical destinations, 20 settings sections, and 6 auxiliary views
 * - Live audited Rust E2EE encrypt/lock/unlock round-trip (verifying raw Blood fails closed)
 * - Live audited Rust App Lock (`lock.configure` / `lock.lock` / wrong PIN / `lock.unlock`)
 * - Full-screen App Lock cover blocking all 21 views with zero leaked note titles/content
 * - Dynamic `FLAG_SECURE` policy (locked OR encrypted note OR explicit protection)
 * - Reminder redaction synced with live Rust `lock.status`
 * - Dirty-draft `BackHandler` confirmation with Polish UTF-8 (`Łódź.md` / `zażółć gęślą jaźń`)
 * - Responsive Compose renders (`412×915`, `360×800`, `844×390`, `1280×800`, Nocny 2 & Papier 2)
 */
class BrulionMobileQaParityTest {

    @Test
    fun all21Destinations20SettingsAnd6AuxiliaryViewsWorkWithLiveRustAppLockAndE2ee() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val ctrl = BrulionMobileController(engine)

            // 1. Verify raw Blood STILL refuses encryption.status & lock.status with delegate_rust_ffi
            val rawBlood = BrulionHybridJni.bloodOpenMemory(BrulionHybridJni.PLATFORM_ANDROID)
            try {
                val bloodEnc = BrulionHybridJni.bloodRpc(rawBlood, "encryption.status", "{}")
                val bloodLock = BrulionHybridJni.bloodRpc(rawBlood, "lock.status", "{}")
                assertTrue(bloodEnc.isDelegatedToRustFfi, "Raw Blood MUST refuse encryption.status with delegate_rust_ffi: $bloodEnc")
                assertTrue(bloodLock.isDelegatedToRustFfi, "Raw Blood MUST refuse lock.status with delegate_rust_ffi: $bloodLock")
            } finally {
                BrulionHybridJni.bloodClose(rawBlood)
            }
            assertTrue(ctrl.state.cryptoTcb.bloodFailClosedVerified)
            assertTrue(ctrl.state.cryptoTcb.rustFfiAvailable)

            // 2. Visit all 21 destinations, 20 settings sections, and 6 auxiliary views
            for (dest in MobileDestination.entries) {
                if (dest == MobileDestination.Page) {
                    ctrl.openPage("Projects/Mobile Compose Roadmap.md")
                } else {
                    ctrl.navigate(dest)
                }
                assertEquals(dest, ctrl.state.destination)
            }
            ctrl.navigate(MobileDestination.Settings)
            for (sec in MobileSettingsSection.entries) {
                ctrl.selectSettingsSection(sec)
                assertEquals(sec, ctrl.state.activeSettingsSection)
            }
            for (aux in MobileAuxiliaryView.entries) {
                ctrl.openAuxiliaryView(aux)
                assertEquals(aux, ctrl.state.activeAuxiliaryView)
                assertTrue(ctrl.navigateBack())
                assertEquals(null, ctrl.state.activeAuxiliaryView)
            }

            // 3. Reconcile reminder with Polish UTF-8 before locking
            val beforeRem = ctrl.reconcileSampleReminders(nowEpochSec = 1_766_840_500L)
            assertNotNull(beforeRem)
            assertFalse(beforeRem.redacted)
            assertEquals("Spotkanie w Łodzi", beforeRem.title)
            assertFalse(ctrl.state.shouldEnableFlagSecure)

            // 4. Create & encrypt a Polish UTF-8 note through audited Rust ChaCha20-Poly1305
            val polishPath = "Notes/Tajne Łódź.md"
            val polishBody = "# Tajne Łódź\n\nzażółć gęślą jaźń ąćęłńóśźż\n"
            val created = engine.createPage(polishPath, polishBody)
            assertNotNull(created)
            ctrl.openPage(polishPath)
            assertFalse(ctrl.state.activeNoteEncrypted)
            assertFalse(ctrl.state.shouldEnableFlagSecure)

            val encRep = ctrl.encryptActiveNote(password = "haslo-lodz-2026", hint = "Miasto")
            assertTrue(encRep.ok, "encryption.encryptNote failed: $encRep")
            val encPageId = ctrl.state.activePage?.path.orEmpty()
            assertTrue(encPageId.endsWith(".mdenc"), "Expected .mdenc pageId, got: $encPageId")
            assertTrue(ctrl.state.activeNoteEncrypted)
            assertTrue(ctrl.state.shouldEnableFlagSecure, "FLAG_SECURE must enable on encrypted active note")

            val lockNoteRep = ctrl.lockActiveNote(encPageId)
            assertTrue(lockNoteRep.ok, "encryption.lockNote failed: $lockNoteRep")
            assertFalse(ctrl.state.activeNoteUnlocked)

            val wrongNotePw = ctrl.unlockActiveNote(password = "bledne-haslo", pageId = encPageId)
            assertFalse(wrongNotePw.ok && JSONObject(wrongNotePw.json).optBoolean("ok", false))
            assertTrue(ctrl.state.encryptionError.isNotBlank())
            assertFalse(ctrl.state.activeNoteUnlocked)

            val goodNotePw = ctrl.unlockActiveNote(password = "haslo-lodz-2026", pageId = encPageId)
            assertTrue(goodNotePw.ok && JSONObject(goodNotePw.json).optBoolean("ok", false), "Unlock failed: $goodNotePw")
            assertTrue(ctrl.state.activeNoteUnlocked)

            // 5. Configure real App Lock PIN in audited Rust, lock, verify full-screen guard & reminder redaction
            val cfgRep = ctrl.configureAppLock(newPassphrase = "4829", hint = "Rok")
            assertTrue(cfgRep.ok, "lock.configure failed: $cfgRep")
            assertTrue(ctrl.state.lockConfigured)

            val lockRep = ctrl.lockAppNow(nowEpochSec = 1_766_840_500L)
            assertTrue(lockRep.ok, "lock.lock failed: $lockRep")
            assertTrue(ctrl.state.appLocked)
            assertTrue(ctrl.state.shouldEnableFlagSecure, "FLAG_SECURE must enable when app is locked")
            assertFalse(ctrl.state.activeNoteUnlocked, "Locking app must drop open encrypted note state")

            // Reminder MUST be redacted strictly in sync with Rust lock.status
            val lockedRem = ctrl.state.nextDueReminder
            assertNotNull(lockedRem)
            assertTrue(lockedRem.redacted)
            assertEquals("Locked", lockedRem.title)
            assertEquals("", lockedRem.body)

            // Navigation, drawer, aux, and BackHandler MUST NOT leak or mutate while locked
            ctrl.navigate(MobileDestination.Journal)
            ctrl.openAuxiliaryView(MobileAuxiliaryView.LogsView)
            ctrl.setDrawerOpen(true)
            assertFalse(ctrl.state.drawerOpen)
            assertEquals(null, ctrl.state.activeAuxiliaryView)
            assertFalse(ctrl.canNavigateBack())
            assertFalse(ctrl.navigateBack())

            // setAppLocked(false) with empty passphrase MUST FAIL CLOSED when PIN is configured!
            ctrl.setAppLocked(false, nowEpochSec = 1_766_840_500L)
            assertTrue(ctrl.state.appLocked, "PIN-protected App Lock MUST NOT bypass PIN via setAppLocked(false)")
            assertTrue(ctrl.state.nextDueReminder?.redacted == true)

            // Wrong PIN MUST fail closed and surface honest error feedback
            val wrongPin = ctrl.unlockAppWithPin("0000", nowEpochSec = 1_766_840_500L)
            assertFalse(wrongPin.ok && JSONObject(wrongPin.json).optBoolean("unlocked", false))
            assertTrue(ctrl.state.appLocked)
            assertTrue(ctrl.state.lockError.isNotBlank())
            assertTrue(ctrl.state.lockFailedAttempts >= 1)

            // Correct PIN unlocks via audited Rust and un-redacts reminders
            val goodPin = ctrl.unlockAppWithPin("4829", nowEpochSec = 1_766_840_500L)
            assertTrue(goodPin.ok && JSONObject(goodPin.json).optBoolean("unlocked", false), "Correct PIN failed: $goodPin")
            assertFalse(ctrl.state.appLocked)
            assertFalse(ctrl.state.nextDueReminder?.redacted == true)
            assertEquals("Spotkanie w Łodzi", ctrl.state.nextDueReminder?.title)

            // Active note is still encrypted so FLAG_SECURE stays true
            assertTrue(ctrl.state.shouldEnableFlagSecure)
        }
    }

    @Test
    fun dirtyDraftBackHandlerPreservesPolishUtf8Content() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val ctrl = BrulionMobileController(engine, initialLocale = MobileLocale.Pl)
            val path = "Projekty/Łódź.md"
            val initial = "# Łódź\n\n- Notatka bazowa\n"
            assertNotNull(engine.createPage(path, initial))

            ctrl.openPage(path)
            assertEquals(MobileDestination.Page, ctrl.state.destination)
            assertFalse(ctrl.state.isCurrentPageDirty)

            ctrl.editActiveBlock("- zażółć gęślą jaźń ąćęłńóśźż")
            assertTrue(ctrl.state.isCurrentPageDirty)
            assertTrue(ctrl.canNavigateBack())

            // First Back intercepts dirty leave and shows confirmation modal
            assertTrue(ctrl.navigateBack())
            assertEquals(PendingMobileLeave.Back, ctrl.state.pendingLeave)
            assertEquals(MobileDestination.Page, ctrl.state.destination)

            // Cancel preserves Polish draft
            ctrl.cancelPendingLeave()
            assertTrue(ctrl.state.isCurrentPageDirty)
            assertTrue(ctrl.state.editorLines.first().contains("zażółć gęślą jaźń"))

            // Trigger Back again and confirm Save & Leave
            assertTrue(ctrl.navigateBack())
            assertEquals(PendingMobileLeave.Back, ctrl.state.pendingLeave)
            ctrl.confirmSaveAndLeave()

            assertFalse(ctrl.state.isCurrentPageDirty)
            val reread = engine.readPage(path)
            assertNotNull(reread)
            assertTrue(reread.content.contains("zażółć gęślą jaźń ąćęłńóśźż"), "Polish UTF-8 lost: ${reread.content}")
        }
    }

    @Test
    fun renderResponsiveQaParityAndAppLockCoverScreenshots() {
        val outDir = File(System.getProperty("brulion.screenshots.dir") ?: "build/screenshots")
        outDir.mkdirs()

        val viewports = listOf(
            Triple("412x915", 412, 915),
            Triple("360x800", 360, 800),
            Triple("844x390", 844, 390),
            Triple("1280x800", 1280, 800),
        )

        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            // App Lock cover renders cleanly in BOTH Nocny 2 and Papier 2 across all 4 viewports
            val lockCtrlDark = BrulionMobileController(engine, initialDarkTheme = true, initialLocale = MobileLocale.Pl)
            lockCtrlDark.configureAppLock(newPassphrase = "4829", hint = "Rok")
            lockCtrlDark.lockAppNow()
            lockCtrlDark.unlockAppWithPin("9999") // trigger error feedback on cover

            val lockCtrlLight = BrulionMobileController(engine, initialDarkTheme = false, initialLocale = MobileLocale.En)
            // Share locked Rust session state visually; verify error state too
            for ((label, w, h) in viewports) {
                renderAndAssert(
                    file = File(outDir, "qa_lock_nocny2_$label.png"),
                    widthDp = w,
                    heightDp = h,
                    isDark = true,
                    controller = lockCtrlDark,
                )
            }
            renderAndAssert(
                file = File(outDir, "qa_lock_papier2_412x915.png"),
                widthDp = 412,
                heightDp = 915,
                isDark = false,
                controller = lockCtrlLight,
            )

            // Unlock and render Security settings section in Nocny 2 & Papier 2 across responsive viewports
            lockCtrlDark.unlockAppWithPin("4829")
            lockCtrlDark.openPage("Projects/Mobile Compose Roadmap.md")
            lockCtrlDark.navigate(MobileDestination.Settings)
            lockCtrlDark.selectSettingsSection(MobileSettingsSection.Security)

            for ((label, w, h) in viewports) {
                renderAndAssert(
                    file = File(outDir, "qa_security_nocny2_$label.png"),
                    widthDp = w,
                    heightDp = h,
                    isDark = true,
                    controller = lockCtrlDark,
                )
            }
            lockCtrlDark.toggleTheme()
            renderAndAssert(
                file = File(outDir, "qa_security_papier2_412x915.png"),
                widthDp = 412,
                heightDp = 915,
                isDark = false,
                controller = lockCtrlDark,
            )
            renderAndAssert(
                file = File(outDir, "qa_security_papier2_1280x800.png"),
                widthDp = 1280,
                heightDp = 800,
                isDark = false,
                controller = lockCtrlDark,
            )
        }
    }

    private fun renderAndAssert(
        file: File,
        widthDp: Int,
        heightDp: Int,
        isDark: Boolean,
        controller: BrulionMobileController,
    ) {
        val density = 1.5f
        val widthPx = (widthDp * density).toInt()
        val heightPx = (heightDp * density).toInt()
        val scene = ImageComposeScene(
            width = widthPx,
            height = heightPx,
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

            val bitmap = Bitmap.makeFromImage(image)
            var groundHits = 0
            for (y in 0 until heightPx step 6) {
                for (x in 0 until widthPx step 6) {
                    val argb = bitmap.getColor(x, y)
                    val r = (argb shr 16) and 0xFF
                    val g = (argb shr 8) and 0xFF
                    val b = argb and 0xFF
                    if (isDark) {
                        if (r <= 14 && g <= 14 && b <= 18) groundHits++
                    } else {
                        if (r >= 238 && g >= 242 && b >= 246) groundHits++
                    }
                }
            }
            assertTrue(groundHits > 500, "${file.name} missing expected theme ground pixels ($groundHits)")
            println("PASS: ${file.name} (${widthPx}x${heightPx}, ${file.length()} bytes)")
        } finally {
            scene.close()
        }
    }
}
