# Manual device, account, and store checks

Checks and owner-only actions moved out of `TODO.md` because an automated CI/agent loop cannot
complete them without real hardware, store developer accounts, code-signing certificates, or live
third-party accounts. Delete an entry once verified by hand.

## AI and ACP

* **Remote MCP server (`brulion-cli mcp serve`, `docs/CLI.md`)** — try from claude.ai and ChatGPT
  themselves (also as started by Settings → AI → claude.ai and ChatGPT).
* **T3 Code chat features** — verify subscription limits read over the network with a real agent
  sign-in token.
* **AI agents (ACP)** —
  * try from a real phone in a real tailnet (`brulion-cli acp serve`, offer in notebook, pairing by
    tailnet identity, firewall port, Tailscale Serve header);
  * try tailscaled LocalAPI against a real `tailscaled` on Windows (named pipe) and macOS;
  * try a real agent from a real phone (foreground service with screen off, question notification
    and alarm ring with "Ring like an alarm when the AI asks");
  * try Gemini CLI (requires Google sign-in), real Node.js `npx.cmd` on Windows and macOS;
  * try Brulion's assistant as an ACP agent (`brulion-cli acp agent`) inside a real Zed and a
    JetBrains IDE.
* **Live app tools over ACP on a real phone** — `brulion_app_*` calls when asleep for long,
  screenshot over a mobile network, and with `services.brulion-acp`.
* **Other Brulions' devices and threads** — real phone in a real tailnet steered from a laptop and
  vice versa (including phone-published threads listed on a paired desktop, a message sent from
  desktop to the phone, and phone-asleep `504` handling, PR #507); remote PTY terminal opened from
  a physical Android phone over Tailscale against a workstation running `brulion-cli acp serve
  --projects` (mobile soft keyboard and Polish diacritics, quick-keys, orientation resize,
  background/foreground reconnect, and terminal close on leaving the thread, PR #516); sending
  gallery photos, camera photos (WebView file chooser), and pasted screenshots from a paired
  Android phone over Tailscale and mobile data (up to 11 MiB with 120 s timeout) and confirming the
  pictures appear in both the phone's remote transcript and the workstation thread (PR #518);
  Windows desktop agent sharing (`acp_share_start` loopback grant) driving live desktop threads
  (`chats`, `chatSend`, `chatAnswer`) from a paired phone; browser build publishing; whether a
  remote device's agent is signed out.
* **AI chat and writing assistant on real devices** —
  * real phone: photo from camera app for a message, dictation with Google's recognizer and with
    none (GrapheneOS, `docs/ANDROID.md`), chat notifications (including `brulion_app_chat_notify`)
    and side chat pane (`/btw`);
  * desktop: Claude summarized thinking (`thoughts = true`) with a real key, dictation with a real
    microphone on Windows;
  * browser: picture picker in a real browser, chat notifications with a real tab in front.
* **Code mode on Windows and macOS** — try Code mode by hand on Windows and macOS.
* **Code mode (external dependency)** — multi-repository projects and custom worktree layouts
  (waiting on T3 Code `t3.json` fields, `docs/CODE.md`).

* **Writing help on real devices and with a real provider** (PR #1013) — (1) with an OpenAI-compatible
  and an Anthropic account, in the desktop app and in the browser edition (CORS of the provider's
  endpoint): "Translate" with an instruction of your own gives a translation in the tone asked for;
  (2) Android: the system Back button in the dialog with a typed instruction or an unused suggestion
  asks first, and Back in the question returns to the work; (3) macOS (WKWebView) and Windows
  (WebView2): the six styles can be clicked with the mouse in Polish and German at the smallest
  window width; (4) a phone turned sideways, and a phone with the keyboard open: the dialog's footer
  and the question stay reachable.
* **Enter and `@` in the chat on a phone** — with Gboard: `Enter` in the agent's message starts a
  new line; `@` and a few letters open the list of files, and a tap writes the path while a word is
  being composed (PR #1020).

## Local models on the device

* **Windows hardware** — real model answering on Windows (speed vs Linux), transcription, semantic
  search, and a user folder with Polish letters in its path.
* **Phone and GPU measurements** — mid-range phone measurements (`docs/PERFORMANCE.md`), reading
  system text and tools back from disk on a phone, Adreno GPU OpenCL backend, hot-phone thermal
  throttling while charging (Pixel big-core cap).
* **Android foreground service for local models** — answering behind another app and with the
  screen off, switching between `dataSync` and `specialUse`, copying a picked custom model from a
  document provider, and Google Play acceptance of `specialUse` (`docs/GOOGLE_PLAY.md`).
* **Tool result length on Pixel** — try 12 000 vs 4 000 characters on the Pixel before changing the
  default rule in `asystent`.
* **Store policies** — F-Droid and Google Play rules for downloading non-FOSS model weights.

## Extensions, Gym, and mobile UI

* **Extensions on real devices** — new view controls (date dialog, slider, text area) and type
  checker on a real Android phone; browser hostile-extension self-test in Safari on macOS and iOS.
* **App as code (`brulion.app`)** — bottom navigation and keyboard toolbar extension buttons tapped
  on a real phone.
* **Gym** — exercise pictures and rest-timer notification with the app closed on a real phone (and
  deciding whether a desktop quit should use a system scheduled notification).
* **Start screen on real devices** — on an Android phone: recent notebook on shared storage without
  "All files access" (shown as available, opening asks) and row `×` touch targets; in the browser
  build: single notebook without folder field.
* **Floating bottom pill on Agents and Projects screens on a real phone** — on a real Android phone
  (PR #951), confirm the floating pill (`Dziennik | Zadania | Szukaj | Agenci`) stays visible on
  Agents and Projects without overlapping the bottom composer chips, honors Android navigation-bar
  safe-area insets, and hides cleanly when the real soft keyboard opens (and returns on dismiss).
* **Context-menu long-press on a real Android device/WebView** — on a real Android device/emulator
  (PR #967), verify long-press on a search result, a link, a thread row, and a calendar event opens
  the action sheet without also activating/opening the item, and confirm OS text-selection handles
  still win over a long-press inside note text.
* **WASM plugins with a real provider and on a phone** — `brulion.ai` from an approved WebAssembly
  plugin (`Plugins/`) with a real provider account and with a model on the device: the answer
  arrives, the app stays usable meanwhile, and switching the plugin off ends the request. App Lock
  with a PIN: open a plugin's view, lock the app while its `brulion.ai` waits, unlock: the view is
  drawn again and nothing was written meanwhile. Android: approve a WASM plugin note with "Run this
  version", turn Restricted mode off, run its command from the palette, and one that calls
  `brulion.ai` (originally PR #1029; Luau was retired in `v0.60.0`).
* **The keyboard bar in a phone's browser** — Safari on iOS and Firefox on Android with the web
  edition: edit a block, then leave the view or undo; the bar goes and the navigation pill comes
  back (PR #1022).

## Editor, media, drawings, PDF, spell check, Vim

* **Block click-to-caret on a real phone** — on a physical Android device (WebView), tap the end
  and the middle of a block, of a task with date chips, and of a wrapped line; verify the caret and
  the keyboard's first typed letter land at the tapped position (PR #341; `tests/android/` has no
  layout-exact tap on rendered text).
* **Rich-text paste (`text/html`) and plain-text paste on real OS engines** — on macOS
  (`WKWebView`), Windows (`WebView2`), and a physical Android phone (PR #956), verify pasting
  formatted HTML from a browser or office app inserts sanitized Markdown, `Ctrl/Cmd+Shift+V` on
  macOS/Windows pastes plain text without conversion, and Android's long-press "Paste" / "Paste as
  plain text" behave as expected.
* **Pictures from the internet on a real phone** — panning a zoomed picture with a finger and edge
  Back gesture, pasting an address copied in Chrome via text menu "Paste", export with "Include
  copies".
* **Drawings on real devices and external apps** —
  * "Merge drawings" by hand with real Syncthing conflicts and a real Nextcloud server;
  * real Android tablet with a stylus (in the app and browser): pressure-sensitive stroke width,
    eraser end and side button, lasso selection, Polish letters from on-screen keyboard in text on
    a drawing, inserting lecture PDF pages from the notebook folder without duplicating into
    attachments, writing on a slide, dark backdrop, rotated PDF page;
  * resize/rotation handles and "Style" panel with stylus and finger on real tablet and phone;
  * drawing board and sketch on a real phone and tablet: draw with a thumb laid flat and with a finger
    while the palm rests beside it; the stroke stays and the palm draws nothing (a touch of 50 CSS px
    or more, about 8 mm, is taken for a palm when a 1.5 times smaller one comes within 300 ms, so a
    flat thumb has to stay below that; #1068);
  * real excalidraw.com clipboard round-trip (`Ctrl+C`) and grouped labels in polygons;
  * real Obsidian vault round-trip for `*.excalidraw.md` (Embedded Files, `[[…]]` links, back-of-card
    notes, erasing a stroke while open in Obsidian, drawing on a slide), also of a drawing first
    saved in Brulion as "Excalidraw note" (PR #1057).
* **Sharing outside Android** — Chrome/Edge on Android (installed PWA → Share → Brulion closed and
  open); Windows Explorer ("Open with → Brulion" on `.md`/`.txt`, multiple files, window on top,
  default app unchanged); Linux file managers (GNOME Files, Dolphin under Wayland; Cinnamon/Xfce
  under X11 cursor behavior); AppImage integrated via Gear Lever or AppImageLauncher.
* **PDF viewer** —
  * real phone and tablet: pinch/scroll smoothness, edge Back gesture, search on Android 15+,
    "Open in another app" with real PDF/DOCX/XLSX/MP3 apps, Safari on iOS, ordinary Firefox with
    pdf.js, 100+ MB lecture scans memory on phone;
  * real phone, tablet, and desktop: text selection, table of contents, links, passwords, two-page
    spread, annotations from real PDFs;
  * Brulion-authored annotations opened in Acrobat, Okular, and pdf.js, and long-press Note on a
    real phone.
* **Spell checking on real devices** — Android system spell checker (Gboard, Polish and English)
  including underlines, suggestions, and turning system spell check off; Windows program folder
  with Polish letters in its path; whole-page underlining battery/latency on a real Android phone.
* **0.54.0 on a real Android phone** — only the emulator lane tries some of it:
  * Home (PR #1057): type Polish text with Gboard into a block, the "add a block" row, a property and
    the title, each time press Home, swipe the app away from the recent apps and start it again: the
    text is there once. Coming back without swiping keeps the field and the caret. The same with an
    app lock that locks in the background;
  * font size (PR #1057): with a large system font, five cold starts show the same size, and the
    keyboard does not change it; a zoom of 110% stays after the keyboard, a change of theme and a
    restart;
  * drawings (PR #1057): change a drawing on a computer and let Syncthing bring it while the phone has
    it open; saving on the phone does not replace it and takes another name;
  * encrypted note (PR #1040): open one and wait until its time is over, once with the app in front
    and once behind another app: its text leaves the screen;
  * "Log set" (PR #1055): the form opens without the keyboard, whole numbers get the number keyboard,
    and a plank asks for seconds.
* **Vim mode with hardware keyboard** — Android phone and browser build: `Ctrl+O`/`Ctrl+I`/`Ctrl+V`,
  AltGr letters as arguments, `H`/`M`/`L`, and visual block in source mode.
* **Audio, video, and voice notes** — playback, video poster, MediaRecorder voice notes, and
  microphone permissions on a real Android phone; real browsers (Safari MP4 recording, video over
  scrolling canvas, microphone permission); live transcription while recording a long note on a
  real Android phone and checking M4A playback in Android players and Obsidian. On Linux, play an embedded MP4 in the installed `.deb`, `.rpm`, and AppImage packages (PR #388).
* **Photo and scan from camera on a real Android phone** — camera photo and multi-page scan
  (including when Android kills Brulion while camera is in front), corner dragging with finger
  (magnifier check), Done straightening latency on slower phone, page detection on real photos
  (light desk, glare, curved book page).
* **On-device automation** — Tasker, Automate, and MacroDroid on a real phone (result broadcast,
  provisional reminder ringing), Quick Settings tiles and launcher shortcuts in a real launcher,
  `brulion://` links from Firefox/Chrome on Linux and Windows, `registerProtocolHandler` in Chrome,
  Edge, and Firefox.
* **File dialogs** — Windows (import/export/Image/log), AppImage in real GNOME and KDE sessions
  (portal dialog), Android with Google Drive (import and "Save…"), browser on a phone (multiple
  files at once).
* **First letters and pasted text** — Windows (AltGr) and macOS (Option), Vim mode: `o` and at once
  `@`, `{`, `ą`; all are typed. A plain paste from a real terminal on each system (GNOME Terminal
  puts `text/html` too) (PR #1014).
* **Taps on a real phone** — just above and below the gap between two one-line blocks: the nearer
  one is edited; on "Doing": the status menu opens; on a wrapped task's second line: the task is
  edited (PR #1032).

## Views, calendar, reminders, and imports

* **Views on real touch devices** — Dataview `CALENDAR` with a finger on a real phone; Flashcards
  session and whole-note review on a real phone and tablet; Markdown table cell selection with a
  hardware keyboard on real desktop/tablet/browser.
* **Habits between two versions** (PR #1049) — a phone with 0.54.0 and a computer still on 0.53.0
  that share a notebook over Syncthing: tick a habit on each, today and on a past day, sync, then
  update the computer; no tick is lost on either side.
* **What the device store keeps on a real Android phone** (PR #1011) — rate flashcards, save a task
  query and make a page a favourite, then swipe the app away from the recent apps (or
  `adb shell am kill` while it is in the background) and start it again: everything is kept. With
  several thousand cards, see that a rating does not stutter: the save is made under the shell's
  lock, and a phone's `fsync` may be slower than the 2 ms measured on the desktop.
* **Bases table grid clipboard on macOS and Windows** — verify `Cmd+C`/`Cmd+V`/`Cmd+X` on macOS
  (`WKWebView`) and `Ctrl+C`/`Ctrl+V`/`Ctrl+X` on Windows (`WebView2`) against the native system
  clipboard (including multi-cell TSV paste and Polish diacritics; PR #314 verified Linux WebKitGTK
  and headless Chromium).
* **CalDAV against real servers** — Nextcloud, Fastmail, iCloud, Baïkal (Digest), interop with
  Thunderbird and DAVx⁵ / Tasks.org, Android background alarm arming, RFC 6638 free/busy against
  real servers, and Google CalDAV (needs OAuth).
* **Reminder chips on a real phone** — long press on an edited ⏰ chip with Android / GrapheneOS
  text selection handles.
* **Android battery optimisation & late reminders on real OEM phones** — on a real Android phone
  (e.g. Samsung One UI, Xiaomi MIUI/HyperOS, Pixel) (PR #947), open *Settings → Reminders* and
  *Settings → Android → Background services*, confirm **Battery optimisation** initially reports
  **Optimised**, tap **Battery settings** to confirm Android's battery-optimisation list opens (or
  falls back cleanly to App Info on OEMs without the list), set Brulion to **Unrestricted**,
  navigate back to Brulion, and confirm the row updates immediately to **Unrestricted** without
  restarting the app and scheduled reminders arrive on time while the screen is locked; verify on
  both Direct/F-Droid and Google Play (`BRULION_ANDROID_PLAY=1`) builds that no
  `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` manifest permission is requested.
* **Cloud imports with real accounts and data** — OneNote (throttling of large notebook, real HTML
  with ink/math/positioned outlines), Todoist real account (including completed tasks older than
  3 months, archived projects, comments with files on completed tasks, confirming `limit=200` and
  `note_count` on `tasks/completed/by_completion_date`, and confirming `/api/v1/comments?task_id=`
  returns `{results, next_cursor}`), Airtable real tokens/attachments, recent macOS
  `NoteStore.sqlite` schemas.
* **Attachment search & OCR on real data** — Windows with UB Mannheim Tesseract installer, AppImage
  on Ubuntu/Fedora with system `tesseract-ocr`, real lecture scans (hundreds of MB) on a slower
  laptop, "Make searchable" output checked in external PDF apps, real Word/LibreOffice/Calibre/
  Google Docs exports on phone and AppImage, and product decision on on-demand mobile OCR.
* **The docked task card on real screens** — an Android phone with a gesture and with a button
  navigation bar (the card's lower edge clear of the pill) and with the keyboard open on its date
  field; a tablet at 820 px (PR #1021).

## Privacy, security, sync, and sharing

* **End-to-end encrypted sync** — real phone opening a notebook encrypted on a laptop; PBKDF2
  (600 000 rounds) timing on phone.
* **App lock and encrypted notes** — fingerprint/face unlock on a real phone, recent apps preview
  and widget placeholders in a real launcher, sensitive clipboard behavior in Gboard, encrypted
  page edited on two devices via Nextcloud, and interop with Obsidian Meld Encrypt.
* **Backups and bounded-memory sync** — Android cloud document-tree folder backup, "Restore from a
  file…" with `content://` documents and browser picks on real devices, memory usage of large
  sync/import on a real phone, non-renaming Android document providers, and product decision on
  whether backups should also carry AI chats (`.brulion/chats/*.json`).
* **Publishing** — github.com (Pages, custom domain, secondary rate limits with hundreds of
  pictures, password-protected site), real Nextcloud (password policy, older OCS), nginx WebDAV
  (`dav-ext` module), protected pages in Safari and mobile browsers.
* **Shared notebooks** — two people editing on a real Nextcloud 28+ and Syncthing; product decision
  on whether real-time collaborative editing is needed.
* **Notebooks from GitHub / Forgejo / GitLab** — real github.com (fresh fork + PR, CRLF/Polish blob
  IDs, anonymous rate limit, fine-grained token, thousands of files, empty repo first commit,
  browser CORS), real codeberg.org and gitlab.com (CORS, subgroups, thousands of files, empty
  project); OAuth device flow (needs registered OAuth app); product decision on plain Git on
  Android (`gix` / no `git` binary).
* **App Lock on real devices** — Android with a PIN and with biometrics, and a desktop: `Ctrl+J` or a
  tap into the journal, lock at once, type the PIN: every character is in the lock's field, the
  journal holds none, and no keyboard comes up under the biometric question (PR #1014). Android:
  with a PIN set, stop the app and start it again: the lock screen, the fingerprint question if it
  is on, the unlock, then the notebook; a share and a `brulion://` link sent while it was locked
  arrive after the unlock (PR #1031). With "hide in recent apps": change the font size with the app
  open, then look at the recent apps; the content must stay hidden (PR #1025).
* **Conflicts with real Syncthing** — two devices: change one note on both while Brulion is open on
  one of them; the conflict shows by itself, and "Keep both" syncs back as one note. Android: a
  conflict copy written while Brulion is in front, and the replace question with the on-screen
  keyboard open (PR #1023).

## Platforms, distribution, Windows, and real-hardware performance

* **Stores and repositories (owner actions)** — submit Flathub, winget PR, AUR package, Homebrew
  tap, and verify on real Windows, Arch, and macOS; Google Play Console setup (developer account,
  12-tester 14-day closed test, foreground-service video declaration, first upload), Android
  developer verification, and deciding the owner-owned e-mail address (or dropping the e-mail
  button) for AI response reports (`src-tauri/src/ai.rs` currently falls back to
  `security@brulion.app`, PR #391); Web Clipper store listings (Chrome Web Store, Edge Add-ons,
  signed AMO) and checks on Brave/macOS/Windows/Flatpak browsers.
* **Brulion's own F-Droid repository on a real phone** (`docs/ANDROID.md`, "Brulion's own F-Droid
  repository") — after the first GitHub Pages deployment by `fdroid.yml`: add the repository in
  F-Droid (and Droid-ify or Neo Store) from the page's button and from its QR code, install Brulion
  from it over an APK installed from GitHub Releases (same signature, no uninstall), and check that
  the client offers the next release as an update with its "what's new"; test per-ABI `versionCode`
  upgrade install over released `v0.48.0` (`48000`) with the release key on 64-bit (`arm64-v8a`) and
  32-bit (`armeabi-v7a`, confirming F-Droid offers the 32-bit APK and `adb install -r` of the older
  APK fails with `INSTALL_FAILED_VERSION_DOWNGRADE`); open the download page on an Android phone,
  Windows, an Apple Silicon Mac, an Intel Mac and an iPad and check which download button each gets.
* **Signed Windows builds & tester feedback** — code-signing certificate for installer/binaries to
  remove SmartScreen warning and "(test version)" label (`docs/WINDOWS.md`); collect desktop
  feedback from tester.
* **WebView2 browser accelerator keys on Windows** — on a real Windows desktop build (PR #944),
  verify `F5`, `Ctrl+R`, `Ctrl+Shift+R`, `Ctrl+P`, `F3`, and `F12` do not trigger WebView2's
  built-in reload, browser print dialog, browser find bar, or DevTools; confirm clipboard
  (`Ctrl+C`/`Ctrl+V`/`Ctrl+X`), undo/redo (`Ctrl+Z`/`Ctrl+Y`), caret movement/selection keys, and
  Brulion's own shortcuts (in-page find `Ctrl+F`, global search `Ctrl+Shift+F`, print from
  page/PDF actions, and diagram/canvas/UI zoom) continue to work normally (synthetic DOM events do
  not reach WebView2 browser accelerators).
* **Fetching and running a CI desktop build on Raspberry Pi 4 (`aarch64`)** — on the Raspberry Pi 4
  host without compiling (PR #950), run `scripts/app-control.sh up --pr <N>` and
  `scripts/app-control.sh scenes scripts/app-control-scenes/core.json --pr <N>` against a PR that
  published `brulion-desktop-linux-aarch64` and confirm `scripts/ci-build.sh fetch` verifies
  `SHA256SUMS`, wraps the binary via `nix/packages/ci-app.nix`, and captures settled screenshots
  cleanly.
* **Uncaught JS error channel across native WebViews** — in a debug build on Linux (WebKitGTK),
  macOS (WKWebView), Windows (WebView2), and Android (`chrome://inspect`) (PR #945), run
  `setTimeout(() => { throw new Error('probe') })` and `Promise.reject(new Error('probe'))` in the
  WebView console and verify both appear in `brulion-cli app state` (`jsErrors.count === 2`) /
  `window.__BRULION_JS_ERRORS__.snapshot()`.
* **Desktop first frame on macOS (WKWebView) — dark & light themes** — launch the signed/built
  Brulion macOS app in Nocny 2 (dark) and Papier 2 (light) themes (PR #948); confirm the window
  appears without an unpainted white flash in dark mode or a dark flash in light mode, and that
  auxiliary windows (`Quick Capture`, `Tray Calendar`, detached note window) match the active theme
  background.
* **⌘Q with a note's own window of another notebook, on macOS** (PR #1057) — with Source mode on,
  open a note in a new window, put a folder in the place of its file and type there; then open
  another notebook in the main window. The note's window stays, names its notebook and offers "Copy
  the text"; ⌘Q asks about that text and "Keep editing" keeps the app. With the file back and the
  first notebook open again, the text is saved.
* **Desktop first frame on Windows (WebView2) — dark & light themes** — launch Brulion on Windows
  in Nocny 2 (dark) and Papier 2 (light) themes (PR #948); confirm the window appears without an
  unpainted white WebView2 flash in dark mode or a dark flash in light mode, and still appears
  within ~1.5 s via the safety fallback if WebView script loading is delayed.
* **Shortcut notation on macOS** — on a real Mac (PR #1008), confirm the command palette's quick
  capture row and the shortcut field in Settings → System show `⌘⇧Space`.
* **⌘Q on macOS** — on a real Mac, with Settings → Editor → Source mode on, open a note, put a folder
  in the place of its file and type: once the app says that the text could not be saved, ⌘Q and
  Brulion → Quit Brulion must ask about it and "Keep editing" must keep the app; without such a text
  both must quit at once. The menu item keeps its place, name and shortcut. (Quit in the Dock and
  logging out end the app without asking: docs/TAURI.md, "A Source editor that cannot save".)
* **Tablet rail labels on Android and Windows** — at a window or screen width of about 820 px on
  Android (WebView) and Windows (WebView2) (PR #1008), confirm in English, Polish and German that
  the rail's long labels are not clipped and break only at a hyphen.
* **iOS / iPadOS / macOS native apps** — product scope (alarms, folder access, Syncthing on iOS).
* **More interface languages** — beyond English, Polish, and German (`CLAUDE.md`, `web/src/i18n/`).
* **Real-hardware performance measurements** — indexing, list refresh, undo, no-change sync,
  source-mode typing, background view build, memory PSS, photo-page memory, and Graph view
  pan/zoom/drag on a real phone, Raspberry Pi, Windows Direct3D, and mobile browser.
* **Scrollbars under overlays on Wayland** — a real Linux desktop with GPU compositing: scroll a long
  page and open a block menu, a link menu and an image over the scrollbar; no scrollbar is drawn
  over them. Checked so far only on Xvfb with software rendering (PR #1030).
* **Linux / NixOS Wayland high-refresh monitor (120–360 Hz)** (PR #1196) — launch Brulion on a
  physical 120–360 Hz KDE Plasma Wayland display (`DP-1` `2560×1440@360 Hz`) and compare smooth
  scrolling, CSS transitions, and `requestAnimationFrame` cadence with default settings vs
  `BRULION_WEBKIT_CAP_60FPS=1` (confirming idle CPU/wakeups stay near zero and
  `prefers-reduced-motion` is respected).
* **Linux GTK4 native shell — live Wayland/X11 IBus/fcitx5 IME & Orca speech synthesis** (PR #1215)
  — in a real interactive Wayland/X11 desktop session with IBus or fcitx5 and Orca running, compose
  Polish diacritics (`zażółć gęślą jaźń`) and dead-key sequences in the GTK4 Markdown editor and
  search/title inputs while debounced saves occur, and confirm Orca speaks view labels, ARIA states,
  save/error announcements, and App Lock lock/unlock transitions without ever speaking PIN/password
  characters.
* **Windows WinUI 3 native shell — live Narrator/UIA inspection & Authenticode signing** (PR #1220)
  — on a physical Windows 11 machine, build and launch `Brulion.WinUI.csproj` with Windows Narrator
  / Inspect.exe to verify live UIA announcements across EN/PL/DE, `Escape` dismissal with focus
  return, and `AppLockCoverOverlay` (never echoing PIN/password characters), and sign the release
  package with the owner's Authenticode certificate.
* **macOS & iOS SwiftUI native shell — XCFramework build, live VoiceOver & Xcode XCUITest** (PR #1226)
  — on a physical Mac with Xcode and an iOS Simulator / physical iPhone, run
  `blood/native-shells/apple-swiftui/scripts/build-ios-xcframework.sh`, link `BrulionFFI.xcframework`
  via `BRULION_XCFRAMEWORK_PATH` in Xcode, and verify live macOS/iOS VoiceOver speech announcements
  (EN/PL/DE with zero PIN/passphrase echo), Polish dead-key/IME composition during saves, and
  interactive Xcode XCUITest flows.
* **Android Kotlin / Jetpack Compose native shell — physical TalkBack/IME QA & F-Droid cutover sign-off** (PR #1227)
  — run `.github/workflows/native-android-e2e.yml` (`e2e-native-android` / `workflow_dispatch`) on
  the `arm64-v8a` emulator and verify on a physical `arm64-v8a` Android device: live TalkBack speech
  announcements (EN/PL/DE, zero PIN/passphrase echo), Gboard Polish diacritics (`ąćęłńóśźż`)
  composition, hardware Back gesture, recents-screen hiding (`FLAG_SECURE`), `AlarmManager`/Glance
  widget delivery, and owner sign-off before switching `packaging/fdroid/io.github.januszbit.brulion.yml`
  from Tauri v2 (noting Blood `v0.0.30` builds `arm64-v8a` only).
