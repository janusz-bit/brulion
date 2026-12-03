#include "acp/models.h"

#include <QHash>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::acp {

ModelName modelName(const Choice &choice)
{
    const QString name = choice.name.trimmed().isEmpty() ? choice.value : choice.name.trimmed();
    if (!choice.group.trimmed().isEmpty())
        return {choice.group.trimmed(), name};
    // A provider's id before the value's first "/" ("opencode-go/kimi-k3"): the name says the
    // provider's own name the same way ("OpenCode Go/Kimi K3").
    const qsizetype idEnd = choice.value.indexOf(u'/');
    if (idEnd <= 0 || idEnd == choice.value.size() - 1)
        return {{}, name};
    QString named = name;
    // (What precedes a " / " is no part of the provider's name: OpenCode's "Default / OpenCode/…".)
    if (const qsizetype prefix = named.lastIndexOf(u" / "_s); prefix >= 0)
        named = named.mid(prefix + 3).trimmed();
    const qsizetype slash = named.indexOf(u'/');
    if (slash > 0 && slash < named.size() - 1) {
        const QString provider = named.left(slash).trimmed();
        const QString own = named.mid(slash + 1).trimmed();
        if (!provider.isEmpty() && !own.isEmpty())
            return {provider, own};
    }
    // The name says no provider: the value's id is the heading, the name stays as it is.
    return {choice.value.left(idEnd), name};
}

namespace {

bool matches(const QStringList &words, const ModelName &name, const Choice &choice)
{
    const QString text = name.provider + u' ' + name.name + u' ' + choice.value;
    for (const QString &word : words) {
        if (!text.contains(word, Qt::CaseInsensitive))
            return false;
    }
    return true;
}

} // namespace

QList<ModelRow> modelRows(const ConfigOption &option, const QString &query, const QStringList &toggled)
{
    QList<ModelRow> rows;
    if (option.boolean)
        return rows;
    const QString current = option.current.toString();
    const QStringList words = query.simplified().split(u' ', Qt::SkipEmptyParts);
    const bool searching = !words.isEmpty();

    QList<ModelName> names;
    names.reserve(option.choices.size());
    QStringList providers; // in the agent's order, each once
    for (const Choice &c : option.choices) {
        names.append(modelName(c));
        const QString &provider = names.last().provider;
        if (!provider.isEmpty() && !providers.contains(provider))
            providers.append(provider);
    }
    const auto modelRow = [&](qsizetype i) {
        const Choice &c = option.choices.at(i);
        ModelRow row;
        row.provider = names.at(i).provider;
        row.value = c.value;
        row.name = names.at(i).name;
        row.description = c.description;
        row.current = c.value == current;
        return row;
    };

    const bool headings = providers.size() >= 2 && option.choices.size() > ModelHeadingsFrom;
    if (!headings) {
        for (qsizetype i = 0; i < option.choices.size(); ++i) {
            if (!searching || matches(words, names.at(i), option.choices.at(i)))
                rows.append(modelRow(i));
        }
        return rows;
    }

    // The models of no provider first, without a heading; then each provider's under its own.
    QHash<QString, QList<qsizetype>> byProvider;
    for (qsizetype i = 0; i < option.choices.size(); ++i) {
        if (searching && !matches(words, names.at(i), option.choices.at(i)))
            continue;
        if (names.at(i).provider.isEmpty())
            rows.append(modelRow(i));
        else
            byProvider[names.at(i).provider].append(i);
    }
    for (const QString &provider : std::as_const(providers)) {
        const QList<qsizetype> models = byProvider.value(provider);
        if (models.isEmpty())
            continue;
        ModelRow heading;
        heading.heading = true;
        heading.provider = provider;
        heading.name = provider;
        heading.count = int(models.size());
        heading.current = std::ranges::any_of(models, [&](qsizetype i) { return option.choices.at(i).value == current; });
        heading.open = searching || (heading.current != toggled.contains(provider));
        rows.append(heading);
        if (heading.open) {
            for (qsizetype i : models)
                rows.append(modelRow(i));
        }
    }
    return rows;
}

} // namespace brulion::acp
