//! A computer's AI agents offered to the notebook's other devices (`hostoffer.h`, docs/CLI.md "AI
//! agents for other devices" → "A phone finds the computer"): the desktop app that shares its
//! agents writes where it can be reached into the notebook's synced settings —
//!
//! ```text
//! .brulion/config.json: "agentHosts": [{"url": "http://nixos.tail1ea20e.ts.net:8790",
//!                                       "host": "nixos", "agents": [{"id": "claude", "name": "Claude Code"}]}]
//! ```
//!
//! — so a phone with the same notebook lists those agents with nothing to type. Only an address
//! and names: no token, no code, no command. Offered only for an address of a tailnet
//! (`brulion_tailscale::is_tailnet_host`); a phone never pairs with one by itself, and shows its
//! address. Pure functions over the config's JSON object (unknown keys kept).

use brulion_qt::simplified;
use brulion_qtjson::{Object, Value};
use brulion_qurl::Url;
use brulion_tailscale::is_tailnet_host;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_space, to_lower};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::json::{array, obj, string};
use crate::remote::{RemoteAgent, normalize_remote_base};
use crate::text::left;

/// A computer that offers its agents in the notebook.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostOffer {
    /// Its address as [`normalize_remote_base`] makes it.
    pub url: String,
    /// The computer's name ("nixos").
    pub host: String,
    /// {id, name}; never a command.
    pub agents: Vec<RemoteAgent>,
}

/// The key of config.json.
pub const HOST_OFFERS_KEY: &str = "agentHosts";
/// The most computers, and agents of one, read from a notebook.
pub const MAX_HOST_OFFERS: usize = 8;
pub const MAX_OFFERED_AGENTS: usize = 16;

/// `QChar::isPrint`: none of the "other" categories (control, format, surrogate, private use,
/// unassigned).
fn is_print(c: char) -> bool {
    !matches!(
        c.general_category(),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::Surrogate
            | GeneralCategory::PrivateUse
            | GeneralCategory::Unassigned
    )
}

/// A name as it may be shown: one line, no control characters, 80 at most.
fn shown_name(given: &str) -> String {
    let kept: String = given
        .chars()
        .filter(|&c| is_print(c) || is_space(c))
        .collect();
    left(&simplified(&kept), 80).to_owned()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && utf16_len(id) <= 40
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn host_of(url: &str) -> String {
    to_lower(&Url::new(url).host())
}

fn offer_of(o: &Object) -> Option<HostOffer> {
    let typed = string(o, "url");
    // (Written by an app: with its scheme. One without is no address of ours.)
    if !typed.contains("://") {
        return None;
    }
    let base = normalize_remote_base(&typed);
    if !base.is_valid() || !is_tailnet_host(&base.host()) {
        return None;
    }
    let mut offer = HostOffer {
        url: base.to_display_string(),
        host: shown_name(&string(o, "host")),
        agents: Vec::new(),
    };
    if offer.host.is_empty() {
        offer.host = base.host().split('.').next().unwrap_or_default().to_owned();
    }
    for v in array(o, "agents") {
        let a = v.to_object();
        let id = string(&a, "id");
        if !valid_id(&id) || offer.agents.iter().any(|r| r.id == id) {
            continue;
        }
        let mut name = shown_name(&string(&a, "name"));
        if name.is_empty() {
            name = id.clone();
        }
        offer.agents.push(RemoteAgent {
            id,
            name,
            command: String::new(),
        });
        if offer.agents.len() >= MAX_OFFERED_AGENTS {
            break;
        }
    }
    if offer.agents.is_empty() {
        return None;
    }
    Some(offer)
}

fn to_json(offer: &HostOffer) -> Value {
    let agents: Vec<Value> = offer
        .agents
        .iter()
        .map(|a| {
            Value::Object(obj([
                ("id", a.id.as_str().into()),
                ("name", a.name.as_str().into()),
            ]))
        })
        .collect();
    Value::Object(obj([
        ("url", offer.url.as_str().into()),
        ("host", offer.host.as_str().into()),
        ("agents", Value::Array(agents)),
    ]))
}

/// Two addresses name one computer: the same host, letter case aside (any port or scheme: it
/// moved).
pub fn same_host(a: &str, b: &str) -> bool {
    let ha = host_of(a);
    !ha.is_empty() && ha == host_of(b)
}

/// The offers of a config.json object, the valid ones only: an http(s) address of a tailnet host
/// (no user info, query or fragment), a name, agents with an id of letters, digits, "-" and "_" (a
/// name each, one line, at most 80 characters); a computer named twice once.
pub fn host_offers(config: &Object) -> Vec<HostOffer> {
    let mut out: Vec<HostOffer> = Vec::new();
    for v in array(config, HOST_OFFERS_KEY) {
        let Some(offer) = offer_of(&v.to_object()) else {
            continue;
        };
        if out.iter().any(|o| same_host(&o.url, &offer.url)) {
            continue;
        }
        out.push(offer);
        if out.len() >= MAX_HOST_OFFERS {
            break;
        }
    }
    out
}

/// `config` with `offer` in the place of the one of the same computer ([`same_host`]), else first.
pub fn with_host_offer(config: &Object, offer: &HostOffer) -> Object {
    let mut list = vec![to_json(offer)];
    for v in array(config, HOST_OFFERS_KEY) {
        if !same_host(&string(&v.to_object(), "url"), &offer.url) {
            list.push(v.clone());
        }
    }
    let mut out = config.clone();
    out.insert(HOST_OFFERS_KEY, Value::Array(list));
    out
}

/// `config` without the offers of the computer at `url` ([`same_host`]); the key gone with the
/// last.
pub fn without_host_offer(config: &Object, url: &str) -> Object {
    let list: Vec<Value> = array(config, HOST_OFFERS_KEY)
        .iter()
        .filter(|v| !same_host(&string(&v.to_object(), "url"), url))
        .cloned()
        .collect();
    let mut out = config.clone();
    if list.is_empty() {
        out.remove(HOST_OFFERS_KEY);
    } else {
        out.insert(HOST_OFFERS_KEY, Value::Array(list));
    }
    out
}
