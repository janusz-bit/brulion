//! Windows' file dialog (IFileOpenDialog, IFileSaveDialog) through `windows_pick_files`, driven
//! as a person would: the dialog found by its title, a file's name typed into its name box and OK
//! pressed, or Cancel — under Wine by check-windows.sh (Wine's comdlg32 implements the item
//! dialogs), on Windows by the MSVC workflow. A file with a Polish name; a save as a suggested
//! name.
#![cfg(windows)]

use std::time::{Duration, Instant};

use atrament_ui::platform::{FilePickKind, FilePickRequest};
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowW, GetClassNameW, IDCANCEL, IDOK, PostMessageW, SetWindowTextW,
    WM_COMMAND,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The dialog's window once it is up (10 s).
fn dialog(title: &str) -> HWND {
    let t = wide(title);
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        // SAFETY: a NUL-terminated title, no class.
        #[allow(unsafe_code)]
        let w = unsafe { FindWindowW(std::ptr::null(), t.as_ptr()) };
        if !w.is_null() {
            return w;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("no dialog titled {title}");
}

/// The dialog's first Edit control (its file name's box).
fn name_box(dialog: HWND) -> HWND {
    extern "system" fn each(w: HWND, found: LPARAM) -> i32 {
        let mut class = [0u16; 64];
        // SAFETY: the buffer's length is given; `found` is the HWND slot below, alive for the
        // enumeration.
        #[allow(unsafe_code)]
        unsafe {
            let n = GetClassNameW(w, class.as_mut_ptr(), class.len() as i32);
            if String::from_utf16_lossy(&class[..n.max(0) as usize]).eq_ignore_ascii_case("Edit") {
                *(found as *mut HWND) = w;
                return 0;
            }
        }
        1
    }
    let mut found: HWND = std::ptr::null_mut();
    // SAFETY: the callback writes the slot while EnumChildWindows runs.
    #[allow(unsafe_code)]
    unsafe {
        EnumChildWindows(dialog, Some(each), &mut found as *mut HWND as LPARAM);
    }
    assert!(!found.is_null(), "the dialog's name box");
    found
}

fn press(dialog: HWND, button: i32) {
    // SAFETY: a plain message to a window of this process.
    #[allow(unsafe_code)]
    unsafe {
        PostMessageW(dialog, WM_COMMAND, button as usize, 0);
    }
}

fn type_name(dialog: HWND, name: &str) {
    let w = wide(name);
    // SAFETY: a NUL-terminated text for an Edit control of this process.
    #[allow(unsafe_code)]
    unsafe {
        SetWindowTextW(name_box(dialog), w.as_ptr());
    }
}

#[test]
fn chosen_cancelled_and_saved() {
    let dir = std::env::temp_dir().join(format!("atr-dlg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notatka-żółć.md");
    std::fs::write(&file, "Zażółć gęślą jaźń\n").unwrap();
    let file = file.to_string_lossy().into_owned();

    // A file chosen by its name.
    let title = "Atrament: wybierz notatkę";
    let request = FilePickRequest {
        kind: FilePickKind::OpenFile,
        title: title.into(),
        mime_types: vec!["text/markdown".into()],
        ..FilePickRequest::default()
    };
    let picker = std::thread::spawn(move || atrament_winit::windows_pick_files(&request));
    let d = dialog(title);
    type_name(d, &file);
    press(d, IDOK);
    let chosen = picker.join().unwrap();
    assert_eq!(
        chosen.map(|v| v.iter().map(|p| p.to_lowercase()).collect::<Vec<_>>()),
        Some(vec![file.to_lowercase()])
    );

    // Cancelled: nothing.
    let title = "Atrament: anuluj";
    let request = FilePickRequest {
        kind: FilePickKind::OpenFiles,
        title: title.into(),
        ..FilePickRequest::default()
    };
    let picker = std::thread::spawn(move || atrament_winit::windows_pick_files(&request));
    press(dialog(title), IDCANCEL);
    assert_eq!(picker.join().unwrap(), Some(vec![]));

    // Saved as the suggested name, in the folder typed.
    let title = "Atrament: zapisz jako";
    let target = dir
        .join("Notatka — środa.md")
        .to_string_lossy()
        .into_owned();
    let request = FilePickRequest {
        kind: FilePickKind::SaveFile,
        title: title.into(),
        suggested_name: "Notatka — środa.md".into(),
        ..FilePickRequest::default()
    };
    let picker = std::thread::spawn(move || atrament_winit::windows_pick_files(&request));
    let d = dialog(title);
    type_name(d, &target);
    press(d, IDOK);
    let saved = picker.join().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        saved.map(|v| v.iter().map(|p| p.to_lowercase()).collect::<Vec<_>>()),
        Some(vec![target.to_lowercase()])
    );
}
