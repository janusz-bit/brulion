// The C++ encryption module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, after `scripts/dev-build.sh tst_encryption` made build-clang):
//   B=build-clang/src/core; clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS \
//       -fPIC $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp $B/encryption/libbrulion_core_encryption.a \
//       $B/markdown/libbrulion_core_markdown.a $B/dates/libbrulion_core_dates.a $B/text/libbrulion_core_text.a \
//       $B/crypto/libbrulion_core_crypto.a $B/util/libbrulion_core_util.a <BearSSL's library> -o oracle \
//       $(pkg-config --libs Qt6Core)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F); each output
// line the hex of the answer's UTF-8 (a lone surrogate as U+FFFD, as a facade converts it): fields
// joined by U+001F (tests/qt_oracle.rs writes the same).
#include "encryption/encryption.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::encryption;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);

QString n(qint64 v) { return QString::number(v); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QString failureText(Failure f) { return n(int(f)); }

crypto::SecureBytes pw(const QString &s) { return crypto::SecureBytes::fromUtf8(s); }

/// seed, seed + 1, … (mod 256); "" the system's (never in the corpus).
crypto::RandomSource counting(int seed)
{
    return [n = seed](char *out, qsizetype size) mutable {
        for (qsizetype i = 0; i < size; ++i)
            out[i] = char(n++);
    };
}

markdown::EncryptedVersion version(const QString &s) { return markdown::EncryptedVersion(s.toInt()); }

NoteKey keyOf(const QString &key, const QString &salt, const QString &iterations)
{
    NoteKey k;
    k.key = crypto::SecureBytes(QByteArray::fromHex(key.toLatin1()));
    k.salt = QByteArray::fromHex(salt.toLatin1());
    k.iterations = iterations.toUInt();
    return k;
}

QString opened(const OpenedNote &o)
{
    return QStringList{failureText(o.failure), o.text, o.hint, QString::fromLatin1(o.key.key.view().toByteArray().toHex()),
                       QString::fromLatin1(o.key.salt.toHex()), n(o.key.iterations)}
            .join(F);
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"read") {
        Failure why = Failure::None;
        const auto r = readNoteFile(input, &why);
        if (!r)
            return u"-"_s + F + failureText(why);
        return QStringList{r->version, r->hint, b(r->blank), n(r->iterations)}.join(F);
    }
    if (mode == u"iter")
        return n(payloadIterations(version(at(0)), at(1)));
    if (mode == u"dec") {
        const Decrypted d = decryptPayload(version(at(0)), at(1), pw(at(2)));
        return failureText(d.failure) + F + d.text;
    }
    if (mode == u"note") {
        const Decrypted d = decryptNote(at(0), pw(at(1)));
        return failureText(d.failure) + F + d.text;
    }
    if (mode == u"wkey") // markdown, hint, key, salt, iterations, seed
        return writeNoteFile(at(0), keyOf(at(2), at(3), at(4)), at(1), counting(at(5).toInt()));
    if (mode == u"okey") // file, key, salt, iterations
        return opened(openNoteWithKey(at(0), keyOf(at(1), at(2), at(3))));
    if (mode == u"open") // file, password, seed
        return opened(openNote(at(0), pw(at(1)), counting(at(2).toInt())));
    if (mode == u"encp") // plaintext, password, seed, iterations
        return encryptPayload(at(0), pw(at(1)), counting(at(2).toInt()), at(3).toUInt());
    if (mode == u"wpw") // markdown, password, hint, seed, iterations
        return writeNoteFile(at(0), pw(at(1)), at(2), counting(at(3).toInt()), at(4).toUInt());
    if (mode == u"fenc") // plaintext, password, hint, hidden, seed
        return encryptFragment(at(0), pw(at(1)), at(2), at(3) == u"1", counting(at(4).toInt()));
    if (mode == u"frag") { // text, index, password, new password, new hint, seed
        const auto spans = markdown::findEncryptedFragments(at(0));
        const int i = at(1).toInt();
        if (i >= spans.size())
            return u"none"_s;
        const Decrypted d = decryptFragment(at(0), spans[i], pw(at(2)));
        Failure inPlace = Failure::None;
        const auto in = decryptInPlace(at(0), spans[i], pw(at(2)), &inPlace);
        Failure changed = Failure::None;
        const auto ch = changeFragmentPassword(at(0), spans[i], pw(at(2)), pw(at(3)), at(4), &changed,
                                               counting(at(5).toInt()));
        return QStringList{failureText(d.failure), d.text, failureText(inPlace), in.value_or(u"-"_s),
                           failureText(changed), ch.value_or(u"-"_s)}
                .join(F);
    }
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
