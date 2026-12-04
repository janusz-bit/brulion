//! Programs the Linux platforms start for the desktop's services (`freedesktop/launch.h`):
//! xdg-open for a URL the app hands over (`Platform::open_url` — the browser, the mail client,
//! the file manager).

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

/// Starts `argv` (argv[0] looked up on PATH) detached: in a process group of its own (never
/// stopped with ours by the terminal), its standard streams on /dev/null, waited for by a thread
/// of ours so it never stays our zombie, with no signal blocked and SIGPIPE as programs expect it
/// (Rust's spawn resets both). True once it runs; false when it could not be started (not on
/// PATH, not runnable: the exec's failure comes back from spawn).
pub fn start_detached(argv: &[&str]) -> bool {
    let Some((program, args)) = argv.split_first() else {
        return false;
    };
    if program.is_empty() {
        return false;
    }
    let spawned = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    match spawned {
        Ok(mut child) => std::thread::Builder::new()
            .name("atrament-reaper".into())
            .spawn(move || {
                let _ = child.wait();
            })
            .is_ok(),
        Err(_) => false,
    }
}

/// `url` handed to xdg-open (xdg-utils: the desktop's app for it; inside Flatpak, its xdg-open
/// asks the portal). False: empty, starting with '-' (never an option of xdg-open's), or
/// xdg-open could not be started.
pub fn open_with_xdg_open(url: &str) -> bool {
    if url.is_empty() || url.starts_with('-') {
        return false;
    }
    start_detached(&["xdg-open", url])
}
