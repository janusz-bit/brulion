// Differential tests (docs/RUST.md R6): before a module's C++ implementation goes, the same inputs —
// its test rows plus generated ones — run through the C++ implementation and the Rust one over the
// bridge, and agree. Header-only.
//
//   QVERIFY(test::agree("sha256", test::differentialBytes(1, 500),
//                       [](const QByteArray &in) { return oldSha256(in); },      // C++
//                       [](const QByteArray &in) { return crypto::digest(…); },  // Rust's facade
//                       [](const QByteArray &in) { return test::shown(in); }));
//
// agree() reports the first input on which the two differ (shown, with both outputs) and how many
// did; the generators are deterministic (a seed), so a failure repeats. differentialTexts() gives
// Polish text with every kind of character a facade must carry: diacritics in both cases, emoji
// (surrogate pairs, ZWJ sequences, flags), combining marks, CR/LF and tabs, NUL, Markdown's
// punctuation, the longest code points, lone surrogates; differentialBytes() the same as UTF-8 plus arbitrary bytes
// (invalid UTF-8) and the lengths around hash blocks (55, 56, 63, 64, 65, 111, 112, 127, 128, 129).
#pragma once

#include <QByteArray>
#include <QDebug>
#include <QList>
#include <QRandomGenerator>
#include <QString>
#include <QStringList>
#include <QTest>

#include <utility>

namespace brulion::test {

/// A value as text for a failure message: printable ASCII as it is, the rest escaped (hex for bytes).
inline QString shown(const QByteArray &bytes, qsizetype max = 120)
{
    QString out;
    for (qsizetype i = 0; i < bytes.size() && i < max; ++i) {
        const uchar c = uchar(bytes.at(i));
        if (c >= 0x20 && c < 0x7f && c != '\\')
            out += QLatin1Char(char(c));
        else
            out += QStringLiteral("\\x%1").arg(c, 2, 16, QLatin1Char('0'));
    }
    if (bytes.size() > max)
        out += QStringLiteral("… (%1 bytes)").arg(bytes.size());
    return out;
}

inline QString shown(const QString &text, qsizetype max = 120)
{
    QString out;
    for (qsizetype i = 0; i < text.size() && i < max; ++i) {
        const QChar c = text.at(i);
        if (c.unicode() >= 0x20 && c.unicode() != 0x7f && c != QLatin1Char('\\') && !c.isSurrogate())
            out += c;
        else
            out += QStringLiteral("\\u%1").arg(uint(c.unicode()), 4, 16, QLatin1Char('0'));
    }
    if (text.size() > max)
        out += QStringLiteral("… (%1 units)").arg(text.size());
    return out;
}

template<typename T>
QString shownValue(const T &value)
{
    if constexpr (std::is_same_v<T, QByteArray>) {
        return shown(value);
    } else if constexpr (std::is_same_v<T, QString>) {
        return shown(value);
    } else {
        QString out;
        QDebug(&out).nospace() << value;
        return out;
    }
}

/// Runs `cxx` and `rust` on every input; true when they agree on all. On a disagreement, a QTest
/// warning names the first input (`show`), both outputs and how many inputs disagreed — call it
/// as QVERIFY(agree(…)).
template<typename Input, typename Cxx, typename Rust, typename Show>
bool agree(const char *what, const QList<Input> &inputs, Cxx cppImplementation, Rust rustImplementation, Show show)
{
    qsizetype disagreements = 0;
    QString first;
    for (const Input &input : inputs) {
        const auto expected = cppImplementation(input);
        const auto actual = rustImplementation(input);
        if (expected == actual)
            continue;
        if (disagreements++ == 0)
            first = QStringLiteral("%1: C++ %2, Rust %3 for %4") .arg(QString::fromUtf8(what), shownValue(expected),
                                                                      shownValue(actual), show(input));
    }
    if (disagreements == 0)
        return true;
    qWarning().noquote() << first << QStringLiteral("(%1 of %2 inputs disagree)").arg(disagreements).arg(inputs.size());
    return false;
}

/// `count` texts from `seed`: the fixed kinds first, then random mixes of them, up to 300 units.
inline QList<QString> differentialTexts(quint32 seed, int count)
{
    const QStringList pieces = {
            QStringLiteral("Zażółć gęślą jaźń"),
                    QStringLiteral("ZAŻÓŁĆ GĘŚLĄ JAŹŃ"),
                            QStringLiteral("ąćęłńóśźż"),
                                    QStringLiteral("😀"),
                                            QStringLiteral("👩‍💻"),
                                                    QStringLiteral("🇵🇱"),
                                                            QStringLiteral("é"),
                                                                    QStringLiteral("ą́"),
                                                                            QStringLiteral("\r\n"),
                                                                                    QStringLiteral("\n"),
                                                                                            QStringLiteral("\t"),
                                                                                                    QString(QChar(0)),
                                                                                                    QStringLiteral("- [ ] **zadanie** [[Dom]] #tag ⏰ 2026-10-14 09:00"),
                                                                                                            QStringLiteral("`kod` | tabela |"),
                                                                                                                    QStringLiteral("\U0010FFFF"),
                                                                                                                            // Lone surrogates (a QString may hold them; they cross as U+FFFD).
                                                                                                                            QString(QChar(
                                                                                                                                    0xD83D)),
                                                                                                                            QString(QChar(
                                                                                                                                    0xDC00)),
                                                                                                                            QStringLiteral("�"),
                                                                                                                                    QStringLiteral(" "),
                                                                                                                                            QStringLiteral("x"),
                                                                                                                                    };
    QList<QString> out;
    out.append(QString());
    for (const QString &piece : pieces)
        out.append(piece);
    QRandomGenerator random(seed);
    while (out.size() < count) {
        QString text;
        const int length = random.bounded(1, 40);
        for (int i = 0; i < length && text.size() < 300; ++i)
            text += pieces.at(random.bounded(qsizetype(pieces.size())));
        out.append(text);
    }
    out.resize(count);
    return out;
}

/// `count` byte strings from `seed`: the texts' UTF-8, arbitrary bytes and the lengths around hash
/// blocks, up to 4 KB.
inline QList<QByteArray> differentialBytes(quint32 seed, int count)
{
    QList<QByteArray> out;
    for (const QString &text : differentialTexts(seed, 40))
        out.append(text.toUtf8());
    for (const int length : {1, 55, 56, 63, 64, 65, 111, 112, 127, 128, 129, 255, 256, 1000, 4096})
        out.append(QByteArray(length, char(0xA5)));
    QRandomGenerator random(seed ^ 0x5bd1e995u);
    while (out.size() < count) {
        QByteArray bytes(random.bounded(0, 4097), Qt::Uninitialized);
        for (char &b : bytes)
            b = char(random.bounded(256));
        out.append(bytes);
    }
    out.resize(count);
    return out;
}

} // namespace brulion::test
