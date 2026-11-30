// The platform's services the core asks for instead of Qt's (docs/ATRAMENT.md "M5: Qt Quick out"):
// a picture decoded by the platform's own decoders, the system's file picker — none by default
// (a platform without them changes nothing), the test platform's as tests set them up.
#include "ui/testplatform.h"

#include <QtTest>

#include <atomic>
#include <thread>
#include <vector>

using namespace brulion::atrament;

namespace {

// A platform that overrides only what it must: the services' defaults.
struct BarePlatform : Platform {
    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &) override { return nullptr; }
    void post(std::function<void()>) override { }
    TimerId postDelayed(std::chrono::milliseconds, std::function<void()>) override { return 0; }
    void cancel(TimerId) override { }
    std::chrono::steady_clock::time_point now() const override { return {}; }
    void writeClipboard(std::u16string_view) override { }
    std::optional<std::u16string> readClipboard() override { return std::nullopt; }
};

} // namespace

class TestAtramentPlatformServices : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void noneByDefault()
    {
        BarePlatform p;
        const std::uint8_t png[] = {0x89, 'P', 'N', 'G'};
        QVERIFY(!p.decodeImage(png, 0));
        bool called = false;
        QVERIFY(!p.pickFiles({}, [&](std::vector<std::string>) { called = true; }));
        QVERIFY(!called);
    }

    void theTestPlatformsDecoder()
    {
        TestPlatform p;
        const std::uint8_t bytes[] = {1, 2, 3};
        QVERIFY(!p.decodeImage(bytes, 64)); // none set
        p.setDecoder([](std::span<const std::uint8_t> b, int maxSide) -> std::optional<DecodedImage> {
            return DecodedImage{int(b.size()), maxSide,
                                std::vector<std::uint8_t>(std::size_t(b.size()) * maxSide * 4, 255)};
        });
        const std::optional<DecodedImage> d = p.decodeImage(bytes, 2);
        QVERIFY(d);
        QCOMPARE(d->width, 3);
        QCOMPARE(d->height, 2);
        QCOMPARE(d->pixels.size(), std::size_t(24));
    }

    // A decoder that cannot read the bytes (an unknown format, a broken file) answers nullopt,
    // from many threads at once, and the next picture still decodes.
    void aDecoderThatCannotReadAnswersNothing()
    {
        TestPlatform p;
        p.setDecoder([](std::span<const std::uint8_t> b, int) -> std::optional<DecodedImage> {
            if (b.size() < 4 || b[0] != 0x89)
                return std::nullopt; // not a PNG
            return DecodedImage{1, 1, {255, 0, 0, 255}};
        });
        const std::uint8_t broken[] = {0x00, 0x01};
        const std::uint8_t png[] = {0x89, 'P', 'N', 'G'};
        std::atomic<int> nothing{0};
        std::vector<std::thread> workers;
        for (int k = 0; k < 8; ++k)
            workers.emplace_back([&] {
                for (int n = 0; n < 100; ++n)
                    nothing += p.decodeImage(broken, 64) ? 0 : 1;
            });
        for (std::thread &w : workers)
            w.join();
        QCOMPARE(nothing.load(), 800);
        const std::optional<DecodedImage> d = p.decodeImage(png, 64);
        QVERIFY(d);
        QCOMPARE(d->pixels.size(), std::size_t(4));
    }

    // decodeImageAsync's default (every platform with a synchronous decoder): the same decoder,
    // its answer later on the main thread (a posted task), never inside the call; nothing decoded
    // answers too; two pictures answer in the order asked.
    void asynchronousDecodingByDefault()
    {
        TestPlatform p;
        p.setDecoder([](std::span<const std::uint8_t> b, int) -> std::optional<DecodedImage> {
            if (b.empty() || b[0] == 0)
                return std::nullopt; // "broken"
            return DecodedImage{int(b[0]), 1, std::vector<std::uint8_t>(std::size_t(b[0]) * 4, 255)};
        });
        std::vector<int> order;
        bool answered = false;
        std::optional<DecodedImage> first;
        const std::uint8_t two[] = {2};
        const std::uint8_t three[] = {3};
        p.decodeImageAsync(two, 0, [&](std::optional<DecodedImage> d) {
            answered = true;
            first = std::move(d);
            order.push_back(2);
        });
        p.decodeImageAsync(three, 0, [&](std::optional<DecodedImage> d) { order.push_back(d ? d->width : -1); });
        QVERIFY(!answered); // never inside the call
        p.runUntilParked();
        QVERIFY(first);
        QCOMPARE(first->width, 2);
        QCOMPARE(order, (std::vector<int>{2, 3}));
        // Bytes it cannot read: nullopt reaches `done`.
        bool reached = false;
        std::optional<DecodedImage> broken = DecodedImage{};
        const std::uint8_t bad[] = {0};
        p.decodeImageAsync(bad, 0, [&](std::optional<DecodedImage> d) {
            reached = true;
            broken = std::move(d);
        });
        p.runUntilParked();
        QVERIFY(reached);
        QVERIFY(!broken);
    }

    void theTestPlatformsPicker()
    {
        TestPlatform p;
        std::optional<std::vector<std::string>> chosen;
        FilePickRequest folder{FilePickRequest::Kind::OpenFolder, u"Wybierz notatnik", {}, {}};
        QVERIFY(p.pickFiles(folder, [&](std::vector<std::string> c) { chosen = std::move(c); }));
        QCOMPARE(p.lastPick()->kind, FilePickRequest::Kind::OpenFolder);
        QVERIFY(p.lastPick()->title == u"Wybierz notatnik");
        // The answer comes later, on the main thread (a posted task), never inside the call.
        p.answerPick({"content://com.android.externalstorage.documents/tree/primary%3ANotatki"});
        QVERIFY(!chosen);
        p.runUntilParked();
        QVERIFY(chosen);
        QCOMPARE(chosen->size(), std::size_t(1));
        // Cancelled: an empty choice; a second answer reaches nobody.
        QVERIFY(p.pickFiles({}, [&](std::vector<std::string> c) { chosen = std::move(c); }));
        p.answerPick({});
        p.answerPick({"/tmp/x"});
        p.runUntilParked();
        QVERIFY(chosen && chosen->empty());
        // No picker on this platform.
        p.setFilePicker(false);
        QVERIFY(!p.pickFiles({}, [](std::vector<std::string>) { }));
    }
};

QTEST_GUILESS_MAIN(TestAtramentPlatformServices)
#include "tst_atrament_platform_services.moc"
