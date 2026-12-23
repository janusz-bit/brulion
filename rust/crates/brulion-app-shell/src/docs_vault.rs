//! Embedded offline Brulion Documentation notebooks (`docs/guide/{en,pl,de}/**/*.md`) and
//! non-destructive synchronization into a writable local documentation vault on desktop, Android,
//! and WebAssembly.

use std::collections::HashSet;
use std::io::Read;
use std::sync::OnceLock;

use brulion_notebook::{docs_notebook_folder, docs_notebook_language};
use brulion_qtjson::{Object, Value};
use brulion_text::content_hash;
use brulion_vault::config::{VAULT_CONFIG_PATH, VaultConfig};
use brulion_vault::{ChangeSource, Vault};
use flate2::read::DeflateDecoder;

use crate::protocol::UiLanguage;

/// `LocalStore` key recording content hashes of documentation pages written by Brulion.
pub const DOCS_RECORD_KEY: &str = "docs/written";

/// Default base directory used when the host does not supply an OS app-data directory (e.g. WASM).
pub const DEFAULT_DOCS_BASE_DIR: &str = "/brulion-docs";

const GUIDE_EN_DEFLATE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/guide_en.deflate"));
const GUIDE_PL_DEFLATE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/guide_pl.deflate"));
const GUIDE_DE_DEFLATE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/guide_de.deflate"));

static CACHE_EN: OnceLock<Vec<EmbeddedGuidePage>> = OnceLock::new();
static CACHE_PL: OnceLock<Vec<EmbeddedGuidePage>> = OnceLock::new();
static CACHE_DE: OnceLock<Vec<EmbeddedGuidePage>> = OnceLock::new();

/// One embedded documentation page unpacked from the build-time compressed guide archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedGuidePage {
    pub path: String,
    pub content: String,
}

/// Summary of one non-destructive documentation notebook update pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DocsSyncOutcome {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub kept: usize,
    pub ok: bool,
}

/// Localized folder name of the documentation notebook (`Dokumentacja Brulionu`,
/// `Brulion Documentation`, `Brulion-Dokumentation`).
pub fn docs_notebook_folder_for(language: UiLanguage) -> &'static str {
    docs_notebook_folder(language_code(language))
}

/// Localized table-of-contents / welcome page filename for the documentation notebook.
pub fn docs_welcome_page_for(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "Spis treści.md",
        UiLanguage::En => "Contents.md",
        UiLanguage::De => "Inhalt.md",
    }
}

/// Full normalized path of the documentation notebook for `language` under `base_dir`.
pub fn docs_vault_path(base_dir: &str, language: UiLanguage) -> String {
    let base = clean_slash_path(base_dir);
    let folder = docs_notebook_folder_for(language);
    if base.is_empty() || base == "/" {
        format!("/{folder}")
    } else {
        format!("{base}/{folder}")
    }
}

/// True when `path` points to a documentation notebook for any supported language under `base_dir`.
pub fn is_docs_vault_path(base_dir: &str, path: &str) -> bool {
    let clean_base = clean_slash_path(base_dir);
    let clean_target = clean_slash_path(path);
    if clean_base.is_empty() || clean_target.is_empty() {
        return false;
    }
    if !docs_notebook_language(&clean_base, &clean_target).is_empty() {
        return true;
    }
    for lang in [UiLanguage::Pl, UiLanguage::En, UiLanguage::De] {
        let candidate = docs_vault_path(&clean_base, lang);
        if paths_match(&clean_target, &candidate) {
            return true;
        }
    }
    false
}

/// Lazily inflates and returns all embedded guide pages for `language`.
pub fn embedded_guide_pages(language: UiLanguage) -> &'static [EmbeddedGuidePage] {
    match language {
        UiLanguage::En => CACHE_EN.get_or_init(|| decode_pack(GUIDE_EN_DEFLATE)),
        UiLanguage::Pl => CACHE_PL.get_or_init(|| decode_pack(GUIDE_PL_DEFLATE)),
        UiLanguage::De => CACHE_DE.get_or_init(|| decode_pack(GUIDE_DE_DEFLATE)),
    }
}

/// Non-destructively writes or updates `pages` into `vault`, preserving any page the user edited
/// or deleted while upgrading untouched pages to the latest bundled version.
pub fn sync_docs_vault(vault: &mut Vault, pages: &[EmbeddedGuidePage]) -> DocsSyncOutcome {
    let mut outcome = DocsSyncOutcome {
        ok: true,
        ..DocsSyncOutcome::default()
    };
    if pages.is_empty() {
        return outcome;
    }

    if !vault.exists(VAULT_CONFIG_PATH) {
        let _ = vault.save_config(&VaultConfig::default());
    }

    let has_notes = !vault.markdown_files().is_empty();
    let mut record = if has_notes && vault.store_ref().contains(DOCS_RECORD_KEY) {
        vault
            .store_ref()
            .get(DOCS_RECORD_KEY)
            .as_object()
            .cloned()
            .unwrap_or_default()
    } else {
        Object::new()
    };

    let mut current = HashSet::with_capacity(pages.len());
    for page in pages {
        current.insert(page.path.clone());
        let hash = content_hash(&page.content);
        if !vault.exists(&page.path) {
            if record.contains_key(&page.path) {
                continue; // previously written and deleted by user: keep deleted
            }
            if !vault.write_text(&page.path, &page.content, ChangeSource::Import) {
                outcome.ok = false;
                break;
            }
            record.insert(page.path.as_str(), hash);
            outcome.added += 1;
            continue;
        }

        let on_disk = content_hash(&vault.read_text(&page.path).unwrap_or_default());
        if on_disk == hash {
            record.insert(page.path.as_str(), hash);
        } else if record.value(&page.path).to_qstring() == on_disk {
            if !vault.write_text(&page.path, &page.content, ChangeSource::Import) {
                outcome.ok = false;
                break;
            }
            record.insert(page.path.as_str(), hash);
            outcome.updated += 1;
        } else {
            outcome.kept += 1; // user edits are never overwritten
        }
    }

    if outcome.ok {
        let recorded_paths: Vec<String> = record.keys().map(str::to_owned).collect();
        for path in recorded_paths {
            if current.contains(&path) {
                continue;
            }
            if vault.exists(&path)
                && content_hash(&vault.read_text(&path).unwrap_or_default())
                    == record.value(&path).to_qstring()
            {
                if !vault.remove(&path, ChangeSource::Import) {
                    outcome.ok = false;
                    break;
                }
                outcome.removed += 1;
            }
            record.remove(&path);
        }
    }

    // (Saved by the shell at the end of the request: `crate::device_store`.)
    vault.store().set(DOCS_RECORD_KEY, Value::Object(record));
    outcome
}

fn language_code(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

fn clean_slash_path(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return String::new();
    }
    brulion_qt::clean_path(&trimmed)
        .trim_end_matches('/')
        .to_string()
}

fn paths_match(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn decode_pack(compressed: &[u8]) -> Vec<EmbeddedGuidePage> {
    let mut decoder = DeflateDecoder::new(compressed);
    let mut raw = Vec::new();
    if decoder.read_to_end(&mut raw).is_err() {
        return Vec::new();
    }
    let mut pos = 0usize;
    let Some(count) = read_u32_le(&raw, &mut pos) else {
        return Vec::new();
    };
    let mut pages = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let Some(path_len) = read_u32_le(&raw, &mut pos) else {
            break;
        };
        let Some(path_bytes) = read_slice(&raw, &mut pos, path_len as usize) else {
            break;
        };
        let Some(content_len) = read_u32_le(&raw, &mut pos) else {
            break;
        };
        let Some(content_bytes) = read_slice(&raw, &mut pos, content_len as usize) else {
            break;
        };
        let Ok(path) = std::str::from_utf8(path_bytes) else {
            continue;
        };
        let Ok(content) = std::str::from_utf8(content_bytes) else {
            continue;
        };
        pages.push(EmbeddedGuidePage {
            path: path.to_owned(),
            content: content.to_owned(),
        });
    }
    pages
}

fn read_u32_le(buf: &[u8], pos: &mut usize) -> Option<u32> {
    let end = pos.checked_add(4)?;
    let slice = buf.get(*pos..end)?;
    *pos = end;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_slice<'a>(buf: &'a [u8], pos: &mut usize, len: usize) -> Option<&'a [u8]> {
    let end = pos.checked_add(len)?;
    let slice = buf.get(*pos..end)?;
    *pos = end;
    Some(slice)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use brulion_vault::{MemFs, SystemClock};

    use super::*;

    fn pages(list: &[(&str, &str)]) -> Vec<EmbeddedGuidePage> {
        list.iter()
            .map(|(path, content)| EmbeddedGuidePage {
                path: (*path).to_owned(),
                content: (*content).to_owned(),
            })
            .collect()
    }

    fn open(fs: &MemFs) -> Vault {
        let mut vault = Vault::new(
            "/app/Dokumentacja Brulionu",
            "/app/stan",
            Arc::new(fs.clone()),
            Arc::new(SystemClock),
        );
        vault.open().expect("the documentation notebook opens");
        vault
    }

    /// A new version updates the pages nobody touched, keeps the edited ones, does not bring back
    /// the deleted ones and takes away (to the trash) what is no longer in the guide.
    #[test]
    fn a_new_version_updates_only_what_nobody_touched() {
        let v1 = pages(&[
            ("Spis treści.md", "# Spis treści\n- [[Zadania]]\n"),
            ("Zadania.md", "- [ ] zadanie\n"),
            ("Obliczenia.md", "```calc\n2 + 2\n```\n"),
            ("Stara strona.md", "stara\n"),
            ("Żółw.md", "żółw\n"),
        ]);
        let v2 = pages(&[
            (
                "Spis treści.md",
                "# Spis treści\n- [[Zadania]]\n- [[Wzory]]\n",
            ),
            ("Zadania.md", "- [ ] zadanie ⏫\n"),
            ("Obliczenia.md", "```calc\n2 + 3\n```\n"),
            ("Wzory.md", "$x^2$\n"),
        ]);
        let fs = MemFs::new();
        {
            let mut vault = open(&fs);
            assert_eq!(sync_docs_vault(&mut vault, &v1).added, 5);
            assert!(vault.write_text("Zadania.md", "- [ ] moje\n", ChangeSource::User));
            assert!(vault.write_text("Żółw.md", "mój żółw\n", ChangeSource::User));
            assert!(vault.remove_permanently("Obliczenia.md", ChangeSource::User));
            vault.store().flush();
        }
        {
            let mut vault = open(&fs);
            let sync = sync_docs_vault(&mut vault, &v2);
            assert_eq!(
                sync,
                DocsSyncOutcome {
                    added: 1,
                    updated: 1,
                    removed: 1,
                    kept: 1,
                    ok: true
                }
            );
            let mut text = |path: &str| vault.read_text(path);
            assert_eq!(text("Spis treści.md").as_ref(), Some(&v2[0].content));
            assert_eq!(text("Zadania.md").as_deref(), Some("- [ ] moje\n"));
            assert_eq!(text("Wzory.md").as_ref(), Some(&v2[3].content));
            assert_eq!(text("Żółw.md").as_deref(), Some("mój żółw\n"));
            assert!(!vault.exists("Obliczenia.md") && !vault.exists("Stara strona.md"));
            assert_eq!(vault.trash().len(), 1);
            vault.store().flush();
        }
        let mut vault = open(&fs);
        assert!(vault.remove_permanently("Wzory.md", ChangeSource::User));
        let again = sync_docs_vault(&mut vault, &v2);
        assert_eq!((again.added, again.updated, again.removed), (0, 0, 0));
        assert!(!vault.exists("Wzory.md"));
    }
}
