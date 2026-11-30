pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// DrawingAtramentSelfTest — dev: the drawing editor's paper and elements drawn by Atrament
// (docs/ATRAMENT.md "Views of the notebook", Drawings; qml/drawing/DrawingAtramentPaper.qml over
// views/atrament/drawingpaperview.h) in the real app, headless (`brulion --vault <a folder with
// assets/Diagram.svg> --route '{"view":"drawing","path":"assets/Diagram.svg"}' --editor-script
// drawing-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_drawing and _drawing_phone;
// DrawingView loads it when its paper is Atrament's). The drawing's elements drawn on the layer (the
// canvas over it drawing only what is being made), following the canvas's zoom.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// DrawingView, its canvas, the paper drawn by Atrament.
    property Item drawingView
    property DrawingCanvas canvas
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property real widthBefore: 0
    property int first: -1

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
    /// The first element the layer drew (−1: none).
    function firstDrawn(): int {
        for (let i = 0; i < 64; ++i) {
            test._rect = test.list.viewPartRect(i, "element")
            if (test._rect.width > 0)
                return i
        }
        return -1
    }
    function widthOf(index: int): real {
        test._rect = test.list.viewPartRect(index, "element")
        return test._rect.width
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.canvas.strokeCount > 0 && test.firstDrawn() >= 0)
        if (test.at()) {
            test.first = test.firstDrawn()
            const elsewhere = test.canvas.layerElsewhere
            test.check(test.first >= 0, "the drawing's elements are drawn by Atrament: " + test.canvas.strokeCount)
            test.check(elsewhere, "the canvas draws only what is being made")
            test.widthBefore = test.widthOf(test.first)
            // (Around the element: it stays in view on a phone's narrow canvas too.)
            const cx = test._rect.x + test._rect.width / 2
            const cy = test._rect.y + test._rect.height / 2
            test.canvas.zoomBy(1.5, cx, cy)
        }
        if (test.at())
            test.waitFor(test.widthOf(test.first) > test.widthBefore * 1.3)
        if (test.at()) {
            const w = test.widthOf(test.first)
            test.check(w > test.widthBefore * 1.3, "the layer follows the canvas's zoom: " + test.widthBefore + " → " + w)
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.drawingView !== null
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
