// Tests for ThemePalette (src/app/ui/themepalette.h): the default look is "Nocny" (the tokens of
// the default light and dark palettes: coral on paper / OLED black), the red preset keeps its
// hand-picked shades, every accent preset and custom colour on
// every surface of both modes passes the contrast checks (accent marks 3:1, accent text 4.5:1 on
// each surface and on its own tint, onAccent on the solid fill 4.5:1, text colours 4.5:1, control
// borders 3:1 — on the page, cards and wells), the modal scrim makes the page recede on every
// surface, malformed colours and unknown names fall back to the defaults, and the font
// pickers' family filter. The new look (DESIGN.md "Nocny 2"): its looks' exact tokens, the same
// contrast checks on its surfaces and panes, its own tokens (danger, focus, chips, selection,
// the margin's ticks, the agents) readable where they are drawn, and ThemeColors taking it. Every
// text colour of every look reaches 4.5:1 on every layer it can be drawn on — the popups (Layer 4)
// and the hover shade over each included (DESIGN.md "Colour": round 2 of the UX benchmark).
// GUI-free (QTEST_GUILESS_MAIN).
#include "themepalette.h"

#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion::ui;

namespace {

Rgb rgb(const QString &hex)
{
    const auto c = parseColor(hex);
    return c ? *c : Rgb{-1, -1, -1};
}

QString describe(const char *what, const Rgb &fg, const Rgb &bg)
{
    return u"%1: %2 on %3 = %4:1"_s.arg(QLatin1StringView(what), toHex(fg), toHex(bg)).arg(contrast(fg, bg), 0, 'f', 2);
}

/// A token of a map ("#rrggbb", or "#aarrggbb" composited over `bg`, as drawn).
Rgb tokenOver(const QVariantMap &m, const char *name, const Rgb &bg)
{
    const QString v = m.value(QString::fromLatin1(name)).toString();
    if (v.size() == 9) {
        const double alpha = v.mid(1, 2).toInt(nullptr, 16) / 255.0;
        return over(rgb(u'#' + v.mid(3)), alpha, bg);
    }
    return rgb(v);
}

/// The surfaces a look's text sits on: the page, cards and dialogs, wells and the panes.
QList<Rgb> textSurfaces(const Surface &s)
{
    return {s.bg, s.bgElevated, s.bgSunken, s.bgRail, s.bgPane};
}

} // namespace

class TestThemePalette : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void defaultsAreNocny_data();
    void defaultsAreNocny();
    void defaultDarkIsLayered();
    void inkIsWarmAndLayered();
    void redKeepsItsShades_data();
    void redKeepsItsShades();
    void unknownNamesGiveDefaults_data();
    void unknownNamesGiveDefaults();
    void contrastOnEverySurface_data();
    void contrastOnEverySurface();
    void modalScrimMakesThePageRecede_data();
    void modalScrimMakesThePageRecede();
    void customAccentIsDerived_data();
    void customAccentIsDerived();
    void parseColor_data();
    void parseColor();
    void luminanceAndContrast();
    void fontFamilies_data();
    void fontFamilies();
    void qmlFacade();
    void colorText_data();
    void colorText();
    void themeColorsFollowInputs();
    void themeColorsTakeOverrides();
    void newLookIsNocny2_data();
    void newLookIsNocny2();
    void newLookTokensReadable_data();
    void newLookTokensReadable();
    void secondaryTextOnEveryLayer_data();
    void secondaryTextOnEveryLayer();
    void rolesInEveryLook();
    void themeColorsTakeNewLook();
};

void TestThemePalette::defaultsAreNocny_data()
{
    QTest::addColumn<bool>("dark");
    QTest::addColumn<QVariantMap>("expected");
    // The "Nocny" look (paper / OLED black, coral): every token but the derived accent shades
    // (accentHover, accentText: checked by contrastOnEverySurface and below).
    QTest::newRow("light paper coral") << false
                                       << QVariantMap{{u"bg"_s, u"#fbf7ee"_s},
                                                      {u"bgElevated"_s, u"#fffdf7"_s},
                                                      {u"bgElevated2"_s, u"#fffefb"_s},
                                                      {u"bgSunken"_s, u"#f3eee2"_s},
                                                      {u"border"_s, u"#e4dccb"_s},
                                                      {u"borderSubtle"_s, u"#ece6d8"_s},
                                                      {u"borderStrong"_s, u"#cdc2ab"_s},
                                                      {u"borderControl"_s, u"#928775"_s},
                                                      {u"accent"_s, u"#c4422f"_s},
                                                      {u"accentSolid"_s, u"#c4422f"_s},
                                                      {u"accentOn"_s, u"#ffffff"_s},
                                                      {u"fg"_s, u"#1f2430"_s},
                                                      {u"fgMuted"_s, u"#535a6a"_s},
                                                      {u"fgFaint"_s, u"#5f6472"_s},
                                                      {u"link"_s, u"#2a62a6"_s},
                                                      {u"linkMissing"_s, u"#715798"_s},
                                                      {u"tagFg"_s, u"#7a4bb0"_s},
                                                      {u"dangerText"_s, u"#a8382d"_s},
                                                      {u"warningText"_s, u"#835500"_s},
                                                      {u"successText"_s, u"#2a6e44"_s},
                                                      {u"chipDueFg"_s, u"#2b5f8f"_s},
                                                      {u"chipScheduledFg"_s, u"#6a4f93"_s},
                                                      {u"chipReminderFg"_s, u"#8a5900"_s},
                                                      {u"chipRecurrenceFg"_s, u"#2a6e44"_s},
                                                      {u"scrimModal"_s, u"#8acbc9c4"_s}};
    QTest::newRow("dark black coral") << true
                                      << QVariantMap{{u"bg"_s, u"#000000"_s},
                                                     {u"bgElevated"_s, u"#0d0f13"_s},
                                                     {u"bgElevated2"_s, u"#1c2027"_s},
                                                     {u"bgSunken"_s, u"#08090b"_s},
                                                     {u"border"_s, u"#262a32"_s},
                                                     {u"borderSubtle"_s, u"#1a1d23"_s},
                                                     {u"borderStrong"_s, u"#3a404d"_s},
                                                     {u"borderControl"_s, u"#6c7793"_s},
                                                     {u"accent"_s, u"#ff7a66"_s},
                                                     {u"accentText"_s, u"#ff7a66"_s},
                                                     {u"accentSolid"_s, u"#ff7a66"_s},
                                                     {u"accentOn"_s, u"#2b0a05"_s},
                                                     {u"fg"_s, u"#d3d8e2"_s},
                                                     {u"fgMuted"_s, u"#a9b0bf"_s},
                                                     {u"fgFaint"_s, u"#979eae"_s},
                                                     {u"link"_s, u"#8fb8ea"_s},
                                                     {u"linkMissing"_s, u"#b9a3d8"_s},
                                                     {u"tagFg"_s, u"#c89bf0"_s},
                                                     {u"dangerText"_s, u"#f48b80"_s},
                                                     {u"warningText"_s, u"#f2b33d"_s},
                                                     {u"successText"_s, u"#7fd1a8"_s},
                                                     {u"chipDueFg"_s, u"#b9d4ee"_s},
                                                     {u"chipScheduledFg"_s, u"#c7b5e2"_s},
                                                     {u"chipReminderFg"_s, u"#f2b33d"_s},
                                                     {u"chipRecurrenceFg"_s, u"#8fd3a6"_s},
                                                     {u"scrimModal"_s, u"#99080a10"_s}};
}

void TestThemePalette::defaultsAreNocny()
{
    QFETCH(bool, dark);
    QFETCH(QVariantMap, expected);
    const QVariantMap m = paletteMap(dark, u"paper", u"black", u"coral", u"");
    for (auto it = expected.cbegin(); it != expected.cend(); ++it)
        QCOMPARE(m.value(it.key()).toString() + u' ' + it.key(), it.value().toString() + u' ' + it.key());
    // The settings' defaults (AppSettings, Theme.qml): the first names — the light ones are
    // "Nocny"'s, the dark default is graphite (defaultDarkIsLayered), black stays a choice.
    if (!dark)
        QCOMPARE(m, paletteMap(dark, surfaceNames(false).first(), surfaceNames(true).first(), accentNames().first(), u""));
    QCOMPARE(accentNames().first(), u"coral"_s);
    QVERIFY(surfaceNames(true).contains(u"black"_s));
    QCOMPARE(accentBgAlpha(dark), dark ? 0.18 : 0.12);
    // Light coral text: darker than the mark (its tint over the wells needs 4.5:1).
    if (!dark)
        QVERIFY(relativeLuminance(rgb(m.value(u"accentText"_s).toString())) < relativeLuminance(rgb(u"#c4422f"_s)));
}

void TestThemePalette::defaultDarkIsLayered()
{
    // The default dark background ("graphite", the settings' first name): three clearly different
    // greys — the side panes darkest, the page, cards and menus lighter, popups over cards lighter
    // still — so surfaces part by their shade, not by hairlines (black's steps are barely seen).
    QCOMPARE(surfaceNames(true).first(), u"graphite"_s);
    const QVariantMap m = paletteMap(true, u"paper", u"graphite", u"coral", u"");
    QCOMPARE(m, paletteMap(true, surfaceNames(false).first(), surfaceNames(true).first(), accentNames().first(), u""));
    QCOMPARE(m.value(u"bg"_s).toString(), u"#1e1f24"_s);
    QCOMPARE(m.value(u"bgElevated"_s).toString(), u"#27292f"_s);
    QCOMPARE(m.value(u"bgElevated2"_s).toString(), u"#30323a"_s);
    QCOMPARE(m.value(u"bgSunken"_s).toString(), u"#16171b"_s);
    QCOMPARE(m.value(u"accent"_s).toString(), u"#ff7a66"_s);
    const Surface g = surface(u"graphite", true), b = surface(u"black", true);
    const QList<Rgb> layers{g.bgSunken, g.bg, g.bgElevated, g.bgElevated2};
    for (qsizetype i = 1; i < layers.size(); ++i) {
        QVERIFY(relativeLuminance(layers[i]) > relativeLuminance(layers[i - 1]));
        QVERIFY2(contrast(layers[i], layers[i - 1]) >= 1.08, qPrintable(describe("layer step", layers[i], layers[i - 1])));
    }
    QVERIFY(contrast(g.bg, g.bgElevated) > contrast(b.bg, b.bgElevated));
    // Not black: the page is a grey (OLED black is the "black" background).
    QVERIFY(relativeLuminance(g.bg) > 0.01);
}

// "Atrament" ("ink", the "Papier i atrament" design): graphite's layering in warm charcoal, with
// warm text of its own; every other surface keeps the mode's cool text.
void TestThemePalette::inkIsWarmAndLayered()
{
    QVERIFY(surfaceNames(true).contains(u"ink"_s));
    QVERIFY(!surfaceNames(false).contains(u"ink"_s));
    const QVariantMap m = paletteMap(true, u"paper", u"ink", u"coral", u"");
    QCOMPARE(m.value(u"bgSunken"_s).toString(), u"#151412"_s);
    QCOMPARE(m.value(u"bg"_s).toString(), u"#1e1d1a"_s);
    QCOMPARE(m.value(u"bgElevated"_s).toString(), u"#282723"_s);
    QCOMPARE(m.value(u"bgElevated2"_s).toString(), u"#312f2b"_s);
    QCOMPARE(m.value(u"fg"_s).toString(), u"#ede8de"_s);
    QCOMPARE(m.value(u"link"_s).toString(), u"#93bceb"_s);
    QCOMPARE(m.value(u"tagFg"_s).toString(), u"#c9a2f0"_s);
    QCOMPARE(m.value(u"accent"_s).toString(), u"#ff7a66"_s);
    const Surface ink = surface(u"ink", true);
    const QList<Rgb> layers{ink.bgSunken, ink.bg, ink.bgElevated, ink.bgElevated2};
    for (qsizetype i = 1; i < layers.size(); ++i) {
        QVERIFY(relativeLuminance(layers[i]) > relativeLuminance(layers[i - 1]));
        QVERIFY2(contrast(layers[i], layers[i - 1]) >= 1.08, qPrintable(describe("layer step", layers[i], layers[i - 1])));
    }
    // Warm: more red than blue in every layer and in the text.
    for (const Rgb &c : layers)
        QVERIFY2(c.r > c.b, qPrintable(toHex(c)));
    const TextColors warm = textColors(true, u"ink");
    QVERIFY(warm.fg.r > warm.fg.b && warm.fgMuted.r > warm.fgMuted.b);
    // The other dark backgrounds keep the cool text (and so do unknown names).
    for (const QString &name : surfaceNames(true)) {
        if (name != u"ink")
            QCOMPARE(toHex(textColors(true, name).fg), u"#d3d8e2"_s);
    }
    QCOMPARE(toHex(textColors(true, u"atrament").fg), u"#d3d8e2"_s);
}

void TestThemePalette::redKeepsItsShades_data()
{
    QTest::addColumn<bool>("dark");
    QTest::addColumn<QString>("surfaceName");
    QTest::addColumn<QStringList>("expected"); // accent, accentHover, accentText, accentSolid
    // The margin red, the default before "Nocny": hand-picked, on every surface.
    for (const QString &s : surfaceNames(false))
        QTest::newRow(qPrintable(u"light "_s + s))
                << false << s << QStringList{u"#e2574c"_s, u"#d14b40"_s, u"#ad3e2c"_s, u"#c4463a"_s};
    for (const QString &s : surfaceNames(true))
        QTest::newRow(qPrintable(u"dark "_s + s))
                << true << s << QStringList{u"#e2574c"_s, u"#ec6a5f"_s, u"#ef7a6f"_s, u"#c4463a"_s};
}

void TestThemePalette::redKeepsItsShades()
{
    QFETCH(bool, dark);
    QFETCH(QString, surfaceName);
    QFETCH(QStringList, expected);
    const QVariantMap m = paletteMap(dark, surfaceName, surfaceName, u"red", u"");
    QCOMPARE((QStringList{m.value(u"accent"_s).toString(), m.value(u"accentHover"_s).toString(),
                          m.value(u"accentText"_s).toString(), m.value(u"accentSolid"_s).toString()}),
             expected);
    QCOMPARE(m.value(u"accentOn"_s).toString(), u"#ffffff"_s);
}

void TestThemePalette::unknownNamesGiveDefaults_data()
{
    QTest::addColumn<QString>("lightSurface");
    QTest::addColumn<QString>("darkSurface");
    QTest::addColumn<QString>("accentName");
    QTest::addColumn<QString>("custom");
    QTest::newRow("empty") << "" << "" << "" << "";
    QTest::newRow("Polish names") << "papier" << "czarne" << "koralowy" << "";
    QTest::newRow("case") << "Paper" << "BLACK" << "Blue" << "";
    QTest::newRow("swapped modes") << "black" << "white" << "" << "";
    QTest::newRow("swapped modes 2") << "slate" << "paper" << "coral" << "";
    QTest::newRow("custom without colour") << "paper" << "black" << "custom" << "";
    QTest::newRow("custom malformed") << "paper" << "black" << "custom" << "zielony";
    QTest::newRow("custom bad digits") << "paper" << "black" << "custom" << "#ggg000";
    QTest::newRow("custom too long") << "paper" << "black" << "custom" << "#1234567";
    QTest::newRow("custom diacritics") << "paper" << "black" << "custom" << "#ąęółźż";
    QTest::newRow("colour as preset name") << "paper" << "black" << "#3b7dd8" << "";
}

void TestThemePalette::unknownNamesGiveDefaults()
{
    QFETCH(QString, lightSurface);
    QFETCH(QString, darkSurface);
    QFETCH(QString, accentName);
    QFETCH(QString, custom);
    // (A known dark background stays; an unknown one is the default, graphite.)
    const QString knownDark = surfaceNames(true).contains(darkSurface) ? darkSurface : u"graphite"_s;
    for (const bool dark : {false, true})
        QCOMPARE(paletteMap(dark, lightSurface, darkSurface, accentName, custom),
                 paletteMap(dark, u"paper", knownDark, u"coral", u""));
}

void TestThemePalette::contrastOnEverySurface_data()
{
    QTest::addColumn<bool>("dark");
    QTest::addColumn<QString>("surfaceName");
    QTest::addColumn<QString>("accentName");
    QTest::addColumn<QString>("custom");
    for (const bool dark : {false, true}) {
        for (const QString &s : surfaceNames(dark) + QStringList{newLookSurface(dark)}) {
            QStringList accents = accentNames();
            accents.append(u"custom"_s);
            for (const QString &a : std::as_const(accents)) {
                const QStringList customs = a == u"custom"
                        ? QStringList{u"#ffffff"_s, u"#000000"_s, u"#ffff00"_s, u"#e2574c"_s, u"#00ff00"_s,
                                      u"#0000ff"_s, u"#808080"_s, u"#ff00ff"_s, u"#123"_s}
                        : QStringList{QString()};
                for (const QString &c : customs) {
                    const QString name = u"%1 %2 %3 %4"_s.arg(dark ? u"dark"_s : u"light"_s, s, a, c).trimmed();
                    QTest::newRow(qPrintable(name)) << dark << s << a << c;
                }
            }
        }
    }
}

void TestThemePalette::contrastOnEverySurface()
{
    QFETCH(bool, dark);
    QFETCH(QString, surfaceName);
    QFETCH(QString, accentName);
    QFETCH(QString, custom);
    const Surface s = surface(surfaceName, dark);
    const bool newLook = surfaceName == newLookSurface(dark);
    const Accent a = accent(accentName, custom, dark, s, newLook);
    const TextColors t = textColors(dark, surfaceName);
    // The page, cards and dialogs, wells (Theme.qml's promise; popups over cards use fg), and the
    // new look's panes (the rail, the tree: bgSunken in the other looks).
    const QList<Rgb> surfaces = textSurfaces(s);
    const Rgb white{255, 255, 255};
    QVERIFY2(contrast(a.onAccent, a.accentSolid) >= 4.5,
             qPrintable(describe("onAccent on accentSolid", a.onAccent, a.accentSolid)));
    // White text on the solid fill, except the dark mode's bright coral (dark ink on it).
    QCOMPARE(a.onAccent == white, !(dark && accentName == u"coral"));
    for (const Rgb &bg : surfaces) {
        QVERIFY2(contrast(a.accent, bg) >= 3.0, qPrintable(describe("accent", a.accent, bg)));
        QVERIFY2(contrast(a.accentText, bg) >= 4.5, qPrintable(describe("accentText", a.accentText, bg)));
        const Rgb tint = over(a.accent, accentBgAlpha(dark), bg);
        // The hand-picked red of the default look reaches 4.3:1 on its tint over a dark card
        // (kept: the default look never changes); derived accents make 4.5:1 everywhere.
        const bool red = accentName == u"red";
        QVERIFY2(contrast(a.accentText, tint) >= (red ? 4.3 : 4.5),
                 qPrintable(describe("accentText on accentBg", a.accentText, tint)));
        QVERIFY2(contrast(s.borderControl, bg) >= 3.0, qPrintable(describe("borderControl", s.borderControl, bg)));
        const QList<std::pair<const char *, Rgb>> texts{
                {"fg", t.fg},
                {"fgMuted", t.fgMuted},
                {"fgFaint", t.fgFaint},
                {"link", t.link},
                {"linkMissing", t.linkMissing},
                {"tagFg", t.tagFg},
                {"dangerText", t.dangerText},
                {"warningText", t.warningText},
                {"successText", t.successText},
                {"chipDueFg", t.chipDueFg},
                {"chipScheduledFg", t.chipScheduledFg},
                {"chipReminderFg", t.chipReminderFg},
                {"chipRecurrenceFg", t.chipRecurrenceFg},
                // Code's syntax colours (DESIGN.md "Syntax"): the same in every look of the mode.
                {"syntaxKeyword", syntaxColors(dark).keyword},
                {"syntaxType", syntaxColors(dark).type},
                {"syntaxFunction", syntaxColors(dark).function},
                {"syntaxString", syntaxColors(dark).string},
                {"syntaxNumber", syntaxColors(dark).number},
                {"syntaxMeta", syntaxColors(dark).meta},
        };
        for (const auto &[name, fg] : texts)
            QVERIFY2(contrast(fg, bg) >= 4.5, qPrintable(describe(name, fg, bg)));
    }
    // The hover shade is a visible step from the accent, in the mode's direction.
    const double l = relativeLuminance(a.accent), lh = relativeLuminance(a.accentHover);
    if (a.accent != Rgb{0, 0, 0} && a.accent != white)
        QVERIFY2(dark ? lh >= l : lh <= l, qPrintable(toHex(a.accent) + u" → "_s + toHex(a.accentHover)));
}

void TestThemePalette::modalScrimMakesThePageRecede_data()
{
    QTest::addColumn<bool>("dark");
    QTest::addColumn<QString>("surfaceName");
    for (const bool dark : {false, true}) {
        for (const QString &s : surfaceNames(dark) + QStringList{newLookSurface(dark)})
            QTest::newRow(qPrintable(s)) << dark << s;
    }
}

// The centred palette and dialogs: under scrimModal the page's text recedes (at most 3.6:1 against
// the page under the same scrim — about 7:1 without it) but stays readable as context (at least
// 2.4:1: round 6 of the UX benchmark read 2:1 as "very dark, almost black"), and in light the panel's raised fill
// stands out from the washed page by itself (dark: its borderStrong edge does that).
void TestThemePalette::modalScrimMakesThePageRecede()
{
    QFETCH(bool, dark);
    QFETCH(QString, surfaceName);
    const Surface s = surface(surfaceName, dark);
    const TextColors t = textColors(dark, surfaceName);
    const Scrim scrim = modalScrim(dark, s, t);
    const auto under = [&](const Rgb &c) { return over(scrim.color, scrim.alpha, c); };
    const Rgb page = under(s.bg);
    for (const auto &[name, fg] : {std::pair{"fg", t.fg}, std::pair{"fgMuted", t.fgMuted}}) {
        QVERIFY2(contrast(under(fg), page) <= 3.6, qPrintable(describe(name, under(fg), page)));
        if (name == std::string_view("fg")) // the page's text still reads as context
            QVERIFY2(contrast(under(fg), page) >= 2.4, qPrintable(describe(name, under(fg), page)));
        QVERIFY2(contrast(under(fg), page) >= 1.4, qPrintable(describe(name, under(fg), page))); // still there
    }
    if (!dark)
        QVERIFY2(contrast(s.bgElevated, page) >= 1.25, qPrintable(describe("bgElevated", s.bgElevated, page)));
    else
        QVERIFY2(contrast(s.borderStrong, page) >= 1.5, qPrintable(describe("borderStrong", s.borderStrong, page)));
    // The map carries it as "#aarrggbb".
    const QString expected = toHexArgb(scrim.color, scrim.alpha);
    QCOMPARE(paletteMap(dark, surfaceName, surfaceName, u"red", u"").value(u"scrimModal"_s).toString(), expected);
    QCOMPARE(expected.size(), 9);
}

void TestThemePalette::customAccentIsDerived_data()
{
    QTest::addColumn<QString>("custom");
    QTest::addColumn<bool>("dark");
    QTest::addColumn<bool>("keepsBase");
    // A colour that is readable already stays as typed (marks); one that is not is darkened
    // (light) or lightened (dark).
    QTest::newRow("blue on paper") << "#3b7dd8" << false << true;
    QTest::newRow("yellow on paper") << "#ffff00" << false << false;
    QTest::newRow("navy on slate") << "#1a237e" << true << false;
    QTest::newRow("yellow on slate") << "#ffff00" << true << true;
}

void TestThemePalette::customAccentIsDerived()
{
    QFETCH(QString, custom);
    QFETCH(bool, dark);
    QFETCH(bool, keepsBase);
    const Surface s = surface(dark ? u"slate" : u"paper", dark);
    const Accent a = accent(u"custom", custom, dark, s);
    QCOMPARE(a.accent == rgb(custom), keepsBase);
    if (!keepsBase) {
        const double base = relativeLuminance(rgb(custom));
        QVERIFY(dark ? relativeLuminance(a.accent) > base : relativeLuminance(a.accent) < base);
    }
    // Same colour, same result (no state).
    QCOMPARE(toHex(accent(u"custom", custom.toUpper(), dark, s).accentText), toHex(a.accentText));
}

void TestThemePalette::parseColor_data()
{
    QTest::addColumn<QString>("text");
    QTest::addColumn<QString>("hex"); // "" = invalid
    QTest::newRow("rrggbb") << "#a1b2c3" << "#a1b2c3";
    QTest::newRow("upper") << "#A1B2C3" << "#a1b2c3";
    QTest::newRow("short") << "#abc" << "#aabbcc";
    QTest::newRow("spaces") << "  #00ff7f " << "#00ff7f";
    QTest::newRow("empty") << "" << "";
    QTest::newRow("hash") << "#" << "";
    QTest::newRow("two digits") << "#12" << "";
    QTest::newRow("five digits") << "#12345" << "";
    QTest::newRow("seven digits") << "#1234567" << "";
    QTest::newRow("argb") << "#80a1b2c3" << "";
    QTest::newRow("no hash") << "a1b2c3" << "";
    QTest::newRow("css function") << "rgb(1,2,3)" << "";
    QTest::newRow("name") << "czerwony" << "";
    QTest::newRow("diacritics") << "ąę" << "";
    QTest::newRow("hex with diacritic") << "#a1b2cę" << "";
    QTest::newRow("inner space") << "#a1 b2c" << "";
}

void TestThemePalette::parseColor()
{
    QFETCH(QString, text);
    QFETCH(QString, hex);
    const auto c = brulion::ui::parseColor(text);
    QCOMPARE(c ? toHex(*c) : QString(), hex);
}

void TestThemePalette::luminanceAndContrast()
{
    const Rgb black{0, 0, 0}, white{255, 255, 255};
    QCOMPARE(relativeLuminance(black), 0.0);
    QCOMPARE(relativeLuminance(white), 1.0);
    QCOMPARE(contrast(black, white), 21.0);
    QCOMPARE(contrast(white, black), 21.0);
    QCOMPARE(contrast(rgb(u"#777777"_s), rgb(u"#777777"_s)), 1.0);
    // The brand red is only a mark under white text; the solid red carries it.
    QVERIFY(contrast(white, rgb(u"#e2574c"_s)) < 4.5);
    QVERIFY(contrast(white, rgb(u"#c4463a"_s)) >= 4.5);
    QCOMPARE(over(white, 0.5, black), (Rgb{128, 128, 128}));
    QCOMPARE(over(rgb(u"#e2574c"_s), 0.0, rgb(u"#fbf7ee"_s)), rgb(u"#fbf7ee"_s));
    QCOMPARE(over(rgb(u"#e2574c"_s), 1.0, rgb(u"#fbf7ee"_s)), rgb(u"#e2574c"_s));
}

void TestThemePalette::fontFamilies_data()
{
    QTest::addColumn<QStringList>("input");
    QTest::addColumn<QStringList>("expected");
    QTest::newRow("empty") << QStringList{} << QStringList{};
    QTest::newRow("no text fonts")
            << QStringList{u".SF NS"_s, u"Noto Color Emoji"_s, u"Symbol"_s, u"Noto Sans Math"_s,
                           u"Noto Sans Symbols 2"_s, u"OpenSymbol"_s, u"Wingdings 3"_s, u"BrulionEmoji"_s,
                           u"BrulionMath"_s, u"   "_s, u"DejaVu Sans"_s}
            << QStringList{u"DejaVu Sans"_s};
    // Words that only contain the filtered ones stay.
    QTest::newRow("look-alikes") << QStringList{u"Mathilde"_s, u"Symbolic Serif"_s, u"Emojione Text"_s}
                                 << QStringList{u"Emojione Text"_s, u"Mathilde"_s, u"Symbolic Serif"_s};
    QTest::newRow("Polish order") << QStringList{u"Łato"_s, u"Mono"_s, u"Lato"_s, u"Źródło Serif"_s, u"Zabytek"_s,
                                                 u"żółw Sans"_s, u"ąbc"_s, u"Abc"_s}
                                  << QStringList{u"Abc"_s, u"ąbc"_s, u"Lato"_s, u"Łato"_s, u"Mono"_s, u"Zabytek"_s,
                                                 u"Źródło Serif"_s, u"żółw Sans"_s};
    QTest::newRow("duplicates and case") << QStringList{u"Noto Serif"_s, u"noto serif"_s, u" Noto Serif "_s, u"B"_s}
                                         << QStringList{u"B"_s, u"Noto Serif"_s};
    QTest::newRow("numbers") << QStringList{u"Font 10"_s, u"Font 2"_s} << QStringList{u"Font 2"_s, u"Font 10"_s};
}

void TestThemePalette::fontFamilies()
{
    QFETCH(QStringList, input);
    QFETCH(QStringList, expected);
    QCOMPARE(filterFontFamilies(input), expected);
}

void TestThemePalette::qmlFacade()
{
    ThemePalette p;
    QCOMPARE(p.colors(false, u"paper"_s, u"slate"_s, u"red"_s, QString()), paletteMap(false, u"paper", u"slate", u"red", u""));
    QCOMPARE(p.colors(true, u"white"_s, u"black"_s, u"green"_s, QString()).value(u"bg"_s).toString(), u"#000000"_s);
    QCOMPARE(p.colors(false, u"white"_s, u"black"_s, u"green"_s, QString()).value(u"bg"_s).toString(), u"#ffffff"_s);
    QCOMPARE(p.accentNames().first(), u"coral"_s);
    QCOMPARE(p.accentSwatch(u"red"_s, QString(), false, u"paper"_s), u"#e2574c"_s);
    QCOMPARE(p.accentSwatch(u"coral"_s, QString(), false, u"paper"_s), u"#c4422f"_s);
    QCOMPARE(p.accentSwatch(u"coral"_s, QString(), true, u"black"_s), u"#ff7a66"_s);
    QCOMPARE(p.accentSwatch(u"custom"_s, u"#3b7dd8"_s, false, u"paper"_s), u"#3b7dd8"_s);
    QCOMPARE(p.normalizeColor(u" #ABC "_s), u"#aabbcc"_s);
    QCOMPARE(p.normalizeColor(u"żółty"_s), QString());
    QCOMPARE(p.contrastRatio(u"#000000"_s, u"#ffffff"_s), 21.0);
    QCOMPARE(p.contrastRatio(u"#000000"_s, u"biały"_s), 0.0);
}

void TestThemePalette::colorText_data()
{
    QTest::addColumn<double>("r");
    QTest::addColumn<double>("g");
    QTest::addColumn<double>("b");
    QTest::addColumn<double>("a");
    QTest::addColumn<QString>("expected");
    // What String(color) gives in QML (checked with Qt 6.11's engine): the channels as QColor keeps
    // them (16 bits), "#aarrggbb" when translucent.
    QTest::newRow("opaque") << 1.0 << 1.0 << 1.0 << 1.0 << u"#ffffff"_s;
    QTest::newRow("margin red 0.36") << 226 / 255.0 << 87 / 255.0 << 76 / 255.0 << 23593 / 65535.0 << u"#5ce2574c"_s;
    QTest::newRow("margin red 0.28") << 226 / 255.0 << 87 / 255.0 << 76 / 255.0 << 0.28 << u"#47e2574c"_s;
    QTest::newRow("green 0.32") << 111 / 255.0 << 191 / 255.0 << 138 / 255.0 << 0.32 << u"#526fbf8a"_s;
    QTest::newRow("green 0.30") << 63 / 255.0 << 143 / 255.0 << 90 / 255.0 << 0.30 << u"#4d3f8f5a"_s;
    QTest::newRow("transparent") << 0.0 << 0.0 << 0.0 << 0.0 << u"#00000000"_s;
    QTest::newRow("clamped") << 2.0 << -1.0 << 0.5 << 1.5 << u"#ff0080"_s;
}

void TestThemePalette::colorText()
{
    QFETCH(double, r);
    QFETCH(double, g);
    QFETCH(double, b);
    QFETCH(double, a);
    QFETCH(QString, expected);
    QCOMPARE(ThemePalette().colorText(r, g, b, a), expected);
}

void TestThemePalette::themeColorsFollowInputs()
{
    brulion::ui::ThemeColors c;
    // Defaults: the light paper surface with the coral accent.
    QCOMPARE(c.map(), paletteMap(false, u"", u"", u"", u""));
    QCOMPARE(c.bg(), u"#fbf7ee"_s);
    QCOMPARE(c.accent(), u"#c4422f"_s);
    QCOMPARE(c.accentOn(), u"#ffffff"_s);
    int changes = 0;
    connect(&c, &brulion::ui::ThemeColors::colorsChanged, this, [&changes] { ++changes; });
    c.setDark(true);
    QCOMPARE(c.bg(), u"#1e1f24"_s); // graphite by default
    c.setDarkSurface(u"black"_s);
    QCOMPARE(c.bg(), u"#000000"_s); // OLED black
    QCOMPARE(c.accentOn(), u"#2b0a05"_s);
    c.setDarkSurface(u"slate"_s);
    QCOMPARE(c.bg(), u"#1c2130"_s);
    QCOMPARE(c.map(), paletteMap(true, u"", u"slate", u"", u""));
    c.setAccentName(u"custom"_s);
    c.setCustomAccent(u"#3b7dd8"_s);
    QCOMPARE(c.map(), paletteMap(true, u"", u"slate", u"custom", u"#3b7dd8"));
    // Every token of the map is a property of its own.
    const QVariantMap map = c.map();
    for (auto it = map.cbegin(); it != map.cend(); ++it)
        QCOMPARE(c.property(it.key().toLatin1().constData()).toString(), it.value().toString());
    const int before = changes;
    c.setLightSurface(u"white"_s); // not shown in the dark: the colours stay
    QCOMPARE(changes, before);
    QVERIFY(before >= 3);
}

void TestThemePalette::themeColorsTakeOverrides()
{
    // The theme's overrides (brulion.app.theme, an agent's live theme: ThemeOverrides, one per process)
    // over the palette's tokens; the others reach Theme.qml through `overrides`.
    ThemeOverrides *overrides = ThemeOverrides::instance();
    brulion::ui::ThemeColors c;
    QVERIFY(c.overrides().isEmpty());
    QCOMPARE(c.map(), paletteMap(false, u"", u"", u"", u""));
    int changes = 0;
    connect(&c, &brulion::ui::ThemeColors::colorsChanged, this, [&changes] { ++changes; });
    overrides->setTokens({{u"accent"_s, u"#1f8a80"_s},
                          {u"bg"_s, u"#f4ecd8"_s},
                          {u"danger"_s, u"#9b1c1c"_s},
                          {u"radius"_s, 12.0},
                          {u"fontUi"_s, u"Literata"_s}},
                         {{u"bg"_s, u"#0b0d10"_s}, {u"fgOnAccent"_s, u"#000000"_s}});
    QCOMPARE(changes, 1);
    QCOMPARE(c.bg(), u"#f4ecd8"_s);
    QCOMPARE(c.accent(), u"#1f8a80"_s);
    // The accent's family follows it, as a custom accent's (readable on this surface).
    const QVariantMap custom = paletteMap(false, u"", u"", u"custom", u"#1f8a80");
    QCOMPARE(c.accentText(), custom.value(u"accentText"_s).toString());
    QCOMPARE(c.accentSolid(), custom.value(u"accentSolid"_s).toString());
    QCOMPARE(c.accentOn(), custom.value(u"accentOn"_s).toString());
    QCOMPARE(c.fg(), paletteMap(false, u"", u"", u"", u"").value(u"fg"_s).toString()); // not overridden
    // The tokens Theme.qml picks itself: in `overrides`, read by pickNumber() and pickText().
    QCOMPARE(c.overrides().value(u"danger"_s).toString(), u"#9b1c1c"_s);
    QCOMPARE(c.pickNumber(c.overrides(), u"radius"_s, 7), 12);
    QCOMPARE(c.pickNumber(c.overrides(), u"radiusLg"_s, 10), 10);
    QCOMPARE(c.pickText(c.overrides(), u"fontUi"_s, u"Inter"_s), u"Literata"_s);
    QCOMPARE(c.pickText(c.overrides(), u"fontMono"_s, u"JetBrains Mono"_s), u"JetBrains Mono"_s);
    // The dark mode's own tokens: `fgOnAccent` is the palette's accentOn; `bg` the dark one; the
    // light mode's accent is not the dark one's.
    c.setDark(true);
    QCOMPARE(c.bg(), u"#0b0d10"_s);
    QCOMPARE(c.accentOn(), u"#000000"_s);
    QCOMPARE(c.accent(), u"#ff7a66"_s);
    QVERIFY(!c.overrides().contains(u"danger"_s));
    // Gone again: exactly the palette, and every token's own value.
    overrides->setTokens({}, {});
    QCOMPARE(c.map(), paletteMap(true, u"", u"", u"", u""));
    QVERIFY(c.overrides().isEmpty());
    QCOMPARE(c.pickNumber(c.overrides(), u"radius"_s, 7), 7);
}

void TestThemePalette::newLookIsNocny2_data()
{
    QTest::addColumn<bool>("dark");
    QTest::addColumn<QVariantMap>("expected");
    // DESIGN.md's tokens, as Theme.qml's names map them ("Colors" → "In code").
    QTest::newRow("papier2") << false
                             << QVariantMap{{u"bg"_s, u"#fbfcfd"_s},
                                            {u"bgRail"_s, u"#e9ecf0"_s},
                                            {u"bgPane"_s, u"#f0f2f5"_s},
                                            {u"bgSunken"_s, u"#f0f2f5"_s},
                                            {u"bgElevated"_s, u"#ffffff"_s},
                                            {u"accent"_s, u"#b8461c"_s},
                                            {u"accentText"_s, u"#a63f19"_s},
                                            {u"accentSolid"_s, u"#b8461c"_s},
                                            {u"accentOn"_s, u"#ffffff"_s},
                                            {u"fg"_s, u"#1f2430"_s},
                                            {u"fgMuted"_s, u"#4c5361"_s},
                                            {u"fgFaint"_s, u"#5b616e"_s},
                                            {u"link"_s, u"#2a5fc0"_s},
                                            {u"tagFg"_s, u"#6a4bd6"_s},
                                            {u"dangerText"_s, u"#c01f43"_s},
                                            {u"warningText"_s, u"#8a5900"_s},
                                            {u"successText"_s, u"#1b7046"_s},
                                            {u"chipDueFg"_s, u"#4c5361"_s},
                                            {u"chipReminderFg"_s, u"#8a5900"_s},
                                            {u"marginTickReminder"_s, u"#8a5900"_s},
                                            {u"marginTickOverdue"_s, u"#c01f43"_s},
                                            {u"marginTickAgent"_s, u"#6a4bd6"_s},
                                            {u"marginTickConflict"_s, u"#2a5fc0"_s},
                                            {u"marginTickEdit"_s, u"#b8461c"_s},
                                            {u"agent"_s, u"#6a4bd6"_s}};
    QTest::newRow("nocny2") << true
                            << QVariantMap{{u"bg"_s, u"#000000"_s},
                                           {u"bgRail"_s, u"#08080a"_s},
                                           {u"bgPane"_s, u"#0e0e11"_s},
                                           {u"bgSunken"_s, u"#141417"_s},
                                           {u"bgElevated"_s, u"#1c1c20"_s},
                                           {u"bgElevated2"_s, u"#26262b"_s},
                                           {u"accent"_s, u"#ff7a66"_s},
                                           {u"accentText"_s, u"#ff8a78"_s},
                                           {u"accentSolid"_s, u"#ff7a66"_s},
                                           {u"accentOn"_s, u"#1a0703"_s},
                                           {u"fg"_s, u"#ededf0"_s},
                                           {u"fgMuted"_s, u"#a9a9b1"_s},
                                           {u"fgFaint"_s, u"#94949c"_s},
                                           {u"link"_s, u"#86b7ff"_s},
                                           {u"tagFg"_s, u"#b9a2ff"_s},
                                           {u"dangerText"_s, u"#ff6e88"_s},
                                           {u"warningText"_s, u"#f2b33d"_s},
                                           {u"successText"_s, u"#7fd1a8"_s},
                                           {u"chipDueFg"_s, u"#a9a9b1"_s},
                                           {u"chipReminderFg"_s, u"#f2b33d"_s},
                                           {u"marginTickReminder"_s, u"#f2b33d"_s},
                                           {u"marginTickOverdue"_s, u"#ff5d7a"_s},
                                           {u"marginTickAgent"_s, u"#b9a2ff"_s},
                                           {u"marginTickConflict"_s, u"#86b7ff"_s},
                                           {u"marginTickEdit"_s, u"#ff7a66"_s},
                                           {u"agent"_s, u"#b9a2ff"_s},
                                           {u"agentBg"_s, u"#21b9a2ff"_s}};
}

void TestThemePalette::newLookIsNocny2()
{
    QFETCH(bool, dark);
    QFETCH(QVariantMap, expected);
    // Whatever backgrounds are chosen: the look's own.
    for (const auto &[light, darkName] : {std::pair{u"paper"_s, u"graphite"_s}, std::pair{u"white"_s, u"black"_s}}) {
        const QVariantMap m = paletteMap(dark, light, darkName, u"coral", u"", true);
        for (auto it = expected.cbegin(); it != expected.cend(); ++it)
            QCOMPARE(m.value(it.key()).toString() + u' ' + it.key(), it.value().toString() + u' ' + it.key());
    }
    // Not a background to choose (the setting chooses the look); a name it does not know stays the
    // default's.
    QVERIFY(!surfaceNames(dark).contains(newLookSurface(dark)));
    QCOMPARE(newLookSurface(dark), dark ? u"nocny2"_s : u"papier2"_s);
    // Coral's danger is far away: crimson's hue is not coral's (≈ 348° against ≈ 8–16°).
    const QVariantMap m = paletteMap(dark, u"", u"", u"", u"", true);
    QVERIFY(m.value(u"dangerText"_s) != m.value(u"accentText"_s));
    // A user's accent replaces coral in its roles (the rule, the edited dot), derived readable.
    const QVariantMap blue = paletteMap(dark, u"", u"", u"blue", u"", true);
    QCOMPARE(blue.value(u"marginTickEdit"_s), blue.value(u"accent"_s));
    QVERIFY(blue.value(u"accent"_s) != m.value(u"accent"_s));
    QCOMPARE(blue.value(u"marginTickReminder"_s), m.value(u"marginTickReminder"_s)); // the jobs stay
}

void TestThemePalette::newLookTokensReadable_data()
{
    QTest::addColumn<bool>("dark");
    QTest::newRow("papier2") << false;
    QTest::newRow("nocny2") << true;
}

// The tokens the new look gives Theme.qml (newLookTokens) where they are drawn: the destructive
// fill under its text, the state chips' text on their tints over the page and cards, the focus
// ring and the margin's ticks as marks (3:1) on the page and panes, text on the selection, the
// agents' violet on its tint.
void TestThemePalette::newLookTokensReadable()
{
    QFETCH(bool, dark);
    const QVariantMap m = paletteMap(dark, u"", u"", u"coral", u"", true);
    const QVariantMap t = newLookTokens(dark);
    const Surface s = surface(newLookSurface(dark), dark);
    const Rgb fg = rgb(m.value(u"fg"_s).toString());
    const Rgb danger = rgb(t.value(u"danger"_s).toString());
    QVERIFY2(contrast(rgb(t.value(u"dangerFg"_s).toString()), danger) >= 4.5,
             qPrintable(describe("dangerFg on danger", rgb(t.value(u"dangerFg"_s).toString()), danger)));
    QVERIFY2(contrast(rgb(t.value(u"dangerFg"_s).toString()), rgb(t.value(u"dangerHover"_s).toString())) >= 4.5,
             "dangerFg on dangerHover");
    for (const Rgb &bg : {s.bg, s.bgElevated, s.bgSunken}) {
        const QList<std::tuple<const char *, const char *, Rgb>> chips{
                {"chipDueBg", "chipDueFg", rgb(m.value(u"chipDueFg"_s).toString())},
                {"chipScheduledBg", "chipScheduledFg", rgb(m.value(u"chipScheduledFg"_s).toString())},
                {"chipRecurrenceBg", "chipRecurrenceFg", rgb(m.value(u"chipRecurrenceFg"_s).toString())},
                {"chipDoneBg", "chipDoneFg", rgb(t.value(u"chipDoneFg"_s).toString())},
                {"chipNeutralBg", "fgMuted", rgb(m.value(u"fgMuted"_s).toString())},
                {"chipOverdueBg", "dangerText", rgb(m.value(u"dangerText"_s).toString())},
                {"dangerBg", "dangerText", rgb(m.value(u"dangerText"_s).toString())},
                {"tagBg", "tagFg", rgb(m.value(u"tagFg"_s).toString())},
                {"successBg", "successText", rgb(m.value(u"successText"_s).toString())},
                {"infoBg", "infoText", rgb(t.value(u"infoText"_s).toString())},
        };
        for (const auto &[bgName, fgName, text] : chips) {
            const Rgb tint = tokenOver(t, bgName, bg);
            QVERIFY2(contrast(text, tint) >= 4.5,
                     qPrintable(describe(qPrintable(QLatin1StringView(fgName) + u" on "_s + QLatin1StringView(bgName)),
                                         text, tint)));
        }
        if (t.contains(u"chipReminderBg"_s)) {
            const Rgb tint = tokenOver(t, "chipReminderBg", bg);
            const Rgb text = rgb(m.value(u"chipReminderFg"_s).toString());
            QVERIFY2(contrast(text, tint) >= 4.5, qPrintable(describe("chipReminderFg on its tint", text, tint)));
        }
        const Rgb selected = tokenOver(t, "selection", bg);
        QVERIFY2(contrast(fg, selected) >= 4.5, qPrintable(describe("fg on selection", fg, selected)));
        // A found word (the find bar's and the search results' mark: Theme.qml's amber #f2b33d at
        // 30 % / 38 %) in ink: the search's hit words are drawn in fg on it (UX benchmark round 5:
        // the muted ink there was 3.8:1).
        const Rgb found = over(rgb(u"#f2b33d"_s), dark ? 0.30 : 0.38, bg);
        QVERIFY2(contrast(fg, found) >= 4.5, qPrintable(describe("fg on mark", fg, found)));
        QVERIFY2(contrast(fg, over(rgb(u"#f2b33d"_s), dark ? 0.30 : 0.38, tokenOver(t, "bgSelected", bg))) >= 4.5,
                 "fg on mark on a selected row");
        // The find bar's current match (Theme.markStrong: the amber at 44 % / 90 %) in ink, and
        // told apart from the other matches' mark (UX benchmark round 7, `search`: the current
        // hit in the selection's blue was "easy to miss").
        const Rgb current = over(rgb(u"#f2b33d"_s), dark ? 0.44 : 0.90, bg);
        QVERIFY2(contrast(fg, current) >= 4.5, qPrintable(describe("fg on markStrong", fg, current)));
        QVERIFY2(contrast(current, found) >= 1.3, qPrintable(describe("markStrong against mark", current, found)));
        const Rgb agent = rgb(m.value(u"agent"_s).toString());
        const Rgb agentTint = tokenOver(m, "agentBg", bg);
        QVERIFY2(contrast(agent, agentTint) >= 4.5, qPrintable(describe("agent on agentBg", agent, agentTint)));
        // Hover and pressed are visible steps, and text stays readable on them.
        const Rgb hover = tokenOver(t, "bgHover", bg), pressed = tokenOver(t, "bgPressed", bg);
        QVERIFY2(contrast(hover, bg) >= 1.05, qPrintable(describe("bgHover", hover, bg)));
        QVERIFY(contrast(pressed, bg) > contrast(hover, bg));
        QVERIFY2(contrast(fg, pressed) >= 4.5, qPrintable(describe("fg on bgPressed", fg, pressed)));
    }
    const Rgb focus = t.contains(u"focusRing"_s) ? rgb(t.value(u"focusRing"_s).toString()) : rgb(u"#9fc3e6"_s);
    for (const Rgb &bg : textSurfaces(s)) {
        QVERIFY2(contrast(focus, bg) >= 3.0, qPrintable(describe("focusRing", focus, bg)));
        for (const char *tick : {"marginTickReminder", "marginTickOverdue", "marginTickAgent", "marginTickConflict",
                                 "marginTickEdit"}) {
            const Rgb c = rgb(m.value(QString::fromLatin1(tick)).toString());
            QVERIFY2(contrast(c, bg) >= 3.0, qPrintable(describe(tick, c, bg)));
        }
    }
    // Every token has a value Theme.qml can take ("#rrggbb" / "#aarrggbb").
    for (auto it = t.cbegin(); it != t.cend(); ++it) {
        const QString v = it.value().toString();
        QVERIFY2((v.size() == 7 || v.size() == 9) && v.startsWith(u'#'), qPrintable(it.key() + u' ' + v));
    }
}

void TestThemePalette::secondaryTextOnEveryLayer_data()
{
    QTest::addColumn<bool>("dark");
    QTest::addColumn<QString>("surfaceName");
    for (const bool dark : {false, true}) {
        for (const QString &s : surfaceNames(dark) + QStringList{newLookSurface(dark)})
            QTest::newRow(qPrintable(u"%1 %2"_s.arg(dark ? u"dark"_s : u"light"_s, s))) << dark << s;
    }
}

// Every text colour (the secondary and tertiary ones above all: muted, faint, the states', the
// chips', links, the margin's labels) at 4.5:1 on every layer of the look — the page, cards,
// popups and dialogs over menus (bgElevated2, DESIGN.md Layer 4), wells, the rail and the panes —
// and on the hover shade over each (a row under the pointer keeps its meta readable; the pressed
// shade lasts a click: fg on it is checked above).
// The judges of round 2 named the palette's key hints, the status bar, the linked references'
// context and, on paper, the margin's amber label (docs/UX-BENCHMARK.md "Round 2").
void TestThemePalette::secondaryTextOnEveryLayer()
{
    QFETCH(bool, dark);
    QFETCH(QString, surfaceName);
    const bool newLook = surfaceName == newLookSurface(dark);
    const QVariantMap m = newLook ? paletteMap(dark, u"", u"", u"coral", u"", true)
                                  : paletteMap(dark, surfaceName, surfaceName, u"coral", u"");
    const QVariantMap own = newLook ? newLookTokens(dark) : QVariantMap{};
    const Surface s = surface(surfaceName, dark);
    // Theme.qml's own shades where the look gives none (_bgHoverBase, _bgPressedBase).
    const Rgb shadeInk = dark ? rgb(u"#d3d8e2"_s) : rgb(u"#1f2430"_s);
    const auto shade = [&](const char *name, double alphaDark, double alphaLight, const Rgb &bg) {
        return own.contains(QString::fromLatin1(name)) ? tokenOver(own, name, bg)
                                                       : over(shadeInk, dark ? alphaDark : alphaLight, bg);
    };
    QList<std::pair<QString, Rgb>> layers;
    for (const auto &[name, bg] : QList<std::pair<const char *, Rgb>>{{"bg", s.bg},
                                                                       {"bgElevated", s.bgElevated},
                                                                       {"bgElevated2", s.bgElevated2},
                                                                       {"bgSunken", s.bgSunken},
                                                                       {"bgRail", s.bgRail},
                                                                       {"bgPane", s.bgPane}}) {
        layers.append({QString::fromLatin1(name), bg});
        layers.append({QString::fromLatin1(name) + u" hover"_s, shade("bgHover", 0.06, 0.055, bg)});
    }
    QStringList texts{u"fgMuted"_s, u"fgFaint"_s, u"link"_s, u"linkMissing"_s, u"tagFg"_s, u"dangerText"_s,
                      u"warningText"_s, u"successText"_s, u"chipDueFg"_s, u"chipScheduledFg"_s, u"chipReminderFg"_s,
                      u"chipRecurrenceFg"_s, u"accentText"_s, u"agent"_s};
    QList<std::pair<QString, Rgb>> colors;
    for (const QString &name : std::as_const(texts))
        colors.append({name, rgb(m.value(name).toString())});
    // The look's own text tokens (Theme.qml takes them as overrides).
    for (const QString &name : {u"infoText"_s, u"chipDoneFg"_s, u"linkHover"_s}) {
        if (own.contains(name))
            colors.append({name, rgb(own.value(name).toString())});
    }
    // (Every failure of the look named at once: a token is tuned against all its layers.)
    QStringList failures;
    for (const auto &[layer, bg] : std::as_const(layers)) {
        for (const auto &[name, fg] : std::as_const(colors)) {
            // Faint is never a hovered row's text on Layer 4 (DESIGN.md "Colour": muted there).
            if ((name == u"fgFaint" || name == u"chipDoneFg") && layer == u"bgElevated2 hover")
                continue;
            if (contrast(fg, bg) < 4.5)
                failures.append(describe(qPrintable(name + u" on "_s + layer), fg, bg));
        }
    }
    QVERIFY2(failures.isEmpty(), qPrintable(failures.join(u"\n"_s)));
}

void TestThemePalette::rolesInEveryLook()
{
    // The new roles exist in every look; in the ones before the new look the panes are bgSunken
    // and the ticks the state colours they had (so a view drawing them looks as before).
    for (const bool dark : {false, true}) {
        for (const QString &name : surfaceNames(dark)) {
            const QVariantMap m = paletteMap(dark, name, name, u"coral", u"");
            QCOMPARE(m.value(u"bgRail"_s), m.value(u"bgSunken"_s));
            QCOMPARE(m.value(u"bgPane"_s), m.value(u"bgSunken"_s));
            QCOMPARE(m.value(u"marginTickOverdue"_s), m.value(u"dangerText"_s));
            QCOMPARE(m.value(u"marginTickReminder"_s), m.value(u"warningText"_s));
            QCOMPARE(m.value(u"agent"_s), m.value(u"tagFg"_s));
            QCOMPARE(m.value(u"marginTickEdit"_s), m.value(u"accent"_s));
            QCOMPARE(m.value(u"syntaxKeyword"_s).toString(), toHex(syntaxColors(dark).keyword));
            QCOMPARE(m.value(u"syntaxMeta"_s).toString(), toHex(syntaxColors(dark).meta));
        }
    }
}

void TestThemePalette::themeColorsTakeNewLook()
{
    // On: the new look's surfaces whatever is chosen, its tokens in `overrides` (Theme.qml's _pick),
    // under the theme's own; off: exactly as before.
    ThemeOverrides *overrides = ThemeOverrides::instance();
    brulion::ui::ThemeColors c;
    c.setDark(true);
    c.setDarkSurface(u"graphite"_s);
    const QVariantMap before = c.map();
    c.setNewLook(true);
    QCOMPARE(c.bg(), u"#000000"_s);
    QCOMPARE(c.bgPane(), u"#0e0e11"_s);
    QCOMPARE(c.map(), paletteMap(true, u"", u"graphite", u"", u"", true));
    QCOMPARE(c.overrides(), newLookTokens(true));
    QCOMPARE(c.overrides().value(u"danger"_s).toString(), u"#ff5d7a"_s);
    // Every token of the map is a property of its own (the new roles too).
    const QVariantMap map = c.map();
    for (auto it = map.cbegin(); it != map.cend(); ++it)
        QCOMPARE(c.property(it.key().toLatin1().constData()).toString(), it.value().toString());
    // A theme's override wins over the look's.
    overrides->setTokens({}, {{u"danger"_s, u"#9b1c1c"_s}, {u"bg"_s, u"#0b0d10"_s}});
    QCOMPARE(c.overrides().value(u"danger"_s).toString(), u"#9b1c1c"_s);
    QCOMPARE(c.overrides().value(u"focusRing"_s), newLookTokens(true).value(u"focusRing"_s));
    QCOMPARE(c.bg(), u"#0b0d10"_s);
    overrides->setTokens({}, {});
    c.setDark(false);
    QCOMPARE(c.bg(), u"#fbfcfd"_s);
    QCOMPARE(c.overrides().value(u"focusRing"_s).toString(), u"#2f6fd0"_s);
    c.setNewLook(false);
    c.setDark(true);
    QCOMPARE(c.map(), before);
    QVERIFY(c.overrides().isEmpty());
}

QTEST_GUILESS_MAIN(TestThemePalette)
#include "tst_themepalette.moc"
