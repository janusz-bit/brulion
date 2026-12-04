//! Rust's `log` records into Brulion's event log (src/core/log): a record goes to the C++ logger
//! as a Qt message of a `brulion.*` category, so it is redacted, kept, filed and filtered (the
//! verbosity, QT_LOGGING_RULES) as every other line. C++: `bridge/logsink.h`.
//!
//! Levels: error → critical, warn → warning, info → info, debug and trace → debug. Categories
//! from the record's target: `brulion_sync::engine` → `brulion.sync`, `brulion_text_offsets` →
//! `brulion.text.offsets`; a target given as a category (`log::info!(target: "brulion.sync", …)`)
//! is taken as it is; any other crate's records go to `brulion.rust`.
//!
//! A panic is logged (critical, `brulion.rust`, with where it happened) and the log written to
//! its file before the process aborts (`panic = "abort"`, R10); the crash report follows.

#[cxx::bridge(namespace = "brulion::rs::log")]
mod ffi {
    unsafe extern "C++" {
        include!("bridge/logsink.h");
        /// Whether a message of this level (the log crate's: 1 error … 5 trace) and category
        /// would be kept.
        fn log_enabled(level: u8, category: &str) -> bool;
        fn log_write(level: u8, category: &str, message: &str);
        /// A panic's message: logged as critical and the log written out now.
        fn log_panic(message: &str);
    }

    extern "Rust" {
        /// Logs `message` at `level` (1 error … 5 trace) with the target `target` as a Rust crate
        /// would (`log::log!(target: …)`): the bridge's tests of the levels and categories.
        fn probe_log(level: u8, target: &str, message: &str);
    }
}

fn probe_log(level: u8, target: &str, message: &str) {
    let level = match level {
        1 => log::Level::Error,
        2 => log::Level::Warn,
        3 => log::Level::Info,
        4 => log::Level::Debug,
        _ => log::Level::Trace,
    };
    log::log!(target: target, level, "{message}");
}

/// The logger the bridge installs (`brulion::bridge::installRust()` on the C++ side).
#[derive(Debug)]
struct CppLogger;

static LOGGER: CppLogger = CppLogger;

/// The category of a record's target (see the module's documentation).
pub fn category(target: &str) -> String {
    if target.starts_with("brulion.") || target == "brulion" {
        return target.to_owned();
    }
    let krate = target.split("::").next().unwrap_or(target);
    match krate.strip_prefix("brulion_") {
        Some(rest) if !rest.is_empty() && !target.contains('.') => {
            format!("brulion.{}", rest.replace('_', "."))
        }
        _ => "brulion.rust".to_owned(),
    }
}

impl log::Log for CppLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        ffi::log_enabled(metadata.level() as u8, &category(metadata.target()))
    }

    fn log(&self, record: &log::Record<'_>) {
        let category = category(record.target());
        let level = record.level() as u8;
        if ffi::log_enabled(level, &category) {
            ffi::log_write(level, &category, &record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// Sends `log` records to the C++ logger and panics' messages to the log; once per process
/// (a second call changes nothing).
pub fn install() {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(log::LevelFilter::Trace);
    }
    static PANIC_HOOK: std::sync::Once = std::sync::Once::new();
    PANIC_HOOK.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let thread = std::thread::current();
            let name = thread.name().unwrap_or("unnamed");
            ffi::log_panic(&format!("Rust panicked in thread {name}: {info}"));
        }));
    });
}
