pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// CanvasAtramentBoard — a canvas's groups and edges drawn by Atrament (AppSettings.viewsAtrament,
// Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "Views of the notebook", Canvas): the
// groups' frames and the edges drawn by views/atrament/canvasboardview.h on the board's camera, under
// CanvasView's world (the cards, the groups' labels and pictures, the edges' labels), whose input it
// never takes (the board's). CanvasView loads it by file name where Atrament is built.
AtramentView {
    id: layer

    /// The canvas's CanvasCards (a group's background picture's URL).
    property QtObject cards
    view: "canvasboard"
    enabled: false // (the board takes every gesture)
    viewLook: ({
        accent: Theme.accent,
        line: Theme.fgFaint,
        strongBorder: Theme.borderStrong,
        sunken: Theme.bgSunken,
        radius: Theme.radiusLg,
        dark: Theme.dark,
        newLook: Theme.newLook,
        cards: layer.cards
    })
    Accessible.ignored: true
}
