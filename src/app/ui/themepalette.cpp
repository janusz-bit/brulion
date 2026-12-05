#include "themepalette.h"

#include <QCollator>
#include <QLocale>
#include <QRegularExpression>
#include <QSet>

#include <algorithm>
#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::ui {

namespace {

constexpr Rgb hex(unsigned v)
{
    return {int((v >> 16) & 0xff), int((v >> 8) & 0xff), int(v & 0xff)};
}

constexpr Rgb kWhite = hex(0xffffff);

int hexDigit(QChar c)
{
    if (c >= u'0' && c <= u'9')
        return c.unicode() - u'0';
    if (c >= u'a' && c <= u'f')
        return c.unicode() - u'a' + 10;
    if (c >= u'A' && c <= u'F')
        return c.unicode() - u'A' + 10;
    return -1;
}

double linear(int channel)
{
    const double v = channel / 255.0;
    return v <= 0.03928 ? v / 12.92 : std::pow((v + 0.055) / 1.055, 2.4);
}

struct Hsl {
    double h = 0; // 0 … 1
    double s = 0;
    double l = 0;
};

Hsl toHsl(Rgb c)
{
    const double r = c.r / 255.0, g = c.g / 255.0, b = c.b / 255.0;
    const double mx = std::max({r, g, b}), mn = std::min({r, g, b});
    Hsl out;
    out.l = (mx + mn) / 2;
    const double d = mx - mn;
    if (d <= 0)
        return out;
    out.s = out.l > 0.5 ? d / (2 - mx - mn) : d / (mx + mn);
    if (mx == r)
        out.h = (g - b) / d + (g < b ? 6 : 0);
    else if (mx == g)
        out.h = (b - r) / d + 2;
    else
        out.h = (r - g) / d + 4;
    out.h /= 6;
    return out;
}

double hueChannel(double p, double q, double t)
{
    if (t < 0)
        t += 1;
    if (t > 1)
        t -= 1;
    if (t < 1.0 / 6)
        return p + (q - p) * 6 * t;
    if (t < 0.5)
        return q;
    if (t < 2.0 / 3)
        return p + (q - p) * (2.0 / 3 - t) * 6;
    return p;
}

int channel(double v)
{
    return std::clamp(int(std::lround(v * 255)), 0, 255);
}

Rgb fromHsl(const Hsl &c)
{
    const double l = std::clamp(c.l, 0.0, 1.0);
    if (c.s <= 0)
        return {channel(l), channel(l), channel(l)};
    const double q = l < 0.5 ? l * (1 + c.s) : l + c.s - l * c.s;
    const double p = 2 * l - q;
    return {channel(hueChannel(p, q, c.h + 1.0 / 3)), channel(hueChannel(p, q, c.h)),
            channel(hueChannel(p, q, c.h - 1.0 / 3))};
}

/// `c` with its HSL lightness moved by `delta`.
Rgb shifted(Rgb c, double delta)
{
    Hsl h = toHsl(c);
    h.l = std::clamp(h.l + delta, 0.0, 1.0);
    return fromHsl(h);
}

/// `start`, made darker (`darker`) or lighter step by step until `ok` holds (at the latest
/// black or white, which pass every check the callers make).
template<typename Ok>
Rgb adjustUntil(Rgb start, bool darker, Ok ok)
{
    if (ok(start))
        return start;
    Hsl h = toHsl(start);
    for (int i = 0; i < 200; ++i) {
        h.l = std::clamp(h.l + (darker ? -0.005 : 0.005), 0.0, 1.0);
        const Rgb c = fromHsl(h);
        if (ok(c))
            return c;
        if (h.l <= 0 || h.l >= 1)
            break;
    }
    return darker ? hex(0x000000) : kWhite;
}

/// The surfaces text must be readable on: the page, cards and dialogs, wells (as Theme.qml
/// promises; popups over cards, bgElevated2, carry fg), and the new look's panes (the rail, the
/// tree; the wells in the other looks).
QList<Rgb> textSurfaces(const Surface &s)
{
    QList<Rgb> out{s.bg, s.bgElevated, s.bgSunken};
    for (const Rgb &pane : {s.bgRail, s.bgPane}) {
        if (!out.contains(pane))
            out.append(pane);
    }
    return out;
}

} // namespace

std::optional<Rgb> parseColor(QStringView text)
{
    const QStringView t = text.trimmed();
    if (!t.startsWith(u'#') || (t.size() != 4 && t.size() != 7))
        return std::nullopt;
    int v[6] = {};
    for (qsizetype i = 1; i < t.size(); ++i) {
        v[i - 1] = hexDigit(t.at(i));
        if (v[i - 1] < 0)
            return std::nullopt;
    }
    if (t.size() == 4)
        return Rgb{v[0] * 17, v[1] * 17, v[2] * 17};
    return Rgb{v[0] * 16 + v[1], v[2] * 16 + v[3], v[4] * 16 + v[5]};
}

QString toHex(const Rgb &c)
{
    return u"#%1%2%3"_s.arg(c.r, 2, 16, QChar(u'0')).arg(c.g, 2, 16, QChar(u'0')).arg(c.b, 2, 16, QChar(u'0'));
}

QString toHexArgb(const Rgb &c, double alpha)
{
    const int a = std::clamp(int(std::lround(alpha * 255)), 0, 255);
    return u"#%1"_s.arg(a, 2, 16, QChar(u'0')) + toHex(c).mid(1);
}

double relativeLuminance(const Rgb &c)
{
    return 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
}

double contrast(const Rgb &a, const Rgb &b)
{
    const double la = relativeLuminance(a), lb = relativeLuminance(b);
    return (std::max(la, lb) + 0.05) / (std::min(la, lb) + 0.05);
}

Rgb over(const Rgb &fg, double alpha, const Rgb &bg)
{
    const auto mix = [alpha](int f, int b) {
        return std::clamp(int(std::lround(f * alpha + b * (1 - alpha))), 0, 255);
    };
    return {mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b)};
}

// ---- Surfaces -------------------------------------------------------------------------------

namespace {

/// A surface of its layers; the panes (bgRail, bgPane) are its wells (bgSunken).
Surface layers(Rgb bg, Rgb bgElevated, Rgb bgElevated2, Rgb bgSunken, Rgb border, Rgb borderSubtle, Rgb borderStrong,
              Rgb borderControl)
{
    return {bg, bgElevated, bgElevated2, bgSunken, border, borderSubtle, borderStrong, borderControl, bgSunken, bgSunken};
}

/// The surfaces of the looks before the new one (their panes are bgSunken).
Surface classicSurface(QStringView name, bool dark)
{
    if (dark) {
        if (name == u"slate") // the logo's deep blue-grey
            return layers(hex(0x1c2130), hex(0x232a3b), hex(0x2b3245), hex(0x171b28),
                    hex(0x343c51), hex(0x2b3245), hex(0x48526b), hex(0x6c7793));
        if (name == u"ink") // "Atrament": warm charcoal layered like graphite (the "Papier i atrament" look)
            return layers(hex(0x1e1d1a), hex(0x282723), hex(0x312f2b), hex(0x151412),
                    hex(0x33312c), hex(0x262521), hex(0x4a473f), hex(0x8a8477));
        if (name == u"black") // "Nocny", for OLED screens: true black, the side panes (bgSunken) and cards barely lifted
            return layers(hex(0x000000), hex(0x0d0f13), hex(0x1c2027), hex(0x08090b),
                    hex(0x262a32), hex(0x1a1d23), hex(0x3a404d), hex(0x6c7793));
        // "graphite", the default: three clearly different greys like a chat app's — the
        // side panes (bgSunken) darkest, the page above them, cards, menus and dialogs lighter
        // still; surfaces part by their shade, not by hairlines.
        return layers(hex(0x1e1f24), hex(0x27292f), hex(0x30323a), hex(0x16171b),
                hex(0x34363e), hex(0x2a2c33), hex(0x474a54), hex(0x6c7793));
    }
    if (name == u"white") // neutral white, grey wells
        return layers(hex(0xffffff), hex(0xffffff), hex(0xffffff), hex(0xf4f5f7),
                hex(0xe2e4e9), hex(0xeceef2), hex(0xc7cbd3), hex(0x828895));
    // "paper", the default
    return layers(hex(0xfbf7ee), hex(0xfffdf7), hex(0xfffefb), hex(0xf3eee2),
            hex(0xe4dccb), hex(0xece6d8), hex(0xcdc2ab), hex(0x928775));
}

} // namespace

QString newLookSurface(bool dark)
{
    return dark ? u"nocny2"_s : u"papier2"_s;
}

Surface surface(QStringView name, bool dark)
{
    // The new look (DESIGN.md "Nocny 2"): a true-black ground and five neutral layers above it —
    // Layer 0 the rail and status bar (bgRail), 1 the page tree and tabs (bgPane), 2 wells, fields'
    // tracks and code (bgSunken), 3 cards, menus and dialogs (bgElevated), 4 popups over them; the
    // light twin cool paper (never cream), the same roles. Panes part by shade, never by lines.
    if (dark && name == u"nocny2") {
        Surface s = layers(hex(0x000000), hex(0x1c1c20), hex(0x26262b), hex(0x141417), hex(0x26262b), hex(0x1c1c20),
                           hex(0x3a3a42), hex(0x7a7a84));
        s.bgRail = hex(0x08080a);
        s.bgPane = hex(0x0e0e11);
        return s;
    }
    if (!dark && name == u"papier2") {
        Surface s = layers(hex(0xfbfcfd), hex(0xffffff), hex(0xffffff), hex(0xf0f2f5), hex(0xd8dde4), hex(0xe3e7ec),
                           hex(0xc3c9d2), hex(0x7b828d));
        s.bgRail = hex(0xe9ecf0);
        s.bgPane = hex(0xf0f2f5);
        return s;
    }
    return classicSurface(name, dark);
}

QStringList surfaceNames(bool dark)
{
    return dark ? QStringList{u"graphite"_s, u"ink"_s, u"black"_s, u"slate"_s} : QStringList{u"paper"_s, u"white"_s};
}

// ---- Accent ---------------------------------------------------------------------------------

QStringList accentNames()
{
    return {u"coral"_s, u"red"_s, u"blue"_s, u"green"_s, u"teal"_s, u"violet"_s, u"graphite"_s};
}

Rgb accentBase(QStringView name, bool dark)
{
    if (name == u"coral")
        return dark ? hex(0xff7a66) : hex(0xc4422f);
    if (name == u"blue")
        return hex(0x3b7dd8);
    if (name == u"green")
        return hex(0x2e9a5a);
    if (name == u"teal")
        return hex(0x13958b);
    if (name == u"violet")
        return hex(0x8a5cd6);
    if (name == u"graphite")
        return hex(0x5f6675);
    return hex(0xe2574c);
}

Accent deriveAccent(const Rgb &base, bool dark, const Surface &s)
{
    const QList<Rgb> surfaces = textSurfaces(s);
    const auto passes = [](Rgb c, double ratio, const QList<Rgb> &on) {
        return std::ranges::all_of(on, [&](Rgb bg) { return contrast(c, bg) >= ratio; });
    };
    Accent a;
    // Marks: 3:1 on the surfaces (light surfaces: darker; dark ones: lighter).
    a.accent = adjustUntil(base, !dark, [&](Rgb c) { return passes(c, 3.0, surfaces); });
    // Text: 4.5:1 on the surfaces and on the accent's tint over each of them (badges, chips).
    QList<Rgb> tinted = surfaces;
    for (const Rgb &bg : surfaces)
        tinted.append(over(a.accent, accentBgAlpha(dark), bg));
    a.accentText = adjustUntil(a.accent, !dark, [&](Rgb c) { return passes(c, 4.5, tinted); });
    // Solid fills carry white text in both modes.
    a.accentSolid = adjustUntil(a.accent, true, [](Rgb c) { return contrast(kWhite, c) >= 4.5; });
    a.accentHover = shifted(a.accent, dark ? 0.05 : -0.05);
    a.onAccent = kWhite;
    return a;
}

Accent accent(QStringView name, QStringView custom, bool dark, const Surface &s, bool newLook)
{
    const bool coral = name != u"custom" && name != u"red" && !(accentNames().contains(name) && name != u"coral");
    const bool customValid = name == u"custom" && parseColor(custom).has_value();
    if (newLook && (coral || (name == u"custom" && !customValid))) {
        // The new look's coral, hand-picked (DESIGN.md "Night Coral"; tst_themepalette checks it on
        // every surface): night #ff7a66 — its own solid fill under dark ink (7.6:1), its text a step
        // lighter —; paper #b8461c, more orange than the margin red so it never reads as danger,
        // under white (5.3:1), its text #a63f19.
        if (dark)
            return {hex(0xff7a66), hex(0xff8a78), hex(0xff8a78), hex(0xff7a66), hex(0x1a0703)};
        return {hex(0xb8461c), hex(0xa63f19), hex(0xa63f19), hex(0xb8461c), kWhite};
    }
    if (name == u"custom") {
        if (const auto c = parseColor(custom))
            return deriveAccent(*c, dark, s);
    } else if (name == u"red") {
        // The margin red, hand-picked (passes every check on every surface: tst_themepalette).
        if (dark)
            return {hex(0xe2574c), hex(0xec6a5f), hex(0xef7a6f), hex(0xc4463a), kWhite};
        return {hex(0xe2574c), hex(0xd14b40), hex(0xad3e2c), hex(0xc4463a), kWhite};
    } else if (name != u"coral" && accentNames().contains(name)) {
        return deriveAccent(accentBase(name, dark), dark, s);
    }
    // Coral, the default ("Nocny"): #c4422f in light (its own solid fill under white text),
    // #ff7a66 in dark — bright enough that its solid fill is the accent itself, under dark ink.
    Accent a = deriveAccent(accentBase(u"coral", dark), dark, s);
    if (dark) {
        a.accentSolid = a.accent;
        a.onAccent = hex(0x2b0a05);
    }
    return a;
}

// ---- Text -----------------------------------------------------------------------------------

TextColors textColors(bool dark, QStringView surfaceName)
{
    // The new look: neutral ink, one job per colour — crimson overdue and destructive (far from
    // coral), amber reminders, violet tags (and agents), blue links, green done; due, scheduled and
    // recurring chips neutral (their icon tells them apart); a missing page's link muted ink.
    if (dark && surfaceName == u"nocny2")
        return {hex(0xededf0), hex(0xa9a9b1), hex(0x94949c), hex(0x86b7ff), hex(0xa9a9b1), hex(0xb9a2ff), hex(0xff6e88),
                hex(0xf2b33d), hex(0x7fd1a8), hex(0xa9a9b1), hex(0xa9a9b1), hex(0xf2b33d), hex(0xa9a9b1)};
    if (!dark && surfaceName == u"papier2")
        return {hex(0x1f2430), hex(0x4c5361), hex(0x5b616e), hex(0x2a5fc0), hex(0x4c5361), hex(0x6a4bd6), hex(0xc01f43),
                hex(0x8a5900), hex(0x1b7046), hex(0x4c5361), hex(0x4c5361), hex(0x8a5900), hex(0x4c5361)};
    // "ink": warm paper-white text and the design's warm hues (Papier i atrament).
    if (dark && surfaceName == u"ink")
        return {hex(0xede8de), hex(0xbdb6a8), hex(0xa19a8d), hex(0x93bceb), hex(0xb9a3d8), hex(0xc9a2f0), hex(0xf3877c),
                hex(0xf2b33d), hex(0x84d0a6), hex(0xb9d4ee), hex(0xc7b5e2), hex(0xf2b33d), hex(0x8fd3a6)};
    if (dark)
        return {hex(0xd3d8e2), hex(0xa9b0bf), hex(0x979eae), hex(0x8fb8ea), hex(0xb9a3d8), hex(0xc89bf0), hex(0xf48b80),
                hex(0xf2b33d), hex(0x7fd1a8), hex(0xb9d4ee), hex(0xc7b5e2), hex(0xf2b33d), hex(0x8fd3a6)};
    return {hex(0x1f2430), hex(0x535a6a), hex(0x5f6472), hex(0x2a62a6), hex(0x715798), hex(0x7a4bb0), hex(0xa8382d),
            hex(0x835500), hex(0x2a6e44), hex(0x2b5f8f), hex(0x6a4f93), hex(0x8a5900), hex(0x2a6e44)};
}

Roles roles(bool dark, QStringView surfaceName, const Accent &a, const TextColors &t)
{
    Roles r;
    r.tickEdit = a.accent;
    r.tickOverdue = t.dangerText;
    r.tickConflict = t.link;
    if (surfaceName == u"nocny2" || surfaceName == u"papier2") {
        r.tickReminder = dark ? hex(0xf2b33d) : hex(0x8a5900);
        // (The brand crimson as a mark; its text, dangerText, a step lighter on Layer 4.)
        r.tickOverdue = dark ? hex(0xff5d7a) : hex(0xc01f43);
        r.tickAgent = r.agent = dark ? hex(0xb9a2ff) : hex(0x6a4bd6);
        return r;
    }
    r.tickReminder = t.warningText;
    r.tickAgent = r.agent = t.tagFg;
    return r;
}

SyntaxColors syntaxColors(bool dark)
{
    // The palette's hues at code-reading lightness (none coral: the One Warm Light Rule), as code
    // themes colour them — violet keywords, cyan types, blue functions, green strings, amber numbers,
    // rose markup —, ≥ 4.5:1 on every surface of the mode's looks (Layer 0 to cards).
    if (dark)
        return {hex(0xc3a6ff), hex(0x6fd0dc), hex(0x86b7ff), hex(0x9bd8a9), hex(0xf2b33d), hex(0xff8ea1)};
    return {hex(0x6a3fd0), hex(0x09626e), hex(0x2556b0), hex(0x17653f), hex(0x7a4f00), hex(0xad2340)};
}

QVariantMap newLookTokens(bool dark)
{
    QVariantMap m;
    const auto put = [&m](const char *name, Rgb c, double alpha = 1) {
        m.insert(QString::fromLatin1(name), alpha >= 1 ? toHex(c) : toHexArgb(c, alpha));
    };
    if (dark) {
        const Rgb ink = hex(0xededf0), coral = hex(0xff7a66), crimson = hex(0xff5d7a), amber = hex(0xf2b33d);
        const Rgb violet = hex(0xb9a2ff), blue = hex(0x86b7ff), green = hex(0x7fd1a8), layer3 = hex(0x1c1c20);
        // Hover and pressed lift a row about a layer and two (ink over any layer), a selected row
        // about Layer 3 on the page.
        put("bgHover", ink, 0.07);
        put("bgPressed", ink, 0.12);
        put("bgSelected", ink, 0.10);
        put("bgInverse", ink);
        put("fgInverse", hex(0x000000));
        put("primary", ink);
        put("primaryHover", hex(0xffffff));
        put("primaryPressed", hex(0xd0d0d6));
        put("primaryFg", hex(0x000000));
        put("linkHover", hex(0xb3d0ff));
        put("tagBg", violet, 0.13);
        // Destructive: a crimson fill under dark ink (6.8:1), its tint under crimson text.
        put("danger", crimson);
        put("dangerHover", hex(0xff7a91));
        put("dangerFg", hex(0x1a0307));
        put("dangerBg", crimson, 0.16);
        put("warningBg", amber, 0.13);
        put("success", green);
        put("successBg", green, 0.14);
        put("info", blue);
        put("infoText", blue);
        put("infoBg", blue, 0.14);
        put("chipDueBg", layer3);
        put("chipOverdueBg", crimson, 0.16);
        put("chipScheduledBg", layer3);
        put("chipReminderBg", amber, 0.13);
        put("chipRecurrenceBg", layer3);
        put("chipDoneBg", layer3);
        put("chipDoneFg", hex(0x94949c));
        put("chipNeutralBg", layer3);
        put("selection", coral, 0.30);
        put("focusRing", hex(0x9fc3e6));
        put("diffAddBg", green, 0.13);
        put("diffAddStrong", green, 0.32);
        put("diffDelBg", crimson, 0.14);
        put("diffDelStrong", crimson, 0.36);
        put("scrollbar", ink, 0.22);
        put("switchThumb", ink);
        put("shadow", hex(0x000000), 0.6);
        return m;
    }
    const Rgb ink = hex(0x1f2430), coral = hex(0xb8461c), crimson = hex(0xc01f43), violet = hex(0x6a4bd6);
    const Rgb blue = hex(0x2a5fc0), green = hex(0x1b7046), layer3 = hex(0xe3e7ec);
    put("bgHover", ink, 0.05);
    put("bgPressed", ink, 0.09);
    put("bgSelected", ink, 0.07);
    put("bgInverse", ink);
    put("fgInverse", hex(0xfbfcfd));
    put("primary", ink);
    put("primaryHover", hex(0x2d3445));
    put("primaryPressed", hex(0x151923));
    put("primaryFg", hex(0xfbfcfd));
    put("linkHover", hex(0x1f4ea3));
    put("tagBg", violet, 0.10);
    // Destructive: crimson under white (6:1).
    put("danger", crimson);
    put("dangerHover", hex(0xa81a3a));
    put("dangerFg", kWhite);
    put("dangerBg", crimson, 0.10);
    put("success", green);
    put("successBg", green, 0.10);
    put("info", blue);
    put("infoText", blue);
    put("infoBg", blue, 0.12);
    put("chipDueBg", layer3);
    put("chipOverdueBg", crimson, 0.10);
    put("chipScheduledBg", layer3);
    put("chipRecurrenceBg", layer3);
    put("chipDoneBg", layer3);
    put("chipDoneFg", hex(0x5b616e));
    put("chipNeutralBg", layer3);
    put("selection", coral, 0.20);
    put("focusRing", hex(0x2f6fd0));
    put("diffAddBg", green, 0.13);
    put("diffAddStrong", green, 0.30);
    put("diffDelBg", crimson, 0.11);
    put("diffDelStrong", crimson, 0.28);
    put("shadow", ink, 0.16);
    return m;
}

Scrim modalScrim(bool dark, const Surface &s, const TextColors &t)
{
    if (dark)
        return {hex(0x080a10), 0.60};
    return {over(t.fg, 0.22, s.bg), 0.54};
}

QVariantMap paletteMap(bool dark, QStringView lightSurface, QStringView darkSurface, QStringView accentName,
                       QStringView customAccent, bool newLook)
{
    const QString look = newLook ? newLookSurface(dark) : (dark ? darkSurface : lightSurface).toString();
    const Surface s = surface(look, dark);
    const Accent a = accent(accentName, customAccent, dark, s, newLook);
    const TextColors t = textColors(dark, look);
    const Roles r = roles(dark, look, a, t);
    QVariantMap m;
    const auto put = [&m](const char *name, Rgb c) { m.insert(QString::fromLatin1(name), toHex(c)); };
    put("bg", s.bg);
    put("bgElevated", s.bgElevated);
    put("bgElevated2", s.bgElevated2);
    put("bgSunken", s.bgSunken);
    put("border", s.border);
    put("borderSubtle", s.borderSubtle);
    put("borderStrong", s.borderStrong);
    put("borderControl", s.borderControl);
    put("accent", a.accent);
    put("accentHover", a.accentHover);
    put("accentText", a.accentText);
    put("accentSolid", a.accentSolid);
    put("accentOn", a.onAccent);
    put("fg", t.fg);
    put("fgMuted", t.fgMuted);
    put("fgFaint", t.fgFaint);
    put("link", t.link);
    put("linkMissing", t.linkMissing);
    put("tagFg", t.tagFg);
    put("dangerText", t.dangerText);
    put("warningText", t.warningText);
    put("successText", t.successText);
    put("chipDueFg", t.chipDueFg);
    put("chipScheduledFg", t.chipScheduledFg);
    put("chipReminderFg", t.chipReminderFg);
    put("chipRecurrenceFg", t.chipRecurrenceFg);
    const Scrim scrim = modalScrim(dark, s, t);
    m.insert(u"scrimModal"_s, toHexArgb(scrim.color, scrim.alpha));
    put("bgRail", s.bgRail);
    put("bgPane", s.bgPane);
    put("marginTickReminder", r.tickReminder);
    put("marginTickOverdue", r.tickOverdue);
    put("marginTickAgent", r.tickAgent);
    put("marginTickConflict", r.tickConflict);
    put("marginTickEdit", r.tickEdit);
    put("agent", r.agent);
    m.insert(u"agentBg"_s, toHexArgb(r.agent, agentBgAlpha(dark)));
    const SyntaxColors syntax = syntaxColors(dark);
    put("syntaxKeyword", syntax.keyword);
    put("syntaxType", syntax.type);
    put("syntaxFunction", syntax.function);
    put("syntaxString", syntax.string);
    put("syntaxNumber", syntax.number);
    put("syntaxMeta", syntax.meta);
    return m;
}

// ---- Fonts ----------------------------------------------------------------------------------

QStringList filterFontFamilies(const QStringList &families)
{
    // Families without text: emoji, symbols, mathematics, dingbats, icon fonts — and the app's
    // own fallback fonts (BrulionEmoji, BrulionMath: emoji and symbols only).
    static const QRegularExpression noText(
            u"\\b(emoji|symbols?|math|dingbats?|wingdings\\d*|webdings|opensymbol)\\b|^brulion"_s,
            QRegularExpression::CaseInsensitiveOption);
    QStringList out;
    QSet<QString> seen;
    for (const QString &raw : families) {
        const QString f = raw.trimmed();
        if (f.isEmpty() || f.startsWith(u'.') || noText.match(f).hasMatch())
            continue;
        const QString key = f.toCaseFolded();
        if (seen.contains(key))
            continue;
        seen.insert(key);
        out.append(f);
    }
    QCollator collator{QLocale(QLocale::Polish, QLocale::Poland)};
    collator.setCaseSensitivity(Qt::CaseInsensitive);
    collator.setNumericMode(true);
    std::ranges::stable_sort(out,
                             [&collator](const QString &a, const QString &b) { return collator.compare(a, b) < 0; });
    return out;
}

// ---- QML ------------------------------------------------------------------------------------

ThemePalette::ThemePalette(QObject *parent) : QObject(parent) { }

QVariantMap ThemePalette::colors(bool dark, const QString &lightSurface, const QString &darkSurface,
                                 const QString &accentName, const QString &customAccent, bool newLook) const
{
    return paletteMap(dark, lightSurface, darkSurface, accentName, customAccent, newLook);
}

QStringList ThemePalette::accentNames() const
{
    return brulion::ui::accentNames();
}

QString ThemePalette::accentSwatch(const QString &name, const QString &customAccent, bool dark,
                                   const QString &surfaceName, bool newLook) const
{
    const QString look = newLook ? newLookSurface(dark) : surfaceName;
    return toHex(accent(name, customAccent, dark, surface(look, dark), newLook).accent);
}

QString ThemePalette::normalizeColor(const QString &text) const
{
    const auto c = parseColor(text);
    return c ? toHex(*c) : QString();
}

double ThemePalette::contrastRatio(const QString &a, const QString &b) const
{
    const auto x = parseColor(a);
    const auto y = parseColor(b);
    return x && y ? contrast(*x, *y) : 0.0;
}

QString ThemePalette::colorText(double r, double g, double b, double a) const
{
    // As QColor keeps them (16 bits a channel) and gives them back in 8 bits (qt_div_257).
    const auto channel = [](double v) {
        const int wide = int(std::lround(std::clamp(v, 0.0, 1.0) * 65535.0));
        return (wide - (wide >> 8) + 0x80) >> 8;
    };
    const auto hex2 = [](int v) { return QString::number(v, 16).rightJustified(2, u'0'); };
    const int alpha = channel(a);
    QString out = u"#"_s;
    if (alpha != 255)
        out += hex2(alpha);
    return out + hex2(channel(r)) + hex2(channel(g)) + hex2(channel(b));
}

// ---- ThemeColors ----------------------------------------------------------------------------

ThemeOverrides *ThemeOverrides::instance()
{
    static ThemeOverrides *overrides = new ThemeOverrides; // lives as long as the process
    return overrides;
}

void ThemeOverrides::setTokens(const QVariantMap &light, const QVariantMap &dark)
{
    if (light == m_light && dark == m_dark)
        return;
    m_light = light;
    m_dark = dark;
    ++m_revision;
    Q_EMIT changed();
}

ThemeColors::ThemeColors(QObject *parent) : QObject(parent)
{
    connect(ThemeOverrides::instance(), &ThemeOverrides::changed, this, &ThemeColors::update);
    update();
}

int ThemeColors::pickNumber(const QVariantMap &overrides, const QString &token, int fallback) const
{
    bool ok = false;
    const double value = overrides.value(token).toDouble(&ok);
    return ok && std::isfinite(value) ? int(std::lround(value)) : fallback;
}

QString ThemeColors::pickText(const QVariantMap &overrides, const QString &token, const QString &fallback) const
{
    const QString value = overrides.value(token).toString();
    return value.isEmpty() ? fallback : value;
}

QString ThemeColors::token(QStringView name) const
{
    return m_map.value(name.toString()).toString();
}

void ThemeColors::update()
{
    QVariantMap map = paletteMap(m_dark, m_lightSurface, m_darkSurface, m_accentName, m_customAccent, m_newLook);
    // The overrides of this mode replace the palette's own tokens (the others Theme.qml picks);
    // the new look's tokens lie under them (a theme page or an extension still wins).
    QVariantMap overrides = m_newLook ? newLookTokens(m_dark) : QVariantMap();
    overrides.insert(ThemeOverrides::instance()->tokens(m_dark));
    // An overridden accent (opaque) brings its family as a custom accent would — its readable text,
    // hover and solid shades, the text on it —, unless those are overridden too (below).
    if (const QString accent = overrides.value(QStringLiteral("accent")).toString(); accent.size() == 7) {
        const QVariantMap family = paletteMap(m_dark, m_lightSurface, m_darkSurface, u"custom", accent, m_newLook);
        for (const char *key : {"accentHover", "accentText", "accentSolid", "accentOn"})
            map.insert(QString::fromLatin1(key), family.value(QString::fromLatin1(key)));
    }
    for (auto it = overrides.cbegin(); it != overrides.cend(); ++it) {
        if (map.contains(it.key()))
            map.insert(it.key(), it.value());
        else if (it.key() == u"fgOnAccent") // Theme.fgOnAccent is the palette's accentOn
            map.insert(QStringLiteral("accentOn"), it.value());
    }
    if (map == m_map && overrides == m_overrides)
        return;
    m_map = std::move(map);
    m_overrides = std::move(overrides);
    Q_EMIT colorsChanged();
}

} // namespace brulion::ui
