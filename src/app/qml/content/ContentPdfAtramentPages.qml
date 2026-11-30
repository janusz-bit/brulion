pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ContentPdfAtramentPages — the PDF viewer's pages drawn by Atrament (AppSettings.viewsAtrament,
// Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "Views of the notebook", PDF): the
// pages, their pictures, the search's hits and the selection drawn by views/atrament/pdfpagesview.h
// under ContentPdfView's Flickable, whose input it never takes (its delegates stay, transparent, for
// the links, "cannot be shown" and screen readers). ContentPdfView loads it by file name where
// Atrament is built and tells it where the content is (tell()).
AtramentView {
    id: pages

    view: "pdfpages"
    enabled: false // (the Flickable over it scrolls, zooms and selects)
    viewLook: ({
        background: Theme.bgSunken,
        paper: "#ffffff",
        border: Theme.borderSubtle,
        hit: Theme.accent,
        selection: "#594285f4"
    })
    Accessible.ignored: true

    /// The Flickable's scroll and the pinch preview's scale around its origin (content coordinates).
    function tell(x: real, y: real, scale: real, originX: real, originY: real): void {
        pages.viewCommand("viewport", { x: x, y: y, scale: scale, originX: originX, originY: originY })
    }
}
