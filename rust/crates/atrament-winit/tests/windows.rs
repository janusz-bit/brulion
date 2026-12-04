//! The Windows host's pure parts (`winpure.rs`): the appearance from the system's settings
//! (tst_atrament_win32's appearance rows: `win32input.cpp` appearanceFrom) and the path a file: URL
//! names for the shell — run natively and under Wine (check-windows.sh).

use atrament_ui::platform::Appearance;
use atrament_winit::winpure::*;

#[test]
fn appearance_from_the_settings() {
    // Nothing set: light, animations, normal contrast, the text at 100 %.
    assert_eq!(appearance_from(None, 0, true, None), Appearance::default());
    // Apps dark, animations off, text at 150 %.
    assert_eq!(
        appearance_from(Some(0), 0, false, Some(150)),
        Appearance {
            dark: true,
            reduced_motion: true,
            high_contrast: false,
            text_scale: 1.5
        }
    );
    // High contrast wins over the dark theme; the scale clamped to 100–225 %.
    let a = appearance_from(Some(0), HCF_HIGHCONTRASTON, true, Some(400));
    assert!(a.high_contrast && !a.dark);
    assert_eq!(a.text_scale, 2.25);
    assert_eq!(appearance_from(Some(1), 0, true, Some(50)).text_scale, 1.0);
    assert!(!appearance_from(Some(1), 0, true, None).dark);
}

#[test]
fn file_urls_as_paths() {
    assert_eq!(
        file_url_path("file:///C:/Notatki/za%C5%BC%C3%B3%C5%82%C4%87%20ja%C5%BA%C5%84.md")
            .as_deref(),
        Some("C:\\Notatki\\zażółć jaźń.md")
    );
    assert_eq!(
        file_url_path("FILE://localhost/D:/a%20b").as_deref(),
        Some("D:\\a b")
    );
    assert_eq!(
        file_url_path("file://serwer/udział/plik.txt").as_deref(),
        Some("\\\\serwer\\udział\\plik.txt")
    );
    // A broken escape stays as it is; bytes that are no UTF-8: none; another scheme: none.
    assert_eq!(
        file_url_path("file:///C:/100%").as_deref(),
        Some("C:\\100%")
    );
    assert_eq!(file_url_path("file:///C:/%ff"), None);
    assert_eq!(file_url_path("https://example.org"), None);
}

#[test]
fn file_dialog_filters_from_mime_types() {
    let f = file_dialog_filters(&[
        "image/*".into(),
        "application/pdf".into(),
        "image/png".into(),
    ]);
    assert_eq!(
        f,
        [
            (
                "image/*, application/pdf, image/png".to_string(),
                "*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.svg;*.pdf".to_string()
            ),
            ("*.*".to_string(), "*.*".to_string())
        ]
    );
    assert_eq!(
        file_dialog_filters(&["TEXT/MARKDOWN".into()])[0].1,
        "*.md;*.markdown"
    );
    // Nothing known (or nothing asked): all files, no filter.
    assert!(file_dialog_filters(&["application/x-brulion".into()]).is_empty());
    assert!(file_dialog_filters(&[]).is_empty());
}
