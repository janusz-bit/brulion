#pragma once
// The Win32 platform's window (win32platform.cpp), for the parts of the platform in other files:
// UI Automation's bridge (win32accessibility.cpp). Private to src/atrament/win32.
#include "gpu/gpupresenter.h"
#include "raster/raster.h"
#include "ui/accessibility.h"
#include "ui/platform.h"
#include "win32/win32dragdrop.h"
#include "win32/win32input.h"
#include "win32/win32platform.h"
#include "win32/win32tsf.h"

#include <windows.h>

#include <cstdint>
#include <memory>
#include <optional>
#include <vector>

namespace brulion::atrament::win32 {

// What a window's UI Automation provider does with its messages and its frames' changes.
class UiaBridge {
public:
    virtual ~UiaBridge() = default;
    // WM_GETOBJECT: the answer (UiaReturnRawElementProvider), or nullopt for Windows' default.
    virtual std::optional<LRESULT> getObject(WPARAM wParam, LPARAM lParam) = 0;
    // A frame's changes of the tree, raised as UIA events.
    virtual void changed(const std::vector<AccessibilityEvent> &events) = 0;
    // The window goes: its providers are disconnected.
    virtual void detach() = 0;
    // The fragment root's provider (an IRawElementProviderSimple, its reference the caller's), the
    // tree turned on — what WM_GETOBJECT hands UI Automation.
    virtual void *root() = 0;
};

class Win32Window final : public PlatformWindow {
public:
    Win32Window(Win32Platform &platform, const WindowOptions &options);
    ~Win32Window() override;

    Size contentSize() const override { return m_size; }
    float scaleFactor() const override { return m_scale; }
    Point mousePosition() const override { return m_mouse; }
    Modifiers modifiers() const override;
    bool isActive() const override { return m_active; }
    void requestFrame() override;
    void requestAnimationFrame() override;
    void present(const Scene &scene, Atlas &atlas) override;
    void setCursor(CursorStyle cursor) override;
    void setTitle(std::u16string_view title) override;
    void inputStateChanged() override;
    bool startDrag(const DragData &data, DropActions allowed) override;
    Appearance appearance() const override;
    void appearanceChangedTo(const Appearance &now);
    void accessibilityChanged(const std::vector<AccessibilityEvent> &events) override;

    HWND hwnd() const { return m_hwnd; }
    bool closed() const { return m_closed; }
    float scale() const { return m_scale; }
    Win32Platform &platform() const { return m_platform; }
    LRESULT handle(UINT message, WPARAM wParam, LPARAM lParam);
    // UI Automation's bridge (win32accessibility.cpp), once the window's tree is exposed.
    void setUiaBridge(std::unique_ptr<UiaBridge> bridge) { m_uia = std::move(bridge); }
    UiaBridge *uiaBridge() const { return m_uia.get(); }
    int gpuFrames() const { return m_gpu.framesPresented(); }
    IDropTarget *dropTarget() const { return m_dropTarget; }

private:
    bool send(const PlatformInput &input) { return m_callbacks.input && m_callbacks.input(input); }
    void drawFrame();
    void blit(HDC dc) const;
    void sizeChanged(int width, int height);
    void mouseMoved(LPARAM lParam);
    void mouseButton(UINT message, WPARAM wParam, LPARAM lParam);
    void wheel(WPARAM wParam, LPARAM lParam, bool horizontal);
    bool keyDown(WPARAM wParam, LPARAM lParam);
    bool keyUp(WPARAM wParam);
    bool typed(char16_t unit);
    bool pointer(UINT message, WPARAM wParam);
    InputHandler *inputHandler() const { return m_callbacks.inputHandler ? m_callbacks.inputHandler() : nullptr; }
    bool composition(LPARAM lParam);
    void placeCandidateWindow();

    Win32Platform &m_platform;
    HWND m_hwnd = nullptr;
    Size m_size;
    float m_scale = 1;
    Point m_mouse{-1, -1};
    bool m_active = false;
    bool m_closed = false;
    bool m_wantFrame = false;
    bool m_framePosted = false;
    bool m_tracking = false;
    TimerId m_animation = 0;
    std::optional<MouseButton> m_pressed;
    std::optional<PointerKind> m_touching; // a finger or a pen down (WM_POINTER)
    ClickCounter m_clicks;
    char16_t m_highSurrogate = 0;
    CursorStyle m_cursor = CursorStyle::Arrow;
    RasterRenderer m_renderer;
    RasterTarget m_target;
    std::vector<std::uint32_t> m_dib;
    int m_dibWidth = 0;
    int m_dibHeight = 0;
    std::unique_ptr<UiaBridge> m_uia;
    std::unique_ptr<TsfDocument> m_tsf;
    IDropTarget *m_dropTarget = nullptr; // (registered with OLE for the window)
    GpuPresenter m_gpu;                  // (frames on the GPU when asked for and possible; the DIB otherwise)
};

} // namespace brulion::atrament::win32
