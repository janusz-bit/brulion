//! Why a message to another device's thread, or a new thread there, was not taken: in the user's
//! language, never with an address, the device's token or the message itself.

use brulion_qt::{left, simplified};
use brulion_tr::tr;

/// The host's own words are cut to this many characters.
const MAX_HOST_WORDS_CHARS: usize = 300;
/// What is shorter than this is no secret, only a word the host may use as well.
const MIN_PRIVATE_CHARS: usize = 8;

/// What was asked of the other device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    Message,
    Thread,
    /// The worktree a new thread is to work in.
    Worktree,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SendFailure {
    /// Nothing was asked: the request itself is no request (the window does not make such ones).
    Invalid(String),
    /// Its pictures were refused; the text starts with `bad_pictures:`, for the window to say it.
    Pictures(String),
    /// The host was not reached: it has nothing of it.
    NotReached,
    /// The host was reached and gave no answer: it may have taken it.
    Lost,
    /// Taken, by a host whose answer does not say what this app needs.
    Unreadable,
    Refused {
        asked: Asked,
        status: u16,
        code: String,
        /// The host's own ([`host_words`]).
        words: String,
    },
}

impl SendFailure {
    /// For the user. `host`: the computer that was asked; `device`: whose thread it is, the same
    /// one unless it publishes its threads through that computer.
    pub(crate) fn text(&self, host: &str, device: &str) -> String {
        let (host, device) = (host.to_owned(), device.to_owned());
        let (asked, status, code, words) = match self {
            SendFailure::Invalid(why) | SendFailure::Pictures(why) => return why.clone(),
            SendFailure::NotReached => {
                return tr!(
                    "brulion::acp_remote_stream",
                    "Could not reach “%1”. The message was not sent.",
                    host
                );
            }
            SendFailure::Lost => {
                return tr!(
                    "brulion::acp_remote_stream",
                    "The connection to “%1” was lost.",
                    host
                );
            }
            SendFailure::Unreadable => {
                return tr!(
                    "brulion::acp_remote_stream",
                    "Brulion on “%1” is too old or too new for this one. Update both.",
                    host
                );
            }
            SendFailure::Refused {
                asked,
                status,
                code,
                words,
            } => (*asked, *status, code.as_str(), words.clone()),
        };
        match (status, code, asked) {
            (401, _, _) => tr!(
                "brulion::acp_remote_stream",
                "“%1” no longer accepts this device. Pair it again.",
                host
            ),
            (_, "scope", Asked::Message) => tr!(
                "brulion::send_failure",
                "“%1” does not let this device send messages.",
                device
            ),
            (_, "scope", _) => tr!(
                "brulion::send_failure",
                "“%1” does not let this device start threads.",
                device
            ),
            (_, "app_unavailable", _) => tr!(
                "brulion::send_failure",
                "Brulion on “%1” does not answer. Check that it is running.",
                device
            ),
            (_, "device_asleep", _) => tr!(
                "brulion::send_failure",
                "“%1” does not answer. It may be asleep.",
                device
            ),
            (_, "no_device", _) => tr!(
                "brulion::acp_remote_stream",
                "Could not reach “%1”. The message was not sent.",
                device
            ),
            (_, "busy", Asked::Message) => tr!(
                "brulion::send_failure",
                "The agent on “%1” is still working in this thread. Queue the message, or wait until it is done.",
                device
            ),
            (_, "not_found", Asked::Message) => tr!(
                "brulion::send_failure",
                "This thread is no longer on “%1”.",
                device
            ),
            (_, "not_found" | "unknown_project" | "no_projects", _) => tr!(
                "brulion::send_failure",
                "This project is no longer on “%1”.",
                device
            ),
            (_, _, Asked::Worktree) => tr!(
                "brulion::send_failure",
                "Could not create the worktree on “%1”: %2",
                device,
                words
            ),
            _ => tr!(
                "brulion::acp_remote_stream",
                "“%1” refused the message: %2",
                device,
                words
            ),
        }
    }
}

/// The host's words for a refusal as they are shown ([`public_words`]), or the status.
pub(crate) fn host_words(status: u16, words: &str, private: &[&str]) -> String {
    public_words(words, private).unwrap_or_else(|| format!("HTTP {status}"))
}

/// Words of another computer as they are shown and saved: one line, bounded. They are its to choose,
/// so words that repeat one of `private` (the token, the address, the message) are left out.
pub(crate) fn public_words(words: &str, private: &[&str]) -> Option<String> {
    let words = simplified(words);
    let is_private = private
        .iter()
        .map(|secret| simplified(secret))
        .any(|secret| secret.chars().count() >= MIN_PRIVATE_CHARS && words.contains(&secret));
    if words.is_empty() || is_private {
        return None;
    }
    let cut = left(&words, MAX_HOST_WORDS_CHARS);
    Some(if cut.len() < words.len() {
        format!("{cut}…")
    } else {
        cut.to_owned()
    })
}

/// The device's pairing is gone from this app, or its own sharing is off (`own`).
pub(crate) fn no_target_text(own: bool) -> String {
    if own {
        tr!(
            "brulion::send_failure",
            "This computer does not share its agents now."
        )
    } else {
        tr!(
            "brulion::send_failure",
            "That computer is no longer paired with this device. Pair it again."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(asked: Asked, status: u16, code: &str) -> String {
        SendFailure::Refused {
            asked,
            status,
            code: code.to_owned(),
            words: "Słowa hosta".to_owned(),
        }
        .text("nixos", "Pixel Żanety")
    }

    #[test]
    fn each_reason_has_its_words() {
        use Asked::{Message, Thread, Worktree};
        let _isolated = brulion_tr::isolate_thread();
        let texts = [
            (
                SendFailure::NotReached.text("nixos", "Pixel Żanety"),
                "Could not reach “nixos”. The message was not sent.",
            ),
            (
                SendFailure::Lost.text("nixos", "Pixel Żanety"),
                "The connection to “nixos” was lost.",
            ),
            (
                refused(Message, 401, "unauthorized"),
                "“nixos” no longer accepts this device. Pair it again.",
            ),
            (
                refused(Message, 403, "scope"),
                "“Pixel Żanety” does not let this device send messages.",
            ),
            (
                refused(Thread, 403, "scope"),
                "“Pixel Żanety” does not let this device start threads.",
            ),
            (
                refused(Worktree, 403, "scope"),
                "“Pixel Żanety” does not let this device start threads.",
            ),
            (
                refused(Message, 503, "app_unavailable"),
                "Brulion on “Pixel Żanety” does not answer. Check that it is running.",
            ),
            (
                refused(Message, 504, "device_asleep"),
                "“Pixel Żanety” does not answer. It may be asleep.",
            ),
            (
                refused(Message, 404, "no_device"),
                "Could not reach “Pixel Żanety”. The message was not sent.",
            ),
            (
                refused(Message, 409, "busy"),
                "The agent on “Pixel Żanety” is still working in this thread. Queue the message, or wait until it is done.",
            ),
            (
                refused(Message, 404, "not_found"),
                "This thread is no longer on “Pixel Żanety”.",
            ),
            (
                refused(Thread, 404, "not_found"),
                "This project is no longer on “Pixel Żanety”.",
            ),
            (
                refused(Worktree, 409, "git_failed"),
                "Could not create the worktree on “Pixel Żanety”: Słowa hosta",
            ),
            (
                refused(Message, 502, "failed"),
                "“Pixel Żanety” refused the message: Słowa hosta",
            ),
        ];
        for (text, want) in texts {
            assert_eq!(text, want);
        }
    }

    #[test]
    fn it_is_said_in_the_interface_language() {
        let _isolated = brulion_tr::isolate_thread();
        for (language, text) in [
            ("pl", "Tego wątku nie ma już na „Pixel Żanety”."),
            ("de", "Dieser Thread ist nicht mehr auf „Pixel Żanety“."),
        ] {
            brulion_tr::set_translator(brulion_tr::catalog_translator(language));
            assert_eq!(refused(Asked::Message, 404, "not_found"), text);
        }
    }

    #[test]
    fn the_hosts_words_are_bounded_and_hold_nothing_private() {
        assert_eq!(
            host_words(502, " Nie\n teraz ", &["bat_x", "", "Nie"]),
            "Nie teraz"
        );
        assert_eq!(host_words(502, "", &[]), "HTTP 502");
        assert_eq!(
            host_words(403, "zły token bat_telefon", &["bat_telefon"]),
            "HTTP 403"
        );
        assert_eq!(
            host_words(400, "nie: Kup  żółty ser", &["Kup żółty\nser"]),
            "HTTP 400"
        );
        let long = host_words(500, &"ż".repeat(1000), &[]);
        assert_eq!(long, format!("{}…", "ż".repeat(MAX_HOST_WORDS_CHARS)));
    }
}
