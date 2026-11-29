pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsPrivacyAtramentSelfTest — dev: Settings' Privacy section drawn by Atrament
// (docs/ATRAMENT.md "The views in Atrament (M3)", step 9; qml/shell/ShellPrivacySettings.qml hosting
// SettingsAtramentGroups over views/atrament/settingsview.h) in the real app, headless (`brulion
// --demo --route '{"view":"settings","section":"privacy"}' --editor-script
// privacy-settings-atrament-selftest --atrament-views`, ctest
// tst_views_qml_atrament_privacy_settings). With real clicks through the window: "Set a PIN…"
// opening the PIN dialog, the encrypted notes' lock after 5 min, "Remember passwords" by its row.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// The Privacy section (ShellPrivacySettings: the groups' host) and its App lock group.
    final property Item settingsView
    final property AtramentView group
    /// Its Encrypted notes group.
    readonly property AtramentView encryption: QmlCall.object(test.settingsView, "encryptionGroup") as AtramentView

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property bool rememberBefore: false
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
    function pinDialogOpen(): bool {
        return DevTest.property(test.settingsView, "pinDialogOpen") === true
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.shown("setPin"))
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1, "the App lock group is as tall as its rows: " + test.group.height)
            test.clickAt(test.rowOf("setPin"), "control", 0.5)
        }
        if (test.at())
            test.waitFor(test.pinDialogOpen())
        if (test.at()) {
            test.check(test.pinDialogOpen(), "Set a PIN… opens the PIN dialog")
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(!test.pinDialogOpen() && test.encryption !== null)
        if (test.at())
            test.current = test.encryption
        if (test.at())
            test.waitFor(test.shown("encryption:lockMinutes"))
        if (test.at())
            // (The second of four segments: 5 min.)
            test.clickAt(test.rowOf("encryption:lockMinutes"), "control", 3 / 8)
        if (test.at())
            test.waitFor(Workspace.encryption.lockMinutes === 5)
        if (test.at()) {
            test.check(Workspace.encryption.lockMinutes === 5, "the encrypted notes lock after 5 min: " + Workspace.encryption.lockMinutes)
            test.rememberBefore = Workspace.encryption.rememberPasswords
        }
        if (test.at())
            test.waitFor(test.shown("encryption:rememberPasswords"))
        if (test.at())
            test.clickAt(test.rowOf("encryption:rememberPasswords"), "row", 0.3)
        if (test.at())
            test.waitFor(Workspace.encryption.rememberPasswords !== test.rememberBefore)
        if (test.at())
            test.check(Workspace.encryption.rememberPasswords !== test.rememberBefore, "a click on its row switches remembering passwords")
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
