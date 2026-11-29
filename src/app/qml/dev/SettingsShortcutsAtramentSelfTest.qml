pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsShortcutsAtramentSelfTest — dev: Settings' keyboard shortcuts drawn by Atrament
// (docs/ATRAMENT.md "The views in Atrament (M3)", step 9; qml/shell/ShellShortcutSettings.qml
// hosting a SettingsAtramentGroup over views/atrament/settingsview.h) in the real app, headless
// (`brulion --demo --route '{"view":"settings","section":"shortcuts"}' --editor-script
// shortcut-settings-atrament-selftest --atrament-views`, ctest
// tst_views_qml_atrament_shortcut_settings). With real clicks and keys through the window: a command
// without a shortcut, its Change recording, Ctrl+Alt+Shift+J becoming its shortcut.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// The shortcuts' section (the group's host) and its group.
    final property Item settingsView
    final property AtramentView group

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    /// The command the test gives a shortcut (the first without one) and its place among the rows.
    property string command: ""
    property int entry: -1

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
        test.rows = DevTest.property(test.group, "rows")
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

    /// The row's content inside the window (the page scrolled to the row by its reveal, else asked
    /// for it).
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
    function entryText(i: int, field: string): string {
        return "" + QmlCall.call2(test.settingsView, "entryText", i, field)
    }
    function recording(): string {
        return "" + DevTest.property(test.settingsView, "recording")
    }
    /// The first command without a shortcut (its index; −1: none).
    property list<var> entries: []
    function firstWithout(): int {
        test.entries = DevTest.property(test.settingsView, "rows")
        const count = test.entries.length
        for (let i = 0; i < count; ++i)
            if (test.entryText(i, "sequence") === "")
                return i
        return -1
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.firstWithout() >= 0)
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1, "the shortcuts' group is as tall as its rows: " + test.group.height)
            test.entry = test.firstWithout()
            test.command = test.entryText(test.entry, "action")
        }
        if (test.at())
            test.waitFor(test.shown("shortcut:" + test.command))
        if (test.at())
            // (Change: the row's last button, after "No shortcut".)
            test.clickAt(test.rowOf("shortcut:" + test.command), "control", 0.95)
        if (test.at())
            test.waitFor(test.recording() === test.command)
        if (test.at()) {
            test.check(test.recording() === test.command, "Change records the command's shortcut: " + test.command)
            events.keyClick(Qt.Key_J, Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier, -1)
        }
        if (test.at())
            test.waitFor(test.recording() === "" && test.entryText(test.entry, "sequence") !== "")
        if (test.at())
            test.check(test.entryText(test.entry, "sequence") !== "", "the key pressed is its shortcut: " + test.entryText(test.entry, "sequence"))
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
