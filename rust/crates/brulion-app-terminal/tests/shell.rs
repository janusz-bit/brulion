//! Port of `tests/app/terminal/tst_terminal_shell.cpp` (5/5 test functions, all rows).

use brulion_app_terminal::{
    ShellKind, is_appimage_variable, power_shell_encoded, power_shell_script, shell_kind,
    shell_launch,
};
use brulion_qt::base64;

fn decode_utf16le_base64(encoded: &str) -> String {
    let bytes = base64::decode_lenient(encoded.as_bytes());
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .collect();
    String::from_utf16(&units).expect("valid UTF-16LE")
}

#[test]
fn kind() {
    let rows = [
        ("pwsh", ShellKind::PowerShell),
        ("pwsh.exe", ShellKind::PowerShell),
        (
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            ShellKind::PowerShell,
        ),
        (
            r"C:\Windows\System32\WindowsPowerShell\v1.0\POWERSHELL.EXE",
            ShellKind::PowerShell,
        ),
        ("/usr/bin/pwsh", ShellKind::PowerShell),
        (r"C:\Windows\system32\cmd.exe", ShellKind::Cmd),
        ("C:/Windows/System32/CMD.EXE", ShellKind::Cmd),
        ("cmd", ShellKind::Cmd),
        (r"C:\Program Files\Git\bin\bash.exe", ShellKind::Posix),
        ("/bin/sh", ShellKind::Posix),
        ("zsh", ShellKind::Posix),
        (r"C:\tools\cmdx.exe", ShellKind::Posix),
        (r"C:\pwsh\nu.exe", ShellKind::Posix),
        (r"C:\Użytkownicy\Łucja\bin\pwsh.exe", ShellKind::PowerShell),
        ("", ShellKind::Posix),
    ];
    for (shell, expected) in rows {
        assert_eq!(shell_kind(shell), expected, "shell={shell:?}");
    }
}

#[test]
fn power_shell_encoding() {
    // Microsoft's about_PowerShell_exe example.
    assert_eq!(
        power_shell_encoded("dir \"c:\\program files\" "),
        "ZABpAHIAIAAiAGMAOgBcAHAAcgBvAGcAcgBhAG0AIABmAGkAbABlAHMAIgAgAA=="
    );
    assert_eq!(power_shell_encoded(""), "");
    let text = "Write-Output 'zażółć gęślą jaźń 🦖'\r\n\"$env:PATH\" `n & | ;";
    assert_eq!(decode_utf16le_base64(&power_shell_encoded(text)), text);
}

#[test]
fn power_shell_launch() {
    let commands = [
        "npm run dev",
        "Write-Output \"zażółć\"; echo 'gęślą'",
        "npm test # wszystkie",
        "cmd /c \"echo a & echo b | more\"",
        r"echo %PATH% C:\temp\ \\server\share\",
    ];
    for command in commands {
        let launch = shell_launch(ShellKind::PowerShell, command);
        assert_eq!(launch.native_arguments, "");
        assert_eq!(launch.arguments.len(), 3);
        assert_eq!(launch.arguments[0], "-NoLogo");
        assert_eq!(launch.arguments[1], "-EncodedCommand");
        assert!(
            launch.arguments[2]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')),
            "base64 only: {}",
            launch.arguments[2]
        );
        let script = decode_utf16le_base64(&launch.arguments[2]);
        assert_eq!(script, power_shell_script(command));
        assert!(script.starts_with(&format!("{command}\n")));
        let last = &script[command.len() + 1..];
        assert!(!last.contains('\n'));
        assert!(last.starts_with("exit $(if ($?)"));
        assert!(last.contains("$LASTEXITCODE"));
    }

    assert_eq!(
        shell_launch(ShellKind::PowerShell, "").arguments,
        vec!["-NoLogo"]
    );
}

#[test]
fn cmd_launch() {
    let commands = [
        "npm run dev",
        "echo \"zażółć gęślą\" & exit 3",
        r#""C:\Program Files\nodejs\node.exe" "skrypt.js""#,
        "echo %USERPROFILE%",
    ];
    for command in commands {
        let launch = shell_launch(ShellKind::Cmd, command);
        assert!(launch.arguments.is_empty());
        assert_eq!(launch.native_arguments, format!("/d /s /c \"{command}\""));
    }

    let interactive = shell_launch(ShellKind::Cmd, "");
    assert!(interactive.arguments.is_empty());
    assert!(interactive.native_arguments.is_empty());
}

#[test]
fn posix_launch() {
    let cmd = shell_launch(ShellKind::Posix, "echo \"zażółć\" && exit 3");
    assert_eq!(cmd.arguments, vec!["-lc", "echo \"zażółć\" && exit 3"]);
    assert!(cmd.native_arguments.is_empty());

    let interactive = shell_launch(ShellKind::Posix, "");
    assert_eq!(interactive.arguments, vec!["-i", "-l"]);
    assert!(interactive.native_arguments.is_empty());
}

#[test]
fn appimage_variables_filtered() {
    assert!(is_appimage_variable("APPIMAGE=/tmp/Brulion.AppImage"));
    assert!(is_appimage_variable("APPDIR=/tmp/.mount_abc"));
    assert!(is_appimage_variable("ARGV0=brulion"));
    assert!(is_appimage_variable("OWD=/home/user"));
    assert!(!is_appimage_variable("PATH=/usr/bin"));
    assert!(!is_appimage_variable("MY_APPIMAGE=1"));
}
