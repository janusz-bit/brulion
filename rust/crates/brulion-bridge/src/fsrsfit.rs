//! FSRS-6's parameters fitted to the flashcards' review log (brulion-fsrsfit) across the bridge:
//! the functions of src/core/fsrsfit/fsrsfit.cpp are facades over these. The 21 parameters cross
//! as a slice or a vector of `f64`; a slice of another length is read as far as it goes, the
//! default's values for the rest (the facade always passes 21).

use brulion_fsrsfit as fsrsfit;

#[cxx::bridge(namespace = "brulion::rs::fsrsfit")]
mod ffi {
    /// A card's memory in FSRS.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Memory {
        stability: f64,
        difficulty: f64,
    }

    /// One grade of the review log.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Review {
        card: String,
        minute: i64,
        grade: i32,
        state: i32,
    }

    /// How a fit runs.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Options {
        iterations: i32,
        learning_rate: f64,
        min_reviews: i32,
        max_reviews: i32,
    }

    /// What a fit found.
    #[derive(Debug, Clone, PartialEq)]
    struct FitResult {
        weights: Vec<f64>,
        fitted: bool,
        cards: i32,
        reviews: i32,
        loss_before: f64,
        loss_after: f64,
    }

    extern "Rust" {
        /// py-fsrs 6.3.3's (and fsrs-rs's) default parameters: 21 numbers.
        fn default_weights() -> Vec<f64>;
        /// `w` inside fsrs-rs's bounds.
        fn clipped(w: &[f64]) -> Vec<f64>;
        /// The memory after a grade `days` whole days after the last review (`has_before`
        /// false: the card's first review, `before` unused).
        fn next(w: &[f64], has_before: bool, before: Memory, grade: i32, days: f64) -> Memory;
        fn retrievability(w: &[f64], days: f64, stability: f64) -> f64;
        /// Is `path` a page of the review log?
        fn is_log_path(path: &str) -> bool;
        /// The reviews of a review-log page's text, in its order.
        fn parse_log(text: &str) -> Vec<Review>;
        fn log_loss(log: &[Review], w: &[f64]) -> f64;
        fn fit(log: &[Review], start: &[f64], options: Options) -> FitResult;
    }
}

use ffi::{FitResult, Memory, Options, Review};

fn weights_of(w: &[f64]) -> fsrsfit::Weights {
    let mut out = *fsrsfit::default_weights();
    for (o, v) in out.iter_mut().zip(w) {
        *o = *v;
    }
    out
}

fn review_of(review: &Review) -> fsrsfit::Review {
    fsrsfit::Review {
        card: review.card.clone(),
        minute: review.minute,
        grade: review.grade,
        state: review.state,
    }
}

fn default_weights() -> Vec<f64> {
    fsrsfit::default_weights().to_vec()
}

fn clipped(w: &[f64]) -> Vec<f64> {
    fsrsfit::clipped(&weights_of(w)).to_vec()
}

fn next(w: &[f64], has_before: bool, before: Memory, grade: i32, days: f64) -> Memory {
    let before = has_before.then_some(fsrsfit::Memory {
        stability: before.stability,
        difficulty: before.difficulty,
    });
    let after = fsrsfit::next(&weights_of(w), before.as_ref(), grade, days);
    Memory {
        stability: after.stability,
        difficulty: after.difficulty,
    }
}

fn retrievability(w: &[f64], days: f64, stability: f64) -> f64 {
    fsrsfit::retrievability(&weights_of(w), days, stability)
}

fn is_log_path(path: &str) -> bool {
    fsrsfit::is_log_path(path)
}

fn parse_log(text: &str) -> Vec<Review> {
    fsrsfit::parse_log(text)
        .into_iter()
        .map(|r| Review {
            card: r.card,
            minute: r.minute,
            grade: r.grade,
            state: r.state,
        })
        .collect()
}

fn log_loss(log: &[Review], w: &[f64]) -> f64 {
    let log: Vec<fsrsfit::Review> = log.iter().map(review_of).collect();
    fsrsfit::log_loss(&log, &weights_of(w))
}

fn fit(log: &[Review], start: &[f64], options: Options) -> FitResult {
    let log: Vec<fsrsfit::Review> = log.iter().map(review_of).collect();
    let options = fsrsfit::Options {
        iterations: u32::try_from(options.iterations).unwrap_or(0),
        learning_rate: options.learning_rate,
        min_reviews: usize::try_from(options.min_reviews).unwrap_or(0),
        // (negative: all of the log, as the C++ takes -1)
        max_reviews: usize::try_from(options.max_reviews).unwrap_or(usize::MAX),
    };
    let result = fsrsfit::fit(&log, &weights_of(start), &options);
    FitResult {
        weights: result.weights.to_vec(),
        fitted: result.fitted,
        cards: i32::try_from(result.cards).unwrap_or(i32::MAX),
        reviews: i32::try_from(result.reviews).unwrap_or(i32::MAX),
        loss_before: result.loss_before,
        loss_after: result.loss_after,
    }
}
