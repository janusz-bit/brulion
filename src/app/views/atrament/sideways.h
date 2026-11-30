// SidewaysScroll — lines that scroll sideways together while their gutters stay (the code view's
// lines, the diff's unified lines not wrapped; docs/ATRAMENT.md "The views in Atrament (M3)", step
// 10): the offset clamped to what the content leaves beyond the view, the wheel's x (Shift turns a
// vertical wheel's), and a bar under the lines — a scroller as wide as the content whose drag moves
// the lines, while the wheel's or a set offset moves its thumb; a finger's drag across the lines
// moves them from the platform's slop on (a mouse never: it has the wheel and the bar). A member of
// its view entity (its address stays: the bar's prepaint reaches it).
#pragma once

#include "ui/atrament.h"

#include <optional>

namespace brulion::views::atr {

class SidewaysScroll {
public:
    float offset() const { return m_x; }
    // The content's width and the view's (given each frame): the offset clamped to them.
    void setWidths(float content, float view);
    bool overflows() const { return m_content > m_view; }
    // The offset (clamped); false: it was there already.
    bool setOffset(float x);
    // The wheel's x, or with Shift a vertical wheel's y; false: nothing moved.
    bool wheel(const atrament::ScrollWheelEvent &e);
    // The bar under the lines, `height` tall.
    atrament::AnyElement bar(float height);
    // A finger pressed on the lines (a mouse's press: none, until the next press), moved — past
    // `slop` across, the lines follow it from there (the offset).
    void fingerDown(const atrament::MouseDownEvent &e);
    void fingerMove(const atrament::MouseMoveEvent &e, float slop);

private:
    float clamp(float x) const;
    void sync(atrament::Window &window);

    float m_x = 0;
    float m_content = 0;
    float m_view = 0;
    float m_barX = 0; // the bar's offset as last synced with m_x (a drag moves it)
    struct Finger {
        float x;      // where the lines started following it (its press, then past the slop)
        float offset; // the offset then
        bool panning = false;
    };
    std::optional<Finger> m_finger;
    atrament::ScrollHandle m_barScroll;
};

// The root of a view `V` whose lines a finger moves sideways: its press to `V::fingerPressed`, its
// moves to `V::fingerMoved` (with the platform's slop), the view drawn again when the lines moved
// (`V::sidewaysScroll()`'s offset).
template<class V>
atrament::Div withFingerPan(atrament::Div root, atrament::EntityId id)
{
    namespace at = brulion::atrament;
    return std::move(root)
            .onMouseDown(at::MouseButton::Left,
                         [id](const at::MouseDownEvent &e, at::Window &, at::App &a) {
                             a.updateEntity<V>(id, [&e](V &v, at::Context<V> &) { v.fingerPressed(e); });
                         })
            .onMouseMove([id](const at::MouseMoveEvent &e, at::Window &, at::App &a) {
                a.updateEntity<V>(id, [&](V &v, at::Context<V> &c) {
                    const float before = v.sidewaysScroll().offset();
                    v.fingerMoved(e, a.platform().touchSlop());
                    if (v.sidewaysScroll().offset() != before)
                        c.notify();
                });
            });
}

} // namespace brulion::views::atr
