//! Discovery of system and bundled Hunspell `.aff`/`.dic` dictionaries on desktop platforms
//! (ported and extended from `src/platform/spelldictionaries.cpp`).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::encoding::is_known_dictionary_encoding;
use crate::hunspell::detect_aff_encoding;
use crate::languages::primary_language;

/// How many leading bytes of a `.aff` file to inspect for a `SET` encoding directive during
/// directory discovery.
const AFF_HEADER_PROBE_BYTES: u64 = 8192;

/// One discovered Hunspell `.aff`/`.dic` dictionary pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellDictionary {
    /// Primary language subtag (`"pl"`, `"en"`, `"de"`, …).
    pub language: String,
    /// File stem without `.aff`/`.dic` (`"pl_PL"`, `"en_US"`, …).
    pub name: String,
    /// Path to the `.aff` affix file.
    pub aff_path: PathBuf,
    /// Path to the `.dic` word list file.
    pub dic_path: PathBuf,
}

/// Preference rank of a dictionary `name` within `language`: lower wins.
fn rank_of(language: &str, name: &str) -> usize {
    match language {
        "pl" => usize::from(name != "pl_PL"),
        "en" => {
            const ORDER: &[&str] = &["en_US", "en_GB", "en_CA", "en_AU"];
            ORDER
                .iter()
                .position(|&candidate| candidate == name)
                .unwrap_or(ORDER.len())
        }
        "de" => {
            const ORDER: &[&str] = &["de_DE", "de_AT", "de_CH"];
            ORDER
                .iter()
                .position(|&candidate| candidate == name)
                .unwrap_or(ORDER.len())
        }
        _ => 0,
    }
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, candidate: PathBuf) {
    if candidate.as_os_str().is_empty() {
        return;
    }
    if !dirs.iter().any(|existing| existing == &candidate) {
        dirs.push(candidate);
    }
}

/// Expands a LibreOffice `extensions` directory into its `dict-*` subdirectories, sorted by name.
pub fn expand_libreoffice_extension_dirs(extensions_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(extensions_dir) else {
        return Vec::new();
    };
    let mut subdirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let lower = name.to_string_lossy().to_ascii_lowercase();
            if lower.starts_with("dict-") {
                let path = entry.path();
                if path.is_dir() {
                    return Some(path);
                }
            }
            None
        })
        .collect();
    subdirs.sort();
    subdirs
}

/// Builds the ordered, deduplicated list of directories to search for Hunspell dictionaries.
pub fn dictionary_dirs(
    dic_path_var: &str,
    list_separator: char,
    app_dir: Option<&Path>,
    extra_dirs: &[PathBuf],
    xdg_data_dirs: &[PathBuf],
    system_dirs: &[PathBuf],
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for raw in dic_path_var.split(list_separator) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            push_unique_dir(&mut dirs, PathBuf::from(trimmed));
        }
    }
    if let Some(app) = app_dir
        && !app.as_os_str().is_empty()
    {
        push_unique_dir(&mut dirs, app.join("dictionaries"));
        if let Some(parent) = app.parent() {
            push_unique_dir(&mut dirs, parent.join("share").join("hunspell"));
            push_unique_dir(&mut dirs, parent.join("Resources").join("dictionaries"));
        }
    }
    for d in extra_dirs {
        push_unique_dir(&mut dirs, d.clone());
    }
    for data_dir in xdg_data_dirs {
        if data_dir.as_os_str().is_empty() {
            continue;
        }
        push_unique_dir(&mut dirs, data_dir.join("hunspell"));
        push_unique_dir(&mut dirs, data_dir.join("myspell"));
        push_unique_dir(&mut dirs, data_dir.join("myspell").join("dicts"));
    }
    for sys in system_dirs {
        push_unique_dir(&mut dirs, sys.clone());
    }
    dirs
}

/// Returns the standard desktop Hunspell search directories for the current OS and environment
/// (`DICPATH`, app-relative folders, `$XDG_DATA_HOME` / `$XDG_DATA_DIRS`, NixOS and Nix profile
/// paths, standard system folders, and LibreOffice dictionary extensions).
pub fn system_dictionary_dirs(app_dir: Option<&Path>) -> Vec<PathBuf> {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let dic_path = std::env::var("DICPATH").unwrap_or_default();

    let mut extra_dirs = Vec::new();
    if let Ok(extra) = std::env::var("BRULION_SPELL_DICTIONARY_DIRS") {
        for raw in extra.split(sep) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                extra_dirs.push(PathBuf::from(trimmed));
            }
        }
    }

    let mut data_dirs = Vec::new();
    if let Ok(xdg_home) = std::env::var("XDG_DATA_HOME")
        && !xdg_home.trim().is_empty()
    {
        data_dirs.push(PathBuf::from(xdg_home.trim()));
    } else if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        data_dirs.push(PathBuf::from(home.trim()).join(".local").join("share"));
    }

    if let Ok(xdg_dirs) = std::env::var("XDG_DATA_DIRS") {
        for raw in xdg_dirs.split(sep) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                data_dirs.push(PathBuf::from(trimmed));
            }
        }
    }

    #[cfg_attr(not(any(unix, windows)), allow(unused_mut))]
    let mut system_dirs = Vec::new();

    #[cfg(windows)]
    {
        for var in ["APPDATA", "LOCALAPPDATA"] {
            if let Ok(dir) = std::env::var(var)
                && !dir.trim().is_empty()
            {
                system_dirs.push(PathBuf::from(dir.trim()).join("hunspell"));
            }
        }
        for var in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
            if let Ok(dir) = std::env::var(var)
                && !dir.trim().is_empty()
            {
                let ext = PathBuf::from(dir.trim())
                    .join("LibreOffice")
                    .join("share")
                    .join("extensions");
                system_dirs.extend(expand_libreoffice_extension_dirs(&ext));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            system_dirs.push(PathBuf::from(home.trim()).join("Library").join("Spelling"));
        }
        system_dirs.push(PathBuf::from("/Library/Spelling"));
        system_dirs.extend(expand_libreoffice_extension_dirs(Path::new(
            "/Applications/LibreOffice.app/Contents/Resources/extensions",
        )));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // NixOS system and user profile dictionary locations.
        system_dirs.push(PathBuf::from("/run/current-system/sw/share/hunspell"));
        system_dirs.push(PathBuf::from("/run/current-system/sw/share/myspell"));
        if let Ok(home) = std::env::var("HOME")
            && !home.trim().is_empty()
        {
            let nix_profile = PathBuf::from(home.trim())
                .join(".nix-profile")
                .join("share");
            system_dirs.push(nix_profile.join("hunspell"));
            system_dirs.push(nix_profile.join("myspell"));
        }
        if let Ok(user) = std::env::var("USER")
            && !user.trim().is_empty()
        {
            let per_user = PathBuf::from("/etc/profiles/per-user")
                .join(user.trim())
                .join("share");
            system_dirs.push(per_user.join("hunspell"));
            system_dirs.push(per_user.join("myspell"));
        }
        system_dirs.push(PathBuf::from(
            "/nix/var/nix/profiles/default/share/hunspell",
        ));

        // Standard Linux / BSD FHS locations.
        system_dirs.push(PathBuf::from("/usr/share/hunspell"));
        system_dirs.push(PathBuf::from("/usr/share/myspell"));
        system_dirs.push(PathBuf::from("/usr/share/myspell/dicts"));
        system_dirs.push(PathBuf::from("/usr/local/share/hunspell"));
        system_dirs.push(PathBuf::from("/usr/local/share/myspell"));

        // LibreOffice bundled dictionary extensions.
        for ext in [
            "/usr/share/libreoffice/share/extensions",
            "/usr/lib/libreoffice/share/extensions",
            "/usr/lib64/libreoffice/share/extensions",
            "/opt/libreoffice/share/extensions",
            "/run/current-system/sw/lib/libreoffice/share/extensions",
        ] {
            system_dirs.extend(expand_libreoffice_extension_dirs(Path::new(ext)));
        }
    }

    dictionary_dirs(
        &dic_path,
        sep,
        app_dir,
        &extra_dirs,
        &data_dirs,
        &system_dirs,
    )
}

fn is_readable_file(path: &Path) -> bool {
    path.is_file() && File::open(path).is_ok()
}

fn aff_has_supported_encoding(aff_path: &Path) -> bool {
    let Ok(file) = File::open(aff_path) else {
        return false;
    };
    let mut buf = Vec::new();
    if file
        .take(AFF_HEADER_PROBE_BYTES)
        .read_to_end(&mut buf)
        .is_err()
    {
        return false;
    }
    match detect_aff_encoding(&buf) {
        Some(enc) => is_known_dictionary_encoding(&enc),
        None => true,
    }
}

/// Scans `dirs` in priority order and returns the best readable `.aff`/`.dic` pair found for each
/// primary language subtag, sorted by language code.
pub fn find_dictionaries(dirs: &[PathBuf]) -> Vec<SpellDictionary> {
    type Key = (usize, String, usize);
    let mut best: BTreeMap<String, (Key, SpellDictionary)> = BTreeMap::new();

    for (dir_idx, dir) in dirs.iter().enumerate() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut aff_paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("aff"))
            })
            .collect();
        aff_paths.sort();

        for aff_path in aff_paths {
            let Some(stem) = aff_path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let name = stem.to_owned();
            let dic_path = dir.join(format!("{name}.dic"));
            if !is_readable_file(&aff_path) || !is_readable_file(&dic_path) {
                continue;
            }
            if !aff_has_supported_encoding(&aff_path) {
                continue;
            }
            let language = primary_language(&name);
            if language.is_empty() {
                continue;
            }
            let key: Key = (rank_of(&language, &name), name.clone(), dir_idx);
            if let Some((existing_key, _)) = best.get(&language)
                && &key >= existing_key
            {
                continue;
            }
            best.insert(
                language.clone(),
                (
                    key,
                    SpellDictionary {
                        language,
                        name,
                        aff_path,
                        dic_path,
                    },
                ),
            );
        }
    }

    best.into_values().map(|(_, dict)| dict).collect()
}
