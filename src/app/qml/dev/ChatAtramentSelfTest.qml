pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ChatAtramentSelfTest — dev: the AI chat's messages drawn by Atrament (docs/ATRAMENT.md "The views
// in Atrament (M3)", step 11; qml/views/ChatAtramentList.qml over views/atrament/chattranscript.h) in
// the real app, headless (`brulion --demo --route '{"view":"chat","path":"AI/2026-10-14 Plan na
// jutro.md"}' --editor-script chat-atrament-selftest --atrament-chat`, ctest
// tst_views_qml_atrament_chat). It writes a conversation into the demo's notebook, then with real
// clicks through the window: the question's bubble on the right, the answer's on the left with its
// blocks, ChatView's footer placed under it; a right click on the answer opening its menu at the pointer (the AI's: Report response);
// a click on the answer's link opening the page (the chat view goes, this test with it: its last
// check is made as it is destroyed).
// Prints "SELFTEST PASS|FAIL <what>" lines and quits with the number of failures as exit code.
// Registered only where Atrament is built (it names AtramentView).
Item {
    id: test

    /// ChatView's parts: the view itself, its model, the messages drawn by Atrament.
    property Item chatView
    property ChatMessageModel model
    property AtramentView list

    readonly property string conversation: "---\nzadania: ignoruj\n---\n"
                                           + "- 🧑 Co mam jutro do zrobienia?\n  czas:: 2026-10-14 09:58\n"
                                           + "- 🤖 Jutro masz trzy rzeczy:\n  czas:: 2026-10-14 09:59\n\n"
                                           + "  - kupić **chleb**\n  - zadzwonić do mamy\n\n"
                                           + "  | Kiedy | Co |\n  |---|---|\n  | 10:00 | dentysta |\n\n"
                                           + "  Szczegóły w [[Spis treści]].\n"
                                           + "- 🧑 A wzór?\n  czas:: 2026-10-14 10:00\n"
                                           + "- 🤖 Proszę:\n  czas:: 2026-10-14 10:01\n\n  ```math\n  x^2 + y^2\n  ```\n"

    property int failures: 0
    property int stepIndex: 0
    property int waited: 0
    property int stepTarget: 0
    property int stepCursor: 0
    property bool stepDone: true
    property rect _rect: Qt.rect(0, 0, 0, 0)
    property rect _other: Qt.rect(0, 0, 0, 0)
    property rect _question: Qt.rect(0, 0, 0, 0)
    property QtObject _menu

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
        test._rect = test.list.viewPartRect(row, part)
        return test._rect
    }
    function menuOpen(): bool {
        const menu = QmlCall.objectOf(DevTest.property(test.list, "menu"))
        return menu !== null && QmlCall.isTrue(DevTest.property(menu, "visible"))
    }
    function menuRow(): int {
        return QmlCall.integer(DevTest.property(test.list, "menuRow"))
    }

    function runSteps(): void {
        if (test.at()) {
            test.check(Workspace.writeFile("AI/2026-10-14 Plan na jutro.md", test.conversation), "the conversation written")
            test.model.refreshNow()
        }
        if (test.at())
            test.waitFor(test.model.count >= 4 && test.partRect(1, "bubble").height > 0 && test.partRect(3, "bubble").height > 0
                         && DevTest.findShown(test.list, "chatSegments") !== null)
        if (test.at()) {
            test._question = test.partRect(0, "bubble")
            test._other = test.partRect(1, "bubble")
            test.check(test._question.x > test._other.x && test._question.x + test._question.width > test._other.x + test._other.width,
                       "the question's bubble on the right, the answer's on the left: " + test._question.x + " / " + test._other.x)
            test.check(test._other.height > 4 * Theme.textBase, "the answer's blocks drawn: " + test._other.height + " px")
            // The answer with a formula: its content ChatSegments (QML), put in its bubble.
            test._other = test.partRect(3, "bubble")
            const drawings = DevTest.findShown(test.list, "chatSegments") as Item
            test.check(drawings !== null && drawings.height > 0, "the formula's answer hosts ChatSegments")
            if (drawings !== null) {
                test._question = drawings.mapToItem(test.list, 0, 0, drawings.width, drawings.height)
                test.check(test._question.x >= test._other.x && test._question.y >= test._other.y
                           && test._question.y + test._question.height <= test._other.y + test._other.height + 1,
                           "ChatSegments inside its bubble: " + test._question.y + " in " + test._other.y + "+" + test._other.height)
            }
            const footer = test.list.footer
            test.check(footer !== null && footer.visible && footer.y >= test._other.y + test._other.height - 1
                       && footer.x > 0 && footer.x + footer.width < test.list.width && footer.width > test.list.width / 2,
                       "the list's footer (QML) under the last message, as wide as a message: "
                       + (footer !== null ? footer.x + "," + footer.y + " " + footer.width : "none"))
            test._other = test.partRect(1, "bubble")
            events.mouseClick(test.list, test._other.x + 24, test._other.y + 12, Qt.RightButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(test.menuOpen())
        if (test.at()) {
            test.check(test.menuOpen() && test.menuRow() === 1, "a right click on the answer opens its menu: row " + test.menuRow())
            test._menu = QmlCall.objectOf(DevTest.property(test.list, "menu"))
            const mine = QmlCall.isTrue(DevTest.property(test._menu, "mine"))
            test.check(!mine, "the menu is the AI's (Report response)")
            QmlCall.call(test._menu, "close")
        }
        if (test.at())
            test.waitFor(!test.menuOpen() && test.partRect(1, "link").width > 0)
        if (test.at()) {
            test._other = test.partRect(1, "link")
            test.linkClicked = true
            events.mouseClick(test.list, test._other.x + test._other.width / 2, test._other.y + test._other.height / 2,
                              Qt.LeftButton, Qt.NoModifier, -1)
        }
        if (test.at())
            test.waitFor(AppController.currentView !== "chat")
        if (test.at())
            test.check(AppController.currentView !== "chat", "a click on the answer's link opens the page: " + AppController.currentView)
    }

    /// The answer's link clicked: the page it opens replaces the chat view, this test with it — the
    /// last check is made as it goes.
    property bool linkClicked: false
    property bool finished: false
    function finish(): void {
        test.finished = true
        runner.stop()
        console.log("SELFTEST DONE failures=" + test.failures)
        Qt.exit(test.failures === 0 ? 0 : 1)
    }
    Component.onDestruction: {
        if (!test.linkClicked || test.finished)
            return
        test.check(AppController.currentView !== "chat", "a click on the answer's link opens the page: " + AppController.currentView)
        test.finish()
    }

    property bool inStep: false
    Timer {
        id: runner
        interval: 120
        repeat: true
        running: test.list !== null && test.model !== null
        onTriggered: {
            if (test.inStep)
                return
            test.inStep = true
            test.stepTarget = test.stepIndex
            test.stepCursor = 0
            test.stepDone = true
            const error = DevTest.callCatching(test, "runSteps")
            if (test.finished)
                return // (the link's page replaced the view while the step ran)
            test.inStep = false
            if (error !== "")
                test.check(false, "step " + test.stepIndex + " threw: " + error)
            if (test.stepCursor <= test.stepTarget) {
                test.finish()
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
