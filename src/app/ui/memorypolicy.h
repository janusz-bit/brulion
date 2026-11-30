// MemoryPolicy — what the app holds on to for speed, and when it lets go of it
// (docs/PERFORMANCE.md "Memory: only what is in use"; QML singleton `MemoryPolicy`, qmlforeign.h).
//
// By default speed wins (2026-11-29, the user's choice): "Save memory" (Settings, `savesMemory`)
// is off, every view is kept and built ahead and nothing is let go when the app is away — the
// rules below apply only with it on, and lowOnMemory() (the system's word) lets go in either mode.
//
// Speed is bought with memory in three places: views kept hidden once shown (ShellRouteView),
// views and popups built ahead in the background, and what backs a window nobody looks at — its
// scene graph and graphics context, the spell checker's dictionaries, decoded icons and pictures,
// QML types of views long left. The policy bounds each of them by use:
//
//   * a pane keeps `keptViews` hidden views (the most recently shown: three, so a rotation
//     through the four views of a phone's bottom navigation never rebuilds one), each for
//     `hiddenViewMs`;
//   * `buildAhead`: views and popups are built ahead only while the app is in use;
//   * `inUse`: false once the app was away — another program in front for `unfocusedMs`, or no
//     window shown at all for `hiddenMs` (the tray, a minimised window, a phone's home screen).
//     letGo(hidden) is emitted then: everything hidden goes (ShellRouteView's kept views,
//     AppShell's closed popups, SpellCheck's dictionaries), and a moment later the policy itself
//     has the QML engine collect its garbage and drop the types nothing uses, every window drop
//     its cached graphics — a window that is not shown its whole scene graph and graphics
//     context (`releasesGraphics`), rebuilt when it is shown again — and MemoryKeeper hand the
//     freed pages back. Active again, the app is in use at once (and builds ahead again).
//
// The program itself is memory too: every page of its code and of its libraries' that was
// touched once stays mapped — after a start 160–190 MB, most of it read by the start alone
// (relocation and symbol tables of sixty libraries, initialisers, the code only a start runs),
// and every view opened once adds its own. Whenever the user did nothing for `idleMs` (the
// start counts as the first thing done) and whenever the app is away, those pages are let go of
// (MemoryKeeper::releaseAll(), platform/processmemory.h: releaseProgramPages()): what the app
// uses next is mapped again as it is touched — opening a 5000-block page right after takes as
// long as before (137 ms either way, measured).
//
// An app whose window is shown but was never in front (a test under an X server without a
// window manager) stays in use; one that never showed a window (a start into the tray) is away
// `startMs` after its start.
//
//   BRULION_MEMORY_POLICY=0   the old behaviour for A/B measurements: every view kept, everything
//                             built ahead, nothing let go
//   BRULION_AWAY_MS=<ms>      both delays (tests, measurements)
//   BRULION_HIDDEN_VIEW_MS=<ms>   `hiddenViewMs` (measurements: the state after a while in one view)
//   BRULION_IDLE_MS=<ms>      `idleMs` (0: the program's pages stay until the app is away)
//   BRULION_RELEASE_GRAPHICS=1 / 0   a hidden window's scene graph and graphics context released
//                             or not, whatever the platform's default (`releasesGraphics`)
//
//   ui::MemoryPolicy *policy = ui::MemoryPolicy::instance();
//   policy->setHost(std::make_unique<ui::QuickMemoryHost>(&engine)); // (quickmemoryhost.h)
//   connect(policy, &ui::MemoryPolicy::letGo, spell, &SpellCheck::unload);
#pragma once

#include <QElapsedTimer>
#include <QObject>
#include <QPointer>
#include <QTimer>

#include "memoryhost.h"

#include <functional>
#include <memory>

namespace brulion::ui {

class MemoryPolicy : public QObject {
    Q_OBJECT
    /// Views and popups may be built ahead in the background now (the app is in use).
    Q_PROPERTY(bool buildAhead READ buildAhead NOTIFY inUseChanged FINAL)
    /// Hidden views a pane holds on to, the most recently shown (-1: all of them).
    Q_PROPERTY(int keptViews READ keptViews WRITE setKeptViews NOTIFY limitsChanged FINAL)
    /// A hidden view goes when no view of its pane was switched for this long (0: never).
    Q_PROPERTY(int hiddenViewMs READ hiddenViewMs WRITE setHiddenViewMs NOTIFY limitsChanged FINAL)
    /// The app is in front, or was a moment ago.
    Q_PROPERTY(bool inUse READ inUse NOTIFY inUseChanged FINAL)
    /// BRULION_MEMORY_POLICY=0: everything is kept and built ahead as before the policy.
    Q_PROPERTY(bool switchedOff READ switchedOff CONSTANT FINAL)
    /// "Save memory" (Settings): the limits and the letting go below. Off, the default: every view
    /// kept and built ahead, nothing let go when the app is away — only when the system says that
    /// memory is low (lowOnMemory()).
    Q_PROPERTY(bool savesMemory READ savesMemory WRITE setSavesMemory NOTIFY limitsChanged FINAL)
    /// Every view kept and built ahead: "Save memory" off, or the policy switched off.
    Q_PROPERTY(bool keepsEverything READ keepsEverything NOTIFY limitsChanged FINAL)

public:
    /// The application's policy (made on first use, a child of the application object; null
    /// without one). It follows the application's state and its windows by itself.
    static MemoryPolicy *instance();

    explicit MemoryPolicy(QObject *parent = nullptr);
    ~MemoryPolicy() override;

    static bool switchedOff();

    bool buildAhead() const { return m_inUse || keepsEverything(); }
    bool inUse() const { return m_inUse; }
    bool savesMemory() const { return m_savesMemory; }
    void setSavesMemory(bool on);
    bool keepsEverything() const { return !m_savesMemory || switchedOff(); }
    int keptViews() const { return keepsEverything() ? -1 : m_keptViews; }
    void setKeptViews(int count);
    int hiddenViewMs() const { return keepsEverything() ? 0 : m_hiddenViewMs; }
    void setHiddenViewMs(int ms);

    /// Another program in front this long: the app is away (default 60 s).
    int unfocusedMs() const { return m_unfocusedMs; }
    void setUnfocusedMs(int ms) { m_unfocusedMs = ms; }
    /// No window shown this long: the app is away (default 8 s; 2 s on phones).
    int hiddenMs() const { return m_hiddenMs; }
    void setHiddenMs(int ms) { m_hiddenMs = ms; }
    /// … and at least this long while no window was shown yet (a start into the tray; default 20 s).
    int startMs() const { return m_startMs; }
    void setStartMs(int ms) { m_startMs = ms; }
    /// Nothing done by the user for this long (a key, a click, a touch, the wheel; the first
    /// window shown counts as the first thing done): the program's own pages go (default 12 s;
    /// 0: only when the app is away).
    int idleMs() const { return m_idleMs; }
    void setIdleMs(int ms);

    /// What the policy knows of the app's windows and how their caches go (memoryhost.h; main()
    /// sets the Qt Quick app's, QuickMemoryHost). The policy sets the host's callbacks and asks it
    /// at once. Without a host nothing is evaluated: the app stays in use, never away, nothing
    /// cached to release — not "in front": that would count as having been active once
    /// (m_everActive) before main() sets the host, and a window shown but never in front (no window
    /// manager) would then go away.
    void setHost(std::unique_ptr<MemoryHost> host);
    MemoryHost *host() const { return m_host.get(); }

    /// The question checkSystemMemory() asks (tests; default platform::systemMemoryLow()).
    void setSystemMemoryLow(std::function<bool()> check) { m_systemMemoryLow = std::move(check); }

    /// How many times the app let go (tests).
    int runs() const { return m_runs; }

    /// Tests and measurements drive the state themselves: the application's own state and its
    /// windows are not followed any more.
    void setFollowsApplication(bool follows);
    /// The state as the application reports it: in front; some window shown.
    void setState(bool active, bool shown);

public Q_SLOTS:
    /// The user did something (the host tells keys, clicks, touches and the wheel).
    void used();
    /// Everything hidden goes now, as when the app has been away long enough (`hidden`: as with no
    /// window shown). The app stays in use.
    void letGoNow(bool hidden = false);
    /// Tests and measurements: the app away at once (`hidden`: as with no window shown) — not in
    /// use, everything hidden let go —, or (`away` false) in use again. The application's own
    /// state is not followed any more (setFollowsApplication(true) to follow it again).
    void setAway(bool away, bool hidden = false);
    /// The system says memory is low (Android's onTrimMemory: running low, critical, or the app
    /// about to be killed in the background): everything hidden goes now, in either mode.
    void lowOnMemory();
    /// Asks the system whether memory is low (every 30 s while the app follows the application's
    /// state; platform::systemMemoryLow()) and calls lowOnMemory() when it has just become so.
    void checkSystemMemory();

Q_SIGNALS:
    void inUseChanged();
    void limitsChanged();
    /// Let go of everything that is not shown; `hidden`: no window of the app is shown at all.
    void letGo(bool hidden);
    /// The engine, the windows and the allocator were asked to give back what letGo() freed.
    void released(bool hidden);
    /// In use, but nothing was done for `idleMs`: the program's own pages are let go of.
    void idle();

private:
    bool m_savesMemory = false;
    std::function<bool()> m_systemMemoryLow;
    bool m_wasLow = false;
    QTimer m_lowCheck;
    void follow();
    void evaluate();
    void startAway(int ms);
    void away();
    void release();
    void shownOnce();
    void startIdle(int ms);
    void idleCheck();

    std::unique_ptr<MemoryHost> m_host;
    MemoryHost::Presence m_presence = MemoryHost::Presence::InFront; ///< the host's, last evaluated
    QTimer m_awayTimer;    ///< the app becomes "away" when it fires
    QTimer m_releaseTimer; ///< after letGo(): the deletions it started have run
    QTimer m_idleTimer;    ///< running while the user did something less than `idleMs` ago
    QElapsedTimer m_lastUse;
    int m_keptViews = 3;
    int m_hiddenViewMs = 5 * 60 * 1000;
    int m_unfocusedMs = 60 * 1000;
    int m_hiddenMs = 8 * 1000;
    int m_startMs = 20 * 1000;
    int m_idleMs = 12 * 1000;
    int m_runs = 0;
    bool m_follows = true;
    bool m_active = false;
    bool m_shown = true;
    bool m_everActive = false; ///< the app was in front at least once
    bool m_everShown = false;  ///< a window of the app was shown at least once
    bool m_inUse = true;
    bool m_awayHidden = false;    ///< what the pending or last "away" is: no window shown
    bool m_releaseHidden = false; ///< the pending release() is for a hidden app
    bool m_letGoHidden = false;   ///< away, and let go as hidden already
};

} // namespace brulion::ui
