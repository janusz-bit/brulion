//! brulion:// automation (`src/core/automation`): what a link, a launcher, Tasker or a script
//! asks of a notebook, how much it may do without asking, and doing it (docs/UI.md "Automation",
//! docs/ANDROID.md, docs/CLI.md "uri"): the port of the C++ module as a pure crate (docs/RUST.md
//! "Before the bridge"). GUI-free; never reads the clock — callers pass `now`.
//!
//! | Module | C++ | What |
//! |---|---|---|
//! | [`uri`] | `uri.h` | [`parse_uri`] → [`ParsedUri`]`{`[`Request`]`{action, params, vault, key, source, id, x-success/x-error/x-cancel}, error}`; [`build_uri`]; [`is_automation_uri`]; [`redacted_uri`] (the key masked for logs); [`with_query`] (callback addresses); the limits ([`MAX_URI_LENGTH`], [`MAX_VALUE_LENGTH`], [`MAX_PARAMETERS`]) |
//! | [`policy`] | `policy.h` | [`access_of`] → Open / Write / Run; [`decide`] (access, policy ask / key / off, key state, can ask) → Allow / Confirm / Refuse; [`may_call_back`]; [`generate_key`], [`key_matches`] (constant time); [`KeyStore`] (`secrets/automation-keys.json`, a key per notebook and device) |
//! | [`edits`] | `edits.h` | [`insert_block`]`(content, `[`InsertSpec`]`)` → content and line (pure, untouched bytes kept); [`build_task`] → `"- [ ] … ⏰ …"`; [`day_of`] |
//! | [`plan`] | `plan.h` | `plan()``(request, vault, index, context)` → [`Plan`] (route, write or run, or an error code); [`planned`] (the text a write leaves: previews); [`execute`] (through a [`Writer`]) → [`Outcome`] (`to_json`, `callback_params`); [`NotebookWriter`] (a headless notebook); [`match_notebook`] |
//! | [`chatlink`] | `chatlink.h` | prompt links: [`clean_prompt`] (the characters nobody sees taken out, [`MAX_PROMPT_LENGTH`]), [`chat_link_uri`] |
//!
//! # What differs from the C++ (each pinned by a test)
//!
//! * Text is UTF-8 and positions bytes (R5); the limits of the address (`MAX_URI_LENGTH`, a
//!   value's, a prompt's) and `left()` cuts still count UTF-16 units, as the C++ does.
//! * A line that the C++ gives as `-1` is `None` ([`Inserted::line`], [`Outcome::line`]); an
//!   invalid `DateSpec` is `None` ([`Plan::reminder`], [`BuiltTask::reminder`]); a day that may
//!   be invalid is a valid `jiff` date or `None`.
//! * `Context::now` is a [`brulion_dates::Now`] (wall-clock date-time and zone), not a
//!   `QDateTime`; the first day of the week is the notebook's `Weekday`.
//! * [`planned`] returns a `Result` (the text and its line, or the error code) instead of out
//!   parameters.
//! * `plan()` takes `&mut Vault` and `&VaultIndex`: a [`brulion_notebook::Notebook`]
//!   gives both through `vault_and_index()` (added for this crate: the borrow of `vault()` and
//!   `index()` cannot be held together).
//! * [`KeyStore`] writes the key file like `QSaveFile` (a temporary file next to it, owner-only,
//!   renamed over the target); [`generate_key`] draws from the thread's cryptographically
//!   seeded generator (`brulion_util::strings::random_text`).
//! * An empty `folder=` of `brulion://new` is the notebook's root (the C++'s non-null empty
//!   string).
//! * The Unicode category of [`is_hidden_character`] comes from `unicode-properties` (Unicode 16;
//!   Qt 6.12's tables are Unicode 17): a format character assigned in between is not hidden.
//! * [`match_notebook`] reads `QDir::homePath()` from `HOME` (`USERPROFILE` on Windows).

#![forbid(unsafe_code)]

pub mod chatlink;
pub mod edits;
pub mod plan;
pub mod policy;
mod qt;
pub mod uri;

pub use chatlink::{
    CleanedPrompt, MAX_PROMPT_LENGTH, chat_link_uri, clean_prompt, is_hidden_character,
};
pub use edits::{
    BuiltTask, InsertSpec, Inserted, Place, TaskSpec, build_task, day_of, insert_block,
};
pub use plan::{
    Context, KnownNotebook, NotebookMatch, NotebookWriter, Outcome, Plan, PlannedText, Writer,
    execute, failure, known_parameters, match_notebook, plan, planned,
};
pub use policy::{
    Access, DEFAULT_POLICY, Decision, KeyState, KeyStore, LinkPolicy, Verdict, access_name,
    access_of, decide, generate_key, key_matches, key_state, may_call_back, policy_from_name,
    policy_name,
};
pub use uri::{
    Action, MAX_PARAMETERS, MAX_URI_LENGTH, MAX_VALUE_LENGTH, ParsedUri, Request, UriError,
    action_from_name, action_name, all_actions, build_uri, encode_value, is_automation_uri,
    parse_uri, redacted_uri, uri_error_code, with_query,
};
