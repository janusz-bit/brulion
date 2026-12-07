//! Startup configuration, command-line parsing, font discovery, and platform path resolution
//! (`src/app/entry/appentry.h`, `src/app/entry/linux/linuxstart.{h,cpp}`,
//! `src/app/entry/android/brulionprogram.cpp`).

use brulion_qt::dir_file_path;

/// Fallback font families configured by `makeApp` (`appentry.cpp:fontsOf`).
pub const FALLBACK_FONT_FAMILIES: [&str; 3] = ["Brulion Emoji", "Brulion Math", "Brulion Inter"];

/// Font file extensions recognized when scanning a fonts directory (`FontCollection::addFontFilesIn`).
pub const FONT_EXTENSIONS: [&str; 3] = ["ttf", "otf", "ttc"];

/// What a platform hands the app at startup (`brulion::app::AppStart`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AppStart {
    /// Notebook folder (UTF-8 path; created when missing; on Android a SAF tree URI or app path).
    pub notebook: String,
    /// App data directory (the notebook's device state lives under it).
    pub data_dir: String,
    /// App configuration directory (settings).
    pub config_dir: String,
    /// BCP 47 locale tag (`"pl-PL"`); empty means the system default.
    pub locale: String,
    /// True on touch-first devices (phones): prompts say "Tap" rather than "Click".
    pub touch: bool,
    /// Serialized view state returned by `save_state()` before the process ended, or empty.
    pub saved_state: String,
}

/// Narrow desktop environment hook (`QStandardPaths` + `QLocale::system().bcp47Name()`).
pub trait DesktopEnv: std::fmt::Debug {
    fn app_data_dir(&self) -> String;
    fn app_config_dir(&self) -> String;
    fn system_locale(&self) -> String;
}

/// Narrow filesystem hook for font folder probing and listing (R7).
pub trait EntryFs: std::fmt::Debug {
    /// Returns true if `path` exists and is a directory.
    fn dir_exists(&self, path: &str) -> bool;
    /// Lists direct regular-file names (non-recursive, excluding subdirectories) in `dir`.
    fn list_files(&self, dir: &str) -> Vec<String>;
}

/// Result of [`linux_start`] (used by both the Linux and Windows entries).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopStart {
    pub start: AppStart,
    /// Directories to scan for font files, in priority order (`<fonts_dir>/ui`, then `<fonts_dir>`).
    pub font_dirs: Vec<String>,
}

/// Resolves the app's fonts folder (`linuxstart.cpp:fontsFolder`):
/// 1. `variable` (`BRULION_ATRAMENT_FONTS`) when non-empty;
/// 2. `<program_dir>/../share/brulion/fonts` when that folder exists;
/// 3. `source_fonts` (the source tree's `assets/fonts` for an in-tree build).
pub fn fonts_folder(
    variable: &str,
    program_dir: &str,
    source_fonts: &str,
    dir_exists: impl Fn(&str) -> bool,
) -> String {
    if !variable.is_empty() {
        return variable.to_owned();
    }
    let installed = dir_file_path(program_dir, "../share/brulion/fonts");
    if dir_exists(&installed) {
        installed
    } else {
        source_fonts.to_owned()
    }
}

/// Convenience wrapper around [`fonts_folder`] using an [`EntryFs`].
pub fn fonts_folder_on_fs(
    variable: &str,
    program_dir: &str,
    source_fonts: &str,
    fs: &dyn EntryFs,
) -> String {
    fonts_folder(variable, program_dir, source_fonts, |p| fs.dir_exists(p))
}

/// Returns the ordered directories searched for font files under `fonts_dir`: `<fonts_dir>/ui`
/// first, then `<fonts_dir>`.
pub fn font_search_dirs(fonts_dir: &str) -> Vec<String> {
    vec![dir_file_path(fonts_dir, "ui"), fonts_dir.to_owned()]
}

/// True when `file_name` ends with a supported font extension (`.ttf`, `.otf`, `.ttc`,
/// ASCII case-insensitive).
pub fn is_font_file(file_name: &str) -> bool {
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    FONT_EXTENSIONS
        .iter()
        .any(|wanted| ext.eq_ignore_ascii_case(wanted))
}

/// Collects font file paths from `fonts_dir/ui` and `fonts_dir` (non-recursive, skipping
/// non-font files and deeper subdirectories, matching `tst_app_entry_linux::fontsOfTheFolder`).
pub fn collect_font_files(fonts_dir: &str, fs: &dyn EntryFs) -> Vec<String> {
    let mut out = Vec::new();
    for dir in font_search_dirs(fonts_dir) {
        if !fs.dir_exists(&dir) {
            continue;
        }
        let mut names = fs.list_files(&dir);
        names.sort();
        for name in names {
            if is_font_file(&name) {
                out.push(dir_file_path(&dir, &name));
            }
        }
    }
    out
}

/// Parses desktop command-line arguments (`linuxstart.cpp:linuxStart`, shared by Linux and
/// Windows): takes the last `--vault <folder>` whose flag is not `arguments[0]`, fills standard
/// data/config/locale paths from `env`, and sets up the font search directories for `fonts_dir`.
///
/// Returns `Err("--vault <notebook folder>")` when `--vault` is missing, at index 0, or empty.
pub fn linux_start<S: AsRef<str>>(
    arguments: &[S],
    fonts_dir: &str,
    env: &dyn DesktopEnv,
) -> Result<DesktopStart, String> {
    let option = arguments
        .iter()
        .rposition(|a| a.as_ref() == "--vault")
        .filter(|&idx| idx > 0);
    let vault = option
        .and_then(|idx| arguments.get(idx + 1))
        .map(AsRef::as_ref)
        .unwrap_or("");
    if vault.is_empty() {
        return Err("--vault <notebook folder>".to_owned());
    }
    Ok(DesktopStart {
        start: AppStart {
            notebook: vault.to_owned(),
            data_dir: env.app_data_dir(),
            config_dir: env.app_config_dir(),
            locale: env.system_locale(),
            touch: false,
            saved_state: String::new(),
        },
        font_dirs: font_search_dirs(fonts_dir),
    })
}

/// Inputs passed from Android's Activity (`AndroidStart` in `android/brulionprogram.cpp`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AndroidStartInput {
    pub files_dir: String,
    pub locale: String,
    pub saved_state: String,
}

/// Computed Android startup configuration (`brulionprogram.cpp:startOf`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidStartConfig {
    pub start: AppStart,
    /// APK asset directories to scan for fonts (`["fonts/ui", "fonts"]`).
    pub asset_font_dirs: [&'static str; 2],
}

/// Builds the Android [`AppStart`] and APK font asset directories from [`AndroidStartInput`].
pub fn android_start(input: &AndroidStartInput) -> AndroidStartConfig {
    AndroidStartConfig {
        start: AppStart {
            notebook: format!("{}/notebook", input.files_dir),
            data_dir: format!("{}/data", input.files_dir),
            config_dir: format!("{}/config", input.files_dir),
            locale: input.locale.clone(),
            touch: true,
            saved_state: input.saved_state.clone(),
        },
        asset_font_dirs: ["fonts/ui", "fonts"],
    }
}
