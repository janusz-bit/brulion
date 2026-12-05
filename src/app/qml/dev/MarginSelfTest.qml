pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls.Basic
import Brulion

// MarginSelfTest — the new look's margin (docs/UI.md "The margin and Linie") with real input, in the
// editor playground (`brulion --editor --editor-script margintest --new-look`; ctest
// tst_editor_qml_margin, desktop, tst_editor_qml_margin_touch, a phone with --touch, and
// tst_editor_qml_margin_atrament, the page drawn by Atrament with --atrament-editor): an overdue
// task and a reminder have their ticks, a plain block none; on the QML editor the overdue one is
// crimson, the reminder's amber, the desktop labels it ("−1 d") and a phone does not, and a tick
// is named for screen readers; a click or tap on the overdue tick opens its due
// date's menu, on the reminder's the reminder's dialog — nothing written; the edited block shows
// its dot; a reminder typed into a block gives it a tick.
// Steps run on the playground's step runner (EditorPlayground.runSteps).
QtObject {
    id: test

    required property ApplicationWindow appWindow
    readonly property EditorPlayground window: test.appWindow as EditorPlayground
    required property BlockEditor editor
    required property PageController page
    required property FakeEditorHost host

    readonly property string path: "Margines.md"
    // (The playground's today: 2026-10-15.)
    readonly property string content: "- [ ] Zamówić płytki do łazienki 📅 2026-10-14\n"
        + "- Spotkanie z ekipą remontową ⏰ 2026-10-15 17:30\n"
        + "- Zwykły blok bez stanu\n"
    property int overdueRow: -1
    property int reminderRow: -1
    property int plainRow: -1
    readonly property bool atrament: editor.usesAtrament

    function check(ok: bool, what: string): void { window.check(ok, what) }
    function info(r: int): DevBlock { return window.info(r) }
    function rowWith(needle: string): int {
        for (let r = 0; r < page.blocks.count; ++r) {
            if (Js.indexOf(info(r).editText, needle) >= 0)
                return r
        }
        return -1
    }
    /// The page drawn by Atrament (null on the QML editor).
    function view(): AtramentView { return editor.atramentPage as AtramentView }
    /// A part of row `r`'s margin by its name (QML editor), null when not shown.
    function part(r: int, name: string): Item {
        const block = window.delegateAt(r)
        return block ? test.shownIn(block, name) : null
    }
    property point spot: Qt.point(-1, -1)
    function hasTick(r: int): bool {
        if (!test.atrament)
            return part(r, "marginTick") !== null
        const v = test.view()
        if (!v)
            return false
        test.spot = v.marginTickPoint(r)
        return test.spot.x >= 0
    }
    /// A click / tap on row `r`'s tick.
    function tapTick(r: int): void {
        if (!test.atrament) {
            window.tapItem(part(r, "marginTarget"))
            return
        }
        if (hasTick(r))
            window.tapPoint(test.view(), test.spot.x, test.spot.y)
    }
    function dateMenu(): BMenu { return editor.dateMenu }
    function dateMenuOpen(): bool { return test.dateMenu() !== null && test.dateMenu().opened }
    /// The first shown item named `name` under `root` (null for none).
    function shownIn(root: Item, name: string): Item { return DevTest.findShown(root, name) }
    function reminderDialog(): BReminderDialog {
        const d = editor.dialogsNow() as EditorDialogs
        return d ? d.reminderDialog : null
    }
    function reminderDialogOpen(): bool { return test.reminderDialog() !== null && test.reminderDialog().opened }

    function steps(): void {
        if (window.at()) {
            check(Theme.newLook && editor.marginShown, "the new look shows the margin (--new-look)")
            host.setFile(test.path, test.content)
            page.path = test.path
        }
        if (window.at()) window.waitStep(page.loaded && rowWith("Zwykły") >= 0 && hasTick(rowWith("Zamówić")),
                                         "the page is drawn with its ticks")
        if (window.at()) {
            overdueRow = rowWith("Zamówić")
            reminderRow = rowWith("Spotkanie")
            plainRow = rowWith("Zwykły")
            check(hasTick(overdueRow), "an overdue task has a tick")
            check(hasTick(reminderRow), "a reminder has a tick")
            check(!hasTick(plainRow), "a block without a state has none")
            check(editor.marginNamesAt(overdueRow) !== "" && editor.marginNamesAt(reminderRow) !== "",
                  "each tick says what it marks: " + editor.marginNamesAt(overdueRow) + " / "
                  + editor.marginNamesAt(reminderRow))
            if (!test.atrament) {
                const overdue = part(overdueRow, "marginTick") as Rectangle
                const reminder = part(reminderRow, "marginTick") as Rectangle
                check(overdue !== null && Qt.colorEqual(overdue.color, Theme.marginTickOverdue), "the overdue tick is crimson")
                check(reminder !== null && Qt.colorEqual(reminder.color, Theme.marginTickReminder), "the reminder's is amber")
                const label = part(overdueRow, "marginLabel")
                if (Theme.touchUi)
                    check(label === null, "a phone shows no label")
                else
                    check(label !== null && "" + DevTest.property(label, "text") === "−1 d",
                          "the desktop labels the overdue tick −1 d: " + (label ? DevTest.property(label, "text") : "none"))
                const target = part(reminderRow, "marginTarget")
                check(target !== null && "" + DevTest.property(target, "objectName") === "marginTarget"
                      && target.width >= (Theme.touchUi ? 20 : 24), "the tick has its hit area")
            }
        }
        // ---- A click on the reminder's tick: its dialog -----------------------------------------
        if (window.at()) tapTick(reminderRow)
        if (window.at()) window.waitStep(test.reminderDialogOpen(), "the reminder's tick opens its dialog")
        if (window.at()) check(page.zoomBlock < 0, "and zooms into nothing (the bullet under it on a phone): " + page.zoomBlock)
        if (window.at() && test.reminderDialog() !== null) test.reminderDialog().reject()
        if (window.at()) window.waitStep(test.reminderDialog() === null || !test.reminderDialog().visible, "the dialog closes")
        // ---- A click on the overdue tick: its due date's menu ----------------------------------
        if (window.at()) tapTick(overdueRow)
        if (window.at()) window.waitStep(test.dateMenuOpen(), (Theme.touchUi ? "a tap" : "a click")
                                         + " on the overdue tick opens its due date's menu")
        if (window.at()) {
            check(page.editingRow < 0, "and edits nothing")
            if (test.dateMenu() !== null)
                test.dateMenu().close()
        }
        if (window.at()) window.waitStep(test.dateMenu() === null || !test.dateMenu().visible, "the menu closes")
        if (window.at()) check(window.pageText() === test.content, "nothing is written: " + window.pageText())
        // ---- The edited block's dot; a reminder typed gives a tick ----------------------------------
        if (window.at()) page.startEditing(plainRow, -1)
        if (window.at()) window.waitStep(page.editingRow === plainRow
                                         && (test.atrament || part(plainRow, "marginDot") !== null),
                                         "the edited block shows its dot")
        // Named where it stands on the desktop: "editing" beside it (docs/UX-BENCHMARK.md "Round 2";
        // a phone shows no labels, a long press names it), its accessible name and tooltip too.
        if (window.at() && !test.atrament) {
            const label = part(plainRow, "marginDotLabel") as Text
            if (Theme.touchUi)
                check(label === null, "a phone shows no label beside the dot")
            else
                check(label !== null && label.text !== "" && label.x >= 0,
                      "the dot has its label beside it: " + (label !== null ? label.text : "none"))
            // A label that carries state: the margin's size (13 px, a step over Label size) in ink
            // muted (DESIGN.md "Meta"; the UX benchmark's round 3: "tiny and dim", round 4: "small").
            if (label !== null) {
                const size = QmlCall.integer(DevTest.property(label, "pixelSize"))
                check(size >= Theme.textMargin && Qt.colorEqual(label.color, Theme.fgMuted),
                      "the label is at the margin's size in ink muted: " + size + " px")
            }
        }
        if (window.at()) page.setEditText(plainRow, "Zwykły blok bez stanu ⏰ 2026-10-16 09:00", -1)
        if (window.at()) page.stopEditing()
        if (window.at()) window.waitStep(hasTick(plainRow), "a reminder typed gives the block its tick")
        if (window.at() && !test.atrament)
            check(part(plainRow, "marginDot") === null, "the dot goes with the editing")
    }

    Component.onCompleted: window.runSteps("margintest")
}
