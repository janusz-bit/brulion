// Atrament's accessibility tree over AT-SPI (src/atrament/freedesktop/atspi.h): the pure parts —
// roles, states, object paths, interfaces — and, with dbus-daemon, at-spi2-core's bus launcher and a
// Python with pyatspi (BRULION_PYATSPI_PYTHON, the dev shell's), a window of the test platform on a
// private accessibility bus read by pyatspi as Orca reads it: the application, its frame, a button,
// a checkbox, a heading and a text field with their roles, names and states; a click from pyatspi
// reaching the button's listener and a focus the field.
#include "freedesktop/atspi.h"
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/controls.h"
#include "ui/testplatform.h"

#include <QDir>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QProcess>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QtTest>

#include "testbus.h"

#include <poll.h>
#include <sys/prctl.h>

#include <csignal>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace Qt::StringLiterals;

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

struct Form {
    Entity<TextInput> note;
    int saved = 0;
    bool sync = false;
    float volume = 40;
    explicit Form(Context<Form> &cx)
        : note(cx.newEntity<TextInput>(TextInputOptions{u"", false, InputHandler::Purpose::Text, {}, u"Notatka"}))
    { }
    AnyElement render(Window &, Context<Form> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(10)
                .gap(8)
                .textSize(16)
                .child(div().role(Role::Heading).ariaLevel(1).child(u"Ustawienia"))
                .child(div().id(u"save")
                               .h(30)
                               .onClick(cx.listener([](Form &f, const ClickEvent &, Window &, Context<Form> &c) {
                                   ++f.saved;
                                   c.notify();
                               }))
                               .child(u"Zapisz"))
                .child(div().id(u"sync")
                               .h(30)
                               .checked(sync)
                               .onClick(cx.listener([](Form &f, const ClickEvent &, Window &, Context<Form> &c) {
                                   f.sync = !f.sync;
                                   c.notify();
                               }))
                               .child(u"Synchronizacja"))
                .child(div().h(30).child(note))
                .child(slider(u"volume", volume, 0, 100, 5, u"Głośność",
                              [this](float v, Window &, App &) { volume = v; }));
    }
};

AccessibilityNode nodeOf(Role role, AccessibilityStates states = {})
{
    AccessibilityNode n;
    n.role = role;
    n.states = states;
    return n;
}

bool hasState(const std::array<std::uint32_t, 2> &w, std::uint32_t bit)
{
    return w[bit / 32] & (1u << (bit % 32));
}

// A private session bus with at-spi2-core's accessibility bus on it (gone with the test).
struct A11yBus {
    QProcess session;
    QProcess launcher;
    QProcess registry;
    QString address;
    // The launcher's own runtime directory: it puts the accessibility bus's socket at
    // $XDG_RUNTIME_DIR/at-spi/bus_<display> — in the user's, that replaced the desktop's own bus
    // (and tests running at once shared one bus).
    QTemporaryDir runtime{u"/tmp/a11y-XXXXXX"_s}; // (short: a socket's path has 108 bytes)

    // The environment of the bus's processes and the test's AT-SPI clients: the private session
    // bus and runtime directory only — no display (the launcher would publish its bus on the
    // display's root window, where libatspi looks before the session bus) and no accessibility bus
    // of the user's.
    QProcessEnvironment environment() const
    {
        QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
        for (const QString &name : {u"DISPLAY"_s, u"WAYLAND_DISPLAY"_s, u"AT_SPI_BUS_ADDRESS"_s})
            env.remove(name);
        env.insert(u"DBUS_SESSION_BUS_ADDRESS"_s, address);
        env.insert(u"XDG_RUNTIME_DIR"_s, runtime.path());
        return env;
    }
    bool start()
    {
        const QString daemon = QStandardPaths::findExecutable(u"dbus-daemon"_s);
        const QString bus = launcherPath();
        if (daemon.isEmpty() || bus.isEmpty() || !runtime.isValid())
            return false;
        session.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGKILL); });
        session.start(daemon, test::privateBusArguments(QDir(runtime.path()))); // (activates nothing)
        if (!session.waitForStarted() || !session.waitForReadyRead(10000))
            return false;
        address = QString::fromUtf8(session.readLine()).trimmed();
        const QProcessEnvironment env = environment();
        launcher.setProcessEnvironment(env);
        launcher.setProcessChannelMode(QProcess::MergedChannels);
        launcher.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGKILL); });
        launcher.start(bus, {u"--launch-immediately"_s});
        if (!launcher.waitForStarted())
            return false;
        // The registry itself (its bus would ask systemd for it: no such unit here).
        registry.setProcessEnvironment(env);
        registry.setProcessChannelMode(QProcess::MergedChannels);
        registry.setChildProcessModifier([] { prctl(PR_SET_PDEATHSIG, SIGKILL); });
        QTest::qWait(300); // (the accessibility bus up first)
        registry.start(QFileInfo(bus).dir().filePath(u"at-spi2-registryd"_s), QStringList{});
        return registry.waitForStarted();
    }
    // at-spi-bus-launcher: on PATH, or in the libexec of BRULION_ATSPI_CORE (the dev shell's).
    static QString launcherPath()
    {
        const QString onPath = QStandardPaths::findExecutable(u"at-spi-bus-launcher"_s);
        const QString core = qEnvironmentVariable("BRULION_ATSPI_CORE");
        return !onPath.isEmpty() ? onPath : core.isEmpty() ? QString() : core + u"/libexec/at-spi-bus-launcher"_s;
    }
    ~A11yBus()
    {
        registry.terminate();
        registry.waitForFinished(3000);
        launcher.terminate();
        launcher.waitForFinished(3000);
        session.terminate();
        session.waitForFinished(3000);
    }
};

} // namespace

class TestAtramentAtspi : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void roles();
    void states();
    void paths();
    void interfaces();
    void signals();
    void readByPyatspi();
};

void TestAtramentAtspi::roles()
{
    QCOMPARE(atspiRole(Role::Button, {}), 43u); // push button
    QCOMPARE(atspiRole(Role::CheckBox, {}), 7u);
    QCOMPARE(atspiRole(Role::Switch, {}), 62u); // toggle button
    QCOMPARE(atspiRole(Role::Window, {}), 23u); // frame
    QCOMPARE(atspiRole(Role::Heading, {}), 83u);
    QCOMPARE(atspiRole(Role::TextInput, {}), 79u); // entry
    AccessibilityStates password;
    password.password = true;
    QCOMPARE(atspiRole(Role::TextInput, password), 40u);
    QCOMPARE(atspiRole(Role::ColumnHeader, {}), 10u);
    QCOMPARE(atspiRoleName(Role::Button), std::string_view("push button"));
    for (std::uint8_t r = 0; r <= std::uint8_t(Role::ColumnHeader); ++r)
        QVERIFY(atspiRole(Role(r), {}) > 0 && !atspiRoleName(Role(r)).empty());
}

void TestAtramentAtspi::states()
{
    // Enabled, sensitive, visible and showing unless disabled or scrolled away.
    const auto plain = atspiStates(nodeOf(Role::Button), false);
    for (std::uint32_t s : {8u, 24u, 30u, 25u})
        QVERIFY(hasState(plain, s));
    QVERIFY(!hasState(plain, 12u));
    AccessibilityStates st;
    st.disabled = true;
    st.offscreen = true;
    const auto off = atspiStates(nodeOf(Role::Button, st), false);
    for (std::uint32_t s : {8u, 24u, 30u, 25u})
        QVERIFY(!hasState(off, s));
    // A focused, checked, mixed checkbox; an expandable collapsed node.
    AccessibilityStates box;
    box.focusable = box.focused = box.checkable = box.checked = box.mixed = true;
    const auto checked = atspiStates(nodeOf(Role::CheckBox, box), false);
    for (std::uint32_t s : {11u, 12u, 41u, 4u, 32u})
        QVERIFY(hasState(checked, s));
    AccessibilityStates folded;
    folded.expandable = true;
    const auto collapsed = atspiStates(nodeOf(Role::ListItem, folded), false);
    QVERIFY(hasState(collapsed, 9u) && hasState(collapsed, 5u) && !hasState(collapsed, 10u));
    // A field: editable or read-only, one line or many.
    AccessibilityStates field;
    field.editable = true;
    field.multiline = true;
    const auto editable = atspiStates(nodeOf(Role::TextInput, field), false);
    QVERIFY(hasState(editable, 7u) && hasState(editable, 17u) && !hasState(editable, 43u) && !hasState(editable, 26u));
    const auto readOnly = atspiStates(nodeOf(Role::TextInput), false);
    QVERIFY(hasState(readOnly, 43u) && hasState(readOnly, 26u) && !hasState(readOnly, 7u));
    // The window: active with the keyboard.
    QVERIFY(hasState(atspiStates(nodeOf(Role::Window), true), 1u));
    QVERIFY(!hasState(atspiStates(nodeOf(Role::Window), false), 1u));
    QVERIFY(!hasState(atspiStates(nodeOf(Role::Button), true), 1u));
}

void TestAtramentAtspi::paths()
{
    QCOMPARE(atspiPath(0, 42), std::string("/org/a11y/atspi/accessible/0_42"));
    QCOMPARE(atspiObjectOf("/org/a11y/atspi/accessible/3_18446744073709551615"),
             (std::optional<AtspiObject>{AtspiObject{3, 18446744073709551615ull}}));
    QCOMPARE(atspiObjectOf(atspiPath(1, 7)), (std::optional<AtspiObject>{AtspiObject{1, 7}}));
    for (const char *bad : {"/org/a11y/atspi/accessible/root", "/org/a11y/atspi/accessible/1",
                            "/org/a11y/atspi/accessible/_5", "/org/a11y/atspi/accessible/1_",
                            "/org/a11y/atspi/accessible/1_2x", "/elsewhere/1_2", "/org/a11y/atspi/accessible/-1_2", ""})
        QVERIFY2(!atspiObjectOf(bad), bad);
}

void TestAtramentAtspi::interfaces()
{
    const auto names = [](const AccessibilityNode &n) {
        QStringList out;
        for (std::string_view i : atspiInterfaces(n))
            out << QString::fromLatin1(i.data(), qsizetype(i.size())).section(u'.', -1);
        return out;
    };
    AccessibilityNode button = nodeOf(Role::Button);
    button.actions = actionBit(AccessibilityAction::Click);
    QCOMPARE(names(button), (QStringList{u"Accessible"_s, u"Component"_s, u"Action"_s}));
    QCOMPARE(names(nodeOf(Role::TextInput)), (QStringList{u"Accessible"_s, u"Component"_s, u"Text"_s}));
    AccessibilityNode slider = nodeOf(Role::Slider);
    slider.hasRange = true;
    QCOMPARE(names(slider), (QStringList{u"Accessible"_s, u"Component"_s, u"Value"_s}));
    QCOMPARE(names(nodeOf(Role::Group)), (QStringList{u"Accessible"_s, u"Component"_s}));
}

// A frame's changes as AT-SPI signals: the focus (StateChanged "focused" and Focus), a checkbox's
// "checked" (1 checked, 0 not), the name and the value changed, children added or removed (from the
// parent); nothing for others (a bounds change) nor for the focus gone from the window.
void TestAtramentAtspi::signals()
{
    using T = AccessibilityEvent::Type;
    const AccessibilityTree empty;
    const auto one = [&](AccessibilityEvent e) { return atspiSignals(e, empty); };
    const char *object = "org.a11y.atspi.Event.Object";
    QCOMPARE(one({T::Focus, 7, 0, {}, {}}),
             (std::vector<AtspiSignal>{{object, "StateChanged", "focused", 1, 7},
                                       {"org.a11y.atspi.Event.Focus", "Focus", "", 0, 7}}));
    QVERIFY(one({T::Focus, 0, 0, {}, {}}).empty());
    QCOMPARE(one({T::NameChanged, 3, 0, {}, {}}),
             (std::vector<AtspiSignal>{{object, "PropertyChange", "accessible-name", 0, 3}}));
    QCOMPARE(one({T::ValueChanged, 3, 0, {}, u"stare"}),
             (std::vector<AtspiSignal>{{object, "PropertyChange", "accessible-value", 0, 3}}));
    QCOMPARE(one({T::Added, 9, 2, {}, {}}), (std::vector<AtspiSignal>{{object, "ChildrenChanged", "add", 0, 2}}));
    QCOMPARE(one({T::Removed, 9, 2, {}, {}}), (std::vector<AtspiSignal>{{object, "ChildrenChanged", "remove", 0, 2}}));
    QCOMPARE(one({T::TreeReset, 1, 0, {}, {}}), (std::vector<AtspiSignal>{{object, "ChildrenChanged", "add", 0, 1}}));
    QVERIFY(one({T::BoundsChanged, 3, 0, {}, {}}).empty());
    // "checked": the node's state now (not in the tree: nothing).
    AccessibilityStates checkedChanged;
    checkedChanged.checked = true;
    QVERIFY(one({T::StateChanged, 3, 0, checkedChanged, {}}).empty());
    QVERIFY(one({T::StateChanged, 3, 0, {}, {}}).empty());
}

// pyatspi on a private accessibility bus reads the window as Orca would, clicks the button and
// focuses the field.
void TestAtramentAtspi::readByPyatspi()
{
    const QString python = qEnvironmentVariable("BRULION_PYATSPI_PYTHON");
    if (python.isEmpty())
        QSKIP("no Python with pyatspi (BRULION_PYATSPI_PYTHON: the dev shell's)");
    A11yBus bus;
    if (!bus.start())
        QSKIP("no dbus-daemon or at-spi-bus-launcher");
    auto platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({400, 300});
    Entity<Form> form = app.newEntity<Form>();
    Window &window = app.openWindow(tw, form);
    tw.settle();
    std::unique_ptr<AtspiBridge> bridge;
    QElapsedTimer t;
    t.start();
    while (!bridge && t.elapsed() < 10000) { // (the launcher starts the bus and the registry)
        bridge = AtspiBridge::connect("tst-atrament-atspi", bus.address.toStdString());
        if (!bridge)
            QTest::qWait(100);
    }
    QVERIFY2(bridge, bus.launcher.readAll().constData());
    bridge->expose(tw, window);
    tw.settle();
    // The frames' changes to the bridge, as a platform window's accessibilityChanged gives them.
    const auto settle = [&] {
        tw.settle();
        std::vector<AccessibilityEvent> events;
        for (const auto &r : tw.takeAccessibilityEvents())
            events.push_back({r.type, r.node, r.parent, r.changed, r.oldText});
        bridge->changed(tw, events);
    };
    // pyatspi runs while this thread answers its calls (the bridge's fd polled, frames settled).
    const auto run = [&](const QStringList &arguments) {
        QProcess p;
        const QProcessEnvironment env = bus.environment();
        p.setProcessEnvironment(env);
        p.setProcessChannelMode(QProcess::MergedChannels);
        p.start(python,
                QStringList{QStringLiteral(BRULION_SOURCE_DIR "/tests/atrament/freedesktop/atspi_tree.py")} + arguments);
        QElapsedTimer timer;
        timer.start();
        while (!p.waitForFinished(5) && timer.elapsed() < 30000) {
            pollfd pfd{bridge->fd(), POLLIN, 0};
            poll(&pfd, 1, 5);
            bridge->dispatch();
            settle();
        }
        return QString::fromUtf8(p.readAll());
    };
    const QString tree = run({u"tree"_s, u"tst-atrament-atspi"_s, u"Zapisz"_s, u"Notatka"_s});
    QVERIFY2(tree.contains(u"application|tst-atrament-atspi|"_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"\n  frame|"_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"heading|Ustawienia|"_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"button|Zapisz|"_s), qPrintable(tree));
    // (Its states, both of AT-SPI's words: enabled 8 … checkable 41.)
    QVERIFY2(tree.contains(u"check box|Synchronizacja|24,25,30,41,8\n"_s), qPrintable(tree));
    // The registry embedded the application under the desktop.
    QVERIFY2(tree.contains(u"app-parent=desktop frame"_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"entry|Notatka|"_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"clicked"_s), qPrintable(tree));
    QCOMPARE(form.read(app).saved, 1);
    QVERIFY2(tree.contains(u"focus True"_s), qPrintable(tree));
    QVERIFY(form.read(app).note.read(app).focusHandle().isFocused(window));
    QVERIFY2(tree.contains(u"slider|Głośność|"_s), qPrintable(tree));
    // A heading's level, a button's place; a field's text and caret; a slider's value, set.
    const QString heading = run({u"details"_s, u"tst-atrament-atspi"_s, u"Ustawienia"_s});
    QVERIFY2(heading.contains(u"attributes=level:1"_s), qPrintable(heading));
    QVERIFY2(heading.contains(u"index=0"_s) && heading.contains(u"parent=frame"_s), qPrintable(heading));
    QVERIFY2(heading.contains(u"text=10|Ustawienia|"_s), qPrintable(heading));
    const QString button = run({u"details"_s, u"tst-atrament-atspi"_s, u"Zapisz"_s});
    QVERIFY2(button.contains(u"interfaces=Accessible,Action,Component"_s), qPrintable(button));
    QVERIFY2(button.contains(u"at-point=Zapisz"_s), qPrintable(button));
    QVERIFY2(button.contains(u"getall=AccessibleId,ChildCount,Description,Locale,Name,Parent"_s), qPrintable(button));
    QVERIFY2(button.contains(u"extents=10,"_s), qPrintable(button));
    Entity<TextInput> note = form.read(app).note;
    note.update(app, [](TextInput &t, Context<TextInput> &c) { t.setText(u"zażółć", c); });
    tw.settle();
    const QString field = run({u"details"_s, u"tst-atrament-atspi"_s, u"Notatka"_s});
    QVERIFY2(field.contains(u"text=6|zażółć|"_s), qPrintable(field));
    QVERIFY2(field.contains(u"caret-set=True"_s), qPrintable(field));
    QCOMPARE(note.read(app).selection(), (InputHandler::Selection{1, 1}));
    const QString volume = run({u"details"_s, u"tst-atrament-atspi"_s, u"Głośność"_s});
    QVERIFY2(volume.contains(u"value=40|0|100|5"_s), qPrintable(volume));
    QVERIFY2(volume.contains(u"value-set"_s), qPrintable(volume));
    QCOMPARE(form.read(app).volume, 75.0f);
    // The focus moving (to the field): an event a screen reader hears.
    // (The field loses the focus first, then gets it back from its node's Focus action.)
    window.blur();
    settle();
    AccessNodeId fieldNode = 0;
    for (const AccessibilityNode *n : window.accessibilityTree().nodes())
        if (n->role == Role::TextInput)
            fieldNode = n->id;
    QProcess listener;
    const QProcessEnvironment env = bus.environment();
    listener.setProcessEnvironment(env);
    listener.setProcessChannelMode(QProcess::MergedChannels);
    listener.start(python, {QStringLiteral(BRULION_SOURCE_DIR "/tests/atrament/freedesktop/atspi_tree.py"), u"events"_s,
                                           u"tst-atrament-atspi"_s});
    QString heard;
    QElapsedTimer waited;
    waited.start();
    bool clicked = false;
    while (!listener.waitForFinished(5) && waited.elapsed() < 15000) {
        pollfd pfd{bridge->fd(), POLLIN, 0};
        poll(&pfd, 1, 5);
        bridge->dispatch();
        heard += QString::fromUtf8(listener.readAll());
        if (!clicked && heard.contains(u"listening"_s)) {
            clicked = true;
            window.performAccessibilityAction(fieldNode, AccessibilityAction::Focus);
        }
        settle();
    }
    heard += QString::fromUtf8(listener.readAll());
    QVERIFY2(heard.contains(u"focus Notatka"_s), qPrintable(heard));
    bridge->unexpose(window);
}

QTEST_GUILESS_MAIN(TestAtramentAtspi)
#include "tst_atrament_atspi.moc"
