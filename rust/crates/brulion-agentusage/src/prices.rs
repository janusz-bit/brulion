//! `prices.cpp` and the price part of `usage.h`: the API prices the usage history estimates costs
//! with. One table, dated by [`PRICES_AS_OF`]: update both together.
//!
//! Sources (checked 2026-11-24):
//! * Anthropic — the Claude API's pricing (platform.claude.com, the models overview): input and
//!   output per model; prompt cache writes 1.25× the input price for five minutes, 2× for an
//!   hour; cache reads 0.1× the input price except where a model has its own (Fable 5.2 and 5.1,
//!   Opus 5.5, Sonnet 5.5, Fable 5); fast mode 2× (Opus 5.5, Opus 5, Opus 4.8, Fable 5.2).
//!   Sonnet 4 and 4.5 above 200 K prompt tokens (the 1M context beta) 2× input and 1.5× output;
//!   Haiku 5.5 above 100 K 5×.
//! * OpenAI — developers.openai.com/api/docs/pricing, the Standard tier (input, cached input,
//!   output) and Fast mode (formerly priority processing: its factor over Standard); above 272 K
//!   prompt tokens the long-context rates. Codex models no longer on the page keep the prices
//!   they had there (gpt-5-codex, gpt-5.1-codex*, gpt-5.2-codex, codex-mini-latest).
//! * Aliases: a name the provider's backend resolves itself, priced as the model its own program
//!   sends for an API key — the same work on the API. Codex's automatic approval review
//!   ("guardian"): "codex-auto-review" with a ChatGPT sign-in, gpt-5.6-luna with an API key.

use brulion_util::unicode::to_lower;

use crate::usage::{FAST, LONG_CONTEXT, Tokens};

/// USD per million tokens.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    pub cache_read: f64,
}

/// A model's API price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub rates: Rates,
    /// Prompt tokens above which `long_rates` apply (0: no such tier).
    pub long_above: i64,
    pub long_rates: Rates,
    /// Fast mode / priority processing: the rates times this.
    pub fast_factor: f64,
}

/// The day the price table was last checked (the providers' pricing pages): an estimate as of it.
pub const PRICES_AS_OF: &str = "2026-11-24";

const NONE: Rates = Rates {
    input: 0.0,
    output: 0.0,
    cache_write_5m: 0.0,
    cache_write_1h: 0.0,
    cache_read: 0.0,
};

/// Anthropic: cache writes from the input price, the cache read given.
const fn claude(input: f64, output: f64, cache_read: f64) -> Rates {
    Rates {
        input,
        output,
        cache_write_5m: input * 1.25,
        cache_write_1h: input * 2.0,
        cache_read,
    }
}

/// OpenAI: no cache writes; a model without a cached price reads at the input price.
const fn openai(input: f64, cached: f64, output: f64) -> Rates {
    Rates {
        input,
        output,
        cache_write_5m: 0.0,
        cache_write_1h: 0.0,
        cache_read: cached,
    }
}

const fn plain(rates: Rates, fast: f64) -> Price {
    Price {
        rates,
        long_above: 0,
        long_rates: NONE,
        fast_factor: fast,
    }
}

const fn tiered(rates: Rates, above: i64, long_rates: Rates, fast: f64) -> Price {
    Price {
        rates,
        long_above: above,
        long_rates,
        fast_factor: fast,
    }
}

const OPENAI_LONG: i64 = 272_000;

static TABLE: &[(&str, Price)] = &[
    // ---- Anthropic (USD per million tokens: input, output, cache read)
    ("claude-fable-5-2", plain(claude(8.0, 40.0, 0.20), 2.0)),
    ("claude-mythos-5-2", plain(claude(8.0, 40.0, 0.20), 2.0)),
    ("claude-fable-5-1", plain(claude(10.0, 50.0, 0.25), 1.0)),
    ("claude-mythos-5-1", plain(claude(10.0, 50.0, 0.25), 1.0)),
    ("claude-fable-5", plain(claude(10.0, 50.0, 1.00), 1.0)),
    ("claude-mythos-5", plain(claude(10.0, 50.0, 1.00), 1.0)),
    ("claude-opus-5-5", plain(claude(4.0, 20.0, 0.20), 2.0)),
    ("claude-opus-5", plain(claude(5.0, 25.0, 0.50), 2.0)),
    ("claude-opus-4-8", plain(claude(5.0, 25.0, 0.50), 2.0)),
    ("claude-opus-4-7", plain(claude(5.0, 25.0, 0.50), 1.0)),
    ("claude-opus-4-6", plain(claude(5.0, 25.0, 0.50), 1.0)),
    ("claude-opus-4-5", plain(claude(5.0, 25.0, 0.50), 1.0)),
    ("claude-opus-4-1", plain(claude(15.0, 75.0, 1.50), 1.0)),
    ("claude-opus-4", plain(claude(15.0, 75.0, 1.50), 1.0)),
    ("claude-3-opus", plain(claude(15.0, 75.0, 1.50), 1.0)),
    ("claude-sonnet-5-5", plain(claude(2.0, 10.0, 0.10), 1.0)),
    ("claude-sonnet-5", plain(claude(2.0, 10.0, 0.20), 1.0)),
    ("claude-sonnet-4-6", plain(claude(3.0, 15.0, 0.30), 1.0)),
    (
        "claude-sonnet-4-5",
        tiered(
            claude(3.0, 15.0, 0.30),
            200_000,
            claude(6.0, 22.5, 0.60),
            1.0,
        ),
    ),
    (
        "claude-sonnet-4",
        tiered(
            claude(3.0, 15.0, 0.30),
            200_000,
            claude(6.0, 22.5, 0.60),
            1.0,
        ),
    ),
    ("claude-3-7-sonnet", plain(claude(3.0, 15.0, 0.30), 1.0)),
    ("claude-3-5-sonnet", plain(claude(3.0, 15.0, 0.30), 1.0)),
    (
        "claude-haiku-5-5",
        tiered(
            claude(0.10, 0.50, 0.01),
            100_000,
            claude(0.50, 2.50, 0.05),
            1.0,
        ),
    ),
    ("claude-haiku-4-5", plain(claude(1.0, 5.0, 0.10), 1.0)),
    ("claude-3-5-haiku", plain(claude(0.80, 4.0, 0.08), 1.0)),
    ("claude-3-haiku", plain(claude(0.25, 1.25, 0.03), 1.0)),
    // Claude Code's own messages (an error, a cancelled turn): no request was made.
    ("<synthetic>", plain(NONE, 1.0)),
    // ---- OpenAI (USD per million tokens: input, cached input, output)
    (
        "gpt-6.2-astra",
        tiered(
            openai(8.0, 0.40, 40.0),
            OPENAI_LONG,
            openai(16.0, 0.80, 60.0),
            2.0,
        ),
    ),
    (
        "gpt-6.2-sol",
        tiered(
            openai(2.0, 0.10, 10.0),
            OPENAI_LONG,
            openai(4.0, 0.20, 15.0),
            2.0,
        ),
    ),
    (
        "gpt-6.1-sol",
        tiered(
            openai(2.0, 0.10, 10.0),
            OPENAI_LONG,
            openai(4.0, 0.20, 15.0),
            2.0,
        ),
    ),
    (
        "gpt-6.1-terra",
        tiered(
            openai(1.0, 0.05, 5.0),
            OPENAI_LONG,
            openai(2.0, 0.10, 7.5),
            2.0,
        ),
    ),
    (
        "gpt-6-astra",
        tiered(
            openai(10.0, 1.0, 50.0),
            OPENAI_LONG,
            openai(20.0, 2.0, 75.0),
            2.0,
        ),
    ),
    (
        "gpt-6-sol",
        tiered(
            openai(2.0, 0.20, 10.0),
            OPENAI_LONG,
            openai(4.0, 0.40, 15.0),
            2.0,
        ),
    ),
    (
        "gpt-6-luna",
        tiered(
            openai(0.10, 0.01, 0.50),
            OPENAI_LONG,
            openai(0.20, 0.02, 0.75),
            2.0,
        ),
    ),
    (
        "gpt-5.6-sol",
        tiered(
            openai(4.0, 0.40, 20.0),
            OPENAI_LONG,
            openai(8.0, 0.80, 30.0),
            2.0,
        ),
    ),
    (
        "gpt-5.6-terra",
        tiered(
            openai(2.0, 0.20, 12.0),
            OPENAI_LONG,
            openai(4.0, 0.40, 18.0),
            2.0,
        ),
    ),
    (
        "gpt-5.6-luna",
        tiered(
            openai(0.20, 0.02, 1.20),
            OPENAI_LONG,
            openai(0.40, 0.04, 1.80),
            2.0,
        ),
    ),
    (
        "gpt-5.5",
        tiered(
            openai(5.0, 0.50, 30.0),
            OPENAI_LONG,
            openai(10.0, 1.0, 45.0),
            2.5,
        ),
    ),
    (
        "gpt-5.5-pro",
        tiered(
            openai(30.0, 30.0, 180.0),
            OPENAI_LONG,
            openai(60.0, 60.0, 270.0),
            1.0,
        ),
    ),
    (
        "gpt-5.4",
        tiered(
            openai(2.50, 0.25, 15.0),
            OPENAI_LONG,
            openai(5.0, 0.50, 22.5),
            2.0,
        ),
    ),
    (
        "gpt-5.4-pro",
        tiered(
            openai(30.0, 30.0, 180.0),
            OPENAI_LONG,
            openai(60.0, 60.0, 270.0),
            1.0,
        ),
    ),
    ("gpt-5.4-mini", plain(openai(0.75, 0.075, 4.50), 2.0)),
    ("gpt-5.4-nano", plain(openai(0.20, 0.02, 1.25), 1.0)),
    ("gpt-5.3-codex", plain(openai(1.75, 0.175, 14.0), 2.0)),
    ("gpt-5.2", plain(openai(1.75, 0.175, 14.0), 2.0)),
    ("gpt-5.2-codex", plain(openai(1.75, 0.175, 14.0), 2.0)),
    ("gpt-5.2-pro", plain(openai(21.0, 21.0, 168.0), 1.0)),
    ("gpt-5.1", plain(openai(1.25, 0.125, 10.0), 2.0)),
    ("gpt-5.1-codex", plain(openai(1.25, 0.125, 10.0), 2.0)),
    ("gpt-5.1-codex-max", plain(openai(1.25, 0.125, 10.0), 2.0)),
    ("gpt-5.1-codex-mini", plain(openai(0.25, 0.025, 2.0), 1.0)),
    ("gpt-5", plain(openai(1.25, 0.125, 10.0), 2.0)),
    ("gpt-5-codex", plain(openai(1.25, 0.125, 10.0), 2.0)),
    ("gpt-5-mini", plain(openai(0.25, 0.025, 2.0), 1.8)),
    ("gpt-5-nano", plain(openai(0.05, 0.005, 0.40), 1.0)),
    ("gpt-5-pro", plain(openai(15.0, 15.0, 120.0), 1.0)),
    ("codex-mini-latest", plain(openai(1.50, 0.375, 6.0), 1.0)),
];

/// A name the provider's backend resolves itself, and the model of [`TABLE`] it is priced as.
static ALIASES: &[(&str, &str)] = &[("codex-auto-review", "gpt-5.6-luna")];

fn table_price(id: &str) -> Option<Price> {
    TABLE.iter().find(|(name, _)| *name == id).map(|(_, p)| *p)
}

/// Whether `s` (starting with "-") is one of the suffixes the table's names do not carry:
/// "-v1", "-v1:0", "-latest", "-20251101", "-2025-08-07" — the C++'s regex
/// `(-v\d+(:\d+)?|-latest|-\d{8}|-\d{4}-\d{2}-\d{2})$`.
fn is_suffix(s: &str) -> bool {
    let digits = |t: &[u8]| !t.is_empty() && t.iter().all(u8::is_ascii_digit);
    if let Some(rest) = s.strip_prefix("-v") {
        let n = rest.bytes().take_while(u8::is_ascii_digit).count();
        let tail = &rest[n..];
        if n > 0
            && (tail.is_empty() || tail.strip_prefix(':').is_some_and(|t| digits(t.as_bytes())))
        {
            return true;
        }
    }
    if s == "-latest" {
        return true;
    }
    let b = s.as_bytes();
    if b.len() == 9 && digits(&b[1..]) {
        return true;
    }
    b.len() == 11
        && b[5] == b'-'
        && b[8] == b'-'
        && digits(&b[1..5])
        && digits(&b[6..8])
        && digits(&b[9..11])
}

/// A model's name as the table knows it: lower case, without a provider prefix ("anthropic.",
/// "us.anthropic.", "openai/"), a date ("-20251101", "@20251101", "-2025-08-07") or a context
/// suffix ("[1m]").
pub fn normalized_model(model: &str) -> String {
    let mut m = to_lower(model.trim());
    // "claude-sonnet-4-5[1m]": Claude Code's choice of the long context.
    if let Some(bracket) = m.find('[').filter(|&at| at > 0) {
        m.truncate(bracket);
    }
    // "openai/gpt-5", "us.anthropic.claude-opus-4-1-20250805-v1:0" (Bedrock),
    // "claude-opus-4-5@20251101" (Vertex).
    if let Some(slash) = m.rfind('/') {
        m = m[slash + 1..].to_owned();
    }
    if let Some(vendor) = m.find("anthropic.") {
        m = m[vendor + "anthropic.".len()..].to_owned();
    }
    if let Some(at) = m.find('@').filter(|&at| at > 0) {
        m.truncate(at);
    }
    for _ in 0..3 {
        let start = m
            .char_indices()
            .filter(|&(_, c)| c == '-')
            .map(|(at, _)| at)
            .find(|&at| is_suffix(&m[at..]));
        match start {
            Some(at) if at != 0 && m != "codex-mini-latest" => m.truncate(at),
            _ => break,
        }
    }
    m
}

/// The API price of `model` (`None`: not known). `<synthetic>` (Claude Code's own messages) costs
/// nothing.
pub fn price_of(model: &str) -> Option<Price> {
    let id = normalized_model(model);
    if id.is_empty() {
        return None;
    }
    if let Some(price) = table_price(&id) {
        return Some(price);
    }
    // (An alias of a model the table does not have stays without a price, never at zero.)
    ALIASES
        .iter()
        .find(|(alias, _)| *alias == id)
        .and_then(|(_, priced_as)| table_price(priced_as))
}

/// What `tokens` cost at `price`, priced as `flags` say (`FAST`, `LONG_CONTEXT`; `LOGGED_COST` is
/// the caller's).
pub fn cost_of(tokens: &Tokens, price: &Price, flags: u8) -> f64 {
    let r = if flags & LONG_CONTEXT != 0 && price.long_above > 0 {
        &price.long_rates
    } else {
        &price.rates
    };
    let factor = if flags & FAST != 0 {
        price.fast_factor
    } else {
        1.0
    };
    let micro = tokens.input as f64 * r.input
        + tokens.output as f64 * r.output
        + tokens.cache_write_5m as f64 * r.cache_write_5m
        + tokens.cache_write_1h as f64 * r.cache_write_1h
        + tokens.cache_read as f64 * r.cache_read;
    factor * micro / 1e6
}

/// The prompt's size in tokens that decides the long-context tier (every input token, cached or
/// not).
pub fn prompt_tokens(tokens: &Tokens) -> i64 {
    tokens.input + tokens.cache_write_5m + tokens.cache_write_1h + tokens.cache_read
}
