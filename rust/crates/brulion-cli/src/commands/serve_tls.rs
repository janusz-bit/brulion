//! Pure-Rust TLS server transport (`rustls` over `ring`) for `brulion-cli mcp serve` and
//! `brulion-cli acp serve`.
//!
//! [`RustlsTlsLoader`] implements [`brulion_cli_serve::mcpremote::TlsLoader`] to parse and
//! validate PEM certificate chains and unencrypted RSA / ECDSA / Ed25519 private keys, verify
//! that the key matches the leaf certificate, and atomically publish the resulting
//! [`rustls::ServerConfig`] (supporting live certificate hot-reload when file mtimes change).
//! [`PeerStream`] wraps accepted non-blocking [`TcpStream`]s in
//! [`rustls::StreamOwned<rustls::ServerConnection, TcpStream>`] whenever TLS is enabled.

use std::cell::RefCell;
use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::rc::Rc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use brulion_cli_serve::mcpremote::TlsLoader;
use brulion_tr::tr;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::commands::serve_sync::ring_provider;

/// Shared single-threaded slot holding the active [`ServerConfig`] for a TLS-enabled server.
///
/// Updated on startup and on every successful hot-reload by [`RustlsTlsLoader`].
pub(crate) type SharedTlsConfig = Rc<RefCell<Option<Arc<ServerConfig>>>>;

/// Maximum time spent flushing outbound bytes on one non-blocking connection write.
const WRITE_DEADLINE: Duration = Duration::from_secs(5);

/// Maximum time spent flushing a TLS `close_notify` alert during graceful disconnect.
const CLOSE_NOTIFY_DEADLINE: Duration = Duration::from_millis(200);

/// Parses PEM certificates from `cert_path` and an unencrypted private key from `key_path`,
/// verifies that the key matches the leaf certificate, and builds a [`ServerConfig`].
pub(crate) fn build_server_config(
    cert_path: &str,
    key_path: &str,
) -> Result<Arc<ServerConfig>, String> {
    let cert_bytes = std::fs::read(cert_path).map_err(|e| {
        tr!(
            "brulion::cli",
            "Cannot read the certificate or its key: %1",
            e.to_string()
        )
    })?;
    let key_bytes = std::fs::read(key_path).map_err(|e| {
        tr!(
            "brulion::cli",
            "Cannot read the certificate or its key: %1",
            e.to_string()
        )
    })?;

    let mut certs = Vec::new();
    for item in CertificateDer::pem_slice_iter(&cert_bytes) {
        let cert = item.map_err(|e| {
            tr!(
                "brulion::cli",
                "%1 holds no valid PEM certificate: %2",
                cert_path,
                e.to_string()
            )
        })?;
        certs.push(cert);
    }
    if certs.is_empty() {
        return Err(tr!(
            "brulion::cli",
            "%1 holds no PEM certificate",
            cert_path
        ));
    }

    if std::str::from_utf8(&key_bytes).is_ok_and(|text| text.contains("ENCRYPTED")) {
        return Err(tr!(
            "brulion::cli",
            "%1 holds an encrypted PEM private key; provide a private key without a passphrase",
            key_path
        ));
    }

    let key = PrivateKeyDer::from_pem_slice(&key_bytes).map_err(|e| {
        tr!(
            "brulion::cli",
            "%1 holds no valid unencrypted PEM private key (RSA, ECDSA or Ed25519): %2",
            key_path,
            e.to_string()
        )
    })?;

    let mut config = ServerConfig::builder_with_provider(Arc::new(ring_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| {
            tr!(
                "brulion::cli",
                "TLS configuration failed: %1",
                e.to_string()
            )
        })?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| {
            tr!(
                "brulion::cli",
                "TLS certificate and key could not be used together: %1",
                e.to_string()
            )
        })?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

/// [`TlsLoader`] backed by `rustls` over `ring`.
pub(crate) struct RustlsTlsLoader {
    config: SharedTlsConfig,
}

impl fmt::Debug for RustlsTlsLoader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RustlsTlsLoader")
            .field("loaded", &self.config.borrow().is_some())
            .finish()
    }
}

impl RustlsTlsLoader {
    pub(crate) fn new(config: SharedTlsConfig) -> Self {
        Self { config }
    }
}

impl TlsLoader for RustlsTlsLoader {
    fn load_pem(&mut self, cert_path: &str, key_path: &str) -> Result<(), String> {
        let server_config = build_server_config(cert_path, key_path)?;
        // Only replace the active config after full validation succeeds, so a failed hot-reload
        // keeps serving with the previous valid certificate.
        *self.config.borrow_mut() = Some(server_config);
        Ok(())
    }
}

/// Accepted client socket for non-blocking server event loops: either plaintext TCP or TLS over
/// [`StreamOwned<ServerConnection, TcpStream>`].
pub(crate) enum PeerStream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl fmt::Debug for PeerStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Plain(_) => f.write_str("PeerStream::Plain"),
            Self::Tls(_) => f.write_str("PeerStream::Tls"),
        }
    }
}

impl PeerStream {
    pub(crate) fn plain(stream: TcpStream) -> Self {
        Self::Plain(stream)
    }

    pub(crate) fn tls(config: Arc<ServerConfig>, stream: TcpStream) -> Result<Self, rustls::Error> {
        let conn = ServerConnection::new(config)?;
        Ok(Self::Tls(Box::new(StreamOwned::new(conn, stream))))
    }

    /// Reads decrypted application bytes without blocking, progressing any pending TLS handshake
    /// and flushing queued TLS records (alerts, handshake flights, TLS 1.3 tickets).
    pub(crate) fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buf),
            Self::Tls(tls) => {
                if tls.conn.wants_write() {
                    let _ = drain_tls_writes_once(tls);
                }
                let res = tls.read(buf);
                match &res {
                    Ok(_) => {
                        if tls.conn.wants_write() {
                            let _ = drain_tls_writes_once(tls);
                        }
                    }
                    Err(e)
                        if !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) =>
                    {
                        // Best-effort flush so a fatal TLS alert generated by `process_new_packets`
                        // reaches the peer before the connection is dropped.
                        if tls.conn.wants_write() {
                            let _ = drain_tls_writes_once(tls);
                        }
                    }
                    Err(_) => {}
                }
                res
            }
        }
    }

    /// Writes all `data` bytes (encrypting and flushing TLS ciphertext when TLS is active) within
    /// [`WRITE_DEADLINE`]. Returns `false` if the peer closed, errored, timed out, or has not
    /// completed the TLS handshake yet.
    pub(crate) fn write_all_nonblocking(&mut self, data: &[u8]) -> bool {
        match self {
            Self::Plain(stream) => write_all_tcp_nonblocking(stream, data),
            Self::Tls(tls) => {
                // Never block the single-threaded event loop trying to send server-initiated HTTP
                // bytes (e.g. 408 timeout / 503 overload) before the TLS handshake completes.
                if tls.conn.is_handshaking() {
                    return false;
                }
                let deadline = Instant::now() + WRITE_DEADLINE;
                let mut rest = data;
                while !rest.is_empty() {
                    match tls.write(rest) {
                        Ok(0) => return false,
                        Ok(n) => rest = &rest[n..],
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            if Instant::now() >= deadline {
                                return false;
                            }
                            thread::sleep(Duration::from_millis(1));
                        }
                        Err(_) => return false,
                    }
                }
                flush_tls_writes_until(tls, deadline)
            }
        }
    }

    /// Gracefully closes the connection, sending a TLS `close_notify` alert when handshaken.
    pub(crate) fn shutdown_graceful(self) {
        match self {
            Self::Plain(stream) => {
                let _ = stream.shutdown(Shutdown::Both);
            }
            Self::Tls(mut tls) => {
                if !tls.conn.is_handshaking() {
                    let deadline = Instant::now() + CLOSE_NOTIFY_DEADLINE;
                    let _ = flush_tls_writes_until(&mut tls, deadline);
                    tls.conn.send_close_notify();
                    let _ = flush_tls_writes_until(&mut tls, deadline);
                }
                let _ = tls.sock.shutdown(Shutdown::Both);
            }
        }
    }

    /// Immediately aborts the underlying TCP socket without sending a graceful TLS shutdown.
    pub(crate) fn abort(self) {
        match self {
            Self::Plain(stream) => {
                let _ = stream.shutdown(Shutdown::Both);
            }
            Self::Tls(tls) => {
                let _ = tls.sock.shutdown(Shutdown::Both);
            }
        }
    }
}

pub(crate) fn write_all_tcp_nonblocking(stream: &mut TcpStream, mut data: &[u8]) -> bool {
    let deadline = Instant::now() + WRITE_DEADLINE;
    while !data.is_empty() {
        match stream.write(data) {
            Ok(0) => return false,
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}

fn drain_tls_writes_once(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
) -> std::io::Result<()> {
    while tls.conn.wants_write() {
        match tls.conn.write_tls(&mut tls.sock) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    ErrorKind::WriteZero,
                    "peer closed while writing TLS records",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn flush_tls_writes_until(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    deadline: Instant,
) -> bool {
    while tls.conn.wants_write() {
        match tls.conn.write_tls(&mut tls.sock) {
            Ok(0) => return false,
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return false;
                }
                thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
    true
}
