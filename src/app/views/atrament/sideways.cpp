#include "sideways.h"

#include <algorithm>
#include <cmath>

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

void SidewaysScroll::fingerDown(const at::MouseDownEvent &e)
{
    if (e.pointer == at::PointerKind::Mouse)
        m_finger.reset();
    else
        m_finger = Finger{e.position.x, m_x};
}

void SidewaysScroll::fingerMove(const at::MouseMoveEvent &e, float slop)
{
    if (!m_finger)
        return;
    const float dx = e.position.x - m_finger->x;
    if (!m_finger->panning) {
        if (std::abs(dx) <= slop)
            return;
        // (From the slop on: the lines do not jump by it.)
        m_finger->panning = true;
        m_finger->x += std::copysign(slop, dx);
    }
    setOffset(m_finger->offset - (e.position.x - m_finger->x));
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
            .child(at::div().w(m_content).flexShrink0())
            .child(at::canvas({}).onPrepaint([self](at::Rect, at::Window &w, at::App &) { self->sync(w); }).absolute());
}

// (Laid out: the bar dragged since moves the lines — drawn again, they were laid out before it; the
// wheel's or setOffset's offset moves the bar.)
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
        // (The thumb is painted after this: at its new place in this frame.)
        m_barScroll.setOffset({m_x, 0});
        m_barX = m_barScroll.offset().x;
    }
}

} // namespace brulion::views::atr
