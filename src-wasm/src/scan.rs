//! The scanner in the browser: the same pages and the same PDF as the desktop and Android apps make
//! (`brulion-app-scan`, `brulion-docscan`), for the window to download.

use brulion_app_scan::{PageLook, PageSettings};
use brulion_docscan::{MAX_PAGE_SIDE, Point};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Corner {
    x: f64,
    y: f64,
}

#[derive(Debug, Serialize)]
struct FoundCorners {
    detected: bool,
    corners: [Corner; 4],
}

/// As `DocScanPageOptions` of `src-tauri/src/scan_pdf.rs`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PageOptions {
    corners: Option<[Corner; 4]>,
    look: Option<String>,
    rotation_steps: i32,
    brightness: i32,
    contrast: i32,
    max_side: Option<u32>,
}

/// The page's corners on the photo, as JSON: `{ detected, corners: [{ x, y } × 4] }`.
pub fn find_corners_json(jpeg: &[u8]) -> Result<String, String> {
    let (detected, corners) = brulion_app_scan::find_corners(jpeg).map_err(|e| e.to_string())?;
    serde_json::to_string(&FoundCorners {
        detected,
        corners: corners.map(|p| Corner { x: p.x, y: p.y }),
    })
    .map_err(|e| e.to_string())
}

/// The page `options_json` describe on the photo, as a JPEG.
pub fn render_page(jpeg: &[u8], options_json: &str) -> Result<Vec<u8>, String> {
    let options: PageOptions =
        serde_json::from_str(options_json).map_err(|e| format!("EINVAL: {e}"))?;
    let name = options.look.as_deref().unwrap_or("original");
    let settings = PageSettings {
        corners: options
            .corners
            .map(|corners| corners.map(|c| Point::new(c.x, c.y))),
        look: PageLook::named(name)
            .ok_or_else(|| format!("EINVAL: no look of a scanned page is called '{name}'"))?,
        quarter_turns: options.rotation_steps,
        brightness: options.brightness,
        contrast: options.contrast,
        max_side: options.max_side.map_or(MAX_PAGE_SIDE, |side| {
            side.clamp(16, MAX_PAGE_SIDE as u32) as i32
        }),
    };
    brulion_app_scan::render_page(jpeg, &settings)
        .map(|page| page.jpeg)
        .map_err(|e| e.to_string())
}

/// The pages (JPEGs) as one PDF.
pub fn pages_pdf(pages: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("At least one scanned page is required".to_owned());
    }
    if let Some(bad) = pages
        .iter()
        .position(|p| brulion_docscan::jpeg_info(p).is_none())
    {
        return Err(format!(
            "Scanned page {} is not a valid JPEG image",
            bad + 1
        ));
    }
    Ok(brulion_docscan::scan_pdf(pages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_app_scan::image::{render_sample_photo, rgb_to_rgba};
    use brulion_docscan::{Size, jpeg_info};
    use image::ExtendedColorType;
    use image::codecs::jpeg::JpegEncoder;

    #[test]
    fn a_photo_becomes_pages_of_a_pdf() {
        let quad = [(80.0, 60.0), (320.0, 90.0), (300.0, 440.0), (40.0, 400.0)]
            .map(|(x, y)| Point::new(x, y));
        let photo = render_sample_photo(Size::new(400, 500), &quad).expect("photo");
        let rgb: Vec<u8> = rgb_to_rgba(&photo)
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2]])
            .collect();
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 95)
            .encode(&rgb, 400, 500, ExtendedColorType::Rgb8)
            .expect("jpeg");

        let mut options: serde_json::Value =
            serde_json::from_str(&find_corners_json(&jpeg).expect("corners")).expect("json");
        assert_eq!(options["detected"], true);
        assert!((options["corners"][0]["x"].as_f64().unwrap() - 0.2).abs() < 0.02);
        options["maxSide"] = 300.into();
        options["look"] = "bw".into();
        let gray = render_page(&jpeg, &options.to_string()).expect("page");
        options["look"] = "color".into();
        options["rotationSteps"] = 1.into();
        let turned = render_page(&jpeg, &options.to_string()).expect("page");
        let info = |page: &[u8]| {
            let info = jpeg_info(page).expect("jpeg");
            (info.width == 300, info.height == 300, info.components)
        };
        assert_eq!(info(&gray), (false, true, 1));
        assert_eq!(info(&turned), (true, false, 3));

        let pdf = pages_pdf(&[gray.clone(), turned.clone()]).expect("pdf");
        assert!(pdf.starts_with(b"%PDF-"));
        let at = |page: &[u8]| {
            pdf.windows(page.len())
                .position(|w| w == page)
                .expect("in it")
        };
        assert!(at(&gray) < at(&turned), "in the order given");
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        let polish = "zażółć gęślą jaźń".as_bytes();
        assert!(find_corners_json(polish).is_err());
        assert!(render_page(polish, "{}").is_err());
        assert!(render_page(polish, "nie json").is_err());
        assert!(
            render_page(polish, r#"{"look":"sepia"}"#)
                .unwrap_err()
                .contains("sepia")
        );
        assert!(pages_pdf(&[]).is_err());
        assert!(
            pages_pdf(&[polish.to_vec()])
                .unwrap_err()
                .contains("page 1")
        );
    }
}
