//! `deviceaccess.{h,cpp}`: device permission rows, scope editing, and JSON persistence.

use std::collections::BTreeMap;

use brulion_acp::{DeviceKind, Scope, Scopes, device_kind_name, scope_names, scopes_from};
use brulion_qtjson::{Object, Value};

use crate::devicethreads::DeviceSnapshot;
use crate::types::set_scope_flag;

/// One paired device entry returned by `brulion-cli acp clients --json` (`pairedAccess` input).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairedClient {
    pub id: String,
    pub name: String,
    pub scopes: Vec<String>,
}

/// One row of the Devices / permissions panel (`brulion::shell::DeviceAccess`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceAccess {
    pub key: String,
    pub name: String,
    pub kind: DeviceKind,
    pub connection: String,
    pub scopes: Scopes,
    pub unpairs: bool,
}

impl Default for DeviceAccess {
    fn default() -> Self {
        Self {
            key: String::new(),
            name: String::new(),
            kind: DeviceKind::Computer,
            connection: String::new(),
            scopes: Scopes::NONE,
            unpairs: false,
        }
    }
}

impl DeviceAccess {
    pub fn kind_name(&self) -> &'static str {
        device_kind_name(self.kind)
    }

    pub fn can_see(&self) -> bool {
        self.scopes.contains(Scope::See)
    }

    pub fn can_steer(&self) -> bool {
        self.scopes.contains(Scope::Steer)
    }

    pub fn can_start(&self) -> bool {
        self.scopes.contains(Scope::Start)
    }
}

/// Combines paired clients from this computer's host with live `known` snapshots (`pairedAccess`).
pub fn paired_access(paired: &[PairedClient], known: &[DeviceSnapshot]) -> Vec<DeviceAccess> {
    let mut out = Vec::new();
    for d in paired {
        if d.id.is_empty() {
            continue;
        }
        let mut access = DeviceAccess {
            key: d.id.clone(),
            name: d.name.clone(),
            kind: DeviceKind::Computer,
            connection: String::new(),
            scopes: scopes_from(&d.scopes).unwrap_or(Scopes::NONE),
            unpairs: true,
        };
        let suffix = format!("#{}", access.key);
        for s in known {
            if !s.this_device && s.id.ends_with(&suffix) {
                access.kind = s.kind;
                access.connection = s.connection.clone();
            }
        }
        out.push(access);
    }
    out
}

/// Builds the allow-list rows for a publishing device (`allowedAccess`).
pub fn allowed_access(
    devices: &[DeviceSnapshot],
    allow: &BTreeMap<String, Scopes>,
) -> Vec<DeviceAccess> {
    let fallback = allow.get("*").copied().unwrap_or(Scopes::ALL);
    let mut out = Vec::new();
    for s in devices {
        if s.this_device || s.connection == "notPaired" {
            continue;
        }
        out.push(DeviceAccess {
            key: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind,
            connection: s.connection.clone(),
            scopes: allow.get(&s.id).copied().unwrap_or(fallback),
            unpairs: false,
        });
    }
    out
}

/// Returns a copy of `allow` with `scope` toggled to `on` for `key` (`withScope`).
pub fn with_scope(
    mut allow: BTreeMap<String, Scopes>,
    key: &str,
    scope: Scope,
    on: bool,
) -> BTreeMap<String, Scopes> {
    let fallback = allow.get("*").copied().unwrap_or(Scopes::ALL);
    let current = allow.get(key).copied().unwrap_or(fallback);
    allow.insert(key.to_owned(), set_scope_flag(current, scope, on));
    allow
}

/// Extracts the per-host allow map for a host at `url`, stripping the `<url>#` prefix (`allowFor`).
pub fn allow_for(allow: &BTreeMap<String, Scopes>, url: &str) -> BTreeMap<String, Scopes> {
    let mut out = BTreeMap::new();
    out.insert(
        "*".to_owned(),
        allow.get("*").copied().unwrap_or(Scopes::ALL),
    );
    let prefix = format!("{url}#");
    for (k, &v) in allow {
        if let Some(rest) = k.strip_prefix(&prefix)
            && !rest.is_empty()
        {
            out.insert(rest.to_owned(), v);
        }
    }
    out
}

/// Serializes an allow map to JSON (`allowJson`).
pub fn allow_json(allow: &BTreeMap<String, Scopes>) -> Object {
    let mut o = Object::new();
    for (k, &v) in allow {
        let arr: Vec<Value> = scope_names(v).into_iter().map(Value::from).collect();
        o.insert(k.as_str(), Value::Array(arr));
    }
    o
}

/// Deserializes an allow map from JSON (`allowFromJson`), skipping only empty keys.
///
/// Fails closed: a present key is never dropped, since a dropped key falls back to `"*"` (or
/// [`Scopes::ALL`]) in [`allowed_access`] and [`with_scope`]. Unknown scope names (a newer
/// version's scope) and non-string items are ignored one by one, the known names kept; a value
/// that is not an array gives [`Scopes::NONE`].
pub fn allow_from_json(o: &Object) -> BTreeMap<String, Scopes> {
    let mut out = BTreeMap::new();
    for (k, v) in o.iter() {
        let key = k.as_str();
        if key.is_empty() {
            continue;
        }
        let mut scopes = Scopes::NONE;
        for name in v.as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Ok(known) = scopes_from(&[name.to_owned()]) {
                scopes.insert(known);
            }
        }
        out.insert(key.to_owned(), scopes);
    }
    out
}
