//! STUB — replaced by fork B's port of `searchindex.{h,cpp}` on merge.
#![allow(dead_code, unused_variables)]

#[derive(Debug, Default)]
pub struct SearchIndex {
    docs: std::collections::HashMap<String, u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Document {
    _private: (),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: String,
    pub score: f64,
    pub terms: Vec<String>,
    pub literal: usize,
}

impl SearchIndex {
    pub fn prepare(title: &str, aliases: &[String], content: &str) -> Document {
        Document::default()
    }
    pub fn set_document(&mut self, id: &str, doc: Document, content_key: u64) {
        self.docs.insert(id.to_owned(), content_key);
    }
    pub fn remove(&mut self, id: &str) {
        self.docs.remove(id);
    }
    pub fn clear(&mut self) {
        self.docs.clear();
    }
    pub fn squeeze(&mut self) {}
    pub fn contains(&self, id: &str) -> bool {
        self.docs.contains_key(id)
    }
    pub fn len(&self) -> usize {
        self.docs.len()
    }
    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }
    pub fn ids(&self) -> Vec<String> {
        self.docs.keys().cloned().collect()
    }
    pub fn content_key(&self, id: &str) -> u64 {
        self.docs.get(id).copied().unwrap_or(0)
    }
    pub fn search(&self, query: &str, limit: usize) -> Vec<Hit> {
        Vec::new()
    }
}
