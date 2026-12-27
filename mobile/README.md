# Brulion Mobile — Kotlin / Jetpack Compose Multiplatform (Phase 1)

Dedicated native mobile GUI for Android (and future iOS via Compose Multiplatform) following
`docs/DECISIONS.md` (2026-12-27), `DESIGN.md` (Nocny 2 / Papier 2), `docs/REDESIGN.md`, and
`docs/NATIVE-UI.md`.

Production `src-tauri/` and `web/` remain completely untouched until full parity is reached.

## Architecture

* **Pure-Blood Core (`libbrulion_blood.so`)** — handles all 217 non-crypto RPCs (vault, journal,
  pages, Markdown outliner, tasks, search, reminders, tags, graph) directly over C11 ABI.
* **Audited Rust Crypto/TLS TCB (`libbrulion_platform_ffi.so`, `contracts/brulion_ffi.h`)** —
  exclusively handles all 12 `encryption.*` and `lock.*` RPCs (ChaCha20-Poly1305 AEAD, Argon2id
  KDF, App Lock, and `rustls` TLS). Pure Blood fails closed (`delegate_rust_ffi`) on crypto RPCs.
* **Hybrid C11 JNI Bridge (`mobile/jni/brulion_mobile_jni.c`)** — compiles cleanly with
  `-std=c11 -Wall -Wextra -Werror -Wpedantic` against both `libbrulion_blood` and
  `libbrulion_platform_ffi`.
* **Shared Compose Multiplatform UI (`mobile/shared/`)** — Nocny 2 & Papier 2 palettes, Three
  Voices typography (`BrulionInter`, `BrulionLiterata`, `BrulionJetBrainsMono`), Phone (< 600 dp)
  and Tablet (>= 600 dp) shells, 60 dp floating 4-slot pill (`Journal`, `Tasks`, `Search`,
  `Agents`), single-column flat left drawer with fixed `E2EE / Theme / Settings` footer, right
  Inspector drawer + visible edge handle, live margin ticks, Journal stream, Note block outliner
  editor with `DirtyDraft` unsaved-work guard, All Pages, Tasks, Search, and Settings.
* **Android App Shell (`mobile/androidApp/`)** — edge-to-edge `ComponentActivity` with native
  Android service adapters (`AndroidPlatformServices.kt`) ported from `src-tauri/plugins/brulion-android`
  (`AppLanguage`, `AlarmSetPlan`, `Reminder`, `FLAG_SECURE` screen-capture protection).

## Verification

```bash
./mobile/scripts/verify-mobile-compose.sh
```

This builds `libbrulion_blood.so`, `libbrulion_platform_ffi.so`, and `libbrulion_mobile_jni.so`,
runs `:shared:desktopTest` (live JNI + audited Rust `.md -> .mdenc` E2EE roundtrip, controller
tests, and 6 headless Phone/Tablet PNG renders with pixel telemetry), `:androidApp:testDebugUnitTest`,
and `:androidApp:compileDebugKotlin`.

To assemble the Android Debug APK:

```bash
(cd mobile && gradle --no-daemon :androidApp:assembleDebug)
```
