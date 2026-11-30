pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// CanvasAtramentSelfTest — dev: a canvas's groups and edges drawn by Atrament (docs/ATRAMENT.md "Views
// of the notebook", Canvas; qml/canvas/CanvasAtramentBoard.qml over views/atrament/canvasboardview.h)
// in the real app, headless (`brulion --demo --route '{"view":"canvas","path":"Projekty/Plan remontu.canvas"}'
// --editor-script canvas-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_canvas and
// _canvas_phone; CanvasView loads it when its board is Atrament's). The demo's group and edges drawn by
// Atrament (no QML edge), the group where the board puts it, following the board's zoom.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// CanvasView, its board, the groups and edges drawn by Atrament.
    property Item canvasView
    property CanvasEditor board
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property real widthBefore: 0

    DevEvents { id: events }

    function check(ok: bool, what: string): void {
        if (!ok)
            test.failures += 1
        console.log((ok ? "SELFTEST PASS " : "SELFTEST FAIL ") + what)
    }
    function at(): bool {
        return test.stepCursor++ === test.stepTarget
    }
    function waitFor(ready: bool): void {
        test.stepDone = ready
    }
    function part(name: string): rect {
        test._rect = test.list.viewPartRect(test.firstRow(name), name)
        return test._rect
    }
    /// The first row the layer drew a `name` ("group", "edge") of (−1: none).
    function firstRow(name: string): int {
        for (let r = 0; r < 40; ++r) {
            test._rect = test.list.viewPartRect(r, name)
            if (test._rect.width > 0)
                return r
        }
        return -1
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.firstRow("edge") >= 0 && test.firstRow("group") >= 0)
        if (test.at()) {
            const edges = test.firstRow("edge") >= 0
            const groups = test.firstRow("group") >= 0
            const qmlEdges = DevTest.countNamed(test.canvasView, "canvasEdge")
            test.check(edges && groups, "the demo's group and edges are drawn by Atrament")
            test.check(qmlEdges === 0, "no edge of QML's: " + qmlEdges)
            test.widthBefore = test.part("group").width
            test.board.zoomBy(1.5, test.board.width / 2, test.board.height / 2)
        }
        if (test.at())
            test.waitFor(test.part("group").width > test.widthBefore * 1.3)
        if (test.at()) {
            const w = test.part("group").width
            test.check(w > test.widthBefore * 1.3, "the group follows the board's zoom: " + test.widthBefore + " → " + w)
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.canvasView !== null
        onTriggered: {
            if (test.inStep)
                return
            test.inStep = true
            test.stepTarget = test.stepIndex
            test.stepCursor = 0
            test.stepDone = true
            const error = DevTest.callCatching(test, "runSteps")
            test.inStep = false
            if (error !== "")
                test.check(false, "step " + test.stepIndex + " threw: " + error)
            if (test.stepCursor <= test.stepTarget) {
                runner.stop()
                console.log("SELFTEST DONE failures=" + test.failures)
                Qt.exit(test.failures === 0 ? 0 : 1)
                return
            }
            if (!test.stepDone && ++test.waited < 80)
                return
            if (!test.stepDone)
                test.check(false, "step " + test.stepIndex + " timed out")
            test.waited = 0
            test.stepIndex += 1
        }
    }
}
