//! The flashcards' review log of a notebook for fitting FSRS (`reviewlog.h`; docs/SYNTAX.md §15
//! "Fitting the parameters"): what `brulion-cli card fit` and the app's Settings → Flashcards read.

use brulion_fsrsfit::{PARAM_COUNT, Review, Weights, default_weights, is_log_path, parse_log};
use brulion_vault::Vault;
use brulion_vault::config::FlashcardsConfig;

/// Every review of the vault's review-log pages (each month's, either language's), in their order.
pub fn review_log(vault: &mut Vault) -> Vec<Review> {
    let mut log = Vec::new();
    for f in vault.files() {
        if is_log_path(&f.path) {
            let text = vault.read_text(&f.path).unwrap_or_default();
            log.extend(parse_log(&text));
        }
    }
    log
}

/// The parameters the notebook schedules with: its own ("flashcards" "fsrsWeights") or FSRS's
/// defaults.
pub fn notebook_weights(config: &FlashcardsConfig) -> Weights {
    let mut w = *default_weights();
    if config.fsrs_weights.len() == PARAM_COUNT {
        w.copy_from_slice(&config.fsrs_weights);
    }
    w
}
