// Vault: construction, cached state, reading, writing and the vault config.
// See vaultmove.cpp (rename, trash) and vaultscan.cpp (listing, diffing, watching).
#include "vault/vault.h"
#include "vault/obsidiansettings.h"
#include "vault/vault_p.h"

#include "log/slowscope.h"

#include "text/text.h"
#include "util/paths.h"
#include "util/unicode.h"

#include <QDir>
#include <QDirIterator>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QScopeGuard>
#include <QStorageInfo>
#include <QTimeZone>

#include <algorithm>
#include <cstdlib>

using namespace Qt::StringLiterals;
using namespace std::chrono_literals;

namespace brulion {
namespace {

QString cleanAbsolute(const QString &path)
{
    return path.isEmpty() ? QString() : QDir::cleanPath(QFileInfo(path).absoluteFilePath());
}

QString withTrailingSlash(const QString &path)
{
    return path.endsWith(u'/') ? path : path + u'/';
}

QDateTime systemNow()
{
    return QDateTime::currentDateTime();
}

/// Device and mount root of the file system holding `path` ("" when unknown).
QString systemStorageIdentity(const QString &path)
{
    const QStorageInfo info(path);
    if (!info.isValid())
        return {};
    return QString::fromUtf8(info.device()) + u'|' + info.rootPath();
}

/// The on-disk spelling of the segments of `rel` after its first `depth` ones, with the leading
/// "/" ("A'/b'/c'.md", 1 -> "/b'/c'.md"); empty when `rel` has no more segments. Spellings of
/// one path always have the same number of segments, whatever their Unicode normalisation.
QString diskSuffix(const QString &rel, qsizetype depth)
{
    qsizetype pos = -1;
    for (qsizetype i = 0; i < depth; ++i) {
        pos = rel.indexOf(u'/', pos + 1);
        if (pos < 0)
            return {};
    }
    return rel.sliced(pos);
}

/// Text files up to this size are re-read before every overwrite, to catch changes that left
/// size and modification time alone (coarse timestamps: FAT, network mounts).
constexpr qint64 kVerifyBytes = 1024 * 1024;

/// .brulion/config.json larger than this is not read (a settings file is a few hundred bytes).
constexpr qint64 kMaxConfigBytes = 1024 * 1024;

constexpr qint64 kMaxReadBytes = kVaultMaxReadBytes;

/// Replace the entry of `stat.path` in `sorted` (sorted by path) with `stat`; false when it is
/// not there. Leaves the list alone (no detach from its copies) when nothing changed.
bool replaceSorted(QList<FileStat> &sorted, const FileStat &stat)
{
    const auto it = std::ranges::lower_bound(std::as_const(sorted), stat.path, std::ranges::less{}, &FileStat::path);
    if (it == sorted.cend() || it->path != stat.path)
        return false;
    if (it->isDir != stat.isDir || it->size != stat.size || it->mtime != stat.mtime)
        sorted[it - sorted.cbegin()] = stat;
    return true;
}

void addChild(QHash<VaultPath, QSet<VaultPath>> &children, const VaultPath &path)
{
    children[paths::dirname(path)].insert(path);
}

void removeChild(QHash<VaultPath, QSet<VaultPath>> &children, const VaultPath &path)
{
    const auto it = children.find(paths::dirname(path));
    if (it != children.end() && it->remove(path) && it->isEmpty())
        children.erase(it);
}

/// `path` equals `dir` or lies inside it (absolute file system paths).
bool fsWithin(const QString &path, const QString &dir)
{
    if (dir.endsWith(u'/'))
        return path.startsWith(dir);
    return path == dir || (path.size() > dir.size() && path.at(dir.size()) == u'/' && path.startsWith(dir));
}

} // namespace

// ---------------------------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------------------------

QString changeSourceName(ChangeSource source)
{
    switch (source) {
    case ChangeSource::User: return u"user"_s;
    case ChangeSource::External: return u"external"_s;
    case ChangeSource::Sync: return u"sync"_s;
    case ChangeSource::Import: return u"import"_s;
    case ChangeSource::System: return u"system"_s;
    }
    return u"user"_s;
}

QString vaultTrashFolder()
{
    return u".trash"_s;
}

FileStat statOf(const QFileInfo &info, const VaultPath &path)
{
    const bool isDir = info.isDir();
    return FileStat{path, isDir, isDir ? 0 : info.size(),
                    info.fileTime(QFileDevice::FileModificationTime, QTimeZone(QTimeZone::UTC)).toMSecsSinceEpoch()};
}

bool sameStat(const FileStat &a, const FileStat &b)
{
    return a.isDir == b.isDir && (a.isDir || (a.size == b.size && a.mtime == b.mtime));
}

// ---------------------------------------------------------------------------------------------
// ContentCache
// ---------------------------------------------------------------------------------------------

std::optional<QByteArray> ContentCache::get(const VaultPath &path) const
{
    const auto it = m_items.constFind(path);
    if (it == m_items.cend())
        return std::nullopt;
    if (!it->isText)
        return it->bytes;
    QByteArray bytes = it->bom ? vaultutil::utf8Bom() + it->text.toUtf8() : it->text.toUtf8();
    if (bytes.size() != it->size || text::fnv1a64(bytes) != it->key)
        return std::nullopt; // (never: valid UTF-8 round-trips)
    return bytes;
}

bool ContentCache::holds(const VaultPath &path, const QByteArray &bytes) const
{
    const auto it = m_items.constFind(path);
    if (it == m_items.cend() || it->size != bytes.size())
        return false;
    if (!it->isText)
        return it->bytes == bytes;
    const QByteArray &bom = vaultutil::utf8Bom();
    if (bytes.startsWith(bom) != it->bom)
        return false;
    const QByteArrayView body = it->bom ? QByteArrayView(bytes).sliced(bom.size()) : QByteArrayView(bytes);
    // The text encoded (fast for ASCII) against the bytes, byte by byte: exact.
    return QByteArrayView(it->text.toUtf8()) == body;
}

void ContentCache::insert(const VaultPath &path, Item item)
{
    remove(path);
    if (item.size > kMaxItemBytes)
        return; // huge files are not worth the memory
    item.tick = ++m_tick;
    m_bytes += item.size;
    m_items.insert(path, std::move(item));
    evict();
}

void ContentCache::put(const VaultPath &path, const QByteArray &bytes)
{
    Item item;
    item.bytes = bytes;
    item.size = bytes.size();
    insert(path, std::move(item));
}

bool ContentCache::encodesBack(const QByteArray &bytes, const QString &text)
{
    const bool bom = bytes.startsWith(vaultutil::utf8Bom());
    const QByteArrayView body = bom ? QByteArrayView(bytes).sliced(3) : QByteArrayView(bytes);
    // Valid UTF-8 decodes and encodes back to itself — but for a second BOM, which
    // QString::fromUtf8() drops too; the text's length is a cheap check that `text` is what the
    // bytes decode to.
    return text.size() <= body.size() && text.isEmpty() == body.isEmpty() && !body.startsWith(vaultutil::utf8Bom())
           && body.isValidUtf8();
}

void ContentCache::put(const VaultPath &path, const QByteArray &bytes, const QString &text, quint64 key,
                       std::optional<bool> encodesBack)
{
    if (bytes.size() > kMaxItemBytes || !encodesBack.value_or(ContentCache::encodesBack(bytes, text))) {
        put(path, bytes);
        return;
    }
    const bool bom = bytes.startsWith(vaultutil::utf8Bom());
    Item item;
    item.text = text;
    item.key = key;
    item.size = bytes.size();
    item.bom = bom;
    item.isText = true;
    insert(path, std::move(item));
}

std::optional<ContentCache::Item> ContentCache::take(const VaultPath &path)
{
    const auto it = m_items.constFind(path);
    if (it == m_items.cend())
        return std::nullopt;
    Item item = *it;
    m_bytes -= it->size;
    m_items.erase(it);
    return item;
}

void ContentCache::remove(const VaultPath &path)
{
    const auto it = m_items.constFind(path);
    if (it == m_items.cend())
        return;
    m_bytes -= it->size;
    m_items.erase(it);
}

void ContentCache::clear()
{
    m_items.clear();
    m_bytes = 0;
}

void ContentCache::evict()
{
    if (m_bytes <= m_limit)
        return;
    QList<std::pair<quint64, VaultPath>> order;
    order.reserve(m_items.size());
    for (auto it = m_items.cbegin(); it != m_items.cend(); ++it)
        order.append({it->tick, it.key()});
    std::ranges::sort(order);
    for (const auto &entry : std::as_const(order)) {
        if (m_bytes <= m_limit / 4 * 3)
            break;
        remove(entry.second);
    }
}

// ---------------------------------------------------------------------------------------------
// VaultPrivate: errors and paths
// ---------------------------------------------------------------------------------------------

VaultPrivate::VaultPrivate(Vault *owner, const QString &rootPath, const QString &deviceStatePath)
    : q(owner)
    , root(cleanAbsolute(rootPath))
    , rootPrefix(withTrailingSlash(root))
    , statePath(cleanAbsolute(deviceStatePath))
    , clock(systemNow)
    , storageProbe(systemStorageIdentity)
{
    if (!statePath.isEmpty()) {
        history = std::make_unique<History>(statePath + u"/history"_s);
        history->setClock(clock);
    }
    store = new LocalStore(statePath.isEmpty() ? QString() : statePath + u"/store.json"_s, owner);
    batchTimer.setSingleShot(true);
    batchTimer.setInterval(50ms);
    QObject::connect(&batchTimer, &QTimer::timeout, owner, [this] { processPendingEvents(); });
    QObject::connect(&rescanTimer, &QTimer::timeout, owner, [this] { q->rescan(); });
    writeWaitTimer.setSingleShot(true);
    QObject::connect(&writeWaitTimer, &QTimer::timeout, owner, [this] { processPendingEvents(); });
}

VaultPrivate::~VaultPrivate() = default;

bool VaultPrivate::fail(const QString &message)
{
    error = message;
    return false;
}

bool VaultPrivate::requireOpen()
{
    return isOpen || fail(Vault::tr("The vault is not open"));
}

QString VaultPrivate::diskRel(const VaultPath &path) const
{
    if (diskNames.isEmpty() || path.isEmpty())
        return path;
    // The nearest entry at or above `path` gives the on-disk spelling of that prefix.
    for (VaultPath cur = path;;) {
        const auto it = diskNames.constFind(cur);
        if (it != diskNames.cend()) {
            if (cur.size() == path.size())
                return *it;
            return *it + QStringView(path).sliced(cur.size());
        }
        const qsizetype slash = cur.lastIndexOf(u'/');
        if (slash < 0)
            return path;
        cur.truncate(slash);
    }
}

QString VaultPrivate::absPath(const VaultPath &path) const
{
    return absOfDiskRel(diskRel(path));
}

QString VaultPrivate::absOfDiskRel(const QString &rel) const
{
    if (rel.isEmpty())
        return root;
    return rootPrefix + rel;
}

std::optional<VaultPath> VaultPrivate::vaultPathOfAbs(const QString &absolute) const
{
    if (absolute == root)
        return VaultPath();
    if (!absolute.startsWith(rootPrefix))
        return std::nullopt;
    return paths::normalize(absolute.sliced(rootPrefix.size()));
}

void VaultPrivate::rememberDiskName(const VaultPath &path, const QString &rel)
{
    if (path.isEmpty())
        return;
    diskNames.remove(path);
    if (diskRel(path) != rel)
        diskNames.insert(path, rel);
}

void VaultPrivate::forgetDiskNames(const VaultPath &path)
{
    diskNames.removeIf([&](auto it) { return vaultutil::isWithin(it.key(), path); });
}

void VaultPrivate::rebaseDiskNames(const VaultPath &from, const VaultPath &to)
{
    if (diskNames.isEmpty())
        return;
    // New vault path -> on-disk spelling of the part below `from` (which moves unchanged).
    // Cut by segments, not by the length of `from`'s spelling: entries below may have been
    // recorded under another spelling of `from`.
    const qsizetype depth = from.count(u'/') + 1;
    QList<std::pair<VaultPath, QString>> moved;
    diskNames.removeIf([&](auto it) {
        if (!vaultutil::isWithin(it.key(), from))
            return false;
        // `from` itself gets the new (normalised) name given to the rename.
        if (it.key() != from) {
            if (const QString suffix = diskSuffix(it.value(), depth); !suffix.isEmpty())
                moved.append({vaultutil::rebase(it.key(), from, to), suffix});
        }
        return true;
    });
    std::ranges::sort(moved); // parents before children
    for (const auto &[path, suffix] : std::as_const(moved))
        rememberDiskName(path, diskRel(to) + suffix);
}

void VaultPrivate::respell(const VaultPath &path, const QString &rel)
{
    // Entries below keep their own spelling, now below the new spelling of `path`.
    const qsizetype depth = path.count(u'/') + 1;
    QList<std::pair<VaultPath, QString>> below;
    diskNames.removeIf([&](auto it) {
        if (!vaultutil::isStrictlyWithin(it.key(), path))
            return false;
        if (const QString suffix = diskSuffix(it.value(), depth); !suffix.isEmpty())
            below.append({it.key(), suffix});
        return true;
    });
    rememberDiskName(path, rel);
    std::ranges::sort(below); // parents before children
    for (const auto &[child, suffix] : std::as_const(below))
        rememberDiskName(child, rel + suffix);
}

void VaultPrivate::adoptSpellings(const DiskListing &listing)
{
    // Another program may re-spell a known entry (NFC <-> NFD) without changing its vault path.
    QList<DiskEntry> respelled;
    for (const DiskEntry &entry : listing.dirs) {
        if (dirs.contains(entry.stat.path) && diskRel(entry.stat.path) != entry.diskRel)
            respelled.append(entry);
    }
    std::ranges::sort(respelled, [](const DiskEntry &a, const DiskEntry &b) { return a.stat.path < b.stat.path; });
    for (const DiskEntry &entry : std::as_const(respelled)) {
        if (diskRel(entry.stat.path) != entry.diskRel) // a parent's respelling may have fixed it
            respell(entry.stat.path, entry.diskRel);
    }
    for (const DiskEntry &entry : listing.files) {
        if (files.contains(entry.stat.path) && diskRel(entry.stat.path) != entry.diskRel)
            rememberDiskName(entry.stat.path, entry.diskRel);
    }
}

std::optional<FileStat> VaultPrivate::diskStat(const VaultPath &path) const
{
    const QFileInfo info(absPath(path));
    if (!info.exists() || (!info.isDir() && !info.isFile()) || behindUnfollowedLink(path))
        return std::nullopt;
    // A link to a file is never followed, one to a folder by followsLink()'s rules.
    if (info.isSymLink() && !path.isEmpty() && (!info.isDir() || !followsLink(info, diskRel(paths::dirname(path)))))
        return std::nullopt;
    return statOf(info, path);
}

void VaultPrivate::resolveSpelling(const VaultPath &path)
{
    if (path.isEmpty() || existsOnDisk(path))
        return;
    // Not there under the spelling the vault knows: another program may have re-spelled a known
    // entry (NFC <-> NFD) since the last listing, and entries the vault does not track (the
    // trash) may have been written in another normalisation by other devices. Paths that are
    // simply new are left alone (no listing).
    VaultPath cur;
    const QStringList segments = path.split(u'/');
    for (const QString &segment : segments) {
        const VaultPath parent = cur;
        cur = parent.isEmpty() ? segment : parent + u'/' + segment;
        if (existsOnDisk(cur))
            continue;
        if (vaultutil::isTracked(cur) && !files.contains(cur) && !dirs.contains(cur))
            return;
        QString found;
        QDirIterator it(absPath(parent), QDir::AllEntries | QDir::NoDotAndDotDot | QDir::Hidden | QDir::System);
        while (it.hasNext() && found.isEmpty()) {
            const QString name = it.nextFileInfo().fileName();
            if (unicode::nfc(name) == segment)
                found = name;
        }
        if (found.isEmpty())
            return;
        const QString parentRel = diskRel(parent);
        respell(cur, parentRel.isEmpty() ? found : parentRel + u'/' + found);
    }
}

bool VaultPrivate::isDirOnDisk(const VaultPath &path) const
{
    const QFileInfo info(absPath(path));
    return info.isDir() && (path.isEmpty() || !info.isSymLink() || followsLink(info, diskRel(paths::dirname(path))))
           && !behindUnfollowedLink(path);
}

bool VaultPrivate::followsLink(const QFileInfo &link, const QString &parentRel) const
{
    // Only when this device allows it: a sync peer (Syncthing syncs symlinks) or a checkout could
    // plant a link to any folder (~/.ssh, ~/Documents), whose files would be indexed, uploaded by
    // sync and written through.
    return followOutsideLinks && leadsOutside(link, parentRel);
}

bool VaultPrivate::leadsOutside(const QFileInfo &link, const QString &parentRel) const
{
    const QString target = link.canonicalFilePath();
    // Links into the vault would show files twice under different paths: not followed.
    if (target.isEmpty() || canonicalRoot.isEmpty() || fsWithin(target, canonicalRoot))
        return false;
    // A target containing the folder that holds the link (or any folder above it) is a loop.
    for (QString rel = parentRel;;) {
        const QString folder = QFileInfo(absOfDiskRel(rel)).canonicalFilePath();
        if (!folder.isEmpty() && fsWithin(folder, target))
            return false;
        if (rel.isEmpty())
            return true;
        rel.truncate(std::max<qsizetype>(rel.lastIndexOf(u'/'), 0));
    }
}

bool VaultPrivate::behindUnfollowedLink(const VaultPath &path) const
{
    const QStringList folders = vaultutil::ancestors(path);
    return std::ranges::any_of(folders, [this](const VaultPath &dir) {
        const QFileInfo info(absPath(dir));
        return info.isSymLink() && !followsLink(info, diskRel(paths::dirname(dir)));
    });
}

bool VaultPrivate::existsOnDisk(const VaultPath &path) const
{
    const QFileInfo info(absPath(path));
    return (info.exists() || info.isSymLink()) && !behindUnfollowedLink(path);
}

QDateTime VaultPrivate::now() const
{
    return clock();
}

qint64 VaultPrivate::nowMs() const
{
    return systemClock ? QDateTime::currentMSecsSinceEpoch() : clock().toMSecsSinceEpoch();
}

// ---------------------------------------------------------------------------------------------
// VaultPrivate: known entries
// ---------------------------------------------------------------------------------------------

void VaultPrivate::addLower(const VaultPath &path)
{
    ++lowerCounts[path.toLower()];
}

void VaultPrivate::removeLower(const VaultPath &path)
{
    const auto it = lowerCounts.find(path.toLower());
    if (it != lowerCounts.end() && --*it <= 0)
        lowerCounts.erase(it);
}

bool VaultPrivate::isTakenCaseInsensitive(const VaultPath &path) const
{
    return lowerCounts.contains(path.toLower());
}

void VaultPrivate::trackFile(const FileStat &stat)
{
    const VaultPath &p = stat.path;
    if (dirs.contains(p))
        untrackDir(p);
    if (const auto known = files.find(p); known != files.end()) {
        // A save: the sorted lists keep their order, only this entry's stat changes.
        *known = stat;
        if (sortedFilesValid && !replaceSorted(sortedFiles, stat) && !paths::isIgnored(p))
            sortedFilesValid = false;
        if (sortedMarkdownValid && !replaceSorted(sortedMarkdown, stat) && paths::isMarkdown(p) && !paths::isIgnored(p))
            sortedMarkdownValid = false;
    } else {
        addLower(p);
        addChild(childFiles, p);
        files.insert(p, stat);
        sortedFilesValid = false;
        sortedMarkdownValid = false;
    }
    trackAncestors(p);
}

void VaultPrivate::insertDir(const FileStat &stat)
{
    const VaultPath &p = stat.path;
    if (files.contains(p))
        untrackFile(p);
    FileStat st = stat;
    st.isDir = true;
    st.size = 0;
    if (const auto known = dirs.find(p); known != dirs.end()) {
        *known = st;
        if (sortedDirsValid && !replaceSorted(sortedDirs, st))
            sortedDirsValid = false;
        return;
    }
    addLower(p);
    addChild(childDirs, p);
    dirs.insert(p, st);
    sortedDirsValid = false;
}

void VaultPrivate::trackDir(const FileStat &stat)
{
    trackAncestors(stat.path);
    insertDir(stat);
}

void VaultPrivate::trackAncestors(const VaultPath &path)
{
    const QStringList chain = vaultutil::ancestors(path);
    for (const VaultPath &dir : chain) {
        if (dirs.contains(dir) || !vaultutil::isTracked(dir))
            continue;
        const std::optional<FileStat> st = diskStat(dir);
        insertDir(st && st->isDir ? *st : FileStat{dir, true, 0, 0});
    }
}

bool VaultPrivate::untrackFile(const VaultPath &path)
{
    if (!files.remove(path))
        return false;
    removeLower(path);
    hashes.remove(path);
    contents.remove(path);
    bomPaths.remove(path);
    staleContent.remove(path);
    unsettled.remove(path);
    diskNames.remove(path);
    removeChild(childFiles, path);
    sortedFilesValid = false;
    sortedMarkdownValid = false;
    return true;
}

void VaultPrivate::untrackDir(const VaultPath &path)
{
    if (!dirs.remove(path))
        return;
    removeLower(path);
    diskNames.remove(path);
    removeChild(childDirs, path);
    folderStamps.remove(path);
    ownEchoes.remove(path);
    fineClockFolders.remove(path);
    sortedDirsValid = false;
}

VaultPath VaultPrivate::existingCase(const VaultPath &path, bool foldersOnly) const
{
    if (path.isEmpty() || files.contains(path) || dirs.contains(path))
        return path; // known as spelled (and so are its folders)
    QStringList segments = path.split(u'/');
    QString prefix;
    for (qsizetype i = 0; i < segments.size(); ++i) {
        const bool last = i + 1 == segments.size();
        if (last && foldersOnly)
            break;
        const QString candidate = prefix.isEmpty() ? segments[i] : prefix + u'/' + segments[i];
        if (!files.contains(candidate) && !dirs.contains(candidate) && isTakenCaseInsensitive(candidate)) {
            const QString lower = candidate.toLower();
            const auto spelled = [&](const QHash<VaultPath, FileStat> &entries) -> std::optional<QString> {
                for (auto it = entries.cbegin(); it != entries.cend(); ++it) {
                    if (it.key().size() == candidate.size() && it.key().toLower() == lower)
                        return it.key();
                }
                return std::nullopt;
            };
            // Folders for the parents; the last segment may be a file or a folder.
            std::optional<QString> found = spelled(dirs);
            if (!found && last)
                found = spelled(files);
            if (found)
                segments[i] = found->section(u'/', -1);
        }
        prefix = prefix.isEmpty() ? segments[i] : prefix + u'/' + segments[i];
    }
    return segments.join(u'/');
}

std::optional<FileStat> VaultPrivate::knownStat(const VaultPath &path) const
{
    if (const auto it = files.constFind(path); it != files.cend())
        return *it;
    if (const auto it = dirs.constFind(path); it != dirs.cend())
        return *it;
    return std::nullopt;
}

std::optional<VaultPath> VaultPrivate::storedCaseVariant(const VaultPath &path, const FileStat &disk) const
{
    if (disk.isDir || !isTakenCaseInsensitive(path))
        return std::nullopt;
    const QString lower = path.toLower();
    for (auto it = files.cbegin(); it != files.cend(); ++it) {
        if (it.key() == path || it.key().toLower() != lower)
            continue;
        const std::optional<FileStat> st = diskStat(it.key());
        if (st && sameStat(*st, disk))
            return it.key();
    }
    return std::nullopt;
}

QList<VaultChange> VaultPrivate::forgetTree(const VaultPath &path, ChangeSource source)
{
    QList<VaultPath> goneFiles;
    QList<VaultPath> goneDirs;
    if (files.contains(path))
        goneFiles.append(path);
    // Untracked folders (".brulion") may hold tracked files too.
    if (dirs.contains(path) || !vaultutil::isTracked(path)) {
        for (auto it = files.cbegin(); it != files.cend(); ++it) {
            if (vaultutil::isStrictlyWithin(it.key(), path))
                goneFiles.append(it.key());
        }
        for (auto it = dirs.cbegin(); it != dirs.cend(); ++it) {
            if (vaultutil::isWithin(it.key(), path))
                goneDirs.append(it.key());
        }
    }
    std::ranges::sort(goneFiles);
    QList<VaultChange> out;
    for (const VaultPath &file : std::as_const(goneFiles)) {
        unwatch(file);
        untrackFile(file);
        out.append(VaultChange{ChangeType::Deleted, file, {}, source});
    }
    for (const VaultPath &dir : std::as_const(goneDirs)) {
        unwatch(dir);
        untrackDir(dir);
    }
    forgetDiskNames(path);
    syncConfigFolderWatch();
    return out;
}

QList<VaultChange> VaultPrivate::takeInKindChange(const VaultPath &path, bool isDirNow)
{
    // The cache may disagree with the disk about what `path` is (a folder replaced by a file
    // behind our back): take that in first, so an operation on it reports and forgets exactly
    // what is there instead of leaving the old entries behind.
    const std::optional<FileStat> known = knownStat(path);
    if (!known || known->isDir == isDirNow)
        return {};
    return reconcile(ScanScope{{path}, {}, {}}, ChangeSource::External);
}

void VaultPrivate::reset()
{
    files.clear();
    dirs.clear();
    lowerCounts.clear();
    diskNames.clear();
    hashes.clear();
    contents.clear();
    bomPaths.clear();
    staleContent.clear();
    unsettled.clear();
    childFiles.clear();
    childDirs.clear();
    sortedFiles.clear();
    sortedFilesValid = false;
    sortedMarkdown.clear();
    sortedMarkdownValid = false;
    sortedDirs.clear();
    sortedDirsValid = false;
    folderStamps.clear();
    ownEchoes.clear();
    fineClockFolders.clear();
    pendingDirs.clear();
    pendingFiles.clear();
    batchTimer.stop();
}

// ---------------------------------------------------------------------------------------------
// VaultPrivate: content
// ---------------------------------------------------------------------------------------------

bool VaultPrivate::isTextual(const VaultPath &path) const
{
    // Text by extension, or read/written as text through readText()/writeText() before.
    return vaultutil::isTextPath(path) || contents.contains(path);
}

bool VaultPrivate::comparesContent(const FileStat &stat) const
{
    // Bigger files (a CSV export, a log) are compared by size and modification time like binary
    // files: scans never read them, so memory stays bounded whatever lands in the vault.
    return stat.size <= ContentCache::kMaxItemBytes && isTextual(stat.path);
}

void VaultPrivate::rememberContent(const VaultPath &path, const QByteArray &bytes, bool asText, const QString &hash,
                                   const QString *text, std::optional<bool> encodesBack)
{
    const QString &known = *hashes.insert(path, hash.isEmpty() ? text::fnv1a64Hex(bytes) : hash);
    if (bytes.startsWith(vaultutil::utf8Bom()))
        bomPaths.insert(path);
    else
        bomPaths.remove(path);
    if (!asText && !isTextual(path))
        return;
    if (text)
        contents.put(path, bytes, *text, known.toULongLong(nullptr, 16), encodesBack);
    else
        contents.put(path, bytes);
}

QByteArray VaultPrivate::readDisk(const VaultPath &path, qint64 limit, bool *ok) const
{
    vaultutil::ContentRead read = vaultutil::readContent(absPath(path), limit);
    *ok = read.ok();
    return std::move(read.bytes);
}

QString VaultPrivate::readFailure(const vaultutil::ContentRead &read)
{
    switch (read.status) {
    case vaultutil::ContentRead::Status::Link:
        //: The reason in "Cannot read %1: %2"
        return Vault::tr("links to files are not followed");
    case vaultutil::ContentRead::Status::TooBig:
        //: The reason in "Cannot read %1: %2"; %1 = 1024
        return Vault::tr("it is larger than %1 MB").arg(kMaxReadBytes / (1024 * 1024));
    case vaultutil::ContentRead::Status::Ok:
    case vaultutil::ContentRead::Status::Failed: break;
    }
    return read.error;
}

QByteArray VaultPrivate::readFile(const VaultPath &path, bool asText, bool *ok, QString *text)
{
    *ok = false;
    if (!requireOpen())
        return {};
    if (path.isEmpty()) {
        fail(Vault::tr("Cannot read: empty path"));
        return {};
    }
    const bool tracked = vaultutil::isTracked(path);
    resolveSpelling(path);
    if (behindUnfollowedLink(path)) {
        //: The reason in "Cannot read %1: %2"
        fail(Vault::tr("Cannot read %1: %2").arg(path, Vault::tr("it is in a linked folder that is not followed")));
        if (files.contains(path))
            scheduleCheck(path); // the link changed behind our back
        return {};
    }
    // Stat before reading: if the file changes in between, the content read is newer than the
    // stat, which only causes one harmless check later.
    const std::optional<FileStat> before = tracked ? diskStat(path) : std::nullopt;
    vaultutil::ContentRead read = vaultutil::readContent(absPath(path), kMaxReadBytes);
    if (!read.ok()) {
        fail(Vault::tr("Cannot read %1: %2").arg(path, readFailure(read)));
        if (files.contains(path))
            scheduleCheck(path); // gone (or turned into a link) behind our back
        return {};
    }
    *ok = true;
    if (text)
        *text = vaultutil::decodeUtf8(read.bytes);
    if (tracked)
        takeRead(path, before, read.bytes, asText, text::fnv1a64Hex(read.bytes), text);
    return std::move(read.bytes);
}

void VaultPrivate::takeRead(const VaultPath &path, const std::optional<FileStat> &before, const QByteArray &bytes,
                            bool asText, const QString &hash, const QString *text, std::optional<bool> encodesBack)
{
    const auto known = files.constFind(path);
    if (known == files.cend() || !before || !sameStat(*before, *known)) {
        scheduleCheck(path); // changed or created behind our back: report it soon
    } else if (const auto old = hashes.constFind(path); old != hashes.cend() && *old != hash) {
        // Other content behind an unchanged stat (coarse timestamps: FAT, network mounts):
        // keep the known hash and content so the check reports it and History keeps the old.
        staleContent.insert(path);
        scheduleCheck(path);
    } else {
        const bool sameAsKnown = hashes.value(path) == hash;
        rememberContent(path, bytes, asText, hash, text, encodesBack);
        if (sameAsKnown && unsettled.contains(path))
            settleIfDue(path);
        else
            noteUnsettled(*before, false);
    }
}

void VaultPrivate::noteUnsettled(const FileStat &stat, bool ownWrite, std::optional<bool> fineStamp)
{
    const VaultPath &path = stat.path;
    const qint64 nowMs = VaultPrivate::nowMs();
    // Only what listings compare by content (a binary file's verification would report it
    // modified each time). Another program's write is recent by its own stamp (whose clock may be
    // a network server's: off by more than kSettleMs, such a write is not caught here).
    const bool recent = ownWrite || std::abs(nowMs - stat.mtime) < vaultutil::kSettleMs;
    if (!recent || !comparesContent(stat)
        || (fineStamp ? *fineStamp : vaultutil::fineMtime(absPath(path)).has_value())) {
        unsettled.remove(path);
        return;
    }
    if (!unsettled.contains(path) && unsettled.size() >= kMaxUnsettled) {
        auto oldest = unsettled.begin(); // (rare: thousands of notes written within seconds)
        for (auto it = unsettled.begin(); it != unsettled.end(); ++it) {
            if (*it < *oldest)
                oldest = it;
        }
        unsettled.erase(oldest);
    }
    unsettled.insert(path, nowMs);
}

void VaultPrivate::settleIfDue(const VaultPath &path)
{
    // A comparison after the tick has passed saw any write of that tick; later ones move the stamp.
    if (const auto it = unsettled.constFind(path);
        it != unsettled.cend() && nowMs() - *it >= vaultutil::kSettleMs)
        unsettled.erase(it);
}

void VaultPrivate::snapshotCached(const VaultPath &path, ChangeSource reason)
{
    snapshotCached(path, changeSourceName(reason));
}

void VaultPrivate::snapshotCached(const VaultPath &path, const QString &reason)
{
    if (!history)
        return;
    const std::optional<QByteArray> bytes = contents.get(path);
    if (!bytes)
        return;
    // The bytes as they were: a BOM, CRLF or a legacy encoding stays recoverable.
    if (!history->snapshotBytes(path, *bytes, reason))
        qCWarning(lcVault).noquote() << "History snapshot failed:" << history->errorString();
}

bool VaultPrivate::usesBom(const VaultPath &path) const
{
    // Known content (writeFile refreshes it first) answers; otherwise look at the file itself
    // (unseen, untracked or too big to read).
    if (hashes.contains(path) && !staleContent.contains(path))
        return bomPaths.contains(path);
    QFile file(absPath(path));
    return file.open(QIODevice::ReadOnly) && file.read(3) == vaultutil::utf8Bom();
}

// ---------------------------------------------------------------------------------------------
// VaultPrivate: writing
// ---------------------------------------------------------------------------------------------

bool VaultPrivate::ensureDirs(const VaultPath &dir, QList<VaultChange> &changes)
{
    if (dir.isEmpty() || (dirs.contains(dir) && isDirOnDisk(dir)))
        return true;
    VaultPath cur;
    const QStringList segments = dir.split(u'/');
    for (const QString &segment : segments) {
        cur = cur.isEmpty() ? segment : cur + u'/' + segment;
        if (isDirOnDisk(cur)) {
            // A folder created behind our back: take in what it holds first.
            if (vaultutil::isTracked(cur) && !dirs.contains(cur))
                changes += reconcile(ScanScope{{cur}, {}, {}}, ChangeSource::External);
            continue;
        }
        const QFileInfo info(absPath(cur));
        if (info.exists() || info.isSymLink())
            return fail(Vault::tr("Cannot create the folder %1: a file or link with that name exists").arg(cur));
        if (!QDir().mkdir(info.absoluteFilePath()))
            return fail(Vault::tr("Cannot create the folder %1").arg(cur));
        if (vaultutil::isTracked(cur)) {
            if (const std::optional<FileStat> st = diskStat(cur))
                trackDir(*st);
            watchDir(cur);
        } else if (cur == vaultutil::configFolder()) {
            watchDir(cur);
        }
    }
    return true;
}

void VaultPrivate::refreshKnownContent(const VaultPath &path, bool asText, qint64 newSize, QList<VaultChange> &changes,
                                       const DiskRead *read)
{
    const qint64 size = files.value(path).size;
    const bool textual = asText || isTextual(path);
    // Text is read when History needs its content or when it is small enough to verify that
    // nothing changed behind an unchanged stat; binary content only when its hash is unknown
    // and the size alone cannot tell. Nothing above the cache limit is ever read here.
    const bool needed = textual ? (!hashes.contains(path) || !contents.contains(path) || size <= kVerifyBytes
                                   || unsettled.contains(path))
                                : (!hashes.contains(path) && size == newSize);
    if (!needed || size > ContentCache::kMaxItemBytes)
        return;
    bool ok = true;
    // What the caller read a moment ago, behind the same stat, is what a read now would give
    // (the same race as reading again: a change that keeps size and modification time).
    const QByteArray current = read ? read->bytes : readDisk(path, ContentCache::kMaxItemBytes, &ok);
    if (!ok)
        return;
    const auto hash = hashes.constFind(path);
    // The content the vault holds already comes with its hash (rememberContent() keeps both).
    const QString currentHash =
            hash != hashes.cend() && contents.holds(path, current) ? *hash : text::fnv1a64Hex(current);
    if (hash != hashes.cend() && *hash != currentHash) {
        // Changed behind our back without a visible stat change (coarse timestamps).
        staleContent.insert(path);
        changes += reconcile(ScanScope{{}, {}, {path}}, ChangeSource::External);
    } else {
        rememberContent(path, current, textual, currentHash);
    }
}

bool VaultPrivate::writeFile(const VaultPath &path, const QByteArray &bytes, ChangeSource source, bool asText,
                             QList<VaultChange> &changes, const DiskRead *read, const vaultutil::ReadMark *expect,
                             bool *changedMeanwhile, const StagedContent *staged)
{
    if (path.isEmpty())
        return fail(Vault::tr("Cannot write: empty path"));
    if (!read && !expect) // (the caller who read it resolved its spelling just before)
        resolveSpelling(path);
    const std::optional<FileStat> disk = diskStat(path);
    // A compare-and-swap: changed since the caller's read (or there now, when nothing was), the
    // file is taken in (External, its predecessor in History) instead of being written over.
    const auto changedSinceRead = [&] {
        if (changedMeanwhile)
            *changedMeanwhile = true;
        if (vaultutil::isTracked(path)) {
            if (files.contains(path))
                staleContent.insert(path); // (read again: an unchanged stat proves nothing here)
            changes += reconcile(ScanScope{{}, {}, {path}}, ChangeSource::External);
        }
        //: The reason in "Cannot write %1: %2"
        const QString why = Vault::tr("another program changed it meanwhile");
        return fail(Vault::tr("Cannot write %1: %2").arg(path, why));
    };
    // The caller's read stands for the file only while its stat is the one it read behind.
    if (read && (!disk || !sameStat(*disk, read->stat) || read->bytes.size() > ContentCache::kMaxItemBytes))
        read = nullptr;
    if (dirs.contains(path) || (disk && disk->isDir))
        return fail(Vault::tr("Cannot write %1: it is a folder").arg(path));
    // QSaveFile writes through symlinks, to wherever they point (outside the vault), and creates
    // the target of one that leads nowhere: no link to a file is written (diskStat() knows none).
    // Such links are not listed either.
    if (!disk && QFileInfo(absPath(path)).isSymLink())
        return fail(Vault::tr("Cannot write %1: it is a link that does not lead to a file").arg(path));
    if (expect
        && (expect->absent ? disk.has_value() : !disk || disk->size != expect->size || disk->mtime != expect->mtimeMs))
        return changedSinceRead();
    const bool tracked = vaultutil::isTracked(path);
    if (tracked) {
        // Case-insensitive storage (Android shared storage, Windows, macOS): `path` reaches a
        // known file spelled differently; update that one instead of tracking a duplicate.
        if (!files.contains(path) && disk) {
            if (const std::optional<VaultPath> variant = storedCaseVariant(path, *disk))
                return writeFile(*variant, bytes, source, asText, changes, nullptr, expect, changedMeanwhile, staged);
        }
        const auto known = files.constFind(path);
        const bool changedBehind = known == files.cend() ? disk.has_value() : (!disk || !sameStat(*disk, *known));
        if (changedBehind) {
            // Take in what other programs did first: reported as External and kept in History
            // instead of being overwritten without a trace.
            changes += reconcile(ScanScope{{}, {}, {path}}, ChangeSource::External);
            read = nullptr; // (the scan read it again)
        }
        if (files.contains(path))
            refreshKnownContent(path, asText, staged ? staged->size : bytes.size(), changes, read);
    }
    // Text written to a file that has a byte order mark keeps it (editors such as Notepad add one).
    QByteArray data = bytes;
    if (!staged && asText && !data.startsWith(vaultutil::utf8Bom()) && usesBom(path))
        data.prepend(vaultutil::utf8Bom());
    const QString dataHash = !tracked ? QString() : staged ? staged->hash : text::fnv1a64Hex(data);
    if (tracked && files.contains(path)) {
        if (hashes.value(path) == dataHash)
            return true; // unchanged: no write, no change
        snapshotCached(path, historyReason.isEmpty() ? changeSourceName(source) : historyReason);
    }
    const bool existed = tracked ? files.contains(path) : disk.has_value();
    const VaultPath dir = paths::dirname(path);
    if (!ensureDirs(dir, changes))
        return false;
    const bool pendingBefore = foreignBatchPending(dir);
    const std::function<void()> hook =
            beforeRenameHook ? std::function<void()>([this, &path] { beforeRenameHook(path); }) : nullptr;
    const vaultutil::StampedSave save =
            staged ? vaultutil::commitStagedStamped(absPath(path), staged->file, hook, expect, probesFolderClock(dir))
                   : vaultutil::saveAtomicallyStamped(absPath(path), data, hook, expect, probesFolderClock(dir));
    if (save.changed)
        return changedSinceRead();
    if (!save.ok)
        return fail(Vault::tr("Cannot write %1: %2").arg(path, save.error));
    if (!tracked)
        return true;
    const std::optional<FileStat> written = diskStat(path);
    if (!written)
        return fail(Vault::tr("%1 disappeared right after it was written").arg(path));
    trackFile(*written);
    if (watcher) // (only once the file is tracked: a file gone at once lists its folder)
        noteOwnWrite(dir, save, pendingBefore);
    // Known hash = what we wrote: the watcher's echo of this write is recognised as such.
    if (staged) {
        // (Its content is not kept: a staged file is a large one, read in pieces.)
        hashes.insert(path, dataHash);
        if (staged->bom)
            bomPaths.insert(path);
        else
            bomPaths.remove(path);
        contents.remove(path);
    } else {
        rememberContent(path, data, asText, dataHash);
    }
    noteUnsettled(*written, true, save.fineStamps);
    watchFile(path);
    changes.append(VaultChange{existed ? ChangeType::Modified : ChangeType::Created, path, {}, source});
    return true;
}

bool VaultPrivate::write(const VaultPath &path, const QByteArray &bytes, ChangeSource source, bool asText,
                         const DiskRead *read, const vaultutil::ReadMark *expect, bool *changedMeanwhile,
                         const StagedContent *staged)
{
    if (!requireOpen() || !requireStorage())
        return false;
    QList<VaultChange> changes;
    const bool ok = writeFile(path, bytes, source, asText, changes, read, expect, changedMeanwhile, staged);
    finish(changes);
    return ok;
}

VaultPath VaultPrivate::create(const VaultPath &path, const QByteArray &bytes, ChangeSource source, bool asText,
                               const StagedContent *staged)
{
    if (!requireOpen() || !requireStorage())
        return {};
    // A folder that exists in another letter case is that folder (one folder on case-insensitive
    // storage): "projekty/Dom.md" goes into "Projekty/".
    const VaultPath base = existingCase(paths::normalize(path), true);
    if (base.isEmpty()) {
        fail(Vault::tr("Cannot create a file with an empty name"));
        return {};
    }
    const VaultPath target = vaultutil::uniqueName(base, [this](const VaultPath &candidate) {
        return isTakenCaseInsensitive(candidate) || existsOnDisk(candidate);
    });
    return write(target, bytes, source, asText, nullptr, nullptr, nullptr, staged) ? target : VaultPath();
}

std::optional<StagedContent> VaultPrivate::readStaged(const QString &file)
{
    QFile in(file);
    if (QFileInfo(file).isSymLink() || !in.open(QIODevice::ReadOnly)) {
        fail(Vault::tr("Cannot read %1: %2").arg(file, in.errorString()));
        return std::nullopt;
    }
    StagedContent staged;
    staged.file = file;
    text::Fnv1a64 hash;
    QByteArray piece(Vault::PieceBytes, Qt::Uninitialized);
    for (;;) {
        const qint64 got = in.read(piece.data(), piece.size());
        if (got < 0) {
            fail(Vault::tr("Cannot read %1: %2").arg(file, in.errorString()));
            return std::nullopt;
        }
        if (got == 0)
            break;
        if (staged.size == 0)
            staged.bom = QByteArrayView(piece).first(got).startsWith(vaultutil::utf8Bom());
        hash.add(QByteArrayView(piece).first(got));
        staged.size += got;
    }
    staged.hash = hash.hex();
    return staged;
}

void VaultPrivate::removeLeftovers(const QStringList &rels)
{
    // A write stopped between its temporary file and the rename (a crash, a kill, a power cut)
    // leaves the file behind: the vault ignores it, sync and backups leave it out, but it takes
    // space and shows in file managers. Only those found while listing the vault's own folders
    // (links it does not follow are never entered) and old enough (vaultutil::removeLeftoverTemp()).
    const qint64 nowMs = VaultPrivate::nowMs();
    int removed = 0;
    for (const QString &rel : rels) {
        if (vaultutil::removeLeftoverTemp(absOfDiskRel(rel), nowMs))
            ++removed;
    }
    if (history)
        removed += history->removeLeftovers(nowMs);
    if (removed > 0)
        qCInfo(lcVault).noquote() << u"Removed %1 leftover temporary file(s) of interrupted writes"_s.arg(removed);
}

// ---------------------------------------------------------------------------------------------
// VaultPrivate: config and change delivery
// ---------------------------------------------------------------------------------------------

std::optional<QByteArray> VaultPrivate::readObsidianSetting(const QString &path, QStringList &warnings) const
{
    const QFileInfo info(absPath(path));
    if (!info.isFile() || info.isSymLink()) // a link to a file is none to the vault
        return std::nullopt;
    if (info.size() > kMaxConfigBytes) {
        warnings.append(u"%1 is too big (%2 bytes); not used"_s.arg(path).arg(info.size()));
        return std::nullopt;
    }
    bool ok = false;
    const QByteArray bytes = readDisk(path, kMaxConfigBytes, &ok);
    if (!ok) {
        warnings.append(u"Cannot read %1"_s.arg(path));
        return std::nullopt;
    }
    return bytes;
}

QString VaultPrivate::readSettingsNote(ParsedVaultConfig &parsed)
{
    settingsNotePath.clear();
    settingsNoteText.clear();
    for (const QString &name : settingsnote::noteNames()) {
        const auto known = files.constFind(name);
        if (known == files.cend() || known->size > kMaxConfigBytes)
            continue;
        bool ok = false;
        const QString text = QString::fromUtf8(readDisk(name, kMaxConfigBytes, &ok));
        if (!ok || !settingsnote::isSettingsNote(text))
            continue;
        settingsNotePath = name;
        settingsNoteText = text;
        parsed = settingsnote::mergedOver(parsed, text);
        return text;
    }
    return {};
}

bool VaultPrivate::loadConfig(bool quiet, bool rereadObsidian)
{
    ParsedVaultConfig parsed;
    QStringList adopted;
    const QString path = vaultConfigPath();
    const auto known = files.constFind(path);
    const bool obsidianVault =
            known == files.cend() && (rereadObsidian ? isDirOnDisk(u".obsidian"_s) : obsidianFiles.has_value());
    if (!obsidianVault)
        obsidianFiles.reset();
    if (known != files.cend() && known->size > kMaxConfigBytes) {
        parsed.warnings.append(u"%1 is too big (%2 bytes); using the defaults"_s.arg(path).arg(known->size));
    } else if (known != files.cend()) {
        bool ok = false;
        const QByteArray bytes = readDisk(path, kMaxConfigBytes, &ok);
        if (ok)
            parsed = parseVaultConfig(bytes);
        else
            parsed.warnings.append(u"Cannot read %1"_s.arg(path));
    } else if (obsidianVault) {
        // An Obsidian vault Brulion has no settings for yet: its journal, template and
        // attachment settings are the defaults (in memory; saveConfig() makes them the file's).
        if (rereadObsidian) {
            ObsidianRead read;
            read.files.dailyNotes = readObsidianSetting(obsidianDailyNotesPath(), read.warnings);
            read.files.app = readObsidianSetting(obsidianAppPath(), read.warnings);
            read.files.templates = readObsidianSetting(obsidianTemplatesPath(), read.warnings);
            read.files.corePlugins = readObsidianSetting(obsidianCorePluginsPath(), read.warnings);
            obsidianFiles = std::move(read);
        }
        parsed.warnings += obsidianFiles->warnings;
        ObsidianAdoption adoption = adoptObsidianSettings(obsidianFiles->files, files.keys());
        parsed.config = std::move(adoption.config);
        parsed.warnings += adoption.warnings;
        adopted = std::move(adoption.adoptedKeys);
    }
    const QString notePath = settingsNotePath, noteText = settingsNoteText;
    readSettingsNote(parsed);
    if (!quiet || parsed.warnings != configWarnings) {
        for (const QString &warning : std::as_const(parsed.warnings))
            qCWarning(lcVault).noquote() << warning;
    }
    if (!adopted.isEmpty() && adopted != configFromObsidian)
        qCInfo(lcVault).noquote() << u"Settings taken from .obsidian/: %1"_s.arg(adopted.join(u", "_s));
    const bool differs = !sameVaultConfig(config, parsed.config) || adopted != configFromObsidian
                         || parsed.warnings != configWarnings || notePath != settingsNotePath
                         || noteText != settingsNoteText; // (its layout block, its comments: shown elsewhere)
    config = std::move(parsed.config);
    rawConfig = std::move(parsed.raw);
    configWarnings = std::move(parsed.warnings);
    configFromObsidian = std::move(adopted);
    return differs;
}

void VaultPrivate::finish(const QList<VaultChange> &changes, quint64 ticket)
{
    if (changes.isEmpty())
        return;
    if (settling > 0) { // (a read merged a write: reported from the event loop)
        report([this, changes, ticket] { finish(changes, ticket); });
        return;
    }
    reportDeferred();
    reporting.append(ticket);
    const auto popTicket = qScopeGuard([this] { reporting.removeLast(); });
    const QString configPath = vaultConfigPath();
    // (config.json, or a page that is — or could be — the settings note.)
    const QStringList noteNames = settingsnote::noteNames();
    const bool configTouched = std::ranges::any_of(changes, [&](const VaultChange &c) {
        return c.path == configPath || c.oldPath == configPath || noteNames.contains(c.path) || noteNames.contains(c.oldPath);
    });
    // Without config.json the settings taken from .obsidian/ depend on the tracked files (the
    // guards of adoptObsidianSettings, the day at the top): checked again when files come or go
    // — say, Brulion's journals/ arriving on a new device after .obsidian/.
    const bool guardedFilesCameOrWent =
            obsidianFiles && scanStatus.isOk() && std::ranges::any_of(changes, [](const VaultChange &c) {
                return c.type != ChangeType::Modified
                       && (obsidianAdoptionDependsOn(c.path)
                           || (!c.oldPath.isEmpty() && obsidianAdoptionDependsOn(c.oldPath)));
            });
    const bool configDiffers = configTouched ? loadConfig() : guardedFilesCameOrWent && loadConfig(true, false);
    Q_EMIT q->changed(changes);
    if (configDiffers)
        Q_EMIT q->configChanged();
}

// ---------------------------------------------------------------------------------------------
// Vault
// ---------------------------------------------------------------------------------------------

Vault::Vault(const QString &rootPath, const QString &deviceStatePath, QObject *parent)
    : QObject(parent), d(std::make_unique<VaultPrivate>(this, rootPath, deviceStatePath))
{
    qRegisterMetaType<brulion::VaultChange>();
    qRegisterMetaType<QList<brulion::VaultChange>>();
    if (!d->root.isEmpty())
        d->id = idForPath(d->root);
}

Vault::~Vault()
{
    d->abandonWrites();
    d->stopWatching();
    d->store->flush();
}

QString Vault::idForPath(const QString &rootPath)
{
    // Canonical path of the nearest existing folder plus the missing rest: a vault folder that
    // open() has yet to create gets the id it will have afterwards, even below a symlinked
    // parent (/sdcard -> /storage/emulated/0) — the device state folder is named by it.
    const QString clean = QDir::cleanPath(QFileInfo(rootPath).absoluteFilePath());
    QString existing = clean;
    QStringList missing;
    QString canonical = QFileInfo(existing).canonicalFilePath();
    while (canonical.isEmpty()) {
        const QFileInfo info(existing);
        const QString parent = info.path();
        if (parent == existing || info.fileName().isEmpty())
            break;
        missing.prepend(info.fileName());
        existing = parent;
        canonical = QFileInfo(existing).canonicalFilePath();
    }
    if (canonical.isEmpty())
        return text::fnv1a64Hex(clean.toUtf8());
    if (!missing.isEmpty())
        canonical = withTrailingSlash(canonical) + missing.join(u'/');
    return text::fnv1a64Hex(canonical.toUtf8());
}

bool Vault::open(QString *error)
{
    const auto failed = [&](const QString &message) {
        d->fail(message);
        if (error)
            *error = message;
        return false;
    };
    if (d->root.isEmpty())
        return failed(tr("No vault folder given"));
    const QFileInfo info(d->root);
    if (info.exists() && !info.isDir())
        return failed(tr("%1 is not a folder").arg(d->root));
    if (!info.exists() && !QDir().mkpath(d->root))
        return failed(tr("Cannot create the folder %1").arg(d->root));
    d->waitForWrites(); // (their results belong to the notebook as it was)
    ++d->generation;
    QElapsedTimer openTimer;
    openTimer.start();
    const bool watch = d->watchRequested; // also when requested before the first open()
    d->stopWatching();
    d->reset();
    d->canonicalRoot = QFileInfo(d->root).canonicalFilePath();
    d->storageId = d->probeStorage();
    DiskListing listing;
    listing.trees.insert(QString());
    d->listChildren(QString(), QString(), true, listing);
    d->adoptListing(listing);
    d->id = idForPath(d->root);
    d->isOpen = true;
    d->error.clear();
    d->noteListing(listing, true);
    d->removeLeftovers(listing.leftovers);
    const bool configDiffers = d->loadConfig();
    if (watch)
        d->startWatching();
    qCInfo(lcVault).noquote() << u"Notebook opened: %1 files, %2 folders in %3"_s.arg(d->files.size())
                                         .arg(d->dirs.size())
                                         .arg(logging::formatMs(openTimer.elapsed()));
    if (configDiffers)
        Q_EMIT configChanged();
    return true;
}

bool Vault::isOpen() const
{
    return d->isOpen;
}

QString Vault::id() const
{
    return d->id;
}

QString Vault::rootPath() const
{
    return d->root;
}

QString Vault::deviceStatePath() const
{
    return d->statePath;
}

QString Vault::absolutePath(const VaultPath &path) const
{
    return d->absPath(paths::normalize(path));
}

bool Vault::reaches(const VaultPath &path) const
{
    const VaultPath p = paths::normalize(path);
    if (p.isEmpty())
        return true;
    if (d->behindUnfollowedLink(p))
        return false;
    const QFileInfo info(d->absPath(p));
    return !info.isSymLink() || (info.isDir() && d->followsLink(info, d->diskRel(paths::dirname(p))));
}

void Vault::setFollowsOutsideLinks(bool follow)
{
    if (d->followOutsideLinks == follow)
        return;
    d->waitForWrites();
    d->followOutsideLinks = follow;
    if (d->isOpen)
        rescan(); // the linked folders' files come or go (changed())
}

bool Vault::followsOutsideLinks() const
{
    return d->followOutsideLinks;
}

bool Vault::skippedOutsideLinks() const
{
    return d->outsideLinksSkipped;
}

QString Vault::errorString() const
{
    return d->error;
}

const VaultConfig &Vault::config() const
{
    return d->config;
}

QStringList Vault::configWarnings() const
{
    return d->configWarnings;
}

QStringList Vault::configAdoptedFromObsidian() const
{
    return d->configFromObsidian;
}

bool Vault::saveConfig(const VaultConfig &config)
{
    d->waitForWrites();
    // The settings note's changed keys in place (docs/NOTEBOOK-SETTINGS.md "Writing"), and config.json
    // with every value, for a Brulion that reads only that.
    const QJsonObject changed = settingsnote::changedSettings(d->config, config);
    const QString notePath = d->settingsNotePath;
    if (!notePath.isEmpty() && !changed.isEmpty()) {
        bool ok = false;
        QString note = QString::fromUtf8(d->readDisk(notePath, kMaxConfigBytes, &ok));
        if (ok && settingsnote::isSettingsNote(note)) {
            for (auto it = changed.constBegin(); it != changed.constEnd(); ++it)
                note = settingsnote::withSetting(note, it.key(), it.value());
            if (!d->write(notePath, note.toUtf8(), ChangeSource::User, true))
                return false;
        }
    }
    return d->write(vaultConfigPath(), serializeVaultConfig(config, d->rawConfig), ChangeSource::User, true);
}

QString Vault::settingsNote() const
{
    return d->settingsNotePath;
}

QString Vault::settingsNoteText() const
{
    return d->settingsNoteText;
}

QByteArray Vault::configJson() const
{
    return serializeVaultConfig(d->config, d->rawConfig);
}

QList<FileStat> Vault::files() const
{
    if (!d->sortedFilesValid) {
        d->sortedFiles.clear();
        for (const FileStat &st : std::as_const(d->files)) {
            if (!paths::isIgnored(st.path))
                d->sortedFiles.append(st);
        }
        std::ranges::sort(d->sortedFiles, byPath);
        d->sortedFilesValid = true;
    }
    return d->sortedFiles;
}

QList<FileStat> Vault::markdownFiles() const
{
    if (!d->sortedMarkdownValid) {
        d->sortedMarkdown.clear();
        for (const QList<FileStat> all = files(); const FileStat &st : all) {
            if (paths::isMarkdown(st.path))
                d->sortedMarkdown.append(st);
        }
        d->sortedMarkdownValid = true;
    }
    return d->sortedMarkdown;
}

QList<FileStat> Vault::folders() const
{
    if (!d->sortedDirsValid) {
        d->sortedDirs = d->dirs.values();
        std::ranges::sort(d->sortedDirs, byPath);
        d->sortedDirsValid = true;
    }
    return d->sortedDirs;
}

bool Vault::exists(const VaultPath &path) const
{
    const VaultPath p = paths::normalize(path);
    d->settleWritesTo(p);
    return !p.isEmpty() && (d->files.contains(p) || d->dirs.contains(p));
}

std::optional<FileStat> Vault::stat(const VaultPath &path) const
{
    // The writes in flight first: a caller checking the stat before it writes (a sync's
    // "unchanged since the plan" guard) must see the editor's write, not the stat before it. Their
    // reports wait for the event loop (settleWrites()): a stat() inside a dataview query changes
    // nothing the query holds.
    const VaultPath p = paths::normalize(path);
    d->settleWritesTo(p);
    return d->knownStat(p);
}

VaultPath Vault::existingCase(const VaultPath &path) const
{
    return d->existingCase(paths::normalize(path), false);
}

QString Vault::readText(const VaultPath &path, bool *ok)
{
    d->settleWrites();
    bool good = false;
    QString text;
    d->readFile(paths::normalize(path), true, &good, &text);
    if (ok)
        *ok = good;
    return text;
}

DetachedRead Vault::readDetached(const VaultPath &path, const QString &absolutePath)
{
    DetachedRead out;
    // (The checks of each path and of the text, here on the reader's thread: adoptRead() on the
    // vault's takes them — 10 000 of them while a notebook loads.)
    out.path = paths::normalize(path);
    out.tracked = vaultutil::isTracked(out.path); // (false for an empty path)
    const QFileInfo info(absolutePath);
    if (info.isFile())
        out.statBefore = statOf(info, path);
    vaultutil::ContentRead read = vaultutil::readContent(absolutePath, kMaxReadBytes);
    if (!read.ok()) {
        out.error = VaultPrivate::readFailure(read);
        return out;
    }
    out.ok = true;
    out.bytes = std::move(read.bytes);
    out.hash = text::fnv1a64Hex(out.bytes);
    out.text = vaultutil::decodeUtf8(out.bytes);
    out.textEncodesBack = ContentCache::encodesBack(out.bytes, out.text);
    return out;
}

void Vault::adoptRead(const DetachedRead &read)
{
    d->settleWrites();
    const VaultPath &path = read.path; // (normalized by readDetached())
    if (!d->requireOpen() || path.isEmpty())
        return;
    if (!read.ok) {
        d->fail(tr("Cannot read %1: %2").arg(path, read.error));
        if (d->files.contains(path))
            d->scheduleCheck(path); // gone behind our back
        return;
    }
    if (read.tracked)
        d->takeRead(path, read.statBefore, read.bytes, true, read.hash, &read.text, read.textEncodesBack);
}

QByteArray Vault::readBinary(const VaultPath &path, bool *ok)
{
    d->settleWrites();
    bool good = false;
    QByteArray bytes = d->readFile(paths::normalize(path), false, &good);
    if (ok)
        *ok = good;
    return bytes;
}

bool Vault::writeText(const VaultPath &path, const QString &content, ChangeSource source)
{
    d->waitForWrites();
    return d->write(paths::normalize(path), content.toUtf8(), source, true);
}

bool Vault::writeBinary(const VaultPath &path, const QByteArray &data, ChangeSource source)
{
    d->waitForWrites();
    return d->write(paths::normalize(path), data, source, false);
}

WriteOutcome Vault::writeTextIfUnchanged(const VaultPath &rawPath, const QString &content, const QString &expected,
                                         ChangeSource source)
{
    d->waitForWrites();
    if (!d->requireOpen() || !d->requireStorage())
        return WriteOutcome::Failed;
    const VaultPath path = paths::normalize(rawPath);
    if (path.isEmpty()) {
        d->fail(tr("Cannot write: empty path"));
        return WriteOutcome::Failed;
    }
    d->resolveSpelling(path);
    // What the file holds now — on disk, not what the vault remembers: another program may have
    // written it a moment ago, before its change reached the vault. (A link to a file, or a file
    // in a linked folder the vault does not follow, is none: write() refuses it.)
    std::optional<DiskRead> read;
    // What the file is right before the read: the write's rename goes over nothing else (a file
    // that appeared meanwhile included). Only for what the vault sees: a file, or nothing at all
    // (a link or a file behind one is refused by write(), as before).
    vaultutil::ReadMark mark = vaultutil::markBeforeRead(d->absPath(path));
    const std::optional<FileStat> disk = d->diskStat(path);
    const bool marked = disk ? !disk->isDir : mark.absent;
    if (disk && !disk->isDir) {
        bool ok = false;
        QByteArray bytes = d->readDisk(path, kMaxReadBytes, &ok);
        if (!ok) {
            d->fail(tr("Cannot read %1").arg(path));
            return WriteOutcome::Failed;
        }
        // The exact bytes decide, never a hash (sync can bring content crafted to collide).
        if (vaultutil::decodeUtf8(bytes) != expected) {
            // Take the other program's change in now (External, its predecessor kept in
            // History), so the caller sees it, instead of overwriting it.
            if (vaultutil::isTracked(path)) {
                if (const auto hash = d->hashes.constFind(path);
                    hash != d->hashes.cend() && *hash != text::fnv1a64Hex(bytes))
                    d->staleContent.insert(path); // other content behind an unchanged stat
                d->finish(d->reconcile(ScanScope{{}, {}, {path}}, ChangeSource::External));
            }
            return WriteOutcome::Changed;
        }
        mark.bytes = bytes;
        read = DiskRead{*disk, std::move(bytes)};
    }
    // The write checks the content it just compared without reading the file again.
    bool changedMeanwhile = false;
    if (d->write(path, content.toUtf8(), source, true, read ? &*read : nullptr, marked ? &mark : nullptr,
                 &changedMeanwhile))
        return WriteOutcome::Written;
    return changedMeanwhile ? WriteOutcome::Changed : WriteOutcome::Failed;
}

VaultPath Vault::create(const VaultPath &path, const QString &content, ChangeSource source)
{
    d->waitForWrites();
    return d->create(path, content.toUtf8(), source, true);
}

VaultPath Vault::createBinary(const VaultPath &path, const QByteArray &data, ChangeSource source)
{
    d->waitForWrites();
    return d->create(path, data, source, false);
}

QString Vault::newStagingFile(const VaultPath &rawPath)
{
    d->waitForWrites();
    if (!d->requireOpen() || !d->requireStorage())
        return {};
    // The folder as create() would use it ("projekty/Dom.md" goes into "Projekty/").
    const VaultPath path = d->existingCase(paths::normalize(rawPath), true);
    if (path.isEmpty()) {
        d->fail(tr("Cannot write: empty path"));
        return {};
    }
    const VaultPath dir = paths::dirname(path);
    if (d->behindUnfollowedLink(path)) {
        //: The reason in "Cannot write %1: %2"
        d->fail(tr("Cannot write %1: %2").arg(path, tr("it is in a linked folder that is not followed")));
        return {};
    }
    QList<VaultChange> changes;
    const bool made = d->ensureDirs(dir, changes);
    d->finish(changes);
    if (!made)
        return {};
    QFile file;
    QString error;
    if (!vaultutil::createOwnTemp(d->absPath(dir), file, &error)) {
        d->fail(tr("Cannot write %1: %2").arg(path, error));
        return {};
    }
    return QFileInfo(file.fileName()).absoluteFilePath();
}

bool Vault::writeStaged(const VaultPath &path, const QString &stagedFile, ChangeSource source)
{
    d->waitForWrites();
    const std::optional<StagedContent> staged = d->readStaged(stagedFile);
    const bool ok = staged && d->write(paths::normalize(path), {}, source, false, nullptr, nullptr, nullptr, &*staged);
    QFile::remove(stagedFile); // (renamed away unless the write failed or changed nothing)
    return ok;
}

VaultPath Vault::createStaged(const VaultPath &path, const QString &stagedFile, ChangeSource source)
{
    d->waitForWrites();
    const std::optional<StagedContent> staged = d->readStaged(stagedFile);
    const VaultPath used = staged ? d->create(path, {}, source, false, &*staged) : VaultPath();
    QFile::remove(stagedFile);
    return used;
}

VaultPath Vault::createBinaryFrom(const VaultPath &path, const QString &sourceFile, ChangeSource source)
{
    QFile in(sourceFile);
    if (!in.open(QIODevice::ReadOnly)) {
        d->fail(tr("Cannot read %1: %2").arg(sourceFile, in.errorString()));
        return {};
    }
    const QString staging = newStagingFile(path);
    if (staging.isEmpty())
        return {};
    QFile out(staging);
    const auto failed = [&](const QString &why) {
        d->fail(tr("Cannot write %1: %2").arg(path, why));
        out.close();
        QFile::remove(staging);
        return VaultPath();
    };
    if (!out.open(QIODevice::WriteOnly))
        return failed(out.errorString());
    QByteArray piece(PieceBytes, Qt::Uninitialized);
    for (;;) {
        const qint64 got = in.read(piece.data(), piece.size());
        if (got < 0)
            return failed(in.errorString());
        if (got == 0)
            break;
        if (out.write(piece.constData(), got) != got)
            return failed(out.errorString());
    }
    if (!out.flush())
        return failed(out.errorString());
    out.close();
    return createStaged(path, staging, source);
}

std::unique_ptr<QFile> Vault::openForReading(const VaultPath &rawPath)
{
    d->settleWrites();
    if (!d->requireOpen())
        return nullptr;
    const VaultPath path = paths::normalize(rawPath);
    if (path.isEmpty()) {
        d->fail(tr("Cannot read: empty path"));
        return nullptr;
    }
    d->resolveSpelling(path);
    if (d->behindUnfollowedLink(path)) {
        d->fail(tr("Cannot read %1: %2").arg(path, tr("it is in a linked folder that is not followed")));
        return nullptr;
    }
    const QString abs = d->absPath(path);
    // QFile cannot open without following a link (no O_NOFOLLOW): the check comes first.
    const QFileInfo info(abs);
    if (info.isSymLink()) {
        //: The reason in "Cannot read %1: %2"
        d->fail(tr("Cannot read %1: %2").arg(path, tr("links to files are not followed")));
        return nullptr;
    }
    if (info.isDir()) {
        //: The reason in "Cannot read %1: %2"
        d->fail(tr("Cannot read %1: %2").arg(path, tr("it is a folder")));
        return nullptr;
    }
    auto file = std::make_unique<QFile>(abs);
    if (!file->open(QIODevice::ReadOnly)) {
        d->fail(tr("Cannot read %1: %2").arg(path, file->errorString()));
        return nullptr;
    }
    return file;
}

bool Vault::createFolder(const VaultPath &path)
{
    d->waitForWrites();
    if (!d->requireOpen() || !d->requireStorage())
        return false;
    const VaultPath p = paths::normalize(path);
    if (p.isEmpty())
        return d->fail(tr("Cannot create a folder with an empty name"));
    if (d->files.contains(p))
        return d->fail(tr("Cannot create the folder %1: a file with that name exists").arg(p));
    QList<VaultChange> changes;
    const bool ok = d->ensureDirs(p, changes);
    d->finish(changes);
    return ok;
}

History *Vault::history() const
{
    return d->history.get();
}

LocalStore *Vault::store() const
{
    return d->store;
}

void Vault::setHistoryReason(const QString &reason)
{
    d->historyReason = reason;
}

QString Vault::historyReason() const
{
    return d->historyReason;
}

void Vault::setClock(std::function<QDateTime()> clock)
{
    d->systemClock = !clock;
    d->clock = clock ? std::move(clock) : std::function<QDateTime()>(systemNow);
    if (d->history)
        d->history->setClock(d->clock);
}

} // namespace brulion
