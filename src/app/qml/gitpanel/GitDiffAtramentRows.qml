pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// GitDiffAtramentRows — GitDiffView's rows drawn by Atrament (AppSettings.viewsAtrament, Settings →
// Editor, or `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)", step 10;
// views/atrament/diffview.h) in its ListView's place: CodeGit.diffRows' rows and GitDiffView's state
// (split, wrap, the selected rows, the current match, the query, the hunks' actions) through the
// look. What a row asks (viewAction: select {row, extend}, hunk {action, first, last}, expand,
// escape, find) goes to GitDiffView's atramentDiffAction(), which does what its delegates did.
AtramentView {
    id: rows

    /// GitDiffView (an Item: its function is called by name).
    property Item diffView
    property list<var> diffRows: []
    property bool split: false
    property bool wrap: true
    property int selFirst: -1
    property int selLast: -1
    property int currentMatch: -1
    property string query
    property bool canStage: false
    property bool canUnstage: false
    property bool canDiscard: false
    property bool canRevert: false
    /// The mono font's "0" (GitDiffView's charWidth: the numbers' gutters) and a line's height (the
    /// mono font's height × 1.15, as GitDiffView's LineText).
    property real charWidth: 8
    property real diffLineHeight: 17

    view: "diff"
    focus: true
    activeFocusOnTab: true
    backgroundColor: Theme.bgElevated
    viewLook: ({
        background: Theme.bgElevated,
        text: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        sunken: Theme.bgSunken,
        hover: Theme.bgHover,
        border: Theme.border,
        borderSubtle: Theme.borderSubtle,
        delBg: Theme.diffDelBg,
        addBg: Theme.diffAddBg,
        delStrong: Theme.diffDelStrong,
        addStrong: Theme.diffAddStrong,
        delFg: Theme.diffDelFg,
        addFg: Theme.diffAddFg,
        mark: Theme.mark,
        // (GitDiffView's selection: Theme.selection at 0.35 over the row.)
        selection: Qt.rgba(Theme.selection.r, Theme.selection.g, Theme.selection.b, Theme.selection.a * 0.35),
        focusRing: Theme.focusRing,
        textSize: Theme.textSm,
        numberSize: Theme.textXs + 1,
        smallSize: Theme.textXs,
        lineHeight: rows.diffLineHeight,
        charWidth: rows.charWidth,
        iconSize: Theme.iconSizeSm,
        radius: Theme.radius,
        touch: Theme.touchUi,
        uiFamily: Theme.fontUi,
        monoFamily: Theme.fontMono,
        split: rows.split,
        wrap: rows.wrap,
        selFirst: rows.selFirst,
        selLast: rows.selLast,
        currentMatch: rows.currentMatch,
        query: rows.query,
        canStage: rows.canStage,
        canUnstage: rows.canUnstage,
        canDiscard: rows.canDiscard,
        canRevert: rows.canRevert,
        rows: rows.diffRows
    })
    Accessible.role: Accessible.List
    onViewAction: (action, args) => QmlCall.call2(rows.diffView, "atramentDiffAction", action, args)
}
