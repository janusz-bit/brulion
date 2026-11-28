pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// CodeFileAtramentLines — CodeFileView's lines drawn by Atrament (AppSettings.viewsAtrament,
// Settings → Editor, or `--atrament-views`; a mouse UI; docs/ATRAMENT.md "The views in Atrament
// (M3)", step 7): the CodeFileDocument's lines as views/atrament/codelinesview.h draws them, in
// CodeFileView's ListView's place. CodeFileView's selection and marked line come with the look;
// what the lines ask (viewAction) goes to CodeFileView's atramentAction(), which does what its
// delegates' handlers and keys do.
AtramentView {
    id: lines

    /// CodeFileView (an Item: its function is called by name).
    property Item fileView
    property int selFrom: 0
    property int selTo: 0
    property int marked: 0
    property real charWidth: 7
    property real codeLineHeight: 18

    view: "codefile"
    focus: true
    backgroundColor: Theme.bg
    viewLook: ({
        background: Theme.bg,
        text: Theme.fg,
        faint: Theme.fgFaint,
        gutter: Theme.bgSunken,
        selection: Theme.selection,
        mark: Theme.mark,
        textSize: Theme.textSm,
        lineHeight: lines.codeLineHeight,
        charWidth: lines.charWidth,
        padding: Theme.space2,
        uiFamily: Theme.fontUi,
        monoFamily: Theme.fontMono,
        selFrom: lines.selFrom,
        selTo: lines.selTo,
        marked: lines.marked
    })
    Accessible.role: Accessible.List
    onViewAction: (action, args) => QmlCall.call2(lines.fileView, "atramentAction", action, args)
}
