#pragma once

// The width Atrament lays a text out at — its words at a size, medium or not, in the window's font
// — for the tests of a part as wide as its words and its sides (a key cap): a measuring view's text,
// told to screen readers, in a window of its own of the test's app.

#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <string>
#include <utility>

namespace textmeasure {

namespace at = brulion::atrament;

struct MeasureView {
    std::u16string text;
    float size;
    bool medium;
    bool semibold;

    MeasureView(at::Context<MeasureView> &, std::u16string t, float s, bool m, bool sb)
        : text(std::move(t)), size(s), medium(m), semibold(sb)
    { }
    at::AnyElement render(at::Window &, at::Context<MeasureView> &)
    {
        at::Div words = at::div().textSize(size).role(at::Role::Text).ariaLabel(u"measure").child(at::text(text));
        if (medium)
            std::move(words).fontMedium();
        if (semibold)
            std::move(words).fontSemibold();
        return at::div().sizeFull().flexCol().itemsStart().child(std::move(words));
    }
};

inline float advanceOf(at::App &app, at::TestPlatform &platform, std::u16string text, float size, bool medium,
                       bool semibold = false)
{
    at::TestWindow &tw = platform.newWindow({400, 100}, 1);
    at::Entity<MeasureView> view = app.newEntity<MeasureView>(std::move(text), size, medium, semibold);
    app.openWindow(tw, view);
    at::Window &window = *app.windows().back();
    window.setAccessibilityEnabled(true);
    tw.settle();
    for (const at::AccessibilityNode *n : window.accessibilityTree().nodes())
        if (n->name == u"measure")
            return n->bounds.width();
    return -1;
}

} // namespace textmeasure
