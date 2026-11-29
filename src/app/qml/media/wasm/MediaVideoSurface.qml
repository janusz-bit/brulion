pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// MediaVideoSurface in the browser (the media area's CMake picks this file there): the same interface
// as qml/media/video/'s, its picture the page's own <video> element, which the engine
// (mediaengine_wasm.cpp) lays over the canvas in this item's rectangle while it shows the loaded
// file — under the app's popups, not over them.
Item {
    id: root

    property string path
    property bool active: true
    /// It shows the loaded file's picture now.
    readonly property bool showing: root.active && root.path !== "" && MediaPlayback.path === root.path

    function sync(): void {
        if (root.showing)
            MediaPlayback.attachVideo(root.path, root)
        else
            MediaPlayback.detachVideo(root)
    }
    /// Takes the picture before the file starts (MediaPlayback.play loads it into this surface).
    function claim(): void {
        if (root.active && root.path !== "")
            MediaPlayback.attachVideo(root.path, root)
    }

    onShowingChanged: sync()
    Component.onCompleted: sync()
    Component.onDestruction: MediaPlayback.detachVideo(root)
}
