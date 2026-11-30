pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// BottomNavAtramentSelfTest — dev: the phone's bottom navigation drawn by Atrament (docs/ATRAMENT.md
// step 12; qml/shell/ShellBottomNavAtrament.qml over views/atrament/bottomnav.h) in the real app on a
// phone (`brulion --demo --route journals --editor-script bottomnav-atrament-selftest --atrament-views
// --touch --size 412x915`, ctest tst_views_qml_atrament_bottomnav): the capsule drawn, the current
// view's item the widest, every item at least a touch target, a tap on Tasks opening Tasks and its
// item becoming the current one.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    property AtramentView bar

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property rect _other: Qt.rect(0, 0, 0, 0)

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
    function itemRect(index: int): rect {
        test._rect = test.bar.viewPartRect(index, "item")
        return test._rect
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.itemRect(4).width > 0 && AppController.currentView === "journals")
        if (test.at()) {
            test._other = test.bar.viewPartRect(-1, "capsule")
            test.check(test._other.height > 0 && test._other.x > 0, "the capsule drawn, off the screen's sides: " + test._other.x)
            const journal = test.itemRect(0).width, tasks = test.itemRect(3).width
            test.check(journal > tasks, "the current view's item (Journal) the widest: " + journal + " / " + tasks)
            test.check(tasks >= 48 && test.itemRect(3).height >= 44, "an item a touch target: " + tasks + " × " + test._rect.height)
            test._other = test.itemRect(3)
            const x = test._other.x + test._other.width / 2, y = test._other.y + test._other.height / 2
            events.touchPress(test.bar, x, y)
            events.touchRelease(test.bar, x, y)
        }
        if (test.at())
            test.waitFor(AppController.currentView === "tasks")
        if (test.at())
            test.waitFor(test.itemRect(3).width > test.itemRect(0).width)
        if (test.at()) {
            test.check(AppController.currentView === "tasks", "a tap on Tasks opens Tasks: " + AppController.currentView)
            test.check(test.itemRect(3).width > test.itemRect(0).width, "Tasks' item now the current pill")
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.bar !== null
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
