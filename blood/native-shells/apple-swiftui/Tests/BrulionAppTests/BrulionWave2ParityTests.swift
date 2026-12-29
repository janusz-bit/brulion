import CoreGraphics
import Foundation
import XCTest
@testable import BrulionApp

final class BrulionWave2ParityTests: XCTestCase {
    // MARK: - 1. Interactive Canvas & Graph (Pan/Zoom/HitTest/CRUD/Conflict/Dirty Guards)

    @MainActor
    func testWave2CanvasPanZoomHitTestCrudPersistenceAndConflictGuards() throws {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("brulion-apple-w2-canvas-\(UUID().uuidString)")
        let configDir = tempRoot.appendingPathComponent("cfg")
        let dataDir = tempRoot.appendingPathComponent("data")
        let vaultDir = tempRoot.appendingPathComponent("vault")
        try fm.createDirectory(at: configDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: vaultDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let session1 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { session1.close() }
        _ = try session1.rpc(
            method: "vault.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        _ = try session1.rpc(
            method: "page.create",
            paramsJson: "{\"path\":\"Notatki/Łódź.md\",\"content\":\"# Łódź\\nZażółć gęślą jaźń — ąćęłńóśźż.\\n\"}"
        )

        let seedCanvas = "{\"nodes\":[{\"id\":\"n0\",\"type\":\"text\",\"x\":10,\"y\":20,\"width\":180,\"height\":80,\"text\":\"Start — żółć\"}],\"edges\":[]}"
        _ = try session1.rpc(
            method: "canvas.save",
            paramsJson: "{\"path\":\"Plan.canvas\",\"json\":\"\(BrulionFFIBridge.jsonEscape(seedCanvas))\"}"
        )
        _ = try session1.rpc(
            method: "canvas.save",
            paramsJson: "{\"path\":\"Druga.canvas\",\"json\":\"\(BrulionFFIBridge.jsonEscape(seedCanvas))\"}"
        )

        let vm = BrulionViewModel(bridge: session1, autoBootstrap: false)
        vm.loadDestinationData(.canvas)
        vm.selectCanvas(path: "Plan.canvas")
        XCTAssertEqual(vm.activeCanvasDocument?.nodes.count, 1)
        XCTAssertFalse(vm.isCanvasDirty)

        // Pan / Zoom clamping & non-finite resilience
        vm.canvasPanBy(dx: 40, dy: -20)
        XCTAssertEqual(vm.canvasViewport.panX, 40, accuracy: 0.001)
        XCTAssertEqual(vm.canvasViewport.panY, -20, accuracy: 0.001)
        vm.canvasPanBy(dx: .nan, dy: .infinity)
        XCTAssertEqual(vm.canvasViewport.panX, 40, accuracy: 0.001)
        vm.canvasSetZoom(10.0)
        XCTAssertEqual(vm.canvasViewport.zoom, BrulionViewportState.maxZoom, accuracy: 0.001)
        vm.canvasSetZoom(0.01)
        XCTAssertEqual(vm.canvasViewport.zoom, BrulionViewportState.minZoom, accuracy: 0.001)
        vm.canvasResetViewport()
        XCTAssertEqual(vm.canvasViewport.zoom, 1.0, accuracy: 0.001)
        XCTAssertEqual(vm.canvasViewport.panX, 0.0, accuracy: 0.001)

        // Hit-test selection with pan/zoom applied
        vm.canvasPanBy(dx: 100, dy: 50)
        vm.canvasSetZoom(2.0)
        // n0 is at world (10..190, 20..100) -> screen (120..480, 90..250)
        let hit = vm.hitTestAndSelectCanvasNode(screenPoint: CGPoint(x: 150, y: 120))
        XCTAssertEqual(hit?.id, "n0")
        XCTAssertEqual(vm.selectedCanvasNodeId, "n0")
        XCTAssertNil(vm.hitTestAndSelectCanvasNode(screenPoint: CGPoint(x: 5, y: 5)))
        vm.canvasResetViewport()

        // Node CRUD + URL/path safety checks
        XCTAssertFalse(vm.addCanvasNode(kind: "file", labelOrFile: "../escape.md", x: 0, y: 0))
        XCTAssertFalse(vm.addCanvasNode(kind: "link", labelOrFile: "javascript:alert(1)", x: 0, y: 0))
        XCTAssertTrue(vm.addCanvasNode(kind: "file", labelOrFile: "Notatki/Łódź.md", x: 240, y: 30))
        let fileNodeId = try XCTUnwrap(vm.selectedCanvasNodeId)
        XCTAssertTrue(vm.addCanvasNode(kind: "link", labelOrFile: "https://example.org/brulion", x: 240, y: 160))
        let linkNodeId = try XCTUnwrap(vm.selectedCanvasNodeId)
        XCTAssertTrue(vm.isCanvasDirty)

        // Edge CRUD + invalid endpoint/self-loop guards
        XCTAssertFalse(vm.addCanvasEdge(fromNode: "n0", toNode: "n0", label: "self"))
        XCTAssertFalse(vm.addCanvasEdge(fromNode: "n0", toNode: "missing", label: "bad"))
        XCTAssertTrue(vm.addCanvasEdge(fromNode: "n0", toNode: fileNodeId, label: "prowadzi do ąćęłńóśźż"))
        XCTAssertTrue(vm.addCanvasEdge(fromNode: fileNodeId, toNode: linkNodeId, label: "ref"))
        XCTAssertEqual(vm.activeCanvasDocument?.edges.count, 2)

        // Dirty-buffer guard: switching canvases while dirty MUST NOT discard unsaved edits
        vm.selectCanvas(path: "Druga.canvas")
        XCTAssertEqual(vm.selectedCanvasPath, "Plan.canvas")
        XCTAssertTrue(vm.isCanvasDirty)
        XCTAssertEqual(vm.canvasSaveError, vm.a11y(.canvasErrorDirtySwitch))

        // Delete linkNodeId removes incident edge automatically (no dangling edges)
        XCTAssertTrue(vm.deleteCanvasNode(id: linkNodeId))
        XCTAssertEqual(vm.activeCanvasDocument?.edges.count, 1)

        // Move & update node
        XCTAssertTrue(vm.moveCanvasNode(id: fileNodeId, x: 300, y: 45))
        XCTAssertTrue(vm.updateCanvasNode(id: "n0", textOrLabel: "Zaktualizowany węzeł: ąćęłńóśźż"))

        // Simulated backend failure preserves dirty flag and local edits
        vm.saveCanvasOverride = { _, _ in
            BrulionRpcResponse(status: .rpcError, json: "{\"code\":\"io_error\",\"message\":\"disk full\"}")
        }
        let failSave = vm.saveActiveCanvas()
        XCTAssertFalse(failSave.isSuccess)
        XCTAssertTrue(vm.isCanvasDirty)
        XCTAssertNotNil(vm.canvasSaveError)
        vm.saveCanvasOverride = nil

        // Conflict guard: simulate external modification on disk before saving
        let externalJson = "{\"nodes\":[{\"id\":\"ext\",\"type\":\"text\",\"x\":0,\"y\":0,\"width\":120,\"height\":60,\"text\":\"External edit\"}],\"edges\":[]}"
        _ = try session1.rpc(
            method: "canvas.save",
            paramsJson: "{\"path\":\"Plan.canvas\",\"json\":\"\(BrulionFFIBridge.jsonEscape(externalJson))\"}"
        )
        let conflictOutcome = vm.saveActiveCanvas(forceOverwrite: false)
        XCTAssertFalse(conflictOutcome.isSuccess)
        XCTAssertTrue(vm.isCanvasDirty, "Conflict must preserve local unsaved changes")
        XCTAssertEqual(vm.canvasSaveError, vm.a11y(.canvasErrorConflict))

        // Explicit forceOverwrite saves cleanly to disk
        let savedOutcome = vm.saveActiveCanvas(forceOverwrite: true)
        XCTAssertTrue(savedOutcome.isSuccess, "saveActiveCanvas failed: \(savedOutcome)")
        XCTAssertFalse(vm.isCanvasDirty)
        XCTAssertNil(vm.canvasSaveError)

        // Activate file node opens the linked Polish note
        let actOutcome = vm.activateCanvasNode(id: fileNodeId)
        XCTAssertTrue(actOutcome.isSuccess)
        XCTAssertEqual(vm.selectedDestination, .page)
        XCTAssertEqual(vm.activePageId, "Notatki/Łódź.md")
        XCTAssertTrue(vm.editorContent.contains("ąćęłńóśźż"))

        // Close and reopen disk session to verify real disk persistence of nodes & edges
        session1.close()
        let session2 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { session2.close() }
        _ = try session2.rpc(
            method: "vault.open",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        let vm2 = BrulionViewModel(bridge: session2, autoBootstrap: false)
        vm2.selectCanvas(path: "Plan.canvas")
        let reloaded = try XCTUnwrap(vm2.activeCanvasDocument)
        XCTAssertEqual(reloaded.nodes.count, 2)
        XCTAssertEqual(reloaded.edges.count, 1)
        XCTAssertTrue(reloaded.nodes.contains(where: { $0.text.contains("ąćęłńóśźż") }))
        XCTAssertTrue(reloaded.edges.contains(where: { $0.label.contains("ąćęłńóśźż") }))
    }

    @MainActor
    func testWave2GraphLayoutPanZoomHitTestAndActivation() throws {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-w2-graph")
        vm.createNewNote(title: "Kraków", content: "# Kraków\nLink do [[Gdańsk]].\n")
        vm.createNewNote(title: "Gdańsk", content: "# Gdańsk\nPowrót do [[Kraków]].\n")

        vm.loadDestinationData(.graph)
        XCTAssertGreaterThanOrEqual(vm.graphLayoutNodes.count, 2)

        vm.graphPanBy(dx: 25, dy: -15)
        vm.graphZoomBy(0.5)
        XCTAssertEqual(vm.graphViewport.zoom, 1.5, accuracy: 0.001)
        let targetNode = try XCTUnwrap(vm.graphLayoutNodes.first(where: { $0.id == "Kraków.md" }))
        let screenPt = vm.graphViewport.worldToScreen(x: targetNode.x, y: targetNode.y)
        let hit = vm.hitTestAndSelectGraphNode(screenPoint: screenPt)
        XCTAssertEqual(hit?.id, "Kraków.md")
        XCTAssertEqual(vm.selectedGraphNodeId, "Kraków.md")

        // Traversal path rejected
        XCTAssertFalse(vm.activateGraphNode(id: "../etc/passwd").isSuccess)

        // Valid node activation opens note
        let opened = vm.activateGraphNode(id: "Kraków.md")
        XCTAssertTrue(opened.isSuccess)
        XCTAssertEqual(vm.selectedDestination, .page)
        XCTAssertEqual(vm.activePageId, "Kraków.md")

        vm.graphResetViewport()
        XCTAssertEqual(vm.graphViewport.zoom, 1.0, accuracy: 0.001)
        XCTAssertEqual(vm.graphViewport.panX, 0.0, accuracy: 0.001)
    }

    // MARK: - 2. Bounded Declarative Extension ViewTree Renderer & Command Dispatch

    @MainActor
    func testWave2ExtensionViewTreeDecodingCapsActionsAndFailClosed() {
        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.bootstrap(vaultPath: "/brulion-apple-w2-ext")

        // Rich nested ViewTree with Polish UTF-8, interactive controls, and safe link
        let treeJson = """
        {
          "extId": "nawyki",
          "viewId": "overview",
          "title": "Nawyki — żółć",
          "tree": {
            "type": "column",
            "children": [
              {"id": "hdr", "type": "heading", "text": "Przegląd nawyków (ąćęłńóśźż)"},
              {"id": "row1", "type": "row", "children": [
                {"id": "b1", "type": "badge", "text": "Seria", "value": "7 dni", "tone": "success"},
                {"id": "p1", "type": "progress", "title": "Cel", "value": 3, "max": 5}
              ]},
              {"id": "in1", "type": "input", "title": "Nowy nawyk", "value": "Bieganie"},
              {"id": "tg1", "type": "toggle", "text": "Przypomnienia", "checked": true, "action": "nawyki.toggleReminder"},
              {"id": "btn1", "type": "button", "text": "Odśwież", "action": "nawyki.summary"},
              {"id": "lnk1", "type": "link", "text": "Otwórz Welcome", "target": "Welcome.md"}
            ]
          }
        }
        """
        let decoded = vm.loadExtensionViewTreeJson(treeJson, extId: "nawyki", viewId: "overview")
        XCTAssertTrue(decoded.isOk)
        XCTAssertNotNil(vm.extensionViewTreeRoot)
        XCTAssertEqual(vm.extensionViewTitle, "Nawyki — żółć")
        XCTAssertEqual(vm.extensionViewInputs["in1"], "Bieganie")
        XCTAssertEqual(vm.extensionViewToggles["tg1"], true)

        vm.setExtensionViewInput(controlId: "in1", value: "Ćwiczenia łódź")
        vm.toggleExtensionViewControl(controlId: "tg1", value: false)
        XCTAssertEqual(vm.extensionViewInputs["in1"], "Ćwiczenia łódź")
        XCTAssertEqual(vm.extensionViewToggles["tg1"], false)

        // Safe link opens note; unsafe link fails closed
        XCTAssertTrue(vm.activateExtensionViewLink(target: "Welcome.md").isSuccess)
        XCTAssertFalse(vm.activateExtensionViewLink(target: "javascript:alert(1)").isSuccess)
        XCTAssertFalse(vm.activateExtensionViewLink(target: "../secret.md").isSuccess)

        // Unsafe link embedded in ViewTree JSON rejected at decode time
        let unsafeTree = "{\"type\":\"column\",\"children\":[{\"type\":\"link\",\"text\":\"XSS\",\"target\":\"javascript:alert(1)\"}]}"
        let unsafeRes = vm.loadExtensionViewTreeJson(unsafeTree, extId: "evil", viewId: "v1")
        XCTAssertFalse(unsafeRes.isOk)
        XCTAssertEqual(unsafeRes.errorCode, "view_tree_unsafe_link")

        // Depth cap (>16) fails closed with localized EN/PL/DE error
        var deepJson = "{\"type\":\"text\",\"text\":\"leaf\"}"
        for _ in 0..<20 {
            deepJson = "{\"type\":\"column\",\"children\":[\(deepJson)]}"
        }
        for loc in [BrulionLocale.en, BrulionLocale.pl, BrulionLocale.de] {
            vm.setLocale(loc)
            let deepRes = vm.loadExtensionViewTreeJson(deepJson, extId: "deep", viewId: "v1")
            XCTAssertFalse(deepRes.isOk)
            XCTAssertEqual(deepRes.errorCode, "view_tree_max_depth_exceeded")
            XCTAssertEqual(vm.extensionViewErrorMessage, vm.a11y(.extErrorMaxDepth))
        }

        // Node count cap (>512) fails closed
        let manyItems = (0..<520).map { "{\"type\":\"text\",\"text\":\"i\($0)\"}" }.joined(separator: ",")
        let hugeTree = "{\"type\":\"column\",\"children\":[\(manyItems)]}"
        let hugeRes = vm.loadExtensionViewTreeJson(hugeTree, extId: "huge", viewId: "v1")
        XCTAssertFalse(hugeRes.isOk)
        XCTAssertTrue(
            hugeRes.errorCode == "view_tree_max_children_exceeded"
                || hugeRes.errorCode == "view_tree_max_nodes_exceeded"
        )

        // Blood ExtensionViewResult shape ({ ext_id, view_id, title, stats, rows }) promotes cleanly
        let bloodResult = "{\"ext_id\":\"nawyki\",\"view_id\":\"overview\",\"title\":\"Nawyki\",\"stats\":[{\"label\":\"Aktywne\",\"value\":\"4\"}],\"rows\":[\"Bieganie — ąćęłńóśźż\"]}"
        let bloodDecoded = vm.loadExtensionViewTreeJson(bloodResult)
        XCTAssertTrue(bloodDecoded.isOk)
        XCTAssertTrue(vm.extensionViewFlatNodes.contains(where: { $0.text.contains("ąćęłńóśźż") }))

        // Action dispatch via extensions.runCommand + honest fail-closed host_sandbox_vm_required
        var capturedCmd: (ext: String, cmd: String, args: String)?
        vm.extensionCommandOverride = { ext, cmd, args in
            capturedCmd = (ext, cmd, args)
            return BrulionRpcResponse(
                status: .rpcError,
                json: "{\"ok\":false,\"error_code\":\"host_sandbox_vm_required\",\"message\":\"Luau/WASM VM missing\"}"
            )
        }
        for loc in [BrulionLocale.en, BrulionLocale.pl, BrulionLocale.de] {
            vm.setLocale(loc)
            let cmdOut = vm.invokeExtensionViewAction(extId: "custom-lua", actionId: "run.task", args: "{\"k\":\"żółć\"}")
            XCTAssertFalse(cmdOut.isSuccess)
            XCTAssertEqual(capturedCmd?.ext, "custom-lua")
            XCTAssertEqual(capturedCmd?.cmd, "run.task")
            XCTAssertEqual(vm.extensionViewErrorMessage, vm.a11y(.extErrorSandboxRequired))
            XCTAssertTrue(vm.extensionViewErrorMessage?.contains("host_sandbox_vm_required") == true)
        }
        vm.extensionCommandOverride = nil
    }

    // MARK: - 3. Excalidraw-Compatible Vector DrawingBoard

    @MainActor
    func testWave2ExcalidrawVectorToolsUndoRedoAndDiskRoundTrip() throws {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("brulion-apple-w2-draw-\(UUID().uuidString)")
        let configDir = tempRoot.appendingPathComponent("cfg")
        let dataDir = tempRoot.appendingPathComponent("data")
        let vaultDir = tempRoot.appendingPathComponent("vault")
        try fm.createDirectory(at: configDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try fm.createDirectory(at: vaultDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let session1 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { session1.close() }
        _ = try session1.rpc(
            method: "vault.create",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )

        let vm = BrulionViewModel(bridge: session1, autoBootstrap: false)
        vm.setDrawingTool(.pen)
        vm.setDrawingStrokeColor("#ff7a66")
        vm.setDrawingFillColor("#2a1715")
        vm.setDrawingStrokeWidth(3.5)

        XCTAssertNotNil(vm.drawingAddFreehandStroke(points: [CGPoint(x: 10, y: 15), CGPoint(x: 45, y: 55)]))
        let rect = try XCTUnwrap(vm.drawingAddRect(x: 80, y: 40, width: 120, height: 60))
        XCTAssertNotNil(vm.drawingAddEllipse(x: 220, y: 40, width: 70, height: 50))
        XCTAssertNotNil(vm.drawingAddArrow(x1: 200, y1: 70, x2: 220, y2: 65))
        let polishText = "Zażółć gęślą jaźń — ąćęłńóśźż / ĄĆĘŁŃÓŚŹŻ"
        let textEl = try XCTUnwrap(vm.drawingAddText(x: 30, y: 140, text: polishText))
        XCTAssertEqual(vm.drawingDocument.elements.count, 5)
        XCTAssertTrue(vm.drawingDocument.isDirty)

        // Selection hit-test, move, delete, undo, redo
        let selected = vm.drawingSelectElement(at: CGPoint(x: 100, y: 60))
        XCTAssertEqual(selected?.id, rect.id)
        XCTAssertTrue(vm.drawingMoveSelected(dx: 15, dy: -10))
        let movedRect = try XCTUnwrap(vm.drawingDocument.elements.first(where: { $0.id == rect.id }))
        XCTAssertEqual(movedRect.x, 95, accuracy: 0.001)
        XCTAssertEqual(movedRect.y, 30, accuracy: 0.001)

        XCTAssertTrue(vm.drawingDeleteSelected())
        XCTAssertEqual(vm.drawingDocument.elements.count, 4)
        XCTAssertTrue(vm.drawingUndo())
        XCTAssertEqual(vm.drawingDocument.elements.count, 5)
        XCTAssertTrue(vm.drawingRedo())
        XCTAssertEqual(vm.drawingDocument.elements.count, 4)
        XCTAssertTrue(vm.drawingUndo())
        XCTAssertEqual(vm.drawingDocument.elements.count, 5)

        // Excalidraw v2 round-trip (preserving Polish UTF-8 & skipping isDeleted elements)
        let excalidrawJson = vm.exportDrawingExcalidrawV2()
        XCTAssertTrue(excalidrawJson.contains("\"type\":\"excalidraw\""))
        XCTAssertTrue(excalidrawJson.contains("\"version\":2"))
        XCTAssertTrue(excalidrawJson.contains(polishText))

        var roundTrippedDoc = BrulionDrawingDocument()
        let loadRes = roundTrippedDoc.loadFromJson(excalidrawJson)
        XCTAssertTrue(loadRes.ok, "Excalidraw v2 load failed: \(loadRes.errorMessage ?? "")")
        XCTAssertEqual(roundTrippedDoc.elements.count, 5)
        XCTAssertEqual(roundTrippedDoc.elements.first(where: { $0.id == textEl.id })?.text, polishText)

        // Deleted elements in Excalidraw v2 are skipped; malformed JSON fails honestly
        let withDeleted = "{\"type\":\"excalidraw\",\"version\":2,\"elements\":[{\"id\":\"d1\",\"type\":\"rectangle\",\"x\":0,\"y\":0,\"width\":10,\"height\":10,\"isDeleted\":true},{\"id\":\"k1\",\"type\":\"text\",\"x\":5,\"y\":5,\"width\":40,\"height\":20,\"text\":\"Żółć\"}]}"
        XCTAssertTrue(roundTrippedDoc.loadFromJson(withDeleted).ok)
        XCTAssertEqual(roundTrippedDoc.elements.count, 1)
        XCTAssertEqual(roundTrippedDoc.elements[0].text, "Żółć")
        XCTAssertFalse(vm.importDrawingJson("{not valid json"))

        // Persist .drawing.json v1 to disk and reload across session reopen
        let polishDrawingPath = "Drawings/Schemat-Łódź.drawing.json"
        let saveOut = vm.saveDrawingDocument(path: polishDrawingPath)
        XCTAssertTrue(saveOut.isSuccess, "saveDrawingDocument failed: \(saveOut)")
        XCTAssertFalse(vm.drawingDocument.isDirty)

        session1.close()
        let session2 = try BrulionFFIBridge.openDisk(configDir: configDir.path, dataDir: dataDir.path)
        defer { session2.close() }
        _ = try session2.rpc(
            method: "vault.open",
            paramsJson: "{\"path\":\"\(BrulionFFIBridge.jsonEscape(vaultDir.path))\"}"
        )
        let vm2 = BrulionViewModel(bridge: session2, autoBootstrap: false)
        let loadOut = vm2.loadDrawingDocument(path: polishDrawingPath)
        XCTAssertTrue(loadOut.isSuccess, "loadDrawingDocument failed: \(loadOut)")
        XCTAssertEqual(vm2.drawingDocument.elements.count, 5)
        XCTAssertTrue(vm2.drawingDocument.elements.contains(where: { $0.kind == .text && $0.text == polishText }))
        XCTAssertTrue(vm2.drawingDocument.elements.contains(where: { $0.kind == .arrow }))
        XCTAssertTrue(vm2.drawingDocument.elements.contains(where: { $0.kind == .ellipse }))
    }

    // MARK: - 4. Code Mode Unified Git-Diff Viewer & Host-Wired PTY Panel + App Lock Scrub

    @MainActor
    func testWave2UnifiedGitDiffParserAndMultiFileSelection() throws {
        let sampleDiff = """
        diff --git a/src/notatki_łódź.swift b/src/notatki_łódź.swift
        index 1111111..2222222 100644
        --- a/src/notatki_łódź.swift
        +++ b/src/notatki_łódź.swift
        @@ -1,3 +1,4 @@
         let title = "Brulion"
        -let oldText = "Stary wpis"
        +let newText = "Zażółć gęślą jaźń — ąćęłńóśźż"
        +let ok = true
         print(title)
        diff --git a/nowy.md b/nowy.md
        new file mode 100644
        --- /dev/null
        +++ b/nowy.md
        @@ -0,0 +1,2 @@
        +# Nowy plik
        +Treść z polskimi znakami
        """

        let vm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        vm.loadCodeDiff(sampleDiff)
        XCTAssertEqual(vm.codeDiffFiles.count, 2)

        let first = try XCTUnwrap(vm.selectedCodeDiffFile)
        XCTAssertEqual(first.displayPath, "src/notatki_łódź.swift")
        XCTAssertEqual(first.status, "modified")
        XCTAssertEqual(first.additions, 2)
        XCTAssertEqual(first.deletions, 1)
        XCTAssertEqual(first.hunks.count, 1)
        XCTAssertTrue(first.allLines.contains(where: { $0.kind == .added && $0.text.contains("ąćęłńóśźż") }))
        XCTAssertTrue(first.allLines.contains(where: { $0.kind == .removed && $0.oldLine == 2 }))
        XCTAssertTrue(first.allLines.contains(where: { $0.kind == .hunkHeader }))

        vm.selectCodeDiffFile(path: "nowy.md")
        XCTAssertEqual(vm.selectedCodeDiffFile?.displayPath, "nowy.md")
        XCTAssertEqual(vm.selectedCodeDiffFile?.status, "added")
        XCTAssertEqual(vm.selectedCodeDiffFile?.additions, 2)

        // JSON-wrapped diff payload also parses cleanly
        let wrapped = "{\"diff\":\"\(BrulionFFIBridge.jsonEscape(sampleDiff))\"}"
        XCTAssertEqual(BrulionGitDiffParser.parse(wrapped).count, 2)
    }

    @MainActor
    func testWave2HostWiredPtyFailClosedLiveFlowAndAppLockScrubbing() throws {
        // 1. Fail-closed without Rust FFI across EN / PL / DE
        let unattachedVm = BrulionViewModel(bridge: nil, autoBootstrap: false)
        for loc in [BrulionLocale.en, BrulionLocale.pl, BrulionLocale.de] {
            unattachedVm.setLocale(loc)
            let out = unattachedVm.openPtySession(cols: 100, rows: 30)
            XCTAssertFalse(out.isSuccess)
            XCTAssertEqual(unattachedVm.ptyState, .unavailable)
            XCTAssertEqual(unattachedVm.ptyErrorMessage, unattachedVm.a11y(.ptyErrorHostRequired))
            XCTAssertTrue(unattachedVm.ptyErrorMessage?.contains("host_pty_required") == true)
        }
        // Sending while closed reports pty_not_open honestly
        unattachedVm.setLocale(.pl)
        XCTAssertFalse(unattachedVm.sendPtyInput("echo test\n").isSuccess)
        XCTAssertEqual(unattachedVm.ptyErrorMessage, unattachedVm.a11y(.ptyErrorNotOpen))

        // 2. Host-wired PTY + git_diff lifecycle with live hostEffectHandler
        var capturedEffects: [(kind: String, payload: String)] = []
        let wiredVm = BrulionViewModel(
            bridge: nil,
            autoBootstrap: false,
            hostEffectHandler: { kind, payload in
                capturedEffects.append((kind, payload))
                if kind == "host_process_runtime_required" && payload.contains("\"git_diff\"") {
                    let diffText = "diff --git a/a.md b/a.md\n--- a/a.md\n+++ b/a.md\n@@ -1,1 +1,1 @@\n-old\n+żółć\n"
                    return BrulionRpcResponse(
                        status: .ok,
                        json: "{\"ok\":true,\"diff\":\"\(BrulionFFIBridge.jsonEscape(diffText))\"}"
                    )
                }
                if kind == "host_pty_required" {
                    if payload.contains("\"pty_spawn\"") {
                        return BrulionRpcResponse(
                            status: .ok,
                            json: "{\"ok\":true,\"sessionId\":\"pty-42\",\"cols\":120,\"rows\":40,\"running\":true}"
                        )
                    }
                    if payload.contains("\"pty_write\"") {
                        return BrulionRpcResponse(
                            status: .ok,
                            json: "{\"ok\":true,\"sessionId\":\"pty-42\",\"bytesWritten\":12}"
                        )
                    }
                    if payload.contains("\"pty_read\"") {
                        return BrulionRpcResponse(
                            status: .ok,
                            json: "{\"ok\":true,\"sessionId\":\"pty-42\",\"raw\":\"Zażółć gęślą jaźń\\n\",\"running\":true}"
                        )
                    }
                    if payload.contains("\"pty_resize\"") {
                        return BrulionRpcResponse(
                            status: .ok,
                            json: "{\"ok\":true,\"sessionId\":\"pty-42\",\"cols\":90,\"rows\":25}"
                        )
                    }
                    if payload.contains("\"pty_kill\"") {
                        return BrulionRpcResponse(
                            status: .ok,
                            json: "{\"ok\":true,\"sessionId\":\"pty-42\",\"killed\":true}"
                        )
                    }
                }
                return BrulionRpcResponse(status: .rpcError, json: "{\"code\":\"unexpected\"}")
            }
        )

        XCTAssertTrue(wiredVm.fetchProjectGitDiff(repoPath: "/tmp/repo").isSuccess)
        XCTAssertEqual(wiredVm.codeDiffFiles.count, 1)
        XCTAssertEqual(capturedEffects.last?.kind, "host_process_runtime_required")

        XCTAssertTrue(wiredVm.openPtySession(cols: 120, rows: 40, cwd: "/tmp/repo").isSuccess)
        XCTAssertTrue(wiredVm.ptyIsOpen)
        XCTAssertEqual(wiredVm.ptySessionId, "pty-42")
        XCTAssertTrue(capturedEffects.last?.payload.contains("\"op\":\"pty_spawn\"") == true)

        XCTAssertTrue(wiredVm.sendPtyInput("echo żółć\n").isSuccess)
        XCTAssertTrue(capturedEffects.last?.payload.contains("\"op\":\"pty_write\"") == true)

        XCTAssertTrue(wiredVm.readPtyOutput(timeoutMs: 25).isSuccess)
        XCTAssertTrue(capturedEffects.last?.payload.contains("\"op\":\"pty_read\"") == true)
        XCTAssertTrue(wiredVm.ptyOutputLines.contains(where: { $0.text.contains("Zażółć gęślą jaźń") }))

        XCTAssertTrue(wiredVm.resizePtySession(cols: 90, rows: 25).isSuccess)
        XCTAssertEqual(wiredVm.ptyCols, 90)
        XCTAssertEqual(wiredVm.ptyRows, 25)

        // Populate remaining Wave 2 state before verifying FULL App Lock scrubbing
        wiredVm.applyCanvasDocumentJson(
            path: "Secret.canvas",
            rawJson: "{\"nodes\":[{\"id\":\"s1\",\"type\":\"text\",\"x\":0,\"y\":0,\"width\":100,\"height\":50,\"text\":\"Tajne\"}],\"edges\":[]}"
        )
        wiredVm.applyGraphJson("{\"nodes\":[{\"id\":\"Tajne.md\",\"title\":\"Tajne\",\"degree\":1}],\"edges\":[]}")
        _ = wiredVm.loadExtensionViewTreeJson("{\"type\":\"text\",\"text\":\"Tajne rozszerzenie\"}", extId: "ext", viewId: "v1")
        _ = wiredVm.drawingAddText(x: 10, y: 10, text: "Tajny rysunek")
        wiredVm.ptyInputText = "tajne-haslo"

        wiredVm.lockApp()
        XCTAssertTrue(wiredVm.appLocked)
        XCTAssertNil(wiredVm.activeCanvasDocument, "App Lock must scrub Canvas document")
        XCTAssertTrue(wiredVm.graphLayoutNodes.isEmpty, "App Lock must scrub Graph layout")
        XCTAssertNil(wiredVm.extensionViewTreeRoot, "App Lock must scrub Extension ViewTree")
        XCTAssertTrue(wiredVm.drawingDocument.elements.isEmpty, "App Lock must scrub DrawingBoard")
        XCTAssertTrue(wiredVm.codeDiffFiles.isEmpty, "App Lock must scrub Code diff")
        XCTAssertTrue(wiredVm.ptyOutputLines.isEmpty, "App Lock must scrub PTY output")
        XCTAssertEqual(wiredVm.ptySessionId, "", "App Lock must clear PTY sessionId")
        XCTAssertEqual(wiredVm.ptyInputText, "", "App Lock must scrub PTY input buffer")
        XCTAssertEqual(wiredVm.ptyState, .closed)

        // Every Wave 2 action must refuse while locked
        XCTAssertFalse(wiredVm.openPtySession().isSuccess)
        XCTAssertFalse(wiredVm.fetchProjectGitDiff(repoPath: "/tmp/repo").isSuccess)
        XCTAssertFalse(wiredVm.saveActiveCanvas().isSuccess)
        XCTAssertFalse(wiredVm.invokeExtensionViewAction(extId: "ext", actionId: "cmd").isSuccess)
        XCTAssertFalse(wiredVm.saveDrawingDocument(path: "Drawings/Locked.drawing.json").isSuccess)
    }

    // MARK: - 5. Trilingual EN / PL / DE VoiceOver Key Parity

    func testWave2TrilingualAccessibilityLabelsAndPolishDiacritics() {
        let wave2Keys: [BrulionA11yString] = [
            .canvasZoomOutButton, .canvasZoomInButton, .canvasResetViewportButton,
            .canvasAddNodeButton, .canvasNodeKindPicker, .canvasNodeLabelField,
            .canvasDeleteNodeButton, .canvasAddEdgeButton, .canvasEdgeFromField,
            .canvasEdgeToField, .canvasEdgeLabelField, .canvasDeleteEdgeButton,
            .canvasSaveButton, .canvasDiscardButton, .canvasUnsavedBadge,
            .canvasLockedRedacted, .canvasErrorConflict, .canvasErrorDirtySwitch,
            .canvasErrorSaveFailed,
            .graphZoomOutButton, .graphZoomInButton, .graphResetViewportButton,
            .graphLockedRedacted,
            .extViewIdField, .extViewTreeContainer, .extErrorSandboxRequired,
            .extErrorMaxDepth, .extErrorMaxNodes, .extErrorUnsafeLink, .extErrorAppLocked,
            .auxDrawingToolSelect, .auxDrawingToolPen, .auxDrawingToolRect,
            .auxDrawingToolEllipse, .auxDrawingToolArrow, .auxDrawingToolText,
            .auxDrawingRedoButton, .auxDrawingDeleteSelectedButton, .auxDrawingTextField,
            .auxDrawingPlaceTextButton, .auxDrawingPathField, .auxDrawingLoadButton,
            .auxDrawingExportExcalidrawButton, .auxDrawingImportExcalidrawButton,
            .auxDrawingExcalidrawField, .auxDrawingLockedRedacted,
            .codeDiffHeader, .codeDiffRefreshButton, .codeDiffFilesList,
            .codeDiffLinesViewer, .codeDiffEmpty, .codeDiffLockedRedacted,
            .ptyHeader, .ptyOpenButton, .ptyCloseButton, .ptyReadButton,
            .ptySendButton, .ptyInputField, .ptyOutputViewer, .ptyEmptyOutput,
            .ptyErrorHostRequired, .ptyErrorNotOpen, .ptyErrorAppLocked,
        ]

        var polishCombined = ""
        for locale in BrulionLocale.allCases {
            for key in wave2Keys {
                let text = key.localized(for: locale)
                XCTAssertFalse(text.isEmpty, "Empty text for \(key.rawValue) (\(locale.rawValue))")
                XCTAssertNotEqual(text, key.rawValue, "Raw key leak for \(key.rawValue) (\(locale.rawValue))")
                XCTAssertFalse(text.contains("{"), "Unresolved placeholder in \(key.rawValue) (\(locale.rawValue)): \(text)")
                if locale == .pl {
                    polishCombined.append(text.lowercased())
                }
            }
        }
        for diacritic in ["ą", "ć", "ę", "ł", "ń", "ó", "ś", "ź", "ż"] {
            XCTAssertTrue(
                polishCombined.contains(diacritic),
                "Wave 2 Polish strings missing diacritic '\(diacritic)'"
            )
        }
    }
}
