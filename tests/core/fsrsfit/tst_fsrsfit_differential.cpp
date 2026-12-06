// Differential test of fsrsfit (docs/RUST.md R6): the C++ implementation as it was before the module
// moved (OldCpp below, a frozen copy: it stays the oracle) against the Rust one (brulion-fsrsfit over
// the bridge) and against fsrsfit/fsrsfit.h — the facade — on tst_fsrsfit's rows and generated input:
// review-log lines of every shape (words in both languages, dates and times that are none, other
// bullets and spaces, ids, Polish text), the formulas over a grid of memories, grades and intervals,
// parameters inside and outside the bounds, and fits of simulated learners, of too short and hostile
// logs. Numbers are compared to 1e-9 (the fits to 1e-6): the same operations in the same order, but
// two compilers and two libms.
#include "bridge/qstring.h"
#include "brulion-bridge/fsrsfit.rs.h"
#include "differential.h"
#include "fsrsfit/fsrsfit.h"

#include <QDate>
#include <QDebug>
#include <QHash>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QTest>
#include <QTime>

#include <algorithm>
#include <array>
#include <cmath>
#include <optional>
#include <random>
#include <string_view>

using namespace Qt::StringLiterals;
using namespace brulion;

namespace OldCpp {

using brulion::fsrsfit::Memory;
using brulion::fsrsfit::Options;
using brulion::fsrsfit::ParamCount;
using brulion::fsrsfit::Result;
using brulion::fsrsfit::Review;
using brulion::fsrsfit::Weights;

// (Declared before the helpers below that use it, as the header did.)
Weights clipped(const Weights &w);

namespace {

constexpr double SMin = 0.001;
constexpr qint64 MinutesADay = 1440;

/// fsrs-rs's bounds of FSRS-6's parameters (its parameter clipper with one relearning step and
/// short-term scheduling on, as the extension schedules).
constexpr std::array<std::pair<double, double>, ParamCount> Bounds{{
        {SMin, 100},   {SMin, 100}, {SMin, 100}, {SMin, 100},  {1, 10},    {0.001, 4},    {0.001, 4},
        {0.001, 0.75}, {0, 4.5},    {0, 0.8},    {0.001, 3.5}, {0.001, 5}, {0.001, 0.25}, {0.001, 0.9},
        {0, 4},        {0, 1},      {1, 6},      {0, 2},       {0, 2},     {0.01, 0.8},   {0.1, 0.8},
}};

// ---- forward-mode derivatives -------------------------------------------------------------------

/// A number with its derivatives by the 21 parameters.
struct Dual {
    double v = 0;
    std::array<double, ParamCount> d{};

    Dual() = default;
    Dual(double value) : v(value) { } // NOLINT: constants mix with duals
};

/// The number `value` whose derivatives are ka a' + kb b'.
Dual linear(double value, const Dual &a, double ka, const Dual &b, double kb)
{
    Dual r(value);
    for (int i = 0; i < ParamCount; ++i)
        r.d[i] = ka * a.d[i] + kb * b.d[i];
    return r;
}
/// f(a) with f'(a) = `slope`.
Dual chain(const Dual &a, double value, double slope)
{
    return linear(value, a, slope, Dual(), 0);
}
Dual operator+(const Dual &a, const Dual &b)
{
    return linear(a.v + b.v, a, 1, b, 1);
}
Dual operator-(const Dual &a, const Dual &b)
{
    return linear(a.v - b.v, a, 1, b, -1);
}
Dual operator-(const Dual &a)
{
    return chain(a, -a.v, -1);
}
Dual operator*(const Dual &a, const Dual &b)
{
    return linear(a.v * b.v, a, b.v, b, a.v);
}
Dual operator/(const Dual &a, const Dual &b)
{
    return a * chain(b, 1 / b.v, -1 / (b.v * b.v));
}

double value(double x)
{
    return x;
}
double value(const Dual &x)
{
    return x.v;
}

// The scalar functions FSRS needs, for doubles and duals alike.
double expOf(double x)
{
    return std::exp(x);
}
Dual expOf(const Dual &x)
{
    const double e = std::exp(x.v);
    return chain(x, e, e);
}
double logOf(double x)
{
    return std::log(x);
}
Dual logOf(const Dual &x)
{
    return chain(x, std::log(x.v), 1 / x.v);
}
/// a^b for a > 0.
template<typename T>
T powOf(const T &a, const T &b)
{
    return expOf(b * logOf(a));
}
template<typename T>
T maxOf(const T &a, const T &b)
{
    return value(a) >= value(b) ? a : b;
}
template<typename T>
T minOf(const T &a, const T &b)
{
    return value(a) <= value(b) ? a : b;
}
template<typename T>
T clampOf(const T &x, double lo, double hi)
{
    return maxOf(minOf(x, T(hi)), T(lo));
}

// ---- FSRS-6 (the extension's port of py-fsrs 6.3.3) ----------------------------------------------

template<typename T>
struct Model {
    const std::array<T, ParamCount> &w;
    T decay = -w[20];
    T factor = powOf(T(0.9), T(1) / decay) - T(1);
    T easyDifficulty = initialDifficulty(4); // (the mean difficulty reverts to)

    T recall(const T &days, const T &s) const { return powOf(T(1) + factor * days / s, decay); }
    T clampS(const T &s) const { return maxOf(s, T(SMin)); }
    T initialDifficulty(int g) const { return w[4] - expOf(w[5] * T(g - 1)) + T(1); }
    T shortTerm(const T &s, int g) const
    {
        T inc = expOf(w[17] * (T(g - 3) + w[18])) * powOf(s, -w[19]);
        if (g >= 2)
            inc = maxOf(inc, T(1));
        return clampS(s * inc);
    }
    T nextDifficulty(const T &d, int g) const
    {
        const T delta = -(w[6] * T(g - 3));
        const T damped = d + (T(10) - d) * delta / T(9);
        return clampOf(w[7] * easyDifficulty + (T(1) - w[7]) * damped, 1, 10);
    }
    T forget(const T &d, const T &s, const T &r) const
    {
        const T longTerm = w[11] * powOf(d, -w[12]) * (powOf(s + T(1), w[13]) - T(1)) * expOf((T(1) - r) * w[14]);
        return minOf(longTerm, s / expOf(w[17] * w[18]));
    }
    T remembered(const T &d, const T &s, const T &r, int g) const
    {
        const T hard = g == 2 ? w[15] : T(1);
        const T easy = g == 4 ? w[16] : T(1);
        return s
               * (T(1)
                  + expOf(w[8]) * (T(11) - d) * powOf(s, -w[9]) * (expOf((T(1) - r) * w[10]) - T(1)) * hard * easy);
    }
};

template<typename T>
struct State {
    T s;
    T d;
};

/// The state after grade `g` `days` whole days after `before` (null: the card's first review).
template<typename T>
State<T> step(const Model<T> &m, const State<T> *before, int g, double days)
{
    if (!before)
        return {m.clampS(m.w[g - 1]), clampOf(m.initialDifficulty(g), 1, 10)};
    const T d = m.nextDifficulty(before->d, g);
    if (days < 1)
        return {m.shortTerm(before->s, g), d};
    const T r = m.recall(T(days), before->s);
    const T s = g == 1 ? m.forget(before->d, before->s, r) : m.remembered(before->d, before->s, r, g);
    return {m.clampS(s), d};
}

// ---- the log replayed ----------------------------------------------------------------------------

/// One card's reviews in time order, its first a new card's.
struct Sequence {
    QList<int> grades;
    QList<double> days; ///< whole days since the review before (0 for the first)
};

struct Prepared {
    QList<Sequence> cards;
    int scored = 0;
};

/// The newest `maxReviews` reviews of `log` (all for −1) with a grade, oldest first.
QList<Review> newest(const QList<Review> &log, int maxReviews)
{
    QList<Review> sorted;
    for (const Review &r : log) {
        if (r.grade >= 1 && r.grade <= 4)
            sorted.append(r);
    }
    std::stable_sort(sorted.begin(), sorted.end(),
                     [](const Review &a, const Review &b) { return a.minute < b.minute; });
    if (maxReviews >= 0 && sorted.size() > maxReviews)
        sorted.remove(0, sorted.size() - maxReviews);
    return sorted;
}

/// `reviews` by card, each card's in their order, the cards in the order of their first.
QList<QList<const Review *>> byCard(const QList<Review> &reviews)
{
    QHash<QString, qsizetype> index;
    QList<QList<const Review *>> out;
    for (const Review &r : reviews) {
        auto it = index.constFind(r.card);
        if (it == index.cend()) {
            it = index.insert(r.card, out.size());
            out.append(QList<const Review *>());
        }
        out[*it].append(&r);
    }
    return out;
}

Sequence sequenceOf(const QList<const Review *> &reviews)
{
    Sequence seq;
    for (qsizetype i = 0; i < reviews.size(); ++i) {
        const qint64 gap = i == 0 ? 0 : reviews.at(i)->minute - reviews.at(i - 1)->minute;
        seq.grades.append(reviews.at(i)->grade);
        seq.days.append(double(gap / MinutesADay));
    }
    return seq;
}

Prepared prepare(const QList<Review> &log, int maxReviews)
{
    const QList<Review> reviews = newest(log, maxReviews);
    Prepared out;
    for (const QList<const Review *> &card : byCard(reviews)) {
        if (card.first()->state != 0)
            continue; // reviewed before the log began
        out.cards.append(sequenceOf(card));
        out.scored += int(std::count_if(out.cards.last().days.cbegin(), out.cards.last().days.cend(),
                                        [](double d) { return d >= 1; }));
    }
    return out;
}

/// The summed log loss of the scored reviews of `p` under `w`.
template<typename T>
T summedLoss(const Prepared &p, const std::array<T, ParamCount> &w)
{
    const Model<T> m{w};
    T sum(0);
    for (const Sequence &seq : p.cards) {
        State<T> state = step<T>(m, nullptr, seq.grades.first(), 0);
        for (qsizetype i = 1; i < seq.grades.size(); ++i) {
            const int g = seq.grades.at(i);
            const double days = seq.days.at(i);
            if (days >= 1) {
                const T r = clampOf(m.recall(T(days), state.s), 1e-6, 1 - 1e-6);
                sum = sum - (g > 1 ? logOf(r) : logOf(T(1) - r));
            }
            state = step<T>(m, &state, g, days);
        }
    }
    return sum;
}

double meanLoss(const Prepared &p, const Weights &w)
{
    return p.scored == 0 ? 0 : summedLoss<double>(p, w) / p.scored;
}

/// The objective Adam minimises: the mean loss and a weak pull towards `start`, its derivatives.
Dual objective(const Prepared &p, const Weights &w, const Weights &start)
{
    std::array<Dual, ParamCount> x;
    for (int i = 0; i < ParamCount; ++i) {
        x[i] = Dual(w[i]);
        x[i].d[i] = 1;
    }
    Dual total = summedLoss<Dual>(p, x) / Dual(p.scored);
    // As much as one review per parameter changed by its own size: a short log moves them little.
    Dual pull;
    for (int i = 0; i < ParamCount; ++i) {
        const Dual change = (x[i] - Dual(start[i])) / Dual(std::abs(start[i]) + 0.1);
        pull = pull + change * change;
    }
    return total + pull / Dual(p.scored);
}

// The log's words (both languages, as the extension reads them; lower case).
struct Word {
    std::u16string_view word;
    int value;
};
constexpr Word GradeWords[]{{u"again", 1},  {u"hard", 2},   {u"good", 3},  {u"easy", 4}, {u"znowu", 1},
                            {u"trudne", 2}, {u"dobrze", 3}, {u"łatwe", 4}, {u"latwe", 4}};
constexpr Word StateWords[]{{u"new", 0},   {u"learning", 1}, {u"review", 2},   {u"relearning", 3}, {u"nowa", 0},
                            {u"nauka", 1}, {u"powtórka", 2}, {u"powtorka", 2}, {u"ponowna", 3}};

/// The value of `word` (any case) in `words`, -1 for none.
template<std::size_t N>
int valueOf(const Word (&words)[N], const QString &word)
{
    const QString lower = word.toLower();
    for (const Word &w : words) {
        if (QStringView(w.word) == lower)
            return w.value;
    }
    return -1;
}

const QRegularExpression &logLine()
{
    static const QRegularExpression line(
            u"^\\s*[-*]\\s+(\\d{4})-(\\d\\d)-(\\d\\d) (\\d\\d?):(\\d\\d) ([^\\s·]+)\\s*·\\s*([^·]*?)\\s*·\\s*(.*?)\\s*$"_s);
    return line;
}

/// What names the card of a line's last part: the id in its closing comment, else its words.
QString cardOf(const QString &rest)
{
    static const QRegularExpression id(u"<!--\\s*([0-9A-Za-z_-]+)\\s*-->$"_s);
    const auto named = id.match(rest);
    return named.hasMatch() ? named.captured(1) : rest;
}

/// The review of a log line `m` matched, nullopt for none.
std::optional<Review> reviewOf(const QRegularExpressionMatch &m)
{
    const QDate date(m.captured(1).toInt(), m.captured(2).toInt(), m.captured(3).toInt());
    const QTime time(m.captured(4).toInt(), m.captured(5).toInt());
    const int grade = valueOf(GradeWords, m.captured(6));
    const int state = valueOf(StateWords, m.captured(7));
    const QString card = cardOf(m.captured(8));
    if (!date.isValid() || !time.isValid() || grade < 0 || state < 0 || card.isEmpty())
        return std::nullopt;
    return Review{card, date.toJulianDay() * MinutesADay + time.msecsSinceStartOfDay() / 60'000, grade, state};
}

/// Adam's moments (its usual betas).
struct Adam {
    double rate;
    std::array<double, ParamCount> m1{}, m2{};

    /// `w` moved against the gradient of `f` at step `t` (1, 2, …).
    Weights step(Weights w, const Dual &f, int t)
    {
        for (int i = 0; i < ParamCount; ++i) {
            // The first stabilities span 0.001 … 100 days: they move by their logarithm (a step is
            // a factor, as fast for 0.2 as for 50).
            const bool logScale = i < 4;
            const double raw = logScale ? f.d[i] * w[i] : f.d[i];
            const double g = std::isfinite(raw) ? raw : 0;
            m1[i] = 0.9 * m1[i] + 0.1 * g;
            m2[i] = 0.999 * m2[i] + 0.001 * g * g;
            const double mh = m1[i] / (1 - std::pow(0.9, t));
            const double vh = m2[i] / (1 - std::pow(0.999, t));
            const double move = rate * mh / (std::sqrt(vh) + 1e-8);
            w[i] = logScale ? w[i] * std::exp(-move) : w[i] - move;
        }
        return w;
    }
};

/// Adam from `from` over `p`'s objective, each step clipped to the bounds; the
/// best point seen.
Weights descend(const Prepared &p, const Weights &from, const Options &options)
{
    Weights w = from;
    Weights best = from;
    double bestObjective = objective(p, from, from).v;
    Adam adam{options.learningRate};
    for (int t = 1; t <= options.iterations; ++t) {
        const Dual f = objective(p, w, from);
        if (!std::isfinite(f.v))
            break;
        if (f.v < bestObjective) {
            bestObjective = f.v;
            best = w;
        }
        w = clipped(adam.step(w, f, t));
    }
    const double last = objective(p, w, from).v;
    return std::isfinite(last) && last < bestObjective ? w : best;
}

} // namespace

const Weights &defaultWeights()
{
    static constexpr Weights w{0.212,  1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001,  1.8722, 0.1666, 0.796,
                               1.4835, 0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542};
    return w;
}

Weights clipped(const Weights &w)
{
    Weights out;
    for (int i = 0; i < ParamCount; ++i)
        out[i] = std::isnan(w[i]) ? defaultWeights()[i] : std::clamp(w[i], Bounds[i].first, Bounds[i].second);
    return out;
}

Memory next(const Weights &w, const Memory *before, int grade, double days)
{
    const Model<double> m{w};
    const State<double> b = before ? State<double>{before->stability, before->difficulty} : State<double>{};
    const State<double> s = step<double>(m, before ? &b : nullptr, std::clamp(grade, 1, 4), days);
    return {s.s, s.d};
}

double retrievability(const Weights &w, double days, double stability)
{
    return Model<double>{w}.recall(days, stability);
}

bool isLogPath(QStringView path)
{
    static const QRegularExpression page(u"^(Fiszki/Powtórki|Flashcards/Reviews) \\d{4}-\\d\\d\\.md$"_s);
    return page.matchView(path).hasMatch();
}

QList<Review> parseLog(QStringView text)
{
    QList<Review> out;
    for (QStringView l : text.split(u'\n')) {
        const auto m = logLine().matchView(l);
        if (const std::optional<Review> r = m.hasMatch() ? reviewOf(m) : std::nullopt)
            out.append(*r);
    }
    return out;
}

double logLoss(const QList<Review> &log, const Weights &w)
{
    return meanLoss(prepare(log, -1), w);
}

Result fit(const QList<Review> &log, const Weights &start, const Options &options)
{
    const Weights from = clipped(start);
    const Prepared p = prepare(log, options.maxReviews);
    Result r;
    r.weights = from;
    r.cards = int(p.cards.size());
    r.reviews = p.scored;
    r.lossBefore = r.lossAfter = meanLoss(p, from);
    if (p.scored < std::max(1, options.minReviews))
        return r;
    const Weights best = descend(p, from, options);
    const double after = meanLoss(p, best);
    if (std::isfinite(after) && after < r.lossBefore) {
        r.weights = best;
        r.lossAfter = after;
        r.fitted = true;
    }
    return r;
}

} // namespace OldCpp

namespace {

namespace rsf = brulion::rs::fsrsfit;
using brulion::fsrsfit::ParamCount;
using brulion::fsrsfit::Review;
using brulion::fsrsfit::Weights;

constexpr qint64 Day = 1440;

QString carried(const QString &text)
{
    return QString::fromUtf8(bridge::utf8Of(text));
}

/// Numbers compared with a relative tolerance (NaN equals NaN, infinities their own sign) and a tag compared exactly.
struct Nums {
    QString tag;
    QList<double> values;
    double tolerance = 1e-9;

    Nums(const QString &tagOf, const QList<double> &valuesOf, double toleranceOf = 1e-9)
        : tag(tagOf), values(valuesOf), tolerance(toleranceOf)
    { }

    bool operator==(const Nums &other) const
    {
        if (tag != other.tag || values.size() != other.values.size())
            return false;
        const double tol = std::max(tolerance, other.tolerance);
        for (qsizetype i = 0; i < values.size(); ++i) {
            const double a = values.at(i);
            const double b = other.values.at(i);
            if (std::isnan(a) || std::isnan(b)) {
                if (std::isnan(a) != std::isnan(b))
                    return false;
            } else if (std::isinf(a) || std::isinf(b)) {
                if (a != b)
                    return false;
            } else if (std::abs(a - b) > tol * std::max({1.0, std::abs(a), std::abs(b)})) {
                return false;
            }
        }
        return true;
    }
};

QDebug operator<<(QDebug debug, const Nums &nums)
{
    QDebugStateSaver saver(debug);
    debug.noquote().nospace() << nums.tag << QStringLiteral(" [");
    for (const double v : nums.values)
        debug << QString::number(v, 'g', 17) << ' ';
    return debug << ']';
}

Nums nums(const Weights &w, const QString &tag = {}, double tolerance = 1e-9)
{
    Nums out{tag, {}, tolerance};
    for (const double x : w)
        out.values.append(x);
    return out;
}

Weights weightsOf(const rust::Vec<double> &list)
{
    Weights w{};
    for (std::size_t i = 0; i < list.size() && i < w.size(); ++i)
        w[i] = list[i];
    return w;
}

rust::Slice<const double> slice(const Weights &w)
{
    return rust::Slice<const double>(w.data(), w.size());
}

/// Review-log text: lines of every shape.
QList<QString> logTexts(int count)
{
    static const QStringList bullets = {u"- "_s,   u"- "_s, u"- "_s, u"* "_s, u"  - "_s,
                                        u"\t* "_s, u"– "_s, u" -"_s, u"-"_s,  u"- - "_s};
    static const QStringList dates = {u"2026-11-20"_s, u"2026-11-20"_s,  u"2026-11-20"_s, u"2025-01-05"_s,
                                      u"2024-02-29"_s, u"2026-02-30"_s,  u"2026-02-29"_s, u"0000-01-01"_s,
                                      u"0001-01-01"_s, u"9999-12-31"_s,  u"2026-13-01"_s, u"2026-1-01"_s,
                                      u"٢٠٢٦-11-20"_s, u"2026-11-20x"_s, u"20261120"_s,   u"2026/11/20"_s};
    static const QStringList spaces = {u" "_s, u" "_s, u" "_s, u"  "_s, u" "_s, u"\t"_s, u""_s};
    static const QStringList times = {u"18:30"_s, u"8:05"_s, u"08:05"_s, u"00:00"_s,  u"23:59"_s, u"24:00"_s,
                                      u"12:60"_s, u"7:5"_s,  u"٠٨:٠٥"_s, u"123:45"_s, u"1:234"_s, u"18.30"_s};
    static const QStringList grades = {u"dobrze"_s,   u"Dobrze"_s, u"DOBRZE"_s, u"łatwe"_s, u"ŁATWE"_s, u"latwe"_s,
                                       u"trudne"_s,   u"znowu"_s,  u"again"_s,  u"Hard"_s,  u"good"_s,  u"EASY"_s,
                                       u"świetnie"_s, u"good-"_s,  u"dob"_s,    u"ǅ"_s,     u"x"_s};
    static const QStringList states = {u"nowa"_s,    u"nauka"_s, u"powtórka"_s, u"POWTÓRKA"_s,  u"powtorka"_s,
                                       u"ponowna"_s, u"new"_s,   u"learning"_s, u"review"_s,    u"relearning"_s,
                                       u"stara"_s,   u"Nowa"_s,  u""_s,         u"nowa nauka"_s};
    static const QStringList cards = {u"Stolica Peru"_s,
                                      u"żółw"_s,
                                      u"Źdźbło trawy… <!--3fa2b1c0-->"_s,
                                      u"Peru <!---->"_s,
                                      u"<!-- x y -->"_s,
                                      u"<!--id-->  "_s,
                                      u"x <!-- a-b_C9 -->"_s,
                                      u"<!--a--> b"_s,
                                      u""_s,
                                      u" "_s,
                                      u"😀 zażółć gęślą jaźń"_s,
                                      u"a · b · c"_s,
                                      u"Zażółć <!--ąę-->"_s,
                                      u"karta z twardą spacją"_s,
                                      u"x<!--A-->"_s,
                                      u"<!--a--><!--b-->"_s};
    static const QStringList dots = {u" · "_s, u" · "_s,   u" · "_s, u"·"_s,   u" ·"_s,
                                     u"· "_s,  u"  ·  "_s, u" - "_s, u" ・ "_s};
    static const QStringList endings = {u""_s, u""_s, u""_s, u"  "_s, u"\r"_s, u"\t"_s, u"  "_s};
    QList<QString> out;
    out.append(u"Tytuł\r\n\r\n- 2026-11-20 18:30 dobrze · nowa · Stolica Peru\r\n"_s);
    out.append(
            u"- 2026-11-20 08:05 again · review · żółw\n- 2026-11-20 8:05 łatwe · powtórka · Źdźbło trawy… <!--3fa2b1c0-->"_s);
    out.append(u"Powtórki fiszek: 2026-11. Każdy wiersz to jedna ocena."_s);
    out.append({QString(), u"\n"_s, u"\n\n"_s});
    QRandomGenerator random(20261206);
    const auto pick = [&random](const QStringList &list) { return list.at(random.bounded(qsizetype(list.size()))); };
    while (out.size() < count) {
        QStringList lines;
        const int lineCount = random.bounded(1, 7);
        for (int i = 0; i < lineCount; ++i) {
            if (random.bounded(8) == 0) {
                lines << test::differentialTexts(random.bounded(1000), 12).at(random.bounded(12));
                continue;
            }
            // (Mostly well-formed: each part is a common one three times in four.)
            const auto part = [&](const QStringList &list) {
                return random.bounded(4) ? list.at(random.bounded(qsizetype(3))) : pick(list);
            };
            lines << pick(bullets) + part(dates) + pick(spaces) + part(times) + pick(spaces) + part(grades) + pick(dots)
                             + part(states) + pick(dots) + part(cards) + pick(endings);
        }
        out.append(lines.join(random.bounded(5) == 0 ? u"\r\n"_s : u"\n"_s));
    }
    out.resize(count);
    return out;
}

QList<QString> pathTexts()
{
    QList<QString> out = test::differentialTexts(20261206, 60);
    out.append({u"Fiszki/Powtórki 2026-11.md"_s, u"Flashcards/Reviews 2025-01.md"_s, u"Fiszki/Powtórki 2026-11.txt"_s,
                u"Nauka/Fiszki/Powtórki 2026-11.md"_s, u"Fiszki/Powtórki listopad.md"_s, u"Fiszki/Słówka.md"_s,
                u"Fiszki/Powtórki 2026-11.md\n"_s, u"Fiszki/Powtórki 2026-11.md\n\n"_s,
                u"Fiszki/Powtórki 2026-11.md "_s, u"fiszki/powtórki 2026-11.md"_s, u"Fiszki/Powtórki  2026-11.md"_s,
                u"Fiszki/Powtórki 2026-1.md"_s, u"Fiszki/Powtórki 20261-11.md"_s, u"Fiszki/Powtórki ٢٠٢٦-١١.md"_s,
                u"Flashcards/Reviews 2026-11.MD"_s, u"Flashcards/Reviews 2026-11.md/x"_s,
                u"/Flashcards/Reviews 2026-11.md"_s, u"Fiszki/Powtorki 2026-11.md"_s, QString()});
    return out;
}

/// A learner whose memory follows FSRS-6 with `truth` (tst_fsrsfit's simulator, on the oracle's formulas).
QList<Review> simulate(const Weights &truth, int cards, int reviewsEach, unsigned seed, int firstGrade = 0)
{
    std::mt19937 gen(seed);
    const auto uniform = [&gen] { return double(gen()) / 4294967296.0; };
    QList<Review> out;
    for (int c = 0; c < cards; ++c) {
        const QString id = u"karta-%1"_s.arg(c);
        qint64 at = 1000 * Day + c * 7;
        const double first = uniform();
        int grade = firstGrade ? firstGrade : first < 0.1 ? 1 : first < 0.2 ? 2 : first < 0.9 ? 3 : 4;
        out.append({id, at, grade, 0});
        OldCpp::Memory m = OldCpp::next(truth, nullptr, grade, 0);
        for (int k = 1; k < reviewsEach; ++k) {
            const double days = std::max(1.0, std::round(m.stability * (0.67 + 0.66 * uniform())));
            at += qint64(days) * Day;
            const bool recalled = uniform() < OldCpp::retrievability(truth, days, m.stability);
            const double how = uniform();
            grade = !recalled ? 1 : how < 0.15 ? 2 : how < 0.9 ? 3 : 4;
            out.append({id, at, grade, 2});
            m = OldCpp::next(truth, &m, grade, days);
        }
    }
    return out;
}

Weights withFirstStabilities(double factor)
{
    Weights w = OldCpp::defaultWeights();
    for (int i = 0; i < 4; ++i)
        w[i] *= factor;
    return w;
}

/// Hostile values: years between reviews, the same minute twice, minutes before the first.
QList<Review> hostileLog()
{
    QList<Review> log;
    for (int c = 0; c < 40; ++c) {
        const QString id = QString::number(c);
        log.append({id, 0, 1 + c % 4, 0});
        log.append({id, 0, 1, 1});
        log.append({id, qint64(1) << 40, 3, 2});
        log.append({id, -5 * Day, 4, 2});
        log.append({id, (qint64(1) << 40) + 2 * Day, 1 + (c / 4) % 4, 2});
    }
    return log;
}

rust::Vec<rsf::Review> rustLog(const QList<Review> &log)
{
    rust::Vec<rsf::Review> out;
    out.reserve(std::size_t(log.size()));
    for (const Review &r : log)
        out.push_back(rsf::Review{bridge::toRustString(r.card), r.minute, r.grade, r.state});
    return out;
}

QString dump(const QList<Review> &log)
{
    QString out;
    for (const Review &r : log)
        out += QStringLiteral("[%1|%2|%3|%4]").arg(r.card).arg(r.minute).arg(r.grade).arg(r.state);
    return out;
}

Nums nums(const brulion::fsrsfit::Result &r, double tolerance)
{
    Nums out =
            nums(r.weights, QStringLiteral("fitted %1 cards %2 reviews %3").arg(r.fitted).arg(r.cards).arg(r.reviews),
                                           tolerance);
    out.values.append({r.lossBefore, r.lossAfter});
    return out;
}

Nums nums(const rsf::FitResult &r, double tolerance)
{
    Nums out =
            nums(weightsOf(r.weights),
                 QStringLiteral("fitted %1 cards %2 reviews %3").arg(r.fitted).arg(r.cards).arg(r.reviews), tolerance);
    out.values.append({r.loss_before, r.loss_after});
    return out;
}

struct FitCase {
    QString name;
    QList<Review> log;
    Weights start;
    OldCpp::Options options;
};

} // namespace

class TestFsrsFitDifferential : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void defaults();
    void clippedWeights();
    void formulas();
    void logPages();
    void logLines();
    void losses();
    void fits();
};

void TestFsrsFitDifferential::defaults()
{
    QCOMPARE(nums(weightsOf(rsf::default_weights())), nums(OldCpp::defaultWeights()));
    QCOMPARE(nums(brulion::fsrsfit::defaultWeights()), nums(OldCpp::defaultWeights()));
    QCOMPARE(brulion::fsrsfit::ParamCount, 21);
}

void TestFsrsFitDifferential::clippedWeights()
{
    QRandomGenerator random(20261206);
    QList<Weights> inputs = {OldCpp::defaultWeights(), Weights{}, withFirstStabilities(1000),
                             withFirstStabilities(1e-9)};
    Weights nan = OldCpp::defaultWeights();
    nan[3] = std::nan("");
    nan[7] = std::nan("");
    inputs.append(nan);
    Weights inf = OldCpp::defaultWeights();
    inf[0] = INFINITY;
    inf[1] = -INFINITY;
    inf[20] = INFINITY;
    inputs.append(inf);
    while (inputs.size() < 300) {
        Weights w;
        for (double &x : w) {
            switch (random.bounded(5)) {
            case 0: x = random.bounded(1.0) * 200 - 50; break;
            case 1: x = std::exp(random.bounded(1.0) * 20 - 10); break;
            default: x = OldCpp::defaultWeights()[std::size_t(&x - w.data())] * (0.5 + random.bounded(1.0)); break;
            }
        }
        inputs.append(w);
    }
    const auto show = [](const Weights &w) -> QString {
        QString out;
        QDebug(&out).nospace() << nums(w);
        return out;
    };
    const auto oracle = [](const Weights &w) { return nums(OldCpp::clipped(w)); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle, [](const Weights &w) { return nums(weightsOf(rsf::clipped(slice(w)))); },
            show));
    QVERIFY(test::agree(
            "C++ / clipped", inputs, oracle, [](const Weights &w) { return nums(brulion::fsrsfit::clipped(w)); },
            show));
}

void TestFsrsFitDifferential::formulas()
{
    struct Case {
        Weights w;
        bool hasBefore;
        OldCpp::Memory before;
        int grade;
        double days;
    };
    QList<Case> inputs;
    QRandomGenerator random(20261207);
    const QList<Weights> weights = {OldCpp::defaultWeights(), withFirstStabilities(2), withFirstStabilities(0.3),
                                    OldCpp::clipped(withFirstStabilities(50))};
    for (const Weights &w : weights) {
        for (const int grade : {0, 1, 2, 3, 4, 5, -1, 100})
            for (const double days : {0.0, 1.0, 2.0, 3.0, 7.0, 30.0, 365.0, 1e5, 1e9}) {
                inputs.append({w, false, {}, grade, days});
                for (const double stability : {0.001, 0.5, 4.0, 90.0, 5000.0})
                    for (const double difficulty : {1.0, 5.5, 10.0})
                        inputs.append({w, true, {stability, difficulty}, grade, days});
            }
    }
    while (inputs.size() < 6000) {
        Weights w = OldCpp::defaultWeights();
        for (double &x : w)
            x *= 0.5 + random.bounded(1.0);
        w = OldCpp::clipped(w);
        inputs.append({w,
                       random.bounded(8) != 0,
                       {std::exp(random.bounded(1.0) * 12 - 6), 1 + random.bounded(1.0) * 9},
                       random.bounded(1, 5),
                       std::floor(random.bounded(1.0) * 400)});
    }
    const auto show = [](const Case &c) -> QString {
        return QStringLiteral("grade %1 days %2 before %3 (%4, %5)")
                                      .arg(c.grade)
                                      .arg(c.days)
                                      .arg(c.hasBefore)
                                      .arg(c.before.stability)
                                      .arg(c.before.difficulty);
    };
    const auto oracle = [](const Case &c) {
        const OldCpp::Memory m = OldCpp::next(c.w, c.hasBefore ? &c.before : nullptr, c.grade, c.days);
        return Nums{QString(), {m.stability, m.difficulty, OldCpp::retrievability(c.w, c.days, m.stability)}};
    };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const Case &c) {
                const rsf::Memory m = rsf::next(slice(c.w), c.hasBefore,
                                                rsf::Memory{c.before.stability, c.before.difficulty}, c.grade, c.days);
                return Nums{QString(),
                            {m.stability, m.difficulty, rsf::retrievability(slice(c.w), c.days, m.stability)}};
            },
            show));
    QVERIFY(test::agree(
            "C++ / next", inputs, oracle,
            [](const Case &c) {
                const brulion::fsrsfit::Memory before{c.before.stability, c.before.difficulty};
                const brulion::fsrsfit::Memory m =
                        brulion::fsrsfit::next(c.w, c.hasBefore ? &before : nullptr, c.grade, c.days);
                return Nums{QString(),
                            {m.stability, m.difficulty, brulion::fsrsfit::retrievability(c.w, c.days, m.stability)}};
            },
            show));
}

void TestFsrsFitDifferential::logPages()
{
    const QList<QString> inputs = pathTexts();
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QString &in) { return OldCpp::isLogPath(carried(in)); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const QString &in) {
                const bridge::Utf8 utf8(in);
                return rsf::is_log_path(utf8.str());
            },
            show));
    QVERIFY(test::agree(
            "C++ / isLogPath", inputs, oracle, [](const QString &in) { return brulion::fsrsfit::isLogPath(in); },
            show));
}

void TestFsrsFitDifferential::logLines()
{
    const QList<QString> inputs = logTexts(1500);
    const auto show = [](const QString &in) -> QString { return test::shown(in, 300); };
    const auto oracle = [](const QString &in) { return dump(OldCpp::parseLog(carried(in))); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const QString &in) {
                const bridge::Utf8 utf8(in);
                QList<Review> log;
                for (const rsf::Review &r : rsf::parse_log(utf8.str()))
                    log.append({bridge::toQString(r.card), r.minute, r.grade, r.state});
                return dump(log);
            },
            show));
    QVERIFY(test::agree(
            "C++ / parseLog", inputs, oracle, [](const QString &in) { return dump(brulion::fsrsfit::parseLog(in)); },
            show));
    // Some lines must read, or the generator proves nothing.
    qsizetype read = 0;
    for (const QString &text : inputs)
        read += OldCpp::parseLog(carried(text)).size();
    QVERIFY2(read > 1000, qPrintable(QString::number(read)));
}

void TestFsrsFitDifferential::losses()
{
    QList<QList<Review>> logs = {{},
                                 hostileLog(),
                                 simulate(OldCpp::defaultWeights(), 60, 4, 3),
                                 simulate(withFirstStabilities(2), 40, 5, 7, 1)};
    QList<Review> unordered = simulate(OldCpp::defaultWeights(), 20, 4, 5);
    std::reverse(unordered.begin(), unordered.end());
    logs.append(unordered);
    QList<Review> noGrades = simulate(OldCpp::defaultWeights(), 10, 4, 9);
    for (qsizetype i = 0; i < noGrades.size(); i += 3)
        noGrades[i].grade = (i % 2) ? 0 : 7;
    logs.append(noGrades);
    struct Case {
        QList<Review> log;
        Weights w;
    };
    QList<Case> inputs;
    for (const QList<Review> &log : logs)
        for (const Weights &w : {OldCpp::defaultWeights(), withFirstStabilities(2), withFirstStabilities(0.5)})
            inputs.append({log, w});
    const auto show = [](const Case &c) -> QString { return QStringLiteral("%1 reviews").arg(c.log.size()); };
    const auto oracle = [](const Case &c) { return Nums{QString(), {OldCpp::logLoss(c.log, c.w)}}; };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const Case &c) {
                const rust::Vec<rsf::Review> log = rustLog(c.log);
                return Nums{QString(),
                            {rsf::log_loss(rust::Slice<const rsf::Review>(log.data(), log.size()), slice(c.w))}};
            },
            show));
    QVERIFY(test::agree(
            "C++ / logLoss", inputs, oracle,
            [](const Case &c) { return Nums{QString(), {brulion::fsrsfit::logLoss(c.log, c.w)}}; }, show));
}

void TestFsrsFitDifferential::fits()
{
    OldCpp::Options quick;
    quick.iterations = 40;
    QList<FitCase> inputs;
    inputs.append({u"a learner who remembers longer"_s, simulate(withFirstStabilities(2), 100, 4, 7),
                   OldCpp::defaultWeights(), quick});
    inputs.append({u"the first again"_s, simulate(withFirstStabilities(0.5), 100, 3, 13, 1), OldCpp::defaultWeights(),
                   quick});
    inputs.append({u"a log that fits the start"_s, simulate(OldCpp::defaultWeights(), 100, 4, 3),
                   OldCpp::defaultWeights(), quick});
    inputs.append(
            {u"too few reviews"_s, simulate(OldCpp::defaultWeights(), 10, 4, 5), OldCpp::defaultWeights(), quick});
    inputs.append({u"no log"_s, {}, OldCpp::defaultWeights(), quick});
    inputs.append({u"a start outside the bounds"_s, simulate(withFirstStabilities(2), 100, 4, 21),
                   withFirstStabilities(1e6), quick});
    OldCpp::Options limited = quick;
    limited.maxReviews = 100;
    inputs.append({u"the newest beyond the limit"_s, simulate(OldCpp::defaultWeights(), 100, 4, 9),
                   OldCpp::defaultWeights(), limited});
    OldCpp::Options unlimited = quick;
    unlimited.maxReviews = -1;
    inputs.append(
            {u"no limit (-1)"_s, simulate(withFirstStabilities(1.5), 60, 4, 4), OldCpp::defaultWeights(), unlimited});
    OldCpp::Options eager = quick;
    eager.minReviews = 1;
    eager.iterations = 30;
    inputs.append({u"hostile values"_s, hostileLog(), OldCpp::defaultWeights(), eager});
    OldCpp::Options slow = quick;
    slow.learningRate = 0.01;
    slow.minReviews = 0;
    inputs.append({u"a small rate, no minimum"_s, simulate(withFirstStabilities(2), 60, 4, 17),
                   OldCpp::defaultWeights(), slow});
    OldCpp::Options none = quick;
    none.iterations = 0;
    inputs.append({u"no steps"_s, simulate(withFirstStabilities(2), 60, 4, 19), OldCpp::defaultWeights(), none});
    const auto show = [](const FitCase &c) -> QString { return c.name; };
    const double tolerance = 1e-6;
    const auto oracle = [&](const FitCase &c) { return nums(OldCpp::fit(c.log, c.start, c.options), tolerance); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [&](const FitCase &c) {
                const rust::Vec<rsf::Review> log = rustLog(c.log);
                const rsf::Options options{c.options.iterations, c.options.learningRate, c.options.minReviews,
                                           c.options.maxReviews};
                return nums(rsf::fit(rust::Slice<const rsf::Review>(log.data(), log.size()), slice(c.start), options),
                            tolerance);
            },
            show));
    QVERIFY(test::agree(
            "C++ / fit", inputs, oracle,
            [&](const FitCase &c) {
                brulion::fsrsfit::Options options;
                options.iterations = c.options.iterations;
                options.learningRate = c.options.learningRate;
                options.minReviews = c.options.minReviews;
                options.maxReviews = c.options.maxReviews;
                return nums(brulion::fsrsfit::fit(c.log, c.start, options), tolerance);
            },
            show));
    // The learners were fitted, or the comparison proves little.
    QVERIFY(OldCpp::fit(inputs.at(0).log, inputs.at(0).start, inputs.at(0).options).fitted);
}

QTEST_GUILESS_MAIN(TestFsrsFitDifferential)
#include "tst_fsrsfit_differential.moc"
