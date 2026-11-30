pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Templates as T
import Brulion

// ExtensionAtramentSelfTest — dev: an extension's page drawn by Atrament (docs/ATRAMENT.md
// "Extension views (stream 8)"; qml/shell/ExtensionAtramentLines.qml over
// extensionviews/atrament/extensionpageview.h) in the real app, headless (`brulion --demo --route
// habits --editor-script extension-atrament-selftest --atrament-views`, ctest
// tst_extensionviews_qml_atrament; ShellExtensionView loads it when its lines are Atrament's), with
// real clicks and keys through the window. The habits' page (`--route habits`): its header and
// pager drawn by Atrament (the ListView without delegates), the pager's › showing the next month
// (and its way back), the way back clicked, → and Page Up through the view, the header's "Add
// habit" asking its form. The gym's (`--route gym`, the gym switched on by the test): "Start a
// workout" and its plan chosen, the first exercise's weight typed into its stepper and written,
// "Add set" starting the rest timer, its Skip, the Progress tab. The flashcards' (`--route
// flashcards`, switched on by the test): "Study" opening the review, Space showing the answer, 3
// grading it (Good) and the next card shown, Escape back to the decks (the route's key: the view
// leaves it to the page).
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// ShellExtensionView, its model, the lines drawn by Atrament.
    property Item extensionView
    property ExtensionView model
    property AtramentView lines

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    /// The habits' page: the header, the pager, the empty state, its run.
    readonly property int headerRow: 0
    readonly property int pagerRow: 1
    /// The gym's page: the header, the tabs, the timer, then today's workout — its heading, a card
    /// per exercise: its check and name, its steppers (weight, reps), its set buttons.
    readonly property int tabsRow: 1
    readonly property int timerRow: 2
    readonly property int steppersRow: 5
    readonly property int setButtonsRow: 6
    readonly property string journal: Workspace.journalPath(DatesHelper.today)
    /// The review's lines before the answer shows (it adds a divider and the answer).
    property int reviewLines: 0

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
        test._rect = test.lines.viewPartRect(row, part)
        return test._rect
    }
    /// The pager's way back to the present shows (another month is shown).
    function anotherMonth(): bool {
        return test.partRect(test.pagerRow, "control2").height > 0
    }
    function click(row: int, part: string): void {
        const r = test.partRect(row, part)
        events.mouseClick(test.lines, r.x + r.width / 2, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    function runSteps(): void {
        if (test.model.extension === "silownia")
            test.gymSteps()
        else if (test.model.extension === "fiszki")
            test.flashcardSteps()
        else
            test.habitSteps()
    }

    function flashcardSteps(): void {
        if (test.at()) {
            AppSettings.flashcardsEnabled = true
            test.waitFor(test.partRect(test.headerRow, "control0").height > 0 && test.model.view === "decks")
        }
        if (test.at()) {
            test.check(test.partRect(test.tabsRow, "control0").height > 0, "the flashcards' header and tabs are drawn by Atrament")
            test.click(test.headerRow, "control0")
        }
        if (test.at())
            test.waitFor(test.model.view === "review" && test.model.count > 4)
        if (test.at()) {
            test.check(test.model.view === "review", "the header's “Study” opens the review")
            test.reviewLines = test.model.count
            test.click(test.headerRow, "line") // (the view takes the keys)
        }
        if (test.at())
            test.waitFor(test.lines.activeFocus)
        if (test.at())
            events.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
        if (test.at())
            test.waitFor(test.model.count === test.reviewLines + 2)
        if (test.at()) {
            test.check(test.model.count === test.reviewLines + 2, "Space shows the answer")
            events.keyClick(Qt.Key_3, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.model.count === test.reviewLines)
        if (test.at()) {
            test.check(test.model.count === test.reviewLines, "3 grades it Good: the next card, its answer hidden")
            events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.model.view === "decks")
        if (test.at())
            test.check(test.model.view === "decks", "Escape goes back to the decks")
    }
    function planOption(): Item {
        return DevTest.findItem(T.Overlay.overlay, "extensionQuestionOption")
    }

    function gymSteps(): void {
        if (test.at()) {
            AppSettings.gymEnabled = true
            test.waitFor(test.partRect(test.headerRow, "control0").height > 0 && test.model.view === "today")
        }
        if (test.at()) {
            test.check(test.partRect(test.tabsRow, "control0").height > 0, "the gym's header and tabs are drawn by Atrament")
            test.click(test.headerRow, "control0")
        }
        // The dialog's first plan clicked (its list is in the window's overlay).
        if (test.at())
            test.waitFor(Workspace.extensions.questionKind === "choose" && test.planOption() !== null
                         && test.planOption().height > 0)
        if (test.at()) {
            test.check(Workspace.extensions.questionKind === "choose", "“Start a workout” asks which plan")
            const option = test.planOption()
            events.mouseClick(option, option.width / 2, option.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        // (The reps' stepper, the row's second control: the workout drawn — before it, row 5 is the
        // catalog's button.)
        if (test.at())
            test.waitFor(test.partRect(test.steppersRow, "control1").height > 0
                         && Js.includes(Workspace.readFile(test.journal), "Przysiad"))
        if (test.at()) {
            test.check(Js.includes(Workspace.readFile(test.journal), "- [ ] Przysiad "),
                       "the plan's exercises are written into today's note, a card each")
            // The weight's number clicked (the click is the window's next event: the keys wait for it).
            test.click(test.steppersRow, "control0")
        }
        if (test.at())
            test.waitFor(test.lines.activeFocus)
        if (test.at()) {
            // All of it chosen, 90 typed, Enter.
            events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
            events.keyClick(Qt.Key_9, Qt.NoModifier, -1)
            events.keyClick(Qt.Key_0, Qt.NoModifier, -1)
            events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(Js.includes(Workspace.readFile(test.journal), "90 kg"))
        if (test.at()) {
            // (The last set's weight: "Przysiad 85 kg 4×5, 90 kg × 5".)
            test.check(Js.includes(Workspace.readFile(test.journal), "90 kg"),
                       "a weight typed into the stepper is written to its line")
            test.click(test.setButtonsRow, "control0")
        }
        if (test.at())
            test.waitFor(test.model.timerRemaining > 0 && test.partRect(test.timerRow, "control0").height > 0)
        if (test.at()) {
            test.check(test.model.timerRemaining > 0, "“Add set” starts the rest timer, drawn on the page")
            test.click(test.timerRow, "control0")
        }
        if (test.at())
            test.waitFor(test.model.timerRemaining === 0)
        if (test.at()) {
            test.check(test.model.timerRemaining === 0, "its Skip stops it")
            // The tabs: Today, Progress, Volume, Weight — the second one's middle.
            const r = test.partRect(test.tabsRow, "control0")
            events.mouseClick(test.lines, r.x + r.width * 3 / 8, r.y + r.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.model.view === "progress")
        if (test.at())
            test.check(test.model.view === "progress", "the Progress tab opens its view")
    }

    function habitSteps(): void {
        if (test.at())
            test.waitFor(test.partRect(test.pagerRow, "control1").height > 0)
        if (test.at()) {
            test.check(test.partRect(test.headerRow, "line").height > 0 && test.partRect(test.pagerRow, "control1").height > 0,
                       "the habits' header and pager are drawn by Atrament")
            test.check(QmlCall.integer(QmlCall.get(test.extensionView, "count")) === 0,
                       "the ListView has no delegates: the lines are Atrament's")
            test.check(!test.anotherMonth(), "this month: no way back to it")
            test.click(test.pagerRow, "control1")
        }
        if (test.at())
            test.waitFor(test.anotherMonth())
        if (test.at()) {
            test.check(test.anotherMonth(), "› shows the next month, and the way back to this one")
            test.click(test.pagerRow, "control2")
        }
        if (test.at())
            test.waitFor(!test.anotherMonth())
        if (test.at()) {
            test.check(!test.anotherMonth(), "“This month” goes back to it")
            test.lines.forceActiveFocus()
            events.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.anotherMonth())
        if (test.at()) {
            test.check(test.anotherMonth(), "→ is the pager's ›")
            events.keyClick(Qt.Key_PageUp, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(!test.anotherMonth())
        if (test.at()) {
            test.check(!test.anotherMonth(), "Page Up is its ‹")
            test.click(test.headerRow, "control0")
        }
        if (test.at())
            test.waitFor(Workspace.extensions.questionKind === "form")
        if (test.at()) {
            test.check(Workspace.extensions.questionKind === "form", "the header's “Add habit” asks for a habit")
            Workspace.extensions.cancelQuestion()
        }
        if (test.at())
            test.waitFor(Workspace.extensions.questionKind === "")
        if (test.at())
            test.check(Workspace.extensions.questionKind === "", "the form closes")
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.lines !== null && test.model !== null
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
