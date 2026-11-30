#include "memorypolicy.h"

#include "memorykeeper.h"
#include "processmemory.h"

#include <QCoreApplication>
#include <QLoggingCategory>

#include <algorithm>
#include <utility>

namespace brulion::ui {

namespace {

Q_LOGGING_CATEGORY(lcMemory, "brulion.memory", QtInfoMsg)

/// The deletions letGo() started (views and popups: deleteLater) run before the engine and the
/// windows are asked for what they held.
constexpr int kReleaseDelayMs = 250;

} // namespace

MemoryPolicy *MemoryPolicy::instance()
{
    static QPointer<MemoryPolicy> policy;
    if (!policy && QCoreApplication::instance()) {
        policy = new MemoryPolicy(QCoreApplication::instance());
        policy->follow();
    }
    return policy;
}

MemoryPolicy::MemoryPolicy(QObject *parent) : QObject(parent)
{
    m_awayTimer.setSingleShot(true);
    connect(&m_awayTimer, &QTimer::timeout, this, &MemoryPolicy::away);
    m_releaseTimer.setSingleShot(true);
    m_releaseTimer.setTimerType(Qt::CoarseTimer);
    connect(&m_releaseTimer, &QTimer::timeout, this, &MemoryPolicy::release);
    m_idleTimer.setSingleShot(true);
    connect(&m_idleTimer, &QTimer::timeout, this, &MemoryPolicy::idleCheck);
    bool viewOk = false;
    if (const int viewMs = qEnvironmentVariableIntValue("BRULION_HIDDEN_VIEW_MS", &viewOk); viewOk && viewMs >= 0)
        m_hiddenViewMs = viewMs;
    bool idleOk = false;
    if (const int idleMs = qEnvironmentVariableIntValue("BRULION_IDLE_MS", &idleOk); idleOk && idleMs >= 0)
        m_idleMs = idleMs;
    bool ok = false;
    const int ms = qEnvironmentVariableIntValue("BRULION_AWAY_MS", &ok);
    if (ok && ms >= 0) {
        m_unfocusedMs = ms;
        m_hiddenMs = ms;
        m_startMs = ms;
    }
}

MemoryPolicy::~MemoryPolicy() = default;

bool MemoryPolicy::switchedOff()
{
    static const bool off = qEnvironmentVariable("BRULION_MEMORY_POLICY") == QLatin1String("0");
    return off;
}

void MemoryPolicy::setSavesMemory(bool on)
{
    if (m_savesMemory == on)
        return;
    const bool built = buildAhead();
    m_savesMemory = on;
    m_idleTimer.stop();
    if (on && m_everShown)
        used(); // (the program's pages go again once nothing is done)
    Q_EMIT limitsChanged();
    if (built != buildAhead())
        Q_EMIT inUseChanged(); // (buildAhead's signal)
}

void MemoryPolicy::lowOnMemory()
{
    qCInfo(lcMemory) << "The system is low on memory: what is hidden goes";
    letGoNow(!m_shown);
}

void MemoryPolicy::checkSystemMemory()
{
    const bool low = m_systemMemoryLow ? m_systemMemoryLow() : platform::systemMemoryLow();
    if (low && !m_wasLow)
        lowOnMemory();
    m_wasLow = low;
}

void MemoryPolicy::setKeptViews(int count)
{
    if (m_keptViews == count)
        return;
    m_keptViews = count;
    Q_EMIT limitsChanged();
}

void MemoryPolicy::setHiddenViewMs(int ms)
{
    if (m_hiddenViewMs == ms)
        return;
    m_hiddenViewMs = ms;
    Q_EMIT limitsChanged();
}

void MemoryPolicy::setHost(std::unique_ptr<MemoryHost> host)
{
    m_host = std::move(host);
    if (!m_host)
        return;
    m_host->changed = [this] { evaluate(); };
    m_host->used = [this] { used(); };
    evaluate();
}

void MemoryPolicy::follow()
{
    if (switchedOff())
        return;
    // The desktop's low-memory word, asked now and then (Android tells: lowOnMemory()). The app's
    // presence and the user's actions come from the host (setHost).
    m_lowCheck.setInterval(30000);
    m_lowCheck.setTimerType(Qt::VeryCoarseTimer);
    connect(&m_lowCheck, &QTimer::timeout, this, &MemoryPolicy::checkSystemMemory);
    m_lowCheck.start();
    evaluate();
}

void MemoryPolicy::setFollowsApplication(bool follows)
{
    if (m_follows == follows)
        return;
    m_follows = follows;
    if (follows)
        evaluate();
}

void MemoryPolicy::setIdleMs(int ms)
{
    m_idleMs = ms;
    m_idleTimer.stop();
    if (m_everShown)
        used();
}

void MemoryPolicy::used()
{
    m_lastUse.start();
    if (m_idleMs > 0 && !m_idleTimer.isActive() && !keepsEverything())
        startIdle(m_idleMs);
}

void MemoryPolicy::startIdle(int ms)
{
    m_idleTimer.setTimerType(ms >= 5000 ? Qt::VeryCoarseTimer : Qt::CoarseTimer);
    m_idleTimer.start(ms);
}

void MemoryPolicy::idleCheck()
{
    // (One timer for the whole wait: what the user did meanwhile only moved its end.)
    const qint64 since = m_lastUse.isValid() ? m_lastUse.elapsed() : m_idleMs;
    if (since + 20 < m_idleMs) {
        startIdle(int(m_idleMs - since));
        return;
    }
    // (Away: release() did this, and more.)
    if (!m_inUse || keepsEverything())
        return;
    qCDebug(lcMemory) << "Not used for a while: the program's own pages go";
    Q_EMIT idle();
    if (MemoryKeeper *keeper = MemoryKeeper::instance())
        keeper->releaseAll();
}

void MemoryPolicy::evaluate()
{
    // (Without a host nothing says the app left: it stays as it is, in use.)
    if (!m_follows || !m_host)
        return;
    const MemoryHost::Presence presence = m_host->presence();
    // Out of the front (another program, the background): what is free goes back at once — the
    // system counts it against the app (once each time it leaves).
    const MemoryHost::Presence was = std::exchange(m_presence, presence);
    if (presence != MemoryHost::Presence::InFront && was == MemoryHost::Presence::InFront) {
        if (MemoryKeeper *keeper = MemoryKeeper::existing())
            keeper->releaseNow();
    }
    setState(presence == MemoryHost::Presence::InFront, presence != MemoryHost::Presence::Away);
}

void MemoryPolicy::setState(bool active, bool shown)
{
    m_active = active;
    m_shown = shown;
    if (switchedOff())
        return;
    if (active) {
        m_everActive = true;
        if (shown)
            shownOnce();
        m_awayTimer.stop();
        m_letGoHidden = false;
        if (!m_inUse) {
            m_inUse = true;
            qCDebug(lcMemory) << "In use again";
            Q_EMIT inUseChanged();
        }
        return;
    }
    if (shown)
        shownOnce();
    // Shown but never in front: nothing says the user left (a window without a window manager;
    // the moment between a start and the window's first activation).
    if (shown && !m_everActive) {
        m_awayTimer.stop();
        return;
    }
    const bool hidden = !shown;
    if (!m_inUse) {
        // Away already; a window hidden only now lets go of its graphics too.
        if (hidden && !m_letGoHidden && !(m_awayTimer.isActive() && m_awayHidden)) {
            m_awayHidden = true;
            startAway(m_hiddenMs);
        } else if (!hidden && m_awayTimer.isActive()) {
            m_awayTimer.stop();
        }
        return;
    }
    if (!m_awayTimer.isActive() || hidden != m_awayHidden) {
        m_awayHidden = hidden;
        // (Never shown yet: a start into the tray, or a start that has not got to its window — it
        // is given the time to finish first.)
        const int hiddenMs = m_everShown ? m_hiddenMs : std::max(m_hiddenMs, m_startMs);
        startAway(hidden ? hiddenMs : m_unfocusedMs);
    }
}

void MemoryPolicy::shownOnce()
{
    if (std::exchange(m_everShown, true))
        return;
    // The start is the first thing the app did: its own pages go once nothing followed it.
    used();
}

void MemoryPolicy::startAway(int ms)
{
    // (Whole seconds are precise enough for the real delays, and wake the processor least.)
    m_awayTimer.setTimerType(ms >= 5000 ? Qt::VeryCoarseTimer : Qt::CoarseTimer);
    m_awayTimer.start(ms);
}

void MemoryPolicy::away()
{
    if (m_active)
        return;
    const bool hidden = !m_shown;
    if (m_inUse) {
        m_inUse = false;
        Q_EMIT inUseChanged();
    }
    qCDebug(lcMemory) << "Away" << (hidden ? "(no window shown)" : "(another program in front)");
    if (!keepsEverything())
        letGoNow(hidden);
    // Unfocused first, hidden later: setState() starts the second round when the window goes.
}

void MemoryPolicy::setAway(bool away, bool hidden)
{
    if (switchedOff())
        return;
    m_follows = false;
    m_awayTimer.stop();
    m_active = !away;
    m_shown = !away || !hidden;
    if (!away) {
        m_everActive = true;
        m_letGoHidden = false;
        if (!m_inUse) {
            m_inUse = true;
            Q_EMIT inUseChanged();
        }
        return;
    }
    if (m_inUse) {
        m_inUse = false;
        Q_EMIT inUseChanged();
    }
    if (!keepsEverything())
        letGoNow(hidden);
}

void MemoryPolicy::letGoNow(bool hidden)
{
    if (switchedOff())
        return;
    ++m_runs;
    if (hidden)
        m_letGoHidden = true;
    Q_EMIT letGo(hidden);
    m_releaseHidden = m_releaseHidden || hidden;
    m_releaseTimer.start(kReleaseDelayMs);
}

void MemoryPolicy::release()
{
    const bool hidden = std::exchange(m_releaseHidden, false);
    // What the windows and the engine cached (the host's: a window nobody sees may give up its
    // graphics too).
    if (m_host)
        m_host->releaseCaches(hidden);
    // The allocator's free pages, and the pages of the program and its libraries: what the app
    // touches while it is away is mapped again as it goes.
    if (MemoryKeeper *keeper = MemoryKeeper::instance())
        keeper->releaseAll();
    Q_EMIT released(hidden);
}

} // namespace brulion::ui
