//! FSRS-6 parameter fitting for the notebook's flashcards review log (`workspaceflashcards.cpp`,
//! docs/SYNTAX.md §15 "Fitting the parameters").
//!
//! Pure and UI-free: [`FlashcardFitter`] prepares a [`FlashcardFitJob`] from the open [`Vault`],
//! runs [`FlashcardFitJob::run`] (on a worker thread in the host, or inline in tests), and
//! applies the result back to the vault only if the same notebook session is still open.

use brulion_extensions::{Variant, VariantMap};
use brulion_fsrsfit::{FitResult, Options, Review, Weights, default_weights, fit};
use brulion_notebook::{notebook_weights, review_log};
use brulion_tr::tr;
use brulion_vault::Vault;
use brulion_vault::config::apply_flashcards_config;

use crate::events::FlashcardsEvent;

/// What Settings -> Flashcards says of a fit (matches `summaryOf` in `workspaceflashcards.cpp`).
pub fn summary_of(result: &FitResult, saved: bool, decimal_comma: bool) -> String {
    let needed = Options::default().min_reviews;
    if result.reviews < needed {
        return tr!(
            "brulion::shell::Workspace",
            "Not enough reviews yet: %1 of the %2 needed (reviews a day or more after the one before, of cards graded new since the review log began).",
            result.reviews,
            needed
        );
    }
    if !result.fitted {
        return tr!(
            "brulion::shell::Workspace",
            "The parameters in use already fit your %1 reviews best.",
            result.reviews
        );
    }
    if !saved {
        return tr!(
            "brulion::shell::Workspace",
            "The fitted parameters could not be saved in this notebook's settings."
        );
    }
    let better = if result.loss_before > 0.0 {
        (result.loss_before - result.loss_after) / result.loss_before * 100.0
    } else {
        0.0
    };
    let formatted = format!("{better:.1}");
    let formatted = if decimal_comma {
        formatted.replace('.', ",")
    } else {
        formatted
    };
    tr!(
        "brulion::shell::Workspace",
        "Fitted to %1 reviews of %2 cards and saved in this notebook: they are predicted %3 % better.",
        result.reviews,
        result.cards,
        formatted
    )
}

/// The `QVariantMap` emitted with `flashcardsFitted` (`resultMap` in `workspaceflashcards.cpp`).
pub fn result_map(result: &FitResult, saved: bool) -> VariantMap {
    let mut map = VariantMap::new();
    map.insert("fitted".into(), Variant::Bool(result.fitted));
    map.insert("saved".into(), Variant::Bool(saved));
    map.insert("cards".into(), Variant::Int(result.cards as i64));
    map.insert("reviews".into(), Variant::Int(result.reviews as i64));
    map.insert(
        "needed".into(),
        Variant::Int(Options::default().min_reviews as i64),
    );
    map.insert("lossBefore".into(), Variant::Double(result.loss_before));
    map.insert("lossAfter".into(), Variant::Double(result.loss_after));
    map
}

/// Self-contained background job for fitting FSRS-6 parameters off the UI thread.
#[derive(Debug, Clone)]
pub struct FlashcardFitJob {
    session: u64,
    log: Vec<Review>,
    start: Weights,
    options: Options,
}

impl FlashcardFitJob {
    /// Session token matching the vault open at preparation time.
    pub fn session(&self) -> u64 {
        self.session
    }

    /// Execute the optimization (safe to run on any worker thread).
    pub fn run(self) -> FlashcardFitOutput {
        let result = fit(&self.log, &self.start, &self.options);
        FlashcardFitOutput {
            session: self.session,
            result,
        }
    }
}

/// Output produced by [`FlashcardFitJob::run`], handed back to [`FlashcardFitter::finish`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlashcardFitOutput {
    pub session: u64,
    pub result: FitResult,
}

/// Coordinates FSRS parameter fitting for the open notebook, discarding completions if the
/// notebook closed or switched while fitting ran.
#[derive(Debug, Default)]
pub struct FlashcardFitter {
    session: u64,
    running: bool,
    decimal_comma: bool,
    events: Vec<FlashcardsEvent>,
}

impl FlashcardFitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure whether percentages in the summary use a decimal comma (e.g. Polish locale).
    pub fn set_decimal_comma(&mut self, comma: bool) {
        self.decimal_comma = comma;
    }

    /// Whether a fit job is currently in flight.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Notify that a notebook was opened or switched (invalidates any in-flight fit).
    pub fn attach_notebook(&mut self) {
        self.session += 1;
        self.set_running(false);
    }

    /// Notify that the notebook was closed (invalidates any in-flight fit).
    pub fn detach_notebook(&mut self) {
        self.session += 1;
        self.set_running(false);
    }

    /// Read the review log from `vault` and prepare a [`FlashcardFitJob`] to run synchronously
    /// or on a background worker thread. Returns `None` if the vault is not open.
    pub fn prepare(&mut self, vault: &mut Vault, from_defaults: bool) -> Option<FlashcardFitJob> {
        if !vault.is_open() {
            return None;
        }
        let log = review_log(vault);
        let start = if from_defaults {
            *default_weights()
        } else {
            notebook_weights(&vault.config().flashcards)
        };
        self.set_running(true);
        Some(FlashcardFitJob {
            session: self.session,
            log,
            start,
            options: Options::default(),
        })
    }

    /// Apply a completed [`FlashcardFitOutput`] to `vault` if it still belongs to the active
    /// notebook session. Returns `true` if the result belonged to the active session and was
    /// emitted, or `false` if it was dropped because the notebook closed or switched meanwhile.
    pub fn finish(&mut self, vault: Option<&mut Vault>, output: FlashcardFitOutput) -> bool {
        if output.session != self.session {
            return false;
        }
        let Some(vault) = vault.filter(|v| v.is_open()) else {
            self.set_running(false);
            return false;
        };
        self.set_running(false);
        let r = output.result;
        let saved = if r.fitted {
            let mut config = vault.config().clone();
            let weights: Vec<Variant> = r.weights.iter().map(|&w| Variant::Double(w)).collect();
            let mut patch = VariantMap::new();
            patch.insert("fsrsWeights".into(), Variant::List(weights));
            apply_flashcards_config(&mut config.flashcards, &patch) && vault.save_config(&config)
        } else {
            false
        };
        self.events.push(FlashcardsEvent::Fitted {
            result: result_map(&r, saved),
            summary: summary_of(&r, saved, self.decimal_comma),
        });
        true
    }

    /// Convenience synchronous helper: prepare, run, and apply immediately.
    pub fn fit_sync(&mut self, vault: &mut Vault, from_defaults: bool) -> bool {
        let Some(job) = self.prepare(vault, from_defaults) else {
            return false;
        };
        let output = job.run();
        self.finish(Some(vault), output)
    }

    /// Drain all events emitted since the last call.
    pub fn take_events(&mut self) -> Vec<FlashcardsEvent> {
        std::mem::take(&mut self.events)
    }

    fn set_running(&mut self, running: bool) {
        if self.running != running {
            self.running = running;
            self.events.push(FlashcardsEvent::RunningChanged);
        }
    }
}
