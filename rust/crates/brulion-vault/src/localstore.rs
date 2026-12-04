//! STUB (replaced by fork B's port).
use crate::fs::VaultFs;
use brulion_qtjson::{Object, Value};
use std::collections::BTreeMap;
use std::sync::Arc;
pub struct LocalStore {
    map: BTreeMap<String, Value>,
}
impl std::fmt::Debug for LocalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalStore")
    }
}
impl LocalStore {
    pub fn new(_fs: Arc<dyn VaultFs>, _p: &str) -> Self {
        Self {
            map: BTreeMap::new(),
        }
    }
    pub fn get(&self, key: &str) -> Value {
        self.map.get(key).cloned().unwrap_or_default()
    }
    pub fn set(&mut self, key: &str, value: Value) {
        if value.is_undefined() {
            self.map.remove(key);
        } else {
            self.map.insert(key.into(), value);
        }
    }
    pub fn remove(&mut self, key: &str) -> bool {
        self.map.remove(key).is_some()
    }
    pub fn remove_prefix(&mut self, prefix: &str) -> usize {
        let n = self.map.len();
        self.map.retain(|k, _| !k.starts_with(prefix));
        n - self.map.len()
    }
    pub fn keys(&self, prefix: &str) -> Vec<String> {
        self.map
            .keys()
            .filter(|k| k.starts_with(prefix))
            .cloned()
            .collect()
    }
    pub fn values(&self, _prefix: &str) -> Object {
        Object::new()
    }
    pub fn flush(&mut self) -> bool {
        true
    }
    pub fn clear(&mut self) {
        self.map.clear();
    }
    pub fn is_persistent(&self) -> bool {
        false
    }
}
