//! This computer in its tailnet — the port of the C++ core module `tailscale`
//! (`src/core/tailscale`): Tailscale, or headscale behind the Tailscale client, as
//! `brulion-cli acp serve --tailscale` and the app's "Share agents with the phone" see it
//! (docs/CLI.md "AI agents for other devices" → "In a tailnet"): what tailscaled says of this
//! computer (GET /localapi/v0/status: its MagicDNS name, its addresses, its user) and of the other
//! end of a connection (GET /localapi/v0/whois?addr=<ip:port>: that device's user and tags) — the
//! client in [`local_api`] —, and the pure decisions on them:
//!
//! * which identity a pairing request may be judged by ([`plan_trust`]): tailscaled's whois for a
//!   connection from a tailnet address, or from loopback (Tailscale Serve proxies from 127.0.0.1,
//!   and tailscaled knows whom it proxied); Serve's `Tailscale-User-Login` header only for a
//!   connection from loopback to a server that listens on loopback alone and was told it sits
//!   behind Serve — any other peer could have written the header itself;
//! * whether that identity may pair without a code ([`judge`]): a device of one of the allowed
//!   users (by default the computer's own login), never a tagged device (it belongs to no person),
//!   never the computer itself (any of its local users could have made that connection).
//!
//! Pure, single-threaded; nothing here trusts a request by itself.
//!
//! # Where it matches Qt on purpose
//!
//! * Addresses are `QHostAddress`'s ([`HostAddress`], ported with its `inet_aton`-style IPv4,
//!   its IPv6 form and its IPv4-mapped rules, checked against Qt; it moved to `brulion-qt`, which
//!   `brulion-qurl` shares, and is re-exported here).
//! * tailscaled's JSON is read by `brulion-qtjson`, as `QJsonDocument` reads it; a parse error's
//!   text is Qt's ("not JSON: illegal value").
//! * Names are lowered character by character (`QString::toLower()`: Σ is σ, never ς); logins
//!   compare by simple case folding (`Qt::CaseInsensitive`: ſ is s, µ is μ, İ only itself).
//! * A user id given as a string is read by `QString::toLongLong()`'s rules (ASCII white space,
//!   a sign; anything else 0); `left(100)`/`left(40)` count UTF-16 units (a surrogate pair the cut
//!   would split is left out — Qt keeps half of it). These are `brulion-qt`'s and
//!   `brulion-util`'s, shared with the other ports.
//!
//! The LocalAPI client's I/O is lent (R7): [`local_api::LocalSocket`] and
//! [`local_api::Spawner`] — no socket and no process inside the crate.

#![forbid(unsafe_code)]

pub mod local_api;
mod qt;

/// `QHostAddress` (`brulion-qt`'s).
pub use brulion_qt::host_address;
pub use brulion_qt::{HostAddress, Protocol};

use brulion_qtjson::{Object, Value};

/// The tailnet's other devices a status lists at most.
const MAX_PEERS: usize = 256;

/// The login tailscaled gives every tagged device: no person.
pub const TAGGED_LOGIN: &str = "tagged-devices";
/// The header Tailscale Serve sets to the login of the user whose device made the request.
pub const SERVE_LOGIN_HEADER: &str = "Tailscale-User-Login";

/// Another device of the tailnet (the status's Peer).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Peer {
    /// "laptop.tail1ea20e.ts.net" (lower case, no trailing dot).
    pub dns_name: String,
    /// "Laptop Łucji".
    pub host_name: String,
    /// "linux", "android", "windows" …
    pub os: String,
    pub online: bool,
    /// Its user's (the same as Self's: the user's own device).
    pub user_id: i64,
}

/// This computer in its tailnet (GET /localapi/v0/status, `tailscale status --json`).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Status {
    /// "Running", "Stopped", "NeedsLogin", "Starting" …
    pub backend_state: String,
    /// "nixos.tail1ea20e.ts.net" (no trailing dot; "" without MagicDNS).
    pub dns_name: String,
    /// "nixos".
    pub host_name: String,
    /// Its tailnet addresses, IPv4 first.
    pub addresses: Vec<HostAddress>,
    pub user_id: i64,
    /// Its user's login ("janusz-bit@github"; "" unknown).
    pub login: String,
    /// "Janusz Janusz".
    pub display_name: String,
    /// CurrentTailnet.Name ("janusz-bit.github").
    pub tailnet: String,
    /// The other devices with a DNS name, in the order of their keys (256 at most).
    pub peers: Vec<Peer>,
}

impl Status {
    pub fn running(&self) -> bool {
        self.backend_state == "Running"
    }

    /// Its IPv4 tailnet address (`None` without one).
    pub fn ipv4(&self) -> Option<&HostAddress> {
        self.addresses
            .iter()
            .find(|a| a.protocol() == Protocol::IPv4)
    }
}

/// Who is at the other end of a connection (GET /localapi/v0/whois).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Identity {
    /// UserProfile.LoginName ("tagged-devices" for a tagged node).
    pub login: String,
    /// UserProfile.DisplayName.
    pub display_name: String,
    /// The device's name ("pixel-9-pro-1": Node.ComputedName, else its DNS name's first label).
    pub node: String,
    /// "pixel-9-pro-1.tail1ea20e.ts.net" (no trailing dot).
    pub node_dns_name: String,
    /// Node.Tags ("tag:server"); a tagged device belongs to no user.
    pub tags: Vec<String>,
    pub user_id: i64,
}

fn without_trailing_dot(name: &str) -> &str {
    name.trim_end_matches('.')
}

/// A user id: tailscaled writes numbers; a string is taken too.
fn id_of(v: &Value) -> i64 {
    match v.as_str() {
        Some(text) => brulion_qt::string_to_i64(text).unwrap_or(0),
        None => v.to_integer(),
    }
}

/// `QJsonValue::toObject()`: the object, or an empty one.
fn object_of(v: &Value) -> Object {
    v.as_object().cloned().unwrap_or_default()
}

fn document_object(json: &[u8]) -> Result<Object, String> {
    match brulion_qtjson::parse(json) {
        Ok(Value::Object(o)) => Ok(o),
        Ok(_) => Err("not a JSON object".to_owned()),
        Err(e) => Err(format!("not JSON: {}", e.error_string())),
    }
}

/// An address as tailscaled writes it: "100.98.93.11", "100.98.93.11/32" (a node's Addresses).
fn address_of(text: &str) -> HostAddress {
    HostAddress::parse(text.split('/').next().unwrap_or_default())
}

/// `address` as IPv4 when it is one in IPv6's clothes (and `::` as 0.0.0.0).
fn plain(address: &HostAddress) -> HostAddress {
    match address.to_ipv4_address() {
        Some(v4) => HostAddress::from_ipv4(v4),
        None => address.clone(),
    }
}

/// The status JSON; the error when it is none (no object, no Self).
pub fn parse_status(json: &[u8]) -> Result<Status, String> {
    let o = document_object(json)?;
    let self_ = object_of(o.value("Self"));
    if self_.is_empty() {
        return Err("no Self in tailscaled's status".to_owned());
    }
    let mut s = Status {
        backend_state: o.value("BackendState").to_qstring(),
        dns_name: brulion_util::unicode::to_lower(without_trailing_dot(
            &self_.value("DNSName").to_qstring(),
        )),
        host_name: self_.value("HostName").to_qstring(),
        ..Status::default()
    };
    let mut v6 = Vec::new();
    if let Some(ips) = self_.value("TailscaleIPs").as_array() {
        for v in ips {
            let a = address_of(&v.to_qstring());
            match a.protocol() {
                Protocol::Unknown => {}
                Protocol::IPv4 => s.addresses.push(a),
                Protocol::IPv6 => v6.push(a),
            }
        }
    }
    s.addresses.extend(v6);
    s.user_id = id_of(self_.value("UserID"));
    let users = object_of(o.value("User"));
    let user = object_of(users.value(&s.user_id.to_string()));
    s.login = user.value("LoginName").to_qstring();
    s.display_name = user.value("DisplayName").to_qstring();
    s.tailnet = o.value("CurrentTailnet").get("Name").to_qstring();
    if let Some(peers) = o.value("Peer").as_object() {
        for (_, value) in peers.iter() {
            if s.peers.len() >= MAX_PEERS {
                break;
            }
            let p = object_of(value);
            let dns_name = brulion_util::unicode::to_lower(without_trailing_dot(
                &p.value("DNSName").to_qstring(),
            ));
            if dns_name.is_empty() {
                continue;
            }
            s.peers.push(Peer {
                dns_name,
                host_name: brulion_qt::left(&p.value("HostName").to_qstring(), 100).to_owned(),
                os: brulion_qt::left(&p.value("OS").to_qstring(), 40).to_owned(),
                online: p.value("Online").to_bool(),
                user_id: id_of(p.value("UserID")),
            });
        }
    }
    Ok(s)
}

/// The whois JSON; the error when it is none.
pub fn parse_whois(json: &[u8]) -> Result<Identity, String> {
    let o = document_object(json)?;
    let node = object_of(o.value("Node"));
    let profile = object_of(o.value("UserProfile"));
    if node.is_empty() || profile.is_empty() {
        return Err("no Node or UserProfile in tailscaled's whois".to_owned());
    }
    let mut id = Identity {
        login: profile.value("LoginName").to_qstring(),
        display_name: profile.value("DisplayName").to_qstring(),
        user_id: id_of(profile.value("ID")),
        node_dns_name: brulion_util::unicode::to_lower(without_trailing_dot(
            &node.value("Name").to_qstring(),
        )),
        node: node.value("ComputedName").to_qstring(),
        ..Identity::default()
    };
    if id.node.is_empty() {
        id.node = qt::first_section(&id.node_dns_name, '.').to_owned();
    }
    if let Some(tags) = node.value("Tags").as_array() {
        id.tags = tags
            .iter()
            .map(Value::to_qstring)
            .filter(|t| !t.is_empty())
            .collect();
    }
    Ok(id)
}

/// An address of a tailnet: 100.64.0.0/10 (CGNAT, Tailscale's IPv4) or fd7a:115c:a1e0::/48 (its
/// IPv6), also as an IPv4-mapped IPv6 address.
pub fn is_tailnet_address(address: &HostAddress) -> bool {
    let a = plain(address);
    match a.protocol() {
        Protocol::IPv4 => a.is_in_subnet(&HostAddress::parse("100.64.0.0"), 10),
        Protocol::IPv6 => a.is_in_subnet(&HostAddress::parse("fd7a:115c:a1e0::"), 48),
        Protocol::Unknown => false,
    }
}

/// A MagicDNS name: "<device>.<tailnet>.ts.net" (letter case aside, a trailing dot allowed).
pub fn is_tailnet_name(host: &str) -> bool {
    let h = brulion_util::unicode::to_lower(without_trailing_dot(host.trim()));
    if !h.ends_with(".ts.net") {
        return false;
    }
    // "<device>.<tailnet>.ts.net": two labels before ts.net, none empty, only a host name's
    // letters.
    let labels: Vec<&str> = h.split('.').collect();
    labels.len() >= 4
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        })
}

/// A tailnet's host as a URL names it: a MagicDNS name or a tailnet address ("[fd7a:…]" too).
/// Traffic to it goes through the tailnet's WireGuard tunnel, encrypted end to end.
pub fn is_tailnet_host(host: &str) -> bool {
    let mut h = host.trim();
    if h.len() >= 2 && h.starts_with('[') && h.ends_with(']') {
        h = &h[1..h.len() - 1];
    }
    let address = HostAddress::parse(h);
    if !address.is_null() {
        return is_tailnet_address(&address);
    }
    is_tailnet_name(h)
}

/// Logins compare without letter case (they are e-mail-like: "Ala@github" is "ala@github").
pub fn same_login(a: &str, b: &str) -> bool {
    !a.is_empty() && brulion_qt::eq_ignoring_case(a, b)
}

/// What is known of a pairing request before tailscaled is asked.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PeerFacts {
    /// The connection's other end.
    pub peer: HostAddress,
    /// The server listens on 127.0.0.1 / ::1 alone.
    pub listens_on_loopback_only: bool,
    /// Told it sits behind Tailscale Serve (--tailscale-serve).
    pub behind_serve: bool,
    /// The request has a Tailscale-User-Login field …
    pub has_serve_header: bool,
    /// … with this value.
    pub serve_login: String,
}

/// How a pairing request's identity may be found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TrustPlan {
    /// Ask tailscaled who is at the peer's address and port: a tailnet address, or loopback (a
    /// connection Tailscale Serve proxied — tailscaled knows its user).
    pub ask_whois: bool,
    /// When whois knows nobody: take the Serve header's login (loopback peer, a server on
    /// loopback alone, behind Serve, the header there).
    pub serve_header: bool,
    /// The request carries a Serve header that is never taken: from another peer, or a server
    /// not behind Serve or listening beyond loopback (for the log: someone may have forged it).
    pub header_ignored: bool,
}

/// How `facts`' identity may be found.
pub fn plan_trust(facts: &PeerFacts) -> TrustPlan {
    let peer = plain(&facts.peer);
    let loopback = peer.is_loopback();
    let ask_whois = loopback || is_tailnet_address(&peer);
    let serve_header = loopback
        && facts.listens_on_loopback_only
        && facts.behind_serve
        && facts.has_serve_header
        && !facts.serve_login.trim().is_empty();
    TrustPlan {
        ask_whois,
        serve_header,
        header_ignored: facts.has_serve_header && !serve_header,
    }
}

/// The decision on a pairing without a code.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Judgement {
    pub trusted: bool,
    /// Whose device it is ("" unknown).
    pub login: String,
    /// The device's name in the tailnet ("" unknown).
    pub node: String,
    /// English, for the log and the device: why not (or how it was trusted).
    pub why: String,
}

/// `identity` may pair without a code: one of `allowed_logins` ([`same_login`]), no tags, and not
/// this computer itself (`this_node`, its MagicDNS name: a connection from this computer — to its
/// own tailnet address, or through its own Serve — is the computer's in tailscaled's eyes,
/// whichever of its users made it).
pub fn judge<S: AsRef<str>>(
    identity: &Identity,
    allowed_logins: &[S],
    this_node: &str,
) -> Judgement {
    let mut j = Judgement {
        login: identity.login.clone(),
        node: identity.node.clone(),
        ..Judgement::default()
    };
    let self_ = brulion_util::unicode::to_lower(without_trailing_dot(this_node.trim()));
    if !self_.is_empty() && identity.node_dns_name == self_ {
        j.why = "a connection from this computer itself (any of its users could have made it)"
            .to_owned();
        return j;
    }
    if !identity.tags.is_empty() {
        j.why = format!(
            "a tagged device ({}) belongs to no user",
            identity.tags.join(", ")
        );
        return j;
    }
    if identity.login.trim().is_empty() || same_login(&identity.login, TAGGED_LOGIN) {
        j.why = "a device of no known user".to_owned();
        return j;
    }
    if allowed_logins
        .iter()
        .any(|allowed| same_login(identity.login.trim(), allowed.as_ref().trim()))
    {
        j.trusted = true;
        j.why = format!("a device of {} in the tailnet", identity.login);
        return j;
    }
    j.why = format!("a device of another user ({})", identity.login);
    j
}

/// The whole decision: `whois` what tailscaled said of the peer (`None`: nothing — not asked,
/// unknown, or tailscaled not reached), `facts` the request.
pub fn decide<S: AsRef<str>>(
    facts: &PeerFacts,
    whois: Option<&Identity>,
    allowed_logins: &[S],
    this_node: &str,
) -> Judgement {
    let plan = plan_trust(facts);
    if plan.ask_whois
        && let Some(whois) = whois
    {
        return judge(whois, allowed_logins, this_node);
    }
    if plan.serve_header {
        let from_header = Identity {
            login: facts.serve_login.trim().to_owned(),
            ..Identity::default()
        };
        let mut j = judge(&from_header, allowed_logins, "");
        if j.trusted {
            j.why = format!("a device of {} through Tailscale Serve", from_header.login);
        }
        return j;
    }
    let peer = plain(&facts.peer);
    Judgement {
        why: if plan.ask_whois {
            format!("tailscaled does not know who is at {peer}")
        } else {
            format!("{peer} is no address of the tailnet")
        },
        ..Judgement::default()
    }
}
