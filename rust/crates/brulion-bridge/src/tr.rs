//! `tr!` (brulion-tr) translated by Qt (R12): the translator asks
//! `QCoreApplication::translate`, so Rust's texts use the language and the catalogs the app
//! loaded. C++: `bridge/translate.h`.

use std::sync::Arc;

#[cxx::bridge(namespace = "brulion::rs::tr")]
mod ffi {
    unsafe extern "C++" {
        include!("bridge/translate.h");
        /// QCoreApplication::translate(context, text, disambiguation), as UTF-8.
        fn qt_translate(context: &str, text: &str, disambiguation: &str) -> String;
    }

    extern "Rust" {
        /// What `tr!(context, text)` gives in Rust now (the bridge's tests).
        fn translate(context: &str, text: &str, disambiguation: &str) -> String;
    }
}

fn translate(context: &str, text: &str, disambiguation: &str) -> String {
    brulion_tr::translate(context, text, disambiguation)
}

/// Makes Qt the translator of every `tr!`.
pub fn install() {
    brulion_tr::set_translator(Some(Arc::new(|context, text, disambiguation| {
        Some(ffi::qt_translate(context, text, disambiguation))
    })));
}
