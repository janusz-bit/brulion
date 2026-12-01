// A view's look from AtramentView.viewLook (a map of its fields by name: colours as QColor or a
// name, numbers): what the map lacks keeps the default it is given.
#pragma once

#include "base/color.h"
#include "base/geometry.h"
#include "ui/div.h"

#include <QColor>
#include <QString>
#include <QVariantList>
#include <QVariantMap>
#include <QtGlobal>

#include <cstddef>
#include <map>
#include <string>
#include <utility>
#include <vector>

namespace brulion::views::atr {

inline atrament::Color colorAt(const QVariantMap &look, const QString &key, atrament::Color fallback)
{
    const QColor c = look.value(key).value<QColor>();
    return c.isValid() ? atrament::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), float(c.alphaF())} : fallback;
}

inline float numberAt(const QVariantMap &look, const QString &key, float fallback)
{
    return look.value(key, fallback).toFloat();
}

// A look's colour or size field by name (each look's table: its `colorFields`, `sizeFields`).
template<class Look>
using ColorField = std::pair<const char *, atrament::Color Look::*>;
template<class Look>
using SizeField = std::pair<const char *, float Look::*>;

// A chip's (a pill's) colours by its variant (Theme.chipBg / chipFg): "due", "overdue", "scheduled",
// "reminder", "alarm", "done", "event", "neutral"; a variant missing: "neutral"'s.
struct ChipColors {
    atrament::Color background = atrament::rgba(0x8c959f1f);
    atrament::Color text = atrament::rgb(0x57606a);
};
using ChipMap = std::map<QString, ChipColors>;

// A look's `chips`: variant → {background, text}.
inline ChipMap chipsFrom(const QVariant &chips)
{
    ChipMap out;
    const QVariantMap map = chips.toMap();
    for (auto it = map.cbegin(); it != map.cend(); ++it) {
        const QVariantMap c = it.value().toMap();
        const ChipColors fallback;
        out[it.key()] = {colorAt(c, QStringLiteral("background"), fallback.background),
                         colorAt(c, QStringLiteral("text"), fallback.text)};
    }
    return out;
}

inline ChipColors chipOf(const ChipMap &chips, const QString &variant)
{
    auto it = chips.find(variant);
    if (it == chips.end())
        it = chips.find(QStringLiteral("neutral"));
    return it != chips.end() ? it->second : ChipColors{};
}

// `t` with its words (QString fields) from the map by the table's keys (a field the map lacks: "").
template<class T, std::size_t N>
T withWordsFrom(T t, const QVariantMap &map, const std::pair<const char *, QString T::*> (&words)[N])
{
    for (const auto &[key, field] : words)
        t.*field = map.value(QString::fromLatin1(key)).toString();
    return t;
}

// Each map of `list` parsed by `parse` (a look's rows, a model's entries: their own fromMap).
template<class T>
std::vector<T> mapsAs(const QVariantList &list, T (*parse)(const QVariantMap &))
{
    std::vector<T> out;
    out.reserve(std::size_t(list.size()));
    for (const QVariant &v : list)
        out.push_back(parse(v.toMap()));
    return out;
}

// Theme.qml's tokens as every view drawn by Atrament reads them (docs/ATRAMENT.md "Looks from the
// theme's tokens"): the host gives them once, its look's `theme` map (Theme.atramentTokens); what the
// map lacks, or gives as no number (or a negative size), keeps today's desktop value ("Nocny"). A
// view's look holds them and its own colour roles; a size in a view is a token, or a named field of
// its look with its value today as the default — never a number in the view's code. The names are
// DESIGN.md's (its `spacing`, `rounded` and typography roles: docs/ATRAMENT.md has the table).
struct ThemeTokens {
    float space1 = 4, space2 = 8, space3 = 12, space4 = 16, space5 = 20, space6 = 24, space8 = 32;
    float radiusXs = 4, radiusSm = 7, radiusMd = 10, radiusLg = 14, radiusXl = 22, radiusSheet = 28;
    float textXs = 11, textSm = 12, textBase = 14, textControl = 14, textMd = 15, textLg = 17, textXl = 20;
    float textEditor = 16;
    float lineHeightTight = 1.25f, lineHeight = 1.5f, lineHeightLoose = 1.65f; // factors of a size
    float touchTarget = 28, controlHeight = 34;
    float iconSizeSm = 14, iconSize = 16, iconSizeLg = 20;
    std::u16string fontUi, fontEditor, fontMono;
    bool touch = false;  // Theme.touchUi
    bool narrow = false; // a phone-narrow window

    // A line's height in px for a size and a factor (Theme.lineHeightPx: rounded).
    static float lineHeightPx(float size, float factor) { return float(qRound(size * factor)); }
    static ThemeTokens fromMap(const QVariantMap &theme);
};

inline ThemeTokens ThemeTokens::fromMap(const QVariantMap &theme)
{
    ThemeTokens t;
    using Field = std::pair<const char *, float ThemeTokens::*>;
    static constexpr Field kSizes[] = {
            {"space1", &ThemeTokens::space1},           {"space2", &ThemeTokens::space2},
            {"space3", &ThemeTokens::space3},           {"space4", &ThemeTokens::space4},
            {"space5", &ThemeTokens::space5},           {"space6", &ThemeTokens::space6},
            {"space8", &ThemeTokens::space8},           {"radiusXs", &ThemeTokens::radiusXs},
            {"radiusSm", &ThemeTokens::radiusSm},       {"radiusMd", &ThemeTokens::radiusMd},
            {"radiusLg", &ThemeTokens::radiusLg},       {"radiusXl", &ThemeTokens::radiusXl},
            {"radiusSheet", &ThemeTokens::radiusSheet}, {"textXs", &ThemeTokens::textXs},
            {"textSm", &ThemeTokens::textSm},           {"textBase", &ThemeTokens::textBase},
            {"textControl", &ThemeTokens::textControl}, {"textMd", &ThemeTokens::textMd},
            {"textLg", &ThemeTokens::textLg},           {"textXl", &ThemeTokens::textXl},
            {"textEditor", &ThemeTokens::textEditor},   {"lineHeightTight", &ThemeTokens::lineHeightTight},
            {"lineHeight", &ThemeTokens::lineHeight},   {"lineHeightLoose", &ThemeTokens::lineHeightLoose},
            {"touchTarget", &ThemeTokens::touchTarget}, {"controlHeight", &ThemeTokens::controlHeight},
            {"iconSizeSm", &ThemeTokens::iconSizeSm},   {"iconSize", &ThemeTokens::iconSize},
            {"iconSizeLg", &ThemeTokens::iconSizeLg}};
    for (const auto &[key, field] : kSizes) {
        bool number = false;
        const float value = theme.value(QString::fromLatin1(key)).toFloat(&number);
        if (number && value >= 0)
            t.*field = value;
    }
    t.fontUi = theme.value(QStringLiteral("fontUi")).toString().toStdU16String();
    t.fontEditor = theme.value(QStringLiteral("fontEditor")).toString().toStdU16String();
    t.fontMono = theme.value(QStringLiteral("fontMono")).toString().toStdU16String();
    t.touch = theme.value(QStringLiteral("touch")).toBool();
    t.narrow = theme.value(QStringLiteral("narrow")).toBool();
    return t;
}

// A frame drawn over its parent's edge, taking no room — as a QML Rectangle's border (inside its
// box): the parent is as wide as its content and padding, as its QML counterpart. The parent is
// relative; a child of it.
inline atrament::Div frameOver(float radius, float width, atrament::Color color)
{
    return atrament::div().absolute().inset(0).rounded(radius).border(width).borderColor(color);
}

// A view's root in the theme's UI font (Theme.fontUi; none given: the window's own).
inline atrament::Div inUiFont(atrament::Div &&root, const ThemeTokens &tokens)
{
    if (!tokens.fontUi.empty())
        return std::move(root).fontFamily(tokens.fontUi);
    return std::move(root);
}

// A ghost button (DESIGN.md "Buttons": an icon or a word, its hover a layer up): its corners, the
// hover's colour, its name for screen readers, `clicked` on a click (the click kept from the row
// under it). Its size and content are the caller's.
template<class Clicked>
atrament::Div ghostButton(float radius, atrament::Color hover, const QString &name, Clicked clicked)
{
    return atrament::div()
            .relative()
            .flexRow()
            .itemsCenter()
            .rounded(radius)
            .hover([hover](atrament::Style &s) { s.background = atrament::Background::solid(hover); })
            .cursorPointer()
            .role(atrament::Role::Button)
            .ariaLabel(name.toStdU16String())
            .onClick([clicked](const atrament::ClickEvent &, atrament::Window &w, atrament::App &) {
                clicked();
                w.stopPropagation();
            });
}

// A request's arguments with the pointer where it was asked (x, y: a menu opened there).
inline QVariantMap withPointer(QVariantMap args, atrament::Point at)
{
    args.insert(QStringLiteral("x"), qreal(at.x));
    args.insert(QStringLiteral("y"), qreal(at.y));
    return args;
}

// `Look` from the map: its tables' fields; the rest its defaults (a look of the theme's tokens).
template<class Look, std::size_t C, std::size_t S>
Look lookFields(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S])
{
    Look t;
    for (const auto &[key, field] : colors)
        t.*field = colorAt(look, QString::fromLatin1(key), t.*field);
    for (const auto &[key, field] : sizes)
        t.*field = numberAt(look, QString::fromLatin1(key), t.*field);
    return t;
}

// lookFields and the look's uiFamily (a look not yet of the theme's tokens).
template<class Look, std::size_t C, std::size_t S>
Look lookFrom(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S])
{
    Look t = lookFields(look, colors, sizes);
    t.uiFamily = look.value(QStringLiteral("uiFamily")).toString().toStdU16String();
    return t;
}

// A look's switch field by name (its table, beside its colours and sizes).
template<class Look>
using FlagField = std::pair<const char *, bool Look::*>;

// lookFrom with the look's switches too (a field the map lacks keeps its default).
template<class Look, std::size_t C, std::size_t S, std::size_t F>
Look lookFrom(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S],
              const FlagField<Look> (&flags)[F])
{
    Look t = lookFrom(look, colors, sizes);
    for (const auto &[key, field] : flags)
        t.*field = look.value(QString::fromLatin1(key), t.*field).toBool();
    return t;
}

// A look's text field by name (a font family: its table, beside its colours, sizes and switches).
template<class Look>
using TextField = std::pair<const char *, std::u16string Look::*>;

// `t` with the fields of a table (a look's switches, its texts) from the map by their keys, each
// value made the field's by `read`; a field the map lacks keeps its value.
template<class Look, class Field, std::size_t N, class Read>
Look withFieldsFrom(Look t, const QVariantMap &map, const std::pair<const char *, Field Look::*> (&fields)[N],
                    Read read)
{
    for (const auto &[key, field] : fields)
        if (const QString name = QString::fromLatin1(key); map.contains(name))
            t.*field = read(map.value(name));
    return t;
}

// lookFrom with the look's switches and its font families too (a field the map lacks keeps its
// default).
template<class Look, std::size_t C, std::size_t S, std::size_t F, std::size_t T>
Look lookFrom(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S],
              const FlagField<Look> (&flags)[F], const TextField<Look> (&families)[T])
{
    return withFieldsFrom(lookFrom(look, colors, sizes, flags), look, families,
                          [](const QVariant &v) { return v.toString().toStdU16String(); });
}

// A look's text field by name (a path, a name: what a view is told beside its colours and sizes).
template<class Look>
using QStringField = std::pair<const char *, QString Look::*>;

// lookFrom with the look's texts too (a field the map lacks keeps its default).
template<class Look, std::size_t C, std::size_t S, std::size_t T>
Look lookFrom(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S],
              const QStringField<Look> (&texts)[T])
{
    Look t = lookFrom(look, colors, sizes);
    for (const auto &[key, field] : texts)
        t.*field = look.value(QString::fromLatin1(key), t.*field).toString();
    return t;
}

// A bar's look (the bottom navigation's, the status bar's): lookFields, the theme's tokens, the
// name screen readers tell for the bar (`label`) and its items, each `Item::fromMap`'s.
template<class Look, std::size_t C, std::size_t S>
Look barLook(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S])
{
    using Item = typename decltype(Look::items)::value_type;
    Look t = lookFields(look, colors, sizes);
    t.tokens = ThemeTokens::fromMap(look.value(QStringLiteral("theme")).toMap());
    t.label = look.value(QStringLiteral("label")).toString();
    t.items = mapsAs(look.value(QStringLiteral("items")).toList(), &Item::fromMap);
    return t;
}

} // namespace brulion::views::atr
