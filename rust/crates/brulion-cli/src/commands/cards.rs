//! Flashcards (`commands_cards.cpp`): `card fit` — FSRS's parameters fitted to the notebook's own
//! review log (docs/SYNTAX.md "Fitting the parameters"), over `brulion_fsrsfit` and the notebook's
//! `review_log`.
//!
//! The other card commands (`card list|due|show|review|grade|notes|review-note|stats`) are run by
//! the built-in flashcards extension (`fiszki.luau`) in the C++: they wait for the Luau engine
//! (`brulion-extensions`), as `habit` and `gym` do.

use brulion_fsrsfit::{FitResult, Options, default_weights, fit};
use brulion_notebook::{notebook_weights, review_log};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;

use crate::commands::common::int;
use crate::context::Call;
use crate::types::{CommandResult, EXIT_INTERNAL};

/// What `card fit` says of `r`.
fn fit_text(r: &FitResult) -> String {
    let needed = Options::default().min_reviews;
    if r.reviews < needed {
        return tr!(
            "brulion::cli",
            "Not enough reviews to fit FSRS: %1 of the %2 needed (reviews a day or more after the last, of cards first seen in the log)",
            r.reviews,
            needed
        );
    }
    if !r.fitted {
        return tr!(
            "brulion::cli",
            "The parameters in use already fit the %1 reviews best (log loss %2)",
            r.reviews,
            format!("{:.4}", r.loss_before)
        );
    }
    tr!(
        "brulion::cli",
        "Fitted to %1 reviews of %2 cards: log loss %3 → %4",
        r.reviews,
        r.cards,
        format!("{:.4}", r.loss_before),
        format!("{:.4}", r.loss_after)
    )
}

/// What `card fit` returns of a fit (`saved` false: [`card_fit`] sets it).
fn fit_json(r: &FitResult) -> Object {
    let weights: Vec<Value> = r.weights.iter().copied().map(Value::from).collect();
    let mut o = Object::new();
    o.insert("fitted", r.fitted);
    o.insert("cards", int(r.cards));
    o.insert("reviews", int(r.reviews));
    o.insert("needed", int(Options::default().min_reviews));
    o.insert("lossBefore", r.loss_before);
    o.insert("lossAfter", r.loss_after);
    o.insert("weights", weights);
    o.insert("saved", false);
    o
}

/// `weights` as the notebook's FSRS parameters, under the lock (nothing written by a dry run);
/// false, with the call's error, when the settings could not be saved.
fn save_weights(call: &mut Call<'_>, weights: &[f64]) -> bool {
    if call.dry_run() {
        return true;
    }
    if !call.lock() {
        return false;
    }
    let Some(nb) = call.nb() else {
        return false;
    };
    let vault = nb.vault();
    let mut next = vault.config().clone();
    next.flashcards.fsrs_weights = weights.to_vec();
    if vault.save_config(&next) {
        return true;
    }
    call.set_error(
        EXIT_INTERNAL,
        "config_not_saved",
        &tr!("brulion::cli", "The notebook's settings could not be saved"),
        Object::new(),
    );
    false
}

/// `card fit [--save] [--from-defaults]`: FSRS's parameters fitted to the review log, saved into
/// the notebook's settings with `--save`.
pub(super) fn card_fit(call: &mut Call<'_>) -> CommandResult {
    let from_defaults = call.flag("fromDefaults");
    let Some(nb) = call.nb() else {
        return call.failed();
    };
    let vault = nb.vault();
    let start = if from_defaults {
        *default_weights()
    } else {
        notebook_weights(&vault.config().flashcards)
    };
    let log = review_log(vault);
    let r = fit(&log, &start, &Options::default());
    let mut o = fit_json(&r);
    let mut text = fit_text(&r);
    if r.fitted && call.flag("save") {
        if !save_weights(call, &r.weights) {
            return call.failed();
        }
        let dry = call.dry_run();
        o.insert("saved", !dry);
        text.push_str(&if dry {
            tr!("brulion::cli", "; not saved (a dry run)")
        } else {
            tr!("brulion::cli", "; saved in the notebook's settings")
        });
    }
    text.push('\n');
    call.ok(o, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_fsrsfit::DEFAULT_WEIGHTS;
    use brulion_qtjson::{JsonFormat, to_json};

    #[test]
    fn a_fit_as_json_byte_for_byte() {
        let r = FitResult {
            weights: DEFAULT_WEIGHTS,
            reviews: 1,
            cards: 1,
            loss_before: 0.5,
            loss_after: 0.5,
            ..FitResult::default()
        };
        assert_eq!(
            to_json(&Value::Object(fit_json(&r)), JsonFormat::Compact),
            "{\"cards\":1,\"fitted\":false,\"lossAfter\":0.5,\"lossBefore\":0.5,\"needed\":64,\
             \"reviews\":1,\"saved\":false,\"weights\":[0.212,1.2931,2.3065,8.2956,6.4133,0.8334,\
             3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,\
             0.0912,0.0658,0.1542]}"
        );
    }

    #[test]
    fn what_a_fit_says() {
        let few = FitResult {
            reviews: 3,
            ..FitResult::default()
        };
        assert_eq!(
            fit_text(&few),
            "Not enough reviews to fit FSRS: 3 of the 64 needed (reviews a day or more after the last, of cards first seen in the log)"
        );
        let same = FitResult {
            reviews: 200,
            cards: 100,
            loss_before: 0.123_456,
            loss_after: 0.123_456,
            ..FitResult::default()
        };
        assert_eq!(
            fit_text(&same),
            "The parameters in use already fit the 200 reviews best (log loss 0.1235)"
        );
        let better = FitResult {
            fitted: true,
            loss_after: 0.1,
            ..same
        };
        assert_eq!(
            fit_text(&better),
            "Fitted to 200 reviews of 100 cards: log loss 0.1235 → 0.1000"
        );
    }
}
