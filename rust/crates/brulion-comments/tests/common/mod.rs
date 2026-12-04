//! An in-memory notebook for the store's tests: what `CommentFiles` asks of a vault.

use std::collections::BTreeMap;

use brulion_comments::{COMMENTS_FOLDER, CommentFiles};

/// Files by vault path; removed ones go to `trash`.
#[derive(Debug, Default)]
pub struct MemFiles {
    pub files: BTreeMap<String, String>,
    pub trash: Vec<String>,
    /// Writes fail (a full disk).
    pub fail_writes: bool,
    /// Every write, in order.
    pub writes: Vec<String>,
}

impl CommentFiles for MemFiles {
    fn comment_folder_files(&self) -> Vec<String> {
        let prefix = format!("{COMMENTS_FOLDER}/");
        self.files
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix))
            .filter(|name| !name.contains('/'))
            .map(str::to_string)
            .collect()
    }
    fn read_text(&mut self, path: &str) -> Option<String> {
        self.files.get(path).cloned()
    }
    fn write_text(&mut self, path: &str, text: &str) -> bool {
        if self.fail_writes {
            return false;
        }
        self.writes.push(path.to_string());
        self.files.insert(path.to_string(), text.to_string());
        true
    }
    fn exists(&mut self, path: &str) -> bool {
        self.files.contains_key(path)
    }
    fn remove(&mut self, path: &str) -> bool {
        if self.files.remove(path).is_some() {
            self.trash.push(path.to_string());
            true
        } else {
            false
        }
    }
}
