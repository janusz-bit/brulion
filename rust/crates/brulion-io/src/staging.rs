//! What archives unpack into the staging folder instead of memory
//! ([`ZipReadOptions::staging_folder`](crate::zip::ZipReadOptions)): shared by the ZIP and tar
//! readers (`staging_p.h`, and the `QTemporaryFile` use of `zip.cpp` / `tar.cpp`).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use brulion_util::strings::random_text;
use brulion_util::unicode::to_lower;

/// Entries unpacked to a file of the staging folder: pictures, audio, video, PDFs and archives —
/// what importers pass on or unpack (`prepare_import_files`) without reading it.
pub fn is_staged_kind(path: &str) -> bool {
    const EXTENSIONS: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "ico",
        "mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "mp4", "m4v", "mov", "webm", "mkv",
        "avi", "3gp", "pdf", "zip",
    ];
    match path.rfind('.') {
        Some(dot) => EXTENSIONS.contains(&to_lower(&path[dot + 1..]).as_str()),
        None => false,
    }
}

/// A new file `entry-XXXXXX` of the staging folder (as `QTemporaryFile` makes one), removed again
/// unless [`StagedFile::keep`] is called: what a failed unpacking leaves behind is nothing.
#[derive(Debug)]
pub struct StagedFile {
    file: Option<File>,
    path: PathBuf,
    keep: bool,
}

impl StagedFile {
    /// `None` when the folder does not take a new file (missing, read-only, full).
    pub fn create(folder: &str) -> Option<StagedFile> {
        for _ in 0..100 {
            let name = format!(
                "entry-{}",
                random_text(
                    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
                    6
                )
            );
            let path = PathBuf::from(folder).join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    return Some(StagedFile {
                        file: Some(file),
                        path,
                        keep: false,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return None,
            }
        }
        None
    }

    /// False when the piece could not be written (the disk may be full).
    pub fn write(&mut self, piece: &[u8]) -> bool {
        match &mut self.file {
            Some(file) => file.write_all(piece).is_ok(),
            None => false,
        }
    }

    /// Keeps the file: its absolute path.
    pub fn keep(mut self) -> String {
        self.file = None;
        self.keep = true;
        let absolute = std::path::absolute(&self.path).unwrap_or_else(|_| self.path.clone());
        absolute.to_string_lossy().into_owned()
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.keep {
            self.file = None;
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
