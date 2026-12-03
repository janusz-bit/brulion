#include "qthost.h"

#include "qrhirenderer.h"
#include "qtaccessibility.h"
#include "text/fonts.h"
#include "ui/app.h"
#include "ui/window.h"

#include <QAccessibilityHints>
#include <QClipboard>
#include <QCoreApplication>
#include <QCursor>
#include <QDesktopServices>
#include <QFile>
#include <QGuiApplication>
#include <QInputMethod>
#include <QInputMethodEvent>
#include <QKeyEvent>
#include <QLoggingCategory>
#include <QMouseEvent>
#include <QQuickWindow>
#include <QSGImageNode>
#include <QSGRenderNode>
#include <QSGRendererInterface>
#include <QStyleHints>
#include <QTimer>
#include <QTouchEvent>
#include <QUrl>
#include <QWheelEvent>
#include <QtGui/private/qpointingdevice_p.h>
#include <rhi/qrhi.h>

#include <algorithm>
#include <cmath>

#ifdef Q_OS_ANDROID
#include <QJniObject>
#endif

namespace brulion::atrament {

// A finger's scrolls and flings (QT_LOGGING_RULES="brulion.atrament.touch.debug=true"): what the
// device measured — the release velocity, the fling's distance and duration, its frames.
Q_LOGGING_CATEGORY(lcAtramentTouch, "brulion.atrament.touch", QtWarningMsg)

namespace {

// The GPU renderer inside Qt Quick's render pass: the frame and the atlas pages come in the sync
// (updatePaintNode, the GUI thread waiting), uploads are recorded in prepare() before the pass,
// the draws in render(). The node is the item's size and draws nothing outside it; it uses only
// QRhi (no native API calls) and no depth buffer — Qt Quick then draws the window back to front.
class AtramentRenderNode final : public QSGRenderNode {
public:
    template<typename Shared>
    explicit AtramentRenderNode(std::shared_ptr<Shared> shared)
        : m_failed(std::shared_ptr<std::atomic<bool>>(shared, &shared->failed))
        , m_lostTextures(std::shared_ptr<std::atomic<bool>>(shared, &shared->lostTextures))
    { }

    QRhiRenderer renderer;
    QRectF bounds;
    float scale = 1;

    void prepare() override
    {
        QRhiRenderTarget *rt = renderTarget();
        QRhiCommandBuffer *cb = commandBuffer();
        m_ready = false;
        if (!rt || !cb)
            return;
        // The frame's device pixels → the item's logical pixels → Qt Quick's clip space.
        QMatrix4x4 transform = *projectionMatrix() * *matrix();
        transform.scale(1 / scale, 1 / scale);
        m_ready = renderer.prepare(rt->rhi(), cb, rt->renderPassDescriptor(), rt->sampleCount(), transform,
                                   float(inheritedOpacity()));
        if (!m_ready)
            m_failed->store(true);
    }

    void render(const RenderState *state) override
    {
        if (!m_ready)
            return;
        std::optional<std::array<int, 4>> scissor;
        if (state->scissorEnabled()) {
            const QRect r = state->scissorRect();
            scissor = std::array<int, 4>{r.x(), r.y(), r.width(), r.height()};
        }
        renderer.render(commandBuffer(), renderTarget()->pixelSize(), scissor);
    }

    void releaseResources() override
    {
        renderer.releaseResources();
        m_lostTextures->store(true);
    }

    StateFlags changedStates() const override { return ViewportState | ScissorState | BlendState; }
    RenderingFlags flags() const override { return BoundedRectRendering | NoExternalRendering; }
    QRectF rect() const override { return bounds; }

private:
    std::shared_ptr<std::atomic<bool>> m_failed;
    std::shared_ptr<std::atomic<bool>> m_lostTextures;
    bool m_ready = false;
};

std::u16string toU16(const QString &s)
{
    return std::u16string(reinterpret_cast<const char16_t *>(s.utf16()), std::size_t(s.size()));
}

QString toQString(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// A field as Qt's input methods see it (qthost.h): the text without the composition, the caret
// and anchor where the composition is (it sits at the caret), offsets in that text.
struct QtField {
    std::u16string text;
    int cursor = 0;
    int anchor = 0;
    bool composing = false;
};

QtField qtField(InputHandler &h)
{
    QtField f;
    f.text = h.textForRange({0, h.textLength()});
    const InputHandler::Selection sel = h.selection().value_or(InputHandler::Selection{});
    const std::optional<Range> marked = h.markedRange();
    if (marked && !marked->isEmpty()) {
        const int n = int(f.text.size());
        const int a = std::clamp(marked->start, 0, n);
        const int b = std::clamp(marked->end, a, n);
        f.text.erase(std::size_t(a), std::size_t(b - a));
        f.cursor = f.anchor = a;
        f.composing = true;
    } else {
        f.cursor = sel.focus;
        f.anchor = sel.anchor;
    }
    return f;
}

// A QInputMethodEvent applied as Qt's own text controls apply it (QQuickTextInput): the preedit
// they show is not in their text, so the old one goes first; the commit replaces the range at
// replacementStart / replacementLength around the caret (or the selection, which typing deletes);
// a Selection attribute then sets the caret and anchor; the new preedit is shown at the caret,
// with the Cursor attribute's position inside it. Here the preedit is the field's marked text,
// which is part of its text: the common cases map onto one call each (so that a composition stays
// one undo step), the rest takes the composition out first.
void applyInputMethodEvent(InputHandler &h, const QInputMethodEvent &e)
{
    const std::u16string commit = toU16(e.commitString());
    const std::u16string preedit = toU16(e.preeditString());
    const int rs = e.replacementStart();
    const int rl = std::max(0, e.replacementLength());
    std::optional<Range> preeditCursor;
    std::optional<InputHandler::Selection> selection;
    for (const QInputMethodEvent::Attribute &a : e.attributes()) {
        if (a.type == QInputMethodEvent::Cursor) {
            const int at = std::clamp(a.start, 0, int(preedit.size()));
            preeditCursor = Range{at, at};
        } else if (a.type == QInputMethodEvent::Selection) {
            selection = InputHandler::Selection{a.start, a.start + a.length};
        }
    }
    const bool replaces = !commit.empty() || rl > 0;
    bool committed = false;
    if (h.markedRange()) {
        if (!replaces && !selection && !preedit.empty()) {
            // The composition changes (typing in it, moving its caret).
            h.replaceAndMarkText(std::nullopt, preedit, preeditCursor);
            return;
        }
        if (!commit.empty() && rl == 0 && rs == 0) {
            // Committed where it was.
            h.replaceText(std::nullopt, commit);
            committed = true;
        } else {
            // Qt's text never had it: out it goes (with its undo step), the rest acts on that text.
            h.replaceAndMarkText(std::nullopt, u"", std::nullopt);
        }
    }
    if (replaces && !committed) {
        const InputHandler::Selection sel = h.selection().value_or(InputHandler::Selection{});
        const Range selected = sel.range();
        if (!selected.isEmpty() && rl == 0 && rs == 0) {
            h.replaceText(selected, commit); // typing over a selection
        } else {
            int caret = sel.focus;
            if (!selected.isEmpty()) {
                h.replaceText(selected, u"");
                caret = selected.start;
            }
            const int now = h.textLength();
            const int start = std::clamp(caret + rs, 0, now);
            const Range range{start, std::clamp(start + rl, start, now)};
            if (commit.empty() && !preedit.empty() && !selection) {
                // A range of the text becomes the composition (Android's setComposingRegion, then
                // the composing text), in one step.
                h.replaceAndMarkText(range, preedit, preeditCursor);
                return;
            }
            h.replaceText(range, commit);
            // Where Qt leaves the caret: after what was committed, else where it was less what
            // went before it.
            const int qtCaret = std::clamp(!commit.empty() ? start + int(commit.size())
                                           : rs <= 0       ? caret - std::min(-rs, rl)
                                                           : caret,
                                           0, h.textLength());
            const auto after = h.selection();
            if (after && (after->focus != qtCaret || after->anchor != qtCaret))
                h.setSelection({qtCaret, qtCaret});
        }
    }
    if (selection) {
        const int n = h.textLength();
        h.setSelection({std::clamp(selection->anchor, 0, n), std::clamp(selection->focus, 0, n)});
    }
    if (!preedit.empty())
        h.replaceAndMarkText(std::nullopt, preedit, preeditCursor);
}

Modifiers modifiersFromQt(Qt::KeyboardModifiers m)
{
    Modifiers out;
    out.control = m.testFlag(Qt::ControlModifier);
    out.alt = m.testFlag(Qt::AltModifier);
    out.shift = m.testFlag(Qt::ShiftModifier);
    out.platform = m.testFlag(Qt::MetaModifier);
    return out;
}

std::optional<MouseButton> buttonFromQt(Qt::MouseButton b)
{
    switch (b) {
    case Qt::LeftButton:
        return MouseButton::Left;
    case Qt::RightButton:
        return MouseButton::Right;
    case Qt::MiddleButton:
        return MouseButton::Middle;
    case Qt::BackButton:
        return MouseButton::Back;
    case Qt::ForwardButton:
        return MouseButton::Forward;
    default:
        return std::nullopt;
    }
}

PointerKind pointerFromQt(const QPointerEvent *e)
{
    switch (e->pointerType()) {
    case QPointingDevice::PointerType::Finger:
        return PointerKind::Touch;
    case QPointingDevice::PointerType::Pen:
    case QPointingDevice::PointerType::Eraser:
        return PointerKind::Pen;
    default:
        return PointerKind::Mouse;
    }
}

Qt::CursorShape cursorToQt(CursorStyle c)
{
    switch (c) {
    case CursorStyle::Arrow:
        return Qt::ArrowCursor;
    case CursorStyle::IBeam:
        return Qt::IBeamCursor;
    case CursorStyle::PointingHand:
        return Qt::PointingHandCursor;
    case CursorStyle::Crosshair:
        return Qt::CrossCursor;
    case CursorStyle::OpenHand:
        return Qt::OpenHandCursor;
    case CursorStyle::ClosedHand:
        return Qt::ClosedHandCursor;
    case CursorStyle::ResizeLeftRight:
        return Qt::SizeHorCursor;
    case CursorStyle::ResizeUpDown:
        return Qt::SizeVerCursor;
    case CursorStyle::ResizeColumn:
        return Qt::SplitHCursor;
    case CursorStyle::ResizeRow:
        return Qt::SplitVCursor;
    case CursorStyle::NotAllowed:
        return Qt::ForbiddenCursor;
    case CursorStyle::Wait:
        return Qt::WaitCursor;
    case CursorStyle::None:
        return Qt::BlankCursor;
    }
    return Qt::ArrowCursor;
}

struct KeyName {
    int key;
    const char16_t *name;
};
constexpr KeyName kKeyNames[] = {
    { Qt::Key_Return, u"enter" },
    { Qt::Key_Enter, u"enter" },
    { Qt::Key_Escape, u"escape" },
    { Qt::Key_Tab, u"tab" },
    { Qt::Key_Backtab, u"tab" },
    { Qt::Key_Backspace, u"backspace" },
    { Qt::Key_Delete, u"delete" },
    { Qt::Key_Insert, u"insert" },
    { Qt::Key_Home, u"home" },
    { Qt::Key_End, u"end" },
    { Qt::Key_PageUp, u"pageup" },
    { Qt::Key_PageDown, u"pagedown" },
    { Qt::Key_Left, u"left" },
    { Qt::Key_Right, u"right" },
    { Qt::Key_Up, u"up" },
    { Qt::Key_Down, u"down" },
    { Qt::Key_Space, u"space" },
    { Qt::Key_Menu, u"menu" },
    { Qt::Key_Back, u"back" },
};

} // namespace

Keystroke keystrokeFromQt(int key, Qt::KeyboardModifiers modifiers, const QString &text)
{
    Keystroke k;
    k.modifiers = modifiersFromQt(modifiers);
    if (key == Qt::Key_Backtab)
        k.modifiers.shift = true;
    for (const KeyName &n : kKeyNames) {
        if (n.key == key) {
            k.key = n.name;
            break;
        }
    }
    if (k.key.empty() && key >= Qt::Key_F1 && key <= Qt::Key_F35)
        k.key = u"f" + toU16(QString::number(key - Qt::Key_F1 + 1));
    if (k.key.empty() && key >= Qt::Key_A && key <= Qt::Key_Z)
        k.key = std::u16string(1, char16_t(u'a' + (key - Qt::Key_A)));
    if (k.key.empty() && key > 0 && key < 0x110000 && QChar::isPrint(char32_t(key)))
        k.key = toU16(QString(QChar::fromUcs4(char32_t(key))).toLower());
    // Text that the key types: never control characters, never with Ctrl or Super.
    if (!text.isEmpty() && !k.modifiers.control && !k.modifiers.platform) {
        bool printable = true;
        for (QChar c : text)
            printable = printable && (c.isPrint() || c.isSurrogate());
        if (printable)
            k.keyChar = toU16(text);
    }
    if (k.key == u"space" && k.keyChar.empty() && !k.modifiers.control && !k.modifiers.platform)
        k.keyChar = u" ";
    return k;
}

Appearance appearanceFromQt(Qt::ColorScheme scheme, Qt::ContrastPreference contrast, Qt::MotionPreference motion)
{
    Appearance a;
    a.dark = scheme == Qt::ColorScheme::Dark;
    a.highContrast = contrast == Qt::ContrastPreference::HighContrast;
    a.reducedMotion = motion == Qt::MotionPreference::ReducedMotion;
    return a;
}

Edges safeAreaWithin(QMargins margins, QSizeF window, QRectF item)
{
    // How far a margin reaches past the item's edge into it, within the item.
    const auto reach = [](qreal into, qreal extent) { return float(std::max(qreal(0), std::min(into, extent))); };
    return {reach(margins.top() - item.top(), item.height()),
            reach(item.right() - (window.width() - margins.right()), item.width()),
            reach(item.bottom() - (window.height() - margins.bottom()), item.height()),
            reach(margins.left() - item.left(), item.width())};
}

// --- QtPlatform

QtPlatform::QtPlatform()
    : m_context(new QObject)
{
}

QtPlatform::~QtPlatform()
{
    delete m_context; // its timers with it
}

std::unique_ptr<PlatformWindow> QtPlatform::openWindow(const WindowOptions &)
{
    return nullptr; // hosted: the item is the window
}

void QtPlatform::post(std::function<void()> task)
{
    QMetaObject::invokeMethod(m_context, std::move(task), Qt::QueuedConnection);
}

TimerId QtPlatform::postDelayed(std::chrono::milliseconds delay, std::function<void()> task)
{
    const TimerId id = m_nextTimer++;
    auto *timer = new QTimer(m_context);
    timer->setSingleShot(true);
    timer->setTimerType(Qt::PreciseTimer);
    QObject::connect(timer, &QTimer::timeout, m_context, [this, id, timer, task = std::move(task)] {
        m_timers.erase(id);
        timer->deleteLater();
        task();
    });
    m_timers[id] = timer;
    timer->start(delay);
    return id;
}

void QtPlatform::cancel(TimerId id)
{
    auto it = m_timers.find(id);
    if (it == m_timers.end())
        return;
    if (it->second) {
        it->second->stop();
        it->second->deleteLater();
    }
    m_timers.erase(it);
}

void QtPlatform::writeClipboard(std::u16string_view text)
{
    if (QClipboard *c = QGuiApplication::clipboard())
        c->setText(toQString(text));
}

std::optional<std::u16string> QtPlatform::readClipboard()
{
    QClipboard *c = QGuiApplication::clipboard();
    if (!c)
        return std::nullopt;
    const QString text = c->text();
    if (text.isNull())
        return std::nullopt;
    return toU16(text);
}

std::chrono::milliseconds QtPlatform::doubleClickInterval() const
{
    return std::chrono::milliseconds(QGuiApplication::styleHints()->mouseDoubleClickInterval());
}

float QtPlatform::touchSlop() const
{
    return float(std::max(1, QGuiApplication::styleHints()->startDragDistance()));
}

bool QtPlatform::openUrl(const std::string &url)
{
    return QDesktopServices::openUrl(QUrl::fromEncoded(QByteArray::fromStdString(url)));
}

float QtPlatform::minimumHitSize() const
{
#ifdef Q_OS_ANDROID
    return 48;
#else
    return 0;
#endif
}

std::chrono::milliseconds QtPlatform::longPressInterval() const
{
#ifdef Q_OS_ANDROID
    // Qt's own hint (800 ms) is not when Android's GestureDetector selects a word (400 ms, or
    // what the accessibility setting "Touch & hold delay" says).
    static const int timeout =
            QJniObject::callStaticMethod<jint>("android/view/ViewConfiguration", "getLongPressTimeout");
    if (timeout > 0)
        return std::chrono::milliseconds(timeout);
#endif
    return std::chrono::milliseconds(QGuiApplication::styleHints()->mousePressAndHoldInterval());
}

int addQtFonts(FontCollection &fonts, const QStringList &paths)
{
    int added = 0;
    for (const QString &path : paths) {
        QFile f(path);
        if (!f.open(QIODevice::ReadOnly))
            continue;
        const QByteArray bytes = f.readAll();
        auto data = std::make_shared<std::vector<std::uint8_t>>(bytes.begin(), bytes.end());
        added += int(fonts.addFontData(std::move(data)).size());
    }
    return added;
}

// --- AtramentItem

AtramentItem::AtramentItem(QQuickItem *parent)
    : QQuickItem(parent)
{
    setFlag(ItemHasContents);
    setFlag(ItemIsFocusScope);
    setAcceptHoverEvents(true);
    setAcceptedMouseButtons(Qt::AllButtons);
    setAcceptTouchEvents(true);
    setActiveFocusOnTab(true);
    // Hosted children (qthost.h): their fingers' drags may become the window's scrolls.
    setFiltersChildMouseEvents(true);
    m_accessibility = std::make_unique<AtramentAccessibility>(this);
    // The system's look and motion (appearance()): a change is told, and draws a frame.
    const QStyleHints *hints = QGuiApplication::styleHints();
    connect(hints, &QStyleHints::colorSchemeChanged, this, &AtramentItem::systemAppearanceChanged);
    connect(hints->accessibility(), &QAccessibilityHints::contrastPreferenceChanged, this,
            &AtramentItem::systemAppearanceChanged);
    connect(hints->accessibility(), &QAccessibilityHints::motionPreferenceChanged, this,
            &AtramentItem::systemAppearanceChanged);
    // Made with a parent in a window: its scene change came before this class was there.
    if (window())
        followWindow(window());
}

AtramentItem::~AtramentItem()
{
    // (~QQuickItem still changes the window's focus: this class is gone by then.)
    QObject::disconnect(m_activeFocusChanged);
    QObject::disconnect(m_frameSwapped);
    m_accessibility.reset(); // its interfaces ask the window
    if (m_app && m_window)
        m_app->closeWindow(*m_window);
}

void AtramentItem::attach(App &app, const AnyView &root)
{
    m_app = &app;
    m_window = &app.openWindow(*this, root);
    m_accessibility->setWindow(m_window);
    if (lcAtramentTouch().isDebugEnabled()) {
        m_window->setTouchTrace([](const Window::TouchTrace &t) {
            switch (t.kind) {
            case Window::TouchTrace::Kind::Scroll:
                qCDebug(lcAtramentTouch, "scroll from (%.0f, %.0f), offset (%.1f, %.1f)", t.position.x, t.position.y,
                        t.offset.x, t.offset.y);
                break;
            case Window::TouchTrace::Kind::Release:
                qCDebug(lcAtramentTouch,
                        "release at (%.0f, %.0f), offset (%.1f, %.1f), velocity (%.0f, %.0f) px/s, fling (%.1f, %.1f) "
                        "px in %.3f s",
                        t.position.x, t.position.y, t.offset.x, t.offset.y, t.velocity.x, t.velocity.y, t.distance.x,
                        t.distance.y, t.seconds);
                break;
            case Window::TouchTrace::Kind::FlingEnd:
                qCDebug(lcAtramentTouch, "fling ended at offset (%.1f, %.1f) after %.3f s, %d frames", t.offset.x,
                        t.offset.y, t.seconds, t.frames);
                break;
            }
        });
    }
}

void AtramentItem::accessibilityChanged(const std::vector<AccessibilityEvent> &events)
{
    if (m_accessibility)
        m_accessibility->treeChanged(events);
}

Size AtramentItem::contentSize() const
{
    return { float(width()), float(height()) };
}

float AtramentItem::scaleFactor() const
{
    return window() ? float(window()->effectiveDevicePixelRatio()) : 1.0f;
}

Appearance AtramentItem::appearance() const
{
    const QStyleHints *hints = QGuiApplication::styleHints();
    return appearanceFromQt(hints->colorScheme(), hints->accessibility()->contrastPreference(),
                            hints->accessibility()->motionPreference());
}

Edges AtramentItem::safeArea() const
{
    const QQuickWindow *w = window();
    if (!w)
        return {};
    return safeAreaWithin(w->safeAreaMargins(), QSizeF(w->size()), mapRectToScene(QRectF(0, 0, width(), height())));
}

void AtramentItem::systemAppearanceChanged()
{
    if (m_callbacks.appearanceChanged)
        m_callbacks.appearanceChanged();
}

void AtramentItem::safeAreaChanged()
{
    if (m_callbacks.resized)
        m_callbacks.resized();
}

Modifiers AtramentItem::modifiers() const
{
    return modifiersFromQt(QGuiApplication::queryKeyboardModifiers());
}

bool AtramentItem::isActive() const
{
    // A hosted child with the keyboard: the window's own fields are not typed into meanwhile.
    return window() && window()->isActive() && !m_hostedFocus;
}

void AtramentItem::requestFrame()
{
    // The frame is built in updatePolish, on this (the GUI) thread, before the scene graph syncs;
    // asked for while one is built (a hosted child's height told to the view), right after it.
    m_frameWanted = true;
    if (!m_building)
        polish();
}

void AtramentItem::requestAnimationFrame()
{
    if (!m_building) {
        m_frameWanted = true;
        polish();
        return;
    }
    // After this polish pass: Qt Quick builds the next frame when it starts one, paced by the
    // display (its render loop waits for the last frame's swap).
    if (m_animationFramePosted)
        return;
    m_animationFramePosted = true;
    QMetaObject::invokeMethod(
            this,
            [this] {
                m_animationFramePosted = false;
                m_frameWanted = true;
                polish();
            },
            Qt::QueuedConnection);
}

void AtramentItem::updatePolish()
{
    // A frame, then the hosted children placed over it; a frame asked for meanwhile (what a child
    // measured moved the content, a caret to reveal) is built at once, a few at most — the rest in
    // the next polish.
    constexpr int kFramesPerPolish = 4;
    m_building = true;
    for (int pass = 0; pass < kFramesPerPolish && m_frameWanted; ++pass) {
        m_frameWanted = false;
        if (m_callbacks.frame)
            m_callbacks.frame();
        placeHostedChildren();
    }
    m_building = false;
    if (m_frameWanted)
        polish();
}

bool AtramentItem::gpuAvailable() const
{
    static const bool shaders = atramentGpuShadersBuilt();
    if (!shaders || !atramentGpuRendererWanted() || m_gpuShared->failed.load())
        return false;
    QQuickWindow *w = window();
    return w && QSGRendererInterface::isApiRhiBased(w->rendererInterface()->graphicsApi());
}

void AtramentItem::checkGpuRenderer()
{
    if (!m_gpu)
        return;
    if (m_gpuShared->failed.load()) {
        qWarning("Atrament: the GPU renderer cannot draw here; the CPU renderer takes over");
        requestFrame();
    } else if (m_gpuShared->lostTextures.exchange(false)) {
        update(); // a sync, which copies the atlas pages again
    }
}

void AtramentItem::present(const Scene &scene, Atlas &atlas)
{
    const float scale = scaleFactor();
    const int w = std::max(1, int(std::ceil(width() * scale)));
    const int h = std::max(1, int(std::ceil(height() * scale)));
    m_gpu = gpuAvailable();
    if (m_gpu) {
        // Built here, from the scene this thread owns; the render node takes it in the next sync.
        m_gpuFrame = std::make_shared<const GpuFrame>(m_gpuBuilder.build(scene, atlas, w, h));
        m_gpuFrameNew = true;
        m_atlas = &atlas;
        if (!m_image.isNull()) {
            m_image = QImage();
            m_target = RasterTarget{};
        }
        update();
        return;
    }
    m_gpuFrame.reset();
    m_atlas = nullptr;
    if (m_target.width != w || m_target.height != h)
        m_target.resize(w, h);
    m_renderer.render(scene, atlas, m_target, transparent());
    // The pixels are RGBA8 premultiplied in memory order, as QImage's RGBA8888_Premultiplied.
    m_image = QImage(reinterpret_cast<const uchar *>(m_target.pixels.data()), w, h, w * 4,
            QImage::Format_RGBA8888_Premultiplied)
                      .copy();
    m_image.setDevicePixelRatio(scale);
    m_imageDirty = true;
    update();
}

QSGNode *AtramentItem::updatePaintNode(QSGNode *old, UpdatePaintNodeData *)
{
    if (!window()) {
        delete old;
        return nullptr;
    }
    if (m_gpu && m_gpuFrame) {
        auto *node = old && old->type() == QSGNode::RenderNodeType ? static_cast<AtramentRenderNode *>(old) : nullptr;
        if (!node) {
            delete old;
            node = new AtramentRenderNode(m_gpuShared);
            m_gpuFrameNew = true;
        }
        if (m_gpuFrameNew) {
            node->renderer.setFrame(m_gpuFrame);
            m_gpuFrameNew = false;
        }
        // The GUI thread waits: the atlases can be read (and marked clean) here.
        if (m_atlas)
            node->renderer.syncAtlas(QRhiRenderer::AtlasSlot::Atlas, *m_atlas);
        node->renderer.syncAtlas(QRhiRenderer::AtlasSlot::Paths, m_gpuBuilder.pathAtlas());
        node->bounds = QRectF(0, 0, width(), height());
        node->scale = scaleFactor();
        node->markDirty(QSGNode::DirtyMaterial);
        return node;
    }
    if (m_image.isNull()) {
        delete old;
        return nullptr;
    }
    if (old && old->type() == QSGNode::RenderNodeType) {
        delete old;
        old = nullptr;
    }
    auto *node = static_cast<QSGImageNode *>(old);
    if (!node) {
        node = window()->createImageNode();
        node->setOwnsTexture(true);
    }
    if (m_imageDirty || !node->texture()) {
        node->setTexture(window()->createTextureFromImage(m_image, QQuickWindow::TextureHasAlphaChannel));
        m_imageDirty = false;
    }
    node->setRect(QRectF(0, 0, width(), height()));
    node->setFiltering(QSGTexture::Nearest);
    return node;
}

void AtramentItem::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickItem::geometryChange(newGeometry, oldGeometry);
    // Not a new size, a move: it changes how far the window's safe-area margins reach into the item,
    // where the window has any.
    const bool underMargins = window() && !window()->safeAreaMargins().isNull();
    if ((newGeometry.size() != oldGeometry.size() || underMargins) && m_callbacks.resized)
        m_callbacks.resized();
}

void AtramentItem::itemChange(ItemChange change, const ItemChangeData &value)
{
    QQuickItem::itemChange(change, value);
    // Hosted children are cut to the item (a row half out of the view is half shown).
    if (change == ItemChildAddedChange && !clip())
        setClip(true);
    if (change == ItemSceneChange)
        followWindow(value.window);
    if ((change == ItemDevicePixelRatioHasChanged || change == ItemSceneChange) && m_callbacks.resized)
        m_callbacks.resized();
}

void AtramentItem::followWindow(QQuickWindow *window)
{
    QObject::disconnect(m_frameSwapped);
    QObject::disconnect(m_activeFocusChanged);
    QObject::disconnect(m_safeAreaChanged);
    if (window) {
        m_frameSwapped = connect(window, &QQuickWindow::frameSwapped, this, &AtramentItem::checkGpuRenderer,
                                 Qt::QueuedConnection);
        m_activeFocusChanged =
                connect(window, &QQuickWindow::activeFocusItemChanged, this, &AtramentItem::activeFocusItemChanged);
        m_safeAreaChanged = connect(window, &QWindow::safeAreaMarginsChanged, this, &AtramentItem::safeAreaChanged);
    }
    activeFocusItemChanged();
}

bool AtramentItem::ownsQtFocus() const
{
    return window() && window()->activeFocusItem() == this;
}

void AtramentItem::activeFocusItemChanged()
{
    QQuickItem *focus = window() ? window()->activeFocusItem() : nullptr;
    const bool hosted = focus && focus != this && isAncestorOf(focus);
    if (hosted == m_hostedFocus)
        return;
    m_hostedFocus = hosted;
    // The window is active again when the keyboard comes back (and inactive while a child has it).
    if (m_callbacks.activeChanged)
        m_callbacks.activeChanged(isActive());
    if (!hosted && ownsQtFocus()) {
        // The input method meets the window's field afresh.
        m_imeFocus = 0;
        m_imeState = {};
        m_imeComposing = false;
        inputStateChanged();
    }
}

bool AtramentItem::overHostedChild(Point p) const
{
    const QList<QQuickItem *> children = childItems();
    for (QQuickItem *c : children) {
        if (c->isVisible() && c->isEnabled() && c->contains(c->mapFromItem(this, QPointF(p.x, p.y))))
            return true;
    }
    return false;
}

// --- hosted children's touch (qthost.h "Hosted children")

bool AtramentItem::childMouseEventFilter(QQuickItem *child, QEvent *event)
{
    if (!m_window || !event->isPointerEvent())
        return false;
    auto *pe = static_cast<QPointerEvent *>(event);
    switch (event->type()) {
    case QEvent::TouchBegin:
    case QEvent::TouchUpdate:
    case QEvent::TouchEnd: {
        // A finger followed on a child that is not down any more (its release went elsewhere).
        if (m_hostedTouch.id >= 0
            && std::none_of(pe->points().cbegin(), pe->points().cend(),
                            [this](const QEventPoint &p) { return p.id() == m_hostedTouch.id; }))
            endHostedTouch(m_mouse);
        // The first finger only: the one the item or the gesture follows, else a new one.
        const int followed = m_touchId >= 0 ? m_touchId : m_hostedTouch.id;
        for (const QEventPoint &point : pe->points()) {
            if (followed >= 0 ? point.id() == followed : point.state() == QEventPoint::State::Pressed)
                return filterHostedPoint(child, pe, point, PointerKind::Touch);
        }
        return false;
    }
    case QEvent::TouchCancel:
        if (m_hostedTouch.id >= 0)
            endHostedTouch(m_mouse);
        return false;
    case QEvent::MouseButtonPress:
    case QEvent::MouseButtonDblClick:
    case QEvent::MouseMove:
    case QEvent::MouseButtonRelease: {
        // A pen (the mouse Qt makes of it); a mouse's drag never scrolls, and the mouse Qt Quick
        // makes of a finger comes after its touch, which the item filtered already.
        const auto *me = static_cast<QMouseEvent *>(event);
        const PointerKind pointer = pointerFromQt(me);
        if (pointer != PointerKind::Pen || me->points().isEmpty())
            return false;
        if (event->type() != QEvent::MouseMove && me->button() != Qt::LeftButton)
            return false;
        return filterHostedPoint(child, pe, me->points().constFirst(), pointer);
    }
    default: return false;
    }
}

bool AtramentItem::filterHostedPoint(QQuickItem *child, QPointerEvent *event, const QEventPoint &point,
                                     PointerKind pointer)
{
    const QPointF local = mapFromScene(point.scenePosition());
    const Point p{float(local.x()), float(local.y())};
    const EventTime time(point.timestamp() ? point.timestamp() : event->timestamp());
    if (m_touchId >= 0) {
        // The item has this finger (the press reached it, or a drag became a scroll): while it
        // scrolls, no child sees its moves or its release — a scroll taps nothing.
        if (point.id() != m_touchId || !m_window->touchScrolling())
            return false;
        event->setAccepted(true);
        return true;
    }
    // The same point again (the event goes to several children, each filtered): decided already.
    if (point.id() == m_hostedTouch.id && point.state() == m_hostedTouch.state
        && point.timestamp() == m_hostedTouch.timestamp && point.scenePosition() == m_hostedTouch.scenePosition)
        return false;
    // A child that keeps its grab (a slider, a Flickable dragging its own way) keeps the finger.
    const auto *grabber = qobject_cast<const QQuickItem *>(event->exclusiveGrabber(point));
    const bool keeps = child->keepMouseGrab() || child->keepTouchGrab()
                       || (grabber && grabber != this && (grabber->keepMouseGrab() || grabber->keepTouchGrab()));
    switch (point.state()) {
    case QEventPoint::State::Pressed: {
        if (m_hostedTouch.id >= 0)
            endHostedTouch(p);
        if (keeps)
            return false;
        if (m_window->touchDragClaimedAt(p)) {
            // An element of the window's own drags with this finger (Window::claimTouchDrag: a grip
            // over a hosted row): the item takes it from the press on, the child never has it.
            MouseDownEvent down;
            down.position = p;
            down.modifiers = modifiersFromQt(event->modifiers());
            down.pointer = pointer;
            down.time = time;
            m_mouse = p;
            send(down);
            break;
        }
        m_hostedTouch = {point.id(), pointer, point.state(), point.timestamp(), point.scenePosition()};
        MouseDownEvent down;
        down.position = p;
        down.modifiers = modifiersFromQt(event->modifiers());
        down.pointer = pointer;
        down.time = time;
        down.scrollOnly = true;
        m_mouse = p;
        if (!send(down) || !m_window->touchActive()) {
            m_hostedTouch = {}; // nothing to scroll under it: the child's alone
            return false;
        }
        if (!m_window->touchScrolling())
            return false; // the child has the press; the gesture watches its drag
        // A finger on a flinging list stops it and drags it on: a press no child sees.
        break;
    }
    case QEventPoint::State::Updated: {
        if (point.id() != m_hostedTouch.id)
            return false;
        m_hostedTouch.state = point.state();
        m_hostedTouch.timestamp = point.timestamp();
        m_hostedTouch.scenePosition = point.scenePosition();
        if (keeps) {
            endHostedTouch(p);
            return false;
        }
        MouseMoveEvent move;
        move.position = p;
        move.modifiers = modifiersFromQt(event->modifiers());
        move.pressedButton = MouseButton::Left;
        move.pointer = pointer;
        move.time = time;
        m_mouse = p;
        send(move);
        if (!m_window->touchActive()) {
            m_hostedTouch = {}; // a drag nothing scrolls that way: the child's
            return false;
        }
        if (!m_window->touchScrolling())
            return false;
        break; // it scrolls: the item takes the finger
    }
    case QEventPoint::State::Released:
        if (point.id() == m_hostedTouch.id)
            endHostedTouch(p);
        return false;
    default: return false;
    }
    // The item takes the finger: Qt Quick makes it the point's grabber (the child's press is
    // cancelled by its ungrab), and the rest of the drag comes to touchEvent().
    m_hostedTouch = {};
    m_touchId = point.id();
    m_pressedButton = MouseButton::Left;
    m_pressedPointer = pointer;
    event->setExclusiveGrabber(point, this);
    cancelHostedGrabbers(event, point);
    event->setAccepted(true);
    return true;
}

void AtramentItem::cancelHostedGrabbers(QPointerEvent *event, const QEventPoint &point)
{
    // Handlers inside the children that watch the finger passively (a TapHandler) are cancelled:
    // Qt Quick tells them nothing when another item takes the grab, and they would go on waiting
    // for the release — a long press firing in the middle of a scroll.
    auto *device = QPointingDevicePrivate::get(const_cast<QPointingDevice *>(event->pointingDevice()));
    const QList<QPointer<QObject>> grabbers = event->passiveGrabbers(point);
    for (const QPointer<QObject> &g : grabbers) {
        if (!g)
            continue;
        auto *owner = qobject_cast<QQuickItem *>(g.data());
        if (!owner)
            owner = qobject_cast<QQuickItem *>(g->parent()); // a handler's item
        if (owner && owner != this && isAncestorOf(owner))
            device->removeGrabber(g.data(), true);
    }
}

void AtramentItem::endHostedTouch(Point p)
{
    const PointerKind pointer = m_hostedTouch.pointer;
    m_hostedTouch = {};
    if (!m_window || !m_window->touchActive())
        return;
    MouseUpEvent up;
    up.position = p;
    up.pointer = pointer;
    up.cancelled = true;
    send(up);
}

void AtramentItem::setCursor(CursorStyle cursor)
{
    QQuickItem::setCursor(QCursor(cursorToQt(cursor)));
}

InputHandler *AtramentItem::inputHandler() const
{
    return m_callbacks.inputHandler ? m_callbacks.inputHandler() : nullptr;
}

void AtramentItem::inputStateChanged()
{
    // Between a change of focus and its frame the new element's handler is not there yet: the
    // frame asks again (no keyboard hidden and shown again for a move from field to field).
    if (m_window && !m_window->focusDrawn())
        return;
    InputHandler *h = inputHandler();
    setFlag(ItemAcceptsInputMethod, h != nullptr);
    const std::uint64_t field = h && m_window ? m_window->focusedId() : 0;
    if (!ownsQtFocus()) {
        // Qt's focus is elsewhere: the input method follows that item; this one starts afresh.
        m_imeFocus = field;
        m_imeState = {};
        m_imeComposing = false;
        return;
    }
    QInputMethod *im = QGuiApplication::inputMethod();
    ImeState state;
    if (h) {
        state.text = h->textForRange({0, h->textLength()});
        state.selection = h->selection().value_or(InputHandler::Selection{});
        state.marked = h->markedRange();
        state.bounds = h->inputBounds();
    }
    // A composition that ended without the input method (the field lost the focus, a press in it,
    // undo): it forgets its own, which must not reach the text again.
    const bool forget = field != m_imeFocus || (m_imeComposing && !state.marked);
    if (forget) {
        m_imeForgetting = true;
        im->reset();
        m_imeForgetting = false;
        m_imeComposing = false;
    }
    if (state.bounds) {
        // Where a touch edits the field (Android shows its handles for a touch there) — Qt Quick
        // gives the whole item.
        const Rect &b = *state.bounds;
        const QRectF rect(b.left(), b.top(), b.width(), b.height());
        if (im->inputItemRectangle() != rect)
            im->setInputItemRectangle(rect);
    }
    if (field != m_imeFocus) {
        const bool hadField = m_imeFocus != 0;
        m_imeFocus = field;
        m_imeState = state;
        Q_EMIT inputMethodHintsChanged();
        im->update(Qt::ImQueryAll);
        Q_EMIT cursorPositionChanged();
        // The virtual keyboard for the field that took the focus (again with its hints: one line
        // or many), away when none has it.
        if (h && !m_accessibilityFocusing)
            im->show();
        else if (!h && hadField)
            im->hide();
        return;
    }
    if (h && state != m_imeState) {
        m_imeState = std::move(state);
        im->update(Qt::ImQueryInput | Qt::ImCursorRectangle | Qt::ImAnchorRectangle | Qt::ImInputItemClipRectangle);
        Q_EMIT cursorPositionChanged();
    }
}

Qt::InputMethodHints AtramentItem::inputMethodHints() const
{
    InputHandler *h = inputHandler();
    if (!h)
        return Qt::ImhNone;
    switch (h->purpose()) {
    case InputHandler::Purpose::Url: return Qt::ImhUrlCharactersOnly;
    case InputHandler::Purpose::Email: return Qt::ImhEmailCharactersOnly;
    case InputHandler::Purpose::Number: return Qt::ImhFormattedNumbersOnly;
    case InputHandler::Purpose::Password: return Qt::ImhHiddenText | Qt::ImhSensitiveData | Qt::ImhNoPredictiveText;
    case InputHandler::Purpose::Multiline: return Qt::ImhMultiLine;
    case InputHandler::Purpose::Search: return Qt::ImhNoPredictiveText;
    case InputHandler::Purpose::Text: break;
    }
    return Qt::ImhNone;
}

void AtramentItem::showInputPanel()
{
    if (inputHandler() && ownsQtFocus())
        QGuiApplication::inputMethod()->show();
}

void AtramentItem::showInputPanelAt(Point p)
{
    // A tap in the focused field brings the keyboard back (after the user put it away).
    InputHandler *h = inputHandler();
    if (!h || !ownsQtFocus())
        return;
    const std::optional<Rect> bounds = h->inputBounds();
    if (!bounds || bounds->contains(p))
        QGuiApplication::inputMethod()->show();
}

bool AtramentItem::send(const PlatformInput &input)
{
    return m_callbacks.input ? m_callbacks.input(input) : false;
}

int AtramentItem::clickCountFor(Point p, MouseButton button, PointerKind pointer)
{
    const auto now = std::chrono::steady_clock::now();
    const auto interval = std::chrono::milliseconds(QGuiApplication::styleHints()->mouseDoubleClickInterval());
    const float distance = std::abs(p.x - m_lastClickPos.x) + std::abs(p.y - m_lastClickPos.y);
    // A finger lands less precisely than a mouse.
    const float near = pointer == PointerKind::Touch
                               ? float(std::max(6, QGuiApplication::styleHints()->touchDoubleTapDistance()))
                               : 6.0f;
    if (button == m_lastClickButton && now - m_lastClick <= interval && distance < near)
        ++m_clickCount;
    else
        m_clickCount = 1;
    m_lastClick = now;
    m_lastClickPos = p;
    m_lastClickButton = button;
    return m_clickCount;
}

void AtramentItem::setFocusOnPress(bool on)
{
    if (m_focusOnPress == on)
        return;
    m_focusOnPress = on;
    Q_EMIT focusOnPressChanged();
}

// A press on the window's own content takes the keyboard back from a hosted child (one on a
// child's part that takes no press leaves it there).
void AtramentItem::takeFocusOnPress(Point p)
{
    if (QQuickItem *sub = scopedFocusItem(); sub && sub != this && !overHostedChild(p))
        sub->setFocus(false);
    if (!hasActiveFocus() || (!ownsQtFocus() && !overHostedChild(p)))
        forceActiveFocus(Qt::MouseFocusReason);
}

bool AtramentItem::pointerPressed(const PointerButton &press)
{
    if (m_focusOnPress)
        takeFocusOnPress(press.position);
    // A press ends a composition: the input method commits it first, as Qt's own fields have it
    // (Android does on its own at a touch elsewhere).
    if (InputHandler *h = inputHandler(); h && h->markedRange())
        QGuiApplication::inputMethod()->commit();
    MouseDownEvent e;
    e.button = press.button;
    e.position = press.position;
    e.modifiers = press.modifiers;
    e.clickCount = clickCountFor(press.position, press.button, press.pointer);
    e.pointer = press.pointer;
    e.time = press.time;
    m_mouse = press.position;
    // Nothing of the window's under it took it: no press of the window's to end later, its
    // release goes wherever the press does (an item under this one).
    if (!send(e))
        return false;
    m_pressedButton = press.button;
    m_pressedPointer = press.pointer;
    return true;
}

void AtramentItem::pointerReleased(const PointerButton &release)
{
    MouseUpEvent e;
    e.button = release.button;
    e.position = release.position;
    e.modifiers = release.modifiers;
    e.clickCount = m_clickCount;
    e.pointer = release.pointer;
    e.time = release.time;
    m_mouse = release.position;
    if (m_pressedButton == release.button)
        m_pressedButton.reset();
    send(e);
    // A tap in the field brings its keyboard back; a finger's drag that scrolled was no tap.
    if (e.button == MouseButton::Left
        && !(m_window && release.pointer != PointerKind::Mouse && m_window->touchScrolled()))
        showInputPanelAt(e.position);
}

void AtramentItem::cancelPointer()
{
    m_touchId = -1;
    if (!m_pressedButton)
        return;
    MouseUpEvent e;
    e.button = *m_pressedButton;
    e.position = m_mouse;
    e.pointer = m_pressedPointer;
    e.cancelled = true;
    m_pressedButton.reset();
    send(e);
}

std::optional<AtramentItem::PointerButton> AtramentItem::pointerButtonFromQt(const QMouseEvent *event)
{
    const auto button = buttonFromQt(event->button());
    if (!button)
        return std::nullopt;
    return PointerButton{*button,
                         {float(event->position().x()), float(event->position().y())},
                         modifiersFromQt(event->modifiers()),
                         pointerFromQt(event),
                         EventTime(event->timestamp())};
}

void AtramentItem::mousePressEvent(QMouseEvent *event)
{
    // Taken: keep the grab, so the release comes here; over nothing of the window's (or with a
    // button it has no name for), the press goes on to the items under this one (beside a
    // toast's pill: the list under the stack).
    const auto press = pointerButtonFromQt(event);
    event->setAccepted(press && pointerPressed(*press));
}

void AtramentItem::mouseDoubleClickEvent(QMouseEvent *event)
{
    // clickCountFor() counts from the presses; Qt's double-click event is a second press.
    mousePressEvent(event);
}

void AtramentItem::mouseReleaseEvent(QMouseEvent *event)
{
    if (const auto release = pointerButtonFromQt(event))
        pointerReleased(*release);
}

void AtramentItem::mouseUngrabEvent()
{
    // Qt Quick ungrabs after every release too: only a press still in progress was taken away.
    if (m_touchId < 0)
        cancelPointer();
}

void AtramentItem::touchEvent(QTouchEvent *event)
{
    event->accept(); // all of it: no mouse is made of it for the item or for anything below
    if (event->type() == QEvent::TouchCancel) {
        cancelTouch();
        return;
    }
    if (m_pinch || m_touchResting) {
        pinchTouch(event);
        return;
    }
    const auto followed = [this](const QEventPoint &p) { return p.id() == m_touchId; };
    if (m_touchId >= 0 && std::none_of(event->points().cbegin(), event->points().cend(), followed))
        cancelPointer(); // the finger the item followed is gone without its release (a lost grab)
    const Modifiers modifiers = modifiersFromQt(event->modifiers());
    for (const QEventPoint &point : event->points()) {
        touchPoint(event, point,
                   {MouseButton::Left,
                    {float(point.position().x()), float(point.position().y())},
                    modifiers,
                    PointerKind::Touch,
                    EventTime(point.timestamp() ? point.timestamp() : event->timestamp())});
        if (m_pinch)
            return; // (the rest of the event is the pinch's start)
    }
}

// A finger down is the pointer (until it lifts), a second one the pinch; the pointer's moves and
// release are the window's, other fingers' nothing.
void AtramentItem::touchPoint(QTouchEvent *event, const QEventPoint &point, const PointerButton &at)
{
    if (point.state() == QEventPoint::State::Pressed) {
        if (m_touchId >= 0) {
            startPinch(event, point);
            return;
        }
        // Pressed on a hosted child that took nothing: the item's own press from here on (the
        // window starts afresh).
        if (point.id() == m_hostedTouch.id)
            m_hostedTouch = {};
        m_touchId = point.id();
        pointerPressed(at);
        return;
    }
    if (point.id() != m_touchId)
        return;
    if (point.state() == QEventPoint::State::Updated) {
        touchMoved(event, point, at);
    } else if (point.state() == QEventPoint::State::Released) {
        m_touchId = -1;
        pointerReleased(at);
    }
}

void AtramentItem::touchMoved(QTouchEvent *event, const QEventPoint &point, const PointerButton &at)
{
    MouseMoveEvent e;
    e.position = at.position;
    e.modifiers = at.modifiers;
    e.pressedButton = MouseButton::Left;
    e.pointer = PointerKind::Touch;
    e.time = at.time;
    m_mouse = at.position;
    send(e);
    if (m_window && m_window->touchScrolling())
        cancelHostedGrabbers(event, point); // a scroll taps no hosted child either
}

// A second finger down while the first is followed: the first's press cancelled (no tap, no drag,
// no fling), the pinch started at the two fingers' centre.
void AtramentItem::startPinch(const QTouchEvent *event, const QEventPoint &second)
{
    // Where the followed finger was (a stationary point's position is the one before: Qt's tests
    // leave it out).
    Point first = m_mouse;
    for (const QEventPoint &p : event->points())
        if (p.id() == m_touchId && p.state() != QEventPoint::State::Stationary)
            first = {float(p.position().x()), float(p.position().y())};
    const int firstId = m_touchId;
    cancelPointer();
    m_pinch = TouchPinch{.ids = {firstId, second.id()},
                         .at = {first, Point{float(second.position().x()), float(second.position().y())}},
                         .modifiers = modifiersFromQt(event->modifiers())};
    sendPinch(TouchPhase::Started);
}

// The pinch's fingers in an event: a step when either moved, the end when either lifted (the rest
// no one's until the last lifts); after it, nothing until then.
void AtramentItem::pinchTouch(const QTouchEvent *event)
{
    if (!m_pinch) {
        m_touchResting = event->type() != QEvent::TouchEnd;
        return;
    }
    bool moved = false;
    bool lifted = false;
    for (const QEventPoint &p : event->points()) {
        const auto finger = std::find(m_pinch->ids.cbegin(), m_pinch->ids.cend(), p.id());
        if (finger == m_pinch->ids.cend() || p.state() == QEventPoint::State::Stationary)
            continue; // (a third finger; one that did not move)
        lifted = lifted || p.state() == QEventPoint::State::Released;
        moved = moved || p.state() == QEventPoint::State::Updated;
        m_pinch->at[std::size_t(finger - m_pinch->ids.cbegin())] = {float(p.position().x()), float(p.position().y())};
    }
    m_pinch->modifiers = modifiersFromQt(event->modifiers());
    if (lifted) {
        sendPinch(TouchPhase::Ended);
        m_pinch.reset();
        m_touchResting = event->type() != QEvent::TouchEnd;
    } else if (moved) {
        sendPinch(TouchPhase::Moved);
    }
}

// A pinch's step around the two fingers' centre: its scale relative to the step before (1 at its
// start and end, and while the fingers are on one point).
bool AtramentItem::sendPinch(TouchPhase phase)
{
    const auto [a, b] = m_pinch->at;
    const float distance = std::hypot(b.x - a.x, b.y - a.y);
    PinchEvent e;
    e.position = {(a.x + b.x) / 2, (a.y + b.y) / 2};
    e.phase = phase;
    e.modifiers = m_pinch->modifiers;
    e.pointer = PointerKind::Touch;
    if (phase == TouchPhase::Moved && m_pinch->distance > 0 && distance > 0)
        e.scale = distance / m_pinch->distance;
    m_pinch->distance = distance;
    return send(e);
}

void AtramentItem::cancelTouch()
{
    if (m_pinch) {
        sendPinch(TouchPhase::Ended);
        m_pinch.reset();
    }
    m_touchResting = false;
    cancelPointer();
}

bool AtramentItem::event(QEvent *event)
{
    if (event->type() != QEvent::NativeGesture)
        return QQuickItem::event(event);
    nativeGesture(static_cast<QNativeGestureEvent *>(event));
    return true;
}

// A touchpad's pinch: Started at its first step, a step's scale 1 + the gesture's value, Ended
// with the gesture; its pointer the mouse's (the cursor's hover stays). Taken only when something
// used it, as the wheel: a PinchHandler under the item gets the rest.
void AtramentItem::nativeGesture(QNativeGestureEvent *event)
{
    const Point p{float(event->position().x()), float(event->position().y())};
    PinchEvent e;
    e.position = p;
    e.modifiers = modifiersFromQt(event->modifiers());
    e.pointer = PointerKind::Mouse;
    bool took = false;
    if (event->gestureType() == Qt::ZoomNativeGesture) {
        if (!m_touchpadPinch) {
            e.phase = TouchPhase::Started;
            send(e);
        }
        m_touchpadPinch = p;
        e.phase = TouchPhase::Moved;
        e.scale = float(1 + event->value());
        took = send(e);
    } else if (event->gestureType() == Qt::EndNativeGesture && m_touchpadPinch) {
        e.position = *m_touchpadPinch;
        e.phase = TouchPhase::Ended;
        m_touchpadPinch.reset();
        took = send(e);
    }
    event->setAccepted(took);
}

void AtramentItem::touchUngrabEvent()
{
    // Also after every release of the last finger: only a touch still down was taken away.
    if (m_touchId >= 0 || m_pinch || m_touchResting)
        cancelTouch();
}

void AtramentItem::mouseMoveEvent(QMouseEvent *event)
{
    MouseMoveEvent e;
    e.position = { float(event->position().x()), float(event->position().y()) };
    e.modifiers = modifiersFromQt(event->modifiers());
    if (event->buttons() & Qt::LeftButton)
        e.pressedButton = MouseButton::Left;
    else if (event->buttons() & Qt::RightButton)
        e.pressedButton = MouseButton::Right;
    e.pointer = pointerFromQt(event);
    e.time = EventTime(event->timestamp());
    m_mouse = e.position;
    send(e);
}

void AtramentItem::hoverMoveEvent(QHoverEvent *event)
{
    MouseMoveEvent e;
    e.position = { float(event->position().x()), float(event->position().y()) };
    e.modifiers = modifiersFromQt(event->modifiers());
    // A pen above the screen hovers; Qt Quick's hover where a finger was is none (the window
    // ignores a finger's move without a touch).
    e.pointer = pointerFromQt(event);
    m_mouse = e.position;
    send(e);
}

void AtramentItem::hoverLeaveEvent(QHoverEvent *event)
{
    MouseExitEvent e;
    e.position = { float(event->position().x()), float(event->position().y()) };
    m_mouse = { -1e9f, -1e9f };
    send(e);
}

void AtramentItem::wheelEvent(QWheelEvent *event)
{
    ScrollWheelEvent e;
    e.position = { float(event->position().x()), float(event->position().y()) };
    e.modifiers = modifiersFromQt(event->modifiers());
    const QPoint pixels = event->pixelDelta();
    if (!pixels.isNull()) {
        e.precise = true;
        e.delta = { -float(pixels.x()), -float(pixels.y()) };
    } else {
        // 120 per notch; three lines of about 16 px each, as most desktops scroll.
        const QPoint angle = event->angleDelta();
        e.delta = { -float(angle.x()) / 120.0f * 48.0f, -float(angle.y()) / 120.0f * 48.0f };
    }
    switch (event->phase()) {
    case Qt::ScrollBegin:
        e.phase = TouchPhase::Started;
        break;
    case Qt::ScrollEnd:
        e.phase = TouchPhase::Ended;
        break;
    default:
        e.phase = TouchPhase::Moved;
        break;
    }
    if (send(e))
        event->accept();
    else
        event->ignore();
}

void AtramentItem::keyPressEvent(QKeyEvent *event)
{
    if (event->key() == Qt::Key_Shift || event->key() == Qt::Key_Control || event->key() == Qt::Key_Alt
            || event->key() == Qt::Key_Meta) {
        send(ModifiersChangedEvent { modifiersFromQt(event->modifiers()) });
        event->ignore();
        return;
    }
    KeyDownEvent e;
    e.keystroke = keystrokeFromQt(event->key(), event->modifiers(), event->text());
    e.isRepeat = event->isAutoRepeat();
    if (send(e))
        event->accept();
    else
        event->ignore();
}

void AtramentItem::keyReleaseEvent(QKeyEvent *event)
{
    KeyUpEvent e;
    e.keystroke = keystrokeFromQt(event->key(), event->modifiers(), event->text());
    send(e);
}

void AtramentItem::inputMethodEvent(QInputMethodEvent *event)
{
    InputHandler *h = inputHandler();
    if (!h || m_imeForgetting) {
        // Nothing takes text, or the input method drops a composition the field already ended.
        if (m_imeForgetting)
            event->accept();
        else
            event->ignore();
        return;
    }
    m_app->update([&] { applyInputMethodEvent(*h, *event); });
    // Whatever the field marks now is the input method's composition.
    if (InputHandler *now = inputHandler())
        m_imeComposing = now->markedRange().has_value();
    event->accept();
}

QVariant AtramentItem::inputMethodQuery(Qt::InputMethodQuery query) const
{
    return inputMethodQuery(query, QVariant());
}

QVariant AtramentItem::inputMethodQuery(Qt::InputMethodQuery query, const QVariant &argument) const
{
    InputHandler *h = inputHandler();
    if (query == Qt::ImEnabled)
        return h != nullptr;
    if (!h)
        return QQuickItem::inputMethodQuery(query);
    const InputHandler::Selection sel = h->selection().value_or(InputHandler::Selection{});
    switch (query) {
    case Qt::ImCursorRectangle:
    case Qt::ImAnchorRectangle: {
        // The caret on screen (inside the composition while there is one).
        const int at = query == Qt::ImCursorRectangle ? sel.focus : sel.anchor;
        const std::optional<Rect> r = h->boundsForRange({ at, at });
        return r ? QRectF(r->left(), r->top(), std::max(1.0f, r->width()), r->height()) : QRectF();
    }
    case Qt::ImCursorPosition:
        if (argument.typeId() == QMetaType::QPointF || argument.typeId() == QMetaType::QPoint) {
            // The offset under a point, in the input method's own coordinates (the composition
            // included, which are the field's).
            const QPointF p = argument.toPointF();
            const std::optional<int> at = h->offsetForPoint({float(p.x()), float(p.y())});
            return at ? QVariant(*at) : QVariant();
        }
        return qtField(*h).cursor;
    case Qt::ImAnchorPosition: return qtField(*h).anchor;
    case Qt::ImAbsolutePosition: // one block: the whole field
        return qtField(*h).cursor;
    case Qt::ImSurroundingText: return toQString(qtField(*h).text);
    case Qt::ImCurrentSelection: {
        const QtField f = qtField(*h);
        const int a = std::min(f.cursor, f.anchor);
        const int b = std::max(f.cursor, f.anchor);
        return toQString(std::u16string_view(f.text).substr(std::size_t(a), std::size_t(b - a)));
    }
    case Qt::ImTextBeforeCursor:
    case Qt::ImTextAfterCursor: {
        // Without a length: all of it (QQuickTextInput's answer).
        const QtField f = qtField(*h);
        const int n = int(f.text.size());
        int want = n;
        if (argument.isValid()) {
            bool ok = false;
            const int length = argument.toInt(&ok);
            if (ok)
                want = std::clamp(length, 0, n);
        }
        const int c = std::clamp(f.cursor, 0, n);
        const std::u16string_view text(f.text);
        if (query == Qt::ImTextBeforeCursor) {
            const int from = std::max(0, c - want);
            return toQString(text.substr(std::size_t(from), std::size_t(c - from)));
        }
        return toQString(text.substr(std::size_t(c), std::size_t(std::min(n - c, want))));
    }
    case Qt::ImReadOnly: return false; // Android shows the caret's handle only for a field that says so
    case Qt::ImHints: return int(inputMethodHints());
    default:
        return QQuickItem::inputMethodQuery(query);
    }
}

void AtramentItem::focusInEvent(QFocusEvent *event)
{
    QQuickItem::focusInEvent(event);
    // The input method meets this item afresh (Qt reset it for the item it now follows).
    m_imeFocus = 0;
    m_imeState = {};
    m_imeComposing = false;
    inputStateChanged();
    if (m_callbacks.activeChanged)
        m_callbacks.activeChanged(true);
}

void AtramentItem::focusOutEvent(QFocusEvent *event)
{
    QQuickItem::focusOutEvent(event);
    if (m_callbacks.activeChanged)
        m_callbacks.activeChanged(false);
}

} // namespace brulion::atrament
