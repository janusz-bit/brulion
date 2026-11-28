#include "fsrsfit.h"

#include <QDate>
#include <QHash>
#include <QRegularExpression>
#include <QTime>

#include <algorithm>
#include <cmath>
#include <optional>
#include <string_view>

using namespace Qt::StringLiterals;

namespace brulion::fsrsfit {

namespace {

constexpr double SMin = 0.001;
constexpr qint64 MinutesADay = 1440;

/// fsrs-rs's bounds of FSRS-6's parameters (its parameter clipper with one relearning step and
/// short-term scheduling on, as the extension schedules).
constexpr std::array<std::pair<double, double>, ParamCount> Bounds{{
        {SMin, 100}, {SMin, 100}, {SMin, 100}, {SMin, 100}, {1, 10},   {0.001, 4}, {0.001, 4},
        {0.001, 0.75}, {0, 4.5}, {0, 0.8},   {0.001, 3.5}, {0.001, 5}, {0.001, 0.25}, {0.001, 0.9},
        {0, 4},      {0, 1},     {1, 6},     {0, 2},     {0, 2},     {0.01, 0.8}, {0.1, 0.8},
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
        return s * (T(1) + expOf(w[8]) * (T(11) - d) * powOf(s, -w[9]) * (expOf((T(1) - r) * w[10]) - T(1)) * hard * easy);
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
constexpr Word GradeWords[]{{u"again", 1}, {u"hard", 2},   {u"good", 3},   {u"easy", 4},  {u"znowu", 1},
                            {u"trudne", 2}, {u"dobrze", 3}, {u"łatwe", 4}, {u"latwe", 4}};
constexpr Word StateWords[]{{u"new", 0},      {u"learning", 1}, {u"review", 2},   {u"relearning", 3},
                            {u"nowa", 0},     {u"nauka", 1},    {u"powtórka", 2}, {u"powtorka", 2},
                            {u"ponowna", 3}};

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
    static constexpr Weights w{0.212,  1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194,
                               0.001,  1.8722, 0.1666, 0.796,  1.4835, 0.0614, 0.2629,
                               1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542};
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

} // namespace brulion::fsrsfit
