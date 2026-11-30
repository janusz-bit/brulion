// The theme's tokens as the views drawn by Atrament read them (src/app/views/atrament/lookmap.h;
// docs/ATRAMENT.md "Looks from the theme's tokens"): Theme.qml's `atramentTokens` map parsed once —
// the spacing scale, the radii, the text sizes and line heights, the control's and the touch
// target's heights, the icon sizes, the families, touch and narrow —, today's desktop values
// ("Nocny") for what a map lacks or gives as no number.
#include "lookmap.h"

#include <QTest>

using namespace brulion::views::atr;
using namespace Qt::StringLiterals;

class TestAtramentLookMap : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void defaultsAreTodaysDesktop();
    void tokensFromTheMap();
    void malformedValuesKeepTheDefaults();
    void fieldsOfATableFromTheMap();
};

void TestAtramentLookMap::defaultsAreTodaysDesktop()
{
    const ThemeTokens t = ThemeTokens::fromMap({});
    QCOMPARE(t.space1, 4.0f);
    QCOMPARE(t.space3, 12.0f);
    QCOMPARE(t.space8, 32.0f);
    QCOMPARE(t.radiusXl, 22.0f);
    QCOMPARE(t.textBase, 14.0f);
    QCOMPARE(t.textXs, 11.0f);
    QCOMPARE(t.controlHeight, 34.0f);
    QCOMPARE(t.touchTarget, 28.0f);
    QCOMPARE(t.iconSizeSm, 14.0f);
    QCOMPARE(t.lineHeight, 1.5f);
    QVERIFY(!t.touch && !t.narrow);
    QVERIFY(t.fontUi.empty());
}

void TestAtramentLookMap::tokensFromTheMap()
{
    const ThemeTokens t = ThemeTokens::fromMap({{u"space1"_s, 5},
                                                {u"space3"_s, 15},
                                                {u"radiusXl"_s, 18},
                                                {u"textBase"_s, 15},
                                                {u"textEditor"_s, 17},
                                                {u"controlHeight"_s, 44},
                                                {u"touchTarget"_s, 44},
                                                {u"iconSizeSm"_s, 16},
                                                {u"lineHeightLoose"_s, 1.9},
                                                {u"fontUi"_s, u"Brulion Inter"_s},
                                                {u"fontEditor"_s, u"Brulion Literata"_s},
                                                {u"fontMono"_s, u"Brulion JetBrains Mono"_s},
                                                {u"touch"_s, true},
                                                {u"narrow"_s, true}});
    QCOMPARE(t.space1, 5.0f);
    QCOMPARE(t.space3, 15.0f);
    QCOMPARE(t.space2, 8.0f); // (not given: its default)
    QCOMPARE(t.radiusXl, 18.0f);
    QCOMPARE(t.textBase, 15.0f);
    QCOMPARE(t.textEditor, 17.0f);
    QCOMPARE(t.controlHeight, 44.0f);
    QCOMPARE(t.touchTarget, 44.0f);
    QCOMPARE(t.iconSizeSm, 16.0f);
    QCOMPARE(t.lineHeightLoose, 1.9f);
    QVERIFY(t.fontUi == u"Brulion Inter");
    QVERIFY(t.fontEditor == u"Brulion Literata");
    QVERIFY(t.fontMono == u"Brulion JetBrains Mono");
    QVERIFY(t.touch && t.narrow);
    // A line height in px from a size and a factor (Theme.lineHeightPx: rounded).
    QCOMPARE(t.lineHeightPx(15, 1.45f), 22.0f);
}

void TestAtramentLookMap::malformedValuesKeepTheDefaults()
{
    const ThemeTokens t =
            ThemeTokens::fromMap({{u"space1"_s, u"duży"_s}, {u"textBase"_s, QVariant()}, {u"radiusMd"_s, -3}});
    QCOMPARE(t.space1, 4.0f);
    QCOMPARE(t.textBase, 14.0f);
    QCOMPARE(t.radiusMd, 10.0f); // (a negative size is none)
}

// withFieldsFrom: a look's switches and texts (FlagField, TextField) by their tables' keys, each value
// read by the reader given; what the map lacks keeps its value.
void TestAtramentLookMap::fieldsOfATableFromTheMap()
{
    struct Look {
        bool shown = false;
        bool labels = true;
        std::u16string family = u"Brulion Inter";
        std::u16string other = u"bez zmian";
    };
    static constexpr FlagField<Look> kFlags[] = {{"shown", &Look::shown}, {"labels", &Look::labels}};
    static constexpr TextField<Look> kTexts[] = {{"family", &Look::family}, {"other", &Look::other}};
    const auto flag = [](const QVariant &v) { return v.toBool(); };
    const auto text = [](const QVariant &v) { return v.toString().toStdU16String(); };
    const QVariantMap map{{u"shown"_s, true}, {u"family"_s, u"Brulion JetBrains Mono — żółw"_s}};
    const Look look = withFieldsFrom(withFieldsFrom(Look{}, map, kFlags, flag), map, kTexts, text);
    QVERIFY(look.shown);
    QVERIFY(look.labels); // (not in the map: kept)
    QVERIFY(look.family == u"Brulion JetBrains Mono — żółw");
    QVERIFY(look.other == u"bez zmian");
    // A value the map gives as false or empty is taken.
    const Look off = withFieldsFrom(withFieldsFrom(look, {{u"shown"_s, false}, {u"labels"_s, false}}, kFlags, flag),
                                    {{u"family"_s, QString()}}, kTexts, text);
    QVERIFY(!off.shown && !off.labels);
    QVERIFY(off.family.empty());
}

QTEST_GUILESS_MAIN(TestAtramentLookMap)
#include "tst_atrament_lookmap.moc"
