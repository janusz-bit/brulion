//! How a terminal session starts the user's shell (`src/app/terminal/shelllaunch.{h,cpp}`): by
//! itself, or with a command line — a project's script — run through it.
//!
//! On Linux and macOS the session passes `-lc <command>` to `$SHELL`; Windows' shells take a
//! command in three different ways:
//!
//! * PowerShell (`pwsh`, `powershell`): `-NoLogo -EncodedCommand <base64 of UTF-16LE>` — no
//!   quoting at all between the user's text and PowerShell's parser, with a trailing line that
//!   exits with the command's own exit code.
//! * `cmd.exe`: `/d /s /c "<command>"` as native arguments (`PtyStart::native_arguments`), so
//!   quotes, `&` and `|` in the command stay cmd's own; `/d` skips AutoRun.
//! * Anything else (Git Bash, sh, zsh, fish, nu …): `-lc <command>`, or `-i -l` interactively.
//!
//! Pure, tested on every platform.

use brulion_qt::base64;
use brulion_util::unicode::to_lower;

/// The shell family detected from a program path or name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ShellKind {
    #[default]
    Posix,
    PowerShell,
    Cmd,
}

/// Arguments prepared for starting a shell with or without a command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellLaunch {
    /// Arguments after the program on its command line (quoted by the PTY backend).
    pub arguments: Vec<String>,
    /// Raw native arguments passed verbatim after `arguments` (Windows `cmd.exe`).
    pub native_arguments: String,
}

/// Detects [`ShellKind`] from a shell path or file name, in any case, with or without `.exe`.
///
/// `pwsh` / `powershell` → [`ShellKind::PowerShell`]; `cmd` → [`ShellKind::Cmd`]; anything else
/// (`bash`, `sh`, `zsh`, `fish`, `nu` …) → [`ShellKind::Posix`].
pub fn shell_kind(shell: &str) -> ShellKind {
    // Split on both '/' and '\\' so Windows paths work on Linux too.
    let base = match (shell.rfind('/'), shell.rfind('\\')) {
        (Some(a), Some(b)) => &shell[a.max(b) + 1..],
        (Some(a), None) => &shell[a + 1..],
        (None, Some(b)) => &shell[b + 1..],
        (None, None) => shell,
    };
    let lower = to_lower(base);
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    match stem {
        "pwsh" | "powershell" => ShellKind::PowerShell,
        "cmd" => ShellKind::Cmd,
        _ => ShellKind::Posix,
    }
}

/// The script PowerShell runs for `command`: the command, then a line that exits with its code —
/// `0` when it succeeded, else a native program's `$LASTEXITCODE`, else (a cmdlet failed) `1`.
pub fn power_shell_script(command: &str) -> String {
    // ($? first: any other expression would reset it.)
    format!(
        "{command}\nexit $(if ($?) {{ 0 }} elseif ($LASTEXITCODE) {{ $LASTEXITCODE }} else {{ 1 }})"
    )
}

/// Encodes `script` for PowerShell's `-EncodedCommand`: base64 of its UTF-16LE code units.
pub fn power_shell_encoded(script: &str) -> String {
    let mut utf16 = Vec::with_capacity(script.len() * 2);
    for unit in script.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    base64::encode(&utf16)
}

/// Prepares shell arguments for `kind`.
///
/// Empty `command` starts an interactive shell: PowerShell `-NoLogo`, POSIX `-i -l`, cmd nothing.
/// Non-empty `command` runs it through that shell.
pub fn shell_launch(kind: ShellKind, command: &str) -> ShellLaunch {
    let mut launch = ShellLaunch::default();
    match kind {
        ShellKind::PowerShell => {
            launch.arguments.push("-NoLogo".to_owned());
            if !command.is_empty() {
                launch.arguments.push("-EncodedCommand".to_owned());
                launch
                    .arguments
                    .push(power_shell_encoded(&power_shell_script(command)));
            }
        }
        ShellKind::Cmd => {
            if !command.is_empty() {
                launch.native_arguments = format!("/d /s /c \"{command}\"");
            }
        }
        ShellKind::Posix => {
            if command.is_empty() {
                launch.arguments = vec!["-i".to_owned(), "-l".to_owned()];
            } else {
                launch.arguments = vec!["-lc".to_owned(), command.to_owned()];
            }
        }
    }
    launch
}

/// Whether `entry` (`NAME=value`) is an AppImage runtime variable stripped from child terminals.
pub fn is_appimage_variable(entry: &str) -> bool {
    const NAMES: [&str; 4] = ["APPIMAGE=", "APPDIR=", "ARGV0=", "OWD="];
    NAMES.iter().any(|prefix| entry.starts_with(prefix))
}
