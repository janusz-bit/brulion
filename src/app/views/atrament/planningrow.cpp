#include "planningrow.h"

#include "pageicons.h"
#include "renderedspans.h"
#include "newlookchips.h"
#include "taskbox.h"

#include <QColor>
#include <QCoreApplication>

#include <algorithm>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using namespace Qt::StringLiterals;


void EntryRows::menuAt(const Act &act, const QString &action, const AgendaEntry &e, at::Point at)
{
    act(action, {{u"entry"_s, e.map}, {u"x"_s, qreal(at.x)}, {u"y"_s, qreal(at.y)}});
}

// An entry's row as both looks have it: its name for screen readers, a click opening it, the ring
// of Tab's focus, a right-click on one with a token its date's menu.
at::Div EntryRows::line(int index, const AgendaEntry &e) const
{
    const QVariantMap entry = e.map;
    const QString name = joined({e.time, e.title, e.kindLabel(), subtitle(e)}, u", "_s);
    at::Div line = at::div()
                           .id(at::ElementId::number(quint64(index)))
                           .relative()
                           .cursorPointer()
                           .role(at::Role::ListItem)
                           .ariaLabel(u16View(name))
                           .onClick([onAct = act, entry](const at::ClickEvent &, at::Window &, at::App &) {
                               onAct(u"open"_s, {{u"entry"_s, entry}});
                           });
    // (Reached by Tab: its ring outside it; Enter presses it, as a click.)
    if (const std::optional<at::FocusHandle> handle = focus ? focus(index) : std::nullopt)
        std::move(line).trackFocus(*handle).focused(
                [c = look.focus](at::Style &s) { s.addShadow(at::BoxShadow{c, {}, 0, 2}); });
    if (e.hasTokenMenu())
        std::move(line).onMouseDown(at::MouseButton::Right,
                                    [onAct = act, e](const at::MouseDownEvent &m, at::Window &, at::App &) {
                                        menuAt(onAct, u"menu"_s, e, m.position);
                                    });
    return line;
}

// An entry as PlanningItemRow: its marker, its time, its title and place, its chip (the new look:
// newRow).
at::AnyElement EntryRows::row(int index, const AgendaEntry &e, bool past) const
{
    if (look.newLook)
        return newRow(index, e, past);
    at::Div line = this->line(index, e)
                           .flexRow()
                           .itemsStart()
                           .gap(8)
                           .pl(6)
                           .pr(8)
                           .py(5)
                           .minH(look.rowHeight)
                           .rounded(look.radius)
                           .hover([hover = look.hover](at::Style &s) { s.background = at::Background::solid(hover); })
                           .child(marker(index, e));
    if (!e.time.isEmpty())
        std::move(line).child(at::div()
                                      .flexShrink0()
                                      .mt(4)
                                      .textSize(look.smallSize)
                                      .fontSemibold()
                                      .fontFeatures(u"tnum")
                                      .textColor(e.closed ? look.faint : look.text)
                                      .child(at::text(u16View(e.time))));
    std::move(line).child(texts(e, past));
    if (!e.kindLabel().isEmpty() && width > look.chipMinWidth)
        std::move(line).child(chip(e));
    return std::move(line).child(track(false, index));
}

// The entry's first column: a task's box, an event's colour, the entry's icon.
at::AnyElement EntryRows::marker(int index, const AgendaEntry &e) const
{
    at::Div column = at::div().size(look.entryMarker).flexShrink0().flexRow().itemsCenter().justifyCenter();
    if (e.isTask)
        return std::move(column).child(taskBox(index, e, kTaskBoxSize));
    if (e.isEvent()) {
        const QColor c(e.color);
        const at::Color color = c.isValid() ? at::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), 1} : look.muted;
        return std::move(column).child(at::div().size(10).roundedFull().bg(color));
    }
    const bool marked = e.variant == u"alarm" || e.variant == u"reminder";
    return std::move(column).child(
            editor::atr::iconElement(e.icon.isEmpty() ? u"calendar"_s : e.icon, 16, marked ? look.reminder : look.muted));
}

// The entry's title (two lines at most; done or past: muted, cancelled: struck out) and where it is.
at::AnyElement EntryRows::texts(const AgendaEntry &e, bool past) const
{
    at::Div title = at::div()
                            .textSize(look.textSize)
                            .lineHeight(look.lineHeight)
                            .textColor(e.closed || past ? look.muted : look.text)
                            .when(e.status == u"cancelled", [](at::Div &&t) { return std::move(t).lineThrough(); })
                            .child(at::text(u16View(e.title)).maxLines(2));
    at::Div column = at::div().flex1().minW0().flexCol().gap(1).child(std::move(title));
    const QString where = subtitle(e);
    if (!where.isEmpty())
        std::move(column).child(at::div()
                                        .textSize(look.smallSize)
                                        .textColor(look.muted)
                                        .child(at::text(u16View(where)).maxLines(1)));
    return std::move(column);
}

// The kind of date as a small chip in its variant's colours (a recurring one's with its icon).
at::AnyElement EntryRows::chip(const AgendaEntry &e) const
{
    const AgendaLook::ChipColors colors = look.chip(e.variant);
    at::Div c = at::div()
                        .flexShrink0()
                        .mt(2)
                        .flexRow()
                        .itemsCenter()
                        .gap(4)
                        .px(8)
                        .py(2)
                        .roundedFull()
                        .bg(colors.background)
                        .textSize(look.chipSize)
                        .fontMedium()
                        .textColor(colors.text)
                        .ariaHidden();
    if (e.recurring)
        std::move(c).child(editor::atr::iconElement(u"repeat"_s, 12, colors.text));
    return std::move(c).child(at::text(u16View(e.kindLabel())));
}

} // namespace brulion::views::atr

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

// A task's box of `size` px (crimson while it is overdue, in the new look): a click ticks it off, a
// right-click asks for its status menu.
at::AnyElement EntryRows::taskBox(int index, const AgendaEntry &e, float size) const
{
    const at::Color open = look.newLook && overdue(e) ? look.chip(u"overdue"_s).text : look.box;
    return taskBoxShape(e.taskStatus(), {open, look.accent, look.background})
            .size(size)
            .ariaLabel(u16View(entryWords("Done: %1").arg(e.title)))
            .onClick([onAct = act, e](const at::ClickEvent &, at::Window &w, at::App &) {
                onAct(u"toggle"_s, {{u"entry"_s, e.map}});
                w.stopPropagation();
            })
            .onMouseDown(at::MouseButton::Right, [onAct = act, e](const at::MouseDownEvent &m, at::Window &w, at::App &) {
                menuAt(onAct, u"statusMenu"_s, e, m.position);
                w.stopPropagation();
            })
            .child(track(true, index));
}

std::vector<EntryRows::Chip> EntryRows::newChips(const AgendaEntry &e)
{
    std::vector<Chip> out;
    const QString kind = e.variant == u"neutral" ? e.kind : e.variant;
    if (const QString label = e.kindLabel(); !label.isEmpty() && e.kind != u"journal")
        out.push_back({label, kind, newChipIcon(kind)});
    if (e.recurring)
        out.push_back({e.map.value(u"rule"_s).toString(), u"recurrence"_s, newChipIcon(u"recurrence"_s)});
    const QString priority = e.map.value(u"priority"_s).toString();
    if (const QString word = priorityWord(priority); !word.isEmpty() && !e.closed)
        out.push_back({word, u"priority"_s, newChipIcon(u"priority"_s, false, priority)});
    return out;
}

// The new look's row: the time (mono; amber for a reminder or an alarm), then the box or the icon
// with the title and its chips in one flow, where it is written under them; an alarm's row amber.
at::AnyElement EntryRows::newRow(int index, const AgendaEntry &e, bool past) const
{
    const bool alarm = e.variant == u"alarm" && !e.closed;
    const ChipColors amber = look.chip(u"reminder"_s);
    at::Div time = at::div()
                           .w(look.timeColumn)
                           .flexShrink0()
                           .textSize(look.smallSize)
                           .lineHeight(look.lineHeight)
                           .fontFeatures(u"tnum")
                           .textColor(rings(e) && !e.closed ? amber.text : look.faint)
                           .child(at::text(u16View(e.time)));
    if (!look.monoFamily.empty())
        std::move(time).fontFamily(look.monoFamily);
    at::Div column = at::div()
                             .flex1()
                             .minW0()
                             .flexCol()
                             .gap(3)
                             .child(at::div().flexRow().itemsStart().gap(8).child(newMarker(index, e)).child(newFlow(e, past)));
    if (const QString where = subtitle(e); !where.isEmpty())
        std::move(column).child(at::div()
                                        .pl(look.boxSize + 8)
                                        .textSize(look.smallSize)
                                        .textColor(alarm ? amber.text : look.faint)
                                        .child(at::text(u16View(where)).maxLines(1)));
    return line(index, e)
            .flexRow()
            .itemsStart()
            .gap(8)
            .p(8)
            .minH(look.rowHeight)
            .rounded(look.radius)
            .bg(alarm ? amber.background : at::transparent())
            .hover([hover = look.hover, alarm](at::Style &s) {
                if (!alarm)
                    s.background = at::Background::solid(hover);
            })
            .child(std::move(time))
            .child(std::move(column))
            .child(track(false, index));
}

// The new look's marker, as tall as the title's first line: a task's box (crimson overdue; its
// target entryMarker), a reminder's alarm clock or an alarm's bell (amber), an event's dot in its
// calendar's colour, another entry's icon (faint).
at::AnyElement EntryRows::newMarker(int index, const AgendaEntry &e) const
{
    at::Div column = at::div().w(look.boxSize).h(look.lineHeight).flexShrink0().flexRow().itemsCenter().justifyCenter();
    if (e.isTask) {
        const float target = std::max(look.entryMarker, look.boxSize);
        return std::move(column).child(at::div()
                                               .flexShrink0()
                                               .size(target)
                                               .m(-(target - look.boxSize) / 2)
                                               .flexRow()
                                               .itemsCenter()
                                               .justifyCenter()
                                               .child(taskBox(index, e, look.boxSize)));
    }
    if (e.isEvent()) {
        const QColor c(e.color);
        const at::Color color = c.isValid() ? at::Color{float(c.redF()), float(c.greenF()), float(c.blueF()), 1} : look.muted;
        return std::move(column).child(at::div().size(look.boxSize / 2).roundedFull().bg(color));
    }
    const QString icon = rings(e) ? newChipIcon(e.variant) : e.icon.isEmpty() ? u"calendar"_s : e.icon;
    return std::move(column).child(
            editor::atr::iconElement(icon, look.boxSize - 2, rings(e) && !e.closed ? look.chip(u"reminder"_s).text : look.faint));
}

// The title (done or a past day's muted, cancelled struck out) and its chips in one wrapping flow:
// the title wraps first, a chip moves to the next line whole (newlookchips.h).
at::AnyElement EntryRows::newFlow(const AgendaEntry &e, bool past) const
{
    at::Div flow = chipFlow().child(at::div()
                                            .textSize(look.textSize)
                                            .lineHeight(look.lineHeight)
                                            .textColor(e.closed || past ? look.muted : look.text)
                                            .when(e.status == u"cancelled", [](at::Div &&t) { return std::move(t).lineThrough(); })
                                            .child(at::text(u16View(e.title))));
    const ChipInks inks{look.chip(u"neutral"_s), look.chip(u"overdue"_s), look.chip(u"reminder"_s), look.text};
    const ChipShape shape{look.chipHeight, look.chipSize, look.chipSize + 1, {}};
    for (const Chip &c : newChips(e)) {
        const ChipColors colors = c.kind == u"done" ? look.chip(u"done"_s) : newChipColors(c.kind, false, inks);
        std::move(flow).child(newChip(c.text, c.icon, colors, c.kind == u"priority", shape));
    }
    return std::move(flow);
}

} // namespace brulion::views::atr
