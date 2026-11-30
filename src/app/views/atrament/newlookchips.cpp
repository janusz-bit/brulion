#include "newlookchips.h"

#include "pageicons.h"
#include "renderedspans.h"

#include <QCoreApplication>
#include <QHash>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using editor::atr::u16View;
using namespace Qt::StringLiterals;

QString newChipIcon(const QString &kind, bool alarm, const QString &priority)
{
    if (kind == u"reminder" || kind == u"alarm")
        return alarm || kind == u"alarm" ? u"bell"_s : u"alarm-clock"_s;
    if (kind == u"priority")
        return priority == u"low" || priority == u"lowest" ? u"arrow-down"_s : u"arrow-up"_s;
    static const QHash<QString, QString> icons{{u"due"_s, u"calendar"_s},       {u"overdue"_s, u"calendar"_s},
                                               {u"scheduled"_s, u"hourglass"_s}, {u"start"_s, u"calendar-clock"_s},
                                               {u"recurrence"_s, u"repeat"_s},   {u"done"_s, u"check"_s}};
    return icons.value(kind);
}

ChipColors newChipColors(const QString &kind, bool danger, const ChipInks &inks)
{
    if (danger || kind == u"overdue")
        return inks.danger;
    if (kind == u"reminder" || kind == u"alarm")
        return inks.reminder;
    return {inks.neutral.background, kind == u"priority" ? inks.ink : inks.neutral.text};
}

QString priorityWord(const QString &priority)
{
    static const QHash<QString, const char *> words{{u"highest"_s, QT_TRANSLATE_NOOP("TasksRow", "Highest")},
                                                     {u"high"_s, QT_TRANSLATE_NOOP("TasksRow", "High")},
                                                     {u"medium"_s, QT_TRANSLATE_NOOP("TasksRow", "Medium")},
                                                     {u"low"_s, QT_TRANSLATE_NOOP("TasksRow", "Low")},
                                                     {u"lowest"_s, QT_TRANSLATE_NOOP("TasksRow", "Lowest")}};
    const char *word = words.value(priority, nullptr);
    return word ? QCoreApplication::translate("TasksRow", word) : QString();
}

at::Div newChip(const QString &text, const QString &icon, const ChipColors &colors, bool strong, const ChipShape &shape)
{
    at::Div pill = at::div()
                           .relative()
                           .h(shape.height)
                           .flexRow()
                           .itemsCenter()
                           .gap(4)
                           .pl(icon.isEmpty() ? 8 : 6)
                           .pr(8)
                           .roundedFull()
                           .whitespaceNowrap()
                           .flexShrink0()
                           .textSize(shape.textSize)
                           .fontWeight(strong ? at::FontWeight::SemiBold : at::FontWeight::Medium)
                           .bg(colors.background)
                           .textColor(colors.text);
    if (!shape.family.empty())
        std::move(pill).fontFamily(shape.family);
    if (!icon.isEmpty())
        std::move(pill).child(editor::atr::iconElement(icon, shape.iconSize, colors.text));
    if (!text.isEmpty())
        std::move(pill).child(at::text(u16View(text)));
    return pill;
}

at::Div chipFlow()
{
    return at::div().flex1().minW(0).flexRow().flexWrap().itemsCenter().gapX(6).gapY(4);
}

} // namespace brulion::views::atr
