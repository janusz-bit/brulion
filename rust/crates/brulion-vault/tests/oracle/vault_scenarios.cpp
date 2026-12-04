// The C++ Vault for the Rust port's differential test of whole scenarios
// (tests/oracle/vault_scenarios.py, tests/vault_scenarios_oracle.rs). Build (inside `nix develop`,
// after `scripts/dev-build.sh brulion_core_vault` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-vault/tests/oracle/vault_scenarios.cpp \
//       -Wl,--start-group build-clang/src/core/{vault,markdown,periodic,dates,fsrsfit,log,text,util}/*.a \
//       -Wl,--end-group -o vault-oracle $(pkg-config --libs Qt6Core Qt6Network)
// Run with TZ=UTC. Each stdin line is one scenario: the hex of its operations' UTF-8 (operations
// joined by U+001E, their fields by U+001F); each output line the hex of the dump's UTF-8 (the
// format tests/vault_scenarios_oracle.rs writes too). Every scenario runs in a fresh temporary
// folder on the real disk, the vault's own writes synced as in the app (vault/filesync.h).
//
// Operations (paths relative to the vault folder; `ms`: the vault's clock, ms since the epoch):
//   o                    open() (again)
//   w rel bytes ms       another program writes the file (folders made), modification time ms
//   x rel                another program removes the file or folder
//   m from to            another program renames (folders made)
//   d rel                another program makes the folder
//   k ms                 the vault's clock set to ms
//   T path text src      writeText                 B path bytes src   writeBinary
//   U path text exp src  writeTextIfUnchanged      C path text src    create
//   F path               createFolder              N from to src      rename
//   R path src           remove                    P path src         removePermanently
//   S trash src          restore                   E                  emptyTrash
//   Z                    rescan                    r path             readText
//   q path               exists + stat             e path             existingCase
//   i path               trashInfo                 h reason           setHistoryReason
// (src: u, e, s, i, y = User, External, Sync, Import, System.)
#include "vault/filesync.h"
#include "vault/vault.h"

#include <QCryptographicHash>
#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QTemporaryDir>
#include <QTimeZone>

#include <unistd.h>

#include <iostream>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

ChangeSource sourceOf(const QString &s)
{
    if (s == "e"_L1)
        return ChangeSource::External;
    if (s == "s"_L1)
        return ChangeSource::Sync;
    if (s == "i"_L1)
        return ChangeSource::Import;
    if (s == "y"_L1)
        return ChangeSource::System;
    return ChangeSource::User;
}

QString typeName(ChangeType t)
{
    switch (t) {
    case ChangeType::Created: return u"create"_s;
    case ChangeType::Modified: return u"modify"_s;
    case ChangeType::Deleted: return u"delete"_s;
    case ChangeType::Renamed: return u"rename"_s;
    }
    return {};
}

QString shortChange(const VaultChange &c)
{
    QString out = typeName(c.type) + u':';
    if (!c.oldPath.isEmpty())
        out += c.oldPath + u"->"_s;
    return out + c.path + u'@' + changeSourceName(c.source);
}

QString hashOf(const QByteArray &bytes)
{
    return QString::fromLatin1(QCryptographicHash::hash(bytes, QCryptographicHash::Sha256).toHex().left(16));
}

QString outcomeName(WriteOutcome o)
{
    switch (o) {
    case WriteOutcome::Written: return u"written"_s;
    case WriteOutcome::Changed: return u"changed"_s;
    case WriteOutcome::Failed: return u"failed"_s;
    }
    return {};
}

void writeBehind(const QString &root, const QString &rel, const QByteArray &bytes, qint64 ms)
{
    const QString abs = root + u'/' + rel;
    QDir().mkpath(QFileInfo(abs).absolutePath());
    QFile file(abs);
    if (!file.open(QIODevice::WriteOnly | QIODevice::Truncate))
        return;
    file.write(bytes);
    file.flush();
    file.setFileTime(QDateTime::fromMSecsSinceEpoch(ms, QTimeZone(QTimeZone::UTC)), QFileDevice::FileModificationTime);
}

/// Every file under `root` (links not followed) with the hash of its bytes, sorted; temporary
/// files of own writes left behind would show here.
QStringList diskFiles(const QString &root)
{
    QStringList out;
    QDirIterator it(root, QDir::Files | QDir::Hidden | QDir::System | QDir::NoSymLinks, QDirIterator::Subdirectories);
    while (it.hasNext()) {
        const QString abs = it.next();
        QFile file(abs);
        (void)file.open(QIODevice::ReadOnly);
        out.append(abs.sliced(root.size() + 1) + u'=' + hashOf(file.readAll()));
    }
    out.sort();
    return out;
}

QString statText(const std::optional<FileStat> &st)
{
    if (!st)
        return u"-"_s;
    return st->isDir ? u"dir"_s : u"file %1"_s.arg(st->size);
}

QString run(const QString &script)
{
    QTemporaryDir tmp;
    const QString root = tmp.path() + u"/Notatki"_s;
    QDateTime now = QDateTime::fromMSecsSinceEpoch(1791972672000, QTimeZone(QTimeZone::UTC));
    auto vault = std::make_unique<Vault>(root, tmp.path() + u"/state"_s);
    vault->setClock([&now] { return now; });
    QStringList reported;
    QObject::connect(vault.get(), &Vault::changed, [&](const QList<VaultChange> &changes) {
        for (const VaultChange &c : changes)
            reported.append(shortChange(c));
    });
    QStringList out;
    const QStringList ops = script.split(R);
    for (const QString &opText : ops) {
        const QStringList a = opText.split(F);
        const QString op = a.value(0);
        QString result;
        reported.clear();
        if (op == "o"_L1) {
            QString error;
            result = vault->open(&error) ? u"ok"_s : u"fail"_s;
        } else if (op == "w"_L1) {
            writeBehind(root, a.value(1), a.value(2).toUtf8(), a.value(3).toLongLong());
        } else if (op == "x"_L1) {
            const QString abs = root + u'/' + a.value(1);
            const QFileInfo info(abs);
            result = (info.isDir() && !info.isSymLink() ? QDir(abs).removeRecursively() : QFile::remove(abs))
                             ? u"ok"_s
                             : u"fail"_s;
        } else if (op == "m"_L1) {
            const QString target = root + u'/' + a.value(2);
            QDir().mkpath(QFileInfo(target).absolutePath());
            result = QDir().rename(root + u'/' + a.value(1), target) ? u"ok"_s : u"fail"_s;
        } else if (op == "d"_L1) {
            result = QDir().mkpath(root + u'/' + a.value(1)) ? u"ok"_s : u"fail"_s;
        } else if (op == "k"_L1) {
            now = QDateTime::fromMSecsSinceEpoch(a.value(1).toLongLong(), QTimeZone(QTimeZone::UTC));
        } else if (op == "T"_L1) {
            result = vault->writeText(a.value(1), a.value(2), sourceOf(a.value(3))) ? u"ok"_s : u"fail"_s;
        } else if (op == "B"_L1) {
            result = vault->writeBinary(a.value(1), a.value(2).toUtf8(), sourceOf(a.value(3))) ? u"ok"_s : u"fail"_s;
        } else if (op == "U"_L1) {
            result = outcomeName(vault->writeTextIfUnchanged(a.value(1), a.value(2), a.value(3), sourceOf(a.value(4))));
        } else if (op == "C"_L1) {
            result = u"="_s + vault->create(a.value(1), a.value(2), sourceOf(a.value(3)));
        } else if (op == "F"_L1) {
            result = vault->createFolder(a.value(1)) ? u"ok"_s : u"fail"_s;
        } else if (op == "N"_L1) {
            result = vault->rename(a.value(1), a.value(2), sourceOf(a.value(3))) ? u"ok"_s : u"fail"_s;
        } else if (op == "R"_L1) {
            result = vault->remove(a.value(1), sourceOf(a.value(2))) ? u"ok"_s : u"fail"_s;
        } else if (op == "P"_L1) {
            result = vault->removePermanently(a.value(1), sourceOf(a.value(2))) ? u"ok"_s : u"fail"_s;
        } else if (op == "S"_L1) {
            result = u"="_s + vault->restore(a.value(1), sourceOf(a.value(2)));
        } else if (op == "E"_L1) {
            result = vault->emptyTrash() ? u"ok"_s : u"fail"_s;
        } else if (op == "Z"_L1) {
            result = QString::number(vault->rescan().size());
        } else if (op == "r"_L1) {
            bool ok = false;
            const QString text = vault->readText(a.value(1), &ok);
            result = ok ? u"="_s + text : u"fail"_s;
        } else if (op == "q"_L1) {
            result = (vault->exists(a.value(1)) ? u"yes "_s : u"no "_s) + statText(vault->stat(a.value(1)));
        } else if (op == "e"_L1) {
            result = u"="_s + vault->existingCase(a.value(1));
        } else if (op == "i"_L1) {
            const TrashInfo info = vault->trashInfo(a.value(1));
            result = u"="_s + info.original + u' '
                     + (info.deletedAt.isValid() ? QString::number(info.deletedAt.toMSecsSinceEpoch()) : u"-"_s);
        } else if (op == "h"_L1) {
            vault->setHistoryReason(a.value(1));
        }
        out.append(op + u' ' + result + u" | "_s + reported.join(u", "_s));
    }
    // The state the scenario leaves.
    QStringList files;
    for (const FileStat &st : vault->files())
        files.append(st.path + u' ' + QString::number(st.size));
    QStringList folders;
    for (const FileStat &st : vault->folders())
        folders.append(st.path);
    QStringList trash;
    for (const FileStat &st : vault->trash())
        trash.append(st.path);
    out.append(u"files: "_s + files.join(u", "_s));
    out.append(u"markdown: "_s + QString::number(vault->markdownFiles().size()));
    out.append(u"folders: "_s + folders.join(u", "_s));
    out.append(u"trash: "_s + trash.join(u", "_s));
    out.append(u"disk: "_s + diskFiles(root).join(u", "_s));
    if (History *history = vault->history()) {
        for (const QString &path : history->paths()) {
            QStringList versions;
            for (const HistoryEntry &e : history->list(path))
                versions.append(e.reason + u':' + hashOf(history->readBytes(e.id)) + u'@'
                                + QString::number(e.time.toMSecsSinceEpoch()));
            out.append(u"history "_s + path + u": "_s + versions.join(u", "_s));
        }
    }
    QStringList keys = vault->store()->keys(u"trash/"_s);
    for (const QString &key : keys) {
        const QJsonObject meta = vault->store()->get(key).toObject();
        out.append(u"store "_s + key + u": "_s + meta.value("original"_L1).toString() + u' '
                   + QString::number(meta.value("deletedAt"_L1).toInteger()));
    }
    out.append(u"error: "_s + (vault->errorString().isEmpty() ? u"-"_s : u"set"_s));
    vault.reset();
    return out.join(u'\n');
}

bool syncFile(QFileDevice &file, QString *error)
{
    if (::fsync(file.handle()) == 0)
        return true;
    if (error)
        *error = u"fsync failed"_s;
    return false;
}

} // namespace

int main()
{
    vaultutil::setFileSync(&syncFile);
    std::string line;
    while (std::getline(std::cin, line)) {
        const QString script = QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(line)));
        std::cout << run(script).toUtf8().toHex().toStdString() << '\n';
        std::cout.flush();
    }
    return 0;
}
