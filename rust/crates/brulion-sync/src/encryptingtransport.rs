//! The framing of the end-to-end encrypted sync's layer (`encryptingtransport.h`; docs/
//! SYNC-ENCRYPTION.md "Where"), its pure part: what a request becomes on its way to the server —
//! every segment of its path below the notebook's folder encrypted (and a MOVE's Destination),
//! a PUT's body sealed, the answer limit grown — and what an answer becomes on its way back:
//! PROPFIND's listing with each href decrypted, each getcontentlength the plain size and every
//! entry that does not decrypt left out; a GET's body decrypted, whole or chunk by chunk.
//!
//! Refused before they reach the server: a path whose name is too long to encrypt (400), a
//! request outside the notebook's folder (403). An answer that does not decrypt becomes 422,
//! never plaintext of it. [`EncryptingTransport`] is the layer itself, an [`HttpTransport`]
//! around the host's: above it the client and the engine see a plain WebDAV server.

use std::cell::RefCell;
use std::io::Read;
use std::rc::Rc;

use brulion_crypto::SecureBytes;
use brulion_qurl::{ParsingMode, Url};

use crate::davxml::{DavResource, parse_multistatus, write_multistatus};
use crate::encryption::{self, Decryptor, Encryptor, Keys};
use crate::http::{
    BodyReader, HttpTransport, PieceFn, STREAM_PIECE_BYTES as TRANSPORT_PIECE_BYTES,
    TransportRequest, TransportResponse,
};
use crate::remote::Callback;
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

// ---------------------------------------------------------------------------------------------
// The layer

/// The layer's answer in the server's place: a status of one request's failure (4xx: the engine
/// reports that file and goes on with the others), the reason in the error's message.
fn refused_response(refusal: &Refusal) -> TransportResponse {
    TransportResponse {
        status: refusal.status,
        reason: refusal.reason.clone(),
        body: refusal.reason.clone().into_bytes(),
        headers: [(
            "content-type".to_owned(),
            "text/plain; charset=utf-8".to_owned(),
        )]
        .into_iter()
        .collect(),
        ..TransportResponse::default()
    }
}

fn is_success(response: &TransportResponse) -> bool {
    (200..300).contains(&response.status)
}

/// An upload's body encrypted as it is read: the header, then the chunks of the reader's
/// contents (`EncryptingDevice`). Its size is known (the Content-Length); a file that shrank
/// since its size was taken is a read error, never a short body sent as if it were all of it.
struct EncryptingReader {
    plain: Box<dyn Read>,
    encryptor: Encryptor,
    /// The plain file's size when the upload began.
    plain_size: i64,
    read: i64,
    buffer: Vec<u8>,
    at: usize,
    finished: bool,
    failed: bool,
}

impl EncryptingReader {
    fn new(plain: BodyReader, keys: &Keys) -> (Self, i64) {
        let encryptor = Encryptor::new(keys, None);
        let buffer = encryptor.header().to_vec();
        let size = encryption::encrypted_size(plain.size);
        (
            Self {
                plain: plain.reader,
                encryptor,
                plain_size: plain.size,
                read: 0,
                buffer,
                at: 0,
                finished: false,
                failed: false,
            },
            size,
        )
    }

    /// The next encrypted bytes into the buffer; false at the end (or when the file failed).
    fn fill(&mut self) -> bool {
        self.buffer.clear();
        self.at = 0;
        while self.buffer.is_empty() && !self.finished {
            let want =
                (self.plain_size - self.read).clamp(0, TRANSPORT_PIECE_BYTES as i64) as usize;
            let mut plain = vec![0u8; want];
            let n = if want == 0 {
                0
            } else {
                loop {
                    match self.plain.read(&mut plain) {
                        Ok(n) => break n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => {
                            // (A read error is a failed upload.)
                            self.failed = true;
                            self.finished = true;
                            return false;
                        }
                    }
                }
            };
            if n == 0 {
                self.failed = self.read != self.plain_size;
                self.buffer = self.encryptor.finish();
                self.finished = true;
            } else {
                self.read += n as i64;
                self.buffer = self.encryptor.add(&plain[..n]);
            }
        }
        !self.buffer.is_empty()
    }
}

impl Read for EncryptingReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.at >= self.buffer.len() && !self.fill() {
            return if self.failed {
                Err(std::io::Error::other(
                    "The file to upload changed or cannot be read",
                ))
            } else {
                Ok(0)
            };
        }
        let n = out.len().min(self.buffer.len() - self.at);
        out[..n].copy_from_slice(&self.buffer[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// `plain` handed to `sink` in pieces of at most the transport's piece size.
fn hand_over(sink: &PieceFn, plain: &[u8]) -> bool {
    plain.chunks(TRANSPORT_PIECE_BYTES).all(|piece| sink(piece))
}

/// The end-to-end encrypted sync's layer between a WebDAV client and the server (docs/
/// SYNC-ENCRYPTION.md "Where"): an [`HttpTransport`] around the network's that encrypts every
/// segment of a request's path below the notebook's folder (and a MOVE's Destination), the body of
/// a PUT — whole or, where the inner transport streams, as it is read —, decrypts the body of a
/// GET — whole, or chunk by chunk into the request's body sink — and rewrites PROPFIND's answers:
/// each href decrypted, each getcontentlength the plain size, every entry that does not decrypt
/// (the key file, a README, another app's file, one changed on the server) left out.
pub struct EncryptingTransport {
    inner: Option<Rc<dyn HttpTransport>>,
    folder: Rc<EncryptedFolder>,
}

impl std::fmt::Debug for EncryptingTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncryptingTransport")
            .field("base_url", &self.folder.base_url)
            .finish_non_exhaustive()
    }
}

impl EncryptingTransport {
    /// `inner` reaches the server; `base_url` is the WebDAV client's (the notebook's folder);
    /// `keys` from the notebook key.
    pub fn new(inner: Option<Rc<dyn HttpTransport>>, base_url: &str, keys: Keys) -> Self {
        Self {
            inner,
            folder: Rc::new(EncryptedFolder::new(base_url, keys)),
        }
    }

    /// The request as it goes to the server (tests: what the server sees); the answer it gets
    /// instead when it cannot go.
    pub fn encrypted(
        &self,
        mut request: TransportRequest,
    ) -> Result<TransportRequest, Box<TransportResponse>> {
        let url = self
            .folder
            .server_url(&request.url)
            .map_err(|r| Box::new(refused_response(&r)))?;
        for (name, value) in &mut request.headers {
            if name.eq_ignore_ascii_case("destination") {
                let destination = self
                    .folder
                    .destination(value.as_bytes())
                    .map_err(|r| Box::new(refused_response(&r)))?;
                *value = String::from_utf8_lossy(&destination).into_owned();
            }
        }
        request.url = url;
        if request.method == "PUT" {
            match request.body_reader.take() {
                Some(plain) => {
                    let (reader, size) = EncryptingReader::new(plain, &self.folder.keys);
                    request.body_reader = Some(BodyReader {
                        reader: Box::new(reader),
                        size,
                    });
                }
                None => {
                    request.body = encryption::seal(&self.folder.keys, &request.body, None);
                }
            }
        }
        // An encrypted answer is larger: a file by its header and tags, a listing by its longer
        // names.
        request.max_body_bytes = encrypted_max_body_bytes(&request.method, request.max_body_bytes);
        // (Never the ciphertext to whoever reads an answer while it comes.)
        request.on_data = None;
        Ok(request)
    }

    fn send_get(&self, mut request: TransportRequest, done: Callback<TransportResponse>) {
        let Some(inner) = &self.inner else { return };
        let folder = Rc::clone(&self.folder);
        let Some(user_sink) = request.body_sink.take() else {
            inner.send(
                request,
                Box::new(move |response| {
                    if !is_success(&response) {
                        done(response);
                        return;
                    }
                    match folder.decrypted_body(&response.body) {
                        Err(refusal) => done(refused_response(&refusal)),
                        Ok(plain) => {
                            let mut out = response;
                            out.body = plain.to_vec();
                            out.headers
                                .insert("content-length".to_owned(), out.body.len().to_string());
                            done(out);
                        }
                    }
                }),
            );
            return;
        };
        let download = Rc::new(RefCell::new(StreamedDownload::new(&folder.keys)));
        let piece_download = Rc::clone(&download);
        let sink = Rc::clone(&user_sink);
        request.body_sink = Some(Rc::new(move |piece: &[u8]| {
            let plain = piece_download.borrow_mut().piece(piece);
            match plain {
                Some(plain) => hand_over(&sink, plain.as_slice()),
                None => false,
            }
        }));
        inner.send(
            request,
            Box::new(move |response| {
                let finished = download.borrow_mut().finish(is_success(&response));
                match finished {
                    Err(refusal) => done(refused_response(&refusal)),
                    Ok(None) => done(response),
                    Ok(Some(last)) => {
                        if !hand_over(&user_sink, last.as_slice()) {
                            done(TransportResponse {
                                network_error: "The answer could not be kept".to_owned(),
                                ..TransportResponse::default()
                            });
                            return;
                        }
                        done(response);
                    }
                }
            }),
        );
    }
}

impl HttpTransport for EncryptingTransport {
    fn streams(&self) -> bool {
        self.inner.as_ref().is_some_and(|inner| inner.streams())
    }

    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let Some(inner) = &self.inner else {
            done(TransportResponse {
                network_error: "No HTTP transport".to_owned(),
                ..TransportResponse::default()
            });
            return;
        };
        let method = request.method.clone();
        let out = match self.encrypted(request) {
            Ok(out) => out,
            Err(refusal) => {
                done(*refusal);
                return;
            }
        };
        match method.as_str() {
            "GET" => self.send_get(out, done),
            "PROPFIND" => {
                let folder = Rc::clone(&self.folder);
                inner.send(
                    out,
                    Box::new(move |response| {
                        if response.status != 207 {
                            done(response);
                            return;
                        }
                        match folder.decrypted_listing(&response.body) {
                            // (Not a multistatus: the client reports it as the server's.)
                            None => done(response),
                            Some(body) => {
                                let mut out = response;
                                out.body = body;
                                out.headers.remove("content-length");
                                done(out);
                            }
                        }
                    }),
                );
            }
            _ => inner.send(out, done),
        }
    }
}
