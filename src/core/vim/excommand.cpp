// The Vim engine's command line (vim.h): typing a `:` command or a `/` `?` search, and running it —
// :w :q :wq :x, a line number, :[range]s/old/new/[flags] (plain text, never a pattern), :d :y :>
// :< :j over a range, :[range]g/text/command and :v (the lines that have the text — plain text too —
// or not), :[range]normal keys, :noh.
#include "vim.h"
#include "vim_p.h"

#include <QScopedValueRollback>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::vim {

using namespace detail;

namespace {

bool isAsciiDigit(QChar c)
{
    return c >= u'0' && c <= u'9';
}

void skipBlanks(const QString &s, int &i)
{
    while (i < s.size() && (s[i] == u' ' || s[i] == u'\t'))
        ++i;
}

int readNumber(const QString &s, int &i)
{
    int n = 0;
    while (i < s.size() && isAsciiDigit(s[i])) {
        n = std::min(9999999, n * 10 + (s[i].unicode() - u'0'));
        ++i;
    }
    return n;
}

/// The part of `s` from `i` up to the next `delimiter` not escaped by a backslash; `i` after the
/// delimiter (or at the end). Escapes stay as they are (the callers read them).
QString untilDelimiter(const QString &s, int &i, QChar delimiter)
{
    QString out;
    while (i < s.size()) {
        if (s[i] == u'\\' && i + 1 < s.size()) {
            out += s[i];
            out += s[i + 1];
            i += 2;
            continue;
        }
        if (s[i] == delimiter) {
            ++i;
            return out;
        }
        out += s[i++];
    }
    return out;
}

/// The pattern between two `delimiter`s as vim::Pattern reads it — Vim's skip_regexp(): between
/// ?…? a `\?` is a `?`; every other escape stays as it is (`\/` and `\#` are those characters
/// anyway, `\+` between +…+ is still a repeat).
QString patternOf(const QString &s, QChar delimiter)
{
    if (delimiter != u'?')
        return s;
    QString out;
    for (int i = 0; i < s.size(); ++i) {
        if (s[i] == u'\\' && i + 1 < s.size()) {
            if (s[i + 1] != u'?')
                out += s[i];
            out += s[++i];
            continue;
        }
        out += s[i];
    }
    return out;
}

/// An escape of the replacement: \0–\9 the match and its groups, \r and \n a line break, \t a tab,
/// \x x (\& \\).
QString escapedReplacement(QChar e, const Pattern::Match &match, const QString &line)
{
    if (isAsciiDigit(e))
        return match.text(line, e.unicode() - u'0');
    if (e == u'r' || e == u'n')
        return u"\n"_s;
    if (e == u't')
        return u"\t"_s;
    return QString(e);
}

/// A replacement's text as it is built, with Vim's case escapes: \u \l the next character, \U \L
/// every one until \E or \e (a \u or \l before them wins for its character).
class ReplacementText {
public:
    /// Takes `e` after a backslash when it is one of them.
    bool caseEscape(QChar e)
    {
        if (e == u'u' || e == u'l')
            m_next = e;
        else if (e == u'U' || e == u'L')
            m_all = e;
        else if (e == u'E' || e == u'e')
            m_all = QChar();
        else
            return false;
        return true;
    }
    void add(const QString &piece)
    {
        for (int i = 0; i < piece.size();) {
            const int next = nextBoundary(piece, i);
            const QChar how = m_next.isNull() ? m_all.toLower() : m_next;
            const QString c = piece.mid(i, next - i);
            text += how == u'u' ? c.toUpper() : how == u'l' ? c.toLower() : c;
            m_next = QChar();
            i = next;
        }
    }
    QString text;

private:
    QChar m_next; ///< u or l
    QChar m_all;  ///< U or L
};

/// The replacement for one match of `line`: & is the match, the rest escapedReplacement()'s.
QString replacementFor(const QString &rep, const Pattern::Match &match, const QString &line)
{
    ReplacementText out;
    for (int i = 0; i < rep.size(); ++i) {
        if (rep[i] == u'&')
            out.add(match.text(line, 0));
        else if (rep[i] != u'\\' || i + 1 >= rep.size())
            out.add(QString(rep[i]));
        else if (const QChar e = rep[++i]; !out.caseEscape(e))
            out.add(escapedReplacement(e, match, line));
    }
    return out.text;
}

/// A replacement's ~ is the last one (Vim's: before anything else is read); \~ stays a ~.
QString withLastReplacement(const QString &rep, const QString &last)
{
    QString out;
    for (int i = 0; i < rep.size(); ++i) {
        if (rep[i] == u'~')
            out += last;
        else if (rep[i] == u'\\' && i + 1 < rep.size())
            out += rep.mid(i++, 2);
        else
            out += rep[i];
    }
    return out;
}

/// Where :s looks for the match after `m`: where it ended, a character on for an empty one.
int afterMatch(const QString &line, const Pattern::Match &m)
{
    return m.start == m.end ? nextBoundary(line, m.end) : m.end;
}

/// The matches :s replaces in `line` (all of them with `global`), as Vim takes them: after an
/// empty match the search goes on a character later, an empty match where the last one ended is
/// none, and nothing more is looked for at the line's end (`x*` in "abc": before a, b and c).
QList<Pattern::Match> substituteMatches(const Pattern &pattern, const QString &line, bool global)
{
    QList<Pattern::Match> found;
    std::optional<Pattern::Match> m = pattern.find(line, 0);
    if (m)
        found.append(*m);
    while (global && m && afterMatch(line, *m) < line.size()) {
        m = pattern.find(line, afterMatch(line, *m));
        if (m && (m->start != m->end || m->start != found.last().end))
            found.append(*m);
    }
    return found;
}

/// The part of `line` from its first match to its last one's end, the matches replaced.
QString replacedPart(const QString &line, const QList<Pattern::Match> &matches, const QString &replacement)
{
    QString changed;
    int pos = matches.first().start;
    for (const Pattern::Match &m : matches) {
        changed += line.mid(pos, m.start - pos) + replacementFor(replacement, m, line);
        pos = m.end;
    }
    return changed;
}

/// A character that can delimit a pattern (:s/…/, :g#…#): not a letter, a digit, a blank, " or |.
bool isDelimiter(QChar c)
{
    return !(c.isLetterOrNumber() || c == u' ' || c == u'"' || c == u'|');
}

struct PatternCommand {
    QString pattern;
    QString rest; ///< after the pattern's closing delimiter
};

/// `/pattern/rest` with any delimiter (an empty pattern: `lastSearch`, Vim's), nothing at all the
/// last search; nullopt: `args` starts with no delimiter.
std::optional<PatternCommand> patternCommandOf(const QString &args, const QString &lastSearch)
{
    if (args.isEmpty())
        return PatternCommand{lastSearch, {}};
    if (!isDelimiter(args[0]))
        return std::nullopt;
    int i = 1;
    PatternCommand c{patternOf(untilDelimiter(args, i, args[0]), args[0]), args.mid(i)};
    if (c.pattern.isEmpty())
        c.pattern = lastSearch;
    return c;
}

struct SubstituteCommand {
    QString pattern;
    QString replacement;
    QString flags;
};

/// :s's arguments: /pattern/replacement/flags, or only flags (`:s`, `:s g`, `&`) for the last ones.
/// A new pattern and replacement become the last ones.
SubstituteCommand substituteCommandOf(const QString &args, Shared &shared)
{
    if (args.isEmpty() || !isDelimiter(args[0]))
        return {shared.lastSubstitute, shared.lastReplacement, args.trimmed()};
    const PatternCommand p = *patternCommandOf(args, shared.lastSearch);
    int i = 0;
    SubstituteCommand c{p.pattern, withLastReplacement(untilDelimiter(p.rest, i, args[0]), shared.lastReplacement), {}};
    c.flags = p.rest.mid(i).trimmed();
    shared.lastSubstitute = c.pattern;
    shared.lastReplacement = c.replacement;
    return c;
}

struct SubstituteFlags {
    bool global = false;
    bool countOnly = false;
    QString casePrefix; ///< \\c (i) or \\C (I) before the pattern
};

/// :s's flags: g (every match; twice: none), i / I (ignore / match case), n (count only); the rest
/// (c e &, a count) do nothing (no confirmation: every match is replaced).
SubstituteFlags substituteFlags(const QString &flags)
{
    SubstituteFlags how;
    for (const QChar f : flags) {
        if (f == u'g')
            how.global = !how.global;
        else if (f == u'i' || f == u'I')
            how.casePrefix = f == u'i' ? u"\\c"_s : u"\\C"_s;
        else if (f == u'n')
            how.countOnly = true;
    }
    return how;
}

} // namespace

// --- Typing the command line -------------------------------------------------------------------

bool Engine::feedCommandLine(const QString &token)
{
    const QChar type = m_cmdType;
    QStringList &history = type == u':' ? m_shared->commandHistory : m_shared->searchHistory;
    const auto cancel = [&] {
        m_cmdType = QChar();
        m_cmdText.clear();
        m_cmdOperator = false;
        if (m_cmdFromVisual) {
            m_cmdFromVisual = false;
        }
    };
    if (token == tok(Esc)) {
        cancel();
        return true;
    }
    if (token == tok(Enter)) {
        const QString text = m_cmdText;
        m_cmdType = QChar();
        m_cmdText.clear();
        if (!text.isEmpty()) {
            history.removeAll(text);
            history.append(text);
            while (history.size() > 50)
                history.removeFirst();
        }
        runCommandLine(type, text);
        m_cmdOperator = false;
        m_cmdFromVisual = false;
        return true;
    }
    if (token == tok(Backspace) || token == tok(ctrl('H'))) {
        if (m_cmdText.isEmpty()) {
            cancel();
            return true;
        }
        m_cmdText.truncate(previousBoundary(m_cmdText, int(m_cmdText.size())));
        return true;
    }
    if (token == tok(ctrl('U'))) {
        m_cmdText.clear();
        return true;
    }
    if (token == tok(ctrl('W'))) {
        int i = int(m_cmdText.size());
        while (i > 0 && m_cmdText[i - 1] == u' ')
            --i;
        const int cls = i > 0 ? charClass(m_cmdText[i - 1]) : 0;
        while (i > 0 && charClass(m_cmdText[i - 1]) == cls && cls != 0)
            --i;
        m_cmdText.truncate(i);
        return true;
    }
    if (token == tok(Up) || token == tok(Down)) {
        if (history.isEmpty())
            return true;
        if (token == tok(Up))
            m_historyIndex = m_historyIndex < 0 ? int(history.size()) - 1 : std::max(0, m_historyIndex - 1);
        else if (m_historyIndex >= 0)
            m_historyIndex = m_historyIndex + 1 >= history.size() ? -1 : m_historyIndex + 1;
        m_cmdText = m_historyIndex < 0 ? QString() : history.at(m_historyIndex);
        return true;
    }
    if (token.isEmpty() || token[0].unicode() < 0x20 || isSpecial(token[0]) || token[0] == QChar(Delete))
        return true; // (the command line has no caret to move)
    m_cmdText += token;
    return true;
}

void Engine::runCommandLine(QChar type, const QString &text)
{
    if (type == u':') {
        m_shared->lastCommand = text;
        runExCommand(text);
        return;
    }
    const bool forward = type == u'/';
    // A trailing delimiter (/foo/) ends the pattern; offsets after it are not supported.
    int i = 0;
    QString pattern = patternOf(untilDelimiter(text, i, type), type);
    if (pattern.isEmpty())
        pattern = m_shared->lastSearch;
    if (pattern.isEmpty())
        return;
    m_shared->lastSearch = pattern;
    m_shared->lastSearchForward = forward;
    searchCommand(pattern, forward, std::max(1, m_cmdPending.count));
}

void Engine::searchCommand(const QString &pattern, bool forward, int count)
{
    const Position cur = m_buffer->cursor();
    Position p = cur;
    bool found = false;
    for (int k = 0; k < count; ++k) {
        p = searchFrom(p, pattern, forward, true, found);
        if (!found)
            return;
    }
    if (m_cmdOperator && !m_cmdPending.op.isEmpty()) {
        // d/foo: an exclusive motion to the match.
        Motion m;
        m.to = p;
        m.kind = MotionKind::Exclusive;
        m.valid = true;
        const Range range = rangeOf(m, cur, m_cmdPending.op, false);
        recordJump(cur);
        applyOperator(m_cmdPending.op, range, m_cmdPending.reg, 1, false);
        Command recorded = m_cmdPending;
        recorded.keys = u"n"_s; // the repeat goes to the next match
        recorded.all = m_cmdPending.op + (forward == m_shared->lastSearchForward ? u"n"_s : u"N"_s);
        if (m_cmdPending.op == u"c") {
            m_insertCommand = recorded;
            m_insertCount = 1;
            m_insertRecords = true;
        } else if (m_cmdPending.op != u"y") {
            recordChange(recorded, false);
        }
        return;
    }
    recordJump(cur);
    moveTo(p);
}

// --- Ex commands -------------------------------------------------------------------------------

bool Engine::parseLineAddress(const QString &text, int &i, int &line)
{
    skipBlanks(text, i);
    const Position cur = m_buffer->cursor();
    bool have = false;
    if (i < text.size()) {
        const QChar c = text[i];
        if (isAsciiDigit(c)) {
            line = readNumber(text, i) - 1;
            have = true;
        } else if (c == u'.') {
            line = cur.line;
            ++i;
            have = true;
        } else if (c == u'$') {
            line = lastLine();
            ++i;
            have = true;
        } else if (c == u'\'' && i + 1 < text.size()) {
            Position p;
            if (!markPosition(text[i + 1], p)) {
                setMessage(Message::MarkNotSet, QString(text[i + 1]));
                return false;
            }
            line = p.line;
            i += 2;
            have = true;
        }
    }
    // Offsets: +N -N (a bare + or - is 1).
    for (;;) {
        skipBlanks(text, i);
        if (i >= text.size() || (text[i] != u'+' && text[i] != u'-'))
            break;
        const int sign = text[i] == u'+' ? 1 : -1;
        ++i;
        int n = 1;
        if (i < text.size() && isAsciiDigit(text[i]))
            n = readNumber(text, i);
        if (!have) {
            line = cur.line;
            have = true;
        }
        line += sign * n;
    }
    return have;
}

bool Engine::parseLineRange(const QString &text, int &i, int &first, int &last, bool &given)
{
    given = false;
    const int cur = m_buffer->cursor().line;
    first = last = cur;
    skipBlanks(text, i);
    if (i < text.size() && text[i] == u'%') {
        first = 0;
        last = lastLine();
        given = true;
        ++i;
        return true;
    }
    int a = cur;
    const int before = i;
    const bool haveA = parseLineAddress(text, i, a);
    if (m_message == Message::MarkNotSet)
        return false;
    if (haveA) {
        first = last = a;
        given = true;
    } else {
        i = before;
    }
    skipBlanks(text, i);
    if (i < text.size() && (text[i] == u',' || text[i] == u';')) {
        ++i;
        int b = cur;
        if (!parseLineAddress(text, i, b)) {
            if (m_message == Message::MarkNotSet)
                return false;
            b = cur;
        }
        if (!haveA)
            first = cur;
        last = b;
        given = true;
    }
    if (given && (first < 0 || last < 0 || first > lastLine() || last > lastLine())) {
        setMessage(Message::InvalidRange);
        return false;
    }
    if (first > last)
        std::swap(first, last);
    return true;
}

void Engine::runExCommand(const QString &input)
{
    QString text = input.trimmed();
    while (text.startsWith(u':'))
        text = text.mid(1).trimmed();
    if (text.isEmpty())
        return;
    int i = 0;
    int first = 0, last = 0;
    bool given = false;
    if (!parseLineRange(text, i, first, last, given))
        return;
    skipBlanks(text, i);
    // The command's name: letters, or one of the signs.
    int nameEnd = i;
    while (nameEnd < text.size() && text[nameEnd].isLetter() && text[nameEnd].unicode() < 0x80)
        ++nameEnd;
    QString name = text.mid(i, nameEnd - i);
    if (name.isEmpty() && i < text.size() && (text[i] == u'>' || text[i] == u'<' || text[i] == u'&')) {
        nameEnd = i + 1;
        while (nameEnd < text.size() && text[nameEnd] == text[i])
            ++nameEnd;
        name = text.mid(i, nameEnd - i);
    }
    bool bang = false;
    if (nameEnd < text.size() && text[nameEnd] == u'!') {
        bang = true;
        ++nameEnd;
    }
    const QString args = text.mid(nameEnd).trimmed();
    const auto is = [&](const QString &shortest, const QString &full) {
        return name.size() >= shortest.size() && full.startsWith(name) && name.startsWith(shortest);
    };

    if (name.isEmpty()) {
        if (!given) {
            setMessage(Message::NotAnEditorCommand, text);
            return;
        }
        // :N — that line.
        recordJump(m_buffer->cursor());
        moveTo(firstNonBlank(std::clamp(last, 0, lastLine())));
        return;
    }
    // :s/…/…/ (also :s#…#…#: any delimiter that is no letter, digit, blank, " or |).
    if (name == u"s" || is(u"s"_s, u"substitute"_s)) {
        substitute(first, last, text.mid(i + int(name.size())));
        return;
    }
    if (name == u"w" || is(u"w"_s, u"write"_s) || name == u"wa" || is(u"wa"_s, u"wall"_s) || name == u"up"
        || is(u"up"_s, u"update"_s)) {
        setMessage(m_buffer->save() ? Message::Saved : Message::NotSaved);
        return;
    }
    if (name == u"q" || is(u"q"_s, u"quit"_s) || name == u"qa" || is(u"qa"_s, u"qall"_s) || is(u"clo"_s, u"close"_s)) {
        m_buffer->quit(bang);
        return;
    }
    if (name == u"wq" || name == u"x" || is(u"x"_s, u"xit"_s) || is(u"exi"_s, u"exit"_s) || name == u"wqa"
        || name == u"xa" || is(u"wqa"_s, u"wqall"_s) || is(u"xa"_s, u"xall"_s)) {
        m_buffer->save();
        m_buffer->quit(bang);
        return;
    }
    if (is(u"noh"_s, u"nohlsearch"_s))
        return;
    if (name == u"g" || is(u"g"_s, u"global"_s) || name == u"v" || is(u"v"_s, u"vglobal"_s)) {
        globalCommand(first, last, given, bang || name.startsWith(u'v'), text.mid(nameEnd).trimmed());
        return;
    }
    if (is(u"norm"_s, u"normal"_s)) {
        QString keys = text.mid(nameEnd);
        while (keys.startsWith(u' ') || keys.startsWith(u'\t'))
            keys.remove(0, 1);
        normalCommand(first, last, given, keys);
        return;
    }
    if (name == u"d" || is(u"d"_s, u"delete"_s) || name == u"y" || is(u"y"_s, u"yank"_s)) {
        QChar reg;
        QString rest = args;
        if (!rest.isEmpty() && !isAsciiDigit(rest[0]) && Shared::isWritable(rest[0])) {
            reg = rest[0];
            rest = rest.mid(1).trimmed();
        }
        if (!rest.isEmpty() && isAsciiDigit(rest[0])) { // :d 3 — three lines from the last one
            int j = 0;
            const int n = readNumber(rest, j);
            first = last;
            last = std::min(lastLine(), first + std::max(1, n) - 1);
        }
        Range r;
        r.from = Position{first, 0};
        r.to = Position{last, 0};
        r.linewise = true;
        r.valid = true;
        applyOperator(name.startsWith(u'd') ? u"d"_s : u"y"_s, r, reg, 1, false);
        return;
    }
    if (name.startsWith(u'>') || name.startsWith(u'<')) {
        beginChange();
        m_buffer->shiftLines(first, last, name.startsWith(u'>') ? int(name.size()) : -int(name.size()));
        endChange();
        moveTo(firstNonBlank(first));
        return;
    }
    if (name == u"j" || is(u"j"_s, u"join"_s)) {
        moveTo(Position{first, 0});
        join(std::max(2, last - first + 1), !bang);
        moveTo(firstNonBlank(first)); // (an Ex command's place, as Vim's :join)
        return;
    }
    if (name == u"u" || is(u"u"_s, u"undo"_s)) {
        undo(1, false);
        return;
    }
    if (is(u"red"_s, u"redo"_s)) {
        undo(1, true);
        return;
    }
    if (name == u"&" || name == u"&&") {
        substitute(first, last, {});
        return;
    }
    setMessage(Message::NotAnEditorCommand, text);
}

void Engine::substitute(int first, int last, const QString &args)
{
    const SubstituteCommand command = substituteCommandOf(args, *m_shared);
    if (command.pattern.isEmpty()) {
        setMessage(Message::PatternNotFound, QString());
        return;
    }
    m_shared->lastSearch = command.pattern;
    const SubstituteFlags how = substituteFlags(command.flags);
    const std::optional<Pattern> compiled = compiledPattern(how.casePrefix + command.pattern);
    if (!compiled)
        return;
    if (!how.countOnly)
        beginChange();
    const Substitution done = substituteLines(first, last, *compiled, command.replacement, how.global, how.countOnly);
    if (!how.countOnly)
        endChange();
    if (done.count == 0) {
        setMessage(Message::PatternNotFound, command.pattern);
        return;
    }
    // (No change for `.`: Vim repeats no command line, `&` included.)
    if (!how.countOnly)
        moveTo(firstNonBlank(std::min(done.lastLine + done.addedLines, lastLine())));
    setMessage(Message::Substituted, command.pattern, done.count, done.lines);
}

Engine::Substitution Engine::substituteLines(int first, int last, const Pattern &pattern, const QString &replacement,
                                             bool global, bool countOnly)
{
    Substitution done;
    for (int l = last; l >= first; --l) {
        const QString s = lineText(l);
        const QList<Pattern::Match> matches = substituteMatches(pattern, s, global);
        if (matches.isEmpty())
            continue;
        done.count += int(matches.size());
        ++done.lines;
        if (done.lastLine < 0)
            done.lastLine = l;
        if (countOnly)
            continue;
        // Only the changed part of the line is replaced.
        const QString changed = replacedPart(s, matches, replacement);
        done.addedLines += int(changed.count(u'\n'));
        if (!m_buffer->replace(Position{l, matches.first().start}, Position{l, matches.last().end}, changed)) {
            setMessage(Message::ReadOnly);
            break;
        }
    }
    return done;
}

void Engine::globalCommand(int first, int last, bool given, bool invert, const QString &args)
{
    if (m_inGlobal) {
        setMessage(Message::NotAnEditorCommand, u"global"_s);
        return;
    }
    const std::optional<PatternCommand> parsed = patternCommandOf(args, m_shared->lastSearch);
    if (!parsed) {
        setMessage(Message::NotAnEditorCommand, args);
        return;
    }
    if (parsed->pattern.isEmpty()) {
        setMessage(Message::PatternNotFound, QString());
        return;
    }
    m_shared->lastSearch = parsed->pattern;
    const std::optional<Pattern> compiled = compiledPattern(parsed->pattern);
    if (!compiled)
        return;
    if (!given) {
        first = 0;
        last = lastLine();
    }
    // The matching lines are marked first, then each one gets the command (a line a command removed
    // is gone from the list; the lines it moves are followed).
    int lastMatch = -1;
    const QList<QVariant> marked = markedLines(first, last, *compiled, invert, lastMatch);
    if (marked.isEmpty()) {
        setMessage(Message::PatternNotFound, parsed->pattern);
        return;
    }
    const QString command = parsed->rest.trimmed();
    if (command.isEmpty()) {
        // :g/text/ prints the lines: the caret goes to the last one.
        recordJump(m_buffer->cursor());
        moveTo(firstNonBlank(lastMatch));
        return;
    }
    runOnMarked(marked, command);
}

QList<QVariant> Engine::markedLines(int first, int last, const Pattern &pattern, bool invert, int &lastMatch) const
{
    QList<QVariant> marked;
    for (int l = first; l <= last; ++l) {
        if (pattern.find(lineText(l)).has_value() != invert) {
            marked.append(m_buffer->lineAnchor(l));
            lastMatch = l;
        }
    }
    return marked;
}

void Engine::runOnMarked(const QList<QVariant> &marked, const QString &command)
{
    const QScopedValueRollback<bool> inGlobal(m_inGlobal, true);
    m_buffer->beginChange(); // the whole of it is one step of undo
    for (const QVariant &anchor : marked) {
        const int line = m_buffer->lineOfAnchor(anchor);
        if (line < 0 || line > lastLine())
            continue;
        m_buffer->setCursor(Position{line, 0});
        clearMessage();
        runExCommand(command);
        if (m_message == Message::NotAnEditorCommand || m_message == Message::InvalidRange)
            break;
    }
    m_buffer->endChange();
    m_buffer->setCursor(clampNormal(m_buffer->cursor()));
}

void Engine::normalCommand(int first, int last, bool given, const QString &keys)
{
    if (keys.isEmpty()) {
        setMessage(Message::NotAnEditorCommand, u"normal"_s);
        return;
    }
    const QList<Key> played = keysFromNotation(keys);
    if (!given) {
        first = last = m_buffer->cursor().line;
    }
    m_buffer->beginChange();
    // Line numbers as Vim has them: the range is counted once, whatever the keys do to the text.
    for (int l = first; l <= last && l <= lastLine(); ++l) {
        m_buffer->setCursor(Position{l, 0});
        runKeysNow(played);
    }
    m_buffer->endChange();
    if (m_mode == Mode::Normal)
        m_buffer->setCursor(clampNormal(m_buffer->cursor()));
}

} // namespace brulion::vim
