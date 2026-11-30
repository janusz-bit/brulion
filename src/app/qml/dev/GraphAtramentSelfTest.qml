pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// GraphAtramentSelfTest — dev: the link graph drawn by Atrament (docs/ATRAMENT.md "Views of the
// notebook", Graph; qml/planning/GraphAtramentCanvas.qml over views/atrament/graphview.h) in the
// real app, headless (`brulion --demo --route graph --editor-script graph-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_graph and _graph_phone; GraphView loads it when the
// graph is Atrament's). With real clicks and taps through the window: the nodes drawn by Atrament, a
// node clicked opening its page — with a finger, tapped once selecting it (the card), tapped again
// opening it.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// GraphView, its model, the graph drawn by Atrament.
    property Item graphView
    property GraphModel model
    property AtramentView list

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)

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
    function partRect(row: int, part: string): rect {
        test._rect = test.list.viewPartRect(row, part)
        return test._rect
    }

    function selected(): string { return QmlCall.text(QmlCall.get(test.graphView, "selectedId")) }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.model.nodeCount > 1 && !test.model.settling && test.partRect(0, "node").width > 0)
        if (test.at()) {
            test.check(test.partRect(0, "node").width > 0, "the graph's nodes are drawn by Atrament: " + test.model.nodeCount)
            const r = test.partRect(0, "node")
            events.mouseClick(test.list, r.x + r.width / 2, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(Theme.touchUi ? test.selected() !== "" : AppController.currentView !== "graph")
        if (test.at()) {
            if (Theme.touchUi) {
                test.check(test.selected() !== "", "a tap on a node selects it (its card): " + test.selected())
                const r = test.partRect(0, "node")
                events.mouseClick(test.list, r.x + r.width / 2, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
            } else {
                test.check(AppController.currentView !== "graph", "a click on a node opens it: " + AppController.currentView)
            }
        }
        if (test.at())
            test.waitFor(AppController.currentView !== "graph")
        if (test.at())
            test.check(AppController.currentView !== "graph", "the node opened: " + AppController.currentView)
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.model !== null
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
