// The translations as files (i18n/brulion_<language>.ts, i18n/README.md): every text of the
// languages Brulion is translated into is translated, each translation keeps its source's
// placeholders (%1 … %9, %L1, %n) and its plural forms, and its words are apart — a translation
// whose spaces are all no-break spaces (a tool that turned every space into &#xa0;) never wraps.
#include <QFile>
#include <QHash>
#include <QRegularExpression>
#include <QTest>
#include <QXmlStreamReader>

using namespace Qt::StringLiterals;

namespace {

struct Message {
    QString context, source;
    QStringList translations; ///< one, or a plural's forms
    bool unfinished = false;
    bool plural = false;
    bool gone = false; ///< vanished or obsolete: kept by lupdate for later, never shown
};

QList<Message> readTs(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return {};
    QXmlStreamReader xml(&file);
    QList<Message> out;
    QString context;
    Message m;
    while (!xml.atEnd()) {
        xml.readNext();
        if (!xml.isStartElement())
            continue;
        const auto name = xml.name();
        if (name == u"name") {
            context = xml.readElementText();
        } else if (name == u"message") {
            if (!m.source.isNull())
                out.append(m);
            m = Message{};
            m.context = context;
            m.plural = xml.attributes().value(u"numerus") == u"yes";
        } else if (name == u"source") {
            m.source = xml.readElementText();
        } else if (name == u"translation") {
            const QStringView type = xml.attributes().value(u"type");
            m.unfinished = type == u"unfinished";
            m.gone = type == u"vanished" || type == u"obsolete";
            if (!m.plural)
                m.translations = {xml.readElementText()};
        } else if (name == u"numerusform") {
            m.translations << xml.readElementText();
        }
    }
    if (!m.source.isNull())
        out.append(m);
    return out;
}

/// The placeholders of a text, sorted: "%1", "%L2", "%n" (each once).
QStringList placeholders(const QString &text)
{
    static const QRegularExpression re(u"%(?:L?[1-9]|n)"_s);
    QStringList out;
    for (auto it = re.globalMatch(text); it.hasNext();)
        out << it.next().captured(0);
    out.removeDuplicates();
    out.sort();
    return out;
}

QString tsPath(const QString &language)
{
    return QStringLiteral(BRULION_SOURCE_DIR) + u"/i18n/brulion_"_s + language + u".ts"_s;
}

} // namespace

class TestTranslations : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void placeholdersOfAText()
    {
        // What the check compares: each placeholder once, sorted; a bare "%" is none.
        QCOMPARE(placeholders(u"%2 z %1, %n, %L3, %1 i 100%"_s), (QStringList{u"%1"_s, u"%2"_s, u"%L3"_s, u"%n"_s}));
        QCOMPARE(placeholders(u"100 %"_s), QStringList());
    }

    void languages_data()
    {
        QTest::addColumn<QString>("language");
        QTest::newRow("pl") << u"pl"_s;
        QTest::newRow("de") << u"de"_s;
    }
    void languages()
    {
        QFETCH(QString, language);
        const QList<Message> messages = readTs(tsPath(language));
        QVERIFY2(messages.size() > 1000, qPrintable(tsPath(language)));
        QStringList problems;
        for (const Message &m : messages) {
            if (m.gone)
                continue;
            const QString where = m.context + u": "_s + m.source.left(60);
            if (m.unfinished) {
                problems << u"not translated: "_s + where;
                continue;
            }
            if (m.plural && m.translations.size() < 2)
                problems << u"plural without its forms: "_s + where;
            for (const QString &t : m.translations) {
                // (%n may be left out of a singular form: "eine Notiz".)
                QStringList wanted = placeholders(m.source);
                QStringList got = placeholders(t);
                if (m.plural) {
                    wanted.removeAll(u"%n"_s);
                    got.removeAll(u"%n"_s);
                }
                if (got != wanted)
                    problems << u"placeholders %1 instead of %2: "_s.arg(got.join(u' '), wanted.join(u' ')) + where;
                if (t.contains(QChar(0xa0)) && !t.contains(u' ') && m.source.contains(u' '))
                    problems << u"no-break spaces only: "_s + where;
            }
        }
        QVERIFY2(problems.isEmpty(), qPrintable(problems.mid(0, 20).join(u'\n')));
    }
};

QTEST_GUILESS_MAIN(TestTranslations)
#include "tst_translations.moc"
