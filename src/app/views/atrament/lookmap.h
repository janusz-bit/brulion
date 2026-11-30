// A view's look from AtramentView.viewLook (a map of its fields by name: colours as QColor or a
// name, numbers): what the map lacks keeps the default it is given.
#pragma once

#include "base/color.h"
#include "base/geometry.h"

#include <QColor>
#include <QString>
#include <QVariantList>
#include <QVariantMap>

#include <cstddef>
#include <map>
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

// A request's arguments with the pointer where it was asked (x, y: a menu opened there).
inline QVariantMap withPointer(QVariantMap args, atrament::Point at)
{
    args.insert(QStringLiteral("x"), qreal(at.x));
    args.insert(QStringLiteral("y"), qreal(at.y));
    return args;
}

// `Look` from the map: its tables' fields, its uiFamily; the rest its defaults.
template<class Look, std::size_t C, std::size_t S>
Look lookFrom(const QVariantMap &look, const ColorField<Look> (&colors)[C], const SizeField<Look> (&sizes)[S])
{
    Look t;
    for (const auto &[key, field] : colors)
        t.*field = colorAt(look, QString::fromLatin1(key), t.*field);
    for (const auto &[key, field] : sizes)
        t.*field = numberAt(look, QString::fromLatin1(key), t.*field);
    t.uiFamily = look.value(QStringLiteral("uiFamily")).toString().toStdU16String();
    return t;
}

} // namespace brulion::views::atr
