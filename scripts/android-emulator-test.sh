#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The helpers defined inside a mode run through check/wait_for, which shellcheck cannot follow.
# shellcheck disable=SC2329
#
# End-to-end test of Brulion's Android part on an emulator (x86_64, Android 16 / API 36):
#   1. the app APK starts and keeps running (no crash), notification channels exist;
#   2. the bridge self-test APK (src/platform/android/selftest): JNI calls work, reminders are
#      armed in AlarmManager (the past one skipped), the reminder and the alarm notification
#      fire on their channels, the alarm turns into "Missed alarm" after its ring time,
#      notification taps reach C++ (cold start and while running, Polish path), "Done" in a
#      task reminder's notification removes it and reaches C++ with the day of the tap — at once
#      with the app on screen, at the next start when the app's process was gone (queued); the
#      ends of extensions' timers (brulion.timer: scheduleTimer, TimerAlarms.kt) armed apart from the
#      reminders — the reminder rounds keep them —, ringing with "OK" alone, a cancelled one never,
#      one with the app's process gone; an AI agent on another computer at work (AgentService.kt):
#      a foreground service of type dataSync with its notification on the channel "agents", Qt's
#      event loop going on with the app in the background, "Zatrzymaj" in the notification reaching
#      C++, which ends it.
# Needs an x86_64 Linux host with KVM. Build both APKs first:
#   BRULION_ANDROID_ABIS=x86_64 BRULION_ANDROID_SELFTEST=1 scripts/android-build.sh
# With --keyboard instead: the editing toolbar on the on-screen keyboard (docs/ANDROID.md,
# "On-screen keyboard") — the sample notebook's journal stream and a page, a block edited with a
# finger, the system's keyboard up: the toolbar sits right on its top edge (the IME window's frame
# from dumpsys against the app's KeyboardInsets log and the screenshot), follows its slide frame
# by frame on Android 11+ (the window keeps its size), stays there while the journal scrolls; when
# Back hides the keyboard the bottom navigation comes back and the toolbar goes with the keyboard
# while the block stays edited (the shell's log, UiAutomator's tabs); a tap on the text brings the keyboard back, the toolbar
# on it and the navigation away again;
# a last screenshot in the dark theme (the system bars' icons). Needs a DEBUGGABLE APK (Qt passes
# app arguments and environment only to those):
#   BRULION_ANDROID_ABIS=x86_64 BRULION_ANDROID_BUILD_TYPE=Debug scripts/android-build.sh
# With --selection instead: selecting and copying blocks with a real finger (docs/UI.md "Selecting
# and copying") — a long press on a block's text in the journal (the selection mode: the keyboard
# stays down, the band, the grips, the selection tools docked at the bottom), a tap extending it,
# "Copy" ("Copied 2 blocks"), Back.
# Screenshots of each step (sel-*.png); the same debuggable APK.
# With --camera instead: a photo for an AI chat message from the system's camera app (docs/ANDROID.md
# "Camera and dictation") — a new conversation of the AI chat, a few words in its field, the
# paperclip's "Take a photo" ("Zrób zdjęcie"): the camera app (the image's Camera, its emulated back
# camera) comes to the front and the photo's record is in the app's cache before it (photos.json,
# pending). Once with the app's process alive: Shutter, Done — the photo is a picture of the field
# ("Take the picture off" ("Usuń obrazek z wiadomości")) and a JPEG of the notebook, the cache's
# copy and record gone. Then the case Android makes when a camera needs the memory: the app's
# process killed (`am kill`) while the camera app is in front, Shutter, Done — Android starts the
# app anew for the answer; the new process takes the photo once the notebook is open, and the new
# conversation shows the words written before and both photos. Screenshots cam-*.png; the same
# debuggable APK.
# With --voice instead: a voice note where Qt's Android backend takes no samples (docs/UI.md "Voice
# notes" → Text while recording) — the app started with BRULION_TEST_MICROPHONE (a made-up voice
# fed to the recorder), quick capture's "Voice note" ("Szybka notatka" → "Notatka głosowa"), a few seconds,
# "Save" ("Zapisz"): the samples written as WAV here, then AudioEncoder.kt (MediaCodec, MediaMuxer)
# makes them an .m4a in the notebook (an MPEG-4 file, "ftyp"), no WAV left there or in the cache.
# Screenshots voice-*.png; the same debuggable APK.
# With --folders instead: folders, links and tags with a real finger — a tap on a #tag in the
# journal opens its page (not created by looking at it; the drawer opened on it shows the page's
# row in the tree, within the list's view) and Back returns; the path parts of a link
# [[Projekty/Remont mieszkania]] appended to today's journal are link nodes of their own — a tap
# on "Projekty" opens the folder's pages, on "Remont mieszkania" the page, a long press on
# "Projekty" its menu ("Show folder", "Copy folder path"); the editing toolbar's "More" opens
# the block menu, "Copy link" copies a reference to the block (its id written into the
# note, the copy pasted back into another block with Ctrl+V on Android 13+); the drawer's
# "Pages" header "+" makes a folder (its name typed on the keyboard, "Create" tapped while the
# keyboard still composes the word; the drawer shows it above its sync footer); a page's "⋯" in
# the folder tree → "Move to…" (the bottom sheet, the folder searched for, what the move
# rewrites) moves it there, and the files say so: the page in its new folder, the query filter
# naming its old folder rewritten. Rows of the drawer are dragged into its view before a tap
# (drawer_tap).
# Screenshots of each step (fl-*.png); the same debuggable APK.
# With --share instead: "Share → Brulion" (docs/ANDROID.md) — text shared to ShareActivity
# while the app runs (the share dialog, "Save": a block of today's journal, no date parsing), a
# .md file on shared storage shared through MediaStore after a cold start (a new page, its bytes
# kept, CRLF too), a picture refused (no dialog: ShareActivity accepts text/* only), several files
# selected in the system's file manager and shared (two text files and a picture: the picture
# listed as not a text file, or left out when the share sheet does not offer Brulion for it; a
# block per text file in today's journal), and the copies in files/share-in removed. Screenshots of each step (sh-*.png); the same debuggable APK.
# With --automation instead: brulion:// links and Tasker's intents (docs/ANDROID.md "Automation") —
# a VIEW link opens a view and a day; a write without the key asks "Zapisać z linku?" and writes
# after "Zapisz"; the notebook's key made in Settings → Automatyzacja; a write with the key sent as a
# broadcast to AutomationReceiver while the app is killed lands in the notebook through the
# ":automation" process without the app's own process (Polish text, under a heading), a task with a
# reminder through the activity arms a provisional reminder, a wrong key and a request without the
# key sent as a broadcast write nothing (the result broadcast says why in the log); the Quick
# Settings tiles (`cmd statusbar`) open quick add's window, and the launcher's shortcuts are
# published. Screenshots of each step (au-*.png); the same debuggable APK.
# With --widgets instead: the home-screen widgets (docs/ANDROID.md "Widgets") — the sample
# notebook publishes their snapshot when the app leaves the front; the three widgets are placed
# through the launcher's widget picker (tap a preview, "Add"); quick add with the app killed writes
# into today's journal at once (Qt not even loaded), a task for today shows in the tasks widget,
# a time and "Alarm" write "⏰!" and arm a provisional native reminder, an entry without a
# snapshot or with the notebook's folder gone (never made again) waits in the inbox and the app
# writes it at its next start, with the app alive in the background the provisional reminder
# gives way once the app is back in front, a tap on a widget's task
# opens the note; the calendar's month buttons; screenshots of each widget light and dark, the
# tasks widget made taller (tomorrow's tasks) and the calendar lower (the agenda only) with the
# launcher's resize handles (wg-*.png). Needs a google_apis image (adb root: quick add and the
# widgets' receiver are not exported) and the same debuggable APK.
# With --web-pictures instead: pictures from the internet (docs/ANDROID.md "Pictures from the
# internet") — a notebook whose journal has a picture over https (a public site,
# BRULION_WEBPICTURE_HTTPS) and one over http from a server this script starts on the host (the
# emulator reaches it at 10.0.2.2; cleartextTrafficPermitted is false): "Show" fetches each into the
# cache; after a restart in airplane mode both show from the cache; a tap opens the viewer (actual
# size and back, Back closes it), a long press the menu ("View picture", "Save to notebook", "Open
# in browser", "Copy picture address"); with the cache cleared and no network "Show" says why ("No
# connection to …") and "Try again" works once the network is back; "Save to notebook" writes the
# picture into assets/ and the note's link to it; "Open in browser" hands the address to a browser.
# Screenshots of each step (wp-*.png); the same debuggable APK.
# With --done instead: "Done" in a task reminder's notification of the app itself (docs/ANDROID.md
# "Reminders and alarms") — a notebook whose journal has two tasks with reminders a few minutes
# ahead: the first one's "Done" tapped with the app on screen marks the task done in the note at
# once (`[x]` and `✅ <the day of the tap>`); the second one's tapped with the app's process gone
# leaves the note as it is until the next start, which writes it. Screenshots (dn-*.png); the same
# debuggable APK.
# With --background instead: the background check of the notes (docs/ANDROID.md "Checking notes in
# the background") — a notebook with a reminder three hours ahead, opened in the app (its reminder
# armed, the check's target kept), the app's process gone (am kill); then, as Syncthing would, that
# reminder is deleted from the journal and a note "Z komputera.md" ("From the computer") with a
# reminder three minutes ahead appears; the system's job run at once (cmd jobscheduler run -f): the
# check's own process (":background") reads the notebook and ends, the armed set is the new one (the
# old reminder gone), its status is kept, and the new reminder rings while Brulion is still closed;
# with the app on screen the job leaves the reminders to it. Logs (bg-*.txt, the check's own log);
# the same debuggable APK.
# With --drawing instead: text on a drawing with the on-screen keyboard (docs/UI.md "Drawing
# editor") — a notebook whose journal embeds a drawing (tests/data/drawing/auto_theme.svg): a tap
# on the embed opens the drawing editor, the bar at the bottom has "Text" on screen (a phone held
# upright: two lines), a tap on the paper opens the text's editor and the keyboard, words typed on
# the keyboard's keys with a pause longer than the 1.2 s save timer between them (the editor and
# the keyboard stay), the editor's ✓ writes the text — the drawing's file then holds it as a text
# element — and the keyboard goes; a second text started at once after the first one is written
# (while the save timer runs) stays open as well and is written too. Screenshots (dr-*.png); the
# same debuggable APK.
# With --stylus instead: a stylus's pressure reaches the drawing editor (docs/ANDROID.md "Tests and
# diagnostics", the stylus) —
# `adb shell input stylus` presses with 1.0 only, so scripts/android-stylus/BrulionPen.java (built
# here with the SDK's android.jar and d8, run by app_process as the shell user: no root) injects
# stylus MotionEvents with the pressures asked for. A new drawing (0 bytes) opened with --route:
# a stylus line with pressure 0.1 → 0.9 is saved with its pressures (simulatePressure false, from
# the first to the last point: the lift's pressure 0 is not the line's), adb's own stylus line (one
# pressure) is drawn as a line without pressure, the eraser end's tool type erases the first line,
# the barrel button (BUTTON_STYLUS_PRIMARY) the second, and once a stylus was seen a finger moves
# the paper instead of drawing. The drawing file is read back after each step; screenshots st-*.png;
# the same debuggable APK.
# With --pdf instead: PDFs (docs/UI.md "PDF viewer", docs/ANDROID.md "PDF") — tests/data/pdf/wyklad.pdf
# and zaszyfrowany.pdf in a notebook whose journal embeds both: the thumbnail is drawn (its tile's
# accessible name has the page count), the locked one names the password; a tap opens the viewer
# ("Page 1 of 3"), a swipe up reaches page 2, a pinch (two fingers injected by BrulionPen) zooms in;
# on Android 15+ (API 35) the search button is there and "gesla" finds "gęślą" once, below it there
# is none; TOTAL PSS after zooming in and scrolling through every page stays under 350 MB;
# "Open in another app" starts ACTION_VIEW of the FileProvider's content:// URI (or, with no
# PDF app in the image, the app's message); "Draw on this page" opens the drawing editor, its file
# in assets/ and its embed right after the PDF's line of the journal; Back → the viewer, Back → the
# journal. Screenshots pdf-*.png; the same debuggable APK
# (BRULION_EMULATOR_IMAGE="system-images;android-30;google_apis;x86_64": the search hidden).
# With --web-keyboard SITE_DIR instead: the web build (scripts/wasm-build.sh -> dist-wasm) in Android's
# browsers — Chrome (in the google_apis image), Brave 1.97.59 and Firefox 157.0.1 (pinned APKs,
# SHA-256 checked, cached in ~/.cache/brulion-web-browsers): the site served from the host under
# /brulion/ (scripts/web-test-server.py; http://10.0.2.2 in the emulator, a secure context), today's
# journal written into IndexedDB, the app opened with ?selftest=keyboard (its results POSTed to the
# server), a block tapped: the keyboard comes up and the editing toolbar sits right on it — on a
# screenshot no magenta row (the app paints the keyboard's room so) between the IME's top and the
# cyan toolbar (gap <= 3 px), and the browser shrank the page (interactive-widget=resizes-content);
# a word typed and Enter reach the block; the phone turned with the keyboard up and back (the toolbar
# at the window's bottom, the keyboard counted as up where it stays: Firefox; Chrome and Brave hide
# it); Back hides the keyboard and leaves the toolbar docked right on the bottom navigation, which
# comes back, nothing magenta. Each browser runs again with
# ?keyboard=visual (the browser's default), for the record (Brave's brave-browser#60074: a gap).
# The app's readings are kept (samples-<browser>-<mode>.jsonl) and printed as rows of
# tests/app/tst_keyboardinsets.cpp; screenshots wk-*.png. docs/WEB.md "On-screen keyboard (phone)".
# With --relaunch instead: Android recreates the activity while the app starts (a configuration
# change no app can handle itself, CONFIG_ASSETS_PATHS: a display cutout overlay of the framework
# toggled at once after `am start`, at a few delays; started as by a tapped notification) — before
# Qt started, the app restarts itself with the same intent and the notification's note
# (BrulionActivity, StartupRelaunch.kt) instead of keeping a blank window: that note is on screen
# and Qt logs (brulion.*); every attempt's outcome is listed (relaunched before Qt started / after /
# not at all). Screenshots rl-*.png; the same debuggable APK.
# With --pickers instead: the system's file pickers that FilePicker shows (docs/UI.md "File pickers";
# no QtQuick.Dialogs since L9) — files in the shared Download folder: Import → "Choose files…" brings
# DocumentsUI to the front (ACTION_OPEN_DOCUMENT), a note tapped there comes back to the import's
# preview under its name; "Choose a folder…" (ACTION_OPEN_DOCUMENT_TREE) → a folder of notes → "Use
# this folder" → "Allow": the preview of its notes; Export → "Export…" opens the system's "Save"
# (ACTION_CREATE_DOCUMENT) with the export's file name filled in (EXTRA_TITLE), "Save" writes the
# ZIP into Download (DocumentsUI opens in the folder used last: the one picked before). Checked on
# Android 16 (API 36). Screenshots pk-*.png; the same debuggable APK.
# With --device-folder instead: the app for Google Play's way to a Syncthing folder (docs/ANDROID.md
# "A folder picked in the system's dialog"), with its debuggable APK (package
# io.github.januszbit.brulion.play, no "All files access"): a folder of notes on shared storage
# (/sdcard/Documents/Notatki, as a Syncthing folder: a journal page with a reminder, Polish names, the notebook's
# settings); the start screen (--onboarding) offers "Choose a folder…" ("Wybierz folder…") and no
# path to type; DocumentsUI's folder picker → the folder → "Use this folder" → "Allow"; the app's
# copy of the notes in files/Folders/Notatki (the folder's settings kept, the first copy before the
# notebook opened); a note written into the folder behind the app's back (as Syncthing does) comes
# in at the next start, and a note changed in the app's copy goes out to the folder; the sync
# center's Syncthing tab shows the folder. Screenshots df-*.png. Build the APK:
#   BRULION_ANDROID_PLAY=1 BRULION_ANDROID_AAB=0 BRULION_ANDROID_ABIS=x86_64 \
#     BRULION_ANDROID_BUILD_TYPE=Debug BRULION_LOCAL_AI=OFF scripts/android-build.sh
# With --local-ai instead: the model on the device (docs/ANDROID.md "A model on the phone") in the
# debuggable APK built with the model runner (libbrulion_localai.so and llama.cpp's libraries in
# lib/x86_64). The default model's files on the host — BRULION_LOCAL_MODEL and
# BRULION_LOCAL_PROJECTOR, as for ctest's tst_ai_llama (1.3 GB; the test downloads nothing) — are
# copied into the app's storage (files/models) as a download leaves them; the emulator runs with
# 6 GB of memory (the AVD's 2 GB hold Android and little more). Settings → AI: "On
# this device" ("Na tym urządzeniu") is offered and chosen, the model's files are found ("Remove"
# ("Usuń") in place of "Download"), and the app's start loaded nothing of the model runner (the
# libraries Android's loader was asked for, in the log: Qt's, none of llama.cpp's — they are in
# the APK, but not among those Qt's loader loads at the start). "Check" ("Sprawdź") gets the
# model's answer — the plugin and llama.cpp's libraries loaded from the APK by their names, the
# processor plugin chosen (the emulator's processor has no AVX2: the AVX2 plugin refuses, the
# SSE4.2 one is taken), the model and its picture part read from the app's storage, an answer
# written (the log of brulion.ai.local: "… opened: N tokens at once, ggml-cpu-sse42, N threads,
# in N s", "… answered: N tokens read in N s (N kept from before), N written in N s"), and while
# it answers the app's window keeps the screen on (FLAG_KEEP_SCREEN_ON among the window's flags
# in dumpsys, gone again once the answer is there), and on Android 14+ the foreground service
# AgentService runs as specialUse (its type in `dumpsys activity services`, the service gone after
# the answer); a second "Check" is answered by the model still in memory (opened once); no crash.
# Screenshots la-*.png.
# Pictures are not looked at here (ctest's tst_ai_llama and tst_ai_localplugin do that with the
# same code on the desktop).
# With --chat instead: the AI chat on a phone (docs/UI.md "AI chat") — the sample notebook with the
# assistant on an OpenAI-compatible server of the test's own on the host (10.0.2.2, answering after
# 8 s; its requests in chat-requests.jsonl), set in the app's settings file. A message sent and the
# app sent behind the home screen at once: its answer comes as Android's notification of the app
# (AndroidNotifier::showMessage, the answer's words in it), and the conversation shows it when the
# app is back. "/btw" with a question: the side chat's pane opens in place of the conversation (a
# phone's width), answered there, and Back closes it — the conversation again. Screenshots ch-*.png.
# With --remote-agent instead: an AI agent on another computer driving the app on the phone
# (docs/CLI.md "The app's live tools") — `brulion-cli acp serve` on the host (the emulator reaches it
# at 10.0.2.2) with the tests' fake ACP agent (tests/app/shell/fakeacpagent.cpp); the app pairs by
# the `acp pair` link (brulion://pair, "Pair" tapped: the host lists the device), its agent gets
# "Let it change the app while it runs", and three prompt links sent to it make it call the app's
# live tools through acp serve's tunnel — the app's state and a screenshot of its window (written on
# the host, the phone's size) with the app in front, behind the home screen (the agent's foreground
# service and its notification while the call waits) and with the screen off; the conversation
# keeps each answer. Needs the host's brulion-cli and the fake agent (BRULION_EMULATOR_CLI,
# BRULION_EMULATOR_ACP_AGENT). Screenshots ra-*.png.
# With --lock instead: the app lock (docs/ANDROID.md "App lock", docs/UI.md "App lock") — Settings →
# Privacy ("Prywatność"): "Set a PIN…" with the on-screen keyboard (no FLAG_SECURE while the lock is
# off or unlocked); the next start is locked (the lock screen's keypad, nothing of the notes in the
# accessibility tree, the window secure: a screenshot black across the middle — dumpsys's copy of
# the flags follows the window's next relayout, up to half a minute later), a wrong PIN keeps it
# locked, the right one typed on the keypad brings the journal back; leaving it (Home) makes the
# window secure at once (the app's log: "FLAG_SECURE on"), the widgets' snapshot is the locked one
# and, on Android 13+, the recent apps hold no real screenshot of Brulion (mIsRealSnapshot=false);
# back after more than a minute (a phone's default) it is locked again, after a few seconds not
# (and no longer secure); "Hide Brulion's screen" → "Always" keeps it secure while unlocked; with a
# screen lock set on the emulator (`locksettings set-pin`), "Use the phone's lock" and "Lock now":
# the system's prompt asks for the phone's PIN and unlocks Brulion. Screenshots lk-*.png (those
# taken while the window is secure are black); the same debuggable APK.
# --selection, --folders, --share, --widgets, --web-pictures, --done and --pickers find what they tap by its accessible name (UiAutomator reads Qt's
# accessibility tree; the keyboard's keys from its dump of every window),
# so they work on other screens and Android versions too (checked: Android 16 and 11, Pixel 6).
# They run the app in Polish (--locale pl) and the sample notebook in Polish, so they look for the
# Polish labels: the comments name a label by its English source text, the Polish one the script
# matches in parentheses where it helps (e.g. "More" ("Więcej")).
#
# Usage: scripts/android-emulator-test.sh [APP_APK SELFTEST_APK]
#        scripts/android-emulator-test.sh --keyboard [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --selection [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --camera [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --voice [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --folders [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --share [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --automation [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --widgets [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --web-pictures [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --done [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --background [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --drawing [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --stylus [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --pickers [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --device-folder [DEBUG_PLAY_APK]   (default dist-android/brulion-<version>-x86_64-play.apk)
#        scripts/android-emulator-test.sh --pdf [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --relaunch [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --local-ai [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --lock [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --chat [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --remote-agent [DEBUG_APP_APK]
#        scripts/android-emulator-test.sh --web-keyboard [SITE_DIR]   (default dist-wasm)
#   default: dist-android/brulion-<version>-x86_64.apk, dist-android/brulion-selftest-<version>-x86_64.apk
# Environment (optional):
#   ANDROID_SDK_ROOT         Android SDK (default ~/.cache/brulion-android-sdk); the emulator and
#                            the system image are installed with its sdkmanager when missing
#   BRULION_EMULATOR_IMAGE   default "system-images;android-36;google_apis;x86_64" (--keyboard,
#                            --selection and --folders also run on older ones, e.g. android-30)
#   BRULION_EMULATOR_PORT    console port (default 5584; adb serial emulator-<port>; 5554-5584:
#                            the emulator warns that adb may not work with others)
#   BRULION_EMULATOR_OUT     logs and screenshots (default dist-android/emulator-test)
#   BRULION_EMULATOR_PACKAGE the app's package (default io.github.januszbit.brulion; an APK built
#                            with BRULION_ANDROID_ID_SUFFIX=.test: io.github.januszbit.brulion.test)
#   BRULION_EMULATOR_BOOT_SECONDS  how long the emulator may take to come up (default 120; a busy
#                            machine's cold boot takes longer)
#   BRULION_EMULATOR_GPU     the emulator's -gpu mode (default swangle_indirect)
#   BRULION_EMULATOR_VULKAN  1: the guest has Vulkan (default 1, but 0 for --web-keyboard: Chrome's
#                            Vulkan on the host's SwiftShader crashed the emulator in half the runs)
#   BRULION_EMULATOR_MEMORY  the emulator's memory in MB (default: the AVD's 2 GB; --local-ai: 6144)
#   BRULION_LOCAL_MODEL      --local-ai: LFM3-VL 2B's file on the host, under its name at Hugging
#                            Face (LFM3-VL-2B-QAD-Q4_0.gguf; src/core/ai/local.cpp) — the former
#                            default, which the app keeps when its files are there and nothing
#                            was chosen (LocalAi::keptChoice)
#   BRULION_LOCAL_PROJECTOR  --local-ai: its picture part (mmproj-LFM3-VL-2B-Q8_0.gguf)
#   BRULION_EMULATOR_CLI     --remote-agent: the host's brulion-cli (default build/src/cli/brulion-cli)
#   BRULION_EMULATOR_ACP_AGENT --remote-agent: the fake ACP agent (default
#                            build/tests/cli/cli_fake_acp_agent: ctest's tst_cli_acp_host builds it)
#   BRULION_WEBPICTURE_HTTPS --web-pictures: the public https picture (default: Google's logo)
#   BRULION_WEBPICTURE_PORT  --web-pictures: the host's port of the http picture (default 8765)
#   BRULION_WEB_PORT         --web-keyboard: the host's port of the site (default 8123)
#   BRULION_WEB_BROWSERS     --web-keyboard: the browsers tested (default "chrome brave firefox")
#   BRULION_WEB_BROWSERS_CACHE --web-keyboard: the browsers' APKs (~/.cache/brulion-web-browsers)
#   BRULION_WEB_RETRY        --web-keyboard: 0 — a run with a failed check is not run once more
# On NixOS the emulator runs under steam-run (its bundled libraries expect an FHS system).
set -euo pipefail

ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
SCRIPT="$ROOT/scripts/$(basename -- "${BASH_SOURCE[0]}")"
cd "$ROOT"

info() { printf '\n\033[1;36m==> %s\033[0m\n' "$*"; }
die() {
  printf '\033[1;31merror:\033[0m %s\n' "$*" >&2
  exit 1
}

case ${1:-} in -h | --help)
  awk 'NR > 2 && /^#/ { sub(/^# ?/, ""); print; next } NR > 2 { exit }' "$SCRIPT"
  exit 0
  ;;
esac

[[ -e /dev/kvm ]] || die "no /dev/kvm: the x86_64 emulator needs KVM"

if [[ -e /etc/NIXOS && -z ${BRULION_ANDROID_IN_NIX_SHELL:-} ]]; then
  export BRULION_ANDROID_IN_NIX_SHELL=1
  exec nix shell nixpkgs#jdk21_headless nixpkgs#unzip --command bash "$SCRIPT" "$@"
fi

VERSION=$(sed -nE 's/^[[:space:]]*VERSION[[:space:]]+([0-9]+\.[0-9]+\.[0-9]+).*/\1/p' CMakeLists.txt | head -n 1)
KEYBOARD=0
SELECTION=0
CAMERA=0
VOICE=0
FOLDERS=0
SHARE=0
AUTOMATION=0
WIDGETS=0
WEBPICTURES=0
DONE=0
BACKGROUND=0
DRAWING=0
STYLUS=0
PICKERS=0
DEVICEFOLDER=0
PDF=0
RELAUNCH=0
LOCALAI=0
LOCK=0
CHAT=0
REMOTEAGENT=0
WEBKEYBOARD=0
if [[ ${1:-} == --keyboard ]]; then
  KEYBOARD=1
  shift
elif [[ ${1:-} == --selection ]]; then
  SELECTION=1
  shift
elif [[ ${1:-} == --camera ]]; then
  CAMERA=1
  shift
elif [[ ${1:-} == --voice ]]; then
  VOICE=1
  shift
elif [[ ${1:-} == --folders ]]; then
  FOLDERS=1
  shift
elif [[ ${1:-} == --share ]]; then
  SHARE=1
  shift
elif [[ ${1:-} == --automation ]]; then
  AUTOMATION=1
  shift
elif [[ ${1:-} == --widgets ]]; then
  WIDGETS=1
  shift
elif [[ ${1:-} == --done ]]; then
  DONE=1
  shift
elif [[ ${1:-} == --background ]]; then
  BACKGROUND=1
  shift
elif [[ ${1:-} == --drawing ]]; then
  DRAWING=1
  shift
elif [[ ${1:-} == --stylus ]]; then
  STYLUS=1
  shift
elif [[ ${1:-} == --pickers ]]; then
  PICKERS=1
  shift
elif [[ ${1:-} == --device-folder ]]; then
  DEVICEFOLDER=1
  shift
elif [[ ${1:-} == --pdf ]]; then
  PDF=1
  shift
elif [[ ${1:-} == --relaunch ]]; then
  RELAUNCH=1
  shift
elif [[ ${1:-} == --local-ai ]]; then
  LOCALAI=1
  shift
elif [[ ${1:-} == --lock ]]; then
  LOCK=1
  shift
elif [[ ${1:-} == --chat ]]; then
  CHAT=1
  shift
elif [[ ${1:-} == --remote-agent ]]; then
  REMOTEAGENT=1
  shift
elif [[ ${1:-} == --web-pictures ]]; then
  WEBPICTURES=1
  shift
elif [[ ${1:-} == --web-keyboard ]]; then
  WEBKEYBOARD=1
  shift
fi
if ((WEBKEYBOARD)); then
  SITE_DIR=${1:-dist-wasm}
  [[ -f $SITE_DIR/index.html && -f $SITE_DIR/brulion.wasm ]] || die "$SITE_DIR is not the web build (scripts/wasm-build.sh)"
  SITE_DIR=$(cd -- "$SITE_DIR" && pwd)
else
  APP_APK=${1:-dist-android/brulion-$VERSION-x86_64.apk}
  ((DEVICEFOLDER)) && APP_APK=${1:-dist-android/brulion-$VERSION-x86_64-play.apk}
  SELFTEST_APK=${2:-dist-android/brulion-selftest-$VERSION-x86_64.apk}
  [[ -f $APP_APK ]] || die "$APP_APK not found (build it: BRULION_ANDROID_ABIS=x86_64 BRULION_ANDROID_SELFTEST=1 scripts/android-build.sh)"
  ((KEYBOARD || SELECTION || CAMERA || VOICE || FOLDERS || SHARE || AUTOMATION || WIDGETS || WEBPICTURES || DONE || BACKGROUND || DRAWING || STYLUS || PICKERS || DEVICEFOLDER || PDF || RELAUNCH || LOCALAI || LOCK || CHAT || REMOTEAGENT)) ||
    [[ -f $SELFTEST_APK ]] ||
    die "$SELFTEST_APK not found"
fi
if ((REMOTEAGENT)); then
  RA_CLI=${BRULION_EMULATOR_CLI:-build/src/cli/brulion-cli}
  RA_AGENT=${BRULION_EMULATOR_ACP_AGENT:-build/tests/cli/cli_fake_acp_agent}
  [[ -x $RA_CLI && -x $RA_AGENT ]] ||
    die "--remote-agent needs the host's brulion-cli and the fake ACP agent: BRULION_EMULATOR_CLI, BRULION_EMULATOR_ACP_AGENT (scripts/dev-build.sh brulion-cli cli_fake_acp_agent)"
  RA_CLI=$(realpath "$RA_CLI")
  RA_AGENT=$(realpath "$RA_AGENT")
fi
if ((LOCALAI)); then
  LOCAL_MODEL=${BRULION_LOCAL_MODEL:-}
  LOCAL_PROJECTOR=${BRULION_LOCAL_PROJECTOR:-}
  [[ -f $LOCAL_MODEL && -f $LOCAL_PROJECTOR ]] ||
    die "--local-ai needs the default model's files: BRULION_LOCAL_MODEL and BRULION_LOCAL_PROJECTOR (src/core/ai/local.cpp names them and where they come from)"
fi

SDK=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/.cache/brulion-android-sdk}}
IMAGE=${BRULION_EMULATOR_IMAGE:-system-images;android-36;google_apis;x86_64}
PORT=${BRULION_EMULATOR_PORT:-5584}
BOOT_SECONDS=${BRULION_EMULATOR_BOOT_SECONDS:-120}
SERIAL=emulator-$PORT
OUT=${BRULION_EMULATOR_OUT:-dist-android/emulator-test}
PKG=${BRULION_EMULATOR_PACKAGE:-io.github.januszbit.brulion}
# The app for Google Play has a package of its own; the code's namespace (the activity's class) stays.
((DEVICEFOLDER)) && PKG=io.github.januszbit.brulion.play
ACTIVITY=$PKG/io.github.januszbit.brulion.android.BrulionActivity
EXTRA=io.github.januszbit.brulion.android.extra
export ANDROID_SDK_ROOT=$SDK ANDROID_HOME=$SDK
export ANDROID_USER_HOME=${ANDROID_USER_HOME:-$HOME/.cache/brulion-android-user}
export ANDROID_AVD_HOME=$ANDROID_USER_HOME/avd
mkdir -p "$OUT" "$ANDROID_AVD_HOME"
rm -f -- "$OUT"/*

if [[ -z ${JAVA_HOME:-} ]]; then
  JAVA_HOME=$(dirname -- "$(dirname -- "$(readlink -f -- "$(command -v java)")")")
  export JAVA_HOME
fi
sdkmanager=$SDK/cmdline-tools/latest/bin/sdkmanager
avdmanager=$SDK/cmdline-tools/latest/bin/avdmanager
image_dir=$SDK/$(tr ';' '/' <<<"$IMAGE")
packages=()
[[ -x $SDK/emulator/emulator ]] || packages+=(emulator)
[[ -x $SDK/platform-tools/adb ]] || packages+=(platform-tools)
[[ -d $image_dir ]] || packages+=("$IMAGE")
if ((${#packages[@]})); then
  info "Installing ${packages[*]}"
  yes 2>/dev/null | sh "$sdkmanager" --sdk_root="$SDK" --licenses >/dev/null || true
  sh "$sdkmanager" --sdk_root="$SDK" --install "${packages[@]}" | grep -v '^\[' || true
fi
[[ -d $image_dir ]] || die "system image $IMAGE was not installed"

AVD=brulion-test-$(tr ';' '-' <<<"$IMAGE" | sed 's/^system-images-//')
if [[ ! -f $ANDROID_AVD_HOME/$AVD.ini ]]; then
  info "Creating the AVD $AVD"
  echo no | sh "$avdmanager" create avd --force -n "$AVD" -k "$IMAGE" -d pixel_6 >/dev/null
fi

# A busy host lets the emulator's adb connection drop for a moment: the command fails with "device
# offline" (or the device "not found") without having run, and `set -e` ended a whole run there
# (--chat, 2026-11-28). It waits for the device then (a minute at most) and runs once more, twice.
ADB_ERR="$OUT/adb-error.txt"
adb() {
  local try rc
  for try in 1 2 3; do
    rc=0
    "$SDK/platform-tools/adb" -s "$SERIAL" "$@" 2>"$ADB_ERR" || rc=$?
    if ((rc == 0)) || ! grep -q -E "device offline|device '[^']*' not found" "$ADB_ERR" || ((try == 3)); then
      cat "$ADB_ERR" >&2
      return "$rc"
    fi
    echo "    adb: the device went offline ($*): waiting for it" >&2
    timeout 60 "$SDK/platform-tools/adb" -s "$SERIAL" wait-for-device 2>/dev/null || true
  done
}
emulator=("$SDK/emulator/emulator")
if [[ -e /etc/NIXOS ]] && command -v steam-run >/dev/null; then emulator=(steam-run "${emulator[@]}"); fi

# The adb server outlives the test: started here with none of the test's open files but the
# standard ones. It inherited a lock its caller held (`flock ~/work/emulator.lock …`) and kept it
# after the test — every later emulator test waited for it.
(
  for fd in /proc/"$BASHPID"/fd/*; do
    fd=${fd##*/}
    if ((fd > 2)); then eval "exec $fd>&-" 2>/dev/null || true; fi
  done
  exec "$SDK/platform-tools/adb" start-server
) </dev/null >/dev/null 2>&1 || true
info "Starting the emulator ($AVD, $SERIAL)"
# Software rendering through ANGLE: swiftshader_indirect leaves black stripes on Qt Quick
# buttons, so its screenshots would show a broken UI.
emulator_args=(-gpu "${BRULION_EMULATOR_GPU:-swangle_indirect}")
# Chrome draws with Vulkan when the guest has it: the host's SwiftShader Vulkan decoder segfaulted
# in about half of the --web-keyboard runs (GitHub Actions, wasm.yml). Without it Chrome, Brave and
# Firefox draw with GLES (ANGLE on the host), as the emulator's own UI does.
if [[ ${BRULION_EMULATOR_VULKAN:-$((WEBKEYBOARD ? 0 : 1))} == 0 ]]; then
  emulator_args+=(-feature -Vulkan)
fi
# A model on the device takes about 2 GB: more memory than the AVD's own 2 GB.
emulator_memory=${BRULION_EMULATOR_MEMORY:-$((LOCALAI ? 6144 : 0))}
if ((emulator_memory > 0)); then
  emulator_args+=(-memory "$emulator_memory")
fi
emulator_pid=""
http_pid=""
watchdog_pid=""
cleanup() {
  [[ -z $watchdog_pid ]] || kill "$watchdog_pid" 2>/dev/null || true
  [[ -z $http_pid ]] || kill "$http_pid" 2>/dev/null || true
  "$SDK/platform-tools/adb" -s "$SERIAL" emu kill >/dev/null 2>&1 || true # (not adb(): nothing to wait for)
  sleep 3
  [[ -z $emulator_pid ]] || kill "$emulator_pid" 2>/dev/null || true
}
trap cleanup EXIT
emulator_alive() { [[ -n $emulator_pid ]] && kill -0 "$emulator_pid" 2>/dev/null; }
stop_emulator() { # a hung emulator: its qemu killed (its launcher, steam-run's bwrap, ends with it)
  local -a qemu
  mapfile -t qemu < <(pgrep -f "qemu-system-[^ ]* -avd $AVD -port $PORT " || true)
  ((${#qemu[@]} == 0)) || kill -KILL "${qemu[@]}" 2>/dev/null || true
  [[ -z $emulator_pid ]] || kill -KILL "$emulator_pid" 2>/dev/null || true
  wait "$emulator_pid" 2>/dev/null || true
}
# A frozen emulator (its process alive, adb's calls to it waiting forever) is stopped once it has
# not answered adb for 3 minutes, as a crashed one: the waiting calls fail and the test goes on
# (the web keyboard test starts the emulator again). A drop of adb's connection (the screen turned,
# adb root) lasts seconds.
start_watchdog() {
  [[ -z $watchdog_pid ]] || kill "$watchdog_pid" 2>/dev/null || true
  (
    trap - EXIT
    silent_since=""
    while kill -0 "$emulator_pid" 2>/dev/null; do
      sleep 15
      if timeout 20 "$SDK/platform-tools/adb" -s "$SERIAL" shell true >/dev/null 2>&1; then
        silent_since=""
      elif [[ -z $silent_since ]]; then
        silent_since=$SECONDS
      elif ((SECONDS - silent_since >= 180)); then
        echo "    the emulator has not answered adb for 3 minutes: it is stopped" >&2
        stop_emulator
        break
      fi
    done
  ) &
  watchdog_pid=$!
}
# The emulator started (a fresh device: -wipe-data) and booted, its screen unlocked. Its log goes to
# emulator.log, an earlier one's (a crashed emulator started again) to emulator-<n>.log.
emulator_starts=0
start_emulator() {
  if ((emulator_starts > 0)); then
    mv -f -- "$OUT/emulator.log" "$OUT/emulator-$emulator_starts.log" 2>/dev/null || true
  fi
  emulator_starts=$((emulator_starts + 1))
  "${emulator[@]}" -avd "$AVD" -port "$PORT" -no-window -no-audio -no-boot-anim -no-snapshot -wipe-data \
    "${emulator_args[@]}" >"$OUT/emulator.log" 2>&1 &
  emulator_pid=$!
  timeout "$BOOT_SECONDS" "$SDK/platform-tools/adb" -s "$SERIAL" wait-for-device || die "the emulator did not come up (see $OUT/emulator.log)"
  local _
  for _ in $(seq 1 "$BOOT_SECONDS"); do
    [[ $(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r') == 1 ]] && break
    emulator_alive || die "the emulator stopped while booting (see $OUT/emulator.log)"
    sleep 2
  done
  [[ $(adb shell getprop sys.boot_completed | tr -d '\r') == 1 ]] || die "the emulator did not finish booting"
  adb shell input keyevent 82 >/dev/null 2>&1 || true # unlock
  start_watchdog
  echo "booted: $(adb shell getprop ro.build.version.release | tr -d '\r') (API $(adb shell getprop ro.build.version.sdk | tr -d '\r'))"
}
start_emulator

failures=0
check() { # <description> <command...>
  if "${@:2}"; then
    printf '  \033[32mPASS\033[0m %s\n' "$1"
  else
    printf '  \033[31mFAIL\033[0m %s\n' "$1"
    failures=$((failures + 1))
  fi
}
# (grep reads it all: `grep -q` leaves at its first match, and adb, cut off, fails the pipe — pipefail.)
log_has() { adb logcat -d | grep -- "$1" >/dev/null; }
running() { [[ -n $(adb shell pidof "$PKG" | tr -d '\r') ]]; }
not_running() { ! running; }
notification_on() { # <id> <channel>
  adb shell dumpsys notification --noredact | grep -E "pkg=$PKG .*id=$1 " -A 12 | grep -q "channel=$2"
}
channels_ok() { # Brulion's notification channels exist (its AppSettings section of the dump)
  adb shell dumpsys notification >"$OUT/dumpsys-notification-app.txt"
  local section
  section=$(awk -v key="AppSettings: $PKG " 'index($0, key) { on = 1; next } /AppSettings: / { on = 0 } on' \
    "$OUT/dumpsys-notification-app.txt")
  [[ -n $section ]] || section=$(<"$OUT/dumpsys-notification-app.txt")
  local channel
  for channel in reminders alarms missed-alarms; do
    grep -q "mId='$channel'" <<<"$section" || return 1
  done
}
wait_for() { # <seconds> <command...>
  local deadline=$((SECONDS + $1))
  while ((SECONDS < deadline)); do
    "${@:2}" && return 0
    emulator_alive || return 1
    sleep 3
  done
  return 1
}

# --- the editing toolbar on the keyboard (--keyboard) -------------------------------------------

screen_size=$(adb shell wm size | sed -nE 's/.*: ([0-9]+)x([0-9]+).*/\1 \2/p' | tail -n 1)
read -r SCREEN_W SCREEN_H <<<"$screen_size"
DENSITY=$(adb shell wm density | sed -nE 's/.*: ([0-9]+).*/\1/p' | tail -n 1)
ime_shown() { adb shell dumpsys input_method | grep -qE 'mInputShown=true|isInputViewShown=true'; }
ime_hidden() { ! ime_shown; }
# The top of the keyboard on screen (physical px): the visible IME insets source of
# `dumpsys window displays` — "type=ime frame=[l,t][r,b] visible=true" (Android 12+), "type=ITYPE_IME
# frame=… visibleFrame=[l,t][r,b] visible=true" (Android 11).
ime_top() {
  adb shell dumpsys window displays >"$OUT/dumpsys-displays.txt"
  adb shell dumpsys window InputMethod >"$OUT/dumpsys-ime.txt"
  grep -E 'InsetsSource .*type=(ime|ITYPE_IME) .*visible=true' "$OUT/dumpsys-displays.txt" | head -n 1 |
    awk '{ v = ""; f = "";
           if (match($0, /visibleFrame=\[[0-9]+,[0-9]+\]/)) { v = substr($0, RSTART, RLENGTH); gsub(/.*,|\]/, "", v) }
           if (match($0, / frame=\[[0-9]+,[0-9]+\]/)) { f = substr($0, RSTART, RLENGTH); gsub(/.*,|\]/, "", f) }
           print (v != "" && v > 0) ? v : f }'
}
# The app's last settled report: KeyboardInsets (logical px, C++) …
app_overlap() {
  adb logcat -d | grep -oE 'On-screen keyboard (shown|hidden), overlap [0-9]+ px \(platform\)' | tail -n 1 |
    sed -nE 's/.*overlap ([0-9]+) px.*/\1/p'
}
# … and the observer's own (ImeInsets.kt, physical px): "view <top>..<bottom>: overlap <px>".
observer_report() {
  adb logcat -d -s BrulionIme:D | grep 'animating=false' | tail -n 1 |
    sed -nE 's/.*view [0-9]+\.\.([0-9]+): overlap ([0-9]+) .*/\1 \2/p'
}
# What the app shows ends at the keyboard's top: the bottom of Qt's view minus the reported overlap
# is the IME's top (±3 px; a window the system resized above the keyboard reports 0), and C++ got
# the same overlap (±1 dp).
keyboard_matches() {
  local top report overlap
  top=$(ime_top)
  report=$(observer_report)
  overlap=$(app_overlap)
  echo "    IME top ${top:-?} px; Qt's view ends at ${report% *} px, covered ${report#* } px; KeyboardInsets ${overlap:-?} dp"
  [[ -n $top && -n $report && -n $overlap ]] || return 1
  awk -v top="$top" -v r="$report" -v ov="$overlap" -v d="$DENSITY" 'BEGIN {
    split(r, a, " "); bottom = a[1]; px = a[2]
    gap = bottom - px - top; if (gap < 0) gap = -gap
    dp = px * 160 / d - ov; if (dp < 0) dp = -dp
    exit !(gap <= 3 && dp <= 1) }'
}
keyboard_reported_hidden() { adb logcat -d | grep 'On-screen keyboard' | tail -n 1 | grep -q 'hidden, overlap 0'; }
# The shell's last settled layout while typing (AppShell.qml, logical px): "Typing: the content
# ends <end> px above the window's bottom (keyboard <k> px, navigation bar <s> px, bottom
# navigation <n> px), editing toolbar docked" ("Typing ended" once neither is there). With the
# keyboard up the navigation is away (0) and the view ends at the keyboard's top.
typing_report() {
  adb logcat -d | grep -oE "Typing: the content ends [0-9]+ px above the window's bottom \(keyboard [0-9]+ px, navigation bar [0-9]+ px, bottom navigation [0-9]+ px\), editing toolbar (docked|not docked)" |
    tail -n 1
}
typing_ended() { adb logcat -d | grep -E "Typing: the content ends|Typing ended" | tail -n 1 | grep -q 'Typing ended'; }
toolbar_gone_tabs_back() { # the bottom navigation's Kalendarz on screen, no editing toolbar (UiAutomator)
  ui_dump
  ui_nodes 'Kalendarz' | grep -q . && ! ui_nodes 'Narzędzia edycji' | grep -q .
}
toolbar_on_keyboard_report() {
  local report
  report=$(typing_report)
  [[ $report =~ ends\ ([0-9]+)\ px.*keyboard\ ([0-9]+)\ px,.*bottom\ navigation\ 0\ px.*toolbar\ docked$ ]] &&
    ((BASH_REMATCH[2] > 0 && BASH_REMATCH[1] == BASH_REMATCH[2]))
}
app_shot() { adb exec-out screencap -p >"$OUT/$1.png" || true; }
# JSON as one of the app's arguments (a route), for Qt's QProcess::splitCommand (Qt for Android
# splits applicationArguments so): quoted, every literal quote tripled.
json_arg() { printf '"%s"' "${1//\"/\"\"\"}"; }
start_app() { # <app arguments> [more am start arguments]
  local try
  for try in 1 2; do
    adb shell am force-stop "$PKG"
    adb logcat -c
    adb shell am start -W -n "$ACTIVITY" --es applicationArguments "'$1'" \
      --es extraenvvars_QT_LOGGING_RULES "brulion.platform.debug=true" "${@:2}" >/dev/null
    sleep 25
    # A freshly booted emulator still applies its overlays for a while: a configuration change no
    # app can handle itself (CONFIG_ASSETS_PATHS, "Config changes=80000000"), so Android relaunches
    # the activity. Relaunched before Qt started, the app restarts itself (BrulionActivity,
    # StartupRelaunch.kt) — with the same intent, so the arguments stay; it needs a few more seconds.
    if adb logcat -d -s BrulionActivity:W | grep -q 'recreated before Qt started'; then
      echo "    (Android relaunched the activity while the app started: the app restarted itself)"
      sleep 15
      return 0
    fi
    # Relaunched after Qt started, Qt restarts the app itself with a bare launcher intent: none of
    # the arguments above (docs/ANDROID.md). Not what a mode tests: started once more, settled.
    adb logcat -d | grep -q 'finishDrawing of relaunch: Window{[^}]*BrulionActivity' || return 0
    if ((try == 1)); then
      echo "    (Android relaunched the activity after Qt started: Qt restarted the app without its arguments — started again)"
    else
      echo "    (relaunched after Qt started again: the mode's checks go on with what is on screen)"
    fi
  done
}
# Reports of the keyboard observer (ImeInsets.kt logs each one with this property set).
ime_frames() { adb logcat -d -s BrulionIme:D | grep -c 'animating=true' || true; }
android_api=$(adb shell getprop ro.build.version.sdk | tr -d '\r')

# --- items on screen found by their names (every mode but the self-test) ---------------------------

# Qt for Android gives its accessibility tree to UiAutomator (its service turns accessibility on):
# items are found on screen by their accessible names (content-desc: a button's label and its
# shortcut, a block's text, a toast with a button; plain labels have none).
ui_dump() {
  adb shell rm -f /sdcard/brulion-ui.xml
  adb shell uiautomator dump /sdcard/brulion-ui.xml >/dev/null 2>&1 || true
  adb exec-out cat /sdcard/brulion-ui.xml >"$OUT/ui.xml" 2>/dev/null || true
}
# The bounds "x1 y1 x2 y2" of the nodes whose text or content-desc is the whole ERE, in the last
# dump (ui.xml), top to bottom. Only those on the screen: a row scrolled away or hidden keeps its
# node (bounds 0,0,0,0). Bounds are not clipped to a scrolling list, only to the window: a row
# scrolled under a list's bottom edge is "on screen" there (see drawer_view). Nothing found is no
# failure (an empty list): a failing grep made `xy=$(…)` in ui_tap fail, and `set -e` ended the
# whole script without a word where ui_tap was the last command of an `||` list.
ui_nodes() {
  sed 's/<node /\n<node /g' "$OUT/ui.xml" | { grep -E "(text|content-desc)=\"($1)\"" || true; } |
    sed -nE 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/p' |
    awk -v w="$SCREEN_W" -v h="$SCREEN_H" '$3 > $1 && $4 > $2 && $3 <= w && $4 <= h' | sort -n -k 2
}
# The centres "x y" of the nodes whose text or content-desc is the whole ERE, top to bottom (a new
# dump; as ui_nodes).
ui_find_all() {
  ui_dump
  ui_nodes "$1" | awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2) }' | sort -n -k 2
}
ui_has() { [[ -n $(ui_find_all "$1") ]]; }
ui_lacks() { ! ui_has "$1"; }
ui_y() { ui_find_all "$1" | head -n 1 | cut -d ' ' -f 2; } # <ERE>: the topmost one's centre
ui_tap() { # <ERE> [first|last] [pause]: a tap on the item named so (the topmost or the bottommost;
  # a dump taken while something moves can fail: tried again), then a pause (2 s)
  local xy="" _
  for _ in 1 2 3 4 5; do
    if [[ ${2:-first} == last ]]; then xy=$(ui_find_all "$1" | tail -n 1); else xy=$(ui_find_all "$1" | head -n 1); fi
    [[ -n $xy ]] && break
    sleep 2
  done
  if [[ -z $xy ]]; then
    echo "    not on screen: $1"
    return 1
  fi
  adb shell input tap "$xy"
  sleep "${3:-2}"
}
ui_show() { # <ERE> [swipes]: the page dragged up (8 times at most) until the item so named is on
  # screen, clear of the bottom
  local _ y
  for ((_ = 0; _ < ${2:-8}; _++)); do
    y=$(ui_y "$1")
    if [[ -n $y ]] && ((y < SCREEN_H * 80 / 100)); then return 0; fi
    adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 65 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 40 / 100)) 600
    sleep 2
  done
  echo "    not brought on screen: $1"
  return 1
}
# The drawer's list on screen, "top bottom" (in the last dump): below the notebook's row (its
# "Switch notebook" ("Przełącz notatnik")), above the sync footer ("Sync: …" ("Synchronizacja: …"));
# nothing when the drawer is closed. Its rows (and the "Pages" header above them) scroll inside it
# and keep their nodes outside it: a row under the footer is on screen for ui_find_all, and a tap on
# it lands on the footer — the sync center opened instead of the folder the tap was for (sweep2,
# 2026-10-29).
drawer_view() {
  local top bottom
  top=$(ui_nodes 'Przełącz notatnik' | head -n 1 | cut -d ' ' -f 4)
  bottom=$(ui_nodes 'Synchronizacja: .*' | tail -n 1 | cut -d ' ' -f 2)
  [[ -n $top && -n $bottom ]] && echo "$top $bottom"
}
drawer_in_view() { # <ERE>: the first item so named lies wholly in the drawer's list (a new dump)
  local view top bottom item _ y1 y2
  ui_dump
  view=$(drawer_view) || return 1
  read -r top bottom <<<"$view"
  item=$(ui_nodes "$1" | head -n 1)
  [[ -n $item ]] || return 1
  read -r _ y1 _ y2 <<<"$item"
  ((y1 >= top && y2 <= bottom))
}
drawer_show() { # <ERE>: a finger drags the drawer's list until the item so named lies wholly in it
  # (towards its middle: the slow drag's little fling cannot take it out again). An item not on
  # the screen at all is further down the list. After each drag the drawer is closed and opened
  # again (Back, ☰): on Android 11 the accessibility tree had no nodes for the rows the drag
  # brought into the list and kept others at their old places until the drawer showed again.
  local _ view top bottom item y1 y2 x from to delta
  x=$((SCREEN_W * 30 / 100)) # (on the rows' text, left of their "⋯")
  for _ in 1 2 3 4 5 6 7 8; do
    ui_dump
    if ! view=$(drawer_view); then
      echo "    the drawer is not open"
      return 1
    fi
    read -r top bottom <<<"$view"
    item=$(ui_nodes "$1" | head -n 1)
    if [[ -n $item ]]; then
      read -r _ y1 _ y2 <<<"$item"
      ((y1 >= top && y2 <= bottom)) && return 0
      delta=$(((y1 + y2) / 2 - (top + bottom) / 2))
    else
      y1="" y2=""
      delta=$(((bottom - top) / 2))
    fi
    # Dragged up (delta > 0) from near the footer, down from near the notebook's row, never
    # beyond the list.
    if ((delta > 0)); then from=$((bottom - 30)); else from=$((top + 30)); fi
    to=$((from - delta))
    ((to < top + 30)) && to=$((top + 30))
    ((to > bottom - 30)) && to=$((bottom - 30))
    echo "    (the drawer's list ${top}-$bottom, the item ${y1:-?}-${y2:-?}: dragged $from → $to)"
    adb shell input swipe "$x" "$from" "$x" "$to" 1200
    sleep 1
    adb shell input keyevent 4
    sleep 2
    ui_tap 'Menu' first 1 || return 1
  done
  echo "    not brought into the drawer's list: $1"
  return 1
}
drawer_tap() { drawer_show "$1" && ui_tap "$1" first "${2:-2}"; } # <ERE> [pause]
# A word typed with a finger on the on-screen keyboard: its keys found by their names in
# UiAutomator's dump of every window (`--windows`: the keyboard's too); letters and spaces, the
# case as the keyboard has it (it capitalizes a field's first letter itself). Not `input text`:
# Gboard on Android 11 composed the injected keys after the first ones and the word came out
# shuffled ("Archiwum" -> "rchiwumA"). Without a dump of the keyboard: `input text` after all.
type_on_keyboard() { # <word>
  local keys i ch key
  adb shell rm -f /sdcard/brulion-ime.xml
  adb shell uiautomator dump --windows /sdcard/brulion-ime.xml >/dev/null 2>&1 || true
  keys=$(adb exec-out cat /sdcard/brulion-ime.xml 2>/dev/null | sed 's/<node /\n<node /g' | grep 'inputmethod' |
    sed -nE 's/.*content-desc="([A-Za-z]|Space)".*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4 \5/p' || true)
  if [[ -z $keys ]]; then
    echo "    (the keyboard's keys are not in the dump: \`input text\`)"
    adb shell input text "${1// /%s}"
    return
  fi
  for ((i = 0; i < ${#1}; i++)); do
    ch=${1:i:1}
    [[ $ch == " " ]] && ch=Space
    key=$(awk -v c="$ch" 'tolower($1) == tolower(c) { print int(($2 + $4) / 2), int(($3 + $5) / 2); exit }' <<<"$keys")
    if [[ -z $key ]]; then
      echo "    no key \"$ch\" on the keyboard"
      return 1
    fi
    adb shell input tap "$key"
    sleep 0.3
  done
}
back_to() { # <ERE>: Back until the item shows (the keyboard first, then the history)
  local _
  for _ in 1 2 3; do
    ui_has "$1" && return 0
    adb shell input keyevent 4
    sleep 2
  done
  ui_has "$1"
}
if ((RELAUNCH)); then
  info "Relaunch: $APP_APK, the activity recreated while the app starts (API $android_api)"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  # An overlay of the framework ("android"): enabling or disabling it changes every app's assets
  # paths (CONFIG_ASSETS_PATHS), which no activity can handle itself — Android recreates it.
  overlay=$(adb shell cmd overlay list android | tr -d '\r' |
    sed -nE 's/^\[[ x]\] (com\.android\.internal\.display\.cutout\.emulation\.[a-z]+)$/\1/p' | head -n 1)
  [[ -n $overlay ]] || die "no display cutout overlay of the framework to toggle (cmd overlay list android)"
  echo "    toggling $overlay"
  # Qt's log lines carry their category as the tag (brulion.platform…; the package's name does not
  # end in a tag's ": ").
  rl_qt_logged() { adb logcat -d | grep -qE ' brulion\.[a-z.]+ *: '; }
  # The app is started as by a tapped notification: the note (the guide's first page) is opened.
  # BrulionActivity takes it out of the intent in the first activity — which Android hands
  # unchanged to the recreated one —, so the restart has to put it back (keepForRestart).
  rl_note() { ui_has 'Witaj w Brulionie' || ui_has 'Brulion to notatnik w zwykłych plikach Markdown[^"]*'; }
  # The bottom navigation: the shell with a notebook. In English after Qt's own restart (a relaunch
  # once Qt runs: QtActivity restarts the app with a bare launcher intent — the arguments and the
  # note are gone), or its welcome screen when no notebook was opened yet (the first attempt after
  # the install: --demo never ran).
  rl_journal() { ui_has 'Kalendarz|Calendar' || ui_has 'Welcome to Brulion'; }
  rl_any() { rl_note || rl_journal; }
  before=0 after=0 none=0 blank=0 shown=0 note_lost=0
  attempt=0
  # The start: the process, Qt's libraries loaded in onCreate, Qt started at the first layout. The
  # relaunch has to come before that layout: delays (s) from the start request on.
  for delay in 0.3 0.6 0.9 1.2 0.15 0.45 0.75 1.05 1.5 2.0 0 0.05; do
    attempt=$((attempt + 1))
    adb shell am force-stop "$PKG"
    adb shell cmd overlay disable "$overlay" >/dev/null 2>&1 || true
    sleep 4
    adb logcat -c
    # One shell on the device: no adb round trip between the start and the change.
    adb shell "am start -n $ACTIVITY --es applicationArguments '--demo --locale pl' \
      --es extraenvvars_QT_LOGGING_RULES brulion.platform.debug=true \
      --es $EXTRA.PATH 'Witaj w Brulionie.md' --ei $EXTRA.LINE 0 >/dev/null; sleep $delay; \
      cmd overlay enable $overlay"
    sleep 25
    outcome="no relaunch"
    if adb logcat -d -s BrulionActivity:W | grep -q 'recreated before Qt started'; then
      before=$((before + 1))
      outcome="relaunched before Qt started: the app restarted itself"
      sleep 15
    elif adb logcat -d | grep -q 'finishDrawing of relaunch: Window{[^}]*BrulionActivity'; then
      after=$((after + 1))
      outcome="relaunched after Qt started (Qt restarted the app, without its arguments)"
    else
      none=$((none + 1))
    fi
    # The first start after the install on a freshly booted emulator can take longer than 25 s
    # (Qt started and logged, the window still black): up to 30 s more for something on screen.
    wait_for 30 rl_any || true
    adb logcat -d >"$OUT/rl-logcat-$attempt.txt"
    if rl_qt_logged && rl_note; then
      shown=$((shown + 1))
      outcome+="; the notification's note is on screen"
      [[ $outcome != relaunched\ before* ]] || app_shot "rl-restarted-$attempt"
    elif rl_qt_logged && rl_journal; then
      shown=$((shown + 1))
      outcome+="; the notebook (or the welcome screen) is on screen, not the notification's note"
      # Lost only through Qt's own restart (after Qt started).
      [[ $outcome == relaunched\ after* ]] || note_lost=$((note_lost + 1))
      app_shot "rl-no-note-$attempt"
    else
      blank=$((blank + 1))
      outcome+="; NO journal on screen (Qt logged: $(rl_qt_logged && echo yes || echo no))"
      app_shot "rl-blank-$attempt"
    fi
    echo "    attempt $attempt (+${delay} s): $outcome"
    ((before < 2)) || break
  done
  adb shell cmd overlay disable "$overlay" >/dev/null 2>&1 || true
  echo "    $attempt attempts: relaunched before Qt started $before, after $after, not at all $none; notebook shown $shown, not $blank; the note lost $note_lost"
  check "Android recreated the activity before Qt started (at least once)" test "$before" -ge 1
  check "the app restarted itself each time and shows the notebook: no blank window" test "$blank" -eq 0
  check "the tapped notification's note is open (also after the app restarted itself)" test "$note_lost" -eq 0
  check "no crash" bash -c "! cat '$OUT'/rl-logcat-*.txt 2>/dev/null | grep -E 'FATAL EXCEPTION|Fatal signal'"
  info "Result"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the model on the device (--local-ai) ---------------------------------------------------------

if ((LOCALAI)); then
  info "The model on the device: $APP_APK (API $android_api, $(adb shell grep MemTotal /proc/meminfo | tr -s ' ' | tr -d '\r'))"
  # (The listing first: `grep -q` ends at its first match, and unzip then fails on a closed pipe.)
  listing=$(unzip -l "$APP_APK")
  for lib in brulion_localai llama mtmd ggml ggml-base ggml-cpu-haswell ggml-cpu-sse42; do
    grep -q "lib/x86_64/lib$lib\.so\$" <<<"$listing" ||
      die "$APP_APK has no lib$lib.so: built without the model runner (BRULION_LOCAL_AI=OFF, or no llama.cpp sources)"
  done
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  # The model's files where a download leaves them (<app data>/models, under their own names).
  la_file_whole() { # <name> <bytes>
    [[ $(adb shell run-as "$PKG" stat -c %s "\"files/models/$1\"" 2>/dev/null | tr -d '\r') == "$2" ]]
  }
  adb shell run-as "$PKG" mkdir -p files/models
  for file in "$LOCAL_MODEL" "$LOCAL_PROJECTOR"; do
    name=$(basename -- "$file")
    echo "    copying $name ($(($(stat -c %s "$file") / 1000000)) MB)"
    adb exec-in "run-as $PKG sh -c 'cat > \"files/models/$name\"'" <"$file"
    # (adb is back before the device has written the last of it.)
    wait_for 120 la_file_whole "$name" "$(stat -c %s "$file")" || die "$name did not reach the app's storage whole"
  done
  # (A download marks the model downloaded when its last file is there: ai/localfiles.h.)
  adb shell run-as "$PKG" touch files/models/lfm3-vl-2b.downloaded
  la_log() { adb logcat -d | grep -E ' brulion\.ai\.local *: ' || true; }
  la_opened() { la_log | grep -c ' opened: ' || true; }
  # (What the app logs of the model it opened: how much it holds, the processor plugin, the threads.)
  la_opened_whole() { [[ $(la_log | grep -cE ' opened: [0-9]+ tokens at once, ggml-cpu-[a-z0-9_.]+, [0-9]+ threads') == 1 ]]; }
  la_files_found() { ui_has 'Usuń' && ui_lacks 'Pobierz'; }
  # The libraries the app's start loaded (Qt's loader asks Android's for each one of libs.xml,
  # which logs it): Qt's own, and nothing of the model runner.
  la_start_loads_no_runner() {
    grep -q '^libQt6Core' "$OUT/local-ai-loaded-at-start.txt" &&
      ! grep -E '^lib(brulion_localai|llama|mtmd|ggml)' "$OUT/local-ai-loaded-at-start.txt"
  }
  la_answered() { la_log | grep -c ' answered: ' || true; }
  la_answered_times() { [[ $(la_answered) -ge $1 ]]; } # <count>
  la_refused() { la_log | grep -qE 'cannot open|gave no answer'; }
  la_ended() { la_answered_times "$1" || la_refused; }
  # The app's window asks the screen to stay on (its flags, as the window manager has them).
  la_keeps_screen_on() {
    adb shell dumpsys window windows | grep -A 12 -E "Window #[0-9]+ Window\{[^}]* $PKG/" | grep -q 'KEEP_SCREEN_ON'
  }
  la_lets_screen_go() { ! la_keeps_screen_on; }
  # The foreground service (AgentService) while the model computes: of the type specialUse
  # (0x40000000, Android 14+) — what the window manager's activity dump says of the app's services.
  la_service_dump() { adb shell dumpsys activity services "$PKG" 2>/dev/null; }
  la_service_special() { la_service_dump | grep -qE '(types|foregroundServiceType)=0x0*40000000'; }
  la_service_gone() { ! la_service_dump | grep -q 'AgentService'; }
  la_watch_service() {
    local _
    for _ in $(seq 1 240); do
      la_service_special && return 0
      sleep 0.5
    done
    return 1
  }
  # (Looked for from before the tap, twice a second: a model in memory answers within a few.)
  la_watch_screen() {
    local _
    for _ in $(seq 1 240); do
      la_keeps_screen_on && return 0
      sleep 0.5
    done
    return 1
  }

  # Settings → AI, where the AI's settings are.
  start_app "--demo --locale pl --route $(json_arg '{"view":"settings","section":"ai"}')"
  wait_for 60 ui_has 'Asystent AI, [^"]*' || true
  adb logcat -d | { grep -oE 'nativeloader: Load [^ ]+\.so' || true; } | sed 's#.*/##' | sort -u >"$OUT/local-ai-loaded-at-start.txt"
  app_shot la-1-extensions
  check "the settings' AI section is on screen" ui_has 'Asystent AI, [^"]*'
  # The provider's choices are under the assistant's switch: up the page until they show.
  la_show() { # <ERE>: the page dragged up until the item so named is on screen, clear of the bottom navigation
    local _ y
    for _ in 1 2 3 4 5 6 7 8; do
      y=$(ui_y "$1")
      if [[ -n $y ]] && ((y < SCREEN_H * 80 / 100)); then return 0; fi
      adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 65 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 40 / 100)) 600
      sleep 2
    done
    echo "    not brought on screen: $1"
    return 1
  }
  la_show 'Na tym urządzeniu' || true
  app_shot la-2-provider
  check "the provider \"On this device\" is offered (the app found the model runner in the APK)" ui_has 'Na tym urządzeniu'
  ui_tap 'Na tym urządzeniu' || true
  la_show 'Usuń' || true
  app_shot la-3-on-this-device
  check "the model's files are found in the app's storage (\"Remove\", no \"Download\")" la_files_found
  check "the app's start loaded Qt's libraries and nothing of the model runner" la_start_loads_no_runner
  la_show 'Sprawdź' || true
  check "the screen is not kept on before a model is asked" la_lets_screen_go
  la_watch_screen &
  screen_watch=$!
  service_watch=""
  if ((android_api >= 34)); then
    la_watch_service &
    service_watch=$!
  fi
  ui_tap 'Sprawdź' || true
  # The model is read from the storage first (a gigabyte), then it answers.
  wait_for 300 la_ended 1 || true
  app_shot la-4-answered
  la_log | sed 's/^/    /'
  check "the screen was kept on while the model answered" wait "$screen_watch"
  sleep 2
  check "and is let go once the answer is there" la_lets_screen_go
  if [[ -n $service_watch ]]; then
    check "the foreground service ran as specialUse while the model computed" wait "$service_watch"
    wait_for 20 la_service_gone || true
    check "and stopped after the answer" la_service_gone
  fi
  check "the model was opened: the plugin, llama.cpp's libraries and a processor plugin this processor can run, loaded from the APK" la_opened_whole
  check "the model answered \"Check\"" la_answered_times 1
  # Once more: the model is still in memory.
  sleep 4
  ui_tap 'Sprawdź' || true
  wait_for 120 la_ended 2 || true
  app_shot la-5-answered-again
  check "a second \"Check\" is answered" la_answered_times 2
  check "by the model still in memory (opened once)" test "$(la_opened)" -eq 1
  check "the app is still running" running
  adb logcat -d >"$OUT/local-ai-logcat.txt"
  la_log >"$OUT/local-ai-summary.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/local-ai-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/local-ai-logcat.txt'"
  info "Result"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi
if ((KEYBOARD)); then
  info "Keyboard: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell setprop log.tag.BrulionIme DEBUG
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  # The journal stream: today's first block tapped with a finger (the sample notebook on a
  # Pixel 6: "Pierwszy dzień z Brulionem" (first day with Brulion) a quarter down the screen).
  start_app '--demo --locale pl --route journals'
  check "the app is running" running
  app_shot keyboard-journal-start
  adb shell input tap $((SCREEN_W * 24 / 100)) $((SCREEN_H * 25 / 100))
  check "a tap on today's block brings up the keyboard" wait_for 15 ime_shown
  sleep 3
  app_shot keyboard-journal
  check "the app reports the keyboard (KeyboardInsets, platform)" wait_for 10 log_has 'On-screen keyboard shown, overlap'
  check "the app's view ends at the keyboard's top" keyboard_matches
  frames=$(ime_frames)
  report=$(observer_report)
  if ((android_api >= 30)); then
    # (Android 11+: the window is drawn behind the system bars and keeps its size, the keyboard
    # covers its bottom; keyboardsources.cpp.)
    check "the window keeps its size: the keyboard covers its bottom (Android 11+)" test "${report#* }" -gt 0
    check "the keyboard's slide is followed frame by frame (Android 11+, $frames frames)" test "$frames" -ge 3
  else
    echo "    the system resized the window above the keyboard ($frames frame(s) of a slide reported)"
  fi
  # The journal scrolls (a finger on the days above the keyboard): the toolbar stays on it.
  adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 35 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 15 / 100)) 400
  sleep 2
  app_shot keyboard-journal-scrolled
  check "scrolling the journal leaves the keyboard up" ime_shown
  # Back hides the keyboard: the bottom navigation comes back, the toolbar goes with the keyboard
  # while editing goes on.
  adb shell input keyevent 4
  check "Back hides the keyboard" wait_for 10 ime_hidden
  sleep 2
  app_shot keyboard-journal-hidden
  check "the app reports it hidden" wait_for 10 keyboard_reported_hidden
  check "the shell stops typing: no toolbar docked" wait_for 10 typing_ended
  check "the bottom navigation's tabs are on screen, the editing toolbar gone" wait_for 10 toolbar_gone_tabs_back
  # A tap on the text brings the keyboard back: the toolbar on it, the navigation away. The
  # sample's days follow today's date (other chips, other line breaks): a tap that lands between
  # two blocks edits none, so a few heights 25–31 % down the screen, as with the page below.
  keyboard_back() {
    local fraction
    for fraction in 25 28 31; do
      adb shell input tap $((SCREEN_W * 24 / 100)) $((SCREEN_H * fraction / 100))
      wait_for 6 ime_shown && return 0
    done
    return 1
  }
  check "a tap on the text brings the keyboard back" keyboard_back
  sleep 3
  app_shot keyboard-journal-again
  check "the app's view ends at the keyboard's top again" keyboard_matches
  check "the toolbar on the keyboard, the bottom navigation away" wait_for 10 toolbar_on_keyboard_report
  echo "    $(typing_report)"
  check "the navigation's tabs are gone" ui_lacks 'Kalendarz'
  # A page: the guide (opened as by a tapped notification), its first paragraph tapped.
  start_app '--demo --locale pl' --es "$EXTRA.PATH" "'Witaj w Brulionie.md'" --ei "$EXTRA.LINE" 0
  app_shot keyboard-page-start
  # Its first paragraph, found by its text (the page's tag chips, "Tag overview" and the properties
  # above it move it down — a blind tap opened the tag's tasks); else a few heights 25–45 % down
  # the screen (the system bars differ between versions).
  paragraph_xy=$(ui_find_all 'Brulion to notatnik w zwykłych plikach Markdown[^"]*' | head -n 1)
  if [[ -n $paragraph_xy ]]; then
    adb shell input tap "$paragraph_xy"
    wait_for 6 ime_shown || true
  else
    for fraction in 40 30 35 45 27; do
      adb shell input tap $((SCREEN_W * 30 / 100)) $((SCREEN_H * fraction / 100))
      wait_for 6 ime_shown && break
    done
  fi
  check "a tap on the guide's text brings up the keyboard" wait_for 10 ime_shown
  sleep 3
  app_shot keyboard-page
  check "the page's view ends at the keyboard's top" keyboard_matches
  # The window is drawn behind the system bars (Android 11+): their icons follow the app's theme
  # (the screenshots: dark icons over the light theme above, light ones over the dark theme here).
  start_app '--demo --locale pl --theme dark --route journals'
  app_shot keyboard-dark-theme
  adb logcat -d >"$OUT/keyboard-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/keyboard-logcat.txt'"
  grep -E 'On-screen keyboard|BrulionIme|brulion.platform' "$OUT/keyboard-logcat.txt" >"$OUT/keyboard-summary.txt" || true
  info "Result"
  cat "$OUT/keyboard-summary.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# The sample notebook's files (the app's private storage: run-as on a debuggable APK).
VAULT="files/Przykładowy brulion"
vault_cat() { adb shell run-as "$PKG" cat "\"$VAULT/$1\"" 2>/dev/null | tr -d '\r'; }
vault_has() { adb shell run-as "$PKG" ls -d "\"$VAULT/$1\"" >/dev/null 2>&1; }
vault_lacks() { ! vault_has "$1"; }
vault_grep() { vault_cat "$1" | grep -qE -- "$2"; } # <file> <ERE>
# The notebook's top-level entry named so in any letter case (a keyboard capitalizes a field's
# first letter or not).
vault_name() { adb shell run-as "$PKG" ls "\"$VAULT\"" 2>/dev/null | tr -d '\r' | grep -ix -- "$1" | head -n 1; }
vault_append() { # <file> <line>: the line appended to a note, as another program (Syncthing) writes it
  printf '%s\n' "$2" | adb exec-in "run-as $PKG sh -c 'cat >> \"$VAULT/$1\"'"
}

# --- selecting and copying with a finger (--selection) -------------------------------------------

long_press() { # <x> <y>, or one "<x> <y>" word as ui_find_all prints it
  local x y
  read -r x y <<<"$*"
  adb shell input swipe "$x" "$y" "$x" "$y" 1400
}

if ((SELECTION)); then
  info "Selection: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  first_block='Pierwszy dzień z Brulionem #przewodnik'
  start_app '--demo --locale pl --route journals'
  check "the app is running" running
  check "UiAutomator sees the app's items (accessibility)" wait_for 30 ui_has "$first_block"
  app_shot sel-1-journal
  # Today's first block, found by its text.
  long_press $((SCREEN_W * 24 / 100)) "$(ui_y "$first_block")"
  sleep 2
  app_shot sel-2-long-press
  check "a long press on a block's text brings up no keyboard (the selection mode)" ime_hidden
  check "the selection's tools are docked" ui_has 'Kopiuj, Ctrl\+C'
  # The next block: a tap extends the selection.
  adb shell input tap $((SCREEN_W * 30 / 100)) "$(ui_y 'Przejrzeć Remont mieszkania.*')"
  sleep 2
  app_shot sel-3-extended
  check "a tap in the selection mode edits nothing (no keyboard)" ime_hidden
  # Kopiuj in the docked tools, right on the bottom navigation.
  check "Kopiuj copies the selection" ui_tap 'Kopiuj, Ctrl\+C' last 0
  check "the toast: two blocks copied" wait_for 6 ui_has 'Skopiowano 2 bloki'
  app_shot sel-4-copied
  adb shell input keyevent 4
  sleep 2
  app_shot sel-5-back
  check "Back ends the selection mode" ui_lacks 'Kopiuj, Ctrl\+C'
  check "the app is still running" running
  adb logcat -d >"$OUT/selection-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/selection-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/selection-logcat.txt'"
  grep -E 'qml|Skopiowano|brulion' "$OUT/selection-logcat.txt" | tail -n 40 >"$OUT/selection-summary.txt" || true
  info "Result"
  cat "$OUT/selection-summary.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- a photo for an AI chat message (--camera) ------------------------------------------------------

cam_front() { adb shell dumpsys activity activities | grep -E 'topResumedActivity=.*com\.android\.camera2/' >/dev/null; }
app_front() { adb shell dumpsys activity activities | grep -E "topResumedActivity=.*$PKG/" >/dev/null; }
cam_record() { adb shell run-as "$PKG" cat cache/camera/photos.json 2>/dev/null | tr -d '\r'; }
# (Whole outputs compared: `grep -q` leaving early fails adb's pipe — pipefail.)
cam_pending() { [[ $(cam_record) == *'"pending"'* ]]; }
cam_cleared() { # no record of a photo and no photo left in the app's cache
  [[ $(cam_record) != *'"file"'* && $(adb shell run-as "$PKG" ls cache/camera 2>/dev/null | tr -d '\r') != *.jpg* ]]
}
vault_photos() { adb shell run-as "$PKG" find "\"$VAULT\"" -name 'photo-*.jpg' 2>/dev/null | tr -d '\r' | grep -c . || true; }
vault_has_photos() { [[ $(vault_photos) -ge $1 ]]; } # <count>: so many photos in the notebook at least
app_pid() { adb shell pidof "$PKG" | tr -d '\r'; }
cam_new_process() { local pid; pid=$(app_pid); [[ -n $pid && $pid != "$1" ]]; } # <the earlier pid>
# `am kill` ends only a process Android counts as in the background: right after the camera came to
# the front it may not be yet (a busy machine) — asked again until it is gone.
cam_kill() { adb shell am kill "$PKG" && sleep 2 && not_running; }
cam_pictures() { ui_find_all 'Usuń obrazek z wiadomości|Take the picture off' | grep -c . || true; } # the field's pictures
cam_has_pictures() { [[ $(cam_pictures) -ge $1 ]]; }
cam_shoot() { # the camera app in front: Shutter, then Done
  wait_for 20 cam_front && ui_tap 'Shutter' first 4 && wait_for 20 ui_has 'Done' && ui_tap 'Done' first 4
}
cam_take() { # the paperclip's "Take a photo" in the field shown: the camera app comes up
  ui_tap 'Dodaj obrazek|Add a picture' last && ui_tap 'Zrób zdjęcie|Take a photo' first 4 && wait_for 20 cam_front
}
if ((CAMERA)); then
  info "Camera: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  [[ $(adb shell pm list packages) == *package:com.android.camera2* ]] || die "no camera app in the image ($IMAGE)"
  # (Android's one-time "Viewing full screen" hint over the app, after the camera's full screen.)
  adb shell settings put secure immersive_mode_confirmations confirmed
  start_app '--demo --locale pl --route chat'
  check "the app is running" running
  check "the chat's list is on screen" wait_for 30 ui_has 'Nowa rozmowa'
  ui_tap 'Nowa rozmowa' last
  ui_tap 'Wiadomość do AI'
  adb shell input text 'Co%sto%sza%sroslina'
  sleep 2
  app_shot cam-1-field
  # The app alive all the time: the photo comes into the field at once.
  check "Take a photo brings the camera app to the front" cam_take
  check "the photo's record is kept before the camera starts" cam_pending
  app_shot cam-2-camera
  check "Shutter and Done in the camera app" cam_shoot
  check "Brulion is back in front" wait_for 20 app_front
  check "the photo is a picture of the field" wait_for 20 cam_has_pictures 1
  check "the photo is in the notebook" wait_for 10 vault_has_photos 1
  check "the cache keeps neither the photo nor its record" cam_cleared
  app_shot cam-3-photo
  first_pid=$(app_pid)
  # Android ends the app while the camera app is in front (as for a camera's memory).
  check "Take a photo again" cam_take
  check "the app's process is gone while the camera is in front" wait_for 30 cam_kill
  app_shot cam-4-killed
  check "Shutter and Done in the camera app" cam_shoot
  check "Android starts the app anew for the camera's answer" wait_for 60 running
  check "a new process" cam_new_process "$first_pid"
  check "Brulion is in front" wait_for 60 app_front
  sleep 20
  app_shot cam-5-restarted
  check "the new process took the photo into the notebook" wait_for 30 vault_has_photos 2
  check "the cache keeps neither the photo nor its record" wait_for 20 cam_cleared
  # The new conversation's field: the words written before and both photos.
  ui_has 'Nowa rozmowa|New conversation' || ui_tap 'Czat z AI|AI chat' first 4 || true
  ui_tap 'Nowa rozmowa|New conversation' last 4 || true
  app_shot cam-6-field
  check "the words written before the camera are in the field" wait_for 20 ui_has 'Co to za roslina'
  check "both photos are pictures of the field" wait_for 20 cam_has_pictures 2
  check "the app is still running" running
  adb logcat -d >"$OUT/camera-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/camera-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/camera-logcat.txt'"
  cam_record >"$OUT/camera-photos.json" || true
  grep -E 'BrulionCapture|brulion\.|qml' "$OUT/camera-logcat.txt" | tail -n 40 >"$OUT/camera-summary.txt" || true
  info "Result"
  cat "$OUT/camera-summary.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- a voice note encoded by the system (--voice) -------------------------------------------------

voice_files() { # <glob>: the notebook's files so named
  adb shell run-as "$PKG" find "\"$VAULT\"" -name "\"$1\"" 2>/dev/null | tr -d '\r' | grep . || true
}
voice_m4a() { [[ -n $(voice_files '*.m4a') ]]; }
voice_no_wav() { [[ -z $(voice_files '*.wav') && $(adb shell run-as "$PKG" find cache -name '*.wav' 2>/dev/null | tr -d '\r') != *.wav* ]]; }
voice_mpeg4() { # the first .m4a is an MPEG-4 file of some size
  local f head
  f=$(voice_files '*.m4a' | head -n 1)
  head=$(adb exec-out run-as "$PKG" cat "$f" 2>/dev/null | head -c 12 | tr -d '\0')
  [[ $head == *ftyp* ]] && (($(adb shell run-as "$PKG" stat -c %s "\"$f\"" | tr -d '\r') > 1000))
}
voice_app_shown() { # a freshly booted emulator's "Pixel Launcher isn't responding": Wait
  if ui_has ".* isn't responding"; then ui_tap 'Wait' first 2 || true; fi
  ui_has 'Szybka notatka.*'
}
if ((VOICE)); then
  info "Voice note: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  adb shell pm clear "$PKG" >/dev/null
  adb shell pm grant "$PKG" android.permission.RECORD_AUDIO 2>/dev/null || true
  start_app '--demo --locale pl' --es extraenvvars_BRULION_TEST_MICROPHONE 1
  check "the app is running" running
  check "Quick note is on screen" wait_for 60 voice_app_shown
  ui_tap 'Szybka notatka.*' first 2
  check "Voice note in quick capture" wait_for 15 ui_has 'Notatka głosowa.*'
  ui_tap 'Notatka głosowa.*' first 2
  # (No UiAutomator dump while the meter moves: the recorder's log, and Save by its place — the
  # bottom sheet's right button, 74 % across, 93 % down.)
  check "it records into WAV here (no buffer input)" wait_for 20 log_has 'WAV instead'
  sleep 5
  app_shot voice-1-recording
  adb shell input tap $((SCREEN_W * 74 / 100)) $((SCREEN_H * 93 / 100))
  sleep 3
  app_shot voice-2-saved
  check "an .m4a is in the notebook" wait_for 60 voice_m4a
  check "it is an MPEG-4 file" voice_mpeg4
  check "no WAV is left" voice_no_wav
  adb logcat -d >"$OUT/voice-logcat.txt"
  check "the system encoded it (no WAV kept)" bash -c "! grep -F 'the recording stays WAV' '$OUT/voice-logcat.txt'"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/voice-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/voice-logcat.txt'"
  voice_files '*.m4a' >"$OUT/voice-files.txt"
  info "Result"
  cat "$OUT/voice-files.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the AI chat on a phone (--chat) ---------------------------------------------------------------

CH_PORT=8794
CH_ANSWER='Odpowiedź z serwera testowego'
ch_server() { # an OpenAI-compatible chat API on the host, answering after 8 s (the emulator: 10.0.2.2)
  cat >"$OUT/chat-fake-ai.py" <<'PY'
import http.server, json, sys, time
port, delay, log = int(sys.argv[1]), float(sys.argv[2]), sys.argv[3]
ANSWER = "Odpowiedź z serwera testowego."
class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args): pass
    def reply(self, kind, body):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_GET(self):
        self.reply("application/json", json.dumps({"data": [{"id": "fake", "object": "model"}]}).encode())
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        with open(log, "a", encoding="utf-8") as f:
            f.write(json.dumps(body, ensure_ascii=False)[:4000] + "\n")
        time.sleep(delay)
        if body.get("stream"):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            for word in ANSWER.split(" "):
                chunk = {"id": "c", "object": "chat.completion.chunk", "model": "fake",
                         "choices": [{"index": 0, "delta": {"content": word + " "}}]}
                self.wfile.write(b"data: " + json.dumps(chunk).encode() + b"\n\n")
                self.wfile.flush()
            last = {"id": "c", "object": "chat.completion.chunk", "model": "fake",
                    "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}
            self.wfile.write(b"data: " + json.dumps(last).encode() + b"\n\ndata: [DONE]\n\n")
        else:
            done = {"id": "c", "object": "chat.completion", "model": "fake",
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": ANSWER},
                                 "finish_reason": "stop"}]}
            self.reply("application/json", json.dumps(done).encode())
http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
PY
  : >"$OUT/chat-requests.jsonl"
  python3 "$OUT/chat-fake-ai.py" "$CH_PORT" 8 "$OUT/chat-requests.jsonl" &
  CH_SERVER=$!
  trap 'kill $CH_SERVER 2>/dev/null || true; cleanup' EXIT
}
ch_ini() { # the app's settings file (QSettings' INI in the app's storage), "" none yet
  adb shell run-as "$PKG" find . -name '*.ini' 2>/dev/null | tr -d '\r' | grep -v -i cache | head -n 1
}
ch_has_ini() { [[ -n $(ch_ini) ]]; }
ch_notified() { # the app's notification with the answer's words
  local dump
  dump=$(adb shell dumpsys notification --noredact | tr -d '\r')
  [[ $dump == *"pkg=$PKG"* && $dump == *"$CH_ANSWER"* ]]
}
ch_requests() { grep -c . "$OUT/chat-requests.jsonl" || true; }
ch_side_gone() { ! ui_has 'Rozmowa poboczna'; } # the pane's name (ChatSidePane: "Side chat")
ch_side_answered() { # the side chat's pane with its answer ("AI: …", no time as in a conversation's
  # "AI 11:56: …"), in place of the conversation (its message gone)
  ui_has "AI: $CH_ANSWER\\." && ui_lacks 'Ty [0-9:]+: Powiedz cos dobrego'
}
ch_asked() { [[ $(ch_requests) -ge $1 ]]; } # <count>: so many requests at least
if ((CHAT)); then
  info "Chat: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  # A clean app: an earlier run's conversation would be on the list already.
  adb shell pm clear "$PKG" >/dev/null 2>&1 || true
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  ch_server
  # A first start writes the settings file; the assistant (off by default) and its server go into it
  # while the app is stopped.
  start_app '--demo --locale pl --route chat'
  check "the app is running" wait_for 30 running
  check "the app wrote its settings" wait_for 60 ch_has_ini
  adb shell am force-stop "$PKG"
  ini=$(ch_ini)
  info "settings: $ini"
  printf '\n[extensions]\nasystent=true\n\n[ai]\nprovider=openai\nbaseUrl=http://10.0.2.2:%s/v1\nmodel=fake\n' \
    "$CH_PORT" >"$OUT/chat-ai.ini"
  adb push "$OUT/chat-ai.ini" /data/local/tmp/brulion-chat-ai.ini >/dev/null
  adb shell chmod 644 /data/local/tmp/brulion-chat-ai.ini
  adb shell run-as "$PKG" sh -c "'cat /data/local/tmp/brulion-chat-ai.ini >> \"$ini\"'"
  adb shell run-as "$PKG" cat "$ini" >"$OUT/chat-settings.ini"
  check "the assistant and its server are in the settings" grep -q "^baseUrl=http://10.0.2.2:$CH_PORT/v1" \
    "$OUT/chat-settings.ini"
  adb wait-for-device
  start_app '--demo --locale pl --route chat'
  wait_for 30 running || start_app '--demo --locale pl --route chat' # (a busy emulator went offline a moment)
  check "the app is running again" wait_for 30 running
  check "the chat's list is on screen" wait_for 30 ui_has 'Nowa rozmowa'
  ui_tap 'Nowa rozmowa' last
  ui_tap 'Wiadomość do AI'
  adb shell input text 'Powiedz%scos%sdobrego'
  sleep 1
  app_shot ch-1-field
  ui_tap 'Wyślij' last
  sleep 3
  app_shot ch-1b-sent
  adb logcat -d | grep -E 'brulion\.(ai|app|chat|net)' >"$OUT/chat-after-send.txt" || true
  # Behind the home screen at once: the answer comes as a notification.
  adb shell input keyevent KEYCODE_HOME
  check "the message reached the server" wait_for 30 ch_asked 1
  check "the answer is a notification of the app" wait_for 60 ch_notified
  adb shell dumpsys notification --noredact >"$OUT/chat-notifications.txt"
  adb shell cmd statusbar expand-notifications >/dev/null 2>&1 || true
  sleep 2
  adb shell screencap -p /sdcard/ch-2-shade.png && adb pull /sdcard/ch-2-shade.png "$OUT/" >/dev/null || true
  adb shell cmd statusbar collapse >/dev/null 2>&1 || true
  start_app '--demo --locale pl --route chat'
  check "Brulion is in front again" wait_for 20 running
  # The list's row: the conversation's title, then its last answer ("…, 🤖 Odpowiedź…").
  check "the chat's list shows the answer" wait_for 30 ui_has "Powiedz cos dobrego, .*$CH_ANSWER\\."
  ui_tap 'Powiedz cos dobrego, .*' first 4
  check "the conversation shows the answer" wait_for 30 ui_has "AI [0-9:]+: $CH_ANSWER\\."
  app_shot ch-3-answer
  # A side question: its pane in place of the conversation, Back closes it.
  ui_tap 'Wiadomość do AI'
  adb shell input text '/btw%sIle%sto%s2+2'
  sleep 1
  ui_tap 'Wyślij' last
  check "the side chat's pane opens" wait_for 30 ui_has 'Rozmowa poboczna'
  check "the side question reached the server" wait_for 30 ch_asked 2
  sleep 10
  app_shot ch-4-side
  check "the side chat's answer is in its pane" wait_for 30 ch_side_answered
  adb shell input keyevent KEYCODE_BACK
  check "Back closes the side chat's pane" wait_for 20 ch_side_gone
  check "the conversation is there again" wait_for 20 ui_has 'Wiadomość do AI'
  app_shot ch-5-back
  check "the app is still running" running
  adb logcat -d >"$OUT/chat-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/chat-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/chat-logcat.txt'"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- an AI agent on another computer driving the app (--remote-agent) ----------------------------

RA_PORT=8795
RA_NAME='Udawany agent'
ra_cli() { "$RA_CLI" --vault "$OUT/ra-notes" "$@"; } # the host's notebook of the agents
ra_host() { # acp serve on the host's loopback, which is 10.0.2.2 for the emulator
  rm -rf "$OUT/ra-notes" "$OUT/ra-state.json"
  mkdir -p "$OUT/ra-notes"
  printf '# Strona komputera\n\nNotatka z domowego serwera.\n' >"$OUT/ra-notes/Strona komputera.md"
  # (The program itself in the background, not ra_cli's subshell: the trap's kill must reach it.)
  FAKE_ACP_LOG="$OUT/ra-agent.log" "$RA_CLI" --vault "$OUT/ra-notes" acp serve --agent "fake:$RA_NAME=$RA_AGENT" --listen 127.0.0.1 \
    --port "$RA_PORT" --public-url "http://10.0.2.2:$RA_PORT" --allow-http --state-file "$OUT/ra-state.json" \
    >"$OUT/ra-serve.log" 2>&1 &
  RA_SERVER=$!
  trap 'kill $RA_SERVER 2>/dev/null || true; cleanup' EXIT
}
ra_logcat() { # room for the whole run's log (the emulator's buffer kept its last 2 MB: minutes)
  adb logcat -G 16M >/dev/null 2>&1 || true
  adb logcat -c
}
ra_up() { curl -s -o /dev/null "http://127.0.0.1:$RA_PORT/acp/v1/info"; }
ra_paired() { # the host lists one device
  [[ $(ra_cli acp clients --state-file "$OUT/ra-state.json" | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["result"]["devices"]))') == 1 ]]
}
ra_settings() { adb shell run-as "$PKG" cat ./files/settings/Brulion/Brulion.ini 2>/dev/null | tr -d '\r'; }
# (Each reads what it looks at first: `… | grep -q` ends the pipe at the first match, and under
# pipefail the writer's SIGPIPE fails the check — it did with dumpsys' long output.)
ra_kept() { [[ $(ra_settings) == *"$RA_NAME"* ]]; } # the paired agent among the app's agents
ra_app_access() { # the agent's row has "app": true
  local ini
  ini=$(ra_settings)
  [[ $ini == *'\"app\":true'* || $ini == *'"app":true'* ]]
}
ra_chat() { # the AI chat's conversations in the phone's notebook (the AI folder's pages)
  adb shell run-as "$PKG" find files -path "'*/AI/*'" -name "'*.md'" -exec cat {} + 2>/dev/null | tr -d '\r'
}
ra_answers() { ra_chat | grep -c 'Aplikacja: ' || true; } # the agent's answers with the app's tools
ra_answered() { [[ $(ra_answers) -ge $1 ]]; } # <count>
# <count>: so many answers of the app's state / screenshots refused as not on screen (ra-conversation.md)
ra_states() { [[ $(grep -o '"command":"app.state","ok":true' "$OUT/ra-conversation.md" | wc -l) -ge $1 ]]; }
ra_refused() { [[ $(grep -o '"code":"not_ready","details":{[^}]*"reason":"not_visible"' "$OUT/ra-conversation.md" | wc -l) -ge $1 ]]; }
ra_png() { # <file> <expected width> <expected height>: a PNG of the phone's window (or half of it)
  python3 - "$@" <<'PY'
import struct, sys
path, w, h = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
try:
    data = open(path, "rb").read(32)
except OSError:
    sys.exit(1)
ok = data[:8] == b"\x89PNG\r\n\x1a\n"
width, height = struct.unpack(">II", data[16:24]) if ok else (0, 0)
print(f"    {path}: {width}x{height}")
sys.exit(0 if ok and (width, height) in ((w, h), (w // 2, h // 2)) else 1)
PY
}
# An extension page whose function calls brulion.raed (called at once it would stop the page loading),
# checked in the app on the phone (`brulion.checkExtension`: its `types`, Luau's Analysis against
# brulion.d.luau: "Key 'raed' not found in table …", line 5). Single quotes: the JSON's \" and \n reach the agent.
# shellcheck disable=SC2016 # (the backquotes are the page's code fence, not a command)
RA_TYPES='aplikacja brulion_app_eval {"code": "local r = brulion.checkExtension(\"Próba typów\", [=[---\ntags: [extension]\n---\n```luau\nlocal function later() return brulion.raed(1) end\n```\n]=]) return r.types"}'
ra_toolbar_show() { # <ERE>: the keyboard's editing toolbar swiped sideways (it scrolls: the extensions'
  # buttons come after its insert tools) until the item so named is on it
  local _ bar_y
  for _ in 1 2 3 4 5; do
    ui_has "$1" && return 0
    bar_y=$(ui_y 'Narzędzia edycji')
    [[ -n $bar_y ]] || return 1
    adb shell input swipe $((SCREEN_W * 85 / 100)) "$bar_y" $((SCREEN_W * 25 / 100)) "$bar_y" 400
    sleep 1
  done
  ui_has "$1"
}
ra_question_alarm() { [[ $(ra_settings) == *"questionAlarm=true"* ]]; } # the app's settings say so
ra_answer_notified() { # the answer's notification (the chat's), its text the agent's answer
  local dump
  dump=$(adb shell dumpsys notification --noredact | tr -d '\r')
  [[ $dump == *'android.text=String (Aplikacja: '* ]]
}
# A live extension the agent loads into the app on the phone: a button of the bottom navigation
# opening a page, one of the keyboard's toolbar marking the edited block (Luau in JSON).
RA_LOAD='aplikacja brulion_app_load {"id": "telefon", "permissions": "write,app", "title": "Telefon", "code": "brulion.command(\"oznacz\", function(ctx)\n  brulion.replaceBlock(ctx.block.ref, ctx.block.text .. \" #oznaczone\")\nend, { label = \"Oznacz blok\" })\nbrulion.app.contribute(\"bottomNav\", { id = \"zakladki\", label = \"Zakładki\", icon = \"bookmark\", page = \"Zakładki\" })\nbrulion.app.contribute(\"keyboardToolbar\", { id = \"flaga\", label = \"Oznacz blok\", icon = \"flag\", command = \"oznacz\" })\n"}'
RA_FIRST_BLOCK='Pierwszy dzień z Brulionem #przewodnik' # (today's first block of the sample notebook)
ra_vault_has() { [[ -n $(adb shell run-as "$PKG" find files -name "'$1'" 2>/dev/null | tr -d '\r') ]]; } # <file name>
ra_journal_has() { # <text>: today's journal of the sample notebook holds it
  local day journal
  day=$(adb shell date +%Y-%m-%d | tr -d '\r')
  journal=$(adb shell run-as "$PKG" find files -path "'*/journals/$day.md'" -exec cat {} + 2>/dev/null | tr -d '\r')
  [[ $journal == *"$1"* ]]
}
ra_prompts() { grep -c '"method":"session/prompt"' "$OUT/ra-agent.log" 2>/dev/null || true; } # the agent heard
ra_prompt() { # <prompt>: a prompt link to the paired agent, its field filled; Send, until the agent
  # on the host has the prompt (a busy emulator let a tap land while the keyboard came up)
  local link before _
  before=$(ra_prompts)
  link=$(python3 -c 'import sys, urllib.parse as u; print("brulion://chat?prompt=" + u.quote(sys.argv[1], safe="") + "&partner=" + u.quote(sys.argv[2], safe=""))' "$1" "$RA_NAME")
  adb shell am start -a android.intent.action.VIEW -d "'$link'" >/dev/null
  wait_for 30 ui_has 'Ten prompt przyszedł z linku.*' || true # (the note above a link's prompt)
  for _ in 1 2 3; do
    ui_tap 'Wyślij' last 0 || true
    wait_for 15 ra_heard "$before" && return 0
  done
  echo "    the prompt was not sent"
  return 1
}
ra_heard() { [[ $(ra_prompts) -gt $1 ]]; } # <count before>: the agent got one more prompt
if ((REMOTEAGENT)); then
  info "Remote agent: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  # A clean app: an earlier run's conversations and pairing would count among this one's.
  adb shell pm clear "$PKG" >/dev/null 2>&1 || true
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  ra_host
  ra_logcat
  check "acp serve answers on the host" wait_for 30 ra_up
  start_app '--demo --locale pl --route journals'
  check "the app is running" wait_for 30 running
  # 1. Pairing by the link of `acp pair` (what the QR code holds).
  link=$(ra_cli acp pair --state-file "$OUT/ra-state.json" | python3 -c 'import json,sys; print(json.load(sys.stdin)["result"]["link"])')
  info "pairing link: $link"
  adb shell am start -a android.intent.action.VIEW -d "'$link'" >/dev/null
  check "the pairing dialog is filled in" wait_for 60 ui_has 'Sparuj'
  app_shot ra-1-pair
  ui_tap 'Sparuj' last 4 || true
  check "the host lists the phone" wait_for 30 ra_paired
  check "the app keeps the agent" wait_for 20 ra_kept
  # 2. Its live tools: "Let it change the app while it runs".
  ui_tap 'Edytuj…' last || true
  ui_tap 'Pozwól mu zmieniać działającą aplikację.*' first 1 || true
  app_shot ra-2-agent
  ui_tap 'Zapisz' last || true
  check "the agent may change the app" wait_for 10 ra_app_access
  # 3. In front: the app's state and a screenshot of its window, written on the host.
  check "the prompt is sent to the agent" ra_prompt "aplikacja lista && brulion_app_state {} && brulion_app_screenshot {\"path\": \"$OUT/ra-front.png\"}"
  check "the agent answered with the app in front" wait_for 90 ra_answered 1
  app_shot ra-3-front
  ra_chat >"$OUT/ra-conversation.md"
  check "… with the app's live tools" grep -q 'Aplikacja: .*brulion_app_state' "$OUT/ra-conversation.md"
  check "… and its state" grep -q '"ok":true,"result":{.*"ready":true' "$OUT/ra-conversation.md"
  check "the screenshot is the phone's window" ra_png "$OUT/ra-front.png" "$SCREEN_W" "$SCREEN_H"
  # Luau's type checker on the phone: the agent's eval of brulion.checkExtension on a page that calls brulion.raed.
  check "the prompt is sent to the agent" ra_prompt "$RA_TYPES"
  check "the agent checked an extension on the phone" wait_for 90 ra_answered 2
  ra_chat >"$OUT/ra-conversation.md"
  check "… Luau's type checker found brulion.raed (line 5)" \
    grep -q '"kind":"type","line":5,"message":"[^"]*raed' "$OUT/ra-conversation.md"
  # The app as code from the agent: a live extension (for this run of the app) with a button on the
  # bottom navigation and one on the keyboard's editing toolbar (brulion.app.contribute), tapped here.
  check "the prompt is sent to the agent" ra_prompt "$RA_LOAD"
  check "the agent loaded a live extension on the phone" wait_for 90 ra_answered 3
  ra_chat >"$OUT/ra-conversation.md"
  check "… which loads" grep -q '"command":"app.load","ok":true' "$OUT/ra-conversation.md"
  adb shell am start -a android.intent.action.VIEW -d "'brulion://view?name=journals'" >/dev/null
  check "its button on the bottom navigation" wait_for 30 ui_has 'Zakładki'
  app_shot ra-5-bottom-nav
  ui_tap 'Zakładki' first 3 || true
  check "… opens its page, made" wait_for 20 ra_vault_has 'Zakładki.md'
  adb shell am start -a android.intent.action.VIEW -d "'brulion://view?name=journals'" >/dev/null
  wait_for 30 ui_has "$RA_FIRST_BLOCK" || true
  adb shell input tap $((SCREEN_W * 24 / 100)) "$(ui_y "$RA_FIRST_BLOCK")"
  check "a tap on today's first block brings up the keyboard" wait_for 15 ime_shown
  sleep 2
  check "its button on the keyboard's toolbar" ra_toolbar_show 'Oznacz blok.*'
  app_shot ra-6-keyboard-toolbar
  ui_tap 'Oznacz blok.*' first 3 || true
  check "… runs its command on the edited block" wait_for 20 ra_journal_has '#oznaczone'
  adb shell input keyevent KEYCODE_BACK # (the keyboard down)
  sleep 1
  # 4. Behind the home screen while the agent works: its foreground service keeps the app answering.
  # (The agent works 20 s first, its calls coming well after the app went behind.) What Android shows
  # meanwhile is kept for a look (the agent's service and its notification): ra-*.txt.
  check "the prompt is sent to the agent" ra_prompt "aplikacja pauza {\"ms\": 20000} && brulion_app_state {} && brulion_app_screenshot {\"path\": \"$OUT/ra-away.png\"}"
  adb shell input keyevent KEYCODE_HOME
  sleep 10
  adb shell dumpsys notification --noredact >"$OUT/ra-notifications.txt"
  adb shell dumpsys activity services "$PKG" >"$OUT/ra-services.txt" 2>&1 || true
  # (A dump halfway through the agent's 20 s: Android 12+ shows a foreground service's notification
  # up to 10 s after it starts, and takes it away 3 s after the turn.)
  check "the agent's notification while it works behind" \
    grep -q "pkg=$PKG .*Notification(channel=agents" "$OUT/ra-notifications.txt"
  check "the agent answered with the app behind" wait_for 90 ra_answered 4
  ra_chat >"$OUT/ra-conversation.md"
  check "… the app's state from behind" ra_states 2
  # No surface behind the home screen: refused at once, never a call that holds the app (it held
  # it, and the agent's stream, until Brulion was in front again: RemoteControl::windowPicture).
  check "… its screenshot refused: not on screen" ra_refused 1
  # The answer as the app's notification (a timer's end a second later: AndroidNotifier::showMessage).
  check "… and its answer is a notification of the app" wait_for 30 ra_answer_notified
  # (Before the next start clears the log: what Android showed after the answer.)
  adb shell dumpsys notification --noredact >"$OUT/ra-notifications-after.txt"
  adb logcat -d -v time >"$OUT/ra-logcat-behind.txt"
  # 5. The screen off while the agent works.
  start_app '--demo --locale pl --route chat'
  check "Brulion is in front again" wait_for 20 running
  check "the prompt is sent to the agent" ra_prompt "aplikacja pauza {\"ms\": 10000} && brulion_app_state {} && brulion_app_screenshot {\"path\": \"$OUT/ra-dark.png\"}"
  adb shell input keyevent KEYCODE_SLEEP
  check "the agent answered with the screen off" wait_for 90 ra_answered 5
  ra_chat >"$OUT/ra-conversation.md"
  check "… the app's state with the screen off" ra_states 3
  check "… its screenshot refused: not on screen" ra_refused 2
  adb shell input keyevent KEYCODE_WAKEUP
  adb shell wm dismiss-keyguard >/dev/null 2>&1 || true
  sleep 3
  app_shot ra-4-after
  # A question of the agent while the phone is in a pocket (behind the home screen) rings as an
  # alarm with "Ring like an alarm when the AI asks" (Settings → AI): asked 10 s after
  # the prompt (the fake agent's "pozwolenie za chwilę").
  start_app '--demo --locale pl --route chat'
  wait_for 20 running || true
  adb shell am start -a android.intent.action.VIEW -d "'brulion://view?name=settings&section=extensions'" >/dev/null
  # (Far down the long Extensions section: the AI group after the built-in extensions.)
  check "Settings show \"Ring like an alarm when the AI asks\"" ui_show 'Dzwoń jak budzik, gdy AI o coś pyta.*' 40
  ui_tap 'Dzwoń jak budzik, gdy AI o coś pyta.*' first 2 || true
  check "… switched on" wait_for 10 ra_question_alarm
  check "the prompt is sent to the agent" ra_prompt "pozwolenie za chwilę"
  adb shell input keyevent KEYCODE_HOME
  sleep 20
  adb shell dumpsys notification --noredact >"$OUT/ra-question.txt"
  adb logcat -d -v time >"$OUT/ra-logcat-question.txt"
  check "the agent's question rings as an alarm" grep -q "pkg=$PKG .*Notification(channel=alarms" "$OUT/ra-question.txt"
  check "… saying what it asks" grep -q 'android.text=String (Udawany agent pyta: Write Zgoda.md)' "$OUT/ra-question.txt"
  ra_chat >"$OUT/ra-conversation.md"
  check "no call waited in vain" bash -c "! grep -q 'no_answer' '$OUT/ra-conversation.md'"
  check "the app is still running" running
  adb logcat -d -v time >"$OUT/ra-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/ra-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/ra-logcat.txt'"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the app lock (--lock) ------------------------------------------------------------------------

# The flags of Brulion's window on screen: the "fl=…" line of its WindowState in `dumpsys window
# windows` ("isOnScreen=true"; with "away": the last one listed, on screen or not). Not the first
# one listed: an activity the app restarted while it started (StartupRelaunch.kt) leaves its
# window, never made secure, in the list for a while. The app's own reports ("FLAG_SECURE on/off")
# go to lock-applock.txt.
lk_flags() { # [away]
  adb logcat -d -s BrulionAppLock:I 2>/dev/null | grep -F 'FLAG_SECURE' >>"$OUT/lock-applock.txt" || true
  adb shell dumpsys window windows | tr -d '\r' |
    awk -v away="${1:-}" '
      function done() {
        if (on && (shown || away != "")) found = flags
        if (on && shown) { print flags; printed = 1; exit }
        on = 0; shown = 0; flags = ""
      }
      /^ *Window #[0-9]+ / { done(); on = /Window\{[^}]*BrulionActivity\}/; next }
      on && / fl=/ { flags = $0; sub(/.* fl=/, "", flags) }
      on && /isOnScreen=true/ { shown = 1 }
      END { if (!printed) { done(); if (!printed && away != "" && found != "") print found } }'
}
# A band across the middle of a screenshot is black: what a secure window gives screencap. The
# window manager's copy of the flags (dumpsys) follows the window's next relayout, which Qt's
# window may not need for half a minute; the surface is secure at once.
lk_screen_black() {
  local raw="$OUT/lock-screen.raw" band="$OUT/lock-band.raw" w h header first rows others
  adb exec-out screencap >"$raw" 2>/dev/null || return 1
  read -r w h < <(od -An -tu4 -N8 "$raw")
  [[ -n ${w:-} && -n ${h:-} ]] && ((w > 0 && h > 0)) || return 1
  header=$(($(stat -c %s "$raw") - w * h * 4)) # 12 or 16 bytes
  first=$((h * 40 / 100)) # whole rows: from 40 % of the height, 5 % of it
  rows=$((h / 20))
  dd if="$raw" of="$band" iflag=skip_bytes,count_bytes skip=$((header + first * w * 4)) \
    count=$((rows * w * 4)) status=none || return 1
  others=$(od -An -v -tx4 "$band" | tr -s ' ' '\n' | grep -c -v -e '^$' -e '^ff000000$' || true)
  ((others == 0))
}
lk_secure() { lk_screen_black || lk_flags | grep -qw SECURE; }
lk_not_secure() {
  local flags
  flags=$(lk_flags)
  [[ -n $flags ]] && ! grep -qw SECURE <<<"$flags" && ! lk_screen_black
}
# The app's own report of the flag (AppLock.kt), the last one: on.
lk_reported_secure() { adb logcat -d -s BrulionAppLock:I | grep -F 'FLAG_SECURE' | tail -n 1 | grep -q 'FLAG_SECURE on'; }
lk_locked() { ui_has 'Usuń cyfrę'; } # the lock screen's keypad ("Delete digit")
# A PIN typed on the lock screen's keypad (its keys named by their digits), then its "Unlock".
lk_type_pin() { # <digits>
  local i xy
  ui_dump
  for ((i = 0; i < ${#1}; i++)); do
    xy=$(ui_nodes "${1:i:1}" | awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2); exit }')
    if [[ -z $xy ]]; then
      echo "    no key ${1:i:1} on the lock screen"
      return 1
    fi
    adb shell input tap "$xy"
    sleep 0.4
  done
  ui_tap 'Odblokuj' first 3
}
# The widgets' snapshot (WidgetStore.kt: shared preferences) — the locked one: "locked": true, no
# tasks, days or notes.
lk_snapshot() { adb shell run-as "$PKG" cat "shared_prefs/$PKG.android.widgets.xml" 2>/dev/null | tr -d '\r'; }
lk_snapshot_locked() {
  local snapshot
  snapshot=$(lk_snapshot)
  grep -q '&quot;locked&quot;:true' <<<"$snapshot" && ! grep -qE '&quot;(tasks|notes)&quot;:' <<<"$snapshot"
}
# Android 13+: the recent apps hold no screenshot of Brulion's task, only one drawn from the app's
# theme (setRecentsScreenshotEnabled(false): "mIsRealSnapshot=false" in the window manager's
# snapshot cache).
lk_recents_screenshot_off() {
  adb shell dumpsys window | tr -d '\r' >"$OUT/lock-window.txt"
  grep -E 'TaskSnapshot\{.*mTopActivityComponent=[^ ]*BrulionActivity' "$OUT/lock-window.txt" | grep -q 'mIsRealSnapshot=false' &&
    ! grep -E 'TaskSnapshot\{.*mTopActivityComponent=[^ ]*BrulionActivity' "$OUT/lock-window.txt" | grep -q 'mIsRealSnapshot=true'
}
lk_front() { # Brulion brought back to the front as its launcher icon does
  adb shell monkey -p "$PKG" -c android.intent.category.LAUNCHER 1 >/dev/null 2>&1
  sleep 5
}
if ((LOCK)); then
  info "App lock: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  first_block='Pierwszy dzień z Brulionem #przewodnik'
  privacy=$(json_arg '{"view":"settings","section":"privacy"}')
  start_app "--demo --locale pl --route $privacy"
  check "the app is running" running
  check "Settings → Privacy offers a PIN" wait_for 30 ui_has 'Ustaw PIN…'
  app_shot lk-1-privacy
  check "no FLAG_SECURE while the lock is off" lk_not_secure
  # The PIN dialog: its first field has the focus (and the keyboard), "Repeat the PIN" next.
  ui_tap 'Ustaw PIN…' || true
  ui_tap 'Nowy PIN.*' first 1 || true
  adb shell input text 2580
  ui_tap 'Powtórz PIN' first 1 || adb shell input keyevent 61
  adb shell input text 2580
  app_shot lk-2-pin-dialog
  ui_tap 'OK' last || true
  check "the PIN is set (the toast)" wait_for 8 ui_has 'PIN jest ustawiony'
  app_shot lk-3-pin-set
  check "no FLAG_SECURE while unlocked (\"While locked\", the default)" lk_not_secure

  # The next start is locked ("Lock when Brulion starts", on by default).
  start_app '--demo --locale pl --route journals'
  check "locked on start: the lock screen's keypad" wait_for 20 lk_locked
  check "nothing of the notes on screen (nor in the accessibility tree)" ui_lacks "$first_block"
  check "FLAG_SECURE while locked (screenshots black)" wait_for 10 lk_secure
  app_shot lk-4-locked-on-start
  lk_type_pin 1111 || true
  sleep 2
  check "a wrong PIN keeps it locked" lk_locked
  lk_type_pin 2580 || true
  check "the right PIN unlocks: today's journal is back" wait_for 15 ui_has "$first_block"
  app_shot lk-5-unlocked
  check "no FLAG_SECURE once unlocked" lk_not_secure

  # In the background: the window is secure at once, the widgets' snapshot hides the notes, the
  # recent apps get no screenshot.
  adb shell input keyevent 3
  check "FLAG_SECURE as soon as Brulion leaves the front (the app's log)" wait_for 10 lk_reported_secure
  check "the widgets' snapshot is the locked one" wait_for 20 lk_snapshot_locked
  adb shell input keyevent 187 # the recent apps
  sleep 3
  app_shot lk-6-recents
  if ((android_api >= 33)); then
    check "the recent apps get no screenshot of Brulion (Android 13+)" wait_for 10 lk_recents_screenshot_off
  fi
  adb shell input keyevent 3
  echo "    (70 s in the background: a phone locks after a minute by default)"
  sleep 70
  lk_front
  check "back after more than a minute: locked" wait_for 15 lk_locked
  check "nothing of the notes on screen" ui_lacks "$first_block"
  check "FLAG_SECURE while locked (screenshots black)" wait_for 10 lk_secure
  app_shot lk-7-locked-on-resume
  lk_type_pin 2580 || true
  check "unlocked again" wait_for 15 ui_has "$first_block"
  adb shell input keyevent 3
  sleep 8
  lk_front
  check "back after a few seconds: still unlocked" wait_for 10 ui_has "$first_block"
  check "and its window no longer secure" wait_for 10 lk_not_secure
  app_shot lk-8-short-leave

  # "Hide Brulion's screen" → "Always": FLAG_SECURE while unlocked too.
  start_app "--demo --locale pl --route $privacy"
  wait_for 20 lk_locked || true
  lk_type_pin 2580 || true
  check "Settings → Privacy after unlocking" wait_for 15 ui_has 'Zmień PIN…'
  ui_show 'Ukrywaj ekran Brulionu.*' || true
  ui_tap 'Ukrywaj ekran Brulionu.*' last || true
  ui_tap 'Zawsze' last || true
  check "\"Always\": FLAG_SECURE while unlocked (screenshots black)" wait_for 10 lk_secure
  ui_tap 'Ukrywaj ekran Brulionu.*' last || true
  ui_tap 'Gdy zablokowany' last || true
  check "\"While locked\" again: no FLAG_SECURE while unlocked" wait_for 10 lk_not_secure

  # The phone's own lock (Android 10+): a screen lock set on the emulator, then "Use the phone's
  # lock" (the PIN asked once more), "Lock now", the system's prompt asking for the phone's PIN.
  if ((android_api >= 29)); then
    adb shell locksettings set-pin 1379 >/dev/null
    start_app "--demo --locale pl --route $privacy"
    wait_for 20 lk_locked || true
    lk_type_pin 2580 || true
    wait_for 15 ui_has 'Zmień PIN…' || true
    check "\"Use the phone's lock\" is offered with a screen lock set" ui_has 'Użyj blokady telefonu'
    ui_tap 'Użyj blokady telefonu' || true
    ui_tap 'Obecny PIN' first 1 || true
    adb shell input text 2580
    ui_tap 'OK' last || true
    check "the phone's lock is chosen (the toast)" wait_for 8 ui_has 'Brulion odblokowuje się blokadą telefonu'
    app_shot lk-9-device-method
    ui_show 'Zablokuj teraz' || true
    ui_tap 'Zablokuj teraz' last 4 || true
    app_shot lk-10-device-prompt
    # The system's prompt for the phone's PIN (its own window): typed, Enter.
    adb shell input text 1379
    adb shell input keyevent 66
    check "the phone's PIN unlocks Brulion" wait_for 15 ui_has 'Użyj zamiast tego PIN-u…'
    app_shot lk-11-device-unlocked
    adb shell locksettings clear --old 1379 >/dev/null || true
  fi
  check "the app is still running" running
  adb logcat -d >"$OUT/lock-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/lock-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/lock-logcat.txt'"
  grep -E 'BrulionAppLock|brulion\.(applock|shell)|lock' "$OUT/lock-logcat.txt" | tail -n 40 >"$OUT/lock-summary.txt" || true
  info "Result"
  cat "$OUT/lock-summary.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- folders, links and tags with a finger (--folders) -------------------------------------------

if ((FOLDERS)); then
  info "Folders, links and tags: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  today_journal="journals/$(adb shell date +%Y-%m-%d | tr -d '\r').md"
  first_block='Pierwszy dzień z Brulionem #przewodnik'
  start_app '--demo --locale pl --route journals'
  check "the app is running" running
  check "UiAutomator sees the app's items (accessibility)" wait_for 30 ui_has "$first_block"
  app_shot fl-1-journal

  # A tag is a link to the page it names. "#przewodnik" ends today's first block (three quarters
  # across on a Pixel 6): the welcome page has the alias "Przewodnik" — it opens with the tag's
  # strip. "#pomysł" ends the fifth: no page has that name — it opens empty, not created.
  adb shell input tap $((SCREEN_W * 76 / 100)) "$(ui_y "$first_block")"
  sleep 3
  app_shot fl-2-tag-alias
  check "a tap on #przewodnik opens the page with that alias" ui_has 'Witaj w Brulionie'
  check "with the tag's strip (Widok tagu)" ui_has 'Widok tagu.*'
  # The drawer opened on that page shows its row in the tree ("Show the open page": revealed
  # while the drawer was closed, placed as it opens) in the list's view, not under its footer.
  check "☰ opens the drawer" ui_tap 'Menu' first
  check "the drawer shows the page's row in its view" wait_for 6 drawer_in_view 'Więcej: Witaj w Brulionie'
  app_shot fl-2b-drawer-on-page
  adb shell input keyevent 4 # Back: the drawer closes
  sleep 2
  check "Back returns to the journal" back_to "$first_block"
  adb shell input tap $((SCREEN_W * 79 / 100)) "$(ui_y 'Pomysł na obiad: .*')"
  sleep 3
  app_shot fl-3-tag-page
  check "a tap on #pomysł opens its page" ui_has 'pomysł'
  check "the blocks tagged #pomysł are among its references" ui_has 'Pomysł na obiad: .*, Otwiera blok.*'
  check "the page is not created by looking at it" vault_lacks pomysł.md
  check "Back returns to the journal" back_to "$first_block"

  # The editing toolbar's "More" ("Więcej"): the block menu of the block being edited; "Copy link"
  # ("Kopiuj odnośnik") → "Block reference" ("Odwołanie do bloku") writes the block's id into the
  # note and copies ((id)).
  adb shell input tap $((SCREEN_W * 24 / 100)) "$(ui_y "$first_block")"
  check "a tap on today's first block brings up the keyboard" wait_for 15 ime_shown
  sleep 2
  # The toolbar scrolls sideways: "More" is near its end (a finger swipes the row there).
  bar_y=$(ui_y 'Narzędzia edycji')
  [[ -n $bar_y ]] && adb shell input swipe $((SCREEN_W * 85 / 100)) "$bar_y" $((SCREEN_W * 10 / 100)) "$bar_y" 300
  sleep 2
  # A swipe that fell short (a slow emulator takes it for a tap or a short drag) leaves the
  # toolbar's "More" out of view (only the top bar's is there): the chevron at the row's right
  # edge scrolls to its end.
  if (($(ui_find_all 'Więcej' | wc -l) < 2)) && ui_has 'Więcej narzędzi edycji'; then
    ui_tap 'Więcej narzędzi edycji' last 2
  fi
  app_shot fl-4-toolbar-end
  # (The top bar has a "More" too: the toolbar's is the lower one.)
  check "the toolbar's Więcej opens the block menu" ui_tap 'Więcej' last
  app_shot fl-5-block-menu
  check "the block menu offers Kopiuj odnośnik" ui_tap 'Kopiuj odnośnik'
  app_shot fl-6-copy-link-menu
  # (No pause: its toast goes after a few seconds.)
  check "Odwołanie do bloku copies the reference" ui_tap 'Odwołanie do bloku.*' first 0
  check "the toast quotes the copied ((id))" wait_for 6 ui_has 'Skopiowano \(\([A-Za-z0-9_-]+\)\)'
  app_shot fl-7-link-copied
  block_id=$(vault_cat "$today_journal" | sed -nE '1s/.* \^([A-Za-z0-9_-]+)[[:space:]]*$/\1/p')
  echo "    the first block's id in $today_journal: ${block_id:-none}"
  check "the block got its id in the note" test -n "$block_id"
  # The clipboard read back through the app: pasted at the end of another block with Ctrl+V
  # (`input keycombination`, Android 13+), the reference lands in the note.
  if ((android_api >= 33)); then
    adb shell input tap $((SCREEN_W * 25 / 100)) "$(ui_y 'Przeczytane dziś: .*')"
    sleep 2
    adb shell input keycombination 113 123 # Ctrl+End
    adb shell input keyevent 62            # a space
    adb shell input keycombination 113 50  # Ctrl+V
    sleep 2
    app_shot fl-8-pasted
    check "the copied ((id)) pastes back into another block" \
      wait_for 10 vault_grep "$today_journal" "^- Przeczytane dziś: .*\[\[Książki 2026\]\] \(\($block_id\)\)$"
  else
    echo "    (no paste: \`input keycombination\` needs Android 13+)"
  fi

  # A link to a page in a folder: each path part a link of its own (docs/SYNTAX.md §2 "Path
  # parts"). UiAutomator turns Qt's accessibility on, so the parts are link nodes named by their
  # text (BLinkTargets) — what a screen reader (TalkBack) gets too. The block comes from "another
  # program"; the app reads it when it comes back to the foreground.
  parts_line='- Zapytać się [[Projekty/Remont mieszkania]] o plan'
  # Escape ends the edited block (the paste above) and selects it; Back ends the selection mode
  # (a tap in it would move the selection's end instead of following a link).
  adb shell input keyevent 111
  sleep 2
  if ui_has 'Kopiuj, Ctrl\+C'; then
    adb shell input keyevent 4
    sleep 2
  fi
  check "no block is selected (the selection's tools are gone)" ui_lacks 'Kopiuj, Ctrl\+C'
  check "no keyboard" wait_for 6 ime_hidden
  vault_append "$today_journal" "$parts_line"
  journal_unchanged() {
    local now
    now=$(vault_cat "$today_journal")
    [[ $now == "$journal_before" ]] && return 0
    diff <(printf '%s\n' "$journal_before") <(printf '%s\n' "$now") | head -n 20
    return 1
  }
  adb shell input keyevent 3 # Home
  sleep 2
  adb shell am start -n "$ACTIVITY" >/dev/null
  check "the journal shows the block with the link" wait_for 30 ui_has 'Zapytać się .*o plan'
  journal_before=$(vault_cat "$today_journal") # as the app read it (the appended line in it)
  check "UiAutomator sees its path part as a link of its own" wait_for 10 ui_has 'Projekty'
  check "and its page part" ui_has 'Remont mieszkania'
  app_shot fl-lp-1-journal
  check "a tap on Projekty opens the folder's pages" ui_tap 'Projekty' first 3
  app_shot fl-lp-2-folder
  check "the folder's view lists Remont mieszkania" wait_for 10 ui_has 'Remont mieszkania.*'
  check "and not the journal" ui_lacks 'Zapytać się .*o plan'
  check "Back returns to the journal" back_to 'Zapytać się .*o plan'
  # The page part of that block: the "Remont mieszkania" node nearest to its "Projekty" (the journal
  # links the page by name elsewhere too).
  # (One dump at a time: two uiautomator dumps at once make the second one crash.)
  parts_y=$(ui_y 'Projekty')
  near_xy=$(ui_find_all 'Remont mieszkania' | awk -v y="${parts_y:-0}" '{ d = $2 - y; if (d < 0) d = -d; print d, $1, $2 }' |
    sort -n | head -n 1 | cut -d ' ' -f 2-)
  check "a tap on Remont mieszkania opens the page" test -n "$near_xy"
  if [[ -n $near_xy ]]; then
    adb shell input tap "$near_xy"
  fi
  sleep 3
  app_shot fl-lp-3-page
  check "the page Remont mieszkania is shown" wait_for 10 ui_has 'Budżet całkowity to .*'
  check "Back returns to the journal" back_to 'Zapytać się .*o plan'
  long_press "$(ui_find_all 'Projekty' | head -n 1)"
  sleep 2
  app_shot fl-lp-4-menu
  check "the menu offers Pokaż folder" ui_has 'Pokaż folder'
  check "and Kopiuj ścieżkę folderu" ui_has 'Kopiuj ścieżkę folderu'
  adb shell input keyevent 4 # Back: the menu closes
  sleep 2
  check "the journal is unchanged apart from the appended line" journal_unchanged
  check "with the line as written" vault_grep "$today_journal" '^- Zapytać się \[\[Projekty/Remont mieszkania\]\] o plan$'

  # A new folder from the drawer's "Pages" ("Strony") header: its "+" → "New folder" ("Nowy
  # folder"), the name typed.
  # Whatever is tapped in the drawer's list is first brought into its view (drawer_tap).
  check "☰ opens the drawer" ui_tap 'Menu' first
  check "the drawer shows the Strony section" wait_for 10 ui_has 'Strony.*'
  app_shot fl-9-drawer
  check "the Strony header's + opens its menu" drawer_tap 'Nowa strona lub folder'
  check "its Nowy folder opens the dialog" ui_tap 'Nowy folder'
  # The name typed on the keyboard, "Create" ("Utwórz") tapped while it still composes the word.
  type_on_keyboard Archiwum
  sleep 1
  app_shot fl-10-new-folder
  check "Utwórz takes the word the keyboard still composes" ui_tap 'Utwórz' last
  check "the folder Archiwum is made" wait_for 10 vault_name Archiwum
  folder=$(vault_name Archiwum || true)
  folder=${folder:-Archiwum}
  echo "    the folder: $folder"
  # The drawer opens again with the new folder revealed: its row in the list's view, above the
  # sync footer (the app placed it while the drawer still had the keyboard's height: the row
  # ended up under the footer, where a tap opened the sync center — sweep2, 2026-10-29).
  check "and shows in the tree, in the drawer's view" wait_for 6 drawer_in_view "$folder(, folder .*)?"
  app_shot fl-11-folder-made

  # "⋯" on a page of the tree → "Move to…" ("Przenieś do…"): "Remont mieszkania" from Projekty
  # into Archiwum.
  check "the folder Projekty is brought into the drawer's view" drawer_show 'Projekty, folder .*'
  if ui_has 'Projekty, folder zwinięty'; then
    check "a tap opens it" ui_tap 'Projekty, folder zwinięty'
  fi
  check "the page's row has its ⋯ button" drawer_tap 'Więcej: Remont mieszkania'
  app_shot fl-12-row-menu
  check "its menu offers Przenieś do…" ui_tap 'Przenieś do…'
  check "the move sheet opens" ui_has 'Przenieś „Remont mieszkania”'
  type_on_keyboard Archiwum # its search field has the keyboard
  sleep 1
  adb shell input keyevent 66 # Enter: the first folder found
  sleep 2
  # (Its "Updated links: 1 (in 1 note)" is plain text: the screenshot shows it.)
  app_shot fl-13-move-sheet
  check "Przenieś tutaj moves it" ui_tap 'Przenieś tutaj' last
  # Two links: the query's path:Projekty filter and the path link [[Projekty/Remont mieszkania]]
  # appended above (the bare [[Remont mieszkania]] still names the page).
  moved_toast='Przeniesiono do „'"$folder"'”, zaktualizowano 2 linki'
  check "the toast says what the move rewrote, with Cofnij" wait_for 6 ui_has "$moved_toast"
  app_shot fl-14-moved
  check "the page is in $folder" vault_has "$folder/Remont mieszkania.md"
  check "and no longer in Projekty" vault_lacks 'Projekty/Remont mieszkania.md'
  check "its query's filter path:Projekty follows it (path:$folder)" \
    vault_grep "$folder/Remont mieszkania.md" "^type:tasks path:$folder status:open sort:due\$"
  check "the journal's links to it are unchanged" vault_grep "$today_journal" '\[\[Remont mieszkania\]\]'
  check "its path link follows it" vault_grep "$today_journal" "^- Zapytać się \\[\\[$folder/Remont mieszkania\\]\\] o plan\$"

  adb logcat -d >"$OUT/folders-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/folders-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/folders-logcat.txt'"
  grep -E 'qml|brulion' "$OUT/folders-logcat.txt" | tail -n 40 >"$OUT/folders-summary.txt" || true
  info "Result"
  cat "$OUT/folders-summary.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the system's file pickers (--pickers) ----------------------------------------------------

if ((PICKERS)); then
  info "File pickers: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  documents_front() { adb shell dumpsys window | grep -E 'mCurrentFocus|mFocusedApp' | grep -q documentsui; }
  brulion_front() { adb shell dumpsys window | grep -E 'mCurrentFocus' | grep -q "$PKG"; }
  # DocumentsUI in the Download folder, until the item so named shows: the folder Download where
  # it lists the storage's folders (the folder picker opens at the storage's top), else the
  # Downloads root from its drawer of roots (the file pickers open in Recent or the root used last).
  documents_downloads() { # <ERE>
    # (DocumentsUI lists the files a moment after it is in front — on a freshly booted emulator
    # its first scan of the storage took longer than 15 s, and the roots' drawer was tapped while
    # the storage's folders were still coming: ui-final, 2026-10-31.)
    wait_for 40 ui_has "$1|Download|Pobrane|Show roots|Pokaż katalogi główne|Pokaż elementy główne" || true
    ui_has "$1" && return 0
    if wait_for 5 ui_has 'Download|Pobrane'; then
      ui_tap 'Download|Pobrane' first 3 || return 1
    else
      ui_tap 'Show roots|Pokaż katalogi główne|Pokaż elementy główne' first 2 || return 1
      ui_tap 'Downloads|Pobrane' first 3 || return 1
    fi
    wait_for 10 ui_has "$1"
  }
  # The saved ZIP anywhere in Download (DocumentsUI's save picker opens in the folder used last).
  downloads_zip() { adb shell find /sdcard/Download -name "'*.zip'" 2>/dev/null | tr -d '\r' | head -n 1; }
  zip_saved() { [[ -n $(downloads_zip) ]]; }
  # A finger drags the view up until the item so named lies wholly above the bottom navigation —
  # its top, read from its Journals tab (a node under the navigation is
  # "on screen" for UiAutomator, and a tap there switches the view) — and below the top bar.
  pk_show() { # <ERE>
    local item nav _ y1 y2
    for _ in 1 2 3 4 5 6 7 8; do
      ui_dump
      item=$(ui_nodes "$1" | head -n 1)
      nav=$(ui_nodes 'Dziennik' | tail -n 1 | cut -d ' ' -f 2)
      nav=${nav:-$((SCREEN_H * 4 / 5))}
      if [[ -n $item ]]; then
        read -r _ y1 _ y2 <<<"$item"
        if (((y1 + y2) / 2 > SCREEN_H / 6 && y2 <= nav)); then
          echo "    $1 at y=$y1…$y2, the bottom navigation from y=$nav (px)"
          return 0
        fi
      fi
      adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 70 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 35 / 100)) 500
      sleep 2
    done
    return 1
  }
  # Files on shared storage: a note in Download, a folder of notes below it (Android lets no app
  # take Download itself as a tree).
  printf '# Zażółć gęślą jaźń\r\n\r\n- pierwszy blok ąę\r\n' >"$OUT/Zażółć.md"
  printf -- '- notatka w folderze\n' >"$OUT/Pierwsza.md"
  printf -- '- źródło ćma\n' >"$OUT/Źródła.md"
  adb shell rm -rf "'/sdcard/Download/Notatki z telefonu'" "'/sdcard/Download/Zażółć.md'" >/dev/null 2>&1 || true
  adb shell 'rm -f /sdcard/Download/*.zip' >/dev/null 2>&1 || true
  adb shell mkdir -p "'/sdcard/Download/Notatki z telefonu'"
  adb push "$OUT/Zażółć.md" "/sdcard/Download/Zażółć.md" >/dev/null
  adb push "$OUT/Pierwsza.md" "/sdcard/Download/Notatki z telefonu/Pierwsza.md" >/dev/null
  adb push "$OUT/Źródła.md" "/sdcard/Download/Notatki z telefonu/Źródła.md" >/dev/null
  adb shell content call --uri content://media --method scan_volume --arg external_primary >/dev/null 2>&1 || true
  sleep 3

  # 1. Files: ACTION_OPEN_DOCUMENT, a note picked by its name.
  start_app '--demo --locale pl --route importExport'
  check "the app is running" running
  # (The first start on a freshly wiped emulator can take a minute.)
  check "the import offers 'Wybierz pliki…'" wait_for 90 ui_has 'Wybierz pliki…'
  check "… shown above the bottom navigation" pk_show 'Wybierz pliki…'
  app_shot pk-1-import
  check "'Wybierz pliki…' is tapped" ui_tap 'Wybierz pliki…' first 4
  check "the system's document picker is in front (DocumentsUI)" wait_for 15 documents_front
  app_shot pk-2-documents
  check "it shows the Download folder's note" documents_downloads 'Zażółć\.md'
  check "a tap picks it" ui_tap 'Zażółć\.md' first 4
  check "Brulion is back in front" wait_for 15 brulion_front
  check "the import's preview is named after the note" wait_for 30 ui_has 'Zażółć\.md'
  check "… and offers to import it" ui_has 'Importuj [0-9]+ plik.*'
  app_shot pk-3-files-preview

  # 2. A folder: ACTION_OPEN_DOCUMENT_TREE, "Use this folder", "Allow".
  start_app '--demo --locale pl --route importExport'
  check "the import offers 'Wybierz folder…'" wait_for 30 ui_has 'Wybierz folder…'
  check "… shown above the bottom navigation" pk_show 'Wybierz folder…'
  check "'Wybierz folder…' is tapped" ui_tap 'Wybierz folder…' first 4
  check "the system's folder picker is in front" wait_for 15 documents_front
  check "it shows the folder of notes" documents_downloads 'Notatki z telefonu'
  check "the folder is opened" ui_tap 'Notatki z telefonu' first 3
  app_shot pk-4-folder
  check "'Use this folder'" ui_tap 'USE THIS FOLDER|Use this folder|UŻYJ TEGO FOLDERU|Użyj tego folderu' last 3
  app_shot pk-5-allow
  check "'Allow'" ui_tap 'ALLOW|Allow|ZEZWÓL|Zezwól' last 4
  check "Brulion is back in front" wait_for 15 brulion_front
  check "the preview is named after the folder" wait_for 30 ui_has 'Notatki z telefonu'
  check "… and lists its notes" ui_has 'Importuj 2 pliki'
  app_shot pk-6-folder-preview

  # 3. Export → "Save": ACTION_CREATE_DOCUMENT with the export's name, saved in Download.
  start_app "--demo --locale pl --route $(json_arg '{"view":"importExport","tab":"export"}')"
  check "the export offers 'Eksportuj…'" wait_for 30 ui_has 'Eksportuj…'
  check "… shown above the bottom navigation" pk_show 'Eksportuj…'
  check "'Eksportuj…' is tapped" ui_tap 'Eksportuj…' first 6
  check "the system's save picker is in front" wait_for 30 documents_front
  app_shot pk-7-save
  ui_dump
  zip_name=$(sed 's/<node /\n<node /g' "$OUT/ui.xml" | sed -nE 's/.*text="([^"]*\.zip)".*/\1/p' | head -n 1)
  echo "    the save picker suggests: ${zip_name:-nothing}"
  check "… with the export's file name (EXTRA_TITLE)" test -n "$zip_name"
  check "it shows the Download folder (or the folder used last)" documents_downloads 'Notatki z telefonu'
  check "'Save'" ui_tap 'SAVE|Save|ZAPISZ|Zapisz' last 4
  check "Brulion is back in front" wait_for 15 brulion_front
  check "the ZIP is in Download" wait_for 20 zip_saved
  saved=$(downloads_zip || true)
  echo "    saved: ${saved:-nothing}"
  adb shell ls -la /sdcard/Download/ >"$OUT/download-listing.txt" 2>&1 || true
  adb shell content query --uri content://media/external/downloads --projection _display_name:relative_path:_size \
    >>"$OUT/download-listing.txt" 2>&1 || true
  if [[ -n $saved ]]; then
    adb pull "$saved" "$OUT/export.zip" >/dev/null 2>&1 || true
    check "… named as suggested" test "${saved##*/}" = "$zip_name"
    check "… a ZIP archive with the notebook" bash -c "[[ \$(head -c 2 '$OUT/export.zip') == PK ]] && (( \$(stat -c %s '$OUT/export.zip') > 1000 ))"
  fi
  app_shot pk-8-saved

  adb logcat -d >"$OUT/pickers-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/pickers-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/pickers-logcat.txt'"
  check "no file picker failed to open" bash -c "! grep -q 'No file picker could be shown' '$OUT/pickers-logcat.txt'"
  info "Result"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- a folder picked in the system's dialog: the app for Google Play (--device-folder) -----------

if ((DEVICEFOLDER)); then
  info "A folder picked in the system's dialog: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb uninstall "$PKG" >/dev/null 2>&1 || true # a fresh start: no notebook, no grant
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  adb shell dumpsys package "$PKG" | grep -q 'MANAGE_EXTERNAL_STORAGE' && die "$APP_APK asks for All files access: not the app for Google Play"
  documents_front() { adb shell dumpsys window | grep -E 'mCurrentFocus|mFocusedApp' | grep -q documentsui; }
  brulion_front() { adb shell dumpsys window | grep -E 'mCurrentFocus' | grep -q "$PKG/"; }
  # The app's copy of a note (files/Folders/Notatki/…), and the folder's.
  app_file() { adb shell run-as "$PKG" cat "'files/Folders/Notatki/$1'" 2>/dev/null | tr -d '\r'; }
  folder_file() { adb shell cat "'/sdcard/Documents/Notatki/$1'" 2>/dev/null | tr -d '\r'; }
  app_has() { [[ $(app_file "$1") == *"$2"* ]]; }
  folder_has() { [[ $(folder_file "$1") == *"$2"* ]]; }
  # DocumentsUI's folder picker at the storage's top, down a path: each folder tapped until the next
  # name shows (a tap while DocumentsUI still lays the storage's folders out goes nowhere: the first
  # run, 2026-11-23). The last name is only looked for: something inside the last folder.
  documents_open() { # <ERE> <ERE> … <ERE inside the last folder>
    local i _
    local -a names=("$@")
    wait_for 40 ui_has "${names[0]}" || return 1
    for ((i = 0; i + 1 < ${#names[@]}; i++)); do
      for _ in 1 2 3; do
        ui_tap "${names[i]}" first 3 || true
        wait_for 10 ui_has "${names[i + 1]}" && break
      done
      ui_has "${names[i + 1]}" || return 1
    done
  }

  # A Syncthing folder of notes on shared storage, written as another app would.
  printf -- '- [ ] Odebrać paczkę ⏰ 2026-11-23 18:00\n' >"$OUT/journal.md"
  printf -- '# Łódź\n- rejs po jeziorze\n' >"$OUT/lodz.md"
  printf '{"journalsFolder": "Dziennik"}\n' >"$OUT/config.json"
  adb shell rm -rf /sdcard/Documents/Notatki >/dev/null 2>&1 || true
  adb shell mkdir -p /sdcard/Documents/Notatki/Dziennik /sdcard/Documents/Notatki/Projekty /sdcard/Documents/Notatki/.brulion
  adb push "$OUT/journal.md" /sdcard/Documents/Notatki/Dziennik/2026-11-23.md >/dev/null
  adb push "$OUT/lodz.md" "/sdcard/Documents/Notatki/Projekty/Łódź.md" >/dev/null
  adb push "$OUT/config.json" /sdcard/Documents/Notatki/.brulion/config.json >/dev/null

  # 1. The start screen: "Choose a folder…", no path to type.
  start_app '--onboarding --locale pl'
  check "the app is running" running
  check "the start screen offers 'Wybierz folder…'" wait_for 90 ui_has 'Wybierz folder…'
  check "… and no path to type (no 'Otwórz notatnik')" bash -c "! grep -q 'Otwórz notatnik' '$OUT/ui.xml'"
  app_shot df-1-start
  # 2. DocumentsUI: the folder, "Use this folder", "Allow".
  check "'Wybierz folder…' is tapped" ui_tap 'Wybierz folder…' first 4
  check "the system's folder picker is in front" wait_for 15 documents_front
  app_shot df-2-picker
  # (Documents: near the top of the storage's folders. A folder lower in DocumentsUI's grid can be
  # missing from UiAutomator's dump of a picker just opened, though on screen: the first runs.)
  check "it reaches Documents/Notatki" documents_open 'Documents' 'Notatki' 'Dziennik|Projekty'
  app_shot df-3-folder
  check "'Use this folder'" ui_tap 'USE THIS FOLDER|Use this folder|UŻYJ TEGO FOLDERU|Użyj tego folderu' last 3
  check "'Allow'" ui_tap 'ALLOW|Allow|ZEZWÓL|Zezwól' last 4
  check "Brulion is back in front" wait_for 20 brulion_front
  # 3. The first copy, then the notebook opens.
  check "the folder's notes are in the app's copy" wait_for 60 app_has 'Projekty/Łódź.md' 'rejs po jeziorze'
  check "… the journal with its reminder" app_has 'Dziennik/2026-11-23.md' 'Odebrać paczkę'
  check "… and the folder's settings (not a new notebook's)" app_has '.brulion/config.json' 'Dziennik'
  sleep 5
  app_shot df-4-notebook

  # 4. Into the app: a note written into the folder (as Syncthing does) comes in at the next start.
  printf -- '- dopisane na komputerze: żółw\n' >"$OUT/pc.md"
  adb push "$OUT/pc.md" "/sdcard/Documents/Notatki/Z komputera.md" >/dev/null
  # … and a film of 6 MiB (over the sync's 4 MiB: read from the document in pieces, through its
  # file descriptor — never whole through the JVM).
  head -c $((6 * 1024 * 1024)) /dev/urandom >"$OUT/film.mp4"
  adb shell mkdir -p /sdcard/Documents/Notatki/assets
  adb push "$OUT/film.mp4" /sdcard/Documents/Notatki/assets/film.mp4 >/dev/null
  film_sum=$(sha256sum "$OUT/film.mp4" | cut -d' ' -f1)
  app_film_is_whole() { [[ $(adb shell run-as "$PKG" sha256sum files/Folders/Notatki/assets/film.mp4 2>/dev/null | cut -d' ' -f1) == "$film_sum" ]]; }
  start_app "--locale pl --route $(json_arg '{"view":"sync","tab":"syncthing"}')"
  check "a note written into the folder came in" wait_for 60 app_has 'Z komputera.md' 'żółw'
  check "… and the 6 MiB film, byte for byte" wait_for 120 app_film_is_whole
  check "the sync center shows the folder" wait_for 30 ui_has 'Folder „Notatki” na tym telefonie'
  app_shot df-5-sync-center

  # 5. Out of the app: the app's copy changed behind its back (the vault's rescan finds it within 2
  # minutes; an edit in the app is seen at once) goes to the folder.
  adb shell run-as "$PKG" sh -c "'printf -- \"- dopisane w telefonie: łódź\\n\" >> \"files/Folders/Notatki/Projekty/Łódź.md\"'"
  check "the note changed in the app reached the folder" wait_for 200 folder_has 'Projekty/Łódź.md' 'dopisane w telefonie'
  check "… its first lines kept" folder_has 'Projekty/Łódź.md' 'rejs po jeziorze'
  app_shot df-6-synced
  # … and a 6 MiB file put into the app's copy: written into the folder in pieces (a part file
  # beside it, renamed into place: TreeFolder.beginWrite, finishWrite), byte for byte, no part left.
  head -c $((6 * 1024 * 1024)) /dev/urandom >"$OUT/upload.bin"
  upload_sum=$(sha256sum "$OUT/upload.bin" | cut -d' ' -f1)
  adb push "$OUT/upload.bin" /data/local/tmp/brulion-upload.bin >/dev/null
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-upload.bin files/Folders/Notatki/assets/upload.bin
  adb shell rm -f /data/local/tmp/brulion-upload.bin
  folder_upload_is_whole() { [[ $(adb shell sha256sum /sdcard/Documents/Notatki/assets/upload.bin 2>/dev/null | cut -d' ' -f1) == "$upload_sum" ]]; }
  check "the 6 MiB file of the app reached the folder, byte for byte" wait_for 200 folder_upload_is_whole
  check "… and no part file is left beside it" bash -c "! adb shell ls -a /sdcard/Documents/Notatki/assets | grep -q brulion-"

  adb logcat -d >"$OUT/device-folder-logcat.txt"
  grep -E 'Folder sync|brulion.sync|BrulionTreeFolder' "$OUT/device-folder-logcat.txt" | tail -n 40 || true
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/device-folder-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/device-folder-logcat.txt'"
  info "Result"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- "Share → Brulion" (--share) -----------------------------------------------------------------

SHARE_ACTIVITY=$PKG/$PKG.android.ShareActivity
# No copy left in the share inbox (files/share-in/<stamp>/…) once a share is saved.
inbox_empty() { [[ -z $(adb shell run-as "$PKG" find files/share-in -type f 2>/dev/null | tr -d '\r') ]]; }
# A notebook file byte for byte (through base64: no line ending conversion; not `exec-out`, which
# passes the quotes of a path with spaces on to run-as).
vault_bytes() { adb shell run-as "$PKG" base64 "\"$VAULT/$1\"" 2>/dev/null | tr -d '\r\n' | base64 -d; } # <file>
vault_same() { vault_bytes "$1" | cmp -s - "$2"; } # <file> <local>
# A file pushed to the shared Download folder, as the MediaStore content:// URI another app shares.
media_uri() { # <file name>
  local id
  id=$(adb shell content query --uri content://media/external/file --projection _id \
    --where "\"_display_name='$1'\"" 2>/dev/null | sed -nE 's/.*_id=([0-9]+).*/\1/p' | head -n 1)
  [[ -n $id ]] && echo "content://media/external/file/$id"
}

if ((SHARE)); then
  info "Share to Brulion: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  # Reading a file another app put on shared storage through MediaStore.
  adb shell appops set "$PKG" MANAGE_EXTERNAL_STORAGE allow 2>/dev/null || true
  today_journal="journals/$(adb shell date +%Y-%m-%d | tr -d '\r').md"
  start_app '--demo --locale pl --route journals'
  check "the app is running" running

  # 1. Text while the app runs: the dialog, today's journal by default, no date parsing.
  adb shell am start -n "$SHARE_ACTIVITY" -a android.intent.action.SEND -t text/plain \
    --es android.intent.extra.SUBJECT "'Artykuł na jutro'" \
    --es android.intent.extra.TEXT "'Zażółć gęślą jaźń https://example.org/łódź'" >/dev/null
  check "the share dialog opens" wait_for 20 ui_has 'Zapisz w Brulionie'
  app_shot sh-1-text-dialog
  check "Zapisz saves it" ui_tap 'Zapisz' last
  check "a block of today's journal: the link with the title, no reminder" \
    wait_for 10 vault_grep "$today_journal" '^- \[Artykuł na jutro\]\(https://example.org/łódź\) — Zażółć gęślą jaźń$'
  app_shot sh-2-text-saved

  # 2. A .md file after a cold start: a new page by default, its bytes kept.
  printf '# Lista zakupów\r\n\r\n- [ ] mleko\r\n- [ ] chleb ąę\r\n' >"$OUT/Lista zakupów.md"
  adb push "$OUT/Lista zakupów.md" "/sdcard/Download/Lista zakupów.md" >/dev/null
  adb shell content call --uri content://media --method scan_volume --arg external_primary >/dev/null 2>&1 ||
    adb shell am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE \
      -d "'file:///sdcard/Download/Lista zakupów.md'" >/dev/null
  sleep 3
  uri=$(media_uri 'Lista zakupów.md' || true)
  echo "    the shared file: ${uri:-not in MediaStore}"
  check "MediaStore lists the pushed file" test -n "$uri"
  adb shell am force-stop "$PKG"
  adb logcat -c
  adb shell am start -n "$SHARE_ACTIVITY" -a android.intent.action.SEND -t text/markdown \
    --eu android.intent.extra.STREAM "$uri" --grant-read-uri-permission >/dev/null
  # (A cold start has no --locale pl: the app speaks the phone's language.)
  check "a cold start opens the share dialog" wait_for 40 ui_has 'Zapisz w Brulionie|Save to Brulion'
  check "the file is listed" ui_has 'Lista zakupów.md'
  app_shot sh-3-file-dialog
  check "Zapisz saves it" ui_tap 'Zapisz|Save' last
  check "a new page named after the file" wait_for 10 vault_has 'Lista zakupów.md'
  check "its bytes kept (CRLF too)" vault_same 'Lista zakupów.md' "$OUT/Lista zakupów.md"
  vault_bytes 'Lista zakupów.md' >"$OUT/Lista zakupów (saved).md" || true
  check "the copies in files/share-in are gone" inbox_empty
  app_shot sh-4-file-saved

  # 3. A picture: not offered (text/* only), and refused when sent to the activity anyway.
  adb shell am start -n "$SHARE_ACTIVITY" -a android.intent.action.SEND -t image/png \
    --es android.intent.extra.TEXT "''" >/dev/null 2>&1 || true
  sleep 3
  check "nothing to save: no dialog" ui_lacks 'Zapisz w Brulionie'
  check "the share sheet offers Brulion for text" bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL shell cmd package query-activities -a android.intent.action.SEND -t text/plain | grep -q ShareActivity"
  check "but not for pictures" bash -c \
    "! '$SDK/platform-tools/adb' -s $SERIAL shell cmd package query-activities -a android.intent.action.SEND -t image/png | grep -q ShareActivity"

  # 4. Several files at once from the system's file manager (ACTION_SEND_MULTIPLE, which `am` cannot
  # send): two text files and a picture. The selection's type is */*, which the share sheet may
  # match with Brulion's text/* filter: then the dialog lists the picture as not a text file;
  # otherwise the picture is left out of the selection. Either way the text files go to today's
  # journal, one block per file.
  printf 'Notatka ąę\nwiersz 2\n' >"$OUT/Notatka źdźbło.txt"
  adb push "$OUT/Notatka źdźbło.txt" "/sdcard/Download/Notatka źdźbło.txt" >/dev/null
  adb exec-out screencap -p >"$OUT/obrazek.png"
  adb push "$OUT/obrazek.png" /sdcard/Download/obrazek.png >/dev/null
  adb shell content call --uri content://media --method scan_volume --arg external_primary >/dev/null 2>&1 || true
  sleep 2
  adb shell am start -a android.intent.action.VIEW -t vnd.android.document/root \
    -d content://com.android.providers.downloads.documents/root/downloads >/dev/null
  check "the file manager lists the files" wait_for 15 ui_has 'Notatka źdźbło\.txt'
  xy=$(ui_find_all 'Lista zakupów\.md' | head -n 1)
  [[ -z $xy ]] || long_press "$xy"
  sleep 2
  ui_tap 'Notatka źdźbło\.txt' first 1 || true
  ui_tap 'obrazek\.png' first 1 || true
  check "three files selected" ui_has '3 selected|Zaznaczono: 3|3 wybrane'
  share_sheet() { # the share sheet of the selection, expanded
    ui_tap 'Share|Udostępnij' first 4 || return 1
    adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 70 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 25 / 100)) 300
    sleep 2
  }
  check "the share sheet opens" share_sheet
  app_shot sh-5-share-sheet
  with_picture=0
  if ui_has 'Brulion'; then
    with_picture=1
    echo "    the share sheet offers Brulion for the selection with the picture (*/*)"
  else
    echo "    the share sheet leaves Brulion out for the selection with the picture: the picture deselected"
    adb shell input keyevent 4
    sleep 2
    ui_tap 'obrazek\.png' first 1 || true
    check "two text files selected" ui_has '2 selected|Zaznaczono: 2|2 wybrane'
    check "the share sheet opens" share_sheet
  fi
  check "… and offers Brulion" ui_tap 'Brulion' first 4
  check "the share dialog lists the text files" wait_for 30 ui_has 'Notatka źdźbło\.txt'
  check "… the .md one too" ui_has 'Lista zakupów\.md'
  if ((with_picture)); then
    check "… and the picture, which it cannot save" ui_has 'obrazek\.png'
  fi
  app_shot sh-6-files-dialog
  check "Zapisz saves them" ui_tap 'Zapisz|Save' last
  check "one block per file: the .md" wait_for 10 vault_grep "$today_journal" '^- \*\*Lista zakupów\*\*$'
  check "… and the .txt with its lines" bash -c "grep -A2 -x -- '- \*\*Notatka źdźbło\*\*' <<<\"\$1\" | grep -qx '  wiersz 2'" _ "$(vault_cat "$today_journal")"
  check "… nothing of the picture" bash -c "! grep -q obrazek <<<\"\$1\"" _ "$(vault_cat "$today_journal")"
  check "the copies in files/share-in are gone" wait_for 6 inbox_empty
  app_shot sh-7-files-saved

  adb logcat -d >"$OUT/share-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/share-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/share-logcat.txt'"
  info "Result"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- brulion:// links and automation intents (--automation) ---------------------------------------

AUTOMATION_ACTIVITY=$PKG/$PKG.android.AutomationActivity
AUTOMATION_RECEIVER=$PKG/$PKG.android.AutomationReceiver
RUN_ACTION=$PKG.action.RUN
# The process of the automation requests (a Qt service of its own) and the app's main process.
# Qt is not loaded in the app's own process (the receiver and the activity are Kotlin only; Qt runs in
# ":automation"); a process that is gone loaded nothing either.
qt_not_in_main() {
  local pid
  pid=$(adb shell pidof "$PKG" | tr -d '\r')
  # (Its own maps, read as the app: the shell may not read another user's without adb root.)
  [[ -z $pid ]] || [[ $(adb shell run-as "$PKG" grep -c libbrulion "/proc/$pid/maps" | tr -d '\r') == 0 ]]
}
automation_prefs_has() { adb shell run-as "$PKG" cat "$1" 2>/dev/null | grep -q -- "$2"; } # <file> <text>
# The notebook's automation key (Settings → Automatyzacja made it): the only entry of the key file.
automation_key() {
  adb shell run-as "$PKG" cat files/secrets/automation-keys.json 2>/dev/null | grep -oE '"[a-z2-7]{32}"' | head -n 1 | tr -d '"'
}
# The result broadcast's line in the log (Automation.broadcastResult).
result_logged() { adb logcat -d -s BrulionAutomation:I | grep -q -- "result: $1"; } # <ERE>

if ((AUTOMATION)); then
  info "Automation: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  today=$(adb shell date +%Y-%m-%d | tr -d '\r')
  today_journal="journals/$today.md"
  start_app '--demo --locale pl --route journals'
  check "the app is running" running

  # A busy host makes the launcher stop answering: its dialog covers the app (and the dump of the
  # screen), so the checks of what is shown wait it away first.
  dismiss_anr() { if ui_has "isn't responding|nie odpowiada"; then ui_tap 'Wait|Czekaj' first 1 || true; fi; }
  au_ui_has() { dismiss_anr; ui_has "$1"; } # <ERE>
  adb shell settings put global hide_error_dialogs 1 >/dev/null 2>&1 || true
  dismiss_anr

  # 1. Links that only open: at once, nothing asked (the app logs where the address came from).
  adb shell am start -a android.intent.action.VIEW -d "'brulion://view?name=calendar'" >/dev/null
  check "brulion://view reaches the app" wait_for 20 log_has 'brulion:// address from android: view'
  check "… which opens the calendar" wait_for 15 au_ui_has 'Kalendarz'
  app_shot au-1-calendar
  adb shell am start -a android.intent.action.VIEW -d "'brulion://view?name=settings&section=automation'" >/dev/null
  check "… and Settings → Automatyzacja" wait_for 15 au_ui_has 'Utwórz klucz'
  app_shot au-2-settings

  # 2. A write without the key: the confirmation, written only after "Zapisz".
  adb shell am start -a android.intent.action.VIEW \
    -d "'brulion://append?text=Z%20linku%20%C5%BC%C3%B3%C5%82w&x-source=Test'" >/dev/null
  check "a write without the key asks first" wait_for 15 au_ui_has 'Zapisać z linku\?'
  check "… saying where" au_ui_has 'Dzisiejszy dziennik'
  check "… nothing written before Zapisz" bash -c "! grep -q 'Z linku żółw' <<<\"\$1\"" _ "$(vault_cat "$today_journal")"
  app_shot au-3-confirm
  check "Zapisz writes it" ui_tap 'Zapisz' last
  check "the block is in today's journal" wait_for 10 vault_grep "$today_journal" '^- Z linku żółw$'

  # 3. The notebook's key, made in the settings.
  adb shell am start -a android.intent.action.VIEW -d "'brulion://view?name=settings&section=automation'" >/dev/null
  wait_for 15 au_ui_has 'Utwórz klucz' || true
  check "Utwórz klucz makes the key" ui_tap 'Utwórz klucz'
  key=""
  for _ in 1 2 3 4 5; do
    key=$(automation_key)
    [[ -n $key ]] && break
    sleep 1
  done
  check "the key file holds a key" test -n "$key"
  app_shot au-4-key

  # 4. A write with the key as a broadcast, the app's process killed (not force-stopped: a stopped
  # package gets no broadcasts until it is opened again, docs/ANDROID.md): only ":automation" runs Qt.
  adb shell input keyevent 3
  sleep 2
  automation_kill_app() { adb shell am kill "$PKG" && sleep 2 && not_running; } # Android may need a second try
  check "the app's process is gone (am kill)" wait_for 30 automation_kill_app
  adb logcat -c
  adb shell am broadcast -n "$AUTOMATION_RECEIVER" -a "$RUN_ACTION" \
    -d "'brulion://append?page=$today&text=Z%20Taskera%20%C4%85%C4%99'" --es key "$key" >/dev/null
  check "the background write lands in the notebook" wait_for 40 vault_grep "$today_journal" '^- Z Taskera ąę$'
  check "… answered with the result broadcast" wait_for 10 result_logged 'ok=true'
  check "… without Qt in the app's own process" qt_not_in_main
  adb logcat -d >"$OUT/automation-logcat-1.txt"
  check "… by the :automation process" grep -q "$PKG:automation" "$OUT/automation-logcat-1.txt"

  # 5. A task with a reminder through the activity (Tasker's "Activity" target): no window.
  adb logcat -c
  adb shell am start -n "$AUTOMATION_ACTIVITY" -a "$RUN_ACTION" --es action task \
    --es text "'Zadzwonic do mamy'" --es remind "'jutro o 18'" --es key "$key" >/dev/null
  check "the task with its reminder is written" wait_for 40 vault_grep "$today_journal" '^- \[ \] Zadzwonic do mamy ⏰ [0-9-]+ 18:00$'
  check "… a provisional reminder armed" wait_for 10 automation_prefs_has "shared_prefs/$PKG.android.reminders.xml" '&quot;provisional&quot;:true'
  check "… without the app's window (Qt not loaded in its process)" qt_not_in_main
  adb logcat -d >"$OUT/automation-logcat-2.txt"

  # 6. Refusals of the broadcast: a wrong key, no key — nothing written.
  before=$(vault_cat "$today_journal")
  adb logcat -c
  adb shell am broadcast -n "$AUTOMATION_RECEIVER" -a "$RUN_ACTION" \
    -d "'brulion://append?text=Obcy'" --es key wrongkeywrongkeywrongkeywrongkey >/dev/null
  check "a wrong key is refused" wait_for 40 result_logged 'ok=false error=wrong_key'
  adb shell am broadcast -n "$AUTOMATION_RECEIVER" -a "$RUN_ACTION" -d "'brulion://append?text=Obcy'" >/dev/null
  check "a request without the key is refused" wait_for 10 result_logged 'ok=false error=key_required'
  check "… nothing written" bash -c "[[ \"\$1\" == \"\$2\" ]]" _ "$before" "$(vault_cat "$today_journal")"

  # 7. The Quick Settings tiles and the launcher's shortcuts.
  if adb shell cmd statusbar add-tile "$PKG/$PKG.android.QuickNoteTileService" >/dev/null 2>&1; then
    adb shell cmd statusbar click-tile "$PKG/$PKG.android.QuickNoteTileService" >/dev/null 2>&1 || true
    check "the Quick note tile opens quick add's window" wait_for 15 au_ui_has 'Dodaj|Add|ADD'
    app_shot au-5-tile
    adb shell input keyevent 4
    sleep 1
  else
    echo "    (no cmd statusbar add-tile on this image)"
  fi
  start_app '--locale pl --route journals'
  adb shell dumpsys shortcut >"$OUT/automation-shortcuts.txt" 2>/dev/null || true
  check "the launcher's shortcuts are published" grep -q 'quick-note' "$OUT/automation-shortcuts.txt"

  adb logcat -d >"$OUT/automation-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/automation-logcat.txt' '$OUT/automation-logcat-1.txt' '$OUT/automation-logcat-2.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/automation-logcat.txt'"
  info "Result"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the home-screen widgets (--widgets) ---------------------------------------------------------

QUICK_ADD=$PKG/$PKG.android.QuickAddActivity
WIDGET_RECEIVER=$PKG/$PKG.android.WidgetReceiver
WIDGET_PREFS=shared_prefs/$PKG.android.widgets.xml
prefs_grep() { adb shell run-as "$PKG" cat "$1" 2>/dev/null | grep -q -- "$2"; } # <file> <text>
# Qt's library is not loaded in the app's process (quick add and the widgets run without it).
qt_not_loaded() {
  local pid
  pid=$(adb shell pidof "$PKG" | tr -d '\r')
  [[ -n $pid ]] && [[ $(adb shell "grep -c libbrulion /proc/$pid/maps" | tr -d '\r') == 0 ]]
}
home() { adb shell input keyevent 3 && sleep 1 && adb shell input keyevent 3 && sleep 2; }
# The home screen's page with the item named so (the launcher puts each new widget where it fits).
show_page() { # <ERE>
  local _
  home
  for _ in 1 2 3 4; do
    ui_has "$1" && return 0
    adb shell input swipe $((SCREEN_W * 85 / 100)) $((SCREEN_H / 2)) $((SCREEN_W * 15 / 100)) $((SCREEN_H / 2)) 300
    sleep 2
  done
  ui_has "$1"
}
# A widget placed from the launcher's picker: long press on the home screen, "Widgets", Brulion's
# entry, a tap on the widget's preview (named "<label> widget, …") and its "Add".
place_widget() { # <label ERE>
  local y found=0
  # An empty spot of the home screen (a long press on a widget would pick the widget up).
  for y in 52 66 47 74 58; do
    home
    adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * y / 100)) $((SCREEN_W / 2)) $((SCREEN_H * y / 100)) 1300
    sleep 2
    if ui_has 'Widgets|Widżety'; then
      found=1
      break
    fi
    adb shell input keyevent 4
  done
  ((found)) || return 1
  ui_tap 'Widgets|Widżety' || return 1
  ui_tap 'Brulion' || return 1
  # The previews of a tall widget may start below the fold: the picker's list scrolled up.
  for y in 1 2 3; do
    ui_has "($1) widget.*" && break
    adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 75 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 40 / 100)) 400
    sleep 2
  done
  ui_tap "($1) widget.*" || return 1
  ui_tap "(Add|Dodaj) ($1) widget" first 4 || return 1
  home
}
# The launcher's resize frame of the widget named so moved by its bottom handle by <dy> px.
resize_widget() { # <ERE of a text in the widget> <dy>
  local xy handle
  xy=$(ui_find_all "$1" | head -n 1)
  [[ -n $xy ]] || return 1
  adb shell input swipe "$xy" "$xy" 1500
  sleep 2
  ui_dump
  handle=$(sed 's/<node /\n<node /g' "$OUT/ui.xml" | grep 'widget_resize_bottom_handle' |
    sed -nE 's/.*bounds="\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]".*/\1 \2 \3 \4/p' | awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2) }')
  [[ -n $handle ]] || return 1
  adb shell input swipe "$handle" "${handle% *}" $((${handle#* } + $2)) 1500
  sleep 2
  adb shell input keyevent 4
  sleep 3
}
refresh_widgets() { adb shell am broadcast -a "$PKG.android.action.WIDGETS_MIDNIGHT" -n "$WIDGET_RECEIVER" >/dev/null; sleep 3; }
quick_add() { # <text> [chips to tap…]: QuickAddActivity with the text, the chips, "Add"
  # (or "Dodaj": the dialog speaks the phone's language until the app published a snapshot)
  local chip
  adb shell am start -n "$QUICK_ADD" --es android.intent.extra.TEXT "'$1'" >/dev/null
  wait_for 15 ui_has 'Dodaj|Add|ADD' || return 1
  shift
  for chip in "$@"; do
    if [[ $chip == OK ]]; then ui_tap 'OK' || return 1; else ui_tap "$chip" || return 1; fi
  done
  ui_tap 'Dodaj|Add|ADD'
}

if ((WIDGETS)); then
  info "Widgets: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb root >/dev/null 2>&1 || true
  sleep 3
  timeout 120 "$SDK/platform-tools/adb" -s "$SERIAL" wait-for-device || die "adb did not reach the emulator after adb root"
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  adb shell am start -n "$QUICK_ADD" >/dev/null 2>&1 ||
    die "cannot start the (not exported) QuickAddActivity: a google_apis image with adb root is needed"
  adb shell am force-stop "$PKG"
  today=$(adb shell date +%Y-%m-%d | tr -d '\r')
  tomorrow=$(adb shell date -d @$(($(adb shell date +%s | tr -d '\r') + 86400)) +%Y-%m-%d | tr -d '\r')
  journal="journals/$today.md"

  # 1. The app publishes the snapshot (the sample notebook) when it leaves the front.
  start_app '--demo --locale pl --route journals'
  check "the app is running" running
  home
  check "the snapshot of the notebook is stored" wait_for 15 prefs_grep "$WIDGET_PREFS" 'Przykładowy brulion'
  check "the app says so" log_has 'Snapshot published'

  # 2. The three widgets from the launcher's picker.
  check "the tasks widget is placed" place_widget 'Tasks — My day|Zadania — Mój dzień'
  check "the calendar widget is placed" place_widget 'Calendar|Kalendarz'
  check "the notes widget is placed" place_widget 'Notes|Notatki'
  adb shell dumpsys appwidget >"$OUT/dumpsys-appwidget.txt"
  check "the system binds the three providers" bash -c \
    "grep -q TasksWidget '$OUT/dumpsys-appwidget.txt' && grep -q CalendarWidget '$OUT/dumpsys-appwidget.txt' && grep -q NotesWidget '$OUT/dumpsys-appwidget.txt'"
  check "the tasks widget shows the day in the app's language" show_page 'Mój dzień'
  app_shot wg-1-tasks-light

  # 3. Quick add with the app killed: written at once, Qt never starts.
  adb shell am force-stop "$PKG"
  adb logcat -c
  check "quick add: a task for tomorrow (Jutro)" quick_add 'Kupić żółty ser' 'Jutro'
  check "it says it was added" wait_for 10 ui_has 'Dodano do dzisiejszego dziennika.*'
  app_shot wg-2-quick-add
  check "the line is in today's journal" vault_grep "$journal" "^- \[ \] Kupić żółty ser 📅 $tomorrow\$"
  check "Qt was not loaded for it" qt_not_loaded
  check "quick add: a task for today (Dziś)" quick_add 'Odebrać paczkę' 'Dziś'
  check "quick add: a time (Godzina… 09:00) tomorrow with Alarm" quick_add 'Pobudka na pociąg' 'Godzina…' OK 'Jutro' 'Alarm'
  check "the alarm line is in today's journal" vault_grep "$journal" "^- \[ \] Pobudka na pociąg ⏰! $tomorrow 09:00\$"
  check "a provisional native reminder is armed for it" prefs_grep "shared_prefs/$PKG.android.reminders.xml" '&quot;provisional&quot;:true'
  adb shell input keyevent 4
  adb shell input keyevent 4
  check "the tasks widget shows today's new task at once" show_page 'Odebrać paczkę'
  app_shot wg-3-tasks-added

  # 3b. A notebook folder that is gone (moved, deleted, not mounted) is never made again: the
  # entry waits for the app instead.
  adb shell am force-stop "$PKG"
  adb shell run-as "$PKG" mv "\"$VAULT\"" "\"$VAULT-moved\""
  check "quick add with the notebook's folder gone" quick_add 'Zadanie bez folderu' 'Bez terminu'
  check "it waits for the app" wait_for 10 ui_has 'Zapisze się w dzienniku po otwarciu Brulionu.*'
  check "the notebook's folder is not made again" vault_lacks ''
  adb shell input keyevent 4
  adb shell input keyevent 4
  adb shell run-as "$PKG" mv "\"$VAULT-moved\"" "\"$VAULT\""

  # 4. Without a snapshot the entry waits for the app, which writes it at its start.
  adb shell am force-stop "$PKG"
  adb shell run-as "$PKG" rm -f "$WIDGET_PREFS"
  check "quick add without a snapshot" quick_add 'Zadanie z kolejki'
  check "it waits for the app (in the phone's language: no snapshot names the app's)" wait_for 10 ui_has \
    'It will be written to the journal when Brulion opens.*'
  adb shell input keyevent 4
  adb shell input keyevent 4
  start_app '--demo --locale pl --route journals'
  check "the app wrote the queued entry" wait_for 20 vault_grep "$journal" '^- \[ \] Zadanie z kolejki 📅 '
  check "… and the one queued while the folder was gone" vault_grep "$journal" '^- \[ \] Zadanie bez folderu$'
  check "the app's own reminder replaced the provisional one" bash -c \
    "! '$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG cat shared_prefs/$PKG.android.reminders.xml | grep -q '&quot;provisional&quot;:true'"

  # 4b. The app alive in the background: quick add writes itself; back in front the app reads the
  # notebook and hands its reminders over again, the provisional one gives way.
  home
  adb logcat -c
  check "quick add with the app in the background" quick_add 'Wizyta u dentysty' 'Godzina…' OK 'Jutro'
  check "… written at once" wait_for 10 vault_grep "$journal" "^- \[ \] Wizyta u dentysty ⏰ $tomorrow 09:00\$"
  adb shell input keyevent 4
  adb shell input keyevent 4
  adb shell am start -n "$ACTIVITY" >/dev/null
  check "back in front the app hands its reminders over again" wait_for 20 log_has 'handing the reminders over again'
  check "… and no provisional reminder is left" wait_for 10 bash -c \
    "! '$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG cat shared_prefs/$PKG.android.reminders.xml | grep -q '&quot;provisional&quot;:true'"

  # 5. A tap on a task of the widget opens its note (a cold start).
  adb shell am force-stop "$PKG"
  refresh_widgets
  show_page 'Odebrać paczkę' >/dev/null || true
  adb logcat -c
  check "a tap on the widget's task" ui_tap 'Odebrać paczkę' first 20
  check "Brulion opens" wait_for 20 bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL shell dumpsys activity activities | grep -E 'topResumedActivity|mResumedActivity' | grep -q BrulionActivity"
  app_shot wg-4-tap-opens-note

  # 6. The calendar: the month grid and its buttons; then the widgets in the dark, bigger and smaller.
  # (Opened by the tap the app ran in the phone's language: back to Polish, which the widgets follow.)
  start_app '--demo --locale pl --route journals'
  home
  wait_for 15 log_has 'Snapshot published' || true
  check "the calendar widget shows its month" show_page 'Następny miesiąc'
  app_shot wg-5-calendar-light
  months=(Styczeń Luty Marzec Kwiecień Maj Czerwiec Lipiec Sierpień Wrzesień Październik Listopad Grudzień)
  this_month=$(adb shell date +%-m | tr -d '\r')
  this_year=$(adb shell date +%Y | tr -d '\r')
  check "the month's title" ui_has "${months[this_month - 1]} $this_year"
  check "› shows the next month" ui_tap 'Następny miesiąc'
  if ((this_month == 12)); then next_title="Styczeń $((this_year + 1))"; else next_title="${months[this_month]} $this_year"; fi
  check "… $next_title" wait_for 10 ui_has "$next_title"
  app_shot wg-6-calendar-next-month
  check "‹ goes back" ui_tap 'Poprzedni miesiąc'
  check "the notes widget shows the notebook" show_page 'Szybka notatka'
  app_shot wg-7-notes-light
  adb shell cmd uimode night yes >/dev/null
  sleep 2
  refresh_widgets
  show_page 'Mój dzień' >/dev/null || true
  app_shot wg-8-tasks-dark
  resize_widget 'Mój dzień' $((SCREEN_H * 18 / 100)) || true
  check "… tomorrow's tasks in the taller tasks widget" wait_for 10 ui_has 'JUTRO · [0-9]+'
  app_shot wg-9-tasks-tall-dark
  show_page 'Następny miesiąc' >/dev/null || true
  app_shot wg-10-calendar-dark
  resize_widget 'Następny miesiąc' $((-SCREEN_H * 30 / 100)) || true
  check "the calendar widget made lower shows the agenda only" wait_for 10 ui_has 'Kalendarz'
  app_shot wg-11-calendar-low-dark
  show_page 'Szybka notatka' >/dev/null || true
  app_shot wg-12-notes-dark
  adb shell cmd uimode night no >/dev/null
  refresh_widgets
  show_page 'Kalendarz' >/dev/null || true
  app_shot wg-13-calendar-low-light
  show_page 'Mój dzień' >/dev/null || true
  app_shot wg-14-tasks-tall-light

  adb logcat -d >"$OUT/widgets-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/widgets-logcat.txt'"
  info "Result"
  echo "    the journal of $today:"
  vault_cat "$journal" | tail -n 5 | sed 's/^/      /'
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- text on a drawing with the on-screen keyboard (--drawing) ------------------------------------

if ((DRAWING)); then
  info "Text on a drawing: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  DR_VAULT=files/Rysunki
  today=$(adb shell date +%F | tr -d '\r')
  printf -- '- Szkic z wykładu\n  ![[Rysunek.svg]]\n' >"$OUT/journal.md"
  adb push "$OUT/journal.md" /data/local/tmp/brulion-journal.md >/dev/null
  adb push tests/data/drawing/auto_theme.svg /data/local/tmp/brulion-drawing.svg >/dev/null
  adb shell run-as "$PKG" mkdir -p "$DR_VAULT/journals" "$DR_VAULT/assets"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-journal.md "$DR_VAULT/journals/$today.md"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-drawing.svg "$DR_VAULT/assets/Rysunek.svg"
  # The texts of the drawing's text elements (its embedded scene), one a line, in lower case.
  dr_texts() {
    adb shell run-as "$PKG" base64 "$DR_VAULT/assets/Rysunek.svg" 2>/dev/null | tr -d '\r\n' | base64 -d >"$OUT/drawing.svg" || true
    node -e '
      const svg = require("fs").readFileSync(process.argv[1], "latin1");
      const m = /<!-- payload-start -->\s*([^<]*?)\s*<!-- payload-end -->/.exec(svg);
      if (!m) process.exit(0);
      const w = JSON.parse(Buffer.from(m[1], "base64").toString("latin1"));
      const bytes = Buffer.from(w.encoded, "latin1");
      const scene = JSON.parse((w.compressed ? require("zlib").inflateSync(bytes) : bytes).toString("utf8"));
      for (const e of scene.elements) if (e.type === "text") console.log(e.text.toLowerCase());' "$OUT/drawing.svg"
  }
  dr_has() { dr_texts | grep -qxF -- "$1"; } # <the whole text, lower case>
  dr_paper() { adb shell input tap $((SCREEN_W / 2)) $((SCREEN_H * $1 / 100)); } # <% of the height>
  editor_open() { ui_has 'Gotowe' && [[ $(ui_find_all 'Gotowe' | wc -l) -ge 2 ]]; } # (its ✓ and the bar's)
  start_app "--vault /data/user/0/$PKG/$DR_VAULT --locale pl --route journals"
  check "the app is running" running
  app_shot dr-1-journal
  check "a tap on the drawing's embed opens the drawing editor" ui_tap 'Rysunek(\.svg)?' first 4
  check "… its bar has Tekst on screen" wait_for 15 ui_has 'Tekst(, T)?'
  check "… and Więcej and Gotowe" ui_has 'Więcej'
  app_shot dr-2-editor
  ui_tap 'Tekst(, T)?' first 1
  dr_paper 45
  check "a tap on the paper with Tekst opens the text's editor and the keyboard" wait_for 10 ime_shown
  sleep 1
  type_on_keyboard 'Draw the'
  # A pause longer than the save timer (1.2 s) mid-text: the editor and the keyboard stay.
  sleep 3
  check "… the editor stays open while the user pauses" editor_open
  check "… and so does the keyboard" ime_shown
  type_on_keyboard ' plan'
  sleep 1
  app_shot dr-3-typing
  check "its ✓ writes the text" ui_tap 'Gotowe' first 0
  # At once a second text (the save timer runs: the first one was just written), high on the paper
  # (the keyboard is still going: Android shrinks the window under it).
  dr_paper 30
  sleep 3
  check "a second text started at once stays open" editor_open
  check "… with the keyboard" ime_shown
  type_on_keyboard 'Second note'
  ui_tap 'Gotowe' first 1
  check "the keyboard goes once the text is written" wait_for 8 ime_hidden
  check "the drawing's file holds the first text" wait_for 10 dr_has 'draw the plan'
  check "… and the second" dr_has 'second note'
  app_shot dr-4-written
  echo "    the drawing's texts:"
  dr_texts | sed 's/^/      /'

  adb logcat -d >"$OUT/drawing-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/drawing-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/drawing-logcat.txt'"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- PDFs: the thumbnail, the viewer, its search, open elsewhere, a drawing on a page (--pdf) -------

if ((PDF)); then
  info "PDFs: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  PD_VAULT=files/Wyklady
  today=$(adb shell date +%F | tr -d '\r')
  printf -- '- Wykład ![[wyklad.pdf]]\n- Sejf ![[zaszyfrowany.pdf]]\n' >"$OUT/journal.md"
  adb push "$OUT/journal.md" /data/local/tmp/brulion-journal.md >/dev/null
  adb push tests/data/pdf/wyklad.pdf /data/local/tmp/brulion-wyklad.pdf >/dev/null
  adb push tests/data/pdf/zaszyfrowany.pdf /data/local/tmp/brulion-sejf.pdf >/dev/null
  adb shell run-as "$PKG" mkdir -p "$PD_VAULT/journals" "$PD_VAULT/assets"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-journal.md "$PD_VAULT/journals/$today.md"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-wyklad.pdf "$PD_VAULT/assets/wyklad.pdf"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-sejf.pdf "$PD_VAULT/assets/zaszyfrowany.pdf"
  # The pinch: two fingers injected as the shell user (scripts/android-stylus/BrulionPen.java).
  platform_jar=$(find "$SDK/platforms" -maxdepth 2 -name android.jar | sort -V | tail -n 1)
  d8=$(find "$SDK/build-tools" -maxdepth 2 -name d8 | sort -V | tail -n 1)
  [[ -n $platform_jar && -n $d8 ]] || die "--pdf needs an SDK platform (android.jar) and build-tools (d8)"
  pen_build=$(mktemp -d)
  javac --release 17 -nowarn -cp "$platform_jar" -d "$pen_build" scripts/android-stylus/BrulionPen.java
  bash "$d8" --min-api 30 --lib "$platform_jar" --output "$pen_build" "$pen_build/BrulionPen.class"
  adb push "$pen_build/classes.dex" /data/local/tmp/brulion-pen.dex >/dev/null
  pinch() { adb shell CLASSPATH=/data/local/tmp/brulion-pen.dex app_process / BrulionPen pinch "$@" | tr -d '\r'; }
  zoom() { ui_find_all 'Powiększenie [0-9]+ %' >/dev/null; sed 's/<node /\n<node /g' "$OUT/ui.xml" |
    sed -nE 's/.*content-desc="Powiększenie ([0-9]+) %".*/\1/p' | head -n 1; }
  journal_text() { adb shell run-as "$PKG" cat "$PD_VAULT/journals/$today.md" | tr -d '\r'; }

  start_app "--vault /data/user/0/$PKG/$PD_VAULT --locale pl --route journals"
  check "the app is running" running
  check "the PDF's thumbnail is drawn (its page count known)" wait_for 30 ui_has 'PDF wyklad\.pdf, strona 1 z 3'
  app_shot pdf-1-journal
  # The locked PDF's tile is under the first one: scrolled into view (a screenshot), then back. Its
  # accessible name says why it shows no page.
  adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 75 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 35 / 100)) 500
  check "the locked PDF's tile names the password" wait_for 10 ui_has 'PDF zaszyfrowany\.pdf: PDF chroniony hasłem'
  app_shot pdf-1-locked
  adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 35 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 75 / 100)) 500
  check "… the first tile back in view" wait_for 10 ui_has 'PDF wyklad\.pdf, strona 1 z 3'
  check "a tap on the thumbnail opens the PDF viewer" ui_tap 'PDF wyklad\.pdf, strona 1 z 3' first 4
  check "… on page 1 of 3" wait_for 15 ui_has 'Strona 1 z 3'
  app_shot pdf-2-viewer
  adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 80 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 25 / 100)) 400
  check "a swipe up reaches page 2" wait_for 10 ui_has 'Strona [23] z 3'
  before=$(zoom)
  echo "    zoom before the pinch: ${before:-?} %"
  pinch $((SCREEN_W / 2)) $((SCREEN_H / 2)) $((SCREEN_W / 6)) $((SCREEN_W * 2 / 3)) 500 >/dev/null
  sleep 2
  after=$(zoom)
  echo "    zoom after the pinch: ${after:-?} %"
  check "a pinch zooms in" bash -c "[[ -n '$before' && -n '$after' ]] && ((${after:-0} > ${before:-0} * 12 / 10))"
  app_shot pdf-3-pinched
  if ((android_api >= 35)); then
    check "Android $android_api: the search button is there" ui_tap 'Szukaj w PDF-ie(, Ctrl\+F)?' first 2
    adb shell input text gesla
    check "… 'gesla' finds 'gęślą' once" wait_for 10 ui_has '1 z 1'
    app_shot pdf-4-search
    adb shell input keyevent KEYCODE_BACK # (closes the search while it has the keyboard)
    sleep 2
  else
    check "Android $android_api: no search (PdfRenderer has no text before 15)" ui_lacks 'Szukaj w PDF-ie(, Ctrl\+F)?'
  fi
  # Memory after zooming to 400 % and scrolling through every page.
  for _ in 1 2 3 4 5 6; do pinch $((SCREEN_W / 2)) $((SCREEN_H / 2)) $((SCREEN_W / 8)) $((SCREEN_W * 3 / 4)) 300 >/dev/null; done
  for _ in 1 2 3 4 5 6 7 8; do
    adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 75 / 100)) $((SCREEN_W / 2)) $((SCREEN_H * 25 / 100)) 300
  done
  sleep 3
  adb shell dumpsys meminfo "$PKG" >"$OUT/pdf-meminfo.txt"
  pss=$(sed -nE 's/^ *TOTAL PSS: *([0-9]+).*/\1/p; s/^ *TOTAL *([0-9]+) .*/\1/p' "$OUT/pdf-meminfo.txt" | head -n 1)
  echo "    memory at $(zoom) % after scrolling every page: TOTAL PSS ${pss:-?} KB (budget 350 MB)"
  check "memory stays under 350 MB" bash -c "((${pss:-999999} < 350 * 1024))"
  app_shot pdf-5-zoomed
  # "Open in another app": ACTION_VIEW of the FileProvider's content:// URI, or — no PDF app in
  # the image — the app's message.
  adb logcat -c
  check "the viewer's ⋯ opens its menu" ui_tap 'Więcej' last 2
  check "… with 'Otwórz w innej aplikacji'" ui_tap 'Otwórz w innej aplikacji' first 3
  adb logcat -d >"$OUT/pdf-open-logcat.txt"
  if grep -qE "act=android.intent.action.VIEW.*dat=content://$PKG.qtprovider/" "$OUT/pdf-open-logcat.txt"; then
    check "the PDF went to another app through the FileProvider" true
    adb shell input keyevent KEYCODE_BACK
    sleep 2
    adb shell am start -n "$ACTIVITY" >/dev/null
    sleep 3
  else
    check "no PDF app in this image: the app says so" wait_for 5 ui_has '.*Na tym urządzeniu nie ma aplikacji do otwierania PDF-ów.*'
  fi
  # "Draw on this page": the drawing editor; the drawing embedded after the PDF's line.
  check "the viewer's ⋯ again" ui_tap 'Więcej' last 2
  check "… 'Rysuj na tej stronie'" ui_tap 'Rysuj na tej stronie' first 6
  check "the drawing editor opens" wait_for 20 ui_has 'Gotowe'
  app_shot pdf-6-drawing
  drawing=$(adb shell run-as "$PKG" ls "$PD_VAULT/assets" | tr -d '\r' | grep -E '^wyklad s\. [0-9]+\.svg$' | head -n 1)
  echo "    the drawing: ${drawing:-none}"
  check "its file is in assets/" bash -c "[[ -n '$drawing' ]]"
  line2=$(journal_text | sed -n 2p)
  check "the journal embeds it right after the PDF's line" bash -c "[[ \"$line2\" == *\"${drawing:-?}\"* ]]"
  journal_text | sed 's/^/      /'
  adb shell input keyevent KEYCODE_BACK
  check "Back returns to the viewer" wait_for 10 ui_has 'Strona [0-9]+ z 3'
  adb shell input keyevent KEYCODE_BACK
  check "Back again returns to the journal" wait_for 10 ui_has 'PDF wyklad\.pdf, strona 1 z 3'
  app_shot pdf-7-journal

  adb logcat -d >"$OUT/pdf-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/pdf-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/pdf-logcat.txt'"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- a stylus's pressure in the drawing editor (--stylus) -----------------------------------------

if ((STYLUS)); then
  info "Stylus pressure: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  command -v node >/dev/null || die "--stylus reads the drawing with Node.js (not found)"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  # The injector: compiled against the newest platform's android.jar, dexed with the newest d8.
  platform_jar=$(find "$SDK/platforms" -maxdepth 2 -name android.jar | sort -V | tail -n 1)
  d8=$(find "$SDK/build-tools" -maxdepth 2 -name d8 | sort -V | tail -n 1)
  [[ -n $platform_jar && -n $d8 ]] || die "--stylus needs an SDK platform (android.jar) and build-tools (d8)"
  pen_build=$(mktemp -d) # (not in $OUT: the next run empties that of files only)
  javac --release 17 -nowarn -cp "$platform_jar" -d "$pen_build" scripts/android-stylus/BrulionPen.java
  bash "$d8" --min-api 30 --lib "$platform_jar" --output "$pen_build" "$pen_build/BrulionPen.class" # (#!/bin/bash: not on NixOS)
  adb push "$pen_build/classes.dex" /data/local/tmp/brulion-pen.dex >/dev/null
  pen() { adb shell CLASSPATH=/data/local/tmp/brulion-pen.dex app_process / BrulionPen stroke "$@" | tr -d '\r'; }

  ST_VAULT=files/Rysik
  ST_FILE=Rysunki/Nacisk-rysika.svg
  : >"$OUT/empty.svg"
  adb push "$OUT/empty.svg" /data/local/tmp/brulion-empty.svg >/dev/null
  adb shell run-as "$PKG" mkdir -p "$ST_VAULT/Rysunki"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-empty.svg "$ST_VAULT/$ST_FILE" # 0 bytes: a new drawing
  # The drawing's freehand lines as saved: "<simulatePressure> <points> <pressures> <first> <last>
  # <min> <max>" a line.
  st_lines() {
    adb shell run-as "$PKG" base64 "$ST_VAULT/$ST_FILE" 2>/dev/null | tr -d '\r\n' | base64 -d >"$OUT/drawing.svg" || true
    node -e '
      const svg = require("fs").readFileSync(process.argv[1], "latin1");
      const m = /<!-- payload-start -->\s*([^<]*?)\s*<!-- payload-end -->/.exec(svg);
      if (!m) process.exit(0);
      const w = JSON.parse(Buffer.from(m[1], "base64").toString("latin1"));
      const bytes = Buffer.from(w.encoded, "latin1");
      const scene = JSON.parse((w.compressed ? require("zlib").inflateSync(bytes) : bytes).toString("utf8"));
      for (const e of scene.elements) {
        if (e.type !== "freedraw" || e.isDeleted) continue;
        const p = e.pressures || [];
        const n = (v) => (p.length ? v : "-");
        console.log([e.simulatePressure, e.points.length, p.length, n(p[0]), n(p[p.length - 1]),
          n(Math.min(...p)), n(Math.max(...p))].join(" "));
      }' "$OUT/drawing.svg"
  }
  st_count() { [[ $(st_lines | wc -l) -eq $1 ]]; }
  st_line() { st_lines | sed -n "$1p"; } # <1-based>
  # Line 1: real pressures, one per point, from at most 0.15 (the first) to at least 0.85 (the last).
  st_pressured() {
    local l
    l=$(st_line 1)
    read -r sim points pressures first last lo hi <<<"$l"
    echo "    line 1: simulatePressure $sim, $points points, $pressures pressures, $first → $last ($lo … $hi)"
    [[ $sim == false && $points == "$pressures" ]] &&
      awk -v a="$first" -v b="$last" -v lo="$lo" 'BEGIN { exit !(a <= 0.15 && b >= 0.85 && lo > 0) }'
  }
  st_simulated() { [[ $(st_line "$1" | cut -d' ' -f1) == true ]]; } # <1-based>

  route=$(json_arg "{\"view\":\"drawing\",\"path\":\"$ST_FILE\"}")
  start_app "--vault /data/user/0/$PKG/$ST_VAULT --locale pl --route $route"
  check "the app is running" running
  check "the drawing editor is open" wait_for 20 ui_has 'Gotowe'
  app_shot st-1-editor
  xa=$((SCREEN_W / 4))
  xb=$((SCREEN_W * 3 / 4))
  xm=$((SCREEN_W / 2))
  y_at() { echo $((SCREEN_H * $1 / 100)); } # <% of the height>

  # 1. The stylus with pressure 0.1 → 0.9.
  pen "$xa" "$(y_at 35)" "$xb" "$(y_at 35)" 40 0.1 0.9 stylus >/dev/null
  check "a stylus line is saved with its pressures (0.1 → 0.9)" wait_for 15 st_count 1
  check "… one per point, the first ≤ 0.15, the last ≥ 0.85, none 0, simulatePressure false" st_pressured
  app_shot st-2-pressure
  # 2. adb's own stylus: one pressure (1.0) is no pressure.
  adb shell input stylus swipe "$xa" "$(y_at 50)" "$xb" "$(y_at 50)" 600
  check "adb's stylus line (pressure always 1.0) is saved too" wait_for 15 st_count 2
  check "… as a line without pressure (simulatePressure true)" st_simulated 2
  # 3. The eraser end across line 1.
  pen "$xm" "$(y_at 31)" "$xm" "$(y_at 39)" 16 0.5 0.5 eraser >/dev/null
  check "the eraser end erases line 1" wait_for 15 st_count 1
  check "… line 2 is left" st_simulated 1
  app_shot st-3-erased
  # 4. The barrel button (BUTTON_STYLUS_PRIMARY; Qt for Android: ExtraButton3) across line 2.
  pen "$xm" "$(y_at 46)" "$xm" "$(y_at 54)" 16 0.5 0.5 stylus 32 >/dev/null
  check "the barrel button erases line 2" wait_for 15 st_count 0
  # 5. A stylus was seen: a finger moves the paper.
  pen "$xa" "$(y_at 65)" "$xb" "$(y_at 65)" 30 1 1 finger >/dev/null
  sleep 4
  check "after the stylus a finger moves the paper (no new line)" st_count 0
  app_shot st-4-finger
  echo "    the drawing's freehand lines (simulatePressure points pressures first last min max):"
  st_lines | sed 's/^/      /'

  adb logcat -d >"$OUT/stylus-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/stylus-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/stylus-logcat.txt'"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- "Done" in the app's own reminders (--done) ---------------------------------------------------

if ((DONE)); then
  info "Done from a notification: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  # Two tasks with reminders (the phone's wall clock): 2 and 4 minutes ahead, whole minutes.
  zone=$(adb shell getprop persist.sys.timezone | tr -d '\r')
  now=$(adb shell date +%s | tr -d '\r')
  at() { TZ=${zone:-UTC} date -d "@$((now + $1 * 60))" '+%Y-%m-%d %H:%M'; } # <minutes ahead>
  today=$(TZ=${zone:-UTC} date -d "@$now" +%Y-%m-%d)
  first=$(at 2)
  second=$(at 4)
  DN_VAULT=files/Zadania
  dn_journal="$DN_VAULT/journals/$today.md"
  printf -- '- [ ] Podlać kwiaty ⏰ %s\n- [ ] Zadzwonić do Łucji ⏰ %s\n- Koniec dnia\n' "$first" "$second" >"$OUT/journal.md"
  adb push "$OUT/journal.md" /data/local/tmp/brulion-journal.md >/dev/null
  adb shell run-as "$PKG" mkdir -p "$DN_VAULT/journals"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-journal.md "$dn_journal"
  dn_cat() { adb shell run-as "$PKG" cat "$dn_journal" 2>/dev/null | tr -d '\r'; }
  dn_line() { dn_cat | grep -qxF -- "$1"; } # <the whole line>
  notified() { adb shell dumpsys notification --noredact | grep -q "$1"; } # <title>
  shade_done() { # "Done" in the notification <title> (the only one in the shade)
    adb shell cmd statusbar expand-notifications >/dev/null 2>&1 || true
    sleep 2
    app_shot "dn-shade-$2"
    ui_tap 'Zrobione|ZROBIONE|Done|DONE'
    local ok=$?
    adb shell cmd statusbar collapse >/dev/null 2>&1 || true
    return "$ok"
  }
  echo "    reminders at $first and $second ($zone)"
  start_app "--vault /data/user/0/$PKG/$DN_VAULT --locale pl --route journals"
  check "the app is running" running
  app_shot dn-1-journal
  check "the first reminder is armed natively" bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG cat shared_prefs/$PKG.android.reminders.xml | grep -q 'Podlać kwiaty'"
  # 1. The app on screen: written at once.
  check "the first reminder fires" wait_for 150 notified 'Podlać kwiaty'
  check "'Zrobione' tapped with the app on screen" shade_done 'Podlać kwiaty' first
  check "the task is done in the note at once (✅ the day of the tap)" wait_for 15 dn_line \
    "- [x] Podlać kwiaty ⏰ $first ✅ $today"
  check "… its notification is gone" wait_for 6 bash -c "! '$SDK/platform-tools/adb' -s $SERIAL shell dumpsys notification --noredact | grep -q 'Podlać kwiaty'"
  sleep 3
  app_shot dn-2-done-at-once
  # 2. The app's process gone: queued, written at the next start.
  adb shell input keyevent 3
  sleep 2
  adb shell am kill "$PKG"
  check "the app's process is gone (am kill)" wait_for 6 not_running
  check "the second reminder fires with the app closed" wait_for 200 notified 'Zadzwonić do Łucji'
  check "'Zrobione' tapped with the app closed" shade_done 'Zadzwonić do Łucji' second
  check "… the note is not changed yet" dn_line "- [ ] Zadzwonić do Łucji ⏰ $second"
  check "… the tap waits in the queue" bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG cat shared_prefs/$PKG.android.done.xml | grep -q 'Zadzwonić do Łucji'"
  start_app "--vault /data/user/0/$PKG/$DN_VAULT --locale pl --route journals"
  check "the next start writes it (✅ the day of the tap)" wait_for 20 dn_line \
    "- [x] Zadzwonić do Łucji ⏰ $second ✅ $today"
  check "… the rest of the note untouched" dn_line "- Koniec dnia"
  app_shot dn-3-done-at-start

  adb logcat -d >"$OUT/done-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/done-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/done-logcat.txt'"
  info "Result"
  echo "    the journal:"
  dn_cat | sed 's/^/      /'
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the background check of the notes (--background) --------------------------------------------

if ((BACKGROUND)); then
  info "Background check: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  zone=$(adb shell getprop persist.sys.timezone | tr -d '\r')
  now=$(adb shell date +%s | tr -d '\r')
  at() { TZ=${zone:-UTC} date -d "@$((now + $1 * 60))" '+%Y-%m-%d %H:%M'; } # <minutes ahead>
  today=$(TZ=${zone:-UTC} date -d "@$now" +%Y-%m-%d)
  old_at=$(at 180)
  new_at=$(at 3)
  BG_VAULT=files/Notatnik
  BG_DIR=/data/user/0/$PKG/$BG_VAULT
  JOB_ID=16912 # BackgroundCheck.JOB_ID (0x4210)
  bg_push() { # <local file> <path in the notebook>
    adb push "$1" /data/local/tmp/brulion-bg >/dev/null
    adb shell run-as "$PKG" mkdir -p "'$(dirname -- "$BG_VAULT/$2")'"
    adb shell run-as "$PKG" cp /data/local/tmp/brulion-bg "'$BG_VAULT/$2'"
  }
  kill_app() { adb shell am kill "$PKG" && sleep 2 && not_running; } # Android may need a second try
  prefs() { adb shell run-as "$PKG" cat "shared_prefs/$PKG.android.$1.xml" 2>/dev/null | tr -d '\r'; } # <name>
  armed() { prefs reminders | grep -q -- "$1"; }      # <title>
  not_armed() { ! armed "$1"; }
  bg_running() { [[ -n $(adb shell pidof "$PKG:background" | tr -d '\r') ]]; }
  bg_gone() { ! bg_running; }
  notified() { adb shell dumpsys notification --noredact | grep -q "$1"; } # <title>
  applied() { prefs background | grep -q 'applied&quot;:true'; }
  run_job() { adb shell cmd jobscheduler run -f "$PKG" "$JOB_ID" >/dev/null 2>&1; }
  printf -- '- [ ] Odebrać paczkę ⏰ %s\n- Koniec dnia\n' "$old_at" >"$OUT/bg-journal.md"
  bg_push "$OUT/bg-journal.md" "journals/$today.md"
  echo "    reminders: $old_at (deleted while closed), $new_at (added while closed) ($zone)"

  # 1. The app opens the notebook: its reminder armed, the check's target kept, the job scheduled.
  start_app "--vault $BG_DIR --locale pl --route journals"
  check "the app is running" running
  check "its reminder is armed" wait_for 30 armed 'Odebrać paczkę'
  check "the background check's target is kept" bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG cat shared_prefs/$PKG.android.background.xml | grep -q 'intervalMinutes'"
  adb shell dumpsys jobscheduler >"$OUT/bg-jobs-1.txt"
  check "the periodic job is scheduled" grep -q "$PKG/.android.BackgroundCheckJob" "$OUT/bg-jobs-1.txt"
  # 2. With the app on screen the job leaves the reminders to it.
  adb logcat -c
  run_job
  check "with the app on screen the job is skipped" wait_for 20 log_has 'background check skipped: Brulion is on the screen'
  check "… and starts no check process" bg_gone

  # 3. The app closed; Syncthing brings changes from the computer.
  adb shell input keyevent 3
  sleep 2
  check "the app's process is gone (am kill)" wait_for 30 kill_app
  printf -- '- Koniec dnia\n' >"$OUT/bg-journal.md"
  bg_push "$OUT/bg-journal.md" "journals/$today.md"
  printf -- '# Z komputera\n\n- [ ] Spotkanie z Łucją ⏰ %s\n' "$new_at" >"$OUT/bg-note.md"
  bg_push "$OUT/bg-note.md" "Z komputera.md"
  check "… the old reminder is still armed" armed 'Odebrać paczkę'

  # 4. The job runs (as Android would, every 15–60 minutes).
  adb logcat -c
  run_job
  check "the check's own process starts" wait_for 20 bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL logcat -d | grep -q 'background check: '"
  adb logcat -d >"$OUT/bg-logcat-check.txt"
  check "the new reminder is armed" wait_for 30 armed 'Spotkanie z Łucją'
  check "… the deleted one is not" not_armed 'Odebrać paczkę'
  check "… the check's status says so" applied
  check "the check's process ends" wait_for 20 bg_gone
  check "the app's UI did not start" bash -c "! '$SDK/platform-tools/adb' -s $SERIAL logcat -d | grep -q 'brulion.shell'"
  adb shell run-as "$PKG" cat files/logs/background/brulion.log >"$OUT/bg-check-log.txt" 2>/dev/null || true
  check "the check's own log has the result" grep -qE 'Checked [0-9]+ note\(s\): 1 reminder\(s\)' "$OUT/bg-check-log.txt"
  check "the new reminder rings with Brulion closed" wait_for 240 notified 'Spotkanie z Łucją'
  check "… the app's process is not running its UI" bash -c "! '$SDK/platform-tools/adb' -s $SERIAL logcat -d | grep -q 'brulion.shell'"
  app_shot bg-1-notification

  # 5. Back in the app: its own set again (the same one), the last check shown in the settings.
  start_app "--vault $BG_DIR --locale pl --route settings"
  check "the app is running again" running
  check "the app logs the last check" wait_for 20 log_has 'Last background check'
  # Settings → Przypomnienia: the setting with the last check under its name (a screenshot: Qt's
  # accessibility tree does not follow the settings' scrolling for UiAutomator).
  for _ in 1 2 3 4 5 6 7 8 9 10 11; do
    adb shell input swipe $((SCREEN_W / 2)) $((SCREEN_H * 3 / 4)) $((SCREEN_W / 2)) $((SCREEN_H / 4)) 400
    sleep 1
  done
  app_shot bg-2-settings
  prefs background >"$OUT/bg-prefs.txt"

  adb logcat -d >"$OUT/bg-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/bg-logcat-check.txt' '$OUT/bg-logcat.txt'"
  info "Result"
  echo "    the check's status:"
  sed 's/^/      /' "$OUT/bg-prefs.txt"
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- pictures from the internet (--web-pictures) -------------------------------------------------

if ((WEBPICTURES)); then
  info "Web pictures: $APP_APK on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  adb install -r -g "$APP_APK" >/dev/null
  adb shell run-as "$PKG" true 2>/dev/null || die "$APP_APK is not debuggable (BRULION_ANDROID_BUILD_TYPE=Debug)"
  https_url=${BRULION_WEBPICTURE_HTTPS:-https://www.google.com/images/branding/googlelogo/2x/googlelogo_color_272x92dp.png}
  http_port=${BRULION_WEBPICTURE_PORT:-8765}
  # The http picture: a 640×400 gradient (PNG) served from the host (10.0.2.2 in the emulator).
  mkdir -p "$OUT/www"
  python3 - "$OUT/www/gradient.png" <<'PY'
import struct, sys, zlib
w, h = 640, 400
raw = b"".join(b"\0" + bytes(v for x in range(w) for v in (x * 255 // w, y * 255 // h, 160)) for y in range(h))
chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
open(sys.argv[1], "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
                              + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
PY
  python3 -m http.server "$http_port" --bind 127.0.0.1 --directory "$OUT/www" >"$OUT/http-server.log" 2>&1 &
  http_pid=$!
  sleep 1
  kill -0 "$http_pid" 2>/dev/null || die "the http server did not start on port $http_port (BRULION_WEBPICTURE_PORT)"
  # The notebook: today's journal with both pictures, each a block of its own.
  WP_VAULT=files/Obrazy
  wp_journal="$WP_VAULT/journals/$(adb shell date +%Y-%m-%d | tr -d '\r').md"
  printf -- '- Zdjęcie przez https:\n- ![Logo przez https](%s)\n- Zdjęcie przez http:\n- ![Gradient przez http](http://10.0.2.2:%s/gradient.png)\n- Koniec strony ąćęłńóśźż\n' \
    "$https_url" "$http_port" >"$OUT/journal.md"
  adb push "$OUT/journal.md" /data/local/tmp/brulion-journal.md >/dev/null
  adb shell run-as "$PKG" mkdir -p "$WP_VAULT/journals"
  adb shell run-as "$PKG" cp /data/local/tmp/brulion-journal.md "$wp_journal"
  cached() { [[ $(adb shell run-as "$PKG" ls cache/web-pictures 2>/dev/null | tr -d '\r' | grep -c .) -ge $1 ]]; } # <n>
  airplane() { adb shell cmd connectivity airplane-mode "$1" >/dev/null; sleep 4; } # enable|disable
  wp_start() { start_app "--vault /data/user/0/$PKG/$WP_VAULT --locale pl --route journals"; }
  wp_cat() { adb shell run-as "$PKG" cat "$wp_journal" 2>/dev/null | tr -d '\r'; }
  in_front() { adb shell dumpsys activity activities | grep -m 1 topResumedActivity | grep -qE "$1"; } # <ERE>
  asking() { [[ $(ui_find_all 'Pokaż' | sort -u | wc -l) -eq $1 ]]; } # <n>: pictures waiting for "Show"

  wp_start
  check "the app is running" running
  check "both pictures wait for Pokaż (asking first is the default)" asking 2
  app_shot wp-1-asking
  # 1. "Show": the https picture and the http one (Qt's own sockets: cleartextTrafficPermitted is
  # Java's policy and does not apply).
  check "Pokaż fetches the https picture" ui_tap 'Pokaż' first 1
  check "… into the cache" wait_for 20 cached 1
  check "Pokaż fetches the http picture" ui_tap 'Pokaż' first 1
  check "… into the cache (http:// is not blocked)" wait_for 20 cached 2
  check "… from the host's server" grep -q 'GET /gradient.png HTTP/1.1" 200' "$OUT/http-server.log"
  check "both shown" wait_for 10 ui_lacks 'Pokaż'
  app_shot wp-2-shown
  # 2. A restart without network: both from the cache, nothing asked.
  airplane enable
  wp_start
  check "offline after a restart: both pictures shown from the cache" ui_lacks 'Pokaż'
  app_shot wp-3-offline-cached
  # 3. A tap opens the viewer: actual size and back, Back closes it.
  picture_xy=$(ui_find_all 'Gradient przez http' | tail -n 1)
  echo "    the http picture at $picture_xy"
  adb shell input tap "$picture_xy"
  sleep 2
  check "a tap opens the viewer" wait_for 10 ui_has 'Zamknij'
  app_shot wp-4-viewer
  check "… actual size" ui_tap 'Pokaż naturalny rozmiar'
  check "… and fit again" ui_tap 'Dopasuj do widoku'
  adb shell input keyevent 4
  check "Back closes the viewer" wait_for 10 ui_lacks 'Zamknij'
  check "… and stays in the journal" ui_has 'Gradient przez http'
  # 4. A long press opens the picture's menu.
  long_press "$picture_xy"
  sleep 2
  check "a long press opens the menu" ui_has 'Obraz z 10\.0\.2\.2'
  check "… Powiększ, Zapisz w notatniku, Otwórz w przeglądarce, Kopiuj adres obrazu" bash -c \
    "grep -q 'content-desc=\"Powiększ\"' '$OUT/ui.xml' && grep -q 'content-desc=\"Zapisz w notatniku\"' '$OUT/ui.xml' &&
     grep -q 'content-desc=\"Otwórz w przeglądarce\"' '$OUT/ui.xml' && grep -q 'content-desc=\"Kopiuj adres obrazu\"' '$OUT/ui.xml'"
  app_shot wp-5-menu
  check "Powiększ opens the viewer" ui_tap 'Powiększ'
  check "… Zamknij closes it" ui_tap 'Zamknij'
  check "… closed" wait_for 10 ui_lacks 'Zamknij'
  # 5. Cache cleared, no network: "Show" says why; "Try again" once the network is back.
  adb shell run-as "$PKG" rm -rf cache/web-pictures
  wp_start
  check "the cleared cache asks again" asking 2
  check "Pokaż without network" ui_tap 'Pokaż' first 4
  check "… fails with a reason (no connection)" wait_for 15 log_has 'Picture from .* not loaded: network error'
  check "… and offers Spróbuj ponownie" ui_has 'Spróbuj ponownie'
  app_shot wp-6-offline-error
  airplane disable
  check "Spróbuj ponownie with the network back" ui_tap 'Spróbuj ponownie' first 1
  check "… fetched" wait_for 30 cached 1
  # 6. Zapisz w notatniku: the picture in assets/, the note's link to it.
  check "Zapisz w notatniku (the http picture)" ui_tap 'Zapisz w notatniku' last 4
  check "… the picture saved in the notebook" wait_for 15 bash -c \
    "'$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG ls $WP_VAULT/assets/gradient.png >/dev/null 2>&1"
  check "… the note links to the copy" bash -c "grep -q '!\[Gradient przez http\](assets/gradient.png)' <<<\"\$1\"" _ "$(wp_cat)"
  check "… the https picture's link untouched" bash -c "grep -qF '![Logo przez https]($https_url)' <<<\"\$1\"" _ "$(wp_cat)"
  app_shot wp-7-saved
  # 7. "Open in browser" hands the address to a browser.
  long_press "$(ui_find_all 'Logo przez https' | tail -n 1)"
  sleep 2
  check "Otwórz w przeglądarce (the https picture)" ui_tap 'Otwórz w przeglądarce' first 4
  check "… a browser is in front" wait_for 10 in_front 'chrome|browser' 
  app_shot wp-8-browser

  adb logcat -d >"$OUT/web-pictures-logcat.txt"
  check "no crash" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/web-pictures-logcat.txt'"
  check "no QML errors" bash -c "! grep -E 'TypeError|ReferenceError|Binding loop detected' '$OUT/web-pictures-logcat.txt'"
  info "Result"
  echo "    the journal:"
  wp_cat | sed 's/^/      /'
  echo "logs and screenshots: $(cd "$OUT" && pwd)"
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- the web build's editing toolbar on the keyboard in Android's browsers (--web-keyboard) ----------

if ((WEBKEYBOARD)); then
  info "Web keyboard: $SITE_DIR on ${SCREEN_W}x$SCREEN_H, density $DENSITY, API $android_api"
  WK_PORT=${BRULION_WEB_PORT:-8123}
  WK_CACHE=${BRULION_WEB_BROWSERS_CACHE:-$HOME/.cache/brulion-web-browsers}
  # Pinned browsers: Brave of brave-browser#60074 (its visualViewport leaves out the bottom
  # toolbar it hides for the keyboard), a stable Firefox (x86_64 builds); Chrome comes with the
  # google_apis image.
  BRAVE_VERSION=1.97.59
  BRAVE_SHA256=03ba680494a9abd6a5b68fed7bd6f3ebc1b6e06f9d702dcff2a61bb8ae3ec7de
  FENIX_VERSION=157.0.1
  FENIX_SHA256=a6f397305508603cb0548dca8c321c412bc6eda7765f417fd142f61c9918e29c
  # Helpers in Python (standard library): the report's records of a run, the raw screenshot's rows.
  WK_PY=$(
    cat <<'PY'
import json, struct, sys

def records(report, run):
    out = []
    with open(report, encoding="utf-8") as f:
        for line in f:
            try:
                r = json.loads(line)
            except ValueError:
                continue
            body = r.get("body")
            if r.get("path") == "/__report/" + run and isinstance(body, dict) and body.get("name") == "brulionKeyboardSelfTest":
                out.append(body.get("json") or {})
    return out

def num(v, default=0):
    return v if isinstance(v, (int, float)) else default

def state(report, run):
    # "count windowHeight overlap shown animating editing settled toolbarBottom contentBottom legacy
    # containerHeight innerWidth bottomNavTop"
    rs = records(report, run)
    if not rs:
        return
    k = rs[-1]
    s = k.get("sample") or {}
    print(len(rs), round(num(k.get("windowHeight")), 1), round(num(k.get("overlap")), 1), int(bool(k.get("shown"))),
          int(bool(k.get("animating"))), int(bool(s.get("editing"))), int(bool(s.get("settled"))),
          round(num(k.get("toolbarBottom"), -1), 1), round(num(k.get("contentBottom")), 1), round(num(k.get("legacyOverlap")), 1),
          round(num(s.get("containerHeight")), 1), round(num(s.get("innerWidth")), 1),
          round(num(k.get("bottomNavTop"), -1), 1))

def cpp(v):
    if not isinstance(v, (int, float)):
        return "kNaN"
    return ("%.2f" % v).rstrip("0").rstrip(".") if v != int(v) else str(int(v))

def samples(report, run, start, out):
    # The run's samples from record `start` on (and the one before: the page before the tap), as
    # JSON lines and as rows for tests/app/tst_keyboardinsets.cpp (one per change; none before the
    # browser's first reading); the Qt window's heights on the way.
    rs = records(report, run)
    picked = rs[max(0, int(start) - 1):]
    last, rows, heights = None, [], []
    with open(out, "w", encoding="utf-8") as f:
        for k in picked:
            s = k.get("sample") or {}
            key = json.dumps([s, k.get("overlap"), k.get("shown"), k.get("animating")], sort_keys=True)
            wh = num(k.get("windowHeight"))
            if not heights or heights[-1] != wh:
                heights.append(wh)
            if key == last or not s or not k.get("mode"):
                continue
            last = key
            f.write(json.dumps(k, ensure_ascii=False) + "\n")
            mode = k.get("mode") or ""
            row = "step(%s, %s, %s, %s, %s, %s, %s, %s, %s, %s, u\"%s\"_s, %s, %s)," % (
                cpp(s.get("innerWidth")), cpp(s.get("innerHeight")), cpp(s.get("height")), cpp(s.get("containerHeight")),
                cpp(k.get("windowHeight")), str(bool(s.get("editing"))).lower(), str(bool(s.get("settled"))).lower(),
                cpp(k.get("overlap")), str(bool(k.get("shown"))).lower(), str(bool(k.get("animating"))).lower(), mode,
                cpp(s.get("offsetTop")), str(bool(s.get("touch"))).lower())
            if num(s.get("scale"), 1) != 1:
                row += " // scale %s" % s.get("scale")
            rows.append(row)
    print("    Qt's window heights: " + " -> ".join(cpp(h) for h in heights))
    for row in rows:
        print("      " + row)

def screen(raw, top):
    # Rows up from just above `top` (the keyboard's top, or the screen's bottom): the rows that
    # are not the cyan toolbar (the gap: the keyboard's room — magenta — and the browser's own
    # bars), then the toolbar's rows; also the magenta rows anywhere. A row is magenta or cyan
    # when most of it is.
    data = open(raw, "rb").read()
    if len(data) < 16:
        print("-1 -1 -1 -1")
        return
    w, h = struct.unpack_from("<II", data, 0)
    off = len(data) - w * h * 4
    if w <= 0 or h <= 0 or off < 12:
        print("-1 -1 -1 -1")
        return
    def kind(y):
        row = data[off + y * w * 4: off + (y + 1) * w * 4]
        m = c = n = 0
        for x in range(0, w, 3):
            r, g, b = row[x * 4], row[x * 4 + 1], row[x * 4 + 2]
            n += 1
            if r > 200 and g < 70 and b > 200:
                m += 1
            elif r < 70 and g > 200 and b > 200:
                c += 1
        return "m" if m * 2 > n else "c" if c * 2 > n else "."
    kinds = [kind(y) for y in range(h)]
    y = min(int(top), h) - 1
    gap = magenta = 0
    while y >= 0 and kinds[y] != "c" and gap < h:
        magenta += kinds[y] == "m"
        gap += 1
        y -= 1
    rows = 0
    while y >= 0 and kinds[y] == "c":
        rows += 1
        y -= 1
    print(gap if y >= -1 and rows else -1, magenta, rows, kinds.count("m"))

{"state": state, "samples": samples, "screen": screen}[sys.argv[1]](*sys.argv[2:])
PY
  )
  wk_py() { python3 -c "$WK_PY" "$@"; }

  # The site under /brulion/ (as on GitHub Pages) and a page that writes today's journal into
  # IndexedDB the way the app's IDBFS mount stores it (as scripts/wasm-smoke.mjs does), then
  # opens the app with its own query.
  www=$(mktemp -d)
  ln -s "$SITE_DIR" "$www/brulion"
  cat >"$www/seed.html" <<'HTML'
<!doctype html>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Brulion: test journal</title>
<p id="status">Zapisywanie dziennika…</p>
<script>
(async () => {
  const root = '/home/web_user/Brulion';
  const appData = '/home/web_user/.local/share/Brulion/Brulion';
  const enc = new TextEncoder();
  const timestamp = new Date();
  const now = new Date();
  const day = now.getFullYear() + '-' + String(now.getMonth() + 1).padStart(2, '0') + '-' + String(now.getDate()).padStart(2, '0');
  let journal = '';
  for (let i = 1; i <= 40; i++) {
    journal += '- Blok ' + i + ': zażółć gęślą jaźń, źródło łódź ćwiczenia — notatka o spotkaniu i ogrodzie, pomysł na wtorek\n';
  }
  const put = (dbName, rows) => new Promise((resolve, reject) => {
    const req = indexedDB.open(dbName, 21);
    req.onupgradeneeded = () => req.result.createObjectStore('FILE_DATA').createIndex('timestamp', 'timestamp', { unique: false });
    req.onerror = () => reject(req.error);
    req.onsuccess = () => {
      const tx = req.result.transaction(['FILE_DATA'], 'readwrite');
      for (const [key, value] of rows) tx.objectStore('FILE_DATA').put(value, key);
      tx.oncomplete = () => { req.result.close(); resolve(); };
      tx.onerror = () => reject(tx.error);
    };
  });
  await put(root, [
    [root + '/journals', { timestamp, mode: 16877 }],
    [root + '/journals/' + day + '.md', { timestamp, mode: 33188, contents: enc.encode(journal) }],
  ]);
  await put(appData, [[appData + '/settings.ini', { timestamp, mode: 33188, contents: enc.encode('[vaults]\ncurrent=' + root + '\n') }]]);
  if (location.search) location.replace('/brulion/' + location.search);
  else fetch('/__report/first-start', { method: 'POST', body: '{}' }).catch(() => {});
})().catch((e) => { document.getElementById('status').textContent = 'Błąd: ' + e; });
</script>
HTML
  : >"$OUT/report.jsonl"
  python3 "$ROOT/scripts/web-test-server.py" "$www" "$WK_PORT" "$OUT/report.jsonl" >"$OUT/web-server.log" 2>&1 &
  http_pid=$!
  for _ in $(seq 1 20); do
    grep -q listening "$OUT/web-server.log" 2>/dev/null && break
    sleep 0.5
  done
  grep -q listening "$OUT/web-server.log" || die "the web server did not start on port $WK_PORT (BRULION_WEB_PORT): $(cat "$OUT/web-server.log")"
  # The host's server at the emulator's alias of the host's loopback, 10.0.2.2 (not `adb
  # reverse`: adb's connection to the emulator drops now and then and takes the forwarding with
  # it). The browsers treat it as a secure context (the service worker, Web Locks): Chrome and
  # Brave by their command line, Firefox (GeckoView) by its configuration file — both read on a
  # debuggable system image for the debug app.
  WK_ORIGIN=http://10.0.2.2:$WK_PORT

  # The browsers: [name] = package. Chrome and Brave read a command line (their first-run screens
  # off) from /data/local/tmp on a debuggable system image (set-debug-app); anything left (Brave's
  # and Firefox's welcome screens, prompts) is tapped away.
  declare -A WK_PKG=([chrome]=com.android.chrome [brave]=com.brave.browser [firefox]=org.mozilla.firefox)
  wk_apk() { # <file in the cache> <url> <sha256>: a browser's APK, downloaded once
    local file=$WK_CACHE/$1
    mkdir -p "$WK_CACHE"
    if [[ ! -f $file ]]; then
      echo "    downloading $2" >&2
      curl -fsSL --retry 3 -o "$file.part" "$2" && mv "$file.part" "$file"
    fi
    [[ -f $file ]] && sha256sum "$file" | grep -q "^$3 " && echo "$file"
  }
  installed() { adb shell pm list packages "$1" | tr -d '\r' | grep -qx "package:$1"; }
  # A browser on the device: its APK installed (Chrome comes with the image), allowed to notify, a
  # debug app (it reads its command line or configuration file).
  declare -A WK_APKFILE=()
  wk_prepare_browser() { # <browser>
    local pkg=${WK_PKG[$1]} apk=${WK_APKFILE[$1]:-}
    if [[ -n $apk ]]; then
      echo "    installing $1 ($(basename -- "$apk"))"
      adb install -r -g "$apk" >/dev/null || die "$1 did not install"
    fi
    adb shell pm grant "$pkg" android.permission.POST_NOTIFICATIONS >/dev/null 2>&1 || true
    adb shell am set-debug-app --persistent "$pkg" >/dev/null 2>&1 || true
  }
  # The browsers' command lines and configuration (on a fresh device: after a start of the emulator).
  wk_prepare_device() {
    local f
    for f in chrome-command-line brave-command-line; do
      adb shell "echo '_ --disable-fre --no-default-browser-check --no-first-run --disable-signin-promo --unsafely-treat-insecure-origin-as-secure=$WK_ORIGIN' > /data/local/tmp/$f" || true
    done
    adb push "$OUT/geckoview-config.yaml" /data/local/tmp/org.mozilla.firefox-geckoview-config.yaml >/dev/null || true
  }
  browsers=()
  for b in ${BRULION_WEB_BROWSERS:-chrome brave firefox}; do
    pkg=${WK_PKG[$b]:-}
    [[ -n $pkg ]] || die "unknown browser $b (BRULION_WEB_BROWSERS: chrome brave firefox)"
    apk=""
    case $b in
      brave) apk=$(wk_apk "BraveMonox64-$BRAVE_VERSION.apk" \
        "https://github.com/brave/brave-browser/releases/download/v$BRAVE_VERSION/BraveMonox64.apk" "$BRAVE_SHA256") ||
        die "Brave $BRAVE_VERSION: download failed or wrong checksum" ;;
      firefox) apk=$(wk_apk "fenix-$FENIX_VERSION.multi.android-x86_64.apk" \
        "https://archive.mozilla.org/pub/fenix/releases/$FENIX_VERSION/android/fenix-$FENIX_VERSION-android-x86_64/fenix-$FENIX_VERSION.multi.android-x86_64.apk" \
        "$FENIX_SHA256") || die "Firefox $FENIX_VERSION: download failed or wrong checksum" ;;
    esac
    WK_APKFILE[$b]=$apk
    wk_prepare_browser "$b"
    check "$b is installed ($pkg)" installed "$pkg" || continue
    echo "    $b $(adb shell dumpsys package "$pkg" | tr -d '\r' | sed -nE 's/^ *versionName=//p' | head -n 1)"
    browsers+=("$b")
  done
  printf 'prefs:\n  dom.securecontext.allowlist: "10.0.2.2"\n' >"$OUT/geckoview-config.yaml"
  wk_prepare_device

  # A run's last report: "count windowHeight overlap shown animating editing settled toolbarBottom
  # contentBottom legacyOverlap containerHeight innerWidth" (empty before the app's first one).
  wk_state() { wk_py state "$OUT/report.jsonl" "$1"; }
  # The keyboard counted as up, settled, a block edited and its toolbar docked.
  wk_keyboard_settled() {
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk '{ exit !($4 == 1 && $5 == 0 && $6 == 1 && $7 == 1 && $8 >= 0) }' <<<"$s"
  }
  # The keyboard hidden, settled, the toolbar gone with it.
  wk_hidden_settled() {
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk '{ exit !($4 == 0 && $5 == 0 && $7 == 1 && $8 < 0) }' <<<"$s"
  }
  # The bottom navigation shown, no toolbar.
  wk_nav_back() {
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk '{ exit !($13 > 0 && $8 < 0) }' <<<"$s"
  }
  wk_count() { local s; s=$(wk_state "$1"); echo "${s%% *}"; }
  # A page this wide (CSS px) is the turned screen's: 1.3 times the upright screen's width (a page
  # upright with the keyboard up can be wider than high: Brave, 411×409).
  WK_WIDE=$((SCREEN_W * 160 * 13 / (DENSITY * 10)))
  # Settled in landscape, a block edited.
  wk_landscape_settled() {
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk -v wide="$WK_WIDE" '{ exit !($5 == 0 && $6 == 1 && $7 == 1 && $12 >= wide && $2 > 0) }' <<<"$s"
  }
  # Landscape: with the keyboard counted as up the toolbar ends at the window's bottom; with it
  # hidden (a browser that closes it on the turn) the bottom navigation is back, the toolbar gone.
  wk_landscape_toolbar() {
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk '{ d = $8 - $2; if (d < 0) d = -d
      exit !($4 == 1 ? ($8 >= 0 && d <= 1) : ($8 < 0 && $13 > 0)) }' <<<"$s"
  }
  # adb's connection to the emulator back (it drops now and then, also while the screen turns).
  # Not back within 3 minutes — an emulator hung in its crash handler stays "offline" — the
  # emulator is stopped, as a crashed one (it used to be waited for up to 16 minutes, each time).
  wk_adb_ready() {
    local deadline=$((SECONDS + 180))
    while ((SECONDS < deadline)); do
      "$SDK/platform-tools/adb" -s "$SERIAL" shell true >/dev/null 2>&1 && return 0
      emulator_alive || return 1
      sleep 2
      timeout 20 "$SDK/platform-tools/adb" -s "$SERIAL" wait-for-device >/dev/null 2>&1 || true
    done
    echo "    adb has not reached the emulator for 3 minutes: the emulator is stopped"
    stop_emulator
    return 1
  }
  wk_turn() { # <0 portrait | 1 landscape>: the screen's rotation set (and read back)
    local _ now=""
    for _ in 1 2 3 4 5; do
      emulator_alive || return 1
      wk_adb_ready || true
      adb shell settings put system accelerometer_rotation 0 >/dev/null 2>&1 || true
      adb shell settings put system user_rotation "$1" >/dev/null 2>&1 || true
      sleep 3
      wk_adb_ready || true
      now=$(adb shell settings get system user_rotation 2>/dev/null | tr -d '\r' || true)
      [[ $now == "$1" ]] && return 0
    done
    echo "    the screen did not turn to rotation $1 (user_rotation ${now:-?})"
    return 1
  }
  # The run's page upright (the last report).
  wk_upright() {
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk -v wide="$WK_WIDE" '{ exit !($12 > 0 && $12 < wide) }' <<<"$s"
  }
  # First-run screens, prompts and tips of the browsers: tapped away by their buttons' names
  # (Firefox's "Set as default browser" opens the system's dialog: Cancel).
  WK_DISMISS='Accept & continue|Accept and continue|Use without an account|No thanks|No Thanks|No, thanks|NO THANKS|Not now|NOT NOW|Skip|SKIP|Got it|GOT IT|Maybe later|Not interested|Continue|Close|Dismiss|Cancel|Pomiń|Nie teraz|Nie, dziękuję|Anuluj'
  # A browser's first start: its welcome screens tapped away on a page that does not start the
  # app (seed.html without a query reports itself and stays), then the browser stopped.
  wk_first_start() { # <browser>
    local pkg=${WK_PKG[$1]} i xy last="" quiet=0
    adb shell am start -a android.intent.action.VIEW -d "'$WK_ORIGIN/seed.html'" -p "$pkg" >/dev/null
    for i in $(seq 1 30); do
      sleep 3
      emulator_alive || return 1
      xy=$(ui_find_all "$WK_DISMISS" | head -n 1 || true)
      if [[ -n $xy && $xy != "$last" ]]; then
        echo "    tapping away a first-run screen of $1 at $xy"
        adb shell input tap "$xy"
        last=$xy
        quiet=0
        continue
      fi
      grep -q "\"/__report/first-start\"" "$OUT/report.jsonl" && ((++quiet >= 2)) && break
    done
    app_shot "wk-$1-0-first-start"
    adb shell am force-stop "$pkg"
  }
  # The app up in a page opened after `base` reports of the run (an earlier page's do not count).
  wk_ready_since() { # <run> <base>
    local s
    s=$(wk_state "$1")
    [[ -n $s ]] && awk -v base="$2" '{ exit !($1 > base && $2 > 0) }' <<<"$s"
  }
  wk_open() { # <browser> <run> <query>: the seeded journal, then the app (first-run screens tapped away)
    local pkg=${WK_PKG[$1]} url="$WK_ORIGIN/seed.html?$3" i xy last="" base count seen stall=0 sent=1
    base=$(wk_count "$2")
    base=${base:-0}
    seen=$base
    adb shell am force-stop "$pkg"
    adb shell am start -a android.intent.action.VIEW -d "'$url'" -p "$pkg" >/dev/null
    for i in $(seq 1 60); do
      sleep 3
      wk_ready_since "$2" "$base" && return 0
      emulator_alive || return 1
      xy=$(ui_find_all "$WK_DISMISS" | head -n 1 || true)
      # The same place twice: not a dialog's button (a heading on the browser's home page).
      if [[ -n $xy && $xy != "$last" ]]; then
        echo "    tapping away a browser's screen at $xy"
        adb shell input tap "$xy"
        last=$xy
        stall=0
        continue
      fi
      # Nothing to tap and no report for a minute (the app's tab left behind a welcome screen,
      # or stalled): the browser started again (a tab still loading in the background would keep
      # the app's storage lock).
      count=$(wk_count "$2")
      count=${count:-0}
      if ((count != seen)); then
        seen=$count
        stall=0
      elif ((++stall >= 20 && sent < 3)); then
        echo "    starting $1 again ($i)"
        adb shell am force-stop "$pkg"
        base=$count
        adb shell am start -a android.intent.action.VIEW -d "'$url'" -p "$pkg" >/dev/null
        last=""
        stall=0
        sent=$((sent + 1))
      fi
    done
    wk_ready_since "$2" "$base"
  }
  wk_capture() { # <file>: the screen's raw pixels (header + RGBA), gzipped on the device: 10 MB
    # through `adb exec-out` broke adb's connection to the emulator. Tried again if adb drops out.
    local _
    for _ in 1 2 3; do
      if adb exec-out 'screencap | gzip -1' >"$1.gz" 2>/dev/null && gzip -dc "$1.gz" >"$1" 2>/dev/null && [[ -s $1 ]]; then
        rm -f "$1.gz"
        return 0
      fi
      sleep 2
      wk_adb_ready || break
    done
    rm -f "$1.gz"
    return 1
  }
  # The keyboard's key whose name matches the ERE: "x y name" (UiAutomator's dump of every window).
  ime_key() {
    adb shell rm -f /sdcard/brulion-ime.xml
    adb shell uiautomator dump --windows /sdcard/brulion-ime.xml >/dev/null 2>&1 || true
    adb exec-out cat /sdcard/brulion-ime.xml 2>/dev/null | sed 's/<node /\n<node /g' | grep 'inputmethod' |
      sed -nE "s/.*content-desc=\"($1)\".*bounds=\"\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]\".*/\2 \3 \4 \5 \1/p" |
      awk '{ print int(($1 + $3) / 2), int(($2 + $4) / 2), $5 }' | head -n 1 || true
  }
  wk_focus_text() { # the focused editor's text in the run's last report
    python3 -c 'import json, sys
last = ""
for line in open(sys.argv[1], encoding="utf-8"):
    try:
        r = json.loads(line)
    except ValueError:
        continue
    b = r.get("body")
    if r.get("path") == "/__report/" + sys.argv[2] and isinstance(b, dict) and isinstance(b.get("json"), dict):
        last = b["json"].get("focusText", last)
print(last)' "$OUT/report.jsonl" "$1"
  }
  wk_focus_has() { local t; t=$(wk_focus_text "$1"); [[ ${t,,} == *"$2"* ]]; } # <run> <lower-case text>
  wk_focus_lacks() { ! wk_focus_has "$@"; }
  wk_ime_top() { # the keyboard's top (ime_top), tried again if adb drops out
    local top _
    for _ in 1 2 3; do
      top=$(ime_top 2>/dev/null || true)
      [[ -n $top ]] && break
      sleep 2
      wk_adb_ready || break
    done
    echo "$top"
  }
  wk_screen_line() { # <name> <gap> <magenta> <rows> <magenta anywhere>
    echo "    $1: ${2} px between the keyboard's top and the toolbar (${3} px of them the keyboard's room), the toolbar ${4} px tall; magenta rows on screen: $5"
  }

  wk_run() { # <browser> <mode: content|visual>
    local b=$1 mode=$2 run="$1-$2" query start ime gap magenta rows anywhere s legacy
    query="selftest=keyboard&report=/__report/$run"
    [[ $mode == visual ]] && query+="&keyboard=visual"
    info "$b, interactive-widget=resizes-$mode"
    wk_turn 0 || true
    local opened=0
    wk_open "$b" "$run" "$query" || opened=1
    check "$run: the app starts and reports the keyboard" test "$opened" -eq 0
    if ((opened)); then
      app_shot "wk-$run-0-failed"
      ui_dump
      cp "$OUT/ui.xml" "$OUT/wk-$run-0-failed.xml" 2>/dev/null || true
      return
    fi
    if ! wk_upright "$run"; then
      echo "    the page is not upright: the screen turned back"
      wk_turn 0 || true
      wait_for 30 wk_upright "$run" || true
    fi
    sleep 8 # the journal's first frames
    # A browser's prompt over the page (Firefox asks for a survey now and then): tapped away.
    local _ xy
    for _ in 1 2 3; do
      xy=$(ui_find_all "$WK_DISMISS" | head -n 1 || true)
      [[ -n $xy ]] || break
      echo "    tapping away a browser's prompt at $xy"
      adb shell input tap "$xy"
      sleep 3
    done
    app_shot "wk-$run-1-journal"
    start=$(wk_count "$run")
    adb shell input tap $((SCREEN_W / 2)) $((SCREEN_H * 45 / 100))
    check "$run: a tap on a block brings up the keyboard" wait_for 20 ime_shown
    check "$run: the app reports the keyboard up, settled, the block edited, the toolbar docked" \
      wait_for 30 wk_keyboard_settled "$run"
    sleep 2
    ime=$(wk_ime_top)
    wk_capture "$OUT/wk-$run-2-keyboard.raw" || true
    app_shot "wk-$run-2-keyboard"
    s=$(wk_state "$run")
    echo "    report: $s (count windowHeight overlap shown animating editing settled toolbarBottom contentBottom legacyOverlap containerHeight)"
    read -r gap magenta rows anywhere < <(wk_py screen "$OUT/wk-$run-2-keyboard.raw" "${ime:-$SCREEN_H}") ||
      gap=-1 magenta=-1 rows=-1 anywhere=-1
    echo "    the keyboard's top at ${ime:-?} px"
    wk_screen_line "on screen" "$gap" "$magenta" "$rows" "$anywhere"
    legacy=$(awk '{ print $10 }' <<<"$s")
    if [[ $mode == content ]]; then
      # Nothing of the page under the toolbar: no magenta row on screen, the toolbar ends at Qt's
      # window's bottom and the window fills the page. Rows that are neither are the browser's
      # own: Chrome's and Brave's autofill bar (passwords, cards, addresses: 48 and 64 dp) sits
      # over the keyboard for every text field.
      echo "    the browser's own bar between them: $((gap - magenta)) px"
      check "$run: the toolbar sits on the keyboard (no room of the page under it, toolbar >= 20 px, the browser's bar <= 72 dp)" \
        test "$gap" -ge 0 -a "$magenta" -le 3 -a "$rows" -ge 20 -a $((gap - magenta)) -le $((72 * DENSITY / 160))
      check "$run: the toolbar ends at the page's bottom (report)" \
        awk -v s="$s" 'BEGIN { split(s, a, " "); d1 = a[8] - a[2]; d2 = a[2] - a[11];
          exit !(d1 <= 1 && d1 >= -1 && d2 <= 1 && d2 >= -1) }'
      check "$run: the browser shrank the page (overlap 0, the keyboard shown)" \
        awk -v s="$s" 'BEGIN { split(s, a, " "); exit !(a[3] == 0 && a[4] == 1) }'
      echo "    the old formula (innerHeight - height - offsetTop) gives $legacy px"
      # Typing reaches the edited block (the word committed by the space after it), the keyboard's
      # action key is Enter, not Search (Qt's field stays a plain text field, wasm/index.html;
      # docs/WEB.md "On-screen keyboard (phone)"), and it splits the block at the caret: the block
      # edited next has the text after the caret, without the word.
      local key
      type_on_keyboard " hello " || true
      check "$run: a word typed on the keyboard reaches the block" wait_for 15 wk_focus_has "$run" hello
      key=$(ime_key 'Enter|Return|Search|Go|Done|Next|Send|Szukaj|Dalej|Gotowe|Wyślij')
      echo "    the keyboard's action key: ${key:-not found}"
      check "$run: the keyboard's action key is Enter (not Search)" test "${key##* }" = Enter
      if [[ -n $key ]]; then
        adb shell input tap "${key% *}"
        check "$run: Enter on the keyboard splits the block" wait_for 15 wk_focus_lacks "$run" hello
      fi
      app_shot "wk-$run-2-typed"
      # The phone turned with the keyboard up, and back: a width never seen whose first heights have
      # the keyboard in them (docs/WEB.md "On-screen keyboard (phone)"). Where the keyboard stays
      # up, the app counts it as up and the toolbar ends at the window's bottom; where the browser
      # hides it on the turn (Chrome, Brave), the bottom navigation comes back, the toolbar goes.
      wk_turn 1 || true
      check "$run: turned with the keyboard up: the app settles in landscape" wait_for 30 wk_landscape_settled "$run"
      sleep 3
      s=$(wk_state "$run")
      app_shot "wk-$run-2-landscape"
      check "$run: landscape: the toolbar at the window's bottom (the keyboard up), else the bottom navigation back" \
        wait_for 10 wk_landscape_toolbar "$run"
      s=$(wk_state "$run")
      # The keyboard up by the input method's state or its visible window (either one may lag).
      if ime_shown || [[ -n $(ime_top 2>/dev/null || true) ]]; then
        echo "    landscape, the keyboard up: $s"
        check "$run: landscape: the keyboard counted as up" awk -v s="$s" 'BEGIN { split(s, a, " "); exit !(a[4] == 1) }'
      else
        echo "    landscape: $b hid the keyboard on the turn, the block still edited (report: $s)"
      fi
      wk_turn 0 || true
      check "$run: turned back upright" wait_for 30 wk_upright "$run"
      sleep 2
      if ime_shown; then
        check "$run: turned back: the keyboard counted as up again" wait_for 30 wk_keyboard_settled "$run"
      else
        echo "    portrait again, the keyboard hidden: tapping the edited block"
        adb shell input tap $((SCREEN_W / 2)) $((SCREEN_H * 30 / 100)) || true
        check "$run: turned back: a tap brings the keyboard up again" wait_for 20 ime_shown
        check "$run: … counted as up" wait_for 30 wk_keyboard_settled "$run"
      fi
      sleep 2
    else
      # resizes-visual, informational: Brave's gap (#60074: the page's room shows) or none.
      if ((magenta > 3)); then
        echo "    resizes-visual: a gap of $magenta px of the page under the toolbar (brave-browser#60074 when this is Brave)"
      else
        echo "    resizes-visual: no gap in $b (if this is Brave: brave-browser#60074 is fixed upstream)"
      fi
    fi
    # Back: the keyboard goes and its toolbar with it, the block stays edited, the bottom
    # navigation comes back.
    adb shell input keyevent 4
    check "$run: Back hides the keyboard" wait_for 15 ime_hidden
    check "$run: the app reports the keyboard hidden, the toolbar gone with it" wait_for 30 wk_hidden_settled "$run"
    check "$run: the bottom navigation is back" wait_for 10 wk_nav_back "$run"
    sleep 2
    wk_capture "$OUT/wk-$run-3-back.raw" || true
    app_shot "wk-$run-3-back"
    read -r gap magenta rows anywhere < <(wk_py screen "$OUT/wk-$run-3-back.raw" "$SCREEN_H") ||
      gap=-1 magenta=-1 rows=-1 anywhere=-1
    wk_screen_line "after Back (from the screen's bottom)" "$gap" "$magenta" "$rows" "$anywhere"
    check "$run: no keyboard's room left after Back, no toolbar on screen" test "$anywhere" -eq 0 -a "$rows" -le 0
    echo "    report: $(wk_state "$run")"
    echo "    samples from the tap to Back (tests/app/tst_keyboardinsets.cpp rows):"
    wk_py samples "$OUT/report.jsonl" "$run" "$start" "$OUT/samples-$run.jsonl"
    rm -f "$OUT/wk-$run-"*.raw
    adb shell am force-stop "${WK_PKG[$b]}"
  }

  # A run with a failed check runs once more (BRULION_WEB_RETRY=0: never): on the emulator a
  # browser now and then misses a tap or answers late. Both runs are in the report; a real fault
  # fails both.
  retried=()
  wk_browser() { # <browser>: its first start and runs; 3 when the emulator stopped meanwhile
    local mode before
    wk_first_start "$1"
    emulator_alive || return 3
    for mode in content visual; do
      before=$failures
      wk_run "$1" "$mode"
      emulator_alive || return 3
      if ((failures > before)) && [[ ${BRULION_WEB_RETRY:-1} != 0 ]]; then
        echo "    $1-$mode: $((failures - before)) check(s) failed — once more"
        retried+=("$1-$mode")
        failures=$before
        wk_run "$1" "$mode"
        emulator_alive || return 3
      fi
    done
  }
  # The emulator itself crashes now and then on GitHub's runners (4 vCPUs): a segfault of its
  # renderer ("DisplaySurfaceGlContextHelper context was preempted by others" in its log) while a
  # browser's window comes or goes — in 7 of 9 runs of November 2026 (Chrome, Brave or Firefox, at
  # any of their steps), never on the 16-core dev machine. That is no fault of the page: the
  # emulator is started again (a fresh device, the browsers installed again) and the browser's
  # runs are repeated, its checks counted once; a third crash ends the test. (Before, the dead
  # emulator ended the test, or its adb retries waited until the job's 60 minutes were up.)
  restarted=()
  for b in "${browsers[@]}"; do
    for attempt in 1 2 3; do
      before_browser=$failures
      status=0
      wk_browser "$b" || status=$?
      ((status == 3)) || break
      wait "$emulator_pid" 2>/dev/null || true
      ((attempt < 3)) || die "the emulator stopped three times (see $OUT/emulator*.log)"
      echo "    the emulator stopped during $b ($(grep -m 1 -oE 'context was preempted|Segmentation fault|FATAL.*' "$OUT/emulator.log" || echo 'see its log')): started again, $b once more"
      restarted+=("$b")
      failures=$before_browser
      start_emulator
      for pb in "${browsers[@]}"; do wk_prepare_browser "$pb"; done
      wk_prepare_device
    done
  done
  adb reverse --remove-all >/dev/null 2>&1 || true
  info "Result"
  echo "report: $OUT/report.jsonl; samples: $OUT/samples-*.jsonl; screenshots: $OUT/wk-*.png"
  if ((${#retried[@]})); then
    echo "run twice: ${retried[*]}"
    [[ -z ${GITHUB_ACTIONS:-} ]] || echo "::warning::web keyboard: run twice after a failed check: ${retried[*]}"
  fi
  if ((${#restarted[@]})); then
    echo "the emulator started again for: ${restarted[*]} (its earlier logs: $OUT/emulator-*.log)"
    [[ -z ${GITHUB_ACTIONS:-} ]] || echo "::warning::web keyboard: the emulator crashed and was started again for: ${restarted[*]}"
  fi
  ((failures == 0)) || die "$failures check(s) failed"
  echo "all checks passed"
  exit 0
fi

# --- 1. the app --------------------------------------------------------------------------------

info "App: $APP_APK"
adb install -r -g "$APP_APK" >/dev/null
adb logcat -c
adb shell am start -W -n "$ACTIVITY" >/dev/null
sleep 15
adb exec-out screencap -p >"$OUT/app.png" || true
adb logcat -d >"$OUT/app-logcat.txt"
check "app is running 15 s after start" running
check "no crash (FATAL EXCEPTION / Fatal signal)" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/app-logcat.txt'"
check "notification channels reminders, alarms, missed-alarms" channels_ok
adb shell am force-stop "$PKG"

# --- 2. the bridge self-test --------------------------------------------------------------------

info "Bridge self-test: $SELFTEST_APK"
adb uninstall "$PKG" >/dev/null # same package, other versionCode: a clean install
adb install -g "$SELFTEST_APK" >/dev/null
adb shell pm grant "$PKG" android.permission.POST_NOTIFICATIONS 2>/dev/null || true
adb logcat -c
# Cold start from a "notification tap": the activation must reach C++ via takeActivation.
adb shell am start -W -n "$ACTIVITY" --es "$EXTRA.PATH" dziennik/zimny-start.md --ei "$EXTRA.LINE" 5 >/dev/null
started=$SECONDS
check "scheduleReminders round 1: 3 armed (past one skipped)" wait_for 20 log_has "SELFTEST schedule round=1 ok=1 scheduled=3 exact=1"
check "scheduleReminders round 2: idempotent" wait_for 10 log_has "SELFTEST schedule round=2 ok=1 scheduled=3 exact=1"
check "permissions reported (notifications granted, exact alarms)" wait_for 10 log_has "SELFTEST permissions(start) allFiles=0 notifications=1 exact=1"
# The timers' ends (brulion.timer's notification with the app closed): armed apart from the reminders.
check "timer 201 armed exactly" wait_for 10 log_has "SELFTEST timer id=201 ok=1 armed=1 exact=1"
check "a timer in the past is not armed" wait_for 10 log_has "SELFTEST timer id=204 ok=1 armed=0"
check "timer 202 cancelled" wait_for 10 log_has "SELFTEST timer-cancel id=202 ok=1"
# A PDF page through Android's PdfRenderer (src/platform/pdfpages_android.cpp, PdfPages.kt).
# (Waited for: the self-test writes and draws the PDFs after the lines above.)
check "PDF page drawn by PdfRenderer (red square, white corner)" \
  wait_for 15 log_has "SELFTEST pdf backend=Android PdfRenderer pages=1 first=59[0-9]x84[0-9] width=59[0-9] height=84[0-9] centre=#ff0000 corner=#ffffff"
# The PDF viewer's reader: a session's part of a page equals the whole page's crop; its text and
# search only on Android 15+ (API 35), none below.
check "PdfRenderer session: a part of a page equals the whole page's crop" wait_for 10 log_has "SELFTEST pdf-reader region=1"
sdk=$(adb shell getprop ro.build.version.sdk | tr -d '\r')
if [[ "${sdk:-0}" -ge 35 ]]; then
  check "PDF text on API $sdk: 'GESLA' found once, where the text is" log_has "SELFTEST pdf-reader region=1 text=1 hits=1 rect=1"
else
  check "no PDF text on API $sdk (search hidden)" log_has "SELFTEST pdf-reader region=1 text=0 hits=0"
fi
check "PdfRenderer sessions over the cap: the oldest reader is lost, the newest draws" \
  wait_for 10 log_has "SELFTEST pdf-sessions opened=1 oldest-lost=1 newest-draws=1"
check "cold-start tap delivered to C++" wait_for 10 log_has "SELFTEST activated path=dziennik/zimny-start.md line=5"
# A tap while the app runs: onNewIntent -> nativeActivated (Polish path).
adb shell am start -n "$ACTIVITY" --es "$EXTRA.PATH" "'strony/Łódź.md'" --ei "$EXTRA.LINE" 7 >/dev/null
check "tap while running delivered to C++ (Polish path)" wait_for 10 log_has "SELFTEST activated path=strony/Łódź.md line=7"
adb shell dumpsys alarm >"$OUT/dumpsys-alarm.txt"
check "AlarmManager holds Brulion's alarms" bash -c "grep -q '$PKG' '$OUT/dumpsys-alarm.txt'"
check "reminder 101 fired on channel 'reminders'" wait_for $((60 - (SECONDS - started))) notification_on 101 reminders
never_shown() { ! adb shell dumpsys notification --noredact | grep -E "pkg=$PKG .*id=$1 " >/dev/null; } # <id>
check "the cancelled timer 202 never fired" never_shown 202
# "Done" in the notification of the task reminder 101 with the app on screen (the shade pulled
# over it): the tap is queued natively and taken by C++ at once, the notification goes. (With the
# process gone C++ takes the queue at its next start: reminder 104 below.)
today=$(adb shell date +%Y-%m-%d | tr -d '\r')
tap_done() { # <reminder id>: "Done" in its notification in the shade
  adb shell cmd statusbar expand-notifications >/dev/null 2>&1 || true
  sleep 2
  app_shot "shade-$1"
  check "'Zrobione' tapped in the notification of $1" ui_tap 'Zrobione|ZROBIONE|Done|DONE'
  adb shell cmd statusbar collapse >/dev/null 2>&1 || true
}
notification_gone() { ! adb shell dumpsys notification --noredact | grep -qE "pkg=$PKG .*id=$1 "; } # <id>
done_queued() { adb shell run-as "$PKG" cat "shared_prefs/$PKG.android.done.xml" 2>/dev/null | grep -q "selftest-$1"; }
tap_done 101
check "'Zrobione' reached C++ at once (key, note, line, the day of the tap)" wait_for 10 log_has \
  "SELFTEST done key=selftest-101 local=.* path=dziennik/2026-10-14.md line=3 day=$today"
check "notification 101 removed by 'Zrobione'" wait_for 6 notification_gone 101
# The timer 201 comes due after that (beside 101 the two would be grouped: its buttons hidden).
no_snooze() { ! adb shell dumpsys notification --noredact | grep -E "pkg=$PKG .*id=$1 " -A 40 | grep -iE 'Drzemka|Snooze' >/dev/null; } # <id>
check "timer 201 fired, although scheduleReminders replaced the reminders twice since" \
  wait_for $((70 - (SECONDS - started))) notification_on 201 reminders
check "… with \"OK\" alone (no Snooze)" no_snooze 201
adb shell input keyevent 3 # home: the alarm is posted while the app is in the background
check "alarm 102 rings on channel 'alarms'" wait_for $((95 - (SECONDS - started))) notification_on 102 alarms
adb exec-out screencap -p >"$OUT/alarm.png" || true
check "alarm 102 became 'missed-alarms' after its ring time (1 min)" wait_for $((170 - (SECONDS - started))) notification_on 102 missed-alarms
adb shell dumpsys notification --noredact >"$OUT/dumpsys-notification.txt"
adb logcat -d >"$OUT/selftest-logcat.txt"
# "Done" with the app closed: the process killed (not force-stopped: its alarms stay), the task
# reminder 104 fires into a new process without Qt, the tap waits in the queue, and C++ takes it
# at the next start. The shade cleared first: next to the missed alarm 104 would be grouped
# (collapsed, without its buttons).
adb shell cmd statusbar expand-notifications >/dev/null 2>&1 || true
sleep 2
ui_tap 'Clear all|CLEAR ALL|Wyczyść wszystko|WYCZYŚĆ WSZYSTKO' >/dev/null || true
adb shell cmd statusbar collapse >/dev/null 2>&1 || true
adb shell am kill "$PKG"
sleep 2
check "the app's process is gone (am kill)" wait_for 6 not_running
check "reminder 104 fired with the app closed" wait_for $((230 - (SECONDS - started))) notification_on 104 reminders
tap_done 104
check "notification 104 removed by 'Zrobione'" wait_for 6 notification_gone 104
if adb shell run-as "$PKG" true 2>/dev/null; then # a debuggable APK: the queue can be read
  check "… the tap waits in the queue (DoneQueue)" wait_for 6 done_queued 104
fi
adb logcat -d >"$OUT/selftest-logcat.txt"
check "… nothing reached C++ yet" bash -c "! grep -q 'SELFTEST done key=selftest-104' '$OUT/selftest-logcat.txt'"
# The timer 203 comes due with the app still closed (its receiver runs without Qt) — after 104's
# "Done": side by side the two would be grouped, 104's buttons hidden.
check "timer 203 fired with the app closed" wait_for $((265 - (SECONDS - started))) notification_on 203 reminders
adb shell am start -W -n "$ACTIVITY" >/dev/null
check "the next start hands the queued tap to C++ (the day of the tap)" wait_for 20 log_has \
  "SELFTEST done key=selftest-104 local=.* path=strony/Źródła.md line=9 day=$today"
if adb shell run-as "$PKG" true 2>/dev/null; then
  check "… and empties the queue" bash -c "! '$SDK/platform-tools/adb' -s $SERIAL shell run-as $PKG cat shared_prefs/$PKG.android.done.xml 2>/dev/null | grep -q selftest-"
fi
# An AI agent on another computer at work (AgentService.kt, docs/ANDROID.md "An AI agent on another
# computer"): started by a "tap" on selftest/agent — a foreground service of type dataSync, its
# quiet notification on the channel "agents" —, the app sent home: the self-test's ticks go on
# while Qt says the app is suspended (android.app.background_running); "Zatrzymaj" in the
# notification reaches C++, which ends it. Last, the shade cleared: beside another notification
# of the app its buttons would be hidden.
adb shell cmd statusbar expand-notifications >/dev/null 2>&1 || true
sleep 2
ui_tap 'Clear all|CLEAR ALL|Wyczyść wszystko|WYCZYŚĆ WSZYSTKO' >/dev/null || true
adb shell cmd statusbar collapse >/dev/null 2>&1 || true
agent_dump() { adb shell dumpsys activity services "$PKG" >"$OUT/dumpsys-agent-service.txt"; }
agent_foreground() { agent_dump && grep -A 40 'AgentService' "$OUT/dumpsys-agent-service.txt" | grep -q 'isForeground=true'; }
agent_data_sync() { grep -A 40 'AgentService' "$OUT/dumpsys-agent-service.txt" | grep -qE 'types=0x0*1([^0-9a-f]|$)|foregroundServiceType=0x0*1([^0-9a-f]|$)'; }
agent_gone() { agent_dump && ! grep -q 'AgentService' "$OUT/dumpsys-agent-service.txt"; }
agent_ticks() { adb logcat -d | grep -c 'SELFTEST agent-tick n=[0-9]* state=0' || true; } # (while suspended)
agent_notification_gone() { ! adb shell dumpsys notification --noredact | grep -qE "pkg=$PKG .*id=-16928 "; }
adb shell am start -n "$ACTIVITY" --es "$EXTRA.PATH" selftest/agent --ei "$EXTRA.LINE" 1 >/dev/null
check "an AI agent's work started (setAgentWork)" wait_for 10 log_has "SELFTEST agent-work started"
check "AgentService runs in the foreground" wait_for 10 agent_foreground
check "… as a foreground service of type dataSync" agent_data_sync
check "… its notification on the channel 'agents'" wait_for 20 notification_on -16928 agents
adb shell input keyevent 3 # home: the app in the background
sleep 3
ticks_before=$(agent_ticks)
sleep 8
ticks_after=$(agent_ticks)
check "Qt's event loop goes on in the background (ticks while suspended: $ticks_before → $ticks_after)" \
  test "$((ticks_after - ticks_before))" -ge 5
check "… the service still in the foreground" agent_foreground
adb shell cmd statusbar expand-notifications >/dev/null 2>&1 || true
sleep 2
app_shot shade-agent
check "'Zatrzymaj' tapped in the agent's notification" ui_tap 'Zatrzymaj|ZATRZYMAJ'
adb shell cmd statusbar collapse >/dev/null 2>&1 || true
check "Stop reached C++" wait_for 10 log_has "SELFTEST agent-stop"
check "AgentService stopped" wait_for 10 agent_gone
check "… its notification gone" wait_for 6 agent_notification_gone
adb logcat -d >"$OUT/selftest-logcat.txt"
grep -E 'SELFTEST|BrulionAndroid:|brulion\.android:|AndroidRuntime:|BrulionAgent' "$OUT/selftest-logcat.txt" >"$OUT/selftest-summary.txt" || true
check "no crash in the self-test" bash -c "! grep -E 'FATAL EXCEPTION|Fatal signal' '$OUT/selftest-logcat.txt'"

info "Result"
cat "$OUT/selftest-summary.txt"
echo "logs and screenshots: $ROOT/$OUT"
((failures == 0)) || die "$failures check(s) failed"
echo "all checks passed"
