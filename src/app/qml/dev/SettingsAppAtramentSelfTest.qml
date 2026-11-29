pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsAppAtramentSelfTest — dev: Settings' Application group drawn by Atrament
// (docs/ATRAMENT.md "The views in Atrament (M3)", step 9; qml/shell/SettingsAtramentGroup.qml over
// views/atrament/settingsview.h) in the real app, headless (`brulion --demo --route
// '{"view":"settings","section":"app"}' --editor-script app-settings-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_app_settings). With real clicks through the
// window: "Detailed log" switched by its row, the tray's switch asking nothing without a tray, the
// event log's "Open" showing the log.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SettingsView and its Application group drawn by Atrament.
    final property Item settingsView
    final property AtramentView group

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property bool detailedBefore: false
    property bool trayBefore: false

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

    /// The row's content inside the window (the group lies below Performance's: the page scrolled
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
    /// The event log's row: a badge with "Open" after it while there are problems, else the button.
    function logRow(): int {
        const badge = test.rowOf("eventLog")
        return badge >= 0 ? badge : test.rowOf("openLog")
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.shown("detailedLog"))
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1, "the Application group is as tall as its rows: " + test.group.height)
            test.detailedBefore = Logs.detailed
            test.clickAt(test.rowOf("detailedLog"), "row", 0.3)
        }
        if (test.at())
            test.waitFor(Logs.detailed !== test.detailedBefore)
        if (test.at())
            test.check(Logs.detailed !== test.detailedBefore, "a click on its row switches the detailed log")
        // Without a tray (offscreen) its switch is faded and asks nothing: clicked, then the
        // detailed log's again — once that is back, the tray's click was long handled.
        if (test.at())
            test.waitFor(AppController.trayAvailable || test.shown("closeToTray"))
        if (test.at()) {
            test.trayBefore = AppSettings.closeToTray
            if (!AppController.trayAvailable)
                test.clickAt(test.rowOf("closeToTray"), "row", 0.3)
        }
        if (test.at())
            test.waitFor(test.shown("detailedLog"))
        if (test.at())
            test.clickAt(test.rowOf("detailedLog"), "row", 0.3)
        if (test.at())
            test.waitFor(Logs.detailed === test.detailedBefore)
        if (test.at())
            test.check(AppController.trayAvailable || AppSettings.closeToTray === test.trayBefore, "without a tray its switch asks nothing")
        if (test.at())
            test.waitFor(test.shown(test.logRow() === test.rowOf("eventLog") ? "eventLog" : "openLog"))
        if (test.at())
            // (The control's end: "Open" after a badge, or the button itself.)
            test.clickAt(test.logRow(), "control", 0.9)
        if (test.at())
            test.waitFor(AppController.currentView === "logs")
        if (test.at())
            test.check(AppController.currentView === "logs", "the event log's Open shows the log: " + AppController.currentView)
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
