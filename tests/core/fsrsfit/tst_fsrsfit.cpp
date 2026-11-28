#include "fsrsfit/fsrsfit.h"

#include <QTest>

#include <cmath>
#include <random>

using namespace Qt::StringLiterals;
using namespace brulion::fsrsfit;

namespace {

constexpr qint64 Day = 1440;

/// A learner whose memory follows FSRS-6 with `truth`: `cards` cards, each first graded Good (or
/// Easy, Hard, Again as drawn), then reviewed at the interval of 90 % recall (± a third, drawn),
/// recalled with the probability `truth` predicts (Hard, Good or Easy as drawn), forgotten else.
/// Its own generator (mt19937's raw numbers: the same on every platform).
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
        Memory m = next(truth, nullptr, grade, 0);
        for (int k = 1; k < reviewsEach; ++k) {
            // The interval of 90 % recall: (1 + factor t / s)^decay = 0.9 ⇔ t = s (FSRS's definition).
            const double days = std::max(1.0, std::round(m.stability * (0.67 + 0.66 * uniform())));
            at += qint64(days) * Day;
            const bool recalled = uniform() < retrievability(truth, days, m.stability);
            const double how = uniform();
            grade = !recalled ? 1 : how < 0.15 ? 2 : how < 0.9 ? 3 : 4;
            out.append({id, at, grade, 2});
            m = next(truth, &m, grade, days);
        }
    }
    return out;
}

/// Fewer steps than the app takes (the tests run unoptimised, under sanitizers on CI).
Options quick()
{
    Options o;
    o.iterations = 120;
    return o;
}

/// The default parameters with the initial stabilities (w0 … w3) times `factor`.
Weights withFirstStabilities(double factor)
{
    Weights w = defaultWeights();
    for (int i = 0; i < 4; ++i)
        w[i] *= factor;
    return w;
}

/// Does `fitted` predict the recall `days` after a card's first Good at most half as far from
/// `truth`'s as the defaults do?
bool nearerTheTruth(const Weights &fitted, const Weights &truth, double days)
{
    const auto recall = [days](const Weights &w) { return retrievability(w, days, next(w, nullptr, 3, 0).stability); };
    return std::abs(recall(fitted) - recall(truth)) < std::abs(recall(defaultWeights()) - recall(truth)) / 2;
}

} // namespace

class TestFsrsFit : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void logLines_data()
    {
        QTest::addColumn<QString>("line");
        QTest::addColumn<QString>("card");
        QTest::addColumn<qint64>("minute"); // -1: no review
        QTest::addColumn<int>("grade");
        QTest::addColumn<int>("state");
        const qint64 day = QDate(2026, 11, 20).toJulianDay() * Day;
        QTest::newRow("polish") << u"- 2026-11-20 18:30 dobrze · nowa · Stolica Peru"_s << u"Stolica Peru"_s
                                << day + 18 * 60 + 30 << 3 << 0;
        QTest::newRow("english") << u"- 2026-11-20 08:05 again · review · żółw"_s << u"żółw"_s << day + 8 * 60 + 5
                                 << 1 << 2;
        QTest::newRow("its id") << u"- 2026-11-20 8:05 łatwe · powtórka · Źdźbło trawy… <!--3fa2b1c0-->"_s
                                << u"3fa2b1c0"_s << day + 8 * 60 + 5 << 4 << 2;
        QTest::newRow("capitals, a star") << u"* 2026-11-20 23:59 Trudne · Ponowna · Gęś"_s << u"Gęś"_s
                                          << day + 23 * 60 + 59 << 2 << 3;
        QTest::newRow("without diacritics") << u"- 2026-11-20 10:00 latwe · powtorka · x"_s << u"x"_s
                                            << day + 600 << 4 << 2;
        QTest::newRow("learning") << u"- 2026-11-20 10:00 hard · learning · y"_s << u"y"_s << day + 600 << 2 << 1;
        QTest::newRow("the page's title") << u"Powtórki fiszek: 2026-11. Każdy wiersz to jedna ocena."_s << QString()
                                          << qint64(-1) << 0 << 0;
        QTest::newRow("an unknown grade") << u"- 2026-11-20 10:00 świetnie · nowa · z"_s << QString() << qint64(-1)
                                          << 0 << 0;
        QTest::newRow("an unknown state") << u"- 2026-11-20 10:00 dobrze · stara · z"_s << QString() << qint64(-1)
                                          << 0 << 0;
        QTest::newRow("no date") << u"- dobrze · nowa · z"_s << QString() << qint64(-1) << 0 << 0;
        QTest::newRow("a date that is none") << u"- 2026-02-30 10:00 dobrze · nowa · z"_s << QString() << qint64(-1)
                                             << 0 << 0;
        QTest::newRow("a time that is none") << u"- 2026-11-20 25:00 dobrze · nowa · z"_s << QString()
                                             << qint64(-1) << 0 << 0;
        QTest::newRow("no card") << u"- 2026-11-20 10:00 dobrze · nowa · "_s << QString() << qint64(-1) << 0 << 0;
        QTest::newRow("an empty comment") << u"- 2026-11-20 10:00 dobrze · nowa · Peru <!---->"_s
                                          << u"Peru <!---->"_s << day + 600 << 3 << 0;
    }
    void logLines()
    {
        QFETCH(QString, line);
        QFETCH(QString, card);
        QFETCH(qint64, minute);
        QFETCH(int, grade);
        QFETCH(int, state);
        const QList<Review> got = brulion::fsrsfit::parseLog(QString(u"Tytuł\r\n\r\n"_s + line + u"\r\n"_s));
        if (minute < 0) {
            QVERIFY(got.isEmpty());
            return;
        }
        QCOMPARE(got.size(), 1);
        QCOMPARE(got.first(), (Review{card, minute, grade, state}));
    }
    void logPages()
    {
        QVERIFY(isLogPath(u"Fiszki/Powtórki 2026-11.md"));
        QVERIFY(isLogPath(u"Flashcards/Reviews 2025-01.md"));
        QVERIFY(!isLogPath(u"Fiszki/Powtórki 2026-11.txt"));
        QVERIFY(!isLogPath(u"Nauka/Fiszki/Powtórki 2026-11.md"));
        QVERIFY(!isLogPath(u"Fiszki/Powtórki listopad.md"));
        QVERIFY(!isLogPath(u"Fiszki/Słówka.md"));
    }

    void parseLogKeepsItsOrder()
    {
        const QList<Review> got = brulion::fsrsfit::parseLog(u"- 2026-11-21 10:00 dobrze · powtórka · b\n"
                                           "- 2026-11-20 10:00 znowu · nowa · a\n"_s);
        QCOMPARE(got.size(), 2);
        QCOMPARE(got.at(0).card, u"b"_s);
        QCOMPARE(got.at(1).card, u"a"_s);
    }

    // FSRS-6 as the flashcards extension computes it (py-fsrs 6.3.3's formulas and defaults).
    void formulas()
    {
        const Weights &w = defaultWeights();
        const Memory good = next(w, nullptr, 3, 0);
        QCOMPARE(good.stability, 2.3065);
        QVERIFY(qFuzzyCompare(good.difficulty, 6.4133 - std::exp(0.8334 * 2) + 1));
        QCOMPARE(next(w, nullptr, 1, 0).stability, 0.212);
        QCOMPARE(next(w, nullptr, 4, 0).stability, 8.2956);
        QCOMPARE(next(w, nullptr, 4, 0).difficulty, 1.0); // (clamped)
        // Recall is 90 % at the stability, more before, less after.
        QVERIFY(qFuzzyCompare(retrievability(w, 2.3065, 2.3065), 0.9));
        QVERIFY(retrievability(w, 1, 2.3065) > 0.9);
        QVERIFY(retrievability(w, 10, 2.3065) < 0.9);
        // A Good three days later: py-fsrs's next_recall_stability.
        const double r = retrievability(w, 3, good.stability);
        const double s = good.stability
                         * (1 + std::exp(1.8722) * (11 - good.difficulty) * std::pow(good.stability, -0.1666)
                                        * (std::exp((1 - r) * 0.796) - 1));
        const Memory after = next(w, &good, 3, 3);
        QVERIFY(qFuzzyCompare(after.stability, s));
        // Again: the smaller of the long- and the short-term forgetting stability.
        const Memory lapse = next(w, &after, 1, 20);
        QVERIFY(lapse.stability < after.stability);
        QVERIFY(lapse.difficulty > after.difficulty);
        // The same day: the short-term formula (a Good never lowers it).
        const Memory sameDay = next(w, &good, 3, 0);
        QVERIFY(qFuzzyCompare(sameDay.stability,
                              good.stability * std::max(1.0, std::exp(0.5425 * (0.0912)) * std::pow(2.3065, -0.0658))));
    }

    // py-fsrs test_review_card (the extension's tst_extensions_flashcards reviewSequence): Good ×6,
    // Again ×2, Good ×5, each at the due of the one before (0: minutes later, the same day).
    void referenceSequence()
    {
        const QList<int> grades{3, 3, 3, 3, 3, 3, 1, 1, 3, 3, 3, 3, 3};
        const QList<double> intervals{0, 2, 11, 46, 163, 498, 0, 0, 2, 4, 7, 12, 21};
        const QList<std::pair<double, double>> sd{
                {2.3065, 2.1181039705},          {2.3065, 2.1112142358},          {10.9710482631, 2.1043313908},
                {46.3168584401, 2.0974554288},   {162.9998157747, 2.0905863426},  {497.8765551246, 2.0837241256},
                {6.8904125076, 7.3832023200},    {2.1545983743, 9.1251047661},    {2.1545983743, 9.1112080307},
                {3.9831233795, 9.0973251919},    {7.2362544769, 9.0834562360},    {12.4830435787, 9.0696011491},
                {20.7703572850, 9.0557599172}};
        Memory m;
        for (qsizetype i = 0; i < grades.size(); ++i) {
            m = next(defaultWeights(), i == 0 ? nullptr : &m, grades[i], i == 0 ? 0 : intervals[i - 1]);
            QVERIFY2(std::abs(m.stability - sd[i].first) < 1e-6, qPrintable(QString::number(i)));
            QVERIFY2(std::abs(m.difficulty - sd[i].second) < 1e-6, qPrintable(QString::number(i)));
        }
    }

    // fsrs-rs test_memory_state: Again, then Good 0, 1, 3, 8 and 21 days after the review before.
    void referenceMemoryState()
    {
        Memory m = next(defaultWeights(), nullptr, 1, 0);
        for (double days : {0, 1, 3, 8, 21})
            m = next(defaultWeights(), &m, 3, days);
        QVERIFY2(std::abs(m.stability - 53.62691) < 1e-4, qPrintable(QString::number(m.stability)));
        QVERIFY2(std::abs(m.difficulty - 6.3574867) < 1e-4, qPrintable(QString::number(m.difficulty)));
    }

    // Hard and Easy after a first Good, three days later: py-fsrs's factors w15 and w16; Hard's
    // first difficulty; a grade out of 1 … 4 is the nearest.
    void hardAndEasy()
    {
        const Weights &w = defaultWeights();
        const Memory good = next(w, nullptr, 3, 0);
        const double r = retrievability(w, 3, good.stability);
        const double grow = std::exp(1.8722) * (11 - good.difficulty) * std::pow(good.stability, -0.1666)
                            * (std::exp((1 - r) * 0.796) - 1);
        QVERIFY(qFuzzyCompare(next(w, &good, 2, 3).stability, good.stability * (1 + grow * 0.6014)));
        QVERIFY(qFuzzyCompare(next(w, &good, 4, 3).stability, good.stability * (1 + grow * 1.8729)));
        QVERIFY(std::abs(next(w, nullptr, 2, 0).difficulty - 5.11217071) < 1e-7);
        QCOMPARE(next(w, nullptr, 9, 0).stability, 8.2956);
        QCOMPARE(next(w, nullptr, -3, 0).stability, 0.212);
    }

    // The clamps and the short-term bounds: Hard the same day never lowers the stability; Easy
    // keeps the difficulty at its floor; a lapse soon after an Again is bounded by the short-term
    // forgetting (s / e^(w17 w18)).
    void bounds()
    {
        const Weights &w = defaultWeights();
        const Memory good = next(w, nullptr, 3, 0);
        QCOMPARE(next(w, &good, 2, 0).stability, good.stability);
        const Memory easy = next(w, nullptr, 4, 0);
        QCOMPARE(next(w, &easy, 4, 0).difficulty, 1.0);
        QCOMPARE(next(w, &easy, 4, 8).difficulty, 1.0);
        const Memory again = next(w, nullptr, 1, 0);
        const double r = retrievability(w, 1, again.stability);
        const double longTerm = 1.4835 * std::pow(again.difficulty, -0.0614)
                                * (std::pow(again.stability + 1, 0.2629) - 1) * std::exp((1 - r) * 1.6483);
        const double shortTerm = again.stability / std::exp(0.5425 * 0.0912);
        QVERIFY(qFuzzyCompare(next(w, &again, 1, 1).stability, std::max(0.001, std::min(longTerm, shortTerm))));
    }

    void clippedKeepsTheBounds()
    {
        Weights w;
        w.fill(1e9);
        Weights c = clipped(w);
        QCOMPARE(c[0], 100.0);
        QCOMPARE(c[4], 10.0);
        QCOMPARE(c[7], 0.75);
        QCOMPARE(c[20], 0.8);
        w.fill(-1e9);
        c = clipped(w);
        QCOMPARE(c[0], 0.001);
        QCOMPARE(c[4], 1.0);
        QCOMPARE(c[16], 1.0);
        QCOMPARE(c[19], 0.01);
        QCOMPARE(c[20], 0.1);
        w.fill(std::nan(""));
        QCOMPARE(clipped(w), defaultWeights());
        QCOMPARE(clipped(defaultWeights()), defaultWeights());
    }

    void logLossOfOneCard()
    {
        // A new card graded Good, then recalled three days later, then forgotten ten days after.
        const QList<Review> log{{u"a"_s, 0, 3, 0}, {u"a"_s, 3 * Day + 30, 3, 2}, {u"a"_s, 13 * Day + 30, 1, 2}};
        const Weights &w = defaultWeights();
        const Memory m1 = next(w, nullptr, 3, 0);
        const double r1 = retrievability(w, 3, m1.stability);
        const Memory m2 = next(w, &m1, 3, 3);
        const double r2 = retrievability(w, 10, m2.stability);
        QVERIFY(qFuzzyCompare(logLoss(log, w), (-std::log(r1) - std::log(1 - r2)) / 2));
    }

    void logLossLeavesOutWhatItCannotScore()
    {
        const Weights &w = defaultWeights();
        // Reviews on the card's first day: they move its memory, nothing is predicted.
        QCOMPARE(logLoss({{u"a"_s, 0, 3, 0}, {u"a"_s, 10, 3, 1}, {u"a"_s, 600, 1, 1}}, w), 0.0);
        // … only the reviews a day or more apart count, and each once.
        const QList<Review> scored{{u"a"_s, 0, 3, 0}, {u"a"_s, 3 * Day, 3, 2}};
        QList<Review> withSameDay = scored;
        withSameDay.append({u"a"_s, 3 * Day + 30, 3, 2});
        QCOMPARE(logLoss(withSameDay, w), logLoss(scored, w));
        // A card first seen in review (the log began after it): its state is unknown.
        QCOMPARE(logLoss({{u"b"_s, 0, 3, 2}, {u"b"_s, 5 * Day, 3, 2}}, w), 0.0);
        // The log's order does not matter, its cards' minutes do.
        const QList<Review> log{{u"a"_s, 0, 3, 0}, {u"b"_s, 0, 4, 0}, {u"a"_s, 4 * Day, 1, 2}, {u"b"_s, 9 * Day, 3, 2}};
        const QList<Review> shuffled{log.at(3), log.at(1), log.at(2), log.at(0)};
        QCOMPARE(logLoss(shuffled, w), logLoss(log, w));
        QVERIFY(logLoss(log, w) > 0);
    }

    void fitsALearnerWhoRemembersLonger()
    {
        // Their first memories last three times as long as the defaults say.
        const Weights truth = withFirstStabilities(3);
        const QList<Review> log = simulate(truth, 250, 4, 7);
        const Result r = fit(log, defaultWeights(), quick());
        QVERIFY(r.fitted);
        QCOMPARE(r.cards, 250);
        QCOMPARE(r.reviews, 750);
        QVERIFY2(r.lossAfter < r.lossBefore - 0.01, qPrintable(u"%1 → %2"_s.arg(r.lossBefore).arg(r.lossAfter)));
        QCOMPARE(r.lossBefore, logLoss(log, defaultWeights()));
        QCOMPARE(r.lossAfter, logLoss(log, r.weights));
        // The recall a week after a first Good, as predicted: much nearer the truth than the defaults'.
        QVERIFY2(nearerTheTruth(r.weights, truth, 7), qPrintable(QString::number(r.weights[2])));
        QCOMPARE(clipped(r.weights), r.weights);
    }

    // Every card first forgotten (Again), and remembered five times as long as the defaults say
    // after it: Again's first stability (w0) moves up.
    void fitsTheFirstAgain()
    {
        Weights truth = defaultWeights();
        truth[0] *= 5;
        const Result r = fit(simulate(truth, 250, 3, 13, 1), defaultWeights(), quick());
        QVERIFY(r.fitted);
        QVERIFY2(r.weights[0] > 1.5 * defaultWeights()[0], qPrintable(QString::number(r.weights[0])));
    }

    void fitsALearnerWhoForgetsSooner()
    {
        const Weights truth = withFirstStabilities(0.3);
        const QList<Review> log = simulate(truth, 250, 4, 11);
        const Result r = fit(log, defaultWeights(), quick());
        QVERIFY(r.fitted);
        QVERIFY(r.lossAfter < r.lossBefore - 0.01);
        QVERIFY2(nearerTheTruth(r.weights, truth, 2), qPrintable(QString::number(r.weights[2])));
    }

    void aLogThatFitsTheStartMovesItLittle()
    {
        const QList<Review> log = simulate(defaultWeights(), 250, 4, 3);
        const Result r = fit(log, defaultWeights(), quick());
        QVERIFY(r.lossAfter <= r.lossBefore);
        QVERIFY2(std::abs(r.weights[2] - defaultWeights()[2]) < 1.5, qPrintable(QString::number(r.weights[2])));
    }

    void tooFewReviewsKeepTheStart()
    {
        const Weights start = withFirstStabilities(2);
        const QList<Review> log = simulate(defaultWeights(), 10, 4, 5); // 30 scored
        const Result r = fit(log, start);
        QVERIFY(!r.fitted);
        QCOMPARE(r.weights, start);
        QCOMPARE(r.reviews, 30);
        QCOMPARE(r.lossAfter, r.lossBefore);
        // Exactly as many as needed: fitted.
        Options o = quick();
        o.minReviews = 30;
        QVERIFY(fit(log, start, o).fitted);
        const Result none = fit({}, start);
        QVERIFY(!none.fitted);
        QCOMPARE(none.cards, 0);
        QCOMPARE(none.lossBefore, 0.0);
    }

    void startOutsideTheBoundsIsClipped()
    {
        Weights start = defaultWeights();
        start[20] = 5;
        const Result r = fit({}, start);
        QCOMPARE(r.weights[20], 0.8);
    }

    void theNewestReviewsBeyondTheLimit()
    {
        // Cards reviewed one after another: the last ten's reviews are the newest forty.
        QList<Review> log = simulate(defaultWeights(), 100, 4, 9);
        for (Review &r : log)
            r.minute += r.card.mid(6).toLongLong() * 100'000 * Day;
        Options o;
        o.maxReviews = 40; // the last ten cards' reviews
        o.minReviews = 1;
        o.iterations = 5;
        const Result r = fit(log, defaultWeights(), o);
        QCOMPARE(r.cards, 10);
        QCOMPARE(r.reviews, 30);
        o.maxReviews = 0;
        QCOMPARE(fit(log, defaultWeights(), o).cards, 0);
    }

    void hostileValuesStayFinite()
    {
        // Years between reviews, the same minute twice, minutes before the first.
        QList<Review> log;
        for (int c = 0; c < 40; ++c) {
            const QString id = QString::number(c);
            log.append({id, 0, 1 + c % 4, 0});
            log.append({id, 0, 1, 1});
            log.append({id, qint64(1) << 40, 3, 2});
            log.append({id, -5 * Day, 4, 2});
            log.append({id, (qint64(1) << 40) + 2 * Day, 1 + (c / 4) % 4, 2});
        }
        Options o;
        o.minReviews = 1;
        o.iterations = 50;
        const Result r = fit(log, defaultWeights(), o);
        for (double x : r.weights)
            QVERIFY(std::isfinite(x));
        QVERIFY(std::isfinite(r.lossAfter));
        QCOMPARE(clipped(r.weights), r.weights);
    }
};

QTEST_GUILESS_MAIN(TestFsrsFit)
#include "tst_fsrsfit.moc"
