#include "colors.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <string_view>

namespace brulion::util {

namespace {

struct Named {
    std::string_view name;
    std::uint32_t argb;
};

// SVG's colour names (as QColor knows them), sorted for a binary search.
constexpr std::array<Named, 148> kNames{{
        {"aliceblue", 0xfff0f8ff},
        {"antiquewhite", 0xfffaebd7},
        {"aqua", 0xff00ffff},
        {"aquamarine", 0xff7fffd4},
        {"azure", 0xfff0ffff},
        {"beige", 0xfff5f5dc},
        {"bisque", 0xffffe4c4},
        {"black", 0xff000000},
        {"blanchedalmond", 0xffffebcd},
        {"blue", 0xff0000ff},
        {"blueviolet", 0xff8a2be2},
        {"brown", 0xffa52a2a},
        {"burlywood", 0xffdeb887},
        {"cadetblue", 0xff5f9ea0},
        {"chartreuse", 0xff7fff00},
        {"chocolate", 0xffd2691e},
        {"coral", 0xffff7f50},
        {"cornflowerblue", 0xff6495ed},
        {"cornsilk", 0xfffff8dc},
        {"crimson", 0xffdc143c},
        {"cyan", 0xff00ffff},
        {"darkblue", 0xff00008b},
        {"darkcyan", 0xff008b8b},
        {"darkgoldenrod", 0xffb8860b},
        {"darkgray", 0xffa9a9a9},
        {"darkgreen", 0xff006400},
        {"darkgrey", 0xffa9a9a9},
        {"darkkhaki", 0xffbdb76b},
        {"darkmagenta", 0xff8b008b},
        {"darkolivegreen", 0xff556b2f},
        {"darkorange", 0xffff8c00},
        {"darkorchid", 0xff9932cc},
        {"darkred", 0xff8b0000},
        {"darksalmon", 0xffe9967a},
        {"darkseagreen", 0xff8fbc8f},
        {"darkslateblue", 0xff483d8b},
        {"darkslategray", 0xff2f4f4f},
        {"darkslategrey", 0xff2f4f4f},
        {"darkturquoise", 0xff00ced1},
        {"darkviolet", 0xff9400d3},
        {"deeppink", 0xffff1493},
        {"deepskyblue", 0xff00bfff},
        {"dimgray", 0xff696969},
        {"dimgrey", 0xff696969},
        {"dodgerblue", 0xff1e90ff},
        {"firebrick", 0xffb22222},
        {"floralwhite", 0xfffffaf0},
        {"forestgreen", 0xff228b22},
        {"fuchsia", 0xffff00ff},
        {"gainsboro", 0xffdcdcdc},
        {"ghostwhite", 0xfff8f8ff},
        {"gold", 0xffffd700},
        {"goldenrod", 0xffdaa520},
        {"gray", 0xff808080},
        {"green", 0xff008000},
        {"greenyellow", 0xffadff2f},
        {"grey", 0xff808080},
        {"honeydew", 0xfff0fff0},
        {"hotpink", 0xffff69b4},
        {"indianred", 0xffcd5c5c},
        {"indigo", 0xff4b0082},
        {"ivory", 0xfffffff0},
        {"khaki", 0xfff0e68c},
        {"lavender", 0xffe6e6fa},
        {"lavenderblush", 0xfffff0f5},
        {"lawngreen", 0xff7cfc00},
        {"lemonchiffon", 0xfffffacd},
        {"lightblue", 0xffadd8e6},
        {"lightcoral", 0xfff08080},
        {"lightcyan", 0xffe0ffff},
        {"lightgoldenrodyellow", 0xfffafad2},
        {"lightgray", 0xffd3d3d3},
        {"lightgreen", 0xff90ee90},
        {"lightgrey", 0xffd3d3d3},
        {"lightpink", 0xffffb6c1},
        {"lightsalmon", 0xffffa07a},
        {"lightseagreen", 0xff20b2aa},
        {"lightskyblue", 0xff87cefa},
        {"lightslategray", 0xff778899},
        {"lightslategrey", 0xff778899},
        {"lightsteelblue", 0xffb0c4de},
        {"lightyellow", 0xffffffe0},
        {"lime", 0xff00ff00},
        {"limegreen", 0xff32cd32},
        {"linen", 0xfffaf0e6},
        {"magenta", 0xffff00ff},
        {"maroon", 0xff800000},
        {"mediumaquamarine", 0xff66cdaa},
        {"mediumblue", 0xff0000cd},
        {"mediumorchid", 0xffba55d3},
        {"mediumpurple", 0xff9370db},
        {"mediumseagreen", 0xff3cb371},
        {"mediumslateblue", 0xff7b68ee},
        {"mediumspringgreen", 0xff00fa9a},
        {"mediumturquoise", 0xff48d1cc},
        {"mediumvioletred", 0xffc71585},
        {"midnightblue", 0xff191970},
        {"mintcream", 0xfff5fffa},
        {"mistyrose", 0xffffe4e1},
        {"moccasin", 0xffffe4b5},
        {"navajowhite", 0xffffdead},
        {"navy", 0xff000080},
        {"oldlace", 0xfffdf5e6},
        {"olive", 0xff808000},
        {"olivedrab", 0xff6b8e23},
        {"orange", 0xffffa500},
        {"orangered", 0xffff4500},
        {"orchid", 0xffda70d6},
        {"palegoldenrod", 0xffeee8aa},
        {"palegreen", 0xff98fb98},
        {"paleturquoise", 0xffafeeee},
        {"palevioletred", 0xffdb7093},
        {"papayawhip", 0xffffefd5},
        {"peachpuff", 0xffffdab9},
        {"peru", 0xffcd853f},
        {"pink", 0xffffc0cb},
        {"plum", 0xffdda0dd},
        {"powderblue", 0xffb0e0e6},
        {"purple", 0xff800080},
        {"red", 0xffff0000},
        {"rosybrown", 0xffbc8f8f},
        {"royalblue", 0xff4169e1},
        {"saddlebrown", 0xff8b4513},
        {"salmon", 0xfffa8072},
        {"sandybrown", 0xfff4a460},
        {"seagreen", 0xff2e8b57},
        {"seashell", 0xfffff5ee},
        {"sienna", 0xffa0522d},
        {"silver", 0xffc0c0c0},
        {"skyblue", 0xff87ceeb},
        {"slateblue", 0xff6a5acd},
        {"slategray", 0xff708090},
        {"slategrey", 0xff708090},
        {"snow", 0xfffffafa},
        {"springgreen", 0xff00ff7f},
        {"steelblue", 0xff4682b4},
        {"tan", 0xffd2b48c},
        {"teal", 0xff008080},
        {"thistle", 0xffd8bfd8},
        {"tomato", 0xffff6347},
        {"transparent", 0x00000000},
        {"turquoise", 0xff40e0d0},
        {"violet", 0xffee82ee},
        {"wheat", 0xfff5deb3},
        {"white", 0xffffffff},
        {"whitesmoke", 0xfff5f5f5},
        {"yellow", 0xffffff00},
        {"yellowgreen", 0xff9acd32},
}};

// `n` hex digits of `s` from `at`; -1 when one is not a digit.
int hexValue(QStringView s, qsizetype at, int n)
{
    int v = 0;
    for (int i = 0; i < n; ++i) {
        const char16_t c = s[at + i].unicode();
        int d = -1;
        if (c >= u'0' && c <= u'9')
            d = c - u'0';
        else if (c >= u'a' && c <= u'f')
            d = c - u'a' + 10;
        else if (c >= u'A' && c <= u'F')
            d = c - u'A' + 10;
        if (d < 0)
            return -1;
        v = v * 16 + d;
    }
    return v;
}

std::optional<Rgba> fromHex(QStringView digits)
{
    // QColor's qt_get_hex_rgb: channels in 16 bits.
    int a = 65535, r = -1, g = -1, b = -1;
    switch (digits.size()) {
    case 12: r = hexValue(digits, 0, 4), g = hexValue(digits, 4, 4), b = hexValue(digits, 8, 4); break;
    case 9:
        r = hexValue(digits, 0, 3), g = hexValue(digits, 3, 3), b = hexValue(digits, 6, 3);
        if (r < 0 || g < 0 || b < 0)
            return std::nullopt;
        r = (r << 4) | (r >> 8), g = (g << 4) | (g >> 8), b = (b << 4) | (b >> 8);
        break;
    case 8:
        a = hexValue(digits, 0, 2), r = hexValue(digits, 2, 2), g = hexValue(digits, 4, 2), b = hexValue(digits, 6, 2);
        if (a < 0 || r < 0 || g < 0 || b < 0)
            return std::nullopt;
        a *= 0x101, r *= 0x101, g *= 0x101, b *= 0x101;
        break;
    case 6:
        r = hexValue(digits, 0, 2), g = hexValue(digits, 2, 2), b = hexValue(digits, 4, 2);
        if (r < 0 || g < 0 || b < 0)
            return std::nullopt;
        r *= 0x101, g *= 0x101, b *= 0x101;
        break;
    case 3:
        r = hexValue(digits, 0, 1), g = hexValue(digits, 1, 1), b = hexValue(digits, 2, 1);
        if (r < 0 || g < 0 || b < 0)
            return std::nullopt;
        r *= 0x1111, g *= 0x1111, b *= 0x1111;
        break;
    default: return std::nullopt;
    }
    if (r < 0 || g < 0 || b < 0)
        return std::nullopt;
    return Rgba{r / 65535.0, g / 65535.0, b / 65535.0, a / 65535.0};
}

std::optional<Rgba> fromName(QStringView text)
{
    // QColor: spaces and tabs left out, either case; Latin-1 names only.
    std::string name;
    for (const QChar c : text) {
        const char16_t u = c.unicode();
        if (u == u' ' || u == u'\t')
            continue;
        if (u > 0x7f)
            return std::nullopt;
        name.push_back(char(u >= u'A' && u <= u'Z' ? u - u'A' + u'a' : u));
    }
    const auto it = std::lower_bound(kNames.begin(), kNames.end(), std::string_view(name),
                                     [](const Named &n, std::string_view key) { return n.name < key; });
    if (it == kNames.end() || it->name != name)
        return std::nullopt;
    const std::uint32_t v = it->argb;
    return Rgba{((v >> 16) & 0xff) / 255.0, ((v >> 8) & 0xff) / 255.0, (v & 0xff) / 255.0, ((v >> 24) & 0xff) / 255.0};
}

int to8(double channel)
{
    return int(std::lround(std::clamp(channel, 0.0, 1.0) * 255.0));
}

} // namespace

std::optional<Rgba> parseColor(QStringView text)
{
    if (text.isEmpty())
        return std::nullopt;
    if (text.front() == u'#')
        return fromHex(text.mid(1));
    return fromName(text);
}

QString colorHex(const Rgba &color)
{
    const int a = to8(color.a);
    const auto two = [](int v) { return QString::number(v, 16).rightJustified(2, u'0'); };
    QString out(1, u'#');
    if (a != 255)
        out += two(a);
    out += two(to8(color.r)) + two(to8(color.g)) + two(to8(color.b));
    return out;
}

} // namespace brulion::util
