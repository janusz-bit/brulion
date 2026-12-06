// FSRS-6's parameters fitted to one's own reviews (docs/SYNTAX.md §15 "Fitting the parameters"):
// the flashcards' review log (Fiszki/Powtórki …, Flashcards/Reviews …) read back, each card's
// reviews replayed through FSRS-6 as the built-in flashcards extension schedules them
// (src/core/extensions/builtin/fiszki.luau, a port of py-fsrs), and the 21 parameters moved to
// predict the recalls and lapses better: the mean log loss of the recall predicted at each review a
// day or more after the last, minimised by Adam with exact gradients (forward-mode, dual numbers),
// the parameters kept inside fsrs-rs's bounds, with a weak pull towards where they started so a
// short log moves them little. Pure and GUI-free; the log comes from anywhere (a sync), so a line
// that is none is skipped and the sizes are bounded.
//
// A facade over Rust (brulion-fsrsfit, docs/RUST.md): the formulas, the log's reader and the fit are
// there; this header's API is the C++ users'.
#pragma once

#include <QList>
#include <QString>
#include <QStringView>

#include <array>

namespace brulion::fsrsfit {

constexpr int ParamCount = 21;
using Weights = std::array<double, ParamCount>; ///< the papers' w0 … w20

/// py-fsrs 6.3.3's (and fsrs-rs's) default parameters.
const Weights &defaultWeights();
/// `w` inside fsrs-rs's bounds (its parameter clipper for FSRS-6; a NaN is the default's value).
Weights clipped(const Weights &w);

/// A card's memory in FSRS: its stability (days to fall to 90 % recall) and difficulty (1 … 10).
struct Memory {
    double stability = 0;
    double difficulty = 0;
};
/// The memory after a grade `days` whole days after the last review (`before` null: the card's
/// first review), as the flashcards extension's FSRS-6 computes it.
Memory next(const Weights &w, const Memory *before, int grade, double days);
/// The probability of recall `days` after a review that left `stability`.
double retrievability(const Weights &w, double days, double stability);

/// One grade of the review log.
struct Review {
    QString card;      ///< what names the card: its id (`<!--id-->` at the line's end), else its words
    qint64 minute = 0; ///< local wall-clock minutes (only their differences count)
    int grade = 0;     ///< 1 Again, 2 Hard, 3 Good, 4 Easy
    int state = 0;     ///< the card's state before it: 0 new, 1 learning, 2 review, 3 relearning
    friend bool operator==(const Review &, const Review &) = default;
};

/// Is `path` (a vault path) a page of the review log — `Fiszki/Powtórki 2026-11.md`,
/// `Flashcards/Reviews 2026-11.md` — whichever language the notebook writes?
bool isLogPath(QStringView path);

/// The reviews of a review-log page's text (docs/SYNTAX.md "The review log"), in its order:
/// `- 2026-11-20 18:30 dobrze · nowa · Stolica Peru <!--3fa2b1c0-->`, Polish or English words.
QList<Review> parseLog(QStringView text);

struct Options {
    int iterations = 300; ///< Adam's steps over the whole log
    double learningRate = 0.04;
    int minReviews = 64;      ///< scored reviews (a day or more after the last) needed to fit at all
    int maxReviews = 200'000; ///< the log's newest are used beyond it
};

struct Result {
    Weights weights{};     ///< the fitted parameters, or the start's when not `fitted`
    bool fitted = false;   ///< false: too few reviews, or no better than the start
    int cards = 0;         ///< cards whose reviews start with their first (a new card's)
    int reviews = 0;       ///< reviews scored (a day or more after the card's last)
    double lossBefore = 0; ///< the mean log loss with the start's parameters
    double lossAfter = 0;  ///< … with the fitted ones (= lossBefore when not fitted)
};

/// The parameters that predict `log`'s recalls best, from `start`. Only the cards whose first
/// review in the log is a new card's are replayed (a card reviewed before the log began has a
/// state the log does not tell); same-day reviews move the state by FSRS's short-term formula and
/// are not scored.
Result fit(const QList<Review> &log, const Weights &start = defaultWeights(), const Options &options = {});

/// The mean log loss of `w` over `log`'s scored reviews (0 when there are none).
double logLoss(const QList<Review> &log, const Weights &w);

} // namespace brulion::fsrsfit
