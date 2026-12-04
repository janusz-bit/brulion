#!/usr/bin/env python3
"""Writes tests/qt_oracle_xml.txt.gz: inputs for the XML part of the drawing module, and what Qt's
QXmlStreamReader/QXmlStreamWriter made of them through the C++ (tests/oracle/xml.cpp).

    python3 -I tests/oracle/generate_xml.py <the built xml oracle>

Modes: `dark` (palette.cpp darkSvg on bytes), `tag` (svgwrite.cpp firstStartTag on a UTF-16
text), `scene` (svgWithScene: the start tag found on prefixes of the picture's head). Each line:
the mode, a tab, the input as hex, a tab, the SHA-256 of the answer (`xml.cpp` and
`tests/qt_oracle_xml.rs` share the format). The corpus is seeded (the same file every run): the
SVG fixtures of tests/data/drawing, documents with namespaces, style sheets, CDATA, comments,
processing instructions, entities and DTDs (internal subsets, entity and attribute declarations),
XML declarations (versions, encodings, standalone), BOMs and other encodings (Latin-1, UTF-16,
UTF-32, invalid UTF-8), and mutations of them all: truncations at every position of the short
ones, inserted, removed and replaced characters, broken entities, random bytes.

Left out on purpose: documents in an encoding only ICU knows (Qt reads them with ICU; the Rust
port reads those that are ASCII-compatible when the bytes are ASCII and refuses the rest, see
xml.rs) unless the bytes are ASCII and the encoding ASCII-compatible; lone surrogates in a start
tag (`StartTag` holds Rust strings).
"""
import glob
import gzip
import hashlib
import os
import random
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "qt_oracle_xml.txt.gz")
REPO = os.path.join(HERE, "..", "..", "..", "..", "..")
DATA = os.path.join(REPO, "tests", "data", "drawing")
rng = random.Random(20261205)

SVG_NS = 'xmlns="http://www.w3.org/2000/svg"'

DOCS = [
    # Brulion's own and Excalidraw-like pictures
    '<svg ' + SVG_NS + ' width="320" height="180" viewBox="0 0 320 180">\n<rect x="0" y="0" width="320" '
    'height="180" fill="#ffffff"/>\n<path d="M 1 2 L 3 4" stroke="#1f2430" fill="none" stroke-width="2"/>\n</svg>\n',
    '<?xml version="1.0" encoding="UTF-8"?>\n<svg ' + SVG_NS + ' version="1.1" viewBox="0 0 100 50" '
    'width="200" height="100"><!-- svg-source:excalidraw --><metadata><!-- payload-type:application/vnd.excalidraw+json -->'
    '<!-- payload-version:2 --><!-- payload-start -->eyJ2ZXJzaW9uIjoiMSJ9<!-- payload-end --></metadata>'
    '<defs><style class="style-fonts">\n      @font-face { font-family: Virgil; src: url(data:font/woff2;base64,AAAA); }\n    '
    '</style></defs><rect x="0" y="0" width="100" height="50" fill="#ffffff"></rect><g stroke-linecap="round">'
    '<path d="M10 10 C 20 20, 30 30, 40 40" stroke="#1e1e1e" stroke-width="1" fill="none"></path></g>'
    '<text x="5" y="5" font-family="Virgil, Segoe UI Emoji" font-size="20px" fill="#1e1e1e" text-anchor="start" '
    'style="white-space: pre;" direction="ltr" dominant-baseline="alphabetic">Zażółć gęślą jaźń</text></svg>',
    # Inkscape-like: namespaces, sodipodi, style attributes, CDATA style sheet
    '<?xml version="1.0" encoding="UTF-8" standalone="no"?>\n<!-- Created with Inkscape (http://www.inkscape.org/) -->\n'
    '<svg width="210mm" height="297mm" viewBox="0 0 210 297" version="1.1" id="svg5" '
    'inkscape:version="1.2 (dc2aedaf03, 2022-05-15)" sodipodi:docname="rysunek.svg" '
    'xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" '
    'xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" '
    'xmlns:xlink="http://www.w3.org/1999/xlink" ' + SVG_NS + ' xmlns:svg="http://www.w3.org/2000/svg">\n'
    '  <sodipodi:namedview id="namedview7" pagecolor="#ffffff" bordercolor="#666666" inkscape:pageopacity="0.0"/>\n'
    '  <defs id="defs2"><style type="text/css"><![CDATA[\n    .a { fill: #ff0000; stroke:#00F }\n    #b{color :  #abcdef80}\n  ]]></style>'
    '<linearGradient id="g"><stop offset="0" style="stop-color:#ffffff;stop-opacity:1"/><stop offset="1" stop-color="#000"/></linearGradient></defs>\n'
    '  <g inkscape:label="Warstwa 1" inkscape:groupmode="layer" id="layer1">\n'
    '    <rect style="fill:#d40000;fill-opacity:1;stroke:#000000;stroke-width:0.26" id="rect1" width="50" height="40" x="10" y="20"/>\n'
    '    <use xlink:href="#rect1" x="5"/>\n'
    '    <text xml:space="preserve" style="font-size:10px;line-height:1.25;color:#123;background-color:#fff">Ł<tspan fill="#0f0">ó</tspan>dź</text>\n'
    '  </g>\n</svg>\n',
    # DTDs, entities, attribute defaults
    '<?xml version="1.0" standalone="no"?>\n<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" '
    '"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">\n<svg ' + SVG_NS + ' width="10" height="10"><rect fill="#fff" width="1" height="1"/>&nbsp;</svg>',
    '<!DOCTYPE svg [\n  <!ENTITY ns_svg "http://www.w3.org/2000/svg">\n  <!ENTITY kolor "#ff8800">\n'
    '  <!ENTITY tekst "Żółw &amp; <b>ryba</b>">\n  <!ATTLIST svg width CDATA "100" height CDATA #IMPLIED>\n'
    '  <!ATTLIST rect fill CDATA "#00ff00" id ID #IMPLIED kind (a|b|c) "a">\n]>\n'
    '<svg xmlns="&ns_svg;" height="50"><rect id="  r1  " fill="&kolor;"/><rect fill="#fff" kind="  b "/><g>&tekst;</g></svg>',
    '<!DOCTYPE svg [<!ENTITY % p "x"><!ENTITY e "a&#10;b"><!ENTITY self "&self;"><!ELEMENT svg ANY>'
    '<!NOTATION gif SYSTEM "image/gif"><!ENTITY pic SYSTEM "p.gif" NDATA gif>]><svg width="&e;">&e;</svg>',
    '<!DOCTYPE svg SYSTEM "svg.dtd"><svg>&unknown;<a b="&x;"/></svg>',
    '<!DOCTYPE svg [<!ATTLIST svg xmlns CDATA "http://www.w3.org/2000/svg" xmlns:xl CDATA "http://www.w3.org/1999/xlink">]>'
    '<svg xl:href="#a" width="5"/>',
    # processing instructions, comments, whitespace around the root
    '<?xml-stylesheet type="text/css" href="style.css"?>\n<!-- komentarz -->\n<svg><?pi data ?><?empty?></svg>\n<!-- po -->\n',
    '\n\n  <svg width="1" height="2"\n\tstyle="fill: #fff ; stroke:#000">\r\n<a>\r</a></svg>',
    '<svg xmlns:a="urn:a" xmlns:b="urn:a" a:x="1" b:x="2"/>',
    '<svg a:x="1"/>',
    '<svg xmlns:a="urn:a" a:x="1" x="2" width="0" height="-1px"/>',
    '<svg width="1" width="2"/>',
    '<svg x="a<b"/>',
    '<svg x=\'single "q"\' y="&lt;&gt;&amp;&quot;&apos;&#9;&#xA;&#13;&#x1F600;"/>',
    '<svg><![CDATA[<not>&tag;]]]]><![CDATA[>]]></svg>',
    '<svg>a]]>b</svg>',
    '<svg>tekst &#x105;&#261; <!-- c - c --> <?p?></svg>',
    '<svg><!-- a -- b --></svg>',
    '<svg><style>@media (prefers-color-scheme: dark){.a{fill:#fff}}</style><x:style xmlns:x="urn:x">color:#000</x:style></svg>',
    '<svg style="color:#ABC;-color:#abc;xcolor:#abc;stop-color :#123456 ;fill:#12345;stroke:#123456789;flood-color:#1234g"/>',
    '<svg fill=" #fff " stroke="#FFFFFF80" color="red" stop-color="#1234" lighting-color="#12" flood-color="#123"/>',
    '<?xml version="1.1"?><svg/>',
    '<?xml version="1.0" encoding="utf8"?><svg/>',
    '<?xml version="1.0" encoding="x-bogus"?><svg/>',
    '<?xml version="1.0" encoding="windows-1252"?><svg fill="#fff"/>',
    '<?xml version="1.0" encoding="US-ASCII"?>\n<svg><a>&#261;</a></svg>',
    '<?xml version="1.0" encoding="x-us"?><svg/>',
    '<?xml version="1.0" encoding="ISO-8859-2" standalone="yes"?><svg/>',
    '<?xml version="1.0" encoding="iso-8859-002"?><svg/>',
    '<?xml version="1.0" encoding="latin9"?><svg/>',
    '<?xml version="1.0" encoding="Shift_JIS"?><svg/>',
    '<?xml version="1.0" encoding="x-windows-1252"?><svg/>',
    '<?xml version="1.0" encoding="UTF_8"?><svg/>',
    '<?xml version="1.0" encoding="utf-16le"?><svg/>',
    '<?xml version="1.0" encoding="1bad"?><svg/>',
    '<?xml version="1.0" standalone="maybe"?><svg/>',
    '<?xml version="1.0" standalone="yes" encoding="UTF-8"?><svg/>',
    '<?xml version="1.0" foo="bar"?><svg/>',
    '<?xml version = \'1.0\'  ?><svg/>',
    '<?xml?><svg/>',
    '<?XML version="1.0"?><svg/>',
    '<svg/><?xml version="1.0"?>',
    '<svg/><svg/>',
    '<svg/>trailing',
    '<svg></svg >  ',
    '<svg></g>',
    '<svg:svg xmlns:svg="http://www.w3.org/2000/svg"><svg:rect/></svg:svg>',
    '<svg xmlns:xml="http://www.w3.org/XML/1998/namespace"/>',
    '<svg xmlns:a=""/>',
    '<svg xmlns:xmlns="urn:x"/>',
    '<svg xmlns="http://www.w3.org/2000/xmlns/"/>',
    '<1svg/>',
    '<svg a:b:c="1"/>',
    '<a:/>',
    '<svg x="1"y="2"/>',
    '<svg\u00a0x="1"/>',
    '<żółw kąt="1"/>',
    '<svg>\u0001</svg>',
    '<svg>\ufffe</svg>',
    '<svg x="\ufffe"/>',
    '<svg>&#0;</svg>',
    '<svg>&#xD800;</svg>',
    '<svg>&#x0x41;&#65a;&#x;&#X41;</svg>',
    '<svg>&#4294967361;</svg>',
    '<svg>&lt</svg>',
    '<svg>&amp;amp;</svg>',
    '<!DOCTYPE svg><!DOCTYPE svg><svg/>',
    '<svg/><!DOCTYPE svg>',
    '<!DOCTYPE svg PUBLIC "bad{id}" "x"><svg/>',
    '<!DOCTYPE svg [<!ENTITY e "<a>">]><svg>&e;</svg>',
    '<!DOCTYPE svg [<!ENTITY e "<a/>">]><svg>&e;&e;</svg>',
    '<!DOCTYPE svg [<!ENTITY e "x:y">]><svg x="&e;"/>',
    '<!DOCTYPE svg [<!ENTITY e "&f;"><!ENTITY f "&e;">]><svg>&e;</svg>',
    '<!DOCTYPE svg [<!ENTITY a "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">'
    '<!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">]><svg>&c;</svg>',
    '<!DOCTYPE svg [<!ENTITY % pe "<!ENTITY x \'y\'>"> %pe;]><svg>&x;</svg>',
    '<!DOCTYPE svg [<!ATTLIST svg a NMTOKEN #FIXED "q" b ENTITY #REQUIRED>]><svg a=" q  r "/>',
    '<!DOCTYPE svg [<!ELEMENT svg (#PCDATA|g)*><!ELEMENT g EMPTY>]><svg/>',
    '<svg>\r\n\r</svg>\r',
    '\ufeff<svg/>',
    '<svg>' + 'x' * 600 + '</svg>',
    '<svg ' + 'a' * 5000 + '="1"/>',
    '<svg><a><b><c><d/></c></b></a></svg>',
    '<?pi?><svg/>',
    '<?xml-foo?><svg/>',
    '<?xmlfoo bar?><svg/>',
    '<!--x--><svg/>',
    '<!---><svg/>',
    '<svg><![CDATA[]]></svg>',
    '<svg><!--\u00e9--></svg>',
]

ALPHABET = [
    "<", ">", "&", ";", '"', "'", "=", "/", "?", "!", "-", ":", " ", "\n", "\r", "\t", "]", "[", "#", "%",
    "x", "a", "svg", "\x00", "\x01", "\ufffe", "\uffff", "ą", "\U0001F600", "&amp;", "&lt;", "&#x41;", "&#65;",
    "&#0;", "&foo;", "<!--", "-->", "<![CDATA[", "]]>", "<?", "?>", 'xmlns:a="u"', "a:b", "<a>", "</a>", "<b/>",
    "<svg>", "</svg>", 'width="0"', "<!DOCTYPE svg>", '<?xml version="1.0"?>', "\ufeff", "\u00a0", "\u0085",
]


TEXTS = ["Zażółć gęślą jaźń", "a &amp; b", "&lt;tag&gt;", "x > y", "\"q\" 'a'", "&#x105;&#261;", "&#9;&#10;&#13;",
         "\t\n\r\n\r", "  ", "]]", "]", "\U0001F600", "\u00a0\u2028", "&quot;&apos;", "a\r\nb", "&#x1F600;",
         "&#xFFFD;", "\ufffd", "%", "#fff", "fill:#123456;stroke:#abc", "color: #FFF", "-->"]
CSS = [".a{fill:#fff}", "#id{color:#000}", "rect { stroke : #12345678 ; fill:#abc }", "@media (prefers-color-scheme: dark){.k{fill:#caced8}}",
       "x{stop-color:#00ff00;flood-color:#f00;lighting-color:#0000ff}", "a{background-color:#fff;border-color:#000}",
       "t{fill:#ggg;color:#1234567;stroke:#12}", "q{fill:#abc!important}", "/* fill:#fff */", "b{fill:\n#fff}"]
ATTRS = ["fill", "stroke", "color", "stop-color", "flood-color", "lighting-color", "style", "id", "class", "d", "x",
         "xlink:href", "xml:space", "data-x", "fill-opacity", "transform", "width", "height", "a:fill"]
VALUES = ["#fff", "#FFFFFF", " #abc ", "#12345678", "#1234", "red", "none", "url(#g)", "fill:#fff;stroke:#000",
          "color:#123", "a\tb\nc\rd", "&#9;&#10;&#13;", "x &amp; y &lt; z &gt; w", "'", "&quot;", "Łódź",
          "\u0085", "  spaced   out  ", "", "&#x26;#38;", "1 2 3"]


def rand_text():
    return "".join(rng.choice(TEXTS) for _ in range(rng.randrange(1, 4)))


def rand_attrs(declared):
    names = rng.sample(ATTRS, rng.randrange(0, 5))
    out = ""
    for n in names:
        v = rng.choice(VALUES)
        if declared and rng.randrange(6) == 0:
            v = "&" + rng.choice(declared) + ";"
        q = rng.choice(['"', "'"])
        v = v.replace(q, "&quot;" if q == '"' else "&apos;")
        out += rng.choice([" ", "\n  ", "\t"]) + n + rng.choice(["=", " = "]) + q + v + q
    return out


def rand_element(depth, declared):
    name = rng.choice(["g", "rect", "path", "text", "style", "tspan", "svg:style", "a", "defs", "x:y"])
    attrs = rand_attrs(declared)
    if rng.randrange(3) == 0 or depth > 3:
        return "<" + name + attrs + rng.choice(["/>", " />", "></" + name + ">"])
    children = []
    for _ in range(rng.randrange(0, 4)):
        k = rng.randrange(8)
        if name.endswith("style") and k < 4:
            css = rng.choice(CSS)
            children.append(rng.choice([css.replace("&", "&amp;").replace("<", "&lt;"), "<![CDATA[" + css + "]]>"]))
        elif k == 0:
            children.append(rand_text())
        elif k == 1:
            children.append("<![CDATA[" + rng.choice(["", "a]]b", "<x>&y;", "]]]", "> ]", rand_text()]) + "]]>")
        elif k == 2:
            children.append("<!--" + rng.choice(["", " c ", "a-b", "Ż", "<x>"]) + "-->")
        elif k == 3:
            children.append("<?" + rng.choice(["pi", "x-y", "a.b"]) + rng.choice(["", " ", " data", "  d?d "]) + "?>")
        elif k == 4 and declared:
            children.append("&" + rng.choice(declared) + ";")
        else:
            children.append(rand_element(depth + 1, declared))
    return "<" + name + attrs + ">" + "".join(children) + "</" + name + ">"


def rand_document():
    out = ""
    if rng.randrange(2):
        out += '<?xml version="1.0"' + rng.choice(["", ' encoding="UTF-8"', ' encoding="utf-8" standalone="no"',
                                                    ' standalone="yes"']) + rng.choice(["?>", " ?>"])
    out += rng.choice(["", "\n", "\r\n", "<!-- c -->\n", "<?pi x?>"])
    declared = []
    k = rng.randrange(4)
    if k == 1:
        out += '<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">\n'
        declared = ["undeclared", "nbsp"]
    elif k == 2:
        declared = ["e1", "e2", "amp"]
        out += ('<!DOCTYPE svg [\n<!ENTITY e1 "' + rng.choice(["#ff0000", "tekst ąę", "&#x41;", "a&amp;b", "<g/>"]) +
                '">\n<!ENTITY e2 \'x\'>\n<!ATTLIST rect fill CDATA "#00f" kind NMTOKEN " a ">\n]>\n')
    out += "<svg" + rng.choice(["", ' xmlns="http://www.w3.org/2000/svg"']) + \
        rng.choice(["", ' xmlns:xlink="http://www.w3.org/1999/xlink"']) + \
        ' xmlns:svg="http://www.w3.org/2000/svg" xmlns:x="urn:x" xmlns:a="urn:a"' + rand_attrs(declared) + ">"
    for _ in range(rng.randrange(0, 5)):
        out += rng.choice([rand_element(1, declared), rand_text(), "\n  "])
    out += "</svg>" + rng.choice(["", "\n", "\n<!-- end -->\n", "  \r\n"])
    return out


def utf16(text):
    return text.encode("utf-16-le", "surrogatepass")


def mutate(text, edits):
    for _ in range(edits):
        kind = rng.randrange(4)
        at = rng.randrange(len(text) + 1)
        if kind == 0:
            text = text[:at] + rng.choice(ALPHABET) + text[at:]
        elif kind == 1 and text:
            end = min(len(text), at + rng.randrange(1, 6))
            text = text[:at] + text[end:]
        elif kind == 2 and text:
            end = min(len(text), at + 1)
            text = text[:at] + rng.choice(ALPHABET) + text[end:]
        else:
            text = text[:at] + chr(rng.randrange(0x20, 0x250)) + text[at:]
    return text


def mutate_bytes(data, edits):
    data = bytearray(data)
    for _ in range(edits):
        at = rng.randrange(len(data) + 1)
        kind = rng.randrange(3)
        if kind == 0:
            data[at:at] = bytes([rng.randrange(256)])
        elif kind == 1 and data:
            del data[at:at + rng.randrange(1, 4)]
        elif data:
            data[min(at, len(data) - 1)] = rng.randrange(256)
    return bytes(data)


def encodings(text):
    """The text in other encodings, declared or detected."""
    body = text
    if body.startswith("<?xml"):
        body = body[body.index("?>") + 2:]
    out = []
    latin = '<?xml version="1.0" encoding="ISO-8859-1"?>' + body
    out.append(latin.encode("latin-1", "replace"))
    out.append(('<?xml version="1.0" encoding="latin1"?>' + body).encode("latin-1", "replace"))
    out.append(('<?xml version="1.0" encoding="ISO_8859_1"?>' + body).encode("latin-1", "replace"))
    out.append(b"\xef\xbb\xbf" + text.encode("utf-8", "surrogatepass"))
    out.append(b"\xef\xbb\xbf" + latin.encode("latin-1", "replace"))
    out.append(b"\xff\xfe" + utf16(text))
    out.append(utf16(text))
    out.append(b"\xfe\xff" + text.encode("utf-16-be", "surrogatepass"))
    out.append(text.encode("utf-16-be", "surrogatepass"))
    out.append(b"\xff\xfe\x00\x00" + text.encode("utf-32-le", "surrogatepass"))
    out.append(text.encode("utf-32-be", "surrogatepass"))
    out.append(('<?xml version="1.0" encoding="UTF-16"?>' + body).encode("utf-8", "surrogatepass"))
    out.append(b"\xff\xfe" + utf16('<?xml version="1.0" encoding="UTF-16"?>' + body))
    out.append(('<?xml version="1.0" encoding="UTF-32"?>' + body).encode("utf-8", "surrogatepass"))
    out.append(text.encode("utf-8", "surrogatepass") + b"\xc5")
    out.append(text.encode("utf-8", "surrogatepass") + b"\xe2\x82")
    out.append(text.encode("utf-8", "surrogatepass").replace(b"svg", b"s\xffg", 1))
    out.append(text.encode("utf-8", "surrogatepass").replace(b">", b">\xed\xa0\x80", 1))
    out.append(('<?xml version="1.0" encoding="latin1"?>' + body).encode("utf-8", "surrogatepass"))
    return out


def qt_name_match(a, b):
    """QStringConverter's nameMatch: letter case aside, '-' and '_' skipped."""
    strip = lambda s: s.replace("-", "").replace("_", "").lower()
    return strip(a) == strip(b)


QT_ENCODINGS = ["UTF-8", "UTF-16", "UTF-16LE", "UTF-16BE", "UTF-32", "UTF-32LE", "UTF-32BE", "ISO-8859-1",
                "Locale", "latin1"]
NO_ENCODINGS = ["x-bogus", "bogus", "zz"]  # names ICU does not know either


def icu_strip(name):
    out, after = [], False
    for i, ch in enumerate(name):
        if not (ch.isascii() and ch.isalnum()):
            after = False
            continue
        if ch == "0":
            nxt = name[i + 1] if i + 1 < len(name) else ""
            if not after and nxt.isascii() and nxt.isdigit():
                continue
        elif ch.isdigit():
            after = True
        else:
            after = False
        out.append(ch.lower())
    return "".join(out)


def icu_ascii_names():
    text = open(os.path.join(HERE, "..", "..", "src", "xml", "grammar.rs")).read()
    block = text[text.index("ICU_ASCII_NAMES"):]
    return set(re.findall(r'"([a-z0-9]+)"', block[:block.index("];")]))


ICU_ASCII = icu_ascii_names()


def readable(data):
    """A document whose encoding declaration Qt and the Rust port read alike."""
    m = re.search(rb"""encoding\s*=\s*["']([^"']*)["']""", data[:400])
    if not m:
        return True
    name = m.group(1).decode("latin-1")
    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9._-]*", name):
        return True  # no EncName: an error before any decoder
    if any(qt_name_match(e, name) for e in QT_ENCODINGS) or name in NO_ENCODINGS:
        return True
    icu = icu_strip(name) in ICU_ASCII or (name.startswith("x-") and icu_strip(name[2:]) in ICU_ASCII)
    return icu and all(b < 0x80 for b in data)


def corpus():
    items = []
    fixtures = sorted(glob.glob(os.path.join(DATA, "*.svg")))
    pictures = [open(p, "rb").read() for p in fixtures]
    docs = list(DOCS)
    for p in pictures:
        docs.append(p.decode("utf-8", "replace"))
    for p in pictures:
        items.append(("dark", p))
        items.append(("scene", p))
        items.append(("tag", utf16(p.decode("utf-8", "replace"))))
        for at in sorted(rng.sample(range(len(p)), 12)):
            items.append(("scene", p[:at]))
            items.append(("dark", p[:at]))
        for _ in range(6):
            items.append(("dark", mutate(p.decode("utf-8"), rng.randrange(1, 4)).encode("utf-8", "surrogatepass")))
            items.append(("scene", mutate(p.decode("utf-8"), rng.randrange(1, 4)).encode("utf-8", "surrogatepass")))
            items.append(("dark", mutate_bytes(p, rng.randrange(1, 3))))
    for d in DOCS:
        b = d.encode("utf-8", "surrogatepass")
        items.append(("dark", b))
        items.append(("tag", utf16(d)))
        items.append(("scene", b))
        for e in encodings(d):
            items.append(("dark", e))
        if len(d) <= 400:
            for at in range(len(d) + 1):
                items.append(("tag", utf16(d[:at])))
            for at in range(len(b) + 1):
                items.append(("dark", b[:at]))
        for _ in range(12):
            m = mutate(d, rng.randrange(1, 4))
            items.append(("tag", utf16(m)))
            items.append(("dark", m.encode("utf-8", "surrogatepass")))
            items.append(("scene", m.encode("utf-8", "surrogatepass")))
        for _ in range(4):
            items.append(("dark", mutate_bytes(b, rng.randrange(1, 3))))
    # The heads svgWithScene reads: tags of every shape, cut at every position.
    heads = [
        '<svg ' + SVG_NS + ' width="10" height="20">',
        '<?xml version="1.0"?>\n<!-- c --><svg\n  width="1&amp;2"\r\n  height=\'3\'>',
        '<!DOCTYPE svg [<!ENTITY w "10">]><svg width="&w;" height="5">',
        '<svg xmlns:x="urn:x" x:a="&#x3E;" b="&gt;">',
        '<svg/><svg>',
    ]
    for h in heads:
        for at in range(len(h) + 1):
            items.append(("tag", utf16(h[:at])))
            items.append(("scene", (h[:at] + "<rect/></svg>").encode()))
            items.append(("scene", h[:at].encode()))
    # Lone surrogates (only a UTF-16 text has them).
    for text in ['<svg>\ud800</svg>', '<svg><!--\udc00--></svg>', '\ud800<svg/>',
                 '\ufffe<svg/>', '\ufeff\ufeff<svg/>', '<svg>\ud83d\ude00</svg>']:
        items.append(("tag", utf16(text)))
    # Random well-formed documents, and cuts of them.
    for _ in range(1500):
        d = rand_document()
        items.append(("dark", d.encode("utf-8")))
        if rng.randrange(3) == 0:
            items.append(("tag", utf16(d)))
            items.append(("scene", d.encode("utf-8")))
        if rng.randrange(4) == 0:
            items.append(("dark", d.encode("utf-8")[:rng.randrange(len(d))]))
            items.append(("dark", mutate(d, 1).encode("utf-8", "surrogatepass")))
    # Random texts out of the alphabet.
    for _ in range(1500):
        text = "".join(rng.choice(ALPHABET) for _ in range(rng.randrange(1, 14)))
        if rng.randrange(2):
            text = "<svg>" + text + "</svg>"
        items.append(("tag", utf16(text)))
        items.append(("dark", text.encode("utf-8", "surrogatepass")))
    for _ in range(300):
        items.append(("dark", bytes(rng.randrange(256) for _ in range(rng.randrange(0, 24)))))
    seen = set()
    unique = []
    for mode, data in items:
        if mode == "dark" and not readable(data):
            continue
        if (mode, data) not in seen:
            seen.add((mode, data))
            unique.append((mode, data))
    return unique


def main():
    oracle = sys.argv[1]
    items = corpus()
    data = "".join(mode + " " + d.hex() + "\n" for mode, d in items).encode()
    lines = subprocess.run([oracle], input=data, capture_output=True, check=True).stdout.decode().splitlines()
    assert len(lines) == len(items)
    with open(OUT, "wb") as raw_file, gzip.GzipFile(fileobj=raw_file, mode="wb", mtime=0) as f:
        for (mode, d), answer in zip(items, lines):
            raw = bytes.fromhex(answer)
            f.write((mode + "\t" + d.hex() + "\t" + hashlib.sha256(raw).hexdigest() + "\n").encode())
    print(len(items), "inputs")


if __name__ == "__main__":
    main()
