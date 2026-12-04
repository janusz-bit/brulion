// Brulion — offline-first Markdown notes. SPDX-License-Identifier: AGPL-3.0-or-later
//
// Self-test of the Android bridge (src/platform/android) on a device or emulator, driven by
// scripts/android-emulator-test.sh — not part of the app. Writes "SELFTEST ..." lines to
// logcat: the permission state, two rounds of scheduleReminders() (a reminder in 45 s, an alarm
// in 75 s ringing 1 minute, one in the past that must be skipped), two files saved to Downloads
// (saveToDownloads: MediaStore), every activated() tap and every "Done" tap (reminders 101 and
// 104 are on tasks: their notifications have the button; takeDoneRequests()). 104 comes due in
// 200 s, after the script killed the process: its tap waits in the queue for the next start.
// Timers' ends (scheduleTimer, TimerAlarms.kt — brulion.timer's notification with the app closed): 201 in
// 60 s armed before the two scheduleReminders() rounds (which must not drop it), 202 cancelled,
// one in the past refused, 203 in 240 s, after the script killed the process. A PDF
// page through Android's PdfRenderer (pdfpages.h: a 1-page PDF written here with a red square, its
// page count, its size and two pixels). An AI agent on another computer at work (setAgentWork():
// AgentService.kt, the foreground service), started by a tap whose path is "selftest/agent": a
// tick a second with the app's state while it runs — Qt's event loop goes on in the background —,
// its notification's Stop (agentStopRequested()) ending it.

#include "android/androidbridge.h"
#include "pdfpages.h"

#include <QDateTime>
#include <QDir>
#include <QGuiApplication>
#include <QJsonArray>
#include <QJsonObject>
#include <QLoggingCategory>
#include <QPageSize>
#include <QPainter>
#include <QPdfWriter>
#include <QStandardPaths>
#include <QTimer>

#include <algorithm>
#include <memory>
#include <vector>

using namespace Qt::StringLiterals;
using brulion::platform::AndroidBridge;
namespace platform = brulion::platform;

namespace {

Q_STATIC_LOGGING_CATEGORY(lcSelfTest, "brulion.selftest")

QJsonObject reminder(int id, const QString &title, qint64 at, bool alarm, const QString &path, int line)
{
    QJsonObject item{{u"id"_s, id},       {u"title"_s, title}, {u"body"_s, u"Brulion self-test"_s},
                     {u"at"_s, at},       {u"alarm"_s, alarm}, {u"path"_s, path},
                     {u"line"_s, line}};
    if (alarm)
        item.insert(u"ringMinutes"_s, 1);
    return item;
}

void logPermissions(const char *when, const AndroidBridge *bridge)
{
    qCWarning(lcSelfTest, "SELFTEST permissions(%s) allFiles=%d notifications=%d exact=%d fullScreen=%d",
              when, bridge->hasAllFilesAccess(), bridge->notificationPermission(),
              bridge->canScheduleExact(), bridge->canUseFullScreenIntent());
}

} // namespace

int main(int argc, char *argv[])
{
    QGuiApplication app(argc, argv);
    AndroidBridge *bridge = AndroidBridge::instance();

    // An AI agent at work: started by a "tap" (the script's am start), a tick a second meanwhile.
    auto *ticks = new QTimer(&app);
    ticks->setInterval(1000);
    int tick = 0;
    QObject::connect(ticks, &QTimer::timeout, &app, [&tick] {
        qCWarning(lcSelfTest, "SELFTEST agent-tick n=%d state=%d", ++tick, int(QGuiApplication::applicationState()));
    });
    QObject::connect(bridge, &AndroidBridge::activated, &app, [ticks](const QString &path, int line) {
        qCWarning(lcSelfTest, "SELFTEST activated path=%s line=%d", qUtf8Printable(path), line);
        if (path != u"selftest/agent")
            return;
        AndroidBridge::setAgentWork(u"Udawany agent odpowiada…"_s, u"Na raspberry-pi-4 · Zażółć gęślą jaźń"_s,
                                    u"Zatrzymaj"_s, false);
        ticks->start();
        qCWarning(lcSelfTest, "SELFTEST agent-work started");
    });
    QObject::connect(bridge, &AndroidBridge::agentStopRequested, &app, [ticks] {
        ticks->stop();
        AndroidBridge::setAgentWork(QString(), QString(), QString(), false);
        qCWarning(lcSelfTest, "SELFTEST agent-stop");
    });
    QObject::connect(bridge, &AndroidBridge::doneRequestsQueued, &app, [bridge] {
        for (const QJsonValue &value : bridge->takeDoneRequests()) {
            const QJsonObject done = value.toObject();
            qCWarning(lcSelfTest, "SELFTEST done key=%s local=%s path=%s line=%d day=%s",
                      qUtf8Printable(done.value(u"key"_s).toString()),
                      qUtf8Printable(done.value(u"local"_s).toString()),
                      qUtf8Printable(done.value(u"path"_s).toString()), done.value(u"line"_s).toInt(),
                      qUtf8Printable(done.value(u"day"_s).toString()));
        }
    });
    QObject::connect(bridge, &AndroidBridge::permissionsChanged, &app,
                     [bridge] { logPermissions("changed", bridge); });
    logPermissions("start", bridge);

    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    // 101 and 104 are tasks' reminders ("Done" in their notifications).
    const auto task = [now](int id, const QString &title, qint64 in, const QString &path, int line) {
        QJsonObject item = reminder(id, title, now + in, false, path, line);
        item.insert(u"key"_s, u"selftest-%1"_s.arg(id));
        item.insert(u"local"_s, QDateTime::fromMSecsSinceEpoch(now + in).toString(u"yyyy-MM-ddTHH:mm"_s));
        item.insert(u"task"_s, true);
        return item;
    };
    const QJsonArray items{
            task(101, u"Przypomnienie — zażółć gęślą jaźń"_s, 45'000, u"dziennik/2026-10-14.md"_s, 3),
            reminder(102, u"Alarm — pobudka"_s, now + 75'000, true, u"strony/Łódź.md"_s, 7),
            reminder(103, u"Przeszłe"_s, now - 60'000, false, u"stare.md"_s, 1),
            task(104, u"Zadanie przy zamkniętej aplikacji"_s, 200'000, u"strony/Źródła.md"_s, 9),
    };
    // Timers' ends, apart from the reminders: armed first, the rounds below keep them.
    const auto timer = [now](int id, const QString &title, qint64 in) {
        QJsonObject item = reminder(id, title, now + in, false, QString(), 0);
        item.insert(u"timer"_s, true);
        return item;
    };
    const struct {
        int id;
        qint64 in;
        const char *title;
    } timers[] = {{201, 60'000, "Przerwa — czas na serię"},
                  {202, 35'000, "Odwołany minutnik"},
                  {204, -5'000, "Przeszły minutnik"},
                  {203, 240'000, "Minutnik przy zamkniętej aplikacji"}};
    for (const auto &t : timers) {
        const auto result = bridge->scheduleTimer(timer(t.id, QString::fromUtf8(t.title), t.in));
        qCWarning(lcSelfTest, "SELFTEST timer id=%d ok=%d armed=%d exact=%d error=%s", t.id, result.ok,
                  result.scheduled, result.exact, qUtf8Printable(result.error));
    }
    qCWarning(lcSelfTest, "SELFTEST timer-cancel id=202 ok=%d", bridge->cancelTimer(202));
    // Twice: replacing the set with the same items must be idempotent.
    for (int round = 1; round <= 2; ++round) {
        const auto result = bridge->scheduleReminders(items);
        qCWarning(lcSelfTest, "SELFTEST schedule round=%d ok=%d scheduled=%d exact=%d error=%s", round,
                  result.ok, result.scheduled, result.exact, qUtf8Printable(result.error));
    }
    // "Save to Downloads" of the export, without any storage permission (MediaStore, Android
    // 10+): twice, the second one gets another name from the system.
    for (int round = 1; round <= 2; ++round) {
        const auto saved = bridge->saveToDownloads(u"Brulion — zażółć.txt"_s, u"text/plain"_s,
                                                   "Zażółć gęślą jaźń\n"_ba.repeated(1000));
        qCWarning(lcSelfTest, "SELFTEST download round=%d ok=%d unsupported=%d name=%s error=%s", round, saved.ok,
                  saved.unsupported, qUtf8Printable(saved.name), qUtf8Printable(saved.error));
    }
    // A PDF page as a picture (pdfpages_android.cpp → PdfPages.kt): A4 at one pixel a point, a red
    // square 100–300 pt from the top left.
    {
        const QString dir = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
        QDir().mkpath(dir);
        const QString pdf = dir + u"/Wykład ćwiczenia.pdf"_s;
        {
            QPdfWriter writer(pdf);
            writer.setResolution(72);
            writer.setPageSize(QPageSize(QPageSize::A4));
            writer.setPageMargins(QMarginsF(0, 0, 0, 0));
            QPainter painter(&writer);
            painter.fillRect(QRectF(100, 100, 200, 200), Qt::red);
            QFont font;
            font.setPointSize(24);
            painter.setFont(font);
            painter.drawText(QPointF(60, 500), u"Zażółć gęślą jaźń"_s);
        }
        const platform::PdfInfo info = platform::pdfInfo(pdf);
        // The count and the first page's size only (the page picker).
        const platform::PdfInfo first = platform::pdfInfo(pdf, false);
        const QSizeF firstSize = first.pagePoints.value(0);
        QString error;
        const QImage page = platform::renderPdfPage(pdf, 1, 842, &error);
        qCWarning(lcSelfTest,
                  "SELFTEST pdf backend=%s pages=%d first=%dx%d width=%d height=%d centre=%s corner=%s error=%s",
                  qUtf8Printable(platform::pdfBackendName()), info.pages,
                  first.pages == 1 && first.pagePoints.size() == 1 ? qRound(firstSize.width()) : -1,
                  qRound(firstSize.height()), page.width(), page.height(),
                  qUtf8Printable(page.isNull() ? QString() : page.pixelColor(200, 200).name()),
                  qUtf8Printable(page.isNull() ? QString() : page.pixelColor(5, 5).name()),
                  qUtf8Printable(error.isEmpty() ? info.error : error));
        // The PDF viewer's reader (a PdfRenderer session): a part of the page drawn on its own
        // equals the whole page's crop; text where Android has the APIs (15+, API 35).
        const std::unique_ptr<platform::PdfReader> reader = platform::PdfReader::open(pdf);
        const QSize full(595, 842);
        const QRect clip(150, 150, 100, 100);
        const QImage whole = reader ? reader->render(1, full).convertToFormat(QImage::Format_RGB32) : QImage();
        const QImage part = reader ? reader->render(1, full, clip).convertToFormat(QImage::Format_RGB32) : QImage();
        double difference = 255;
        if (!whole.isNull() && part.size() == clip.size()) {
            const QImage crop = whole.copy(clip);
            double sum = 0;
            for (int y = 0; y < part.height(); ++y) {
                for (int x = 0; x < part.width(); ++x) {
                    const QRgb a = part.pixel(x, y);
                    const QRgb b = crop.pixel(x, y);
                    sum += qAbs(qRed(a) - qRed(b)) + qAbs(qGreen(a) - qGreen(b)) + qAbs(qBlue(a) - qBlue(b));
                }
            }
            difference = sum / (3.0 * part.width() * part.height());
        }
        const auto found = reader ? reader->find(1, u"GESLA"_s) : QList<platform::PdfTextHit>();
        const int hits = reader ? int(found.size()) : -1;
        const bool inText = !found.isEmpty() && !found.first().rects.isEmpty()
                            && found.first().rects.first().intersects(QRectF(40, 460, 400, 60));
        qCWarning(lcSelfTest, "SELFTEST pdf-reader region=%d text=%d hits=%d rect=%d api=%d", difference <= 6,
                  platform::pdfTextAvailable(), hits, inText, QNativeInterface::QAndroidApplication::sdkVersion());
        // More sessions than PdfPages.MAX_SESSIONS (16): the oldest is closed under its reader,
        // which then fails and says it is lost (the pool drops it); the newest still draws.
        std::vector<std::unique_ptr<platform::PdfReader>> many;
        for (int i = 0; i < 17; ++i)
            many.push_back(platform::PdfReader::open(pdf));
        const bool allOpen = std::ranges::all_of(many, [](const auto &r) { return r != nullptr; });
        const bool oldestFails = allOpen && many.front()->render(1, QSize(60, 84)).isNull();
        qCWarning(lcSelfTest, "SELFTEST pdf-sessions opened=%d oldest-lost=%d newest-draws=%d", allOpen,
                  oldestFails && many.front()->lost(),
                  allOpen && !many.back()->lost() && !many.back()->render(1, QSize(60, 84)).isNull());
    }
    return QGuiApplication::exec();
}
