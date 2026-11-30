pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// PaletteAtramentSelfTest — dev: the command palette drawn by Atrament (docs/ATRAMENT.md "The views
// in Atrament (M3)", step 12, the shell's slice 4; qml/components/BPaletteAtrament.qml over
// views/atrament/palette.h) in the real app, headless (`brulion --demo --route journals
// --editor-script palette-atrament-selftest --atrament-views`, ctest tst_views_qml_atrament_palette
// and its _phone; the shell's palette's content loads it). With real keys through the window:
// Ctrl+K opening the palette with its rows drawn by Atrament (the QML list hidden), a command typed
// and ↓ ↑ moving the current row, Enter running it (Tasks opens), a word an input method composes
// and commits becoming the query (never the hidden QML field's), Escape closing the palette,
// Ctrl+O's switcher taking a page's name and opening it, ">" in the switcher turning to the
// commands. Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as
// exit code. Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// The shell's command palette (BCommandPalette) and its content drawn by Atrament.
    property BPalette palette
    property AtramentView lines

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    /// Ticks waited for the journal to settle (it takes the keyboard once its day is made).
    property int settleTicks: 0
    /// The rows with nothing typed.
    property int allRows: 0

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
    function routeView(): string {
        return AppController.routeText(AppController.currentRoute, "view")
    }
    function rowHeight(row: int): real {
        test._rect = test.lines.viewPartRect(row, "row")
        return test._rect.height
    }
    function key(k: int): void {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    /// An input method's event to the window's focus item: `preedit` composed, `commit` committed.
    function compose(preedit: string, commit: string): void {
        EditorInput.sendInputMethod(Window.activeFocusItem, preedit, commit)
    }

    function runSteps(): void {
        if (test.at())
            test.waitFor(test.routeView() === "journals" && !test.palette.opened && !Workspace.indexing)
        if (test.at())
            test.waitFor(++test.settleTicks > 12)
        if (test.at())
            events.keyClick(Qt.Key_K, Qt.ControlModifier, -1)
        if (test.at())
            test.waitFor(test.palette.opened && test.lines.activeFocus && test.rowHeight(0) > 0)
        if (test.at()) {
            test.check(test.palette.opened && test.rowHeight(0) > 0,
                       "Ctrl+K opens the palette, its rows drawn by Atrament")
            test.check(test.lines.activeFocus, "the keyboard is the palette's field's")
            // "zadania": the commands going to Tasks.
            test.key(Qt.Key_Z)
            test.key(Qt.Key_A)
            test.key(Qt.Key_D)
            test.key(Qt.Key_A)
            test.key(Qt.Key_N)
            test.key(Qt.Key_I)
            test.key(Qt.Key_A)
        }
        if (test.at())
            test.waitFor(test.palette.query === "zadania" && test.palette.resultCount > 1)
        if (test.at()) {
            test.check(test.palette.query === "zadania" && test.palette.resultCount > 1,
                       "what is typed filters the commands: " + test.palette.resultCount)
            test.key(Qt.Key_Down)
        }
        if (test.at())
            test.waitFor(test.palette.currentIndex === 1)
        if (test.at()) {
            test.check(test.palette.currentIndex === 1, "↓ makes the next row current")
            test.key(Qt.Key_Up)
        }
        if (test.at())
            test.waitFor(test.palette.currentIndex === 0)
        if (test.at()) {
            test.check(test.palette.currentIndex === 0, "↑ the one before")
            test.check(test.palette.itemString(0, "id") === "go.tasks",
                       "the best match is Tasks: " + test.palette.itemString(0, "id"))
            test.key(Qt.Key_Return)
        }
        if (test.at())
            test.waitFor(!test.palette.opened && test.routeView() === "tasks")
        if (test.at()) {
            test.check(!test.palette.opened && test.routeView() === "tasks", "Enter runs it: Tasks open, the palette closed")
            events.keyClick(Qt.Key_K, Qt.ControlModifier, -1)
        }
        if (test.at())
            test.waitFor(test.palette.opened && test.palette.query === "")
        // An input method's word: composed, then committed (a phone's keyboard; the window's focus
        // item is where the platform's input method sends it).
        if (test.at()) {
            test.check(test.palette.query === "", "opened again, its field is empty")
            test.check(Window.activeFocusItem === test.lines
                       && EditorInput.inputMethodQuery(test.lines, Qt.ImEnabled) === true,
                       "the input method's is Atrament's field, never the hidden QML one")
            test.allRows = test.palette.resultCount
            test.compose("zad", "")
        }
        if (test.at())
            test.waitFor(true) // (a frame: nothing told while the word is composed)
        if (test.at()) {
            test.check(test.palette.query === "", "a word being composed is not the query yet: " + test.palette.query)
            test.compose("", "zadania")
        }
        if (test.at())
            test.waitFor(test.palette.query === "zadania")
        if (test.at()) {
            test.check(test.palette.query === "zadania", "the word committed is the query: " + test.palette.query)
            test.check(EditorInput.inputMethodQuery(test.lines, Qt.ImSurroundingText) === "zadania",
                       "the input method reads it back from Atrament's field")
            test.check(test.palette.resultCount > 0 && test.palette.resultCount < test.allRows,
                       "the rows follow it: " + test.palette.resultCount + " of " + test.allRows)
            test.key(Qt.Key_Escape)
        }
        if (test.at())
            test.waitFor(!test.palette.opened)
        if (test.at()) {
            test.check(!test.palette.opened, "Escape closes it")
            events.keyClick(Qt.Key_O, Qt.ControlModifier, -1)
        }
        // The switcher (Ctrl+O): a page's name, Enter.
        if (test.at())
            test.waitFor(true) // (a frame for the switcher to open)
        if (test.at()) {
            test.key(Qt.Key_P)
            test.key(Qt.Key_R)
            test.key(Qt.Key_Z)
            test.key(Qt.Key_E)
            test.key(Qt.Key_P)
            test.key(Qt.Key_I)
            test.key(Qt.Key_S)
            test.key(Qt.Key_Y)
        }
        if (test.at())
            test.waitFor(true)
        if (test.at())
            test.key(Qt.Key_Return)
        if (test.at())
            test.waitFor(test.routeView() === "page" && AppController.routeText(AppController.currentRoute, "path") === "Przepisy.md")
        if (test.at()) {
            test.check(AppController.routeText(AppController.currentRoute, "path") === "Przepisy.md",
                       "Ctrl+O, a page's name and Enter open it: " + AppController.routeText(AppController.currentRoute, "path"))
            events.keyClick(Qt.Key_O, Qt.ControlModifier, -1)
        }
        // ">" in the switcher: the commands.
        if (test.at())
            test.waitFor(true)
        if (test.at())
            events.keyClick(Qt.Key_Greater, Qt.ShiftModifier, -1)
        if (test.at())
            test.waitFor(test.palette.opened)
        if (test.at()) {
            test.check(test.palette.opened, "“>” in the switcher turns to the commands")
            test.key(Qt.Key_Escape)
        }
        if (test.at())
            test.waitFor(!test.palette.opened)
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.palette !== null && test.lines !== null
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
