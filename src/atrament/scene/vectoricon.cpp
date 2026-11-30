#include "scene/vectoricon.h"

#include "scene/svgreader_p.h"

#include <algorithm>
#include <cmath>
#include <optional>
#include <string>
#include <string_view>

namespace brulion::atrament {

namespace {

using namespace svg;

// What a shape inherits from the elements around it.
struct Presentation {
    bool fill = true; // SVG's initial fill is black
    bool stroke = false;
    StrokeStyle style;
};

void applyPresentation(const Tag &tag, Presentation &p)
{
    auto paint = [](const std::string &v) {
        std::string_view t = v;
        while (!t.empty() && isSpace(t.front()))
            t.remove_prefix(1);
        while (!t.empty() && isSpace(t.back()))
            t.remove_suffix(1);
        return !t.empty() && t != "none" && t != "transparent";
    };
    if (const std::string *v = tag.value("fill"))
        p.fill = paint(*v);
    if (const std::string *v = tag.value("stroke"))
        p.stroke = paint(*v);
    if (const std::string *v = tag.value("stroke-width")) {
        Numbers n(*v);
        if (const std::optional<float> w = n.number(); w && *w >= 0)
            p.style.width = *w;
    }
    if (const std::string *v = tag.value("stroke-linecap"))
        p.style.cap = *v == "round" ? LineCap::Round : *v == "square" ? LineCap::Square : LineCap::Butt;
    if (const std::string *v = tag.value("stroke-linejoin"))
        p.style.join = *v == "round" ? LineJoin::Round : *v == "bevel" ? LineJoin::Bevel : LineJoin::Miter;
    if (const std::string *v = tag.value("stroke-miterlimit")) {
        Numbers n(*v);
        if (const std::optional<float> m = n.number(); m && *m >= 1)
            p.style.miterLimit = *m;
    }
}

} // namespace

bool parseSvgPathData(std::string_view d, VectorPath &path)
{
    Numbers n(d);
    char command = 0;
    Point current;
    Point start;
    Point lastControl; // the previous curve's second control point (S, T reflect it)
    char lastCommand = 0;
    std::size_t commands = 0;
    while (!n.atEnd()) {
        if (++commands > VectorIcon::kMaxPathCommands)
            return false;
        const char next = n.peek();
        if ((next >= 'A' && next <= 'Z') || (next >= 'a' && next <= 'z')) {
            command = n.take();
        } else if (!command || command == 'Z' || command == 'z' || !n.numberAhead()) {
            return false; // numbers before any command, or after Z
        }
        const bool relative = command >= 'a' && command <= 'z';
        const char upper = char(relative ? command - 'a' + 'A' : command);
        const Point base = relative ? current : Point{};
        auto num = [&n]() { return n.number(); };
        switch (upper) {
        case 'M': {
            const auto x = num(), y = x ? num() : std::nullopt;
            if (!y)
                return false;
            current = base + Point{*x, *y};
            start = current;
            path.moveTo(current);
            // Further pairs are lines.
            command = relative ? 'l' : 'L';
            lastCommand = 'M';
            continue;
        }
        case 'L': {
            const auto x = num(), y = x ? num() : std::nullopt;
            if (!y)
                return false;
            current = base + Point{*x, *y};
            path.lineTo(current);
            break;
        }
        case 'H': {
            const auto x = num();
            if (!x)
                return false;
            current = {(relative ? current.x : 0) + *x, current.y};
            path.lineTo(current);
            break;
        }
        case 'V': {
            const auto y = num();
            if (!y)
                return false;
            current = {current.x, (relative ? current.y : 0) + *y};
            path.lineTo(current);
            break;
        }
        case 'C': {
            float v[6];
            for (float &x : v) {
                const auto r = num();
                if (!r)
                    return false;
                x = *r;
            }
            const Point c1 = base + Point{v[0], v[1]};
            const Point c2 = base + Point{v[2], v[3]};
            current = base + Point{v[4], v[5]};
            path.cubicTo(c1, c2, current);
            lastControl = c2;
            lastCommand = 'C';
            continue;
        }
        case 'S': {
            float v[4];
            for (float &x : v) {
                const auto r = num();
                if (!r)
                    return false;
                x = *r;
            }
            const Point c1 = lastCommand == 'C' ? current * 2 - lastControl : current;
            const Point c2 = base + Point{v[0], v[1]};
            current = base + Point{v[2], v[3]};
            path.cubicTo(c1, c2, current);
            lastControl = c2;
            lastCommand = 'C';
            continue;
        }
        case 'Q': {
            float v[4];
            for (float &x : v) {
                const auto r = num();
                if (!r)
                    return false;
                x = *r;
            }
            const Point c = base + Point{v[0], v[1]};
            current = base + Point{v[2], v[3]};
            path.quadTo(c, current);
            lastControl = c;
            lastCommand = 'Q';
            continue;
        }
        case 'T': {
            const auto x = num(), y = x ? num() : std::nullopt;
            if (!y)
                return false;
            const Point c = lastCommand == 'Q' ? current * 2 - lastControl : current;
            current = base + Point{*x, *y};
            path.quadTo(c, current);
            lastControl = c;
            lastCommand = 'Q';
            continue;
        }
        case 'A': {
            const auto rx = num(), ry = rx ? num() : std::nullopt, rot = ry ? num() : std::nullopt;
            const auto large = rot ? n.flag() : std::nullopt, sweep = large ? n.flag() : std::nullopt;
            const auto x = sweep ? num() : std::nullopt, y = x ? num() : std::nullopt;
            if (!y)
                return false;
            current = base + Point{*x, *y};
            path.arcTo(*rx, *ry, *rot, *large, *sweep, current);
            break;
        }
        case 'Z':
            path.close();
            current = start;
            break;
        default: return false;
        }
        lastCommand = upper;
    }
    return true;
}

std::shared_ptr<const VectorIcon> VectorIcon::parseSvg(std::string_view svg)
{
    if (svg.size() > kMaxSvgBytes)
        return nullptr;
    const std::vector<Tag> tags = readTags(svg);
    auto icon = std::make_shared<VectorIcon>();
    std::vector<Presentation> stack;
    int skipped = 0; // inside an element whose content is never drawn (<defs>, <clipPath>, …)
    bool inSvg = false;
    std::size_t commands = 0;
    for (const Tag &tag : tags) {
        const std::string_view name = tag.name;
        if (tag.closing) {
            if (skipped > 0) {
                --skipped;
                continue;
            }
            if ((name == "g" || name == "svg" || name == "a") && !stack.empty())
                stack.pop_back();
            continue;
        }
        if (skipped > 0) {
            if (!tag.selfClosing)
                ++skipped;
            continue;
        }
        if (name == "svg") {
            Presentation p = stack.empty() ? Presentation{} : stack.back();
            applyPresentation(tag, p);
            if (!inSvg) {
                inSvg = true;
                icon->m_viewBox = viewBoxOf(tag, 24);
            }
            if (!tag.selfClosing)
                stack.push_back(p);
            continue;
        }
        if (!inSvg)
            continue;
        if (name == "g" || name == "a") {
            Presentation p = stack.empty() ? Presentation{} : stack.back();
            applyPresentation(tag, p);
            if (!tag.selfClosing)
                stack.push_back(p);
            continue;
        }
        if (!isShape(name)) {
            // defs, clipPath, mask, symbol, text, style…: nothing of it is drawn here.
            if (!tag.selfClosing)
                ++skipped;
            continue;
        }
        Presentation p = stack.empty() ? Presentation{} : stack.back();
        applyPresentation(tag, p);
        Shape s;
        s.filled = shapePath(tag, s.path, commands) && p.fill; // (a line has no inside)
        s.stroked = p.stroke && p.style.width > 0;
        s.stroke = p.style;
        if (!tag.selfClosing)
            ++skipped; // (a shape's children — <title>, <animate> — are not drawn)
        if (!s.path.isEmpty() && (s.filled || s.stroked))
            icon->m_shapes.push_back(std::move(s));
        if (commands > kMaxPathCommands)
            break;
    }
    if (icon->m_shapes.empty())
        return nullptr;
    return icon;
}

std::shared_ptr<const VectorIcon::Outline> VectorIcon::outline(float side) const
{
    if (!(side > 0) || !std::isfinite(side))
        return std::make_shared<const Outline>();
    for (std::size_t i = 0; i < m_outlines.size(); ++i) {
        if (m_outlines[i].first == side) {
            // The most recent last.
            std::rotate(m_outlines.begin() + std::ptrdiff_t(i), m_outlines.begin() + std::ptrdiff_t(i) + 1,
                        m_outlines.end());
            return m_outlines.back().second;
        }
    }
    const Rect vb = m_viewBox;
    const float scale = side / std::max(vb.width(), vb.height());
    PathTransform t;
    t.scale = scale;
    t.offset = {(side - vb.width() * scale) / 2 - vb.left() * scale, (side - vb.height() * scale) / 2 - vb.top() * scale};
    // Small icons need finer curves than a page's paths.
    const float tolerance = 0.08f;
    PathBuilder fill;
    PathBuilder stroke;
    for (const Shape &s : m_shapes) {
        const std::vector<FlatContour> contours = s.path.flatten(t, tolerance);
        if (s.filled)
            fillContours(contours, fill);
        if (s.stroked) {
            StrokeStyle style = s.stroke;
            style.width *= scale;
            for (float &d : style.dashes)
                d *= scale;
            style.dashOffset *= scale;
            strokeContours(contours, style, stroke, tolerance);
        }
    }
    auto out = std::make_shared<Outline>();
    out->fill = std::move(fill).build(transparent(), {});
    out->stroke = std::move(stroke).build(transparent(), {});
    m_outlines.emplace_back(side, out);
    constexpr std::size_t kSizesKept = 4;
    if (m_outlines.size() > kSizesKept)
        m_outlines.erase(m_outlines.begin());
    return out;
}

} // namespace brulion::atrament
