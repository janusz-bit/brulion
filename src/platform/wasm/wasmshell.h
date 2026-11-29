#pragma once

// WebAssembly only (compiled when EMSCRIPTEN is set, see src/platform/CMakeLists.txt).

#include <QString>

#include <functional>

namespace brulion::platform {

/// Startup stages shown by the loading screen of the HTML shell (wasm/index.html), which
/// owns the (Polish/English) texts — the shell runs before Qt and its translations load.
enum class ShellStage {
    LoadingNotes, ///< reading the vault from IndexedDB
    StartingUi,   ///< creating the QML UI
};

/// Updates the loading screen text. No-op without the Brulion shell (e.g. Qt's default page).
void setShellStage(ShellStage stage);

/// Hides the loading screen once the UI has rendered its first frames. The shell also hides it
/// by itself after a timeout, so a missing call never locks the user out.
void hideShellLoadingScreen();

/// Tells the shell that the open vault is fully indexed (`brulionShell.indexed()`; the shell
/// keeps the time in `brulionShell.indexedAt` for scripts/wasm-smoke.mjs and the benchmarks).
void reportIndexReady();

/// How the index was loaded (`brulionShell.indexStats(notes, fromCache)`: indexedNotes,
/// indexedFromCache) — before reportIndexReady().
void reportIndexStats(int notes, int fromCache);

/// The index cache was saved (`brulionShell.indexCacheSaved()`: indexCacheSavedAt).
void reportIndexCacheSaved();

/// One reading of the browser's viewports, in CSS pixels (= Qt's logical pixels, wasm/index.html).
/// Numbers the browser did not give are NaN. KeyboardInsets computes the keyboard from it
/// (src/app/ui/keyboardinsets.h, ViewportKeyboard).
struct BrowserViewport {
    double innerWidth = 0;      ///< window.innerWidth
    double innerHeight = 0;     ///< window.innerHeight
    double height = 0;          ///< window.visualViewport.height
    double offsetTop = 0;       ///< window.visualViewport.offsetTop
    double scale = 1;           ///< window.visualViewport.scale
    double containerHeight = 0; ///< Qt's container element (#screen): its layout height
    bool touch = false;         ///< a coarse pointer (phone, tablet)
    bool editing = false;       ///< Qt's hidden keyboard <input> has the focus
    bool settled = true;        ///< unchanged for 6 animation frames (or the last of 60 frames)
    QString mode;               ///< brulionShell.keyboardMode: "content", "visual" or "" (another page)
};

/// Calls `callback` (in Qt's event loop) with a reading of the browser's viewports at once and
/// whenever one changes: on visualViewport resize and scroll, window resize, focus changes, a
/// resize of Qt's container, and every animation frame after any of them until the values stay
/// put (the last call: `settled`). The page asks the browser to shrink itself for the on-screen
/// keyboard (interactive-widget=resizes-content, wasm/index.html); browsers that ignore it (iOS
/// Safari, older ones) shrink only the visual viewport, and a page iOS scrolled is put back at the
/// top. Without visualViewport (old browsers) nothing is reported. docs/WEB.md "On-screen keyboard
/// (phone)".
void watchVisualViewport(std::function<void(const BrowserViewport &viewport)> callback);

/// Makes Qt's application state follow the page, which Qt for WebAssembly never does itself (the
/// app stays active in a tab behind another): a hidden page (another tab in front, a minimised
/// window) is Qt::ApplicationHidden, a shown page without the keyboard focus (another window in
/// front) Qt::ApplicationInactive, else Qt::ApplicationActive — so what the app does when it is
/// left (a chat's answer as a notification, the open page and the index cache written, the app
/// lock's timer) happens in the browser too. Call once, after the QGuiApplication exists.
void followPageActivity();

/// Remembers the UI language (its code: "en", "pl") in the page's localStorage
/// ("brulion.language"), so the loading screen of the next start speaks it before Qt runs
/// (wasm/index.html: English until another language it has texts for was chosen). Storage that
/// refuses is ignored.
void rememberShellLanguage(const QString &language);

/// The scheme of the page the app runs on: "https", "http", or "" (another one, unknown). A
/// page opened over https cannot fetch anything over http (mixed content).
QString pageScheme();

/// Ask the browser to open web+brulion: links with this page (navigator.registerProtocolHandler
/// with "?uri=%s": wasm/index.html hands the address to the app as --uri, docs/WEB.md
/// "brulion:// links"); the browser asks the user. False when it has no such API or refused.
bool registerProtocolHandler();

} // namespace brulion::platform
