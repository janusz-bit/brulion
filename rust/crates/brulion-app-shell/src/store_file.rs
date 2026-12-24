//! A JSON file Brulion keeps in the notebook's `.brulion` folder: `habits.json`.
//!
//! What it holds is written nowhere else, so a file that cannot be read is never taken for one
//! that is not there: reading it is an error, and with it every change that would write over it.
//! Written over is only the file that was read ([`with_newest`]), and never with more than is read
//! of it again ([`StoreFile::limit`]).

use brulion_vault::VaultFs;
use brulion_vault::util::{ReadMark, mark_before_read, parent_dir, save_atomically_stamped};
use serde::Serialize;
use serde_json::Value;

use crate::protocol::{RpcError, UiLanguage};

/// One of the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StoreFile {
    /// Its path in the folder it is kept in.
    pub rel: &'static str,
    /// How many bytes of it are read at most, and so written.
    pub limit: u64,
}

/// Why a file that is there gives nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StoreProblem {
    /// The file system refused it: its reason.
    Unreadable(String),
    /// It holds more than such a file ever does.
    TooLarge,
    /// It is not (whole) JSON of the shape Brulion writes: the parser's reason.
    Damaged(String),
}

/// A file of the notebook that could not be read: `rel` is its path in the notebook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnreadStore {
    pub rel: &'static str,
    pub problem: StoreProblem,
}

impl UnreadStore {
    /// What the user is told, in the view and when a change is refused.
    pub(crate) fn message(&self, language: UiLanguage) -> String {
        let rel = self.rel;
        match (&self.problem, language) {
            (StoreProblem::Unreadable(why), UiLanguage::En) => {
                format!("Could not read the file “{rel}”: {why}. Nothing was changed in it.")
            }
            (StoreProblem::Unreadable(why), UiLanguage::Pl) => {
                format!("Nie udało się odczytać pliku „{rel}”: {why}. Nic w nim nie zmieniono.")
            }
            (StoreProblem::Unreadable(why), UiLanguage::De) => format!(
                "Die Datei „{rel}“ konnte nicht gelesen werden: {why}. An ihr wurde nichts geändert."
            ),
            (StoreProblem::TooLarge, UiLanguage::En) => format!(
                "The file “{rel}” is too large to read. Nothing was changed in it. Restore it from \
                 a backup, or rename it to start with an empty one."
            ),
            (StoreProblem::TooLarge, UiLanguage::Pl) => format!(
                "Plik „{rel}” jest za duży, aby go odczytać. Nic w nim nie zmieniono. Przywróć go \
                 z kopii zapasowej albo zmień jego nazwę, aby zacząć od pustego."
            ),
            (StoreProblem::TooLarge, UiLanguage::De) => format!(
                "Die Datei „{rel}“ ist zu groß zum Lesen. An ihr wurde nichts geändert. Stelle sie \
                 aus einer Sicherung wieder her oder benenne sie um, um mit einer leeren zu \
                 beginnen."
            ),
            (StoreProblem::Damaged(_), UiLanguage::En) => format!(
                "The file “{rel}” is damaged. Nothing was changed in it. Restore it from a backup, \
                 or rename it to start with an empty one."
            ),
            (StoreProblem::Damaged(_), UiLanguage::Pl) => format!(
                "Plik „{rel}” jest uszkodzony. Nic w nim nie zmieniono. Przywróć go z kopii \
                 zapasowej albo zmień jego nazwę, aby zacząć od pustego."
            ),
            (StoreProblem::Damaged(_), UiLanguage::De) => format!(
                "Die Datei „{rel}“ ist beschädigt. An ihr wurde nichts geändert. Stelle sie aus \
                 einer Sicherung wieder her oder benenne sie um, um mit einer leeren zu beginnen."
            ),
        }
    }

    /// A change refused because it would write over the file.
    pub(crate) fn refusal(&self, language: UiLanguage) -> RpcError {
        RpcError::new("store_unreadable", self.message(language))
    }
}

/// The absolute path of `rel` in the notebook at `vault_root`.
pub(crate) fn store_path(vault_root: &str, rel: &str) -> String {
    format!("{}/{rel}", vault_root.trim_end_matches('/'))
}

/// What reading a file gave.
#[derive(Debug)]
pub(crate) struct StoreRead {
    /// `None` when there is no such file, or nothing at all in it.
    pub json: Option<Value>,
    /// The file that was read, for [`write_store`].
    pub mark: ReadMark,
}

/// Reads `file` of the notebook at `vault_root`.
pub(crate) fn read_store(
    fs: &dyn VaultFs,
    vault_root: &str,
    file: StoreFile,
) -> Result<StoreRead, UnreadStore> {
    let path = store_path(vault_root, file.rel);
    let unread = |problem| UnreadStore {
        rel: file.rel,
        problem,
    };
    let mut mark = mark_before_read(fs, &path);
    let bytes = match fs.read(&path, file.limit) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return Err(unread(StoreProblem::TooLarge)),
        Err(_) if is_missing(fs, &path) => {
            return Ok(StoreRead { json: None, mark });
        }
        Err(why) => return Err(unread(StoreProblem::Unreadable(why))),
    };
    let json = if bytes.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        let json = serde_json::from_slice(&bytes);
        Some(json.map_err(|e| unread(StoreProblem::Damaged(e.to_string())))?)
    };
    mark.bytes = bytes;
    Ok(StoreRead { json, mark })
}

/// Whether nothing is at `path`, which could not be read. [`VaultFs::metadata`] has no answer for
/// a file it was refused either, so the listing of the folder says it, and of a folder that is
/// not there the listing of the one above; a listing that is refused says nothing.
fn is_missing(fs: &dyn VaultFs, path: &str) -> bool {
    if fs.metadata(path).is_some() {
        return false;
    }
    let dir = parent_dir(path);
    let name = path.rsplit('/').next().unwrap_or(path);
    match fs.read_dir(&dir) {
        Ok(names) => names.iter().all(|other| other != name),
        Err(_) => dir != path && is_missing(fs, &dir),
    }
}

/// The error of a write that found another file than the one that was read.
const STORE_CHANGED: &str = "store_changed";

/// Writes `value` over `file`, whole or not at all: refused when it would be too large to be read
/// again, or when the file is no longer the one of `mark` ([`with_newest`]; `None` asks for none).
/// What the file of `mark` holds already is not written once more. Gives what the file holds now,
/// for [`put_back_store`].
pub(crate) fn write_store<T: Serialize>(
    fs: &dyn VaultFs,
    vault_root: &str,
    file: StoreFile,
    mark: Option<&ReadMark>,
    value: &T,
    language: UiLanguage,
) -> Result<Vec<u8>, RpcError> {
    let rel = file.rel;
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| RpcError::internal(format!("Could not serialize {rel}: {e}")))?;
    if bytes.len() as u64 > file.limit {
        return Err(RpcError::new(
            "store_too_large",
            too_large_to_write(rel, language),
        ));
    }
    if mark.is_some_and(|mark| !mark.absent && mark.bytes == bytes) {
        return Ok(bytes);
    }
    let path = store_path(vault_root, rel);
    let dir = parent_dir(&path);
    if !fs.create_dir_all(&dir) {
        return Err(RpcError::io(format!("Could not create the folder {dir}")));
    }
    // No mark ever compares equal to a link: what it leads to says whether it is the one that was
    // read, and the write puts the file in its place.
    let is_link = fs.metadata(&path).is_some_and(|meta| meta.is_symlink);
    let as_read = |mark: &ReadMark| holds(fs, &path, file, &mark.bytes);
    let changed = || RpcError::new(STORE_CHANGED, still_changing(rel, language));
    if is_link && !mark.is_none_or(as_read) {
        return Err(changed());
    }
    let expect = mark.filter(|_| !is_link);
    let save = save_atomically_stamped(fs, &path, &bytes, &mut || {}, expect, false);
    if save.changed {
        return Err(changed());
    }
    if !save.ok {
        return Err(RpcError::io(format!(
            "Could not write {rel}: {}",
            save.error
        )));
    }
    Ok(bytes)
}

/// Takes a write of `file` back which another one, of a note, was to go with: what `before` read
/// is there again, byte for byte, or no file when there was none. A file that no longer holds what
/// was `written` is another program's by now and stays.
pub(crate) fn put_back_store(
    fs: &dyn VaultFs,
    vault_root: &str,
    file: StoreFile,
    before: &ReadMark,
    written: &[u8],
) {
    if !before.absent && before.bytes == written {
        return;
    }
    let path = store_path(vault_root, file.rel);
    let mut own = mark_before_read(fs, &path);
    if !holds(fs, &path, file, written) {
        return;
    }
    own.bytes = written.to_vec();
    if before.absent {
        fs.remove_file(&path);
    } else {
        save_atomically_stamped(fs, &path, &before.bytes, &mut || {}, Some(&own), false);
    }
}

/// Whether `path` can be read and holds `bytes`.
fn holds(fs: &dyn VaultFs, path: &str, file: StoreFile, bytes: &[u8]) -> bool {
    matches!(fs.read(path, file.limit), Ok(Some(there)) if there == bytes)
}

/// Makes `change`, which reads a file, changes what it read and writes it: from the start once
/// more when another program (a sync) wrote the file between the two, so that what it brought
/// stays.
pub(crate) fn with_newest<T>(
    mut change: impl FnMut() -> Result<T, RpcError>,
) -> Result<T, RpcError> {
    match change() {
        Err(e) if e.code == STORE_CHANGED => change(),
        done => done,
    }
}

fn too_large_to_write(rel: &str, language: UiLanguage) -> String {
    match language {
        UiLanguage::En => {
            format!("The file “{rel}” would be too large to read again. Nothing was changed in it.")
        }
        UiLanguage::Pl => {
            format!("Plik „{rel}” byłby za duży, aby go potem odczytać. Nic w nim nie zmieniono.")
        }
        UiLanguage::De => format!(
            "Die Datei „{rel}“ wäre danach zu groß zum Lesen. An ihr wurde nichts geändert."
        ),
    }
}

fn still_changing(rel: &str, language: UiLanguage) -> String {
    match language {
        UiLanguage::En => format!(
            "Another program keeps changing the file “{rel}”. Your change was not saved. Try again."
        ),
        UiLanguage::Pl => format!(
            "Inny program wciąż zmienia plik „{rel}”. Twojej zmiany nie zapisano. Spróbuj ponownie."
        ),
        UiLanguage::De => format!(
            "Ein anderes Programm ändert die Datei „{rel}“ gerade. Deine Änderung wurde nicht \
             gespeichert. Versuche es erneut."
        ),
    }
}
