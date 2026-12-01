// Atrament's font collection: faces read from Brulion's bundled fonts, CSS matching, fallback,
// metrics and malformed font data.
#include "text/fonts.h"

#include "textfixtures.h"

#include <QtTest>
#include <QTemporaryDir>

#include <hb.h>

#include <random>

using namespace brulion::atrament;
using namespace Qt::StringLiterals;
using textfixtures::BundledFonts;
using textfixtures::qs;

Q_DECLARE_METATYPE(brulion::atrament::FontStyle)

namespace {

// What happens to a collection of Inter Regular with Brulion Emoji as its fallback.
enum class Change {
    NewFont,
    NewFontData,
    SameBytes,
    SameFontCopied,
    SameFontByPath,
    NewAndSame,
    SameSize,
    Malformed,
    MissingFile,
    Nothing,
    NewFallbacks,
    SameFallbacks,
};

} // namespace

Q_DECLARE_METATYPE(Change)

class TestAtramentTextFonts : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void faceInfo_data();
    void faceInfo();
    void matching_data();
    void matching();
    void matchingAgain();
    void unknownFamily();
    void fallback();
    void fallbackWithoutFamilies();
    void otherFallbacksAnswerAnew();
    void generation_data();
    void generation();
    void addFontsFindsTheNewGlyph();
    void addFontsTwiceGivesTheSameFaces();
    void metrics();
    void invalidFaces();
    void malformedData_data();
    void malformedData();
    void missingFile();
    void fontFilesInAFolder();
    void fontFilesInAFolderInNameOrder();
};

void TestAtramentTextFonts::faceInfo_data()
{
    QTest::addColumn<QString>("file");
    QTest::addColumn<QString>("family");
    QTest::addColumn<QString>("postscript");
    QTest::addColumn<int>("weight");
    QTest::addColumn<FontStyle>("style");
    QTest::addColumn<bool>("monospace");
    QTest::newRow("Inter Regular") << u"ui/BrulionInter-Regular.ttf"_s << u"Brulion Inter"_s
                                   << u"BrulionInter-Regular"_s << 400 << FontStyle::Normal << false;
    QTest::newRow("Inter Medium") << u"ui/BrulionInter-Medium.ttf"_s << u"Brulion Inter"_s << u"BrulionInter-Medium"_s
                                  << 500 << FontStyle::Normal << false;
    QTest::newRow("Inter SemiBold") << u"ui/BrulionInter-SemiBold.ttf"_s << u"Brulion Inter"_s
                                    << u"BrulionInter-SemiBold"_s << 600 << FontStyle::Normal << false;
    QTest::newRow("Inter Bold") << u"ui/BrulionInter-Bold.ttf"_s << u"Brulion Inter"_s << u"BrulionInter-Bold"_s << 700
                                << FontStyle::Normal << false;
    QTest::newRow("Inter Italic") << u"ui/BrulionInter-Italic.ttf"_s << u"Brulion Inter"_s << u"BrulionInter-Italic"_s
                                  << 400 << FontStyle::Italic << false;
    QTest::newRow("Inter Bold Italic") << u"ui/BrulionInter-BoldItalic.ttf"_s << u"Brulion Inter"_s
                                       << u"BrulionInter-BoldItalic"_s << 700 << FontStyle::Italic << false;
    QTest::newRow("Literata Italic") << u"ui/BrulionLiterata-Italic.ttf"_s << u"Brulion Literata"_s
                                     << u"BrulionLiterata-Italic"_s << 400 << FontStyle::Italic << false;
    QTest::newRow("Literata Bold") << u"ui/BrulionLiterata-Bold.ttf"_s << u"Brulion Literata"_s
                                   << u"BrulionLiterata-Bold"_s << 700 << FontStyle::Normal << false;
    QTest::newRow("JetBrains Mono") << u"ui/BrulionJetBrainsMono-Regular.ttf"_s << u"Brulion JetBrains Mono"_s
                                    << u"BrulionJetBrainsMono-Regular"_s << 400 << FontStyle::Normal << true;
    QTest::newRow("JetBrains Mono Bold") << u"ui/BrulionJetBrainsMono-Bold.ttf"_s << u"Brulion JetBrains Mono"_s
                                         << u"BrulionJetBrainsMono-Bold"_s << 700 << FontStyle::Normal << true;
    // Not post.isFixedPitch, though its glyphs are all as wide.
    QTest::newRow("Emoji") << u"BrulionEmoji.ttf"_s << u"Brulion Emoji"_s << u"BrulionEmoji-Regular"_s << 400
                           << FontStyle::Normal << false;
    QTest::newRow("Math (CFF)") << u"BrulionMath.otf"_s << u"Brulion Math"_s << u"BrulionMath-Regular"_s << 400
                                << FontStyle::Normal << false;
}

void TestAtramentTextFonts::faceInfo()
{
    QFETCH(QString, file);
    QFETCH(QString, family);
    QFETCH(QString, postscript);
    QFETCH(int, weight);
    QFETCH(FontStyle, style);
    QFETCH(bool, monospace);
    FontCollection fonts;
    const std::vector<FaceId> faces = fonts.addFontFile(textfixtures::fontPath(file.toStdString()));
    QCOMPARE(faces.size(), std::size_t(1));
    QCOMPARE(fonts.faceCount(), std::size_t(1));
    const FaceInfo &info = fonts.faceInfo(faces[0]);
    QCOMPARE(qs(info.family), family);
    if (!qs(info.postscriptName).isEmpty() || !postscript.isEmpty())
        QCOMPARE(qs(info.postscriptName), postscript);
    QCOMPARE(int(info.weight.value), weight);
    QCOMPARE(info.style, style);
    QCOMPARE(info.monospace, monospace);
    QVERIFY(fonts.hbFont(faces[0]));
    QVERIFY(fonts.hbFace(faces[0]));
    QVERIFY(fonts.unitsPerEm(faces[0]) >= 16);
}

void TestAtramentTextFonts::matching_data()
{
    QTest::addColumn<QString>("family");
    QTest::addColumn<int>("weight");
    QTest::addColumn<FontStyle>("style");
    QTest::addColumn<QString>("postscript");
    const QString inter = u"Brulion Inter"_s;
    QTest::newRow("regular") << inter << 400 << FontStyle::Normal << u"BrulionInter-Regular"_s;
    QTest::newRow("case-insensitive") << u"bRULION inter"_s << 400 << FontStyle::Normal << u"BrulionInter-Regular"_s;
    QTest::newRow("bold") << inter << 700 << FontStyle::Normal << u"BrulionInter-Bold"_s;
    QTest::newRow("650: heavier first above 500") << inter << 650 << FontStyle::Normal << u"BrulionInter-Bold"_s;
    QTest::newRow("550") << inter << 550 << FontStyle::Normal << u"BrulionInter-SemiBold"_s;
    QTest::newRow("450: up to 500 first") << inter << 450 << FontStyle::Normal << u"BrulionInter-Medium"_s;
    QTest::newRow("300: lighter first, then heavier") << inter << 300 << FontStyle::Normal << u"BrulionInter-Regular"_s;
    QTest::newRow("900: nothing heavier") << inter << 900 << FontStyle::Normal << u"BrulionInter-Bold"_s;
    QTest::newRow("100") << inter << 100 << FontStyle::Normal << u"BrulionInter-Regular"_s;
    QTest::newRow("italic") << inter << 400 << FontStyle::Italic << u"BrulionInter-Italic"_s;
    QTest::newRow("bold italic") << inter << 700 << FontStyle::Italic << u"BrulionInter-BoldItalic"_s;
    QTest::newRow("italic before weight (500)") << inter << 500 << FontStyle::Italic << u"BrulionInter-Italic"_s;
    QTest::newRow("italic before weight (600)") << inter << 600 << FontStyle::Italic << u"BrulionInter-BoldItalic"_s;
    QTest::newRow("Literata 500: lighter when no heavier ≤ 500")
            << u"Brulion Literata"_s << 500 << FontStyle::Normal << u"BrulionLiterata-Regular"_s;
    QTest::newRow("Literata 600 italic") << u"Brulion Literata"_s << 600 << FontStyle::Italic
                                         << u"BrulionLiterata-BoldItalic"_s;
    QTest::newRow("mono without italic") << u"Brulion JetBrains Mono"_s << 700 << FontStyle::Italic
                                         << u"BrulionJetBrainsMono-Bold"_s;
}

void TestAtramentTextFonts::matching()
{
    QFETCH(QString, family);
    QFETCH(int, weight);
    QFETCH(FontStyle, style);
    QFETCH(QString, postscript);
    BundledFonts b;
    QVERIFY(b.allLoaded());
    const FaceId face = b.fonts->match(textfixtures::u16(family), FontWeight{std::uint16_t(weight)}, style);
    QVERIFY(face != kNoFace);
    QCOMPARE(qs(b.fonts->faceInfo(face).postscriptName), postscript);
}

// One collection asked again (in another case, after a face was added): the same answers as asked
// once, a new face counted as soon as it is there.
void TestAtramentTextFonts::matchingAgain()
{
    FontCollection fonts;
    const FaceId regular = textfixtures::loadFace(fonts, "ui/BrulionInter-Regular.ttf");
    QVERIFY(regular != kNoFace);
    QCOMPARE(fonts.match(u"Brulion Inter", FontWeight{700}), regular);
    QCOMPARE(fonts.match(u"bRULION iNTER", FontWeight{700}), regular);
    QCOMPARE(fonts.match(u"Brulion Interx", FontWeight{700}), kNoFace);
    QCOMPARE(fonts.match(u"Brulion Inte", FontWeight{700}), kNoFace);
    const FaceId bold = textfixtures::loadFace(fonts, "ui/BrulionInter-Bold.ttf");
    QVERIFY(bold != kNoFace);
    QCOMPARE(fonts.match(u"BRULION INTER", FontWeight{700}), bold);
    QCOMPARE(fonts.match(u"Brulion Inter", FontWeight{400}), regular);
    QCOMPARE(fonts.match(u"Brulion Inter", FontWeight{700}, FontStyle::Italic), bold);
}

void TestAtramentTextFonts::unknownFamily()
{
    BundledFonts b;
    QCOMPARE(b.fonts->match(u"Comic Sans"), kNoFace);
    QCOMPARE(b.fonts->match(u""), kNoFace);
    QCOMPARE(b.fonts->match(u"Brulion"), kNoFace);
    FontCollection empty;
    QCOMPARE(empty.match(u"Brulion Inter"), kNoFace);
}

void TestAtramentTextFonts::fallback()
{
    BundledFonts b;
    FontCollection &fonts = *b.fonts;
    QCOMPARE(fonts.faceFor(U'a', b.interRegular), b.interRegular);
    QCOMPARE(fonts.faceFor(U'ż', b.interRegular), b.interRegular);
    QCOMPARE(fonts.faceFor(U'Ź', b.literataItalic), b.literataItalic);
    QVERIFY(!fonts.hasGlyph(b.interRegular, 0x1F44D));
    QCOMPARE(fonts.faceFor(0x1F44D, b.interRegular), b.emoji); // 👍
    QCOMPARE(fonts.faceFor(0x1F44D, b.interRegular), b.emoji); // cached
    QCOMPARE(fonts.faceFor(0x1F3FD, b.interBold), b.emoji);    // skin tone
    QVERIFY(!fonts.hasGlyph(b.interRegular, 0x2A06));
    QCOMPARE(fonts.faceFor(0x2A06, b.interRegular), b.math);     // ⨆
    QCOMPARE(fonts.faceFor(0x1D49C, b.literataRegular), b.math); // 𝒜
    QCOMPARE(fonts.faceFor(0x1F44D, kNoFace), b.emoji);
    QCOMPARE(fonts.faceFor(U'a', kNoFace), b.interRegular);     // any face that has it: the first
    QCOMPARE(fonts.faceFor(0x10FFFD, b.interRegular), kNoFace); // nobody has it
    QCOMPARE(fonts.faceFor(0xD800, b.interRegular), kNoFace);
    QVERIFY(fonts.hasGlyph(b.emoji, 0x1F44D));
    QVERIFY(!fonts.hasGlyph(kNoFace, U'a'));
    // A fallback family loaded later: the cache is dropped.
    FontCollection late;
    const FaceId inter = textfixtures::loadFace(late, "ui/BrulionInter-Regular.ttf");
    late.setFallbackFamilies({u"Brulion Emoji"});
    QCOMPARE(late.faceFor(0x1F44D, inter), kNoFace);
    const FaceId emoji = textfixtures::loadFace(late, "BrulionEmoji.ttf");
    QCOMPARE(late.faceFor(0x1F44D, inter), emoji);
}

void TestAtramentTextFonts::fallbackWithoutFamilies()
{
    FontCollection fonts;
    const FaceId math = textfixtures::loadFace(fonts, "BrulionMath.otf");
    const FaceId inter = textfixtures::loadFace(fonts, "ui/BrulionInter-Regular.ttf");
    const FaceId emoji = textfixtures::loadFace(fonts, "BrulionEmoji.ttf");
    // No fallback families: any face with the glyph, in the order they were added.
    QCOMPARE(fonts.faceFor(0x1F600, inter), emoji);
    QCOMPARE(fonts.faceFor(0x2A06, inter), math);
    // The fallback families come before the others.
    fonts.setFallbackFamilies({u"Brulion Inter"});
    QCOMPARE(fonts.faceFor(0x2A06, math), math);
    QCOMPARE(fonts.faceFor(U'ł', math), inter);
}

// A character asked for again after the fallback families changed: the new order answers, not
// the cached answer of the old one.
void TestAtramentTextFonts::otherFallbacksAnswerAnew()
{
    FontCollection fonts;
    const FaceId emoji = textfixtures::loadFace(fonts, "BrulionEmoji.ttf");
    const FaceId literata = textfixtures::loadFace(fonts, "ui/BrulionLiterata-Regular.ttf");
    const FaceId inter = textfixtures::loadFace(fonts, "ui/BrulionInter-Regular.ttf");
    QVERIFY(!fonts.hasGlyph(emoji, U'ł'));
    fonts.setFallbackFamilies({u"Brulion Literata"});
    QCOMPARE(fonts.faceFor(U'ł', emoji), literata);
    fonts.setFallbackFamilies({u"Brulion Inter", u"Brulion Literata"});
    QCOMPARE(fonts.faceFor(U'ł', emoji), inter);
}

// generation(): what may change which face draws a text counts once; what changes nothing — the
// same font again, in any buffer or by its path, bytes that are no font, a missing file — does not.
void TestAtramentTextFonts::generation_data()
{
    QTest::addColumn<Change>("change");
    QTest::addColumn<int>("generations");
    QTest::addColumn<int>("faces");
    QTest::newRow("a new font") << Change::NewFont << 1 << 1;
    QTest::newRow("a new font by addFontData") << Change::NewFontData << 1 << 1;
    QTest::newRow("the same bytes again") << Change::SameBytes << 0 << 0;
    QTest::newRow("the same font in another buffer") << Change::SameFontCopied << 0 << 0;
    QTest::newRow("the same font by its path") << Change::SameFontByPath << 0 << 0;
    QTest::newRow("a new font and the same one, at once") << Change::NewAndSame << 1 << 1;
    QTest::newRow("another font of the same size") << Change::SameSize << 1 << 1;
    QTest::newRow("bytes that are no font") << Change::Malformed << 0 << 0;
    QTest::newRow("a missing file") << Change::MissingFile << 0 << 0;
    QTest::newRow("nothing") << Change::Nothing << 0 << 0;
    QTest::newRow("other fallback families") << Change::NewFallbacks << 1 << 0;
    QTest::newRow("the same fallback families") << Change::SameFallbacks << 0 << 0;
}

void TestAtramentTextFonts::generation()
{
    QFETCH(Change, change);
    QFETCH(int, generations);
    QFETCH(int, faces);
    FontCollection fonts;
    QCOMPARE(fonts.generation(), std::uint64_t(0));
    const FontBytes inter = textfixtures::readFont("ui/BrulionInter-Regular.ttf");
    QCOMPARE(fonts.addFonts(std::vector<FontSource>{inter}).size(), std::size_t(1));
    fonts.setFallbackFamilies({u"Brulion Emoji"});
    const std::uint64_t before = fonts.generation();
    QCOMPARE(before, std::uint64_t(2));
    const std::size_t facesBefore = fonts.faceCount();
    const FontBytes emoji = textfixtures::readFont("BrulionEmoji.ttf");
    switch (change) {
    case Change::NewFont: fonts.addFonts(std::vector<FontSource>{emoji}); break;
    case Change::NewFontData: fonts.addFontData(emoji); break;
    case Change::SameBytes: fonts.addFonts(std::vector<FontSource>{inter}); break;
    case Change::SameFontCopied:
        fonts.addFonts(std::vector<FontSource>{std::make_shared<const std::vector<std::uint8_t>>(*inter)});
        break;
    case Change::SameFontByPath:
        fonts.addFonts(std::vector<FontSource>{FontFile{textfixtures::fontPath("ui/BrulionInter-Regular.ttf")}});
        break;
    case Change::NewAndSame: fonts.addFonts(std::vector<FontSource>{emoji, inter, emoji}); break;
    case Change::SameSize: {
        // Inter with its last byte changed: another file of the same size, never given Inter's face.
        auto other = std::make_shared<std::vector<std::uint8_t>>(*inter);
        other->back() ^= 0x01;
        QVERIFY(fonts.addFonts(std::vector<FontSource>{FontBytes(other)}) != std::vector<FaceId>{0});
        break;
    }
    case Change::Malformed:
        fonts.addFonts(std::vector<FontSource>{std::make_shared<const std::vector<std::uint8_t>>(100, 0x42)});
        break;
    case Change::MissingFile: fonts.addFonts(std::vector<FontSource>{FontFile{"/nonexistent/źdźbło.ttf"}}); break;
    case Change::Nothing: fonts.addFonts({}); break;
    case Change::NewFallbacks: fonts.setFallbackFamilies({u"Brulion Emoji", u"Brulion Math"}); break;
    case Change::SameFallbacks: fonts.setFallbackFamilies({u"Brulion Emoji"}); break;
    }
    QCOMPARE(int(fonts.generation() - before), generations);
    QCOMPARE(int(fonts.faceCount() - facesBefore), faces);
}

// A character no face had: drawn by the font added later, from the next question on.
void TestAtramentTextFonts::addFontsFindsTheNewGlyph()
{
    FontCollection fonts;
    const std::vector<FaceId> inter =
            fonts.addFonts(std::vector<FontSource>{FontFile{textfixtures::fontPath("ui/BrulionInter-Regular.ttf")}});
    QCOMPARE(inter.size(), std::size_t(1));
    fonts.setFallbackFamilies({u"Brulion Emoji"});
    QCOMPARE(fonts.faceFor(0x1F600, inter.front()), kNoFace); // 😀
    const auto glyphOf = [&](FaceId face, char32_t c) {
        hb_codepoint_t glyph = 0;
        return hb_font_get_nominal_glyph(fonts.hbFont(face), c, &glyph) ? glyph : 0;
    };
    const hb_codepoint_t zet = glyphOf(inter.front(), U'ż');
    QVERIFY(zet != 0);
    const std::vector<FaceId> emoji =
            fonts.addFonts(std::vector<FontSource>{textfixtures::readFont("BrulionEmoji.ttf")});
    QCOMPARE(emoji.size(), std::size_t(1));
    QCOMPARE(fonts.faceInfo(emoji.front()).family, std::u16string(u"Brulion Emoji"));
    QCOMPARE(fonts.faceFor(0x1F600, inter.front()), emoji.front());
    QCOMPARE(fonts.faceFor(U'ż', inter.front()), inter.front());
    // The first face is the same face after: its id, its family, its glyphs.
    QCOMPARE(fonts.faceInfo(inter.front()).family, std::u16string(u"Brulion Inter"));
    QCOMPARE(glyphOf(inter.front(), U'ż'), zet);
}

// A font added again gives the faces it gave the first time, whichever way it comes.
void TestAtramentTextFonts::addFontsTwiceGivesTheSameFaces()
{
    FontCollection fonts;
    const FontBytes emoji = textfixtures::readFont("BrulionEmoji.ttf");
    const std::vector<FaceId> first = fonts.addFonts(std::vector<FontSource>{emoji});
    QCOMPARE(first.size(), std::size_t(1));
    QCOMPARE(fonts.addFonts(std::vector<FontSource>{emoji}), first);
    QCOMPARE(fonts.addFontData(std::make_shared<const std::vector<std::uint8_t>>(*emoji)), first);
    QCOMPARE(fonts.addFontFile(textfixtures::fontPath("BrulionEmoji.ttf")), first);
    QCOMPARE(fonts.faceCount(), std::size_t(1));
    // Two sources at once: the faces of each, in their order.
    const FontBytes math = textfixtures::readFont("BrulionMath.otf");
    const std::vector<FaceId> both = fonts.addFonts(std::vector<FontSource>{math, emoji});
    QCOMPARE(both, (std::vector<FaceId>{1, first.front()}));
}

void TestAtramentTextFonts::metrics()
{
    BundledFonts b;
    const FontCollection &fonts = *b.fonts;
    QCOMPARE(fonts.unitsPerEm(b.interRegular), 2048);
    const FontMetrics inter = fonts.metrics(b.interRegular);
    QCOMPARE(inter.ascent, 1984.0f / 2048);
    QCOMPARE(inter.descent, 494.0f / 2048);
    QCOMPARE(inter.lineGap, 0.0f);
    // post.underlinePosition −348, underlineThickness 140; OS/2 yStrikeoutPosition 671, size 140.
    QCOMPARE(inter.underlinePosition, 348.0f / 2048);
    QCOMPARE(inter.underlineThickness, 140.0f / 2048);
    QCOMPARE(inter.strikeoutPosition, 671.0f / 2048);
    QCOMPARE(inter.strikeoutThickness, 140.0f / 2048);
    QCOMPARE(inter.xHeight, 1118.0f / 2048);
    QCOMPARE(inter.capHeight, 1490.0f / 2048);
    // Brulion Emoji's post table puts the underline 1244 units above the baseline: replaced.
    const FontMetrics emoji = fonts.metrics(b.emoji);
    QCOMPARE(emoji.underlinePosition, emoji.descent / 2);
    QCOMPARE(fonts.metrics(b.literataRegular).underlinePosition, 100.0f / float(fonts.unitsPerEm(b.literataRegular)));
    for (FaceId face = 0; face < fonts.faceCount(); ++face) {
        const FontMetrics m = fonts.metrics(face);
        const QByteArray name = qs(fonts.faceInfo(face).postscriptName).toUtf8();
        QVERIFY2(m.ascent > 0.5f && m.ascent < 2, name.constData());
        QVERIFY2(m.descent > 0 && m.descent < 1, name.constData());
        QVERIFY2(m.lineGap >= 0, name.constData());
        QVERIFY2(m.underlinePosition > 0, name.constData());
        QVERIFY2(m.underlineThickness > 0, name.constData());
        QVERIFY2(m.strikeoutPosition > 0, name.constData());
        QVERIFY2(m.capHeight > 0 && m.capHeight <= m.ascent, name.constData());
    }
}

void TestAtramentTextFonts::invalidFaces()
{
    BundledFonts b;
    const FontCollection &fonts = *b.fonts;
    QVERIFY(fonts.faceInfo(kNoFace).family.empty());
    QCOMPARE(int(fonts.faceInfo(999).weight.value), 400);
    QCOMPARE(fonts.metrics(kNoFace).ascent, 0.0f);
    QCOMPARE(fonts.unitsPerEm(kNoFace), 0);
    QVERIFY(!fonts.hbFont(kNoFace));
    QVERIFY(!fonts.hbFace(12345));
    QCOMPARE(fonts.faceFor(U'a', 12345), b.interRegular);
}

void TestAtramentTextFonts::malformedData_data()
{
    QTest::addColumn<QByteArray>("bytes");
    QFile inter(QString::fromStdString(textfixtures::fontPath("ui/BrulionInter-Regular.ttf")));
    QVERIFY(inter.open(QIODevice::ReadOnly));
    const QByteArray font = inter.readAll();
    QByteArray garbage(4096, '\0');
    std::mt19937 random(42);
    for (char &c : garbage)
        c = char(random() & 0xFF);
    QTest::newRow("random bytes") << garbage;
    QTest::newRow("one byte") << QByteArray(1, 'x');
    QTest::newRow("text") << QByteArray("Zażółć gęślą jaźń");
    QTest::newRow("truncated font") << font.left(100);
    QTest::newRow("header only") << font.left(12);
    QTest::newRow("TrueType tag and garbage") << (QByteArray("\x00\x01\x00\x00", 4) + garbage);
    QTest::newRow("OTTO and garbage") << (QByteArray("OTTO") + garbage);
    QTest::newRow("collection tag and garbage") << (QByteArray("ttcf\x00\x02\x00\x00\x00\x00\x00\x09", 12) + garbage);
    QByteArray scrambled = font;
    for (qsizetype i = 200; i < scrambled.size(); i += 7)
        scrambled[i] = char(random() & 0xFF);
    QTest::newRow("scrambled tables") << scrambled;
}

void TestAtramentTextFonts::malformedData()
{
    QFETCH(QByteArray, bytes);
    FontCollection fonts;
    auto data = std::make_shared<std::vector<std::uint8_t>>(bytes.begin(), bytes.end());
    const std::vector<FaceId> faces = fonts.addFontData(data);
    // Scrambled tables may still give a face HarfBuzz can read (it sanitizes every table): then it
    // must be usable without crashing; everything else gives nothing.
    QCOMPARE(fonts.faceCount(), faces.size());
    for (const FaceId face : faces) {
        (void)fonts.faceInfo(face);
        (void)fonts.metrics(face);
        (void)fonts.faceFor(U'a', face);
        hb_buffer_t *buffer = hb_buffer_create();
        hb_buffer_add_utf8(buffer, "Zażółć", -1, 0, -1);
        hb_buffer_guess_segment_properties(buffer);
        hb_shape(fonts.hbFont(face), buffer, nullptr, 0);
        hb_buffer_destroy(buffer);
    }
    if (QTest::currentDataTag() != QByteArrayLiteral("scrambled tables"))
        QVERIFY(faces.empty());
    // Rejected bytes change nothing a cache keys on.
    QCOMPARE(fonts.generation(), std::uint64_t(faces.empty() ? 0 : 1));
    QVERIFY(fonts.addFontData(nullptr).empty());
    QVERIFY(fonts.addFontData(std::make_shared<std::vector<std::uint8_t>>()).empty());
}

void TestAtramentTextFonts::missingFile()
{
    FontCollection fonts;
    QVERIFY(fonts.addFontFile("/nonexistent/font.ttf").empty());
    QVERIFY(fonts.addFontFile("").empty());
    QVERIFY(fonts.addFontFile(BRULION_SOURCE_DIR).empty()); // a directory
    QCOMPARE(fonts.faceCount(), std::size_t(0));
}

// A folder's .ttf and .otf files (in a folder with Polish letters), not its other files nor its
// folders' fonts; a missing folder adds nothing.
void TestAtramentTextFonts::fontFilesInAFolder()
{
    QTemporaryDir dir;
    const QString root = dir.filePath(QStringLiteral(u"czcionki źdźbła"));
    QVERIFY(QDir().mkpath(root + QStringLiteral("/ui")));
    QVERIFY(QFile::copy(QString::fromStdString(textfixtures::fontPath("ui/BrulionInter-Regular.ttf")),
                        root + QStringLiteral("/Inter.ttf")));
    QVERIFY(QFile::copy(QString::fromStdString(textfixtures::fontPath("BrulionEmoji.ttf")), root + QStringLiteral("/Emoji.otf")));
    QVERIFY(QFile::copy(QString::fromStdString(textfixtures::fontPath("ui/BrulionInter-Bold.ttf")),
                        root + QStringLiteral("/ui/Bold.ttf")));
    QFile other(root + QStringLiteral("/notatki.txt"));
    QVERIFY(other.open(QIODevice::WriteOnly));
    other.write("nie font");
    other.close();
    QVERIFY(QFile::copy(QString::fromStdString(textfixtures::fontPath("ui/BrulionInter-Bold.ttf")),
                        root + QStringLiteral("/Bold.woff"))); // (not a .ttf / .otf name)
    FontCollection fonts;
    QCOMPARE(fonts.addFontFilesIn(root.toStdString()).size(), std::size_t(2));
    QCOMPARE(fonts.faceCount(), std::size_t(2));
    QVERIFY(fonts.match(u"Brulion Emoji") != kNoFace);
    QCOMPARE(fonts.faceInfo(fonts.match(u"Brulion Inter", FontWeight{700})).weight, FontWeight{400});
    QVERIFY(fonts.addFontFilesIn(root.toStdString() + "/brak").empty());
    QCOMPARE(fonts.faceCount(), std::size_t(2));
}

// Upper-case extensions and font collections (.ttc) count too; the files are added in the order of
// their names, whatever the folder's listing gives — so the faces' ids, and which of two faces of
// one family a match finds, are the same on every file system.
void TestAtramentTextFonts::fontFilesInAFolderInNameOrder()
{
    QTemporaryDir dir;
    const QString regular = QString::fromStdString(textfixtures::fontPath("ui/BrulionInter-Regular.ttf"));
    const QString bold = QString::fromStdString(textfixtures::fontPath("ui/BrulionInter-Bold.ttf"));
    const QString emoji = QString::fromStdString(textfixtures::fontPath("BrulionEmoji.ttf"));
    // Created in another order than their names': c, a, b.
    QVERIFY(QFile::copy(emoji, dir.filePath(QStringLiteral("c-emoji.TTF"))));
    QVERIFY(QFile::copy(regular, dir.filePath(QStringLiteral("a-zwykły.Otf"))));
    QVERIFY(QFile::copy(bold, dir.filePath(QStringLiteral("b-gruby.ttc"))));
    FontCollection fonts;
    const std::vector<FaceId> faces = fonts.addFontFilesIn(dir.path().toStdString());
    QCOMPARE(faces.size(), std::size_t(3));
    QCOMPARE(fonts.faceInfo(faces[0]).weight, FontWeight{400});
    QCOMPARE(fonts.faceInfo(faces[1]).weight, FontWeight{700});
    QCOMPARE(fonts.faceInfo(faces[2]).family, std::u16string(u"Brulion Emoji"));
}

QTEST_GUILESS_MAIN(TestAtramentTextFonts)
#include "tst_atrament_text_fonts.moc"
