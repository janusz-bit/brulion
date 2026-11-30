#include "scene/svgreader_p.h"

#include "scene/vectoricon.h"

#include <algorithm>

namespace brulion::atrament::svg {

double decimalValue(std::string_view s)
{
    std::size_t i = 0;
    double sign = 1;
    if (i < s.size() && (s[i] == '-' || s[i] == '+'))
        sign = s[i++] == '-' ? -1 : 1;
    double value = 0;
    while (i < s.size() && s[i] >= '0' && s[i] <= '9')
        value = value * 10 + (s[i++] - '0');
    if (i < s.size() && s[i] == '.') {
        ++i;
        double scale = 0.1;
        while (i < s.size() && s[i] >= '0' && s[i] <= '9') {
            value += (s[i++] - '0') * scale;
            scale /= 10;
        }
    }
    if (i < s.size() && (s[i] == 'e' || s[i] == 'E')) {
        ++i;
        int expSign = 1;
        if (i < s.size() && (s[i] == '-' || s[i] == '+'))
            expSign = s[i++] == '-' ? -1 : 1;
        int exponent = 0;
        while (i < s.size() && s[i] >= '0' && s[i] <= '9' && exponent < 400)
            exponent = exponent * 10 + (s[i++] - '0');
        value *= std::pow(10.0, expSign * exponent);
    }
    return sign * value;
}

std::string decodeEntities(std::string_view s)
{
    std::string out;
    out.reserve(s.size());
    for (std::size_t i = 0; i < s.size(); ++i) {
        if (s[i] != '&') {
            out += s[i];
            continue;
        }
        const std::size_t semi = s.find(';', i);
        const std::string_view e = semi == std::string_view::npos ? std::string_view() : s.substr(i + 1, semi - i - 1);
        const char c = e == "amp"    ? '&'
                       : e == "lt"   ? '<'
                       : e == "gt"   ? '>'
                       : e == "quot" ? '"'
                       : e == "apos" ? '\''
                                     : 0;
        if (c) {
            out += c;
            i = semi;
        } else {
            out += '&';
        }
    }
    return out;
}

std::vector<Tag> readTags(std::string_view s)
{
    std::vector<Tag> tags;
    std::size_t i = 0;
    while (i < s.size()) {
        const std::size_t lt = s.find('<', i);
        if (lt == std::string_view::npos)
            break;
        if (s.substr(lt, 4) == "<!--") {
            const std::size_t end = s.find("-->", lt + 4);
            if (end == std::string_view::npos)
                break;
            i = end + 3;
            continue;
        }
        if (lt + 1 < s.size() && (s[lt + 1] == '?' || s[lt + 1] == '!')) {
            const std::size_t end = s.find('>', lt + 2);
            if (end == std::string_view::npos)
                break;
            i = end + 1;
            continue;
        }
        Tag tag;
        std::size_t j = lt + 1;
        if (j < s.size() && s[j] == '/') {
            tag.closing = true;
            ++j;
        }
        const std::size_t nameStart = j;
        while (j < s.size() && !isSpace(s[j]) && s[j] != '>' && s[j] != '/')
            ++j;
        tag.name = s.substr(nameStart, j - nameStart);
        if (tag.name.empty())
            break;
        bool ended = false;
        while (j < s.size()) {
            while (j < s.size() && isSpace(s[j]))
                ++j;
            if (j >= s.size())
                break;
            if (s[j] == '>') {
                ++j;
                ended = true;
                break;
            }
            if (s[j] == '/' && j + 1 < s.size() && s[j + 1] == '>') {
                tag.selfClosing = true;
                j += 2;
                ended = true;
                break;
            }
            const std::size_t keyStart = j;
            while (j < s.size() && !isSpace(s[j]) && s[j] != '=' && s[j] != '>' && s[j] != '/')
                ++j;
            const std::string_view key = s.substr(keyStart, j - keyStart);
            while (j < s.size() && isSpace(s[j]))
                ++j;
            if (key.empty() || j >= s.size() || s[j] != '=')
                return tags; // an attribute without a value: not the subset
            ++j;
            while (j < s.size() && isSpace(s[j]))
                ++j;
            if (j >= s.size() || (s[j] != '"' && s[j] != '\''))
                return tags;
            const char quote = s[j];
            const std::size_t valueEnd = s.find(quote, j + 1);
            if (valueEnd == std::string_view::npos)
                return tags;
            tag.attributes.push_back({key, decodeEntities(s.substr(j + 1, valueEnd - j - 1))});
            j = valueEnd + 1;
        }
        if (!ended)
            break;
        tags.push_back(std::move(tag));
        i = j;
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

std::vector<Point> pointList(const std::string &text, std::size_t most)
{
    std::vector<Point> points;
    Numbers n(text);
    while (!n.atEnd() && points.size() < most) {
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

bool shapePath(const Tag &tag, VectorPath &path, std::size_t &commands)
{
    const std::string_view name = tag.name;
    if (name == "path") {
        if (const std::string *d = tag.value("d")) {
            commands += d->size() / 2;
            (void)parseSvgPathData(*d, path);
        }
    } else if (name == "rect") {
        const float w = attribute(tag, "width"), h = attribute(tag, "height");
        float rx = attribute(tag, "rx", -1), ry = attribute(tag, "ry", -1);
        if (rx < 0)
            rx = ry;
        if (ry < 0)
            ry = rx;
        path.addRect(Rect::fromXYWH(attribute(tag, "x"), attribute(tag, "y"), w, h), std::max(0.0f, rx),
                     std::max(0.0f, ry));
    } else if (name == "circle") {
        const float r = attribute(tag, "r");
        path.addEllipse({attribute(tag, "cx"), attribute(tag, "cy")}, r, r);
    } else if (name == "ellipse") {
        path.addEllipse({attribute(tag, "cx"), attribute(tag, "cy")}, attribute(tag, "rx"), attribute(tag, "ry"));
    } else if (name == "line") {
        path.moveTo({attribute(tag, "x1"), attribute(tag, "y1")});
        path.lineTo({attribute(tag, "x2"), attribute(tag, "y2")});
        return false;                                          // a line has no inside
    } else if (const std::string *pts = tag.value("points")) { // polyline, polygon
        const std::vector<Point> points = pointList(*pts, VectorIcon::kMaxPathCommands);
        for (std::size_t i = 0; i < points.size(); ++i) {
            if (i == 0)
                path.moveTo(points[i]);
            else
                path.lineTo(points[i]);
        }
        if (name == "polygon" && !points.empty())
            path.close();
    }
    return true;
}

Rect viewBoxOf(const Tag &svg, float fallbackSide)
{
    const float w = attribute(svg, "width", fallbackSide);
    const float h = attribute(svg, "height", fallbackSide);
    Rect box = Rect::fromXYWH(0, 0, w > 0 ? w : fallbackSide, h > 0 ? h : fallbackSide);
    if (const std::string *vb = svg.value("viewBox")) {
        Numbers numbers(*vb);
        const auto x = numbers.number(), y = x ? numbers.number() : std::nullopt;
        const auto vw = y ? numbers.number() : std::nullopt, vh = vw ? numbers.number() : std::nullopt;
        if (vh && *vw > 0 && *vh > 0)
            box = Rect::fromXYWH(*x, *y, *vw, *vh);
    }
    return box;
}

} // namespace brulion::atrament::svg
