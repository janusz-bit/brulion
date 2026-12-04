//! STUB (replaced by fork A's port).
use crate::config::{ParsedVaultConfig, VaultConfig};
use brulion_qtjson::{Object, Value};
pub fn note_names() -> Vec<&'static str> {
    vec!["Notebook settings.md", "Ustawienia notatnika.md"]
}
pub fn is_settings_note(_content: &str) -> bool {
    false
}
pub fn merged_over(base: &ParsedVaultConfig, _note: &str) -> ParsedVaultConfig {
    base.clone()
}
pub fn changed_settings(_a: &VaultConfig, _b: &VaultConfig) -> Object {
    Object::new()
}
pub fn with_setting(note: &str, _key: &str, _value: &Value) -> String {
    note.to_string()
}
