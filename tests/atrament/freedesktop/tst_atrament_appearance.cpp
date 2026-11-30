// The desktop's appearance on Linux (src/atrament/freedesktop/appearance.h): the settings mapped
// (dark, high contrast, animations off; the defaults when a setting is missing), and read from a
// portal on a private session bus — a fake xdg-desktop-portal answering Settings.ReadOne as GNOME's
// does — and from a bus without a portal. Skipped without dbus-daemon on PATH.
#include "freedesktop/appearance.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusVariant>
#include <QDBusVirtualObject>
#include <QElapsedTimer>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QtTest>

#include "testbus.h"

#include <sys/prctl.h>

#include <atomic>
#include <csignal>
#include <map>
#include <thread>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace Qt::StringLiterals;

namespace {

// org.freedesktop.portal.Settings.ReadOne over a table of values.
class FakePortal : public QDBusVirtualObject {
public:
    std::map<std::pair<QString, QString>, QVariant> values;
    QString introspect(const QString &) const override { return {}; }
    bool handleMessage(const QDBusMessage &m, const QDBusConnection &c) override
    {
        if (m.interface() != u"org.freedesktop.portal.Settings" || m.member() != u"ReadOne")
            return false;
        const auto it = values.find({m.arguments().value(0).toString(), m.arguments().value(1).toString()});
        if (it == values.end())
            c.send(m.createErrorReply(u"org.freedesktop.portal.Error.NotFound"_s, u"no such setting"_s));
        else
            c.send(m.createReply(QVariant::fromValue(QDBusVariant(it->second))));
        return true;
    }
};

// A session bus of its own (gone with the test), with no services to activate (testbus.h).
struct Bus {
    QProcess daemon;
    QString address;
    QTemporaryDir dir;
    bool start()
    {
        const QString exe = QStandardPaths::findExecutable(u"dbus-daemon"_s);
        if (exe.isEmpty() || !dir.isValid())
            return false;
        const QStringList arguments = test::privateBusArguments(QDir(dir.path()));
        if (arguments.isEmpty())
            return false;
        daemon.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGKILL); });
        daemon.start(exe, arguments);
        if (!daemon.waitForStarted() || !daemon.waitForReadyRead(10000))
            return false;
        address = QString::fromUtf8(daemon.readLine()).trimmed();
        return !address.isEmpty();
    }
    ~Bus()
    {
        daemon.terminate();
        daemon.waitForFinished(3000);
    }
};

// Reads the appearance on another thread while this one serves the portal's calls (its event
// loop running).
Appearance readServed(const QString &address)
{
    Appearance a;
    std::atomic<bool> done = false;
    std::thread reader([&] {
        a = readPortalAppearance(address.toStdString());
        done = true;
    });
    QElapsedTimer t;
    t.start();
    while (!done && t.elapsed() < 10000)
        QCoreApplication::processEvents(QEventLoop::AllEvents, 20);
    reader.join();
    return a;
}

} // namespace

class TestAtramentAppearance : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void mapped()
    {
        QCOMPARE(appearanceFrom(std::nullopt, std::nullopt, std::nullopt), Appearance{});
        QCOMPARE(appearanceFrom(1u, 1u, false), (Appearance{true, true, true, 1}));
        QCOMPARE(appearanceFrom(std::nullopt, std::nullopt, std::nullopt, 1.25).textScale, 1.25f);
        QCOMPARE(appearanceFrom(std::nullopt, std::nullopt, std::nullopt, 0.1).textScale, 1.0f); // (nonsense)
        QCOMPARE(appearanceFrom(std::nullopt, std::nullopt, std::nullopt, 9.0).textScale, 1.0f);
        QCOMPARE(appearanceFrom(2u, 0u, true), Appearance{});                   // (2: prefers light)
        QCOMPARE(appearanceFrom(0u, std::nullopt, std::nullopt), Appearance{}); // (0: no preference)
    }

    // GNOME's button layout: before ':' leading, after it trailing, unknown names left out.
    void buttonLayouts()
    {
        using B = TitleButton;
        const auto is = [](const TitleBarButtons &b, std::vector<B> leading, std::vector<B> trailing) {
            return b.leading == leading && b.trailing == trailing;
        };
        QVERIFY(is(titleBarButtonsFrom("appmenu:minimize,maximize,close"), {}, {B::Minimize, B::Maximize, B::Close}));
        QVERIFY(is(titleBarButtonsFrom("close,minimize:appmenu"), {B::Close, B::Minimize}, {}));
        QVERIFY(is(titleBarButtonsFrom(":close"), {}, {B::Close}));
        QVERIFY(is(titleBarButtonsFrom("icon,spacer:maximize,,close"), {}, {B::Maximize, B::Close}));
        // No layout, or no ':': the default (minimize, maximize, close at the right).
        QVERIFY(is(titleBarButtonsFrom(""), {}, {B::Minimize, B::Maximize, B::Close}));
        QVERIFY(is(titleBarButtonsFrom("close"), {}, {B::Minimize, B::Maximize, B::Close}));
    }

    void readFromThePortal()
    {
#if !defined(ATRAMENT_DBUS)
        QSKIP("built without libdbus: the appearance is the defaults (noPortal)");
#endif
        Bus bus;
        if (!bus.start())
            QSKIP("no dbus-daemon on PATH");
        QDBusConnection c = QDBusConnection::connectToBus(bus.address, u"portal"_s);
        QVERIFY(c.isConnected());
        FakePortal portal;
        QVERIFY(c.registerVirtualObject(u"/org/freedesktop/portal/desktop"_s, &portal));
        QVERIFY(c.registerService(u"org.freedesktop.portal.Desktop"_s));
        // GNOME dark, high contrast, animations off.
        portal.values[{u"org.freedesktop.appearance"_s, u"color-scheme"_s}] = QVariant::fromValue(1u);
        portal.values[{u"org.freedesktop.appearance"_s, u"contrast"_s}] = QVariant::fromValue(1u);
        portal.values[{u"org.gnome.desktop.interface"_s, u"enable-animations"_s}] = false;
        portal.values[{u"org.gnome.desktop.interface"_s, u"text-scaling-factor"_s}] = 1.5;
        QCOMPARE(readServed(bus.address), (Appearance{true, true, true, 1.5f}));
        // GNOME's buttons: close alone, at the left.
        portal.values[{u"org.gnome.desktop.wm.preferences"_s, u"button-layout"_s}] = u"close:appmenu"_s;
        std::atomic<bool> read = false;
        TitleBarButtons buttons;
        std::thread reader([&] {
            buttons = readPortalButtonLayout(bus.address.toStdString());
            read = true;
        });
        QTRY_VERIFY_WITH_TIMEOUT(read.load(), 10000);
        reader.join();
        QCOMPARE(buttons.leading, std::vector<TitleButton>{TitleButton::Close});
        QVERIFY(buttons.trailing.empty());
        // A portal without the contrast nor GNOME's key (an older or another desktop's): the rest.
        portal.values.erase({u"org.freedesktop.appearance"_s, u"contrast"_s});
        portal.values.erase({u"org.gnome.desktop.interface"_s, u"enable-animations"_s});
        portal.values.erase({u"org.gnome.desktop.interface"_s, u"text-scaling-factor"_s});
        QCOMPARE(readServed(bus.address), (Appearance{true, false, false}));
        // A value of another type: not taken.
        portal.values[{u"org.freedesktop.appearance"_s, u"color-scheme"_s}] = u"dark"_s;
        QCOMPARE(readServed(bus.address), Appearance{});
        c.unregisterService(u"org.freedesktop.portal.Desktop"_s);
        QDBusConnection::disconnectFromBus(u"portal"_s);
    }

    void noPortal()
    {
        Bus bus;
        if (!bus.start())
            QSKIP("no dbus-daemon on PATH");
        QCOMPARE(readPortalAppearance(bus.address.toStdString()), Appearance{});
        QCOMPARE(readPortalAppearance("unix:path=/nonexistent/bus"), Appearance{});
    }
};

QTEST_GUILESS_MAIN(TestAtramentAppearance)
#include "tst_atrament_appearance.moc"
