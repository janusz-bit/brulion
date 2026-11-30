pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// PictureAtramentSelfTest — dev: a picture attachment drawn by Atrament (docs/ATRAMENT.md "Views of
// the notebook", Pictures; qml/content/ContentPictureAtrament.qml over views/atrament/pictureview.h)
// in the real app, headless (`brulion --demo --route '{"view":"page","path":"assets/plan-mieszkania.svg"}'
// --editor-script picture-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_picture
// and _picture_phone; ContentPictureView loads it when its picture is Atrament's). With real clicks
// and taps through the window: the picture drawn by Atrament in the fitted box (the Image without a
// source), a click showing its own pixels — the drawing then the whole view, the picture 480 × 300 —,
// a second click fitting it again.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// ContentPictureView, the picture drawn by Atrament.
    property Item pictureView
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
        test._rect = test.list.viewPartRect(0, "picture")
        return test._rect
    }
    function flag(name: string): bool {
        return QmlCall.get(test.pictureView, name) === true
    }
    function clickMiddle(): void {
        events.mouseClick(test.list, test.list.width / 2, test.list.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.flag("pictureLoaded") && test.drawn().width > 0)
        if (test.at()) {
            const w = test.drawn().width
            const h = test._rect.height
            const loaded = test.flag("pictureLoaded")
            const box = test.list.width
            const canZoom = test.flag("canZoom")
            test.check(loaded && w > 0, "the picture is drawn by Atrament: " + w + " × " + h)
            test.check(h > 0 && Math.abs(w / h - 480 / 300) < 0.02, "fitted with its shape kept")
            test.check(Math.abs(w - box) < 1, "fitted: it fills the drawing's box")
            test.check(canZoom, "its own pixels are offered")
            test.clickMiddle()
        }
        if (test.at())
            test.waitFor(test.flag("actualSize") && test.drawn().width === 480)
        if (test.at()) {
            const w = test.drawn().width
            const h = test._rect.height
            const actual = test.flag("actualSize")
            const whole = Math.abs(test.list.width - test.pictureView.width) < 1
            test.check(actual, "a click shows its own pixels")
            test.check(w === 480 && h === 300, "at its own pixels: " + w + " × " + h)
            test.check(whole, "the drawing is the whole view")
            test.clickMiddle()
        }
        if (test.at())
            test.waitFor(!test.flag("actualSize"))
        if (test.at()) {
            const fitted = !test.flag("actualSize")
            const w = test.drawn().width
            test.check(fitted && w > 0, "a second click fits it again")
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.pictureView !== null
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
