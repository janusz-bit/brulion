// The io module's own HTML parser (io/htmldom.h; docs/ATRAMENT.md "M5: Qt Quick out", step 1):
// character references, tags and attributes as browsers read them, HTML's implicit ends, raw text,
// broken and hostile input (unclosed and stray tags, `<` in text, deep nesting, huge attribute
// runs), Polish text throughout. QtCore only: no QGuiApplication.
#include "io/htmldom.h"

#include <QElapsedTimer>
#include <QtTest>

using namespace brulion::io::html;
using namespace Qt::StringLiterals;

namespace {

// The tree as one line: elements as name(children…), text as "text" (texts next to each other are
// one, as in browsers) — what a test compares.
QString dump(const Document &doc, int index = 0)
{
    const Node &n = doc.node(index);
    if (n.kind == Node::Kind::Text)
        return u'"' + n.text + u'"';
    QStringList parts;
    for (const int c : n.children)
        parts.append(dump(doc, c));
    if (index == 0)
        return parts.join(u' ');
    return n.name + u'(' + parts.join(u' ') + u')';
}

QString tree(const QString &html)
{
    return dump(Document::parse(html));
}

} // namespace

class TestHtmlDom : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void references_data();
    void references();
    void tags_data();
    void tags();
    void attributes();
    void implicitEnds_data();
    void implicitEnds();
    void rawText();
    void titleAndText();
    void broken_data();
    void broken();
    void deepNesting();
    void depthLimit();
    void linearTime();
};

void TestHtmlDom::references_data()
{
    QTest::addColumn<QString>("in");
    QTest::addColumn<QString>("out");
    QTest::newRow("plain") << u"Zażółć gęślą jaźń"_s << u"Zażółć gęślą jaźń"_s;
    QTest::newRow("basic") << u"a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;"_s << u"a & b <c> \"d\" 'e'"_s;
    QTest::newRow("nbsp") << u"a&nbsp;b"_s << u"a b"_s;
    QTest::newRow("named Polish") << u"&oacute; &Oacute; &eacute;"_s << u"ó Ó é"_s;
    QTest::newRow("typography") << u"&ndash; &mdash; &hellip; &bdquo;x&rdquo; &euro; &copy;"_s << u"– — … „x” € ©"_s;
    QTest::newRow("decimal") << u"&#261;&#322;"_s << u"ął"_s;
    QTest::newRow("hex") << u"&#x105;&#X142;&#x1F600;"_s << u"ął\U0001F600"_s;
    QTest::newRow("no semicolon stays") << u"&amp b &#261 c"_s << u"&amp b &#261 c"_s;
    QTest::newRow("unknown stays") << u"&zażółć; &foo;"_s << u"&zażółć; &foo;"_s;
    QTest::newRow("case matters") << u"&AMP; &Amp;"_s << u"&AMP; &Amp;"_s;
    QTest::newRow("zero") << u"a&#0;b"_s << u"a�b"_s;
    QTest::newRow("surrogate") << u"a&#xD800;b"_s << u"a�b"_s;
    QTest::newRow("too big") << u"a&#x110000;b&#99999999999;c"_s << u"a�b�c"_s;
    QTest::newRow("lone amp") << u"a & b &"_s << u"a & b &"_s;
    QTest::newRow("double") << u"&amp;amp;"_s << u"&amp;"_s;
    QTest::newRow("hex letters' ends") << u"&#xff;&#XFF;&#xAa;&#xg;"_s << u"ÿÿª&#xg;"_s;
    QTest::newRow("empty") << u"&; &#; &#x;"_s << u"&; &#; &#x;"_s;
    // (A reference ends within 33 characters of its `&`: longer ones are text.)
    QTest::newRow("long, read") << u"&#"_s + QString(29, u'0') + u"65;"_s << u"A"_s;
    QTest::newRow("too long, text") << u"&#"_s + QString(30, u'0') + u"65;"_s << u"&#"_s + QString(30, u'0') + u"65;"_s;
}

void TestHtmlDom::references()
{
    QFETCH(QString, in);
    QFETCH(QString, out);
    QCOMPARE(decodeCharacterReferences(in), out);
}

void TestHtmlDom::tags_data()
{
    QTest::addColumn<QString>("html");
    QTest::addColumn<QString>("dump");
    QTest::newRow("text") << u"Ala ma kota"_s << u"\"Ala ma kota\""_s;
    QTest::newRow("element") << u"<p>Zażółć</p>"_s << u"p(\"Zażółć\")"_s;
    QTest::newRow("upper case") << u"<P>a</P><B>b</b>"_s << u"p(\"a\") b(\"b\")"_s;
    QTest::newRow("nested") << u"<p>a <b>b <i>c</i></b> d</p>"_s << u"p(\"a \" b(\"b \" i(\"c\")) \" d\")"_s;
    QTest::newRow("void") << u"a<br>b<hr>c<img src=x>d"_s << u"\"a\" br() \"b\" hr() \"c\" img() \"d\""_s;
    QTest::newRow("self-closing void") << u"a<br/>b<br />c"_s << u"\"a\" br() \"b\" br() \"c\""_s;
    QTest::newRow("self-closing non-void is a start") << u"<div/>a</div>"_s << u"div(\"a\")"_s;
    QTest::newRow("comment") << u"a<!-- <b>x</b> -->b"_s << u"\"ab\""_s;
    QTest::newRow("doctype") << u"<!DOCTYPE html><p>a</p>"_s << u"p(\"a\")"_s;
    QTest::newRow("cdata") << u"<p><![CDATA[a<b>]]></p>"_s << u"p(\"a<b>\")"_s;
    QTest::newRow("cdata empty") << u"a<![CDATA[]]>b"_s << u"\"ab\""_s;
    QTest::newRow("cdata as written") << u"<![CDATA[&amp;]]>"_s << u"\"&amp;\""_s;
    QTest::newRow("cdata unclosed") << u"a<![CDATA[b"_s << u"\"ab\""_s;
    QTest::newRow("processing instruction") << u"<?xml version=\"1.0\"?><p>a</p>"_s << u"p(\"a\")"_s;
    QTest::newRow("text references") << u"<p>&lt;b&gt; &amp;</p>"_s << u"p(\"<b> &\")"_s;
    QTest::newRow("whitespace kept") << u"<p> a \n b </p>"_s << u"p(\" a \n b \")"_s;
    QTest::newRow("namespaced") << u"<en-note><en-todo checked=\"true\"/>x</en-note>"_s << u"en-note(en-todo(\"x\"))"_s;
}

void TestHtmlDom::tags()
{
    QFETCH(QString, html);
    QFETCH(QString, dump);
    QCOMPARE(tree(html), dump);
}

void TestHtmlDom::attributes()
{
    const Document doc = Document::parse(
            u"<a HREF=\"https://example.org/?a=1&amp;b=2\" title='Zażółć &quot;x&quot;' data-x=bare hidden "
            "href=second class = \"a b\">x</a>"_s);
    const int a = doc.find(u"a");
    QVERIFY(a > 0);
    const Node &n = doc.node(a);
    QCOMPARE(n.attribute(u"href"), std::optional<QString>(u"https://example.org/?a=1&b=2"_s));
    QCOMPARE(n.attribute(u"title"), std::optional<QString>(u"Zażółć \"x\""_s));
    QCOMPARE(n.attribute(u"data-x"), std::optional<QString>(u"bare"_s));
    QCOMPARE(n.attribute(u"hidden"), std::optional<QString>(u""_s));
    QCOMPARE(n.attribute(u"class"), std::optional<QString>(u"a b"_s));
    QCOMPARE(n.attribute(u"alt"), std::nullopt);
    // A name inside another's quoted value is not an attribute.
    const Document img = Document::parse(u"<img alt=\"x src=evil\" src='good'>"_s);
    QCOMPARE(img.node(img.find(u"img")).attribute(u"src"), std::optional<QString>(u"good"_s));
    // Quoted values next to each other.
    const Document packed = Document::parse(u"<a x=\"1\"y='2'z=3>t</a>"_s);
    const Node &p = packed.node(packed.find(u"a"));
    QCOMPARE(p.attribute(u"x"), std::optional<QString>(u"1"_s));
    QCOMPARE(p.attribute(u"y"), std::optional<QString>(u"2"_s));
    QCOMPARE(p.attribute(u"z"), std::optional<QString>(u"3"_s));
    // A `>` inside a quoted value does not end the tag.
    const Document quoted = Document::parse(u"<a title=\"a > b\">x</a>"_s);
    QCOMPARE(dump(quoted), u"a(\"x\")"_s);
    QCOMPARE(quoted.node(quoted.find(u"a")).attribute(u"title"), std::optional<QString>(u"a > b"_s));
}

void TestHtmlDom::implicitEnds_data()
{
    QTest::addColumn<QString>("html");
    QTest::addColumn<QString>("dump");
    QTest::newRow("p by p") << u"<p>a<p>b"_s << u"p(\"a\") p(\"b\")"_s;
    QTest::newRow("p by div") << u"<p>a<div>b</div>"_s << u"p(\"a\") div(\"b\")"_s;
    QTest::newRow("p by list") << u"<p>a<ul><li>b</ul>"_s << u"p(\"a\") ul(li(\"b\"))"_s;
    QTest::newRow("p by heading") << u"<p>a<h2>b</h2>"_s << u"p(\"a\") h2(\"b\")"_s;
    QTest::newRow("p by table") << u"<p>a<table><tr><td>b</table>"_s << u"p(\"a\") table(tr(td(\"b\")))"_s;
    QTest::newRow("p stays in inline") << u"<p>a<b>b</b>c"_s << u"p(\"a\" b(\"b\") \"c\")"_s;
    QTest::newRow("li by li") << u"<ul><li>a<li>b</ul>"_s << u"ul(li(\"a\") li(\"b\"))"_s;
    QTest::newRow("nested lists") << u"<ul><li>a<ul><li>b<li>c</ul><li>d</ul>"_s
                                  << u"ul(li(\"a\" ul(li(\"b\") li(\"c\"))) li(\"d\"))"_s;
    QTest::newRow("dt dd") << u"<dl><dt>a<dd>b<dt>c</dl>"_s << u"dl(dt(\"a\") dd(\"b\") dt(\"c\"))"_s;
    QTest::newRow("cells and rows") << u"<table><tr><td>a<td>b<tr><th>c</table>"_s
                                    << u"table(tr(td(\"a\") td(\"b\")) tr(th(\"c\")))"_s;
    QTest::newRow("tbody") << u"<table><tbody><tr><td>a</td></tr></tbody></table>"_s
                           << u"table(tbody(tr(td(\"a\"))))"_s;
    QTest::newRow("nested table") << u"<table><tr><td><table><tr><td>a</table><td>b</table>"_s
                                  << u"table(tr(td(table(tr(td(\"a\")))) td(\"b\")))"_s;
    QTest::newRow("option") << u"<select><option>a<option>b</select>"_s << u"select(option(\"a\") option(\"b\"))"_s;
    QTest::newRow("end closes inner") << u"<div><b>a</div>b"_s << u"div(b(\"a\")) \"b\""_s;
    QTest::newRow("sections") << u"<table><thead><tr><td>a<tbody><tr><td>b<tfoot><tr><td>c</table>"_s
                              << u"table(thead(tr(td(\"a\"))) tbody(tr(td(\"b\"))) tfoot(tr(td(\"c\"))))"_s;
    QTest::newRow("heading by heading") << u"<h1>a<h2>b</h2>"_s << u"h1(\"a\") h2(\"b\")"_s;
    QTest::newRow("not a heading") << u"<h1>a<ht>b</ht>"_s << u"h1(\"a\" ht(\"b\"))"_s;
}

void TestHtmlDom::implicitEnds()
{
    QFETCH(QString, html);
    QFETCH(QString, dump);
    QCOMPARE(tree(html), dump);
}

void TestHtmlDom::rawText()
{
    // Script and style: their text is theirs, never tags.
    QCOMPARE(tree(u"<p>a</p><script>if (a<b) document.write('<p>x</p>')</script><p>b</p>"_s),
             u"p(\"a\") script(\"if (a<b) document.write('<p>x</p>')\") p(\"b\")"_s);
    QCOMPARE(tree(u"<style>p{color:red}</STYLE>x"_s), u"style(\"p{color:red}\") \"x\""_s);
    // Unclosed: to the end, as in browsers.
    QCOMPARE(tree(u"a<script>b<p>c"_s), u"\"a\" script(\"b<p>c\")"_s);
    // Not ended by another raw element's end tag.
    QCOMPARE(tree(u"<script>a</style>b</script>c"_s), u"script(\"a</style>b\") \"c\""_s);
    // A script's references stay as written.
    QCOMPARE(tree(u"<script>a &amp; b</script>"_s), u"script(\"a &amp; b\")"_s);
    // A textarea's and the title's text: references decoded, no tags.
    QCOMPARE(tree(u"<textarea><b>a &amp; b</b></textarea>"_s), u"textarea(\"<b>a & b</b>\")"_s);
}

void TestHtmlDom::titleAndText()
{
    const Document doc = Document::parse(
            u"<html><head><title> Notatki\n  z <b>dnia</b> </title></head><body><p>Ala <b>ma</b> kota</p></body></html>"_s);
    QCOMPARE(doc.title(), u"Notatki z <b>dnia</b>"_s);
    QCOMPARE(doc.textOf(doc.find(u"body")), u"Ala ma kota"_s);
    QCOMPARE(Document::parse(u"<p>x</p>"_s).title(), QString());
}

void TestHtmlDom::broken_data()
{
    QTest::addColumn<QString>("html");
    QTest::addColumn<QString>("dump");
    QTest::newRow("lone <") << u"a < b <3 c"_s << u"\"a < b <3 c\""_s;
    QTest::newRow("< at the end") << u"a<"_s << u"\"a<\""_s;
    // (The end of the text inside a tag: the tag is dropped, as browsers drop it.)
    QTest::newRow("unclosed tag") << u"a<b"_s << u"\"a\""_s;
    QTest::newRow("unclosed attribute") << u"a<a href=\"x>b"_s << u"\"a\""_s;
    QTest::newRow("unclosed end tag") << u"a</b"_s << u"\"a\""_s;
    QTest::newRow("stray end") << u"a</b>c</p>d"_s << u"\"acd\""_s;
    QTest::newRow("unclosed element") << u"<b>a<i>b"_s << u"b(\"a\" i(\"b\"))"_s;
    QTest::newRow("misnested") << u"<b>a<i>b</b>c</i>d"_s << u"b(\"a\" i(\"b\")) \"cd\""_s;
    QTest::newRow("unclosed comment") << u"a<!-- b"_s << u"\"a\""_s;
    QTest::newRow("empty end") << u"a</>b"_s << u"\"ab\""_s;
    QTest::newRow("end with junk") << u"<p>a</p foo=bar>b"_s << u"p(\"a\") \"b\""_s;
    QTest::newRow("bogus") << u"a<!x>b"_s << u"\"ab\""_s;
    QTest::newRow("NUL") << u"a\u0000b"_s << u"\"a�b\""_s;
    QTest::newRow("</ at the end") << u"a</"_s << u"\"a</\""_s;
    QTest::newRow("bogus end") << u"a</ x>b"_s << u"\"ab\""_s;
    QTest::newRow("processing instruction unclosed") << u"a<?x"_s << u"\"a\""_s;
}

void TestHtmlDom::broken()
{
    QFETCH(QString, html);
    QFETCH(QString, dump);
    QCOMPARE(tree(html), dump);
}

void TestHtmlDom::deepNesting()
{
    // 100 000 nested elements: tags past the depth are dropped, the text stays, nothing overflows.
    QString html;
    for (int i = 0; i < 100000; ++i)
        html += u"<div><span>"_s;
    html += u"żółw"_s;
    const Document doc = Document::parse(html, 64);
    QCOMPARE(doc.textOf(0), u"żółw"_s);
    int depth = 0;
    for (int i = doc.size() - 1; i > 0 && doc.node(i).kind == Node::Kind::Text; --i) {
        for (int p = doc.node(i).parent; p > 0; p = doc.node(p).parent)
            ++depth;
        break;
    }
    QVERIFY(depth <= 64);
}

void TestHtmlDom::depthLimit()
{
    // Elements up to the depth keep their tags; deeper ones lose them, their text staying — but
    // a raw text element's text goes with it (a script's never becomes text).
    QCOMPARE(dump(Document::parse(u"<b><i><u>x</u></i></b>"_s, 2)), u"b(i(\"x\"))"_s);
    QCOMPARE(dump(Document::parse(u"<b><i>x</i></b>"_s, 2)), u"b(i(\"x\"))"_s);
    QCOMPARE(dump(Document::parse(u"<b><i><script>alert(1)</script>y</i></b>"_s, 2)), u"b(i(\"y\"))"_s);
    QCOMPARE(dump(Document::parse(u"<b><br><i><br></i></b>"_s, 2)), u"b(br() i())"_s);
}

void TestHtmlDom::linearTime()
{
    // Many attributes, many unclosed elements, a long run of `<`: each parsed in linear time.
    const QString many = u"<a "_s + u"x=1 "_s.repeated(200000) + u">t</a>"_s;
    const QString unclosed = u"<b>x"_s.repeated(100000);
    const QString lt = u"<"_s.repeated(500000);
    QElapsedTimer t;
    t.start();
    QCOMPARE(Document::parse(many).textOf(0), u"t"_s);
    QCOMPARE(Document::parse(unclosed).textOf(0).size(), 100000);
    QCOMPARE(Document::parse(lt).textOf(0).size(), 500000);
    QVERIFY2(t.elapsed() < 5000, qPrintable(QString::number(t.elapsed())));
}

QTEST_GUILESS_MAIN(TestHtmlDom)
#include "tst_io_htmldom.moc"
