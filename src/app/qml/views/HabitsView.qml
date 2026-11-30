pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// HabitsView — route "habits" ({month?, open?}, docs/UI.md "Habits"): the built-in habits extension
// (src/core/extensions/builtin/nawyki.luau, docs/SYNTAX.md §5 "Habits") through its view "month",
// drawn by ShellExtensionView (place "page"): the view's header — "Add habit" — and the month's
// pager (b.ui.header, b.ui.pager), a summary of today, then a card per habit — today's check (a
// tap ticks it, again opens it; a right-click or a long press: done / skipped / no check), its
// name, its schedule, the "⋯" menu, the streaks and the month grid, whose past days are ticked the
// same way. Every check is written into the day's journal by the extension's action "set" (a task
// tagged #nawyk); its toast has Undo. A tick written in the journal itself shows here as well (the
// view is drawn again when notes change). The pager moves every grid (the view drawn with another
// `month`); "Add habit" is the extension's command "add" (a form in ShellExtensionQuestion).
//
// Route parameters: month ("YYYY-MM"; none: this month), open ("add" = "Add habit" at once —
// screenshots).
//
// Contract with the shell (qml/shell/ShellRouteView.qml): `route`, optional `title`.
FocusScope {
    id: root

    property var route: ({})
    readonly property string title: qsTr("Habits")
    readonly property int maximumWidth: 720
    readonly property WorkspaceExtensions extensions: Workspace.extensions
    /// The month shown ("YYYY-MM"); "" is this month.
    property string month: ""
    readonly property string thisMonth: Js.slice(DatesHelper.today, 0, 7)

    function applyRoute(): void {
        const month = AppController.routeText(root.route, "month")
        root.showMonth(month)
        root.addPending = AppController.routeText(root.route, "open") === "add"
        if (root.addPending)
            addLater.restart()
    }
    /// The month "YYYY-MM" ("" or not one: this month).
    function showMonth(month: string): void {
        root.month = DatesHelper.isValidDate(month + "-01") && month !== root.thisMonth ? Js.slice(month, 0, 7) : ""
    }
    function addHabit(): void {
        if (AppSettings.habitsEnabled)
            root.extensions.runCommand("nawyki", "add", "", -1)
    }
    /// open: "add" — as soon as the notebook is read (a new habit goes to the habits' page).
    property bool addPending: false
    Timer {
        id: addLater
        interval: 300 // the view draws the habits first
        onTriggered: {
            if (!root.addPending || Workspace.indexing)
                return
            root.addPending = false
            root.addHabit()
        }
    }
    Connections {
        target: Workspace
        function onIndexingChanged() {
            if (root.addPending)
                addLater.restart()
        }
    }

    onRouteChanged: applyRoute()
    Component.onCompleted: {
        applyRoute()
        lines.forceActiveFocus()
    }
    focus: true

    // (← / → and Page Up / Page Down are the view's pager's.)
    Keys.onPressed: (event) => {
        if (event.modifiers !== Qt.NoModifier || !AppSettings.habitsEnabled)
            return
        if (event.key === Qt.Key_N) {
            root.addHabit()
            event.accepted = true
        }
    }

    ExtensionView {
        id: habits
        place: "page"
        objectName: "habitsModel"
        extensions: root.extensions
        extension: "nawyki"
        view: "month"
        paramKey: "month"
        paramValue: root.month
        // A habit's definition (its page at its line), a link's page: opened, or made when missing.
        onPageRequested: (page, line) => AppController.openNamedPage(page, line)
        onJournalRequested: (date) => AppController.openJournal(date)
        // The view's own month links ({ month }; none: this month).
        onViewRequested: (view, params) => root.showMonth(AppController.routeText(params, "month"))
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.bg
    }

    ShellExtensionView {
        id: lines
        objectName: "habitsList"
        anchors.fill: parent
        visible: AppSettings.habitsEnabled
        focus: true
        lines: habits
        maximumWidth: root.maximumWidth
        Accessible.name: qsTr("Habits")

        header: Item {
            width: lines.width
            height: errorText.visible ? errorText.y + errorText.height + Theme.space3 : Theme.space3
            BText {
                id: errorText
                x: lines.inset
                y: Theme.narrow ? Theme.space3 : Theme.space5
                width: lines.lineWidth
                visible: habits.error !== ""
                text: qsTr("The view could not be drawn: %1").arg(habits.error)
                color: Theme.danger
                wrapMode: Text.Wrap
            }
        }
    }

    BEmptyState {
        objectName: "habitsOff"
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 440)
        visible: !AppSettings.habitsEnabled
        iconName: "flame"
        title: qsTr("Habits are off")
        description: qsTr("Recurring points of the day ticked in the journal (“- [x] Reading #habit”), with streaks and a month grid. Switch them on in Settings → Extensions.")
        actionText: qsTr("Switch on")
        onActionTriggered: AppSettings.habitsEnabled = true
    }
}
