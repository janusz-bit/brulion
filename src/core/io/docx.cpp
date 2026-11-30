#include "io/docx_p.h"

#include "io/htmldom.h"

#include "io/messages_p.h"
#include "io/paperdoc_p.h"
#include "io/zip.h"

#include <algorithm>
#include <cmath>

namespace brulion::io::detail {

using namespace Qt::StringLiterals;

namespace {

constexpr qreal TwipsPerCssPixel = 15;  // 1440 per inch, 96 px per inch
constexpr qint64 EmuPerCssPixel = 9525; // 914400 per inch

constexpr int BulletNum = 1;
constexpr int UncheckedNum = 2;
constexpr int CheckedNum = 3;
constexpr int FirstOrderedNum = 4;

/// Text for XML: escaped, without the characters XML 1.0 forbids (control characters, lone
/// surrogates, U+FFFE / U+FFFF).
QString xmlText(QStringView text)
{
    QString out;
    out.reserve(text.size());
    for (qsizetype i = 0; i < text.size(); ++i) {
        const QChar c = text[i];
        if (c.isHighSurrogate() && i + 1 < text.size() && text[i + 1].isLowSurrogate()) {
            out += c;
            out += text[++i];
            continue;
        }
        if (c.isSurrogate() || c.unicode() == 0xFFFE || c.unicode() == 0xFFFF)
            continue;
        switch (c.unicode()) {
        case u'&': out += u"&amp;"; break;
        case u'<': out += u"&lt;"; break;
        case u'>': out += u"&gt;"; break;
        case u'"': out += u"&quot;"; break;
        default:
            if (c.unicode() < 0x20 && c != u'\t' && c != u'\n' && c != u'\r')
                break;
            out += c;
        }
    }
    return out;
}

QString num(qint64 value)
{
    return QString::number(value);
}

bool isExternalLink(const QString &href)
{
    return href.startsWith(u"http://", Qt::CaseInsensitive) || href.startsWith(u"https://", Qt::CaseInsensitive)
           || href.startsWith(u"mailto:", Qt::CaseInsensitive);
}

class Writer {
public:
    Writer(const PaperDocument &document, const DocxOptions &options, QStringList *warnings)
        : m_document(document), m_options(options), m_warnings(warnings)
    { }

    QByteArray run()
    {
        const QString body = TreeBody(*this).write(html::Document::parse(m_document.html()));
        const bool letter = m_options.paper == PaperSize::Letter; // else A4; the page's size in twips below
        const QString document =
                uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><w:body>)"_s
                + body + u"<w:sectPr><w:pgSz w:w=\""_s + num(letter ? 12240 : 11906) + u"\" w:h=\""_s
                + num(letter ? 15840 : 16838)
                + u"\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" "
                  u"w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"_s;

        QList<FileEntry> entries = {
                {u"[Content_Types].xml"_s, contentTypes().toUtf8()},
                {u"_rels/.rels"_s, packageRels().toUtf8()},
                {u"docProps/core.xml"_s, coreProperties().toUtf8()},
                {u"docProps/app.xml"_s, QByteArray(R"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Brulion</Application></Properties>)")},
                {u"word/document.xml"_s, document.toUtf8()},
                {u"word/styles.xml"_s, styles().toUtf8()},
                {u"word/numbering.xml"_s, numbering().toUtf8()},
                {u"word/settings.xml"_s, QByteArray(R"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:defaultTabStop w:val="720"/><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat></w:settings>)")},
                {u"word/_rels/document.xml.rels"_s, documentRels().toUtf8()},
        };
        entries.append(m_media);
        // Every entry deflated: LibreOffice refuses a package with stored entries that have data
        // descriptors (what the writer gives pictures it stores).
        return writeZip(entries, {.storeCompressedFormats = false, .modified = m_options.created});
    }

private:
    QString linkRelation(const QString &href)
    {
        if (const auto it = m_links.constFind(href); it != m_links.constEnd())
            return *it;
        const QString id = u"rId"_s + num(m_nextRelation++);
        m_relations += u"<Relationship Id=\""_s + id
                       + u"\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" "
                         u"Target=\""_s
                       + xmlText(href) + u"\" TargetMode=\"External\"/>"_s;
        m_links.insert(href, id);
        return id;
    }

    /// A picture of the document by its resource name, at `width` × `height` CSS px (0: its own).
    QString drawing(const QString &name, qreal width, qreal height)
    {
        const auto it = m_document.pictures().constFind(name);
        if (it == m_document.pictures().constEnd() || it->data.isEmpty())
            return {};
        QString relation = m_pictureRelations.value(name);
        if (relation.isEmpty()) {
            relation = u"rId"_s + num(m_nextRelation++);
            const QString file =
                    u"image"_s + num(m_media.size() + 1) + (it->format == u"jpeg" ? u".jpeg"_s : u".png"_s);
            m_media.append(FileEntry{u"word/media/"_s + file, it->data});
            m_relations += u"<Relationship Id=\""_s + relation
                           + u"\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" "
                             u"Target=\"media/"_s
                           + file + u"\"/>"_s;
            m_pictureRelations.insert(name, relation);
        }
        const QSizeF size = width > 0 && height > 0 ? QSizeF(width, height) : it->size;
        const QString cx = num(std::max<qint64>(1, std::llround(size.width() * EmuPerCssPixel)));
        const QString cy = num(std::max<qint64>(1, std::llround(size.height() * EmuPerCssPixel)));
        const QString id = num(++m_drawings);
        return u"<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\""_s + cx
               + u"\" cy=\""_s + cy + u"\"/><wp:docPr id=\""_s + id + u"\" name=\"Picture "_s + id + u"\" descr=\""_s
               + xmlText(it->alt)
               + u"\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>"
                 u"<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">"
                 u"<pic:pic><pic:nvPicPr><pic:cNvPr id=\""_s
               + id + u"\" name=\"Picture "_s + id
               + u"\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\""_s + relation
               + u"\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/>"
                 u"<a:ext cx=\""_s
               + cx + u"\" cy=\""_s + cy
               + u"\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>"
                 u"</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"_s;
    }

    // ---- Content: the paper document's HTML as Word paragraphs ---------------------------------
    //
    // PaperDocument::html() read with the own parser (io/htmldom.h; M5: no QTextDocument walked)
    // and the paper style sheet's rules (paperdoc.cpp's styleSheet()) applied here: paragraph
    // styles, numbering, run properties, pictures and tables as the export tests pin them.
    class TreeBody {
    public:
        explicit TreeBody(Writer &writer) : w(writer) { }

        QString write(const html::Document &doc)
        {
            m_doc = &doc;
            QString out;
            Context root;
            root.color = u"1f2430"_s;
            walkBlock(0, root, out);
            flush(out);
            return out;
        }

    private:
        // What the cascade gives an element (the paper style sheet, its own style, its tag).
        struct Context {
            QString color;      ///< hex, lower case ("" none)
            QString background; ///< an inline element's (char) background
            QString blockBackground;
            bool bold = false, italic = false, strike = false, underline = false, mono = false;
            bool sup = false, sub = false;
            double fontPt = 0; ///< 0: the default
            QString href;
            int heading = 0;
            int quote = 0;
            double leftMargin = 0; ///< CSS px, the blockquotes' around it
            QString align;
            bool pageBreak = false;
            bool code = false; ///< inside <pre>
        };
        struct Run {
            Context c;
            QString text;    ///< with \n for <br>
            QString picture; ///< a picture's name (text empty)
            qreal width = 0, height = 0;
        };
        struct List {
            bool ordered = false;
            int start = 1;
            int id = 0;
        };

        static QString lower(const QString &s) { return s.trimmed().toLower(); }

        /// The style sheet's and the element's own properties over `c`.
        void apply(const html::Node &n, Context &c, bool block) const
        {
            const QString &t = n.name;
            const QStringList classes = n.attribute(u"class").value_or(QString()).split(u' ', Qt::SkipEmptyParts);
            const auto has = [&](QStringView cls) { return classes.contains(cls); };
            // Tags.
            if (t == u"b" || t == u"strong" || t == u"th")
                c.bold = true;
            if (t == u"i" || t == u"em" || t == u"cite" || t == u"var" || t == u"dfn")
                c.italic = true;
            if (t == u"s" || t == u"strike" || t == u"del")
                c.strike = true;
            if (t == u"u" || t == u"ins")
                c.underline = true;
            if (t == u"code" || t == u"tt" || t == u"kbd" || t == u"samp" || t == u"pre")
                c.mono = true;
            if (t == u"sup")
                c.sup = true;
            if (t == u"sub")
                c.sub = true;
            if (t == u"a" && n.attribute(u"href")) {
                c.href = *n.attribute(u"href");
                c.color = u"2c6aa3"_s;
                c.underline = true;
            }
            if (t.size() == 2 && t[0] == u'h' && t[1] >= u'1' && t[1] <= u'6') {
                c.heading = t[1].unicode() - u'0';
                c.bold = true;
            }
            // The style sheet (classes, then tags).
            if (t == u"code")
                c.background = u"f3eee2"_s;
            if (t == u"pre") {
                c.fontPt = 9;
                c.blockBackground = u"f3eee2"_s;
                c.code = true;
            }
            if (t == u"blockquote") {
                c.color = u"535a6a"_s;
                c.leftMargin += 18;
                c.quote += 1;
            }
            if (t == u"th")
                c.blockBackground = u"f3eee2"_s;
            if (has(u"link"))
                c.color = u"2c6aa3"_s;
            if (has(u"missing"))
                c.color = u"7a5ea3"_s;
            if (has(u"callout"))
                c.blockBackground = u"f6f2e8"_s;
            if (has(u"callout-title") || has(u"embed-title"))
                c.bold = true;
            if (has(u"tags"))
                c.color = u"2c6aa3"_s;
            if (has(u"chip")) {
                c.color = u"535a6a"_s;
                c.fontPt = 9;
            }
            if (has(u"due"))
                c.color = u"2b5f8f"_s;
            if (has(u"scheduled"))
                c.color = u"6a4f93"_s;
            if (has(u"reminder"))
                c.color = u"7a4f00"_s;
            if (has(u"alarm")) {
                c.color = u"7a4f00"_s;
                c.bold = true;
            }
            if (has(u"recurrence"))
                c.color = u"2a6e44"_s;
            if (has(u"prop")) {
                c.color = u"535a6a"_s;
                c.fontPt = 9;
            }
            if (has(u"cancelled")) {
                c.color = u"535a6a"_s;
                c.strike = true;
            }
            if (has(u"done") || has(u"footnote"))
                c.color = u"535a6a"_s;
            if (has(u"embed-title"))
                c.color = u"535a6a"_s;
            if (has(u"picture") || (t == u"div" && has(u"math")))
                c.align = u"center"_s;
            if (t == u"h1" && has(u"title"))
                c.fontPt = 22;
            if (const auto a = n.attribute(u"align"))
                c.align = lower(*a);
            // Its own style attribute.
            if (const auto css = n.attribute(u"style")) {
                for (const QStringView decl : QStringView(*css).split(u';')) {
                    const qsizetype colon = decl.indexOf(u':');
                    if (colon < 0)
                        continue;
                    const QString prop = lower(decl.first(colon).toString());
                    const QString value = lower(decl.sliced(colon + 1).toString());
                    if (prop == u"color")
                        c.color = cssHex(value);
                    else if (prop == u"background-color" || prop == u"background")
                        (block ? c.blockBackground : c.background) = cssHex(value);
                    else if (prop == u"font-weight")
                        c.bold = value == u"bold" || value.toInt() >= 600;
                    else if (prop == u"font-style")
                        c.italic = value == u"italic";
                    else if (prop == u"text-decoration")
                        (value.contains(u"line-through") ? c.strike : c.underline) = !value.contains(u"none");
                    else if (prop == u"text-align")
                        c.align = value;
                    else if (prop == u"page-break-before")
                        c.pageBreak = value == u"always";
                }
            }
        }

        /// A CSS colour as hex (#rgb, #rrggbb, #rrggbbaa: over white), "" for anything else.
        static QString cssHex(const QString &value)
        {
            QString v = value;
            if (v.startsWith(u"rgb")) { // rgb(r,g,b) / rgba(r,g,b,a): over white
                const qsizetype open = v.indexOf(u'('), close = v.indexOf(u')');
                const QStringList parts = v.mid(open + 1, close - open - 1).split(u',');
                if (open < 0 || close < open || parts.size() < 3)
                    return {};
                // (Alpha as Qt's style sheets read it, in whole 1/255 steps: the same colour as before.)
                const double a =
                        parts.size() > 3 ? int(std::clamp(parts[3].trimmed().toDouble(), 0.0, 1.0) * 255) / 255.0 : 1.0;
                QString flat;
                for (int k = 0; k < 3; ++k)
                    flat += u"%1"_s.arg(qRound(255 - (255 - std::clamp(parts[k].trimmed().toInt(), 0, 255)) * a), 2, 16,
                                        u'0');
                return flat;
            }
            if (!v.startsWith(u'#'))
                return {};
            v.remove(0, 1);
            if (v.size() == 3)
                v = QString(v[0]) + v[0] + v[1] + v[1] + v[2] + v[2];
            if (v.size() != 6 && v.size() != 8)
                return {};
            if (v.size() == 8) {
                const double a = QStringView(v).sliced(6, 2).toInt(nullptr, 16) / 255.0;
                QString flat;
                for (int k = 0; k < 3; ++k) {
                    const int ch = QStringView(v).sliced(k * 2, 2).toInt(nullptr, 16);
                    flat += u"%1"_s.arg(qRound(255 - (255 - ch) * a), 2, 16, u'0');
                }
                return flat;
            }
            return v.toLower();
        }

        static bool isBlock(QStringView t)
        {
            static const QStringList blocks = {
                    u"p"_s,  u"div"_s, u"h1"_s,         u"h2"_s,   u"h3"_s,     u"h4"_s,     u"h5"_s,        u"h6"_s,
                    u"li"_s, u"pre"_s, u"blockquote"_s, u"ul"_s,   u"ol"_s,     u"table"_s,  u"hr"_s,        u"dl"_s,
                    u"dt"_s, u"dd"_s,  u"body"_s,       u"html"_s, u"center"_s, u"figure"_s, u"figcaption"_s};
            return blocks.contains(t);
        }

        // --- paragraphs

        void flush(QString &out)
        {
            if (!m_open)
                return;
            m_open = false;
            // A task: its checkbox (the item's first characters) as the item's marker.
            if (m_item.id != 0 && !m_runs.isEmpty() && m_runs.first().picture.isEmpty()) {
                QString &first = m_runs.first().text;
                const bool checked = first.startsWith(u"☑ ");
                if (checked || first.startsWith(u"☐ ")) {
                    first.remove(0, 2);
                    m_item.id = checked ? CheckedNum : UncheckedNum;
                }
            }
            writeParagraph(m_block, m_runs, out);
            m_runs.clear();
        }

        void start(const Context &c, QString &out)
        {
            flush(out);
            m_block = c;
            m_open = true;
        }

        void writeParagraph(const Context &c, const QList<Run> &runs, QString &out)
        {
            QString properties;
            QString style;
            if (c.heading >= 1 && c.heading <= 6)
                style = u"Heading"_s + num(c.heading);
            else if (c.code)
                style = u"SourceCode"_s;
            else if (c.quote > 0)
                style = u"Quote"_s;
            if (!style.isEmpty())
                properties += u"<w:pStyle w:val=\""_s + style + u"\"/>"_s;
            if (c.pageBreak)
                properties += u"<w:pageBreakBefore/>"_s;
            if (m_item.id != 0)
                properties += u"<w:numPr><w:ilvl w:val=\""_s + num(m_item.level) + u"\"/><w:numId w:val=\""_s
                              + num(m_item.id) + u"\"/></w:numPr>"_s;
            if (!c.blockBackground.isEmpty() && style.isEmpty())
                properties += u"<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\""_s + c.blockBackground.toUpper()
                              + u"\"/>"_s;
            const double maxMargin = w.m_document.textWidth() * PaperDocument::MaxIndentFraction;
            if (m_item.id == 0 && c.leftMargin > 0 && style != u"SourceCode")
                properties += u"<w:ind w:left=\""_s + num(qint64(std::min(c.leftMargin, maxMargin) * TwipsPerCssPixel))
                              + u"\"/>"_s;
            if (c.align == u"center")
                properties += u"<w:jc w:val=\"center\"/>"_s;
            else if (c.align == u"right")
                properties += u"<w:jc w:val=\"right\"/>"_s;
            out += u"<w:p>"_s;
            if (!properties.isEmpty())
                out += u"<w:pPr>"_s + properties + u"</w:pPr>"_s;
            for (const Run &r : runs)
                writeRun(r, c.heading > 0, out);
            out += u"</w:p>"_s;
            m_item = {};
        }

        QString runProperties(const Context &c, bool link, bool heading) const
        {
            QString out;
            if (link)
                out += u"<w:rStyle w:val=\"Hyperlink\"/>"_s;
            else if (c.mono)
                out += u"<w:rStyle w:val=\"VerbatimChar\"/>"_s;
            if (c.bold && !heading)
                out += u"<w:b/>"_s;
            if (c.italic)
                out += u"<w:i/>"_s;
            if (c.strike)
                out += u"<w:strike/>"_s;
            if (c.underline && !link)
                out += u"<w:u w:val=\"single\"/>"_s;
            if (!link && !c.color.isEmpty() && c.color != u"000000" && c.color != u"1f2430")
                out += u"<w:color w:val=\""_s + c.color.toUpper() + u"\"/>"_s;
            if (!heading && c.fontPt > 0 && c.fontPt < 10.5)
                out += u"<w:sz w:val=\""_s + num(qRound(c.fontPt * 2)) + u"\"/>"_s;
            if (!c.mono && !c.background.isEmpty())
                out += u"<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\""_s + c.background.toUpper() + u"\"/>"_s;
            if (c.sup)
                out += u"<w:vertAlign w:val=\"superscript\"/>"_s;
            else if (c.sub)
                out += u"<w:vertAlign w:val=\"subscript\"/>"_s;
            return out.isEmpty() ? QString() : u"<w:rPr>"_s + out + u"</w:rPr>"_s;
        }

        void writeRun(const Run &r, bool heading, QString &out)
        {
            if (!r.picture.isEmpty()) {
                out += w.drawing(r.picture, r.width, r.height);
                return;
            }
            const bool link = isExternalLink(r.c.href);
            const QString rPr = runProperties(r.c, link, heading);
            QString runs;
            QString pending;
            const auto flushText = [&] {
                if (!pending.isEmpty())
                    runs += u"<w:r>"_s + rPr + u"<w:t xml:space=\"preserve\">"_s + xmlText(pending) + u"</w:t></w:r>"_s;
                pending.clear();
            };
            for (const QChar ch : r.text) {
                if (ch == u'\n') {
                    flushText();
                    runs += u"<w:r>"_s + rPr + u"<w:br/></w:r>"_s;
                } else if (ch == u'\t') {
                    flushText();
                    runs += u"<w:r>"_s + rPr + u"<w:tab/></w:r>"_s;
                } else {
                    pending += ch;
                }
            }
            flushText();
            out += link ? u"<w:hyperlink r:id=\""_s + w.linkRelation(r.c.href) + u"\" w:history=\"1\">"_s + runs
                                   + u"</w:hyperlink>"_s
                        : runs;
        }

        void text(const QString &raw, const Context &c, QString &out)
        {
            QString t;
            if (c.code) {
                t = raw;
            } else {
                for (const QChar ch : raw) {
                    const bool space = ch == u' ' || ch == u'\t' || ch == u'\n' || ch == u'\r';
                    if (!space) {
                        t += ch;
                        continue;
                    }
                    if (!t.isEmpty() && t.back() == u' ')
                        continue;
                    if (t.isEmpty() && atStart())
                        continue;
                    t += u' ';
                }
            }
            if (t.isEmpty())
                return;
            if (!m_open)
                start(m_container, out);
            if (c.code) {
                // (<pre>: each line a paragraph of its own.)
                const QStringList lines = t.split(u'\n');
                for (qsizetype k = 0; k < lines.size(); ++k) {
                    if (k > 0) {
                        flush(out);
                        start(m_block, out);
                    }
                    append(lines[k], c);
                }
                return;
            }
            append(t, c);
        }

        bool atStart() const
        {
            for (auto it = m_runs.crbegin(); it != m_runs.crend(); ++it) {
                if (!it->picture.isEmpty())
                    return false;
                if (!it->text.isEmpty())
                    return it->text.back() == u' ' || it->text.back() == u'\n';
            }
            return true;
        }

        void append(const QString &t, const Context &c)
        {
            if (t.isEmpty())
                return;
            if (!m_runs.isEmpty() && m_runs.last().picture.isEmpty() && sameRun(m_runs.last().c, c))
                m_runs.last().text += t;
            else
                m_runs.append(Run{c, t, {}, 0, 0});
        }

        static bool sameRun(const Context &a, const Context &b)
        {
            return a.color == b.color && a.background == b.background && a.bold == b.bold && a.italic == b.italic
                   && a.strike == b.strike && a.underline == b.underline && a.mono == b.mono && a.sup == b.sup
                   && a.sub == b.sub && a.fontPt == b.fontPt && a.href == b.href;
        }

        // --- the walk

        void walkBlock(int index, const Context &outer, QString &out)
        {
            const html::Node &n = m_doc->node(index);
            for (const int ch : n.children)
                walk(ch, outer, out);
        }

        void walk(int index, Context c, QString &out)
        {
            const html::Node &n = m_doc->node(index);
            if (n.kind == html::Node::Kind::Text) {
                text(n.text, c, out);
                return;
            }
            const QString &t = n.name;
            if (t == u"script" || t == u"style" || t == u"head" || t == u"title")
                return;
            const bool block = isBlock(t);
            apply(n, c, block);
            if (t == u"br") {
                if (!m_open)
                    start(m_container, out);
                append(u"\n"_s, c);
                return;
            }
            if (t == u"img") {
                if (!m_open)
                    start(m_container, out);
                Run r{c, {}, n.attribute(u"src").value_or(QString()), 0, 0};
                r.width = n.attribute(u"width").value_or(QString()).toDouble();
                r.height = n.attribute(u"height").value_or(QString()).toDouble();
                m_runs.append(r);
                return;
            }
            if (t == u"hr") {
                flush(out);
                out += u"<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" "
                       u"w:color=\"BDB6A6\"/></w:pBdr></w:pPr></w:p>"_s;
                return;
            }
            if (t == u"table") {
                flush(out);
                table(index, c, out);
                return;
            }
            if (t == u"ul" || t == u"ol") {
                flush(out);
                List list;
                list.ordered = t == u"ol";
                list.start = std::max(1, n.attribute(u"start").value_or(u"1"_s).toInt());
                m_lists.push_back(list);
                for (const int ch : n.children)
                    walk(ch, c, out);
                m_lists.pop_back();
                flush(out);
                return;
            }
            if (!block) {
                for (const int ch : n.children)
                    walk(ch, c, out);
                return;
            }
            // A block of its own (li: an item of the innermost list).
            const Context saved = m_container;
            flush(out);
            m_container = c;
            if (t == u"li")
                startItem(c, out);
            for (const int ch : n.children)
                walk(ch, c, out);
            flush(out);
            m_container = saved;
        }

        void startItem(const Context &c, QString &out)
        {
            start(c, out);
            if (m_lists.empty())
                return;
            List &list = m_lists.back();
            const int level = std::clamp(int(m_lists.size()) - 1, 0, PaperDocument::MaxListIndent - 1);
            if (!list.ordered) {
                m_pendingItem = {BulletNum, level};
            } else {
                if (list.id == 0) {
                    list.id = FirstOrderedNum + int(w.m_ordered.size());
                    w.m_ordered.append({level, list.start});
                }
                m_pendingItem = {list.id, level};
            }
            m_item = m_pendingItem;
        }

        // --- tables

        void table(int index, const Context &c, QString &out)
        {
            std::vector<int> rows;
            int headerRows = 0;
            const html::Node &t = m_doc->node(index);
            for (const int ch : t.children) {
                const html::Node &part = m_doc->node(ch);
                if (part.isElement(u"tr"))
                    rows.push_back(ch);
                else if (part.isElement(u"thead") || part.isElement(u"tbody") || part.isElement(u"tfoot"))
                    for (const int r : part.children)
                        if (m_doc->node(r).isElement(u"tr")) {
                            rows.push_back(r);
                            if (part.isElement(u"thead"))
                                ++headerRows;
                        }
            }
            int columns = 0;
            for (const int r : rows) {
                int cols = 0;
                for (const int cell : m_doc->node(r).children)
                    if (m_doc->node(cell).isElement(u"td") || m_doc->node(cell).isElement(u"th"))
                        cols += std::max(1, m_doc->node(cell).attribute(u"colspan").value_or(u"1"_s).toInt());
                columns = std::max(columns, cols);
            }
            const int shown = std::min(columns, MaxDocxColumns);
            if (columns > MaxDocxColumns && w.m_warnings)
                w.m_warnings->append(IoMessages::tr("A table has more columns than Word allows: only its first %1 are "
                                                    "in the document.")
                                             .arg(MaxDocxColumns));
            if (shown <= 0 || rows.empty())
                return;
            const qint64 width = qint64(w.m_document.textWidth() * TwipsPerCssPixel);
            const qint64 columnWidth = std::max<qint64>(1, width / shown);
            const QString border = u"w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BDB6A6\""_s;
            out += u"<w:tbl><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/><w:tblBorders><w:top "_s + border
                   + u"/><w:left "_s + border + u"/><w:bottom "_s + border + u"/><w:right "_s + border
                   + u"/><w:insideH "_s + border + u"/><w:insideV "_s + border
                   + u"/></w:tblBorders><w:tblCellMar><w:left w:w=\"80\" w:type=\"dxa\"/><w:right w:w=\"80\" "
                     u"w:type=\"dxa\"/></w:tblCellMar><w:tblLook w:val=\"04A0\" w:firstRow=\"1\" w:lastRow=\"0\" "
                     u"w:firstColumn=\"0\" w:lastColumn=\"0\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>"_s;
            for (int k = 0; k < shown; ++k)
                out += u"<w:gridCol w:w=\""_s + num(columnWidth) + u"\"/>"_s;
            out += u"</w:tblGrid>"_s;
            QList<int> coveredBelow(shown, 0);
            for (std::size_t r = 0; r < rows.size(); ++r) {
                out += u"<w:tr>"_s;
                const bool header = int(r) < headerRows;
                if (header)
                    out += u"<w:trPr><w:tblHeader/></w:trPr>"_s;
                int col = 0;
                const auto cellXml = [&](int span, const QString &merge, const QString &content) {
                    QString properties = u"<w:tcW w:w=\""_s + num(columnWidth * span) + u"\" w:type=\"dxa\"/>"_s;
                    if (span > 1)
                        properties += u"<w:gridSpan w:val=\""_s + num(span) + u"\"/>"_s;
                    properties += merge;
                    if (header)
                        properties += u"<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3EEE2\"/>"_s;
                    out += u"<w:tc><w:tcPr>"_s + properties + u"</w:tcPr>"_s + content + u"</w:tc>"_s;
                };
                const auto covered = [&] {
                    while (col < shown && coveredBelow[col] > 0) {
                        --coveredBelow[col];
                        cellXml(1, u"<w:vMerge/>"_s, u"<w:p/>"_s);
                        ++col;
                    }
                };
                for (const int cellIndex : m_doc->node(rows[r]).children) {
                    const html::Node &cell = m_doc->node(cellIndex);
                    if (!cell.isElement(u"td") && !cell.isElement(u"th"))
                        continue;
                    covered();
                    if (col >= shown)
                        break;
                    const int span = std::clamp(cell.attribute(u"colspan").value_or(u"1"_s).toInt(), 1, shown - col);
                    const int rowspan = std::max(1, cell.attribute(u"rowspan").value_or(u"1"_s).toInt());
                    QString content;
                    TreeBody inner(w);
                    inner.m_doc = m_doc;
                    inner.m_lists = m_lists;
                    Context cc = c;
                    apply(cell, cc, true);
                    inner.m_container = cc;
                    for (const int k : cell.children)
                        inner.walk(k, cc, content);
                    inner.flush(content);
                    if (!content.endsWith(u"</w:p>"))
                        content += u"<w:p/>"_s;
                    cellXml(span, rowspan > 1 ? u"<w:vMerge w:val=\"restart\"/>"_s : QString(), content);
                    for (int k = 0; k < span; ++k)
                        coveredBelow[col + k] = rowspan - 1;
                    col += span;
                }
                covered();
                for (; col < shown; ++col)
                    cellXml(1, QString(), u"<w:p/>"_s);
                out += u"</w:tr>"_s;
            }
            out += u"</w:tbl>"_s;
        }

        struct Item {
            int id = 0;
            int level = 0;
        };

        Writer &w;
        const html::Document *m_doc = nullptr;
        bool m_open = false;
        Context m_block;
        Context m_container;
        QList<Run> m_runs;
        std::vector<List> m_lists;
        Item m_item;
        Item m_pendingItem;
    };

    // ---- Package parts -------------------------------------------------------------------------

    QString contentTypes() const
    {
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/><Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>)"_s;
    }

    QString packageRels() const
    {
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>)"_s;
    }

    QString documentRels() const
    {
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>)"_s
               + m_relations + u"</Relationships>"_s;
    }

    QString coreProperties() const
    {
        QString out = uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>)"_s
                      + xmlText(m_options.title) + u"</dc:title>"_s;
        if (m_options.created.isValid()) {
            const QString when = m_options.created.toUTC().toString(u"yyyy-MM-ddTHH:mm:ssZ"_s);
            out += u"<dcterms:created xsi:type=\"dcterms:W3CDTF\">"_s + when
                   + u"</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">"_s + when
                   + u"</dcterms:modified>"_s;
        }
        return out + u"</cp:coreProperties>"_s;
    }

    QString styles() const
    {
        QString headings;
        static constexpr int sizes[] = {36, 30, 26, 23, 21, 21};
        for (int level = 1; level <= 6; ++level) {
            headings += u"<w:style w:type=\"paragraph\" w:styleId=\"Heading"_s + num(level)
                        + u"\"><w:name w:val=\"heading "_s + num(level)
                        + u"\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/>"
                          u"<w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\""_s
                        + num(level <= 2 ? 280 : 200) + u"\" w:after=\"100\"/><w:outlineLvl w:val=\""_s + num(level - 1)
                        + u"\"/></w:pPr><w:rPr><w:b/><w:color w:val=\"1F2430\"/><w:sz w:val=\""_s
                        + num(sizes[level - 1]) + u"\"/></w:rPr></w:style>"_s;
        }
        return uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Calibri"/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="264" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="200"/></w:pPr><w:rPr><w:b/><w:sz w:val="44"/></w:rPr></w:style>)"_s
               + headings
               + uR"(<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val="single" w:sz="18" w:space="8" w:color="DDD6C6"/></w:pBdr><w:ind w:left="360"/></w:pPr><w:rPr><w:color w:val="535A6A"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="SourceCode"><w:name w:val="Source Code"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="F3EEE2"/><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="19"/></w:rPr></w:style><w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/><w:uiPriority w:val="1"/><w:semiHidden/></w:style><w:style w:type="character" w:styleId="VerbatimChar"><w:name w:val="Verbatim Char"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas" w:cs="Consolas"/><w:sz w:val="20"/><w:shd w:val="clear" w:color="auto" w:fill="F3EEE2"/></w:rPr></w:style><w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:color w:val="2C6AA3"/><w:u w:val="single"/></w:rPr></w:style><w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>)"_s;
    }

    /// Abstract numbering `id`: nine levels of `format` ("bullet", "decimal") whose text is
    /// `text(level)`, in font `font` (none: the paragraph's).
    static QString abstractNum(int id, QStringView format, QString (*text)(int), const QString &font = {})
    {
        QString runFont;
        if (!font.isEmpty())
            runFont = u"<w:rPr><w:rFonts w:ascii=\""_s + font + u"\" w:hAnsi=\""_s + font + u"\" w:cs=\""_s + font
                      + u"\"/></w:rPr>"_s;
        QString out = u"<w:abstractNum w:abstractNumId=\""_s + num(id)
                      + u"\"><w:multiLevelType w:val=\"hybridMultilevel\"/>"_s;
        for (int i = 0; i < 9; ++i) {
            out += u"<w:lvl w:ilvl=\""_s + num(i) + u"\"><w:start w:val=\"1\"/><w:numFmt w:val=\""_s + format
                   + u"\"/><w:lvlText w:val=\""_s + text(i) + u"\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\""_s
                   + num(720 * (i + 1)) + u"\" w:hanging=\"360\"/></w:pPr>"_s + runFont + u"</w:lvl>"_s;
        }
        return out + u"</w:abstractNum>"_s;
    }

    QString numbering() const
    {
        const QString symbols = u"Segoe UI Symbol"_s; // has the checkboxes
        QString out = uR"(<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">)"_s;
        out += abstractNum(0, u"bullet", [](int level) -> QString {
            static const QString bullets[] = {u"•"_s, u"◦"_s, u"▪"_s};
            return bullets[level % 3];
        });
        out += abstractNum(1, u"decimal", [](int level) -> QString { return u'%' + num(level + 1) + u'.'; });
        out += abstractNum(2, u"bullet", [](int) { return u"☐"_s; }, symbols);
        out += abstractNum(3, u"bullet", [](int) { return u"☑"_s; }, symbols);
        out += u"<w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>"
               u"<w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/></w:num>"
               u"<w:num w:numId=\"3\"><w:abstractNumId w:val=\"3\"/></w:num>"_s;
        for (qsizetype i = 0; i < m_ordered.size(); ++i) {
            out += u"<w:num w:numId=\""_s + num(FirstOrderedNum + i)
                   + u"\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\""_s + num(m_ordered[i].level)
                   + u"\"><w:startOverride w:val=\""_s + num(m_ordered[i].start) + u"\"/></w:lvlOverride></w:num>"_s;
        }
        return out + u"</w:numbering>"_s;
    }

    const PaperDocument &m_document;
    const DocxOptions &m_options;
    QStringList *m_warnings;
    QString m_relations;
    int m_nextRelation = 10;
    QHash<QString, QString> m_links;
    QHash<QString, QString> m_pictureRelations;
    QList<FileEntry> m_media;
    int m_drawings = 0;
    struct OrderedList {
        int level = 0;
        int start = 1;
    };
    QList<OrderedList> m_ordered; ///< the numbered lists: w:numId FirstOrderedNum + index
};

} // namespace

QByteArray writeDocx(const PaperDocument &document, const DocxOptions &options, QStringList *warnings)
{
    return Writer(document, options, warnings).run();
}

} // namespace brulion::io::detail
