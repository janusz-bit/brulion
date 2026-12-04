// The C++ History and LocalStore for the Rust port's differential test
// (tests/oracle/history_localstore.py). Build (inside `nix develop`, after
// `scripts/dev-build.sh brulion_core_vault` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-vault/tests/oracle/history_localstore.cpp \
//       -Wl,--start-group build-clang/src/core/{vault,markdown,periodic,dates,fsrsfit,log,text,util}/*.a \
//       -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is one case: the hex of its operations' UTF-8 (operations joined by U+001E,
// their fields by U+001F); each output line the hex of the dump's UTF-8 (the format
// tests/history_localstore_oracle.rs writes too). Every case runs in a fresh temporary folder.
//
// Operations:
//   S i key json   LocalStore i (0/1): set key to the JSON value (`[json]`'s first item)
//   R i key        remove;  C i  clear;  F i  flush;  L i  reload
//   W bytes        another program writes store.json;  G n  n bytes of '{' written over it
//   H i path text reason ms   History i: snapshotBytesAt(path, text's UTF-8, reason, ms)
//   T i path text reason ms   the clock set to ms, then snapshot(path, text, reason)
//   N i from to    rename;  D i path  remove;  P i max days keep ms  the clock at ms, prune
//   Y i n          the policy's throttle (s), max per path 6, keep at least 2, 30 days
#include "vault/history.h"
#include "vault/localstore.h"

#include <QDir>
#include <QFile>
#include <QHash>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTemporaryDir>

#include <iostream>
#include <memory>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

const QStringList kPaths{u"a.md"_s, u"Dziennik/środa.md"_s, u"żółw.md"_s, u"Zadania/ąę.txt"_s};

QByteArray fileBytes(const QString &path)
{
    QFile file(path);
    return file.open(QIODevice::ReadOnly) ? file.readAll() : QByteArray("-");
}

void writeBytes(const QString &path, const QByteArray &bytes)
{
    QFile file(path);
    if (file.open(QIODevice::WriteOnly | QIODevice::Truncate))
        file.write(bytes);
}

struct Case {
    QTemporaryDir tmp;
    QString storePath() const { return tmp.path() + u"/state/store.json"_s; }
    QString historyDir() const { return tmp.path() + u"/state/history"_s; }
    std::unique_ptr<LocalStore> stores[2];
    std::unique_ptr<History> histories[2];
    QDateTime clock = QDateTime::fromMSecsSinceEpoch(0);
    QHash<QString, QString> aliases; ///< snapshot id -> "#n" by first appearance
    QString out;

    QString alias(const QString &id)
    {
        auto it = aliases.find(id);
        if (it == aliases.end())
            it = aliases.insert(id, u"#"_s + QString::number(aliases.size()));
        return *it;
    }

    void dumpStore()
    {
        out += u"F="_s + QString::fromLatin1(fileBytes(storePath()).toHex()) + u" C="_s
               + QString::fromLatin1(fileBytes(storePath() + u".corrupt"_s).toHex());
        for (int i = 0; i < 2; ++i) {
            out += u" K%1="_s.arg(i)
                   + QString::fromUtf8(QJsonDocument(stores[i]->values()).toJson(QJsonDocument::Compact))
                   + u" P"_s + (stores[i]->hasPendingChanges() ? u"1"_s : u"0"_s);
        }
    }

    void dumpHistory()
    {
        for (int i = 0; i < 2; ++i) {
            out += u" paths%1="_s.arg(i) + histories[i]->paths().join(u'|');
            for (const QString &path : kPaths) {
                const QList<HistoryEntry> list = histories[i]->list(path);
                if (list.isEmpty())
                    continue;
                out += u" ["_s + path + u']';
                for (const HistoryEntry &e : list) {
                    bool ok = false;
                    const QByteArray bytes = histories[i]->readBytes(e.id, &ok);
                    out += u' ' + alias(e.id) + u',' + QString::number(e.time.toMSecsSinceEpoch()) + u','
                           + QString::number(e.size) + u',' + e.reason + u',' + (ok ? u"1"_s : u"0"_s) + u','
                           + QString::fromLatin1(bytes.toHex());
                }
            }
        }
        // The index files, their ids by alias; the objects' names.
        QDir index(historyDir() + u"/index"_s);
        for (const QString &name : index.entryList(QDir::Files | QDir::Hidden, QDir::Name)) {
            QString text = QString::fromUtf8(fileBytes(index.filePath(name)));
            for (auto it = aliases.cbegin(); it != aliases.cend(); ++it)
                text.replace(u"\"id\":\""_s + it.key() + u'"', u"\"id\":\""_s + *it + u'"');
            out += u" I:"_s + name + u'=' + text;
        }
        QDir objects(historyDir() + u"/objects"_s);
        QStringList names;
        for (const QString &name : objects.entryList(QDir::Files | QDir::Hidden)) {
            const QString id = name.chopped(4);
            names.append(aliases.contains(id) ? aliases.value(id) : u"?"_s);
        }
        names.sort();
        out += u" O="_s + names.join(u',');
    }

    void run(const QStringList &op)
    {
        const QString &kind = op.at(0);
        const int i = op.size() > 1 ? op.at(1).toInt() : 0;
        const auto clockFn = [this] { return clock; };
        bool storeOp = true;
        QString result = u"-"_s;
        if (kind == u"S"_s) {
            const QJsonValue value = QJsonDocument::fromJson(u"["_s.append(op.at(3)).append(u']').toUtf8()).array().at(0);
            stores[i]->set(op.at(2), value);
        } else if (kind == u"R"_s) {
            result = stores[i]->remove(op.at(2)) ? u"1"_s : u"0"_s;
        } else if (kind == u"C"_s) {
            stores[i]->clear();
        } else if (kind == u"F"_s) {
            result = stores[i]->flush() ? u"1"_s : u"0"_s;
        } else if (kind == u"L"_s) {
            result = stores[i]->reload() ? u"1"_s : u"0"_s;
        } else if (kind == u"W"_s) {
            writeBytes(storePath(), op.at(1).toUtf8());
        } else if (kind == u"G"_s) {
            writeBytes(storePath(), QByteArray(op.at(1).toInt(), '{'));
        } else {
            storeOp = false;
            History &h = *histories[i];
            h.setClock(clockFn);
            if (kind == u"H"_s) {
                result = h.snapshotBytesAt(op.at(2), op.at(3).toUtf8(), op.at(4),
                                           QDateTime::fromMSecsSinceEpoch(op.at(5).toLongLong()))
                                 ? u"1"_s
                                 : u"0"_s;
            } else if (kind == u"T"_s) {
                clock = QDateTime::fromMSecsSinceEpoch(op.at(5).toLongLong());
                result = h.snapshot(op.at(2), op.at(3), op.at(4)) ? u"1"_s : u"0"_s;
            } else if (kind == u"N"_s) {
                result = h.rename(op.at(2), op.at(3)) ? u"1"_s : u"0"_s;
            } else if (kind == u"D"_s) {
                result = h.remove(op.at(2)) ? u"1"_s : u"0"_s;
            } else if (kind == u"P"_s) {
                clock = QDateTime::fromMSecsSinceEpoch(op.at(5).toLongLong());
                result = QString::number(h.prune(op.at(2).toInt(), op.at(3).toInt(), op.at(4).toInt()));
            } else if (kind == u"Y"_s) {
                HistoryPolicy policy;
                policy.throttleSeconds = op.at(2).toInt();
                policy.maxPerPath = 6;
                policy.keepAtLeast = 2;
                policy.maxAgeDays = 30;
                h.setPolicy(policy);
            }
        }
        out += kind + u'=' + result + u' ';
        if (storeOp)
            dumpStore();
        else
            dumpHistory();
        out += u'\n';
    }

    void start()
    {
        QDir().mkpath(tmp.path() + u"/state"_s);
        for (int i = 0; i < 2; ++i) {
            stores[i] = std::make_unique<LocalStore>(storePath());
            stores[i]->setFlushDelay(1000000); // (no event loop: never fires)
            histories[i] = std::make_unique<History>(historyDir());
            histories[i]->setClock([this] { return clock; });
        }
    }
};

} // namespace

int main()
{
    qputenv("QT_LOGGING_RULES", "*.warning=false");
    std::string line;
    while (std::getline(std::cin, line)) {
        const QString input = QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(line)));
        Case c;
        c.start();
        for (const QString &op : input.split(R, Qt::SkipEmptyParts))
            c.run(op.split(F));
        for (auto &s : c.stores)
            s.reset();
        std::cout << c.out.toUtf8().toHex().toStdString() << '\n';
    }
    return 0;
}
