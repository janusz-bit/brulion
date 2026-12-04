//! The gallery as an Android app (a cdylib NativeActivity loads: `android/build-apk.sh`): winit's
//! android-activity backend, wgpu on Vulkan or GLES, the fonts in the library. The first frame is
//! drawn again with the CPU renderer and compared (within 2 per channel); the report goes to the
//! app's files (`files/check.txt`: `adb shell run-as io.brulion.atrament.gallery cat
//! files/check.txt`), and the app keeps running.

#[cfg(target_os = "android")]
#[path = "common/embedded_fonts.rs"]
mod embedded_fonts;

#[cfg(target_os = "android")]
#[allow(unsafe_code)] // (android_main's symbol: android-activity calls it by name)
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use atrament_ui::gallery::Gallery;
    use atrament_winit::{HostOptions, run};
    let report = app.internal_data_path().map(|p| p.join("check.txt"));
    run(
        HostOptions {
            title: "Atrament — galeria".into(),
            report_to: report,
            android_app: Some(app),
            ..HostOptions::default()
        },
        embedded_fonts::gallery_fonts(),
        |app| app.new_entity(Gallery::new).view(),
    );
}
