# Brulion Desktop — Unified Native GUI in Blood `pkg/ui` (Phase 1)

Single cross-platform native desktop GUI for Linux (Wayland/X11 + wgpu/Vulkan + HarfBuzz/FreeType),
macOS (AppKit + Metal + CoreText), and Windows (Win32/DComp + D3D12 + DirectWrite) following
`docs/DECISIONS.md` (2026-12-27), `DESIGN.md` (Nocny 2 / Papier 2), `docs/REDESIGN.md`, and
`docs/NATIVE-UI.md`.

Production `src-tauri/` and `web/` remain completely untouched until full parity is reached.

## Architecture

* **Direct Blood Backend (`brulion_shell` + `brulion_ui_state`)** — zero JSON-over-IPC overhead on
  desktop; connects `pkg/ui` directly to the 217-RPC pure-Blood engine and `UiStoreState`
  (navigation history, tabs, `DirtyDraftRegistry`, `RaceGuard`, `PaneVisibility`, `OverlayStack`).
* **Audited Rust Crypto/TLS TCB (`crypto_bridge.blood` + `blood/ffi-bridge/`)** — verifies at boot
  that all 12 `encryption.*` and `lock.*` RPCs fail closed in `brulion_shell` (`delegate_rust_ffi`,
  `RpcRoute.RustCryptoFfi`) and stay exclusively delegated to audited Rust (`libbrulion_platform_ffi`,
  ChaCha20-Poly1305 AEAD, Argon2id KDF, `rustls`).
* **Nocny 2 & Papier 2 Desktop Shell (`theme.blood`, `views.blood`, `model.blood`)** —
  56 px Left Rail (Layer 0), 248 px Page Tree (Layer 1) with live filter & Agents footer, 36 px
  Tab Strip (Layer 1) with dirty dots, rounded 14 px Ground sheet (`#000000` / `#fcfdff`) with
  the signature 96 px Live Margin, Journal stream + quick capture, Block Outliner Note Editor with
  `DirtyDraftRegistry` unsaved-work modal guard, All Pages, Tasks, Search, Settings, 300 px
  Inspector (Outline · Links · Day), and 26 px Status Bar.

## Verification

```bash
./blood/scripts/verify-desktop-ui.sh
```

This runs `blood check`, `blood lint`, all 8 headless `pkg/ui` tests (including `ui.lint_layout`
at Wide 1440×900 with all four bands open), builds the native `brulion-desktop` binary, renders
4 HiDPI 2880×1800 PNGs (`desktop_nocny2_journal.png`, `desktop_nocny2_editor.png`,
`desktop_papier2_journal.png`, `desktop_papier2_editor.png`), and verifies pixel telemetry.

To also verify the live Blood -> Rust ChaCha20-Poly1305/Argon2id/AppLock C11 FFI bridge:

```bash
./blood/scripts/test-ffi-bridge.sh
```
