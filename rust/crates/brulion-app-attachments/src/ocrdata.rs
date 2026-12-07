//! OCR language and discovery rules (`src/platform/ocrdata.{h,cpp}`).
//!
//! Pure helpers shared by [`crate::AttachmentIndexer`] and host OCR backends: mapping UI/spelling
//! language codes to Tesseract's ISO 639-2 codes, resolving the user's `"auto"` or explicit
//! language list against installed models, and finding candidate library / tessdata paths.

use brulion_qt::{clean_path, eq_ignoring_case};
use brulion_util::unicode::{is_space, to_lower};

fn add_unique(out: &mut Vec<String>, entry: &str) {
    if !entry.is_empty() && !out.iter().any(|existing| existing == entry) {
        out.push(entry.to_owned());
    }
}

/// The Tesseract library files to try, in order (`platform::tesseractLibraryCandidates`).
///
/// Empty when `env_library` is `"none"` (case-insensitive).
pub fn tesseract_library_candidates(
    env_library: &str,
    built_in: &str,
    windows: bool,
    windows_dirs: &[String],
) -> Vec<String> {
    let mut out = Vec::new();
    let env = env_library.trim();
    if eq_ignoring_case(env, "none") {
        return out;
    }
    add_unique(&mut out, env);
    add_unique(&mut out, built_in.trim());
    if windows {
        const NAMES: [&str; 6] = [
            "libtesseract-5.dll",
            "tesseract55.dll",
            "tesseract54.dll",
            "tesseract53.dll",
            "libtesseract-4.dll",
            "tesseract41.dll",
        ];
        for dir in windows_dirs {
            if dir.is_empty() {
                continue;
            }
            for name in NAMES {
                add_unique(&mut out, &clean_path(&format!("{dir}/{name}")));
            }
        }
        for name in NAMES {
            add_unique(&mut out, name);
        }
    } else {
        add_unique(&mut out, "libtesseract.so.5");
        add_unique(&mut out, "libtesseract.so.4");
    }
    out
}

/// The folders that may hold Tesseract `*.traineddata` models (`platform::tessdataCandidates`).
pub fn tessdata_candidates(
    user_dir: &str,
    env_dirs: &[String],
    built_in: &[String],
    library_dir: &str,
    windows: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |dir: &str| {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            add_unique(&mut out, &clean_path(trimmed));
        }
    };
    add(user_dir);
    for dir in env_dirs {
        add(dir);
    }
    for dir in built_in {
        add(dir);
    }
    if !library_dir.is_empty() {
        add(&format!("{library_dir}/../share/tessdata"));
        add(&format!("{library_dir}/tessdata"));
    }
    if !windows {
        for dir in [
            "/usr/share/tesseract-ocr/5/tessdata",
            "/usr/share/tesseract-ocr/4.00/tessdata",
            "/usr/share/tessdata",
            "/usr/share/tesseract/tessdata",
            "/usr/local/share/tessdata",
        ] {
            add(dir);
        }
    }
    out
}

/// The languages of model files (`*.traineddata`), sorted and unique (`platform::tessdataLanguages`).
///
/// `"osd"`, `"equ"`, and names outside `[A-Za-z0-9_-]{2,32}` are left out.
pub fn tessdata_languages(files: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for file in files {
        let Some(name) = file.strip_suffix(".traineddata") else {
            continue;
        };
        if name == "osd"
            || name == "equ"
            || !(2..=32).contains(&name.len())
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            continue;
        }
        add_unique(&mut out, name);
    }
    out.sort();
    out
}

/// Tesseract's code for a UI or spelling language (`"pl"` → `"pol"`, `"pt_BR"` → `"por"`), or `""`
/// when unknown (`platform::tesseractCode`).
pub fn tesseract_code(language: &str) -> &'static str {
    let trimmed = to_lower(language.trim());
    let primary = match trimmed.find(['-', '_']) {
        Some(cut) if cut > 0 => &trimmed[..cut],
        _ => trimmed.as_str(),
    };
    match primary {
        "pl" => "pol",
        "en" => "eng",
        "de" => "deu",
        "fr" => "fra",
        "es" => "spa",
        "it" => "ita",
        "pt" => "por",
        "nl" => "nld",
        "cs" => "ces",
        "sk" => "slk",
        "uk" => "ukr",
        "ru" => "rus",
        "lt" => "lit",
        "lv" => "lav",
        "hu" => "hun",
        "sv" => "swe",
        "da" => "dan",
        "nb" | "no" => "nor",
        "fi" => "fin",
        "be" => "bel",
        "ro" => "ron",
        "el" => "ell",
        "tr" => "tur",
        _ => "",
    }
}

/// The languages OCR reads, joined with `'+'` (`platform::ocrLanguagesFor`).
///
/// `"auto"` or empty picks the UI language and English (falling back to the first installed model
/// if neither is installed). Explicit settings split on `','`, `'+'`, and whitespace and keep only
/// installed codes in order without duplicates.
pub fn ocr_languages_for(setting: &str, ui_language: &str, installed: &[String]) -> String {
    let mut wanted = Vec::new();
    let trimmed = setting.trim();
    let is_auto = trimmed.is_empty() || eq_ignoring_case(trimmed, "auto");
    if is_auto {
        add_unique(&mut wanted, tesseract_code(ui_language));
        add_unique(&mut wanted, "eng");
    } else {
        for part in trimmed.split(|c: char| c == ',' || c == '+' || is_space(c)) {
            if part.is_empty() {
                continue;
            }
            let lower = to_lower(part);
            if installed.iter().any(|s| s == part) {
                add_unique(&mut wanted, part);
            } else if installed.iter().any(|s| s == &lower) {
                add_unique(&mut wanted, &lower);
            } else {
                add_unique(&mut wanted, tesseract_code(part));
            }
        }
    }
    let mut out = Vec::new();
    for code in &wanted {
        if installed.iter().any(|s| s == code) {
            add_unique(&mut out, code);
        }
    }
    if out.is_empty()
        && is_auto
        && let Some(first) = installed.first()
    {
        out.push(first.clone());
    }
    out.join("+")
}
