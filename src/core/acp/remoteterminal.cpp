#include "acp/remoteterminal.h"

#include <QJsonValue>

#include <algorithm>
#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::acp {

namespace {

/// A whole number within 1…max, else nullopt.
std::optional<int> countOf(const QJsonValue &v, int max)
{
    if (!v.isDouble())
        return std::nullopt;
    const double d = v.toDouble();
    if (d != std::floor(d) || d < 1 || d > max)
        return std::nullopt;
    return int(d);
}

} // namespace

QJsonObject TerminalSize::toJson() const
{
    return QJsonObject{{u"columns"_s, columns}, {u"rows"_s, rows}};
}

std::optional<TerminalSize> TerminalSize::fromJson(const QJsonObject &o)
{
    const std::optional<int> columns = countOf(o.value(u"columns"_s), MaxTerminalColumns);
    const std::optional<int> rows = countOf(o.value(u"rows"_s), MaxTerminalRows);
    if (!columns || !rows)
        return std::nullopt;
    return TerminalSize{*columns, *rows};
}

QJsonObject RemoteTerminalOpen::toJson() const
{
    QJsonObject o = TerminalSize{columns, rows}.toJson();
    if (!worktree.isEmpty())
        o.insert(u"worktree"_s, worktree);
    return o;
}

std::optional<RemoteTerminalOpen> RemoteTerminalOpen::fromJson(const QJsonObject &o)
{
    const QJsonValue worktree = o.value(u"worktree"_s);
    if (!worktree.isUndefined() && !worktree.isString())
        return std::nullopt;
    RemoteTerminalOpen open{worktree.toString()};
    if (o.contains(u"columns"_s) || o.contains(u"rows"_s)) {
        const std::optional<TerminalSize> size = TerminalSize::fromJson(o);
        if (!size)
            return std::nullopt;
        open.columns = size->columns;
        open.rows = size->rows;
    }
    return open;
}

void TerminalBacklog::append(const QByteArray &bytes)
{
    m_bytes.append(bytes);
    if (const qsizetype over = m_bytes.size() - m_limit; over > 0) {
        m_bytes.remove(0, over);
        m_start += over;
    }
}

TerminalBacklog::Slice TerminalBacklog::since(qint64 from, qsizetype max) const
{
    const qint64 at = std::clamp(from, m_start, end());
    const QByteArray data = m_bytes.mid(qsizetype(at - m_start), max);
    return Slice{at, data, at + data.size()};
}

} // namespace brulion::acp
