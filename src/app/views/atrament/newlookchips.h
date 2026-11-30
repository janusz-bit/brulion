// The new look's chips (Theme.newLook; DESIGN.md "Chips and tags", docs/REDESIGN.md "Screens →
// Tasks"), one rule for every view drawn by Atrament that shows a task's or an entry's dates: a
// capsule with its icon — the due date a calendar (crimson when overdue), scheduled an hourglass, a
// reminder an alarm clock and an alarm a bell (both amber), the recurrence its arrows, the priority
// an arrow up or down in ink (never red) —, never cut: it keeps its width, so in a wrapping flow
// beside a text (`chipFlow`) the text wraps first and a chip moves to the next line whole.
#pragma once

#include "lookmap.h"
#include "ui/atrament.h"

#include <QString>

#include <string>

namespace brulion::views::atr {

// A chip's icon by the token (the kind) it shows; `alarm` a reminder that rings, `priority` the
// priority's name ("high", "low"…); "" for a kind without one.
QString newChipIcon(const QString &kind, bool alarm = false, const QString &priority = {});

// The colours a chip takes in the new look.
struct ChipInks {
    ChipColors neutral;  // Layer 3, ink muted (Theme.chipNeutralBg / chipNeutralFg)
    ChipColors danger;   // crimson (Theme.chipOverdueBg / Theme.danger)
    ChipColors reminder; // amber (Theme.chipReminderBg / chipReminderFg)
    atrament::Color ink = atrament::rgb(0x1f2430); // the priority's words (Theme.fg)
};
// A chip's colours: crimson when it warns (`danger`: overdue), amber for a reminder or an alarm,
// ink on Layer 3 for the priority, the others neutral.
ChipColors newChipColors(const QString &kind, bool danger, const ChipInks &inks);

// The priority's word ("High"; TasksRow's words), "" for none.
QString priorityWord(const QString &priority);

// A chip's size: its height, its words' and icon's size, its font (empty: the parent's).
struct ChipShape {
    float height = 22;
    float textSize = 12;
    float iconSize = 13;
    std::u16string family;
};
// The capsule: its icon (none: ""), its words; the priority's semi-bold, the others medium. It
// never shrinks nor wraps.
atrament::Div newChip(const QString &text, const QString &icon, const ChipColors &colors, bool strong,
                      const ChipShape &shape);

// A wrapping flow for a text and its chips (the text first, its element growing): chips on the
// text's line while they fit, then on the next ones, whole.
atrament::Div chipFlow();

} // namespace brulion::views::atr
