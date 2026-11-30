#pragma once

// The SVG reading Atrament's vector pictures share (docs/ATRAMENT.md "Vector paths and icons"): a
// subset of XML (tags and their attributes, entities decoded; comments, declarations and text left
// out), SVG's numbers, and the basic shapes as vector paths. Internal to the scene module: icons
// (VectorIcon) and documents read through it.

#include "base/geometry.h"
#include "scene/vectorpath.h"

#include <cmath>
#include <cstddef>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace brulion::atrament::svg {

// The value of an SVG number the scanner checked ([sign] digits [. digits] [e [sign] digits]):
// std::from_chars for floating point is missing from the C++ libraries of Android's NDK and of
// Emscripten, and strtof follows the C locale's decimal point.
double decimalValue(std::string_view s);

inline bool isSpace(char c)
{
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f';
}

inline bool isDigit(char c)
{
    return c >= '0' && c <= '9';
}

// A cursor over path data or a list of numbers.
class Numbers {
public:
    explicit Numbers(std::string_view s) : m_s(s) { }

    void skipSeparators()
    {
        while (m_i < m_s.size() && (isSpace(m_s[m_i]) || m_s[m_i] == ','))
            ++m_i;
    }
    void skipSpaces()
    {
        while (m_i < m_s.size() && isSpace(m_s[m_i]))
            ++m_i;
    }
    bool atEnd()
    {
        skipSeparators();
        return m_i >= m_s.size();
    }
    // The next character without taking it ('\0' at the end).
    char peek()
    {
        skipSeparators();
        return m_i < m_s.size() ? m_s[m_i] : '\0';
    }
    char take() { return m_i < m_s.size() ? m_s[m_i++] : '\0'; }
    // Whether a number starts here.
    bool numberAhead()
    {
        const char c = peek();
        return isDigit(c) || c == '-' || c == '+' || c == '.';
    }
    // SVG's number: [sign] digits [. digits] [e [sign] digits], or [sign] . digits …
    std::optional<float> number()
    {
        skipSeparators();
        const std::size_t start = m_i;
        std::size_t i = m_i;
        if (i < m_s.size() && (m_s[i] == '-' || m_s[i] == '+'))
            ++i;
        const std::size_t digitsStart = i;
        while (i < m_s.size() && isDigit(m_s[i]))
            ++i;
        bool digits = i > digitsStart;
        if (i < m_s.size() && m_s[i] == '.') {
            ++i;
            const std::size_t fraction = i;
            while (i < m_s.size() && isDigit(m_s[i]))
                ++i;
            digits = digits || i > fraction;
        }
        if (!digits)
            return std::nullopt;
        if (i < m_s.size() && (m_s[i] == 'e' || m_s[i] == 'E')) {
            std::size_t j = i + 1;
            if (j < m_s.size() && (m_s[j] == '-' || m_s[j] == '+'))
                ++j;
            const std::size_t expDigits = j;
            while (j < m_s.size() && isDigit(m_s[j]))
                ++j;
            if (j > expDigits)
                i = j;
        }
        const float value = float(decimalValue(m_s.substr(start, i - start)));
        if (!std::isfinite(value))
            return std::nullopt;
        m_i = i;
        return value;
    }
    // An arc's flag: one character, '0' or '1', separators optional around it.
    std::optional<bool> flag()
    {
        skipSeparators();
        if (m_i < m_s.size() && (m_s[m_i] == '0' || m_s[m_i] == '1'))
            return m_s[m_i++] == '1';
        return std::nullopt;
    }

private:
    std::string_view m_s;
    std::size_t m_i = 0;
};

// --- the XML subset -----------------------------------------------------------------------------

struct Attribute {
    std::string_view name;
    std::string value; // entities &amp; &lt; &gt; &quot; &apos; decoded
};

struct Tag {
    std::string_view name;
    std::vector<Attribute> attributes;
    bool closing = false;     // </name>
    bool selfClosing = false; // <name … />
    const std::string *value(std::string_view key) const
    {
        for (const Attribute &a : attributes)
            if (a.name == key)
                return &a.value;
        return nullptr;
    }
};

std::string decodeEntities(std::string_view s);
// The tags of a document in order (comments, declarations, processing instructions and text left
// out); stops at the first malformed tag.
std::vector<Tag> readTags(std::string_view s);

// A number attribute (its first number), else `fallback`.
float attribute(const Tag &tag, std::string_view key, float fallback = 0);
// A list of points ("x,y x,y …"), up to the first that is not one.
std::vector<Point> pointList(const std::string &text);

// A basic shape (path, rect, circle, ellipse, line, polyline, polygon): whether `name` is one.
bool isShape(std::string_view name);
// The shape's outline into `path` (in its units); `commands` grows by the path data's size or the
// number of points.
// False for a line, which has no inside (never filled).
bool shapePath(const Tag &tag, VectorPath &path, std::size_t &commands);
// A viewBox ("x y width height", a positive size); nullopt when it is not one.
std::optional<Rect> parseViewBox(std::string_view text);
// The <svg> element's viewBox, else its width × height, else `fallbackSide` square.
Rect viewBoxOf(const Tag &svg, float fallbackSide);

} // namespace brulion::atrament::svg
