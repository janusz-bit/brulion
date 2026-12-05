//! The gallery as an Android app (a cdylib AtramentActivity loads: `android/build-apk.sh`): winit's
//! android-activity backend, wgpu on Vulkan or GLES, the fonts in the library. The first frame is
//! drawn again with the CPU renderer and compared (within 2 per channel); the report goes to the
//! app's files (`files/check.txt`: `adb shell run-as io.brulion.atrament.gallery cat
//! files/check.txt`), and the app keeps running.
//!
//! Started with `--es atrament.check services` (android/check-emulator.sh), it also uses the
//! system's services through JNI once the gallery is up — the clipboard written and read back, a
//! URL handed to its app, then the share sheet — and writes what each said to
//! `files/services.txt`.

#[cfg(target_os = "android")]
#[path = "common/embedded_fonts.rs"]
mod embedded_fonts;

#[cfg(target_os = "android")]
#[allow(unsafe_code)] // (android_main's symbol: android-activity calls it by name)
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use std::time::Duration;

    use atrament_ui::gallery::Gallery;
    use atrament_ui::platform::ShareRequest;
    use atrament_winit::{HostOptions, run};
    let report = app.internal_data_path().map(|p| p.join("check.txt"));
    let services = app.internal_data_path().map(|p| p.join("services.txt"));
    let check = atrament_winit::android_intent_extra(&app, "atrament.check");
    run(
        HostOptions {
            title: "Atrament — galeria".into(),
            report_to: report,
            android_app: Some(app),
            ..HostOptions::default()
        },
        embedded_fonts::gallery_fonts(),
        move |app| {
            if check.as_deref() == Some("services")
                && let Some(path) = services
            {
                app.set_timeout(Duration::from_millis(1500), move |app| {
                    let text = "Zażółć gęślą jaźń — schowek";
                    app.write_to_clipboard(text);
                    let back = app.read_from_clipboard().unwrap_or_default();
                    let url = "https://example.org/za%C5%BC%C3%B3%C5%82%C4%87?atrament=1";
                    let opened = app.open_url(url);
                    let _ = std::fs::write(
                        &path,
                        format!("clipboard {}\nopen_url {opened}\n", back == text),
                    );
                    app.set_timeout(Duration::from_millis(2500), move |app| {
                        let shared = app.share(&ShareRequest {
                            title: "Udostępnij notatkę".into(),
                            text: "Notatka: zażółć gęślą jaźń".into(),
                            files: Vec::new(),
                            mime_type: "text/plain".into(),
                        });
                        let mut r = std::fs::read_to_string(&path).unwrap_or_default();
                        r.push_str(&format!("share {shared}\n"));
                        let _ = std::fs::write(&path, r);
                    })
                    .detach();
                })
                .detach();
            }
            app.new_entity(Gallery::new).view()
        },
    );
}
