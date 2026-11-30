#pragma once
// Drag and drop on Windows (docs/ATRAMENT.md "M4, Win32"): OLE's — a window's drop target
// (RegisterDragDrop) tells the window's Callbacks::dragEntered / dragMoved / dragLeft / dropped what
// is dragged over it and dropped, and startDrag (PlatformWindow) drags the app's data out with
// DoDragDrop. Data as core's DragData: texts by MIME type (CF_UNICODETEXT is "text/plain") and
// files as UTF-8 paths (CF_HDROP).
#include "ui/platform.h"

#include <windows.h>

#include <cstdint>
#include <functional>

struct IDataObject;
struct IDropTarget;

namespace brulion::atrament::win32 {

// --- the pure parts (tested without OLE)

// OLE's DROPEFFECT bits (copy 1, move 2, link 4) and Atrament's DropAction(s), both ways.
DropActions actionsOfEffect(std::uint32_t effect);
std::uint32_t effectOf(DropAction action);
// The action a drop over an element may take: the one the element chose when the source allows it,
// else nothing (DROPEFFECT_NONE: the source shows "no").
std::uint32_t effectFor(DropAction chosen, std::uint32_t allowed);

// UTF-8 and UTF-16 (paths: OLE's are UTF-16, core's UTF-8).
std::string utf8Of(std::u16string_view text);
std::u16string utf16Of(std::string_view text);

// --- the OLE objects

// A data object holding `data` (CF_UNICODETEXT for its "text/plain", CF_HDROP for its files);
// its reference the caller's.
IDataObject *makeDataObject(const DragData &data);
// What a data object offers (its MIME types: "text/plain" for text, "text/uri-list" for files)
// and holds.
DragOffer offerOf(IDataObject *object, std::uint32_t allowedEffect);
DragData dataOf(IDataObject *object);

// A window's drop target: points in the window's client area (device px) as logical px at the
// window's scale (`scale()`), the window's callbacks (`callbacks()`, asked at each call: the
// ui::Window sets them after the platform window is made). Its reference the caller's.
struct DropTargetHost {
    HWND hwnd = nullptr;
    std::function<float()> scale;
    std::function<const PlatformWindow::Callbacks &()> callbacks;
};
IDropTarget *makeDropTarget(DropTargetHost host);

// Drags `data` out from the window (DoDragDrop: modal until the drop or Escape); the effect taken
// (DROPEFFECT_NONE: cancelled or refused).
std::uint32_t dragOut(const DragData &data, DropActions allowed);

} // namespace brulion::atrament::win32
