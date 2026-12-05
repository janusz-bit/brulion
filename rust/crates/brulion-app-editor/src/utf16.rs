//! UTF-16 lengths where the C++ counts them (a limit, a shift of the renderer's UTF-16 hrefs).

/// The text's length in UTF-16 units (`QString::size()`).
pub fn len(text: &str) -> usize {
    brulion_util::strings::utf16_len(text)
}
