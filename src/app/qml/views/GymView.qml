pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// GymView — route "gym" ({tab?, exercise?, id?, weeks?, range?}, docs/UI.md "Gym"): the built-in
// gym extension (src/core/extensions/builtin/silownia.luau, docs/SYNTAX.md §5 "Gym") through its
// views, drawn by ShellExtensionView — each, on this page, with the gym's header ("Start a
// workout"), its tabs and its rest timer (b.ui.header, tabs, timer): "Today" — today's workout (the #trening block of today's daily
// note) with a check, the last set's weight and reps as steppers, "+ set" / "− set" for each
// exercise, each change one line of the note; "Progress" — every exercise with its record, one
// exercise's chart of the estimated one-rep max and its sessions; "Volume" — sets × reps × weight
// per muscle and week (a heat map, this week against the average); "Weight" — the body weight log
// (quick entry, a chart with its trend). The catalog ("catalog": search, muscle, equipment) and one
// of its exercises ("exercise", `id`) are views without a tab, opened from Today and the palette.
// "Start a workout" writes a plan (a page tagged #plan-treningowy) into today's note, weights from
// the last session (the extension's "start" command, its question in ShellExtensionQuestion).
// Adding a set starts the rest timer (the banner; a notification when it ends — also with the app
// closed where the platform arms it: WorkspaceExtensions' timer alarms).
//
// Route parameters: tab ("today" | "progress" | "volume" | "weight" | "catalog" | "exercise"), the
// view's params (exercise, id, weeks, range), open ("start" = "Start a workout" at once —
// screenshots).
//
// Contract with the shell (qml/shell/ShellRouteView.qml): `route`, optional `title`.
FocusScope {
    id: root

    property var route: ({})
    readonly property string title: qsTr("Gym")
    readonly property int maximumWidth: 720
    readonly property WorkspaceExtensions extensions: Workspace.extensions
    property string tab: "today"
    property string exercise: ""

    function applyRoute(): void {
        const exercise = AppController.routeText(root.route, "exercise")
        const tab = AppController.routeText(root.route, "tab")
        root.exercise = exercise
        root.tab = tab === "progress" || tab === "volume" || tab === "weight" || tab === "catalog" || tab === "exercise"
                   ? tab : exercise !== "" ? "progress" : "today"
        // The route's other keys are the view's params (an exercise, a catalog id, weeks, a range).
        gym.setRouteParams(root.route)
        root.startPending = AppController.routeText(root.route, "open") === "start"
        if (root.startPending)
            startLater.restart()
    }
    /// open: "start" — as soon as the notebook is read (the plans come from its index).
    property bool startPending: false
    Timer {
        id: startLater
        interval: 300 // the view draws today's workout first
        onTriggered: {
            if (!root.startPending || Workspace.indexing)
                return
            root.startPending = false
            root.extensions.runCommand("silownia", "start", "", -1)
        }
    }
    Connections {
        target: Workspace
        function onIndexingChanged() {
            if (root.startPending)
                startLater.restart()
        }
    }

    onRouteChanged: applyRoute()
    Component.onCompleted: {
        applyRoute()
        lines.forceActiveFocus()
    }
    focus: true

    ExtensionView {

        place: "page"
        id: gym
        objectName: "gymModel"
        extensions: root.extensions
        extension: "silownia"
        view: root.tab
        // A link's page (an exercise's): opened, or made when it does not exist yet.
        onPageRequested: (page, line) => AppController.openNamedPage(page, line)
        onJournalRequested: (date) => AppController.openJournal(date)
        onViewRequested: (view, params) => AppController.navigate(gym.tabRoute("gym", view, params))
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.bg
    }

    ShellExtensionView {
        id: lines
        objectName: "gymLines"
        anchors.fill: parent
        visible: AppSettings.gymEnabled
        focus: true
        lines: gym
        maximumWidth: root.maximumWidth
        Accessible.name: root.tab === "today" ? qsTr("Today's workout")
                         : root.tab === "volume" ? qsTr("Weekly volume")
                         : root.tab === "weight" ? qsTr("Body weight")
                         : root.tab === "catalog" || root.tab === "exercise" ? qsTr("Exercise catalog") : qsTr("Progress")

        // (Its header, its tabs and the rest timer are the gym's view's own: b.ui.header, b.ui.tabs,
        // b.ui.timer, drawn on its page — place "page".)
        header: Item {
            width: lines.width
            height: errorText.visible ? errorText.y + errorText.height + Theme.space3 : Theme.space3
            BText {
                id: errorText
                x: lines.inset
                y: Theme.narrow ? Theme.space3 : Theme.space5
                width: lines.lineWidth
                visible: gym.error !== ""
                text: qsTr("The view could not be drawn: %1").arg(gym.error)
                color: Theme.danger
                wrapMode: Text.Wrap
            }
        }
    }

    BEmptyState {
        objectName: "gymOff"
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Theme.space6, 440)
        visible: !AppSettings.gymEnabled
        iconName: "dumbbell"
        title: qsTr("The gym is off")
        description: qsTr("Workouts written in the journal (“- [[Squat]] 100 kg 5×5”), plans, rest timer, progress, weekly volume and body weight. Switch it on in Settings → Extensions.")
        actionText: qsTr("Switch on")
        onActionTriggered: AppSettings.gymEnabled = true
    }
}
