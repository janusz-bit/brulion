//! Git's object ids and file modes as GitHub's API names them (`gitobjects.h`).

use brulion_util::unicode::to_lower;
use sha1::{Digest, Sha1};

/// Git's id of a blob holding `content`: the SHA-1 of "blob <size>\0" + content, 40 lower-case
/// hexadecimal digits — what a tree lists for a file, so a file's version is known without
/// downloading it.
pub fn blob_sha(content: &[u8]) -> String {
    let mut hash = Sha1::new();
    hash.update(b"blob ");
    hash.update(content.len().to_string().as_bytes());
    hash.update([0u8]);
    hash.update(content);
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 40 hexadecimal digits (any case).
pub fn is_sha(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The first 7 digits ("a1b2c3d"), as GitHub shows a commit.
pub fn short_sha(sha: &str) -> String {
    let mut units = 0;
    let mut end = 0;
    for (i, c) in sha.char_indices() {
        units += c.len_utf16();
        if units > 7 {
            break;
        }
        end = i + c.len_utf8();
    }
    to_lower(&sha[..end])
}

/// A Git LFS pointer (<https://git-lfs.github.com/spec/v1>): a small text file standing for
/// content kept elsewhere — never a note.
pub fn is_lfs_pointer(content: &[u8]) -> bool {
    // The spec: "version https://git-lfs.github.com/spec/v1" first, at most 1024 bytes; the
    // first pointers named hawser.github.com.
    content.len() <= 1024
        && (content.starts_with(b"version https://git-lfs.github.com/spec/v1\n")
            || content.starts_with(b"version https://hawser.github.com/spec/v1\n"))
}

/// File modes of a tree entry.
pub const FILE_MODE: &str = "100644";
pub const EXECUTABLE_MODE: &str = "100755";
pub const SYMLINK_MODE: &str = "120000";
pub const SUBMODULE_MODE: &str = "160000";
pub const TREE_MODE: &str = "040000";
