// EntryRows — PlanningItemRow drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)",
// Calendar): a CalendarModel entry's row — a task's box (taskbox.h) or an event's colour or the
// entry's icon, the time, the title on two lines at most (done or a past day's: muted, cancelled:
// struck out), where it is, the kind of date as a chip (rows wider than chipMinWidth) — as the
// agenda's days (agendaview.h) and the day panel (daypanelview.h) show them. A click asks "open"
// {entry}, the box "toggle" {entry}, a right-click on the box "statusMenu" {entry, x, y}, on an entry
// with a token "menu" {entry, x, y}; `track` gives the view's part trackers (the row's, the box's).
#pragma once

#include "agendaview.h"

#include <QCoreApplication>
#include <QStringList>

#include <functional>
#include <optional>
#include <vector>

namespace brulion::views::atr {

// PlanningItemRow's words (its translations; not lupdate's).
inline QString entryWords(const char *text)
{
    return QCoreApplication::translate("PlanningItemRow", text);
}

// The parts not empty, joined with `separator`.
inline QString joined(const QStringList &parts, const QString &separator)
{
    QStringList kept;
    for (const QString &p : parts)
        if (!p.isEmpty())
            kept.append(p);
    return kept.join(separator);
}

struct EntryRows {
    using Act = std::function<void(const QString &action, const QVariantMap &args)>;
    const AgendaLook &look;
    float width = 0; // the rows' width (a narrow one shows no chips)
    Act act;
    std::function<atrament::AnyElement(bool box, int index)> track;
    std::function<QString(const AgendaEntry &e)> subtitle;
    // The focus of the entry `index` reached by Tab (none: not it; unset: no entry is): its ring,
    // Enter opening it.
    std::function<std::optional<atrament::FocusHandle>(int index)> focus;

    atrament::AnyElement row(int index, const AgendaEntry &e, bool past) const;

    // The new look's chips of an entry (newlookchips.h), in their order: the kind of its date (none
    // for a journal's or an event), its recurrence, its priority.
    struct Chip {
        QString text, kind, icon;
    };
    static std::vector<Chip> newChips(const AgendaEntry &e);
    // An entry overdue (crimson in the new look), a reminder's or an alarm's (amber).
    static bool overdue(const AgendaEntry &e) { return e.variant == u"overdue" && !e.closed; }
    static bool rings(const AgendaEntry &e) { return e.variant == u"alarm" || e.variant == u"reminder"; }

private:
    atrament::Div line(int index, const AgendaEntry &e) const;
    // The new look (AgendaLook::newLook): the time's column in mono (amber for a reminder), the
    // box or the icon, the title and its chips in one wrapping flow, where it is written under them.
    atrament::AnyElement newRow(int index, const AgendaEntry &e, bool past) const;
    atrament::AnyElement newMarker(int index, const AgendaEntry &e) const;
    atrament::AnyElement newFlow(const AgendaEntry &e, bool past) const;
    atrament::AnyElement taskBox(int index, const AgendaEntry &e, float size) const;
    atrament::AnyElement marker(int index, const AgendaEntry &e) const;
    atrament::AnyElement texts(const AgendaEntry &e, bool past) const;
    atrament::AnyElement chip(const AgendaEntry &e) const;
    static void menuAt(const Act &act, const QString &action, const AgendaEntry &e, atrament::Point at);
};

} // namespace brulion::views::atr
