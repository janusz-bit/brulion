// vim::Pattern — Vim's search patterns for `/` `?` `:s` `:g` (docs/UI.md "Vim mode"), in Vim's
// "magic" syntax, matched within one line:
//
//   .  [abc] [^a-z] []x] [\]x]   any character, a class (ranges, negated, a literal ] first or \])
//   *  \+  \=  \?  \{n,m} \{n} \{n,} \{,m} \{}   repeats, greedy; \{-n,m} \{-} … the fewest
//   \(…\)  \%(…\)  \|            a group (\1–\9, at most 9) and one that keeps nothing; alternatives
//   ^ (first)  $ (last)  \< \>   the line's start and end (elsewhere they are the characters),
//                                a word's start and end
//   \s \S \d \D \w \W \a \A \l \L \u \U \x \X \h \H   classes (ASCII as in Vim, \w and \< \> the
//                                word characters of isWordCharacter(): Polish words are words)
//   \t \e \r  \. \* \[ \] \~ \/ \\ \^ \$   escaped characters (\n and \_x, which would match over a
//                                line break, are refused)
//   \c \C                        ignore case / match case (else smart case: a capital letter in the
//                                pattern — not one after a backslash — matches case)
//   \zs \ze                      where the match starts / ends (what is around them must match)
//   \@= \@! \@<= \@<! \&          the atom before them matches (or not) ahead / behind, without
//                                taking it (not one inside another); a\&b: b where a matches too
//   \%[abc]                      as many of a, b, c in turn as there are
//   \v \m \M \V                  very magic, magic, nomagic, very nomagic from there on (read by
//                                turning the pattern into the magic syntax first)
//
// The pattern is compiled into instructions run by a Pike VM: every thread advances together over
// the line, one step per character, so the time is linear in the line's length times the pattern's
// size — a pattern from a note (`:g` in a macro, a shared extension) never hangs the editor as a
// backtracking engine's (\(a*\)*b) can. The leftmost match wins, among its threads the first by
// Vim's priority (greedy before lazy, the first alternative first), as Vim's own engine chooses.
// A pattern is at most 1000 characters and 4096 instructions; what Vim has beyond this list
// (\@> \%d123 \{-} … ) is refused with the reason, never matched as text.
#pragma once

#include <QBitArray>
#include <QList>
#include <QString>

#include <array>
#include <memory>
#include <optional>
#include <utility>

namespace brulion::vim {

namespace detail {
struct Thread;
struct Machine;
} // namespace detail

/// Whether `c` belongs to a word — of `w` `b` `e`, `*`, `\<` `\>` and `\w`: a letter or a digit of any
/// language, `_`, a combining mark (a decomposed "ż" is one word) or a character beyond the BMP (an
/// emoji, or half of one, goes with the word it stands in).
bool isWordCharacter(char32_t c);

class Pattern {
public:
    /// A match in a line: [start, end) and the groups' spans ({-1, -1} a group that matched
    /// nothing).
    struct Match {
        int start = -1;
        int end = -1;
        std::array<std::pair<int, int>, 10> groups{}; ///< [0] the whole match, [1]–[9] the groups

        /// Group `n`'s text in `line` ("" unmatched or out of 0–9).
        QString text(const QString &line, int n) const;
    };

    /// The pattern compiled; nullopt with `error` saying why it is refused.
    static std::optional<Pattern> compile(const QString &pattern, QString *error = nullptr);

    /// The leftmost match starting at or after `from` (a column of `line`).
    std::optional<Match> find(const QString &line, int from = 0) const;
    /// The last match starting before `before`, of the matches one after another from the line's
    /// start — each looked for where the last one ended, as Vim's backward search takes them
    /// ('cpoptions' c): "aa" in "aaa" before 3 is the one at 0.
    std::optional<Match> findLast(const QString &line, int before) const;
    /// The first match starting after `after`, of the same matches one after another (Vim's
    /// forward search): on the 1 of "12", \d\+ goes on past the 2.
    std::optional<Match> findAfter(const QString &line, int after) const;
    /// Whether the pattern ignores case (\c, or smart case without a capital).
    bool ignoresCase() const { return m_ignoreCase; }

    static constexpr int MaxLength = 1000;
    static constexpr int MaxInstructions = 4096;

    enum class Op : quint8 { Char, Any, Class, Split, Jump, Save, LineStart, LineEnd, WordStart, WordEnd, Look, Match };
    struct Range {
        char32_t first;
        char32_t last;
    };
    struct Instruction {
        Op op = Op::Match;
        char32_t ch = 0;  ///< Char
        int x = 0, y = 0; ///< Split (x first), Jump (x), Save (x: the slot), Class (y: the set), Look (x)
    };
    struct Set {
        QList<Range> ranges;
        QList<char> named; ///< 's' 'd' 'w' 'a' 'l' 'u' 'x' 'h' (upper case: negated) inside it
        bool negated = false;
    };

    /// A lookaround (\@= \@! \@<= \@<!, and \&'s branches): its own program — behind: the atom's,
    /// ahead: the atom's reversed, run over the line reversed —, and whether it is negated.
    struct Look {
        std::shared_ptr<const Pattern> pattern;
        bool behind = false;
        bool negate = false;
    };

    /// Where look `index` holds in `line` (a bit for each position, the line's end included; a
    /// negated one where its atom does not match): in one run over the line, so a lookaround
    /// costs the line's length times its size.
    QBitArray lookBits(int index, const QString &line) const;

private:
    std::optional<Match> run(const QString &line, int from) const;
    /// The positions some match of this program ends at, starting anywhere (one run).
    QBitArray matchEnds(const QString &line) const;
    /// The match after `m` of the matches one after another: looked for where `m` ended (an empty
    /// one: a character on); none at the line's end.
    std::optional<Match> nextInTurn(const QString &line, const Match &m) const;
    /// The matches one after another from the line's start, split at `column`: the last one starting
    /// before it, the first one starting at or after it.
    std::pair<std::optional<Match>, std::optional<Match>> aroundInTurn(const QString &line, int column) const;
    /// Whether `c` is in the set's ranges (`ranges`) or its named classes, which keep their case.
    static bool inRanges(const Set &set, char32_t c);
    static bool inNamedOf(const Set &set, char32_t c);
    /// Whether instruction `i` (a character, any, a class) takes `c`.
    bool takes(const Instruction &i, char32_t c) const;
    bool inSet(const Set &set, char32_t c) const;
    bool sameChar(char32_t a, char32_t b) const;
    static Match matchOf(const std::array<int, 22> &saves);
    /// One character's step of the VM: the threads of `current` that take `c` (none: the line's end)
    /// into `next`, the first to reach the match into `matched`.
    void stepThreads(detail::Machine &m, const QList<detail::Thread> &current, QList<detail::Thread> &next,
                     std::optional<char32_t> c, int after, std::optional<std::array<int, 22>> &matched) const;

    QList<Instruction> m_program;
    QList<Set> m_sets;
    QList<Look> m_looks;
    bool m_ignoreCase = false;
    friend class PatternCompiler;
};

} // namespace brulion::vim
