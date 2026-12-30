//! Free-exercise-db picture URL helper shared by `gym_catalog` and `brulion-app-shell`'s public
//! API (`gym_picture_urls`).
//!
//! Exercise note media scanning (`video::` / `media::` properties and embedded attachments) now
//! lives solely in the `silownia` WebAssembly plugin (`plugins/silownia/src/media.rs`).

/// At most this many catalog frames of one exercise.
const MAX_PICTURES: usize = 8;

/// The catalog frames of an exercise (`<base><source>/<i>.jpg`), empty when the base is not an
/// `https://` folder or the source is not a plain free-exercise-db folder name.
pub fn picture_urls(base: &str, source: &str, count: usize) -> Vec<String> {
    let base = base.trim();
    if !base.starts_with("https://")
        || !base.ends_with('/')
        || base.chars().any(char::is_whitespace)
    {
        return Vec::new();
    }
    let source = source.trim();
    let plain = !source.is_empty()
        && source != "."
        && source != ".."
        && source
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ',' | '\''));
    if !plain {
        return Vec::new();
    }
    (0..count.min(MAX_PICTURES))
        .map(|i| format!("{base}{source}/{i}.jpg"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://raw.githubusercontent.com/yuhonas/free-exercise-db/abc/exercises/";

    #[test]
    fn picture_urls_are_https_frames_only() {
        assert_eq!(
            picture_urls(BASE, "3_4_Sit-Up", 2),
            vec![
                format!("{BASE}3_4_Sit-Up/0.jpg"),
                format!("{BASE}3_4_Sit-Up/1.jpg")
            ]
        );
        assert_eq!(picture_urls(BASE, "Squat", 99).len(), MAX_PICTURES);
        assert!(picture_urls("http://x.example/", "Squat", 2).is_empty());
        assert!(picture_urls(BASE, "a/b", 2).is_empty());
        assert!(picture_urls(BASE, "..", 2).is_empty());
        assert!(picture_urls(BASE, "Zażółć", 2).is_empty());
    }
}
