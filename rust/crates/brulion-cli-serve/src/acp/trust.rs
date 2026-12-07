//! Tailnet pairing trust for `acp serve --tailscale` (`src/cli/acptrust.{h,cpp}`).
//!
//! Decides whether a pairing request without a pairing code may be trusted via tailscaled's
//! `whois` or (only behind `--tailscale-serve` on loopback-only listeners) the
//! `Tailscale-User-Login` header. Pure R7 design: tailscaled lookup sits behind [`WhoisLookup`],
//! with [`LocalApiWhois`] wiring [`brulion_tailscale::local_api::LocalApi`].

use std::fmt;

use brulion_qt::{HostAddress, from_utf8};
use brulion_tailscale::local_api::{LocalApi, LocalSocket, Spawner};
use brulion_tailscale::{
    Identity, PeerFacts, SERVE_LOGIN_HEADER, TAGGED_LOGIN, decide, plan_trust, same_login,
};

use crate::http::Request;

/// Verdict on whether a pairing request without a code is trusted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PairTrust {
    pub trusted: bool,
    pub login: String,
    pub node: String,
    pub why: String,
}

/// Configuration options for [`TailnetTrust`] (`TailnetTrustOptions` in `src/cli/acptrust.h`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TailnetTrustOptions {
    /// Additional tailnet logins allowed to pair without a code (`--tailnet-user`).
    pub users: Vec<String>,
    /// True when running behind Tailscale Serve (`--tailscale-serve`).
    pub behind_serve: bool,
    /// True when the server listens on loopback addresses (`127.0.0.1`, `::1`) alone.
    pub loopback_only: bool,
    /// This computer's MagicDNS name; connections from this computer itself never pair without a
    /// code.
    pub this_node: String,
}

/// Narrow R7 seam for querying tailscaled's `whois` for a connected peer.
pub trait WhoisLookup {
    fn whois(&mut self, peer: &HostAddress, peer_port: u16) -> Result<Option<Identity>, String>;
}

/// [`WhoisLookup`] that always reports unknown (when no tailscaled client is attached).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoWhois;

impl WhoisLookup for NoWhois {
    fn whois(&mut self, _peer: &HostAddress, _peer_port: u16) -> Result<Option<Identity>, String> {
        Ok(None)
    }
}

/// Production [`WhoisLookup`] backed by [`brulion_tailscale::local_api::LocalApi`].
pub struct LocalApiWhois<S: LocalSocket, P: Spawner> {
    api: LocalApi,
    socket: S,
    spawner: P,
}

impl<S: LocalSocket, P: Spawner> fmt::Debug for LocalApiWhois<S, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalApiWhois")
            .field("api", &self.api)
            .finish_non_exhaustive()
    }
}

impl<S: LocalSocket, P: Spawner> LocalApiWhois<S, P> {
    pub fn new(api: LocalApi, socket: S, spawner: P) -> Self {
        Self {
            api,
            socket,
            spawner,
        }
    }

    pub fn api(&self) -> &LocalApi {
        &self.api
    }
}

impl<S: LocalSocket, P: Spawner> WhoisLookup for LocalApiWhois<S, P> {
    fn whois(&mut self, peer: &HostAddress, peer_port: u16) -> Result<Option<Identity>, String> {
        self.api
            .whois(&mut self.socket, &mut self.spawner, peer, peer_port)
    }
}

/// Tailnet pairing trust evaluator (`TailnetTrust` in `src/cli/acptrust.{h,cpp}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailnetTrust {
    options: TailnetTrustOptions,
    allowed: Vec<String>,
}

impl TailnetTrust {
    /// Creates a [`TailnetTrust`] evaluator for `owner` (this computer's own tailnet login;
    /// empty if unknown) plus `options.users`.
    pub fn new(owner: &str, options: TailnetTrustOptions) -> Self {
        let mut allowed: Vec<String> = Vec::new();
        let mut add = |login: &str| {
            let trimmed = login.trim();
            if trimmed.is_empty()
                || same_login(trimmed, TAGGED_LOGIN)
                || allowed.iter().any(|existing| same_login(existing, trimmed))
            {
                return;
            }
            allowed.push(trimmed.to_owned());
        };
        add(owner);
        for user in &options.users {
            add(user);
        }
        Self { options, allowed }
    }

    /// Logins whose devices may pair without a code (owner first).
    pub fn allowed_logins(&self) -> &[String] {
        &self.allowed
    }

    pub fn options(&self) -> &TailnetTrustOptions {
        &self.options
    }

    /// Judges a pairing request carrying no code, consulting `whois` only when [`plan_trust`]
    /// requires it.
    pub fn check(&self, request: &Request, whois: Option<&mut dyn WhoisLookup>) -> PairTrust {
        let has_serve_header = request.headers.has(SERVE_LOGIN_HEADER);
        let serve_login = if request.headers.count(SERVE_LOGIN_HEADER) == 1 {
            from_utf8(request.headers.value_bytes(SERVE_LOGIN_HEADER))
                .trim()
                .to_owned()
        } else {
            String::new()
        };
        let facts = PeerFacts {
            peer: request.peer.clone(),
            listens_on_loopback_only: self.options.loopback_only,
            behind_serve: self.options.behind_serve,
            has_serve_header,
            serve_login,
        };
        let plan = plan_trust(&facts);

        let (identity, error) = if !plan.ask_whois {
            (None, String::new())
        } else if let Some(lookup) = whois {
            match lookup.whois(&request.peer, request.peer_port) {
                Ok(id) => (id, String::new()),
                Err(err) => (None, err),
            }
        } else {
            (None, String::new())
        };

        let judgement = decide(
            &facts,
            identity.as_ref(),
            &self.allowed,
            &self.options.this_node,
        );
        let mut verdict = PairTrust {
            trusted: judgement.trusted,
            login: judgement.login,
            node: judgement.node,
            why: judgement.why,
        };
        if !verdict.trusted && !error.is_empty() {
            verdict.why.push_str(&format!(" ({error})"));
        }
        if plan.header_ignored {
            verdict.why.push_str(
                "; its Tailscale-User-Login header was ignored (taken only from Tailscale Serve)",
            );
        }
        verdict
    }
}
