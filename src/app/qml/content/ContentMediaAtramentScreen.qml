pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ContentMediaAtramentScreen — a sound's or a video's screen drawn by Atrament (AppSettings.viewsAtrament,
// Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "Views of the notebook", Sounds and
// videos): ContentMediaView's poster, frames, play button, spinner and a sound's icon drawn by
// views/atrament/mediascreenview.h over the app's one player (the item's), a click playing or pausing
// it. ContentMediaView loads it by file name where Atrament is built; the bar, MediaControls and full
// screen stay its own.
AtramentView {
    id: screen

    property string path
    property string name
    property bool videoKind: false
    property real startMs: -1
    property real endMs: -1

    view: "mediascreen"
    viewLook: ({
        card: Theme.bgSunken,
        // (The new look at night: the card on Layer 2 with no frame — DESIGN.md "The No Hairline
        // Rule"; on paper its hairline stays, Layer 2 being too close to Ground there.)
        border: Theme.newLook && Theme.dark ? "transparent" : Theme.borderSubtle,
        playing: Theme.accent,
        icon: Theme.fgFaint,
        muted: Theme.fgMuted,
        radius: Theme.radiusLg,
        iconSize: 48,
        textSize: Theme.textBase,
        uiFamily: Theme.fontUi,
        path: screen.path,
        name: screen.name,
        failedText: qsTr("This file cannot be played on this device."),
        videoKind: screen.videoKind,
        startMs: screen.startMs,
        endMs: screen.endMs
    })
    Accessible.role: Accessible.Graphic
    Accessible.name: screen.name
}
