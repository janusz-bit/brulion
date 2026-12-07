//! Random ids of the caldav module (calendars, accounts, synced tasks' block ids, events, the
//! inbox's intents) (`ids_p.h`; the C++'s `detail::randomId` is in `taskmap.cpp`).

use brulion_util::strings::random_text;

/// `length` random lower-case letters and digits.
pub fn random_id(length: usize) -> String {
    random_text("abcdefghijklmnopqrstuvwxyz0123456789", length)
}
