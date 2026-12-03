// displayRatio (src/platform/displayratio.h): 1 without a source, the source's ratio read when asked
// (a screen's scale may change), nonsense from a source read as 1, an empty source back to 1.
#include "displayratio.h"

#include <QTest>

using namespace brulion::platform;

class TestDisplayRatio : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void oneWithoutASource();
    void readWhenAsked();
    void nonsenseReadAsOne();
    void emptySourceBackToOne();
};

void TestDisplayRatio::oneWithoutASource()
{
    QCOMPARE(displayRatio(), 1.0);
}

void TestDisplayRatio::readWhenAsked()
{
    qreal screen = 2.0;
    setDisplayRatioSource([&screen] { return screen; });
    QCOMPARE(displayRatio(), 2.0);
    screen = 1.5; // (the window moved to another screen, or the interface scale changed)
    QCOMPARE(displayRatio(), 1.5);
    setDisplayRatioSource({});
}

void TestDisplayRatio::nonsenseReadAsOne()
{
    for (const qreal bad : {0.0, -1.0, qQNaN()}) {
        setDisplayRatioSource([bad] { return bad; });
        QCOMPARE(displayRatio(), 1.0);
    }
    setDisplayRatioSource({});
}

void TestDisplayRatio::emptySourceBackToOne()
{
    setDisplayRatioSource([] { return 3.0; });
    QCOMPARE(displayRatio(), 3.0);
    setDisplayRatioSource({});
    QCOMPARE(displayRatio(), 1.0);
}

QTEST_GUILESS_MAIN(TestDisplayRatio)
#include "tst_displayratio.moc"
