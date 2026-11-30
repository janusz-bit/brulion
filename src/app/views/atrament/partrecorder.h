// PartRecorder — where a view drawn by Atrament drew the parts of its rows in the last frame (a
// row, its box, its title…): a tracker element over a part records its bounds in prepaint; the
// view forgets them as it renders the next frame. Self-tests and tests click there.
#pragma once

#include <algorithm>
#include <iterator>

#include "ui/atrament.h"

#include <QHash>
#include <QString>
#include <QStringList>

#include <initializer_list>
#include <optional>
#include <utility>
#include <vector>

namespace brulion::views::atr {

template<class Part>
class PartRecorder {
public:
    // A new frame: what the last one recorded goes.
    void clear()
    {
        m_drawn.clear();
        m_rows = 0;
    }
    // An element over its parent (absolute, the parent's size) recording the parent's bounds as
    // `part` of `row`; `wholeRow`: the part is the row itself (counted by rows()).
    atrament::AnyElement tracker(int row, Part part, bool wholeRow = false)
    {
        PartRecorder *self = this;
        return atrament::canvas({})
                .onPrepaint([self, row, part, wholeRow](atrament::Rect b, atrament::Window &, atrament::App &) {
                    self->m_drawn.push_back({row, part, b});
                    self->m_rows += wholeRow ? 1 : 0;
                })
                .absolute()
                .inset(0);
    }
    std::optional<atrament::Rect> bounds(int row, Part part) const
    {
        for (const Drawn &d : m_drawn)
            if (d.row == row && d.part == part)
                return d.bounds;
        return std::nullopt;
    }
    // The rows the last frame drew.
    int rows() const { return m_rows; }

private:
    struct Drawn {
        int row;
        Part part;
        atrament::Rect bounds;
    };
    std::vector<Drawn> m_drawn;
    int m_rows = 0;
};

// A part by its name, "<kind> <index>" ("pill 2"; the index 0 when none), by the kinds' names;
// a name not among them: `fallback`.
template<class Part>
Part partFromName(const QString &name, const QHash<QString, typename Part::Kind> &kinds, typename Part::Kind fallback)
{
    const QStringList words = name.split(u' ');
    return {kinds.value(words.value(0), fallback), words.value(1).toInt()};
}

// The same, the kinds' names given in place ({{u"text"_s, Part::Text}, …}).
template<class Part>
Part partFromNames(const QString &name, std::initializer_list<std::pair<QString, typename Part::Kind>> kinds,
                   typename Part::Kind fallback)
{
    const QStringList words = name.split(u' ');
    typename Part::Kind kind = fallback;
    for (const auto &[n, k] : kinds)
        if (n == words.value(0))
            kind = k;
    return {kind, words.value(1).toInt()};
}

// The part a name stands for in `names` (a view's own table: the self-tests' and
// AtramentView.viewPartRect's names), `fallback` for any other name.
template<class Part>
Part partByName(const QString &name, std::initializer_list<std::pair<QString, Part>> names, Part fallback)
{
    for (const auto &[n, part] : names)
        if (n == name)
            return part;
    return fallback;
}

// The part named `name` in `names`, a table in the order of the view's Part enum (its first name
// Part's first value); `fallback` for any other name.
template<class Part, std::size_t N>
Part partInOrder(const QString &name, const QStringView (&names)[N], Part fallback)
{
    const auto it = std::find(std::begin(names), std::end(names), name);
    return it != std::end(names) ? Part(it - std::begin(names)) : fallback;
}

} // namespace brulion::views::atr
