// HTML parsed into a tree of elements and text, QtCore only (docs/ATRAMENT.md "M5: Qt Quick out",
// step 1: the rich text conversions without QTextDocument). Part of the io module — see io/io.h.
//
// HTML comes from anywhere (imports, the Web Clipper, other apps' clipboards), so the parser
// never fails and never loads anything: a tokenizer after HTML's (tags with quoted, unquoted and
// bare attributes, comments, doctypes, CDATA, character references — HTML 4's named ones and
// numeric ones —, raw text in script / style / xmp / iframe / noembed / noframes / noscript, the
// title's and a textarea's text with references decoded) and a tree builder with HTML's implicit
// ends (a block start ends an open paragraph, a list item the previous item, a cell the previous
// cell, a row the previous row; void elements have no content; an end tag with no open element
// of its name is ignored, one with an open element closes everything above it). Linear time;
// elements nested deeper than `maxDepth` lose their tags (their content stays), so walking the
// tree recursively stays shallow.
#pragma once

#include <QList>
#include <QString>
#include <QStringView>

#include <optional>
#include <vector>

namespace brulion::io::html {

struct Attribute {
    QString name;  ///< lower case
    QString value; ///< character references decoded; "" for an attribute without a value
};

struct Node {
    enum class Kind : quint8 { Element, Text };
    Kind kind = Kind::Element;
    QString name;                ///< an element's tag name, lower case ("" for the root)
    QList<Attribute> attributes; ///< an element's, in order; the first of a name wins
    QString text;                ///< a text node's characters (references decoded)
    int parent = -1;
    QList<int> children;

    bool isElement(QStringView tag) const { return kind == Kind::Element && name == tag; }
    /// The value of attribute `name` (lower case), nullopt when it has none.
    std::optional<QString> attribute(QStringView attributeName) const;
};

class Document {
public:
    /// The tree of `html`; node 0 is the root (an element without a name) holding the top-level
    /// nodes.
    static Document parse(QStringView html, int maxDepth = 256);

    const Node &node(int index) const { return m_nodes[std::size_t(index)]; }
    int size() const { return int(m_nodes.size()); }
    /// The document's <title> (its text, whitespace collapsed), empty when none.
    QString title() const;
    /// The text of a node and everything under it, as written (no whitespace collapsed).
    QString textOf(int index) const;
    /// The first element named `tag` under `from` (pre-order), -1 when none.
    int find(QStringView tag, int from = 0) const;

private:
    std::vector<Node> m_nodes;
    friend class TreeBuilder;
};

/// Character references in `text` decoded: HTML 4's named ones (`&amp;`, `&oacute;`, `&nbsp;`…;
/// case-sensitive, the `;` needed), numeric ones (`&#261;`, `&#x105;`; zero, surrogates and code
/// points beyond U+10FFFF become U+FFFD); anything else stays as written.
QString decodeCharacterReferences(QStringView text);

/// Is `tag` (lower case) a void element (`br`, `img`, `hr`, `input`…: never has content)?
bool isVoidElement(QStringView tag);

} // namespace brulion::io::html
