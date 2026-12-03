#pragma once

// The Qt host (docs/ATRAMENT.md D12): Atrament inside today's Qt Quick shell, one view at a time.
//
//   QtPlatform      Atrament's Platform over Qt: the event loop's queue, QTimer, the clipboard
//   AtramentItem    a QQuickItem that is an Atrament window: it draws the window's frame and
//                   turns Qt's mouse, touch, wheel, key, hover and input-method events into
//                   Atrament's, answering the input method's queries from the focused element's
//                   InputHandler.
//
// Touch: the item takes Qt's touch events itself (not the mouse events Qt Quick would make of
// them): the first finger down is Atrament's pointer of kind Touch until it lifts — with the
// event's time, for the fling's velocity — and a TouchCancel or a grab taken away (a Drawer's
// edge, a Flickable around) ends its press as cancelled, which the mouse Qt Quick makes of a touch
// never said. A pen comes as the mouse Qt makes of it, of kind Pen.
//
// The input method sees a field as Qt's own controls show it: the composition (Atrament's marked
// text, which is part of the text) is not in the text Qt is told about, it sits at the caret, and
// Qt's events (a commit with a replacement range, a selection, a new preedit) act on that text.
// The item converts both ways, keeps the input method told about every change of the caret, the
// selection and the text (Android: InputMethodManager.updateSelection, through the
// cursorPositionChanged() signal), makes it forget a composition that ended without it, shows the
// virtual keyboard for a field and hides it when no field has the focus.
//
// Hosted children: Qt Quick items placed over the window's frame — parts of a view Atrament does not
// draw yet (the block editor's foreign rows: a QML delegate over each, docs/ATRAMENT.md "Rows
// Atrament does not draw yet"). A subclass makes them children of the item and places them in
// placeHostedChildren(), called after every frame the window builds, in the same polish: they move
// in the very frame that shows the window's new scroll position, never a frame behind. What they
// measure (a height that moves the window's rows) goes back to the view, whose next frame is then
// built at once, in the same polish (a few in a row at most). The item clips its children to
// itself. Each child takes its own input and keeps Qt Quick's keyboard focus and accessibility
// (its own nodes, after the window's tree among the item's children), with these exceptions:
// * A finger's (or a pen's) drag that starts on a child still scrolls the window, as a Flickable
//   steals a drag from its delegates: the item filters its children's touch events
//   (childMouseEventFilter), the window's touch gesture follows the finger without giving its
//   elements the press (MouseDownEvent::scrollOnly), and once the drag becomes a scroll the item
//   takes the touch — the child's press is cancelled (Qt's ungrab), the content follows the
//   finger, the fling goes on. A child keeping its grab (keepTouchGrab / keepMouseGrab: a slider,
//   a Flickable dragging its own way) keeps the drag; a tap stays the child's. A finger landing on
//   a flinging list stops it and drags it on: that press never reaches the child.
// * The wheel a child does not take reaches the item (Qt Quick's delivery: from the child up), and
//   scrolls the window.
// * A press on the window's own content (not on a child) takes the keyboard back from a child;
//   while a child has it the window counts as inactive (isActive(): no caret drawn).
//
// Frames are built on the GUI thread (in updatePolish), never on Qt Quick's render thread. They are
// drawn by the GPU renderer (qrhirenderer.h) in a QSGRenderNode, inside Qt Quick's own render pass,
// where Qt Quick runs on QRhi; by the CPU renderer into a texture where it does not (the software
// backend), where the GPU renderer fails on the device, or with BRULION_ATRAMENT_RENDERER=cpu.

#include "gpu/gpuframe.h"
#include "raster/raster.h"
#include "ui/platform.h"

#include <QEventPoint>
#include <QImage>
#include <QMargins>
#include <QPointer>
#include <QQuickItem>
#include <QRectF>
#include <QSizeF>

#include <array>
#include <atomic>
#include <functional>
#include <map>
#include <memory>

class QNativeGestureEvent;
class QTimer;

namespace brulion::atrament {

class App;
class AtramentAccessibility;
class FontCollection;
class Window;
struct AnyView;

class QtPlatform final : public Platform {
public:
    QtPlatform();
    ~QtPlatform() override;
    std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &options) override;
    void post(std::function<void()> task) override;
    TimerId postDelayed(std::chrono::milliseconds delay, std::function<void()> task) override;
    void cancel(TimerId timer) override;
    std::chrono::steady_clock::time_point now() const override { return std::chrono::steady_clock::now(); }
    void writeClipboard(std::u16string_view text) override;
    std::optional<std::u16string> readClipboard() override;
    std::chrono::milliseconds doubleClickInterval() const override;
    // QStyleHints::startDragDistance (Qt Quick's Flickable starts at it too).
    float touchSlop() const override;
    // Android: ViewConfiguration.getLongPressTimeout(), when its GestureDetector — and through it
    // Qt's input context — takes a long press; elsewhere QStyleHints::mousePressAndHoldInterval.
    std::chrono::milliseconds longPressInterval() const override;
    // Android: Material's 48 dp (Qt's logical px are dp there); elsewhere none (a mouse's pointer
    // hits the drawn box).
    float minimumHitSize() const override;
    // QDesktopServices::openUrl (the Qt Quick app's way to the browser and the file manager).
    bool openUrl(const std::string &url) override;
    // share(): none (Platform's false) — the app's own AndroidBridge (src/platform/android) shares
    // today, outside Atrament. flingLimits(): Android's defaults, which are ViewConfiguration's.

private:
    QObject *m_context;
    std::map<TimerId, QPointer<QTimer>> m_timers;
    TimerId m_nextTimer = 1;
};

// Loads font files from Qt resources or files into a collection (":/fonts/ui/BrulionInter-Regular.ttf").
int addQtFonts(FontCollection &fonts, const QStringList &paths);

class AtramentItem : public QQuickItem, public PlatformWindow {
    Q_OBJECT
    // The focused field's hints. Qt's Android input context talks only to a focus object that has
    // this property (as Qt Quick's text fields do): without it every call of the keyboard's
    // InputConnection was dropped.
    Q_PROPERTY(Qt::InputMethodHints inputMethodHints READ inputMethodHints NOTIFY inputMethodHintsChanged FINAL)
    // A press takes Qt's keyboard focus (true, the default) or leaves it where it was (a status
    // bar's: a click on it leaves the keyboard in the editor), as Qt's NoFocus | TabFocus policy.
    Q_PROPERTY(bool focusOnPress READ focusOnPress WRITE setFocusOnPress NOTIFY focusOnPressChanged FINAL)
public:
    explicit AtramentItem(QQuickItem *parent = nullptr);
    ~AtramentItem() override;

    // Attaches an Atrament window showing `root` (call once; the item detaches it when destroyed).
    void attach(App &app, const AnyView &root);
    Window *atramentWindow() const { return m_window; }

    // PlatformWindow
    Size contentSize() const override;
    float scaleFactor() const override;
    Point mousePosition() const override { return m_mouse; }
    Modifiers modifiers() const override;
    bool isActive() const override;
    void requestFrame() override;
    // Asked for while a frame is built (a fling's next one), the item is polished when that frame
    // is done: Qt Quick would polish it again at once, in the same pass, with nothing shown between.
    void requestAnimationFrame() override;
    void present(const Scene &scene, Atlas &atlas) override;
    void setCursor(CursorStyle cursor) override;
    // From Qt's style hints (appearanceFromQt), followed through their change signals.
    Appearance appearance() const override;
    // The window's safe-area margins over the item (safeAreaWithin), followed through
    // QWindow::safeAreaMarginsChanged and the item's own moves.
    Edges safeArea() const override;
    void inputStateChanged() override;
    void accessibilityChanged(const std::vector<AccessibilityEvent> &events) override;

    // The accessibility bridge (qtaccessibility.h): the window's semantic tree for Qt's.
    AtramentAccessibility *accessibility() const { return m_accessibility.get(); }

    // The last frame's pixels when the CPU renderer draws (tests, screenshots).
    const QImage &frameImage() const { return m_image; }
    // Whether frames go to the GPU renderer (decided at each frame from the window's graphics API).
    bool usesGpuRenderer() const { return m_gpu; }

    Qt::InputMethodHints inputMethodHints() const;
    bool focusOnPress() const { return m_focusOnPress; }
    void setFocusOnPress(bool on);
    // The virtual keyboard for the focused field, if there is one and the item has Qt's focus.
    void showInputPanel();
    // While an assistive technology moves the focus (not a deliberate activation): a field that
    // takes it opens no keyboard (the accessibility bridge sets it around its Focus action).
    void setAccessibilityFocusing(bool on) { m_accessibilityFocusing = on; }

protected:
    // Hosted children (above): place them over the frame the window just built. A change it
    // makes that moves the window's content asks for a frame as any change does: built at once.
    virtual void placeHostedChildren() { }
    // The Qt Quick item with the keyboard is this one (not a hosted child, not another item).
    bool ownsQtFocus() const;
    bool childMouseEventFilter(QQuickItem *child, QEvent *event) override;

    void updatePolish() override;
    QSGNode *updatePaintNode(QSGNode *old, UpdatePaintNodeData *) override;
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void itemChange(ItemChange change, const ItemChangeData &value) override;
    void mousePressEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseDoubleClickEvent(QMouseEvent *event) override;
    void hoverMoveEvent(QHoverEvent *event) override;
    void hoverLeaveEvent(QHoverEvent *event) override;
    void wheelEvent(QWheelEvent *event) override;
    bool event(QEvent *event) override;
    void touchEvent(QTouchEvent *event) override;
    void touchUngrabEvent() override;
    void mouseUngrabEvent() override;
    void keyPressEvent(QKeyEvent *event) override;
    void keyReleaseEvent(QKeyEvent *event) override;
    void inputMethodEvent(QInputMethodEvent *event) override;

public:
    QVariant inputMethodQuery(Qt::InputMethodQuery query) const override;
    // The queries with an argument (QInputMethod::queryFocusObject): Qt::ImCursorPosition at a
    // point (Android's selection handles, a tap while composing), Qt::ImTextBeforeCursor /
    // Qt::ImTextAfterCursor of a length.
    Q_INVOKABLE QVariant inputMethodQuery(Qt::InputMethodQuery query, const QVariant &argument) const;

Q_SIGNALS:
    // The focused field's caret, selection, composition or text changed (Qt's Android input context
    // connects to a signal of this name and tells the input method).
    void cursorPositionChanged();
    void inputMethodHintsChanged();
    void focusOnPressChanged();

protected:
    void focusInEvent(QFocusEvent *event) override;
    void focusOutEvent(QFocusEvent *event) override;

private:
    bool send(const PlatformInput &input);
    InputHandler *inputHandler() const;
    void showInputPanelAt(Point p);
    int clickCountFor(Point p, MouseButton button, PointerKind pointer);
    // A press or a release of the mouse, a pen or the finger.
    struct PointerButton {
        MouseButton button = MouseButton::Left;
        Point position;
        Modifiers modifiers;
        PointerKind pointer = PointerKind::Mouse;
        EventTime time{};
    };
    static std::optional<PointerButton> pointerButtonFromQt(const QMouseEvent *event);
    // The press sent to the window; false: nothing of the window's took it.
    bool pointerPressed(const PointerButton &press);
    void pointerReleased(const PointerButton &release);
    // One finger of a touch event, as the pointer's press, move or release (the first finger down
    // is the pointer).
    void touchPoint(QTouchEvent *event, const QEventPoint &point, const PointerButton &at);
    void touchMoved(QTouchEvent *event, const QEventPoint &point, const PointerButton &at);
    // Two fingers (docs/ATRAMENT.md "Two fingers"): a second one down starts the pinch, the
    // pinch's fingers step it, the first of them up ends it.
    void startPinch(const QTouchEvent *event, const QEventPoint &second);
    void pinchTouch(const QTouchEvent *event);
    bool sendPinch(TouchPhase phase);
    // The touch ends without its release (cancelled, its grab taken): its press or its pinch.
    void cancelTouch();
    // A touchpad's pinch (Qt's ZoomNativeGesture and its end).
    void nativeGesture(QNativeGestureEvent *event);
    // The press in progress ends without a release (its grab was taken, the touch cancelled).
    void cancelPointer();
    bool gpuAvailable() const;
    void checkGpuRenderer();
    // A finger or a pen on a hosted child (childMouseEventFilter): whether the item takes it now.
    bool filterHostedPoint(QQuickItem *child, QPointerEvent *event, const QEventPoint &point, PointerKind pointer);
    void endHostedTouch(Point p);
    void cancelHostedGrabbers(QPointerEvent *event, const QEventPoint &point);
    bool overHostedChild(Point p) const;
    // A press's focus: Qt's keyboard to this item (or left with the hosted child it is over).
    void takeFocusOnPress(Point p);
    void activeFocusItemChanged();
    // QStyleHints' colour scheme or accessibility hints changed: told to the window.
    void systemAppearanceChanged();
    // The window's safe-area margins changed: told as a resize.
    void safeAreaChanged();
    // The window's signals the item follows (frames swapped, the active focus item, the safe area).
    void followWindow(QQuickWindow *window);

    App *m_app = nullptr;
    Window *m_window = nullptr;
    Point m_mouse { -1e9f, -1e9f };
    // The CPU path.
    RasterRenderer m_renderer;
    RasterTarget m_target;
    QImage m_image;
    bool m_imageDirty = false;
    // The GPU path: the frame waiting for the next sync, the atlas it refers to, and a flag the
    // render thread sets when the renderer cannot draw (then the CPU renderer takes over).
    struct GpuShared {
        std::atomic<bool> failed{false};       // the renderer cannot draw here: the CPU takes over
        std::atomic<bool> lostTextures{false}; // Qt Quick released them: copy the atlas again
    };
    bool m_gpu = false;
    GpuFrameBuilder m_gpuBuilder;
    std::shared_ptr<const GpuFrame> m_gpuFrame;
    bool m_gpuFrameNew = false;
    Atlas *m_atlas = nullptr;
    std::shared_ptr<GpuShared> m_gpuShared = std::make_shared<GpuShared>();
    QMetaObject::Connection m_frameSwapped;
    // Double and triple clicks: Qt reports only doubles.
    std::chrono::steady_clock::time_point m_lastClick;
    Point m_lastClickPos;
    MouseButton m_lastClickButton = MouseButton::Left;
    int m_clickCount = 0;
    // The press in progress (a cancel ends it), and the finger it belongs to (a touch point's id).
    bool m_building = false; // in updatePolish, building a frame
    bool m_frameWanted = false; // a frame was asked for (requestFrame, a fling's next frame)
    bool m_animationFramePosted = false;
    std::optional<MouseButton> m_pressedButton;
    PointerKind m_pressedPointer = PointerKind::Mouse;
    int m_touchId = -1;
    // The two fingers' pinch: their ids, where they were last, their distance at the step before.
    struct TouchPinch {
        std::array<int, 2> ids{-1, -1};
        std::array<Point, 2> at;
        float distance = 0;
        Modifiers modifiers;
    };
    std::optional<TouchPinch> m_pinch;
    bool m_touchResting = false;          // after a pinch: the fingers still down are no one's until the last lifts
    std::optional<Point> m_touchpadPinch; // a touchpad's pinch in progress, at its last step
    // A finger (or a pen) pressed on a hosted child, followed by the window's touch gesture until
    // it scrolls (then the item takes it: m_touchId) or lifts. The last point seen: the filter is
    // asked again for each child the same event is delivered to.
    struct HostedTouch {
        int id = -1;
        PointerKind pointer = PointerKind::Touch;
        QEventPoint::State state = QEventPoint::State::Unknown;
        quint64 timestamp = 0;
        QPointF scenePosition;
    };
    HostedTouch m_hostedTouch;
    bool m_hostedFocus = false; // a hosted child has Qt's keyboard focus
    QMetaObject::Connection m_activeFocusChanged;
    QMetaObject::Connection m_safeAreaChanged;
    std::unique_ptr<AtramentAccessibility> m_accessibility;
    // The input method's view of the focused field, as last told (inputStateChanged).
    struct ImeState {
        std::u16string text;
        InputHandler::Selection selection;
        std::optional<Range> marked;
        std::optional<Rect> bounds;
        bool operator==(const ImeState &) const = default;
    };
    std::uint64_t m_imeFocus = 0; // the focused field the input method knows (Window::focusedId)
    ImeState m_imeState;
    bool m_imeComposing = false;  // the field's marked text is the input method's composition
    bool m_imeForgetting = false; // its events change nothing while it drops a composition
    bool m_accessibilityFocusing = false;
    bool m_focusOnPress = true;
};

// A key event as Atrament's keystroke ("ctrl-shift-a", keyChar the text it types).
Keystroke keystrokeFromQt(int key, Qt::KeyboardModifiers modifiers, const QString &text);

// The window's appearance from QStyleHints: dark from the colour scheme (unknown: light), high
// contrast and reduced motion from its accessibility hints (contrastPreference since Qt 6.10,
// motionPreference since 6.12; each as Qt's platform theme reports it). The text's scale stays 1:
// the app's Theme scales its fonts itself (Theme.fontScale), and through ThemeTokens Atrament's.
Appearance appearanceFromQt(Qt::ColorScheme scheme, Qt::ContrastPreference contrast, Qt::MotionPreference motion);
// How far a window's safe-area margins (QWindow::safeAreaMargins, Qt 6.9) reach into an item at
// `item` (window coordinates) in a window of `window`'s size: each edge's inset, zero where the
// item is clear of the margin, at most the item's size.
Edges safeAreaWithin(QMargins margins, QSizeF window, QRectF item);

} // namespace brulion::atrament
