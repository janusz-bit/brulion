pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsAtramentSelfTest — dev: Settings' General group drawn by Atrament (docs/ATRAMENT.md "The
// views in Atrament (M3)", step 9; qml/shell/SettingsAtramentGroup.qml over
// views/atrament/settingsview.h) in the real app, headless (`brulion --demo --route
// '{"view":"settings","section":"general"}' --editor-script settings-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_settings; SettingsView loads it when General is
// Atrament's). With real keys and clicks through the window: the group as tall as its rows, a click
// on "English" and → back to "Polski" setting the language, Tab to the intro's button.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// SettingsView and its group drawn by Atrament.
    final property Item settingsView
    final property AtramentView group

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
        test._rect = test.group.viewPartRect(row, part)
        return test._rect
    }
    /// The language row's choice drawn: its first segment (English) clicked.
    function clickEnglish(): void {
        const r = test.partRect(0, "control")
        events.mouseClick(test.group, r.x + r.width / 4, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.group.contentHeight > 0 && test.partRect(0, "control").width > 0
                         && Math.abs(test.group.height - test.group.contentHeight) < 1)
        if (test.at()) {
            test.check(Math.abs(test.group.height - test.group.contentHeight) < 1 && test.group.height > 0,
                       "the group is as tall as its rows: " + test.group.height + " / " + test.group.contentHeight)
            test.check(test.partRect(1, "control").width > 0, "the intro's button is drawn")
            test.clickEnglish()
        }
        if (test.at())
            test.waitFor(AppSettings.language === "en")
        if (test.at()) {
            test.check(AppSettings.language === "en", "a click on English sets the language: " + AppSettings.language)
            events.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppSettings.language === "pl")
        if (test.at()) {
            test.check(AppSettings.language === "pl", "→ picks Polski: " + AppSettings.language)
            events.keyClick(Qt.Key_Tab, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.group.viewCurrentRow() === 1)
        if (test.at())
            test.check(test.group.viewCurrentRow() === 1, "Tab moves to the intro's button: row " + test.group.viewCurrentRow())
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
