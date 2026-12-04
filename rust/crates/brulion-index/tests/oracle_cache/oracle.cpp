// The C++ index cache codec for the Rust port's differential test (generate.py). Build inside
// `nix develop` from the repository root, with the core libraries of a build-clang tree B:
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core -I tests/common oracle.cpp \
//       B/src/core/index/libbrulion_core_index.a B/src/core/canvas/libbrulion_core_canvas.a \
//       B/src/core/markdown/libbrulion_core_markdown.a B/src/core/dates/libbrulion_core_dates.a \
//       B/src/core/text/libbrulion_core_text.a B/src/core/util/libbrulion_core_util.a \
//       -o oracle $(pkg-config --libs Qt6Core)
// Run with TZ=UTC. One request per stdin line, fields separated by tabs, texts as hex of UTF-8:
//   corpus                     every note of tests/common/notecorpus.h as "path\tcontent\tbody\tlossy"
//                              lines (body: hex of encodeNote(), "-" for none; lossy: 1 when UTF-8
//                              cannot carry the text — a lone surrogate), then "end"
//   note <path> <content>      encodeNote(parseNote(path, content), content) as hex, or "-"
//   redecode <path> <content> <body>
//                              decodeNote(body, path, content) encoded again (hex), "-" when refused
//   file <n> (<path> <content> <size> <mtime>)×n
//                              the cache file of an index of those notes, as hex: no search section
//                              (built elsewhere), identity {FormatVersion, ParserVersion,
//                              SearchIndex::FormatVersion, "6.12.0", "0.36.8", parseFingerprint of
//                              the default config, "vault-żółw"}; a size < 0: no stat
//   fingerprint                parseFingerprint(VaultConfig()) as hex
#include "index/index.h"
#include "index/indexcache_p.h"
#include "markdown/parse.h"
#include "notecorpus.h"

#include <QByteArray>
#include <QHash>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

QString unhex(const std::string &s)
{
    return QString::fromUtf8(QByteArray::fromHex(QByteArray::fromStdString(s)));
}

std::string hex(const QByteArray &b)
{
    return b.toHex().toStdString();
}

std::string hexText(const QString &s)
{
    return hex(s.toUtf8());
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        QList<std::string> f;
        size_t start = 0;
        for (size_t i = 0; i <= line.size(); ++i) {
            if (i == line.size() || line[i] == '\t') {
                f.append(line.substr(start, i - start));
                start = i + 1;
            }
        }
        const std::string mode = f.value(0);
        if (mode == "corpus") {
            for (const auto &[path, content] : testing::noteCorpus()) {
                const auto body = indexcache::detail::encodeNote(markdown::parseNote(path, content), content);
                const bool lossy = QString::fromUtf8(content.toUtf8()) != content; // a lone surrogate
                std::cout << hexText(path) << '\t' << hexText(content) << '\t' << (body ? hex(*body) : "-") << '\t'
                          << (lossy ? 1 : 0) << '\n';
            }
            std::cout << "end\n";
        } else if (mode == "note") {
            const QString path = unhex(f.value(1));
            const QString content = unhex(f.value(2));
            const auto body = indexcache::detail::encodeNote(markdown::parseNote(path, content), content);
            std::cout << (body ? hex(*body) : "-") << '\n';
        } else if (mode == "redecode") {
            const QString path = unhex(f.value(1));
            const QString content = unhex(f.value(2));
            const QByteArray body = QByteArray::fromHex(QByteArray::fromStdString(f.value(3)));
            const auto note = indexcache::detail::decodeNote(body, path, content, VaultConfig());
            const auto again = note ? indexcache::detail::encodeNote(*note, content) : std::nullopt;
            std::cout << (again ? hex(*again) : "-") << '\n';
        } else if (mode == "file") {
            const int n = std::stoi(f.value(1));
            VaultIndex index;
            QHash<QString, FileStat> stats;
            for (int i = 0; i < n; ++i) {
                const QString path = unhex(f.value(2 + 4 * i));
                index.update(path, unhex(f.value(3 + 4 * i)));
                const qint64 size = std::stoll(f.value(4 + 4 * i));
                const qint64 mtime = std::stoll(f.value(5 + 4 * i));
                if (size >= 0)
                    stats.insert(path, FileStat{path, false, size, mtime});
            }
            index.setSearchBuiltElsewhere(true);
            const indexcache::Identity id{.format = indexcache::FormatVersion,
                                          .parser = quint32(markdown::ParserVersion),
                                          .search = SearchIndex::FormatVersion,
                                          .qt = u"6.12.0"_s,
                                          .app = u"0.36.8"_s,
                                          .parse = VaultIndex::parseFingerprint(VaultConfig()),
                                          .vaultId = u"vault-żółw"_s};
            const QByteArray file =
                    indexcache::encode(index, id, [&](const VaultPath &p) -> std::optional<FileStat> {
                        const auto it = stats.constFind(p);
                        if (it == stats.constEnd())
                            return std::nullopt;
                        return *it;
                    });
            std::cout << hex(file) << '\n';
        } else if (mode == "fingerprint") {
            std::cout << hexText(VaultIndex::parseFingerprint(VaultConfig())) << '\n';
        } else {
            std::cout << "?\n";
        }
        std::cout.flush();
    }
    return 0;
}
