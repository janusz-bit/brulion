package io.github.januszbit.brulion.mobile

import androidx.compose.runtime.Composable
import androidx.compose.ui.InternalComposeUiApi
import androidx.compose.ui.graphics.asComposeCanvas
import androidx.compose.ui.platform.PlatformContext
import androidx.compose.ui.scene.CanvasLayersComposeScene
import androidx.compose.ui.scene.ComposeSceneContext
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsOwner
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntSize
import org.jetbrains.skia.Surface
import org.json.JSONObject
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertTrue

class BrulionMobileJsonEscapingTest {

    private data class RecordedCall(
        val kind: String,
        val name: String,
        val payloadJson: String,
        val response: RpcResponse,
    )

    private class RecordingEngine(
        private val delegate: BrulionEngine,
    ) : BrulionEngine by delegate {
        val calls = mutableListOf<RecordedCall>()

        override fun hostCall(command: String, paramsJson: String): RpcResponse {
            val rep = delegate.hostCall(command, paramsJson)
            calls.add(RecordedCall("hostCall", command, paramsJson, rep))
            return rep
        }

        override fun callRpc(method: String, paramsJson: String): RpcResponse {
            val rep = delegate.callRpc(method, paramsJson)
            calls.add(RecordedCall("callRpc", method, paramsJson, rep))
            return rep
        }

        override fun uiAction(actionJson: String): RpcResponse {
            val rep = delegate.uiAction(actionJson)
            calls.add(RecordedCall("uiAction", "uiAction", actionJson, rep))
            return rep
        }
    }

    @OptIn(InternalComposeUiApi::class)
    private class SemanticsTestHarness(
        widthPx: Int,
        heightPx: Int,
        density: Float,
        content: @Composable () -> Unit,
    ) : AutoCloseable {
        private val owners = mutableListOf<SemanticsOwner>()
        private val surface = Surface.makeRasterN32Premul(widthPx, heightPx)
        private val platformContext = object : PlatformContext by PlatformContext.Empty {
            override val semanticsOwnerListener = object : PlatformContext.SemanticsOwnerListener {
                override fun onSemanticsOwnerAppended(semanticsOwner: SemanticsOwner) {
                    owners.add(semanticsOwner)
                }

                override fun onSemanticsOwnerRemoved(semanticsOwner: SemanticsOwner) {
                    owners.remove(semanticsOwner)
                }

                override fun onSemanticsChange(semanticsOwner: SemanticsOwner) = Unit
                override fun onLayoutChange(semanticsOwner: SemanticsOwner, semanticsNodeId: Int) = Unit
            }
        }
        private val sceneContext = object : ComposeSceneContext by ComposeSceneContext.Empty {
            override val platformContext: PlatformContext = this@SemanticsTestHarness.platformContext
        }
        private val scene = CanvasLayersComposeScene(
            density = Density(density),
            size = IntSize(widthPx, heightPx),
            composeSceneContext = sceneContext,
        ).also { it.setContent(content) }

        fun render() {
            scene.render(surface.canvas.asComposeCanvas(), System.nanoTime())
        }

        fun clickButtonByText(label: String) {
            render()
            val allNodes = mutableListOf<SemanticsNode>()
            for (owner in owners) {
                collectSemanticsNodes(owner.rootSemanticsNode, allNodes)
            }
            val target = allNodes.firstOrNull { node ->
                val texts = node.config.getOrNull(SemanticsProperties.Text)
                val hasLabel = texts?.any { it.text == label } == true
                val onClick = node.config.getOrNull(SemanticsActions.OnClick)
                hasLabel && onClick != null
            } ?: error(
                "Clickable node with text '$label' not found. Available texts: " +
                    allNodes.mapNotNull { it.config.getOrNull(SemanticsProperties.Text)?.joinToString("/") { t -> t.text } },
            )
            val invoked = target.config.getOrNull(SemanticsActions.OnClick)?.action?.invoke()
            assertEquals(true, invoked, "Clicking '$label' returned $invoked")
            render()
        }

        private fun collectSemanticsNodes(root: SemanticsNode, out: MutableList<SemanticsNode>) {
            out.add(root)
            for (child in root.children) {
                collectSemanticsNodes(child, out)
            }
        }

        override fun close() {
            scene.close()
            surface.close()
        }
    }

    private fun assertNoUnescapedControlChars(rawJson: String, context: String) {
        for (i in rawJson.indices) {
            val code = rawJson[i].code
            assertTrue(
                code >= 0x20,
                "$context: unescaped control character U+${code.toString(16).padStart(4, '0')} at index $i in JSON: $rawJson",
            )
        }
    }

    private fun parseStrictJsonObject(rawJson: String, expectedKeys: Set<String>, context: String): JSONObject {
        assertNoUnescapedControlChars(rawJson, context)
        val parsed = try {
            JSONObject(rawJson)
        } catch (e: Exception) {
            throw AssertionError("$context: malformed JSON payload: $rawJson", e)
        }
        assertEquals(
            expectedKeys,
            parsed.keySet(),
            "$context: unexpected JSON keys (possible injection) in payload: $rawJson",
        )
        return parsed
    }

    @Test
    fun brulionJsonEscapesAllRfc8259ControlCharsQuotesBackslashesAndPolishUnicode() {
        val allControls = buildString {
            for (code in 0x00..0x1F) {
                append(code.toChar())
            }
        }
        val sample = "Załączniki/Żółć ąćęłńóśźż \"test\" \\path\\to\\file $allControls foo\",\"page\":999,\"x\":\""
        val json = BrulionJson.objectOf(
            "path" to sample,
            "page" to 1,
            "flag" to true,
            "count" to 42L,
            "empty" to null,
        )
        val parsed = parseStrictJsonObject(
            rawJson = json,
            expectedKeys = setOf("path", "page", "flag", "count", "empty"),
            context = "BrulionJson.objectOf",
        )
        assertEquals(sample, parsed.getString("path"))
        assertEquals(1, parsed.getInt("page"))
        assertTrue(parsed.getBoolean("flag"))
        assertEquals(42L, parsed.getLong("count"))
        assertTrue(parsed.isNull("empty"))
    }

    @Test
    fun pdfDestinationViewEscapesPathAndBlocksParameterInjection() {
        val adversarialPaths = listOf(
            "foo\",\"page\":999,\"x\":\"",
            "Załączniki/Żółć \"test\".pdf",
            "Załączniki\\Podkatalog\\Żółć\t\"plik\"\nlinia2\rkoniec.pdf",
            "Załączniki/ctrl-\u0008-\u000C-\u0000-\u001B-ąćęłńóśźż.pdf",
        )

        JniBrulionEngine.openMemory(seedSample = true).use { live ->
            val engine = RecordingEngine(live)
            val ctrl = BrulionMobileController(engine, initialDestination = MobileDestination.Pdf)

            SemanticsTestHarness(
                widthPx = (412 * 1.5f).toInt(),
                heightPx = (915 * 1.5f).toInt(),
                density = 1.5f,
            ) {
                BrulionMobileApp(controller = ctrl)
            }.use { harness ->
                for (rawPath in adversarialPaths) {
                    ctrl.updatePdfViewerPath(rawPath)
                    val expectedPath = ctrl.state.pdfViewerPath
                    engine.calls.clear()

                    harness.clickButtonByText(BrulionMobileI18n.t(MobileLocale.En, "dest.pdf_render_action"))

                    val renderCall = engine.calls.lastOrNull { it.kind == "hostCall" && it.name == "pdf_render_page" }
                    assertNotNull(renderCall, "Expected pdf_render_page hostCall for path=$rawPath")

                    val parsed = parseStrictJsonObject(
                        rawJson = renderCall.payloadJson,
                        expectedKeys = setOf("path", "page"),
                        context = "pdf_render_page($rawPath)",
                    )
                    assertEquals(expectedPath, parsed.getString("path"), "Round-tripped path mismatch")
                    assertEquals(1, parsed.getInt("page"), "Injected page parameter must not override page=1")
                    assertFalse(
                        renderCall.response.json.contains("invalid_params") ||
                            renderCall.response.json.contains("Malformed JSON params payload"),
                        "Blood rejected pdf_render_page payload as malformed JSON: ${renderCall.response}",
                    )
                    assertEquals(
                        HostStatusKind.HostRuntimeRequired,
                        ctrl.state.hostStatusBanner?.kind,
                        "Expected HostRuntimeRequired (not malformed JSON error) for path=$rawPath, got: ${ctrl.state.hostStatusBanner} / ${renderCall.response}",
                    )

                    // Also exercise "Inspect PDF" (`pdf_inspect`) for the same adversarial path.
                    engine.calls.clear()
                    harness.clickButtonByText("Inspect PDF")
                    val inspectCall = engine.calls.lastOrNull { it.kind == "hostCall" && it.name == "pdf_inspect" }
                    assertNotNull(inspectCall, "Expected pdf_inspect hostCall for path=$rawPath")
                    val inspectParsed = parseStrictJsonObject(
                        rawJson = inspectCall.payloadJson,
                        expectedKeys = setOf("path"),
                        context = "pdf_inspect($rawPath)",
                    )
                    assertEquals(expectedPath, inspectParsed.getString("path"))
                    assertTrue(
                        inspectCall.response.ok,
                        "Blood pdf_inspect failed for escaped path=$rawPath: ${inspectCall.response}",
                    )
                }

                // Direct controller call with untrimmed leading/trailing control characters and custom page.
                val rawEdge = "\n\tZałączniki/Żółć \"test\"\\a.pdf\r\n"
                engine.calls.clear()
                ctrl.renderPdfPage(path = rawEdge, page = 3)
                val directCall = engine.calls.lastOrNull { it.kind == "hostCall" && it.name == "pdf_render_page" }
                assertNotNull(directCall)
                val directParsed = parseStrictJsonObject(
                    directCall.payloadJson,
                    setOf("path", "page"),
                    "renderPdfPage(direct)",
                )
                assertEquals(rawEdge, directParsed.getString("path"))
                assertEquals(3, directParsed.getInt("page"))
                assertEquals(HostStatusKind.HostRuntimeRequired, ctrl.state.hostStatusBanner?.kind)
            }
        }
    }

    @Test
    fun webViewerDestinationViewEscapesUrlAndBlocksParameterInjection() {
        val adversarialUrls = listOf(
            "https://example.org\",\"extra\":\"injected",
            "https://example.org\",\"page\":999,\"x\":\"",
            "https://example.org/?q=\"żółć\"&a=\\b",
            "https://example.org/?q=\"ąćęłńóśźż\"&a=\b&f=\u000C&n=\n&r=\r&t=\t&z=\u0000",
            "https://example.org/ścieżka\\żółć/\"cytat\"",
        )

        JniBrulionEngine.openMemory(seedSample = true).use { live ->
            val engine = RecordingEngine(live)
            val ctrl = BrulionMobileController(engine, initialDestination = MobileDestination.WebViewer)

            SemanticsTestHarness(
                widthPx = (412 * 1.5f).toInt(),
                heightPx = (915 * 1.5f).toInt(),
                density = 1.5f,
            ) {
                BrulionMobileApp(controller = ctrl)
            }.use { harness ->
                for (rawUrl in adversarialUrls) {
                    ctrl.updateWebViewerUrl(rawUrl)
                    val expectedUrl = ctrl.state.webViewerUrl
                    engine.calls.clear()

                    harness.clickButtonByText(BrulionMobileI18n.t(MobileLocale.En, "dest.web_check"))

                    val downloadCall = engine.calls.lastOrNull { it.kind == "hostCall" && it.name == "webpicture_download" }
                    assertNotNull(downloadCall, "Expected webpicture_download hostCall for url=$rawUrl")

                    val parsed = parseStrictJsonObject(
                        rawJson = downloadCall.payloadJson,
                        expectedKeys = setOf("url"),
                        context = "webpicture_download($rawUrl)",
                    )
                    assertEquals(expectedUrl, parsed.getString("url"), "Round-tripped URL mismatch")
                    assertFalse(
                        downloadCall.response.json.contains("invalid_params") ||
                            downloadCall.response.json.contains("Malformed JSON params payload"),
                        "Blood rejected webpicture_download payload as malformed JSON: ${downloadCall.response}",
                    )
                    assertEquals(
                        HostStatusKind.HostTlsRequired,
                        ctrl.state.hostStatusBanner?.kind,
                        "Expected HostTlsRequired (not malformed JSON error) for url=$rawUrl, got: ${ctrl.state.hostStatusBanner} / ${downloadCall.response}",
                    )
                }

                // Direct controller call with untrimmed control chars.
                val rawEdgeUrl = "\thttps://example.org/?q=\"żółć\"&a=\\b\n"
                engine.calls.clear()
                ctrl.checkWebViewerUrl(url = rawEdgeUrl)
                val directCall = engine.calls.lastOrNull { it.kind == "hostCall" && it.name == "webpicture_download" }
                assertNotNull(directCall)
                val directParsed = parseStrictJsonObject(
                    directCall.payloadJson,
                    setOf("url"),
                    "checkWebViewerUrl(direct)",
                )
                assertEquals(rawEdgeUrl, directParsed.getString("url"))
                assertEquals(HostStatusKind.HostTlsRequired, ctrl.state.hostStatusBanner?.kind)
            }
        }
    }

    @Test
    fun controllerPayloadsEscapeQuotesBackslashesControlCharsAndPolishDiacritics() {
        val tricky = "Żółć \"cytat\" \\a\\b \b\u000C\n\r\t\u0000\u001B\",\"injected\":true,\"x\":\""

        JniBrulionEngine.openMemory(seedSample = true).use { live ->
            val engine = RecordingEngine(live)
            val ctrl = BrulionMobileController(engine)

            // 1. diag_log_event
            engine.calls.clear()
            ctrl.logDiagnosticEvent(level = "info", source = "src\"\\$tricky", message = tricky)
            val logCall = engine.calls.firstOrNull { it.kind == "hostCall" && it.name == "diag_log_event" }
            assertNotNull(logCall)
            val logParsed = parseStrictJsonObject(
                logCall.payloadJson,
                setOf("level", "source", "message"),
                "diag_log_event",
            )
            assertEquals("info", logParsed.getString("level"))
            assertEquals("src\"\\$tricky", logParsed.getString("source"))
            assertEquals(tricky, logParsed.getString("message"))
            assertTrue(logCall.response.ok, "Blood diag_log_event rejected payload: ${logCall.response}")

            // 2. agent_stream_start & agent_stream_finish
            engine.calls.clear()
            ctrl.startOrQueueAgentPrompt(tricky)
            val startCall = engine.calls.lastOrNull { it.kind == "uiAction" }
            assertNotNull(startCall)
            val startParsed = parseStrictJsonObject(
                startCall.payloadJson,
                setOf("action", "thread_id", "prompt"),
                "agent_stream_start",
            )
            assertEquals("agent_stream_start", startParsed.getString("action"))
            assertEquals(tricky.trim(), startParsed.getString("prompt"))
            assertTrue(startCall.response.ok, "Blood agent_stream_start rejected payload: ${startCall.response}")

            engine.calls.clear()
            ctrl.finishAgentTurn(error = tricky)
            val finishCall = engine.calls.lastOrNull { it.kind == "uiAction" }
            assertNotNull(finishCall)
            val finishParsed = parseStrictJsonObject(
                finishCall.payloadJson,
                setOf("action", "thread_id", "error"),
                "agent_stream_finish",
            )
            assertEquals(tricky, finishParsed.getString("error"))
            assertTrue(finishCall.response.ok, "Blood agent_stream_finish rejected payload: ${finishCall.response}")

            // 3. window_hold & window_release
            engine.calls.clear()
            ctrl.syncWindowHold(windowId = tricky, reason = tricky, dirtyPath = tricky)
            val holdCall = engine.calls.lastOrNull { it.kind == "uiAction" }
            assertNotNull(holdCall)
            val holdParsed = parseStrictJsonObject(
                holdCall.payloadJson,
                setOf("action", "window_id", "reason", "dirty_path"),
                "window_hold",
            )
            assertEquals(tricky, holdParsed.getString("window_id"))
            assertEquals(tricky, holdParsed.getString("reason"))
            assertEquals(tricky, holdParsed.getString("dirty_path"))
            assertTrue(holdCall.response.ok, "Blood window_hold rejected payload: ${holdCall.response}")

            engine.calls.clear()
            ctrl.releaseWindowHold(windowId = tricky)
            val releaseCall = engine.calls.lastOrNull { it.kind == "uiAction" }
            assertNotNull(releaseCall)
            val releaseParsed = parseStrictJsonObject(
                releaseCall.payloadJson,
                setOf("action", "window_id"),
                "window_release",
            )
            assertEquals(tricky, releaseParsed.getString("window_id"))
            assertTrue(releaseCall.response.ok, "Blood window_release rejected payload: ${releaseCall.response}")

            // 4. pdf_inspect via refreshDestinationData(MobileDestination.Pdf)
            engine.calls.clear()
            ctrl.updatePdfViewerPath(tricky)
            ctrl.refreshDestinationData(MobileDestination.Pdf)
            val pdfCall = engine.calls.lastOrNull { it.kind == "hostCall" && it.name == "pdf_inspect" }
            assertNotNull(pdfCall)
            val pdfParsed = parseStrictJsonObject(pdfCall.payloadJson, setOf("path"), "pdf_inspect(ctrl)")
            assertEquals(ctrl.state.pdfViewerPath, pdfParsed.getString("path"))
            assertTrue(pdfCall.response.ok, "Blood pdf_inspect rejected payload: ${pdfCall.response}")

            // 5. drawing.save with adversarial drawing path
            engine.calls.clear()
            ctrl.addDrawingStroke(listOf(DrawingPoint(10f, 10f), DrawingPoint(20f, 20f)))
            ctrl.saveDrawingToVault(name = "$tricky.drawing.json")
            val drawCall = engine.calls.firstOrNull { it.kind == "callRpc" && it.name == "drawing.save" }
            assertNotNull(drawCall)
            val drawParsed = parseStrictJsonObject(drawCall.payloadJson, setOf("path", "doc"), "drawing.save")
            assertEquals("$tricky.drawing.json", drawParsed.getString("path"))

            // 6. Audited Rust lock.* & encryption.* RPC payloads
            engine.calls.clear()
            ctrl.configureAppLock(newPassphrase = tricky, hint = tricky)
            val cfgCall = engine.calls.firstOrNull { it.kind == "callRpc" && it.name == "lock.configure" }
            assertNotNull(cfgCall)
            val cfgParsed = parseStrictJsonObject(cfgCall.payloadJson, setOf("newPassphrase", "hint"), "lock.configure")
            assertEquals(tricky, cfgParsed.getString("newPassphrase"))
            assertEquals(tricky, cfgParsed.getString("hint"))

            engine.calls.clear()
            ctrl.unlockAppWithPin(passphrase = tricky)
            val unlockCall = engine.calls.firstOrNull { it.kind == "callRpc" && it.name == "lock.unlock" }
            assertNotNull(unlockCall)
            val unlockParsed = parseStrictJsonObject(unlockCall.payloadJson, setOf("passphrase"), "lock.unlock")
            assertEquals(tricky, unlockParsed.getString("passphrase"))

            engine.calls.clear()
            ctrl.refreshEncryptionStatus(pageId = tricky)
            val encStatusCall = engine.calls.firstOrNull { it.kind == "callRpc" && it.name == "encryption.status" }
            assertNotNull(encStatusCall)
            val encStatusParsed = parseStrictJsonObject(encStatusCall.payloadJson, setOf("pageId"), "encryption.status")
            assertEquals(tricky, encStatusParsed.getString("pageId"))

            engine.calls.clear()
            ctrl.unlockActiveNote(password = tricky, pageId = tricky)
            val encUnlockCall = engine.calls.firstOrNull { it.kind == "callRpc" && it.name == "encryption.unlockNote" }
            assertNotNull(encUnlockCall)
            val encUnlockParsed = parseStrictJsonObject(
                encUnlockCall.payloadJson,
                setOf("pageId", "password"),
                "encryption.unlockNote",
            )
            assertEquals(tricky, encUnlockParsed.getString("pageId"))
            assertEquals(tricky, encUnlockParsed.getString("password"))

            engine.calls.clear()
            ctrl.lockActiveNote(pageId = tricky)
            val encLockCall = engine.calls.firstOrNull { it.kind == "callRpc" && it.name == "encryption.lockNote" }
            assertNotNull(encLockCall)
            val encLockParsed = parseStrictJsonObject(encLockCall.payloadJson, setOf("pageId"), "encryption.lockNote")
            assertEquals(tricky, encLockParsed.getString("pageId"))
        }
    }
}
