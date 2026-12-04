// The bridge to Rust (src/core/bridge, rust/crates/brulion-bridge; docs/RUST.md, Phase 0): text both
// ways (Polish, emoji, a lone surrogate, NUL), positions UTF-16 ↔ UTF-8 against a C++ reckoning on
// rows and generated text, QDate ↔ Rust's dates (no year 0, jiff's range) and Rust's date
// arithmetic, parsing and weekdays against QDate's (differential, R6), status values instead of
// exceptions (R10), Rust's log records in the right categories and levels (and filtered by them),
// tr! through Qt's translator (R12), and the host's clock, HTTP and processes (R7) in round trips
// that start in Rust: responses of any status, a refused connection, a timeout, a cancel, a bad URL;
// a process's output, input, environment, exit code, a kill and a program that does not exist —
// each answered on the main thread, also when asked from another one.
#include "bridge/dates.h"
#include "bridge/host.h"
#include "bridge/qstring.h"
#include "bridge/runtime.h"
#include "bridge/status.h"
#include "bridge/text.h"
#include "brulion-bridge/host.rs.h"
#include "brulion-bridge/log.rs.h"
#include "brulion-bridge/tr.rs.h"
#include "differential.h"
#include "testtiming.h"

#include <QCoreApplication>
#include <QDate>
#include <QFile>
#include <QLoggingCategory>
#include <QMutex>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTest>
#include <QThread>
#include <QTranslator>

#include <cstdio>
#include <optional>

using namespace Qt::StringLiterals;
using namespace brulion;

namespace {

// The child processes of the process tests: this test's program started again.
constexpr char ChildEcho[] = "--bridge-child-echo";
constexpr char ChildSleep[] = "--bridge-child-sleep";

int runChild(int argc, char **argv)
{
    if (argc > 1 && qstrcmp(argv[1], ChildEcho) == 0) {
        QFile in;
        if (!in.open(stdin, QIODevice::ReadOnly))
            return 1;
        const QByteArray input = in.readAll();
        // (qEnvironmentVariable: Windows' wide environment; qgetenv gives its ANSI code page there.)
        const QByteArray out = "Zażółć:" + input + ":" + qEnvironmentVariable("BRULION_BRIDGE_TEST").toUtf8() + ":"
                               + (qEnvironmentVariableIsSet("BRULION_BRIDGE_GONE") ? "set" : "unset");
        std::fwrite(out.constData(), 1, std::size_t(out.size()), stdout);
        std::fputs("błąd", stderr);
        return 3;
    }
    QThread::sleep(60);
    return 0;
}

/// Messages of the brulion.* categories while installed (the log tests).
struct Captured {
    QtMsgType type;
    QByteArray category;
    QString message;
};
QMutex capturedMutex;
QList<Captured> captured;
QtMessageHandler previousHandler = nullptr;

void capture(QtMsgType type, const QMessageLogContext &context, const QString &message)
{
    if (context.category && QByteArray(context.category).startsWith("brulion")) {
        const QMutexLocker locker(&capturedMutex);
        captured.append({type, QByteArray(context.category), message});
        return;
    }
    if (previousHandler)
        previousHandler(type, context, message);
}

/// A translator of one context, as a .qm file would be.
class PolishTranslator : public QTranslator {
public:
    QString translate(const char *context, const char *source, const char *disambiguation, int) const override
    {
        if (qstrcmp(context, "brulion::test") != 0)
            return {};
        if (qstrcmp(source, "Sync") == 0)
            return u"Synchronizacja"_s;
        if (qstrcmp(source, "Normal") == 0)
            return qstrcmp(disambiguation, "text width") == 0 ? u"Normalna"_s : u"Zwykły"_s;
        return {};
    }
    bool isEmpty() const override { return false; }
};

/// HTTP/1.1 on 127.0.0.1 answering from the request's path: /ok (200, Polish text, its method and
/// body echoed in headers), /missing (404 with a body), /silent (never answers).
class TinyServer : public QObject {
public:
    TinyServer()
    {
        m_server.listen(QHostAddress::LocalHost);
        connect(&m_server, &QTcpServer::newConnection, this, [this] {
            while (QTcpSocket *socket = m_server.nextPendingConnection()) {
                socket->setParent(this);
                connect(socket, &QTcpSocket::readyRead, this, [this, socket] { onData(socket); });
            }
        });
    }
    QString url(const QString &path) const { return u"http://127.0.0.1:%1%2"_s.arg(m_server.serverPort()).arg(path); }

private:
    void onData(QTcpSocket *socket)
    {
        QByteArray &buffer = m_buffers[socket];
        buffer += socket->readAll();
        const qsizetype headerEnd = buffer.indexOf("\r\n\r\n");
        if (headerEnd < 0)
            return;
        const QList<QByteArray> lines = buffer.left(headerEnd).split('\n');
        const QList<QByteArray> requestLine = lines.value(0).trimmed().split(' ');
        qsizetype length = 0;
        QByteArray header;
        for (const QByteArray &line : lines) {
            const QByteArray lower = line.trimmed().toLower();
            if (lower.startsWith("content-length:"))
                length = lower.mid(15).trimmed().toLongLong();
            if (lower.startsWith("x-brulion:"))
                header = line.trimmed().mid(10).trimmed();
        }
        if (buffer.size() < headerEnd + 4 + length)
            return;
        const QByteArray body = buffer.mid(headerEnd + 4, length);
        const QByteArray method = requestLine.value(0);
        const QByteArray path = requestLine.value(1);
        if (path == "/silent")
            return;
        QByteArray content = path == "/ok" ? "Zażółć gęślą jaźń" : "Nie ma";
        const QByteArray status = path == "/ok" ? "200 OK" : "404 Not Found";
        const QByteArray response = "HTTP/1.1 " + status + "\r\nContent-Type: text/plain; charset=utf-8\r\n"
                                    + "X-Method: " + method + "\r\nX-Body: " + body + "\r\nX-Header: " + header
                                    + "\r\nContent-Length: " + QByteArray::number(content.size())
                                    + "\r\nConnection: close\r\n\r\n" + content;
        socket->write(response);
        socket->disconnectFromHost();
    }

    QTcpServer m_server;
    QHash<QTcpSocket *, QByteArray> m_buffers;
};

rs::host::HostHttpRequest request(const QString &method, const QString &url, quint32 timeoutMs = 0)
{
    rs::host::HostHttpRequest r;
    r.method = bridge::toRustString(method);
    r.url = bridge::toRustString(url);
    r.timeout_ms = timeoutMs;
    return r;
}

/// The result of one probe, waited for on the main thread.
template<typename Result>
class Waiter {
public:
    std::optional<Result> result;
    bool onMainThread = false;
    void accept(quint64 token, const Result &r)
    {
        if (token != m_token)
            return;
        result = r;
        onMainThread = QThread::currentThread() == QCoreApplication::instance()->thread();
    }
    void setToken(quint64 token) { m_token = token; }
    bool wait()
    {
        return QTest::qWaitFor([this] { return result.has_value(); }, test::kRoomyMs);
    }

private:
    quint64 m_token = 0;
};

quint64 nextToken()
{
    static quint64 token = 0;
    return ++token;
}

bridge::HttpProbeResult fetch(rs::host::HostHttpRequest r, bool cancel = false)
{
    Waiter<bridge::HttpProbeResult> waiter;
    const quint64 token = nextToken();
    waiter.setToken(token);
    const QMetaObject::Connection connection =
            QObject::connect(&bridge::HostProbe::instance(), &bridge::HostProbe::httpDone,
                             [&waiter](quint64 t, const bridge::HttpProbeResult &result) { waiter.accept(t, result); });
    const std::uint64_t id = rs::host::probe_http(std::move(r), token);
    if (cancel)
        rs::host::probe_http_cancel(id);
    // Never before the call that started it returns.
    if (waiter.result)
        qWarning("the callback ran inside probe_http");
    const bool done = waiter.wait();
    QObject::disconnect(connection);
    if (!done || !waiter.onMainThread)
        return {};
    return *waiter.result;
}

bridge::ProcessProbeResult run(rs::host::HostCommand command, bool kill = false)
{
    Waiter<bridge::ProcessProbeResult> waiter;
    const quint64 token = nextToken();
    waiter.setToken(token);
    const QMetaObject::Connection connection = QObject::connect(
            &bridge::HostProbe::instance(), &bridge::HostProbe::processDone,
            [&waiter](quint64 t, const bridge::ProcessProbeResult &result) { waiter.accept(t, result); });
    const std::uint64_t id = rs::host::probe_process(std::move(command), token);
    if (kill) {
        QTest::qWait(300);
        rs::host::probe_process_kill(id);
    }
    const bool done = waiter.wait();
    QObject::disconnect(connection);
    if (!done || !waiter.onMainThread)
        return {};
    return *waiter.result;
}

rs::host::HostCommand self(const char *mode)
{
    rs::host::HostCommand c;
    c.program = bridge::toRustString(QCoreApplication::applicationFilePath());
    c.args.push_back(rust::String(mode));
    return c;
}

} // namespace

class TestBridge : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void initTestCase();
    void runtime();
    void textRoundTrip_data();
    void textRoundTrip();
    void bytes();
    void positions_data();
    void positions();
    void positionsOfGeneratedText();
    void dates_data();
    void dates();
    void dateArithmeticAgreesWithQDate();
    void datesFromIso_data();
    void datesFromIso();
    void statusValues();
    void logRecords();
    void logFilteredByCategory();
    void translations();
    void clock();
    void httpResponses();
    void httpFailures();
    void httpFromAnotherThread();
    void processes();
};

void TestBridge::initTestCase()
{
    bridge::installRust();
    bridge::installRust(); // a second call changes nothing
}

void TestBridge::runtime()
{
    QVERIFY(QRegularExpression(u"^\\d+\\.\\d+\\.\\d+"_s).match(bridge::rustVersion()).hasMatch());
    QVERIFY(!bridge::rustTarget().isEmpty());
}

void TestBridge::textRoundTrip_data()
{
    QTest::addColumn<QString>("text");
    QTest::addColumn<QString>("expected");
    QTest::newRow("empty") << QString() << QString();
    QTest::newRow("Polish") << u"Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ"_s << u"Zażółć gęślą jaźń ĄĆĘŁŃÓŚŹŻ"_s;
    QTest::newRow("emoji and ZWJ") << u"👩‍💻 i 🇵🇱"_s << u"👩‍💻 i 🇵🇱"_s;
    QTest::newRow("combining") << u"é i ą"_s << u"é i ą"_s;
    QTest::newRow("NUL inside") << QString::fromUtf8("a\0b", 3) << QString::fromUtf8("a\0b", 3);
    QTest::newRow("CRLF and tab") << u"wiersz\r\n\tdrugi"_s << u"wiersz\r\n\tdrugi"_s;
    // A lone surrogate (a QString may hold one; UTF-8 cannot): U+FFFD, one unit for one.
    QTest::newRow("lone surrogate") << (u"x"_s + QChar(0xD83D) + u"y"_s) << u"x�y"_s;
}

void TestBridge::textRoundTrip()
{
    QFETCH(QString, text);
    QFETCH(QString, expected);
    // Through Rust and back: tr! with no translation gives its text.
    const bridge::Utf8 utf8(text);
    const QString back = bridge::toQString(rs::tr::translate("brulion::nothing", utf8.str(), ""));
    QCOMPARE(back, expected);
    QCOMPARE(bridge::toQString(bridge::toRustString(text)), expected);
    QCOMPARE(back.size(), text.size());
}

void TestBridge::bytes()
{
    const QByteArray data = QByteArray("\0\xff\x80ąę", 7);
    const rust::Vec<std::uint8_t> vec = bridge::toRustVec(data);
    QCOMPARE(vec.size(), std::size_t(7));
    QCOMPARE(bridge::toQByteArray(vec), data);
    QCOMPARE(bridge::toQByteArray(bridge::toSlice(data)), data);
    QCOMPARE(bridge::toSlice(QByteArray()).size(), std::size_t(0));
    QByteArray target(4, 'x');
    rust::Slice<std::uint8_t> slice = bridge::toMutableSlice(target);
    slice[0] = 'y';
    QCOMPARE(target, "yxxx"_ba);
}

void TestBridge::positions_data()
{
    QTest::addColumn<QString>("text");
    QTest::addColumn<int>("utf16");
    QTest::addColumn<int>("utf8");
    QTest::addColumn<int>("utf16Back");
    QTest::newRow("start") << u"zażółć"_s << 0 << 0 << 0;
    QTest::newRow("after ż") << u"zażółć"_s << 3 << 4 << 3;
    QTest::newRow("end") << u"zażółć"_s << 6 << 10 << 6;
    QTest::newRow("past the end") << u"zażółć"_s << 99 << 10 << 6;
    QTest::newRow("negative") << u"zażółć"_s << -5 << 0 << 0;
    QTest::newRow("inside a surrogate pair") << u"a😀b"_s << 2 << 1 << 1;
    QTest::newRow("after the pair") << u"a😀b"_s << 3 << 5 << 3;
    QTest::newRow("combining") << u"éx"_s << 2 << 3 << 2;
    QTest::newRow("ZWJ sequence") << u"👩‍💻!"_s << 5 << 11 << 5;
    QTest::newRow("empty") << QString() << 0 << 0 << 0;
}

void TestBridge::positions()
{
    QFETCH(QString, text);
    QFETCH(int, utf16);
    QFETCH(int, utf8);
    QFETCH(int, utf16Back);
    const bridge::Utf8Text mapped(text);
    QCOMPARE(mapped.toUtf8(utf16), std::size_t(utf8));
    QCOMPARE(mapped.toUtf16(std::size_t(utf8)), qsizetype(utf16Back));
    QCOMPARE(mapped.utf16Length(), text.size());
    QCOMPARE(rs::text::utf8_offset(mapped.str(), std::size_t(std::max(utf16, 0))), std::size_t(utf8));
}

void TestBridge::positionsOfGeneratedText()
{
    // Every boundary of generated text: Rust's map against a reckoning in C++ (the length of the
    // QString of the first n bytes).
    const QList<QString> texts = test::differentialTexts(20261204, 200);
    for (const QString &text : texts) {
        const bridge::Utf8Text mapped(text);
        const QByteArray utf8 = mapped.bytes();
        QCOMPARE(mapped.utf16Length(), text.size());
        qsizetype units = 0;
        for (qsizetype byte = 0; byte <= utf8.size(); ++byte) {
            const bool boundary = byte == utf8.size() || (uchar(utf8.at(byte)) & 0xC0) != 0x80;
            if (!boundary)
                continue;
            units = QString::fromUtf8(utf8.left(byte)).size();
            if (mapped.toUtf16(std::size_t(byte)) != units || mapped.toUtf8(units) != std::size_t(byte))
                QFAIL(qPrintable(u"%1 at byte %2: %3 units, Rust %4 / %5"_s.arg(test::shown(text))
                                         .arg(byte)
                                         .arg(units)
                                         .arg(mapped.toUtf16(std::size_t(byte)))
                                         .arg(mapped.toUtf8(units))));
        }
    }
}

void TestBridge::dates_data()
{
    QTest::addColumn<QDate>("date");
    QTest::addColumn<bool>("inRust");
    QTest::newRow("today's kind") << QDate(2026, 10, 14) << true;
    QTest::newRow("leap day") << QDate(2024, 2, 29) << true;
    QTest::newRow("year 1") << QDate(1, 1, 1) << true;
    QTest::newRow("1 BC") << QDate(-1, 12, 31) << true;
    QTest::newRow("2 BC leap day") << QDate(-5, 2, 29) << true;   // proleptic: 5 BC is jiff's -4, a leap year
    QTest::newRow("jiff's first") << QDate(-10000, 1, 1) << true; // jiff -9999
    QTest::newRow("before jiff") << QDate(-10001, 12, 31) << false;
    QTest::newRow("jiff's last") << QDate(9999, 12, 31) << true;
    QTest::newRow("after jiff") << QDate(10000, 1, 1) << false;
    QTest::newRow("invalid") << QDate() << false;
}

void TestBridge::dates()
{
    QFETCH(QDate, date);
    QFETCH(bool, inRust);
    const rs::Date crossed = bridge::toRust(date);
    QCOMPARE(bridge::toQDate(crossed), date);
    // Rust knows it (its weekday) or says it is none.
    const std::uint8_t weekday = rs::date_iso_weekday(crossed);
    QCOMPARE(weekday != 0, inRust);
    if (inRust)
        QCOMPARE(int(weekday), date.dayOfWeek());
}

void TestBridge::dateArithmeticAgreesWithQDate()
{
    // Differential (R6): Rust's date arithmetic and weekdays against QDate's on generated dates.
    QRandomGenerator random(20261014);
    QList<QPair<QDate, int>> inputs = {{QDate(1, 1, 1), -1},    {QDate(-1, 12, 31), 1},  {QDate(2026, 12, 31), 1},
                                       {QDate(2024, 2, 28), 1}, {QDate(2100, 2, 28), 1}, {QDate(1582, 10, 4), 1}};
    for (int i = 0; i < 2000; ++i) {
        const QDate date = QDate(1, 1, 1).addDays(random.bounded(-3000000, 3000000));
        inputs.append({date, random.bounded(-200000, 200000)});
    }
    const bool agree = test::agree(
            "date + days", inputs, [](const QPair<QDate, int> &in) { return in.first.addDays(in.second); },
            [](const QPair<QDate, int> &in) {
                const rs::DateResult r = rs::date_add_days(bridge::toRust(in.first), in.second);
                return bridge::ok(r.status) ? bridge::toQDate(r.date) : QDate();
            },
            [](const QPair<QDate, int> &in) { return u"%1 %2"_s.arg(in.first.toString(Qt::ISODate)).arg(in.second); });
    QVERIFY(agree);
    QList<QDate> dates;
    for (const auto &in : inputs)
        dates.append(in.first);
    QVERIFY(test::agree(
            "ISO weekday", dates, [](QDate d) { return d.dayOfWeek(); },
            [](QDate d) { return int(rs::date_iso_weekday(bridge::toRust(d))); },
            [](QDate d) { return d.toString(Qt::ISODate); }));
}

void TestBridge::datesFromIso_data()
{
    QTest::addColumn<QString>("text");
    for (const QString &text :
         {u"2026-10-14"_s,  u"2024-02-29"_s, u"2026-02-29"_s, u"2026-13-01"_s, u"2026-00-10"_s, u"2026-10-32"_s,
          u"2026-10-00"_s,  u"0001-01-01"_s, u"0000-01-01"_s, u"9999-12-31"_s, u"2026-1-14"_s,  u"2026-10-14 "_s,
          u" 2026-10-14"_s, u"2026/10/14"_s, u""_s,           u"20261014"_s,   u"2026-10-1x"_s, u"２０２６-10-14"_s,
          u"-2026-10-14"_s, u"1900-02-29"_s, u"2000-02-29"_s})
        QTest::newRow(qPrintable(text.isEmpty() ? u"(empty)"_s : text)) << text;
}

void TestBridge::datesFromIso()
{
    QFETCH(QString, text);
    const rs::DateResult result = rs::date_from_iso(bridge::Utf8(text).str());
    // Exactly yyyy-MM-dd, ASCII digits: stricter than QDate::fromString(…, Qt::ISODate), which also
    // takes any punctuation for the dashes and text after the date ("2026/10/14", "2026-10-14 ").
    static const QRegularExpression strict(u"^(\\d{4})-(\\d{2})-(\\d{2})$"_s);
    const QRegularExpressionMatch match = strict.match(text);
    const QDate qt = match.hasMatch()
                             ? QDate(match.captured(1).toInt(), match.captured(2).toInt(), match.captured(3).toInt())
                             : QDate();
    QCOMPARE(bridge::ok(result.status), qt.isValid());
    QCOMPARE(bridge::toQDate(result.date), qt);
    if (!qt.isValid()) {
        QCOMPARE(result.status.code, rs::StatusCode::Invalid);
        QVERIFY(!bridge::message(result.status).isEmpty());
    }
}

void TestBridge::statusValues()
{
    const rs::DateResult none = rs::date_add_days(bridge::toRust(QDate()), 1);
    QCOMPARE(none.status.code, rs::StatusCode::Invalid);
    QVERIFY(bridge::message(none.status).contains(u"no date"_s));
    QCOMPARE(bridge::toQDate(none.date), QDate());
    const rs::DateResult far = rs::date_add_days(bridge::toRust(QDate(9999, 12, 31)), 1);
    QCOMPARE(far.status.code, rs::StatusCode::OutOfRange);
    const rs::DateResult huge = rs::date_add_days(bridge::toRust(QDate(2026, 1, 1)), std::int64_t(1) << 40);
    QCOMPARE(huge.status.code, rs::StatusCode::OutOfRange);
    const rs::DateResult fine = rs::date_add_days(bridge::toRust(QDate(2026, 12, 31)), 1);
    QVERIFY(bridge::ok(fine.status));
    QVERIFY(bridge::message(fine.status).isEmpty());
    QCOMPARE(bridge::toQDate(fine.date), QDate(2027, 1, 1));
}

void TestBridge::logRecords()
{
    QLoggingCategory::setFilterRules(u"brulion.*.debug=true\nbrulion.debug=true"_s);
    {
        const QMutexLocker locker(&capturedMutex);
        captured.clear();
    }
    previousHandler = qInstallMessageHandler(capture);
    rs::log::probe_log(1, "brulion_sync::engine", "Błąd: zażółć");
    rs::log::probe_log(2, "brulion_text_offsets", "uwaga");
    rs::log::probe_log(3, "brulion.net", "informacja");
    rs::log::probe_log(4, "sha2::core", "szczegół");
    rs::log::probe_log(5, "brulion_vault", "ślad");
    qInstallMessageHandler(previousHandler);
    const QMutexLocker locker(&capturedMutex);
    QCOMPARE(captured.size(), 5);
    QCOMPARE(captured[0].type, QtCriticalMsg);
    QCOMPARE(captured[0].category, "brulion.sync"_ba);
    QCOMPARE(captured[0].message, u"Błąd: zażółć"_s);
    QCOMPARE(captured[1].type, QtWarningMsg);
    QCOMPARE(captured[1].category, "brulion.text.offsets"_ba);
    QCOMPARE(captured[2].type, QtInfoMsg);
    QCOMPARE(captured[2].category, "brulion.net"_ba);
    QCOMPARE(captured[3].type, QtDebugMsg);
    QCOMPARE(captured[3].category, "brulion.rust"_ba);
    QCOMPARE(captured[4].type, QtDebugMsg);
    QCOMPARE(captured[4].category, "brulion.vault"_ba);
    QLoggingCategory::setFilterRules(QString());
}

void TestBridge::logFilteredByCategory()
{
    QLoggingCategory::setFilterRules(u"brulion.sync.debug=false\nbrulion.sync.info=false"_s);
    {
        const QMutexLocker locker(&capturedMutex);
        captured.clear();
    }
    previousHandler = qInstallMessageHandler(capture);
    rs::log::probe_log(4, "brulion_sync", "nie");
    rs::log::probe_log(3, "brulion_sync::engine", "też nie");
    rs::log::probe_log(2, "brulion_sync", "tak");
    qInstallMessageHandler(previousHandler);
    QLoggingCategory::setFilterRules(QString());
    const QMutexLocker locker(&capturedMutex);
    QCOMPARE(captured.size(), 1);
    QCOMPARE(captured[0].message, u"tak"_s);
}

void TestBridge::translations()
{
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::test", "Sync", "")), u"Sync"_s);
    PolishTranslator polish;
    QCoreApplication::installTranslator(&polish);
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::test", "Sync", "")), u"Synchronizacja"_s);
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::test", "Normal", "text width")), u"Normalna"_s);
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::test", "Normal", "")), u"Zwykły"_s);
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::other", "Sync", "")), u"Sync"_s);
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::test", "Unknown", "")), u"Unknown"_s);
    QCoreApplication::removeTranslator(&polish);
    QCOMPARE(bridge::toQString(rs::tr::translate("brulion::test", "Sync", "")), u"Sync"_s);
}

void TestBridge::clock()
{
    const QDateTime fixed(QDate(2026, 10, 14), QTime(10, 30, 15, 250));
    bridge::setHostClock([fixed] { return fixed; });
    const rs::host::HostClockReading reading = rs::host::probe_clock();
    QCOMPARE(reading.year, 2026);
    QCOMPARE(int(reading.month), 10);
    QCOMPARE(int(reading.day), 14);
    QCOMPARE(int(reading.hour), 10);
    QCOMPARE(int(reading.minute), 30);
    QCOMPARE(int(reading.second), 15);
    QCOMPARE(int(reading.millisecond), 250);
    QCOMPARE(reading.utc_ms, fixed.toMSecsSinceEpoch());
    bridge::setHostClock({});
    const qint64 before = QDateTime::currentMSecsSinceEpoch();
    const rs::host::HostClockReading now = rs::host::probe_clock();
    QVERIFY(now.utc_ms >= before && now.utc_ms - before < test::kRoomyMs);
    QCOMPARE(QDate(now.year, now.month, now.day).isValid(), true);
    const std::uint64_t later = rs::host::probe_clock().monotonic_ms;
    QVERIFY(later >= now.monotonic_ms);
}

void TestBridge::httpResponses()
{
    TinyServer server;
    rs::host::HostHttpRequest put = request(u"PUT"_s, server.url(u"/ok"_s));
    put.body = bridge::toRustVec("treść");
    put.headers.push_back(rs::host::HostHeader{"X-Brulion", "nagłówek"});
    const bridge::HttpProbeResult ok = fetch(std::move(put));
    QCOMPARE(ok.outcome, bridge::HttpProbeResult::Response);
    QCOMPARE(ok.status, 200);
    QCOMPARE(QString::fromUtf8(ok.body), u"Zażółć gęślą jaźń"_s);
    const auto header = [&ok](const QByteArray &name) {
        for (const auto &[n, v] : ok.headers)
            if (n.compare(name, Qt::CaseInsensitive) == 0)
                return v;
        return QByteArray();
    };
    QCOMPARE(header("content-type"), "text/plain; charset=utf-8"_ba);
    QCOMPARE(header("x-method"), "PUT"_ba);
    QCOMPARE(QString::fromUtf8(header("x-body")), u"treść"_s);
    QCOMPARE(QString::fromUtf8(header("x-header")), u"nagłówek"_s);

    // A 404 is a response, not an error.
    const bridge::HttpProbeResult missing = fetch(request(u"GET"_s, server.url(u"/missing"_s)));
    QCOMPARE(missing.outcome, bridge::HttpProbeResult::Response);
    QCOMPARE(missing.status, 404);
    QCOMPARE(missing.body, "Nie ma"_ba);
}

void TestBridge::httpFailures()
{
    TinyServer server;
    // Nobody listens.
    QTcpServer closed;
    closed.listen(QHostAddress::LocalHost);
    const quint16 port = closed.serverPort();
    closed.close();
    const bridge::HttpProbeResult refused = fetch(request(u"GET"_s, u"http://127.0.0.1:%1/"_s.arg(port)));
    QCOMPARE(refused.outcome, bridge::HttpProbeResult::Network);
    QVERIFY(!refused.error.isEmpty());
    // Not a URL.
    const bridge::HttpProbeResult bad = fetch(request(u"GET"_s, u"http://[::1"_s));
    QCOMPARE(bad.outcome, bridge::HttpProbeResult::Network);
    QVERIFY(bad.error.contains(u"URL"_s));
    // No answer within the request's timeout.
    const bridge::HttpProbeResult slow = fetch(request(u"GET"_s, server.url(u"/silent"_s), 300));
    QCOMPARE(slow.outcome, bridge::HttpProbeResult::Timeout);
    // Cancelled while waiting (and at once, before it started).
    const bridge::HttpProbeResult cancelled = fetch(request(u"GET"_s, server.url(u"/silent"_s)), true);
    QCOMPARE(cancelled.outcome, bridge::HttpProbeResult::Cancelled);
}

void TestBridge::httpFromAnotherThread()
{
    TinyServer server;
    Waiter<bridge::HttpProbeResult> waiter;
    const quint64 token = nextToken();
    waiter.setToken(token);
    QObject::connect(&bridge::HostProbe::instance(), &bridge::HostProbe::httpDone, &server,
                     [&waiter](quint64 t, const bridge::HttpProbeResult &result) { waiter.accept(t, result); });
    rs::host::HostHttpRequest r = request(u"GET"_s, server.url(u"/ok"_s));
    QThread *thread = QThread::create([&r, token] { rs::host::probe_http(std::move(r), token); });
    thread->start();
    QVERIFY(thread->wait(test::kRoomyMs));
    delete thread;
    QVERIFY(waiter.wait());
    QVERIFY(waiter.onMainThread);
    QCOMPARE(waiter.result->status, 200);
}

void TestBridge::processes()
{
    rs::host::HostCommand echo = self(ChildEcho);
    echo.input = bridge::toRustVec("wejście ąę");
    echo.env.push_back(rs::host::HostEnv{"BRULION_BRIDGE_TEST", false, "środowisko"});
    echo.env.push_back(rs::host::HostEnv{"BRULION_BRIDGE_GONE", true, ""});
    qputenv("BRULION_BRIDGE_GONE", "1");
    const bridge::ProcessProbeResult out = run(std::move(echo));
    qunsetenv("BRULION_BRIDGE_GONE");
    QCOMPARE(out.exit, bridge::ProcessProbeResult::Code);
    QCOMPARE(out.code, 3);
    QCOMPARE(QString::fromUtf8(out.stdOut), u"Zażółć:wejście ąę:środowisko:unset"_s);
    QCOMPARE(QString::fromUtf8(out.stdErr), u"błąd"_s);

    rs::host::HostCommand missing;
    missing.program = "brulion-no-such-program-ąę";
    const bridge::ProcessProbeResult failed = run(std::move(missing));
    QCOMPARE(failed.exit, bridge::ProcessProbeResult::FailedToStart);
    QVERIFY(!failed.error.isEmpty());

    const bridge::ProcessProbeResult killed = run(self(ChildSleep), true);
    QCOMPARE(killed.exit, bridge::ProcessProbeResult::Crashed);
}

int main(int argc, char **argv)
{
    if (argc > 1 && (qstrcmp(argv[1], ChildEcho) == 0 || qstrcmp(argv[1], ChildSleep) == 0))
        return runChild(argc, argv);
    QCoreApplication app(argc, argv);
    TestBridge test;
    return QTest::qExec(&test, argc, argv);
}

#include "tst_bridge.moc"
