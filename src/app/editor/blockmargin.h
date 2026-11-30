// The margin's ticks of a block (DESIGN.md "The margin", docs/UI.md "The margin"): what a block's
// state asks of you, as the live rule beside the text shows it in the new look — the role
// `marginTicks` of BlockListModel, read by both editors (BlockPartMargin.qml, the Atrament
// PageView's margin). A pure function of the block's text, today and the page's language: it reads
// the block with core's own token parser (markdown::findTokens over the text with its inline code
// masked, as the InlineRenderer's chips do), so a tick and its chip always agree.
//
//   overdue   an open task (todo, doing) whose due date (📅, a Logseq DEADLINE:) is before today —
//             the chip the renderer draws crimson; the label "−1 d", a click opens the due date's
//             menu (its `date:` link);
//   reminder  a reminder or an alarm (⏰, ⏰!, `(@…)`) on a block that is no done or cancelled task
//             (such a task's reminders never fire, SYNTAX §6) — also one whose time has passed; a
//             recurring one (🔁 in the block) shows its next occurrence from today on. The label
//             "17:30" today, "jutro 17:30", "pn 16:00" within the week, else the chip's date; a
//             click opens the reminder's dialog (its `reminder:` link);
//   agent     an agent changed the block since you last saw it;
//   conflict  a sync conflict in the block.
// `agent` and `conflict` are kinds of the API (the views draw them) without a source yet: nothing
// gives them today (docs/REDESIGN.md, the Agenci and sync streams will).
// A bare reminder bullet under a done task (`- ⏰ …` written by a snooze) is read on its own: its
// tick stays until its own text changes.
#pragma once

#include "blocktext.h"
#include "dates/names.h"
#include "markdown/blockdocument.h"

#include <QDate>
#include <QList>
#include <QString>
#include <QVariantList>

namespace brulion::editor {

struct MarginTick {
    /// Most urgent first (the order of a block's ticks).
    enum class Kind { Overdue, Conflict, Agent, Reminder };
    Kind kind = Kind::Reminder;
    QString label;       ///< the desktop's meta label beside the tick ("17:30", "−1 d")
    QString description; ///< what the tick says to a screen reader and a long press
    /// What a click opens: a link of the block's rendered text ("date:FROM-TO" the overdue task's
    /// due date, "reminder:FROM-TO"; ranges as the html role's links name them); "" none.
    QString link;
    bool alarm = false; ///< a reminder tick of an alarm (⏰!)

    friend bool operator==(const MarginTick &, const MarginTick &) = default;
};

/// "overdue", "conflict", "agent", "reminder".
QString marginTickKindName(MarginTick::Kind kind);

/// The ticks of block `entry` (shown as `shape`), most urgent first; none for blocks whose text is
/// not rendered as text (code, tables, queries, the properties, …). `today` invalid: no overdue
/// tick and absolute dates.
QList<MarginTick> marginTicksOf(const markdown::BlockEntry &entry, const BlockShape &shape, QDate today,
                                dates::UiLocale locale);

/// The `marginTicks` role: [{ kind, label, description, link, alarm }].
QVariantList marginTicksVariant(const QList<MarginTick> &ticks);

/// What the ticks of a `marginTicks` role say together (a long press names them, the accessible
/// name of the drawn tick): their descriptions joined with "; ", the most urgent first.
QString marginTickNames(const QVariantList &ticks);

/// A reminder's label in the margin for `at`, relative to `today` ("17:30", "jutro 17:30",
/// "pn 16:00", "pt 23 paź 09:00").
QString marginReminderLabel(const DateSpec &at, QDate today, dates::UiLocale locale);

} // namespace brulion::editor
