#pragma once
// The application's QGuiApplication, or null when it is not one: the app's entry without Qt Quick
// (docs/ATRAMENT.md "The app's entry") runs the editor's C++ under a QCoreApplication, where qGuiApp
// (a static_cast) is undefined behaviour — UBSan's "downcast … not an object of type
// 'QGuiApplication'". The clipboard and the application's state are QtGui's: none there.
#include <QCoreApplication>
#include <QGuiApplication>

namespace brulion {

inline QGuiApplication *guiApplication()
{
    return qobject_cast<QGuiApplication *>(QCoreApplication::instance());
}

// The system's clipboard, or null without a QGuiApplication.
inline QClipboard *guiClipboard()
{
    return guiApplication() ? QGuiApplication::clipboard() : nullptr;
}

} // namespace brulion
