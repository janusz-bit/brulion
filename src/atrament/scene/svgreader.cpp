#include "scene/svgreader_p.h"

#include "scene/vectoricon.h"

#include <algorithm>
#include <utility>

namespace brulion::atrament::svg {

namespace {

// Digits at `i` (moved past them) as a whole number.
double digitsValue(std::string_view s, std::size_t &i)
{
    double value = 0;
    while (i < s.size() && isDigit(s[i]))
        value = value * 10 + (s[i++] - '0');
    return value;
}

// [.digits] at `i`: the fraction they make.
double fractionValue(std::string_view s, std::size_t &i)
{
    double value = 0;
    if (i >= s.size() || s[i] != '.')
        return value;
    ++i;
    for (double scale = 0.1; i < s.size() && isDigit(s[i]); scale /= 10)
        value += (s[i++] - '0') * scale;
    return value;
}

// [-|+] at `i`: -1 or 1.
double signAt(std::string_view s, std::size_t &i)
{
    const std::string_view c = s.substr(i, 1);
    i += c == "-" || c == "+" ? 1 : 0;
    return c == "-" ? -1 : 1;
}

// [e [sign] digits] at `i`: the power of ten it makes (its exponent bounded).
double exponentValue(std::string_view s, std::size_t &i)
{
    if (i >= s.size() || (s[i] != 'e' && s[i] != 'E'))
        return 1;
    ++i;
    const double sign = signAt(s, i);
    int exponent = 0;
    while (i < s.size() && isDigit(s[i]) && exponent < 400)
        exponent = exponent * 10 + (s[i++] - '0');
    return std::pow(10.0, sign * exponent);
}

} // namespace

double decimalValue(std::string_view s)
{
    std::size_t i = 0;
    const double sign = signAt(s, i);
    const double whole = digitsValue(s, i);
    const double value = whole + fractionValue(s, i);
    return sign * value * exponentValue(s, i);
}

namespace {

// The character of one of XML's five entities (its name between & and ;), else 0.
char entityChar(std::string_view name)
{
    static constexpr std::pair<std::string_view, char> kEntities[] = {
            {"amp", '&'}, {"lt", '<'}, {"gt", '>'}, {"quot", '"'}, {"apos", '\''}};
    for (const auto &[n, c] : kEntities)
        if (n == name)
            return c;
    return 0;
}

} // namespace

std::string decodeEntities(std::string_view s)
{
    std::string out;
    out.reserve(s.size());
    for (std::size_t i = 0; i < s.size(); ++i) {
        const std::size_t semi = s[i] == '&' ? s.find(';', i) : std::string_view::npos;
        const char c = semi == std::string_view::npos ? 0 : entityChar(s.substr(i + 1, semi - i - 1));
        out += c ? c : s[i];
        if (c)
            i = semi;
    }
    return out;
}

namespace {

// A comment, declaration or processing instruction at `lt`: where its end ("-->" or '>') is
// (npos: never); 0 when the tag there is none of them.
std::size_t markupEnd(std::string_view s, std::size_t lt)
{
    if (s.substr(lt, 4) == "<!--")
        return s.find("-->", lt + 4);
    const std::string_view kind = s.substr(lt + 1, 1);
    return kind == "?" || kind == "!" ? s.find('>', lt) : 0;
}

void skipSpaces(std::string_view s, std::size_t &j)
{
    while (j < s.size() && isSpace(s[j]))
        ++j;
}

// A name at `j` (moved past it): up to a space, '=', '>', '/' or the end.
std::string_view nameAt(std::string_view s, std::size_t &j)
{
    const std::size_t start = j;
    j = std::min(s.find_first_of(" \t\n\r\f=>/", j), s.size());
    return s.substr(start, j - start);
}

// A quoted value ("…" or '…') at `j`, moved past it; nullopt when there is none.
std::optional<std::string_view> quotedAt(std::string_view s, std::size_t &j)
{
    const char quote = j < s.size() ? s[j] : '\0';
    if (quote != '"' && quote != '\'')
        return std::nullopt;
    const std::size_t end = s.find(quote, j + 1);
    if (end == std::string_view::npos)
        return std::nullopt;
    const std::string_view value = s.substr(j + 1, end - j - 1);
    j = end + 1;
    return value;
}

// One name="value" (or 'value') at `j`, moved past it; false when it is not one (not the subset).
bool readAttribute(std::string_view s, std::size_t &j, Tag &tag)
{
    const std::string_view key = nameAt(s, j);
    skipSpaces(s, j);
    if (key.empty() || s.substr(j, 1) != "=")
        return false;
    ++j;
    skipSpaces(s, j);
    const std::optional<std::string_view> value = quotedAt(s, j);
    if (value)
        tag.attributes.push_back({key, decodeEntities(*value)});
    return value.has_value();
}

// The tag's end (">" or "/>") at `j`: true, `j` past it.
bool tagEnd(std::string_view s, std::size_t &j, Tag &tag)
{
    const std::size_t length = s.substr(j, 1) == ">" ? 1 : s.substr(j, 2) == "/>" ? 2 : 0;
    tag.selfClosing = length == 2;
    j += length;
    return length > 0;
}

// The element tag at `lt`; nullopt when malformed. `next`: past it.
std::optional<Tag> readTag(std::string_view s, std::size_t lt, std::size_t &next)
{
    Tag tag;
    std::size_t j = lt + 1;
    if (j < s.size() && s[j] == '/') {
        tag.closing = true;
        ++j;
    }
    tag.name = nameAt(s, j);
    if (tag.name.empty())
        return std::nullopt;
    for (skipSpaces(s, j); j < s.size(); skipSpaces(s, j)) {
        if (tagEnd(s, j, tag)) {
            next = j;
            return tag;
        }
        if (!readAttribute(s, j, tag))
            return std::nullopt;
    }
    return std::nullopt; // (not ended)
}

} // namespace

std::vector<Tag> readTags(std::string_view s)
{
    std::vector<Tag> tags;
    std::size_t i = 0;
    while (i < s.size()) {
        const std::size_t lt = s.find('<', i);
        if (lt == std::string_view::npos)
            break;
        if (const std::size_t end = markupEnd(s, lt); end != 0) {
            if (end == std::string_view::npos)
                break;
            i = end;
            continue;
        }
        std::optional<Tag> tag = readTag(s, lt, i);
        if (!tag)
            break;
        tags.push_back(std::move(*tag));
    }
    return tags;
}

float attribute(const Tag &tag, std::string_view key, float fallback)
{
    const std::string *v = tag.value(key);
    if (!v)
        return fallback;
    Numbers n(*v);
    return n.number().value_or(fallback);
}

std::vector<Point> pointList(const std::string &text)
{
    std::vector<Point> points;
    Numbers n(text);
    while (!n.atEnd()) {
        const std::optional<float> x = n.number();
        const std::optional<float> y = x ? n.number() : std::nullopt;
        if (!y)
            break;
        points.push_back({*x, *y});
    }
    return points;
}

bool isShape(std::string_view name)
{
    return name == "path" || name == "rect" || name == "circle" || name == "ellipse" || name == "line"
           || name == "polyline" || name == "polygon";
}

namespace {

void rectPath(const Tag &tag, VectorPath &path)
{
    const float w = attribute(tag, "width"), h = attribute(tag, "height");
    float rx = attribute(tag, "rx", -1), ry = attribute(tag, "ry", -1);
    if (rx < 0)
        rx = ry;
    if (ry < 0)
        ry = rx;
    path.addRect(Rect::fromXYWH(attribute(tag, "x"), attribute(tag, "y"), w, h), std::max(0.0f, rx),
                 std::max(0.0f, ry));
}

// The points as lines; how many there are.
std::size_t polyPath(const Tag &tag, VectorPath &path)
{
    const std::string *pts = tag.value("points");
    if (!pts)
        return 0;
    const std::vector<Point> points = pointList(*pts);
    for (std::size_t i = 0; i < points.size(); ++i) {
        if (i == 0)
            path.moveTo(points[i]);
        else
            path.lineTo(points[i]);
    }
    if (tag.name == "polygon" && !points.empty())
        path.close();
    return points.size();
}

} // namespace

bool shapePath(const Tag &tag, VectorPath &path, std::size_t &commands)
{
    const std::string_view name = tag.name;
    const std::string *d = name == "path" ? tag.value("d") : nullptr;
    if (d) {
        commands += d->size() / 2;
        (void)parseSvgPathData(*d, path);
    } else if (name == "rect") {
        rectPath(tag, path);
    } else if (name == "circle" || name == "ellipse") {
        const float r = attribute(tag, "r");
        const bool circle = name == "circle";
        path.addEllipse({attribute(tag, "cx"), attribute(tag, "cy")}, circle ? r : attribute(tag, "rx"),
                        circle ? r : attribute(tag, "ry"));
    } else if (name == "line") {
        path.moveTo({attribute(tag, "x1"), attribute(tag, "y1")});
        path.lineTo({attribute(tag, "x2"), attribute(tag, "y2")});
        return false; // a line has no inside
    } else {
        commands += polyPath(tag, path); // polyline, polygon
    }
    return true;
}

std::optional<Rect> parseViewBox(std::string_view text)
{
    Numbers numbers(text);
    const auto x = numbers.number(), y = x ? numbers.number() : std::nullopt;
    const auto w = y ? numbers.number() : std::nullopt, h = w ? numbers.number() : std::nullopt;
    if (!h || *w <= 0 || *h <= 0)
        return std::nullopt;
    return Rect::fromXYWH(*x, *y, *w, *h);
}

Rect viewBoxOf(const Tag &svg, float fallbackSide)
{
    if (const std::string *vb = svg.value("viewBox"))
        if (const std::optional<Rect> box = parseViewBox(*vb))
            return *box;
    const float w = attribute(svg, "width", fallbackSide);
    const float h = attribute(svg, "height", fallbackSide);
    return Rect::fromXYWH(0, 0, w > 0 ? w : fallbackSide, h > 0 ? h : fallbackSide);
}

} // namespace brulion::atrament::svg
