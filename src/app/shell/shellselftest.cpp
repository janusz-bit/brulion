#include "shellselftest.h"

#include "appcontroller.h"
#include "applockcontroller.h"
#include "appsettings.h"
#include "uimodels.h"
#include "chattools.h"
#include "codeprojects.h"
#include "commandmodel.h"
#include "demovault.h"
#include "extensionviewmodel.h"
#include "keyboardinsets.h"
#include "mediaengine.h"
#include "mediaplayback.h"
#include "memorypolicy.h"
#include "nearview.h"
#include "pagecontroller.h"
#include "shortcutmap.h"
#include "themepages.h"
#include "themepalette.h"
#include "traypopup.h"
#include "uidriver.h"
#include "voicerecorder.h"
#include "workspace.h"
#include "workspaceagents.h"
#include "workspacechats.h"
#include "workspaceextensions.h"
#include "workspacereminders.h"
#include "workspacesync.h"

#include "ai/local.h"
#include "crypto/secure.h"
#include "drawing/backdrop.h"
#include "drawing/drawing.h"
#include "drawing/svgwrite.h"
#include "encryption/fragments.h"
#include "encryption/meld.h"
#include "index/vaultindex.h"
#include "log/categories.h"
#include "log/logger.h"
#include "log/redact.h"
#include "markdown/encrypted.h"
#include "media/pcm.h"
#include "notebook/share.h"
#include "openexternal.h"
#include "pdfpages.h"
#include "sync/synchistory.h"
#include "util/paths.h"
#include "vault/vault.h"

#include <QBuffer>
#include <QClipboard>
#include <QColor>
#include <QFont>
#include <QCoreApplication>
#include <QCursor>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QImage>
#include <QInputDevice>
#include <QInputMethodEvent>
#include <QJSValue>
#include <QJsonDocument>
#include <QJsonObject>
#include <QKeyEvent>
#include <QLocale>
#include <QLoggingCategory>
#include <QPageSize>
#include <QPainter>
#include <QPdfWriter>
#include <QPointer>
#if QT_CONFIG(process)
#include <QProcess>
#endif
#include <QQmlApplicationEngine>
#include <QQmlComponent>
#include <QQmlContext>
#include <QQmlEngine>
#include <QQmlExpression>
#include <QQuickItem>
#include <QQuickWindow>
#include <QRegularExpression>
#include <QScopeGuard>
#include <QScreen>
#include <QStandardPaths>
#include <QStyleHints>
#include <QQuickTextDocument>
#include <QTemporaryDir>
#include <QTextBlock>
#include <QTextDocument>
#include <QTextLayout>
#include <QTimer>
#include <QUrlQuery>
#include <QWheelEvent>
#include <QWindow>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <functional>
#include <numbers>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

// Input and item finding: uidriver.h (shared with the user journey and the remote control).
using uidriver::closeMenus;
using uidriver::enclosingFlickable;
using uidriver::findShown;
using uidriver::hasAncestor;
using uidriver::isA;
using uidriver::linkPoint;
using uidriver::openMenus;
using uidriver::pointIn;
using uidriver::renderedTextContaining;
using uidriver::settle;
using uidriver::shown;
using uidriver::shownNamed;
using uidriver::waitFor;

/// Press and release `key` in the window, straight to the focused item (window Shortcut objects
/// are not involved). True when an item handled it (accepted the press or the release) — an
/// unhandled back key is what lets Android close the app.
bool sendKey(QQuickWindow *window, int key, Qt::KeyboardModifiers modifiers = Qt::NoModifier,
             const QString &text = QString())
{
    if (qEnvironmentVariableIsSet("BRULION_SELFTEST_DEBUG")) {
        const QQuickItem *focus = window->activeFocusItem();
        const QString name = focus ? QString::fromLatin1(focus->metaObject()->className()) + u' ' + focus->objectName()
                                   : u"none"_s;
        std::fprintf(stderr, "selftest: key %d, window active %d, focus on %s\n", key, window->isActive(),
                     qPrintable(name));
    }
    return uidriver::sendKey(window, key, modifiers, text, 50); // then bindings, transitions and queued calls settle
}

/// The objectName of the item with the keyboard focus ("" for none or an unnamed one).
QString focusName(const QQuickWindow *window)
{
    const QQuickItem *focus = window->activeFocusItem();
    return focus ? focus->objectName() : QString();
}

/// A tap with one finger at `scenePos`, as a touch screen sends it (press, `holdMs`, release).
void touchTap(QQuickWindow *window, QPointF scenePos, int holdMs = 110)
{
    uidriver::touchTapNow(window, scenePos, holdMs);
}

/// A long press with one finger at `scenePos`, held until a menu opens (touchHoldNow(), at most
/// 3 s): not for a fixed second — with the GUI thread stuck meanwhile (a LocalStore flush of 177 B
/// took 1.5 s on CI's aarch64 AppImage job) the finger was lifted before the handler's long-press
/// timer had its turn, and the press was a tap.
void longPressForMenu(QQuickWindow *window, QPointF scenePos)
{
    uidriver::touchHoldNow(window, scenePos, [window] { return uidriver::openMenus(window) > 0; }, 3000);
}

/// A finger dragged from `from` by `delta` (scene coordinates) in small steps, then lifted.
void touchDrag(QQuickWindow *window, QPointF from, QPointF delta)
{
    uidriver::touchDragNow(window, from, delta);
}

/// The mouse pointer moved to `scenePos`, no button pressed (hover).
void mouseMove(QQuickWindow *window, QPointF scenePos)
{
    uidriver::mouseMoveNow(window, scenePos);
}

/// A click (left by default; with `modifiers` held) at `scenePos` of the window, as a real mouse
/// sends it.
void mouseClick(QQuickWindow *window, QPointF scenePos, Qt::MouseButton button = Qt::LeftButton,
                Qt::KeyboardModifiers modifiers = Qt::NoModifier)
{
    uidriver::mouseClickNow(window, scenePos, button, modifiers);
}

/// A left-button drag with the mouse from `from` to `to` (scene coordinates) in small steps; held
/// there `holdMs`, then — unless `escape` (Escape pressed first, the drag cancelled) — released.
void mouseDrag(QQuickWindow *window, QPointF from, QPointF to, int holdMs = 0, bool escape = false)
{
    uidriver::mouseDragNow(window, from, to, holdMs, escape);
}

/// A tap on touch UIs (the phone run), a left click otherwise.
void tapOrClick(QQuickWindow *window, QPointF scenePos, bool touch)
{
    uidriver::tapOrClickNow(window, scenePos, touch);
}

/// Does a press at `item`'s centre reach it (or an item inside it)? A button that has just
/// appeared in a layout keeps its old place until the layout's polish runs: tapped before that,
/// the press lands on whatever the layout has already moved there.
bool takesPressAtCentre(QQuickWindow *window, QQuickItem *item)
{
    for (QQuickItem *p = item ? uidriver::pressTargetAt(window, pointIn(item)) : nullptr; p; p = p->parentItem()) {
        if (p == item)
            return true;
    }
    return false;
}

/// The item `find` gives once it stays put: the same item at the same point on two looks 100 ms
/// apart, and a press at its centre reaches it (takesPressAtCentre). An item still moving (a toast
/// following the view's bottom edge, a dialog's button while the dialog comes in) or not placed by
/// its layout yet takes a tap beside it. Its centre in `at`; nullptr when none stays put within
/// `timeoutMs` (`at`: where the last one was, (-1, -1) for none).
QQuickItem *steadyItem(QQuickWindow *window, const std::function<QQuickItem *()> &find, QPointF *at,
                       int timeoutMs = 3000)
{
    QPointer<QQuickItem> item;
    QPointF where(-1, -1);
    const bool steady = uidriver::waitFor(
            [&] {
                QQuickItem *found = find();
                const QPointF now = found ? pointIn(found) : QPointF(-1, -1);
                const bool still = found && found == item && now == where && takesPressAtCentre(window, found);
                item = found;
                where = now;
                if (!still)
                    uidriver::settle(100);
                return still;
            },
            timeoutMs);
    if (at)
        *at = where;
    return steady ? item.data() : nullptr;
}

/// The button of the toast shown (objectName "toastAction") tapped after the app went to view
/// `view`, once it stays put there (steadyItem()) — the toasts follow the view's bottom edge
/// (Main.qml: the bottom navigation's room), and a fixed pause after the navigation tapped beside
/// the button now and then on CI's Windows job —; true once the toast has gone, as a press of its
/// button removes it at once (BToastHost._trigger). False, with the numbers on stderr, when it is
/// not shown, keeps moving (a toast with an action lasts 7 s) or stays after the tap.
bool tapToastAction(QQuickWindow *window, AppController *app, const QString &view, bool touch)
{
    QElapsedTimer timer;
    timer.start();
    QPointF at;
    QPointer<QQuickItem> button = steadyItem(
            window,
            [&] {
                return app->currentView() == view ? uidriver::shownNamed(window->contentItem(), u"toastAction"_s)
                                                  : nullptr;
            },
            &at);
    if (!button) {
        std::fprintf(stderr, "selftest: the toast's button in the view %s (now %s): %s at (%.1f, %.1f) after %lld ms\n",
                     qPrintable(view), qPrintable(app->currentView()), at.x() >= 0 ? "moving or covered" : "not shown",
                     at.x(), at.y(), qlonglong(timer.elapsed()));
        return false;
    }
    tapOrClick(window, at, touch);
    // (Removed, the toast fades out: shown() follows its opacity, and the delegate is deleted after.)
    if (uidriver::waitFor([&] { return !button || !shown(button); }, 2000))
        return true;
    std::fprintf(stderr, "selftest: the toast's button in the view %s took no tap at (%.1f, %.1f) after %lld ms: %s\n",
                 qPrintable(view), at.x(), at.y(), qlonglong(timer.elapsed()), qPrintable(uidriver::itemsAt(window, at)));
    return false;
}

/// `word` typed on an on-screen keyboard that still composes it: preedit text of `item`, nothing
/// committed (Android's keyboards keep every word so until a space or a tap elsewhere).
void composeWord(QQuickItem *item, const QString &word)
{
    if (!item)
        return;
    QInputMethodEvent event(word, {{QInputMethodEvent::Cursor, int(word.size()), 1, QVariant()}});
    QCoreApplication::sendEvent(item, &event);
}

/// Close the tooltips waiting for deletion, and return those still alive of hidden controls. A
/// tooltip whose Loader went inactive (BIconButton's, when its button hid: the hover ends) has
/// its bindings cleared at once but is deleted — and only so closed — when the app's event loop
/// runs, which this running self-test does not let it do: open, it takes the next press
/// elsewhere just to close itself. A live tooltip of a hidden control would do that in the app
/// too (a bug).

QStringList closeToolTipsWaitingForDeletion(QQuickWindow *window)
{
    QStringList stray;
    std::function<void(QQuickItem *)> visit = [&](QQuickItem *item) {
        if (!item->isVisible())
            return;
        if (item->inherits("QQuickPopupItem") && item->parent() && item->parent()->inherits("QQuickToolTip")) {
            QObject *tip = item->parent();
            const auto *owner = tip->property("parent").value<QQuickItem *>();
            const QQmlContext *context = qmlContext(tip);
            const bool deleted = !owner || !owner->window() || !context || !context->isValid();
            const QString text = tip->property("text").toString();
            std::fprintf(stderr, "selftest: an open tooltip \"%s\" (%s)\n", qPrintable(text),
                         deleted              ? "waiting for deletion: closed"
                         : owner->isVisible() ? "of a control shown"
                                              : "of a hidden control");
            if (deleted)
                QMetaObject::invokeMethod(tip, "close");
            else if (!owner->isVisible())
                stray.append(text);
        }
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children)
            visit(child);
    };
    visit(window->contentItem());
    settle(50);
    return stray;
}

/// Right-click TapHandlers on screen that a finger triggers too: Qt hands touch points (they have
/// no buttons) to a TapHandler whatever its acceptedButtons, so unless acceptedDevices leaves the
/// touchscreen out, every tap also does the right-click's job. Only items a finger can reach
/// (lists also hold pooled delegates and ones still being created, whose bindings have not run).
QStringList fingerRightClickHandlers(QQuickWindow *window)
{
    QStringList found;
    const QRectF screen(0, 0, window->width(), window->height());
    std::function<void(QQuickItem *)> visit = [&](QQuickItem *item) {
        if (!item->isVisible())
            return;
        const QObjectList &children = item->children();
        for (const QObject *child : children) {
            if (!child->inherits("QQuickTapHandler") || !shown(item) || !screen.contains(pointIn(item)))
                continue;
            const auto buttons = child->property("acceptedButtons").value<Qt::MouseButtons>();
            const auto devices = child->property("acceptedDevices").value<QInputDevice::DeviceTypes>();
            if (buttons.testFlag(Qt::RightButton) && !buttons.testFlag(Qt::LeftButton)
                && devices.testFlag(QInputDevice::DeviceType::TouchScreen))
                found.append(QString::fromLatin1(item->metaObject()->className()) + u" (\""_s
                             + item->property("text").toString().left(30) + u"\")"_s);
        }
        const QList<QQuickItem *> items = item->childItems();
        for (QQuickItem *childItem : items)
            visit(childItem);
    };
    visit(window->contentItem());
    return found;
}

/// The first item called `name` under `root` that findShown() accepts.
QQuickItem *findShownNamed(QQuickItem *root, const QString &name)
{
    return findShown(root, [&name](QQuickItem *item) { return item->objectName() == name; });
}

/// findShown(), polled until it finds an item (nullptr when none turns up in time).
QQuickItem *waitShown(QQuickItem *root, const std::function<bool(QQuickItem *)> &pred)
{
    QQuickItem *found = nullptr;
    waitFor([&] { return (found = findShown(root, pred)) != nullptr; });
    return found;
}

/// findShownNamed(), polled until it finds an item.
QQuickItem *waitNamed(QQuickItem *root, const QString &name)
{
    return waitShown(root, [&name](QQuickItem *item) { return item->objectName() == name; });
}

/// The PageViews in `pane`, shown or kept hidden.
QList<QQuickItem *> pageViewsIn(QQuickItem *pane)
{
    QList<QQuickItem *> out;
    std::function<void(QQuickItem *)> visit = [&](QQuickItem *item) {
        if (isA(item, "PageView"))
            out.append(item);
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children)
            visit(child);
    };
    visit(pane);
    return out;
}

/// The PageView shown in `pane` whose route is `path` (null: none yet).
QQuickItem *shownPageView(QQuickItem *pane, const QString &path)
{
    const QList<QQuickItem *> pages = pageViewsIn(pane);
    for (QQuickItem *page : pages) {
        if (page->isVisible() && page->property("routePath").toString() == path)
            return page;
    }
    return nullptr;
}

/// Where the editor of the PageView `page` is scrolled (-1: no editor).
qreal pageScroll(QQuickItem *page)
{
    auto *editor = page ? page->findChild<QQuickItem *>(u"pageEditor"_s) : nullptr;
    auto *list = editor ? editor->property("listView").value<QQuickItem *>() : nullptr;
    return list ? list->property("contentY").toReal() : -1;
}

/// Is `item` the editor called `objectName` ("pageEditor", "journalDayEditor") whose loaded
/// controller edits `path`?
bool editsLoaded(const QQuickItem *item, const QString &objectName, const QString &path)
{
    if (item->objectName() != objectName)
        return false;
    const auto *controller = item->property("controller").value<QObject *>();
    return controller && controller->property("path").toString() == path && controller->property("loaded").toBool();
}

/// The shown editor called `objectName` with the loaded controller of `path`, polled for.
QQuickItem *waitLoadedEditor(QQuickItem *root, const QString &objectName, const QString &path)
{
    return waitShown(root, [&](QQuickItem *item) { return editsLoaded(item, objectName, path); });
}

/// The controller of an editor item (nullptr for none).
QObject *controllerOf(const QQuickItem *editor)
{
    return editor ? editor->property("controller").value<QObject *>() : nullptr;
}

/// Evaluate the JavaScript `js` in the context of `item`. False (and the error on stderr) when it
/// failed.
bool evaluateIn(QQuickItem *item, const QString &js)
{
    QQmlExpression expression(qmlContext(item), item, js);
    expression.evaluate();
    if (expression.hasError())
        std::fprintf(stderr, "selftest: %s\n", qPrintable(expression.error().toString()));
    return !expression.hasError();
}

/// `text` typed key by key into the focused item.
void typeChars(QQuickWindow *window, const QString &text)
{
    for (const QChar ch : text)
        sendKey(window, 0, Qt::NoModifier, QString(ch));
}

/// The text of the app's last toast, while the spy lives.
class ToastSpy {
public:
    explicit ToastSpy(AppController *app)
        : m_connection(QObject::connect(app, &AppController::toastRequested, app,
                                        [this](const QString &toast) { text = toast; }))
    { }
    ~ToastSpy() { QObject::disconnect(m_connection); }
    ToastSpy(const ToastSpy &) = delete;
    ToastSpy &operator=(const ToastSpy &) = delete;

    QString text;

private:
    QMetaObject::Connection m_connection;
};

using Check = std::function<void(bool, const char *)>;

/// 5e'. The calendar's swipe to the previous week / month (phones, real touch input) against the
///      drawer's edge strip (checkDrawerSwipe): the grids reach the window's left edge and swipe
///      sideways from there, so on them there is no strip — a finger that starts at the edge (or,
///      with Android's back zone, just beyond it) and moves right shows the previous period, the
///      drawer stays closed. The drag is not a fast flick: such a swipe once did nothing (its
///      length was read after Qt had reset it). Menu still opens the drawer, a swipe on it closes it
///      (the grid under it took that swipe); the agenda (a vertical list) has the strip. Runs on
///      the calendar `calendarView` shows, switched between its modes and back, the drawer
///      closed.
void checkCalendarEdgeSwipe(QQuickWindow *window, QQuickItem *calendarView, const Check &check)
{
    QObject *drawer = window->findChild<QObject *>(u"shellDrawer"_s);
    QQuickItem *shellItem = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "AppShell"); });
    if (!drawer || !shellItem) {
        check(false, "the shell and its drawer exist");
        return;
    }
    const auto run = [shellItem](const QString &js) { return evaluateIn(shellItem, js); };
    const auto opened = [drawer] { return drawer->property("opened").toBool(); };
    const auto closed = [drawer] { return !drawer->property("visible").toBool(); };
    const auto margin = [drawer] { return drawer->property("dragMargin").toReal(); };
    const QVariant mode = calendarView->property("mode");
    run(u"GestureInsets.simulate(32, 32)"_s);
    for (const char *gridMode : {"week", "month"}) {
        const bool week = qstrcmp(gridMode, "week") == 0;
        calendarView->setProperty("mode", QString::fromLatin1(gridMode));
        const char *type = week ? "CalendarWeekGrid" : "CalendarMonthGrid";
        QQuickItem *grid = nullptr;
        waitFor([&] { return (grid = findShown(calendarView, [type](QQuickItem *item) { return isA(item, type); })); });
        auto *calendar = grid ? grid->property("calendar").value<QObject *>() : nullptr;
        if (!calendar) {
            check(false, "the calendar shows its grid");
            continue;
        }
        settle(300);
        const qreal y = grid->mapToScene(QPointF(0, grid->height() / 2)).y();
        check(grid->mapToScene(QPointF(0, 0)).x() < 1 && waitFor([&] { return margin() <= 0; }),
              week ? "the week grid reaches the left edge, and there is no edge strip on it"
                   : "the month grid reaches the left edge, and there is no edge strip on it");
        // From the very edge (Android's back gesture there on a phone with gesture navigation),
        // and from just beyond the system's 32 px zone, where the strip would lie.
        for (const qreal x : {qreal(6), qreal(32 + 12)}) {
            const QString before = calendar->property("anchorDate").toString();
            touchDrag(window, QPointF(x, y), QPointF(window->width() * 0.5, 0));
            const bool previous = waitFor([&] {
                const QString now = calendar->property("anchorDate").toString();
                return !now.isEmpty() && now < before;
            });
            check(previous && closed(),
                  week ? (x < 32 ? "a swipe right on the week from the left edge shows the previous week, the drawer "
                                   "stays closed"
                                 : "a swipe right on the week from beyond the system's zone shows the previous week, "
                                   "the drawer stays closed")
                       : (x < 32 ? "a swipe right on the month from the left edge shows the previous month, the "
                                   "drawer stays closed"
                                 : "a swipe right on the month from beyond the system's zone shows the previous "
                                   "month, the drawer stays closed"));
            if (!closed()) {
                QMetaObject::invokeMethod(drawer, "close");
                waitFor(closed);
            }
        }
        QMetaObject::invokeMethod(calendar, "goToday");
    }
    // The drawer opened by its button (here by a call) closes with a swipe on it, no strip needed.
    QMetaObject::invokeMethod(drawer, "open");
    check(waitFor(opened, 3000) && margin() <= 0, "on the calendar's grid the drawer opens by its button");
    const qreal w = drawer->property("width").toReal();
    touchDrag(window, QPointF(w * 0.7, window->height() * 0.45), QPointF(-w * 0.6, 0));
    check(waitFor(closed, 3000), "on the calendar's grid a swipe to the left closes the drawer");
    if (!closed()) {
        QMetaObject::invokeMethod(drawer, "close");
        waitFor(closed);
    }
    calendarView->setProperty("mode", u"agenda"_s);
    const qreal strip = shellItem->property("edgeSwipeStrip").toReal();
    check(strip > 0 && waitFor([&] { return qAbs(margin() - (32 + strip)) <= 1; }),
          "the calendar's agenda has the edge strip");
    run(u"GestureInsets.simulate(-1, -1)"_s);
    calendarView->setProperty("mode", mode);
    settle(200);
}

/// 1b. Back on a block zoomed into in the journal stream at home (phones: Android's back key, which
///     at home with no history would leave the app): today's nested "albo żurek" zoomed into, each
///     Back is taken and goes one level out (to "Pomysł na obiad", then the whole day), the stream
///     staying; then Back is left to the system again.
void checkBackZoomsOutAtHome(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *ws = app->workspace();
    const QString today = ws->journalPath(app->today(0));
    app->goHome();
    // Today's day of the stream (list delegates are not in the QObject tree: the visual tree).
    QObject *day = controllerOf(waitLoadedEditor(window->contentItem(), u"journalDayEditor"_s, today));
    const QStringList lines = ws->readFile(today).split(u'\n');
    int parent = -1;
    int child = -1;
    for (qsizetype i = 0; day && i < lines.size(); ++i) {
        if (lines.at(i).startsWith(u"- Pomysł na obiad"_s))
            QMetaObject::invokeMethod(day, "rowOfLine", qReturnArg(parent), int(i));
        else if (lines.at(i).startsWith(u"  - albo żurek"_s))
            QMetaObject::invokeMethod(day, "rowOfLine", qReturnArg(child), int(i));
    }
    check(day && parent >= 0 && child > parent && !app->canGoBack() && app->atHome(),
          "at home, today's journal has a nested block to zoom into");
    if (!day || parent < 0 || child <= parent)
        return;
    const auto zoom = [day] { return day->property("zoomBlock").toInt(); };
    QMetaObject::invokeMethod(day, "zoomInto", child);
    check(waitFor([&] { return zoom() == child; }), "the nested block is zoomed into");
    bool handled = sendKey(window, Qt::Key_Back);
    check(handled && zoom() == parent && app->atHome(), "Back zooms out to the block's parent, the journal stays");
    handled = sendKey(window, Qt::Key_Back);
    check(handled && zoom() < 0 && app->atHome(), "the next Back zooms out to the whole day");
    handled = sendKey(window, Qt::Key_Back);
    check(!handled && zoom() < 0 && app->atHome(), "with the zoom gone, Back at home is left to the system again");
}

/// 3c. Task statuses wherever a checkbox is shown, with real input: a right-click (desktop) or a
///     long press (--touch) on the checkbox opens the status menu with the task's status checked
///     and does not toggle it; a click / tap on a status writes it — in Tasks, the backlinks under a
///     page, the calendar's agenda, its day panel (on phones a bottom sheet, which stays open) and
///     a journal day's editor; "No status" removes the checkbox;
///     "/zrobione" (the Polish "/done") typed into a journal day completes its block. The agenda shows a task written
///     into another note inside its day, the day panel the status it wrote. The notes are put back
///     afterwards.
void checkTaskStatusMenus(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const auto total = [ws](const QString &status) {
        return ws->runQuery(u"type:tasks status:"_s + status).value(u"total"_s).toInt();
    };
    // Every note with a task, as it was (restored at the end).
    QHash<QString, QString> notes;
    const QVariantList tasks = ws->runQuery(u"type:tasks status:all"_s).value(u"items"_s).toList();
    for (const QVariant &v : tasks) {
        const QString path = v.toMap().value(u"path"_s).toString();
        if (!notes.contains(path))
            notes.insert(path, ws->readFile(path));
    }
    const QString today = ws->journalPath(app->today(0));
    notes.insert(today, ws->readFile(today));
    const auto restore = [&] {
        closeMenus(window);
        for (auto it = notes.cbegin(); it != notes.cend(); ++it) {
            if (ws->readFile(it.key()) != it.value())
                ws->writeFile(it.key(), it.value());
        }
        settle(200);
    };
    const auto shownWhere = waitShown;
    const auto named = waitNamed;
    // A visible item of the visual tree (list delegates are not in the QObject tree), on screen or
    // not (a day of the journal is taller than a phone's screen).
    std::function<QQuickItem *(QQuickItem *, const std::function<bool(QQuickItem *)> &)> visual =
            [&visual](QQuickItem *item, const std::function<bool(QQuickItem *)> &pred) -> QQuickItem * {
        if (!item->isVisible())
            return nullptr;
        if (pred(item))
            return item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children) {
            if (QQuickItem *found = visual(child, pred))
                return found;
        }
        return nullptr;
    };
    // The context gesture on a checkbox, and a status of the menu it opened.
    const auto openStatusMenu = [&](QQuickItem *box) {
        if (!box)
            return false;
        if (qEnvironmentVariableIsSet("BRULION_SELFTEST_DEBUG")) {
            QString chain;
            for (const QQuickItem *p = box; p; p = p->parentItem())
                chain += QString::fromLatin1(p->metaObject()->className()).section(u'_', 0, 0) + u' ';
            const QPointF at = pointIn(box);
            std::fprintf(stderr, "selftest: status menu gesture at %.0f,%.0f on %s\n", at.x(), at.y(),
                         qPrintable(chain));
        }
        if (touch)
            longPressForMenu(window, pointIn(box));
        else
            mouseClick(window, pointIn(box), Qt::RightButton);
        return waitFor([&] { return openMenus(window) == 1; });
    };
    const auto statusItem = [&](const char *status) {
        return named(window->contentItem(), u"taskStatus_"_s + QLatin1String(status));
    };
    const auto choose = [&](const char *status) {
        QQuickItem *item = statusItem(status);
        if (item)
            tapOrClick(window, pointIn(item), touch);
        return item != nullptr && waitFor([&] { return openMenus(window) == 0; });
    };
    const auto checked = [&](const char *status) {
        QQuickItem *item = statusItem(status);
        return item && item->property("checked").toBool();
    };

    // ---- Tasks: the row's checkbox opens the row's menu; a status, then "No status".
    app->navigate({{u"view"_s, u"tasks"_s}});
    const int allBefore = total(u"all"_s);
    QQuickItem *box = named(window->contentItem(), u"tasksRowTaskBox"_s);
    check(box != nullptr, "the tasks view shows task checkboxes");
    if (box) {
        const QString status = box->property("status").toString();
        // A status the task does not have yet.
        const char *target = status == u"doing" ? "deferred" : "doing";
        const int targetBefore = total(QLatin1String(target));
        const int openBefore = total(u"open"_s);
        check(openStatusMenu(box) && total(u"open"_s) == openBefore && total(QLatin1String(target)) == targetBefore,
              "a long press or right-click on a task's checkbox in Tasks opens the status menu (and does not toggle)");
        check(statusItem("todo") != nullptr && checked(status.toLatin1().constData()) && !checked(target),
              "the task's status is checked in the menu");
        check(choose(target) && waitFor([&] { return total(QLatin1String(target)) == targetBefore + 1; }),
              "choosing another status in Tasks writes it");
        // The same row may now sit elsewhere (sections); any task's checkbox will do.
        box = named(window->contentItem(), u"tasksRowTaskBox"_s);
        check(openStatusMenu(box) && choose("none") && waitFor([&] { return total(u"all"_s) == allBefore - 1; }),
              "“Bez statusu” in Tasks removes a task's checkbox");
    }
    // The keyboard: the Menu key opens a row's menu, the arrows reach "Open" (above the
    // statuses), Enter opens the task's note. First the list catches up with the last change (a
    // row it rebuilds takes its menu along), and the mouse pointer leaves the place where the
    // menu opens (the item under it would take the highlight).
    settle(1500);
    if (!touch)
        mouseMove(window, QPointF(1, 1));
    if (QQuickItem *row = shownWhere(window->contentItem(), [](QQuickItem *item) { return isA(item, "TasksRow"); })) {
        row->forceActiveFocus(Qt::TabFocusReason);
        sendKey(window, Qt::Key_Menu);
        const bool opened = waitFor([&] { return openMenus(window) == 1; });
        const QQuickItem *rowBox = named(row, u"tasksRowTaskBox"_s);
        const QString status = rowBox ? rowBox->property("status").toString() : QString();
        check(opened && focusName(window) == u"taskStatus_"_s + status,
              "the Menu key opens a task's menu in Tasks with its status highlighted");
        for (int i = 0; i < 8 && opened && focusName(window) != u"taskStatusOpen"; ++i)
            sendKey(window, Qt::Key_Up);
        const bool reached = focusName(window) == u"taskStatusOpen";
        sendKey(window, Qt::Key_Return);
        check(opened && reached && waitFor([&] { return app->currentView() != u"tasks" && openMenus(window) == 0; }),
              "in a task's menu in Tasks Up reaches “Otwórz” and Enter opens the note");
        closeMenus(window);
    } else {
        check(false, "the tasks view lists tasks for the keyboard");
    }
    restore();

    // ---- Tasks: a due date's chip has the date menu (PlanningTokenMenu); "A day later" writes it.
    app->navigate({{u"view"_s, u"tasks"_s}});
    settle(800);
    QQuickItem *dueChip =
            shownWhere(window->contentItem(), [](QQuickItem *item) { return item->objectName() == u"taskChip_due"; });
    check(dueChip != nullptr, "a task in Tasks shows its due date as a chip");
    if (dueChip) {
        QQuickItem *row = dueChip;
        while (row && !isA(row, "TasksRow"))
            row = row->parentItem();
        // Its `task` model object's `path`; without one the row's own (a required property).
        const QObject *task = row ? row->property("task").value<QObject *>() : nullptr;
        const QString path = task  ? task->property("path").toString()
                             : row ? row->property("path").toString()
                                   : QString();
        const QString before = path.isEmpty() ? QString() : ws->readFile(path);
        if (touch)
            longPressForMenu(window, pointIn(dueChip));
        else
            mouseClick(window, pointIn(dueChip), Qt::RightButton);
        QQuickItem *later = nullptr;
        check(waitFor([&] {
                  return openMenus(window) == 1 && (later = named(window->contentItem(), u"dateChipDayLater"_s));
              }),
              "a long press or right-click on a due date's chip in Tasks opens its date menu");
        if (later)
            tapOrClick(window, pointIn(later), touch);
        check(!path.isEmpty() && waitFor([&] { return openMenus(window) == 0 && ws->readFile(path) != before; }),
              "“Dzień później” writes the task's new due date into its note");
        restore();
    }

    // ---- Tasks: a tap / click on a due date's chip opens the date dialog on it; its "+" adds a
    // reminder right after the date, which stays (PlanningTokenMenu.openTokenDialog).
    app->navigate({{u"view"_s, u"tasks"_s}});
    settle(800);
    dueChip = shownWhere(window->contentItem(), [](QQuickItem *item) { return item->objectName() == u"taskChip_due"; });
    if (dueChip) {
        QQuickItem *row = dueChip;
        while (row && !isA(row, "TasksRow"))
            row = row->parentItem();
        const QString path = row ? row->property("path").toString() : QString();
        const QString due = row ? row->property("due").toString() : QString();
        const QString before = path.isEmpty() ? QString() : ws->readFile(path);
        tapOrClick(window, pointIn(dueChip), touch);
        QQuickItem *add = nullptr;
        check(waitFor([&] { return (add = shownNamed(window->contentItem(), u"dateDialogAdd"_s)) != nullptr; })
                      && app->currentView() == u"tasks",
              "a tap or click on a due date's chip in Tasks opens the date dialog with “+”, not the note");
        // The dialog: its popup item (under the overlay), whose QObject parent is the popup. Tapped
        // once it is open (a phone's sheet slides in).
        QQuickItem *popup = add;
        while (popup && popup->parentItem() && !isA(popup->parentItem(), "QQuickOverlay"))
            popup = popup->parentItem();
        QObject *dialog = popup ? popup->parent() : nullptr;
        waitFor([&] { return dialog && dialog->property("opened").toBool(); });
        settle(100);
        if (add)
            tapOrClick(window, pointIn(add), touch);
        QQuickItem *accept = nullptr;
        check(waitFor([&] {
                  accept = popup ? findShown(popup,
                                             [](QQuickItem *item) {
                                                 const QString text = item->property("text").toString();
                                                 return isA(item, "BButton") && (text == u"Dodaj" || text == u"Add");
                                             })
                                 : nullptr;
                  return accept != nullptr && accept->isEnabled();
              }),
              "its “+” turns “Zapisz” into “Dodaj”");
        if (accept)
            tapOrClick(window, pointIn(accept), touch);
        // The reminder on the date's day (at its time, else the default reminder time).
        const QString added = u"📅 "_s + due + u" ⏰ "_s + due.left(10) + u' ';
        check(!path.isEmpty() && !due.isEmpty() && waitFor([&] { return ws->readFile(path).contains(added); }),
              "“Dodaj” writes a reminder right after the task's due date, which stays");
        if (!path.isEmpty()) {
            // Without " ⏰ YYYY-MM-DD HH:mm" (19 UTF-16 units) after the date: the note as it was.
            QString after = ws->readFile(path);
            const qsizetype at = after.indexOf(added);
            if (at >= 0)
                after.remove(at + 3 + due.size(), 19);
            check(after == before, "only the reminder was added to the note");
        }
        if (dialog && dialog->property("visible").toBool())
            QMetaObject::invokeMethod(dialog, "close");
        restore();
    }

    // ---- Tasks: a task without a date has "Add date"; "Tomorrow" writes its due date. (Filtered:
    // the "No date" section is far down the list.)
    app->navigate({{u"view"_s, u"tasks"_s}, {u"query"_s, u"Tokarczuk"_s}});
    // The chip of the filtered row (the list filters a moment after the route).
    const auto addDateChip = [&]() -> QQuickItem * {
        QQuickItem *chip = shownWhere(window->contentItem(), [](QQuickItem *item) {
            if (item->objectName() != u"taskAddDateChip")
                return false;
            const QQuickItem *row = item;
            while (row && !isA(row, "TasksRow"))
                row = row->parentItem();
            return row && row->property("text").toString().contains(u"Tokarczuk"_s);
        });
        return chip;
    };
    QQuickItem *addDate = nullptr;
    check(waitFor([&] { return (addDate = addDateChip()) != nullptr; }),
          "a task without a date in Tasks shows “Dodaj datę”");
    settle(300);
    addDate = addDateChip();
    if (addDate) {
        QQuickItem *row = addDate;
        while (row && !isA(row, "TasksRow"))
            row = row->parentItem();
        const QString path = row ? row->property("path").toString() : QString();
        const int line = row ? row->property("line").toInt() : -1;
        const QString before = path.isEmpty() ? QString() : ws->readFile(path);
        tapOrClick(window, pointIn(addDate), touch);
        QQuickItem *tomorrow = nullptr;
        check(waitFor([&] {
                  return openMenus(window) == 1 && (tomorrow = named(window->contentItem(), u"quickDateTomorrow"_s));
              }),
              "“Dodaj datę” opens the quick date menu");
        if (tomorrow)
            tapOrClick(window, pointIn(tomorrow), touch);
        const QString dated = u"📅 "_s + app->today(1);
        check(!path.isEmpty() && waitFor([&] {
            const QStringList lines = ws->readFile(path).split(u'\n');
            return openMenus(window) == 0 && line >= 0 && line < lines.size() && lines.at(line).contains(dated);
        }),
              "“Jutro” writes the task's due date on its line");
        // Nothing else of the note changed: the line with the date taken out is the line before.
        if (!path.isEmpty()) {
            QString after = ws->readFile(path);
            after.replace(u" "_s + dated, QString());
            check(after == before, "only the task's line changed");
            ws->writeFile(path, before);
            settle(300);
        }
        restore();
    }

    // ---- The backlinks under a page: today's "Przejrzeć [[Remont mieszkania]]…" task.
    const QString remont = u"Projekty/Remont mieszkania.md"_s;
    app->openPage(remont);
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, remont);
    if (auto *list = editor ? editor->property("listView").value<QQuickItem *>() : nullptr) {
        QMetaObject::invokeMethod(list, "positionViewAtEnd");
        settle(300);
        // Below the blocks: scroll until the reference's checkbox is on screen.
        for (int i = 0; i < 20
                        && !findShown(
                                window->contentItem(),
                                [](QQuickItem *item) {
                                    return item->objectName() == u"refTaskBox"
                                           && item->property("status").toString() == u"todo";
                                });
             ++i) {
            list->setProperty("contentY", list->property("contentY").toReal() + 200);
            settle(60);
        }
    }
    box = shownWhere(window->contentItem(), [](QQuickItem *item) {
        return item->objectName() == u"refTaskBox" && item->property("status").toString() == u"todo";
    });
    check(box != nullptr, "the page's linked references show a task's checkbox");
    if (box) {
        const QString before = ws->readFile(today);
        check(openStatusMenu(box) && ws->readFile(today) == before && checked("todo"),
              "a long press or right-click on a backlink's checkbox opens the status menu (and does not toggle)");
        check(choose("deferred") && waitFor([&] {
                  return ws->readFile(today).contains(u"- [>] Przejrzeć [[Remont mieszkania]]"_s);
              }),
              "choosing “Oczekujące” on a backlink writes the status in its note");
    }
    restore();

    // ---- The calendar's agenda: a task with a date (the agenda scrolls to today first).
    app->navigate({{u"view"_s, u"calendar"_s}, {u"mode"_s, u"agenda"_s}});
    settle(600);
    // Inside the list's own area (a row half under the top bar is still "in the window").
    QQuickItem *agenda =
            shownWhere(window->contentItem(), [](QQuickItem *item) { return isA(item, "CalendarAgendaList"); });
    box = agenda ? named(agenda, u"planningTaskBox"_s) : nullptr;
    check(box != nullptr, "the agenda shows task checkboxes");
    if (box) {
        const char *target = box->property("status").toString() == u"cancelled" ? "deferred" : "cancelled";
        const int targetBefore = total(QLatin1String(target));
        const int closedBefore = total(u"closed"_s);
        check(openStatusMenu(box) && total(u"closed"_s) == closedBefore,
              "a long press or right-click on a checkbox in the agenda opens the status menu (and does not toggle)");
        check(choose(target) && waitFor([&] { return total(QLatin1String(target)) == targetBefore + 1; }),
              "choosing another status in the agenda writes it");
    }
    // The agenda follows a change made elsewhere: a task dated today written into another note
    // joins today's entries, and the day holds them all (its entries' height is their rows': it
    // once read its Repeater's counter with a bare `void`, compiled away by qmlcachegen).
    const QString chimney = u"Kominiarz.md"_s;
    ws->writeFile(chimney,
                  u"- [ ] Zadzwonić do kominiarza w sprawie przeglądu przewodów 📅 "_s + app->today(0) + u"\n"_s);
    // The planning entry a row shows (a plain map or a JS object).
    const auto entryOf = [](QQuickItem *row) {
        QVariant entry = row->property("entry");
        if (entry.canConvert<QJSValue>())
            entry = entry.value<QJSValue>().toVariant();
        return entry.toMap();
    };
    const auto entryTitle = [&entryOf](QQuickItem *row) { return entryOf(row).value(u"title"_s).toString(); };
    QQuickItem *chimneyRow =
            agenda ? shownWhere(agenda,
                                [&](QQuickItem *item) {
                                    return isA(item, "PlanningItemRow") && entryTitle(item).contains(u"kominiarza"_s);
                                })
                   : nullptr;
    QQuickItem *entries = chimneyRow ? chimneyRow->parentItem() : nullptr;
    const auto rowsHeight = [entries] {
        qreal h = 0;
        const QList<QQuickItem *> children = entries->childItems();
        for (QQuickItem *child : children) {
            if (isA(child, "PlanningItemRow"))
                h += child->height();
        }
        return h;
    };
    check(entries && waitFor([&] { return qAbs(entries->height() - rowsHeight()) < 0.5; }),
          "a task written into another note joins today's agenda, inside its day");
    ws->deletePage(chimney);
    restore();

    // ---- The agenda: tomorrow's time of a reminder repeated every day (an occurrence) has the
    //      series' menu without a snooze — that time still rings.
    const QString pills = u"Leki.md"_s;
    // Late in the day: today's time has not rung yet (no notification during the checks).
    ws->writeFile(pills, u"- Leki na ciśnienie ⏰ "_s + app->today(0) + u" 23:58 🔁 every day\n"_s);
    const auto isOccurrence = [&entryOf](QQuickItem *row) { return entryOf(row).value(u"occurrence"_s).toBool(); };
    // (Once it stays put — steadyItem(): the new note's rows come into the list, which moves the
    // ones below; a press a moment too early opened the menu of the row that was there before.)
    QPointF pillsAt;
    QQuickItem *pillsRow = agenda ? steadyItem(
                                            window,
                                            [&] {
                                                return shownWhere(agenda, [&](QQuickItem *item) {
                                                    return isA(item, "PlanningItemRow")
                                                           && entryTitle(item).contains(u"ciśnienie"_s)
                                                           && isOccurrence(item);
                                                });
                                            },
                                            &pillsAt, 5000)
                                  : nullptr;
    check(pillsRow != nullptr, "the agenda shows the next times of a repeated reminder");
    if (pillsRow) {
        if (touch)
            longPressForMenu(window, pillsAt);
        else
            mouseClick(window, pillsAt, Qt::RightButton);
        const bool opened = waitFor(
                [&] { return openMenus(window) == 1 && named(window->contentItem(), u"dateChipChange"_s) != nullptr; });
        const auto shownNow = [window](const QString &name) {
            return findShown(window->contentItem(), [&name](QQuickItem *item) { return item->objectName() == name; });
        };
        const bool series = opened && shownNow(u"dateChipAlarm"_s) && !shownNow(u"dateChipHourLater"_s)
                            && !shownNow(u"dateChipTomorrowSameTime"_s) && !shownNow(u"dateChipDayLater"_s);
        if (!series)
            std::fprintf(stderr, "selftest: the occurrence's menu: opened %d (menus %d), alarm %d, snoozes %d %d %d\n",
                         int(opened), int(openMenus(window)), int(shownNow(u"dateChipAlarm"_s) != nullptr),
                         int(shownNow(u"dateChipHourLater"_s) != nullptr),
                         int(shownNow(u"dateChipTomorrowSameTime"_s) != nullptr),
                         int(shownNow(u"dateChipDayLater"_s) != nullptr));
        check(series, "a later time of a repeated reminder in the agenda has the series' menu, without a snooze");
        closeMenus(window);
    }
    ws->deletePage(pills);
    restore();

    // ---- The agenda: a day's header is a button — a tap / click selects the day (its number on
    //      the dark disc; the side panel follows, on phones the day's sheet opens) and the list
    //      stays where it is (the model keeps its four weeks); on a desktop Down and Enter pick the
    //      next day.
    {
        QQuickItem *calendarView =
                shownWhere(window->contentItem(), [](QQuickItem *item) { return isA(item, "CalendarView"); });
        QObject *daySheet = calendarView ? calendarView->findChild<QObject *>(u"calendarDaySheet"_s) : nullptr;
        const bool sideBySide = calendarView && calendarView->property("sideBySide").toBool();
        agenda = shownWhere(window->contentItem(), [](QQuickItem *item) { return isA(item, "CalendarAgendaList"); });
        auto *model = agenda ? qobject_cast<QAbstractItemModel *>(agenda->property("calendar").value<QObject *>())
                             : nullptr;
        const QString tomorrow = app->today(1);
        // Asked of the list and its model, not of the delegates' geometry: the days are reused
        // delegates (reuseItems) and one scrolled away keeps its last place, and the reminder's
        // deletion above reaches the model after its refresh delay, rebuilding every day (each one
        // held a time of it) — on a slow machine after the header was found (CI's Windows job: the
        // tap missed the day, a stale delegate was asked whether it was selected).
        QQuickItem *list =
                agenda ? findShown(agenda, [](QQuickItem *item) { return isA(item, "QQuickListView"); }) : nullptr;
        const int agendaDateRole = model ? model->roleNames().key("date", -1) : -1;
        const int agendaItemsRole = model ? model->roleNames().key("items", -1) : -1;
        const auto rowOfDate = [&](const QString &date) {
            for (int r = 0; model && r < model->rowCount(); ++r) {
                if (model->data(model->index(r, 0), agendaDateRole).toString() == date)
                    return r;
            }
            return -1;
        };
        const auto holdsPills = [&] {
            for (int r = 0; model && r < model->rowCount(); ++r) {
                const QVariantList items = model->data(model->index(r, 0), agendaItemsRole).toList();
                for (const QVariant &item : items) {
                    QVariant entry = item;
                    if (entry.canConvert<QJSValue>())
                        entry = entry.value<QJSValue>().toVariant();
                    if (entry.toMap().value(u"title"_s).toString().contains(u"ciśnienie"_s))
                        return true;
                }
            }
            return false;
        };
        check(model && waitFor([&] { return !holdsPills(); }, 5000), "the agenda drops the reminder of a deleted page");
        settle(200);
        // Tomorrow's day at the top of the list, its header tapped where the list says it is.
        const int tomorrowRow = rowOfDate(tomorrow);
        QPointer<QQuickItem> day;
        QQuickItem *header = nullptr;
        QPointF tap;
        const auto rowAt = [list](QPointF scenePos) {
            const QPointF p = list->mapFromScene(scenePos);
            if (!QRectF(0, 0, list->width(), list->height()).contains(p))
                return -1;
            int at = -1;
            QMetaObject::invokeMethod(list, "indexAt", Q_RETURN_ARG(int, at),
                                      Q_ARG(qreal, p.x() + list->property("contentX").toReal()),
                                      Q_ARG(qreal, p.y() + list->property("contentY").toReal()));
            return at;
        };
        if (list && tomorrowRow >= 0) {
            QMetaObject::invokeMethod(list, "positionViewAtIndex", Q_ARG(int, tomorrowRow),
                                      Q_ARG(int, 0 /* ListView.Beginning */));
            waitFor([&] {
                QQuickItem *item = nullptr;
                QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, item),
                                          Q_ARG(int, tomorrowRow));
                header = item ? findShownNamed(item, u"agendaDay_"_s + tomorrow) : nullptr;
                day = item;
                if (header)
                    tap = pointIn(header, 0.4, 0.5);
                return header && rowAt(tap) == tomorrowRow;
            });
        }
        check(header && day && rowAt(tap) == tomorrowRow, "the agenda shows tomorrow's day header");
        if (header && day && model) {
            const QString start = model->property("rangeStart").toString();
            const qreal contentY = list->property("contentY").toReal();
            tapOrClick(window, tap, touch);
            const bool selected = waitFor([&] {
                return model->property("anchorDate").toString() == tomorrow && day
                       && day->property("isSelected").toBool();
            });
            if (!selected) {
                std::fprintf(stderr,
                             "selftest: the agenda's tap at (%.1f, %.1f), row %d of %d (the list says %d): anchor %s, "
                             "the day %s, contentY %.1f -> %.1f, range %s -> %s\n",
                             tap.x(), tap.y(), tomorrowRow, model->rowCount(), rowAt(tap),
                             qPrintable(model->property("anchorDate").toString()),
                             !day ? "deleted"
                             : day->property("date").toString() == tomorrow
                                     ? (day->property("isSelected").toBool() ? "selected" : "not selected")
                                     : "reused for another day",
                             contentY, list->property("contentY").toReal(), qPrintable(start),
                             qPrintable(model->property("rangeStart").toString()));
            }
            check(selected, "a tap / click on a day's header in the agenda selects the day");
            check(model->property("rangeStart").toString() == start
                          && qAbs(list->property("contentY").toReal() - contentY) < 1,
                  "the agenda stays where it is when a day is picked");
            const bool sheetOpened =
                    daySheet && (sideBySide ? daySheet->property("opened").toBool()
                                            : waitFor([&] { return daySheet->property("opened").toBool(); }, 3000));
            const bool panelShows = findShown(window->contentItem(), [&](QQuickItem *item) {
                                        return isA(item, "CalendarDayPanel")
                                               && item->property("date").toString() == tomorrow;
                                    }) != nullptr;
            check(sideBySide ? panelShows && !sheetOpened : sheetOpened,
                  "the picked day shows in the side panel (on phones in its sheet)");
            if (sheetOpened) {
                QMetaObject::invokeMethod(daySheet, "close");
                waitFor([&] { return !daySheet->property("visible").toBool(); });
            }
            if (!touch) {
                // The next day of the list, read from the model.
                const int dateRole = model->roleNames().key("date", -1);
                int row = -1;
                for (int r = 0; r < model->rowCount() && row < 0; ++r) {
                    if (model->data(model->index(r, 0), dateRole).toString() == tomorrow)
                        row = r;
                }
                const QString next = row >= 0 && row + 1 < model->rowCount()
                                             ? model->data(model->index(row + 1, 0), dateRole).toString()
                                             : QString();
                sendKey(window, Qt::Key_Down);
                sendKey(window, Qt::Key_Return);
                check(!next.isEmpty() && waitFor([&] { return model->property("anchorDate").toString() == next; }),
                      "Down and Enter in the agenda pick the next day");
            }
        }
        if (model)
            QMetaObject::invokeMethod(model, "goToday");
    }

    // ---- A day of the week view: its day panel, beside the week on wide windows and a bottom
    //      sheet (a modal dialog) on phones, where the menu opens over the sheet and the sheet
    //      stays open after the choice. The day in two days has dated tasks.
    app->navigate({{u"view"_s, u"calendar"_s}, {u"mode"_s, u"week"_s}});
    settle(600);
    // The week's finished entries (yesterday's done tasks) carry a check — a cancelled one an x —,
    // as in the month: the state is never told by colour alone.
    {
        const auto stateIcons = [window] {
            QQuickItem *grid = findShown(window->contentItem(), [](QQuickItem *i) { return isA(i, "CalendarWeekGrid"); });
            const QList<QQuickItem *> items = grid ? uidriver::allItems(grid) : QList<QQuickItem *>();
            return std::count_if(items.cbegin(), items.cend(), [](QQuickItem *i) {
                const QString name = i->property("name").toString();
                return isA(i, "BIcon") && shown(i) && (name == u"check" || name == u"x");
            });
        };
        check(waitFor([&] { return stateIcons() > 0; }), "the week grid marks a done entry with a check");
    }
    QQuickItem *calendarView =
            shownWhere(window->contentItem(), [](QQuickItem *item) { return isA(item, "CalendarView"); });
    QObject *daySheet = calendarView ? calendarView->findChild<QObject *>(u"calendarDaySheet"_s) : nullptr;
    // A day with nothing planned names what comes next ("Coming up": the next open entries with
    // their dates; the UX benchmark's round 6, `tasks`: "'Nothing planned' while items hide behind
    // '+3 more'"). The day in two days has dated tasks, so an empty day before it has some.
    if (calendarView) {
        QQuickItem *emptyPanel = nullptr;
        QString emptyDay;
        for (const int offset : {1, 0, -1, -2, -3, -4, -5}) {
            const QString date = app->today(offset);
            uidriver::callQml(calendarView, "showDay", {QVariant(date)});
            QQuickItem *panel = nullptr;
            waitFor([&] {
                panel = findShown(window->contentItem(), [&](QQuickItem *item) {
                    return isA(item, "CalendarDayPanel") && item->property("date").toString() == date;
                });
                return panel != nullptr;
            }, 2000);
            if (panel && panel->property("orderedItems").toList().isEmpty()) {
                emptyPanel = panel;
                emptyDay = date;
                break;
            }
        }
        if (emptyPanel) {
            check(waitFor([&] {
                      const QVariantList next = emptyPanel->property("upcoming").toList();
                      return !next.isEmpty() && next.constFirst().toMap().value(u"date"_s).toString() > emptyDay
                             && findShown(emptyPanel, [](QQuickItem *i) { return i->objectName() == u"dayComingUpHeader"; });
                  }),
                  qPrintable(u"a day with nothing planned (%1) lists what comes up next, with dates"_s.arg(emptyDay)));
        } else {
            std::fprintf(stderr, "selftest: no empty day near today in the sample: “Coming up” not checked\n");
        }
        if (daySheet && daySheet->property("opened").toBool()) {
            QMetaObject::invokeMethod(daySheet, "close");
            waitFor([&] { return !daySheet->property("visible").toBool(); });
        }
    }
    if (calendarView)
        uidriver::callQml(calendarView, "showDay", {QVariant(app->today(2))});
    const bool inSheet = daySheet && waitFor([&] { return daySheet->property("opened").toBool(); }, 1000);
    std::fprintf(stderr, "selftest: the calendar's day panel %s\n", inSheet ? "in a bottom sheet" : "beside the week");
    box = shownWhere(window->contentItem(), [](QQuickItem *item) {
        if (item->objectName() != u"planningTaskBox" || item->property("status").toString() != u"todo")
            return false;
        for (const QQuickItem *p = item->parentItem(); p; p = p->parentItem()) {
            if (isA(p, "CalendarDayPanel"))
                return true;
        }
        return false;
    });
    check(box != nullptr, "the calendar's day panel shows an open task's checkbox");
    // The day panel's checkboxes of a status.
    const auto panelBoxes = [window](const QString &status) {
        int n = 0;
        std::function<void(QQuickItem *, bool)> visit = [&](QQuickItem *item, bool inPanel) {
            if (!item->isVisible())
                return;
            inPanel = inPanel || isA(item, "CalendarDayPanel");
            if (inPanel && item->objectName() == u"planningTaskBox" && item->property("status").toString() == status)
                ++n;
            const QList<QQuickItem *> children = item->childItems();
            for (QQuickItem *child : children)
                visit(child, inPanel);
        };
        visit(window->contentItem(), false);
        return n;
    };
    const int panelDoingBefore = panelBoxes(u"doing"_s);
    if (box) {
        const int doingBefore = total(u"doing"_s);
        const int closedBefore = total(u"closed"_s);
        check(openStatusMenu(box) && total(u"closed"_s) == closedBefore && checked("todo")
                      && (!inSheet || daySheet->property("opened").toBool()),
              "a long press or right-click on a checkbox in the day panel opens the status menu (and does not "
              "toggle)");
        check(choose("doing") && waitFor([&] { return total(u"doing"_s) == doingBefore + 1; })
                      && (!inSheet || daySheet->property("opened").toBool()),
              "choosing “W toku” in the day panel writes it, and its sheet stays open");
        // (The panel's entries follow the calendar's revision, read for real.)
        check(waitFor([&] { return panelBoxes(u"doing"_s) == panelDoingBefore + 1; }),
              "the day panel shows the status it wrote");
    }
    if (inSheet)
        QMetaObject::invokeMethod(daySheet, "close");
    restore();
    if (touch && calendarView && window->width() < 900) {
        if (daySheet)
            waitFor([&] { return !daySheet->property("visible").toBool(); });
        checkCalendarEdgeSwipe(window, calendarView, check);
    }

    // ---- A day of the journal stream: its checkbox's menu, and a "/" command typed into a block.
    app->goHome();
    QObject *day = nullptr;
    QQuickItem *dayEditor = nullptr;
    waitFor([&] {
        dayEditor = visual(window->contentItem(),
                           [&](QQuickItem *item) { return editsLoaded(item, u"journalDayEditor"_s, today); });
        day = controllerOf(dayEditor);
        return day != nullptr;
    });
    if (!day && qEnvironmentVariableIsSet("BRULION_SELFTEST_DEBUG")) {
        std::fprintf(stderr, "selftest: no day editor for %s, view %s\n", qPrintable(today),
                     qPrintable(app->currentView()));
        std::function<void(QQuickItem *, int)> dump = [&](QQuickItem *item, int depth) {
            if (item->objectName() == u"journalDayEditor") {
                const auto *c = item->property("controller").value<QObject *>();
                std::fprintf(stderr, "selftest: day editor %s loaded %d visible %d depth %d\n",
                             qPrintable(c ? c->property("path").toString() : u"-"_s),
                             c && c->property("loaded").toBool(), item->isVisible(), depth);
            }
            const QList<QQuickItem *> children = item->childItems();
            for (QQuickItem *child : children)
                dump(child, depth + 1);
        };
        dump(window->contentItem(), 0);
    }
    check(day != nullptr, "today's journal day is shown with its editor");
    if (!day) {
        restore();
        app->goHome();
        return;
    }
    const auto saved = [&] {
        bool ok = false;
        QMetaObject::invokeMethod(day, "save", qReturnArg(ok));
        return ws->readFile(today);
    };
    box = named(dayEditor, u"taskBox"_s);
    check(box != nullptr, "today's task has its checkbox");
    if (box) {
        const QString before = saved();
        check(openStatusMenu(box) && saved() == before && checked("todo"),
              "a long press or right-click on a journal task's checkbox opens the status menu (and does not toggle)");
        check(choose("doing") && waitFor([&] { return saved().contains(u"- [/] Przejrzeć [[Remont mieszkania]]"_s); }),
              "choosing “W toku” in a journal day writes the status");
    }
    const QStringList lines = ws->readFile(today).split(u'\n');
    qsizetype ideaLine = -1;
    for (qsizetype i = 0; i < lines.size() && ideaLine < 0; ++i) {
        if (lines.at(i).startsWith(u"- Pomysł na obiad"_s))
            ideaLine = i;
    }
    int row = -1;
    QMetaObject::invokeMethod(day, "rowOfLine", qReturnArg(row), int(ideaLine));
    check(row >= 0, "today's journal has its dinner idea");
    if (row >= 0) {
        uidriver::callQml(dayEditor, "startEditing", {QVariant(row), QVariant(-1)});
        const bool editing = waitFor([&] {
            const QQuickItem *f = window->activeFocusItem();
            return day->property("editingRow").toInt() == row && f
                   && QByteArray(f->metaObject()->className()).contains("InlineEditor");
        });
        typeChars(window, u" /zrobione"_s);
        check(editing && waitFor([&] { return dayEditor->property("suggestionsOpen").toBool(); }),
              "“/zrobione” typed into a journal day opens the commands");
        sendKey(window, Qt::Key_Return);
        check(waitFor([&] { return saved().contains(u"\n- [x] Pomysł na obiad"_s) && saved().contains(u"✅"_s); })
                      && !saved().contains(u"/zrobione"_s),
              "the command completes the journal's block, its text gone");
        QMetaObject::invokeMethod(day, "stopEditing");
    }
    restore();
    app->goHome();
}

/// 5c. The event log ("Event log") and the details of a sync run, with real taps / clicks:
///     lines logged anywhere reach the page (a secret never does), the search ignores diacritics,
///     an area chip filters, the detailed mode switches the Logger; the sync center's history
///     opens a run's details, whose "Show in the event log" opens the page at the run's time.
/// 3d. Tags name pages (docs/SYNTAX.md §3), with real input: a tap / click on a #tag in a journal
///     day opens the page the tag names — one not written yet opens empty, with the tagged blocks
///     among its references and, at every width, the tag overview's “#” among the page actions
///     and “Tasks with this tag” in the page menu (opening Tasks filtered by the tag), no row of
///     buttons under the title, a tag's sub-tags as chips there; ready to type on a desktop, waiting for a tap on a touch screen — and back returns; in Tasks a click
///     on a tag filters the list while a Ctrl+click (desktop) or a long press (--touch) opens the
///     tag's page; a row of the tag list opens the tag's page, its trailing button the overview,
///     whose "Create page" opens the page not written yet; the sidebar's rename dialog counts
///     the links and tags it rewrites, and a "/" in it moves a page (renamed too: the toast says
///     both).
void checkTagLinks(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const auto view = [app] { return app->currentView(); };
    const auto routePath = [app] { return app->currentRoute().value(u"path"_s).toString(); };
    const QString tagPage = u"pomysł.md"_s; // #pomysł: the sample notebook has no such page
    const auto onScreenText = [window](const QString &needle) {
        QQuickItem *text = nullptr;
        waitFor([&] { return (text = renderedTextContaining(window->contentItem(), needle)) != nullptr; });
        return text;
    };

    // ---- A tag in today's journal.
    app->goHome();
    settle(300);
    QQuickItem *idea = onScreenText(u"Pomysł na obiad"_s);
    const QPointF tag = idea ? linkPoint(idea, u"tag:"_s) : QPointF(-1, -1);
    check(tag.x() >= 0, "today's journal shows the #pomysł tag as a link");
    if (tag.x() >= 0) {
        tapOrClick(window, tag, touch);
        check(waitFor([&] { return view() == u"page" && routePath() == tagPage; }),
              "a tap or click on a #tag opens the page the tag names");
        QObject *refs = window->findChild<QObject *>(u"pageReferences"_s);
        check(refs && waitFor([&] { return refs->property("linkedCount").toInt() >= 2; }),
              "the tag's page, not written yet, lists the tagged blocks among its references");
        // (The editor's header is a list's: in the visual tree only.)
        check(waitFor([&] {
                  return findShown(window->contentItem(),
                                   [](QQuickItem *item) { return item->objectName() == u"pageTagOverview"; })
                         != nullptr;
              }),
              "the page header offers the tag overview (a “#” among the page actions)");
        // At every width: no row of two buttons under the title — "Tasks with this tag" is in the
        // page menu, and opens Tasks filtered by the tag.
        {
            check(!findShown(window->contentItem(),
                             [](QQuickItem *item) { return item->objectName() == u"pageTagStrip"; }),
                  "the page header has no strip row of buttons");
            QQuickItem *menuButton = nullptr;
            waitFor([&] {
                QQuickItem *header = findShown(window->contentItem(), [&](QQuickItem *item) {
                    return isA(item, "ContentPageHeader") && item->property("path").toString() == tagPage;
                });
                menuButton = header ? header->property("menuAnchor").value<QQuickItem *>() : nullptr;
                return menuButton && menuButton->isVisible();
            });
            if (menuButton)
                tapOrClick(window, pointIn(menuButton), touch);
            QQuickItem *tagTasks = nullptr;
            check(waitFor([&] {
                      tagTasks = findShown(window->contentItem(),
                                           [](QQuickItem *item) { return item->objectName() == u"pageMenuTagTasks"; });
                      return tagTasks != nullptr;
                  }),
                  "the page menu offers “Zadania z tym tagiem”");
            if (tagTasks) {
                tapOrClick(window, pointIn(tagTasks), touch);
                check(waitFor([&] {
                          return view() == u"tasks"
                                 && app->currentRoute().value(u"query"_s).toString() == u"tag:pomysł";
                      }),
                      "the page menu's “Zadania z tym tagiem” opens Tasks filtered by the tag");
                app->back();
                waitFor([&] { return view() == u"page" && routePath() == tagPage; });
            } else {
                closeMenus(window);
            }
        }
        // Not written yet: on a desktop it opens ready to type; on a touch screen it waits for a tap
        // (the keyboard would cover the tagged blocks it lists), which starts typing.
        QObject *tagController = controllerOf(waitLoadedEditor(window->contentItem(), u"pageEditor"_s, tagPage));
        check(tagController != nullptr, "the tag's page is in the editor");
        if (tagController) {
            settle(200);
            const int editing = tagController->property("editingRow").toInt();
            if (touch) {
                check(editing < 0, "on a touch screen the tag's page, not written yet, does not start typing");
                const QString startText = QCoreApplication::translate("ContentPageHeader", "Start writing");
                QQuickItem *start = findShown(window->contentItem(), [&](QQuickItem *item) {
                    return isA(item, "BButton") && item->property("text").toString() == startText;
                });
                if (start)
                    tapOrClick(window, start->mapToScene(QPointF(start->width() / 2, start->height() / 2)), true);
                check(start && waitFor([&] { return tagController->property("editingRow").toInt() >= 0; }),
                      "a tap on its “Zacznij pisać” starts typing");
            } else {
                check(editing >= 0, "on a desktop the tag's page, not written yet, opens ready to type");
            }
            QMetaObject::invokeMethod(tagController, "stopEditing");
        }
        check(!app->workspace()->exists(tagPage), "looking at a tag's page does not create it");
        check(app->back() && view() == u"journals", "back returns from the tag's page");
    }

    // ---- Tasks: a click filters by the tag, Ctrl+click opens its page, a long press its menu.
    app->navigate({{u"view"_s, u"tasks"_s}, {u"query"_s, u"zakwas"_s}});
    settle(600);
    QQuickItem *task = onScreenText(u"zakwas"_s);
    QPointF taskTag = task ? linkPoint(task, u"tag:"_s) : QPointF(-1, -1);
    check(taskTag.x() >= 0, "a task in Tasks shows its #zakupy tag as a link");
    if (taskTag.x() >= 0) {
        tapOrClick(window, taskTag, touch);
        settle(400);
        check(view() == u"tasks", "a tap or click on a tag in Tasks filters the list (and stays there)");
        task = onScreenText(u"zakwas"_s);
        taskTag = task ? linkPoint(task, u"tag:"_s) : QPointF(-1, -1);
        if (qEnvironmentVariableIsSet("BRULION_SELFTEST_DEBUG"))
            std::fprintf(stderr, "selftest: tag of a task at %.0f,%.0f in \"%s\"\n", taskTag.x(), taskTag.y(),
                         task ? qPrintable(task->property("text").toString().left(200)) : "");
        if (touch) {
            // A long press: the tag's menu (LinkMenu), "Filter by tag" first; its "Open tag page".
            longPressForMenu(window, taskTag);
            check(waitFor([&] { return openMenus(window) == 1; }), "a long press on a tag in Tasks opens its menu");
            const auto menuItem = [window](const QString &name) { return findShownNamed(window->contentItem(), name); };
            QQuickItem *filter = menuItem(u"linkMenuFilter"_s);
            check(filter != nullptr, "the tag's menu offers “Filtruj po tagu”");
            QQuickItem *open = menuItem(u"linkMenuOpen"_s);
            if (open)
                tapOrClick(window, pointIn(open), true);
        } else {
            mouseClick(window, taskTag, Qt::LeftButton, Qt::ControlModifier);
        }
        const bool opened =
                taskTag.x() >= 0 && waitFor([&] { return view() == u"page" && routePath() == u"zakupy.md"; });
        if (!opened)
            std::fprintf(stderr, "selftest: after the gesture on the tag: %s %s\n", qPrintable(view()),
                         qPrintable(routePath()));
        check(opened, touch ? "the tag menu's “Otwórz stronę tagu” in Tasks opens the tag's page"
                            : "a Ctrl+click on a tag in Tasks opens the tag's page");
        check(waitFor([&] { return openMenus(window) == 0; }), "no menu is left open on the tag's page");
        closeMenus(window);
    }

    // ---- The tag list: a row opens the tag's page, its trailing button the tag overview.
    app->navigate({{u"view"_s, u"tags"_s}});
    settle(400);
    const auto tagRow = [window] {
        QQuickItem *row = nullptr;
        waitFor([&] {
            row = findShown(window->contentItem(), [](QQuickItem *item) {
                return isA(item, "BListItem") && item->property("text").toString() == u"pomysł";
            });
            return row != nullptr;
        });
        return row;
    };
    QQuickItem *row = tagRow();
    check(row != nullptr, "the tag list shows #pomysł");
    if (row) {
        tapOrClick(window, pointIn(row, 0.3), touch);
        check(waitFor([&] { return view() == u"page" && routePath() == tagPage; }),
              "a row of the tag list opens the tag's page");
        app->back();
        settle(300);
        row = tagRow();
        QQuickItem *overview =
                row ? findShown(row, [](QQuickItem *item) { return item->objectName() == u"tagOverviewButton"; })
                    : nullptr;
        check(overview != nullptr, "a row of the tag list has a tag overview button");
        if (overview) {
            tapOrClick(window, pointIn(overview), touch);
            check(waitFor([&] {
                      return view() == u"tag" && app->currentRoute().value(u"tag"_s).toString() == u"pomysł";
                  }),
                  "the row's tag overview button opens the tag overview");
            QQuickItem *pageButton = nullptr;
            check(waitFor([&] {
                      pageButton = findShown(window->contentItem(),
                                             [](QQuickItem *item) { return item->objectName() == u"tagPageButton"; });
                      return pageButton != nullptr;
                  }) && !pageButton->property("pageExists").toBool()
                          && pageButton->property("iconName").toString() == u"plus",
                  "the tag overview offers to create the tag's page, not written yet");
            if (pageButton) {
                tapOrClick(window, pointIn(pageButton), touch);
                check(waitFor([&] { return view() == u"page" && routePath() == tagPage; })
                              && !app->workspace()->exists(tagPage),
                      "the tag overview's page button opens the tag's page (still not created)");
            }
        }
    }

    // ---- A page renamed (in its header) to a tag in use gets the tag overview's “#” with the rename;
    //      renamed again — the tags naming it rewritten in other notes — it keeps it.
    {
        const QString draft = u"Szkic pomysłów.md"_s;
        app->workspace()->writeFile(draft, u"- szkic\n"_s);
        app->openPage(draft);
        // The tag's "#" among the page actions.
        const auto strip = [window] { return findShownNamed(window->contentItem(), u"pageTagOverview"_s); };
        const auto headerOf = [&](const QString &path) {
            QQuickItem *found = nullptr;
            waitFor([&] {
                QQuickItem *editor = findShown(window->contentItem(), [&](QQuickItem *item) {
                    return editsLoaded(item, u"pageEditor"_s, path);
                });
                found = editor ? findShown(editor, [](QQuickItem *item) { return isA(item, "ContentPageHeader"); })
                               : nullptr;
                return found != nullptr;
            });
            return found;
        };
        // The title edited in place (ContentPageHeader.renameRequested), confirmed when it asks.
        const auto renameInHeader = [&](QQuickItem *header, const QString &title) {
            if (!header)
                return;
            QMetaObject::invokeMethod(header, "renameRequested", Q_ARG(QString, title));
            for (QObject *dialog : window->findChildren<QObject *>(u"pageRenameDialog"_s)) {
                if (dialog->property("visible").toBool())
                    QMetaObject::invokeMethod(dialog, "tryAccept");
            }
        };
        QQuickItem *header = headerOf(draft);
        check(header && !strip(), "a page no tag names has no tag overview “#”");
        renameInHeader(header, u"pomysł"_s);
        check(strip() != nullptr && app->workspace()->exists(tagPage),
              "renamed to a tag in use, the page has the tag overview's “#” at once");
        renameInHeader(headerOf(tagPage), u"Pomysły kuchenne"_s);
        const QString renamed = u"Pomysły kuchenne.md"_s;
        // (No waiting: the rename is done when the call returns. The strip used to come only with
        // some later change — its binding had lost its dependency on Workspace.revision.)
        check(app->workspace()->exists(renamed) && strip() != nullptr && !app->workspace()->exists(tagPage),
              "renamed again, the tags naming it rewritten in other notes after it moved: the “#” stays");
        app->workspace()->deletePage(app->workspace()->exists(renamed) ? renamed : draft);
        app->goHome();
        settle(200);
    }

    // ---- A tag with sub-tags (#projekt/dom in the sample notebook): its page shows them as chips
    //      under the title, at every width, beside the header's "#".
    {
        app->openTag(u"projekt"_s);
        QQuickItem *subTags = nullptr;
        check(waitFor([&] {
                  subTags = findShown(window->contentItem(),
                                      [](QQuickItem *item) { return item->objectName() == u"pageSubTags"; });
                  return subTags && findShown(subTags, [](QQuickItem *item) {
                             return isA(item, "BChip") && item->property("text").toString().startsWith(u"#projekt/dom"_s);
                         }) != nullptr;
              }) && findShown(window->contentItem(),
                              [](QQuickItem *item) { return item->objectName() == u"pageTagOverview"; }),
              "a tag's page shows its sub-tags as chips under the title, and the tag overview's “#”");
        app->goHome();
        settle(200);
    }

    // ---- Renaming from the sidebar says how many links and tags change. The dialog is made the
    // first time it opens (docs/PERFORMANCE.md "L10"): a view's request opens it.
    check(window->findChild<QObject *>(u"shellRename"_s) == nullptr, "the rename dialog is not made before it opens");
    app->requestItemAction(u"rename"_s, u"Witaj w Brulionie.md"_s);
    QObject *rename = window->findChild<QObject *>(u"shellRename"_s);
    check(rename != nullptr, "a rename request makes the shell's rename dialog");
    if (rename) {
        const int changes = rename->property("changes").toInt();
        check(waitFor([&] { return rename->property("opened").toBool(); }) && changes > 0
                      && rename->property("subtitle").toString().contains(QString::number(changes)),
              "the sidebar's rename dialog counts the links and tags naming the page");
        // A name taken by another page: said at the field (a moment after typing), Rename
        // disabled; the subtitle still says what a rename changes.
        const QString impact = rename->property("subtitle").toString();
        QQuickItem *nameField = nullptr;
        waitFor([&] {
            nameField = findShown(window->contentItem(),
                                  [](QQuickItem *item) { return item->objectName() == u"renameField"; });
            return nameField != nullptr;
        });
        if (nameField)
            nameField->setProperty("text", u"Przepisy"_s);
        const QString taken = QCoreApplication::translate("brulion::shell::Workspace",
                                                          "A page named “%1” already exists here.")
                                      .arg(u"Przepisy"_s);
        check(nameField && waitFor([&] { return nameField->property("errorText").toString() == taken; })
                      && !rename->property("acceptEnabled").toBool() && rename->property("subtitle").toString() == impact,
              "a taken name in the rename dialog is said at the field (Rename disabled), not in the subtitle");
        QMetaObject::invokeMethod(rename, "close");
        waitFor([&] { return !rename->property("opened").toBool(); });
        // A "/" moves the page, here renamed too: the toast names the folder and the new name.
        const QString probe = u"Próba przenosin.md"_s;
        app->workspace()->writeFile(probe, u"- żółw\n"_s);
        const ToastSpy toasts(app);
        uidriver::callQml(rename, "openFor", {probe, false});
        QQuickItem *field = nullptr;
        waitFor([&] {
            field = findShown(window->contentItem(),
                              [](QQuickItem *item) { return item->objectName() == u"renameField"; });
            return field != nullptr;
        });
        if (field) {
            field->setProperty("text", u"Projekty/Próba po zmianie"_s);
            QMetaObject::invokeMethod(rename, "tryAccept");
        }
        const QString expected = QCoreApplication::translate("ShellMoveWords", "Moved to “%1” as “%2”")
                                         .arg(u"Projekty"_s, u"Próba po zmianie"_s);
        const bool moved = field && waitFor([&] { return toasts.text == expected; });
        if (!moved)
            std::fprintf(stderr, "selftest: the move's toast: %s\n", qPrintable(toasts.text));
        check(moved && app->workspace()->exists(u"Projekty/Próba po zmianie.md"_s),
              "a “/” in the rename dialog moves the page, renamed too: the toast names the folder and the new name");
        app->workspace()->deletePage(app->workspace()->exists(probe) ? probe : u"Projekty/Próba po zmianie.md"_s);
    }
    app->goHome();
    settle(200);
}

void checkLogsAndSyncDetails(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    using brulion::logging::Logger;
    Logger *logger = Logger::instance();
    check(logger != nullptr, "the event log is installed");
    if (!logger)
        return;
    const QString secret = u"Selftest-Sekret-987"_s;
    brulion::logging::addSecret(secret);
    qCInfo(brulion::logging::lcSync).noquote() << u"#98 selftest: Zażółć gęślą jaźń"_s;
    qCWarning(brulion::logging::lcNet).noquote()
            << u"#98 selftest: PUT https://jan:%1@chmura.invalid/x.md failed"_s.arg(secret);
    logger->flush();

    app->navigate({{u"view"_s, u"logs"_s}});
    const auto shownNamed = [window](const QString &name) { return findShownNamed(window->contentItem(), name); };
    QQuickItem *list = nullptr;
    check(waitFor([&] { return (list = shownNamed(u"logsList"_s)) && list->property("count").toInt() > 0; }, 5000),
          "the event log page lists entries");
    if (!list)
        return;
    auto *model = list->property("model").value<QObject *>();
    const auto visible = [model] {
        QString text;
        if (model)
            QMetaObject::invokeMethod(model, "visibleText", qReturnArg(text));
        return text;
    };
    check(waitFor([&] { return visible().contains(u"#98 selftest: Zażółć gęślą jaźń"_s); }),
          "a line logged by the sync reaches the page");
    check(!visible().contains(secret) && visible().contains(u"https://***@chmura.invalid/x.md"_s),
          "the page shows the line without the secret");

    // The search ignores letter case and diacritics.
    if (QQuickItem *search = shownNamed(u"logsSearch"_s)) {
        tapOrClick(window, pointIn(search), touch);
        settle(50);
        typeChars(window, u"ZAZOLC"_s);
        check(waitFor([&] { return model && model->property("count").toInt() == 1; }),
              "searching \"ZAZOLC\" finds the line with \"Zażółć\"");
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return model && model->property("search").toString().isEmpty(); }),
              "Escape clears the search");
    } else {
        check(false, "the search field is on screen");
    }

    // An area chip filters; "Everything" shows all again.
    if (QQuickItem *chip = shownNamed(u"logsGroup-net"_s)) {
        tapOrClick(window, pointIn(chip), touch);
        check(waitFor([&] { return model && model->property("group").toString() == u"net"_s; }),
              "the Network chip filters the list");
        check(!visible().contains(u"Zażółć gęślą jaźń"_s) && visible().contains(u"#98 selftest: PUT"_s),
              "only network lines are left");
        if (QQuickItem *all = shownNamed(u"logsGroup-all"_s))
            tapOrClick(window, pointIn(all), touch);
        check(waitFor([&] { return model && model->property("group").toString().isEmpty(); }),
              "Everything shows all lines");
    } else {
        check(false, "the area chips are on screen");
    }

    // The detailed mode (at the end of the list).
    QMetaObject::invokeMethod(list, "positionViewAtEnd");
    settle(150);
    if (QQuickItem *detailed = shownNamed(u"logsDetailed"_s)) {
        tapOrClick(window, pointIn(detailed, 0.9, 0.5), touch);
        check(waitFor([&] { return logger->verbosity() == brulion::logging::Verbosity::Detailed; }),
              "the switch turns the detailed log on");
        check(app->settings()->value(u"diagnostics/logVerbosity"_s).toString() == u"detailed"_s,
              "the detailed log is remembered");
        tapOrClick(window, pointIn(detailed, 0.9, 0.5), touch);
        check(waitFor([&] { return logger->verbosity() == brulion::logging::Verbosity::Normal; }),
              "the switch turns it off again");
    } else {
        check(false, "the detailed-log switch is on screen at the end of the list");
    }

    // Copy (desktop button): the export header and no secret on the clipboard.
    if (QQuickItem *copy = shownNamed(u"logsCopy"_s)) {
        QGuiApplication::clipboard()->clear();
        tapOrClick(window, pointIn(copy), touch);
        const QString text = QGuiApplication::clipboard()->text();
        check(text.isEmpty() || (text.contains(u"\n----\n"_s) && !text.contains(secret)),
              "Copy puts the shown lines with the header on the clipboard, without the secret");
    }
    brulion::logging::removeSecret(secret);

    // A sync run's details from the sync center's history.
    WorkspaceSync *sync = app->workspace()->sync();
    if (!sync || !sync->syncHistory()) {
        check(false, "the sync history exists for the open notebook");
        return;
    }
    brulion::sync::SyncRunRecord run;
    run.number = 42;
    run.trigger = brulion::sync::SyncTrigger::LocalChange;
    const QDateTime now = QDateTime::currentDateTime();
    run.started = now.addSecs(-90);
    run.finished = now.addSecs(-28);
    run.durationMs = 62'000;
    run.outcome = brulion::sync::SyncOutcome::Failed;
    run.errorCode = u"timeout"_s;
    run.errorMessage =
            u"PROPFIND https://chmura.invalid/remote.php/dav/files/jan/Brulion/Dziennik/ timed out after 60 s"_s;
    run.phases = {{brulion::sync::SyncPhase::Connect, 0, 120, 0, 0},
                  {brulion::sync::SyncPhase::ListRemote, 120, 61'880, 12, 48'000}};
    sync->syncHistory()->add(run);
    app->navigate({{u"view"_s, u"sync"_s}, {u"tab"_s, u"nextcloud"_s}});
    QQuickItem *row = nullptr;
    check(waitFor([&] { return (row = shownNamed(u"syncHistoryRow"_s)) != nullptr; }, 5000),
          "the sync center lists the run in its history");
    if (!row)
        return;
    tapOrClick(window, pointIn(row), touch);
    QObject *details = nullptr;
    check(waitFor([&] {
              details = window->findChild<QObject *>(u"syncRunDetails"_s);
              return details && details->property("opened").toBool();
          }),
          "a history row opens the run's details");
    if (!details)
        return;
    check(details->property("known").toBool() && details->property("title").toString().contains(u"42"_s),
          "the details show run #42");
    QQuickItem *showLog = nullptr;
    check(waitFor([&] { return (showLog = shownNamed(u"syncDetailsShowLog"_s)) != nullptr; }),
          "the details offer the event log");
    if (showLog) {
        tapOrClick(window, pointIn(showLog), touch);
        check(waitFor([&] {
                  return app->currentView() == u"logs"_s && app->currentRoute().value(u"fromMs"_s).toLongLong() > 0;
              }),
              "\"Show in the event log\" opens the log at the run's time");
    }
}

/// 3b. Rows with a context menu, with the input people really use: a finger on phones (--touch:
///     real touch events through the window), the mouse on desktops. A tap or a left click does
///     what the row says — expands the folder, opens the page, zooms into the block (on phones
///     Back then zooms out before it leaves the page) — and never opens the menu; a long press or
///     a right-click opens it. Regression (Android, the drawer):
///     the rows' right-click TapHandlers took every finger tap too (touch points carry no
///     buttons, so Qt ignores a TapHandler's acceptedButtons for them): each tap opened the modal
///     context menu, which then swallowed the release — no folder expanded, no page opened.
/// 5d. The notebook switcher next to the notebook's name (in the drawer on phones): one tap / click
/// on another notebook switches to it — a checkable menu item has toggled `checked` before
/// `triggered` runs, which once made the first click do nothing — here to the documentation (on
/// its table of contents) and back to the sample notebook.
void checkNotebookSwitcher(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const QString sample = app->workspace()->rootPath();
    const auto activate = [&](QQuickItem *item) {
        if (touch)
            touchTap(window, pointIn(item));
        else
            mouseClick(window, pointIn(item));
    };
    const auto shownItem = [window](const std::function<bool(QQuickItem *)> &pred) {
        return waitShown(window->contentItem(), pred);
    };
    const auto named = [](const QString &name) {
        return [name](QQuickItem *item) { return item->objectName() == name; };
    };
    // Opens the switcher's menu and taps / clicks the entry `pred` picks, once.
    const auto pick = [&](const std::function<bool(QQuickItem *)> &pred) {
        closeMenus(window);
        if (window->width() < 900) {
            // A fresh shell after each switch: its drawer, through its top bar's ☰.
            QQuickItem *menuButton = shownItem(named(u"topBarMenu"_s));
            if (!menuButton)
                return false;
            activate(menuButton);
        }
        QQuickItem *button = shownItem(named(u"notebookSwitch"_s));
        if (!button)
            return false;
        activate(button);
        QQuickItem *entry = shownItem(pred);
        if (!entry)
            return false;
        settle(150); // the menu's opening transition
        activate(entry);
        return true;
    };
    const auto ready = [app] { return app->status() == u"ready" && app->workspace()->ready(); };

    check(pick(named(u"notebookMenuDocs"_s)), "the notebook switcher lists the documentation");
    check(waitFor(
                  [&] {
                      return app->inDocsVault() && ready()
                             && app->currentRoute().value(u"path"_s).toString() == docsWelcomePage(app->notebooksLanguage());
                  },
                  10000),
          "one tap on the documentation opens it on its table of contents");
    const QString name = QFileInfo(sample).fileName();
    check(pick([&](QQuickItem *item) {
              return item->objectName() == u"notebookMenuRecent" && item->property("text").toString() == name;
          }),
          "the notebook switcher lists the sample notebook");
    check(waitFor([&] { return !app->inDocsVault() && ready() && app->workspace()->rootPath() == sample; }, 10000),
          "one tap on a recent notebook switches back to it");
    closeMenus(window);
}

/// 5e. The drawer's edge swipe (phones, real touch input; docs/UI.md "Window layout"): a finger
/// from the left edge opens it, a swipe to the left closes it; where the system keeps the edge for
/// its back gesture (GestureInsets, simulated here as Android's gesture navigation reports it) the
/// strip starts beyond that zone. What the strip must not take: a vertical scroll, a swipe that
/// starts farther in, a tap on what lies under it, the drag of a selection grip lying in it (no
/// strip while blocks are selected or the keyboard is up — the top bar's ☰ opens the drawer then,
/// the keyboard having taken the bottom navigation's place —; a swipe still closes it). Runs
/// on a page (Remont mieszkania) with the drawer closed and stays there, without leaving the page
/// view (the back button's check goes to another page and back, which keeps the view): a view the
/// shell leaves waits for its deferred deletion, which never comes while the self-test runs, and
/// later findChild() calls would find its items.
void checkDrawerSwipe(QQuickWindow *window, AppController *app, QObject *drawer, const Check &check)
{
    QQuickItem *shellItem = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "AppShell"); });
    if (!shellItem) {
        check(false, "the shell is on screen");
        return;
    }
    // True when it ran without an error.
    const auto run = [shellItem](const QString &js) { return evaluateIn(shellItem, js); };
    const auto opened = [drawer] { return drawer->property("opened").toBool(); };
    const auto closed = [drawer] { return !drawer->property("visible").toBool(); };
    const auto margin = [drawer] { return drawer->property("dragMargin").toReal(); };
    const qreal y = window->height() * 0.45;
    const auto swipeOpen = [&](qreal x) {
        touchDrag(window, QPointF(x, y), QPointF(window->width() * 0.6, 0));
        return waitFor(opened, 3000);
    };
    const auto swipeClose = [&] {
        const qreal w = drawer->property("width").toReal();
        touchDrag(window, QPointF(w * 0.7, y), QPointF(-w * 0.6, 0));
        return waitFor(closed, 3000);
    };

    check(margin() >= 20, "the drawer's edge strip is wide enough for a finger");
    check(swipeOpen(4), "a swipe from the left edge opens the drawer");
    check(swipeClose(), "a swipe to the left closes the drawer");
    check(swipeOpen(margin() - 6), "a swipe from the inner side of the edge strip opens the drawer");
    check(swipeClose(), "a swipe to the left closes it again");

    // Android's gesture navigation keeps 32 px of the edge for its back gesture: the strip lies
    // beyond them.
    const qreal plain = margin();
    if (run(u"GestureInsets.simulate(32, 32)"_s)) {
        check(waitFor([&] { return qAbs(margin() - (32 + plain)) <= 1; }),
              "with a system gesture zone at the edge the strip starts beyond it");
        check(swipeOpen(32 + plain / 2), "a swipe started just beyond the system's gesture zone opens the drawer");
        check(swipeClose(), "a swipe to the left closes the drawer (system gesture zone)");
        run(u"GestureInsets.simulate(-1, -1)"_s);
        check(waitFor([&] { return qAbs(margin() - plain) <= 1; }), "without the zone the strip is back at the edge");
    } else {
        check(false, "the system gesture insets can be simulated");
    }

    // A long press selects a block; the start grip of the selection lies at the left edge, in the
    // strip with a gesture-navigation zone: while blocks are selected (as while typing) there is
    // no strip, and dragging the grip is the grip's — the drawer used to take it.
    run(u"GestureInsets.simulate(32, 32)"_s);
    QQuickItem *editor = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "BlockEditor"); });
    QQuickItem *text = renderedTextContaining(window->contentItem(), u"Budżet całkowity"_s);
    QQuickItem *grip = nullptr;
    if (editor && text) {
        // Held until the selection's grips are shown (as longPressForMenu() for a menu).
        uidriver::touchHoldNow(
                window, pointIn(text, 0.3),
                [&] {
                    grip = findShown(window->contentItem(),
                                     [](QQuickItem *item) { return item->objectName() == u"selectionGripStart"; });
                    return grip != nullptr;
                },
                3000);
    }
    check(grip && editor->property("selectionMode").toBool(), "a long press on a block selects it, with grips");
    if (grip) {
        const QPointF at = grip->mapToScene(QPointF(grip->width() / 2, grip->height() / 2));
        check(at.x() < 32 + plain, "the selection's start grip lies where the edge strip is");
        check(waitFor([&] { return margin() <= 0; }), "while blocks are selected there is no edge strip");
        touchDrag(window, at, QPointF(window->width() * 0.5, 0));
        settle(400);
        check(closed(), "dragging the selection's grip at the left edge does not open the drawer");
        check(editor->property("selectionMode").toBool(), "the blocks stay selected");
        // Opened by its button (here by a call) while there is no strip, the drawer still closes
        // with a swipe on it.
        QMetaObject::invokeMethod(drawer, "open");
        check(waitFor(opened, 3000) && margin() <= 0, "the drawer opens while blocks are selected");
        check(swipeClose(), "with no edge strip (blocks selected) a swipe to the left closes the drawer");
    }
    if (editor)
        QMetaObject::invokeMethod(editor, "leaveSelectionMode");
    check(waitFor([&] { return qAbs(margin() - (32 + plain)) <= 1; }), "the selection gone, the edge strip is back");
    run(u"GestureInsets.simulate(-1, -1)"_s);

    // The on-screen keyboard up (simulated): no strip either, and no bottom navigation with its
    // Menu — the top bar's ☰ (always there) opens the drawer then, and the drawer closes with a
    // swipe.
    const auto menuButton = [window] {
        return uidriver::topmost(window, [](QQuickItem *i) { return i->objectName() == u"topBarMenu"; });
    };
    if (run(u"KeyboardInsets.simulated = 300"_s)) {
        check(waitFor([&] { return margin() <= 0; }), "while the keyboard is up there is no edge strip");
        QQuickItem *button = nullptr;
        check(waitFor([&] { return (button = menuButton()) != nullptr; }),
              "while the keyboard hides the bottom navigation the top bar still shows ☰");
        // (Laid out with the top bar's next polish: found again once it settled.)
        settle(300);
        if ((button = menuButton()))
            tapOrClick(window, pointIn(button), true);
        else
            QMetaObject::invokeMethod(drawer, "open");
        check(waitFor(opened, 3000), "☰ opens the drawer while the keyboard is up");
        check(swipeClose(), "with the keyboard up a swipe to the left closes the drawer");
        run(u"KeyboardInsets.simulated = -1"_s);
        check(waitFor([&] { return qAbs(margin() - plain) <= 1; }), "the keyboard gone, the edge strip is back");
        settle(300);
        check(menuButton() != nullptr, "the keyboard gone, ☰ stays first in the top bar");
    } else {
        check(false, "the on-screen keyboard can be simulated");
    }

    // What the strip leaves alone.
    touchDrag(window, QPointF(margin() / 2, window->height() * 0.7), QPointF(0, -260));
    settle(400);
    check(closed(), "a vertical scroll started in the edge strip does not open the drawer");
    touchDrag(window, QPointF(margin() + 60, y), QPointF(window->width() * 0.5, 0));
    settle(400);
    check(closed(), "a swipe started beyond the edge strip does not open the drawer");
    // (A sideways swipe on a block's text that ends on it is a tap there — BlockText's
    // ReleaseWithinBounds — and edits the block, which takes the strip away: end it.)
    if (editor && editor->property("toolbarMode").toString() == u"block")
        uidriver::callQml(editor, "stopEditing", {QVariant(false)});
    waitFor([&] { return margin() > 0; });
    // The top bar's first button lies in the strip — ☰: a tap there is the button's (it opens
    // the drawer), not the strip's (which opens it only with a drag).
    const QString page = app->currentRoute().value(u"path"_s).toString();
    QQuickItem *firstButton = nullptr;
    waitFor([&] { return (firstButton = menuButton()) != nullptr; });
    const QPointF inStrip = firstButton ? QPointF(margin() / 2, pointIn(firstButton).y()) : QPointF();
    if (firstButton && firstButton->contains(firstButton->mapFromScene(inStrip))) {
        touchTap(window, inStrip);
        check(waitFor(opened, 3000), "a tap in the edge strip reaches the button under it (☰ opens the drawer)");
        check(swipeClose(), "a swipe to the left closes the drawer again");
    } else {
        check(false, "the top bar's ☰ lies in the edge strip");
    }

    check(app->currentView() == u"page" && app->currentRoute().value(u"path"_s).toString() == page && closed(),
          "the page is still shown, the drawer closed");
}

/// The phone's drawer as one column, one scroll (DESIGN.md "Drawer (phone)"; UX benchmark round 5:
/// "the drawer puts a dense icon rail beside the page list"): no rail; the notebook's row with its
/// switcher; the places the bottom bar does not hold (none of the bar's views again) as rows of the
/// touch target's height with their names at Body, the groups parted by dividers, at the head of
/// the tree's own list — they scroll away with it; the foot outside the scroll, three labelled
/// buttons: Theme switches and leaves the drawer open, Sync syncs with a sync engine and opens the
/// sync center without one, Settings opens Settings; a place opens its view and closes the drawer,
/// and is the selected row the next time; the flashcards' count in crimson. Then the new look's
/// drawer leaves the pill's views (Agenci among them) out. Starts with the drawer closed and ends
/// so, back on the route it found.
void checkDrawerColumn(QQuickWindow *window, AppController *app, QObject *drawer, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    AppSettings *settings = app->settings();
    QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
    if (!theme) {
        check(false, "the Theme singleton exists");
        return;
    }
    const QVariantMap startRoute = app->currentRoute();
    const auto opened = [drawer] { return drawer->property("opened").toBool(); };
    const auto closed = [drawer] { return !drawer->property("visible").toBool(); };
    const auto named = [window](const QString &name) { return findShownNamed(window->contentItem(), name); };
    const auto open = [&] {
        if (!opened())
            QMetaObject::invokeMethod(drawer, "open");
        return waitFor(opened, 3000);
    };
    const auto close = [&] {
        QMetaObject::invokeMethod(drawer, "close");
        return waitFor(closed, 3000);
    };
    // A tap once the item stays put (the drawer slides in): the same item at the same point on two
    // looks 100 ms apart. (Not steadyItem(): the sidebar's passive layer for a row's drag, a
    // PointHandler over the whole column, is what pressTargetAt() names there, though a press
    // goes on to the row under it.)
    const auto tap = [&](const QString &name) {
        QPointer<QQuickItem> item;
        QPointF at(-1, -1);
        const bool steady = waitFor([&] {
            QQuickItem *found = named(name);
            const QPointF now = found ? pointIn(found) : QPointF(-1, -1);
            const bool still = found && found == item && now == at;
            item = found;
            at = now;
            if (!still)
                settle(100);
            return still;
        });
        if (steady)
            tapOrClick(window, at, touch);
        else
            std::fprintf(stderr, "selftest: the drawer's %s not steady at (%.1f, %.1f), the drawer %s\n", qPrintable(name),
                         at.x(), at.y(), opened() ? "open" : "closed");
        return steady;
    };
    const auto inside = [](QQuickItem *item, QQuickItem *ancestor) {
        for (QQuickItem *p = item; p; p = p->parentItem())
            if (p == ancestor)
                return true;
        return false;
    };
    const auto barViews = [&] { return settings->newLook() ? settings->navPillTabs() : settings->bottomNavTabs(); };
    const auto listedAgain = [&] {
        QStringList listed;
        for (const QString &view : barViews())
            if (named(u"sidebarNav_"_s + view) || (view == u"code" && named(u"railAgents"_s)))
                listed << view;
        return listed;
    };

    check(open(), "the drawer opens");
    QQuickItem *places = waitNamed(window->contentItem(), u"drawerPlaces"_s);
    QQuickItem *list = named(u"sidebarTree"_s);
    check(places && list, "the drawer shows its places and the page tree");
    if (!places || !list) {
        close();
        return;
    }
    check(!named(u"drawerRail"_s) && !named(u"shellRail"_s), "no rail beside the drawer's list: one column");
    check(inside(places, list), "the places are the head of the tree's list: one scroll");
    QQuickItem *notebook = named(u"notebookSwitch"_s);
    check(notebook && named(u"sidebarNotebookName"_s) && inside(named(u"sidebarNotebookName"_s), notebook)
                  && notebook->mapToScene(QPointF(0, 0)).y() < places->mapToScene(QPointF(0, 0)).y(),
          "the drawer starts with the notebook's row: its name in the switcher's button");
    const QStringList again = listedAgain();
    if (!again.isEmpty())
        std::fprintf(stderr, "selftest: the drawer lists the bottom bar's %s\n", qPrintable(again.join(u", "_s)));
    check(again.isEmpty(), "the drawer leaves out the views the bottom bar holds");

    // A view the bar does not hold: a row of the touch target's height, its name at Body.
    QString place;
    for (const QString &view : {u"tags"_s, u"graph"_s, u"calendar"_s, u"habits"_s}) {
        if (!barViews().contains(view) && !settings->sidebarHidden().contains(view)) {
            place = view;
            break;
        }
    }
    QQuickItem *row = place.isEmpty() ? nullptr : named(u"sidebarNav_"_s + place);
    check(row != nullptr, qPrintable(u"a view the bottom bar does not hold is a row of the drawer: "_s + place));
    if (row) {
        // (Touch: the touch target and 8 px of air — UX benchmark round 7: at 44 px "a dense drawer".)
        const int rowHeight = touch ? theme->property("touchTarget").toInt() + theme->property("space2").toInt()
                                    : theme->property("controlHeight").toInt();
        QQuickItem *name = findShownNamed(row, u"drawerPlaceName"_s);
        const int pixelSize = name ? name->property("font").value<QFont>().pixelSize() : 0;
        if (qAbs(row->height() - rowHeight) > 0.5 || pixelSize != theme->property("textBase").toInt())
            std::fprintf(stderr, "selftest: the drawer's row %s: %.1f px high, its name %d px\n", qPrintable(place),
                         row->height(), pixelSize);
        check(qAbs(row->height() - rowHeight) < 0.5, "a place's row is 52 px on touch (a control's with a mouse)");
        check(name && pixelSize == theme->property("textBase").toInt() && !name->property("text").toString().isEmpty(),
              "a place's name is at Body size");
        check(row->width() >= list->width() - 16, "a place's row spans the drawer's column");
        // Its icon 22 px (UX benchmark round 6: 18 px read as "small row icons").
        QQuickItem *icon = findShownNamed(row, u"drawerPlaceIcon"_s);
        check(icon && icon->property("size").toInt() >= 22, "a place's line icon is 22 px");
    }
    check(findShown(places, [](QQuickItem *item) { return item->objectName() == u"drawerPlacesDivider" && item->height() > 0; }),
          "thin dividers part the drawer's groups");
    // Behind it the drawer's own deeper scrim (UX benchmark round 7: "the drawer opens over
    // content that still peeks through").
    {
        const QColor deep = theme->property("scrimDrawer").value<QColor>();
        QQuickItem *scrim = nullptr;
        check(waitFor([&] {
                  scrim = findShownNamed(window->contentItem(), u"drawerScrim"_s);
                  return scrim && scrim->property("color").value<QColor>() == deep
                         && deep.alphaF() > theme->property("scrim").value<QColor>().alphaF();
              }),
              "the drawer dims the page with its own deeper scrim");
    }
    // The flashcards to study: a crimson count at the row's end.
    if (QQuickItem *cards = named(u"sidebarNav_flashcards"_s); cards && cards->property("count").toInt() > 0) {
        QQuickItem *count = findShownNamed(cards, u"drawerPlaceCount"_s);
        check(count && count->property("text").toString() == QString::number(cards->property("count").toInt())
                      && count->property("color").value<QColor>() == theme->property("dangerText").value<QColor>(),
              "the flashcards' row ends with their count in crimson");
    }

    // The foot: outside the scroll, under it, three labelled buttons.
    QQuickItem *foot = named(u"drawerFoot"_s);
    check(foot && !inside(foot, list)
                  && foot->mapToScene(QPointF(0, 0)).y() >= list->mapToScene(QPointF(0, list->height())).y() - 1,
          "the drawer's foot lies under the list, outside its scroll");
    for (const QString &name : {u"drawerSync"_s, u"drawerTheme"_s, u"drawerSettings"_s}) {
        QQuickItem *button = foot ? findShownNamed(foot, name) : nullptr;
        QQuickItem *label = button ? findShownNamed(button, u"drawerFootLabel"_s) : nullptr;
        check(label && !label->property("text").toString().isEmpty()
                      && label->property("font").value<QFont>().pixelSize() >= theme->property("textSm").toInt(),
              qPrintable(u"the foot's "_s + name + u" is an icon with its name at Label size"_s));
    }

    // One scroll: at the list's end the places have gone up with the tree.
    // (Where the tree is long enough to take the places out of view.)
    if (list->property("contentHeight").toReal() > list->height() + places->height() + 1) {
        QMetaObject::invokeMethod(list, "positionViewAtEnd");
        check(waitFor([&] {
                  return places->mapToScene(QPointF(0, places->height())).y() <= list->mapToScene(QPointF(0, 0)).y() + 1;
              }),
              "scrolled to the tree's end, the places have gone up with it");
        QMetaObject::invokeMethod(list, "positionViewAtBeginning");
        check(waitFor([&] { return qAbs(places->mapToScene(QPointF(0, 0)).y() - list->mapToScene(QPointF(0, 0)).y()) < 8; }),
              "back at the top, the places lead the list again");
    } else {
        // (Too short to scroll: the places still move with the list's content.)
        const qreal top = places->mapToScene(QPointF(0, 0)).y();
        const qreal contentY = list->property("contentY").toReal();
        list->setProperty("contentY", contentY + 40);
        check(waitFor([&] { return qAbs(places->mapToScene(QPointF(0, 0)).y() - (top - 40)) < 1; }),
              "the places move with the tree's list: one scroll");
        list->setProperty("contentY", contentY);
        waitFor([&] { return qAbs(places->mapToScene(QPointF(0, 0)).y() - top) < 1; });
    }

    // Theme: switched, the drawer stays open.
    const QString themeMode = settings->themeMode();
    const bool dark = theme->property("dark").toBool();
    check(tap(u"drawerTheme"_s) && waitFor([&] { return theme->property("dark").toBool() != dark; }) && opened(),
          "the foot's Theme switches light ⇄ dark, the drawer open");
    settings->setThemeMode(themeMode);
    waitFor([&] { return theme->property("dark").toBool() == dark; });

    // Sync: now with a sync engine (the drawer open), the sync center without one.
    if (!app->syncAvailable()) {
        app->setSyncAvailable(true);
        int syncs = 0;
        const QMetaObject::Connection counting =
            QObject::connect(app, &AppController::syncRequested, app, [&syncs] { ++syncs; });
        check(tap(u"drawerSync"_s) && waitFor([&] { return syncs == 1; }) && opened(),
              "the foot's sync state syncs now with a sync engine, the drawer open");
        QObject::disconnect(counting);
        app->setSyncAvailable(false);
        check(tap(u"drawerSync"_s) && waitFor([&] { return app->currentView() == u"sync" && closed(); }),
              "without a sync engine it opens the sync center and the drawer closes");
    }

    // Settings and a place: opened, the drawer closed; the next time the place is the selected row.
    check(open() && tap(u"drawerSettings"_s) && waitFor([&] { return app->currentView() == u"settings" && closed(); }),
          "the foot's Settings opens Settings and closes the drawer");
    check(open() && named(u"drawerSettings"_s) && named(u"drawerSettings"_s)->property("selected").toBool(),
          "in Settings the foot's Settings is selected");
    if (!place.isEmpty()) {
        check(tap(u"sidebarNav_"_s + place) && waitFor([&] { return app->currentView() == place && closed(); }),
              "a place's row opens its view and closes the drawer");
        QQuickItem *shownAgain = open() ? named(u"sidebarNav_"_s + place) : nullptr;
        check(shownAgain && shownAgain->property("selected").toBool(), "the place shown is the drawer's selected row");
    }

    // The new look: the pill's four views (Agenci among them) are not listed, the others are.
    if (!settings->newLook()) {
        settings->setNewLook(true);
        const bool pillLeftOut = waitFor([&] { return listedAgain().isEmpty() && named(u"sidebarNav_calendar"_s); });
        if (!pillLeftOut)
            std::fprintf(stderr, "selftest: the new look's drawer lists the pill's %s\n", qPrintable(listedAgain().join(u", "_s)));
        check(pillLeftOut, "the new look's drawer leaves the pill's views out, Agenci too, and lists Calendar");
        settings->setNewLook(false);
        check(waitFor([&] { return named(u"modeSwitch"_s) != nullptr; }), "the old look's drawer has its Code mode row again");
    }

    close();
    app->navigate(startRoute);
    waitFor([&] { return app->currentRoute().value(u"path"_s) == startRoute.value(u"path"_s); });
}

void checkRowsAndMenus(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const bool narrow = window->width() < 900;
    const auto view = [app] { return app->currentView(); };
    const auto routePath = [app] { return app->currentRoute().value(u"path"_s).toString(); };
    // A tap / a left click, and the gesture for the context menu: a long press / a right-click.
    const auto activate = [&](QQuickItem *item, qreal fx = 0.5) {
        if (!item)
            return; // the check after it fails
        if (touch)
            touchTap(window, pointIn(item, fx));
        else
            mouseClick(window, pointIn(item, fx));
    };
    const auto openMenuOn = [&](QQuickItem *item, qreal fx = 0.5) {
        if (!item)
            return;
        if (touch)
            longPressForMenu(window, pointIn(item, fx));
        else
            mouseClick(window, pointIn(item, fx), Qt::RightButton);
    };
    const auto closeMenu = [&] {
        sendKey(window, Qt::Key_Escape);
        return waitFor([&] { return openMenus(window) == 0; });
    };
    // (The visual tree: Repeater and list delegates are not in the window's QObject tree.)
    const auto findNamed = [window](const QString &name) { return findShownNamed(window->contentItem(), name); };
    const auto findType = [window](const char *type, const std::function<bool(QQuickItem *)> &pred = {}) {
        return waitShown(window->contentItem(),
                         [&](QQuickItem *item) { return isA(item, type) && (!pred || pred(item)); });
    };

    QObject *drawer = window->findChild<QObject *>(u"shellDrawer"_s);
    // The context menu of the sidebar on screen (the drawer's on phones). Not findChild() on the
    // window: a sidebar the shell dropped (narrow at start-up) waits for its deferred deletion,
    // which never comes while the self-test runs inside one event.
    QObject *treeMenu = nullptr;
    const auto drawerOpen = [drawer] { return drawer->property("opened").toBool(); };
    const auto drawerClosed = [drawer] { return !drawer->property("visible").toBool(); };
    // A row of the sidebar's page tree (the drawer's on phones), scrolled into view.
    const auto treeRow = [&](const QString &path) -> QQuickItem * {
        QQuickItem *list = findNamed(u"sidebarTree"_s);
        if (!list)
            return nullptr;
        if (auto *model = list->property("model").value<QObject *>()) {
            int row = -1;
            QMetaObject::invokeMethod(model, "indexOf", qReturnArg(row), path);
            if (row >= 0)
                QMetaObject::invokeMethod(list, "positionViewAtIndex", row, 4 /* ListView.Contain */);
        }
        settle(60);
        return findShown(list, [&](QQuickItem *item) {
            return item->property("isDir").isValid() && item->property("path").toString() == path;
        });
    };
    const auto expanded = [&](const QString &path) {
        QQuickItem *r = treeRow(path);
        return r && r->property("expanded").toBool();
    };
    const auto findTreeMenu = [&] {
        QQuickItem *sidebar = findNamed(u"sidebarTree"_s);
        while (sidebar && !isA(sidebar, "ShellSidebar"))
            sidebar = sidebar->parentItem();
        return sidebar ? sidebar->findChild<QObject *>(u"sidebarContextMenu"_s) : nullptr;
    };
    const QString folder = u"Projekty"_s;
    const QString page = u"Projekty/Remont mieszkania.md"_s;
    if (!drawer) {
        check(false, "the shell has its drawer");
        return;
    }
    const QString empty = u"Szkice"_s;
    const QString emptyText = QCoreApplication::translate("ShellSidebar", "Empty folder");
    // An empty folder opens as well and says so: a tap that showed nothing looked like a tap
    // that did not work.
    const auto checkEmptyFolder = [&] {
        activate(treeRow(empty));
        QQuickItem *r = nullptr;
        check(waitFor([&] { return (r = treeRow(empty)) && r->property("expanded").toBool(); })
                      && r->property("subtitle").toString() == emptyText && openMenus(window) == 0,
              "an empty folder opens and says it is empty");
    };
    check(!app->workspace()->createFolder(empty).isEmpty(), "an empty folder is created");
    app->goHome();
    settle(200);

    // ---- The page tree: the drawer on phones (opened from the top bar's ☰), the sidebar on
    //      desktops.
    if (narrow) {
        QQuickItem *menuButton = findNamed(u"topBarMenu"_s);
        check(menuButton != nullptr, "the top bar has ☰");
        if (!menuButton)
            return;
        activate(menuButton);
        check(waitFor(drawerOpen), "the top bar's ☰ opens the drawer");
    }
    // The tree's context menu is made the first time it opens (docs/PERFORMANCE.md "L10"): looked
    // up after the gesture that opens it.
    if (!findNamed(u"sidebarTree"_s)) {
        check(false, "the sidebar's page tree is shown");
        return;
    }
    const auto treeMenuShown = [&] { return (treeMenu = findTreeMenu()) && treeMenu->property("visible").toBool(); };
    // Polled: a delegate still being created runs its bindings a moment later.
    const auto noFingerRightClicks = [&](const char *what) {
        QStringList bad;
        const bool none = waitFor([&] { return (bad = fingerRightClickHandlers(window)).isEmpty(); }, 3000);
        if (!none)
            std::fprintf(stderr, "selftest: right-click handlers that take a finger: %s\n",
                         qPrintable(bad.join(u", "_s)));
        check(none, what);
    };
    noFingerRightClicks(narrow ? "no right-click handler in the drawer reacts to a finger"
                               : "no right-click handler in the sidebar reacts to a finger");
    QQuickItem *row = treeRow(folder);
    check(row && row->property("isDir").toBool(), "the page tree lists the folder Projekty");
    if (!row)
        return;
    if (row->property("expanded").toBool()) { // remembered from an earlier run: start collapsed
        activate(row);
        waitFor([&] { return !expanded(folder); });
    }
    if (!touch) {
        openMenuOn(treeRow(folder));
        check(waitFor(treeMenuShown) && treeMenu->property("path").toString() == folder
                      && treeMenu->property("isDir").toBool() && !expanded(folder),
              "a right-click on a folder opens its context menu (and does not expand it)");
        check(closeMenu(), "Escape closes the folder's context menu");
    }
    activate(treeRow(folder));
    check(waitFor([&] { return expanded(folder) && treeRow(page); }) && openMenus(window) == 0,
          touch ? "a tap on a folder in the drawer expands it, without a menu"
                : "a click on a folder in the sidebar expands it, without a menu");
    if (!touch) {
        openMenuOn(treeRow(page));
        check(waitFor(treeMenuShown) && treeMenu->property("path").toString() == page && view() == u"journals",
              "a right-click on a page opens its context menu (and does not open the page)");
        check(closeMenu(), "Escape closes the page's context menu");
    }
    // The keyboard (desktop): the Menu key on the focused row opens the same menu with nothing
    // highlighted, Down walks the items shown (a folder's own are hidden for a page), Escape gives
    // the focus back to the row; Down, Down reaches "Open in side panel" (wide windows) and Enter
    // opens the page there. First the pointer leaves the place where the menu opens (the item
    // under it would take the highlight).
    if (!touch && !narrow && app->sidePanelAllowed()) {
        mouseMove(window, QPointF(1, 1));
        const auto menuFromKey = [&] {
            QQuickItem *r = treeRow(page);
            if (!r)
                return false;
            r->forceActiveFocus(Qt::TabFocusReason);
            sendKey(window, Qt::Key_Menu);
            return waitFor(treeMenuShown) && treeMenu->property("path").toString() == page;
        };
        bool opened = menuFromKey();
        sendKey(window, Qt::Key_Down);
        const QString first = focusName(window);
        sendKey(window, Qt::Key_Escape);
        QQuickItem *r = nullptr;
        check(opened && first == u"treeMenuOpenTab" && waitFor([&] { return openMenus(window) == 0; })
                      && (r = treeRow(page)) && r->hasActiveFocus(),
              "the Menu key opens a page's menu in the tree, Down highlights its first item, Escape gives the "
              "focus back to the row");
        opened = menuFromKey();
        sendKey(window, Qt::Key_Down);
        sendKey(window, Qt::Key_Down);
        const QString second = focusName(window);
        sendKey(window, Qt::Key_Return);
        check(opened && second == u"treeMenuOpenSide" && waitFor([&] {
                  return openMenus(window) == 0 && app->sidePanelVisible()
                         && app->sidePanelRoute().value(u"path"_s).toString() == page;
              }),
              "in a page's menu in the tree Down, Down reaches “Open in side panel” and Enter opens the page there");
        app->clearSidePanelRoute();
        app->setSidePanelVisible(false);
    }
    activate(treeRow(page));
    check(waitFor([&] { return view() == u"page" && routePath() == page; }) && openMenus(window) == 0,
          touch ? "a tap on a page in the drawer opens it, without a menu"
                : "a click on a page in the sidebar opens it, without a menu");
    if (narrow) {
        check(waitFor(drawerClosed), "opening a page from the drawer closes it");
        // ☰ always leads the top bar; the bottom navigation holds views only (no Menu, no
        // capture: nothing there repeats the top bar). Back follows ☰ with history, but not on
        // Android, whose back key / gesture walks the same history.
        check(findNamed(u"topBarMenu"_s) != nullptr && findNamed(u"bottomNav_menu"_s) == nullptr
                      && findNamed(u"bottomNav_capture"_s) == nullptr,
              "on a phone ☰ is on the top bar and the bottom navigation has views only");
        check(findNamed(u"bottomNav_search"_s) != nullptr && findNamed(u"topBarSearch"_s) == nullptr,
              "Search is on the bottom navigation, not again on the top bar");
        // The names at Label size or more, none in faint ink (UX benchmark round 4, `phone`:
        // "10–11 px, low contrast").
        // (The old look names only the current item.)
        QObject *themeObject = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
        QQuickItem *searchTab = findNamed(u"bottomNav_search"_s);
        if (searchTab && themeObject && themeObject->property("newLook").toBool()) {
            QQuickItem *name = findShownNamed(searchTab, u"bottomNavName"_s);
            const int labelSize = themeObject ? themeObject->property("textSm").toInt() : 13;
            const QColor faint = themeObject ? themeObject->property("fgFaint").value<QColor>() : QColor();
            check(name && name->property("font").value<QFont>().pixelSize() >= labelSize
                          && name->property("color").value<QColor>() != faint,
                  "the bottom bar's names are at Label size, not in faint ink");
        }
        if (QQuickItem *topBar = findType("ShellTopBar")) {
            const bool expected = app->canGoBack() && !app->isAndroid();
            check(topBar->property("backShown").toBool() == expected && (findNamed(u"topBarBack"_s) != nullptr) == expected,
                  "the top bar's back button shows only with history and without the system's back");
        } else {
            check(false, "the top bar is shown");
        }
        // Through ☰ again: a long press opens the row's context menu.
        QQuickItem *menuButton = findNamed(u"topBarMenu"_s);
        if (!menuButton)
            return;
        activate(menuButton);
        check(waitFor(drawerOpen), "the top bar's ☰ opens the drawer again");
        checkEmptyFolder();
        if (QQuickItem *pageRow = treeRow(page)) {
            openMenuOn(pageRow);
            check(waitFor(treeMenuShown) && treeMenu->property("path").toString() == page && !drawerClosed(),
                  "a long press on a page in the drawer opens its context menu");
            check(closeMenu(), "Escape closes the context menu");
        } else {
            check(false, "the drawer still lists the page");
        }
        if (QQuickItem *folderRow = treeRow(folder)) {
            openMenuOn(folderRow);
            check(waitFor(treeMenuShown) && treeMenu->property("path").toString() == folder && expanded(folder),
                  "a long press on a folder in the drawer opens its context menu (the folder stays open)");
            check(closeMenu(), "Escape closes the folder's context menu");
        }
        sendKey(window, Qt::Key_Escape);
        check(waitFor(drawerClosed) && view() == u"page", "Escape closes the drawer");
        if (touch)
            checkDrawerSwipe(window, app, drawer, check);
        checkDrawerColumn(window, app, drawer, check);
    } else {
        checkEmptyFolder();
    }

    // ---- "All pages": a row opens its page; the long press / right-click opens its menu.
    app->navigate({{u"view"_s, u"allPages"_s}});
    const auto pagesRow = [&] {
        QQuickItem *list = findType("AllPagesView");
        return findShown(list, [](QQuickItem *item) { return !item->property("shownTitle").toString().isEmpty(); });
    };
    if (QQuickItem *r = pagesRow()) {
        noFingerRightClicks("no right-click handler in All pages reacts to a finger");
        openMenuOn(r, 0.3);
        check(waitFor([&] { return openMenus(window) == 1; }) && view() == u"allPages",
              "a long press or right-click on a row in All pages opens its menu");
        check(closeMenu(), "Escape closes the All pages menu");
        activate(pagesRow(), 0.3);
        check(waitFor([&] { return view() == u"page"; }) && openMenus(window) == 0,
              "a tap or click on a row in All pages opens the page, without a menu");
    } else {
        check(false, "All pages lists the pages");
    }

    // ---- Tasks: a row opens the task's note; the long press / right-click opens its menu.
    app->navigate({{u"view"_s, u"tasks"_s}});
    if (QQuickItem *r = findType("TasksRow")) {
        noFingerRightClicks("no right-click handler in the tasks view reacts to a finger");
        openMenuOn(r, 0.75);
        check(waitFor([&] { return openMenus(window) == 1; }) && view() == u"tasks",
              "a long press or right-click on a task opens its menu");
        check(closeMenu(), "Escape closes the task's menu");
        // Past the double-click interval since the long press's release: a tap right after it
        // is the second click of a double click (no clicked()).
        settle(QGuiApplication::styleHints()->mouseDoubleClickInterval() + 50);
        activate(findType("TasksRow"), 0.75);
        check(waitFor([&] { return view() != u"tasks"; }) && openMenus(window) == 0,
              "a tap or click on a task opens its note, without a menu");
    } else {
        check(false, "the tasks view lists tasks");
    }

    // ---- The block editor's bullets (an outline page): a tap / click zooms into the block; the
    //      long press / right-click opens the block menu.
    app->openPage(page);
    // The controller of the editor on screen (earlier page views may still wait for their
    // deferred deletion, see treeMenu).
    QObject *controller = controllerOf(waitLoadedEditor(window->contentItem(), u"pageEditor"_s, page));
    const QString zoomName = QCoreApplication::translate("BlockDelegate", "Zoom into block");
    const auto bullet = [&] {
        return findType("QQuickItem", [&zoomName](QQuickItem *item) {
            return std::ranges::any_of(item->children(), [&zoomName](const QObject *c) {
                return c->inherits("QQuickAccessibleAttached") && c->property("name").toString() == zoomName;
            });
        });
    };
    QQuickItem *dot = controller ? bullet() : nullptr;
    check(dot != nullptr, "the outline page shows its bullets");
    if (dot) {
        noFingerRightClicks("no right-click handler in the block editor reacts to a finger");
        openMenuOn(dot);
        check(waitFor([&] { return openMenus(window) == 1; }) && controller->property("zoomBlock").toInt() < 0,
              "a long press or right-click on a bullet opens the block menu (and does not zoom)");
        // The item of a submenu is made by the menu's delegate when the menu opens; on a loaded
        // runner (the Windows release job) it can arrive after the menu itself is already open.
        check(waitShown(window->contentItem(),
                        [](QQuickItem *item) {
                            const auto *sub = item->property("subMenu").value<QObject *>();
                            return sub && sub->objectName() == u"copyLinkMenu";
                        })
                      != nullptr,
              "the block menu offers “Copy link” (links to the block)");
        check(closeMenu(), "Escape closes the block menu");
        activate(bullet());
        check(waitFor([&] { return controller->property("zoomBlock").toInt() >= 0; }) && openMenus(window) == 0,
              "a tap or click on a bullet zooms into the block, without a menu");
        if (touch) {
            // Android's Back zooms out first, one level each (to the zoomed block's parent), on
            // the page — its press and release both taken, so the history is not walked too —;
            // once the zoom is gone, Back leaves the page.
            const QVariantMap zoomedRoute = app->currentRoute();
            bool outward = true;
            for (int i = 0; i < 8 && controller->property("zoomBlock").toInt() >= 0; ++i) {
                const qsizetype crumbs = controller->property("breadcrumb").toList().size();
                int parent = -1;
                if (crumbs >= 2)
                    QMetaObject::invokeMethod(controller, "breadcrumbRow", qReturnArg(parent), int(crumbs - 2));
                const bool handled = sendKey(window, Qt::Key_Back);
                outward = outward && handled && controller->property("zoomBlock").toInt() == parent
                          && app->currentRoute() == zoomedRoute;
            }
            check(outward && controller->property("zoomBlock").toInt() < 0,
                  "Back on a zoomed block zooms out a level at a time and stays on the page");
            const bool handled = sendKey(window, Qt::Key_Back);
            check(handled && app->currentRoute() != zoomedRoute, "with the zoom gone, Back leaves the page");
        } else {
            QMetaObject::invokeMethod(controller, "zoomOut");
        }
    }
    // The block menu walked by keyboard (desktop): Down goes from item to item shown — past the
    // ones this block has not (a table's, a table cell's Row and Column submenus) — to "Zoom in",
    // and Enter zooms into the block. (An item under the pointer may be highlighted first: the
    // walk is a tail of the items shown.)
    if (dot && !touch) {
        settle(200); // (the zoom ended: the bullets laid out again)
        openMenuOn(bullet());
        const bool opened = waitFor([&] { return openMenus(window) == 1; });
        mouseMove(window, QPointF(1, 1));
        QStringList walked;
        for (int i = 0; i < 12 && opened && focusName(window) != u"blockMenuZoom"; ++i) {
            sendKey(window, Qt::Key_Down);
            walked << focusName(window);
        }
        const QStringList shownItems = {u"blockMenuCopy"_s,   u"blockMenuCut"_s,    u"blockMenuCopyText"_s,
                                        u"blockMenuQrCode"_s, u"blockMenuSelect"_s, u"blockMenuZoom"_s};
        const bool tail = !walked.isEmpty() && walked.size() <= shownItems.size()
                          && shownItems.mid(shownItems.size() - walked.size()) == walked;
        if (!tail)
            std::fprintf(stderr, "selftest: the block menu's keyboard walk: %s\n", qPrintable(walked.join(u", "_s)));
        sendKey(window, Qt::Key_Return);
        check(opened && tail
                      && waitFor([&] {
                             return controller->property("zoomBlock").toInt() >= 0 && openMenus(window) == 0;
                         }),
              "the block menu is walked with Down over the items shown only, and Enter on “Zoom in” zooms in");
        QMetaObject::invokeMethod(controller, "zoomOut");
    }
}

/// 3e. Folders, with real input: the page opened is revealed and highlighted in the tree; a row's
///     menu (the "⋯" button on touch screens, a right-click on desktops) has "Move to…", whose
///     dialog moves the page into the folder chosen; the "Pages" header's "+" menu creates a root
///     folder (named in the dialog, typed with real keys) and a deleted empty folder leaves the
///     tree; on desktops a page dragged with the mouse onto a folder moves into it, onto the
///     "Pages" header back to the root, a closed folder hovered over opens and Escape cancels
///     the drag, the target follows the rows the list scrolls under a still pointer and the
///     header scrolled out of the list is none; a collapsed "Pages" stays collapsed when another
///     page opens, "Show in tree" opens it; a "/" typed into the page header's title stays in
///     the title (the page keeps its folder); All pages lists folders as rows (a tap opens one)
///     and the top bar's breadcrumb goes back. The sample notebook is put back afterwards.
void checkFolders(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const bool narrow = window->width() < 900;
    Workspace *ws = app->workspace();
    const QString recipes = u"Przepisy.md"_s;
    const QString remont = u"Projekty/Remont mieszkania.md"_s;
    QObject *drawer = window->findChild<QObject *>(u"shellDrawer"_s);
    const auto named = [window](const QString &name) { return waitNamed(window->contentItem(), name); };
    const auto openDrawer = [&] {
        if (!narrow || !drawer || drawer->property("opened").toBool())
            return;
        QMetaObject::invokeMethod(drawer, "open");
        waitFor([&] { return drawer->property("opened").toBool(); });
        settle(200);
    };
    const auto closeDrawer = [&] {
        if (!drawer || !drawer->property("visible").toBool())
            return;
        QMetaObject::invokeMethod(drawer, "close");
        waitFor([&] { return !drawer->property("visible").toBool(); });
    };
    const auto treeList = [window]() -> QQuickItem * {
        return findShownNamed(window->contentItem(), u"sidebarTree"_s);
    };
    // The sidebar's (or the drawer's) row of `path`, scrolled into view.
    const auto treeRow = [&](const QString &path) -> QQuickItem * {
        QQuickItem *list = treeList();
        if (!list)
            return nullptr;
        if (auto *model = list->property("model").value<QObject *>()) {
            int row = -1;
            QMetaObject::invokeMethod(model, "indexOf", qReturnArg(row), path);
            if (row < 0)
                return nullptr;
            QMetaObject::invokeMethod(list, "positionViewAtIndex", row, 4 /* ListView.Contain */);
        }
        settle(60);
        return findShown(list, [&](QQuickItem *item) {
            return item->objectName() == u"treeRow" && item->property("path").toString() == path;
        });
    };
    const auto treeModel = [&]() -> QObject * {
        QQuickItem *list = treeList();
        return list ? list->property("model").value<QObject *>() : nullptr;
    };
    const auto expanded = [&](const QString &folder) {
        QObject *model = treeModel();
        bool open = false;
        if (model)
            QMetaObject::invokeMethod(model, "isExpanded", qReturnArg(open), folder);
        return open;
    };
    const auto sidebarItem = [&]() -> QQuickItem * {
        QQuickItem *sidebar = treeList();
        while (sidebar && !isA(sidebar, "ShellSidebar"))
            sidebar = sidebar->parentItem();
        return sidebar;
    };
    const auto treeMenu = [&]() -> QObject * {
        QQuickItem *sidebar = sidebarItem();
        return sidebar ? sidebar->findChild<QObject *>(u"sidebarContextMenu"_s) : nullptr;
    };
    const auto tap = [&](QQuickItem *item) {
        if (item)
            tapOrClick(window, pointIn(item), touch);
    };
    const auto restore = [&] {
        closeMenus(window);
        for (const QString &moved : {u"Projekty/Przepisy.md"_s, u"templates/Przepisy.md"_s}) {
            if (ws->exists(moved))
                ws->movePath(moved, QString());
        }
        for (const QString &folder : {u"Zażółć"_s, u"Przewijanie"_s}) {
            if (ws->exists(folder))
                ws->deletePage(folder);
        }
        if (ws->exists(u"Projekty/TCP IP.md"_s))
            ws->renamePage(u"Projekty/TCP IP.md"_s, u"Remont mieszkania"_s);
        settle(200);
    };
    // The row of `path` lies wholly in the tree's visible part, where the sidebar left it (not
    // placed by the test as treeRow() does): a row under the list's bottom edge is behind the
    // sync footer — a tap there opened the sync center (the Android emulator's --folders run).
    // A row the list shows — not one of its pooled delegates (reuseItems): those are culled, not
    // hidden, so they look shown, at the place they had when they were pooled.
    const auto liveRow = [](QQuickItem *list, QQuickItem *item) {
        QQuickItem *live = nullptr;
        QMetaObject::invokeMethod(list, "itemAtIndex", qReturnArg(live), item->property("index").toInt());
        return live == item;
    };
    const auto rowIn = [&](QQuickItem *list, const QString &path) -> QQuickItem * {
        return !list ? nullptr : findShown(list, [&](QQuickItem *item) {
            return item->objectName() == u"treeRow" && item->property("path").toString() == path && liveRow(list, item);
        });
    };
    const auto rowInView = [&](const QString &path) {
        QQuickItem *list = treeList();
        const QQuickItem *r = rowIn(list, path);
        if (!r)
            return false;
        const QRectF in = r->mapRectToItem(list, QRectF(0, 0, r->width(), r->height()));
        return in.top() >= -0.5 && in.bottom() <= list->height() + 0.5;
    };
    const auto rowPlace = [&](const QString &path) {
        QQuickItem *list = treeList();
        const QQuickItem *r = rowIn(list, path);
        const QRectF in = r ? r->mapRectToItem(list, QRectF(0, 0, r->width(), r->height())) : QRectF();
        std::fprintf(stderr, "selftest: tree row %s at %.0f-%.0f of the list's %.0f px (contentY %.0f)\n",
                     qPrintable(path), in.top(), in.bottom(), list ? list->height() : -1.0,
                     list ? list->property("contentY").toReal() : -1.0);
    };
    // A sidebar laid out at another height before it shows the row: on phones the drawer gets
    // its system-bar padding only as it opens, and a keyboard that was up goes as it opens — its
    // list ends up shorter than it was when the row was revealed. Here the window is shorter.
    const QSize fullSize = window->size();
    const auto shortWindow = [&](bool shorter) {
        window->resize(fullSize.width(), shorter ? fullSize.height() * 2 / 3 : fullSize.height());
        settle(100);
    };

    // ---- The page opened elsewhere (a link, search, the switcher) shows in the tree — in its
    //      visible part, though the drawer was closed (and the sidebar laid out at another height).
    app->goHome();
    settle(200);
    openDrawer(); // (its list at the top, as a fresh start leaves it)
    if (QQuickItem *list = treeList()) {
        QMetaObject::invokeMethod(list, "positionViewAtBeginning");
        list->setProperty("scrolledAway", false);
    }
    settle(100);
    closeDrawer();
    app->openPage(remont);
    settle(200);
    shortWindow(true);
    openDrawer();
    const bool remontInView = waitFor([&] { return rowInView(remont); });
    if (!remontInView)
        rowPlace(remont);
    check(remontInView, "the page opened is scrolled into the tree's visible part (above the sync footer)");
    shortWindow(false);
    check(waitFor([&] { return rowInView(remont); }), "and stays in view when the sidebar grows again");
    QQuickItem *row = nullptr;
    check(waitFor([&] { return (row = treeRow(remont)) && row->property("selected").toBool(); }),
          "the page opened is revealed and highlighted in the tree");

    // ---- A row's menu: the "⋯" button (touch) or a right-click; "Move to…".
    // (The menu is made the first time it opens: looked up once the gesture asked for it.)
    row = treeRow(recipes);
    QObject *menu = nullptr;
    check(row != nullptr, "the tree lists a page");
    if (!row) {
        restore();
        return;
    }
    if (touch) {
        QQuickItem *more = findShown(row, [](QQuickItem *item) { return item->objectName() == u"treeRowMore"; });
        check(more != nullptr && more->height() >= 44, "touch screens show a “⋯” button on each row (44 px)");
        tap(more);
    } else {
        mouseClick(window, pointIn(row), Qt::RightButton);
    }
    check(waitFor([&] {
              menu = treeMenu();
              return menu && menu->property("visible").toBool() && menu->property("path").toString() == recipes;
          }),
          touch ? "the row's “⋯” opens its menu" : "a right-click on a row opens its menu");
    tap(named(u"treeMenuMove"_s));
    QObject *moveDialog = window->findChild<QObject *>(u"shellMoveDialog"_s);
    check(moveDialog && waitFor([&] { return moveDialog->property("opened").toBool(); }),
          "“Przenieś do…” opens the move dialog");
    if (moveDialog && moveDialog->property("opened").toBool()) {
        QQuickItem *target = nullptr;
        waitFor([&] {
            target = findShown(window->contentItem(), [](QQuickItem *item) {
                return item->objectName() == u"moveDialogRow" && item->property("text").toString() == u"Projekty";
            });
            return target != nullptr;
        });
        tap(target);
        check(waitFor([&] { return moveDialog->property("acceptEnabled").toBool(); }),
              "choosing a folder in the move dialog shows what changes and allows moving");
        const QString moveHere = QCoreApplication::translate("ShellMoveDialog", "Move here");
        QQuickItem *accept = findShown(window->contentItem(), [&](QQuickItem *item) {
            return isA(item, "BButton") && item->property("text").toString() == moveHere;
        });
        tap(accept);
        check(waitFor([&] { return ws->exists(u"Projekty/Przepisy.md"_s) && !ws->exists(recipes); }),
              "“Przenieś tutaj” moves the page into the folder");
        check(ws->resolveLink(u"Przepisy"_s, u"Witaj w Brulionie.md"_s) == u"Projekty/Przepisy.md"_s,
              "links to the moved page still reach it");
        openDrawer();
        check(waitFor([&] { return treeRow(u"Projekty/Przepisy.md"_s) != nullptr; }),
              "the tree shows the page in its new folder");
        QMetaObject::invokeMethod(moveDialog, "close");
    }
    restore();

    // ---- A root folder from the "Pages" header's "+" menu.
    openDrawer();
    QQuickItem *header = named(u"sidebarPagesHeader"_s);
    QQuickItem *plus = header ? findShown(header, [](QQuickItem *item) { return isA(item, "BIconButton"); }) : nullptr;
    check(plus != nullptr, "the “Strony” header has its “+” button");
    tap(plus);
    QQuickItem *newFolder = named(u"pagesMenuNewFolder"_s);
    check(newFolder != nullptr, "the “+” menu offers a new folder");
    tap(newFolder);
    QObject *newPage = window->findChild<QObject *>(u"shellNewPage"_s);
    check(newPage && waitFor([&] {
              return newPage->property("opened").toBool() && newPage->property("folderMode").toBool();
          }),
          "“Nowy folder” opens the dialog for a folder at the root");
    if (newPage && newPage->property("opened").toBool()) {
        waitFor([window] {
            const QQuickItem *f = window->activeFocusItem();
            return f && f->inherits("QQuickTextInput");
        });
        // A folder that exists (typed in another case: createFolder would only show it) is said
        // at the field while typing, Create disabled.
        if (QQuickItem *field = window->activeFocusItem()) {
            field->setProperty("text", u"projekty"_s);
            const QString exists = QCoreApplication::translate("brulion::shell::Workspace",
                                                               "A folder named “%1” already exists here.")
                                           .arg(u"Projekty"_s);
            check(waitFor([&] { return field->property("errorText").toString() == exists; })
                          && !newPage->property("acceptEnabled").toBool(),
                  "a folder that exists is said at the new folder's name field, Create disabled");
            field->setProperty("text", QString());
        }
        // (The drawer, closed for the dialog, opens again with the new folder revealed while it
        // lays itself out at another height: the keyboard's room on a phone.)
        shortWindow(true);
        if (touch) {
            // A phone's keyboard still composes the word when "Create" is tapped: preedit text,
            // outside the field's text (Android's keyboards compose every word).
            composeWord(window->activeFocusItem(), u"Zażółć"_s);
            const QString create = QCoreApplication::translate("ShellNewPageDialog", "Create");
            QQuickItem *accept = findShown(window->contentItem(), [&](QQuickItem *item) {
                return isA(item, "BButton") && item->property("text").toString() == create;
            });
            check(accept && accept->isEnabled(), "a name still being composed enables “Utwórz”");
            tap(accept);
        } else {
            typeChars(window, u"Zażółć"_s);
            sendKey(window, Qt::Key_Return);
        }
        check(waitFor([&] { return ws->exists(u"Zażółć"_s); }), "the typed folder is created at the root");
        openDrawer();
        const bool folderInView = waitFor([&] { return rowInView(u"Zażółć"_s); });
        if (!folderInView)
            rowPlace(u"Zażółć"_s);
        check(folderInView, "the new folder is revealed in the tree's visible part");
        shortWindow(false);
        check(waitFor([&] { return treeRow(u"Zażółć"_s) != nullptr; }), "the new folder shows in the tree");
        // The Delete key on a focused row asks first; then an empty folder leaves the tree at once
        // (folders have no file changes).
        if (QQuickItem *folderRow = treeRow(u"Zażółć"_s)) {
            folderRow->forceActiveFocus(Qt::TabFocusReason);
            sendKey(window, Qt::Key_Delete);
        }
        const QString trashText = QCoreApplication::translate("AppShell", "Move to trash");
        QQuickItem *confirmTrash = nullptr;
        check(waitFor([&] {
                  confirmTrash = findShown(window->contentItem(), [&](QQuickItem *item) {
                      return isA(item, "BButton") && item->property("text").toString() == trashText;
                  });
                  return confirmTrash != nullptr;
              }),
              "Delete on a row of the tree asks first");
        check(ws->exists(u"Zażółć"_s), "nothing is deleted before the confirmation");
        if (confirmTrash)
            tap(confirmTrash);
        check(waitFor([&] { return treeRow(u"Zażółć"_s) == nullptr; }) && !ws->exists(u"Zażółć"_s),
              "a deleted empty folder leaves the tree");
    }
    restore();

    // ---- A click (a tap) on a row in view leaves the tree where it is, though a reveal scrolled
    //      it there: the row stays under the pointer. (Placed from its top again, the list put the
    //      clicked row at its bottom edge and the next click hit another row.)
    for (int i = 1; i <= 30; ++i)
        ws->createPage(u"Strona %1"_s.arg(i, 2, 10, QChar(u'0')), u"Przewijanie"_s);
    const QString deepest = u"Przewijanie/Strona 30.md"_s;
    // The top of the row of `path` in the tree's visible part (-1: not wholly in it).
    const auto rowTop = [&](const QString &path) -> qreal {
        QQuickItem *list = treeList();
        const QQuickItem *r = rowIn(list, path);
        if (!r)
            return -1;
        const QRectF in = r->mapRectToItem(list, QRectF(0, 0, r->width(), r->height()));
        return in.top() >= -0.5 && in.bottom() <= list->height() + 0.5 ? in.top() : -1;
    };
    app->openPage(deepest);
    settle(200);
    openDrawer();
    check(waitFor([&] { return rowInView(deepest); }), "a page deep in a long folder is revealed in the tree's view");
    // The topmost of the folder's other pages wholly in view.
    QString clicked;
    qreal clickedTop = -1;
    if (QQuickItem *list = treeList()) {
        for (QQuickItem *item : uidriver::allItems(list)) {
            const QString path = item->property("path").toString();
            if (item->objectName() != u"treeRow" || !shown(item) || !liveRow(list, item)
                || !path.startsWith(u"Przewijanie/Strona ") || path == deepest)
                continue;
            const qreal top = rowTop(path);
            if (top >= 0 && (clickedTop < 0 || top < clickedTop)) {
                clickedTop = top;
                clicked = path;
            }
        }
        check(clickedTop >= 0 && !list->property("atYBeginning").toBool(),
              "the tree is scrolled to it, other pages of the folder in view above it");
    }
    if (clickedTop >= 0) {
        tap(rowIn(treeList(), clicked));
        check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == clicked; }),
              "a click on such a row opens its page");
        settle(300);
        openDrawer(); // (the phone's drawer closed as the page opened)
        settle(100);
        const qreal after = rowTop(clicked);
        if (qAbs(after - clickedTop) > 1)
            std::fprintf(stderr, "selftest: clicked tree row %s: %.0f px from the list's top before, %.0f after\n",
                         qPrintable(clicked), clickedTop, after);
        check(qAbs(after - clickedTop) <= 1, "and the tree stays where it was: the clicked row under the pointer");
    }
    // The user's scrolling with a touchpad, a mouse wheel or the arrow keys: the list stays where
    // they left it when its geometry changes — the row revealed before is not brought back.
    if (QQuickItem *list = treeList(); !touch && list && sidebarItem()) {
        // `page` opened (revealed: kept in view), the list scrolled by `scroll`, the window resized.
        const auto staysScrolled = [&](const QString &page, const std::function<void()> &scroll) {
            if (app->currentRoute().value(u"path"_s).toString() != page) {
                app->openPage(page);
                settle(200);
            }
            const QString revealedBefore = sidebarItem()->property("revealedPath").toString();
            const qreal before = list->property("contentY").toReal();
            scroll();
            waitFor([&] { return !list->property("moving").toBool(); });
            settle(100);
            const qreal scrolled = list->property("contentY").toReal();
            const QString revealed = sidebarItem()->property("revealedPath").toString();
            const bool away = list->property("scrolledAway").toBool();
            shortWindow(true);
            shortWindow(false);
            const qreal resized = list->property("contentY").toReal();
            const bool ok = revealedBefore == page && qAbs(scrolled - before) > 1 && revealed.isEmpty()
                            && away == !list->property("atYBeginning").toBool() && qAbs(resized - scrolled) <= 1;
            if (!ok)
                std::fprintf(stderr,
                             "selftest: tree scrolled: revealed '%s', contentY %.0f -> %.0f -> %.0f after a resize, "
                             "revealed '%s', away %d\n",
                             qPrintable(revealedBefore), before, scrolled, resized, qPrintable(revealed), int(away));
            return ok;
        };
        const QPointF middle = list->mapToScene(QPointF(list->width() / 2, list->height() / 2));
        check(staysScrolled(clicked, [&] { uidriver::run(uidriver::wheel(window, middle, QPointF(0, -120))); }),
              "the tree scrolled with a touchpad stays there when the window changes");
        check(staysScrolled(deepest,
                            [&] {
                                QWheelEvent wheel(middle, window->mapToGlobal(middle), QPoint(), QPoint(0, 120),
                                                  Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
                                QCoreApplication::sendEvent(window, &wheel);
                            }),
              "the tree scrolled with a mouse wheel stays there when the window changes");
        check(staysScrolled(clicked,
                            [&] {
                                if (QQuickItem *r = rowIn(list, clicked))
                                    r->forceActiveFocus();
                                for (int i = 0; i < 8; ++i)
                                    sendKey(window, Qt::Key_Down);
                            }),
              "rows walked with the arrow keys: the tree stays where they left it when the window changes");
    }
    closeDrawer();
    app->goHome();
    restore();

    // ---- The window's sidebar hidden while its header grows (two pages starred, Favorites
    //      before the tree) shows its navigation again when it comes back, on a route with no
    //      file (nothing revealed).
    if (!narrow) {
        QQuickItem *shellItem =
                findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "AppShell"); });
        AppSettings *settings = app->settings();
        settings->setSidebarSections({u"favorites"_s, u"recent"_s, u"pages"_s});
        app->navigate({{u"view"_s, u"tasks"_s}});
        settle(200);
        QQuickItem *list = treeList();
        QQuickItem *listHeader = list ? list->property("headerItem").value<QQuickItem *>() : nullptr;
        if (list) {
            QMetaObject::invokeMethod(list, "positionViewAtBeginning");
            list->setProperty("scrolledAway", false);
        }
        settle(100);
        const qreal headerBefore = listHeader ? listHeader->height() : 0;
        if (shellItem && list && listHeader) {
            QMetaObject::invokeMethod(shellItem, "toggleSidebar");
            waitFor([&] { return !list->isVisible(); });
            ws->setFavorite(recipes, true);
            ws->setFavorite(remont, true);
            settle(200);
            QMetaObject::invokeMethod(shellItem, "toggleSidebar");
            waitFor([&] { return list->isVisible(); });
            settle(200);
        }
        const bool grew = listHeader && listHeader->height() > headerBefore;
        const bool atTop = list && list->property("atYBeginning").toBool();
        if (!atTop)
            std::fprintf(stderr, "selftest: sidebar shown again: header %.0f -> %.0f px, contentY %.0f, originY %.0f\n",
                         headerBefore, listHeader ? listHeader->height() : -1.0,
                         list ? list->property("contentY").toReal() : -1.0,
                         list ? list->property("originY").toReal() : -1.0);
        check(grew && atTop, "the sidebar shown again after its header grew shows its navigation at the top");
        ws->setFavorite(recipes, false);
        ws->setFavorite(remont, false);
        settings->setSidebarSections({});
        settle(100);
    }

    // ---- Dragging rows with the mouse (desktop): onto a folder, onto the header, cancelled.
    if (!touch) {
        if (!expanded(u"Projekty"_s))
            tap(treeRow(u"Projekty"_s));
        QQuickItem *from = treeRow(recipes);
        QQuickItem *onto = treeRow(u"Projekty"_s);
        if (from && onto)
            mouseDrag(window, pointIn(from, 0.3), pointIn(onto, 0.3));
        check(waitFor([&] { return ws->exists(u"Projekty/Przepisy.md"_s); }),
              "a page dragged onto a folder with the mouse moves into it");
        from = treeRow(u"Projekty/Przepisy.md"_s);
        header = named(u"sidebarPagesHeader"_s);
        if (from && header)
            mouseDrag(window, pointIn(from, 0.3), pointIn(header, 0.3));
        check(waitFor([&] { return ws->exists(recipes); }), "dragged onto the “Strony” header it goes to the root");
        // A closed folder hovered over opens; Escape cancels: nothing moves.
        if (expanded(u"templates"_s))
            tap(treeRow(u"templates"_s));
        waitFor([&] { return !expanded(u"templates"_s); });
        from = treeRow(recipes);
        onto = treeRow(u"templates"_s);
        if (from && onto)
            mouseDrag(window, pointIn(from, 0.3), pointIn(onto, 0.3), 900, true);
        settle(300);
        check(expanded(u"templates"_s), "a closed folder opens while a row is held over it");
        check(ws->exists(recipes) && !ws->exists(u"templates/Przepisy.md"_s), "Escape cancels the drag");
        // A plain click still opens the page (no drag).
        tap(treeRow(recipes));
        check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == recipes; }),
              "a click on a row still opens the page");
    }
    restore();

    // ---- The drop target follows the rows that scroll under a pointer held at the list's edge;
    //      the "Pages" header scrolled out above the list is no target (desktop drags, driven
    //      through the sidebar's own drag functions).
    if (!touch) {
        QQuickItem *sidebar = sidebarItem();
        QQuickItem *list = treeList();
        QObject *model = treeModel();
        for (int i = 1; i <= 40; ++i)
            ws->createFolder(u"Przewijanie/Folder %1"_s.arg(i, 2, 10, QChar(u'0')));
        if (model)
            QMetaObject::invokeMethod(model, "setExpanded", u"Przewijanie"_s, true);
        settle(200);
        auto *pagesHeader = sidebar ? sidebar->property("pagesHeader").value<QQuickItem *>() : nullptr;
        auto *content = list ? list->property("contentItem").value<QQuickItem *>() : nullptr;
        check(sidebar && list && model && pagesHeader && content && expanded(u"Przewijanie"_s),
              "the tree shows a folder of 40 subfolders to scroll through");
        if (sidebar && list && model && pagesHeader && content) {
            const auto folderAt = [&](QPointF scene) {
                const QPointF p = list->mapFromScene(scene);
                int index = -1;
                QMetaObject::invokeMethod(list, "indexAt", qReturnArg(index),
                                          p.x() + list->property("contentX").toReal(),
                                          p.y() + list->property("contentY").toReal());
                QVariantMap entry;
                if (index >= 0)
                    QMetaObject::invokeMethod(model, "get", qReturnArg(entry), index);
                const QString path = entry.value(u"path"_s).toString();
                return entry.value(u"isDir"_s).toBool() ? path : ws->folderOf(path);
            };
            QMetaObject::invokeMethod(list, "positionViewAtBeginning");
            settle(100);
            const qreal top = list->property("contentY").toReal();
            uidriver::callQml(sidebar, "beginDrag",
                              {QVariant(remont), QVariant(false), QVariant(u"Remont mieszkania"_s)});
            const QPointF still = list->mapToScene(QPointF(list->width() / 2, list->height() - 12));
            uidriver::callQml(sidebar, "dragTo", {QVariant(still)});
            const QString first = sidebar->property("dropFolder").toString();
            settle(700);
            const QString now = folderAt(still);
            std::fprintf(stderr, "selftest: drag scroll: %.0f -> %.0f px, target %s -> %s (under the pointer: %s)\n",
                         top, list->property("contentY").toReal(), qPrintable(first),
                         qPrintable(sidebar->property("dropFolder").toString()), qPrintable(now));
            check(list->property("contentY").toReal() > top + 100 && now != first
                          && sidebar->property("dropFolder").toString() == now,
                  "while the list scrolls under a still pointer the drop target follows the rows");
            // The header in view is the root; scrolled just above the list's top edge it is not.
            // (The pointer off the list's edges first, here and below: held near one, the list
            // goes on scrolling — the header at the very top is near its top edge.)
            const QPointF middle = list->mapToScene(QPointF(list->width() / 2, list->height() / 2));
            uidriver::callQml(sidebar, "dragTo", {QVariant(middle)});
            QMetaObject::invokeMethod(list, "positionViewAtBeginning");
            settle(100);
            uidriver::callQml(sidebar, "dragTo", {QVariant(pointIn(pagesHeader, 0.5))});
            const bool rootShown = sidebar->property("dropOnRoot").toBool() && sidebar->property("dropValid").toBool();
            // A moment later the ghost says what the move would rewrite.
            QQuickItem *impactLine = sidebar->findChild<QQuickItem *>(u"treeDragImpact"_s);
            check(impactLine && waitFor([&] {
                      return impactLine->isVisible() && !impactLine->property("text").toString().isEmpty()
                             && sidebar->property("dropValid").toBool();
                  }),
                  "the drag's ghost says what the move rewrites before the drop");
            uidriver::callQml(sidebar, "dragTo", {QVariant(middle)});
            const qreal headerBottom = pagesHeader->mapToItem(content, QPointF(0, pagesHeader->height())).y();
            list->setProperty("contentY", headerBottom + 4);
            settle(100);
            const QPointF above = list->mapToScene(QPointF(list->width() / 2, -10));
            const bool overHeader = pagesHeader->contains(pagesHeader->mapFromScene(above));
            uidriver::callQml(sidebar, "dragTo", {QVariant(above)});
            check(rootShown && overHeader && !sidebar->property("dropOnRoot").toBool()
                          && !sidebar->property("dropValid").toBool(),
                  "the “Strony” header is a drop target while it shows, not once scrolled out of the list");
            QMetaObject::invokeMethod(sidebar, "cancelDrag");
        }
    }
    restore();

    // ---- A collapsed "Pages" stays collapsed (the setting too) when another page opens;
    //      "Show in tree" opens it and shows the page.
    openDrawer();
    if (QQuickItem *sidebar = sidebarItem(); sidebar && (header = named(u"sidebarPagesHeader"_s))) {
        // The header scrolls with the tree, which the drag above may have left scrolled.
        if (QQuickItem *list = treeList()) {
            QMetaObject::invokeMethod(list, "positionViewAtBeginning");
            settle(100);
        }
        if (sidebar->property("pagesOpen").toBool())
            tapOrClick(window, pointIn(header, 0.15), touch);
        const bool collapsed = waitFor([&] { return !sidebar->property("pagesOpen").toBool(); })
                               && !app->settings()->value(u"ui/sidebar/pages"_s).toBool();
        if (!collapsed) {
            const QPointF at = pointIn(header, 0.15);
            const QQuickItem *list = treeList();
            std::fprintf(stderr,
                         "selftest: “Strony” header at %.0f,%.0f, visible %d, open %d, setting '%s', tree at %.0f\n",
                         at.x(), at.y(), int(header->isVisible()), int(sidebar->property("pagesOpen").toBool()),
                         qPrintable(app->settings()->value(u"ui/sidebar/pages"_s).toString()),
                         list ? list->property("contentY").toReal() : -1.0);
        }
        check(collapsed, "a tap on “Strony” collapses the section");
        app->openPage(recipes);
        settle(300);
        check(!sidebar->property("pagesOpen").toBool() && !app->settings()->value(u"ui/sidebar/pages"_s).toBool(),
              "a page opened leaves a collapsed “Strony” collapsed");
        // (On desktops the rows of the folder removed above were pooled: opened again, the tree
        // shows its own rows, not those.)
        app->requestUiAction(u"revealInTree"_s);
        check(waitFor([&] { return sidebar->property("pagesOpen").toBool() && rowInView(recipes); }),
              "“Pokaż w drzewie” scrolls the page into the tree's visible part");
        check(waitFor([&] {
                  QQuickItem *r = sidebar->property("pagesOpen").toBool() ? treeRow(recipes) : nullptr;
                  return r && r->property("selected").toBool();
              }) && app->settings()->value(u"ui/sidebar/pages"_s).toBool(),
              "“Pokaż w drzewie” opens the section and shows the page");
    } else {
        check(false, "the sidebar has its “Strony” header");
    }
    closeDrawer();

    // ---- A "/" typed into the page header's title is part of the title: the page stays in its
    //      folder ("TCP/IP" -> "Projekty/TCP IP.md"), the confirmation names the new title.
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, remont}, {u"open"_s, u"rename"_s}});
    check(waitFor([window] {
              const QQuickItem *f = window->activeFocusItem();
              return f && f->inherits("QQuickTextInput")
                     && f->property("selectedText").toString() == u"Remont mieszkania";
          }),
          "the page header's title edit starts with the title selected");
    // The selection reads as one, not as an error: no coral, its ink ≥ 4.5:1 on it (DESIGN.md
    // "Inline title"; UX benchmark round 4: solid coral "looks like an error state").
    if (const QQuickItem *f = window->activeFocusItem()) {
        QObject *themeObject = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
        // (Translucent: drawn over the page, so blended over its ground here.)
        const QColor tint = f->property("selectionColor").value<QColor>();
        const QColor ground = themeObject ? themeObject->property("bg").value<QColor>() : QColor(Qt::black);
        const double alpha = tint.alphaF();
        const QColor selection = QColor::fromRgbF(float(ground.redF() + (tint.redF() - ground.redF()) * alpha),
                                                  float(ground.greenF() + (tint.greenF() - ground.greenF()) * alpha),
                                                  float(ground.blueF() + (tint.blueF() - ground.blueF()) * alpha));
        const QColor ink = f->property("selectedTextColor").value<QColor>();
        const QColor coral = themeObject ? themeObject->property("accentSolid").value<QColor>() : QColor();
        const auto luminance = [](const QColor &c) {
            const auto channel = [](double v) { return v <= 0.03928 ? v / 12.92 : std::pow((v + 0.055) / 1.055, 2.4); };
            return 0.2126 * channel(c.redF()) + 0.7152 * channel(c.greenF()) + 0.0722 * channel(c.blueF());
        };
        const double a = luminance(selection), b = luminance(ink);
        const double ratio = (std::max(a, b) + 0.05) / (std::min(a, b) + 0.05);
        check(tint != coral && ratio >= 4.5,
              qPrintable(u"the selected title is not coral and its ink reads on it: %1 on %2, %3:1"_s
                                 .arg(ink.name(), selection.name()).arg(ratio, 0, 'f', 1)));
    }
    typeChars(window, u"TCP/IP"_s);
    sendKey(window, Qt::Key_Return);
    // (Every page view has its dialog: the one that opened.)
    QObject *confirm = nullptr;
    waitFor([&] {
        for (QObject *d : window->findChildren<QObject *>(u"pageRenameDialog"_s)) {
            if (d->property("opened").toBool())
                confirm = d;
        }
        return confirm != nullptr;
    });
    if (confirm)
        std::fprintf(stderr, "selftest: title rename asks: %s -> %s, %d link(s), %d tag(s)\n",
                     qPrintable(confirm->property("path").toString()),
                     qPrintable(confirm->property("newName").toString()), confirm->property("links").toInt(),
                     confirm->property("tags").toInt());
    check(confirm && confirm->property("newName").toString() == u"TCP IP" && confirm->property("links").toInt() > 0,
          "renaming a linked page asks first, naming the title it gets");
    if (confirm && confirm->property("opened").toBool())
        QMetaObject::invokeMethod(confirm, "tryAccept");
    check(waitFor([&] { return ws->exists(u"Projekty/TCP IP.md"_s); }) && !ws->exists(u"TCP/IP.md"_s)
                  && !ws->exists(remont),
          "a “/” in the page header's title keeps the page in its folder");
    restore();
    check(ws->exists(remont), "the renamed page gets its name back");
    closeDrawer();

    // ---- "New page in a folder…" from a page at the notebook root is offered the
    // root, as a chip.
    app->openPage(recipes);
    settle(200);
    app->requestUiAction(u"newPageDialog"_s);
    QObject *newPageDialog = window->findChild<QObject *>(u"shellNewPage"_s);
    check(newPageDialog && waitFor([&] { return newPageDialog->property("opened").toBool(); })
                  && newPageDialog->property("folderChosen").toBool()
                  && newPageDialog->property("folder").toString().isEmpty(),
          "a new page from a page at the root is offered the root (“W głównym folderze notatnika ×”)");
    if (newPageDialog) {
        QMetaObject::invokeMethod(newPageDialog, "close");
        waitFor([&] { return !newPageDialog->property("visible").toBool(); });
    }
    // ---- Ctrl+N makes the page at once (docs/REDESIGN.md "A new page"): "Untitled" in the folder
    // of the page shown, opened with its title being named — no dialog.
    app->openPage(remont);
    settle(200);
    app->requestUiAction(u"newPage"_s);
    const QString untitledFolder = paths::dirname(remont);
    QString untitled;
    check(waitFor([&] {
              untitled = app->currentRoute().value(u"path"_s).toString();
              return untitled != remont && untitled.startsWith(untitledFolder + u'/') && ws->exists(untitled);
          }) && !(newPageDialog && newPageDialog->property("visible").toBool()),
          "Ctrl+N makes “Untitled” in the folder of the page shown and opens it, no dialog");
    check(app->currentRoute().value(u"open"_s).toString() == u"rename", "the new page opens with its title to name");
    if (!untitled.isEmpty() && untitled != remont) {
        app->openPage(recipes);
        settle(200);
        ws->deleteForever(ws->deletePage(untitled));
    }

    // ---- All pages as a folder browser; the breadcrumb goes back.
    app->navigate({{u"view"_s, u"allPages"_s}});
    QQuickItem *folderRow = nullptr;
    waitFor([&] {
        folderRow = findShown(window->contentItem(), [](QQuickItem *item) {
            return item->objectName() == u"allPagesFolderRow" && item->property("text").toString() == u"Projekty";
        });
        return folderRow != nullptr;
    });
    check(folderRow != nullptr, "All pages lists the notebook's folders as rows");
    // (All pages is kept from its last visit, scrolled where it was: the folders may be above.)
    if (folderRow)
        uidriver::scrollIntoView(window, folderRow, [] { settle(50); });
    tap(folderRow);
    check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == u"Projekty"; }),
          "a folder row opens the folder in All pages");
    const QString allPages = QCoreApplication::translate("AppShell", "All pages");
    QQuickItem *bar = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "ShellTopBar"); });
    QQuickItem *crumb = bar ? findShown(bar,
                                        [&](QQuickItem *item) {
                                            return item->inherits("QQuickAbstractButton")
                                                   && item->property("text").toString() == allPages;
                                        })
                            : nullptr;
    check(crumb != nullptr, "the top bar shows a breadcrumb for a folder in All pages");
    tap(crumb);
    check(waitFor([&] {
              return app->currentView() == u"allPages" && app->currentRoute().value(u"path"_s).toString().isEmpty();
          }),
          "the breadcrumb goes back to all pages");
    restore();
    app->goHome();
    settle(200);
}

/// 5k. The path parts of a link to a page in a folder (docs/SYNTAX.md §2 "Path parts"), with real
///     input: in [[Projekty/Remont mieszkania]] a click or tap on "Projekty" (a folder of the
///     sample notebook without a page of that name) opens the folder's pages (All pages with its
///     path, the breadcrumb "Projekty"), on "Remont mieszkania" the page; the part's menu (a
///     right-click, a long press) offers "Show folder", and on the desktop its "Open in side
///     panel" shows the folder in the side panel. The note's text is never changed.
void checkLinkParts(QQuickWindow *window, AppController *app, const Check &check,
                    const std::function<QObject *(const QString &)> &controllerFor)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const QString path = u"Linki/Części ścieżki.md"_s;
    const QString content = u"- Zapytać się [[Projekty/Remont mieszkania]] o plan\n"_s;
    ws->write(path, content);
    const auto open = [&]() -> QQuickItem * {
        app->openPage(path);
        QQuickItem *text = nullptr;
        waitFor([&] {
            QObject *page = controllerFor(path);
            text = page && page->property("loaded").toBool() && app->currentRoute().value(u"path"_s).toString() == path
                           ? renderedTextContaining(window->contentItem(), u"part:1:Projekty"_s)
                           : nullptr;
            return text != nullptr;
        });
        settle(200);
        return text;
    };
    const auto routeIs = [app](const QString &view, const QString &routePath) {
        return waitFor([&] {
            return app->currentRoute().value(u"view"_s).toString() == view
                   && app->currentRoute().value(u"path"_s).toString() == routePath;
        });
    };
    QQuickItem *text = open();
    check(text != nullptr, "[[Projekty/Remont mieszkania]] is drawn with its path part as a link");
    if (!text)
        return;
    // "Projekty": the folder's pages.
    tapOrClick(window, linkPoint(text, u"part:1:Projekty"_s), touch);
    check(routeIs(u"allPages"_s, u"Projekty"_s), "a click or tap on “Projekty” opens the folder's pages");
    check(waitFor([&] {
              return findShown(window->contentItem(),
                               [](QQuickItem *item) {
                                   return item->property("text").toString() == u"Remont mieszkania"
                                          && item->isVisible();
                               })
                     != nullptr;
          }),
          "the folder's view lists its page");
    app->back();
    text = open();
    // "Remont mieszkania": the page, as before.
    if (text)
        tapOrClick(window, linkPoint(text, u"page:Projekty%2FRemont"_s), touch);
    check(text && routeIs(u"page"_s, u"Projekty/Remont mieszkania.md"_s),
          "a click or tap on “Remont mieszkania” opens the page");
    // A page reached by a link ("From …"): its context panel opens on Backlinks, Outline and Local
    // graph folded under it (UX benchmark round 4, `link-backlinks`: "a dense narrow column").
    if (!touch && app->sidePanelAllowed()) {
        app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, u"Projekty/Remont mieszkania.md"_s}, {u"from"_s, path}});
        app->setSidePanelVisible(true);
        const auto sectionOpen = [window](const QString &name) {
            QQuickItem *section = findShownNamed(window->contentItem(), name);
            return section ? (section->property("expanded").toBool() ? 1 : 0) : -1;
        };
        check(waitFor([&] {
                  return sectionOpen(u"sectionBacklinks"_s) == 1 && sectionOpen(u"sectionOutline"_s) == 0
                         && sectionOpen(u"sectionGraph"_s) == 0;
              }),
              "after following a link the context panel shows Backlinks open, Outline and Local graph folded");
        app->setSidePanelVisible(false);
        app->back();
    }
    app->back();
    text = open();
    // The part's menu.
    if (text) {
        const QPointF at = linkPoint(text, u"part:1:Projekty"_s);
        if (touch)
            longPressForMenu(window, at);
        else
            mouseClick(window, at, Qt::RightButton);
    }
    const auto menuItem = [window](const QString &name) { return findShownNamed(window->contentItem(), name); };
    check(text && waitFor([&] { return openMenus(window) == 1 && menuItem(u"linkMenuOpen"_s) != nullptr; }),
          touch ? "a long press on “Projekty” opens its menu" : "a right-click on “Projekty” opens its menu");
    QQuickItem *openItem = menuItem(u"linkMenuOpen"_s);
    check(openItem && openItem->property("text").toString() == QCoreApplication::translate("LinkMenu", "Show folder"),
          "the folder's menu says “Pokaż folder”");
    QQuickItem *side = menuItem(u"linkMenuOpenSide"_s);
    if (!touch && app->sidePanelAllowed() && side) {
        tapOrClick(window, pointIn(side), false);
        check(waitFor([&] {
                  return app->sidePanelRoute().value(u"view"_s).toString() == u"allPages"
                         && app->sidePanelRoute().value(u"path"_s).toString() == u"Projekty" && app->sidePanelVisible();
              }),
              "its “Otwórz w panelu bocznym” shows the folder's pages in the side panel");
        app->clearSidePanelRoute(); // back to the page's own panel (the later steps use it)
        app->setSidePanelVisible(false);
    }
    closeMenus(window);
    settle(200);
    check(ws->readFile(path) == content, "the note with the link is unchanged");
    app->goHome();
    settle(200);
}

/// 5g. Links to blocks and headings (docs/SYNTAX.md §2 "Copied links"), with real input: a link
///     to a block of this page whose block was moved to another page opens that page with the
///     block selected; a heading the page lacks is said (followed from the text and as a route),
///     its name as plain text in the toast even when written with tags;
///     the palette's "Copy block reference" copies the edited block's ((id)) — read back from
///     the clipboard — and says so; on the desktop a right-click on a paragraph's text opens the
///     block menu.
void checkBlockLinks(QQuickWindow *window, AppController *app, const Check &check,
                     const std::function<QObject *(const QString &)> &controllerFor)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const QString oldPage = u"Linki/Stara strona.md"_s;
    const QString newPage = u"Linki/Nowa strona.md"_s;
    ws->write(newPage, u"- Wstęp\n- Przeniesiony blok z łazienką ^przen1\n"_s);
    ws->write(oldPage, u"# Stara strona\n\nZobacz [[Stara strona#^przen1]] i [[Stara strona#Brakujący nagłówek]].\n\n"
                       u"Akapit do skopiowania.\n\nZnaczniki: [[#<b>Pogrubiony</b> nagłówek]].\n"_s);
    ToastSpy toasts(app); // (disconnects on the early returns, too)
    QString &lastToast = toasts.text;
    const auto loaded = [&](const QString &path) -> QObject * {
        QObject *page = nullptr;
        waitFor([&] {
            page = controllerFor(path);
            return page && page->property("loaded").toBool() && app->currentRoute().value(u"path"_s).toString() == path;
        });
        return page;
    };
    app->openPage(oldPage);
    QObject *page = loaded(oldPage);
    check(page != nullptr, "the page with links opens");
    if (!page)
        return;
    settle(300);
    // [[Stara strona#^przen1]]: the block lives on another page now.
    QQuickItem *text = renderedTextContaining(window->contentItem(), u"#^przen1"_s);
    const QPointF at = text ? linkPoint(text, u"#^przen1"_s) : QPointF(-1, -1);
    check(at.x() >= 0, "the page shows its link to the moved block");
    if (at.x() >= 0) {
        tapOrClick(window, at, touch);
        QObject *target = loaded(newPage);
        check(target && waitFor([&] { return target->property("selectedRow").toInt() == 1; }),
              "a link to a block moved to another page opens that page, the block selected");
        app->back();
        page = loaded(oldPage);
        settle(300);
    }
    // [[Stara strona#Brakujący nagłówek]]: said, not opened.
    const QString missing =
            QCoreApplication::translate("BlockEditor", "Heading “%1” is not on this page").arg(u"Brakujący nagłówek"_s);
    text = page ? renderedTextContaining(window->contentItem(), u"Brakuj"_s) : nullptr;
    const QPointF headingAt = text ? linkPoint(text, u"#Brakuj"_s) : QPointF(-1, -1);
    check(headingAt.x() >= 0, "the page shows its link to a missing heading");
    if (headingAt.x() >= 0) {
        lastToast.clear();
        tapOrClick(window, headingAt, touch);
        check(waitFor([&] { return lastToast == missing; })
                      && app->currentRoute().value(u"path"_s).toString() == oldPage,
              "a link to a heading the page lacks says so and stays");
    }
    // A heading named with markup: the toast quotes it as text (BToast shows plain text — note text
    // must never be rendered as markup, nor load images).
    text = page ? renderedTextContaining(window->contentItem(), u"Pogrubiony"_s) : nullptr;
    const QPointF markupAt = text ? linkPoint(text, u"Pogrubiony"_s) : QPointF(-1, -1);
    check(markupAt.x() >= 0, "the page shows its link to a heading written with markup");
    if (markupAt.x() >= 0) {
        lastToast.clear();
        tapOrClick(window, markupAt, touch);
        const QString quoted = QCoreApplication::translate("BlockEditor", "Heading “%1” is not on this page")
                                       .arg(u"<b>Pogrubiony</b> nagłówek"_s);
        QQuickItem *message = nullptr;
        check(waitFor([&] {
                  message = findShown(window->contentItem(), [&](QQuickItem *item) {
                      const QQuickItem *toast = item->parentItem() ? item->parentItem()->parentItem() : nullptr;
                      return toast && isA(toast, "BToast_") && item->property("text").toString() == quoted
                             && item->metaObject()->indexOfProperty("textFormat") >= 0;
                  });
                  return lastToast == quoted && message != nullptr;
              }) && message->property("textFormat").toInt() == Qt::PlainText,
              "a toast quoting note text shows it as plain text, tags and all");
    }
    lastToast.clear();
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, newPage}, {u"heading"_s, u"Brakujący nagłówek"_s}});
    check(waitFor([&] { return lastToast == missing; }), "a route to a missing heading opens the page and says so");
    app->back();
    page = loaded(oldPage);
    if (!page)
        return;
    // The palette's "Copy block reference" on the edited block.
    int row = -1;
    QMetaObject::invokeMethod(page, "rowOfLine", qReturnArg(row), 4);
    QMetaObject::invokeMethod(page, "startEditing", row, -1);
    check(waitFor([&] { return page->property("editingRow").toInt() == row; }), "the paragraph is edited");
    if (QClipboard *clipboard = QGuiApplication::clipboard())
        clipboard->clear();
    lastToast.clear();
    check(app->commands()->run(u"block.copyRef"_s), "the palette runs “Copy block reference”");
    const QString copied = QGuiApplication::clipboard() ? QGuiApplication::clipboard()->text() : QString();
    static const QRegularExpression reference(u"^\\(\\(([a-z0-9]{6})\\)\\)$"_s);
    const QRegularExpressionMatch m = reference.match(copied);
    check(m.hasMatch() && page->property("sourceText").toString().contains(u"skopiowania. ^"_s + m.captured(1)),
          "the edited block's ((id)) is on the clipboard and the id in the page");
    check(lastToast == QCoreApplication::translate("BlockEditor", "Copied %1").arg(copied), "a toast says so");
    QMetaObject::invokeMethod(page, "stopEditing");
    // Desktop: a right-click on a paragraph's text opens the block menu; the side panel's outline
    // copies a heading's link from its menu.
    if (!touch) {
        if (QQuickItem *paragraph = renderedTextContaining(window->contentItem(), u"Akapit do skopiowania"_s)) {
            mouseClick(window, pointIn(paragraph, 0.2, 0.5), Qt::RightButton);
            check(waitFor([&] { return openMenus(window) == 1; }), "a right-click on a paragraph opens the block menu");
            closeMenus(window);
        } else {
            check(false, "the paragraph is shown");
        }
        app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, oldPage}, {u"open"_s, u"outline"_s}});
        QQuickItem *heading = nullptr;
        check(waitFor([&] {
                  QQuickItem *outline = findShown(window->contentItem(),
                                                  [](QQuickItem *item) { return isA(item, "ContentOutline"); });
                  heading = findShown(outline, [](QQuickItem *item) {
                      return isA(item, "BListItem") && item->property("text").toString() == u"Stara strona";
                  });
                  return heading != nullptr;
              }),
              "the side panel's outline lists the page's heading");
        if (heading) {
            mouseClick(window, pointIn(heading), Qt::RightButton);
            QQuickItem *copyHeading = nullptr;
            check(waitFor([&] {
                      copyHeading = findShown(window->contentItem(), [](QQuickItem *item) {
                          return item->objectName() == u"outlineCopyHeadingLink";
                      });
                      return copyHeading != nullptr;
                  }),
                  "a right-click on an outline heading opens its menu");
            if (copyHeading) {
                mouseClick(window, pointIn(copyHeading));
                check(waitFor([] {
                          return QGuiApplication::clipboard()
                                 && QGuiApplication::clipboard()->text() == u"[[Stara strona#Stara strona]]";
                      }),
                      "“Copy link to heading” in the outline copies [[Page#Heading]]");
            }
            closeMenus(window);
        }
        app->setSidePanelVisible(false);
    }
    // The journal stream: the palette copies from the day being written in (today); its page link
    // writes nothing into the day.
    app->goHome();
    const QString today = ws->journalPath(app->today(0));
    QObject *day = nullptr;
    std::function<QQuickItem *(QQuickItem *)> dayEditorIn = [&](QQuickItem *item) -> QQuickItem * {
        if (editsLoaded(item, u"journalDayEditor"_s, today))
            return item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children) {
            if (QQuickItem *found = dayEditorIn(child))
                return found;
        }
        return nullptr;
    };
    waitFor([&] {
        QQuickItem *dayEditor = dayEditorIn(window->contentItem());
        day = controllerOf(dayEditor);
        return day != nullptr;
    });
    check(day != nullptr, "today's journal day is shown");
    if (day) {
        const QString before = ws->readFile(today);
        QMetaObject::invokeMethod(day, "startEditing", 0, -1);
        waitFor([&] { return day->property("editingRow").toInt() == 0; });
        if (QClipboard *clipboard = QGuiApplication::clipboard())
            clipboard->clear();
        check(app->commands()->run(u"page.copyLink"_s) && waitFor([&] {
                  return QGuiApplication::clipboard()
                         && QGuiApplication::clipboard()->text() == u"[["_s + paths::pageTitle(today) + u"]]"_s;
              }),
              "in the journal the palette's “Copy link to page” copies the day's link by its file name");
        QMetaObject::invokeMethod(day, "stopEditing");
        bool saved = false;
        QMetaObject::invokeMethod(day, "save", qReturnArg(saved));
        check(ws->readFile(today) == before, "copying the day's link writes nothing");
    }
}

/// 5l. Link previews (docs/UI.md "Link previews") and rounded tags outside the editor's blocks:
/// the mouse pointer resting on a [[link]] opens the page's preview after a moment — rendered
/// text with rounded chips and tags —, it stays while the pointer is on it and closes once the
/// pointer left both; a page not written yet says so; a click on the header opens the page, a
/// click on a link inside follows it. The linked references under a page show tags as rounded
/// shapes too and cut a long block after 12 lines with "…". Desktop only: touch screens have no
/// hover (no previews there).
void checkLinkPreviews(QQuickWindow *window, AppController *app, const Check &check,
                       const std::function<QObject *(const QString &)> &controllerFor)
{
    if (QCoreApplication::arguments().contains(u"--touch"_s))
        return;
    Workspace *ws = app->workspace();
    const QString source = u"Podgląd źródło.md"_s;
    const QString target = u"Podgląd cel.md"_s;
    const QString third = u"Podgląd trzeci.md"_s;
    QString longText;
    for (int i = 0; i < 40; ++i)
        longText += u"Bardzo długi akapit o łące, źdźble trawy i żółwiu %1, "_s.arg(i);
    ws->write(third, u"- Trzecia strona\n"_s);
    ws->write(target,
              u"- Pierwszy blok o wyjeździe #podróże 📅 2026-10-20\n- Drugi blok prowadzi do [[Podgląd trzeci]]\n"_s);
    ws->write(source, u"- Zobacz [[Podgląd cel]] oraz [[Podgląd nowej strony]] #krótkie\n- "_s + longText
                              + u"[[Podgląd cel]] #długie\n"_s);
    const auto opened = [&](const QString &path) {
        return waitFor([&] {
            QObject *page = controllerFor(path);
            return page && page->property("loaded").toBool() && app->currentRoute().value(u"path"_s).toString() == path;
        });
    };
    const auto header = [window] { return shownNamed(window->contentItem(), u"linkPreviewHeader"_s); };
    const auto headerTitle = [window]() -> QString {
        QQuickItem *title = shownNamed(window->contentItem(), u"linkPreviewTitle"_s);
        return title ? title->property("text").toString() : QString();
    };
    app->openPage(source);
    check(opened(source), "the page with links opens");
    settle(300);
    QQuickItem *text = renderedTextContaining(window->contentItem(), u"nowej"_s);
    const QPointF at = text ? linkPoint(text, u"cel"_s) : QPointF(-1, -1);
    const QPointF missingAt = text ? linkPoint(text, u"nowej"_s) : QPointF(-1, -1);
    check(at.x() >= 0 && missingAt.x() >= 0, "the page shows its links");
    if (at.x() < 0 || missingAt.x() < 0)
        return;
    const QPointF away = pointIn(text, 0.02, 0.5); // "Zobacz": text, no link
    mouseMove(window, away);
    mouseMove(window, at);
    settle(150);
    check(header() == nullptr, "no preview at once: the pointer only passes");
    check(waitFor([&] { return header() != nullptr; }), "the pointer resting on a [[link]] opens the page's preview");
    check(waitFor([&] { return headerTitle() == u"Podgląd cel"; }), "its header names the page");
    QQuickItem *rounded = nullptr;
    check(waitFor([&] {
              QQuickItem *body = shownNamed(window->contentItem(), u"linkPreviewBody"_s);
              rounded = body ? findShown(body,
                                         [](QQuickItem *item) {
                                             return isA(item, "BRichText") && item->property("rich").toBool();
                                         })
                             : nullptr;
              return rounded != nullptr && renderedTextContaining(body, u"wyjeździe"_s) != nullptr;
          }),
          "the preview shows the page's text, its tag and date chip as rounded shapes");
    // The pointer moves onto the preview: it stays; it leaves both: the preview closes.
    if (QQuickItem *h = header())
        mouseMove(window, pointIn(h, 0.3, 0.5));
    settle(900);
    check(header() != nullptr, "the preview stays while the pointer is on it");
    mouseMove(window, away);
    check(waitFor([&] { return header() == nullptr; }), "the preview closes once the pointer left the link and it");
    // A page not written yet.
    mouseMove(window, missingAt);
    const QString notYet =
            QCoreApplication::translate("BLinkPreview", "“%1” does not exist yet. Click the title to create it.")
                    .arg(u"Podgląd nowej strony"_s);
    check(waitFor([&] {
              QQuickItem *message = shownNamed(window->contentItem(), u"linkPreviewMessage"_s);
              return message && message->property("text").toString() == notYet;
          }),
          "the preview of a link to a page not written yet says so");
    mouseMove(window, away);
    check(waitFor([&] { return header() == nullptr; }), "and closes");
    // A click on a link inside the preview follows it.
    mouseMove(window, at);
    check(waitFor([&] { return header() != nullptr; }), "the preview opens again");
    QQuickItem *inner = header() ? renderedTextContaining(header()->parentItem(), u"trzeci"_s) : nullptr;
    const QPointF innerAt = inner ? linkPoint(inner, u"trzeci"_s) : QPointF(-1, -1);
    check(innerAt.x() >= 0, "the preview shows the page's own link");
    if (innerAt.x() >= 0) {
        mouseMove(window, innerAt);
        mouseClick(window, innerAt);
        check(opened(third), "a click on a link in the preview follows it");
        check(waitFor([&] { return header() == nullptr; }), "and the preview closes");
        app->back();
        check(opened(source), "back on the page with links");
        settle(300);
    }
    // A click on the header opens the previewed page.
    text = renderedTextContaining(window->contentItem(), u"nowej"_s);
    const QPointF again = text ? linkPoint(text, u"cel"_s) : QPointF(-1, -1);
    mouseMove(window, away);
    waitFor([&] { return header() == nullptr; });
    mouseMove(window, again);
    check(waitFor([&] { return header() != nullptr; }), "the preview opens once more");
    if (QQuickItem *h = header()) {
        const QPointF on = pointIn(h, 0.3, 0.5);
        mouseMove(window, on);
        mouseClick(window, on);
        check(opened(target), "a click on the preview's header opens the page");
        check(waitFor([&] { return header() == nullptr; }), "and the preview closes");
    }
    // The page's linked references: rounded tags, a long block cut after 12 lines with "…".
    QQuickItem *cut = nullptr;
    check(waitFor([&] {
              cut = findShown(window->contentItem(), [](QQuickItem *item) {
                  return isA(item, "BRichText") && hasAncestor(item, "ContentRefRow")
                         && item->property("truncated").toBool();
              });
              return cut != nullptr;
          }),
          "a long linked reference is cut");
    if (cut) {
        const qreal line = cut->property("lineHeight").toReal();
        check(line > 0 && std::abs(cut->height() - 12 * line) < 1, "after 12 lines");
    }
    QQuickItem *tagged = findShown(window->contentItem(), [](QQuickItem *item) {
        return isA(item, "BRichText") && hasAncestor(item, "ContentRefRow") && item->property("tinted").toBool()
               && !item->property("truncated").toBool();
    });
    QQuickItem *edit =
            tagged ? findShown(tagged, [](QQuickItem *item) { return isA(item, "QQuickTextEdit"); }) : nullptr;
    QQuickItem *pill = edit ? findShown(edit,
                                        [](QQuickItem *item) {
                                            return isA(item, "QQuickRectangle")
                                                   && item->property("radius").toReal() * 2 >= item->height() - 0.5;
                                        })
                            : nullptr;
    check(pill != nullptr, "a linked reference's #tag is a rounded pill");
    mouseMove(window, QPointF(2, window->height() - 2));
}

/// `image` encoded as PNG (empty when it cannot be written).
QByteArray pngBytes(const QImage &image)
{
    QByteArray bytes;
    QBuffer buffer(&bytes);
    if (!buffer.open(QIODevice::WriteOnly) || !image.save(&buffer, "PNG"))
        return {};
    return bytes;
}

/// The PDF (A4 pages at 72 dpi) that `draw` paints, as bytes; `margins` are the pages' margins
/// (the writer's own by default). Empty when it cannot be written.
QByteArray pdfBytes(const std::function<void(QPdfWriter &, QPainter &)> &draw,
                    std::optional<QMarginsF> margins = std::nullopt)
{
    QByteArray bytes;
    QBuffer buffer(&bytes);
    if (!buffer.open(QIODevice::WriteOnly))
        return {};
    QPdfWriter writer(&buffer);
    writer.setResolution(72);
    writer.setPageSize(QPageSize(QPageSize::A4));
    if (margins)
        writer.setPageMargins(*margins);
    QPainter painter(&writer);
    draw(writer, painter);
    painter.end();
    return bytes;
}

/// The shell top bar's "More" button, if shown.
QQuickItem *topBarMoreButton(QQuickWindow *window)
{
    const QString more = QCoreApplication::translate("ShellTopBar", "More");
    return findShown(window->contentItem(), [&more](QQuickItem *item) {
        return isA(item, "BIconButton") && item->property("label").toString() == more;
    });
}

/// 5b. A picture attachment opens as a picture (ContentPictureView): its bytes are not a note and
/// never reach the editor — the older view read them as text there, mojibake for a binary picture,
/// and a typed character was saved over it. "Show as text" (a real tap / click) and Ctrl+E
/// show the file's text, read-only, and back; the notes that embed the picture are listed under it
/// and in the side panel; fitting never enlarges a small picture; a file name is never markup; a
/// format the device cannot decode is named.
void checkPictureView(QQuickWindow *window, AppController *app, const Check &check,
                      const std::function<QObject *(const QString &)> &controllerFor)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *workspace = app->workspace();
    const auto pictureView = [window]() -> QQuickItem * {
        const QList<QQuickItem *> views = window->findChildren<QQuickItem *>(u"pictureView"_s);
        const auto it = std::ranges::find_if(views, &QQuickItem::isVisible);
        return it == views.cend() ? nullptr : *it;
    };
    // The shown one: a Loader's earlier items are only deleted once this test returns to the
    // event loop (they stay, hidden, among the view's children until then).
    const auto child = [](QQuickItem *view, const char *name) -> QQuickItem * {
        if (!view)
            return nullptr;
        const QList<QQuickItem *> found = view->findChildren<QQuickItem *>(QString::fromLatin1(name));
        const auto it = std::ranges::find_if(found, &QQuickItem::isVisible);
        return it == found.cend() ? found.value(0) : *it;
    };
    const auto opened = [&](const QString &path) {
        return app->currentRoute().value(u"path"_s).toString() == path && pictureView()
               && pictureView()->property("path").toString() == path;
    };
    const auto textShown = [&] {
        QQuickItem *text = child(pictureView(), "pictureText");
        return text && text->isVisible();
    };
    const auto pictureShown = [&] {
        QQuickItem *view = pictureView();
        return view && !textShown() && view->property("pictureLoaded").toBool();
    };

    const QString picture = u"assets/plan-mieszkania.svg"_s;
    const QString bytes = workspace->readFile(picture);
    app->openPage(picture);
    check(waitFor([&] { return opened(picture) && pictureShown(); }), "a picture opens as a picture, loaded and shown");
    check(controllerFor(picture) == nullptr, "the picture's bytes are not loaded into the block editor");
    QQuickItem *view = pictureView();
    if (!view) {
        check(false, "the page view has a picture view");
        return;
    }

    // The two notes of the sample notebook that embed it, under the picture (scrolled to).
    QQuickItem *refs = child(view, "pictureReferences");
    check(refs && waitFor([&] { return refs->isVisible() && refs->property("linkedCount").toInt() >= 2; }),
          "the notes that embed the picture are listed under it");

    // The bar fits the window: next to the size toggle (an icon on phones, named for screen
    // readers and in its tooltip) the file name keeps its room — the toggle's "Zoom to actual
    // size" left it none on a phone — and nothing runs off the window's edge. The toggle works.
    {
        QQuickItem *name = child(view, "pictureName");
        QQuickItem *size = child(view, "pictureSizeButton");
        QQuickItem *textButton = child(view, "pictureTextButton");
        const auto left = [](QQuickItem *item) { return item->mapToScene(QPointF(0, 0)).x(); };
        const auto right = [](QQuickItem *item) { return item->mapToScene(QPointF(item->width(), 0)).x(); };
        const auto nameOf = [](QQuickItem *button) {
            const QVariant label = button->property("label");
            return label.isValid() ? label.toString() : button->property("text").toString();
        };
        if (name && size && textButton && waitFor([&] { return size->isVisible(); })) {
            // (Once the row's layout has settled: the name may widen before the toggle moves.)
            const bool fits = waitFor([&] {
                return name->width() >= std::min<qreal>(name->property("implicitWidth").toReal(), 80)
                       && right(name) <= left(size) + 0.5 && right(size) <= left(textButton) + 0.5
                       && right(textButton) <= window->width() + 0.5;
            });
            std::fprintf(stderr,
                         "selftest: picture bar: name %.0f of %.0f px, size toggle %.0f–%.0f, text button %.0f–%.0f\n",
                         name->width(), name->property("implicitWidth").toReal(), left(size), right(size),
                         left(textButton), right(textButton));
            check(fits && nameOf(size) == QCoreApplication::translate("ContentPictureView", "Zoom to actual size"),
                  "the picture's bar shows the file name next to the size toggle and fits the window");
            // (The mouse still rests where an earlier step clicked the note mode toggle, hidden
            // since: its tooltip waits for a deletion this running test does not let happen —
            // see closeToolTipsWaitingForDeletion — and would take the click.)
            check(closeToolTipsWaitingForDeletion(window).isEmpty(), "no live tooltip outlives its hidden button");
            tapOrClick(window, pointIn(size), touch);
            check(waitFor([&] { return view->property("actualSize").toBool(); })
                          && nameOf(size) == QCoreApplication::translate("ContentPictureView", "Fit to view"),
                  "the size toggle shows the picture's own pixels");
            tapOrClick(window, pointIn(size), touch);
            check(waitFor([&] { return !view->property("actualSize").toBool(); }), "and fits it into the view again");
        } else {
            check(false, "the picture's bar has its name, its size toggle and its text button");
        }
    }

    // The top bar's More menu on a picture: no "Toggle note mode" (a picture is no note), and its
    // "Markdown source" item says what it does there, like the picture's bar — and does it.
    {
        const auto moreMenuItem = [&](const QString &text) {
            return findShown(window->contentItem(), [&](QQuickItem *item) {
                return isA(item, "BMenuItem") && item->property("text").toString() == text;
            });
        };
        const auto openMoreMenu = [&] {
            QQuickItem *button = topBarMoreButton(window);
            if (button)
                tapOrClick(window, pointIn(button), touch);
            return button && waitFor([&] { return openMenus(window) == 1; });
        };
        const QString noteMode = QCoreApplication::translate("ShellTopBar", "Toggle note mode");
        const QString source = QCoreApplication::translate("ShellTopBar", "Markdown source");
        for (const bool asText : {false, true}) {
            const QString wanted = QCoreApplication::translate("ShellTopBar", asText ? "Show picture" : "Show as text");
            QQuickItem *item = nullptr;
            check(openMoreMenu() && waitFor([&] { return (item = moreMenuItem(wanted)) != nullptr; })
                          && !moreMenuItem(noteMode) && !moreMenuItem(source),
                  asText ? "with a picture's text shown the More menu offers “Show picture”, not the note mode"
                         : "on a picture the More menu offers “Show as text”, not the note mode");
            if (item)
                tapOrClick(window, pointIn(item), touch);
            check(waitFor([&] { return openMenus(window) == 0 && (asText ? pictureShown() : textShown()); }),
                  asText ? "the More menu's “Show picture” shows the picture again"
                         : "the More menu's “Show as text” shows the picture's text");
            closeMenus(window);
        }
    }

    // "Show as text" in the picture's bar: the file's text, read-only; the editor stays
    // unloaded.
    if (QQuickItem *button = child(view, "pictureTextButton")) {
        tapOrClick(window, pointIn(button), touch);
        check(waitFor(textShown) && controllerFor(picture) == nullptr,
              "“Pokaż jako tekst” shows the file's text without loading it into the editor");
    } else {
        check(false, "the picture view has its text button");
    }
    QQuickItem *textEdit = child(view, "pictureTextEdit");
    check(textEdit && textEdit->property("readOnly").toBool()
                  && textEdit->property("text").toString().contains(u"<svg"_s),
          "the text view shows the file's text, read-only");
    if (textEdit) {
        // Keys typed there change nothing: a picture's bytes are never rewritten as text.
        tapOrClick(window, pointIn(textEdit, 0.2, 0.1), touch);
        textEdit->forceActiveFocus();
        sendKey(window, 0, Qt::NoModifier, u"Ż"_s);
        sendKey(window, Qt::Key_Backspace);
        settle(300);
        check(textEdit->property("text").toString().startsWith(bytes.left(200)) && workspace->readFile(picture) == bytes
                      && controllerFor(picture) == nullptr,
              "typing in the text view changes neither the view nor the file");
    }

    // Ctrl+E (the same branch as the "Markdown source" command) switches back and forth.
    app->requestUiAction(u"toggleSourceMode"_s);
    check(waitFor(pictureShown) && controllerFor(picture) == nullptr,
          "Ctrl+E in the text view shows the picture again");
    app->requestUiAction(u"toggleSourceMode"_s);
    check(waitFor(textShown) && controllerFor(picture) == nullptr, "Ctrl+E on the picture shows its text");
    app->requestUiAction(u"toggleSourceMode"_s);
    check(waitFor(pictureShown), "and Ctrl+E once more the picture");

    // A long text view scrolls: with a finger on phones (a TextEdit that selects by dragging
    // kept the finger, the text never moved), with the wheel on desktops; nothing gets selected.
    {
        QString svg = u"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\">\n"_s;
        for (int i = 0; i < 300; ++i)
            svg += u"  <rect x=\"%1\" y=\"1\" width=\"1\" height=\"1\"/> <!-- żółw %1 -->\n"_s.arg(i);
        svg += u"</svg>\n"_s;
        const QString longSvg = u"assets/długi szkic.svg"_s;
        check(workspace->writeFile(longSvg, svg), "a long SVG is added to the notebook");
        app->openPage(longSvg);
        check(waitFor([&] { return opened(longSvg) && pictureShown(); }), "the long SVG opens");
        app->requestUiAction(u"toggleSourceMode"_s);
        QQuickItem *flick = nullptr;
        QQuickItem *edit = nullptr;
        check(waitFor([&] {
                  flick = textShown() ? child(pictureView(), "pictureText") : nullptr;
                  edit = flick ? child(pictureView(), "pictureTextEdit") : nullptr;
                  return edit && flick->property("contentHeight").toReal() > 2 * flick->height();
              }),
              "the long SVG's text view is longer than the window");
        if (flick && edit) {
            const QPointF at = flick->mapToScene(QPointF(flick->width() / 2, flick->height() * 0.7));
            if (touch) {
                touchDrag(window, at, QPointF(0, -300));
            } else {
                QWheelEvent wheel(at, window->mapToGlobal(at), QPoint(), QPoint(0, -360), Qt::NoButton, Qt::NoModifier,
                                  Qt::NoScrollPhase, false);
                QCoreApplication::sendEvent(window, &wheel);
            }
            check(waitFor([&] { return flick->property("contentY").toReal() > 100; })
                          && edit->property("selectedText").toString().isEmpty(),
                  touch ? "a finger scrolls the text view and selects nothing" : "the wheel scrolls the text view");
        }

        // The file changes on disk while its text is shown (sync, another program): the text view
        // shows the new text (it read the file once).
        const QString changed = u"<!-- poprawione na laptopie: źdźbło -->\n"_s + svg;
        {
            QFile file(workspace->vault()->absolutePath(longSvg));
            check(file.open(QIODevice::WriteOnly) && file.write(changed.toUtf8()) > 0, "the long SVG changes on disk");
        }
        workspace->vault()->rescan();
        check(waitFor([&] {
                  QQuickItem *e = child(pictureView(), "pictureTextEdit");
                  return textShown() && e && e->property("text").toString().startsWith(changed.left(80));
              }),
              "the text view shows a change made on disk while it is open");

        // At most `textLimit` bytes of the file are read and shown, never half a character: a
        // limit inside "ż" (two bytes in UTF-8) stops before it. The note above says how much of
        // how much.
        const QByteArray utf8 = workspace->vault()->readBinary(longSvg);
        const qsizetype zz = utf8.indexOf(QStringView(u"żółw 5 ").toUtf8());
        app->requestUiAction(u"toggleSourceMode"_s);
        waitFor(pictureShown);
        if (QQuickItem *v = pictureView()) {
            const QVariant limitBefore = v->property("textLimit");
            v->setProperty("textLimit", int(zz + 1));
            app->requestUiAction(u"toggleSourceMode"_s);
            QQuickItem *note = nullptr;
            QQuickItem *e = nullptr;
            const QString expected = QString::fromUtf8(utf8.left(zz));
            const QLocale locale;
            const QString noteText =
                    QCoreApplication::translate("ContentPictureView", "The start of the file: %1 of %2.")
                            .arg(locale.formattedDataSize(zz, 1, QLocale::DataSizeTraditionalFormat),
                                 locale.formattedDataSize(utf8.size(), 1, QLocale::DataSizeTraditionalFormat));
            check(waitFor([&] {
                      note = textShown() ? child(pictureView(), "pictureTextNote") : nullptr;
                      e = child(pictureView(), "pictureTextEdit");
                      return note && note->isVisible() && e && e->property("text").toString() == expected;
                  }) && note->property("text").toString() == noteText,
                  "a long file's text view shows its start, cut before a character that does not fit whole");
            if (note)
                std::fprintf(stderr, "selftest: the text view's note: %s\n",
                             qPrintable(note->property("text").toString()));
            app->requestUiAction(u"toggleSourceMode"_s);
            waitFor(pictureShown);
            v->setProperty("textLimit", limitBefore);
        }
    }

    // route.open on a picture: "text" opens its text view, "links" (wide windows) the side panel
    // with the picture's references.
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, picture}, {u"open"_s, u"text"_s}});
    check(waitFor([&] { return opened(picture) && textShown(); }), "route.open \"text\" opens a picture's text view");
    if (window->width() >= 900) {
        app->setSidePanelVisible(false);
        app->goHome();
        waitFor([&] { return !pictureView(); });
        app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, picture}, {u"open"_s, u"links"_s}});
        QQuickItem *panel = nullptr;
        check(waitFor([&] {
                  panel = findShown(window->contentItem(),
                                    [](QQuickItem *item) { return isA(item, "ContentSidePanel"); });
                  return app->sidePanelVisible() && panel && panel->property("path").toString() == picture
                         && pictureShown();
              }),
              "route.open \"links\" opens the side panel with the references of the picture shown");
        const auto isRefs = [](QQuickItem *item) { return isA(item, "ContentBacklinks"); };
        check(waitFor([&] {
                  QQuickItem *panelRefs = panel ? findShown(panel, isRefs) : nullptr;
                  return panelRefs && panelRefs->property("linkedCount").toInt() >= 2;
              }),
              "the side panel lists the notes that embed the picture");
        // A narrower window with the side panel open leaves the picture a narrow view: its size
        // toggle is an icon there too (the view's width counts, not the window's), and the file
        // name keeps room next to it.
        const QSize windowSize = window->size();
        window->resize(900, windowSize.height());
        QQuickItem *name = nullptr;
        QQuickItem *size = nullptr;
        check(waitFor([&] {
                  QQuickItem *v = pictureView();
                  name = child(v, "pictureName");
                  size = child(v, "pictureSizeButton");
                  return v && v->width() < 600 && pictureShown() && name && size && size->isVisible()
                         && isA(size, "BIconButton");
              }) && name->width() >= std::min<qreal>(name->property("implicitWidth").toReal(), 40)
                      && name->mapToScene(QPointF(name->width(), 0)).x() <= size->mapToScene(QPointF(0, 0)).x() + 0.5,
              "in a narrow view on the desktop the picture's size toggle is an icon, next to the file name");
        if (name && size)
            std::fprintf(stderr, "selftest: a narrow picture view: %.0f px, name %.0f of %.0f px\n",
                         pictureView() ? pictureView()->width() : 0., name->width(),
                         name->property("implicitWidth").toReal());
        window->resize(windowSize);
        waitFor([&] { return pictureView() && pictureView()->width() >= 600; });
        app->setSidePanelVisible(false);
    }

    // A small picture keeps its own pixels: fitting only shrinks (no blurry enlargement, no
    // pointless "actual size" that would make it smaller).
    {
        QImage small(40, 30, QImage::Format_RGB32);
        small.fill(Qt::darkGreen);
        const QString icon = u"assets/mała ikona.png"_s;
        check(workspace->vault()->writeBinary(icon, pngBytes(small)), "a small picture is added to the notebook");
        app->openPage(icon);
        check(waitFor([&] { return opened(icon) && pictureShown(); }), "the small picture opens");
        QQuickItem *image = child(pictureView(), "pictureImage");
        QQuickItem *size = child(pictureView(), "pictureSizeButton");
        check(image && qRound(image->width()) == 40 && qRound(image->height()) == 30 && size && !size->isVisible(),
              "a picture smaller than the view is shown at its own size, without a size toggle");
    }

    // A phone's photo stored on its side (1000 × 700 pixels, EXIF orientation 6) is shown upright:
    // the frame from its header and the pixels loaded both tall (tests/data/attachments).
    if (const QString data = qEnvironmentVariable("BRULION_SELFTEST_PDF_DIR"); !data.isEmpty()) {
        QFile sideways(QDir(data).filePath(u"../attachments/obrocone.jpg"_s));
        check(sideways.open(QIODevice::ReadOnly), "the sideways photo of the test data is there");
        const QString photo = workspace->createAttachment(u"assets/obrócone zdjęcie.jpg"_s, sideways.readAll());
        app->openPage(photo);
        check(waitFor([&] { return opened(photo) && pictureShown(); }), "the sideways photo opens");
        QQuickItem *image = child(pictureView(), "pictureImage");
        check(image && image->height() > image->width()
                      && image->implicitHeight() > image->implicitWidth(),
              "a photo stored on its side is shown upright, by its EXIF orientation");
    }

    // A file name that looks like markup is shown as written (one line, not a line break). Windows
    // allows no "<" or ">" in file names: there entities stand for the markup.
    {
#ifdef Q_OS_WIN
        const QString oddName = u"a&lt;br&gt;b &amp;szkic.svg"_s;
#else
        const QString oddName = u"a<br>b <i>szkic.svg"_s;
#endif
        const QString odd = u"assets/"_s + oddName;
        check(workspace->writeFile(odd, bytes), "a picture with markup in its name is added to the notebook");
        app->openPage(odd);
        check(waitFor([&] { return opened(odd) && pictureShown(); }), "the picture with markup in its name opens");
        QQuickItem *name = child(pictureView(), "pictureName");
        check(name && name->property("lineCount").toInt() == 1
                      && name->property("text").toString() == oddName
                      && name->property("textFormat").toInt() == 0 /* Text.PlainText */,
              "a picture's file name is shown as plain text");
    }

    // A format this device cannot decode is named (WebP and AVIF need Qt's image plugins); one
    // it can is loaded (these bytes are no picture: "Cannot load").
    {
        const QString webp = u"assets/łąka.webp"_s;
        check(workspace->vault()->writeBinary(webp, QByteArray("RIFF\x00\x00\x00\x00WEBPVP8 ", 16)),
              "a WebP picture is added to the notebook");
        app->openPage(webp);
        const bool decodable = workspace->canDecodePicture(webp);
        std::fprintf(stderr, "selftest: this build %s decode WebP\n", decodable ? "can" : "cannot");
        QQuickItem *message = nullptr;
        check(waitFor([&] {
                  message = opened(webp) ? child(pictureView(), "pictureMessage") : nullptr;
                  return message && message->isVisible();
              }) && message->property("text").toString().contains(decodable ? u"łąka.webp"_s : u"WEBP"_s),
              "a picture that cannot be shown says why");

        // Embedded in a note it says so too, with its name (the embed only said "Cannot load
        // łąka.webp").
        const QString note = u"Łąka wiosną.md"_s;
        check(workspace->writeFile(note, u"Zdjęcie z łąki:\n\n![[łąka.webp]]\n"_s), "a note embeds the WebP picture");
        app->openPage(note);
        QQuickItem *embedText = nullptr;
        check(waitFor([&] {
                  QQuickItem *embed =
                          findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "EmbedView"); });
                  embedText =
                          embed ? findShown(embed,
                                            [](QQuickItem *item) {
                                                return item->inherits("QQuickText")
                                                       && item->property("text").toString().contains(u"łąka.webp"_s);
                                            })
                                : nullptr;
                  return embedText != nullptr;
              }) && (decodable || embedText->property("text").toString().contains(u"WEBP"_s)),
              "an embedded picture that cannot be shown says why");
        if (embedText)
            std::fprintf(stderr, "selftest: the embed says: %s\n", qPrintable(embedText->property("text").toString()));
    }

    // Back to the sample picture: the picture, the editor still unloaded.
    app->openPage(picture);
    check(waitFor([&] { return opened(picture) && pictureShown(); }) && controllerFor(picture) == nullptr,
          "the picture comes back and the editor stays unloaded");
}

/// 5q. Searching attachments (docs/UI.md "Searching attachments"): a PDF written here whose second
/// page holds a word no note has is found by the whole-notebook search once the attachments' text is
/// read (Workspace.attachments, in the background): its row names the PDF and "Page 2 of 3"; a tap
/// opens the PDF viewer at page 2 with the word highlighted (route open "search": the viewer's hit is
/// the current one, on that page). With OCR here (Tesseract with Polish and English: the Nix dev
/// shell) and turned on, a picture of text written here is found by its words ("in:pictures"), its
/// row says the text was recognized, and a tap opens the picture with the places framed. Settings →
/// Search shows its switches. Builds without a PDF text layer reader and OCR: skipped.
void checkAttachmentSearch(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *workspace = app->workspace();
    attachsearch::AttachmentIndexer *attachments = workspace->attachments();
    if (!platform::pdfTextAvailable()) {
        std::fprintf(stderr, "selftest: no PDF text in this build: searching attachments not checked\n");
        return;
    }
    QString pdf = u"assets/Botanika – rośliny.pdf"_s;
    {
        const auto plants = [](QPdfWriter &writer, QPainter &p) {
            QFont font;
            font.setPointSize(20);
            p.setFont(font);
            p.drawText(QPointF(60, 120), u"Rośliny ogrodowe: wstęp"_s);
            writer.newPage();
            p.drawText(QPointF(60, 120), u"Rododendron żółtawy kwitnie w maju"_s);
            writer.newPage();
            p.drawText(QPointF(60, 120), u"Strona trzecia bez nazw roślin"_s);
        };
        pdf = workspace->createAttachment(pdf, pdfBytes(plants, QMarginsF(0, 0, 0, 0)));
    }
    check(!pdf.isEmpty(), "a three-page PDF is added to the notebook");
    // Read in the background (a few seconds after the notebook was ready).
    check(waitFor([&] { return attachments->index().contains(pdf) && attachments->idle(); }, 60000),
          "the attachments' text is read in the background");

    const auto searchList = [window]() -> QQuickItem * {
        QQuickItem *view = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "SearchView"); });
        return view ? findShown(view, [](QQuickItem *item) { return item->inherits("QQuickListView"); }) : nullptr;
    };
    const auto rowItem = [&](int row) -> QQuickItem * {
        QQuickItem *list = searchList();
        QQuickItem *item = nullptr;
        if (list)
            QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, item), Q_ARG(int, row));
        return item && item->isVisible() ? item : nullptr;
    };
    /// The row of `path` in the results (-1: none), with its role values.
    const auto rowOf = [&](const QString &path, QVariantMap *values) {
        QQuickItem *list = searchList();
        QObject *model = list ? list->property("model").value<QObject *>() : nullptr;
        const int count = model ? model->property("count").toInt() : 0;
        for (int row = 0; row < count; ++row) {
            QVariantMap map;
            QMetaObject::invokeMethod(model, "get", Q_RETURN_ARG(QVariantMap, map), Q_ARG(int, row));
            if (map.value(u"path"_s).toString() == path) {
                if (values)
                    *values = map;
                return row;
            }
        }
        return -1;
    };
    const auto openRow = [&](int row) {
        QPointF at;
        // (The pointer out of the way first: a tooltip over the row would take the click.)
        uidriver::mouseMoveNow(window, QPointF(2, window->height() - 2));
        if (steadyItem(window, [&] { return rowItem(row); }, &at, 5000))
            tapOrClick(window, at, touch);
    };

    app->navigate({{u"view"_s, u"search"_s}, {u"query"_s, u"rododendron zoltawy"_s}});
    QVariantMap hit;
    int row = -1;
    check(waitFor([&] { return (row = rowOf(pdf, &hit)) >= 0; }, 10000) && hit.value(u"kind"_s).toString() == u"pdf"_s
                  && hit.value(u"page"_s).toInt() == 2
                  && hit.value(u"excerpt"_s).toString().contains(u"Rododendron żółtawy"_s),
          "the search finds the PDF's page 2 by its words, without Polish letters, with an excerpt");
    check(waitFor([&] {
              QQuickItem *item = rowItem(row);
              QQuickItem *page = item ? shownNamed(item, u"searchHitPage"_s) : nullptr;
              return page
                     && renderedTextContaining(page,
                                               QCoreApplication::translate("SearchView", "Page %1 of %2").arg(2).arg(3))
                                != nullptr;
          }),
          "its row names the page: “Page 2 of 3”");
    openRow(row);
    const auto pdfModel = [window]() -> QObject * {
        QQuickItem *view = shownNamed(window->contentItem(), u"pdfView"_s);
        return view ? view->property("model").value<QObject *>() : nullptr;
    };
    check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == pdf; }, 5000)
                  && app->currentRoute().value(u"pdfPage"_s).toInt() == 2,
          "the result opens the PDF viewer at page 2");
    check(waitFor(
                  [&] {
                      QObject *model = pdfModel();
                      return model && model->property("hitCount").toInt() >= 1 && !model->property("searching").toBool()
                             && model->property("currentPage").toInt() == 2;
                  },
                  10000)
                  && waitFor([&] { return shownNamed(window->contentItem(), u"pdfHit"_s) != nullptr; }),
          "the words are highlighted on page 2, the current hit");
    app->back();
    waitFor([&] { return app->currentView() == u"search"; });

    // "+2 more in this note" unfolds the note's other lines with the words under its result, and
    // one of them opens the note at its line (UX benchmark round 4: it was dim and led nowhere).
    {
        const QString note = u"Szukanie wiele linii.md"_s;
        workspace->write(note, u"- pierwszy szczygieł\n- drugi wiersz\n- drugi szczygieł\n- trzeci szczygieł\n"_s);
        app->navigate({{u"view"_s, u"search"_s}, {u"query"_s, u"szczygieł"_s}});
        int noteRow = -1;
        QVariantMap noteHit;
        check(waitFor([&] { return (noteRow = rowOf(note, &noteHit)) >= 0 && noteHit.value(u"moreMatches"_s).toInt() == 2; }, 10000),
              "a note with the word on three lines is one result with two more");
        const auto moreLines = [&] {
            QList<QQuickItem *> out;
            if (QQuickItem *item = rowItem(noteRow))
                for (QQuickItem *i : uidriver::allItems(item))
                    if (i->objectName() == u"searchHitMoreLine" && shown(i))
                        out.append(i);
            return out;
        };
        QPointF at;
        uidriver::mouseMoveNow(window, QPointF(2, window->height() - 2));
        const bool pressed = steadyItem(window, [&]() -> QQuickItem * {
            QQuickItem *item = rowItem(noteRow);
            return item ? shownNamed(item, u"searchHitMore"_s) : nullptr;
        }, &at, 5000);
        if (pressed)
            tapOrClick(window, at, touch);
        check(pressed && waitFor([&] { return moreLines().size() == 2; }), "“+2 more in this note” lists the two other lines");
        QPointF lineAt;
        if (steadyItem(window, [&]() -> QQuickItem * { const auto lines = moreLines(); return lines.isEmpty() ? nullptr : lines.last(); },
                       &lineAt, 5000))
            tapOrClick(window, lineAt, touch);
        const int expectedLine = noteHit.value(u"line"_s).toInt() == 3 ? 2 : 3;
        check(waitFor([&] {
                  return app->currentView() == u"page" && app->currentRoute().value(u"path"_s).toString() == note
                         && app->currentRoute().value(u"line"_s).toInt() == expectedLine;
              }, 5000),
              "a listed line opens the note at that line");
        app->back();
        waitFor([&] { return app->currentView() == u"search"; });
        workspace->deleteForever(workspace->deletePage(note));
    }

    // A result's folder follows its title, not the row's far end (UX benchmark round 6: "the
    // folder label sits far to the right of the title").
    {
        const QString note = u"Półka w folderze/Zeszyt źdźbła.md"_s;
        workspace->write(note, u"- jedno źdźbło trawy\n"_s);
        app->navigate({{u"view"_s, u"search"_s}, {u"query"_s, u"źdźbło"_s}});
        int noteRow = -1;
        QVariantMap noteHit;
        QQuickItem *folderLabel = nullptr;
        QQuickItem *title = nullptr;
        check(waitFor([&] {
                  noteRow = rowOf(note, &noteHit);
                  QQuickItem *item = noteRow >= 0 ? rowItem(noteRow) : nullptr;
                  folderLabel = item ? shownNamed(item, u"searchHitFolder"_s) : nullptr;
                  title = folderLabel ? findShown(item, [](QQuickItem *i) { return isA(i, "ContentHighlightText"); }) : nullptr;
                  return folderLabel && title;
              }, 10000),
              "a result in a folder shows its folder");
        if (folderLabel && title) {
            // (Read once the row is laid out: under load the first look can come while the title's
            // width still grows to its text. The row is looked up again on every look, so a
            // delegate the list re-creates meanwhile is never read through an old pointer.)
            qreal titleEnd = 0;
            qreal folderStart = 0;
            waitFor([&] {
                noteRow = rowOf(note, &noteHit);
                QQuickItem *item = noteRow >= 0 ? rowItem(noteRow) : nullptr;
                folderLabel = item ? shownNamed(item, u"searchHitFolder"_s) : nullptr;
                title = folderLabel ? findShown(item, [](QQuickItem *i) { return isA(i, "ContentHighlightText"); }) : nullptr;
                if (!folderLabel || !title)
                    return false;
                titleEnd = title->mapToScene(QPointF(title->width(), 0)).x();
                folderStart = folderLabel->mapToScene(QPointF(0, 0)).x();
                return folderStart >= titleEnd && folderStart - titleEnd <= 12;
            }, 5000);
            check(folderStart >= titleEnd && folderStart - titleEnd <= 12
                      && folderLabel->property("text").toString().contains(u"Półka w folderze"_s),
                  qPrintable(u"the folder follows the title (%1 px after it)"_s.arg(folderStart - titleEnd)));
        }
        workspace->deleteForever(workspace->deletePage(note));
    }

    // OCR of a picture, where this device has Tesseract with Polish and English.
    waitFor([&] { return attachments->ocrUnavailableReason() != u"probing"_s; }, 20000);
    if (attachments->ocrAvailable() && attachments->ocrInstalledLanguages().contains(u"pol"_s)) {
        QImage board(900, 220, QImage::Format_RGB32);
        board.fill(Qt::white);
        {
            QPainter p(&board);
            QFont font;
            font.setPixelSize(48);
            p.setFont(font);
            p.setPen(Qt::black);
            p.drawText(QPointF(30, 90), u"Magnolia kwitnie"_s);
            p.drawText(QPointF(30, 180), u"pod oknem w kwietniu"_s);
        }
        const QString picture = workspace->createAttachment(u"assets/Ogród tablica.png"_s, pngBytes(board));
        app->settings()->setAttachmentOcr(true);
        check(!picture.isEmpty()
                      && waitFor([&] { return attachments->recognizedText(picture).contains(u"Magnolia"_s); }, 120000),
              "with text recognition on, the picture's words are read");
        app->navigate({{u"view"_s, u"search"_s}, {u"query"_s, u"in:pictures magnolia"_s}});
        check(waitFor([&] { return (row = rowOf(picture, &hit)) >= 0; }, 10000) && hit.value(u"ocr"_s).toBool()
                      && rowOf(pdf, nullptr) < 0,
              "“in:pictures magnolia” finds the picture by its recognized text, and nothing else");
        openRow(row);
        check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == picture; }, 5000)
                      && waitFor([&] { return shownNamed(window->contentItem(), u"pictureMatch"_s) != nullptr; }, 5000),
              "the result opens the picture with the word's place framed");
        app->settings()->setAttachmentOcr(false);
        app->back();
    } else {
        std::fprintf(stderr, "selftest: no Tesseract with Polish here: OCR in the app not checked\n");
    }

    // Settings → Search.
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"search"_s}});
    check(waitFor([&] { return shownNamed(window->contentItem(), u"attachmentSearchSwitch"_s) != nullptr; }),
          "Settings → Search has the attachments' switch");
    app->goHome();
}

/// 5k. PDFs (docs/UI.md "PDF viewer"): a note embedding a lecture written here (QPdfWriter, three
/// pages) shows its first page's thumbnail on a white page; a tap / click opens the PDF viewer
/// (route path = the PDF, the block editor holds no controller for it: no bytes loaded), "Page 1 of
/// 3"; Ctrl+G 3 Enter goes to page 3, Home back, PageDown moves; Ctrl++ zooms (the page's picture
/// asked for larger, sideways panning — the drawer's edge strip yields), Ctrl+0 fits the width again;
/// a pinch (phone run) or Ctrl+wheel (desktop) zooms, a double tap fits / doubles; Ctrl+F "gesla"
/// finds "gęślą" once with a highlight; Esc closes the search; a mouse drag over page 1's line (a
/// long press on its first word on the phone) selects it, tinted with "Copy", Ctrl+C copies it, Esc
/// clears it; Esc again returns to the note; the
/// note's link with #page=3 opens the viewer at page 3; "Draw on this page" on page 2 opens the
/// drawing editor on a drawing whose backdrop is page 2, embedded right after the PDF's block, Back
/// returns to the viewer on page 2; again on page 2 the existing drawing is offered and opened (no
/// second file); the More menu's "Open in another app" hands the file over (a recording hook);
/// the PDF moved to another folder while open reopens on the same page; a locked PDF says why
/// (BRULION_SELFTEST_PDF_DIR: tests/data/pdf), refuses a wrong password, opens with the right one and
/// asks again when opened again; spis.pdf's table of contents (poppler) jumps to "Rozdział 3", its
/// link to page 2 jumps, its web link keeps its address and no script is a link, the menu's two
/// pages side by side keeps page 2; a ZIP opens read-only, never in the editor nor handed over; a
/// DOCX opens read-only and "Open in another app" hands it over as a Word document. Builds without
/// a renderer: the chip, its click hands the file over, the viewer's message with its button. A PDF
/// without text: the search's sentence whole, under the row in the narrow bar (phones).
// Audio and video in notes (docs/UI.md "Audio and video", "Voice notes"): a recording embedded in
// a note is a player — its length read before it plays, Play and Pause with real input, its place
// moving; off its page the now-playing bar shows it and closes it; opened as a page it is the player
// view; a voice note recorded from the made-up microphone (VoiceRecorder::TestMicrophoneVariable)
// lands in the note as an embed of a new attachment; a transcript's moment link plays the embed
// from its moment. Silent: the player is muted. Skipped in a build
// that plays nothing.
void checkMediaPlayer(QQuickWindow *window, AppController *app, const Check &check)
{
    if (!media::mediaSupported())
        return;
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *workspace = app->workspace();
    media::MediaPlayback *player = media::MediaPlayback::instance();
    player->setMuted(true); // (the machine running the self-test may have speakers)
    player->stop();

    // Three seconds of a tone, embedded in a note of its own.
    media::Pcm tone;
    tone.sampleRate = 22050;
    tone.channels = 1;
    tone.samples.resize(3 * 22050);
    for (qsizetype i = 0; i < tone.samples.size(); ++i)
        tone.samples[i] = 0.3f * float(std::sin(2 * std::numbers::pi * 440.0 * double(i) / 22050.0));
    const QString attachment = workspace->saveAttachment(u"Nagranie próbne żółwia.wav"_s, media::wavFile(tone));
    const QString page = u"Nagrania próbne.md"_s;
    const QString name = QFileInfo(attachment).fileName();
    check(!attachment.isEmpty() && workspace->writeFile(page, u"- Notatka ![["_s + name + u"]]\n- Dalej\n"_s),
          "a note embeds a recording");
    app->openPage(page);
    QQuickItem *tile = nullptr;
    check(waitFor([&] { return (tile = shownNamed(window->contentItem(), u"mediaEmbed"_s)) != nullptr; }, 5000),
          "the recording's embed is a player");
    if (!tile)
        return;
    // (The label shows once the length is known.)
    QQuickItem *duration = nullptr;
    const bool lengthShown = waitFor(
            [&] {
                duration = shownNamed(tile, u"mediaDuration"_s);
                return duration && duration->property("text").toString() == u"0:03";
            },
            10000);
    if (!lengthShown)
        std::fprintf(stderr, "selftest: media: the length shown is \"%s\"\n",
                     duration ? qPrintable(duration->property("text").toString()) : "(no label)");
    check(lengthShown, "its length is read before it plays (0:03)");
    QQuickItem *play = shownNamed(tile, u"mediaPlayButton"_s);
    if (!play) {
        check(false, "the player has its play button");
        return;
    }
    check(waitFor([&] { return uidriver::onScreen(window, play); }), "the play button is on screen");
    tapOrClick(window, pointIn(play), touch);
    mouseMove(window, QPointF(1, 1)); // (away: the button's tooltip never opens)
    const bool playing = waitFor([&] { return player->path() == attachment && player->playing(); }, 10000);
    if (!playing)
        std::fprintf(stderr, "selftest: media: loaded \"%s\" (embedded \"%s\"), playing %d, at %.0f ms, error \"%s\"\n",
                     qPrintable(player->path()), qPrintable(attachment), int(player->playing()), player->position(),
                     qPrintable(player->error()));
    check(playing, "Play plays the embedded file");
    const bool moved = waitFor([&] { return player->position() > 300; }, 10000);
    QQuickItem *position = shownNamed(tile, u"mediaPosition"_s);
    if (!moved)
        std::fprintf(stderr, "selftest: media: at %.0f ms, playing %d, the label says \"%s\"\n", player->position(),
                     int(player->playing()), position ? qPrintable(position->property("text").toString()) : "(none)");
    check(moved, "and its place moves on");
    check(position && waitFor([&] { return position->property("text").toString() != u"0:00"; }, 10000),
          "the time shown follows it");
    tapOrClick(window, pointIn(play), touch);
    mouseMove(window, QPointF(1, 1));
    check(waitFor([&] { return !player->playing(); }), "Pause pauses it");
    const double pausedAt = player->position();
    check(pausedAt > 0, "where it was paused is kept");

    // Off its page: the now-playing bar names it; its close unloads the file.
    app->navigate({{u"view"_s, u"tasks"_s}});
    closeToolTipsWaitingForDeletion(window);
    QQuickItem *bar = nullptr;
    check(waitFor([&] { return (bar = shownNamed(window->contentItem(), u"mediaNowPlaying"_s)) != nullptr; }),
          "away from its page the now-playing bar shows the recording");
    QQuickItem *barName = bar ? shownNamed(bar, u"mediaNowPlayingName"_s) : nullptr;
    check(barName && barName->property("text").toString() == name, "the bar names the file");
    QQuickItem *close = bar ? shownNamed(bar, u"mediaNowPlayingClose"_s) : nullptr;
    if (close) {
        tapOrClick(window, pointIn(close), touch);
        mouseMove(window, QPointF(1, 1));
        check(waitFor([&] { return player->path().isEmpty() && !shown(bar); }), "the bar's close unloads the file");
    }
    check(player->positionOf(attachment) == pausedAt, "and the file keeps its place for next time");

    // Opened as a page: the player view, never the editor.
    app->openPage(attachment);
    QQuickItem *view = nullptr;
    check(waitFor([&] { return (view = shownNamed(window->contentItem(), u"mediaView"_s)) != nullptr; }, 5000),
          "the recording opened as a page is the player view");
    QQuickItem *viewName = view ? shownNamed(view, u"mediaViewName"_s) : nullptr;
    check(viewName && viewName->property("text").toString() == name, "the player view names the file");

    // A voice note into the note, from the made-up microphone.
    qputenv(media::VoiceRecorder::TestMicrophoneVariable, "1");
    app->openPage(page);
    check(waitFor([&] { return shownNamed(window->contentItem(), u"mediaEmbed"_s) != nullptr; }, 5000),
          "the note is back");
    app->requestUiAction(u"recordVoiceNote"_s);
    QObject *recorder = nullptr;
    check(waitFor(
                  [&] {
                      recorder = window->contentItem()->findChild<QObject *>(u"voiceRecorder"_s);
                      if (!recorder) {
                          for (QObject *popup : uidriver::openPopups(window))
                              if ((recorder = popup->findChild<QObject *>(u"voiceRecorder"_s)))
                                  break;
                      }
                      return recorder && recorder->property("state").toString() == u"recording"
                             && recorder->property("duration").toDouble() > 400;
                  },
                  10000),
          "Record voice note records (the made-up microphone)");
    QObject *dialog = recorder ? recorder->parent() : nullptr;
    while (dialog && !dialog->inherits("QQuickDialog"))
        dialog = dialog->parent();
    const QPointer<QObject> recorderDialog(dialog);
    if (dialog)
        QMetaObject::invokeMethod(dialog, "accept");
    check(dialog
                  && waitFor(
                          [&] {
                              return workspace->readFile(page).contains(u".m4a]]"_s)
                                     || workspace->readFile(page).contains(u".ogg]]"_s)
                                     || workspace->readFile(page).contains(u".wav]]"_s);
                          },
                          15000),
          "Save embeds the voice note in the note");
    // The dialog gone for good: it gives the keyboard back when its closing ends (later on a busy
    // machine), which must not land in the next test's view.
    check(waitFor([&] { return !recorderDialog || !recorderDialog->property("visible").toBool(); }, 10000),
          "the recorder closes");
    settle(300);
    // Destroyed only once closed (VoiceRecorderDialog.released): one destroyed while it still
    // closed left Qt's overlay remembering what had the keyboard when it opened, and the next menu
    // to close anywhere gave the keyboard to that instead (the drawing lost its keys).
    {
        QQuickItem *before = window->activeFocusItem();
        QQuickItem *tileNow = shownNamed(window->contentItem(), u"mediaEmbed"_s);
        QQuickItem *more = tileNow ? shownNamed(tileNow, u"mediaMoreButton"_s) : nullptr;
        if (more && before) {
            tapOrClick(window, pointIn(more), touch);
            mouseMove(window, QPointF(1, 1));
            check(waitFor([&] { return uidriver::openMenus(window) > 0; }), "the embed's More opens its menu");
            closeMenus(window);
            const bool back = waitFor([&] { return window->activeFocusItem() == before; }, 5000);
            if (!back)
                std::fprintf(stderr, "selftest: media: the keyboard went to %s, not back to %s\n",
                             window->activeFocusItem() ? qPrintable(uidriver::typeName(window->activeFocusItem()))
                                                       : "nothing",
                             qPrintable(uidriver::typeName(before)));
            check(back, "after the recorder a closed menu gives the keyboard back to what had it");
        }
    }
    qunsetenv(media::VoiceRecorder::TestMicrophoneVariable);

    // A transcript's moment link (docs/UI.md "Voice notes"): a click plays the recording's embed
    // on the page from that moment, whatever it did before; the page stays where it is.
    player->stop();
    // (Away first: the page opens again with no block being edited — the link drawn, not its text.)
    app->navigate({{u"view"_s, u"tasks"_s}});
    check(workspace->writeFile(page, u"- Notatka ![["_s + name + u"]]\n\t- [["_s + name
                                             + u"#t=1|0:01]] Dzień dobry, żółwiu.\n- Dalej\n"_s),
          "a note with a transcript's moment link");
    app->openPage(page);
    QQuickItem *moment = nullptr;
    check(waitFor([&] { return (moment = renderedTextContaining(window->contentItem(), u"0:01"_s)) != nullptr; }, 5000),
          "the moment link is drawn");
    // (The player above it settled first: its length known, nothing moves the link any more.)
    waitFor([&] {
        QQuickItem *player = shownNamed(window->contentItem(), u"mediaEmbed"_s);
        QQuickItem *length = player ? shownNamed(player, u"mediaDuration"_s) : nullptr;
        return length && length->property("text").toString() == u"0:03";
    });
    settle(300);
    moment = renderedTextContaining(window->contentItem(), u"0:01"_s);
    const QPointF at = moment ? linkPoint(moment, u"#t"_s) : QPointF(-1, -1);
    if (at.x() >= 0) {
        tapOrClick(window, at, touch);
        mouseMove(window, QPointF(1, 1));
        const bool fromThere = waitFor(
                [&] { return player->path() == attachment && player->playing() && player->position() >= 900; }, 10000);
        if (!fromThere)
            std::fprintf(
                    stderr,
                    "selftest: media: after the moment link at (%.0f, %.0f): \"%s\" playing %d at %.0f ms; there: %s\n",
                    at.x(), at.y(), qPrintable(player->path()), int(player->playing()), player->position(),
                    qPrintable(uidriver::itemsAt(window, at)));
        check(fromThere, "a click on the moment plays the recording from there");
        check(app->currentRoute().value(u"path"_s).toString() == page, "and the page stays open");
    } else {
        std::fprintf(stderr, "selftest: media: no moment link in \"%s\"\n",
                     moment ? qPrintable(moment->property("text").toString()) : "(no block)");
        check(false, "the moment link is found in its block");
    }
    player->stop();
    // The player's tooltips of the pages left wait for a deletion this running test does not let
    // happen (see closeToolTipsWaitingForDeletion): closed, so that they take nothing later.
    closeToolTipsWaitingForDeletion(window);
    closeMenus(window);
    // No popup of this test left closing (one that gives the keyboard back on its way out).
    waitFor([&] { return uidriver::openPopups(window).isEmpty(); }, 5000);
    settle(200);
}

void checkPdfViewer(QQuickWindow *window, AppController *app, const Check &check,
                    const std::function<QObject *(const QString &)> &controllerFor)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *workspace = app->workspace();
    const QString note = u"PDF próba.md"_s;
    QString pdf = u"assets/Wykład – ćwiczenia.pdf"_s;
    {
        const auto lecture = [](QPdfWriter &writer, QPainter &p) {
            QFont font;
            font.setPointSize(24);
            p.setFont(font);
            p.drawText(QPointF(60, 120), u"Wykład 3 — Zażółć gęślą jaźń"_s);
            writer.setPageOrientation(QPageLayout::Landscape);
            writer.newPage();
            p.fillRect(QRectF(113, 85, 57, 57), Qt::red);
            writer.setPageOrientation(QPageLayout::Portrait);
            writer.newPage();
            p.drawText(QPointF(60, 120), u"Strona trzecia: żółw"_s);
        };
        pdf = workspace->createAttachment(pdf, pdfBytes(lecture, QMarginsF(0, 0, 0, 0)));
    }
    check(!pdf.isEmpty()
                  && workspace->writeFile(
                          note,
                          u"- Slajdy ![[Wykład – ćwiczenia.pdf]]\n- Trzecia [[Wykład – ćwiczenia.pdf#page=3]]\n"_s),
          "a note embeds a three-page PDF");
    const QString absolute = workspace->absoluteFilePath(pdf);
    QStringList handed;
    platform::setOpenFileHook([&handed](const QString &file, const QString &mime) {
        handed.append(file + u'|' + mime);
        return platform::OpenResult::Opened;
    });
    const auto restoreHook = qScopeGuard([] { platform::setOpenFileHook({}); });
    const auto routePath = [app] { return app->currentRoute().value(u"path"_s).toString(); };
    const auto pdfView = [window]() { return shownNamed(window->contentItem(), u"pdfView"_s); };
    const auto viewModel = [&]() -> QObject * {
        QQuickItem *view = pdfView();
        return view ? view->property("model").value<QObject *>() : nullptr;
    };
    const auto modelValue = [&](const char *name) {
        QObject *m = viewModel();
        return m ? m->property(name) : QVariant();
    };
    const auto opened = [&](int page) {
        return routePath() == pdf && pdfView() && pdfView()->property("ready").toBool()
               && (page == 0 || modelValue("currentPage").toInt() == page);
    };

    if (!platform::pdfAvailable()) {
        std::fprintf(stderr, "selftest: this build has no PDF renderer\n");
        app->openPage(note);
        QQuickItem *chip = nullptr;
        check(waitFor([&] { return (chip = shownNamed(window->contentItem(), u"pdfEmbedChip"_s)) != nullptr; }),
              "without a renderer the PDF is embedded as its chip");
        if (chip)
            tapOrClick(window, pointIn(chip), touch);
        check(waitFor([&] { return handed.contains(absolute + u"|application/pdf"_s); }) && routePath() == note,
              "a click on the chip hands the PDF to another app, the note stays");
        app->openPage(pdf);
        check(waitFor([&] { return shownNamed(window->contentItem(), u"pdfOpenElsewhere"_s) != nullptr; })
                      && controllerFor(pdf) == nullptr,
              "the PDF's route says it is opened elsewhere, with its button, never in the editor");
        // Its name, size and the notes embedding it under the message (unless the side panel
        // lists them).
        check(waitFor(
                      [&] {
                          QQuickItem *v = pdfView();
                          QQuickItem *name = v ? shownNamed(v, u"pdfMessageName"_s) : nullptr;
                          return name && name->property("text").toString() == paths::basename(pdf)
                                 && shownNamed(v, u"pdfMessageSize"_s) != nullptr
                                 && (v->property("refsInSidePanel").toBool()
                                     || shownNamed(v, u"pdfMessageReferences"_s) != nullptr);
                      },
                      10000),
              "the panel names the file, its size and the notes embedding it");
        app->goHome();
        return;
    }

    // The thumbnail: drawn, white page with a hairline frame (also in the dark theme). Its colour
    // is read once the view has faded in: a view newly shown (coming from another one than the
    // attachment's) is still translucent over the dark ground when the thumbnail is ready.
    app->openPage(note);
    QQuickItem *tile = nullptr;
    const auto opaque = [](QQuickItem *item) {
        for (; item; item = item->parentItem())
            if (item->opacity() < 1)
                return false;
        return true;
    };
    check(waitFor(
                  [&] {
                      tile = shownNamed(window->contentItem(), u"pdfEmbedTile"_s);
                      return tile && tile->property("loaded").toBool() && opaque(tile);
                  },
                  15000),
          "the PDF's thumbnail is drawn in the note");
    if (tile) {
        QQuickItem *frame = shownNamed(tile, u"pdfEmbedFrame"_s);
        // (Where it rests: coming from Settings the page panel slides back in and moves it.)
        if (frame) {
            QPointF last(-1, -1);
            waitFor([&] {
                const QPointF now = frame->mapToScene(QPointF(0, 0));
                const bool still = now == last;
                last = now;
                if (!still)
                    settle(100);
                return still;
            });
        }
        const QImage grab = window->grabWindow();
        const QPointF inside =
                frame ? frame->mapToScene(QPointF(frame->width() / 2, frame->height() * 0.8)) : QPointF();
        const qreal dpr = window->effectiveDevicePixelRatio();
        const QColor paper = frame ? grab.pixelColor((inside * dpr).toPoint()) : QColor();
        std::fprintf(stderr, "selftest: PDF thumbnail %.0f × %.0f, paper %s\n", frame ? frame->width() : 0.0,
                     frame ? frame->height() : 0.0, qPrintable(paper.name()));
        check(frame && frame->property("color").value<QColor>() == QColor(Qt::white) && paper.lightness() > 245,
              "the thumbnail is a white page with a frame");
        // Opened by a tap / click on it.
        tapOrClick(window, pointIn(tile, 0.5, 0.3), touch);
    }
    const bool viewerOpened = waitFor([&] { return opened(1); }, 15000);

    std::fprintf(stderr, "selftest: PDF route %s, viewer %d, ready %d, page %d of %d\n", qPrintable(routePath()),
                 pdfView() != nullptr, pdfView() ? pdfView()->property("ready").toBool() : false,
                 modelValue("currentPage").toInt(), modelValue("pageCount").toInt());
    check(viewerOpened && modelValue("pageCount").toInt() == 3,
          "a tap on the thumbnail opens the PDF viewer at page 1 of 3");
    check(controllerFor(pdf) == nullptr, "the PDF's bytes are not loaded into the block editor");
    QQuickItem *view = pdfView();
    if (!view) {
        check(false, "the page view has a PDF viewer");
        return;
    }
    {
        QQuickItem *pageButton = shownNamed(view, u"pdfPageButton"_s);
        const QString wanted = QCoreApplication::translate("ContentPdfView", "Page %1 of %2").arg(1).arg(3);
        check(pageButton
                      && (pageButton->property("text").toString() == wanted
                          || pageButton->property("text").toString() == u"1/3"_s),
              "the bar says “Page 1 of 3”");
    }
    view->forceActiveFocus();

    // The page jump, typed with real keys: it opens on the page shown, selected, so a digit
    // replaces it (it went in front of it: "31", refused); its subtitle says how many pages there
    // are, and a page past them is said at the field while Go waits.
    sendKey(window, Qt::Key_G, Qt::ControlModifier);
    QQuickItem *jumpField = nullptr;
    check(waitFor([&] { return (jumpField = shownNamed(window->contentItem(), u"pdfJumpField"_s)) != nullptr; }),
          "Ctrl+G opens the page jump");
    if (jumpField) {
        QObject *jump = view->findChild<QObject *>(u"pdfJump"_s);
        check(waitFor([&] {
                  return jumpField->hasActiveFocus() && jumpField->property("text").toString() == u"1"_s
                         && jumpField->property("selectedText").toString() == u"1"_s;
              }),
              "the page jump's field has the page shown, selected");
        check(jump
                      && jump->property("subtitle").toString()
                                 == QCoreApplication::translate("ContentPdfView", "%n page(s)", nullptr, 3),
              "the page jump's subtitle says how many pages the PDF has");
        const QString pastTheEnd = QCoreApplication::translate("ContentPdfView", "Enter a page from 1 to %1.").arg(3);
        sendKey(window, Qt::Key_7, Qt::NoModifier, u"7"_s);
        check(jumpField->property("text").toString() == u"7"_s
                      && jumpField->property("errorText").toString() == pastTheEnd && jump
                      && !jump->property("acceptEnabled").toBool(),
              "a page past the end is said at the field, and Go waits");
        sendKey(window, Qt::Key_Return);
        check(jump && jump->property("visible").toBool() && opened(1), "Enter goes nowhere with it");
        sendKey(window, Qt::Key_Backspace);
        sendKey(window, Qt::Key_3, Qt::NoModifier, u"3"_s);
        check(jumpField->property("text").toString() == u"3"_s && jumpField->property("errorText").toString().isEmpty(),
              "a page of the PDF typed instead clears it");
        sendKey(window, Qt::Key_Return);
    }
    check(waitFor([&] { return opened(3); }), "the page jump goes to page 3");
    view->forceActiveFocus();
    sendKey(window, Qt::Key_Home);
    check(waitFor([&] { return opened(1); }), "Home goes to the first page");
    QQuickItem *flick = shownNamed(view, u"pdfFlick"_s);
    const qreal top = flick ? flick->property("contentY").toReal() : 0;
    sendKey(window, Qt::Key_PageDown);
    check(flick && waitFor([&] { return flick->property("contentY").toReal() > top + 50; }), "PageDown scrolls down");

    // Zoom: the keys, then a pinch or Ctrl+wheel; the page's picture asked for larger.
    const int fitPercent = modelValue("zoomPercent").toInt();
    const auto pageImageWidth = [&] {
        QQuickItem *image = shownNamed(view, u"pdfPageImage"_s);
        return image ? image->property("sourceSize").toSizeF().width() : 0.0;
    };
    const qreal fitImage = pageImageWidth();
    sendKey(window, Qt::Key_Plus, Qt::ControlModifier);
    sendKey(window, Qt::Key_Plus, Qt::ControlModifier);
    check(waitFor([&] { return modelValue("zoomPercent").toInt() > fitPercent * 1.4; })
                  && view->property("pannedSideways").toBool(),
          "Ctrl++ zooms in, the pages pan sideways");
    check(waitFor([&] { return pageImageWidth() > fitImage; }) || modelValue("detailRevision").toInt() > 0,
          "the page's picture is asked for at the new size");
    sendKey(window, Qt::Key_0, Qt::ControlModifier);
    check(waitFor([&] { return modelValue("fitWidth").toBool() && modelValue("zoomPercent").toInt() == fitPercent; }),
          "Ctrl+0 fits the width again");
    if (flick) {
        const QPointF centre = flick->mapToScene(QPointF(flick->width() / 2, flick->height() / 2));
        if (touch)
            uidriver::run(uidriver::touchPinch(window, centre, 80, 240));
        else
            uidriver::run(uidriver::wheel(window, centre, QPointF(0, -240), Qt::ControlModifier));
        const bool zoomed = waitFor([&] { return modelValue("zoomPercent").toInt() > fitPercent * 1.2; });
        if (!zoomed) {
            QQuickItem *target = uidriver::pressTargetAt(window, centre);
            std::fprintf(stderr, "selftest: PDF zoom gesture: %s; press target %s %s; zoom %d, preview %g\n",
                         qPrintable(uidriver::itemsAt(window, centre)), target ? target->metaObject()->className() : "",
                         target ? qPrintable(target->objectName()) : "", modelValue("zoomPercent").toInt(),
                         view->property("previewScale").toReal());
        }
        check(zoomed, touch ? "a pinch zooms in" : "Ctrl+wheel zooms in");
        uidriver::run(touch ? uidriver::touchDoubleTap(window, centre) : uidriver::mouseDoubleClick(window, centre));
        check(waitFor([&] { return modelValue("fitWidth").toBool(); }), "a double tap fits the width again");
        settle(700); // (past the double-tap interval: two taps of their own)
        uidriver::run(touch ? uidriver::touchDoubleTap(window, centre) : uidriver::mouseDoubleClick(window, centre));
        check(waitFor([&] { return modelValue("zoomPercent").toInt() >= fitPercent * 1.9; }),
              "and another one zooms in twice");
        view->forceActiveFocus();
        sendKey(window, Qt::Key_0, Qt::ControlModifier);
        waitFor([&] { return modelValue("fitWidth").toBool(); });
    }

    // Search without diacritics, with a highlight; Esc closes it, Esc again goes back.
    view->forceActiveFocus();
    sendKey(window, Qt::Key_F, Qt::ControlModifier);
    QQuickItem *searchField = nullptr;
    check(waitFor([&] { return (searchField = shownNamed(view, u"pdfSearchField"_s)) != nullptr; }),
          "Ctrl+F opens the PDF's search");
    typeChars(window, u"gesla"_s);
    check(waitFor([&] { return modelValue("hitCount").toInt() == 1 && !modelValue("searching").toBool(); }, 10000)
                  && waitFor([&] { return shownNamed(view, u"pdfHit"_s) != nullptr; }),
          "“gesla” finds “gęślą” once, highlighted");
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return !view->property("searchOpen").toBool() && modelValue("hitCount").toInt() == 0; }),
          "Esc closes the search and its highlights");

    // Selecting text on page 1: a mouse drag over its line (a finger: a long press on its first
    // word), Ctrl+C copies it, Esc clears it (and stays in the viewer).
    if (platform::pdfSelectionAvailable()) {
        view->forceActiveFocus();
        sendKey(window, Qt::Key_Home);
        waitFor([&] { return opened(1); });
        QQuickItem *firstPage = findShown(view, [](QQuickItem *item) {
            return item->objectName() == u"pdfPage"_s && item->property("page").toInt() == 1;
        });
        const QRectF box =
                firstPage ? firstPage->mapRectToScene(QRectF(0, 0, firstPage->width(), firstPage->height())) : QRectF();
        const qreal lineY = box.top() + box.height() * 110.0 / 842;
        const QString line = u"Wykład 3 — Zażółć gęślą jaźń"_s;
        const auto selected = [&] { return modelValue("selectedText").toString().simplified(); };
        QString expected;
        if (touch) {
            uidriver::touchHoldNow(
                    window, QPointF(box.left() + box.width() * 75 / 595, lineY),
                    [&] { return selected() == u"Wykład"_s; }, 6000);
            expected = u"Wykład"_s;
            check(selected() == expected, "a long press selects the word under the finger");
        } else {
            const qreal before = flick ? flick->property("contentY").toReal() : 0;
            uidriver::mouseDragNow(window, QPointF(box.left() + 4, lineY), QPointF(box.right() - 4, lineY + 2));
            expected = line;
            if (!waitFor([&] { return selected() == line; }, 5000))
                std::fprintf(stderr, "selftest: PDF drag selected \"%s\"\n", qPrintable(selected()));
            check(waitFor([&] { return selected() == line; }, 5000) && flick
                          && qAbs(flick->property("contentY").toReal() - before) < 1,
                  "a mouse drag over the line selects its text (the pages do not pan)");
        }
        check(waitFor([&] {
                  return shownNamed(view, u"pdfSelection"_s) != nullptr
                         && shownNamed(view, u"pdfCopyButton"_s) != nullptr;
              }),
              "the selection is tinted, with “Copy” over it");
        view->forceActiveFocus();
        sendKey(window, Qt::Key_C, Qt::ControlModifier);
        check(waitFor([&] { return QGuiApplication::clipboard()->text().simplified() == expected; }),
              "Ctrl+C copies the selected text");
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return modelValue("selectionPage").toInt() == 0; }) && opened(0),
              "Esc clears the selection and stays in the viewer");
    }
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return routePath() == note; }), "Esc again returns to the note");

    // The note's link to page 3.
    if (QObject *page = controllerFor(note)) {
        waitFor([&] { return page->property("loaded").toBool(); });
        QVariantMap result;
        QMetaObject::invokeMethod(page, "activateLink", qReturnArg(result), 1,
                                  u"page:Wyk%C5%82ad%20%E2%80%93%20%C4%87wiczenia.pdf#page=3"_s, false);
        check(waitFor([&] { return opened(3); }, 15000), "the link with #page=3 opens the viewer at page 3");
    } else {
        check(false, "the note is in the editor");
    }

    // "Draw on this page" on page 2.
    view = pdfView();
    const auto drawOnPage = [&] {
        QQuickItem *v = pdfView();
        if (!v)
            return false;
        if (QQuickItem *button = shownNamed(v, u"pdfDrawButton"_s)) {
            tapOrClick(window, pointIn(button), touch);
            return true;
        }
        QQuickItem *more = shownNamed(v, u"pdfMoreButton"_s);
        if (!more)
            return false;
        tapOrClick(window, pointIn(more), touch);
        QQuickItem *item = nullptr;
        if (!waitFor([&] { return (item = shownNamed(window->contentItem(), u"pdfMenuDraw"_s)) != nullptr; }))
            return false;
        tapOrClick(window, pointIn(item), touch);
        return true;
    };
    QString drawingPath;
    if (view) {
        uidriver::callQml(view, "jumpTo", {QVariant(2)});
        check(waitFor([&] { return opened(2); }), "the viewer goes to page 2");
        check(drawOnPage(), "“Draw on this page” is offered");
        check(waitFor(
                      [&] {
                          drawingPath = app->currentRoute().value(u"view"_s).toString() == u"drawing" ? routePath()
                                                                                                      : QString();
                          return !drawingPath.isEmpty();
                      },
                      15000),
              "“Draw on this page” opens the drawing editor");
        const std::optional<drawing::Drawing> made = drawing::readDrawing(workspace->readAttachment(drawingPath));
        const std::optional<drawing::BackdropSource> source = made ? drawing::backdropSource(*made) : std::nullopt;
        check(source && source->page == 2 && source->path == pdf, "the drawing's backdrop is page 2 of the PDF");
        const QStringList lines = workspace->readFile(note).split(u'\n');
        check(lines.size() >= 3 && lines.at(0).contains(u"Wykład – ćwiczenia.pdf"_s)
                      && lines.at(1).startsWith(u"- ![["_s) && lines.at(1).contains(paths::basename(drawingPath))
                      && lines.at(2).contains(u"#page=3"_s),
              "the drawing is embedded right after the PDF's block");
        app->back();
        check(waitFor([&] { return opened(2); }, 15000), "Back returns to the viewer on page 2");
        // Again on page 2: the drawing there is offered (no second file).
        const int svgs = int(QDir(workspace->absoluteFilePath(u"assets"_s)).entryList({u"*.svg"_s}).size());
        check(drawOnPage(), "“Draw on this page” again");
        QQuickItem *existing = nullptr;
        check(waitFor([&] { return (existing = shownNamed(window->contentItem(), u"pdfDrawExisting"_s)) != nullptr; }),
              "the drawing of page 2 is offered first");
        if (existing)
            tapOrClick(window, pointIn(existing), touch);
        check(waitFor([&] {
                  return app->currentRoute().value(u"view"_s).toString() == u"drawing" && routePath() == drawingPath;
              }) && QDir(workspace->absoluteFilePath(u"assets"_s)).entryList({u"*.svg"_s}).size() == svgs,
              "choosing it opens the same drawing, no second file");
        closeMenus(window);
        app->back();
        check(waitFor([&] { return opened(2); }, 15000), "and Back returns to the viewer");
    }

    // The More menu's "Open in another app" (the shell's top bar).
    {
        if (QQuickItem *button = topBarMoreButton(window))
            tapOrClick(window, pointIn(button), touch);
        QQuickItem *item = nullptr;
        check(waitFor([&] { return (item = shownNamed(window->contentItem(), u"menuOpenInOtherApp"_s)) != nullptr; }),
              "the More menu offers “Open in another app” on a PDF");
        handed.clear();
        if (item)
            tapOrClick(window, pointIn(item), touch);
        check(waitFor([&] { return handed == QStringList{absolute + u"|application/pdf"_s}; }),
              "“Open in another app” hands the PDF over");
        closeMenus(window);
    }

    // Moved to another folder while it is open (the route keeps pdfPage): the viewer opens the
    // new path on the same page, and writes no other page into the route afterwards.
    {
        check(opened(2), "the viewer is on page 2 before the move");
        const QString moved = workspace->movePath(pdf, u"Dokumenty żółte"_s);
        if (!moved.isEmpty())
            pdf = moved; // (opened() reads it)
        // (The model opens the new file a moment later: until then it still shows the old one.)
        const QString movedFile = moved.isEmpty() ? QString() : workspace->absoluteFilePath(moved);
        check(!moved.isEmpty()
                      && waitFor([&] { return routePath() == moved && modelValue("file").toString() == movedFile; }),
              "the route and the viewer follow the moved PDF");
        waitFor([] { return false; }, 1500); // (reopened, and longer than the route write's 500 ms)
        const bool reopened =
                waitFor([&] { return opened(2); }, 15000) && app->currentRoute().value(u"pdfPage"_s).toInt() == 2;
        if (!reopened) // (once on a Windows runner: what the viewer shows instead)
            std::fprintf(stderr,
                         "selftest: after the move: route path %s, pdfPage %d; viewer %s, ready %d, file %s, status "
                         "%d, page %d of %d, error \"%s\"\n",
                         qPrintable(routePath()), app->currentRoute().value(u"pdfPage"_s).toInt(),
                         pdfView() ? "shown" : "none", pdfView() ? int(pdfView()->property("ready").toBool()) : -1,
                         qPrintable(modelValue("file").toString()), modelValue("status").toInt(),
                         modelValue("currentPage").toInt(), modelValue("pageCount").toInt(),
                         qPrintable(modelValue("error").toString()));
        check(reopened, "it reopens on the same page, kept in the route");
        // A route naming only a zoom (remote control, tests): applied without route.open.
        app->navigate(QVariantMap{{u"view"_s, u"page"_s}, {u"path"_s, pdf}, {u"pdfScale"_s, 250}});
        check(waitFor([&] { return opened(0) && qAbs(modelValue("zoomPercent").toInt() - 250) <= 1; }, 15000),
              "the route's pdfScale 250 zooms to 250 %");
        app->back();
        check(waitFor([&] { return opened(2); }, 15000), "Back returns to page 2");
    }

    // A PDF protected with a password: its reason and the button, no password prompt.
    const QString data = qEnvironmentVariable("BRULION_SELFTEST_PDF_DIR");
    QFile lockedFile(QDir(data).filePath(u"zaszyfrowany.pdf"_s));
    if (!data.isEmpty() && lockedFile.open(QIODevice::ReadOnly)) {
        const QString locked = workspace->createAttachment(u"assets/sejf.pdf"_s, lockedFile.readAll());
        app->openPage(locked);
        check(waitFor(
                      [&] {
                          return pdfView() && modelValue("locked").toBool()
                                 && shownNamed(pdfView(), u"pdfOpenElsewhere"_s) != nullptr;
                      },
                      15000),
              "a PDF protected with a password says so, with “Open in another app”");
        check(waitFor([&] {
                  QQuickItem *name = pdfView() ? shownNamed(pdfView(), u"pdfMessageName"_s) : nullptr;
                  return name && name->property("text").toString() == u"sejf.pdf"_s
                         && shownNamed(pdfView(), u"pdfMessageSize"_s) != nullptr;
              }),
              "and names the file with its size");
        // Its password typed (a wrong one first): asked again, then the pages.
        if (platform::pdfPasswordAvailable()) {
            const auto typePassword = [&](const QString &password) {
                QQuickItem *field = pdfView() ? shownNamed(pdfView(), u"pdfPasswordField"_s) : nullptr;
                if (!field)
                    return false;
                if (touch)
                    tapOrClick(window, pointIn(field), touch);
                field->forceActiveFocus();
                typeChars(window, password);
                sendKey(window, Qt::Key_Return);
                return true;
            };
            check(typePassword(u"jawne"_s) && waitFor([&] { return modelValue("passwordRejected").toBool(); }, 15000)
                          && shownNamed(pdfView(), u"pdfPasswordField"_s) != nullptr,
                  "a wrong password is refused and asked for again");
            check(typePassword(u"tajne"_s)
                          && waitFor(
                                  [&] {
                                      return pdfView() && pdfView()->property("ready").toBool()
                                             && modelValue("pageCount").toInt() == 3;
                                  },
                                  15000),
                  "the right password opens the PDF");
            check(waitFor([&] { return shownNamed(pdfView(), u"pdfPageImage"_s) != nullptr; })
                          && shownNamed(pdfView(), u"pdfDrawButton"_s) == nullptr,
                  "its pages are drawn, “Draw on this page” is not offered");
            app->goHome();
            app->openPage(locked);
            check(waitFor(
                          [&] {
                              return pdfView() && modelValue("locked").toBool()
                                     && shownNamed(pdfView(), u"pdfPasswordField"_s) != nullptr;
                          },
                          15000),
                  "opened again, it asks for the password again (never kept)");
        }
    }

    // A PDF with a table of contents and links (tests/data/pdf/spis.pdf): the outline jumps, a link
    // to a page jumps, a web link names its address; two pages side by side.
    QFile linkedFile(QDir(data).filePath(u"spis.pdf"_s));
    if (!data.isEmpty() && linkedFile.open(QIODevice::ReadOnly)
        && platform::pdfBackendName() != u"Android PdfRenderer"_s) {
        pdf = workspace->createAttachment(u"assets/spis treści.pdf"_s, linkedFile.readAll());
        app->openPage(pdf);
        check(waitFor([&] { return opened(1); }, 15000), "the PDF with a table of contents opens");
        // (poppler and PDFium: not tried with Qt PDF, whose bookmark model was not safe with a
        // looping outline — its reader now takes core pdfoutline's.)
        if (platform::pdfBackendName() == u"poppler"_s || platform::pdfBackendName() == u"PDFium"_s) {
            // (The button shows once the outline has been read, on a thread: until the bar's layout
            // has placed it, a click at its old place hits “Draw on this page” — on a busy runner.)
            QQuickItem *outlineButton = nullptr;
            check(waitFor([&] {
                      outlineButton = shownNamed(pdfView(), u"pdfOutlineButton"_s);
                      return outlineButton && takesPressAtCentre(window, outlineButton);
                  }),
                  "a PDF with a table of contents has its button");
            if (outlineButton && takesPressAtCentre(window, outlineButton))
                tapOrClick(window, pointIn(outlineButton), touch);
            QQuickItem *third = nullptr;
            check(waitFor(
                          [&] {
                              third = findShown(window->contentItem(), [](QQuickItem *item) {
                                  return item->objectName() == u"pdfOutlineEntry"_s
                                         && item->property("text").toString() == u"Rozdział 3"_s;
                              });
                              return third != nullptr;
                          },
                          10000), // (the dialog opens over a few frames: slow on a busy CI runner)
                  "the table of contents lists its chapters");
            if (!third) {
                // What there is instead: the entries shown, the outline the view has, the route,
                // the PDF views, the popups.
                QStringList entries;
                for (QQuickItem *item : uidriver::matching(window, [](QQuickItem *i) {
                         return i->objectName() == u"pdfOutlineEntry"_s;
                     }))
                    entries.append(item->property("text").toString());
                QQuickItem *shownPdf = pdfView();
                QObject *viewPdf = shownPdf ? shownPdf->property("model").value<QObject *>() : nullptr;
                qWarning().noquote() << "selftest: outline entries" << entries << "outline"
                                     << (viewPdf ? viewPdf->property("outline") : QVariant()) << "route"
                                     << app->currentRoute();
                for (QQuickItem *item :
                     uidriver::matching(window, [](QQuickItem *i) { return i->objectName() == u"pdfView"_s; }, false))
                    qWarning().noquote() << "selftest: a PDF view" << item->isVisible() << item->width()
                                         << item->height() << item->property("ready")
                                         << uidriver::itemsAt(window, pointIn(item));
                for (QObject *popup : uidriver::openPopups(window))
                    qWarning().noquote() << "selftest: a popup" << popup->metaObject()->className()
                                         << popup->objectName();
                qWarning().noquote() << "selftest: shown at 640,400:" << uidriver::itemsAt(window, QPointF(640, 400));
                closeMenus(window);
            }
            if (third)
                tapOrClick(window, pointIn(third), touch);
            check(third && waitFor([&] { return opened(3); }), "a chapter of the table of contents opens its page");
        }
        if (QQuickItem *shownPdf = pdfView())
            shownPdf->forceActiveFocus();
        sendKey(window, Qt::Key_Home);
        QQuickItem *link = nullptr;
        check(waitFor(
                      [&] {
                          link = findShown(pdfView(), [](QQuickItem *item) {
                              return item->objectName() == u"pdfLink"_s && item->property("page").toInt() == 2;
                          });
                          return opened(1) && link != nullptr;
                      },
                      10000),
              "page 1's links are there");
        const bool webLink =
                findShown(pdfView(),
                          [](QQuickItem *item) {
                              return item->objectName() == u"pdfLink"_s
                                     && item->property("url").toString().startsWith(u"https://example.org/"_s);
                          })
                != nullptr;
        // (Only page 1 has links: three of its six — never the script, the javascript: address, the launch.)
        const int linkCount = int(
                uidriver::matching(window, [](QQuickItem *item) { return item->objectName() == u"pdfLink"_s; }).size());
        check(webLink && linkCount == 3, "a web link keeps its address; scripts and launches are no links");
        if (link) {
            const QPointF at = pointIn(link);
            // (A toast of an earlier step may still lie over it.)
            waitFor([&] { return uidriver::pressTargetAt(window, at) == link; }, 10000);
            QQuickItem *target = uidriver::pressTargetAt(window, at);
            std::fprintf(stderr, "selftest: PDF link at %.0f,%.0f, press target %s %s; %s\n", at.x(), at.y(),
                         target ? target->metaObject()->className() : "",
                         target ? qPrintable(target->objectName()) : "", qPrintable(uidriver::itemsAt(window, at)));
            tapOrClick(window, at, touch);
        }
        const bool followed = waitFor([&] { return opened(2); });
        if (!followed)
            std::fprintf(stderr, "selftest: after the link: page %d, route pdfPage %d\n",
                         modelValue("currentPage").toInt(), app->currentRoute().value(u"pdfPage"_s).toInt());
        check(followed, "a link to page 2 goes there");
        // Two pages side by side (the zoom menu; ⋯ on phones), and back.
        QObject *m = viewModel();
        const auto sideBySide = [&] {
            QRectF one;
            QRectF two;
            QMetaObject::invokeMethod(m, "pageRect", qReturnArg(one), 1);
            QMetaObject::invokeMethod(m, "pageRect", qReturnArg(two), 2);
            return qAbs(one.y() - two.y()) < 1 && two.left() > one.right();
        };
        const bool wideBar = shownNamed(pdfView(), u"pdfZoomButton"_s) != nullptr;
        if (QQuickItem *button = shownNamed(pdfView(), wideBar ? u"pdfZoomButton"_s : u"pdfMoreButton"_s))
            tapOrClick(window, pointIn(button), touch);
        QQuickItem *item = nullptr;
        check(waitFor([&] {
                  return (item = shownNamed(window->contentItem(),
                                            wideBar ? u"pdfZoomTwoPages"_s : u"pdfMenuTwoPages"_s));
              }),
              "the menu offers two pages side by side");
        if (item)
            tapOrClick(window, pointIn(item), touch);
        check(m && waitFor([&] { return m->property("twoPages").toBool() && sideBySide(); }) && opened(2),
              "pages 1 and 2 side by side, page 2 still the current one");
        closeMenus(window);
        uidriver::callQml(pdfView(), "setTwoPages", {QVariant(false)});
        check(waitFor([&] { return m && !m->property("twoPages").toBool() && !sideBySide(); }),
              "and back to one page per row");
    }

    // A PDF without text (a scan: shapes only): the search says so, the sentence whole. In the
    // narrow bar (the phone run) it takes the line under the row — the field keeping its room, ‹ ›
    // hidden without hits, × on the screen —; in the wide bar (desktop) it stays in the row.
    {
        const QByteArray bytes =
                pdfBytes([](QPdfWriter &, QPainter &p) { p.fillRect(QRectF(60, 80, 400, 30), Qt::gray); });
        const QString scan = workspace->createAttachment(u"assets/Skan umowy.pdf"_s, bytes);
        app->openPage(scan);
        const bool shown = waitFor([&] {
            return pdfView() && pdfView()->property("ready").toBool() && pdfView()->property("path").toString() == scan;
        });
        check(shown, "a PDF without text opens in the viewer");
        // (The viewer searches wherever it shows a PDF: the text PDF's search above ran too.)
        const bool searchable = shown && modelValue("searchAvailable").toBool();
        check(searchable, "the viewer offers its search");
        if (searchable) {
            QQuickItem *scanView = pdfView();
            scanView->forceActiveFocus();
            sendKey(window, Qt::Key_F, Qt::ControlModifier);
            check(waitFor([&] { return shownNamed(scanView, u"pdfSearchField"_s) != nullptr; }), "its search opens");
            typeChars(window, u"wzor"_s);
            // (Where text recognition could read it but is off, the sentence says where to turn it on.)
            const attachsearch::AttachmentIndexer *attachments = workspace->attachments();
            waitFor([&] { return attachments->ocrUnavailableReason() != u"probing"_s; }, 20000);
            const bool ocrHint = attachments->ocrAvailable() && !attachments->ocrEnabled();
            const QString textless =
                    ocrHint ? QCoreApplication::translate("ContentPdfView",
                                                          "This PDF has no text to search (it may be a scan). Turn on "
                                                          "text recognition in Settings → Search to search it.")
                            : QCoreApplication::translate("ContentPdfView",
                                                          "This PDF has no text to search (it may be a scan).");
            QQuickItem *status = nullptr;
            const bool said = waitFor(
                    [&] {
                        status = scanView->findChild<QQuickItem *>(u"pdfSearchStatus"_s);
                        return modelValue("textless").toBool() && !modelValue("searching").toBool() && status
                               && status->property("text").toString() == textless;
                    },
                    10000);
            check(said, "the search says the PDF has no text to search");
            QQuickItem *line = shownNamed(scanView, u"pdfSearchStatusLine"_s);
            QQuickItem *close = shownNamed(scanView, u"pdfSearchClose"_s);
            const QRectF closeBox =
                    close ? close->mapRectToScene(QRectF(0, 0, close->width(), close->height())) : QRectF();
            // (With the OCR hint the sentence is long: under the row in the wide bar as well.)
            if (touch || ocrHint) {
                // (The wide bar keeps ‹ › — disabled without hits.)
                check(said && line && line->property("text").toString() == textless && !status->isVisible()
                              && (!touch
                                  || (shownNamed(scanView, u"pdfSearchPrevious"_s) == nullptr
                                      && shownNamed(scanView, u"pdfSearchNext"_s) == nullptr))
                              && close && closeBox.right() <= window->width() + 0.5,
                      touch ? "in the narrow bar it is the line under the row, ‹ › hidden, × on the screen"
                            : "the sentence with the OCR hint is the line under the row, × on the screen");
            } else {
                check(said && status->isVisible() && line == nullptr, "in the wide bar it stays in the row");
            }
            sendKey(window, Qt::Key_Escape);
            check(waitFor([&] { return !scanView->property("searchOpen").toBool(); }), "Esc closes that search");
        }
        // Removed again, so the steps after it (Clean up's unreferenced attachments) never see it:
        // left first, then deleted as the app deletes a file (deletePage closes its PDF readers,
        // which hold it open on Windows) and out of the trash.
        app->goHome();
        check(waitFor([&] { return pdfView() == nullptr; }) && workspace->deleteForever(workspace->deletePage(scan))
                      && !workspace->exists(scan),
              "the PDF without text is removed again");
    }

    // Another attachment that is no note (a ZIP): read-only text, never the editor.
    const QString zip =
            workspace->createAttachment(u"assets/archiwum.zip"_s, QByteArray("PK\x03\x04 Zażółć\0\1\2", 18));
    app->openPage(zip);
    check(waitFor([&] {
              QQuickItem *picture = shownNamed(window->contentItem(), u"pictureView"_s);
              return picture && picture->property("textOnly").toBool()
                     && shownNamed(picture, u"pictureReadOnly"_s) != nullptr;
          }) && controllerFor(zip) == nullptr,
          "a ZIP opens read-only, not in the block editor");
    check(shownNamed(window->contentItem(), u"pictureOpenElsewhere"_s) == nullptr,
          "a ZIP is never handed to another app");
    // A document of the allow-list (a DOCX: a zip with Word's parts): read-only here, handed over.
    {
        const auto entry = [](const QByteArray &name, const QByteArray &bytes) {
            return QByteArray("PK\x03\x04", 4) + QByteArray(26, '\0') + name + bytes;
        };
        const QString docx = workspace->createAttachment(u"assets/Sprawozdanie – źródła.docx"_s,
                                                         entry("[Content_Types].xml", "<Types/>")
                                                                 + entry("word/document.xml", "<w:document/>"));
        app->openPage(docx);
        QQuickItem *button = nullptr;
        check(waitFor([&] {
                  return (button = shownNamed(window->contentItem(), u"pictureOpenElsewhere"_s)) != nullptr;
              }) && controllerFor(docx) == nullptr,
              "a DOCX opens read-only with “Open in another app”");
        handed.clear();
        if (button)
            tapOrClick(window, pointIn(button), touch);
        check(waitFor([&] {
                  return handed
                         == QStringList{
                                 workspace->absoluteFilePath(docx)
                                 + u"|application/vnd.openxmlformats-officedocument.wordprocessingml.document"_s};
              }),
              "it hands the DOCX to the system's app for Word documents");
    }
    app->goHome();
}

/// The shown embed image of the drawing file whose path ends with `pathEnd` ("/name.svg"): its
/// source is image://drawing/<the file's path, percent-encoded>?v=…&dark=… (Workspace::drawingUrl).
QQuickItem *drawingEmbedImage(QQuickWindow *window, const QString &pathEnd)
{
    return uidriver::topmost(window, [&pathEnd](QQuickItem *item) {
        const QUrl url = item->property("source").toUrl();
        return item->objectName() == u"embedImage" && url.scheme() == u"image" && url.host() == u"drawing"
               && QUrl::fromPercentEncoding(url.path().toUtf8()).endsWith(pathEnd);
    });
}

/// Does the drawing image `url` ask for the picture in the dark theme?
bool isDarkVariant(const QUrl &url)
{
    return QUrlQuery(url).queryItemValue(u"dark"_s) == u"1";
}

/// 5i. A drawing (docs/UI.md "Drawing editor"): a tap / click on its embed opens the drawing
/// editor; a stroke drawn with real input — a finger on the phone run ("Draw with finger" is on until a
/// stylus is seen), the mouse on the desktop — is saved by itself, its undo kept (the save coming
/// back is the editor's own, not a change to merge); an undo (the bar's button / Ctrl+Z) is saved
/// too; back on the page, the embed loads the drawing saved again (its URL's version). The embed is
/// the drawing image provider's picture in the app's theme: switching the app to the other theme
/// loads the other one at once; the editor's paper follows the app's theme too.
void checkDrawing(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *workspace = app->workspace();
    const QString path = workspace->saveAttachment(u"Szkic z wykładu.svg"_s, drawing::toSvg(drawing::Drawing()));
    const QString page = u"Wykład z rysunkiem.md"_s;
    check(!path.isEmpty() && workspace->writeFile(page, u"- Notatki z tablicy: ![[Szkic z wykładu.svg]]\n"_s),
          "a page embeds a new drawing");
    const auto fileDrawing = [&] { return drawing::readDrawing(workspace->readAttachment(path)); };
    const auto strokesInFile = [&] {
        const std::optional<drawing::Drawing> d = fileDrawing();
        return d ? int(d->strokes.size()) : -1;
    };
    const auto embedImage = [window] { return drawingEmbedImage(window, u"/Szkic z wykładu.svg"_s); };
    // An item of the window by name, topmost.
    const auto topNamed = [window](const QString &name) {
        return uidriver::topmost(window, [&name](QQuickItem *item) { return item->objectName() == name; });
    };
    app->openPage(page);
    check(waitFor([&] { return embedImage() && embedImage()->property("status").toInt() == 1; }, 5000),
          "the drawing's embed is shown");
    QQuickItem *image = embedImage();
    if (!image)
        return;
    const QUrl before = image->property("source").toUrl();
    check(before.query().startsWith(u"v="_s), "a drawing's URL carries its version");
    check(topNamed(u"embedDrawingBadge"_s) != nullptr, "a drawing's embed has the pen in its corner");
    {
        // The app's theme switched: the embed shows the drawing in the other one at once.
        AppSettings *settings = app->settings();
        const QString mode = settings->themeMode();
        const bool wasDark = isDarkVariant(before);
        const auto embedShows = [&](bool dark) {
            QQuickItem *again = embedImage();
            return again && isDarkVariant(again->property("source").toUrl()) == dark
                   && again->property("status").toInt() == 1;
        };
        settings->setThemeMode(wasDark ? u"light"_s : u"dark"_s);
        check(waitFor([&] { return embedShows(!wasDark); }, 5000),
              "the app's other theme shows the drawing's embed in that theme");
        settings->setThemeMode(mode);
        check(waitFor([&] { return embedShows(wasDark); }, 5000), "and back");
        image = embedImage();
        if (!image)
            return;
    }
    tapOrClick(window, pointIn(image), touch);
    check(waitFor([&] { return app->currentRoute().value(u"view"_s).toString() == u"drawing"; }),
          "a tap / click on the drawing opens the drawing editor");
    check(app->currentRoute().value(u"path"_s).toString() == path, "on that drawing");
    QQuickItem *canvas = nullptr;
    waitFor([&] {
        canvas = topNamed(u"drawingCanvas"_s);
        return canvas && canvas->width() > 100;
    });
    if (!canvas) {
        check(false, "the drawing editor shows its paper");
        return;
    }
    check(canvas->property("dark").toBool() == isDarkVariant(before) && canvas->property("theme").toString() == u"auto",
          "a new drawing's paper follows the app's theme");
    // Phones: the drawing's tool bar at the bottom takes the bottom navigation's place (no
    // keyboard involved: it stays away while the drawing is edited).
    QQuickItem *nav = window->findChild<QQuickItem *>(u"shellBottomNav"_s);
    const bool phone = window->width() < 900;
    if (phone) {
        check(nav && waitFor([&] { return !nav->isVisible(); }),
              "the drawing's tool bar at the bottom: the bottom navigation makes way");
        // With the bottom navigation's Menu gone, the top bar's ☰ (always there) opens the drawer.
        QObject *drawer = window->findChild<QObject *>(u"shellDrawer"_s);
        QQuickItem *menuButton = nullptr;
        waitFor([&] {
            menuButton = topNamed(u"topBarMenu"_s);
            return menuButton != nullptr;
        });
        check(menuButton && drawer, "where the drawing's bar replaces the bottom navigation the top bar shows ☰");
        if (menuButton && drawer) {
            tapOrClick(window, pointIn(menuButton), touch);
            check(waitFor([drawer] { return drawer->property("opened").toBool(); }, 3000),
                  "the drawing editor's ☰ opens the drawer");
            QMetaObject::invokeMethod(drawer, "close");
            check(waitFor([drawer] { return !drawer->property("visible").toBool(); }, 3000)
                          && app->currentRoute().value(u"view"_s).toString() == u"drawing",
                  "the drawer closes over the drawing editor, still open");
        }
        // A phone held upright: every tool, the swatch, "More" and "Done" on screen (two lines),
        // none behind the bar's edge.
        QStringList hidden;
        const auto allShown = [&] {
            hidden.clear();
            for (const QString &name : {u"drawingUndo"_s, u"drawingRedo"_s, u"drawingPen"_s, u"drawingHighlighter"_s,
                                        u"drawingEraser"_s, u"drawingSelect"_s, u"drawingShape"_s, u"drawingText"_s,
                                        u"drawingStyle"_s, u"drawingMore"_s, u"drawingDone"_s}) {
                QQuickItem *item = topNamed(name);
                if (!item || !uidriver::shown(item) || !uidriver::onScreen(window, item))
                    hidden.append(name);
            }
            return hidden.isEmpty();
        };
        if (!waitFor(allShown))
            qWarning("selftest: off screen on the drawing's tool bar: %s", qPrintable(hidden.join(u", "_s)));
        check(hidden.isEmpty(), "the drawing's tool bar shows all its buttons on a phone");
    }
    settle(100);
    const QPointF from = pointIn(canvas, 0.25, 0.4);
    const QPointF to = pointIn(canvas, 0.7, 0.45);
    if (touch)
        touchDrag(window, from, to - from);
    else
        mouseDrag(window, from, to);
    check(waitFor([&] { return canvas->property("strokeCount").toInt() == 1; }),
          touch ? "a finger draws a stroke (no stylus seen yet)" : "the mouse draws a stroke");
    check(waitFor([&] { return strokesInFile() == 1 && !canvas->property("modified").toBool(); }, 5000),
          "the stroke is saved by itself");
    check(canvas->property("canUndo").toBool(), "its own save keeps the undo history (no merge)");
    if (touch) {
        QQuickItem *undo = topNamed(u"drawingUndo"_s);
        if (undo)
            touchTap(window, pointIn(undo));
        check(undo != nullptr, "the bar at the bottom has Cofnij");
    } else {
        sendKey(window, Qt::Key_Z, Qt::ControlModifier);
    }
    check(waitFor([&] { return canvas->property("strokeCount").toInt() == 0; }), "Cofnij takes the stroke back");
    check(waitFor([&] { return strokesInFile() == 0; }, 5000), "the undo is saved too");
    QMetaObject::invokeMethod(canvas, "redo");
    check(waitFor([&] { return strokesInFile() == 1; }, 5000), "the redo is saved");

    // Shapes, the selection and text (drawshapes): a rectangle dragged out, selected and deleted
    // from the selection's bar, undone; on the desktop with the keys, text written on the paper.
    const auto tap = [&](QPointF at) {
        if (touch)
            touchTap(window, at);
        else
            mouseClick(window, at);
    };
    const QPointF corner = pointIn(canvas, 0.3, 0.6);
    const QPointF far = pointIn(canvas, 0.6, 0.75);
    if (touch) {
        if (QQuickItem *shape = topNamed(u"drawingShape"_s))
            touchTap(window, pointIn(shape));
    } else {
        sendKey(window, Qt::Key_R, Qt::NoModifier, u"r"_s);
    }
    check(waitFor([&] { return canvas->property("tool").toString() == u"rectangle"; }), "the rectangle tool");
    if (touch)
        touchDrag(window, corner, far - corner);
    else
        mouseDrag(window, corner, far);
    const auto elementTypes = [&] {
        QStringList types;
        const drawing::Drawing d = fileDrawing().value_or(drawing::Drawing());
        for (const drawing::Stroke &e : d.strokes)
            types.append(drawing::elementTypeName(e.type));
        return types;
    };
    check(waitFor([&] { return elementTypes() == QStringList{u"freedraw"_s, u"rectangle"_s}; }, 5000),
          "a rectangle dragged out is saved as Excalidraw's rectangle");
    if (touch) {
        if (QQuickItem *select = topNamed(u"drawingSelect"_s))
            touchTap(window, pointIn(select));
    } else {
        sendKey(window, Qt::Key_V, Qt::NoModifier, u"v"_s);
    }
    check(waitFor([&] { return canvas->property("tool").toString() == u"select"; }), "the select tool");
    // Clicked again: how it selects (lasso, rectangle); it stays marked as the tool in use.
    if (QQuickItem *select = topNamed(u"drawingSelect"_s)) {
        tap(pointIn(select));
        QQuickItem *lasso = nullptr;
        check(waitFor([&] { return (lasso = topNamed(u"drawingSelectLasso"_s)) != nullptr; }, 3000),
              "the select button clicked again offers how it selects");
        if (lasso) {
            tap(pointIn(lasso));
            check(waitFor([&] { return topNamed(u"drawingSelectLasso"_s) == nullptr; }, 3000),
                  "a choice closes the menu");
        }
        check(select->property("checked").toBool() && canvas->property("tool").toString() == u"select"
                      && canvas->property("selectMode").toString() == u"lasso",
              "the select button stays marked when clicked again");
    }
    tap(pointIn(canvas, 0.45, 0.6)); // on the rectangle's top edge: it alone
    check(waitFor([&] { return canvas->property("selectionCount").toInt() == 1; }), "a tap selects the rectangle");
    check(waitFor([&] {
              QQuickItem *bar = topNamed(u"drawingSelectionBar"_s);
              return bar && bar->isVisible();
          }),
          "the selection's bar is shown");
    if (QQuickItem *remove = topNamed(u"drawingSelectionDelete"_s))
        tap(pointIn(remove));
    check(waitFor([&] { return canvas->property("strokeCount").toInt() == 1; }), "Usuń on the bar deletes it");
    QMetaObject::invokeMethod(canvas, "undo");
    check(waitFor([&] { return canvas->property("strokeCount").toInt() == 2; }), "and Cofnij brings it back");
    if (!touch) {
        sendKey(window, Qt::Key_A, Qt::ControlModifier);
        check(waitFor([&] { return canvas->property("selectionCount").toInt() == 2; }), "Ctrl+A selects everything");
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return canvas->property("selectionCount").toInt() == 0; }), "Escape clears it");
        // A change just now (the 1.2 s save timer runs): the text written meanwhile is never cut
        // short by that save — the editor stays open and keeps the keys while the user pauses.
        QMetaObject::invokeMethod(canvas, "undo");
        QMetaObject::invokeMethod(canvas, "redo");
        sendKey(window, Qt::Key_T, Qt::NoModifier, u"t"_s);
        mouseClick(window, pointIn(canvas, 0.3, 0.2));
        QQuickItem *editor = nullptr;
        check(waitFor([&] {
                  editor = topNamed(u"drawingTextEditor"_s);
                  return editor && editor->hasActiveFocus();
              }),
              "a click with the text tool opens the text editor");
        const auto type = [&](const QString &text) {
            for (const QChar c : text)
                sendKey(window, c == u'Ć' ? Qt::Key_unknown : Qt::Key(c.toUpper().unicode()), Qt::NoModifier,
                        QString(c));
        };
        type(u"Ć"_s);
        settle(1800);
        check(editor && editor->hasActiveFocus() && canvas->property("textEditing").toBool()
                      && canvas->property("tool").toString() == u"text",
              "the save timer leaves a text being written alone");
        type(u"ma"_s);
        sendKey(window, Qt::Key_Escape);
        const auto texts = [&] {
            QStringList out;
            const drawing::Drawing d = fileDrawing().value_or(drawing::Drawing());
            for (const drawing::Stroke &e : d.strokes) {
                if (e.type == drawing::ElementType::Text)
                    out.append(e.text);
            }
            return out;
        };
        check(waitFor([&] { return texts() == QStringList{u"Ćma"_s}; }, 5000), "text written on the paper is saved");
        check(editor && !editor->hasActiveFocus(), "the keys go back to the drawing");
        // A text low on the paper, then the window shrinks under it (a browser's keyboard resizes
        // the page and reports no overlap): the view moves so the text stays on the paper.
        {
            const QSize full = window->size();
            canvas->setProperty("tool", u"text"_s);
            mouseClick(window, pointIn(canvas, 0.3, 0.85));
            check(waitFor([&] { return editor && editor->hasActiveFocus(); }), "a text opens low on the paper");
            const qreal paperHeight = canvas->height();
            window->resize(full.width(), full.height() * 2 / 3);
            check(waitFor([&] { return canvas->height() < paperHeight - full.height() / 4.0; }),
                  "the paper shrinks with the window");
            const auto onPaper = [&] {
                if (!editor) // (a failed step above: no crash, that check failed already)
                    return false;
                const QRectF e = editor->mapRectToScene(QRectF(0, 0, editor->width(), editor->height()));
                const QRectF c = canvas->mapRectToScene(QRectF(0, 0, canvas->width(), canvas->height()));
                return e.bottom() <= c.bottom() + 1 && e.top() >= c.top() - 1;
            };
            check(waitFor(onPaper, 3000), "a window shrinking under a text being written keeps the text on the paper");
            sendKey(window, Qt::Key_Escape);
            window->resize(full);
            settle(300);
            check(texts() == QStringList{u"Ćma"_s}, "an empty text writes nothing");
        }
        QMetaObject::invokeMethod(canvas, "undo");
    }
    QMetaObject::invokeMethod(canvas, "undo");
    canvas->setProperty("tool", u"pen"_s);
    check(waitFor([&] { return strokesInFile() == 1 && canvas->property("strokeCount").toInt() == 1; }, 5000),
          "back to the stroke alone");

    // Another device's version on disk the vault has not reported yet (a missed folder watch,
    // Android's shared storage): the save reads the file first and merges, never writes over it.
    QQuickItem *view = canvas;
    while (view && view->metaObject()->indexOfMethod("save()") < 0)
        view = view->parentItem();
    const auto writeBehind = [&](const drawing::Drawing &d) {
        QFile f(workspace->vault()->absolutePath(path));
        const bool ok = f.open(QIODevice::WriteOnly | QIODevice::Truncate) && f.write(drawing::toSvg(d)) > 0;
        f.close();
        return ok;
    };
    const auto drawStroke = [&](double y) {
        const QPointF a = pointIn(canvas, 0.25, y);
        const QPointF b = pointIn(canvas, 0.6, y + 0.02);
        if (touch)
            touchDrag(window, a, b - a);
        else
            mouseDrag(window, a, b);
    };
    drawing::Drawing theirs = fileDrawing().value_or(drawing::Drawing());
    drawing::Stroke remote;
    remote.id = u"kreskaZdalna"_s;
    remote.points = {{40, 400, 0.5}, {240, 420, 0.5}};
    theirs.strokes.append(remote);
    drawStroke(0.6);
    check(waitFor([&] { return canvas->property("strokeCount").toInt() == 2; }) && view
                  && canvas->property("modified").toBool() && writeBehind(theirs),
          "a stroke drawn here, another device's version written behind the vault's back");
    QVariant saved;
    if (view)
        uidriver::callQml(view, "save", {}, &saved);
    {
        const std::optional<drawing::Drawing> d = fileDrawing();
        const bool kept =
                d && std::ranges::any_of(d->strokes, [](const drawing::Stroke &s) { return s.id == u"kreskaZdalna"; });
        check(d && d->strokes.size() == 3 && kept && canvas->property("strokeCount").toInt() == 3,
              "the save merges a version not reported yet: both devices' strokes are in the file");
    }

    // A version Brulion cannot edit (a frame added in excalidraw.com): shown as it is, never
    // written over; what was drawn here is kept in a new file beside it.
    drawing::Drawing shapes = fileDrawing().value_or(drawing::Drawing());
    shapes.foreign.append(QJsonObject{{u"type"_s, u"frame"_s},
                                      {u"id"_s, u"ramka"_s},
                                      {u"x"_s, 10},
                                      {u"y"_s, 10},
                                      {u"width"_s, 50},
                                      {u"height"_s, 40},
                                      {u"name"_s, u"Ramka"_s}});
    const QByteArray shapesBytes = drawing::toSvg(shapes);
    drawStroke(0.8);
    check(waitFor([&] { return canvas->property("strokeCount").toInt() == 4; }) && writeBehind(shapes),
          "a stroke drawn here, an Excalidraw version with a frame written behind the vault's back");
    if (view)
        uidriver::callQml(view, "save", {}, &saved);
    check(workspace->readAttachment(path) == shapesBytes, "the version with the frame is not written over");
    check(view && view->property("status").toString() == u"readonly"_s, "and the editor shows it as it is");
    {
        const QString folder = paths::dirname(path);
        const QString stem = QFileInfo(path).completeBaseName();
        int copies = 0;
        for (const QString &name : QDir(workspace->vault()->absolutePath(folder)).entryList({u"*.svg"_s}, QDir::Files)) {
            const QString other = folder.isEmpty() ? name : folder + u'/' + name;
            if (other == path || !name.startsWith(stem))
                continue;
            const std::optional<drawing::Drawing> d = drawing::readDrawing(workspace->readAttachment(other));
            if (d && d->strokes.size() == 4 && drawing::editable(*d))
                ++copies;
        }
        check(copies == 1, "what was drawn here is kept in a copy beside it");
    }
    app->back();
    check(waitFor([&] {
              QQuickItem *again = embedImage();
              return again && again->property("source").toUrl() != before && again->property("status").toInt() == 1;
          },
                  5000),
          "back on the page, the embed shows the drawing saved again");
    if (phone)
        check(nav && waitFor([&] { return nav->isVisible(); }), "back on the page, the bottom navigation too");
    app->goHome();
}

/// 5r. A picture in a dark theme lies on a light backing (AppSettings.lightPictureBacking): its
/// embed in a note and the picture view put one under the painted picture — a transparent diagram's
/// dark lines would vanish into the dark page — none in the light theme or with the setting off;
/// a note's own `jasne-tlo` option wins over the setting.
void checkPictureBacking(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *workspace = app->workspace();
    AppSettings *settings = app->settings();
    const QString mode = settings->themeMode();
    const bool wasOn = settings->lightPictureBacking();
    const QString page = u"Plan na jasnym tle.md"_s;
    check(workspace->writeFile(page, u"Przezroczysty plan:\n\n![[plan-mieszkania.svg]]\n"_s),
          "a page embeds a picture");
    const auto shown = [window](const char *name) {
        return uidriver::topmost(window, [name](QQuickItem *item) {
            return item->objectName() == QLatin1StringView(name) && item->isVisible();
        });
    };
    const auto embedImage = [window] {
        return uidriver::topmost(window, [](QQuickItem *item) {
            return item->objectName() == u"embedImage" && item->property("status").toInt() == 1
                   && item->property("source").toUrl().path().endsWith(u"/plan-mieszkania.svg"_s);
        });
    };
    // The backing named `backing` is shown exactly under the painted picture, or hidden.
    const auto backingIs = [&](const char *backing, const std::function<QQuickItem *()> &image, bool expected) {
        return waitFor([&] {
            QQuickItem *b = shown(backing);
            QQuickItem *img = image();
            if (!expected)
                return b == nullptr && img != nullptr;
            if (!b || !img)
                return false;
            const QSizeF painted(img->property("paintedWidth").toReal(), img->property("paintedHeight").toReal());
            const QPointF at = img->mapToItem(b->parentItem(),
                                              QPointF((img->width() - painted.width()) / 2,
                                                      (img->height() - painted.height()) / 2));
            return painted.width() > 0 && std::abs(b->width() - painted.width()) < 0.5
                   && std::abs(b->height() - painted.height()) < 0.5 && std::abs(b->x() - at.x()) < 0.5
                   && std::abs(b->y() - at.y()) < 0.5;
        });
    };
    const auto themes = [&](const char *backing, const std::function<QQuickItem *()> &image, const char *what) {
        const auto say = [what](const char *rest) { return QByteArray(QByteArray(what) + rest); };
        settings->setLightPictureBacking(true);
        settings->setThemeMode(u"dark"_s);
        check(backingIs(backing, image, true), say(": a light backing under the picture in the dark theme").constData());
        settings->setLightPictureBacking(false);
        check(backingIs(backing, image, false), say(": none with the setting off").constData());
        settings->setLightPictureBacking(true);
        settings->setThemeMode(u"light"_s);
        check(backingIs(backing, image, false), say(": none in the light theme").constData());
    };
    app->openPage(page);
    check(waitFor([&] { return embedImage() != nullptr; }, 5000), "the embedded picture is shown");
    themes("embedPictureBacking", embedImage, "an embedded picture");
    // The note's own option (`jasne-tlo`, "Note options") wins over the device's setting.
    const QString own = u"Plan bez jasnego tła.md"_s;
    check(workspace->writeFile(own, u"---\njasne-tlo: nie\n---\n![[plan-mieszkania.svg]]\n"_s)
                  && workspace->writeFile(page, u"---\njasne-tlo: tak\n---\n![[plan-mieszkania.svg]]\n"_s),
          "two notes set their own light backing");
    settings->setThemeMode(u"dark"_s);
    settings->setLightPictureBacking(false);
    app->openPage(page);
    check(backingIs("embedPictureBacking", embedImage, true), "a note's own option on: a backing with the setting off");
    settings->setLightPictureBacking(true);
    app->openPage(own);
    check(backingIs("embedPictureBacking", embedImage, false), "a note's own option off: none with the setting on");
    app->openPage(u"assets/plan-mieszkania.svg"_s);
    const auto pictureImage = [window] {
        return uidriver::topmost(window, [](QQuickItem *item) {
            return item->objectName() == u"pictureImage" && item->isVisible() && item->property("status").toInt() == 1;
        });
    };
    check(waitFor([&] { return pictureImage() != nullptr; }, 5000), "the picture opens on its own");
    themes("pictureBacking", pictureImage, "the picture view");
    settings->setThemeMode(mode);
    settings->setLightPictureBacking(wasOn);
    app->goHome();
    workspace->deleteForever(workspace->deletePage(page));
    workspace->deleteForever(workspace->deletePage(own));
}

/// 5j. A drawing another program wrote (excalidraw.com frames its strokes with its own margins):
/// its embed has the shape of the file's own size from the start, the picture of the drawing image
/// provider the same — nothing below it moves when it has loaded — and keeps it while the app's
/// theme switches (the picture of the other theme loads behind the shown one).
void checkDrawingFrame(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *workspace = app->workspace();
    drawing::Drawing d;
    drawing::Stroke s;
    s.id = u"kreskaŻółwia"_s;
    s.points = {{40, 60, 0.5}, {120, 90, 0.5}, {240, 70, 0.5}};
    d.strokes = {s};
    QByteArray bytes = drawing::toSvg(d);
    const QRectF rect = drawing::pictureRect(d);
    const int w = int(rect.width());
    const int h = int(rect.height());
    // The root of another program: the same scene in a wider frame.
    const int ownWidth = w + 96;
    const auto rootOf = [h](int width) -> QByteArray {
        return "viewBox=\"0 0 " + QByteArray::number(width) + ' ' + QByteArray::number(h) + "\" width=\""
               + QByteArray::number(width) + "\" height=\"" + QByteArray::number(h) + '"';
    };
    const QByteArray root = rootOf(w);
    check(bytes.contains(root), "a drawing's root names its picture's size");
    bytes.replace(root, rootOf(ownWidth));
    const QString path = workspace->saveAttachment(u"Rysunek z innego programu.svg"_s, bytes);
    const QString page = u"Szkic z excalidraw.com.md"_s;
    check(!path.isEmpty() && workspace->writeFile(page, u"Przed rysunkiem\n\n![[Rysunek z innego programu.svg]]\n"_s),
          "a page embeds a drawing whose file names another frame");
    const auto embedImage = [window] { return drawingEmbedImage(window, u"/Rysunek z innego programu.svg"_s); };
    app->openPage(page);
    check(waitFor([&] { return embedImage() && embedImage()->property("status").toInt() == 1; }, 5000),
          "the embed of a drawing from another program is shown");
    QQuickItem *image = embedImage();
    QQuickItem *frame = image ? image->parentItem() : nullptr;
    if (!frame || frame->objectName() != u"embedPicture") {
        check(false, "the drawing's picture has its frame");
        return;
    }
    settle(100);
    const QSizeF shown = frame->size();
    const double own = double(ownWidth) / h;
    const double picture =
            image->property("implicitWidth").toDouble() / std::max(1.0, image->property("implicitHeight").toDouble());
    std::fprintf(stderr, "selftest: the frame %.0f x %.0f, the file %d x %d, the picture %.3f\n", shown.width(),
                 shown.height(), ownWidth, h, picture);
    check(std::abs(shown.width() / shown.height() - own) < 0.02 * own && std::abs(picture - own) < 0.02 * own,
          "the embed and its picture have the shape of the file's own size");
    AppSettings *settings = app->settings();
    const QString mode = settings->themeMode();
    const bool wasDark = isDarkVariant(image->property("source").toUrl());
    bool moved = false;
    const auto showsTheme = [&](bool dark) {
        QQuickItem *again = embedImage();
        if (!again || !again->parentItem())
            return false;
        moved = moved || again->parentItem()->size() != shown;
        return isDarkVariant(again->property("source").toUrl()) == dark && again->property("status").toInt() == 1;
    };
    settings->setThemeMode(wasDark ? u"light"_s : u"dark"_s);
    const bool switched = waitFor([&] { return showsTheme(!wasDark); }, 5000);
    settings->setThemeMode(mode);
    const bool back = waitFor([&] { return showsTheme(wasDark); }, 5000);
    check(switched && back && !moved, "the embed keeps its size while the app's theme switches");
    app->goHome();
}

/// 5r. Pictures hold their pixels only near the view (docs/UI.md "Pictures hold their pixels only
/// near the view"): a page of thirty photos is created whole — every frame at its final size, from
/// the file's header — yet only the frames within reach of the window load their picture, decoded
/// for the frame and not at the file's size; at the page's end the last ones load and the first
/// ones let go, and nothing moved meanwhile: the page is as tall as it was.
void checkPicturesNearTheView(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *workspace = app->workspace();
    // A photo larger than any frame (and than what the frame asks the decoder for).
    QImage photo(2400, 1800, QImage::Format_RGB32);
    for (int y = 0; y < photo.height(); ++y) {
        auto *line = reinterpret_cast<QRgb *>(photo.scanLine(y));
        for (int x = 0; x < photo.width(); ++x)
            line[x] = qRgb(x * 255 / photo.width(), y * 255 / photo.height(), 120);
    }
    QByteArray bytes;
    QBuffer buffer(&bytes);
    const bool encoded = buffer.open(QIODevice::WriteOnly) && photo.save(&buffer, "JPG", 80);
    const QString path = encoded ? workspace->saveAttachment(u"Zdjęcie ze szlaku.jpg"_s, bytes) : QString();
    constexpr int Count = 30;
    QString text;
    for (int i = 1; i <= Count; ++i)
        text += u"Dzień %1 na szlaku — żółta gęś\n\n![[Zdjęcie ze szlaku.jpg]]\n\n"_s.arg(i);
    const QString page = u"Album ze szlaku.md"_s;
    check(!path.isEmpty() && workspace->writeFile(page, text), "a page embeds thirty photos");
    // The frames of the page shown, from its top (kept views are hidden: not among them).
    const auto frames = [window] {
        QList<QQuickItem *> found =
                uidriver::matching(window, [](QQuickItem *item) { return item->objectName() == u"embedPicture"; });
        std::ranges::sort(found, {}, [](QQuickItem *item) { return item->mapToScene(QPointF(0, 0)).y(); });
        return found;
    };
    const auto imageOf = [](QQuickItem *frame) -> QQuickItem * {
        const QList<QQuickItem *> children = frame->childItems();
        const auto it = std::ranges::find(children, u"embedImage"_s, &QQuickItem::objectName);
        return it == children.cend() ? nullptr : *it;
    };
    constexpr int Null = 0, Ready = 1; // Image.status
    const auto status = [&imageOf](QQuickItem *frame) {
        QQuickItem *image = imageOf(frame);
        return image ? image->property("status").toInt() : -1;
    };
    app->openPage(page);
    // (Every row placed by its list, one under the other: a row still being created in the
    // background sits at the list's top until then, among the first ones.)
    const auto placed = [&frames] {
        const QList<QQuickItem *> found = frames();
        if (found.size() != Count)
            return false;
        for (qsizetype i = 1; i < found.size(); ++i) {
            const qreal above = found.at(i - 1)->mapToScene(QPointF(0, 0)).y();
            if (found.at(i)->mapToScene(QPointF(0, 0)).y() < above + found.at(i - 1)->height())
                return false;
        }
        return true;
    };
    check(waitFor(placed, 20000), "every picture of the page has its frame");
    const QList<QQuickItem *> all = frames();
    if (all.size() != Count) {
        std::fprintf(stderr, "selftest: %d picture frames\n", int(all.size()));
        app->goHome();
        return;
    }
    QQuickItem *first = all.first();
    QQuickItem *last = all.last();
    QQuickItem *list = enclosingFlickable(first);
    check(list && waitFor([&] { return status(first) == Ready; }, 10000), "the pictures in the window are shown");
    if (!list) {
        app->goHome();
        return;
    }
    const QSizeF shown = first->size();
    const bool sameSize = std::ranges::all_of(all, [&shown](QQuickItem *frame) { return frame->size() == shown; });
    check(sameSize && shown.height() > 100, "every frame has its final size at once, from the file's header");
    const auto loaded = [&] { return int(std::ranges::count(all, Ready, status)); };
    const int atTop = loaded();
    std::fprintf(stderr, "selftest: %d of %d pictures loaded at the page's top, frames %.0f x %.0f\n", atTop, Count,
                 shown.width(), shown.height());
    check(atTop >= 1 && atTop <= Count / 2, "only the pictures near the window are loaded");
    check(status(last) == Null && imageOf(last)->property("source").toUrl().isEmpty(),
          "a picture far below the window holds no pixels");
    {
        // Decoded for its frame: at least what the frame shows, a step more at most.
        QQuickItem *image = imageOf(first);
        const QSize asked = image->property("sourceSize").toSize();
        const double longer = std::max(shown.width(), shown.height()) * window->effectiveDevicePixelRatio();
        const double decoded =
                std::max(image->property("implicitWidth").toDouble(), image->property("implicitHeight").toDouble());
        std::fprintf(stderr, "selftest: a frame of %.0f device pixels asks for %d x %d, decoded %.0f\n", longer,
                     asked.width(), asked.height(), decoded);
        check(asked.width() == asked.height() && asked.width() >= longer - 1 && asked.width() <= longer * 1.25 + 64
                      && asked.width() < 2048 && decoded > 0 && decoded <= asked.width(),
              "a photo is decoded for its frame, not at the file's size");
    }
    const double tall = list->property("contentHeight").toDouble();
    const double top = list->property("originY").toDouble();
    const qint64 releases = brulion::ui::NearView::releases();
    list->setProperty("contentY", top + tall - list->height());
    check(waitFor([&] { return status(last) == Ready && status(first) == Null; }, 10000),
          "at the page's end the last pictures load and the first ones let go");
    check(brulion::ui::NearView::releases() > releases && loaded() <= Count / 2,
          "what scrolled out of reach was let go");
    settle(100);
    const bool still = std::ranges::all_of(all, [&shown](QQuickItem *frame) { return frame->size() == shown; });
    check(still && std::abs(list->property("contentHeight").toDouble() - tall) < 0.5,
          "no row moved while pictures came and went: the page is as tall as it was");
    list->setProperty("contentY", top);
    check(waitFor([&] { return status(first) == Ready && status(last) == Null; }, 10000),
          "back at the top the first pictures are there again");

    // A thin picture: decoded for its frame, its short side is a few pixels, rounded (2000 × 40 as
    // 768 × 15) — still the file's shape. Taken for another shape it was decoded at its natural
    // size, agreed with its header again, was decoded for its frame, and so on for good.
    QImage banner(2000, 40, QImage::Format_RGB32);
    banner.fill(QColor(40, 120, 90));
    QByteArray bannerBytes;
    QBuffer bannerBuffer(&bannerBytes);
    const bool bannerEncoded = bannerBuffer.open(QIODevice::WriteOnly) && banner.save(&bannerBuffer, "PNG");
    const QString bannerPath =
            bannerEncoded ? workspace->saveAttachment(u"Baner ze szlaku.png"_s, bannerBytes) : QString();
    const QString bannerPage = u"Baner ze szlaku.md"_s;
    check(!bannerPath.isEmpty() && workspace->writeFile(bannerPage, u"Baner\n\n![[Baner ze szlaku.png]]\n"_s),
          "a page embeds a thin banner");
    app->openPage(bannerPage);
    QQuickItem *bannerFrame = nullptr;
    check(waitFor(
                  [&] {
                      const QList<QQuickItem *> shown = frames();
                      bannerFrame = shown.size() == 1 ? shown.first() : nullptr;
                      return bannerFrame && status(bannerFrame) == Ready;
                  },
                  10000),
          "the banner is shown");
    if (bannerFrame) {
        QQuickItem *image = imageOf(bannerFrame);
        const QSize asked = image->property("sourceSize").toSize();
        const QSizeF frameSize = bannerFrame->size();
        // (Looked at again and again for a while: the size it asks for must not come and go.)
        bool steady = true;
        waitFor(
                [&] {
                    steady = steady && image->property("sourceSize").toSize() == asked
                             && bannerFrame->size() == frameSize;
                    return false;
                },
                400);
        std::fprintf(stderr, "selftest: the banner's frame %.0f x %.0f asks for %d x %d\n", frameSize.width(),
                     frameSize.height(), asked.width(), asked.height());
        check(steady && status(bannerFrame) == Ready && asked.width() < 2048 && frameSize.height() > 0
                      && std::abs(frameSize.width() / frameSize.height() - 50.0) < 5.0,
              "a thin picture keeps its frame's decode size and its file's shape");
    }
    app->goHome();
}

/// 5e. The default reminder time in the notebook's settings, set on the clock: saved at once, and
/// the field keeps following the notebook's config afterwards — a value synced from another
/// device shows (assigning the picked text once ended that binding: the field kept the old value
/// and wrote it back with the next edit).
void checkSettingsClock(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *workspace = app->workspace();
    const QString key = u"defaultReminderTime"_s;
    const QString original = workspace->vaultConfig().value(key).toString();
    const auto configValue = [&] { return workspace->vaultConfig().value(key).toString(); };
    // Through the visual tree: the section is a Loader's item. Shown, but maybe scrolled out of
    // the view.
    const auto named = [window](const QString &name) { return shownNamed(window->contentItem(), name); };
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"vault"_s}});
    QQuickItem *field = nullptr;
    QQuickItem *button = nullptr;
    check(waitFor([&] {
              field = named(u"defaultReminderTimeField"_s);
              button = named(u"defaultReminderTimeClock"_s);
              return field && button && field->property("text").toString() == original;
          }),
          "the notebook settings show the default reminder time and its clock button");
    QObject *dialog = button ? button->findChild<QObject *>(u"defaultReminderTimeDialog"_s) : nullptr;
    if (!field || !button || !dialog) {
        check(false, "the default reminder time has its clock");
        return;
    }
    QMetaObject::invokeMethod(button, "clicked");
    check(waitFor([&] { return dialog->property("opened").toBool(); }), "the clock button opens the clock");
    auto *picker = dialog->property("picker").value<QQuickItem *>();
    uidriver::callQml(picker, "commitTime", {7, 35});
    QMetaObject::invokeMethod(dialog, "tryAccept");
    check(waitFor([&] { return configValue() == u"07:35" && field->property("text").toString() == u"07:35"; }),
          "a time picked on the clock is saved as the default reminder time");
    waitFor([&] { return !dialog->property("visible").toBool(); });
    bool saved = false;
    const auto report = [&](bool ok) {
        if (!ok)
            std::fprintf(stderr, "selftest: config saved %d, config value %s, field %s\n", int(saved),
                         qPrintable(configValue()), qPrintable(field->property("text").toString()));
        return ok;
    };
    saved = workspace->setConfig({{key, u"10:05"_s}});
    check(report(waitFor([&] { return field->property("text").toString() == u"10:05"; })),
          "after a clock pick the field still follows the notebook's config (a synced change shows)");
    saved = workspace->setConfig({{key, original}});
    check(report(waitFor([&] { return field->property("text").toString() == original; }) && configValue() == original),
          "the default reminder time is back");
    app->goHome();
}

/// Narrow windows: the settings start on the list of their sections (the notebook's row, the
/// sections in groups); a tap on a row opens its section as a step of the history — Back returns
/// to the list, and Back again leaves the settings; a route to a section shows it at once.
/// Wide windows: Settings opened without a section shows the one shown last on this device,
/// Appearance at first — not General's two rows (docs/UX-BENCHMARK.md "Round 3").
void checkSettingsOpensWhereLeft(QQuickWindow *window, AppController *app, const Check &check)
{
    AppSettings *settings = app->settings();
    const auto shownSection = [window] {
        QQuickItem *view = findShown(window->contentItem(), [](QQuickItem *i) { return isA(i, "SettingsView"); });
        return view ? view->property("section").toString() : QString();
    };
    settings->setValue(u"ui/settings/section"_s, QString());
    app->navigate({{u"view"_s, u"settings"_s}});
    check(waitFor([&] { return shownSection() == u"appearance"; }),
          qPrintable(u"Settings open on Appearance at first: "_s + shownSection()));
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"editor"_s}});
    waitFor([&] { return shownSection() == u"editor"; });
    app->goHome();
    waitFor([app] { return app->currentView() == u"journals"; });
    app->navigate({{u"view"_s, u"settings"_s}});
    check(waitFor([&] { return shownSection() == u"editor"; }),
          qPrintable(u"and again on the section shown last: "_s + shownSection()));
    settings->setValue(u"ui/settings/section"_s, QString());
    app->goHome();
}

void checkSettingsHome(QQuickWindow *window, AppController *app, const Check &check)
{
    const auto named = [window](const QString &name) { return shownNamed(window->contentItem(), name); };
    const auto section = [app] { return app->currentRoute().value(u"section"_s).toString(); };
    app->goHome();
    waitFor([app] { return app->currentView() == u"journals"; });
    app->navigate({{u"view"_s, u"settings"_s}});
    QQuickItem *backups = nullptr;
    check(waitFor([&] {
              backups = named(u"settingsHomeRow-backups"_s);
              return backups && named(u"settingsHomeRow-vault"_s) && named(u"settingsHomeRow-appearance"_s)
                     && named(u"defaultReminderTimeField"_s) == nullptr;
          }),
          "a phone's settings start on the list of their sections, no section's rows yet");
    check(named(u"settingsHomeRow-shortcuts"_s) == nullptr, "a touch screen's list has no keyboard shortcuts");
    QQuickItem *vault = named(u"settingsHomeRow-vault"_s);
    if (!vault || !uidriver::onScreen(window, vault)) {
        check(false, "the notebook's card is on screen");
        return;
    }
    settle(200);
    touchTap(window, pointIn(vault));
    check(waitFor([&] {
              return section() == u"vault" && named(u"defaultReminderTimeField"_s) != nullptr
                     && named(u"settingsHome"_s) == nullptr;
          }),
          "a tap on the notebook's card opens its section, alone on the screen");
    app->back();
    check(waitFor([&] { return app->currentView() == u"settings" && section().isEmpty() && named(u"settingsHome"_s); }),
          "Back returns to the list of sections");
    app->back();
    check(waitFor([app] { return app->currentView() == u"journals"; }), "Back again leaves the settings");
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"vault"_s}});
    check(waitFor([&] { return named(u"defaultReminderTimeField"_s) != nullptr && named(u"settingsHome"_s) == nullptr; }),
          "a route to a section shows that section at once");
    app->goHome();
}

/// The page editor shown under `root` with its controller (a loaded page), else {nullptr, nullptr}.
std::pair<QQuickItem *, QObject *> shownPageEditor(QQuickWindow *window, QQuickItem *root, const QString &path)
{
    const QList<QQuickItem *> editors = window->findChildren<QQuickItem *>(u"pageEditor"_s);
    for (QQuickItem *e : editors) {
        auto *c = e->property("controller").value<QObject *>();
        if (c && c->property("path").toString() == path && c->property("loaded").toBool() && shown(e)
            && (!root || root->isAncestorOf(e)))
            return {e, c};
    }
    return {nullptr, nullptr};
}

/// The editing toolbar's slot of `editor` (docked on another item in the journal stream), if shown.
QQuickItem *toolbarSlotOf(QQuickWindow *window, QQuickItem *editor)
{
    const QList<QQuickItem *> slots = window->findChildren<QQuickItem *>(u"editToolbarSlot"_s);
    const auto it = std::ranges::find_if(
            slots, [editor](const QQuickItem *slot) { return slot->isVisible() && editor->isAncestorOf(slot); });
    return it == slots.cend() ? nullptr : *it;
}

/// Find and replace (docs/UI.md "Find and replace"): the bar in a page with real keys and taps, source
/// mode, the journal stream, and the notebook-wide view with its ticks, confirmation and Undo.
/// Vim keys (docs/UI.md "Vim mode"): the setting on, real keys typed into a page — motions,
/// cw with Polish letters, dd, u, a visual line selection over blocks, :s — then into source mode;
/// the mode shown (the status bar on desktops, the view's corner on phones); off again.
void checkVimKeys(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const QString note = u"Vim w notatce.md"_s;
    ws->writeFile(note, u"- Zażółć gęślą jaźń\n- drugi wiersz\n- trzeci wiersz\n- czwarty\n"_s);
    app->settings()->setVimMode(true);
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, note}});
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
    QObject *controller = controllerOf(editor);
    check(controller != nullptr, "Vim: the page is open");
    if (!controller) {
        app->settings()->setVimMode(false);
        return;
    }
    const auto text = [&] { return controller->property("sourceText").toString(); };
    const auto keys = [&](const QString &chars) {
        for (const QChar ch : chars) {
            if (ch == u'\x1b')
                sendKey(window, Qt::Key_Escape);
            else if (ch == u'\r')
                sendKey(window, Qt::Key_Return);
            else
                sendKey(window, 0, Qt::NoModifier, QString(ch));
        }
    };
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    uidriver::callQml(editor, "startEditing", {QVariant(0), QVariant(0)});
    QQuickItem *edit = nullptr;
    check(waitFor([&] {
              edit = editor->property("activeEditor").value<QQuickItem *>();
              return edit && edit->hasActiveFocus();
          }),
          "Vim: the first block is edited");
    check(waitFor([&] { return edit && edit->property("readOnly").toBool(); }),
          "Vim: normal mode — the text takes no typing");
    // The mode where it is shown: the status bar (desktop) or the view's corner (phones).
    QQuickItem *status = nullptr;
    check(waitFor([&] {
              status = named(touch ? u"pageVimStatus"_s : u"statusBarVim"_s);
              return status != nullptr;
          }),
          "Vim: the mode is shown");
    keys(u"wcwżółwia\x1b"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- drugi wiersz\n- trzeci wiersz\n- czwarty\n"_s; }),
          "Vim: w, cw and Polish letters typed in insert mode");
    keys(u"jdd"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- trzeci wiersz\n- czwarty\n"_s; }),
          "Vim: dd removes the block");
    keys(u"u"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- drugi wiersz\n- trzeci wiersz\n- czwarty\n"_s; }),
          "Vim: u brings it back");
    keys(u"Vj"_s);
    check(waitFor([&] {
              return editor->property("vimSession").value<QObject *>()->property("mode").toString() == u"visualLine"_s;
          }),
          "Vim: V starts a visual line selection");
    keys(u"d"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }),
          "Vim: a visual line selection over two blocks is deleted");
    keys(u":%s/ż/rz/g\r"_s);
    check(waitFor([&] { return text() == u"- Zarzółć rzółwia jaźń\n- czwarty\n"_s; }),
          "Vim: :%s over the page, plain text");
    keys(u"u"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }), "Vim: one u undoes the :s");
    // Numbers: Ctrl+A is Vim's here, not select all.
    keys(u"ggA 7\x1b"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń 7\n- czwarty\n"_s; }), "Vim: A types a number");
    sendKey(window, Qt::Key_A, Qt::ControlModifier, QString(QChar(1)));
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń 8\n- czwarty\n"_s; }), "Vim: Ctrl+A adds to the number");
    keys(u"uu"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }), "Vim: both steps are undone");
    // H M L go by what the view shows (both blocks are in it), a macro is one undo step.
    keys(u"Lx"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- zwarty\n"_s; }), "Vim: L goes to the view's last block");
    keys(u"Hx"_s);
    check(waitFor([&] { return text() == u"- ażółć żółwia jaźń\n- zwarty\n"_s; }), "Vim: H goes to the view's first block");
    keys(u"uu"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }), "Vim: undone");
    keys(u"ggqqA!\x1bjq@q"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń!\n- czwarty!\n"_s; }), "Vim: a macro is recorded and played");
    keys(u"u"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń!\n- czwarty\n"_s; }), "Vim: a played macro is one undo step");
    keys(u"u"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }), "Vim: the recorded keys' step is undone");

    // Source mode: the same keys over the page's text.
    app->requestUiAction(u"toggleSourceMode"_s);
    QQuickItem *source = nullptr;
    check(waitFor([&] {
              QQuickItem *focus = window->activeFocusItem();
              if (focus && focus->property("textDocument").isValid() && controller->property("sourceMode").toBool())
                  source = focus;
              return source != nullptr;
          }),
          "Vim: source mode has the keyboard");
    if (source) {
        check(waitFor([&] { return source->property("readOnly").toBool(); }), "Vim: source mode starts in normal mode");
        keys(u"ggjdd"_s);
        check(waitFor([&] { return source->property("text").toString() == u"- Zażółć żółwia jaźń\n"_s; }),
              "Vim: dd removes a line of the source");
        keys(u"u"_s);
        check(waitFor([&] { return source->property("text").toString() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }),
              "Vim: u in the source");
        keys(u"ggAx\x1b"_s);
        check(waitFor([&] { return source->property("text").toString() == u"- Zażółć żółwia jaźńx\n- czwarty\n"_s; }),
              "Vim: A types at the line's end in the source");
        keys(u"x"_s);
        app->requestUiAction(u"toggleSourceMode"_s);
        check(waitFor([&] { return !controller->property("sourceMode").toBool(); }), "Vim: back to the blocks");
        check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty\n"_s; }),
              "Vim: the source's edits are the page's");
    }
    // Off: keys type again.
    app->settings()->setVimMode(false);
    uidriver::callQml(editor, "startEditing", {QVariant(1), QVariant(-1)});
    check(waitFor([&] {
              edit = editor->property("activeEditor").value<QQuickItem *>();
              return edit && edit->hasActiveFocus() && !edit->property("readOnly").toBool();
          }),
          "Vim off: the block takes typing");
    typeChars(window, u"!"_s);
    check(waitFor([&] { return text() == u"- Zażółć żółwia jaźń\n- czwarty!\n"_s; }), "Vim off: a key types");
    uidriver::callQml(editor, "stopEditing", {QVariant(false)});
    app->goHome();
}

void checkFindAndReplace(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const QString note = u"Szukanie żółwia.md"_s;
    const QString other = u"Szukanie inne.md"_s;
    ws->writeFile(note, u"- pierwszy żółw\n\t- ukryty ŻÓŁW\n- bez niczego\n- ostatni zolw\n"_s);
    ws->writeFile(other, u"- zolw w innej notatce\n"_s);
    app->navigate({ { u"view"_s, u"page"_s }, { u"path"_s, note } });
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
    QObject *controller = controllerOf(editor);
    check(controller != nullptr, "the page to search is open");
    if (!controller)
        return;
    const auto text = [&] { return controller->property("sourceText").toString(); };
    // Ctrl+F and Ctrl+E as Shortcut objects (the keyboard's way: tst_remote_control_qml) ask the
    // same actions.
    const auto shortcut = [&](int key) {
        if (key == Qt::Key_F)
            app->requestUiAction(u"findInNote"_s);
        else
            app->requestUiAction(u"toggleSourceMode"_s);
        settle(100);
    };
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const auto press = [&](const QString &name) {
        if (QQuickItem *item = named(name))
            tapOrClick(window, pointIn(item), touch);
    };
    // A parent's fold arrow shows without the pointer on its block (the UX benchmark's round 5:
    // "only appears on hover"), in ink muted at rest (round 6: ink faint, 3.6:1, read as missing).
    QObject *themeObject = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
    if (!touch)
        mouseMove(window, QPointF(1, 1));
    check(waitFor([&] {
              QQuickItem *arrow = named(u"foldArrow"_s);
              QQuickItem *icon = named(u"foldArrowIcon"_s);
              return arrow && icon && arrow->opacity() == 1.0 && themeObject
                     && icon->property("color").value<QColor>() == themeObject->property("fgMuted").value<QColor>()
                     // A 2-px stroke at 16 px (round 7: the 1.2-px chevron read as "only on hover").
                     && icon->property("name").toString() == u"chevron-right-bold"
                     && icon->property("size").toReal() >= 16;
          }),
          "the parent's fold arrow is shown at rest, not only on hover, in ink muted, 16 px with a 2-px stroke");
    QMetaObject::invokeMethod(controller, "toggleFold", Q_ARG(int, 0)); // the second block hidden
    // The folded block says what it hides: a "1 hidden" pill after its text (the UX benchmark's
    // rounds 3 and 4), at Label size or more. (Right after the short text "pierwszy żółw", not at
    // the far end of its line.)
    const QString oneHidden = QCoreApplication::translate("BlockDelegate", "%n hidden", "", 1);
    const auto themeInt = [themeObject](const char *name) { return themeObject ? themeObject->property(name).toInt() : 0; };
    check(waitFor([&] {
              QQuickItem *count = named(u"foldCount"_s);
              QQuickItem *pill = named(u"foldCountPill"_s);
              return count && pill && count->property("text").toString() == oneHidden
                     && count->property("font").value<QFont>().pixelSize() >= themeInt("textSm")
                     && pill->width() > count->width()
                     && count->mapToScene(QPointF(0, 0)).x() < editor->mapToScene(QPointF(editor->width() * 0.6, 0)).x();
          }),
          qPrintable(u"the folded block counts what it hides in a pill right after its text: "_s + oneHidden));

    // Ctrl+F opens the bar, the query goes to the nearest match; focus stays in the field.
    shortcut(Qt::Key_F);
    QQuickItem *field = nullptr;
    check(waitFor([&] { return (field = named(u"findField"_s)) != nullptr; }), "the find bar opens");
    if (!field)
        return;
    check(waitFor([&] { return field->hasActiveFocus(); }), "the find field has the keyboard");
    typeChars(window, u"zolw"_s);
    QQuickItem *status = nullptr;
    check(waitFor([&] {
              status = named(u"findStatus"_s);
              return status && status->property("text").toString().contains(u'3');
          }, 3000),
          "the bar counts three matches, without Polish letters and letter case");
    // The count in its own slot, apart from the field, at Body size (UX benchmark round 6: "the
    // '1 of 4' counter squeezed against the field").
    {
        qreal gap = 0;
        const bool slotted = waitFor([&] {
            QQuickItem *slot = named(u"findStatusSlot"_s);
            if (!slot || !status)
                return false;
            gap = slot->mapToScene(QPointF(0, 0)).x() - field->mapToScene(QPointF(field->width(), 0)).x();
            return gap >= themeInt("space2") && status->property("font").value<QFont>().pixelSize() >= themeInt("textBase")
                   && slot->width() >= status->property("contentWidth").toReal() + 2 * themeInt("space3") - 1;
        });
        check(slotted, qPrintable(u"the count has its own padded slot a step from the field (gap %1 px)"_s.arg(gap)));
    }
    check(waitFor([&] { return controller->property("editingRow").toInt() == 0; }), "the first match is being shown");
    check(field->hasActiveFocus(), "going to a match leaves the keyboard in the field");
    // The matches in the search results' amber (Theme.mark), the current one — the edited block's
    // selection — in the stronger amber (markStrong), not the selection's blue (UX benchmark round
    // 7, `search`: "a thin outline plus a low-contrast blue tint, easy to miss").
    if (themeObject) {
        const QColor mark = themeObject->property("mark").value<QColor>();
        const QColor strong = themeObject->property("markStrong").value<QColor>();
        check(waitFor([&] {
                  QObject *inline_ = editor->property("activeEditor").value<QObject *>();
                  return editor->property("findHitColor").value<QColor>() == mark && inline_
                         && inline_->property("selectionColor").value<QColor>() == strong && strong != mark;
              }),
              "the matches are tinted amber as the search results, the current one stronger");
    }
    sendKey(window, Qt::Key_Return);
    check(waitFor([&] { return controller->property("editingRow").toInt() == 1; }),
          "Enter goes to the next match, out of the folded block");
    check(field->hasActiveFocus() && text().contains(u"pierwszy żółw"_s), "Enter only moved: nothing typed or split");
    sendKey(window, Qt::Key_Return, Qt::ShiftModifier);
    check(waitFor([&] { return controller->property("editingRow").toInt() == 0; }), "Shift+Enter goes back");
    if (!touch) {
        QQuickItem *next = named(u"findNext"_s);
        if (next)
            tapOrClick(window, pointIn(next), touch);
        check(waitFor([&] { return controller->property("editingRow").toInt() == 1; }) && field->hasActiveFocus(),
              "the next button keeps the keyboard in the field too");
        sendKey(window, Qt::Key_Return, Qt::ShiftModifier);
        waitFor([&] { return controller->property("editingRow").toInt() == 0; });
    }

    // Replace: one, then all as one undo step.
    press(u"findReplaceToggle"_s);
    QQuickItem *replacement = nullptr;
    check(waitFor([&] { return (replacement = named(u"findReplacement"_s)) != nullptr && replacement->hasActiveFocus(); }),
          "the replace row opens with the keyboard in it");
    typeChars(window, u"kot"_s);
    press(u"findReplaceOne"_s);
    check(waitFor([&] { return text() == u"- pierwszy kot\n\t- ukryty ŻÓŁW\n- bez niczego\n- ostatni zolw\n"_s; }),
          "Replace changes the current match");
    check(waitFor([&] { return controller->property("editingRow").toInt() == 1; }), "and goes on to the next one");
    press(u"findReplaceAll"_s);
    check(waitFor([&] { return text() == u"- pierwszy kot\n\t- ukryty kot\n- bez niczego\n- ostatni kot\n"_s; }),
          "Replace all changes the rest");
    QMetaObject::invokeMethod(controller, "undo");
    check(waitFor([&] { return text() == u"- pierwszy kot\n\t- ukryty ŻÓŁW\n- bez niczego\n- ostatni zolw\n"_s; }),
          "one undo takes the whole Replace all back");

    // A match selected, then a click away and back: typing inserts, the old match is not selected
    // again to be typed over.
    if (QQuickItem *again = named(u"findField"_s))
        again->forceActiveFocus();
    settle(200);
    sendKey(window, Qt::Key_Return);
    settle(150);
    const int matchRow = controller->property("editingRow").toInt();
    QQuickItem *blocks = editor->property("listView").value<QQuickItem *>();
    const auto clickRow = [&](int row) {
        QQuickItem *item = nullptr;
        QMetaObject::invokeMethod(blocks, "itemAtIndex", qReturnArg(item), row);
        if (item)
            tapOrClick(window, pointIn(item, 0.3, 0.5), touch);
    };
    check(matchRow >= 0 && matchRow != 2, "the match is being shown in its block");
    clickRow(2);
    check(waitFor([&] { return controller->property("editingRow").toInt() == 2; }), "a click moves to another block");
    clickRow(matchRow);
    check(waitFor([&] { return controller->property("editingRow").toInt() == matchRow; }), "and back to the match's block");
    settle(200);
    const QString beforeTyping = text();
    sendKey(window, 0, Qt::NoModifier, u"X"_s);
    check(waitFor([&] { return text() != beforeTyping; }) && QString(text()).remove(u'X') == beforeTyping,
          "typing after clicking back does not overwrite the old match");
    QMetaObject::invokeMethod(controller, "undo");
    waitFor([&] { return text() == beforeTyping; });

    // With the replace row open, the bar says what a replace would do to links.
    controller->setProperty("sourceText", QString(text() + u"- [[zolw]]\n"_s));
    QQuickItem *riskNote = nullptr;
    check(waitFor([&] { return (riskNote = named(u"findReplaceNote"_s)) != nullptr; }, 3000),
          "the replace row warns about a match inside a link");
    QMetaObject::invokeMethod(controller, "undo");
    waitFor([&] { return text() == beforeTyping; });

    // The options are labelled toggles, a name beside the icon, filled while on, at least 24 px
    // high, with a tooltip (the UX benchmark's round 3: "Aa", "ąa", "Word" read as unlabelled text
    // with no on/off state; round 5: icon toggles "tiny unlabelled glyphs" with no visible on
    // state): Match diacritics on, "zolw" no longer finds "ŻÓŁW"; off again, it does.
    if (QQuickItem *diacritics = named(u"findMatchDiacritics"_s)) {
        const auto counted = [&] {
            QQuickItem *shown = named(u"findStatus"_s);
            return shown ? shown->property("text").toString() : QString();
        };
        const auto fill = [diacritics] {
            const auto *background = diacritics->property("background").value<QQuickItem *>();
            return background ? background->property("color").value<QColor>() : QColor();
        };
        const QColor offFill = fill();
        check(diacritics->property("iconName").toString() == u"diacritics"_s
                      && !diacritics->property("text").toString().isEmpty()
                      && !diacritics->property("toolTip").toString().isEmpty() && diacritics->height() >= 24
                      && !diacritics->property("selected").toBool(),
              "Match diacritics is a labelled toggle with a tooltip, 24 px or more, off");
        check(waitFor([&] { return counted().contains(u'2'); }, 3000), qPrintable(u"two matches with any letters: "_s + counted()));
        press(u"findMatchDiacritics"_s);
        check(waitFor([&] { return diacritics->property("selected").toBool() && !counted().contains(u'2'); }, 3000),
              qPrintable(u"Match diacritics on: one match left, the toggle shown on: "_s + counted()));
        check(waitFor([&] { return fill().isValid() && offFill.isValid() && fill() != offFill && fill().alpha() == 255; }),
              "the toggle on is filled");
        press(u"findMatchDiacritics"_s);
        check(waitFor([&] { return !diacritics->property("selected").toBool() && counted().contains(u'2'); }, 3000),
              "off again: both matches");
    } else {
        check(false, "the find bar has its Match diacritics toggle");
    }

    // Esc closes it and gives the keyboard back.
    if (named(u"findField"_s))
        named(u"findField"_s)->forceActiveFocus();
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return named(u"findBar"_s) == nullptr; }), "Esc closes the find bar");
    check(controller->property("sourceText").toString().contains(u"ŻÓŁW"_s), "closing changes nothing");

    // Source mode: the same bar on the whole text.
    shortcut(Qt::Key_E);
    check(waitFor([&] { return controller->property("sourceMode").toBool(); }), "source mode is on");
    shortcut(Qt::Key_F);
    check(waitFor([&] { return (field = named(u"findField"_s)) != nullptr && field->hasActiveFocus(); }),
          "the bar opens in source mode");
    QQuickItem *sourceEdit = editor->property("sourceTextEdit").value<QQuickItem *>();
    check(sourceEdit != nullptr, "the source's text is there");
    if (field) {
        field->forceActiveFocus();
        QMetaObject::invokeMethod(field, "selectAll");
    }
    typeChars(window, u"zolw"_s);
    check(waitFor([&] { return sourceEdit && sourceEdit->property("selectedText").toString() == u"ŻÓŁW"_s; }, 3000),
          "source mode selects the match in the text");
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return named(u"findBar"_s) == nullptr; }), "Esc closes it in source mode too");
    shortcut(Qt::Key_E);
    check(waitFor([&] { return !controller->property("sourceMode").toBool(); }), "back to the blocks");
    QMetaObject::invokeMethod(controller, "save");

    // The journal stream: not a dead key, over every day — the count spans them, Enter goes on to
    // the next day with a match (scrolled to, written in), Esc closes.
    const QString day1 = ws->journalFileFor(app->today(-1));
    const QString day3 = ws->journalFileFor(app->today(-3));
    const bool had1 = ws->exists(day1);
    const bool had3 = ws->exists(day3);
    const QString old1 = had1 ? ws->readFile(day1) : QString();
    const QString old3 = had3 ? ws->readFile(day3) : QString();
    ws->writeFile(day1, old1 + u"\n- wydrzyk pierwszy\n- wydrzyk drugi\n"_s);
    ws->writeFile(day3, old3 + u"\n- trzeci wydrzyk\n"_s);
    app->navigate({ { u"view"_s, u"journals"_s } });
    settle(300);
    shortcut(Qt::Key_F);
    check(waitFor([&] { return (field = named(u"findField"_s)) != nullptr && field->hasActiveFocus(); }),
          "the bar opens in the journal stream");
    // (The stream's NoteFind whose bar is open: a view kept for Back may have one too.)
    const auto searchedDay = [&] {
        const QList<QObject *> finds = window->findChildren<QObject *>(u"journalFind"_s);
        for (QObject *find : finds) {
            if (!find->property("active").toBool())
                continue;
            QObject *ctl = find->property("controller").value<QObject *>();
            return ctl ? ctl->property("path").toString() : QString();
        }
        return QString();
    };
    typeChars(window, u"wydrzyk"_s);
    check(waitFor(
                  [&] {
                      status = named(u"findStatus"_s);
                      const QString shown = status ? status->property("text").toString() : QString();
                      return shown.contains(u'3') && shown.contains(u'2') && shown.contains(u"·"_s);
                  },
                  3000),
          "the stream's bar counts the matches of every day, and in how many days");
    check(waitFor([&] { return searchedDay() == day1 || searchedDay() == day3; }, 3000),
          "the search goes on to a day with a match");
    const QString firstDay = searchedDay();
    const QString secondDay = firstDay == day1 ? day3 : day1;
    for (int i = 0; i < 4 && searchedDay() != secondDay; ++i) {
        sendKey(window, Qt::Key_Return);
        settle(250);
    }
    check(searchedDay() == secondDay, "Enter goes on to the next day with a match");
    check(waitFor([&] { return named(u"findField"_s) && named(u"findField"_s)->hasActiveFocus(); }),
          "moving to another day leaves the keyboard in the field");
    for (int i = 0; i < 4 && searchedDay() != firstDay; ++i) {
        sendKey(window, Qt::Key_Return, Qt::ShiftModifier);
        settle(250);
    }
    check(searchedDay() == firstDay, "Shift+Enter goes back to the day before");
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return named(u"findBar"_s) == nullptr; }), "Esc closes the stream's bar");
    check(ws->readFile(day3).endsWith(u"- trzeci wydrzyk\n"_s), "searching the days changes nothing");
    const auto restore = [&](const QString &path, bool had, const QString &old) {
        if (had)
            ws->writeFile(path, old);
        else
            ws->deletePage(path);
    };
    restore(day1, had1, old1);
    restore(day3, had3, old3);

    // The whole notebook.
    app->navigate({ { u"view"_s, u"replace"_s }, { u"query"_s, u"zolw"_s }, { u"replacement"_s, u"pies"_s } });
    QQuickItem *apply = nullptr;
    ReplaceSession *session = ws->replacing();
    check(waitFor([&] { return (apply = named(u"replaceApply"_s)) != nullptr && !session->scanning() && session->fileCount() >= 2; }, 5000),
          "the notebook-wide view previews the notes");
    const int all = session->tickedHits();
    check(all >= 3, "every hit is ticked at first");
    // An item called `name` shown in the preview's list.
    const auto shownInList = [&](const QString &name) -> QQuickItem * {
        QQuickItem *list = named(u"replaceList"_s);
        const QList<QQuickItem *> items = list ? uidriver::allItems(list) : QList<QQuickItem *>();
        const auto it = std::ranges::find_if(
                items, [&name](QQuickItem *item) { return item->objectName() == name && uidriver::shown(item); });
        return it == items.cend() ? nullptr : *it;
    };
    // (Each tapped once it stays put — steadyItem(): the view fades in, its list lays out.)
    QPointF at;
    QQuickItem *hitTick = steadyItem(window, [&] { return shownInList(u"replaceHitTick"_s); }, &at);
    check(hitTick != nullptr, "a hit has its tick");
    if (hitTick)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return session->tickedHits() == all - 1; }), "a tap takes one hit out");
    // Opening a hit and coming back keeps what was unticked.
    if (steadyItem(window, [&] { return shownInList(u"replaceHitText"_s); }, &at))
        tapOrClick(window, at, touch);
    check(waitFor([&] { return app->currentView() == u"page"; }), "a tap on a hit opens its note");
    app->back();
    check(waitFor([&] { return app->currentView() == u"replace" && !session->scanning() && session->fileCount() >= 2; }, 5000),
          "Back returns to the preview");
    check(waitFor([&] { return session->tickedHits() == all - 1; }, 1000), "the unticked hit is still unticked");
    if (steadyItem(window, [&] { return shownInList(u"replaceHitTick"_s); }, &at))
        tapOrClick(window, at, touch);
    check(waitFor([&] { return session->tickedHits() == all; }), "and puts it back");
    apply = steadyItem(window, [&] { return named(u"replaceApply"_s); }, &at);
    if (apply)
        tapOrClick(window, at, touch);
    const QString accept = QCoreApplication::translate("ReplaceView", "Replace");
    QQuickItem *acceptButton = nullptr;
    const auto findAccept = [&] {
        return uidriver::findShown(window->contentItem(), [&](QQuickItem *item) {
            return isA(item, "BButton") && item != apply && item->property("text").toString() == accept;
        });
    };
    check(waitFor([&] { return (acceptButton = findAccept()) != nullptr; }), "the confirmation asks first");
    check(ws->readFile(other) == u"- zolw w innej notatce\n"_s, "nothing is written before the confirmation");
    // (The note's Replace all has a toast with Undo of its own: this replace's is the one to press.
    // Removed, a toast fades out before its delegate goes: until then it is still found.)
    if (QObject *toasts = window->findChild<QObject *>(u"toastHost"_s))
        QMetaObject::invokeMethod(toasts, "clear");
    waitFor([&] { return named(u"toastAction"_s) == nullptr; });
    acceptButton = steadyItem(window, findAccept, &at); // (the dialog comes in)
    if (acceptButton)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return ws->readFile(other) == u"- pies w innej notatce\n"_s; }, 5000), "the replace is written");
    // Undo from another view: the toast outlives the view.
    QQuickItem *undo = nullptr;
    check(waitFor([&] { return (undo = named(u"toastAction"_s)) != nullptr; }), "the toast offers Undo");
    app->navigate({ { u"view"_s, u"tasks"_s } });
    const bool tapped = tapToastAction(window, app, u"tasks"_s, touch);
    const bool undone = tapped && waitFor([&] { return ws->readFile(other) == u"- zolw w innej notatce\n"_s; }, 5000);
    if (tapped && !undone)
        std::fprintf(stderr, "selftest: after Undo (%s) the note holds \"%s\"\n",
                     session->applying() ? "still writing" : "done", qPrintable(ws->readFile(other).trimmed()));
    check(undone, "Undo restores the notes after leaving the view");
    closeMenus(window);
    ws->writeFile(note, QString());
    ws->deletePage(note);
    ws->deletePage(other);
    app->goHome();
}

/// `item` or its nearest ancestor of the QML type `type` (nullptr when none is).
QQuickItem *enclosingOfType(QQuickItem *item, const char *type)
{
    while (item && !isA(item, type))
        item = item->parentItem();
    return item;
}

/// Weekly and monthly notes (docs/SYNTAX.md §1): this week's note opened (not written by it), its
/// period under the title with the next week's arrow, the template on the first change; the
/// calendar's week number and title open the week's and the month's notes.
void checkPeriodicNotes(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const auto routePath = [&] { return app->currentRoute().value(u"path"_s).toString(); };
    const QString tpl = ws->vaultConfig().value(u"weeklyTemplate"_s).toString();
    const bool hadTemplate = ws->exists(tpl);
    const QString oldTemplate = hadTemplate ? ws->readFile(tpl) : QString();
    ws->writeFile(tpl, u"# Tydzień {{week}}\n- \n"_s);
    const QVariantMap week = ws->periodicNote(u"week"_s, app->today());
    const QString weekPath = week.value(u"path"_s).toString();
    const bool hadWeek = week.value(u"exists"_s).toBool();
    app->openPeriodicNote(u"week"_s);
    check(waitFor([&] { return app->currentView() == u"page" && routePath() == weekPath; }, 3000),
          "this week's note opens");
    QQuickItem *label = nullptr;
    check(waitFor(
                  [&] {
                      label = named(u"periodicLabel"_s);
                      return label && label->property("text").toString() == week.value(u"label"_s).toString();
                  },
                  3000),
          "the week is named under the title");
    check(hadWeek || !ws->exists(weekPath), "looking at a week writes nothing");
    settle(400); // the view fades in
    QQuickItem *next = nullptr;
    check(waitFor([&] { return (next = named(u"periodicNext"_s)) != nullptr; }), "the next week's arrow is there");
    // (With a mouse its click as a signal: a pointer left hovering the header's button keeps its
    // tooltip, which takes the Back key of the checks after this one.)
    if (next && touch)
        tapOrClick(window, pointIn(next), touch);
    else if (next)
        QMetaObject::invokeMethod(next, "clicked");
    const QString nextPath = ws->periodicNote(u"week"_s, app->today(7)).value(u"path"_s).toString();
    check(waitFor([&] { return routePath() == nextPath; }, 3000), "the arrow opens the next week's note");

    // The calendar: a week number of the month grid, the title (the month's note).
    app->navigate({{u"view"_s, u"calendar"_s}, {u"mode"_s, u"month"_s}, {u"date"_s, app->today()}});
    QQuickItem *number = nullptr;
    check(waitFor([&] { return (number = named(u"calendarWeekNumber0"_s)) != nullptr; }, 3000),
          "the month grid has week numbers");
    if (number) {
        const QString monday = number->property("monday").toString();
        const QString expected = ws->periodicNote(u"week"_s, monday).value(u"path"_s).toString();
        tapOrClick(window, pointIn(number), touch);
        check(waitFor([&] { return app->currentView() == u"page" && routePath() == expected; }, 3000),
              "a click on a week number opens that week's note");
    }
    // The month's titles (docs/UX-BENCHMARK.md "Rounds 3 and 4", DESIGN.md "Calendar pills"): with
    // a mouse, the same ellipsis on every pill, two lines where the day has the room for all its
    // pills at two lines, else one, the title with the pill's room (no time in a narrow cell), no pill out of its
    // cell.
    if (!touch) {
        const QDate today = QDate::fromString(app->today(), Qt::ISODate);
        const QString day = today.addDays(today.day() <= 14 ? 10 : -10).toString(Qt::ISODate);
        const QString longTitle = u"Zadzwonić do hydraulika w sprawie przeciekającego kranu w łazience"_s;
        const QString taskPage = u"Kalendarz długi tytuł.md"_s;
        ws->write(taskPage, u"- [ ] "_s + longTitle + u" 📅 "_s + day + u'\n');
        app->navigate({{u"view"_s, u"calendar"_s}, {u"mode"_s, u"month"_s}, {u"date"_s, app->today()}});
        QQuickItem *pill = nullptr;
        waitFor(
                [&] {
                    QQuickItem *grid = findShown(window->contentItem(), [](QQuickItem *i) { return isA(i, "CalendarMonthGrid"); });
                    pill = grid ? findShown(grid,
                                            [&](QQuickItem *i) {
                                                return i->objectName() == u"monthPill" && i->property("title").toString() == longTitle;
                                            })
                                : nullptr;
                    return pill != nullptr;
                },
                5000);
        QQuickItem *grid = pill ? enclosingOfType(pill, "CalendarMonthGrid") : nullptr;
        if (pill && grid) {
            const int one = grid->property("pillHeight").toInt();
            QQuickItem *text = findShown(pill, [](QQuickItem *i) { return i->objectName() == u"monthPillText"; });
            std::fprintf(stderr, "selftest: a long title's pill: %g px high, cut %d, time shown %d\n", pill->height(),
                         text && text->property("truncated").toBool(), grid->property("pillTimes").toBool());
            // Alone in a cell with the room for two lines it takes them (round 4: one-line pills
            // were "cut after 8 to 12 characters"), still cut with the same ellipsis.
            // (The pill's cell: the pills' column, its Loader, the cell.)
            QQuickItem *pillCell = pill->parentItem() && pill->parentItem()->parentItem()
                                           ? pill->parentItem()->parentItem()->parentItem()
                                           : nullptr;
            const bool roomForTwo = pillCell
                                    && pillCell->property("pillsRoom").toReal() >= grid->property("pillHeight2").toReal() + 2;
            const int lines = roomForTwo ? 2 : 1;
            const qreal height = roomForTwo ? grid->property("pillHeight2").toReal() : one;
            check(qAbs(pill->height() - height) < 0.5 && text && text->property("truncated").toBool()
                          && text->property("maximumLineCount").toInt() == lines && text->property("lineCount").toInt() == lines,
                  roomForTwo ? "a month's long title alone in its day takes two lines, cut with an ellipsis"
                             : "a month's long title is one line, cut with an ellipsis");
            check(grid->property("cellWidth").toReal() >= 150 || !grid->property("pillTimes").toBool(),
                  "a narrow cell gives the title the pill's room (no time)");
            const qreal inCell = pillCell ? pill->mapToItem(pillCell, QPointF(0, 0)).y() : -1;
            check(pillCell && inCell >= 0 && inCell + pill->height() <= pillCell->height() + 0.5,
                  "the pill stays inside its day's cell");
            // The keyboard on that day says its entries whole: a tooltip with the full title (round
            // 7, `tasks`: "show the full title on hover or focus").
            QObject *model = grid->property("calendar").value<QObject *>();
            if (model) {
                grid->forceActiveFocus();
                model->setProperty("anchorDate", QDate::fromString(day, Qt::ISODate).addDays(-1).toString(Qt::ISODate));
                sendKey(window, Qt::Key_Right);
                // (The tooltip's text: a Text in a popup.)
                const auto tipText = [&] {
                    return findShown(window->contentItem(), [&](QQuickItem *i) {
                        if (!isA(i, "QQuickText") || !i->property("text").toString().contains(longTitle))
                            return false;
                        for (const QQuickItem *p = i->parentItem(); p; p = p->parentItem())
                            if (isA(p, "QQuickPopupItem"))
                                return true;
                        return false;
                    });
                };
                check(waitFor([&] { return model->property("anchorDate").toString() == day && tipText(); }, 4000),
                      "the keyboard's day shows its entries' whole titles in a tooltip");
                sendKey(window, Qt::Key_Left);
                waitFor([&] { return !tipText(); }, 3000);
            }
        } else {
            check(false, "the month shows the long title's pill");
        }
        ws->deleteForever(ws->deletePage(taskPage));
        waitFor([&] {
            QQuickItem *grid = findShown(window->contentItem(), [](QQuickItem *i) { return isA(i, "CalendarMonthGrid"); });
            return grid && !findShown(grid, [&](QQuickItem *i) {
                return i->objectName() == u"monthPill" && i->property("title").toString() == longTitle;
            });
        });

        // A day of four long titles (round 5: "truncated to a few characters"): two-line pills as
        // many as the cell holds with "+N more" under them, not four cut to one line each.
        const QString busyPage = u"Kalendarz pełny dzień.md"_s;
        QStringList busyTitles;
        QString busyText;
        for (int i = 1; i <= 4; ++i) {
            busyTitles.append(u"Zadanie %1: odebrać zamówioną półkę z magazynu przy Żelaznej"_s.arg(i));
            busyText += u"- [ ] "_s + busyTitles.last() + u" 📅 "_s + day + u'\n';
        }
        ws->write(busyPage, busyText);
        // (A taller window: cells with room for two two-line pills and "+N more", as a 1440 × 900
        // one has; the 800-px one keeps one line each.)
        const QSize before = window->size();
        window->resize(before.width(), 1000);
        waitFor([&] { return window->height() == 1000; });
        app->navigate({{u"view"_s, u"calendar"_s}, {u"mode"_s, u"month"_s}, {u"date"_s, app->today()}});
        QList<QQuickItem *> busyPills;
        QQuickItem *monthGrid = nullptr;
        waitFor(
                [&] {
                    monthGrid = findShown(window->contentItem(), [](QQuickItem *i) { return isA(i, "CalendarMonthGrid"); });
                    busyPills.clear();
                    if (monthGrid)
                        for (QQuickItem *i : uidriver::allItems(monthGrid))
                            if (i->objectName() == u"monthPill" && i->isVisible()
                                && busyTitles.contains(i->property("title").toString()))
                                busyPills.append(i);
                    return !busyPills.isEmpty();
                },
                5000);
        if (monthGrid && !busyPills.isEmpty()) {
            const qreal two = monthGrid->property("pillHeight2").toReal();
            QQuickItem *cellItem = busyPills.constFirst()->parentItem();
            QQuickItem *more = cellItem ? findShown(cellItem, [](QQuickItem *i) { return i->objectName() == u"monthMore"; })
                                        : nullptr;
            bool allTwoLines = true;
            for (const QQuickItem *busyPill : std::as_const(busyPills))
                allTwoLines = allTwoLines && qAbs(busyPill->height() - two) < 0.5;
            // (The sample may have an entry of its own that day.)
            QQuickItem *dayCell = cellItem && cellItem->parentItem() ? cellItem->parentItem()->parentItem() : nullptr;
            const int entries = dayCell ? int(dayCell->property("orderedItems").toList().size()) : 0;
            const int shown = dayCell ? dayCell->property("shownPills").toInt() : 0;
            const qreal equalRow = monthGrid->property("cellHeight").toReal();
            std::fprintf(stderr, "selftest: a day of four: %lld pills of %d in a %.0f-px row (equal rows %.0f), \"%s\"\n",
                         static_cast<long long>(busyPills.size()), entries, dayCell ? dayCell->height() : 0.0, equalRow,
                         more ? qPrintable(more->property("text").toString()) : "");
            // Its week grows over the emptier ones (round 7, `tasks`: "let a day cell grow"): the
            // titles on two lines, all of them or as many as the grown row holds and "+N more".
            check(dayCell && dayCell->height() > equalRow + 0.5 && entries >= 4 && allTwoLines && busyPills.size() >= 2
                          && (shown == entries ? more == nullptr
                                               : more && more->property("text").toString().contains(QString::number(entries - shown))),
                  "a day of four long titles grows its week's row: two-line pills, the rest counted");
        } else {
            check(false, "the month shows the busy day's pills");
        }
        ws->deleteForever(ws->deletePage(busyPage));
        window->resize(before);
        waitFor([&] { return window->size() == before; });
        settle(200);
    }
    app->navigate({{u"view"_s, u"calendar"_s}, {u"mode"_s, u"month"_s}, {u"date"_s, app->today()}});
    QQuickItem *title = nullptr;
    check(waitFor([&] { return (title = named(u"calendarTitleNote"_s)) != nullptr; }, 3000),
          "the calendar's title opens a note");
    if (title) {
        const QString expected = ws->periodicNote(u"month"_s, app->today()).value(u"path"_s).toString();
        settle(400); // the view fades in
        tapOrClick(window, pointIn(title, 0.2, 0.5), touch);
        check(waitFor([&] { return app->currentView() == u"page" && routePath() == expected; }, 3000),
              "a click on the month's title opens its note");
    }
    // The month's new note is being written in (a page not written yet): leave it as a user would.
    sendKey(window, Qt::Key_Escape);
    sendKey(window, Qt::Key_Escape);
    if (hadTemplate)
        ws->writeFile(tpl, oldTemplate);
    else
        ws->deletePage(tpl);
    app->goHome();
    settle(300);
}


/// Flashcards (docs/UI.md "Flashcards", the built-in extension `fiszki`): the view from the palette's
/// command and the sidebar's count of cards to study, a deck of two cards written for it, its review
/// session by real input — Space shows the answer (a tap on touch screens), 3 grades it (a tap on
/// "Good"): the card's line gets its scheduling comment and the month's review log a line —, the
/// next card asked, U (a tap on Undo) puts both notes back; then a note tagged for review as a whole
/// (the notebook's tag setting): listed in the decks, shown, graded with 2 (a tap on "Good": its
/// frontmatter written), undone; the notebook and the settings are left as they were.
void checkFlashcards(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    AppSettings *settings = app->settings();
    const bool wasOn = settings->flashcardsEnabled();
    const QString title = u"Fiszki samotestu"_s;
    const QString deck = ws->newPagePath(title);
    const QString deckText = u"---\ntags: [fiszki]\n---\nStolica Peru samotestu::Lima\nStolica Chile samotestu::Santiago\n"_s;
    // The month's review log, in both languages' folders.
    const QString month = app->today().left(7);
    QHash<QString, QString> oldLogs;
    for (const QString &log : QStringList{u"Fiszki/Powtórki "_s + month, u"Flashcards/Reviews "_s + month}) {
        const QString path = ws->newPagePath(log);
        oldLogs.insert(path, ws->exists(path) ? ws->readFile(path) : QString());
    }
    // The notes to review: a note of its own under a tag of its own (the notebook's setting, put back).
    const QString notePage = ws->newPagePath(u"Notatka samotestu"_s);
    const QString noteText = u"---\ntags: [samotest]\n---\n# Notatka samotestu\n\nTreść do powtórki.\n"_s;
    const QString oldReviewTags = ws->vaultConfig().value(u"flashcards"_s).toMap().value(u"reviewTags"_s).toString();
    const auto restore = [&] {
        if (ws->exists(deck))
            ws->deletePage(deck);
        if (ws->exists(notePage))
            ws->deletePage(notePage);
        ws->setConfig({{u"flashcards"_s, QVariantMap{{u"reviewTags"_s, oldReviewTags}}}});
        for (auto [path, content] : std::as_const(oldLogs).asKeyValueRange()) {
            if (!content.isEmpty())
                ws->writeFile(path, content);
            else if (ws->exists(path))
                ws->deletePage(path);
        }
        settings->setFlashcardsEnabled(wasOn);
        closeMenus(window);
        app->goHome();
        settle(300);
    };
    if (ws->exists(deck)) {
        check(false, "the self-test's deck page is not there before");
        return;
    }
    settings->setFlashcardsEnabled(true);
    check(waitFor([&] { return ws->extensions()->flashcardsEnabled(); }, 3000), "the flashcards extension is on");
    ws->writeFile(deck, deckText);
    check(waitFor([&] {
              ws->extensions()->refreshFlashcardsDue();
              return ws->extensions()->flashcardsDue() >= 2;
          }, 5000),
          "the cards to study are counted for the sidebar");
    check(app->commands() && app->commands()->run(u"go.flashcards"_s), "the palette's command opens Flashcards");
    check(waitFor([&] { return app->currentView() == u"flashcards"; }, 3000), "the Flashcards view shows");
    app->navigate({{u"view"_s, u"flashcards"_s}, {u"tab"_s, u"review"_s}, {u"deck"_s, QString(u"page:"_s + title)}});
    QQuickItem *list = nullptr;
    ExtensionViewModel *model = nullptr;
    check(waitFor([&] {
              list = shownNamed(window->contentItem(), u"flashcardsList"_s);
              QQuickItem *view = list ? enclosingOfType(list, "FlashcardsView") : nullptr;
              model = view ? view->findChild<ExtensionViewModel *>(u"flashcardsModel"_s) : nullptr;
              return model && model->view() == u"review";
          }, 3000),
          "the review of the page's deck shows");
    if (!list || !model) {
        restore();
        return;
    }
    const auto question = [&] {
        for (int i = 0; i < model->rowCount(); ++i)
            if (model->data(model->index(i), ExtensionViewModel::TypeRole).toString() == u"markdown")
                return model->data(model->index(i), ExtensionViewModel::TitleRole).toString();
        return QString();
    };
    // The shown button of the view labelled `label` (a styled one: the grades, "Show answer").
    const auto button = [&](const QString &label) -> QQuickItem * {
        QQuickItem *found = nullptr;
        findShown(list, [&](QQuickItem *item) {
            if (item->objectName() == u"extensionViewButton" && item->property("label").toString() == label)
                found = item;
            return found != nullptr;
        });
        return found;
    };
    check(waitFor([&] { return question() == u"Stolica Peru samotestu"; }, 3000), "the first card's question shows");
    const bool english = ws->extensions()->language() == u"en";
    const QString show = english ? u"Show answer"_s : u"Pokaż odpowiedź"_s;
    const QString good = english ? u"Good"_s : u"Dobrze"_s;
    const QString undo = english ? u"Undo"_s : u"Cofnij"_s;
    QPointF at;
    // Show the answer: Space (a tap on touch screens).
    check(steadyItem(window, [&] { return button(show); }, &at) != nullptr, "“Show answer” shows");
    if (touch) {
        tapOrClick(window, at, touch);
    } else {
        list->forceActiveFocus();
        sendKey(window, Qt::Key_Space, Qt::NoModifier, u" "_s);
    }
    check(steadyItem(window, [&] { return button(good); }, &at) != nullptr, "the answer shows with the four grades");
    // Good: 3 (a tap on touch screens).
    if (touch) {
        tapOrClick(window, at, touch);
    } else {
        list->forceActiveFocus();
        sendKey(window, Qt::Key_3, Qt::NoModifier, u"3"_s);
    }
    check(waitFor([&] { return ws->readFile(deck).contains(u"Stolica Peru samotestu::Lima <!--SR:!fsrs,"_s); }, 3000),
          "the grade is written next to the card");
    check(waitFor([&] {
              bool logged = false;
              for (const QString &path : oldLogs.keys())
                  logged |= ws->exists(path) && ws->readFile(path).contains(u"Stolica Peru samotestu"_s);
              return logged;
          }, 3000),
          "and into the month's review log");
    check(waitFor([&] { return question() == u"Stolica Chile samotestu"; }, 3000), "the next card is asked");
    // Undo: U (a tap on touch screens).
    if (touch) {
        if (steadyItem(window, [&] { return button(undo); }, &at))
            tapOrClick(window, at, touch);
    } else {
        list->forceActiveFocus();
        sendKey(window, Qt::Key_U, Qt::NoModifier, u"u"_s);
    }
    check(waitFor([&] { return ws->readFile(deck) == deckText; }, 3000), "Undo puts the card's line back");
    check(waitFor([&] { return question() == u"Stolica Peru samotestu"; }, 3000), "and asks the card again");

    // A note reviewed as a whole: the decks' entry, the note shown, 2 (a tap on "Good") writes its
    // frontmatter, U (a tap on Undo) puts the note back.
    if (ws->exists(notePage)) {
        check(false, "the self-test's note page is not there before");
        restore();
        return;
    }
    check(ws->setConfig({{u"flashcards"_s, QVariantMap{{u"reviewTags"_s, u"samotest"_s}}}}), "the review tag is set");
    ws->writeFile(notePage, noteText);
    app->navigate({{u"view"_s, u"flashcards"_s}, {u"tab"_s, u"decks"_s}});
    const QString entry = english ? u"Notes to review"_s : u"Notatki do powtórki"_s;
    check(waitFor([&] {
              for (int i = 0; i < model->rowCount(); ++i) {
                  const auto *controls = qobject_cast<ExtensionControlsModel *>(
                          model->data(model->index(i), ExtensionViewModel::ControlsRole).value<QObject *>());
                  for (int k = 0; controls && k < controls->rowCount(); ++k)
                      if (controls->data(controls->index(k), ExtensionControlsModel::TextRole).toString() == entry)
                          return true;
              }
              return false;
          }, 5000),
          "the decks list “Notes to review”");
    app->navigate({{u"view"_s, u"flashcards"_s}, {u"tab"_s, u"notes"_s}});
    check(waitFor([&] { return model->view() == u"notes" && question().contains(u"Treść do powtórki"_s); }, 5000),
          "the note shows as it reads");
    check(!question().contains(u"sr-due"_s), "without its frontmatter");
    if (steadyItem(window, [&] { return button(good); }, &at)) {
        if (touch) {
            tapOrClick(window, at, touch);
        } else {
            list->forceActiveFocus();
            sendKey(window, Qt::Key_2, Qt::NoModifier, u"2"_s);
        }
        check(waitFor([&] {
                  const QString text = ws->readFile(notePage);
                  return text.startsWith(u"---\ntags: [samotest]\nsr-due: "_s) && text.contains(u"\nsr-interval: 3\nsr-ease: 250\n---\n"_s)
                         && text.endsWith(u"Treść do powtórki.\n"_s);
              }, 3000),
              "the grade is written into the note's frontmatter");
        if (touch) {
            if (steadyItem(window, [&] { return button(undo); }, &at))
                tapOrClick(window, at, touch);
        } else {
            list->forceActiveFocus();
            sendKey(window, Qt::Key_U, Qt::NoModifier, u"u"_s);
        }
        check(waitFor([&] { return ws->readFile(notePage) == noteText; }, 3000), "Undo puts the note back");
    } else {
        check(false, "the note's grades show");
    }
    restore();
}

/// Habits (docs/UI.md "Habits", the built-in extension `nawyki`): the view from the palette's
/// command, a habit added through "Add habit"'s form (ShellExtensionQuestion: typed into its text
/// fields, Enter; a schedule not understood is asked again), written as a `habit::` block; today's
/// check ticked and opened again with real taps (the line in today's journal), the toast's Undo, a
/// tick written in the journal itself shown in the view, a past day of the month grid ticked; the
/// notebook and the setting are left as they were.
void checkHabits(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    AppSettings *settings = app->settings();
    const bool wasOn = settings->habitsEnabled();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QString name = u"Rozciąganie samotestu"_s;
    const QString today = app->today();
    const QString yesterday = app->today(-1);
    const QString journal = ws->journalFileFor(today);
    const bool hadJournal = ws->exists(journal);
    const QString oldJournal = hadJournal ? ws->readFile(journal) : QString();
    const QString pastJournal = ws->journalFileFor(yesterday);
    const bool hadPast = ws->exists(pastJournal);
    const QString oldPast = hadPast ? ws->readFile(pastJournal) : QString();
    // The pages a new habit may go to: the first definition's, else "Nawyki" / "Habits".
    QHash<QString, QString> oldPages;
    for (const QString &title : {u"Nawyki"_s, u"Habits"_s}) {
        const QString path = ws->newPagePath(title);
        oldPages.insert(path, ws->exists(path) ? ws->readFile(path) : QString());
    }
    const auto notePaths = [ws] { return ws->index() ? ws->index()->paths() : QList<VaultPath>(); };
    for (const QString &path : notePaths()) {
        const QString text = ws->readFile(path);
        if (text.contains(u"habit::"_s) || text.contains(u"nawyk::"_s))
            oldPages.insert(path, text);
    }
    const auto line = [&name](const QString &box) {
        return QRegularExpression(u"- \\["_s + QRegularExpression::escape(box) + u"\\] "_s
                                  + QRegularExpression::escape(name) + u" #(nawyk|habit)"_s);
    };
    const auto restore = [&] {
        if (hadJournal)
            ws->writeFile(journal, oldJournal);
        else if (ws->exists(journal))
            ws->deletePage(journal);
        if (hadPast)
            ws->writeFile(pastJournal, oldPast);
        else if (ws->exists(pastJournal))
            ws->deletePage(pastJournal);
        for (auto [path, content] : std::as_const(oldPages).asKeyValueRange()) {
            if (!content.isEmpty())
                ws->writeFile(path, content);
            else if (ws->exists(path))
                ws->deletePage(path);
        }
        ws->extensions()->cancelQuestion();
        settings->setHabitsEnabled(wasOn);
        closeMenus(window);
        app->goHome();
        settle(300);
    };

    settings->setHabitsEnabled(true);
    check(waitFor([&] { return ws->extensions()->habitsEnabled() && ws->extensions()->title(u"nawyki"_s) != u"nawyki"; }, 3000),
          "the habits extension is on");
    check(app->commands() && app->commands()->run(u"go.habits"_s), "the palette's command opens Habits");
    check(waitFor([&] { return app->currentView() == u"habits"; }, 3000), "the Habits view shows");
    QQuickItem *add = nullptr;
    // (The view's own header: brulion.ui.header's button, a run of "add".)
    check(waitFor([&] { return (add = named(u"extensionHeaderButton"_s)) != nullptr; }, 3000), "it has “Add habit”");
    settle(400); // the view fades in
    QQuickItem *habitsView = enclosingOfType(add, "HabitsView");
    auto *model = habitsView ? habitsView->findChild<ExtensionViewModel *>(u"habitsModel"_s) : nullptr;
    QQuickItem *list = habitsView ? findShownNamed(habitsView, u"habitsList"_s) : nullptr;
    check(model && list, "the view draws the extension's view “month”");
    if (!model || !list || !add) {
        restore();
        return;
    }

    // "Add habit": the extension's form, its text fields typed into, Enter.
    if (touch)
        tapOrClick(window, pointIn(add), touch);
    else
        QMetaObject::invokeMethod(add, "clicked"); // (a pointer left hovering keeps the tooltip)
    // (The dialog is a popup: its fields are what shows of it.)
    const auto fields = [&] {
        QList<QQuickItem *> out;
        findShown(window->contentItem(), [&](QQuickItem *item) {
            if (item->objectName() == u"extensionQuestionField")
                out << item;
            return false;
        });
        return out;
    };
    check(waitFor([&] { return ws->extensions()->questionKind() == u"form" && fields().size() == 2; }, 3000),
          "“Add habit” asks for a name and a schedule in text fields");
    QList<QQuickItem *> inputs = fields();
    if (inputs.size() != 2) {
        restore();
        return;
    }
    check(waitFor([&] { return inputs[0]->hasActiveFocus(); }, 3000), "the name field has the focus");
    check(!inputs[1]->property("placeholderText").toString().isEmpty(), "the schedule field shows an example");
    typeChars(window, name);
    check(inputs[0]->property("text").toString() == name, "the name is typed into it");
    tapOrClick(window, pointIn(inputs[1]), touch);
    waitFor([&] { return inputs[1]->hasActiveFocus(); }, 2000);
    typeChars(window, u"co drugi wtorek"_s);
    const int serial = ws->extensions()->questionSerial();
    sendKey(window, Qt::Key_Return);
    check(waitFor([&] {
              inputs = fields();
              // (The dialog opened again: its name field has the focus — not the one closing.)
              return ws->extensions()->questionSerial() > serial && ws->extensions()->questionKind() == u"form"
                     && inputs.size() == 2 && inputs[0]->hasActiveFocus()
                     && inputs[0]->property("text").toString() == name
                     && inputs[1]->property("text").toString() == u"co drugi wtorek"_s;
          }, 3000),
          "a schedule not understood is asked again, with what was typed");
    check(ws->extensions()->questionTitle().contains(u'\n'), "saying why");
    if (inputs.size() == 2) {
        tapOrClick(window, pointIn(inputs[1]), touch);
        waitFor([&] { return inputs[1]->hasActiveFocus(); }, 2000);
        QMetaObject::invokeMethod(inputs[1], "selectAll");
        typeChars(window, u"codziennie"_s);
        sendKey(window, Qt::Key_Return);
    }
    bool written = false;
    check(waitFor([&] {
              written = false;
              for (const QString &path : notePaths())
                  written |= ws->readFile(path).contains(u"- "_s + name + u"\n  habit:: codziennie"_s);
              return written && ws->extensions()->questionKind().isEmpty();
          }, 3000),
          "the habit is written as a habit:: block");
    check(waitFor([&] { return fields().isEmpty(); }, 3000), "the form closes");

    // The new habit's card: its row (check, name, schedule, menu), its streaks, its month.
    int row = -1;
    check(waitFor([&] {
              row = -1;
              for (int i = 0; i < model->rowCount() && row < 0; ++i) {
                  auto *controls = qobject_cast<ExtensionControlsModel *>(
                          model->data(model->index(i), ExtensionViewModel::ControlsRole).value<QObject *>());
                  if (controls && controls->rowCount() > 0
                      && controls->data(controls->index(0), ExtensionControlsModel::LabelRole).toString() == name)
                      row = i;
              }
              return row >= 0;
          }, 3000),
          "the new habit has a card");
    if (row < 0) {
        restore();
        return;
    }
    const int monthRow = row + 2;
    check(model->data(model->index(monthRow), ExtensionViewModel::TypeRole).toString() == u"month"
                  && model->data(model->index(row), ExtensionViewModel::CardRole).toString() == u"first",
          "its card: the row, the streaks, the month grid");
    QMetaObject::invokeMethod(list, "positionViewAtIndex", Q_ARG(int, monthRow), Q_ARG(int, 2 /* ListView.End */));
    settle(200);
    const auto lineItem = [&](int index) {
        QQuickItem *item = nullptr;
        QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, item), Q_ARG(int, index));
        return item;
    };
    const auto todayCheck = [&]() -> QQuickItem * {
        QQuickItem *rowItem = lineItem(row);
        return rowItem ? findShownNamed(rowItem, u"extensionCheck"_s) : nullptr;
    };
    const auto checkState = [&] {
        QQuickItem *box = todayCheck();
        return box && box->parentItem() ? box->parentItem()->property("controlState").toString() : QString();
    };
    QQuickItem *box = nullptr;
    check(waitFor([&] { return (box = todayCheck()) != nullptr; }, 3000), "today's check shows");
    check(checkState() == u"open", "not done yet");

    // Today's check: a tap writes the line, another one opens it again. (The toast of the habit
    // added goes first: its "Open" is no Undo.)
    if (QObject *toasts = window->findChild<QObject *>(u"toastHost"_s))
        QMetaObject::invokeMethod(toasts, "clear");
    if (box)
        tapOrClick(window, pointIn(box), touch);
    check(waitFor([&] { return ws->readFile(journal).contains(line(u"x"_s)); }, 3000),
          "a tap ticks the habit in today's journal");
    check(waitFor([&] { return checkState() == u"done"; }, 3000), "the check shows today done");
    // The toast's Undo writes the state before back.
    check(tapToastAction(window, app, u"habits"_s, touch), "the toast has Undo");
    check(waitFor([&] { return checkState() == u"open" && !ws->readFile(journal).contains(line(u"x"_s)); }, 3000),
          "Undo opens the check again");
    box = todayCheck();
    if (box)
        tapOrClick(window, pointIn(box), touch);
    check(waitFor([&] { return checkState() == u"done"; }, 3000), "ticked again");
    box = todayCheck();
    if (box)
        tapOrClick(window, pointIn(box), touch);
    check(waitFor([&] { return ws->readFile(journal).contains(line(u" "_s)) && checkState() == u"open"; }, 3000),
          "a second tap opens the check again (the line stays)");
    // A tick written in the journal itself counts.
    ws->writeFile(journal, ws->readFile(journal).replace(u"- [ ] "_s + name + u" #"_s, u"- [x] "_s + name + u" #"_s));
    check(waitFor([&] { return checkState() == u"done"; }, 3000), "a tick in the journal shows in the view");

    // Yesterday in the month grid (when it is this month's).
    if (yesterday.left(7) == today.left(7)) {
        QQuickItem *monthItem = lineItem(monthRow);
        QQuickItem *day = monthItem ? findShownNamed(monthItem, u"extensionDay_"_s + yesterday) : nullptr;
        check(day != nullptr, "the month grid has yesterday");
        if (day)
            tapOrClick(window, pointIn(day), touch);
        check(waitFor([&] { return ws->readFile(pastJournal).contains(line(u"x"_s)); }, 3000),
              "a tap on a past day ticks it in that day's journal");
        check(waitFor([&] {
                  const QVariantList days = model->data(model->index(monthRow), ExtensionViewModel::DaysRole).toList();
                  for (const QVariant &d : days)
                      if (d.toMap().value(u"date"_s).toString() == yesterday)
                          return d.toMap().value(u"state"_s).toString() == u"done";
                  return false;
              }, 3000),
          "the grid shows it done");
    }

    restore();
}

/// The gym (the built-in Luau extension, docs/UI.md "Gym"): switched on in the settings, opened from
/// the palette, "Start a workout" asks which plan (ShellExtensionQuestion) and writes it into today's
/// note, "+ set" in the view rewrites that one line and starts the rest timer; a weight typed into
/// its stepper (a tap selects the number, Enter writes it) leaves the field in place with the focus,
/// reps typed and "+ set" tapped at once write the reps first; the weekly volume's heat map has the
/// row of the muscle the catalog gives a done exercise, this week's cell the strongest, its words
/// on a tap; a weigh-in typed into the body weight's field lands in today's note; switched off again.
void checkGym(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    AppSettings *settings = app->settings();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const bool wasOn = settings->gymEnabled();
    const QString journal = ws->journalFileFor(app->today());
    const bool hadJournal = ws->exists(journal);
    const QString oldJournal = hadJournal ? ws->readFile(journal) : QString();
    const QString plan = u"Plan samotestu"_s;
    const QString planPath = ws->newPagePath(plan);
    check(!ws->exists(planPath), "the self-test's plan page is new");
    ws->writeFile(planPath, u"tags:: plan-treningowy\n\n- [[Przysiad samotestu]] 3×5\n"_s);
    const auto line = [&] {
        for (const QString &l : ws->readFile(journal).split(u'\n'))
            if (l.contains(u"[[Przysiad samotestu]]"_s))
                return l.trimmed();
        return QString();
    };

    settings->setGymEnabled(true);
    check(waitFor([&] { return ws->extensions()->gymEnabled() && !ws->extensions()->commands().isEmpty(); }, 3000),
          "the gym's commands are loaded");
    check(app->commands()->ids().contains(u"ext.silownia.start"_s), "the palette offers “Start a workout”");
    check(app->commands() && app->commands()->run(u"go.gym"_s), "the palette's Gym opens the view");
    check(waitFor([&] { return app->currentView() == u"gym"; }, 3000), "the Gym view shows");
    QQuickItem *start = nullptr;
    check(waitFor([&] { return (start = named(u"extensionHeaderButton"_s)) != nullptr; }, 3000),
          "it has “Start a workout” (the view's header: brulion.ui.header)");
    settle(400);
    if (start && touch)
        tapOrClick(window, pointIn(start), touch);
    else if (start)
        QMetaObject::invokeMethod(start, "clicked");
    QQuickItem *option = nullptr;
    check(waitFor([&] {
              option = findShown(window->contentItem(), [&](QQuickItem *item) {
                  return item->objectName() == u"extensionQuestionOption" && item->property("text").toString() == plan;
              });
              return option != nullptr;
          }, 3000),
          "it asks which plan, the self-test's among them");
    settle(300); // the sheet slides in
    if (option)
        tapOrClick(window, pointIn(option), touch);
    check(waitFor([&] { return line() == u"- [ ] [[Przysiad samotestu]] 3×5"_s; }, 3000),
          "the plan is written into today's note as an open task");

    QQuickItem *addSet = nullptr;
    check(waitFor([&] { return (addSet = named(u"extensionButton"_s)) != nullptr; }, 3000), "the view shows the exercise");
    settle(200);
    if (addSet)
        tapOrClick(window, pointIn(addSet), touch);
    check(waitFor([&] { return line() == u"- [ ] [[Przysiad samotestu]] 4×5"_s; }, 3000), "“+ set” adds a set to that line");
    check(waitFor([&] { return ws->extensions()->restRemaining() > 0; }, 2000), "and starts the rest timer");
    check(waitFor([&] { return named(u"extensionTimerStop"_s) != nullptr; }, 2000),
          "the timer shows in the view (brulion.ui.timer)");

    // Numbers typed into the steppers (the card's lines: check, link, sets | weight, reps |
    // "+ set", "− set").
    const auto shownButtons = [&] {
        int n = 0;
        findShown(window->contentItem(), [&](QQuickItem *item) {
            if (item->objectName() == u"extensionButton")
                ++n;
            return false;
        });
        return n;
    };
    check(waitFor([&] { return shownButtons() == 2; }, 3000), "the exercise has “+ set” and “− set”");
    settle(200);
    const auto stepperField = [&](bool ofWeight) {
        return findShown(window->contentItem(), [&](QQuickItem *item) {
            return item->objectName() == u"extensionStepperField"
                   && item->property("accessibleName").toString().endsWith(u"(kg)"_s) == ofWeight;
        });
    };
    // The line has no weight yet (a plan's "3×5"): a tap selects the 0, what is typed replaces it,
    // Enter writes it for every set. The view changes in place: the field stays, with the focus.
    const QString weight = ws->extensions()->language() == u"pl" ? u"62,5"_s : u"62.5"_s;
    QPointer<QQuickItem> weightField = stepperField(true);
    check(weightField != nullptr, "the exercise has a weight stepper with a field");
    if (weightField) {
        tapOrClick(window, pointIn(weightField), touch);
        check(waitFor([&] { return weightField && weightField->hasActiveFocus(); }, 2000), "a tap puts the focus in it");
        check(waitFor([&] { return weightField && weightField->property("selectedText").toString() == u"0"; }, 2000),
              "and selects its number");
        typeChars(window, u"62,5"_s);
        sendKey(window, Qt::Key_Return);
    }
    check(waitFor([&] { return line() == u"- [ ] [[Przysiad samotestu]] "_s + weight + u" kg 4×5"_s; }, 3000),
          "Enter writes the typed weight (a decimal comma) for every set");
    check(weightField && weightField->hasActiveFocus() && weightField->property("text").toString() == weight,
          "the view changed in place: the field is still there, with the focus and the number as written");
    // Reps typed, then "+ set" tapped at once: leaving the field writes the reps, then the new set
    // copies them.
    QPointer<QQuickItem> repsField = stepperField(false);
    QQuickItem *plusSet = findShown(window->contentItem(), [&](QQuickItem *item) {
        return item->objectName() == u"extensionButton" && item->property("text").toString().startsWith(u'+');
    });
    check(repsField != nullptr && plusSet != nullptr, "a reps stepper with a field, and “+ set”");
    if (repsField && plusSet) {
        const QPointF plusSetAt = pointIn(plusSet);
        tapOrClick(window, pointIn(repsField), touch);
        check(waitFor([&] { return repsField && repsField->property("selectedText").toString() == u"5"; }, 2000),
              "a tap in the reps selects them");
        typeChars(window, u"8"_s);
        tapOrClick(window, plusSetAt, touch);
    }
    check(waitFor([&] { return line() == u"- [ ] [[Przysiad samotestu]] "_s + weight + u" kg × 5, 5, 5, 8, 8"_s; }, 3000),
          "reps typed, then “+ set”: the reps are written first, the new set has them");

    // The weekly volume: a done squat ("Przysiad" is the catalog's back squat: the quadriceps) and
    // a weigh-in in today's note.
    QString today = ws->readFile(journal);
    if (!today.isEmpty() && !today.endsWith(u'\n'))
        today += u'\n';
    ws->writeFile(journal, today + u"- Trening samotestu #trening\n  - [x] [[Przysiad]] 100 kg 5×5\n- 80 kg #waga\n"_s);
    app->navigate({{u"view"_s, u"gym"_s}, {u"tab"_s, u"volume"_s}});
    QQuickItem *gymView = nullptr;
    check(waitFor(
                  [&] {
                      QQuickItem *header = named(u"extensionTabs"_s);
                      gymView = header ? enclosingOfType(header, "GymView") : nullptr;
                      return gymView != nullptr && app->currentRoute().value(u"tab"_s).toString() == u"volume";
                  },
                  3000),
          "the Volume tab shows");
    auto *gymModel = gymView ? gymView->findChild<ExtensionViewModel *>(u"gymModel"_s) : nullptr;
    QQuickItem *gymList = gymView ? findShownNamed(gymView, u"gymLines"_s) : nullptr;
    const QString quadriceps = ws->extensions()->language() == u"pl" ? u"czworogłowe uda"_s : u"quadriceps"_s;
    int heatRow = -1;
    check(gymModel && gymList
                  && waitFor(
                          [&] {
                              heatRow = -1;
                              for (int i = 0; i < gymModel->rowCount() && heatRow < 0; ++i)
                                  if (gymModel->data(gymModel->index(i), ExtensionViewModel::TypeRole).toString()
                                              == u"heatmapRow"
                                      && gymModel->data(gymModel->index(i), ExtensionViewModel::TitleRole).toString()
                                                 == quadriceps)
                                      heatRow = i;
                              return heatRow >= 0;
                          },
                          3000),
          "the heat map has a row for the quadriceps");
    if (heatRow >= 0) {
        const QVariantList cells = gymModel->data(gymModel->index(heatRow), ExtensionViewModel::ItemsRole).toList();
        check(!cells.isEmpty() && cells.last().toMap().value(u"level"_s).toString() == u"4",
              "this week's cell is the row's strongest");
        // (The sample notebook's own workouts of this week count too: at least the squat's 2500 kg.)
        const QString words = cells.last().toMap().value(u"text"_s).toString();
        static const QRegularExpression kilograms(u": (\\d+) kg"_s);
        const QRegularExpressionMatch volume = kilograms.match(words);
        check(words.startsWith(quadriceps) && volume.hasMatch() && volume.captured(1).toInt() >= 2500,
              "its words: the muscle, this week's volume (100 kg × 25 = 2500 kg at least)");
        QMetaObject::invokeMethod(gymList, "positionViewAtIndex", Q_ARG(int, heatRow),
                                  Q_ARG(int, 4 /* ListView.Contain */));
        const auto rowItem = [&]() -> QQuickItem * {
            QQuickItem *item = nullptr;
            QMetaObject::invokeMethod(gymList, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, item), Q_ARG(int, heatRow));
            return item;
        };
        const auto heatCell = [&]() -> QQuickItem * {
            QQuickItem *row = rowItem();
            QQuickItem *last = nullptr;
            if (row)
                findShown(row, [&](QQuickItem *item) {
                    if (item->objectName() == u"extensionHeatCell")
                        last = item;
                    return false;
                });
            return last;
        };
        // (Its cells take no press themselves — the row's TapHandler does —: steady by place.)
        QPointer<QQuickItem> cell;
        QPointF at(-1, -1);
        check(waitFor(
                      [&] {
                          QQuickItem *found = heatCell();
                          const QPointF now = found ? pointIn(found) : QPointF(-1, -1);
                          const bool still = found && found == cell && now == at && uidriver::onScreen(window, found);
                          cell = found;
                          at = now;
                          if (!still)
                              settle(100);
                          return still;
                      },
                      3000),
              "the row shows its cells");
        if (cell) {
            check(cell->property("level").toString() == u"4", "the last cell is drawn the strongest");
            tapOrClick(window, at, touch);
            check(waitFor(
                          [&] {
                              QQuickItem *row = rowItem();
                              return row && row->property("tip").toInt() == int(cells.size()) - 1
                                     && row->property("tipText").toString() == words;
                          },
                          2000),
                  "a tap shows the cell's words");
        }
    }

    // The body weight: a weigh-in typed into the field lands at the end of today's note.
    app->navigate({{u"view"_s, u"gym"_s}, {u"tab"_s, u"weight"_s}});
    QQuickItem *weighIn = nullptr;
    check(waitFor(
                  [&] {
                      weighIn = findShown(window->contentItem(), [&](QQuickItem *item) {
                          return item->objectName() == u"extensionInputField";
                      });
                      return weighIn != nullptr && app->currentRoute().value(u"tab"_s).toString() == u"weight";
                  },
                  3000),
          "the Weight tab has its field");
    if (weighIn) {
        tapOrClick(window, pointIn(weighIn), touch);
        check(waitFor([&] { return weighIn->hasActiveFocus(); }, 2000), "a tap puts the focus in it");
        typeChars(window, u"79,6"_s);
        sendKey(window, Qt::Key_Return);
    }
    const QString weighed = ws->extensions()->language() == u"pl" ? u"- 79,6 kg #waga"_s : u"- 79.6 kg #weight"_s;
    check(waitFor([&] { return ws->readFile(journal).contains(weighed); }, 3000),
          "Enter writes the weigh-in into today's note");

    // Leave the notebook and the settings as they were.
    ws->extensions()->stopRest();
    if (hadJournal)
        ws->writeFile(journal, oldJournal);
    else
        ws->deletePage(journal);
    ws->deletePage(planPath);
    settings->setGymEnabled(wasOn);
    closeMenus(window);
    app->goHome();
    settle(300);
}

/// Extensions written in the notebook (docs/EXTENSIONS.md "Extensions in the notebook"): a page
/// tagged #rozszerzenie that arrives from elsewhere waits for approval, runs once approved (its
/// command in the palette, its view on its route), runs again when the editor saves a change (still
/// approved: this device wrote it), keeps its previous version when a save breaks it (the error and
/// its line on the page), and the Luau console evaluates what is typed into it.
void checkExtensionPages(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    WorkspaceExtensions *ext = ws->extensions();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QString path = ws->newPagePath(u"Rozszerzenie samotestu"_s);
    check(!ws->exists(path), "the self-test's extension page is new");
    const auto page = [](const QString &code) {
        return u"---\ntags: [rozszerzenie]\nopis: Samotest.\n---\nKod:\n\n```luau\n"_s + code + u"\n```\n"_s;
    };
    // Written into the vault as a sync would: it waits. (The waits below are upper bounds: a page
    // goes through the index and the extensions' deferred reading — seconds on a loaded machine.)
    check(ws->vault()->writeText(path,
                                 page(u"brulion.command(\"pierwsze\", function() return \"jeden\" end, { label = \"Samotest: pierwsze\" })\n"
                                      "brulion.view(\"widok\", function() return brulion.ui.heading(\"Widok samotestu\") end, nil, "
                                      "{ label = \"Samotest: widok\" })"_s),
                                 ChangeSource::Sync),
          "the extension page is written as a sync would");
    check(waitFor([&] { return ext->pageState(path) == u"approval"; }, 10000),
          "code from elsewhere waits for approval");
    check(!app->commands()->ids().contains(u"ext.rozszerzenie-samotestu.pierwsze"_s), "and its command is not offered");
    // "Read and run" on the page's state line: the code first (docs/UI.md "Extensions") — and a
    // sync that replaces it while it is read approves nothing.
    app->openPage(path);
    QPointF at;
    QQuickItem *readAndRun = steadyItem(window, [&] { return named(u"pageExtensionApprove"_s); }, &at, 10000);
    check(readAndRun != nullptr, "the page's state line offers Read and run");
    if (readAndRun)
        tapOrClick(window, at, touch);
    check(waitFor(
                  [&] {
                      return named(u"extensionApprovalSummary"_s) != nullptr
                             && named(u"extensionApprovalDiff"_s) != nullptr;
                  },
                  10000),
          "which shows the code before it runs");
    const QString samotest = page(
            u"-- z innego urządzenia\n"
            "brulion.command(\"pierwsze\", function() return \"jeden\" end, { label = \"Samotest: pierwsze\", key = "
            "\"Ctrl+Alt+F9\" })\n"
            "brulion.view(\"widok\", function() return brulion.ui.heading(\"Widok samotestu\") end, nil, { label = \"Samotest: "
            "widok\" })\n"
            "brulion.settings({ { key = \"minuty\", label = \"Minuty samotestu\", value = 5, step = 1, unit = \"min\" } })\n"
            "brulion.command(\"czas\", function() brulion.timer(600, { label = \"Samotest\", message = \"Koniec samotestu\" }) "
            "end, "
            "{ label = \"Samotest: czas\" })"_s);
    check(ws->vault()->writeText(path, samotest, ChangeSource::Sync), "a sync changes the code meanwhile");
    check(waitFor([&] { return named(u"extensionApprovalChanged"_s) != nullptr; }, 10000),
          "the dialog says the code changed while it was read");
    check(ext->pageState(path) == u"approval", "and nothing was approved");
    QQuickItem *reloadButton = steadyItem(window, [&] { return named(u"extensionApprovalReload"_s); }, &at, 5000);
    check(reloadButton != nullptr, "it offers the new version");
    if (reloadButton)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return named(u"extensionApprovalChanged"_s) == nullptr; }, 5000),
          "shown, the new version can run");
    const QString runText = QCoreApplication::translate("ShellExtensionApproval", "Run this version");
    QQuickItem *runVersion = steadyItem(
            window,
            [&] {
                return findShown(window->contentItem(), [&](QQuickItem *item) {
                    return isA(item, "BButton") && item->isEnabled() && item->property("text").toString() == runText;
                });
            },
            &at, 5000);
    check(runVersion != nullptr, "Run this version");
    if (runVersion)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return ext->pageState(path) == u"running"; }, 10000), "approved, it runs");
    const bool closed = waitFor([&] { return named(u"extensionApprovalSummary"_s) == nullptr; }, 5000);
    check(closed, "and the dialog closed");
    if (!closed) { // (the checks after it need the window)
        sendKey(window, Qt::Key_Escape);
        settle(300);
        ext->approve(path);
    }
    // Its commands are in Settings → Keyboard shortcuts, with the key one of them suggests.
    check(waitFor(
                  [&] {
                      return app->shortcuts()->sequence(u"ext.rozszerzenie-samotestu.pierwsze"_s) == u"Ctrl+Alt+F9";
                  },
                  5000),
          "its command has the shortcut it suggests");
    check(!app->shortcuts()->entries(u"Samotest: pierwsze"_s).isEmpty(), "and is listed among the shortcuts");

    // Its own settings: the dialog of Settings → Extensions, a + tapped, the value kept here.
    app->requestUiAction(u"extensionSettings:rozszerzenie-samotestu"_s);
    check(waitFor([&] { return named(u"extensionSetting"_s) != nullptr; }, 10000), "its settings show");
    const QString moreText = QCoreApplication::translate("ShellExtensionSettingRow", "More");
    QQuickItem *more = steadyItem(
            window,
            [&] {
                // (In the dialog's row: the top bar has a "More" of its own, under the dialog.)
                QQuickItem *row = named(u"extensionSetting"_s);
                return row ? findShown(row,
                                       [&](QQuickItem *item) {
                                           return isA(item, "BIconButton")
                                                  && item->property("label").toString() == moreText;
                                       })
                           : nullptr;
            },
            &at, 5000);
    check(more != nullptr, "a number's + is there");
    if (more)
        tapOrClick(window, at, touch);
    check(waitFor(
                  [&] {
                      return ext->settingsOf(u"rozszerzenie-samotestu"_s)
                                     .value(0)
                                     .toMap()
                                     .value(u"currentNumber"_s)
                                     .toInt()
                             == 6;
                  },
                  5000),
          "+ sets it, kept on this device");
    sendKey(window, Qt::Key_Escape);
    settle(300);
    // Its own timer: the banner under the top bar, stopped with its ×.
    check(app->commands()->run(u"ext.rozszerzenie-samotestu.czas"_s), "a command starts the extension's timer");
    QQuickItem *stopTimer = steadyItem(window, [&] { return named(u"shellTimerStop"_s); }, &at, 10000);
    check(stopTimer != nullptr && named(u"shellTimerBanner"_s) != nullptr, "the banner shows it");
    if (stopTimer)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return ext->timers().isEmpty() && named(u"shellTimerBanner"_s) == nullptr; }, 5000),
          "its × stops it");
    ext->resetSettings(u"rozszerzenie-samotestu"_s);
    check(app->commands()->ids().contains(u"ext.rozszerzenie-samotestu.pierwsze"_s), "its command is in the palette");
    check(app->commands()->ids().contains(u"extview.rozszerzenie-samotestu.widok"_s), "its view too");
    check(app->commands()->run(u"extview.rozszerzenie-samotestu.widok"_s), "the palette opens the view");
    check(waitFor([&] { return app->currentView() == u"extension"; }, 10000), "on the route of extension views");
    check(waitFor(
                  [&] {
                      return findShown(window->contentItem(),
                                       [](QQuickItem *item) {
                                           return item->property("text").toString() == u"Widok samotestu"_s;
                                       })
                             != nullptr;
                  },
                  10000),
          "which draws the extension's nodes");

    // The editor saves a change: loaded again at once, and still approved (this device wrote it
    // over the approved code — as PageController saves, EditorHost::writeIfUnchanged).
    const auto editorSaves = [&](const QString &text) {
        return ws->writeIfUnchanged(path, text, ws->read(path, nullptr)) == EditorHost::WriteResult::Written;
    };
    check(editorSaves(page(u"brulion.command(\"drugie\", function() return \"dwa\" end, { label = \"Samotest: drugie\" })"_s)),
          "the editor saves a change of the code");
    check(waitFor([&] { return app->commands()->ids().contains(u"ext.rozszerzenie-samotestu.drugie"_s); }, 10000),
          "the new code runs at once");
    check(ext->pageState(path) == u"running" && !app->commands()->ids().contains(u"ext.rozszerzenie-samotestu.pierwsze"_s),
          "approved still, the old command gone");
    // A save that breaks it: the error with its line, the previous version still runs.
    check(editorSaves(page(u"brulion.command(\"drugie\", function() return \"dwa\" end)\nlocal x = = 1"_s)), "a broken save");
    check(waitFor([&] { return ext->pageState(path) == u"error"; }, 10000), "the page shows an error");
    check(ext->pageErrorLine(path) == 8, "on the line of the page that has it");
    check(app->commands()->ids().contains(u"ext.rozszerzenie-samotestu.drugie"_s), "the version before the error still runs");
    app->openPage(path);
    check(waitFor([&] { return named(u"pageExtensionState"_s) != nullptr; }, 10000), "the page shows its state");

    // The console: typed, Enter, the value below.
    app->navigate({{u"view"_s, u"console"_s}});
    QQuickItem *input = nullptr;
    check(waitFor([&] { return (input = named(u"consoleInput"_s)) != nullptr; }, 10000), "the Luau console shows");
    settle(200);
    if (input) {
        if (touch)
            tapOrClick(window, pointIn(input), touch);
        input->forceActiveFocus();
        input->setProperty("text", u"#brulion.pages({ tag = \"rozszerzenie\" }) + 40"_s);
        sendKey(window, Qt::Key_Return);
    }
    check(waitFor([&] { return ext->console()->count() >= 2 && ext->console()->text().endsWith(u"\n41"_s); }, 10000),
          "an expression shows its value");
    ext->evaluate(u"licznik = 1"_s);
    ext->evaluate(u"licznik + 1"_s);
    check(ext->console()->text().endsWith(u"\n2"_s), "globals stay between lines");

    ws->deletePage(path);
    check(waitFor([&] { return ext->pageState(path).isEmpty(); }, 10000), "a deleted page is no extension any more");
    check(!app->commands()->ids().contains(u"ext.rozszerzenie-samotestu.drugie"_s), "and its commands are gone");
    ext->console()->clear();
    closeMenus(window);
    app->goHome();
    settle(300);
}

void clearToasts(QQuickWindow *window);

/// Extension items in the UI (brulion.app.contribute, docs/UI.md "Extension items in the UI"): an
/// extension page with the permission `app`, arrived as a sync would and approved, puts a button
/// into the top bar (on phones the first item of More) and a text into the status bar (wide
/// windows); each, tapped with real input, runs its command; the page saved without the button takes
/// it away at once (appRevision), deleted the text goes too.
void checkContributions(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const bool narrow = window->width() < 900;
    Workspace *ws = app->workspace();
    WorkspaceExtensions *ext = ws->extensions();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QString path = ws->newPagePath(u"Przyciski samotestu"_s);
    check(!ws->exists(path), "the self-test's contributing page is new");
    const auto page = [](const QString &items) {
        // (Pieces joined with +, each with its own prefix: MSVC refused this literal's
        // concatenation of a u"…" piece with a plain "…"_s one.)
        return u"---\ntags: [rozszerzenie]\nuprawnienia: [aplikacja]\n---\n```luau\n"_s
               + u"brulion.command(\"klik\", function(ctx) brulion.log(\"klik samotestu\") end, { label = \"Samotest: klik\" })\n"_s
               + items + u"```\n"_s;
    };
    const QString statusItem = u"brulion.app.contribute(\"statusbar\", { id = \"licznik\", label = \"Licznik samotestu\", "_s
                               + u"icon = \"flame\", tone = \"success\", command = \"klik\" })\n"_s;
    const QString toolbarItem = u"brulion.app.contribute(\"toolbar\", { id = \"przycisk\", label = \"Przycisk samotestu\", "_s
                                + u"icon = \"dumbbell\", command = \"klik\" })\n"_s;
    const auto clicks = [&] { return int(ext->console()->text().count(u"klik samotestu"_s)); };
    // (The keyboard focus handed back at the end: a tapped top bar button takes it, and goes.)
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    check(ws->vault()->writeText(path, page(toolbarItem + statusItem), ChangeSource::Sync),
          "an extension with items for the UI arrives");
    check(waitFor([&] { return ext->pageState(path) == u"approval"; }, 10000), "its code waits for approval");
    check(named(u"toolbar_przycisk"_s) == nullptr, "and puts nothing into the UI before");
    ext->approve(path);
    check(waitFor([&] { return ext->pageState(path) == u"running"; }, 10000), "approved, it runs");
    app->goHome();
    settle(300);
    // The top bar's button (phones: the first item of More), tapped.
    QPointF at;
    int before = clicks();
    if (narrow) {
        QQuickItem *more = steadyItem(window, [&] { return named(u"topBarMore"_s); }, &at, 5000);
        check(more != nullptr, "phones: the top bar's More");
        if (more)
            tapOrClick(window, at, touch);
    }
    const QString buttonName = narrow ? u"contribution_toolbar_przycisk"_s : u"toolbar_przycisk"_s;
    QQuickItem *button = steadyItem(window, [&] { return named(buttonName); }, &at, 10000);
    check(button != nullptr,
          narrow ? "the extension's button is the first item of More" : "the extension's button is in the top bar");
    QPointer<QQuickItem> focusBefore = window->activeFocusItem();
    if (button)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return clicks() == before + 1; }, 10000), "a tap runs its command");
    if (!narrow)
        check(window->activeFocusItem() == focusBefore.data(), "and leaves the keyboard focus where it was");
    closeMenus(window);
    // The status bar's text (wide windows), tapped — the pointer away from the button first (its
    // tooltip).
    if (!narrow && named(u"statusBarSync"_s) != nullptr) {
        mouseMove(window, QPointF(1, 1));
        clearToasts(window); // (toasts stand over the status bar's right end)
        before = clicks();
        QQuickItem *text = steadyItem(window, [&] { return named(u"statusBar_licznik"_s); }, &at, 10000);
        check(text != nullptr, "the extension's text is in the status bar");
        if (!text) {
            QQuickItem *found = named(u"statusBar_licznik"_s);
            QQuickItem *target = found ? uidriver::pressTargetAt(window, pointIn(found)) : nullptr;
            qWarning().noquote() << "selftest: status bar text" << found << "at" << at << "press goes to" << target;
        }
        if (text)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return clicks() == before + 1; }, 10000), "a click on it runs its command");
    }
    // Saved without the button (this device's save keeps the approval): it goes at once.
    check(ws->writeIfUnchanged(path, page(statusItem), ws->read(path, nullptr)) == EditorHost::WriteResult::Written,
          "the page is saved without the button");
    const QString id = u"przyciski-samotestu"_s;
    check(waitFor([&] { return ext->contribution(u"toolbar"_s, id, u"przycisk"_s).isEmpty(); }, 10000),
          "the button is no item any more");
    check(!ext->contribution(u"statusbar"_s, id, u"licznik"_s).isEmpty(), "the text stays");
    if (!narrow)
        check(waitFor([&] { return named(u"toolbar_przycisk"_s) == nullptr; }, 5000), "and gone from the top bar");
    ws->deletePage(path);
    check(waitFor([&] { return ext->contribution(u"statusbar"_s, id, u"licznik"_s).isEmpty(); }, 10000),
          "a deleted page's items are gone");
    if (!narrow)
        check(waitFor([&] { return named(u"statusBar_licznik"_s) == nullptr; }, 5000), "the status bar too");
    ext->console()->clear();
    closeMenus(window);
    app->goHome();
    settle(300);
    if (focused)
        focused->forceActiveFocus();
}

/// The slots of 0.29 (brulion.app.contribute: tabMenu, folderMenu, bottomNav, keyboardToolbar, share;
/// docs/UI.md "Extension items in the UI"): an extension page with an item in each, arrived as a
/// sync would and approved. With real input each place shows its item and a tap runs its Luau
/// command once, with what the place gives it — a tab's menu (wide windows: ctx.page), a folder's
/// row menu in the tree (ctx.folder), the bottom navigation after its views (phones), the
/// keyboard's toolbar (touch UIs: ctx.block), the share dialog's action (ctx.shared: the share is
/// the extension's, nothing saved) and the export dialog's (the page shared). Saved without the
/// bottom navigation's and the toolbar's items they go at once; deleted, the page takes the rest.
void checkContributionSlots(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const bool narrow = window->width() < 900;
    Workspace *ws = app->workspace();
    WorkspaceExtensions *ext = ws->extensions();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QString path = ws->newPagePath(u"Sloty samotestu"_s);
    const QString note = u"Notatka slotów samotestu.md"_s;
    const QString id = u"sloty-samotestu"_s;
    check(!ws->exists(path) && !ws->exists(note), "the self-test's slot pages are new");
    check(ws->write(note, u"- żółty blok\n- drugi\n"_s), "a note for the slots is written");
    const auto page = [](const QString &items) {
        // (Pieces joined with +, each with its own prefix, as checkContributions' page.)
        return u"---\ntags: [rozszerzenie]\nuprawnienia: [aplikacja]\n---\n```luau\n"_s
               + u"local function say(name, ctx)\n"_s + u"    local s = ctx.shared\n"_s
               + u"    brulion.log(`slot {name}: {ctx.page}|{ctx.folder or \"\"}|{if ctx.block then ctx.block.text else \"\"}|"_s
               + u"{if s then s.text else \"\"}` .. (if name == \"klawiatura\" then \"|\" .. ctx.selection else \"\"))\n"_s
               + u"end\n"_s
               + u"for _, name in { \"karta\", \"folder\", \"nawigacja\", \"klawiatura\", \"udostepnij\" } do\n"_s
               + u"    brulion.command(name, function(ctx) say(name, ctx) end, { palette = false })\n"_s + u"end\n"_s + items
               + u"```\n"_s;
    };
    const QString menus =
            u"brulion.app.contribute(\"tabMenu\", { id = \"karta\", label = \"Karta samotestu\", command = \"karta\" })\n"_s
            + u"brulion.app.contribute(\"folderMenu\", { id = \"folder\", label = \"Folder samotestu\", "_s
            + u"icon = \"folder\", command = \"folder\" })\n"_s
            + u"brulion.app.contribute(\"share\", { id = \"udostepnij\", label = \"Udostępnij samotestowi\", "_s
            + u"icon = \"share\", command = \"udostepnij\" })\n"_s;
    const QString buttons =
            u"brulion.app.contribute(\"bottomNav\", { id = \"nawigacja\", label = \"Nawigacja samotestu\", "_s
            + u"icon = \"flame\", command = \"nawigacja\" })\n"_s
            + u"brulion.app.contribute(\"keyboardToolbar\", { id = \"klawiatura\", label = \"Klawiatura samotestu\", "_s
            + u"icon = \"sparkles\", command = \"klawiatura\" })\n"_s;
    const auto said = [&](const QString &line) { return int(ext->console()->text().count(u"slot "_s + line)); };
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    check(ws->vault()->writeText(path, page(menus + buttons), ChangeSource::Sync),
          "an extension with an item in each slot arrives");
    check(waitFor([&] { return ext->pageState(path) == u"approval"; }, 10000), "its code waits for approval");
    check(ext->contributions(u"share"_s).isEmpty(), "and puts nothing into the slots before");
    ext->approve(path);
    check(waitFor([&] { return ext->pageState(path) == u"running"; }, 10000), "approved, it runs");
    for (const QString &slot : {u"tabMenu"_s, u"folderMenu"_s, u"bottomNav"_s, u"keyboardToolbar"_s, u"share"_s})
        check(ext->contributions(slot).size() == 1, qPrintable(u"its item is in “%1”"_s.arg(slot)));
    QPointF at;

    // ---- A tab's menu (the tab bar: wide windows, two tabs): the tab's page.
    if (!narrow) {
        app->openPage(note);
        waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
        const int added = app->newTab();
        QQuickItem *tab = nullptr;
        check(waitFor([&] {
                  tab = findShown(window->contentItem(), [&](QQuickItem *item) {
                      return item->objectName() == u"shellTab"
                             && item->property("route").toMap().value(u"path"_s).toString() == note;
                  });
                  return tab != nullptr;
              }),
              "the tab bar shows the note's tab");
        if (tab) {
            mouseMove(window, QPointF(1, 1));
            mouseClick(window, pointIn(tab), Qt::RightButton);
        }
        QQuickItem *item = steadyItem(window, [&] { return named(u"contribution_tabMenu_karta"_s); }, &at, 10000);
        check(item != nullptr, "a right-click on a tab opens its menu with the extension's item");
        const int before = said(u"karta: Notatka slotów samotestu|||"_s);
        if (item)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return said(u"karta: Notatka slotów samotestu|||"_s) == before + 1; }, 10000),
              "the item runs its command once, on the tab's page");
        closeMenus(window);
        app->closeTab(added);
        settle(200);
    }

    // ---- The folder tree's row menu (the sidebar; the drawer on phones): the folder.
    {
        QObject *drawer = window->findChild<QObject *>(u"shellDrawer"_s);
        app->goHome();
        if (narrow && drawer) {
            QMetaObject::invokeMethod(drawer, "open");
            waitFor([&] { return drawer->property("opened").toBool(); });
            settle(200);
        }
        QQuickItem *list = findShownNamed(window->contentItem(), u"sidebarTree"_s);
        if (auto *model = list ? list->property("model").value<QObject *>() : nullptr) {
            int row = -1;
            QMetaObject::invokeMethod(model, "indexOf", qReturnArg(row), u"Projekty"_s);
            if (row >= 0)
                QMetaObject::invokeMethod(list, "positionViewAtIndex", row, 4 /* ListView.Contain */);
        }
        // (A row the list shows, not one of its pooled delegates: itemAtIndex.)
        const auto folderRow = [&]() -> QQuickItem * {
            return !list ? nullptr : findShown(list, [&](QQuickItem *item) {
                if (item->objectName() != u"treeRow" || item->property("path").toString() != u"Projekty")
                    return false;
                QQuickItem *live = nullptr;
                QMetaObject::invokeMethod(list, "itemAtIndex", qReturnArg(live), item->property("index").toInt());
                return live == item;
            });
        };
        QQuickItem *row = nullptr;
        check(waitFor([&] { return (row = folderRow()) != nullptr; }, 10000), "the tree shows the folder “Projekty”");
        if (!row) {
            int count = 0;
            if (list)
                for (QQuickItem *item : list->findChildren<QQuickItem *>())
                    if (item->objectName() == u"treeRow" && count++ < 12)
                        std::fprintf(stderr, "selftest: tree row %s visible %d\n",
                                     qPrintable(item->property("path").toString()), item->isVisible());
            std::fprintf(stderr, "selftest: the tree %s, %d rows\n", list ? "shown" : "missing", count);
        }
        settle(200);
        at = row ? pointIn(row) : QPointF();
        if (row && touch) {
            QQuickItem *more = findShown(row, [](QQuickItem *item) { return item->objectName() == u"treeRowMore"; });
            if (more)
                tapOrClick(window, pointIn(more), true);
        } else if (row) {
            mouseClick(window, at, Qt::RightButton);
        }
        QQuickItem *item = steadyItem(window, [&] { return named(u"contribution_folderMenu_folder"_s); }, &at, 10000);
        check(item != nullptr, "the folder's menu has the extension's item");
        const int before = said(u"folder: |Projekty||"_s);
        if (item)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return said(u"folder: |Projekty||"_s) == before + 1; }, 10000),
              "the item runs its command once, on the folder (ctx.folder)");
        closeMenus(window);
        if (drawer && drawer->property("visible").toBool()) {
            QMetaObject::invokeMethod(drawer, "close");
            waitFor([&] { return !drawer->property("visible").toBool(); });
        }
    }

    // ---- The bottom navigation (phones): after the views, which all stay.
    if (narrow) {
        app->goHome();
        QQuickItem *button =
                steadyItem(window, [&] { return named(u"contribution_bottomNav_nawigacja"_s); }, &at, 10000);
        check(button != nullptr, "the bottom navigation shows the extension's button");
        const QStringList views = app->settings()->bottomNavTabs();
        bool allViews = !views.isEmpty();
        for (const QString &view : views) {
            QQuickItem *tab = named(u"bottomNav_"_s + view);
            allViews = allViews && tab && button && tab->mapToScene(QPointF()).x() < button->mapToScene(QPointF()).x();
        }
        check(allViews, "after every view of the bar, none of them left out");
        const int before = said(u"nawigacja: |||"_s);
        if (button)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return said(u"nawigacja: |||"_s) == before + 1; }, 10000), "a tap runs its command once");
    }

    // ---- The keyboard's toolbar (touch UIs): the edited block.
    if (touch) {
        app->openPage(note);
        QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
        if (editor) {
            clearToasts(window);
            uidriver::callQml(editor, "startEditing", {QVariant(0), QVariant(-1)});
            check(waitFor([&] { return editor->property("toolbarVisible").toBool(); }, 10000),
                  "editing a block shows the toolbar");
            QQuickItem *button = nullptr;
            check(waitFor([&] { return (button = named(u"contribution_keyboardToolbar_klawiatura"_s)) != nullptr; }),
                  "the toolbar has the extension's button");
            // Scrolled to the middle of the row (wider than a phone: a chevron at its edge).
            if (QQuickItem *flick = button ? uidriver::enclosingFlickable(button) : nullptr) {
                settle(200);
                auto *content = flick->property("contentItem").value<QQuickItem *>();
                const QRectF r = button->mapRectToItem(content, QRectF(0, 0, button->width(), button->height()));
                const qreal maxX = std::max<qreal>(0, flick->property("contentWidth").toReal() - flick->width());
                flick->setProperty("contentX", std::clamp<qreal>(r.center().x() - flick->width() / 2, 0, maxX));
            }
            // A word of the block selected: the command gets it as ctx.selection.
            if (QQuickItem *edit = editor->property("activeEditor").value<QQuickItem *>())
                QMetaObject::invokeMethod(edit, "select", 0, 5);
            button = steadyItem(window, [&] { return named(u"contribution_keyboardToolbar_klawiatura"_s); }, &at);
            const int before = said(u"klawiatura: Notatka slotów samotestu||żółty blok||żółty"_s);
            if (button)
                tapOrClick(window, at, true);
            check(waitFor(
                          [&] {
                              return said(u"klawiatura: Notatka slotów samotestu||żółty blok||żółty"_s) == before + 1;
                          },
                          10000),
                  "a tap runs its command once, on the edited block and its selection (ctx.block, ctx.selection)");
            uidriver::callQml(editor, "stopEditing", {QVariant(false)});
        }
    }

    // ---- The share dialog: the action takes the share, nothing is saved.
    {
        app->goHome();
        const QString today = ws->journalPath(app->today(0));
        app->receiveShare({{u"text"_s, u"Udostępniony żółw"_s}});
        QObject *dialog = nullptr;
        check(waitFor([&] {
                  dialog = window->findChild<QObject *>(u"shellShare"_s);
                  return dialog && dialog->property("opened").toBool();
              }),
              "a share opens the share dialog");
        QQuickItem *action = steadyItem(window, [&] { return named(u"contribution_share_udostepnij"_s); }, &at, 10000);
        check(action != nullptr, "the share dialog offers the extension's action");
        const int before = said(u"udostepnij: |||Udostępniony żółw"_s);
        if (action)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return said(u"udostepnij: |||Udostępniony żółw"_s) == before + 1; }, 10000),
              "a tap runs its command once with the shared text (ctx.shared)");
        check(waitFor([&] { return dialog && !dialog->property("visible").toBool(); }) && app->pendingShare().isEmpty()
                      && !ws->readFile(today).contains(u"Udostępniony żółw"_s),
              "the dialog closes, the share is the extension's: nothing saved");
    }
    // ---- … and the export dialog: the page shared.
    {
        app->openPage(note);
        waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
        check(app->commands()->run(u"page.export"_s), "“Export page” opens");
        QQuickItem *action = steadyItem(window, [&] { return named(u"contribution_share_udostepnij"_s); }, &at, 10000);
        check(action != nullptr, "the export dialog offers the extension's action");
        const int before = said(u"udostepnij: Notatka slotów samotestu|||- żółty blok"_s);
        if (action)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return said(u"udostepnij: Notatka slotów samotestu|||- żółty blok"_s) == before + 1; },
                      10000),
              "a tap runs its command once with the page (ctx.shared)");
        check(waitFor([&] { return named(u"pageExportFormats"_s) == nullptr; }), "and the export dialog closes");
        closeMenus(window);
    }

    // Saved without the buttons (this device's save keeps the approval): they go at once.
    check(ws->writeIfUnchanged(path, page(menus), ws->read(path, nullptr)) == EditorHost::WriteResult::Written,
          "the page is saved without the buttons");
    check(waitFor(
                  [&] {
                      return ext->contribution(u"bottomNav"_s, id, u"nawigacja"_s).isEmpty()
                             && ext->contribution(u"keyboardToolbar"_s, id, u"klawiatura"_s).isEmpty();
                  },
                  10000),
          "the buttons are no items any more");
    check(!ext->contribution(u"share"_s, id, u"udostepnij"_s).isEmpty(), "the share action stays");
    if (narrow) {
        app->goHome();
        check(waitFor([&] { return named(u"contribution_bottomNav_nawigacja"_s) == nullptr; }, 5000),
              "and the bottom navigation's button is gone");
    }
    ws->deletePage(path);
    check(waitFor(
                  [&] {
                      return ext->contributions(u"share"_s).isEmpty() && ext->contributions(u"tabMenu"_s).isEmpty();
                  },
                  10000),
          "a deleted page's items are gone");
    ws->deletePage(note);
    ext->console()->clear();
    closeMenus(window);
    app->goHome();
    settle(300);
    if (focused)
        focused->forceActiveFocus();
}

/// The rendered HTML of row `row` of an editor's controller (its blocks' "html" role).
QString renderedRow(QObject *controller, int row)
{
    auto *blocks = controller ? controller->property("blocks").value<QAbstractItemModel *>() : nullptr;
    if (!blocks || row < 0 || row >= blocks->rowCount())
        return {};
    return blocks->data(blocks->index(row, 0), int(blocks->roleNames().key("html", -1))).toString();
}

/// Macros and ```view blocks (docs/EXTENSIONS.md "Macros", "View blocks and panels"): a note with a
/// macro and a view block of an extension that arrived as a sync would — the macro's placeholder
/// (a macro: link) and the block's "Run…" —, the dialog's Run (real taps) approves it, the macro
/// shows its value and the block its view, a text typed into the view's field and Enter write a
/// note through the view's action, and the macro, which reads that note, shows the new count.
void checkExtensionMacros(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    WorkspaceExtensions *ext = ws->extensions();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QString path = ws->newPagePath(u"Makra samotestu"_s);
    const QString note = ws->newPagePath(u"Notatka z makrem samotestu"_s);
    const QString counted = ws->newPagePath(u"Licznik samotestu"_s);
    check(!ws->exists(path) && !ws->exists(note), "the self-test's macro pages are new");
    const QString code =
            u"---\ntags: [rozszerzenie]\nuprawnienia: [zapis]\n---\n```luau\n"
            "brulion.macro(\"wpisy\", function(ctx)\n"
            "    local n = 0\n"
            "    for _ in (brulion.read(\"Licznik samotestu\") or \"\"):gmatch(\"%- \") do n += 1 end\n"
            "    return brulion.ui.heading(`{n} wpisów`)\n"
            "end)\n"
            "brulion.view(\"wpis\", function(params)\n"
            "    return brulion.ui.input({ placeholder = \"Nowy wpis\", action = \"dodaj\", submit = \"Dodaj\" })\n"
            "end, { dodaj = function(args) brulion.appendToPage(\"Licznik samotestu\", \"- \" .. args.value) end })\n"
            "```\n"_s;
    check(ws->write(counted, u"- pierwszy\n"_s), "the counted page is written");
    check(ws->write(note, u"- Wpisy: {{ext:makra-samotestu/wpisy}}\n- ```view\n  makra-samotestu/wpis\n  ```\n"_s),
          "a note with a macro and a view block is written");
    check(ws->vault()->writeText(path, code, ChangeSource::Sync), "the extension arrives as a sync would");
    check(waitFor([&] { return ext->pageState(path) == u"approval"; }, 10000), "its code waits for approval");
    app->openPage(note);
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
    QObject *controller = controllerOf(editor);
    check(controller != nullptr, "the note is open");
    check(waitFor([&] { return renderedRow(controller, 0).contains(u"href=\"macro:"_s); }, 10000),
          "the macro is a placeholder to run its extension");
    QPointF at;
    // (Waits are upper bounds: on a loaded machine the block's view comes a while after the text.)
    // A control inside a block is reached by the press, though the editor's own item for pointer
    // gestures is found above it (uidriver::pressTargetAt): tapped once it stays put.
    QQuickItem *run = nullptr;
    check(waitFor([&] { return (run = named(u"viewBlockExtension"_s)) != nullptr; }, 10000),
          "the view block offers to run its extension");
    settle(300);
    if (run)
        tapOrClick(window, pointIn(run), touch);
    // Its code first: the approval of the version read (ShellExtensionApproval), as on its page.
    check(waitFor([&] { return named(u"extensionApprovalDiff"_s) != nullptr; }, 10000),
          "it shows the extension's code before it runs");
    const QString accept = QCoreApplication::translate("ShellExtensionApproval", "Run this version");
    const auto findAccept = [&] {
        return uidriver::findShown(window->contentItem(), [&](QQuickItem *item) {
            return isA(item, "BButton") && item->isEnabled() && item->property("text").toString() == accept;
        });
    };
    QQuickItem *acceptButton = steadyItem(window, findAccept, &at, 10000);
    check(acceptButton != nullptr, "the dialog asks to run it");
    if (acceptButton)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return ext->pageState(path) == u"running"; }, 10000),
          "Run this version approves the extension");
    check(waitFor([&] { return renderedRow(controller, 0).contains(u"<b>1 wpisów</b>"_s); }, 10000),
          "the macro shows its value");
    QQuickItem *field = nullptr;
    check(waitFor([&] { return (field = named(u"extensionInputField"_s)) != nullptr; }, 10000),
          "the view block draws its view's text field");
    settle(300);
    if (field) {
        tapOrClick(window, pointIn(field), touch);
        field->forceActiveFocus();
        field->setProperty("text", u"drugi"_s);
        sendKey(window, Qt::Key_Return);
    }
    check(waitFor([&] { return ws->readFile(counted).contains(u"- drugi"_s); }, 10000),
          "Enter in the field writes the note through the view's action");
    check(waitFor([&] { return renderedRow(controller, 0).contains(u"<b>2 wpisów</b>"_s); }, 10000),
          "the macro follows the note it reads");
    closeMenus(window);
    ws->deletePage(note);
    ws->deletePage(counted);
    ws->deletePage(path);
    check(waitFor([&] { return ext->pageState(path).isEmpty(); }, 10000), "the extension page goes");
    app->goHome();
    settle(300);
}

/// What an agent used (docs/UI.md "AI agents (ACP)", "Its usage"): Claude Code's preset added with
/// its session logs in a folder of the test's own (synthetic lines, one in this notebook and one in
/// another project; its limits find no sign-in there, so nothing is sent anywhere): the agent's row
/// in Settings → Extensions shows Usage… and the line of what it used today; Usage… opens the dialog
/// with a bar per day of 30, 7 after the period is changed, the totals of this notebook only apart
/// from all projects', and the sentence about the API's prices; Close closes it.
void checkAgentUsage(QQuickWindow *window, AppController *app, const Check &check)
{
    if (!WorkspaceAgents::available())
        return; // (no programs run: Android, the browser)
    // (A button of Settings takes the keyboard and goes with the view, the journal's editor takes
    // it then: the focus is given back after, as the steps after expect it.)
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    WorkspaceChats *chats = app->workspace()->chats();
    AgentUsage *usage = chats->usage();
    QTemporaryDir dir;
    check(dir.isValid(), "a folder for the agent's session logs");
    const QString config = dir.filePath(u"claude"_s);
    const QString projects = config + u"/projects/-samotest-zuzycie"_s;
    QDir().mkpath(projects);
    const QString notebook = QDir(app->workspace()->rootPath()).absolutePath();
    const auto line = [](const QString &id, const QString &cwd, qint64 input, qint64 output) {
        const QJsonObject o{
                {u"type"_s, u"assistant"_s},
                {u"timestamp"_s, QDateTime::currentDateTimeUtc().toString(Qt::ISODateWithMs)},
                {u"cwd"_s, cwd},
                {u"requestId"_s, QString(u"req_"_s + id)},
                {u"message"_s, QJsonObject{{u"id"_s, QString(u"msg_"_s + id)},
                                           {u"model"_s, u"claude-opus-5-5"_s},
                                           {u"usage"_s, QJsonObject{{u"input_tokens"_s, double(input)},
                                                                    {u"output_tokens"_s, double(output)}}}}}};
        return QJsonDocument(o).toJson(QJsonDocument::Compact) + '\n';
    };
    {
        QFile f(projects + u"/sesja-zażółć.jsonl"_s);
        check(f.open(QIODevice::WriteOnly), "a synthetic session log is written");
        f.write(line(u"1"_s, notebook, 1'000'000, 10'000));
        f.write(line(u"1"_s, notebook, 1'000'000, 10'000)); // (logged twice while it streamed: once)
        f.write(line(u"2"_s, u"/inny/projekt"_s, 2'000'000, 20'000));
    }
    const QHash<QString, QString> environment{{u"CLAUDE_CONFIG_DIR"_s, config}};
    usage->setEnvironment(environment, dir.filePath(u"home"_s));
    usage->setCacheDir(dir.filePath(u"cache"_s));
    chats->limits()->setEnvironment(environment, dir.filePath(u"home"_s));
    const auto restore = qScopeGuard([&] {
        QHash<QString, QString> own;
        for (const char *name : {"CLAUDE_CONFIG_DIR", "CODEX_HOME"}) {
            if (qEnvironmentVariableIsSet(name))
                own.insert(QString::fromLatin1(name), qEnvironmentVariable(name));
        }
        usage->setEnvironment(own, QDir::homePath());
        usage->setCacheDir(QStandardPaths::writableLocation(QStandardPaths::CacheLocation));
        chats->limits()->setEnvironment(own, QDir::homePath());
    });
    AppSettings *settings = app->settings();
    const QString id = settings->addAcpAgent(u"claude"_s);
    check(!id.isEmpty(), "Claude Code's preset is added");
    const auto removeAgent = qScopeGuard([&] {
        if (!id.isEmpty())
            settings->removeAcpAgent(id);
    });
    const QString partner = u"acp:"_s + id;
    check(usage->applies(partner), "its usage applies (a command of this computer)");
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"ai"_s}});
    const auto button = [&]() -> QQuickItem * {
        for (QQuickItem *item : uidriver::allItems(window->contentItem())) {
            if (item->objectName() == u"acpAgentUsage" && item->isVisible()
                && item->property("partner").toString() == partner)
                return item;
        }
        return nullptr;
    };
    QQuickItem *usageButton = nullptr;
    check(waitFor([&] { return (usageButton = button()) != nullptr; }, 10000),
          "the agent's row in Settings → AI has Usage…");
    QString summary;
    check(waitFor(
                  [&] {
                      usageButton = button();
                      summary = usageButton ? usageButton->property("summary").toString() : QString();
                      return !summary.isEmpty();
                  },
                  15000),
          "its logs are read: the row tells what it used");
    check(summary.contains(u"3"_s) && summary.contains(u"USD"_s),
          qPrintable(u"the row's line has today's tokens and their cost (%1)"_s.arg(summary)));
    // Usage…: the dialog.
    if (usageButton)
        uidriver::scrollIntoView(window, usageButton);
    mouseMove(window, QPointF(1, 1)); // (away: no tooltip opens)
    QPointF at;
    if (steadyItem(window, button, &at))
        tapOrClick(window, at, touch);
    QObject *dialog = nullptr;
    check(waitFor([&] {
              for (QObject *d : window->findChildren<QObject *>(u"agentUsageDialog"_s)) {
                  if (d->property("opened").toBool())
                      dialog = d;
              }
              return dialog != nullptr;
          }),
          "Usage… opens the agent's usage dialog");
    if (!dialog)
        return;
    const auto bars = [&] {
        int n = 0;
        for (QQuickItem *item : uidriver::allItems(window->contentItem()))
            n += item->objectName() == u"agentUsageBar" && item->isVisible();
        return n;
    };
    check(waitFor([&] { return bars() == 30; }), qPrintable(u"a bar for each of 30 days (%1)"_s.arg(bars())));
    QQuickItem *total = nullptr;
    check(waitFor([&] { return (total = named(u"agentUsageTotal"_s)) != nullptr; }), "the period's total");
    const QString all = total ? total->property("text").toString() : QString();
    check(named(u"agentUsageModel"_s) != nullptr, "a row for the model");
    QQuickItem *note = named(u"agentUsageNote"_s);
    check(note && !note->property("text").toString().isEmpty(), "the sentence about the API's prices");
    dialog->setProperty("days", 7);
    check(waitFor([&] { return bars() == 7; }), qPrintable(u"7 days: 7 bars (%1)"_s.arg(bars())));
    dialog->setProperty("notebookOnly", true);
    check(waitFor([&] {
              total = named(u"agentUsageTotal"_s);
              return total && !total->property("text").toString().isEmpty()
                     && total->property("text").toString() != all;
          }),
          qPrintable(u"this notebook only: its own total (%1 of %2)"_s.arg(
                  total ? total->property("text").toString() : QString(), all)));
    QMetaObject::invokeMethod(dialog, "close");
    check(waitFor([&] { return !dialog->property("visible").toBool(); }), "the dialog closes");
    closeToolTipsWaitingForDeletion(window);
    app->goHome();
    settle(300);
    if (focused)
        focused->forceActiveFocus();
}

/// The page menu's "Ignore tasks on this page" (PageView.toggleTasksIgnored): the page gets
/// `zadania: ignoruj` (`tasks: ignore` in English), its task leaves type:tasks (the Tasks view's query) and the menu
/// offers to show it again; the second time the property goes and the task is back (docs/SYNTAX.md §5).
void checkIgnoreTasks(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *ws = app->workspace();
    const QString path = ws->newPagePath(u"Samotest zadań"_s);
    check(ws->write(path, u"- [ ] zadanie samotestu do pominięcia\n"_s), "a page with a task is written");
    const auto listed = [ws] { return ws->runQuery(u"type:tasks \"zadanie samotestu\""_s).value(u"total"_s).toInt(); };
    check(waitFor([&] { return listed() == 1; }, 10000), "its task is listed");
    app->openPage(path);
    check(waitFor([&] { return shownNamed(window->contentItem(), u"pageEditor"_s) != nullptr; }, 10000),
          "the page is open");
    settle(300);
    app->requestUiAction(u"toggleTasksIgnored"_s);
    check(waitFor([&] { return ws->tasksIgnored(path) && listed() == 0; }, 10000),
          "“Ignore tasks on this page”: the task leaves the task lists");
    // (`zadania: ignoruj` with a Polish interface, `tasks: ignore` with an English one.)
    check(ws->readFile(path).contains(u"ignor"_s)
                  && ws->readFile(path).contains(u"- [ ] zadanie samotestu do pominięcia"_s),
          "the page gets the property, its task stays on it");
    app->requestUiAction(u"toggleTasksIgnored"_s);
    check(waitFor([&] { return !ws->tasksIgnored(path) && listed() == 1; }, 10000),
          "the second time the property goes: the task is back");
    check(!ws->readFile(path).contains(u"ignor"_s), "no property is left");
    ws->deletePage(path);
    app->goHome();
    settle(300);
}

/// Database views (docs/SYNTAX.md §10 "Views", docs/UI.md "Database views"): a ```query with
/// view:tabela over pages with properties — a cell tapped, typed into and committed with Enter
/// writes that page's property, only that line —, and a view:tablica of the page's own tasks —
/// a card dragged from "To do" to "In progress" (the mouse; on the phone run a finger held on it
/// first) gives the task that status in the page.
void checkDatabaseViews(QQuickWindow *window, AppController *app, const Check &check)
{
    // The keys go back where they were at the end: the taps below give them to a page removed
    // again, and the checks after this one start from what they had found.
    const QPointer<QQuickItem> focusBefore = window->activeFocusItem();
    Workspace *ws = app->workspace();
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s); // (touchRun(), defined below)
    const QString folder = u"Samotest widoków"_s;
    const QString pageA = folder + u"/Alfa.md"_s;
    const QString pageB = folder + u"/Beta.md"_s;
    check(ws->write(pageA, u"---\nstatus: planowany\nkoszt: 10\n---\nTreść alfy.\n"_s)
                  && ws->write(pageB, u"---\nstatus: zrobione\nkoszt: 20\n---\nTreść bety.\n"_s),
          "the pages a view lists are written");
    const QString host = ws->newPagePath(u"Samotest widoków (zapytania)"_s);
    check(ws->write(host, u"```query\ntype:pages path:\"Samotest widoków/\" widok:tabela kolumny:tytuł,status,koszt "
                          u"sortuj:page\n```\n\n```query\ntype:tasks page:this widok:tablica\n```\n\n"
                          u"- [ ] Karta do przeniesienia\n"_s),
          "the page with the views is written");
    const auto listed = [ws] {
        return ws->runQuery(u"type:pages path:\"Samotest widoków/\""_s).value(u"total"_s).toInt();
    };
    check(waitFor([&] { return listed() == 2; }, 10000), "the pages are indexed");
    app->openPage(host);
    check(waitFor([&] { return shownNamed(window->contentItem(), u"pageEditor"_s) != nullptr; }, 10000),
          "the page is open");
    mouseMove(window, {1, 1});
    // An item of the view once it stays put (the same point on two looks 100 ms apart): a table's
    // cell or a board's column takes no press at its centre itself — the sideways Flickable does.
    const auto settled = [&](const QString &name, QPointF fraction, QPointF *at) -> QQuickItem * {
        QPointer<QQuickItem> item;
        QPointF where(-1, -1);
        const bool still = waitFor(
                [&] {
                    QQuickItem *found = shownNamed(window->contentItem(), name);
                    const QPointF now = found ? uidriver::pointIn(found, fraction.x(), fraction.y()) : QPointF(-1, -1);
                    const bool same = found && found == item && now == where && window->contentItem()->contains(now);
                    item = found;
                    where = now;
                    if (!same)
                        settle(100);
                    return same;
                },
                10000);
        *at = where;
        if (!still)
            std::fprintf(stderr, "selftest: %s at (%.1f, %.1f): %s\n", qPrintable(name), where.x(), where.y(),
                         item ? "moving or off screen" : "not found");
        return still ? item.data() : nullptr;
    };
    // The table: Alfa's status cell (row 0, column 1).
    QPointF at;
    QQuickItem *cell = settled(u"viewCell0_1"_s, {0.5, 0.5}, &at);
    check(cell != nullptr, "the table shows its cells");
    if (cell) {
        tapOrClick(window, at, touch);
        QPointer<QQuickItem> field;
        check(waitFor([&] {
                  field = shownNamed(window->contentItem(), u"viewCellEditor"_s);
                  return field && field->hasActiveFocus();
              }),
              "a tap on an editable cell opens its field, focused");
        if (field) {
            QMetaObject::invokeMethod(field, "selectAll");
            typeChars(window, u"gotowy"_s);
            sendKey(window, Qt::Key_Return);
            check(waitFor([&] { return ws->readFile(pageA).contains(u"status: gotowy"_s); }, 5000),
                  "Enter writes the cell into its page");
            check(ws->readFile(pageA) == u"---\nstatus: gotowy\nkoszt: 10\n---\nTreść alfy.\n"_s,
                  "only that property's line changed");
            check(ws->readFile(pageB).contains(u"status: zrobione"_s), "the other row's page is as it was");
            // (The editor's list: the page's BlockEditor is its parent.)
            const QQuickItem *focused = window->activeFocusItem();
            const bool back = field && !field->hasActiveFocus() && focused && focused->parentItem()
                              && focused->parentItem()->objectName() == u"pageEditor"_s;
            if (!back)
                std::fprintf(stderr, "selftest: the keys are on %s \"%s\"\n",
                             focused ? focused->metaObject()->className() : "nothing",
                             focused ? qPrintable(focused->objectName()) : "");
            check(back, "Enter gives the keys back to the page's editor, not to the hidden field");
        }
    }
    // Tab and the arrows between cells: Alfa's status (row 0, column 1) is typed into, Tab writes it and
    // edits the next cell (the cost beside it — off screen on a phone, the table scrolls to it), Tab
    // again writes that and edits the next row's first cell with a field (the title column has none:
    // Beta's status), Up goes back up, Escape drops what is typed there.
    mouseMove(window, {1, 1});
    QPointF statusAt;
    QQuickItem *status = settled(u"viewCell0_1"_s, {0.5, 0.5}, &statusAt);
    check(status != nullptr, "the table shows the status cell");
    if (status) {
        tapOrClick(window, statusAt, touch);
        QPointer<QQuickItem> field;
        check(waitFor([&] {
                  field = shownNamed(window->contentItem(), u"viewCellEditor"_s);
                  return field && field->hasActiveFocus();
              }),
              "a tap on the status cell opens its field, focused");
        if (field) {
            // (The view: the field's holder `cellEditor` is its child.)
            QQuickItem *view = field->parentItem() ? field->parentItem()->parentItem() : nullptr;
            const auto editing = [&](int row, int column) {
                return view && field->hasActiveFocus() && view->property("editRow").toInt() == row
                       && view->property("editColumn").toInt() == column;
            };
            QMetaObject::invokeMethod(field, "selectAll");
            typeChars(window, u"pilne"_s);
            sendKey(window, Qt::Key_Tab);
            check(waitFor([&] { return ws->readFile(pageA).contains(u"status: pilne"_s); }, 5000), "Tab writes the cell");
            check(waitFor([&] { return editing(0, 2); }), "Tab edits the next cell: the cost");
            check(field->property("text").toString() == u"10"_s, "its field holds its text");
            typeChars(window, u"11"_s); // (replaces the selected text)
            sendKey(window, Qt::Key_Tab);
            check(waitFor([&] { return ws->readFile(pageA).contains(u"koszt: 11"_s); }, 5000), "Tab writes that cell too");
            check(waitFor([&] { return editing(1, 1); }), "Tab at the row's end edits the next row's first cell with a field: Beta's status");
            check(field->property("text").toString() == u"zrobione"_s, "its field holds its text");
            sendKey(window, Qt::Key_Up);
            check(waitFor([&] { return editing(0, 1); }), "Up edits the cell above");
            check(field->property("text").toString() == u"pilne"_s, "its field holds the text written");
            sendKey(window, Qt::Key_Escape);
            check(waitFor([&] { return !field->hasActiveFocus() && view->property("editRow").toInt() < 0; }),
                  "Escape ends the editing");
            check(ws->readFile(pageA) == u"---\nstatus: pilne\nkoszt: 11\n---\nTreść alfy.\n"_s,
                  "Alfa's page is as the keys left it");
            check(ws->readFile(pageB).contains(u"status: zrobione"_s), "the other row's page is as it was");
        }
    }
    // The board: the card from "To do" (column 0) to "In progress" (column 1, on screen also on a
    // phone's width: near its left edge).
    mouseMove(window, {1, 1});
    QPointF from;
    QPointF to;
    QQuickItem *card = settled(u"viewCard0"_s, {0.5, 0.5}, &from);
    QQuickItem *doing = settled(u"viewBoardColumn1"_s, {0.12, 0.5}, &to);
    check(card != nullptr && doing != nullptr, "the board shows its card and the next column");
    if (card && doing) {
        const auto ghost = [window] { return shownNamed(window->contentItem(), u"viewDragGhost"_s) != nullptr; };
        if (touch)
            uidriver::touchHoldDragNow(window, from, to, ghost, 3000);
        else
            mouseDrag(window, from, to, 150);
        check(waitFor([&] { return ws->readFile(host).contains(u"- [/] Karta do przeniesienia"_s); }, 5000),
              "a card dropped on In progress gives its task that status");
        check(waitFor([&] { return !ghost(); }), "the dragged copy is gone");
    }
    ws->deletePage(host);
    ws->deletePage(pageA);
    ws->deletePage(pageB);
    app->goHome();
    settle(300);
    if (focusBefore)
        focusBefore->forceActiveFocus();
}

/// A canvas (docs/UI.md "Canvas view"): "New canvas" makes an empty JSON Canvas file; a canvas
/// written as Obsidian writes it opens in the canvas view from a page route, its cards shown; the
/// wheel or a finger moves it, Ctrl + wheel or a pinch zooms it; a double click / tap on empty canvas
/// adds a card that is typed into in place; a drag from a card's side handle onto another card
/// connects them; undo takes the edge back; each change is saved by itself, the card that did not
/// change written back as it was; the canvas's card is found by search.
void checkCanvas(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    // The keyboard focus is left where it was found: typing into a card and Ctrl+Z put it in the
    // canvas view, and the view shown after it would take it over (the checks that follow find it
    // where the checks before left it).
    const QPointer<QQuickItem> focusBefore = window->activeFocusItem();
    // "New canvas": an empty canvas, as Obsidian makes them.
    const QString fresh = ws->createCanvas(QString());
    check(fresh.endsWith(u".canvas"_s) && ws->readFile(fresh).contains(u"\"nodes\":[]"_s),
          "“New canvas” makes an empty canvas file");
    if (!fresh.isEmpty())
        ws->deletePage(fresh);

    const QString target = ws->newPagePath(u"Samotest tablicy cel"_s);
    check(ws->write(target, u"# Cel\n\nTreść celu samotestu.\n"_s), "a page for the canvas is written");
    const QString path = u"Samotest tablicy.canvas"_s;
    const QString fileLine = u"\t\t{\"id\":\"b2\",\"type\":\"file\",\"file\":\""_s + target
                             + u"\",\"x\":500,\"y\":0,\"width\":300,\"height\":200}"_s;
    const QString text =
            u"{\n\t\"nodes\":[\n\t\t{\"id\":\"a1\",\"type\":\"text\",\"text\":\"Pierwsza karta samotestu\",\"x\":0,\"y\":0,\"width\":250,\"height\":80},\n"_s
            + fileLine + u"\n\t],\n\t\"edges\":[]\n}"_s;
    check(ws->write(path, text), "a canvas is written as Obsidian writes one");
    app->openPage(path);
    check(waitFor([&] { return app->currentRoute().value(u"view"_s).toString() == u"canvas"; }, 10000),
          "a page route naming a canvas opens the canvas view");
    QQuickItem *board = nullptr;
    waitFor(
            [&] {
                board = shownNamed(window->contentItem(), u"canvasBoard"_s);
                return board && board->width() > 100 && board->property("nodeCount").toInt() == 2;
            },
            10000);
    if (!board) {
        check(false, "the canvas view shows its board");
        return;
    }
    const auto cardsShown = [&] {
        return uidriver::matching(window,
                                  [](QQuickItem *item) { return item->objectName() == u"canvasCard" && shown(item); })
                .size();
    };
    check(waitFor([&] { return cardsShown() == 2; }), "both cards are shown");
    check(renderedTextContaining(window->contentItem(), u"Pierwsza karta samotestu"_s) != nullptr,
          "a text card shows its text");
    check(waitFor([&] { return renderedTextContaining(window->contentItem(), u"Treść celu samotestu"_s) != nullptr; },
                  5000),
          "a note card shows its page");
    const auto screen = [&](qreal x, qreal y) {
        QPointF at;
        QMetaObject::invokeMethod(board, "toScreen", Q_RETURN_ARG(QPointF, at), Q_ARG(qreal, x), Q_ARG(qreal, y));
        return board->mapToScene(at);
    };
    const auto savedHas = [&](const QString &needle) { return ws->readFile(path).contains(needle); };

    // Moving and zooming.
    settle(200);
    const qreal panY = board->property("panY").toReal();
    const QPointF empty = screen(250, 400);
    if (touch)
        touchDrag(window, empty, QPointF(0, -60));
    else
        uidriver::run(uidriver::wheel(window, empty, QPointF(0, 120)));
    check(waitFor([&] { return qAbs(board->property("panY").toReal() - panY) > 20; }),
          touch ? "a finger moves the canvas" : "the wheel moves the canvas");
    const qreal zoom = board->property("zoom").toReal();
    if (touch)
        uidriver::run(uidriver::touchPinch(window, pointIn(board, 0.5, 0.6), 80, 200));
    else
        uidriver::run(uidriver::wheel(window, pointIn(board, 0.5, 0.6), QPointF(0, -240), Qt::ControlModifier));
    check(waitFor([&] { return qAbs(board->property("zoom").toReal() - zoom) > 0.05; }),
          touch ? "a pinch zooms the canvas" : "Ctrl + wheel zooms the canvas");
    if (QQuickItem *fit = shownNamed(window->contentItem(), u"canvasFit"_s))
        tapOrClick(window, pointIn(fit), touch);
    settle(400);

    // A card added where the canvas is double-clicked, typed into.
    const QPointF spot = screen(100, 260);
    if (touch)
        uidriver::run(uidriver::touchDoubleTap(window, spot));
    else
        uidriver::run(uidriver::mouseDoubleClick(window, spot));
    QQuickItem *area = nullptr;
    check(waitFor(
                  [&] {
                      area = shownNamed(window->contentItem(), u"canvasTextArea"_s);
                      return area && area->hasActiveFocus() && board->property("nodeCount").toInt() == 3;
                  },
                  5000),
          "a double click on empty canvas adds a card to type into");
    uidriver::run(uidriver::typeText(window, u"Nowa karta samotestu"_s, uidriver::KeyDelivery::FocusItem));
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return !shown(area) && savedHas(u"Nowa karta samotestu"_s); }, 5000),
          "Escape ends the typing; the card is saved by itself");
    check(savedHas(fileLine), "the card that did not change is written back as it was");

    // Connected: from the first card's right handle onto the note card.
    if (touch)
        touchTap(window, screen(125, 40));
    else
        mouseMove(window, screen(125, 40));
    settle(200);
    const QPointF handle = screen(250, 40);
    const QPointF onto = screen(650, 100);
    if (touch)
        touchDrag(window, handle, onto - handle);
    else
        mouseDrag(window, handle, onto);
    check(waitFor([&] { return board->property("edgeCount").toInt() == 1; }), "a drag from a card's side connects it");
    check(waitFor([&] { return savedHas(u"\"fromNode\":\"a1\",\"fromSide\":\"right\",\"toNode\":\"b2\""_s); }, 5000),
          "the edge is saved, from the side it was dragged out of");
    if (touch) {
        if (QQuickItem *undo = shownNamed(window->contentItem(), u"canvasUndo"_s))
            touchTap(window, pointIn(undo));
    } else {
        board->forceActiveFocus();
        sendKey(window, Qt::Key_Z, Qt::ControlModifier);
    }
    check(waitFor([&] { return board->property("edgeCount").toInt() == 0; }), "undo takes the edge back");
    check(waitFor([&] { return !savedHas(u"fromNode"_s); }, 5000), "the undo is saved too");

    // Found by search: the canvas, by its card's text.
    const QVariantList hits = ws->search(u"samotestu"_s, 50);
    check(std::ranges::any_of(hits, [&](const QVariant &h) { return h.toMap().value(u"path"_s).toString() == path; }),
          "search finds the canvas by its cards' text");

    // Before the canvas view goes: the view shown next would take the focus from it.
    if (focusBefore)
        focusBefore->forceActiveFocus();
    app->goHome();
    settle(300);
    ws->deletePage(path);
    ws->deletePage(target);
    settle(200);
}

/// "QR code…" (docs/UI.md "QR code"): the top bar's More and the palette (uiAction "qrCode") open
/// the dialog on the page shown — its code drawn (QrCodeView), the note's Markdown with the title
/// first —; "Plain text" and the title's box change what the code holds; a note longer than one
/// code is cut into several, walked by → on the code and by the "Next code" button, each part drawn
/// and the parts joined the note's text; Escape closes it.
void checkQrCode(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    // The open one: every page's editor makes its own dialog when it is first asked for.
    const auto openDialog = [window]() -> QObject * {
        for (QObject *dialog : window->findChildren<QObject *>(u"qrCodeDialog"_s)) {
            if (dialog->property("opened").toBool())
                return dialog;
        }
        return nullptr;
    };
    const auto shareOf = [](QObject *dialog) {
        return dialog ? dialog->property("share").value<QObject *>() : nullptr;
    };
    const auto textOf = [](QObject *share) { return share ? share->property("text").toString() : QString(); };

    const QString path = ws->newPagePath(u"Samotest kodu QR"_s);
    check(ws->write(path, u"- [ ] mleko\n- [x] chleb\n"_s), "a page to share as a QR code is written");
    app->openPage(path);
    check(waitFor([&] { return shownNamed(window->contentItem(), u"pageEditor"_s) != nullptr; }, 10000),
          "the page to share is open");
    settle(300);
    app->requestUiAction(u"qrCode"_s);
    QObject *dialog = nullptr;
    check(waitFor([&] { return (dialog = openDialog()) != nullptr; }, 10000), "“QR code…” opens the QR code dialog");
    QObject *share = shareOf(dialog);
    if (!dialog || !share)
        return;
    // (The format and the title's box are kept on the device: as a first run has them.)
    uidriver::callQml(dialog, "setFormat", {u"markdown"_s});
    uidriver::callQml(dialog, "setWithTitle", {true});
    QQuickItem *view = nullptr;
    check(waitFor([&] { return (view = shownNamed(window->contentItem(), u"qrCodeView"_s)) != nullptr; })
                  && view->property("modules").toInt() >= 21 && view->property("modulePixels").toInt() >= 1,
          "the dialog draws the note's code");
    check(textOf(share) == u"# Samotest kodu QR\n\n- [ ] mleko\n- [x] chleb"_s && view
                  && view->property("text").toString() == textOf(share) && share->property("count").toInt() == 1,
          "the code holds the note's Markdown, its title first");
    uidriver::callQml(dialog, "setFormat", {u"plain"_s});
    check(textOf(share) == u"Samotest kodu QR\n\n☐ mleko\n☑ chleb"_s,
          "“Plain text”: the code holds what the note shows");
    uidriver::callQml(dialog, "setWithTitle", {false});
    check(textOf(share) == u"☐ mleko\n☑ chleb"_s, "without the title");
    uidriver::callQml(dialog, "setWithTitle", {true});
    uidriver::callQml(dialog, "setFormat", {u"markdown"_s});
    QMetaObject::invokeMethod(dialog, "close");
    waitFor([&] { return !dialog->property("opened").toBool(); });

    QString note;
    for (int i = 1; i <= 150; ++i)
        note += u"- [ ] Zadanie %1: zadzwonić do pani Łucji w sprawie żółtej ściany\n"_s.arg(i);
    const QString longPath = ws->newPagePath(u"Samotest długiego kodu QR"_s);
    check(ws->write(longPath, note), "a note longer than one code is written");
    app->openPage(longPath);
    check(waitFor([&] { return shownNamed(window->contentItem(), u"pageEditor"_s) != nullptr; }, 10000),
          "the long note is open");
    settle(300);
    app->requestUiAction(u"qrCode"_s);
    check(waitFor([&] { return (dialog = openDialog()) != nullptr; }, 10000), "its QR code dialog opens");
    share = shareOf(dialog);
    if (!dialog || !share)
        return;
    const int count = share->property("count").toInt();
    check(count >= 3 && share->property("index").toInt() == 0, "a note longer than one code is cut into several");
    QString joined = share->property("partText").toString();
    sendKey(window, Qt::Key_Right); // the code has the keyboard
    check(waitFor([&] { return share->property("index").toInt() == 1; }), "→ on the code shows the next one");
    joined += share->property("partText").toString();
    QQuickItem *next = shownNamed(window->contentItem(), u"qrCodeNext"_s);
    check(next != nullptr, "several codes have a “Next code” button");
    for (int i = 2; i < count && next; ++i) {
        tapOrClick(window, pointIn(next), touch);
        waitFor([&] { return share->property("index").toInt() == i; });
        joined += share->property("partText").toString();
    }
    view = shownNamed(window->contentItem(), u"qrCodeView"_s);
    check(share->property("index").toInt() == count - 1 && joined == textOf(share) && view
                  && view->property("text").toString() == share->property("partText").toString()
                  && view->property("modules").toInt() >= 21,
          "the codes walked in turn are drawn and join into the note's text");
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return !dialog->property("opened").toBool(); }), "Escape closes the QR code dialog");
    ws->deletePage(path);
    ws->deletePage(longPath);
    app->goHome();
    settle(300);
}

/// Encrypted notes (docs/UI.md "Encrypted notes"): a page with a fragment as Meld Encrypt writes
/// it — its lock chip tapped, a wrong password refused, the right one shows the text, edited and
/// saved (the file holds a new fragment that opens with the password, and not the plaintext) —;
/// an encrypted page unlocked with the password remembered from the fragment, typed into and saved
/// encrypted, then locked again by "Lock encrypted notes" (its lock panel back).
void checkEncryption(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    WorkspaceEncryption *enc = ws->encryption();
    const QString passwordText = u"samotest-hasło"_s;
    const crypto::SecureBytes password = crypto::SecureBytes::fromUtf8(passwordText);
    const QString fragment = encryption::encryptFragment(u"tajny PIN 4711"_s, password, u"podpowiedź samotestu"_s);
    const QString path = ws->newPagePath(u"Samotest szyfrowania"_s);
    enc->lockAll();
    check(ws->write(path, u"- Konto: "_s + fragment + u"\n"_s), "a page with an encrypted fragment is written");
    app->openPage(path);
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, path);
    QObject *controller = controllerOf(editor);
    check(controller && waitFor([&] { return renderedRow(controller, 0).contains(u"href=\"encrypted:"_s); }, 10000),
          "the fragment is a locked chip");
    QQuickItem *text = nullptr;
    // (A chip's spaces are no-break ones: one word of the hint is looked for.)
    check(waitFor([&] { return (text = renderedTextContaining(window->contentItem(), u"samotestu"_s)); }, 10000),
          "the chip shows the hint");
    settle(300);
    if (text)
        tapOrClick(window, linkPoint(text, u"encrypted:"_s), touch);
    const auto openDialog = [window]() -> QObject * {
        for (QObject *dialog : window->findChildren<QObject *>(u"encryptedTextDialog"_s)) {
            if (dialog->property("opened").toBool())
                return dialog;
        }
        return nullptr;
    };
    QObject *dialog = nullptr;
    check(waitFor([&] { return (dialog = openDialog()) != nullptr; }, 10000), "a tap on the chip opens its dialog");
    if (!dialog)
        return;
    const auto mode = [&] { return dialog->property("mode").toString(); };
    check(waitFor([&] { return mode() == u"unlock" && !dialog->property("working").toBool(); }, 30000),
          "nothing is remembered: it asks for the password");
    QQuickItem *field = shownNamed(window->contentItem(), u"encryptedPasswordField"_s);
    check(field != nullptr, "the dialog has a password field");
    if (!field)
        return;
    field->setProperty("text", u"złe hasło"_s);
    uidriver::callQml(dialog, "tryAccept", {});
    check(waitFor([&] { return !dialog->property("error").toString().isEmpty(); }, 30000) && mode() == u"unlock",
          "a wrong password is refused with a message");
    field->setProperty("text", passwordText);
    uidriver::callQml(dialog, "tryAccept", {});
    check(waitFor([&] { return mode() == u"edit"; }, 30000), "the right password opens it");
    QQuickItem *area = shownNamed(window->contentItem(), u"encryptedTextField"_s);
    check(area && area->property("text").toString() == u"tajny PIN 4711"_s, "the dialog shows the decrypted text");
    if (!area)
        return;
    area->setProperty("text", u"tajny PIN 9182"_s);
    uidriver::callQml(dialog, "tryAccept", {});
    check(waitFor([&] { return !dialog->property("opened").toBool(); }, 30000), "Save closes the dialog");
    QString saved;
    check(waitFor(
                  [&] {
                      saved = ws->readFile(path);
                      return !saved.contains(fragment)
                             && saved.contains(u"%%\U0001F510γ \U0001F4A1podpowiedź samotestu"_s);
                  },
                  10000),
          "the page holds a new fragment with its hint");
    const auto span = markdown::findEncryptedFragments(saved).value(0);
    check(!saved.contains(u"9182"_s) && encryption::decryptFragment(saved, span, password).text == u"tajny PIN 9182"_s,
          "it opens with the password, and the text is nowhere in the file");

    // A whole encrypted page: the password typed for the fragment is remembered and opens it.
    const QString pagePath = paths::join(paths::dirname(path), u"Samotest sejfu.mdenc"_s);
    check(ws->writeFile(pagePath, encryption::writeNoteFile(u"- sejf: 3141\n"_s, password, u"podpowiedź"_s)),
          "an encrypted page is written");
    app->openPage(pagePath);
    editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, pagePath);
    controller = controllerOf(editor);
    check(controller && waitFor([&] { return renderedRow(controller, 0).contains(u"3141"_s); }, 30000),
          "the remembered password unlocks the page: its text is in the editor");
    if (!controller)
        return;
    QMetaObject::invokeMethod(controller, "setEditText", Q_ARG(int, 0), Q_ARG(QString, u"sejf: 2718"_s),
                              Q_ARG(int, 10));
    QMetaObject::invokeMethod(controller, "save");
    QString file;
    check(waitFor(
                  [&] {
                      file = ws->readFile(pagePath);
                      return encryption::decryptNote(file, password).text.contains(u"2718"_s);
                  },
                  10000),
          "what is typed is saved encrypted");
    check(!file.contains(u"2718"_s) && encryption::readNoteFile(file).has_value(),
          "the file holds Meld Encrypt's JSON only");
    enc->lockAll();
    check(waitFor([&] { return shownNamed(window->contentItem(), u"encryptedPage"_s) != nullptr; }, 10000),
          "“Lock encrypted notes” locks the open page again");
    ws->deletePage(path);
    ws->deletePage(pagePath);
    app->goHome();
    settle(300);
}

/// The app lock (docs/UI.md "App lock"): a PIN set, the app left and back (the lock screen over
/// everything, the stage hidden), a wrong PIN refused, the right one opens it; the lock off again.
void checkAppLock(QQuickWindow *window, AppController *app, const Check &check)
{
    AppLockController *lock = app->appLock();
    QVariantMap result = lock->setPin(QString(), u"2580"_s);
    check(result.value(u"ok"_s).toBool() && lock->enabled() && !lock->locked(), "a PIN turns the app lock on");
    lock->setBackgroundMinutes(0);
    lock->applicationStateChanged(Qt::ApplicationSuspended);
    lock->applicationStateChanged(Qt::ApplicationActive);
    check(lock->locked(), "back from the background, the app is locked");
    const auto lockPopup = [window]() -> QObject * {
        for (QObject *popup : window->findChildren<QObject *>(u"lockScreen"_s)) {
            if (popup->property("opened").toBool())
                return popup;
        }
        return nullptr;
    };
    QObject *popup = nullptr;
    check(waitFor([&] { return (popup = lockPopup()) != nullptr; }, 10000), "the lock screen is up");
    check(shownNamed(window->contentItem(), u"shellMainPane"_s) == nullptr
                  && shownNamed(window->contentItem(), u"shellTopBar"_s) == nullptr,
          "nothing of the notebook is shown under it");
    int answers = 0;
    bool unlocked = false;
    const QMetaObject::Connection answered =
            QObject::connect(lock, &AppLockController::unlockFinished, lock, [&](bool ok, const QString &) {
                ++answers;
                unlocked = ok;
            });
    lock->unlock(u"1111"_s);
    check(waitFor([&] { return answers == 1; }, 30000) && !unlocked && lock->locked(), "a wrong PIN is refused");
    if (popup)
        check(waitFor([&] { return !popup->property("error").toString().isEmpty(); }), "the screen says why");
    lock->unlock(u"2580"_s);
    check(waitFor([&] { return answers == 2; }, 30000) && unlocked && !lock->locked(), "the right PIN opens it");
    QObject::disconnect(answered);
    check(waitFor([&] { return !popup || !popup->property("opened").toBool(); }, 10000), "the lock screen goes");
    result = lock->turnOff(u"2580"_s);
    check(result.value(u"ok"_s).toBool() && !lock->enabled(), "the lock is turned off with its PIN");
    settle(300);
}

/// The AI assistant's ✨ on the top bar: none while the assistant is off; switched on, its menu on
/// a page — "Summarise this page" enabled —, "New conversation" opening the AI chat on a new
/// conversation about the page (its chip, the field, the suggestions; nothing sent: no model is
/// asked), Back returning to the page, "Conversations" opening the list, "AI settings…" opening the
/// settings' Extensions section.
void checkAiButton(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    AppSettings *settings = app->settings();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const bool was = settings->assistantEnabled();
    const QString page = u"Projekty/Remont mieszkania.md"_s;
    settings->setAssistantEnabled(false);
    app->openPage(page);
    check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == page; }),
          "a page is open for the AI button");
    settle(200);
    check(named(u"topBarAi"_s) == nullptr, "no ✨ on the top bar while the AI assistant is off");
    check(!app->commands()->ids().contains(u"go.chat"_s), "and no AI chat in the palette");
    settings->setAssistantEnabled(true);
    QQuickItem *button = nullptr;
    check(waitFor([&] { return (button = named(u"topBarAi"_s)) != nullptr; }), "the assistant on: ✨ on the top bar");
    check(waitFor([&] {
              const auto commands = app->workspace()->extensions()->commands();
              return std::ranges::any_of(commands, [](const extensions::CommandInfo &c) {
                  return c.extension == u"asystent" && c.name == u"chat" && !c.palette;
              });
          }, 10000),
          "the assistant is loaded: its turn of the chat, no palette command");
    check(app->commands()->ids().contains(u"go.chat"_s) && app->commands()->ids().contains(u"ai.newChat"_s)
                  && !app->commands()->ids().contains(u"ext.asystent.chat"_s),
          "the palette has the AI chat and a new conversation, not the assistant's turn");
    const auto openMenu = [&] {
        closeMenus(window);
        if (QQuickItem *b = named(u"topBarAi"_s))
            tapOrClick(window, pointIn(b), touch);
        return waitFor([&] { return openMenus(window) == 1 && named(u"aiAsk"_s) != nullptr; });
    };
    check(openMenu(), "a tap or click on ✨ opens its menu");
    QQuickItem *summarize = named(u"aiSummarize"_s);
    check(summarize && summarize->isEnabled() && named(u"aiSettings"_s) != nullptr && named(u"aiChats"_s) != nullptr,
          "on a page: “Summarise this page” enabled, the conversations and the AI's settings");
    // "New conversation": the chat, about the page on screen; nothing is sent yet.
    if (QQuickItem *ask = named(u"aiAsk"_s))
        tapOrClick(window, pointIn(ask), touch);
    check(waitFor([&] {
              return app->currentView() == u"chat" && app->currentRoute().value(u"new"_s).toBool()
                     && named(u"chatInput"_s) != nullptr;
          }),
          "“New conversation” opens the AI chat with its field");
    QQuickItem *chip = named(u"chatPage"_s);
    check(chip && chip->property("text").toString() == u"Remont mieszkania"_s,
          "the page on screen goes along: its chip above the field");
    check(named(u"chatSuggestSummary"_s) != nullptr && named(u"chatEmpty"_s) != nullptr,
          "a new conversation suggests what to ask, a summary of the page among it");
    // The on-screen keyboard up (simulated, over more than half the window): the suggestions give
    // way, the field stays whole above the keyboard (they pushed it under the keyboard).
    if (QQmlEngine *engine = qmlEngine(window->contentItem())) {
        auto *insets = engine->singletonInstance<brulion::ui::KeyboardInsets *>("Brulion", "KeyboardInsets");
        QQuickItem *field = named(u"chatInput"_s);
        const qreal keyboard = std::round(window->height() * 0.55);
        if (insets && field) {
            insets->setSimulated(keyboard);
            check(waitFor([&] {
                      const QRectF box = field->mapRectToScene(QRectF(0, 0, field->width(), field->height()));
                      return field->isVisible() && box.top() >= 0 && box.bottom() <= window->height() - keyboard + 1;
                  }),
                  "the keyboard up in a new conversation: the message field stays above it");
            const QRectF box = field->mapRectToScene(QRectF(0, 0, field->width(), field->height()));
            std::fprintf(stderr, "selftest: the chat's field at %.0f–%.0f, the keyboard's top %.0f\n", box.top(),
                         box.bottom(), window->height() - keyboard);
            insets->setSimulated(-1);
        } else {
            check(false, "KeyboardInsets and the chat's field are there");
        }
    }
    QQuickItem *send = named(u"chatSend"_s);
    check(send && !send->isEnabled(), "nothing typed: nothing to send");
    check(app->workspace()->chats()->runningCount() == 0, "no conversation was started by opening the chat");
    app->back();
    check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == page; }), "Back returns to the page");
    settle(300);
    check(openMenu(), "the menu opens again");
    if (QQuickItem *list = named(u"aiChats"_s))
        tapOrClick(window, pointIn(list), touch);
    check(waitFor([&] {
              return app->currentView() == u"chat" && app->currentRoute().value(u"path"_s).toString().isEmpty()
                     && named(u"chatConversations"_s) != nullptr;
          }),
          "“Conversations” opens the list of conversations");
    // An answer with a tinted span (inline code) is shown by a TextEdit: its bubble is still as
    // wide as its text (it was some 50 px, a few letters a line, while only a plain text measured it).
    const QString talk = u"AI/2026-11-19 Co widać na obrazku.md"_s;
    app->workspace()->writeFile(talk, u"---\ntasks: ignore\n---\n- 🧑 Co widać na obrazku?\n- 🤖 Na obrazku "
                                      u"`paragon.png` widać dziennik z dwoma dniami: środą, 14 października, i "
                                      u"wtorkiem, 13 października — żółte zakładki, zadania i notatki.\n"_s);
    app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, talk}});
    QQuickItem *answer = nullptr;
    check(waitFor([&] { return (answer = named(u"chatMessageAi"_s)) != nullptr; }), "a conversation shows its answer");
    check(answer && waitFor([&] { return answer->width() > 200; }),
          qPrintable(
                  u"an answer with inline code fills its bubble's width (%1 px)"_s.arg(answer ? answer->width() : 0)));
    app->back();
    check(waitFor([&] { return app->currentView() == u"chat" && named(u"chatConversations"_s) != nullptr; }),
          "Back returns to the conversations");
    app->workspace()->deletePage(talk);
    app->back();
    check(waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == page; }), "Back returns to the page again");
    settle(300);
    check(openMenu(), "and the menu opens once more");
    if (QQuickItem *more = named(u"aiSettings"_s))
        tapOrClick(window, pointIn(more), touch);
    check(waitFor([&] {
              return app->currentView() == u"settings"
                     && app->currentRoute().value(u"section"_s).toString() == u"ai";
          }),
          "“AI settings…” opens Settings → AI");
    settings->setAssistantEnabled(was);
    closeMenus(window);
    app->goHome();
    settle(300);
}

/// Drawings in an AI answer (docs/UI.md "AI chat"): a conversation whose answer holds a chart of its
/// own table, a display formula and a Mermaid diagram shows them in parts, drawn by the editor's
/// items, the bubble as wide as its widest part; a tap on the diagram opens it large, Close (Escape
/// with a keyboard) closes it; its menu has Copy source. Then ChatActivity under each "Tool calls in chat": the summary line,
/// which calls show — the list open, closed (the running and the failed ones), only the failed, none
/// behind the folded line —, and the status line's title hidden with "Hide all".
void checkChatDrawings(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    AppSettings *settings = app->settings();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    // (The chat's field takes the keyboard and goes with the view, the journal's editor takes it then:
    // the focus is given back after.)
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    const QString talk = u"AI/2026-11-22 Rysunki w odpowiedzi.md"_s;
    app->workspace()->writeFile(talk, u"---\ntasks: ignore\n---\n- 🧑 Pokaż przychody i proces\n- 🤖 Przychody:\n\n"
                                      u"  | Miesiąc | Przychód |\n  |---|--:|\n  | Styczeń | 1 200 zł |\n  | Luty | 1 500 zł |\n\n"
                                      u"  ```chart\n  type: bar\n  title: Budżet\n  ```\n\n  $$\\frac{a}{b}$$\n\n"
                                      u"  ```mermaid\n  flowchart LR\n    A[Pomysł] --> B{Czy warto?}\n    B --> C[Zrób to]\n  ```\n"_s);
    app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, talk}});
    QQuickItem *diagram = nullptr;
    check(waitFor([&] { return (diagram = named(u"chatSegmentDiagram"_s)) != nullptr; }),
          "an answer with a diagram shows it drawn");
    QQuickItem *chart = named(u"chatSegmentChart"_s);
    check(chart && chart->property("status").toString() == u"ok" && chart->width() >= 200,
          "the chart of the answer's own table is drawn across the bubble");
    check(diagram && diagram->property("status").toString() == u"ok" && named(u"chatSegmentMath"_s) != nullptr,
          "and the diagram and the display formula");
    QQuickItem *answer = named(u"chatMessageAi"_s);
    check(answer && chart && answer->width() >= chart->width(), "the bubble is as wide as its widest part");
    // A tap on the diagram: it opens large; Close closes it. (The bubble's row takes the press, not
    // the diagram, which has no handler of its own: steadyItem() would refuse it — its point only
    // has to stay put.)
    QPointF at;
    const auto steadyDiagram = [&] {
        QPointF was(-1, -1);
        QQuickItem *found = nullptr;
        const bool still = waitFor([&] {
            found = named(u"chatSegmentDiagram"_s);
            const QPointF now = found ? pointIn(found) : QPointF(-1, -1);
            const bool same = found && now == was && uidriver::onScreen(window, found);
            was = now;
            if (!same)
                settle(100);
            return same;
        });
        at = was;
        return still ? found : nullptr;
    };
    if (diagram)
        uidriver::scrollIntoView(window, diagram);
    mouseMove(window, QPointF(1, 1)); // (away: no tooltip opens)
    diagram = steadyDiagram();
    if (diagram)
        tapOrClick(window, at, touch);
    QQuickItem *large = nullptr;
    check(waitFor([&] { return (large = named(u"chatDrawingViewerDiagram"_s)) != nullptr; }),
          "a tap on the diagram opens it large");
    check(large && large->property("status").toString() == u"ok" && large->width() > (diagram ? diagram->width() : 0) - 1,
          "drawn there at the window's width");
    check(named(u"chatDrawingViewerCopy"_s) != nullptr, "with Copy source");
    // Close with a finger; Escape with a keyboard (a click would leave the pointer on the button,
    // hidden with the viewer, and its tooltip open over the checks after).
    if (touch) {
        if (steadyItem(window, [&] { return named(u"chatDrawingViewerClose"_s); }, &at))
            tapOrClick(window, at, touch);
    } else {
        uidriver::sendKey(window, Qt::Key_Escape, Qt::NoModifier, QString(), 50);
    }
    check(waitFor([&] { return named(u"chatDrawingViewerDiagram"_s) == nullptr; }),
          touch ? "Close closes it" : "Escape closes it");
    // Its menu: Copy source.
    diagram = steadyDiagram();
    if (diagram) {
        if (touch)
            longPressForMenu(window, at);
        else
            mouseClick(window, at, Qt::RightButton);
    }
    check(waitFor([&] { return named(u"chatMessageCopySource"_s) != nullptr; }), "the menu on a drawing has Copy source");
    closeMenus(window);
    mouseMove(window, QPointF(1, 1)); // (away: no tooltip opens)
    app->back();
    settle(200);
    app->workspace()->deletePage(talk);
    // (A tooltip of the chat's buttons, hidden now, would take the Back key of the checks after.)
    closeToolTipsWaitingForDeletion(window);

    // Code blocks of an answer (docs/UI.md "AI chat"): in their language's syntax colours
    // (CodeHighlighter), a diff's lines tinted across the block, a long line scrolled sideways —
    // never wrapped — with a fade at the edge.
    const QString codeTalk = u"AI/2026-11-22 Kod w odpowiedzi.md"_s;
    app->workspace()->writeFile(codeTalk, u"---\ntasks: ignore\n---\n- 🧑 Pokaż kod\n- 🤖 Proszę:\n\n"
                                          u"  ```py\n  def żółw(x):\n      return \"ok\"  # komentarz\n  ŁAŃCUCH = \""_s
                                                  + QString(240, u'ł')
                                                  + u"\"\n  ```\n\n  ```diff\n  -TSP = 5\n  +TSP = 4.93\n  +TBSP = 14.79\n  ```\n"_s);
    app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, codeTalk}});
    const auto shownAll = [&](const QString &name) {
        QList<QQuickItem *> out;
        for (QQuickItem *item : uidriver::allItems(window->contentItem())) {
            if (item->objectName() == name && item->isVisible())
                out.append(item);
        }
        return out;
    };
    QList<QQuickItem *> codeBlocks;
    check(waitFor([&] { return (codeBlocks = shownAll(u"chatSegmentCode"_s)).size() == 2; }),
          qPrintable(u"the answer's two blocks of code are code blocks (%1)"_s.arg(codeBlocks.size())));
    if (codeBlocks.size() == 2) {
        std::ranges::sort(codeBlocks, {}, [&](QQuickItem *b) { return b->mapToScene(QPointF()).y(); });
        QQuickItem *py = codeBlocks.at(0);
        QQuickItem *diff = codeBlocks.at(1);
        const auto childNamed = [](QQuickItem *in, const QString &name) {
            for (QQuickItem *item : uidriver::allItems(in)) {
                if (item->objectName() == name)
                    return item;
            }
            return static_cast<QQuickItem *>(nullptr);
        };
        auto *highlighter = py->property("codeHighlighter").value<QObject *>();
        QQuickItem *text = childNamed(py, u"chatSegmentCodeText"_s);
        auto *quickDoc = text ? text->property("textDocument").value<QQuickTextDocument *>() : nullptr;
        QTextDocument *doc = quickDoc ? quickDoc->textDocument() : nullptr;
        check(highlighter && highlighter->property("lexer").toString() == u"python" && doc && doc->blockCount() == 3,
              "the block of ```py is lexed as Python, its three lines in its text");
        const auto colourAt = [&](int line, int column) {
            const QTextBlock block = doc ? doc->findBlockByNumber(line) : QTextBlock();
            if (block.isValid() && block.layout()) {
                for (const QTextLayout::FormatRange &r : block.layout()->formats()) {
                    if (column >= r.start && column < r.start + r.length)
                        return r.format.foreground().color();
                }
            }
            return QColor();
        };
        const QColor ink = text ? text->property("color").value<QColor>() : QColor();
        const QColor keyword = colourAt(0, 0), string = colourAt(1, 11);
        check(keyword.isValid() && string.isValid() && keyword != ink && string != ink && keyword != string,
              qPrintable(u"“def” and the string in syntax colours (%1, %2; the text %3)"_s.arg(keyword.name(), string.name(), ink.name())));
        QQuickItem *scroll = childNamed(py, u"chatSegmentCodeScroll"_s);
        QQuickItem *fade = childNamed(py, u"chatSegmentCodeFade"_s);
        check(text && text->property("lineCount").toInt() == 3 && scroll && scroll->property("interactive").toBool()
                      && fade && fade->isVisible(),
              "its long line is not wrapped: the block scrolls sideways, a fade at its edge");
        QList<QQuickItem *> tints = shownAll(u"chatSegmentCodeTint"_s);
        std::ranges::sort(tints, {}, [](QQuickItem *t) { return t->y(); });
        check(tints.size() == 2 && std::ranges::all_of(tints, [&](QQuickItem *t) {
                  return t->parentItem() == diff && qAbs(t->width() - diff->width()) < 1;
              }) && qAbs(tints.at(1)->height() - 2 * tints.at(0)->height()) < 1 && tints.at(0)->height() > 8,
              qPrintable(u"the diff's removed line and its two added ones tinted across the block (%1 tints)"_s.arg(tints.size())));
        auto *diffHighlighter = diff->property("codeHighlighter").value<QObject *>();
        check(diffHighlighter && diffHighlighter->property("lexer").toString() == u"diff", "the diff lexed as one");
    }
    app->back();
    settle(200);
    app->workspace()->deletePage(codeTalk);
    closeToolTipsWaitingForDeletion(window);

    // ChatActivity under "Tool calls in chat" (made here: a turn of an agent is no part of the
    // self-test).
    QQmlEngine *engine = qmlEngine(window->contentItem());
    QQmlComponent component(engine);
    component.setData("import QtQuick\nimport Brulion\nChatActivity { width: 420 }", QUrl(u"qrc:/selftest/ChatActivityCheck.qml"_s));
    std::unique_ptr<QObject> made(component.create());
    auto *card = qobject_cast<QQuickItem *>(made.get());
    check(card != nullptr, qPrintable(u"ChatActivity is made (%1)"_s.arg(component.errorString())));
    if (!card)
        return;
    card->setParentItem(window->contentItem());
    card->setVisible(true);
    const QString was = settings->chatToolCalls();
    const auto call = [](const QString &title, const QString &kind, const QString &status) {
        return QVariant(QVariantMap{{u"title"_s, title}, {u"kind"_s, kind}, {u"status"_s, status}, {u"output"_s, QString()},
                                    {u"diffPath"_s, QString()}, {u"diffOld"_s, QString()}, {u"diffNew"_s, QString()}});
    };
    const QVariantList tools{call(u"Read Dom.md"_s, u"read"_s, u"completed"_s), call(u"Read Plan.md"_s, u"read"_s, u"completed"_s),
                             call(u"Run make"_s, u"execute"_s, u"failed"_s), call(u"Edit Dom.md"_s, u"edit"_s, u"completed"_s),
                             call(u"Run sh"_s, u"execute"_s, u"in_progress"_s), call(u"Search zadania"_s, u"search"_s, u"completed"_s)};
    const auto shownCalls = [&] {
        int n = 0;
        for (QQuickItem *item : uidriver::allItems(card))
            n += item->objectName() == u"chatToolCall" && item->isVisible();
        return n;
    };
    const auto shownItem = [&](const QString &name) {
        for (QQuickItem *item : uidriver::allItems(card)) {
            if (item->objectName() == name && item->isVisible())
                return item;
        }
        return static_cast<QQuickItem *>(nullptr);
    };
    settings->setChatToolCalls(u"all"_s);
    card->setProperty("tools", tools);
    QQuickItem *summary = shownItem(u"chatToolsSummaryText"_s);
    check(summary && summary->property("text").toString() == shell::toolSummary(tools)
                  && summary->property("text").toString().contains(u" · "_s),
          qPrintable(u"the calls in words: “%1”"_s.arg(summary ? summary->property("text").toString() : QString())));
    check(shownCalls() == 4 && shownItem(u"chatToolsEarlier"_s) != nullptr, "Show all: the newest four, the earlier ones behind a line");
    // The summary closes the list (its tap): the running and the failed calls stay.
    card->setProperty("listOpen", false);
    check(waitFor([&] { return shownCalls() == 2 && shownItem(u"chatToolsEarlier"_s) == nullptr; }),
          "closed: the call running and the one that failed");
    settings->setChatToolCalls(u"hideFinished"_s);
    check(waitFor([&] { return shownCalls() == 2 && shownItem(u"chatToolsSummary"_s) != nullptr; }),
          "Hide finished: the same, the summary there to open the list");
    settings->setChatToolCalls(u"hideAll"_s);
    check(waitFor([&] { return shownCalls() == 1 && shownItem(u"chatToolsSummary"_s) == nullptr && card->isVisible(); }),
          "Hide all: only the call that failed");
    const auto hides = [&](const QString &status) {
        QVariant result;
        return uidriver::callQml(card, "hidesStatus", {status}, &result) && result.toBool();
    };
    check(hides(u"Run sh"_s) && !hides(u"Claude Code is working…"_s), "and the status line hides a call's title");
    // Folded (the default): one line — no finished call under it, not even the failed one (the
    // line counts it), only the one running; a tap on it opens the newest four.
    settings->setChatToolCalls(u"folded"_s);
    check(waitFor([&] { return shownCalls() == 1 && shownItem(u"chatToolsSummary"_s) != nullptr && card->isVisible(); }),
          "Folded: the summary line and the call running");
    check(!hides(u"Run sh"_s), "Folded: the status line keeps the call's title");
    card->setProperty("listOpen", true);
    check(waitFor([&] { return shownCalls() == 4 && shownItem(u"chatToolsEarlier"_s) != nullptr; }),
          "Folded, opened: the newest four, the earlier ones behind a line");
    card->setProperty("listOpen", false);
    const QVariantList plan{QVariantMap{{u"content"_s, u"Przeczytać Dom.md"_s}, {u"status"_s, u"completed"_s}},
                            QVariantMap{{u"content"_s, u"Poprawić błąd"_s}, {u"status"_s, u"in_progress"_s}}};
    card->setProperty("tools", QVariantList());
    card->setProperty("plan", plan);
    summary = nullptr;
    check(waitFor([&] {
              summary = shownItem(u"chatToolsSummaryText"_s);
              return summary && shownItem(u"chatPlanEntry"_s) == nullptr && summary->property("text").toString().contains(u"1"_s)
                     && summary->property("text").toString().contains(u"2"_s);
          }),
          "Folded, a plan and no calls: the plan behind the line that counts its steps");
    // A running turn (docs/UI.md "A thread in Agenci"), folded: "Working for 12 s", what it does
    // (not a call's title: the call shows it), the plan as a checklist, the calls that ended in
    // the summary line, the running one open.
    const QVariantList plan3{QVariantMap{{u"content"_s, u"Przeczytać Dom.md"_s}, {u"status"_s, u"completed"_s}},
                             QVariantMap{{u"content"_s, u"Poprawić błąd"_s}, {u"status"_s, u"in_progress"_s}},
                             QVariantMap{{u"content"_s, u"Uruchomić testy"_s}, {u"status"_s, u"pending"_s}}};
    const QVariantList running{call(u"Read Dom.md"_s, u"read"_s, u"completed"_s), call(u"Edit Dom.md"_s, u"edit"_s, u"completed"_s),
                               call(u"Run sh"_s, u"execute"_s, u"in_progress"_s)};
    card->setProperty("working", true);
    card->setProperty("seconds", 12);
    card->setProperty("status", u"Run sh"_s);
    card->setProperty("plan", plan3);
    card->setProperty("tools", running);
    const auto shownCount = [&](const QString &name) {
        int n = 0;
        for (QQuickItem *item : uidriver::allItems(card))
            n += item->objectName() == name && item->isVisible();
        return n;
    };
    QQuickItem *working = nullptr;
    check(waitFor([&] {
              working = shownItem(u"chatWorkingText"_s);
              return working && working->property("text").toString().contains(u"12"_s);
          }),
          qPrintable(u"Running: “%1”"_s.arg(working ? working->property("text").toString() : QString())));
    check(shownItem(u"chatWorkingStatus"_s) == nullptr, "a call's title is not said twice");
    card->setProperty("status", u"Czytam „Dom”…"_s);
    check(waitFor([&] {
              QQuickItem *status = shownItem(u"chatWorkingStatus"_s);
              return status && status->property("text").toString() == u"Czytam „Dom”…";
          }),
          "what it does, after the time");
    QQuickItem *planHeader = shownItem(u"chatPlanHeader"_s);
    check(planHeader && planHeader->property("text").toString().contains(u"1"_s) && planHeader->property("text").toString().contains(u"3"_s)
                  && shownCount(u"chatPlanEntry"_s) == 3,
          "the plan as a checklist under its count, also folded");
    summary = shownItem(u"chatToolsSummaryText"_s);
    check(summary && summary->property("text").toString() == shell::toolSummary(QVariantList{running.at(0), running.at(1)})
                  && shownCalls() == 1,
          qPrintable(u"the calls that ended in the line (“%1”), the running one open"_s.arg(summary ? summary->property("text").toString()
                                                                                                         : QString())));
    // The turn answered: one quiet line, no card (its work log above the answer).
    card->setProperty("working", false);
    card->setProperty("finished", true);
    card->setProperty("seconds", 17);
    QVariantList ended = running;
    QVariantMap last = ended.last().toMap();
    last.insert(u"status"_s, u"completed"_s);
    ended[2] = last;
    card->setProperty("tools", ended);
    check(waitFor([&] {
              summary = shownItem(u"chatToolsSummaryText"_s);
              return summary && summary->property("text").toString().contains(u"17"_s) && shownItem(u"chatWorkingHeader"_s) == nullptr
                     && shownCount(u"chatPlanEntry"_s) == 0 && shownCalls() == 0
                     && card->property("color").value<QColor>().alpha() == 0;
          }),
          "Finished: one quiet line “Worked for 17 s · …”, no card");
    card->setProperty("listOpen", true);
    check(waitFor([&] { return shownCount(u"chatPlanEntry"_s) == 3 && shownCalls() == 3 && card->property("color").value<QColor>().alpha() > 0; }),
          "opened: the plan and the calls as they ended, on a card");
    card->setProperty("listOpen", false);
    card->setProperty("finished", false);
    card->setProperty("status", QString());
    card->setProperty("plan", QVariantList());
    card->setProperty("tools", tools);
    settings->setChatToolCalls(u"hideAll"_s);
    card->setProperty("tools", QVariantList{call(u"Read Dom.md"_s, u"read"_s, u"completed"_s)});
    check(waitFor([&] { return !card->isVisible(); }), "nothing failed and no plan: nothing shown");
    settings->setChatToolCalls(u"all"_s);
    check(waitFor([&] { return card->isVisible() && shownCalls() == 1; }), "Show all again: the call");
    check(!hides(u"Read Dom.md"_s), "its title in the status line");
    settings->setChatToolCalls(was);
    made.reset();
    settle(100);
    // (Where it was, as the checks after expect it — also on the ✨ button hidden meanwhile.)
    if (focused)
        focused->forceActiveFocus();
}

/// Side chats (docs/UI.md "AI chat"): "/b" in a conversation's field offers the app's /btw among the
/// slash commands; "/btw <question>" sent makes a side chat beside the conversation — its pane opens
/// with its question (and the failure of its turn: the partner does not run here), the route names it,
/// the conversation's page keeps every word —; Close closes the pane; the list of conversations shows
/// the conversation, never its side chat; deleting the conversation takes the side chat along.
void checkChatSideChat(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    WorkspaceChats *chats = app->workspace()->chats();
    const QString talk = u"AI/2026-11-23 Rozmowa z boczną.md"_s;
    // (A partner that does not run here: its turns fail at once, no model is needed.)
    const QString content =
            u"---\ntasks: ignore\npartner: nikt/rozmowa\n---\n- 🧑 Plan wyjazdu\n- 🤖 Pociąg o 7:15.\n"_s;
    app->workspace()->writeFile(talk, content);
    app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, talk}});
    QQuickItem *input = nullptr;
    check(waitFor([&] { return (input = named(u"chatInput"_s)) != nullptr && named(u"chatMessageAi"_s) != nullptr; }),
          "a conversation shows its field");
    if (input)
        input->setProperty("text", u"/b"_s);
    check(waitFor([&] {
              QQuickItem *chip = named(u"chatCommand"_s);
              return chip && chip->property("text").toString() == u"/btw";
          }),
          "“/b” offers the app's /btw among the slash commands");
    if (input)
        input->setProperty("text", u"/btw Ile kosztuje bilet ulgowy?"_s);
    QPointF at;
    if (steadyItem(window, [&] { return named(u"chatSend"_s); }, &at))
        tapOrClick(window, at, touch);
    QString side;
    check(waitFor([&] {
              side = app->currentRoute().value(u"side"_s).toString();
              return !side.isEmpty() && named(u"chatSidePane"_s) != nullptr && named(u"chatSideUser"_s) != nullptr;
          }),
          "/btw opens a side chat beside the conversation, its question in its pane");
    check(chats->sideOf(side) == talk && app->currentRoute().value(u"path"_s).toString() == talk,
          "the side chat is of the conversation shown");
    check(app->workspace()->read(talk) == content, "the conversation's page gets no word of it");
    check(waitFor([&] { return named(u"chatSideFailure"_s) != nullptr; }), "its turn's failure shows in the pane");
    check(named(u"chatConversation"_s) == nullptr || named(u"chatSideChat"_s) != nullptr,
          "the conversation lists it under its header (a wide window: beside it)");
    if (steadyItem(window, [&] { return named(u"chatSideClose"_s); }, &at))
        tapOrClick(window, at, touch);
    check(waitFor([&] {
              return named(u"chatSidePane"_s) == nullptr && app->currentRoute().value(u"side"_s).toString().isEmpty();
          }),
          "Close closes the side chat");
    // The list: the conversation, never its side chat.
    app->navigate({{u"view"_s, u"chat"_s}});
    check(waitFor([&] { return named(u"chatConversation_Rozmowa z boczną"_s) != nullptr; }),
          "the list shows the conversation");
    check(named(u"chatConversation_"_s + chats->nameOf(side)) == nullptr, "and not its side chat");
    // Deleted: its side chat goes with it.
    check(!chats->remove(talk).isEmpty() && chats->lastRemoved().size() == 2 && !app->workspace()->exists(side),
          "deleting the conversation takes its side chat along");
    mouseMove(window, QPointF(1, 1)); // (away: no tooltip opens)
    app->goHome();
    settle(300);
    closeToolTipsWaitingForDeletion(window);
    if (focused)
        focused->forceActiveFocus();
}

/// Code mode's AI in the self-test (checkCodeMode): a model of the device that answers by what it
/// is asked — a commit message, a thread's title, a pull request's text, else a branch name.
struct CodeModeModel : ai::LocalBackend {
    QList<ai::Request> requests;
    void send(const ai::Settings &, const ai::Request &request, std::function<void(const ai::Reply &)> done,
              ai::PartialCallback, std::shared_ptr<std::atomic<bool>>) override
    {
        requests << request;
        ai::Reply reply;
        reply.ok = true;
        // (The pull request's question first: it names the coding thread's conversation too.)
        reply.text = request.system.contains(u"git commit messages"_s) ? u"Popraw dodawanie w calc.py"_s
                     : request.system.contains(u"of a pull request"_s)
                             ? u"Popraw dodawanie\n\n## Summary\n- add dodaje zamiast odejmować"_s
                     : request.system.contains(u"coding thread"_s) ? u"Naprawa dodawania"_s
                                                                   : u"popraw-dodawanie"_s;
        reply.raw = "{}";
        QTimer::singleShot(0, [done, reply] { done(reply); });
    }
    bool asked(const QString &text) const
    {
        return std::ranges::any_of(requests, [&text](const ai::Request &r) {
            return !r.messages.isEmpty() && r.messages.first().content.contains(text);
        });
    }
};

#if QT_CONFIG(process)
/// checkCodeMode's AI-written git texts (wide, git): Commit with the message left empty writes it
/// and commits; the pull request's "Write with AI" fills its title and description.
void checkCodeModeGitTexts(QQuickWindow *window, const Check &check, const QString &folder, const CodeModeModel &model)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    QQuickItem *changes = named(u"codeChanges"_s);
    check(changes != nullptr, "the Changes panel is there");
    if (!changes)
        return;
    // Commit with the message left empty: the AI writes it from the change, then it commits.
    uidriver::callQml(changes, "openCommit");
    check(waitFor([&] { return named(u"gitCommitMessage"_s) != nullptr && named(u"gitCommitAiNote"_s) != nullptr; }),
          "the commit dialog says the AI writes a message left empty");
    // (The dialogs are the panel's: its QObject children, not the window's.)
    QObject *commitDialog = changes->findChild<QObject *>(u"gitCommitDialog"_s);
    if (commitDialog)
        uidriver::callQml(commitDialog, "tryAccept");
    const auto lastSubject = [&folder] {
        QProcess p;
        p.start(u"git"_s, {u"-C"_s, folder, u"log"_s, u"-1"_s, u"--format=%s"_s});
        p.waitForFinished(10000);
        return QString::fromUtf8(p.readAllStandardOutput()).trimmed();
    };
    check(waitFor([&] { return lastSubject() == u"Popraw dodawanie w calc.py"; }, 10000),
          "Commit with the field empty commits the AI's message");
    check(model.asked(u"+    return a + b"_s), "the AI was asked with the checked file's change");
    check(waitFor([&] { return named(u"gitCommitMessage"_s) == nullptr; }), "and the dialog closes");
    // The pull request's "Write with AI": its title and description from the branch's commits.
    uidriver::callQml(changes, "openPullRequest");
    QPointF at;
    if (steadyItem(window, [&] { return named(u"gitPullRequestWriteAi"_s); }, &at))
        tapOrClick(window, at, touch);
    QString seen;
    const bool filled = waitFor([&] {
        QQuickItem *title = named(u"gitPullRequestTitle"_s);
        QQuickItem *body = named(u"gitPullRequestBody"_s);
        seen = title && body ? title->property("text").toString() + u" | "_s + body->property("text").toString().left(80)
                             : u"(no dialog)"_s;
        return title && body && title->property("text").toString() == u"Popraw dodawanie"
               && body->property("text").toString().startsWith(u"## Summary"_s);
    });
    if (!filled)
        qWarning().noquote() << "selftest: the pull request dialog shows:" << seen;
    check(filled, "the pull request's “Write with AI” fills its title and description");
    check(model.asked(u"Head branch: popraw"_s) && model.asked(u"Popraw dodawanie w calc.py"_s),
          "asked with the branch's commits");
    if (QObject *prDialog = changes->findChild<QObject *>(u"gitPullRequestDialog"_s))
        QMetaObject::invokeMethod(prDialog, "reject");
    check(waitFor([&] { return named(u"gitPullRequestTitle"_s) == nullptr; }), "Cancel closes it");
    mouseMove(window, QPointF(1, 1));
    closeToolTipsWaitingForDeletion(window);
}
#endif

/// checkCodeMode's "Regenerate title" (wide): the thread's row's menu, the AI's name, the view
/// following it — the thread's page now (`thread` when it was not renamed).
QString checkCodeModeTitle(QQuickWindow *window, AppController *app, const Check &check, const CodeModeModel &model,
                           const QString &thread)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    clearToasts(window);
    mouseMove(window, QPointF(1, 1));
    QPointF at;
    if (steadyItem(window, [&] { return named(u"codeThread"_s); }, &at))
        mouseClick(window, at, Qt::RightButton);
    QQuickItem *regenerate = steadyItem(window, [&] { return named(u"codeThreadRegenerateTitle"_s); }, &at);
    check(regenerate != nullptr, "the thread's menu has Regenerate title");
    if (regenerate)
        tapOrClick(window, at, touch);
    const QString renamed = u"AI/2026-11-26 Naprawa dodawania.md"_s;
    check(waitFor([&] {
              return app->workspace()->exists(renamed) && app->currentRoute().value(u"path"_s).toString() == renamed;
          }),
          "Regenerate title renames the thread, the view following it");
    check(model.asked(u"The title now: Popraw dodawanie"_s), "the AI was asked with its name and messages");
    closeMenus(window);
    return app->workspace()->exists(renamed) ? renamed : thread;
}

/// The CodeView around `item` (an item of its own: the thread, the right panel), nullptr none.
QQuickItem *codeViewOf(QQuickItem *item)
{
    while (item && !item->property("turnHolds").isValid())
        item = item->parentItem();
    return item;
}

#if QT_CONFIG(process)
/// A checkpoint `ref` of `folder`'s working tree as it is (a commit of it on HEAD, through an index
/// of its own): a turn ending there changed nothing.
bool worktreeCheckpoint(const QString &folder, const QString &ref)
{
    const QString index = folder + u"/.git/selftest-index"_s;
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert(u"GIT_INDEX_FILE"_s, index);
    QProcess add;
    add.setProcessEnvironment(env);
    add.start(u"git"_s, {u"-C"_s, folder, u"add"_s, u"-A"_s});
    add.waitForFinished();
    QProcess tree;
    tree.setProcessEnvironment(env);
    tree.start(u"git"_s, {u"-C"_s, folder, u"write-tree"_s});
    tree.waitForFinished();
    const QString treeId = QString::fromUtf8(tree.readAllStandardOutput()).trimmed();
    QProcess commit;
    commit.start(u"git"_s, {u"-C"_s, folder, u"-c"_s, u"user.name=Selftest"_s, u"-c"_s, u"user.email=s@t"_s,
                            u"commit-tree"_s, treeId, u"-p"_s, u"HEAD"_s, u"-m"_s, u"turn"_s});
    commit.waitForFinished();
    const QString commitId = QString::fromUtf8(commit.readAllStandardOutput()).trimmed();
    QFile::remove(index);
    return !commitId.isEmpty() && QProcess::execute(u"git"_s, {u"-C"_s, folder, u"update-ref"_s, ref, commitId}) == 0;
}

/// A thread whose latest turn changed nothing (a question) folds the Changes panel to its toggle —
/// the toggle off, its count still naming the uncommitted file from before —, and the toggle shows
/// the panel anyway, its "No changes in this turn" (UX benchmark round 7, `agent-switch`: "a third
/// of the width just to say 'No changes in this turn' on a question-only thread"). The view's panel
/// given a checkpoint of the working tree as it is (`folder` has one uncommitted file).
void checkChangesFoldQuietTurn(QQuickWindow *window, const Check &check, const QString &folder)
{
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    QQuickItem *view = codeViewOf(named(u"codeRightPanel"_s));
    QQuickItem *panel = view ? named(u"codeChanges"_s) : nullptr;
    check(view && panel, "the Changes panel is shown before the quiet turn");
    const QString ref = u"refs/brulion/checkpoints/selftest-quiet"_s;
    if (!view || !panel || !worktreeCheckpoint(folder, ref)) {
        check(false, "a checkpoint for the quiet turn");
        return;
    }
    // (The panel shown by itself, not asked for on this thread: as after a switch of threads.)
    view->setProperty("changesAskedHere", false);
    panel->setProperty("checkpoint", u"selftest-quiet"_s);
    check(waitFor([&] { return panel->property("turnUnchanged").toBool() && view->property("turnQuiet").toBool(); }, 10000),
          "the thread's latest turn changed nothing");
    check(waitFor([&] { return named(u"codeRightPanel"_s) == nullptr; }), "… the Changes panel folds to its toggle");
    // (The labelled toggle in the new look; the old look's icon toggle: its action.)
    QQuickItem *toggle = named(u"codeChangesToggle"_s);
    if (toggle) {
        // (The labelled toggle's count pill; the old look's icon toggle: its badge.)
        const bool off = waitFor([&] {
            const QVariant count = toggle->property("count");
            return !toggle->property("checked").toBool()
                   && (count.isValid() ? count.toInt() > 0 : named(u"codeChangesBadge"_s) != nullptr);
        });
        if (!off)
            std::fprintf(stderr, "selftest: the folded panel's toggle: checked %d, count %d\n",
                         int(toggle->property("checked").toBool()), toggle->property("count").toInt());
        check(off, "… the toggle off, counting the uncommitted file from before");
        QPointF at;
        if (steadyItem(window, [&] { return named(u"codeChangesToggle"_s); }, &at)) {
            mouseClick(window, at);
        } else {
            check(false, "the Changes toggle stays put");
        }
    } else {
        uidriver::callQml(view, "toggleChanges");
    }
    check(waitFor([&] { return named(u"codeRightPanel"_s) != nullptr && named(u"gitNoChanges"_s) != nullptr; }),
          "the toggle shows it anyway: “No changes in this turn”");
    check(!toggle || toggle->property("checked").toBool(), "… the toggle on");
    panel->setProperty("checkpoint", QString());
    check(waitFor([&] { return !view->property("turnQuiet").toBool() && named(u"codeRightPanel"_s) != nullptr; }),
          "no turn: the panel as it was");
    QProcess::execute(u"git"_s, {u"-C"_s, folder, u"update-ref"_s, u"-d"_s, ref});
}
#endif

/// A change made while the thread's turn runs waits for the turn's end to open the Changes panel by
/// itself (UX benchmark round 5, `agent-stream`: the diff beside the stream narrowed it to "three
/// columns of small text"); a panel the user asked for stays. (A turn of an agent is no part of the
/// self-test: its `turnHolds` bound for a while — the binding back once it is gone.)
void checkChangesHeldByTurn(QQuickWindow *window, const Check &check)
{
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    QQuickItem *view = codeViewOf(named(u"codeRightPanel"_s));
    check(view != nullptr, "the Changes panel's view is found");
    if (!view)
        return;
    QQmlComponent component(qmlEngine(window->contentItem()));
    component.setData("import QtQml\nBinding { property: \"turnHolds\"; value: true }", QUrl(u"qrc:/selftest/TurnHolds.qml"_s));
    // The panel shown by itself (not asked for) while a turn runs: away until it ends.
    view->setProperty("changesAsked", false);
    const QVariantMap on{{u"target"_s, QVariant::fromValue<QObject *>(view)}};
    std::unique_ptr<QObject> holds(component.createWithInitialProperties(on));
    check(holds != nullptr, qPrintable(u"the turn's binding is made (%1)"_s.arg(component.errorString())));
    if (!holds)
        return;
    check(view->property("turnHolds").toBool() && waitFor([&] { return named(u"codeRightPanel"_s) == nullptr; }),
          "a turn runs: the change it made does not open the panel beside the stream");
    QQuickItem *toggle = named(u"codeChangesToggle"_s);
    check(toggle && !toggle->property("checked").toBool()
                  && (!toggle->property("count").isValid() || toggle->property("count").toInt() > 0),
          "… the Changes toggle counts the changed files meanwhile");
    holds.reset();
    check(!view->property("turnHolds").toBool() && waitFor([&] { return named(u"codeRightPanel"_s) != nullptr; }),
          "the turn ended: the panel opens with what it changed");
    // Asked for (shown: kept for the thread), it stays while the next turn runs.
    check(waitFor([&] { return view->property("changesAsked").toBool(); }), "shown, the panel is kept for the thread");
    holds.reset(component.createWithInitialProperties(on));
    check(holds && view->property("turnHolds").toBool() && named(u"codeRightPanel"_s) != nullptr,
          "a panel already shown stays while a turn runs");
    holds.reset();
}

/// Code mode (docs/CODE.md, docs/UI.md "Code mode"): a folder added as a project — a git repository
/// with a change on a branch of its own where git runs —, a thread of it (its partner runs nowhere: no
/// agent needed) shown in the mode's view with its header, the sidebar's row (wide), the Changes
/// panel's change (wide, git); the AI's texts (T3 Code's, a model of the device played): Commit with
/// the message left empty writes it and commits, the pull request's "Write with AI" fills its title
/// and description; the file picker (the palette's "Go to file…"), find in the thread (Ctrl+F); the
/// thread's "Regenerate title" (wide: its row's menu) renames it, the view following; the project
/// and the thread gone again, back in Notes mode.
#if QT_CONFIG(process)
/// A turn that changed one file shows that file's diff at once (GitChangesPanel.openOnlyChange; UX
/// benchmark round 3, "you need another click to see what changed"); back to the list, it stays there
/// for that turn. A panel of its own over `folder` (a repository with calc.py changed), the turn's
/// checkpoint the commit before the change.
void checkChangesPanelOneFile(QQuickWindow *window, const Check &check, const QString &folder)
{
    const QString ref = u"refs/brulion/checkpoints/selftest-one-file"_s;
    if (QProcess::execute(u"git"_s, {u"-C"_s, folder, u"update-ref"_s, ref, u"HEAD"_s}) != 0) {
        check(false, "a checkpoint for the one-file turn");
        return;
    }
    QQmlComponent component(qmlEngine(window->contentItem()));
    component.setData("import QtQuick\nimport Brulion\nGitChangesPanel { width: 420; height: 600; "
                      "checkpoint: \"selftest-one-file\"; pollInterval: 0; fetchInterval: 0 }",
                      QUrl(u"qrc:/selftest/GitChangesPanelCheck.qml"_s));
    std::unique_ptr<QObject> made(component.create());
    auto *panel = qobject_cast<QQuickItem *>(made.get());
    check(panel != nullptr, qPrintable(u"GitChangesPanel is made (%1)"_s.arg(component.errorString())));
    if (panel) {
        panel->setParentItem(window->contentItem());
        // (Not over the window's views — out of the window, shown: its layout runs, its geometry is
        // checked.)
        panel->setX(-20000);
        panel->setProperty("folder", folder);
        check(waitFor([&] { return panel->property("selectedPath").toString() == u"calc.py"_s; }, 10000),
              qPrintable(u"a turn that changed one file shows its diff at once (shown: “%1”)"_s.arg(
                      panel->property("selectedPath").toString())));
        // (Opened by the turn, not by the user: CodeView keeps the panel narrow for it — UX benchmark
        // round 4 —; a short diff: the actions follow it.)
        check(panel->property("diffAuto").toBool(), "the turn's own diff is marked as opened by the turn");
        check(waitFor([&] {
                  const qreal need = panel->property("bodyNeed").toReal();
                  QQuickItem *body = shownNamed(panel, u"gitBody"_s);
                  return need > 0 && need < 1e8 && body && body->height() > 0 && body->height() <= need + 1;
              }),
              "a short diff: the body as tall as it, the footer's actions right under it");
        // The line numbers at the code's size in ink muted (UX benchmark round 7: "small and dim").
        if (QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme")) {
            QQuickItem *number = nullptr;
            waitFor([&] { return (number = shownNamed(panel, u"gitDiffLineNo"_s)) != nullptr; });
            const QFont font = number ? number->property("font").value<QFont>() : QFont();
            check(number && font.pixelSize() >= theme->property("textSm").toInt() + (theme->property("touchUi").toBool() ? 0 : 1)
                          && number->property("color").value<QColor>() == theme->property("fgMuted").value<QColor>(),
                  "the diff's line numbers at the code's size, in ink muted");
        }
        {
            QQuickItem *primary = shownNamed(panel, u"gitPrimary"_s);
            check(primary && primary->property("chosen").toString() == u"commit"_s
                          && primary->property("variant").toString() == u"primary"_s
                          && !shownNamed(panel, u"gitUncommittedNote"_s),
                  "a turn with changes: Commit… is the coral action");
            // (While a turn runs Stop is the coral action: Commit… secondary — UX benchmark round 5.)
            panel->setProperty("turnRunning", true);
            check(primary && primary->property("variant").toString() == u"secondary"_s,
                  "while a turn runs Commit… is secondary");
            panel->setProperty("turnRunning", false);
            check(primary && primary->property("variant").toString() == u"primary"_s, "the turn ended: coral again");
        }
        uidriver::callQml(panel, "dismissDiff");
        check(panel->property("selectedPath").toString().isEmpty(), "back to the list");
        // (A refresh lists the file again: the diff stays closed for this turn.)
        if (auto *git = panel->property("git").value<QObject *>())
            QMetaObject::invokeMethod(git, "refresh");
        uidriver::settle(800);
        check(panel->property("selectedPath").toString().isEmpty(), "closed by the user, it stays closed for that turn");
        // A turn that changed nothing — its checkpoint the working tree as it is — while the folder
        // has an uncommitted file: Commit… secondary with "1 uncommitted file", no Revert this turn…
        // (UX benchmark round 4: "a primary orange Commit… under 'No changes in this turn'").
        const QString still = u"refs/brulion/checkpoints/selftest-no-change"_s;
        const bool stillMade = worktreeCheckpoint(folder, still);
        check(stillMade, "a checkpoint of the working tree as it is");
        if (stillMade) {
            panel->setProperty("checkpoint", u"selftest-no-change"_s);
            check(waitFor([&] { return panel->property("turnUnchanged").toBool(); }, 10000),
                  "that turn changed nothing");
            QQuickItem *primary = nullptr;
            check(waitFor([&] {
                      primary = shownNamed(panel, u"gitPrimary"_s);
                      return primary && primary->property("chosen").toString() == u"commit"_s
                             && primary->property("variant").toString() == u"secondary"_s;
                  }),
                  "a turn without changes: Commit… is secondary");
            QQuickItem *note = shownNamed(panel, u"gitUncommittedNote"_s);
            check(note && note->property("text").toString().contains(u'1'), "… with the number of uncommitted files beside it");
            check(!shownNamed(panel, u"gitRevertTurn"_s), "nothing to revert: no Revert this turn…");
            // The empty state names the uncommitted file too, a click from it (UX benchmark round 6:
            // "'Changes 1' next to 'No changes in this turn' is contradictory").
            QQuickItem *empty = shownNamed(panel, u"gitNoChanges"_s);
            check(empty && empty->property("description").toString().contains(u'1')
                          && !empty->property("secondaryActionText").toString().isEmpty(),
                  "no changes in the turn: the empty state names the uncommitted file and offers it");
            if (empty) {
                QMetaObject::invokeMethod(empty, "secondaryActionTriggered");
                check(waitFor([&] { return panel->property("source").toString() == u"uncommitted"_s; }),
                      "… Show uncommitted shows the working tree's changes");
                QMetaObject::invokeMethod(panel, "setSource", Q_ARG(QString, u"turn"_s));
            }
            QProcess::execute(u"git"_s, {u"-C"_s, folder, u"update-ref"_s, u"-d"_s, still});
        }
    }
    made.reset();
    QProcess::execute(u"git"_s, {u"-C"_s, folder, u"update-ref"_s, u"-d"_s, ref});
}
#endif

void checkCodeMode(QQuickWindow *window, AppController *app, const Check &check)
{
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    const bool wide = window->width() >= 900;
    CodeModeModel model;
    WorkspaceExtensions *ext = app->workspace()->extensions();
    const ai::Settings oldSettings = ext->aiSettings();
    ai::LocalBackend *oldBackend = ext->localAi();
    ai::Settings local;
    local.provider = u"local"_s;
    local.model = ai::localModels().first().id;
    ext->setAi(local);
    ext->setLocalAi(&model);
    // (Back as it was on every way out: `model` goes with this function.)
    const auto restoreAi = qScopeGuard([&] {
        ext->setAi(oldSettings);
        ext->setLocalAi(oldBackend);
    });
    QTemporaryDir dir;
    const QString folder = dir.path() + u"/kalkulator"_s;
    QDir().mkpath(folder);
    const auto writeText = [](const QString &file, const QByteArray &bytes) {
        QFile f(file);
        return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size();
    };
    writeText(folder + u"/calc.py"_s, "def add(a, b):\n    return a - b\n");
    bool git = false;
#if QT_CONFIG(process)
    if (!QStandardPaths::findExecutable(u"git"_s).isEmpty()) {
        git = true;
        for (const QStringList &args :
             {QStringList{u"init"_s, u"-q"_s, u"-b"_s, u"main"_s}, QStringList{u"config"_s, u"user.name"_s, u"Ala"_s},
              QStringList{u"config"_s, u"user.email"_s, u"ala@example.com"_s},
              QStringList{u"config"_s, u"commit.gpgsign"_s, u"false"_s}, QStringList{u"add"_s, u"-A"_s},
              QStringList{u"commit"_s, u"-qm"_s, u"start"_s}, QStringList{u"switch"_s, u"-qc"_s, u"popraw"_s}})
            git = git && QProcess::execute(u"git"_s, QStringList{u"-C"_s, folder} + args) == 0;
        writeText(folder + u"/calc.py"_s, "def add(a, b):\n    return a + b\n");
    }
#endif
    CodeProjects *projects = app->workspace()->projects();
    const QString id = projects->add(folder);
    check(!id.isEmpty(), "a folder becomes a project of Code mode");
    if (id.isEmpty())
        return;
    QString thread = u"AI/2026-11-26 Popraw dodawanie.md"_s;
    app->workspace()->writeFile(thread, u"---\ntasks: ignore\npartner: nikt/rozmowa\nproject: "_s + id
                                            + u"\n---\n- 🧑 Popraw dodawanie w calc.py\n- 🤖 Gotowe: add dodaje.\n"_s);
    const QString mode = app->settings()->appMode();
    app->settings()->setAppMode(u"code"_s);
    app->navigate({{u"view"_s, u"code"_s}, {u"path"_s, thread}});
    check(waitFor([&] {
              return named(u"codeHeader"_s) != nullptr && named(u"codeProjectChip"_s) != nullptr
                     && named(u"chatMessageAi"_s) != nullptr;
          }),
          "a thread opens in Code mode with its header and its messages");
    if (wide) {
        check(waitFor([&] { return named(u"codeProject_"_s + id) != nullptr && named(u"codeThread"_s) != nullptr; }),
              "the sidebar lists the project with its thread");
        if (git)
            check(waitFor([&] { return named(u"gitChange_0"_s) != nullptr; }, 10000),
                  "the Changes panel shows the project's uncommitted change");
        // The bar's count named for what it counts (UX benchmark round 6: "'Changes 1' next to 'No
        // changes in this turn'"): "1 uncommitted file" in its tooltip and accessible name.
        if (git) {
            const bool oldLook = !app->settings()->newLook();
            app->settings()->setNewLook(true);
            const QString name = QCoreApplication::translate("CodeView", "%n uncommitted file(s)", "", 1);
            QQuickItem *toggle = nullptr;
            const bool named1 = waitFor([&] {
                toggle = named(u"codeChangesToggle"_s);
                return toggle && toggle->property("countName").toString() == name
                       && toggle->property("tip").toString().startsWith(name);
            });
            if (!named1 && toggle)
                std::fprintf(stderr, "selftest: the Changes toggle: count name \"%s\", tip \"%s\"\n",
                             qPrintable(toggle->property("countName").toString()), qPrintable(toggle->property("tip").toString()));
            check(named1, "the Changes toggle's tooltip and name say “1 uncommitted file”");
            if (oldLook)
                app->settings()->setNewLook(false);
        }
        if (git)
            checkChangesHeldByTurn(window, check);
#if QT_CONFIG(process)
        if (git)
            checkChangesFoldQuietTurn(window, check, folder);
        if (git)
            checkChangesPanelOneFile(window, check, folder);
        if (git)
            checkCodeModeGitTexts(window, check, folder, model);
#endif
    }
    // The file picker: the palette's "Go to file…", Escape closes it.
    app->requestUiAction(u"code:findFile"_s);
    check(waitFor([&] { return named(u"codeFilePickerField"_s) != nullptr; }), "“Go to file…” opens the file picker");
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return named(u"codeFilePickerField"_s) == nullptr; }), "Escape closes the file picker");
    // Find in the thread (Ctrl+F there: ChatView.openFind — the key itself is tried in the running
    // app: the shortcuts the steps before left in kept views share it here), both messages match
    // "doda".
    if (QQuickItem *chat = named(u"codeChat"_s))
        QMetaObject::invokeMethod(chat, "openFind");
    QQuickItem *findField = nullptr;
    check(waitFor([&] { return (findField = named(u"chatFindField"_s)) != nullptr; }),
          "find in the thread opens its bar");
    if (findField) {
        findField->setProperty("text", u"doda"_s);
        QMetaObject::invokeMethod(findField, "search", Q_ARG(QString, u"doda"_s));
        check(waitFor([&] {
                  QQuickItem *count = named(u"chatFindCount"_s);
                  return count && count->property("text").toString().contains(u'2');
              }),
              "find in the thread counts both messages");
        sendKey(window, Qt::Key_Escape); // (the field: its text first)
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return named(u"chatFindField"_s) == nullptr; }), "Escape closes find in the thread");
    }
    // Review comments wait as chips above the field (× takes one back); taken into the message's text
    // when it goes.
    if (QQuickItem *chatView = named(u"codeChat"_s)) {
        const QString review = u"calc.py:2\n```python\n    return a - b\n```\nOdejmuje zamiast dodawać."_s;
        uidriver::callQml(chatView, "addReview", {review});
        uidriver::callQml(chatView, "addReview", {review}); // (once)
        check(waitFor([&] { return named(u"chatReview"_s) != nullptr; }), "a review comment shows as a chip");
        check(chatView->property("reviews").toStringList().size() == 1, "the same comment once");
        QQuickItem *chip = named(u"chatReview"_s);
        check(chip && chip->property("text").toString() == u"calc.py:2 · Odejmuje zamiast dodawać.",
              "the chip names the place and the comment");
        uidriver::callQml(chatView, "takeReviews");
        QQuickItem *field = named(u"chatInput"_s);
        check(field && field->property("text").toString().startsWith(u"calc.py:2\n```python"_s)
                      && chatView->property("reviews").toStringList().isEmpty(),
              "sent, the comment goes before the message's text");
        if (field)
            field->setProperty("text", QString());
    }
    // "Regenerate title" in the thread's row's menu: the AI names it anew, the view follows.
    if (wide)
        thread = checkCodeModeTitle(window, app, check, model, thread);
    // Gone again: Notes mode, the thread to the trash, the project off the list.
    app->settings()->setAppMode(mode);
    app->workspace()->chats()->remove(thread);
    projects->remove(id);
    mouseMove(window, QPointF(1, 1)); // (away: no tooltip opens)
    app->goHome();
    settle(300);
    closeToolTipsWaitingForDeletion(window);
    if (focused)
        focused->forceActiveFocus();
}

/// An approval card's options (ChatQuestionOptions; DESIGN.md "Approval card", UX benchmark round 3):
/// three equal buttons — the first filled, the others outlined, the refusal outlined too with a
/// crimson tint under the pointer —, each key cap inside its button (Alt+digit, the plain digit
/// while the card has the keyboard).
void checkQuestionOptions(QQuickWindow *window, const Check &check)
{
    QQmlComponent component(qmlEngine(window->contentItem()));
    component.setData("import QtQuick\nimport Brulion\nChatQuestionOptions { width: 600; "
                      "options: [\"Allow once\", \"Always allow\", \"Reject\"] }",
                      QUrl(u"qrc:/selftest/ChatQuestionOptionsCheck.qml"_s));
    std::unique_ptr<QObject> made(component.create());
    auto *flow = qobject_cast<QQuickItem *>(made.get());
    check(flow != nullptr, qPrintable(u"ChatQuestionOptions is made (%1)"_s.arg(component.errorString())));
    if (!flow)
        return;
    flow->setParentItem(window->contentItem());
    const auto buttons = [&] {
        QList<QQuickItem *> out;
        for (QQuickItem *item : uidriver::allItems(flow))
            if (item->objectName() == u"chatQuestionOption")
                out.append(item);
        std::ranges::sort(out, {}, [](QQuickItem *b) { return b->x(); });
        return out;
    };
    QList<QQuickItem *> options;
    check(waitFor([&] { return (options = buttons()).size() == 3; }), "three options, three buttons");
    if (options.size() != 3)
        return;
    check(options.at(0)->property("variant").toString() == u"primary"
                  && options.at(1)->property("variant").toString() == u"secondary"
                  && options.at(2)->property("variant").toString() == u"secondary",
          "the first filled, the others outlined — Reject too");
    check(!options.at(0)->property("destructive").toBool() && !options.at(1)->property("destructive").toBool()
                  && options.at(2)->property("destructive").toBool(),
          "Reject is the destructive one");
    bool inside = true;
    for (int i = 0; i < 3; ++i) {
        QQuickItem *button = options.at(i);
        inside = inside && button->property("keyHint").toString() == u"Alt+%1"_s.arg(i + 1);
        QQuickItem *cap = nullptr;
        for (QQuickItem *item : uidriver::allItems(button))
            if (item->objectName() == u"buttonKeyCap")
                cap = item;
        const QRectF capRect = cap ? cap->mapRectToItem(button, QRectF(0, 0, cap->width(), cap->height())) : QRectF();
        inside = inside && cap && cap->isVisible() && capRect.left() >= 0 && capRect.right() <= button->width();
    }
    check(inside, "each key cap is inside its button (Alt+1 … from the field)");
    flow->setProperty("cardFocused", true);
    check(options.at(1)->property("keyHint").toString() == u"2"_s, "with the card's keyboard: the plain digit");
    QVariant refuses;
    QVariant allows;
    check(uidriver::callQml(flow, "refuses", {u"Odrzuć"_s}, &refuses) && refuses.toBool()
                  && uidriver::callQml(flow, "refuses", {u"Zezwól raz"_s}, &allows) && !allows.toBool(),
          "a refusal is known in Polish too, an approval is not one");
}

/// A running turn's plan (ChatActivity; UX benchmark round 4): its steps at reading size in ink, and
/// the step behind an approval marked waiting — a neutral hourglass and "waiting for you", not the
/// coral ring that read as failed.
void checkPlanWaiting(QQuickWindow *window, const Check &check)
{
    QQmlComponent component(qmlEngine(window->contentItem()));
    component.setData("import QtQuick\nimport Brulion\nChatActivity { width: 600; working: true; waiting: true; "
                      "plan: [{ content: \"Przeczytaj przelicznik\", status: \"completed\" }, "
                      "{ content: \"Uruchom testy\", status: \"in_progress\" }] }",
                      QUrl(u"qrc:/selftest/ChatActivityCheck.qml"_s));
    std::unique_ptr<QObject> made(component.create());
    auto *card = qobject_cast<QQuickItem *>(made.get());
    check(card != nullptr, qPrintable(u"ChatActivity is made (%1)"_s.arg(component.errorString())));
    if (!card)
        return;
    card->setParentItem(window->contentItem());
    card->setX(-20000);
    QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
    const auto all = [&](const QString &name) {
        QList<QQuickItem *> out;
        for (QQuickItem *item : uidriver::allItems(card))
            if (item->objectName() == name && item->isVisible())
                out.append(item);
        return out;
    };
    QList<QQuickItem *> texts;
    check(waitFor([&] { return (texts = all(u"chatPlanText"_s)).size() == 2; }), "two steps, two lines");
    const int base = theme ? theme->property("textBase").toInt() : 0;
    const QColor fg = theme ? theme->property("fg").value<QColor>() : QColor();
    bool reading = texts.size() == 2;
    for (QQuickItem *text : texts)
        reading = reading && text->property("font").value<QFont>().pixelSize() == base
                  && text->property("color").value<QColor>() == fg;
    check(reading, "the plan's steps at reading size, in ink");
    const QList<QQuickItem *> marks = all(u"chatPlanMark"_s);
    check(marks.size() == 2 && marks.at(1)->property("name").toString() == u"hourglass"_s
                  && marks.at(0)->property("name").toString() == u"circle-check"_s,
          "the step behind the approval: an hourglass, the done one its tick");
    check(all(u"chatPlanWaiting"_s).size() == 1, "… and “Waiting for you” beside it");
    // (A status chip at the row's end, the agents' violet — UX benchmark round 5.)
    if (QQuickItem *chip = all(u"chatPlanWaiting"_s).value(0); chip && theme) {
        QQuickItem *entry = chip->parentItem();
        const QRectF r = chip->mapRectToItem(entry, QRectF(0, 0, chip->width(), chip->height()));
        check(entry && qAbs(r.right() - entry->width()) < 1.5
                      && chip->property("color").value<QColor>() == theme->property("agentBg").value<QColor>(),
              "“Waiting for you” a violet chip at the step's end");
    }
    card->setProperty("waiting", false);
    check(waitFor([&] { return all(u"chatPlanWaiting"_s).isEmpty(); }) && all(u"chatPlanMark"_s).value(1)
                  && all(u"chatPlanMark"_s).value(1)->property("name").toString() == u"circle"_s,
          "answered, the step is in progress again (its ring)");
    // The answer being written, the turn saying nothing else: the header says so (UX benchmark round
    // 5: "three green checks under 'Working'" told nothing of now).
    card->setProperty("status", QString());
    card->setProperty("writing", true);
    check(waitFor([&] {
              const QList<QQuickItem *> status = all(u"chatWorkingStatus"_s);
              return status.size() == 1
                     && status.at(0)->property("text").toString()
                                == QCoreApplication::translate("ChatActivity", "Writing the answer…");
          }),
          "the answer being written: “Writing the answer…” in the header");
}

/// A thread's row while its turn asks for an approval (CodeThreadRow; UX benchmark round 4: the coral
/// "Approve" read as a button beside the card's own): a status chip "Needs approval" under its title,
/// the row two lines high.
void checkThreadStatusChip(QQuickWindow *window, const Check &check)
{
    QQmlComponent component(qmlEngine(window->contentItem()));
    component.setData("import QtQuick\nimport Brulion\nCodeThreadRow { width: 260; path: \"AI/selftest-row.md\"; "
                      "title: \"Dodaj łyżki stołowe\"; ageLabel: \"teraz\"; running: true; queued: false; asking: true; "
                      "failure: \"\"; unread: false; archived: false; pinned: false; branch: \"\"; worktree: \"\"; "
                      "settled: \"\"; snoozedUntil: \"\" }",
                      QUrl(u"qrc:/selftest/CodeThreadRowCheck.qml"_s));
    std::unique_ptr<QObject> made(component.create());
    auto *row = qobject_cast<QQuickItem *>(made.get());
    check(row != nullptr, qPrintable(u"CodeThreadRow is made (%1)"_s.arg(component.errorString())));
    if (!row)
        return;
    row->setParentItem(window->contentItem());
    row->setX(-20000);
    QQuickItem *chip = nullptr;
    check(waitFor([&] { return (chip = shownNamed(row, u"codeThreadStatusChip"_s)) != nullptr; }),
          "a question waiting: the row's status chip");
    QQuickItem *text = shownNamed(row, u"codeThreadStatusText"_s);
    check(text && text->property("text").toString() == QCoreApplication::translate("CodeThreadRow", "Needs approval"),
          "the chip says Needs approval");
    QQuickItem *title = shownNamed(row, u"codeThreadTitle"_s);
    const QRectF chipRect = chip ? chip->mapRectToItem(row, QRectF(0, 0, chip->width(), chip->height())) : QRectF();
    const QRectF titleRect = title ? title->mapRectToItem(row, QRectF(0, 0, title->width(), title->height())) : QRectF();
    check(chip && title && chipRect.top() >= titleRect.bottom() - 0.5, "under the title, not beside it");
    row->setProperty("asking", false);
    check(waitFor([&] { return shownNamed(row, u"codeThreadStatusChip"_s) == nullptr; }), "answered, the chip goes");
}

/// Code mode's frame in the new look (the UX benchmark's round 1, docs/UX-BENCHMARK.md): the thread
/// and the Changes panel side by side — the composer, the strip under it and the messages end where
/// the panel begins, also after a conversation about the notes (no panel) was shown first, as the
/// panel then comes beside a view laid out wider —; a thread's row says how long ago in a few
/// letters; the main action names the project a new thread goes to; Agenci opens the thread shown last.
/// checkThreadFollows' model: a tool call answered at once (the approval card's question), then an
/// answer held — written by the test through `partial`, given by `held()`.
struct ThreadFlowModel : ai::LocalBackend {
    QList<ai::Reply> replies;
    ai::PartialCallback partial;
    std::function<void()> held;
    int calls = 0;
    void send(const ai::Settings &, const ai::Request &, std::function<void(const ai::Reply &)> done,
              ai::PartialCallback watch, std::shared_ptr<std::atomic<bool>>) override
    {
        ++calls;
        ai::Reply reply;
        reply.ok = true;
        reply.raw = "[]";
        reply.text = u"Dobrze."_s;
        if (!replies.isEmpty())
            reply = replies.takeFirst();
        if (reply.toolCalls.isEmpty()) {
            partial = watch;
            held = [done, reply] { done(reply); };
            return;
        }
        QTimer::singleShot(0, [done, reply] { done(reply); });
    }
};

/// A short thread's turn in Agenci (ChatView; UX benchmark round 6, gap 1 — "the conversation sits low
/// with a large empty top, and the streaming table is cut by the composer"): its messages start at
/// the top, the approval card follows the last of them (no gap above the first message, none
/// between the last and the card, the card above the composer); the answer then written line by
/// line stays above the composer while it grows past the list's height.
void checkThreadFollows(QQuickWindow *window, AppController *app, const Check &check)
{
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const auto sceneRect = [](QQuickItem *item) {
        return item ? item->mapRectToScene(QRectF(0, 0, item->width(), item->height())) : QRectF();
    };
    WorkspaceExtensions *ext = app->workspace()->extensions();
    const ai::Settings oldSettings = ext->aiSettings();
    ai::LocalBackend *oldBackend = ext->localAi();
    ThreadFlowModel model;
    ai::Settings local;
    local.provider = u"local"_s;
    local.model = ai::localModels().first().id;
    ext->setAi(local);
    ext->setLocalAi(&model);
    AppSettings *settings = app->settings();
    const bool assistantWas = settings->assistantEnabled();
    settings->setAssistantEnabled(true);
    QString path;
    // (append_to_page adds to a page that exists.)
    const QString shopping = u"Zakupy łyżek.md"_s;
    app->workspace()->writeFile(shopping, u"- mleko\n"_s);
    const auto restore = qScopeGuard([&] {
        if (model.held)
            std::exchange(model.held, nullptr)();
        if (!path.isEmpty())
            app->workspace()->chats()->remove(path);
        app->workspace()->deletePage(shopping);
        ext->setAi(oldSettings);
        ext->setLocalAi(oldBackend);
        settings->setAssistantEnabled(assistantWas);
    });
    check(waitFor([&] { return ext->enabled().contains(u"asystent"_s); }), "the assistant is on");
    ai::Reply ask;
    ask.ok = true;
    ask.raw = "[]";
    ask.toolCalls.append(ai::ToolCall{u"c1"_s, u"append_to_page"_s,
                                      {{u"name"_s, u"Zakupy łyżek"_s}, {u"markdown"_s, u"- łyżka stołowa"_s}}});
    QStringList lines;
    for (int i = 1; i <= 40; ++i)
        lines << u"Wiersz %1: łyżka stołowa to 14,79 ml, żółta miarka w szufladzie."_s.arg(i);
    ai::Reply answer;
    answer.ok = true;
    answer.raw = "[]";
    answer.text = lines.join(u"\n\n"_s);
    model.replies = {ask, answer};
    app->navigate({{u"view"_s, u"code"_s}, {u"new"_s, true}, {u"project"_s, app->workspace()->projects()->notesId()}});
    QQuickItem *field = nullptr;
    QQuickItem *chatView = nullptr;
    check(waitFor([&] { return (field = named(u"chatInput"_s)) && (chatView = named(u"codeChat"_s)); }),
          "a new conversation about the notes in Agenci");
    if (!field || !chatView)
        return;
    field->setProperty("text", u"Dopisz łyżkę stołową do zakupów"_s);
    uidriver::callQml(chatView, "send");
    QQuickItem *card = nullptr;
    check(waitFor([&] { return (card = named(u"chatQuestion"_s)) != nullptr && card->height() > 0; }, 10000),
          "the assistant asks: the approval card");
    path = chatView->property("path").toString();
    if (!card)
        std::fprintf(stderr, "selftest: the conversation %s, the question's kind %s, %d call(s) of the model, the page:\n%s\n",
                     qPrintable(path), qPrintable(ext->questionKind()), model.calls, qPrintable(app->workspace()->read(path)));
    QQuickItem *list = named(u"chatMessages"_s);
    QQuickItem *composer = named(u"chatComposer"_s);
    if (!card || !list || !composer)
        return;
    // (The card's place follows the rows laid out: their heights known once wrapped.)
    const auto cardFollows = [&] {
        QQuickItem *first = nullptr;
        QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, first), Q_ARG(int, 0));
        const QRectF l = sceneRect(list);
        const qreal end = l.top() + list->property("originY").toReal() + list->property("contentHeight").toReal()
                          - list->property("contentY").toReal();
        const QRectF c = sceneRect(card);
        return first && sceneRect(first).top() - l.top() <= 32 && c.top() >= end - 1 && c.top() - end <= 24
               && c.bottom() <= sceneRect(composer).top() + 0.5;
    };
    const bool follows = waitFor(cardFollows) && (settle(200), cardFollows());
    if (!follows) {
        const QRectF l = sceneRect(list);
        std::fprintf(stderr, "selftest: list %.0f–%.0f, content %.0f (y %.0f, origin %.0f), card %.0f–%.0f, composer from %.0f\n",
                     l.top(), l.bottom(), list->property("contentHeight").toReal(), list->property("contentY").toReal(),
                     list->property("originY").toReal(), sceneRect(card).top(), sceneRect(card).bottom(),
                     sceneRect(composer).top());
    }
    check(follows, "a short thread at the top, the approval card right under its last message, above the composer");
    // Refused: the assistant writes its answer, line by line, longer than the list is high.
    const QStringList options = chatView->property("questionOptions").toStringList();
    uidriver::callQml(chatView, "answerQuestion", {int(options.size()) - 1});
    check(waitFor([&] { return model.partial != nullptr && named(u"chatQuestion"_s) == nullptr; }, 10000),
          "answered, the assistant writes");
    if (!model.partial)
        return;
    bool above = true;
    bool overflowed = false;
    for (int i = 1; i <= lines.size() && above; i += 3) {
        ai::Partial partial;
        partial.text = lines.mid(0, i).join(u"\n\n"_s);
        model.partial(partial);
        // (The end shown once the list followed it: the answer's last line above the composer.)
        const auto inView = [&] {
            QQuickItem *live = named(u"chatLive"_s);
            const QRectF r = sceneRect(live);
            const qreal floor = qMin(sceneRect(list).bottom(), sceneRect(composer).top());
            return live && r.height() > 0 && r.bottom() <= floor + 1 && !list->property("moving").toBool();
        };
        above = waitFor(inView) && (settle(50), inView());
        overflowed = overflowed || list->property("contentHeight").toReal() > list->height();
        if (!above) {
            const QRectF r = sceneRect(named(u"chatLive"_s));
            std::fprintf(stderr, "selftest: %d lines written, the answer ends at %.0f, the list at %.0f, the composer from %.0f\n",
                         i, r.bottom(), sceneRect(list).bottom(), sceneRect(composer).top());
            QQuickItem *bg = named(u"chatBackground"_s);
            std::fprintf(
                    stderr,
                    "selftest: diag following=%d moving=%d atYEnd=%d contentY=%.0f contentHeight=%.0f originY=%.0f "
                    "listHeight=%.0f bg=%p bgVisible=%d bgHeight=%.0f bgText=%s turnRunning=%s\n",
                    chatView->property("following").toBool(), list->property("moving").toBool(),
                    list->property("atYEnd").toBool(), list->property("contentY").toReal(),
                    list->property("contentHeight").toReal(), list->property("originY").toReal(), list->height(),
                    static_cast<void *>(bg), bg ? bg->isVisible() : false, bg ? bg->height() : -1.0,
                    qPrintable(chatView->property("backgroundHere").toString()),
                    qPrintable(chatView->property("turn").value<QObject *>()
                                       ? chatView->property("turn").value<QObject *>()->property("running").toString()
                                       : QStringLiteral("<none>")));
        }
    }
    check(above && overflowed, "the answer being written stays above the composer as it grows past the list");
    std::exchange(model.held, nullptr)();
    check(waitFor([&] { return named(u"chatLive"_s) == nullptr && list->property("atYEnd").toBool(); }, 10000),
          "the answer written: the list at its end");
}

void checkCodeModeFrame(QQuickWindow *window, AppController *app, const Check &check)
{
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    AppSettings *settings = app->settings();
    const bool oldLook = !settings->newLook();
    const QString mode = settings->appMode();
    const QVariant lastThread = settings->value(u"code/lastThread"_s);
    settings->setNewLook(true);
    QTemporaryDir dir;
    const QString folder = dir.path() + u"/spiżarnia"_s;
    QDir().mkpath(folder);
    CodeProjects *projects = app->workspace()->projects();
    const QString id = projects->add(folder);
    check(!id.isEmpty(), "the frame's project is added");
    const QString thread = u"AI/2026-11-26 Dodaj łyżki.md"_s;
    app->workspace()->writeFile(thread, u"---\ntasks: ignore\npartner: nikt/rozmowa\nproject: "_s + id
                                            + u"\n---\n- 🧑 Dodaj łyżki stołowe do przelicznika\n- 🤖 Gotowe.\n"_s);
    settings->setAppMode(u"code"_s);
    app->navigate({{u"view"_s, u"code"_s}, {u"new"_s, true}, {u"project"_s, projects->notesId()}});
    check(waitFor([&] { return named(u"chatComposer"_s) != nullptr && named(u"codeRightPanel"_s) == nullptr; }),
          "a conversation about the notes: the composer, no Changes panel");
    settle(400); // (laid out and drawn as wide as it is there: the panel then comes beside it)
    const auto sceneRect = [](QQuickItem *item) {
        return item ? item->mapRectToScene(QRectF(0, 0, item->width(), item->height())) : QRectF();
    };
    // A new thread of the project (UX benchmark round 2, docs/UX-BENCHMARK.md gaps 1 and 2): the
    // breadcrumb and the thread's tools in the top bar — one row, no title under it —, no Changes
    // panel while there is no change (the folder is no repository), the question and the composer
    // in the middle of the pane; Ctrl+D's action shows the panel anyway.
    app->navigate({{u"view"_s, u"code"_s}, {u"new"_s, true}, {u"project"_s, id}});
    QQuickItem *header = nullptr;
    check(waitFor([&] { return (header = named(u"codeHeader"_s)) != nullptr && named(u"chatComposer"_s) != nullptr; }),
          "a new thread of the project: its header and the composer");
    if (header) {
        const QRectF bar = sceneRect(named(u"shellTopBar"_s));
        check(!bar.isEmpty() && sceneRect(header).bottom() <= bar.bottom() + 0.5 && named(u"topBarViewBar"_s) != nullptr,
              "the thread's breadcrumb and tools are in the top bar's row");
        // (The bar's search an icon beside it, the same key — UX benchmark round 5: "the thread
        // title is cut".)
        QQuickItem *search = named(u"topBarSearchButton"_s);
        check(named(u"topBarSearchField"_s) == nullptr && search
                      && !search->property("shortcut").toString().isEmpty(),
              "beside the thread's bar the search is an icon with its key");
    }
    // The bar's toggles with their names, the editor's "Open in" in "⋯" (UX benchmark round 4: "about
    // eight small icon-only controls … compete with the breadcrumb").
    {
        QQuickItem *changesToggle = named(u"codeChangesToggle"_s);
        QQuickItem *terminalToggle = named(u"codeTerminalToggle"_s);
        check(changesToggle && changesToggle->property("text").toString() == QCoreApplication::translate("CodeView", "Changes"),
              "the bar's Changes toggle says Changes");
        check(terminalToggle && terminalToggle->property("text").toString() == QCoreApplication::translate("CodeView", "Terminal"),
              "the bar's Terminal toggle says Terminal");
        check(named(u"codeOpenEditor"_s) == nullptr && named(u"codeThreadMenuButton"_s) != nullptr,
              "Open in… is in the thread's “⋯”, not an icon of the bar");
        // (Its own icon, not a second "⋯" beside the top bar's More — UX benchmark round 6.)
        QQuickItem *threadMenu = named(u"codeThreadMenuButton"_s);
        QQuickItem *more = named(u"topBarMore"_s);
        check(threadMenu && more && threadMenu->property("iconName").toString() != more->property("iconName").toString(),
              "the thread's menu and the top bar's More have different icons");
    }
    settle(400);
    check(named(u"codeRightPanel"_s) == nullptr, "a new thread: the Changes panel waits for a change");
    // The new thread in the list: a selected row first in its project (UX benchmark round 3).
    {
        QQuickItem *row = nullptr;
        check(waitFor([&] { return (row = named(u"codeNewThreadRow_"_s + id)) != nullptr; }),
              "a new thread on screen is a selected row of its project in the list");
        QQuickItem *title = named(u"codeNewThreadTitle"_s);
        check(title && title->property("text").toString() == QCoreApplication::translate("CodeProjectSection", "New thread"),
              "the row says New thread");
        // (Not also the main action "New thread in …" right above it — UX benchmark round 4.)
        check(named(u"codeNewConversation"_s) == nullptr, "while the draft is on screen the main action steps aside");
    }
    // The composer's foot in ink at Label size; Send quiet while there is nothing to send (round 4:
    // "the coral send button blends with the selected sidebar row").
    if (QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme")) {
        const QColor fg = theme->property("fg").value<QColor>();
        // (Round 5: at Label size still "small and grey" — a button's size.)
        const int control = theme->property("textControl").toInt();
        // (Shown with an agent or partners to choose: not every run has one.)
        if (QQuickItem *model = named(u"chatModelButtonText"_s))
            check(model->property("color").value<QColor>() == fg && model->property("font").value<QFont>().pixelSize() == control,
                  "the model's button in ink at the controls' size");
        if (QQuickItem *approvals = named(u"chatComposerApprovalsText"_s))
            check(approvals->property("font").value<QFont>().pixelSize() == control, "the approvals' chip at the controls' size");
        QQuickItem *send = named(u"chatSend"_s);
        QQuickItem *field = named(u"chatInput"_s);
        check(send && field && field->property("text").toString().isEmpty() && send->property("variant").toString() == u"secondary"_s,
              "an empty field: Send is a quiet outlined circle");
        if (field) {
            field->setProperty("text", u"Dodaj łyżki"_s);
            check(waitFor([&] { return send && send->property("variant").toString() == u"primary"_s; }),
                  "something to send: Send is coral");
            field->setProperty("text", QString());
        }
    }
    {
        const QRectF composer = sceneRect(named(u"chatComposer"_s));
        const QRectF pane = sceneRect(named(u"chatConversation"_s));
        const bool middle = !composer.isEmpty() && !pane.isEmpty() && composer.bottom() < pane.bottom() - pane.height() / 6;
        if (!middle)
            std::fprintf(stderr, "selftest: the composer ends at %.1f in a pane %.1f–%.1f\n", composer.bottom(), pane.top(),
                         pane.bottom());
        check(middle, "a new thread's composer sits in the middle of the pane, not at its foot");
        // Its question at Thread start size (UX benchmark round 7: "the heading and its explanation
        // are small next to the large empty canvas").
        QQuickItem *start = named(u"codeThreadStartTitle"_s);
        QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
        check(start && theme
                      && start->property("font").value<QFont>().pixelSize() >= theme->property("textXl").toInt() + 4,
              "a new thread's question at Thread start size");
    }
    app->requestUiAction(u"code:toggleChanges"_s);
    // … then its thread (the panel kept as it was shown).
    for (const QVariantMap &route : {QVariantMap{{u"view"_s, u"code"_s}, {u"new"_s, true}, {u"project"_s, id}},
                                     QVariantMap{{u"view"_s, u"code"_s}, {u"path"_s, thread}}}) {
        app->navigate(route);
        const bool isNew = route.contains(u"new"_s);
        QQuickItem *panel = nullptr;
        check(waitFor([&] { return (panel = named(u"codeRightPanel"_s)) != nullptr && panel->width() > 0; }),
              isNew ? "asked for, the Changes panel comes beside a new thread"
                    : "the project's thread keeps the Changes panel beside it");
        // (Once laid out and drawn: a layout that stays wide is wide after the frames, not before.)
        settle(400);
        for (const QString &name : {u"chatComposer"_s, u"chatContextStrip"_s, u"chatConversation"_s}) {
            const QRectF r = sceneRect(named(name));
            const QRectF edge = sceneRect(named(u"codeRightPanel"_s));
            const bool beside = !r.isEmpty() && !edge.isEmpty() && r.right() <= edge.left() + 0.5;
            if (!beside)
                std::fprintf(stderr, "selftest: %s ends at %.1f, the Changes panel begins at %.1f\n", qPrintable(name),
                             r.right(), edge.left());
            check(beside, qPrintable(u"%1 ends where the Changes panel begins (%2)"_s.arg(name, isNew ? u"a new thread"_s
                                                                                                    : u"a thread"_s)));
        }
    }
    // The Changes toggle on (the panel shown): the accent's tint and the icon in coral — the ≥ 3:1
    // mark (UX benchmark round 5: the open Terminal toggle marked by a 1.18:1 pill) —, no coral edge
    // (round 7: the outlined pill read "like an error state").
    if (QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme")) {
        QQuickItem *toggle = named(u"codeChangesToggle"_s);
        QQuickItem *fill = toggle ? shownNamed(toggle, u"codeBarToggleFill"_s) : nullptr;
        QQuickItem *icon = toggle ? shownNamed(toggle, u"codeBarToggleIcon"_s) : nullptr;
        QObject *border = fill ? fill->property("border").value<QObject *>() : nullptr;
        if (toggle && fill && border && icon)
            std::fprintf(stderr, "selftest: the Changes toggle: checked %d, fill %s, edge %.1f, icon %s (accent %s)\n",
                         int(toggle->property("checked").toBool()), qPrintable(fill->property("color").value<QColor>().name(QColor::HexArgb)),
                         border->property("width").toReal(), qPrintable(icon->property("color").value<QColor>().name(QColor::HexArgb)),
                         qPrintable(theme->property("accent").value<QColor>().name(QColor::HexArgb)));
        check(toggle && toggle->property("checked").toBool() && fill
                      && fill->property("color").value<QColor>() == theme->property("accentBg").value<QColor>() && border
                      && border->property("color").value<QColor>() != theme->property("accent").value<QColor>() && icon
                      && icon->property("color").value<QColor>() == theme->property("accent").value<QColor>(),
              "the Changes toggle on: the accent's tint and a coral icon, no edge");
    }
    // A short thread starts at the top of its list, as T3 Code's (UX benchmark round 6: at the foot
    // the judges read the top third as empty).
    {
        QQuickItem *list = named(u"chatMessages"_s);
        const auto atTop = [&] {
            QQuickItem *first = nullptr;
            if (list && list->property("count").toInt() >= 2)
                QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, first), Q_ARG(int, 0));
            return first && sceneRect(first).top() - sceneRect(list).top() <= 32
                   && list->property("contentHeight").toReal() < list->height() - 100;
        };
        const bool top = waitFor(atTop);
        if (!top && list)
            std::fprintf(stderr, "selftest: the messages' list %.0f high, its content %.0f, contentY %.0f, margins %.0f / %.0f\n",
                         list->height(), list->property("contentHeight").toReal(), list->property("contentY").toReal(),
                         list->property("topMargin").toReal(), list->property("bottomMargin").toReal());
        check(top, "a short thread's messages start at the top of the list");
        // (In the composer's column: a margin widened after the list was made moves its content too.)
        QQuickItem *row = nullptr;
        if (list)
            QMetaObject::invokeMethod(list, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, row), Q_ARG(int, 0));
        const QRectF composer = sceneRect(named(u"chatComposer"_s));
        const QRectF rowRect = sceneRect(row);
        const bool centred = row && !composer.isEmpty() && qAbs(rowRect.center().x() - composer.center().x()) <= 2;
        if (!centred && !rowRect.isEmpty())
            std::fprintf(stderr, "selftest: the messages' column %.0f–%.0f, the composer %.0f–%.0f\n", rowRect.left(),
                         rowRect.right(), composer.left(), composer.right());
        check(centred, "the messages' column is centred over the composer");
    }
    // The thread on screen marked in the list by the coral bar; the footer's quick action coral only
    // for work waiting — setting the repository up (Initialize git, Publish…) is secondary. (The
    // folder is no repository of its own, but a temporary folder can sit inside one: the rule, not
    // the action, is checked.)
    check(waitFor([&] { return named(u"codeThreadCurrentBar"_s) != nullptr; }),
          "the thread on screen has the bar of the current row in the list");
    QObject *theme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
    if (QQuickItem *fill = named(u"codeThreadFill"_s); fill && theme) {
        // (The current row's fill is the one shown with the bar.)
        QQuickItem *bar = named(u"codeThreadCurrentBar"_s);
        const QColor accentBg = theme->property("accentBg").value<QColor>();
        check(bar && bar->parentItem() && bar->parentItem()->property("color").value<QColor>() == accentBg,
              "the current thread's row is filled with the accent's tint, the bar on it");
    }
    // A long title takes a second line before it is cut (UX benchmark round 3: "Add tablespoons to
    // th…" though the panel had room).
    {
        const QString longThread = u"AI/2026-11-26 Dodaj łyżki stołowe do przelicznika i uruchom wszystkie testy.md"_s;
        app->workspace()->writeFile(longThread, u"---\ntasks: ignore\npartner: nikt/rozmowa\nproject: "_s + id
                                                    + u"\n---\n- 🧑 Dodaj łyżki\n- 🤖 Gotowe.\n"_s);
        QQuickItem *title = nullptr;
        check(waitFor([&] {
                  for (QQuickItem *item : uidriver::allItems(window->contentItem())) {
                      if (item->objectName() == u"codeThreadTitle" && shown(item)
                          && item->property("text").toString().contains(u"uruchom"_s))
                          title = item;
                  }
                  return title && title->property("lineCount").toInt() == 2;
              }),
              "a long thread title takes two lines in the list");
        const int twoLine = theme ? theme->property("listItemHeightTwoLine").toInt() : 0;
        QQuickItem *row = title;
        while (row && row->objectName() != u"codeThread")
            row = row->parentItem();
        check(row && twoLine > 0 && qAbs(row->height() - twoLine) < 1, "its row grows to two lines' height");
        app->workspace()->chats()->remove(longThread);
    }
    // The terminal spans the thread and the Changes panel (UX benchmark round 3: under the thread
    // alone it squeezed the chat to a strip).
    {
        const bool terminalWas = settings->value(u"code/terminalOpen"_s).toBool();
        if (!terminalWas)
            app->requestUiAction(u"terminal:toggle"_s);
        QQuickItem *terminal = nullptr;
        check(waitFor([&] { return (terminal = named(u"codeTerminal"_s)) != nullptr && terminal->height() > 0; }),
              "the terminal opens under the thread");
        // A short window (less than CodeView.foldBelow over the terminal): the Changes panel folds to
        // its toggle, the thread keeps the room (UX benchmark round 6: "three panes plus the
        // terminal"); the toggle shows it beside the terminal anyway.
        QQuickItem *codeView = named(u"codeChat"_s);
        while (codeView && !codeView->property("terminalFolds").isValid())
            codeView = codeView->parentItem();
        if (codeView && codeView->property("terminalFolds").toBool()) {
            QQuickItem *toggle = named(u"codeChangesToggle"_s);
            check(waitFor([&] { return named(u"codeRightPanel"_s) == nullptr; }) && toggle
                          && !toggle->property("checked").toBool(),
                  "the terminal on a short window: the Changes panel folds to its toggle");
            const QRectF chatWide = sceneRect(named(u"codeChat"_s));
            check(!chatWide.isEmpty() && chatWide.right() >= sceneRect(terminal).right() - 1,
                  "… the thread takes the panel's room");
            app->requestUiAction(u"code:toggleChanges"_s);
            check(waitFor([&] { return named(u"codeRightPanel"_s) != nullptr && toggle->property("checked").toBool(); }),
                  "the toggle shows the panel beside the terminal");
        } else {
            check(codeView != nullptr, "the Code view says whether the terminal folds the panel");
        }
        settle(300);
        const QRectF term = sceneRect(terminal);
        const QRectF chatRect = sceneRect(named(u"codeChat"_s));
        const QRectF panelRect = sceneRect(named(u"codeRightPanel"_s));
        const bool spans = !term.isEmpty() && !chatRect.isEmpty() && !panelRect.isEmpty() && term.left() <= chatRect.left() + 1
                           && term.right() >= panelRect.right() - 1 && term.top() >= chatRect.bottom() - 1
                           && term.top() >= panelRect.bottom() - 1;
        if (!spans)
            std::fprintf(stderr, "selftest: the terminal %.0f–%.0f (top %.0f), the chat %.0f–%.0f, the panel %.0f–%.0f (bottom %.0f)\n",
                         term.left(), term.right(), term.top(), chatRect.left(), chatRect.right(), panelRect.left(),
                         panelRect.right(), panelRect.bottom());
        check(spans, "the terminal spans under the thread and the Changes panel");
        // Its height as dragged is kept (UX benchmark round 4).
        {
            const int kept = settings->value(u"code/terminalHeight"_s, 260).toInt();
            const QPointF from(term.center().x(), term.top() - 1);
            mouseDrag(window, from, from - QPointF(0, 60), 50);
            const bool dragged = waitFor([&] { return settings->value(u"code/terminalHeight"_s, 260).toInt() >= kept + 40; });
            if (!dragged)
                std::fprintf(stderr, "selftest: the terminal %.0f px high after the drag from y %.0f (was %.0f)\n",
                             terminal->height(), from.y(), term.height());
            check(dragged,
                  qPrintable(u"the terminal's dragged height is kept (%1 → %2)"_s.arg(kept).arg(
                          settings->value(u"code/terminalHeight"_s, 260).toInt())));
            settings->setValue(u"code/terminalHeight"_s, kept);
        }
        // The strip's tools named beside their icons on a wide panel, at least 24 px to hit, their
        // names their accessible names (UX benchmark round 7: "split/layout icons small and
        // unlabelled").
        if (QQuickItem *split = named(u"terminalSplitRight"_s)) {
            const QString name = QCoreApplication::translate("TerminalPanel", "Split right");
            QQuickItem *text = shownNamed(split, u"terminalToolText"_s);
            const bool wideStrip = terminal && terminal->width() >= 720;
            const bool accessible = std::ranges::any_of(split->children(), [&name](const QObject *c) {
                return c->inherits("QQuickAccessibleAttached") && c->property("name").toString() == name;
            });
            check(split->height() >= 24 && split->width() >= 24 && accessible
                          && (wideStrip ? text && text->property("text").toString() == name : text == nullptr),
                  "the terminal's tools: named beside their icons when wide, 24 px or more");
        } else {
            check(false, "the terminal's strip has Split right");
        }
        // Maximized it takes the thread's and the panel's room; restored, they are back.
        if (QQuickItem *maximize = named(u"terminalMaximize"_s)) {
            QMetaObject::invokeMethod(maximize, "clicked");
            check(waitFor([&] { return named(u"codeChat"_s) == nullptr && terminal->height() > term.height() * 1.5; }),
                  "maximized, the terminal takes the thread's room");
            QMetaObject::invokeMethod(maximize, "clicked");
            check(waitFor([&] { return named(u"codeChat"_s) != nullptr && named(u"codeRightPanel"_s) != nullptr; }),
                  "restored, the thread and the panel are back");
        } else {
            check(false, "the terminal's bar has a maximize toggle");
        }
        if (!terminalWas)
            app->requestUiAction(u"terminal:toggle"_s);
        waitFor([&] { return named(u"codeTerminal"_s) == nullptr; });
        settings->setValue(u"code/terminalOpen"_s, terminalWas);
        check(waitFor([&] { return named(u"codeRightPanel"_s) != nullptr; }), "the terminal closed: the Changes panel is there");
    }
    // A diff open in the Changes panel widens it (UX benchmark round 3: "the diff panel is narrow").
    if (QQuickItem *changes = named(u"codeChanges"_s)) {
        QQuickItem *panel = named(u"codeRightPanel"_s);
        const qreal before = panel ? panel->width() : 0;
        QMetaObject::invokeMethod(changes, "openDiff", Q_ARG(QString, u"calc.py"_s), Q_ARG(QString, QString()));
        check(panel && waitFor([&] { return panel->width() >= before + 100; }) && panel->width() >= 540,
              qPrintable(u"a diff widens the Changes panel (%1 → %2 px)"_s.arg(before).arg(panel ? panel->width() : 0)));
        const QRectF chatRect = sceneRect(named(u"codeChat"_s));
        check(chatRect.width() >= 470, "the thread keeps its room beside the widened panel");
        // A diff the turn opened by itself (openOnlyChange) keeps the panel narrow — the answer
        // streams beside it (UX benchmark round 4) —; touched, it is the user's and widens.
        changes->setProperty("diffAuto", true);
        check(panel && waitFor([&] { return qAbs(panel->width() - before) < 1; }), "the turn's own diff: the panel stays narrow");
        changes->setProperty("diffAuto", false);
        check(panel && waitFor([&] { return panel->width() >= before + 100; }), "the user's: it widens");
        QMetaObject::invokeMethod(changes, "closeDiff");
        check(panel && waitFor([&] { return qAbs(panel->width() - before) < 1; }), "closed, the panel narrows again");
    }
    checkQuestionOptions(window, check);
    checkPlanWaiting(window, check);
    checkThreadStatusChip(window, check);
    checkThreadFollows(window, app, check);
    app->navigate({{u"view"_s, u"code"_s}, {u"path"_s, thread}});
    waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == thread; });
    {
        // (No repository around the folder: no footer — nothing to check.)
        QQuickItem *primary = nullptr;
        if (waitFor([&] { return (primary = named(u"gitPrimary"_s)) != nullptr; }, 3000)) {
            const QString chosen = primary->property("chosen").toString();
            const bool offer = chosen.isEmpty() || chosen == u"init" || chosen == u"publish";
            const QString variant = primary->property("variant").toString();
            if (variant != (offer ? u"secondary"_s : u"primary"_s))
                std::fprintf(stderr, "selftest: the quick action %s is %s\n", qPrintable(chosen), qPrintable(variant));
            check(variant == (offer ? u"secondary"_s : u"primary"_s),
                  "the footer's quick action is coral only for work waiting (Initialize git, Publish… secondary)");
        }
    }
    QQuickItem *age = nullptr;
    check(waitFor([&] { return (age = named(u"codeThreadAge"_s)) != nullptr; }), "the thread's row is listed");
    if (age) {
        const QString text = age->property("text").toString();
        check(!text.isEmpty() && text.size() <= 8 && !text.contains(u':'), "a thread's row says how long ago, short");
    }
    QQuickItem *newThread = named(u"codeNewConversation"_s);
    check(newThread && newThread->property("text").toString().contains(u"spiżarnia"_s),
          "the main action names the project a new thread starts in");
    // A long thread: its name takes the bar's room, cut only where the room ends, the whole of it in
    // the tooltip (UX benchmark round 5: "the thread title is cut"); at its end, the list stays there
    // when the terminal opens under it (round 5: "the answer scrolls up out of view").
    {
        QString body;
        for (int i = 1; i <= 24; ++i)
            body += u"- 🧑 Pytanie %1 o przelicznik łyżek\n- 🤖 Odpowiedź %1: gotowe, testy przechodzą.\n"_s.arg(i);
        const QString longThread =
                u"AI/2026-11-26 Dodaj łyżki stołowe do przelicznika jednostek i uruchom wszystkie testy jeszcze raz.md"_s;
        app->workspace()->writeFile(longThread, u"---\ntasks: ignore\npartner: nikt/rozmowa\nproject: "_s + id + u"\n---\n"_s + body);
        app->navigate({{u"view"_s, u"code"_s}, {u"path"_s, longThread}});
        QQuickItem *title = nullptr;
        check(waitFor([&] {
                  title = nullptr;
                  if (QQuickItem *header = named(u"codeHeader"_s))
                      title = shownNamed(header, u"codeThreadTitle"_s);
                  return title && title->property("text").toString().contains(u"jeszcze raz"_s);
              }),
              "the long thread's name in the bar");
        if (title) {
            QObject *tip = title->findChild<QObject *>(u"codeThreadTitleTip"_s);
            const bool cut = title->property("cut").toBool();
            check(!cut || (title->width() > 420 && tip && tip->property("text").toString().contains(u"jeszcze raz"_s)),
                  qPrintable(u"the name takes the bar's room (%1 px), the whole of it in the tooltip when cut"_s.arg(title->width())));
        }
        QQuickItem *list = nullptr;
        const bool opened = waitFor([&] {
            list = named(u"chatMessages"_s);
            return list && list->property("count").toInt() == 48 && list->property("atYEnd").toBool();
        });
        if (!opened && list)
            std::fprintf(stderr, "selftest: the long thread's list: %d rows, contentY %.0f, content %.0f, %.0f high\n",
                         list->property("count").toInt(), list->property("contentY").toReal(),
                         list->property("contentHeight").toReal(), list->height());
        check(opened, "the long thread opens at its end");
        const bool terminalWas = settings->value(u"code/terminalOpen"_s).toBool();
        const qreal tall = list ? list->height() : 0;
        if (!terminalWas)
            app->requestUiAction(u"terminal:toggle"_s);
        const bool end = list && waitFor([&] {
            return named(u"codeTerminal"_s) != nullptr && list->height() < tall - 60 && list->property("atYEnd").toBool()
                   && !list->property("moving").toBool();
        });
        if (!end && list)
            std::fprintf(stderr, "selftest: the list %.0f high (was %.0f), atYEnd %d\n", list->height(), tall,
                         int(list->property("atYEnd").toBool()));
        check(end, "the terminal opened under the thread: its list still shows its end");
        // (Rows go on above: the top edge fades, a message cut there reads as going on — round 6.)
        check(named(u"chatTopFade"_s) != nullptr, "… its top edge fades over the rows above");
        if (!terminalWas)
            app->requestUiAction(u"terminal:toggle"_s);
        waitFor([&] { return named(u"codeTerminal"_s) == nullptr; });
        settings->setValue(u"code/terminalOpen"_s, terminalWas);
        app->navigate({{u"view"_s, u"code"_s}, {u"path"_s, thread}});
        waitFor([&] { return app->currentRoute().value(u"path"_s).toString() == thread; });
        app->workspace()->chats()->remove(longThread);
    }
    // Away to the notes and back to Agenci (the rail's button sets the mode): the thread shown last.
    app->navigate({{u"view"_s, u"journals"_s}});
    waitFor([&] { return settings->appMode() == u"notes"_s; });
    settings->setAppMode(u"code"_s);
    check(waitFor([&] {
              return app->currentView() == u"code"_s && app->currentRoute().value(u"path"_s).toString() == thread;
          }),
          "Agenci opens the thread shown there last");
    // Gone again.
    settings->setAppMode(mode);
    app->workspace()->chats()->remove(thread);
    projects->remove(id);
    settings->setValue(u"code/lastThread"_s, lastThread);
    if (oldLook)
        settings->setNewLook(false);
    mouseMove(window, QPointF(1, 1));
    app->goHome();
    settle(300);
    closeToolTipsWaitingForDeletion(window);
    if (focused)
        focused->forceActiveFocus();
}

/// A secret an agent asks for (docs/UI.md "AI chat" → "A secret the agent asks for"): its private
/// card in the conversation — who asks and the label as plain text, the reason, the page's button, a
/// masked field —, Show unmasks it, Send hands it over as an owner-only file (never into the page),
/// the card goes; a second card cancelled: the agent hears it was refused.
void checkChatSecret(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    ChatSecrets *secrets = app->workspace()->chats()->secrets();
    const QString talk = u"AI/2026-11-25 Sekret dla agenta.md"_s;
    app->workspace()->writeFile(talk, u"---\ntasks: ignore\n---\n- 🧑 Wypchnij gałąź\n- 🤖 Potrzebuję tokenu.\n"_s);
    app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, talk}});
    check(waitFor([&] { return named(u"chatMessageAi"_s) != nullptr; }), "the conversation of the secret is shown");

    struct Answer {
        bool done = false;
        bool ok = false;
        QString code;
        QJsonObject result;
    };
    auto answer = std::make_shared<Answer>();
    const auto ask = [&](bool inlineValue) {
        *answer = Answer{};
        ChatSecrets::Request request{talk, u"Agent próbny"_s, u"Token <b>GitHuba</b>"_s};
        request.reason = u"Żeby wypchnąć gałąź ąćęłńóśźż"_s;
        request.url = u"https://github.com/settings/tokens"_s;
        request.inlineValue = inlineValue;
        ChatSecrets::Reply reply;
        reply.ok = [answer](const QJsonObject &result) {
            answer->done = answer->ok = true;
            answer->result = result;
        };
        reply.fail = [answer](const QString &code, const QString &, const QJsonObject &) {
            answer->done = true;
            answer->code = code;
        };
        secrets->ask(request, reply);
    };
    ask(false);
    QQuickItem *card = nullptr;
    check(waitFor([&] { return (card = named(u"chatSecret"_s)) != nullptr; }),
          "the agent's request shows a private card");
    QQuickItem *title = named(u"chatSecretTitle"_s);
    // (In the UI's language: the phone's run is Polish.)
    check(title && title->property("text").toString().contains(u"Agent próbny"_s)
                  && title->property("text").toString().contains(u"Token <b>GitHuba</b>"_s)
                  && title->property("textFormat").toInt() == Qt::PlainText,
          "who asks and the label, as plain text");
    QQuickItem *reason = named(u"chatSecretReason"_s);
    check(reason && reason->property("text").toString() == u"Żeby wypchnąć gałąź ąćęłńóśźż"_s, "and the reason");
    QQuickItem *open = named(u"chatSecretOpen"_s);
    check(open && open->property("text").toString().contains(u"github.com"_s),
          "the sign-in page's button names its host");
    QQuickItem *note = named(u"chatSecretNote"_s);
    const QString fileNote = note ? note->property("text").toString() : QString();
    QQuickItem *field = named(u"chatSecretField"_s);
    check(field && field->property("echoMode").toInt() == 2 /* TextInput.Password */, "the field is masked");
    const QString value = u"ghp_Żółć-selftest-0042"_s;
    if (field)
        field->setProperty("text", value);
    // Show unmasks it.
    QPointF at;
    if (steadyItem(window, [&] { return named(u"chatSecretShow"_s); }, &at))
        tapOrClick(window, at, touch);
    check(waitFor([&] { return field && field->property("echoMode").toInt() == 0; }), "Show shows the value");
    // (The pointer away from Show: its tooltip would lie over Send.)
    mouseMove(window, QPointF(1, 1));
    closeToolTipsWaitingForDeletion(window);
    // Send: the agent gets a file only the user reads; the card goes, the field is emptied.
    if (steadyItem(window, [&] { return named(u"chatSecretSend"_s); }, &at, 5000))
        tapOrClick(window, at, touch);
    else
        std::fprintf(stderr, "selftest: Send of the secret's card does not stay put (last at %.0f, %.0f)\n", at.x(),
                     at.y());
    check(waitFor([&] { return answer->done; }) && answer->ok
                  && answer->result.value(u"delivery"_s).toString() == u"file"_s,
          "Send hands the secret over as a file");
    const QString file = answer->result.value(u"file"_s).toString();
    QFile f(file);
    check(f.open(QIODevice::ReadOnly) && f.readAll() == value.toUtf8(), "the file holds the value");
    f.close();
#ifdef Q_OS_UNIX
    check(!file.isEmpty()
                  && !(QFileInfo(file).permissions()
                       & (QFileDevice::ReadGroup | QFileDevice::WriteGroup | QFileDevice::ReadOther
                          | QFileDevice::WriteOther)),
          "only its owner may read it");
#endif
    check(waitFor([&] { return named(u"chatSecret"_s) == nullptr; }) && field
                  && field->property("text").toString().isEmpty(),
          "the card goes, its field emptied");
    check(!app->workspace()->read(talk).contains(value), "the value is not in the conversation's page");
    check(!logging::redact(u"token "_s + value).contains(value), "the event log masks it while it lives");
    // The value itself, asked for: the card warns; Cancel refuses.
    if (secrets->pending(talk))
        secrets->cancel(talk);
    ask(true);
    check(waitFor([&] { return named(u"chatSecretNote"_s) != nullptr && named(u"chatSecret"_s) != nullptr; })
                  && !fileNote.isEmpty() && named(u"chatSecretNote"_s)->property("text").toString() != fileNote,
          "a request for the value itself warns");
    if (steadyItem(window, [&] { return named(u"chatSecretCancel"_s); }, &at, 5000))
        tapOrClick(window, at, touch);
    else
        std::fprintf(stderr, "selftest: Cancel of the secret's card does not stay put (last at %.0f, %.0f)\n", at.x(),
                     at.y());
    check(waitFor([&] { return answer->done; }) && !answer->ok && answer->code == u"refused"_s,
          "Cancel: the agent hears it was refused");
    check(waitFor([&] { return named(u"chatSecret"_s) == nullptr; }), "and the card goes");
    secrets->turnEnded(talk);
    check(!QFile::exists(file), "the file goes with the turn");
    mouseMove(window, QPointF(1, 1)); // (away: no tooltip opens)
    app->back();
    settle(200);
    app->workspace()->deletePage(talk);
    closeToolTipsWaitingForDeletion(window);
    if (focused)
        focused->forceActiveFocus();
}

void clearToasts(QQuickWindow *window);

/// The AI in the editor (docs/UI.md "AI in the editor") and the AI chat's list, the model on the
/// device played by the test (an ai::LocalBackend that answers at once): on a page the block being
/// edited goes to "Rewrite…" — the keyboard shortcut on the desktop, the touch toolbar's ✨ and its
/// menu on a phone —, the dialog offers the presets, "Shorter" asks the model (the request says so)
/// and shows its answer, Replace changes the block — one undo step: Undo brings the text back.
/// Then a conversation in the chat's list: renamed through its row's menu (a right-click, a long
/// press) — the toast's Undo renames it back —, moved to the trash, Undo bringing it back, pinned
/// (its Pinned section; Undo unpins it), archived (out of the list, the folded Archived unfolds it)
/// and found by the search field with a word of its answer typed without diacritics; its AI's
/// answer hidden through Report response (its menu, the report dialog's Hide this response:
/// marked in the page, folded, Show opens it again).
void checkAiWriting(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    AppSettings *settings = app->settings();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    struct Model : ai::LocalBackend {
        QList<ai::Request> requests;
        void send(const ai::Settings &, const ai::Request &request, std::function<void(const ai::Reply &)> done,
                  ai::PartialCallback, std::shared_ptr<std::atomic<bool>>) override
        {
            requests << request;
            ai::Reply reply;
            reply.ok = true;
            reply.text = u"Ala ma kota."_s;
            reply.raw = "{}";
            QTimer::singleShot(0, [done, reply] { done(reply); });
        }
    } model;
    // (The keyboard focus handed back at the end: left in a view, a palette closed after this
    // leaves it on the root item for a moment, and Back sent at once would reach no view.)
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    WorkspaceExtensions *ext = ws->extensions();
    const ai::Settings oldSettings = ext->aiSettings();
    ai::LocalBackend *oldBackend = ext->localAi();
    const bool was = settings->assistantEnabled();
    ai::Settings local;
    local.provider = u"local"_s;
    local.model = ai::localModels().first().id;
    ext->setAi(local);
    ext->setLocalAi(&model);
    settings->setAssistantEnabled(true);

    const QString path = u"Pisanie z AI.md"_s;
    const QString original = u"- Ala ma bardzo dużego kota i psa.\n- Drugi punkt\n"_s;
    check(ws->write(path, original), "a page for the AI in the editor");
    app->openPage(path);
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, path);
    check(editor != nullptr, "its editor is shown");
    if (editor) {
        uidriver::callQml(editor, "startEditing", {QVariant(0), QVariant(-1)});
        QQuickItem *edit = nullptr;
        check(waitFor([&] {
                  edit = editor->property("activeEditor").value<QQuickItem *>();
                  return edit && edit->hasActiveFocus();
              }),
              "its first block is being edited");
        if (touch) {
            // The touch toolbar's ✨ (scrolled to: the row is wider than a phone), then "Rewrite…"
            // in its menu. (No toast of an earlier check over the toolbar.)
            clearToasts(window);
            QPointF at;
            QQuickItem *button = nullptr;
            check(waitFor([&] { return (button = named(u"toolbarAi"_s)) != nullptr; }),
                  "the touch toolbar has the AI's ✨");
            if (!button) {
                QQuickItem *hidden = window->contentItem()->findChild<QQuickItem *>(u"toolbarAi"_s);
                std::fprintf(stderr, "selftest: toolbarAi %s, toolbarMode %s, writingAvailable %d\n",
                             hidden ? "hidden" : "missing", qPrintable(editor->property("toolbarMode").toString()),
                             editor->property("writingAvailable").toBool());
                for (QQuickItem *p = hidden; p; p = p->parentItem())
                    std::fprintf(stderr, "  %s %s visible %d opacity %.2f size %.0fx%.0f\n",
                                 p->metaObject()->className(), qPrintable(p->objectName()), p->isVisible(),
                                 p->opacity(), p->width(), p->height());
            }
            // In the middle of the row (at its edge a chevron over a fade takes the tap: "more").
            if (QQuickItem *row = button ? uidriver::enclosingFlickable(button) : nullptr) {
                settle(200); // (the row lays its buttons out when polished: its width follows)
                auto *content = row->property("contentItem").value<QQuickItem *>();
                const QRectF r = button->mapRectToItem(content, QRectF(0, 0, button->width(), button->height()));
                const qreal maxX = std::max<qreal>(0, row->property("contentWidth").toReal() - row->width());
                row->setProperty("contentX", std::clamp<qreal>(r.center().x() - row->width() / 2, 0, maxX));
                settle(100);
            }
            if ((button = steadyItem(window, [&] { return named(u"toolbarAi"_s); }, &at)))
                tapOrClick(window, at, true);
            if (!waitFor([&] { return uidriver::openMenus(window) > 0; })) {
                QQuickItem *target = uidriver::pressTargetAt(window, at);
                QQuickItem *row = button ? uidriver::enclosingFlickable(button) : nullptr;
                std::fprintf(stderr,
                             "selftest: no menu after a tap on the AI's ✨ at (%.1f, %.1f): press target %s %s; "
                             "row %s contentX %.0f of %.0f, width %.0f\n",
                             at.x(), at.y(), target ? target->metaObject()->className() : "none",
                             target ? qPrintable(target->objectName()) : "",
                             row ? qPrintable(row->objectName()) : "none",
                             row ? row->property("contentX").toReal() : -1,
                             row ? row->property("contentWidth").toReal() : -1, row ? row->width() : -1);
            }
            QQuickItem *rewrite = steadyItem(window, [&] { return named(u"writingRewrite"_s); }, &at);
            if (!rewrite) {
                QQuickItem *hidden = window->contentItem()->findChild<QQuickItem *>(u"writingRewrite"_s);
                std::fprintf(stderr, "selftest: writingRewrite %s, menus open %d\n",
                             hidden ? "not steady or hidden" : "missing", uidriver::openMenus(window));
            }
            check(rewrite != nullptr, "its menu offers Rewrite…");
            if (rewrite)
                tapOrClick(window, at, true);
        } else {
            // The command's shortcut (the palette's "AI: Rewrite…").
            const QString sequence = app->shortcuts()->sequence(u"ai.rewrite"_s);
            check(sequence == u"Ctrl+Shift+A"_s, "“AI: Rewrite…” has its shortcut");
            uidriver::deliverKey(window, {Qt::Key_A, Qt::ControlModifier | Qt::ShiftModifier, QString()},
                                 uidriver::KeyDelivery::System);
            settle(50);
        }
        QObject *dialog = nullptr;
        check(waitFor([&] {
                  dialog = editor->findChild<QObject *>(u"writingDialog"_s);
                  return dialog && dialog->property("opened").toBool() && named(u"writingPresets"_s) != nullptr;
              }),
              "“Rewrite…” opens the dialog with its presets");
        check(model.requests.isEmpty(), "nothing is sent before a preset is chosen");
        QPointF at;
        QQuickItem *preset = steadyItem(window, [&] { return named(u"writingPreset_shorter"_s); }, &at);
        if (preset)
            tapOrClick(window, at, touch);
        check(waitFor([&] { return model.requests.size() == 1; }), "“Shorter” asks the model once");
        check(!model.requests.isEmpty()
                      && model.requests.first().messages.first().content.contains(u"Make it shorter"_s)
                      && model.requests.first().messages.first().content.contains(
                              u"Ala ma bardzo dużego kota i psa."_s),
              "the request carries the block's text and the instruction");
        QQuickItem *changes = nullptr;
        check(waitFor([&] { return (changes = named(u"writingChanges"_s)) != nullptr; }),
              "the answer comes, shown as the change");
        const QString acceptText = dialog ? dialog->property("acceptText").toString() : QString();
        QQuickItem *replace = steadyItem(
                window,
                [&] {
                    return uidriver::topmost(window, [&acceptText](QQuickItem *i) {
                        return isA(i, "BButton") && i->isEnabled() && i->property("text").toString() == acceptText;
                    });
                },
                &at);
        check(!acceptText.isEmpty() && replace != nullptr, "Replace is enabled");
        if (replace)
            tapOrClick(window, at, touch);
        const auto pageText = [&] { return ws->read(path); };
        check(waitFor([&] { return pageText() == u"- Ala ma kota.\n- Drugi punkt\n"_s; }, 5000),
              "Replace puts the answer in place of the block's text");
        // One undo step brings the text back — once the dialog is gone and the block it edits has
        // the keys (a key while the dialog closes goes to the dialog).
        check(waitFor([&] {
                  QQuickItem *edit = editor->property("activeEditor").value<QQuickItem *>();
                  return dialog && !dialog->property("visible").toBool() && (touch || (edit && edit->hasActiveFocus()));
              }),
              "the dialog closes, the block is edited again");
        if (touch)
            uidriver::callQml(editor, "undoStep", {QVariant(false)});
        else
            uidriver::sendKey(window, Qt::Key_Z, Qt::ControlModifier, QString(), 50);
        check(waitFor([&] { return pageText() == original; }, 5000), "one Undo brings the text back");
    }
    closeMenus(window);
    ws->deletePage(path);

    // ---- The chat's list: rename and delete, with Undo -----------------------------------------------
    const QString chatPath = u"AI/2026-11-19 Test rozmowy.md"_s;
    check(ws->write(chatPath,
                    u"---\nzadania: ignoruj\n---\n- 🧑 Pytanie\n  czas:: 2026-11-19 10:00\n- 🤖 Odpowiedź\n"_s),
          "a conversation for the list");
    app->navigate({{u"view"_s, u"chat"_s}});
    // (Only this check's toasts: the Undo of an earlier check's toast would be tapped instead.)
    clearToasts(window);
    const auto rowOf = [&](const QString &title) { return named(u"chatConversation_"_s + title); };
    QPointF at;
    QQuickItem *row = steadyItem(window, [&] { return rowOf(u"Test rozmowy"_s); }, &at);
    check(row != nullptr, "the conversation is in the list");
    mouseMove(window, QPointF(2, 2)); // (no tooltip over what comes)
    if (row) {
        if (touch)
            longPressForMenu(window, at);
        else
            mouseClick(window, at, Qt::RightButton);
    }
    QQuickItem *rename = steadyItem(window, [&] { return named(u"chatRename"_s); }, &at);
    check(rename != nullptr, "its menu has Rename…");
    if (rename)
        tapOrClick(window, at, touch);
    QQuickItem *field = nullptr;
    check(waitFor([&] { return (field = named(u"chatRenameField"_s)) != nullptr && field->hasActiveFocus(); }),
          "the rename dialog has the name to edit");
    if (field) {
        check(field->property("text").toString() == u"Test rozmowy", "the name without its date");
        uidriver::callQml(field, "selectAll");
        typeChars(window, u"Nowa nazwa"_s);
        uidriver::sendKey(window, Qt::Key_Return, Qt::NoModifier, QString(), 50);
    }
    const QString renamed = u"AI/2026-11-19 Nowa nazwa.md"_s;
    check(waitFor([&] { return ws->exists(renamed) && !ws->exists(chatPath); }), "renamed, its date kept in front");
    check(tapToastAction(window, app, u"chat"_s, touch), "the toast's Undo is there");
    check(waitFor([&] { return ws->exists(chatPath) && !ws->exists(renamed); }), "Undo renames it back");
    // Moved to the trash, and back.
    clearToasts(window);
    row = steadyItem(window, [&] { return rowOf(u"Test rozmowy"_s); }, &at);
    mouseMove(window, QPointF(2, 2));
    if (row) {
        if (touch)
            longPressForMenu(window, at);
        else
            mouseClick(window, at, Qt::RightButton);
    }
    QQuickItem *trash = steadyItem(window, [&] { return named(u"chatDelete"_s); }, &at);
    check(trash != nullptr, "its menu has Move to trash");
    if (trash)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return !ws->exists(chatPath); }), "the conversation goes to the trash");
    check(tapToastAction(window, app, u"chat"_s, touch), "with Undo");
    check(waitFor([&] { return ws->exists(chatPath); }), "Undo brings it back");
    // Pinned on top (its page's frontmatter), with Undo.
    const auto rowMenuOf = [&](const QString &title) {
        clearToasts(window);
        QQuickItem *item = steadyItem(window, [&] { return rowOf(title); }, &at);
        mouseMove(window, QPointF(2, 2));
        if (!item)
            return false;
        if (touch)
            longPressForMenu(window, at);
        else
            mouseClick(window, at, Qt::RightButton);
        return true;
    };
    check(rowMenuOf(u"Test rozmowy"_s), "the conversation is in the list again");
    QQuickItem *pin = steadyItem(window, [&] { return named(u"chatPin"_s); }, &at);
    check(pin != nullptr, "its menu has Pin");
    if (pin)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return ws->read(chatPath).contains(u"przypięta: tak"_s); }), "pinned: its page says so");
    check(waitFor([&] { return named(u"chatSection_pinned"_s) != nullptr; }), "the list has its Pinned section");
    check(tapToastAction(window, app, u"chat"_s, touch), "the toast's Undo is there");
    check(waitFor([&] { return !ws->read(chatPath).contains(u"przypięta"_s); }), "Undo unpins it");
    // Archived: out of the list, into the folded "Archived" at its end, which unfolds.
    check(rowMenuOf(u"Test rozmowy"_s), "its menu opens again");
    QQuickItem *archive = steadyItem(window, [&] { return named(u"chatArchive"_s); }, &at);
    check(archive != nullptr, "its menu has Archive");
    if (archive)
        tapOrClick(window, at, touch);
    check(waitFor([&] {
              return ws->read(chatPath).contains(u"zarchiwizowana: tak"_s) && rowOf(u"Test rozmowy"_s) == nullptr;
          }),
          "archived: out of the list");
    QQuickItem *folded = steadyItem(window, [&] { return named(u"chatArchived"_s); }, &at);
    check(folded != nullptr, "the folded Archived is at the list's end");
    if (folded)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return rowOf(u"Test rozmowy"_s) != nullptr && named(u"chatSection_archived"_s) != nullptr; }),
          "unfolded: the archived conversation under its header");
    closeMenus(window);
    ws->chats()->setArchived(chatPath, false);
    // Search: a word of a message, without its diacritics, finds it; another word nothing.
    QQuickItem *search = steadyItem(window, [&] { return named(u"chatSearch"_s); }, &at);
    check(search != nullptr, "the list has its search field");
    if (search) {
        tapOrClick(window, at, touch);
        check(waitFor([&] { return search->hasActiveFocus(); }), "the search field takes the keys");
        typeChars(window, u"odpowiedz"_s);
        check(waitFor([&] { return rowOf(u"Test rozmowy"_s) != nullptr && named(u"chatNoMatch"_s) == nullptr; }),
              "a word of its answer finds the conversation");
        uidriver::callQml(search, "selectAll");
        typeChars(window, u"żyrafa"_s);
        check(waitFor([&] { return rowOf(u"Test rozmowy"_s) == nullptr && named(u"chatNoMatch"_s) != nullptr; }),
              "a word nowhere: nothing found, and said so");
        uidriver::sendKey(window, Qt::Key_Escape, Qt::NoModifier, QString(), 50); // (clears it)
        check(waitFor([&] { return rowOf(u"Test rozmowy"_s) != nullptr; }), "the field emptied: all of them again");
    }

    // ---- Report response: the AI's answer hidden from its menu, folded, opened again ------------------
    closeMenus(window);
    clearToasts(window);
    app->navigate({{u"view"_s, u"chat"_s}, {u"path"_s, chatPath}});
    QQuickItem *aiAnswer = steadyItem(window, [&] { return named(u"chatMessageAi"_s); }, &at);
    check(aiAnswer != nullptr, "the conversation shows the AI's answer");
    mouseMove(window, QPointF(2, 2));
    if (aiAnswer) {
        if (touch)
            longPressForMenu(window, at);
        else
            mouseClick(window, at, Qt::RightButton);
    }
    QQuickItem *reportItem = steadyItem(window, [&] { return named(u"chatMessageReport"_s); }, &at);
    check(reportItem != nullptr, "the answer's menu has Report response…");
    if (reportItem)
        tapOrClick(window, at, touch);
    QQuickItem *response = nullptr;
    check(waitFor([&] { return (response = named(u"aiReportResponse"_s)) != nullptr; }), "the report dialog opens");
    check(response && response->property("text").toString() == u"Odpowiedź", "with the answer to report");
    const QQuickItem *questionBox = named(u"aiReportQuestionBox"_s);
    check(questionBox && !questionBox->property("checked").toBool() && named(u"aiReportQuestion"_s) == nullptr,
          "its question offered, not added");
    // (The dialog's end in view: a phone's sheet scrolls.)
    if (QQuickItem *hide = named(u"aiReportHide"_s)) {
        if (QQuickItem *scroll = uidriver::enclosingFlickable(hide))
            scroll->setProperty("contentY", std::max<qreal>(0, scroll->property("contentHeight").toReal() - scroll->height()));
    }
    QQuickItem *hide = steadyItem(window, [&] { return named(u"aiReportHide"_s); }, &at);
    check(hide != nullptr, "the dialog has Hide this response");
    if (hide)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return ws->read(chatPath).contains(u"\nukryte: [2]\n"_s); }),
          "the answer is marked hidden in its page");
    check(waitFor([&] { return named(u"chatFlagged"_s) != nullptr && named(u"chatMessageAi"_s) == nullptr; }),
          "and shown folded");
    QQuickItem *showAgain = steadyItem(window, [&] { return named(u"chatFlaggedToggle"_s); }, &at);
    check(showAgain != nullptr, "with Show");
    if (showAgain)
        tapOrClick(window, at, touch);
    check(waitFor([&] { return named(u"chatMessageAi"_s) != nullptr; }), "Show opens it again");

    closeMenus(window);
    mouseMove(window, QPointF(2, 2)); // (no tooltip left open over the chat's buttons)
    settle(100);
    // Home first (the journal takes the keyboard from the chat's field), then the settings as
    // they were.
    app->goHome();
    settle(300);
    // (A tooltip of the chat's buttons, hidden now, would take the Back key of the checks after.)
    check(closeToolTipsWaitingForDeletion(window).isEmpty(), "no tooltip of the chat outlives its hidden button");
    ws->deletePage(chatPath);
    ext->setLocalAi(oldBackend);
    ext->setAi(oldSettings);
    settings->setAssistantEnabled(was);
    settle(100);
    if (focused && focused->isVisible())
        focused->forceActiveFocus();
}

/// A hidden view never takes the keyboard back (docs/UI.md "Keyboard shortcuts (desktop)"):
/// today's journal day edited, a popup that goes while open — what a top bar button's tooltip did,
/// gone with an extension's button under the pointer: Qt's overlay still names the journal's
/// editor as the item to give the keyboard back to when the next popup closes —, then a page shown
/// (the Journal kept, hidden) with a block edited, and the rename dialog opened over it and closed
/// with Escape: the keyboard is the page's block's again, never the hidden journal's. Nor does the
/// hidden journal's editor given the focus outright (forceActiveFocus) keep it: the view shown gets
/// it. Back at home the journal's day is edited again as before.
void checkHiddenViewFocus(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *ws = app->workspace();
    const QPointer<QQuickItem> focused = window->activeFocusItem();
    const QString today = ws->journalPath(app->today(0));
    const QString page = u"Przepisy.md"_s;
    // Today's day: a visible item of the visual tree (list delegates are not in the QObject
    // tree), on screen or not (it may be taller than the window).
    std::function<QQuickItem *(QQuickItem *)> dayIn = [&](QQuickItem *item) -> QQuickItem * {
        if (!item->isVisible())
            return nullptr;
        if (editsLoaded(item, u"journalDayEditor"_s, today))
            return item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children) {
            if (QQuickItem *found = dayIn(child))
                return found;
        }
        return nullptr;
    };
    const auto waitDay = [&] {
        QQuickItem *found = nullptr;
        waitFor([&] { return (found = dayIn(window->contentItem())) != nullptr; });
        return found;
    };
    app->goHome();
    QQuickItem *day = waitDay();
    QPointer<QQuickItem> journal = day;
    while (journal && !isA(journal, "JournalsView"))
        journal = journal->parentItem();
    check(day && journal, "today's day is shown in the Journal");
    if (!day || !journal)
        return;
    uidriver::callQml(day, "startEditing", {QVariant(0), QVariant(-1)});
    QPointer<QQuickItem> dayEdit;
    check(waitFor([&] {
              dayEdit = day->property("activeEditor").value<QQuickItem *>();
              return dayEdit && dayEdit->hasActiveFocus();
          }),
          "a block of today's journal is edited");
    // A tooltip of the top bar that goes while it is shown, the journal's block edited.
    QQuickItem *topBar = window->findChild<QQuickItem *>(u"shellTopBar"_s);
    check(topBar != nullptr, "the top bar is there");
    if (topBar) {
        // (The app's own tooltip, from its compiled module: a packaged app may carry no plain
        // QtQuick.Controls for QML given as text — the Windows ZIP has none.)
        QQmlComponent component(qmlEngine(window->contentItem()), u"Brulion"_s, u"BToolTip"_s);
        QObject *tip = component.createWithInitialProperties({{u"text"_s, u"Podpowiedź samotestu"_s}});
        if (!tip)
            std::fprintf(stderr, "selftest: the tooltip: %s\n", qPrintable(component.errorString()));
        check(tip != nullptr, "a tooltip for the top bar is made");
        if (tip) {
            tip->setProperty("parent", QVariant::fromValue(topBar));
            QMetaObject::invokeMethod(tip, "open");
            check(waitFor([&] { return tip->property("opened").toBool(); }), "it is shown over the top bar");
            delete tip;
        }
        check(dayEdit && dayEdit->hasActiveFocus(), "the tooltip leaves the journal's block edited");
    }
    // A page, the Journal kept hidden, a block of it edited.
    app->openPage(page);
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, page);
    check(editor != nullptr && !journal->isVisible(), "a page is shown, the Journal hidden");
    if (!editor)
        return;
    uidriver::callQml(editor, "startEditing", {QVariant(0), QVariant(-1)});
    QPointer<QQuickItem> pageEdit;
    check(waitFor([&] {
              pageEdit = editor->property("activeEditor").value<QQuickItem *>();
              return pageEdit && pageEdit->hasActiveFocus();
          }),
          "a block of the page is edited");
    const auto inPage = [&] {
        QQuickItem *focus = window->activeFocusItem();
        return focus && editor->isAncestorOf(focus) && !(journal && journal->isAncestorOf(focus));
    };
    // A dialog opened over it and closed (Escape, real keys).
    app->requestItemAction(u"rename"_s, page);
    QObject *rename = window->findChild<QObject *>(u"shellRename"_s);
    check(rename && waitFor([&] { return rename->property("opened").toBool(); }), "the rename dialog opens");
    if (rename) {
        sendKey(window, Qt::Key_Escape);
        if (!waitFor([&] { return !rename->property("visible").toBool(); })) {
            check(false, "Escape closes the rename dialog");
            QMetaObject::invokeMethod(rename, "close");
            waitFor([&] { return !rename->property("visible").toBool(); });
        }
    }
    check(waitFor(inPage), "the closed dialog gives the keyboard back to the page, not to the hidden Journal");
    // The hidden journal's editor given the focus outright: the view shown takes it over.
    if (dayEdit)
        dayEdit->forceActiveFocus();
    check(inPage() && (!pageEdit || pageEdit->hasActiveFocus()),
          "the hidden Journal's editor given the keyboard hands it to the page shown");
    // The same while the command palette is open (a view built in the background takes the focus
    // a moment after the start, docs/UX-BENCHMARK.md "Round 1" gap 10): the palette keeps the
    // keyboard — typing reaches its field, Escape closes it.
    app->requestUiAction(u"palette"_s);
    QObject *palette = nullptr;
    check(waitFor([&] {
              palette = window->findChild<QObject *>(u"shellPalette"_s);
              return palette && palette->property("opened").toBool();
          }),
          "the command palette opens over the page");
    if (palette) {
        auto *paletteContent = palette->property("contentItem").value<QQuickItem *>();
        const auto inPalette = [&] {
            QQuickItem *focus = window->activeFocusItem();
            return focus && paletteContent && paletteContent->isAncestorOf(focus);
        };
        check(waitFor(inPalette), "the palette has the keyboard");
        // Nothing typed: a few commands under their groups' titles, not the whole list (docs/UI.md
        // "Command palette"; the UX benchmark's round 3: "the opening list is long").
        {
            const auto *filter = palette->property("filterModel").value<ui::PaletteFilter *>();
            QStringList heads;
            if (filter)
                for (const QVariant &row : filter->rows())
                    if (const QString head = row.toMap().value(u"header"_s).toString(); !head.isEmpty())
                        heads.append(head);
            check(filter && filter->count() > 0 && filter->count() <= 15 && heads.size() >= 2
                          && !filter->rows().constFirst().toMap().value(u"header"_s).toString().isEmpty(),
                  qPrintable(u"the empty palette lists a few commands under group titles: "_s + heads.join(u", "_s)));
        }
        // The footer's key hints read at Body size beside caps of the Body line's height (DESIGN.md
        // "Palette"; the UX benchmark's round 5: "the footer key hints are tiny and faint").
        // (No footer on touch screens: no keys to hint.)
        QObject *paletteTheme = qmlEngine(window->contentItem())->singletonInstance<QObject *>("Brulion", "Theme");
        if (paletteContent && paletteTheme && !paletteTheme->property("touchUi").toBool()) {
            QList<QQuickItem *> words, caps;
            for (QQuickItem *item : uidriver::allItems(paletteContent)) {
                if (item->objectName() == u"paletteHintText")
                    words.append(item);
                else if (item->objectName() == u"paletteHintKeys")
                    caps.append(item);
            }
            bool readable = words.size() == 3 && caps.size() == 3;
            for (const QQuickItem *word : words)
                readable = readable && word->property("font").value<QFont>().pixelSize() >= 14;
            for (const QQuickItem *cap : caps)
                readable = readable && cap->height() >= 20;
            check(readable, "the palette's footer: its words at Body size, its key caps 20 px high");
        }
        if (dayEdit)
            dayEdit->forceActiveFocus();
        check(inPalette(), "the hidden Journal's editor given the keyboard hands it back to the open palette");
        typeChars(window, u"zż"_s);
        QQuickItem *field = window->activeFocusItem();
        check(field && field->property("text").toString() == u"zż"_s, "typing reaches the palette's field");
        // (The first Escape clears the field, the second closes the palette.)
        sendKey(window, Qt::Key_Escape);
        check(field && field->property("text").toString().isEmpty() && inPalette(), "Escape clears the palette's field");
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return !palette->property("visible").toBool(); }), "Escape again closes the palette");
        if (palette->property("visible").toBool())
            QMetaObject::invokeMethod(palette, "close");
        check(waitFor(inPage), "the closed palette gives the keyboard back to the page");
    }
    // Home again: the journal is shown and edited as before.
    uidriver::callQml(editor, "stopEditing", {QVariant(false)});
    app->goHome();
    day = waitDay();
    if (day)
        uidriver::callQml(day, "startEditing", {QVariant(0), QVariant(-1)});
    check(day && waitFor([&] {
              QQuickItem *edit = day->property("activeEditor").value<QQuickItem *>();
              return edit && edit->hasActiveFocus();
          }),
          "back at home, the journal's day takes the keyboard again");
    if (day)
        uidriver::callQml(day, "stopEditing", {QVariant(false)});
    settle(100);
    if (focused && focused->isVisible())
        focused->forceActiveFocus();
}

/// Focus mode (F8 — the command's shortcut —, Esc, the Back key, its corner button), the word count in
/// the page's corner and typewriter scrolling (desktop), and one command's shortcut changed in
/// Settings → Keyboard shortcuts with real keys: another command's key is refused with the reason,
/// the new one works and the old one no longer does, the palette shows it, and back to the default.
void checkFocusAndShortcuts(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    AppSettings *settings = app->settings();
    ShortcutMap *shortcuts = app->shortcuts();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    // A key as a keyboard gives it: the window's Shortcut objects first.
    const auto press = [&](int key, Qt::KeyboardModifiers modifiers = Qt::NoModifier) {
        const bool handled = uidriver::deliverKey(window, {key, modifiers, {}}, uidriver::KeyDelivery::System);
        settle(80);
        return handled;
    };

    // A page long enough to scroll: 60 blocks of 6 words.
    const QString note = u"Próba skupienia.md"_s;
    QString text;
    for (int i = 1; i <= 60; ++i)
        text += u"- Zdanie numer %1 z kilkoma słowami\n"_s.arg(i);
    ws->writeFile(note, text);
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, note}});
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, note);
    QObject *controller = controllerOf(editor);
    check(controller != nullptr, "the page for focus mode is open");
    if (!controller)
        return;
    settle(300);
    QVariantMap stats;
    QMetaObject::invokeMethod(controller, "pageStats", qReturnArg(stats));
    check(stats.value(u"words"_s).toInt() == 360 && stats.value(u"readingMinutes"_s).toInt() == 2,
          "the page counts 360 words, 2 minutes of reading");

    // ---- The keyboard focus left above the screen goes back to it (Main.qml): only once no popup
    //      that takes the focus is shown — closing, Qt itself gives the focus on (a submenu's menu).
    QObject *device = qmlEngine(window)->singletonInstance<QObject *>("Brulion", "DeviceInfo");
    const auto focusPopupShown = [&] {
        bool shown = false;
        QMetaObject::invokeMethod(device, "focusPopupShown", qReturnArg(shown), window->contentItem());
        return shown;
    };
    check(!focusPopupShown(), "no popup that takes the keyboard focus is shown");
    if (QQuickItem *button = topBarMoreButton(window))
        tapOrClick(window, pointIn(button), touch);
    check(waitFor([&] { return openMenus(window) == 1; }) && focusPopupShown(),
          "the top bar's More menu is a popup that takes the keyboard focus");
    closeMenus(window);
    check(!focusPopupShown(), "the menu closed, no such popup is shown");
    // Below the window's content item (ApplicationWindow's), as a view's keys need.
    auto *windowContent = window->property("contentItem").value<QQuickItem *>();
    const auto focusInScreen = [&] {
        const QQuickItem *focused = window->activeFocusItem();
        return focused && focused != windowContent && windowContent && windowContent->isAncestorOf(focused);
    };

    // ---- Focus mode: F8 (the command's default shortcut) hides the bars, the text column centred.
    check(named(u"shellTopBar"_s) != nullptr && named(u"focusModeExit"_s) == nullptr,
          "outside focus mode the top bar is shown");
    press(Qt::Key_F8);
    check(waitFor([&] { return settings->focusMode() && named(u"shellTopBar"_s) == nullptr; }),
          "F8 turns focus mode on: no top bar");
    check(settings->value(u"ui/focusMode"_s, false).toBool(), "focus mode is kept as this device's setting");
    check(named(u"focusModeExit"_s) != nullptr && named(u"shellBottomNav"_s) == nullptr,
          "in focus mode only its corner button is there, no bottom navigation");
    // (Waited for: the bars hide and the layout follows over a few frames — slower on Windows.)
    check(waitFor([&] {
              const qreal contentX = editor->property("contentX").toReal();
              const qreal contentWidth = editor->property("contentWidth").toReal();
              const QPointF editorAt = editor->mapToScene(QPointF(0, 0));
              return editorAt.x() < 1 && qAbs(editor->width() - window->width()) < 1
                     && (touch || qAbs(contentX + contentWidth / 2 - editor->width() / 2) <= 1);
          }),
          "in focus mode the editor fills the window, its text column centred");
    // The keyboard focus on the root item, as some closing popups left it (Esc then reached no
    // view — focus mode stayed until a click): it goes back to the screen.
    // (As Qt does for a popup's exit transition: the focus taken from the root item's focus
    // scope below it — Main.qml's stage — leaves the active focus on the root item.)
    QQuickItem *stageScope = nullptr;
    for (QQuickItem *p = window->activeFocusItem(); p && p != window->contentItem(); p = p->parentItem()) {
        if (p->isFocusScope())
            stageScope = p;
    }
    if (stageScope)
        stageScope->setFocus(false);
    check(window->activeFocusItem() == window->contentItem() && waitFor(focusInScreen),
          "the keyboard focus left on the root item goes back to the screen");
    // Esc: what the view does not need ends it (a selected block first, if any).
    for (int i = 0; i < 3 && settings->focusMode(); ++i)
        sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return !settings->focusMode() && named(u"shellTopBar"_s) != nullptr; }),
          "Esc leaves focus mode and the top bar is back");
    check(app->currentView() == u"page", "leaving focus mode stays on the page");
    // The corner button; the Back key (phones) — both end focus mode, nothing else happens.
    settings->setFocusMode(true);
    QQuickItem *exit = nullptr;
    check(waitFor([&] { return (exit = named(u"focusModeExit"_s)) != nullptr; }),
          "focus mode's corner button is shown");
    if (exit)
        tapOrClick(window, pointIn(exit), touch);
    check(waitFor([&] { return !settings->focusMode(); }), "the corner button leaves focus mode");
    settings->setFocusMode(true);
    settle(100);
    check(sendKey(window, Qt::Key_Back) && waitFor([&] { return !settings->focusMode(); })
                  && app->currentView() == u"page",
          "the Back key leaves focus mode first and stays on the page");
    // Not on other views: the setting stays, their bars show.
    settings->setFocusMode(true);
    app->navigate({{u"view"_s, u"tasks"_s}});
    check(waitFor([&] { return named(u"shellTopBar"_s) != nullptr; }), "other views keep their bars in focus mode");
    settings->setFocusMode(false);
    app->back();
    check(waitFor([&] { return app->currentView() == u"page" && (editor = named(u"pageEditor"_s)) != nullptr; }),
          "back on the page");

    // ---- The word count in the status bar (wide windows) follows the typing, after a pause; the
    //      edited block is there too; the caret's line stays in the middle with typewriter
    //      scrolling.
    if (!touch && editor) {
        controller = editor->property("controller").value<QObject *>();
        QQuickItem *footer = nullptr;
        check(waitFor([&] {
                  footer = named(u"statusBarWords"_s);
                  return footer && footer->property("text").toString().contains(u"360"_s);
              }),
              "the status bar shows the page's word count");
        settings->setTypewriterScrolling(true);
        const int last = 59;
        uidriver::callQml(editor, "startEditing", {QVariant(last), QVariant(-1)});
        QQuickItem *edit = nullptr;
        check(waitFor([&] {
                  edit = editor->property("activeEditor").value<QQuickItem *>();
                  return edit && edit->hasActiveFocus();
              }),
              "the last block is being edited");
        if (edit) {
            typeChars(window, u" dwa trzy"_s);
            QQuickItem *list = editor->property("listView").value<QQuickItem *>();
            const auto caretOffset = [&] {
                const QRectF caret = edit->property("cursorRectangle").toRectF();
                const QPointF at = edit->mapToItem(list, caret.center());
                const qreal middle = (list->height() - list->property("bottomMargin").toReal()) / 2;
                return qAbs(at.y() - middle);
            };
            const qreal lineHeight = editor->property("lineHeight").toReal();
            check(list && waitFor([&] { return caretOffset() <= lineHeight; }),
                  "typewriter scrolling keeps the caret's line in the middle of the view");
            check(waitFor(
                          [&] {
                              footer = named(u"statusBarWords"_s);
                              return footer && footer->property("text").toString().contains(u"362"_s);
                          },
                          5000),
                  "the word count follows what is typed (after a pause)");
            QQuickItem *position = named(u"statusBarPosition"_s);
            check(position && position->property("text").toString().contains(u"60"_s),
                  "the status bar shows the edited block");
            sendKey(window, Qt::Key_Escape);
            sendKey(window, Qt::Key_Escape);
        }
        settings->setTypewriterScrolling(false);
    }

    // ---- A custom shortcut, recorded in Settings → Keyboard shortcuts.
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"shortcuts"_s}});
    QQuickItem *change = nullptr;
    check(waitFor([&] { return (change = named(u"shortcutChange_journal.today"_s)) != nullptr; }, 5000),
          "the shortcuts' settings list today's journal");
    if (change) {
        settle(300);
        uidriver::scrollIntoView(window, change);
        settle(100);
        tapOrClick(window, pointIn(change), touch);
        check(waitFor([&] {
                  const QQuickItem *focus = window->activeFocusItem();
                  return focus && focus->objectName() == u"shortcutRecorder";
              }),
              "“Zmień” waits for the new shortcut");
        // Another command's shortcut (the palette's Ctrl+K): refused with the reason, nothing opens.
        sendKey(window, Qt::Key_K, Qt::ControlModifier);
        QQuickItem *message = nullptr;
        check(waitFor([&] {
                  message = named(u"shortcutMessage"_s);
                  return message && message->property("text").toString().contains(shortcuts->title(u"palette"_s))
                         && named(u"shortcutTakeOver"_s) != nullptr;
              }),
              "another command's shortcut is refused, saying whose it is");
        check(shortcuts->sequence(u"journal.today"_s) == u"Ctrl+J" && shortcuts->sequence(u"palette"_s) == u"Ctrl+K",
              "the refused shortcut changes nothing");
        // A key the editor uses: refused too.
        sendKey(window, Qt::Key_C, Qt::ControlModifier);
        check(waitFor([&] {
                  message = named(u"shortcutMessage"_s);
                  return message && message->property("text").toString().contains(u"Ctrl+C"_s);
              }),
              "the editor's own keys cannot be a command's shortcut");
        sendKey(window, Qt::Key_J, Qt::ControlModifier | Qt::AltModifier);
        check(waitFor([&] { return shortcuts->sequence(u"journal.today"_s) == u"Ctrl+Alt+J"; }),
              "Ctrl+Alt+J becomes today's journal's shortcut");
        check(settings->shortcutOverrides().value(u"journal.today"_s).toString() == u"Ctrl+Alt+J",
              "the custom shortcut is kept as this device's setting");
        QString paletteShortcut;
        const QVariantList commands = app->commands()->commands();
        for (const QVariant &v : commands) {
            if (v.toMap().value(u"id"_s).toString() == u"journal.today")
                paletteShortcut = v.toMap().value(u"shortcut"_s).toString();
        }
        check(paletteShortcut == u"Ctrl+Alt+J", "the palette shows the custom shortcut");
        // The keys: the new one opens today's journal, the old one no longer does.
        app->navigate({{u"view"_s, u"tasks"_s}});
        settle(300);
        press(Qt::Key_J, Qt::ControlModifier);
        check(app->currentView() == u"tasks", "the old shortcut no longer opens today's journal");
        press(Qt::Key_J, Qt::ControlModifier | Qt::AltModifier);
        check(waitFor([&] { return app->currentView() == u"journals" || app->currentView() == u"journal"; }),
              "the new shortcut opens today's journal");
        // Back to the default from its row.
        app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"shortcuts"_s}});
        QQuickItem *reset = nullptr;
        check(waitFor([&] { return (reset = named(u"shortcutReset_journal.today"_s)) != nullptr; }, 5000),
              "a custom shortcut can be restored to its default");
        if (reset) {
            settle(300);
            uidriver::scrollIntoView(window, reset);
            settle(100);
            tapOrClick(window, pointIn(reset), touch);
        }
        check(waitFor([&] { return shortcuts->sequence(u"journal.today"_s) == u"Ctrl+J"; })
                      && !shortcuts->isCustom(u"journal.today"_s),
              "“Przywróć” gives today's journal Ctrl+J again");
    }
    shortcuts->resetAll();
    ws->deletePage(note);
    app->goHome();
    settle(300);
}

/// A page's icon and cover (docs/UI.md "Page icon and cover"): the page menu's "Add icon…"
/// opens the icon dialog, an emoji picked there is written into the page's properties (that line
/// only) and shown before the title and in the sidebar's tree; "Add cover…" takes a picture of
/// the notebook for a band at the top of the page; both removed from their dialogs, the file as it
/// was.
void checkPageLook(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const auto named = [&](const QString &name) { return shownNamed(window->contentItem(), name); };
    const QString page = u"Wygląd strony próba.md"_s;
    const QString text = u"---\ntags: [próba]\n---\n- Zażółć gęślą jaźń\n"_s;
    ws->writeFile(page, text);
    QImage picture(64, 32, QImage::Format_RGB32);
    picture.fill(Qt::darkCyan);
    const QString cover = ws->createAttachment(u"assets/Wygląd okładka.png"_s, pngBytes(picture));
    check(!cover.isEmpty(), "a picture for the cover is in the notebook");
    app->openPage(page);
    const auto openMenu = [&]() {
        QQuickItem *menuButton = nullptr;
        waitFor(
                [&] {
                    QQuickItem *header = findShown(window->contentItem(), [&](QQuickItem *item) {
                        return isA(item, "ContentPageHeader") && item->property("path").toString() == page;
                    });
                    menuButton = header ? header->property("menuAnchor").value<QQuickItem *>() : nullptr;
                    return menuButton && menuButton->isVisible();
                },
                3000);
        if (menuButton)
            tapOrClick(window, pointIn(menuButton), touch);
    };
    // The child of `parent` whose property `property` is `value` (nullptr for none).
    const auto childWhere = [](QQuickItem *parent, const char *property, const QString &value) -> QQuickItem * {
        const QList<QQuickItem *> children = parent->childItems();
        const auto it = std::ranges::find_if(
                children, [&](const QQuickItem *child) { return child->property(property).toString() == value; });
        return it == children.cend() ? nullptr : *it;
    };
    const auto menuItem = [&](const QString &name, const char *what) {
        QQuickItem *item = nullptr;
        check(waitFor([&] { return (item = named(name)) != nullptr; }), what);
        if (item)
            tapOrClick(window, pointIn(item), touch);
        return item != nullptr;
    };
    settle(400); // the view fades in
    openMenu();
    if (menuItem(u"pageMenuIcon"_s, "the page menu offers “Dodaj ikonę…”")) {
        QQuickItem *emojis = nullptr;
        check(waitFor([&] { return (emojis = named(u"pageIconEmojis"_s)) != nullptr; }, 3000),
              "“Dodaj ikonę…” opens the icon dialog with its emoji");
        settle(300); // the dialog opens
        QQuickItem *first = emojis ? childWhere(emojis, "emoji", u"📝"_s) : nullptr;
        // The choice draws its emoji (an icon that compiled to undefined left the grid blank).
        const auto *firstIcon = first ? first->property("contentItem").value<QQuickItem *>() : nullptr;
        check(firstIcon && firstIcon->property("emoji").toBool()
                      && firstIcon->property("_name").toString() == u"📝"_s,
              "the dialog's emoji are drawn (BPageIcon of 📝)");
        if (first)
            tapOrClick(window, pointIn(first), touch);
        check(first
                      && waitFor(
                              [&] {
                                  return ws->readFile(page)
                                         == u"---\ntags: [próba]\nicon: 📝\n---\n- Zażółć gęślą jaźń\n"_s;
                              },
                              5000),
              "a picked emoji is written as the page's `icon`, nothing else changes");
        check(waitFor([&] { return named(u"pageIconEmojis"_s) == nullptr; }, 3000), "the icon dialog closes");
        settle(400);
        check(waitFor([&] { return named(u"pageIconButton"_s) != nullptr; }, 3000), "the icon stands before the title");
        check(waitFor([&] { return ws->pageIconOf(page).value(u"name"_s).toString() == u"📝"_s; }, 3000),
              "the lists have it (Workspace.pageIconOf)");
        if (!touch) {
            check(waitFor(
                          [&] {
                              return findShown(window->contentItem(),
                                               [&](QQuickItem *item) {
                                                   return item->objectName() == u"treeRow"
                                                          && item->property("path").toString() == page
                                                          && item->property("iconEmoji").toString() == u"📝"_s;
                                               })
                                     != nullptr;
                          },
                          3000),
                  "the sidebar's tree shows the page's emoji");
        }
    }
    closeMenus(window);
    openMenu();
    if (menuItem(u"pageMenuCover"_s, "the page menu offers “Dodaj okładkę…”")) {
        QQuickItem *pictures = nullptr;
        QQuickItem *tile = nullptr;
        check(waitFor(
                      [&] {
                          pictures = named(u"pageCoverPictures"_s);
                          tile = pictures ? childWhere(pictures, "path", cover) : nullptr;
                          return tile != nullptr;
                      },
                      3000),
              "the cover dialog shows the notebook's picture");
        settle(300);
        if (tile)
            tapOrClick(window, pointIn(tile), touch);
        check(waitFor(
                      [&] {
                          const QString now = ws->readFile(page);
                          return now.contains(u"\nbanner: \"![["_s) && now.contains(u"Wygląd okładka.png]]\"\n"_s);
                      },
                      5000),
              "the picture is written as the page's `banner`");
        QQuickItem *band = nullptr;
        check(waitFor(
                      [&] {
                          band = named(u"pageCover"_s);
                          QQuickItem *image = band ? shownNamed(band, u"pageCoverImage"_s) : nullptr;
                          return image && image->property("status").toInt() == 1; // Image.Ready
                      },
                      5000),
              "the cover is a band at the top of the page");
        waitFor([&] { return named(u"pageCoverPictures"_s) == nullptr; }, 3000);
        settle(400);
    }
    closeMenus(window);
    // Both removed from their dialogs: the file as it was.
    openMenu();
    if (menuItem(u"pageMenuIcon"_s, "“Zmień ikonę…”")) {
        QQuickItem *remove = nullptr;
        check(waitFor([&] { return (remove = named(u"pageIconRemove"_s)) != nullptr; }, 3000), "“Usuń ikonę”");
        settle(300);
        if (remove)
            tapOrClick(window, pointIn(remove), touch);
        check(waitFor([&] { return named(u"pageIconEmojis"_s) == nullptr; }, 3000), "the icon dialog closes");
        settle(400); // its exit transition (the modal overlay) is over
    }
    closeMenus(window);
    openMenu();
    if (menuItem(u"pageMenuCover"_s, "“Zmień okładkę…”")) {
        QQuickItem *remove = nullptr;
        check(waitFor([&] { return (remove = named(u"pageCoverRemove"_s)) != nullptr; }, 3000), "“Usuń okładkę”");
        settle(300);
        if (remove)
            tapOrClick(window, pointIn(remove), touch);
        waitFor([&] { return named(u"pageCoverPictures"_s) == nullptr; }, 3000);
        settle(400);
    }
    check(waitFor([&] { return ws->readFile(page) == text; }, 5000),
          "removing the icon and the cover leaves the file as it was");
    closeMenus(window);
    app->goHome();
    settle(300);
    ws->deletePage(page);
    ws->deletePage(cover);
}

/// "Clean up": what nothing refers to is listed with nothing ticked, a tap ticks it, "Open" and
/// Back keep the ticks, only what is shown and ticked goes to the trash, and the toast's Undo still
/// works after leaving the view.
void checkCleanup(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    const QString note = u"Sprzątanie stara notatka.md"_s;
    const QString picture = u"assets/Sprzątanie żółw.png"_s;
    const QString linkedPicture = u"assets/Sprzątanie w użyciu.png"_s;
    const auto offered = [ws](const QString &path) {
        const QVariantList files = ws->unreferencedFiles();
        return std::ranges::any_of(files,
                                   [&](const QVariant &f) { return f.toMap().value(u"path"_s).toString() == path; });
    };
    ws->writeFile(note, u"- [ ] zadanie do zrobienia\n"_s);
    ws->writeFile(u"Sprzątanie z obrazem.md"_s, u"- ![[Sprzątanie w użyciu.png]]\n"_s);
    ws->createAttachment(picture, "png");
    ws->createAttachment(linkedPicture, "png");
    check(waitFor([&] { return offered(note) && offered(picture); }), "files nothing refers to are offered");
    check(!offered(linkedPicture), "an embedded picture is not offered");

    app->navigate({ { u"view"_s, u"cleanup"_s } });
    QQuickItem *list = nullptr;
    QQuickItem *view = nullptr;
    const auto tickedCount = [&] {
        return view ? view->property("shownTicked").toList().size() : -1;
    };
    check(waitFor([&] {
              list = shownNamed(window->contentItem(), u"cleanupList"_s);
              return list != nullptr && list->property("count").toInt() > 1;
          }),
          "the cleanup view lists the files");
    view = enclosingOfType(list, "CleanupView");
    check(view && tickedCount() == 0, "nothing is ticked at first");
    QQuickItem *trashButton = shownNamed(window->contentItem(), u"cleanupTrash"_s);
    check(trashButton && !trashButton->isEnabled(), "with nothing ticked nothing can be moved to the trash");

    // The row of `title`, scrolled into the list's view: the list makes it with its next layout,
    // waited for (a fixed pause was too short under the sanitizers, ~25x slower).
    const auto rowOf = [&](const QString &title) -> QQuickItem * {
        QQuickItem *row = nullptr;
        waitFor([&] {
            const QVariantList shownFiles = view ? view->property("shown").toList() : QVariantList();
            for (int i = 0; i < shownFiles.size(); ++i) {
                if (shownFiles[i].toMap().value(u"title"_s).toString() == title)
                    QMetaObject::invokeMethod(list, "positionViewAtIndex", i, 4 /* ListView.Contain */);
            }
            row = findShown(list, [&](QQuickItem *item) {
                return isA(item, "BListItem") && item->property("text").toString() == title;
            });
            return row != nullptr;
        });
        return row;
    };
    QQuickItem *noteRow = rowOf(u"Sprzątanie stara notatka"_s);
    QQuickItem *pictureRow = rowOf(u"Sprzątanie żółw.png"_s);
    check(noteRow && pictureRow, "both rows are in the list");
    if (!noteRow || !pictureRow || !view)
        return;
    check(noteRow->property("subtitle").toString().contains(u'1'), "the note's row says it holds an open task");
    tapOrClick(window, pointIn(pictureRow), touch);
    check(waitFor([&] { return tickedCount() == 1; }), "a tap on a row ticks it");
    tapOrClick(window, pointIn(rowOf(u"Sprzątanie stara notatka"_s)), touch);
    check(waitFor([&] { return tickedCount() == 2; }), "a second row is ticked too");

    // The row's button opens the file; Back returns with the ticks.
    noteRow = rowOf(u"Sprzątanie stara notatka"_s);
    QQuickItem *openButton = noteRow ? findShown(noteRow, [](QQuickItem *item) { return isA(item, "BIconButton"); }) : nullptr;
    check(openButton != nullptr, "the row has an open button");
    if (openButton)
        tapOrClick(window, pointIn(openButton), touch);
    check(waitFor([&] { return app->currentView() == u"page" && app->currentRoute().value(u"path"_s).toString() == note; }),
          "the row's button opens the file");
    app->back();
    view = nullptr;
    check(waitFor([&] {
              list = shownNamed(window->contentItem(), u"cleanupList"_s);
              view = enclosingOfType(list, "CleanupView");
              return view && tickedCount() == 2;
          }),
          "Back returns with the ticks kept");

    // Some ticked: "Select all" ticks all that is shown; pressed again it unticks them.
    QQuickItem *tickAll = shownNamed(window->contentItem(), u"cleanupTickAll"_s);
    const qsizetype all = view->property("shown").toList().size();
    check(tickAll && all > 2, "the view offers to tick everything shown");
    if (tickAll) {
        tapOrClick(window, pointIn(tickAll, 0.1), touch);
        check(waitFor([&] { return tickedCount() == all; }), "“Select all” from some ticked ticks every file shown");
        settle(500); // no double click
        tapOrClick(window, pointIn(tickAll, 0.1), touch);
        check(waitFor([&] { return tickedCount() == 0; }), "pressed again it unticks them");
        settle(500);
        tapOrClick(window, pointIn(rowOf(u"Sprzątanie stara notatka"_s)), touch);
        settle(500);
        tapOrClick(window, pointIn(rowOf(u"Sprzątanie żółw.png"_s)), touch);
        check(waitFor([&] { return tickedCount() == 2; }), "rows are ticked again");
    }

    // Only what is shown goes: attachments only, the note stays although ticked.
    settle(200); // the view made anew by Back lays out its segments
    QQuickItem *kind = shownNamed(window->contentItem(), u"cleanupKind"_s);
    check(kind != nullptr, "the kind filter is shown");
    const QString attachments = QCoreApplication::translate("CleanupView", "Attachments (%1)").section(u'(', 0, 0);
    QQuickItem *attachmentsTab = kind ? findShown(kind, [&](QQuickItem *item) {
        return item->property("text").toString().startsWith(attachments);
    }) : nullptr;
    check(attachmentsTab != nullptr, "the filter has a segment for attachments");
    if (attachmentsTab)
        tapOrClick(window, pointIn(attachmentsTab), touch);
    check(waitFor([&] { return view->property("kind").toString() == u"attachments" && tickedCount() == 1; }),
          "the filter shows attachments; a ticked note is not counted");
    trashButton = shownNamed(window->contentItem(), u"cleanupTrash"_s);
    check(trashButton && trashButton->isEnabled(), "something ticked can go to the trash");
    if (trashButton)
        tapOrClick(window, pointIn(trashButton), touch);
    const QString accept = QCoreApplication::translate("CleanupView", "Move to trash");
    QQuickItem *acceptButton = nullptr;
    check(waitFor([&] {
              QQuickItem *overlay = window->contentItem();
              acceptButton = findShown(overlay, [&](QQuickItem *item) {
                  return isA(item, "BButton") && item != trashButton && item->property("text").toString() == accept;
              });
              return acceptButton != nullptr;
          }),
          "the confirmation asks first");
    check(ws->exists(picture), "nothing is moved before the confirmation");
    settle(250);
    if (acceptButton)
        tapOrClick(window, pointIn(acceptButton), touch);
    check(waitFor([&] { return !ws->exists(picture); }), "the confirmed picture is in the trash");
    check(ws->exists(note), "the note filtered out stays");
    check(waitFor([&] { return !offered(picture); }), "the list no longer has the picture");

    // Undo from another view: the toast outlives the cleanup view.
    QQuickItem *undo = nullptr;
    check(waitFor([&] {
              undo = shownNamed(window->contentItem(), u"toastAction"_s);
              return undo != nullptr;
          }),
          "the toast offers Undo");
    app->navigate({ { u"view"_s, u"trash"_s } });
    check(tapToastAction(window, app, u"trash"_s, touch) && waitFor([&] { return ws->exists(picture); }),
          "Undo restores the file after leaving the view");

    // Leave the sample notebook as it was for the checks after this one.
    for (const QString &path : { note, picture, linkedPicture, u"Sprzątanie z obrazem.md"_s })
        ws->deleteForever(ws->deletePage(path));
    closeMenus(window);
    app->goHome();
}

/// The sync center's conflicts: on a narrow window (the phone run) a conflict opened from the list
/// goes through the route, so Back returns to the list, not out of the sync center — also when
/// Conflicts was reached by the overview's "Merge" from a route with another tab —, and "Keep mine"
/// goes back to the list too. On a wide window the list stays beside the resolver (no route).
void checkSyncConflicts(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = QCoreApplication::arguments().contains(u"--touch"_s);
    Workspace *ws = app->workspace();
    WorkspaceSync *sync = ws->sync();
    const QString note = u"Zakupy na weekend.md"_s;
    const QString copy = u"Zakupy na weekend.sync-conflict-20261013-184500-LAPTOP7.md"_s;
    ws->writeFile(note, u"- mleko\n- chleb żytni\n"_s);
    ws->writeFile(copy, u"- mleko\n- chleb\n- ser żółty\n"_s);
    check(sync && waitFor([&] { return sync->conflictCopies().contains(copy); }, 5000),
          "a conflict copy waits in the sync center");
    if (!sync)
        return;
    const auto view = [app] { return app->currentView(); };
    const auto routeCopy = [app] { return app->currentRoute().value(u"copy"_s).toString(); };
    const auto shownType = [window](const char *type) {
        return findShown(window->contentItem(), [type](QQuickItem *item) { return isA(item, type); });
    };
    // A button shown with this text (maybe below the fold of a phone's page), and a press on it.
    const auto shownButton = [window](const QString &text) {
        return uidriver::topmost(window, [&text](QQuickItem *item) {
            return isA(item, "BButton") && item->property("text").toString() == text;
        });
    };
    const auto press = [&](QQuickItem *item) {
        uidriver::scrollIntoView(window, item);
        tapOrClick(window, pointIn(item), touch);
    };
    // A conflict's row in the list.
    const auto conflictRow = [&]() -> QQuickItem * {
        QQuickItem *list = shownType("SyncConflictList");
        return list ? findShown(list, [](QQuickItem *item) { return isA(item, "BListItem"); }) : nullptr;
    };
    const bool narrow = [&] {
        app->navigate({{u"view"_s, u"sync"_s}, {u"tab"_s, u"nextcloud"_s}});
        settle(300);
        app->navigate({{u"view"_s, u"sync"_s}, {u"tab"_s, u"overview"_s}});
        settle(400);
        QQuickItem *syncView = shownType("SyncView");
        return syncView && syncView->width() < 900;
    }();
    // The overview's "Merge" chooses the Conflicts tab here, not in the route.
    QQuickItem *merge = nullptr;
    check(waitFor([&] { return (merge = shownButton(QCoreApplication::translate("SyncView", "Merge"))) != nullptr; }),
          "the sync center's overview offers to merge the conflict");
    if (merge)
        press(merge);
    QQuickItem *row = nullptr;
    check(waitFor([&] { return (row = conflictRow()) != nullptr; }), "“Merge” shows the list of conflicts");
    if (row)
        tapOrClick(window, pointIn(row), touch);
    check(waitFor([&] { return shownType("SyncConflictResolver") != nullptr; }), "a tap on a conflict opens it");
    if (narrow) {
        check(routeCopy() == copy && conflictRow() == nullptr,
              "on a narrow window the conflict opens through the route, in place of the list");
        sendKey(window, Qt::Key_Back);
        check(waitFor([&] { return view() == u"sync" && routeCopy().isEmpty() && conflictRow() != nullptr; })
                      && shownType("SyncConflictResolver") == nullptr,
              "Back from a conflict returns to the list, in the sync center");
        if ((row = conflictRow()))
            tapOrClick(window, pointIn(row), touch);
        waitFor([&] { return routeCopy() == copy; });
    } else {
        check(routeCopy().isEmpty() && conflictRow() != nullptr, "on a wide window the list stays beside the conflict");
    }
    // "Keep mine": the copy goes to the trash; a narrow window goes back to the list.
    QQuickItem *keep = nullptr;
    check(waitFor([&] {
              return (keep = shownButton(QCoreApplication::translate("SyncConflictResolver", "Keep mine"))) != nullptr;
          }),
          "the conflict offers “Keep mine”");
    if (keep)
        press(keep);
    check(waitFor([&] { return !sync->conflictCopies().contains(copy); }) && waitFor([&] {
              return view() == u"sync" && routeCopy().isEmpty() && shownType("SyncConflictResolver") == nullptr;
          }),
          "a resolved conflict leaves the resolver for the list, in the sync center");

    // The notebook as it was.
    const QVariantList trash = ws->trashItems();
    for (const QVariant &item : trash) {
        const QVariantMap entry = item.toMap();
        if (entry.value(u"original"_s).toString() == copy)
            ws->deleteForever(entry.value(u"trashPath"_s).toString());
    }
    ws->deleteForever(ws->deletePage(note));
    app->goHome();
}

/// Is this the phone run (`--touch`)? Taps are real touches then, clicks otherwise.
bool touchRun()
{
    return QCoreApplication::arguments().contains(u"--touch"_s);
}

/// The shell (AppShell) item, if shown.
QQuickItem *appShell(QQuickWindow *window)
{
    return findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "AppShell"); });
}

/// The first shown BButton under `root` (nullptr for none) whose text is `text`.
QQuickItem *findButton(QQuickItem *root, const QString &text)
{
    return !root ? nullptr : findShown(root, [&text](QQuickItem *item) {
        return isA(item, "BButton") && item->property("text").toString() == text;
    });
}

/// The items called `name` under `root` (the visual tree, in its order) that are shown().
QList<QQuickItem *> shownItemsNamed(QQuickItem *root, const QString &name)
{
    QList<QQuickItem *> out;
    const QList<QQuickItem *> items = uidriver::allItems(root);
    for (QQuickItem *item : items) {
        if (item->objectName() == name && shown(item))
            out.append(item);
    }
    return out;
}

/// The last item called `name` in the visual tree under `root`, shown or not (nullptr for none).
QQuickItem *lastNamed(QQuickItem *root, const QString &name)
{
    QQuickItem *found = nullptr;
    const QList<QQuickItem *> items = uidriver::allItems(root);
    for (QQuickItem *item : items) {
        if (item->objectName() == name)
            found = item;
    }
    return found;
}

/// Ask for the window's activation and wait (briefly) for it.
void activateWindow(QQuickWindow *window)
{
    window->requestActivate();
    waitFor([window] { return window->isActive(); }, 2000);
}

/// Clear the toasts on screen (one with an action stays 7 s over the bottom rows of the views
/// checked next).
void clearToasts(QQuickWindow *window)
{
    if (QObject *toasts = window->findChild<QObject *>(u"toastHost"_s))
        QMetaObject::invokeMethod(toasts, "clear");
}

/// `bytes` written to the file `path` (true when all of them are).
bool writeBytes(const QString &path, const QByteArray &bytes)
{
    QFile file(path);
    return file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size();
}

/// The bytes of the file `path` (empty when it cannot be read).
QByteArray fileBytes(const QString &path)
{
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray();
}

/// The index of the first line of `text` that starts with `prefix` (-1 for none).
qsizetype firstLineStarting(const QString &text, const QString &prefix)
{
    const QStringList lines = text.split(u'\n');
    const auto it = std::ranges::find_if(lines, [&prefix](const QString &line) { return line.startsWith(prefix); });
    return it == lines.cend() ? -1 : it - lines.cbegin();
}

/// "Backups": the settings' section with real input: a backup made with its button, the row of
/// the list, "Restore" through the confirmation with its counts, the note back; "Delete" asks first.
void checkBackups(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = touchRun();
    Workspace *ws = app->workspace();
    WorkspaceBackups *backups = ws->backups();
    const QString note = u"Kopia żółwia.md"_s;
    ws->writeFile(note, u"- z kopii\n"_s);

    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"backups"_s}});
    // The section may lie below the fold of the narrow layout's one column: brought into view.
    const auto reveal = [&](QQuickItem *item) {
        if (!item)
            return;
        for (QQuickItem *up = item->parentItem(); up; up = up->parentItem()) {
            if (!up->inherits("QQuickFlickable"))
                continue;
            const qreal y = item->mapToItem(up->property("contentItem").value<QQuickItem *>(), QPointF(0, 0)).y();
            const qreal maxY = std::max<qreal>(0, up->property("contentHeight").toReal() - up->height());
            up->setProperty("contentY", std::clamp<qreal>(y - up->height() / 3, 0, maxY));
            break;
        }
        settle(100);
    };
    QQuickItem *create = nullptr;
    check(waitFor([&] {
              create = shownNamed(window->contentItem(), u"backupsCreateNow"_s);
              return create != nullptr;
          }),
          "the settings show the backups' section");
    if (!create)
        return;
    const qsizetype before = backups->backups().size();
    reveal(create);
    settle(1200); // the narrow layout's own scroll to the route's section has ended
    reveal(create);
    tapOrClick(window, pointIn(create), touch);
    check(waitFor([&] { return backups->backups().size() == before + 1 && !backups->running(); }),
          "“Create a backup now” adds a backup to the list");
    check(backups->status() == u"ok", "the status says it worked");
    const QString original = backups->backups().isEmpty()
            ? QString()
            : backups->backups().first().toMap().value(u"name"_s).toString();

    QQuickItem *row = nullptr;
    check(waitFor([&] {
              row = shownNamed(window->contentItem(), u"backupRow"_s);
              return row != nullptr;
          }),
          "the backup has a row");
    QQuickItem *restore = row ? findShownNamed(row, u"backupRestore"_s) : nullptr;
    check(restore != nullptr, "the row has “Restore”");
    if (!restore)
        return;

    ws->writeFile(note, u"- zmieniona po kopii\n"_s);
    ws->writeFile(u"Kopia nowa.md"_s, u"- po kopii\n"_s);
    reveal(restore);
    tapOrClick(window, pointIn(restore), touch);
    const QString accept = QCoreApplication::translate("ShellBackupSettings", "Restore");
    QQuickItem *acceptButton = nullptr;
    check(waitFor([&] { return (acceptButton = findButton(window->contentItem(), accept)) != nullptr; }),
          "a restore asks first, with its counts");
    check(ws->readFile(note) == u"- zmieniona po kopii\n", "nothing is restored before the confirmation");
    settle(250);
    if (acceptButton)
        tapOrClick(window, pointIn(acceptButton), touch);
    check(waitFor([&] { return ws->readFile(note) == u"- z kopii\n" && !backups->running(); }),
          "the confirmed restore brings the note back");
    check(!ws->exists(u"Kopia nowa.md"_s), "what the backup does not hold goes to the trash");
    check(waitFor([&] { return backups->backups().size() >= before + 2; }), "a safety backup was made first");
    closeMenus(window);

    // "Restore from a file…": the section offers it (its picker is the system's own dialog, left
    // alone here); a backup handed over by file — as the picker would — goes through the same
    // confirmation and brings the note back.
    settle(300);
    QQuickItem *fromFile = shownNamed(window->contentItem(), u"backupsRestoreFromFile"_s);
    check(fromFile != nullptr && fromFile->isEnabled(), "the section has “Restore from a file…”");
    if (fromFile && !original.isEmpty()) {
        QTemporaryDir picked;
        const QString copy = picked.filePath(u"Moja kopia — żółw.zip"_s);
        check(picked.isValid() && QFile::copy(QDir(backups->folder()).filePath(original), copy),
              "a backup copied out of the list");
        ws->writeFile(note, u"- znów zmieniona\n"_s);
        ws->writeFile(u"Kopia druga.md"_s, u"- po kopii\n"_s);
        check(backups->prepareRestoreFromFile(QUrl::fromLocalFile(copy)), "a picked backup starts its check");
        QQuickItem *fileAccept = nullptr;
        check(waitFor([&] { return (fileAccept = findButton(window->contentItem(), accept)) != nullptr; }),
              "a picked backup asks first, with its counts");
        check(ws->readFile(note) == u"- znów zmieniona\n", "nothing is restored before the confirmation");
        settle(250);
        if (fileAccept)
            tapOrClick(window, pointIn(fileAccept), touch);
        check(waitFor([&] { return ws->readFile(note) == u"- z kopii\n" && !backups->running(); }),
              "the confirmed restore from a file brings the note back");
        check(!ws->exists(u"Kopia druga.md"_s), "what the picked backup does not hold goes to the trash");
        check(QFileInfo::exists(copy), "the picked file is left where it was");
        closeMenus(window);
    }

    // Delete asks first too.
    settle(300);
    const qsizetype listed = backups->backups().size();
    row = shownNamed(window->contentItem(), u"backupRow"_s);
    QQuickItem *remove = row ? findShownNamed(row, u"backupDelete"_s) : nullptr;
    check(remove != nullptr, "the row has “Delete”");
    if (remove) {
        reveal(remove);
        tapOrClick(window, pointIn(remove), touch);
        const QString confirm = QCoreApplication::translate("ShellBackupSettings", "Delete");
        QQuickItem *confirmButton = nullptr;
        check(waitFor([&] { return (confirmButton = findButton(window->contentItem(), confirm)) != nullptr; }),
              "deleting a backup asks first");
        check(backups->backups().size() == listed, "nothing is deleted before the confirmation");
        settle(250);
        if (confirmButton)
            tapOrClick(window, pointIn(confirmButton), touch);
        check(waitFor([&] { return backups->backups().size() == listed - 1; }), "the confirmed backup is deleted");
    }

    // Leave the sample notebook as it was for the checks after this one.
    ws->deleteForever(ws->deletePage(note));
    closeMenus(window);
    app->goHome();
}

/// "Share → Brulion" (docs/UI.md "Share"): the share dialog with real input — a shared text goes
/// to today's journal as one block, a shared .md file becomes a new page with its bytes kept (its
/// copy removed), a file opened with Brulion from outside the notebook is saved as a page and left
/// where it was; Escape drops a share and writes nothing.
void checkShare(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = touchRun();
    // The dialog is made with the first share (docs/PERFORMANCE.md "L10"): looked up from then on.
    QObject *dialog = window->findChild<QObject *>(u"shellShare"_s);
    Workspace *ws = app->workspace();
    const QString today = ws->journalPath(app->today(0));
    const QString journal = ws->readFile(today);
    const QString saveText = QCoreApplication::translate("ShellShareDialog", "Save");
    const auto save = [&] {
        // The dialog's own "Save" (its footer): a view behind it may have a button of that name.
        QQuickItem *button =
                dialog ? findButton(qvariant_cast<QQuickItem *>(dialog->property("footer")), saveText) : nullptr;
        if (!button || !button->isEnabled())
            return false;
        tapOrClick(window, pointIn(button), touch);
        return true;
    };
    const auto opened = [&] {
        return waitFor([&] {
            if (!dialog)
                dialog = window->findChild<QObject *>(u"shellShare"_s);
            return dialog && dialog->property("opened").toBool();
        });
    };
    const auto closed = [&] { return waitFor([&] { return dialog && !dialog->property("visible").toBool(); }); };

    // Text (a browser's page): the journal, as one block, without date parsing.
    app->receiveShare({{u"subject"_s, u"Przepis na żurek jutro"_s}, {u"text"_s, u"https://kuchnia.pl/żurek"_s}});
    check(opened(), "a share opens the share dialog");
    check(save() && closed(), "“Zapisz” saves the shared text and closes the dialog");
    const bool block = waitFor(
            [&] { return ws->readFile(today).endsWith(u"- [Przepis na żurek jutro](https://kuchnia.pl/żurek)\n"_s); });
    if (!block)
        std::fprintf(stderr, "selftest: today's journal (%s) ends with: %s\n", qPrintable(today),
                     qPrintable(ws->readFile(today).right(200)));
    // (The sample journal has reminders of its own: the block's line itself, exactly, has none.)
    check(block, "the text is a block of today's journal, no reminder");
    if (ws->readFile(today) != journal)
        ws->writeFile(today, journal);

    // A .md file: a new page named after it, its bytes kept, its copy removed.
    const QString dir = app->shareInboxPath() + u"/1792000000000-1"_s;
    const QByteArray bytes = "# Łódź\r\n\r\n- [ ] dworzec\r\n";
    const QString sharedPath = dir + u"/0/Łódź.md"_s;
    QDir().mkpath(dir + u"/0"_s);
    const bool written = writeBytes(sharedPath, bytes);
    app->receiveShare({{u"dir"_s, dir},
                       {u"files"_s, QVariantList{QVariantMap{{u"path"_s, sharedPath}, {u"name"_s, u"Łódź.md"_s}}}}});
    check(written && opened(), "a shared file opens the share dialog");
    QQuickItem *title = shownNamed(window->contentItem(), u"shareTitle"_s);
    check(title && title->property("text").toString() == u"Łódź"_s, "a new page titled after the file is offered");
    check(save() && closed(), "“Zapisz” saves the page");
    const QString page = app->currentRoute().value(u"path"_s).toString();
    check(page.endsWith(u"Łódź.md"_s), "the new page opens");
    check(fileBytes(QDir(ws->rootPath()).filePath(page)) == bytes, "its bytes are the file's (CRLF too)");
    check(!QFileInfo::exists(dir), "the shared file's copy is removed");
    if (page.endsWith(u"Łódź.md"_s))
        ws->deletePage(page);

    // A file opened with Brulion from outside the notebook ("Open with", --open): the
    // dialog says a copy is saved and the file stays; "Save" saves the page, the file is left
    // as it was.
    QTemporaryDir outside;
    const QString openedPath = outside.filePath(u"Przepis na pierogi.md"_s);
    const QByteArray openedBytes = "# Pierogi\r\n\r\n- mąka\r\n- ser\r\n";
    const bool openedWritten = outside.isValid() && writeBytes(openedPath, openedBytes);
    app->receiveShare(
            notebook::sharedContentToJson(notebook::openedFilesShare({openedPath}, QString())).toVariantMap());
    check(openedWritten && opened(), "a file opened with Brulion opens the share dialog");
    const QString openedSubtitle =
            QCoreApplication::translate("ShellShareDialog", "%n file(s) to save in the notebook", "", 1);
    check(dialog && dialog->property("subtitle").toString() == openedSubtitle,
          "its subtitle says the file is saved in the notebook");
    check(shownNamed(window->contentItem(), u"shareCopyHint"_s) != nullptr,
          "the dialog says a copy is saved and the file stays");
    check(save() && closed(), "“Zapisz” saves the opened file as a page");
    const QString openedPage = app->currentRoute().value(u"path"_s).toString();
    check(openedPage.endsWith(u"Przepis na pierogi.md"_s), "the opened file's page opens");
    check(fileBytes(QDir(ws->rootPath()).filePath(openedPage)) == openedBytes, "the page has the file's bytes");
    check(fileBytes(openedPath) == openedBytes, "the opened file stays where it was, unchanged");
    if (openedPage.endsWith(u"Przepis na pierogi.md"_s))
        ws->deletePage(openedPage);

    // Escape drops a share: nothing written.
    app->receiveShare({{u"text"_s, u"Nie zapisuj mnie"_s}});
    check(opened(), "another share opens the dialog");
    sendKey(window, Qt::Key_Escape);
    check(closed() && app->pendingShare().isEmpty() && !ws->readFile(today).contains(u"Nie zapisuj mnie"_s),
          "Escape drops the share and writes nothing");
    app->goHome();
    clearToasts(window);
}

/// The page windows shown (ShellPageWindow, docs/UI.md "Tabs, split view and windows").
QList<QQuickWindow *> pageWindows()
{
    QList<QQuickWindow *> out;
    const QList<QWindow *> windows = QGuiApplication::topLevelWindows();
    for (QWindow *w : windows) {
        auto *quick = qobject_cast<QQuickWindow *>(w);
        if (quick && w->objectName() == u"shellPageWindow" && w->isVisible())
            out.append(quick);
    }
    return out;
}

/// Tabs, the split view and pages in windows of their own (docs/UI.md "Tabs, split view and
/// windows"). Desktops: the shortcuts with real keys (Ctrl+T, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+1 /
/// Ctrl+9, Ctrl+W), each tab's own history, a middle click and a Ctrl+click on a page in the
/// sidebar, a middle click on a link in the editor and the link menu's "Open in new tab", a
/// tab dragged in the bar, a tab keeping where its page was scrolled, only the tabs shown having
/// an editor, the split view (a click focuses a pane; Ctrl+W on its tab closes it) and a page in a
/// window of its own that sees the main window's edits. Phones: no bar, the top bar's tab switcher.
void checkTabs(QQuickWindow *window, AppController *app, const Check &check)
{
    const bool narrow = window->width() < 900;
    const bool touch = touchRun();
    const auto key = [window](int k, Qt::KeyboardModifiers modifiers = Qt::ControlModifier) {
        uidriver::deliverKey(window, {k, modifiers, {}}, uidriver::KeyDelivery::System);
        settle(120);
    };
    const auto named = [window](const QString &name) { return shownNamed(window->contentItem(), name); };
    const auto path = [app] { return app->currentRoute().value(u"path"_s).toString(); };
    const auto pageRoute = [](const QString &p) { return QVariantMap{{u"view"_s, u"page"_s}, {u"path"_s, p}}; };
    // The page controllers (an editor each) of `w` showing `p` — of views on screen: a view the
    // shell replaced waits for its deferred deletion, which never comes while the self-test runs.
    const auto controllers = [](QQuickWindow *w, const QString &p) {
        QList<QObject *> out;
        const QList<QObject *> found = w->findChildren<QObject *>(u"pageController"_s);
        for (QObject *c : found) {
            auto *view = qobject_cast<QQuickItem *>(c->parent());
            if (c->property("path").toString() == p && view && view->window() == w && view->isVisible())
                out.append(c);
        }
        return out;
    };
    const auto loadedIn = [&](QQuickWindow *w, const QString &p) {
        return waitFor([&] {
            const QList<QObject *> found = controllers(w, p);
            return !found.isEmpty() && found.first()->property("loaded").toBool();
        });
    };
    const QString guide = u"Witaj w Brulionie.md"_s;
    const QString renovation = u"Projekty/Remont mieszkania.md"_s;

    // One tab at home to start with.
    app->closeOtherTabs(app->focusedTab());
    app->closeSplit();
    app->goHome();
    settle(200);
    check(app->tabCount() == 1 && !named(u"shellTabBar"_s) && !named(u"topBarTabs"_s),
          "one tab: no tab bar and no tab switcher");

    if (narrow) {
        // ---- Phones: the tab switcher in the top bar.
        app->openPage(guide);
        const int first = app->focusedTab();
        app->openTab(pageRoute(renovation));
        QQuickItem *button = nullptr;
        check(waitFor([&] { return (button = named(u"topBarTabs"_s)) != nullptr; }) && !named(u"shellTabBar"_s),
              "phones: two tabs show the tab switcher in the top bar, no tab bar");
        if (button)
            tapOrClick(window, pointIn(button), touch);
        check(waitFor([&] { return openMenus(window) == 1; }), "the tab switcher opens its menu");
        QList<QQuickItem *> entries;
        waitFor([&] {
            entries = shownItemsNamed(window->contentItem(), u"tabSwitcherEntry"_s);
            return entries.size() == 2;
        });
        check(entries.size() == 2, "the tab switcher lists both tabs");
        if (!entries.isEmpty()) {
            std::ranges::sort(entries, [](QQuickItem *a, QQuickItem *b) {
                return a->mapToScene(QPointF()).y() < b->mapToScene(QPointF()).y();
            });
            // The tab shown checked, as the notebook switcher checks the notebook open.
            check(entries.size() == 2 && !entries.first()->property("checked").toBool()
                          && entries.last()->property("checked").toBool(),
                  "the tab shown is the one checked in the switcher");
            tapOrClick(window, pointIn(entries.first()), touch);
        }
        check(waitFor([&] { return app->focusedTab() == first && path() == guide && openMenus(window) == 0; }),
              "a tap on a tab in the switcher shows it");
        // Each tab its own history: the back key returns within this one.
        app->navigate({{u"view"_s, u"tasks"_s}});
        const bool handled = sendKey(window, Qt::Key_Back);
        check(handled && app->focusedTab() == first && path() == guide,
              "the back key goes back in the tab's own history");
        if ((button = named(u"topBarTabs"_s)))
            tapOrClick(window, pointIn(button), touch);
        QQuickItem *closeOthers = nullptr;
        check(waitFor([&] { return (closeOthers = named(u"tabSwitcherCloseOthers"_s)) != nullptr; }),
              "the tab switcher offers “Zamknij pozostałe karty”");
        if (closeOthers)
            tapOrClick(window, pointIn(closeOthers), touch);
        check(waitFor([&] { return app->tabCount() == 1 && !named(u"topBarTabs"_s) && openMenus(window) == 0; }),
              "closing the other tabs hides the tab switcher");
        closeMenus(window);
        app->goHome();
        return;
    }

    // ---- Desktops: the shortcuts.
    activateWindow(window);
    const int first = app->focusedTab();
    key(Qt::Key_T);
    check(app->tabCount() == 2 && app->focusedTab() != first && app->atHome() && !app->canGoBack(),
          "Ctrl+T opens a new tab at home");
    check(waitFor([&] { return named(u"shellTabBar"_s) != nullptr; }), "two tabs show the tab bar");
    const int second = app->focusedTab();
    app->openPage(guide);
    check(loadedIn(window, guide), "the new tab shows a page");
    key(Qt::Key_Tab);
    check(app->focusedTab() == first && app->atHome() && !app->tabCanGoForward(first),
          "Ctrl+Tab shows the next tab (round past the last), with its own history");
    key(Qt::Key_Backtab, Qt::ControlModifier | Qt::ShiftModifier);
    check(app->focusedTab() == second && path() == guide && app->canGoBack(), "Ctrl+Shift+Tab shows the previous tab");
    key(Qt::Key_1);
    check(app->focusedTab() == first, "Ctrl+1 shows the first tab");
    key(Qt::Key_9);
    check(app->focusedTab() == second, "Ctrl+9 shows the last tab");
    check(loadedIn(window, guide), "back on the tab, its page is in the editor again");

    // ---- A middle click and a Ctrl+click on a page of the sidebar's tree.
    const auto treeRow = [&](const QString &p) -> QQuickItem * {
        QQuickItem *list = named(u"sidebarTree"_s);
        if (!list)
            return nullptr;
        if (auto *model = list->property("model").value<QObject *>()) {
            int row = -1;
            QMetaObject::invokeMethod(model, "indexOf", qReturnArg(row), p);
            if (row >= 0)
                QMetaObject::invokeMethod(list, "positionViewAtIndex", row, 4 /* ListView.Contain */);
        }
        settle(60);
        return findShown(list, [&](QQuickItem *item) {
            return item->property("isDir").isValid() && item->property("path").toString() == p;
        });
    };
    app->requestItemAction(u"reveal"_s, renovation);
    QQuickItem *row = nullptr;
    check(waitFor([&] { return (row = treeRow(renovation)) != nullptr; }), "the sidebar shows the renovation page");
    if (row)
        mouseClick(window, pointIn(row), Qt::MiddleButton);
    check(waitFor([&] { return app->tabCount() == 3 && path() == renovation; }),
          "a middle click on a page in the sidebar opens it in a new tab");
    key(Qt::Key_W);
    check(app->tabCount() == 2 && app->focusedTab() == second && path() == guide,
          "Ctrl+W closes the tab; its neighbour is shown");
    if ((row = treeRow(renovation)))
        mouseClick(window, pointIn(row), Qt::LeftButton, Qt::ControlModifier);
    check(waitFor([&] { return app->tabCount() == 3 && path() == renovation; }),
          "a Ctrl+click on a page in the sidebar opens it in a new tab");

    // ---- A link in the editor: a middle click, and the link menu's "Open in new tab".
    app->selectTab(second);
    QObject *page = nullptr;
    QQuickItem *editor = nullptr;
    const auto guideEditor = [&] {
        page = nullptr;
        editor = nullptr;
        waitFor([&] {
            const QList<QObject *> found = controllers(window, guide);
            page = found.value(0);
            return page && page->property("loaded").toBool();
        });
        const QList<QQuickItem *> editors = window->findChildren<QQuickItem *>(u"pageEditor"_s);
        for (QQuickItem *e : editors) {
            if (page && e->property("controller").value<QObject *>() == page)
                editor = e;
        }
        return editor;
    };
    const auto linkOnScreen = [&]() -> QPointF {
        if (!guideEditor())
            return {-1, -1};
        int linkRow = -1;
        if (const qsizetype line = firstLineStarting(app->workspace()->readFile(guide), u"- Link do strony:"_s);
            line >= 0)
            QMetaObject::invokeMethod(page, "rowOfLine", qReturnArg(linkRow), int(line));
        auto *list = editor->property("listView").value<QQuickItem *>();
        if (!list || linkRow < 0)
            return {-1, -1};
        // The tab shown again restores where it was scrolled a few event-loop turns later (PageView
        // restoreViewState), which may move the link away again — after it was found, in a slow
        // (sanitizer) build; the whole page is built, so its text is found off screen too: position
        // until the link is in the list's view, then until it stays where it is for a moment
        // without being positioned again.
        const QRectF view = list->mapRectToScene(QRectF(0, 0, list->width(), list->height()));
        QPointF point(-1, -1);
        const bool steady = waitFor([&] {
            QQuickItem *text = renderedTextContaining(editor, u"page:Remont"_s);
            const QPointF now = text ? linkPoint(text, u"page:Remont"_s) : QPointF(-1, -1);
            if (!view.contains(now)) {
                QMetaObject::invokeMethod(list, "positionViewAtIndex", linkRow, 1 /* ListView.Center */);
                point = QPointF(-1, -1);
                settle(250);
                return false;
            }
            const bool still = now == point;
            point = now;
            if (!still)
                settle(250);
            return still;
        });
        return steady ? point : QPointF(-1, -1);
    };
    QPointF link = linkOnScreen();
    check(link.x() >= 0, "the guide shows its link to the renovation project");
    if (link.x() >= 0)
        mouseClick(window, link, Qt::MiddleButton);
    const bool middleOpened = waitFor([&] { return app->tabCount() == 4 && path() == renovation; });
    if (!middleOpened && link.x() >= 0) {
        QQuickItem *target = uidriver::pressTargetAt(window, link);
        std::fprintf(stderr, "selftest: middle click at %.0f,%.0f: %s; press target %s %s; %d tab(s), %s\n",
                     link.x(), link.y(), qPrintable(uidriver::itemsAt(window, link)),
                     target ? target->metaObject()->className() : "", target ? qPrintable(target->objectName()) : "",
                     int(app->tabCount()), qPrintable(path()));
    }
    check(middleOpened, "a middle click on a link in the editor opens it in a new tab");
    app->closeTab(app->focusedTab());
    app->selectTab(second);
    link = linkOnScreen();
    if (link.x() >= 0)
        mouseClick(window, link, Qt::RightButton);
    QQuickItem *openTab = nullptr;
    check(waitFor([&] { return (openTab = named(u"linkMenuOpenTab"_s)) != nullptr; }),
          "the link menu offers “Otwórz w nowej karcie”");
    check(named(u"linkMenuOpenWindow"_s) != nullptr, "the link menu offers “Otwórz w nowym oknie”");
    if (openTab)
        mouseClick(window, pointIn(openTab));
    check(waitFor([&] { return app->tabCount() == 4 && path() == renovation && openMenus(window) == 0; }),
          "the link menu's “Otwórz w nowej karcie” opens the page in a new tab");
    app->closeTab(app->focusedTab());
    closeMenus(window);

    // ---- A tab dragged along the bar.
    app->selectTab(second);
    settle(200);
    const auto barTabs = [&] {
        QList<QQuickItem *> out = shownItemsNamed(window->contentItem(), u"shellTab"_s);
        std::ranges::sort(out, [](QQuickItem *a, QQuickItem *b) {
            return a->mapToScene(QPointF()).x() < b->mapToScene(QPointF()).x();
        });
        return out;
    };
    QList<QQuickItem *> tabItems;
    check(waitFor([&] { return (tabItems = barTabs()).size() == 3; }), "the bar shows the three tabs");
    if (tabItems.size() == 3) {
        mouseDrag(window, pointIn(tabItems.first()), pointIn(tabItems.last(), 0.7), 100);
        check(waitFor([&] {
                  const QVariantList tabs = app->tabs();
                  return !tabs.isEmpty() && tabs.constLast().toMap().value(u"id"_s).toInt() == first;
              }),
              "a tab dragged to the end of the bar moves there");
    }

    // ---- Where a page was scrolled: kept while the tab is away (its editor is not).
    if (guideEditor()) {
        auto *list = editor->property("listView").value<QQuickItem *>();
        if (list) {
            QMetaObject::invokeMethod(list, "positionViewAtIndex", 12, 0 /* ListView.Beginning */);
            list->setProperty("contentY", list->property("contentY").toReal() + 7);
            settle(150);
        }
        const qreal before = list ? list->property("contentY").toReal() : -1;
        app->selectTab(first); // the journals: another view, the page's editor goes
        check(waitFor([&] { return controllers(window, guide).isEmpty(); }),
              "a tab not shown keeps no editor of its page");
        check(controllers(window, renovation).isEmpty(), "nor does a tab in the background");
        app->selectTab(second);
        const bool back = guideEditor() != nullptr;
        auto *again = back ? editor->property("listView").value<QQuickItem *>() : nullptr;
        check(again && before > 50 && waitFor([&] { return qAbs(again->property("contentY").toReal() - before) <= 2; }),
              "back on its tab the page is where it was scrolled");
        if (again && qAbs(again->property("contentY").toReal() - before) > 2)
            std::fprintf(stderr, "selftest: scrolled to %.1f, back at %.1f\n", before,
                         again->property("contentY").toReal());
    }

    // ---- The split view.
    check(app->commands()->run(u"view.split"_s), "“Podziel widok” splits the view");
    QQuickItem *splitPane = nullptr;
    check(waitFor([&] { return (splitPane = named(u"shellSplitPane"_s)) != nullptr; }) && app->splitFocused()
                  && waitFor([&] { return controllers(window, guide).size() == 2; }),
          "the split pane shows a copy of the tab beside it, focused");
    app->navigate(pageRoute(renovation));
    check(loadedIn(window, renovation) && app->tabRoute(app->mainTab()).value(u"path"_s) == guide,
          "navigation goes to the focused pane");
    // A click into the main pane's page (it starts editing a block there): that pane is focused.
    if (QQuickItem *mainPane = named(u"shellMainPane"_s)) {
        // (A block's text on screen — the page may still be fading in, shown again at once.)
        QQuickItem *text = nullptr;
        waitFor([&] {
            text = findShown(mainPane, [window](QQuickItem *item) {
                return item->inherits("QQuickText") && !item->property("text").toString().isEmpty()
                       && hasAncestor(item, "BlockText") && uidriver::onScreen(window, item);
            });
            return text != nullptr;
        });
        if (text)
            mouseClick(window, text->mapToScene(QPointF(8, text->height() / 2)));
        check(text && waitFor([&] { return !app->splitFocused() && path() == guide; }),
              "a click in the main pane focuses it");
        if (QObject *c = controllers(window, guide).value(0))
            QMetaObject::invokeMethod(c, "stopEditing");
    }
    app->focusPane(true);
    key(Qt::Key_W);
    check(waitFor([&] { return app->splitTab() == 0 && !named(u"shellSplitPane"_s); }) && path() == guide,
          "Ctrl+W on the split pane's tab closes the split view");

    // ---- A page in a window of its own: the same notebook, edits seen in both windows.
    app->openPage(renovation);
    QObject *mainPage = nullptr;
    loadedIn(window, renovation);
    mainPage = controllers(window, renovation).value(0);
    const int windowTab = app->openWindow(pageRoute(renovation));
    QQuickWindow *pageWindow = nullptr;
    check(windowTab > 0 && waitFor([&] { return (pageWindow = pageWindows().value(0)) != nullptr; })
                  && loadedIn(pageWindow, renovation),
          "“Otwórz w nowym oknie” shows the page in a window of its own");
    check(app->tabCount() == 3 && app->windowTabs().size() == 1, "the window's tab is not in the bar");
    if (pageWindow && mainPage) {
        QObject *windowPage = controllers(pageWindow, renovation).value(0);
        int added = -1;
        QMetaObject::invokeMethod(mainPage, "insertBlockAfter", qReturnArg(added), 0,
                                  u"Zażółć gęślą jaźń z okna głównego"_s);
        QMetaObject::invokeMethod(mainPage, "save");
        check(added >= 0 && windowPage
                      && waitFor(
                              [&] {
                                  return windowPage->property("sourceText").toString().contains(u"z okna głównego"_s);
                              },
                              8000),
              "an edit in the main window shows in the page's window");
        // Undo the edit in the notebook (later checks read it).
        const QString text = app->workspace()->readFile(renovation);
        app->workspace()->writeFile(renovation, QString(text).remove(u"- Zażółć gęślą jaźń z okna głównego\n"_s));
    }
    app->closeTab(windowTab);
    check(waitFor([&] { return pageWindows().isEmpty(); }) && app->windowTabs().isEmpty(),
          "closing the window's tab closes the window");
    activateWindow(window);

    // A view's tab says what it shows: the event log's "Event log" (not "Brulion") with the
    // palette's icon of the log (not a page's).
    app->openTab({{u"view"_s, u"logs"_s}});
    const QString logTitle = QCoreApplication::translate("AppShell", "Event log");
    QQuickItem *logTab = nullptr;
    check(waitFor([&] {
              QQuickItem *list = named(u"shellTabList"_s);
              logTab = list ? findShown(list, [&](QQuickItem *item) {
                  return item->property("title").toString() == logTitle;
              })
                            : nullptr;
              return logTab && findShown(logTab, [](QQuickItem *item) {
                         return isA(item, "BIcon") && item->property("name").toString() == u"scroll-text";
                     });
          }),
          "the event log's tab is titled “Event log”, with the log's icon");

    // Many tabs (wide windows): past the bar's room its arrows show; a tab opened past the right
    // end glides into view, so does a tab shown from the far end (Ctrl+1, Ctrl+9); ‹ brings the tab
    // before the first one in view. (What the list shows asked from the list: indexAt.)
    if (!narrow) {
        const QStringList views{u"tasks"_s, u"calendar"_s, u"tags"_s, u"allPages"_s, u"search"_s};
        for (int i = 0; app->tabCount() < 14; ++i)
            app->openTab({{u"view"_s, views.at(i % views.size())}});
        QQuickItem *list = nullptr;
        const auto edgeIndex = [&](bool right) {
            int at = -1;
            if (list) {
                const qreal x = list->property("contentX").toReal() + (right ? list->width() - 2 : 2);
                QMetaObject::invokeMethod(list, "indexAt", qReturnArg(at), x, qreal(list->height() / 2));
            }
            return at;
        };
        const auto atEnd = [&](bool right) {
            return list && list->property(right ? "atXEnd" : "atXBeginning").toBool()
                   && edgeIndex(right) == app->tabIndex(app->focusedTab());
        };
        // The focused tab whole in the list's view (all tabs are equally wide).
        const auto focusedWhole = [&] {
            if (!list)
                return false;
            const qreal width = list->property("contentWidth").toReal() / app->tabCount();
            const qreal x = app->tabIndex(app->focusedTab()) * width;
            const qreal from = list->property("contentX").toReal() - list->property("originX").toReal();
            return x >= from - 0.5 && x + width <= from + list->width() + 0.5;
        };
        const auto report = [&](const char *what) {
            std::fprintf(stderr, "selftest: tabs (%s): %d, focused at %d, in view %d…%d, contentX %.1f of %.1f, width %.1f\n",
                         what, int(app->tabCount()), app->tabIndex(app->focusedTab()), edgeIndex(false), edgeIndex(true),
                         list ? list->property("contentX").toReal() : -1.0,
                         list ? list->property("contentWidth").toReal() : -1.0, list ? list->width() : -1.0);
        };
        const bool opened = waitFor([&] {
            list = named(u"shellTabList"_s);
            return named(u"shellTabsBack"_s) && named(u"shellTabsOn"_s) && !list->property("atXBeginning").toBool()
                   && focusedWhole() && !list->property("moving").toBool();
        });
        if (!opened)
            report("opened");
        check(opened, "past the tab bar's room its arrows show, and the tab opened last glides whole into view");
        QPointF at;
        QQuickItem *back = steadyItem(window, [&] { return named(u"shellTabsBack"_s); }, &at);
        // (The tab cut by the left edge comes whole into view, or else the one before it: its
        // left edge at the list's.)
        const auto scrolled = [&] {
            return list ? list->property("contentX").toReal() - list->property("originX").toReal() : -1.0;
        };
        const qreal tabWidth = list ? list->property("contentWidth").toReal() / app->tabCount() : 1;
        const qreal before = scrolled();
        const int expected = edgeIndex(false) - (std::fmod(before, tabWidth) > 0.5 ? 0 : 1);
        if (back)
            tapOrClick(window, at, touch);
        const bool stepped = back && waitFor([&] {
            return edgeIndex(false) == expected && qAbs(scrolled() - expected * tabWidth) < 0.5;
        });
        if (!stepped)
            report("‹");
        check(stepped, "‹ scrolls the tabs back by one whole tab");
        key(Qt::Key_1);
        const bool firstShown = waitFor([&] { return atEnd(false); });
        if (!firstShown)
            report("Ctrl+1");
        check(firstShown, "the first tab shown with Ctrl+1 glides into view");
        key(Qt::Key_9);
        const bool lastShown = waitFor([&] { return atEnd(true); });
        if (!lastShown)
            report("Ctrl+9");
        check(lastShown, "the last tab shown with Ctrl+9 glides into view");
    }

    // One tab again.
    app->closeOtherTabs(app->focusedTab());
    check(waitFor([&] { return app->tabCount() == 1 && !named(u"shellTabBar"_s); }), "one tab left: the bar goes");
    app->goHome();
    closeMenus(window);
}

/// The tray calendar's window (nullptr when there is none).
QQuickWindow *trayCalendarWindow()
{
    const QList<QWindow *> windows = QGuiApplication::topLevelWindows();
    for (QWindow *w : windows) {
        if (w->objectName() == u"trayCalendar")
            return qobject_cast<QQuickWindow *>(w);
    }
    return nullptr;
}

/// The tray calendar (ShellTrayCalendar, AppController::showTrayCalendar; desktop): a frameless
/// tool window without an owner, placed inside the work area next to the icon; today's date, a
/// day's tasks and reminders from the sample notebook; Escape, a second click on the icon and the
/// activation going elsewhere hide it, a click right after such a hide keeps it closed; "Open
/// journal" hides it and shows that day in the main window; with the main window hidden in the
/// tray, opening and closing it (also Alt+F4's close) never ends the app.
void checkTrayCalendar(QQuickWindow *window, AppController *app, const Check &check)
{
    QScreen *screen = window->screen() ? window->screen() : QGuiApplication::primaryScreen();
    const QRect area = screen->availableGeometry();
    // The icon in the work area's bottom-right corner (offscreen has no taskbar).
    const QRect icon(area.right() - 40, area.bottom() - 30, 24, 24);
    app->showTrayCalendar(icon, {});
    QQuickWindow *popup = nullptr;
    check(waitFor([&] {
              popup = trayCalendarWindow();
              return popup && popup->isVisible() && popup->isActive();
          }),
          "the tray calendar opens and takes the activation");
    if (!popup)
        return;
    const QRect frame(popup->position(), popup->size());
    if (!area.contains(frame))
        std::fprintf(stderr, "selftest: tray calendar at %d,%d %dx%d, work area %d,%d %dx%d\n", frame.x(), frame.y(),
                     frame.width(), frame.height(), area.x(), area.y(), area.width(), area.height());
    check(area.contains(frame) && frame.bottom() < icon.top() && frame.right() >= icon.left(),
          "it sits above the icon, inside the work area");
    check(popup->flags().testFlag(Qt::FramelessWindowHint) && popup->flags().testFlag(Qt::WindowStaysOnTopHint)
                  && (popup->flags() & Qt::WindowType_Mask) == Qt::Tool && !popup->transientParent(),
          "it is a frameless tool window on top, owned by no window");
    QQuickItem *todayText = shownNamed(popup->contentItem(), u"trayCalendarToday"_s);
    check(todayText && todayText->property("text").toString().contains(u"2026"_s), "its header shows today's date");

    // A day with entries (the sample notebook's tomorrow: reminders): listed under the month.
    QQuickItem *month = shownNamed(popup->contentItem(), u"trayCalendarMonth"_s);
    const QString tomorrow = app->today(1);
    QStringList titles;
    const QVariantList dayItems = app->workspace()->calendarItems(tomorrow, tomorrow);
    for (const QVariant &v : dayItems) {
        const QVariantMap entry = v.toMap();
        if (entry.value(u"kind"_s).toString() != u"journal")
            titles.append(entry.value(u"title"_s).toString());
    }
    if (month)
        month->setProperty("selectedDate", tomorrow);
    const auto listed = [&](const QString &title) {
        const QList<QQuickItem *> items = uidriver::allItems(popup->contentItem());
        return std::ranges::any_of(items, [&title](QQuickItem *item) {
            return isA(item, "BListItem") && item->isVisible() && item->property("text").toString() == title;
        });
    };
    check(month && !titles.isEmpty() && waitFor([&] { return std::ranges::all_of(titles, listed); }),
          "a day's tasks and reminders are listed");

    sendKey(popup, Qt::Key_Escape);
    check(waitFor([&] { return !popup->isVisible(); }), "Escape hides the tray calendar");
    app->showTrayCalendar(icon, {}, true);
    check(waitFor([&] { return popup->isVisible() && popup->isActive(); }) && month
                  && month->property("selectedDate").toString() == app->today(0),
          "a click on the icon opens it again, on today");
    app->showTrayCalendar(icon, {}, true);
    check(waitFor([&] { return !popup->isVisible(); }), "a second click on the icon closes it");

    // The activation going elsewhere (a click outside) hides it; the click on the icon that did
    // it arrives right after and must not reopen it.
    app->showTrayCalendar(icon, {}, true);
    waitFor([&] { return popup->isVisible() && popup->isActive(); });
    window->requestActivate();
    QElapsedTimer sinceHide;
    check(waitFor([&] { return !popup->isVisible(); }, 3000), "it hides when another window takes the activation");
    sinceHide.start();
    app->showTrayCalendar(icon, {}, true);
    settle(30);
    if (sinceHide.elapsed() < TrayPopupReopenGuardMs - 50)
        check(!popup->isVisible(), "a click on the icon right after that keeps it closed");
    settle(TrayPopupReopenGuardMs + 50);
    if (!popup->isVisible())
        app->showTrayCalendar(icon, {}, true);
    check(waitFor([&] { return popup->isVisible(); }), "a later click opens it again");
    // Windows: the press on the icon takes the activation, Trigger comes on the release — a
    // button held past the 300 ms guard is still that click (the cursor where the hide was).
    waitFor([&] { return popup->isActive(); });
    window->requestActivate();
    check(waitFor([&] { return !popup->isVisible(); }, 3000), "another window takes the activation again");
    settle(TrayPopupReopenGuardMs + 100);
    app->showTrayCalendar(icon, QCursor::pos(), true);
    settle(30);
    check(!popup->isVisible(), "a held click on the icon that took the activation keeps it closed");
    app->showTrayCalendar(icon, QCursor::pos(), true);
    check(waitFor([&] { return popup->isVisible(); }), "the next click opens it");

    // "Open journal" on a day: the popup goes, the main window shows that day.
    app->navigate({{u"view"_s, u"tasks"_s}});
    waitFor([&] { return popup->isActive(); });
    if (month)
        month->setProperty("selectedDate", tomorrow);
    settle(50);
    QQuickItem *openJournal = shownNamed(popup->contentItem(), u"miniCalendarOpenJournal"_s);
    if (openJournal)
        mouseClick(popup, pointIn(openJournal));
    check(openJournal && waitFor([&] {
              return !popup->isVisible() && window->isVisible() && app->currentView() == u"journal"
                     && app->currentRoute().value(u"date"_s).toString() == tomorrow;
          }),
          "“Open journal” hides the calendar and shows that day in the window");

    // The main window hidden in the tray: the calendar opens and closes, the app stays.
    bool lastClosed = false;
    const auto connection = QObject::connect(qGuiApp, &QGuiApplication::lastWindowClosed, app,
                                             [&lastClosed] { lastClosed = true; });
    window->hide();
    app->showTrayCalendar(icon, {}, true);
    check(waitFor([&] { return popup->isVisible() && popup->isActive(); }), "it opens with the window hidden");
    sendKey(popup, Qt::Key_Escape);
    waitFor([&] { return !popup->isVisible(); });
    app->showTrayCalendar(icon, {});
    waitFor([&] { return popup->isVisible(); });
    popup->close(); // Alt+F4
    settle(200);
    check(!popup->isVisible() && !lastClosed && !app->quitting(),
          "closing it with the window hidden hides it and never ends the app");
    QObject::disconnect(connection);
    // (Quick capture is made the first time it opens: looked up once the click asked for it.)
    QObject *quickCapture = nullptr;
    app->showTrayCalendar(icon, {});
    waitFor([&] { return popup->isVisible() && popup->isActive(); });
    QQuickItem *capture = shownNamed(popup->contentItem(), u"trayCalendarCapture"_s);
    if (capture)
        mouseClick(popup, pointIn(capture));
    check(capture && waitFor([&] {
              quickCapture = window->findChild<QObject *>(u"shellCapture"_s);
              return !popup->isVisible() && window->isVisible() && quickCapture
                     && quickCapture->property("opened").toBool();
          }),
          "“Quick capture…” brings the window up with quick capture");
    if (quickCapture && quickCapture->property("visible").toBool()) {
        activateWindow(window);
        sendKey(window, Qt::Key_Escape);
        waitFor([&] { return !quickCapture->property("visible").toBool(); });
    }
    activateWindow(window);
    app->goHome();
}

/// 5f. The on-screen keyboard (phones; a simulated one, KeyboardInsets.simulated): the bottom
///     navigation makes way while it is up, the view ends at its top, toasts and a bottom sheet
///     (quick capture) sit above it. Editing without the keyboard (none came up: a hardware one):
///     the bottom navigation is back and the editing toolbar docks right on it (also with a system
///     navigation bar under it), toasts show at the top, away from the line being written; the keyboard sliding in leaves the navigation under it until it
///     covers it (the toolbar never drops first), sliding away uncovers it again, the toolbar
///     following the keyboard's top down to the navigation, and once it is gone the toolbar goes
///     with it while the editing goes on; a keyboard shorter than the navigation
///     takes its place but leaves the toolbar where it was; a browser's keyboard (the page resized
///     for it: no overlap, still settling) takes the navigation away at once; a tap on a navigation
///     tab while editing opens that view and the editing ends. A settings field that gets the
///     focus is scrolled above the keyboard; on a wide touch window a page in the side panel docks
///     its toolbar on the keyboard too.
void checkKeyboard(QQmlApplicationEngine *engine, QQuickWindow *window, AppController *app, const Check &check)
{
    auto *insets = engine->singletonInstance<QObject *>("Brulion", "KeyboardInsets");
    auto *nav = window->findChild<QQuickItem *>(u"shellBottomNav"_s);
    auto *room = window->findChild<QQuickItem *>(u"shellKeyboardRoom"_s);
    // (Quick capture is made the first time it opens, below.)
    QObject *capture = nullptr;
    if (!insets || !nav || !room) {
        check(false, "the keyboard's room and the bottom navigation exist");
        return;
    }
    const qreal keyboard = 300;
    const qreal top = window->height() - keyboard;
    const auto near = [](qreal a, qreal b) { return qAbs(a - b) <= 1; };
    app->goHome();
    check(waitFor([&] { return nav->isVisible(); }), "the bottom navigation shows without a keyboard");

    insets->setProperty("simulated", keyboard);
    check(waitFor([&] { return !nav->isVisible() && near(room->mapToScene(QPointF(0, 0)).y(), top); }),
          "a keyboard comes up: the bottom navigation makes way, the view ends at the keyboard's top");

    // A toast while the keyboard is up: above it.
    app->toast(u"Zapisano notatkę „Żółw”"_s, u"info"_s);
    QQuickItem *toast = nullptr;
    check(waitFor([&] {
              toast = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "BToast_"); });
              return toast && toast->mapToScene(QPointF(0, toast->height())).y() <= top + 1;
          }),
          "a toast sits above the keyboard");

    // Quick capture (a dialog one types in) hangs from the window's top above the keyboard, and
    // stays put — its place and its size — while the keyboard changes its height and goes.
    app->requestUiAction(u"capture"_s);
    capture = window->findChild<QObject *>(u"shellCapture"_s);
    if (!capture) {
        check(false, "asking for quick capture makes its dialog");
        return;
    }
    const auto captureY = [&] { return capture->property("y").toReal(); };
    const auto captureBottom = [&] { return captureY() + capture->property("height").toReal(); };
    check(waitFor([&] {
              return capture->property("opened").toBool() && capture->property("steady").toBool()
                     && captureY() < window->height() / 4 && captureBottom() <= top + 1;
          }),
          "quick capture hangs from the top, above the keyboard");
    const qreal captureTop = captureY();
    const qreal captureEnd = captureBottom();
    insets->setProperty("simulated", keyboard - 40);
    settle(100);
    insets->setProperty("simulated", keyboard);
    check(waitFor([&] { return near(captureY(), captureTop) && near(captureBottom(), captureEnd); }),
          "quick capture stays put while the keyboard's height changes");
    insets->setProperty("simulated", 0);
    settle(100);
    check(near(captureY(), captureTop) && near(captureBottom(), captureEnd),
          "quick capture stays put when the keyboard goes");
    insets->setProperty("simulated", keyboard);
    // A word the keyboard is still composing (preedit, outside the field's text) counts: "Add"
    // is enabled under it and adds it.
    Workspace *ws = app->workspace();
    const QString today = ws->journalPath(app->today(0));
    const QString journal = ws->readFile(today);
    QQuickItem *captureField = window->activeFocusItem();
    check(captureField && captureField->inherits("QQuickTextEdit"), "quick capture's field has the keys");
    composeWord(captureField, u"Żółw"_s);
    const QString addText = QCoreApplication::translate("ShellQuickCapture", "Add");
    QQuickItem *add = findButton(window->contentItem(), addText);
    check(add && add->isEnabled(), "a word still being composed enables “Dodaj”");
    if (add && add->isEnabled())
        tapOrClick(window, pointIn(add), true);
    else
        sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return !capture->property("visible").toBool(); })
                  && ws->readFile(today).endsWith(u"- Żółw\n"_s),
          "“Dodaj” adds the composed word to today's journal");
    if (ws->readFile(today) != journal)
        ws->writeFile(today, journal);
    // (Its toast with "Open" stays 7 s over the bottom rows of the views checked next.)
    clearToasts(window);

    insets->setProperty("simulated", 0);
    check(waitFor([&] {
              return nav->isVisible() && near(nav->mapToScene(QPointF(0, nav->height())).y(), window->height());
          }),
          "the keyboard goes: the bottom navigation is back at the window's bottom");

    // Editing without the keyboard (a hardware one: none came up while editing): the bottom
    // navigation is back, the toolbar docks right on it.
    const QString guide = u"Witaj w Brulionie.md"_s;
    QQuickItem *shellItem = appShell(window);
    const auto navTop = [&] { return nav->mapToScene(QPointF(0, 0)).y(); };
    const auto navAtBottom = [&] { return nav->isVisible() && near(navTop() + nav->height(), window->height()); };
    QQuickItem *editor = nullptr;
    QObject *page = nullptr;
    const auto openGuide = [&] {
        app->openPage(guide);
        editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, guide);
        page = controllerOf(editor);
        return editor != nullptr;
    };
    const auto editLastRow = [&] {
        int row = -1;
        QMetaObject::invokeMethod(page, "lastVisibleRow", qReturnArg(row));
        uidriver::callQml(editor, "startEditing", {QVariant(row), QVariant(-1)});
    };
    check(openGuide(), "the guide opens");
    if (editor && page && shellItem) {
        editLastRow();
        check(waitFor([&] { return editor->property("toolbarVisible").toBool() && navAtBottom(); }),
              "editing with the keyboard hidden: the toolbar is docked and the bottom navigation is shown");
        QQuickItem *slot = toolbarSlotOf(window, editor);
        const auto slotBottom = [&] { return slot ? slot->mapToScene(QPointF(0, slot->height())).y() : -1.0; };
        // (Laid out with the shell's next polish.)
        check(waitFor([&] { return slot && near(slotBottom(), navTop()); }),
              "the docked toolbar sits right on the bottom navigation");
        check(waitFor([&] { return !room->isVisible(); }), "no keyboard's room under the navigation");
        auto *theme = engine->singletonInstance<QObject *>("Brulion", "Theme");
        check(theme
                      && near(shellItem->property("toastClearance").toReal(),
                              nav->height() + theme->property("editToolbarHeight").toReal()),
              "toasts would clear the bottom navigation and the toolbar on it");
        std::fprintf(stderr,
                     "selftest: keyboard hidden: the toolbar ends at %.0f, the navigation starts at %.0f (window %d)\n",
                     slotBottom(), navTop(), window->height());
        // A toast while typing ("Scalono…", a sync): at the top, never over the line being
        // written (the caret is kept right above the toolbar, where the toasts used to be).
        clearToasts(window);
        app->toast(u"Scalono zmiany wprowadzone na innym urządzeniu"_s, u"info"_s);
        QQuickItem *typed = window->activeFocusItem();
        const bool caretKnown = typed && typed->inherits("QQuickTextEdit");
        QQuickItem *typingToast = nullptr;
        check(waitFor([&] {
                  typingToast = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "BToast_"); });
                  if (!typingToast)
                      return false;
                  const QRectF box =
                          typingToast->mapRectToScene(QRectF(0, 0, typingToast->width(), typingToast->height()));
                  const QRectF caret =
                          caretKnown ? typed->mapRectToScene(typed->property("cursorRectangle").toRectF()) : QRectF();
                  return box.bottom() < window->height() / 4.0 && (!caretKnown || !box.intersects(caret));
              }),
              "a toast while typing shows at the top, not over the line being written");
        clearToasts(window);
        // A system navigation bar under the window's bottom edge (a phone's SafeArea margin, here
        // added to the shell's): the bottom navigation pads itself over it, the toolbar stays on
        // the navigation.
        const auto setSafeBottom = [&](int px) {
            return evaluateIn(shellItem, u"SafeArea.additionalMargins.bottom = %1"_s.arg(px));
        };
        const qreal navHeight = nav->height();
        if (slot && setSafeBottom(48)) {
            check(waitFor([&] {
                      return navAtBottom() && near(nav->height(), navHeight + 48) && near(slotBottom(), navTop())
                             && near(slotBottom(), window->height() - navHeight - 48) && !room->isVisible();
                  }),
                  "with a system navigation bar the toolbar still sits right on the bottom navigation above it");
            // Qt's SafeArea counting Android's keyboard in (336 px, a moment after it went): no
            // navigation bar is that tall — the bottom navigation keeps the last one's padding.
            setSafeBottom(336);
            settle(100);
            check(waitFor([&] {
                      return navAtBottom() && near(nav->height(), navHeight + 48) && near(slotBottom(), navTop());
                  }),
                  "a safe area as tall as a keyboard does not lift the bottom navigation");
            setSafeBottom(0);
            waitFor([&] { return near(slotBottom(), window->height() - navHeight); });
        } else {
            check(false, "the shell's SafeArea margins can be set");
        }

        // The keyboard comes back, sliding in frame by frame (Android 11+): the navigation stays
        // under it until it is covered, the toolbar never drops below where it was.
        auto *keyboardInsets = qobject_cast<brulion::ui::KeyboardInsets *>(insets);
        check(keyboardInsets != nullptr, "KeyboardInsets is the C++ type");
        if (!keyboardInsets)
            return;
        const qreal low = navHeight / 3;
        keyboardInsets->simulate(low, true);
        check(waitFor([&] { return nav->isVisible() && near(slotBottom(), window->height() - navHeight); }),
              "a keyboard sliding in below the navigation's top: the navigation stays, the toolbar on it");
        keyboardInsets->simulate(navHeight + 40, true);
        check(waitFor([&] { return !nav->isVisible() && near(slotBottom(), window->height() - navHeight - 40); }),
              "past the navigation's top: the navigation is covered, the toolbar rides on the keyboard");
        keyboardInsets->simulate(keyboard, false);
        check(waitFor([&] {
                  return !nav->isVisible() && near(slotBottom(), top) && near(room->mapToScene(QPointF(0, 0)).y(), top);
              }),
              "the keyboard up: the toolbar on it, the navigation away");
        // … and goes away again (Back): shown no more from its first frame, the navigation is
        // shown under it, the toolbar follows the keyboard's top down to the navigation.
        keyboardInsets->simulate(200, true, true);
        check(waitFor([&] { return nav->isVisible() && near(slotBottom(), window->height() - 200); }),
              "a keyboard sliding away: the navigation is back under it, the toolbar on the keyboard's top");
        keyboardInsets->simulate(low, true, true);
        check(waitFor([&] { return navAtBottom() && near(slotBottom(), navTop()); }),
              "below the navigation's top: the toolbar rests on the navigation");
        insets->setProperty("simulated", 0);
        const auto toolbarGone = [&] {
            return !editor->property("toolbarVisible").toBool() && slot && !slot->isVisible() && navAtBottom()
                   && !room->isVisible() && page->property("editingRow").toInt() >= 0;
        };
        check(waitFor(toolbarGone), "the keyboard gone (Back): the toolbar goes with it, the editing goes on");

        // A keyboard that ends below the navigation's top (a suggestion strip over a hardware
        // keyboard): the navigation stays under it while it slides in and makes way once it has
        // landed, but the view keeps the navigation's room — the toolbar never drops onto the
        // short keyboard after it came —, nor moves while it goes.
        const qreal shortKeyboard = navHeight * 2 / 3;
        keyboardInsets->simulate(shortKeyboard / 2, true);
        check(waitFor([&] { return nav->isVisible() && near(slotBottom(), window->height() - navHeight); }),
              "a short keyboard sliding in: the navigation stays, the toolbar on it");
        keyboardInsets->simulate(shortKeyboard, false);
        check(waitFor([&] { return !nav->isVisible() && room->isVisible() && near(room->height(), navHeight); }),
              "a short keyboard landed: the navigation makes way, the view keeps its room");
        settle(100);
        check(near(slotBottom(), window->height() - navHeight),
              "a short keyboard landed: the toolbar stays where it was, it does not drop onto the keyboard");
        keyboardInsets->simulate(shortKeyboard / 2, true, true);
        check(waitFor([&] { return navAtBottom() && near(slotBottom(), navTop()) && !room->isVisible(); }),
              "a short keyboard sliding away: the navigation back under it, the toolbar still on it");
        insets->setProperty("simulated", 0);
        check(waitFor(toolbarGone), "the short keyboard gone: the toolbar goes with it");

        // A browser's keyboard: the page resized for it (interactive-widget=resizes-content), so no
        // overlap, `shown` from the page's shrink while the readings settle — the navigation goes
        // at once (nothing would cover it); the page tall again brings it back.
        {
            insets->setProperty("simulated", -1);
            const qreal h = window->height();
            const auto browser = [&](qreal height, bool settled) {
                brulion::ui::ViewportSample sample;
                sample.innerWidth = window->width();
                sample.innerHeight = height;
                sample.height = height;
                sample.containerHeight = height;
                sample.touch = true;
                sample.editing = true;
                sample.settled = settled;
                sample.mode = u"content"_s;
                keyboardInsets->setViewportSample(sample);
            };
            browser(h, true);
            check(waitFor(toolbarGone), "a browser without the keyboard: the navigation at the bottom, no toolbar");
            browser(h - keyboard, false);
            check(keyboardInsets->shown() && keyboardInsets->animating() && keyboardInsets->overlap() == 0
                          && !keyboardInsets->slidesOver()
                          && waitFor([&] { return !nav->isVisible() && near(slotBottom(), h); }),
                  "a browser's keyboard (the page shrank, still settling): the navigation goes at once");
            browser(h - keyboard, true);
            browser(h, false);
            check(waitFor([&] { return navAtBottom() && near(slotBottom(), navTop()); }),
                  "the browser's page tall again: the navigation is back under the toolbar");
            browser(h, true);
            check(waitFor(toolbarGone), "the browser's page settled tall: the toolbar goes with the keyboard");
        }
        insets->setProperty("simulated", 0);

        QMetaObject::invokeMethod(page, "stopEditing");
        check(waitFor([&] { return !editor->property("toolbarVisible").toBool() && navAtBottom(); }),
              "editing stops: the toolbar goes, the bottom navigation stays");

        // A tap on a navigation tab while editing without the keyboard: that view opens, the
        // editing ends with the page (nothing written).
        const QString before = app->workspace()->readFile(guide);
        editLastRow();
        QQuickItem *calendarTab = nullptr;
        check(waitFor([&] {
                  calendarTab = shownNamed(window->contentItem(), u"bottomNav_calendar"_s);
                  return editor->property("toolbarVisible").toBool() && calendarTab && navAtBottom();
              }),
              "editing again, the keyboard hidden: Kalendarz is on the bottom navigation");
        if (calendarTab)
            tapOrClick(window, pointIn(calendarTab), touchRun());
        check(waitFor([&] {
                  return app->currentRoute().value(u"view"_s).toString() == u"calendar"
                         && !findShownNamed(window->contentItem(), u"editToolbarSlot"_s) && navAtBottom();
              }),
              "a tap on Kalendarz while editing opens the calendar: the editing and its toolbar end");
        check(app->workspace()->readFile(guide) == before, "the guide is left as it was");
    }

    // A form field low in the settings: the window is never panned to it, it is scrolled above
    // the keyboard when it gets the focus (BKeyboardFocusKeeper).
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"vault"_s}});
    QQuickItem *field = nullptr;
    check(waitFor([&] {
              return (field = shownNamed(window->contentItem(), u"defaultReminderTimeField"_s)) != nullptr;
          }),
          "the settings show the default reminder time");
    QQuickItem *flick = enclosingFlickable(field);
    if (field && flick) {
        settle(300);
        // The field low on the screen, where the keyboard will come.
        const qreal low = window->height() - 100 - field->height();
        const qreal wanted = flick->property("contentY").toReal() + field->mapToScene(QPointF(0, 0)).y() - low;
        flick->setProperty("contentY", std::max<qreal>(0, wanted));
        settle(100);
        const qreal before = field->mapToScene(QPointF(0, field->height())).y();
        insets->setProperty("simulated", keyboard);
        field->forceActiveFocus();
        const auto fieldShown = [&] {
            const qreal fieldTop = field->mapToScene(QPointF(0, 0)).y();
            const qreal fieldBottom = field->mapToScene(QPointF(0, field->height())).y();
            return field->hasActiveFocus() && fieldBottom <= top && fieldTop >= flick->mapToScene(QPointF(0, 0)).y();
        };
        check(before > top && waitFor(fieldShown),
              "a settings field that gets the focus is scrolled above the keyboard");
        std::fprintf(stderr, "selftest: the settings field: bottom %.0f, then %.0f (keyboard's top %.0f)\n", before,
                     field->mapToScene(QPointF(0, field->height())).y(), top);
        window->contentItem()->forceActiveFocus();
        insets->setProperty("simulated", 0);
    } else {
        check(false, "the settings field is in a Flickable");
    }
    app->goHome();

    // A wide touch window (a tablet, a phone in landscape): the side panel ends at the keyboard
    // too, so an editor in it docks its toolbar on the keyboard.
    const QSize phone = window->size();
    window->resize(1280, 800);
    check(waitFor([&] { return app->sidePanelAllowed() && !nav->isVisible(); }),
          "a wide window has room for the side panel");
    const QString recipes = u"Przepisy.md"_s;
    app->openPage(recipes, -1, true);
    QQuickItem *panel = nullptr;
    std::pair<QQuickItem *, QObject *> side{nullptr, nullptr};
    check(waitFor([&] {
              panel = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "ShellSidePanel"); });
              side = panel ? shownPageEditor(window, panel, recipes) : std::pair<QQuickItem *, QObject *>{};
              return side.first != nullptr;
          }),
          "a wide window shows a page in the side panel");
    if (side.first) {
        insets->setProperty("simulated", keyboard);
        int row = -1;
        QMetaObject::invokeMethod(side.second, "lastVisibleRow", qReturnArg(row));
        uidriver::callQml(side.first, "startEditing", {QVariant(row), QVariant(-1)});
        QQuickItem *slot = nullptr;
        check(waitFor([&] {
                  slot = toolbarSlotOf(window, side.first);
                  return slot && near(slot->mapToScene(QPointF(0, slot->height())).y(), window->height() - keyboard)
                         && near(panel->mapToScene(QPointF(0, panel->height())).y(), window->height() - keyboard);
              }),
              "the side panel ends at the keyboard: its editor's toolbar sits on the keyboard");
        if (slot)
            std::fprintf(stderr, "selftest: the side panel's toolbar ends at %.0f (keyboard's top %.0f)\n",
                         slot->mapToScene(QPointF(0, slot->height())).y(), window->height() - keyboard);
        QMetaObject::invokeMethod(side.second, "stopEditing");
    }
    insets->setProperty("simulated", -1);
    app->clearSidePanelRoute();
    app->setSidePanelVisible(false);
    window->resize(phone);
    waitFor([&] { return nav->isVisible(); });
    app->goHome();
}

/// 5h. Settings → Appearance (docs/UI.md "Look & feel"): the default look keeps the logo's colours;
///     a tap on an accent swatch recolours Theme at once and is saved, a custom colour from the
///     accent dialog too; an entry unticked under "Sidebar" leaves the sidebar (the drawer on
///     phones) and stays in the command palette; a bottom navigation slot takes another view from
///     its menu (phones: the bar shows it), and the view it already has stays checked there; the
///     quick note button's switch hides it; wide windows: the rail widens over the page panel under
///     the pointer, not with its switch off; "Restore the default look" brings the logo's colours
///     back; the look saved as a theme page is listed under Themes, a tap applies it, None takes it
///     away. Editor → Font → "Other…" opens the font picker; cancelled, the selection does not
///     move; a missing family names the serif or sans-serif font used instead. The settings are
///     put back at the end.
void checkAppearance(QQmlApplicationEngine *engine, QQuickWindow *window, AppController *app, const Check &check)
{
    const bool touch = touchRun();
    const bool narrow = window->width() < 900;
    AppSettings *settings = app->settings();
    auto *theme = engine->singletonInstance<QObject *>("Brulion", "Theme");
    if (!theme) {
        check(false, "the Theme singleton exists");
        return;
    }
    const auto color = [theme](const char *name) { return theme->property(name).value<QColor>().name(); };
    const bool dark = theme->property("dark").toBool();
    check(color("accent") == (dark ? u"#ff7a66"_s : u"#c4422f"_s)
                  && color("fgOnAccent") == (dark ? u"#2b0a05"_s : u"#ffffff"_s)
                  && color("bg") == (dark ? u"#1e1f24"_s : u"#fbf7ee"_s),
          "the default look: coral on paper / graphite");
    // Visible, maybe scrolled out of the view (activate() scrolls it in).
    const auto shownItem = [window](const QString &name) {
        QQuickItem *found = nullptr;
        waitFor([&] {
            found = shownNamed(window->contentItem(), name);
            return found && shown(found);
        });
        return found && shown(found) ? found : nullptr;
    };
    // Tapped once it stays put where a press reaches it (steadyItem()): after a fixed pause the
    // scroll into view or a new layout of the rows could still move it, and the tap landed beside
    // it now and then. The pointer leaves the last item clicked first: hovered, it shows its
    // tooltip (after 550 ms) over its neighbour (the accent swatches, the rail's buttons).
    const auto activate = [&](QQuickItem *item) {
        if (!item)
            return false;
        // (Out of the window, not at (1, 1): that corner is the rail's, and in the new look a
        // hovered rail opens over the page panel — over Agenci's "new conversation" while the
        // check waited for it to stand still.)
        if (!touch)
            mouseMove(window, QPointF(-4, -4));
        uidriver::scrollIntoView(window, item);
        const QPointer<QQuickItem> target(item);
        QPointF at;
        if (!steadyItem(window, [&target] { return target.data(); }, &at)) {
            // (Which item a press there reaches instead: a tooltip, a popup or a panel over it.)
            QQuickItem *over = at.x() >= 0 ? uidriver::pressTargetAt(window, at) : nullptr;
            std::fprintf(stderr, "selftest: %s did not stay put (at %.1f, %.1f; a press there reaches %s %s)\n",
                         target ? qPrintable(target->objectName()) : "an item gone meanwhile", at.x(), at.y(),
                         over ? over->metaObject()->className() : "nothing",
                         over ? qPrintable(over->objectName()) : "");
            return false;
        }
        tapOrClick(window, at, touch);
        return true;
    };

    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"appearance"_s}});

    // The rows' shape (docs/UI.md "Look & feel", Settings rows): beside its text a control ends at
    // the row's right edge, centred on the title and description; compact windows stack only what
    // does not fit — under its text a segmented control fills the row. Phones (412 px): the two
    // background rows beside their text, Theme and Text size (three and four options) under
    // it; 360 px: each row decides alone, either shape. No option's label is cut, every target
    // is 44 px on touch UIs.
    {
        const auto sceneRect = [](QQuickItem *item) {
            return item->mapRectToScene(QRectF(0, 0, item->width(), item->height()));
        };
        // "" when the control's row has the shape asked for (`stacked`: -1 either, 0 beside, 1 under).
        const auto shapeProblem = [&](const QString &name, int stacked) -> QString {
            QQuickItem *control = shownNamed(window->contentItem(), name);
            QQuickItem *settingRow = enclosingOfType(control, "ShellSettingRow");
            QQuickItem *text = settingRow ? settingRow->childItems().value(0) : nullptr;
            if (!control || !text || !shown(control))
                return name + u": not shown"_s;
            const bool under = settingRow->property("stacked").toBool();
            if (stacked >= 0 && under != (stacked == 1))
                return name + (under ? u": under its text"_s : u": beside its text"_s)
                       + u" (row %1 wide, controls %2, title %3, fits beside %4)"_s
                                 .arg(settingRow->width())
                                 .arg(settingRow->property("controlsWidth").toReal())
                                 .arg(text->implicitWidth())
                                 .arg(settingRow->property("fitsBeside").toBool());
            const QRectF c = sceneRect(control), r = sceneRect(settingRow), t = sceneRect(text);
            if (qAbs(c.right() - r.right()) > 1)
                return name + u": ends at %1, its row at %2"_s.arg(c.right()).arg(r.right());
            if (under ? qAbs(c.left() - r.left()) > 1 || c.top() < t.bottom()
                      : qAbs(c.center().y() - t.center().y()) > 1 || c.left() < t.right())
                return name + u": not placed %1 its text"_s.arg(under ? u"under"_s : u"beside"_s);
            const QList<QQuickItem *> parts = uidriver::allItems(control);
            for (QQuickItem *part : parts) {
                if (part->property("truncated").toBool())
                    return name + u": a cut label (%1)"_s.arg(part->property("text").toString());
                if (touch && isA(part, "QQuickAbstractButton") && (part->height() < 44 || part->width() < 44))
                    return name + u": a target under 44 px"_s;
            }
            if (touch && c.height() < 44)
                return name + u": under 44 px high"_s;
            return {};
        };
        const auto rowsShaped = [&](bool compact, bool roomy, QString *problem) {
            // (The dark theme — the default — hides the light background's row, the light one the
            // dark background's.)
            // (Theme is no row's control: its preview cards stand under its title, checked below.)
            QList<std::pair<QString, int>> expected{{u"fontScaleSetting"_s, compact ? 1 : 0}};
            if (settings->themeMode() != u"dark")
                expected.append({u"lightSurfaceSetting"_s, compact && !roomy ? -1 : 0});
            // (Three backgrounds: under its text on a phone.)
            if (settings->themeMode() != u"light")
                expected.append({u"darkSurfaceSetting"_s, compact ? (roomy ? 1 : -1) : 0});
            for (const auto &[name, stacked] : expected) {
                *problem = shapeProblem(name, stacked);
                if (!problem->isEmpty())
                    return false;
            }
            return true;
        };
        const bool compact = window->width() < 600;
        QString problem;
        const bool shaped = waitFor([&] { return rowsShaped(compact, true, &problem); });
        if (!shaped)
            std::fprintf(stderr, "selftest: settings rows: %s\n", qPrintable(problem));
        check(shaped, compact ? "phone settings: the light background beside its text; the dark background and Rozmiar tekstu under it, filled"
                              : "settings rows: every control beside its text, at the row's right edge");
        if (compact) {
            const QSize phone = window->size();
            window->resize(360, 740);
            const bool narrowShaped = waitFor([&] { return window->width() == 360 && rowsShaped(true, false, &problem); });
            if (!narrowShaped)
                std::fprintf(stderr, "selftest: settings rows at 360 px: %s\n", qPrintable(problem));
            check(narrowShaped, "360 px settings: each row beside its text or under it, filled, no label cut");
            window->resize(phone);
            waitFor([&] { return window->size() == phone; });
            settle(200);
        } else if (!narrow) {
            // A small window: Settings have the page panel's room too (the panel steps aside there,
            // the UX benchmark's round 5), so Text size stays beside its text at 960 px — a row
            // whose choices would leave its text a sliver (under 180 px) would put them under it,
            // as a phone does; a wide window again: beside.
            const QSize wide = window->size();
            window->resize(960, wide.height());
            const auto besideShaped = [&] {
                problem = shapeProblem(u"fontScaleSetting"_s, 0);
                return problem.isEmpty();
            };
            const bool besideInPane = waitFor([&] { return window->width() == 960 && besideShaped(); });
            if (!besideInPane)
                std::fprintf(stderr, "selftest: settings rows at 960 px: %s\n", qPrintable(problem));
            check(besideInPane, "a 960-px window's Settings, without the page panel: Rozmiar tekstu beside its text");
            window->resize(wide);
            const bool besideAgain =
                    waitFor([&] { return window->size() == wide && rowsShaped(false, true, &problem); });
            if (!besideAgain)
                std::fprintf(stderr, "selftest: settings rows, wide again: %s\n", qPrintable(problem));
            check(besideAgain, "wide again: every control beside its text");
            settle(200);
        }
    }

    // The theme as three preview cards under its title (DESIGN.md "Theme cards", UX benchmark round
    // 4): all three shown side by side in the row's width, none cut, 44 px on touch; the chosen one
    // checked; a click on another takes it at once, the arrows move the choice.
    // Theme and Text size lead Appearance, the New look switch lower (UX benchmark round 7,
    // `settings`: first, it was "internal jargon a user does not need first").
    {
        const auto topOf = [&](const QString &name) {
            QQuickItem *item = shownNamed(window->contentItem(), name);
            return item ? item->mapToScene(QPointF(0, 0)).y() : -1.0;
        };
        qreal themeTop = -1, sizeTop = -1, newLookTop = -1;
        check(waitFor([&] {
                  themeTop = topOf(u"themeModeSetting"_s);
                  sizeTop = topOf(u"fontScaleSetting"_s);
                  newLookTop = topOf(u"newLookSetting"_s);
                  return themeTop >= 0 && sizeTop > themeTop && newLookTop > sizeTop;
              }),
              qPrintable(u"Appearance: the theme (y %1), then the text size (%2), the New look switch lower (%3)"_s
                                 .arg(themeTop).arg(sizeTop).arg(newLookTop)));
    }
    {
        const QString before = settings->themeMode();
        const QStringList modes{u"system"_s, u"light"_s, u"dark"_s};
        QString problem;
        const auto cardsShaped = [&] {
            QQuickItem *group = shownNamed(window->contentItem(), u"themeModeSetting"_s);
            if (!group)
                return (problem = u"no theme cards"_s), false;
            const QRectF g = group->mapRectToScene(QRectF(0, 0, group->width(), group->height()));
            qreal lastRight = -1, top = -1;
            for (const QString &mode : modes) {
                QQuickItem *card = shownNamed(group, u"themeCard_"_s + mode);
                if (!card)
                    return (problem = mode + u": not shown"_s), false;
                const QRectF c = card->mapRectToScene(QRectF(0, 0, card->width(), card->height()));
                if (c.left() < lastRight || (top >= 0 && qAbs(c.top() - top) > 1) || c.right() > g.right() + 1
                    || c.width() < 80 || (touch && c.height() < 44))
                    return (problem = mode + u": not in one row in the group's width"_s), false;
                if (card->property("chosen").toBool() != (mode == settings->themeMode()))
                    return (problem = mode + u": chosen is not the setting"_s), false;
                for (QQuickItem *part : uidriver::allItems(card))
                    if (part->property("truncated").toBool())
                        return (problem = mode + u": a cut name"_s), false;
                lastRight = c.right();
                top = c.top();
            }
            return true;
        };
        const bool shaped = waitFor(cardsShaped);
        if (!shaped)
            std::fprintf(stderr, "selftest: theme cards: %s\n", qPrintable(problem));
        check(shaped, "Motyw: three preview cards in one row, the chosen one checked, no name cut");
        const QString other = before == u"light"_s ? u"dark"_s : u"light"_s;
        check(activate(shownItem(u"themeCard_"_s + other)) && waitFor([&] { return settings->themeMode() == other; }),
              "a click on a theme card takes that theme at once");
        check(waitFor(cardsShaped), "the clicked card is the chosen one");
        if (!touch) {
            QQuickItem *chosen = shownItem(u"themeCard_"_s + other);
            if (chosen)
                chosen->forceActiveFocus(Qt::TabFocusReason);
            sendKey(window, other == u"light"_s ? Qt::Key_Left : Qt::Key_Right);
            const QString next = other == u"light"_s ? u"system"_s : u"dark"_s;
            check(waitFor([&] { return settings->themeMode() == next; }), "an arrow key moves the theme to the next card");
        }
        settings->setThemeMode(before);
        waitFor([&] { return settings->themeMode() == before; });
    }

    check(activate(shownItem(u"accentSwatch_green"_s)), "the appearance settings show the accent swatches");
    check(waitFor([&] {
              return settings->accentColor() == u"green" && color("accent") != u"#ff7a66"
                     && color("accent") != u"#c4422f";
          }),
          "a tap on a swatch changes the accent at once and saves it");

    // A custom colour: the dialog's field, then "Use this colour".
    check(activate(shownItem(u"accentSwatch_custom"_s)), "the custom colour swatch exists");
    QQuickItem *field = shownItem(u"accentDialogField"_s);
    if (!field) {
        check(false, "the custom colour opens the accent dialog");
    } else {
        field->setProperty("text", u"#1A6B8F"_s);
        QMetaObject::invokeMethod(field, "textEdited");
        QObject *accentDialog = window->findChild<QObject *>(u"accentDialog"_s);
        if (accentDialog)
            QMetaObject::invokeMethod(accentDialog, "tryAccept");
        check(accentDialog
                      && waitFor([&] {
                             return settings->accentColor() == u"custom" && settings->customAccent() == u"#1a6b8f"
                                    && theme->property("customAccent").toString() == u"#1a6b8f";
                         }),
              "a colour typed in the accent dialog becomes the accent");
        // Its closing transition: the modal scrim takes taps until it is gone.
        if (accentDialog)
            waitFor([accentDialog] { return !accentDialog->property("visible").toBool(); });
        settle(100);
    }

    // Sidebar entries: "Graf" unticked.
    check(activate(shownItem(u"sidebarItem_graph"_s)), "the sidebar's entries can be ticked off");
    const bool hidden = waitFor([&] { return settings->sidebarHidden() == QStringList{u"graph"_s}; });
    if (!hidden)
        std::fprintf(stderr, "selftest: hidden in the sidebar: %s\n", qPrintable(settings->sidebarHidden().join(u", ")));
    check(hidden, "unticking an entry hides it (saved)");
    QObject *drawer = window->findChild<QObject *>(u"shellDrawer"_s);
    if (narrow && drawer)
        QMetaObject::invokeMethod(drawer, "open");
    // (The phone's drawer lists the views its bottom bar does not hold: Tags, not Calendar.)
    check(shownItem(narrow ? u"sidebarNav_tags"_s : u"sidebarNav_calendar"_s) != nullptr
                  && !findShownNamed(window->contentItem(), u"sidebarNav_graph"_s),
          "the hidden entry is gone from the sidebar, the others stay");
    if (narrow && drawer) {
        QMetaObject::invokeMethod(drawer, "close");
        waitFor([drawer] { return !drawer->property("visible").toBool(); });
    }
    {
        CommandModel commands(app);
        const QVariantList all = commands.commands();
        check(std::ranges::any_of(all,
                                  [](const QVariant &c) { return c.toMap().value(u"id"_s).toString() == u"go.graph"; }),
              "a view hidden in the sidebar stays in the command palette");
    }

    // The page sections' order (Layout → Order of the sections): "Pages" (first by default) moved
    // down twice goes last, Favorites (a page starred) then come before the tree, in the list's
    // header; back in the default order they come after it, in its footer.
    {
        const QStringList defaults{u"pages"_s, u"favorites"_s, u"recent"_s};
        check(settings->sidebarSections() == defaults, "the sidebar's sections start as Strony, Ulubione, Ostatnie");
        QQuickItem *up = shownItem(u"sidebarSectionUp_pages"_s);
        check(up && !up->isEnabled(), "the first section cannot move further up");
        check(activate(shownItem(u"sidebarSectionDown_pages"_s))
                      && waitFor([&] {
                             return settings->sidebarSections()
                                    == QStringList{u"favorites"_s, u"pages"_s, u"recent"_s};
                         }),
              "a section's “down” button moves it one place down (saved)");
        // The rows are made anew for the new order: tap only once they are (a tap at the old
        // row's place would reach the section that moved up there).
        const auto rowY = [&](const QString &section) {
            QQuickItem *item = shownNamed(window->contentItem(), u"sidebarSectionDown_"_s + section);
            return item && shown(item) ? item->mapToScene(QPointF(0, 0)).y() : -1.0;
        };
        const auto rowsInOrder = [&](const QStringList &order) {
            qreal previous = -1.0;
            for (const QString &section : order) {
                const qreal y = rowY(section);
                if (y < 0 || y <= previous)
                    return false;
                previous = y;
            }
            return true;
        };
        waitFor([&] { return rowsInOrder({u"favorites"_s, u"pages"_s, u"recent"_s}); });
        // The pointer away from the rows: left where it clicked, it hovers the button of the
        // section that moved up there, whose tooltip (after 550 ms) covers the button below.
        mouseMove(window, QPointF(1, 1));
        activate(shownItem(u"sidebarSectionDown_pages"_s));
        check(waitFor([&] {
                  return settings->sidebarSections() == QStringList{u"favorites"_s, u"recent"_s, u"pages"_s};
              }),
              "and once more to the bottom");
        waitFor([&] { return rowsInOrder({u"favorites"_s, u"recent"_s, u"pages"_s}); });
        mouseMove(window, QPointF(1, 1));
        QQuickItem *down = shownItem(u"sidebarSectionDown_pages"_s);
        check(down && !down->isEnabled(), "the last section cannot move further down");
        Workspace *ws = app->workspace();
        const QString starred = u"Przepisy.md"_s;
        ws->setFavorite(starred, true);
        QObject *sectionDrawer = window->findChild<QObject *>(u"shellDrawer"_s);
        if (narrow && sectionDrawer)
            QMetaObject::invokeMethod(sectionDrawer, "open");
        // Settings has its own column of sections: the page panel and its button step aside there
        // and come back elsewhere (the UX benchmark's round 5, `settings`: "two side columns").
        if (!narrow) {
            check(waitFor([&] {
                      return !shownNamed(window->contentItem(), u"sidebarTree"_s)
                             && !shownNamed(window->contentItem(), u"shellSidebarToggle"_s);
                  }),
                  "Settings shows no page panel and no button for it");
            app->navigate({{u"view"_s, u"journals"_s}});
            check(waitFor([&] {
                      return app->currentView() == u"journals" && shownNamed(window->contentItem(), u"sidebarTree"_s)
                             && shownNamed(window->contentItem(), u"shellSidebarToggle"_s);
                  }),
                  "leaving Settings brings the page panel back");
        }
        const auto sceneY = [&](const QString &name) {
            QQuickItem *item = shownItem(name);
            return item ? item->mapToScene(QPointF(0, 0)).y() : -1.0;
        };
        check(waitFor([&] {
                  const qreal favorites = sceneY(u"sidebarFavoritesHeader"_s);
                  const qreal pages = sceneY(u"sidebarPagesHeader"_s);
                  return favorites >= 0 && pages >= 0 && favorites < pages;
              }),
              "with Strony last the favourites come before the folder tree");
        settings->setSidebarSections({});
        check(waitFor([&] {
                  const qreal favorites = sceneY(u"sidebarFavoritesHeader"_s);
                  const qreal pages = sceneY(u"sidebarPagesHeader"_s);
                  return settings->sidebarSections() == defaults && favorites >= 0 && pages >= 0
                         && favorites > pages;
              }),
              "the default order comes back: the favourites after the folder tree");
        ws->setFavorite(starred, false);
        check(waitFor([&] { return !shownNamed(window->contentItem(), u"sidebarFavoritesHeader"_s); }),
              "no Favorites section without a starred page");
        if (narrow && sectionDrawer) {
            QMetaObject::invokeMethod(sectionDrawer, "close");
            waitFor([sectionDrawer] { return !sectionDrawer->property("visible").toBool(); });
        }
    }

    // Wide windows: the sidebar's button hides the page panel, the rail of views stays; the top
    // bar's search field opens the page switcher, ">" in it the command palette. The button stays
    // where it was (it does not jump under the pointer as the panel slides away and back): over
    // the panel's header, then over the top bar's start, which leave it room.
    if (!narrow) {
        QQuickItem *shellItem = appShell(window);
        QQuickItem *toggle = shownItem(u"shellSidebarToggle"_s);
        const auto revealed = [&](qreal share) {
            return shellItem && waitFor([&] { return qAbs(shellItem->property("sidebarReveal").toReal() - share) < 0.001; });
        };
        const auto place = [&] { return toggle ? toggle->mapToScene(QPointF(0, 0)) : QPointF(-1, -1); };
        const auto left = [&](const QString &name) {
            QQuickItem *item = shownNamed(window->contentItem(), name);
            return item ? item->mapToScene(QPointF(0, 0)).x() : -1.0;
        };
        revealed(1);
        // (Read once the header stays put — the same point on two looks 100 ms apart: leaving
        // Settings just above slides the page panel back in, and the reveal ends a frame before
        // the split lays the panel out again.)
        QPointF shownAt(-1, -1);
        qreal nameAt = -1;
        waitFor([&] {
            const QPointF nowAt = place();
            const qreal nowName = left(u"sidebarNotebookName"_s);
            const bool still = nowAt == shownAt && qAbs(nowName - nameAt) < 0.5;
            shownAt = nowAt;
            nameAt = nowName;
            if (!still)
                settle(100);
            return still;
        });
        check(toggle && activate(toggle) && waitFor([&] { return !shownNamed(window->contentItem(), u"sidebarTree"_s); })
                      && shownItem(u"shellRail"_s) && shownItem(u"sidebarNav_calendar"_s),
              "with the page panel hidden the rail of views stays");
        revealed(0);
        const QPointF hiddenAt = place();
        const qreal backAt = left(u"topBarBack"_s);
        const qreal toggleEnd = hiddenAt.x() + (toggle ? toggle->width() : 0);
        if (hiddenAt != shownAt || backAt < toggleEnd || nameAt < shownAt.x() + (toggle ? toggle->width() : 0))
            std::fprintf(stderr, "selftest: the panel's button at (%.1f, %.1f) shown, (%.1f, %.1f) hidden, ends at %.1f; "
                                 "the notebook's name at %.1f, Back at %.1f\n",
                         shownAt.x(), shownAt.y(), hiddenAt.x(), hiddenAt.y(), toggleEnd, nameAt, backAt);
        check(toggle && hiddenAt == shownAt, "the page panel's button stays in its place as the panel hides");
        check(toggle && nameAt >= shownAt.x() + toggle->width() && backAt >= toggleEnd,
              "the panel's header and the top bar leave the button room");
        check(toggle && activate(toggle)
                      && waitFor([&] { return shownNamed(window->contentItem(), u"sidebarTree"_s) != nullptr; }),
              "the page panel comes back");
        // (Once the split has laid the panel out again: the reveal ends a frame before that.)
        const bool returned = revealed(1) && waitFor([&] {
            return place() == shownAt && qAbs(left(u"sidebarNotebookName"_s) - nameAt) < 0.5;
        });
        if (!returned)
            std::fprintf(stderr, "selftest: the panel shown again: its button at (%.1f, %.1f), was (%.1f, %.1f); "
                                 "the notebook's name at %.1f, was %.1f\n",
                         place().x(), place().y(), shownAt.x(), shownAt.y(), left(u"sidebarNotebookName"_s), nameAt);
        check(returned, "the panel slides back where it was, its button still in place");

        // The new look (docs/REDESIGN.md): one rail in both modes. Agenci, after the views, opens
        // Code mode and the views stay on the rail; a view of the notebook leaves Code mode.
        {
            const QString view = app->currentView();
            settings->setNewLook(true);
            QQuickItem *agents = shownItem(u"railAgents"_s);
            check(agents != nullptr && !shownNamed(window->contentItem(), u"modeSwitch"_s),
                  "the new look's rail: Agenci among the views, no mode switch");
            // (Looked up at once: shownItem() waits for what it looks for.)
            const auto railShown = [&] {
                QQuickItem *r = shownNamed(window->contentItem(), u"shellRail"_s);
                return r != nullptr && shown(r);
            };
            check(agents && agents->property("shortcut").toString() == u"Ctrl+Shift+L"_s,
                  "the rail's Agents names its key (its tooltip)");
            // One navigation column (DESIGN.md "Layout" → "Agents"; UX benchmark round 3): in Agenci
            // the rail folds into the thread list's header — its views button opens the rail's places.
            check(agents && activate(agents) && waitFor([&] { return settings->appMode() == u"code"_s; })
                          && waitFor([&] { return !railShown() && shownNamed(window->contentItem(), u"codeViewsButton"_s); }),
                  "Agenci opens Code mode, the rail folded into the thread list's header");
            {
                QQuickItem *viewsButton = shownItem(u"codeViewsButton"_s);
                QQuickItem *toggleNow = shownItem(u"shellSidebarToggle"_s);
                check(viewsButton && toggleNow
                              && viewsButton->mapToScene(QPointF(0, 0)).x() >= toggleNow->mapToScene(QPointF(toggleNow->width(), 0)).x(),
                      "the views button sits after the sidebar's button, which keeps the window's corner");
                // Keyboard: the button takes the focus and opens its menu; every rail view is in it.
                if (viewsButton) {
                    viewsButton->forceActiveFocus(Qt::TabFocusReason);
                    sendKey(window, Qt::Key_Down);
                }
                check(waitFor([&] {
                          // (The menu itself is a popup, no item: its entries are looked for.)
                          for (const QString &name : {u"codeViews_journals"_s, u"codeViews_calendar"_s, u"codeViews_settings"_s,
                                                      u"codeViews_agents"_s, u"codeViews_theme"_s, u"codeViews_sync"_s})
                              if (!shownNamed(window->contentItem(), name))
                                  return false;
                          return true;
                      }),
                      "the views button opens the rail's places from the keyboard");
                QQuickItem *agentsItem = shownItem(u"codeViews_agents"_s);
                check(agentsItem && agentsItem->property("checked").toBool(), "Agents is the place checked there");
                closeMenus(window);
                // Hidden, the thread list gives the rail back; shown again, it folds anew.
                check(toggleNow && activate(toggleNow)
                              && waitFor([&] { return railShown() && shownNamed(window->contentItem(), u"sidebarNav_calendar"_s); }),
                      "the thread list hidden: the rail comes back");
                check(toggleNow && activate(toggleNow)
                              && waitFor([&] { return !railShown() && shownNamed(window->contentItem(), u"codeViewsButton"_s); }),
                      "the thread list shown again: the rail folds into it");
            }
            // Agenci's panel (the remake's review; mockup desktop-agents/chat-dark): named Agenci, not
            // Projects, its one main action a new conversation — Notes' or a project's: the AI's one
            // place (docs/UI.md "Code mode" → "Notes in Agenci"), no project needed.
            {
                QQuickItem *newConversation = shownItem(u"codeNewConversation"_s);
                const QString agentsName = QCoreApplication::translate("CodeSidebar", "Agents");
                QQuickItem *panelName = shownItem(u"codePanelName"_s);
                check(newConversation && panelName && panelName->property("text").toString() == agentsName,
                      "Agenci's panel is named Agenci, with a new conversation as its main action");
                check(newConversation && activate(newConversation)
                              && waitFor([&] { return app->currentRoute().value(u"new"_s).toBool(); }),
                      "a new conversation opens a new one, with or without a project");
                if (!app->currentRoute().value(u"new"_s).toBool())
                    std::fprintf(
                            stderr, "selftest: new conversation: %d projects, route %s, %d menus\n",
                            int(app->workspace()->projects()->count()),
                            qPrintable(QString::fromUtf8(QJsonDocument(QJsonObject::fromVariantMap(app->currentRoute()))
                                                                 .toJson(QJsonDocument::Compact))),
                            openMenus(window));
                closeMenus(window);
                // The AI chat is Agenci's: its conversations are the panel's Notes, its routes Agenci's
                // — a new one about a page there (the page goes along), with Notes or a project to
                // choose where it goes (Notes: a helper with the notebook; a project: an agent).
                const QString notesId = app->workspace()->projects()->notesId();
                check(waitFor([&] { return shownItem(u"codeProject_"_s + notesId) != nullptr; }),
                      "Agenci's panel lists Notes, the conversations about the notebook");
                app->navigate({{u"view"_s, u"chat"_s}, {u"new"_s, true}, {u"page"_s, u"Przepisy"_s}});
                check(waitFor([&] {
                          return app->currentView() == u"code"_s && settings->appMode() == u"code"_s
                                 && app->currentRoute().value(u"project"_s).toString() == notesId
                                 && app->currentRoute().value(u"page"_s).toString() == u"Przepisy"_s;
                      }),
                      "a new conversation of the AI chat opens in Agenci, about the notebook, its page kept");
                QQuickItem *page = nullptr;
                check(waitFor([&] {
                          page = shownItem(u"chatPage"_s);
                          return page && page->property("text").toString() == u"Przepisy"_s;
                      }),
                      "the page that goes along is in Agenci's composer");
                QQuickItem *where = shownItem(u"codeProjectChip"_s);
                check(where && activate(where) && waitFor([&] { return shownItem(u"codeProjectPickNotes"_s) != nullptr; }),
                      "a new conversation's place offers Notes beside the projects");
                closeMenus(window);
                app->navigate({{u"view"_s, u"code"_s}});
                waitFor([&] { return app->currentView() == u"code"_s; });
            }
            // Settings opened from there keep Code mode, but the rail says where you are. (After the
            // panel's checks: back in Code mode its panel slides in again, its buttons moving.)
            app->navigate({{u"view"_s, u"settings"_s}});
            const auto openViews = [&] {
                QQuickItem *button = shownItem(u"codeViewsButton"_s);
                return button && activate(button) && waitFor([&] { return shownItem(u"codeViews_settings"_s) != nullptr; });
            };
            {
                const bool opened = waitFor([&] { return app->currentView() == u"settings"_s && settings->appMode() == u"code"_s; })
                                    && openViews();
                QQuickItem *settingsItem = opened ? shownItem(u"codeViews_settings"_s) : nullptr;
                QQuickItem *agentsItem = opened ? shownItem(u"codeViews_agents"_s) : nullptr;
                check(settingsItem && agentsItem && settingsItem->property("checked").toBool()
                              && !agentsItem->property("checked").toBool(),
                      "Settings opened in Code mode: the views menu marks Settings, not Agenci");
            }
            closeMenus(window);
            app->navigate({{u"view"_s, u"code"_s}});
            waitFor([&] { return app->currentView() == u"code"_s; });
            QQuickItem *calendar = openViews() ? shownItem(u"codeViews_calendar"_s) : nullptr;
            check(calendar && activate(calendar)
                          && waitFor([&] { return settings->appMode() == u"notes"_s && app->currentView() == u"calendar"_s; })
                          && waitFor([&] { return railShown(); }),
                  "a view of the notebook from the views menu leaves Code mode, the rail back");
            // The status bar (docs/REDESIGN.md "Status bar"): the next reminder — when, how soon — in
            // amber, a button to its note (the sample's, tomorrow at 18:00).
            {
                const QVariantMap next = app->workspace()->reminders()->next();
                const QString path = next.value(u"path"_s).toString();
                QQuickItem *alarm = nullptr;
                check(!path.isEmpty() && waitFor([&] {
                    alarm = shownItem(u"statusBarAlarm"_s);
                    return alarm != nullptr;
                }),
                      "the new look's status bar shows the next reminder");
                check(alarm && activate(alarm) && waitFor([&] {
                          return app->currentView() == u"page"_s
                                 && app->currentRoute().value(u"path"_s).toString() == path;
                      }),
                      "a click on it opens its note");
            }
            settings->setNewLook(false);
            app->navigate({{u"view"_s, view}});
            check(waitFor([&] { return shownItem(u"modeSwitch"_s) != nullptr && app->currentView() == view; }),
                  "the old look's rail again, with its mode switch");
            // (The pointer off the rail, the rail narrow again: the steps after it rest there anew.)
            if (!touch)
                mouseMove(window, QPointF(window->width() / 2.0, window->height() / 2.0));
            // (Its width animates from the new look's back to the old one's: once it rests.)
            QQuickItem *surface = shownItem(u"railSurface"_s);
            QQuickItem *railNow = shownItem(u"shellRail"_s);
            waitFor([&] {
                if (!surface || !railNow)
                    return false;
                const qreal before = railNow->width();
                uidriver::settle(150);
                return railNow->width() == before && surface->width() == before;
            });
        }

        // The rail widens over the page panel with the views' names while the pointer rests on
        // it, nothing beside it moves; it narrows once the pointer leaves. Switched off it stays
        // narrow (the names are tooltips). Not on touch screens: no pointer to rest.
        QQuickItem *railItem = shownItem(u"shellRail"_s);
        QQuickItem *railSurface = shownItem(u"railSurface"_s);
        QQuickItem *calendarEntry = shownItem(u"sidebarNav_calendar"_s);
        QQuickItem *tree = shownItem(u"sidebarTree"_s);
        // A count on a view's icon (the flashcards to study) sits on the icon's top-right corner
        // with a ring of the rail's colour, not over the icon (UX benchmark round 7, `open-edit`,
        // `daily`: "the 10-badge on the rail overlaps its icon").
        if (!touch && railSurface) {
            QQuickItem *badge = findShownNamed(railSurface, u"railBadge"_s);
            QQuickItem *ring = badge ? findShownNamed(badge, u"railBadgeRing"_s) : nullptr;
            if (badge && ring && badge->parentItem()) {
                QQuickItem *button = badge->parentItem();
                const qreal iconSize = qmlEngine(window->contentItem())
                                               ->singletonInstance<QObject *>("Brulion", "Theme")
                                               ->property("iconSize").toReal();
                // The icon's box in its button (centred in the button's square).
                const QRectF icon((button->height() - iconSize) / 2, (button->height() - iconSize) / 2, iconSize, iconSize);
                const QRectF box(badge->x(), badge->y(), badge->width(), badge->height());
                const QRectF over = icon.intersected(box);
                std::fprintf(stderr, "selftest: the rail's badge over its icon: %.0f × %.0f px\n", over.width(), over.height());
                check(over.width() <= 8 && over.height() <= 6 && box.right() > icon.right() && box.top() < icon.top()
                              && ring->property("border").value<QObject *>()
                              && ring->property("border").value<QObject *>()->property("color").value<QColor>()
                                         == railSurface->property("color").value<QColor>(),
                      "the rail's count sits on its icon's top-right corner, ringed in the rail's colour");
                const QRectF inRail = badge->mapRectToItem(railSurface, QRectF(0, 0, badge->width(), badge->height()));
                check(inRail.right() <= railSurface->width() - 1, "the rail's count stays inside the rail");
            } else {
                std::fprintf(stderr, "selftest: no count on the rail: its badge not checked\n");
            }
        }
        if (!touch && railItem && railSurface && calendarEntry && tree) {
            const qreal narrowWidth = railItem->width();
            // (Where the page panel rests: it may still be ending its slide back above.)
            qreal treeX = -1;
            uidriver::waitFor(
                    [&] {
                        const qreal now = tree->mapToScene(QPointF(0, 0)).x();
                        const bool still = now == treeX;
                        treeX = now;
                        if (!still)
                            uidriver::settle(100);
                        return still;
                    },
                    3000);
            const QPointF onCalendar = calendarEntry->mapToScene(QPointF(calendarEntry->width() / 2, calendarEntry->height() / 2));
            // (It must move over the rail: one event is where it came in.)
            mouseMove(window, onCalendar - QPointF(0, 6));
            mouseMove(window, onCalendar);
            check(waitFor([&] { return railSurface->width() >= 200 && calendarEntry->width() > narrowWidth; }),
                  "the pointer resting on the rail widens it with the views' names");
            const qreal treeNow = tree->mapToScene(QPointF(0, 0)).x();
            if (treeNow != treeX)
                std::fprintf(stderr, "selftest: the page panel's tree at x %.2f, was %.2f (the rail %.1f wide)\n",
                             treeNow, treeX, railItem->width());
            check(treeNow == treeX, "the widened rail lies over the page panel: nothing beside it moves");
            // All of it: no strip of the panel left beside the names (UX benchmark round 3).
            const qreal panelRight = tree->mapToScene(QPointF(tree->width(), 0)).x();
            const qreal railRight = railSurface->mapToScene(QPointF(railSurface->width(), 0)).x();
            check(waitFor([&] {
                      return railSurface->mapToScene(QPointF(railSurface->width(), 0)).x() >= panelRight - 1;
                  }),
                  qPrintable(u"the widened rail covers the whole page panel (rail to %1, panel to %2)"_s.arg(railRight).arg(panelRight)));
            // A click on a name over the page panel is the rail's (its items take the pointer
            // there, not the page panel under them).
            const QPointF onName = calendarEntry->mapToScene(QPointF(calendarEntry->width() - 30, calendarEntry->height() / 2));
            check(onName.x() > narrowWidth + 40, "the calendar's row reaches over the page panel");
            mouseClick(window, onName);
            check(waitFor([&] { return app->currentView() == u"calendar"; }), "a click on a view's name opens it");
            app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"appearance"_s}});
            waitFor([&] { return app->currentView() == u"settings"; });
            mouseMove(window, QPointF(window->width() - 40, window->height() / 2));
            check(waitFor([&] { return railSurface->width() == narrowWidth && railItem->width() == narrowWidth; }),
                  "leaving it narrows it again");
            // Tab into it keeps its one look (the UX benchmark's round 5, `keyboard`: a labelled
            // list over the page panel, then the icons beside the tree, "a jarring layout change"):
            // narrow, the page panel shown, the focused view named by its tooltip.
            calendarEntry->forceActiveFocus(Qt::TabFocusReason);
            settle(400);
            check(calendarEntry->property("visualFocus").toBool() && railSurface->width() == narrowWidth
                          && calendarEntry->property("showToolTip").toBool(),
                  "the keyboard's focus in the rail leaves it narrow, the view named by its tooltip");
            // That tooltip stays in the rail's column, under the icon, clear of the page panel's
            // titles (the UX benchmark's round 6, `keyboard`: beside the icon it "covers the
            // sidebar's 'Learning' row").
            {
                const QString name = calendarEntry->property("label").toString();
                QQuickItem *tipText = nullptr;
                check(waitFor([&] {
                          tipText = findShown(window->contentItem(), [&](QQuickItem *i) {
                              if (!isA(i, "QQuickText") || i->property("text").toString() != name)
                                  return false;
                              for (const QQuickItem *p = i->parentItem(); p; p = p->parentItem()) // in a popup
                                  if (isA(p, "QQuickPopupItem"))
                                      return true;
                              return false;
                          });
                          return tipText != nullptr;
                      }, 3000),
                      "the focused view's tooltip shows");
                if (tipText) {
                    const QRectF tip = tipText->mapRectToScene(QRectF(0, 0, tipText->width(), tipText->height()));
                    const qreal railEdge = railSurface->mapToScene(QPointF(railSurface->width(), 0)).x();
                    const QRectF icon = calendarEntry->mapRectToScene(QRectF(0, 0, calendarEntry->width(), calendarEntry->height()));
                    // (Label size with 4 px beside it: "Calendar" ends short of the panel's titles —
                    // round 7, `keyboard`: at 12 px it "overlaps the sidebar edge".)
                    check(tip.top() >= icon.bottom() && tip.right() <= railEdge + 12,
                          qPrintable(u"the keyboard's tooltip is under the icon, in the rail's column (to x %1, the rail to %2)"_s
                                         .arg(tip.right()).arg(railEdge)));
                }
            }
            // (The keyboard out of the rail again: its tooltip would take the next clicks.)
            if (QQuickItem *view = findShown(window->contentItem(), [](QQuickItem *i) { return isA(i, "SettingsView"); }))
                view->forceActiveFocus();
            check(waitFor([&] { return !calendarEntry->property("visualFocus").toBool(); }), "the keyboard leaves the rail");
            settle(200);
            settings->setRailExpands(false);
            mouseMove(window, onCalendar - QPointF(0, 6));
            mouseMove(window, onCalendar);
            settle(500);
            check(railSurface->width() == narrowWidth, "with “Names beside the views' icons” off the rail stays narrow");
            mouseMove(window, QPointF(window->width() - 40, window->height() / 2));
            settings->setRailExpands(true);
        } else if (!touch) {
            check(false, "the rail, its surface, the calendar's entry and the page tree are shown");
        }

        // The rail's sync status: a click syncs now with a sync engine, opens the sync center
        // without one.
        if (!app->syncAvailable()) {
            app->setSyncAvailable(true);
            int syncs = 0;
            const QMetaObject::Connection counting =
                QObject::connect(app, &AppController::syncRequested, app, [&syncs] { ++syncs; });
            check(activate(shownItem(u"railSync"_s)) && waitFor([&] { return syncs == 1; })
                          && app->currentView() == u"settings",
                  "a click on the rail's sync status syncs now");
            QObject::disconnect(counting);
            app->setSyncAvailable(false);
            check(activate(shownItem(u"railSync"_s)) && waitFor([&] { return app->currentView() == u"sync"; }),
                  "without a sync engine it opens the sync center");
            app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"appearance"_s}});
            waitFor([&] { return app->currentView() == u"settings"; });
        }

        // (The switcher and the palette are made the first time they open.)
        QObject *switcher = nullptr;
        QObject *palette = nullptr;
        check(activate(shownItem(u"topBarSearchField"_s)) && waitFor([&] {
                  switcher = window->findChild<QObject *>(u"shellSwitcher"_s);
                  return switcher && switcher->property("opened").toBool();
              }),
              "the top bar's search field opens the page switcher");
        sendKey(window, Qt::Key_Greater, Qt::ShiftModifier, u">"_s);
        check(switcher && waitFor([&] {
                  palette = window->findChild<QObject *>(u"shellPalette"_s);
                  return palette && palette->property("opened").toBool() && !switcher->property("visible").toBool();
              }),
              "“>” in it turns to the command palette");
        if (palette)
            QMetaObject::invokeMethod(palette, "close");
        if (palette)
            waitFor([palette] { return !palette->property("visible").toBool(); });
    }

    // The bottom navigation's fourth slot: Graph instead of Tasks.
    check(shownItem(u"bottomNavSlot_4"_s) != nullptr && activate(shownItem(u"bottomNavSlot_3"_s)),
          "the bottom navigation's five slots are listed");
    check(activate(shownItem(u"bottomNavChoice_graph"_s)), "a slot's menu lists the views");
    check(waitFor([&] {
              return settings->bottomNavTabs()
                     == QStringList{u"journals"_s, u"allPages"_s, u"search"_s, u"graph"_s, u"calendar"_s};
          }),
          "a view picked in a slot's menu takes the slot");
    if (narrow)
        check(shownItem(u"bottomNav_graph"_s) != nullptr
                      && !findShownNamed(window->contentItem(), u"bottomNav_tasks"_s),
              "the phone's bottom bar shows the view picked");
    // The view already in the slot, picked again: its menu still shows it checked.
    closeMenus(window);
    activate(shownItem(u"bottomNavSlot_3"_s));
    activate(shownItem(u"bottomNavChoice_graph"_s));
    closeMenus(window);
    activate(shownItem(u"bottomNavSlot_3"_s));
    {
        QQuickItem *again = shownItem(u"bottomNavChoice_graph"_s);
        check(again && again->property("checked").toBool(),
              "picking the slot's own view again keeps it checked in the menu");
    }
    closeMenus(window);

    if (narrow) {
        app->navigate({{u"view"_s, u"journals"_s}});
        check(waitFor([&] { return app->currentView() == u"journals"; })
                      && !window->findChild<QQuickItem *>(u"shellCaptureButton"_s),
              "no quick capture + on the top bar (the palette and Ctrl+Shift+N have it)");
        // Larger text (Appearance → Text size: Larger): the current view's name in its pill stays
        // whole (the other items are icons; the pill takes the room they leave).
        QQuickItem *bar = window->findChild<QQuickItem *>(u"shellBottomNav"_s);
        const qreal scale = settings->fontScale();
        settings->setFontScale(1.3);
        QString cut;
        int labels = 0;
        const bool whole = bar && waitFor([&] {
            cut.clear();
            labels = 0;
            bool scaled = true;
            const QList<QQuickItem *> items = uidriver::allItems(bar);
            for (QQuickItem *item : items) {
                if (!item->inherits("QQuickText") || !shown(item))
                    continue;
                ++labels;
                scaled = scaled && item->property("font").value<QFont>().pixelSize() == qRound(13 * 1.3);
                if (item->property("truncated").toBool())
                    cut += item->property("text").toString() + u' ';
            }
            return labels == 1 && scaled && cut.isEmpty();
        });
        if (!whole)
            std::fprintf(stderr, "selftest: bottom bar labels %d, cut: %s\n", labels, qPrintable(cut));
        check(whole, "at a larger text size the current view's name in the bottom bar stays whole");
        settings->setFontScale(scale);

        // The new look's nav pill (docs/ATRAMENT.md "The shell in the new look", steps 2 and 3):
        // the person's own tabs keep their first four (Graph picked above). Never chosen: Dziennik,
        // Zadania, Szukaj, Agenci; Agenci opens Code mode and is current there; a view of the
        // notebook leaves Code mode.
        {
            const QStringList tabs = settings->bottomNavTabs();
            settings->setNewLook(true);
            app->navigate({{u"view"_s, u"journals"_s}});
            check(waitFor([&] {
                      return app->currentView() == u"journals" && shownItem(u"bottomNav_graph"_s)
                             && !findShownNamed(window->contentItem(), u"bottomNav_calendar"_s)
                             && !findShownNamed(window->contentItem(), u"bottomNav_code"_s);
                  }),
                  "a person's own tabs: their first four");
            settings->setBottomNavTabs(AppSettings::defaultBottomNavTabs());
            QQuickItem *agents = nullptr;
            check(waitFor([&] {
                      agents = shownItem(u"bottomNav_code"_s);
                      return agents && shownItem(u"bottomNav_tasks"_s)
                             && !findShownNamed(window->contentItem(), u"bottomNav_allPages"_s);
                  }),
                  "never chosen: Dziennik, Zadania, Szukaj, Agenci");
            check(agents && activate(agents) && waitFor([&] {
                      agents = shownItem(u"bottomNav_code"_s);
                      return settings->appMode() == u"code"_s && agents && agents->property("current").toBool();
                  }),
                  "Agenci opens Code mode and is current there");
            // Settings opened from there keep Code mode (the route decides the mode only for the
            // notebook's views and Code's), but the pill says where you are: no Agenci there.
            app->navigate({{u"view"_s, u"settings"_s}});
            check(waitFor([&] {
                      QQuickItem *tab = shownItem(u"bottomNav_code"_s);
                      return app->currentView() == u"settings"_s && settings->appMode() == u"code"_s && tab
                             && !tab->property("current").toBool();
                  }),
                  "Settings opened in Code mode: Agenci is not the pill's current tab");
            app->navigate({{u"view"_s, u"code"_s}});
            waitFor([&] { return app->currentView() == u"code"_s; });
            // One bar: a thread's composer (a new one's too) takes the bottom, the pill hides.
            const QVariantMap codeRoute = app->currentRoute();
            const bool threadOpen =
                    codeRoute.value(u"new"_s).toBool() || !codeRoute.value(u"path"_s).toString().isEmpty();
            check(waitFor([&] { return (bar && shown(bar)) == !threadOpen; }),
                  "the pill hides while a thread's composer is open, not over Code mode's list");
            app->navigate({{u"view"_s, u"code"_s}});
            QQuickItem *journal = shownItem(u"bottomNav_journals"_s);
            check(journal && activate(journal) && waitFor([&] { return settings->appMode() == u"notes"_s; }),
                  "a view of the notebook in the pill leaves Code mode");
            settings->setNewLook(false);
            settings->setBottomNavTabs(tabs);
        }
        app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"appearance"_s}});
    }

    // Back to the default look (the visibility of elements stays): the end of the Appearance card,
    // asked first (no undo), then the default coral.
    {
        QQuickItem *reset = shownItem(u"resetAppearance"_s);
        QQuickItem *card = reset;
        while (card && card->objectName() != u"settingsAppearance")
            card = card->parentItem();
        check(card != nullptr, "\"Restore the default look…\" is in the Appearance card");
        activate(reset);
        const QString restoreText = QCoreApplication::translate("SettingsView", "Restore");
        QQuickItem *restoreButton = nullptr;
        check(waitFor([&] { return (restoreButton = findButton(window->contentItem(), restoreText)) != nullptr; })
                      && settings->accentColor() == u"custom",
              "\"Restore the default look…\" asks first (nothing restored yet)");
        settle(250);
        if (restoreButton)
            tapOrClick(window, pointIn(restoreButton), touch);
        check(waitFor([&] {
                  return settings->accentColor() == u"coral"
                         && (color("accent") == u"#ff7a66" || color("accent") == u"#c4422f");
              }),
              "its “Restore” brings the default coral back");
    }

    // Themes (docs/UI.md "Look & feel"): the look saved as a theme page is listed under Themes; a
    // tap on it applies it — the notebook's choice, its tokens the theme's bottom layer —, "None"
    // takes it away. The page goes to the trash again.
    {
        ThemePages *themes = app->themePages();
        const QVariantMap before = ui::ThemeOverrides::instance()->tokens(dark);
        const QString page = themes->exportCurrent();
        check(!page.isEmpty() && waitFor([&] { return themes->isThemePage(page) && themes->count() >= 1; }),
              "\"Save the look as a theme page\" makes a theme page, and the list has it");
        // Its row: the first of the list when it is the notebook's only theme page.
        int index = -1;
        const QVariantList rows = themes->pages();
        for (qsizetype i = 0; i < rows.size(); ++i)
            if (rows[i].toMap().value(u"path"_s).toString() == page)
                index = int(i);
        const QString rowName = u"themePage_%1"_s.arg(index);
        QQuickItem *row = index >= 0 ? shownItem(rowName) : nullptr;
        // (The list's rows are made again when it changes: the row is found anew, not kept.)
        const auto selectedRow = [&] {
            QQuickItem *now = shownNamed(window->contentItem(), rowName);
            return now && now->property("selected").toBool();
        };
        check(row != nullptr && shownItem(u"themePage_none"_s) != nullptr && shownItem(u"themePagesExport"_s) != nullptr,
              "Appearance → Themes lists the theme page next to None, with \"Save the look as a theme page\"");
        check(activate(row) && waitFor([&] {
                  return themes->current() == page
                         && app->workspace()->vaultConfig().value(u"themePage"_s).toString() == page
                         && !ui::ThemeOverrides::instance()->tokens(dark).value(u"bg"_s).toString().isEmpty()
                         && selectedRow();
              }),
              "a tap on a theme page applies it as the notebook's theme (its row selected)");
        check(activate(shownItem(u"themePage_none"_s)) && waitFor([&] {
                  return themes->current().isEmpty() && ui::ThemeOverrides::instance()->tokens(dark) == before;
              }),
              "None takes the theme page away");
        app->workspace()->deletePage(page);
        waitFor([&] { return !themes->isThemePage(page); });
    }

    // Settings → Editor → Font → "Other…" opens the picker; cancelled, the selection stays on the
    // serif / sans-serif choice, and "Other…" opens the picker again. A missing family names the
    // font used instead.
    app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"editor"_s}});
    // The text width: Normal (680 px, about 85 characters) by default.
    {
        QQuickItem *width = shownItem(u"editorWidthSetting"_s);
        check(width && settings->editorWidth() == 680 && width->property("currentIndex").toInt() == 1
                      && width->property("currentValue").toInt() == 680,
              "Edytor → Szerokość tekstu: Normalna (680 px) by default");
    }
    if (QQuickItem *fontSetting = shownItem(u"editorFontSetting"_s)) {
        uidriver::scrollIntoView(window, fontSetting);
        // The picker of the settings view shown (a window can hold more than one settings view).
        const auto openPicker = [window]() -> QObject * {
            const QList<QObject *> popups = uidriver::openPopups(window);
            const auto it =
                    std::ranges::find_if(popups, [](QObject *p) { return p->objectName() == u"fontPickerDialog"; });
            return it != popups.cend() ? *it : nullptr;
        };
        QObject *fontPicker = nullptr;
        bool stays = true;
        for (int round = 0; round < 2 && stays; ++round) {
            uidriver::callQml(fontSetting, "select", {2});
            stays = waitFor([&] {
                fontPicker = openPicker();
                return fontPicker && fontPicker->property("opened").toBool();
            });
            if (fontPicker) {
                QMetaObject::invokeMethod(fontPicker, "close");
                stays = waitFor([&] { return !openPicker(); }) && stays;
            }
            stays = stays && fontSetting->property("currentValue").toString() == settings->editorFont();
        }
        check(stays, "\"Other…\" opens the font picker; cancelled, the font selection does not move");
        QQuickItem *fontRow = shownItem(u"editorFontRow"_s);
        settings->setEditorFont(u"serif"_s);
        settings->setEditorFontFamily(u"Łódź Nieobecna Ś"_s);
        const QString serifNote = fontRow ? fontRow->property("description").toString() : QString();
        settings->setEditorFont(u"sans"_s);
        const QString sansNote = fontRow ? fontRow->property("description").toString() : QString();
        check(fontRow && serifNote.contains(u"Łódź Nieobecna Ś"_s) && sansNote.contains(u"Łódź Nieobecna Ś"_s)
                      && serifNote != sansNote && fontSetting->property("currentValue").toString() == u"other",
              "a missing editor font names the serif or sans-serif font used instead");
        settings->setEditorFontFamily(QString());
        settings->setEditorFont(u"sans"_s);
        check(fontSetting->property("currentValue").toString() == u"sans", "the font selection follows the settings");
    } else {
        check(false, "the editor settings show the font choice");
    }

    settings->setSidebarHidden({});
    settings->setBottomNavTabs({});
    settings->setCustomAccent(QString());
    closeMenus(window);
    app->goHome();
}

/// 3k. A name written with markup (a synced or imported file can be named anything without a "/",
///     so its tags stay open) is quoted as written by the dialogs: "Move …"'s title and the trash
///     confirmation show it as plain text, never as styled text (BDialog, BConfirmDialog). Windows
///     allows no "<" or ">" in file names: there entities stand for the markup.
void checkNamesWithMarkup(QQuickWindow *window, AppController *app, const Check &check)
{
#ifdef Q_OS_WIN
    const QString name = u"&lt;b&gt;Ważne &lt;i&gt;notatki"_s;
#else
    const QString name = u"<b>Ważne <i>notatki"_s;
#endif
    const QString path = name + u".md"_s;
    Workspace *ws = app->workspace();
    check(ws->writeFile(path, u"Treść.\n"_s) && waitFor([&] { return ws->exists(path); }),
          "a page named with markup is added to the notebook");
    // The shown text item that reads `text` exactly — in plain text (Text.PlainText is 0).
    const auto plainTextShown = [&](const QString &text) {
        QQuickItem *label = nullptr;
        waitFor([&] {
            label = findShown(window->contentItem(), [&](QQuickItem *item) {
                return item->inherits("QQuickText") && item->property("text").toString() == text;
            });
            return label != nullptr;
        });
        return label && label->property("textFormat").toInt() == 0;
    };
    const auto closeDialog = [&](QObject *dialog) {
        if (dialog)
            QMetaObject::invokeMethod(dialog, "close");
        waitFor([&] { return !dialog || !dialog->property("visible").toBool(); });
    };

    app->requestItemAction(u"move"_s, path);
    QObject *moveDialog = window->findChild<QObject *>(u"shellMoveDialog"_s);
    check(moveDialog && waitFor([&] { return moveDialog->property("opened").toBool(); })
                  && plainTextShown(QCoreApplication::translate("ShellMoveDialog", "Move “%1”").arg(name)),
          "the move dialog's title quotes a name with markup as written");
    closeDialog(moveDialog);

    // The trash confirmation names the page in a frame of its own (BConfirmDialog.subject), as written.
    app->requestItemAction(u"delete"_s, path);
    QObject *deleteDialog = window->findChild<QObject *>(u"shellDeleteDialog"_s);
    QQuickItem *subjectText = nullptr;
    check(deleteDialog && waitFor([&] { return deleteDialog->property("opened").toBool(); })
                  && (subjectText = waitNamed(window->contentItem(), u"confirmSubjectText"_s)) != nullptr
                  && subjectText->property("text").toString() == name
                  && subjectText->property("textFormat").toInt() == 0,
          "the trash confirmation shows a name with markup as written, in a frame of its own");
    closeDialog(deleteDialog);
    check(ws->exists(path) && ws->vault()->removePermanently(path), "the page named with markup is removed again");
    closeMenus(window);
    app->goHome();
}

/// 3k'. A long page's linked references are made only when the reader can reach them
///      (ContentBacklinks.visibleBottom, docs/PERFORMANCE.md "L7"): opened at its top, the section
///      far below counts them but lists none; scrolled to the end, they are listed and shown.
void checkReferencesOutOfReach(QQuickWindow *window, AppController *app, const Check &check)
{
    Workspace *ws = app->workspace();
    const QString page = u"Długa strona referencji.md"_s;
    const QString linking = u"Odnośnik do długiej.md"_s;
    QString blocks;
    for (int i = 0; i < 400; ++i)
        blocks += u"- Akapit %1: zażółć gęślą jaźń, dłuższy tekst, żeby strona była wysoka\n"_s.arg(i);
    check(ws->writeFile(page, blocks) && ws->writeFile(linking, u"- Tutaj jest [[Długa strona referencji]] z łódką\n"_s)
                  && waitFor([&] { return ws->exists(page) && ws->exists(linking); }),
          "a 400-block page and a note linking to it are added");
    app->openPage(page);
    QQuickItem *editor = waitLoadedEditor(window->contentItem(), u"pageEditor"_s, page);
    // This page's own section (the views left before may still exist: deleted later).
    QQuickItem *pageView = editor ? editor->parentItem() : nullptr;
    auto *refs = pageView ? pageView->findChild<QQuickItem *>(u"pageReferences"_s) : nullptr;
    const auto refRowShown = [&] {
        return findShown(window->contentItem(),
                         [](QQuickItem *item) {
                             return item->objectName() == u"contentRefRow"_s
                                    && item->property("plain").toString().contains(u"łódką"_s);
                         })
               != nullptr;
    };
    check(editor && refs && waitFor([&] { return refs->property("linkedCount").toInt() == 1; }),
          "the long page's references are counted at once");
    settle(300);
    check(refs && refs->property("revealed").toInt() == 0 && !refRowShown(),
          "but none is listed while they are far below the first screen");
    auto *list = editor ? editor->property("listView").value<QQuickItem *>() : nullptr;
    if (list) {
        QMetaObject::invokeMethod(list, "positionViewAtEnd");
        QMetaObject::invokeMethod(list, "forceLayout");
    }
    check(list && waitFor([&] { return refs->property("revealed").toInt() > 0 && refRowShown(); }),
          "scrolled to the end, the reference is listed and shown");
    app->goHome();
    waitFor([&] { return app->currentView() == u"journals"; });
    check(ws->vault()->removePermanently(page) && ws->vault()->removePermanently(linking),
          "the long page and its referrer are removed again");
}

/// 3l. A language switched at run time reaches the frame's dates: the tree's daily notes are
///     labelled in the new language (their binding reads DatesHelper.locale: a method call alone is
///     not tracked, and the days kept the old language). Desktop: the sidebar's tree. The language
///     is put back.
void checkLanguageFollows(QQuickWindow *window, AppController *app, const Check &check)
{
    if (window->width() < 900)
        return;
    QQuickItem *shellItem = appShell(window);
    if (!shellItem) {
        check(false, "the shell is shown");
        return;
    }
    const auto evaluate = [&](const QString &js) {
        QQmlExpression expression(qmlContext(shellItem), shellItem, js);
        const QVariant value = expression.evaluate();
        if (expression.hasError())
            std::fprintf(stderr, "selftest: %s\n", qPrintable(expression.error().toString()));
        return value;
    };
    const QString journal = app->workspace()->journalPath(app->today(0));
    app->requestItemAction(u"reveal"_s, journal);
    const auto dayRow = [&]() -> QQuickItem * {
        QQuickItem *list = shownNamed(window->contentItem(), u"sidebarTree"_s);
        return list ? findShown(list,
                                [&](QQuickItem *item) {
                                    return item->property("isDir").isValid()
                                           && item->property("path").toString() == journal;
                                })
                    : nullptr;
    };
    QQuickItem *row = nullptr;
    QString before;
    check(waitFor([&] {
              row = dayRow();
              before = row ? row->property("text").toString() : QString();
              return !before.isEmpty();
          }),
          "today's daily note is in the tree");
    const QString language = evaluate(u"DevTools.language"_s).toString();
    const QString other = language == u"en" ? u"pl"_s : u"en"_s;
    evaluate(u"DevTools.setLanguage(\"%1\")"_s.arg(other));
    QString after;
    const bool switched = waitFor([&] {
        row = dayRow();
        after = row ? row->property("text").toString() : QString();
        return !after.isEmpty() && after != before;
    });
    if (!switched || !after.contains(other == u"en" ? u"Oct"_s : u"paź"_s))
        std::fprintf(stderr, "selftest: the day's label: %s, then %s\n", qPrintable(before), qPrintable(after));
    check(switched && after.contains(other == u"en" ? u"Oct"_s : u"paź"_s),
          "the tree's daily notes are labelled in the language switched to");
    evaluate(u"DevTools.setLanguage(\"%1\")"_s.arg(language));
    check(waitFor([&] { return (row = dayRow()) && row->property("text").toString() == before; }),
          "and in the first language again");
    app->goHome();
}

/// 0a. Ready at once — the default ("Save memory" off; docs/PERFORMANCE.md "Ready at once"): after
///     the start every view of the navigation is built in the background, hidden, and away — another
///     program in front, then the window hidden — and back, they are all still there, the same
///     objects; only the system's word that memory is low lets them go.
/// 0a'. The notes opened last stay as views of their own while everything is kept (ShellRouteView
///      `keepsPages`; docs/PERFORMANCE.md "Ready at once"): back to one, the same view, scrolled
///      where it was; "Save memory" lets the hidden ones go.
void checkPagesKept(QQuickItem *mainPane, QQuickItem *routeView, AppController *app, const Check &check)
{
    const QString first = u"Projekty/Remont mieszkania.md"_s;
    const QString second = u"Projekty/Przepisy.md"_s;
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, first}});
    QQuickItem *a = nullptr;
    waitFor([&] { return (a = shownPageView(mainPane, first)) != nullptr && pageScroll(a) >= 0; });
    // (Scrolled a little, where the page lets it: the place it is kept with.)
    auto *editor = a ? a->findChild<QQuickItem *>(u"pageEditor"_s) : nullptr;
    auto *list = editor ? editor->property("listView").value<QQuickItem *>() : nullptr;
    waitFor([&] { return list && list->property("contentHeight").toReal() > list->height() + 120; });
    if (list)
        list->setProperty("contentY", list->property("contentY").toReal() + 100);
    const qreal scrolled = pageScroll(a);
    app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, second}});
    QQuickItem *b = nullptr;
    waitFor([&] { return (b = shownPageView(mainPane, second)) != nullptr; });
    check(a && b && b != a && pageViewsIn(mainPane).contains(a) && !a->isVisible(),
          "another note opened, the one before stays, hidden, as a view of its own");
    app->navigate({{u"view"_s, u"tasks"_s}});
    waitFor([&] { return app->currentView() == u"tasks"; });
    check(b && pageViewsIn(mainPane).contains(b) && !b->isVisible(), "a kept view shown, the note left stays too");
    app->back();
    check(waitFor([&] { return b && shownPageView(mainPane, second) == b; }), "back to the note: the same view");
    app->back();
    check(waitFor([&] { return a && shownPageView(mainPane, first) == a; }) && scrolled > 0
                  && qAbs(pageScroll(a) - scrolled) < 1,
          "back to the first note: the same view, scrolled where it was");
    app->goHome();
    waitFor([&] { return app->currentView() == u"journals"; });
    ui::MemoryPolicy *policy = ui::MemoryPolicy::instance();
    policy->setSavesMemory(true);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    QStringList kept;
    QMetaObject::invokeMethod(routeView, "keptPages", qReturnArg(kept));
    check(kept.isEmpty() && pageViewsIn(mainPane).isEmpty(), "“Save memory” lets the hidden notes go");
    policy->setSavesMemory(false);
}

void checkReadyAtOnce(QQuickWindow *window, AppController *app, const Check &check)
{
    auto *mainPane = window->findChild<QQuickItem *>(u"shellMainPane"_s);
    ui::MemoryPolicy *policy = ui::MemoryPolicy::instance();
    if (!mainPane || !policy) {
        check(false, "the main pane and the memory policy exist");
        return;
    }
    check(!policy->savesMemory() && policy->keepsEverything(), "by default nothing is let go for memory");
    const QStringList types{u"TasksView"_s, u"CalendarView"_s, u"AllPagesView"_s, u"SearchView"_s, u"TagsView"_s,
                            u"GraphView"_s, u"SettingsView"_s, u"CodeView"_s,     u"JournalsView"_s};
    const auto views = [&] {
        QHash<QString, QQuickItem *> out;
        std::function<void(QQuickItem *)> visit = [&](QQuickItem *item) {
            for (const QString &type : types) {
                if (!out.contains(type) && isA(item, type.toLatin1().constData()))
                    out.insert(type, item);
            }
            const QList<QQuickItem *> children = item->childItems();
            for (QQuickItem *child : children)
                visit(child);
        };
        visit(mainPane);
        return out;
    };
    QHash<QString, QQuickItem *> built;
    const bool all = waitFor(
            [&] {
                built = views();
                return built.size() == types.size();
            },
            60000);
    if (!all) {
        QStringList missing;
        for (const QString &type : types) {
            if (!built.contains(type))
                missing.append(type);
        }
        std::fprintf(stderr, "selftest: not built ahead: %s\n", qPrintable(missing.join(u", "_s)));
    }
    check(all && app->currentView() == u"journals", "every view of the navigation is built ahead after the start");
    // (And the build-ahead is done: nothing more to build.)
    QQuickItem *routeView = nullptr;
    std::function<void(QQuickItem *)> findRoute = [&](QQuickItem *item) {
        if (!routeView && isA(item, "ShellRouteView"))
            routeView = item;
        const QList<QQuickItem *> children = item->childItems();
        for (QQuickItem *child : children)
            findRoute(child);
    };
    findRoute(mainPane);
    check(routeView && waitFor([&] { return routeView->property("_preloaded").toBool(); }, 15000),
          "and building ahead has finished");
    policy->setAway(true, false);
    policy->setAway(true, true);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    policy->setAway(false, false);
    policy->setFollowsApplication(true);
    settle(50);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    check(all && views() == built, "away and back, every view is still there, the same");
    checkPagesKept(mainPane, routeView, app, check);
}

/// 0b. Views are kept, not hoarded (ShellRouteView, ViewKeeper, MemoryPolicy; docs/PERFORMANCE.md
///     "Memory: only what is in use"). Nothing but the view the user went to last is built ahead —
///     on a first start none. A view of the bottom navigation stays, hidden, once shown, and is
///     the same one when it is shown again; a pane holds three hidden ones, the most recently shown.
///     The view built ahead exists, hidden, before it is opened, leaves the keyboard alone, and
///     takes it when it is shown.
void checkViewsKept(QQuickWindow *window, AppController *app, const Check &check)
{
    auto *mainPane = window->findChild<QQuickItem *>(u"shellMainPane"_s);
    if (!mainPane) {
        check(false, "the main pane exists");
        return;
    }
    const auto viewIn = [mainPane](const char *type) {
        QQuickItem *found = nullptr;
        std::function<void(QQuickItem *)> visit = [&](QQuickItem *item) {
            if (found)
                return;
            if (isA(item, type)) {
                found = item;
                return;
            }
            const QList<QQuickItem *> children = item->childItems();
            for (QQuickItem *child : children)
                visit(child);
        };
        visit(mainPane);
        return found;
    };
    QQuickItem *routeView = viewIn("ShellRouteView");
    if (!routeView) {
        check(false, "the main pane has its route view");
        return;
    }
    const auto hidden = [routeView] { return routeView->property("hiddenViews").toStringList(); };
    const auto show = [&](const QString &view) {
        app->navigate({{u"view"_s, view}});
        waitFor([&] { return app->currentView() == view; });
        settle(30);
    };

    // A first start: the build-ahead had its turn, and built nothing.
    check(waitFor([&] { return routeView->property("_preloaded").toBool(); }, 15000)
                  && app->currentView() == u"journals" && !viewIn("TasksView") && !viewIn("CalendarView")
                  && !viewIn("AllPagesView") && !viewIn("SearchView"),
          "no view is built ahead before the user went to one");

    // Shown, hidden, shown again: the same view.
    show(u"tasks"_s);
    const QPointer<QQuickItem> tasks = viewIn("TasksView");
    check(tasks && tasks->isVisible(), "Tasks is made when it is first shown");
    show(u"journals"_s);
    check(tasks && viewIn("TasksView") == tasks && !tasks->isVisible() && hidden() == QStringList{u"tasks"_s},
          "left, it stays, hidden");
    show(u"tasks"_s);
    check(tasks && viewIn("TasksView") == tasks && tasks->isVisible(), "shown again, it is the view kept");
    check(routeView->property("recentView").toString() == u"tasks", "the view gone to last is remembered");

    // Scrolled down before it is let go below, it comes back there (ViewKeeper.takeState).
    const auto stateOf = [](QQuickItem *view) {
        QVariant state;
        if (view)
            QMetaObject::invokeMethod(view, "viewState", Q_RETURN_ARG(QVariant, state));
        return state.toMap();
    };
    QQuickItem *tasksList = nullptr;
    for (QQuickItem *item : tasks ? tasks->findChildren<QQuickItem *>() : QList<QQuickItem *>()) {
        if (isA(item, "QQuickListView") && item->property("count").toInt() > 0) {
            tasksList = item;
            break;
        }
    }
    const bool scrollable = tasksList && tasksList->property("contentHeight").toReal() > tasksList->height() + 200;
    QVariantMap scrolledTo;
    if (scrollable) {
        tasksList->setProperty("contentY", tasksList->property("originY").toReal() + 160);
        settle(30);
        scrolledTo = stateOf(tasks);
    }
    // Three hidden views a pane (the four of a phone's bottom navigation never rebuild each
    // other): the ones shown most recently.
    show(u"calendar"_s);
    show(u"allPages"_s);
    show(u"search"_s);
    check(hidden() == (QStringList{u"allPages"_s, u"calendar"_s, u"tasks"_s}) && viewIn("TasksView") == tasks,
          "the three views shown before stay hidden");
    show(u"journals"_s);
    check(hidden() == (QStringList{u"search"_s, u"allPages"_s, u"calendar"_s}) && !viewIn("TasksView")
                  && viewIn("CalendarView") && viewIn("AllPagesView") && viewIn("SearchView"),
          "a fourth one lets go of the view shown longest ago");
    show(u"tasks"_s);
    if (scrollable) {
        QQuickItem *again = viewIn("TasksView");
        check(again && again != tasks
                      && waitFor([&] { return stateOf(again).value(u"row"_s) == scrolledTo.value(u"row"_s); }, 5000),
              "made again, Tasks is scrolled where it was let go");
    } else {
        std::fprintf(stderr, "selftest: Tasks cannot scroll here: where a view let go comes back is not checked\n");
    }
    show(u"journals"_s);
    check(hidden() == (QStringList{u"tasks"_s, u"search"_s, u"allPages"_s}) && !viewIn("CalendarView"),
          "going on keeps the last three");

    // The next start builds the view gone to last ahead (here: asked again for Calendar).
    routeView->setProperty("recentView", u"calendar"_s);
    routeView->setProperty("_preloaded", false);
    QMetaObject::invokeMethod(routeView, "preloadNext");
    QQuickItem *calendar = nullptr;
    const bool built = waitFor(
            [&] {
                calendar = viewIn("CalendarView");
                return calendar != nullptr;
            },
            15000);
    check(built && app->currentView() == u"journals" && !calendar->isVisible() && !viewIn("AllPagesView"),
          "the view gone to last is built in the background, hidden; the one shown longest ago made room for it");
    if (!built)
        return;
    QQuickItem *focus = window->activeFocusItem();
    check(!focus || !calendar->isAncestorOf(focus), "a view built ahead leaves the keyboard alone");
    app->navigate({{u"view"_s, u"calendar"_s}});
    check(waitFor([&] { return calendar->isVisible(); }) && viewIn("CalendarView") == calendar,
          "opening it shows the view built ahead");
    check(waitFor([&] {
              focus = window->activeFocusItem();
              return focus && calendar->isAncestorOf(focus);
          }),
          "and gives it the keyboard");
    // Built ahead, the graph leaves the keyboard alone — not even for a moment: a view that took it
    // on completion and was handed off (hiddenFocused) cancelled a press elsewhere meanwhile (a
    // button's focusOutEvent ungrabs it: tst_remote_control_qml findAndClick's lost rail clicks).
    int focusChanges = 0;
    const QMetaObject::Connection counting = QObject::connect(window, &QQuickWindow::activeFocusItemChanged, window,
                                                              [&focusChanges] { ++focusChanges; });
    routeView->setProperty("recentView", u"graph"_s);
    routeView->setProperty("_preloaded", false);
    QMetaObject::invokeMethod(routeView, "preloadNext");
    QQuickItem *graph = nullptr;
    const bool graphBuilt = waitFor(
            [&] {
                graph = viewIn("GraphView");
                return graph != nullptr;
            },
            15000);
    settle(100);
    QObject::disconnect(counting);
    check(graphBuilt && !graph->isVisible() && focusChanges == 0,
          "the graph built ahead leaves the keyboard alone, not even for a moment");
    // A click on the rail's button goes through whatever takes the keyboard while it is pressed (a
    // view built ahead, the AI chat's field, a popup): the button never takes the keyboard from a
    // mouse, so no focus change cancels its press (QQuickAbstractButton::focusOutEvent ungrabs).
    if (QQuickItem *railTasks = shownNamed(window->contentItem(), u"sidebarNav_tasks"_s)) {
        uidriver::Gesture click = uidriver::mouseClick(window, pointIn(railTasks));
        if (click.size() == 3) {
            const std::function<void()> press = click[1].act;
            click[1].act = [press, mainPane] {
                press();
                mainPane->forceActiveFocus(); // (the thief: the keyboard taken mid-press)
            };
        }
        uidriver::run(click);
        check(waitFor([&] { return app->currentView() == u"tasks"; }, 3000),
              "a click on the rail goes through a focus taken while it is pressed");
        // The pointer off the rail again: resting on it, it widens the rail over the page panel,
        // whose tree the steps after this one click.
        uidriver::run(uidriver::mouseMove(window, QPointF(window->width() * 0.6, window->height() * 0.5)));
        waitFor(
                [&] {
                    return !shownNamed(window->contentItem(), u"shellRail"_s)
                           || !shownNamed(window->contentItem(), u"shellRail"_s)->property("expanded").toBool();
                },
                3000);
    }
    // An icon button (BIconButton) is a toolbar's: a mouse's click leaves the keyboard where it was,
    // and goes through a focus taken while it is pressed — the page panel's button here (wide
    // windows; its panel shown and hidden is what the click did).
    if (QQuickItem *toggle = shownNamed(window->contentItem(), u"shellSidebarToggle"_s)) {
        const auto panelShown = [&] { return shownNamed(window->contentItem(), u"sidebarTree"_s) != nullptr; };
        const bool panelBefore = panelShown();
        QQuickItem *keys = window->activeFocusItem();
        uidriver::run(uidriver::mouseClick(window, pointIn(toggle)));
        check(waitFor([&] { return panelShown() != panelBefore; }, 3000) && window->activeFocusItem() == keys,
              "an icon button's click leaves the keyboard where it was");
        uidriver::Gesture click = uidriver::mouseClick(window, pointIn(toggle));
        if (click.size() == 3) {
            const std::function<void()> press = click[1].act;
            click[1].act = [press, mainPane] {
                press();
                mainPane->forceActiveFocus(); // (the thief: the keyboard taken mid-press)
            };
        }
        uidriver::run(click);
        const auto panelBack = [&] { return panelShown() == panelBefore; };
        check(waitFor(panelBack, 3000), "and goes through a focus taken while it is pressed");
        if (!panelBack()) { // (the panel as it was for the steps after this one)
            uidriver::run(uidriver::mouseClick(window, pointIn(toggle)));
            waitFor(panelBack, 3000);
        }
        uidriver::run(uidriver::mouseMove(window, QPointF(window->width() * 0.6, window->height() * 0.5)));
    }
    // (The steps after this one start at home with no way back.)
    for (int i = 0; i < 20 && app->canGoBack(); ++i)
        sendKey(window, Qt::Key_Back);
    waitFor([&] { return app->currentView() == u"journals" && !app->canGoBack(); });
}

/// 0d. Away — another program in front for a while, or no window shown —, the app lets go of what
///     is hidden (MemoryPolicy::letGo(); docs/PERFORMANCE.md "Memory: only what is in use"): the
///     hidden views and the closed popups, built ahead or opened before. Each is made again when
///     it is needed next (the steps after this one open them all).
void checkAwayLetsGo(QQuickWindow *window, AppController *app, const Check &check)
{
    const auto find = [window](const char *name) { return window->findChild<QObject *>(QString::fromLatin1(name)); };
    auto *mainPane = window->findChild<QQuickItem *>(u"shellMainPane"_s);
    ui::MemoryPolicy *policy = ui::MemoryPolicy::instance();
    if (!mainPane || !policy) {
        check(false, "the main pane and the memory policy exist");
        return;
    }
    QQuickItem *routeView = findShown(mainPane, [](QQuickItem *item) { return isA(item, "ShellRouteView"); });
    // Something hidden to let go of: Tasks behind the journal, the popups built ahead.
    app->navigate({{u"view"_s, u"tasks"_s}});
    waitFor([&] { return app->currentView() == u"tasks"; });
    app->goHome();
    waitFor([&] { return app->currentView() == u"journals"; });
    const bool had = routeView && !routeView->property("hiddenViews").toStringList().isEmpty() && find("shellSwitcher")
                     && find("shellPalette") && find("topBarMoreMenu") && find("shellCapture");
    int released = 0;
    const QMetaObject::Connection counting =
            QObject::connect(policy, &ui::MemoryPolicy::released, policy, [&released] { ++released; });
    policy->letGoNow();
    // (The deletions wait for the event loop, which the running self-test never returns to.)
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    settle(50);
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    QStringList left;
    for (const char *name : {"shellSwitcher", "shellPalette", "topBarMoreMenu", "shellCapture"}) {
        if (find(name))
            left.append(QString::fromLatin1(name));
    }
    if (!left.isEmpty())
        std::fprintf(stderr, "selftest: not let go: %s\n", qPrintable(left.join(u", "_s)));
    check(had && left.isEmpty() && routeView->property("hiddenViews").toStringList().isEmpty()
                  && app->currentView() == u"journals" && policy->inUse(),
          "away, the hidden views and the closed popups go; the view shown stays");
    // What the engine and the windows held for them is given back a moment later, and the app
    // goes on as before.
    check(waitFor([&] { return released > 0; }, 5000), "and their memory is given back");
    QObject::disconnect(counting);
    for (int i = 0; i < 20 && app->canGoBack(); ++i)
        sendKey(window, Qt::Key_Back);
    waitFor([&] { return app->currentView() == u"journals" && !app->canGoBack(); });
}

/// 5n. The views a route leaves go with their editors: ShellRouteView's Loader detaches the old
///     view and deletes it later (deleteLater), and nothing — the tabs, their view states, the
///     side panel, the history — may keep it. The running self-test never lets the event loop run
///     those deletions (nested event processing does not), so the old views pile up while it runs
///     (26 PageViews at one moment); the check runs them itself once the journal is shown again —
///     the event loop's next turn in the app — and counts the PageControllers left. Rounds of
///     pages and views one after another must not leave more than the first round did (give or
///     take a journal day loaded later), nor more with every round.
void checkViewsLetGo(QQuickWindow *window, AppController *app, const Check &check)
{
    // (With "Save memory" on: by default the notes opened last stay as views of their own —
    // ShellRouteView.keepsPages, checkPagesKept — and nothing is left to delete.)
    ui::MemoryPolicy::instance()->setSavesMemory(true);
    const QStringList pages{u"Projekty/Remont mieszkania.md"_s, u"Przepisy.md"_s};
    const QStringList views{u"tasks"_s, u"calendar"_s, u"allPages"_s, u"search"_s, u"graph"_s, u"habits"_s};
    int waiting = 0;
    const auto round = [&] {
        for (const QString &page : pages) {
            for (const QString &v : views) {
                app->navigate({{u"view"_s, v}});
                waitFor([&] { return app->currentView() == v; });
                settle(30);
                app->openPage(page);
                waitFor([&] { return shownPageEditor(window, nullptr, page).first != nullptr; });
            }
        }
        app->goHome();
        waitFor([&] { return app->currentView() == u"journals"; });
        settle(100);
        waiting = editor::PageController::liveCount();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        settle(50);
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        return editor::PageController::liveCount();
    };
    const int first = round();
    const int firstWaiting = waiting;
    const int second = round();
    const int third = round();
    std::fprintf(stderr, "selftest: page controllers after each round: %d, %d, %d (%d before the deletions ran)\n",
                 first, second, third, firstWaiting);
    check(firstWaiting > first, "the views a route left wait for the event loop to delete them");
    // A view kept alive would leave a PageController per page opened: 12 more every round. A
    // journal day loaded a moment later may add one or two (CI: 2, 3, 3).
    const int slack = 3;
    check(second <= first + slack && third <= first + slack && third <= second + 1,
          "the views a route left are deleted with their editors");
    ui::MemoryPolicy::instance()->setSavesMemory(false);
}

/// 5o. Search takes the keys whenever it is shown — from a route or a shortcut, the first time
///     and again after another view: the field has the focus, its query selected (typing
///     replaces it). On touch (its tab on the bottom navigation) an empty search takes the focus
///     and asks for the on-screen keyboard (DeviceInfo.inputMethodRequests: offscreen has no
///     keyboard to show; UX benchmark round 3: one tap fewer), a search with a query does not —
///     the keyboard would cover its results.
void checkSearchTakesKeys(QQmlApplicationEngine *engine, QQuickWindow *window, AppController *app, const Check &check)
{
    auto *device = engine->singletonInstance<QObject *>("Brulion", "DeviceInfo");
    auto *theme = engine->singletonInstance<QObject *>("Brulion", "Theme");
    if (!device || !theme) {
        check(false, "DeviceInfo and Theme exist");
        return;
    }
    const bool touchUi = theme->property("touchUi").toBool();
    QQuickItem *field = nullptr;
    const auto openSearch = [&] {
        app->goHome();
        waitFor([&] { return app->currentView() == u"journals"; });
        settle(50);
        const int before = device->property("inputMethodRequests").toInt();
        if (QQuickItem *tab = shownNamed(window->contentItem(), u"bottomNav_search"_s))
            tapOrClick(window, pointIn(tab), touchRun());
        else
            app->navigate({{u"view"_s, u"search"_s}});
        const bool shown = waitFor([&] {
            field = shownNamed(window->contentItem(), u"searchField"_s);
            return app->currentView() == u"search" && field && (touchUi || field->hasActiveFocus());
        });
        if (touchUi)
            settle(100); // (a focus taken late would show now)
        const int asked = device->property("inputMethodRequests").toInt() - before;
        const bool typing = !touchUi || field->property("text").toString().isEmpty();
        return shown && (asked > 0) == (touchUi && typing) && field->hasActiveFocus() == typing;
    };
    check(openSearch(), touchUi ? "Search opened empty: its field takes the focus and asks for the keyboard"
                                : "Search opened: its field has the keys");
    app->search(u"żółw"_s);
    check(waitFor([&] { return field && field->property("text").toString() == u"żółw"; }),
          "a search for „żółw” shows its query");
    check(openSearch(), touchUi ? "Search opened again with its query: no focus, no keyboard over the results"
                                : "Search opened again after the journal: the field has the keys");
    if (!touchUi)
        check(field && field->property("selectedText").toString() == u"żółw",
              "the query kept from before is selected: typing replaces it");
    if (QQuickItem *view = findShown(window->contentItem(), [](QQuickItem *item) { return isA(item, "SearchView"); }))
        QMetaObject::invokeMethod(view, "applyQuery", Q_ARG(QString, QString()));
    app->goHome();
}

/// Phones: a finger dragged over the source scrolls it (a TextEdit that selects by
/// dragging kept the finger: the source never moved) and selects nothing; a tap still
/// puts the cursor where it lands.
void checkSourceTouch(QQuickWindow *window, QQuickItem *editor, const Check &check)
{
    QQuickItem *sourceView = nullptr;
    QQuickItem *sourceEdit = nullptr;
    check(waitFor([&] {
              sourceView = findShown(editor, [](QQuickItem *item) { return isA(item, "SourceEditor"); });
              // (The whole file: its middle lies far below the screen.)
              const QList<QQuickItem *> edits =
                      sourceView ? sourceView->findChildren<QQuickItem *>() : QList<QQuickItem *>();
              const auto it = std::ranges::find_if(
                      edits, [](QQuickItem *item) { return item->inherits("QQuickTextEdit") && item->isVisible(); });
              sourceEdit = it != edits.cend() ? *it : nullptr;
              return sourceEdit && sourceView->property("contentHeight").toReal() > sourceView->height() + 400;
          }),
          "the guide's Markdown source is longer than the screen");
    if (sourceView && sourceEdit) {
        const qreal before = sourceView->property("contentY").toReal();
        touchDrag(window, pointIn(sourceView, 0.5, 0.7), QPointF(0, -300));
        check(waitFor([&] { return sourceView->property("contentY").toReal() > before + 100; })
                      && sourceEdit->property("selectedText").toString().isEmpty(),
              "a finger dragged 300 px over the Markdown source scrolls it and selects nothing");
        // (A tap on a moving list only stops it.)
        waitFor([&] { return !sourceView->property("moving").toBool(); });
        const int cursorBefore = sourceEdit->property("cursorPosition").toInt();
        // The finger lands in the middle of the line at the view's centre, on a whole
        // pixel as touch points are (a point near a line's edge would be rounded onto
        // the next line). The text under it is read before the tap: the tap brings up
        // the touch toolbar, and the view keeps the cursor above it.
        QPointF at = pointIn(sourceView, 0.5, 0.5);
        {
            const QPointF centre = sourceEdit->mapFromScene(at);
            int pos = -1;
            QMetaObject::invokeMethod(sourceEdit, "positionAt", qReturnArg(pos), centre.x(), centre.y());
            QRectF lineRect;
            QMetaObject::invokeMethod(sourceEdit, "positionToRectangle", qReturnArg(lineRect), pos);
            at = QPointF(sourceEdit->mapToScene(QPointF(centre.x(), lineRect.center().y())).toPoint());
        }
        const QPointF local = sourceEdit->mapFromScene(at);
        int expected = -1;
        QMetaObject::invokeMethod(sourceEdit, "positionAt", qReturnArg(expected), local.x(), local.y());
        const qreal contentBefore = sourceView->property("contentY").toReal();
        touchTap(window, at);
        const int cursor = sourceEdit->property("cursorPosition").toInt();
        std::fprintf(stderr,
                     "selftest: the tap in the source at (%.1f, %.1f): cursor %d (before %d, under the "
                     "finger %d), contentY %.1f -> %.1f\n",
                     at.x(), at.y(), cursor, cursorBefore, expected, contentBefore,
                     sourceView->property("contentY").toReal());
        check(cursor != cursorBefore && qAbs(cursor - expected) <= 1
                      && sourceEdit->property("selectedText").toString().isEmpty(),
              "a tap in the Markdown source puts the cursor there");
        // A long press selects the word under the finger (where the platform has
        // selection handles, they take it on from there). First the view settles
        // after the tap: the toolbar it brought up and the keyboard shrink the view and
        // keep the cursor above them. A view that moved during the hold took the text
        // away from under the finger (the press is cancelled), which on a slow runner
        // (Windows) happened when only 150 ms of stillness were waited for.
        qreal settledY = -1;
        qreal settledHeight = -1;
        QElapsedTimer stillFor;
        waitFor([&] {
            const qreal y = sourceView->property("contentY").toReal();
            const qreal height = sourceView->height();
            if (y != settledY || height != settledHeight || sourceView->property("moving").toBool()
                || sourceView->property("keyboardSliding").toBool()) {
                settledY = y;
                settledHeight = height;
                stillFor.start();
                return false;
            }
            return stillFor.elapsed() >= 400;
        });
        const qreal scrolled = sourceView->property("contentY").toReal();
        const auto textAt = [&](int from, int to) {
            QString text;
            QMetaObject::invokeMethod(sourceEdit, "getText", qReturnArg(text), from, to);
            return text;
        };
        // A point inside a word, read where the finger lands: on a whole pixel (touch
        // points are) in the middle of its line. A fractional point checked here was
        // rounded onto the next line by the touch event when a line's edge lay between
        // them (with the source scrolled to 504 px on Windows runners: the finger landed
        // after the end of a short wrapped line, "listę.", where there is no word).
        QPointF onWord = QPointF(pointIn(sourceView, 0.5, 0.4).toPoint());
        for (int step = 0; step < 8; ++step) {
            const QPointF p = QPointF(pointIn(sourceView, 0.35, 0.3 + step * 0.05).toPoint());
            const QPointF l = sourceEdit->mapFromScene(p);
            int pos = -1;
            QMetaObject::invokeMethod(sourceEdit, "positionAt", qReturnArg(pos), l.x(), l.y());
            QRectF lineRect;
            QMetaObject::invokeMethod(sourceEdit, "positionToRectangle", qReturnArg(lineRect), pos);
            const QPointF centred = QPointF(sourceEdit->mapToScene(QPointF(l.x(), lineRect.center().y())).toPoint());
            const QPointF lc = sourceEdit->mapFromScene(centred);
            QMetaObject::invokeMethod(sourceEdit, "positionAt", qReturnArg(pos), lc.x(), lc.y());
            const QString around = textAt(pos - 1, pos + 1);
            if (around.size() == 2 && around.at(0).isLetter() && around.at(1).isLetter()) {
                onWord = centred;
                break;
            }
        }
        // The finger stays down until the long press has selected (or the handler let
        // go of it), not for a fixed time. What happened is logged: when the handler's
        // long press moved the cursor (onLongPressed puts it under the finger, then
        // selects the word), the handler's state, the event loop's longest pause.
        QObject *const handler = sourceView->findChild<QObject *>(u"sourceTouchTap"_s);
        const bool pressedBefore = handler && handler->property("pressed").toBool();
        int underFinger = -1;
        {
            const QPointF l = sourceEdit->mapFromScene(onWord);
            QMetaObject::invokeMethod(sourceEdit, "positionAt", qReturnArg(underFinger), l.x(), l.y());
        }
        const int cursorBeforeHold = sourceEdit->property("cursorPosition").toInt();
        QElapsedTimer held;
        qint64 lastPoll = -1;
        qint64 longestGap = 0;
        qint64 selectedAfter = -1;
        qint64 letGoAfter = -1;
        qint64 cursorMovedAfter = -1;
        qreal timeHeld = 0;
        held.start();
        uidriver::touchHoldNow(
                window, onWord,
                [&] {
                    const qint64 now = held.elapsed();
                    longestGap = qMax(longestGap, now - qMax<qint64>(lastPoll, 0));
                    lastPoll = now;
                    if (handler)
                        timeHeld = qMax(timeHeld, handler->property("timeHeld").toReal());
                    if (cursorMovedAfter < 0 && sourceEdit->property("cursorPosition").toInt() != cursorBeforeHold)
                        cursorMovedAfter = now;
                    if (!sourceEdit->property("selectedText").toString().isEmpty()) {
                        selectedAfter = now;
                        return true;
                    }
                    if (handler && !handler->property("pressed").toBool()) {
                        letGoAfter = now;
                        return true;
                    }
                    return false;
                },
                10000);
        const QString word = sourceEdit->property("selectedText").toString();
        std::fprintf(stderr,
                     "selftest: a long press in the source at (%.1f, %.1f) selected \"%s\" after %lld ms "
                     "(handler %s, pressed before %d, held %.2f s by its count, let go after %lld ms; cursor "
                     "%d -> %d after %lld ms, under the finger %d; the event loop's longest pause %lld ms), "
                     "contentY %.1f -> %.1f, view height %.1f -> %.1f\n",
                     onWord.x(), onWord.y(), qPrintable(word), qlonglong(selectedAfter), handler ? "found" : "missing",
                     int(pressedBefore), timeHeld, qlonglong(letGoAfter), cursorBeforeHold,
                     sourceEdit->property("cursorPosition").toInt(), qlonglong(cursorMovedAfter), underFinger,
                     qlonglong(longestGap), scrolled, sourceView->property("contentY").toReal(), settledHeight,
                     sourceView->height());
        check(!word.isEmpty() && !word.contains(u' ') && !word.contains(u'\n')
                      && qAbs(sourceView->property("contentY").toReal() - scrolled) < 1,
              "a long press in the Markdown source selects the word under the finger");
        QMetaObject::invokeMethod(sourceEdit, "deselect");
    }
}

/// The note mode: the guide is a document; the header's toggle (a real click or tap; on
/// a small header — a phone — the page menu's item instead: the toggle is not among the
/// page actions there) makes it an outline, the "Toggle note mode" command a document
/// again — each switch rewrites only the `brulion:` line of the file.
void checkNoteMode(QQuickWindow *window, AppController *app, const Check &check, QObject *page, QQuickItem *editor,
                   const QString &guide)
{
    const bool touch = touchRun();
    QMetaObject::invokeMethod(page, "stopEditing");
    // To the page's top. (The list may have been scrolled far down — the page kept from before,
    // ShellRouteView's kept pages —: rows made at the top after a long jump can move it a little
    // again, so until it stays there.)
    if (auto *list = editor->property("listView").value<QQuickItem *>()) {
        for (int i = 0; i < 5; ++i) {
            QMetaObject::invokeMethod(list, "positionViewAtBeginning");
            settle(100);
            if (list->property("contentY").toReal() <= list->property("originY").toReal() + 1)
                break;
        }
    }
    settle(200);
    QQuickItem *toggle = nullptr;
    const QList<QQuickItem *> toggles = window->findChildren<QQuickItem *>(u"noteModeToggle"_s);
    for (QQuickItem *t : toggles) {
        if (t->isVisible() && editor->isAncestorOf(t))
            toggle = t;
    }
    QQuickItem *pageHeader = findShown(window->contentItem(), [&](QQuickItem *item) {
        return isA(item, "ContentPageHeader") && item->property("path").toString() == guide;
    });
    const bool smallHeader = pageHeader && pageHeader->property("small").toBool();
    const QString before = app->workspace()->readFile(guide);
    const auto withKey = [&before](const QString &mode) {
        return QString(before).replace(u"\nbrulion: document\n"_s, u"\nbrulion: "_s + mode + u'\n');
    };
    check(page->property("mode").toString() == u"document" && pageHeader != nullptr
                  && (smallHeader ? toggle == nullptr : toggle != nullptr),
          smallHeader ? "the guide is a document; a small header leaves the mode toggle to the page menu"
                      : "the guide is a document with a mode toggle in its header");
    if (smallHeader) {
        auto *menuButton = pageHeader->property("menuAnchor").value<QQuickItem *>();
        if (menuButton)
            tapOrClick(window, pointIn(menuButton), touch);
        QQuickItem *modeItem = nullptr;
        check(waitFor([&] {
                  return (modeItem = findShownNamed(window->contentItem(), u"pageMenuNoteMode"_s)) != nullptr;
              }),
              "the page menu offers the note mode");
        if (modeItem) {
            tapOrClick(window, pointIn(modeItem), touch);
            check(waitFor([&] { return page->property("mode").toString() == u"outline"; })
                          && app->workspace()->readFile(guide) == withKey(u"outline"_s),
                  "the page menu's item switches to an outline, writing only the mode");
        } else {
            closeMenus(window);
        }
    } else if (toggle) {
        tapOrClick(window, toggle->mapToScene(QPointF(toggle->width() / 2, toggle->height() / 2)), touch);
        check(waitFor([&] { return page->property("mode").toString() == u"outline"; })
                      && app->workspace()->readFile(guide) == withKey(u"outline"_s),
              "the header's toggle switches to an outline, writing only the mode");
    }
    app->requestUiAction(u"toggleNoteMode"_s);
    check(waitFor([&] { return page->property("mode").toString() == u"document"; })
                  && app->workspace()->readFile(guide) == before,
          "the \"Toggle note mode\" command switches back");

    // The top bar's More menu: its Mode switch shows the note's mode and changes it —
    // Outline (only the mode written), Source (the Markdown source), Document again.
    const auto openMore = [&] {
        closeMenus(window);
        QQuickItem *button = topBarMoreButton(window);
        if (button)
            tapOrClick(window, pointIn(button), touch);
        QQuickItem *mode = waitNamed(window->contentItem(), u"menuNoteMode"_s);
        settle(150); // the menu's opening transition
        return mode;
    };
    const auto segment = [&](QQuickItem *mode, const char *text) {
        const QString wanted = QCoreApplication::translate("ShellTopBar", text);
        return mode ? findShown(mode,
                                [&](QQuickItem *item) {
                                    return item->inherits("QQuickAbstractButton")
                                           && item->property("text").toString() == wanted;
                                })
                    : nullptr;
    };
    QQuickItem *mode = openMore();
    QQuickItem *segmented = mode ? findShown(mode, [](QQuickItem *item) { return isA(item, "BSegmented"); }) : nullptr;
    check(segmented && segmented->property("currentValue").toString() == u"document",
          "the More menu's Mode switch shows the document");
    if (QQuickItem *outline = segment(mode, "Outline")) {
        tapOrClick(window, pointIn(outline), touch);
        check(waitFor([&] { return page->property("mode").toString() == u"outline"; })
                      && app->workspace()->readFile(guide) == withKey(u"outline"_s),
              "its Outline makes the note an outline, writing only the mode");
    } else {
        check(false, "the Mode switch has Outline");
    }
    mode = openMore();
    if (QQuickItem *sourceSegment = segment(mode, "Source")) {
        tapOrClick(window, pointIn(sourceSegment), touch);
        check(waitFor([&] { return page->property("sourceMode").toBool(); }), "its Source shows the Markdown source");
    } else {
        check(false, "the Mode switch has Source");
    }
    mode = openMore();
    if (QQuickItem *document = segment(mode, "Document")) {
        tapOrClick(window, pointIn(document), touch);
        check(waitFor([&] {
                  return !page->property("sourceMode").toBool() && page->property("mode").toString() == u"document";
              }) && app->workspace()->readFile(guide) == before,
              "its Document leaves the source and makes the note a document again");
    } else {
        check(false, "the Mode switch has Document");
    }
    closeMenus(window);
}

/// Page properties (docs/UI.md "Page properties"): the guide's tag chip in the header —
/// a right-click, a long press — "Remove from this page" writes only that property (its
/// last tag: the `tags:` line goes), undo brings it back; the header's "+" → "Add alias"
/// and an alias typed in the row's field: `aliases:` gets it; the palette's "Add page
/// property" opens the properties panel's add row.
void checkPageProperties(QQuickWindow *window, AppController *app, const Check &check, QObject *page,
                         QQuickItem *editor, const QString &guide)
{
    const bool touch = touchRun();
    const auto saveNow = [page] {
        bool ok = false;
        QMetaObject::invokeMethod(page, "save", qReturnArg(ok));
        return ok;
    };
    const auto undoNow = [page] { QMetaObject::invokeMethod(page, "undo"); };
    // Waits for it: a menu counts as open before its items are laid out (on a slow
    // machine its rows show a little later).
    const auto shownItem = [&](const QString &name) {
        QQuickItem *found = nullptr;
        waitFor([&] {
            found = uidriver::topmost(window, [&name](QQuickItem *i) { return i->objectName() == name; });
            return found != nullptr;
        });
        return found;
    };
    if (auto *list = editor->property("listView").value<QQuickItem *>())
        QMetaObject::invokeMethod(list, "positionViewAtBeginning");
    settle(300);
    const QString before = app->workspace()->readFile(guide);
    QQuickItem *chip = shownNamed(editor, u"headerTag_przewodnik"_s);
    check(chip != nullptr && before.contains(u"\ntags: [przewodnik]\n"_s), "the guide's tag chip is in its header");
    if (chip) {
        if (touch)
            longPressForMenu(window, pointIn(chip));
        else
            mouseClick(window, pointIn(chip), Qt::RightButton);
        check(waitFor([&] { return openMenus(window) == 1; }),
              touch ? "a long press on the tag chip opens its menu" : "a right-click on the tag chip opens its menu");
        if (QQuickItem *remove = shownItem(u"propertyChipRemove"_s)) {
            tapOrClick(window, pointIn(remove), touch);
            check(waitFor([&] {
                      return saveNow()
                             && app->workspace()->readFile(guide)
                                        == QString(before).replace(u"tags: [przewodnik]\n"_s, QString());
                  }),
                  "“Usuń z tej strony” removes the tag: only that line changes");
            check(waitFor([&] { return !shownNamed(editor, u"headerTag_przewodnik"_s); }),
                  "the chip is gone from the header");
            undoNow();
            check(waitFor([&] { return saveNow() && app->workspace()->readFile(guide) == before; }),
                  "undo brings the tag back");
        } else {
            check(false, "the chip's menu has “Usuń z tej strony”");
        }
    }
    closeMenus(window);
    QQuickItem *plus = shownNamed(editor, u"pageHeaderAdd"_s);
    check(plus != nullptr, "the header's chips end with “+”");
    if (plus) {
        tapOrClick(window, pointIn(plus), touch);
        check(waitFor([&] { return openMenus(window) == 1; }), "“+” opens its menu");
        if (QQuickItem *alias = shownItem(u"headerAddAlias"_s)) {
            tapOrClick(window, pointIn(alias), touch);
            check(waitFor([&] { return focusName(window) == u"pageHeaderField"; }),
                  "“Dodaj alias” opens a field in the header");
            typeChars(window, u"Żółw"_s);
            sendKey(window, Qt::Key_Return);
            check(waitFor([&] {
                      return saveNow()
                             && app->workspace()->readFile(guide)
                                        == QString(before).replace(u"aliases: [Przewodnik, Start]"_s,
                                                                   u"aliases: [Przewodnik, Start, Żółw]"_s);
                  }),
                  "the alias typed there is written into `aliases:`");
            sendKey(window, Qt::Key_Escape);
            undoNow();
            check(waitFor([&] { return saveNow() && app->workspace()->readFile(guide) == before; }),
                  "undo takes the alias away");
        } else {
            check(false, "the menu has “Dodaj alias”");
        }
    }
    closeMenus(window);
    // An alias no link can use, then a tap elsewhere: nothing written, the field closes
    // and a toast says why (Enter says it under the field). The undone alias's chip leaves
    // the header after the file is back (later on a slow machine) and "+" moves left with it.
    waitFor([&] { return !shownNamed(editor, u"headerAlias_Żółw"_s); });
    settle(50);
    plus = shownNamed(editor, u"pageHeaderAdd"_s);
    if (plus) {
        tapOrClick(window, pointIn(plus), touch);
        check(waitFor([&] { return openMenus(window) == 1; }), "“+” opens its menu again");
        if (QQuickItem *alias = shownItem(u"headerAddAlias"_s)) {
            tapOrClick(window, pointIn(alias), touch);
            check(waitFor([&] { return focusName(window) == u"pageHeaderField"; }),
                  "“Dodaj alias” opens the field again");
            const ToastSpy toasts(app);
            typeChars(window, u"Dom|ż"_s);
            // The keyboard goes elsewhere (outside the editor: its focus scope would
            // give it back to the field).
            QQuickItem elsewhere;
            elsewhere.setParentItem(window->contentItem());
            elsewhere.forceActiveFocus();
            const QString reason = QCoreApplication::translate("brulion::editor::PageController",
                                                               "An alias with this character cannot be used in a link");
            check(waitFor([&] { return toasts.text == reason; }),
                  "an alias no link can use, left by a tap elsewhere: a toast says why");
            check(waitFor([&] { return !shownNamed(editor, u"pageHeaderField"_s); }), "the field closed");
            check(saveNow() && app->workspace()->readFile(guide) == before, "nothing was written");
        } else {
            check(false, "the menu has “Dodaj alias” again");
        }
    }
    closeMenus(window);
    app->requestUiAction(u"addProperty"_s);
    check(waitFor([&] { return focusName(window) == u"propertiesKeyField"; }),
          "the palette's “Dodaj właściwość strony” opens the properties panel's add row");
    sendKey(window, Qt::Key_Escape);
    check(app->workspace()->readFile(guide) == before, "nothing is written until a name is chosen");
    app->settings()->setPropertiesExpanded(false);
    settle(100);
}

/// The command palette finds commands by their other words and never runs a guess, makes a page
/// at once, and Ctrl+/ shows the keyboard's sheet (docs/UX-BENCHMARK.md "Round 1", gaps 9 and 11,
/// the theme and keyboard scenarios; docs/UI.md "Shell popups"). Real keys throughout.
void checkPaletteFindsAndCreates(QQuickWindow *window, AppController *app, QObject *palette, const Check &check)
{
    using brulion::shell::CommandModel;
    AppSettings *settings = app->settings();
    Workspace *ws = app->workspace();
    const auto open = [&] {
        app->requestUiAction(u"palette"_s);
        return waitFor([&] { return palette->property("opened").toBool(); });
    };
    const auto close = [&] {
        for (int i = 0; i < 2 && palette->property("visible").toBool(); ++i)
            sendKey(window, Qt::Key_Escape);
        if (palette->property("visible").toBool())
            QMetaObject::invokeMethod(palette, "close");
        waitFor([&] { return !palette->property("visible").toBool(); });
    };
    auto *filter = palette->property("filterModel").value<QObject *>();
    const auto firstRow = [&] {
        const QVariantList rows = filter ? filter->property("rows").toList() : QVariantList();
        return rows.isEmpty() ? QString() : rows.first().toMap().value(u"text"_s).toString();
    };
    const auto rowTexts = [&] {
        QStringList out;
        for (const QVariant &r : filter ? filter->property("rows").toList() : QVariantList())
            out.append(r.toMap().value(u"text"_s).toString());
        return out;
    };
    check(filter != nullptr, "the palette has its filter");
    if (!filter)
        return;

    // "theme": the light/dark switch first and selected, no task timer; Enter switches.
    settings->setThemeMode(u"dark"_s);
    check(open(), "the palette opens for “theme”");
    typeChars(window, u"theme"_s);
    const QString toLight = CommandModel::tr("Switch to light theme");
    check(waitFor([&] { return firstRow() == toLight; }) && palette->property("currentIndex").toInt() == 0,
          qPrintable(u"“theme” finds “Switch to light theme” first, selected: "_s + rowTexts().join(u" | "_s)));
    check(!rowTexts().contains(CommandModel::tr("Start or stop task timer")), "and no task timer among weak guesses");
    check(rowTexts().contains(CommandModel::tr("Appearance settings")), "Appearance settings is found by “theme” too");
    // Its icon is the sun, a line icon in the rows' icon column (DESIGN.md "Theme cards"; UX
    // benchmark round 7, `palette`: the page's miniature read as "a plain white rectangle as its
    // icon, off the icon column").
    check(waitFor([&] {
              QQuickItem *list = findShownNamed(window->contentItem(), u"paletteList"_s);
              QQuickItem *sun = list ? findShown(list, [](QQuickItem *i) {
                  return isA(i, "BIcon") && i->property("name").toString() == u"sun";
              }) : nullptr;
              QQuickItem *other = list ? findShown(list, [](QQuickItem *i) {
                  return isA(i, "BIcon") && i->property("name").toString() == u"palette";
              }) : nullptr;
              return sun && other && !findShownNamed(window->contentItem(), u"listItemThemePreview"_s)
                     && qAbs(sun->mapToScene(QPointF(sun->width() / 2, 0)).x()
                             - other->mapToScene(QPointF(other->width() / 2, 0)).x()) < 0.5;
          }),
          "“Switch to light theme” shows a sun in the icon column, as “Appearance settings” its icon");
    // Under the list, what it gives: the dark page now → the light page (DESIGN.md "Palette and
    // switcher"; UX benchmark round 6). Floating palettes only (a phone's is full screen).
    if (!palette->property("fullScreen").toBool()) {
        check(waitFor([&] {
                  QQuickItem *now = findShownNamed(window->contentItem(), u"paletteThemePreviewNow"_s);
                  QQuickItem *next = findShownNamed(window->contentItem(), u"paletteThemePreviewNext"_s);
                  return now && next && now->property("mode").toString() == u"dark"
                         && next->property("mode").toString() == u"light" && next->height() >= 80;
              }),
              "the palette previews the switch under its list: the dark page now → the light page");
        // A row that gives no theme hides it ("Appearance settings", a few rows down).
        const int settingsRow = int(rowTexts().indexOf(CommandModel::tr("Appearance settings")));
        for (int i = 0; i < settingsRow; ++i)
            sendKey(window, Qt::Key_Down);
        check(settingsRow > 0 && waitFor([&] {
                  return palette->property("currentIndex").toInt() == settingsRow
                         && findShownNamed(window->contentItem(), u"paletteThemePreviewNext"_s) == nullptr;
              }),
              "“Appearance settings” shows no theme preview");
        for (int i = 0; i < settingsRow; ++i)
            sendKey(window, Qt::Key_Up);
        check(waitFor([&] { return palette->property("currentIndex").toInt() == 0; }), "back on the first row");
    }
    sendKey(window, Qt::Key_Return);
    check(waitFor([&] { return settings->themeMode() == u"light" && !palette->property("visible").toBool(); }),
          "Enter on it switches to the light theme");
    // The rail's sun / moon switches back (wide windows: the rail is on screen).
    if (QQuickItem *railTheme = findShownNamed(window->contentItem(), u"railTheme"_s)) {
        check(waitFor([&] {
                  return railTheme->property("label").toString()
                         == QCoreApplication::translate("ShellRail", "Switch to dark theme");
              }),
              qPrintable(u"the rail's theme button is named by what it gives: "_s + railTheme->property("label").toString()));
        QMetaObject::invokeMethod(railTheme, "clicked");
        check(waitFor([&] { return settings->themeMode() == u"dark"; }), "the rail's button switches back to dark");
    } else {
        settings->setThemeMode(u"dark"_s);
    }

    // Only weak guesses: listed, nothing selected; Enter runs nothing.
    check(open(), "the palette opens again");
    typeChars(window, u"qxzvj"_s);
    waitFor([&] { return filter->property("count").toInt() == 0; }, 1000);
    close();
    check(open(), "and again");
    const QString before = app->currentView();
    typeChars(window, u"tmr"_s);
    check(waitFor([&] { return filter->property("count").toInt() > 0; })
                  && palette->property("currentIndex").toInt() == -1,
          "letters that only match in order (“tmr”): the guesses shown, none selected");
    sendKey(window, Qt::Key_Return);
    settle(200);
    check(palette->property("visible").toBool() && app->currentView() == before, "Enter runs no guess");
    sendKey(window, Qt::Key_Down);
    check(palette->property("currentIndex").toInt() == 0, "↓ picks the first guess");
    close();

    // New page from the palette: made at once, its title selected to type; Enter goes on writing.
    const QString title = u"Zakupy z palety"_s;
    check(open(), "the palette opens for New page");
    typeChars(window, CommandModel::tr("New page"));
    check(waitFor([&] { return firstRow() == CommandModel::tr("New page"); }), "“New page” is found first");
    sendKey(window, Qt::Key_Return);
    QString untitled;
    check(waitFor([&] {
              untitled = app->currentRoute().value(u"path"_s).toString();
              return app->currentView() == u"page" && untitled.endsWith(u".md"_s) && ws->exists(untitled);
          }),
          qPrintable(u"Enter makes the page at once and opens it: "_s + untitled));
    check(waitFor([&] {
              QQuickItem *focused = window->activeFocusItem();
              return focused && focused->property("accessibleName").toString()
                                        == QCoreApplication::translate("ContentPageHeader", "Page title");
          }),
          "its title has the keyboard, selected");
    QQuickItem *titleField = window->activeFocusItem();
    if (titleField)
        QMetaObject::invokeMethod(titleField, "selectAll");
    typeChars(window, title);
    sendKey(window, Qt::Key_Return);
    QString named;
    check(waitFor([&] {
              named = app->currentRoute().value(u"path"_s).toString();
              return named.endsWith(title + u".md"_s) && !ws->exists(untitled);
          }),
          qPrintable(u"the title typed names it: "_s + named));
    check(waitFor([&] {
              QQuickItem *focused = window->activeFocusItem();
              return focused && QString::fromLatin1(focused->metaObject()->className()).startsWith(u"InlineEditor"_s);
          }),
          "Enter goes on into its first block, the caret ready");
    typeChars(window, u"mleko"_s);
    check(waitFor([&] { return ws->readFile(named).contains(u"mleko"_s); }, 5000), "what is typed lands in the page");
    sendKey(window, Qt::Key_Escape);
    settle(100);
    app->goHome();
    ws->deletePage(named);

    // A search result opened (route.search with its line, as SearchView opens a note): the find
    // bar on the words, the first one selected in its block — not the block selected (gap 12).
    {
        const QString found = ws->newPagePath(u"Samotest wyniku szukania"_s);
        ws->writeFile(found, u"- pierwszy wiersz\n- tu jest farba i druga farba\n- koniec\n"_s);
        app->navigate({{u"view"_s, u"page"_s}, {u"path"_s, found}, {u"line"_s, 1}, {u"search"_s, u"farba"_s}});
        QQuickItem *bar = nullptr;
        check(waitFor([&] { return (bar = findShownNamed(window->contentItem(), u"findBar"_s)) != nullptr; }),
              "a search result opens its note with the find bar");
        QQuickItem *field = bar ? findShownNamed(bar, u"findField"_s) : nullptr;
        check(field && field->property("text").toString() == u"farba"_s, "the find bar has the words searched for");
        QObject *found2 = bar ? bar->property("find").value<QObject *>() : nullptr;
        check(found2 && waitFor([&] { return found2->property("count").toInt() == 2; }),
              "both words are marked in the note");
        sendKey(window, Qt::Key_Escape);
        settle(100);
        app->goHome();
        ws->deletePage(found);
    }

    // Ctrl+/: the keyboard's sheet, filtered by typing; Escape closes it.
    if (!touchRun()) {
        uidriver::deliverKey(window, {Qt::Key_Slash, Qt::ControlModifier, {}}, uidriver::KeyDelivery::System);
        QObject *sheet = nullptr;
        check(waitFor([&] {
                  sheet = window->findChild<QObject *>(u"shellShortcuts"_s);
                  return sheet && sheet->property("opened").toBool();
              }),
              "Ctrl+/ opens the keyboard's sheet");
        if (sheet) {
            check(sheet->property("commandRows").toList().size() > 10
                          && sheet->property("editorRows").toList().size() > 5,
                  "it lists the commands' shortcuts and the editor's keys");
            typeChars(window, u"palette"_s);
            check(waitFor([&] {
                      const QVariantList rows = sheet->property("commandRows").toList();
                      return !rows.isEmpty() && rows.size() < 5;
                  }),
                  "typing filters it");
            sendKey(window, Qt::Key_Escape);
            sendKey(window, Qt::Key_Escape);
            check(waitFor([&] { return !sheet->property("visible").toBool(); }), "Escape closes it");
            if (sheet->property("visible").toBool())
                QMetaObject::invokeMethod(sheet, "close");
        }
    }
}

/// The rows of the palette and the quick switcher (docs/UI.md "Shared components",
/// BPalette): floating (wide windows) every row is one line high (Theme.listItemHeight), a
/// subtitle on the title's line after it; full screen (phones) a subtitled row has two lines,
/// the subtitle under the title. The query shows subtitled rows ("New folder…" — "At the
/// notebook root", the page "Remont mieszkania" in Projekty).
void checkPaletteRows(QQmlApplicationEngine *engine, QQuickWindow *window, AppController *app, QObject *palette,
                      const Check &check)
{
    const auto isOpen = [](QObject *popup) { return popup->property("visible").toBool(); };
    auto *theme = engine->singletonInstance<QObject *>("Brulion", "Theme");
    const auto rowsLaidOut = [theme](QObject *popup, QString *detail) {
        auto *content = popup->property("contentItem").value<QQuickItem *>();
        if (!content || !theme) {
            *detail = u"no list"_s;
            return false;
        }
        const bool floating = !popup->property("fullScreen").toBool();
        const qreal oneLine = theme->property("listItemHeight").toReal();
        const qreal twoLine = theme->property("listItemHeightTwoLine").toReal();
        int rows = 0;
        int subtitled = 0;
        const QList<QQuickItem *> items = uidriver::allItems(content);
        for (QQuickItem *row : items) {
            if (!isA(row, "BListItem") || !shown(row))
                continue;
            ++rows;
            const QString title = row->property("text").toString();
            const QString subtitle = row->property("subtitle").toString();
            const qreal expected = floating || subtitle.isEmpty() ? oneLine : twoLine;
            if (qAbs(row->height() - expected) > 0.5) {
                *detail = u"“%1” is %2 px high, not %3"_s.arg(title).arg(row->height()).arg(expected);
                return false;
            }
            if (subtitle.isEmpty())
                continue;
            QQuickItem *sub = nullptr;
            const QList<QQuickItem *> parts = uidriver::allItems(row);
            for (QQuickItem *part : parts) {
                if (part->inherits("QQuickText") && part->property("text").toString() == subtitle)
                    sub = part;
            }
            QQuickItem *titleText = sub && sub->parentItem() ? sub->parentItem()->childItems().value(0) : nullptr;
            if (!sub || !titleText || !shown(sub)) {
                *detail = u"“%1” does not show its subtitle"_s.arg(title);
                return false;
            }
            const QRectF t = titleText->mapRectToScene(QRectF(0, 0, titleText->width(), titleText->height()));
            const QRectF u = sub->mapRectToScene(QRectF(0, 0, sub->width(), sub->height()));
            const bool sameLine = qAbs(u.center().y() - t.center().y()) < t.height() / 2 && u.left() >= t.right();
            const bool below = u.top() >= t.bottom() - 0.5;
            if (floating ? !sameLine : !below) {
                *detail = u"“%1”: the subtitle is not %2 the title"_s.arg(title, floating ? u"beside"_s : u"under"_s);
                return false;
            }
            ++subtitled;
        }
        *detail = u"%1 rows, %2 with a subtitle"_s.arg(rows).arg(subtitled);
        return rows > 0 && subtitled > 0;
    };
    // Every command (no query and, for this check, no start groups: the list longer than its
    // room): a floating list fills its room with whole rows — it once stayed one row high when
    // every row had the same height (nothing changed contentHeight to measure it again); full
    // screen it fills the screen.
    auto *paletteFilter = palette->property("filterModel").value<ui::PaletteFilter *>();
    const QVariantList startGroups = paletteFilter ? paletteFilter->startGroups() : QVariantList();
    if (paletteFilter)
        paletteFilter->setStartGroups({});
    if (!palette->property("fullScreen").toBool()) {
        QMetaObject::invokeMethod(palette, "open");
        QQuickItem *list = nullptr;
        const auto filled = [&] {
            auto *content = palette->property("contentItem").value<QQuickItem *>();
            const QList<QQuickItem *> items = content ? uidriver::allItems(content) : QList<QQuickItem *>();
            const auto it =
                    std::ranges::find_if(items, [](QQuickItem *item) { return item->inherits("QQuickListView"); });
            list = it != items.cend() ? *it : nullptr;
            if (!list || !theme)
                return false;
            const qreal room = palette->property("_listRoom").toReal();
            const qreal all = list->property("contentHeight").toReal() + 12;
            const qreal row = theme->property("listItemHeight").toReal();
            return list->height() + row > std::min(all, room) && list->height() <= room + 0.5;
        };
        const bool full = waitFor([&] { return palette->property("opened").toBool() && filled(); });
        if (!full && list)
            std::fprintf(stderr, "selftest: palette list %g px high, room %g, content %g\n", list->height(),
                         palette->property("_listRoom").toReal(), list->property("contentHeight").toReal());
        check(full, "the floating command palette shows as many whole rows as fit, not one");
        // Scrolled to its end (keys, the wheel), far past the first rows, which the view then
        // releases: the list keeps its height — it once shrank to its margins, no row shown.
        if (list)
            QMetaObject::invokeMethod(list, "positionViewAtEnd");
        const qreal room = palette->property("_listRoom").toReal();
        const bool stillFull = waitFor([&] { return list && list->property("contentY").toReal() > room && filled(); });
        if (!stillFull && list)
            std::fprintf(stderr, "selftest: scrolled palette list %g px high, room %g, contentY %g\n", list->height(),
                         room, list->property("contentY").toReal());
        check(stillFull, "the floating command palette keeps its rows when scrolled down");
        QMetaObject::invokeMethod(palette, "close");
        waitFor([&] { return !isOpen(palette); });
    }
    if (paletteFilter)
        paletteFilter->setStartGroups(startGroups);
    // (The switcher is made the first time it opens: Ctrl+O's way, then closed again.)
    QObject *switcher = window->findChild<QObject *>(u"shellSwitcher"_s);
    if (!switcher) {
        app->requestUiAction(u"switcher"_s);
        switcher = window->findChild<QObject *>(u"shellSwitcher"_s);
        if (switcher) {
            waitFor([&] { return switcher->property("opened").toBool(); });
            QMetaObject::invokeMethod(switcher, "close");
            waitFor([&] { return !isOpen(switcher); });
        }
    }
    const QList<std::pair<QObject *, QString>> popups{{palette, u"folder"_s}, {switcher, u"rem"_s}};
    for (const auto &[popup, query] : popups) {
        if (!popup) {
            check(false, "the quick switcher exists");
            continue;
        }
        const bool isPalette = popup == palette;
        QMetaObject::invokeMethod(popup, "open");
        const bool opened = waitFor([&] { return popup->property("opened").toBool(); });
        uidriver::callQml(popup, "typeQuery", {query});
        QString detail;
        const bool laidOut = opened && waitFor([&] { return rowsLaidOut(popup, &detail); });
        if (!laidOut)
            std::fprintf(stderr, "selftest: %s rows: %s\n", isPalette ? "palette" : "switcher", qPrintable(detail));
        check(laidOut, isPalette ? "the command palette's rows: one line when floating (a subtitle beside the title), "
                                   "two on a phone"
                                 : "the quick switcher's rows: one line when floating (the folder beside the title), "
                                   "two on a phone");
        QMetaObject::invokeMethod(popup, "close");
        waitFor([&] { return !isOpen(popup); });
    }
}

/// The block editor in the shell: real keys reach the edited block and are saved, Ctrl+E
/// and the "Markdown source" command switch source mode, a link to a missing page opens
/// that page ready to type (and typing creates it).
/// Then the checks that need the guide page in the editor: links, pictures, PDFs, drawings, the
/// settings clock and (phones) the on-screen keyboard.
void checkBlockEditor(QQmlApplicationEngine *engine, QQuickWindow *window, AppController *app, const Check &check)
{
    const QString guide = u"Witaj w Brulionie.md"_s;
    const QString outlineLine = u"- Każdy punkt listy to **blok**. Kliknij go, żeby edytować."_s;
    // The controller of the page view shown for `path`: views a Loader has let go of (no parent
    // item) may still be around with their controllers until they are deleted.
    const auto controllerFor = [window](const QString &path) -> QObject * {
        // (The page shown: a note left may be kept, hidden, with its own controller of the path.)
        const QList<QObject *> found = window->findChildren<QObject *>(u"pageController"_s);
        for (QObject *c : found) {
            const auto *shownView = qobject_cast<QQuickItem *>(c->parent());
            if (c->property("path").toString() == path && (!shownView || shownView->isVisible()))
                return c;
        }
        return nullptr;
    };
    const auto editorOf = [window](QObject *controller) -> QQuickItem * {
        const QList<QQuickItem *> found = window->findChildren<QQuickItem *>(u"pageEditor"_s);
        for (QQuickItem *e : found) {
            if (e->property("controller").value<QObject *>() == controller)
                return e;
        }
        return nullptr;
    };
    const auto source = [](QObject *c) { return c ? c->property("sourceText").toString() : QString(); };
    // The block's text editor has the keyboard (its delegate is created a frame later).
    const auto editorFocused = [window] {
        return waitFor([window] {
            const QQuickItem *f = window->activeFocusItem();
            return f && QByteArray(f->metaObject()->className()).contains("InlineEditor");
        });
    };

    app->openPage(guide);
    QObject *page = nullptr;
    check(waitFor([&] {
              page = controllerFor(guide);
              return page && page->property("loaded").toBool();
          }),
          "the guide page opens in the editor");
    QQuickItem *editor = page ? editorOf(page) : nullptr;
    if (page && editor) {
        // Mouse clicks on a block's rendered rich text: a click on words starts editing that
        // block, a click on a link follows it. (A TapHandler on the rich Text itself lost every
        // mouse press to the editor's ListView: nothing happened on click.)
        // Phones (--touch) tap with a finger, desktops click with the mouse.
        const bool touch = touchRun();
        settle(300);
        // The guide's first list block (under "Konspekt", the Polish guide's outline section),
        // scrolled into view (on a phone it is below the first screen).
        {
            const QStringList guideLines = app->workspace()->readFile(guide).split(u'\n');
            const qsizetype blockLine = guideLines.indexOf(outlineLine);
            int blockRow = -1;
            QMetaObject::invokeMethod(page, "rowOfLine", qReturnArg(blockRow), int(blockLine));
            if (auto *list = editor->property("listView").value<QQuickItem *>(); list && blockRow >= 0)
                QMetaObject::invokeMethod(list, "positionViewAtIndex", blockRow, 1 /* ListView.Center */);
            settle(200);
        }
        if (QQuickItem *text = renderedTextContaining(editor, u"Kliknij go"_s)) {
            // A quick tap (30 ms, shorter than the lists' 90 ms press delay on touch UIs).
            if (touch)
                touchTap(window, text->mapToScene(QPointF(8, text->height() / 2)), 30);
            else
                mouseClick(window, text->mapToScene(QPointF(8, text->height() / 2)));
            check(waitFor([&] { return page->property("editingRow").toInt() >= 0; }) && editorFocused(),
                  "a click or tap on a block's text starts editing it");
            // Touch: the caret a 2-px accent bar that breathes, never gone (UX benchmark round 6,
            // `phone`: Qt's blinking caret was off in a shot — "no visible caret").
            if (touch) {
                QQuickItem *focus = window->activeFocusItem();
                QQuickItem *caret = nullptr;
                check(waitFor([&] {
                          caret = focus ? findShown(focus, [](QQuickItem *i) { return i->objectName() == u"touchCaret"_s; })
                                        : nullptr;
                          return caret && caret->width() >= 2 && caret->height() > 8;
                      }),
                      "the edited block shows the touch caret");
                if (caret) {
                    bool alwaysShown = true;
                    for (int i = 0; i < 12; ++i) { // over more than a breath (1.4 s)
                        const QList<QQuickItem *> bars = caret->childItems();
                        alwaysShown = alwaysShown && !bars.isEmpty() && bars.constFirst()->opacity() >= 0.3;
                        settle(130);
                    }
                    check(alwaysShown, "the touch caret breathes but never disappears");
                }
            }
            QMetaObject::invokeMethod(page, "stopEditing");
            settle(100);
            // Scrolling with a finger that starts on text scrolls and never starts editing.
            if (touch) {
                auto *list = editor->property("listView").value<QQuickItem *>();
                const qreal before = list ? list->property("contentY").toReal() : 0;
                touchDrag(window, text->mapToScene(QPointF(text->width() / 2, text->height() / 2)), QPointF(0, -160));
                check(list && list->property("contentY").toReal() > before + 40
                              && page->property("editingRow").toInt() < 0,
                      "a finger dragged over block text scrolls the page and does not start editing");
                QMetaObject::invokeMethod(list, "positionViewAtBeginning");
                settle(200);
            }
        } else {
            check(false, "the guide shows its first outline block");
        }
        // The guide's "Link do strony: [[Remont mieszkania]]" block, scrolled to the middle.
        {
            const qsizetype linkLine = firstLineStarting(app->workspace()->readFile(guide), u"- Link do strony:"_s);
            int linkRow = -1;
            QMetaObject::invokeMethod(page, "rowOfLine", qReturnArg(linkRow), int(linkLine));
            if (auto *list = editor->property("listView").value<QQuickItem *>(); list && linkRow >= 0)
                QMetaObject::invokeMethod(list, "positionViewAtIndex", linkRow, 1 /* ListView.Center */);
            settle(200);
        }
        if (QQuickItem *text = renderedTextContaining(editor, u"page:Remont"_s)) {
            const QPointF at = linkPoint(text, u"page:Remont"_s);
            check(at.x() >= 0, "the guide shows a link to the renovation project");
            tapOrClick(window, at, touch);
            check(waitFor([app] {
                      return app->currentRoute().value(u"path"_s).toString() == u"Projekty/Remont mieszkania.md";
                  }),
                  "a click or tap on a link opens the linked page");
            app->back();
            waitFor([&] {
                page = controllerFor(guide);
                return app->currentRoute().value(u"path"_s).toString() == guide && page
                       && page->property("loaded").toBool();
            });
            editor = page ? editorOf(page) : nullptr;
        } else {
            check(false, "the guide shows its link to the renovation project");
        }
    }
    if (page && editor) {
        const QStringList lines = app->workspace()->readFile(guide).split(u'\n');
        const qsizetype line = lines.indexOf(outlineLine);
        int row = -1;
        QMetaObject::invokeMethod(page, "rowOfLine", qReturnArg(row), int(line));
        check(line >= 0 && row >= 0, "the guide has its first outline block");
        uidriver::callQml(editor, "startEditing", {QVariant(row), QVariant(-1)});
        check(waitFor([&] { return page->property("editingRow").toInt() == row; }) && editorFocused(),
              "a block starts editing and has the keyboard");
        typeChars(window, u" Żółw ąę"_s);
        check(source(page).contains(u"żeby edytować. Żółw ąę"_s), "typed keys reach the block (Polish letters)");
        // Another program (an agent's brulion-cli, Syncthing) changes the page while the block
        // is being edited and no toast is shown: the typing goes on in the block — neither the
        // "merged" toast (the first one of its list) nor the editor list's current row takes
        // the keyboard (the keys after it went nowhere).
        clearToasts(window);
        settle(200);
        typeChars(window, u" i"_s);
        {
            QFile file(app->workspace()->rootPath() + u'/' + guide);
            if (file.open(QIODevice::Append))
                file.write("\n- Dopisek innego programu: żółw\n");
        }
        check(waitFor([&] { return source(page).contains(u"Dopisek innego programu: żółw"_s); }),
              "another program's change reaches the page being edited");
        settle(300);
        check(editorFocused() && page->property("editingRow").toInt() == row,
              "the edited block keeps the keyboard after another program's change");
        typeChars(window, u" jeż"_s);
        check(source(page).contains(u"Żółw ąę i jeż"_s), "keys typed after that change reach the block");
        // Any toast arriving while typing (a reminder, a sync) leaves the keyboard there too.
        clearToasts(window);
        settle(200);
        app->toast(u"Zsynchronizowano: żółw"_s, u"info"_s);
        settle(300);
        check(editorFocused(), "a toast shown while typing leaves the keyboard in the edited block");
        // Ctrl+K is the command palette, but Qt binds it to "delete to the end of the line" in
        // text editors on Linux: the edited block must leave it to the shell's shortcut (the
        // shortcut map asks the focused item with a ShortcutOverride event first).
        if (QQuickItem *focused = window->activeFocusItem()) {
            QKeyEvent override(QEvent::ShortcutOverride, Qt::Key_K, Qt::ControlModifier);
            override.ignore();
            QCoreApplication::sendEvent(focused, &override);
            check(!override.isAccepted(), "a block being edited leaves Ctrl+K to the command palette");
        }
        sendKey(window, Qt::Key_E, Qt::ControlModifier);
        check(page->property("sourceMode").toBool(), "Ctrl+E in a block switches to Markdown source");
        check(waitFor([&] { return app->sourceModeShown(); }),
              "Markdown source turns the palette's block link commands off (AppController.sourceModeShown)");
        if (touchRun())
            checkSourceTouch(window, editor, check);
        app->requestUiAction(u"toggleSourceMode"_s);
        check(waitFor([&] { return !page->property("sourceMode").toBool(); }),
              "the \"Markdown source\" command switches back");
        check(waitFor([&] { return !app->sourceModeShown(); }), "back to blocks: the block commands are on again");
        bool saved = false;
        QMetaObject::invokeMethod(page, "save", qReturnArg(saved));
        check(saved && app->workspace()->readFile(guide).contains(u"żeby edytować. Żółw ąę"_s),
              "the edit is saved to the file");

        checkNoteMode(window, app, check, page, editor, guide);

        checkPageProperties(window, app, check, page, editor, guide);

        // Phones: a block at the bottom of the screen that starts editing is scrolled above
        // the editing toolbar (which sits on the keyboard) instead of staying under it.
        if (window->width() < 900) {
            const qsizetype lowLine = lines.indexOf(u"- Ctrl+. zwija i rozwija dzieci bloku w konspekcie."_s);
            int low = -1;
            QMetaObject::invokeMethod(page, "rowOfLine", qReturnArg(low), int(lowLine));
            auto *list = editor->property("listView").value<QQuickItem *>();
            if (list && low >= 0) {
                QMetaObject::invokeMethod(page, "stopEditing");
                QMetaObject::invokeMethod(list, "positionViewAtIndex", low, 2 /* ListView.End */);
                settle(100);
                uidriver::callQml(editor, "startEditing", {QVariant(low), QVariant(-1)});
                const auto caretBottom = [editor]() -> qreal {
                    auto *edit = editor->property("activeEditor").value<QQuickItem *>();
                    if (!edit)
                        return 1e9;
                    const QRectF r = edit->property("cursorRectangle").toRectF();
                    return edit->mapToItem(editor, r.bottomLeft()).y();
                };
                const auto visibleBottom = [editor] {
                    double bottom = 0;
                    QMetaObject::invokeMethod(editor, "visibleBottom", qReturnArg(bottom));
                    return bottom;
                };
                check(editorFocused() && waitFor([&] { return caretBottom() <= visibleBottom() + 0.5; }),
                      "a block edited at the bottom of a phone screen is not hidden under the toolbar");
                QMetaObject::invokeMethod(page, "stopEditing");
            } else {
                check(false, "the editor's list and the low block exist");
            }
        }

        // [[Pomysły na prezenty]] on the guide: the page does not exist yet.
        const QString missing = u"Pomysły na prezenty.md"_s;
        QVariantMap result;
        QMetaObject::invokeMethod(page, "activateLink", qReturnArg(result), row, u"page:Pomys%C5%82y%20na%20prezenty"_s,
                                  false);
        QObject *newPage = nullptr;
        check(waitFor([&] {
                  newPage = controllerFor(missing);
                  return app->currentRoute().value(u"path"_s).toString() == missing && newPage
                         && newPage->property("editingRow").toInt() >= 0;
              }),
              "a link to a missing page opens it with a block to type into");
        check(editorFocused(), "the new page's block has the keyboard");
        check(!app->workspace()->exists(missing), "opening a missing page does not create a file");
        if (newPage) {
            typeChars(window, u"Rower dla Oli"_s);
            QMetaObject::invokeMethod(newPage, "save", qReturnArg(saved));
            check(app->workspace()->readFile(missing).contains(u"Rower dla Oli"_s), "typing creates the new page");

            // Renamed with unsaved typing (F2 right after typing): the editor follows the
            // file, the old name never comes back as a duplicate and nothing typed is lost.
            typeChars(window, u" i Kuby"_s);
            const QString renamed = app->workspace()->renamePage(missing, u"Prezenty dla dzieci"_s);
            check(renamed == u"Prezenty dla dzieci.md"_s, "the open page is renamed");
            check(waitFor([&] {
                      return newPage->property("path").toString() == renamed
                             && app->currentRoute().value(u"path"_s).toString() == renamed;
                  }),
                  "the editor and the route follow the rename");
            QMetaObject::invokeMethod(newPage, "save", qReturnArg(saved));
            settle(100);
            check(!app->workspace()->exists(missing), "the old name does not come back");
            check(app->workspace()->readFile(renamed).contains(u"Rower dla Oli i Kuby"_s),
                  "the text typed before the rename is saved under the new name");
        }

        // 5g. Links to blocks and headings: followed, missing, copied from the palette.
        checkBlockLinks(window, app, check, controllerFor);
        // 5k. The path parts of a link to a page in a folder.
        checkLinkParts(window, app, check, controllerFor);
        // 5l. Link previews; rounded tags in linked references.
        checkLinkPreviews(window, app, check, controllerFor);
        // 5b. A picture opens as a picture (checkPictureView).
        checkPictureView(window, app, check, controllerFor);
        // 5r. A picture on a light backing in a dark theme (checkPictureBacking).
        checkPictureBacking(window, app, check);
        // 5k. PDFs: the thumbnail, the viewer, drawing on a page (checkPdfViewer).
        checkPdfViewer(window, app, check, controllerFor);
        // Audio and video: the player of an embed, the now-playing bar, the player view, a voice note.
        checkMediaPlayer(window, app, check);
        // 5q. Searching attachments: a PDF's page, a picture's recognized text.
        checkAttachmentSearch(window, app, check);
        // 5i. A drawing: opened from its embed, drawn with real input, saved by itself.
        checkDrawing(window, app, check);
        // 5j. A drawing another program wrote: its embed's frame never moves.
        checkDrawingFrame(window, app, check);
        // 5r. Pictures hold their pixels only near the view.
        checkPicturesNearTheView(window, app, check);
        // 5e. The default reminder time set on a clock in the settings; phones: the list of sections.
        checkSettingsClock(window, app, check);
        if (window->width() < 900)
            checkSettingsHome(window, app, check);
        else
            checkSettingsOpensWhereLeft(window, app, check);
        // 5f. The on-screen keyboard (phones).
        if (window->width() < 900)
            checkKeyboard(engine, window, app, check);
        // 5o. Search takes the keys (and on touch the keyboard) whenever it is shown.
        checkSearchTakesKeys(engine, window, app, check);
    } else {
        check(false, "the page view has an editor");
    }
    app->goHome();
}

int runChecks(QQmlApplicationEngine *engine, AppController *app)
{
    int failures = 0;
    const auto check = [&failures](bool ok, const char *what) {
        std::fprintf(stderr, "selftest: %s %s\n", ok ? "PASS" : "FAIL", what);
        if (!ok)
            ++failures;
    };
    const auto view = [app] { return app->currentView(); };

    if (!waitFor([app] { return app->status() == u"ready"; }, 20000)) {
        check(false, "the notebook opens");
        return failures;
    }
    auto *window = qobject_cast<QQuickWindow *>(engine->rootObjects().value(0));
    if (!window) {
        check(false, "the main window exists");
        return failures;
    }
    activateWindow(window);
    // The pages' words stay as they are written: with dictionaries installed, an English interface
    // over the Polish sample checks every word as English, and the whole page's underlines put the
    // words of a block in spans of a TextEdit, which the steps below do not look into. (The marks
    // have their own self-test: qml/dev/SpellingSelfTest.qml.)
    app->settings()->setSpellWholePage(false);
    const auto find = [window](const char *name) { return window->findChild<QObject *>(QString::fromLatin1(name)); };
    QObject *drawer = find("shellDrawer");
    if (!drawer) {
        check(false, "the drawer exists");
        return failures;
    }
    const auto isOpen = [](QObject *popup) { return popup->property("visible").toBool(); };
    const bool startCapture = QCoreApplication::arguments().contains(u"--capture"_s);

    // 0a. The shell's popups and menus are made the first time they open (docs/PERFORMANCE.md
    //     "L10"): none of them exists at the start; the four used most (the switcher, the palette,
    //     the top bar's More menu, quick capture) are built ahead later (0c). Quick capture exists
    //     from the start with --capture.
    {
        QStringList made;
        for (const char *name :
             {"shellNewPage", "shellRename", "shellShare", "shellMoveDialog", "shellDeleteDialog", "extensionQuestion",
              "topBarAiMenu", "tabSwitcher", "sidebarContextMenu", "sidebarPagesMenu", "notebookMenu"}) {
            if (find(name))
                made.append(QString::fromLatin1(name));
        }
        if (!made.isEmpty())
            std::fprintf(stderr, "selftest: made before they opened: %s\n", qPrintable(made.join(u", "_s)));
        check(made.isEmpty(), "the shell's popups and menus are not made before they open");
    }

    // 0. Started with --capture (a launcher action, or the tray while the window was hidden):
    //    quick capture opens by itself; Escape closes it and the keys reach the shell again.
    if (startCapture) {
        QObject *capture = nullptr;
        check(waitFor([&] {
                  capture = find("shellCapture");
                  return capture && capture->property("opened").toBool();
              }),
              "--capture opens quick capture");
        sendKey(window, Qt::Key_Escape);
        check(capture && waitFor([&] { return !isOpen(capture); }), "Escape closes quick capture");
    }

    // 0a. Ready at once (the default): every view built ahead, kept while away.
    checkReadyAtOnce(window, app, check);
    // 0b–0d check what "Save memory" does: on from here to 0d, starting from no hidden view.
    if (ui::MemoryPolicy *policy = ui::MemoryPolicy::instance()) {
        policy->setSavesMemory(true);
        policy->letGoNow();
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        settle(50);
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    }
    // 0b. The bottom navigation's views: kept once shown, three hidden ones a pane, the one gone
    //     to last built ahead.
    checkViewsKept(window, app, check);
    // 0c. So are the popups used most (AppShell.prebuildNext()), closed; the others still are not.
    {
        QStringList missing;
        const bool built = waitFor(
                [&] {
                    missing.clear();
                    for (const char *name : {"shellSwitcher", "shellPalette", "topBarMoreMenu", "shellCapture"}) {
                        if (!find(name))
                            missing.append(QString::fromLatin1(name));
                    }
                    return missing.isEmpty();
                },
                15000);
        if (!built)
            std::fprintf(stderr, "selftest: not built ahead: %s\n", qPrintable(missing.join(u", "_s)));
        check(built && !isOpen(find("shellSwitcher")) && !isOpen(find("shellPalette"))
                      && !isOpen(find("topBarMoreMenu")) && !find("shellRename") && !find("topBarAiMenu"),
              "the switcher, the palette, the More menu and quick capture are built in the background, closed; "
              "the other popups are not");
    }

    // 0d. Away, the app lets go of the hidden views and the closed popups.
    checkAwayLetsGo(window, app, check);
    // From here on every view shown stays, as long as the test runs: its steps come back to Tasks,
    // the Calendar and the journal hundreds of times and count on finding them as they left them
    // (a row just written, a menu's target, the editors of the journal's days counted by "5n") —
    // while the event loop's deletions are held (see "5n"), a view let go and made again would be
    // there twice. What the policy does to the views is 0b's and 0d's to check.
    if (ui::MemoryPolicy *policy = ui::MemoryPolicy::instance()) {
        policy->setSavesMemory(false); // (ready at once again, as by default)
        policy->setKeptViews(-1);
        policy->setHiddenViewMs(0);
    }

    // 1. The back key walks the history and is handled; at home it is left to the system.
    app->navigate({ { u"view"_s, u"tasks"_s } });
    bool handled = sendKey(window, Qt::Key_Back);
    check(handled && view() == u"journals", "back goes back through the history");
    handled = sendKey(window, Qt::Key_Back);
    check(!handled && view() == u"journals", "back at home is not handled (Android may close the app)");
    // 1b. Phones: a zoom in the journal at home goes out with Back first.
    if (touchRun())
        checkBackZoomsOutAtHome(window, app, check);

    // 2. + 3. The drawer (narrow windows; wide ones have the sidebar instead).
    if (window->width() < 900) {
        // Escape closes the drawer — and nothing else happens.
        QMetaObject::invokeMethod(drawer, "open");
        check(waitFor([&] { return drawer->property("opened").toBool(); }), "the drawer opens");
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return !isOpen(drawer); }) && view() == u"journals",
              "Escape closes the drawer and stays on the view");

        // An open drawer owns the keys: back/Escape never act on the view underneath it.
        app->navigate({ { u"view"_s, u"tasks"_s } });
        QMetaObject::invokeMethod(drawer, "open");
        check(waitFor([&] { return drawer->property("opened").toBool(); }), "the drawer opens again");
        sendKey(window, Qt::Key_Back);
        check(view() == u"tasks", "back with the drawer open does not navigate underneath it");
        sendKey(window, Qt::Key_Escape);
        check(waitFor([&] { return !isOpen(drawer); }) && view() == u"tasks", "Escape closes the drawer");
        handled = sendKey(window, Qt::Key_Back);
        check(handled && view() == u"journals", "after the drawer closed, back reaches the shell again");
    }

    // 3b. Rows with context menus: taps / clicks act, long presses / right-clicks open the menu.
    checkRowsAndMenus(window, app, check);
    // 3c. The task status menus (Tasks, backlinks, the agenda, a journal day) and "/" commands.
    checkTaskStatusMenus(window, app, check);
    closeMenus(window); // whatever a failed check left open
    // 3d. Tags name pages: a tag opens its page (journal, Tasks with Ctrl+click / long press, the
    //     tag list), the tag overview stays a tap away.
    checkTagLinks(window, app, check);
    closeMenus(window);
    // 3e. Folders: reveal, the row menu's "Move to…", a root folder, drag and drop (desktop),
    //     All pages as a folder browser.
    checkFolders(window, app, check);
    closeMenus(window);
    // 3e'. "Clean up": what nothing refers to, picked with real input, to the trash and back.
    checkCleanup(window, app, check);
    closeMenus(window);
    // 3e''. "Backups": a backup, a restore through its confirmation and a delete.
    checkBackups(window, app, check);
    closeMenus(window);
    // 3f. "Share → Brulion": the share dialog, to the journal and to a new page.
    checkShare(window, app, check);
    if (drawer->property("visible").toBool()) {
        QMetaObject::invokeMethod(drawer, "close");
        waitFor([&] { return !isOpen(drawer); });
    }
    app->goHome();
    // 3g. Find and replace: the bar in a note and over the journal's days, the notebook-wide view.
    checkFindAndReplace(window, app, check);
    closeMenus(window);
    // 3g'. Vim keys: a page and its source typed with Vim's keys, the mode shown, off again.
    checkVimKeys(window, app, check);
    closeMenus(window);
    // 3h. Weekly and monthly notes: opened from the shortcut's action, the page's arrows, the calendar.
    checkPeriodicNotes(window, app, check);
    closeMenus(window);
    // 3h'. Habits: added in the view, today's check ticked and opened again, a tick from the journal.
    checkHabits(window, app, check);
    closeMenus(window);
    // 3h''. The gym: switched on, a plan written into today's note, a set added in its view.
    checkGym(window, app, check);
    closeMenus(window);
    // 3h'''. Flashcards: a deck's review session by its keys (taps on touch screens), Undo.
    checkFlashcards(window, app, check);
    closeMenus(window);
    // 3h-ext. Extensions written in the notebook: approval, live reload, an error on its line, the console.
    checkExtensionPages(window, app, check);
    checkExtensionMacros(window, app, check);
    closeMenus(window);
    // 3h-canvas. A canvas: made, opened, moved, zoomed, a card added and typed, connected, undone, saved.
    checkCanvas(window, app, check);
    closeMenus(window);
    // 3h-app. Extension items in the UI (brulion.app.contribute): a top bar button and a status bar text,
    // tapped.
    checkContributions(window, app, check);
    closeMenus(window);
    // 3h-app'. The slots of 0.29: a tab's menu, the folder tree's, the bottom navigation, the
    // keyboard's toolbar, the share dialogs.
    checkContributionSlots(window, app, check);
    closeMenus(window);
    // 3h-ai'. The AI in the editor (rewrite → Replace → Undo) and the chat list's rename / delete.
    // (Before the ✨'s step, as the steps that leave the keyboard focus in a view.)
    checkAiWriting(window, app, check);
    closeMenus(window);
    // 3h-focus. A hidden view never takes the keyboard back: a dialog closed over a page, a tooltip
    // having gone while the journal was edited, gives it to the page, not to the hidden Journal.
    checkHiddenViewFocus(window, app, check);
    closeMenus(window);
    // 3h-ai. The AI assistant's ✨ on the top bar: its menu, the assistant's question, its settings.
    checkAiButton(window, app, check);
    closeMenus(window);
    // 3h-ai-draw. Drawings in an AI answer, opened large; the tool calls of a turn as the setting says.
    checkChatDrawings(window, app, check);
    closeMenus(window);
    // 3h-ai-secret. A secret an agent asks for: its private card, Show, Send as a file, Cancel.
    checkChatSecret(window, app, check);
    closeMenus(window);
    // 3h-ai-use. What an agent used, from its session logs: the row's line, the Usage… dialog.
    checkAgentUsage(window, app, check);
    closeMenus(window);
    // 3h-ai-btw. A side chat (/btw): its pane beside the conversation, out of the list.
    checkChatSideChat(window, app, check);
    closeMenus(window);
    // 3h-code. Code mode: a project, its thread, the header, the sidebar, the Changes panel, the file
    // picker and find in the thread.
    checkCodeMode(window, app, check);
    if (window->width() >= 900)
        checkCodeModeFrame(window, app, check);
    closeMenus(window);
    // 3h-ign. A page's tasks ignored from its menu, and back.
    checkIgnoreTasks(window, app, check);
    closeMenus(window);
    // 3h-qr. A note as QR codes: one code, the formats, a long note walked code by code.
    checkQrCode(window, app, check);
    closeMenus(window);
    // 3h-enc. Encrypted notes: a fragment unlocked, edited and saved; an encrypted page unlocked,
    // typed into and locked again. The app lock: the lock screen after the background, the PIN.
    checkEncryption(window, app, check);
    closeMenus(window);
    checkAppLock(window, app, check);
    closeMenus(window);
    // 3h-db. Database views: a table's cell edited, a board's card dragged to another column.
    checkDatabaseViews(window, app, check);
    closeMenus(window);
    // 3i. Focus mode, the word count, typewriter scrolling and a custom shortcut.
    checkFocusAndShortcuts(window, app, check);
    // 3j. A page's icon and cover: the page menu, their dialogs, the header, the sidebar's tree.
    checkPageLook(window, app, check);
    closeMenus(window);
    // 3k. Names with markup in the dialogs that quote them (Move, the trash confirmation).
    checkNamesWithMarkup(window, app, check);
    // 3k'. A long page's references: made only when the reader can reach them.
    checkReferencesOutOfReach(window, app, check);
    closeMenus(window);
    // 3l. A language switched at run time: the tree's daily notes follow.
    checkLanguageFollows(window, app, check);

    // 4. The command palette: Escape closes it; the focus returns to the shell.
    app->navigate({ { u"view"_s, u"tasks"_s } });
    app->requestUiAction(u"palette"_s);
    QObject *palette = nullptr;
    check(waitFor([&] {
              palette = find("shellPalette");
              return palette && palette->property("opened").toBool();
          }),
          "the command palette opens");
    if (!palette)
        return failures;
    sendKey(window, Qt::Key_Escape);
    check(waitFor([&] { return !isOpen(palette); }) && view() == u"tasks", "Escape closes the palette");
    handled = sendKey(window, Qt::Key_Back);
    check(handled && view() == u"journals", "after the palette closed, back reaches the shell again");

    // 4b. The rows of the palette and the quick switcher.
    checkPaletteRows(engine, window, app, palette, check);
    // 4c. The palette's keywords, no guess run, New page at once; Ctrl+/'s sheet.
    checkPaletteFindsAndCreates(window, app, palette, check);
    closeMenus(window);

    // 5. The block editor in the shell, and the checks that follow in the guide page.
    checkBlockEditor(engine, window, app, check);

    // 5m. Tabs, the split view, a page in a window of its own (phones: the tab switcher).
    checkTabs(window, app, check);
    closeMenus(window);

    // 5c. The event log page and a sync run's details.
    checkLogsAndSyncDetails(window, app, check);
    closeMenus(window);
    app->goHome();
    // 5c'. The sync center's conflicts: Back on a phone returns to the list.
    checkSyncConflicts(window, app, check);
    closeMenus(window);

    // 5d. The notebook switcher: to the documentation and back with one tap / click each.
    checkNotebookSwitcher(window, app, check);
    closeMenus(window);

    // 5h. Settings → Appearance: accent, sidebar entries, bottom navigation, quick note button.
    checkAppearance(engine, window, app, check);

    // 5j. The tray calendar (desktop).
    if (!touchRun()) {
        checkTrayCalendar(window, app, check);
        closeMenus(window);
    }

    // 5i. Settings → Application → "Start when you sign in": Windows only, and disabled in a
    // separate profile (the tests' BRULION_PROFILE: a Run entry would start the default one).
    {
        app->navigate({{u"view"_s, u"settings"_s}, {u"section"_s, u"app"_s}});
        check(waitFor([&] { return shownNamed(window->contentItem(), u"settingsDetailedLog"_s) != nullptr; }),
              "the application settings are shown");
        QQuickItem *startAtLogin = lastNamed(window->contentItem(), u"settingsStartAtLogin"_s);
#ifdef Q_OS_WIN
        const bool separateProfile = app->autostartAvailability() == u"profile";
        check(startAtLogin && startAtLogin->isVisible() && startAtLogin->isEnabled() == !separateProfile
                      && startAtLogin->property("checked").toBool() == app->startAtLogin(),
              "Windows offers to start at sign-in (disabled in a separate profile)");
#else
        check(startAtLogin && !startAtLogin->isVisible(), "starting at sign-in is offered on Windows only");
#endif
        // What a click on the tray icon does: desktops only, while there is a tray.
        QQuickItem *trayClick = lastNamed(window->contentItem(), u"settingsTrayClick"_s);
        check(trayClick && trayClick->isVisible() == app->isDesktop()
                      && (!app->isDesktop() || trayClick->isEnabled() == app->trayAvailable()),
              "the tray click setting is shown on desktops (enabled with a tray)");
        app->goHome();
    }

    // 5n. The views a route leaves are deleted with their editors (nothing keeps them).
    checkViewsLetGo(window, app, check);

    // 6. Closing the notebook from the UI (as a click would: from inside an event).
    const QString closedNotebook = app->workspace()->rootPath();
    QTimer::singleShot(0, app, [app] { app->closeVault(); });
    check(waitFor([app] { return app->status() == u"onboarding" && !app->workspace()->isOpen(); }),
          "closing the notebook shows onboarding and closes the vault");
    // 6a. The start screen lists it first among the recent notebooks, beside its one primary
    // action (the start screen's own self-test: onboardingselftest.h).
    {
        QQuickItem *first = nullptr;
        check(waitFor([&] {
                  first = shownNamed(window->contentItem(), u"onboardingRecent"_s);
                  return first != nullptr;
              }) && QDir(first->property("path").toString()) == QDir(closedNotebook),
              "the start screen lists the notebook just closed first");
        QQuickItem *open = shownNamed(window->contentItem(), u"onboardingOpen"_s);
        check(open && open->property("variant").toString() == u"primary"_s,
              "the start screen's primary action is “Open notebook”");
    }

    // 6b. The tray calendar without a notebook: the month and a hint, no entries.
    if (!touchRun()) {
        app->showTrayCalendar(QRect(), {});
        QQuickWindow *popup = nullptr;
        check(waitFor([&] {
                  popup = trayCalendarWindow();
                  return popup && popup->isVisible();
              }),
              "the tray calendar opens without a notebook");
        const QString hint = QCoreApplication::translate("ShellTrayCalendar",
                                                         "Open a notebook to see its tasks and reminders.");
        QQuickItem *month = popup ? shownNamed(popup->contentItem(), u"trayCalendarMonth"_s) : nullptr;
        check(month && month->property("placeholder").toString() == hint
                      && renderedTextContaining(popup->contentItem(), hint) != nullptr
                      && !shownNamed(popup->contentItem(), u"miniCalendarOpenJournal"_s),
              "without a notebook it shows the month and asks for a notebook");
        // While a notebook opens (started hidden at login, the tray clicked during indexing):
        // it says so and keeps quick capture, which waits for the notebook.
        app->openDemoVault();
        const QString opening = QCoreApplication::translate("ShellTrayCalendar", "Opening the notebook…");
        QQuickItem *captureButton = popup ? shownNamed(popup->contentItem(), u"trayCalendarCapture"_s) : nullptr;
        check(app->status() == u"loading" && month && month->property("placeholder").toString() == opening
                      && captureButton && captureButton->isVisible(),
              "while a notebook opens it says so and keeps “Quick capture…”");
        check(waitFor([&] { return app->status() == u"ready"; }, 10000) && month
                      && month->property("placeholder").toString().isEmpty(),
              "once it is open the hint goes");
        if (popup)
            popup->hide();
    }
    return failures;
}

} // namespace

void startShellSelfTest(QQmlApplicationEngine *engine, AppController *app)
{
    QTimer::singleShot(0, app, [engine, app] {
        const int failures = runChecks(engine, app);
        std::fprintf(stderr, "selftest: %d failure(s)\n", failures);
        QCoreApplication::exit(failures);
    });
}

} // namespace brulion::shell
