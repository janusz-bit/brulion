// A finger's swipe across a calendar grid drawn by Atrament (CalendarMonthGrid's and
// CalendarWeekGrid's on touch UIs): pressed, moved — the grid follows it (`dx`) —, lifted past the
// shorter of a length and a share of the grid's width: the next period to the left, the previous to
// the right. A mouse never swipes. The grid moves with the finger, so the finger is lifted over what
// it pressed: that click is the swipe's end, not a tap (endsSwipe).
#pragma once

#include "ui/atrament.h"

#include <QString>

#include <algorithm>
#include <cmath>
#include <utility>

namespace brulion::views::atr {

// Where a lifted swipe goes: nowhere (too short), to the next period, to the previous.
enum class Turn { None, Next, Previous };

struct HorizontalSwipe {
    bool on = false;
    float startX = 0;
    float dx = 0;

    void press(const atrament::MouseDownEvent &e)
    {
        if (e.pointer != atrament::PointerKind::Mouse)
            *this = HorizontalSwipe{true, e.position.x};
    }
    // Whether the grid moved with it.
    bool move(const atrament::MouseMoveEvent &e)
    {
        if (on)
            dx = e.position.x - startX;
        return on;
    }
    // Lifted: to the left the next period, to the right the previous, past min(length, width ×
    // share); over.
    Turn lift(float width, float length, float share)
    {
        const HorizontalSwipe s = std::exchange(*this, HorizontalSwipe{});
        if (!s.on || std::abs(s.dx) <= std::min(length, width * share))
            return Turn::None;
        return std::signbit(s.dx) ? Turn::Next : Turn::Previous;
    }
    // The same as the view's action: "next", "previous", or "" (none).
    QString liftAction(float width, float length, float share)
    {
        const Turn turn = lift(width, length, share);
        return turn == Turn::None ? QString()
                                  : turn == Turn::Next
                       ? QStringLiteral("next")
                       : QStringLiteral("previous");
    }
    // A click that is a finger moved across past the platform's slop.
    static bool isSwipe(const atrament::ClickEvent &click, float slop)
    {
        return click.down.pointer != atrament::PointerKind::Mouse
               && std::abs(click.up.position.x - click.down.position.x) > slop;
    }
};

// A click ending a finger's drag across (the lines moved sideways under it: no tap), past the
// platform's slop.
inline bool fingerPanned(const atrament::ClickEvent &click, atrament::App &app)
{
    return HorizontalSwipe::isSwipe(click, app.platform().touchSlop());
}

// The grid `V`'s swipe lifted: past its look's swipeLength / swipeShare, `V` asks for the next or
// the previous period (its onAction, as PageDown / PageUp).
template<class V>
void finishSwipe(V &v, float width)
{
    const QString action = v.swipe().liftAction(width, v.look().swipeLength, v.look().swipeShare);
    if (!action.isEmpty() && v.onAction)
        v.onAction(action, {});
}

// The grid `V` (a view with `swipe()`, `look()` and `onAction`) followed by a finger: its press,
// moves and release.
template<class V>
atrament::Div withSwipe(atrament::Div grid, atrament::EntityId id)
{
    namespace at = brulion::atrament;
    return std::move(grid)
            .onMouseDown(at::MouseButton::Left,
                         [id](const at::MouseDownEvent &e, at::Window &, at::App &a) {
                             a.updateEntity<V>(id, [&](V &v, at::Context<V> &) { v.swipe().press(e); });
                         })
            .onMouseMove([id](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                a.updateEntity<V>(id, [&](V &v, at::Context<V> &c) {
                    if (v.swipe().move(e))
                        c.notify();
                });
            })
            .onMouseUp(at::MouseButton::Left, [id](const at::MouseUpEvent &, at::Window &w, at::App &a) {
                a.updateEntity<V>(id, [&](V &v, at::Context<V> &c) {
                    finishSwipe(v, w.viewportSize().width);
                    c.notify();
                });
            });
}

// A click on the grid `V` that is its swipe lifted over what it pressed: the swipe ends (true), no tap.
template<class V>
bool endsSwipe(const atrament::ClickEvent &click, atrament::Window &window, atrament::App &app, atrament::EntityId id)
{
    if (!HorizontalSwipe::isSwipe(click, app.platform().touchSlop()))
        return false;
    app.updateEntity<V>(id, [&](V &v, atrament::Context<V> &cx) {
        finishSwipe(v, window.viewportSize().width);
        cx.notify();
    });
    return true;
}

} // namespace brulion::views::atr
