#pragma once
// A test bed for Atrament's Wayland platform on a real compositor with a seat (docs/ATRAMENT.md
// "M4: Wayland in full"): a headless sway (wlroots: the pixman renderer, no input devices) on a
// socket of its own, and a second client that is its seat's user — a virtual pointer
// (wlr-virtual-pointer), a virtual keyboard with a real XKB layout (virtual-keyboard-v1) and an
// input method (input-method-v2), as a person and fcitx5 would be. Weston's headless backend has
// no seat; sway's has, so input reaches the window under test through the compositor.
//
//   HeadlessSway sway;
//   QVERIFY2(sway.start(), sway.log());          // skipped by the caller when !HeadlessSway::available()
//   auto platform = WaylandPlatform::connect(sway.socket());
//   VirtualSeat seat(sway.socket());
//   seat.click({50, 20});                         // output px (the window fills the output)
//   platform->runUntil([&] { return …; }, 5s);
#include <QByteArray>
#include <QImage>
#include <QPointF>
#include <QProcess>
#include <QRect>
#include <QString>
#include <QTemporaryDir>

#include <cstdint>
#include <memory>
#include <optional>

namespace brulion::atrament::wayland::test {

class HeadlessSway {
public:
    // sway on PATH (nix shell nixpkgs#sway).
    static bool available();
    HeadlessSway();
    ~HeadlessSway();
    HeadlessSway(const HeadlessSway &) = delete;
    HeadlessSway &operator=(const HeadlessSway &) = delete;

    // Starts it with one output of `width` × `height` px at `scale`, windows without borders
    // (a window alone fills the output); false when it did not come up in time.
    bool start(int width = 1200, int height = 900, double scale = 1);
    QByteArray socket() const { return m_socket; }
    // A command to the running compositor (swaymsg: `output HEADLESS-1 scale 2`); false: refused.
    bool command(const QString &command);
    // Where the compositor placed the window of `appId` (output px), nullopt when it has none.
    std::optional<QRect> windowRect(const QString &appId = QStringLiteral("brulion-atrament"));
    QByteArray log();

private:
    std::optional<QByteArray> swaymsg(const QStringList &arguments);
    QTemporaryDir m_runtime;
    QProcess m_process;
    QByteArray m_socket;
};

// The seat's user: input as the compositor's own devices send it, and an input method.
class VirtualSeat {
public:
    // `inputMethod`: the seat's input method is this client's (false: another's, fcitx5).
    explicit VirtualSeat(const QByteArray &socket, int width = 1200, int height = 900, bool inputMethod = true);
    ~VirtualSeat();
    VirtualSeat(const VirtualSeat &) = delete;
    VirtualSeat &operator=(const VirtualSeat &) = delete;
    // Connected, with a virtual pointer and keyboard.
    bool ok() const;

    void moveTo(QPointF at);
    void button(std::uint32_t code, bool pressed); // BTN_* (linux/input-event-codes.h)
    void click(QPointF at, std::uint32_t code = 0x110 /* BTN_LEFT */);
    void scroll(double dy);

    // The keyboard's layout (an XKB layout's name: "pl"); false when it does not compile.
    bool setLayout(const char *layout, const char *options = nullptr);
    void key(std::uint32_t evdev, bool pressed); // KEY_* codes; the modifiers follow the keys
    void tap(std::uint32_t evdev);
    // Holds `modifier` (KEY_LEFTCTRL, KEY_RIGHTALT…) while tapping `evdev`.
    void chord(std::uint32_t modifier, std::uint32_t evdev);

    // The input method (input-method-v2): whether a text input is enabled now, its surrounding
    // text and the caret / anchor in it (UTF-8 bytes), and requests applied at `commitIm()`.
    bool imActive() const;
    QString surroundingText() const;
    int surroundingCursor() const;
    int surroundingAnchor() const;
    int imDone() const; // `done` events received (the serial a commit names)
    void preedit(const QString &text, int cursorBegin, int cursorEnd); // UTF-8 byte offsets
    void commitString(const QString &text);
    void deleteSurrounding(int beforeBytes, int afterBytes);
    void commitIm();

    // What the output shows now (wlr-screencopy, without the cursor), in output px; null when the
    // compositor cannot copy it.
    QImage screenshot();

    // Sends what is queued and reads what came (a round trip to the compositor).
    void sync();

    struct State;

private:
    std::unique_ptr<State> m;
};

} // namespace brulion::atrament::wayland::test
