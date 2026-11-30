#include "blockmargin.h"

#include "dates/format.h"
#include "dates/recurrence.h"
#include "markdown/inline.h"
#include "markdown/tasks.h"
#include "markdown/tokenedit.h"
#include "markdown/tokens.h"

#include <QCoreApplication>
#include <QVariantMap>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

QString range(QStringView scheme, qsizetype from, qsizetype to)
{
    return scheme + QString::number(from) + u'-' + QString::number(to);
}

/// The views whose text the renderer shows (their chips): the margin reads the same blocks.
bool textual(BlockView view)
{
    return view == BlockView::Text || view == BlockView::Heading || view == BlockView::Quote
           || view == BlockView::Callout;
}

/// When a reminder rings next: its own date, or for a recurring block (🔁) the first occurrence
/// from today on (the series from the written date, as the reminders module expands it).
DateSpec nextOf(const DateSpec &at, const std::optional<dates::RecurrenceRule> &rule, QDate today)
{
    if (!rule || !today.isValid() || at.date >= today)
        return at;
    const QList<DateSpec> next = dates::occurrencesBetween(*rule, at, today, today.addYears(10), 1);
    return next.isEmpty() ? at : next.first();
}

} // namespace

QString marginTickKindName(MarginTick::Kind kind)
{
    switch (kind) {
    case MarginTick::Kind::Overdue: return u"overdue"_s;
    case MarginTick::Kind::Conflict: return u"conflict"_s;
    case MarginTick::Kind::Agent: return u"agent"_s;
    case MarginTick::Kind::Reminder: return u"reminder"_s;
    }
    return {};
}

QString marginReminderLabel(const DateSpec &at, QDate today, dates::UiLocale locale)
{
    if (!at.date.isValid())
        return {};
    const QString time = at.time ? at.time->toString(u"HH:mm"_s) : QString();
    const qint64 days = today.isValid() ? today.daysTo(at.date) : -1;
    if (days == 0 && at.time)
        return time; // today: the time is enough
    if (days >= 2 && days <= 6) {
        // Within the week: its weekday ("pn 16:00").
        const QString weekday = dates::weekdayName(at.date.dayOfWeek(), locale, dates::NameForm::Short);
        return at.time ? weekday + u' ' + time : weekday;
    }
    return dates::formatHuman(at, locale, today); // "jutro 17:30", "wczoraj", "pt 23 paź 09:00"
}

QList<MarginTick> marginTicksOf(const markdown::BlockEntry &entry, const BlockShape &shape, QDate today,
                                dates::UiLocale locale)
{
    using markdown::TokenKind;
    if (!textual(shape.view))
        return {};
    // The text the renderer gets (blocklistmodel.cpp renderBodyHtml): a list item's "# heading"
    // from its edit offset, every other block's whole body. The links name ranges of it.
    const qsizetype offset =
            shape.view == BlockView::Heading && entry.kind != BlockKind::Heading ? shape.editOffset : 0;
    const QStringView text = QStringView(entry.body).sliced(std::min<qsizetype>(offset, entry.body.size()));
    const QString masked = markdown::maskInlineCode(text);
    const QList<markdown::Token> tokens = markdown::findTokens(masked);
    if (tokens.isEmpty())
        return {};
    const bool open = shape.task && markdown::isOpenStatus(*shape.task);
    const bool closed = shape.task && (*shape.task == TaskStatus::Done || *shape.task == TaskStatus::Cancelled);

    std::optional<dates::RecurrenceRule> rule;
    for (const markdown::Token &tok : tokens) {
        if (tok.kind == TokenKind::Recurrence) {
            if (const auto prefix = markdown::recurrencePrefix(masked, tok)) {
                rule = prefix->first;
                break;
            }
        }
    }

    QList<MarginTick> out;
    // Overdue: the first due date before today of an open task (the renderer's crimson chip).
    if (open && today.isValid()) {
        for (const markdown::Token &tok : tokens) {
            const bool due =
                    tok.kind == TokenKind::Due || (tok.kind == TokenKind::Planning && tok.field == TokenKind::Due);
            if (!due || !tok.date.isValid() || tok.date >= today)
                continue;
            const int days = int(tok.date.daysTo(today));
            MarginTick tick;
            tick.kind = MarginTick::Kind::Overdue;
            tick.label =
                    QCoreApplication::translate("brulion::editor::BlockMargin", "−%1 d", "the margin: overdue by days")
                            .arg(days);
            tick.description = QCoreApplication::translate("brulion::editor::BlockMargin",
                                                           "Overdue by %n day(s), due %1", nullptr, days)
                                       .arg(dates::formatHuman(tok.spec(), locale, today));
            tick.link = range(u"date:", tok.from, tok.to);
            out.append(tick);
            break;
        }
    }
    // A reminder: the next one to ring (the earliest from today on), else the latest one past.
    if (!closed) {
        std::optional<std::pair<DateSpec, const markdown::Token *>> chosen;
        const auto when = [](const DateSpec &s) { return std::pair(s.date, s.time.value_or(QTime(0, 0))); };
        const auto upcoming = [&today](const DateSpec &s) { return !today.isValid() || s.date >= today; };
        for (const markdown::Token &tok : tokens) {
            if ((tok.kind != TokenKind::Reminder && tok.kind != TokenKind::ReminderCompat) || !tok.date.isValid())
                continue;
            const DateSpec at = nextOf(tok.spec(), rule, today);
            bool better = !chosen;
            if (chosen) {
                const DateSpec &best = chosen->first;
                if (upcoming(at) != upcoming(best))
                    better = upcoming(at);
                else
                    better = upcoming(at) ? when(at) < when(best) : when(best) < when(at);
            }
            if (better)
                chosen = std::pair(at, &tok);
        }
        if (chosen) {
            const markdown::Token &tok = *chosen->second;
            MarginTick tick;
            tick.kind = MarginTick::Kind::Reminder;
            tick.alarm = tok.alarm;
            tick.label = marginReminderLabel(chosen->first, today, locale);
            const QString human = dates::formatHuman(chosen->first, locale, today);
            tick.description =
                    tok.alarm ? QCoreApplication::translate("brulion::editor::BlockMargin", "Alarm %1").arg(human)
                              : QCoreApplication::translate("brulion::editor::BlockMargin", "Reminder %1").arg(human);
            tick.link = range(u"reminder:", tok.from, tok.to);
            out.append(tick);
        }
    }
    return out;
}

QVariantList marginTicksVariant(const QList<MarginTick> &ticks)
{
    QVariantList out;
    out.reserve(ticks.size());
    for (const MarginTick &t : ticks)
        out.append(QVariantMap{{u"kind"_s, marginTickKindName(t.kind)},
                               {u"label"_s, t.label},
                               {u"description"_s, t.description},
                               {u"link"_s, t.link},
                               {u"alarm"_s, t.alarm}});
    return out;
}

QString marginTickNames(const QVariantList &ticks)
{
    QStringList names;
    for (const QVariant &t : ticks) {
        const QString d = t.toMap().value(u"description"_s).toString();
        if (!d.isEmpty())
            names.append(d);
    }
    return names.join(u"; "_s);
}

} // namespace brulion::editor
