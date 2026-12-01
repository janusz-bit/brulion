pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SearchAtramentList — SearchView's results drawn by Atrament (AppSettings.viewsAtrament, Settings →
// Editor, or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)", Search): the rows of
// SearchView's SearchResultModel as an Atrament list (views/atrament/searchview.h). SearchView loads
// it by file name where Atrament is built and shows it in its ListView's place; a result clicked
// (viewAction "open") goes to SearchView's atramentAction(), the field keeping the keyboard (its ↑ /
// ↓ move the current result: viewRevealRow).
AtramentView {
    id: list

    /// SearchView (an Item: its function is called by name).
    property Item searchView
    /// The rows' inset on each side (SearchView.sideMargin).
    property real sideMargin: Theme.space6
    /// Nothing typed yet: the recent searches instead of the results (SearchView.recent).
    property list<string> recent: []
    property bool idle: false

    view: "search"
    // (The new look, Theme.newLook — DESIGN.md "Nocny 2", docs/REDESIGN.md "Screens → Search and the
    // palette": its fields from `newLook` on; off, the view reads none of them and the rows stay as
    // they were.)
    viewLook: ({
        background: Theme.bg,
        text: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        // (A match bold in ink in the new look: coral is for "here", today and the main action only —
        // DESIGN.md "One Warm Light".)
        match: Theme.newLook ? Theme.fg : Theme.accentText,
        hover: Theme.bgHover,
        selected: Theme.bgSelected,
        pressed: Theme.bgPressed,
        textSize: Theme.textBase,
        smallSize: Theme.textXs,
        lineHeight: Theme.lineHeightPx(Theme.textBase, 1.45),
        sideMargin: list.sideMargin,
        radius: Theme.radius,
        uiFamily: Theme.fontUi,
        recent: list.recent,
        idle: list.idle,
        newLook: Theme.newLook,
        link: Theme.link,
        metaSize: Theme.textXs,
        rowRadius: Theme.radiusSm,
        narrowWidth: Theme.compactBreakpoint,
        textFamily: Theme.fontEditor,
        metaFamily: Theme.fontMono,
        // The notebook's own folders in the interface's language, as All pages and the sidebar name
        // them (views/atrament/pagesview.h systemFolderNames()).
        systemFolders: Theme.newLook,
        journalsFolder: AppController.routeText(Workspace.config, "journalsFolder")
    })
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Search results")
    onViewAction: (action, args) => QmlCall.call2(list.searchView, "atramentAction", action, args)
}
