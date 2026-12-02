// The Windows entry (src/app/entry/windows/main.cpp, brulion-atrament.exe) as a user starts it: a
// notebook folder with a Polish name and a profile of its own, its window "Brulion" shown by the
// process, the window closed (WM_CLOSE: the close button), the process ends with code 0 — Qt's loop
// ended by the platform's last window. And the Qt libraries it loaded are printed — M4's gate on
// Windows: no Qt Quick or QML ever; QtGui expected until the lead's E5 (ATRAMENT_M4_GATE=enforce
// makes it a failure, as on Linux). Its memory once the window shows is printed too: M5's start-up
// memory on Windows (the gate: < 60 MB).
#include <QDir>
#include <QProcess>
#include <QRegularExpression>
#include <QTemporaryDir>
#include <QTest>

#include <windows.h>

// (After windows.h, which it needs.)
#include <psapi.h>

using namespace Qt::StringLiterals;

namespace {

struct Found {
    DWORD process = 0;
    HWND window = nullptr;
};

BOOL CALLBACK findWindow(HWND hwnd, LPARAM data)
{
    auto *found = reinterpret_cast<Found *>(data);
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    wchar_t title[64] = {};
    GetWindowTextW(hwnd, title, 64);
    if (pid == found->process && IsWindowVisible(hwnd) && QString::fromWCharArray(title) == u"Brulion"_s) {
        found->window = hwnd;
        return FALSE;
    }
    return TRUE;
}

// The process's modules' names, lower case (Qt6Quick.dll …).
QStringList modulesOf(DWORD pid)
{
    QStringList names;
    HANDLE process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid);
    if (!process)
        return names;
    HMODULE modules[1024];
    DWORD needed = 0;
    if (EnumProcessModules(process, modules, sizeof modules, &needed)) {
        for (DWORD i = 0; i < needed / sizeof(HMODULE); ++i) {
            wchar_t name[MAX_PATH] = {};
            if (GetModuleBaseNameW(process, modules[i], name, MAX_PATH))
                names << QString::fromWCharArray(name).toLower();
        }
    }
    CloseHandle(process);
    return names;
}

/// The process's memory once its window shows (M5's start-up memory: < 60 MB): the working set
/// (what Task Manager calls memory), its peak, and the private bytes; MB, -1 when unreadable.
struct Memory {
    double workingSet = -1, peakWorkingSet = -1, privateBytes = -1;
};

Memory memoryOf(DWORD pid)
{
    Memory m;
    HANDLE process = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid);
    if (!process)
        return m;
    PROCESS_MEMORY_COUNTERS_EX counters{};
    counters.cb = sizeof counters;
    if (GetProcessMemoryInfo(process, reinterpret_cast<PROCESS_MEMORY_COUNTERS *>(&counters), sizeof counters)) {
        constexpr double Mb = 1024.0 * 1024.0;
        m = {double(counters.WorkingSetSize) / Mb, double(counters.PeakWorkingSetSize) / Mb,
             double(counters.PrivateUsage) / Mb};
    }
    CloseHandle(process);
    return m;
}

} // namespace

class TestAppEntryWindows : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void startShowCloseEnd()
    {
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString notebook = dir.filePath(u"Zażółć notatki"_s);
        QProcess app;
        app.setProgram(QStringLiteral(BRULION_ATRAMENT_EXE));
        app.setArguments({u"--vault"_s, notebook, u"--profile"_s, u"tst-entry-windows"_s});
        app.setProcessChannelMode(QProcess::ForwardedChannels);
        app.start();
        QVERIFY2(app.waitForStarted(20000), qPrintable(app.errorString()));
        Found found{DWORD(app.processId()), nullptr};
        QTRY_VERIFY_WITH_TIMEOUT((EnumWindows(findWindow, LPARAM(&found)), found.window != nullptr), 60000);
        QVERIFY(QDir(notebook).exists()); // (made when missing)
        const QStringList modules = modulesOf(found.process);
        QVERIFY2(!modules.isEmpty(), "the process's modules could not be read");
        const QStringList qt = modules.filter(QRegularExpression(u"^qt6"_s));
        // (Its first frames drawn and the notebook's index settled: a second, then the measure.)
        QTest::qWait(1000);
        const Memory memory = memoryOf(found.process);
        qInfo("brulion-atrament.exe memory after its first frames: working set %.1f MB (peak %.1f MB), "
              "private %.1f MB",
              memory.workingSet, memory.peakWorkingSet, memory.privateBytes);
        QVERIFY(memory.workingSet > 0);
        qInfo("brulion-atrament.exe loaded: %s", qPrintable(qt.join(u", ")));
        QVERIFY2(!modules.contains(u"qt6quick.dll"_s), qPrintable(modules.join(u' ')));
        QVERIFY2(!modules.contains(u"qt6qml.dll"_s), qPrintable(modules.join(u' ')));
        PostMessageW(found.window, WM_CLOSE, 0, 0);
        QVERIFY2(app.waitForFinished(60000), "the app did not end after its window was closed");
        QCOMPARE(app.exitStatus(), QProcess::NormalExit);
        QCOMPARE(app.exitCode(), 0);
        // QtGui until E5 (QImage, QColor, QTextDocument in the core's paper documents, the picture
        // cache, the looks).
        if (qgetenv("ATRAMENT_M4_GATE") != "enforce")
            QEXPECT_FAIL("", "QtGui stays until M4's edge E5 (QImage, QColor, QTextDocument)", Abort);
        QVERIFY2(!modules.contains(u"qt6gui.dll"_s), qPrintable(qt.join(u", ")));
    }
};

QTEST_GUILESS_MAIN(TestAppEntryWindows)
#include "tst_app_entry_windows.moc"
