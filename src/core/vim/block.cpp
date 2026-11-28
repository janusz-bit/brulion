// Visual block mode (Ctrl+V or Ctrl+Q; docs/UI.md "Vim mode"): the rectangle between the visual
// anchor and the caret, in virtual columns — characters from the line's start (a Polish letter, a
// decomposed one and an emoji are one each, a tab one) — and what the commands do over it, as
// Vim's: d x y c s C D I A r ~ u U J > < o O, and a put of what a block took.

#include "vim.h"
#include "vim_p.h"

#include <algorithm>
#include <limits>

using namespace Qt::StringLiterals;

namespace brulion::vim {

using namespace detail;

namespace {

/// Walks `s` a character at a time while before `column` (UTF-16) and `characters`: where it
/// stopped, and how many characters it went over.
std::pair<int, int> walk(const QString &s, int column, int characters)
{
    int i = 0;
    int v = 0;
    for (; i < column && v < characters && i < s.size(); i = nextBoundary(s, i))
        ++v;
    return {i, v};
}

constexpr int All = std::numeric_limits<int>::max();

/// The number of characters of `s` (virtual columns).
int charsOf(const QString &s)
{
    return walk(s, All, All).second;
}

} // namespace

int columnAtCharacters(const QString &text, int characters)
{
    return walk(text, All, characters).first;
}

int charactersBefore(const QString &text, int column)
{
    return walk(text, column, All).second;
}

int Engine::virtualColumn(int line, int column) const
{
    return charactersBefore(lineText(line), column);
}

int Engine::columnOfVirtual(int line, int virtualColumn) const
{
    return columnAtCharacters(lineText(line), virtualColumn);
}

Position Engine::blockCorner(Position cursor) const
{
    // On a line shorter than the wanted column the corner is at its end, past its last character
    // (where Vim's visual caret stands).
    const int at = virtualColumn(cursor.line, cursor.column);
    const int length = virtualColumn(cursor.line, lineLength(cursor.line));
    return Position{cursor.line, columnOfVirtual(cursor.line, std::min(std::max(length, at),
                                                                       at + std::max(0, m_want - cursor.column)))};
}

Engine::Block Engine::currentBlock() const
{
    const Position cur = blockCorner(m_buffer->cursor());
    const int a = virtualColumn(m_visualAnchor.line, m_visualAnchor.column);
    const int c = virtualColumn(cur.line, cur.column);
    Block b;
    b.top = std::min(m_visualAnchor.line, cur.line);
    b.bottom = std::max(m_visualAnchor.line, cur.line);
    b.left = std::min(a, c);
    b.right = std::max(a, c);
    b.toEnd = m_wantEnd;
    return b;
}

std::pair<int, int> Engine::blockPiece(const Block &block, int line) const
{
    const int from = columnOfVirtual(line, block.left);
    return {from, block.toEnd ? lineLength(line) : columnOfVirtual(line, block.right + 1)};
}

SelectionShape Engine::visualShape() const
{
    if (m_mode == Mode::VisualLine)
        return SelectionShape::Lines;
    return m_mode == Mode::VisualBlock ? SelectionShape::Block : SelectionShape::Characters;
}

void Engine::rememberVisual(Position cursor)
{
    m_lastVisualStart = std::min(m_visualAnchor, cursor);
    m_lastVisualEnd = std::max(m_visualAnchor, cursor);
    m_lastVisualLines = m_mode == Mode::VisualLine;
    m_lastVisualBlock = m_mode == Mode::VisualBlock;
    m_hasLastVisual = true;
}

namespace {

QString caseOperator(const QString &k)
{
    if (k == u"~" || k == u"g~")
        return u"g~"_s;
    return k == u"u" || k == u"gu" ? u"gu"_s : u"gU"_s;
}

} // namespace

bool Engine::executeBlock(const Command &cmd)
{
    // Each a block's command; true: the caret then goes to the block's start and `.` repeats it.
    using Handler = bool (Engine::*)(const Block &, const Command &, const QString &);
    static const QHash<QString, Handler> handlers{
            {u"d"_s, &Engine::blockRemove},
            {u"x"_s, &Engine::blockRemove},
            {tok(Delete), &Engine::blockRemove},
            {u"X"_s, &Engine::blockRemove},
            {u"D"_s, &Engine::blockRemove},
            {u"y"_s, &Engine::blockYank},
            {u"Y"_s, &Engine::blockYank},
            {u"c"_s, &Engine::blockInsert},
            {u"s"_s, &Engine::blockInsert},
            {u"C"_s, &Engine::blockInsert},
            {u"I"_s, &Engine::blockInsert},
            {u"A"_s, &Engine::blockInsert},
            {u"r"_s, &Engine::blockReplace},
            {u"~"_s, &Engine::blockCase},
            {u"u"_s, &Engine::blockCase},
            {u"U"_s, &Engine::blockCase},
            {u"g~"_s, &Engine::blockCase},
            {u"gu"_s, &Engine::blockCase},
            {u"gU"_s, &Engine::blockCase},
            {u"J"_s, &Engine::blockJoin},
            {u"gJ"_s, &Engine::blockJoin},
            {u">"_s, &Engine::blockShift},
            {u"<"_s, &Engine::blockShift},
            {tok(ctrl('A')), &Engine::blockNumbers},
            {tok(ctrl('X')), &Engine::blockNumbers},
            {u"g\x01"_s, &Engine::blockNumbers},
            {u"g\x18"_s, &Engine::blockNumbers},
            {u"p"_s, &Engine::blockPut},
            {u"P"_s, &Engine::blockPut},
    };
    const QString k = cmd.op.isEmpty() ? cmd.keys : cmd.op;
    if (k == u"O") {
        blockOtherCorner();
        return true;
    }
    const Handler handler = handlers.value(k);
    if (!handler)
        return false;
    Block block = currentBlock();
    block.toEnd = block.toEnd || k == u"D" || k == u"C";
    rememberVisual(m_buffer->cursor());
    setMode(Mode::Normal);
    // From the block's start, so that its undo comes back there (Vim's).
    const Position start{block.top, columnOfVirtual(block.top, block.left)};
    m_buffer->setCursor(clampNormal(start));
    if ((this->*handler)(block, cmd, k)) {
        moveTo(clampNormal(start));
        recordBlockChange(cmd, block, k);
    }
    return true;
}

void Engine::blockOtherCorner()
{
    // The other corner on the same line: the columns change places.
    const Position cur = m_buffer->cursor();
    const int a = virtualColumn(m_visualAnchor.line, m_visualAnchor.column);
    const int c = virtualColumn(cur.line, cur.column);
    m_visualAnchor.column = columnOfVirtual(m_visualAnchor.line, c);
    moveTo(Position{cur.line, columnOfVirtual(cur.line, a)});
}

void Engine::recordBlockChange(const Command &cmd, const Block &block, const QString &k)
{
    if (k == u"y" || k == u"Y" || m_repeating)
        return;
    m_shared->lastChange = blockChange(cmd, block);
}

Shared::Change Engine::blockChange(const Command &cmd, const Block &block) const
{
    Shared::Change ch;
    ch.keys = cmd.all;
    ch.count = cmd.count;
    ch.reg = cmd.reg;
    ch.visual = ch.visualBlock = true;
    ch.visualLineSpan = block.bottom - block.top;
    ch.visualColumnSpan = block.toEnd ? -1 : block.right - block.left;
    return ch;
}

bool Engine::blockRemove(const Block &block, const Command &cmd, const QString &)
{
    deleteBlock(block, cmd.reg, false);
    return true;
}

bool Engine::blockYank(const Block &block, const Command &cmd, const QString &)
{
    deleteBlock(block, cmd.reg, true);
    return true;
}

bool Engine::blockInsert(const Block &block, const Command &cmd, const QString &k)
{
    insertIntoBlock(block, k, cmd.count);
    if (!m_repeating) {
        // Recorded at Esc with what was typed (finishInsert), so that `.` types it again.
        m_visualChange = blockChange(cmd, block);
        m_visualChangePending = true;
    }
    return false;
}

void Engine::editPieces(const Block &block, const std::function<void(int, int, int)> &edit)
{
    beginChange();
    for (int l = block.bottom; l >= block.top; --l) {
        const auto [from, to] = blockPiece(block, l);
        edit(l, from, to);
    }
    endChange();
}

bool Engine::blockReplace(const Block &block, const Command &cmd, const QString &)
{
    editPieces(block, [&](int l, int from, int to) {
        if (to > from)
            m_buffer->replace(Position{l, from}, Position{l, to},
                              cmd.arg.repeated(virtualColumn(l, to) - virtualColumn(l, from)));
    });
    return true;
}

bool Engine::blockCase(const Block &block, const Command &, const QString &k)
{
    const QString op = caseOperator(k);
    editPieces(block, [&](int l, int from, int to) {
        Range r;
        r.from = Position{l, from};
        r.to = Position{l, to};
        changeCase(r, op);
    });
    return true;
}

bool Engine::blockJoin(const Block &block, const Command &, const QString &k)
{
    join(std::max(2, block.bottom - block.top + 1), k == u"J"); // (the caret on the top line: executeBlock's)
    return false;
}

bool Engine::blockNumbers(const Block &block, const Command &cmd, const QString &k)
{
    // Each line's first number among the block's own characters (Vim's: in "10" a block over the
    // 1 counts 1); g Ctrl+A: each one more than the one above.
    const qint64 delta = (k.back() == QChar(ctrl('A')) ? 1 : -1) * qint64(std::max(1, cmd.count));
    qint64 step = delta;
    bool any = false;
    beginChange();
    for (int l = block.top; l <= block.bottom; ++l) {
        const auto [from, to] = blockPiece(block, l);
        Position caret;
        if (to > from && addToNumberOnLine(l, from, to, step, caret, true)) {
            any = true;
            step += k.size() == 2 ? delta : 0;
        }
    }
    endChange();
    m_failed = m_failed || !any;
    return true;
}

bool Engine::blockPut(const Block &block, const Command &cmd, const QString &)
{
    // The block goes (into the unnamed register, as Vim's) and the register comes in its place: a
    // block's pieces as a block, lines below it, a text in each of its lines.
    const Register put = m_shared->get(cmd.reg);
    if (put.isEmpty()) {
        setMessage(Message::RegisterEmpty, cmd.reg.isNull() ? u"\""_s : QString(cmd.reg));
        m_failed = true;
        return false;
    }
    beginChange();
    const QList<int> lines = blockTextLines(block);
    deleteBlock(block, QChar(), false);
    if (put.linewise) {
        m_buffer->putLines(block.bottom, true, put);
    } else if (put.blockwise || put.text.contains(u'\n')) {
        Register pieces = put; // (the caret at the block's start: executeBlock's)
        pieces.blockwise = true;
        putBlock(pieces, cmd.count, false);
    } else {
        putInLines(lines, block.left, put.text.repeated(std::max(1, cmd.count)));
    }
    endChange();
    if (put.linewise)
        moveTo(firstNonBlank(std::min(block.bottom + 1, lastLine())));
    return !put.linewise;
}

QList<int> Engine::blockTextLines(const Block &block) const
{
    QList<int> lines;
    for (int l = block.top; l <= block.bottom; ++l)
        if (const auto [from, to] = blockPiece(block, l); to > from)
            lines.append(l);
    return lines;
}

void Engine::putInLines(const QList<int> &lines, int column, const QString &text)
{
    for (qsizetype i = lines.size() - 1; i >= 0; --i) {
        const Position at{lines.at(i), columnOfVirtual(lines.at(i), column)};
        m_buffer->replace(at, at, text);
    }
}

bool Engine::blockShift(const Block &block, const Command &cmd, const QString &k)
{
    Range r;
    r.from = Position{block.top, 0};
    r.to = Position{block.bottom, 0};
    r.linewise = true;
    applyOperator(k, r, cmd.reg, std::max(1, cmd.count), true);
    return true; // (the caret at the block's start, as Vim's)
}

void Engine::deleteBlock(const Block &block, QChar reg, bool yankOnly)
{
    QStringList pieces;
    for (int l = block.top; l <= block.bottom; ++l) {
        const auto [from, to] = blockPiece(block, l);
        pieces.append(lineText(l).mid(from, to - from));
    }
    Register r;
    r.text = pieces.join(u'\n');
    r.blockwise = true;
    if (yankOnly) {
        m_shared->yanked(reg, r);
        return;
    }
    m_shared->deleted(reg, r);
    const bool own = !m_changeOpen; // (inside p's or c's change: part of that one step)
    beginChange();
    for (int l = block.bottom; l >= block.top; --l) {
        const auto [from, to] = blockPiece(block, l);
        if (to > from && !m_buffer->replace(Position{l, from}, Position{l, to}, {})) {
            setMessage(Message::ReadOnly);
            break;
        }
    }
    if (own)
        endChange();
}

QList<int> Engine::blockInsertLines(const Block &block, bool append, bool change) const
{
    // A: all; c: those the block had text of; I: those reaching into the block (Vim's: short lines
    // are left).
    QList<int> lines;
    for (int l = block.top + 1; l <= block.bottom; ++l) {
        const auto [from, to] = blockPiece(block, l);
        if (append || (change ? to > from : virtualColumn(l, lineLength(l)) > block.left))
            lines.append(l);
    }
    return lines;
}

Position Engine::blockInsertStart(const Block &block, bool append, int column)
{
    const int line = block.top;
    if (append && block.toEnd)
        return Position{line, lineLength(line)};
    const int length = virtualColumn(line, lineLength(line));
    if (append && length < column) {
        // A's column past the line's end: blanks up to it.
        const Position end{line, lineLength(line)};
        m_buffer->replace(end, end, QString(column - length, u' '));
        return Position{line, lineLength(line)};
    }
    return Position{line, columnOfVirtual(line, column)};
}

void Engine::insertIntoBlock(const Block &block, const QString &how, int count)
{
    const bool append = how == u"A";
    const bool change = how != u"I" && !append;
    m_blockInsert = BlockInsert{};
    m_blockInsert.lines = blockInsertLines(block, append, change);
    const int column = append && !block.toEnd ? block.right + 1 : block.left;
    // What is taken, the blanks of A and what is typed: one step (ended at Esc), whose undo comes
    // back where the typing starts (Vim's).
    m_buffer->setCursor(
            Position{block.top, append && block.toEnd ? lineLength(block.top) : columnOfVirtual(block.top, column)});
    beginChange();
    if (change)
        deleteBlock(block, QChar(), false);
    m_blockInsert.active = true;
    m_blockInsert.column = column;
    m_blockInsert.append = append;
    m_blockInsert.toEnd = append && block.toEnd;
    if (!change)
        m_blockInsert.caret = Position{block.top, columnOfVirtual(block.top, block.left)};
    enterInsert(blockInsertStart(block, append, m_blockInsert.column), u"i"_s);
    m_insertCount = std::max(1, count);
    m_insertRecords = false;
}

void Engine::finishBlockInsert(Position start, Position end)
{
    if (start.line != end.line || !(start < end)) {
        // A line break: the first line only; nothing typed: nothing more — the caret as any Esc
        // leaves it (Vim's).
        m_blockInsert.caret.reset();
        return;
    }
    const QString text = lineText(start.line).mid(start.column, end.column - start.column);
    for (qsizetype i = m_blockInsert.lines.size() - 1; i >= 0; --i) {
        const int l = m_blockInsert.lines.at(i);
        const int length = virtualColumn(l, lineLength(l));
        const Position at{l, m_blockInsert.toEnd ? lineLength(l) : columnOfVirtual(l, m_blockInsert.column)};
        // (A past a short line's end: blanks up to its column)
        const int blanks = m_blockInsert.toEnd ? 0 : std::max(0, m_blockInsert.column - length);
        m_buffer->replace(at, at, QString(blanks, u' ') + text);
    }
}

void Engine::putBlock(const Register &reg, int count, bool after)
{
    const QStringList pieces = reg.text.split(u'\n');
    const Position cur = m_buffer->cursor();
    const bool empty = lineText(cur.line).isEmpty();
    const int column = virtualColumn(cur.line, cur.column) + (after && !empty ? 1 : 0);
    int width = 0;
    for (const QString &p : pieces)
        width = std::max(width, charsOf(p));
    const int n = std::max(1, count);
    for (int i = 0; i < pieces.size(); ++i) {
        const int l = cur.line + i;
        if (l > lastLine()) {
            const Position end{lastLine(), lineLength(lastLine())};
            m_buffer->replace(end, end, u"\n"_s);
        }
        const int length = virtualColumn(l, lineLength(l));
        QString text = pieces.at(i).repeated(n);
        if (length > column) // text after it: as wide as the block
            text += QString((width - charsOf(pieces.at(i))) * n, u' ');
        else
            text.prepend(QString(column - length, u' '));
        const Position at{l, columnOfVirtual(l, column)};
        m_buffer->replace(at, at, text);
    }
    moveTo(clampNormal(Position{cur.line, columnOfVirtual(cur.line, column)}));
}

} // namespace brulion::vim
