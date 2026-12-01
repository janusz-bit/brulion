pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// TagsAtramentList — the tag list drawn by Atrament (AppSettings.viewsAtrament, Settings → Editor,
// or `--atrament-views`; docs/ATRAMENT.md "Views of the notebook", Tags): the rows of TagsView's
// TagListModel as an Atrament list (views/atrament/tagsview.h). TagsView loads it by file name where
// Atrament is built and shows it in its ListView's place; what a row asks (viewAction) goes to the
// list's atramentAction(), what its delegates do.
AtramentView {
    id: list

    /// TagsView's list of every tag (an Item: its function is called by name).
    property Item tagsView
    /// The rows' inset on each side (TagsView.sideMargin).
    property real sideMargin: Theme.space6
    /// Sorted A–Z, not filtered: nested tags by their last part, indented.
    property bool nested: false

    view: "tags"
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
        badge: Theme.chipNeutralBg,
        badgeText: Theme.chipNeutralFg,
        textSize: Theme.textBase,
        smallSize: Theme.textXs,
        // (The new look: one line a tag, DESIGN.md "Rows".)
        rowHeight: Theme.newLook ? Theme.listItemHeight : Theme.listItemHeightTwoLine,
        sideMargin: list.sideMargin,
        indent: Theme.touchUi ? 22 : 20,
        bottomMargin: Theme.narrow ? Theme.space16 + Theme.space8 : Theme.space6,
        radius: Theme.radius,
        iconSize: Theme.touchUi ? 18 : 16,
        gap: Theme.touchUi ? 14 : 10,
        buttonSize: Theme.touchUi ? 36 : 28,
        nested: list.nested,
        uiFamily: Theme.fontUi,
        // (The new look, Theme.newLook — DESIGN.md "Rows (menu-sheet style)", docs/REDESIGN.md
        // "Screens → Tags": its fields from `newLook` on; off, the view reads none of them.)
        newLook: Theme.newLook,
        guide: Theme.guide,
        metaSize: Theme.textXs,
        metaFamily: Theme.fontMono
    })
    Accessible.role: Accessible.List
    Accessible.name: qsTr("Tags")
    onViewAction: (action, args) => QmlCall.call2(list.tagsView, "atramentAction", action, args)
}
