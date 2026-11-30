#pragma once
// The app's entry without Qt Quick (docs/ATRAMENT.md "The app's entry", M4's gate): Brulion in an
// Atrament window, its C++ (Workspace, the models) reached directly, never through QML. Free of
// platform code: each platform's main (Linux: entry/linux, Android: its GameActivity's library)
// makes the platform and its window, keeps the AppEntry and runs the loop.
//
//   AppEntry entry = makeApp(platform, start);          // the notebook opened, the root made
//   if (!entry.error.empty()) …
//   auto host = platform->openWindow({u"Brulion", {1100, 800}});
//   OpenedApp opened = openApp(entry, *host);           // the root in the window
//   … the loop …; opened.saveState() before the process may end (Android)
//
// The root today: the journal (JournalView, PageView over the editor's model) over the notebook's
// days; the shell's root once the lead's shell is Atrament's.
#include <functional>
#include <memory>
#include <string>

namespace brulion::atrament {
class App;
class FontCollection;
class Platform;
class PlatformWindow;
class Window;
} // namespace brulion::atrament

namespace brulion::app {

// What a platform gives the app at its start.
struct AppStart {
    std::string notebook;  // the notebook (UTF-8: a folder, made when missing; Android: a SAF tree's URI)
    std::string dataDir;   // the app's data (the notebook's device state under it)
    std::string configDir; // the app's settings
    std::string locale;    // BCP 47 ("pl-PL"); empty: the system's
    // Adds the app's fonts (the installed assets/fonts, an APK's assets) to the collection; the
    // fallback families are the app's (makeApp sets them).
    std::function<void(atrament::FontCollection &)> loadFonts;
    // A touch-first device (a phone): its words tap, not click (the platform knows: Android).
    bool touch = false;
    // What OpenedApp::saveState gave before the process ended (Android brings it back), else empty.
    std::string savedState;
};

// The app made over a platform: the framework's App beside the app's own state (the App is the
// framework's environment, the app's state is not in it). Kept by the platform's main.
struct AppEntry {
    AppEntry();
    AppEntry(AppEntry &&) noexcept;
    AppEntry &operator=(AppEntry &&) noexcept;
    ~AppEntry();

    AppStart start;
    std::unique_ptr<atrament::App> app;
    std::string error; // why the notebook did not open (then nothing else is made)
    struct State;
    std::unique_ptr<State> state; // the Workspace, the models, the root view

private:
    void release(); // (in the order their references need)
};
AppEntry makeApp(std::shared_ptr<atrament::Platform> platform, AppStart start);

// The root view in a window of the platform, and the app's state to keep across a process's end:
// saveState gives the journal's place as JSON ({"view": "journal", "date": the day at the view's top,
// "offset": px into it}; the date empty at the stream's start); AppStart::savedState brings it back
// once that day is listed — unless the user moved first. A state it cannot use opens at today.
struct OpenedApp {
    atrament::Window *window = nullptr;
    std::function<std::string()> saveState;
};
OpenedApp openApp(AppEntry &entry, atrament::PlatformWindow &window);

} // namespace brulion::app
