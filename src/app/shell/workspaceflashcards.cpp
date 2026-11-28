// Workspace: FSRS fitted to the notebook's review log (docs/UI.md "Flashcards", docs/SYNTAX.md §15
// "Fitting the parameters"). The log is read here, fitted on a worker thread, saved back here.
#include "workspace.h"

#include "fsrsfit/fsrsfit.h"
#include "notebook/reviewlog.h"
#include "vault/vault.h"

#include <QCoreApplication>
#include <QLocale>
#include <QPointer>
#include <QThreadPool>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

/// What Settings → Flashcards says of a fit.
QString summaryOf(const fsrsfit::Result &r, bool saved)
{
    const int needed = fsrsfit::Options().minReviews;
    if (r.reviews < needed)
        return Workspace::tr("Not enough reviews yet: %1 of the %2 needed (reviews a day or more after the one before, "
                             "of cards graded new since the review log began).")
                .arg(r.reviews)
                .arg(needed);
    if (!r.fitted)
        return Workspace::tr("The parameters in use already fit your %1 reviews best.").arg(r.reviews);
    if (!saved)
        return Workspace::tr("The fitted parameters could not be saved in this notebook's settings.");
    const double better = r.lossBefore > 0 ? (r.lossBefore - r.lossAfter) / r.lossBefore * 100 : 0;
    return Workspace::tr("Fitted to %1 reviews of %2 cards and saved in this notebook: they are predicted %3 % better.")
            .arg(r.reviews)
            .arg(r.cards)
            .arg(QLocale().toString(better, 'f', 1));
}

QVariantMap resultMap(const fsrsfit::Result &r, bool saved)
{
    return {{u"fitted"_s, r.fitted},         {u"saved"_s, saved},
            {u"cards"_s, r.cards},           {u"reviews"_s, r.reviews},
            {u"needed"_s, fsrsfit::Options().minReviews},
            {u"lossBefore"_s, r.lossBefore}, {u"lossAfter"_s, r.lossAfter}};
}

} // namespace

void Workspace::fitFlashcards(bool fromDefaults)
{
    Vault *vault = m_vault.get();
    if (!vault)
        return;
    const QList<fsrsfit::Review> log = notebook::reviewLog(*vault);
    const fsrsfit::Weights start =
            fromDefaults ? fsrsfit::defaultWeights() : notebook::notebookWeights(vault->config().flashcards);
    QPointer<Workspace> self(this);
    QPointer<Vault> same(vault);
    QThreadPool::globalInstance()->start([self, same, log, start] {
        const fsrsfit::Result r = fsrsfit::fit(log, start);
        QMetaObject::invokeMethod(
                QCoreApplication::instance(),
                [self, same, r] {
                    if (!self || !same || self->m_vault.get() != same.data())
                        return; // the notebook closed or switched meanwhile
                    const bool saved =
                            r.fitted
                            && self->setConfig({{u"flashcards"_s,
                                                 QVariantMap{{u"fsrsWeights"_s,
                                                              QVariantList(r.weights.cbegin(), r.weights.cend())}}}});
                    Q_EMIT self->flashcardsFitted(resultMap(r, saved), summaryOf(r, saved));
                },
                Qt::QueuedConnection);
    });
}

} // namespace brulion::shell
