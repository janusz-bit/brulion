//! The manifest of a target: what its last publish put there, file by file, with hashes — what
//! makes the next publish incremental (unchanged files are not sent again, files no longer in the
//! site are removed, a file changed there since is a conflict). Kept per target in the device's
//! store ([`crate::store`]) — `manifest.h`, `manifest.cpp`.

use std::collections::BTreeMap;

use brulion_qt::{IsoDateTime, date_time_from_iso};
use brulion_qtjson::{Object, Value};
use jiff::civil::Date;

use crate::target::{iso_date_from_text, iso_date_text, iso_date_time_text};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ManifestFile {
    /// Of the content published.
    pub sha256: String,
    pub size: i64,
    /// The version the target holds: GitHub — the blob id; WebDAV, Nextcloud — the ETag after the
    /// upload ("" when the server gave none); a folder — the SHA-256.
    pub remote: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PublishManifest {
    /// [`crate::target::identity`] of the place it describes: a manifest of another place is
    /// empty.
    pub identity: String,
    pub published_at: Option<IsoDateTime>,
    pub url: String,
    /// GitHub: the last commit made.
    pub commit: String,
    // Nextcloud's public link
    pub share_id: String,
    pub share_url: String,
    /// SHA-256 of the link's password as last set ("" none): a changed password is set again.
    pub share_password_hash: String,
    pub share_expires: Option<Date>,
    /// By the site path.
    pub files: BTreeMap<String, ManifestFile>,
}

impl PublishManifest {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.share_id.is_empty()
    }
}

pub fn manifest_to_json(m: &PublishManifest) -> Object {
    let mut files = Object::new();
    for (path, file) in &m.files {
        let mut f = Object::new();
        f.insert("sha256", file.sha256.as_str());
        f.insert("size", file.size);
        if !file.remote.is_empty() {
            f.insert("remote", file.remote.as_str());
        }
        files.insert(path.as_str(), f);
    }
    let mut o = Object::new();
    o.insert("version", 1);
    o.insert("identity", m.identity.as_str());
    o.insert("files", files);
    if m.published_at.is_some() {
        o.insert("publishedAt", iso_date_time_text(&m.published_at));
    }
    let mut put = |key: &str, value: &str| {
        if !value.is_empty() {
            o.insert(key, value);
        }
    };
    put("url", &m.url);
    put("commit", &m.commit);
    put("shareId", &m.share_id);
    put("shareUrl", &m.share_url);
    put("sharePasswordHash", &m.share_password_hash);
    if m.share_expires.is_some() {
        o.insert("shareExpires", iso_date_text(&m.share_expires));
    }
    o
}

pub fn manifest_from_json(o: &Value) -> PublishManifest {
    let mut m = PublishManifest::default();
    if o.get("version").to_int() != 1 {
        return m;
    }
    m.identity = o.get("identity").to_qstring();
    m.published_at = date_time_from_iso(&o.get("publishedAt").to_qstring());
    m.url = o.get("url").to_qstring();
    m.commit = o.get("commit").to_qstring();
    m.share_id = o.get("shareId").to_qstring();
    m.share_url = o.get("shareUrl").to_qstring();
    m.share_password_hash = o.get("sharePasswordHash").to_qstring();
    m.share_expires = iso_date_from_text(&o.get("shareExpires").to_qstring());
    if let Some(files) = o.get("files").as_object() {
        for (key, value) in files.iter() {
            let sha = value.get("sha256").to_qstring();
            if key.as_str().is_empty() || sha.is_empty() {
                continue;
            }
            m.files.insert(
                key.as_str().to_owned(),
                ManifestFile {
                    sha256: sha,
                    size: value.get("size").to_integer(),
                    remote: value.get("remote").to_qstring(),
                },
            );
        }
    }
    m
}
