pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsEditorAtramentSelfTest — dev: Settings' Editor group drawn by Atrament (docs/ATRAMENT.md
// "The views in Atrament (M3)", step 9; qml/shell/SettingsAtramentGroup.qml over
// views/atrament/settingsview.h) in the real app, headless (`brulion --demo --route
// '{"view":"settings","section":"editor"}' --editor-script editor-settings-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_editor_settings). With real clicks through the
// window: the font size's 18 (a number set as one), the line spacing, a switch by its row, the
// last row focused and scrolled into view, the group as tall as its rows.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SettingsView and its Editor group drawn by Atrament.
    final property Item settingsView
    final property AtramentView group

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property bool countBefore: false

    DevEvents { id: events }
    MapHolder { id: rowInfo }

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
        test._rect = test.group.viewPartRect(row, part)
        return test._rect
    }
    /// The row of `key` among the group's rows now (−1: not shown).
    property list<var> rows: []
    function rowOf(key: string): int {
        test.rows = QmlCall.call(test.settingsView, "editorRows")
        for (let i = 0; i < test.rows.length; ++i) {
            rowInfo.map = test.rows[i]
            if (AppController.routeText(rowInfo.map, "key") === key)
                return i
        }
        return -1
    }
    /// A click at `share` of the width of a row's part (a segment of a choice: its middle).
    function clickAt(row: int, part: string, share: real): void {
        const r = test.partRect(row, part)
        events.mouseClick(test.group, r.x + r.width * share, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.partRect(0, "control").width > 0
                         && Math.abs(test.group.height - test.group.contentHeight) < 1)
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1 && test.group.height > 0,
                       "the Editor group is as tall as its rows: " + test.group.height)
            // (The third of five segments: 18.)
            test.clickAt(test.rowOf("editorFontSize"), "control", 5 / 10)
        }
        if (test.at())
            test.waitFor(AppSettings.editorFontSize === 18)
        if (test.at()) {
            test.check(AppSettings.editorFontSize === 18, "the font size's 18 sets it as a number: " + AppSettings.editorFontSize)
            test.clickAt(test.rowOf("editorLineSpacing"), "control", 5 / 6)
        }
        if (test.at())
            test.waitFor(AppSettings.editorLineSpacing === "relaxed")
        if (test.at()) {
            test.check(AppSettings.editorLineSpacing === "relaxed", "Relaxed sets the line spacing: " + AppSettings.editorLineSpacing)
            test.countBefore = AppSettings.editorSourceMode
            test.clickAt(test.rowOf("editorSourceMode"), "row", 0.2)
        }
        if (test.at())
            test.waitFor(AppSettings.editorSourceMode !== test.countBefore)
        if (test.at()) {
            test.check(AppSettings.editorSourceMode !== test.countBefore, "a click on its row switches the Markdown source mode")
            // The last row, below the window's edge: focused, the page scrolls to it.
            test.countBefore = AppSettings.codeLineNumbers
            test.group.viewRevealRow(test.rowOf("codeLineNumbers"))
        }
        if (test.at())
            test.waitFor(test.partRect(test.rowOf("codeLineNumbers"), "row").width > 0)
        if (test.at()) {
            test.check(test.partRect(test.rowOf("codeLineNumbers"), "row").width > 0, "the last row focused is scrolled into view")
            test.clickAt(test.rowOf("codeLineNumbers"), "row", 0.2)
        }
        if (test.at())
            test.waitFor(AppSettings.codeLineNumbers !== test.countBefore)
        if (test.at())
            test.check(AppSettings.codeLineNumbers !== test.countBefore, "a click on it switches line numbers in code blocks")
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.group !== null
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
