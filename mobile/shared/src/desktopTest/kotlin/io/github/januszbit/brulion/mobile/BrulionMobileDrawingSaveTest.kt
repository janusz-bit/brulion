package io.github.januszbit.brulion.mobile

import org.json.JSONObject
import java.io.File
import java.nio.file.Files
import java.util.Locale
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class BrulionMobileDrawingSaveTest {

    private class InterceptingEngine(
        private val delegate: BrulionEngine,
        private val onDrawingSave: (paramsJson: String) -> RpcResponse,
    ) : BrulionEngine by delegate {
        var lastDrawingSaveParams: String? = null

        override fun callRpc(method: String, paramsJson: String): RpcResponse {
            if (method == "drawing.save") {
                lastDrawingSaveParams = paramsJson
                return onDrawingSave(paramsJson)
            }
            return delegate.callRpc(method, paramsJson)
        }
    }

    @Test
    fun defaultSaveRoundTripsFreedrawStrokesAndRejectsBadExtension() {
        val tempRoot = Files.createTempDirectory("brulion-draw-save-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }
        val previousLocale = Locale.getDefault()

        try {
            // Ensure decimal serialization stays locale-independent ('.', never ',') under pl-PL.
            Locale.setDefault(Locale.forLanguageTag("pl-PL"))

            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                engine.seedSampleNotebook()

                val ctrl = BrulionMobileController(engine, initialDarkTheme = true)
                ctrl.openAuxiliaryView(MobileAuxiliaryView.DrawingBoard)

                // Stroke 1: Pen, coral (#ff7a66), 3 fractional points.
                ctrl.selectDrawingTool(DrawingStrokeTool.Pen)
                ctrl.addDrawingStroke(
                    points = listOf(
                        DrawingPoint(10.25f, 20.5f),
                        DrawingPoint(110.75f, 80.25f),
                        DrawingPoint(50.5f, 120.75f),
                    ),
                    colorArgb = 0xFFFF7A66L,
                )

                // Stroke 2: Highlighter, green (#7fd1a8), reversed direction (p1 < p0).
                ctrl.selectDrawingTool(DrawingStrokeTool.Highlighter)
                ctrl.addDrawingStroke(
                    points = listOf(
                        DrawingPoint(200.5f, 150.75f),
                        DrawingPoint(40.25f, 30.25f),
                    ),
                    colorArgb = 0xFF7FD1A8L,
                )

                // Save with default filename (must be Szkic.drawing.json, NOT Szkic.excalidraw).
                ctrl.saveDrawingToVault()

                val savedFile = File(vaultDir, "Szkic.drawing.json")
                assertTrue(
                    savedFile.isFile,
                    "Expected Szkic.drawing.json on disk, notice was: ${ctrl.state.drawingSavedNotice}",
                )
                assertFalse(
                    File(vaultDir, "Szkic.excalidraw").exists(),
                    "Default save must not create Szkic.excalidraw",
                )
                assertFalse(
                    ctrl.state.drawingSavedNotice.contains("invalid_extension", ignoreCase = true),
                    "Unexpected invalid_extension notice: ${ctrl.state.drawingSavedNotice}",
                )
                assertTrue(
                    ctrl.state.drawingSavedNotice.contains("Szkic.drawing.json"),
                    "Expected confirmation notice naming Szkic.drawing.json, got: ${ctrl.state.drawingSavedNotice}",
                )
                assertTrue(
                    ctrl.state.drawingSavedNotice.contains("(2)"),
                    "Expected confirmation notice with 2 strokes, got: ${ctrl.state.drawingSavedNotice}",
                )

                // Verify canonical camelCase .drawing.json persisted on disk.
                val diskDoc = JSONObject(savedFile.readText(Charsets.UTF_8))
                assertEquals(1, diskDoc.getInt("version"))
                assertEquals("#141417", diskDoc.getString("background"))
                val diskElems = diskDoc.getJSONArray("elements")
                assertEquals(2, diskElems.length(), "Expected 2 freedraw elements on disk, got: $diskDoc")

                val d0 = diskElems.getJSONObject(0)
                assertEquals("freedraw", d0.getString("type"))
                assertEquals("#ff7a66", d0.getString("strokeColor"))
                assertEquals(4.0, d0.getDouble("strokeWidth"), 1e-6)
                assertEquals(100, d0.getInt("opacity"))
                assertEquals(10.25, d0.getDouble("x"), 1e-6)
                assertEquals(20.5, d0.getDouble("y"), 1e-6)
                assertEquals(100.5, d0.getDouble("width"), 1e-6)
                assertEquals(100.25, d0.getDouble("height"), 1e-6)
                val dpts0 = d0.getJSONArray("points")
                assertEquals(3, dpts0.length())
                assertEquals(0.0, dpts0.getJSONObject(0).getDouble("x"), 1e-6)
                assertEquals(0.0, dpts0.getJSONObject(0).getDouble("y"), 1e-6)
                assertEquals(0.5, dpts0.getJSONObject(0).getDouble("pressure"), 1e-6)
                assertEquals(100.5, dpts0.getJSONObject(1).getDouble("x"), 1e-6)
                assertEquals(59.75, dpts0.getJSONObject(1).getDouble("y"), 1e-6)
                assertEquals(0.5, dpts0.getJSONObject(1).getDouble("pressure"), 1e-6)
                assertEquals(40.25, dpts0.getJSONObject(2).getDouble("x"), 1e-6)
                assertEquals(100.25, dpts0.getJSONObject(2).getDouble("y"), 1e-6)
                assertEquals(0.5, dpts0.getJSONObject(2).getDouble("pressure"), 1e-6)

                val d1 = diskElems.getJSONObject(1)
                assertEquals("freedraw", d1.getString("type"))
                assertEquals("#7fd1a8", d1.getString("strokeColor"))
                assertEquals(16.0, d1.getDouble("strokeWidth"), 1e-6)
                assertEquals(100, d1.getInt("opacity"))
                assertEquals(40.25, d1.getDouble("x"), 1e-6)
                assertEquals(30.25, d1.getDouble("y"), 1e-6)
                assertEquals(160.25, d1.getDouble("width"), 1e-6)
                assertEquals(120.5, d1.getDouble("height"), 1e-6)
                val dpts1 = d1.getJSONArray("points")
                assertEquals(2, dpts1.length())
                assertEquals(160.25, dpts1.getJSONObject(0).getDouble("x"), 1e-6)
                assertEquals(120.5, dpts1.getJSONObject(0).getDouble("y"), 1e-6)
                assertEquals(0.5, dpts1.getJSONObject(0).getDouble("pressure"), 1e-6)
                assertEquals(0.0, dpts1.getJSONObject(1).getDouble("x"), 1e-6)
                assertEquals(0.0, dpts1.getJSONObject(1).getDouble("y"), 1e-6)
                assertEquals(0.5, dpts1.getJSONObject(1).getDouble("pressure"), 1e-6)

                // Round-trip through Blood's live drawing.read RPC (std.json.encode uses struct field names).
                val readRep = engine.callRpc("drawing.read", "{\"path\":\"Szkic.drawing.json\"}")
                assertTrue(readRep.ok, "drawing.read failed: $readRep")
                val doc = JSONObject(readRep.json)
                assertEquals(1, doc.getInt("version"))
                assertEquals("#141417", doc.getString("background"))

                val elements = doc.getJSONArray("elements")
                assertEquals(2, elements.length(), "Expected 2 freedraw elements, got: ${readRep.json}")

                val e0 = elements.getJSONObject(0)
                assertEquals("Freedraw", e0.getString("kind"))
                assertEquals("#ff7a66", e0.getString("stroke_color"))
                assertEquals(4.0, e0.getDouble("stroke_width"), 1e-6)
                assertEquals(100, e0.getInt("opacity"))
                assertEquals(10.25, e0.getDouble("x"), 1e-6)
                assertEquals(20.5, e0.getDouble("y"), 1e-6)
                assertEquals(100.5, e0.getDouble("width"), 1e-6)
                assertEquals(100.25, e0.getDouble("height"), 1e-6)
                val pts0 = e0.getJSONArray("points")
                assertEquals(3, pts0.length())
                assertEquals(0.0, pts0.getJSONObject(0).getDouble("x"), 1e-6)
                assertEquals(0.0, pts0.getJSONObject(0).getDouble("y"), 1e-6)
                assertEquals(0.5, pts0.getJSONObject(0).getDouble("pressure"), 1e-6)
                assertEquals(100.5, pts0.getJSONObject(1).getDouble("x"), 1e-6)
                assertEquals(59.75, pts0.getJSONObject(1).getDouble("y"), 1e-6)
                assertEquals(0.5, pts0.getJSONObject(1).getDouble("pressure"), 1e-6)
                assertEquals(40.25, pts0.getJSONObject(2).getDouble("x"), 1e-6)
                assertEquals(100.25, pts0.getJSONObject(2).getDouble("y"), 1e-6)
                assertEquals(0.5, pts0.getJSONObject(2).getDouble("pressure"), 1e-6)

                val e1 = elements.getJSONObject(1)
                assertEquals("Freedraw", e1.getString("kind"))
                assertEquals("#7fd1a8", e1.getString("stroke_color"))
                assertEquals(16.0, e1.getDouble("stroke_width"), 1e-6)
                assertEquals(100, e1.getInt("opacity"))
                assertEquals(40.25, e1.getDouble("x"), 1e-6)
                assertEquals(30.25, e1.getDouble("y"), 1e-6)
                assertEquals(160.25, e1.getDouble("width"), 1e-6)
                assertEquals(120.5, e1.getDouble("height"), 1e-6)
                val pts1 = e1.getJSONArray("points")
                assertEquals(2, pts1.length())
                assertEquals(160.25, pts1.getJSONObject(0).getDouble("x"), 1e-6)
                assertEquals(120.5, pts1.getJSONObject(0).getDouble("y"), 1e-6)
                assertEquals(0.5, pts1.getJSONObject(0).getDouble("pressure"), 1e-6)
                assertEquals(0.0, pts1.getJSONObject(1).getDouble("x"), 1e-6)
                assertEquals(0.0, pts1.getJSONObject(1).getDouble("y"), 1e-6)
                assertEquals(0.5, pts1.getJSONObject(1).getDouble("pressure"), 1e-6)

                // Bad extension must fail honestly without creating the file or reporting saved.
                ctrl.saveDrawingToVault("bad.excalidraw")
                assertFalse(File(vaultDir, "bad.excalidraw").exists())
                val badNotice = ctrl.state.drawingSavedNotice
                assertTrue(
                    badNotice.contains("invalid_extension", ignoreCase = true) ||
                        badNotice.contains(".drawing.json", ignoreCase = true),
                    "Expected honest invalid_extension error notice, got: $badNotice",
                )
                assertFalse(
                    badNotice.startsWith(BrulionMobileI18n.t(ctrl.state.locale, "editor.saved")),
                    "Bad extension must never report saved confirmation: $badNotice",
                )
            }
        } finally {
            Locale.setDefault(previousLocale)
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun polishPathSinglePointAndNonFiniteCoordsHandledHonestly() {
        val tempRoot = Files.createTempDirectory("brulion-draw-edge-").toFile()
        val configDir = File(tempRoot, "config").apply { mkdirs() }
        val dataDir = File(tempRoot, "data").apply { mkdirs() }
        val vaultDir = File(tempRoot, "vault").apply { mkdirs() }

        try {
            JniBrulionEngine.openDisk(
                configDir = configDir.absolutePath,
                dataDir = dataDir.absolutePath,
                vaultDir = vaultDir.absolutePath,
            ).use { engine ->
                val ctrl = BrulionMobileController(engine, initialDarkTheme = false, initialLocale = MobileLocale.Pl)
                ctrl.selectDrawingTool(DrawingStrokeTool.Pen)
                ctrl.addDrawingStroke(listOf(DrawingPoint(12.5f, 34.75f)), colorArgb = 0xFF1F2430L)

                val polishRel = "Rysunki/Szkic Łódź.drawing.json"
                ctrl.saveDrawingToVault(polishRel)
                val polishFile = File(vaultDir, polishRel)
                assertTrue(
                    polishFile.isFile,
                    "Expected $polishRel on disk, notice was: ${ctrl.state.drawingSavedNotice}",
                )

                val diskElem = JSONObject(polishFile.readText(Charsets.UTF_8))
                    .getJSONArray("elements")
                    .getJSONObject(0)
                assertEquals("freedraw", diskElem.getString("type"))
                assertEquals("#1f2430", diskElem.getString("strokeColor"))

                val readRep = engine.callRpc("drawing.read", "{\"path\":\"$polishRel\"}")
                assertTrue(readRep.ok, "drawing.read($polishRel) failed: $readRep")
                val doc = JSONObject(readRep.json)
                assertEquals("#fcfcff", doc.getString("background"))
                val elem = doc.getJSONArray("elements").getJSONObject(0)
                assertEquals("Freedraw", elem.getString("kind"))
                assertEquals("#1f2430", elem.getString("stroke_color"))
                assertEquals(12.5, elem.getDouble("x"), 1e-6)
                assertEquals(34.75, elem.getDouble("y"), 1e-6)
                assertEquals(0.0, elem.getDouble("width"), 1e-6)
                assertEquals(0.0, elem.getDouble("height"), 1e-6)
                assertEquals(1, elem.getJSONArray("points").length())

                // Non-finite and out-of-bounds coordinates must fail honestly without creating a file.
                val badCases = listOf(
                    "nan.drawing.json" to DrawingPoint(Float.NaN, 10f),
                    "inf.drawing.json" to DrawingPoint(10f, Float.POSITIVE_INFINITY),
                    "oob.drawing.json" to DrawingPoint(1_500_000f, 0f),
                )
                for ((fileName, badPt) in badCases) {
                    ctrl.clearDrawingStrokes()
                    ctrl.addDrawingStroke(listOf(badPt))
                    ctrl.saveDrawingToVault(fileName)
                    assertFalse(File(vaultDir, fileName).exists(), "$fileName must not be created")
                    assertFalse(
                        ctrl.state.drawingSavedNotice.startsWith(BrulionMobileI18n.t(ctrl.state.locale, "editor.saved")),
                        "$fileName must not report saved confirmation: ${ctrl.state.drawingSavedNotice}",
                    )
                    assertTrue(
                        ctrl.state.drawingSavedNotice.isNotBlank(),
                        "$fileName must populate an error notice",
                    )
                }
            }
        } finally {
            tempRoot.deleteRecursively()
        }
    }

    @Test
    fun rejectsLogicalErrorsAndMismatchedElementCountWhenTransportOk() {
        JniBrulionEngine.openMemory(seedSample = false).use { base ->
            val spoofedReplies = listOf(
                RpcResponse(ok = true, json = "{\"error\":\"disk full\"}"),
                RpcResponse(ok = true, json = "{\"code\":\"io_error\",\"message\":\"permission denied\"}"),
                RpcResponse(ok = true, json = "{\"path\":\"Szkic.drawing.json\",\"ok\":false}"),
                RpcResponse(ok = true, json = "{\"path\":\"Szkic.drawing.json\",\"element_count\":1}"),
            )
            for (reply in spoofedReplies) {
                val engine = InterceptingEngine(base) { reply }
                val ctrl = BrulionMobileController(engine, initialDarkTheme = true)
                ctrl.addDrawingStroke(listOf(DrawingPoint(1f, 2f), DrawingPoint(3f, 4f)))
                ctrl.addDrawingStroke(listOf(DrawingPoint(5f, 6f), DrawingPoint(7f, 8f)))
                ctrl.saveDrawingToVault()

                // Verify outgoing payload conforms to canonical {"path","doc":{"version":1,"background","elements"}}.
                val sent = JSONObject(engine.lastDrawingSaveParams ?: error("drawing.save was not called"))
                assertEquals("Szkic.drawing.json", sent.getString("path"))
                assertFalse(sent.has("elements"), "Payload must not use top-level elements array")
                val doc = sent.getJSONObject("doc")
                assertEquals(1, doc.getInt("version"))
                assertEquals(2, doc.getJSONArray("elements").length())

                val savedPrefix = BrulionMobileI18n.t(ctrl.state.locale, "editor.saved")
                assertFalse(
                    ctrl.state.drawingSavedNotice.startsWith(savedPrefix),
                    "Spoofed reply $reply must never report saved confirmation: ${ctrl.state.drawingSavedNotice}",
                )
                assertTrue(ctrl.state.drawingSavedNotice.isNotBlank())
            }
        }
    }
}
