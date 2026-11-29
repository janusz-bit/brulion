#include "sideways.h"

#include <algorithm>

namespace at = brulion::atrament;

namespace brulion::views::atr {

float SidewaysScroll::clamp(float x) const
{
    return std::clamp(x, 0.0f, std::max(0.0f, m_content - m_view));
}

void SidewaysScroll::setWidths(float content, float view)
{
    m_content = content;
    m_view = view;
    m_x = clamp(m_x);
}

bool SidewaysScroll::setOffset(float x)
{
    const float to = clamp(x);
    if (to == m_x)
        return false;
    m_x = to;
    return true;
}

bool SidewaysScroll::wheel(const at::ScrollWheelEvent &e)
{
    return setOffset(m_x + (e.modifiers.shift && e.delta.x == 0 ? e.delta.y : e.delta.x));
}

// A scroller as wide as the view holding a strip as wide as the content: the platform's thumb.
at::AnyElement SidewaysScroll::bar(float height)
{
    SidewaysScroll *self = this;
    return at::div()
            .id(u"sideways")
            .relative()
            .wFull()
            .h(height)
            .flexShrink0()
            .overflowXScroll()
            .trackScroll(m_barScroll)
            .child(at::div().w(m_content).h(1).flexShrink0())
            .child(at::canvas({})
                           .onPrepaint([self](at::Rect, at::Window &w, at::App &) { self->sync(w); })
                           .absolute()
                           .size(0));
}

// (Laid out: the bar dragged since moves the lines; the wheel's or setOffset's offset moves the
// bar.)
void SidewaysScroll::sync(at::Window &window)
{
    const float barX = m_barScroll.offset().x;
    if (barX != m_barX) {
        m_barX = barX;
        if (clamp(barX) != m_x) {
            m_x = clamp(barX);
            window.refresh();
        }
    } else if (m_x != barX) {
        m_barScroll.setOffset({m_x, 0});
        m_barX = m_barScroll.offset().x;
        window.refresh();
    }
}

} // namespace brulion::views::atr
