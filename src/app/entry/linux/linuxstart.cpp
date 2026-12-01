#include "linuxstart.h"

#include "text/fonts.h"

#include <QDir>
#include <QLocale>
#include <QStandardPaths>

#include <filesystem>

namespace brulion::app {

using namespace Qt::StringLiterals;

QString fontsFolder(const QString &variable, const QString &programDir, const QString &sourceFonts)
{
    if (!variable.isEmpty())
        return variable;
    const QString installed = QDir(programDir).filePath(u"../share/brulion/fonts"_s);
    return QDir(installed).exists() ? installed : sourceFonts;
}

LinuxStart linuxStart(const QStringList &arguments, const QString &fontsDir)
{
    const qsizetype option = arguments.lastIndexOf(u"--vault"_s); // (the last one; never the program's name)
    const QString vault = option > 0 ? arguments.value(option + 1) : QString();
    if (vault.isEmpty())
        return {{}, u"--vault <notebook folder>"_s};
    LinuxStart out;
    out.start.notebook = vault.toStdString();
    out.start.dataDir = QStandardPaths::writableLocation(QStandardPaths::AppDataLocation).toStdString();
    out.start.configDir = QStandardPaths::writableLocation(QStandardPaths::AppConfigLocation).toStdString();
    out.start.locale = QLocale::system().bcp47Name().toStdString();
    const std::filesystem::path root = fontsDir.toStdString();
    out.start.loadFonts = [root](atrament::FontCollection &fonts) {
        fonts.addFontFilesIn((root / "ui").string());
        fonts.addFontFilesIn(root.string());
    };
    return out;
}

} // namespace brulion::app
