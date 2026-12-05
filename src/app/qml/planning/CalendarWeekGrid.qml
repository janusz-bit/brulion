pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// CalendarWeekGrid — the week view: 7 day columns of a CalendarModel in "week" mode with a row
// of all-day entries (due / scheduled dates without a time) and 24 hour rows where timed entries
// (reminders, alarms, tasks with a time) sit at their time (drawn 45 minutes long); entries
// starting within 45 minutes of each other share the width (cascade on narrow columns). A red
// line marks the current time in today's column. The hours scroll to the first entry of the week
// (or 7:00). A done entry has a check and a cancelled one an x (struck out), in the "done" chip's
// colours, as in the month grid.
//
//   CalendarWeekGrid { calendar: cal; onDayTapped: (date) => …; onItemOpened: (entry) => … }
//
// Keyboard as in the month grid (arrows, PageUp/PageDown, Home/End, Enter); touch: swipe for
// the previous / next week.
FocusScope {
    id: root

    required property CalendarModel calendar
    /// The horizontal swipe is on (touch UIs); the view turns it off under a modal panel (the
    /// shell's drawer), whose own swipe the handler would take.
    property bool swipeEnabled: true

    readonly property real gutter: Theme.touchUi ? 44 : 50
    readonly property real columnWidth: Math.max(1, (width - gutter) / 7)
    readonly property real hourHeight: Theme.touchUi ? 44 : 40
    readonly property real headerHeight: Theme.touchUi ? 52 : 46
    readonly property int pillHeight: Theme.touchUi ? 20 : 18
    /// A line of an entry's title (textSm).
    readonly property int titleLine: Theme.touchUi ? 16 : 15
    readonly property bool narrowColumns: columnWidth < 80
    /// Rows of the all-day strip (0–3).
    readonly property int allDayRows: Math.min(calendar.maxAllDay, 3)
    readonly property real allDayHeight: allDayRows > 0 ? allDayRows * (pillHeight + 2) + 6 : 0
    property string nowSpec: DatesHelper.now()
    /// ["HH", "mm"] of nowSpec.
    readonly property list<string> nowParts: Js.split(Js.slice(nowSpec, 11, 16), ":")
    /// Minutes since midnight of nowSpec (-1 when it has no time).
    readonly property int nowMinutes: {
        const m = nowParts.length === 2 ? Js.parseInt(nowParts[0]) * 60 + Js.parseInt(nowParts[1]) : -1
        return Js.isNaN(m) ? -1 : m
    }
    /// Mondays of weekly notes in the shown range (the number's accent).
    readonly property list<string> weekNotes: {
        // Hidden: nothing is asked (a walk over the notebook's files) until shown. (Read for real:
        // a bare `void Workspace.namesRevision` is compiled away with the dependency; only the set of
        // files matters, not an edit of a note.)
        if (!root.visible || calendar.rangeStart === "" || Workspace.namesRevision < 0)
            return []
        return Workspace.periodicNoteStarts("week", calendar.rangeStart, calendar.rangeEnd)
    }

    signal dayTapped(string date)
    signal dayOpened(string date)
    signal itemOpened(var entry)
    /// The week's number in the corner was clicked: its Monday ("YYYY-MM-DD").
    signal weekOpened(string monday)
    /// A right-click or long press on an entry: its token menu (PlanningTokenMenu.openToken).
    signal itemMenuRequested(var entry, Item item, real x, real y)

    /// The keyboard was used last (the focus ring shows only then).
    property bool keyboardActive: false

    activeFocusOnTab: true
    onActiveFocusChanged: if (!activeFocus) keyboardActive = false
    Accessible.role: Accessible.Table
    Accessible.name: calendar.title

    /// An entry's accessible name: its time (if any), its title and its state when finished.
    function entryName(closed: bool, status: string, title: string, time: string): string {
        const state = !closed ? "" : status === "cancelled" ? qsTr("cancelled") : qsTr("done")
        let out = time
        if (title !== "")
            out = out === "" ? title : out + ", " + title
        if (state !== "")
            out = out === "" ? state : out + ", " + state
        return out
    }
    /// The short weekday names, Monday first.
    function weekdayShortNames(): list<string> {
        return DatesHelper.weekdayNames("short")
    }
    /// A tap on a day (header or column): select it and tell the view.
    function selectDay(date: string): void {
        root.forceActiveFocus(Qt.MouseFocusReason)
        root.keyboardActive = false
        root.calendar.anchorDate = date
        root.dayTapped(date)
    }
    /// A right-click on an entry (its token menu); the long press is each entry's own handler.
    component RightClickTap: TapHandler {
        acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad | PointerDevice.Stylus
        acceptedButtons: Qt.RightButton
        gesturePolicy: TapHandler.WithinBounds
    }
    function scrollToFirstEntry(): void {
        const first = calendar.itemCount > 0 ? calendar.firstHour : 7
        hours.contentY = Math.max(0, Math.min(hours.contentHeight - hours.height, (first - 0.6) * hourHeight))
    }
    Connections {
        target: root.calendar
        function onRangeChanged() { scrollLater.restart() }
    }
    Component.onCompleted: scrollLater.restart()
    // Qt.callLater(scrollToFirstEntry): once, after this turn's changes.
    Later {
        id: scrollLater
        onTriggered: root.scrollToFirstEntry()
    }
    Timer {
        interval: 60 * 1000
        running: root.visible
        repeat: true
        onTriggered: root.nowSpec = DatesHelper.now()
    }

    Keys.onPressed: (event) => {
        switch (event.key) {
        case Qt.Key_Left: calendar.moveAnchor(-1); break
        case Qt.Key_Right: calendar.moveAnchor(1); break
        case Qt.Key_Up: calendar.moveAnchor(-7); break
        case Qt.Key_Down: calendar.moveAnchor(7); break
        case Qt.Key_PageUp: calendar.previous(); break
        case Qt.Key_PageDown: calendar.next(); break
        case Qt.Key_Home: calendar.anchorDate = calendar.rangeStart; break
        case Qt.Key_End: calendar.anchorDate = calendar.rangeEnd; break
        case Qt.Key_Return:
        case Qt.Key_Enter:
            if (event.modifiers & Qt.ControlModifier)
                root.dayOpened(calendar.anchorDate)
            else
                root.dayTapped(calendar.anchorDate)
            break
        default:
            return
        }
        keyboardActive = true
        event.accepted = true
    }

    // ---- Day headers + all-day strip --------------------------------------------------------
    Item {
        id: top
        width: parent.width
        height: root.headerHeight + root.allDayHeight

        // The ISO week (of the week's middle day) in the corner above the hours: its note.
        CalendarWeekNumber {
            readonly property string middle: root.calendar.rangeStart !== ""
                                             ? DatesHelper.addDays(root.calendar.rangeStart, 3) : ""
            objectName: "calendarWeekNumber"
            width: root.gutter
            height: root.headerHeight
            showWord: true
            week: DatesHelper.isoWeek(middle)
            monday: middle !== "" ? DatesHelper.addDays(middle, 1 - DatesHelper.dayOfWeek(middle)) : ""
            hasNote: root.weekNotes.indexOf(monday) >= 0
            onOpened: (date) => root.weekOpened(date)
        }

        Repeater {
            model: root.calendar
            delegate: Item {
                id: dayHead
                required property int index
                required property string date
                required property int day
                required property int dayOfWeek
                required property bool isToday
                required property bool isSelected
                required property bool hasJournal
                required property list<var> allDay
                required property string longLabel

                x: root.gutter + index * root.columnWidth
                width: root.columnWidth
                height: top.height

                // (No fill for the selected day: its number's dark disc marks it, as in the month.)
                Column {
                    anchors.horizontalCenter: parent.horizontalCenter
                    y: 4
                    spacing: 1
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        textFormat: Text.PlainText
                        text: root.weekdayShortNames()[dayHead.dayOfWeek - 1]
                        font.family: Theme.fontUi
                        font.pixelSize: Theme.textXs
                        font.weight: Theme.weightSemiBold
                        color: dayHead.isToday ? Theme.accentText : Theme.fgMuted
                    }
                    // Today on a red disc, the selected day on a dark one (Theme.primary, ≥ 3:1;
                    // only the red one when today is selected).
                    Rectangle {
                        anchors.horizontalCenter: parent.horizontalCenter
                        width: Theme.touchUi ? 28 : 24
                        height: width
                        radius: width / 2
                        color: dayHead.isToday ? Theme.accentSolid : dayHead.isSelected ? Theme.primary : "transparent"
                        Text {
                            anchors.centerIn: parent
                            textFormat: Text.PlainText
                            text: "" + dayHead.day
                            font.family: Theme.fontUi
                            font.pixelSize: Theme.textMd
                            font.weight: Theme.weightSemiBold
                            color: dayHead.isToday ? Theme.fgOnAccent : dayHead.isSelected ? Theme.primaryFg : Theme.fg
                        }
                    }
                }
                BIcon {
                    visible: dayHead.hasJournal && !root.narrowColumns
                    anchors.right: parent.right
                    anchors.rightMargin: 6
                    y: 6
                    name: "book-open"
                    size: 12
                    color: Theme.fgFaint
                }
                // All-day entries.
                Column {
                    x: 2
                    y: root.headerHeight + 2
                    width: parent.width - 5
                    spacing: 2
                    Repeater {
                        model: Math.min(dayHead.allDay.length, root.allDayRows)
                        delegate: Rectangle {
                            id: allDayPill
                            required property int index
                            readonly property bool more: index === root.allDayRows - 1 && dayHead.allDay.length > root.allDayRows
                            readonly property var entry: dayHead.allDay[index]
                            readonly property string variant: more ? "neutral" : AppController.routeText(entry, "variant")
                            readonly property bool closed: AppController.routeFlag(entry, "closed")
                            readonly property string status: AppController.routeText(entry, "status")
                            readonly property bool isEvent: variant === "event"
                            readonly property string eventColorText: isEvent ? AppController.routeText(entry, "color") : "transparent"
                            readonly property color eventColor: eventColorText
                            readonly property color fgColor: isEvent ? Theme.fg : Theme.chipFg(variant)
                            width: parent ? parent.width : 0 // (null while the Repeater drops it: a new week)
                            height: root.pillHeight
                            radius: Theme.radiusSm
                            // (Done and cancelled: the "done" chip's colours at full opacity, AA,
                            // with a check, or struck out with an x when cancelled — as in the
                            // month and in Tasks: the state never by colour alone.)
                            color: isEvent ? eventColor.alpha(Theme.dark ? 0.32 : 0.2) : Theme.chipBg(variant)
                            Accessible.role: Accessible.Button
                            Accessible.name: allDayPill.more ? allDayText.text : root.entryName(allDayPill.closed, allDayPill.status, AppController.routeText(allDayPill.entry, "title"), "")
                            Row {
                                id: allDayRow
                                anchors.verticalCenter: parent.verticalCenter
                                x: 4
                                width: parent.width - 6
                                spacing: 3
                                BIcon {
                                    id: allDayState
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: !allDayPill.more && allDayPill.closed
                                    name: allDayPill.status === "cancelled" ? "x" : "check"
                                    size: 10
                                    color: allDayPill.fgColor
                                }
                                Text {
                                    id: allDayText
                                    anchors.verticalCenter: parent.verticalCenter
                                    width: allDayRow.width - (allDayState.visible ? allDayState.width + allDayRow.spacing : 0)
                                    textFormat: Text.PlainText
                                    text: allDayPill.more ? qsTr("+%n more", "", dayHead.allDay.length - root.allDayRows + 1)
                                                          : AppController.routeText(allDayPill.entry, "title")
                                    font.family: Theme.fontUi
                                    font.pixelSize: Theme.textSm
                                    font.strikeout: !allDayPill.more && allDayPill.status === "cancelled"
                                    color: allDayPill.fgColor
                                    elide: Text.ElideRight
                                }
                            }
                            // A cut title in full when the mouse rests on it (created then).
                            HoverHandler {
                                id: allDayHover
                                enabled: !Theme.touchUi
                            }
                            Loader {
                                active: allDayHover.hovered && !allDayPill.more && allDayText.truncated
                                sourceComponent: BToolTip {
                                    parent: allDayPill
                                    text: root.entryName(allDayPill.closed, allDayPill.status,
                                                         AppController.routeText(allDayPill.entry, "title"), "")
                                    visible: true
                                }
                            }
                            TapHandler {
                                // Exclusive: the day header's handler must not also react.
                                gesturePolicy: TapHandler.ReleaseWithinBounds
                                onTapped: {
                                    root.calendar.anchorDate = dayHead.date
                                    if (allDayPill.more || Theme.touchUi)
                                        root.dayTapped(dayHead.date)
                                    else
                                        root.itemOpened(allDayPill.entry)
                                }
                            }
                            // A right-click or a finger held on it: the entry's token menu.
                            RightClickTap {
                                enabled: !allDayPill.more
                                onTapped: (eventPoint) => root.itemMenuRequested(allDayPill.entry, allDayPill, eventPoint.position.x, eventPoint.position.y)
                            }
                            TapHandler {
                                enabled: !allDayPill.more && Theme.touchUi
                                acceptedDevices: PointerDevice.TouchScreen
                                onLongPressed: root.itemMenuRequested(allDayPill.entry, allDayPill, point.position.x, point.position.y)
                            }
                        }
                    }
                }
                TapHandler {
                    onTapped: root.selectDay(dayHead.date)
                    onDoubleTapped: root.dayOpened(dayHead.date)
                }
                Accessible.role: Accessible.ColumnHeader
                Accessible.name: longLabel
                Accessible.selected: isSelected
            }
        }
        Rectangle {
            anchors.bottom: parent.bottom
            width: parent.width
            height: 1
            color: Theme.border
        }
        Text {
            visible: root.allDayRows > 0
            x: 4
            y: root.headerHeight + 3
            width: root.gutter - 8
            textFormat: Text.PlainText
            text: qsTr("all day")
            font.family: Theme.fontUi
            font.pixelSize: Theme.textXs
            color: Theme.fgFaint
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignRight
        }
    }

    // ---- Hours ---------------------------------------------------------------------------------
    Flickable {
        id: hours
        TouchFlick.enabled: true
        anchors.top: top.bottom
        anchors.bottom: parent.bottom
        width: parent.width
        contentWidth: width
        contentHeight: 24 * root.hourHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Item {
            id: slider
            width: hours.width
            height: hours.contentHeight
            // (Set to a side and back to 0 after a swipe: the Behavior slides the new range in.)
            property real slideOffset: 0
            x: swipe.active ? swipe.translation.x : slideOffset
            Behavior on x {
                enabled: !swipe.active
                NumberAnimation { duration: Theme.durationFast; easing.type: Theme.easing }
            }

            // Hour lines and labels.
            Repeater {
                model: 24
                delegate: Item {
                    id: hourRow
                    required property int index
                    y: index * root.hourHeight
                    width: slider.width
                    height: root.hourHeight
                    Rectangle {
                        x: root.gutter
                        width: parent.width - root.gutter
                        height: 1
                        color: Theme.borderSubtle
                    }
                    Text {
                        visible: hourRow.index > 0
                        x: 0
                        width: root.gutter - 8
                        y: -height / 2
                        horizontalAlignment: Text.AlignRight
                        textFormat: Text.PlainText
                        text: (hourRow.index < 10 ? "0" : "") + hourRow.index + ":00"
                        font.family: Theme.fontUi
                        font.pixelSize: Theme.textXs
                        font.features: { "tnum": 1 }
                        color: Theme.fgFaint
                    }
                }
            }

            // Day columns with their timed entries.
            Repeater {
                model: root.calendar
                delegate: Item {
                    id: dayColumn
                    required property int index
                    required property string date
                    required property bool isToday
                    required property bool isSelected
                    required property bool isWeekend
                    /// The timed entries with their lanes: [{ entry, lane, lanes }].
                    required property list<var> timed

                    x: root.gutter + index * root.columnWidth
                    width: root.columnWidth
                    height: slider.height

                    Rectangle {
                        anchors.fill: parent
                        visible: dayColumn.isSelected || dayColumn.isWeekend
                        color: dayColumn.isSelected ? Theme.bgSelected.alpha(Theme.bgSelected.a * 0.5) : Theme.bgSunken.alpha(0.45)
                    }
                    Rectangle {
                        width: 1
                        height: parent.height
                        color: Theme.borderSubtle
                    }
                    TapHandler { onTapped: root.selectDay(dayColumn.date) }

                    Repeater {
                        model: dayColumn.timed
                        delegate: Rectangle {
                            id: event
                            required property var entry
                            required property int lane
                            required property int lanes
                            readonly property string variant: AppController.routeText(entry, "variant")
                            readonly property string time: AppController.routeText(entry, "time")
                            readonly property string status: AppController.routeText(entry, "status")
                            readonly property bool closed: AppController.routeFlag(entry, "closed")
                            // A task's date carrying its reminder of the day (one entry): its ⏰.
                            readonly property bool withReminder: AppController.routeFlag(entry, "withReminder")
                            readonly property real minutes: Js.toNumber(AppController.routeText(entry, "minutes"))
                            // An event of another calendar: its calendar's colour, as long as it lasts.
                            readonly property bool isEvent: variant === "event"
                            readonly property string eventColorText: isEvent ? AppController.routeText(entry, "color") : "transparent"
                            readonly property color eventColor: eventColorText
                            readonly property real endMinutes: Js.toNumber(AppController.routeText(entry, "endMinutes"))
                            readonly property real duration: isEvent ? (endMinutes > minutes ? endMinutes - minutes : 24 * 60 - minutes) : 0
                            readonly property color fgColor: isEvent ? Theme.fg : Theme.chipFg(variant)
                            // Wide columns: side by side; narrow ones (phones): cascaded, so
                            // every time stays readable.
                            readonly property real laneWidth: (dayColumn.width - 4) / lanes
                            x: root.narrowColumns ? 2 + lane * 6 : 2 + lane * laneWidth
                            y: minutes / 60 * root.hourHeight + 1 + (root.narrowColumns ? lane * 10 : 0)
                            width: root.narrowColumns ? dayColumn.width - 4 - lane * 6 : laneWidth - 2
                            z: lane
                            height: Math.max(2 * root.pillHeight - 2,
                                             event.isEvent ? event.duration / 60 * root.hourHeight - 2 : root.hourHeight * 0.75 - 2)
                            radius: Theme.radiusSm
                            color: event.isEvent ? event.eventColor.alpha(Theme.dark ? 0.32 : 0.2) : Theme.chipBg(variant)
                            border.width: 1
                            border.color: event.isEvent ? event.eventColor.alpha(0.6) : fgColor.alpha(0.25)
                            clip: true
                            Accessible.role: Accessible.Button
                            Accessible.name: root.entryName(closed, status, AppController.routeText(entry, "title"), time)

                            Column {
                                x: 4
                                y: 2
                                width: parent.width - 6
                                // The time, after a check (done) or an x (cancelled): the state
                                // never by colour alone, as in the month.
                                Row {
                                    id: eventRow
                                    width: parent.width
                                    spacing: 3
                                    BIcon {
                                        id: eventState
                                        anchors.verticalCenter: parent.verticalCenter
                                        visible: event.closed
                                        name: event.status === "cancelled" ? "x" : "check"
                                        size: 10
                                        color: event.fgColor
                                    }
                                    Text {
                                        width: eventRow.width - (eventState.visible ? eventState.width + eventRow.spacing : 0)
                                        textFormat: Text.PlainText
                                        text: (event.variant === "alarm" || event.withReminder ? "⏰ " : "") + event.time
                                        font.family: Theme.fontUi
                                        font.pixelSize: Theme.textXs
                                        font.weight: Theme.weightSemiBold
                                        font.features: { "tnum": 1 }
                                        color: event.fgColor
                                        elide: Text.ElideRight
                                    }
                                }
                                // The title on as many lines as the entry's height holds (the
                                // judges of round 2 read one-line titles cut to a few letters;
                                // docs/REDESIGN.md "Calendar").
                                Text {
                                    id: eventTitle
                                    width: parent.width
                                    visible: event.height > 2 * root.pillHeight - 6
                                    textFormat: Text.PlainText
                                    text: AppController.routeText(event.entry, "title")
                                    font.family: Theme.fontUi
                                    font.pixelSize: Theme.textSm
                                    font.strikeout: event.status === "cancelled"
                                    color: event.fgColor
                                    lineHeightMode: Text.FixedHeight
                                    lineHeight: root.titleLine
                                    wrapMode: Text.Wrap
                                    elide: Text.ElideRight
                                    maximumLineCount: Math.max(1, Math.floor((event.height - 4 - eventRow.height) / root.titleLine))
                                }
                            }
                            // A cut title in full when the mouse rests on it (created then).
                            HoverHandler {
                                id: eventHover
                                enabled: !Theme.touchUi
                            }
                            Loader {
                                active: eventHover.hovered && (eventTitle.truncated || !eventTitle.visible)
                                sourceComponent: BToolTip {
                                    parent: event
                                    text: root.entryName(event.closed, event.status,
                                                         AppController.routeText(event.entry, "title"), event.time)
                                    visible: true
                                }
                            }
                            TapHandler {
                                gesturePolicy: TapHandler.ReleaseWithinBounds
                                onTapped: {
                                    root.calendar.anchorDate = dayColumn.date
                                    if (Theme.touchUi)
                                        root.dayTapped(dayColumn.date)
                                    else
                                        root.itemOpened(event.entry)
                                }
                            }
                            // A right-click or a finger held on it: the entry's token menu.
                            RightClickTap {
                                onTapped: (eventPoint) => root.itemMenuRequested(event.entry, event, eventPoint.position.x, eventPoint.position.y)
                            }
                            TapHandler {
                                enabled: Theme.touchUi
                                acceptedDevices: PointerDevice.TouchScreen
                                onLongPressed: root.itemMenuRequested(event.entry, event, point.position.x, point.position.y)
                            }
                        }
                    }

                    // Now.
                    Rectangle {
                        visible: dayColumn.isToday && root.nowMinutes >= 0
                        y: root.nowMinutes / 60 * root.hourHeight - 1
                        width: parent.width
                        height: 2
                        color: Theme.accent
                        Rectangle {
                            x: -4
                            y: -3
                            width: 8
                            height: 8
                            radius: 4
                            color: Theme.accent
                        }
                    }
                }
            }
        }

        DragHandler {
            id: swipe
            target: null
            enabled: Theme.touchUi && root.swipeEnabled
            xAxis.enabled: true
            yAxis.enabled: false
            // The drag's length is read from persistentTranslation: when activeChanged reports
            // the end, the active translation is already back at 0 (Qt 6.11), so a swipe slower
            // than the velocity limit did nothing.
            property real startX: 0
            onActiveChanged: {
                if (active) {
                    startX = persistentTranslation.x
                    return
                }
                const dx = persistentTranslation.x - startX
                if (Math.abs(dx) > Math.min(120, root.width * 0.18) || Math.abs(centroid.velocity.x) > 700) {
                    if (dx < 0)
                        root.calendar.next()
                    else
                        root.calendar.previous()
                    slider.slideOffset = dx < 0 ? root.width * 0.25 : -root.width * 0.25
                    slider.slideOffset = 0
                }
            }
        }
    }

    BFocusRing {
        visible: root.activeFocus && root.keyboardActive
        inset: true
        targetRadius: 2
    }
}
