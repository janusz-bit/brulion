pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsNotebookAtramentSelfTest — dev: Settings' Notebook group drawn by Atrament (docs/ATRAMENT.md
// "The views in Atrament (M3)", step 9; qml/shell/SettingsAtramentGroup.qml over
// views/atrament/settingsview.h) in the real app, headless (`brulion --demo --route
// '{"view":"settings","section":"vault"}' --editor-script notebook-settings-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_notebook_settings). With real clicks and keys
// through the window: a folder typed into its text field and saved by Enter, a refused file name
// format shown as the field's error, the new pages' mode by its segment.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SettingsView and its Notebook group drawn by Atrament.
    final property Item settingsView
    final property AtramentView group

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property var errors: ({})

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
        test.rows = QmlCall.call(test.settingsView, "vaultRows")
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

    /// The row's content inside the window (the group lies below Appearance's: the page scrolled
    /// to the row by its reveal, else asked for it).
    property point _top: Qt.point(0, 0)
    property point _bottom: Qt.point(0, 0)
    function shown(key: string): bool {
        // (Each value read at once: one read after another call does not compile.)
        test.partRect(test.rowOf(key), "control")
        const y = test._rect.y
        const height = test._rect.height
        if (height > 0) {
            test._top = test.group.mapToItem(null, 0, y)
            const top = test._top.y
            test._bottom = test.group.mapToItem(null, 0, y + height)
            const bottom = test._bottom.y
            // (Clear of the window's edges: the status bar lies over its bottom.)
            if (top >= 40 && bottom <= test.Window.height - 40)
                return true
        }
        test.group.viewRevealRow(test.rowOf(key))
        return false
    }
    /// The notebook's config value `name`, and a field's error.
    function config(name: string): string {
        return "" + AppController.routeText(Workspace.config, name)
    }
    function errorOf(name: string): string {
        test.errors = DevTest.property(test.settingsView, "configErrors")
        return "" + AppController.routeText(test.errors, name)
    }
    /// A click into the field of row `key` (its keys in a later step, once it has them).
    function clickField(key: string): void {
        test.partRect(test.rowOf(key), "control")
        events.mouseClick(test.group, test._rect.x + test._rect.width / 2, test._rect.y + test._rect.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.shown("config:journalsFolder"))
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1, "the Notebook group is as tall as its rows: " + test.group.height)
            test.clickField("config:journalsFolder")
        }
        if (test.at())
            test.waitFor(test.group.viewCurrentRow() === test.rowOf("config:journalsFolder"))
        if (test.at()) {
            events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
            events.keyClick(Qt.Key_A, Qt.NoModifier, -1)
            events.keyClick(Qt.Key_B, Qt.NoModifier, -1)
            events.keyClick(Qt.Key_C, Qt.NoModifier, -1)
            events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.config("journalsFolder") === "abc")
        if (test.at())
            test.check(test.config("journalsFolder") === "abc", "a folder typed and Enter save it: " + test.config("journalsFolder"))
        if (test.at())
            test.waitFor(test.shown("config:journalFileFormat"))
        if (test.at())
            test.clickField("config:journalFileFormat")
        if (test.at())
            test.waitFor(test.group.viewCurrentRow() === test.rowOf("config:journalFileFormat"))
        if (test.at()) {
            events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
            events.keyClick(Qt.Key_X, Qt.NoModifier, -1)
            events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.errorOf("journalFileFormat") !== "")
        if (test.at()) {
            test.check(test.errorOf("journalFileFormat") !== "" && test.config("journalFileFormat") !== "x",
                       "a refused format is the field's error: " + test.errorOf("journalFileFormat") + " (" + test.config("journalFileFormat") + ")")
        }
        if (test.at())
            test.waitFor(test.shown("config:pageMode"))
        if (test.at()) {
            // (The second of two segments: Outline.)
            test.partRect(test.rowOf("config:pageMode"), "control")
            events.mouseClick(test.group, test._rect.x + test._rect.width * 3 / 4, test._rect.y + test._rect.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.config("pageMode") === "outline")
        if (test.at())
            test.check(test.config("pageMode") === "outline", "the Outline segment sets the new pages' mode: " + test.config("pageMode"))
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
