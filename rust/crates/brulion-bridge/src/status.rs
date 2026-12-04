//! Status values instead of exceptions (R10): what a bridge function returns when it can fail.
//! C++: `bridge/status.h` (`bridge::ok()`, `bridge::message()`).

#[cxx::bridge(namespace = "brulion::rs")]
pub mod ffi {
    /// Why a call failed.
    #[derive(Debug)]
    #[repr(u8)]
    enum StatusCode {
        /// It did not fail.
        Ok = 0,
        /// An argument is not what the function takes (malformed, out of its range).
        Invalid = 1,
        /// The result would not fit (a date past year 9999, a number too large).
        OutOfRange = 2,
        /// Anything else; the message says what.
        Failed = 3,
    }

    /// A call's outcome: `code` Ok, or why not and a message for the log (English, not shown to
    /// people as it is).
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Status {
        code: StatusCode,
        message: String,
    }
}

pub use ffi::{Status, StatusCode};

impl Status {
    pub fn ok() -> Self {
        Self {
            code: StatusCode::Ok,
            message: String::new(),
        }
    }

    pub fn error(code: StatusCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn is_ok(&self) -> bool {
        self.code == StatusCode::Ok
    }
}
