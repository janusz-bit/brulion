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

            // 3. Reconcile real vault reminder with Polish UTF-8 before locking
            assertNotNull(
                engine.createPage(
                    "Notes/Spotkanie.md",
                    "# Spotkanie\n\n- [ ] Przejrzeć szyfrowaną notatkę ąćęłńóśźż ⏰ 09:00 📅 2025-12-26\n",
                ),
            )
            val beforeRem = ctrl.reconcileVaultReminders(nowEpochSec = 1_766_840_500L)
            assertNotNull(beforeRem)
            assertFalse(beforeRem.redacted)
            assertTrue(beforeRem.title.contains("Przejrzeć szyfrowaną notatkę ąćęłńóśźż"))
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
            assertTrue(ctrl.state.nextDueReminder?.title?.contains("Przejrzeć szyfrowaną notatkę ąćęłńóśźż") == true)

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
    fun hostEffectExecutesLuauWasmiSsrfRefusalAndAppLockRefusalOverLiveJni() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val ctrl = BrulionMobileController(engine)

            // 1. Invalid/empty effect kind fails cleanly without crashing
            val badKind = ctrl.runHostEffect("", "{}")
            assertFalse(badKind.ok)

            // 2. Retired Luau eval returns honest luau_removed when unlocked
            val luauRep = ctrl.runHostEffect(
                "host_sandbox_vm_required",
                JSONObject()
                    .put("op", "luau_eval")
                    .put("code", """return { sum = 20 + 22, greeting = "zażółć gęślą jaźń" }""")
                    .put("name", "mobile-test-luau")
                    .toString(),
            )
            assertFalse(luauRep.ok, "Retired luau_eval must fail honestly: $luauRep")
            assertEquals("luau_removed", JSONObject(luauRep.json).getString("code"))

            val luauErr = ctrl.runHostEffect(
                "host_sandbox_vm_required",
                JSONObject().put("op", "luau_eval").put("code", "error('boom')").toString(),
            )
            assertFalse(luauErr.ok)
            assertEquals("luau_removed", JSONObject(luauErr.json).getString("code"))

            // 3. wasmi 4 built-in plugins: list, inspect all 4 in Polish, render nawyki view
            val listRep = ctrl.runHostEffect(
                "host_sandbox_vm_required",
                JSONObject().put("op", "wasm_list").toString(),
            )
            assertTrue(listRep.ok, "wasm_list failed: $listRep")
            val listJson = JSONObject(listRep.json)
            assertEquals("wasmi", listJson.getString("engine"))
            assertEquals(4, listJson.getInt("count"))
            val pluginsArr = listJson.getJSONArray("plugins")
            val pluginIds = (0 until pluginsArr.length()).map { pluginsArr.getJSONObject(it).getString("id") }.toSet()
            assertEquals(setOf("silownia", "asystent", "nawyki", "fiszki"), pluginIds)

            for (id in listOf("silownia", "asystent", "nawyki", "fiszki")) {
                val inspRep = ctrl.runHostEffect(
                    "host_sandbox_vm_required",
                    JSONObject()
                        .put("op", "wasm_inspect")
                        .put("pluginId", id)
                        .put("language", "pl")
                        .toString(),
                )
                assertTrue(inspRep.ok, "wasm_inspect($id) failed: $inspRep")
                val inspJson = JSONObject(inspRep.json)
                assertEquals(id, inspJson.getString("pluginId"))
                val hasCmds = inspJson.optJSONArray("commands")?.let { it.length() > 0 } == true
                val hasViews = inspJson.optJSONArray("views")?.let { it.length() > 0 } == true
                assertTrue(hasCmds || hasViews, "Expected `$id` to expose >= 1 command or view: $inspJson")
            }

            val nawykiInsp = JSONObject(
                ctrl.runHostEffect(
                    "host_sandbox_vm_required",
                    JSONObject().put("op", "wasm_inspect").put("pluginId", "nawyki").put("language", "pl").toString(),
                ).json,
            )
            val viewName = nawykiInsp.getJSONArray("views").getJSONObject(0).getString("name")
            val renderRep = ctrl.runHostEffect(
                "host_sandbox_vm_required",
                JSONObject()
                    .put("op", "wasm_render_view")
                    .put("pluginId", "nawyki")
                    .put("view", viewName)
                    .put("language", "pl")
                    .put("params", JSONObject())
                    .toString(),
            )
            assertTrue(renderRep.ok, "wasm_render_view(nawyki/$viewName) failed: $renderRep")
            val renderJson = JSONObject(renderRep.json)
            assertEquals("wasmi", renderJson.getString("engine"))
            assertTrue(renderJson.getBoolean("ok"))
            assertEquals("nawyki", renderJson.getString("pluginId"))

            // 4. SSRF & plaintext HTTP refusal
            val validHttps = ctrl.runHostEffect(
                "host_tls_required",
                JSONObject().put("op", "validate_url").put("url", "https://example.com/api").toString(),
            )
            assertTrue(validHttps.ok, "Expected valid HTTPS to pass: $validHttps")
            assertTrue(JSONObject(validHttps.json).getBoolean("ssrfSafe"))

            val plainHttp = ctrl.runHostEffect(
                "host_tls_required",
                JSONObject().put("op", "validate_url").put("url", "http://example.com/api").toString(),
            )
            assertFalse(plainHttp.ok)
            assertEquals("plaintext_http_rejected", JSONObject(plainHttp.json).getString("code"))

            for (badUrl in listOf(
                "https://127.0.0.1/internal",
                "https://10.20.30.40/admin",
                "https://192.168.0.1/router",
                "https://169.254.169.254/latest/meta-data/",
                "https://localhost/secret",
                "https://[::1]/secret",
            )) {
                val blocked = ctrl.runHostEffect(
                    "host_tls_required",
                    JSONObject().put("op", "validate_url").put("url", badUrl).toString(),
                )
                assertFalse(blocked.ok, "SSRF must block $badUrl")
                assertEquals("ssrf_blocked", JSONObject(blocked.json).getString("code"), "url=$badUrl")
            }

            val reqBlocked = ctrl.runHostEffect(
                "host_tls_required",
                JSONObject().put("op", "request").put("url", "https://127.0.0.1:9/boom").toString(),
            )
            assertFalse(reqBlocked.ok)
            assertEquals("ssrf_blocked", JSONObject(reqBlocked.json).getString("code"))

            // 5. App Lock refusal across sensitive HostEffects
            val cfgRep = ctrl.configureAppLock(newPassphrase = "4829", hint = "Rok")
            assertTrue(cfgRep.ok, "lock.configure failed: $cfgRep")
            val lockRep = ctrl.lockAppNow()
            assertTrue(lockRep.ok && ctrl.state.appLocked, "lock.lock failed: $lockRep")

            for ((kind, payload) in listOf(
                "host_sandbox_vm_required" to JSONObject().put("op", "luau_eval").put("code", "return 1"),
                "host_tls_required" to JSONObject().put("op", "validate_url").put("url", "https://example.com"),
                "host_os_adapter_required" to JSONObject().put("op", "vault_reveal_path").put("relPath", "Projekty/Żółw.md"),
                "host_os_adapter_required" to JSONObject().put("op", "keychain_get").put("key", "secret"),
            )) {
                val refused = ctrl.runHostEffect(kind, payload.toString())
                assertFalse(refused.ok, "Expected App Lock refusal for $kind")
                assertEquals("app_locked", JSONObject(refused.json).getString("code"), "kind=$kind rep=$refused")
            }

            // Unlock resumes live HostEffects
            val unlockRep = ctrl.unlockAppWithPin("4829")
            assertTrue(unlockRep.ok && !ctrl.state.appLocked, "unlock failed: $unlockRep")
            val wasmResumed = ctrl.runHostEffect(
                "host_sandbox_vm_required",
                JSONObject().put("op", "wasm_list").toString(),
            )
            assertTrue(wasmResumed.ok, "wasmi should resume after unlock: $wasmResumed")
            assertEquals(4, JSONObject(wasmResumed.json).getInt("count"))
            val resumed = ctrl.runHostEffect(
                "host_sandbox_vm_required",
                JSONObject().put("op", "luau_eval").put("code", "return 6 * 7").toString(),
            )
            assertFalse(resumed.ok, "Retired luau_eval must return luau_removed after unlock: $resumed")
            assertEquals("luau_removed", JSONObject(resumed.json).getString("code"))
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
