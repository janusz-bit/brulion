// vim::Pattern — Vim's search patterns for `/` `?` `:s` `:g` (docs/UI.md "Vim mode"), in Vim's
// "magic" syntax, matched within one line:
//
//   .  [abc] [^a-z] []x] [\]x]   any character, a class (ranges, negated, a literal ] first or \])
//   *  \+  \=  \?  \{n,m} \{n} \{n,} \{,m} \{}   repeats, greedy; \{-n,m} \{-} … the fewest
//   \(…\)  \%(…\)  \|            a group (\1–\9, at most 9) and one that keeps nothing; alternatives
//   ^ (first)  $ (last)  \< \>   the line's start and end (elsewhere they are the characters),
//                                a word's start and end
//   \s \S \d \D \w \W \a \A \l \L \u \U \x \X \h \H   classes (ASCII as in Vim, \w also letters of
//                                any language: Polish words are words)
//   \t \e \r \n  \. \* \[ \] \~ \/ \\ \^ \$   escaped characters
//   \c \C                        ignore case / match case (else smart case: a capital letter in the
//                                pattern — not one after a backslash — matches case)
//
// The pattern is compiled into instructions run by a Pike VM: every thread advances together over
// the line, one step per character, so the time is linear in the line's length times the pattern's
// size — a pattern from a note (`:g` in a macro, a shared extension) never hangs the editor as a
// backtracking engine's (\(a*\)*b) can. The leftmost match wins, among its threads the first by
// Vim's priority (greedy before lazy, the first alternative first), as Vim's own engine chooses.
// A pattern is at most 1000 characters and 4096 instructions; what Vim has beyond this list
// (\v \V \zs \%[ \@= …) is refused with the reason, never matched as text.
#pragma once

#include <QList>
#include <QString>

#include <array>
#include <optional>

namespace brulion::vim {

namespace detail {
struct Thread;
struct Machine;
} // namespace detail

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
    /// Whether the pattern ignores case (\c, or smart case without a capital).
    bool ignoresCase() const { return m_ignoreCase; }

    static constexpr int MaxLength = 1000;
    static constexpr int MaxInstructions = 4096;

    enum class Op : quint8 { Char, Any, Class, Split, Jump, Save, LineStart, LineEnd, WordStart, WordEnd, Match };
    struct Range {
        char32_t first;
        char32_t last;
    };
    struct Instruction {
        Op op = Op::Match;
        char32_t ch = 0;  ///< Char
        int x = 0, y = 0; ///< Split (x first), Jump (x), Save (x: the slot), Class (y: the set)
    };
    struct Set {
        QList<Range> ranges;
        QList<char> named; ///< 's' 'd' 'w' 'a' 'l' 'u' 'x' 'h' (upper case: negated) inside it
        bool negated = false;
    };

private:
    std::optional<Match> run(const QString &line, int from) const;
    /// Whether instruction `i` (a character, any, a class) takes `c`.
    bool takes(const Instruction &i, char32_t c) const;
    bool inSet(const Set &set, char32_t c) const;
    bool sameChar(char32_t a, char32_t b) const;
    static bool hasChar(const Set &set, char32_t c);
    static Match matchOf(const std::array<int, 20> &saves);
    /// One character's step of the VM: the threads of `current` that take `c` (none: the line's end)
    /// into `next`, the first to reach the match into `matched`.
    void stepThreads(detail::Machine &m, const QList<detail::Thread> &current, QList<detail::Thread> &next,
                     std::optional<char32_t> c, int after, std::optional<std::array<int, 20>> &matched) const;

    QList<Instruction> m_program;
    QList<Set> m_sets;
    bool m_ignoreCase = false;
    friend class PatternCompiler;
};

} // namespace brulion::vim
