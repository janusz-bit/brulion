#include "io/htmldom.h"

#include <QHash>

#include <algorithm>
#include <array>
#include <iterator>

using namespace Qt::StringLiterals;

namespace brulion::io::html {

namespace {

struct NamedReference {
    QStringView name;
    char32_t code;
};
// HTML 4's named character references (and XHTML's &apos;), sorted by name.
constexpr NamedReference kNamed[] = {
        {u"AElig", 0xC6},     {u"Aacute", 0xC1},   {u"Acirc", 0xC2},    {u"Agrave", 0xC0},   {u"Alpha", 0x391},
        {u"Aring", 0xC5},     {u"Atilde", 0xC3},   {u"Auml", 0xC4},     {u"Beta", 0x392},    {u"Ccedil", 0xC7},
        {u"Chi", 0x3A7},      {u"Dagger", 0x2021}, {u"Delta", 0x394},   {u"ETH", 0xD0},      {u"Eacute", 0xC9},
        {u"Ecirc", 0xCA},     {u"Egrave", 0xC8},   {u"Epsilon", 0x395}, {u"Eta", 0x397},     {u"Euml", 0xCB},
        {u"Gamma", 0x393},    {u"Iacute", 0xCD},   {u"Icirc", 0xCE},    {u"Igrave", 0xCC},   {u"Iota", 0x399},
        {u"Iuml", 0xCF},      {u"Kappa", 0x39A},   {u"Lambda", 0x39B},  {u"Mu", 0x39C},      {u"Ntilde", 0xD1},
        {u"Nu", 0x39D},       {u"OElig", 0x152},   {u"Oacute", 0xD3},   {u"Ocirc", 0xD4},    {u"Ograve", 0xD2},
        {u"Omega", 0x3A9},    {u"Omicron", 0x39F}, {u"Oslash", 0xD8},   {u"Otilde", 0xD5},   {u"Ouml", 0xD6},
        {u"Phi", 0x3A6},      {u"Pi", 0x3A0},      {u"Prime", 0x2033},  {u"Psi", 0x3A8},     {u"Rho", 0x3A1},
        {u"Scaron", 0x160},   {u"Sigma", 0x3A3},   {u"THORN", 0xDE},    {u"Tau", 0x3A4},     {u"Theta", 0x398},
        {u"Uacute", 0xDA},    {u"Ucirc", 0xDB},    {u"Ugrave", 0xD9},   {u"Upsilon", 0x3A5}, {u"Uuml", 0xDC},
        {u"Xi", 0x39E},       {u"Yacute", 0xDD},   {u"Yuml", 0x178},    {u"Zeta", 0x396},    {u"aacute", 0xE1},
        {u"acirc", 0xE2},     {u"acute", 0xB4},    {u"aelig", 0xE6},    {u"agrave", 0xE0},   {u"alefsym", 0x2135},
        {u"alpha", 0x3B1},    {u"amp", 0x26},      {u"and", 0x2227},    {u"ang", 0x2220},    {u"apos", 0x27},
        {u"aring", 0xE5},     {u"asymp", 0x2248},  {u"atilde", 0xE3},   {u"auml", 0xE4},     {u"bdquo", 0x201E},
        {u"beta", 0x3B2},     {u"brvbar", 0xA6},   {u"bull", 0x2022},   {u"cap", 0x2229},    {u"ccedil", 0xE7},
        {u"cedil", 0xB8},     {u"cent", 0xA2},     {u"chi", 0x3C7},     {u"circ", 0x2C6},    {u"clubs", 0x2663},
        {u"cong", 0x2245},    {u"copy", 0xA9},     {u"crarr", 0x21B5},  {u"cup", 0x222A},    {u"curren", 0xA4},
        {u"dArr", 0x21D3},    {u"dagger", 0x2020}, {u"darr", 0x2193},   {u"deg", 0xB0},      {u"delta", 0x3B4},
        {u"diams", 0x2666},   {u"divide", 0xF7},   {u"eacute", 0xE9},   {u"ecirc", 0xEA},    {u"egrave", 0xE8},
        {u"empty", 0x2205},   {u"emsp", 0x2003},   {u"ensp", 0x2002},   {u"epsilon", 0x3B5}, {u"equiv", 0x2261},
        {u"eta", 0x3B7},      {u"eth", 0xF0},      {u"euml", 0xEB},     {u"euro", 0x20AC},   {u"exist", 0x2203},
        {u"fnof", 0x192},     {u"forall", 0x2200}, {u"frac12", 0xBD},   {u"frac14", 0xBC},   {u"frac34", 0xBE},
        {u"frasl", 0x2044},   {u"gamma", 0x3B3},   {u"ge", 0x2265},     {u"gt", 0x3E},       {u"hArr", 0x21D4},
        {u"harr", 0x2194},    {u"hearts", 0x2665}, {u"hellip", 0x2026}, {u"iacute", 0xED},   {u"icirc", 0xEE},
        {u"iexcl", 0xA1},     {u"igrave", 0xEC},   {u"image", 0x2111},  {u"infin", 0x221E},  {u"int", 0x222B},
        {u"iota", 0x3B9},     {u"iquest", 0xBF},   {u"isin", 0x2208},   {u"iuml", 0xEF},     {u"kappa", 0x3BA},
        {u"lArr", 0x21D0},    {u"lambda", 0x3BB},  {u"lang", 0x2329},   {u"laquo", 0xAB},    {u"larr", 0x2190},
        {u"lceil", 0x2308},   {u"ldquo", 0x201C},  {u"le", 0x2264},     {u"lfloor", 0x230A}, {u"lowast", 0x2217},
        {u"loz", 0x25CA},     {u"lrm", 0x200E},    {u"lsaquo", 0x2039}, {u"lsquo", 0x2018},  {u"lt", 0x3C},
        {u"macr", 0xAF},      {u"mdash", 0x2014},  {u"micro", 0xB5},    {u"middot", 0xB7},   {u"minus", 0x2212},
        {u"mu", 0x3BC},       {u"nabla", 0x2207},  {u"nbsp", 0xA0},     {u"ndash", 0x2013},  {u"ne", 0x2260},
        {u"ni", 0x220B},      {u"not", 0xAC},      {u"notin", 0x2209},  {u"nsub", 0x2284},   {u"ntilde", 0xF1},
        {u"nu", 0x3BD},       {u"oacute", 0xF3},   {u"ocirc", 0xF4},    {u"oelig", 0x153},   {u"ograve", 0xF2},
        {u"oline", 0x203E},   {u"omega", 0x3C9},   {u"omicron", 0x3BF}, {u"oplus", 0x2295},  {u"or", 0x2228},
        {u"ordf", 0xAA},      {u"ordm", 0xBA},     {u"oslash", 0xF8},   {u"otilde", 0xF5},   {u"otimes", 0x2297},
        {u"ouml", 0xF6},      {u"para", 0xB6},     {u"part", 0x2202},   {u"permil", 0x2030}, {u"perp", 0x22A5},
        {u"phi", 0x3C6},      {u"pi", 0x3C0},      {u"piv", 0x3D6},     {u"plusmn", 0xB1},   {u"pound", 0xA3},
        {u"prime", 0x2032},   {u"prod", 0x220F},   {u"prop", 0x221D},   {u"psi", 0x3C8},     {u"quot", 0x22},
        {u"rArr", 0x21D2},    {u"radic", 0x221A},  {u"rang", 0x232A},   {u"raquo", 0xBB},    {u"rarr", 0x2192},
        {u"rceil", 0x2309},   {u"rdquo", 0x201D},  {u"real", 0x211C},   {u"reg", 0xAE},      {u"rfloor", 0x230B},
        {u"rho", 0x3C1},      {u"rlm", 0x200F},    {u"rsaquo", 0x203A}, {u"rsquo", 0x2019},  {u"sbquo", 0x201A},
        {u"scaron", 0x161},   {u"sdot", 0x22C5},   {u"sect", 0xA7},     {u"shy", 0xAD},      {u"sigma", 0x3C3},
        {u"sigmaf", 0x3C2},   {u"sim", 0x223C},    {u"spades", 0x2660}, {u"sub", 0x2282},    {u"sube", 0x2286},
        {u"sum", 0x2211},     {u"sup", 0x2283},    {u"sup1", 0xB9},     {u"sup2", 0xB2},     {u"sup3", 0xB3},
        {u"supe", 0x2287},    {u"szlig", 0xDF},    {u"tau", 0x3C4},     {u"there4", 0x2234}, {u"theta", 0x3B8},
        {u"thetasym", 0x3D1}, {u"thinsp", 0x2009}, {u"thorn", 0xFE},    {u"tilde", 0x2DC},   {u"times", 0xD7},
        {u"trade", 0x2122},   {u"uArr", 0x21D1},   {u"uacute", 0xFA},   {u"uarr", 0x2191},   {u"ucirc", 0xFB},
        {u"ugrave", 0xF9},    {u"uml", 0xA8},      {u"upsih", 0x3D2},   {u"upsilon", 0x3C5}, {u"uuml", 0xFC},
        {u"weierp", 0x2118},  {u"xi", 0x3BE},      {u"yacute", 0xFD},   {u"yen", 0xA5},      {u"yuml", 0xFF},
        {u"zeta", 0x3B6},     {u"zwj", 0x200D},    {u"zwnj", 0x200C},
};

const QChar kReplacement(0xFFFD);

void appendCodePoint(QString &out, char32_t c)
{
    if (c == 0 || c > 0x10FFFF || (c >= 0xD800 && c <= 0xDFFF))
        out += kReplacement;
    else
        out += QStringView(QChar::fromUcs4(c));
}

/// A numeric reference's code point (`#261`, `#x105`), U+FFFD when out of range; nullopt when it is
/// no number.
std::optional<char32_t> numericReference(QStringView body)
{
    const bool hex = body.size() > 1 && (body[1] == u'x' || body[1] == u'X');
    const QStringView digits = body.sliced(hex ? 2 : 1);
    if (digits.isEmpty())
        return std::nullopt;
    quint64 value = 0;
    for (const QChar c : digits) {
        const char16_t u = c.unicode();
        int d = -1;
        if (u >= u'0' && u <= u'9')
            d = u - u'0';
        else if (hex && u >= u'a' && u <= u'f')
            d = u - u'a' + 10;
        else if (hex && u >= u'A' && u <= u'F')
            d = u - u'A' + 10;
        if (d < 0)
            return std::nullopt;
        value = std::min<quint64>(value * (hex ? 16 : 10) + quint64(d), 0x110000);
    }
    return char32_t(value);
}

} // namespace

QString decodeCharacterReferences(QStringView text)
{
    if (!text.contains(u'&'))
        return text.toString();
    QString out;
    out.reserve(text.size());
    qsizetype i = 0;
    while (i < text.size()) {
        const QChar c = text[i];
        if (c != u'&') {
            out += c;
            ++i;
            continue;
        }
        // (A reference ends at its `;`, within 32 characters.)
        const qsizetype semi = text.sliced(i + 1, std::min<qsizetype>(33, text.size() - i - 1)).indexOf(u';');
        if (semi > 0) {
            const QStringView body = text.sliced(i + 1, semi);
            if (body[0] == u'#') {
                if (const auto code = numericReference(body)) {
                    appendCodePoint(out, *code);
                    i += semi + 2;
                    continue;
                }
            } else {
                const auto it = std::lower_bound(std::begin(kNamed), std::end(kNamed), body,
                                                 [](const NamedReference &r, QStringView n) { return r.name < n; });
                if (it != std::end(kNamed) && it->name == body) {
                    appendCodePoint(out, it->code);
                    i += semi + 2;
                    continue;
                }
            }
        }
        out += c;
        ++i;
    }
    return out;
}

bool isVoidElement(QStringView tag)
{
    static constexpr QStringView kVoid[] = {u"area",  u"base",  u"basefont", u"bgsound", u"br",    u"col",    u"embed",
                                            u"frame", u"hr",    u"image",    u"img",     u"input", u"keygen", u"link",
                                            u"meta",  u"param", u"source",   u"track",   u"wbr"};
    return std::find(std::begin(kVoid), std::end(kVoid), tag) != std::end(kVoid);
}

std::optional<QString> Node::attribute(QStringView attributeName) const
{
    for (const Attribute &a : attributes)
        if (a.name == attributeName)
            return a.value;
    return std::nullopt;
}

// --- the tree builder ----------------------------------------------------------------------------------

namespace {

bool isOneOf(QStringView tag, std::initializer_list<QStringView> tags)
{
    return std::find(tags.begin(), tags.end(), tag) != tags.end();
}

// Elements whose start ends an open paragraph (HTML's "closes a p element").
bool closesParagraph(QStringView tag)
{
    return isOneOf(tag,
                   {u"address", u"article", u"aside",    u"blockquote", u"center", u"details", u"dialog", u"dir",
                    u"div",     u"dl",      u"fieldset", u"figcaption", u"figure", u"footer",  u"form",   u"h1",
                    u"h2",      u"h3",      u"h4",       u"h5",         u"h6",     u"header",  u"hgroup", u"hr",
                    u"li",      u"listing", u"main",     u"menu",       u"nav",    u"ol",      u"p",      u"plaintext",
                    u"pre",     u"search",  u"section",  u"summary",    u"table",  u"ul",      u"dd",     u"dt"});
}

// Raw text: no tags inside, up to the element's own end tag (`escapable`: references decoded).
bool isRawText(QStringView tag, bool *escapable)
{
    *escapable = tag == u"title" || tag == u"textarea";
    return *escapable || isOneOf(tag, {u"script", u"style", u"xmp", u"iframe", u"noembed", u"noframes", u"noscript"});
}

bool isNameStart(QChar c)
{
    return (c >= u'a' && c <= u'z') || (c >= u'A' && c <= u'Z');
}

bool isSpace(QChar c)
{
    return c == u' ' || c == u'\t' || c == u'\n' || c == u'\r' || c == u'\f';
}

} // namespace

class TreeBuilder {
public:
    TreeBuilder(QStringView html, int maxDepth) : m_html(html), m_maxDepth(std::max(1, maxDepth))
    {
        m_doc.m_nodes.push_back(Node{});
        m_open.push_back({0, 0, QString()});
    }

    Document run()
    {
        qsizetype textStart = 0;
        qsizetype i = 0;
        while (i < m_html.size()) {
            const qsizetype lt = m_html.indexOf(u'<', i);
            if (lt < 0)
                break;
            // (The text before it first; a `<` that starts no markup stays in the text.)
            text(m_html.sliced(textStart, lt - textStart));
            textStart = lt;
            const qsizetype next = markup(lt);
            if (next < 0) {
                i = lt + 1;
                continue;
            }
            i = textStart = next;
        }
        text(m_html.sliced(textStart));
        return std::move(m_doc);
    }

private:
    struct Open {
        int node;      ///< -1: a start tag past the depth (no node of its own)
        int container; ///< where what follows goes: its node, or its parent's container
        QString name;
    };

    int current() const { return m_open.back().container; }

    void push(int node, const QString &name)
    {
        m_open.push_back({node, node >= 0 ? node : current(), name});
        ++m_openCount[name];
    }
    void popTo(std::size_t size)
    {
        while (m_open.size() > size) {
            --m_openCount[m_open.back().name];
            m_open.pop_back();
        }
    }
    bool isOpen(QStringView name) const { return m_openCount.value(name.toString()) > 0; }

    int depth() const { return int(m_open.size()) - 1; }

    int add(Node n)
    {
        n.parent = current();
        const int index = int(m_doc.m_nodes.size());
        m_doc.m_nodes[std::size_t(n.parent)].children.append(index);
        m_doc.m_nodes.push_back(std::move(n));
        return index;
    }

    void text(QStringView raw, bool decode = true)
    {
        if (raw.isEmpty())
            return;
        QString t = decode ? decodeCharacterReferences(raw) : raw.toString();
        t.replace(QChar(0), kReplacement);
        // (Next to a text node: one text.)
        Node &parent = m_doc.m_nodes[std::size_t(current())];
        if (!parent.children.isEmpty()) {
            Node &last = m_doc.m_nodes[std::size_t(parent.children.constLast())];
            if (last.kind == Node::Kind::Text) {
                last.text += t;
                return;
            }
        }
        Node n;
        n.kind = Node::Kind::Text;
        n.text = std::move(t);
        add(std::move(n));
    }

    /// The markup at `lt` read; the index after it, -1 when it is no markup (a `<` of the text).
    qsizetype markup(qsizetype lt)
    {
        const qsizetype n = m_html.size();
        if (lt + 1 >= n)
            return -1;
        const QChar c = m_html[lt + 1];
        if (c == u'!') {
            if (m_html.sliced(lt).startsWith(u"<!--")) {
                const qsizetype end = m_html.indexOf(u"-->", lt + 4);
                return end < 0 ? n : end + 3;
            }
            if (m_html.sliced(lt).startsWith(u"<![CDATA[")) {
                const qsizetype end = m_html.indexOf(u"]]>", lt + 9);
                const qsizetype stop = end < 0 ? n : end;
                text(m_html.sliced(lt + 9, stop - lt - 9), false);
                return end < 0 ? n : end + 3;
            }
            const qsizetype end = findChar(u'>', lt + 2); // (a doctype, a bogus comment)
            return end < 0 ? n : end + 1;
        }
        if (c == u'?') {
            const qsizetype end = findChar(u'>', lt + 2);
            return end < 0 ? n : end + 1;
        }
        if (c == u'/') {
            if (lt + 2 < n && m_html[lt + 2] == u'>')
                return lt + 3; // (`</>`: nothing)
            if (lt + 2 >= n || !isNameStart(m_html[lt + 2]))
                return lt + 2 < n ? bogusEnd(lt) : -1;
            return endTag(lt);
        }
        if (!isNameStart(c))
            return -1;
        return startTag(lt);
    }

    qsizetype bogusEnd(qsizetype lt)
    {
        const qsizetype end = findChar(u'>', lt + 2);
        return end < 0 ? m_html.size() : end + 1;
    }

    QString tagName(qsizetype &i) const
    {
        const qsizetype start = i;
        while (i < m_html.size() && !isSpace(m_html[i]) && m_html[i] != u'/' && m_html[i] != u'>')
            ++i;
        return m_html.sliced(start, i - start).toString().toLower();
    }

    qsizetype endTag(qsizetype lt)
    {
        qsizetype i = lt + 2;
        const QString name = tagName(i);
        const qsizetype end = findChar(u'>', i);
        if (end < 0)
            return m_html.size(); // (as a start tag's)
        close(name);
        return end + 1;
    }

    /// Reads the attributes from `i` up to the tag's `>`; the index after it, -1 when the tag never
    /// ends (an unclosed quote or no `>`).
    qsizetype attributes(qsizetype i, QList<Attribute> &out, bool &selfClosing)
    {
        const qsizetype n = m_html.size();
        while (true) {
            while (i < n && (isSpace(m_html[i]) || m_html[i] == u'/')) {
                selfClosing = m_html[i] == u'/';
                ++i;
            }
            if (i >= n)
                return -1;
            if (m_html[i] == u'>')
                return i + 1;
            selfClosing = false;
            const qsizetype nameStart = i;
            while (i < n && !isSpace(m_html[i]) && m_html[i] != u'/' && m_html[i] != u'>' && m_html[i] != u'=')
                ++i;
            const QString name = m_html.sliced(nameStart, i - nameStart).toString().toLower();
            while (i < n && isSpace(m_html[i]))
                ++i;
            QString value;
            if (i < n && m_html[i] == u'=') {
                ++i;
                while (i < n && isSpace(m_html[i]))
                    ++i;
                if (i < n && (m_html[i] == u'"' || m_html[i] == u'\'')) {
                    const qsizetype close = findChar(m_html[i], i + 1);
                    if (close < 0)
                        return -1;
                    value = decodeCharacterReferences(m_html.sliced(i + 1, close - i - 1));
                    i = close + 1;
                } else {
                    const qsizetype start = i;
                    while (i < n && !isSpace(m_html[i]) && m_html[i] != u'>')
                        ++i;
                    value = decodeCharacterReferences(m_html.sliced(start, i - start));
                }
            }
            if (!name.isEmpty()
                && std::none_of(out.begin(), out.end(), [&](const Attribute &a) { return a.name == name; }))
                out.append(Attribute{name, value});
        }
    }

    qsizetype startTag(qsizetype lt)
    {
        qsizetype i = lt + 1;
        Node element;
        element.name = tagName(i);
        bool selfClosing = false;
        const qsizetype after = attributes(i, element.attributes, selfClosing);
        if (after < 0)
            return m_html.size(); // (the end inside a tag: the tag is no more, as in browsers)
        const QString name = element.name;
        implicitEnds(name);
        if (isVoidElement(name)) {
            if (depth() < m_maxDepth)
                add(std::move(element));
            return after;
        }
        bool escapable = false;
        if (isRawText(name, &escapable)) {
            // Up to the element's own end tag (case-insensitive), or the end of the text.
            const QString endTag = u"</"_s + name;
            qsizetype end = after;
            while (true) {
                end = m_html.indexOf(endTag, end, Qt::CaseInsensitive);
                if (end < 0)
                    break;
                const qsizetype k = end + endTag.size();
                if (k >= m_html.size() || isSpace(m_html[k]) || m_html[k] == u'>' || m_html[k] == u'/')
                    break;
                end = k;
            }
            const qsizetype stop = end < 0 ? m_html.size() : end;
            const int node = depth() < m_maxDepth ? add(std::move(element)) : -1;
            push(node, name);
            text(m_html.sliced(after, stop - after), escapable);
            popTo(m_open.size() - 1);
            if (end < 0)
                return m_html.size();
            const qsizetype close = findChar(u'>', end);
            return close < 0 ? m_html.size() : close + 1;
        }
        const int node = depth() < m_maxDepth ? add(std::move(element)) : -1;
        push(node, name);
        return after;
    }

    /// HTML's implicit ends before a start tag named `name`.
    void implicitEnds(const QString &name)
    {
        if (closesParagraph(name))
            closeIfInScope(u"p", {u"button", u"table", u"td", u"th"});
        if (name == u"li")
            closeIfInScope(u"li", {u"ul", u"ol", u"menu", u"dir", u"table"});
        if (name == u"dt" || name == u"dd") {
            closeIfInScope(u"dt", {u"dl", u"table"});
            closeIfInScope(u"dd", {u"dl", u"table"});
        }
        if (name == u"tr" || name == u"tbody" || name == u"thead" || name == u"tfoot") {
            closeIfInScope(u"td", {u"table"});
            closeIfInScope(u"th", {u"table"});
            closeIfInScope(u"tr", {u"table"});
        }
        if (name == u"tbody" || name == u"thead" || name == u"tfoot") {
            closeIfInScope(u"tbody", {u"table"});
            closeIfInScope(u"thead", {u"table"});
            closeIfInScope(u"tfoot", {u"table"});
        }
        if (name == u"td" || name == u"th") {
            closeIfInScope(u"td", {u"tr", u"table"});
            closeIfInScope(u"th", {u"tr", u"table"});
        }
        if (name == u"option")
            closeIfInScope(u"option", {u"select", u"datalist"});
        if (name.size() == 2 && name[0] == u'h' && name[1] >= u'1' && name[1] <= u'6')
            for (const QStringView h : {u"h1", u"h2", u"h3", u"h4", u"h5", u"h6"})
                if (m_open.size() > 1 && m_open.back().name == h)
                    popTo(m_open.size() - 1);
    }

    /// Closes the open element `name` (and everything above it) when it is open below the
    /// nearest of `boundaries`.
    void closeIfInScope(QStringView name, std::initializer_list<QStringView> boundaries)
    {
        if (!isOpen(name))
            return; // (deep documents: no walk down a stack it is not in)
        for (std::size_t k = m_open.size(); k-- > 1;) {
            const QString &open = m_open[k].name;
            if (open == name) {
                popTo(k);
                return;
            }
            if (std::find(boundaries.begin(), boundaries.end(), open) != boundaries.end())
                return;
        }
    }

    /// An end tag: closes the innermost open element of that name and all above it; nothing when
    /// none is open.
    void close(const QString &name)
    {
        if (!isOpen(name))
            return;
        for (std::size_t k = m_open.size(); k-- > 1;)
            if (m_open[k].name == name) {
                popTo(k);
                return;
            }
    }

    /// `m_html.indexOf(c, from)`, remembering where a character is no more (unclosed quotes and
    /// tags in their thousands: no rescan of the rest for each).
    qsizetype findChar(QChar c, qsizetype from)
    {
        const auto known = m_noneFrom.constFind(c.unicode());
        if (known != m_noneFrom.cend() && from >= *known)
            return -1;
        const qsizetype at = m_html.indexOf(c, from);
        if (at < 0)
            m_noneFrom[c.unicode()] = known == m_noneFrom.cend() ? from : std::min(*known, from);
        return at;
    }

    QStringView m_html;
    QHash<char16_t, qsizetype> m_noneFrom; ///< see findChar()
    int m_maxDepth;
    Document m_doc;
    std::vector<Open> m_open;
    QHash<QString, int> m_openCount; ///< open elements by name (a scope check without a walk)
};

Document Document::parse(QStringView html, int maxDepth)
{
    return TreeBuilder(html, maxDepth).run();
}

QString Document::title() const
{
    const int t = find(u"title");
    if (t < 0)
        return {};
    return textOf(t).simplified();
}

QString Document::textOf(int index) const
{
    QString out;
    std::vector<int> stack{index};
    while (!stack.empty()) {
        const Node &n = node(stack.back());
        stack.pop_back();
        if (n.kind == Node::Kind::Text) {
            out += n.text;
            continue;
        }
        for (auto it = n.children.crbegin(); it != n.children.crend(); ++it)
            stack.push_back(*it);
    }
    return out;
}

int Document::find(QStringView tag, int from) const
{
    std::vector<int> stack{from};
    while (!stack.empty()) {
        const int i = stack.back();
        stack.pop_back();
        const Node &n = node(i);
        if (i != from && n.isElement(tag))
            return i;
        for (auto it = n.children.crbegin(); it != n.children.crend(); ++it)
            stack.push_back(*it);
    }
    return -1;
}

} // namespace brulion::io::html
