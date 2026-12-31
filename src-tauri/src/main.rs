// Prevents an additional console window on Windows in release builds. DO NOT REMOVE!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    #[cfg(target_os = "linux")]
    brulion_lib::process_memory::prepare_linux_allocator_env();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if brulion_lib::clipper::maybe_run_native_messaging_host() {
        return;
    }
    brulion_lib::run()
}
