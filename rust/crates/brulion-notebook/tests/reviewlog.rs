//! `tst_notebook_reviewlog`: every month's review-log page in either language is read; other pages
//! are no log, however their lines look; the notebook's own FSRS parameters when it has all 21,
//! the defaults otherwise.

mod common;

use brulion_fsrsfit::default_weights;
use brulion_notebook::{notebook_weights, review_log};
use brulion_vault::config::FlashcardsConfig;
use common::Fixture;

#[test]
fn reads_every_log_page() {
    let mut f = Fixture::open(&[
        (
            "Fiszki/Powtórki 2026-10.md",
            "Powtórki fiszek: 2026-10.\n\n- 2026-10-31 10:00 dobrze · nowa · Peru <!--a1-->\n",
        ),
        (
            "Fiszki/Powtórki 2026-11.md",
            "- 2026-11-02 10:00 znowu · powtórka · Peru <!--a1-->\r\n",
        ),
        (
            "Flashcards/Reviews 2026-11.md",
            "- 2026-11-03 09:00 easy · review · Peru <!--a1-->\n",
        ),
        (
            "Notatki/Powtórki.md",
            "- 2026-11-04 09:00 good · review · Peru <!--a1-->\n",
        ),
        (
            "Fiszki/Słówka.md",
            "- 2026-11-05 09:00 good · review · Peru <!--a1-->\n",
        ),
    ]);
    let log = review_log(&mut f.vault);
    assert_eq!(log.len(), 3);
    let mut grades = Vec::new();
    for r in &log {
        assert_eq!(r.card, "a1");
        grades.push(r.grade);
    }
    grades.sort_unstable();
    assert_eq!(grades, vec![1, 3, 4]);
}

#[test]
fn notebook_weights_rows() {
    let mut c = FlashcardsConfig::default();
    assert_eq!(&notebook_weights(&c), default_weights());
    c.fsrs_weights = vec![1.0, 2.0, 3.0];
    assert_eq!(&notebook_weights(&c), default_weights());
    c.fsrs_weights = default_weights().to_vec();
    c.fsrs_weights[2] = 4.5;
    assert_eq!(notebook_weights(&c)[2], 4.5);
    assert_eq!(notebook_weights(&c)[3], default_weights()[3]);
}
