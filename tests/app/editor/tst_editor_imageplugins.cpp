// Which image plugins a picture's checks load (docs/PERFORMANCE.md "Memory: only what is in use"):
// asking whether this device decodes a format, and the size of a picture read from memory, load
// only the plugin of that format — none for a PNG (QtGui decodes it) — not every plugin Qt has
// (QImageReader::supportedImageFormats() loads them all: 53 libraries with KDE's formats).
// A process of its own: once loaded, a plugin stays.
#include "picturesize.h"
#include "qtpicturecodec.h"

#include <QBuffer>
#include <QFile>
#include <QImage>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

/// The image plugins mapped into this process (Linux: /proc/self/maps; elsewhere nothing to tell).
QStringList loadedImagePlugins()
{
    QStringList out;
    QFile maps(u"/proc/self/maps"_s);
    if (!maps.open(QIODevice::ReadOnly))
        return out;
    for (const QByteArray &line : maps.readAll().split('\n')) {
        const qsizetype at = line.indexOf("/imageformats/");
        if (at < 0)
            continue;
        const QString name = QString::fromUtf8(line.mid(at + 14));
        if (!out.contains(name))
            out.append(name);
    }
    return out;
}

} // namespace

class TestImagePlugins : public QObject {
    Q_OBJECT

private Q_SLOTS:
    // (The Qt app's codec asks the plugins: platform/picturecodec.h.)
    void initTestCase() { brulion::platform::installQtPictureCodec(); }

    void onlyThePluginOfTheFormat()
    {
#ifndef Q_OS_LINUX
        QSKIP("the mapped libraries are read from /proc/self/maps");
#endif
        QCOMPARE(loadedImagePlugins(), QStringList());
        // A PNG: QtGui's own decoder, no plugin.
        QVERIFY(brulion::editor::canDecodePictureFormat(u"assets/żółw.png"_s));
        QImage image(7, 5, QImage::Format_RGB32);
        image.fill(Qt::red);
        QByteArray png;
        QBuffer out(&png);
        QVERIFY(out.open(QIODevice::WriteOnly) && image.save(&out, "PNG"));
        QBuffer in(&png);
        QVERIFY(in.open(QIODevice::ReadOnly));
        QCOMPARE(brulion::editor::pictureSize(&in, u"assets/żółw.png"_s), QSize(7, 5));
        QCOMPARE(loadedImagePlugins(), QStringList());
        // A format only a plugin decodes: that plugin alone.
        const bool jpeg = brulion::editor::canDecodePictureFormat(u"zdjęcia/łąka.jpg"_s);
        QVERIFY2(loadedImagePlugins().size() <= 1, qPrintable(loadedImagePlugins().join(u", "_s)));
        QCOMPARE(jpeg, !loadedImagePlugins().isEmpty());
        // A format nobody decodes: still no other plugin.
        QVERIFY(!brulion::editor::canDecodePictureFormat(u"plik.zzz"_s));
        QVERIFY2(loadedImagePlugins().size() <= 1, qPrintable(loadedImagePlugins().join(u", "_s)));
    }
};

QTEST_GUILESS_MAIN(TestImagePlugins)
#include "tst_editor_imageplugins.moc"
