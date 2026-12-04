// The C++ codefiles module for the Rust port's differential test (tests/oracle/generate.py).
// Build (inside `nix develop`, after `scripts/dev-build.sh brulion_core_codefiles` made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp build-clang/src/core/codefiles/libbrulion_core_codefiles.a \
//       build-clang/src/core/syntax/libbrulion_core_syntax.a build-clang/src/core/text/libbrulion_core_text.a \
//       build-clang/src/core/util/libbrulion_core_util.a -o oracle $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>" (fields joined by U+001F); each output line the hex of
// the answer's UTF-8: fields joined by U+001F, records by U+001E; positions in UTF-16 units.
#include "codefiles/fileindex.h"
#include "codefiles/fuzzy.h"
#include "codefiles/highlight.h"
#include "codefiles/search.h"
#include "codefiles/viewer.h"

#include <QByteArray>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion::codefiles;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QString ints(const QList<int> &list)
{
    QStringList out;
    for (int i : list)
        out << n(i);
    return out.join(u',');
}

/// Positions in `text` as the Rust port can give them: one inside a surrogate pair (a query that
/// matches half of an emoji) at its character's start (R5: byte offsets).
QString positions(const QList<int> &list, QStringView text)
{
    QList<int> out;
    for (int i : list)
        out << (i > 0 && i < text.size() && text.at(i).isLowSurrogate() ? i - 1 : i);
    return ints(out);
}

SearchOptions options(const QStringList &f, int at)
{
    SearchOptions o;
    o.pattern = f.value(at);
    o.caseSensitive = f.value(at + 1) == u"1";
    o.wholeWord = f.value(at + 2) == u"1";
    o.regex = f.value(at + 3) == u"1";
    return o;
}

QString matchText(const SearchMatch &m)
{
    QStringList ranges;
    for (const auto &[a, z] : m.ranges)
        ranges << n(a) + u'-' + n(z);
    return QStringList{m.path, n(m.line), m.text, ranges.join(u',')}.join(F);
}

QString answer(const QString &mode, const QByteArray &bytes)
{
    const QString input = QString::fromUtf8(bytes);
    const QStringList f = input.split(F);
    if (mode == u"fuzzy") {
        const FuzzyQuery q = prepareQuery(f.value(0));
        const FuzzyMatch m = matchPath(q, f.value(1), f.value(2).toInt());
        return QStringList{q.folded, b(q.hasSlash), n(m.score), positions(m.positions, f.value(1)), b(m.inName),
                           n(scorePath(q, f.value(1), f.value(2).toInt()))}
                .join(F);
    }
    if (mode == u"index") { // paths NUL-separated, query, limit, kinds, maxEntries
        const QByteArray paths = f.value(0).toUtf8();
        const FileIndex index = FileIndex::fromNulSeparated(paths, f.value(4).toInt());
        QString out = n(index.size()) + F + n(index.fileCount()) + F + n(index.folderCount()) + F + b(index.truncated());
        for (int i = 0; i < index.size(); ++i)
            out += R + index.path(i) + F + b(index.isFolder(i)) + F + n(index.nameStart(i));
        out += R + u"folders"_s + F + index.folders(5).join(F);
        const FileIndex::Kinds kinds = f.value(3) == u"F" ? FileIndex::Kinds::Files
                                       : f.value(3) == u"D" ? FileIndex::Kinds::Folders
                                                             : FileIndex::Kinds::All;
        for (const FileIndex::Hit &h : index.search(f.value(1), f.value(2).toInt(), kinds))
            out += R + u"hit"_s + F + n(h.entry) + F + n(h.score) + F + positions(h.positions, index.path(h.entry));
        for (const QString &p : f.mid(5))
            out += R + u"find"_s + F + n(index.find(p));
        return out;
    }
    if (mode == u"clean")
        return cleanRelativePath(input);
    if (mode == u"rg") {
        const auto m = parseRipgrepLine(bytes);
        return m ? matchText(*m) : u"-"_s;
    }
    if (mode == u"gitgrep") { // options (4 fields), then the output as hex
        const QByteArray output = QByteArray::fromHex(f.value(4).toLatin1());
        QString out;
        for (const SearchMatch &m : parseGitGrep(output, options(f, 0), 50))
            out += R + matchText(m);
        return out;
    }
    if (mode == u"search") { // options, text
        QString out = b(patternError(options(f, 0)).isEmpty());
        for (const SearchMatch &m : searchText(u"a/b.txt"_s, f.value(4), searchExpression(options(f, 0)), 100))
            out += R + matchText(m);
        out += R + ripgrepArguments(options(f, 0)).join(F) + R + gitGrepArguments(options(f, 0)).join(F);
        return out;
    }
    if (mode == u"link") {
        const auto l = parseFileLink(input);
        return l ? QStringList{l->path, n(l->line), n(l->column), n(l->endLine)}.join(F) : u"-"_s;
    }
    if (mode == u"shape") {
        const TextShape s = shapeOf(bytes);
        return QStringList{s.newline, b(s.bom), b(s.finalNewline), b(s.lossy),
                           QString::fromLatin1(encodeEdited(u"a\r\nż\rb\nc"_s, s).toHex()),
                           QString::fromLatin1(encodeEdited(QString::fromUtf8(bytes), s).toHex())}
                .join(F);
    }
    if (mode == u"path") { // path, first line
        const QChar sep = tableSeparator(f.value(0), f.value(1));
        return QStringList{languageForPath(f.value(0)), sep.isNull() ? u"-"_s : QString(sep),
                           b(isPictureName(f.value(0))), b(looksBinary(bytes))}
                .join(F);
    }
    if (mode == u"inside")
        return relativeInside(f.value(0), f.value(1));
    if (mode == u"mention") { // text, caret, path or token
        const QString text = f.value(0);
        const int caret = f.value(1).toInt();
        const MentionAt m = mentionAt(text, caret);
        const MentionAt h = hashAt(text, caret);
        return QStringList{n(m.start), m.query, withMention(text, caret, f.value(2)), n(mentionEnd(text, caret, f.value(2))),
                           n(h.start), h.query, withHash(text, caret, f.value(2)), n(hashEnd(text, caret, f.value(2)))}
                .join(F);
    }
    if (mode == u"message")
        return mentionedPaths(input).join(F) + R + threadsNamed(input).join(F) + R + reviewLabel(input);
    if (mode == u"dropped") {
        const Dropped d = droppedFiles(f.value(0), f.mid(1));
        return d.pictures.join(F) + R + d.text;
    }
    if (mode == u"review")
        return reviewComment(f.value(0), f.value(1).toInt(), f.value(2).toInt(), f.value(3), f.value(4));
    if (mode == u"lex") { // language, then the lines
        CodeState state;
        QString out = b(hasSyntax(f.value(0)));
        for (const QString &line : f.mid(1)) {
            out += R;
            for (const CodeSpan &s : lexCodeLine(f.value(0), line, &state))
                out += n(s.from) + u'+' + n(s.length) + u':' + codeTokenName(s.kind) + u' ';
            out += F + n(state.kind) + u'/' + n(state.data);
        }
        return out;
    }
    return u"?"_s;
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const QString mode = QString::fromStdString(line.substr(0, space));
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        std::cout << answer(mode, input).toUtf8().toHex().constData() << '\n';
    }
    return 0;
}
