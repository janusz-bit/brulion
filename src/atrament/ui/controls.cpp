#include "ui/controls.h"

#include "scene/vectorpath.h"
#include "ui/text.h"
#include "ui/window.h"

#include <algorithm>
#include <charconv>
#include <cmath>
#include <numbers>
#include <string>

namespace brulion::atrament {

namespace {

// A finger's target (Theme.touchTarget).
constexpr float kTouchTarget = 44;

// A switch's or a check box's row, at least (BSwitch's and BCheckBox's): 28 px, a finger's touch
// target on touch UIs.
float toggleRowHeight(const ControlLook &look)
{
    return look.touch ? kTouchTarget : 28;
}

// The switch's mark in its knob: a check when on, a cross when off (in the track's colour).
void paintSwitchMark(bool on, Rect knob, Color colour, Window &window)
{
    VectorPath path;
    const float s = knob.width();
    const Point o = knob.origin;
    if (on) {
        path.moveTo({o.x + s * 0.28f, o.y + s * 0.52f});
        path.lineTo({o.x + s * 0.44f, o.y + s * 0.68f});
        path.lineTo({o.x + s * 0.72f, o.y + s * 0.34f});
    } else {
        path.moveTo({o.x + s * 0.34f, o.y + s * 0.34f});
        path.lineTo({o.x + s * 0.66f, o.y + s * 0.66f});
        path.moveTo({o.x + s * 0.66f, o.y + s * 0.34f});
        path.lineTo({o.x + s * 0.34f, o.y + s * 0.66f});
    }
    StrokeStyle style;
    style.width = 1.6f;
    style.cap = LineCap::Round;
    style.join = LineJoin::Round;
    window.strokePath(path, PathTransform{}, style, colour);
}

// A title bar button's glyph: minimize a line, maximize a square, restore two, close a cross.
void paintTitleGlyph(TitleButton button, bool maximized, Rect b, Color colour, Window &window)
{
    VectorPath path;
    const float s = std::min(b.width(), b.height());
    const Point o{b.center().x - s / 2, b.center().y - s / 2};
    const auto at = [&](float x, float y) { return Point{o.x + s * x, o.y + s * y}; };
    switch (button) {
    case TitleButton::Minimize:
        path.moveTo(at(0.33f, 0.62f));
        path.lineTo(at(0.67f, 0.62f));
        break;
    case TitleButton::Maximize:
        if (maximized) {
            path.addRect(Rect{at(0.42f, 0.26f), {s * 0.32f, s * 0.32f}});
            path.addRect(Rect{at(0.26f, 0.42f), {s * 0.32f, s * 0.32f}});
        } else {
            path.addRect(Rect{at(0.34f, 0.34f), {s * 0.32f, s * 0.32f}});
        }
        break;
    case TitleButton::Close:
        path.moveTo(at(0.35f, 0.35f));
        path.lineTo(at(0.65f, 0.65f));
        path.moveTo(at(0.65f, 0.35f));
        path.lineTo(at(0.35f, 0.65f));
        break;
    }
    StrokeStyle style;
    style.width = 1.4f;
    style.cap = LineCap::Round;
    style.join = LineJoin::Round;
    window.strokePath(path, PathTransform{}, style, colour);
}

// A title bar's button: its glyph in a round, the bar's move never started from it.
Div titleButton(TitleButton button, bool maximized, const CloseListener &onClose, const TitleBarWords &words,
                const ControlLook &look)
{
    const std::u16string &name = button == TitleButton::Minimize ? words.minimize
                                 : button == TitleButton::Close  ? words.close
                                 : maximized                     ? words.restore
                                                                 : words.maximize;
    const Color colour = look.text;
    return div()
            .id(ElementId(u"titlebutton", std::uint64_t(button)))
            .size(look.titleButtonSize)
            .flexShrink0()
            .roundedFull()
            .bg(look.band)
            .hover([c = look.bandBorder](Style &s) { s.background = Background::solid(c); })
            .role(Role::Button)
            .ariaLabel(name)
            .relative()
            .onMouseDown(MouseButton::Left, [](const MouseDownEvent &, Window &w, App &) { w.stopPropagation(); })
            .onClick([button, maximized, onClose](const ClickEvent &, Window &w, App &a) {
                PlatformWindow *p = w.platformWindow();
                if (button == TitleButton::Close)
                    onClose(w, a);
                else if (p && button == TitleButton::Minimize)
                    p->minimize();
                else if (p)
                    p->setMaximized(!maximized);
            })
            .child(canvas([button, maximized, colour](Rect b, Window &w, App &) {
                       paintTitleGlyph(button, maximized, b, colour, w);
                   }).sizeFull());
}

// One side of a title bar: its buttons in order, as wide as the other side (the title centred).
Div titleSide(const std::vector<TitleButton> &buttons, bool trailing, bool maximized, const CloseListener &onClose,
              const TitleBarWords &words, const ControlLook &look)
{
    Div side = div().flex1().flexRow().itemsCenter().gap(look.titleButtonGap);
    if (trailing)
        std::move(side).justifyEnd();
    for (TitleButton b : buttons)
        std::move(side).child(titleButton(b, maximized, onClose, words, look));
    return side;
}

} // namespace

Div titleBar(ElementId id, std::u16string_view title, const TitleBarButtons &buttons, bool maximized,
             CloseListener onClose, const TitleBarWords &words, const ControlLook &look)
{
    return div()
            .id(id)
            .flexRow()
            .itemsCenter()
            .flexShrink0()
            .h(look.titleBarHeight)
            .px(look.titleBarPadding)
            .gap(look.titleGap)
            .role(Role::Group)
            .ariaLabel(title)
            .onMouseDown(MouseButton::Left,
                         [](const MouseDownEvent &e, Window &w, App &) {
                             if (PlatformWindow *p = w.platformWindow()) {
                                 if (e.clickCount == 2)
                                     p->setMaximized(!p->isMaximized());
                                 else
                                     p->startMove();
                             }
                         })
            .child(titleSide(buttons.leading, false, maximized, onClose, words, look))
            .child(div().minW0()
                           .flexShrink()
                           .textSize(look.textSize)
                           .fontSemibold()
                           .textColor(look.text)
                           .whitespaceNowrap()
                           .lineClamp(1)
                           .flexCol()
                           .child(text(title)))
            .child(titleSide(buttons.trailing, true, maximized, onClose, words, look));
}

namespace {

// An edge or a corner of the window: a press starts the system's resize from it.
Div resizeEdge(PlatformWindow::ResizeEdge edge, CursorStyle cursor)
{
    return div().absolute().cursor(cursor).onMouseDown(MouseButton::Left,
                                                       [edge](const MouseDownEvent &, Window &w, App &) {
                                                           if (PlatformWindow *p = w.platformWindow())
                                                               p->startResize(edge);
                                                           w.stopPropagation();
                                                       });
}

} // namespace

Div windowEdges(Div content, float width, float corner)
{
    using Edge = PlatformWindow::ResizeEdge;
    return div()
            .relative()
            .sizeFull()
            .child(std::move(content))
            .child(resizeEdge(Edge::Top, CursorStyle::ResizeUpDown).top(0).left(corner).right(corner).h(width))
            .child(resizeEdge(Edge::Bottom, CursorStyle::ResizeUpDown).bottom(0).left(corner).right(corner).h(width))
            .child(resizeEdge(Edge::Left, CursorStyle::ResizeLeftRight).left(0).top(corner).bottom(corner).w(width))
            .child(resizeEdge(Edge::Right, CursorStyle::ResizeLeftRight).right(0).top(corner).bottom(corner).w(width))
            .child(resizeEdge(Edge::TopLeft, CursorStyle::ResizeUpDown).top(0).left(0).size(corner))
            .child(resizeEdge(Edge::TopRight, CursorStyle::ResizeUpDown).top(0).right(0).size(corner))
            .child(resizeEdge(Edge::BottomLeft, CursorStyle::ResizeUpDown).bottom(0).left(0).size(corner))
            .child(resizeEdge(Edge::BottomRight, CursorStyle::ResizeUpDown).bottom(0).right(0).size(corner));
}

namespace {

// The slider's drag, kept across frames while it is drawn (its thumb's press to the release), and
// the track's bounds as the last frame laid it out.
struct SliderDrag {
    bool active = false;
};
struct SliderFrame {
    Rect track;
    SliderDrag *drag = nullptr;
    void press() const
    {
        if (drag)
            drag->active = true;
    }
    void release() const
    {
        if (drag)
            drag->active = false;
    }
    // Whether a move goes on with the drag (a move without the button ends it).
    bool drags(const MouseMoveEvent &e) const
    {
        if (!drag || !drag->active)
            return false;
        drag->active = e.pressedButton == MouseButton::Left;
        return drag->active;
    }
};

// A slider's keys: by how many steps each moves the value, or to which end (−1 the minimum, +1 the
// maximum).
struct SliderKey {
    std::u16string_view key;
    float steps;
    int end;
};
constexpr SliderKey kSliderKeys[] = {{u"left", -1, 0},      {u"down", -1, 0},   {u"right", 1, 0}, {u"up", 1, 0},
                                     {u"pagedown", -10, 0}, {u"pageup", 10, 0}, {u"home", 0, -1}, {u"end", 0, 1}};

// A segmented choice's option `i`: its icon (if any) and its word — never broken —, as wide as
// they are and a share of what the band has beyond them; raised when `current`, a click asks for it
// otherwise.
Div segment(int i, std::u16string_view option, bool current, const ChoiceListener &onSelect, const ControlLook &look,
            AnyElement icon)
{
    return div()
            .id(ElementId(u"segment", std::uint64_t(i)))
            .flexGrow(1)
            .flexShrink0()
            .whitespaceNowrap()
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .px(10)
            .gap(6)
            .rounded(std::max(0.0f, look.radius - 2))
            .bg(current ? look.raised : transparent())
            .border(current ? 1.0f : 0.0f)
            .borderColor(look.raisedBorder)
            .textSize(look.textSize)
            .textColor(look.text)
            .when(current, [](Div &&d) { return std::move(d).fontSemibold(); })
            .when(!current, [](Div &&d) { return std::move(d).fontMedium(); })
            .cursorPointer()
            .role(Role::Tab)
            .ariaLabel(option)
            .selected(current)
            .onClick([onSelect, i, current](const ClickEvent &, Window &w, App &a) {
                if (!current)
                    onSelect(i, w, a);
            })
            .when(!icon.isEmpty(), [&icon](Div &&d) { return std::move(d).child(std::move(icon)); })
            .child(text(option));
}

} // namespace

float steppedValue(float value, float min, float max, float step)
{
    const float clamped = std::clamp(value, min, max);
    if (step <= 0)
        return clamped;
    const float steps = std::floor((max - min) / step + 1e-4f);
    return min + std::clamp(std::round((clamped - min) / step), 0.0f, steps) * step;
}

std::optional<float> sliderAfterKey(std::u16string_view key, float value, float min, float max, float step)
{
    const float unit = step > 0 ? step : (max - min) / 100;
    for (const SliderKey &k : kSliderKeys)
        if (k.key == key)
            return steppedValue(k.end < 0 ? min : k.end > 0 ? max : value + k.steps * unit, min, max, step);
    return std::nullopt;
}

float sliderShare(float value, float min, float max)
{
    return max > min ? std::clamp((value - min) / (max - min), 0.0f, 1.0f) : 0.0f;
}

float sliderValueAt(float x, Rect track, float min, float max, float step)
{
    const float share = track.width() > 0 ? std::clamp((x - track.left()) / track.width(), 0.0f, 1.0f) : 0.0f;
    return steppedValue(min + share * (max - min), min, max, step);
}

int segmentAfterKey(std::u16string_view key, int selected, int count)
{
    if (key == u"left")
        return std::max(0, selected - 1);
    if (key == u"right")
        return std::min(count - 1, selected + 1);
    if (key == u"home")
        return 0;
    if (key == u"end")
        return count - 1;
    return -1;
}

Div switchControl(ElementId id, bool on, std::u16string_view label, ToggleListener onChange, const ControlLook &look)
{
    return switchControl(id, on, label, {}, std::move(onChange), look);
}

Div switchControl(ElementId id, bool on, std::u16string_view label, std::u16string_view description,
                  ToggleListener onChange, const ControlLook &look, AnyElement leading)
{
    const float width = look.touch ? 40 : 34;
    const float height = look.touch ? 24 : 20;
    constexpr float inset = 2;
    const float knob = height - 2 * inset;
    const Color track = on ? look.trackOn : look.trackOff;
    return div()
            .id(id)
            .flexRow()
            .itemsCenter()
            .gap(10)
            .minH(toggleRowHeight(look))
            .cursorPointer()
            .role(Role::Switch)
            .ariaLabel(label)
            .when(!description.empty(), [description](Div &&d) { return std::move(d).ariaDescription(description); })
            .checked(on)
            .onClick([onChange, on](const ClickEvent &, Window &w, App &a) { onChange(!on, w, a); })
            .when(!leading.isEmpty(), [&leading](Div &&d) { return std::move(d).child(std::move(leading)); })
            .child(div().flex1()
                           .flexCol()
                           .gap(2)
                           .textSize(look.textSize)
                           .textColor(look.text)
                           .child(text(label))
                           .when(!description.empty(),
                                 [description, &look](Div &&d) {
                                     return std::move(d).child(div().textSize(look.smallSize)
                                                                       .textColor(look.muted)
                                                                       .child(text(description)));
                                 }))
            .child(div().relative().w(width).h(height).flexShrink0().roundedFull().bg(track).child(
                    div().absolute()
                            .top(inset)
                            .left(on ? width - knob - inset : inset)
                            .size(knob)
                            .roundedFull()
                            .bg(look.knob)
                            .child(canvas([on, track](Rect b, Window &w, App &) { paintSwitchMark(on, b, track, w); })
                                           .absolute()
                                           .inset(0))));
}

Div checkBox(ElementId id, bool checked, std::u16string_view label, ToggleListener onChange, const ControlLook &look)
{
    const float box = look.touch ? 22 : 18;
    return div()
            .id(id)
            .flexRow()
            .itemsCenter()
            .gap(10)
            .minH(toggleRowHeight(look))
            .cursorPointer()
            .role(Role::CheckBox)
            .ariaLabel(label)
            .checked(checked)
            .onClick([onChange, checked](const ClickEvent &, Window &w, App &a) { onChange(!checked, w, a); })
            .child(div().size(box)
                           .flexShrink0()
                           .rounded(4)
                           .when(checked, [&look](Div &&d) { return std::move(d).bg(look.trackOn); })
                           .when(!checked,
                                 [&look](Div &&d) { return std::move(d).border(1.5f).borderColor(look.trackOff); })
                           .when(checked,
                                 [&look](Div &&d) {
                                     return std::move(d).child(canvas([knob = look.knob](Rect b, Window &w, App &) {
                                                                   paintSwitchMark(true, b, knob, w);
                                                               })
                                                                       .absolute()
                                                                       .inset(0));
                                 })
                           .relative())
            .child(div().flex1().minW(0).textSize(look.textSize).textColor(look.text).child(text(label)));
}

Div segmented(ElementId id, std::span<const std::u16string> options, int selected, std::u16string_view label,
              ChoiceListener onSelect, const ControlLook &look, const SegmentIcon &icon)
{
    const int count = int(options.size());
    const float height = look.touch ? std::max(kTouchTarget, look.controlHeight) : look.controlHeight;
    Div band = div().id(id)
                       .flexRow()
                       .h(height)
                       .p(2)
                       .gap(2)
                       .rounded(look.radius)
                       .bg(look.band)
                       .border(1)
                       .borderColor(look.bandBorder)
                       .role(Role::TabList)
                       .ariaLabel(label)
                       .onKeyDown([onSelect, selected, count](const KeyDownEvent &e, Window &w, App &a) {
                           const int to =
                                   e.keystroke.modifiers.any() ? -1 : segmentAfterKey(e.keystroke.key, selected, count);
                           if (to < 0)
                               return;
                           w.stopPropagation();
                           if (to != selected)
                               onSelect(to, w, a);
                       });
    for (int i = 0; i < count; ++i)
        std::move(band).child(
                segment(i, options[std::size_t(i)], i == selected, onSelect, look, icon ? icon(i) : AnyElement()));
    return band;
}

namespace {

// The fewest decimals that write a step (to a thousandth of it, at most three); no step: two.
int stepDecimals(float step)
{
    if (step <= 0)
        return 2;
    int decimals = 0;
    for (double scaled = step; decimals < 3 && std::abs(scaled - std::round(scaled)) > 1e-3 * scaled; scaled *= 10)
        ++decimals;
    return decimals;
}

// The words a slider's value is said in: the caller's, else its number.
std::u16string valueWords(std::u16string_view valueText, float value, float step)
{
    return valueText.empty() ? sliderValueText(value, step) : std::u16string(valueText);
}

} // namespace

std::u16string sliderValueText(float value, float step)
{
    // (to_chars: never the locale's decimal comma. 64 holds a float's every fixed digit.)
    char buf[64];
    const std::to_chars_result written =
            std::to_chars(buf, buf + sizeof buf, double(value), std::chars_format::fixed, stepDecimals(step));
    std::string s(buf, written.ptr);
    if (s.find('.') != std::string::npos) {
        while (s.back() == '0')
            s.pop_back();
        if (s.back() == '.')
            s.pop_back();
    }
    if (s == "-0")
        s = "0";
    return std::u16string(s.begin(), s.end());
}

Div slider(ElementId id, float value, float min, float max, float step, std::u16string_view label,
           ValueListener onChange, const ControlLook &look, std::u16string_view valueText)
{
    const float height = look.touch ? 44 : 28;
    constexpr float thumb = 16;
    const float share = sliderShare(value, min, max);
    // (Asked only when it changes the value.)
    auto ask = [onChange, value](float to, Window &w, App &a) {
        if (to != value)
            onChange(to, w, a);
    };
    auto frame = std::make_shared<SliderFrame>();
    auto at = [frame, min, max, step](float x) { return sliderValueAt(x, frame->track, min, max, step); };
    auto setValue = [ask, min, max, step](const AccessibilityActionRequest &r, Window &w, App &a) {
        ask(steppedValue(r.number, min, max, step), w, a);
    };
    return div()
            .id(id)
            .relative()
            .wFull()
            .h(height)
            .cursorPointer()
            .role(Role::Slider)
            .ariaLabel(label)
            .rangeValue(value, min, max, step)
            .ariaValueText(valueWords(valueText, value, step))
            .active([](Style &) {}) // (the press followed outside it: its moves still come here)
            .onMouseDown(MouseButton::Left,
                         [frame, ask, at](const MouseDownEvent &e, Window &w, App &a) {
                             frame->press();
                             ask(at(e.position.x), w, a);
                         })
            .onMouseMove([frame, ask, at](const MouseMoveEvent &e, Window &w, App &a) {
                if (frame->drags(e))
                    ask(at(e.position.x), w, a);
            })
            .onMouseUp(MouseButton::Left, [frame](const MouseUpEvent &, Window &, App &) { frame->release(); })
            .onKeyDown([ask, value, min, max, step](const KeyDownEvent &e, Window &w, App &a) {
                const std::optional<float> to = e.keystroke.modifiers.any()
                                                        ? std::nullopt
                                                        : sliderAfterKey(e.keystroke.key, value, min, max, step);
                if (!to)
                    return;
                w.stopPropagation();
                ask(*to, w, a);
            })
            .onAccessibilityAction(AccessibilityAction::Increment,
                                   [ask, value, min, max, step](const AccessibilityActionRequest &, Window &w, App &a) {
                                       ask(*sliderAfterKey(u"right", value, min, max, step), w, a);
                                   })
            .onAccessibilityAction(AccessibilityAction::Decrement,
                                   [ask, value, min, max, step](const AccessibilityActionRequest &, Window &w, App &a) {
                                       ask(*sliderAfterKey(u"left", value, min, max, step), w, a);
                                   })
            .onAccessibilityAction(AccessibilityAction::SetValue, setValue)
            // The rail, the fill up to the value, the thumb there; the track's bounds and the drag
            // for the pointer.
            .child(canvas([frame, share, look](Rect b, Window &w, App &) {
                       const Rect track =
                               Rect::fromLTRB(b.left() + thumb / 2, b.top(), b.right() - thumb / 2, b.bottom());
                       frame->track = track;
                       const float y = b.center().y;
                       const float x = track.left() + share * track.width();
                       w.paintQuad(Rect::fromLTRB(track.left(), y - 2, track.right(), y + 2),
                                   Background::solid(look.rail), {}, transparent(), Corners::all(2));
                       w.paintQuad(Rect::fromLTRB(track.left(), y - 2, x, y + 2), Background::solid(look.fill), {},
                                   transparent(), Corners::all(2));
                       w.paintQuad(Rect::fromXYWH(x - thumb / 2, y - thumb / 2, thumb, thumb),
                                   Background::solid(look.knob), Edges::all(2), look.fill, Corners::all(thumb / 2));
                   })
                           .onPrepaint([frame](Rect, Window &w, App &) { frame->drag = &w.elementState<SliderDrag>(); })
                           .absolute()
                           .inset(0));
}

void paintSpinner(Window &w, Point c, float size, Color color, std::chrono::steady_clock::time_point now)
{
    const float stroke = std::max(1.5f, size / 9);
    const float r = (size - stroke) / 2;
    StrokeStyle line;
    line.width = stroke;
    VectorPath ring;
    ring.addEllipse(c, r, r);
    w.strokePath(ring, {}, line, color.fadedBy(0.22f));
    // Animations off (Appearance::reducedMotion): a still frame, the arc from the top.
    const auto ms =
            w.appearance().reducedMotion
                    ? 0
                    : std::chrono::duration_cast<std::chrono::milliseconds>(now.time_since_epoch()).count() % 850;
    const double from = -std::numbers::pi / 2 + double(ms) / 850.0 * 2 * std::numbers::pi;
    const double to = from + 100.0 / 180.0 * std::numbers::pi;
    VectorPath arc;
    arc.moveTo({c.x + r * float(std::cos(from)), c.y + r * float(std::sin(from))});
    arc.arcTo(r, r, 0, false, true, {c.x + r * float(std::cos(to)), c.y + r * float(std::sin(to))});
    line.cap = LineCap::Round;
    w.strokePath(arc, {}, line, color);
}

} // namespace brulion::atrament
