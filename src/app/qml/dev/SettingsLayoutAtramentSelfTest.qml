pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsLayoutAtramentSelfTest — dev: Settings' Layout group drawn by Atrament (docs/ATRAMENT.md
// "The views in Atrament (M3)", step 9; qml/shell/SettingsAtramentGroup.qml over
// views/atrament/settingsview.h) in the real app, headless (`brulion --demo --route
// '{"view":"settings","section":"appearance"}' --editor-script layout-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_layout). With real clicks through the window: a
// sidebar entry hidden and shown by its check box, the first section moved down by its ↓, a
// bottom-navigation slot's menu opened.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SettingsView and its Layout group drawn by Atrament.
    final property Item settingsView
    final property AtramentView group

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property string firstSection: ""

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
        test.rows = QmlCall.call(test.settingsView, "layoutRows")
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
        if (height > 0 && DevTest.inSight(test.group, test._rect)) {
            test._top = test.group.mapToItem(null, 0, y)
            const top = test._top.y
            test._bottom = test.group.mapToItem(null, 0, y + height)
            const bottom = test._bottom.y
            // (Clear of the window's edges: the status bar lies over its bottom. Still: where it
            // was at the last look — the groups above it may still be loading and push it down.)
            const still = top === test._lastTop
            test._lastTop = top
            if (top >= 40 && bottom <= test.Window.height - 40)
                return still
        }
        test._lastTop = -1
        test.group.viewRevealRow(test.rowOf(key))
        return false
    }
    property real _lastTop: -1
    /// A click at `share` of the width of the row's part once the row is shown and still — in the
    /// same step as that look, so nothing moves in between (a waitFor's condition).
    function clickWhenShown(key: string, part: string, share: real): bool {
        if (!test.shown(key))
            return false
        test.clickAt(test.rowOf(key), part, share)
        return true
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.shown("sidebarItems"))
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1, "the Layout group is as tall as its rows: " + test.group.height)
            // (The second check box — the calendar —, wherever the width puts it: its box.)
            const r = test.partRect(test.rowOf("sidebarItems"), "option 1")
            events.mouseClick(test.group, r.x + 12, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppSettings.sidebarHidden.indexOf("calendar") >= 0)
        if (test.at()) {
            test.check(AppSettings.sidebarHidden.indexOf("calendar") >= 0, "its check box hides the calendar's entry")
            const r = test.partRect(test.rowOf("sidebarItems"), "option 1")
            events.mouseClick(test.group, r.x + 12, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppSettings.sidebarHidden.indexOf("calendar") < 0)
        if (test.at()) {
            test.check(AppSettings.sidebarHidden.indexOf("calendar") < 0, "and shows it again")
            test.firstSection = AppSettings.sidebarSections[0]
        }
        if (test.at())
            test.waitFor(test.shown("sidebarSections"))
        if (test.at()) {
            // The first section's ↓: the first item's right end (three items, 4 px apart).
            const r = test.partRect(test.rowOf("sidebarSections"), "control")
            const item = (r.height - 8) / 3
            events.mouseClick(test.group, Math.min(r.x + 420, r.x + r.width) - 4 - 14, r.y + item / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppSettings.sidebarSections[1] === test.firstSection)
        if (test.at()) {
            test.check(AppSettings.sidebarSections[1] === test.firstSection, "↓ moves the first section down: " + AppSettings.sidebarSections.join(","))
        }
        if (test.at())
            test.waitFor(test.shown("bottomNav"))
        if (test.at()) {
            // The third of five slots (five a line on the desktop, three on a phone).
            const r = test.partRect(test.rowOf("bottomNav"), "option 2")
            events.mouseClick(test.group, r.x + r.width / 2, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(0 + DevTest.property(test.settingsView, "navSlot") === 2)
        if (test.at()) {
            test.check(0 + DevTest.property(test.settingsView, "navSlot") === 2, "a slot's click opens its menu: slot " + DevTest.property(test.settingsView, "navSlot"))
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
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
