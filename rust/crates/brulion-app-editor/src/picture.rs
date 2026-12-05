//! What the editor knows of a picture by its name (`picturesize.h`: `pictureFormatName`). Whether
//! this device decodes a format is the host's ([`crate::host::EditorHost::can_decode_picture`],
//! [`crate::host::EditorHost::can_decode_format`]): Qt's image plugins in the C++ app.

/// The picture format a file name names, upper case ("PNG", "JPG"); "" without an extension
/// (`pictureFormatName`: after the last '.' of the last path segment, the segment not starting
/// with it).
pub fn picture_format_name(file_name: &str) -> String {
    let slash = file_name.rfind('/').map_or(-1, |s| s as isize);
    let Some(dot) = file_name.rfind('.') else {
        return String::new();
    };
    if dot as isize <= slash + 1 || dot == file_name.len() - 1 {
        return String::new();
    }
    file_name[dot + 1..].to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::picture_format_name;

    #[test]
    fn format_names() {
        assert_eq!(picture_format_name("assets/kot.png"), "PNG");
        assert_eq!(picture_format_name("a/.png"), "");
        assert_eq!(picture_format_name("obraz."), "");
        assert_eq!(picture_format_name("katalog.d/plik"), "");
        assert_eq!(picture_format_name("zdjęcie.jpeg"), "JPEG");
        assert_eq!(picture_format_name("ß.straße"), "STRASSE");
    }
}
