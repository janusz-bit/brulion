pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// MediaAtramentSelfTest — dev: a sound's screen drawn by Atrament (docs/ATRAMENT.md "Views of the
// notebook", Sounds and videos; qml/content/ContentMediaAtramentScreen.qml over
// views/atrament/mediascreenview.h) in the real app, headless (`brulion --vault <a folder with
// cisza.wav> --route '{"view":"page","path":"cisza.wav"}' --editor-script media-atrament-selftest
// --atrament-views`, ctest tst_views_qml_atrament_media and _media_phone; ContentMediaView loads it
// when its screen is Atrament's). The screen drawn by Atrament in the card's place (QML's icon
// hidden), a click on it asking the app's one player for the file (where something plays).
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// ContentMediaView, its screen drawn by Atrament.
    property Item mediaView
    property AtramentView list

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
    function drawn(): rect {
        test._rect = test.list.viewPartRect(0, "screen")
        return test._rect
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.drawn().width > 0)
        if (test.at()) {
            const w = test.drawn().width
            const box = test.list.width
            test.check(w > 0 && Math.abs(w - box) <= 2, "the screen is drawn by Atrament in the card's place: " + w)
            if (MediaPlayback.available)
                events.mouseClick(test.list, test.list.width / 2, test.list.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(!MediaPlayback.available || MediaPlayback.path === "cisza.wav")
        if (test.at()) {
            const asked = !MediaPlayback.available || MediaPlayback.path === "cisza.wav"
            test.check(asked, "a click asks the player for the file: " + MediaPlayback.path)
            MediaPlayback.stop()
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.mediaView !== null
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
