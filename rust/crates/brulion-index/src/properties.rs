//! The page-property keys and values in use (`properties.cpp`): the suggestions of the
//! "Properties" panel and the type an empty value takes from the notebook.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brulion_markdown::{
    NOTE_MODE_KEY, ParsedNote, PropertySource, PropertyType, Value, infer_property_type,
    property_type_name, property_value_texts,
};
use brulion_text::fold_key;

use crate::textutil::{compare_names, lower, nfc};
use crate::vaultindex::{Entry, PropertyKeyInfo, PropertyValueCount, VaultIndex};

/// One page property of a note: the key as written, its value and where it is written.
struct NoteProperty<'a> {
    key: &'a str,
    value: &'a Value,
    source: PropertySource,
}

/// The YAML frontmatter (without the note mode key), then the leading `key:: value` lines whose
/// keys the YAML does not have.
fn page_properties_of(note: &ParsedNote) -> Vec<NoteProperty<'_>> {
    let mut out = Vec::new();
    let mut yaml_keys: BTreeSet<String> = BTreeSet::new();
    for (key, value) in &note.frontmatter {
        if key == NOTE_MODE_KEY || key.trim().is_empty() {
            continue;
        }
        out.push(NoteProperty {
            key,
            value,
            source: PropertySource::Yaml,
        });
        yaml_keys.insert(lower(key));
    }
    for (key, value) in &note.properties {
        if yaml_keys.contains(key) || key.is_empty() {
            continue;
        }
        if key == NOTE_MODE_KEY && note.frontmatter.contains_key(key) {
            continue;
        }
        out.push(NoteProperty {
            key,
            value,
            source: PropertySource::Logseq,
        });
    }
    out
}

/// Case-insensitive NFC key of a property name or value.
fn folded_key(s: &str) -> String {
    lower(&nfc(s))
}

/// How often each of a few values was counted, in the order first counted.
struct Counts<T> {
    counts: Vec<(T, usize)>,
    total: usize,
}

impl<T: PartialEq + Clone> Counts<T> {
    fn new() -> Self {
        Counts {
            counts: Vec::new(),
            total: 0,
        }
    }
    fn add(&mut self, value: T) {
        self.total += 1;
        match self.counts.iter_mut().find(|c| c.0 == value) {
            Some(c) => c.1 += 1,
            None => self.counts.push((value, 1)),
        }
    }
    /// The value counted most often (ties: the first counted).
    fn most_counted(&self) -> Option<T> {
        let mut best: Option<&(T, usize)> = None;
        for c in &self.counts {
            if best.is_none_or(|b| c.1 > b.1) {
                best = Some(c);
            }
        }
        best.map(|b| b.0.clone())
    }
}

/// The values of the page property with the folded key `key`, most used first.
fn value_counts(entries: &[Arc<Entry>], key: &str) -> Vec<PropertyValueCount> {
    let mut spellings: BTreeMap<String, Counts<String>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for e in entries {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for p in page_properties_of(&e.note) {
            if folded_key(p.key) != key {
                continue;
            }
            for v in property_value_texts(p.key, p.value, p.source) {
                let vk = folded_key(&v);
                if v.is_empty() || seen.contains(&vk) {
                    continue;
                }
                seen.insert(vk.clone());
                spellings
                    .entry(vk.clone())
                    .or_insert_with(|| {
                        order.push(vk.clone());
                        Counts::new()
                    })
                    .add(v);
            }
        }
    }
    let mut out: Vec<PropertyValueCount> = order
        .iter()
        .map(|vk| {
            let s = &spellings[vk];
            PropertyValueCount {
                value: s.most_counted().unwrap_or_default(),
                count: s.total,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| compare_names(&a.value, &b.value))
    });
    out
}

impl VaultIndex {
    /// The page-property keys of all notes, equal keys (case-insensitive, NFC) merged, most used
    /// first, then by key.
    pub fn property_keys(&self) -> Arc<Vec<PropertyKeyInfo>> {
        let cached = self.cache.borrow().property_keys.clone();
        if let Some(list) = cached {
            self.cache.borrow_mut().unread_patches = 0;
            return list;
        }
        struct Acc {
            spellings: Counts<String>,
            types: Counts<PropertyType>,
        }
        let mut acc: BTreeMap<String, Acc> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        let sorted = self.sorted_entries();
        for e in sorted.iter() {
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for p in page_properties_of(&e.note) {
                let k = folded_key(p.key);
                if !seen.insert(k.clone()) {
                    continue;
                }
                let a = acc.entry(k.clone()).or_insert_with(|| {
                    order.push(k.clone());
                    Acc {
                        spellings: Counts::new(),
                        types: Counts::new(),
                    }
                });
                a.spellings.add(p.key.to_owned());
                let t = infer_property_type(p.key, p.value, p.source, PropertyType::Unsupported);
                if t != PropertyType::Unsupported
                    && !property_value_texts(p.key, p.value, p.source).is_empty()
                {
                    a.types.add(t);
                }
            }
        }
        let mut out: Vec<PropertyKeyInfo> = order
            .iter()
            .map(|k| {
                let a = &acc[k];
                let t = a.types.most_counted().unwrap_or(PropertyType::Unsupported);
                PropertyKeyInfo {
                    key: a.spellings.most_counted().unwrap_or_default(),
                    count: a.spellings.total,
                    type_name: if t == PropertyType::Unsupported {
                        String::new()
                    } else {
                        property_type_name(t).to_owned()
                    },
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| compare_names(&a.key, &b.key))
        });
        let list = Arc::new(out);
        self.builds.borrow_mut().property_keys += 1;
        let mut c = self.cache.borrow_mut();
        c.unread_patches = 0;
        c.property_keys = Some(list.clone());
        list
    }

    /// The values written for page property `key` (see `vaultindex.h`): with `prefix` those whose
    /// folded text starts with it, then those containing it; at most `limit`.
    pub fn property_values(
        &self,
        key: &str,
        prefix: &str,
        limit: usize,
    ) -> Vec<PropertyValueCount> {
        let k = folded_key(key.trim());
        if limit == 0 || k.is_empty() {
            return Vec::new();
        }
        self.cache.borrow_mut().unread_patches = 0;
        let cached = self.cache.borrow().property_values.get(&k).cloned();
        let all = match cached {
            Some(all) => all,
            None => {
                let sorted = self.sorted_entries();
                let all = Arc::new(value_counts(&sorted, &k));
                self.cache
                    .borrow_mut()
                    .property_values
                    .insert(k, all.clone());
                all
            }
        };
        let typed = fold_key(prefix.trim());
        if typed.is_empty() {
            return all.iter().take(limit).cloned().collect();
        }
        let mut out = Vec::new();
        let mut contains = Vec::new();
        for v in all.iter() {
            let folded = fold_key(&v.value);
            if folded.starts_with(&typed) {
                out.push(v.clone());
                if out.len() >= limit {
                    return out;
                }
            } else if folded.contains(&typed) {
                contains.push(v.clone());
            }
        }
        let room = limit - out.len();
        out.extend(contains.into_iter().take(room));
        out
    }
}
