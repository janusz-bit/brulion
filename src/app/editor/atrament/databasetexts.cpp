#include "databasetexts.h"

#include <QCoreApplication>

#include <iterator>

namespace brulion::editor::atr {

using namespace Qt::StringLiterals;

namespace {

QString translated(const char *context, const char *text, int n = -1)
{
    return QCoreApplication::translate(context, text, nullptr, n);
}

} // namespace

DatabaseNotice databaseNotice(const ViewFacts &f)
{
    if (!f.ready)
        return {};
    if (!f.ok)
        return {f.error.isEmpty() ? translated("DatabaseView", "This view cannot be shown.") : f.error, true};
    if (!f.problems.isEmpty())
        return {f.problems.join(u'\n') + (f.notice.isEmpty() ? QString() : u'\n' + f.notice)};
    if (!f.notice.isEmpty())
        return {f.notice};
    if (!f.empty)
        return {};
    return {f.complete ? translated("DatabaseView", "Nothing matches this view.")
                       : translated("DatabaseView", "Nothing yet — the notebook is still being indexed.")};
}

QString databaseCount(const ViewCount &c)
{
    if (!c.ok)
        return {};
    const QString what = c.tasks ? translated("DatabaseView", "%n task(s)", c.shown) : translated("DatabaseView", "%n row(s)", c.shown);
    if (c.total <= c.shown || c.calendar)
        return what;
    return translated("DatabaseView", "%1 of %2").arg(what).arg(c.total);
}

QString databaseTitle(const QStringList &names, int index, const QString &kind)
{
    return names.value(index, databaseKindLabel(kind));
}

namespace {

// A layout's words and icon (DatabaseView's kindLabel, kindIcon); a table's for any other kind.
struct KindLook {
    const char *kind;
    const char *label;
    const char16_t *icon;
};
constexpr KindLook kKinds[] = {{"board", "Board", u"kanban"},
                               {"gallery", "Gallery", u"layout-grid"},
                               {"calendar", "Calendar", u"calendar"},
                               {"list", "List", u"list"},
                               {"table", "Table", u"table"}};

const KindLook &kindLook(const QString &kind)
{
    for (const KindLook &k : kKinds)
        if (kind == QLatin1StringView(k.kind))
            return k;
    return kKinds[std::size(kKinds) - 1];
}

} // namespace

QString databaseKindLabel(const QString &kind)
{
    return translated("DatabaseView", kindLook(kind).label);
}

QString databaseKindIcon(const QString &kind)
{
    return QString::fromUtf16(kindLook(kind).icon);
}

QString queryBlockLabel(const QString &language)
{
    if (language == u"base")
        return translated("QueryBlockView", "Base");
    return language == u"dataview" ? translated("QueryBlockView", "Dataview") : translated("QueryBlockView", "Query");
}

} // namespace brulion::editor::atr
