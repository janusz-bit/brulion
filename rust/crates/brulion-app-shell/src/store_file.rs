//! The JSON files Brulion keeps in the notebook's `.brulion` folder: `habits.json` (the ticks
//! entered in the view), `macros.json` and `ext-approvals.json`.
//!
//! What they hold is written nowhere else, so a file that cannot be read is never taken for one
//! that is not there: reading it is an error, and with it every change that would write over it.
//! Written over is only the file that was read ([`with_newest`]), and never with more than is read
//! of it again ([`StoreFile::limit`]).
//! A single value this version does not understand (a hand edit, a newer Brulion on another
//! device) costs that value and not the file: it is left out, and written back as it was until
//! the value itself is changed here ([`Kept`]).

use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, DerefMut};

use brulion_vault::VaultFs;
use brulion_vault::util::{ReadMark, mark_before_read, parent_dir, save_atomically_stamped};
use serde::de::DeserializeOwned;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value};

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
    /// There is no such file.
    pub absent: bool,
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
            return Ok(StoreRead {
                json: None,
                absent: true,
                mark,
            });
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
    Ok(StoreRead {
        json,
        absent: false,
        mark,
    })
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

/// `json` read as `T` with what was not understood in it; damaged when not even `must` can be.
pub(crate) fn understand_store<T: Serialize + DeserializeOwned>(
    file: StoreFile,
    json: &Value,
    must: &[&str],
) -> Result<(T, Vec<KeptValue>), UnreadStore> {
    understand(json, must).ok_or_else(|| UnreadStore {
        rel: file.rel,
        problem: StoreProblem::Damaged(format!("unexpected content: {must:?}")),
    })
}

/// The error of a write that found another file than the one that was read.
pub(crate) const STORE_CHANGED: &str = "store_changed";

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

/// A value of an entry this version could not read, or does not know.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KeptValue {
    key: String,
    raw: Value,
    /// What the entry has at `key` instead; while it still has it, `raw` is written back.
    read_as: Option<Value>,
}

/// An entry of a list with the values of it this version could not read. They go where it goes,
/// not by its id: two entries can have the same one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stored<T> {
    entry: T,
    kept: Vec<KeptValue>,
}

impl<T> Stored<T> {
    pub(crate) fn into_entry(self) -> T {
        self.entry
    }

    /// Whether the file has another value at `key` than the entry, one that was not understood.
    pub(crate) fn is_unread(&self, key: &str) -> bool {
        self.kept.iter().any(|value| value.key == key)
    }

    /// What was not understood at `key` is about a value that is no more: it is not written back.
    pub(crate) fn forget_unread(&mut self, key: &str) {
        self.kept.retain(|value| value.key != key);
    }
}

impl<T: Serialize> Stored<T> {
    /// The lists (or maps) at `keys` of the entry are now what the notes say: nobody changed them
    /// here, so what was not understood in them stays beside what the notes brought.
    pub(crate) fn follow_notes(&mut self, keys: &[&str]) {
        if !keys.iter().any(|key| self.is_unread(key)) {
            return;
        }
        let Ok(Value::Object(entry)) = serde_json::to_value(&self.entry) else {
            return;
        };
        for value in &mut self.kept {
            if keys.contains(&value.key.as_str()) {
                value.rebase(entry.get(&value.key).cloned());
            }
        }
    }
}

impl KeptValue {
    /// The entry has `now` in place of what was read of `raw`.
    fn rebase(&mut self, now: Option<Value>) {
        if now == self.read_as {
            return;
        }
        match (&mut self.raw, &now) {
            (Value::Array(raw), Some(Value::Array(now))) => {
                let read = self.read_as.as_ref().and_then(Value::as_array);
                raw.retain(|item| read.is_none_or(|read| !read.contains(item)));
                raw.splice(0..0, now.iter().cloned());
            }
            (Value::Object(raw), now) => {
                let read = self.read_as.as_ref().and_then(Value::as_object);
                raw.retain(|key, _| read.is_none_or(|read| !read.contains_key(key)));
                if let Some(Value::Object(now)) = now {
                    raw.extend(now.clone());
                }
            }
            _ => {}
        }
        self.read_as = now;
    }
}

impl<T> From<T> for Stored<T> {
    fn from(entry: T) -> Self {
        Self {
            entry,
            kept: Vec::new(),
        }
    }
}

impl<T> Deref for Stored<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.entry
    }
}

impl<T> DerefMut for Stored<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.entry
    }
}

/// What of a store file this version could not read, to be written back as it was, and the file it
/// was read from.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Kept {
    pub mark: Option<ReadMark>,
    /// Values of the file itself, beside its entries.
    pub file: Vec<KeptValue>,
    /// Values of the entries of a map that were read, by the entry's key.
    pub values: HashMap<String, Vec<KeptValue>>,
    /// Entries of a list of which nothing could be read.
    pub entries: Vec<Value>,
    /// Entries of a map of which nothing could be read.
    pub keyed: BTreeMap<String, Value>,
}

impl Kept {
    /// The entries of a list that can be read; the others are kept.
    pub(crate) fn read_list<T: Serialize + DeserializeOwned>(
        &mut self,
        list: Vec<Value>,
        must: &[&str],
    ) -> Vec<Stored<T>> {
        let mut entries = Vec::with_capacity(list.len());
        for raw in list {
            match understand::<T>(&raw, must) {
                Some((entry, kept)) => entries.push(Stored { entry, kept }),
                None => self.entries.push(raw),
            }
        }
        entries
    }

    /// `entries` as they go into the file, those nothing could be read of after them.
    pub(crate) fn write_list<'a, T: Serialize>(
        &self,
        entries: &'a [Stored<T>],
    ) -> Vec<Written<'a, T>> {
        entries
            .iter()
            .map(|stored| written(&stored.entry, &stored.kept))
            .chain(self.entries.iter().map(|raw| Written::Json(raw.clone())))
            .collect()
    }

    /// The entries of a map that can be read; the others are kept.
    pub(crate) fn read_map<T: Serialize + DeserializeOwned>(
        &mut self,
        map: BTreeMap<String, Value>,
        must: &[&str],
    ) -> BTreeMap<String, T> {
        let mut entries = BTreeMap::new();
        for (key, raw) in map {
            match understand::<T>(&raw, must) {
                Some((entry, kept)) => {
                    if !kept.is_empty() {
                        self.values.insert(key.clone(), kept);
                    }
                    entries.insert(key, entry);
                }
                None => {
                    self.keyed.insert(key, raw);
                }
            }
        }
        entries
    }

    /// `entries` as they go into the file, with those nothing could be read of whose place no
    /// other one took.
    pub(crate) fn write_map<'a, T: Serialize>(
        &self,
        entries: &'a BTreeMap<String, T>,
    ) -> BTreeMap<String, Written<'a, T>> {
        let raw = self
            .keyed
            .iter()
            .map(|(key, raw)| (key.clone(), Written::Json(raw.clone())));
        let own = entries.iter().map(|(key, entry)| {
            let kept = self.values.get(key).map_or(&[][..], Vec::as_slice);
            (key.clone(), written(entry, kept))
        });
        raw.chain(own).collect()
    }
}

/// An entry on its way into the file: as this version writes it, or with the values kept for it.
#[derive(Debug)]
pub(crate) enum Written<'a, T> {
    Own(&'a T),
    Json(Value),
}

impl<T: Serialize> Serialize for Written<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Own(entry) => entry.serialize(serializer),
            Self::Json(value) => value.serialize(serializer),
        }
    }
}

/// `entry` with the values of `kept` it did not change.
pub(crate) fn written<'a, T: Serialize>(entry: &'a T, kept: &[KeptValue]) -> Written<'a, T> {
    if kept.is_empty() {
        return Written::Own(entry);
    }
    let Ok(Value::Object(mut out)) = serde_json::to_value(entry) else {
        return Written::Own(entry);
    };
    for value in kept {
        if out.get(&value.key) == value.read_as.as_ref() {
            out.insert(value.key.clone(), value.raw.clone());
        }
    }
    Written::Json(Value::Object(out))
}

/// `raw` read as a `T` value by value, with those that are not understood or not known; `None`
/// when it is no object or one of its `must` values cannot be read.
fn understand<T: Serialize + DeserializeOwned>(
    raw: &Value,
    must: &[&str],
) -> Option<(T, Vec<KeptValue>)> {
    let raw = raw.as_object()?;
    let mut bad: Vec<&String> = Vec::new();
    let whole = parse::<T>(raw);
    let value = match whole {
        Some(value) => value,
        None => {
            let base: Map<String, Value> = raw
                .iter()
                .filter(|(key, _)| must.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            parse::<T>(&base)?;
            let mut good = base.clone();
            for (key, value) in raw.iter().filter(|(key, _)| !base.contains_key(*key)) {
                let reads = |value: &Value| {
                    let mut probe = base.clone();
                    probe.insert(key.clone(), value.clone());
                    parse::<T>(&probe).is_some()
                };
                if reads(value) {
                    good.insert(key.clone(), value.clone());
                    continue;
                }
                bad.push(key);
                if let Some(part) = readable_part(value, reads) {
                    good.insert(key.clone(), part);
                }
            }
            parse::<T>(&good)?
        }
    };
    let read = serde_json::to_value(&value).ok()?;
    let kept = raw
        .iter()
        .filter(|(key, _)| bad.contains(key) || read.get(key.as_str()).is_none())
        .map(|(key, raw)| KeptValue {
            key: key.clone(),
            raw: raw.clone(),
            read_as: read.get(key.as_str()).cloned(),
        })
        .collect();
    Some((value, kept))
}

/// A list or a map without the elements that `reads` refuses; `None` when nothing is left to ask.
fn readable_part(value: &Value, reads: impl Fn(&Value) -> bool) -> Option<Value> {
    let part = match value {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .filter(|item| reads(&Value::Array(vec![(*item).clone()])))
                .cloned()
                .collect(),
        ),
        Value::Object(items) => Value::Object(
            items
                .iter()
                .filter(|(key, item)| {
                    let one = Map::from_iter([((*key).clone(), (*item).clone())]);
                    reads(&Value::Object(one))
                })
                .map(|(key, item)| (key.clone(), item.clone()))
                .collect(),
        ),
        _ => return None,
    };
    reads(&part).then_some(part)
}

fn parse<T: DeserializeOwned>(object: &Map<String, Value>) -> Option<T> {
    serde_json::from_value(Value::Object(object.clone())).ok()
}
