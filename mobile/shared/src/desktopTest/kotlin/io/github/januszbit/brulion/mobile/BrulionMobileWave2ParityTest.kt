package io.github.januszbit.brulion.mobile

import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * Android Jetpack Compose Wave 2 parity tests:
 * 1. Interactive Canvas & Graph (pan/zoom/reset, NaN/Inf guards, hit-test, add/move/delete,
 *    URL/path safety, live `canvas.save` preserving dirty flag on failed save).
 * 2. Declarative Extension ViewTree renderer (bounded decoder: MaxDepth=16, MaxNodes=512,
 *    MaxChildrenPerNode=128; plugin-sdk ViewTree & Blood ExtensionViewResult; unsafe schemes &
 *    path traversal rejected; real Blood RPCs `extensions.sandboxRenderView` &
 *    `extensions.runCommand` — NEVER nonexistent `extensions.invokeAction`).
 * 3. Excalidraw-compatible vector DrawingBoard (select, pen, rect, ellipse, arrow, text,
 *    Nocny 2 / Papier 2 swatches, bounded undo/redo stack, lossless `.drawing.json` v1 &
 *    Excalidraw v2 round-trip preserving Polish UTF-8 `ąćęłńóśźż`, `drawing.save` &
 *    `drawing.importExcalidraw`).
 * 4. Code mode git-diff viewer (unified diff parser, multi-file, hunks, line numbers, CRLF,
 *    JSON envelope unwrap, Polish UTF-8, honest empty state) & host-wired PTY panel
 *    (`host_pty_required` with honest EN/PL/DE fail-closed errors).
 * 5. Full App Lock scrubbing of ALL Wave 2 state, forbidden Android manifest permission check,
 *    EN/PL/DE localization parity, and Compose UI rendering with zero raw JSON leaks.
 */
@OptIn(ExperimentalTestApi::class)
class BrulionMobileWave2ParityTest {

    private data class RecordedCall(val kind: String, val name: String, val payload: String)

    private class FakeWave2Engine(
        override val todayIso: String = "2026-12-29",
    ) : BrulionEngine {
        val calls = mutableListOf<RecordedCall>()
        var locked: Boolean = false
        var canvasSaveResponse: RpcResponse = RpcResponse(true, """{"ok":true,"path":"Tablice/Architektura.canvas","node_count":2,"edge_count":1}""")
        var canvasReadJson: String = """
            {
              "nodes": [
                {"id": "n1", "type": "text", "x": 10, "y": 20, "width": 180, "height": 80, "text": "Plan Łódź ąćęłńóśźż"},
                {"id": "n2", "type": "file", "x": 240, "y": 20, "width": 180, "height": 80, "file": "Notes/Cel.md"}
              ],
              "edges": [
                {"id": "e1", "fromNode": "n1", "toNode": "n2", "label": "zależność"}
              ]
            }
        """.trimIndent()
        var graphDataJson: String = """
            {
              "nodes": [
                {"id": "Notes/Cel.md", "title": "Cel Łódź", "degree": 3},
                {"id": "Notes/Plan.md", "title": "Plan", "degree": 2}
              ],
              "edges": [
                {"source": "Notes/Cel.md", "target": "Notes/Plan.md"}
              ]
            }
        """.trimIndent()
        var sandboxRenderViewResponse: RpcResponse = RpcResponse(
            true,
            """
            {
              "ext_id": "nawyki",
              "view_id": "overview",
              "title": "Nawyki Łódź",
              "stats": [{"label": "Seria", "value": "14"}],
              "rows": ["Bieganie ąćęłńóśźż", "Czytanie"]
            }
            """.trimIndent(),
        )
        var runCommandResponse: RpcResponse = RpcResponse(true, """{"ok":true,"message":"Wykonano pomyślnie"}""")
        var drawingSaveResponse: RpcResponse = RpcResponse(true, """{"ok":true,"path":"Szkic.drawing.json","element_count":4}""")
        var importExcalidrawResponse: RpcResponse = RpcResponse(true, "{}")
        var ptyEffectResponse: RpcResponse = RpcResponse(
            false,
            """{"ok":false,"route":"HostRuntimeRequired","code":"host_pty_required","error_code":"host_pty_required","message":"PTY requires host runtime"}""",
            "PTY requires host runtime",
        )
        var ptyEffectHandler: ((String) -> RpcResponse)? = null

        val pages = linkedMapOf(
            "Notes/Cel.md" to "# Cel Łódź\n\n- Opis ąćęłńóśźż\n",
            "Notes/Plan.md" to "# Plan\n\n- [[Cel Łódź]]\n",
        )

        override fun callRpc(method: String, paramsJson: String): RpcResponse {
            calls.add(RecordedCall("rpc", method, paramsJson))
            return when (method) {
                "canvas.list" -> RpcResponse(true, """["Tablice/Architektura.canvas"]""")
                "canvas.read" -> RpcResponse(true, canvasReadJson)
                "canvas.save" -> canvasSaveResponse
                "graph.data" -> RpcResponse(true, graphDataJson)
                "extensions.list" -> RpcResponse(
                    true,
                    """[{"id":"nawyki","name":"Nawyki","description":"Tracker","kind":"WasmPlugin","enabled":true,"approved":true}]""",
                )
                "extensions.sandboxRenderView" -> sandboxRenderViewResponse
                "extensions.runCommand" -> runCommandResponse
                "drawing.save" -> drawingSaveResponse
                "drawing.importExcalidraw" -> importExcalidrawResponse
                "lock.status" -> RpcResponse(true, """{"locked":$locked,"pinConfigured":false,"enabled":false,"hint":"","failedAttempts":0,"retryAfterMs":0,"keyringCount":0}""")
                "lock.lock" -> {
                    locked = true
                    RpcResponse(true, """{"locked":true}""")
                }
                else -> RpcResponse(true, "{}")
            }
        }

        override fun hostCall(command: String, paramsJson: String): RpcResponse {
            calls.add(RecordedCall("hostCall", command, paramsJson))
            return when (command) {
                "code_threads_list" -> RpcResponse(true, """[]""")
                "code_projects_list" -> RpcResponse(true, """[]""")
                else -> RpcResponse(true, "{}")
            }
        }

        override fun hostEffect(effectKind: String, payloadJson: String): RpcResponse {
            calls.add(RecordedCall("hostEffect", effectKind, payloadJson))
            return ptyEffectHandler?.invoke(payloadJson) ?: ptyEffectResponse
        }

        override fun uiAction(actionJson: String): RpcResponse =
            RpcResponse(true, """{"ok":true,"action":"reminders_next_due","result_json":"null"}""")

        override fun uiState(): String = """{"window_hold_count":0}"""
        override fun i18nTranslate(locale: String, key: String, count: Long?): String = key
        override fun listPages(): List<PageMeta> = pages.entries.map { (p, content) ->
            val title = content.lineSequence().firstOrNull { it.startsWith("# ") }?.removePrefix("# ")?.trim().orEmpty()
            PageMeta(p, title, "Notes", false, emptyList(), 5, 0, 1)
        }
        override fun listJournalDays(): List<JournalDayCard> = emptyList()
        override fun readPage(path: String): PageDetail? {
            val content = pages[path] ?: return null
            val title = content.lineSequence().firstOrNull { it.startsWith("# ") }?.removePrefix("# ")?.trim().orEmpty()
            return PageDetail(path, title, content, false, emptyList(), 1, 0)
        }
        override fun writePage(path: String, content: String): PageDetail? = readPage(path)
        override fun createPage(path: String, content: String): PageDetail? = readPage(path)
        override fun captureJournal(text: String): Boolean = true
        override fun pageOutline(path: String): List<OutlineHeading> = emptyList()
        override fun pageBacklinks(path: String): Pair<List<String>, List<String>> = emptyList<String>() to emptyList()
        override fun listTasks(): List<TaskItem> = emptyList()
        override fun toggleTask(path: String, lineIdx: Int): Boolean = true
        override fun search(query: String): List<SearchHit> = emptyList()
        override fun verifyCryptoTcb(): CryptoTcbReport = CryptoTcbReport(true, true, "0.58.0", "0.58.0", "OK", "Verified")
        override fun persistenceRev(): Long = 1L
        override fun close() {}
    }

    private fun collectAllTexts(root: SemanticsNode): List<String> {
        val out = mutableListOf<String>()
        fun walk(node: SemanticsNode) {
            node.config.getOrNull(SemanticsProperties.Text)?.forEach { out.add(it.text) }
            node.config.getOrNull(SemanticsProperties.EditableText)?.let { out.add(it.text) }
            node.config.getOrNull(SemanticsProperties.ContentDescription)?.forEach { out.add(it) }
            node.children.forEach(::walk)
        }
        walk(root)
        return out
    }

    private fun assertNoRawJsonDump(texts: List<String>, screen: String) {
        val raw = texts.filter { t ->
            val s = t.trim()
            (s.startsWith('{') && s.endsWith('}') && s.contains("\":")) ||
                (s.startsWith('[') && s.endsWith(']') && s.contains("\":"))
        }
        assertTrue(raw.isEmpty(), "$screen leaked raw JSON text: $raw")
    }

    // -------------------------------------------------------------------------
    // 1. Interactive Canvas & Graph
    // -------------------------------------------------------------------------

    @Test
    fun canvasAndGraphViewportRejectsNanInfAndClampsBounds() {
        val vp = BrulionViewportState()
            .panBy(Double.NaN, Double.POSITIVE_INFINITY)
            .withZoom(Double.NaN)
            .zoomBy(Double.NEGATIVE_INFINITY)
        assertEquals(0.0, vp.panX)
        assertEquals(0.0, vp.panY)
        assertEquals(1.0, vp.zoom)

        val clamped = vp.panBy(500_000.0, -500_000.0).withZoom(99.0)
        assertEquals(BrulionViewportState.MAX_PAN, clamped.panX)
        assertEquals(-BrulionViewportState.MAX_PAN, clamped.panY)
        assertEquals(BrulionViewportState.MAX_ZOOM, clamped.zoom)

        val minZ = clamped.withZoom(0.01)
        assertEquals(BrulionViewportState.MIN_ZOOM, minZ.zoom)
        val (wx, wy) = minZ.screenToWorld(100.0, 200.0)
        val (sx, sy) = minZ.worldToScreen(wx, wy)
        assertEquals(100.0, sx, 1e-6)
        assertEquals(200.0, sy, 1e-6)
    }

    @Test
    fun canvasCrudHitTestSafetyAndFailedSavePreservesDirtyFlag() {
        val engine = FakeWave2Engine()
        val ctrl = BrulionMobileController(engine)

        assertTrue(ctrl.inspectCanvas("Tablice/Architektura.canvas").ok)
        assertEquals(2, ctrl.state.activeCanvasDoc?.nodes?.size)
        assertFalse(ctrl.state.canvasDirty)

        // Reject path traversal on canvas.read
        assertFalse(ctrl.inspectCanvas("../secret.canvas").ok)

        // Hit-test selects top node
        val hit = ctrl.hitTestCanvasNode(50.0, 50.0)
        assertEquals("n1", hit?.id)
        assertEquals("n1", ctrl.state.selectedCanvasNodeId)

        // Reject unsafe link node
        assertNull(ctrl.addCanvasNode(CanvasNodeKind.Link, "javascript:alert(1)"))
        assertTrue(ctrl.state.canvasError.isNotBlank())

        // Reject path-traversal file node
        assertNull(ctrl.addCanvasNode(CanvasNodeKind.File, "../../etc/passwd"))

        // Add safe text node with Polish diacritics
        val added = ctrl.addCanvasNode(CanvasNodeKind.Text, "Nowy węzeł ąćęłńóśźż")
        assertNotNull(added)
        assertTrue(ctrl.state.canvasDirty)
        assertEquals(3, ctrl.state.activeCanvasDoc?.nodes?.size)

        // Move selected node
        val beforeX = ctrl.state.activeCanvasDoc!!.nodes.last().x
        assertTrue(ctrl.moveSelectedCanvasNode(30.0, 15.0))
        assertEquals(beforeX + 30.0, ctrl.state.activeCanvasDoc!!.nodes.last().x, 1e-6)

        // Failed canvas.save preserves canvasDirty = true and sets honest error
        engine.canvasSaveResponse = RpcResponse(false, """{"error":"disk full"}""", "disk full")
        assertFalse(ctrl.saveActiveCanvas().ok)
        assertTrue(ctrl.state.canvasDirty, "Failed canvas.save must preserve dirty flag")
        assertTrue(ctrl.state.canvasError.contains("disk full"))

        // Successful canvas.save clears dirty flag and emits valid Canvas 1.0 JSON
        engine.canvasSaveResponse = RpcResponse(true, """{"ok":true}""")
        assertTrue(ctrl.saveActiveCanvas().ok)
        assertFalse(ctrl.state.canvasDirty)
        val saveCall = engine.calls.last { it.name == "canvas.save" }
        assertTrue(saveCall.payload.contains("ąćęłńóśźż"))

        // Delete node removes node and prunes dangling edges
        ctrl.selectCanvasNode("n1")
        assertTrue(ctrl.deleteSelectedCanvasNode())
        assertTrue(ctrl.state.activeCanvasDoc!!.edges.isEmpty(), "Deleting n1 must prune edge e1")

        // Graph hit-test & path traversal guard
        ctrl.refreshDestinationData(MobileDestination.Graph)
        assertEquals(2, ctrl.state.graphLayoutNodes.size)
        val gn = ctrl.state.graphLayoutNodes.first()
        val gh = ctrl.hitTestGraphNode(gn.x, gn.y)
        assertEquals(gn.id, gh?.id)
        assertFalse(ctrl.activateGraphNode("../outside.md").ok)
        assertTrue(ctrl.activateGraphNode(gn.id).ok)
    }

    // -------------------------------------------------------------------------
    // 2. Declarative Extension ViewTree Renderer
    // -------------------------------------------------------------------------

    @Test
    fun viewTreeDecoderEnforcesBoundsAndRejectsHostileInputs() {
        // 1. Valid Blood ExtensionViewResult
        val bloodRes = BrulionViewTreeDecoder.decode(
            """{"ext_id":"nawyki","view_id":"overview","title":"Nawyki Łódź","stats":[{"label":"Dni","value":"7"}],"rows":["Woda ąćęłńóśźż"]}""",
        )
        assertTrue(bloodRes.ok)
        assertEquals("Nawyki Łódź", bloodRes.title)
        assertTrue(bloodRes.flatNodes.any { it.text == "Woda ąćęłńóśźż" })

        // 2. Valid brulion-plugin-sdk ViewTree JSON
        val sdkRes = BrulionViewTreeDecoder.decode(
            """
            {
              "type": "column",
              "children": [
                {"type": "heading", "text": "Panel główny"},
                {"type": "button", "id": "btn-run", "text": "Odśwież", "action": "nawyki.refresh"},
                {"type": "input", "id": "in-note", "title": "Notatka", "value": "start"},
                {"type": "toggle", "id": "tg-on", "text": "Aktywny", "checked": true},
                {"type": "link", "id": "lk-ok", "text": "Docs", "target": "https://example.com"},
                {"type": "open", "id": "op-ok", "text": "Cel", "target": "Notes/Cel.md"}
              ]
            }
            """.trimIndent(),
            defaultExtId = "nawyki",
            defaultViewId = "panel",
        )
        assertTrue(sdkRes.ok)
        assertEquals(6, sdkRes.flatNodes.size)

        // 3. Reject depth > 16
        val deep = buildString {
            repeat(18) { append("""{"type":"column","children":[""") }
            append("""{"type":"text","text":"deep"}""")
            repeat(18) { append("]}") }
        }
        val deepRes = BrulionViewTreeDecoder.decode(deep)
        assertFalse(deepRes.ok)
        assertEquals("view_tree_max_depth_exceeded", deepRes.errorCode)

        // 4. Reject children > 128
        val wideKids = (0..128).joinToString(",") { """{"type":"text","text":"n$it"}""" }
        val wideRes = BrulionViewTreeDecoder.decode("""{"type":"column","children":[$wideKids]}""")
        assertFalse(wideRes.ok)
        assertEquals("view_tree_max_children_exceeded", wideRes.errorCode)

        // 5. Reject total nodes > 512
        val groups = (0..5).joinToString(",") { g ->
            val items = (0..90).joinToString(",") { i -> """{"type":"text","text":"g$g-$i"}""" }
            """{"type":"column","children":[$items]}"""
        }
        val bigRes = BrulionViewTreeDecoder.decode("""{"type":"column","children":[$groups]}""")
        assertFalse(bigRes.ok)
        assertEquals("view_tree_max_nodes_exceeded", bigRes.errorCode)

        // 6. Reject unsafe URL schemes & path traversal
        for (bad in listOf("javascript:alert(1)", "data:text/html,<script>", "file:///etc/passwd", "intent://foo", "../secret.md")) {
            val res = BrulionViewTreeDecoder.decode("""{"type":"link","text":"bad","target":"$bad"}""")
            assertFalse(res.ok, "Link target '$bad' must be rejected")
            assertEquals("view_tree_unsafe_link", res.errorCode)
        }
    }

    @Test
    fun extensionViewDispatchesRealBloodRpcsNeverInvokeAction() {
        val engine = FakeWave2Engine()
        val ctrl = BrulionMobileController(engine)

        assertTrue(ctrl.renderExtensionView("nawyki", "overview").ok)
        assertEquals("Nawyki Łódź", ctrl.state.extensionViewTitle)
        assertTrue(engine.calls.any { it.name == "extensions.sandboxRenderView" })

        assertTrue(ctrl.invokeExtensionViewAction("nawyki", "nawyki.summary").ok)
        assertTrue(engine.calls.any { it.name == "extensions.runCommand" })
        assertFalse(engine.calls.any { it.name == "extensions.invokeAction" }, "Must never call nonexistent extensions.invokeAction")

        // Reject unsafe link activation
        assertFalse(ctrl.activateExtensionViewLink("javascript:evil()").ok)
        assertFalse(ctrl.activateExtensionViewLink("../escape.md").ok)
        assertTrue(ctrl.activateExtensionViewLink("https://example.com").ok)

        // Honest localized host_sandbox_vm_required error in Polish
        ctrl.setLocale(MobileLocale.Pl)
        engine.sandboxRenderViewResponse = RpcResponse(false, """{"code":"host_sandbox_vm_required"}""", "sandbox needed")
        assertFalse(ctrl.renderExtensionView("custom", "main").ok)
        assertTrue(ctrl.state.extensionViewError.contains("host_sandbox_vm_required"))
        assertTrue(ctrl.state.extensionViewError.contains("piaskownicy"))
    }

    // -------------------------------------------------------------------------
    // 3. Excalidraw-Compatible Vector DrawingBoard
    // -------------------------------------------------------------------------

    @Test
    fun vectorDrawingUndoRedoBoundedAndExcalidrawRoundTripPreservesPolishUtf8() {
        val engine = FakeWave2Engine()
        val ctrl = BrulionMobileController(engine)

        // Verify Nocny 2 & Papier 2 palettes are distinct and non-empty
        assertTrue(BrulionDrawingPalette.Nocny2Swatches.size >= 6)
        assertTrue(BrulionDrawingPalette.Papier2Swatches.size >= 6)
        assertTrue(BrulionDrawingPalette.Nocny2Swatches != BrulionDrawingPalette.Papier2Swatches)

        ctrl.setDrawingStrokeColor(BrulionDrawingPalette.Nocny2Swatches[1])
        ctrl.addVectorDrawingStroke(listOf(DrawingPoint(10f, 10f), DrawingPoint(40f, 25f)))
        ctrl.addVectorDrawingRect(50.0, 50.0, 120.0, 80.0)
        ctrl.addVectorDrawingEllipse(200.0, 50.0, 90.0, 60.0)
        ctrl.addVectorDrawingArrow(10.0, 120.0, 160.0, 180.0)
        ctrl.addVectorDrawingText(20.0, 20.0, "Zażółć gęślą jaźń ąćęłńóśźż")
        assertEquals(5, ctrl.state.vectorDrawingDoc.elements.size)

        // Undo / Redo / Delete
        ctrl.undoVectorDrawing()
        assertEquals(4, ctrl.state.vectorDrawingDoc.elements.size)
        ctrl.redoVectorDrawing()
        assertEquals(5, ctrl.state.vectorDrawingDoc.elements.size)
        ctrl.selectDrawingElementAt(60.0, 60.0)
        ctrl.deleteSelectedDrawingElement()
        assertEquals(4, ctrl.state.vectorDrawingDoc.elements.size)

        // Bounded undo stack (MAX_UNDO_HISTORY = 100)
        var doc = BrulionDrawingDocumentState()
        repeat(120) { i -> doc = doc.addRect(i.toDouble(), 0.0, 20.0, 20.0) }
        assertEquals(BrulionDrawingDocumentState.MAX_UNDO_HISTORY, doc.undoStack.size)

        // Lossless Excalidraw v2 export -> re-import preserving Polish UTF-8 and skipping isDeleted:true
        val exported = ctrl.exportExcalidrawV2()
        assertTrue(exported.contains("\"type\":\"excalidraw\""))
        assertTrue(exported.contains("ąćęłńóśźż"))
        val withDeleted = exported.replace(
            "\"elements\":[",
            "\"elements\":[{\"id\":\"gone-1\",\"type\":\"rectangle\",\"x\":0,\"y\":0,\"width\":10,\"height\":10,\"isDeleted\":true},",
        )
        assertTrue(ctrl.importExcalidraw(withDeleted).ok)
        assertTrue(engine.calls.any { it.name == "drawing.importExcalidraw" })
        assertEquals(4, ctrl.state.vectorDrawingDoc.elements.size)
        assertTrue(ctrl.state.vectorDrawingDoc.elements.any { it.text.contains("ąćęłńóśźż") })
        assertFalse(ctrl.state.vectorDrawingDoc.elements.any { it.id == "gone-1" })

        // Brulion .drawing.json v1 save
        assertTrue(ctrl.saveVectorDrawingToVault("Szkic Łódź.drawing.json").ok)
        val saveCall = engine.calls.last { it.name == "drawing.save" }
        assertTrue(saveCall.payload.contains("ąćęłńóśźż"))
        assertFalse(ctrl.state.vectorDrawingDoc.isDirty)
    }

    // -------------------------------------------------------------------------
    // 4. Code Mode Git-Diff Viewer & Host-Wired PTY Panel
    // -------------------------------------------------------------------------

    @Test
    fun gitDiffParserHandlesMultiFileHunksLineNumbersCrlfJsonEnvelopeAndPolishUtf8() {
        val diff = (
            "diff --git a/src/Plan.kt b/src/Plan.kt\r\n" +
                "--- a/src/Plan.kt\r\n" +
                "+++ b/src/Plan.kt\r\n" +
                "@@ -10,3 +10,3 @@ fun main()\r\n" +
                " val a = 1\r\n" +
                "-val msg = \"stary\"\r\n" +
                "+val msg = \"nowy ąćęłńóśźż\"\r\n" +
                " val b = 2\r\n" +
                "diff --git a/dev/null b/docs/Nowy.md\r\n" +
                "new file mode 100644\r\n" +
                "--- /dev/null\r\n" +
                "+++ b/docs/Nowy.md\r\n" +
                "@@ -0,0 +1,1 @@\r\n" +
                "+# Nagłówek Łódź\r\n"
            )
        val files = BrulionGitDiffParser.parse(diff)
        assertEquals(2, files.size)
        assertEquals("src/Plan.kt", files[0].displayPath)
        assertEquals(1, files[0].additions)
        assertEquals(1, files[0].deletions)
        val addedLine = files[0].allLines.first { it.kind == DiffLineKind.Added }
        assertEquals(11, addedLine.newLine)
        assertNull(addedLine.oldLine)
        assertTrue(addedLine.text.contains("ąćęłńóśźż"))
        assertEquals("added", files[1].status)
        assertEquals("docs/Nowy.md", files[1].displayPath)

        // JSON envelope unwrap
        val wrapped = BrulionJson.objectOf("diff" to diff)
        assertEquals(2, BrulionGitDiffParser.parse(wrapped).size)
        // Honest empty state
        assertTrue(BrulionGitDiffParser.parse("   ").isEmpty())
    }

    @Test
    fun ptyPanelFailsClosedWithHonestEnPlDeErrorsAndSupportsOpenSessionLifecycle() {
        val engine = FakeWave2Engine()
        val ctrl = BrulionMobileController(engine)

        // Unavailable in EN, PL, DE
        ctrl.setLocale(MobileLocale.En)
        assertFalse(ctrl.openPtySession().ok)
        assertEquals(PtySessionState.Unavailable, ctrl.state.ptyState)
        assertTrue(ctrl.state.ptyError.contains("host_pty_required"))

        ctrl.setLocale(MobileLocale.Pl)
        assertFalse(ctrl.openPtySession().ok)
        assertTrue(ctrl.state.ptyError.contains("modułu hosta"))
        assertTrue(ctrl.state.ptyError.contains("host_pty_required"))

        ctrl.setLocale(MobileLocale.De)
        assertFalse(ctrl.openPtySession().ok)
        assertTrue(ctrl.state.ptyError.contains("Hostlaufzeit"))
        assertTrue(ctrl.state.ptyError.contains("host_pty_required"))

        // Send / read when closed fail honestly with pty_not_open
        assertFalse(ctrl.sendPtyInput("ls").ok)
        assertTrue(ctrl.state.ptyError.isNotBlank())
        assertFalse(ctrl.readCodePty().ok)
        assertTrue(ctrl.state.ptyError.isNotBlank())

        // Strict attached-host contract lifecycle (accepts ONLY live Rust FFI ops)
        var simulateExit = false
        engine.ptyEffectHandler = { payload ->
            when {
                payload.contains("\"op\":\"pty_spawn\"") ->
                    RpcResponse(true, """{"ok":true,"sessionId":"pty-1","running":true}""")
                payload.contains("\"op\":\"pty_write\"") ->
                    RpcResponse(true, """{"ok":true,"sessionId":"pty-1","bytesWritten":7}""")
                payload.contains("\"op\":\"pty_read\"") ->
                    if (simulateExit) {
                        RpcResponse(
                            true,
                            """{"ok":true,"sessionId":"pty-1","lines":["ok ąćęłńóśźż","done"],"text":"ok ąćęłńóśźż\ndone","exited":true,"running":false,"exitCode":0}""",
                        )
                    } else {
                        RpcResponse(
                            true,
                            """{"ok":true,"sessionId":"pty-1","lines":["ok ąćęłńóśźż",""],"text":"ok ąćęłńóśźż\n","running":true}""",
                        )
                    }
                payload.contains("\"op\":\"pty_resize\"") ->
                    RpcResponse(true, """{"ok":true,"sessionId":"pty-1","cols":100,"rows":30,"ptyResized":true}""")
                payload.contains("\"op\":\"pty_kill\"") ->
                    RpcResponse(true, """{"ok":true,"sessionId":"pty-1","killed":true}""")
                else ->
                    RpcResponse(false, """{"code":"unsupported_pty_op","message":"Unsupported PTY op"}""", "Unsupported PTY op")
            }
        }
        assertTrue(ctrl.openPtySession(cols = 999, rows = 1).ok)
        assertEquals(PtySessionState.Open, ctrl.state.ptyState)
        assertEquals(500, ctrl.state.ptyCols)
        assertEquals(4, ctrl.state.ptyRows)
        assertTrue(engine.calls.any { it.kind == "hostEffect" && it.payload.contains("\"op\":\"pty_spawn\"") })
        assertTrue(engine.calls.any { it.kind == "hostEffect" && it.payload.contains("\"op\":\"pty_read\"") })
        assertTrue(ctrl.sendPtyInput("echo hi\n").ok)
        assertEquals(1, ctrl.state.ptyLines.size)
        assertEquals("ok ąćęłńóśźż", ctrl.state.ptyLines.single().text)
        assertTrue(ctrl.readCodePty(100).ok)
        assertEquals(1, ctrl.state.ptyLines.size, "Repeated readCodePty must not duplicate terminal screen lines")
        assertTrue(ctrl.resizePtySession(100, 30).ok)
        assertTrue(ctrl.closePtySession().ok)
        assertEquals(PtySessionState.Closed, ctrl.state.ptyState)
        assertTrue(engine.calls.any { it.kind == "hostEffect" && it.payload.contains("\"op\":\"pty_kill\"") })
        assertTrue(engine.calls.none { it.payload.contains("\"op\":\"pty_open\"") || it.payload.contains("\"op\":\"pty_close\"") })

        // Exited PTY payload transitions honestly to Closed
        ctrl.setLocale(MobileLocale.En)
        assertTrue(ctrl.openPtySession(80, 24).ok)
        simulateExit = true
        assertTrue(ctrl.readCodePty(50).ok)
        assertEquals(PtySessionState.Closed, ctrl.state.ptyState)
        assertTrue(ctrl.state.ptySessionId.isEmpty())
        assertTrue(ctrl.state.ptyStatus.contains("exited", ignoreCase = true))
    }

    @Test
    fun liveHybridPtyLifecycleWithPolishUtf8AndAppLockRefusalOverLiveJni() {
        JniBrulionEngine.openMemory(seedSample = true).use { engine ->
            val ctrl = BrulionMobileController(engine)
            val tmpCwd = System.getProperty("java.io.tmpdir") ?: ""
            val openRep = ctrl.openPtySession(cols = 80, rows = 24, cwd = tmpCwd)
            assertTrue(
                openRep.ok && ctrl.state.ptyState == PtySessionState.Open && ctrl.state.ptySessionId.isNotBlank(),
                "Live Rust FFI openPtySession failed: $openRep error=${ctrl.state.ptyError}",
            )
            val marker = "COMPOSE_PTY_ąćęłńóśźż"
            val writeRep = ctrl.sendPtyInput("printf '$marker\\n'\n")
            assertTrue(writeRep.ok, "Live Rust FFI sendPtyInput failed: $writeRep")
            var sawMarker = ctrl.state.ptyLines.any { it.text.contains(marker) }
            val markerDeadline = System.currentTimeMillis() + 8_000L
            while (!sawMarker && System.currentTimeMillis() < markerDeadline) {
                val readRep = ctrl.readCodePty(timeoutMs = 250)
                assertTrue(readRep.ok, "Live Rust FFI readCodePty failed: $readRep")
                sawMarker = ctrl.state.ptyLines.any { it.text.contains(marker) }
                if (!sawMarker) Thread.sleep(25L)
            }
            assertTrue(
                sawMarker,
                "Live Rust FFI readCodePty did not surface Polish UTF-8 marker '$marker'. Lines=${ctrl.state.ptyLines.map { it.text }}",
            )
            val resizeRep = ctrl.resizePtySession(100, 30)
            assertTrue(
                resizeRep.ok && ctrl.state.ptyCols == 100 && ctrl.state.ptyRows == 30,
                "Live Rust FFI resizePtySession failed: $resizeRep",
            )
            val closeRep = ctrl.closePtySession()
            assertTrue(
                closeRep.ok && ctrl.state.ptyState == PtySessionState.Closed && ctrl.state.ptySessionId.isEmpty(),
                "Live Rust FFI closePtySession failed: $closeRep",
            )

            // Live natural exit (`running: false`) closes session honestly
            assertTrue(ctrl.openPtySession(80, 24, cwd = tmpCwd).ok, "Live PTY reopen for exit check failed")
            assertTrue(ctrl.sendPtyInput("exit 0\n").ok, "Live PTY exit command write failed")
            val exitDeadline = System.currentTimeMillis() + 8_000L
            while (ctrl.state.ptyState == PtySessionState.Open && System.currentTimeMillis() < exitDeadline) {
                ctrl.readCodePty(timeoutMs = 250)
                if (ctrl.state.ptyState == PtySessionState.Open) Thread.sleep(25L)
            }
            assertEquals(PtySessionState.Closed, ctrl.state.ptyState, "Live PTY exit must transition cleanly to Closed")
            assertTrue(ctrl.state.ptySessionId.isEmpty(), "Live PTY exit must clear ptySessionId")

            // Live App Lock scrubbing & refusal of all PTY operations while locked
            assertTrue(ctrl.openPtySession(80, 24, cwd = tmpCwd).ok, "Live PTY open before App Lock failed")
            assertTrue(ctrl.sendPtyInput("printf 'SECRET_COMPOSE_PTY\\n'\n").ok)
            ctrl.readCodePty(timeoutMs = 200)
            ctrl.updatePtyCommandInput("tajny-sekret")
            assertTrue(ctrl.configureAppLock(newPassphrase = "4829", hint = "Rok").ok, "lock.configure failed")
            val lockRep = ctrl.lockAppNow()
            assertTrue(lockRep.ok && ctrl.state.appLocked, "Live lockAppNow failed: $lockRep")
            assertTrue(ctrl.state.ptySessionId.isEmpty(), "Live lockAppNow must scrub ptySessionId")
            assertTrue(ctrl.state.ptyLines.isEmpty(), "Live lockAppNow must scrub ptyLines")
            assertTrue(ctrl.state.ptyCommandInput.isEmpty(), "Live lockAppNow must scrub ptyCommandInput")
            assertEquals(PtySessionState.Closed, ctrl.state.ptyState, "Live lockAppNow must close PTY UI state")

            assertFalse(ctrl.openPtySession().ok, "openPtySession must refuse while locked")
            assertFalse(ctrl.sendPtyInput("ls\n").ok, "sendPtyInput must refuse while locked")
            assertFalse(ctrl.readCodePty().ok, "readCodePty must refuse while locked")
            assertFalse(ctrl.resizePtySession(90, 25).ok, "resizePtySession must refuse while locked")
            assertFalse(ctrl.closePtySession().ok, "closePtySession must refuse while locked")

            val unlockRep = ctrl.unlockAppWithPin("4829")
            assertTrue(unlockRep.ok && !ctrl.state.appLocked, "Live unlock failed: $unlockRep")
        }
    }

    // -------------------------------------------------------------------------
    // 5. App Lock Scrubbing, Forbidden Permissions & Compose UI Verification
    // -------------------------------------------------------------------------

    @Test
    fun appLockScrubsAllWave2StateAndBlocksMutations() {
        val engine = FakeWave2Engine()
        val ctrl = BrulionMobileController(engine)

        ctrl.inspectCanvas("Tablice/Architektura.canvas")
        ctrl.addCanvasNode(CanvasNodeKind.Text, "Tajna notatka ąćęłńóśźż")
        ctrl.refreshDestinationData(MobileDestination.Graph)
        ctrl.renderExtensionView("nawyki", "overview")
        ctrl.setExtensionViewInput("in-1", "sekret")
        ctrl.toggleExtensionViewControl("tg-1", true)
        ctrl.addVectorDrawingText(10.0, 10.0, "Tajny szkic")
        ctrl.loadCodeDiff("diff --git a/a.kt b/a.kt\n--- a/a.kt\n+++ b/a.kt\n@@ -1 +1 @@\n-old\n+secret")
        engine.ptyEffectResponse = RpcResponse(true, """{"sessionId":"pty-secret","output":"secret line"}""")
        ctrl.openPtySession()
        ctrl.sendPtyInput("whoami")

        // Lock the app
        ctrl.lockAppNow()
        assertTrue(ctrl.state.appLocked)
        assertNull(ctrl.state.activeCanvasDoc)
        assertNull(ctrl.state.selectedCanvasNodeId)
        assertFalse(ctrl.state.canvasDirty)
        assertTrue(ctrl.state.graphLayoutNodes.isEmpty())
        assertTrue(ctrl.state.extensionViewNodes.isEmpty())
        assertTrue(ctrl.state.extensionViewInputs.isEmpty())
        assertTrue(ctrl.state.extensionViewToggles.isEmpty())
        assertTrue(ctrl.state.vectorDrawingDoc.elements.isEmpty())
        assertTrue(ctrl.state.codeDiffFiles.isEmpty())
        assertTrue(ctrl.state.ptySessionId.isEmpty())
        assertTrue(ctrl.state.ptyLines.isEmpty())
        assertEquals(PtySessionState.Closed, ctrl.state.ptyState)

        // Mutations fail closed while locked
        assertNull(ctrl.addCanvasNode(CanvasNodeKind.Text, "blocked"))
        assertFalse(ctrl.saveActiveCanvas().ok)
        assertFalse(ctrl.renderExtensionView("nawyki", "overview").ok)
        assertFalse(ctrl.openPtySession().ok)
        assertFalse(ctrl.readCodePty().ok)
        assertEquals("", ctrl.exportExcalidrawV2())
    }

    @Test
    fun androidManifestContainsZeroForbiddenPermissions() {
        var cur = File(System.getProperty("user.dir") ?: ".").absoluteFile
        var manifest: File? = null
        repeat(6) {
            val candidate = File(cur, "mobile/androidApp/src/main/AndroidManifest.xml")
            if (candidate.isFile) manifest = candidate
            val local = File(cur, "androidApp/src/main/AndroidManifest.xml")
            if (local.isFile) manifest = local
            cur = cur.parentFile ?: return@repeat
        }
        val file = assertNotNull(manifest, "Could not locate mobile/androidApp/src/main/AndroidManifest.xml")
        val xml = file.readText(Charsets.UTF_8)
        for (perm in listOf("RECORD_AUDIO", "MODIFY_AUDIO_SETTINGS", "CAMERA", "ACCESS_NETWORK_STATE")) {
            assertFalse(xml.contains(perm), "AndroidManifest.xml must not declare forbidden permission $perm")
        }
    }

    @Test
    fun composeWave2SurfacesRenderWithoutRawJsonLeaks() = runDesktopComposeUiTest(width = 412, height = 915) {
        val engine = FakeWave2Engine()
        val ctrl = BrulionMobileController(engine)
        ctrl.setLocale(MobileLocale.Pl)
        setContent { BrulionMobileApp(ctrl) }
        waitForIdle()

        // Canvas board
        ctrl.navigate(MobileDestination.Canvas)
        waitForIdle()
        ctrl.inspectCanvas("Tablice/Architektura.canvas")
        waitForIdle()
        assertTrue(onAllNodesWithTag("canvas-interactive-board", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertNoRawJsonDump(collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode()), "Canvas")

        // Graph board
        ctrl.navigate(MobileDestination.Graph)
        waitForIdle()
        assertTrue(onAllNodesWithTag("graph-interactive-board", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertNoRawJsonDump(collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode()), "Graph")

        // Extension ViewTree
        ctrl.selectExtension("nawyki")
        waitForIdle()
        assertTrue(onAllNodesWithTag("ext-viewtree-section", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        val extTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(extTexts.any { it.contains("Bieganie ąćęłńóśźż") })
        assertNoRawJsonDump(extTexts, "Extension")

        // Projects: Code Diff & PTY
        ctrl.navigate(MobileDestination.Projects)
        waitForIdle()
        ctrl.loadCodeDiff("diff --git a/a.kt b/a.kt\n--- a/a.kt\n+++ b/a.kt\n@@ -1 +1 @@\n-old\n+nowy ąćęłńóśźż")
        waitForIdle()
        assertTrue(onAllNodesWithTag("code-diff-viewer", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("code-pty-panel", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("pty-read-button", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        onNodeWithTag("pty-open-button", useUnmergedTree = true).performClick()
        waitForIdle()
        val projTexts = collectAllTexts(onNodeWithTag("phone-shell", useUnmergedTree = false).fetchSemanticsNode())
        assertTrue(projTexts.any { it.contains("host_pty_required") })
        assertNoRawJsonDump(projTexts, "Projects")

        // DrawingBoard vector tools
        ctrl.openAuxiliaryView(MobileAuxiliaryView.DrawingBoard)
        waitForIdle()
        assertTrue(onAllNodesWithTag("draw-tool-select", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("draw-tool-rect", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("draw-tool-arrow", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("draw-tool-text", useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
        assertNoRawJsonDump(collectAllTexts(onNodeWithTag("aux-DrawingBoard", useUnmergedTree = false).fetchSemanticsNode()), "DrawingBoard")
    }
}
