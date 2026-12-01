pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// GraphAtramentCanvas — the link graph drawn by Atrament (AppSettings.viewsAtrament, Settings →
// Editor, or `--atrament-views`; docs/ATRAMENT.md "Views of the notebook", Graph): GraphView's
// GraphModel drawn by views/atrament/graphview.h in the GraphItem's place, with GraphItem's colours.
// GraphView loads it by file name where Atrament is built; what the drawing tells (viewAction) goes
// to GraphView's atramentAction(), what GraphView asks goes back as viewCommand().
AtramentView {
    id: canvas

    /// GraphView (an Item: its functions are called by name).
    property Item graphView
    /// The room kept clear of the toolbar when the graph is fitted (GraphItem.fitTopMargin).
    property real fitTop: Theme.space8

    view: "graph"
    focus: true
    viewLook: ({
        background: Theme.bg,
        // (The new look — docs/REDESIGN.md "Screens → Graph": the dots in ink ringed in Ground, tags
        // violet, the links in ink faint, the highlighted node and its neighbours lit in ink, today
        // and the current page coral; GraphView's GraphItem and legend the same colours.)
        edge: Theme.newLook ? Theme.fgFaint : Theme.fg.alpha(Theme.dark ? 0.5 : 0.42),
        highlight: Theme.newLook ? Theme.fg : Theme.accent,
        page: Theme.newLook ? Theme.fgMuted : Theme.link,
        journal: Theme.newLook ? Theme.fgFaint : Theme.markColor("journal"),
        tag: Theme.newLook ? Theme.tagFg : Theme.chipRecurrenceFg,
        missing: Theme.newLook ? Theme.fgFaint : Theme.linkMissing,
        focus: Theme.newLook ? Theme.accent : Theme.warning,
        today: Theme.accent,
        lit: Theme.fg,
        todayDate: DatesHelper.today,
        label: Theme.fg,
        labelBackground: Theme.bg.alpha(0.8),
        textSize: Theme.textXs,
        labelZoom: Theme.touchUi ? 1.0 : 1.15,
        fitTop: canvas.fitTop,
        fitBottom: Theme.narrow ? Theme.space12 : Theme.space10,
        touch: Theme.touchUi,
        newLook: Theme.newLook,
        uiFamily: Theme.fontUi
    })
    Accessible.role: Accessible.Graphic
    Accessible.name: qsTr("Link graph")
    onViewAction: (action, args) => QmlCall.call2(canvas.graphView, "atramentAction", action, args)
    // The search ("/" or Ctrl+F): GraphView's toolbar (the drawing's keys are its own).
    Keys.onPressed: (event) => {
        if (event.key === Qt.Key_Slash || (event.key === Qt.Key_F && (event.modifiers & Qt.ControlModifier))) {
            QmlCall.call(canvas.graphView, "focusSearch")
            event.accepted = true
        }
    }
}
