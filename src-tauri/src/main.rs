// Prevents an additional console window on Windows in release builds. DO NOT REMOVE!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(unix)]
fn pin_c_numeric_locale() {
    // GTK3 (`gtk_init`) calls `setlocale(LC_ALL, "")`, which switches `LC_NUMERIC` to the user's
    // locale (e.g. `pl_PL.UTF-8` with `,` decimal separators). Luau's C++ number lexer uses
    // `strtod`, so non-English Linux locales fail with `Malformed number` on decimal literals in
    // Luau extensions (user scripts and `.brulion/extensions/` overrides). Pinning `LC_NUMERIC=C`
    // at startup keeps `.` decimals while preserving `LANG` / `LC_MESSAGES` / `LC_TIME`.
    //
    // SAFETY: called once at the start of `main()` before any worker threads or GTK start.
    unsafe {
        if let Some(lc_all) = std::env::var_os("LC_ALL").filter(|v| !v.is_empty()) {
            if std::env::var_os("LANG").filter(|v| !v.is_empty()).is_none() {
                std::env::set_var("LANG", lc_all);
            }
            std::env::remove_var("LC_ALL");
        }
        std::env::set_var("LC_NUMERIC", "C");
    }
}

fn main() {
    #[cfg(unix)]
    pin_c_numeric_locale();
    #[cfg(target_os = "linux")]
    brulion_lib::process_memory::prepare_linux_allocator_env();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if brulion_lib::clipper::maybe_run_native_messaging_host() {
        return;
    }
    brulion_lib::run()
}
