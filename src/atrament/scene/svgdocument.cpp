#include "scene/svgdocument.h"

#include "scene/svgreader_p.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <numbers>
#include <optional>
#include <utility>

namespace brulion::atrament {

using namespace svg;

namespace {

// --- colours ---------------------------------------------------------------------------------------

struct NamedColour {
    std::string_view name;
    std::uint32_t rgb;
};

// CSS's colour keywords most drawings use (CSS 2's sixteen, orange, and the common greys and
// tints); another keyword is not read (the document is not supported, never a wrong colour).
constexpr std::array kColours{
        NamedColour{"black", 0x000000},      NamedColour{"silver", 0xc0c0c0},    NamedColour{"gray", 0x808080},
        NamedColour{"grey", 0x808080},       NamedColour{"white", 0xffffff},     NamedColour{"maroon", 0x800000},
        NamedColour{"red", 0xff0000},        NamedColour{"purple", 0x800080},    NamedColour{"fuchsia", 0xff00ff},
        NamedColour{"magenta", 0xff00ff},    NamedColour{"green", 0x008000},     NamedColour{"lime", 0x00ff00},
        NamedColour{"olive", 0x808000},      NamedColour{"yellow", 0xffff00},    NamedColour{"navy", 0x000080},
        NamedColour{"blue", 0x0000ff},       NamedColour{"teal", 0x008080},      NamedColour{"aqua", 0x00ffff},
        NamedColour{"cyan", 0x00ffff},       NamedColour{"orange", 0xffa500},    NamedColour{"darkgray", 0xa9a9a9},
        NamedColour{"darkgrey", 0xa9a9a9},   NamedColour{"lightgray", 0xd3d3d3}, NamedColour{"lightgrey", 0xd3d3d3},
        NamedColour{"dimgray", 0x696969},    NamedColour{"dimgrey", 0x696969},   NamedColour{"gainsboro", 0xdcdcdc},
        NamedColour{"whitesmoke", 0xf5f5f5}, NamedColour{"brown", 0xa52a2a},     NamedColour{"pink", 0xffc0cb},
        NamedColour{"gold", 0xffd700},       NamedColour{"darkred", 0x8b0000},   NamedColour{"darkgreen", 0x006400},
        NamedColour{"darkblue", 0x00008b},   NamedColour{"lightblue", 0xadd8e6}, NamedColour{"skyblue", 0x87ceeb},
        NamedColour{"steelblue", 0x4682b4},  NamedColour{"royalblue", 0x4169e1}, NamedColour{"tomato", 0xff6347},
        NamedColour{"coral", 0xff7f50},      NamedColour{"salmon", 0xfa8072},    NamedColour{"crimson", 0xdc143c},
        NamedColour{"indigo", 0x4b0082},     NamedColour{"violet", 0xee82ee},    NamedColour{"tan", 0xd2b48c},
        NamedColour{"beige", 0xf5f5dc},      NamedColour{"ivory", 0xfffff0},     NamedColour{"khaki", 0xf0e68c},
};

// (SVG's white space: what isSpace() takes.)
constexpr std::string_view kSpaces = " \t\n\r\f";

std::string_view trimmed(std::string_view t)
{
    const std::size_t first = t.find_first_not_of(kSpaces);
    return first == std::string_view::npos ? std::string_view()
                                           : t.substr(first, t.find_last_not_of(kSpaces) - first + 1);
}

std::string lowered(std::string_view t)
{
    std::string out(t);
    std::transform(out.begin(), out.end(), out.begin(), [](char c) { return c >= 'A' && c <= 'Z' ? char(c + 32) : c; });
    return out;
}

int hexDigit(char c)
{
    if (isDigit(c))
        return c - '0';
    if (c >= 'a' && c <= 'f')
        return c - 'a' + 10;
    return -1;
}

// The hex digits' values; nullopt for anything else.
std::optional<std::array<int, 8>> hexDigits(std::string_view h)
{
    std::array<int, 8> d{};
    for (std::size_t i = 0; i < h.size(); ++i)
        if ((d[i] = hexDigit(h[i])) < 0)
            return std::nullopt;
    return d;
}

// #rgb, #rgba, #rrggbb, #rrggbbaa (lower-case).
std::optional<Color> hexColour(std::string_view h)
{
    const std::size_t n = h.size();
    if (n != 3 && n != 4 && n != 6 && n != 8)
        return std::nullopt;
    const std::optional<std::array<int, 8>> d = hexDigits(h);
    if (!d)
        return std::nullopt;
    const bool shortForm = n < 6;
    const auto channel = [&](std::size_t i) {
        return (shortForm ? (*d)[i] * 17 : (*d)[2 * i] * 16 + (*d)[2 * i + 1]) / 255.0f;
    };
    return Color{channel(0), channel(1), channel(2), n == 4 || n == 8 ? channel(3) : 1.0f};
}

// rgb(r, g, b) / rgba(r, g, b, a): channels 0–255 or percentages, alpha 0–1.
std::optional<Color> functionalColour(std::string_view args)
{
    Numbers n(args);
    float c[4]{};
    int count = 0;
    while (!n.atEnd()) {
        const std::optional<float> v = count < 4 ? n.number() : std::nullopt;
        if (!v)
            return std::nullopt;
        const bool percent = n.peek() == '%';
        if (percent)
            n.take();
        c[count] = count < 3 ? (percent ? *v / 100 : *v / 255) : *v;
        ++count;
    }
    if (count < 3)
        return std::nullopt;
    return Color{std::clamp(c[0], 0.0f, 1.0f), std::clamp(c[1], 0.0f, 1.0f), std::clamp(c[2], 0.0f, 1.0f),
                 count > 3 ? std::clamp(c[3], 0.0f, 1.0f) : 1.0f};
}

// A colour value: a keyword, #hex, rgb()/rgba(), currentColor (black: an <img> has no colour of
// its own); nullopt when not read.
std::optional<Color> parseColour(std::string_view value)
{
    const std::string v = lowered(trimmed(value));
    if (v.starts_with('#'))
        return hexColour(std::string_view(v).substr(1));
    if ((v.starts_with("rgb(") || v.starts_with("rgba(")) && v.ends_with(')'))
        return functionalColour(std::string_view(v).substr(v.find('(') + 1, v.size() - v.find('(') - 2));
    if (v == "currentcolor")
        return black();
    for (const NamedColour &c : kColours)
        if (c.name == v)
            return rgb(c.rgb);
    return std::nullopt;
}

// --- transforms ------------------------------------------------------------------------------------

using Affine = SvgDocument::Affine;

float radians(float degrees)
{
    return degrees * std::numbers::pi_v<float> / 180;
}

// A skew along x (or y): the tangent of its angle in the matrix.
Affine skew(float degrees, bool alongX)
{
    const float t = std::tan(radians(degrees));
    return alongX ? Affine{1, 0, t, 1, 0, 0} : Affine{1, t, 0, 1, 0, 0};
}

// The numbers' second, else `fallback` (translate's ty, scale's sy).
float second(const std::vector<float> &v, float fallback)
{
    return v.size() >= 2 ? v[1] : fallback;
}

// rotate(a) or about (cx, cy): translate(cx cy) rotate(a) translate(−cx −cy).
Affine rotateOf(const std::vector<float> &v)
{
    const float c = std::cos(radians(v[0])), s = std::sin(radians(v[0]));
    const Affine r{c, s, -s, c, 0, 0};
    if (v.size() == 1)
        return r;
    return Affine{1, 0, 0, 1, -v[1], -v[2]}.then(r).then(Affine{1, 0, 0, 1, v[1], v[2]});
}

struct TransformFunction {
    std::string_view name;
    std::size_t fewest;
    std::size_t most;
    std::size_t not_; // a count between them it does not take (rotate's 2), else 0
    Affine (*make)(const std::vector<float> &);
};

constexpr std::array kTransforms{
        TransformFunction{"matrix", 6, 6, 0,
                          [](const std::vector<float> &v) { return Affine{v[0], v[1], v[2], v[3], v[4], v[5]}; }},
        TransformFunction{"translate", 1, 2, 0,
                          [](const std::vector<float> &v) { return Affine{1, 0, 0, 1, v[0], second(v, 0)}; }},
        TransformFunction{"scale", 1, 2, 0,
                          [](const std::vector<float> &v) { return Affine{v[0], 0, 0, second(v, v[0]), 0, 0}; }},
        TransformFunction{"skewX", 1, 1, 0, [](const std::vector<float> &v) { return skew(v[0], true); }},
        TransformFunction{"skewY", 1, 1, 0, [](const std::vector<float> &v) { return skew(v[0], false); }},
        TransformFunction{"rotate", 1, 3, 2, rotateOf},
};

// One transform function with its numbers; nullopt for a wrong count or name.
std::optional<Affine> transformFunction(std::string_view name, const std::vector<float> &v)
{
    for (const TransformFunction &f : kTransforms)
        if (f.name == name && v.size() >= f.fewest && v.size() <= f.most && v.size() != f.not_)
            return f.make(v);
    return std::nullopt;
}

// Every number of `text`; nullopt when something else is there.
std::optional<std::vector<float>> numbersOf(std::string_view text)
{
    Numbers n(text);
    std::vector<float> values;
    while (!n.atEnd()) {
        const std::optional<float> v = n.number();
        if (!v)
            return std::nullopt;
        values.push_back(*v);
    }
    return values;
}

// The function "name(numbers)" at `i` of a transform list, `i` moved past it.
std::optional<Affine> nextFunction(std::string_view text, std::size_t &i)
{
    const std::size_t open = text.find('(', i), close = text.find(')', i);
    if (open == std::string_view::npos || close == std::string_view::npos || close < open)
        return std::nullopt;
    const std::optional<std::vector<float>> values = numbersOf(text.substr(open + 1, close - open - 1));
    const std::string_view name = trimmed(text.substr(i, open - i));
    i = close + 1;
    return values ? transformFunction(name, *values) : std::nullopt;
}

// A transform list ("translate(10 20) rotate(45)"): applied right to left to the points (the last
// function first); nullopt when any part is not read.
std::optional<Affine> parseTransform(std::string_view text)
{
    Affine total;
    for (std::size_t i = text.find_first_not_of(", \t\n\r\f"); i < text.size();
         i = text.find_first_not_of(", \t\n\r\f", i)) {
        const std::optional<Affine> f = nextFunction(text, i);
        if (!f)
            return std::nullopt;
        total = f->then(total); // (the later function applies first)
    }
    return total;
}

// --- the document ----------------------------------------------------------------------------------

struct Paint {
    bool on = false;
    Color colour;
};

// What a shape inherits from the elements around it.
struct State {
    Paint fill{true, black()}; // SVG's initial fill
    Paint stroke;
    float opacity = 1;
    float fillOpacity = 1;
    float strokeOpacity = 1;
    FillRule fillRule = FillRule::NonZero; // SVG's initial fill-rule
    StrokeStyle style;
    Affine transform;
};

// Elements whose content is never drawn and which change nothing by being there.
bool isInert(std::string_view name)
{
    return name == "title" || name == "desc" || name == "metadata" || name == "defs";
}

float number(std::string_view text, float fallback)
{
    Numbers n(text);
    return n.number().value_or(fallback);
}

} // namespace

// The document's reader (SvgDocument's friend): the tags in order, what each inherits, the
// subset's checks.
namespace {

// An <img>'s size of the document: width and height, one of them and the viewBox's ratio, the
// viewBox's size, else 300 × 150.
Size documentSize(std::optional<float> w, std::optional<float> h, std::optional<Rect> viewBox)
{
    if (!w && !h)
        return viewBox ? viewBox->size : Size{300, 150};
    // One side given: the other from the viewBox's ratio (else the default's own side).
    if (!viewBox)
        return {w.value_or(300), h.value_or(150)};
    const float ratio = viewBox->width() / viewBox->height();
    const float width = w ? *w : *h * ratio;
    return {width, h ? *h : width / ratio};
}

} // namespace

class SvgDocumentReader {
public:
    explicit SvgDocumentReader(SvgDocument &doc) : m_doc(doc) { }

    void reject(std::string_view why)
    {
        if (m_doc.m_unsupported.empty())
            m_doc.m_unsupported = std::string(why);
    }

    // A fill's or a stroke's paint.
    void applyPaint(std::string_view v, Paint &p)
    {
        if (v == "none" || v == "transparent") {
            p.on = false;
        } else if (v.starts_with("url(")) {
            reject("paint server");
        } else if (const std::optional<Color> c = parseColour(v)) {
            p = {true, *c};
        } else {
            reject("unknown colour");
        }
    }

    // The stroke's width and shape (another key: nothing).
    static void applyStroke(std::string_view key, std::string_view v, StrokeStyle &st)
    {
        if (key == "stroke-width")
            st.width = std::max(0.0f, number(v, st.width));
        else if (key == "stroke-linecap")
            st.cap = v == "round" ? LineCap::Round : v == "square" ? LineCap::Square : LineCap::Butt;
        else if (key == "stroke-linejoin")
            st.join = v == "round" ? LineJoin::Round : v == "bevel" ? LineJoin::Bevel : LineJoin::Miter;
        else if (key == "stroke-miterlimit")
            st.miterLimit = std::max(1.0f, number(v, st.miterLimit));
    }

    // An opacity multiplied in (another key: nothing).
    static void applyOpacity(std::string_view key, std::string_view v, State &s)
    {
        float *o = key == "opacity"          ? &s.opacity
                   : key == "fill-opacity"   ? &s.fillOpacity
                   : key == "stroke-opacity" ? &s.strokeOpacity
                                             : nullptr;
        if (o)
            *o *= std::clamp(number(v, 1), 0.0f, 1.0f);
    }

    // A dash pattern (an odd list repeated, as SVG says) and where it starts.
    void applyDashes(std::string_view key, std::string_view v, StrokeStyle &st)
    {
        if (key == "stroke-dashoffset")
            st.dashOffset = number(v, 0);
        if (key != "stroke-dasharray")
            return;
        const std::optional<std::vector<float>> d = v == "none" ? std::vector<float>() : numbersOf(v);
        if (!d || std::any_of(d->begin(), d->end(), [](float x) { return x < 0; })) {
            reject(key);
            return;
        }
        st.dashes = *d;
        if (d->size() % 2 == 1)
            st.dashes.insert(st.dashes.end(), d->begin(), d->end());
    }

    // nonzero or evenodd; any other value is beyond the subset (never a wrong picture).
    void applyFillRule(std::string_view v, FillRule &rule)
    {
        if (v == "nonzero")
            rule = FillRule::NonZero;
        else if (v == "evenodd")
            rule = FillRule::EvenOdd;
        else
            reject("fill-rule");
    }

    // Values beyond the subset: filters, masks and clips (unless none), what hides an element.
    void checkBeyond(std::string_view key, std::string_view v)
    {
        static constexpr std::pair<std::string_view, std::string_view> kBeyond[] = {
                {"filter", ""},           {"mask", ""},
                {"clip-path", ""},        {"display", "none"},
                {"visibility", "hidden"}, {"visibility", "collapse"},
        };
        for (const auto &[k, value] : kBeyond)
            if (k == key && (value.empty() ? v != "none" : v == value))
                reject(key);
    }

    // One presentation property (as an attribute or in style="…").
    void apply(std::string_view key, std::string_view value, State &s)
    {
        const std::string_view v = trimmed(value);
        if (key == "fill" || key == "stroke")
            applyPaint(v, key == "fill" ? s.fill : s.stroke);
        if (key == "fill-rule")
            applyFillRule(v, s.fillRule);
        applyOpacity(key, v, s);
        applyStroke(key, v, s.style);
        applyDashes(key, v, s.style);
        checkBeyond(key, v);
    }

    // Scripts and references outside the document (a link's own href is no resource: allowed).
    void check(const Tag &tag, const Attribute &a)
    {
        const bool reference = a.name == "href" || a.name == "xlink:href";
        if (a.name.starts_with("on") || lowered(a.value).find("javascript:") != std::string::npos)
            reject("script");
        else if ((reference && !a.value.starts_with('#') && tag.name != "a")
                 || (a.value.find("url(") != std::string::npos && a.value.find("url(#") == std::string::npos))
            reject("external reference");
    }

    void applyTransform(std::string_view text, State &s)
    {
        if (const std::optional<Affine> t = parseTransform(text))
            s.transform = t->then(s.transform);
        else
            reject("transform");
    }

    // The element's presentation, its style="…" after its attributes; scripts and references.
    void applyTag(const Tag &tag, State &s)
    {
        for (const Attribute &a : tag.attributes) {
            check(tag, a);
            if (a.name == "transform")
                applyTransform(a.value, s);
            else if (a.name != "style")
                apply(a.name, a.value, s);
        }
        if (const std::string *style = tag.value("style"))
            applyStyle(*style, s);
    }

    void applyStyle(std::string_view style, State &s)
    {
        std::size_t i = 0;
        while (i < style.size()) {
            const std::size_t end = std::min(style.find(';', i), style.size());
            const std::string_view decl = style.substr(i, end - i);
            const std::size_t colon = decl.find(':');
            if (colon != std::string_view::npos)
                apply(trimmed(decl.substr(0, colon)), decl.substr(colon + 1), s);
            i = end + 1;
        }
    }

    void root(const Tag &tag)
    {
        const std::string *text = tag.value("viewBox");
        const std::optional<Rect> viewBox = text ? parseViewBox(*text) : std::nullopt; // (unreadable: none)
        m_doc.m_size = documentSize(length(tag.value("width")), length(tag.value("height")), viewBox);
        m_doc.m_viewBox = viewBox.value_or(Rect::fromXYWH(0, 0, m_doc.m_size.width, m_doc.m_size.height));
        if (const std::string *par = tag.value("preserveAspectRatio"))
            fit(*par);
    }

    // A length attribute in px (a unit-less number or "…px"); nullopt for none or another unit.
    static std::optional<float> length(const std::string *value)
    {
        if (!value)
            return std::nullopt;
        const std::string_view v = trimmed(*value);
        Numbers n(v);
        const std::optional<float> x = n.number();
        if (!x || *x < 0 || (!v.ends_with("px") && !n.atEnd()))
            return std::nullopt;
        return x;
    }

    void fit(std::string_view text)
    {
        SvgDocument::Fit f;
        const std::string_view t = trimmed(text);
        f.none = t.starts_with("none");
        f.slice = t.find("slice") != std::string_view::npos;
        const auto align = [&](std::string_view axis) {
            const std::size_t at = t.find(axis);
            if (at == std::string_view::npos)
                return 0.5f;
            const std::string_view rest = t.substr(at + axis.size());
            return rest.starts_with("Min") ? 0.0f : rest.starts_with("Max") ? 1.0f : 0.5f;
        };
        f.alignX = align("x");
        f.alignY = align("Y");
        m_doc.m_fit = f;
    }

    void shape(const Tag &tag, const State &s)
    {
        SvgDocument::Shape out;
        const bool hasInside = shapePath(tag, out.path, m_commands);
        out.transform = s.transform;
        out.filled = hasInside && s.fill.on;
        out.fill = s.fill.colour.fadedBy(s.opacity * s.fillOpacity);
        out.fillRule = s.fillRule;
        out.stroked = s.stroke.on && s.style.width > 0;
        out.stroke = s.stroke.colour.fadedBy(s.opacity * s.strokeOpacity);
        out.style = s.style;
        if (!out.path.isEmpty() && (out.filled || out.stroked))
            m_doc.m_shapes.push_back(std::move(out));
    }

    void read(std::string_view svg)
    {
        for (const Tag &tag : readTags(svg)) {
            if (tag.closing)
                close();
            else if (m_skipped > 0)
                skip(tag);
            else
                element(tag);
            if (m_commands > SvgDocument::kMaxPathCommands) {
                reject("too many path commands"); // (a part of the picture would be a wrong one)
                break;
            }
        }
    }

    bool seenSvg() const { return m_seenSvg; }

private:
    void close()
    {
        if (m_skipped > 0)
            --m_skipped;
        else if (!m_stack.empty())
            m_stack.pop_back();
    }

    // Inside an element whose content is not drawn.
    void skip(const Tag &tag)
    {
        m_skipped += tag.selfClosing ? 0 : 1;
        if (tag.name == "script" || tag.name == "style" || tag.name == "foreignObject")
            reject(tag.name); // (even inside <defs>: they act from anywhere)
    }

    // The <svg> element: the document's root, or a nested one (not supported).
    void svgElement(const Tag &tag)
    {
        if (m_seenSvg) {
            reject("nested svg");
            return;
        }
        m_seenSvg = true;
        root(tag);
    }

    // <svg>, <g>, <a>: what they set goes to their children.
    void container(const Tag &tag, const State &s)
    {
        if (!tag.selfClosing)
            m_stack.push_back(s);
    }

    // An element neither a container nor a shape: beyond the subset unless inert.
    void other(std::string_view name)
    {
        if (!isInert(name))
            reject(name);
    }

    void element(const Tag &tag)
    {
        const std::string_view name = tag.name;
        if (name == "svg")
            svgElement(tag);
        if (!m_seenSvg)
            return;
        State s = m_stack.empty() ? State{} : m_stack.back();
        applyTag(tag, s);
        if (name == "svg" || name == "g" || name == "a") {
            container(tag, s);
            return;
        }
        if (isShape(name))
            shape(tag, s);
        else
            other(name);
        if (!tag.selfClosing)
            ++m_skipped; // (a shape's children — <title> — and everything inside the rest)
    }

    SvgDocument &m_doc;
    std::vector<State> m_stack;
    int m_skipped = 0; // depth inside an element whose content is not drawn
    std::size_t m_commands = 0;
    bool m_seenSvg = false;
};

namespace {

// The viewBox → box mapping of preserveAspectRatio.
Affine fitting(Rect viewBox, Rect box, const SvgDocument::Fit &fit)
{
    float sx = box.width() / viewBox.width(), sy = box.height() / viewBox.height();
    if (!fit.none)
        sx = sy = fit.slice ? std::max(sx, sy) : std::min(sx, sy);
    const float tx = box.left() + (box.width() - viewBox.width() * sx) * fit.alignX - viewBox.left() * sx;
    const float ty = box.top() + (box.height() - viewBox.height() * sy) * fit.alignY - viewBox.top() * sy;
    return Affine{sx, 0, 0, sy, tx, ty};
}

// The primitive's points through `t`, its bounds again, into `out` (unless it has none).
void addTransformed(std::vector<PathPrimitive> &out, PathPrimitive p, const Affine &t)
{
    if (p.points.empty())
        return;
    float l = 1e30f, tp = 1e30f, r = -1e30f, b = -1e30f;
    for (Point &pt : p.points) {
        pt = t.apply(pt);
        l = std::min(l, pt.x);
        tp = std::min(tp, pt.y);
        r = std::max(r, pt.x);
        b = std::max(b, pt.y);
    }
    p.bounds = Rect::fromLTRB(l, tp, r, b);
    out.push_back(std::move(p));
}

} // namespace

SvgDocument::Affine SvgDocument::Affine::then(const Affine &o) const
{
    return {o.a * a + o.c * b, o.b * a + o.d * b,       o.a * c + o.c * d,
            o.b * c + o.d * d, o.a * e + o.c * f + o.e, o.b * e + o.d * f + o.f};
}

float SvgDocument::Affine::maxScale() const
{
    return std::max(std::hypot(a, b), std::hypot(c, d));
}

std::shared_ptr<const SvgDocument> SvgDocument::parse(std::string_view svg)
{
    if (svg.size() > kMaxSvgBytes)
        return nullptr;
    auto doc = std::make_shared<SvgDocument>();
    SvgDocumentReader reader(*doc);
    reader.read(svg);
    if (!reader.seenSvg())
        return nullptr;
    return doc;
}

std::vector<PathPrimitive> SvgDocument::paint(Rect box) const
{
    std::vector<PathPrimitive> out;
    if (box.isEmpty() || m_viewBox.isEmpty())
        return out;
    const Affine toBox = fitting(m_viewBox, box, m_fit);
    const ContentMask mask{box};
    for (const Shape &s : m_shapes) {
        const Affine t = s.transform.then(toBox);
        const float tolerance = 0.2f / std::max(1e-3f, t.maxScale());
        const std::vector<FlatContour> contours = s.path.flatten({}, tolerance);
        if (s.filled) {
            PathBuilder b;
            fillContours(contours, b);
            PathPrimitive fill = std::move(b).build(s.fill, mask);
            fill.fillRule = s.fillRule;
            addTransformed(out, std::move(fill), t);
        }
        if (s.stroked) {
            PathBuilder b;
            strokeContours(contours, s.style, b, tolerance);
            addTransformed(out, std::move(b).build(s.stroke, mask), t);
        }
    }
    return out;
}

} // namespace brulion::atrament
