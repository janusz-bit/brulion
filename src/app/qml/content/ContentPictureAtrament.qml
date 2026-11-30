pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ContentPictureAtrament — a picture attachment drawn by Atrament (AppSettings.viewsAtrament,
// Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "Views of the notebook", Pictures):
// ContentPictureView's picture, its backing and the places found drawn by views/atrament/
// pictureview.h in the Image's place. Fitted it is the fitted picture's box (its references under
// it in the view's Flickable); at its own pixels the whole view, scrolling the picture itself.
// ContentPictureView loads it by file name where Atrament is built; what the drawing tells
// (viewAction: a click, the picture's state) goes to its atramentAction().
AtramentView {
    id: canvas

    /// ContentPictureView (an Item: its functions are called by name).
    property Item pictureView
    property string path
    property url url
    property size natural: Qt.size(0, 0)
    property bool scalable: false
    property bool actual: false
    property bool showBacking: false
    property list<var> matches: []

    view: "picture"
    viewLook: ({
        background: Theme.bg,
        backing: Theme.pictureBacking,
        match: Theme.accent,
        matchFill: Theme.accent.alpha(0.22),
        matchBorder: 2,
        matchRadius: 2,
        showBacking: canvas.showBacking,
        scalable: canvas.scalable,
        actual: canvas.actual,
        path: canvas.path,
        url: canvas.url,
        naturalWidth: canvas.natural.width,
        naturalHeight: canvas.natural.height,
        matches: canvas.matches
    })
    Accessible.role: Accessible.Graphic
    Accessible.name: canvas.path
    onViewAction: (action, args) => QmlCall.call2(canvas.pictureView, "atramentAction", action, args)
}
