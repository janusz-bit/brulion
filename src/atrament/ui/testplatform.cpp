#include "ui/testplatform.h"

#include "text/segmentation.h"

#include <algorithm>
#include <cmath>

namespace brulion::atrament {

// --- TestWindow

TestWindow::TestWindow(TestPlatform &platform, Size size, float scale)
    : m_platform(platform)
    , m_size(size)
    , m_scale(scale)
{
}

void TestWindow::present(const Scene &scene, Atlas &atlas)
{
    ++m_frames;
    m_lastScene = &scene;
    if (!m_rasterize)
        return;
    const int w = std::max(0, int(std::ceil(m_size.width * m_scale)));
    const int h = std::max(0, int(std::ceil(m_size.height * m_scale)));
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, white());
}

void TestWindow::accessibilityChanged(const std::vector<AccessibilityEvent> &events)
{
    for (const AccessibilityEvent &e : events)
        m_accessEvents.push_back({e.type, e.node, e.parent, e.changed, std::u16string(e.oldText)});
    if (onAccessibilityChanged)
        onAccessibilityChanged();
}

void TestWindow::draw()
{
    m_frameRequested = false;
    if (m_callbacks.frame)
        m_callbacks.frame();
}

int TestWindow::settle()
{
    int frames = 0;
    for (int i = 0; i < 100; ++i) {
        m_platform.runUntilParked();
        if (!m_frameRequested)
            break;
        draw();
        ++frames;
    }
    return frames;
}

void TestWindow::advance(std::chrono::milliseconds by)
{
    constexpr std::chrono::milliseconds kFrame{16};
    while (by.count() > 0) {
        const std::chrono::milliseconds step = std::min(by, kFrame);
        m_platform.advanceClock(step);
        by -= step;
        if (m_animationFrameRequested) {
            m_animationFrameRequested = false;
            m_frameRequested = true;
        }
        settle();
    }
}

void TestWindow::tell(const std::function<void()> &callback)
{
    if (callback)
        callback();
    settle();
}

void TestWindow::resize(Size size)
{
    m_size = size;
    tell(m_callbacks.resized);
}

void TestWindow::setScaleFactor(float scale)
{
    m_scale = scale;
    tell(m_callbacks.resized);
}

void TestWindow::setActive(bool active)
{
    m_active = active;
    if (m_callbacks.activeChanged)
        m_callbacks.activeChanged(active);
    settle();
}

void TestWindow::setAppearance(Appearance appearance)
{
    m_appearance = appearance;
    tell(m_callbacks.appearanceChanged);
}

void TestWindow::setSafeArea(Edges insets)
{
    m_safeArea = insets;
    tell(m_callbacks.resized);
}

bool TestWindow::startDrag(const DragData &data, DropActions)
{
    m_startedDrags.push_back(data);
    return m_dragAndDrop;
}

DropAction TestWindow::simulateDragEnter(Point p, const DragOffer &offer)
{
    const DropAction a = m_callbacks.dragEntered ? m_callbacks.dragEntered(p, offer) : DropAction::None;
    settle();
    return a;
}

DropAction TestWindow::simulateDragMove(Point p)
{
    const DropAction a = m_callbacks.dragMoved ? m_callbacks.dragMoved(p) : DropAction::None;
    settle();
    return a;
}

void TestWindow::simulateDragLeave()
{
    tell(m_callbacks.dragLeft);
}

void TestWindow::simulateDragEnded(DropAction action)
{
    if (m_callbacks.dragEnded)
        m_callbacks.dragEnded(action);
    settle();
}

bool TestWindow::simulateDrop(Point p, const DragData &data, DropAction action)
{
    const bool taken = m_callbacks.dropped && m_callbacks.dropped(p, data, action);
    settle();
    return taken;
}

void TestWindow::setMaximized(bool on)
{
    // (Told at once, as a configure event comes later: no settle inside the press that asked.)
    m_maximized = on;
    if (m_callbacks.resized)
        m_callbacks.resized();
}

bool TestWindow::send(const PlatformInput &input)
{
    const bool handled = m_callbacks.input ? m_callbacks.input(input) : false;
    settle();
    return handled;
}

bool TestWindow::simulateMouseMove(Point p, std::optional<MouseButton> pressed)
{
    m_mouse = p;
    MouseMoveEvent e;
    e.position = p;
    e.pressedButton = pressed;
    e.modifiers = m_modifiers;
    return send(e);
}

bool TestWindow::simulateMouseDown(Point p, MouseButton button, Modifiers modifiers, int clickCount)
{
    m_mouse = p;
    MouseDownEvent e;
    e.position = p;
    e.button = button;
    e.modifiers = modifiers;
    e.clickCount = clickCount;
    return send(e);
}

bool TestWindow::simulateMouseUp(Point p, MouseButton button, Modifiers modifiers, int clickCount)
{
    m_mouse = p;
    MouseUpEvent e;
    e.position = p;
    e.button = button;
    e.modifiers = modifiers;
    e.clickCount = clickCount;
    return send(e);
}

bool TestWindow::simulateClick(Point p, MouseButton button, Modifiers modifiers, int clickCount)
{
    simulateMouseMove(p);
    const bool down = simulateMouseDown(p, button, modifiers, clickCount);
    const bool up = simulateMouseUp(p, button, modifiers, clickCount);
    return down || up;
}

bool TestWindow::simulateScroll(Point p, Point delta, Modifiers modifiers)
{
    m_mouse = p;
    ScrollWheelEvent e;
    e.position = p;
    e.delta = delta;
    e.modifiers = modifiers;
    return send(e);
}

bool TestWindow::simulatePinch(Point p, float scale, TouchPhase phase, Modifiers modifiers, PointerKind pointer)
{
    m_mouse = p;
    return send(PinchEvent{p, scale, phase, modifiers, pointer});
}

EventTime TestWindow::clockTime() const
{
    return std::chrono::duration_cast<EventTime>(m_platform.now().time_since_epoch());
}

bool TestWindow::simulateTouchDown(Point p, PointerKind pointer)
{
    m_touchPointer = pointer;
    m_touchAt = p;
    MouseDownEvent e;
    e.position = p;
    e.pointer = pointer;
    e.time = clockTime();
    return send(e);
}

bool TestWindow::simulateTouchMove(Point p)
{
    m_touchAt = p;
    MouseMoveEvent e;
    e.position = p;
    e.pressedButton = MouseButton::Left;
    e.pointer = m_touchPointer;
    e.time = clockTime();
    return send(e);
}

bool TestWindow::simulateTouchUp(Point p)
{
    m_touchAt = p;
    MouseUpEvent e;
    e.position = p;
    e.pointer = m_touchPointer;
    e.time = clockTime();
    return send(e);
}

bool TestWindow::simulateTouchCancel()
{
    MouseUpEvent e;
    e.position = m_touchAt;
    e.pointer = m_touchPointer;
    e.time = clockTime();
    e.cancelled = true;
    return send(e);
}

void TestWindow::simulateTouchDrag(Point from, Point to, std::chrono::milliseconds duration, int steps, bool release)
{
    steps = std::max(1, steps);
    simulateTouchDown(from);
    for (int i = 1; i <= steps; ++i) {
        // Even steps of the clock (the remainder in the last one).
        const auto at = duration * i / steps;
        const auto before = duration * (i - 1) / steps;
        advance(at - before);
        const float f = float(i) / float(steps);
        simulateTouchMove(from + (to - from) * f);
    }
    if (release)
        simulateTouchUp(to);
}

bool TestWindow::simulateTap(Point p)
{
    const bool down = simulateTouchDown(p);
    const bool up = simulateTouchUp(p);
    return down || up;
}

void TestWindow::simulateMouseExit()
{
    m_mouse = { -1e9f, -1e9f };
    send(MouseExitEvent {});
}

bool TestWindow::simulateKeystrokes(std::u16string_view keystrokes)
{
    bool handled = false;
    for (const Keystroke &k : Keystroke::parseSequence(keystrokes)) {
        m_modifiers = k.modifiers;
        KeyDownEvent down;
        down.keystroke = k;
        handled = send(down) || handled;
        KeyUpEvent up;
        up.keystroke = k;
        send(up);
    }
    m_modifiers = {};
    return handled;
}

void TestWindow::simulateTyping(std::u16string_view text)
{
    int i = 0;
    while (i < int(text.size())) {
        const int start = i;
        readCodepoint(text, i);
        Keystroke k;
        k.keyChar = std::u16string(text.substr(std::size_t(start), std::size_t(i - start)));
        k.key = k.keyChar;
        if (k.key == u" ")
            k.key = u"space";
        else if (k.key == u"\n")
            k.key = u"enter";
        KeyDownEvent down;
        down.keystroke = k;
        send(down);
    }
}

InputHandler *TestWindow::inputHandler() const
{
    return m_callbacks.inputHandler ? m_callbacks.inputHandler() : nullptr;
}

bool TestWindow::simulateComposition(std::u16string_view preedit)
{
    InputHandler *h = inputHandler();
    if (!h)
        return false;
    h->replaceAndMarkText(std::nullopt, preedit, std::nullopt);
    settle();
    return true;
}

bool TestWindow::simulateCommit(std::u16string_view text)
{
    InputHandler *h = inputHandler();
    if (!h)
        return false;
    h->replaceText(std::nullopt, text);
    settle();
    return true;
}

Pixel TestWindow::pixel(int x, int y) const
{
    if (x < 0 || y < 0 || x >= m_target.width || y >= m_target.height)
        return {};
    return m_target.at(x, y);
}

// --- TestPlatform

TestPlatform::TestPlatform() = default;
TestPlatform::~TestPlatform() = default;

std::unique_ptr<PlatformWindow> TestPlatform::openWindow(const WindowOptions &options)
{
    return std::make_unique<TestWindow>(*this, options.size, 1);
}

TestWindow &TestPlatform::newWindow(Size size, float scale)
{
    m_windows.push_back(std::make_unique<TestWindow>(*this, size, scale));
    return *m_windows.back();
}

bool TestPlatform::share(const ShareRequest &request)
{
    m_lastShare = request;
    return m_shareSheet;
}

bool TestPlatform::pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done)
{
    m_lastPick = request;
    if (!m_filePicker)
        return false;
    m_pickDone = std::move(done);
    return true;
}

void TestPlatform::answerPick(std::vector<std::string> chosen)
{
    if (!m_pickDone)
        return;
    post([done = std::move(m_pickDone), chosen = std::move(chosen)]() mutable { done(std::move(chosen)); });
    m_pickDone = nullptr;
}

bool TestPlatform::probeMedia(const std::string &source, std::function<void(std::optional<MediaInfo>)> done)
{
    if (!m_probe)
        return false;
    post([info = m_probe(source), done = std::move(done)]() mutable { done(std::move(info)); });
    return true;
}

// --- TestMediaPlayer

TestMediaPlayer::TestMediaPlayer(TestPlatform &platform, std::chrono::milliseconds duration, Size videoSize)
    : m_platform(platform)
    , m_duration(duration)
    , m_videoSize(videoSize)
{
}

TestMediaPlayer::~TestMediaPlayer()
{
    *m_alive = false;
    if (m_end)
        m_platform.cancel(m_end);
}

void TestMediaPlayer::tell(std::function<void(TestMediaPlayer &)> what)
{
    m_platform.post([alive = m_alive, self = this, what = std::move(what)] {
        if (*alive)
            what(*self);
    });
}

std::chrono::milliseconds TestMediaPlayer::position() const
{
    if (m_state != State::Playing)
        return m_position;
    const auto played = std::chrono::duration_cast<std::chrono::milliseconds>(
            (m_platform.now() - m_playingSince) * double(m_rate));
    return std::min(m_duration, m_position + played);
}

void TestMediaPlayer::scheduleEnd()
{
    if (m_end)
        m_platform.cancel(m_end);
    m_end = 0;
    if (m_state != State::Playing || m_duration <= std::chrono::milliseconds(0))
        return;
    const auto left = std::chrono::milliseconds(
            std::max<std::int64_t>(0, std::int64_t(double((m_duration - m_position).count()) / double(m_rate))));
    m_end = m_platform.postDelayed(left, [alive = m_alive, this] {
        if (!*alive)
            return;
        m_end = 0;
        m_position = m_duration;
        setState(State::Ended);
    });
}

void TestMediaPlayer::play()
{
    if (m_state == State::Loading || m_state == State::Failed || m_state == State::Playing)
        return;
    if (m_state == State::Ended)
        m_position = std::chrono::milliseconds(0);
    m_playingSince = m_platform.now();
    setState(State::Playing);
}

void TestMediaPlayer::pause()
{
    if (m_state != State::Playing)
        return;
    m_position = position();
    setState(State::Paused);
}

void TestMediaPlayer::seek(std::chrono::milliseconds to)
{
    m_position = std::clamp(to, std::chrono::milliseconds(0), m_duration);
    m_playingSince = m_platform.now();
    scheduleEnd();
}

void TestMediaPlayer::setRate(float rate)
{
    m_position = position();
    m_playingSince = m_platform.now();
    m_rate = rate > 0 ? rate : 1;
    scheduleEnd();
}

void TestMediaPlayer::setState(State state, std::string error)
{
    m_state = state;
    m_error = std::move(error);
    scheduleEnd();
    tell([](TestMediaPlayer &p) {
        if (p.m_callbacks.stateChanged)
            p.m_callbacks.stateChanged();
    });
}

void TestMediaPlayer::pushFrame(std::shared_ptr<const DecodedImage> frame)
{
    if (!m_framesWanted)
        return; // (not decoded: no view shows it)
    m_frame = std::move(frame);
    tell([](TestMediaPlayer &p) {
        if (p.m_callbacks.frameReady)
            p.m_callbacks.frameReady();
    });
}

void TestPlatform::post(std::function<void()> task)
{
    m_tasks.push_back(std::move(task));
}

TimerId TestPlatform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    const TimerId id = m_nextTimer++;
    m_timers.emplace(id, Timer { m_now + std::max(delay, std::chrono::milliseconds(0)), std::move(task) });
    return id;
}

void TestPlatform::cancel(TimerId timer)
{
    m_timers.erase(timer);
}

void TestPlatform::runUntilParked()
{
    for (int guard = 0; guard < 100000 && !m_tasks.empty(); ++guard) {
        std::function<void()> task = std::move(m_tasks.front());
        m_tasks.pop_front();
        task();
    }
}

void TestPlatform::advanceClock(std::chrono::milliseconds by)
{
    const auto target = m_now + by;
    for (;;) {
        runUntilParked();
        // The earliest due timer (ties in the order they were set).
        auto next = m_timers.end();
        for (auto it = m_timers.begin(); it != m_timers.end(); ++it) {
            if (it->second.due <= target && (next == m_timers.end() || it->second.due < next->second.due))
                next = it;
        }
        if (next == m_timers.end())
            break;
        m_now = std::max(m_now, next->second.due);
        std::function<void()> task = std::move(next->second.task);
        m_timers.erase(next);
        task();
    }
    m_now = target;
    runUntilParked();
}

} // namespace brulion::atrament
