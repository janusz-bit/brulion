pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ExtensionAtramentSelfTest — dev: an extension's page drawn by Atrament (docs/ATRAMENT.md
// "Extension views (stream 8)"; qml/shell/ExtensionAtramentLines.qml over
// extensionviews/atrament/extensionpageview.h) in the real app, headless (`brulion --demo --route
// habits --editor-script extension-atrament-selftest --atrament-views`, ctest
// tst_extensionviews_qml_atrament; ShellExtensionView loads it when its lines are Atrament's). The
// habits' page with real clicks and keys through the window: its header and pager drawn by Atrament
// (the ListView without delegates), the pager's › showing the next month (and its way back), the
// way back clicked, → and Page Up through the view, the header's "Add habit" asking its form.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// ShellExtensionView, its model, the lines drawn by Atrament.
    property Item extensionView
    property ExtensionView model
    property AtramentView lines

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    /// The habits' page: the header, the pager, the empty state, its run.
    readonly property int headerRow: 0
    readonly property int pagerRow: 1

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
        test._rect = test.lines.viewPartRect(row, part)
        return test._rect
    }
    /// The pager's way back to the present shows (another month is shown).
    function anotherMonth(): bool {
        return test.partRect(test.pagerRow, "control2").height > 0
    }
    function click(row: int, part: string): void {
        const r = test.partRect(row, part)
        events.mouseClick(test.lines, r.x + r.width / 2, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.partRect(test.pagerRow, "control1").height > 0)
        if (test.at()) {
            test.check(test.partRect(test.headerRow, "line").height > 0 && test.partRect(test.pagerRow, "control1").height > 0,
                       "the habits' header and pager are drawn by Atrament")
            test.check(QmlCall.integer(QmlCall.get(test.extensionView, "count")) === 0,
                       "the ListView has no delegates: the lines are Atrament's")
            test.check(!test.anotherMonth(), "this month: no way back to it")
            test.click(test.pagerRow, "control1")
        }
        if (test.at())
            test.waitFor(test.anotherMonth())
        if (test.at()) {
            test.check(test.anotherMonth(), "› shows the next month, and the way back to this one")
            test.click(test.pagerRow, "control2")
        }
        if (test.at())
            test.waitFor(!test.anotherMonth())
        if (test.at()) {
            test.check(!test.anotherMonth(), "“This month” goes back to it")
            test.lines.forceActiveFocus()
            events.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.anotherMonth())
        if (test.at()) {
            test.check(test.anotherMonth(), "→ is the pager's ›")
            events.keyClick(Qt.Key_PageUp, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(!test.anotherMonth())
        if (test.at()) {
            test.check(!test.anotherMonth(), "Page Up is its ‹")
            test.click(test.headerRow, "control0")
        }
        if (test.at())
            test.waitFor(Workspace.extensions.questionKind === "form")
        if (test.at()) {
            test.check(Workspace.extensions.questionKind === "form", "the header's “Add habit” asks for a habit")
            Workspace.extensions.cancelQuestion()
        }
        if (test.at())
            test.waitFor(Workspace.extensions.questionKind === "")
        if (test.at())
            test.check(Workspace.extensions.questionKind === "", "the form closes")
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.lines !== null && test.model !== null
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
