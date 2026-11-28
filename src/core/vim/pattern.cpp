#include "vim/pattern.h"

#include <QChar>
#include <QHash>

#include <memory>

using namespace Qt::StringLiterals;

namespace brulion::vim {

bool isWordCharacter(char32_t c)
{
    return c == u'_' || QChar::isLetterOrNumber(c) || QChar::isMark(c) || c > 0xFFFF || QChar::isSurrogate(c);
}

namespace {

constexpr int Slots = 22; // \0–\9, a start and an end each; \zs and \ze
constexpr int ZsSlot = 20;
constexpr int ZeSlot = 21;
using Saves = std::array<int, Slots>;

/// The character at `i` of `s` (a surrogate pair as one) and how many code units it takes.
char32_t charAt(const QString &s, int i, int *width)
{
    const QChar c = s.at(i);
    if (c.isHighSurrogate() && i + 1 < s.size() && s.at(i + 1).isLowSurrogate()) {
        *width = 2;
        return QChar::surrogateToUcs4(c, s.at(i + 1));
    }
    *width = 1;
    return c.unicode();
}

struct NamedRange {
    char name;
    char32_t first, last;
};
/// Vim's ASCII classes as ranges (\s and \w apart).
constexpr NamedRange kNamedRanges[] = {
        {'d', u'0', u'9'}, {'a', u'a', u'z'}, {'a', u'A', u'Z'}, {'l', u'a', u'z'},
        {'u', u'A', u'Z'}, {'x', u'0', u'9'}, {'x', u'a', u'f'}, {'x', u'A', u'F'},
        {'h', u'_', u'_'}, {'h', u'a', u'z'}, {'h', u'A', u'Z'},
};

/// A named class's character (Vim's \s \d \w \a \l \u \x \h; \w also any language's letters).
bool inNamed(char name, char32_t c)
{
    if (name == 'w')
        return isWordCharacter(c);
    if (name == 's')
        return c == u' ' || c == u'\t';
    for (const NamedRange &r : kNamedRanges) {
        if (r.name == name && c >= r.first && c <= r.last)
            return true;
    }
    return false;
}

/// Whether `e` after a backslash names a class (\s \S \d \D …).
bool isClassEscape(QChar e)
{
    return e.unicode() < 128 && QStringView(u"sSdDwWaAlLuUxXhH").contains(e);
}

// --- the syntax tree ----------------------------------------------------------------------------

struct Node {
    enum Kind {
        Char,
        Any,
        Class,
        LineStart,
        LineEnd,
        WordStart,
        WordEnd,
        Group,
        Concat,
        Alt,
        Repeat,
        MatchStart,
        MatchEnd,
        Look ///< min: 1 behind, max: 1 negated
    } kind;
    char32_t ch = 0;
    int index = -1;        ///< Class: the set; Group: the group's number (-1 keeps nothing)
    int min = 0, max = -1; ///< Repeat (-1: no end)
    bool greedy = true;    ///< Repeat
    QList<std::shared_ptr<Node>> children;
};
using NodePtr = std::shared_ptr<Node>;

/// `n` matching the same text backwards: its sequences turned round, ^ and $, \< and \> swapped
/// (a lookahead's atom, run over the line reversed); \zs \ze mean nothing there.
std::shared_ptr<Node> reversed(const std::shared_ptr<Node> &n)
{
    static const QHash<int, Node::Kind> swapped{{Node::LineStart, Node::LineEnd}, {Node::LineEnd, Node::LineStart},
                                                {Node::WordStart, Node::WordEnd}, {Node::WordEnd, Node::WordStart},
                                                {Node::MatchStart, Node::Concat}, {Node::MatchEnd, Node::Concat}};
    auto r = std::make_shared<Node>(*n);
    r->kind = swapped.value(n->kind, n->kind);
    r->children.clear();
    for (const std::shared_ptr<Node> &c : n->children)
        r->children.append(reversed(c));
    if (n->kind == Node::Concat)
        std::reverse(r->children.begin(), r->children.end());
    return r;
}

NodePtr leaf(Node::Kind kind, char32_t ch = 0, int index = -1)
{
    auto n = std::make_shared<Node>();
    n->kind = kind;
    n->ch = ch;
    n->index = index;
    return n;
}

/// The instruction of a leaf of the tree (Char … WordEnd, in Node::Kind's order).
constexpr Pattern::Op kLeafOps[] = {Pattern::Op::Char,      Pattern::Op::Any,     Pattern::Op::Class,
                                    Pattern::Op::LineStart, Pattern::Op::LineEnd, Pattern::Op::WordStart,
                                    Pattern::Op::WordEnd};

bool isAssertion(Node::Kind k)
{
    return k == Node::LineStart || k == Node::LineEnd || k == Node::WordStart || k == Node::WordEnd
           || k == Node::MatchStart || k == Node::MatchEnd || k == Node::Look;
}

/// A repeat's bounds (-1 none above) and whether it takes the most.
struct Repeat {
    int min = 0, max = -1;
    bool greedy = true;
};

/// A bound of \{n,m}: "" `empty`, else a number of 0–1000; nullopt otherwise.
std::optional<int> boundOf(const QString &text, int empty)
{
    if (text.isEmpty())
        return empty;
    bool ok = false;
    const int n = text.toInt(&ok);
    return ok && n >= 0 && n <= 1000 ? std::optional<int>(n) : std::nullopt;
}

/// \{…}'s inside ("2,3", "-1,", "", "4") as bounds; nullopt when it is no count.
std::optional<Repeat> boundsOf(QString inside)
{
    Repeat r;
    if (inside.endsWith(u'\\'))
        inside.chop(1); // (\{n,m\} is Vim's too)
    r.greedy = !inside.startsWith(u'-');
    if (!r.greedy)
        inside.remove(0, 1);
    const qsizetype comma = inside.indexOf(u',');
    const std::optional<int> low = boundOf(comma < 0 ? inside : inside.left(comma), 0);
    const std::optional<int> high = boundOf(comma < 0 ? inside : inside.mid(comma + 1), -1);
    if (!low || !high || (*high >= 0 && *high < *low))
        return std::nullopt;
    r.min = *low;
    r.max = *high;
    return r;
}

} // namespace

// --- parsing and compiling ----------------------------------------------------------------------

class PatternCompiler {
public:
    explicit PatternCompiler(const QString &text) : m_text(text) { }

    std::optional<Pattern> compile(QString *error)
    {
        NodePtr tree = alternation();
        if (m_error.isEmpty() && m_at < m_text.size())
            fail(u"\\) without \\("_s);
        if (m_error.isEmpty())
            emitProgram(*tree);
        if (!m_error.isEmpty()) {
            if (error)
                *error = m_error;
            return std::nullopt;
        }
        m_pattern.m_ignoreCase = m_case == 0 ? !m_capital : m_case < 0;
        for (Pattern::Look &l : m_pattern.m_looks) {
            auto sub = std::make_shared<Pattern>(*l.pattern);
            sub->m_sets = m_pattern.m_sets;
            sub->m_ignoreCase = m_pattern.m_ignoreCase;
            l.pattern = sub;
        }
        return std::move(m_pattern);
    }

private:
    void fail(const QString &why)
    {
        if (m_error.isEmpty())
            m_error = why;
    }
    bool atEnd() const { return m_at >= m_text.size(); }
    bool peekEscape(QChar c) const
    {
        return m_at + 1 < m_text.size() && m_text.at(m_at) == u'\\' && m_text.at(m_at + 1) == c;
    }
    bool atBranchEnd() const { return atEnd() || peekEscape(u'|') || peekEscape(u')') || peekEscape(u'&'); }

    NodePtr alternation()
    {
        auto alt = leaf(Node::Alt);
        alt->children.append(branch());
        while (m_error.isEmpty() && peekEscape(u'|')) {
            m_at += 2;
            alt->children.append(branch());
        }
        return alt->children.size() == 1 ? alt->children.first() : alt;
    }

    /// concat \& concat …: the last one where all the others match too (lookaheads before it).
    NodePtr branch()
    {
        NodePtr last = concat();
        if (!peekEscape(u'&'))
            return last;
        auto seq = leaf(Node::Concat);
        while (m_error.isEmpty() && peekEscape(u'&')) {
            m_at += 2;
            seq->children.append(look(last, false, false));
            last = concat();
        }
        seq->children.append(last);
        return seq;
    }

    static NodePtr look(const NodePtr &atom, bool behind, bool negate)
    {
        auto n = leaf(Node::Look);
        n->min = behind ? 1 : 0;
        n->max = negate ? 1 : 0;
        n->children.append(atom);
        return n;
    }

    NodePtr concat()
    {
        auto seq = leaf(Node::Concat);
        const int start = m_at;
        while (m_error.isEmpty() && !atBranchEnd()) {
            if (NodePtr p = piece(m_at == start))
                seq->children.append(p);
        }
        return seq;
    }

    /// An atom and its repeat; nullptr for \c \C (they only set the case).
    NodePtr piece(bool first)
    {
        NodePtr atom = this->atom(first);
        if (!atom || !m_error.isEmpty())
            return atom;
        if (peekEscape(u'@'))
            return lookOperator(atom);
        if (const std::optional<Repeat> r = repeatOperator()) {
            if (isAssertion(atom->kind)) {
                fail(u"nothing to repeat"_s);
                return nullptr;
            }
            auto repeat = leaf(Node::Repeat);
            repeat->min = r->min;
            repeat->max = r->max;
            repeat->greedy = r->greedy;
            repeat->children.append(atom);
            atom = repeat;
            if (m_error.isEmpty() && repeatNext())
                fail(u"a repeat of a repeat"_s);
        }
        return atom;
    }

    /// \@= \@! \@<= \@<! after `atom` (\@> and a limit's digits refused).
    NodePtr lookOperator(const NodePtr &atom)
    {
        m_at += 2;
        const QStringView rest = QStringView(m_text).mid(m_at);
        static const QStringList kinds{u"="_s, u"!"_s, u"<="_s, u"<!"_s};
        for (qsizetype k = 0; k < kinds.size(); ++k) {
            if (rest.startsWith(kinds.at(k))) {
                m_at += int(kinds.at(k).size());
                return look(atom, k >= 2, k % 2 == 1);
            }
        }
        fail(u"not supported: \\@%1"_s.arg(rest.left(1)));
        return nullptr;
    }

    bool repeatNext() const
    {
        return (!atEnd() && m_text.at(m_at) == u'*') || peekEscape(u'+') || peekEscape(u'=') || peekEscape(u'?')
               || peekEscape(u'{');
    }

    /// The repeat at the reading place, read; nullopt: none (or a malformed count: m_error).
    std::optional<Repeat> repeatOperator()
    {
        if (!atEnd() && m_text.at(m_at) == u'*') {
            m_at += 1;
            return Repeat{};
        }
        if (peekEscape(u'+')) {
            m_at += 2;
            return Repeat{1, -1, true};
        }
        if (peekEscape(u'=') || peekEscape(u'?')) {
            m_at += 2;
            return Repeat{0, 1, true};
        }
        if (!peekEscape(u'{'))
            return std::nullopt;
        m_at += 2;
        const int close = int(m_text.indexOf(u'}', m_at));
        if (close < 0) {
            fail(u"\\{ without }"_s);
            return std::nullopt;
        }
        const QString inside = m_text.mid(m_at, close - m_at);
        m_at = close + 1;
        const std::optional<Repeat> r = boundsOf(inside);
        if (!r)
            fail(u"\\{%1} is no count"_s.arg(inside));
        return r;
    }

    NodePtr atom(bool first)
    {
        const QChar c = m_text.at(m_at);
        if (c == u'\\')
            return escaped();
        if (c == u'[')
            return set();
        int width = 1;
        const char32_t ch = charAt(m_text, m_at, &width);
        m_at += width;
        if (ch == u'.')
            return leaf(Node::Any);
        if (ch == u'^' && first)
            return leaf(Node::LineStart);
        if (ch == u'$' && atBranchEnd())
            return leaf(Node::LineEnd);
        m_capital = m_capital || QChar::isUpper(ch);
        return leaf(Node::Char, ch);
    }

    NodePtr escaped()
    {
        if (m_at + 1 >= m_text.size()) {
            fail(u"a pattern ends in \\"_s);
            m_at = int(m_text.size());
            return nullptr;
        }
        const QChar e = m_text.at(m_at + 1);
        m_at += 2;
        if (NodePtr structural = escapedStructure(e); structural || !m_error.isEmpty() || e == u'c' || e == u'C')
            return structural;
        return escapedCharacter(e);
    }

    /// \( \%( \< \> \c \C and the repeats where nothing is to repeat; nullptr for the rest.
    NodePtr escapedStructure(QChar e)
    {
        if (e == u'c' || e == u'C') {
            m_case = e == u'c' ? -1 : 1;
            return nullptr;
        }
        if (QStringView(u"+=?{").contains(e)) {
            fail(u"nothing to repeat"_s);
            return nullptr;
        }
        if (e == u'@' || e == u'&') {
            fail(u"nothing to repeat"_s); // (a lookaround or \& with nothing before it)
            return nullptr;
        }
        return structureAtom(e);
    }

    /// \( \%( \< \> \zs \ze; nullptr for the rest.
    NodePtr structureAtom(QChar e)
    {
        switch (e.unicode()) {
        case u'(': return group(true);
        case u'%': return nonCapturing();
        case u'<': return leaf(Node::WordStart);
        case u'>': return leaf(Node::WordEnd);
        case u'z': return matchEdge();
        default: return nullptr;
        }
    }

    /// \%[abc]: a, then b, then c as far as they are there — \%(a\%(b\%(c\)\=\)\=\)\=.
    NodePtr optionalSequence()
    {
        const QList<NodePtr> items = sequenceItems();
        if (!m_error.isEmpty())
            return nullptr;
        NodePtr tail;
        for (qsizetype i = items.size() - 1; i >= 0; --i)
            tail = optionalThen(items.at(i), tail);
        return tail;
    }

    /// \%[…]'s atoms up to its ], read (and the ]).
    QList<NodePtr> sequenceItems()
    {
        QList<NodePtr> items;
        while (m_error.isEmpty() && !atEnd() && m_text.at(m_at) != u']') {
            if (NodePtr a = atom(false))
                items.append(a);
        }
        if (m_error.isEmpty() && atEnd())
            fail(u"\\%[ without ]"_s);
        if (m_error.isEmpty() && items.isEmpty())
            fail(u"\\%[] is empty"_s);
        ++m_at;
        return items;
    }

    /// \%(item then\)\=
    static NodePtr optionalThen(const NodePtr &item, const NodePtr &then)
    {
        auto seq = leaf(Node::Concat);
        seq->children.append(item);
        if (then)
            seq->children.append(then);
        auto optional = leaf(Node::Repeat);
        optional->min = 0;
        optional->max = 1;
        optional->greedy = true;
        optional->children.append(seq);
        return optional;
    }

    /// \zs \ze: where the match starts and ends (the rest of the pattern must match all the same).
    NodePtr matchEdge()
    {
        const QChar c = atEnd() ? QChar() : m_text.at(m_at);
        if (c == u's' || c == u'e') {
            ++m_at;
            return leaf(c == u's' ? Node::MatchStart : Node::MatchEnd);
        }
        fail(u"not supported: \\z%1"_s.arg(atEnd() ? QString() : QString(c)));
        return nullptr;
    }

    NodePtr nonCapturing()
    {
        if (!atEnd() && m_text.at(m_at) == u'(') {
            ++m_at;
            return group(false);
        }
        if (!atEnd() && m_text.at(m_at) == u'[') {
            ++m_at;
            return optionalSequence();
        }
        fail(u"not supported: \\%%1"_s.arg(atEnd() ? QString() : m_text.mid(m_at, 1)));
        return nullptr;
    }

    /// \t \e \r \n, a class (\s \d …), or the character itself (\. \* \[ \/ \\ …).
    NodePtr escapedCharacter(QChar e)
    {
        // (\n and \_ would match over a line break: a pattern matches within one line)
        if (e == u'n' || e == u'_') {
            fail(u"not supported: \\%1 (a pattern matches within one line)"_s.arg(e));
            return nullptr;
        }
        static const QHash<QChar, char32_t> controls{{u't', u'\t'}, {u'e', 0x1b}, {u'r', u'\r'}};
        if (const auto it = controls.constFind(e); it != controls.cend())
            return leaf(Node::Char, *it);
        if (isClassEscape(e)) {
            Pattern::Set set;
            set.named.append(char(e.unicode()));
            m_pattern.m_sets.append(set);
            return leaf(Node::Class, 0, int(m_pattern.m_sets.size()) - 1);
        }
        if (e.isLetterOrNumber()) {
            fail(u"not supported: \\%1"_s.arg(e));
            return nullptr;
        }
        return leaf(Node::Char, e.unicode());
    }

    NodePtr group(bool capture)
    {
        const int number = capture ? ++m_groups : -1;
        if (number > 9) {
            fail(u"more than 9 groups"_s);
            return nullptr;
        }
        NodePtr inner = alternation();
        if (m_error.isEmpty() && !peekEscape(u')'))
            fail(u"\\( without \\)"_s);
        if (!m_error.isEmpty())
            return nullptr;
        m_at += 2;
        auto g = leaf(Node::Group, 0, number);
        g->children.append(inner);
        return g;
    }

    NodePtr set()
    {
        Pattern::Set s;
        ++m_at;
        if (!atEnd() && m_text.at(m_at) == u'^') {
            s.negated = true;
            ++m_at;
        }
        for (bool first = true; m_error.isEmpty(); first = false) {
            if (atEnd()) {
                fail(u"[ without ]"_s);
                return nullptr;
            }
            if (m_text.at(m_at) == u']' && !first)
                break;
            setItem(s);
        }
        if (!m_error.isEmpty())
            return nullptr;
        ++m_at; // ]
        m_pattern.m_sets.append(s);
        return leaf(Node::Class, 0, int(m_pattern.m_sets.size()) - 1);
    }

    /// One item of a [ ]: a character, a range a-z, or a class \s \d … — into `s`.
    void setItem(Pattern::Set &s)
    {
        char32_t from = 0;
        if (!setChar(s, &from))
            return;
        char32_t to = from;
        if (m_at + 1 < m_text.size() && m_text.at(m_at) == u'-' && m_text.at(m_at + 1) != u']') {
            ++m_at;
            if (!setChar(s, &to) || to < from) {
                fail(u"a range that goes back in [ ]"_s);
                return;
            }
        }
        m_capital = m_capital || QChar::isUpper(from);
        s.ranges.append({from, to});
    }

    /// One character of a [ ] (an escape: \] \\ \- \^ \t), or a class \s \d … into `s`; false:
    /// it was a class.
    bool setChar(Pattern::Set &s, char32_t *c)
    {
        if (m_text.at(m_at) == u'\\' && m_at + 1 < m_text.size()) {
            const QChar e = m_text.at(m_at + 1);
            m_at += 2;
            if (isClassEscape(e)) {
                s.named.append(char(e.unicode()));
                return false;
            }
            *c = e == u't' ? char32_t(u'\t') : char32_t(e.unicode());
            return true;
        }
        int width = 1;
        *c = charAt(m_text, m_at, &width);
        m_at += width;
        return true;
    }

    // --- emitting ---

    int add(Pattern::Instruction i)
    {
        m_pattern.m_program.append(i);
        return int(m_pattern.m_program.size()) - 1;
    }
    int here() const { return int(m_pattern.m_program.size()); }
    bool tooLarge() const { return m_pattern.m_program.size() > Pattern::MaxInstructions; }

    void emitProgram(const Node &tree)
    {
        add({Pattern::Op::Save, 0, 0}); // (the match's start and end: \0)
        emit(tree);
        add({Pattern::Op::Save, 0, 1});
        add({Pattern::Op::Match});
        if (tooLarge())
            fail(u"the pattern is too large"_s);
    }

    void emit(const Node &n)
    {
        if (tooLarge())
            return;
        if (n.kind < Node::Group) {
            add({kLeafOps[n.kind], n.ch, 0, n.index});
            return;
        }
        switch (n.kind) {
        case Node::Group: emitGroup(n); break;
        case Node::Concat: emitConcat(n); break;
        case Node::Alt: emitAlt(n); break;
        case Node::MatchStart: add({Pattern::Op::Save, 0, ZsSlot}); break;
        case Node::MatchEnd: add({Pattern::Op::Save, 0, ZeSlot}); break;
        case Node::Look: emitLook(n); break;
        default: emitRepeat(n); break;
        }
    }

    /// A lookaround's own program (the sets are the pattern's), then a Look of it here.
    void emitLook(const Node &n)
    {
        if (m_inLook) {
            fail(u"not supported: a look inside a look"_s);
            return;
        }
        const bool behind = n.min == 1;
        const QList<Pattern::Instruction> outer = std::exchange(m_pattern.m_program, {});
        m_inLook = true;
        emit(behind ? *n.children.first() : *reversed(n.children.first()));
        add({Pattern::Op::Match});
        m_inLook = false;
        auto sub = std::make_shared<Pattern>();
        sub->m_program = std::exchange(m_pattern.m_program, outer);
        m_pattern.m_looks.append(Pattern::Look{sub, behind, n.max == 1});
        add({Pattern::Op::Look, 0, int(m_pattern.m_looks.size()) - 1});
    }

    void emitConcat(const Node &n)
    {
        for (const NodePtr &c : n.children)
            emit(*c);
    }

    void emitGroup(const Node &n)
    {
        if (n.index >= 0)
            add({Pattern::Op::Save, 0, 2 * n.index});
        emit(*n.children.first());
        if (n.index >= 0)
            add({Pattern::Op::Save, 0, 2 * n.index + 1});
    }

    void emitAlt(const Node &n)
    {
        QList<int> jumps;
        for (qsizetype i = 0; i + 1 < n.children.size() && !tooLarge(); ++i) {
            const int split = add({Pattern::Op::Split});
            m_pattern.m_program[split].x = here();
            emit(*n.children.at(i));
            jumps.append(add({Pattern::Op::Jump}));
            m_pattern.m_program[split].y = here();
        }
        emit(*n.children.last());
        for (const int j : std::as_const(jumps))
            m_pattern.m_program[j].x = here();
    }

    /// A split whose first branch is the next instruction and second `later` (greedy), or the
    /// other way round.
    void setSplit(int split, int later, bool greedy)
    {
        m_pattern.m_program[split].x = greedy ? split + 1 : later;
        m_pattern.m_program[split].y = greedy ? later : split + 1;
    }

    void emitRepeat(const Node &n)
    {
        const Node &body = *n.children.first();
        for (int i = 0; i < n.min && !tooLarge(); ++i)
            emit(body);
        if (n.max < 0) {
            const int loop = add({Pattern::Op::Split});
            emit(body);
            add({Pattern::Op::Jump, 0, loop});
            setSplit(loop, here(), n.greedy);
            return;
        }
        QList<int> splits;
        for (int i = n.min; i < n.max && !tooLarge(); ++i) {
            splits.append(add({Pattern::Op::Split}));
            emit(body);
        }
        for (const int s : std::as_const(splits))
            setSplit(s, here(), n.greedy);
    }

    const QString &m_text;
    int m_at = 0;
    int m_groups = 0;
    int m_case = 0; ///< -1 \c, 1 \C, 0 smart case
    bool m_inLook = false;
    bool m_capital = false;
    QString m_error;
    Pattern m_pattern;
};

namespace {

/// Vim's \v \m \M \V: how much of the pattern is special without a backslash.
enum class Magic { Very, Magic, No, VeryNo };

/// Characters special without a backslash in very magic mode beyond magic's (with it, literal).
bool veryMagicSpecial(QChar c)
{
    return QStringView(u"()|+=?{@%<>").contains(c);
}

/// Characters special without a backslash in magic mode that nomagic (\M) and very nomagic (\V)
/// make literal (and special with one).
bool magicSpecial(QChar c, Magic mode)
{
    return QStringView(u".*[~").contains(c) || (mode == Magic::VeryNo && (c == u'^' || c == u'$'));
}

/// The class from `i` (just after its `[`) up to its `]`, copied as it is.
qsizetype copyClass(const QString &s, qsizetype i, QString &out)
{
    const qsizetype start = i;
    if (i < s.size() && s[i] == u'^')
        out += s[i++];
    for (; i < s.size(); ++i) {
        out += s[i];
        if (s[i] == u'\\' && i + 1 < s.size())
            out += s[++i];
        else if (s[i] == u']' && i > start + (s[start] == u'^' ? 1 : 0))
            return i + 1;
    }
    return i;
}

/// One character `c` of `mode` (escaped: after a backslash) as the magic syntax writes it.
QString magicCharacter(QChar c, bool escaped, Magic mode)
{
    const bool special = mode == Magic::Very ? veryMagicSpecial(c) : mode != Magic::Magic && magicSpecial(c, mode);
    if (!special)
        return escaped ? u"\\"_s + c : QString(c);
    // In very magic the plain one is special, the escaped one literal; in (very) nomagic the other way.
    const bool wantSpecial = (mode == Magic::Very) != escaped;
    return wantSpecial == (mode == Magic::Very) ? u"\\"_s + c : QString(c);
}

/// \v \m \M \V: the mode `e` after a backslash switches to (into `mode`); false: none of them.
bool modeSwitch(QChar e, Magic &mode)
{
    static const QHash<QChar, Magic> switches{
            {u'v', Magic::Very}, {u'm', Magic::Magic}, {u'M', Magic::No}, {u'V', Magic::VeryNo}};
    const auto it = switches.constFind(e);
    if (it == switches.cend())
        return false;
    mode = *it;
    return true;
}

/// `c` appended as magic writes it; true when it starts a [ ] class.
bool appendMagic(QString &out, QChar c, bool escaped, Magic mode)
{
    // (very magic's %( is magic's \%(, its @= @<! … magic's \@= \@<!: what follows plain)
    const bool plain = mode == Magic::Very && !escaped
                       && ((c == u'(' && out.endsWith(u"\\%"_s)) || out.endsWith(u"\\@"_s) || out.endsWith(u"\\@<"_s));
    const QString magic = plain ? QString(c) : magicCharacter(c, escaped, mode);
    out += magic;
    return magic == u"["_s;
}

/// `pattern` in the magic syntax vim::Pattern reads: \v \m \M \V switch how much is special from
/// there on (Vim's), [ ] classes stay as they are.
QString magicOf(const QString &pattern)
{
    QString out;
    Magic mode = Magic::Magic;
    for (qsizetype i = 0; i < pattern.size(); ++i) {
        const bool escaped = pattern[i] == u'\\' && i + 1 < pattern.size();
        const QChar c = escaped ? pattern[++i] : pattern[i];
        if (escaped && modeSwitch(c, mode))
            continue;
        if (appendMagic(out, c, escaped, mode))
            i = copyClass(pattern, i + 1, out) - 1;
    }
    return out;
}

} // namespace

std::optional<Pattern> Pattern::compile(const QString &source, QString *error)
{
    const QString pattern = magicOf(source);
    if (pattern.size() > MaxLength) {
        if (error)
            *error = u"a pattern longer than %1 characters"_s.arg(MaxLength);
        return std::nullopt;
    }
    return PatternCompiler(pattern).compile(error);
}

QString Pattern::Match::text(const QString &line, int n) const
{
    if (n < 0 || n > 9 || groups[n].first < 0 || groups[n].second < groups[n].first)
        return {};
    return line.mid(groups[n].first, groups[n].second - groups[n].first);
}

bool Pattern::inRanges(const Set &set, char32_t c)
{
    for (const Range &r : set.ranges) {
        if (c >= r.first && c <= r.last)
            return true;
    }
    return false;
}

bool Pattern::inNamedOf(const Set &set, char32_t c)
{
    for (const char name : set.named) {
        const bool negated = name >= 'A' && name <= 'Z';
        if (inNamed(char(negated ? name - 'A' + 'a' : name), c) != negated)
            return true;
    }
    return false;
}

bool Pattern::inSet(const Set &set, char32_t c) const
{
    // Ignoring case folds the characters and ranges, never \u \l (Vim's way).
    const bool in = inNamedOf(set, c) || inRanges(set, c)
                    || (m_ignoreCase && (inRanges(set, QChar::toLower(c)) || inRanges(set, QChar::toUpper(c))));
    return in != set.negated;
}

bool Pattern::sameChar(char32_t a, char32_t b) const
{
    return a == b || (m_ignoreCase && QChar::toCaseFolded(a) == QChar::toCaseFolded(b));
}

// --- the Pike VM -------------------------------------------------------------------------------

namespace detail {

struct Thread {
    int pc;
    Saves saves;
};

bool consumes(Pattern::Op op)
{
    return op == Pattern::Op::Char || op == Pattern::Op::Any || op == Pattern::Op::Class;
}

struct Machine {
    const QList<Pattern::Instruction> &program;
    const QString &line;
    QList<int> seen; ///< the step an instruction was last added in
    int step = 0;
    QList<Thread> stack; ///< (add()'s, kept: no allocation per thread)
    const Pattern *owner = nullptr;      ///< (its lookarounds)
    mutable QHash<int, QBitArray> looks; ///< where each lookaround holds, once asked

    /// Adds the thread at `pc` and whatever it reaches without a character, in priority order.
    void add(QList<Thread> &list, int pc0, const Saves &saves0, int at)
    {
        // (Most threads stand on a character: straight onto the list, past the stack.)
        if (consumes(program[pc0].op)) {
            if (seen[pc0] != step) {
                seen[pc0] = step;
                list.append(Thread{pc0, saves0});
            }
            return;
        }
        stack.clear();
        stack.append(Thread{pc0, saves0});
        while (!stack.isEmpty()) {
            Thread t = stack.takeLast();
            if (seen[t.pc] == step)
                continue;
            seen[t.pc] = step;
            if (!expand(t, at))
                list.append(t);
        }
    }

    /// Follows `t` where it goes without a character (onto the stack); false: it stands on a
    /// character or the match.
    bool expand(Thread &t, int at)
    {
        const Pattern::Instruction &i = program[t.pc];
        switch (i.op) {
        case Pattern::Op::Jump: stack.append(Thread{i.x, t.saves}); return true;
        case Pattern::Op::Split:
            stack.append(Thread{i.y, t.saves}); // (the second goes on first: taken after)
            stack.append(Thread{i.x, t.saves});
            return true;
        case Pattern::Op::Save:
            t.saves[i.x] = at;
            stack.append(Thread{t.pc + 1, t.saves});
            return true;
        case Pattern::Op::Char:
        case Pattern::Op::Any:
        case Pattern::Op::Class:
        case Pattern::Op::Match: return false;
        default:
            if (passes(i, at))
                stack.append(Thread{t.pc + 1, t.saves});
            return true;
        }
    }

    /// Whether the assertion `i` (^ $ \< \> a lookaround) holds at `at`.
    bool passes(const Pattern::Instruction &i, int at) const
    {
        switch (i.op) {
        case Pattern::Op::LineStart: return at == 0;
        case Pattern::Op::LineEnd: return at == line.size();
        case Pattern::Op::Look: return lookHolds(i.x, at);
        default: return atWordEdge(at, i.op == Pattern::Op::WordStart);
        }
    }

    bool lookHolds(int index, int at) const
    {
        auto it = looks.find(index);
        if (it == looks.end())
            it = looks.insert(index, owner->lookBits(index, line));
        return it->testBit(at);
    }

    bool wordBefore(int at) const
    {
        if (at <= 0)
            return false;
        int back = at - 1;
        if (line.at(back).isLowSurrogate() && back > 0 && line.at(back - 1).isHighSurrogate())
            --back;
        int width = 0;
        return isWordCharacter(charAt(line, back, &width));
    }

    bool atWordEdge(int at, bool start) const
    {
        int width = 0;
        const bool after = at < line.size() && isWordCharacter(charAt(line, at, &width));
        const bool before = wordBefore(at);
        return start ? (after && !before) : (before && !after);
    }
};

} // namespace detail

bool Pattern::takes(const Instruction &i, char32_t c) const
{
    switch (i.op) {
    case Op::Char: return sameChar(c, i.ch);
    case Op::Any: return true;
    default: return inSet(m_sets[i.y], c);
    }
}

using detail::Machine;
using detail::Thread;

std::optional<Pattern::Match> Pattern::run(const QString &line, int from) const
{
    Machine m{m_program, line, QList<int>(m_program.size(), -1), 0, {}, this, {}};
    QList<Thread> current, next;
    Saves none;
    none.fill(-1);
    std::optional<Saves> matched;
    int at = std::clamp(from, 0, int(line.size()));
    m.add(current, 0, none, at);
    while (true) {
        int width = 0;
        const bool more = at < line.size();
        const char32_t c = more ? charAt(line, at, &width) : 0;
        ++m.step;
        next.clear();
        stepThreads(m, current, next, more ? std::optional<char32_t>(c) : std::nullopt, at + width, matched);
        if (!more)
            break;
        at += width;
        // A new start at each character until a match was found (the leftmost wins): after the
        // threads already there, which an earlier start has and so come first.
        if (!matched)
            m.add(next, 0, none, at);
        std::swap(current, next);
        if (current.isEmpty() && matched)
            break; // (no thread left that could make it longer)
    }
    return matched ? std::optional<Match>(matchOf(*matched)) : std::nullopt;
}

void Pattern::stepThreads(Machine &m, const QList<Thread> &current, QList<Thread> &next, std::optional<char32_t> c,
                          int after, std::optional<std::array<int, 22>> &matched) const
{
    for (const Thread &t : current) {
        const Instruction &i = m_program[t.pc];
        if (i.op == Op::Match) {
            matched = t.saves;
            return; // (the threads after it come later in priority: dropped)
        }
        if (c && takes(i, *c))
            m.add(next, t.pc + 1, t.saves, after);
    }
}

Pattern::Match Pattern::matchOf(const std::array<int, 22> &saves)
{
    Match out;
    for (int g = 0; g < 10; ++g)
        out.groups[g] = {saves[2 * g], saves[2 * g + 1]};
    // \zs and \ze move the match's ends (\0, &), not the groups'.
    out.start = saves[ZsSlot] >= 0 ? saves[ZsSlot] : saves[0];
    out.end = saves[ZeSlot] >= 0 ? std::max(saves[ZeSlot], out.start) : saves[1];
    out.groups[0] = {out.start, out.end};
    return out;
}

std::optional<Pattern::Match> Pattern::find(const QString &line, int from) const
{
    return run(line, from);
}

QBitArray Pattern::matchEnds(const QString &line) const
{
    QBitArray ends(int(line.size()) + 1);
    Machine m{m_program, line, QList<int>(m_program.size(), -1), 0, {}, this, {}};
    QList<Thread> current, next;
    const Saves none{}; // (the saves are not read here: only where matches end)
    int at = 0;
    m.add(current, 0, none, at);
    while (true) {
        int width = 0;
        const bool more = at < line.size();
        const char32_t c = more ? charAt(line, at, &width) : 0;
        ++m.step;
        next.clear();
        for (const Thread &t : current) {
            const Instruction &i = m_program[t.pc];
            if (i.op == Op::Match)
                ends.setBit(at);
            else if (more && takes(i, c))
                m.add(next, t.pc + 1, t.saves, at + width);
        }
        if (!more)
            break;
        at += width;
        m.add(next, 0, none, at); // (a start at every place)
        std::swap(current, next);
    }
    return ends;
}

namespace {

/// `s` backwards by characters (a surrogate pair stays one): positions p of `s` are size - p here.
QString reversedText(const QString &s)
{
    QString out(s.size(), QChar());
    for (int i = 0; i < s.size();) {
        int width = 0;
        charAt(s, i, &width);
        for (int k = 0; k < width; ++k)
            out[s.size() - i - width + k] = s[i + k];
        i += width;
    }
    return out;
}

} // namespace

QBitArray Pattern::lookBits(int index, const QString &line) const
{
    const Look &l = m_looks.at(index);
    // Behind: where a match of the atom ends; ahead: where one starts — where the reversed atom's
    // match ends in the reversed line.
    const QBitArray ends = l.pattern->matchEnds(l.behind ? line : reversedText(line));
    QBitArray holds(ends.size());
    for (qsizetype p = 0; p < ends.size(); ++p)
        holds.setBit(p, ends.testBit(l.behind ? p : ends.size() - 1 - p) != l.negate);
    return holds;
}

std::optional<Pattern::Match> Pattern::nextInTurn(const QString &line, const Match &m) const
{
    int next = m.end;
    if (next == m.start) {
        if (next >= line.size())
            return std::nullopt;
        int width = 0;
        charAt(line, next, &width);
        next += width;
    }
    return find(line, next);
}

std::pair<std::optional<Pattern::Match>, std::optional<Pattern::Match>> Pattern::aroundInTurn(const QString &line,
                                                                                              int column) const
{
    // The matches one after another, as Vim's searches take them with 'cpoptions' c (its default).
    std::optional<Match> before;
    std::optional<Match> m = find(line, 0);
    for (; m && m->start < column; m = nextInTurn(line, *m))
        before = m;
    return {before, m};
}

std::optional<Pattern::Match> Pattern::findLast(const QString &line, int before) const
{
    return aroundInTurn(line, before).first;
}

std::optional<Pattern::Match> Pattern::findAfter(const QString &line, int after) const
{
    return aroundInTurn(line, after + 1).second;
}

} // namespace brulion::vim
