// Self-tests of the browser build that need the running app (tests/web, the Playwright harness;
// docs/WEB.md "Browser tests (Playwright)"): `?selftest=webpictures`, `?selftest=pen`, `?selftest=pdf`,
// `?selftest=pdfauto`, `?selftest=linkparts` and `?selftest=chat` (wasm/index.html →
// --selftest-webpictures / --selftest-pen / --selftest-pdf / --selftest-pdfauto /
// --selftest-linkparts / --selftest-chat; main.cpp starts them once the notebook is open — the
// chat's at once).
//
//   WebPicturesSelfTest   the pictures from the internet of one page as the editor fetches them
//                         (published as "brulionWebPictureSelfTest"), then an export with copies
//                         of them ("brulionExportSelfTest")
//   PenSelfTest           the drawing editor's canvas under a pen ("brulionPenSelfTest": its
//                         freehand lines with their pressures, where they are on screen)
//   PdfSelfTest           PDFs without a renderer ("brulionPdfSelfTest": where a PDF's chip and a
//                         link to it are on screen, the route, the viewer's message; with
//                         `openNow` "brulionPdfOpenSelfTest": a PDF handed to the browser outside
//                         any click)
//   LinkPartsSelfTest     the links of the rendered text holding a path part of a link
//                         ("brulionLinkPartsSelfTest": where each part is on screen) and the route
//                         shown
//   ChatSelfTest          the AI chat ("brulionChatSelfTest": what it sent, the notifications it
//                         asked for, the failures it showed)
//   MediaSelfTest         the players' engine and prober ("brulionMediaSelfTest": a second of a
//                         tone written to the temporary folder, its length probed, then played
//                         muted to its end — in the browser the page's own media element)
//   startBrowserSelfTests the flows named by the app's arguments, once the app is ready
//
// Platform-neutral: results go through `publish` (in the browser platform::publishSelfTestResult:
// a JavaScript global and a console line), so tests/app/diag runs them on the desktop. They write
// no notes; the export makes its file in memory only (and offers it as a download in the
// browser). Test output: nothing here is translated.
#pragma once

#include <QElapsedTimer>
#include <QJsonArray>
#include <QJsonObject>
#include <QObject>
#include <QPointer>
#include <QSet>
#include <QStringList>
#include <QTimer>
#include <QVariantMap>

#include <functional>
#include <memory>
#include <utility>

class QQmlApplicationEngine;
class QQuickItem;
class QQuickWindow;

namespace brulion::shell {
class AppController;
class Workspace;
} // namespace brulion::shell
namespace brulion::drawing {
struct Stroke;
}
namespace brulion::drawingview {
class DrawingCanvas;
}
namespace brulion::ioviews {
class ExportController;
}

namespace brulion::diag {

/// Where a self-test's result goes: `name` is the JavaScript global it becomes in the browser.
using PublishFn = std::function<void(const char *name, const QJsonObject &result)>;

/// What the pen test checks of a freehand line: {tool: "pen"|"highlighter", simulatePressure,
/// points, pressureMin, pressureMax, pressureFirst, pressureLast (null without points), width}.
/// The pressures as stored (clamping is the canvas's job).
QJsonObject strokeFacts(const drawing::Stroke &stroke);

/// The texts of the visible `Text` items called `objectName` under `root` (the visual tree, so
/// the delegates of views count), in tree order.
QStringList shownTexts(QQuickItem *root, const QString &objectName);

/// The pictures from the internet on one page, as the editor fetches them, then an export of the
/// notebook with copies of them. Only where the device shows such pictures without asking
/// (Workspace::webPicturesShown; tests/web seeds that): otherwise it publishes at once
/// "brulionWebPictureSelfTest" {page, done: true, refused: true, error, pictures: []} and does
/// nothing else — no fetch the user was to be asked for, no export.
///
///  1. the page's pictures as written (io::webPictureTargets: the editor's keys);
///  2. waits up to `uiGraceMs` for the editor to fetch them by itself (Workspace::
///     webPictureChanged before this test looked: `uiFetched`);
///  3. looks at the rest as the editor does (Workspace::webPicture: fetched when they may be
///     without asking; one that stays "ask" — a host of the local network — is never asked for)
///     until every one is ready, failed or "ask", at most `settleMs` (`timedOut`), and (with a
///     window) the editor shows the failures' messages, at most `uiSettleMs` more → publishes
///     "brulionWebPictureSelfTest" {page, pageScheme, done, refused: false, timedOut, elapsedMs,
///     pictures: [{url, state, error, format, width, height, uiFetched}], shownTexts (the
///     editor's "webPictureText" items; with a window)};
///  4. with `exportCopies`: ExportController (`exportFormat`, `exportScope`, webPictures
///     "include"), once the notebook is indexed; ready → saveInBrowser() when `save` (false off
///     the browser) → publishes "brulionExportSelfTest" {state, errorText, format, scope,
///     fileName, bytes, dataPictures (`src="data:image/` in the first file), warnings, saved};
///  5. finished().
class WebPicturesSelfTest : public QObject {
    Q_OBJECT
public:
    struct Options {
        QString page;          ///< vault path whose pictures are watched (main.cpp: today's journal)
        int uiGraceMs = 10000; ///< wait this long for the editor to fetch them before asking
        int settleMs = 45000;  ///< give up on pictures still loading after this
        int uiSettleMs = 5000; ///< then wait this long at most for the editor to show the failures
        int exportMs = 90000;  ///< give up on the export after this (state "timeout")
        bool exportCopies = true;
        QString exportFormat = QStringLiteral("html-single");
        QString exportScope = QStringLiteral("vault");
        bool save = true; ///< ExportController::saveInBrowser() once the file is ready
    };

    WebPicturesSelfTest(shell::Workspace *workspace, Options options, PublishFn publish, QQuickWindow *window = nullptr,
                        QObject *parent = nullptr);

    void start();
    /// The last results published (tests).
    QJsonObject picturesReport() const { return m_picturesReport; }
    QJsonObject exportReport() const { return m_exportReport; }

Q_SIGNALS:
    void finished();

private:
    void graceStep();
    void pollStep();
    void publishPictures(bool timedOut);
    void startExport();
    void exportStateChanged();
    void publishExport(const QString &state);
    void stopTimer();
    void finish();
    /// From now on every step `slot` (a member or a functor); the phase clock restarts.
    template<typename Slot>
    void runTimer(Slot &&slot)
    {
        stopTimer();
        connect(&m_timer, &QTimer::timeout, this, std::forward<Slot>(slot));
        m_phase.start();
        m_timer.start();
    }

    QPointer<shell::Workspace> m_workspace;
    Options m_options;
    PublishFn m_publish;
    QPointer<QQuickWindow> m_window;
    QStringList m_urls;
    QSet<QString> m_signalled; ///< told by the workspace (before this test looked: the editor's)
    QSet<QString> m_uiFetched;
    bool m_polling = false;
    QElapsedTimer m_clock;
    QElapsedTimer m_phase;
    QElapsedTimer m_settledAt; ///< every picture ready, failed or "ask" since
    QTimer m_timer;
    ioviews::ExportController *m_export = nullptr;
    QJsonObject m_picturesReport;
    QJsonObject m_exportReport;
    bool m_finished = false;
};

/// The drawing editor's canvas under a pen: publishes "brulionPenSelfTest" once the canvas is
/// shown and after every change of it — {found, editable, modified (not saved yet), stylusSeen,
/// zoom, strokeCount (its freehand lines), elements (all), changes, canvas: {x, y, width, height}
/// (window coordinates), strokes: [strokeFacts + bounds: {x, y, width, height} in window
/// coordinates]}. Without a canvas within the deadline: {found: false, error}.
class PenSelfTest : public QObject {
    Q_OBJECT
public:
    PenSelfTest(QQuickWindow *window, PublishFn publish, QObject *parent = nullptr);

    /// Looks for the canvas every 200 ms, up to the deadline (30 s).
    void start();
    QJsonObject report() const;
    /// The deadline of start() (tests).
    void setDeadlineMs(int ms) { m_deadlineMs = ms; }

private:
    void look();
    void publish();

    QPointer<QQuickWindow> m_window;
    PublishFn m_publish;
    QPointer<drawingview::DrawingCanvas> m_canvas;
    QTimer m_timer;
    QElapsedTimer m_clock;
    int m_deadlineMs = 30000;
    int m_changes = 0;
};

/// PDFs in the browser build (docs/WEB.md "PDFs in the browser"): every 250 ms for two minutes,
/// when it changed, publishes "brulionPdfSelfTest" — {route: {view, path} (routeSource()), chip:
/// {x, y, w, h, icon, text} (the first PDF chip on screen, "pdfEmbedChip", window coordinates) or
/// null, link: {x, y, w, h} (the first rendered text on screen whose rich text links "<a href" a
/// `.pdf`, outside a chip) or null, message (the PDF viewer's sentence, "pdfMessageText") and button
/// (its button's text, "pdfOpenElsewhere"), "" without them}. openNow(path): the PDF handed to the
/// browser at once (Workspace::openInOtherApp, outside any user gesture — a browser may block the
/// tab) → "brulionPdfOpenSelfTest" {path, opened, notices, errors}.
class PdfSelfTest : public QObject {
    Q_OBJECT
public:
    PdfSelfTest(QQuickWindow *window, shell::Workspace *workspace, PublishFn publish, QObject *parent = nullptr);

    void setRouteSource(std::function<QVariantMap()> route) { m_route = std::move(route); }
    void start();
    QJsonObject report() const;
    void openNow(const QString &path);
    /// How long start() keeps looking (tests).
    void setDurationMs(int ms) { m_durationMs = ms; }

private:
    void look();

    QPointer<QQuickWindow> m_window;
    QPointer<shell::Workspace> m_workspace;
    PublishFn m_publish;
    std::function<QVariantMap()> m_route;
    QTimer m_timer;
    QElapsedTimer m_clock;
    QJsonObject m_last;
    int m_durationMs = 120000;
};

/// The path parts of a link (docs/SYNTAX.md §2 "Path parts") on screen, for a real browser's mouse
/// and touch: every 250 ms it looks for the shown rich text holding a part: link (the first one in
/// the visual tree), samples linkAt() over it on a 2-px grid and publishes "brulionLinkPartsSelfTest"
/// when anything changed — {ready (such a text is shown), parts: [{href, x, y, width, height}]
/// (window coordinates, one box per href: the links of that text), route: {view, path}
/// (AppController::currentRoute)}. It writes nothing: the test seeds the notes.
class LinkPartsSelfTest : public QObject {
    Q_OBJECT
public:
    LinkPartsSelfTest(QQuickWindow *window, shell::AppController *app, PublishFn publish, QObject *parent = nullptr);

    void start();
    QJsonObject report() const;
    /// The boxes of the links of `text` (a rich Text / TextEdit with linkAt()), window coordinates.
    static QJsonArray linkBoxes(QQuickItem *text);

private:
    void look();

    QPointer<QQuickWindow> m_window;
    QPointer<shell::AppController> m_app;
    PublishFn m_publish;
    QTimer m_timer;
    QJsonObject m_last;
};

/// The AI chat (`?selftest=chat`, "brulionChatSelfTest"; also what lets a test tab's `?route=` open a
/// conversation with its prompt): the conversations a message was written to (`sent`), the
/// notifications the chat asked for (`notified`: path, title, text, question) and the failures it showed
/// (`failures`) — what a page's script cannot read off the canvas. Published at the start and on
/// every change.
class ChatSelfTest : public QObject {
    Q_OBJECT
public:
    ChatSelfTest(shell::Workspace *workspace, PublishFn publish, QObject *parent = nullptr);

    void start();
    QJsonObject report() const { return m_report; }

private:
    void sent(const QString &path);
    void notified(const QString &path, const QString &title, const QString &text, bool question);
    void failed();
    void publish();

    QPointer<shell::Workspace> m_workspace;
    PublishFn m_publish;
    QStringList m_sent;
    QJsonArray m_notified;
    QStringList m_failures;
    QJsonObject m_report;
};

/// The players of this build on a WAV file it writes (`?selftest=media`): {probed: {ok, durationMs,
/// error}, played: {durationMs, reachedMs, ended, error}, ok}. Muted (a browser plays a muted
/// element without a user's gesture).
class MediaSelfTest : public QObject {
    Q_OBJECT
public:
    MediaSelfTest(PublishFn publish, QObject *parent = nullptr);
    ~MediaSelfTest() override;

    void start();
    QJsonObject report() const { return m_report; }

private:
    void play();
    void finish(const QString &why);

    PublishFn m_publish;
    QString m_file;
    QJsonObject m_report;
    struct Parts;
    std::unique_ptr<Parts> m_parts;
    qint64 m_reached = 0;
    bool m_done = false;
};

/// main.cpp, the browser: starts the flows `args` names (--selftest-webpictures: the pictures of
/// today's journal; --selftest-pen; --selftest-pdf; --selftest-pdfauto: the PDF test opening
/// `assets/wykład.pdf` itself 2 s after; --selftest-linkparts) once `app`'s status is "ready" (at
/// once when it already is); --selftest-chat at once (a start route's message goes as soon as the
/// notebook is ready). Nothing without those arguments.
void startBrowserSelfTests(QQmlApplicationEngine *engine, shell::AppController *app, const QStringList &args,
                           PublishFn publish);

} // namespace brulion::diag
