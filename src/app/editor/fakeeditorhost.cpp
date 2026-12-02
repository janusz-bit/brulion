#include "fakeeditorhost.h"

#include "markdown/logbook.h"
#include "util/unicode.h"

#include "blocktext.h"

#include "dataview/dataview.h"
#include "dates/local.h"
#include "index/query.h"
#include "index/vaultindex.h"
#include "markdown/edit.h"
#include "markdown/frontmatter.h"
#include "markdown/inline.h"
#include "markdown/parse.h"
#include "markdown/properties.h"
#include "notebook/json.h"
#include "notebook/views.h"
#include "text/text.h"
#include "util/paths.h"
#include "webpicture/webpicture.h"

#include <QBuffer>
#include <QDateTime>
#include <QFile>
#include <QFileInfo>
#include <QImage>
#include <QLinearGradient>
#include <QPainter>
#include <QPainterPath>
#include <QRadialGradient>
#include <QSet>
#include <QTextDocument>
#include <QTimer>

#include <algorithm>
#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::editor {

namespace {

/// A calm sketch-like picture for the sample image embed (no external files needed).
QByteArray sampleImagePng()
{
    QImage img(720, 360, QImage::Format_ARGB32_Premultiplied);
    QPainter p(&img);
    p.setRenderHint(QPainter::Antialiasing);
    QLinearGradient sky(0, 0, 0, 360);
    sky.setColorAt(0, QColor(u"#9fc3e6"_s));
    sky.setColorAt(1, QColor(u"#fbf7ee"_s));
    p.fillRect(img.rect(), sky);
    QRadialGradient sun(560, 110, 70);
    sun.setColorAt(0, QColor(u"#f2b33d"_s));
    sun.setColorAt(1, QColor(242, 179, 61, 0));
    p.setBrush(sun);
    p.setPen(Qt::NoPen);
    p.drawEllipse(QPointF(560, 110), 70, 70);
    // Floor plan of a bathroom: tiles (hexagons) and fixtures.
    p.setBrush(QColor(u"#f3eee2"_s));
    p.setPen(QPen(QColor(u"#1f2430"_s), 3));
    p.drawRoundedRect(QRectF(60, 60, 380, 250), 10, 10);
    p.setPen(QPen(QColor(u"#cdc2ab"_s), 1.2));
    for (int row = 0; row < 9; ++row) {
        for (int col = 0; col < 14; ++col) {
            const double r = 14;
            const double x = 80 + col * r * 1.75 + (row % 2) * r * 0.875;
            const double y = 80 + row * r * 1.5;
            if (x > 425 || y > 295)
                continue;
            QPainterPath hex;
            for (int k = 0; k < 6; ++k) {
                const double a = (60.0 * k + 30.0) * 3.14159265 / 180.0;
                const QPointF pt(x + r * std::cos(a), y + r * std::sin(a));
                if (k == 0)
                    hex.moveTo(pt);
                else
                    hex.lineTo(pt);
            }
            hex.closeSubpath();
            p.drawPath(hex);
        }
    }
    p.setPen(QPen(QColor(u"#1f2430"_s), 2.5));
    p.setBrush(QColor(u"#fffdf7"_s));
    p.drawRoundedRect(QRectF(80, 80, 120, 70), 30, 30);   // bathtub
    p.drawEllipse(QRectF(360, 230, 56, 56));               // shower
    p.drawRoundedRect(QRectF(260, 80, 70, 50), 14, 14);     // sink
    p.setPen(QPen(QColor(u"#e2574c"_s), 3));
    p.drawLine(QPointF(60, 330), QPointF(440, 330));
    p.drawLine(QPointF(60, 322), QPointF(60, 338));
    p.drawLine(QPointF(440, 322), QPointF(440, 338));
    p.end();
    QByteArray bytes;
    QBuffer buffer(&bytes);
    if (!buffer.open(QIODevice::WriteOnly) || !img.save(&buffer, "PNG"))
        return {};
    return bytes;
}

/// The shell's QueryHost item shapes (editor/queryhost.h): the command line's JSON of each item, as
/// the shell's Workspace gives them (notebook::queryItemJson).
QVariantList queryItemMaps(const QList<QueryItem> &items, const VaultIndex &index)
{
    QVariantList out;
    out.reserve(items.size());
    for (const QueryItem &item : items)
        out.append(notebook::queryItemJson(index, item).toVariantMap());
    return out;
}

/// A query's result `out` (nothing found yet) with the `error` that stopped it.
QVariantMap failedQuery(QVariantMap out, const QString &error)
{
    out.insert(u"error"_s, error);
    return out;
}

/// The fixed clock FakeEditorHost::now ("YYYY-MM-DD HH:mm") as local time; the real one when unset.
QDateTime clockTime(const QString &now)
{
    if (const auto spec = dates::parseDateSpec(now))
        return spec->toLocalDateTime();
    return QDateTime::currentDateTime();
}

/// The aliases a note's frontmatter gives it (`aliases`, `alias`).
QStringList aliasesOf(const QString &content)
{
    const markdown::FrontmatterResult fm = markdown::parseFrontmatter(content);
    return markdown::namesFrom(markdown::frontmatterGet(fm.data, {u"aliases"_s, u"alias"_s}), false);
}

/// How the folded name `folded` matches the query `key`: 0 starts with it, 1 contains it, -1 not at all.
int matchRank(const QString &folded, const QString &key)
{
    if (folded.startsWith(key))
        return 0;
    return folded.contains(key) ? 1 : -1;
}

} // namespace

FakeEditorHost::FakeEditorHost(QObject *parent) : EditorHost(parent) {}

FakeEditorHost::~FakeEditorHost() = default;

void FakeEditorHost::filesChanged(bool announce)
{
    m_indexDirty = true;
    if (!announce || m_indexSignalPending)
        return;
    m_indexSignalPending = true;
    QTimer::singleShot(0, this, [this] {
        m_indexSignalPending = false;
        Q_EMIT indexChanged();
    });
}

const VaultIndex &FakeEditorHost::currentIndex() const
{
    // Kept and brought up to date like the shell's (its change log tells what changed: the
    // editors follow it, BlockListModel::followIndex()); made anew for another configuration.
    const QVariantMap config = vaultConfig();
    if (!m_index || config != m_indexConfig) {
        m_index = std::make_unique<VaultIndex>(vaultConfigFromMap(config));
        m_indexConfig = config;
        m_indexedFiles.clear();
        m_indexedAssets.clear();
        m_indexDirty = true;
    }
    if (m_indexDirty) {
        VaultIndex::Batch batch(*m_index);
        for (auto it = m_indexedFiles.cbegin(); it != m_indexedFiles.cend(); ++it) {
            if (!m_files.contains(it.key()))
                m_index->remove(it.key());
        }
        for (const QString &path : std::as_const(m_indexedAssets)) {
            if (!m_assets.contains(path))
                m_index->remove(path);
        }
        for (auto [path, content] : m_files.asKeyValueRange()) {
            const auto indexed = m_indexedFiles.constFind(path);
            if (indexed == m_indexedFiles.cend() || *indexed != content)
                m_index->update(path, content);
        }
        for (auto it = m_assets.keyBegin(); it != m_assets.keyEnd(); ++it) {
            if (!m_indexedAssets.contains(*it))
                m_index->update(*it, QString());
        }
        m_indexedFiles = m_files;
        m_indexedAssets = QSet<QString>(m_assets.keyBegin(), m_assets.keyEnd());
        m_indexDirty = false;
    }
    return *m_index;
}

QString FakeEditorHost::linkTarget(const QString &path, const QString &fromPath) const
{
    return currentIndex().linkTarget(path, fromPath).value_or(QString());
}

QVariantMap FakeEditorHost::linkPart(const QString &target, int part, const QString &fromPath) const
{
    return linkPartToMap(currentIndex().resolveLinkPart(target, part, fromPath));
}

void FakeEditorHost::setNow(const QString &now)
{
    if (m_now == now)
        return;
    m_now = now;
    Q_EMIT nowChanged();
}

QVariantMap FakeEditorHost::runQuery(const QString &source, const QString &currentPath)
{
    ++m_queryRuns;
    QVariantMap out{{u"ok"_s, false},        {u"error"_s, QString()},      {u"type"_s, u"blocks"_s},
                    {u"total"_s, 0},         {u"items"_s, QVariantList()}, {u"groups"_s, QVariantList()},
                    {u"complete"_s, true}};
    if (m_queriesFail)
        return failedQuery(std::move(out), u"No notebook is open."_s);
    const std::variant<Query, QString> parsed = parseQuery(source);
    if (const QString *error = std::get_if<QString>(&parsed))
        return failedQuery(std::move(out), *error);
    const VaultIndex &index = currentIndex();
    const QDateTime current = clockTime(m_now);
    QueryOptions options;
    options.currentPath = paths::normalize(currentPath);
    options.now = current.time();
    const QueryResult result = brulion::runQuery(std::get<Query>(parsed), index, current.date(), Qt::Monday, options);
    QVariantList groups;
    for (const QueryGroup &group : result.groups) {
        const QVariantList items = queryItemMaps(group.items, index);
        groups.append(QVariantMap{{u"key"_s, group.key}, {u"label"_s, group.label}, {u"items"_s, items}});
    }
    out.insert(u"ok"_s, true);
    out.insert(u"type"_s, notebook::queryTypeName(result.type));
    out.insert(u"total"_s, result.total);
    out.insert(u"items"_s, queryItemMaps(result.items, index));
    out.insert(u"groups"_s, groups);
    return out;
}

QVariantMap FakeEditorHost::runDataview(const QString &source, const QString &currentPath)
{
    ++m_queryRuns;
    QVariantMap out{{u"ok"_s, false}, {u"error"_s, QString()},      {u"type"_s, u"list"_s},
                    {u"total"_s, 0},  {u"items"_s, QVariantList()}, {u"groups"_s, QVariantList()},
                    {u"columns"_s, QStringList()}, {u"complete"_s, true}};
    if (m_queriesFail)
        return failedQuery(std::move(out), u"No notebook is open."_s);
    const std::variant<dataview::Query, QString> parsed = dataview::parseQuery(source);
    if (const QString *error = std::get_if<QString>(&parsed))
        return failedQuery(std::move(out), *error);
    const VaultIndex &index = currentIndex();
    dataview::Options options;
    options.currentPath = paths::normalize(currentPath);
    options.now = clockTime(m_now);
    const auto result = dataview::runQuery(std::get<dataview::Query>(parsed), index, options);
    if (const QString *error = std::get_if<QString>(&result))
        return failedQuery(std::move(out), *error);
    out.insert(notebook::dataviewResultJson(index, std::get<dataview::Result>(result)).toVariantMap());
    out.insert(u"ok"_s, true);
    return out;
}

QVariantMap FakeEditorHost::evaluateDataview(const QString &expression, const QString &currentPath)
{
    ++m_inlineQueries;
    if (m_queriesFail)
        return notebook::dataviewInlineJson(std::nullopt).toVariantMap();
    dataview::Options options;
    options.currentPath = paths::normalize(currentPath);
    options.now = clockTime(m_now);
    return notebook::dataviewInlineJson(dataview::evaluateInline(expression, currentIndex(), options)).toVariantMap();
}

QVariantMap FakeEditorHost::runView(const QString &language, const QString &source, const QString &currentPath,
                                    const QVariantMap &state)
{
    ++m_queryRuns;
    if (m_queriesFail)
        return {{u"ok"_s, false},
                {u"error"_s, u"No notebook is open."_s},
                {u"language"_s, language},
                {u"complete"_s, true}};
    notebook::ViewRequest request;
    request.currentPath = currentPath;
    request.now = clockTime(m_now);
    request.view = state.value(u"view"_s).toInt();
    request.viewName = state.value(u"viewName"_s).toString();
    request.month = QDate::fromString(state.value(u"month"_s).toString(), Qt::ISODate);
    QVariantMap out = notebook::runView(currentIndex(), language, source, request).toVariantMap();
    out.insert(u"complete"_s, true);
    return out;
}

bool FakeEditorHost::setTaskStatus(const QString &path, int line, const QString &status)
{
    const std::optional<TaskStatus> wanted = taskStatusFromName(status);
    const auto it = m_files.constFind(path);
    if ((!wanted && !status.isEmpty()) || line < 0 || it == m_files.constEnd())
        return false;
    const markdown::StatusLogOptions log{.history = m_taskStatusHistory, .now = clockTime(m_now)};
    const QString edited =
            wanted ? markdown::setTaskStatusLogged(*it, line, *wanted, log) : markdown::removeTaskMarker(*it, line);
    if (edited == *it)
        return false;
    m_files.insert(path, edited);
    ++m_taskEdits;
    Q_EMIT taskEdited(path, line);
    Q_EMIT fileChanged(path);
    filesChanged();
    return true;
}

QString FakeEditorHost::read(const QString &path, bool *ok)
{
    waitForWrites();
    const auto it = m_files.constFind(path);
    if (ok)
        *ok = it != m_files.constEnd();
    return it != m_files.constEnd() ? *it : QString();
}

bool FakeEditorHost::write(const QString &path, const QString &content)
{
    waitForWrites();
    if (m_failWrites)
        return false;
    m_files.insert(path, content);
    ++m_writeCount;
    Q_EMIT written(path);
    filesChanged();
    return true;
}

EditorHost::WriteResult FakeEditorHost::writeIfUnchanged(const QString &path, const QString &content,
                                                         const QString &expected)
{
    waitForWrites();
    return compareAndWrite(path, content, expected);
}

void FakeEditorHost::writeIfUnchangedAsync(const QString &path, const QString &content, const QString &expected,
                                           WriteDone done)
{
    if (!m_deferWrites) {
        EditorHost::writeIfUnchangedAsync(path, content, expected, std::move(done));
        return;
    }
    m_pendingWrites.append(PendingWrite{path, content, expected, std::move(done)});
}

void FakeEditorHost::completeWrites(int count)
{
    while (!m_pendingWrites.isEmpty() && count-- != 0) {
        PendingWrite write = m_pendingWrites.takeFirst();
        const WriteResult result = compareAndWrite(write.path, write.content, write.expected);
        write.done(result);
        if (result != WriteResult::Failed)
            Q_EMIT fileChanged(write.path);
    }
}

EditorHost::WriteResult FakeEditorHost::compareAndWrite(const QString &path, const QString &content,
                                                        const QString &expected)
{
    const auto it = m_files.constFind(path);
    if (it != m_files.constEnd() && *it != expected) {
        ++m_casRefusals;
        return WriteResult::Changed;
    }
    if (m_failWrites)
        return WriteResult::Failed;
    m_files.insert(path, content);
    ++m_writeCount;
    Q_EMIT written(path);
    filesChanged();
    return WriteResult::Written;
}

QVariantList FakeEditorHost::suggestPages(const QString &prefix, int limit) const
{
    // Like VaultIndex: runs of spaces count as one, and a query with '/' also matches the path.
    const QString key = text::foldKey(prefix.simplified());
    struct Hit {
        int rank;
        QVariantMap item;
    };
    QList<Hit> hits;
    const QStringList all = files();
    for (const QString &path : all) {
        if (!paths::isMarkdown(path) || path.startsWith(u"templates/"))
            continue;
        const QString title = paths::pageTitle(path);
        const QString folder = paths::dirname(path);
        const QString folded = text::foldKey(key.contains(u'/') ? paths::stripMarkdownExtension(path) : title);
        if (const int rank = key.isEmpty() ? 1 : matchRank(folded, key); rank >= 0)
            hits.append({rank, {{u"path"_s, path}, {u"title"_s, title}, {u"folder"_s, folder}}});
        if (key.isEmpty())
            continue; // aliases are offered for what is typed only
        const QStringList aliases = aliasesOf(m_files.value(path));
        for (const QString &alias : aliases) {
            if (const int rank = matchRank(text::foldKey(alias), key); rank >= 0)
                hits.append(
                        {rank, {{u"path"_s, path}, {u"title"_s, title}, {u"alias"_s, alias}, {u"folder"_s, folder}}});
        }
    }
    std::ranges::stable_sort(hits, {}, &Hit::rank);
    QVariantList out;
    for (qsizetype i = 0; i < hits.size() && i < limit; ++i)
        out.append(hits.at(i).item);
    return out;
}

QVariantList FakeEditorHost::suggestBlocks(const QString &query, int limit) const
{
    const QString key = text::foldKey(query.trimmed());
    QVariantList out;
    const QStringList all = files();
    for (const QString &path : all) {
        if (!paths::isMarkdown(path))
            continue;
        const ParsedNote note = markdown::parseNote(path, m_files.value(path));
        for (const Block &b : note.blocks) {
            if (b.kind == BlockKind::Frontmatter || b.text.trimmed().isEmpty() || b.kind == BlockKind::Code)
                continue;
            if (!key.isEmpty() && !text::foldKey(b.text).contains(key))
                continue;
            out.append(QVariantMap{{u"path"_s, path}, {u"line"_s, b.line}, {u"text"_s, b.text.simplified()}, {u"blockId"_s, b.id}});
            if (out.size() >= limit)
                return out;
        }
    }
    return out;
}

QVariantList FakeEditorHost::propertyKeys() const
{
    QVariantList out;
    const QList<PropertyKeyInfo> keys = currentIndex().propertyKeys();
    for (const PropertyKeyInfo &k : keys)
        out.append(QVariantMap{{u"key"_s, k.key}, {u"count"_s, k.count}, {u"type"_s, k.type}});
    return out;
}

QVariantList FakeEditorHost::propertyValues(const QString &key, const QString &prefix, int limit) const
{
    QVariantList out;
    const QList<PropertyValueCount> values = currentIndex().propertyValues(key, prefix, limit);
    for (const PropertyValueCount &v : values)
        out.append(QVariantMap{{u"value"_s, v.value}, {u"count"_s, v.count}});
    return out;
}

QVariantList FakeEditorHost::suggestTags(const QString &prefix, int limit) const
{
    QHash<QString, int> counts;
    QHash<QString, QString> spelling;
    for (auto [path, content] : m_files.asKeyValueRange()) {
        if (!paths::isMarkdown(path))
            continue;
        const ParsedNote note = markdown::parseNote(path, content);
        for (const Block &b : note.blocks) {
            for (const QString &t : b.tags) {
                const QString lower = t.toLower();
                ++counts[lower];
                spelling.insert(lower, t);
            }
        }
        for (const QString &t : note.tags) {
            if (const QString lower = t.toLower(); !counts.contains(lower)) {
                counts.insert(lower, 1);
                spelling.insert(lower, t);
            }
        }
    }
    const QString key = text::foldKey(prefix.trimmed());
    QList<std::pair<QString, int>> tags;
    for (auto [lower, count] : std::as_const(counts).asKeyValueRange()) {
        if (key.isEmpty() || text::foldKey(lower).contains(key))
            tags.append({spelling.value(lower), count});
    }
    std::ranges::sort(tags, [&key](const auto &a, const auto &b) {
        const bool pa = text::foldKey(a.first).startsWith(key);
        const bool pb = text::foldKey(b.first).startsWith(key);
        if (pa != pb)
            return pa;
        if (a.second != b.second)
            return a.second > b.second;
        return a.first < b.first;
    });
    // Tags (with the page they name), then pages no tag names yet (docs/SYNTAX.md §3), one entry
    // per tag key (case-insensitive, not diacritic-insensitive: #zolw is not Żółw).
    const auto tagKey = [](const QString &name) { return unicode::nfc(name).toLower(); };
    QVariantList out;
    QSet<QString> seen;
    for (const auto &[tag, count] : std::as_const(tags)) {
        if (out.size() >= limit)
            break;
        QVariantMap m{{u"tag"_s, tag}, {u"count"_s, count}, {u"kind"_s, u"tag"_s}};
        const QString page = resolveLink(tag, QString());
        if (paths::isMarkdown(page)) {
            m.insert(u"path"_s, page);
            m.insert(u"title"_s, paths::pageTitle(page));
            m.insert(u"folder"_s, paths::dirname(page));
        }
        seen.insert(tagKey(tag));
        out.append(m);
    }
    const QVariantList pages = suggestPages(prefix, limit);
    for (const QVariant &v : pages) {
        if (out.size() >= limit)
            break;
        const QVariantMap p = v.toMap();
        const QString alias = p.value(u"alias"_s).toString();
        const QString name = alias.isEmpty() ? p.value(u"title"_s).toString() : alias;
        const QString nameKey = tagKey(name);
        if (seen.contains(nameKey) || markdown::tagSyntax(name).isEmpty())
            continue;
        seen.insert(nameKey);
        out.append(QVariantMap{{u"tag"_s, name},
                               {u"count"_s, 0},
                               {u"kind"_s, u"page"_s},
                               {u"path"_s, p.value(u"path"_s)},
                               {u"title"_s, p.value(u"title"_s)},
                               {u"folder"_s, p.value(u"folder"_s)}});
    }
    return out;
}

QString FakeEditorHost::resolveLink(const QString &target, const QString &fromPath) const
{
    Q_UNUSED(fromPath);
    const QString t = paths::normalize(target);
    if (t.isEmpty())
        return {};
    const auto named = [&t](const QString &name) { return name.compare(t, Qt::CaseInsensitive) == 0; };
    // Exact path (with or without .md), case-insensitive; assets too.
    const QString note = t + u".md"_s;
    for (auto it = m_files.keyBegin(); it != m_files.keyEnd(); ++it) {
        if (named(*it) || it->compare(note, Qt::CaseInsensitive) == 0)
            return *it;
    }
    for (auto it = m_assets.keyBegin(); it != m_assets.keyEnd(); ++it) {
        if (named(*it) || named(paths::basename(*it)))
            return *it;
    }
    // Unique base name; then aliases.
    QStringList keys = m_files.keys();
    std::ranges::sort(keys, [](const QString &a, const QString &b) {
        return a.size() != b.size() ? a.size() < b.size() : a < b;
    });
    for (const QString &path : std::as_const(keys)) {
        if (paths::isMarkdown(path) && named(paths::pageTitle(path)))
            return path;
    }
    for (const QString &path : std::as_const(keys)) {
        if (paths::isMarkdown(path) && std::ranges::any_of(aliasesOf(m_files.value(path)), named))
            return path;
    }
    return {};
}

markdown::PageIcon FakeEditorHost::pageIcon(const QString &path) const
{
    const ParsedNote *note = paths::isMarkdown(path) ? currentIndex().note(path) : nullptr;
    return note ? editor::availablePageIcon(markdown::pageLook(note->properties).icon) : markdown::PageIcon();
}

QString FakeEditorHost::blockText(const QString &blockId) const
{
    for (auto [path, content] : m_files.asKeyValueRange()) {
        if (!paths::isMarkdown(path) || !content.contains(blockId))
            continue;
        const ParsedNote note = markdown::parseNote(path, content);
        if (const auto found = note.blockIds.constFind(blockId); found != note.blockIds.constEnd())
            return note.blocks.at(*found).text.simplified();
    }
    return {};
}

QString FakeEditorHost::linkedBlockText(const QString &path, const QString &blockId) const
{
    const auto it = m_files.constFind(path);
    if (it == m_files.constEnd() || !paths::isMarkdown(path))
        return {};
    const ParsedNote note = markdown::parseNote(path, *it);
    if (const auto found = note.blockIds.constFind(blockId); found != note.blockIds.constEnd())
        return note.blocks.at(*found).text.simplified();
    return blockText(blockId); // moved to another page
}

bool FakeEditorHost::blockIdTaken(const QString &blockId) const
{
    if (blockId.isEmpty())
        return false;
    for (auto [path, content] : m_files.asKeyValueRange()) {
        if (paths::isMarkdown(path) && content.contains(blockId)
            && markdown::parseNote(path, content).blockIds.contains(blockId))
            return true;
    }
    return false;
}

QString FakeEditorHost::ensureBlockId(const QString &path, int line)
{
    const auto it = m_files.constFind(path);
    if (it == m_files.constEnd())
        return {};
    const markdown::EnsuredBlockId res =
            markdown::ensureBlockId(*it, line, [this](const QString &id) { return blockIdTaken(id); });
    if (!res.id.isEmpty() && res.content != *it) {
        m_files.insert(path, res.content);
        m_indexDirty = true;
        Q_EMIT fileChanged(path);
        Q_EMIT indexChanged();
    }
    return res.id;
}

QVariantList FakeEditorHost::templates() const
{
    QVariantList out;
    const QStringList all = files();
    for (const QString &path : all) {
        if (path.startsWith(u"templates/") && paths::isMarkdown(path))
            out.append(QVariantMap{{u"path"_s, path}, {u"title"_s, paths::pageTitle(path)}});
    }
    return out;
}

QVariantMap FakeEditorHost::pdfThumbnail(const QString &path, int page) const
{
    m_pdfAsks.append(path + u'#' + QString::number(page));
    return m_pdfThumbnails.value(path, {{u"state"_s, u"loading"_s}});
}

bool FakeEditorHost::openInOtherApp(const QString &path)
{
    m_openedElsewhere.append(path);
    return true;
}

void FakeEditorHost::setPdfThumbnail(const QString &path, const QVariantMap &thumbnail)
{
    m_pdfThumbnails.insert(path, thumbnail);
    Q_EMIT pdfThumbnailChanged(path);
}

QUrl FakeEditorHost::assetUrl(const QString &path) const
{
    ++m_assetAsks[path];
    const auto cached = m_assetUrls.constFind(path);
    if (cached != m_assetUrls.constEnd())
        return *cached;
    const auto it = m_assets.constFind(path);
    if (it == m_assets.constEnd())
        return {};
    if (!m_assetDir)
        m_assetDir = std::make_unique<QTemporaryDir>();
    if (!m_assetDir->isValid())
        return {};
    const QString file = m_assetDir->filePath(QString::number(m_assetUrls.size()) + u'-' + paths::basename(path));
    QFile f(file);
    if (!f.open(QIODevice::WriteOnly) || f.write(*it) != it->size())
        return {};
    f.close();
    const QUrl url = QUrl::fromLocalFile(file);
    m_assetUrls.insert(path, url);
    return url;
}

bool FakeEditorHost::canDecodePicture(const QString &path) const
{
    return !m_undecodable.contains(pictureFormatName(path), Qt::CaseInsensitive) && EditorHost::canDecodePicture(path);
}

QString FakeEditorHost::saveAttachment(const QString &fileName, const QByteArray &data)
{
    const QString path = paths::uniquePath(u"assets/"_s + paths::sanitizeFileName(fileName),
                                           [this](const QString &p) { return m_assets.contains(p); });
    m_assets.insert(path, data);
    m_assetUrls.remove(path);
    filesChanged(false);
    return path;
}

QVariantMap FakeEditorHost::webPicture(const QString &url) const
{
    const QString state = m_webStates.value(url);
    if (state.isEmpty() && m_webShown) {
        // Asked for in the "always" setting: fetched outside this const call (of a host that is
        // never a const object: QML's, a test's).
        auto *self = const_cast<FakeEditorHost *>(this);
        QMetaObject::invokeMethod(self, [self, url] { self->loadWebPicture(url); }, Qt::QueuedConnection);
        m_webStates.insert(url, u"loading"_s);
        return {{u"state"_s, u"loading"_s}};
    }
    if (state == u"ready") {
        const QUrl file = m_webFiles.value(url);
        const QString format = QFileInfo(file.toLocalFile()).suffix();
        if (!m_webDataUrls)
            return {{u"state"_s, state}, {u"url"_s, file}, {u"format"_s, format}};
        // As the browser build hands them out (Workspace::webPicture): no file name to go by.
        const QString mime = format == u"svg" ? u"image/svg+xml"_s : u"image/"_s + format;
        return {{u"state"_s, state},
                {u"url"_s,
                 QUrl(u"data:"_s + mime + u";base64,"_s + QString::fromLatin1(m_webSources.value(url).toBase64()))},
                {u"format"_s, format}};
    }
    if (state == u"failed")
        return {{u"state"_s, state}, {u"error"_s, u"Could not load the picture."_s}};
    return {{u"state"_s, state.isEmpty() ? u"ask"_s : state}};
}

void FakeEditorHost::loadWebPicture(const QString &url, bool forDownload)
{
    Q_UNUSED(forDownload);
    if (m_webStates.value(url) == u"ready" || m_webInFlight.contains(url))
        return;
    m_webStates.insert(url, u"loading"_s);
    m_webInFlight.insert(url);
    Q_EMIT webPictureChanged(url);
    // Numbered now: fetches asked for in one turn of the event loop get files of their own.
    const int fetch = ++m_webFetches;
    QMetaObject::invokeMethod(
            this,
            [this, url, fetch] {
                m_webInFlight.remove(url);
                const QByteArray data = m_webSources.value(url);
                const QString format = webpicture::sniffFormat(data); // "" for no or unknown bytes
                QString file;
                if (!format.isEmpty()) {
                    if (!m_assetDir)
                        m_assetDir = std::make_unique<QTemporaryDir>();
                    file = m_assetDir->filePath(u"web-"_s + QString::number(fetch) + u'.' + format);
                    QFile f(file);
                    if (!f.open(QIODevice::WriteOnly) || f.write(data) != data.size())
                        file.clear();
                }
                if (file.isEmpty()) {
                    m_webStates.insert(url, u"failed"_s);
                } else {
                    m_webStates.insert(url, u"ready"_s);
                    m_webFiles.insert(url, QUrl::fromLocalFile(file));
                }
                Q_EMIT webPictureChanged(url);
            },
            Qt::QueuedConnection);
}

QByteArray FakeEditorHost::webPictureData(const QString &url, QString *format) const
{
    if (m_webStates.value(url) != u"ready")
        return {};
    const QByteArray data = m_webSources.value(url);
    if (format)
        *format = webpicture::sniffFormat(data);
    return data;
}

void FakeEditorHost::setWebPicture(const QString &url, const QByteArray &data)
{
    m_webSources.insert(url, data);
}

void FakeEditorHost::setWebPicturesShown(bool shown)
{
    if (m_webShown == shown)
        return;
    m_webShown = shown;
    Q_EMIT webPictureChanged(QString());
}

QVariantMap FakeEditorHost::vaultConfig() const
{
    return {{u"journalsFolder"_s, u"journals"_s},   {u"journalFileFormat"_s, u"yyyy-MM-dd"_s},
            {u"attachmentsFolder"_s, u"assets"_s},  {u"templatesFolder"_s, u"templates"_s},
            {u"defaultReminderTime"_s, u"09:00"_s}, {u"weekStartsOn"_s, 1},
            {u"journalMode"_s, m_journalMode},      {u"pageMode"_s, m_pageMode}};
}

void FakeEditorHost::setPageMode(const QString &mode)
{
    if (m_pageMode == mode)
        return;
    m_pageMode = mode;
    Q_EMIT configChanged();
}

void FakeEditorHost::setJournalMode(const QString &mode)
{
    if (m_journalMode == mode)
        return;
    m_journalMode = mode;
    Q_EMIT configChanged();
}

void FakeEditorHost::navigate(const QVariantMap &route, bool newPane)
{
    m_lastRoute = route;
    Q_EMIT navigated(route, newPane);
}

void FakeEditorHost::openUrl(const QUrl &url)
{
    Q_EMIT urlOpened(url);
}

QString FakeEditorHost::renderHtml(const QString &markdown, const QString &fromPath) const
{
    Q_UNUSED(fromPath);
    ++renderCalls;
    return u"<pre>"_s + markdown.toHtmlEscaped() + u"</pre>"_s;
}

QString FakeEditorHost::htmlToMarkdown(const QString &html) const
{
    QTextDocument doc;
    doc.setHtml(html);
    return doc.toMarkdown(QTextDocument::MarkdownDialectGitHub).trimmed();
}

void FakeEditorHost::setFile(const QString &path, const QString &content)
{
    m_files.insert(path, content);
    filesChanged(false);
}

void FakeEditorHost::setTextAsset(const QString &path, const QString &content)
{
    m_assets.insert(path, content.toUtf8());
    m_assetUrls.remove(path);
    filesChanged(false);
}

void FakeEditorHost::overwriteTextAsset(const QString &path, const QString &content)
{
    const QByteArray data = content.toUtf8();
    m_assets.insert(path, data);
    const auto url = m_assetUrls.constFind(path);
    if (url != m_assetUrls.constEnd()) {
        QFile f(url->toLocalFile());
        if (!f.open(QIODevice::WriteOnly | QIODevice::Truncate) || f.write(data) != data.size())
            m_assetUrls.remove(path);
    }
    // The editors' embeds load it again (as the shell tells a changed file).
    Q_EMIT fileChanged(path);
    filesChanged();
}

void FakeEditorHost::externalWrite(const QString &path, const QString &content)
{
    waitForWrites(); // (as the shell's vault takes a change in only after its own writes)
    m_files.insert(path, content);
    Q_EMIT fileChanged(path);
    filesChanged();
}

void FakeEditorHost::removeFile(const QString &path)
{
    waitForWrites();
    if (m_files.remove(path)) {
        Q_EMIT fileChanged(path);
        filesChanged();
    }
}

QString FakeEditorHost::file(const QString &path) const
{
    return m_files.value(path);
}

QStringList FakeEditorHost::files() const
{
    QStringList keys = m_files.keys();
    std::ranges::sort(keys);
    return keys;
}

QString FakeEditorHost::samplePath() const
{
    return u"Projekty/Remont łazienki.md"_s;
}

QString FakeEditorHost::sampleNote()
{
    return uR"(---
tags: [projekt, dom]
status: w toku
budżet: 12000
aliases: [Łazienka]
---

Plan remontu na październik. Szczegóły w [[Budżet domowy]] i [[Kontakty|kontaktach]], inspiracje na [[Pinterest]]. #projekt

- Przygotowanie ^przyg
	- [x] Zmierzyć ściany i podłogę ✅ 2026-10-12
	- [ ] Kupić płytki 📅 2026-10-16 ⏫ #zakupy
		- Wzór: heksagon, kolor **piaskowy**, matowe
		- Sklep: [[Castorama]] albo https://example.com/plytki
	- [/] Zadzwonić do hydraulika ⏰ 2026-10-15 18:00 #telefon
	- [ ] Wywieźć gruz ⏳ 2026-10-18
- Prace
	- [ ] Skuć stare płytki 📅 2026-10-13
	- [ ] Położyć hydroizolację
	- [ ] Podlać kwiaty u sąsiadów ⏰! 2026-10-16 07:30 🔁 every week on Friday
		- Klucz w skrzynce od [[2026-10-16]], kod `4711`
	- Kolejność: *najpierw* hydraulik, ~~potem~~ elektryk
- Notatki z rozmowy z ekipą — zobacz ((przyg))
	- Ekipa może zacząć 20 października, cena ==do negocjacji==

## Koszty

```calc
powierzchnia = 6,5
cena_m2 = 89 zł

płytki = powierzchnia * cena_m2
klej = 4 * 45 zł
robocizna = 2800 zł
suma
```

Zostaje z budżetu: `= budżet - płytki - klej - robocizna`

| Pozycja | Ilość | Cena | Razem |
| --- | ---: | ---: | ---: |
| **Płytki** z [[Castorama]] | 6,5 | 89 | =[Ilość]*[Cena] |
| Klej *elastyczny* | 4 | 45 | =B2*C2 |
| Fuga #zakupy | 2 | 38 | =[Ilość]*[Cena] |
| Suma |  |  | =sum(above) |

> [!tip] Wskazówka
> Do płytek dolicz **10%** zapasu na docinki i stłuczki.

```query
type:tasks status:open tag:zakupy sort:due
```

## Powiązane

- Budżet na październik
	- ![[Budżet domowy#Październik]]
- Hydraulik z kontaktów: !((hydr))

![[łazienka-szkic.png]]

---

> Dobrze zaplanowany remont to połowa remontu.
)"_s;
}

QString FakeEditorHost::documentPath() const
{
    return u"Podróże/Wyjazd w Tatry.md"_s;
}

QString FakeEditorHost::documentNote()
{
    return uR"(---
tags: [podróże]
brulion: document
---
# Wyjazd w Tatry

Trzy dni w Zakopanem pod koniec października: pociąg w piątek rano, powrót w niedzielę wieczorem. Budżet liczymy w [[Budżet domowy]]. #podróże

## Plan

Pierwszego dnia spokojnie — Krupówki, Gubałówka i kolacja w góralskiej karczmie. Drugiego dnia **Morskie Oko**: wyjście o świcie, zanim na szlaku zrobi się tłoczno.

- Piątek: Gubałówka i Krupówki
- Sobota: Morskie Oko
	- Wejście od Palenicy Białczańskiej, ok. 2,5 h
	- Z powrotem bryczką, jeśli zabraknie sił
- Niedziela: termy w Bukowinie

## Do spakowania

- [x] Buty trekkingowe ✅ 2026-10-12
- [ ] Kurtka przeciwdeszczowa
- [ ] Termos i czołówka 📅 2026-10-22

## Koszty

1. Pociąg: 2 × 89 zł
2. Nocleg: dwie noce po 240 zł
3. Bilety do parku: 2 × 9 zł

Razem wychodzi `= 2 * 89 + 2 * 240 + 2 * 9` zł na dwie osoby.

> [!tip] Pogoda
> W październiku w Tatrach bywa już śnieg — sprawdź prognozę dzień przed wyjazdem.
)"_s;
}

QString FakeEditorHost::recipePath() const
{
    return u"Przepisy/Pierogi ruskie.md"_s;
}

QString FakeEditorHost::recipeNote()
{
    return uR"(---
tags: [przepis, obiad]
porcje: 4
czas: 90 min
---
# Pierogi ruskie

Babcine pierogi z ziemniakami i twarogiem — najlepsze z **podsmażoną cebulką**. #przepis

## Składniki

- 1 kg ziemniaków
- 500 g twarogu półtłustego
- 2 duże cebule
- [ ] Kupić twaróg i mąkę #zakupy

## Przygotowanie

1. Ugotować ziemniaki i przecisnąć przez praskę.
2. Zeszklić cebulę, wymieszać z twarogiem; doprawić pieprzem.
3. Lepić, gotować 3 minuty od wypłynięcia.
)"_s;
}

void FakeEditorHost::populateSample()
{
    m_files.clear();
    m_assets.clear();
    m_assetUrls.clear();
    setFile(samplePath(), sampleNote());
    setFile(u"Budżet domowy.md"_s,
            u"# Budżet domowy\n\n## Październik\n\n- Remont: **12 000 zł** #finanse ^bud01\n- Jedzenie: 1 800 zł\n"
            u"- [ ] Opłacić czynsz 📅 2026-10-20 #finanse\n\n## Listopad\n\n- Prezenty: 400 zł\n"_s);
    setFile(u"Kontakty.md"_s,
            u"---\naliases: [Telefony]\n---\n- Hydraulik: pan Marek, 600 100 200 #telefon ^hydr\n- Elektryk: pani Ewa #telefon\n"_s);
    setFile(u"Projekty/Ogród.md"_s, u"- [ ] Przyciąć żywopłot #ogród\n- Pomysły na wiosnę #pomysły\n"_s);
    setFile(u"Projekty/Remont kuchni.md"_s, u"- Zrobione w 2025 #dom\n"_s);
    setFile(u"Zakupy.md"_s, u"- [ ] Mleko #zakupy\n- [ ] Śrubki do półki #zakupy\n- [ ] Żarówki LED #zakupy\n"_s);
    setFile(u"Praca/Spotkania.md"_s, u"- Spotkanie zespołu w poniedziałek #praca\n"_s);
    setFile(u"journals/2026-10-15.md"_s,
            u"- Rano: przegląd zadań\n- Zadzwonić do mamy ⏰ 2026-10-15 19:00 #rodzina\n"_s);
    setFile(u"journals/2026-10-14.md"_s, u"- Odebrać paczkę #zakupy\n"_s);
    setFile(u"templates/Spotkanie.md"_s,
            u"- Spotkanie {{date}} — {{title}}\n\t- Uczestnicy:: \n\t- Ustalenia\n\t\t- {{cursor}}\n\t- [ ] Wysłać notatkę\n"_s);
    setFile(u"templates/Zakupy tygodniowe.md"_s, u"- [ ] Pieczywo\n- [ ] Warzywa\n- [ ] Owoce\n"_s);
    setFile(recipePath(), recipeNote());
    setFile(documentPath(), documentNote());
    m_assets.insert(u"assets/łazienka-szkic.png"_s, sampleImagePng());
    m_indexDirty = true;
    Q_EMIT indexChanged();
}

markdown::MacroView FakeEditorHost::macroView(const markdown::MacroSpan &macro, const QString & /*path*/) const
{
    ++m_macroAsks;
    const QString key =
            macro.extension + u'/' + macro.name + (macro.arguments.isEmpty() ? QString() : u' ' + macro.arguments);
    if (const auto it = m_macroViews.constFind(key); it != m_macroViews.constEnd())
        return *it;
    markdown::MacroView pending;
    pending.state = markdown::MacroView::State::Pending;
    return pending;
}

QVariantList FakeEditorHost::suggestMacros(const QString &prefix, int limit) const
{
    QVariantList out;
    for (auto it = m_macroViews.cbegin(); it != m_macroViews.cend() && out.size() < limit; ++it) {
        const QString name = it.key().section(u' ', 0, 0);
        if (name.startsWith(prefix, Qt::CaseInsensitive))
            out << QVariantMap{{u"title"_s, name},
                               {u"subtitle"_s, u"Makro"_s},
                               {u"insertText"_s, QString(u"ext:"_s + it.key())},
                               {u"hint"_s, QString()},
                               {u"icon"_s, u"puzzle"_s}};
    }
    return out;
}

std::optional<QString> FakeEditorHost::templateVariable(const QString &extension, const QString &name,
                                                        const QString &arguments, const QVariantMap &context)
{
    const auto it = m_variables.constFind(extension + u'/' + name);
    if (it == m_variables.constEnd())
        return std::nullopt;
    QString text = *it;
    return text.replace(u"{args}"_s, arguments).replace(u"{date}"_s, context.value(u"date"_s).toString());
}

void FakeEditorHost::setMacroView(const QString &macro, const markdown::MacroView &view)
{
    m_macrosOn = true;
    m_macroViews.insert(macro, view);
    Q_EMIT macrosChanged();
}

void FakeEditorHost::setTagStyle(const QString &tag, const QString &tint, bool fill, bool bar)
{
    if (tint.isEmpty())
        m_tagStyles.remove(tag.toLower());
    else
        m_tagStyles.insert(tag.toLower(), BlockTagStyle{tint, fill, bar});
    Q_EMIT tagStylesChanged();
}

} // namespace brulion::editor

// Its moc here, not in the library's one moc file (AUTOMOC's mocs_compilation.cpp): that file is
// linked whenever any QObject of brulion_editor_model is, and with this class's moc in it it pulled
// the whole test double (QPainter, QTextDocument, gradients, the query runner) into the app's entry
// without Qt Quick (docs/ATRAMENT.md, M4's gate: edge E1).
#include "moc_fakeeditorhost.cpp"
