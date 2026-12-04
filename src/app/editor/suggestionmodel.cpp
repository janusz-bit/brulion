#include "suggestionmodel.h"

#include "blocktext.h"
#include "editorhost.h"
#include "util/unicode.h"

#include "dates/format.h"
#include "dates/local.h"
#include "dates/natural.h"
#include "markdown/journal.h"
#include "text/text.h"
#include "util/paths.h"

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

QVariantMap item(const QString &kind, const QString &title, const QString &subtitle, const QString &icon,
                 const QString &insertText)
{
    return {{u"kind"_s, kind},         {u"title"_s, title},  {u"subtitle"_s, subtitle}, {u"icon"_s, icon},
            {u"insertText"_s, insertText}, {u"hint"_s, QString()}, {u"command"_s, QString()}, {u"path"_s, QString()},
            {u"line"_s, -1},           {u"blockId"_s, QString()}};
}

} // namespace

SuggestionModel::SuggestionModel(QObject *parent) : QAbstractListModel(parent) {}

int SuggestionModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_items.size());
}

QHash<int, QByteArray> SuggestionModel::roleNames() const
{
    // Also the keys of an item's map (item()): data() reads them on every call.
    static const QHash<int, QByteArray> names{
            {TitleRole, "title"}, {SubtitleRole, "subtitle"}, {IconRole, "icon"},       {InsertTextRole, "insertText"},
            {KindRole, "kind"},   {HintRole, "hint"},         {CommandRole, "command"}, {PathRole, "path"},
            {LineRole, "line"},   {BlockIdRole, "blockId"}};
    return names;
}

QVariant SuggestionModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_items.size())
        return {};
    if (role == Qt::DisplayRole)
        role = TitleRole;
    const QByteArray name = roleNames().value(role);
    return name.isEmpty() ? QVariant() : m_items.at(index.row()).toMap().value(QString::fromLatin1(name));
}

void SuggestionModel::setHost(EditorHost *host)
{
    if (m_host == host)
        return;
    if (m_host)
        disconnect(m_host, nullptr, this, nullptr);
    m_host = host;
    if (m_host)
        connect(m_host, &EditorHost::indexChanged, this, [this] {
            if (!m_mode.isEmpty()) // (closed: nothing to show)
                refresh();
        });
    Q_EMIT hostChanged();
    refresh();
}

template<typename T>
void SuggestionModel::setAndRefresh(T &member, const T &value, void (SuggestionModel::*changed)())
{
    if (member == value)
        return;
    member = value;
    Q_EMIT(this->*changed)();
    refresh();
}

void SuggestionModel::setMode(const QString &mode)
{
    setAndRefresh(m_mode, mode, &SuggestionModel::modeChanged);
}

void SuggestionModel::setFilter(const QString &filter)
{
    setAndRefresh(m_filter, filter, &SuggestionModel::filterChanged);
}

void SuggestionModel::setToken(const QString &token)
{
    setAndRefresh(m_token, token, &SuggestionModel::tokenChanged);
}

void SuggestionModel::setLocale(const QString &locale)
{
    setAndRefresh(m_locale, dates::uiLocaleOr(locale), &SuggestionModel::localeChanged);
}

void SuggestionModel::setNow(const QString &now)
{
    setAndRefresh(m_fixedNow, now, &SuggestionModel::nowChanged);
}

void SuggestionModel::setCurrentPath(const QString &path)
{
    if (m_currentPath == path)
        return;
    m_currentPath = path;
    Q_EMIT currentPathChanged();
}

void SuggestionModel::setLimit(int limit)
{
    setAndRefresh(m_limit, std::max(1, limit), &SuggestionModel::limitChanged);
}

void SuggestionModel::setExtensionItems(const QVariantList &items)
{
    if (m_extensionItems == items)
        return;
    m_extensionItems = items;
    Q_EMIT extensionItemsChanged();
    if (m_mode == u"slash") // (other lists do not show them)
        refresh();
}

QVariantMap SuggestionModel::detect(const QString &text, int cursor) const
{
    return completionTriggerAt(text, cursor).toMap();
}

void SuggestionModel::setTrigger(const QVariantMap &trigger)
{
    const QString mode = trigger.value(u"mode"_s).toString();
    const QString filter = trigger.value(u"filter"_s).toString();
    const QString token = trigger.value(u"token"_s).toString();
    const bool modeChange = mode != m_mode;
    const bool filterChange = filter != m_filter;
    const bool tokenChange = token != m_token;
    if (!modeChange && !filterChange && !tokenChange)
        return;
    m_mode = mode;
    m_filter = filter;
    m_token = token;
    if (modeChange)
        Q_EMIT modeChanged();
    if (filterChange)
        Q_EMIT filterChanged();
    if (tokenChange)
        Q_EMIT tokenChanged();
    refresh();
}

void SuggestionModel::clear()
{
    setTrigger(QVariantMap());
}

QVariantMap SuggestionModel::get(int row) const
{
    return row >= 0 && row < m_items.size() ? m_items[row].toMap() : QVariantMap();
}

void SuggestionModel::refresh()
{
    QVariantList items;
    if (m_mode == u"pages")
        items = pageItems();
    else if (m_mode == u"blocks")
        items = blockItems();
    else if (m_mode == u"tags")
        items = tagItems();
    else if (m_mode == u"slash")
        items = slashItems();
    else if (m_mode == u"date")
        items = dateItems();
    else if (m_mode == u"templates")
        items = templateItems();
    else if (m_mode == u"macros")
        items = macroItems();
    // "Create page" ends the list on top of `limit` matches; Enter takes the first row. The slash
    // commands are never capped: a fixed list of light rows (the popup builds only those in view),
    // each reachable by scrolling, a bare "/" included.
    const bool create = !items.isEmpty() && items.constLast().toMap().value(u"kind"_s).toString() == u"create";
    if (m_mode != u"slash" && items.size() > m_limit + (create ? 1 : 0)) {
        const QVariant createItem = create ? items.takeLast() : QVariant();
        items.resize(m_limit);
        if (create)
            items.append(createItem);
    }
    const int defaultIndex = 0;
    if (items == m_items && defaultIndex == m_defaultIndex)
        return;
    const qsizetype oldCount = m_items.size();
    const bool defaultChange = defaultIndex != m_defaultIndex;
    beginResetModel();
    m_items = std::move(items);
    m_defaultIndex = defaultIndex;
    endResetModel();
    if (oldCount != m_items.size())
        Q_EMIT countChanged();
    if (defaultChange)
        Q_EMIT defaultIndexChanged();
}

QDateTime SuggestionModel::currentDateTime() const
{
    if (!m_fixedNow.isEmpty()) {
        if (const auto spec = dates::parseDateSpec(m_fixedNow))
            return spec->toLocalDateTime();
    }
    return QDateTime::currentDateTime();
}

QVariantList SuggestionModel::pageItems() const
{
    QVariantList out;
    if (!m_host)
        return out;
    const QString typed = m_filter.trimmed();
    // Compared as the search does: case, diacritics and runs of spaces ("Remont  kuchni") aside.
    const auto key = [](const QString &s) { return text::foldKey(s.simplified()); };
    const QString typedKey = key(typed);
    // A link that already reaches a page or file ("Projekty/Remont kuchni", one ranked below the
    // limit) creates nothing either.
    bool exact = !typed.isEmpty() && !m_host->resolveLink(typed, m_currentPath).isEmpty();
    for (const QVariantList pages = m_host->suggestPages(typed, m_limit); const QVariant &v : pages) {
        const QVariantMap p = v.toMap();
        const QString title = p.value(u"title"_s).toString();
        const QString alias = p.value(u"alias"_s).toString();
        const QString path = p.value(u"path"_s).toString();
        QString folder = p.value(u"folder"_s).toString();
        if (folder.isEmpty())
            folder = paths::dirname(path);
        if (key(title) == typedKey || (!alias.isEmpty() && key(alias) == typedKey)
            || (!path.isEmpty() && key(paths::stripMarkdownExtension(path)) == typedKey))
            exact = true;
        // The title alone may name another page of that name (the shortest path wins, docs/SYNTAX.md
        // §2): then the link names this one by its shortest unique path ("Projekty/Dom").
        QString target = path.isEmpty() ? title : m_host->linkTarget(path, m_currentPath);
        if (target.isEmpty())
            target = title;
        QVariantMap it = alias.isEmpty()
                                 ? item(u"page"_s, title, folder, u"file-text"_s, target)
                                 : item(u"alias"_s, alias, u"→ "_s + title, u"file-text"_s, target + u'|' + alias);
        it[u"path"_s] = path;
        out.append(it);
    }
    // Last, under the matches (refresh() keeps it on top of `limit` of them): an exact or prefix
    // match ranks above it, so the highlighted row and the list's order agree (docs/UX-BENCHMARK.md
    // "Round 2": the judges read "Create page" above the match as an invitation to a duplicate).
    if (!typed.isEmpty() && !exact)
        out.append(item(u"create"_s, typed, tr("New page"), u"plus"_s, typed));
    return out;
}

QVariantList SuggestionModel::blockItems() const
{
    QVariantList out;
    if (!m_host)
        return out;
    for (const QVariantList blocks = m_host->suggestBlocks(m_filter.trimmed(), m_limit); const QVariant &v : blocks) {
        const QVariantMap b = v.toMap();
        const QString path = b.value(u"path"_s).toString();
        QString t = b.value(u"text"_s).toString().simplified();
        if (t.size() > 90)
            t = t.left(89) + u'…';
        QVariantMap it = item(u"block"_s, t, paths::pageTitle(path), u"link"_s, QString());
        it[u"path"_s] = path;
        it[u"line"_s] = b.value(u"line"_s, -1).toInt();
        it[u"blockId"_s] = b.value(u"blockId"_s).toString();
        out.append(it);
    }
    return out;
}

QVariantList SuggestionModel::macroItems() const
{
    // The macros the extensions offer (docs/SYNTAX.md §13 "Macros"): `{{ext:silownia/rekord …}}`.
    QVariantList out;
    if (!m_host)
        return out;
    QString typed = m_filter.trimmed();
    if (typed.startsWith(u"ext:", Qt::CaseInsensitive))
        typed = typed.mid(4);
    for (const QVariant &v : m_host->suggestMacros(typed, m_limit)) {
        const QVariantMap m = v.toMap();
        QVariantMap it = item(u"macro"_s, m.value(u"title"_s).toString(), m.value(u"subtitle"_s).toString(),
                              m.value(u"icon"_s, u"puzzle"_s).toString(), m.value(u"insertText"_s).toString());
        it[u"hint"_s] = m.value(u"hint"_s).toString();
        out.append(it);
    }
    return out;
}

QVariantList SuggestionModel::tagItems() const
{
    QVariantList out;
    if (!m_host)
        return out;
    const QString typed = unicode::nfc(m_filter.trimmed());
    // Tags in use and pages (a tag names a page, docs/SYNTAX.md §3); the one already typed out
    // (in any letter case) has nothing to complete.
    for (const QVariantList tags = m_host->suggestTags(m_filter.trimmed(), m_limit); const QVariant &v : tags) {
        const QVariantMap t = v.toMap();
        const QString tag = t.value(u"tag"_s).toString();
        if (tag.isEmpty() || unicode::nfc(tag).compare(typed, Qt::CaseInsensitive) == 0)
            continue;
        const int count = t.value(u"count"_s).toInt();
        const QString path = t.value(u"path"_s).toString();
        const QString title = t.value(u"title"_s).toString();
        QString subtitle;
        QString icon = u"hash"_s;
        if (t.value(u"kind"_s).toString() == u"page") {
            const QString folder = t.value(u"folder"_s).toString();
            subtitle = folder.isEmpty() ? tr("Page") : tr("Page in %1").arg(folder);
            icon = u"file-text"_s;
        } else {
            subtitle = count > 0 ? tr("%n block(s)", "", count) : QString();
            // The page the tag opens, when its name says something else (an alias, a folder).
            if (!title.isEmpty() && title.compare(paths::basename(tag), Qt::CaseInsensitive) != 0)
                subtitle += (subtitle.isEmpty() ? u"→ "_s : u" · → "_s) + title;
        }
        QVariantMap it = item(u"tag"_s, u"#"_s + tag, subtitle, icon, tag);
        it[u"path"_s] = path;
        out.append(it);
    }
    return out;
}

namespace {

/// "View: " of an extension's view in the slash menu, in the UI language.
QString viewItemPrefix(dates::UiLocale locale)
{
    switch (locale) {
    case dates::UiLocale::Polish:
        return u"Widok: "_s;
    case dates::UiLocale::German:
        return u"Ansicht: "_s;
    case dates::UiLocale::English:
        break;
    }
    return u"View: "_s;
}

} // namespace

QVariantList SuggestionModel::slashItems() const
{
    QVariantList out;
    QList<int> ranks; // of the commands in `out`
    for (const auto commands = filterSlashCommands(m_filter); const SlashCommand *c : commands) {
        // Subtitle: what the command writes ("⏰ data godzina"), not the name in another language.
        QVariantMap it = item(u"command"_s, c->name(m_locale), c->syntax(m_locale), c->icon, QString());
        it[u"hint"_s] = c->hint;
        it[u"command"_s] = c->id;
        out.append(it);
        ranks.append(slashCommandRank(*c, m_filter));
    }
    // The extensions' own items (brulion.app.contribute("slash", …)): by their labels, ranked as the
    // commands' names are (at the start, at a word's start, anywhere), or by the extension's title
    // — the subtitle — as a command's keyword; among the commands of the same rank, after them.
    // Accepting one inserts its Markdown or runs its command on the block
    // (PageController::applySlashContribution: "ext:<extension>/<id>").
    QList<std::pair<int, QVariantMap>> extensionItems;
    for (const QVariant &v : m_extensionItems) {
        const QVariantMap c = v.toMap();
        const QString label = c.value(u"label"_s).toString();
        const QString title = c.value(u"title"_s).toString();
        int rank = slashMatchRank(label, m_filter);
        if (rank < 0 && slashMatchRank(title, m_filter) >= 0)
            rank = 3;
        if (label.isEmpty() || rank < 0)
            continue;
        const QString icon = c.value(u"icon"_s).toString();
        QVariantMap it =
                item(u"command"_s, label, title, icon.isEmpty() ? u"puzzle"_s : icon, c.value(u"insert"_s).toString());
        it[u"command"_s] = QString(u"ext:"_s + c.value(u"extension"_s).toString() + u'/' + c.value(u"id"_s).toString());
        it[u"extension"_s] = c.value(u"extension"_s).toString();
        it[u"itemId"_s] = c.value(u"id"_s).toString();
        extensionItems.append({rank, it});
    }
    std::ranges::stable_sort(extensionItems, [](const auto &a, const auto &b) { return a.first < b.first; });
    qsizetype at = 0; // where the next one goes: after the commands ranked as high
    for (const auto &[rank, it] : std::as_const(extensionItems)) {
        while (at < ranks.size() && ranks[at] <= rank)
            ++at;
        out.insert(at, it);
        ranks.insert(at, rank);
        ++at;
    }
    // The views of extensions, each a ```view block (docs/SYNTAX.md §13 "View blocks"): offered by
    // their titles, and all of them for "view" / "widok" / "ansicht".
    if (m_host) {
        const QString typed = text::foldKey(m_filter).simplified();
        const bool all = !typed.isEmpty()
                         && (QStringLiteral("view").startsWith(typed) || QStringLiteral("widok").startsWith(typed)
                             || QStringLiteral("ansicht").startsWith(typed));
        for (const QVariant &v : m_host->embeddableViews()) {
            const QVariantMap view = v.toMap();
            const QString title = view.value(u"title"_s).toString();
            if (!typed.isEmpty() && !all && !text::foldKey(title).contains(typed))
                continue;
            QVariantMap it = item(
                    u"command"_s, viewItemPrefix(m_locale) + title,
                    u"```view "_s + view.value(u"source"_s).toString(), view.value(u"icon"_s).toString(), QString());
            it[u"command"_s] = QString(u"view:"_s + view.value(u"source"_s).toString());
            out.append(it);
        }
    }
    return out;
}

QVariantList SuggestionModel::dateItems() const
{
    QVariantList out;
    const QDateTime now = currentDateTime();
    const VaultConfig config = vaultConfigFromMap(m_host ? m_host->vaultConfig() : QVariantMap());
    const dates::UiLocale locale = m_locale;
    const bool reminderToken = m_token.startsWith(u"⏰");
    const bool at = m_token == u"@";

    const auto addSpec = [&](DateSpec spec, const QString &phrase) {
        if (reminderToken && !spec.time)
            spec.time = config.defaultReminderTime;
        const QString value = spec.toString();
        const QString human = dates::formatHuman(spec, locale, now.date());
        const QString weekday = dates::formatDateShort(spec.date, locale, now.date().year());
        const QString subtitle = human == weekday || human.startsWith(weekday) ? human : human + u" · "_s + weekday;
        if (at) {
            const QString journal =
                    u"[["_s + paths::pageTitle(markdown::journalPathForDate(spec.date, config)) + u"]]"_s;
            QVariantMap j = item(u"journal"_s, journal, subtitle, u"book-open"_s, journal);
            j[u"hint"_s] = phrase;
            out.append(j);
            out.append(item(u"date"_s, value, subtitle, u"calendar"_s, u"📅 "_s + value));
            if (spec.time)
                out.append(item(u"reminder"_s, u"⏰ "_s + value, subtitle, u"bell"_s, u"⏰ "_s + value));
            return;
        }
        QVariantMap d = item(u"date"_s, value, subtitle, reminderToken ? u"bell"_s : u"calendar"_s, value);
        d[u"hint"_s] = phrase;
        out.append(d);
    };

    const QString phrase = m_filter.trimmed();
    if (!phrase.isEmpty()) {
        if (const auto found = dates::parseNaturalDate(phrase, now, config.weekStartsOn, locale);
            found && found->start == 0 && found->length == phrase.size()) {
            addSpec(found->spec, phrase);
            return out;
        }
    }
    if (at && phrase.isEmpty())
        return out; // "@" alone: wait for a phrase (e-mail addresses, mentions)
    // Suggestions: common phrases matching what was typed so far.
    const QStringList phrases = m_locale == dates::UiLocale::Polish
                                        ? QStringList{u"dziś"_s,           u"jutro"_s,      u"pojutrze"_s,
                                                      u"w poniedziałek"_s, u"za tydzień"_s, u"za 2 godziny"_s}
                                        : QStringList{u"today"_s,       u"tomorrow"_s,  u"day after tomorrow"_s,
                                                      u"next monday"_s, u"next week"_s, u"in 2 hours"_s};
    const QString key = text::foldKey(phrase);
    for (const QString &p : phrases) {
        if (!key.isEmpty() && !text::foldKey(p).startsWith(key))
            continue;
        if (!reminderToken && p.contains(u'2'))
            continue; // hours only make sense for reminders
        if (const auto found = dates::parseNaturalDate(p, now, config.weekStartsOn, locale))
            addSpec(found->spec, p);
    }
    return out;
}

QVariantList SuggestionModel::templateItems() const
{
    QVariantList out;
    if (!m_host)
        return out;
    const QString key = text::foldKey(m_filter.trimmed());
    for (const QVariantList templates = m_host->templates(); const QVariant &v : templates) {
        const QVariantMap t = v.toMap();
        const QString title = t.value(u"title"_s).toString();
        if (!key.isEmpty() && !text::foldKey(title).contains(key))
            continue;
        const QString path = t.value(u"path"_s).toString();
        QVariantMap it = item(u"template"_s, title, path, u"sparkles"_s, QString());
        it[u"path"_s] = path;
        out.append(it);
    }
    return out;
}

} // namespace brulion::editor
