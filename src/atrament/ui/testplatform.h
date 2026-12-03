#pragma once

// The test platform (docs/ATRAMENT.md "Testing"): windows without a screen, a virtual clock, input
// made up in process, frames rendered by the CPU renderer. Deterministic: nothing depends on
// wall-clock time or on another thread.
//
//   auto platform = std::make_shared<TestPlatform>();
//   App app(platform, fonts);
//   TestWindow &tw = platform->newWindow({ 400, 300 });
//   Window &w = app.openWindow(tw, app.newEntity<Counter>());
//   tw.draw();
//   tw.simulateClick({ 20, 20 });          // dispatches, then draws if a frame was asked for
//   QCOMPARE(tw.pixel(20, 20), …);
//   tw.simulateTouchDrag({ 50, 250 }, { 50, 50 }, 80ms);   // a finger's flick, on the virtual clock
//   tw.advance(500ms);                     // the fling's frames, one per 16 ms

#include "raster/raster.h"
#include "ui/accessibility.h"
#include "ui/platform.h"

#include <algorithm>
#include <chrono>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace brulion::atrament {

class TestPlatform;

class TestWindow final : public PlatformWindow {
public:
    TestWindow(TestPlatform &platform, Size size, float scale);

    Size contentSize() const override { return m_size; }
    float scaleFactor() const override { return m_scale; }
    Point mousePosition() const override { return m_mouse; }
    Modifiers modifiers() const override { return m_modifiers; }
    bool isActive() const override { return m_active; }
    void requestFrame() override { m_frameRequested = true; }
    // A window the app decorates (decorations() Client) and its calls, recorded.
    Decorations decorations() const override { return m_decorations; }
    void setDecorations(Decorations decorations) { m_decorations = decorations; }
    TitleBarButtons titleBarButtons() const override { return m_titleBarButtons; }
    void setTitleBarButtons(TitleBarButtons buttons) { m_titleBarButtons = std::move(buttons); }
    void startMove() override { ++m_moves; }
    void startResize(ResizeEdge edge) override { m_resizes.push_back(edge); }
    void minimize() override { ++m_minimizes; }
    // (A maximize resizes the window: told as the system's would be.)
    void setMaximized(bool on) override;
    bool isMaximized() const override { return m_maximized; }
    int moves() const { return m_moves; }
    const std::vector<ResizeEdge> &resizes() const { return m_resizes; }
    int minimizes() const { return m_minimizes; }
    // Drag and drop: the app's drags started (recorded; true unless setDragAndDrop(false)), and a
    // drag from outside over the window — each as the platform tells it, settling afterwards.
    bool startDrag(const DragData &data, DropActions allowed) override;
    const std::vector<DragData> &startedDrags() const { return m_startedDrags; }
    void setDragAndDrop(bool available) { m_dragAndDrop = available; }
    DropAction simulateDragEnter(Point p, const DragOffer &offer);
    DropAction simulateDragMove(Point p);
    void simulateDragLeave();
    bool simulateDrop(Point p, const DragData &data, DropAction action);
    void simulateDragEnded(DropAction action);
    // Drawn by advance() at the next step of the virtual clock, not by settle().
    void requestAnimationFrame() override { m_animationFrameRequested = true; }
    void present(const Scene &scene, Atlas &atlas) override;
    // (Its scenes carry their damage, for the tests: lastScene()->damage().)
    bool usesDamage() const override { return true; }
    void setCursor(CursorStyle cursor) override { m_cursor = cursor; }
    void setTitle(std::u16string_view title) override { m_title = title; }
    Appearance appearance() const override { return m_appearance; }
    Edges safeArea() const override { return m_safeArea; }
    void inputStateChanged() override { ++m_inputStateChanges; }
    void accessibilityChanged(const std::vector<AccessibilityEvent> &events) override;

    // Runs queued tasks and draws while a frame is asked for; returns the number of frames drawn.
    int settle();
    // Draws one frame now.
    void draw();
    bool frameRequested() const { return m_frameRequested; }
    bool animationFrameRequested() const { return m_animationFrameRequested; }
    // Moves the platform's virtual clock by `by` in steps of a frame (16 ms), drawing at each step
    // what was asked for — an animation's next frame too — as a display refreshing at about 60 Hz.
    void advance(std::chrono::milliseconds by);
    int framesPresented() const { return m_frames; }

    void resize(Size size);
    void setScaleFactor(float scale);
    void setActive(bool active);
    // The system's look changed (night mode, animations off…): told to the window, which draws.
    void setAppearance(Appearance appearance);
    // The system's bars cover these insets now: told as a resize.
    void setSafeArea(Edges insets);
    // Rendering pixels costs time: tests of logic can turn it off (the scene is still built).
    void setRasterize(bool on) { m_rasterize = on; }

    // Input; each settles afterwards. Return whether the window handled the event.
    bool simulateMouseMove(Point p, std::optional<MouseButton> pressed = std::nullopt);
    bool simulateMouseDown(Point p, MouseButton button = MouseButton::Left, Modifiers modifiers = {}, int clickCount = 1);
    bool simulateMouseUp(Point p, MouseButton button = MouseButton::Left, Modifiers modifiers = {}, int clickCount = 1);
    // Move, press and release.
    bool simulateClick(Point p, MouseButton button = MouseButton::Left, Modifiers modifiers = {}, int clickCount = 1);
    bool simulateScroll(Point p, Point delta, Modifiers modifiers = {});
    // A pinch's step around `p` (its scale relative to the step before).
    bool simulatePinch(Point p, float scale, TouchPhase phase, Modifiers modifiers = {},
                       PointerKind pointer = PointerKind::Touch);
    // "ctrl-a backspace": a key down and up for each, keyChar from the key where it types one.
    bool simulateKeystrokes(std::u16string_view keystrokes);
    // Text typed key by key (one key down per code point, with its character as keyChar).
    void simulateTyping(std::u16string_view text);
    // Input-method composition through the focused element's input handler.
    bool simulateComposition(std::u16string_view preedit);
    bool simulateCommit(std::u16string_view text);
    void simulateMouseExit();
    // Any input as a platform gives it (a finger's pointer kind, a pen…); settles afterwards.
    bool simulateInput(const PlatformInput &input) { return send(input); }
    // A finger (or a pen: `pointer`), each event stamped with the virtual clock's time.
    bool simulateTouchDown(Point p, PointerKind pointer = PointerKind::Touch);
    bool simulateTouchMove(Point p);
    bool simulateTouchUp(Point p);
    // The system took the touch (Qt's TouchCancel, an ungrab).
    bool simulateTouchCancel();
    // Down at `from`, then `steps` moves evenly to `to` over `duration` (advance() between them:
    // the clock moves, frames are drawn), then up unless `release` is false.
    void simulateTouchDrag(Point from, Point to, std::chrono::milliseconds duration, int steps = 8,
                           bool release = true);
    // A finger's tap: down and up at once.
    bool simulateTap(Point p);

    const RasterTarget &image() const { return m_target; }
    Pixel pixel(int x, int y) const; // device pixels
    CursorStyle cursor() const { return m_cursor; }
    const std::u16string &title() const { return m_title; }
    int inputStateChanges() const { return m_inputStateChanges; }
    InputHandler *inputHandler() const;
    const Scene *lastScene() const { return m_lastScene; }
    // The accessibility events of the frames drawn since the last call (with copies of their text).
    struct RecordedAccessibilityEvent {
        AccessibilityEvent::Type type;
        AccessNodeId node = 0;
        AccessNodeId parent = 0;
        AccessibilityStates changed;
        std::u16string oldText;
    };
    std::vector<RecordedAccessibilityEvent> takeAccessibilityEvents() { return std::exchange(m_accessEvents, {}); }
    // Called inside accessibilityChanged(), as a bridge answering a screen reader there would be
    // (a test's: a frame asked for in the call).
    std::function<void()> onAccessibilityChanged;

private:
    bool send(const PlatformInput &input);
    // Calls the window's callback (if set) for a change of the platform's, then settles.
    void tell(const std::function<void()> &callback);
    EventTime clockTime() const;

    TestPlatform &m_platform;
    Size m_size;
    float m_scale;
    Point m_mouse { -1e9f, -1e9f };
    Modifiers m_modifiers;
    bool m_active = true;
    Appearance m_appearance;
    Edges m_safeArea;
    Decorations m_decorations = Decorations::Server;
    TitleBarButtons m_titleBarButtons;
    int m_moves = 0;
    std::vector<ResizeEdge> m_resizes;
    int m_minimizes = 0;
    bool m_maximized = false;
    std::vector<DragData> m_startedDrags;
    bool m_dragAndDrop = true;
    bool m_frameRequested = false;
    bool m_animationFrameRequested = false;
    PointerKind m_touchPointer = PointerKind::Touch;
    Point m_touchAt;
    bool m_rasterize = true;
    int m_frames = 0;
    int m_inputStateChanges = 0;
    CursorStyle m_cursor = CursorStyle::Arrow;
    std::u16string m_title;
    RasterTarget m_target;
    RasterRenderer m_renderer;
    const Scene *m_lastScene = nullptr;
    std::vector<RecordedAccessibilityEvent> m_accessEvents;
};

// A player whose states and frames a test sets, on the test platform's virtual clock: playing
// moves its position with the clock (× its rate) and ends at its duration; frames pushed reach the
// view only while it wants them; nothing is called back after it is destroyed.
class TestMediaPlayer final : public MediaPlayer {
public:
    TestMediaPlayer(TestPlatform &platform, std::chrono::milliseconds duration, Size videoSize);
    ~TestMediaPlayer() override;
    void setCallbacks(Callbacks callbacks) override { m_callbacks = std::move(callbacks); }
    State state() const override { return m_state; }
    std::string error() const override { return m_error; }
    void play() override;
    void pause() override;
    void seek(std::chrono::milliseconds position) override;
    std::chrono::milliseconds position() const override;
    std::chrono::milliseconds duration() const override { return m_duration; }
    void setRate(float rate) override;
    float rate() const override { return m_rate; }
    void setFramesWanted(bool wanted) override { m_framesWanted = wanted; }
    bool framesWanted() const { return m_framesWanted; }
    Size videoSize() const override { return m_videoSize; }
    std::shared_ptr<const DecodedImage> currentFrame() const override { return m_frame; }

    // The script: a state the player reaches (Ready after Loading, Buffering, Failed with its error)
    // and a decoded frame — each told later, as a platform's would be.
    void setState(State state, std::string error = {});
    void pushFrame(std::shared_ptr<const DecodedImage> frame);

private:
    void tell(std::function<void(TestMediaPlayer &)> what);
    void scheduleEnd();
    TestPlatform &m_platform;
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
    Callbacks m_callbacks;
    State m_state = State::Loading;
    std::string m_error;
    std::chrono::milliseconds m_duration;
    Size m_videoSize;
    float m_rate = 1;
    bool m_framesWanted = false;
    std::chrono::milliseconds m_position{0};             // when last paused, sought or started
    std::chrono::steady_clock::time_point m_playingSince; // while Playing
    TimerId m_end = 0;
    std::shared_ptr<const DecodedImage> m_frame;
};

class TestPlatform final : public Platform {
public:
    TestPlatform();
    ~TestPlatform() override;

    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    // A window owned by the platform (alive as long as it is).
    TestWindow &newWindow(Size size, float scale = 1);

    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    std::chrono::steady_clock::time_point now() const override { return m_now; }
    void writeClipboard(std::u16string_view text) override { m_clipboard = std::u16string(text); }
    std::optional<std::u16string> readClipboard() override { return m_clipboard; }
    void writePrimarySelection(std::u16string_view text) override { m_primary = std::u16string(text); }
    std::optional<std::u16string> readPrimarySelection() override { return m_primary; }
    float minimumHitSize() const override { return m_minimumHitSize; }
    void setMinimumHitSize(float size) { m_minimumHitSize = size; }
    FlingLimits flingLimits() const override { return m_flingLimits; }
    void setFlingLimits(FlingLimits limits) { m_flingLimits = limits; }
    // Records the request; returns whether the platform has a share sheet (setShareSheet, true at
    // first).
    bool share(const ShareRequest &request) override;
    const std::optional<ShareRequest> &lastShare() const { return m_lastShare; }
    void setShareSheet(bool available) { m_shareSheet = available; }
    // Records the URL; returns whether it was handed over (setOpensUrls, true at first).
    bool openUrl(const std::string &url) override
    {
        m_openedUrls.push_back(url);
        return m_opensUrls;
    }
    const std::vector<std::string> &openedUrls() const { return m_openedUrls; }
    void setOpensUrls(bool opens) { m_opensUrls = opens; }
    // The platform's decoder: what `decoder` returns (none set: no decoder, as the base); the
    // function is called as the platform's would be, from any thread.
    std::optional<DecodedImage> decodeImage(std::span<const std::uint8_t> bytes, int maxSide) override
    {
        return m_decoder ? m_decoder(bytes, maxSide) : std::nullopt;
    }
    // The formats it says it decodes (setDecodedFormats; none at first).
    bool decodesImageFormat(std::string_view format) const override
    {
        return std::find(m_decodedFormats.begin(), m_decodedFormats.end(), format) != m_decodedFormats.end();
    }
    void setDecodedFormats(std::vector<std::string> formats) { m_decodedFormats = std::move(formats); }
    void setDecoder(std::function<std::optional<DecodedImage>(std::span<const std::uint8_t>, int)> decoder)
    {
        m_decoder = std::move(decoder);
    }
    // Records the request and keeps `done` for answerPick() (setFilePicker(false): no picker).
    bool pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done) override;
    const std::optional<FilePickRequest> &lastPick() const { return m_lastPick; }
    void setFilePicker(bool available) { m_filePicker = available; }
    // The platform's players: what `players` makes for a source (none set: no player, as the base),
    // and the probe's answer, posted (none set: the platform cannot tell).
    std::unique_ptr<MediaPlayer> openMedia(const std::string &source) override
    {
        return m_players ? m_players(source) : nullptr;
    }
    void setMediaPlayers(std::function<std::unique_ptr<MediaPlayer>(const std::string &)> players)
    {
        m_players = std::move(players);
    }
    bool probeMedia(const std::string &source, std::function<void(std::optional<MediaInfo>)> done) override;
    void setMediaProbe(std::function<std::optional<MediaInfo>(const std::string &)> probe) { m_probe = std::move(probe); }
    // The user's choice in the picker shown last (empty: cancelled), posted as a platform does.
    void answerPick(std::vector<std::string> chosen);

    // Runs posted tasks (and the tasks they post) without moving the clock.
    void runUntilParked();
    // Moves the clock, running each timer when its time comes (in order).
    void advanceClock(std::chrono::milliseconds by);
    std::size_t pendingTimers() const { return m_timers.size(); }

private:
    std::chrono::steady_clock::time_point m_now;
    std::deque<std::function<void()>> m_tasks;
    struct Timer {
        std::chrono::steady_clock::time_point due;
        std::function<void()> task;
    };
    std::map<TimerId, Timer> m_timers;
    TimerId m_nextTimer = 1;
    std::optional<std::u16string> m_clipboard;
    FlingLimits m_flingLimits;
    float m_minimumHitSize = 0;
    std::optional<std::u16string> m_primary;
    std::optional<ShareRequest> m_lastShare;
    bool m_shareSheet = true;
    std::vector<std::string> m_openedUrls;
    bool m_opensUrls = true;
    std::function<std::optional<DecodedImage>(std::span<const std::uint8_t>, int)> m_decoder;
    std::vector<std::string> m_decodedFormats;
    std::optional<FilePickRequest> m_lastPick;
    std::function<void(std::vector<std::string>)> m_pickDone;
    bool m_filePicker = true;
    std::function<std::unique_ptr<MediaPlayer>(const std::string &)> m_players;
    std::function<std::optional<MediaInfo>(const std::string &)> m_probe;
    std::vector<std::unique_ptr<TestWindow>> m_windows;
};

} // namespace brulion::atrament
