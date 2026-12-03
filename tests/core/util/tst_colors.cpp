// parseColor / colorHex (src/core/util/colors.h) against QColor itself (this test alone links QtGui):
// every name QColor knows, the hex forms, case and spaces, what QColor refuses, and the text Qt's
// QVariant gives a colour (what the views read from QML's maps).
#include "util/colors.h"

#include <QColor>
#include <QTest>
#include <QVariant>

using namespace brulion::util;
using namespace Qt::StringLiterals;

namespace {

// The colour's 8-bit channels as QColor gives them.
QString channels(const Rgba &c)
{
    const auto to8 = [](double v) { return int(std::lround(v * 255)); };
    return u"%1,%2,%3,%4"_s.arg(to8(c.r)).arg(to8(c.g)).arg(to8(c.b)).arg(to8(c.a));
}

QString channels(const QColor &c)
{
    return u"%1,%2,%3,%4"_s.arg(c.red()).arg(c.green()).arg(c.blue()).arg(c.alpha());
}

} // namespace

class TestColors : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void everyNameQColorKnows()
    {
        const QStringList names = QColor::colorNames();
        QVERIFY(names.size() >= 148);
        for (const QString &name : names) {
            const std::optional<Rgba> mine = parseColor(name);
            QVERIFY2(mine, qPrintable(name));
            const QColor qt = QColor::fromString(name);
            QCOMPARE(channels(*mine), channels(qt));
            QCOMPARE(colorHex(*mine), QVariant(qt).toString());
        }
    }

    void asQColorReadsIt_data()
    {
        QTest::addColumn<QString>("text");
        for (const QString &t : {u"#fff"_s, u"#A1b"_s, u"#3b82f6"_s, u"#3B82F6"_s, u"#803b82f6"_s, u"#00ff0000"_s,
                                 u"#123456789"_s, u"#fffeeedddccc"_s, u"#0000ffff0000"_s, u"Light Blue"_s,
                                 u"DARKSLATEGRAY"_s, u"dark\tred"_s, u"Transparent"_s, u"white"_s})
            QTest::newRow(qPrintable(t)) << t;
    }
    void asQColorReadsIt()
    {
        QFETCH(QString, text);
        const std::optional<Rgba> mine = parseColor(text);
        const QColor qt = QColor::fromString(text);
        QVERIFY(qt.isValid());
        QVERIFY(mine);
        QCOMPARE(channels(*mine), channels(qt));
        QCOMPARE(colorHex(*mine), QVariant(qt).toString());
    }

    void refusedAsQColorRefusesIt_data()
    {
        QTest::addColumn<QString>("text");
        for (const QString &t : {QString(), u"#"_s, u"#12"_s, u"#1234"_s, u"#12345"_s, u"#1234567"_s, u"#ggg"_s,
                                 u"#12345g"_s, u"nie kolor"_s, u"żółty"_s, u" #fff"_s, u"rgb(1, 2, 3)"_s, u"blue!"_s})
            QTest::newRow(qPrintable(t.isEmpty() ? u"(empty)"_s : t)) << t;
    }
    void refusedAsQColorRefusesIt()
    {
        QFETCH(QString, text);
        QVERIFY(!QColor::fromString(text).isValid());
        QVERIFY(!parseColor(text));
    }

    // "#rrggbb" when opaque, "#aarrggbb" otherwise, lowercase — QVariant's text of a QColor.
    void hexAsQVariantGivesIt()
    {
        QCOMPARE(colorHex(Rgba{1, 0, 0, 1}), u"#ff0000"_s);
        QCOMPARE(colorHex(Rgba{0.2, 0.4, 0.6, 0.5}), QVariant(QColor::fromRgbF(0.2f, 0.4f, 0.6f, 0.5f)).toString());
        QCOMPARE(colorHex(Rgba{-1, 2, 0.5, 1}), u"#00ff80"_s); // (out of range: clamped)
    }
};

QTEST_GUILESS_MAIN(TestColors)
#include "tst_colors.moc"
