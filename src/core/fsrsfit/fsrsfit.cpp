// FSRS-6's parameters fitted to one's own reviews (fsrsfit.h): a facade over brulion-fsrsfit (Rust,
// docs/RUST.md; the bridge is rust/crates/brulion-bridge/src/fsrsfit.rs). The formulas, the log's
// reader and the fit are Rust's; this converts the parameters, the reviews and the options.
// tst_fsrsfit_differential keeps a frozen copy of the C++ this replaced and checks both against it.
#include "fsrsfit.h"

#include "bridge/qstring.h"
#include "brulion-bridge/fsrsfit.rs.h"

namespace brulion::fsrsfit {

namespace {

namespace rsf = rs::fsrsfit;

rust::Slice<const double> sliceOf(const Weights &w)
{
    return rust::Slice<const double>(w.data(), w.size());
}

Weights weightsOf(const rust::Vec<double> &list)
{
    Weights w{};
    for (std::size_t i = 0; i < list.size() && i < w.size(); ++i)
        w[i] = list[i];
    return w;
}

rust::Vec<rsf::Review> toRust(const QList<Review> &log)
{
    rust::Vec<rsf::Review> out;
    out.reserve(std::size_t(log.size()));
    for (const Review &r : log)
        out.push_back(rsf::Review{bridge::toRustString(r.card), r.minute, r.grade, r.state});
    return out;
}

} // namespace

const Weights &defaultWeights()
{
    static const Weights weights = weightsOf(rsf::default_weights());
    return weights;
}

Weights clipped(const Weights &w)
{
    return weightsOf(rsf::clipped(sliceOf(w)));
}

Memory next(const Weights &w, const Memory *before, int grade, double days)
{
    const rsf::Memory start{before ? before->stability : 0, before ? before->difficulty : 0};
    const rsf::Memory after = rsf::next(sliceOf(w), before != nullptr, start, grade, days);
    return {after.stability, after.difficulty};
}

double retrievability(const Weights &w, double days, double stability)
{
    return rsf::retrievability(sliceOf(w), days, stability);
}

bool isLogPath(QStringView path)
{
    const bridge::Utf8 utf8(path);
    return rsf::is_log_path(utf8.str());
}

QList<Review> parseLog(QStringView text)
{
    const bridge::Utf8 utf8(text);
    const rust::Vec<rsf::Review> reviews = rsf::parse_log(utf8.str());
    QList<Review> out;
    out.reserve(qsizetype(reviews.size()));
    for (const rsf::Review &r : reviews)
        out.append(Review{bridge::toQString(r.card), qint64(r.minute), r.grade, r.state});
    return out;
}

double logLoss(const QList<Review> &log, const Weights &w)
{
    const rust::Vec<rsf::Review> reviews = toRust(log);
    return rsf::log_loss(rust::Slice<const rsf::Review>(reviews.data(), reviews.size()), sliceOf(w));
}

Result fit(const QList<Review> &log, const Weights &start, const Options &options)
{
    const rust::Vec<rsf::Review> reviews = toRust(log);
    const rsf::FitResult found =
            rsf::fit(rust::Slice<const rsf::Review>(reviews.data(), reviews.size()), sliceOf(start),
                     rsf::Options{options.iterations, options.learningRate, options.minReviews, options.maxReviews});
    Result r;
    r.weights = weightsOf(found.weights);
    r.fitted = found.fitted;
    r.cards = found.cards;
    r.reviews = found.reviews;
    r.lossBefore = found.loss_before;
    r.lossAfter = found.loss_after;
    return r;
}

} // namespace brulion::fsrsfit
