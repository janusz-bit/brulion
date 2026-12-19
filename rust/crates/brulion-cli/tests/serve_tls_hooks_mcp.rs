//! End-to-end integration tests for:
//! 1. Real `rustls` TLS in `brulion-cli mcp serve` and `brulion-cli acp serve` (RSA, ECDSA,
//!    Ed25519, plaintext rejection, invalid/mismatched/encrypted PEM rejection, and hot-reload).
//! 2. Live `brulion-cli app hooks serve` HTTP webhook server over `HookRelay` + IPC `GrantScope::Hook`.
//! 3. External vault change detection (create/modify/delete, including Polish diacritics) across
//!    consecutive MCP `tools/call` requests in both stdio (`mcp`) and HTTP (`mcp serve`).
//! 4. `brulion-cli acp agent` fallback to Tauri's `shell-state.json` (and keychain sentinel safety)
//!    plus accurate `Settings → System` remote-control hints.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use brulion_acp::Scopes;
use brulion_cli::mcp::{McpDispatcher, McpPolicy};
use brulion_cli::registry::find_command;
use brulion_cli::{Context, Streams, run};
use brulion_cli_serve::acp::host::{HostStateStore, PairedDevice, secret_hash};
use brulion_cli_serve::oauth::{self, Grant, Store, Token};
use brulion_ipc::Platform;
use brulion_ipc::profile::tauri_shell_state_path;
use brulion_qtjson::{Object, Value, parse};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

// ---- Synthetic WebPKI-compliant test CA + leaf server certs (valid 2025..2125, SAN: localhost/127.0.0.1)

const TEST_CA_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIBZjCCAQ2gAwIBAgIBATAKBggqhkjOPQQDAjAaMRgwFgYDVQQDDA9CcnVsaW9u
IFRlc3QgQ0EwIBcNMjUwMTAxMDAwMDAwWhgPMjEyNTAxMDEwMDAwMDBaMBoxGDAW
BgNVBAMMD0JydWxpb24gVGVzdCBDQTBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IA
BL9DA0WEQHAYj5iqhgjbMMHi4a3csyPLNFoQo4Qd/9u5d8ZGpAjqUEEAEZ3ExwrV
7KiuBeUW2+8u8PMM3gtfdpajQjBAMA8GA1UdEwEB/wQFMAMBAf8wDgYDVR0PAQH/
BAQDAgEGMB0GA1UdDgQWBBS9nQrAasU7HC3xDAW1vdNkdoDHNDAKBggqhkjOPQQD
AgNHADBEAiBm2gGagX0dB8uOnHsdPCBXU+0T7zxlDn6QQqOZJfYeegIgBYVZ9koW
KSlxiskr4pBQNVx73G8bvZ2j6r0u+fsHnlY=
-----END CERTIFICATE-----
";

const EC1_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIBszCCAVigAwIBAgIBAjAKBggqhkjOPQQDAjAaMRgwFgYDVQQDDA9CcnVsaW9u
IFRlc3QgQ0EwIBcNMjUwMTAxMDAwMDAwWhgPMjEyNTAxMDEwMDAwMDBaMBQxEjAQ
BgNVBAMMCWxvY2FsaG9zdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABCwS3YLY
IMZay3DnJkED9nBvue9zSz1IvkRH4ttD82SnqaFhJahwFCbAzTaLSYVVWpGVOGDm
X2Zf77V+RhNQTomjgZIwgY8wDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMCB4Aw
EwYDVR0lBAwwCgYIKwYBBQUHAwEwGgYDVR0RBBMwEYIJbG9jYWxob3N0hwR/AAAB
MB0GA1UdDgQWBBQR57wqhxVZhLwtHaYVcprDhtut1TAfBgNVHSMEGDAWgBS9nQrA
asU7HC3xDAW1vdNkdoDHNDAKBggqhkjOPQQDAgNJADBGAiEAv+WcMZF2GqNyhHQp
6mYFRnjttPac0wgCpWCqVfQRhMsCIQC6XVgjk4nhQejRzrtPUifwPdZpcNB7vo5E
LLXI0Q31qw==
-----END CERTIFICATE-----
";

const EC1_KEY_PEM: &str = "\
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgCyVT4ouSIV/2QuCk
Ah6MZTk/29E34mpJ4nvApvTh6IShRANCAAQsEt2C2CDGWstw5yZBA/Zwb7nvc0s9
SL5ER+LbQ/Nkp6mhYSWocBQmwM02i0mFVVqRlThg5l9mX++1fkYTUE6J
-----END PRIVATE KEY-----
";

const EC2_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIBsjCCAVigAwIBAgIBAzAKBggqhkjOPQQDAjAaMRgwFgYDVQQDDA9CcnVsaW9u
IFRlc3QgQ0EwIBcNMjUwMTAxMDAwMDAwWhgPMjEyNTAxMDEwMDAwMDBaMBQxEjAQ
BgNVBAMMCWxvY2FsaG9zdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABMrChYhp
pzhfV/hVSAzC7I+xUzRy3k17El5Zn/CwqYuyo0/SIXEJ4uMVSboplRHm8gzBR+Zq
Yp0tSwd82feDrIyjgZIwgY8wDAYDVR0TAQH/BAIwADAOBgNVHQ8BAf8EBAMCB4Aw
EwYDVR0lBAwwCgYIKwYBBQUHAwEwGgYDVR0RBBMwEYIJbG9jYWxob3N0hwR/AAAB
MB0GA1UdDgQWBBRfGW+Cjt6wU2wJ1Fw9+Hphr0m4bzAfBgNVHSMEGDAWgBS9nQrA
asU7HC3xDAW1vdNkdoDHNDAKBggqhkjOPQQDAgNIADBFAiEAoGx+2HsfFGA9mO3C
yVepBs1vUXATzK/G1RTHOKxuHGgCIERzKm9NuU4TZnkC1sTVAFqSi+YPjcgjlClQ
e87aovJ9
-----END CERTIFICATE-----
";

const EC2_KEY_PEM: &str = "\
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgebm0esJnLmz0/e1Q
ut9rAcJHQPySKRCLG4U7e1CiADmhRANCAATKwoWIaac4X1f4VUgMwuyPsVM0ct5N
exJeWZ/wsKmLsqNP0iFxCeLjFUm6KZUR5vIMwUfmamKdLUsHfNn3g6yM
-----END PRIVATE KEY-----
";

const RSA_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIICfjCCAiOgAwIBAgIBBDAKBggqhkjOPQQDAjAaMRgwFgYDVQQDDA9CcnVsaW9u
IFRlc3QgQ0EwIBcNMjUwMTAxMDAwMDAwWhgPMjEyNTAxMDEwMDAwMDBaMBQxEjAQ
BgNVBAMMCWxvY2FsaG9zdDCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEB
ALvOu8dTY93vQX7tRyaooEoGgdHwV/eCLukTcDSFLxfv9HRcI0m0Sgz66prl7jfX
W1K3Fdb5eIYVw+Eq4mS4B2Wt2n/8u7wUTJEUIV/CQbjz0ngscGPqWuNMrljhHrlv
Cph3me82YpO6IfYtLpABrSJJj9j+wYCbzOvW9Ciq+Kx1dBf3Mhm7okPiIeZ4UZkP
wrJk04GXQNdq1o8V7TECsYP+XjFWecgpXse2a42LFcosFTO5F2Y8iBe7wcoC1VJt
SvuPEwJRXxKwKF/L3s1DVqWInhJoX3QxneLDoSm1QnLEkp/AQTY2yMF2tyv8qPt3
S4GLmimLxTWQQcUc2UiASlkCAwEAAaOBkjCBjzAMBgNVHRMBAf8EAjAAMA4GA1Ud
DwEB/wQEAwIHgDATBgNVHSUEDDAKBggrBgEFBQcDATAaBgNVHREEEzARgglsb2Nh
bGhvc3SHBH8AAAEwHQYDVR0OBBYEFO0395vdmmc2eJgE/tbvzH8mBxbuMB8GA1Ud
IwQYMBaAFL2dCsBqxTscLfEMBbW902R2gMc0MAoGCCqGSM49BAMCA0kAMEYCIQDV
zUpxBrNZK3xlr9L5r5F3PF9JJQIeLsZCUc+GtO2DZgIhAIKGMQqYLjVBfWst2BVu
BimKjborw+o6pAsPe9TyLTC1
-----END CERTIFICATE-----
";

const RSA_KEY_PEM: &str = "\
-----BEGIN PRIVATE KEY-----
MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQC7zrvHU2Pd70F+
7UcmqKBKBoHR8Ff3gi7pE3A0hS8X7/R0XCNJtEoM+uqa5e4311tStxXW+XiGFcPh
KuJkuAdlrdp//Lu8FEyRFCFfwkG489J4LHBj6lrjTK5Y4R65bwqYd5nvNmKTuiH2
LS6QAa0iSY/Y/sGAm8zr1vQoqvisdXQX9zIZu6JD4iHmeFGZD8KyZNOBl0DXataP
Fe0xArGD/l4xVnnIKV7HtmuNixXKLBUzuRdmPIgXu8HKAtVSbUr7jxMCUV8SsChf
y97NQ1aliJ4SaF90MZ3iw6EptUJyxJKfwEE2NsjBdrcr/Kj7d0uBi5opi8U1kEHF
HNlIgEpZAgMBAAECggEAHXvEhfPE81P6u8LjTyHc3BIucjdhj/UriSKolE4uSPs+
LMBEN+9qSqRfjUa4gaK47wDYGGIctiwXjrNNTFOJscA706jpDgs/w+zdmmtkJvV8
HqqXUFA7yYBBxKk+ygyxJKNuEpw+mIN5jmykaS4iMIZM41uHJDoRTxr1RKcml+gp
S547VmEmyi6bMwhOB7xc+suhp20yFMtjwoLA+j047L6RLgUqGyrj+nW9fefvZosY
r/UKtbKLuwKx2uNNtH2vj8yYiE7cTVTV4g4HlorECsTSyWjGKV90zfCKhouLt64Z
Z1GcNd+PzuRuszYHb89+cAGZs9HsJiAQix9s/Jo8WwKBgQDySWm4fTQWTkdxmwl3
zfx++xiZ73CanW7IKut651hbampqOgn751IaTSDPNB6rsYwFAOwZYCertj0LA7Fn
Y72qSS1AXBzyY1y9e8+plVPxL5BkfpzZSV7e7C7tOlsjqVeLOkgrfypY3eNWzCWE
vkdz0boOtOIie5Z1p3iFagvJzwKBgQDGb/M08kYNfNECY84SvCxqPfg5WHP4bMhA
Dvs+y1ieiF2sqf5rux6gORoChjNjrViPBXwSRZlo7R9+SkbQm464QrUFP93+YKUj
O5KRMY53QC2CNwhosNK3dr1/fmKix/ABpo95K12pC15jO3T9gGIC3qiCRrPDcf+z
4DvIVEQ7VwKBgD3l4Xt/iRoVv4zXhfC0kEhEkAFruYHWrKG4zVYl2l3obu1ajIht
jX0orTQiZZ+JiXMRzD+jYB8vPKMeu2jlg2QIs+XYYpDOL7g89E2n170rYKE784hT
hUhAYLC8kuImdjYcmql6IHB5p4XaO8+Q6SI+t2Dgd1FF76d5NIIpGH/jAoGAMfjP
Tm4UpiDgobFwm9c3eCnS8N4NlmoOo9MiAlZDIulEbc8Bey/MLp0yp6AUIO3ud1Xy
QMe2Mm5EmBEsdCw4bL6fx4ql5QGBlLXT2yyXrABFdZ1WSMb+yaTlY834GPYwwrmn
N+Rr2b47LtIyTASgqghYdzZG3tk+g5XceD6AUFECgYBkeSSUD4Eh6XyUzVAXKNdV
ygqVvJcNAkXAI95d5oa9Uvzl/BCkuzE5ioizSIzMVbJzRMPQv2QsG8iMQ2rpVAbK
XuXMHyc5usa6VI6OWDt8kf1evg85LB7onQuYki/Ot+HSJgIK2HlOkwxP8UuLc3h3
NsRp9btXTWZG7nu2tT/YQQ==
-----END PRIVATE KEY-----
";

const ED25519_CERT_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIBgzCCASmgAwIBAgIBBTAKBggqhkjOPQQDAjAaMRgwFgYDVQQDDA9CcnVsaW9u
IFRlc3QgQ0EwIBcNMjUwMTAxMDAwMDAwWhgPMjEyNTAxMDEwMDAwMDBaMBQxEjAQ
BgNVBAMMCWxvY2FsaG9zdDAqMAUGAytlcAMhAFSeB8kAqozL4/y4or+qJQLupUXJ
SNcuZOgNO3FL2Gv4o4GSMIGPMAwGA1UdEwEB/wQCMAAwDgYDVR0PAQH/BAQDAgeA
MBMGA1UdJQQMMAoGCCsGAQUFBwMBMBoGA1UdEQQTMBGCCWxvY2FsaG9zdIcEfwAA
ATAdBgNVHQ4EFgQU/OSxZnle3n0TwX9IEC+ByYKW4XswHwYDVR0jBBgwFoAUvZ0K
wGrFOxwt8QwFtb3TZHaAxzQwCgYIKoZIzj0EAwIDSAAwRQIhALdpBFeqRyxazaHI
RWPhB23eqMhAdCaZG/4Og+DRbRGmAiBVzHtEE/B2UBhrDR9VYf38u8LMv6ZSy/+R
iyXgVZRVuw==
-----END CERTIFICATE-----
";

const ED25519_KEY_PEM: &str = "\
-----BEGIN PRIVATE KEY-----
MC4CAQAwBQYDK2VwBCIEILC61XGGwfy0oezMOfDWZYvDKGRyelqjATNfKLWU8dcZ
-----END PRIVATE KEY-----
";

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("brulion-cli-p0-{tag}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    fn join_str(&self, rel: &str) -> String {
        self.path.join(rel).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn empty_context() -> Context {
    Context::new().with_environment(Box::new(|_| None))
}

fn cli_with(context: Context, words: &[&str], stdin: &str) -> (i32, String, String) {
    let mut argv = vec!["brulion-cli".to_owned()];
    argv.extend(words.iter().map(|w| (*w).to_owned()));
    let mut input = Cursor::new(stdin.as_bytes().to_vec());
    let mut out: Vec<u8> = Vec::new();
    let mut err: Vec<u8> = Vec::new();
    let code = {
        let mut streams = Streams {
            stdin: &mut input,
            stdout: &mut out,
            stderr: &mut err,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        run(&argv, context, &mut streams)
    };
    (
        code,
        String::from_utf8(out).expect("UTF-8 stdout"),
        String::from_utf8(err).expect("UTF-8 stderr"),
    )
}

fn json(text: &str) -> Object {
    match parse(text.as_bytes()) {
        Ok(Value::Object(o)) => o,
        other => panic!("expected JSON object: {other:?}: {text}"),
    }
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, bytes).expect("write file");
}

fn pem_leaf_der(cert_pem: &str) -> Vec<u8> {
    CertificateDer::pem_slice_iter(cert_pem.as_bytes())
        .next()
        .expect("cert present")
        .expect("valid test cert PEM")
        .as_ref()
        .to_vec()
}

#[allow(deprecated)]
fn tls_client_config_for_ca() -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for item in CertificateDer::pem_slice_iter(TEST_CA_CERT_PEM.as_bytes()) {
        let cert = item.expect("valid test CA PEM");
        roots.add(cert).expect("add test CA root cert");
    }
    let cfg =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("safe TLS versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
    Arc::new(cfg)
}

type HttpsResponse = Result<(String, Vec<u8>), String>;

fn https_request_loopback(port: u16, raw_request: &str) -> HttpsResponse {
    let cfg = tls_client_config_for_ca();
    let server_name = ServerName::try_from("127.0.0.1").expect("valid IP server name");
    let conn = ClientConnection::new(cfg, server_name).map_err(|e| e.to_string())?;
    let tcp = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let mut tls = StreamOwned::new(conn, tcp);
    tls.write_all(raw_request.as_bytes())
        .map_err(|e| e.to_string())?;
    tls.flush().map_err(|e| e.to_string())?;
    let leaf_der = tls
        .conn
        .peer_certificates()
        .and_then(|chain| chain.first())
        .map(|c| c.as_ref().to_vec())
        .unwrap_or_default();
    let mut resp = Vec::new();
    match tls.read_to_end(&mut resp) {
        Ok(_) => {}
        Err(e) if !resp.is_empty() && e.kind() == std::io::ErrorKind::UnexpectedEof => {}
        Err(e) => return Err(e.to_string()),
    }
    Ok((String::from_utf8_lossy(&resp).into_owned(), leaf_der))
}

fn plaintext_probe_loopback(port: u16, raw_request: &str) -> String {
    let Ok(mut tcp) = TcpStream::connect(("127.0.0.1", port)) else {
        return String::new();
    };
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = tcp.set_write_timeout(Some(Duration::from_millis(500)));
    let _ = tcp.write_all(raw_request.as_bytes());
    let mut resp = Vec::new();
    let _ = tcp.read_to_end(&mut resp);
    String::from_utf8_lossy(&resp).into_owned()
}

// ---- 1a. `mcp serve` real TLS (ECDSA, RSA, Ed25519, plaintext refusal, invalid PEM rejection) ---

#[test]
fn mcp_serve_real_tls_handshake_rejects_plaintext_and_invalid_pem() {
    let tmp = TempDir::new("mcp-tls");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let auth_file = tmp.join_str("state/mcp-remote.json");
    fs::create_dir_all(&vault).expect("mkdir vault");
    write_file(&tmp.join("Notatki/Ogród.md"), "- żółw\n".as_bytes());

    let mut store = Store::new(auth_file.as_str());
    store
        .update(|s| {
            s.password = oauth::hash_password("Hasło właściciela 1", 1000);
            true
        })
        .expect("seed password");

    let ec1_cert = tmp.join_str("tls/ec1-cert.pem");
    let ec1_key = tmp.join_str("tls/ec1-key.pem");
    let ec2_key = tmp.join_str("tls/ec2-key.pem");
    let bad_cert = tmp.join_str("tls/bad-cert.pem");
    let enc_key = tmp.join_str("tls/enc-key.pem");
    write_file(Path::new(&ec1_cert), EC1_CERT_PEM.as_bytes());
    write_file(Path::new(&ec1_key), EC1_KEY_PEM.as_bytes());
    write_file(Path::new(&ec2_key), EC2_KEY_PEM.as_bytes());
    write_file(Path::new(&bad_cert), b"not a pem certificate\n");
    write_file(
        Path::new(&enc_key),
        b"-----BEGIN ENCRYPTED PRIVATE KEY-----\nAAAA\n-----END ENCRYPTED PRIVATE KEY-----\n",
    );

    // Invalid PEM, encrypted key, and mismatched cert/key MUST all be rejected at startup.
    for (label, cert_path, key_path) in [
        ("invalid cert", bad_cert.as_str(), ec1_key.as_str()),
        ("encrypted key", ec1_cert.as_str(), enc_key.as_str()),
        ("mismatched pair", ec1_cert.as_str(), ec2_key.as_str()),
    ] {
        let (code, out, _) = cli_with(
            empty_context().with_stop_signal(Arc::new(AtomicBool::new(true))),
            &[
                "mcp",
                "serve",
                "--vault",
                &vault,
                "--state-dir",
                &state_dir,
                "--auth-file",
                &auth_file,
                "--port",
                "0",
                "--tls-cert",
                cert_path,
                "--tls-key",
                key_path,
            ],
            "",
        );
        assert_eq!(code, 5, "{label} should fail with exit 5: {out}");
        assert_eq!(
            json(&out).value("error").get("code").to_qstring(),
            "cannot_serve",
            "{label}: {out}"
        );
    }

    // Real TLS handshake with ECDSA P-256, RSA-2048, and Ed25519 certs + plaintext refusal.
    for (alg, cert_pem, key_pem) in [
        ("ecdsa", EC1_CERT_PEM, EC1_KEY_PEM),
        ("rsa", RSA_CERT_PEM, RSA_KEY_PEM),
        ("ed25519", ED25519_CERT_PEM, ED25519_KEY_PEM),
    ] {
        let cert_path = tmp.join_str(&format!("tls/{alg}-cert.pem"));
        let key_path = tmp.join_str(&format!("tls/{alg}-key.pem"));
        write_file(Path::new(&cert_path), cert_pem.as_bytes());
        write_file(Path::new(&key_path), key_pem.as_bytes());

        let stop = Arc::new(AtomicBool::new(false));
        let client_stop = Arc::clone(&stop);
        let outcome: Arc<Mutex<Option<(HttpsResponse, String)>>> = Arc::new(Mutex::new(None));
        let outcome_in = Arc::clone(&outcome);
        let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let handle_in = Arc::clone(&handle_slot);

        let ctx = empty_context()
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |port| {
                let stop_flag = Arc::clone(&client_stop);
                let out_slot = Arc::clone(&outcome_in);
                let h = thread::spawn(move || {
                    let _guard = StopOnDrop(stop_flag);
                    let req = format!(
                        "GET /.well-known/oauth-protected-resource HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
                    );
                    let tls_res = https_request_loopback(port, &req);
                    let plain_res = plaintext_probe_loopback(port, &req);
                    *out_slot.lock().expect("lock outcome") = Some((tls_res, plain_res));
                });
                *handle_in.lock().expect("lock handle") = Some(h);
            }));

        let (code, out, err) = cli_with(
            ctx,
            &[
                "mcp",
                "serve",
                "--vault",
                &vault,
                "--state-dir",
                &state_dir,
                "--auth-file",
                &auth_file,
                "--port",
                "0",
                "--tls-cert",
                &cert_path,
                "--tls-key",
                &key_path,
            ],
            "",
        );
        if let Some(h) = handle_slot.lock().expect("join").take() {
            h.join().expect("join TLS client thread");
        }

        assert_eq!(code, 0, "{alg}: stdout={out} stderr={err}");
        let doc = json(out.lines().next().expect("startup json"));
        let res = doc.value("result").to_object();
        assert!(res.value("tls").to_bool(), "{alg}: {out}");
        let bound_port = res.value("port").to_int();
        assert_eq!(
            res.value("endpoint").to_qstring(),
            format!("https://127.0.0.1:{bound_port}/mcp"),
            "{alg}"
        );

        let (tls_res, plain_res) = outcome
            .lock()
            .expect("lock outcome")
            .take()
            .expect("client ran");
        let (https_body, leaf_der) =
            tls_res.unwrap_or_else(|e| panic!("{alg}: TLS handshake failed: {e}"));
        assert_eq!(leaf_der, pem_leaf_der(cert_pem), "{alg}: leaf cert DER");
        assert!(
            https_body.starts_with("HTTP/1.1 200 OK"),
            "{alg}: {https_body}"
        );
        assert!(
            https_body.contains(&format!("https://127.0.0.1:{bound_port}/mcp")),
            "{alg}: {https_body}"
        );
        assert!(
            !plain_res.contains("HTTP/1.1 200"),
            "{alg}: TLS server MUST NEVER serve plaintext HTTP: {plain_res:?}"
        );
    }
}

// ---- 1b. `acp serve` real TLS (ECDSA, RSA, Ed25519, plaintext refusal, invalid PEM, hot-reload)

#[test]
fn acp_serve_real_tls_handshake_rejects_plaintext_and_supports_hot_reload() {
    let tmp = TempDir::new("acp-tls");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let state_file = tmp.join_str("state/acp-remote.json");
    fs::create_dir_all(&vault).expect("mkdir vault");

    let mut store = HostStateStore::with_std_fs(state_file.as_str());
    store
        .update(|s| {
            s.devices.push(PairedDevice {
                id: "dev_tls".to_owned(),
                name: "Telefon TLS".to_owned(),
                token_hash: secret_hash("tok-tls-żółć"),
                created_ms: Some(1_791_970_000_000),
                last_used_ms: Some(1_791_970_000_000),
                scopes: Scopes::ALL,
            });
            true
        })
        .expect("seed paired device");

    let cert_path = tmp.join_str("tls/cert.pem");
    let key_path = tmp.join_str("tls/key.pem");
    let bad_key = tmp.join_str("tls/bad-key.pem");
    write_file(Path::new(&cert_path), EC1_CERT_PEM.as_bytes());
    write_file(Path::new(&bad_key), EC2_KEY_PEM.as_bytes());

    // Mismatched cert/key MUST be rejected with a descriptive error (never "This build has no TLS").
    let (code, out, _) = cli_with(
        empty_context().with_stop_signal(Arc::new(AtomicBool::new(true))),
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--state-file",
            &state_file,
            "--agent",
            "claude",
            "--port",
            "0",
            "--tls-cert",
            &cert_path,
            "--tls-key",
            &bad_key,
        ],
        "",
    );
    assert_eq!(code, 5, "{out}");
    let err_obj = json(&out).value("error").to_object();
    assert_eq!(err_obj.value("code").to_qstring(), "cannot_serve");
    assert!(
        !err_obj.value("message").to_qstring().contains("has no TLS"),
        "expected real PEM validation error, got: {out}"
    );

    // Real TLS handshake with ECDSA + plaintext refusal + live hot-reload to EC2 cert.
    write_file(Path::new(&cert_path), EC1_CERT_PEM.as_bytes());
    write_file(Path::new(&key_path), EC1_KEY_PEM.as_bytes());

    type AcpTlsResult = (HttpsResponse, String, HttpsResponse);
    let stop = Arc::new(AtomicBool::new(false));
    let client_stop = Arc::clone(&stop);
    let outcome: Arc<Mutex<Option<AcpTlsResult>>> = Arc::new(Mutex::new(None));
    let outcome_in = Arc::clone(&outcome);
    let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let handle_in = Arc::clone(&handle_slot);
    let cert_for_reload = cert_path.clone();
    let key_for_reload = key_path.clone();

    let ctx = empty_context()
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let stop_flag = Arc::clone(&client_stop);
            let out_slot = Arc::clone(&outcome_in);
            let cp = cert_for_reload.clone();
            let kp = key_for_reload.clone();
            let h = thread::spawn(move || {
                let _guard = StopOnDrop(stop_flag);
                let req = format!(
                    "GET /acp/v1/info HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer tok-tls-żółć\r\nConnection: close\r\n\r\n"
                );
                let first_tls = https_request_loopback(port, &req);
                let plain_res = plaintext_probe_loopback(port, &req);

                // Rotate cert/key on disk; AcpHost checks TLS file mtimes on its 10s maintenance tick.
                let ec2_der = pem_leaf_der(EC2_CERT_PEM);
                thread::sleep(Duration::from_millis(25));
                write_file(Path::new(&cp), EC2_CERT_PEM.as_bytes());
                write_file(Path::new(&kp), EC2_KEY_PEM.as_bytes());
                let deadline = std::time::Instant::now() + Duration::from_secs(15);
                let mut reloaded_tls = Err("reload did not take effect".to_owned());
                while std::time::Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(200));
                    match https_request_loopback(port, &req) {
                        Ok((body, der)) if der == ec2_der => {
                            reloaded_tls = Ok((body, der));
                            break;
                        }
                        Ok((_, _)) => {
                            reloaded_tls = Err("server still presented old cert".to_owned());
                        }
                        Err(err) => reloaded_tls = Err(err),
                    }
                }
                *out_slot.lock().expect("lock outcome") = Some((first_tls, plain_res, reloaded_tls));
            });
            *handle_in.lock().expect("lock handle") = Some(h);
        }));

    let (code, out, err) = cli_with(
        ctx,
        &[
            "acp",
            "serve",
            "--vault",
            &vault,
            "--state-dir",
            &state_dir,
            "--state-file",
            &state_file,
            "--agent",
            "claude",
            "--port",
            "0",
            "--tls-cert",
            &cert_path,
            "--tls-key",
            &key_path,
        ],
        "",
    );
    if let Some(h) = handle_slot.lock().expect("join").take() {
        h.join().expect("join ACP TLS client thread");
    }

    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let doc = json(out.lines().next().expect("startup json"));
    let res = doc.value("result").to_object();
    assert!(res.value("tls").to_bool(), "{out}");
    let bound_port = res.value("port").to_int();
    assert_eq!(
        res.value("url").to_qstring(),
        format!("https://127.0.0.1:{bound_port}")
    );

    let (first_tls, plain_res, reloaded_tls) = outcome
        .lock()
        .expect("lock outcome")
        .take()
        .expect("client ran");
    let (body1, der1) = first_tls.unwrap_or_else(|e| panic!("ACP TLS handshake failed: {e}"));
    assert_eq!(der1, pem_leaf_der(EC1_CERT_PEM), "initial EC1 cert DER");
    assert!(body1.starts_with("HTTP/1.1 200 OK"), "{body1}");
    assert!(body1.contains("\"claude\""), "{body1}");
    assert!(
        !plain_res.contains("HTTP/1.1 200"),
        "ACP TLS server MUST NEVER serve plaintext HTTP: {plain_res:?}"
    );
    let (body2, der2) = reloaded_tls.unwrap_or_else(|e| panic!("ACP TLS hot-reload failed: {e}"));
    assert_eq!(der2, pem_leaf_der(EC2_CERT_PEM), "reloaded EC2 cert DER");
    assert!(body2.starts_with("HTTP/1.1 200 OK"), "{body2}");
    assert!(body2.contains("\"claude\""), "{body2}");

    // Also verify RSA and Ed25519 certs on `acp serve`.
    for (alg, cert_pem, key_pem) in [
        ("rsa", RSA_CERT_PEM, RSA_KEY_PEM),
        ("ed25519", ED25519_CERT_PEM, ED25519_KEY_PEM),
    ] {
        let cp = tmp.join_str(&format!("tls/acp-{alg}-cert.pem"));
        let kp = tmp.join_str(&format!("tls/acp-{alg}-key.pem"));
        write_file(Path::new(&cp), cert_pem.as_bytes());
        write_file(Path::new(&kp), key_pem.as_bytes());

        let stop = Arc::new(AtomicBool::new(false));
        let client_stop = Arc::clone(&stop);
        let resp_slot: Arc<Mutex<Option<HttpsResponse>>> = Arc::new(Mutex::new(None));
        let resp_in = Arc::clone(&resp_slot);
        let h_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let h_in = Arc::clone(&h_slot);

        let ctx = empty_context()
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |port| {
                let stop_flag = Arc::clone(&client_stop);
                let slot = Arc::clone(&resp_in);
                let h = thread::spawn(move || {
                    let _guard = StopOnDrop(stop_flag);
                    let req = format!(
                        "GET /acp/v1/info HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer tok-tls-żółć\r\nConnection: close\r\n\r\n"
                    );
                    *slot.lock().expect("lock") = Some(https_request_loopback(port, &req));
                });
                *h_in.lock().expect("lock") = Some(h);
            }));

        let (code, out, err) = cli_with(
            ctx,
            &[
                "acp",
                "serve",
                "--vault",
                &vault,
                "--state-dir",
                &state_dir,
                "--state-file",
                &state_file,
                "--agent",
                "claude",
                "--port",
                "0",
                "--tls-cert",
                &cp,
                "--tls-key",
                &kp,
            ],
            "",
        );
        if let Some(h) = h_slot.lock().expect("join").take() {
            h.join().expect("join");
        }
        assert_eq!(code, 0, "{alg}: stdout={out} stderr={err}");
        let (body, der) = resp_slot
            .lock()
            .expect("lock")
            .take()
            .expect("ran")
            .unwrap_or_else(|e| panic!("ACP {alg} TLS handshake failed: {e}"));
        assert_eq!(der, pem_leaf_der(cert_pem), "{alg}: leaf cert DER");
        assert!(body.starts_with("HTTP/1.1 200 OK"), "{alg}: {body}");
    }
}

// ---- 2. `brulion-cli app hooks serve` live HTTP + IPC forwarding --------------------------------

#[cfg(unix)]
#[test]
fn app_hooks_serve_live_http_forwards_to_ipc_and_validates_grant() {
    use std::os::unix::fs::PermissionsExt;

    use brulion_ipc::control_key_for;
    use brulion_ipc::instance::key_for;
    use brulion_ipc::server::GrantScope;
    use brulion_ipc::transport::ControlSocketServer;

    let tmp = TempDir::new("hooks-serve");
    let data_dir = tmp.join("data");
    let runtime_dir = tmp.join("run");
    fs::create_dir_all(&data_dir).expect("mkdir data");
    fs::create_dir_all(&runtime_dir).expect("mkdir run");
    fs::set_permissions(&runtime_dir, fs::Permissions::from_mode(0o700))
        .expect("chmod 0700 runtime dir");

    let data_str = data_dir.to_string_lossy().into_owned();
    let run_str = runtime_dir.to_string_lossy().into_owned();
    let make_env = |hook_token: Option<&str>| {
        let d = data_str.clone();
        let r = run_str.clone();
        let t = hook_token.map(str::to_owned);
        Context::new().with_environment(Box::new(move |name| match name {
            "XDG_DATA_HOME" => Some(d.clone()),
            "XDG_RUNTIME_DIR" => Some(r.clone()),
            "BRULION_APP_HOOK_TOKEN" => t.clone(),
            _ => None,
        }))
    };

    // Without BRULION_APP_HOOK_TOKEN -> exit 5 `no_grant` (never `not_a_tool`).
    let (code, out, _) = cli_with(
        make_env(None),
        &["app", "hooks", "serve", "--port", "0"],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "no_grant",
        "{out}"
    );

    // Invalid port -> exit 2 `bad_port` (never `not_a_tool`).
    let (code, out, _) = cli_with(
        make_env(Some("some-grant")),
        &["app", "hooks", "serve", "--port", "70000"],
        "",
    );
    assert_eq!(code, 2, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "bad_port",
        "{out}"
    );

    // Start a real IPC ControlSocketServer with a GrantScope::Hook grant.
    let app_data_dir = make_env(None).app_data_dir();
    let ctrl_key = control_key_for(&key_for(&app_data_dir, &run_str));
    let mut ipc_server = ControlSocketServer::new();
    ipc_server.set_open(false);
    let hook_grant = ipc_server.add_grant("webhooks", GrantScope::Hook);
    assert!(
        ipc_server.listen(&ctrl_key),
        "listen IPC control socket: {}",
        ipc_server.error_string()
    );

    let received_calls: Arc<Mutex<Vec<(String, Object)>>> = Arc::new(Mutex::new(Vec::new()));
    let calls_bg = Arc::clone(&received_calls);
    let ipc_stop = Arc::new(AtomicBool::new(false));
    let ipc_stop_bg = Arc::clone(&ipc_stop);
    let known_hook_token = "w".repeat(43);
    let known_bg = known_hook_token.clone();

    let ipc_thread = thread::spawn(move || {
        use brulion_ipc::transport::ControlEvent;
        while !ipc_stop_bg.load(Ordering::Relaxed) {
            for event in ipc_server.poll() {
                let ControlEvent::Request {
                    request: req,
                    reply,
                } = event
                else {
                    continue;
                };
                calls_bg
                    .lock()
                    .expect("lock calls")
                    .push((req.method.clone(), req.params.clone()));
                if req.method == "hello" {
                    let mut ok = Object::new();
                    ok.insert("ok", true);
                    ipc_server.answer_ok(&reply, &Value::Object(ok));
                } else if req.method == "chatHook" {
                    let mut resp = Object::new();
                    if req.params.value("token").to_qstring() == known_bg {
                        resp.insert("status", "started");
                        resp.insert("conversation", "AI/2026-12-19 Żółw.md");
                    } else {
                        resp.insert("status", "unknown");
                    }
                    ipc_server.answer_ok(&reply, &Value::Object(resp));
                } else {
                    ipc_server.answer_fail(&reply, "unknown_method", "unexpected", &Object::new());
                }
            }
            thread::sleep(Duration::from_millis(2));
        }
    });

    // Wrong hook grant token -> exit 5 `app_not_reached`.
    let (code, out, _) = cli_with(
        make_env(Some("wrong-hook-grant")),
        &["app", "hooks", "serve", "--port", "0"],
        "",
    );
    assert_eq!(code, 5, "{out}");
    assert_eq!(
        json(&out).value("error").get("code").to_qstring(),
        "app_not_reached",
        "{out}"
    );

    // Valid hook grant token -> starts real HTTP listener on port 0 and forwards requests.
    let stop = Arc::new(AtomicBool::new(false));
    let client_stop = Arc::clone(&stop);
    let responses: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let responses_in = Arc::clone(&responses);
    let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
    let handle_in = Arc::clone(&handle_slot);
    let known_for_client = known_hook_token.clone();
    let unknown_hook_token = "u".repeat(43);
    let unknown_for_client = unknown_hook_token.clone();

    let ctx = make_env(Some(&hook_grant))
        .with_stop_signal(stop)
        .with_on_listening(Box::new(move |port| {
            let stop_flag = Arc::clone(&client_stop);
            let out_slot = Arc::clone(&responses_in);
            let known = known_for_client.clone();
            let unknown = unknown_for_client.clone();
            let h = thread::spawn(move || {
                let _guard = StopOnDrop(stop_flag);
                let send = |raw: &str| -> String {
                    let mut stream =
                        TcpStream::connect(("127.0.0.1", port)).expect("connect hook server");
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    stream.write_all(raw.as_bytes()).expect("write hook req");
                    let mut buf = Vec::new();
                    let _ = stream.read_to_end(&mut buf);
                    String::from_utf8_lossy(&buf).into_owned()
                };

                let r_root = send(&format!(
                    "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
                ));
                let body = r#"{"tytuł":"Zażółć gęślą jaźń","priorytet":"wysoki"}"#;
                let r_post = send(&format!(
                    "POST /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ));
                let r_unknown = send(&format!(
                    "POST /hooks/{unknown} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                ));
                let r_method = send(&format!(
                    "GET /hooks/{known} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
                ));

                *out_slot.lock().expect("lock responses") =
                    vec![r_root, r_post, r_unknown, r_method];
            });
            *handle_in.lock().expect("lock handle") = Some(h);
        }));

    let (code, out, err) = cli_with(ctx, &["app", "hooks", "serve", "--port", "0"], "");
    if let Some(h) = handle_slot.lock().expect("join").take() {
        h.join().expect("join hooks client");
    }
    ipc_stop.store(true, Ordering::Relaxed);
    ipc_thread.join().expect("join IPC server");

    assert_eq!(code, 0, "stdout={out} stderr={err}");
    let doc = json(out.lines().next().expect("startup JSON line"));
    assert!(doc.value("ok").to_bool(), "{out}");
    assert_eq!(doc.value("command").to_qstring(), "app.hooks.serve");
    let bound_port = doc.value("result").get("port").to_int();
    assert!(bound_port > 0, "{out}");
    assert_eq!(
        doc.value("result").get("local").to_qstring(),
        format!("http://127.0.0.1:{bound_port}")
    );

    // Tokens MUST be masked on stderr.
    assert!(
        !err.contains(&known_hook_token) && !err.contains(&unknown_hook_token),
        "hook tokens must never appear unmasked in stderr: {err}"
    );

    let resps = responses.lock().expect("lock responses");
    assert_eq!(resps.len(), 4);
    assert!(resps[0].starts_with("HTTP/1.1 200 OK"), "{}", resps[0]);
    assert!(resps[0].contains("webhooks"), "{}", resps[0]);
    assert!(resps[1].starts_with("HTTP/1.1 202"), "{}", resps[1]);
    assert!(resps[1].contains("AI/2026-12-19 Żółw.md"), "{}", resps[1]);
    assert!(resps[2].starts_with("HTTP/1.1 404"), "{}", resps[2]);
    assert!(resps[3].starts_with("HTTP/1.1 405"), "{}", resps[3]);
    assert!(resps[3].contains("Allow: POST"), "{}", resps[3]);

    let calls = received_calls.lock().expect("lock calls");
    let chat_hook = calls
        .iter()
        .find(|(m, p)| m == "chatHook" && p.value("token").to_qstring() == known_hook_token)
        .expect("chatHook call forwarded to IPC");
    assert_eq!(chat_hook.1.value("kind").to_qstring(), "json");
    assert!(
        chat_hook
            .1
            .value("text")
            .to_qstring()
            .contains("Zażółć gęślą jaźń")
    );
}

// ---- 3. MCP vault refresh on external filesystem changes (stdio + HTTP `mcp serve`) -------------

fn call_mcp_tool(
    dispatcher: &mut McpDispatcher<'_>,
    policy: &McpPolicy,
    id: i64,
    tool: &str,
    arguments_json: &str,
) -> Object {
    let req_str = format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments_json}}}}}"#
    );
    let req = json(&req_str);
    dispatcher
        .handle(&req, policy)
        .response
        .expect("MCP tool response")
        .value("result")
        .to_object()
}

#[test]
fn mcp_stdio_and_http_refresh_external_vault_changes_with_polish_diacritics() {
    let tmp = TempDir::new("mcp-refresh");
    let vault = tmp.join("Notatki");
    let state_dir = tmp.join("state");
    fs::create_dir_all(&vault).expect("mkdir vault");
    write_file(&vault.join("Start.md"), "- początek dnia\n".as_bytes());

    // Part A: long-lived stdio MCP dispatcher sees external create / modify / delete immediately.
    {
        let mut ctx = empty_context();
        ctx.globals.vault = vault.to_string_lossy().into_owned();
        ctx.globals.state_dir = state_dir.to_string_lossy().into_owned();
        ctx.serving = true;
        ctx.notebook().expect("open notebook").index();

        let policy = McpPolicy::default();
        let mut dispatcher = McpDispatcher::new(&mut ctx);

        // Before external file exists: search finds nothing.
        let r0 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            1,
            "brulion_search",
            r#"{"text":"zażółć"}"#,
        );
        assert!(!r0.value("isError").to_bool(), "{r0:?}");
        assert!(
            r0.value("structuredContent")
                .get("result")
                .get("hits")
                .to_array()
                .is_empty(),
            "unexpected hit before file creation: {r0:?}"
        );

        // External program creates a new note with Polish diacritics in both filename and content.
        let polish_note = vault.join("Notatka-żółć.md");
        write_file(
            &polish_note,
            "- Pierwszy wpis: zażółć gęślą jaźń\n".as_bytes(),
        );

        let r1 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            2,
            "brulion_search",
            r#"{"text":"zażółć"}"#,
        );
        let hits1 = r1
            .value("structuredContent")
            .get("result")
            .get("hits")
            .to_array();
        assert_eq!(
            hits1.len(),
            1,
            "external new note must be visible immediately in brulion_search: {r1:?}"
        );
        assert_eq!(hits1[0].get("path").to_qstring(), "Notatka-żółć.md");

        let read1 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            3,
            "brulion_page_read",
            r#"{"ref":"Notatka-żółć.md"}"#,
        );
        assert!(!read1.value("isError").to_bool(), "{read1:?}");
        assert!(
            read1
                .value("structuredContent")
                .get("result")
                .get("content")
                .to_qstring()
                .contains("zażółć gęślą jaźń"),
            "{read1:?}"
        );

        // External program modifies the note on disk (different length + later mtime).
        thread::sleep(Duration::from_millis(15));
        write_file(
            &polish_note,
            "- Zmieniona notatka: źrebię i ćma nad łodzią w Gdańsku\n".as_bytes(),
        );

        let r2 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            4,
            "brulion_search",
            r#"{"text":"źrebię"}"#,
        );
        let hits2 = r2
            .value("structuredContent")
            .get("result")
            .get("hits")
            .to_array();
        assert_eq!(
            hits2.len(),
            1,
            "external edit must be visible immediately in brulion_search: {r2:?}"
        );

        let r2_old = call_mcp_tool(
            &mut dispatcher,
            &policy,
            5,
            "brulion_search",
            r#"{"text":"zażółć"}"#,
        );
        assert!(
            r2_old
                .value("structuredContent")
                .get("result")
                .get("hits")
                .to_array()
                .is_empty(),
            "stale content from before external edit must be gone: {r2_old:?}"
        );

        let read2 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            6,
            "brulion_page_read",
            r#"{"ref":"Notatka-żółć.md"}"#,
        );
        assert!(
            read2
                .value("structuredContent")
                .get("result")
                .get("content")
                .to_qstring()
                .contains("źrebię i ćma"),
            "{read2:?}"
        );

        // External program deletes the note from disk.
        fs::remove_file(&polish_note).expect("remove polish note");
        let r3 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            7,
            "brulion_search",
            r#"{"text":"źrebię"}"#,
        );
        assert!(
            r3.value("structuredContent")
                .get("result")
                .get("hits")
                .to_array()
                .is_empty(),
            "deleted note must vanish from brulion_search: {r3:?}"
        );
        let read3 = call_mcp_tool(
            &mut dispatcher,
            &policy,
            8,
            "brulion_page_read",
            r#"{"ref":"Notatka-żółć.md"}"#,
        );
        assert!(
            read3.value("isError").to_bool(),
            "deleted note must return error on brulion_page_read: {read3:?}"
        );
    }

    // Part B: live HTTP `brulion-cli mcp serve` also detects external vault edits between calls.
    {
        let auth_file = tmp.join_str("state/mcp-refresh.json");
        let access_token = "bat_mcp_refresh_token_123456";
        let future_ms = 4_102_444_800_000_i64; // 2100-01-01T00:00:00Z
        let mut store = Store::new(auth_file.as_str());
        store
            .update(|s| {
                s.password = oauth::hash_password("Hasło właściciela 1", 1000);
                s.grants.push(Grant {
                    id: "bgr_refresh".to_owned(),
                    client_id: "bcl_test".to_owned(),
                    client_name: "Test Client".to_owned(),
                    redirect_uri: "http://127.0.0.1/cb".to_owned(),
                    scopes: vec!["notes:read".to_owned()],
                    resource: "http://127.0.0.1/mcp".to_owned(),
                    created: Some(1_791_970_000_000),
                    access: vec![Token {
                        hash: oauth::token_hash(access_token),
                        expires: Some(future_ms),
                    }],
                    refresh: Token {
                        hash: oauth::token_hash("brt_mcp_refresh_token_123456"),
                        expires: Some(future_ms),
                    },
                    ..Grant::default()
                });
                true
            })
            .expect("seed oauth grant");

        let stop = Arc::new(AtomicBool::new(false));
        let client_stop = Arc::clone(&stop);
        let outcome: Arc<Mutex<Option<(String, String)>>> = Arc::new(Mutex::new(None));
        let outcome_in = Arc::clone(&outcome);
        let handle_slot: Arc<Mutex<Option<thread::JoinHandle<()>>>> = Arc::new(Mutex::new(None));
        let handle_in = Arc::clone(&handle_slot);
        let vault_for_writer = vault.clone();

        let ctx = empty_context()
            .with_stop_signal(stop)
            .with_on_listening(Box::new(move |port| {
                let stop_flag = Arc::clone(&client_stop);
                let out_slot = Arc::clone(&outcome_in);
                let v_dir = vault_for_writer.clone();
                let h = thread::spawn(move || {
                    let _guard = StopOnDrop(stop_flag);
                    let post_mcp = |session: Option<&str>, body: &str| -> (Option<String>, String) {
                        let mut stream =
                            TcpStream::connect(("127.0.0.1", port)).expect("connect mcp serve");
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut req = format!(
                            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {access_token}\r\nAccept: application/json, text/event-stream\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                            body.len()
                        );
                        if let Some(sid) = session {
                            req.push_str(&format!(
                                "Mcp-Session-Id: {sid}\r\nMCP-Protocol-Version: 2025-11-25\r\n"
                            ));
                        }
                        req.push_str("\r\n");
                        stream.write_all(req.as_bytes()).expect("write hdr");
                        stream.write_all(body.as_bytes()).expect("write body");
                        let mut raw = Vec::new();
                        let _ = stream.read_to_end(&mut raw);
                        let text = String::from_utf8_lossy(&raw).into_owned();
                        let sid = text.lines().find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("Mcp-Session-Id")
                                .then(|| v.trim().to_owned())
                        });
                        (sid, text)
                    };

                    let (sid, init_resp) = post_mcp(
                        None,
                        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
                    );
                    let sid = sid.unwrap_or_else(|| {
                        panic!("expected Mcp-Session-Id header in initialize response: {init_resp}")
                    });
                    let search_body = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"brulion_search","arguments":{"text":"świerk"}}}"#;
                    let (_, before) = post_mcp(Some(&sid), search_body);

                    write_file(
                        &v_dir.join("Las-świerk.md"),
                        "- Rosnący świerk w górach\n".as_bytes(),
                    );

                    let (_, after) = post_mcp(Some(&sid), search_body);
                    *out_slot.lock().expect("lock outcome") = Some((before, after));
                });
                *handle_in.lock().expect("lock handle") = Some(h);
            }));

        let vault_str = vault.to_string_lossy().into_owned();
        let state_str = state_dir.to_string_lossy().into_owned();
        let (code, out, err) = cli_with(
            ctx,
            &[
                "mcp",
                "serve",
                "--vault",
                &vault_str,
                "--state-dir",
                &state_str,
                "--auth-file",
                &auth_file,
                "--public-url",
                "http://127.0.0.1",
                "--port",
                "0",
            ],
            "",
        );
        if let Some(h) = handle_slot.lock().expect("join").take() {
            h.join().expect("join mcp serve client");
        }
        assert_eq!(code, 0, "stdout={out} stderr={err}");
        let (before, after) = outcome
            .lock()
            .expect("lock outcome")
            .take()
            .expect("client ran");
        assert!(
            before.starts_with("HTTP/1.1 200 OK"),
            "before response: {before}"
        );
        assert!(
            !before.contains("Las-świerk.md"),
            "before should not contain uncreated note: {before}"
        );
        assert!(
            after.starts_with("HTTP/1.1 200 OK"),
            "after response: {after}"
        );
        assert!(
            after.contains("Las-świerk.md"),
            "mcp serve must refresh external note before tools/call: {after}"
        );
    }
}

// ---- 4. `acp agent` fallback to `shell-state.json` + Settings → System hints --------------------

#[test]
fn acp_agent_falls_back_to_tauri_shell_state_json_and_ignores_keychain_sentinel() {
    let tmp = TempDir::new("acp-agent-state");
    let vault = tmp.join_str("Notatki");
    let state_dir = tmp.join_str("state");
    let cfg_dir = tmp.join("config");
    let home_dir = tmp.join("home");
    fs::create_dir_all(&vault).expect("mkdir vault");
    fs::create_dir_all(&cfg_dir).expect("mkdir config");
    fs::create_dir_all(&home_dir).expect("mkdir home");
    write_file(&tmp.join("Notatki/Zakupy.md"), "- chleb\n".as_bytes());

    let cfg_str = cfg_dir.to_string_lossy().into_owned();
    let home_str = home_dir.to_string_lossy().into_owned();
    let env_lookup = {
        let c = cfg_str.clone();
        let h = home_str.clone();
        move |name: &str| match name {
            "XDG_CONFIG_HOME" | "APPDATA" => Some(c.clone()),
            "HOME" | "USERPROFILE" => Some(h.clone()),
            _ => None,
        }
    };
    let shell_state_path =
        tauri_shell_state_path(Platform::current(), &env_lookup).expect("shell-state path");

    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1}}"#,
        "\n",
    );

    // 1. No Brulion.ini, Tauri shell-state.json configures OpenAI-compatible provider.
    write_file(
        Path::new(&shell_state_path),
        r#"{"ai":{"provider":"openai","baseUrl":"https://api.example.invalid/v1","model":"gpt-4o-żółć","apiKey":"sk-tauri-test"}}"#
            .as_bytes(),
    );
    let ctx = Context::new().with_environment(Box::new(env_lookup.clone()));
    let (code, out, err) = cli_with(
        ctx,
        &["acp", "agent", "--vault", &vault, "--state-dir", &state_dir],
        input,
    );
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    assert!(
        err.contains("asking openai (gpt-4o-żółć)"),
        "expected shell-state.json AI provider & model in stderr, got: {err}"
    );
    assert!(
        !err.contains("no API key") && !err.contains("names no model"),
        "usable shell-state.json config should report no AI problem: {err}"
    );

    // 2. Keychain sentinel `__brulion_keychain__` MUST NOT be treated as a real API key.
    write_file(
        Path::new(&shell_state_path),
        br#"{"ai":{"provider":"anthropic","model":"claude-sonnet-4-5","apiKey":"__brulion_keychain__"}}"#,
    );
    let ctx = Context::new().with_environment(Box::new(env_lookup.clone()));
    let (code, out, err) = cli_with(
        ctx,
        &["acp", "agent", "--vault", &vault, "--state-dir", &state_dir],
        input,
    );
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    assert!(
        err.contains("asking anthropic (claude-sonnet-4-5)"),
        "expected anthropic model from shell-state.json, got: {err}"
    );
    assert!(
        err.contains("has no API key"),
        "keychain sentinel must not satisfy api_key check: {err}"
    );

    // 3. Legacy Brulion.ini takes precedence over shell-state.json when present.
    write_file(
        Path::new(&shell_state_path),
        br#"{"ai":{"provider":"openai","model":"from-tauri","apiKey":"sk-tauri"}}"#,
    );
    let ini_path = cfg_dir.join("Brulion/Brulion.ini");
    write_file(&ini_path, b"[ai]\nprovider=openai\nmodel=from-legacy-ini\n");
    let ctx = Context::new().with_environment(Box::new(env_lookup));
    let (code, out, err) = cli_with(
        ctx,
        &["acp", "agent", "--vault", &vault, "--state-dir", &state_dir],
        input,
    );
    assert_eq!(code, 0, "stdout={out} stderr={err}");
    assert!(
        err.contains("asking openai (from-legacy-ini)"),
        "legacy Brulion.ini should win when configured, got: {err}"
    );

    // 4. Remote control help/hint points to `Settings → System` (not `Settings → Application`).
    let app_state = find_command("app.state").expect("app.state");
    assert!(
        app_state.def.help.contains("Settings → System"),
        "app.state help should point to Settings → System: {}",
        app_state.def.help
    );
    assert!(
        !app_state.def.help.contains("Settings → Application"),
        "app.state help still mentions obsolete Settings → Application: {}",
        app_state.def.help
    );
}
