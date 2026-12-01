pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// DrawingAtramentPaper — the drawing editor's paper and committed elements drawn by Atrament
// (AppSettings.viewsAtrament, Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "Views of the
// notebook", Drawings): views/atrament/drawingpaperview.h under DrawingView's DrawingCanvas, which
// then draws only what is being made (`layerElsewhere`) and keeps every input. DrawingView loads it
// by file name where Atrament is built.
AtramentView {
    id: paper

    view: "drawingpaper"
    enabled: false // (the canvas over it takes the pen, the fingers and the mouse)
    // (The new look, Theme.newLook — DESIGN.md "Nocny 2": the default white paper on the page's
    // ground, true black at night, its rules following; the drawing's own colours as they are.)
    viewLook: ({
        newLook: Theme.newLook,
        dark: Theme.dark,
        ground: Theme.bg
    })
    Accessible.ignored: true
}
