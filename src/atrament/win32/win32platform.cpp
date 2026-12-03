#include "win32/win32platform.h"

#include "raster/raster.h"
#include "ui/taskqueue.h"
#include "win32/win32input.h"
#include "win32/win32system.h"
#include "win32/win32window_p.h"

#include <windows.h>

// (After windows.h, which it needs.)
#include <dwmapi.h>
#include <imm.h>
#include <ole2.h>
#include <windowsx.h>

#include <algorithm>
#include <cmath>
#include <utility>
#include <vector>

namespace brulion::atrament::win32 {

namespace {

using Clock = std::chrono::steady_clock;

constexpr wchar_t kWindowClass[] = L"AtramentWindow";
constexpr wchar_t kWakeClass[] = L"AtramentWake";
constexpr UINT kFrameMessage = WM_APP + 1; // a window's frame asked for
constexpr UINT kWakeMessage = WM_APP + 2;  // a task posted (to the message-only window)
constexpr UINT_PTR kModalTimer = 1;        // the queue run inside a move or resize loop
constexpr UINT_PTR kDueTimer = 2;          // the wake window's: the queue's next timer, under any loop

float scaleOf(HWND hwnd)
{
    const UINT dpi = GetDpiForWindow(hwnd);
    return dpi ? float(dpi) / USER_DEFAULT_SCREEN_DPI : 1.0f;
}

Modifiers keyboardModifiers()
{
    return modifiersOf([](std::uint32_t vk) { return (GetKeyState(int(vk)) & 0x8000) != 0; });
}

std::u16string lowerCase(std::u16string text)
{
    if (!text.empty())
        CharLowerBuffW(reinterpret_cast<wchar_t *>(text.data()), DWORD(text.size()));
    return text;
}

// The WM_CHARs TranslateMessage queued for the key just pressed: its text (two for a character
// outside the BMP); a dead key's WM_DEADCHAR is taken and types nothing.
std::u16string charsAfterKey(HWND hwnd)
{
    std::u16string text;
    MSG next;
    while (PeekMessageW(&next, hwnd, WM_CHAR, WM_DEADCHAR, PM_NOREMOVE)) {
        PeekMessageW(&next, hwnd, next.message, next.message, PM_REMOVE);
        if (next.message != WM_CHAR)
            break;
        text += char16_t(next.wParam);
    }
    return text;
}

// A string of the input method context's composition (GCS_RESULTSTR, GCS_COMPSTR).
std::u16string compositionString(HIMC context, DWORD which)
{
    const LONG bytes = ImmGetCompositionStringW(context, which, nullptr, 0);
    if (bytes <= 0)
        return {};
    std::u16string text(std::size_t(bytes) / sizeof(char16_t), u'\0');
    ImmGetCompositionStringW(context, which, text.data(), DWORD(bytes));
    return text;
}

Appearance readAppearance()
{
    const auto dword = [](const wchar_t *key, const wchar_t *name) -> std::optional<std::uint32_t> {
        DWORD value = 0;
        DWORD size = sizeof value;
        if (RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, nullptr, &value, &size) != ERROR_SUCCESS)
            return std::nullopt;
        return value;
    };
    HIGHCONTRASTW contrast{sizeof contrast, 0, nullptr};
    SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof contrast, &contrast, 0);
    BOOL animation = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animation, 0);
    return appearanceFrom(
            dword(L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize", L"AppsUseLightTheme"),
            contrast.dwFlags, animation != FALSE, dword(L"Software\\Microsoft\\Accessibility", L"TextScaleFactor"));
}

// The title bar dark or light (DWMWA_USE_IMMERSIVE_DARK_MODE, Windows 10 20H1 and later).
void darkTitleBar(HWND hwnd, bool dark)
{
    const BOOL on = dark ? TRUE : FALSE;
    DwmSetWindowAttribute(hwnd, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &on, sizeof on);
}

} // namespace

// --- the platform's state ----------------------------------------------------------------------

struct Win32Platform::State {
    HINSTANCE instance = nullptr;
    HWND wake = nullptr; // message-only: posted tasks wake the loop, owns the clipboard
    TaskQueue queue;
    std::vector<Win32Window *> windows;
    bool quit = false;
    int quitCode = 0;
    Appearance appearance;

    void runDue() { queue.runDue(Clock::now()); }
    bool quitWhenAllClosed = false;
    bool allClosed() const
    {
        return std::none_of(windows.begin(), windows.end(), [](const Win32Window *w) { return !w->closed(); });
    }
    // The due tasks, then a timer of the wake window's for the next one: whatever loop gets the
    // thread's messages — this platform's, Qt's dispatcher for the app's QtCore code, a modal one
    // (DoDragDrop, a dialog) — runs the queue's timers on time.
    void runDueAndArm()
    {
        runDue();
        const auto most = std::chrono::hours(1);
        const std::chrono::milliseconds next = queue.untilNext(most, Clock::now());
        if (next < most)
            SetTimer(wake, kDueTimer, UINT(std::max<std::int64_t>(1, next.count())), nullptr);
        else
            KillTimer(wake, kDueTimer);
    }
};

namespace {

LRESULT CALLBACK windowProc(HWND hwnd, UINT message, WPARAM wParam, LPARAM lParam)
{
    if (message == WM_NCCREATE) {
        const auto *create = reinterpret_cast<const CREATESTRUCTW *>(lParam);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(create->lpCreateParams));
    }
    auto *window = reinterpret_cast<Win32Window *>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    if (!window || window->hwnd() != hwnd)
        return DefWindowProcW(hwnd, message, wParam, lParam);
    return window->handle(message, wParam, lParam);
}

LRESULT CALLBACK wakeProc(HWND hwnd, UINT message, WPARAM wParam, LPARAM lParam)
{
    // (Posted tasks and due timers under any other loop — Qt's, a menu's, a message box's — run here;
    // the platform's own loop runs them after each round too.)
    if (message == kWakeMessage || (message == WM_TIMER && wParam == kDueTimer)) {
        if (auto *state = reinterpret_cast<Win32Platform::State *>(GetWindowLongPtrW(hwnd, GWLP_USERDATA)))
            state->runDueAndArm();
        return 0;
    }
    return DefWindowProcW(hwnd, message, wParam, lParam);
}

} // namespace

Win32Window::Win32Window(Win32Platform &platform, const WindowOptions &options)
    : m_platform(platform), m_size(options.size)
{
    Win32Platform::State &s = *platform.m_state;
    const std::wstring title(options.title.begin(), options.title.end());
    m_hwnd = CreateWindowExW(0, kWindowClass, title.c_str(), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT,
                             CW_USEDEFAULT, CW_USEDEFAULT, nullptr, nullptr, s.instance, this);
    m_scale = scaleOf(m_hwnd);
    // The client area at the size asked for (logical px), at the monitor's scale.
    RECT r{0, 0, LONG(std::lround(options.size.width * m_scale)), LONG(std::lround(options.size.height * m_scale))};
    AdjustWindowRectExForDpi(&r, WS_OVERLAPPEDWINDOW, FALSE, 0, GetDpiForWindow(m_hwnd));
    SetWindowPos(m_hwnd, nullptr, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    s.windows.push_back(this);
    TsfHost tsf;
    tsf.hwnd = m_hwnd;
    tsf.handler = [this] { return inputHandler(); };
    tsf.toScreen = [this](Rect bounds) {
        POINT origin{0, 0};
        ClientToScreen(m_hwnd, &origin);
        return RECT{origin.x + LONG(std::floor(bounds.left() * m_scale)),
                    origin.y + LONG(std::floor(bounds.top() * m_scale)),
                    origin.x + LONG(std::ceil(bounds.right() * m_scale)),
                    origin.y + LONG(std::ceil(bounds.bottom() * m_scale))};
    };
    m_tsf = std::make_unique<TsfDocument>(std::move(tsf));
    DropTargetHost drop;
    drop.hwnd = m_hwnd;
    drop.scale = [this] { return m_scale; };
    drop.callbacks = [this]() -> const Callbacks & { return m_callbacks; };
    m_dropTarget = makeDropTarget(std::move(drop));
    RegisterDragDrop(m_hwnd, m_dropTarget);
    darkTitleBar(m_hwnd, s.appearance.dark);
    ShowWindow(m_hwnd, SW_SHOWNORMAL);
}

Win32Window::~Win32Window()
{
    Win32Platform::State &s = *m_platform.m_state;
    std::erase(s.windows, this);
    if (m_animation)
        m_platform.cancel(m_animation);
    if (m_uia)
        m_uia->detach();
    m_tsf.reset();
    m_gpu.reset();
    RevokeDragDrop(m_hwnd);
    if (m_dropTarget)
        m_dropTarget->Release();
    SetWindowLongPtrW(m_hwnd, GWLP_USERDATA, 0);
    DestroyWindow(m_hwnd);
}

void Win32Window::requestFrame()
{
    m_wantFrame = true;
    if (m_framePosted)
        return;
    m_framePosted = true;
    PostMessageW(m_hwnd, kFrameMessage, 0, 0);
}

void Win32Window::requestAnimationFrame()
{
    // (The next refresh, about 16 ms on: the window does not spin.)
    if (m_animation)
        return;
    m_animation = m_platform.postDelayed(std::chrono::milliseconds(16), [this] {
        m_animation = 0;
        requestFrame();
    });
}

void Win32Window::drawFrame()
{
    m_framePosted = false;
    if (!m_wantFrame)
        return;
    m_wantFrame = false;
    if (m_callbacks.frame)
        m_callbacks.frame();
}

void Win32Window::present(const Scene &scene, Atlas &atlas)
{
    RECT client;
    GetClientRect(m_hwnd, &client);
    const int w = std::max(1, int(client.right - client.left));
    const int h = std::max(1, int(client.bottom - client.top));
    // The GPU renderer first (BRULION_ATRAMENT_RENDERER=gpu, where it is built and an adapter is);
    // false: this frame through the DIB.
    if (m_gpu.present(NativeSurface{NativeSurface::Win32{GetModuleHandleW(nullptr), m_hwnd}}, scene, atlas, w, h,
                      white())) {
        m_dib.clear(); // (WM_PAINT has no DIB to repaint: the swap chain shows the frame)
        ValidateRect(m_hwnd, nullptr);
        ++m_platform.m_frames;
        return;
    }
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, white());
    m_dib.resize(std::size_t(w) * std::size_t(h));
    m_dibWidth = w;
    m_dibHeight = h;
    copyToDib(m_target, m_dib.data(), w * 4);
    if (HDC dc = GetDC(m_hwnd)) {
        blit(dc);
        ReleaseDC(m_hwnd, dc);
    }
    ValidateRect(m_hwnd, nullptr);
    ++m_platform.m_frames;
}

void Win32Window::blit(HDC dc) const
{
    if (m_dib.empty())
        return;
    BITMAPINFO info{};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = m_dibWidth;
    info.bmiHeader.biHeight = -m_dibHeight; // (top-down)
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    SetDIBitsToDevice(dc, 0, 0, DWORD(m_dibWidth), DWORD(m_dibHeight), 0, 0, 0, UINT(m_dibHeight), m_dib.data(), &info,
                      DIB_RGB_COLORS);
}

void Win32Window::setCursor(CursorStyle cursor)
{
    if (cursor == m_cursor)
        return;
    m_cursor = cursor;
    POINT p;
    GetCursorPos(&p);
    if (WindowFromPoint(p) == m_hwnd)
        SetCursor(cursorIdOf(cursor) ? LoadCursorW(nullptr, MAKEINTRESOURCEW(cursorIdOf(cursor))) : nullptr);
}

void Win32Window::setTitle(std::u16string_view title)
{
    const std::wstring t(title.begin(), title.end());
    SetWindowTextW(m_hwnd, t.c_str());
}

void Win32Window::sizeChanged(int width, int height)
{
    m_size = {float(width) / m_scale, float(height) / m_scale};
    if (m_callbacks.resized)
        m_callbacks.resized();
    requestFrame();
}

void Win32Window::mouseMoved(LPARAM lParam)
{
    if (!m_tracking) {
        TRACKMOUSEEVENT track{sizeof track, TME_LEAVE, m_hwnd, 0};
        m_tracking = TrackMouseEvent(&track);
    }
    m_mouse = logicalPoint(GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam), m_scale);
    MouseMoveEvent e;
    e.position = m_mouse;
    e.pressedButton = m_pressed;
    e.modifiers = keyboardModifiers();
    e.time = EventTime(GetMessageTime());
    send(e);
}

void Win32Window::mouseButton(UINT message, WPARAM wParam, LPARAM lParam)
{
    const auto b = buttonOf(message, GET_XBUTTON_WPARAM(wParam));
    if (!b)
        return;
    const int x = GET_X_LPARAM(lParam);
    const int y = GET_Y_LPARAM(lParam);
    m_mouse = logicalPoint(x, y, m_scale);
    const EventTime time(GetMessageTime());
    if (b->down) {
        SetCapture(m_hwnd);
        m_pressed = b->button;
        MouseDownEvent e;
        e.button = b->button;
        e.position = m_mouse;
        e.modifiers = keyboardModifiers();
        e.clickCount = m_clicks.press(
                {float(x), float(y)}, b->button, Clock::now(), std::chrono::milliseconds(GetDoubleClickTime()),
                {float(GetSystemMetrics(SM_CXDOUBLECLK)), float(GetSystemMetrics(SM_CYDOUBLECLK))});
        e.time = time;
        send(e);
        return;
    }
    if (m_pressed == b->button) {
        m_pressed.reset();
        ReleaseCapture();
    }
    MouseUpEvent e;
    e.button = b->button;
    e.position = m_mouse;
    e.modifiers = keyboardModifiers();
    e.clickCount = std::max(1, m_clicks.count);
    e.time = time;
    send(e);
}

void Win32Window::wheel(WPARAM wParam, LPARAM lParam, bool horizontal)
{
    POINT p{GET_X_LPARAM(lParam), GET_Y_LPARAM(lParam)}; // (screen coordinates)
    ScreenToClient(m_hwnd, &p);
    UINT lines = 3;
    SystemParametersInfoW(horizontal ? SPI_GETWHEELSCROLLCHARS : SPI_GETWHEELSCROLLLINES, 0, &lines, 0);
    ScrollWheelEvent e;
    e.position = logicalPoint(p.x, p.y, m_scale);
    e.delta = wheelDelta(GET_WHEEL_DELTA_WPARAM(wParam), horizontal, lines, m_size.height);
    e.modifiers = keyboardModifiers();
    send(e);
}

bool Win32Window::keyDown(WPARAM wParam, LPARAM lParam)
{
    KeyPress key;
    key.vk = std::uint32_t(wParam);
    // (The high bit marks a dead key.)
    const UINT base = MapVirtualKeyW(UINT(wParam), MAPVK_VK_TO_CHAR) & 0x7fffffff;
    key.base = base ? lowerCase(std::u16string(1, char16_t(base)))[0] : 0;
    key.modifiers = keyboardModifiers();
    key.text = charsAfterKey(m_hwnd);
    key.lowerText = lowerCase(key.text);
    KeyDownEvent e;
    e.keystroke = keystrokeOf(key);
    e.isRepeat = (lParam & (1 << 30)) != 0;
    return send(e);
}

bool Win32Window::keyUp(WPARAM wParam)
{
    KeyPress key;
    key.vk = std::uint32_t(wParam);
    const UINT base = MapVirtualKeyW(UINT(wParam), MAPVK_VK_TO_CHAR) & 0x7fffffff;
    key.base = base ? lowerCase(std::u16string(1, char16_t(base)))[0] : 0;
    key.modifiers = keyboardModifiers();
    return send(KeyUpEvent{keystrokeOf(key)});
}

bool Win32Window::typed(char16_t unit)
{
    // A WM_CHAR no key press took (another program's, an input method's): typed as itself.
    if (unit >= 0xd800 && unit < 0xdc00) {
        m_highSurrogate = unit;
        return true;
    }
    std::u16string text;
    if (unit >= 0xdc00 && unit < 0xe000 && m_highSurrogate)
        text += std::exchange(m_highSurrogate, char16_t(0));
    text += unit;
    KeyPress key;
    key.vk = VK_PACKET;
    key.text = text;
    key.lowerText = lowerCase(text);
    return send(KeyDownEvent{keystrokeOf(key), false});
}

void Win32Window::inputStateChanged()
{
    // The input method only where text is typed (not into a password); its window by the caret.
    InputHandler *handler = inputHandler();
    const bool takesText = handler && handler->purpose() != InputHandler::Purpose::Password;
    ImmAssociateContextEx(m_hwnd, nullptr, takesText ? IACE_DEFAULT : 0);
    if (m_tsf)
        m_tsf->inputStateChanged(takesText);
    if (takesText)
        placeCandidateWindow();
}

void Win32Window::placeCandidateWindow()
{
    InputHandler *handler = inputHandler();
    const auto rect = handler ? candidateRect(*handler, m_scale) : std::nullopt;
    if (!rect)
        return;
    HIMC context = ImmGetContext(m_hwnd);
    if (!context)
        return;
    const RECT exclude{LONG(rect->left()), LONG(rect->top()), LONG(std::ceil(rect->right())),
                       LONG(std::ceil(rect->bottom()))};
    COMPOSITIONFORM form{CFS_EXCLUDE, {exclude.left, exclude.top}, exclude};
    ImmSetCompositionWindow(context, &form);
    CANDIDATEFORM candidate{0, CFS_EXCLUDE, {exclude.left, exclude.bottom}, exclude};
    ImmSetCandidateWindow(context, &candidate);
    ImmReleaseContext(m_hwnd, context);
}

bool Win32Window::composition(LPARAM lParam)
{
    InputHandler *handler = inputHandler();
    HIMC context = handler ? ImmGetContext(m_hwnd) : nullptr;
    if (!context)
        return false;
    ImeComposition c;
    if (lParam & GCS_RESULTSTR)
        c.result = compositionString(context, GCS_RESULTSTR);
    // (No flags: the composition was emptied — Escape.)
    if ((lParam & GCS_COMPSTR) || !(lParam & GCS_RESULTSTR))
        c.composing = compositionString(context, GCS_COMPSTR);
    if (lParam & GCS_CURSORPOS)
        c.cursor = ImmGetCompositionStringW(context, GCS_CURSORPOS, nullptr, 0);
    if (lParam & GCS_COMPATTR) {
        // (One byte a character of the composition: its clauses' states.)
        const LONG bytes = ImmGetCompositionStringW(context, GCS_COMPATTR, nullptr, 0);
        if (bytes > 0) {
            std::vector<std::uint8_t> attributes(static_cast<std::size_t>(bytes));
            ImmGetCompositionStringW(context, GCS_COMPATTR, attributes.data(), DWORD(bytes));
            c.target = targetClause(attributes);
        }
    }
    ImmReleaseContext(m_hwnd, context);
    applyComposition(*handler, c);
    placeCandidateWindow();
    return true;
}

bool Win32Window::startDrag(const DragData &data, DropActions allowed)
{
    // (Inside the press that began it: OLE's modal loop runs until the drop or Escape.)
    if (!(GetKeyState(VK_LBUTTON) & 0x8000) && !(GetKeyState(VK_RBUTTON) & 0x8000))
        return false;
    ReleaseCapture();
    m_pressed.reset();
    dragOut(data, allowed);
    return true;
}

Appearance Win32Window::appearance() const
{
    return m_platform.appearance();
}

void Win32Window::appearanceChangedTo(const Appearance &now)
{
    darkTitleBar(m_hwnd, now.dark);
    if (m_callbacks.appearanceChanged)
        m_callbacks.appearanceChanged();
}

Modifiers Win32Window::modifiers() const
{
    return keyboardModifiers();
}

void Win32Window::accessibilityChanged(const std::vector<AccessibilityEvent> &events)
{
    if (m_uia)
        m_uia->changed(events);
}

bool Win32Window::pointer(UINT message, WPARAM wParam)
{
    const UINT32 id = GET_POINTERID_WPARAM(wParam);
    POINTER_INPUT_TYPE type = PT_POINTER;
    POINTER_INFO info{};
    if (!GetPointerType(id, &type) || !GetPointerInfo(id, &info))
        return false;
    const auto kind = pointerKindOf(type);
    if (!kind)
        return false; // (the mouse and the touchpad: their mouse messages)
    POINT p = info.ptPixelLocation;
    ScreenToClient(m_hwnd, &p);
    m_mouse = logicalPoint(p.x, p.y, m_scale);
    const EventTime time(info.dwTime);
    const Modifiers modifiers = keyboardModifiers();
    if (message == WM_POINTERDOWN) {
        m_touching = kind;
        MouseDownEvent e;
        e.position = m_mouse;
        e.modifiers = modifiers;
        e.clickCount =
                m_clicks.press({float(p.x), float(p.y)}, MouseButton::Left, Clock::now(),
                               std::chrono::milliseconds(GetDoubleClickTime()),
                               {float(GetSystemMetrics(SM_CXDOUBLECLK)), float(GetSystemMetrics(SM_CYDOUBLECLK))});
        e.pointer = *kind;
        e.time = time;
        send(e);
        return true;
    }
    if (message == WM_POINTERUP || message == WM_POINTERCAPTURECHANGED) {
        if (!m_touching)
            return true;
        m_touching.reset();
        MouseUpEvent e;
        e.position = m_mouse;
        e.modifiers = modifiers;
        e.clickCount = std::max(1, m_clicks.count);
        e.pointer = *kind;
        e.time = time;
        // (The system took the pointer: no release over anything.)
        e.cancelled = message == WM_POINTERCAPTURECHANGED || (info.pointerFlags & POINTER_FLAG_CANCELED);
        send(e);
        return true;
    }
    // WM_POINTERUPDATE: a drag while in contact, a pen hovering otherwise.
    MouseMoveEvent e;
    e.position = m_mouse;
    if (info.pointerFlags & POINTER_FLAG_INCONTACT)
        e.pressedButton = MouseButton::Left;
    e.modifiers = modifiers;
    e.pointer = *kind;
    e.time = time;
    send(e);
    return true;
}

LRESULT Win32Window::handle(UINT message, WPARAM wParam, LPARAM lParam)
{
    switch (message) {
    case kFrameMessage: drawFrame(); return 0;
    case WM_GETOBJECT:
        if (m_uia) {
            if (const auto answer = m_uia->getObject(wParam, lParam))
                return *answer;
        }
        break;
    case WM_PAINT: {
        PAINTSTRUCT paint;
        HDC dc = BeginPaint(m_hwnd, &paint);
        blit(dc);
        EndPaint(m_hwnd, &paint);
        if (m_dib.empty())
            requestFrame();
        return 0;
    }
    case WM_PRINTCLIENT: blit(reinterpret_cast<HDC>(wParam)); return 0; // (PrintWindow: a screenshot)
    case WM_ERASEBKGND: return 1;
    case WM_SETTINGCHANGE:
    case WM_SYSCOLORCHANGE: m_platform.settingsChanged(); break;
    case WM_SIZE:
        if (wParam != SIZE_MINIMIZED)
            sizeChanged(LOWORD(lParam), HIWORD(lParam));
        return 0;
    case WM_DPICHANGED: {
        m_scale = float(HIWORD(wParam)) / USER_DEFAULT_SCREEN_DPI;
        const auto *r = reinterpret_cast<const RECT *>(lParam);
        SetWindowPos(m_hwnd, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top,
                     SWP_NOZORDER | SWP_NOACTIVATE);
        RECT client;
        GetClientRect(m_hwnd, &client);
        sizeChanged(client.right, client.bottom);
        return 0;
    }
    case WM_ENTERSIZEMOVE: SetTimer(m_hwnd, kModalTimer, 10, nullptr); return 0;
    case WM_EXITSIZEMOVE: KillTimer(m_hwnd, kModalTimer); return 0;
    case WM_TIMER:
        if (wParam == kModalTimer)
            m_platform.m_state->runDue();
        return 0;
    // A finger and a pen (WM_POINTER); the mouse messages Windows makes of them are not given twice.
    case WM_POINTERDOWN:
    case WM_POINTERUPDATE:
    case WM_POINTERUP:
    case WM_POINTERCAPTURECHANGED:
        if (pointer(message, wParam))
            return 0;
        break;
    case WM_MOUSEMOVE:
        if (!madeFromTouchOrPen(std::uintptr_t(GetMessageExtraInfo())))
            mouseMoved(lParam);
        return 0;
    case WM_MOUSELEAVE: {
        m_tracking = false;
        MouseExitEvent e;
        e.position = m_mouse;
        e.modifiers = keyboardModifiers();
        send(e);
        return 0;
    }
    case WM_LBUTTONDOWN:
    case WM_LBUTTONUP:
    case WM_RBUTTONDOWN:
    case WM_RBUTTONUP:
    case WM_MBUTTONDOWN:
    case WM_MBUTTONUP:
        if (!madeFromTouchOrPen(std::uintptr_t(GetMessageExtraInfo())))
            mouseButton(message, wParam, lParam);
        return 0;
    case WM_XBUTTONDOWN:
    case WM_XBUTTONUP: mouseButton(message, wParam, lParam); return TRUE;
    case WM_MOUSEWHEEL: wheel(wParam, lParam, false); return 0;
    case WM_MOUSEHWHEEL: wheel(wParam, lParam, true); return 0;
    case WM_SETCURSOR:
        if (LOWORD(lParam) == HTCLIENT) {
            const std::uint32_t id = cursorIdOf(m_cursor);
            SetCursor(id ? LoadCursorW(nullptr, MAKEINTRESOURCEW(id)) : nullptr);
            return TRUE;
        }
        break;
    // The input method: its composition drawn in the field (marked), its candidates by it.
    case WM_IME_SETCONTEXT:
        if (inputHandler())
            lParam &= ~LPARAM(ISC_SHOWUICOMPOSITIONWINDOW);
        break;
    case WM_IME_STARTCOMPOSITION:
        if (!inputHandler())
            break;
        placeCandidateWindow();
        return 0;
    case WM_IME_COMPOSITION:
        if (composition(lParam))
            return 0; // (no WM_IME_CHAR: the result is in)
        break;
    case WM_IME_ENDCOMPOSITION:
        if (InputHandler *handler = inputHandler()) {
            endComposition(*handler);
            return 0;
        }
        break;
    case WM_KEYDOWN:
        if (wParam == VK_PROCESSKEY)
            break; // (a key the input method took)
        keyDown(wParam, lParam);
        return 0;
    case WM_SYSKEYDOWN:
        // (Alt+F4, Alt+Space and F10 go on to Windows unless a view took them.)
        if (keyDown(wParam, lParam))
            return 0;
        break;
    case WM_KEYUP: keyUp(wParam); return 0;
    case WM_SYSKEYUP:
        if (keyUp(wParam))
            return 0;
        break;
    case WM_CHAR: typed(char16_t(wParam)); return 0;
    case WM_SYSCHAR:
        if (wParam == VK_SPACE)
            break; // (the window menu)
        return 0;  // (no beep: there is no menu bar)
    case WM_SETFOCUS:
    case WM_KILLFOCUS:
        m_active = message == WM_SETFOCUS;
        if (m_callbacks.activeChanged)
            m_callbacks.activeChanged(m_active);
        return 0;
    case WM_CLOSE:
        m_closed = true;
        if (m_callbacks.closed)
            m_callbacks.closed();
        if (m_platform.m_state->quitWhenAllClosed && m_platform.m_state->allClosed())
            PostQuitMessage(0);
        return 0; // (destroyed with the PlatformWindow)
    default: break;
    }
    return DefWindowProcW(m_hwnd, message, wParam, lParam);
}

// --- Win32Platform ------------------------------------------------------------------------------

Win32Platform::Win32Platform() : m_state(std::make_unique<State>()) { }

Win32Platform::~Win32Platform()
{
    if (m_state->wake)
        DestroyWindow(m_state->wake);
    OleUninitialize();
}

std::unique_ptr<Win32Platform> Win32Platform::create()
{
    // (Already set by a manifest or an earlier call: kept.)
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    // (OLE on this, the UI thread: drag and drop, and the apartment TSF and UIA expect.)
    OleInitialize(nullptr);
    std::unique_ptr<Win32Platform> platform(new Win32Platform());
    State &s = *platform->m_state;
    s.instance = GetModuleHandleW(nullptr);
    WNDCLASSEXW window{};
    window.cbSize = sizeof window;
    window.style = CS_HREDRAW | CS_VREDRAW; // (no CS_DBLCLKS: the clicks are counted here)
    window.lpfnWndProc = windowProc;
    window.hInstance = s.instance;
    window.hCursor = nullptr; // (WM_SETCURSOR sets it)
    window.lpszClassName = kWindowClass;
    WNDCLASSEXW wake{};
    wake.cbSize = sizeof wake;
    wake.lpfnWndProc = wakeProc;
    wake.hInstance = s.instance;
    wake.lpszClassName = kWakeClass;
    const auto registered = [&s](const WNDCLASSEXW &c) {
        WNDCLASSEXW existing{};
        return RegisterClassExW(&c) || GetClassInfoExW(s.instance, c.lpszClassName, &existing);
    };
    if (!registered(window) || !registered(wake))
        return nullptr;
    s.wake = CreateWindowExW(0, kWakeClass, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, s.instance, nullptr);
    if (!s.wake)
        return nullptr;
    SetWindowLongPtrW(s.wake, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(&s));
    s.appearance = readAppearance();
    return platform;
}

Appearance Win32Platform::appearance() const
{
    return m_state->appearance;
}

void Win32Platform::settingsChanged()
{
    const Appearance now = readAppearance();
    if (now == m_state->appearance)
        return;
    m_state->appearance = now;
    for (Win32Window *w : m_state->windows)
        w->appearanceChangedTo(now);
}

std::unique_ptr<PlatformWindow> Win32Platform::openWindow(const WindowOptions &options)
{
    return std::make_unique<Win32Window>(*this, options);
}

void Win32Platform::post(std::function<void()> task)
{
    if (m_state->queue.post(std::move(task)))
        PostMessageW(m_state->wake, kWakeMessage, 0, 0);
}

TimerId Win32Platform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    const TimerId id = m_state->queue.schedule(Clock::now(), delay, std::move(task));
    PostMessageW(m_state->wake, kWakeMessage, 0, 0); // (its timer set by the loop's thread)
    return id;
}

void Win32Platform::cancel(TimerId timer)
{
    m_state->queue.cancel(timer);
}

bool Win32Platform::pickFiles(const FilePickRequest &request, std::function<void(std::vector<std::string>)> done)
{
    // (Never inside the call: the dialog is modal, the caller may be in the middle of an event.)
    post([this, request, done = std::move(done)] {
        HWND owner = GetActiveWindow();
        if (!owner && !m_state->windows.empty())
            owner = m_state->windows.front()->hwnd();
        done(showFileDialog(owner, request));
    });
    return true;
}

std::optional<DecodedImage> Win32Platform::decodeImage(std::span<const std::uint8_t> bytes, int maxSide)
{
    return decodeWithWic(bytes, maxSide);
}

bool Win32Platform::openUrl(const std::string &url)
{
    return shellOpen(url);
}

std::chrono::milliseconds Win32Platform::doubleClickInterval() const
{
    return std::chrono::milliseconds(GetDoubleClickTime());
}

namespace {

// The clipboard is shared with every program: one holding it open is waited for a little.
bool openClipboard(HWND owner)
{
    for (int attempt = 0; attempt < 10; ++attempt) {
        if (OpenClipboard(owner))
            return true;
        Sleep(2);
    }
    return false;
}

} // namespace

void Win32Platform::writeClipboard(std::u16string_view text)
{
    if (!openClipboard(m_state->wake))
        return;
    EmptyClipboard();
    if (HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, (text.size() + 1) * sizeof(char16_t))) {
        auto *data = static_cast<char16_t *>(GlobalLock(memory));
        std::copy(text.begin(), text.end(), data);
        data[text.size()] = 0;
        GlobalUnlock(memory);
        if (!SetClipboardData(CF_UNICODETEXT, memory))
            GlobalFree(memory);
    }
    CloseClipboard();
}

std::optional<std::u16string> Win32Platform::readClipboard()
{
    if (!IsClipboardFormatAvailable(CF_UNICODETEXT) || !openClipboard(m_state->wake))
        return std::nullopt;
    std::optional<std::u16string> text;
    if (HANDLE memory = GetClipboardData(CF_UNICODETEXT)) {
        if (const auto *data = static_cast<const char16_t *>(GlobalLock(memory))) {
            const std::size_t most = GlobalSize(memory) / sizeof(char16_t);
            text = std::u16string(data, std::find(data, data + most, char16_t(0)));
            GlobalUnlock(memory);
        }
    }
    CloseClipboard();
    return text;
}

bool Win32Platform::round(std::chrono::milliseconds wait)
{
    State &s = *m_state;
    const auto timeout = s.queue.untilNext(wait, Clock::now());
    MsgWaitForMultipleObjectsEx(0, nullptr, DWORD(timeout.count()), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    MSG msg;
    while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT) {
            s.quit = true;
            s.quitCode = int(msg.wParam);
            return false;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    s.runDue();
    return true;
}

bool Win32Platform::runUntil(const std::function<bool()> &done, std::chrono::milliseconds timeout)
{
    const auto deadline = Clock::now() + timeout;
    while (!done()) {
        const auto left = std::chrono::ceil<std::chrono::milliseconds>(deadline - Clock::now());
        if (left.count() <= 0 || !round(std::min(left, std::chrono::milliseconds(100))))
            return done();
    }
    return true;
}

int Win32Platform::run()
{
    const State &s = *m_state;
    const bool allClosed = runUntil([&s] { return s.allClosed(); }, std::chrono::hours(24 * 365));
    return s.quit ? s.quitCode : allClosed ? 0 : 1;
}

void Win32Platform::quitWhenAllClosed()
{
    m_state->quitWhenAllClosed = true;
}

IDropTarget *Win32Platform::dropTargetOf(const PlatformWindow &window)
{
    const auto *w = dynamic_cast<const Win32Window *>(&window);
    IDropTarget *target = w ? w->dropTarget() : nullptr;
    if (target)
        target->AddRef();
    return target;
}

int Win32Platform::gpuFramesPresented(const PlatformWindow &window)
{
    const auto *w = dynamic_cast<const Win32Window *>(&window);
    return w ? w->gpuFrames() : 0;
}

void *Win32Platform::handleOf(const PlatformWindow &window)
{
    const auto *w = dynamic_cast<const Win32Window *>(&window);
    return w ? w->hwnd() : nullptr;
}

} // namespace brulion::atrament::win32
