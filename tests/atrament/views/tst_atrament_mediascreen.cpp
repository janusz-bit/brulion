// The screen of a sound or a video opened as a page, drawn by Atrament
// (src/app/views/atrament/mediascreenview.h; docs/ATRAMENT.md "Views of the notebook", Sounds and
// videos): over a fake player (the app's MediaSource as the view sees it) headless on Atrament's test
// platform — a sound's icon on the sunken card, the accent while it plays, the words when it cannot
// be played; a video's poster with the play button, then the player's frames; a click playing from
// the fragment; the video let go with the view.
#include "mediascreenview.h"
#include "pageicons.h"
#include "qtpicturecodec.h"

#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QHash>
#include <QImage>
#include <QTemporaryDir>
#include <QTest>
#include <QUrl>

#include <cmath>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::editor::atr::MediaSource;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

bool near(at::Pixel p, at::Color c, int tolerance = 4)
{
    auto ch = [](float v) { return int(v * 255.0f + 0.5f); };
    return std::abs(int(p.r) - ch(c.r)) <= tolerance && std::abs(int(p.g) - ch(c.g)) <= tolerance
           && std::abs(int(p.b) - ch(c.b)) <= tolerance;
}

struct FakeMedia : MediaSource {
    State player;
    QHash<QString, Info> infos;
    QStringList calls;
    std::shared_ptr<at::ImageData> frame;
    bool canPlay = true;
    bool available() const override { return canPlay; }
    State state() const override { return player; }
    Info info(const QString &path) override { return infos.value(path); }
    double positionOf(const QString &) const override { return 0; }
    QString timeText(double, double) const override { return {}; }
    QString rateText(double) const override { return {}; }
    void toggle(const QString &path, double start, double end) override
    {
        calls.append(u"toggle %1 %2 %3"_s.arg(path).arg(start).arg(end));
    }
    void seek(const QString &, double, double) override { }
    void cycleRate() override { }
    void addView(const QString &path) override { calls.append(u"view+ "_s + path); }
    void removeView(const QString &path) override { calls.append(u"view- "_s + path); }
    void showVideo(const QString &path, bool shown) override { calls.append(u"video %1 %2"_s.arg(path).arg(shown)); }
    std::shared_ptr<const at::ImageData> videoFrame() const override { return frame; }
    void changed() { tellChanged(); }
};

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<MediaScreenView> view;
    std::shared_ptr<FakeMedia> media = std::make_shared<FakeMedia>();

    explicit Harness(const MediaScreenLook &look)
        : tw(platform->newWindow({400, 240}, 1))
    {
        view = app.newEntity<MediaScreenView>(static_cast<QObject *>(nullptr));
        view.update(app, [&](MediaScreenView &v, at::Context<MediaScreenView> &cx) {
            v.setMediaSource(media, cx);
            v.setLook(look, cx);
        });
        app.openWindow(tw, view);
        tw.settle();
    }
    void changed()
    {
        media->changed();
        tw.settle();
    }
    at::Pixel middle() { return tw.pixel(200, 120); }
};

MediaScreenLook soundLook()
{
    MediaScreenLook look;
    look.path = u"assets/Nagranie żółwia.m4a"_s;
    look.name = u"Nagranie żółwia.m4a"_s;
    look.failedText = u"Tego pliku nie da się tu odtworzyć."_s;
    look.card = at::rgb(0xeeeeee);
    look.icon = at::rgb(0x808080);
    look.playing = at::rgb(0x0000ff);
    return look;
}

int pixelsOf(at::TestWindow &tw, at::Color c, at::Rect r)
{
    int n = 0;
    for (int y = int(r.top()); y < int(r.bottom()); ++y)
        for (int x = int(r.left()); x < int(r.right()); ++x)
            n += near(tw.pixel(x, y), c, 30) ? 1 : 0;
    return n;
}

} // namespace

class TestAtramentMediaScreen : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase()
    {
        editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons"));
        // (A poster decoded as the Qt app does: platform/picturecodec.h.)
        brulion::platform::installQtPictureCodec();
    }
    void soundIconAndPlaying();
    void soundThatCannotPlay();
    void clickPlaysFromTheFragment();
    void videoPosterThenFrames();
    void iconRaisedOverTheWords();
    void nothingPlaysHere();
    void anotherFileLetsTheVideoGo();
    void lookFromItsMap();
};

// A sound: its icon in the middle of the sunken card, faint; the accent while it is the file playing.
void TestAtramentMediaScreen::soundIconAndPlaying()
{
    Harness h(soundLook());
    const at::Rect icon = at::Rect::fromXYWH(176, 96, 48, 48);
    QVERIFY(near(h.tw.pixel(10, 120), at::rgb(0xeeeeee)));
    QVERIFY(pixelsOf(h.tw, at::rgb(0x808080), icon) > 20);
    QCOMPARE(pixelsOf(h.tw, at::rgb(0x0000ff), icon), 0);
    h.media->player.path = u"assets/Nagranie żółwia.m4a"_s;
    h.media->player.playing = true;
    h.changed();
    QVERIFY(pixelsOf(h.tw, at::rgb(0x0000ff), icon) > 20);
    // (Inside the card's 1 px frame.)
    QCOMPARE(*h.view.read(h.app).screenBounds(), at::Rect::fromXYWH(1, 1, 398, 238));
}

// The player could not read it: the words under the icon.
void TestAtramentMediaScreen::soundThatCannotPlay()
{
    Harness h(soundLook());
    MediaSource::Info info;
    info.state = u"failed"_s;
    h.media->infos.insert(u"assets/Nagranie żółwia.m4a"_s, info);
    h.changed();
    bool found = false;
    for (const at::AccessibilityNode *n : h.app.windows().front()->accessibilityTree().nodes())
        found = found || n->name == u"Tego pliku nie da się tu odtworzyć.";
    h.app.windows().front()->setAccessibilityEnabled(true);
    h.tw.settle();
    for (const at::AccessibilityNode *n : h.app.windows().front()->accessibilityTree().nodes())
        found = found || n->name == u"Tego pliku nie da się tu odtworzyć.";
    QVERIFY(found);
}

// A click plays it from the route's fragment (`#t=83`) to its end.
void TestAtramentMediaScreen::clickPlaysFromTheFragment()
{
    MediaScreenLook look = soundLook();
    look.startMs = 83000;
    look.endMs = 90000;
    Harness h(look);
    h.tw.simulateClick({200, 120});
    QCOMPARE(h.media->calls.filter(u"toggle"_s), QStringList{u"toggle assets/Nagranie żółwia.m4a 83000 90000"_s});
}

// A video: on black, its poster fitted with the play button over it; once it plays, the player's
// frame (asked for: showVideo) and no button; the view gone, the video let go.
void TestAtramentMediaScreen::videoPosterThenFrames()
{
    QTemporaryDir dir;
    QImage poster(320, 180, QImage::Format_RGB32);
    poster.fill(Qt::red);
    const QString posterFile = dir.filePath(u"plakat.png"_s);
    QVERIFY(poster.save(posterFile));
    std::shared_ptr<FakeMedia> media;
    {
        MediaScreenLook look = soundLook();
        look.path = u"assets/film.mp4"_s;
        look.name = u"film.mp4"_s;
        look.videoKind = true;
        Harness h(look);
        media = h.media;
        MediaSource::Info info;
        info.state = u"ready"_s;
        info.hasVideo = true;
        info.width = 320;
        info.height = 180;
        info.poster = QUrl::fromLocalFile(posterFile).toString();
        h.media->infos.insert(u"assets/film.mp4"_s, info);
        h.changed();
        QVERIFY(near(h.tw.pixel(2, 120), at::rgb(0x000000)));
        QTRY_VERIFY((QCoreApplication::processEvents(), h.tw.settle(), near(h.tw.pixel(60, 30), at::rgb(0xff0000), 8)));
        // The play button: a dark disc in the middle.
        const at::Pixel button = h.middle();
        QVERIFY(button.r < 200);
        h.media->player.path = u"assets/film.mp4"_s;
        h.media->player.playing = true;
        h.media->player.position = 1000;
        std::vector<at::Pixel> green(16 * 9, at::Pixel{0, 255, 0, 255});
        h.media->frame = at::ImageData::make(16, 9, green);
        h.changed();
        QVERIFY(h.media->calls.contains(u"video assets/film.mp4 1"_s));
        QVERIFY(near(h.middle(), at::rgb(0x00ff00), 8));
    }
    QCOMPARE(media->calls.last(), u"video assets/film.mp4 0"_s);
}

namespace {
// The vertical middle of the icon's pixels in the screen's middle column band.
double iconMiddle(at::TestWindow &tw, at::Color c)
{
    double sum = 0;
    int n = 0;
    for (int y = 40; y < 200; ++y)
        for (int x = 176; x < 224; ++x)
            if (near(tw.pixel(x, y), c, 30)) {
                sum += y;
                ++n;
            }
    return n ? sum / n : -1;
}
} // namespace

// With the words under it the icon is raised by half their height and the gap (QML's Column).
void TestAtramentMediaScreen::iconRaisedOverTheWords()
{
    Harness h(soundLook());
    const double centred = iconMiddle(h.tw, at::rgb(0x808080));
    QVERIFY(std::abs(centred - 120) < 3);
    MediaSource::Info info;
    info.state = u"failed"_s;
    h.media->infos.insert(u"assets/Nagranie żółwia.m4a"_s, info);
    h.changed();
    const double raised = iconMiddle(h.tw, at::rgb(0x808080));
    // (14 px words at 1.5 their size and an 8 px gap: 14.5 px higher.)
    QVERIFY2(std::abs(raised - (120 - 14.5)) < 3, qPrintable(QString::number(raised)));
}

// No player here (a build without Qt Multimedia): the icon, nothing asked of a player; a click on a
// screen without a file asks nothing either.
void TestAtramentMediaScreen::nothingPlaysHere()
{
    MediaScreenLook look = soundLook();
    look.path.clear();
    Harness h(look);
    h.tw.simulateClick({200, 120});
    QVERIFY(h.media->calls.filter(u"toggle"_s).isEmpty());
    h.media->canPlay = false;
    MediaSource::Info info;
    info.state = u"failed"_s;
    h.media->infos.insert(u"assets/Nagranie żółwia.m4a"_s, info);
    h.view.update(h.app, [](MediaScreenView &v, at::Context<MediaScreenView> &cx) { v.setLook(soundLook(), cx); });
    h.changed();
    QVERIFY(!h.view.read(h.app).card().available);
    QVERIFY(std::abs(iconMiddle(h.tw, at::rgb(0x808080)) - 120) < 3); // (nothing says it failed)
}

// Another file shown while a video played here: that video let go (it plays only where it is
// seen), once.
void TestAtramentMediaScreen::anotherFileLetsTheVideoGo()
{
    MediaScreenLook look = soundLook();
    look.path = u"assets/film.mp4"_s;
    look.videoKind = true;
    Harness h(look);
    MediaSource::Info info;
    info.state = u"ready"_s;
    info.hasVideo = true;
    h.media->infos.insert(u"assets/film.mp4"_s, info);
    h.media->player.path = u"assets/film.mp4"_s;
    h.media->player.playing = true;
    h.changed();
    QVERIFY(h.media->calls.contains(u"video assets/film.mp4 1"_s));
    h.media->calls.clear();
    h.view.update(h.app, [](MediaScreenView &v, at::Context<MediaScreenView> &cx) { v.setLook(soundLook(), cx); });
    h.tw.settle();
    QCOMPARE(h.media->calls.filter(u"video"_s), QStringList{u"video assets/film.mp4 0"_s});
    h.view.update(h.app, [](MediaScreenView &v, at::Context<MediaScreenView> &cx) {
        MediaScreenLook again = soundLook();
        again.endMs = 5;
        v.setLook(again, cx);
    });
    h.tw.settle();
    QCOMPARE(h.media->calls.filter(u"video"_s).size(), 1);
}

void TestAtramentMediaScreen::lookFromItsMap()
{
    const MediaScreenLook look = MediaScreenLook::fromMap({{u"card"_s, QColor(u"#111111"_s)},
                                                           {u"playing"_s, QColor(u"#ff0000"_s)},
                                                           {u"radius"_s, 9},
                                                           {u"path"_s, u"assets/a.mp3"_s},
                                                           {u"name"_s, u"a.mp3"_s},
                                                           {u"failedText"_s, u"Nie."_s},
                                                           {u"videoKind"_s, true},
                                                           {u"startMs"_s, 5000},
                                                           {u"endMs"_s, 9000}});
    QCOMPARE(look.card, at::rgb(0x111111));
    QCOMPARE(look.playing, at::rgb(0xff0000));
    QCOMPARE(look.radius, 9.0f);
    QCOMPARE(look.path, u"assets/a.mp3"_s);
    QCOMPARE(look.name, u"a.mp3"_s);
    QCOMPARE(look.failedText, u"Nie."_s);
    QVERIFY(look.videoKind);
    QCOMPARE(look.startMs, 5000.0);
    QCOMPARE(look.endMs, 9000.0);
    QCOMPARE(MediaScreenLook::fromMap({}).startMs, -1.0);
    QCOMPARE(MediaScreenLook::fromMap({}).endMs, -1.0);
}

QTEST_GUILESS_MAIN(TestAtramentMediaScreen)
#include "tst_atrament_mediascreen.moc"
