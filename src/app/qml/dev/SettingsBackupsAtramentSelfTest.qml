pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsBackupsAtramentSelfTest — dev: Settings' Backups section drawn by Atrament
// (docs/ATRAMENT.md "The views in Atrament (M3)", step 9; qml/shell/ShellBackupSettings.qml hosting
// two SettingsAtramentGroups over views/atrament/settingsview.h) in the real app, headless
// (`brulion --demo --route '{"view":"settings","section":"backups"}' --editor-script
// backup-settings-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_backup_settings).
// With real clicks through the window: "Create a backup now" making one, shown among the saved
// backups with its buttons, "Every week" setting how often.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// The Backups section (the groups' host) and its settings' group.
    final property Item settingsView
    final property AtramentView group
    /// The saved backups' group.
    readonly property AtramentView saved: QmlCall.object(test.settingsView, "savedGroup") as AtramentView

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    /// The group the helpers below look at.
    property AtramentView current: test.group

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
        test._rect = test.current.viewPartRect(row, part)
        return test._rect
    }
    /// The row of `key` among the group's rows now (−1: not shown).
    property list<var> rows: []
    function rowOf(key: string): int {
        test.rows = DevTest.property(test.current, "rows")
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
        events.mouseClick(test.current, r.x + r.width * share, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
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
            test._top = test.current.mapToItem(null, 0, y)
            const top = test._top.y
            test._bottom = test.current.mapToItem(null, 0, y + height)
            const bottom = test._bottom.y
            // (Clear of the window's edges: the status bar lies over its bottom.)
            if (top >= 40 && bottom <= test.Window.height - 40)
                return true
        }
        test.current.viewRevealRow(test.rowOf(key))
        return false
    }
    function backupCount(): int {
        return Workspace.backups.backups.length
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.shown("createNow"))
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1, "the Backups group is as tall as its rows: " + test.group.height)
            test.clickAt(test.rowOf("createNow"), "control", 0.5)
        }
        if (test.at())
            test.waitFor(test.backupCount() > 0 && !Workspace.backups.running)
        if (test.at()) {
            test.check(test.backupCount() > 0, "Create a backup now makes one: " + test.backupCount())
            test.current = test.saved
        }
        if (test.at())
            test.waitFor(test.saved !== null && test.rowOf("backup:0") >= 0)
        if (test.at())
            test.check(test.rowOf("backup:0") >= 0 && test.rowOf("restoreFromFile") === test.rowOf("backup:0") + test.backupCount(),
                       "the saved backups list it, then Restore from a file…")
        if (test.at())
            test.current = test.group
        if (test.at())
            test.waitFor(test.shown("interval"))
        if (test.at())
            // (The second of two segments: Every week.)
            test.clickAt(test.rowOf("interval"), "control", 0.75)
        if (test.at())
            test.waitFor(Workspace.backups.interval === "weekly")
        if (test.at())
            test.check(Workspace.backups.interval === "weekly", "Every week sets how often: " + Workspace.backups.interval)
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
