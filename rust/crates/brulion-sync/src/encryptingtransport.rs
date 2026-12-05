//! The framing of the end-to-end encrypted sync's layer (`encryptingtransport.h`; docs/
//! SYNC-ENCRYPTION.md "Where"), its pure part: what a request becomes on its way to the server —
//! every segment of its path below the notebook's folder encrypted (and a MOVE's Destination),
//! a PUT's body sealed, the answer limit grown — and what an answer becomes on its way back:
//! PROPFIND's listing with each href decrypted, each getcontentlength the plain size and every
//! entry that does not decrypt left out; a GET's body decrypted, whole or chunk by chunk.
//!
//! Refused before they reach the server: a path whose name is too long to encrypt (400), a
//! request outside the notebook's folder (403). An answer that does not decrypt becomes 422,
//! never plaintext of it. The HTTP transport around it (sending, streaming a body device) is
//! the host's.

use brulion_crypto::SecureBytes;
use brulion_qurl::{ParsingMode, Url};

use crate::davxml::{DavResource, parse_multistatus, write_multistatus};
use crate::encryption::{self, Decryptor, Keys};
use crate::url::{
    encode_path, href_pathname, join_url, relative_to, trim_trailing_slashes, url_pathname,
};

/// Bytes of a piece handed to a body sink (`HttpRequest::StreamPieceBytes`).
pub const STREAM_PIECE_BYTES: usize = 64 * 1024;

/// The layer's answer in the server's place: a status and why (also the body, as UTF-8 text
/// with "content-type: text/plain; charset=utf-8").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub status: i32,
    pub reason: String,
}

impl Refusal {
    fn new(status: i32, reason: &str) -> Self {
        Self {
            status,
            reason: reason.to_owned(),
        }
    }

    /// A file the server gave back changed, cut or not of this notebook's key.
    pub fn undecryptable() -> Self {
        Self::new(
            422,
            "the file on the server cannot be decrypted: changed there, or of another key",
        )
    }
}

/// The notebook's folder and keys.
#[derive(Debug, Clone)]
pub struct EncryptedFolder {
    pub base_url: String,
    pub base_pathname: String,
    pub keys: Keys,
}

impl EncryptedFolder {
    /// `base_url`: the WebDAV client's (the notebook's folder); `keys` from the notebook key.
    pub fn new(base_url: &str, keys: Keys) -> Self {
        let base = trim_trailing_slashes(base_url.trim()).to_owned();
        Self {
            base_pathname: url_pathname(&base),
            base_url: base,
            keys,
        }
    }

    /// The server's URL of a request's URL (`QUrl(url)`, tolerant).
    pub fn server_url(&self, url: &str) -> Result<String, Refusal> {
        let url = Url::parse(url, ParsingMode::Tolerant);
        let encoded = url.to_encoded();
        let Some(rel) = relative_to(&url_pathname(&encoded), &self.base_pathname) else {
            return Err(Refusal::new(403, "outside the encrypted folder"));
        };
        let dir = url.path_ends_with_slash();
        if rel.is_empty() {
            return Ok(format!("{}{}", self.base_url, if dir { "/" } else { "" }));
        }
        let Some(path) = encryption::encrypt_path(&self.keys, &rel) else {
            return Err(Refusal::new(400, "the name is too long to encrypt"));
        };
        Ok(join_url(&self.base_url, &path, dir))
    }

    /// A MOVE's Destination header's value (UTF-8) as it goes to the server.
    pub fn destination(&self, value: &[u8]) -> Result<Vec<u8>, Refusal> {
        let text = brulion_qt::from_utf8(value);
        self.server_url(&text).map(String::into_bytes)
    }

    /// A listed resource as the client should see it, `None` for one that is not the notebook's.
    fn decrypted_resource(&self, base_href: &str, mut res: DavResource) -> Option<DavResource> {
        let rel = relative_to(
            &href_pathname(&res.href, &format!("{}/", self.base_url)),
            &self.base_pathname,
        )?;
        let path = if rel.is_empty() {
            String::new()
        } else {
            encryption::decrypt_path(&self.keys, &rel)?
        };
        res.size = if res.is_collection {
            0
        } else {
            encryption::plain_size(res.size)?
        };
        res.href = format!("{base_href}/{}", encode_path(&path));
        if res.is_collection && !res.href.ends_with('/') {
            res.href.push('/');
        }
        Some(res)
    }

    /// A 207 answer's body rewritten for the client (`None`: not a multistatus — the client
    /// reports it as the server's, the body unchanged). The answer's Content-Length goes.
    pub fn decrypted_listing(&self, body: &[u8]) -> Option<Vec<u8>> {
        let parsed = parse_multistatus(body);
        if !parsed.ok() {
            return None;
        }
        let base_href = Url::new(&self.base_url).path_fully_encoded();
        let plain: Vec<DavResource> = parsed
            .resources
            .into_iter()
            .filter_map(|res| self.decrypted_resource(&base_href, res))
            .collect();
        Some(write_multistatus(&plain))
    }

    /// A whole successful answer's body decrypted (the Content-Length becomes its size).
    pub fn decrypted_body(&self, body: &[u8]) -> Result<SecureBytes, Refusal> {
        encryption::open(&self.keys, body).ok_or_else(Refusal::undecryptable)
    }
}

/// The answer limit of a request once encrypted: a file larger by its header and tags, a
/// listing by its longer names (×3); 0 (none) stays 0.
pub fn encrypted_max_body_bytes(method: &str, max_body_bytes: i64) -> i64 {
    if max_body_bytes <= 0 {
        max_body_bytes
    } else if method == "PROPFIND" {
        max_body_bytes * 3
    } else {
        encryption::encrypted_size(max_body_bytes)
    }
}

/// `plain` in pieces of at most [`STREAM_PIECE_BYTES`].
pub fn pieces(plain: &[u8]) -> impl Iterator<Item = &[u8]> {
    plain.chunks(STREAM_PIECE_BYTES)
}

/// A download decrypted chunk by chunk: each chunk checked before its plaintext goes on, the
/// last one when the answer has come.
#[derive(Debug)]
pub struct StreamedDownload {
    decryptor: Decryptor,
    failed: bool,
}

impl StreamedDownload {
    pub fn new(keys: &Keys) -> Self {
        Self {
            decryptor: Decryptor::new(keys),
            failed: false,
        }
    }

    /// The plaintext a piece of the answer completes (hand it on in [`pieces`]); `None` stops
    /// the download.
    pub fn piece(&mut self, sealed: &[u8]) -> Option<SecureBytes> {
        let plain = self.decryptor.add(sealed);
        self.failed = plain.is_none();
        plain
    }

    /// The last plaintext of a successful answer (`success`: a 2xx status; `Ok(None)` for
    /// another status, which goes to the client as it is), or the refusal it becomes.
    pub fn finish(&mut self, success: bool) -> Result<Option<SecureBytes>, Refusal> {
        if self.failed {
            return Err(Refusal::undecryptable());
        }
        if !success {
            return Ok(None);
        }
        self.decryptor
            .finish()
            .map(Some)
            .ok_or_else(Refusal::undecryptable)
    }
}
