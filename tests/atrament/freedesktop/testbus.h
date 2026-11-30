#pragma once
// A test's own D-Bus session bus that activates nothing: a session bus's configuration would start
// the desktop's real services (xdg-desktop-portal and its backends) for a name nobody owns — the
// user's settings read instead of none, and a desktop process left behind once the bus is gone.
#include <QDir>
#include <QFile>
#include <QString>
#include <QStringList>

namespace brulion::atrament::test {

// dbus-daemon's arguments for such a bus, its configuration written into `dir` (empty: could not).
inline QStringList privateBusArguments(const QDir &dir)
{
    QFile f(dir.filePath(QStringLiteral("bus.conf")));
    if (!f.open(QIODevice::WriteOnly))
        return {};
    f.write("<busconfig>\n"
            "  <type>session</type>\n"
            "  <listen>unix:tmpdir=/tmp</listen>\n"
            "  <policy context=\"default\">\n"
            "    <allow send_destination=\"*\" eavesdrop=\"true\"/>\n"
            "    <allow eavesdrop=\"true\"/>\n"
            "    <allow own=\"*\"/>\n"
            "  </policy>\n"
            "</busconfig>\n");
    return {QStringLiteral("--config-file=") + f.fileName(), QStringLiteral("--nofork"),
            QStringLiteral("--print-address")};
}

} // namespace brulion::atrament::test
