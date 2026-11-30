#include "quickmemoryhost.h"


#include <QEvent>
#include <QGuiApplication>
#include <QMetaProperty>
#include <QPixmapCache>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QWindow>

#include <algorithm>

namespace brulion::ui {

namespace {

/// Makes every Shape under `item` build its nodes again. Qt Quick's Shape (6.12) keeps pointers to
/// the nodes it made and makes a path's nodes only when the path changes: once its window's scene
/// graph was released it draws nothing when the window is shown again (the notebook's round mark
/// lost its fill), and at its next change it would delete the released nodes once more. A Shape
/// starts over when its renderer is another one: asked for another renderer, polished, and asked
/// for its own again. (The software renderer has one node it fills every time: nothing to do, and
/// nothing changes there.)
void rebuildShapes(QQuickItem *item)
{
    if (!item)
        return;
    if (item->inherits("QQuickShape")) {
        const QMetaObject *meta = item->metaObject();
        const int index = meta->indexOfProperty("preferredRendererType");
        if (index >= 0) {
            const QMetaProperty property = meta->property(index);
            const QVariant own = property.read(item);
            // (QQuickShape::RendererType: GeometryRenderer 1, CurveRenderer 4.)
            const int other = own.toInt() == 4 ? 1 : 4;
            if (property.write(item, other)) {
                item->ensurePolished();
                property.write(item, own);
            }
        }
    }
    const QList<QQuickItem *> children = item->childItems();
    for (QQuickItem *child : children)
        rebuildShapes(child);
}

} // namespace

QuickMemoryHost::QuickMemoryHost(QQmlEngine *engine) : m_engine(engine)
{
    setReleasesGraphics(false); // (BRULION_RELEASE_GRAPHICS=1 turns it on by itself)
    auto *gui = qobject_cast<QGuiApplication *>(QCoreApplication::instance());
    if (!gui)
        return;
    connect(gui, &QGuiApplication::applicationStateChanged, this, [this] {
        if (changed)
            changed();
    });
    // A window shown or hidden (minimised, sent to the tray, covered on a phone) tells nobody but
    // itself: its Expose events are the application's. So are the user's keys and clicks.
    gui->installEventFilter(this);
}

QuickMemoryHost::~QuickMemoryHost() = default;

void QuickMemoryHost::setReleasesGraphics(bool on)
{
    // (The environment has the last word: to try it where it is off, to rule it out where it is on.)
    const QString asked = qEnvironmentVariable("BRULION_RELEASE_GRAPHICS");
    m_releasesGraphics = asked == QLatin1String("1") || (on && asked != QLatin1String("0"));
}

MemoryHost::Presence QuickMemoryHost::presence() const
{
    const Qt::ApplicationState state = QGuiApplication::applicationState();
    bool shown = false;
    // (A phone's app in the background keeps its window object: its state says it is not shown.)
    if (state != Qt::ApplicationSuspended && state != Qt::ApplicationHidden) {
        const QList<QWindow *> windows = QGuiApplication::topLevelWindows();
        shown = std::any_of(windows.begin(), windows.end(), [](const QWindow *w) { return w->isExposed(); });
    }
    if (!shown)
        return Presence::Away;
    return state == Qt::ApplicationActive ? Presence::InFront : Presence::Shown;
}

bool QuickMemoryHost::eventFilter(QObject *watched, QEvent *event)
{
    if (!watched->isWindowType())
        return false;
    switch (event->type()) {
    case QEvent::Expose:
        QMetaObject::invokeMethod(
                this,
                [this] {
                    if (changed)
                        changed();
                },
                Qt::QueuedConnection);
        break;
    // The user does something (as a window gets it: once an event, whatever handles it).
    case QEvent::KeyPress:
    case QEvent::MouseButtonPress:
    case QEvent::Wheel:
    case QEvent::TouchBegin:
    case QEvent::TouchEnd:
    case QEvent::TabletPress:
        if (used)
            used();
        break;
    default: break;
    }
    return false;
}

void QuickMemoryHost::releaseCaches(bool hidden)
{
    if (m_engine) {
        // The wrappers of what was deleted, then the QML types nothing uses any more (the views
        // and dialogs just let go, and what only they needed).
        m_engine->collectGarbage();
        m_engine->trimComponentCache();
    }
    const QList<QWindow *> windows = QGuiApplication::topLevelWindows();
    for (QWindow *window : windows) {
        auto *quick = qobject_cast<QQuickWindow *>(window);
        if (!quick)
            continue;
        // A window nobody sees gives up its scene graph and its graphics context (textures, glyph
        // caches, the renderer's buffers): Qt Quick builds them again when it is shown. One that
        // is shown only drops what it cached.
        const bool unseen = hidden && m_releasesGraphics && !quick->isExposed();
        const bool persistentSceneGraph = quick->isPersistentSceneGraph();
        const bool persistentGraphics = quick->isPersistentGraphics();
        if (unseen) {
            quick->setPersistentSceneGraph(false);
            quick->setPersistentGraphics(false);
        }
        quick->releaseResources();
        if (unseen) {
            quick->setPersistentSceneGraph(persistentSceneGraph);
            quick->setPersistentGraphics(persistentGraphics);
            rebuildShapes(quick->contentItem());
        }
    }
    QPixmapCache::clear();
}

} // namespace brulion::ui
