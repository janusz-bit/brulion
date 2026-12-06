// Differential test of uilayout (docs/RUST.md R6): the C++ implementation as it was before the module
// moved (OldCpp below, a frozen copy: it stays the oracle) against the Rust one (brulion-uilayout over
// the bridge) and against uilayout/uilayout.h — the facade over Rust — on tst_uilayout's rows and
// generated text: layouts with every kind of line (calls, comments, blanks, garbage, unclosed calls,
// CR/LF), notes with fences, Polish text, emoji, NUL and lone surrogates (which cross as U+FFFD, so
// the oracle reads the text as the bridge carries it).
#include "bridge/qstring.h"
#include "brulion-bridge/uilayout.rs.h"
#include "differential.h"
#include "uilayout/uilayout.h"

#include <QRandomGenerator>
#include <QRegularExpression>
#include <QTest>

#include <algorithm>

using namespace Qt::StringLiterals;
using namespace brulion;
using brulion::uilayout::Layout;
using brulion::uilayout::Place;
using brulion::uilayout::Vocabulary;

namespace OldCpp {

using brulion::uilayout::MaxBottom;

qsizetype buttonsOf(const QStringList &items)
{
    return std::ranges::count_if(items, [](const QString &i) { return i != u"|" && !i.startsWith(u'-'); });
}

QString overflowOf(const QString &placeName, const QStringList &items, const QString &item)
{
    if (placeName != u"bottom" || item.startsWith(u'-') || buttonsOf(items) < MaxBottom)
        return {};
    return u"more than %1 bottom buttons: “%2” left out"_s.arg(MaxBottom).arg(item);
}

QString problemOf(const QString &placeName, const QStringList &known, const QStringList &items, const QString &item)
{
    if (item.isEmpty())
        return u"an empty item"_s;
    if (item == u"|")
        return {};
    const QString name = item.startsWith(u'-') ? item.mid(1) : item;
    if (!known.contains(name))
        return u"“%1” is no item of %2"_s.arg(name, placeName);
    if (items.contains(name) || items.contains(u'-' + name))
        return u"“%1” is in %2 twice"_s.arg(name, placeName);
    return overflowOf(placeName, items, item);
}

Place readCall(const QString &name, const QString &arguments, const QStringList &known, int line, QStringList &warnings)
{
    Place place{name, {}};
    for (const QString &raw : arguments.split(u',')) {
        const QString item = raw.trimmed();
        const QString why = problemOf(name, known, place.items, item);
        if (why.isEmpty())
            place.items << item;
        else
            warnings << u"line %1: %2"_s.arg(line).arg(why);
    }
    return place;
}

const Place *placeOf(const Layout &layout, QStringView name)
{
    for (const Place &p : layout.places)
        if (p.name == name)
            return &p;
    return nullptr;
}

const Vocabulary &defaultVocabulary()
{
    static const Vocabulary v{
            {u"rail"_s,
             {u"journals"_s, u"calendar"_s, u"tasks"_s, u"habits"_s, u"gym"_s, u"flashcards"_s, u"allPages"_s,
              u"tags"_s, u"graph"_s, u"search"_s}},
            {u"panel"_s, {u"pages"_s, u"favorites"_s, u"recent"_s}},
            {u"tabs"_s, {u"bar"_s}},
            {u"more"_s,
             {u"favorite"_s,      u"rename"_s,      u"move"_s,        u"history"_s,     u"find"_s,     u"replace"_s,
              u"newTab"_s,        u"newWindow"_s,   u"splitView"_s,   u"sidePanel"_s,   u"otherApp"_s, u"reveal"_s,
              u"qrCode"_s,        u"pictureText"_s, u"addProperty"_s, u"ignoreTasks"_s, u"noteMode"_s, u"noteOptions"_s,
              u"notifications"_s, u"importNotes"_s, u"trash"_s}},
            {u"bottom"_s,
             {u"journals"_s, u"calendar"_s, u"search"_s, u"tasks"_s, u"habits"_s, u"gym"_s, u"flashcards"_s,
              u"allPages"_s, u"tags"_s, u"graph"_s}},
    };
    return v;
}

Layout parse(QStringView text, const Vocabulary &vocabulary)
{
    static const QRegularExpression call(uR"(^#([A-Za-z][A-Za-z0-9]*)\((.*)\)$)"_s);
    Layout out;
    const QStringList lines = text.toString().split(u'\n');
    for (int i = 0; i < lines.size(); ++i) {
        const QString line = lines.at(i).trimmed();
        if (line.isEmpty() || line.startsWith(u"//"))
            continue;
        const QRegularExpressionMatch m = call.match(line);
        const QString name = m.captured(1);
        if (!m.hasMatch()) {
            out.warnings << u"line %1: no call"_s.arg(i + 1);
        } else if (!vocabulary.contains(name)) {
            out.warnings << u"line %1: no place “%2”"_s.arg(i + 1).arg(name);
        } else if (placeOf(out, name)) {
            out.warnings << u"line %1: a second %2"_s.arg(i + 1).arg(name);
        } else {
            out.places << readCall(name, m.captured(2), vocabulary.value(name), i + 1, out.warnings);
        }
    }
    return out;
}

QString print(const Layout &layout)
{
    QString out;
    for (const Place &p : layout.places)
        out += u'#' + p.name + u'(' + p.items.join(u", "_s) + u")\n"_s;
    return out;
}

QString blockOf(QStringView note)
{
    static const QRegularExpression open(uR"(^[ \t]*(```|~~~)[ \t]*brulion-layout[ \t]*$)"_s);
    const QStringList lines = note.toString().remove(u'\r').split(u'\n');
    for (int i = 0; i < lines.size(); ++i) {
        const QRegularExpressionMatch m = open.match(lines.at(i));
        if (!m.hasMatch())
            continue;
        QString body;
        for (int j = i + 1; j < lines.size(); ++j) {
            if (lines.at(j).trimmed() == m.captured(1))
                return body;
            body += lines.at(j) + u'\n';
        }
        return {}; // (never closed)
    }
    return {};
}

QStringList shown(const Layout &layout, QStringView place, const QStringList &fallback)
{
    const Place *p = placeOf(layout, place);
    if (!p)
        return fallback;
    QStringList out;
    for (const QString &item : p->items)
        if (item != u"|" && !item.startsWith(u'-'))
            out << item;
    return out;
}

} // namespace OldCpp

namespace {

namespace rsl = brulion::rs::uilayout;

/// The text as the bridge carries it (a lone surrogate as U+FFFD).
QString carried(const QString &text)
{
    return QString::fromUtf8(bridge::utf8Of(text));
}

rust::Vec<rust::String> rustStrings(const QStringList &list)
{
    rust::Vec<rust::String> out;
    for (const QString &s : list)
        out.push_back(bridge::toRustString(s));
    return out;
}

QStringList qtStrings(const rust::Vec<rust::String> &list)
{
    QStringList out;
    for (const rust::String &s : list)
        out << bridge::toQString(s);
    return out;
}

rust::Vec<rsl::Place> rustVocabulary(const Vocabulary &vocabulary)
{
    rust::Vec<rsl::Place> out;
    for (auto it = vocabulary.cbegin(); it != vocabulary.cend(); ++it)
        out.push_back(rsl::Place{bridge::toRustString(it.key()), rustStrings(it.value())});
    return out;
}

Layout qtLayout(const rsl::Layout &layout)
{
    Layout out;
    for (const rsl::Place &p : layout.places)
        out.places.append(Place{bridge::toQString(p.name), qtStrings(p.items)});
    out.warnings = qtStrings(layout.warnings);
    return out;
}

rsl::Layout rustLayout(const Layout &layout)
{
    rsl::Layout out;
    for (const Place &p : layout.places)
        out.places.push_back(rsl::Place{bridge::toRustString(p.name), rustStrings(p.items)});
    out.warnings = rustStrings(layout.warnings);
    return out;
}

/// A layout as one text for comparing and for a failure message.
QString dump(const Layout &layout)
{
    QString out;
    for (const Place &p : layout.places)
        out += u"[%1: %2]"_s.arg(p.name, p.items.join(u'•'));
    return out + u" warnings: "_s + layout.warnings.join(u'•');
}

Layout viaRust(const QString &text, const Vocabulary &vocabulary)
{
    const bridge::Utf8 utf8(text);
    return qtLayout(rsl::parse(utf8.str(), rustVocabulary(vocabulary)));
}

/// tst_uilayout's rows and generated text, as `count` layouts.
QList<QString> layoutTexts(int count)
{
    QList<QString> out = {
            u"// Mój układ\n#rail(journals, tasks, |, calendar)\n\n  #panel( favorites , recent, -pages )\n"
            u"#bottom(journals, tasks, search)\n"_s,
            u"#sufit(a)\n#rail(tasks)"_s,
            u"#rail(tasks, żółw)"_s,
            u"#rail(tasks, tasks)"_s,
            u"#rail(tasks, -tasks)"_s,
            u"#rail(tasks)\n#rail(search)"_s,
            u"rail(tasks)\n#rail(search)"_s,
            u"#rail(tasks, search\n#rail(graph)"_s,
            u"#rail(tasks, , search)"_s,
            u"#bottom(journals, tasks, search, calendar, graph, tags)\n#tabs(off)"_s,
            u"#bottom(journals, |, tasks)"_s,
            u"#bottom(journals, |, tasks, -tags, search, calendar, graph)"_s,
            u"#rail(journals,tasks,|,calendar)\n#panel(-pages, recent)"_s,
            u"#a(x, y)\n#rail(tasks)"_s,
            u"#rail(tasks)\r\n#panel(recent)\r\n"_s,
            u"#rail(tasks)  \n #panel(recent)　\n"_s,
    };
    out.append(test::differentialTexts(20261206, 120));
    static const QStringList places = {u"rail"_s,  u"panel"_s, u"tabs"_s, u"more"_s, u"bottom"_s,
                                       u"sufit"_s, u"Rail"_s,  u"ąę"_s,   u"r2"_s,   u"9"_s};
    static const QStringList items = {
            u"journals"_s, u"calendar"_s, u"tasks"_s,      u"search"_s,  u"graph"_s, u"tags"_s,     u"habits"_s,
            u"gym"_s,      u"pages"_s,    u"favorites"_s,  u"recent"_s,  u"bar"_s,   u"favorite"_s, u"trash"_s,
            u"żółw"_s,     u"|"_s,        u"-tasks"_s,     u"-search"_s, u"-"_s,     u"--tasks"_s,  u""_s,
            u"  "_s,       u"allPages"_s, u"flashcards"_s, u"😀"_s,      u"a b"_s,   u"-bar"_s,     u"|x"_s};
    QRandomGenerator random(20261206);
    const QStringList garbage = test::differentialTexts(7, 40);
    while (out.size() < count) {
        QStringList textLines;
        const int lineCount = random.bounded(1, 9);
        for (int l = 0; l < lineCount; ++l) {
            switch (random.bounded(8)) {
            case 0:
            case 1:
            case 2:
            case 3: {
                QStringList chosen;
                const int n = random.bounded(0, 9);
                for (int k = 0; k < n; ++k)
                    chosen << items.at(random.bounded(qsizetype(items.size())));
                const QString glue = random.bounded(3) == 0 ? u","_s : (random.bounded(2) == 0 ? u", "_s : u" , "_s);
                QString call = u"#"_s + places.at(random.bounded(qsizetype(places.size()))) + u"("_s + chosen.join(glue)
                               + u")"_s;
                if (random.bounded(5) == 0)
                    call = u"  "_s + call + u" \t\r"_s;
                if (random.bounded(9) == 0)
                    call.chop(1); // (unclosed)
                textLines << call;
                break;
            }
            case 4: textLines << u"// komentarz "_s + garbage.at(random.bounded(qsizetype(garbage.size()))); break;
            case 5: textLines << QString(); break;
            case 6: textLines << garbage.at(random.bounded(qsizetype(garbage.size()))); break;
            default: textLines << u"#"_s + places.at(random.bounded(qsizetype(places.size()))) + u"(tasks))"_s; break;
            }
        }
        out.append(textLines.join(random.bounded(6) == 0 ? u"\r\n"_s : u"\n"_s));
    }
    out.resize(count);
    return out;
}

QList<QString> notes(int count)
{
    QList<QString> out = {
            u"---\nbrulion: settings\n---\n# Ustawienia\n\n```brulion-layout\n#rail(tasks)\n#tabs(off)\n```\n\n"
            u"```brulion-layout\n#rail(search)\n```\n"_s,
            u"```\n#rail(tasks)\n```\n"_s,
            u"```brulion-layout\n#rail(tasks)\n"_s,
            u"~~~brulion-layout\r\n#rail(tasks)\r\n~~~\r\n"_s,
            u"```brulion-layout\n#rail(tasks)\n~~~\n```"_s,
            u"  ```  brulion-layout \t\n#rail(tasks)\n  ```  \n"_s,
            u"```brulion-layout extra\n#rail(tasks)\n```\n"_s,
            u"```brulion-layout\n```\n"_s,
            QString(),
    };
    static const QStringList pieces = {u"```brulion-layout"_s,
                                       u"~~~brulion-layout"_s,
                                       u"```"_s,
                                       u"~~~"_s,
                                       u"  ```  brulion-layout  "_s,
                                       u"#rail(tasks)"_s,
                                       u"#panel(-pages)"_s,
                                       u"Zażółć gęślą jaźń"_s,
                                       u"```brulion-layouts"_s,
                                       u"```brulion-layout x"_s,
                                       u"\t~~~\t"_s,
                                       u"😀"_s,
                                       u""_s,
                                       u"``` brulion-layout"_s};
    QRandomGenerator random(20261207);
    while (out.size() < count) {
        QStringList textLines;
        const int lineCount = random.bounded(1, 10);
        for (int l = 0; l < lineCount; ++l)
            textLines << pieces.at(random.bounded(qsizetype(pieces.size())));
        out.append(textLines.join(random.bounded(4) == 0 ? u"\r\n"_s : u"\n"_s));
    }
    out.append(test::differentialTexts(11, 30));
    return out;
}

} // namespace

class TestUiLayoutDifferential : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void defaultVocabulary();
    void parse_data();
    void parse();
    void customVocabulary();
    void print();
    void blockOf();
    void shown();
};

void TestUiLayoutDifferential::defaultVocabulary()
{
    // The oracle's, the facade's and Rust's vocabularies are one.
    QVERIFY(brulion::uilayout::defaultVocabulary() == OldCpp::defaultVocabulary());
    Vocabulary fromRust;
    for (const rsl::Place &p : rsl::default_vocabulary())
        fromRust.insert(bridge::toQString(p.name), qtStrings(p.items));
    QVERIFY(fromRust == OldCpp::defaultVocabulary());
}

void TestUiLayoutDifferential::parse_data()
{
    QTest::addColumn<int>("which");
    QTest::newRow("default vocabulary") << 0;
    QTest::newRow("another vocabulary") << 1;
}

void TestUiLayoutDifferential::parse()
{
    QFETCH(int, which);
    const Vocabulary vocabulary = which == 0 ? OldCpp::defaultVocabulary()
                                             : Vocabulary{{u"a"_s, {u"x"_s, u"y"_s, u"|"_s}},
                                                          {u"rail"_s, {u"tasks"_s, u"żółw"_s, u"😀"_s}},
                                                          {u"bottom"_s,
                                                           {u"journals"_s, u"tasks"_s, u"search"_s, u"calendar"_s,
                                                            u"graph"_s, u"tags"_s, u"habits"_s}}};
    const QList<QString> inputs = layoutTexts(700);
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [&](const QString &in) { return dump(OldCpp::parse(carried(in), vocabulary)); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle, [&](const QString &in) { return dump(viaRust(in, vocabulary)); }, show));
    QVERIFY(test::agree(
            "C++ / uilayout::parse", inputs, oracle,
            [&](const QString &in) { return dump(brulion::uilayout::parse(in, vocabulary)); }, show));
}

void TestUiLayoutDifferential::customVocabulary()
{
    // A place named twice cannot be in a QHash; an empty vocabulary has no place at all.
    QVERIFY(OldCpp::parse(u"#rail(tasks)"_s, {}).places.isEmpty());
    QVERIFY(viaRust(u"#rail(tasks)"_s, {}).places.isEmpty());
    QCOMPARE(dump(brulion::uilayout::parse(u"#rail(tasks)"_s, {})), dump(OldCpp::parse(u"#rail(tasks)"_s, {})));
}

void TestUiLayoutDifferential::print()
{
    QList<Layout> layouts;
    for (const QString &text : layoutTexts(400))
        layouts.append(OldCpp::parse(carried(text), OldCpp::defaultVocabulary()));
    layouts.append(Layout{});
    QList<int> indexes;
    for (int i = 0; i < layouts.size(); ++i)
        indexes.append(i);
    const auto show = [&](int i) -> QString { return dump(layouts.at(i)); };
    QVERIFY(test::agree(
            "C++ / Rust", indexes, [&](int i) { return OldCpp::print(layouts.at(i)); },
            [&](int i) { return bridge::toQString(rsl::print(rustLayout(layouts.at(i)))); }, show));
    QVERIFY(test::agree(
            "C++ / uilayout::print", indexes, [&](int i) { return OldCpp::print(layouts.at(i)); },
            [&](int i) { return brulion::uilayout::print(layouts.at(i)); }, show));
}

void TestUiLayoutDifferential::blockOf()
{
    const QList<QString> inputs = notes(600);
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QString &in) { return OldCpp::blockOf(carried(in)); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const QString &in) {
                const bridge::Utf8 utf8(in);
                return bridge::toQString(rsl::block_of(utf8.str()));
            },
            show));
    QVERIFY(test::agree(
            "C++ / uilayout::blockOf", inputs, oracle, [](const QString &in) { return brulion::uilayout::blockOf(in); },
            show));
}

void TestUiLayoutDifferential::shown()
{
    QList<Layout> layouts;
    for (const QString &text : layoutTexts(300))
        layouts.append(OldCpp::parse(carried(text), OldCpp::defaultVocabulary()));
    struct Case {
        int layout;
        QString place;
    };
    QList<Case> cases;
    for (int i = 0; i < layouts.size(); ++i)
        for (const QString &place : {u"rail"_s, u"panel"_s, u"tabs"_s, u"more"_s, u"bottom"_s, u"nowhere"_s, QString()})
            cases.append({i, place});
    const QStringList fallback = {u"żółw"_s, u"|"_s, u"-x"_s};
    const auto show = [&](const Case &c) -> QString { return c.place + u": "_s + dump(layouts.at(c.layout)); };
    QVERIFY(test::agree(
            "C++ / Rust", cases, [&](const Case &c) { return OldCpp::shown(layouts.at(c.layout), c.place, fallback); },
            [&](const Case &c) {
                const bridge::Utf8 place(c.place);
                return qtStrings(rsl::shown(rustLayout(layouts.at(c.layout)), place.str(), rustStrings(fallback)));
            },
            show));
    QVERIFY(test::agree(
            "C++ / uilayout::shown", cases,
            [&](const Case &c) { return OldCpp::shown(layouts.at(c.layout), c.place, fallback); },
            [&](const Case &c) { return brulion::uilayout::shown(layouts.at(c.layout), c.place, fallback); }, show));
}

QTEST_GUILESS_MAIN(TestUiLayoutDifferential)
#include "tst_uilayout_differential.moc"
