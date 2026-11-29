// SidewaysScroll — lines that scroll sideways together while their gutters stay (the code view's
// lines, the diff's unified lines not wrapped; docs/ATRAMENT.md "The views in Atrament (M3)", step
// 10): the offset clamped to what the content leaves beyond the view, the wheel's x (Shift turns a
// vertical wheel's), and a bar under the lines — a scroller as wide as the content whose drag moves
// the lines, while the wheel's or a set offset moves its thumb. A member of its view entity (its
// address stays: the bar's prepaint reaches it).
#pragma once

#include "ui/atrament.h"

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

private:
    float clamp(float x) const;
    void sync(atrament::Window &window);

    float m_x = 0;
    float m_content = 0;
    float m_view = 0;
    float m_barX = 0; // the bar's offset as last synced with m_x (a drag moves it)
    atrament::ScrollHandle m_barScroll;
};

} // namespace brulion::views::atr
