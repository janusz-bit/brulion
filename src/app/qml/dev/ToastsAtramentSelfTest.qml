pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ToastsAtramentSelfTest — dev: the toasts drawn by Atrament (docs/ATRAMENT.md step 12, the shell's
// slice 3; qml/components/BToastHostAtrament.qml over views/atrament/toasts.h) in the real app
// (`brulion --demo --route journals --editor-script toasts-atrament-selftest --atrament-views
// --size 1280x800`, ctest tst_views_qml_atrament_toasts, and on a phone): two toasts shown, the
// newest at the bottom of the window; the "Undo" pressed (the host's actionTriggered, the toast
// gone) leaving the keyboard where it was, the other one's close button; a toast with a timer
// kept while the pointer is over it, gone once it leaves.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    property AtramentView view
    property BToastHost host

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property point _point: Qt.point(0, 0)
    property int undoId: 0
    property int triggered: 0
    property int _ticks: 0
    property int _duration: 700 // (the hovered toast's own time; longer when a slow build missed it)
    property int _tries: 0
    property int _showStep: 0
    property Item _focus

    DevEvents { id: events }
    Connections {
        target: test.host
        function onActionTriggered(toastId: int) {
            if (toastId === test.undoId)
                test.triggered += 1
        }
    }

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
    // A toast's part by its index among the host's toasts (newest first).
    function partRect(index: int, part: string): rect {
        test._rect = test.view.viewPartRect(index, part)
        return test._rect
    }
    function click(index: int, part: string): void {
        test.partRect(index, part)
        const x = test._rect.x + test._rect.width / 2
        const y = test._rect.y + test._rect.height / 2
        events.mouseClick(test.view, x, y, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function toastCount(): int {
        return test.host.toastCount
    }

    function runSteps(): void {
        if (test.at()) {
            test.host.showToast("Zsynchronizowano 12 plików", "success", "", 0)
            test.undoId = test.host.showToast("Przeniesiono do kosza „Zakupy”", "info", "Cofnij", 0)
        }
        if (test.at())
            test.waitFor(test.partRect(1, "toast").height > 0 && test.partRect(0, "toast").height > 0
                         && test.partRect(0, "action").height > 0 && test.partRect(0, "close").height > 0)
        if (test.at()) {
            const newestY = test.partRect(0, "toast").y
            const olderY = test.partRect(1, "toast").y
            test.check(newestY > olderY, "the newest toast at the bottom: " + newestY + " / " + olderY)
            test._point = test.view.mapToItem(test.host, 0, test.view.height)
            const bottom = test._point.y
            test.check(Math.abs(bottom - (test.host.height - test.host.bottomMargin)) <= 1,
                       "the stack at the window's bottom, as tall as it: " + bottom + " / " + test.host.height)
            test.check(test.view.width <= 480 || Theme.compact, "at most 480 wide: " + test.view.width)
            test.check(test.partRect(0, "action").height > 0, "the newest toast shows its Undo button")
            test._focus = test.view.Window.activeFocusItem
            test.click(0, "action")
        }
        if (test.at())
            test.waitFor(test.triggered > 0 && test.toastCount() === 1)
        if (test.at()) {
            test.check(test.triggered === 1 && test.toastCount() === 1, "the Undo pressed: the host's actionTriggered, the toast gone")
            test.check(test.view.Window.activeFocusItem === test._focus && !test.view.activeFocus,
                       "and the keyboard where it was")
            test.click(0, "close")
        }
        if (test.at())
            test.waitFor(test.toastCount() === 0)
        if (test.at())
            test.check(test.toastCount() === 0, "the close button closes the other one")
        if (test.at()) {
            test._showStep = test.stepIndex
            test.host.showToast("Zostaje pod wskaźnikiem", "warning", "", test._duration)
        }
        if (test.at())
            test.waitFor(test.partRect(0, "toast").height > 0 || test.toastCount() === 0)
        if (test.at()) {
            if (test.toastCount() === 0 && test._tries < 2) {
                // Gone before the pointer could come (a slow build's steps): again, three times
                // longer — the check is of a timer the pointer reached in time.
                test._tries += 1
                test._duration *= 3
                test.stepIndex = test._showStep - 1
                return
            }
            test.partRect(0, "toast")
            const x = test._rect.x + test._rect.width / 2
            const y = test._rect.y + test._rect.height / 2
            events.mouseMove(test.view, x, y, -1, Qt.NoButton, Qt.NoModifier)
            test._ticks = 0
        }
        if (test.at()) // (its whole time and half a second more under the pointer)
            test.waitFor(++test._ticks * runner.interval > test._duration + 500)
        if (test.at()) {
            test.check(test.toastCount() === 1, "a toast's timer waits while the pointer is over it")
            events.mouseMove(test.view, -40, -40, -1, Qt.NoButton, Qt.NoModifier)
        }
        if (test.at())
            test.waitFor(test.toastCount() === 0)
        if (test.at())
            test.check(test.toastCount() === 0, "and runs out once it leaves")
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.view !== null && test.host !== null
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
