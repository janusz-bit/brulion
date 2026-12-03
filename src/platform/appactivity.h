#pragma once

#include <QObject>

namespace brulion::platform {

/// The app's state — in front, behind another window, hidden, suspended — for the C++ that reacts
/// to it (the page saved as the app leaves the front, sync and the devices' list woken as it comes
/// back, notifications held while the user sees the app) without asking QGuiApplication
/// (docs/ATRAMENT.md, E5's first cut: the app's entry without Qt Quick has none). Who feeds it: the
/// Qt app from QGuiApplication's state (main.cpp), the entry without Qt Quick from its window's
/// activity (appentry.cpp). Unfed — tests without either — it stays inactive, as the state was when
/// there was no QGuiApplication to ask.
class AppActivity : public QObject {
    Q_OBJECT
public:
    /// The process's one.
    static AppActivity &instance();

    Qt::ApplicationState state() const { return m_state; }
    bool isActive() const { return m_state == Qt::ApplicationActive; }
    /// Told by the feeder; the signals only on a change.
    void setState(Qt::ApplicationState state);
    /// (A feeder that knows only in front or not: Active or Inactive.)
    void setActive(bool active) { setState(active ? Qt::ApplicationActive : Qt::ApplicationInactive); }

Q_SIGNALS:
    void stateChanged(Qt::ApplicationState state);
    void activeChanged(bool active);

private:
    AppActivity() = default;
    Qt::ApplicationState m_state = Qt::ApplicationInactive;
};

} // namespace brulion::platform
