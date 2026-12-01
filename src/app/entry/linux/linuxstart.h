#pragma once
// The Linux entry's start (main.cpp, brulion-atrament): the AppStart of a run from its command line
// and the profile's XDG folders, the fonts from a folder.
#include "appentry.h"

#include <QString>
#include <QStringList>

namespace brulion::app {

struct LinuxStart {
    AppStart start;
    QString error; // the command line cannot start the app (then `start` is not filled)
};
// `arguments`: the program's (--vault <folder> names the notebook); `fontsDir`: the app's fonts
// (their `ui` folder first). Data and settings: the application's standard locations (the profile's,
// as QCoreApplication's names are set); the locale: the system's.
LinuxStart linuxStart(const QStringList &arguments, const QString &fontsDir);

// The app's fonts' folder: `variable` (BRULION_ATRAMENT_FONTS) when set; else the one installed
// beside the program (`programDir`/../share/brulion/fonts) when it exists; else `sourceFonts` (the
// source tree's, for a build run where it was built).
QString fontsFolder(const QString &variable, const QString &programDir, const QString &sourceFonts);

} // namespace brulion::app
