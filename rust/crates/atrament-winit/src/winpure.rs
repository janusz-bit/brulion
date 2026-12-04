//! The pure parts of the Windows host (`win32/win32input.cpp`'s appearanceFrom, the file: URLs
//! `win32system.cpp` hands to the shell), compiled and tested on every platform.

use atrament_ui::platform::Appearance;

/// HIGHCONTRAST's flag: high contrast on.
pub const HCF_HIGHCONTRASTON: u32 = 1;

/// From the system's settings: the registry's AppsUseLightTheme (0: dark), HIGHCONTRAST's flags
/// (high contrast wins over dark), client-area animation (off: reduced motion), the registry's
/// TextScaleFactor (100–225 %).
pub fn appearance_from(
    apps_use_light_theme: Option<u32>,
    high_contrast_flags: u32,
    client_area_animation: bool,
    text_scale_factor: Option<u32>,
) -> Appearance {
    let high_contrast = high_contrast_flags & HCF_HIGHCONTRASTON != 0;
    Appearance {
        high_contrast,
        dark: !high_contrast && apps_use_light_theme == Some(0),
        reduced_motion: !client_area_animation,
        text_scale: text_scale_factor.unwrap_or(100).clamp(100, 225) as f32 / 100.0,
    }
}

/// The path a file: URL names, percent-decoded, with Windows' separators (`file:///C:/a%20b` →
/// `C:\a b`, `file://server/share/x` → `\\server\share\x`); none for another scheme or bytes that
/// are no UTF-8.
pub fn file_url_path(url: &str) -> Option<String> {
    if url.len() < 5 || !url[..5].eq_ignore_ascii_case("file:") {
        return None;
    }
    let rest = &url[5..];
    let (host, path) = match rest.strip_prefix("//") {
        Some(r) => match r.find('/') {
            Some(i) => (&r[..i], &r[i..]),
            None => (r, ""),
        },
        None => ("", rest),
    };
    let mut bytes = Vec::with_capacity(path.len());
    let raw = path.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && let (Some(h), Some(l)) = (hex(raw[i + 1]), hex(raw[i + 2]))
        {
            bytes.push(h * 16 + l);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?;
    let mut p = decoded.replace('/', "\\");
    if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
        // "\C:\…" → "C:\…"
        if p.len() >= 3 && p.as_bytes()[0] == b'\\' && p.as_bytes()[2] == b':' {
            p.remove(0);
        }
        Some(p)
    } else {
        Some(format!("\\\\{host}{p}"))
    }
}

fn hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}
