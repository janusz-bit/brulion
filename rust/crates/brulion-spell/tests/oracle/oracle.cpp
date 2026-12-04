// The C++ spell module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, from the repository's root, after `scripts/dev-build.sh tst_spell_words`
// made build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp -Wl,--start-group build-clang/src/core/*/*.a \
//       build-clang/3rdparty/bearssl/*.a -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F, lists by
// U+001E); each output line the hex of the answer's UTF-8 (a lone surrogate as U+FFFD, as a facade
// converts it). Positions are answered as the text they point at (UTF-16 here, bytes in Rust).
#include "spell/spell.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::spell;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QStringList list(const QString &s) { return s.isEmpty() ? QStringList() : s.split(R); }

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"words") {
        const QString text = at(0);
        const bool lineStart = at(1) == u"1";
        QStringList out;
        for (const WordSpan &w : findWords(text, lineStart))
            out.append(text.mid(w.from, w.length()) + u'|' + b(w.dot) + u'|' + checkedText(text, w));
        // wordAt at every code point boundary (and the end).
        QStringList at;
        for (qsizetype i = 0; i <= text.size(); ++i) {
            if (i > 0 && i < text.size() && text[i].isLowSurrogate() && text[i - 1].isHighSurrogate())
                continue;
            const auto w = wordAt(text, i, lineStart);
            at.append(w ? text.mid(w->from, w->length()) : u"-"_s);
        }
        return out.join(R) + F + at.join(R);
    }
    if (mode == u"norm")
        return normalizedWord(input) + F + hyphenParts(input).join(R);
    if (mode == u"check") { // words, personal, ignored, polish, english, max
        std::vector<std::unique_ptr<SpellBackend>> backends;
        if (!at(3).isEmpty())
            backends.push_back(std::make_unique<WordListBackend>(u"pl"_s, list(at(3))));
        if (!at(4).isEmpty())
            backends.push_back(std::make_unique<WordListBackend>(u"en"_s, list(at(4))));
        SpellChecker checker;
        checker.setBackends(std::move(backends));
        checker.setPersonalWords(list(at(1)));
        checker.setIgnoredWords(list(at(2)));
        const QStringList words = list(at(0));
        QStringList out;
        for (const QString &w : words)
            out.append(b(checker.isCorrect(w)) + u'|' + checker.suggestions(w, at(5).toInt()).join(u',') + u'|'
                       + checker.languages().join(u','));
        QString all;
        for (const bool ok : checker.checkAll(words))
            all += b(ok);
        return out.join(R) + F + all;
    }
    if (mode == u"edit")
        return QString::number(editDistance(at(0), at(1), at(2).toInt()));
    if (mode == u"lang") {
        QStringList primaries;
        for (const QString &a : list(at(3)))
            primaries.append(primaryLanguage(a));
        return resolveLanguages(at(0), at(1), at(2), list(at(3))).join(R) + F + primaries.join(R) + F
               + primaryLanguage(at(0));
    }
    if (mode == u"enc") {
        const auto bytes = encodeDictionaryText(at(1), at(0).toUtf8());
        return b(isKnownDictionaryEncoding(at(0).toUtf8())) + F
               + (bytes ? QString::fromLatin1(bytes->toHex()) : u"-"_s);
    }
    if (mode == u"dec")
        return decodeDictionaryText(QByteArray::fromHex(at(1).toLatin1()), at(0).toUtf8());
    return u"?"_s;
}

/// A lone surrogate as U+FFFD (what `String::from_utf16_lossy` gives at the bridge).
QByteArray lossyUtf8(const QString &s)
{
    QString out;
    out.reserve(s.size());
    for (qsizetype i = 0; i < s.size(); ++i) {
        const QChar c = s[i];
        if (c.isHighSurrogate() && i + 1 < s.size() && s[i + 1].isLowSurrogate()) {
            out += c;
            out += s[++i];
        } else if (c.isSurrogate()) {
            out += QChar(0xfffd);
        } else {
            out += c;
        }
    }
    return out.toUtf8();
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const QString mode = QString::fromStdString(line.substr(0, space));
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        // (A leading U+FEFF is the input's: QString::fromUtf8() would drop it.)
        QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::ConvertInitialBom);
        const QString text = decoder(input);
        std::cout << lossyUtf8(answer(mode, text)).toHex().constData() << '\n' << std::flush;
    }
    return 0;
}
