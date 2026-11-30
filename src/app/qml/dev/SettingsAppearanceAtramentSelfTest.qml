pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsAppearanceAtramentSelfTest — dev: Settings' Appearance group drawn by Atrament
// (docs/ATRAMENT.md "The views in Atrament (M3)", step 9; qml/shell/SettingsAtramentGroup.qml over
// views/atrament/settingsview.h) in the real app, headless (`brulion --demo --route
// '{"view":"settings","section":"appearance"}' --editor-script appearance-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_appearance). With real clicks through the window:
// the theme's Dark and System by their segments (the background rows following it), an accent
// swatch, "Reduce motion" by its row, the group as tall as its rows.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SettingsView and its Appearance group drawn by Atrament.
    final property Item settingsView
    final property AtramentView group

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property bool motionBefore: false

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
        test.rows = QmlCall.call(test.settingsView, "appearanceRows")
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
                       "the Appearance group is as tall as its rows: " + test.group.height)
            test.clickAt(test.rowOf("themeMode"), "control", 5 / 6)
        }
        if (test.at())
            test.waitFor(AppSettings.themeMode === "dark")
        if (test.at()) {
            test.check(AppSettings.themeMode === "dark", "the Dark segment sets the theme: " + AppSettings.themeMode)
            test.check(test.rowOf("lightSurface") < 0, "dark: no light background row")
        }
        if (test.at())
            test.waitFor(test.partRect(test.rowOf("themeMode"), "control").width > 0)
        if (test.at())
            test.clickAt(test.rowOf("themeMode"), "control", 1 / 6)
        if (test.at())
            test.waitFor(AppSettings.themeMode === "system")
        if (test.at()) {
            test.check(AppSettings.themeMode === "system", "the System segment sets it: " + AppSettings.themeMode)
            test.check(test.rowOf("lightSurface") >= 0 && test.rowOf("darkSurface") >= 0,
                       "following the system: both backgrounds' rows")
            // (The second swatch: the presets' blue.)
            const r = test.partRect(test.rowOf("accentColor"), "control")
            events.mouseClick(test.group, r.x + 34 + 17, r.y + 17, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppSettings.accentColor === "red")
        if (test.at()) {
            test.check(AppSettings.accentColor === "red", "a swatch sets the accent: " + AppSettings.accentColor)
            test.motionBefore = AppSettings.reducedMotion
            // On a phone the row lies below the window's edge (the group is taller than the
            // page): scrolled into view first, as Tab would.
            const r = test.partRect(test.rowOf("reducedMotion"), "row")
            QmlCall.call3(test.settingsView, "revealGroupRow", test.group, Math.round(r.y), Math.round(r.y + r.height))
        }
        if (test.at())
            test.clickAt(test.rowOf("reducedMotion"), "row", 0.2)
        if (test.at())
            test.waitFor(AppSettings.reducedMotion !== test.motionBefore)
        if (test.at()) {
            test.check(AppSettings.reducedMotion !== test.motionBefore, "a click on its row toggles Reduce motion")
            test.check(test.partRect(test.rowOf("resetLook"), "row").width > 0, "\"Restore the default look…\" ends the group")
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
