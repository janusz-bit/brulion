#pragma once
// What Windows does for the app besides its windows (docs/ATRAMENT.md "M4, Win32", M5's hook in
// ui/platform.h): pictures decoded by WIC (Platform::decodeImage — EXIF orientation applied,
// premultiplied RGBA8, fitted to a size) and the system's file dialog (Platform::pickFiles:
// IFileOpenDialog / IFileSaveDialog, filters from the request's MIME types), URLs to the shell
// (Platform::openUrl: ShellExecute).
#include "base/geometry.h"
#include "ui/platform.h"

#include <cstdint>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace brulion::atrament::win32 {

// A picture decoded by WIC (any thread: COM is initialised for it, multi-threaded, where the thread
// has none).
std::optional<DecodedImage> decodeWithWic(std::span<const std::uint8_t> bytes, int maxSide);

// The system's file dialog for `request`, owned by `owner` (modal: it runs its own message loop); the
// chosen paths (UTF-8), empty when cancelled.
std::vector<std::string> showFileDialog(void *owner, const FilePickRequest &request);

// `url` (UTF-8, percent-encoded) handed to the shell (ShellExecute's default verb): the browser, the
// mail client, Explorer for a folder; a file: URL as the path it names. False: not handed over.
bool shellOpen(const std::string &url);

// --- the pure parts

// A picture's size fitted so its longer side is at most `maxSide` (0: as it is), both sides alike,
// never enlarged, never below 1 px.
struct PixelSize {
    int width = 0;
    int height = 0;
    bool operator==(const PixelSize &) const = default;
};
PixelSize fittedSize(int width, int height, int maxSide);

// An EXIF Orientation (1–8) as WIC's WICBitmapTransformOptions (rotation clockwise, then a flip);
// anything else: none.
std::uint32_t transformOfOrientation(int orientation);

// A MIME type as a file dialog's filter pattern ("image/*" → "*.png;*.jpg;…", "application/pdf" →
// "*.pdf"); empty when not known.
std::u16string filterPatternOf(std::u16string_view mimeType);

} // namespace brulion::atrament::win32
