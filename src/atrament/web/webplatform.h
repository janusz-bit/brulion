#pragma once
// Atrament's own browser platform (docs/ATRAMENT.md "M4, the browser"): one window, the page's
// canvas (#atrament), drawn by the CPU renderer and shown with putImageData; frames at the
// browser's requestAnimationFrame, tasks and timers as setTimeout; the pointer, the keys and the
// wheel from the page's events, text through a hidden textarea (the input method's composition,
// Android's keyboards, the clipboard's copy and paste events) — no Qt. Emscripten only: the page's
// part is atramentweb.js; the pure parts are webinput.h.
//
//   auto platform = std::make_shared<WebPlatform>();
//   App app(platform, fonts);
//   auto host = platform->openWindow({u"Galeria"});
//   app.openWindow(*host, root);   // then return from main(): the page keeps running
#include "ui/platform.h"

#include <chrono>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <string>

namespace brulion::atrament {
class Window;
}

namespace brulion::atrament::web {

class WebPlatform final : public Platform {
public:
    WebPlatform() = default;
    ~WebPlatform() override;
    WebPlatform(const WebPlatform &) = delete;
    WebPlatform &operator=(const WebPlatform &) = delete;

    // The page's canvas as a window (its size: the canvas's CSS size); null for a second one.
    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    // The app's copies go to the page (navigator.clipboard where allowed, the next `copy` event);
    // a `paste` event's text comes back here before its ctrl-v.
    void writeClipboard(std::u16string_view text) override;
    // The page's <input type=file>: the chosen files written into the module's file system under
    // /picked/<n>/ (a page's files have no paths), those paths to `done`; empty when cancelled. No
    // SaveFile (the browser saves by downloading): false.
    bool pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done) override;
    // A new tab for an http(s): or mailto: URL (window.open without an opener: the page there never
    // reaches this one); false for anything else (a page has no file: of its own to show).
    bool openUrl(const std::string &url) override;
    // The browser's decoders (createImageBitmap, else an <img>'s decode()): always asynchronous;
    // the synchronous decodeImage has none (nullopt).
    // What every browser's createImageBitmap reads.
    bool decodesImageFormat(std::string_view format) const override
    {
        for (std::string_view f : {"png", "jpeg", "jpg", "gif", "webp", "bmp", "ico", "avif"})
            if (format == f)
                return true;
        return false;
    }
    void decodeImageAsync(std::span<const std::uint8_t> bytes, int maxSide,
                          std::function<void(std::optional<DecodedImage>)> done) override;
    // (For the page: a decode's answer, straight RGBA from ImageData; no pixels: not decoded.)
    void decoded(int id, int width, int height, const std::uint8_t *rgba);
    // (For the page: a pick's answer, its paths separated by newlines.)
    void picked(int id, std::string_view paths);
    std::optional<std::u16string> readClipboard() override { return m_clipboard; }
    void setClipboardFromPage(std::u16string_view text) { m_clipboard = std::u16string(text); }

    // The page's hidden DOM mirrors `window`'s accessibility tree (webaccessibility.h) once a
    // screen reader asks for it: the page's "enable accessibility" button (#atrament-a11y-enable,
    // made if the page has none) turns the tree on. `window` is the one opened on this platform's
    // window, alive as long as it.
    void bridgeAccessibility(Window &window);

    // (For the timers' callbacks.)
    void runTimer(TimerId id);

private:
    struct Timer {
        long handle = 0;
        std::function<void()> task;
    };
    std::map<TimerId, Timer> m_timers;
    std::map<int, std::function<void(std::vector<std::string>)>> m_picks;
    std::map<int, std::function<void(std::optional<DecodedImage>)>> m_decodes;
    int m_nextDecode = 1;
    int m_nextPick = 1;
    TimerId m_nextTimer = 1;
    std::optional<std::u16string> m_clipboard;
};

} // namespace brulion::atrament::web
