// The flashcards' review log of a notebook for fitting FSRS (fsrsfit/fsrsfit.h; docs/SYNTAX.md §15
// "Fitting the parameters"): what brulion-cli card fit and the app's Settings → Flashcards read.
#pragma once

#include "fsrsfit/fsrsfit.h"

namespace brulion {
class Vault;
struct FlashcardsConfig;
} // namespace brulion

namespace brulion::notebook {

/// Every review of the vault's review-log pages (each month's, either language's), in their order.
QList<fsrsfit::Review> reviewLog(Vault &vault);

/// The parameters the notebook schedules with: its own ("flashcards" "fsrsWeights") or FSRS's defaults.
fsrsfit::Weights notebookWeights(const FlashcardsConfig &config);

} // namespace brulion::notebook
