#include "galleryfonts.h"

#include "qthost.h"

#include <QDir>

namespace brulion::atrament::gallery {

namespace {

// The font files of a folder.
QStringList fontsIn(const QString &dir)
{
    const QDir d(dir);
    QStringList files;
    for (const QString &f : d.entryList({QStringLiteral("*.ttf"), QStringLiteral("*.otf")}, QDir::Files))
        files << d.filePath(f);
    return files;
}

} // namespace

std::shared_ptr<FontCollection> loadFonts(const QStringList &folders)
{
    auto fonts = std::make_shared<FontCollection>();
    QStringList files;
    for (const QString &dir : folders)
        files << fontsIn(dir);
    addQtFonts(*fonts, files);
    fonts->setFallbackFamilies({u"Brulion Emoji", u"Brulion Math", u"Brulion Inter"});
    return fonts;
}

} // namespace brulion::atrament::gallery
