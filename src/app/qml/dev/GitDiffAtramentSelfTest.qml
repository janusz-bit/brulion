pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// GitDiffAtramentSelfTest — dev: Code mode's diff drawn by Atrament (docs/ATRAMENT.md "The views in
// Atrament (M3)", step 10; qml/gitpanel/GitDiffAtramentRows.qml over views/atrament/diffview.h) in
// the gallery's "gitdiff" section, headless (`brulion --gallery --section gitdiff --editor-script
// gitdiff-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_diff). With real clicks
// and keys through the window: a hunk's Stage button asking for its lines, a click and a Shift+click
// selecting lines (the comment bar shown), Esc clearing them, "N unchanged lines" showing the whole
// file, Ctrl+F and a match shown in the rows.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// The gallery's GitDiffView and what its signals told (the gallery's window).
    property GitDiffView diffView
    property QtObject gallery
    readonly property AtramentView rows: test.diffView !== null ? test.diffView.atramentRows as AtramentView : null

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
        test._rect = test.rows.viewPartRect(row, part)
        return test._rect
    }
    function click(row: int, part: string, modifiers: int): void {
        const r = test.partRect(row, part)
        events.mouseClick(test.rows, r.x + Math.min(r.width / 2, 40), r.y + r.height / 2, Qt.LeftButton, modifiers, -1)
    }
    function galleryText(name: string): string {
        return "" + DevTest.property(test.gallery, name)
    }
    /// The first row of `kind` (−1: none).
    property list<string> kinds: []
    function rowOf(kind: string): int {
        test.kinds = test.diffView.rowKinds
        return test.kinds.indexOf(kind)
    }
    /// The current match's row (GitDiffView's properties can be shadowed: read as an int here).
    function matchRow(): int {
        return test.diffView.currentMatch
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.rows !== null && test.partRect(0, "row").height > 0)
        if (test.at()) {
            test.check(test.rowOf("skip") > 0, "the diff folds unchanged lines: row " + test.rowOf("skip"))
            test.click(0, "stage", Qt.NoModifier)
        }
        if (test.at())
            test.waitFor(test.galleryText("diffHunk") !== "")
        if (test.at()) {
            test.check(test.galleryText("diffHunk") === "stage 2-3", "the hunk's Stage asks for its lines: " + test.galleryText("diffHunk"))
            test.click(test.rowOf("delete"), "text", Qt.NoModifier)
        }
        if (test.at())
            test.waitFor(test.diffView.selectionStart === test.rowOf("delete"))
        if (test.at()) {
            test.check(test.diffView.selectionStart === test.rowOf("delete"), "a click selects a line: " + test.diffView.selectionStart)
            test.click(test.rowOf("insert"), "text", Qt.ShiftModifier)
        }
        if (test.at())
            test.waitFor(test.diffView.selectionEnd === test.rowOf("insert"))
        if (test.at()) {
            test.check(test.diffView.selectionEnd === test.rowOf("insert"), "Shift+click extends the selection: " + test.diffView.selectionEnd)
            test.rows.forceActiveFocus()
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.diffView.selectionStart < 0)
        if (test.at()) {
            test.check(test.diffView.selectionStart < 0, "Esc clears the selection")
            test.click(test.rowOf("skip"), "row", Qt.NoModifier)
        }
        if (test.at())
            test.waitFor(test.diffView.expanded)
        if (test.at()) {
            test.check(test.diffView.expanded && test.rowOf("skip") < 0, "the unchanged lines' row shows the whole file")
            events.keyClick(Qt.Key_F, Qt.ControlModifier, -1)
        }
        if (test.at())
            test.waitFor(test.diffView.finding)
        if (test.at()) {
            test.check(test.diffView.finding, "Ctrl+F opens the find bar")
            test.diffView.query = "wiersz 30"
        }
        if (test.at())
            test.waitFor(test.matchRow() >= 0)
        if (test.at()) {
            test.diffView.nextMatch(0)
            test.check(test.rows.viewCurrentRow() === test.matchRow(), "the match is the view's current row: " + test.rows.viewCurrentRow())
        }
        if (test.at())
            test.waitFor(test.partRect(test.matchRow(), "row").height > 0)
        if (test.at())
            test.check(test.partRect(test.matchRow(), "row").height > 0, "the match is shown in the rows")
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.diffView !== null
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
