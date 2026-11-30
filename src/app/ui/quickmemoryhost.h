#pragma once
// QuickMemoryHost — MemoryPolicy's host in the Qt Quick app (memoryhost.h): the application's state
// and its windows' exposure as the app's presence, the keys, clicks, touches and the wheel any window
// gets as the user's actions, and, when the policy lets go, the QML engine's garbage and unused
// types, every Qt Quick window's cached graphics — a window nobody sees its whole scene graph and
// graphics context (`releasesGraphics`), rebuilt when it is shown again — and Qt's pixmap cache.
//
//   policy->setHost(std::make_unique<ui::QuickMemoryHost>(&engine));
#include "memoryhost.h"

#include <QObject>
#include <QPointer>

class QQmlEngine;

namespace brulion::ui {

class QuickMemoryHost : public QObject, public MemoryHost {
    Q_OBJECT
public:
    /// `engine`: whose garbage and unused types go (null: none).
    explicit QuickMemoryHost(QQmlEngine *engine = nullptr);
    ~QuickMemoryHost() override;

    /// A window that is not shown gives up its scene graph and its graphics context when the app
    /// is away, and builds them again when it is shown (false, the default: it only drops what it
    /// cached). main() turns it on where it was tried — Linux, X11 and Wayland —;
    /// BRULION_RELEASE_GRAPHICS=1 / 0 in the environment decides elsewhere, or against it.
    bool releasesGraphics() const { return m_releasesGraphics; }
    void setReleasesGraphics(bool on);

    Presence presence() const override;
    void releaseCaches(bool hidden) override;

protected:
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    QPointer<QQmlEngine> m_engine;
    bool m_releasesGraphics = false;
};

} // namespace brulion::ui
