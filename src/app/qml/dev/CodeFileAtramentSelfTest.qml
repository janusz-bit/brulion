pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// CodeFileAtramentSelfTest — dev: Code mode's file viewer with its lines drawn by Atrament
// (docs/ATRAMENT.md "The views in Atrament (M3)", step 7; qml/codefiles/CodeFileAtramentLines.qml
// over views/atrament/codelinesview.h) in the gallery, headless (`brulion --gallery --section codefile
// --editor-script codefile-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_codefile;
// the file is tests/data/code/kalkulator.py). With real clicks, drags and keys through the window:
// a line selected by a click (the bar shown), Shift+click growing it, the bar's Copy and Ctrl+C
// giving its lines, a drag over the numbers selecting a range, a right-click's menu on another line,
// Esc clearing, Ctrl+F asking for the find bar, a line shown in the middle of the view and marked.
// On a phone (`--touch --size 412x915`, ctest tst_views_qml_atrament_codefile_phone) with a finger:
// a tap selecting a line (the bar shown), a finger on the numbers selecting a range without
// scrolling, the bar's Copy tapped, a drag up scrolling the lines.
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    final property CodeFileView fileView
    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property string copied: ""
    /// An item looked up by name (a typed property: compiled lookups).
    final property Item found: null
    property int finds: 0
    property int _top: 0

    DevEvents { id: events }
    Connections {
        target: test.fileView
        function onCopyRequested(text: string) { test.copied = text }
        function onFindRequested() { test.finds += 1 }
    }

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
    function lines(): AtramentView {
        return test.fileView !== null ? test.fileView.atramentLines as AtramentView : null
    }
    function partRect(row: int, part: string): rect {
        const at = row
        const name = part
        const v = test.lines()
        if (v !== null)
            test._rect = v.viewPartRect(at, name)
        else
            test._rect = Qt.rect(0, 0, 0, 0)
        return test._rect
    }
    function click(row: int, part: string, button: int, modifiers: int): void {
        const b = button
        const m = modifiers
        const r = test.partRect(row, part)
        const x = r.x + Math.min(r.width / 2, 120)
        const y = r.y + r.height / 2
        events.mouseClick(test.lines(), x, y, b, m, -1)
    }
    function selected(from: int, to: int): bool {
        return test.fileView.selFirst === from && test.fileView.selLast === to
    }
    function barShown(): bool {
        test.found = DevTest.findItem(test.fileView, "codeFileSelectionBar")
        return test.found !== null && test.found.visible
    }
    function doc(): CodeFileDocument { return test.fileView.document }

    function tap(item: Item, x: real, y: real): void {
        events.touchPress(item, x, y)
        events.touchRelease(item, x, y)
    }
    function runSteps(): void {
        if (test.at())
            test.waitFor(test.lines() !== null && test.fileView.lineCount > 100 && test.partRect(0, "line").height > 0)
        if (Theme.touchUi)
            test.touchSteps()
        else
            test.mouseSteps()
    }
    // A phone's: with a finger.
    function touchSteps(): void {
        if (test.at()) {
            test.found = DevTest.findItem(test.fileView, "codeFileLines")
            test.check(test.lines() !== null && test.found !== null && !test.found.visible,
                       "on a phone too the file's lines are drawn by Atrament, the ListView hidden")
            const r = test.partRect(2, "line")
            const x = r.x + Math.min(r.width / 2, 120)
            const y = r.y + r.height / 2
            test.tap(test.lines(), x, y)
        }
        if (test.at())
            test.waitFor(test.selected(3, 3) && test.barShown())
        if (test.at()) {
            test.check(test.selected(3, 3) && test.barShown(), "a tap selects the line, the bar shows")
            // A finger on line 10's number moved to line 14's.
            const from = test.partRect(9, "number")
            const fx = from.x + from.width / 2
            const fy = from.y + from.height / 2
            const step = from.height
            const to = test.partRect(13, "number")
            const ty = to.y + to.height / 2
            test._top = test.fileView.topLine()
            events.touchPress(test.lines(), fx, fy)
            events.touchMove(test.lines(), fx, fy + 2 * step)
            events.touchMove(test.lines(), fx, ty)
            events.touchRelease(test.lines(), fx, ty)
        }
        if (test.at())
            test.waitFor(test.selected(10, 14))
        if (test.at()) {
            test.check(test.selected(10, 14) && test.fileView.topLine() === test._top,
                       "a finger on the numbers selects the range, nothing scrolls: " + test.fileView.selFirst + "–"
                       + test.fileView.selLast + ", first line " + test.fileView.topLine())
            test.found = DevTest.findItem(test.fileView, "codeFileCopyLines")
            if (test.found !== null)
                test.tap(test.found, test.found.width / 2, test.found.height / 2)
        }
        if (test.at())
            test.waitFor(test.copied !== "")
        if (test.at()) {
            test.check(test.copied === test.doc().linesText(10, 14), "the bar's Copy, tapped, gives the lines: " + test.copied)
            // A finger's drag up over the lines (a line's text in view: the view is 420 px tall).
            const r = test.partRect(14, "line")
            const x = r.x + Math.min(r.width / 2, 150)
            const y = r.y + r.height / 2
            events.touchPress(test.lines(), x, y)
            events.touchMove(test.lines(), x, y - 60)
            events.touchMove(test.lines(), x, y - 160)
            events.touchMove(test.lines(), x, y - 260)
            events.touchRelease(test.lines(), x, y - 260)
        }
        if (test.at())
            test.waitFor(test.fileView.topLine() > test._top + 5)
        if (test.at())
            test.check(test.fileView.topLine() > test._top + 5, "a finger's drag up scrolls the lines: first line " + test.fileView.topLine())
    }
    // A desktop's: with the mouse and the keys.
    function mouseSteps(): void {
        if (test.at()) {
            test.found = DevTest.findItem(test.fileView, "codeFileLines")
            test.check(test.lines() !== null && test.found !== null && !test.found.visible,
                       "the file's lines are drawn by Atrament, the ListView hidden")
            test.click(2, "line", Qt.LeftButton, Qt.NoModifier)
        }
        if (test.at())
            test.waitFor(test.selected(3, 3) && test.barShown())
        if (test.at()) {
            test.check(test.selected(3, 3) && test.barShown(), "a click selects the line, the bar shows")
            test.click(5, "line", Qt.LeftButton, Qt.ShiftModifier)
        }
        if (test.at())
            test.waitFor(test.selected(3, 6))
        if (test.at()) {
            test.check(test.selected(3, 6), "Shift+click grows the selection to the line")
            test.found = DevTest.findItem(test.fileView, "codeFileCopyLines")
            if (test.found !== null)
                events.mouseClick(test.found, test.found.width / 2, test.found.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.copied !== "")
        if (test.at()) {
            test.check(test.copied === test.doc().linesText(3, 6), "the bar's Copy gives the selected lines: " + test.copied)
            test.copied = ""
            events.keyClick(Qt.Key_C, Qt.ControlModifier, -1)
        }
        if (test.at())
            test.waitFor(test.copied !== "")
        if (test.at()) {
            test.check(test.copied === test.doc().linesText(3, 6), "Ctrl+C too")
            // A press on line 10's number dragged to line 14's.
            const from = test.partRect(9, "number")
            const fx = from.x + from.width / 2
            const fy = from.y + from.height / 2
            const step = from.height
            const to = test.partRect(13, "number")
            const tx = to.x + to.width / 2
            const ty = to.y + to.height / 2
            events.mousePress(test.lines(), fx, fy, Qt.LeftButton, Qt.NoModifier, -1)
            events.mouseMove(test.lines(), fx, fy + 2 * step, -1, Qt.LeftButton, Qt.NoModifier)
            events.mouseMove(test.lines(), tx, ty, -1, Qt.LeftButton, Qt.NoModifier)
            events.mouseRelease(test.lines(), tx, ty, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.selected(10, 14))
        if (test.at()) {
            test.check(test.selected(10, 14), "a drag over the numbers selects the range: " + test.fileView.selFirst + "–" + test.fileView.selLast)
            test.click(15, "line", Qt.RightButton, Qt.NoModifier)
        }
        if (test.at())
            test.waitFor(test.fileView.menuOpen)
        if (test.at()) {
            test.check(test.fileView.menuOpen && test.selected(16, 16), "a right-click on another line selects it and opens the line menu: "
                       + test.fileView.selFirst + "–" + test.fileView.selLast + ", open " + test.fileView.menuOpen)
            test.fileView.closeMenu()
        }
        if (test.at())
            test.waitFor(!test.fileView.menuOpen)
        if (test.at())
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        if (test.at())
            test.waitFor(test.selected(0, 0) && !test.barShown())
        if (test.at()) {
            test.check(test.selected(0, 0) && !test.barShown(), "Esc clears the selection, the bar goes")
            events.keyClick(Qt.Key_F, Qt.ControlModifier, -1)
        }
        if (test.at())
            test.waitFor(test.finds > 0)
        if (test.at()) {
            test.check(test.finds === 1, "Ctrl+F asks for the find bar")
            test.fileView.showLine(100)
        }
        if (test.at())
            test.waitFor(test.partRect(99, "line").height > 0)
        if (test.at()) {
            const r = test.partRect(99, "line")
            const top = r.y
            const bottom = r.y + r.height
            const height = test.lines().height
            test.check(test.fileView.markedLine === 100 && top > height / 4 && bottom < height * 3 / 4,
                       "a line shown is marked, in the middle of the view: " + top + " of " + height)
            test.check(test.fileView.topLine() > 80 && test.fileView.topLine() < 100, "the first line in view: " + test.fileView.topLine())
        }
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.fileView !== null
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
