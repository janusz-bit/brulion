pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// AllPagesAtramentList — All pages drawn by Atrament (AppSettings.viewsAtrament, Settings → Editor,
// or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)", All pages): the rows of
// AllPagesView's PageListModel, with the folder's subfolders above them, as an Atrament list
// (views/atrament/pagesview.h). AllPagesView loads it by file name where Atrament is built and shows
// it in its ListView's place; what a row asks (viewAction) goes to AllPagesView's atramentAction(),
// what its delegates do.
AtramentView {
    id: list

    /// AllPagesView (an Item: its function is called by name).
    property Item pagesView
    /// The rows' inset on each side (AllPagesView.rowMargin).
    property real sideMargin: Theme.space6
    /// The layout (AllPagesView.wide): a row of columns, else two lines.
    property bool wide: true
    /// The folder's subfolders (AllPagesView.subfolders: {path, name, pages}).
    property list<var> folders: []

    /// The journals folder has its default name (the new look names it in the interface's language).
    readonly property bool journalsUnderDefaultName: {
        const folder = "" + AppController.routeText(Workspace.config, "journalsFolder")
        return folder === "" || folder === "journals"
    }
    view: "pages"
    viewLook: ({
        background: Theme.bg,
        text: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        match: Theme.accentText,
        tag: Theme.tagFg,
        hover: Theme.bgHover,
        selected: Theme.bgSelected,
        pressed: Theme.bgPressed,
        divider: Theme.borderSubtle,
        textSize: Theme.textBase,
        largeSize: Theme.textMd,
        smallSize: Theme.textXs,
        rowHeight: Theme.listItemHeight,
        rowHeightTwoLine: Theme.listItemHeightTwoLine,
        sideMargin: list.sideMargin,
        bottomMargin: Theme.narrow ? Theme.space16 + Theme.space8 : Theme.space6,
        radius: Theme.radius,
        wide: list.wide,
        folders: list.folders,
        journalsFolder: AppController.routeText(Workspace.config, "journalsFolder"),
        // The new look: the notebook's own folders under their default names ("journals",
        // "templates", as Logseq names them) in the interface's language, as the sidebar shows them.
        folderNames: !Theme.newLook ? ({})
                     : list.journalsUnderDefaultName ? { journals: qsTr("Journal"), templates: qsTr("Templates") }
                     : { templates: qsTr("Templates") },
        uiFamily: Theme.fontUi
    })
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Pages")
    onViewAction: (action, args) => QmlCall.call2(list.pagesView, "atramentAction", action, args)
}
