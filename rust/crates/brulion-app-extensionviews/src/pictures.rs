//! Pictures line logic (`extensionpictures.cpp`): screen-reader names, problem messages,
//! responsive 3:2 grid geometry, waiting-pictures button state, and spinner timing cadence.

use brulion_extensions::viewtree::Picture;
use brulion_qurl::{ParsingMode, Url};
use brulion_tr::tr;

use crate::host::{ExtensionViewSource, PictureShown};

/// Horizontal/vertical gap between picture tiles (`kGap`).
pub const PICTURE_GAP: f32 = 8.0;
/// Maximum height of one picture box in logical pixels (`kMaxBox`).
pub const MAX_PICTURE_BOX_HEIGHT: f32 = 360.0;

/// Screen-reader name of a picture: `alt`, else `caption`, else the file name of `src`
/// (`ExtensionPageView::pictureName`).
pub fn picture_name(p: &Picture) -> String {
    if !p.alt.is_empty() {
        return p.alt.clone();
    }
    if !p.caption.is_empty() {
        return p.caption.clone();
    }
    url_file_name(&p.src)
}

/// Extracts the file name portion of a URL/path (`QUrl::fileName`).
pub fn url_file_name(src: &str) -> String {
    let url = Url::parse(src, ParsingMode::Tolerant);
    let path = url.path_decoded();
    match path.rfind('/') {
        Some(slash) => path[slash + 1..].to_owned(),
        None => path,
    }
}

/// Message explaining why a picture does not show (`""` when `"ready"` or `"loading"`)
/// (`ExtensionPageView::pictureProblem`).
pub fn picture_problem(p: &Picture, shown: &PictureShown) -> String {
    match shown.state.as_str() {
        "ready" | "loading" => String::new(),
        "missing" => tr!(
            "ShellExtensionView",
            "No picture “%1” in the notebook",
            p.src
        ),
        "ask" => tr!("ShellExtensionView", "Picture from %1", p.host),
        _ => {
            if shown.error.is_empty() {
                tr!("ShellExtensionView", "The picture could not be loaded")
            } else {
                shown.error.clone()
            }
        }
    }
}

/// Screen-reader description for a picture tile (`"Loading"` in context `"BSpinner"` while loading,
/// otherwise [`picture_problem`]).
pub fn picture_aria_description(p: &Picture, shown: &PictureShown) -> String {
    if shown.state == "loading" {
        tr!("BSpinner", "Loading")
    } else {
        picture_problem(p, shown)
    }
}

/// Fallback error text when a ready picture fails to decode (`extensionpictures.cpp:100`).
pub fn picture_decode_error(shown: &PictureShown) -> String {
    if shown.error.is_empty() {
        tr!("ShellExtensionView", "The picture could not be loaded")
    } else {
        shown.error.clone()
    }
}

/// Computed 3:2 tile grid dimensions (`extensionpictures.cpp:175-178`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PictureGridLayout {
    pub per_line: usize,
    pub width: f32,
    pub height: f32,
}

/// Computes tile count per row and box dimensions for `count` pictures in `line_width`.
pub fn picture_grid_layout(line_width: f32, count: usize, touch: bool) -> PictureGridLayout {
    let max_per_line = if touch { 2 } else { 4 };
    let per_line = count.clamp(1, max_per_line);
    let width = ((line_width - (per_line - 1) as f32 * PICTURE_GAP) / per_line as f32).floor();
    let height = (width * 2.0 / 3.0).round().min(MAX_PICTURE_BOX_HEIGHT);
    PictureGridLayout {
        per_line,
        width,
        height,
    }
}

/// Button shown beneath a pictures line when internet pictures are waiting or failed
/// (`extensionpictures.cpp:190-196`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureWaitingButton {
    pub label: String,
    pub icon: &'static str,
}

/// Resolves the waiting-pictures action button (`None` when `waiting` is empty).
pub fn picture_waiting_button(waiting: &str) -> Option<PictureWaitingButton> {
    if waiting.is_empty() {
        return None;
    }
    if waiting == "failed" {
        Some(PictureWaitingButton {
            label: tr!("ShellExtensionView", "Try again"),
            icon: "refresh-cw",
        })
    } else {
        Some(PictureWaitingButton {
            label: tr!("ShellExtensionView", "Show the pictures"),
            icon: "eye",
        })
    }
}

/// Whether any picture in any row of `source` is currently in `"loading"` state
/// (`ExtensionPageView::keepTurning`).
pub fn any_picture_loading(source: &dyn ExtensionViewSource) -> bool {
    (0..source.row_count()).any(|row| {
        source
            .pictures_shown_at(row)
            .is_some_and(|shown| shown.iter().any(|s| s.state == "loading"))
    })
}

/// Desired repaint cadence in milliseconds for the loading spinner (`33` ms normally, `100` ms
/// with reduced motion, `None` when nothing is loading).
pub const fn spinner_tick_interval_ms(any_loading: bool, reduced_motion: bool) -> Option<u32> {
    if !any_loading {
        None
    } else if reduced_motion {
        Some(100)
    } else {
        Some(33)
    }
}

/// Effective spinner clock time in milliseconds (`BSpinner`: 850 ms period normally, slowed by
/// `850 / 2400` under reduced motion).
pub const fn spinner_phase_ms(elapsed_ms: u64, reduced_motion: bool) -> u64 {
    if reduced_motion {
        elapsed_ms.saturating_mul(850) / 2400
    } else {
        elapsed_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_problems_and_waiting_button() {
        let local = Picture {
            src: "assets/kot.png".into(),
            alt: "Kot".into(),
            caption: "Mruczek".into(),
            web: false,
            host: String::new(),
        };
        assert_eq!(picture_name(&local), "Kot");

        let web = Picture {
            src: "https://example.org/pies.png".into(),
            alt: String::new(),
            caption: String::new(),
            web: true,
            host: "example.org".into(),
        };
        assert_eq!(picture_name(&web), "pies.png");

        let ask = PictureShown {
            state: "ask".into(),
            ..PictureShown::default()
        };
        assert_eq!(picture_problem(&web, &ask), "Picture from example.org");
        assert_eq!(
            picture_aria_description(&web, &ask),
            "Picture from example.org"
        );

        let loading = PictureShown {
            state: "loading".into(),
            ..PictureShown::default()
        };
        assert_eq!(picture_problem(&web, &loading), "");
        assert_eq!(picture_aria_description(&web, &loading), "Loading");

        let missing = PictureShown {
            state: "missing".into(),
            ..PictureShown::default()
        };
        assert_eq!(
            picture_problem(&local, &missing),
            "No picture “assets/kot.png” in the notebook"
        );

        let failed = PictureShown {
            state: "failed".into(),
            error: String::new(),
            ..PictureShown::default()
        };
        assert_eq!(
            picture_problem(&web, &failed),
            "The picture could not be loaded"
        );

        assert_eq!(picture_waiting_button(""), None);
        assert_eq!(
            picture_waiting_button("ask"),
            Some(PictureWaitingButton {
                label: "Show the pictures".into(),
                icon: "eye",
            })
        );
        assert_eq!(
            picture_waiting_button("failed"),
            Some(PictureWaitingButton {
                label: "Try again".into(),
                icon: "refresh-cw",
            })
        );
    }

    #[test]
    fn grid_layout_and_spinner_timing() {
        let two = picture_grid_layout(688.0, 2, false);
        assert_eq!(two.per_line, 2);
        assert_eq!(two.width, 340.0);
        assert_eq!(two.height, 227.0);

        let touch = picture_grid_layout(300.0, 4, true);
        assert_eq!(touch.per_line, 2);
        assert_eq!(touch.width, 146.0);

        assert_eq!(spinner_tick_interval_ms(false, false), None);
        assert_eq!(spinner_tick_interval_ms(true, false), Some(33));
        assert_eq!(spinner_tick_interval_ms(true, true), Some(100));
        assert_eq!(spinner_phase_ms(2400, true), 850);
    }
}
