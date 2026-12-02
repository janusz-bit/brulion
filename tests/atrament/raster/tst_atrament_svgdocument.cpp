// SVG documents (src/atrament/scene/svgdocument.h; docs/ATRAMENT.md "M5: Qt Quick out", (3)): the
// subset a browser's <img> draws that Atrament draws too — shapes with their own colours and
// opacities, transforms, the document's size and preserveAspectRatio, inline style — drawn by the
// CPU renderer against golden images; everything beyond it (text, gradients, <use>, images,
// filters, CSS, scripts, external references) not supported: the caller shows the file's card.
// Malformed and oversized input. Goldens regenerated with BRULION_ATRAMENT_UPDATE_GOLDENS=1.
#include "raster/raster.h"
#include "scene/atlas.h"
#include "scene/svgdocument.h"
#include "scene/svgreader_p.h"
#include "scene/vectoricon.h"

#include <QDir>
#include <QImage>
#include <QtTest>

#include <cstring>
#include <string>

using namespace brulion::atrament;

namespace {

// The document drawn into a w × h target (white), fitted into it.
RasterTarget draw(const SvgDocument &doc, int w, int h)
{
    Scene scene;
    for (PathPrimitive &p : doc.paint(Rect::fromXYWH(0, 0, float(w), float(h))))
        scene.insert(std::move(p));
    static const Atlas atlas;
    RasterTarget t;
    t.resize(w, h);
    RasterRenderer().render(scene, atlas, t, white());
    return t;
}

QImage toImage(const RasterTarget &t)
{
    QImage image(t.width, t.height, QImage::Format_RGBA8888_Premultiplied);
    for (int y = 0; y < t.height; ++y)
        std::memcpy(image.scanLine(y), &t.pixels[std::size_t(y) * std::size_t(t.width)], std::size_t(t.width) * 4);
    return image;
}

// The frame against tests/atrament/raster/goldens/<name>.png within 2 levels a channel.
void compareGolden(const RasterTarget &t, const char *name)
{
    const QString path =
            QStringLiteral(BRULION_SOURCE_DIR "/tests/atrament/raster/goldens/svg-%1.png").arg(QLatin1String(name));
    const QImage got = toImage(t);
    if (qEnvironmentVariable("BRULION_ATRAMENT_UPDATE_GOLDENS") == QLatin1String("1")) {
        QDir().mkpath(QFileInfo(path).path());
        QVERIFY(got.save(path));
    }
    QImage want(path);
    QVERIFY2(!want.isNull(), qPrintable(path));
    want = want.convertToFormat(QImage::Format_RGBA8888_Premultiplied);
    QCOMPARE(want.size(), got.size());
    int worst = 0;
    for (int y = 0; y < got.height(); ++y)
        for (int x = 0; x < got.width() * 4; ++x)
            worst = std::max(worst, std::abs(int(got.constScanLine(y)[x]) - int(want.constScanLine(y)[x])));
    if (worst > 2)
        got.save(QDir::temp().filePath(QStringLiteral("atrament-svg-%1.png").arg(QLatin1String(name))));
    QVERIFY2(worst <= 2, qPrintable(QStringLiteral("%1: %2 levels").arg(QLatin1String(name)).arg(worst)));
}

Pixel at(const RasterTarget &t, int x, int y)
{
    return t.at(x, y);
}

std::shared_ptr<const SvgDocument> doc(const char *svg)
{
    return SvgDocument::parse(svg);
}

std::shared_ptr<const SvgDocument> doc(const std::string &svg)
{
    return SvgDocument::parse(svg);
}

// The primitives of `elements` in a 20 × 20 document drawn at its size.
std::vector<PathPrimitive> painted(const char *elements)
{
    const auto d = doc(std::string("<svg viewBox='0 0 20 20'>") + elements + "</svg>");
    return d->paint(Rect::fromXYWH(0, 0, 20, 20));
}

// The first shape's stroke style.
StrokeStyle styleOf(const char *attributes)
{
    const auto d = doc(std::string("<svg><line x2='5' stroke='black' ") + attributes + "/></svg>");
    return d->shapes().at(0).style;
}

bool near(Point a, Point b)
{
    return std::abs(a.x - b.x) < 1e-4f && std::abs(a.y - b.y) < 1e-4f;
}

} // namespace

class TestAtramentSvgDocument : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void sizeOfTheDocument();
    void coloursOfTheShapes();
    void opacities();
    void transforms();
    void fittedAsPreserveAspectRatioSays();
    void inlineStyle();
    void notSupportedShowsACard_data();
    void notSupportedShowsACard();
    void malformedAndOversized();
    void entitiesDecoded();
    void colourValues_data();
    void colourValues();
    void eachTransformFunction();
    void strokeStyles();
    void onlyWhatIsDrawn();
    void sizeEdgeCases();
    void viewBoxPlacement();
    void sharedReader();
    void basicShapesAsPaths();
    void fillRule_data();
    void fillRule();
    void evenOddGolden();
};

void TestAtramentSvgDocument::sizeOfTheDocument()
{
    QCOMPARE(doc("<svg width='120' height='80'/>")->size(), (Size{120, 80}));
    QCOMPARE(doc("<svg width='120px' height='80px'/>")->size(), (Size{120, 80}));
    QCOMPARE(doc("<svg viewBox='0 0 40 30'/>")->size(), (Size{40, 30}));
    QCOMPARE(doc("<svg width='100' viewBox='0 0 40 20'/>")->size(), (Size{100, 50})); // the other from the ratio
    QCOMPARE(doc("<svg/>")->size(), (Size{300, 150}));                                // an <img>'s default
    QCOMPARE(doc("<svg width='50%' viewBox='0 0 40 30'/>")->size(), (Size{40, 30}));  // relative: the viewBox's
    QCOMPARE(doc("<svg viewBox='5 5 40 30'/>")->viewBox(), Rect::fromXYWH(5, 5, 40, 30));
    QCOMPARE(doc("<svg height='50'/>")->size(), (Size{300, 50})); // no ratio: the default's other side
    QCOMPARE(doc("<svg width='80'/>")->size(), (Size{80, 150}));
    QCOMPARE(doc("<svg height='40' viewBox='0 0 40 20'/>")->size(), (Size{80, 40}));
    QCOMPARE(doc("<svg width='1e2' height='5E1'/>")->size(), (Size{100, 50})); // SVG's exponents
    QCOMPARE(doc("<svg width='1e+02' height='2.5e-1'/>")->size(), (Size{100, 0.25f}));
    const Size fractions = doc("<svg width='0.125' height='+12.75'/>")->size();
    QVERIFY(std::abs(fractions.width - 0.125f) < 1e-6f && std::abs(fractions.height - 12.75f) < 1e-5f);
    QVERIFY(!SvgDocument::parse("<html><body>nie svg</body></html>"));
}

void TestAtramentSvgDocument::coloursOfTheShapes()
{
    const auto d = doc(R"svg(<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 60">
        <rect x="5" y="5" width="40" height="50" fill="#d32f2f"/>
        <circle cx="75" cy="30" r="20" fill="none" stroke="rgb(25, 118, 210)" stroke-width="6"/>
        <path d="M50 10 L60 50 L40 50 Z" fill="green"/>
        <line x1="0" y1="58" x2="100" y2="58" stroke="#fb0" stroke-width="3"/>
    </svg>)svg");
    QVERIFY(d && d->supported());
    const RasterTarget t = draw(*d, 200, 120);
    QCOMPARE(at(t, 40, 60), (Pixel{0xd3, 0x2f, 0x2f, 255})); // inside the red rectangle
    QCOMPARE(at(t, 150, 60), (Pixel{255, 255, 255, 255}));   // the ring's hole: no fill
    QCOMPARE(at(t, 150, 22), (Pixel{25, 118, 210, 255}));    // the ring
    compareGolden(t, "colours");
}

void TestAtramentSvgDocument::opacities()
{
    // fill-opacity on the shape, opacity on its group: multiplied (over white).
    const auto d = doc(R"svg(<svg viewBox="0 0 10 10"><g opacity="0.5">
        <rect width="10" height="10" fill="black" fill-opacity="0.5"/></g></svg>)svg");
    QVERIFY(d && d->supported());
    const RasterTarget t = draw(*d, 10, 10);
    QVERIFY(std::abs(int(at(t, 5, 5).r) - 191) <= 1); // 25 % black over white
    const auto rgba =
            doc(R"svg(<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="rgba(0,0,0,0.5)"/></svg>)svg");
    QVERIFY(std::abs(int(at(draw(*rgba, 10, 10), 5, 5).r) - 128) <= 1);
    const auto hex = doc(R"svg(<svg viewBox="0 0 10 10"><rect width="10" height="10" fill="#00000080"/></svg>)svg");
    QVERIFY(std::abs(int(at(draw(*hex, 10, 10), 5, 5).r) - 127) <= 1);
}

void TestAtramentSvgDocument::transforms()
{
    const auto d = doc(R"svg(<svg viewBox="0 0 100 100">
        <g transform="translate(50 50)">
            <rect x="-10" y="-10" width="20" height="20" fill="#7b1fa2" transform="rotate(45)"/>
            <rect x="20" y="-5" width="10" height="10" fill="#00897b" transform="scale(2, 0.5)"/>
        </g>
        <rect x="10" y="70" width="20" height="20" fill="#f57c00" transform="skewX(20)"/>
        <circle cx="0" cy="0" r="8" fill="#455a64" transform="matrix(1 0 0 1 80 80)"/>
        <rect x="70" y="10" width="20" height="20" fill="none" stroke="#c62828" stroke-width="4"
              transform="translate(80 20) scale(2 1) translate(-80 -20)"/>
    </svg>)svg");
    QVERIFY(d && d->supported());
    const RasterTarget t = draw(*d, 200, 200);
    QCOMPARE(at(t, 100, 100), (Pixel{0x7b, 0x1f, 0xa2, 255})); // the rotated square's centre
    QCOMPARE(at(t, 160, 160), (Pixel{0x45, 0x5a, 0x64, 255})); // the circle moved by the matrix
    compareGolden(t, "transforms");
}

void TestAtramentSvgDocument::fittedAsPreserveAspectRatioSays()
{
    // A 2:1 picture in a square: meet (centred, bands above and below), none (stretched), slice
    // (filling it, cut at the sides), xMinYMin meet (at the top).
    const char *shapes =
            R"svg(<rect width="40" height="20" fill="#1565c0"/><rect x="10" y="5" width="20" height="10" fill="#ffca28"/>)svg";
    const auto with = [&](const char *par) {
        return SvgDocument::parse(std::string("<svg viewBox='0 0 40 20' preserveAspectRatio='") + par + "'>" + shapes
                                  + "</svg>");
    };
    const RasterTarget meet = draw(*with("xMidYMid meet"), 80, 80);
    QCOMPARE(at(meet, 40, 10), (Pixel{255, 255, 255, 255})); // above it
    QCOMPARE(at(meet, 2, 30), (Pixel{0x15, 0x65, 0xc0, 255}));
    const RasterTarget none = draw(*with("none"), 80, 80);
    QCOMPARE(at(none, 40, 2), (Pixel{0x15, 0x65, 0xc0, 255})); // stretched to the top
    const RasterTarget slice = draw(*with("xMidYMid slice"), 80, 80);
    QCOMPARE(at(slice, 40, 40), (Pixel{0xff, 0xca, 0x28, 255})); // the middle, enlarged
    QCOMPARE(at(slice, 2, 2), (Pixel{0x15, 0x65, 0xc0, 255}));
    const RasterTarget top = draw(*with("xMinYMin meet"), 80, 80);
    QCOMPARE(at(top, 40, 2), (Pixel{0x15, 0x65, 0xc0, 255}));
    QCOMPARE(at(top, 40, 70), (Pixel{255, 255, 255, 255}));
    compareGolden(slice, "slice");
}

void TestAtramentSvgDocument::inlineStyle()
{
    // Inkscape writes its presentation as style="…".
    const auto d = doc(R"svg(<svg viewBox="0 0 20 20"><rect width="20" height="20"
        style="fill:#2e7d32;stroke:none;fill-opacity:1"/></svg>)svg");
    QVERIFY(d && d->supported());
    QCOMPARE(at(draw(*d, 20, 20), 10, 10), (Pixel{0x2e, 0x7d, 0x32, 255}));
}

void TestAtramentSvgDocument::notSupportedShowsACard_data()
{
    QTest::addColumn<QString>("svg");
    QTest::addColumn<QString>("why");
    const char *rows[][3] = {
            {"text", "<svg><text x='0' y='10'>Zażółć</text></svg>", "text"},
            {"gradient", "<svg><defs><linearGradient id='g'/></defs><rect width='5' height='5' fill='url(#g)'/></svg>",
             "paint server"},
            {"use", "<svg><defs><circle id='c' r='2'/></defs><use href='#c'/></svg>", "use"},
            {"image", "<svg><image href='zdjęcie.png' width='5' height='5'/></svg>", "external reference"},
            {"filter", "<svg><rect width='5' height='5' filter='url(#blur)'/></svg>", "filter"},
            {"css", "<svg><style>rect { fill: red }</style><rect width='5' height='5'/></svg>", "style"},
            {"script", "<svg><script>alert(1)</script><rect width='5' height='5'/></svg>", "script"},
            {"event handler", "<svg onload='alert(1)'><rect width='5' height='5'/></svg>", "script"},
            {"javascript link", "<svg><a href='JavaScript:alert(1)'><rect width='5' height='5'/></a></svg>", "script"},
            {"external reference",
             "<svg><a href='https://example.com'><rect width='5' height='5'/></a>"
             "<rect width='5' height='5' mask='url(https://example.com/m.svg#m)'/></svg>",
             "external reference"},
            {"href outside", "<svg><rect href='https://example.com/a.svg' width='5' height='5'/></svg>",
             "external reference"},
            {"xlink:href outside", "<svg><rect xlink:href='a.svg' width='5' height='5'/></svg>", "external reference"},
            {"foreignObject", "<svg><foreignObject width='5' height='5'><div>x</div></foreignObject></svg>",
             "foreignObject"},
            {"script in defs", "<svg><defs><script>alert(1)</script></defs></svg>", "script"},
            {"css in defs", "<svg><defs><g><style>rect { fill: red }</style></g></defs></svg>", "style"},
            {"unknown element", "<svg><blink/></svg>", "blink"},
            {"unknown colour", "<svg><rect width='5' height='5' fill='papayawhip-ish'/></svg>", "unknown colour"},
            {"hex not hex", "<svg><rect width='5' height='5' fill='#ggg'/></svg>", "unknown colour"},
            {"rgb of two", "<svg><rect width='5' height='5' fill='rgb(1, 2)'/></svg>", "unknown colour"},
            {"rgb of five", "<svg><rect width='5' height='5' fill='rgba(1, 2, 3, 0.5, 7)'/></svg>", "unknown colour"},
            {"rgb not closed", "<svg><rect width='5' height='5' fill='rgb(10, 20, 30, 1'/></svg>", "unknown colour"},
            {"rgb of words", "<svg><rect width='5' height='5' fill='rgb(red, green, blue)'/></svg>", "unknown colour"},
            {"transform's name", "<svg><rect width='5' height='5' transform='spin(4)'/></svg>", "transform"},
            {"transform's count", "<svg><rect width='5' height='5' transform='rotate(1 2)'/></svg>", "transform"},
            {"transform's words", "<svg><rect width='5' height='5' transform='translate(a)'/></svg>", "transform"},
            {"transform backwards", "<svg><rect width='5' height='5' transform='a)b('/></svg>", "transform"},
            {"fill-rule unknown", "<svg><path d='M0 0h9v9H0z' fill-rule='alternate'/></svg>", "fill-rule"},
            {"hidden", "<svg><rect width='5' height='5' display='none'/></svg>", "display"},
            {"invisible", "<svg><g visibility='hidden'><rect width='5' height='5'/></g></svg>", "visibility"},
            {"dashes negative", "<svg><line x2='5' stroke='red' stroke-dasharray='2 -1'/></svg>", "stroke-dasharray"},
            {"dashes in units", "<svg><line x2='5' stroke='red' stroke-dasharray='2px'/></svg>", "stroke-dasharray"},
            {"nested svg", "<svg><svg x='1'><rect width='5' height='5'/></svg></svg>", "nested svg"},
    };
    for (const auto &[tag, svg, why] : rows)
        QTest::newRow(tag) << QString::fromUtf8(svg) << QString::fromUtf8(why);
}

void TestAtramentSvgDocument::notSupportedShowsACard()
{
    QFETCH(QString, svg);
    const QByteArray utf8 = svg.toUtf8();
    const auto d = SvgDocument::parse(std::string_view(utf8.constData(), std::size_t(utf8.size())));
    QVERIFY(d);
    QVERIFY(!d->supported());
    QFETCH(QString, why); // for the card
    QCOMPARE(QString::fromUtf8(d->unsupported().data(), qsizetype(d->unsupported().size())), why);
}

void TestAtramentSvgDocument::malformedAndOversized()
{
    // Cut off: the shapes before the mistake, no crash.
    const auto cut = doc("<svg viewBox='0 0 10 10'><rect width='10' height='10' fill='red'/><circle r='");
    QVERIFY(cut && cut->supported());
    QCOMPARE(at(draw(*cut, 10, 10), 5, 5), (Pixel{255, 0, 0, 255}));
    // A broken transform or colour stays the card's, never a guess.
    QVERIFY(!doc("<svg><rect width='5' height='5' transform='rotate(4'/></svg>")->supported());
    QVERIFY(!doc("<svg><rect width='5' height='5' fill='#12'/></svg>")->supported());
    // Larger than the bound: nothing.
    QVERIFY(!SvgDocument::parse(std::string(SvgDocument::kMaxSvgBytes + 1, ' ')));
    std::string largest = "<svg/>";
    largest.resize(SvgDocument::kMaxSvgBytes, ' ');
    QVERIFY(SvgDocument::parse(largest)); // at the bound: read
    // More path data than the bound: a part would be a wrong picture.
    std::string many = "<svg viewBox='0 0 10 10'><path fill='red' d='M0 0";
    for (std::size_t i = 0; i <= SvgDocument::kMaxPathCommands / 2; ++i)
        many += " L1 1";
    const auto tooMany = doc(many + "'/><rect width='10' height='10'/></svg>");
    QVERIFY(!tooMany->supported());
    QCOMPARE(tooMany->unsupported(), std::string_view("too many path commands"));
    std::string atTheBound = "<svg><path fill='red' d='M0 0 L1 1";
    atTheBound.resize(atTheBound.size() + 2 * SvgDocument::kMaxPathCommands - std::strlen("M0 0 L1 1"), ' ');
    QVERIFY(doc(atTheBound + "'/></svg>")->supported());
    std::string manyPoints = "<svg><polyline stroke='red' points='"; // points count too
    for (std::size_t i = 0; i <= SvgDocument::kMaxPathCommands; ++i)
        manyPoints += "1,1 ";
    QVERIFY(!doc(manyPoints + "'/></svg>")->supported());
    // Drawn into an empty box: nothing to draw, no crash.
    QVERIFY(doc("<svg viewBox='0 0 10 10'><rect width='10' height='10'/></svg>")->paint({}).empty());
}

// (The shared reader's entities: an attribute's &amp; &lt; &gt; &quot; &apos; decoded, any other
// left as written.)
void TestAtramentSvgDocument::entitiesDecoded()
{
    QCOMPARE(svg::decodeEntities("a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;"),
             std::string("a & b <c> \"d\" 'e'"));
    QCOMPARE(svg::decodeEntities("&unknown; &#38; & end &"), std::string("&unknown; &#38; & end &"));
    QCOMPARE(svg::decodeEntities(""), std::string());
    // In a document: an attribute's value read through them.
    const auto tags = svg::readTags("<svg><a title='Tom &amp; Jerry'/></svg>");
    QCOMPARE(tags.size(), std::size_t(3));
    QCOMPARE(*tags[1].value("title"), std::string("Tom & Jerry"));
}

void TestAtramentSvgDocument::colourValues_data()
{
    QTest::addColumn<QString>("fill");
    QTest::addColumn<int>("r");
    QTest::addColumn<int>("g");
    QTest::addColumn<int>("b");
    QTest::newRow("keyword") << "teal" << 0 << 0x80 << 0x80;
    QTest::newRow("keyword in capitals") << "ORANGE" << 255 << 0xa5 << 0;
    QTest::newRow("hex in capitals") << "#1E88E5" << 0x1e << 0x88 << 0xe5;
    QTest::newRow("short hex") << " #f80 " << 255 << 0x88 << 0;
    QTest::newRow("short hex with alpha") << "#00f8" << 119 << 119 << 255; // 0x88 of blue over white
    QTest::newRow("percentages") << "rgb(100%, 0%, 50%)" << 255 << 0 << 128;
    QTest::newRow("rgba opaque") << "rgba(0 0 255 1)" << 0 << 0 << 255;
    QTest::newRow("out of range") << "rgb(300, -20, 128)" << 255 << 0 << 128;
    QTest::newRow("currentColor") << "currentColor" << 0 << 0 << 0;
    QTest::newRow("none") << "none" << 255 << 255 << 255;
    QTest::newRow("transparent") << "transparent" << 255 << 255 << 255;
}

void TestAtramentSvgDocument::colourValues()
{
    QFETCH(QString, fill);
    QFETCH(int, r);
    QFETCH(int, g);
    QFETCH(int, b);
    const auto d = doc("<svg viewBox='0 0 4 4'><rect width='4' height='4' fill='" + fill.toStdString() + "'/></svg>");
    QVERIFY(d->supported());
    const Pixel p = at(draw(*d, 4, 4), 2, 2);
    QVERIFY2(std::abs(p.r - r) <= 1 && std::abs(p.g - g) <= 1 && std::abs(p.b - b) <= 1,
             qPrintable(QStringLiteral("%1 %2 %3").arg(p.r).arg(p.g).arg(p.b)));
}

// Each transform function, as a point of the shape's own units lands in the viewBox's.
void TestAtramentSvgDocument::eachTransformFunction()
{
    const auto transformOf = [](const char *t) {
        const auto d = doc(std::string("<svg><rect width='1' height='1' transform='") + t + "'/></svg>");
        return d->shapes().at(0).transform;
    };
    QVERIFY(near(transformOf("skewX(45)").apply({0, 10}), {10, 10}));
    QVERIFY(near(transformOf("skewX(45)").apply({10, 0}), {10, 0}));
    QVERIFY(near(transformOf("skewY(45)").apply({10, 0}), {10, 10}));
    QVERIFY(near(transformOf("skewY(45)").apply({0, 10}), {0, 10}));
    QVERIFY(near(transformOf("rotate(90 5 5)").apply({10, 5}), {5, 10})); // about (5, 5)
    QVERIFY(near(transformOf("rotate(90 5 5)").apply({10, 10}), {0, 10}));
    QVERIFY(near(transformOf("rotate(90)").apply({10, 0}), {0, 10}));
    QVERIFY(near(transformOf("translate(3)").apply({1, 1}), {4, 1})); // ty 0
    QVERIFY(near(transformOf("scale(2)").apply({1, 1}), {2, 2}));     // sy = sx
    QVERIFY(near(transformOf(" translate(1, 2) , scale(3) ").apply({1, 1}), {4, 5}));
    // Two general matrices: the shape's, then its group's.
    const auto matrices = doc("<svg><g transform='matrix(2 0 1 3 7 8)'><rect width='1' height='1' "
                              "transform='matrix(1 2 3 4 5 6)'/></g></svg>");
    QVERIFY(near(matrices->shapes().at(0).transform.apply({1, 1}), {37, 44}));
    QVERIFY(near(matrices->shapes().at(0).transform.apply({2, -1}), {21, 26}));
    // A group's transform, then the shape's own.
    const auto nested =
            doc("<svg><g transform='translate(10 0)'><rect width='1' height='1' transform='scale(2)'/></g></svg>");
    QVERIFY(near(nested->shapes().at(0).transform.apply({1, 1}), {12, 2}));
}

void TestAtramentSvgDocument::strokeStyles()
{
    QCOMPARE(styleOf("stroke-linecap='round'").cap, LineCap::Round);
    QCOMPARE(styleOf("stroke-linecap='square'").cap, LineCap::Square);
    QCOMPARE(styleOf("stroke-linecap='butt'").cap, LineCap::Butt);
    QCOMPARE(styleOf("stroke-linejoin='round'").join, LineJoin::Round);
    QCOMPARE(styleOf("stroke-linejoin='bevel'").join, LineJoin::Bevel);
    QCOMPARE(styleOf("stroke-linejoin='miter'").join, LineJoin::Miter);
    QCOMPARE(styleOf("stroke-miterlimit='8'").miterLimit, 8.0f);
    QCOMPARE(styleOf("stroke-miterlimit='0.5'").miterLimit, 1.0f); // SVG's least
    QCOMPARE(styleOf("stroke-width='3'").width, 3.0f);
    QCOMPARE(styleOf("stroke-dasharray='4 2' stroke-dashoffset='1'").dashes, (std::vector<float>{4, 2}));
    QCOMPARE(styleOf("stroke-dashoffset='1'").dashOffset, 1.0f);
    QCOMPARE(styleOf("stroke-dashoffset='bad'").dashOffset, 0.0f);
    QCOMPARE(styleOf("stroke-dasharray='2 0'").dashes, (std::vector<float>{2, 0})); // a zero length is one
    QCOMPARE(styleOf("stroke-dasharray='3'").dashes, (std::vector<float>{3, 3}));   // odd: repeated
    QCOMPARE(styleOf("stroke-dasharray='1 2 3'").dashes, (std::vector<float>{1, 2, 3, 1, 2, 3}));
    QVERIFY(styleOf("stroke-dasharray='none'").dashes.empty());
    QVERIFY(styleOf("stroke-dasharray='4' style='stroke-dasharray: none'").dashes.empty()); // style after
    // A dashed line draws less of itself than a solid one.
    const auto dashed =
            painted("<line x1='0' y1='10' x2='20' y2='10' stroke='black' stroke-width='2' stroke-dasharray='2'/>");
    QCOMPARE(dashed.size(), std::size_t(1));
    QVERIFY(dashed[0].contourEnds.size() > 1);
}

// Only what an <img> shows becomes a shape or a primitive.
void TestAtramentSvgDocument::onlyWhatIsDrawn()
{
    QCOMPARE(painted("<rect width='10' height='10' fill='red'/>").size(), std::size_t(1)); // no stroke
    QCOMPARE(painted("<rect width='10' height='10' fill='red' stroke='blue'/>").size(), std::size_t(2));
    QVERIFY(doc("<svg><rect width='10' height='10' fill='none' stroke='red' stroke-width='0'/></svg>")
                    ->shapes()
                    .empty());
    QVERIFY(doc("<svg><rect width='10' height='10' fill='none' stroke='red' stroke-width='-3'/></svg>")
                    ->shapes()
                    .empty());
    QVERIFY(doc("<svg><path d='' fill='red'/></svg>")->shapes().empty());
    QVERIFY(doc("<svg><polygon fill='red'/></svg>")->shapes().empty());             // no points
    QVERIFY(painted("<path d='M5 5' fill='red'/>").empty());                        // a point: nothing to fill
    QVERIFY(!doc("<svg><line x2='5' stroke='red'/></svg>")->shapes().at(0).filled); // no inside
    // What <defs>, <title> and <desc> hold is not drawn; the rest is.
    const auto d = doc(R"svg(<svg viewBox="0 0 10 10"><title>Mapa</title><desc>Opis</desc><defs/>
        <defs><circle r="5" fill="blue"/><g><circle r="5" fill="blue"></circle></g></defs><metadata><x/></metadata>
        <rect width="10" height="10" fill="red"><title>Kwadrat</title></rect></svg>)svg");
    QVERIFY(d->supported());
    QCOMPARE(d->shapes().size(), std::size_t(1));
    // Inside <defs>, the depth counted: what the <svg> sets still reaches the shapes after it.
    const auto inherited =
            doc("<svg viewBox='0 0 4 4' fill='blue'><defs><g></g></defs><rect width='4' height='4'/></svg>");
    QCOMPARE(at(draw(*inherited, 4, 4), 2, 2), (Pixel{0, 0, 255, 255}));
    // An unreadable opacity is none (1), as a browser ignores it.
    const auto opaque = doc("<svg viewBox='0 0 4 4'><rect width='4' height='4' fill='black' opacity='bad'/></svg>");
    QCOMPARE(at(draw(*opaque, 4, 4), 2, 2), (Pixel{0, 0, 0, 255}));
}

void TestAtramentSvgDocument::sizeEdgeCases()
{
    // An empty size draws nothing; a negative one is no size.
    const auto empty = doc("<svg width='0' height='0'><rect width='5' height='5'/></svg>");
    QCOMPARE(empty->size(), (Size{0, 0}));
    QVERIFY(empty->paint(Rect::fromXYWH(0, 0, 10, 10)).empty());
    QCOMPARE(doc("<svg width='-5' height='10' viewBox='0 0 20 10'/>")->size(), (Size{20, 10}));
    // A viewBox without a size, or unreadable, is none: 300 × 150 user units.
    QCOMPARE(doc("<svg viewBox='0 0 0 10'/>")->size(), (Size{300, 150}));
    QCOMPARE(doc("<svg viewBox='0 0 10 0'/>")->size(), (Size{300, 150}));
    QCOMPARE(doc("<svg viewBox='0 0 10'/>")->viewBox(), Rect::fromXYWH(0, 0, 300, 150));
    QCOMPARE(doc("<svg viewBox='0 0 1 1'/>")->size(), (Size{1, 1}));
    const auto unreadable =
            doc("<svg width='10' height='10' viewBox='oops'><rect width='5' height='5' fill='red'/></svg>");
    QCOMPARE(unreadable->viewBox(), Rect::fromXYWH(0, 0, 10, 10));
    const RasterTarget t = draw(*unreadable, 10, 10);
    QCOMPARE(at(t, 2, 2), (Pixel{255, 0, 0, 255}));
    QCOMPARE(at(t, 7, 7), (Pixel{255, 255, 255, 255}));
}

// A viewBox not at the origin: its top-left at the box's.
void TestAtramentSvgDocument::viewBoxPlacement()
{
    const auto d = doc("<svg viewBox='10 10 20 20'><rect x='10' y='10' width='10' height='10' fill='red'/></svg>");
    const RasterTarget t = draw(*d, 40, 40);
    QCOMPARE(at(t, 4, 4), (Pixel{255, 0, 0, 255}));
    QCOMPARE(at(t, 30, 30), (Pixel{255, 255, 255, 255}));
}

// The XML subset of the reader icons share: declarations, comments, spaces around '=', and where
// malformed input stops it.
void TestAtramentSvgDocument::sharedReader()
{
    const auto d = doc(R"svg(<?xml version="1.0" encoding="UTF-8"?>
        <!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
        <!-- Zażółć --><svg viewBox="0 0 10 10"><!--> <rect width='1' height='1'/> -->
        <rect width = "10"
              height='10' fill="red"/></svg>)svg");
    QVERIFY(d && d->supported());
    QCOMPARE(d->shapes().size(), std::size_t(1));
    QCOMPARE(d->shapes()[0].path.bounds(), Rect::fromXYWH(0, 0, 10, 10));
    // A comment never ended: the rest is not read.
    QCOMPARE(doc("<svg><!----><rect width='1' height='1'/></svg>")->shapes().size(), std::size_t(1)); // empty
    QCOMPARE(doc("<svg><rect width='1' height='1'/><!-- nigdy <rect width='2' height='2'/>")->shapes().size(),
             std::size_t(1));
    QCOMPARE(doc("<svg><rect width='1' height='1'/><!DOCTYPE <rect width='2' height='2'/>")->shapes().size(),
             std::size_t(1));
    // Malformed tags stop the reading: no name, an unquoted value, a key alone, an end missing.
    QVERIFY(!doc("< svg/>"));
    QVERIFY(doc("<svg><rect width=10 height='10'/><rect width='2' height='2'/></svg>")->shapes().empty());
    QVERIFY(doc("<svg><rect hidden width='2' height='2'/></svg>")->shapes().empty());
    QVERIFY(doc("<svg><rect width='2' height='2'")->shapes().empty());
    QVERIFY(doc("<svg><rect width='2' height='2' /")->shapes().empty());
    QVERIFY(doc("<svg/><")->supported());
    // An icon without a readable size: 24 on that side.
    QCOMPARE(VectorIcon::parseSvg("<svg width='0' height='16'><path d='M0 0h1v1z'/></svg>")->viewBox(),
             Rect::fromXYWH(0, 0, 24, 16));
    QCOMPARE(VectorIcon::parseSvg("<svg width='0.5' height='1'><path d='M0 0h1v1z'/></svg>")->viewBox(),
             Rect::fromXYWH(0, 0, 0.5f, 1));
}

// Each basic shape as the path it is.
void TestAtramentSvgDocument::basicShapesAsPaths()
{
    const auto same = [](const char *shape, const char *path) {
        const auto a = painted(shape), b = painted(path);
        if (a.empty() || a != b)
            qWarning() << shape << "≠" << path;
        return !a.empty() && a == b;
    };
    QVERIFY(same("<polygon points='2,2 18,2 18,18' fill='red'/>", "<path d='M2 2 L18 2 L18 18 Z' fill='red'/>"));
    QVERIFY(same("<polyline points='2,2 18,2 18,18' fill='none' stroke='red' stroke-width='2'/>",
                 "<path d='M2 2 L18 2 L18 18' fill='none' stroke='red' stroke-width='2'/>"));
    QVERIFY(same("<polyline points='2,2 18,2 18' fill='none' stroke='red'/>", // an odd number: the last left out
                 "<path d='M2 2 L18 2' fill='none' stroke='red'/>"));
    QVERIFY(same("<rect width='20' height='10' rx='3' fill='red'/>",
                 "<rect width='20' height='10' rx='3' ry='3' fill='red'/>"));
    QVERIFY(same("<rect width='20' height='10' ry='3' fill='red'/>",
                 "<rect width='20' height='10' rx='3' ry='3' fill='red'/>"));
    QVERIFY(same("<rect width='20' height='10' rx='0.5' fill='red'/>",
                 "<rect width='20' height='10' rx='0.5' ry='0.5' fill='red'/>"));
    QVERIFY(same("<rect width='20' height='10' rx='3' ry='0' fill='red'/>",
                 "<rect width='20' height='10' fill='red'/>"));
    QVERIFY(doc("<svg><polygon points='' fill='red'/></svg>")->shapes().empty());
    // A long polyline (a GPS track): every point, none left out.
    std::string track = "<polyline fill='none' stroke='red' points='";
    for (int i = 0; i < 30000; ++i)
        track += i == 29999 ? "19,19" : "1,1 ";
    const auto drawn = painted((track + "'/>").c_str());
    QCOMPARE(drawn.size(), std::size_t(1));
    QVERIFY(drawn[0].bounds.right() > 19);
    QVERIFY(same("<ellipse cx='10' cy='10' rx='4' ry='4' fill='red'/>", "<circle cx='10' cy='10' r='4' fill='red'/>"));
}

void TestAtramentSvgDocument::fillRule_data()
{
    // A 20 × 20 square with a square inside it wound the same way: under even-odd its middle is a
    // hole, under non-zero (SVG's initial value) filled. The rule as an attribute, in style, or
    // inherited from a group; a stroke is always filled non-zero (its outline is one winding).
    QTest::addColumn<QString>("svg");
    QTest::addColumn<FillRule>("rule");
    const char *rows[][2] = {
            {"initial", "<path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black'/>"},
            {"nonzero", "<path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black' fill-rule='nonzero'/>"},
            {"evenodd", "<path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black' fill-rule='evenodd'/>"},
            {"in style", "<path d='M0 0h20v20H0z M5 5h10v10H5z' style='fill: black; fill-rule: evenodd'/>"},
            {"inherited", "<g fill-rule='evenodd'><path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black'/></g>"},
            {"inherited, then nonzero",
             "<g fill-rule='evenodd'><path d='M0 0h20v20H0z M5 5h10v10H5z' fill='black' fill-rule='nonzero'/></g>"},
    };
    for (const auto &[tag, elements] : rows)
        QTest::newRow(tag) << QString::fromUtf8(elements)
                           << (std::string_view(tag) == "initial" || std::string_view(tag) == "nonzero"
                                               || std::string_view(tag) == "inherited, then nonzero"
                                       ? FillRule::NonZero
                                       : FillRule::EvenOdd);
}

void TestAtramentSvgDocument::fillRule()
{
    QFETCH(QString, svg);
    QFETCH(FillRule, rule);
    const auto d = doc("<svg viewBox='0 0 20 20'>" + svg.toStdString() + "</svg>");
    QVERIFY(d->supported());
    const std::vector<PathPrimitive> p = d->paint(Rect::fromXYWH(0, 0, 20, 20));
    QCOMPARE(p.size(), std::size_t(1));
    QCOMPARE(p[0].fillRule, rule);
    const RasterTarget t = draw(*d, 20, 20);
    QCOMPARE(at(t, 10, 10), rule == FillRule::EvenOdd ? (Pixel{255, 255, 255, 255}) : (Pixel{0, 0, 0, 255}));
    QCOMPARE(at(t, 2, 10), (Pixel{0, 0, 0, 255}));
    // A stroke stays non-zero: its outline's overlaps add nothing.
    const auto stroked = doc("<svg viewBox='0 0 20 20' fill-rule='evenodd'><path d='M2 2h16v16H2z' fill='none' "
                             "stroke='black' stroke-width='4'/></svg>");
    QCOMPARE(stroked->paint(Rect::fromXYWH(0, 0, 20, 20)).at(0).fillRule, FillRule::NonZero);
}

// A pentagram as one self-crossing contour and a ring as one path of two same-direction circles,
// both even-odd: their middles holes (compared once with Chromium's <img>, docs/ATRAMENT.md).
void TestAtramentSvgDocument::evenOddGolden()
{
    const auto d = doc(R"svg(<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60" fill-rule="evenodd">
        <path d="M30 4 L45.3 51 L5.3 22 L54.7 22 L14.7 51 Z" fill="#c62828"/>
        <path d="M90 6 a24 24 0 1 0 0.01 0 Z M90 18 a12 12 0 1 0 0.01 0 Z" fill="#1565c0"/>
    </svg>)svg");
    QVERIFY(d && d->supported());
    const RasterTarget t = draw(*d, 240, 120);
    QCOMPARE(at(t, 60, 64), (Pixel{255, 255, 255, 255}));  // the pentagram's middle
    QCOMPARE(at(t, 180, 60), (Pixel{255, 255, 255, 255})); // the ring's hole
    QCOMPARE(at(t, 180, 24), (Pixel{0x15, 0x65, 0xc0, 255}));
    compareGolden(t, "evenodd");
}

QTEST_GUILESS_MAIN(TestAtramentSvgDocument)
#include "tst_atrament_svgdocument.moc"
