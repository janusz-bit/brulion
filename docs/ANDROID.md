# Brulion on Android

Brulion on Android is built on the same **pure-Rust backend + Tauri v2 + React 19 / TypeScript**
stack as the desktop app (`src-tauri/` + `brulion-app-shell`, compiled as `libbrulion_lib.so`
inside the system WebView), paired with the native Kotlin Tauri plugin **`brulion-android`**
(`src-tauri/plugins/brulion-android/`). It provides:

* access to a notes folder on shared storage (**All files access**), or to a folder picked in
  Android's system folder picker kept in sync with the app's private notebook
  ([A folder picked in the system's dialog](#a-folder-picked-in-the-systems-dialog) — the Google
  Play storage model, with no broad storage permission),
* native system reminders and alarms (`AlarmManager`) that fire while the app is closed and survive
  phone reboots, app updates, and time-zone changes ([Reminders and alarms](#reminders-and-alarms)),
* periodic `JobScheduler` background checks that re-arm stored reminders and refresh home-screen
  widgets ([Checking notes in the background](#checking-notes-in-the-background)),
* receiving text, links, images, and PDFs from the Android **Share** menu
  ([Share → Brulion](#share--brulion)),
* home-screen **widgets** (Tasks, Calendar, Notes) with a native quick-add dialog
  ([Widgets](#widgets)),
* `brulion://` deep links, Tasker/Automate/MacroDroid broadcast intents, Quick Settings tiles, and
  long-press launcher shortcuts ([Automation](#automation)),
* App Lock (`FLAG_SECURE`, Android 13+ recents screenshot hiding, framework `BiometricPrompt`, and
  sensitive clipboard flagging; [App lock](#app-lock)),
* an Android `dataSync` foreground service (`AgentService`) keeping active AI / remote ACP agent
  sessions alive while the screen is off, plus native helpers for edge-to-edge system bars,
  on-screen keyboard insets, predictive Back, camera photos, hardware M4A voice-note encoding,
  external file viewing, PDF printing, and Android's system spell checker.

The full Rust ↔ Kotlin command table and event list live in
[docs/TAURI.md](TAURI.md#android-plugin-brulion-android).

Notes are plain `.md` files in a folder. On Android that folder can:

* be a **Syncthing folder** on shared storage (default `/storage/emulated/0/Brulion`) — requires
  "All files access" on Android 11+,
* live in **Brulion's private app storage** (`<app_data_dir>/Brulion`, or legacy
  `<app_data_dir>/vault` on upgrades) — no extra storage permission, synced via **Nextcloud**
  (WebDAV) from *Settings → Sync*,
* live in **Brulion's private app storage** and sync with a **folder picked in Android's system
  dialog** (Storage Access Framework) — works without broad storage permissions, including in
  Google Play builds.

Everything works offline. Sync (Syncthing or Nextcloud) never blocks editing.

**Requirements & ABIs:** **Android 7.0 (API 24)** or newer (`minSdkVersion: 24` in
`src-tauri/tauri.conf.json` and `src-tauri/plugins/brulion-android/android/build.gradle.kts`),
compiled against **Android 16 (API 36)**. Releases ship per-ABI APKs for **`arm64-v8a`** (64-bit
phones) and **`armeabi-v7a`** (older 32-bit phones), plus an optional universal 4-ABI `.aab`
(`arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64`) for Google Play.

**Upgrading from Brulion ≤ v0.38.x:** on first launch without an existing Tauri `shell-state.json`,
`src-tauri/src/legacy_qt.rs` performs a one-time import of previous notebook paths and settings (see
[docs/TAURI.md](TAURI.md#upgrading-from-the-qt-app)).

## A Syncthing folder on the phone

1. Install **Syncthing-Fork** (for example from F-Droid; the original Syncthing Android app is no
   longer maintained).
2. In Syncthing-Fork, add the folder shared from your computer (or create a new one) on shared
   storage, for example `/storage/emulated/0/Brulion` or `/storage/emulated/0/Syncthing/Notatki`
   (folder type: *Send & Receive*).
3. Open Brulion → pick the same folder (or accept `/storage/emulated/0/Brulion` when shared storage
   is writable; see `default_vault_dir` in `src-tauri/src/shell.rs`).
4. When Brulion asks for **"All files access"** (or in *Settings → Android → Permissions &
   storage*), Android opens the system screen — enable Brulion and return to the app. Manually:
   *Settings → Apps → Special app access → All files access → Brulion* (labels vary by vendor).

Why this permission? A Syncthing folder lives on shared storage, and Brulion accesses `.md` files
and attachments directly through standard filesystem APIs (`StdFs`: fast directory scans, atomic
writes, external change watching, and the binary index cache). Without `MANAGE_EXTERNAL_STORAGE`,
Android 11+ exposes only media files on shared storage. Brulion only touches the notebook folder
you choose.

Older Android versions:

* **Android 10 (API 29):** `requestLegacyExternalStorage` allows standard shared-storage access
  with the regular Storage permission.
* **Android 7–9 (API 24–28):** Brulion requests the classic `READ_EXTERNAL_STORAGE` /
  `WRITE_EXTERNAL_STORAGE` permissions.

Without shared-storage access, Brulion creates or opens the notebook inside its private app storage
(`<app_data_dir>/Brulion`), where Syncthing cannot reach it — use Nextcloud (WebDAV) sync or
Storage Access Framework folder sync below.

Syncthing tips:

* Add a `.stignore` file (Brulion provides a recommended template) so temporary `.brulion-tmp-*`
  files and `.brulion/state/index-cache.bin` (device-local index cache) stay local and never cause
  sync churn.
* Brulion detects Syncthing conflict copies (`*.sync-conflict-*.md`, `*.sync-conflict-*.svg`) and
  helps resolve or merge them.
* Enabling Syncthing file versioning (*Simple* or *Staggered*) provides an extra safety net.

## A folder picked in the system's dialog

Google Play restricts `MANAGE_EXTERNAL_STORAGE` to file managers, backup, and antivirus apps.
Google Play builds (`BRULION_ANDROID_PLAY=1`, which strips broad storage permissions via
`android/play/AndroidManifest.xml`) — and optionally Direct/F-Droid builds — sync a notebook in
Brulion's private storage with a folder picked through Android's **Storage Access Framework**
(`ACTION_OPEN_DOCUMENT_TREE`):

1. Open *Settings → Android → Folder sync* → **Choose SAF folder** (`pick_saf_tree`). Android's
   document picker lets you select a folder (such as a Syncthing-Fork folder on shared storage or
   an SD card; Android disallows picking the bare root of internal storage or `Download`).
2. Brulion persists the read/write URI grant (`takePersistableUriPermission` in `TreeFolder.kt`),
   surviving reboots and app updates until you unlink the folder or revoke access in Android
   settings.
3. **Sync SAF folder now** (`saf_sync_folder`, `TreeFolder.syncFolder`) synchronizes files between
   the picked document tree and the local notebook directory (directions `both`, `pull`, or `push`),
   copying newer files in either direction (2 s modification-time tolerance, 20 MiB per-file limit,
   skipping `.git` and `.brulion-tmp-*`), writing local updates atomically via sibling temp files.

Limitations of Android's Storage Access Framework:

* SAF has no atomic rename over an existing document, so writes to the picked folder replace files
  in place (`"wt"`).
* If Android revokes the persisted URI grant or removable media is unmounted, sync stops cleanly
  with a `not-allowed` / `unavailable` error without deleting local files; re-pick the folder to
  restore access.

An AI agent or script using `brulion-cli` ([docs/CLI.md](CLI.md)) runs on your computer against its
side of the synced folder — there is no CLI binary on Android.

## Reminders and alarms

A reminder (`⏰ 2026-10-14 09:00` in a note) becomes an Android system notification that fires
**while the app is closed and after the phone restarts**. An **alarm** (`⏰! 2026-10-14 06:30`)
rings continuously like an alarm clock. See [docs/SYNTAX.md](SYNTAX.md) for reminder syntax.

### How it works

1. Whenever the notebook loads or changes, the frontend computes upcoming reminders and alarms and
   calls `plugin:brulion-android|schedule_reminders` (`AlarmScheduler.replaceAll`).
2. `AlarmScheduler.kt` stores the schedule in `ReminderStore` (`SharedPreferences`) alongside the
   current device time zone and arms up to **400 concurrent alarms** (`MAX_ALARMS = 400`, staying
   under Android's 500-alarm per-app cap while leaving room for snoozes):
   * **Alarms (`⏰!`)** use `AlarmManager.setAlarmClock` (exact, wakes the device from Doze, shows
     the system alarm icon).
   * **Reminders (`⏰`)** use `AlarmManager.setExactAndAllowWhileIdle`.
   * If exact-alarm permission is not granted, both fall back gracefully to inexact
     `setAndAllowWhileIdle`.
3. When an alarm fires (`ReminderReceiver` → `ReminderNotifier.show`):
   * Regular reminders post on the `reminders` channel (`IMPORTANCE_HIGH`) with **Snooze** and
     **OK** actions (`ActionReceiver`).
   * Alarms post on the `alarms` channel with `CATEGORY_ALARM`, `FLAG_INSISTENT` (loops until
     acted on), alarm audio stream, public lock-screen visibility, and a full-screen intent
     launching **`AlarmActivity`** over the lock screen (`AlarmSlider` slide-to-snooze/dismiss,
     with an automatic two-button fallback when TalkBack / touch exploration or reduced motion is
     enabled).
   * **`RingTimeout`** automatically stops an unanswered alarm after its configured ring duration
     (default 10 minutes, clamped to 1–60 minutes) and replaces it with a silent notification on
     the `missed-alarms` channel (`showSilencedAlarm`).
4. Tapping a notification opens Brulion straight to the reminder's note and line (`take_activation`
   and the `notification-activated` plugin event).
5. **Reboots, updates & time zones:** `BootReceiver` listens for `BOOT_COMPLETED`,
   `QUICKBOOT_POWERON`, `MY_PACKAGE_REPLACED`, `TIME_SET`, `TIMEZONE_CHANGED`, and
   `SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED`, calling `AlarmScheduler.rearmFromStore`:
   * Non-snoozed reminders keep their **local wall-clock time** across time-zone changes via
     `WallClock.shift` (`09:00` stays `09:00` in the new time zone); active snoozes stay at their
     relative instant.
   * Reminders missed while the phone was powered off are posted immediately as missed (without
     alarm ringing) if they are at most **24 hours** old (`MISSED_WINDOW_MS`); older ones are
     dropped.

### Reminder and alarm sounds

*Settings → Android → Android helpers* lets you choose separate system sounds for **Reminder
sound** and **Alarm sound** (`pick_ringtone` → `ReminderSounds.kt`), supporting `default`,
`custom` (Android ringtone picker), `vibrate`, and `silent`, with a 3-second preview.

On Android 8+ (API 26+), a notification channel's sound is immutable once created. `SoundStore` and
`SoundChannel` handle this by rotating versioned channel IDs (`reminders-vN`, `alarms-vN`) whenever
the sound changes and deleting stale channels automatically. You can also jump directly to
Android's channel settings (`open_notification_channel`) for `reminders`, `alarms`, or
`missed-alarms`.

### Checking notes in the background

`BackgroundCheckJob` (`BackgroundCheckJob.kt` / `BackgroundCheck.kt`) is a persisted Android
`JobScheduler` periodic job (minimum interval **15 minutes**, configurable in *Settings → Android →
Background services → Periodic background check* as 15 min, 30 min, 1 h, 3 h, or 6 h, with a **Run
check now** button and last-run status).

When triggered by Android (or manually via `run_background_check_now`), the job:

* re-arms stored reminders (`AlarmScheduler.rearmFromStore`) so missed/shifted schedules stay
  current, and
* refreshes all placed home-screen widgets (`WidgetUpdater.refreshAll`).

Note: the Kotlin `JobScheduler` worker does not spawn a separate headless vault/Nextcloud sync
engine while the app process is closed — reminders edited on another device are picked up and
rescheduled when Brulion is opened or synced. Android may defer periodic jobs in Doze mode to
conserve battery.

### Permissions

All Android permissions declared in
`src-tauri/plugins/brulion-android/android/src/main/AndroidManifest.xml` (and differences in Google
Play builds via `android/play/AndroidManifest.xml`):

| Permission | Purpose | Direct / F-Droid | Google Play (`BRULION_ANDROID_PLAY=1`) |
|---|---|---|---|
| `MANAGE_EXTERNAL_STORAGE` | Direct access to shared-storage notebooks (Android 11+, e.g. Syncthing folders) | Declared (opt-in via Special app access) | **Removed** (uses SAF folder picker) |
| `READ_EXTERNAL_STORAGE` (≤ API 32), `WRITE_EXTERNAL_STORAGE` (≤ API 29) | Shared-storage access on Android 7–10 | Declared | **Removed** |
| `POST_NOTIFICATIONS` | Show reminder, alarm, and `AgentService` notifications (Android 13+ runtime prompt) | Declared | Declared |
| `USE_EXACT_ALARM` | Exact reminders and alarms on Android 13+ (granted at install) | Declared | **Removed** |
| `SCHEDULE_EXACT_ALARM` | Exact reminders and alarms (`maxSdkVersion="32"` on Direct; all versions on Play via *Alarms & reminders*) | Declared (≤ API 32) | Declared (all versions) |
| `USE_FULL_SCREEN_INTENT` | Show `AlarmActivity` over the lock screen (user-grantable on Android 14+ via *Full-screen notifications*) | Declared | Declared |
| `RECEIVE_BOOT_COMPLETED` | Re-arm alarms and periodic background job after device reboot | Declared | Declared |
| `VIBRATE`, `WAKE_LOCK` | Alarm/reminder vibration and timed partial wake lock during `AgentService` turns | Declared | Declared |
| `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC` | Keep active AI / remote ACP sessions running with the screen off (`AgentService`) | Declared | Declared |
| `USE_BIOMETRIC` | Unlock App Lock with fingerprint, face, or device screen lock (`BiometricPrompt`) | Declared | Declared |

*Settings → Android → Permissions & storage* displays the live grant state of each permission and
opens the corresponding system prompt or settings screen.

### Battery saving

Some device manufacturers aggressively freeze apps in the background, delaying exact alarms or
stopping `AgentService` while the screen is off. If reminders arrive late or remote agent sessions
drop when locked:

* set Brulion's battery mode to **Unrestricted** (or exclude it from battery optimization in
  Android *Settings → Apps → Brulion → Battery*),
* ensure **Notifications** and **Alarms & reminders** / **Full-screen notifications** are allowed.

## Importing notes (Obsidian, Logseq, Notion…)

Open *Settings → Import & Export* (or the Import dialog) to import Markdown files, Obsidian or
Logseq folders/exports, Notion, Trilium, Bear, CSV, and other supported formats powered by
`brulion-io` and `brulion-cloudimport`. Every import shows a preview before writing into the
notebook. For format-specific instructions and conversion rules, see [docs/IMPORT.md](IMPORT.md).

## Share → Brulion

`ShareActivity` (`ShareActivity.kt`, `ShareIntent.kt`) registers Brulion in Android's system
**Share** sheet for `ACTION_SEND` and `ACTION_SEND_MULTIPLE` covering **`text/*`**,
**`image/*`**, and **`application/pdf`**.

How it works:

1. Shared text (up to 1,000,000 characters) and up to **20 files** (up to **20 MiB** each;
   `.md`/`.txt`/images/PDFs) are copied from Android `content://` streams into app-private
   `files/share-in/<timestamp>-<n>/` on a background thread (Brulion's own `FileProvider` URIs are
   rejected; expired inbox folders older than 24 h are cleaned automatically).
2. `ShareActivity` hands the JSON payload to `BrulionAndroidPlugin.deliverShare` and brings
   Brulion to the front.
3. `AndroidPlatformBridge.tsx` opens the **Save to Brulion** sheet (`AndroidShareSheet`), letting
   you edit the text/title and choose **Today's journal**, **New page**, or **Current page**.
   Shared images and PDFs are imported into the notebook via `page.saveAttachment` (never leaving
   ephemeral `/share-in/` paths in notes).
4. In *Settings → Android → Quick access, sharing & automation*:
   * **Default destination** selects *Today's journal* or *New note*.
   * **Save right away** skips the review sheet and saves immediately with an **Undo** toast.
   * When App Lock is active, incoming shares wait safely until the app is unlocked.

## App lock

`AppLock.kt` integrates Brulion's PIN / App Lock with Android window security and biometrics:

* **Screen security (`set_secure_window`):** applies `WindowManager.LayoutParams.FLAG_SECURE`
  (blocking screenshots and screen recording) according to *Screen security* (`off`, `whileLocked`,
  or `always`), and uses Android 13+ `setRecentsScreenshotEnabled(false)` to hide notebook previews
  in the app switcher whenever screen security or PIN lock is configured.
* **Biometrics & screen lock (`is_device_secure`, `authenticate_biometric`):** on Android 10+ (API
  29+), unlocks Brulion via the platform `android.hardware.biometrics.BiometricPrompt`
  (`BIOMETRIC_WEAK | DEVICE_CREDENTIAL` on Android 11+, `setDeviceCredentialAllowed(true)` on
  Android 10) — zero `androidx.biometric` dependency.
* **Sensitive clipboard (`copy_sensitive_clipboard`):** secrets copied in Brulion (sync passwords,
  tokens, automation keys) set `ClipDescription.EXTRA_IS_SENSITIVE` on Android 13+ so Android hides
  their content in the clipboard preview overlay.

## Widgets

Brulion ships three native Android home-screen widgets (`Widgets.kt`, `WidgetViews.kt`,
`WidgetListService.kt`, `WidgetStore.kt`, `WidgetSnapshot.kt`):

* **Tasks** (`TasksWidget`) — today's and overdue tasks with completion checkboxes and a quick-add
  button.
* **Calendar** (`CalendarWidget`) — upcoming calendar entries and reminders.
* **Notes** (`NotesWidget`) — recently edited pages and quick capture.

Whenever the notebook or App Lock state changes, `AndroidPlatformBridge.tsx` calls
`widgets.snapshot` and pushes the JSON payload to `publish_widget_snapshot`. While **App Lock** is
locked, the published snapshot hides note content.

### Quick add

Tapping **+** on a widget (or using a Quick Settings tile / launcher shortcut) opens the native
**`QuickAddActivity`** dialog directly over the home screen without launching the WebView:

* **Direct write when possible (`QuickAdd.kt`):** if the notebook is unlocked and its folder on
  disk is writable, `JournalAppend.kt` appends the note or task straight into today's journal,
  updates the widget optimistically, and arms a provisional reminder in `AlarmScheduler` if the
  task has a future reminder time.
* **Queued inbox fallback (`WidgetInbox.kt` & `DoneQueue.kt`):** if the app is locked or the
  folder cannot be written directly (for example SAF-only or a busy file), quick-add items and
  widget task check-offs are queued in `WidgetInbox` / `DoneQueue`. The next time Brulion opens
  (or unlocks), `AndroidPlatformBridge.tsx` drains `take_widget_inbox` → `widgets.applyInbox`,
  refreshes the notebook, and republishes the widgets (you can also trigger this manually under
  *Settings → Android → Home-screen widgets → Process widget inbox*).

## Automation

### Deep links (`brulion://` and `web+brulion:`)

`AutomationActivity` handles `ACTION_VIEW` for both **`brulion://`** and **`web+brulion:`** URIs
(including `x-callback-url/<action>`), forwarding them to `AndroidPlatformBridge.tsx`:

* `brulion://today` (or `daily` / `journal`), `brulion://tasks`, `brulion://calendar`,
  `brulion://search`, `brulion://pair`
* `brulion://open?page=<path-or-title>`
* `brulion://capture?text=…` (also `note`, `add-note`, `task`, `add-task`, `append?page=…&text=…`,
  `new?title=…&text=…`)

### Tasker, Automate, MacroDroid (`RUN` broadcast)

`AutomationReceiver` (`AutomationReceiver.kt`, `Automation.kt`) accepts external intents with
action **`io.github.januszbit.brulion.action.RUN`** (both as a broadcast and on
`AutomationActivity`):

* Pass either `uri` (`brulion://…`) or `action` / `command` plus extras such as `text` (or
  `content` / `Intent.EXTRA_TEXT`), `due`, `time`, `remind`, `alarm`, `key`, `id`, and
  `result_package`.
* When Brulion is open, the normalized URI is delivered straight to the app.
* When Brulion is **closed**, lossless `capture` / `append` / `note` / `task` requests with a valid
  notebook automation key (verified in constant time against `secrets/automation-keys.json` and
  `shell-state.json`'s `uriPolicy`) write via `QuickAdd` / `WidgetInbox` without opening a window.
  Requests missing a valid key or requiring UI / unsupported targeting parameters return an error
  (`links_off`, `key_required`, `wrong_key`, `needs_window`, or `app_closed`).
* Every broadcast emits an **`io.github.januszbit.brulion.action.RESULT`** broadcast (targeted to
  `result_package` if supplied) with `ok`, `error`, `action`, `id`, and — when keyed — details of
  what was written.

### Quick Settings tiles and launcher shortcuts

* **Quick Settings tiles (`QuickTiles.kt`):** drag **Quick note** (`QuickNoteTileService`) and
  **Quick task** (`QuickTaskTileService`) into Android's Quick Settings shade to launch
  `QuickAddActivity` from anywhere.
* **Launcher shortcuts (Android 7.1+):** long-press the Brulion app icon for **Quick note**,
  **Quick task**, **Today**, and **Search** (localized dynamically via `refresh_shortcuts`).

## System integration & helpers

* **Edge-to-edge bars, safe areas & on-screen keyboard (`AndroidInsetsObserver.kt`,
  `set_system_bars`):** aligns status/navigation bar icon contrast with Dark (`Nocny 2`) or Light
  (`Papier 2`) themes and injects `--brulion-safe-{top,bottom,left,right}`, `--brulion-ime-bottom`,
  and `--brulion-font-scale` (plus `window.__BRULION_ANDROID_INSETS__` and the `brulion:insets`
  event) into the WebView. Padding the WebView host container by the IME overlap and stripping
  `Type.ime()` (with an API 30+ `WindowInsetsAnimation` filter) prevents Chromium M139+ WebView
  from double-shrinking or panning `visualViewport` on top of the CSS layout.
* **System Back & Android 14–16 predictive back (`AndroidBackHandler.kt`,
  `set_back_handler_enabled`):** intercepts Back only while an overlay, modal, drawer, active
  editor, or navigation history is open (`window.__BRULION_HANDLE_ANDROID_BACK__`). On the root
  screen the callback stays disabled so native predictive-back exit animations work cleanly; if JS
  declines or throws, Back immediately yields to the system dispatcher.
* **Camera photos (`CameraPhotos.kt`, `capture_camera_photo`):** launches the device camera via
  `BrulionFileProvider` (`${applicationId}.brulionprovider`), persisting capture state in
  `SharedPreferences` so photos survive Android process death while the camera app is in front.
* **Voice-note encoding (`AudioEncoder.kt`, `encode_wav_to_m4a`):** encodes 16-bit PCM WAV
  recordings into AAC-LC `.m4a` using Android's native `MediaCodec` and `MediaMuxer`.
* **External viewer & PDF printing (`OpenWith.kt`, `PdfPrint.kt`):** opens vault files in other
  apps via non-exported `BrulionFileProvider` (`open_with_file`), and hands PDFs to Android's
  `PrintManager` dialog (`print_pdf`).
* **System spell checker (`SpellCheck.kt`, `native_spell_check`):** queries Android's
  `TextServicesManager` / `SpellCheckerSession` for inline suggestions in the configured language.
* **HTTPS & TLS:** handled in pure Rust via `rustls` (`tauri-plugin-http` with `rustls-tls`) — no
  bundled OpenSSL shared libraries are required.
* **Remote AI agents & foreground service (`AgentService.kt`, `set_agent_service`):** while active
  AI or remote ACP agent sessions (`brulion-cli acp serve`, [docs/CLI.md](CLI.md)) are running,
  Brulion starts `AgentService` (`FOREGROUND_SERVICE_TYPE_DATA_SYNC`) with a quiet ongoing
  notification (including a **Stop** action) and a timed partial wake lock so turns complete with
  the screen off. Toggle it in *Settings → Android → Keep agents running with the screen off*
  (requires notification permission). Note: the Android APK does not bundle on-device `llama.cpp`
  or `whisper.cpp` binaries (`src-tauri/src/local_ai.rs` spawns an external `llama-server`); use
  cloud providers or a remote agent on your computer from Android.
* **Secrets storage:** `src-tauri/src/keychain.rs` currently stores integration credentials in
  Brulion's private app directory (`plaintext-fallback`, readable only by the app's Android UID).

## New version

Android does not automatically update APKs installed directly from GitHub Releases. Brulion checks
GitHub's `releases/latest` endpoint (`brulion-appupdate`, `app_check_update` / `app_dismiss_update`
in `src-tauri/src/platform_desktop.rs`), skipping drafts and `-rc` pre-releases, and shows a
dismissible notice when a newer `vX.Y.Z` release is available.

Store builds have no such check: the store updates the app. The compile-time switch
`BRULION_UPDATE_CHECK=0` (also `false`, `off` or `no`; unset or `1` keeps the check) builds the
library without it — `app_check_update` then answers at once without a network call and the
settings report `checkUpdates: false`. The F-Droid recipe exports it, and
`scripts/tauri-android-build.sh` exports `BRULION_UPDATE_CHECK=0` for every Google Play build
(`BRULION_ANDROID_PLAY=1`), overriding any other value with a warning. The variable must reach the
`rust` stage, where the library is compiled.

Installing a newer APK signed with the same release key upgrades Brulion in place and preserves all
app-private data. If you install via Brulion's own F-Droid repository below, F-Droid notifies and
updates the same signed APK automatically.

## F-Droid and IzzyOnDroid

Store listing metadata lives in the standard Fastlane layout read by F-Droid, IzzyOnDroid, and
Google Play:

```text
fastlane/metadata/android/
├── en-US/                      English, the fallback for other locales (also images)
│   ├── title.txt               app name (≤ 30 characters — Google Play limit; F-Droid is 50)
│   ├── short_description.txt   single-line summary (≤ 80 characters)
│   ├── full_description.txt    full description (≤ 4000 characters)
│   ├── changelogs/<versionCode>.txt   release "what's new" (≤ 500 characters)
│   └── images/
│       ├── icon.png            512 × 512 PNG from assets/logo.svg
│       ├── featureGraphic.png  1024 × 500 PNG without alpha (scripts/play-feature-graphic.sh)
│       └── phoneScreenshots/   screenshots from docs/images/phone-*.png
├── pl/                         Polish listing, changelogs, feature graphic, and screenshots
└── de/                         German listing and changelogs
```

**`versionCode`: one per ABI.** `versionCode` = (major·1000000 + minor·1000 + patch)·10 + the
ABI's digit, derived by `scripts/tauri-android-helpers.py` (`version-code`):

| Package | Digit | 0.48.1 |
|---|---|---|
| every ABI in one: the `.aab` (Google Play), a multi-ABI `-tauri.apk` | 0 | 480010 |
| `armeabi-v7a` (older 32-bit phones) | 1 | 480011 |
| `arm64-v8a` (64-bit phones) | 2 | 480012 |
| `x86` | 3 | 480013 |
| `x86_64` (the emulator, the end-to-end test APK) | 4 | 480014 |

So the APKs of one release stand side by side in an F-Droid repository, where a `versionCode`
names one APK (below, "Brulion's own F-Droid repository"). A device that runs two ABIs (a 64-bit
phone also runs `armeabi-v7a`) is offered the highest `versionCode` it can install, hence the
higher digit for the 64-bit ABI of each pair. Minor and patch stay below 1000 and major below 210
(Android's limit is 2100000000); `scripts/release.sh` refuses anything else.

*Updating from the releases before.* Up to 0.48.0 every package of a release — both APKs and the
`.aab` — had one `versionCode`, major·1000000 + minor·1000 + patch (48000 for 0.48.0; checked on
the release's APKs). The lowest code of any later version (480010 for 0.48.1) is above all of
them, and every code of a version is above every code of the version before it, so whatever is
installed — either ABI's APK or Google Play's bundle — is updated by any package of a later
version; a build of 0.48.0 from `main` (480000 and up) also installs over the released 0.48.0.
`tests/scripts/tst_tauri_android_helpers.sh` checks these orderings. Within one version Android
takes a change of ABI only upwards (`armeabi-v7a` → `arm64-v8a`), which is the direction a phone
moves in.

*How the build gets them.* `scripts/tauri-android-build.sh` writes the codes into the generated
project's `app/tauri.properties` in its prepare stage (`write-metadata`:
`tauri.android.versionCode` is the universal one, `brulion.android.versionCode.<flavor>` those of
the ABI flavors `arm`, `arm64`, `x86`, `x86_64`), appends a block to `app/build.gradle.kts` that
gives each flavor its code (`patch-version-codes`, idempotent), and in the package stage reads the
`versionCode` back from every APK's manifest (`apk-version-code`) and refuses an APK that has
another one. An explicit `bundle.android.versionCode` in the Tauri config is taken as it is, for
every ABI.

*The changelogs' names.* Fastlane has one "what's new" per version and locale, named by the
`versionCode` of the version's universal package — the one Google Play's bundle has:
`480010.txt` for 0.48.1. The releases up to 0.48.0 keep their names without the digit (`8001.txt`
for 0.8.1, `48000.txt` for 0.48.0). Brulion's own F-Droid repository hands the text to each ABI's
APK under that APK's `versionCode` when it is built (below); a store that reads
`changelogs/<versionCode>.txt` by an APK's own code straight from this repository (IzzyOnDroid)
would need that file added.

The `changelogs/` files are written by `scripts/release.sh` at every release
([docs/RELEASE_TAURI.md](RELEASE_TAURI.md)) from `.github/release-notes.md`: the English one
(`en-US`) lists the bullets of its "What's new in …" section, the Polish one (`pl`) those of
"Nowości w …", each with a link to the full release notes. Refresh the 512 × 512 icon after a logo
change with:

```sh
nix shell nixpkgs#librsvg nixpkgs#optipng -c sh -c '
  rsvg-convert -w 512 -h 512 assets/logo.svg -o fastlane/metadata/android/en-US/images/icon.png &&
  optipng -o5 -strip all fastlane/metadata/android/en-US/images/icon.png'
```

Metadata limits (character counts across `en-US`, `pl`, and `de`, icon/feature graphic/screenshot
dimensions and alpha checks, and optional `-v X.Y.Z` changelog check) are validated by
`scripts/check-fastlane-metadata.sh`, tested in `tests/scripts/tst_check_fastlane_metadata.sh`, and
run in CI by `.github/workflows/fastlane-metadata.yml`.

## Brulion's own F-Droid repository

At `https://janusz-bit.github.io/brulion/` (the project's GitHub Pages) there is Brulion's F-Droid
repository: a page with a QR code and the key fingerprint, and the repository itself in `repo/`.
The same page is Brulion's download page: it opens with the files of the newest release and a button
that opens its browser version, `app/` next to the page — nothing to download (below, "The download
page").
You add it in F-Droid (or Droid-ify, Neo Store) with the **Add to F-Droid** button on the page,
with the QR code, or by hand (Settings → Repositories → "+": the address
`https://janusz-bit.github.io/brulion/repo` and the fingerprint from the page). After that F-Droid
offers updates by itself.

* **The same APKs as in the GitHub releases**, signed with the release key — Brulion installed
  from GitHub updates from the repository without uninstalling (and the other way round). An APK
  from f-droid.org, if F-Droid signed it itself ([Building from source (F-Droid)](#building-from-source-f-droid)),
  would have a different signature.
* **Both APKs of a release: `brulion-<version>-arm64-v8a.apk`** (64-bit phones) **and
  `brulion-<version>-armeabi-v7a.apk`** (older 32-bit phones). F-Droid expects a `versionCode` to
  name one APK, and each ABI's APK has its own (above, "`versionCode`: one per ABI": …1 for
  `armeabi-v7a`, …2 for `arm64-v8a`), so the index lists a release twice, once per ABI with its
  `nativecode` and "what's new", and the client offers a phone the APK it runs — a 64-bit phone the
  `arm64-v8a` one, the higher code.
* **Only `arm64-v8a` of a release up to 0.48.0.** Those releases gave both APKs one `versionCode`
  (checked on v0.48.0: both say 48000), and `fdroid update` lists two such APKs under one
  `versionCode` without complaint. Their 32-bit APK stays out and is linked from the download page
  (the newest release's) and from the release on GitHub. The script does not guess which kind a
  release is from its number: it reads the `versionCode` from each APK's manifest
  (`scripts/tauri-android-helpers.py apk-codes`), takes an APK whose code is its ABI's own or the
  one its version's APKs shared, leaves out the 32-bit APK where two share one, and refuses an APK
  whose code is neither or whose name is not `brulion-<version>-<abi>.apk`. After `fdroid update`
  it checks the signed index — one version per APK, with the `versionCode` read from it — and
  refuses anything else.
* The last three releases (no test releases); an APK is about 20 MB, so with both ABIs of three
  releases about 120 MB, and with the browser version in `app/` (about 27 MB) about 150 MB out of
  the 1 GB limit of a GitHub Pages site (until three releases with a `versionCode` per ABI are
  out, less: the site built from v0.48.0, v0.47.0 and v0.46.1 is 88 MB). The description, icon,
  screenshots and each version's "what's new" come from
  `fastlane/metadata/android` (above), the categories and links from
  `packaging/fdroid-repo/io.github.januszbit.brulion.yml`.
* The new-version message from GitHub (above) stays — it is the same APK; F-Droid usually offers
  the update at the same time.

**How it is made.** `.github/workflows/fdroid.yml` runs `scripts/fdroid-repo.sh` with
fdroidserver 2.4.5 (PyPI): it downloads both APKs of the last three published releases
(`gh release download`), reads their `versionCode`s and leaves out the 32-bit APK of a release whose
APKs share one, copies the metadata (fastlane as `metadata/<id>/<language>/`; for each APK a
`Builds:` entry with its `versionCode`, and the version's changelog copied to
`changelogs/<the APK's versionCode>.txt` — from `<the universal versionCode>.txt`, for a release up
to 0.48.0 from the name without the ABI digit; a file already there is kept — only this way does
F-Droid connect each APK with a "what's new"; `CurrentVersionCode` is the highest, the newest
release's `arm64-v8a`, so no APK of that release counts as a beta), reads the
published `repo/index-v2.json` (it keeps the dates when versions already there were added), runs
`fdroid update` (index `index-v1.jar`, `index-v2.json` + `entry.jar` signed with the repository
key, QR code `repo/index.png`), checks the index against the APKs, adds the page
`packaging/fdroid-repo/index.html` with the address, the fingerprint and the newest release's files,
unpacks that release's `brulion-web-wasm-<version>.zip` into `app/` (the Rust+WASM site of
`scripts/wasm-web-pack.sh`, built with relative addresses, so it runs under `app/` as it is;
[docs/WASM.md](WASM.md)) and renders `privacy.html` from `docs/PRIVACY.md`; the workflow then checks
that the page, `repo/`, `app/` and `privacy.html` are all there and deploys the whole to GitHub Pages.

**When it runs.** A release (`.github/workflows/tauri-release.yml`, its `fdroid` job) calls it
after publishing — with `deploy_pages`, and only a stable release whose APK is signed with the
release key: not a test release (`-rc`…), not an APK with a throwaway key. So does a push to `main`
that changes what the site is built from (`packaging/fdroid-repo/`, `scripts/fdroid-repo.sh`,
`scripts/tauri-android-helpers.py`, `scripts/markdown-page.py`, `docs/PRIVACY.md`,
`fastlane/metadata/android/`, `assets/logo.svg`, `.github/workflows/fdroid.yml`) — the site is
rebuilt from the published releases as they are, so the change shows without waiting for the next
release (not for a "Release v…" commit: its changelogs belong to a release not published yet, which
rebuilds the site itself). It can also be run by hand (`gh workflow run fdroid.yml`). A pull
request that changes those files runs only the tests (below) — nothing is deployed and no secret is
read.

**One deployer.** A GitHub Pages deployment replaces the whole site, so `fdroid.yml` is the only
workflow that deploys it: the page, `repo/`, `app/` and `privacy.html` always go up together.
`wasm-pages.yml` builds the browser version for the release and for the tests; its own `deploy`
input is for a site without an F-Droid repository (a fork) and its deploy job refuses when the live
site has `repo/entry.jar`. `tests/scripts/tst_pages_workflows.py` checks this arrangement
([docs/RELEASE_TAURI.md](RELEASE_TAURI.md#github-pages-download-page-f-droid-repository-browser-edition)).

Locally (no deployment, APKs from a folder — every `brulion-<version>-<abi>.apk` in it, as
`scripts/tauri-android-build.sh` leaves them; a multi-ABI `-tauri.apk` or a test's `-e2e.apk` is
refused):

```sh
read -r -s -p 'Repository key password: ' FDROID_KEYSTORE_PASS; echo; export FDROID_KEYSTORE_PASS
nix shell nixpkgs#fdroidserver nixpkgs#jdk21_headless nixpkgs#apksigner nixpkgs#gh nixpkgs#unzip -c \
  env FDROID_KEYSTORE=~/.local/share/brulion/brulion-fdroid-repo.p12 \
  scripts/fdroid-repo.sh -a dist-android-tauri -o dist-fdroid   # dist-fdroid/index.html, app/, repo/
```

**The repository key** (separate from the APK key: it signs only the index) is created by
`scripts/fdroid-new-keystore.sh` — outside the repository (by default
`~/.local/share/brulion/brulion-fdroid-repo.p12`); it prints the fingerprint and the
`gh secret set` commands for the secrets `FDROID_KEYSTORE_BASE64`, `FDROID_KEYSTORE_PASS` and
`FDROID_KEY_ALIAS` (by default `brulion-fdroid`). **Back up the key and the password:** F-Droid
accepts the index only signed with this key; a new key means everyone has to remove the
repository and add it again. Once, GitHub Pages also has to be turned on with the "GitHub Actions"
source, and the `github-pages` environment has to allow the `main` branch and the `v*` tags
([docs/RELEASE_TAURI.md](RELEASE_TAURI.md#one-time-repository-setup)).

**The download page.** The page's first section, **Download Brulion X.Y.Z**, links the files of
the newest release directly (`https://github.com/<repo>/releases/download/vX.Y.Z/<file>` — a click
downloads the file): the APK (`brulion-X.Y.Z-arm64-v8a.apk`, and `…-armeabi-v7a.apk` for older
32-bit phones), both AppImages (`Brulion_X.Y.Z_amd64.AppImage`, `Brulion_X.Y.Z_aarch64.AppImage`),
the Windows installer (`Brulion_X.Y.Z_x64-setup.exe`) and portable
`brulion-X.Y.Z-windows-x86_64-tauri.zip`, the macOS `Brulion_X.Y.Z_aarch64.dmg` (Apple Silicon)
and the browser version's site `brulion-web-wasm-X.Y.Z.zip`, with their sizes and the release's
date, the `nix run` command for NixOS and a link to the release page (the `.deb`, `.rpm` and `.msi`
packages, `brulion-cli`, what's new, installation, SHA-256 sums, the source code); the Polish
section links the same files. `scripts/fdroid-repo.sh` fills them in when it builds the site: the
release is the newest of the repository's (`-r vX.Y.Z` picks another, as the release's own run
does; with `-a` the default is the latest published one), read with `gh release view` (tag, date,
file names and sizes). The script refuses a draft, a pre-release, a tag other than `vX.Y.Z` and a
release without one of the linked files, so the page never links a file that is not there.
`github.com/…/releases/latest/download/…` is not used, because the file names carry the version.
The page is rebuilt with every published release (`tauri-release.yml` → `fdroid.yml`) and with every
push to `main` that changes the page, the script or the store texts, so it never shows a
pre-release and an edit of the page goes live by itself. Above the list, **Open in the browser**
opens the same release's browser version, `app/` next to the page: nothing to download or install;
the list's "Browser" row links it too, and the Polish section has its own button, **Otwórz w
przeglądarce**. The page is static; a short script only adds a big download button for the
visitor's system next to **Open in the browser** (Android → APK, Windows → installer, macOS →
`.dmg`, Linux → AppImage x86_64 or aarch64 — Chromium tells the processor only through
`navigator.userAgentData`), which then turns into an outline. Another system (iPhone, iPad, a
Chromebook; a Mac whose browser says its processor is x86) has no download of its own, so **Open
in the browser** stays the only button, filled, as it is without JavaScript.

Tests: `tests/scripts/tst_fdroid_repo.sh` runs the script twice over. With stand-ins for `fdroid`,
`keytool`, `gh`, `curl` and `unzip` (the APKs are fixture packages with a real binary manifest, as
the script reads it) — the choice of releases and of their APKs (both ABIs of a release with a
`versionCode` per ABI, `arm64-v8a` alone of one whose APKs share a code, a release without the
32-bit APK, an `armeabi-v7a` APK alone), the fdroid configuration (passwords only as `{env: …}`,
the file readable only by its owner), the `Builds:` entries, each APK's changelog (from either
name, never over a file of its own), the metadata, the refused APKs (a `versionCode` that is not
its name's, another ABI's code, two non-`arm64-v8a` APKs with one code, another file name, a file
that is no package), the index check (two APKs with one `versionCode`, a `versionCode` fdroid read
differently, an APK missing from the index), the page with the fingerprint, the
downloads (every link a file of the release, the sizes, the date, `-r`, every system of the button
with its link, macOS, the Polish section), the browser version in `app/` (the zip of the page's
release, also with `-a` and `-r`; the buttons and the link that open it) and rejected data (also a
browser version that cannot be downloaded or unpacked, is not Brulion's Rust+WASM build or holds a
symbolic link). Then with the real `fdroid`, `keytool`, `apksigner` and `unzip` (only `gh` and
`curl` stay stand-ins, nothing is downloaded): fixture APKs of both ABIs of two releases
(`tests/scripts/fdroid-fixture-apk.py` writes a minimal package with a binary manifest), the newest
with a `versionCode` per ABI and 0.9.0 with one for both, signed with a key made on the spot, a
repository key made on the spot and a real zip — the signed `index-v2.json` (the newest release
twice, each ABI with its `versionCode`, `nativecode` and the version's "what's new" in both
languages, neither a beta; 0.9.0 once, `arm64-v8a`), `entry.jar` signed with the repository key,
`index-v1.jar` (the suggested `versionCode` is the `arm64-v8a` one, three APKs), the QR code, the
page, `privacy.html` and `app/`.
The second part is skipped when the tools are missing, unless `BRULION_FDROID_REAL=1`:

```sh
nix shell nixpkgs#fdroidserver nixpkgs#jdk21_headless nixpkgs#apksigner nixpkgs#unzip nixpkgs#python3 \
  -c env BRULION_FDROID_REAL=1 bash tests/scripts/tst_fdroid_repo.sh
```

`fdroid.yml` runs both parts for every pull request that changes the site's sources or the test;
`tests/scripts/tst_pages_workflows.py` (in `tauri-release.yml`'s preflight) checks who deploys.

## Building the APK & AAB

`scripts/tauri-android-build.sh` builds signed Android APKs and optional AABs both locally and in
GitHub Actions (`.github/workflows/tauri-android.yml`). It compiles each Rust Android target once
directly via Cargo and invokes Gradle with `-x rustBuild…` so packaging runs with full multi-core
parallelism and CI builds each ABI concurrently (`BRULION_ANDROID_STAGE=prepare|rust|package`). The
generated Android project (`src-tauri/gen/android/`, gitignored) is initialized and patched in
place idempotently.

### Prerequisites

| Component | Version / Source |
|---|---|
| Rust toolchain + Android targets | `src-tauri/rust-toolchain.toml` (`nix develop` or `scripts/rust-setup.sh aarch64-linux-android armv7-linux-androideabi x86_64-linux-android i686-linux-android`) |
| Node.js | 22 (`web/` Vite bundle + `@tauri-apps/cli`) |
| Python | 3 (stdlib only; `scripts/tauri-android-helpers.py`, `scripts/tauri-android-signing.py`) |
| JDK | 17+ (`jdk17` / `jdk21_headless`) |
| Android SDK | `ANDROID_HOME` / `ANDROID_SDK_ROOT` (`platforms;android-36`, `build-tools;36.0.0`) |
| Android NDK | r27c (`27.2.12479018`; `NDK_HOME` or newest `$ANDROID_HOME/ndk/*`) |

Android cross-compilation requires an x86_64 Linux/macOS host with sufficient RAM (do not run heavy
Android Rust builds on a constrained ARM host like a Raspberry Pi; let GitHub Actions or an x86_64
workstation build).

### Common build commands

```sh
# Fast single-ABI arm64-v8a APK:
BRULION_ANDROID_TARGETS=aarch64 bash scripts/tauri-android-build.sh

# Default split ARM APKs (arm64-v8a + armeabi-v7a):
bash scripts/tauri-android-build.sh

# Split ARM APKs + universal 4-ABI Google Play AAB:
BRULION_ANDROID_AAB=1 bash scripts/tauri-android-build.sh

# Google Play manifest overlay (strips MANAGE_EXTERNAL_STORAGE & USE_EXACT_ALARM) + Play upload key:
BRULION_ANDROID_PLAY=1 BRULION_ANDROID_AAB=1 bash scripts/tauri-android-build.sh

# Single multi-ABI APK (DEFLATE-compressed .so):
BRULION_ANDROID_SPLIT_ABI=0 bash scripts/tauri-android-build.sh

# Side-by-side dev/test install next to released Brulion (applies android/beside/AndroidManifest.xml):
BRULION_ANDROID_ID_SUFFIX=.dev BRULION_ANDROID_LABEL="Brulion Dev" \
  BRULION_ANDROID_TARGETS=aarch64 bash scripts/tauri-android-build.sh

# End-to-end emulator test APK (x86_64, compiles tauri/devtools, always throwaway key):
BRULION_ANDROID_E2E=1 BRULION_ANDROID_TARGETS=x86_64 bash scripts/tauri-android-build.sh

# Install onto a connected device or emulator:
adb install -r dist-android-tauri/brulion-*-arm64-v8a.apk
```

Outputs land in `dist-android-tauri/`:

* `brulion-<version>-<abi>.apk` (split APKs, default; `.so` libraries compressed via
  `useLegacyPackaging = true`),
* `brulion-<version>-tauri.apk` (multi-ABI APK when `BRULION_ANDROID_SPLIT_ABI=0`),
* `brulion-<version>-tauri.aab` (universal 4-ABI App Bundle when `BRULION_ANDROID_AAB=1`; keeps
  uncompressed, 16 KB page-aligned `.so` libraries for Google Play and Android 15/16 devices),
* `brulion-<version>-<abi>-e2e.apk` (when `BRULION_ANDROID_E2E=1`).

The package stage verifies every output with `apksigner verify --print-certs` and
`scripts/tauri-android-helpers.py verify-package` (confirming expected ABIs, per-ABI `versionCode`
in the binary manifest, `.so` compression, and that release builds never carry WebView debugging
symbols).

### Signing

`scripts/tauri-android-signing.py` patches `src-tauri/gen/android/app/build.gradle.kts` to read
`src-tauri/gen/android/keystore.properties` (mode `0600`). Credentials are resolved in strict
precedence order:

1. `PLAY_UPLOAD_KEYSTORE_*` (only when `BRULION_ANDROID_PLAY=1`),
2. `ANDROID_KEYSTORE_*` (`ANDROID_KEYSTORE_BASE64` or `ANDROID_KEYSTORE_FILE`,
   `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, optional `ANDROID_KEY_PASSWORD`),
3. `QT_ANDROID_KEYSTORE_*` (fallback to the existing repository keystore so upgrades from earlier
   releases keep signature continuity),
4. existing `src-tauri/gen/android/keystore.properties`, or a generated throwaway key
   (`brulion-throwaway.jks`, which cannot update installs signed with another key).

Create a new release or Google Play upload keystore outside the repository with
`scripts/android-new-keystore.sh` (`--play` for a Play upload key). To sign an unsigned APK or AAB
outside the Nix store (verifying 16 KB alignment on APKs), use the flake helper:

```sh
nix run .#brulion-android-sign -- <input-unsigned.apk|aab> \
  --keystore ~/.local/share/brulion/brulion-release.jks --alias brulion
```

See [docs/RELEASE_TAURI.md](RELEASE_TAURI.md#android-signing-secrets-precedence) for full secret
details.

## Building from source (F-Droid)

A draft `fdroiddata` recipe lives at `packaging/fdroid/io.github.januszbit.brulion.yml` (Rust +
`tauri-cli` + `npm --prefix web` + `cargo tauri android build --apk --target aarch64 --ci`, NDK
`r27c`, Android SDK 36). **Brulion is not yet submitted to official f-droid.org** — until then,
users on F-Droid install and update via [Brulion's own F-Droid repository](#brulions-own-f-droid-repository).

Note on signing if submitted to `fdroiddata`: an APK signed by F-Droid's build servers carries
F-Droid's signature rather than Brulion's release key (so it cannot update an APK installed from
GitHub Releases or Brulion's own F-Droid repository without reinstalling), unless reproducible
builds (`Binaries:`) are configured so F-Droid verifies and redistributes the release-signed APK.

## Testing, CI & Developer Reference

### Repository files

| Path | Role |
|---|---|
| `src-tauri/tauri.conf.json`, `src-tauri/tauri.android.conf.json` | Tauri v2 app identifier (`io.github.januszbit.brulion`), `minSdkVersion: 24`, Android resource overrides |
| `src-tauri/src/` | Native Tauri v2 backend wrapping `brulion-app-shell` (`StdFs`, `legacy_qt.rs`, `reminders.rs`, `sync.rs`, `keychain.rs`, `platform_desktop.rs`) |
| `src-tauri/plugins/brulion-android/src/` | Rust side of `brulion-android` plugin (`command_names.rs`, `commands.rs`, `mobile.rs`, `desktop.rs`, `models.rs`) |
| `src-tauri/plugins/brulion-android/android/` | Kotlin plugin sources (`BrulionAndroidPlugin.kt`, `AlarmScheduler.kt`, `AlarmActivity.kt`, `ReminderNotifier.kt`, `ReminderSounds.kt`, `BackgroundCheck*.kt`, `ShareActivity.kt`, `Automation*.kt`, `Widgets.kt`, `QuickAdd*.kt`, `QuickTiles.kt`, `AppLock.kt`, `AgentService.kt`, `TreeFolder.kt`, `AndroidInsetsObserver.kt`, `AndroidBackHandler.kt`, `CameraPhotos.kt`, `AudioEncoder.kt`, `OpenWith.kt`, `PdfPrint.kt`, `SpellCheck.kt`), Android manifest, resources, and 10 JVM unit test suites |
| `android/play/AndroidManifest.xml`, `android/beside/AndroidManifest.xml` | Manifest overlays merged by `scripts/tauri-android-build.sh` for Google Play (`BRULION_ANDROID_PLAY=1`) and side-by-side (`BRULION_ANDROID_ID_SUFFIX`) builds |
| `web/src/shell/AndroidPlatformBridge.tsx`, `web/src/shell/AndroidShareSheet.tsx`, `web/src/rpc/nativeBridge.ts` | Frontend bridge for Android widgets, share intake, deep links, background checks, `FLAG_SECURE`, shortcuts, and `AgentService` |
| `scripts/tauri-android-build.sh`, `scripts/tauri-android-helpers.py`, `scripts/tauri-android-signing.py` | Staged APK/AAB builder, per-ABI `versionCode` & verification helpers, Gradle release-signing patcher |
| `scripts/fdroid-repo.sh`, `scripts/fdroid-new-keystore.sh`, `scripts/android-new-keystore.sh`, `scripts/check-fastlane-metadata.sh` | F-Droid repository builder, keystore generators, Fastlane metadata validator |
| `tests/android/` | Zero-dependency Node 22 Android emulator E2E suite (adb + WebView CDP) |

### Unit tests, lint & script checks

* **Kotlin plugin JVM unit tests & Android lint** (10 test suites covering alarms, wall-clock
  shifts, ring timeouts, share/automation parsing, widgets, inbox/journal appending, insets, Back
  handling, and audit regressions):
  ```sh
  (cd src-tauri/gen/android && \
    ./gradlew --no-daemon :tauri-plugin-brulion-android:testDebugUnitTest :tauri-plugin-brulion-android:lintDebug)
  ```
* **Rust Android cross-check:**
  ```sh
  (cd src-tauri && cargo clippy --locked --lib --target aarch64-linux-android -- -D warnings)
  (cd src-tauri && cargo build --locked --lib --target aarch64-linux-android)
  ```
* **Packaging & repository script tests:**
  ```sh
  bash tests/scripts/tst_tauri_android_helpers.sh
  bash tests/scripts/tst_tauri_android_signing.sh
  bash tests/scripts/tst_check_fastlane_metadata.sh
  bash tests/scripts/tst_fdroid_repo.sh
  python3 tests/scripts/tst_pages_workflows.py .
  ```

### End-to-end emulator tests (`tests/android/`)

`tests/android/brulion.e2e.test.mjs` drives the real Tauri v2 Android APK on an API 34 `x86_64`
emulator via `adb` and the WebView's Chrome DevTools Protocol (`tests/android/lib/{adb,cdp,app}.mjs`),
verifying first-run setup, journal typing with Polish diacritics, cold-start persistence, Share
intake, System Back, `AlarmManager` scheduling, and rotation/viewport resizing. For local commands,
agent automation snippets, and E2E build details (`BRULION_ANDROID_E2E=1`), see
[docs/TAURI.md](TAURI.md#android-end-to-end-tests).

### CI workflows

* `.github/workflows/tauri.yml` (`tauri-android-check`) — Clippy (`-D warnings`) and real
  `aarch64-linux-android` `libbrulion_lib.so` compilation on pushes/PRs touching `src-tauri/` or
  `rust/crates/`.
* `.github/workflows/tauri-android.yml` — staged parallel `prepare` → per-ABI `rust` matrix → `apk`
  packaging + `brulion-android` Kotlin unit tests & Android lint (also builds the `x86_64` E2E APK
  when called with `e2e: true`).
* `.github/workflows/android-e2e.yml` — builds the E2E APK and runs `tests/android/` on an API 34
  KVM emulator nightly, on `workflow_dispatch`, and on PRs labelled `e2e-android`.
* `.github/workflows/fastlane-metadata.yml` — validates `fastlane/metadata/android/` and its test
  suite.
* `.github/workflows/fdroid.yml` — tests `scripts/fdroid-repo.sh` on PRs and deploys GitHub Pages
  (download page, `repo/`, `app/`, `privacy.html`) after stable releases or site-source pushes.
* `.github/workflows/tauri-release.yml` — unified release pipeline calling `tauri-android.yml` and
  `fdroid.yml` ([docs/RELEASE_TAURI.md](RELEASE_TAURI.md)).

### A note on distribution

| | GitHub Releases & Brulion's F-Droid repo | Google Play (`BRULION_ANDROID_PLAY=1`) |
|---|---|---|
| Package ID | `io.github.januszbit.brulion` | `io.github.januszbit.brulion.play` (when configured for Play release; see [docs/GOOGLE_PLAY.md](GOOGLE_PLAY.md)) |
| Shared-storage notebook | Direct filesystem access (**All files access**) or optional SAF folder sync | **Storage Access Framework** picked folder (`TreeFolder.kt`, `android/play/AndroidManifest.xml` removes `MANAGE_EXTERNAL_STORAGE` and legacy storage permissions) |
| Exact alarms | `USE_EXACT_ALARM` (Android 13+) / `SCHEDULE_EXACT_ALARM` (Android 12) | `SCHEDULE_EXACT_ALARM` on all versions (`USE_EXACT_ALARM` removed by manifest overlay) |
| Package format | Per-ABI APKs (`arm64-v8a`, `armeabi-v7a`) | Universal 4-ABI `.aab` |
| Signing | Release key (`ANDROID_KEYSTORE_*` / `QT_ANDROID_KEYSTORE_*`) | Upload key (`PLAY_UPLOAD_KEYSTORE_*`) + Play App Signing |

For the full Play Console submission checklist, see [docs/GOOGLE_PLAY.md](GOOGLE_PLAY.md).
