//! What the host asks of Windows beside winit (`win32/win32system.cpp`, `win32platform.cpp`):
//! the clipboard, the app for a URL (ShellExecute; a file: URL as its path), the appearance (the
//! apps' light or dark theme, high contrast, animations, the text's scale) and the double-click
//! time. The pure parts (`appearance_from`, `file_url_path`) are in `winpure.rs`, tested on any
//! platform.

use atrament_ui::platform::Appearance;

use crate::winpure::{appearance_from, file_url_path};

/// The clipboard's text (CF_UNICODETEXT); none when it holds no text or another program keeps it
/// open past the retries.
pub(crate) fn read_clipboard() -> Option<String> {
    clipboard_win::get_clipboard_string().ok()
}

pub(crate) fn write_clipboard(text: &str) {
    let _ = clipboard_win::set_clipboard_string(text);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `url` handed to the shell (the browser, the mail client, Explorer); a file: URL as the path it
/// names (Explorer and the files' apps take paths). False: empty, or nothing took it.
pub(crate) fn open_url(url: &str) -> bool {
    if url.is_empty() {
        return false;
    }
    let target = if url.len() > 5 && url[..5].eq_ignore_ascii_case("file:") {
        match file_url_path(url) {
            Some(p) => p,
            None => return false,
        }
    } else {
        url.to_string()
    };
    let target = wide(&target);
    // SAFETY: `target` is a NUL-terminated UTF-16 string alive for the call; the other pointers
    // are null (no window, the default verb, no parameters, no directory), as ShellExecuteW
    // allows.
    #[allow(unsafe_code)]
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

/// A DWORD of the user's registry; none when it is not there.
fn registry_dword(key: &str, name: &str) -> Option<u32> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let (key, name) = (wide(key), wide(name));
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: the key and the name are NUL-terminated UTF-16 strings alive for the call; `value`
    // and `size` are valid for writes of a DWORD, the size it is told.
    #[allow(unsafe_code)]
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(value)
}

/// How the user set Windows to look and move.
pub(crate) fn appearance() -> Appearance {
    use windows_sys::Win32::UI::Accessibility::HIGHCONTRASTW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
    };
    let mut contrast = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    let mut animation: i32 = 1;
    // SAFETY: each call writes the structure or the BOOL it is given, sized as SPI asks.
    #[allow(unsafe_code)]
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        );
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut animation as *mut i32).cast(),
            0,
        );
    }
    appearance_from(
        registry_dword(
            "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
            "AppsUseLightTheme",
        ),
        contrast.dwFlags,
        animation != 0,
        registry_dword("Software\\Microsoft\\Accessibility", "TextScaleFactor"),
    )
}

/// The system's double-click time.
pub(crate) fn double_click_interval() -> std::time::Duration {
    // SAFETY: no arguments, no state: a plain query.
    #[allow(unsafe_code)]
    let ms = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
    std::time::Duration::from_millis(ms as u64)
}

/// Windows' file dialog (IFileOpenDialog, IFileSaveDialog) for a pick request, modal, on the
/// calling thread (COM initialised there as an apartment): the chosen paths; empty when
/// cancelled; none when the dialog could not be made.
pub fn pick_files(request: &atrament_ui::platform::FilePickRequest) -> Option<Vec<String>> {
    use atrament_ui::platform::FilePickKind;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
        CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog,
        IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem, SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, Interface, PCWSTR};

    /// The item's file-system path.
    fn path_of(item: &IShellItem) -> Option<String> {
        // SAFETY: GetDisplayName gives a CoTaskMemAlloc'ed NUL-terminated string, read once and
        // freed here.
        #[allow(unsafe_code)]
        unsafe {
            let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    }

    let save = request.kind == FilePickKind::SaveFile;
    let filters = crate::winpure::file_dialog_filters(&request.mime_types);
    let names: Vec<(HSTRING, HSTRING)> = filters
        .iter()
        .map(|(n, p)| (HSTRING::from(n.as_str()), HSTRING::from(p.as_str())))
        .collect();
    let specs: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .map(|(n, p)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(n.as_ptr()),
            pszSpec: PCWSTR(p.as_ptr()),
        })
        .collect();
    // SAFETY: COM is initialised on this thread for the dialog's life and uninitialised after;
    // the interfaces are released (dropped) before that; the filter specs point into `names`,
    // alive across SetFileTypes (which copies them).
    #[allow(unsafe_code)]
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let result = (|| -> Option<Vec<String>> {
            let dialog: IFileDialog = if save {
                CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
                    .ok()?
                    .cast()
                    .ok()?
            } else {
                CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
                    .ok()?
                    .cast()
                    .ok()?
            };
            let mut options = dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM;
            match request.kind {
                FilePickKind::OpenFiles => options |= FOS_ALLOWMULTISELECT,
                FilePickKind::OpenFolder => options |= FOS_PICKFOLDERS,
                _ => {}
            }
            dialog.SetOptions(options).ok()?;
            if !request.title.is_empty() {
                let _ = dialog.SetTitle(&HSTRING::from(request.title.as_str()));
            }
            if !specs.is_empty() && request.kind != FilePickKind::OpenFolder {
                let _ = dialog.SetFileTypes(&specs);
            }
            if save && !request.suggested_name.is_empty() {
                let _ = dialog.SetFileName(&HSTRING::from(request.suggested_name.as_str()));
            }
            if dialog.Show(None).is_err() {
                // (Cancelled, or closed.)
                return Some(Vec::new());
            }
            if save {
                return Some(path_of(&dialog.GetResult().ok()?).into_iter().collect());
            }
            let open: IFileOpenDialog = dialog.cast().ok()?;
            let items = open.GetResults().ok()?;
            let mut out = Vec::new();
            for i in 0..items.GetCount().ok()? {
                if let Some(p) = items.GetItemAt(i).ok().and_then(|it| path_of(&it)) {
                    out.push(p);
                }
            }
            Some(out)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}
