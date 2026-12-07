//! Secrets, PBKDF2 password hashes, PKCE verification, and persistent OAuth state
//! (`src/cli/oauth.{h,cpp}`).
//!
//! State file format: `"brulion-mcp-auth/1"` (byte-for-byte JSON schema compatibility with C++).

use std::collections::HashMap;
use std::fmt;

use brulion_acp::isotime::{iso_ms, parse_iso_ms};
use brulion_crypto::{
    Hash, constant_time_equals as ct_eq, pbkdf2, random_bytes as crypto_random, sha256,
};
use brulion_qt::base64;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

use crate::host::{FsHandle, std_fs};

/// On-disk state file format tag (`brulion-mcp-auth/1`).
pub const FORMAT: &str = "brulion-mcp-auth/1";
/// PBKDF2-HMAC-SHA256 iterations for new remote MCP password hashes (OWASP 2023).
pub const PASSWORD_ITERATIONS: u32 = 600_000;
/// Shortest password accepted by `mcp password` and `--password-file`.
pub const MIN_PASSWORD_LENGTH: usize = 8;
const MAX_ITERATIONS: u32 = 10_000_000;
const MAX_STATE_BYTES: usize = 16 * 1024 * 1024;

/// URL-safe unpadded Base64 (`QByteArray::Base64UrlEncoding | OmitTrailingEquals`).
pub fn base64url(bytes: &[u8]) -> String {
    let std_b64 = base64::encode(bytes);
    std_b64
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

/// Cryptographically secure random bytes.
pub fn random_bytes(count: usize) -> Vec<u8> {
    crypto_random(count, None)
}

/// Random token (`prefix` + unpadded base64url of `bytes` random bytes).
pub fn random_token(prefix: &str, bytes: usize) -> String {
    format!("{prefix}{}", base64url(&random_bytes(bytes)))
}

/// Unpadded base64url of SHA-256(`token`), used as the stored lookup hash of bearer/refresh tokens.
pub fn token_hash(token: &str) -> String {
    base64url(&sha256(token.as_bytes()))
}

/// Constant-time byte comparison.
pub fn constant_time_equals(a: &[u8], b: &[u8]) -> bool {
    ct_eq(a, b)
}

fn derive_pbkdf2(password: &[u8], salt: &[u8], iterations: u32) -> Vec<u8> {
    pbkdf2(Hash::Sha256, password, salt, iterations, 32).to_vec()
}

/// Hashes `password` as `pbkdf2-sha256$<iterations>$<base64(salt)>$<base64(key)>`.
pub fn hash_password(password: &str, iterations: u32) -> String {
    let salt = random_bytes(16);
    let key = derive_pbkdf2(password.as_bytes(), &salt, iterations);
    format!(
        "pbkdf2-sha256${iterations}${}${}",
        base64::encode(&salt),
        base64::encode(&key)
    )
}

struct ParsedHash {
    iterations: u32,
    salt: Vec<u8>,
    key: Vec<u8>,
}

fn parse_hash(stored: &str) -> Option<ParsedHash> {
    let parts: Vec<&str> = stored.trim().split('$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2-sha256" {
        return None;
    }
    let iterations = parts[1].parse::<u32>().ok()?;
    if !(1..=MAX_ITERATIONS).contains(&iterations) {
        return None;
    }
    let salt = base64::decode_strict(parts[2].as_bytes())?;
    let key = base64::decode_strict(parts[3].as_bytes())?;
    if salt.len() < 4 || key.len() != 32 {
        return None;
    }
    Some(ParsedHash {
        iterations,
        salt,
        key,
    })
}

/// True when `text` is a valid `pbkdf2-sha256$...` password hash.
pub fn is_password_hash(text: &str) -> bool {
    parse_hash(text).is_some()
}

/// Verifies `password` against a stored PBKDF2-HMAC-SHA256 hash in constant time.
pub fn verify_password(stored: &str, password: &str) -> bool {
    let Some(parsed) = parse_hash(stored) else {
        return false;
    };
    let derived = derive_pbkdf2(password.as_bytes(), &parsed.salt, parsed.iterations);
    constant_time_equals(&derived, &parsed.key)
}

/// True when `challenge` is a valid 43-character unpadded base64url SHA-256 PKCE S256 challenge.
pub fn is_pkce_challenge(challenge: &str) -> bool {
    challenge.len() == 43
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// RFC 7636 S256 verifier check (43–128 chars of `[A-Za-z0-9._~-]`, SHA-256 matches `challenge`).
pub fn pkce_matches(verifier: &str, challenge: &str) -> bool {
    if !(43..=128).contains(&verifier.len()) {
        return false;
    }
    if !verifier
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
    {
        return false;
    }
    let computed = base64url(&sha256(verifier.as_bytes()));
    constant_time_equals(computed.as_bytes(), challenge.as_bytes())
}

// ---- Times --------------------------------------------------------------------------------------

/// Formats UTC milliseconds as ISO 8601 (`Qt::ISODateWithMs`), or `""` when `None`.
pub fn time_text(ms: Option<i64>) -> String {
    ms.map(iso_ms).unwrap_or_default()
}

/// Parses an ISO 8601 timestamp into UTC milliseconds (`None` if invalid/empty).
pub fn parse_time(text: &str) -> Option<i64> {
    if text.is_empty() {
        return None;
    }
    parse_iso_ms(text)
}

// ---- Persistent state ---------------------------------------------------------------------------

/// A stored token hash and its UTC expiry (ms since Unix epoch).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Token {
    pub hash: String,
    pub expires: Option<i64>,
}

/// A dynamically registered OAuth client (RFC 7591).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub name: String,
    pub redirect_uris: Vec<String>,
    /// `"none"`, `"client_secret_basic"`, or `"client_secret_post"`.
    pub auth_method: String,
    pub secret_hash: String,
    pub uri: String,
    pub software_id: String,
    pub software_version: String,
    pub created: Option<i64>,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            redirect_uris: Vec::new(),
            auth_method: "none".to_owned(),
            secret_hash: String::new(),
            uri: String::new(),
            software_id: String::new(),
            software_version: String::new(),
            created: None,
        }
    }
}

/// One authorized connection (grant) with its active access tokens and rotating refresh token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub id: String,
    pub client_id: String,
    pub client_name: String,
    /// `"registered"` or `"metadata"`.
    pub client_kind: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub resource: String,
    pub created: Option<i64>,
    pub last_used: Option<i64>,
    pub refreshed: Option<i64>,
    pub access: Vec<Token>,
    pub refresh: Token,
    /// Previous refresh token kept during the short grace window after rotation.
    pub previous: Token,
    pub previous_rotated: Option<i64>,
    /// Older refresh token hashes kept for reuse detection.
    pub retired: Vec<Token>,
}

impl Default for Grant {
    fn default() -> Self {
        Self {
            id: String::new(),
            client_id: String::new(),
            client_name: String::new(),
            client_kind: "registered".to_owned(),
            redirect_uri: String::new(),
            scopes: Vec::new(),
            resource: String::new(),
            created: None,
            last_used: None,
            refreshed: None,
            access: Vec::new(),
            refresh: Token::default(),
            previous: Token::default(),
            previous_rotated: None,
            retired: Vec::new(),
        }
    }
}

impl Grant {
    pub fn can_write(&self) -> bool {
        self.scopes.iter().any(|s| s == "notes:write")
    }
}

/// Full contents of `mcp-auth.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct State {
    pub password: String,
    pub clients: Vec<Client>,
    pub grants: Vec<Grant>,
}

fn token_json(token: &Token) -> Value {
    let mut o = Object::new();
    o.insert("hash", token.hash.as_str());
    o.insert("expires", time_text(token.expires));
    Value::Object(o)
}

fn token_from(value: &Value) -> Token {
    let o = value.to_object();
    Token {
        hash: o.value("hash").to_qstring(),
        expires: parse_time(&o.value("expires").to_qstring()),
    }
}

fn string_vec(value: &Value) -> Vec<String> {
    value
        .items()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

fn json_strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

impl State {
    pub fn client(&self, id: &str) -> Option<&Client> {
        self.clients.iter().find(|c| c.id == id)
    }

    pub fn grant(&self, id: &str) -> Option<&Grant> {
        self.grants.iter().find(|g| g.id == id)
    }

    pub fn grant_mut(&mut self, id: &str) -> Option<&mut Grant> {
        self.grants.iter_mut().find(|g| g.id == id)
    }

    pub fn to_json(&self) -> Object {
        let mut client_list = Vec::with_capacity(self.clients.len());
        for c in &self.clients {
            let mut o = Object::new();
            o.insert("id", c.id.as_str());
            o.insert("name", c.name.as_str());
            o.insert("redirectUris", json_strings(&c.redirect_uris));
            o.insert("authMethod", c.auth_method.as_str());
            o.insert("created", time_text(c.created));
            if !c.secret_hash.is_empty() {
                o.insert("secretHash", c.secret_hash.as_str());
            }
            if !c.uri.is_empty() {
                o.insert("uri", c.uri.as_str());
            }
            if !c.software_id.is_empty() {
                o.insert("softwareId", c.software_id.as_str());
            }
            if !c.software_version.is_empty() {
                o.insert("softwareVersion", c.software_version.as_str());
            }
            client_list.push(Value::Object(o));
        }

        let mut grant_list = Vec::with_capacity(self.grants.len());
        for g in &self.grants {
            let access: Vec<Value> = g.access.iter().map(token_json).collect();
            let retired: Vec<Value> = g.retired.iter().map(token_json).collect();
            let mut o = Object::new();
            o.insert("id", g.id.as_str());
            o.insert("client", g.client_id.as_str());
            o.insert("clientName", g.client_name.as_str());
            o.insert("clientKind", g.client_kind.as_str());
            o.insert("redirectUri", g.redirect_uri.as_str());
            o.insert("scopes", json_strings(&g.scopes));
            o.insert("resource", g.resource.as_str());
            o.insert("created", time_text(g.created));
            o.insert("lastUsed", time_text(g.last_used));
            o.insert("refreshed", time_text(g.refreshed));
            o.insert("access", Value::Array(access));
            o.insert("refresh", token_json(&g.refresh));
            o.insert("retired", Value::Array(retired));
            if !g.previous.hash.is_empty() {
                o.insert("previous", token_json(&g.previous));
                o.insert("previousRotated", time_text(g.previous_rotated));
            }
            grant_list.push(Value::Object(o));
        }

        let mut out = Object::new();
        out.insert("format", FORMAT);
        out.insert("clients", Value::Array(client_list));
        out.insert("grants", Value::Array(grant_list));
        if !self.password.is_empty() {
            out.insert("password", self.password.as_str());
        }
        out
    }

    pub fn from_json(json: &Object) -> Self {
        let mut s = Self {
            password: json.value("password").to_qstring(),
            ..Self::default()
        };
        for v in json.value("clients").items() {
            let o = v.to_object();
            let id = o.value("id").to_qstring();
            if id.is_empty() {
                continue;
            }
            let auth_method = o.value("authMethod").to_qstring();
            s.clients.push(Client {
                id,
                name: o.value("name").to_qstring(),
                redirect_uris: string_vec(o.value("redirectUris")),
                auth_method: if auth_method.is_empty() {
                    "none".to_owned()
                } else {
                    auth_method
                },
                secret_hash: o.value("secretHash").to_qstring(),
                uri: o.value("uri").to_qstring(),
                software_id: o.value("softwareId").to_qstring(),
                software_version: o.value("softwareVersion").to_qstring(),
                created: parse_time(&o.value("created").to_qstring()),
            });
        }
        for v in json.value("grants").items() {
            let o = v.to_object();
            let id = o.value("id").to_qstring();
            if id.is_empty() {
                continue;
            }
            let client_kind = o.value("clientKind").to_qstring();
            s.grants.push(Grant {
                id,
                client_id: o.value("client").to_qstring(),
                client_name: o.value("clientName").to_qstring(),
                client_kind: if client_kind.is_empty() {
                    "registered".to_owned()
                } else {
                    client_kind
                },
                redirect_uri: o.value("redirectUri").to_qstring(),
                scopes: string_vec(o.value("scopes")),
                resource: o.value("resource").to_qstring(),
                created: parse_time(&o.value("created").to_qstring()),
                last_used: parse_time(&o.value("lastUsed").to_qstring()),
                refreshed: parse_time(&o.value("refreshed").to_qstring()),
                access: o.value("access").items().iter().map(token_from).collect(),
                refresh: token_from(o.value("refresh")),
                previous: token_from(o.value("previous")),
                previous_rotated: parse_time(&o.value("previousRotated").to_qstring()),
                retired: o.value("retired").items().iter().map(token_from).collect(),
            });
        }
        s
    }

    /// Removes expired grants, expired access tokens, expired retired tokens, and expired grace
    /// refresh tokens.
    pub fn prune(&mut self, now_ms: i64) {
        self.grants
            .retain(|g| g.refresh.expires.is_some_and(|exp| exp > now_ms));
        for g in &mut self.grants {
            g.access
                .retain(|t| t.expires.is_some_and(|exp| exp > now_ms));
            g.retired
                .retain(|t| t.expires.is_some_and(|exp| exp > now_ms));
            if g.previous.expires.is_some_and(|exp| exp <= now_ms) {
                g.previous = Token::default();
                g.previous_rotated = None;
            }
        }
    }
}

// ---- Store --------------------------------------------------------------------------------------

/// Persistent JSON store over [`crate::host::StateFs`], indexing active access token hashes and
/// detecting external file changes.
pub struct Store {
    path: String,
    fs: FsHandle,
    state: State,
    access_index: HashMap<String, String>,
    modified_ms: Option<i64>,
    size: Option<u64>,
    loaded: bool,
}

impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("path", &self.path)
            .field("loaded", &self.loaded)
            .field("clients", &self.state.clients.len())
            .field("grants", &self.state.grants.len())
            .finish_non_exhaustive()
    }
}

impl Store {
    pub fn new(path: impl Into<String>) -> Self {
        Self::with_fs(path, std_fs())
    }

    pub fn with_fs(path: impl Into<String>, fs: FsHandle) -> Self {
        Self {
            path: path.into(),
            fs,
            state: State::default(),
            access_index: HashMap::new(),
            modified_ms: None,
            size: None,
            loaded: false,
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    fn changed_on_disk(&self) -> bool {
        let fs = self.fs.borrow();
        if !fs.exists(&self.path) {
            return self.size.is_some();
        }
        fs.modified_ms(&self.path) != self.modified_ms || fs.file_size(&self.path) != self.size
    }

    fn rebuild_index(&mut self) {
        self.access_index.clear();
        for g in &self.state.grants {
            for t in &g.access {
                self.access_index.insert(t.hash.clone(), g.id.clone());
            }
        }
    }

    pub fn load(&mut self) -> Result<(), String> {
        let (exists, modified, size, bytes) = {
            let fs = self.fs.borrow();
            if !fs.exists(&self.path) {
                (false, None, None, Vec::new())
            } else {
                let bytes = fs.read(&self.path)?;
                (
                    true,
                    fs.modified_ms(&self.path),
                    fs.file_size(&self.path),
                    bytes,
                )
            }
        };
        if !exists {
            self.state = State::default();
            self.modified_ms = None;
            self.size = None;
            self.loaded = true;
            self.rebuild_index();
            return Ok(());
        }
        if bytes.len() > MAX_STATE_BYTES {
            return Err("the file is too large".to_owned());
        }
        let doc =
            parse(&bytes).map_err(|_| "not a state file of brulion-cli mcp serve".to_owned())?;
        let Some(obj) = doc.as_object() else {
            return Err("not a state file of brulion-cli mcp serve".to_owned());
        };
        if obj.value("format").to_qstring() != FORMAT {
            return Err("not a state file of brulion-cli mcp serve".to_owned());
        }
        self.state = State::from_json(obj);
        self.modified_ms = modified;
        self.size = size;
        self.loaded = true;
        self.rebuild_index();
        Ok(())
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        if self.loaded && !self.changed_on_disk() {
            return Ok(());
        }
        self.load()
    }

    /// Reloads, applies `change`, and atomically writes back if `change` returns `true`.
    pub fn update(&mut self, change: impl FnOnce(&mut State) -> bool) -> Result<(), String> {
        self.load()?;
        let mut next = self.state.clone();
        if !change(&mut next) {
            return Ok(());
        }
        let bytes = to_json(&Value::Object(next.to_json()), JsonFormat::Indented).into_bytes();
        self.fs
            .borrow_mut()
            .write_private_atomic(&self.path, &bytes)?;
        self.load()
    }

    /// Looks up a grant by raw bearer access token via its SHA-256 hash index.
    pub fn grant_by_access_token(&self, token: &str) -> Option<&Grant> {
        let id = self.access_index.get(&token_hash(token))?;
        self.state.grant(id)
    }
}
