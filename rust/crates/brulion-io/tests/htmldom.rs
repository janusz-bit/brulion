//! The io module's own HTML parser (`tst_io_htmldom.cpp`): character references, tags and
//! attributes as browsers read them, HTML's implicit ends, raw text, broken and hostile input
//! (unclosed and stray tags, `<` in text, deep nesting, huge attribute runs), Polish text
//! throughout.

use std::time::Instant;

use brulion_io::htmldom::{Document, NodeKind, decode_character_references};

// The tree as one line: elements as name(children…), text as "text" (texts next to each other are
// one, as in browsers) — what a test compares.
fn dump(doc: &Document, index: usize) -> String {
    let n = doc.node(index);
    if n.kind == NodeKind::Text {
        return format!("\"{}\"", n.text);
    }
    let parts: Vec<String> = n.children.iter().map(|&c| dump(doc, c)).collect();
    if index == 0 {
        return parts.join(" ");
    }
    format!("{}({})", n.name, parts.join(" "))
}

fn tree(html: &str) -> String {
    dump(&Document::parse(html, 256), 0)
}

#[test]
fn references() {
    let long_ok = format!("&#{}65;", "0".repeat(29));
    let long_bad = format!("&#{}65;", "0".repeat(30));
    let rows: Vec<(&str, String, String)> = vec![
        (
            "plain",
            "Zażółć gęślą jaźń".into(),
            "Zażółć gęślą jaźń".into(),
        ),
        (
            "basic",
            "a &amp; b &lt;c&gt; &quot;d&quot; &apos;e&apos;".into(),
            "a & b <c> \"d\" 'e'".into(),
        ),
        ("nbsp", "a&nbsp;b".into(), "a\u{a0}b".into()),
        (
            "named Polish",
            "&oacute; &Oacute; &eacute;".into(),
            "ó Ó é".into(),
        ),
        (
            "typography",
            "&ndash; &mdash; &hellip; &bdquo;x&rdquo; &euro; &copy;".into(),
            "– — … „x” € ©".into(),
        ),
        ("decimal", "&#261;&#322;".into(), "ął".into()),
        (
            "hex",
            "&#x105;&#X142;&#x1F600;".into(),
            "ął\u{1F600}".into(),
        ),
        (
            "no semicolon stays",
            "&amp b &#261 c".into(),
            "&amp b &#261 c".into(),
        ),
        (
            "unknown stays",
            "&zażółć; &foo;".into(),
            "&zażółć; &foo;".into(),
        ),
        ("case matters", "&AMP; &Amp;".into(), "&AMP; &Amp;".into()),
        ("zero", "a&#0;b".into(), "a\u{FFFD}b".into()),
        ("surrogate", "a&#xD800;b".into(), "a\u{FFFD}b".into()),
        (
            "too big",
            "a&#x110000;b&#99999999999;c".into(),
            "a\u{FFFD}b\u{FFFD}c".into(),
        ),
        ("lone amp", "a & b &".into(), "a & b &".into()),
        ("double", "&amp;amp;".into(), "&amp;".into()),
        (
            "hex letters' ends",
            "&#xff;&#XFF;&#xAa;&#xg;".into(),
            "ÿÿª&#xg;".into(),
        ),
        ("empty", "&; &#; &#x;".into(), "&; &#; &#x;".into()),
        // (A reference ends within 33 characters of its `&`: longer ones are text.)
        ("long, read", long_ok, "A".into()),
        ("too long, text", long_bad.clone(), long_bad),
    ];
    for (name, input, expected) in rows {
        assert_eq!(decode_character_references(&input), expected, "{name}");
    }
}

#[test]
fn tags() {
    let rows = [
        ("text", "Ala ma kota", "\"Ala ma kota\""),
        ("element", "<p>Zażółć</p>", "p(\"Zażółć\")"),
        ("upper case", "<P>a</P><B>b</b>", "p(\"a\") b(\"b\")"),
        (
            "nested",
            "<p>a <b>b <i>c</i></b> d</p>",
            "p(\"a \" b(\"b \" i(\"c\")) \" d\")",
        ),
        (
            "void",
            "a<br>b<hr>c<img src=x>d",
            "\"a\" br() \"b\" hr() \"c\" img() \"d\"",
        ),
        (
            "self-closing void",
            "a<br/>b<br />c",
            "\"a\" br() \"b\" br() \"c\"",
        ),
        (
            "self-closing non-void is a start",
            "<div/>a</div>",
            "div(\"a\")",
        ),
        ("comment", "a<!-- <b>x</b> -->b", "\"ab\""),
        ("doctype", "<!DOCTYPE html><p>a</p>", "p(\"a\")"),
        ("cdata", "<p><![CDATA[a<b>]]></p>", "p(\"a<b>\")"),
        ("cdata empty", "a<![CDATA[]]>b", "\"ab\""),
        ("cdata as written", "<![CDATA[&amp;]]>", "\"&amp;\""),
        ("cdata unclosed", "a<![CDATA[b", "\"ab\""),
        (
            "processing instruction",
            "<?xml version=\"1.0\"?><p>a</p>",
            "p(\"a\")",
        ),
        ("text references", "<p>&lt;b&gt; &amp;</p>", "p(\"<b> &\")"),
        ("whitespace kept", "<p> a \n b </p>", "p(\" a \n b \")"),
        (
            "namespaced",
            "<en-note><en-todo checked=\"true\"/>x</en-note>",
            "en-note(en-todo(\"x\"))",
        ),
    ];
    for (name, html, expected) in rows {
        assert_eq!(tree(html), expected, "{name}");
    }
}

#[test]
fn attributes() {
    let doc = Document::parse(
        "<a HREF=\"https://example.org/?a=1&amp;b=2\" title='Zażółć &quot;x&quot;' data-x=bare hidden \
         href=second class = \"a b\">x</a>",
        256,
    );
    let a = doc.find("a", 0).expect("an a");
    assert!(a > 0);
    let n = doc.node(a);
    assert_eq!(n.attribute("href"), Some("https://example.org/?a=1&b=2"));
    assert_eq!(n.attribute("title"), Some("Zażółć \"x\""));
    assert_eq!(n.attribute("data-x"), Some("bare"));
    assert_eq!(n.attribute("hidden"), Some(""));
    assert_eq!(n.attribute("class"), Some("a b"));
    assert_eq!(n.attribute("alt"), None);
    // A name inside another's quoted value is not an attribute.
    let img = Document::parse("<img alt=\"x src=evil\" src='good'>", 256);
    assert_eq!(
        img.node(img.find("img", 0).unwrap()).attribute("src"),
        Some("good")
    );
    // Quoted values next to each other.
    let packed = Document::parse("<a x=\"1\"y='2'z=3>t</a>", 256);
    let p = packed.node(packed.find("a", 0).unwrap());
    assert_eq!(p.attribute("x"), Some("1"));
    assert_eq!(p.attribute("y"), Some("2"));
    assert_eq!(p.attribute("z"), Some("3"));
    // A `>` inside a quoted value does not end the tag.
    let quoted = Document::parse("<a title=\"a > b\">x</a>", 256);
    assert_eq!(dump(&quoted, 0), "a(\"x\")");
    assert_eq!(
        quoted.node(quoted.find("a", 0).unwrap()).attribute("title"),
        Some("a > b")
    );
}

#[test]
fn implicit_ends() {
    let rows = [
        ("p by p", "<p>a<p>b", "p(\"a\") p(\"b\")"),
        ("p by div", "<p>a<div>b</div>", "p(\"a\") div(\"b\")"),
        ("p by list", "<p>a<ul><li>b</ul>", "p(\"a\") ul(li(\"b\"))"),
        ("p by heading", "<p>a<h2>b</h2>", "p(\"a\") h2(\"b\")"),
        (
            "p by table",
            "<p>a<table><tr><td>b</table>",
            "p(\"a\") table(tr(td(\"b\")))",
        ),
        (
            "p stays in inline",
            "<p>a<b>b</b>c",
            "p(\"a\" b(\"b\") \"c\")",
        ),
        ("li by li", "<ul><li>a<li>b</ul>", "ul(li(\"a\") li(\"b\"))"),
        (
            "nested lists",
            "<ul><li>a<ul><li>b<li>c</ul><li>d</ul>",
            "ul(li(\"a\" ul(li(\"b\") li(\"c\"))) li(\"d\"))",
        ),
        (
            "dt dd",
            "<dl><dt>a<dd>b<dt>c</dl>",
            "dl(dt(\"a\") dd(\"b\") dt(\"c\"))",
        ),
        (
            "cells and rows",
            "<table><tr><td>a<td>b<tr><th>c</table>",
            "table(tr(td(\"a\") td(\"b\")) tr(th(\"c\")))",
        ),
        (
            "tbody",
            "<table><tbody><tr><td>a</td></tr></tbody></table>",
            "table(tbody(tr(td(\"a\"))))",
        ),
        (
            "nested table",
            "<table><tr><td><table><tr><td>a</table><td>b</table>",
            "table(tr(td(table(tr(td(\"a\")))) td(\"b\")))",
        ),
        (
            "option",
            "<select><option>a<option>b</select>",
            "select(option(\"a\") option(\"b\"))",
        ),
        (
            "end closes inner",
            "<div><b>a</div>b",
            "div(b(\"a\")) \"b\"",
        ),
        (
            "sections",
            "<table><thead><tr><td>a<tbody><tr><td>b<tfoot><tr><td>c</table>",
            "table(thead(tr(td(\"a\"))) tbody(tr(td(\"b\"))) tfoot(tr(td(\"c\"))))",
        ),
        (
            "heading by heading",
            "<h1>a<h2>b</h2>",
            "h1(\"a\") h2(\"b\")",
        ),
        ("not a heading", "<h1>a<ht>b</ht>", "h1(\"a\" ht(\"b\"))"),
    ];
    for (name, html, expected) in rows {
        assert_eq!(tree(html), expected, "{name}");
    }
}

#[test]
fn raw_text() {
    // Script and style: their text is theirs, never tags.
    assert_eq!(
        tree("<p>a</p><script>if (a<b) document.write('<p>x</p>')</script><p>b</p>"),
        "p(\"a\") script(\"if (a<b) document.write('<p>x</p>')\") p(\"b\")"
    );
    assert_eq!(
        tree("<style>p{color:red}</STYLE>x"),
        "style(\"p{color:red}\") \"x\""
    );
    // Unclosed: to the end, as in browsers.
    assert_eq!(tree("a<script>b<p>c"), "\"a\" script(\"b<p>c\")");
    // Not ended by another raw element's end tag.
    assert_eq!(
        tree("<script>a</style>b</script>c"),
        "script(\"a</style>b\") \"c\""
    );
    // A script's references stay as written.
    assert_eq!(tree("<script>a &amp; b</script>"), "script(\"a &amp; b\")");
    // A textarea's and the title's text: references decoded, no tags.
    assert_eq!(
        tree("<textarea><b>a &amp; b</b></textarea>"),
        "textarea(\"<b>a & b</b>\")"
    );
}

#[test]
fn title_and_text() {
    let doc = Document::parse(
        "<html><head><title> Notatki\n  z <b>dnia</b> </title></head><body><p>Ala <b>ma</b> kota</p></body></html>",
        256,
    );
    assert_eq!(doc.title(), "Notatki z <b>dnia</b>");
    assert_eq!(doc.text_of(doc.find("body", 0).unwrap()), "Ala ma kota");
    assert_eq!(Document::parse("<p>x</p>", 256).title(), "");
}

#[test]
fn broken() {
    let rows = [
        ("lone <", "a < b <3 c", "\"a < b <3 c\""),
        ("< at the end", "a<", "\"a<\""),
        // (The end of the text inside a tag: the tag is dropped, as browsers drop it.)
        ("unclosed tag", "a<b", "\"a\""),
        ("unclosed attribute", "a<a href=\"x>b", "\"a\""),
        ("unclosed end tag", "a</b", "\"a\""),
        ("stray end", "a</b>c</p>d", "\"acd\""),
        ("unclosed element", "<b>a<i>b", "b(\"a\" i(\"b\"))"),
        (
            "misnested",
            "<b>a<i>b</b>c</i>d",
            "b(\"a\" i(\"b\")) \"cd\"",
        ),
        ("unclosed comment", "a<!-- b", "\"a\""),
        ("empty end", "a</>b", "\"ab\""),
        ("end with junk", "<p>a</p foo=bar>b", "p(\"a\") \"b\""),
        ("bogus", "a<!x>b", "\"ab\""),
        ("NUL", "a\u{0}b", "\"a\u{FFFD}b\""),
        ("</ at the end", "a</", "\"a</\""),
        ("bogus end", "a</ x>b", "\"ab\""),
        ("processing instruction unclosed", "a<?x", "\"a\""),
    ];
    for (name, html, expected) in rows {
        assert_eq!(tree(html), expected, "{name}");
    }
}

#[test]
fn deep_nesting() {
    // 100 000 nested elements: tags past the depth are dropped, the text stays, nothing overflows.
    let mut html = "<div><span>".repeat(100_000);
    html.push_str("żółw");
    let doc = Document::parse(&html, 64);
    assert_eq!(doc.text_of(0), "żółw");
    let mut depth = 0;
    let last = doc.size() - 1;
    if last > 0 && doc.node(last).kind == NodeKind::Text {
        let mut p = doc.node(last).parent;
        while let Some(parent) = p.filter(|&p| p > 0) {
            depth += 1;
            p = doc.node(parent).parent;
        }
    }
    assert!(depth <= 64, "{depth}");
}

#[test]
fn depth_limit() {
    // Elements up to the depth keep their tags; deeper ones lose them, their text staying — but a
    // raw text element's text goes with it (a script's never becomes text).
    let shallow = |html: &str| dump(&Document::parse(html, 2), 0);
    assert_eq!(shallow("<b><i><u>x</u></i></b>"), "b(i(\"x\"))");
    assert_eq!(shallow("<b><i>x</i></b>"), "b(i(\"x\"))");
    assert_eq!(
        shallow("<b><i><script>alert(1)</script>y</i></b>"),
        "b(i(\"y\"))"
    );
    assert_eq!(shallow("<b><br><i><br></i></b>"), "b(br() i())");
}

#[test]
fn linear_time() {
    // Many attributes, many unclosed elements, a long run of `<`: each parsed in linear time.
    let many = format!("<a {}>t</a>", "x=1 ".repeat(200_000));
    let unclosed = "<b>x".repeat(100_000);
    let lt = "<".repeat(500_000);
    let start = Instant::now();
    assert_eq!(Document::parse(&many, 256).text_of(0), "t");
    assert_eq!(Document::parse(&unclosed, 256).text_of(0).len(), 100_000);
    assert_eq!(Document::parse(&lt, 256).text_of(0).len(), 500_000);
    assert!(start.elapsed().as_millis() < 5000, "{:?}", start.elapsed());
}
