// The C++ blocktext and blockmargin (src/app/editor) for the Rust port's differential test
// (tests/oracle/blocktext.py writes tests/qt_blocktext.txt.gz from its answers; tests/blocktext_oracle.rs
// replays them). Build from the repository's root inside `nix develop`, after build-clang has the
// editor's and the core's static libraries:
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core Qt6Gui) -I src/core -I src/app/editor \
//       rust/crates/brulion-app-editor/tests/oracle/blocktext.cpp \
//       -Wl,--start-group build-clang/src/app/editor/libbrulion_editor_model.a \
//       build-clang/src/app/editor/libbrulion_editorhost.a build-clang/src/core/*/libbrulion_core_*.a \
//       -Wl,--end-group -o blocktext-oracle $(pkg-config --libs Qt6Core Qt6Gui Qt6Network)
// Run with TZ=UTC and fresh HOME / XDG_* folders. Each stdin line is "<mode> <input as hex>" (the
// input's fields joined by U+001F); each output line the hex of the answer's UTF-8: fields joined
// by U+001F, records by U+001E, a field's parts by U+001D, list items by U+001C. A position is
// printed "<UTF-16 units>/<UTF-8 bytes>" (the Rust side prints its byte offsets the same way).
#include "blockmargin.h"
#include "blocktext.h"

#include "markdown/blockdocument.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>
#include <QVariant>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::editor;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar G(0x1d);
const QChar L(0x1c);

QString n(qint64 v) { return QString::number(v); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }
/// A position of `text`: UTF-16 units and the UTF-8 bytes before it.
QString pos(const QString &text, qsizetype p) { return n(p) + u'/' + n(text.left(p).toUtf8().size()); }
/// A length at the end of `text`.
QString tailLen(const QString &text, qsizetype len) { return n(len) + u'/' + n(text.right(len).toUtf8().size()); }

QString value(const QVariant &v)
{
    if (!v.isValid())
        return u"n"_s;
    switch (v.typeId()) {
    case QMetaType::QString: return u"s:"_s + v.toString();
    case QMetaType::Int:
    case QMetaType::LongLong: return u"i:"_s + n(v.toLongLong());
    case QMetaType::Double: return u"d:"_s + QString::number(v.toDouble());
    case QMetaType::Bool: return u"b:"_s + b(v.toBool());
    case QMetaType::QStringList: return u"l:"_s + v.toStringList().join(QChar(0x1b));
    default: return u"?"_s + QString::fromLatin1(v.typeName());
    }
}

QString fenceText(const QString &body)
{
    const auto f = parseFence(body);
    if (!f)
        return u"-"_s;
    return QStringList{f->openLine, f->closeLine, f->lang, f->inner, f->after, pos(body, f->innerOffset),
                       QString(f->marker), n(f->length), b(f->closed), b(f->onlyMetadataAfter)}
            .join(G);
}

QString embedsText(const QString &body)
{
    QStringList out;
    for (const Embed &e : embedsOf(body))
        out.append(QStringList{e.target, e.alt, b(e.image), b(e.web), e.fragment}.join(G));
    return out.join(L);
}

QString transclusionsText(const QString &body)
{
    QStringList out;
    for (const Transclusion &t : transclusionsOf(body))
        out.append(QStringList{n(int(t.kind)), t.target, t.heading, t.blockId, t.display, b(t.blockRef)}.join(G));
    return out.join(L);
}

QString propertiesText(const QString &body)
{
    QStringList out;
    for (const QVariant &v : frontmatterProperties(body)) {
        const QVariantMap m = v.toMap();
        out.append(QStringList{m.value(u"key"_s).toString(), m.value(u"value"_s).toString(),
                               m.value(u"type"_s).toString(), m.value(u"source"_s).toString(),
                               value(m.value(u"raw"_s)), m.value(u"items"_s).toStringList().join(QChar(0x1b)),
                               b(m.value(u"empty"_s).toBool()), b(m.value(u"editable"_s).toBool()),
                               b(m.value(u"multiline"_s).toBool()), b(m.value(u"linkDate"_s).toBool())}
                           .join(G));
    }
    const QVariantMap info = frontmatterPropertiesInfo(body);
    const QString infoText = info.isEmpty() ? u"-"_s
                                            : QStringList{info.value(u"source"_s).toString(),
                                                          b(info.value(u"editable"_s).toBool()),
                                                          info.value(u"problem"_s).toString(),
                                                          b(info.value(u"canAdd"_s).toBool())}
                                                      .join(G);
    return out.join(L) + F + infoText + F + b(onlyNoteModeKey(body));
}

QString queryText(const QString &source)
{
    const QVariantMap q = queryInfo(source);
    QStringList filters;
    for (const QVariant &v : q.value(u"filters"_s).toList()) {
        const QVariantMap m = v.toMap();
        filters.append(QStringList{m.value(u"key"_s).toString(), m.value(u"value"_s).toString(),
                                   b(m.value(u"negated"_s).toBool())}
                               .join(G));
    }
    return filters.join(L) + F + q.value(u"terms"_s).toStringList().join(L);
}

QString ticksText(const markdown::BlockEntry &e, const BlockShape &s)
{
    QStringList out;
    for (const MarginTick &t : marginTicksOf(e, s, QDate(2026, 10, 14), dates::UiLocale::Polish))
        out.append(QStringList{marginTickKindName(t.kind), t.label, t.description, t.link, b(t.alarm)}.join(G));
    return out.join(L);
}

QString docText(const QString &content, const QString &extra)
{
    const markdown::BlockDocument doc(content);
    QStringList records;
    for (int i = 0; i < doc.count(); ++i) {
        const markdown::BlockEntry &e = doc.at(i);
        const BlockShape s = shapeOf(e);
        QStringList f{kindName(e.kind),
                      e.body,
                      viewName(s.view),
                      n(s.headingLevel),
                      s.lang,
                      pos(e.body, s.editOffset),
                      tailLen(e.body, s.editSuffix),
                      s.editText,
                      taskStatusName(s.task),
                      s.calloutType,
                      b(s.calloutFolded),
                      plainTextOf(e),
                      plainTextOf(e, 12),
                      withoutTaskMarker(e),
                      bodyWithEditText(e, s.editText + u"ż"_s),
                      bodyWithEditText(e, u"ą\n```\n"_s + s.editText),
                      bodyWithEditText(e, s.editText + u"\n~~~~"_s),
                      bodyWithEditText(e, extra),
                      loneFenceClosed(e),
                      b(loneFenceRunsOn(doc, i)),
                      b(hasFilingDate(e.body)),
                      fenceText(e.body),
                      missingClosingFence(e.body),
                      embedsText(e.body),
                      transclusionsText(e.body),
                      b(onlyEmbeds(e.body)),
                      b(onlyEmbeds(e.body, true)),
                      propertiesText(e.body),
                      queryText(e.body),
                      ticksText(e, s),
                      tableCellLines(e.body).join(L),
                      retargetWebPicture(e.body, u"https://example.com/a.png"_s, u"assets/Mój kot (1).png"_s)};
        records.append(f.join(F));
    }
    QList<int> rows;
    QStringList headings;
    for (const Heading &h : documentHeadings(doc, &rows))
        headings.append(QStringList{n(h.level), h.text, n(h.line)}.join(G));
    QStringList rowText;
    for (int r : rows)
        rowText.append(n(r));
    records.append(headings.join(L) + F + rowText.join(L));
    return records.join(R);
}

QString triggersText(const QString &text)
{
    QStringList out;
    for (int p = 0; p <= text.size(); ++p) {
        if (p > 0 && p < text.size() && text[p].isLowSurrogate() && text[p - 1].isHighSurrogate())
            continue;
        const CompletionTrigger t = completionTriggerAt(text, p);
        if (!t.active())
            continue;
        out.append(QStringList{pos(text, p), t.mode, t.filter, pos(text, t.from), pos(text, t.to), t.token, t.closing}
                           .join(F));
    }
    return out.join(R);
}

bool chipStart(const QString &body, int p)
{
    const char32_t c = QStringView(body).sliced(p).toUcs4().value(0);
    static const QString starts = u"📅📆🗓⏳⌛🛫➕✅❌⏰(🔁🔺⏫🔼🔽⏬[SD"_s;
    return QStringView(starts).toUcs4().contains(c);
}

QString chipsText(const QString &body)
{
    const VaultConfig config;
    QStringList out;
    const auto boundary = [&](int p) {
        return p <= 0 || p >= body.size() || !(body[p].isLowSurrogate() && body[p - 1].isHighSurrogate());
    };
    const qsizetype space = body.indexOf(u' ');
    QList<int> offsets{0};
    if (space >= 0)
        offsets.append(int(space + 1));
    for (int k : offsets) {
        for (int s = k; s < body.size(); ++s) {
            if (!boundary(s) || !chipStart(body, s))
                continue;
            for (int e = s + 1; e <= std::min<int>(int(body.size()), s + 40); ++e) {
                if (!boundary(e))
                    continue;
                for (const QString scheme : {u"date"_s, u"reminder"_s, u"recur"_s, u"prio"_s, u"day"_s}) {
                    const QString url = scheme + u':' + n(s - k) + u'-' + n(e - k);
                    const QVariantMap m = tokenChip(body, url, k, true, config);
                    if (m.isEmpty())
                        continue;
                    const auto opt = [&](const QString &key) {
                        return m.contains(key) ? m.value(key).toString() : u"~"_s;
                    };
                    QString ref = u"~"_s;
                    if (m.contains(u"ref"_s)) {
                        const QVariantMap r = m.value(u"ref"_s).toMap();
                        ref = QStringList{n(r.value(u"kind"_s).toInt()), r.value(u"value"_s).toString(),
                                          n(r.value(u"ordinal"_s).toInt()), r.value(u"defaultTime"_s).toString()}
                                      .join(G);
                    }
                    out.append(QStringList{url,
                                           n(k),
                                           pos(body, m.value(u"from"_s).toInt()),
                                           pos(body, m.value(u"to"_s).toInt()),
                                           opt(u"kind"_s),
                                           opt(u"at"_s),
                                           opt(u"date"_s),
                                           opt(u"time"_s),
                                           b(m.value(u"alarm"_s).toBool()),
                                           m.value(u"rule"_s).toString(),
                                           m.value(u"priority"_s).toString(),
                                           b(m.value(u"logseq"_s).toBool()),
                                           b(m.value(u"isTask"_s).toBool()),
                                           opt(u"target"_s),
                                           ref}
                                       .join(F));
                }
            }
        }
    }
    return out.join(R);
}

QString sourceEditText(const QString &original, int from, int removed, const QString &inserted, const QString &eol)
{
    const auto edit = sourceEditOf(original, from, removed, inserted, eol);
    if (!edit)
        return u"-"_s;
    QString result = original;
    result.replace(edit->from, edit->removed, edit->inserted);
    return pos(original, edit->from) + F + n(edit->removed) + u'/'
           + n(original.mid(edit->from, edit->removed).toUtf8().size()) + F + edit->inserted + F + result;
}

QString slashText(const QString &filter)
{
    QStringList ids;
    for (const SlashCommand *c : filterSlashCommands(filter))
        ids.append(c->id);
    QStringList ranks;
    for (const SlashCommand &c : slashCommands())
        ranks.append(n(slashCommandRank(c, filter)) + G + n(slashMatchRank(c.nameEn, filter)));
    return ids.join(L) + F + ranks.join(L);
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"doc")
        return docText(at(0), at(1));
    if (mode == u"trig")
        return triggersText(input);
    if (mode == u"rle")
        return restoreLineEndings(at(0), at(1), at(2)) + F + shownText(at(0));
    if (mode == u"sedit")
        return sourceEditText(at(0), at(1).toInt(), at(2).toInt(), at(3), at(4));
    if (mode == u"insert") {
        int cursor = -1;
        const QString out = insertTokenAt(at(0), at(1).toInt(), at(2), &cursor);
        return out + F + pos(out, cursor);
    }
    if (mode == u"chip")
        return chipsText(input);
    if (mode == u"query")
        return queryText(input);
    if (mode == u"fm")
        return propertiesText(input);
    if (mode == u"retarget")
        return retargetWebPicture(at(0), at(1), at(2));
    if (mode == u"slash")
        return slashText(input);
    if (mode == u"cell")
        return tableCellLines(input).join(L);
    if (mode == u"delta") {
        const TextDelta d = TextDelta::between(at(0), at(1));
        // (Whole characters only: the generator's texts never share half of a surrogate pair.)
        return pos(at(0), d.from) + F + d.removed + F + d.inserted;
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
        // (Not QString::fromUtf8(), which drops a leading byte order mark.)
        QStringDecoder decoder(QStringDecoder::Utf8, QStringConverter::Flag::ConvertInitialBom);
        const QString text = decoder.decode(input);
        std::cout << answer(mode, text).toUtf8().toHex().constData() << '\n';
    }
    return 0;
}
