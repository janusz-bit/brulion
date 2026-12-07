//! The rows of "Move to…" (`src/app/shell/folderchoices.h/.cpp`, docs/UI.md "Folders"):
//! the notebook's root, the folders matching a query (fuzzy-ranked by name then path, at most
//! 100), and a new-folder row for a typed name that does not match an existing folder.

use brulion_qt::arg;
use brulion_text::fold_key;
use brulion_util::unicode::to_lower;

use crate::fuzzy::fuzzy_rank_list;

/// Translated texts supplied by the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderChoiceTexts {
    /// e.g. `"Notebook root"`.
    pub root_name: String,
    /// e.g. `"New folder “%1”"`.
    pub new_folder: String,
    /// e.g. `"Create it and move here"` / `"Create it"`.
    pub create_subtitle: String,
}

/// One row of the folder chooser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderChoice {
    pub folder: String,
    pub title: String,
    pub subtitle: String,
    pub icon: String,
    pub create: bool,
    pub disabled: bool,
}

/// Build the rows of the folder picker / "Move to…" dialog (`shell::folderChoices`).
///
/// * Excludes `own_folder` and its subfolders when `own_folder` is non-empty.
/// * Includes the notebook root (`""`) when `query` is empty or the folded `texts.root_name`
///   contains the folded query.
/// * Ranks remaining folders with [`fuzzy_rank_list`] (at most 100).
/// * Appends a `"folder-plus"` creation row when the trimmed query without leading/trailing `/`
///   is non-empty and matches no candidate folder case-insensitively.
/// * Marks `current_folder` (non-create row) disabled when `moving` is true.
pub fn folder_choices(
    all_folders: &[String],
    query: &str,
    own_folder: &str,
    current_folder: &str,
    moving: bool,
    texts: &FolderChoiceTexts,
) -> Vec<FolderChoice> {
    let folders: Vec<String> = if own_folder.is_empty() {
        all_folders.to_vec()
    } else {
        let in_own = format!("{own_folder}/");
        all_folders
            .iter()
            .filter(|f| f.as_str() != own_folder && !f.starts_with(&in_own))
            .cloned()
            .collect()
    };

    let q = query.trim();
    let mut out = Vec::new();
    let mut push_row =
        |folder: String, title: String, subtitle: String, icon: &str, create: bool| {
            let disabled = moving && !create && folder == current_folder;
            out.push(FolderChoice {
                folder,
                title,
                subtitle,
                icon: icon.to_owned(),
                create,
                disabled,
            });
        };

    if q.is_empty() || fold_key(&texts.root_name).contains(&fold_key(q)) {
        push_row(
            String::new(),
            texts.root_name.clone(),
            String::new(),
            "house",
            false,
        );
    }

    let names: Vec<String> = folders
        .iter()
        .map(|f| match f.rfind('/') {
            Some(slash) => f[slash + 1..].to_owned(),
            None => f.clone(),
        })
        .collect();

    for r in fuzzy_rank_list(q, &names, 100, &folders) {
        let f = &folders[r.index];
        let subtitle = match f.rfind('/') {
            Some(slash) => f[..slash].to_owned(),
            None => String::new(),
        };
        push_row(f.clone(), names[r.index].clone(), subtitle, "folder", false);
    }

    let typed = q.trim_matches('/');
    if !typed.is_empty() {
        let lower = to_lower(typed);
        if !folders.iter().any(|f| to_lower(f) == lower) {
            push_row(
                typed.to_owned(),
                arg(&texts.new_folder, &[typed]),
                texts.create_subtitle.clone(),
                "folder-plus",
                true,
            );
        }
    }

    out
}
