package io.github.januszbit.brulion.mobile

import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.runDesktopComposeUiTest
import org.json.JSONObject
import java.util.Base64
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/**
 * Android Jetpack Compose Wave 1 parity tests:
 * 1. Lossless Markdown block parser/serializer & fold semantics.
 * 2. Safe inline Markdown span parser (wikilinks, Unicode/nested tags, formatting, unclosed fallback).
 * 3. Outliner controller & Compose UI (mode toggle, fold, task toggle, indent/outdent, move w/ frontmatter anchor, edit/insert/delete, wikilinks, tags, App Lock scrubbing).
 * 4. Editable Bases table (filter, sort, add/delete row, inline cell edit, read-only guards, failed save preserving dirty state).
 * 5. Host-wired PDF page rendering (vault-jail prefix check, 8-byte PNG signature validation, spoofed payload rejection, honest EN/PL/DE errors, App Lock clear).
 * 6. Zero raw JSON leaks in rendered Compose semantics trees.
 */
@OptIn(ExperimentalTestApi::class)
class BrulionMobileWave1ParityTest {

    private data class RecordedCall(val kind: String, val name: String, val payload: String)

    private class FakeWave1Engine(
        override val todayIso: String = "2026-12-29",
    ) : BrulionEngine {
        val calls = mutableListOf<RecordedCall>()
        val pages = linkedMapOf<String, String>(
            "Notes/Plan Łódź.md" to (
                "# Plan Łódź\n\n" +
                    "---\n" +
                    "status: active\n" +
                    "author: Janusz ąćęłńóśźż\n" +
                    "---\n" +
                    "## Sekcja główna\n" +
                    "- [ ] Zrobić **testy** z [[Druga notatka|Drugą notatką]] #projekt/mobile\n" +
                    "  - Podpunkt *ważny* `kod`\n" +
                    "* [X] Zamknięte zadanie\n"
                ),
            "Notes/Druga notatka.md" to "# Druga notatka\n\n- Treść docelowa ąćęłńóśźż\n",
        )
        var baseEvalJson: String = """
            {
              "hash": "deadbeef1234",
              "yaml": "views:\n  - type: table\n    name: Książki\n",
              "result": {
                "columns": [
                  {"key": "file.name", "label": "Plik"},
                  {"key": "formula.score", "label": "Wynik", "type": "formula"},
                  {"key": "title", "label": "Tytuł"},
                  {"key": "rating", "label": "Ocena"}
                ],
                "rows": [
                  {"path": "Notes/A.md", "cells": [{"key":"file.name","value":"A"},{"key":"formula.score","value":"10"},{"key":"title","value":"Wiedźmin"},{"key":"rating","value":"9"}]},
                  {"path": "Notes/B.md", "cells": [{"key":"file.name","value":"B"},{"key":"formula.score","value":"2"},{"key":"title","value":"Lód"},{"key":"rating","value":"10"}]}
                ]
              }
            }
        """.trimIndent()
        var baseSaveCellsResponse: RpcResponse = RpcResponse(true, """{"ok":true,"path":"Notes/A.md"}""")
        var baseSaveResponse: RpcResponse = RpcResponse(true, """{"ok":true,"path":"Bazy/Test.base","hash":"newhash5678"}""")
        var hostEffectResponse: RpcResponse = RpcResponse(
            false,
            """{"code":"host_pdf_renderer_unavailable","message":"Neither pdftoppm nor mutool is installed"}""",
            "Neither pdftoppm nor mutool is installed",
        )
        var locked: Boolean = false

        override fun callRpc(method: String, paramsJson: String): RpcResponse {
            calls.add(RecordedCall("rpc", method, paramsJson))
            return when (method) {
                "bases.list" -> RpcResponse(true, """["Bazy/Test.base"]""")
                "bases.evaluate" -> RpcResponse(true, baseEvalJson)
                "bases.saveCells" -> baseSaveCellsResponse
                "bases.save" -> baseSaveResponse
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
                "pdf_inspect" -> RpcResponse(true, """{"path":"Docs/Raport Łódź.pdf","annotationCount":2,"pageCount":5,"sizeBytes":4096}""")
                "pdf_render_page" -> RpcResponse(false, """{"ok":false,"route":"HostRuntimeRequired","error_code":"host_pdf_codec_required"}""", "PDF rendering requires host app support.")
                else -> RpcResponse(true, "{}")
            }
        }

        override fun hostEffect(effectKind: String, payloadJson: String): RpcResponse {
            calls.add(RecordedCall("hostEffect", effectKind, payloadJson))
            return hostEffectResponse
        }

        override fun uiAction(actionJson: String): RpcResponse =
            RpcResponse(true, """{"ok":true,"action":"reminders_next_due","result_json":"null"}""")

        override fun uiState(): String = """{"window_hold_count":0}"""
        override fun i18nTranslate(locale: String, key: String, count: Long?): String = key
        override fun listPages(): List<PageMeta> = pages.entries.map { (p, content) ->
            val title = content.lineSequence().firstOrNull { it.startsWith("# ") }?.removePrefix("# ")?.trim().orEmpty()
                .ifBlank { p.substringAfterLast('/').removeSuffix(".md") }
            PageMeta(p, title, p.substringBefore('/', ""), false, listOf("projekt/mobile"), 10, 2, 1)
        }
        override fun listJournalDays(): List<JournalDayCard> = emptyList()
        override fun readPage(path: String): PageDetail? {
            val content = pages[path] ?: return null
            val title = content.lineSequence().firstOrNull { it.startsWith("# ") }?.removePrefix("# ")?.trim().orEmpty()
            return PageDetail(path, title, content, false, listOf("projekt/mobile"), 1, 2)
        }
        override fun writePage(path: String, content: String): PageDetail? {
            pages[path] = content
            return readPage(path)
        }
        override fun createPage(path: String, content: String): PageDetail? {
            pages[path] = content
            return readPage(path)
        }
        override fun captureJournal(text: String): Boolean = true
        override fun pageOutline(path: String): List<OutlineHeading> = emptyList()
        override fun pageBacklinks(path: String): Pair<List<String>, List<String>> = emptyList<String>() to emptyList()
        override fun listTasks(): List<TaskItem> = emptyList()
        override fun toggleTask(path: String, lineIdx: Int): Boolean = true
        override fun search(query: String): List<SearchHit> = listOf(SearchHit("Notes/Plan Łódź.md", "Plan Łódź", query, 1))
        override fun verifyCryptoTcb(): CryptoTcbReport = CryptoTcbReport(true, true, "0.58.0", "0.58.0", "OK", "Verified")
        override fun persistenceRev(): Long = 1L
        override fun close() {}
    }

    private fun validTinyPngBytes(): ByteArray = Base64.getDecoder().decode(
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/p9sAAAAASUVORK5CYII=",
    )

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
        val rawJsonLike = texts.filter { t ->
            val s = t.trim()
            (s.startsWith('{') && s.endsWith('}') && s.contains("\":")) ||
                (s.startsWith('[') && s.endsWith(']') && s.contains("\":"))
        }
        assertTrue(rawJsonLike.isEmpty(), "$screen leaked raw JSON text: $rawJsonLike")
    }

    @Test
    fun blockParserRoundTripsLosslesslyWithPolishFrontmatterCrlfAndMalformedFences() {
        val crlfDoc = (
            "---\r\n" +
                "title: Zażółć gęślą jaźń ąćęłńóśźż\r\n" +
                "tags: [pl, mobile]\r\n" +
                "---\r\n" +
                "# Nagłówek 1\r\n" +
                "###### Nagłówek 6\r\n" +
                "- Punkt główny\r\n" +
                "  - Zagnieżdżony punkt\r\n" +
                "1. Pierwszy element\r\n" +
                "- [ ] Otwarte zadanie\r\n" +
                "- [x] Zamknięte zadanie\r\n" +
                "* [X] Zamknięte z gwiazdką\r\n" +
                "> [!NOTE] Ważna uwaga\r\n" +
                "> Treść cytatu\r\n" +
                "```kotlin\r\n" +
                "val msg = \"ąćęłńóśźż\"\r\n" +
                "```\r\n" +
                "| A | B |\r\n" +
                "| --- | --- |\r\n" +
                "| 1 | 2 |\r\n" +
                "$$\r\n" +
                "E = mc^2\r\n" +
                "$$\r\n" +
                "---\r\n" +
                "Zwykły akapit bez końcowego znaku nowej linii"
            )
        val parsed = BrulionMarkdownCodec.parse(crlfDoc)
        assertEquals("\r\n", parsed.lineEnding)
        assertFalse(parsed.hasTrailingNewline)
        assertEquals(crlfDoc, BrulionMarkdownCodec.serialize(parsed), "CRLF lossless round-trip mismatch")

        val kinds = parsed.blocks.map { it.kind }
        assertTrue(OutlinerBlockKind.Frontmatter in kinds)
        assertTrue(OutlinerBlockKind.Heading in kinds)
        assertTrue(OutlinerBlockKind.Bullet in kinds)
        assertTrue(OutlinerBlockKind.OrderedList in kinds)
        assertTrue(OutlinerBlockKind.Task in kinds)
        assertTrue(OutlinerBlockKind.Callout in kinds)
        assertTrue(OutlinerBlockKind.Quote in kinds)
        assertTrue(OutlinerBlockKind.CodeFence in kinds)
        assertTrue(OutlinerBlockKind.Table in kinds)
        assertTrue(OutlinerBlockKind.MathBlock in kinds)
        assertTrue(OutlinerBlockKind.HorizontalRule in kinds)
        assertTrue(OutlinerBlockKind.Plain in kinds)

        val starTask = parsed.blocks.first { it.rawLines.first().startsWith("* [X]") }
        assertEquals(true, starTask.taskChecked)

        // Empty doc & unclosed fence must round-trip without throwing or dropping text
        assertEquals("", BrulionMarkdownCodec.serialize(BrulionMarkdownCodec.parse("")))
        val unclosed = "```rust\nfn main() { println!(\"ąćęłńóśźż\"); }\n"
        val parsedUnclosed = BrulionMarkdownCodec.parse(unclosed)
        assertEquals(unclosed, BrulionMarkdownCodec.serialize(parsedUnclosed))
        assertEquals(OutlinerBlockKind.CodeFence, parsedUnclosed.blocks.single().kind)
        assertEquals("\n", parsedUnclosed.lineEnding)
        assertTrue(parsedUnclosed.hasTrailingNewline)
    }

    @Test
    fun inlineSpanParserHandlesWikilinksUnicodeTagsFormattingLinksAndUnclosedSyntax() {
        val sample = "Zobacz [[Cel#Sekcja|Alias Łódź]] i #zażółć/mobile oraz **pogrubione** __mocne__ *kursywa* _lekko_ `kod #nie_tag` foo#mid C# #123 [Brulion](https://example.org) ((ref-42)) ^blk-7"
        val spans = BrulionInlineParser.parse(sample)
        assertEquals(sample, spans.joinToString("") { it.raw }, "Inline parser must preserve 100% of raw input")

        val wiki = spans.filterIsInstance<BrulionInlineSpan.Wikilink>().single()
        assertEquals("Cel", wiki.target)
        assertEquals("Sekcja", wiki.heading)
        assertEquals("Alias Łódź", wiki.display)

        val tags = spans.filterIsInstance<BrulionInlineSpan.Tag>().map { it.tag }
        assertEquals(listOf("zażółć/mobile"), tags, "Must ignore #tag inside code span, mid-word, and pure digits")

        assertEquals(listOf("pogrubione", "mocne"), spans.filterIsInstance<BrulionInlineSpan.Bold>().map { it.text })
        assertEquals(listOf("kursywa", "lekko"), spans.filterIsInstance<BrulionInlineSpan.Italic>().map { it.text })
        assertEquals(listOf("kod #nie_tag"), spans.filterIsInstance<BrulionInlineSpan.Code>().map { it.code })

        val link = spans.filterIsInstance<BrulionInlineSpan.Link>().single()
        assertEquals("Brulion", link.label)
        assertEquals("https://example.org", link.url)
        assertTrue(BrulionInlineParser.isSafeExternalUrl(link.url))
        assertFalse(BrulionInlineParser.isSafeExternalUrl("javascript:alert(1)"))

        assertEquals("ref-42", spans.filterIsInstance<BrulionInlineSpan.BlockRef>().single().ref)
        assertEquals("blk-7", spans.filterIsInstance<BrulionInlineSpan.BlockId>().single().id)

        // Unclosed syntax falls back cleanly to literal text
        val broken = "Start [[unclosed **bold `code [link]( ((ref end"
        val brokenSpans = BrulionInlineParser.parse(broken)
        assertEquals(broken, brokenSpans.joinToString("") { it.raw })
        assertTrue(brokenSpans.all { it is BrulionInlineSpan.Text })
    }

    @Test
    fun outlinerOperationsSupportFoldTaskToggleIndentMoveFrontmatterAnchorLinksAndLockScrub() {
        val engine = FakeWave1Engine()
        val ctrl = BrulionMobileController(engine, initialLocale = MobileLocale.Pl)
        ctrl.openPage("Notes/Plan Łódź.md")

        val fmRange = BrulionMarkdownCodec.frontmatterLineRange(ctrl.state.editorLines)
        assertNotNull(fmRange, "Frontmatter must be detected at line 0")

        // Frontmatter is anchored: move up/down/indent/delete inside frontmatter are refused
        assertFalse(ctrl.moveBlockUp(fmRange.first))
        assertFalse(ctrl.moveBlockDown(fmRange.first))
        assertFalse(ctrl.moveBlockUp(fmRange.last + 1), "Block right after frontmatter must not move above it")
        assertFalse(ctrl.deleteBlock(fmRange.first))

        // Task toggle handles - [ ] and * [X]
        val openIdx = ctrl.state.editorLines.indexOfFirst { it.startsWith("- [ ] ") }
        val starIdx = ctrl.state.editorLines.indexOfFirst { it.startsWith("* [X] ") }
        ctrl.toggleBlockTask(openIdx)
        assertTrue(ctrl.state.editorLines[openIdx].startsWith("- [x] "))
        assertTrue(ctrl.state.isCurrentPageDirty)
        ctrl.toggleBlockTask(starIdx)
        assertTrue(ctrl.state.editorLines[starIdx].startsWith("* [ ] "))

        // Indent / outdent / move / insert / delete
        val secIdx = ctrl.state.editorLines.indexOfFirst { it.startsWith("## ") }
        ctrl.indentBlock(openIdx)
        assertTrue(ctrl.state.editorLines[openIdx].startsWith("  - [x] "))
        ctrl.outdentBlock(openIdx)
        assertTrue(ctrl.state.editorLines[openIdx].startsWith("- [x] "))
        assertTrue(ctrl.moveBlockDown(secIdx))
        assertTrue(ctrl.insertBlockAfter(secIdx + 1, "- Nowy blok ąćę"))
        assertTrue(ctrl.state.editorLines.any { it == "- Nowy blok ąćę" })
        val addedIdx = ctrl.state.editorLines.indexOf("- Nowy blok ąćę")
        assertTrue(ctrl.deleteBlock(addedIdx))
        assertFalse(ctrl.state.editorLines.contains("- Nowy blok ąćę"))

        // Fold/unfold heading hides child lines
        val blocks = BrulionMarkdownCodec.parseLines(ctrl.state.editorLines)
        val headingIdx = blocks.first { it.kind == OutlinerBlockKind.Heading }.startLineIdx
        ctrl.toggleBlockFold(headingIdx)
        assertTrue(headingIdx in ctrl.state.editorFoldedLines)
        assertTrue(BrulionMarkdownCodec.hiddenLineIndices(blocks, ctrl.state.editorFoldedLines).isNotEmpty())
        ctrl.toggleBlockFold(headingIdx)
        assertFalse(headingIdx in ctrl.state.editorFoldedLines)

        // Source/Outliner toggle shares single buffer
        ctrl.toggleEditorSourceMode()
        assertTrue(ctrl.state.editorSourceMode)
        ctrl.editSourceMarkdown(ctrl.state.editorLines.joinToString("\n") + "\n- Dopisane w źródle")
        ctrl.toggleEditorSourceMode()
        assertFalse(ctrl.state.editorSourceMode)
        assertEquals("- Dopisane w źródle", ctrl.state.editorLines.last())

        // Save persists buffer via writePage
        assertTrue(ctrl.saveCurrentPage())
        assertTrue(engine.pages["Notes/Plan Łódź.md"]!!.contains("- Dopisane w źródle"))

        // Wikilink traversal blocked & valid wikilink opens target
        assertFalse(ctrl.openWikilink("../../etc/passwd"))
        assertTrue(ctrl.state.editorNotice.contains("notatnika", ignoreCase = true))
        assertTrue(ctrl.openWikilink("Druga notatka|Alias"))
        assertEquals("Notes/Druga notatka.md", ctrl.state.activePage?.path)

        // Tag click opens Search filtered by tag
        ctrl.openTagSearch("projekt/mobile")
        assertEquals(MobileDestination.Search, ctrl.state.destination)
        assertEquals("#projekt/mobile", ctrl.state.searchQuery)

        // App Lock scrubs transient editor/bases/pdf state
        ctrl.toggleEditorSourceMode()
        ctrl.lockAppNow()
        assertTrue(ctrl.state.appLocked)
        assertFalse(ctrl.state.editorSourceMode)
        assertTrue(ctrl.state.editorFoldedLines.isEmpty())
        assertEquals("", ctrl.state.editorNotice)
    }

    @Test
    fun editableBasesTableSupportsFilterSortAddEditDeleteGuardsAndPreservesDirtyOnFailure() {
        val engine = FakeWave1Engine()
        val ctrl = BrulionMobileController(engine, initialLocale = MobileLocale.Pl)
        ctrl.navigate(MobileDestination.Bases)
        ctrl.evaluateBase("Bazy/Test.base")

        // Filter & numeric-aware sort
        ctrl.updateBaseFilterQuery("lód")
        assertEquals(listOf("Notes/B.md"), ctrl.visibleBaseRows().map { it.path })
        ctrl.updateBaseFilterQuery("")
        ctrl.toggleBaseSort("rating")
        assertEquals(listOf("Notes/A.md", "Notes/B.md"), ctrl.visibleBaseRows().map { it.path })
        ctrl.toggleBaseSort("rating")
        assertEquals(listOf("Notes/B.md", "Notes/A.md"), ctrl.visibleBaseRows().map { it.path })
        ctrl.toggleBaseSort("rating")
        assertEquals("", ctrl.state.baseSortColumn)

        // Read-only guards (file.* and formula)
        assertFalse(ctrl.editBaseCell("Notes/A.md", "file.name", "Hack"))
        assertFalse(ctrl.editBaseCell("Notes/A.md", "formula.score", "999"))
        assertFalse(ctrl.state.baseDirty)

        // Add row traversal & duplicate guards
        assertFalse(ctrl.addBaseRow("../evil.md"))
        assertFalse(ctrl.addBaseRow("Notes/a.md"))
        assertTrue(ctrl.addBaseRow("Notes/Nowa pozycja ąćę"))
        assertTrue(ctrl.state.baseDirty)
        assertTrue(ctrl.visibleBaseRows().any { it.path == "Notes/Nowa pozycja ąćę.md" })

        // Inline cell edit marks dirty
        assertTrue(ctrl.editBaseCell("Notes/A.md", "title", "Krew elfów"))
        assertEquals("Krew elfów", ctrl.visibleBaseRows().first { it.path == "Notes/A.md" }.cells.toMap()["title"])

        // Failed save preserves dirty state & pending edits and surfaces real backend error
        engine.baseSaveCellsResponse = RpcResponse(
            false,
            """{"code":"conflict","message":"Wartość zmieniła się na dysku"}""",
            "Wartość zmieniła się na dysku",
        )
        assertFalse(ctrl.saveBaseChanges())
        assertTrue(ctrl.state.baseDirty, "Failed save MUST preserve baseDirty=true")
        assertTrue(ctrl.state.basePendingCellEdits.containsKey("Notes/A.md" to "title"))
        assertTrue(ctrl.state.baseSaveError.contains("Wartość zmieniła się na dysku"))

        // Retry with succeeding backend clears dirty & sends expectedValue
        engine.baseSaveCellsResponse = RpcResponse(true, """{"ok":true}""")
        assertTrue(ctrl.saveBaseChanges())
        assertFalse(ctrl.state.baseDirty)
        assertTrue(ctrl.state.basePendingCellEdits.isEmpty())
        val saveCellsCall = engine.calls.last { it.kind == "rpc" && it.name == "bases.saveCells" }
        val payload = JSONObject(saveCellsCall.payload)
        assertEquals("Notes/A.md", payload.getString("pageId"))
        assertEquals("title", payload.getString("key"))
        assertEquals("Krew elfów", payload.getString("value"))
        assertEquals("Wiedźmin", payload.getString("expectedValue"))

        // Delete row & save triggers bases.save
        assertTrue(ctrl.deleteBaseRow("Notes/B.md"))
        assertTrue(ctrl.saveBaseChanges())
        assertTrue(engine.calls.any { it.kind == "rpc" && it.name == "bases.save" })
    }

    @Test
    fun pdfHostEffectValidatesVaultJailPngSignatureHonestErrorsAndAppLockClear() {
        val engine = FakeWave1Engine()
        val ctrl = BrulionMobileController(engine, initialLocale = MobileLocale.Pl)
        ctrl.updatePdfViewerPath("Docs/Raport Łódź.pdf")
        ctrl.refreshDestinationData(MobileDestination.Pdf)

        // Prev / Next page & Zoom clamped
        ctrl.pdfPrevPage()
        assertEquals(1, ctrl.state.pdfCurrentPage)
        repeat(10) { ctrl.pdfNextPage() }
        assertEquals(5, ctrl.state.pdfCurrentPage)
        ctrl.pdfZoomIn()
        assertEquals(125, ctrl.state.pdfZoomPercent)
        ctrl.pdfZoomOut()
        ctrl.pdfZoomOut()
        assertEquals(75, ctrl.state.pdfZoomPercent)

        // Vault-jail blocks traversal/absolute/scheme paths before calling hostEffect
        for (bad in listOf("../secret.pdf", "/etc/passwd", "file:///a.pdf", "C:/win/a.pdf", "a\\b.pdf")) {
            engine.calls.clear()
            val rep = ctrl.renderPdfPageWithHostEffect(path = bad)
            assertFalse(rep.ok)
            assertTrue(engine.calls.none { it.kind == "hostEffect" }, "Must not invoke hostEffect for bad path=$bad")
            assertNull(ctrl.state.pdfRenderedPngBytes)
            assertTrue(ctrl.state.pdfRenderError.contains("notatnik", ignoreCase = true))
        }

        // Valid PNG passes 8-byte signature + IHDR validation
        val validPng = validTinyPngBytes()
        val validB64 = Base64.getEncoder().encodeToString(validPng)
        engine.hostEffectResponse = RpcResponse(
            true,
            BrulionJson.objectOf("renderer" to "pdftoppm", "width" to 1, "height" to 1, "pngBase64" to validB64),
        )
        val okRep = ctrl.renderPdfPageWithHostEffect(path = "Docs/Raport Łódź.pdf", page = 2, zoomPercent = 100)
        assertTrue(okRep.ok)
        assertNotNull(ctrl.state.pdfRenderedPngBytes)
        assertContentEquals(validPng, ctrl.state.pdfRenderedPngBytes)
        assertEquals(1, ctrl.state.pdfRenderedWidth)
        assertEquals(1, ctrl.state.pdfRenderedHeight)
        assertEquals("", ctrl.state.pdfRenderError)

        // Spoofed JPEG / HTML bytes MUST fail closed and clear stale image
        val spoofedJpeg = Base64.getEncoder().encodeToString(byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte()) + ByteArray(32))
        engine.hostEffectResponse = RpcResponse(true, BrulionJson.objectOf("pngBase64" to spoofedJpeg))
        assertFalse(ctrl.renderPdfPageWithHostEffect(path = "Docs/Raport Łódź.pdf").ok)
        assertNull(ctrl.state.pdfRenderedPngBytes, "Stale image must be cleared on invalid PNG signature")
        assertTrue(ctrl.state.pdfRenderError.contains("PNG"))

        val spoofedSvg = Base64.getEncoder().encodeToString("<svg xmlns='http://www.w3.org/2000/svg'></svg>".encodeToByteArray())
        engine.hostEffectResponse = RpcResponse(true, BrulionJson.objectOf("pngBase64" to spoofedSvg))
        assertFalse(ctrl.renderPdfPageWithHostEffect(path = "Docs/Raport Łódź.pdf").ok)
        assertNull(ctrl.state.pdfRenderedPngBytes)

        // Missing renderer binary surfaces honest EN/PL/DE error
        engine.hostEffectResponse = RpcResponse(
            false,
            """{"code":"host_pdf_renderer_unavailable","message":"missing pdftoppm"}""",
            "missing pdftoppm",
        )
        for (loc in listOf(MobileLocale.En, MobileLocale.Pl, MobileLocale.De)) {
            ctrl.setLocale(loc)
            assertFalse(ctrl.renderPdfPageWithHostEffect(path = "Docs/Raport Łódź.pdf").ok)
            assertNull(ctrl.state.pdfRenderedPngBytes)
            assertEquals(BrulionMobileI18n.t(loc, "pdf.renderer_unavailable"), ctrl.state.pdfRenderError)
        }

        // App Lock clears previously rendered image and refuses render
        engine.hostEffectResponse = RpcResponse(true, BrulionJson.objectOf("pngBase64" to validB64))
        assertTrue(ctrl.renderPdfPageWithHostEffect(path = "Docs/Raport Łódź.pdf").ok)
        assertNotNull(ctrl.state.pdfRenderedPngBytes)
        ctrl.lockAppNow()
        assertNull(ctrl.state.pdfRenderedPngBytes, "App Lock must clear rendered PDF PNG bytes")
        assertFalse(ctrl.renderPdfPageWithHostEffect(path = "Docs/Raport Łódź.pdf").ok)
    }

    @Test
    fun composeUiRendersWave1OutlinerBasesAndPdfWithoutRawJson() = runDesktopComposeUiTest(width = 412, height = 915) {
        val engine = FakeWave1Engine()
        val ctrl = BrulionMobileController(engine, initialLocale = MobileLocale.Pl)
        setContent { BrulionMobileApp(controller = ctrl) }

        // 1. Outliner & Source mode UI
        ctrl.openPage("Notes/Plan Łódź.md")
        waitForIdle()
        assertTrue(onAllNodesWithTag("editor-mode-outliner-btn").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("editor-mode-source-btn").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("editor-frontmatter-card").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("editor-indent-btn").fetchSemanticsNodes().isNotEmpty())
        assertNoRawJsonDump(collectAllTexts(onNodeWithTag("phone-shell").fetchSemanticsNode()), "NoteEditorOutliner")

        onNodeWithTag("editor-mode-source-btn").performClick()
        waitForIdle()
        assertTrue(ctrl.state.editorSourceMode)
        assertTrue(onAllNodesWithTag("editor-source-input").fetchSemanticsNodes().isNotEmpty())

        // 2. Editable Bases UI
        ctrl.navigate(MobileDestination.Bases)
        ctrl.evaluateBase("Bazy/Test.base")
        waitForIdle()
        assertTrue(onAllNodesWithTag("bases-filter-input").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("bases-add-row-btn").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("bases-save-btn").fetchSemanticsNodes().isNotEmpty())
        assertNoRawJsonDump(collectAllTexts(onNodeWithTag("phone-shell").fetchSemanticsNode()), "BasesEditable")

        // 3. Host-wired PDF viewer UI
        ctrl.updatePdfViewerPath("Docs/Raport Łódź.pdf")
        ctrl.navigate(MobileDestination.Pdf)
        waitForIdle()
        assertTrue(onAllNodesWithTag("pdf-prev-page-btn").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("pdf-next-page-btn").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("pdf-zoom-in-btn").fetchSemanticsNodes().isNotEmpty())
        assertTrue(onAllNodesWithTag("pdf-render-effect-btn").fetchSemanticsNodes().isNotEmpty())
        assertNoRawJsonDump(collectAllTexts(onNodeWithTag("phone-shell").fetchSemanticsNode()), "PdfHostViewer")
    }
}
