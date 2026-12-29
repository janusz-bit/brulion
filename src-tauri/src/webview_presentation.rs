//! Linux WebKitGTK presentation and high-refresh-rate configuration.
//!
//! On Linux, WebKitGTK 2.42+ defaults `PreferPageRenderingUpdatesNear60FPS` to `true`, clamping
//! CSS transitions, scrolling animations, and `requestAnimationFrame` near 60 FPS even on
//! 120–360 Hz Wayland displays, and leaves `AcceleratedCompositingForFixedPosition` at `false`.
//!
//! Because `src-tauri/Cargo.toml` stays on `webkit2gtk` `v2_20` (compatible with Ubuntu 22.04's
//! baseline `libwebkit2gtk-4.1` and older Linux distributions), this module resolves the
//! WebKitGTK 2.42+ `WebKitFeature` C API dynamically at runtime via `libloading` against the
//! already-loaded process symbols (`dlopen(NULL)`) and falls back gracefully on WebKitGTK < 2.42
//! without panicking or failing startup.

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

/// WebKitGTK feature identifier controlling the 60 FPS rendering-update clamp (WebKitGTK 2.42+,
/// status `STABLE`, default `true`).
pub const FEATURE_PREFER_60FPS: &str = "PreferPageRenderingUpdatesNear60FPS";

/// WebKitGTK feature identifier promoting `position: fixed` chrome to composited layers
/// (WebKitGTK 2.42+, status `EMBEDDER`, default `false`).
pub const FEATURE_ACCELERATED_FIXED_POSITION: &str = "AcceleratedCompositingForFixedPosition";

/// WebKitGTK experimental SVG engine (status `UNSTABLE`, default `false`) — intentionally NOT
/// enabled by default; referenced in tests to assert it remains disabled.
#[cfg_attr(not(test), allow(dead_code))]
pub const FEATURE_LAYER_BASED_SVG_ENGINE: &str = "LayerBasedSVGEngine";

/// Opt-in override: set to `1`/`true`/`on`/`yes` to keep WebKitGTK's 60 FPS rendering cap
/// (useful for A/B debugging or battery-saving comparisons).
pub const ENV_CAP_60FPS: &str = "BRULION_WEBKIT_CAP_60FPS";

/// Opt-out override: set to `1`/`true`/`on`/`yes` to skip all Brulion WebKitGTK presentation
/// feature toggles and keep stock WebKitGTK defaults.
pub const ENV_DISABLE_PRESENTATION_TUNING: &str = "BRULION_WEBKIT_DISABLE_PRESENTATION_TUNING";

/// Standard upstream WebKitGTK env var disabling accelerated compositing altogether.
pub const ENV_WEBKIT_DISABLE_COMPOSITING_MODE: &str = "WEBKIT_DISABLE_COMPOSITING_MODE";

/// Semantic WebKitGTK runtime version (`major.minor.micro`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WebKitVersion {
    pub major: u32,
    pub minor: u32,
    pub micro: u32,
}

impl WebKitVersion {
    /// Minimum WebKitGTK release exposing `webkit_settings_get_all_features` and
    /// `webkit_settings_set_feature_enabled`.
    pub const MIN_FEATURE_API: Self = Self::new(2, 42, 0);

    pub const fn new(major: u32, minor: u32, micro: u32) -> Self {
        Self {
            major,
            minor,
            micro,
        }
    }

    /// Returns `true` when this WebKitGTK runtime supports the 2.42+ `WebKitFeature` API.
    pub const fn supports_feature_api(self) -> bool {
        self.major > 2 || (self.major == 2 && self.minor >= 42)
    }
}

impl std::fmt::Display for WebKitVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.micro)
    }
}

/// Environment overrides controlling Linux WebKitGTK presentation tuning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PresentationEnv {
    pub cap_60fps: bool,
    pub disable_tuning: bool,
    pub disable_compositing: bool,
}

impl PresentationEnv {
    pub fn from_lookup<F>(mut lookup: F) -> Self
    where
        F: FnMut(&str) -> Option<String>,
    {
        Self {
            cap_60fps: parse_truthy_flag(lookup(ENV_CAP_60FPS).as_deref()),
            disable_tuning: parse_truthy_flag(lookup(ENV_DISABLE_PRESENTATION_TUNING).as_deref()),
            disable_compositing: parse_truthy_flag(
                lookup(ENV_WEBKIT_DISABLE_COMPOSITING_MODE).as_deref(),
            ),
        }
    }

    #[cfg(target_os = "linux")]
    pub fn from_process() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }
}

/// Parses an environment flag: `"1"`, `"true"`, `"on"`, `"yes"` (case-insensitive, trimmed) are
/// `true`; unset, blank, `"0"`, `"false"`, `"off"`, `"no"`, or anything else are `false`.
pub fn parse_truthy_flag(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

/// A single WebKitGTK `WebKitFeature` toggle to apply to `WebKitSettings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureToggle {
    pub identifier: &'static str,
    pub enabled: bool,
}

/// Pure decision produced by [`plan_feature_toggles`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresentationPlan {
    /// Skipped because `BRULION_WEBKIT_DISABLE_PRESENTATION_TUNING` is truthy.
    DisabledByEnv,
    /// Skipped cleanly because runtime WebKitGTK is older than 2.42.
    UnsupportedVersion(WebKitVersion),
    /// Feature toggles to apply on this WebKitGTK runtime.
    Apply(Vec<FeatureToggle>),
}

/// Outcome of attempting to apply presentation settings to a live `WebKitSettings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    DisabledByEnv,
    UnsupportedVersion(WebKitVersion),
    MissingSymbols,
    Applied {
        version: WebKitVersion,
        applied: Vec<FeatureToggle>,
        missing_features: Vec<&'static str>,
    },
}

/// Resolves which WebKitGTK features should be toggled for `version` and `env`.
pub fn plan_feature_toggles(version: WebKitVersion, env: PresentationEnv) -> PresentationPlan {
    if env.disable_tuning {
        return PresentationPlan::DisabledByEnv;
    }
    if !version.supports_feature_api() {
        return PresentationPlan::UnsupportedVersion(version);
    }
    let mut toggles = Vec::with_capacity(2);
    if !env.cap_60fps {
        toggles.push(FeatureToggle {
            identifier: FEATURE_PREFER_60FPS,
            enabled: false,
        });
    }
    if !env.disable_compositing {
        toggles.push(FeatureToggle {
            identifier: FEATURE_ACCELERATED_FIXED_POSITION,
            enabled: true,
        });
    }
    PresentationPlan::Apply(toggles)
}

/// Applies presentation configuration to the main window during setup (no-op off Linux).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    if let Some(main) = app.get_webview_window(crate::tray::MAIN_WINDOW) {
        configure_webview(&main);
    }
}

/// Configures high-refresh-rate and safe compositing presentation settings on a Brulion app
/// window on Linux (skips isolated external `code-preview-*` windows; no-op off Linux).
pub fn configure_webview<R: Runtime>(window: &WebviewWindow<R>) {
    if !crate::webview_memory::is_app_webview_window(window.label()) {
        return;
    }
    #[cfg(target_os = "linux")]
    linux::configure(window);
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod linux {
    use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
    use std::sync::OnceLock;

    use gtk::glib::object::ObjectType;
    use tauri::{Runtime, WebviewWindow};
    use webkit2gtk::{Settings, WebViewExt};

    use super::{
        ApplyOutcome, PresentationEnv, PresentationPlan, WebKitVersion, plan_feature_toggles,
    };

    type GetVersionFn = unsafe extern "C" fn() -> c_uint;
    type GetAllFeaturesFn = unsafe extern "C" fn() -> *mut c_void;
    type FeatureListGetLengthFn = unsafe extern "C" fn(*mut c_void) -> usize;
    type FeatureListGetFn = unsafe extern "C" fn(*mut c_void, usize) -> *mut c_void;
    type FeatureListUnrefFn = unsafe extern "C" fn(*mut c_void);
    type FeatureGetIdentifierFn = unsafe extern "C" fn(*mut c_void) -> *const c_char;
    type SettingsSetFeatureEnabledFn = unsafe extern "C" fn(*mut c_void, *mut c_void, c_int);
    type SettingsGetFeatureEnabledFn = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;
    #[cfg(test)]
    type SettingsNewFn = unsafe extern "C" fn() -> *mut c_void;

    pub(super) struct FeatureApi {
        pub(super) get_all_features: GetAllFeaturesFn,
        pub(super) list_get_length: FeatureListGetLengthFn,
        pub(super) list_get: FeatureListGetFn,
        pub(super) list_unref: FeatureListUnrefFn,
        pub(super) feature_get_identifier: FeatureGetIdentifierFn,
        pub(super) set_feature_enabled: SettingsSetFeatureEnabledFn,
        pub(super) get_feature_enabled: SettingsGetFeatureEnabledFn,
    }

    struct WebKitRuntime {
        /// Kept alive for the lifetime of the process so GLib/WebKitGTK GTypes and bmalloc state
        /// are never `dlclose()`d.
        #[cfg_attr(not(test), allow(dead_code))]
        library: libloading::Library,
        version: WebKitVersion,
        feature_api: Option<FeatureApi>,
    }

    // SAFETY: `WebKitRuntime` holds a process-lifetime `dlopen` handle and plain C function
    // pointers; it is initialized once via `OnceLock` and never mutated or unloaded.
    unsafe impl Send for WebKitRuntime {}
    // SAFETY: see above — all stored function pointers and version integers are immutable.
    unsafe impl Sync for WebKitRuntime {}

    static WEBKIT_RUNTIME: OnceLock<Option<WebKitRuntime>> = OnceLock::new();

    fn open_webkit_library() -> Option<libloading::Library> {
        // SAFETY: `Library::this()` calls `dlopen(NULL, RTLD_LAZY)` to search symbols already
        // linked into this process (including `libwebkit2gtk-4.1.so.0` via `DT_NEEDED`/`RUNPATH`,
        // working on NixOS even when `LD_LIBRARY_PATH` is unset).
        let this: libloading::Library = libloading::os::unix::Library::this().into();
        // SAFETY: probing for a C function symbol without calling it does not dereference memory.
        let has_version =
            unsafe { this.get::<GetVersionFn>(b"webkit_get_major_version\0") }.is_ok();
        if has_version {
            return Some(this);
        }
        // Fallback for unit-test binaries linked with `--as-needed` where `libwebkit2gtk-4.1.so.0`
        // is not yet mapped. Pass `RTLD_NODELETE` so GLib/WebKitGTK GTypes are never unloaded.
        const RTLD_LAZY: c_int = 0x00001;
        const RTLD_NODELETE: c_int = 0x01000;
        // SAFETY: loads the same WebKitGTK 4.1 SONAME linked by `webkit2gtk` with `RTLD_NODELETE`.
        unsafe {
            libloading::os::unix::Library::open(
                Some("libwebkit2gtk-4.1.so.0"),
                RTLD_LAZY | RTLD_NODELETE,
            )
        }
        .ok()
        .map(Into::into)
    }

    fn runtime() -> Option<&'static WebKitRuntime> {
        WEBKIT_RUNTIME
            .get_or_init(|| {
                let library = open_webkit_library()?;
                // SAFETY: version getters take no arguments and return unsigned integers.
                let version = unsafe {
                    let major = *library
                        .get::<GetVersionFn>(b"webkit_get_major_version\0")
                        .ok()?;
                    let minor = *library
                        .get::<GetVersionFn>(b"webkit_get_minor_version\0")
                        .ok()?;
                    let micro = *library
                        .get::<GetVersionFn>(b"webkit_get_micro_version\0")
                        .ok()?;
                    WebKitVersion::new(major(), minor(), micro())
                };
                // SAFETY: resolving optional 2.42+ function symbols by exact C signature; every
                // symbol below was introduced in WebKitGTK 2.42 (avoiding 2.54-only symbols such
                // as `webkit_feature_list_find`).
                let feature_api = unsafe {
                    Some(FeatureApi {
                        get_all_features: *library
                            .get::<GetAllFeaturesFn>(b"webkit_settings_get_all_features\0")
                            .ok()?,
                        list_get_length: *library
                            .get::<FeatureListGetLengthFn>(b"webkit_feature_list_get_length\0")
                            .ok()?,
                        list_get: *library
                            .get::<FeatureListGetFn>(b"webkit_feature_list_get\0")
                            .ok()?,
                        list_unref: *library
                            .get::<FeatureListUnrefFn>(b"webkit_feature_list_unref\0")
                            .ok()?,
                        feature_get_identifier: *library
                            .get::<FeatureGetIdentifierFn>(b"webkit_feature_get_identifier\0")
                            .ok()?,
                        set_feature_enabled: *library
                            .get::<SettingsSetFeatureEnabledFn>(
                                b"webkit_settings_set_feature_enabled\0",
                            )
                            .ok()?,
                        get_feature_enabled: *library
                            .get::<SettingsGetFeatureEnabledFn>(
                                b"webkit_settings_get_feature_enabled\0",
                            )
                            .ok()?,
                    })
                };
                Some(WebKitRuntime {
                    library,
                    version,
                    feature_api,
                })
            })
            .as_ref()
    }

    pub fn runtime_webkit_version() -> Option<WebKitVersion> {
        runtime().map(|rt| rt.version)
    }

    struct FeatureListGuard {
        list: *mut c_void,
        unref: FeatureListUnrefFn,
    }

    impl Drop for FeatureListGuard {
        fn drop(&mut self) {
            if !self.list.is_null() {
                // SAFETY: `self.list` is an owned `WebKitFeatureList*` from
                // `webkit_settings_get_all_features`; `webkit_feature_list_unref` is MT-safe.
                unsafe { (self.unref)(self.list) };
            }
        }
    }

    /// Queries whether `identifier` is enabled on raw `WebKitSettings*` using an explicit
    /// [`FeatureApi`] table.
    ///
    /// # Safety
    /// When `raw_settings` is non-null, it and every function pointer in `api` must satisfy the
    /// WebKitGTK `WebKitFeature` C ABI contract.
    pub(super) unsafe fn query_raw_feature_enabled_with_api(
        api: &FeatureApi,
        raw_settings: *mut c_void,
        identifier: &str,
    ) -> Option<bool> {
        if raw_settings.is_null() {
            return None;
        }
        // SAFETY: caller guarantees `api` and `raw_settings` obey the `WebKitFeature` C ABI;
        // `FeatureListGuard` guarantees `list_unref` is called even on early return or panic.
        unsafe {
            let list = (api.get_all_features)();
            if list.is_null() {
                return None;
            }
            let _guard = FeatureListGuard {
                list,
                unref: api.list_unref,
            };
            let n = (api.list_get_length)(list);
            for i in 0..n {
                let feature = (api.list_get)(list, i);
                if feature.is_null() {
                    continue;
                }
                let id_ptr = (api.feature_get_identifier)(feature);
                if id_ptr.is_null() {
                    continue;
                }
                if CStr::from_ptr(id_ptr).to_str().ok() == Some(identifier) {
                    return Some((api.get_feature_enabled)(raw_settings, feature) != 0);
                }
            }
            None
        }
    }

    /// Queries whether `identifier` is enabled on raw `WebKitSettings*`.
    ///
    /// # Safety
    /// `raw_settings` must be a valid non-null `WebKitSettings*` (or null, which returns `None`).
    pub(super) unsafe fn query_raw_feature_enabled(
        raw_settings: *mut c_void,
        identifier: &str,
    ) -> Option<bool> {
        if raw_settings.is_null() {
            return None;
        }
        let api = runtime()?.feature_api.as_ref()?;
        // SAFETY: `runtime()` holds validated process-lifetime 2.42+ function pointers and
        // caller guarantees `raw_settings` is a valid `WebKitSettings*`.
        unsafe { query_raw_feature_enabled_with_api(api, raw_settings, identifier) }
    }

    pub fn query_feature_enabled(settings: &Settings, identifier: &str) -> Option<bool> {
        let raw_settings = settings.as_ptr().cast::<c_void>();
        // SAFETY: `settings` is a live `webkit2gtk::Settings` GObject.
        unsafe { query_raw_feature_enabled(raw_settings, identifier) }
    }

    /// Core feature-matching and toggling loop parameterized by a lazy [`FeatureApi`] resolver
    /// so `runtime()` is not touched when tuning is skipped or `raw_settings` is null, and unit
    /// tests can drive the exact loop deterministically without a live GTK display.
    ///
    /// # Safety
    /// When `raw_settings` is non-null and `resolve_api` returns `Some(api)`, `raw_settings` and
    /// every function pointer in `api` must satisfy the WebKitGTK `WebKitFeature` C ABI contract.
    unsafe fn apply_to_raw_settings_lazy<'a, F>(
        resolve_api: F,
        raw_settings: *mut c_void,
        version: WebKitVersion,
        env: PresentationEnv,
    ) -> ApplyOutcome
    where
        F: FnOnce() -> Option<&'a FeatureApi>,
    {
        let toggles = match plan_feature_toggles(version, env) {
            PresentationPlan::DisabledByEnv => return ApplyOutcome::DisabledByEnv,
            PresentationPlan::UnsupportedVersion(ver) => {
                return ApplyOutcome::UnsupportedVersion(ver);
            }
            PresentationPlan::Apply(toggles) => toggles,
        };
        if toggles.is_empty() {
            return ApplyOutcome::Applied {
                version,
                applied: Vec::new(),
                missing_features: Vec::new(),
            };
        }
        if raw_settings.is_null() {
            return ApplyOutcome::MissingSymbols;
        }
        let Some(api) = resolve_api() else {
            return ApplyOutcome::MissingSymbols;
        };
        // SAFETY: caller guarantees `api` holds validated WebKitGTK 2.42+ function pointers,
        // `raw_settings` is a valid `WebKitSettings*`, and `FeatureListGuard` ensures
        // `list_unref` runs on all exit paths.
        unsafe {
            let list = (api.get_all_features)();
            if list.is_null() {
                return ApplyOutcome::MissingSymbols;
            }
            let _guard = FeatureListGuard {
                list,
                unref: api.list_unref,
            };
            let n = (api.list_get_length)(list);
            let mut matched = vec![false; toggles.len()];
            let mut matched_count = 0usize;

            for i in 0..n {
                let feature = (api.list_get)(list, i);
                if feature.is_null() {
                    continue;
                }
                let id_ptr = (api.feature_get_identifier)(feature);
                if id_ptr.is_null() {
                    continue;
                }
                let Ok(ident) = CStr::from_ptr(id_ptr).to_str() else {
                    continue;
                };
                for (idx, toggle) in toggles.iter().enumerate() {
                    if !matched[idx] && toggle.identifier == ident {
                        (api.set_feature_enabled)(
                            raw_settings,
                            feature,
                            c_int::from(toggle.enabled),
                        );
                        matched[idx] = true;
                        matched_count += 1;
                    }
                }
                if matched_count == toggles.len() {
                    break;
                }
            }

            let applied = toggles
                .iter()
                .enumerate()
                .filter_map(|(idx, toggle)| matched[idx].then_some(*toggle))
                .collect();
            let missing_features = toggles
                .iter()
                .enumerate()
                .filter_map(|(idx, toggle)| (!matched[idx]).then_some(toggle.identifier))
                .collect();

            ApplyOutcome::Applied {
                version,
                applied,
                missing_features,
            }
        }
    }

    /// Applies feature toggles to a raw `WebKitSettings*` using an explicit [`FeatureApi`] table.
    ///
    /// # Safety
    /// When `api` is `Some` and `raw_settings` is non-null, `raw_settings` and every function
    /// pointer in `api` must satisfy the WebKitGTK `WebKitFeature` C ABI contract.
    #[cfg(test)]
    pub(super) unsafe fn apply_to_raw_settings_with_api(
        api: Option<&FeatureApi>,
        raw_settings: *mut c_void,
        version: WebKitVersion,
        env: PresentationEnv,
    ) -> ApplyOutcome {
        // SAFETY: delegated directly to `apply_to_raw_settings_lazy` with identical invariants.
        unsafe { apply_to_raw_settings_lazy(|| api, raw_settings, version, env) }
    }

    /// Applies feature toggles to a raw `WebKitSettings*`.
    ///
    /// # Safety
    /// `raw_settings` must be a valid non-null `WebKitSettings*` (or null, which returns
    /// [`ApplyOutcome::MissingSymbols`]).
    pub(super) unsafe fn apply_to_raw_settings_for_version(
        raw_settings: *mut c_void,
        version: WebKitVersion,
        env: PresentationEnv,
    ) -> ApplyOutcome {
        // SAFETY: `runtime()` returns validated process-lifetime 2.42+ function pointers and
        // caller guarantees `raw_settings` is valid or null.
        unsafe {
            apply_to_raw_settings_lazy(
                || runtime().and_then(|rt| rt.feature_api.as_ref()),
                raw_settings,
                version,
                env,
            )
        }
    }

    pub(super) fn configure<R: Runtime>(window: &WebviewWindow<R>) {
        let label = window.label().to_owned();
        let env = PresentationEnv::from_process();
        let queued = window.with_webview(move |platform| {
            let Some(settings) = WebViewExt::settings(&platform.inner()) else {
                log::warn!("webview presentation ({label}): WebKitSettings unavailable");
                return;
            };
            match apply_to_settings(&settings, env) {
                ApplyOutcome::DisabledByEnv => {
                    log::debug!(
                        "webview presentation ({label}): skipped via {}=1",
                        super::ENV_DISABLE_PRESENTATION_TUNING
                    );
                }
                ApplyOutcome::UnsupportedVersion(version) => {
                    log::debug!(
                        "webview presentation ({label}): WebKitGTK {version} < {}, skipping 2.42+ feature toggles",
                        WebKitVersion::MIN_FEATURE_API
                    );
                }
                ApplyOutcome::MissingSymbols => {
                    log::debug!(
                        "webview presentation ({label}): WebKitGTK 2.42+ feature symbols unavailable, keeping defaults"
                    );
                }
                ApplyOutcome::Applied {
                    version,
                    applied,
                    missing_features,
                } => {
                    log::debug!(
                        "webview presentation ({label}): WebKitGTK {version} applied={applied:?} missing={missing_features:?}"
                    );
                }
            }
        });
        if let Err(err) = queued {
            log::warn!(
                "cannot configure webview presentation for {}: {err}",
                window.label()
            );
        }
    }

    pub fn apply_to_settings_for_version(
        settings: &Settings,
        version: WebKitVersion,
        env: PresentationEnv,
    ) -> ApplyOutcome {
        let raw_settings = settings.as_ptr().cast::<c_void>();
        // SAFETY: `settings` is a live `webkit2gtk::Settings` GObject.
        unsafe { apply_to_raw_settings_for_version(raw_settings, version, env) }
    }

    pub fn apply_to_settings(settings: &Settings, env: PresentationEnv) -> ApplyOutcome {
        let Some(version) = runtime_webkit_version() else {
            return ApplyOutcome::MissingSymbols;
        };
        apply_to_settings_for_version(settings, version, env)
    }

    #[cfg(test)]
    static WEBKIT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(test)]
    pub(super) fn lock_webkit_for_test() -> std::sync::MutexGuard<'static, ()> {
        WEBKIT_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub(super) fn enumerate_live_feature_identifiers() -> Option<Vec<String>> {
        let api = runtime()?.feature_api.as_ref()?;
        // SAFETY: `runtime()` holds validated process-lifetime WebKitGTK 2.42+ function pointers;
        // `FeatureListGuard` guarantees `webkit_feature_list_unref` runs on all exit paths.
        unsafe {
            let list = (api.get_all_features)();
            if list.is_null() {
                return None;
            }
            let _guard = FeatureListGuard {
                list,
                unref: api.list_unref,
            };
            let n = (api.list_get_length)(list);
            let mut identifiers = Vec::with_capacity(n);
            for i in 0..n {
                let feature = (api.list_get)(list, i);
                if feature.is_null() {
                    continue;
                }
                let id_ptr = (api.feature_get_identifier)(feature);
                if id_ptr.is_null() {
                    continue;
                }
                if let Ok(ident) = CStr::from_ptr(id_ptr).to_str() {
                    identifiers.push(ident.to_owned());
                }
            }
            Some(identifiers)
        }
    }

    /// Returns `true` only when a display server (`DISPLAY` or `WAYLAND_DISPLAY`) is present and
    /// GTK3 can initialize against it.
    ///
    /// On WebKitGTK 2.48+, `webkit_settings_new()` touches GTK3's `GtkStyleContext` and aborts
    /// (`Gtk-ERROR` / `SIGTRAP` or `SIGSEGV`) if no display connection exists.
    #[cfg(test)]
    pub(super) fn has_live_display_for_test() -> bool {
        let has_display_env = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        if !has_display_env {
            return false;
        }
        // SAFETY: `gtk_init_check(NULL, NULL)` is idempotent, accepts null pointers, returns
        // `FALSE` cleanly if the display cannot be opened, and callers hold `WEBKIT_TEST_LOCK`.
        unsafe { gtk::ffi::gtk_init_check(std::ptr::null_mut(), std::ptr::null_mut()) != 0 }
    }

    #[cfg(test)]
    pub(super) struct OwnedTestSettings {
        raw: *mut c_void,
    }

    #[cfg(test)]
    impl OwnedTestSettings {
        /// Allocates a live `WebKitSettings` GObject when a GTK display connection is available.
        /// Returns `None` on headless runners (neither `DISPLAY` nor `WAYLAND_DISPLAY`, or when
        /// `gtk_init_check` fails) so callers skip live `WebKitSettings` mutation cleanly instead
        /// of crashing inside GTK3's `GtkStyleContext`.
        pub(super) fn try_new() -> Option<Self> {
            if !has_live_display_for_test() {
                return None;
            }
            let rt = runtime().expect("libwebkit2gtk-4.1 must be loaded");
            // SAFETY: `has_live_display_for_test()` verified GTK3 initialized a display
            // connection; `webkit_settings_new` returns a fresh owned `WebKitSettings*` released
            // via `g_object_unref` in `Drop`.
            let raw = unsafe {
                let ctor = *rt
                    .library
                    .get::<SettingsNewFn>(b"webkit_settings_new\0")
                    .expect("webkit_settings_new symbol must exist");
                ctor()
            };
            assert!(!raw.is_null(), "webkit_settings_new returned null");
            Some(Self { raw })
        }

        pub(super) fn query(&self, identifier: &str) -> Option<bool> {
            // SAFETY: `self.raw` is a live owned `WebKitSettings*`.
            unsafe { query_raw_feature_enabled(self.raw, identifier) }
        }

        pub(super) fn apply(&self, env: PresentationEnv) -> ApplyOutcome {
            let Some(version) = runtime_webkit_version() else {
                return ApplyOutcome::MissingSymbols;
            };
            self.apply_for_version(version, env)
        }

        pub(super) fn apply_for_version(
            &self,
            version: WebKitVersion,
            env: PresentationEnv,
        ) -> ApplyOutcome {
            // SAFETY: `self.raw` is a live owned `WebKitSettings*`.
            unsafe { apply_to_raw_settings_for_version(self.raw, version, env) }
        }
    }

    #[cfg(test)]
    impl Drop for OwnedTestSettings {
        fn drop(&mut self) {
            if !self.raw.is_null() {
                // SAFETY: `self.raw` holds a full GObject reference from `webkit_settings_new`.
                unsafe {
                    gtk::glib::gobject_ffi::g_object_unref(self.raw.cast());
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{
    apply_to_settings, apply_to_settings_for_version, query_feature_enabled, runtime_webkit_version,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_truthy_flag_accepts_expected_values_only() {
        for truthy in ["1", "true", "TRUE", "True", " on ", "YES", "yes\n"] {
            assert!(
                parse_truthy_flag(Some(truthy)),
                "expected truthy: {truthy:?}"
            );
        }
        for falsy in [
            None,
            Some(""),
            Some("   "),
            Some("0"),
            Some("false"),
            Some("off"),
            Some("no"),
            Some("2"),
        ] {
            assert!(!parse_truthy_flag(falsy), "expected falsy: {falsy:?}");
        }
    }

    #[test]
    fn plan_feature_toggles_disables_60fps_cap_and_enables_fixed_compositing_on_2_42_plus() {
        for version in [
            WebKitVersion::new(2, 42, 0),
            WebKitVersion::new(2, 44, 2),
            WebKitVersion::new(2, 54, 2),
            WebKitVersion::new(2, 54, 3),
            WebKitVersion::new(3, 0, 0),
        ] {
            assert!(version.supports_feature_api(), "version {version}");
            assert_eq!(
                plan_feature_toggles(version, PresentationEnv::default()),
                PresentationPlan::Apply(vec![
                    FeatureToggle {
                        identifier: FEATURE_PREFER_60FPS,
                        enabled: false,
                    },
                    FeatureToggle {
                        identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                        enabled: true,
                    },
                ]),
                "version {version}"
            );
        }
    }

    #[test]
    fn plan_feature_toggles_falls_back_gracefully_below_2_42() {
        for version in [
            WebKitVersion::new(2, 20, 0),
            WebKitVersion::new(2, 40, 9),
            WebKitVersion::new(2, 41, 99),
            WebKitVersion::new(1, 99, 0),
        ] {
            assert!(!version.supports_feature_api(), "version {version}");
            assert_eq!(
                plan_feature_toggles(version, PresentationEnv::default()),
                PresentationPlan::UnsupportedVersion(version),
                "version {version}"
            );
        }
    }

    #[test]
    fn plan_feature_toggles_respects_env_overrides() {
        let v = WebKitVersion::new(2, 54, 3);

        let disable_all = PresentationEnv::from_lookup(|k| {
            (k == ENV_DISABLE_PRESENTATION_TUNING).then(|| "1".to_owned())
        });
        assert_eq!(
            plan_feature_toggles(v, disable_all),
            PresentationPlan::DisabledByEnv
        );

        let cap_60 =
            PresentationEnv::from_lookup(|k| (k == ENV_CAP_60FPS).then(|| "true".to_owned()));
        assert_eq!(
            plan_feature_toggles(v, cap_60),
            PresentationPlan::Apply(vec![FeatureToggle {
                identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                enabled: true,
            }])
        );

        let no_compositing = PresentationEnv::from_lookup(|k| {
            (k == ENV_WEBKIT_DISABLE_COMPOSITING_MODE).then(|| "1".to_owned())
        });
        assert_eq!(
            plan_feature_toggles(v, no_compositing),
            PresentationPlan::Apply(vec![FeatureToggle {
                identifier: FEATURE_PREFER_60FPS,
                enabled: false,
            }])
        );

        let cap_and_no_comp = PresentationEnv {
            cap_60fps: true,
            disable_tuning: false,
            disable_compositing: true,
        };
        assert_eq!(
            plan_feature_toggles(v, cap_and_no_comp),
            PresentationPlan::Apply(vec![])
        );
    }

    #[test]
    fn every_app_window_builder_configures_presentation() {
        let platform_src = include_str!("platform_desktop.rs");
        for fn_name in [
            "fn build_quick_capture_window",
            "pub fn open_tray_calendar_window",
            "pub fn desktop_open_page_window",
        ] {
            let start = platform_src
                .find(fn_name)
                .unwrap_or_else(|| panic!("missing {fn_name} in platform_desktop.rs"));
            let snippet = &platform_src[start..platform_src.len().min(start + 2200)];
            assert!(
                snippet.contains("webview_presentation::configure_webview("),
                "{fn_name} must call webview_presentation::configure_webview(&win)"
            );
        }

        let lib_src = include_str!("lib.rs");
        assert!(
            lib_src.contains("webview_presentation::configure_webview(")
                || lib_src.contains("webview_presentation::setup("),
            "src-tauri/src/lib.rs must wire webview_presentation for the main window"
        );
    }

    #[cfg(target_os = "linux")]
    #[allow(unsafe_code)]
    mod fake_feature_api {
        use std::cell::Cell;
        use std::ffi::{c_char, c_int, c_void};
        use std::ptr;

        use super::linux::FeatureApi;

        pub(super) struct FakeFeatureEntry {
            is_null_feature: bool,
            /// Nul-terminated identifier bytes (`None` simulates a null identifier pointer).
            identifier_bytes: Option<Vec<u8>>,
            slot_index: Option<usize>,
        }

        impl FakeFeatureEntry {
            pub(super) fn null_feature() -> Self {
                Self {
                    is_null_feature: true,
                    identifier_bytes: None,
                    slot_index: None,
                }
            }

            pub(super) fn null_identifier() -> Self {
                Self {
                    is_null_feature: false,
                    identifier_bytes: None,
                    slot_index: None,
                }
            }

            pub(super) fn invalid_utf8() -> Self {
                Self {
                    is_null_feature: false,
                    identifier_bytes: Some(vec![0xff, 0xfe, 0x00]),
                    slot_index: None,
                }
            }

            pub(super) fn named(identifier: &str, slot_index: usize) -> Self {
                let mut bytes = identifier.as_bytes().to_vec();
                bytes.push(0);
                Self {
                    is_null_feature: false,
                    identifier_bytes: Some(bytes),
                    slot_index: Some(slot_index),
                }
            }
        }

        pub(super) struct FakeFeatureList {
            entries: Vec<FakeFeatureEntry>,
            return_null_list: bool,
            get_all_calls: Cell<usize>,
            unref_calls: Cell<usize>,
        }

        impl FakeFeatureList {
            pub(super) fn new(entries: Vec<FakeFeatureEntry>) -> Self {
                Self {
                    entries,
                    return_null_list: false,
                    get_all_calls: Cell::new(0),
                    unref_calls: Cell::new(0),
                }
            }

            pub(super) fn returning_null() -> Self {
                Self {
                    entries: Vec::new(),
                    return_null_list: true,
                    get_all_calls: Cell::new(0),
                    unref_calls: Cell::new(0),
                }
            }

            pub(super) fn get_all_calls(&self) -> usize {
                self.get_all_calls.get()
            }

            pub(super) fn unref_calls(&self) -> usize {
                self.unref_calls.get()
            }
        }

        pub(super) struct FakeSettings {
            pub(super) states: Vec<bool>,
            pub(super) set_calls: Vec<(usize, bool)>,
        }

        impl FakeSettings {
            pub(super) fn new(states: Vec<bool>) -> Self {
                Self {
                    states,
                    set_calls: Vec::new(),
                }
            }

            pub(super) fn as_raw_mut(&mut self) -> *mut c_void {
                std::ptr::from_mut(self).cast::<c_void>()
            }
        }

        thread_local! {
            static ACTIVE_LIST: Cell<*const FakeFeatureList> = const { Cell::new(ptr::null()) };
        }

        struct ActiveListGuard {
            previous: *const FakeFeatureList,
        }

        impl Drop for ActiveListGuard {
            fn drop(&mut self) {
                ACTIVE_LIST.with(|cell| cell.set(self.previous));
            }
        }

        pub(super) fn with_list<R>(list: &FakeFeatureList, f: impl FnOnce(&FeatureApi) -> R) -> R {
            let previous = ACTIVE_LIST.with(|cell| cell.replace(std::ptr::from_ref(list)));
            let _guard = ActiveListGuard { previous };
            let api = FeatureApi {
                get_all_features: fake_get_all_features,
                list_get_length: fake_list_get_length,
                list_get: fake_list_get,
                list_unref: fake_list_unref,
                feature_get_identifier: fake_feature_get_identifier,
                set_feature_enabled: fake_set_feature_enabled,
                get_feature_enabled: fake_get_feature_enabled,
            };
            f(&api)
        }

        unsafe extern "C" fn fake_get_all_features() -> *mut c_void {
            let ptr = ACTIVE_LIST.with(Cell::get);
            assert!(
                !ptr.is_null(),
                "fake_get_all_features called without active list"
            );
            // SAFETY: `ptr` points to a live `FakeFeatureList` pinned on the caller's stack for
            // the duration of `with_list`.
            let list = unsafe { &*ptr };
            list.get_all_calls.set(list.get_all_calls.get() + 1);
            if list.return_null_list {
                ptr::null_mut()
            } else {
                ptr.cast_mut().cast::<c_void>()
            }
        }

        unsafe extern "C" fn fake_list_get_length(list: *mut c_void) -> usize {
            assert!(!list.is_null());
            // SAFETY: `list` came from `fake_get_all_features`.
            unsafe { &*list.cast::<FakeFeatureList>() }.entries.len()
        }

        unsafe extern "C" fn fake_list_get(list: *mut c_void, index: usize) -> *mut c_void {
            assert!(!list.is_null());
            // SAFETY: `list` came from `fake_get_all_features` and `entries` is immutable during
            // `with_list`.
            let entry = &unsafe { &*list.cast::<FakeFeatureList>() }.entries[index];
            if entry.is_null_feature {
                ptr::null_mut()
            } else {
                std::ptr::from_ref(entry).cast_mut().cast::<c_void>()
            }
        }

        unsafe extern "C" fn fake_list_unref(list: *mut c_void) {
            assert!(
                !list.is_null(),
                "FeatureListGuard must never unref a null list"
            );
            // SAFETY: `list` came from `fake_get_all_features`.
            let list = unsafe { &*list.cast::<FakeFeatureList>() };
            list.unref_calls.set(list.unref_calls.get() + 1);
        }

        unsafe extern "C" fn fake_feature_get_identifier(feature: *mut c_void) -> *const c_char {
            assert!(!feature.is_null());
            // SAFETY: `feature` points to a `FakeFeatureEntry` owned by the active list.
            let entry = unsafe { &*feature.cast::<FakeFeatureEntry>() };
            match entry.identifier_bytes.as_deref() {
                Some(bytes) => bytes.as_ptr().cast::<c_char>(),
                None => ptr::null(),
            }
        }

        unsafe extern "C" fn fake_set_feature_enabled(
            settings: *mut c_void,
            feature: *mut c_void,
            enabled: c_int,
        ) {
            assert!(!settings.is_null() && !feature.is_null());
            // SAFETY: `settings` is a live `FakeSettings` and `feature` is a live named entry.
            let settings = unsafe { &mut *settings.cast::<FakeSettings>() };
            // SAFETY: `feature` points to a `FakeFeatureEntry` owned by the active list.
            let entry = unsafe { &*feature.cast::<FakeFeatureEntry>() };
            let slot = entry
                .slot_index
                .expect("named feature must have slot index");
            let flag = enabled != 0;
            settings.states[slot] = flag;
            settings.set_calls.push((slot, flag));
        }

        unsafe extern "C" fn fake_get_feature_enabled(
            settings: *mut c_void,
            feature: *mut c_void,
        ) -> c_int {
            assert!(!settings.is_null() && !feature.is_null());
            // SAFETY: `settings` is a live `FakeSettings` and `feature` is a live named entry.
            let settings = unsafe { &*settings.cast::<FakeSettings>() };
            // SAFETY: `feature` points to a `FakeFeatureEntry` owned by the active list.
            let entry = unsafe { &*feature.cast::<FakeFeatureEntry>() };
            let slot = entry
                .slot_index
                .expect("named feature must have slot index");
            c_int::from(settings.states[slot])
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[allow(unsafe_code)]
    fn feature_api_applies_default_toggles_and_unrefs_list_once() {
        use fake_feature_api::{FakeFeatureEntry, FakeFeatureList, FakeSettings, with_list};

        let version = WebKitVersion::new(2, 50, 1);
        let list = FakeFeatureList::new(vec![
            FakeFeatureEntry::named(FEATURE_PREFER_60FPS, 0),
            FakeFeatureEntry::named(FEATURE_ACCELERATED_FIXED_POSITION, 1),
            FakeFeatureEntry::named(FEATURE_LAYER_BASED_SVG_ENGINE, 2),
        ]);
        let mut settings = FakeSettings::new(vec![true, false, false]);

        with_list(&list, |api| {
            let outcome = unsafe {
                linux::apply_to_raw_settings_with_api(
                    Some(api),
                    settings.as_raw_mut(),
                    version,
                    PresentationEnv::default(),
                )
            };
            assert_eq!(
                outcome,
                ApplyOutcome::Applied {
                    version,
                    applied: vec![
                        FeatureToggle {
                            identifier: FEATURE_PREFER_60FPS,
                            enabled: false,
                        },
                        FeatureToggle {
                            identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                            enabled: true,
                        },
                    ],
                    missing_features: vec![],
                }
            );
            assert_eq!(list.get_all_calls(), 1);
            assert_eq!(
                list.unref_calls(),
                1,
                "FeatureListGuard must call list_unref exactly once"
            );
            assert_eq!(settings.states, vec![false, true, false]);
            assert_eq!(settings.set_calls, vec![(0, false), (1, true)]);

            assert_eq!(
                unsafe {
                    linux::query_raw_feature_enabled_with_api(
                        api,
                        settings.as_raw_mut(),
                        FEATURE_PREFER_60FPS,
                    )
                },
                Some(false)
            );
            assert_eq!(
                unsafe {
                    linux::query_raw_feature_enabled_with_api(
                        api,
                        settings.as_raw_mut(),
                        FEATURE_ACCELERATED_FIXED_POSITION,
                    )
                },
                Some(true)
            );
            assert_eq!(
                unsafe {
                    linux::query_raw_feature_enabled_with_api(
                        api,
                        settings.as_raw_mut(),
                        FEATURE_LAYER_BASED_SVG_ENGINE,
                    )
                },
                Some(false)
            );
            assert_eq!(
                list.unref_calls(),
                4,
                "each apply/query call must unref its WebKitFeatureList exactly once"
            );
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[allow(unsafe_code)]
    fn feature_api_records_missing_features_honestly() {
        use fake_feature_api::{FakeFeatureEntry, FakeFeatureList, FakeSettings, with_list};

        let version = WebKitVersion::new(2, 42, 0);

        // Partial match: only PreferPageRenderingUpdatesNear60FPS exists in the runtime.
        let partial_list = FakeFeatureList::new(vec![
            FakeFeatureEntry::named(FEATURE_PREFER_60FPS, 0),
            FakeFeatureEntry::named("SomeOtherFeature", 1),
        ]);
        let mut partial_settings = FakeSettings::new(vec![true, false]);
        with_list(&partial_list, |api| {
            let outcome = unsafe {
                linux::apply_to_raw_settings_with_api(
                    Some(api),
                    partial_settings.as_raw_mut(),
                    version,
                    PresentationEnv::default(),
                )
            };
            assert_eq!(
                outcome,
                ApplyOutcome::Applied {
                    version,
                    applied: vec![FeatureToggle {
                        identifier: FEATURE_PREFER_60FPS,
                        enabled: false,
                    }],
                    missing_features: vec![FEATURE_ACCELERATED_FIXED_POSITION],
                }
            );
            assert_eq!(partial_settings.states, vec![false, false]);
            assert_eq!(partial_list.unref_calls(), 1);
        });

        // Complete miss: neither target feature is present.
        let empty_list = FakeFeatureList::new(vec![FakeFeatureEntry::named("Unrelated", 0)]);
        let mut empty_settings = FakeSettings::new(vec![true]);
        with_list(&empty_list, |api| {
            let outcome = unsafe {
                linux::apply_to_raw_settings_with_api(
                    Some(api),
                    empty_settings.as_raw_mut(),
                    version,
                    PresentationEnv::default(),
                )
            };
            assert_eq!(
                outcome,
                ApplyOutcome::Applied {
                    version,
                    applied: vec![],
                    missing_features: vec![
                        FEATURE_PREFER_60FPS,
                        FEATURE_ACCELERATED_FIXED_POSITION,
                    ],
                }
            );
            assert_eq!(empty_settings.states, vec![true]);
            assert!(empty_settings.set_calls.is_empty());
            assert_eq!(empty_list.unref_calls(), 1);
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[allow(unsafe_code)]
    fn feature_api_handles_env_version_missing_symbols_and_null_pointers() {
        use std::ptr;

        use fake_feature_api::{FakeFeatureEntry, FakeFeatureList, FakeSettings, with_list};

        let v_new = WebKitVersion::new(2, 50, 0);
        let v_old = WebKitVersion::new(2, 40, 0);
        let list = FakeFeatureList::new(vec![
            FakeFeatureEntry::named(FEATURE_PREFER_60FPS, 0),
            FakeFeatureEntry::named(FEATURE_ACCELERATED_FIXED_POSITION, 1),
        ]);
        let mut settings = FakeSettings::new(vec![true, false]);

        with_list(&list, |api| {
            // DisabledByEnv must skip without invoking FFI.
            assert_eq!(
                unsafe {
                    linux::apply_to_raw_settings_with_api(
                        Some(api),
                        settings.as_raw_mut(),
                        v_new,
                        PresentationEnv {
                            cap_60fps: false,
                            disable_tuning: true,
                            disable_compositing: false,
                        },
                    )
                },
                ApplyOutcome::DisabledByEnv
            );

            // UnsupportedVersion (< 2.42) must skip without invoking FFI.
            assert_eq!(
                unsafe {
                    linux::apply_to_raw_settings_with_api(
                        Some(api),
                        settings.as_raw_mut(),
                        v_old,
                        PresentationEnv::default(),
                    )
                },
                ApplyOutcome::UnsupportedVersion(v_old)
            );

            // Empty toggle list (both overrides active) must succeed without touching FFI.
            assert_eq!(
                unsafe {
                    linux::apply_to_raw_settings_with_api(
                        Some(api),
                        settings.as_raw_mut(),
                        v_new,
                        PresentationEnv {
                            cap_60fps: true,
                            disable_tuning: false,
                            disable_compositing: true,
                        },
                    )
                },
                ApplyOutcome::Applied {
                    version: v_new,
                    applied: vec![],
                    missing_features: vec![],
                }
            );

            // Missing FeatureApi symbols must return MissingSymbols.
            assert_eq!(
                unsafe {
                    linux::apply_to_raw_settings_with_api(
                        None,
                        settings.as_raw_mut(),
                        v_new,
                        PresentationEnv::default(),
                    )
                },
                ApplyOutcome::MissingSymbols
            );

            // Null WebKitSettings* must return MissingSymbols for apply and None for query.
            assert_eq!(
                unsafe {
                    linux::apply_to_raw_settings_with_api(
                        Some(api),
                        ptr::null_mut(),
                        v_new,
                        PresentationEnv::default(),
                    )
                },
                ApplyOutcome::MissingSymbols
            );
            assert_eq!(
                unsafe {
                    linux::query_raw_feature_enabled_with_api(
                        api,
                        ptr::null_mut(),
                        FEATURE_PREFER_60FPS,
                    )
                },
                None
            );

            // None of the early-exit paths above should have called get_all_features or unref.
            assert_eq!(list.get_all_calls(), 0);
            assert_eq!(list.unref_calls(), 0);
            assert_eq!(settings.states, vec![true, false]);
            assert!(settings.set_calls.is_empty());
        });

        // Null WebKitFeatureList* returned by get_all_features must return MissingSymbols/None
        // and must NOT pass null to list_unref.
        let null_list = FakeFeatureList::returning_null();
        with_list(&null_list, |api| {
            assert_eq!(
                unsafe {
                    linux::apply_to_raw_settings_with_api(
                        Some(api),
                        settings.as_raw_mut(),
                        v_new,
                        PresentationEnv::default(),
                    )
                },
                ApplyOutcome::MissingSymbols
            );
            assert_eq!(
                unsafe {
                    linux::query_raw_feature_enabled_with_api(
                        api,
                        settings.as_raw_mut(),
                        FEATURE_PREFER_60FPS,
                    )
                },
                None
            );
            assert_eq!(null_list.get_all_calls(), 2);
            assert_eq!(null_list.unref_calls(), 0);
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[allow(unsafe_code)]
    fn feature_api_skips_null_entries_and_invalid_utf8_and_unrefs_once() {
        use fake_feature_api::{FakeFeatureEntry, FakeFeatureList, FakeSettings, with_list};

        let version = WebKitVersion::new(2, 54, 2);
        let list = FakeFeatureList::new(vec![
            FakeFeatureEntry::null_feature(),
            FakeFeatureEntry::null_identifier(),
            FakeFeatureEntry::invalid_utf8(),
            FakeFeatureEntry::named(FEATURE_PREFER_60FPS, 0),
            FakeFeatureEntry::null_feature(),
            FakeFeatureEntry::null_identifier(),
            FakeFeatureEntry::named(FEATURE_ACCELERATED_FIXED_POSITION, 1),
            FakeFeatureEntry::named(FEATURE_LAYER_BASED_SVG_ENGINE, 2),
        ]);
        let mut settings = FakeSettings::new(vec![true, false, false]);

        with_list(&list, |api| {
            let outcome = unsafe {
                linux::apply_to_raw_settings_with_api(
                    Some(api),
                    settings.as_raw_mut(),
                    version,
                    PresentationEnv::default(),
                )
            };
            assert_eq!(
                outcome,
                ApplyOutcome::Applied {
                    version,
                    applied: vec![
                        FeatureToggle {
                            identifier: FEATURE_PREFER_60FPS,
                            enabled: false,
                        },
                        FeatureToggle {
                            identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                            enabled: true,
                        },
                    ],
                    missing_features: vec![],
                }
            );
            assert_eq!(settings.states, vec![false, true, false]);
            assert_eq!(list.unref_calls(), 1);

            // Unknown feature (including Polish UTF-8) safely traverses null/invalid entries,
            // returns None, and unrefs once.
            assert_eq!(
                unsafe {
                    linux::query_raw_feature_enabled_with_api(
                        api,
                        settings.as_raw_mut(),
                        "NieistniejącaFunkcjaZażółć",
                    )
                },
                None
            );
            assert_eq!(list.unref_calls(), 2);
        });
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[allow(unsafe_code)]
    fn feature_api_honors_cap_60fps_and_disable_compositing_overrides() {
        use fake_feature_api::{FakeFeatureEntry, FakeFeatureList, FakeSettings, with_list};

        let version = WebKitVersion::new(2, 50, 1);
        let list = FakeFeatureList::new(vec![
            FakeFeatureEntry::named(FEATURE_PREFER_60FPS, 0),
            FakeFeatureEntry::named(FEATURE_ACCELERATED_FIXED_POSITION, 1),
        ]);

        // cap_60fps keeps 60 FPS cap at default `true` and only enables fixed-pos compositing.
        let mut s_cap = FakeSettings::new(vec![true, false]);
        with_list(&list, |api| {
            let outcome = unsafe {
                linux::apply_to_raw_settings_with_api(
                    Some(api),
                    s_cap.as_raw_mut(),
                    version,
                    PresentationEnv {
                        cap_60fps: true,
                        disable_tuning: false,
                        disable_compositing: false,
                    },
                )
            };
            assert_eq!(
                outcome,
                ApplyOutcome::Applied {
                    version,
                    applied: vec![FeatureToggle {
                        identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                        enabled: true,
                    }],
                    missing_features: vec![],
                }
            );
        });
        assert_eq!(s_cap.states, vec![true, true]);
        assert_eq!(s_cap.set_calls, vec![(1, true)]);

        // disable_compositing keeps fixed-pos at default `false` and only lifts 60 FPS cap.
        let mut s_nocomp = FakeSettings::new(vec![true, false]);
        with_list(&list, |api| {
            let outcome = unsafe {
                linux::apply_to_raw_settings_with_api(
                    Some(api),
                    s_nocomp.as_raw_mut(),
                    version,
                    PresentationEnv {
                        cap_60fps: false,
                        disable_tuning: false,
                        disable_compositing: true,
                    },
                )
            };
            assert_eq!(
                outcome,
                ApplyOutcome::Applied {
                    version,
                    applied: vec![FeatureToggle {
                        identifier: FEATURE_PREFER_60FPS,
                        enabled: false,
                    }],
                    missing_features: vec![],
                }
            );
        });
        assert_eq!(s_nocomp.states, vec![false, false]);
        assert_eq!(s_nocomp.set_calls, vec![(0, false)]);
        assert_eq!(list.unref_calls(), 2);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn live_webkitgtk_version_and_feature_enumeration_headless_safe() {
        let _guard = linux::lock_webkit_for_test();
        let version = runtime_webkit_version().expect("libwebkit2gtk-4.1 version must be readable");
        assert!(
            version.major >= 2,
            "unexpected WebKitGTK runtime version: {version}"
        );

        if !version.supports_feature_api() {
            return;
        }

        let features = linux::enumerate_live_feature_identifiers()
            .expect("WebKitGTK 2.42+ must expose webkit_settings_get_all_features()");
        assert!(
            !features.is_empty(),
            "WebKitGTK {version} feature list must not be empty"
        );
        assert!(
            features.iter().any(|id| id == FEATURE_PREFER_60FPS),
            "WebKitGTK {version} feature list must contain {FEATURE_PREFER_60FPS}"
        );
        assert!(
            features
                .iter()
                .any(|id| id == FEATURE_ACCELERATED_FIXED_POSITION),
            "WebKitGTK {version} feature list must contain {FEATURE_ACCELERATED_FIXED_POSITION}"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn live_webkitgtk_disables_60fps_cap_and_enables_fixed_compositing() {
        let _guard = linux::lock_webkit_for_test();
        let version = runtime_webkit_version().expect("libwebkit2gtk-4.1 version must be readable");
        let Some(settings) = linux::OwnedTestSettings::try_new() else {
            eprintln!(
                "skipping live WebKitSettings mutation test: no GTK display connection \
                 (DISPLAY/WAYLAND_DISPLAY unset or unavailable); headless FeatureApi and live \
                 feature-enumeration tests still verified"
            );
            return;
        };
        if !version.supports_feature_api() {
            // On Linux distros with WebKitGTK < 2.42, applying must fall back cleanly.
            assert_eq!(
                settings.apply(PresentationEnv::default()),
                ApplyOutcome::UnsupportedVersion(version)
            );
            return;
        }

        assert_eq!(
            settings.query(FEATURE_PREFER_60FPS),
            Some(true),
            "WebKitGTK {version} should default PreferPageRenderingUpdatesNear60FPS to true"
        );
        assert_eq!(
            settings.query(FEATURE_ACCELERATED_FIXED_POSITION),
            Some(false),
            "WebKitGTK {version} should default AcceleratedCompositingForFixedPosition to false"
        );

        let outcome = settings.apply(PresentationEnv::default());
        assert_eq!(
            outcome,
            ApplyOutcome::Applied {
                version,
                applied: vec![
                    FeatureToggle {
                        identifier: FEATURE_PREFER_60FPS,
                        enabled: false,
                    },
                    FeatureToggle {
                        identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                        enabled: true,
                    },
                ],
                missing_features: vec![],
            }
        );

        assert_eq!(
            settings.query(FEATURE_PREFER_60FPS),
            Some(false),
            "PreferPageRenderingUpdatesNear60FPS must be disabled after configure"
        );
        assert_eq!(
            settings.query(FEATURE_ACCELERATED_FIXED_POSITION),
            Some(true),
            "AcceleratedCompositingForFixedPosition must be enabled after configure"
        );
        assert_eq!(
            settings.query(FEATURE_LAYER_BASED_SVG_ENGINE),
            Some(false),
            "unstable LayerBasedSVGEngine must stay disabled by default"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn live_webkitgtk_honors_overrides_and_older_version_fallback() {
        let _guard = linux::lock_webkit_for_test();
        let Some(version) = runtime_webkit_version() else {
            return;
        };
        if !version.supports_feature_api() {
            return;
        }

        // 1. BRULION_WEBKIT_CAP_60FPS keeps 60 FPS cap enabled while still tuning fixed-pos.
        let Some(s_cap) = linux::OwnedTestSettings::try_new() else {
            eprintln!(
                "skipping live WebKitSettings overrides test: no GTK display connection \
                 (DISPLAY/WAYLAND_DISPLAY unset or unavailable); headless FeatureApi tests still \
                 verified"
            );
            return;
        };
        let out_cap = s_cap.apply(PresentationEnv {
            cap_60fps: true,
            disable_tuning: false,
            disable_compositing: false,
        });
        assert_eq!(
            out_cap,
            ApplyOutcome::Applied {
                version,
                applied: vec![FeatureToggle {
                    identifier: FEATURE_ACCELERATED_FIXED_POSITION,
                    enabled: true,
                }],
                missing_features: vec![],
            }
        );
        assert_eq!(s_cap.query(FEATURE_PREFER_60FPS), Some(true));
        assert_eq!(s_cap.query(FEATURE_ACCELERATED_FIXED_POSITION), Some(true));

        // 2. BRULION_WEBKIT_DISABLE_PRESENTATION_TUNING leaves all defaults untouched.
        let s_off = linux::OwnedTestSettings::try_new().expect("live display remained available");
        assert_eq!(
            s_off.apply(PresentationEnv {
                cap_60fps: false,
                disable_tuning: true,
                disable_compositing: false,
            }),
            ApplyOutcome::DisabledByEnv
        );
        assert_eq!(s_off.query(FEATURE_PREFER_60FPS), Some(true));
        assert_eq!(s_off.query(FEATURE_ACCELERATED_FIXED_POSITION), Some(false));

        // 3. WEBKIT_DISABLE_COMPOSITING_MODE skips compositing toggle, still lifts 60 FPS cap.
        let s_nocomp =
            linux::OwnedTestSettings::try_new().expect("live display remained available");
        let out_nocomp = s_nocomp.apply(PresentationEnv {
            cap_60fps: false,
            disable_tuning: false,
            disable_compositing: true,
        });
        assert_eq!(
            out_nocomp,
            ApplyOutcome::Applied {
                version,
                applied: vec![FeatureToggle {
                    identifier: FEATURE_PREFER_60FPS,
                    enabled: false,
                }],
                missing_features: vec![],
            }
        );
        assert_eq!(s_nocomp.query(FEATURE_PREFER_60FPS), Some(false));
        assert_eq!(
            s_nocomp.query(FEATURE_ACCELERATED_FIXED_POSITION),
            Some(false)
        );

        // 4. Older WebKitGTK (< 2.42) gracefully skips without touching settings or panicking.
        let s_old = linux::OwnedTestSettings::try_new().expect("live display remained available");
        let old_ver = WebKitVersion::new(2, 40, 5);
        assert_eq!(
            s_old.apply_for_version(old_ver, PresentationEnv::default()),
            ApplyOutcome::UnsupportedVersion(old_ver)
        );
        assert_eq!(s_old.query(FEATURE_PREFER_60FPS), Some(true));
        assert_eq!(s_old.query(FEATURE_ACCELERATED_FIXED_POSITION), Some(false));

        // 5. Unknown feature name (including Polish UTF-8) returns None without panicking.
        assert_eq!(s_old.query("NieistniejącaFunkcjaZażółć"), None);
    }
}
